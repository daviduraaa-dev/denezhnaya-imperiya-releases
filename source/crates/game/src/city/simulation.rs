//! Окно читает последний завершённый день. Команды обрабатываются и на паузе.
use super::stream::CityStage;
use super::{CityAssets, GameCountry, PlayerBuilding, PlayerBuildings, ShowCity, TryOn, arg};
use crate::{
    display::Vsync,
    sound::{Cue, Outcome},
};
use bevy::{prelude::*, window::PrimaryWindow};
use di_core::{
    Command as Action, CompanyId,
    clock::Speed,
    command::Location,
    logo::{Logo, Logos},
    naming,
    net::{Client, Host, Lines, Place, Status},
    save::{Slot, Store},
    simulation::{Event, Simulation, Snapshot},
};
use di_game::lobby::{
    Friends, Identity, Lobby, Play, Preferences, Profile, local_only, saves_folder,
};
use di_lang::{Key, Phrase, num, phrase, tr};
use std::{
    collections::VecDeque,
    net::{IpAddr, Ipv4Addr},
    sync::{Arc, Mutex},
    time::Duration,
};

pub struct SimulationPlugin;

impl Plugin for SimulationPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<ActionReply>()
            .add_message::<Cue>()
            .init_resource::<Current>()
            .init_resource::<SaveState>();
        // Диагностические запуски не должны менять пользовательские партии.
        // Облёт с `--saves папка` идёт вместе с экономикой: так меряют позднюю игру.
        let args: Vec<String> = std::env::args().collect();
        let has = |name: &str| args.iter().any(|a| a == name);
        if has("--bench") && !has("--saves")
            || has("--tour")
            || has("--screenshot")
            || has("--sample-buildings")
            || has("--demo-toon")
        {
            return;
        }
        app.add_systems(
            Update,
            (
                // из меню — после выбора ячейки, после возврата в меню — снова
                start
                    .run_if(resource_exists::<GameCountry>)
                    .run_if(not(resource_exists::<Lobby>))
                    .run_if(not(resource_exists::<Session>)),
                (
                    poll,
                    input,
                    apply_snapshot
                        .run_if(resource_changed::<Current>.or_eager(resource_changed::<TryOn>)),
                )
                    .chain()
                    .run_if(resource_exists::<Session>),
            ),
        );
    }
}

/// Ответ экономики на команду: окна показывают его игроку.
#[derive(Message, Clone, Debug)]
pub struct ActionReply(pub di_core::finance::Reply);

/// Запись партии и возврат в меню. `info` — последнее сообщение о записи для игрока.
#[derive(Resource, Default)]
pub struct SaveState {
    pub info: Phrase,
    /// Игрок попросил выйти в меню: ждём подтверждения записи.
    pub returning: bool,
    /// Запись подтверждена (или партия не загрузилась): пора закрыть партию.
    pub close: bool,
    resume: Speed,
}

impl SaveState {
    /// P: пауза или продолжить на прежней скорости, но не выше допустимой по нагрузке.
    pub fn toggle_pause(&mut self, pace: di_core::clock::Pace) -> Speed {
        if pace.selected == Speed::Paused {
            if pace.allows(self.resume) {
                self.resume
            } else {
                pace.limit
            }
        } else {
            self.resume = pace.selected;
            Speed::Paused
        }
    }

    /// Сохранить партию и выйти в меню, когда запись подтвердится.
    pub fn return_to_menu(&mut self, session: &Session) {
        if self.returning {
            return;
        }
        // чужая партия хранится у хозяина: ждать нечего
        if session.is_guest() {
            (self.returning, self.close) = (true, true);
            return;
        }
        match session.save() {
            Ok(()) => {
                self.returning = true;
                self.info = phrase!("Сохраняем партию…");
            }
            Err(e) => self.info = e,
        }
    }
}

/// Партия и звуки команд, на которые она ещё не ответила: отвечает она по порядку.
#[derive(Resource)]
pub struct Session {
    party: Party,
    sounds: Mutex<VecDeque<Outcome>>,
    /// Название и логотип, которые гость ещё не сообщил хозяину.
    company: Mutex<Option<Identity>>,
}

/// Своя партия (и, если открыта, сервер для друзей) или партия хозяина по сети.
enum Party {
    Own {
        // закрывается раньше расчёта: друзья успевают узнать о конце
        host: Option<Host>,
        simulation: Simulation,
    },
    Guest(Client),
}

impl Session {
    fn new(party: Party) -> Self {
        Self {
            party,
            sounds: Mutex::default(),
            company: Mutex::default(),
        }
    }

    pub fn own(simulation: Simulation) -> Self {
        Self::new(Party::Own {
            host: None,
            simulation,
        })
    }

    /// Связь с хозяином, если партия чужая.
    pub fn guest(&self) -> Option<&Client> {
        match &self.party {
            Party::Own { .. } => None,
            Party::Guest(client) => Some(client),
        }
    }

    pub fn save(&self) -> Result<(), Phrase> {
        match &self.party {
            Party::Own { simulation, .. } => simulation.save(),
            Party::Guest(_) => Err(phrase!(
                "Партию сохраняет хозяин: выйти можно в любой момент"
            )),
        }
    }

    pub fn send(&self, action: Action) {
        let sound = Outcome::of(&action);
        // звук ставится в очередь до ответа
        let mut sounds = self.sounds.lock().unwrap();
        let sent = match &self.party {
            Party::Own { simulation, .. } => simulation.send(action),
            Party::Guest(client) => client.send(action),
        };
        match sent {
            Ok(()) => sounds.push_back(sound),
            Err(e) => warn!("{e}"),
        }
    }

    /// Логотипы компаний этой партии.
    pub fn logos(&self) -> &Arc<Logos> {
        match &self.party {
            Party::Own { simulation, .. } => simulation.logos(),
            Party::Guest(client) => client.logos(),
        }
    }

    /// Сменить логотип своей компании `me`.
    pub fn set_logo(&self, me: CompanyId, logo: Logo) -> Result<(), Phrase> {
        match &self.party {
            Party::Own { simulation, .. } => simulation.logos().set(me, logo),
            Party::Guest(client) => client.set_logo(&logo)?,
        }
        Ok(())
    }

    /// Гость вошёл: новая компания получает выбранные название и логотип, прежняя — остаётся
    /// какой была.
    fn introduce(&self, snapshot: &Snapshot) {
        let Some(chosen) = self.company.lock().unwrap().take() else {
            return;
        };
        let me = snapshot.game.player;
        if self.logos().chosen(me).is_none()
            && let Err(e) = self.set_logo(me, chosen.logo)
        {
            warn!("{e}");
        }
        if naming::is_default(snapshot.game.company())
            && let Some(name) = chosen.name
        {
            self.send(Action::Rename(name));
        }
    }

    pub fn is_guest(&self) -> bool {
        self.guest().is_some()
    }

    /// Время общее с другими игроками: его скорость задаёт хозяин.
    pub fn is_shared(&self) -> bool {
        self.is_guest() || self.host().is_some()
    }

    pub fn host(&self) -> Option<&Host> {
        match &self.party {
            Party::Own { host, .. } => host.as_ref(),
            Party::Guest(_) => None,
        }
    }

    /// Открыть свою партию для друзей.
    pub fn open(&mut self, name: &str) -> Result<(), Phrase> {
        let Party::Own { host, simulation } = &mut self.party else {
            return Err(phrase!("Это партия другого игрока"));
        };
        if host.is_none() {
            // тесты всю сеть не слушают
            let bind = if local_only() || cfg!(test) {
                Ipv4Addr::LOCALHOST
            } else {
                Ipv4Addr::UNSPECIFIED
            };
            let opened = Host::open(simulation, name, IpAddr::V4(bind));
            *host = Some(
                opened.map_err(|e| phrase!("Не удалось открыть партию. {reason}", reason = e))?,
            );
        }
        Ok(())
    }

    /// Закрыть партию для друзей и играть дальше одному.
    pub fn close(&mut self) {
        if let Party::Own { host, .. } = &mut self.party {
            *host = None;
        }
    }

    /// Строки чата, если партия общая.
    pub fn chat(&self) -> Option<Lines> {
        match &self.party {
            Party::Own { host, .. } => host.as_ref().map(Host::chat),
            Party::Guest(client) => Some(client.chat()),
        }
    }

    /// Почему хозяин не принял сообщение гостя.
    pub fn refusal(&self) -> Option<Phrase> {
        self.guest()?.refusal()
    }

    pub fn say(&self, text: &str) -> Result<(), Phrase> {
        match &self.party {
            Party::Own { host, .. } => host.as_ref().ok_or(Key("Партия закрыта"))?.say(text),
            Party::Guest(client) => client.say(text),
        }
    }

    /// Сообщить другим, где персонаж.
    pub fn place(&self, player: di_core::CompanyId, place: Place) {
        match &self.party {
            Party::Own { host, .. } => host.iter().for_each(|h| h.place(player, place)),
            Party::Guest(client) => client.place(place),
        }
    }

    /// Где персонажи других игроков.
    pub fn places(&self, player: di_core::CompanyId) -> Vec<(di_core::CompanyId, Place)> {
        match &self.party {
            Party::Own { host, .. } => host.as_ref().map_or(Vec::new(), |h| h.places(player)),
            Party::Guest(client) => client.places(),
        }
    }

    fn snapshot(&self) -> Option<Arc<Snapshot>> {
        match &self.party {
            Party::Own { simulation, .. } => simulation.snapshot(),
            Party::Guest(client) => client.snapshot(),
        }
    }

    fn event(&self) -> Option<Event> {
        match &self.party {
            Party::Own { simulation, .. } => simulation.event(),
            Party::Guest(client) => client.event(),
        }
    }
}

#[derive(Resource, Default)]
pub struct Current(pub Option<Arc<Snapshot>>);

fn start(
    mut commands: Commands,
    country: Res<GameCountry>,
    play: Option<Res<Play>>,
    prefs: Option<Res<Preferences>>,
    mut state: ResMut<SaveState>,
) {
    let friends = play.as_ref().map(|p| p.friends.clone());
    let friends = friends.unwrap_or_else(|| {
        // `--net-host` — сразу открыть партию для друзей: для замеров вместе с `--bench-map`
        if std::env::args().any(|a| a == "--net-host") {
            Friends::Host
        } else {
            Friends::Closed
        }
    });
    if let Friends::Join { address, code } = &friends {
        let me = Profile::read();
        match Client::connect(address, &me.name, me.token, code, country.0.clone()) {
            Ok(client) => {
                let mut session = Session::new(Party::Guest(client));
                session.company = Mutex::new(play.and_then(|p| p.company.clone()));
                if let Some(prefs) = prefs {
                    session.send(Action::Vsync(prefs.vsync && Vsync::from_args().0));
                }
                commands.insert_resource(session);
            }
            Err(e) => {
                state.info = e;
                state.close = true;
            }
        }
        return;
    }
    let slot = if let Some(play) = &play {
        play.slot
    } else if std::env::args().any(|s| s == "--slot") {
        arg("--slot")
            .and_then(|n| n.parse().ok())
            .and_then(Slot::from_number)
            .expect("--slot принимает номер партии: 1, 2, 3 и дальше")
    } else {
        Slot::FIRST
    };
    let simulation = Simulation::start(
        country.0.clone(),
        Store::new(saves_folder()),
        slot,
        play.as_ref().filter(|p| p.new_game).map(|p| p.setup),
    )
    .expect("Не удалось запустить экономику");
    let mut session = Session::own(simulation);
    // до сервера и записи: друзья и ячейка сразу видят выбранное
    if let Some(company) = play.as_ref().and_then(|p| p.company.clone()) {
        // в новой партии игрок — всегда первая компания
        session.logos().set(CompanyId(0), company.logo);
        if let Some(name) = company.name {
            session.send(Action::Rename(name));
        }
    }
    if friends == Friends::Host
        && let Err(e) = session.open(&Profile::read().host_name())
    {
        state.info = e;
    }
    if play.is_none()
        && let Some(host) = session.host()
    {
        println!("net-host 127.0.0.1:{} {}", host.port(), host.code());
    }
    if play.is_none()
        && let Some(n) = arg("--city").and_then(|s| s.parse::<u16>().ok())
    {
        session.send(Action::ViewCity(Some(di_core::CityId(n.saturating_sub(1)))));
    }
    if let Some(play) = play {
        if let Some(prefs) = prefs {
            session.send(Action::Vsync(prefs.vsync && Vsync::from_args().0));
        }
        // новая партия появляется в ячейке сразу, даже если игрок тут же выйдет
        if play.new_game
            && let Err(e) = session.save()
        {
            warn!("{e}");
        }
    }
    commands.insert_resource(session);
}

#[allow(clippy::too_many_arguments)]
fn poll(
    session: Res<Session>,
    time: Res<Time<Real>>,
    mut current: ResMut<Current>,
    mut window: Single<&mut Window, With<PrimaryWindow>>,
    mut replies: MessageWriter<ActionReply>,
    mut state: ResMut<SaveState>,
    mut cues: MessageWriter<Cue>,
    stage: Res<State<CityStage>>,
) {
    match &session.party {
        Party::Own { host, simulation } => {
            // долгие кадры замедляют дни; но хозяин, свернувший игру, не должен тормозить друзей
            let hidden = host.is_some() && !window.focused;
            // а кадры экрана загрузки ничего не говорят о скорости игры
            simulation.frame(if *stage.get() == CityStage::Loading {
                Duration::ZERO
            } else if hidden {
                // кадр без опоздания: «Максимум» и потолок скорости растут и без окна
                Duration::from_micros(1)
            } else {
                time.delta()
            });
        }
        Party::Guest(client) => {
            const LOST: Key = Key("Связь с хозяином пропала. Подключаемся снова…");
            let lost = client.status() == Status::Lost;
            if lost && !state.info.is(LOST) {
                state.info = LOST.into();
                // хозяин на эти команды уже не ответит, а окна ждут
                for _ in session.sounds.lock().unwrap().drain(..) {
                    replies.write(ActionReply(Err(phrase!(
                        "Связь пропала, повторите действие"
                    ))));
                }
            } else if !lost && state.info.is(LOST) {
                state.info = phrase!("Связь восстановлена");
            }
        }
    }
    if let Some(snapshot) = session.snapshot()
        && current
            .0
            .as_ref()
            .is_none_or(|old| !Arc::ptr_eq(old, &snapshot))
    {
        let p = snapshot.pace;
        let speed = if p.effective == Speed::Paused {
            tr!("Пауза")
        } else if p.effective == Speed::Max {
            tr!("максимум, ×{rate}", rate = num(p.rate, 0))
        } else if p.effective == p.selected {
            format!("×{}", p.selected.factor())
        } else {
            tr!(
                "×{speed} (выбрано ×{selected})",
                speed = p.effective.factor(),
                selected = p.selected.factor()
            )
        };
        window.title = tr!(
            "Денежная империя — день {day} — {cash} — {speed}",
            day = snapshot.game.world.cities.day,
            cash = di_core::format::money(snapshot.game.company().cash),
            speed
        );
        session.introduce(&snapshot);
        current.0 = Some(snapshot);
    }
    while let Some(event) = session.event() {
        if let Event::Reply(reply) = &event {
            let sound = session.sounds.lock().unwrap().pop_front();
            if let Some(cue) = sound.and_then(|s| s.cue(reply.is_ok())) {
                cues.write(cue);
            }
        }
        match event {
            Event::Ready { recovered: true } => warn!("Партия восстановлена из резервной копии"),
            Event::Ready { recovered: false } => info!("Игра загружена"),
            Event::Reply(Ok(message)) => {
                info!("{message}");
                replies.write(ActionReply(Ok(message)));
            }
            Event::Saved(Ok(day)) => {
                info!("Сохранён день {day}");
                state.info = phrase!("Сохранено · день {day}", day);
                state.close = state.returning;
            }
            Event::Reply(Err(e)) => {
                window.title = tr!("Денежная империя — {reason}", reason = &e);
                error!("{e}");
                // лента сообщений не дождётся конца загрузки, а строка под верхней панелью останется
                if naming::is_refusal(&e) {
                    state.info = e.clone();
                }
                replies.write(ActionReply(Err(e)));
            }
            Event::Saved(Err(e)) => {
                window.title = tr!("Денежная империя — {reason}", reason = &e);
                error!("{e}");
                state.info = phrase!("Не удалось сохранить. {reason}", reason = e);
                state.returning = false;
            }
            Event::Closed(reason) => {
                state.info = reason;
                state.close = true;
            }
            Event::LoadError(e) => {
                error!("{e}");
                // партия не открылась: назад в меню с причиной
                state.info = phrase!("Ошибка загрузки. {reason}", reason = e);
                state.close = true;
            }
        }
    }
}

fn input(
    session: Res<Session>,
    current: Res<Current>,
    keys: Res<ButtonInput<KeyCode>>,
    mut state: ResMut<SaveState>,
) {
    let Some(snapshot) = &current.0 else {
        return;
    };
    // гостю на команды скорости отказывает хозяин: ответ виден в ленте сообщений
    if keys.just_pressed(KeyCode::KeyP) {
        session.send(Action::Speed(state.toggle_pause(snapshot.pace)));
    }
    let digits = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
    ];
    let speeds = Speed::LEVELS.into_iter().chain([Speed::Max]);
    for (key, speed) in digits.into_iter().zip(speeds) {
        if keys.just_pressed(key) {
            session.send(Action::Speed(speed));
        }
    }
    if keys.just_pressed(KeyCode::F5) && !state.returning {
        state.info = match session.save() {
            Ok(()) => phrase!("Сохраняем партию…"),
            Err(e) => e,
        };
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_snapshot(
    current: Res<Current>,
    country: Res<GameCountry>,
    assets: Res<CityAssets>,
    try_on: Res<TryOn>,
    mut buildings: ResMut<PlayerBuildings>,
    mut show: MessageWriter<ShowCity>,
    mut vsync: ResMut<Vsync>,
    mut last: Local<Option<(di_core::CityId, bool)>>,
    active: Option<Res<super::ActiveCity>>,
) {
    let Some(snapshot) = &current.0 else {
        return;
    };
    // после возврата в меню город выгружен: новая партия показывает свой
    if active.is_none() {
        *last = None;
    }
    let game = &snapshot.game;
    let company = game.company();
    let city = game.viewing.unwrap_or_else(|| match game.location {
        Location::Street { city, .. } => city,
        Location::Inside { building, .. } => country
            .0
            .city_of(company.building(building).unwrap().plot)
            .unwrap(),
    });
    if last.is_none_or(|(id, _)| city != id)
        && (last.is_some() || active.is_none() || arg("--city").is_none())
    {
        show.write(ShowCity(city));
    }
    if last.is_none_or(|(_, on)| on != game.vsync) && (last.is_some() || Vsync::from_args().0) {
        vsync.set_if_neq(Vsync(game.vsync));
    }
    *last = Some((city, game.vsync));
    // Сначала здания игрока, затем других компаний: у друзей вид с их косметикой, у ботов — без неё.
    let plain = di_core::cosmetics::Looks::default();
    let others = game.world.companies.iter().enumerate();
    let others = others.filter(|&(i, _)| i != game.player.index());
    let owners = std::iter::once((company, &game.looks)).chain(others.map(|(i, c)| {
        let seat = game.seats.iter().find(|s| s.player.index() == i);
        (c, seat.map_or(&plain, |s| &s.looks))
    }));
    let next: Vec<_> = owners
        .flat_map(|(company, looks)| {
            let built = company.buildings.iter().filter(|b| !b.stored);
            built.map(move |b| (company, looks, b))
        })
        .map(|(company, looks, b)| {
            let tried = try_on.0.filter(|(plot, _)| *plot == b.plot);
            let look = tried.map_or(looks.0[b.kind.index()], |(_, look)| look);
            PlayerBuilding {
                plot: b.plot,
                kind: b.kind,
                floors: b.floors,
                style: assets
                    .catalog
                    .for_building(b.kind.key())
                    .get(usize::from(b.style))
                    .cloned(),
                skin: look.skin,
                decor: look.decor,
                label: if company.away {
                    tr!("{company} — не в сети", company = &company.name)
                } else {
                    company.name.clone().to_string()
                },
            }
        })
        .collect();
    if next != buildings.0 {
        buildings.0 = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::tasks::{ComputeTaskPool, TaskPoolBuilder};
    use di_core::{Building, Country, PlotId};
    use std::time::Instant;

    #[test]
    fn pause_resumes_at_previous_speed_within_the_limit() {
        use di_core::clock::Clock;
        let mut state = SaveState::default();
        assert_eq!(
            state.toggle_pause(Clock::new(Speed::Quadruple).pace()),
            Speed::Paused
        );
        let mut paused = Clock::new(Speed::Paused).pace();
        assert_eq!(state.toggle_pause(paused), Speed::Quadruple);
        paused.limit = Speed::Double;
        assert_eq!(state.toggle_pause(paused), Speed::Double);
    }

    #[test]
    fn keys_and_buildings_follow_the_worker_snapshot() {
        let pool = ComputeTaskPool::get_or_init(|| TaskPoolBuilder::new().num_threads(2).build());
        let map = Arc::new(Country::new(pool));
        let dir = std::env::temp_dir().join(format!("di-app-{}", std::process::id()));
        let store = Store::new(&dir);
        let mut app = App::new();
        let session =
            Session::own(Simulation::start(map.clone(), store.clone(), Slot::FIRST, None).unwrap());
        let plot = (0..map.plot_count())
            .map(PlotId)
            .find(|&id| {
                let p = map.site(id).unwrap().plot;
                !p.water && p.firm.is_none() && p.price < 400_000.0
            })
            .unwrap();
        session.send(Action::Build {
            plot,
            kind: Building::Store,
            style: 1,
        });
        app.insert_resource(session)
            .insert_resource(GameCountry(map.clone()))
            .insert_resource(CityAssets {
                folder: dir.clone(),
                catalog: Arc::new(super::super::catalog::of_project()),
            })
            .init_resource::<PlayerBuildings>()
            .init_resource::<TryOn>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Time<Real>>()
            .add_message::<ShowCity>()
            .add_plugins((
                bevy::state::app::StatesPlugin,
                SimulationPlugin,
                crate::display::DisplayPlugin(Vsync(true)),
            ))
            .init_state::<CityStage>();
        let window = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        let until = Instant::now() + Duration::from_secs(10);
        let update = |app: &mut App| {
            assert!(Instant::now() < until);
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .reset_all();
            std::thread::sleep(Duration::from_millis(2));
        };
        while app.world().resource::<PlayerBuildings>().0.is_empty() {
            update(&mut app);
        }
        let b = &app.world().resource::<PlayerBuildings>().0[0];
        assert_eq!(b.plot, plot);
        assert!(b.style.is_some());
        for (key, speed) in [
            (KeyCode::Digit4, Speed::Quadruple),
            (KeyCode::KeyP, Speed::Paused),
        ] {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(key);
            while app
                .world()
                .resource::<Current>()
                .0
                .as_ref()
                .unwrap()
                .pace
                .selected
                != speed
            {
                update(&mut app);
            }
        }
        assert!(
            app.world()
                .get::<Window>(window)
                .unwrap()
                .title
                .contains("Пауза")
        );
        for key in [KeyCode::F2, KeyCode::F5] {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(key);
            update(&mut app);
        }
        while !store.path(Slot::FIRST).exists() {
            update(&mut app);
        }
        drop(app);
        let saved = store.load(Slot::FIRST, &map).unwrap().unwrap().game;
        assert_eq!(saved.speed, Speed::Paused);
        assert!(!saved.vsync);
        assert_eq!(saved.company().buildings[0].plot, plot);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
