//! Дневник для сводок: сходится с деньгами компании и переживает сохранение.
use std::{fs, sync::LazyLock, time::Duration};

use bevy_tasks::{TaskPool, TaskPoolBuilder};
use di_core::{
    company::Turnover,
    journal::DAYS,
    save::{Slot, Store},
    templates::Template,
    *,
};

fn pool() -> TaskPool {
    TaskPoolBuilder::new().num_threads(4).build()
}
static MAP: LazyLock<Country> = LazyLock::new(|| Country::new(&pool()));

/// Компания с фермой, хлебозаводом и магазином в первом городе; завод берёт сырьё у фермы.
fn game() -> Game {
    let mut g = Game::new(&MAP, 42);
    g.world.companies[0].cash = 20_000_000.0;
    for key in ["farm_wheat", "bakery", "grocery"] {
        let kind = Template::by_key(key).unwrap().building;
        let plot = MAP.city(CityId(0)).first_plot.0..;
        let plot = plot.map(PlotId).find(|&p| {
            MAP.site(p).is_some_and(|s| !s.plot.water)
                && rules::can_build(&MAP, g.company(), p, kind).is_ok()
        });
        let build = Command::BuildTemplate {
            plot: plot.unwrap(),
            key: key.into(),
            style: 0,
        };
        g.apply(&MAP, build, Duration::ZERO).unwrap();
    }
    let field = unit(&g, UnitKind::Sales, Product::Wheat);
    let mill = unit(&g, UnitKind::Purchase, Product::Wheat);
    // со склада фермы пшеница идёт заводу, а не городу
    g.world.companies[0].unit_mut(field).unwrap().export = false;
    g.world.companies[0].unit_mut(mill).unwrap().sources = vec![Source::Unit(field)];
    g
}

fn unit(g: &Game, kind: UnitKind, product: Product) -> UnitRef {
    let all = g.company().buildings.iter().flat_map(|b| b.units());
    let mut all = all.filter(|(_, u)| u.kind == kind && u.product == Some(product));
    all.next().unwrap().0
}

fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-3 * (1.0 + a.abs()), "{a} и {b}");
}

#[test]
fn days_add_up_to_the_company_money() {
    let (mut g, pool) = (game(), pool());
    let invested = 20_000_000.0 - g.company().cash;
    for _ in 0..30 {
        g.run_day(&MAP, &pool);
    }
    let c = g.company();
    let days = &c.journal.days;
    assert_eq!((days.len(), days[29].day), (30, 30));
    let total = days.iter().fold(Turnover::default(), |sum, d| Turnover {
        revenue: sum.revenue + d.turnover.revenue,
        cost: sum.cost + d.turnover.cost,
    });
    near(total.revenue, c.months[0].turnover.revenue);
    near(total.cost, c.months[0].turnover.cost);
    near(days[0].invested, invested);
    let places = || days.iter().flat_map(|d| &d.places);
    // у компании без долгов и акций все доходы — от предприятий
    near(places().map(|p| p.revenue).sum(), total.revenue);
    near(places().map(|p| p.cost).sum::<f64>() + invested, total.cost);
    let given: f64 = places().map(|p| p.given).sum();
    assert!(given > 0.0, "ферма снабжает завод");
    near(given, places().map(|p| p.taken).sum());
    assert!(places().all(|p| p.site.is_some()));

    let goods = |product| {
        days.iter()
            .flat_map(|d| &d.goods)
            .filter(move |g| g.product == product)
    };
    assert!(goods(Product::Wheat).map(|g| g.mined).sum::<f64>() > 0.0);
    assert!(goods(Product::Bread).map(|g| g.made).sum::<f64>() > 0.0);
    let all = || days.iter().flat_map(|d| &d.goods);
    near(all().map(|g| g.earned).sum(), total.revenue);
    assert!(all().map(|g| g.paid).sum::<f64>() < total.cost);
    let store = unit(&g, UnitKind::Retail, Product::Milk).building;
    let week = || {
        let days = days.iter().skip(23).flat_map(|d| &d.goods);
        days.filter(|g| (g.building, g.product) == (store, Product::Milk))
    };
    let bought: f64 = week().map(|g| g.bought).sum();
    let cost = c.journal.bought_price(store, Product::Milk).unwrap();
    near(cost * bought, week().map(|g| g.paid).sum());
    assert_eq!(c.journal.bought_price(store, Product::Wheat), None);

    // новый месяц начинается с нуля, старые дни вытесняются
    for _ in 30..DAYS + 5 {
        g.run_day(&MAP, &pool);
    }
    let c = g.company();
    assert_eq!((c.journal.days.len(), c.journal.days[0].day), (DAYS, 6));
    let second: f64 = c
        .journal
        .days
        .iter()
        .filter(|d| (31..=60).contains(&d.day))
        .map(|d| d.turnover.revenue)
        .sum();
    near(second, c.months[1].turnover.revenue);
}

#[test]
fn the_journal_lies_next_to_the_save() {
    let dir = std::env::temp_dir().join(format!("di-journal-{}", std::process::id()));
    let store = Store::new(&dir);
    let (mut g, pool) = (game(), pool());
    let days = |g: &Game| g.company().journal.days.len();
    let load = || store.load(Slot::FIRST, &MAP).unwrap().unwrap().game;
    let stats = dir.join("slot-1.stats");
    for _ in 0..3 {
        g.run_day(&MAP, &pool);
    }
    store.save(Slot::FIRST, &g, &MAP).unwrap();
    assert!(load() == g);
    let foreign = fs::read(&stats).unwrap();
    g.run_day(&MAP, &pool);
    store.save(Slot::FIRST, &g, &MAP).unwrap();
    assert!(load() == g && days(&g) == 4);
    // прошлая копия партии: лишний день дневника отброшен
    let path = store.path(Slot::FIRST);
    let good = fs::read(&path).unwrap();
    fs::write(&path, b"DIWS").unwrap();
    assert_eq!(days(&load()), 3);
    fs::write(&path, good).unwrap();
    // без дневника, с чужим и с испорченным партия открывается, а сводки начинаются заново
    let mut broken = fs::read(&stats).unwrap();
    *broken.last_mut().unwrap() ^= 1;
    for bytes in [&b""[..], &foreign, &broken] {
        fs::write(&stats, bytes).unwrap();
        let mut old = load();
        assert_eq!((days(&old), old.company().cash), (0, g.company().cash));
        let before = old.company().turnover;
        old.run_day(&MAP, &pool);
        let day = old.company().journal.days[0].turnover;
        near(day.revenue, old.company().turnover.revenue - before.revenue);
    }
    fs::remove_file(&stats).unwrap();
    assert_eq!(days(&load()), 0);
    fs::remove_dir_all(dir).unwrap();
}
