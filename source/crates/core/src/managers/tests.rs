use std::sync::LazyLock;
use std::time::Duration;

use bevy_tasks::TaskPoolBuilder;

use super::*;
use crate::save::{Slot, Store};
use crate::setup::Setup;
use crate::{Command, PlotId};

static MAP: LazyLock<Country> =
    LazyLock::new(|| Country::new(&TaskPoolBuilder::new().num_threads(4).build()));
const PLAYER: CompanyId = CompanyId(0);

fn act(game: &mut Game, command: Command) -> Reply {
    game.apply(&MAP, command, Duration::ZERO)
}

fn hire(game: &mut Game, role: Role) {
    act(game, Command::Manager(role, true)).unwrap();
}

fn set(game: &mut Game, limit: Limit, value: f64) {
    act(game, Command::ManagerLimit(limit, value)).unwrap();
}

fn build(game: &mut Game, templates: &[&str]) {
    let mut plots = (0..MAP.plot_count()).map(PlotId);
    for key in templates {
        let built = plots.any(|plot| {
            let key = (*key).into();
            let style = 0;
            act(game, Command::BuildTemplate { plot, key, style }).is_ok()
        });
        assert!(built, "{key}");
    }
}

/// Партия с предприятиями, прожившая `days` дней.
fn game(templates: &[&str], days: u32) -> Game {
    let mut game = Game::new(&MAP, 42);
    game.world.companies[0].cash = 5_000_000.0;
    build(&mut game, templates);
    run(&mut game, days, 4);
    game
}

fn run(game: &mut Game, days: u32, threads: usize) {
    let pool = TaskPoolBuilder::new().num_threads(threads).build();
    for _ in 0..days {
        game.run_day(&MAP, &pool);
    }
}

fn units(game: &Game, kind: UnitKind) -> Vec<(UnitRef, Unit)> {
    let units = game.company().buildings.iter().flat_map(|b| b.units());
    let found = units.filter(|(_, u)| u.kind == kind);
    found.map(|(at, u)| (at, u.clone())).collect()
}

fn log(game: &Game, role: Role) -> Vec<What> {
    let log = game.company().managers.log.iter().map(|d| d.what);
    log.filter(|w| w.role() == role).collect()
}

fn city(at: UnitRef, game: &Game) -> CityId {
    let plot = game.company().building(at.building).unwrap().plot;
    MAP.city_of(plot).unwrap()
}

#[test]
fn hiring_costs_a_month_and_firing_keeps_the_limits() {
    let mut g = game(&[], 0);
    for &role in Role::ALL {
        let fee = g.company().manager_pay(role);
        assert!(fee > 0.0);
        g.world.companies[0].cash = fee - 1.0;
        assert!(act(&mut g, Command::Manager(role, true)).is_err());
        assert!(act(&mut g, Command::Manager(role, false)).is_err());
        assert!(g.company().managers.get(role).is_none());
        g.world.companies[0].cash = fee * 2.0;
        hire(&mut g, role);
        assert!((g.company().cash - fee).abs() < 1e-9);
        assert_eq!(g.company().managers.get(role).unwrap().paid, fee);
        assert!(act(&mut g, Command::Manager(role, true)).is_err());
    }
    set(&mut g, Limit::Markup, 25.0);
    act(&mut g, Command::Manager(Role::Prices, false)).unwrap();
    assert!(g.company().managers.get(Role::Prices).is_none());
    assert_eq!(g.company().managers.limit(Limit::Markup), 25.0);
}

#[test]
fn limits_are_checked() {
    for &limit in Limit::ALL {
        let mut g = game(&[], 0);
        let def = limit.def();
        for bad in [def.min - 1.0, def.max * 2.0, f64::NAN, f64::INFINITY] {
            assert!(act(&mut g, Command::ManagerLimit(limit, bad)).is_err());
        }
        assert_eq!(g.company().managers.limit(limit), def.default, "{limit:?}");
        for &good in def.presets {
            set(&mut g, limit, good);
        }
    }
    let mut g = game(&[], 0);
    // пределы зарплаты двигают друг друга
    set(&mut g, Limit::SalaryFrom, 180.0);
    set(&mut g, Limit::SalaryTo, 120.0);
    assert_eq!(g.company().managers.limit(Limit::SalaryFrom), 120.0);
    set(&mut g, Limit::SalaryFrom, 150.0);
    assert_eq!(g.company().managers.limit(Limit::SalaryTo), 150.0);
}

/// Кто не помещается в предел, тот не работает и денег не берёт; деньги появились — вышел снова.
#[test]
fn pay_never_takes_the_account_below_the_reserve() {
    let mut g = game(&["grocery"], 3);
    Role::ALL.iter().for_each(|&r| hire(&mut g, r));
    set(&mut g, Limit::Reserve, 10_000.0);
    let pay = |g: &Game, r| g.company().manager_pay(r) / 30.0;
    // хватает двоим первым
    let two = pay(&g, Role::Affairs) + pay(&g, Role::Buyer);
    g.world.companies[0].cash = 10_000.0 + two + 0.01;
    g.world.pay_managers(PLAYER);
    let working = |g: &Game| {
        let all = Role::ALL.iter();
        all.map(|&r| g.company().managers.get(r).unwrap().working)
            .collect::<Vec<_>>()
    };
    assert_eq!(working(&g), [true, true, false, false, false]);
    assert!((g.company().cash - 10_000.01).abs() < 1e-6);
    for cash in [9_999.0, 0.0, -500.0] {
        g.world.companies[0].cash = cash;
        g.world.pay_managers(PLAYER);
        assert_eq!(working(&g), [false; 5]);
        assert_eq!(g.company().cash, cash);
        let before = g.company().clone();
        g.managers_day(&MAP);
        assert!(*g.company() == before);
    }
    g.world.companies[0].cash = 1e6;
    g.world.pay_managers(PLAYER);
    assert_eq!(working(&g), [true; 5]);
}

/// Закупщик меняет случайных поставщиков на выгодных, но не трогает свои отделы и закупку без
/// поставщиков.
#[test]
fn buyer_finds_better_suppliers_within_the_quality_limit() {
    let mut g = game(&["grocery"], 0);
    let (at, unit) = units(&g, UnitKind::Purchase).remove(0);
    let product = unit.product.unwrap();
    let mut sellers: Vec<_> = (0..MAP.firms.len() as u16)
        .map(FirmId)
        .filter(|&f| MAP.firm(f).offer(product).is_some())
        .collect();
    let landed = |g: &Game, f: FirmId| {
        let i = g.world.firms.offer_index(f, product).unwrap();
        let offer = &g.world.firms.offers[i];
        let from = MAP.firm(f).city;
        let trip = crate::rules::transport_cost(&MAP, product, from, city(at, g));
        worth((offer.price.now + trip, offer.quality))
    };
    sellers.sort_by(|a, b| landed(&g, *b).total_cmp(&landed(&g, *a)));
    let worst = sellers[0];
    let sources = |g: &mut Game, list: &[Source]| {
        act(g, Command::Unit(at, UnitAction::ClearSources)).unwrap();
        for &s in list {
            act(g, Command::Unit(at, UnitAction::AddSource(s))).unwrap();
        }
    };
    sources(&mut g, &[Source::Firm(worst), Source::Port]);
    let mut empty = g.clone();
    hire(&mut g, Role::Buyer);
    let now = g.company().unit(at).unwrap().sources.clone();
    assert!(
        !now.contains(&Source::Firm(worst)) && now.len() >= 2,
        "{now:?}"
    );
    assert_eq!(now.last(), Some(&Source::Port));
    let decision = log(&g, Role::Buyer)[0];
    let What::Supplier {
        first,
        was,
        now: price,
        ..
    } = decision
    else {
        panic!("{decision:?}");
    };
    assert_eq!(Some(&first), now.first());
    assert!(worth(price) < worth(was) * WORTH);
    // второй обход менять нечего
    let done = g.company().managers.log.len();
    g.review(&MAP, PLAYER, Role::Buyer);
    assert_eq!(g.company().managers.log.len(), done);
    // лучше предела качества никого нет — порт хуже прежних, поэтому всё остаётся как было
    set(&mut g, Limit::Quality, 100.0);
    g.review(&MAP, PLAYER, Role::Buyer);
    assert_eq!(g.company().unit(at).unwrap().sources, now);

    sources(&mut empty, &[]);
    hire(&mut empty, Role::Buyer);
    assert!(empty.company().unit(at).unwrap().sources.is_empty());
}

/// Цена идёт шагами к наибольшей прибыли и остаётся между пределами игрока.
#[test]
fn prices_grow_the_profit_and_stay_within_limits() {
    let start = game(&["grocery"], 10);
    let mut alone = start.clone();
    run(&mut alone, 120, 4);
    let mut g = start.clone();
    hire(&mut g, Role::Prices);
    run(&mut g, 120, 4);
    assert!(g.company().cash > alone.company().cash);
    assert!(!log(&g, Role::Prices).is_empty());

    let mut tight = start;
    set(&mut tight, Limit::Markup, 0.0);
    set(&mut tight, Limit::PriceCap, 130.0);
    hire(&mut tight, Role::Prices);
    run(&mut tight, 60, 4);
    for (_, hall) in units(&tight, UnitKind::Retail) {
        for (product, price) in &hall.prices {
            let cap = product.def().base_price * 1.3;
            assert!(*price <= cap + 0.01, "{product:?}: {price} > {cap}");
        }
    }
}

#[test]
fn better_price_follows_the_market_formula() {
    // своя доля мала: дешевле закупки не продать, дорогой товар при большой доле дешеветь не должен
    assert_eq!(better_price(100.0, 50.0, 0.0, 100.0, 50.0), 95.0);
    assert_eq!(better_price(100.0, 50.0, 50.0, 100.0, 50.0), 105.0);
    assert!(better_price(100.0, 95.0, 10.0, 100.0, 50.0) > 100.0);
    assert!(better_price(100.0, 10.0, 10.0, 100.0, 50.0) < 100.0);
    // от любой цены приходит к одной и той же и там останавливается
    let settle = |mut price: f64| {
        let pull = |p: f64| (0.2 / 0.8) * (100.0 / p).powi(2);
        for _ in 0..200 {
            let sold = 1000.0 * pull(price) / (pull(price) + 1.0);
            price = better_price(price, 40.0, sold, 1000.0, 5000.0);
        }
        price
    };
    // наибольшая прибыль по этой формуле — при цене 40 + √(40² + 50²) ≈ 104
    for start in [45.0, 300.0] {
        assert!(
            (settle(start) / 104.0 - 1.0).abs() < 0.1,
            "{}",
            settle(start)
        );
    }
}

/// Кадровик возвращает отставшую зарплату к средней, а при нехватке людей платит больше.
#[test]
fn staff_manager_keeps_salaries_in_the_range() {
    let mut g = game(&["bakery"], 20);
    let (at, _) = units(&g, UnitKind::Manufacture).remove(0);
    let home = city(at, &g);
    let wage = g.world.cities.get(home).wage;
    let low = Some((wage * 0.5).floor());
    act(&mut g, Command::Unit(at, UnitAction::Salary(low))).unwrap();
    g.world.cities.get_mut(home).free = 1e6;
    hire(&mut g, Role::Staff);
    // ровно средняя: без записи она сама следует за городом
    assert_eq!(g.company().unit(at).unwrap().salary, None);
    assert_eq!(log(&g, Role::Staff).len(), 1);

    // людей нет ни в отделе, ни в городе
    g.world.cities.get_mut(home).free = 0.0;
    g.world.companies[0].unit_mut(at).unwrap().staff = 0.0;
    for _ in 0..6 {
        g.review(&MAP, PLAYER, Role::Staff);
    }
    let salary = |g: &Game| g.company().unit(at).unwrap().salary.unwrap_or(wage) / wage;
    assert!((salary(&g) - 1.3).abs() < 0.01, "{}", salary(&g));
    // на прибавку денег сверх предела нет
    let cash = g.company().cash;
    set(&mut g, Limit::SalaryTo, 200.0);
    set(&mut g, Limit::Reserve, cash);
    g.review(&MAP, PLAYER, Role::Staff);
    assert!((salary(&g) - 1.3).abs() < 0.01);
    // отдел набран, но свободных рук в городе нет: снижать рано, иначе люди уйдут и всё начнётся снова
    let unit = g.world.companies[0].unit_mut(at).unwrap();
    unit.staff = f64::from(unit.kind.workers(unit.level));
    set(&mut g, Limit::SalaryTo, 130.0);
    g.review(&MAP, PLAYER, Role::Staff);
    assert!((salary(&g) - 1.3).abs() < 0.01);
    // люди появились — плата возвращается к обычной
    g.world.cities.get_mut(home).free = 1e6;
    for _ in 0..10 {
        g.review(&MAP, PLAYER, Role::Staff);
    }
    assert_eq!(g.company().unit(at).unwrap().salary, None);
}

/// Логист берёт самого дешёвого, а с разрешением игрока — самого быстрого в пределах цены.
#[test]
fn logistics_follows_the_fare_limit() {
    let mut g = game(&["grocery"], 5);
    let mut fast = g.clone();
    hire(&mut g, Role::Logistics);
    let cheap = log(&g, Role::Logistics);
    assert!(!cheap.is_empty());
    for what in &cheap {
        let What::Carrier { was, now, .. } = what else {
            panic!("{what:?}")
        };
        assert!(now.0 < was.0 * WORTH);
    }
    set(&mut fast, Limit::Fare, 1000.0);
    hire(&mut fast, Role::Logistics);
    let days = |g: &Game| -> u32 {
        let log = log(g, Role::Logistics);
        let days = log.iter().map(|w| match w {
            What::Carrier { now, .. } => now.1,
            _ => 0,
        });
        days.sum()
    };
    assert!(days(&fast) < days(&g));
}

/// Команда из `actions` применяется целиком или не меняет ничего.
#[test]
fn a_refused_decision_changes_nothing() {
    let mut g = game(&["grocery"], 0);
    let (at, unit) = units(&g, UnitKind::Purchase).remove(0);
    let actions = vec![
        UnitAction::ClearSources,
        UnitAction::AddSource(Source::Port),
        UnitAction::AddSource(Source::Port),
    ];
    assert!(!g.apply_manager(&MAP, PLAYER, at, actions));
    assert!(*g.company().unit(at).unwrap() == unit);
}

/// Партия с ботами и всеми менеджерами одинакова на 1 и 16 потоках и продолжается после загрузки.
#[test]
fn threads_and_saves_do_not_change_managers() {
    let start = {
        let mut g = Game::with_setup(&MAP, 9, &Setup::default());
        g.world.companies[0].cash = 5_000_000.0;
        build(&mut g, &["farm_wheat", "bakery", "grocery", "clothes"]);
        Role::ALL.iter().for_each(|&r| hire(&mut g, r));
        g
    };
    let (mut one, mut many) = (start.clone(), start);
    run(&mut one, 60, 1);
    run(&mut many, 60, 16);
    assert!(one == many);
    assert!(one.company().managers.log.len() > 10);
    for bot in &one.world.bots {
        let company = &one.world.companies[bot.company.index()];
        assert!(company.managers == Managers::default());
    }

    let dir = std::env::temp_dir().join(format!("di-managers-7-{}", std::process::id()));
    let store = Store::new(&dir);
    store.save(Slot::FIRST, &one, &MAP).unwrap();
    let mut loaded = store.load(Slot::FIRST, &MAP).unwrap().unwrap().game;
    assert!(loaded == one);
    run(&mut one, 20, 4);
    run(&mut loaded, 20, 4);
    assert!(loaded == one);
    // испорченные пределы не принимаются
    loaded.world.companies[0].managers.limits[0] = f64::NAN;
    assert!(store.save(Slot::FIRST, &loaded, &MAP).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

/// Партия версии 8 открывается: духа в ней нет, а нанятый кадровик денег на него не тратит.
#[test]
fn version_eight_opens_with_calm_people() {
    let mut g = game(&["bakery"], 5);
    hire(&mut g, Role::Staff);
    let dir = std::env::temp_dir().join(format!("di-v8-{}", std::process::id()));
    let store = Store::new(&dir);
    store.save(Slot::FIRST, &g, &MAP).unwrap();
    let path = store.path(Slot::FIRST);
    let mut data = std::fs::read(&path).unwrap().split_off(12);
    let company = g.company();
    let m = &company.managers;
    let now = (vec![m], &g.world.rivalry, vec![company.spirits()]);
    data.truncate(data.len() - postcard::to_allocvec(&now).unwrap().len());
    let limits: [f64; 7] = m.limits[..7].try_into().unwrap();
    let old = vec![(&m.hired, limits, &m.log)];
    data.extend(postcard::to_allocvec(&old).unwrap());
    let mut file = b"DIWS".to_vec();
    file.extend(8u32.to_le_bytes());
    file.extend(crc32fast::hash(&data).to_le_bytes());
    file.extend(data);
    std::fs::write(&path, file).unwrap();

    let mut loaded = store.load(Slot::FIRST, &MAP).unwrap().unwrap().game;
    std::fs::remove_dir_all(dir).unwrap();
    let company = &mut loaded.world.companies[0];
    assert_eq!(company.buildings[0].spirit.value, crate::spirit::START);
    assert_eq!(company.managers.limit(Limit::Spirit), 0.0);
    assert_eq!(
        company.managers.limits[..7],
        g.company().managers.limits[..7]
    );
    company.buildings[0].spirit.value = 5.0;
    run(&mut loaded, 30, 4);
    assert_eq!(loaded.company().managers.spirit, 0.0);
}

/// В сетевой партии каждый нанимает и настраивает только своих; у вышедшего игрока они стоят.
#[test]
fn every_player_has_their_own_managers() {
    let mut g = game(&["grocery"], 2);
    let friend = g.join("Друг", [7; 16], Duration::ZERO).unwrap();
    let order = |g: &mut Game, c| g.apply_as(friend, &MAP, c, Duration::ZERO);
    order(&mut g, Command::Manager(Role::Buyer, true)).unwrap();
    order(&mut g, Command::ManagerLimit(Limit::Quality, 55.0)).unwrap();
    assert!(g.company().managers == Managers::default());
    hire(&mut g, Role::Staff);
    let theirs = |g: &Game| g.world.companies[friend.index()].managers.clone();
    assert!(theirs(&g).get(Role::Staff).is_none() && theirs(&g).get(Role::Buyer).is_some());
    assert!(order(&mut g, Command::Manager(Role::Staff, false)).is_err());

    g.leave(friend);
    let before = theirs(&g);
    run(&mut g, 10, 4);
    assert!(theirs(&g) == before);
    assert!(order(&mut g, Command::Manager(Role::Buyer, false)).is_err());
}

#[test]
fn bankruptcy_dismisses_managers() {
    let mut g = game(&[], 0);
    hire(&mut g, Role::Buyer);
    g.world.companies[0].go_bankrupt();
    assert!(g.company().managers == Managers::default());
}

fn office(game: &Game) -> Office<'_> {
    Office {
        id: PLAYER,
        country: &MAP,
        world: &game.world,
        company: game.company(),
    }
}

/// Оставить закупке одного поставщика.
fn only(game: &mut Game, at: UnitRef, source: Source) {
    game.world.companies[0].unit_mut(at).unwrap().sources = vec![source];
}

/// Закупка с одной фирмой, которая продаёт её товар, и номера предложений этого товара.
fn one_firm(game: &mut Game) -> (UnitRef, FirmId, Vec<usize>) {
    let (at, unit) = units(game, UnitKind::Purchase).remove(0);
    let product = unit.product.unwrap();
    let firms = (0..MAP.firms.len() as u16).map(FirmId);
    let offers = firms.filter_map(|f| Some((f, game.world.firms.offer_index(f, product)?)));
    let offers: Vec<_> = offers.collect();
    let firm = offers[0].0;
    only(game, at, Source::Firm(firm));
    (at, firm, offers.into_iter().map(|(_, i)| i).collect())
}

/// Малые фирмы дешевле, но всего не привезут: недостающее берётся в порту, а если порт хуже предела
/// качества, поставщик остаётся прежним.
#[test]
fn buyer_never_leaves_a_department_short() {
    let mut g = game(&["grocery"], 5);
    let (at, firm, offers) = one_firm(&mut g);
    for (n, &i) in offers.iter().enumerate() {
        let offer = &mut g.world.firms.offers[i];
        offer.quality = 52.0;
        if n == 0 {
            (offer.price.now, offer.per_day) = (offer.price.now * 5.0, 10_000.0);
        } else {
            offer.per_day = 5.0;
        }
    }
    let mut strict = g.clone();
    hire(&mut g, Role::Buyer);
    let sources = &g.company().unit(at).unwrap().sources;
    assert_eq!(sources.last(), Some(&Source::Port), "{sources:?}");
    assert!(sources.len() > 1 && sources.len() <= MAX_SOURCES);
    set(&mut strict, Limit::Quality, 50.0);
    hire(&mut strict, Role::Buyer);
    assert_eq!(
        strict.company().unit(at).unwrap().sources,
        [Source::Firm(firm)]
    );
}

/// Ради качества закупщик берёт дороже, но только на деньги сверх предела.
#[test]
fn better_quality_waits_for_spare_money() {
    let mut g = game(&["grocery"], 5);
    let (at, firm, offers) = one_firm(&mut g);
    for (n, &i) in offers.iter().enumerate() {
        let offer = &mut g.world.firms.offers[i];
        offer.per_day = 10_000.0;
        offer.quality = if n == 0 { 30.0 } else { 52.0 };
        if n == 0 {
            offer.price.now *= 0.1;
        }
    }
    set(&mut g, Limit::Quality, 50.0);
    hire(&mut g, Role::Buyer);
    let poor = vec![Source::Firm(firm)];
    assert_ne!(g.company().unit(at).unwrap().sources, poor);
    only(&mut g, at, Source::Firm(firm));
    let cash = g.company().cash;
    set(&mut g, Limit::Reserve, cash);
    g.review(&MAP, PLAYER, Role::Buyer);
    assert_eq!(g.company().unit(at).unwrap().sources, poor);
}

/// Товар, перекупленный у своего же склада, стоит столько, сколько за него отдали чужому продавцу.
#[test]
fn cost_follows_own_departments_to_the_real_seller() {
    let mut g = game(&["grocery", "grocery"], 0);
    let hall = units(&g, UnitKind::Retail).remove(0).1;
    let purchases = units(&g, UnitKind::Purchase);
    let (first, unit) = purchases[0].clone();
    let product = unit.product.unwrap();
    let same =
        |(at, u): &&(UnitRef, Unit)| at.building != first.building && u.product == unit.product;
    let second = purchases.iter().find(same).unwrap().0;
    only(&mut g, first, Source::Unit(second));
    only(&mut g, second, Source::Port);
    let fleets = g.world.open_fleets(&MAP);
    let home = city(first, &g);
    let day = g.world.cities.day;
    let port = port_price(&MAP, g.company(), product, day, city(second, &g));
    let cost = office(&g).cost(&hall, product, 1.0, home, &fleets);
    assert!(cost >= port * 0.999, "{cost} {port}");
    // кольцо из своих отделов обход не вешает
    only(&mut g, second, Source::Unit(first));
    assert!(office(&g).cost(&hall, product, 1.0, home, &fleets) > 0.0);
}

/// В зале без людей никто не покупает не из-за цены.
#[test]
fn an_unstaffed_hall_keeps_its_prices() {
    let mut g = game(&["grocery"], 5);
    let (at, _) = units(&g, UnitKind::Retail).remove(0);
    let hall = g.world.companies[0].unit_mut(at).unwrap();
    assert!(!hall.report.sales.is_empty());
    hall.staff = 0.0;
    hall.report.sales.iter_mut().for_each(|s| s.sold = 0.0);
    let prices = hall.prices.clone();
    hire(&mut g, Role::Prices);
    assert!(g.company().unit(at).unwrap().prices == prices);
}

/// Самая низкая разрешённая зарплата людей не разгоняет.
#[test]
fn the_lowest_salary_keeps_the_staff() {
    let mut g = game(&["grocery"], 20);
    set(&mut g, Limit::SalaryFrom, Limit::SalaryFrom.def().min);
    hire(&mut g, Role::Staff);
    for _ in 0..10 {
        g.review(&MAP, PLAYER, Role::Staff);
    }
    for (at, unit) in g.company().buildings.iter().flat_map(|b| b.units()) {
        let wage = g.world.cities.get(city(at, &g)).wage;
        assert!(unit.salary.unwrap_or(wage) / wage > 0.61);
    }
}

/// Машины автопарка общие: логист не обещает их отделам дважды.
#[test]
fn one_fleet_is_not_promised_twice() {
    let mut g = game(&["grocery", "grocery"], 5);
    let shop = units(&g, UnitKind::Purchase).remove(0).0;
    let home = city(shop, &g);
    let mut plots = (0..MAP.plot_count()).map(PlotId);
    let built = plots.any(|plot| {
        let (kind, style) = (crate::Building::Logistics, 0);
        MAP.city_of(plot) == Some(home) && act(&mut g, Command::Build { plot, kind, style }).is_ok()
    });
    assert!(built);
    let building = g.company().buildings.last().unwrap().id;
    let fleet = UnitRef { building, slot: 0 };
    act(&mut g, Command::SetUnit(fleet, UnitKind::Fleet)).unwrap();
    act(
        &mut g,
        Command::Unit(fleet, UnitAction::Product(Product::Van)),
    )
    .unwrap();
    let loads = |g: &Game| -> Vec<(UnitRef, f64, bool)> {
        let office = office(g);
        let all = office.units().filter(|(_, c, ..)| *c == home);
        let all = all.map(|(_, c, at, u)| {
            let load = office.routes(at, u, c).iter().fold(0.0, |sum, r| sum + r.3);
            (at, load, u.carrier == Some(HaulierId::Own(fleet)))
        });
        all.filter(|(_, load, _)| *load > 0.0).collect()
    };
    let all = loads(&g);
    let most = all.iter().fold(0.0, |max: f64, l| max.max(l.1));
    let total: f64 = all.iter().map(|l| l.1).sum();
    let cap = own_hauliers(&MAP, g.company(), home)
        .next()
        .unwrap()
        .kind
        .def()
        .cap;
    let cars = (most / cap).ceil();
    assert!(all.len() > 1 && total > cars * cap, "{all:?}");
    let stock = &mut g.world.companies[0].unit_mut(fleet).unwrap().stock;
    let lot = |amount| crate::company::Lot {
        amount,
        ..Default::default()
    };
    stock.add(Product::Van, lot(cars));
    stock.add(Product::Fuel, lot(1000.0));
    let promised = |g: &Game| {
        let own = loads(g).into_iter().filter(|l| l.2);
        own.fold(0.0, |sum, l| sum + l.1)
    };
    hire(&mut g, Role::Logistics);
    assert!(promised(&g) > 0.0 && promised(&g) <= cars * cap);
    // игрок посадил на автопарк всех: лишних логист уводит
    for (at, ..) in &all {
        let unit = g.world.companies[0].unit_mut(*at).unwrap();
        unit.carrier = Some(HaulierId::Own(fleet));
    }
    g.review(&MAP, PLAYER, Role::Logistics);
    assert!(promised(&g) > 0.0 && promised(&g) <= cars * cap);
}

/// Груз сбыта без своего перевозчика везёт перевозчик покупателя: логист сбыт не трогает.
#[test]
fn sales_without_a_carrier_are_left_to_the_buyer() {
    let mut g = game(&["bakery"], 0);
    let away = CityId(3);
    let mut plots = (0..MAP.plot_count()).map(PlotId);
    let built = plots.any(|plot| {
        let (key, style) = ("grocery".into(), 0);
        MAP.city_of(plot) == Some(away)
            && act(&mut g, Command::BuildTemplate { plot, key, style }).is_ok()
    });
    assert!(built);
    let (from, unit) = units(&g, UnitKind::Sales).remove(0);
    let to = units(&g, UnitKind::Purchase).last().unwrap().0;
    let buyer = g.world.companies[0].unit_mut(to).unwrap();
    buyer.product = unit.product;
    buyer.sources = vec![Source::Unit(from)];
    let routes = |g: &Game, at| {
        let unit = g.company().unit(at).unwrap();
        office(g).routes(at, unit, city(at, g)).len()
    };
    assert_eq!((routes(&g, from), routes(&g, to)), (0, 1));
    let number = 1;
    let carrier = HaulierId::City {
        city: city(from, &g),
        number,
    };
    g.world.companies[0].unit_mut(from).unwrap().carrier = Some(carrier);
    assert_eq!((routes(&g, from), routes(&g, to)), (1, 0));
}
