//! Друг в сетевой партии. Для окна он устроен как [`Simulation`](crate::simulation::Simulation):
//! команды уходят без ожидания, последний снимок забирается готовым. Мир здесь не считается.
//! Настройки экрана и звука у каждого свои: хозяину они не уходят.

use di_lang::{Key, Phrase, phrase};
use std::io::{self, ErrorKind};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use super::parts::{Parts, join, unpack};
use super::*;
use crate::logo::{Logo, Logos};
use crate::settings::Settings;
use crate::simulation::{Event, Snapshot};
use crate::{Country, Game};

/// Столько ждём ответа на вход.
const ANSWER: Duration = Duration::from_secs(8);
/// Потерянную связь восстанавливаем столько и с такими перерывами.
const PATIENCE: Duration = Duration::from_secs(60);
const RETRY: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Connecting,
    Playing,
    /// Связь пропала, игра подключается снова.
    Lost,
}

pub struct Client {
    shared: Arc<Shared>,
    events: Mutex<Receiver<Event>>,
}

struct Shared {
    address: String,
    hello: Hello,
    country: Arc<Country>,
    latest: Mutex<Option<Arc<Snapshot>>>,
    places: Mutex<Vec<(CompanyId, Place)>>,
    chat: Mutex<Lines>,
    logos: Arc<Logos>,
    /// Почему хозяин не принял последнее сообщение.
    refused: Mutex<Option<Phrase>>,
    status: Mutex<Status>,
    /// Куда писать сообщения хозяину, пока есть связь.
    out: Mutex<Option<SyncSender<ToHost>>>,
    stream: Mutex<Option<TcpStream>>,
    local: Mutex<Local>,
    events: Sender<Event>,
    received: AtomicU64,
    stop: AtomicBool,
}

/// Настройки этого игрока вместо настроек хозяина.
#[derive(Default)]
struct Local {
    settings: Settings,
    vsync: Option<bool>,
}

impl Local {
    fn apply(&self, game: &mut Game) {
        game.settings = self.settings.clone();
        game.vsync = self.vsync.unwrap_or(game.vsync);
    }
}

/// Чем кончилось одно соединение.
enum End {
    /// Продолжать незачем: отказ хозяина или он закрыл партию.
    Final(Phrase),
    Lost,
}

impl From<io::Error> for End {
    fn from(e: io::Error) -> Self {
        // партия от хозяина не читается: новая попытка не поможет
        if e.kind() == ErrorKind::InvalidData {
            Self::Final(phrase!(
                "{reason}. Проверьте, что версии игры одинаковы",
                reason = Phrase::from(e)
            ))
        } else {
            Self::Lost
        }
    }
}

impl Client {
    /// Подключиться к хозяину. Соединение идёт в фоне: готовность, отказ и конец партии приходят
    /// событиями [`Event::Ready`] и [`Event::Closed`]. Порт в адресе необязателен.
    pub fn connect(
        address: &str,
        nickname: &str,
        token: Token,
        code: &str,
        country: Arc<Country>,
    ) -> Result<Self, Phrase> {
        let address = address.trim();
        if address.is_empty() {
            return Err(phrase!("Введите адрес хозяина"));
        }
        let address = if address.contains(':') {
            address.into()
        } else {
            format!("{address}:{}", PORTS.start)
        };
        let code = clean_code(code);
        if code.len() != CODE {
            return Err(phrase!("Код входа — {code} букв и цифр", code = CODE));
        }
        let hello = Hello {
            protocol: PROTOCOL,
            data: *FINGERPRINT,
            nickname: check_nickname(nickname)?,
            token,
            code,
        };
        let (events, received) = mpsc::channel();
        let shared = Arc::new(Shared {
            address,
            hello,
            country,
            latest: Mutex::default(),
            places: Mutex::default(),
            chat: Mutex::default(),
            logos: Arc::default(),
            refused: Mutex::default(),
            status: Mutex::default(),
            out: Mutex::default(),
            stream: Mutex::default(),
            local: Mutex::default(),
            events,
            received: AtomicU64::new(0),
            stop: AtomicBool::new(false),
        });
        let own = shared.clone();
        thread::Builder::new()
            .name("di-net-client".into())
            .spawn(move || own.run())
            .map_err(Phrase::from)?;
        Ok(Self {
            shared,
            events: Mutex::new(received),
        })
    }

    pub fn snapshot(&self) -> Option<Arc<Snapshot>> {
        self.shared.latest.try_lock().ok()?.clone()
    }

    pub fn event(&self) -> Option<Event> {
        self.events.try_lock().ok()?.try_recv().ok()
    }

    pub fn status(&self) -> Status {
        *self.shared.status.lock().unwrap()
    }

    /// Где персонажи других игроков.
    pub fn places(&self) -> Vec<(CompanyId, Place)> {
        self.shared.places.lock().unwrap().clone()
    }

    /// Сколько байт пришло от хозяина.
    pub fn received(&self) -> u64 {
        self.shared.received.load(Ordering::Relaxed)
    }

    /// Где свой персонаж. Потерянная точка не беда: скоро будет следующая.
    pub fn place(&self, place: Place) {
        let _ = self.post(ToHost::Place(place));
    }

    /// Последние строки чата.
    pub fn chat(&self) -> Lines {
        self.shared.chat.lock().unwrap().clone()
    }

    /// Отказ хозяина принять сообщение; забирается один раз.
    pub fn refusal(&self) -> Option<Phrase> {
        self.shared.refused.lock().unwrap().take()
    }

    /// Сообщение всем. Отказ хозяина приходит позже: [`Self::refusal`].
    pub fn say(&self, text: &str) -> Result<(), Phrase> {
        let text = text.chars().take(CHAT_TEXT).collect();
        self.post(ToHost::Chat(text))
    }

    /// Логотипы компаний, как их разослал хозяин.
    pub fn logos(&self) -> &Arc<Logos> {
        &self.shared.logos
    }

    /// Сменить логотип своей компании. Виден он станет, когда хозяин его разошлёт.
    pub fn set_logo(&self, logo: &Logo) -> Result<(), Phrase> {
        self.post(ToHost::Logo(logo.to_bytes()))
    }

    pub fn send(&self, action: Command) -> Result<(), Phrase> {
        let done = match action {
            Command::Vsync(on) => {
                self.shared.local.lock().unwrap().vsync = Some(on);
                Key("Синхронизация изменена")
            }
            Command::Settings { settings, vsync } => {
                *self.shared.local.lock().unwrap() = Local {
                    settings: settings.sanitized(),
                    vsync: Some(vsync),
                };
                Key("Настройки сохранены")
            }
            action => return self.post(ToHost::Command(action)),
        };
        // новый снимок с местными настройками: окно увидит изменение
        let mut latest = self.shared.latest.lock().unwrap();
        if let Some(old) = latest.take() {
            let mut game = (*old.game).clone();
            self.shared.local.lock().unwrap().apply(&mut game);
            *latest = Some(Arc::new(Snapshot {
                game: Arc::new(game),
                pace: old.pace,
            }));
        }
        let _ = self.shared.events.send(Event::Reply(Ok(done.into())));
        Ok(())
    }

    fn post(&self, message: ToHost) -> Result<(), Phrase> {
        let out = self.shared.out.lock().unwrap();
        let sent = out.as_ref().map(|out| out.try_send(message));
        match sent {
            Some(Ok(())) => Ok(()),
            Some(Err(mpsc::TrySendError::Full(_))) => Err(phrase!("Сеть не успевает за командами")),
            _ => Err(phrase!("Нет связи с хозяином партии")),
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(stream) = &*self.shared.stream.lock().unwrap() {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

impl Shared {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    fn run(self: Arc<Self>) {
        let mut give_up = None;
        let reason = loop {
            let end = self.visit().err().unwrap_or(End::Lost);
            self.out.lock().unwrap().take();
            self.places.lock().unwrap().clear();
            if self.stopped() {
                return;
            }
            if let End::Final(reason) = end {
                break reason;
            }
            let mut status = self.status.lock().unwrap();
            match *status {
                Status::Connecting => {
                    break phrase!("Хозяин не отвечает. Проверьте адрес и брандмауэр у хозяина");
                }
                Status::Playing => {
                    *status = Status::Lost;
                    give_up = Some(Instant::now() + PATIENCE);
                }
                Status::Lost => {}
            }
            drop(status);
            if give_up.is_some_and(|t| Instant::now() > t) {
                break phrase!("Связь с хозяином потеряна");
            }
            thread::sleep(RETRY);
        };
        let _ = self.events.send(Event::Closed(reason));
    }

    /// Одно соединение от входа до разрыва.
    fn visit(self: &Arc<Self>) -> Result<(), End> {
        let mut stream = None;
        for address in self.address.to_socket_addrs().map_err(|_| {
            // имя не найдено: при первом входе это ошибка в адресе
            End::Lost
        })? {
            stream = TcpStream::connect_timeout(&address, ANSWER / 2).ok();
            if stream.is_some() {
                break;
            }
        }
        let mut stream = stream.ok_or(End::Lost)?;
        stream.set_nodelay(true)?;
        stream.set_write_timeout(Some(SILENCE))?;
        *self.stream.lock().unwrap() = Some(stream.try_clone()?);
        if self.stopped() {
            return Err(End::Lost);
        }
        write_frame(&mut stream, &self.hello)?;
        stream.set_read_timeout(Some(ANSWER))?;
        let (entered, _) = read_frame::<Result<CompanyId, Phrase>>(&mut stream, MAX_GREETING)?;
        entered.map_err(|reason| {
            let outdated = reason == Phrase::raw(OUTDATED.0);
            End::Final(if outdated { OUTDATED.into() } else { reason })
        })?;
        stream.set_read_timeout(Some(SILENCE))?;

        let (out, messages) = mpsc::sync_channel(256);
        let writing = stream.try_clone()?;
        thread::Builder::new()
            .name("di-net-writer".into())
            .spawn(move || write(writing, &messages))?;
        *self.out.lock().unwrap() = Some(out);

        let mut parts = Parts::new();
        loop {
            let (message, size) = read_frame::<ToClient>(&mut stream, MAX_FRAME)?;
            // `shutdown` у копии сокета в Windows иногда отвечает «не подключён» и связь не рвёт
            if self.stopped() {
                return Err(End::Lost);
            }
            self.received.fetch_add(size as u64, Ordering::Relaxed);
            match message {
                ToClient::Game(packed) => {
                    let pace = unpack(&mut parts, &packed)?;
                    let snapshot = join(&parts, pace, &self.country)?;
                    self.show(snapshot);
                }
                ToClient::Reply(reply) => {
                    let _ = self.events.send(Event::Reply(reply));
                }
                ToClient::Places(mut list) => {
                    list.retain(|(_, place)| place.sane());
                    *self.places.lock().unwrap() = list;
                }
                ToClient::Pulse => {}
                ToClient::Chat(new) => chat::receive(&self.chat, new),
                ToClient::ChatRefused(reason) => {
                    let reason = reason.map_text(&|t| chat::cut(t, CHAT_TEXT));
                    *self.refused.lock().unwrap() = Some(reason);
                }
                ToClient::Logo(id, bytes) => {
                    let logo = Logo::read(&bytes).unwrap_or_else(|| Logo::standard(id));
                    self.logos.set(id, logo);
                }
                ToClient::Closed(reason) => return Err(End::Final(reason)),
            }
        }
    }

    fn show(&self, snapshot: Snapshot) {
        let mut game = Arc::unwrap_or_clone(snapshot.game);
        let mut latest = self.latest.lock().unwrap();
        self.local.lock().unwrap().apply(&mut game);
        let old = latest.replace(Arc::new(Snapshot {
            game: Arc::new(game),
            pace: snapshot.pace,
        }));
        drop(latest);
        let mut status = self.status.lock().unwrap();
        if *status == Status::Connecting {
            let _ = self.events.send(Event::Ready { recovered: false });
        }
        *status = Status::Playing;
        drop((status, old));
    }
}

fn write(mut stream: TcpStream, messages: &Receiver<ToHost>) {
    loop {
        let message = match messages.recv_timeout(PULSE) {
            Ok(message) => message,
            Err(RecvTimeoutError::Timeout) => ToHost::Pulse,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if write_frame(&mut stream, &message).is_err() {
            let _ = stream.shutdown(Shutdown::Both);
            return;
        }
    }
}
