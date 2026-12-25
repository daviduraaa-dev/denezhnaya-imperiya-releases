//! Один владелец мира в отдельном потоке. Очередь ограничена и содержит только действия,
//! дни задают часы. Кадр пробует забрать готовый снимок и никогда не ждёт расчёта.

use crate::{
    Command, Country, Game,
    clock::{Clock, LATE, Pace, Speed, WINDOW},
    command::Token,
    company::CompanyId,
    country::SEED,
    finance::{MONTH, Reply},
    save::{Slot, Store},
    setup::Setup,
};
use bevy_tasks::{ComputeTaskPool, IoTaskPool, Task, TaskPool, TaskPoolBuilder, block_on};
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
    Saved(Result<u32, String>),
    LoadError(String),
    /// Партия хозяина закончилась для этого игрока: причина для меню.
    Closed(String),
}

enum Request {
    Action(Command),
    Save,
    Remote(Remote),
    /// Дописать принятое и остановиться.
    Quit,
}

/// Ответ игроку, подключённому по сети. Вызывается в потоке расчёта и не должен ждать.
type Answer<T> = Box<dyn FnOnce(Result<T, String>) + Send>;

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
        answer: Answer<String>,
    },
}

/// Доступ сервера сетевой партии к расчёту. Партию он не держит: её закрывает [`Simulation`].
#[derive(Clone)]
pub(crate) struct Door {
    requests: SyncSender<Request>,
    shared: Arc<Shared>,
}

impl Door {
    pub fn send(&self, request: Remote) -> Result<(), String> {
        enqueue(&self.requests, Request::Remote(request))
    }

    /// Просьба, которую нельзя потерять; ждёт места в очереди.
    pub fn insist(&self, request: Remote) {
        let _ = self.requests.send(Request::Remote(request));
    }

    pub fn latest(&self) -> Option<Arc<Snapshot>> {
        self.shared.latest.lock().unwrap().clone()
    }
}

fn enqueue(requests: &SyncSender<Request>, request: Request) -> Result<(), String> {
    requests.try_send(request).map_err(|e| match e {
        mpsc::TrySendError::Full(_) => "Слишком много команд".into(),
        mpsc::TrySendError::Disconnected(_) => "Расчёт игры остановлен".into(),
    })
}

#[derive(Default)]
struct Shared {
    latest: Mutex<Option<Arc<Snapshot>>>,
    frame_us: AtomicU64,
    /// Кадров с последней подстройки «Максимума» и сколько из них дольше [`LATE`].
    frames: AtomicU32,
    late: AtomicU32,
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
        let shared = Arc::new(Shared::default());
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
                    None => block_on(io.spawn(async move { folder.load(slot, &map) })),
                };
                let (game, recovered) = match result {
                    Ok(Some(save)) => (save.game, save.recovered),
                    Ok(None) => (
                        Game::with_setup(&country, SEED, &new.unwrap_or_default()),
                        false,
                    ),
                    Err(e) => {
                        let _ = tx.send(Event::LoadError(e.to_string()));
                        return;
                    }
                };
                // клетки городов ботов создаются сразу, а не посреди первого дня
                if !game.world.bots.is_empty() {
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
                };
                worker.run(game, rx, recovered, step);
            })?;
        Ok(Self {
            requests,
            events: Mutex::new(events),
            shared,
            thread: Some(thread),
        })
    }

    pub fn snapshot(&self) -> Option<Arc<Snapshot>> {
        self.shared.latest.try_lock().ok()?.clone()
    }

    pub fn event(&self) -> Option<Event> {
        self.events.try_lock().ok()?.try_recv().ok()
    }

    pub fn send(&self, action: Command) -> Result<(), String> {
        self.enqueue(Request::Action(action))
    }
    pub fn save(&self) -> Result<(), String> {
        self.enqueue(Request::Save)
    }

    fn enqueue(&self, request: Request) -> Result<(), String> {
        enqueue(&self.requests, request)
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
    }
}

/// Автосохранения не чаще: на ×8 месяц длится дольше.
const AUTOSAVE: Duration = Duration::from_secs(10);

struct Worker {
    country: Arc<Country>,
    store: Store,
    slot: Slot,
    output: Arc<Shared>,
    events: mpsc::Sender<Event>,
    writing: Option<Task<bool>>,
    /// Когда партию записывали последний раз.
    written: Option<Instant>,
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
                .map_err(|e| e.to_string());
            let ok = result.is_ok();
            if tx.send(Event::Saved(result)).is_err() && !ok {
                eprintln!("Не удалось сохранить игру");
            }
            ok
        }));
    }

    /// Просьба сервера сетевой партии: изменилась ли партия и ответ, который отдают после снимка.
    fn remote(
        &self,
        game: &mut Game,
        request: Remote,
        now: Duration,
    ) -> (bool, Option<Box<dyn FnOnce()>>) {
        match request {
            Remote::Open(nickname) => {
                let company = &mut game.world.companies[game.player.index()];
                if company.name == "Моя компания" {
                    company.name = format!("Компания {nickname}");
                }
                game.nickname = nickname;
                (true, None)
            }
            Remote::Close => {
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
        // партия открыта для друзей: время общее, ×1 без паузы, как на сервере Roblox
        let mut open = false;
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
                        Command::Speed(_) if open => {
                            Err("С друзьями время идёт одинаково для всех: ×1 без паузы".into())
                        }
                        Command::Speed(speed) => clock
                            .select(speed)
                            .and_then(|()| game.apply(&self.country, action, start.elapsed())),
                        _ => game.apply(&self.country, action, start.elapsed()),
                    };
                    changed |= result.is_ok();
                    response = Some(result);
                }
                Ok(Request::Remote(remote)) => {
                    open = match remote {
                        Remote::Open(_) => true,
                        Remote::Close => false,
                        _ => open,
                    };
                    if open && game.speed != Speed::Normal {
                        // потолок по нагрузке остаётся: он снизит скорость, но не остановит время
                        game.speed = Speed::Normal;
                        clock.force(Speed::Normal);
                    }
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
