//! Боты-конкуренты и настройки партии.
use bevy_tasks::TaskPoolBuilder;
use di_core::bots::{CITIES, MAX_BUILDINGS, Strength};
use di_core::economy::{Cities, News};
use di_core::random::Random;
use di_core::save::{Slot, Store};
use di_core::setup::{Events, Frequency, Lineup, Mode, Setup};
use di_core::*;
use std::sync::LazyLock;

static MAP: LazyLock<Country> = LazyLock::new(|| {
    let pool = TaskPoolBuilder::new().num_threads(4).build();
    let country = Country::new(&pool);
    country.prepare(&pool, &CITIES);
    country
});

fn live(setup: &Setup, days: u32, threads: usize) -> Game {
    let pool = TaskPoolBuilder::new().num_threads(threads).build();
    let mut game = Game::with_setup(&MAP, 7, setup);
    for _ in 0..days {
        game.run_day(&MAP, &pool);
    }
    game
}

#[test]
fn default_parties_have_the_requested_bots() {
    for (mode, want) in [(Mode::Single, (4, 6, 2)), (Mode::Network, (1, 4, 7))] {
        let game = Game::with_setup(&MAP, 7, &Setup::default_for(mode));
        let w = &game.world;
        assert_eq!(w.companies.len(), 13);
        assert_eq!(w.bots.len(), 12);
        let count = |s| w.bots.iter().filter(|b| b.strength == s).count();
        let got = (
            count(Strength::Strong),
            count(Strength::Medium),
            count(Strength::Weak),
        );
        assert_eq!(got, want);
        assert!(w.bots.iter().all(|b| b.company != game.player));
        assert!(
            w.bots
                .iter()
                .all(|b| w.companies[b.company.index()].cash == 500_000.0)
        );
    }
    let alone = Game::new(&MAP, 7);
    assert!(alone.world.bots.is_empty());
}

#[test]
fn custom_setup_sets_cash_and_lineup() {
    let setup = Setup {
        bots: Lineup::with_strong(Mode::Single, 12, 9),
        start_cash: 10_000_000.0,
        bot_cash: 100_000.0,
        ..Setup::default()
    }
    .checked()
    .unwrap();
    let game = Game::with_setup(&MAP, 7, &setup);
    assert_eq!(game.company().cash, 10_000_000.0);
    let w = &game.world;
    assert_eq!(
        w.bots
            .iter()
            .filter(|b| b.strength == Strength::Strong)
            .count(),
        9
    );
    assert!(
        w.bots
            .iter()
            .all(|b| w.companies[b.company.index()].cash == 100_000.0)
    );
}

/// Обязательный тест из CLAUDE.md, теперь с ботами: 1 поток и все потоки дают один мир.
#[test]
fn bots_give_the_same_world_on_any_number_of_threads() {
    let setup = Setup::default();
    let one = live(&setup, 40, 1);
    let all = std::thread::available_parallelism().map_or(4, |n| n.get());
    let many = live(&setup, 40, all);
    let bytes = |g| postcard::to_allocvec(g).unwrap();
    assert!(bytes(&one) == bytes(&many));
    // дневники сводок в партию не входят: сравниваются отдельно
    for (a, b) in one.world.companies.iter().zip(&many.world.companies) {
        assert!(a.journal == b.journal);
    }
    // боты действительно играют
    let built: usize = many
        .world
        .bots
        .iter()
        .map(|b| many.world.companies[b.company.index()].buildings.len())
        .sum();
    assert!(built >= 12, "построено {built}");
}

#[test]
fn bots_share_land_fairly_and_strong_ones_get_ahead() {
    let game = live(&Setup::default(), 120, 4);
    let w = &game.world;
    let mut plots: Vec<_> = w
        .companies
        .iter()
        .flat_map(|c| c.buildings.iter().filter(|b| !b.stored).map(|b| b.plot))
        .collect();
    let n = plots.len();
    plots.sort();
    plots.dedup();
    assert_eq!(plots.len(), n, "на одном участке две компании");
    let mean = |s| {
        let list: Vec<_> = w.bots.iter().filter(|b| b.strength == s).collect();
        list.iter().map(|b| w.net_worth(b.company)).sum::<f64>() / list.len() as f64
    };
    let (strong, medium, weak) = (
        mean(Strength::Strong),
        mean(Strength::Medium),
        mean(Strength::Weak),
    );
    assert!(strong > medium && medium > weak, "{strong} {medium} {weak}");
    assert!(strong > 2.0 * 500_000.0, "сильные не выросли: {strong}");
    for b in &w.bots {
        let c = &w.companies[b.company.index()];
        assert!(c.buildings.len() <= MAX_BUILDINGS);
        // боты строят только в своих городах
        assert!(
            c.buildings
                .iter()
                .all(|x| CITIES.contains(&MAP.city_of(x.plot).unwrap()))
        );
    }
}

#[test]
fn party_with_bots_saves_and_continues_exactly() {
    let pool = TaskPoolBuilder::new().num_threads(2).build();
    let mut game = live(&Setup::default(), 40, 2);
    let dir = std::env::temp_dir().join(format!("di-bots-{}", std::process::id()));
    let store = Store::new(&dir);
    store.save(Slot::FIRST, &game, &MAP).unwrap();
    let mut loaded = store.load(Slot::FIRST, &MAP).unwrap().unwrap().game;
    assert_eq!(loaded, game);
    for _ in 0..30 {
        game.run_day(&MAP, &pool);
        loaded.run_day(&MAP, &pool);
    }
    assert_eq!(loaded, game);
    let _ = std::fs::remove_dir_all(dir);
}

/// Мер правительства и коллапсов за `days` дней: (хорошие, плохие).
fn events(events: Events, days: u32) -> (u32, u32) {
    let (mut cities, mut news) = (Cities::new(&MAP), News::default());
    cities.events = events;
    let mut random = Random::new(3);
    let (mut good, mut bad) = (0, 0);
    for _ in 0..days {
        let before: Vec<_> = cities
            .list
            .iter()
            .map(|c| (c.bonus_days, c.collapsed))
            .collect();
        cities.begin_day(&MAP, &[]);
        cities.end_day(&MAP, &mut random, &mut news);
        for (c, (days, collapsed)) in cities.list.iter().zip(before) {
            if days <= 1 && c.bonus_days > 1 {
                if c.birth_bonus > 0.0 {
                    good += 1;
                } else {
                    bad += 1;
                }
            }
            bad += u32::from(c.collapsed && !collapsed);
        }
    }
    (good, bad)
}

#[test]
fn event_frequency_follows_the_setup() {
    use Frequency::*;
    let days = 720;
    let normal = events(Events::default(), days);
    // 200 городов, мера раз в 2 года, но не чаще, чем кончается прошлая: около 150 за 2 года
    assert!(
        (40..=120).contains(&normal.0) && (40..=120).contains(&normal.1),
        "{normal:?}"
    );
    let (good, bad) = events(
        Events {
            good: Often,
            bad: Never,
        },
        days,
    );
    assert_eq!(bad, 0);
    assert!(good > 2 * normal.0, "{good}");
    let (good, bad) = events(
        Events {
            good: Never,
            bad: Rare,
        },
        days,
    );
    assert_eq!(good, 0);
    assert!(bad > 0 && bad < normal.1, "{bad}");
    assert_eq!(
        events(
            Events {
                good: Never,
                bad: Never
            },
            days
        ),
        (0, 0)
    );
}
