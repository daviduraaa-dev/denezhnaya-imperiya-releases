//! Сетевая партия: права игроков, сохранение, хозяин и друзья на 127.0.0.1.
use bevy_tasks::{ComputeTaskPool, TaskPoolBuilder};
use di_core::{
    clock::Speed,
    command::Token,
    logo::{self, Logo},
    net::{self, Client, Doing, Host, PORTS, Place, Status},
    save::{Slot, Store},
    settings::Settings,
    simulation::{Event, Simulation},
    *,
};
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const NOW: Duration = Duration::ZERO;

static MAP: LazyLock<Arc<Country>> = LazyLock::new(|| {
    Arc::new(Country::new(ComputeTaskPool::get_or_init(|| {
        TaskPoolBuilder::new().num_threads(4).build()
    })))
});
const START: Duration = Duration::ZERO;
const BOB: Token = [7; 16];
const LOCAL: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

fn plot(n: usize) -> PlotId {
    let free = |&id: &PlotId| {
        let p = MAP.site(id).unwrap().plot;
        !p.water && p.firm.is_none() && p.price < 400_000.0
    };
    let mut all = (0..MAP.plot_count()).map(PlotId).filter(free);
    all.nth(n).unwrap()
}

fn store_at(n: usize) -> Command {
    Command::Build {
        plot: plot(n),
        kind: Building::Store,
        style: 0,
    }
}

fn deli(n: usize) -> Command {
    Command::BuildTemplate {
        plot: plot(n),
        key: "deli".into(),
        style: 1,
    }
}

/// Партия Алисы, в которой уже сидит Боб.
fn two(seed: i64) -> (Game, CompanyId) {
    let mut g = Game::new(&MAP, seed);
    g.nickname = "Алиса".into();
    let bob = g.join("Боб", BOB, NOW).unwrap();
    (g, bob)
}

fn store(name: &str) -> (Store, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("di-net-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    (Store::new(&dir), dir)
}

fn bytes(g: &Game) -> Vec<u8> {
    let mut all = postcard::to_allocvec(&g.world).unwrap();
    for c in &g.world.companies {
        all.extend(postcard::to_allocvec(&(&c.affairs, c.away)).unwrap());
    }
    all
}

#[test]
fn a_player_commands_only_the_own_company() {
    let (mut g, bob) = two(7);
    g.apply_as(bob, &MAP, store_at(1), START).unwrap();
    g.apply(&MAP, store_at(0), START).unwrap();
    let of = |g: &Game, id: CompanyId| g.world.companies[id.index()].buildings.clone();
    assert_eq!(of(&g, g.player).len(), 1);
    assert_eq!(of(&g, bob).len(), 1);
    let hers = g.company().buildings[0].id;
    let before = of(&g, g.player);
    let _ = g.apply_as(bob, &MAP, Command::Demolish(hers), START);
    assert!(of(&g, g.player) == before);
    for shared in [
        Command::Speed(Speed::Paused),
        Command::Vsync(false),
        Command::Settings {
            settings: Settings::default(),
            vsync: false,
        },
    ] {
        assert!(g.apply_as(bob, &MAP, shared, START).is_err());
    }
    // ни чужой компании, ни бота, ни хозяина назвать нельзя
    for other in (0..g.world.companies.len() as u32 + 2).map(CompanyId) {
        if other != bob {
            assert!(g.apply_as(other, &MAP, store_at(2), START).is_err());
        }
    }
    assert!(g.join("БОБ", [8; 16], NOW).is_err());
    assert!(g.join("алиса", BOB, NOW).is_err());
    assert_eq!(g.join("Боб", BOB, NOW), Ok(bob));
}

#[test]
fn a_company_waits_for_its_player() {
    let (mut g, bob) = two(9);
    g.apply_as(bob, &MAP, deli(0), START).unwrap();
    let pool = ComputeTaskPool::get();
    g.run_day(&MAP, pool);
    g.leave(bob);
    let company = |g: &Game| {
        let c = &g.world.companies[bob.index()];
        (postcard::to_allocvec(c).unwrap(), c.affairs.clone())
    };
    let before = company(&g);
    for _ in 0..20 {
        g.run_day(&MAP, pool);
    }
    assert!(company(&g) == before, "компания жила без игрока");
    assert!(g.apply_as(bob, &MAP, store_at(1), START).is_err());
    assert_eq!(g.join("Боб", BOB, NOW), Ok(bob));
    g.run_day(&MAP, pool);
    assert!(company(&g).0 != before.0);
}

#[test]
fn days_are_the_same_on_one_and_many_threads() {
    let (mut start, bob) = two(11);
    start.apply_as(bob, &MAP, deli(0), START).unwrap();
    start.apply(&MAP, deli(1), START).unwrap();
    start.join("Вера", [9; 16], NOW).unwrap();
    let mut reference = None;
    for threads in [1, 16] {
        let pool = TaskPoolBuilder::new().num_threads(threads).build();
        let mut g = start.clone();
        for day in 0..40 {
            g.run_day(&MAP, &pool);
            if day == 20 {
                g.leave(bob);
            }
        }
        let data = bytes(&g);
        assert!(&data == reference.get_or_insert_with(|| data.clone()));
    }
}

#[test]
fn saves_keep_every_company_and_old_saves_open() {
    let (store, dir) = store("save");
    let (mut g, bob) = two(3);
    g.apply_as(bob, &MAP, store_at(0), START).unwrap();
    store.save(Slot::FIRST, &g, &MAP).unwrap();
    let mut loaded = store.load(Slot::FIRST, &MAP).unwrap().unwrap().game;
    // друзья ещё не вошли: их компании ждут
    assert!(loaded.world.companies[bob.index()].away);
    assert!(loaded.join("Боб", [0; 16], NOW).is_err());
    assert_eq!(loaded.join("Боб", BOB, NOW), Ok(bob));
    assert_eq!(bytes(&loaded), bytes(&g));
    assert_eq!(loaded.nickname, "Алиса");

    // одиночная партия версии 3 — те же данные без хвоста с игроками
    let g = Game::new(&MAP, 3);
    store.save(Slot::from_number(2).unwrap(), &g, &MAP).unwrap();
    let path = store.path(Slot::from_number(2).unwrap());
    let file = std::fs::read(&path).unwrap();
    let managers: Vec<_> = g.world.companies.iter().map(|c| &c.managers).collect();
    let spirits =
        |c: &di_core::Company| -> Vec<_> { c.buildings.iter().map(|b| b.spirit.clone()).collect() };
    let spirits: Vec<_> = g.world.companies.iter().map(spirits).collect();
    let tail = 2 + postcard::to_allocvec(&(managers, &g.world.rivalry, spirits))
        .unwrap()
        .len();
    let data = &file[12..file.len() - tail];
    let mut old = b"DIWS".to_vec();
    old.extend(3u32.to_le_bytes());
    old.extend(crc32fast::hash(data).to_le_bytes());
    old.extend(data);
    std::fs::write(&path, old).unwrap();
    let opened = store
        .load(Slot::from_number(2).unwrap(), &MAP)
        .unwrap()
        .unwrap();
    assert!(!opened.recovered && opened.game == g);
    assert!(opened.game.seats.is_empty());

    // игрок без компании — испорченная партия
    let (mut bad, _) = two(3);
    bad.world.companies.pop();
    assert!(store.save(Slot::FIRST, &bad, &MAP).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

/// Друг может прислать любые байты: команда либо не читается, либо получает отказ, а чужие
/// компании не меняются.
#[test]
fn random_commands_never_crash_the_host() {
    let (mut g, bob) = two(13);
    g.apply(&MAP, deli(1), START).unwrap();
    g.apply_as(bob, &MAP, deli(0), START).unwrap();
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    let (mut read, mut done) = (0, 0);
    let mut copy = g.clone();
    for _ in 0..200_000 {
        let len = (next() % 28) as usize;
        let body = (0..len).map(|i| {
            let v = next() as u8;
            // первые байты — номер варианта и мелкие числа: так чаще выходят настоящие команды
            if i < 3 { v % 48 } else { v }
        });
        let Ok(command) = postcard::from_bytes::<Command>(&body.collect::<Vec<_>>()) else {
            continue;
        };
        read += 1;
        let cash = copy.company().cash;
        if copy.apply_as(bob, &MAP, command.clone(), START).is_ok() {
            done += 1;
            let own = &copy.world.companies[bob.index()];
            assert!(own.cash.is_finite(), "{command:?}");
            assert!(copy.company().cash >= cash, "чужие деньги: {command:?}");
            assert_eq!(
                copy.company().buildings,
                g.company().buildings,
                "{command:?}"
            );
            if done % 50 == 0 {
                copy.run_day(&MAP, ComputeTaskPool::get());
                copy = g.clone();
            }
        }
    }
    assert!(
        read > 1000 && done > 50,
        "прочитано {read}, выполнено {done}"
    );
}

/// Порты у партий общие, поэтому такие тесты идут по очереди.
fn ports() -> MutexGuard<'static, ()> {
    static PORTS: Mutex<()> = Mutex::new(());
    PORTS.lock().unwrap_or_else(|e| e.into_inner())
}

fn wait<T>(what: &str, mut f: impl FnMut() -> Option<T>) -> T {
    let until = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(Instant::now() < until, "не дождались: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn reply(client: &Client) -> Result<Phrase, Phrase> {
    wait("ответ хозяина", || match client.event() {
        Some(Event::Reply(r)) => Some(r),
        Some(Event::Closed(r)) => panic!("{r}"),
        _ => None,
    })
}

fn closed(client: &Client) -> Phrase {
    wait("конец партии", || match client.event() {
        Some(Event::Closed(r)) => Some(r),
        _ => None,
    })
}

fn connect(host: &Host, name: &str, token: Token, code: &str) -> Client {
    let address = format!("127.0.0.1:{}", host.port());
    Client::connect(&address, name, token, code, MAP.clone()).unwrap()
}

fn seen(client: &Client) -> Arc<Game> {
    wait("партия у друга", || client.snapshot()).game.clone()
}

#[test]
fn friends_play_one_game_leave_and_return() {
    let _ports = ports();
    let (store, dir) = store("play");
    let sim = Simulation::start(MAP.clone(), store.clone(), Slot::FIRST, None).unwrap();
    // до явного действия хозяина порт закрыт
    let host = Host::open(&sim, "Алиса", LOCAL).unwrap();
    let code = host.code().to_string();
    let found = wait("партия в поиске", || {
        let all = net::discover(Duration::from_millis(200), true).unwrap();
        all.into_iter().find(|f| f.addr.port() == host.port())
    });
    assert_eq!((found.host.as_str(), found.players), ("Алиса", 1));
    assert!(found.same_version);

    let wrong = connect(&host, "Боб", BOB, "AAAAAAAA");
    assert_eq!(closed(&wrong), "Неверный код входа");
    let bob = connect(&host, "Боб", BOB, &code.to_lowercase());
    let game = seen(&bob);
    assert_eq!(game.nickname, "Боб");
    assert_eq!(game.company().name, "Компания Боб");
    assert_eq!(game.seats[0].nickname, "Алиса");
    assert_eq!(host.guests(), 1);
    let thief = connect(&host, "боб", [1; 16], &code);
    assert_eq!(closed(&thief), "Это имя занято другим игроком");

    // команда друга меняет только его компанию; снимок с итогом приходит не позже ответа
    bob.send(store_at(0)).unwrap();
    reply(&bob).unwrap();
    assert_eq!(seen(&bob).company().buildings[0].plot, plot(0));
    let hers = sim.snapshot().unwrap().game.clone();
    assert!(hers.company().buildings.is_empty());
    assert_eq!(hers.world.companies[game.player.index()].buildings.len(), 1);
    // хозяин строит — друг видит
    sim.send(store_at(1)).unwrap();
    wait("дом хозяина у друга", || {
        let g = seen(&bob);
        let host = g.seats[0].player;
        let first = g.world.companies[host.index()].buildings.first()?;
        (first.plot == plot(1)).then_some(())
    });

    // настройки экрана у каждого свои
    bob.send(Command::Vsync(false)).unwrap();
    reply(&bob).unwrap();
    assert!(!seen(&bob).vsync);
    assert!(sim.snapshot().unwrap().game.vsync);

    // персонажи видны друг другу
    let here = |x| Place {
        city: CityId(0),
        at: [x, 0.0, 5.0],
        yaw: 1.0,
        doing: Doing::Walk,
    };
    host.place(hers.player, here(1.0));
    bob.place(here(2.0));
    wait("хозяин на улице", || {
        (bob.places() == [(hers.player, here(1.0))]).then_some(())
    });
    wait("друг на улице", || {
        (host.places(hers.player) == [(game.player, here(2.0))]).then_some(())
    });

    // то же имя и ключ во втором окне: первое соединение уступает, компания остаётся в игре
    let second = connect(&host, "Боб", BOB, &code);
    assert_eq!(seen(&second).company().buildings.len(), 1);
    assert_eq!(closed(&bob), "Вы вошли в партию с другого окна");
    std::thread::sleep(Duration::from_millis(300));
    let away = || {
        let g = sim.snapshot().unwrap().game.clone();
        g.world.companies[game.player.index()].away
    };
    assert!(!away());
    drop(second);
    wait("друг вышел", || away().then_some(()));
    assert!(host.places(hers.player).is_empty());
    let bob = connect(&host, "Боб", BOB, &code);
    assert_eq!(seen(&bob).company().buildings[0].plot, plot(0));

    // хозяин закрыл партию для друзей и играет дальше
    drop(host);
    assert_eq!(closed(&bob), "Хозяин закрыл партию");
    wait("компания друга ждёт", || {
        away().then_some(())
    });
    drop(sim);

    // партия с компаниями обоих открывается, друг возвращается в свою
    let sim = Simulation::start(MAP.clone(), store, Slot::FIRST, None).unwrap();
    wait("загрузка", || sim.snapshot());
    let host = Host::open(&sim, "Алиса", LOCAL).unwrap();
    assert_ne!(host.code(), code);
    let bob = connect(&host, "Боб", BOB, host.code());
    let game = seen(&bob);
    assert_eq!(game.company().buildings[0].plot, plot(0));
    assert_eq!(game.world.companies[0].buildings[0].plot, plot(1));
    drop((bob, host, sim));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn only_the_host_sets_the_speed() {
    let _ports = ports();
    let (store, dir) = store("speed");
    let sim = Simulation::start(MAP.clone(), store, Slot::FIRST, None).unwrap();
    wait("партия", || sim.snapshot());
    // открытие партии скорость не меняет
    sim.send(Command::Speed(Speed::Double)).unwrap();
    let host = Host::open(&sim, "Алиса", LOCAL).unwrap();
    let bob = connect(&host, "Боб", BOB, host.code());
    let pace = |c: &Client| wait("снимок", || c.snapshot()).pace;
    seen(&bob);
    assert_eq!(pace(&bob).selected, Speed::Double);
    let all = Speed::LEVELS.into_iter().chain([Speed::Max]);
    for speed in all.chain([Speed::Paused, Speed::Octuple]) {
        sim.send(Command::Speed(speed)).unwrap();
        wait("скорость у друга", || {
            (pace(&bob).selected == speed).then_some(())
        });
        // друг ни ускорить, ни остановить время не может
        for other in [Speed::Paused, Speed::Normal, Speed::Max] {
            bob.send(Command::Speed(other)).unwrap();
            assert!(reply(&bob).unwrap_err().ru().contains("только хозяин"));
        }
        assert_eq!(sim.snapshot().unwrap().pace.selected, speed);
    }

    // ×8: свёрнутое окно хозяина (кадры не в счёт) время не замедляет, друг не отстаёт
    let day = |g: &Game| g.world.cities.day;
    let (start, first) = (Instant::now(), day(&seen(&bob)));
    while start.elapsed() < Duration::from_secs(3) {
        sim.frame(Duration::ZERO);
        std::thread::sleep(Duration::from_millis(100));
        let late = day(&sim.snapshot().unwrap().game).saturating_sub(day(&seen(&bob)));
        assert!(late <= 3, "друг отстал на {late}");
    }
    assert_eq!(sim.snapshot().unwrap().pace.effective, Speed::Octuple);
    assert!(day(&seen(&bob)) >= first + 5);

    // пауза: дни стоят у обоих, но строить можно, и вошедший снова видит паузу
    sim.send(Command::Speed(Speed::Paused)).unwrap();
    wait("пауза", || {
        (pace(&bob).effective == Speed::Paused).then_some(())
    });
    let stopped = day(&seen(&bob));
    bob.send(store_at(0)).unwrap();
    reply(&bob).unwrap();
    assert_eq!(seen(&bob).company().buildings.len(), 1);
    drop(bob);
    let bob = connect(&host, "Боб", BOB, host.code());
    assert_eq!(seen(&bob).company().buildings.len(), 1);
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(pace(&bob).selected, Speed::Paused);
    assert_eq!(day(&seen(&bob)), stopped);
    assert_eq!(day(&sim.snapshot().unwrap().game), stopped);
    sim.send(Command::Speed(Speed::Quadruple)).unwrap();
    wait("время пошло", || {
        (day(&seen(&bob)) > stopped).then_some(())
    });
    drop((bob, host, sim));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn three_players_chat() {
    let _ports = ports();
    let (store, dir) = store("chat");
    let sim = Simulation::start(MAP.clone(), store, Slot::FIRST, None).unwrap();
    wait("партия", || sim.snapshot());
    let host = Host::open(&sim, "Алиса", LOCAL).unwrap();
    // имя автора — как записано в партии, а не как набрано при входе
    drop(seen(&connect(&host, "Боб", BOB, host.code())));
    wait("Боб вышел", || (host.guests() == 0).then_some(()));
    let bob = connect(&host, "БОБ", BOB, host.code());
    let vera = connect(&host, "Вера", [9; 16], host.code());
    let (b, v) = (seen(&bob).player, seen(&vera).player);
    let show = |lines: &net::Lines| -> Vec<String> {
        let line = |l: &net::ChatLine| match &l.author {
            Some((_, name)) => format!("{name}: {}", l.text),
            None => l.text.ru(),
        };
        lines.iter().map(line).collect()
    };
    let until = |what: &str, lines: &dyn Fn() -> net::Lines| {
        wait(what, || {
            let all = show(&lines());
            (all.last().is_some_and(|l| l == what)).then_some(all)
        })
    };

    host.say("Привет, друзья! Ёж").unwrap();
    until("Алиса: Привет, друзья! Ёж", &|| {
        bob.chat()
    });
    bob.say("\u{202e}Боб\nтут\u{7}").unwrap();
    until("Боб: Боб тут", &|| vera.chat());
    vera.say("И я").unwrap();
    for lines in [&(|| host.chat()) as &dyn Fn() -> _, &|| bob.chat(), &|| {
        vera.chat()
    }] {
        let all = until("Вера: И я", lines);
        let said = ["Алиса: Привет, друзья! Ёж", "Боб: Боб тут", "Вера: И я"];
        assert_eq!(all[all.len() - 3..], said);
        for joined in [
            "Боб теперь в игре",
            "Боб больше не в игре",
            "Вера теперь в игре",
        ] {
            assert!(all.iter().any(|l| l == joined), "{joined}: {all:?}");
        }
    }
    assert_eq!(host.chat().last().unwrap().author, Some((v, "Вера".into())));

    // поток сообщений: принимается только запас, отказ видит один отправитель
    for i in 0..30 {
        let _ = vera.say(&format!("флуд {i}"));
    }
    wait("отказ", || {
        vera.refusal()
            .filter(|r| r.ru().starts_with("Слишком часто"))
    });
    vera.send(Command::Prospect).unwrap();
    let _ = reply(&vera);
    let flood = |lines: &net::Lines| show(lines).iter().filter(|l| l.contains("флуд")).count();
    assert!((3..8).contains(&flood(&host.chat())));
    assert!(!show(&host.chat()).iter().any(|l| l.contains("Слишком")));

    // заглушённый не пишет и после возвращения, остальные пишут
    host.mute(b, true);
    assert!(host.is_muted(b));
    until("Хозяин отключил чат игроку Боб", &|| bob.chat());
    let refused = |client: &Client| {
        let reason = wait("отказ", || client.refusal());
        assert_eq!(reason, "Хозяин отключил вам чат");
    };
    bob.say("слышно?").unwrap();
    refused(&bob);
    drop(bob);
    until("Боб больше не в игре", &|| vera.chat());
    let bob = connect(&host, "Боб", BOB, host.code());
    // история пришла вместе с возвращением
    let history = until("Боб теперь в игре", &|| bob.chat());
    assert!(history.iter().any(|l| l == "Боб: Боб тут"), "{history:?}");
    assert!(!history.iter().any(|l| l.contains("слышно")));
    bob.say("а так?").unwrap();
    refused(&bob);
    // другое имя с тем же ключом не помогает
    drop(bob);
    let bob = connect(&host, "Борис", BOB, host.code());
    seen(&bob);
    bob.say("это не я").unwrap();
    refused(&bob);
    host.mute(b, false);
    bob.say("спасибо").unwrap();
    until("Борис: спасибо", &|| vera.chat());

    // закрытая и снова открытая партия начинает чат заново
    drop(host);
    let host = Host::open(&sim, "Алиса", LOCAL).unwrap();
    assert!(host.chat().is_empty());
    drop((bob, vera, host, sim));
    std::fs::remove_dir_all(dir).unwrap();
}

/// Сырое соединение с хозяином: что он ответил до закрытия.
fn raw(port: u16, data: &[u8]) -> Vec<u8> {
    let mut stream = TcpStream::connect((LOCAL, port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let _ = stream.write_all(data);
    let mut answer = Vec::new();
    let _ = stream.read_to_end(&mut answer);
    answer
}

fn frame(body: &[u8]) -> Vec<u8> {
    [&(body.len() as u32).to_le_bytes()[..], body].concat()
}

#[test]
fn broken_and_hostile_guests_do_not_disturb_the_game() {
    let _ports = ports();
    let (store, dir) = store("hostile");
    let sim = Simulation::start(MAP.clone(), store, Slot::FIRST, None).unwrap();
    let host = Host::open(&sim, "Алиса", LOCAL).unwrap();
    let port = host.port();
    // слишком длинное, пустое и бессмысленное первое сообщение: ответа нет
    for data in [
        vec![0xff; 5000],
        frame(&[]),
        frame(&[0xff; 200]),
        b"GET / HTTP/1.1\r\n\r\n".into(),
    ] {
        assert!(raw(port, &data).is_empty());
    }
    // другая версия получает понятный отказ
    let hello = (0u32, 0u32, "Боб", BOB, host.code());
    let answer = raw(port, &frame(&postcard::to_allocvec(&hello).unwrap()));
    let refusal: Result<CompanyId, String> = postcard::from_bytes(&answer[4..]).unwrap();
    assert!(refusal.unwrap_err().contains("другая версия"));
    // поиск не отвечает на мусор
    let udp = UdpSocket::bind((LOCAL, 0)).unwrap();
    udp.set_read_timeout(Some(Duration::from_millis(400)))
        .unwrap();
    for junk in [&b"?"[..], &[0; 1000]] {
        udp.send_to(junk, SocketAddr::new(LOCAL, port)).unwrap();
    }
    assert!(udp.recv_from(&mut [0; 64]).is_err());
    // молчащие соединения не мешают войти
    let idle: Vec<_> = (0..10)
        .map(|_| TcpStream::connect((LOCAL, port)).unwrap())
        .collect();
    let bob = connect(&host, "Боб", BOB, host.code());
    seen(&bob);
    // поток команд не рвёт связь и не останавливает игру
    let mut sent = 0;
    for _ in 0..2000 {
        sent += usize::from(bob.send(Command::Prospect).is_ok());
    }
    assert!(sent < 2000);
    let day = sim.snapshot().unwrap().game.world.cities.day;
    wait("дни идут", || {
        (sim.snapshot()?.game.world.cities.day > day).then_some(())
    });
    assert_eq!(bob.status(), Status::Playing);
    assert!(Client::connect("", "Боб", BOB, host.code(), MAP.clone()).is_err());
    assert!(Client::connect("127.0.0.1", "Боб", BOB, "123", MAP.clone()).is_err());
    drop((idle, bob, host, sim));
    // порт освобождён
    assert!(PORTS.contains(&port) && TcpStream::connect((LOCAL, port)).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn seats_are_limited() {
    let _ports = ports();
    let (store, dir) = store("full");
    let sim = Simulation::start(MAP.clone(), store, Slot::FIRST, None).unwrap();
    let host = Host::open(&sim, "Алиса", LOCAL).unwrap();
    let join = |n: u8| connect(&host, &format!("Игрок {n}"), [n; 16], host.code());
    let all: Vec<_> = (1..net::MAX_PLAYERS as u8).map(join).collect();
    all.iter().for_each(|c| drop(seen(c)));
    assert_eq!(closed(&join(20)), "В игре уже нет мест");
    drop(all);
    drop((host, sim));
    std::fs::remove_dir_all(dir).unwrap();
}

/// Названия и логотипы видят все, хранит их хозяин, а вернувшийся друг получает свои обратно.
#[test]
fn names_and_logos_are_shared_and_kept() {
    let _ports = ports();
    let (store, dir) = store("names");
    let sim = Simulation::start(MAP.clone(), store.clone(), Slot::FIRST, None).unwrap();
    wait("партия", || sim.snapshot());
    let own = |byte| Logo::own(vec![byte; logo::PIXELS]).unwrap();
    let me = CompanyId(0);
    sim.logos().set(me, own(1));
    sim.send(Command::Rename("Альфа".into())).unwrap();
    // название, выбранное до открытия партии, остаётся
    let host = Host::open(&sim, "Алиса", LOCAL).unwrap();
    let bob = connect(&host, "Боб", BOB, host.code());
    let id = seen(&bob).player;
    // логотип хозяина приходит раньше первого снимка, своего у гостя ещё нет
    assert_eq!(bob.logos().chosen(me), Some(own(1)));
    assert_eq!(bob.logos().chosen(id), None);
    assert_eq!(seen(&bob).world.companies[0].name, "Альфа");

    for (name, reason) in [
        ("  ", "Введите название"),
        ("альфа", "уже занято"),
        ("слишком длинное название компании", "до 20"),
    ] {
        bob.send(Command::Rename(name.into())).unwrap();
        assert!(reply(&bob).unwrap_err().ru().contains(reason), "{name}");
    }
    assert_eq!(seen(&bob).company().name, "Компания Боб");
    bob.send(Command::Rename(" Çedilla  Ñandú ".into()))
        .unwrap();
    reply(&bob).unwrap();
    assert_eq!(seen(&bob).company().name, "Çedilla Ñandú");
    bob.set_logo(&own(2)).unwrap();
    wait("логотип друга у хозяина", || {
        (sim.logos().get(id) == own(2)).then_some(())
    });
    let vera = connect(&host, "Вера", [9; 16], host.code());
    seen(&vera);
    assert_eq!(vera.logos().get(id), own(2));
    assert_eq!(vera.logos().get(me), own(1));
    // смена посреди игры доходит до всех
    sim.logos().set(me, own(3));
    for client in [&bob, &vera] {
        wait("новый логотип хозяина", || {
            (client.logos().get(me) == own(3)).then_some(())
        });
    }
    sim.save().unwrap();
    drop((bob, vera, host, sim));

    let sim = Simulation::start(MAP.clone(), store, Slot::FIRST, None).unwrap();
    wait("загрузка", || sim.snapshot());
    let host = Host::open(&sim, "Алиса", LOCAL).unwrap();
    let bob = connect(&host, "Боб", BOB, host.code());
    assert_eq!(seen(&bob).company().name, "Çedilla Ñandú");
    assert_eq!(seen(&bob).world.companies[0].name, "Альфа");
    assert_eq!(bob.logos().chosen(id), Some(own(2)));
    assert_eq!(bob.logos().chosen(me), Some(own(3)));
    drop((bob, host, sim));
    std::fs::remove_dir_all(dir).unwrap();
}
