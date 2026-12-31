use std::sync::LazyLock;
use std::time::Duration;

use bevy_tasks::TaskPoolBuilder;

use super::*;
use crate::affairs::{Sector, requests};
use crate::command::UnitAction;
use crate::managers::{Limit, Role, What};
use crate::save::{Slot, Store};
use crate::setup::Setup;
use crate::{Command, PlotId, UnitRef};

static MAP: LazyLock<Country> =
    LazyLock::new(|| Country::new(&TaskPoolBuilder::new().num_threads(4).build()));
const PLAYER: CompanyId = CompanyId(0);

fn act(game: &mut Game, command: Command) -> Reply {
    game.apply(&MAP, command, Duration::ZERO)
}

fn run(game: &mut Game, days: u32, threads: usize) {
    let pool = TaskPoolBuilder::new().num_threads(threads).build();
    for _ in 0..days {
        game.run_day(&MAP, &pool);
    }
}

/// Партия с предприятиями и полным штатом. Денег хватает, случайных ивентов нет.
fn game(templates: &[&str]) -> Game {
    let mut game = Game::new(&MAP, 42);
    game.world.companies[0].cash = 50_000_000.0;
    let mut plots = (0..MAP.plot_count()).map(PlotId);
    for key in templates {
        let built = plots.any(|plot| {
            let key = (*key).into();
            act(
                &mut game,
                Command::BuildTemplate {
                    plot,
                    key,
                    style: 0,
                },
            )
            .is_ok()
        });
        assert!(built, "{key}");
    }
    let company = &mut game.world.companies[0];
    for unit in company
        .buildings
        .iter_mut()
        .flat_map(|b| b.units.iter_mut().flatten())
    {
        unit.staff = f64::from(unit.kind.workers(unit.level));
    }
    game
}

fn spirit(game: &mut Game) -> &mut Spirit {
    &mut game.world.companies[0].buildings[0].spirit
}

fn building(game: &Game) -> &OwnedBuilding {
    &game.company().buildings[0]
}

fn wage(game: &Game) -> f64 {
    game.wage(MAP.city_of(building(game).plot).unwrap())
}

fn points(game: &Game, reason: Reason) -> f64 {
    let all = game.company().spirit_reasons(building(game), wage(game));
    all.iter().find(|r| r.0 == reason).map_or(0.0, |r| r.1)
}

fn pay(game: &mut Game, share: f64) {
    let salary = Some((wage(game) * share).round());
    let units: Vec<UnitRef> = building(game).units().map(|(at, _)| at).collect();
    for at in units {
        let _ = act(game, Command::Unit(at, UnitAction::Salary(salary)));
    }
}

#[test]
fn an_ordinary_business_works_at_the_ordinary_pace() {
    let mut g = game(&["bakery"]);
    let target = g.company().spirit_target(building(&g), wage(&g));
    assert!((LOW..=HIGH).contains(&target), "{target}");
    run(&mut g, 200, 4);
    assert_eq!(pace(spirit(&mut g).value), 1.0);
    assert!((LOW..=HIGH).contains(&spirit(&mut g).value));
    // множитель непрерывен и знает меру
    assert_eq!((pace(LOW), pace(HIGH)), (1.0, 1.0));
    assert!((pace(100.0) - 1.08).abs() < 1e-9 && (pace(0.0) - 0.8).abs() < 1e-9);
}

#[test]
fn reasons_add_up_to_the_target() {
    let mut g = game(&["bakery"]);
    assert_eq!(points(&g, Reason::Pay), 0.0);
    pay(&mut g, 1.2);
    assert!((points(&g, Reason::Pay) - 8.0).abs() < 0.2);
    pay(&mut g, 0.8);
    assert!((points(&g, Reason::Pay) + 20.0).abs() < 0.2);
    for unit in g.world.companies[0].buildings[0].units.iter_mut().flatten() {
        unit.staff *= 0.5;
    }
    assert!((points(&g, Reason::Load) + 10.0).abs() < 1.0);
    g.world.companies[0].cash = -1.0;
    assert_eq!(points(&g, Reason::Debt), -10.0);
    let company = g.company();
    let all = company.spirit_reasons(building(&g), wage(&g));
    let sum: f64 = all.iter().map(|r| r.1).sum();
    let target = company.spirit_target(building(&g), wage(&g));
    assert!((BASE + sum - target).abs() < 1e-9);
    assert!(all.windows(2).all(|p| p[0].1.abs() >= p[1].1.abs()));
}

#[test]
fn deeds_cost_by_headcount_and_wear_off() {
    let mut g = game(&["bakery"]);
    let id = building(&g).id;
    let (cash, was) = (g.company().cash, spirit(&mut g).value);
    let price = deed_cost(building(&g), Deed::Bonus, wage(&g));
    assert!((price - 0.3 * wage(&g) * building(&g).need()).abs() <= 0.5);
    act(&mut g, Command::Encourage(id, Deed::Bonus)).unwrap();
    assert_eq!(g.company().cash, cash - price);
    assert_eq!(spirit(&mut g).value, was + 7.0);
    // пока действует — нельзя, потом слабее
    assert!(act(&mut g, Command::Encourage(id, Deed::Bonus)).is_err());
    assert_eq!(g.company().cash, cash - price);
    for _ in 0..Deed::Bonus.def().days {
        g.world.companies[0].live(&MAP, &g.world.cities, 0);
    }
    assert_eq!(points(&g, Reason::Deed(Deed::Bonus)), 0.0);
    let second = spirit(&mut g).gain(Deed::Bonus);
    assert!(second < 11.5 && second > 7.0, "{second}");
    // без денег и без людей нельзя
    g.world.companies[0].cash = 1.0;
    assert!(act(&mut g, Command::Encourage(id, Deed::Bonus)).is_err());
    g.world.companies[0].buildings[0].units = Default::default();
    assert!(act(&mut g, Command::Encourage(id, Deed::DayOff)).is_err());
    assert!(act(&mut g, Command::Encourage(BuildingId(99), Deed::DayOff)).is_err());
}

#[test]
fn a_day_off_stops_one_day_and_training_teaches() {
    let mut g = game(&["bakery"]);
    let id = building(&g).id;
    let skill = |g: &Game| {
        building(g)
            .units()
            .map(|(_, u)| u.qualification)
            .fold(0.0, f64::max)
    };
    let before = skill(&g);
    act(&mut g, Command::Encourage(id, Deed::Training)).unwrap();
    assert!((skill(&g) - before - LESSON).abs() < 1e-9);
    act(&mut g, Command::Encourage(id, Deed::DayOff)).unwrap();
    let unit = building(&g).units().next().unwrap().1.clone();
    assert_eq!(building(&g).effort(&unit), 0.0);
    run(&mut g, 1, 4);
    assert!(building(&g).effort(&unit) > 0.0);
}

/// Нищенский дух: угроза, отказ, забастовка без работы и зарплаты, выход.
#[test]
fn a_strike_is_announced_and_has_ways_out() {
    let answer = |g: &mut Game, choice: u8| {
        let open = g.company().affairs.open[0].id;
        act(g, Command::Decide(open, choice)).unwrap();
    };
    let angry = || {
        let mut g = game(&["bakery"]);
        for _ in 0..40 {
            spirit(&mut g).value = 5.0;
            run(&mut g, 1, 4);
            if !g.company().affairs.open.is_empty() {
                break;
            }
        }
        assert_eq!(g.company().affairs.open[0].event, THREAT);
        assert_eq!(spirit(&mut g).strike, 0, "сначала предупреждение");
        g
    };
    // надбавка снимает угрозу
    let mut g = angry();
    let cash = g.company().cash;
    answer(&mut g, 0);
    assert!(g.company().affairs.open.is_empty() && spirit(&mut g).strike == 0);
    assert!(g.company().cash < cash && spirit(&mut g).value > ANGRY);

    // отказ начинает забастовку, уступка кончает
    let mut g = angry();
    answer(&mut g, 2);
    assert_eq!(g.company().affairs.open[0].event, STRIKE);
    assert_eq!(spirit(&mut g).strike, STRIKE_DAYS);
    let cost = |g: &Game| {
        let months = g.company().months.iter().map(|m| m.turnover.cost);
        months.sum::<f64>() + g.company().turnover.cost
    };
    let (staff, id) = (building(&g).staff(), building(&g).id);
    assert!(act(&mut g, Command::Encourage(id, Deed::Bonus)).is_err());
    let mut usual = g.clone();
    spirit(&mut usual).strike = 0;
    let before = cost(&g);
    run(&mut g, 3, 4);
    run(&mut usual, 3, 4);
    let pay = building(&g).payroll(wage(&g)) / 10.0;
    assert!(cost(&g) - before < cost(&usual) - before - pay * 0.9);
    assert!(building(&g).staff() >= staff, "бастующие не увольняются");
    answer(&mut g, 0);
    assert!(spirit(&mut g).strike == 0 && !spirit(&mut g).idle());

    // без ответа кончается сама, и платить уже не за что
    let mut g = angry();
    answer(&mut g, 2);
    run(&mut g, STRIKE_DAYS - 1, 4);
    assert_eq!(spirit(&mut g).strike, 1);
    let log = g.company().affairs.log.len();
    let fame = g.company().affairs.reputation;
    run(&mut g, 1, 4);
    assert!(
        g.company().affairs.reputation < fame - 2.0,
        "молчание не лучше ожидания"
    );
    assert!(spirit(&mut g).strike == 0 && spirit(&mut g).value >= BACK);
    assert!(g.company().affairs.open.is_empty());
    assert_eq!(g.company().affairs.log.len(), log);
}

/// Комната для двоих не радует сотню, а ивент снесённого предприятия денег не просит.
#[test]
fn growth_and_demolition_leave_no_loopholes() {
    let mut g = game(&["bakery"]);
    let id = building(&g).id;
    act(&mut g, Command::Encourage(id, Deed::Room)).unwrap();
    let room = points(&g, Reason::Deed(Deed::Room));
    assert!(act(&mut g, Command::Encourage(id, Deed::Room)).is_err());
    for unit in g.world.companies[0].buildings[0].units.iter_mut().flatten() {
        unit.level = 4;
    }
    assert!((points(&g, Reason::Deed(Deed::Room)) - room / 4.0).abs() < 1e-9);
    act(&mut g, Command::Encourage(id, Deed::Room)).unwrap();
    // никого не наняли — радовать некого
    let mut empty = g.clone();
    for unit in empty.world.companies[0].buildings[0]
        .units
        .iter_mut()
        .flatten()
    {
        unit.staff = 0.0;
    }
    assert!(act(&mut empty, Command::Encourage(id, Deed::Bonus)).is_err());

    g.world.ask(&MAP, PLAYER, id, THREAT);
    let open = g.company().affairs.open[0].id;
    act(&mut g, Command::Decide(open, 2)).unwrap();
    let open = g.company().affairs.open[0].id;
    act(&mut g, Command::Demolish(id)).unwrap();
    let cash = g.company().cash;
    assert!(act(&mut g, Command::Decide(open, 0)).is_err());
    assert_eq!(g.company().cash, cash);
    run(&mut g, 1, 4);
    assert!(g.company().affairs.open.is_empty());
}

#[test]
fn people_leave_when_the_spirit_is_low() {
    let mut g = game(&["bakery"]);
    let staff = building(&g).staff();
    for _ in 0..20 {
        spirit(&mut g).value = 10.0;
        g.world.companies[0].live(&MAP, &g.world.cities, 0);
    }
    let left = building(&g).staff();
    assert!(left < staff && left > staff * 0.5, "{staff} → {left}");
}

/// Просьбы приходят не чаще раза в [`REQUEST_GAP`] дней и не повторяются подряд.
#[test]
fn requests_are_rare_and_different() {
    let mut g = game(&["bakery", "grocery", "clothes"]);
    let mut seen = Vec::new();
    for _ in 0..3600 {
        g.world.cities.day += 1;
        g.world.companies[0].cash = 1e8;
        g.world.spirit_day(&MAP);
        let company = &g.world.companies[0];
        if let Some(open) = company.affairs.open.first().copied() {
            assert!(requests().any(|e| e == open.event), "{:?}", open.event);
            seen.push((g.world.cities.day, open.event));
            g.world.decide(PLAYER, open.id, 0).unwrap();
        }
    }
    assert!((8..=40).contains(&seen.len()), "{}", seen.len());
    for pair in seen.windows(2) {
        assert!(pair[1].0 - pair[0].0 >= REQUEST_GAP && pair[0].1 != pair[1].1);
    }
}

#[test]
fn records_come_to_the_proud_only() {
    let mut g = game(&["bakery"]);
    let mut records = |value: f64| {
        let mut count = 0;
        for day in 0..720 {
            g.world.cities.day += 1;
            spirit(&mut g).value = value;
            spirit(&mut g).proud = spirit(&mut g).proud.saturating_sub(1);
            let mut random = Purpose::Spirit.random(3, day, 0);
            g.world.unrest(&MAP, PLAYER, 0, &mut random);
            g.world.companies[0].affairs = Default::default();
            if spirit(&mut g).mode == Mode::Record {
                assert!(spirit(&mut g).pace() > 1.2);
                count += 1;
            }
            spirit(&mut g).mode = Mode::Usual;
        }
        count
    };
    assert_eq!(records(60.0), 0);
    let count = records(85.0);
    assert!((3..=12).contains(&count), "{count}");
}

/// Кадровик держит дух, не выходя за месячный предел, и пишет причины.
#[test]
fn the_staff_manager_cheers_within_the_limit() {
    let mut g = game(&["bakery"]);
    act(&mut g, Command::Manager(Role::Staff, true)).unwrap();
    act(&mut g, Command::ManagerLimit(Limit::Spirit, 0.0)).unwrap();
    pay(&mut g, 1.0);
    let sad = |g: &mut Game| {
        spirit(g).value = 35.0;
        g.review(&MAP, PLAYER, Role::Staff);
    };
    sad(&mut g);
    assert_eq!(g.company().managers.spirit_spent(), 0.0);
    let limit = deed_cost(building(&g), Deed::Bonus, wage(&g)) * 1.2;
    act(&mut g, Command::ManagerLimit(Limit::Spirit, limit)).unwrap();
    for _ in 0..5 {
        sad(&mut g);
    }
    let spent = g.company().managers.spirit_spent();
    assert!(spent > 0.0 && spent <= limit, "{spent} из {limit}");
    let log = &g.company().managers.log;
    assert!(log.iter().any(|d| matches!(d.what, What::Spirit { .. })));
    // денег не осталось — дурной ответ за игрока кадровик не выбирает
    let id = building(&g).id;
    act(&mut g, Command::ManagerLimit(Limit::Spirit, 1.0)).unwrap();
    g.world.ask(&MAP, PLAYER, id, requests().next().unwrap());
    g.world.manage(PLAYER);
    assert_eq!(g.company().affairs.open.len(), 1);
    act(&mut g, Command::ManagerLimit(Limit::Spirit, 1e6)).unwrap();
    g.world.manage(PLAYER);
    assert!(g.company().affairs.open.is_empty() && spirit(&mut g).value > 35.0);
    act(&mut g, Command::ManagerLimit(Limit::Spirit, limit)).unwrap();
    // в новом месяце деньги снова есть
    run(&mut g, 31, 4);
    assert!(g.company().managers.spirit_spent() < limit);
}

#[test]
fn a_takeover_scares_people() {
    let mut s = Spirit {
        event: Some(3),
        ..Spirit::default()
    };
    s.taken_over();
    assert!(s.value < 45.0 && s.event.is_none() && s.valid());

    // само проходит за месяцы, а забота возвращает людей к обычной работе намного раньше
    let run = |deeds: &[Deed]| {
        let mut g = game(&["bakery"]);
        let id = building(&g).id;
        g.world.setup.events.bad = crate::setup::Frequency::Never;
        g.world.setup.events.good = crate::setup::Frequency::Never;
        spirit(&mut g).taken_over();
        for &deed in deeds {
            act(&mut g, Command::Encourage(id, deed)).unwrap();
        }
        let (mut low, mut lowest, mut strikes) = (0, 100.0f64, 0);
        for _ in 0..360 {
            run(&mut g, 1, 4);
            let s = spirit(&mut g);
            low += u32::from(s.value < LOW);
            lowest = lowest.min(s.value);
            strikes += s.strike;
        }
        println!("{deeds:?}: ниже {LOW} дней {low}, ниже всего {lowest:.0}, забастовка {strikes}");
        assert!(spirit(&mut g).value >= LOW);
        (low, lowest)
    };
    let alone = run(&[]);
    let cared = run(&[Deed::Bonus, Deed::Feast, Deed::Training]);
    assert!(alone.0 > cared.0 * 2 && alone.1 < cared.1);
}

/// Живая партия с ботами одинакова на 1 и 16 потоках и продолжается после загрузки.
#[test]
fn threads_and_saves_do_not_change_the_spirit() {
    let start = {
        let mut g = Game::with_setup(&MAP, 9, &Setup::default());
        g.world.companies[0] =
            game(&["farm_wheat", "bakery", "grocery"]).world.companies[0].clone();
        pay(&mut g, 0.65);
        act(&mut g, Command::Manager(Role::Staff, true)).unwrap();
        for company in &mut g.world.companies {
            for (i, b) in company.buildings.iter_mut().enumerate() {
                b.spirit.value = if i % 2 == 0 { 12.0 } else { 90.0 };
            }
        }
        g
    };
    let (mut one, mut many) = (start.clone(), start);
    run(&mut one, 60, 1);
    run(&mut many, 60, 16);
    assert!(one == many);
    let staff = |c: &Company| {
        c.affairs
            .log
            .iter()
            .any(|r| r.event.sector == Sector::Staff)
    };
    assert!(one.world.companies.iter().any(staff));
    let dir = std::env::temp_dir().join(format!("di-spirit-{}", std::process::id()));
    let store = Store::new(&dir);
    store.save(Slot::FIRST, &one, &MAP).unwrap();
    let mut loaded = store.load(Slot::FIRST, &MAP).unwrap().unwrap().game;
    assert!(loaded == one);
    run(&mut one, 20, 4);
    run(&mut loaded, 20, 4);
    assert!(loaded == one);
    // испорченный дух не принимается
    loaded.world.companies[0].buildings[0].spirit.value = f64::NAN;
    assert!(store.save(Slot::FIRST, &loaded, &MAP).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn bots_care_according_to_their_strength() {
    use crate::bots::{Bot, CITIES, Strength, Tactic, decide_all};
    let pool = TaskPoolBuilder::new().num_threads(2).build();
    let helps = |strength, value| {
        let mut g = game(&["bakery"]);
        spirit(&mut g).value = value;
        g.world.bots.push(Bot {
            company: PLAYER,
            strength,
            tactic: Tactic::Moderate,
            home: CITIES[0],
        });
        let plans = decide_all(&MAP, &g.world, &pool);
        assert_eq!(plans.len(), 1);
        let mut deeds = plans[0].1.iter();
        deeds.any(|c| matches!(c, Command::Encourage(..)))
    };
    // сильный не ждёт, пока люди начнут уходить, слабый не помогает вовсе
    let answers =
        |value| [Strength::Strong, Strength::Medium, Strength::Weak].map(|s| helps(s, value));
    assert_eq!(answers(60.0), [false, false, false]);
    assert_eq!(answers(35.0), [true, false, false]);
    assert_eq!(answers(20.0), [true, true, false]);
}
