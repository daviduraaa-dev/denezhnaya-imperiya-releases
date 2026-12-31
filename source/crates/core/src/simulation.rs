//! Один владелец мира в отдельном потоке. Очередь ограничена и содержит только действия,
//! дни задают часы. Кадр пробует забрать готовый снимок и никогда не ждёт расчёта.

use crate::{
    Command, Country, Game,
    affairs::{DEADLINE, STRIKE},
    clock::{Clock, LATE, Pace, Speed, WINDOW},
    command::Token,
    company::CompanyId,
    config::TICK_SECONDS,
    country::SEED,
    erase::Hold,
    finance::{MONTH, Reply},
    logo::Logos,
    save::{Slot, Store},
    setup::Setup,
};
use bevy_tasks::{ComputeTaskPool, IoTaskPool, Task, TaskPool, TaskPoolBuilder, block_on};
use di_lang::{Key, Phrase, phrase};
use std::collections::BTreeMap;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU32, AtomicU64, Ordering},
    mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub game: Arc<Game>,
    pub pace: Pace,
}

#[derive(Debug)]
pub enum Event {
    Ready {
        recovered: bool,
    },
    Reply(Reply),
    Saved(Result<u32, Phrase>),
    LoadError(Phrase),
    /// Партия хозяина закончилась для этого игрока: причина для меню.
    Closed(Phrase),
}

enum Request {
    Action(Command),
    Save,
    Remote(Remote),
    /// Дописать принятое и остановиться.
    Quit,
}

/// Ответ игроку, подключённому по сети. Вызывается в потоке расчёта и не должен ждать.
type Answer<T> = Box<dyn FnOnce(Result<T, Phrase>) + Send>;

/// Просьбы сервера сетевой партии.
pub(crate) enum Remote {
    /// Открыть партию для друзей: имя хозяина.
    Open(String),
    Close,
    Join {
        nickname: String,
        token: Token,
        answer: Answer<CompanyId>,
    },
    Leave(CompanyId),
    Act {
        player: CompanyId,
        action: Command,
        answer: Answer<Phrase>,
    },
}

/// Доступ сервера сетевой партии к расчёту. Партию он не держит: её закрывает [`Simulation`].
#[derive(Clone)]
pub(crate) struct Door {
    requests: SyncSender<Request>,
    shared: Arc<Shared>,
}

impl Door {
    pub fn send(&self, request: Remote) -> Result<(), Phrase> {
        enqueue(&self.requests, Request::Remote(request))
    }

    /// Просьба, которую нельзя потерять; ждёт места в очереди.
    pub fn insist(&self, request: Remote) {
        let _ = self.requests.send(Request::Remote(request));
    }

    pub fn latest(&self) -> Option<Arc<Snapshot>> {
        self.shared.latest.lock().unwrap().clone()
    }

    pub fn logos(&self) -> &Arc<Logos> {
        &self.shared.logos
    }
}

fn enqueue(requests: &SyncSender<Request>, request: Request) -> Result<(), Phrase> {
    requests.try_send(request).map_err(|e| match e {
        mpsc::TrySendError::Full(_) => phrase!("Слишком много команд"),
        mpsc::TrySendError::Disconnected(_) => phrase!("Расчёт игры остановлен"),
    })
}

#[derive(Default)]
struct Shared {
    latest: Mutex<Option<Arc<Snapshot>>>,
    frame_us: AtomicU64,
    /// Кадров с последней подстройки «Максимума» и сколько из них дольше [`LATE`].
    frames: AtomicU32,
    late: AtomicU32,
    logos: Arc<Logos>,
}

impl Shared {
    fn publish(&self, game: &Game, clock: &Clock) -> Arc<Game> {
        let game = Arc::new(game.clone());
        let snapshot = Arc::new(Snapshot {
            game: game.clone(),
            pace: clock.pace(),
        });
        let old = self.latest.lock().unwrap().replace(snapshot);
        drop(old);
        game
    }
}

pub struct Simulation {
    requests: SyncSender<Request>,
    events: Mutex<Receiver<Event>>,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    /// Пока партия открыта, удалить её нельзя.
    _hold: Hold,
}

impl Simulation {
    /// `new` — начать новую партию с этими настройками; `None` — продолжить сохранённую,
    /// а если ячейка пуста, начать с настройками по умолчанию.
    pub fn start(
        country: Arc<Country>,
        store: Store,
        slot: Slot,
        new: Option<Setup>,
    ) -> std::io::Result<Self> {
        Self::launch(country, store, slot, new, |g, country| {
            g.run_day(country, ComputeTaskPool::get())
        })
    }

    fn launch(
        country: Arc<Country>,
        store: Store,
        slot: Slot,
        new: Option<Setup>,
        step: impl FnMut(&mut Game, &Country) + Send + 'static,
    ) -> std::io::Result<Self> {
        let (requests, rx) = mpsc::sync_channel(128);
        let (tx, events) = mpsc::channel();
        let logos = Arc::new(Logos::stored(store.path(slot).with_extension("logos")));
        let hold = store.hold(slot);
        let shared = Arc::new(Shared {
            logos: logos.clone(),
            ..Shared::default()
        });
        let output = shared.clone();
        let thread = thread::Builder::new()
            .name("di-economy".into())
            .spawn(move || {
                // В игре оба пула уже созданы Bevy. В режиме без окна создаём их один раз.
                ComputeTaskPool::get_or_init(TaskPool::new);
                let io = IoTaskPool::get_or_init(|| TaskPoolBuilder::new().num_threads(1).build());
                let folder = store.clone();
                let map = country.clone();
                let result = match new {
                    Some(_) => Ok(None),
                    None => block_on(io.spawn(async move {
                        logos.load();
                        folder.load(slot, &map)
                    })),
                };
                let (game, recovered) = match result {
                    Ok(Some(save)) => (save.game, save.recovered),
                    Ok(None) => (
                        Game::with_setup(&country, SEED, &new.unwrap_or_default()),
                        false,
                    ),
                    Err(e) => {
                        let _ = tx.send(Event::LoadError(e.into()));
                        return;
                    }
                };
                // клетки городов ботов создаются сразу, а не посреди первого дня; после победы ботов
                // может не быть, но их место займут корпорации
                if !game.world.bots.is_empty() || game.world.setup.bots.total() > 0 {
                    country.prepare(ComputeTaskPool::get(), &crate::bots::CITIES);
                }
                let mut worker = Worker {
                    country,
                    store,
                    slot,
                    output,
                    events: tx,
                    writing: None,
                    written: None,
                    patience: None,
                };
                worker.run(game, rx, recovered, step);
            })?;
        Ok(Self {
            requests,
            events: Mutex::new(events),
            shared,
            thread: Some(thread),
            _hold: hold,
        })
    }

    pub fn snapshot(&self) -> Option<Arc<Snapshot>> {
        self.shared.latest.try_lock().ok()?.clone()
    }

    pub fn event(&self) -> Option<Event> {
        self.events.try_lock().ok()?.try_recv().ok()
    }

    pub fn send(&self, action: Command) -> Result<(), Phrase> {
        self.enqueue(Request::Action(action))
    }
    pub fn save(&self) -> Result<(), Phrase> {
        self.enqueue(Request::Save)
    }

    fn enqueue(&self, request: Request) -> Result<(), Phrase> {
        enqueue(&self.requests, request)
    }

    /// Логотипы компаний этой партии.
    pub fn logos(&self) -> &Arc<Logos> {
        &self.shared.logos
    }

    pub(crate) fn door(&self) -> Door {
        Door {
            requests: self.requests.clone(),
            shared: self.shared.clone(),
        }
    }

    /// Сглаживаем время кадра, чтобы единичная загрузка меша не меняла скорость. Среднее растёт
    /// с нуля: первый кадр программы длится сотни мс и о скорости игры не говорит.
    ///
    /// Ноль — кадр не в счёт: город закрыт экраном загрузки или окно хозяина свёрнуто.
    pub fn frame(&self, elapsed: Duration) {
        if !elapsed.is_zero() {
            self.shared.frames.fetch_add(1, Ordering::Relaxed);
            if elapsed > LATE {
                self.shared.late.fetch_add(1, Ordering::Relaxed);
            }
        }
        let micros = elapsed.as_micros().min(1_000_000) as u64;
        let old = self.shared.frame_us.load(Ordering::Relaxed);
        let value = (old * 31 + micros) / 32;
        self.shared.frame_us.store(value, Ordering::Relaxed);
    }
}

impl Drop for Simulation {
    fn drop(&mut self) {
        // Только при закрытии партии: дописать принятые команды и последнее сохранение.
        let _ = self.requests.send(Request::Quit);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        self.shared.logos.write();
    }
}

/// Автосохранения не чаще: на ×8 месяц длится дольше.
const AUTOSAVE: Duration = Duration::from_secs(10);

/// В игре по сети скорость задаёт хозяин, поэтому на ответ на ивент игроку даётся не меньше 40
/// настоящих секунд. Ещё секунда — на дорогу снимка и ответа.
const ANSWER_TIME: Duration = Duration::from_secs(41);
/// Столько же настоящего времени — на защиту от скупки: надо успеть собрать деньги.
const DEFENCE_TIME: Duration = Duration::from_secs(120);
/// Скупка в списке ожиданий; номера ивентов до этого не доходят.
const BID: u32 = u32::MAX;

/// Когда игроки сетевой партии увидели свои ивенты и скупку своей компании.
#[derive(Default)]
struct Patience(BTreeMap<(CompanyId, u32), Instant>);

impl Patience {
    /// Перед новым днём: дней до срока остаётся не меньше, чем нужно на ×1, чтобы прошло
    /// [`ANSWER_TIME`]. На быстрой скорости срок поэтому убывает ровно, день за три секунды.
    fn hold(&mut self, game: &mut Game, now: Instant) {
        let next = game.world.cities.day + 1;
        let players = game.seats.iter().map(|s| s.player).chain([game.player]);
        let mut seen = BTreeMap::new();
        for player in players {
            let company = &mut game.world.companies[player.index()];
            if company.away {
                continue;
            }
            let mut bids = game.world.rivalry.bids.iter_mut();
            if let Some(bid) = bids.find(|b| b.target == player) {
                let since = self.0.get(&(player, BID)).copied().unwrap_or(now);
                seen.insert((player, BID), since);
                let left = DEFENCE_TIME.saturating_sub(now - since).as_secs_f64() / TICK_SECONDS;
                bid.ends = bid.ends.max(next + left.ceil() as u32);
            }
            // забастовка кончается сама: её дни здесь не отодвинуть
            let open = company.affairs.open.iter_mut();
            for open in open.filter(|o| o.event != STRIKE) {
                let key = (player, open.id);
                let since = self.0.get(&key).copied().unwrap_or(now);
                seen.insert(key, since);
                let left = ANSWER_TIME.saturating_sub(now - since).as_secs_f64() / TICK_SECONDS;
                let latest = (next + left.ceil() as u32).saturating_sub(DEADLINE);
                open.day = open.day.max(latest);
            }
        }
        self.0 = seen;
    }

    /// Игрок вышел: когда вернётся, время на ответ начнётся заново.
    fn forget(&mut self, player: CompanyId) {
        self.0.retain(|(owner, _), _| *owner != player);
    }
}

struct Worker {
    country: Arc<Country>,
    store: Store,
    slot: Slot,
    output: Arc<Shared>,
    events: mpsc::Sender<Event>,
    writing: Option<Task<bool>>,
    /// Когда партию записывали последний раз.
    written: Option<Instant>,
    /// Есть, пока партия открыта для друзей.
    patience: Option<Patience>,
}

impl Worker {
    fn write(&mut self, game: Arc<Game>) {
        self.written = Some(Instant::now());
        let (store, slot, map, tx) = (
            self.store.clone(),
            self.slot,
            self.country.clone(),
            self.events.clone(),
        );
        self.writing = Some(IoTaskPool::get().spawn(async move {
            let result = store
                .save(slot, &game, &map)
                .map(|()| game.world.cities.day)
                .map_err(Phrase::from);
            let ok = result.is_ok();
            if tx.send(Event::Saved(result)).is_err() && !ok {
                eprintln!("Не удалось сохранить игру");
            }
            ok
        }));
    }

    /// Просьба сервера сетевой партии: изменилась ли партия и ответ, который отдают после снимка.
    fn remote(
        &mut self,
        game: &mut Game,
        request: Remote,
        now: Duration,
    ) -> (bool, Option<Box<dyn FnOnce()>>) {
        match request {
            Remote::Open(nickname) => {
                let company = &mut game.world.companies[game.player.index()];
                if company.name.is(Key("Моя компания")) {
                    company.name = phrase!("Компания {nickname}", nickname = &nickname);
                }
                game.nickname = nickname;
                self.patience = Some(Patience::default());
                (true, None)
            }
            Remote::Close => {
                self.patience = None;
                let players: Vec<_> = game.seats.iter().map(|s| s.player).collect();
                players.into_iter().for_each(|p| game.leave(p));
                (true, None)
            }
            Remote::Join {
                nickname,
                token,
                answer,
            } => {
                let reply = game.join(&nickname, token, now);
                (reply.is_ok(), Some(Box::new(|| answer(reply))))
            }
            Remote::Leave(player) => {
                if let Some(patience) = &mut self.patience {
                    patience.forget(player);
                }
                game.leave(player);
                (true, None)
            }
            Remote::Act {
                player,
                action,
                answer,
            } => {
                let reply = game.apply_as(player, &self.country, action, now);
                (reply.is_ok(), Some(Box::new(|| answer(reply))))
            }
        }
    }

    fn run(
        &mut self,
        mut game: Game,
        rx: Receiver<Request>,
        recovered: bool,
        mut step: impl FnMut(&mut Game, &Country),
    ) {
        let mut clock = Clock::new(game.speed);
        let mut latest = self.output.publish(&game, &clock);
        let _ = self.events.send(Event::Ready { recovered });
        let start = Instant::now();
        let mut last = start;
        let mut tuned = start;
        // сколько занял прошлый снимок: он тоже цена дня
        let mut published = Duration::ZERO;
        let mut dirty = recovered;
        let mut save = false;
        loop {
            if self.writing.as_ref().is_some_and(Task::is_finished) {
                dirty |= !block_on(self.writing.take().unwrap());
            }
            if save && self.writing.is_none() {
                self.write(latest.clone());
                dirty = false;
                save = false;
            }
            let wait = clock.remaining().unwrap_or(Duration::from_secs(60));
            let wait = if save {
                wait.min(Duration::from_millis(25))
            } else {
                wait
            };
            let request = rx.recv_timeout(wait.saturating_sub(last.elapsed()));
            if matches!(
                request,
                Ok(Request::Quit) | Err(RecvTimeoutError::Disconnected)
            ) {
                break;
            }
            let now = Instant::now();
            let tick = clock.advance(now - last);
            last = now;
            let mut changed = false;
            if tick {
                if let Some(patience) = &mut self.patience {
                    patience.hold(&mut game, now);
                }
                step(&mut game, &self.country);
                let frame = Duration::from_micros(self.output.frame_us.load(Ordering::Relaxed));
                clock.observe(now.elapsed() + published, frame);
                // на «Максимуме» месяц проходит за секунду: диск столько раз не дёргаем
                save |= game.world.cities.day.is_multiple_of(MONTH)
                    && self.written.is_none_or(|t| t.elapsed() >= AUTOSAVE);
                changed = true;
            }
            // замер начинается вместе с «Максимумом»: кадры паузы в него не входят
            let max = clock.pace().effective == Speed::Max;
            if !max || tick && now - tuned >= WINDOW {
                let frames = self.output.frames.swap(0, Ordering::Relaxed);
                let late = self.output.late.swap(0, Ordering::Relaxed);
                clock.tune(now - tuned, (frames > 0).then_some(late));
                tuned = now;
            }
            let (mut response, mut answer) = (None, None);
            match request {
                Ok(Request::Save) => save = true,
                Ok(Request::Action(action)) => {
                    let result = match action {
                        Command::Speed(speed) => clock
                            .select(speed)
                            .and_then(|()| game.apply(&self.country, action, start.elapsed())),
                        _ => game.apply(&self.country, action, start.elapsed()),
                    };
                    changed |= result.is_ok();
                    response = Some(result);
                }
                Ok(Request::Remote(remote)) => {
                    let done;
                    (done, answer) = self.remote(&mut game, remote, start.elapsed());
                    changed |= done;
                }
                Ok(Request::Quit) | Err(_) => {}
            }
            if changed {
                let begun = Instant::now();
                latest = self.output.publish(&game, &clock);
                published = begun.elapsed();
                dirty = true;
            }
            if let Some(answer) = answer {
                answer();
            }
            if let Some(result) = response {
                let _ = self.events.send(Event::Reply(result));
            }
            // Сверхдолгий день не создаёт серию догоняющих шагов.
            if tick && clock.remaining().is_some_and(|t| last.elapsed() >= t) {
                last = Instant::now();
            }
        }
        if let Some(job) = self.writing.take() {
            dirty |= !block_on(job);
        }
        if dirty || save {
            self.write(latest);
            if !block_on(self.writing.take().unwrap()) {
                eprintln!("Не удалось записать партию при выходе");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::affairs::{EventId, Open, Scene, Sector};
    use crate::{Building, country::CityId};

    fn event(day: u32) -> Open {
        let (sector, number) = (Sector::General, 0);
        let (kind, city) = (Building::Store, CityId(0));
        Open {
            id: 0,
            event: EventId { sector, number },
            scene: Scene { kind, city },
            day,
            turnover: 0.0,
        }
    }

    /// При любой скорости у каждого игрока сетевой партии есть 40 настоящих секунд на ответ,
    /// на обычной скорости это всего на день больше прежних 14. В одиночной игре срок считается только днями.
    #[test]
    fn players_have_real_time_to_answer() {
        let pool = TaskPoolBuilder::new().num_threads(2).build();
        let country = Country::new(&pool);
        let begin = Instant::now();
        // сколько дней и какое время ивенты хозяина и друга ждали ответа
        let wait = |interval: Duration, network: bool| {
            let mut game = Game::new(&country, SEED);
            let bob = game.join("Боб", [7; 16], Duration::ZERO).unwrap();
            let players = [game.player, bob];
            for player in players {
                let company = &mut game.world.companies[player.index()];
                company.affairs.open.push(event(game.world.cities.day));
            }
            let mut patience = Patience::default();
            let (mut days, mut now) = (0, begin);
            loop {
                now += interval;
                if network {
                    patience.hold(&mut game, now);
                }
                game.world.cities.day += 1;
                game.world.affairs_day(&country, bob);
                days += 1;
                let open = |p: &CompanyId| {
                    let company = &game.world.companies[p.index()];
                    company.affairs.open.iter().any(|o| o.id == 0)
                };
                assert_eq!(open(&players[0]), open(&bob));
                if !open(&bob) {
                    return (days, now - begin);
                }
            }
        };
        for speed in [Speed::Octuple, Speed::Max] {
            let interval = speed.interval().unwrap();
            let (_, time) = wait(interval, true);
            assert!(time >= Duration::from_secs(40), "{speed:?}: {time:?}");
            assert!(time < Duration::from_secs(43), "{speed:?}: {time:?}");
            assert_eq!(wait(interval, false).0, DEADLINE);
        }
        let slow = Speed::Normal.interval().unwrap();
        assert_eq!(wait(slow, true).0, DEADLINE + 1);
        assert_eq!(wait(slow, false).0, DEADLINE);
    }

    /// Расчёт сам придерживает сроки, пока партия открыта для друзей, и только тогда.
    #[test]
    fn only_an_open_game_holds_the_answers() {
        let dir = std::env::temp_dir().join(format!("di-answers-{}", std::process::id()));
        let pool = ComputeTaskPool::get_or_init(|| TaskPoolBuilder::new().num_threads(2).build());
        let country = Arc::new(Country::new(pool));
        let left = |shared: bool| {
            let store = Store::new(dir.join(shared.to_string()));
            let (tx, days) = mpsc::channel();
            let step = move |g: &mut Game, _: &Country| {
                let open = &mut g.world.companies[0].affairs.open;
                if open.is_empty() {
                    open.push(event(g.world.cities.day));
                }
                let deadline = open[0].deadline();
                g.world.cities.day += 1;
                let _ = tx.send(deadline - g.world.cities.day);
            };
            let new = Some(Setup::default());
            let sim = Simulation::launch(country.clone(), store, Slot::FIRST, new, step).unwrap();
            if shared {
                sim.door().insist(Remote::Open("Алиса".into()));
            }
            sim.send(Command::Speed(Speed::Octuple)).unwrap();
            let wait = Duration::from_secs(10);
            let day = || days.recv_timeout(wait).unwrap();
            (0..7).for_each(|_| {
                day();
            });
            day()
        };
        // за восемь дней на ×8 срок убывает на восемь дней, а по сети — на день
        assert_eq!(left(false), 6);
        assert!(left(true) >= 13);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn frames_continue_during_slow_days_and_the_last_command_is_saved() {
        let dir = std::env::temp_dir().join(format!("di-worker-{}", std::process::id()));
        let country = Arc::new(Country::new(ComputeTaskPool::get_or_init(|| {
            TaskPoolBuilder::new().num_threads(2).build()
        })));
        let store = Store::new(&dir);
        let slot = Slot::from_number(2).unwrap();
        let mut game = Game::new(&country, SEED);
        game.speed = Speed::Octuple;
        game.world.cities.day = MONTH - 2;
        store.save(slot, &game, &country).unwrap();

        // Поток дня не может завершить расчёт, пока кадр сам его не отпустит.
        let (entered, days) = mpsc::channel();
        let (release, gate) = mpsc::channel();
        let timeout = Duration::from_secs(10);
        let sim = Simulation::launch(country.clone(), store.clone(), slot, None, move |g, map| {
            if g.world.cities.day < MONTH {
                entered.send(g.world.cities.day).unwrap();
                gate.recv_timeout(timeout).unwrap();
                thread::sleep(Duration::from_millis(305));
            }
            g.run_day(map, ComputeTaskPool::get());
        })
        .unwrap();
        for day in [MONTH - 2, MONTH - 1] {
            assert_eq!(days.recv_timeout(timeout).unwrap(), day);
            for _ in 0..100 {
                sim.frame(Duration::from_millis(16));
                assert_eq!(sim.snapshot().unwrap().game.world.cities.day, day);
            }
            release.send(()).unwrap();
        }
        let until = Instant::now() + timeout;
        loop {
            assert!(Instant::now() < until);
            if let Some(snapshot) = sim.snapshot()
                && snapshot.game.world.cities.day == MONTH
            {
                assert_eq!(snapshot.pace.selected, Speed::Octuple);
                assert!(snapshot.pace.effective < Speed::Octuple);
                break;
            }
            thread::sleep(Duration::from_millis(2));
        }
        sim.send(Command::Speed(Speed::Paused)).unwrap();
        loop {
            assert!(Instant::now() < until);
            if let Some(Event::Saved(result)) = sim.event() {
                assert_eq!(result.unwrap(), MONTH);
                break;
            }
            thread::sleep(Duration::from_millis(2));
        }
        sim.send(Command::Vsync(false)).unwrap();
        drop(sim);
        let saved = store.load(slot, &country).unwrap().unwrap().game;
        assert!(!saved.vsync);
        assert_eq!(saved.speed, Speed::Paused);
        assert_eq!(saved.world.cities.day, MONTH);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
