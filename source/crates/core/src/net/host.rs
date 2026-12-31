//! Хозяин сетевой партии: вход друзей, их команды и рассылка изменений. Экономику считает та же
//! [`Simulation`], что и в одиночной игре; сервер открывается и закрывается посреди партии.
//!
//! Потоки: приём соединений, ответы на поиск; на каждого друга — чтение и запись. Пишущий поток
//! берёт только последний снимок: медленная сеть пропускает промежуточные дни, а не копит очередь.

use di_lang::{Key, Phrase, phrase};
use std::collections::{BTreeMap, VecDeque};
use std::io::{self, ErrorKind, Read};
use std::net::{IpAddr, Shutdown, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::chat::Chat;
use super::parts::{Parts, pack, split};
use super::*;
use crate::logo::Logo;
use crate::simulation::{Door, Remote, Simulation};

/// Соединений сразу, вместе с теми, кто ещё не назвал код.
const CONNECTIONS: usize = 24;
/// Столько ждём первое сообщение целиком.
const GREETING: Duration = Duration::from_secs(5);
/// Пауза после неверного кода.
const WRONG_CODE: Duration = Duration::from_secs(1);
/// Команд в секунду от одного игрока и запас на рывок. Лишние ждут в сети, а не в памяти.
const RATE: f64 = 15.0;
const BURST: f64 = 40.0;
/// Сколько команды стоят по сравнению с точкой персонажа.
const LIGHT: f64 = 0.2;
/// Своя картинка — десятки килобайт каждому игроку: не чаще раза в секунду.
const HEAVY: f64 = RATE;
/// Готовый значок не длиннее, байт.
const SMALL: usize = 3;
/// Чаще этого изменения мира не рассылаются, если игрок ничего не делал.
const REFRESH: Duration = Duration::from_millis(200);

pub struct Host {
    shared: Arc<Shared>,
    port: u16,
    threads: Vec<JoinHandle<()>>,
}

struct Shared {
    door: Door,
    code: String,
    id: u64,
    nickname: String,
    /// Кто сейчас в игре. На замке держится и вход, и выход: иначе старое соединение игрока
    /// отметило бы его вышедшим сразу после нового входа.
    guests: Mutex<Vec<Guest>>,
    places: Mutex<Places>,
    chat: Mutex<Chat>,
    connections: AtomicUsize,
    /// Друзей в игре: отдельно от `guests`, чтобы окно и поиск не ждали чужого входа.
    online: AtomicUsize,
    sent: AtomicU64,
    stop: AtomicBool,
}

#[derive(Default)]
struct Places {
    version: u64,
    list: BTreeMap<CompanyId, Place>,
}

impl Places {
    fn set(&mut self, player: CompanyId, place: Option<Place>) {
        let old = match place {
            Some(p) => self.list.insert(player, p),
            None => self.list.remove(&player),
        };
        if old != place {
            self.version += 1;
        }
    }
}

struct Guest {
    player: CompanyId,
    outbox: Arc<Outbox>,
    stream: TcpStream,
    writer: JoinHandle<()>,
}

/// Что ещё не отправлено игроку.
#[derive(Default)]
struct Outbox {
    queue: Mutex<(VecDeque<ToClient>, bool)>,
    ready: Condvar,
}

impl Outbox {
    fn push(&self, message: ToClient) {
        self.queue.lock().unwrap().0.push_back(message);
        self.ready.notify_one();
    }

    /// Дописать и закончить.
    fn close(&self, reason: impl Into<Phrase>) {
        let mut queue = self.queue.lock().unwrap();
        queue.0.push_back(ToClient::Closed(reason.into()));
        queue.1 = true;
        self.ready.notify_one();
    }
}

impl Host {
    /// Открыть партию для друзей. `bind` — `0.0.0.0` для всей сети, `127.0.0.1` только для этого
    /// компьютера. Каждый раз создаётся новый код входа.
    pub fn open(simulation: &Simulation, nickname: &str, bind: IpAddr) -> io::Result<Self> {
        let nickname = check_nickname(nickname).map_err(io::Error::other)?;
        let (listener, udp, port) = listen(bind)?;
        listener.set_nonblocking(true)?;
        udp.set_read_timeout(Some(Duration::from_millis(100)))?;
        let door = simulation.door();
        let shared = Arc::new(Shared {
            code: new_code(),
            id: random(),
            nickname: nickname.clone(),
            guests: Mutex::default(),
            places: Mutex::default(),
            chat: Mutex::default(),
            connections: AtomicUsize::new(0),
            online: AtomicUsize::new(0),
            sent: AtomicU64::new(0),
            stop: AtomicBool::new(false),
            door,
        });
        let run = |name: &str, body: Box<dyn FnOnce() + Send>| {
            thread::Builder::new().name(name.into()).spawn(body)
        };
        let (a, b) = (shared.clone(), shared.clone());
        let threads = vec![
            run("di-net-accept", Box::new(move || accept(&a, &listener)))?,
            run(
                "di-net-find",
                Box::new(move || {
                    while !b.stop.load(Ordering::Relaxed) {
                        discovery::answer(&udp, || b.about(port));
                    }
                }),
            )?,
        ];
        shared.door.send(Remote::Open(nickname)).map_err(|e| {
            shared.stop.store(true, Ordering::Relaxed);
            io::Error::other(e)
        })?;
        Ok(Self {
            shared,
            port,
            threads,
        })
    }

    /// Код, который хозяин называет друзьям.
    pub fn code(&self) -> &str {
        &self.shared.code
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Друзей в игре.
    pub fn guests(&self) -> usize {
        self.shared.online.load(Ordering::Relaxed)
    }

    /// Сколько байт отправлено всем друзьям.
    pub fn sent(&self) -> u64 {
        self.shared.sent.load(Ordering::Relaxed)
    }

    /// Где персонаж хозяина.
    pub fn place(&self, player: CompanyId, place: Place) {
        self.shared.places.lock().unwrap().set(player, Some(place));
    }

    /// Где персонажи всех игроков, кроме `player`.
    pub fn places(&self, player: CompanyId) -> Vec<(CompanyId, Place)> {
        self.shared.places_without(player).1
    }

    /// Последние строки чата.
    pub fn chat(&self) -> Lines {
        self.shared.chat.lock().unwrap().lines.clone()
    }

    /// Сообщение хозяина.
    pub fn say(&self, text: &str) -> Result<(), Phrase> {
        let latest = self.shared.door.latest();
        let player = latest.ok_or(Key("Партия ещё загружается"))?.game.player;
        self.shared.say(player, text)
    }

    /// Запретить игроку чат или вернуть. Действует, пока партия открыта, и после возвращения игрока,
    /// даже под другим именем.
    pub fn mute(&self, player: CompanyId, on: bool) {
        let (name, key) = self.shared.who(player);
        let mut chat = self.shared.chat.lock().unwrap();
        let changed = if on {
            chat.muted.insert(key)
        } else {
            chat.muted.remove(&key)
        };
        if changed {
            chat.tell(if on {
                phrase!("Хозяин отключил чат игроку {name}", name)
            } else {
                phrase!("Хозяин вернул чат игроку {name}", name)
            });
        }
    }

    pub fn is_muted(&self, player: CompanyId) -> bool {
        let (_, key) = self.shared.who(player);
        self.shared.chat.lock().unwrap().muted.contains(&key)
    }
}

impl Drop for Host {
    /// Закрыть партию для друзей: попрощаться и освободить порт. Сама партия продолжается.
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        for guest in &*self.shared.guests.lock().unwrap() {
            guest.outbox.close(Key("Хозяин закрыл партию"));
        }
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
        // прощание уходит за миллисекунды; у кого сеть стоит, того не ждём
        let until = Instant::now() + Duration::from_millis(700);
        let guests = std::mem::take(&mut *self.shared.guests.lock().unwrap());
        for guest in guests {
            while !guest.writer.is_finished() && Instant::now() < until {
                thread::sleep(Duration::from_millis(5));
            }
            let _ = guest.stream.shutdown(Shutdown::Both);
        }
        self.shared.door.insist(Remote::Close);
    }
}

/// Первый порт ряда, свободный и для входа, и для поиска.
fn listen(bind: IpAddr) -> io::Result<(TcpListener, UdpSocket, u16)> {
    let mut last = io::Error::other(phrase!("Нет свободного порта"));
    for port in PORTS {
        let both = TcpListener::bind((bind, port))
            .and_then(|tcp| Ok((tcp, UdpSocket::bind((bind, port))?, port)));
        match both {
            Ok(both) => return Ok(both),
            Err(e) => last = e,
        }
    }
    Err(last)
}

impl Shared {
    fn about(&self, port: u16) -> discovery::About {
        discovery::About {
            id: self.id,
            data: *FINGERPRINT,
            host: self.nickname.clone(),
            players: self.online.load(Ordering::Relaxed) as u8 + 1,
            port,
        }
    }

    fn places_without(&self, player: CompanyId) -> (u64, Vec<(CompanyId, Place)>) {
        let places = self.places.lock().unwrap();
        let list = places.list.iter().filter(|(id, _)| **id != player);
        (places.version, list.map(|(id, p)| (*id, *p)).collect())
    }

    /// Имя, под которым игрок записан в партии, и его ключ; у хозяина ключ нулевой.
    fn who(&self, player: CompanyId) -> (String, Token) {
        let latest = self.door.latest();
        let seat = latest.as_ref().and_then(|s| {
            let mut seats = s.game.seats.iter();
            seats.find(|seat| seat.player == player)
        });
        seat.map_or((self.nickname.clone(), Token::default()), |s| {
            (s.nickname.clone(), s.token)
        })
    }

    fn say(&self, player: CompanyId, text: &str) -> Result<(), Phrase> {
        let (name, key) = self.who(player);
        let mut chat = self.chat.lock().unwrap();
        chat.say(key, (player, name), text)
    }

    fn visit(&self, player: CompanyId, what: Key) {
        let (name, key) = self.who(player);
        self.chat
            .lock()
            .unwrap()
            .visit(key, Phrase::new(what.0, [("name", name.into())]));
    }
}

fn accept(shared: &Arc<Shared>, listener: &TcpListener) {
    while !shared.stop.load(Ordering::Relaxed) {
        let Ok((stream, _)) = listener.accept() else {
            thread::sleep(Duration::from_millis(20));
            continue;
        };
        if shared.connections.fetch_add(1, Ordering::Relaxed) >= CONNECTIONS {
            shared.connections.fetch_sub(1, Ordering::Relaxed);
            continue;
        }
        let own = shared.clone();
        let serve = move || {
            // обрыв и чужие байты — обычное дело: соединение просто закрывается
            let _ = serve(&own, stream);
            own.connections.fetch_sub(1, Ordering::Relaxed);
        };
        let thread = thread::Builder::new().name("di-net-guest".into());
        if thread.spawn(serve).is_err() {
            shared.connections.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

/// Чтение, которое целиком должно уложиться в срок: по байту в секунду место не занять.
struct Hurry<'a> {
    stream: &'a TcpStream,
    until: Instant,
}

impl Read for Hurry<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let left = self.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(ErrorKind::TimedOut.into());
        }
        self.stream.set_read_timeout(Some(left))?;
        self.stream.read(buf)
    }
}

/// Один друг: вход, затем его команды до разрыва.
fn serve(shared: &Arc<Shared>, mut stream: TcpStream) -> io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_nodelay(true)?;
    stream.set_write_timeout(Some(SILENCE))?;
    let mut hurry = Hurry {
        stream: &stream,
        until: Instant::now() + GREETING,
    };
    let (hello, _) = read_frame::<Hello>(&mut hurry, MAX_GREETING)?;
    let (player, outbox) = match enter(shared, &hello, &stream) {
        Ok(entered) => entered,
        Err(reason) => {
            write_frame(&mut stream, &Err::<CompanyId, _>(reason))?;
            return stream.shutdown(Shutdown::Write);
        }
    };
    stream.set_read_timeout(Some(SILENCE))?;
    let result = obey(shared, player, &outbox, &mut stream);
    if result
        .as_ref()
        .is_err_and(|e| e.kind() == ErrorKind::InvalidData)
    {
        outbox.close(Key("Хозяин не понял сообщение игры"));
    }
    // Место освобождает только то соединение, которое его ещё занимает.
    let mut guests = shared.guests.lock().unwrap();
    if let Some(i) = guests.iter().position(|g| Arc::ptr_eq(&g.outbox, &outbox)) {
        guests.remove(i);
        shared.gone(player, guests.len());
        shared.visit(player, Key("{name} больше не в игре"));
        shared.door.insist(Remote::Leave(player));
    }
    outbox.close(Phrase::EMPTY);
    Ok(())
}

impl Shared {
    fn gone(&self, player: CompanyId, left: usize) {
        self.online.store(left, Ordering::Relaxed);
        self.places.lock().unwrap().set(player, None);
    }
}

/// Проверить гостя, посадить его в партию и начать рассылку.
fn enter(
    shared: &Arc<Shared>,
    hello: &Hello,
    stream: &TcpStream,
) -> Result<(CompanyId, Arc<Outbox>), Phrase> {
    if (hello.protocol, hello.data) != (PROTOCOL, *FINGERPRINT) {
        // у гостя другая сборка: слова понятнее ей, чем ключ с данными
        return Err(Phrase::raw(OUTDATED.0));
    }
    let nickname = check_nickname(&hello.nickname)?;
    if clean_code(&hello.code) != shared.code {
        thread::sleep(WRONG_CODE);
        return Err(phrase!("Неверный код входа"));
    }
    let broken = |e: io::Error| Phrase::from(e);
    let (writing, own) = (
        stream.try_clone().map_err(broken)?,
        stream.try_clone().map_err(broken)?,
    );
    let mut guests = shared.guests.lock().unwrap();
    if shared.stop.load(Ordering::Relaxed) {
        return Err(phrase!("Хозяин закрыл партию"));
    }
    let (answer, joined) = mpsc::channel();
    shared.door.send(Remote::Join {
        nickname,
        token: hello.token,
        answer: Box::new(move |reply| {
            let _ = answer.send(reply);
        }),
    })?;
    let player = joined.recv().map_err(|_| Key("Партия закрыта"))??;
    let back = guests.iter().position(|g| g.player == player);
    if back.is_none() && guests.len() + 1 >= MAX_PLAYERS {
        shared.door.insist(Remote::Leave(player));
        return Err(phrase!("В игре уже нет мест"));
    }
    if let Some(i) = back {
        // тот же игрок вошёл снова: прежнее соединение, скорее всего, уже мёртвое
        let old = guests.remove(i);
        old.outbox.close(Key("Вы вошли в партию с другого окна"));
        let _ = old.stream.shutdown(Shutdown::Read);
    }
    let outbox = Arc::new(Outbox::default());
    let writer = {
        let (shared, outbox) = (shared.clone(), outbox.clone());
        thread::Builder::new()
            .name("di-net-writer".into())
            .spawn(move || {
                let mut stream = writing;
                let _ = send(&shared, player, &outbox, &mut stream);
                let _ = stream.shutdown(Shutdown::Both);
            })
    };
    match writer {
        Ok(writer) => guests.push(Guest {
            player,
            outbox: outbox.clone(),
            stream: own,
            writer,
        }),
        Err(e) => {
            shared.door.insist(Remote::Leave(player));
            return Err(e.into());
        }
    }
    shared.online.store(guests.len(), Ordering::Relaxed);
    if back.is_none() {
        shared.visit(player, Key("{name} теперь в игре"));
    }
    Ok((player, outbox))
}

/// Выполнять просьбы игрока, пока он на связи.
fn obey(
    shared: &Shared,
    player: CompanyId,
    outbox: &Arc<Outbox>,
    stream: &mut TcpStream,
) -> io::Result<()> {
    let (mut budget, mut last) = (BURST, Instant::now());
    loop {
        let (message, _) = read_frame::<ToHost>(stream, MAX_REQUEST)?;
        budget = (budget + last.elapsed().as_secs_f64() * RATE).min(BURST);
        last = Instant::now();
        budget -= match &message {
            ToHost::Logo(bytes) if bytes.len() > SMALL => HEAVY,
            ToHost::Command(_) | ToHost::Chat(_) | ToHost::Logo(_) => 1.0,
            _ => LIGHT,
        };
        if budget < 0.0 {
            thread::sleep(Duration::from_secs_f64(-budget / RATE));
        }
        match message {
            ToHost::Command(action) => {
                let reply = outbox.clone();
                let sent = shared.door.send(Remote::Act {
                    player,
                    action,
                    answer: Box::new(move |r| reply.push(ToClient::Reply(r))),
                });
                if let Err(e) = sent {
                    outbox.push(ToClient::Reply(Err(e)));
                }
            }
            ToHost::Place(place) if place.sane() => {
                let mut places = shared.places.lock().unwrap();
                places.set(player, Some(place));
            }
            ToHost::Place(_) => return Err(invalid(Key("Неверная точка персонажа"))),
            ToHost::Pulse => {}
            ToHost::Chat(text) => {
                if let Err(e) = shared.say(player, &text) {
                    outbox.push(ToClient::ChatRefused(e));
                }
            }
            // негодный логотип — не повод прощаться: у компании будет стандартный
            ToHost::Logo(bytes) => {
                let logo = Logo::read(&bytes).unwrap_or_else(|| Logo::standard(player));
                shared.door.logos().set(player, logo);
            }
        }
    }
}

/// Рассылка одному игроку: изменения партии, ответы на команды, места других игроков.
fn send(
    shared: &Shared,
    player: CompanyId,
    outbox: &Outbox,
    stream: &mut TcpStream,
) -> io::Result<()> {
    let count = |n: usize| shared.sent.fetch_add(n as u64, Ordering::Relaxed);
    count(write_frame(stream, &Ok::<_, Phrase>(player))?);
    let mut known = Parts::new();
    let mut shown = None;
    let (mut version, mut read, mut logos) = (0, 0, 0);
    let now = Instant::now();
    let (mut refreshed, mut moved, mut spoke) = (now - REFRESH, now - STEP, now);
    loop {
        let (messages, closed) = {
            let mut queue = outbox.queue.lock().unwrap();
            if queue.0.is_empty() {
                (queue, _) = outbox.ready.wait_timeout(queue, STEP / 2).unwrap();
            }
            (std::mem::take(&mut queue.0), queue.1)
        };
        let (last, changed) = shared.door.logos().since(logos);
        logos = last;
        for (id, logo) in changed.into_iter().filter(|_| !closed) {
            let message = ToClient::Logo(id, logo.to_bytes());
            count(write_frame(stream, &message)?);
            spoke = Instant::now();
        }
        // ответ на команду приходит не раньше её последствий
        if (!messages.is_empty() || refreshed.elapsed() >= REFRESH)
            && !closed
            && let Some(latest) = shared.door.latest()
            && shown.as_ref().is_none_or(|old| !Arc::ptr_eq(old, &latest))
        {
            if let Some(parts) = split(&latest.game, player) {
                let packed = pack(&known, &parts, latest.pace)?;
                count(write_frame(stream, &ToClient::Game(packed))?);
                known = parts;
                (refreshed, spoke) = (Instant::now(), Instant::now());
            }
            shown = Some(latest);
        }
        for message in messages {
            count(write_frame(stream, &message)?);
            spoke = Instant::now();
        }
        if closed {
            return Ok(());
        }
        let chat = shared.chat.lock().unwrap().since(read);
        if let Some((last, lines)) = chat {
            count(write_frame(stream, &ToClient::Chat(lines))?);
            (read, spoke) = (last, Instant::now());
        }
        if moved.elapsed() >= STEP {
            let (new, list) = shared.places_without(player);
            if new != version {
                count(write_frame(stream, &ToClient::Places(list))?);
                (version, spoke) = (new, Instant::now());
            }
            moved = Instant::now();
        }
        if spoke.elapsed() >= PULSE {
            count(write_frame(stream, &ToClient::Pulse)?);
            spoke = Instant::now();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Country, save::Slot, save::Store};
    use bevy_tasks::{ComputeTaskPool, TaskPoolBuilder};
    use std::net::Ipv4Addr;

    /// Друг вошёл и перестал читать: игра идёт, а закрытие партии его не ждёт.
    #[test]
    fn a_stalled_guest_slows_nobody() {
        let pool = ComputeTaskPool::get_or_init(|| TaskPoolBuilder::new().num_threads(4).build());
        let country = Arc::new(Country::new(pool));
        let dir = std::env::temp_dir().join(format!("di-stall-{}", std::process::id()));
        let sim = Simulation::start(country, Store::new(&dir), Slot::FIRST, None).unwrap();
        let host = Host::open(&sim, "Алиса", Ipv4Addr::LOCALHOST.into()).unwrap();
        let mut stalled = TcpStream::connect((Ipv4Addr::LOCALHOST, host.port())).unwrap();
        let hello = Hello {
            protocol: PROTOCOL,
            data: *FINGERPRINT,
            nickname: "Боб".into(),
            token: [3; 16],
            code: host.code().into(),
        };
        write_frame(&mut stalled, &hello).unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        let day = || sim.snapshot().map_or(0, |s| s.game.world.cities.day);
        // много больших сообщений, которые никто не читает
        let start = loop {
            assert!(Instant::now() < until);
            if let Some(guest) = shared_guest(&host) {
                for _ in 0..40 {
                    guest.push(ToClient::Game(vec![0; 1 << 20]));
                }
                break day();
            }
            thread::sleep(Duration::from_millis(5));
        };
        while day() < start + 2 {
            assert!(Instant::now() < until, "дни не идут");
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(host.guests(), 1);
        let closing = Instant::now();
        drop(host);
        assert!(closing.elapsed() < Duration::from_secs(2));
        drop(sim);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Испорченный чат рвёт только своё соединение, прежняя версия игры получает понятный отказ.
    #[test]
    fn broken_chat_and_old_versions() {
        let pool = ComputeTaskPool::get_or_init(|| TaskPoolBuilder::new().num_threads(4).build());
        let country = Arc::new(Country::new(pool));
        let dir = std::env::temp_dir().join(format!("di-chat-{}", std::process::id()));
        let sim = Simulation::start(country, Store::new(&dir), Slot::FIRST, None).unwrap();
        let host = Host::open(&sim, "Алиса", Ipv4Addr::LOCALHOST.into()).unwrap();
        let enter = |protocol, data| {
            let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, host.port())).unwrap();
            stream.set_read_timeout(Some(SILENCE)).unwrap();
            let hello = Hello {
                protocol,
                data,
                nickname: "Боб".into(),
                token: [3; 16],
                code: host.code().into(),
            };
            write_frame(&mut stream, &hello).unwrap();
            let answer = read_frame::<Result<CompanyId, Phrase>>(&mut stream, MAX_GREETING);
            (stream, answer.unwrap().0)
        };
        for (protocol, data) in [(PROTOCOL - 1, *FINGERPRINT), (PROTOCOL, 0)] {
            assert!(enter(protocol, data).1.unwrap_err().ru().contains("версия"));
        }
        // номер варианта «чат»: из правильного сообщения
        let chat = postcard::to_allocvec(&ToHost::Chat(String::new())).unwrap()[0];
        for body in [
            vec![chat, 2, 0xff, 0xfe], // не UTF-8
            vec![chat, 200, 1, b'a'],  // длина больше сообщения
            vec![chat],                // длины нет
            vec![0; MAX_REQUEST + 1],  // слишком длинное
            vec![chat, 1, b'a', b'b'], // лишний байт
        ] {
            let (mut stream, player) = enter(PROTOCOL, *FINGERPRINT);
            player.unwrap();
            let mut frame = (body.len() as u32).to_le_bytes().to_vec();
            frame.extend(body);
            stream.write_all(&frame).unwrap();
            let reason = loop {
                match read_frame::<ToClient>(&mut stream, MAX_FRAME) {
                    Ok((ToClient::Closed(reason), _)) => break reason,
                    Ok(_) => {}
                    // непрочитанный хвост слишком длинного сообщения рвёт связь раньше прощания
                    Err(e) => break e.into(),
                }
            };
            assert!(!reason.is_empty());
        }
        assert!(host.chat().iter().all(|l| l.author.is_none()));
        host.say("Я на месте").unwrap();
        drop((host, sim));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Негодный логотип заменяется стандартным, а связь и партия живут дальше.
    #[test]
    fn a_bad_logo_never_ends_the_game() {
        let pool = ComputeTaskPool::get_or_init(|| TaskPoolBuilder::new().num_threads(4).build());
        let country = Arc::new(Country::new(pool));
        let dir = std::env::temp_dir().join(format!("di-net-logo-{}", std::process::id()));
        let sim = Simulation::start(country, Store::new(&dir), Slot::FIRST, None).unwrap();
        let host = Host::open(&sim, "Алиса", Ipv4Addr::LOCALHOST.into()).unwrap();
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, host.port())).unwrap();
        stream.set_read_timeout(Some(SILENCE)).unwrap();
        let hello = Hello {
            protocol: PROTOCOL,
            data: *FINGERPRINT,
            nickname: "Боб".into(),
            token: [3; 16],
            code: host.code().into(),
        };
        write_frame(&mut stream, &hello).unwrap();
        let answer = read_frame::<Result<CompanyId, Phrase>>(&mut stream, MAX_GREETING);
        let bob = answer.unwrap().0.unwrap();
        let good = Logo::own(vec![200; crate::logo::PIXELS]).unwrap();
        // заголовок PNG с огромными размерами, недобор точек, несуществующий значок, пустота
        let bomb =
            b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\xff\xff\xff\xff\xff\xff\xff\xff\x08\x06".to_vec();
        let short = good.to_bytes()[..1000].to_vec();
        for bad in [bomb, short, vec![0, 250, 250], vec![]] {
            for (sent, expected) in [(good.to_bytes(), &good), (bad, &Logo::standard(bob))] {
                write_frame(&mut stream, &ToHost::Logo(sent)).unwrap();
                loop {
                    match read_frame::<ToClient>(&mut stream, MAX_FRAME).unwrap().0 {
                        ToClient::Logo(id, bytes) if id == bob => {
                            assert_eq!(Logo::read(&bytes).as_ref(), Some(expected));
                            break;
                        }
                        ToClient::Closed(reason) => panic!("{reason}"),
                        _ => {}
                    }
                }
            }
        }
        assert_eq!(host.guests(), 1);
        drop((host, sim));
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn shared_guest(host: &Host) -> Option<Arc<Outbox>> {
        let guests = host.shared.guests.lock().unwrap();
        guests.first().map(|g| g.outbox.clone())
    }
}
