//! Игровой сеанс без окна. Размер шага меняет время ожидания, а не правила дня.
use bevy_tasks::TaskPoolBuilder;
use di_core::{
    clock::{Clock, LATE, Speed},
    command::{Finance, UnitAction},
    finance::{Bank, Npc, Side, Stock},
    save::{Slot, Store},
    *,
};
use std::{fs, io::ErrorKind, sync::LazyLock, time::Duration};
static MAP: LazyLock<Country> =
    LazyLock::new(|| Country::new(&TaskPoolBuilder::new().num_threads(4).build()));
const FIRST: BuildingId = BuildingId(1);
const START: Duration = Duration::ZERO;
fn plot() -> PlotId {
    (0..MAP.plot_count())
        .map(PlotId)
        .find(|&id| {
            let p = MAP.site(id).unwrap().plot;
            !p.water && p.firm.is_none()
        })
        .unwrap()
}
fn deli() -> Command {
    Command::BuildTemplate {
        plot: plot(),
        key: "deli".into(),
        style: 1,
    }
}
fn game() -> Game {
    let mut g = Game::new(&MAP, 42);
    g.world.companies[0].cash = 20_000_000.0;
    g.apply(&MAP, deli(), START).unwrap();
    g
}

#[test]
fn commands_check_inputs_before_debiting() {
    let mut g = Game::new(&MAP, 42);
    g.world.companies[0].cash = 1.0;
    let before = g.clone();
    for cmd in [
        deli(),
        Command::Build {
            plot: PlotId(u32::MAX),
            kind: Building::Store,
            style: 0,
        },
        Command::Travel(CityId(u16::MAX)),
        Command::Teleport {
            city: CityId(0),
            x: f64::NAN,
            z: 0.0,
        },
        Command::Finance(Finance::Borrow(Bank::State, f64::NAN, 12)),
    ] {
        assert!(g.apply(&MAP, cmd, START).is_err());
        assert!(g == before);
    }
    let mut g = game();
    let shop = g.company().building(FIRST).unwrap();
    assert_eq!(shop.units.iter().flatten().count(), 7);
    let slot = |slot| UnitRef {
        building: FIRST,
        slot,
    };
    let before = g.clone();
    for cmd in [
        deli(),
        Command::SetStyle(FIRST, 3),
        Command::SetUnit(slot(u8::MAX), UnitKind::Purchase),
        Command::Unit(slot(1), UnitAction::Price(Product::Cheese, f64::NAN)),
        Command::Unit(slot(1), UnitAction::AddSource(Source::Unit(slot(1)))),
    ] {
        assert!(g.apply(&MAP, cmd, START).is_err());
        assert!(g == before);
    }
    g.apply(&MAP, Command::RemoveUnit(slot(0)), START).unwrap();
    assert!(g.company().unit(slot(1)).unwrap().sources.is_empty());
    g.player = CompanyId(100);
    assert!(
        g.apply(&MAP, Command::Finance(Finance::UpgradeStage), START)
            .is_err()
    );
}

#[test]
fn collateral_and_depleted_deposits_survive_rebuilding() {
    let mut g = game();
    g.apply(
        &MAP,
        Command::Finance(Finance::Mortgage(Bank::State, 10_000.0, 60, FIRST)),
        START,
    )
    .unwrap();
    for cmd in [Command::Demolish(FIRST), Command::SellBuilding(FIRST)] {
        assert!(
            g.apply(&MAP, cmd, START)
                .unwrap_err()
                .ru()
                .contains("залоге")
        );
    }
    let plot = MAP
        .city_ids()
        .flat_map(|city| MAP.city(city).deposits.iter())
        .filter_map(|&d| MAP.deposit_plot(d))
        .find(|&p| rules::can_build(&MAP, g.company(), p, Building::Mine).is_ok())
        .unwrap();
    let build = Command::Build {
        plot,
        kind: Building::Mine,
        style: 0,
    };
    g.apply(&MAP, build.clone(), START).unwrap();
    g.world.companies[0].buildings[1].reserve = 345.0;
    g.apply(&MAP, Command::Demolish(BuildingId(2)), START)
        .unwrap();
    g.apply(&MAP, build, START).unwrap();
    assert_eq!(g.company().building(BuildingId(3)).unwrap().reserve, 345.0);
}

/// Лаборатории «Технического университета» разведку не открывают, снос академии — закрывает.
#[test]
fn prospecting_needs_a_standing_life_academy() {
    let mut g = Game::new(&MAP, 42);
    g.world.companies[0].cash = 20_000_000.0;
    let (id, spot) = (0..MAP.deposits.len() as u16)
        .map(DepositId)
        .filter(|&id| MAP.deposit(id).hidden)
        .find_map(|id| Some((id, MAP.deposit_plot(id)?)))
        .unwrap();
    let city = MAP.deposit(id).city;
    let (x, z) = MAP.city(city).plot_center(spot);
    // каждая попытка позже перерыва и с полной энергией
    let mut clock = START;
    let mut prospect = |g: &mut Game| {
        clock += Duration::from_secs(5);
        g.world.companies[0].energy = 100.0;
        g.apply(&MAP, Command::Teleport { city, x, z }, clock)
            .unwrap();
        g.apply(&MAP, Command::Prospect, clock)
    };
    let refused = |g: &mut Game, reply: Result<Phrase, Phrase>| {
        assert!(reply.unwrap_err().ru().contains("Академия наук о жизни"));
        assert_eq!(g.company().energy, 100.0);
    };
    let build = |g: &mut Game, key: &str| {
        let plot = (0..MAP.plot_count())
            .map(PlotId)
            .find(|&p| {
                p != spot && rules::can_build(&MAP, g.company(), p, Building::Academy).is_ok()
            })
            .unwrap();
        let key = key.into();
        g.apply(
            &MAP,
            Command::BuildTemplate {
                plot,
                key,
                style: 0,
            },
            START,
        )
        .unwrap();
        g.company().buildings.last().unwrap().id
    };

    let reply = prospect(&mut g);
    refused(&mut g, reply);
    build(&mut g, "academy_tech");
    let cash = g.company().cash;
    let reply = prospect(&mut g);
    refused(&mut g, reply);
    assert_eq!(g.company().cash, cash);

    let academy = build(&mut g, "academy_life");
    let cash = g.company().cash;
    prospect(&mut g).unwrap();
    assert_eq!(g.company().cash, cash - 5000.0);
    assert_eq!(g.company().energy, 75.0);
    for _ in 0..200 {
        if g.company().knows(&MAP, id) {
            break;
        }
        prospect(&mut g).unwrap();
    }
    assert_eq!(g.company().discovered, [id]);

    // здание на складе и снесённое не считаются, найденное остаётся
    g.world.companies[0].building_mut(academy).unwrap().stored = true;
    let reply = prospect(&mut g);
    refused(&mut g, reply);
    g.world.companies[0].building_mut(academy).unwrap().stored = false;
    prospect(&mut g).unwrap();
    g.apply(&MAP, Command::Demolish(academy), START).unwrap();
    let reply = prospect(&mut g);
    refused(&mut g, reply);
    assert_eq!(g.company().discovered, [id]);
}

/// Остаток на карте: стоящая шахта, затем снесённая.
#[test]
fn reserve_left_follows_the_mine() {
    let mut g = Game::new(&MAP, 42);
    g.world.companies[0].cash = 20_000_000.0;
    let (id, plot) = (0..MAP.deposits.len() as u16)
        .map(DepositId)
        .filter_map(|id| Some((id, MAP.deposit_plot(id)?)))
        .find(|&(_, p)| rules::can_build(&MAP, g.company(), p, Building::Mine).is_ok())
        .unwrap();
    assert_eq!(g.reserve_left(&MAP, id), MAP.deposit(id).reserve);
    let kind = Building::Mine;
    g.apply(
        &MAP,
        Command::Build {
            plot,
            kind,
            style: 0,
        },
        START,
    )
    .unwrap();
    g.world.companies[0].buildings[0].reserve = 345.0;
    assert_eq!(g.reserve_left(&MAP, id), 345.0);
    g.apply(&MAP, Command::Demolish(FIRST), START).unwrap();
    assert_eq!(g.reserve_left(&MAP, id), 345.0);
}

#[test]
fn work_needs_a_station_and_real_seconds_even_on_pause() {
    let mut g = game();
    let desk = UnitRef {
        building: FIRST,
        slot: 2,
    };
    let work = Command::Work(desk, 1.0);
    assert!(g.apply(&MAP, work.clone(), START).is_err());
    for cmd in [
        Command::Enter(FIRST),
        Command::AtStation(desk),
        Command::Speed(Speed::Octuple),
        work.clone(),
        Command::Speed(Speed::Paused),
        Command::Train(Stat::Intellect),
    ] {
        g.apply(&MAP, cmd, START).unwrap();
    }
    let energy = g.company().energy;
    for cmd in [work, Command::Train(Stat::Intellect)] {
        assert!(
            g.apply(&MAP, cmd.clone(), Duration::from_millis(5))
                .is_err()
        );
        g.apply(&MAP, cmd, Duration::from_secs(60)).unwrap();
    }
    assert!(g.company().energy < energy);
    assert_eq!(g.world.cities.day, 0);
}

#[test]
fn accepting_an_investment_requires_five_real_seconds() {
    let mut g = game();
    g.world.companies.push(Company::new(CompanyStage::Sole));
    for _ in 0..2 {
        g.apply(&MAP, Command::Finance(Finance::UpgradeStage), START)
            .unwrap();
    }
    g.world
        .offer_investment(CompanyId(1), g.player, 100_000.0, 0.05)
        .unwrap();
    let id = g.world.companies[1].portfolio.offers[0].id;
    let cmd = Command::Finance(Finance::Respond(id, true));
    assert!(
        g.apply(&MAP, cmd.clone(), Duration::from_millis(4999))
            .is_err()
    );
    g.apply(&MAP, cmd, Duration::from_secs(5)).unwrap();
}

/// Гость, вошедший в давно идущую партию, тоже ждёт пять секунд после входа.
#[test]
fn a_guest_waits_from_the_moment_of_joining() {
    let mut g = game();
    let at = |seconds: u64| Duration::from_secs(3600 + seconds);
    let guest = g.join("Гость", [7; 16], at(0)).unwrap();
    g.world.companies[guest.index()].cash = 1e9;
    for _ in 0..2 {
        let up = Command::Finance(Finance::UpgradeStage);
        g.apply_as(guest, &MAP, up, at(1)).unwrap();
    }
    let host = g.player;
    g.world
        .offer_investment(host, guest, 100_000.0, 0.05)
        .unwrap();
    let id = g.world.companies[host.index()].portfolio.offers[0].id;
    let accept = Command::Finance(Finance::Respond(id, true));
    assert!(g.apply_as(guest, &MAP, accept.clone(), at(4)).is_err());
    g.apply_as(guest, &MAP, accept, at(5)).unwrap();
}

#[test]
fn a_new_level_is_announced_with_the_reply() {
    let mut g = game();
    let boost = g.company().stats.bonus(Stat::Intellect, 0.05);
    let last = (di_core::character::xp_need(1) - 1.0) / boost;
    g.world.companies[0].add_xp(Stat::Strength, last);
    let text = g
        .apply(&MAP, Command::Train(Stat::Strength), START)
        .unwrap();
    assert!(text.ru().ends_with("новый уровень 2!"), "{text}");
}

#[test]
fn pause_resume_and_overshoot_never_queue_days() {
    let mut clock = Clock::new(Speed::Normal);
    assert_eq!(clock.remaining(), Some(Duration::from_secs(3)));
    assert!(!clock.advance(Duration::from_secs(1)));
    clock.select(Speed::Paused).unwrap();
    assert!(!clock.advance(Duration::from_secs(500)));
    clock.select(Speed::Double).unwrap();
    assert_eq!(clock.remaining(), Some(Duration::from_secs(1)));
    assert!(clock.advance(Duration::from_secs(500)));
    assert!(!clock.advance(Duration::ZERO));
    assert_eq!(clock.remaining(), Some(Duration::from_millis(1500)));
}

#[test]
fn load_limits_have_hysteresis_and_recover_the_selection() {
    let mut clock = Clock::new(Speed::Octuple);
    let ms = Duration::from_millis;
    clock.observe(ms(320), ms(16));
    assert_eq!(clock.pace().effective, Speed::Octuple);
    clock.observe(ms(320), ms(16));
    assert_eq!(clock.pace().selected, Speed::Octuple);
    assert_eq!(clock.pace().effective, Speed::Quadruple);
    for _ in 0..4 {
        clock.observe(ms(15), ms(16));
    }
    assert_eq!(clock.pace().limit, Speed::Quadruple);
    clock.observe(ms(15), ms(16));
    assert_eq!(clock.pace().effective, Speed::Octuple);
    for _ in 0..2 {
        clock.observe(ms(15), ms(46));
    }
    assert_eq!(clock.pace().limit, Speed::Quadruple);
    clock.select(Speed::Half).unwrap();
    assert!(clock.select(Speed::Octuple).is_err());
}

/// Секунды на «Максимуме»: `frame` — какой выходит кадр при таком темпе дней.
fn drive(clock: &mut Clock, seconds: u32, day: Duration, frame: impl Fn(f64) -> Duration) {
    for _ in 0..seconds {
        let step = clock.remaining().unwrap();
        let days = (1.0 / step.as_secs_f64()) as u32;
        let now = frame(f64::from(days) * 3.0);
        for _ in 0..days {
            assert!(clock.advance(step));
            clock.observe(day, now);
        }
        let late = if now > LATE { 60 } else { 0 };
        clock.tune(Duration::from_secs(1), Some(late));
    }
}

#[test]
fn max_speed_grows_while_frames_hold_and_backs_off() {
    let ms = Duration::from_millis;
    let mut clock = Clock::new(Speed::Max);
    assert_eq!(clock.pace().rate, 8.0, "начинает с обычной ×8");
    // лёгкая партия: предел — день на кадр
    drive(&mut clock, 20, ms(1), |_| ms(10));
    let rate = clock.pace().rate;
    assert!((150.0..=180.0).contains(&rate), "{rate}");
    // после паузы продолжает с того же темпа
    clock.select(Speed::Paused).unwrap();
    assert_eq!((clock.pace().rate, clock.remaining()), (0.0, None));
    clock.select(Speed::Max).unwrap();
    assert!(clock.pace().rate >= rate);
    // без кадров темп не меняется: город грузится
    let before = clock.remaining();
    clock.tune(Duration::from_secs(1), None);
    assert_eq!(clock.remaining(), before);
    // длинные дни занимают не больше 90 % времени
    drive(&mut clock, 20, ms(50), |_| ms(10));
    let rate = clock.pace().rate;
    assert!((45.0..=55.0).contains(&rate), "{rate}");
    // кадры сбиваются выше ×60: темп держится рядом и редко переходит границу
    let mut clock = Clock::new(Speed::Max);
    let heavy = |rate: f64| ms(if rate > 60.0 { 20 } else { 12 });
    drive(&mut clock, 30, ms(1), heavy);
    let mut over = 0;
    for _ in 0..60 {
        drive(&mut clock, 1, ms(1), heavy);
        let rate = clock.pace().rate;
        assert!((30.0..80.0).contains(&rate), "{rate}");
        over += u32::from(rate > 60.0);
    }
    assert!((1..=12).contains(&over), "{over}");
    // заминка сразу после загрузки разгону не мешает
    let mut clock = Clock::new(Speed::Max);
    clock.tune(Duration::from_secs(1), Some(5));
    drive(&mut clock, 7, ms(1), |_| ms(10));
    assert!(clock.pace().rate > 60.0, "{}", clock.pace().rate);
    // слабому компьютеру — не медленнее обычных скоростей
    drive(&mut clock, 20, ms(1), |_| ms(22));
    assert_eq!(clock.pace().effective, Speed::Max);
    assert_eq!(clock.remaining(), Speed::Octuple.interval());
    // выбрать его можно и под нагрузкой
    drive(&mut clock, 3, ms(1), |_| ms(50));
    assert!(clock.pace().limit < Speed::Octuple);
    clock.select(Speed::Half).unwrap();
    clock.select(Speed::Max).unwrap();
    assert!(clock.remaining() > Speed::Octuple.interval());
}

#[test]
fn identical_days_on_all_speeds_and_one_or_sixteen_threads() {
    let start = game();
    let mut reference = None;
    for count in [1, 16] {
        let pool = TaskPoolBuilder::new().num_threads(count).build();
        for speed in Speed::LEVELS.into_iter().chain([Speed::Max]) {
            let mut g = start.clone();
            g.apply(&MAP, Command::Speed(speed), START).unwrap();
            let mut clock = Clock::new(g.speed);
            for _ in 0..6 {
                let frame = clock.remaining().unwrap() / 5;
                for _ in 0..4 {
                    assert!(!clock.advance(frame));
                }
                assert!(clock.advance(frame));
                g.run_day(&MAP, &pool);
            }
            let data = postcard::to_allocvec(&g.world).unwrap();
            assert!(&data == reference.get_or_insert_with(|| data.clone()));
        }
    }
}

#[test]
fn slots_resume_exactly_and_interrupted_writes_keep_a_valid_generation() {
    let dir = std::env::temp_dir().join(format!("di-store-{}", std::process::id()));
    let store = Store::new(&dir);
    let slot = |n| Slot::from_number(n).unwrap();
    let (a, b) = (Slot::FIRST, slot(12));
    assert!(store.slots().unwrap().is_empty());
    let path = store.path(a);
    let pool = TaskPoolBuilder::new().num_threads(2).build();
    let mut g = game();
    g.run_day(&MAP, &pool);
    g.apply(
        &MAP,
        Command::Finance(Finance::Order(Stock::Npc(Npc::Food), Side::Buy, 10, 1.0)),
        START,
    )
    .unwrap();
    assert_eq!(g.company().portfolio.orders.len(), 1);
    g.apply(&MAP, Command::Travel(CityId(5)), START).unwrap();
    g.apply(&MAP, Command::Speed(Speed::Paused), START).unwrap();
    store.save(a, &g, &MAP).unwrap();
    let load = || store.load(a, &MAP).unwrap().unwrap();
    let mut copy = load().game;
    assert!(copy == g);
    let previous = copy.clone();
    copy.run_day(&MAP, &pool);
    g.run_day(&MAP, &pool);
    assert!(postcard::to_allocvec(&g).unwrap() == postcard::to_allocvec(&copy).unwrap());
    // Сбой создания временного файла посреди второй записи.
    let tmp = path.with_added_extension("tmp");
    fs::create_dir(&tmp).unwrap();
    assert!(store.save(a, &g, &MAP).is_err());
    assert!(load().game == previous);
    fs::remove_dir(tmp).unwrap();
    store.save(b, &g, &MAP).unwrap();
    store.save(a, &g, &MAP).unwrap();
    for ext in ["tmp", "bak.tmp"] {
        fs::write(path.with_added_extension(ext), b"DIWS").unwrap();
        assert!(load().game == g);
    }
    let mut bytes = fs::read(&path).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    fs::write(&path, &bytes).unwrap();
    let restored = load();
    assert!(restored.recovered && restored.game == previous);
    store.save(a, &restored.game, &MAP).unwrap();
    fs::write(&path, b"DIWS").unwrap();
    assert!(load().game == previous);
    bytes[4..8].copy_from_slice(&999u32.to_le_bytes());
    fs::write(&path, &bytes).unwrap();
    assert_eq!(
        store.load(a, &MAP).err().unwrap().kind(),
        ErrorKind::Unsupported
    );
    assert!(store.save(a, &g, &MAP).is_err());
    assert!(store.load(b, &MAP).unwrap().unwrap().game == g);
    assert!(store.load(slot(3), &MAP).unwrap().is_none());
    // партия находится и по одной копии; чужие и временные файлы не считаются
    for name in [
        "slot-7.di.bak",
        "slot-0.di",
        "slot-x.di",
        "slot-5.stats",
        "slot-6.di.tmp",
    ] {
        fs::write(dir.join(name), b"").unwrap();
    }
    assert_eq!(store.slots().unwrap(), [a, slot(7), b]);
    fs::remove_dir_all(dir).unwrap();
}

/// Облик и украшение надеваются на один вид зданий или на все, снимаются и переживают сохранение.
#[test]
fn looks_are_worn_removed_and_saved() {
    use di_core::cosmetics::{Decor, Look, Premium, Series, Skin};
    let mut g = game();
    let pink = Skin::Series(Series::Pink);
    let look = |g: &Game, b: Building| g.looks.0[b.index()];
    let mut run = |command| {
        let reply = g.apply(&MAP, command, START);
        (reply, g.clone())
    };
    for (building, skin) in [
        (Building::Store, Skin::Premium(Premium::Poop)),
        (Building::Office, Skin::Premium(Premium::PiggyBank)),
        (Building::Bank, pink),
        (Building::CarShop, pink),
    ] {
        let (reply, g) = run(Command::Wear(Some(building), Some(skin)));
        assert!(reply.is_err() && look(&g, building) == Look::default());
    }
    for &building in Building::ALL {
        for skin in Skin::all_for(building) {
            let (reply, g) = run(Command::Wear(Some(building), Some(skin)));
            assert_eq!(reply.unwrap().ru(), format!("Надето: {}", skin.name().ru()));
            assert_eq!(look(&g, building).skin, Some(skin));
        }
        for &decor in Decor::ALL {
            let (reply, g) = run(Command::Decorate(Some(building), Some(decor)));
            assert_eq!(
                reply.unwrap().ru(),
                format!("Надето: {}", decor.def().name.ru())
            );
            assert_eq!(look(&g, building).decor, Some(decor));
        }
    }
    let (_, dressed) = run(Command::Wear(Some(Building::Store), Some(pink)));
    let dir = std::env::temp_dir().join(format!("di-looks-{}", std::process::id()));
    let store = Store::new(&dir);
    store.save(Slot::FIRST, &dressed, &MAP).unwrap();
    let loaded = store.load(Slot::FIRST, &MAP).unwrap().unwrap().game;
    fs::remove_dir_all(dir).unwrap();
    assert!(loaded == dressed);
    assert_eq!(look(&loaded, Building::Store).skin, Some(pink));
    // «на все» не трогает здания, которым серия не идёт
    let (reply, g) = run(Command::Wear(None, Some(pink)));
    assert_eq!(reply.unwrap(), "«Розовая серия» — на 20 видах зданий");
    assert_eq!(look(&g, Building::Bank), look(&dressed, Building::Bank));
    let (_, g) = run(Command::Wear(Some(Building::Store), None));
    assert_eq!(look(&g, Building::Store).skin, None);
    assert_eq!(look(&g, Building::Farm).skin, Some(pink));
    run(Command::Wear(None, None)).0.unwrap();
    let (reply, g) = run(Command::Decorate(None, None));
    assert_eq!(reply.unwrap(), "Снято со всех зданий");
    assert!(g.looks == Default::default());
}

#[test]
fn property_sales_and_floors_only_spend_on_success() {
    let mut g = Game::new(&MAP, 72);
    g.world.companies[0].cash = 5_000_000.0;
    g.apply(
        &MAP,
        Command::Build {
            plot: plot(),
            kind: Building::Housing,
            style: 0,
        },
        START,
    )
    .unwrap();
    let rent = g.company().building(FIRST).unwrap().rent;
    g.apply(&MAP, Command::SetRent(FIRST, rent * 2.0), START)
        .unwrap();
    // без спроса покупателя нет, и ничего не меняется
    let births = |g: &mut Game, birth| {
        let city = MAP.city_of(plot()).unwrap();
        let state = g.world.cities.get_mut(city);
        (state.birth, state.unemployment) = birth;
    };
    births(&mut g, (0.0, 0.5));
    let before = g.clone();
    for cmd in [Command::SellUnits(FIRST, 1), Command::SellBuilding(FIRST)] {
        let refusal = g.apply(&MAP, cmd, START).unwrap_err();
        assert!(refusal.ru().starts_with("Нет покупателя"), "{refusal}");
        assert!(g == before);
    }
    births(&mut g, (0.02, 0.0));
    g.apply(&MAP, Command::SellUnits(FIRST, 1), START).unwrap();
    assert_eq!(g.company().building(FIRST).unwrap().sold, 1);
    g.world.companies[0].cash = 0.0;
    let before = g.clone();
    for cmd in [
        Command::SellUnits(FIRST, u32::MAX),
        Command::AddFloor(FIRST),
        Command::SetRent(FIRST, f64::INFINITY),
    ] {
        assert!(g.apply(&MAP, cmd, START).is_err());
        assert!(g == before);
    }
    g.world.companies[0].cash = 5_000_000.0;
    g.apply(&MAP, Command::AddFloor(FIRST), START).unwrap();
    assert_eq!(g.company().building(FIRST).unwrap().floors, 2);
    g.apply(&MAP, Command::SellBuilding(FIRST), START).unwrap();
    assert!(g.company().buildings.is_empty());
}

#[test]
fn driving_checks_the_receiver_before_paying_once() {
    use di_core::company::{Lot, Shipment};
    use di_core::country::HaulierId;
    let mut g = game();
    let to = UnitRef {
        building: FIRST,
        slot: 0,
    };
    let city = MAP.city_of(plot()).unwrap();
    g.world.companies[0].shipments.push(Shipment {
        id: 1,
        product: Product::Cheese,
        lot: Lot {
            amount: 10.0,
            quality: 1.0,
            generation: None,
        },
        to,
        from_city: CityId(1),
        to_city: city,
        sent: 0,
        arrives: 2,
        kind: Carrier::Truck,
        haulier: HaulierId::City { city, number: 0 },
        cost: 250.0,
        driving: false,
    });
    let before = g.company().cash;
    // город получателя и улица обязательны
    g.apply(&MAP, Command::Travel(CityId(1)), START).unwrap();
    let refused = g.apply(&MAP, Command::Drive(1), START).unwrap_err();
    assert!(refused.ru().contains(&MAP.city(city).name.ru()));
    g.apply(&MAP, Command::Enter(FIRST), START).unwrap();
    assert!(g.apply(&MAP, Command::Drive(1), START).is_err());
    g.apply(&MAP, Command::Travel(city), START).unwrap();
    let text = g.apply(&MAP, Command::Drive(1), START).unwrap();
    assert!(
        text.ru().contains("Сыр") && text.ru().contains("×10"),
        "{text}"
    );
    assert!(g.apply(&MAP, Command::Drive(1), START).is_err());
    assert!(g.apply(&MAP, Command::Enter(FIRST), START).is_err());
    assert!(g.apply(&MAP, Command::FinishDrive(1), START).is_err());
    assert_eq!(g.company().cash, before);
    // за рулём груз ждёт игрока, после отказа едет сам
    g.apply(&MAP, Command::StopDrive, START).unwrap();
    assert!(g.driven().is_none());
    assert!(g.apply(&MAP, Command::StopDrive, START).is_err());
    // уехал в другой город или не успел за 10 минут — тоже
    g.apply(&MAP, Command::Drive(1), START).unwrap();
    g.apply(&MAP, Command::Travel(CityId(1)), START).unwrap();
    assert!(g.driven().is_none());
    g.apply(&MAP, Command::Travel(city), START).unwrap();
    g.apply(&MAP, Command::Drive(1), START).unwrap();
    let (x, z) = MAP.city(city).plot_center(plot());
    g.location = command::Location::Street { city, x, z };
    let late = START + Duration::from_secs(601);
    let text = g.apply(&MAP, Command::FinishDrive(1), late).unwrap();
    assert!(text.ru().contains("отменена") && g.driven().is_none());
    assert_eq!((g.company().cash, g.company().shipments.len()), (before, 1));

    g.apply(&MAP, Command::Drive(1), START).unwrap();
    // загруженная партия за руль не сажает
    let dir = std::env::temp_dir().join(format!("di-drive-{}", std::process::id()));
    let store = Store::new(&dir);
    let slot = Slot::FIRST;
    store.save(slot, &g, &MAP).unwrap();
    let loaded = store.load(slot, &MAP).unwrap().unwrap().game;
    assert!(loaded.driven().is_none() && loaded.company().shipments.len() == 1);
    std::fs::remove_dir_all(&dir).unwrap();
    let text = g.apply(&MAP, Command::FinishDrive(1), START).unwrap();
    assert!(text.ru().contains("Премия за доставку: $375"), "{text}");
    assert!(g.company().cash > before);
    assert_eq!(
        g.company().unit(to).unwrap().stock.amount(Product::Cheese),
        10.0
    );
    assert!(g.apply(&MAP, Command::FinishDrive(1), START).is_err());
}

/// Перевозчика выбирают закупка и сбыт, и только из работающих в городе отдела.
#[test]
fn carriers_are_chosen_with_a_reason_for_every_refusal() {
    use di_core::country::HaulierId;
    let mut g = game();
    let city = MAP.city_of(plot()).unwrap();
    let shop = g.company().building(FIRST).unwrap();
    let at = |kind| shop.units().find(|(_, u)| u.kind == kind).unwrap().0;
    let (purchase, retail) = (at(UnitKind::Purchase), at(UnitKind::Retail));
    let pick =
        |g: &mut Game, at, id| g.apply(&MAP, Command::Unit(at, UnitAction::Carrier(id)), START);
    let last = MAP.city(city).hauliers.last().unwrap();
    let text = pick(&mut g, purchase, last.haulier.id).unwrap();
    assert!(text.ru().contains(&last.name.ru()), "{text}");
    assert_eq!(
        g.company().unit(purchase).unwrap().carrier,
        Some(last.haulier.id)
    );
    let before = g.clone();
    let hired = HaulierId::Hired {
        owner: g.player,
        unit: purchase,
    };
    let other = MAP.city(CityId(1)).hauliers[0].haulier.id;
    for (at, id, words) in [
        (retail, last.haulier.id, "оптовый сбыт и закупка"),
        (purchase, hired, "свой автопарк"),
        (purchase, HaulierId::Own(retail), "не работает"),
        (purchase, other, "не работает"),
    ] {
        let refused = pick(&mut g, at, id).unwrap_err();
        assert!(refused.ru().contains(words), "{refused}");
        assert!(g == before);
    }
}
