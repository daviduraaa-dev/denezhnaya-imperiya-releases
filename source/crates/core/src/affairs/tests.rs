use std::sync::LazyLock;
use std::time::Duration;

use bevy_tasks::TaskPoolBuilder;

use super::campaigns::{CITY_CHANCE, STATE_CHANCE};
use super::*;
use crate::save::{Slot, Store};
use crate::setup::{Events, Frequency, Setup};
use crate::{Command, Game, PlotId};

static MAP: LazyLock<Country> =
    LazyLock::new(|| Country::new(&TaskPoolBuilder::new().num_threads(4).build()));
const PLAYER: CompanyId = CompanyId(0);

/// Партия игрока с предприятиями по шаблонам.
fn game(templates: &[&str], stage: CompanyStage) -> Game {
    let mut game = Game::new(&MAP, 42);
    game.world.companies[0].cash = 50_000_000.0;
    game.world.companies[0].stage = CompanyStage::Limited;
    let mut plots = (0..MAP.plot_count()).map(PlotId);
    for key in templates {
        let built = plots.any(|plot| {
            let command = Command::BuildTemplate {
                plot,
                key: (*key).into(),
                style: 0,
            };
            game.apply(&MAP, command, Duration::ZERO).is_ok()
        });
        assert!(built, "{key}");
    }
    game.world.companies[0].stage = stage;
    game
}

/// Доля дней с ивентом. Открытые сразу убираем, чтобы каталог не кончался.
fn share_of_days(game: &mut Game, days: u32) -> f64 {
    let mut count = 0;
    for day in 0..days {
        let mut random = Purpose::Affairs.random(7, day, 0);
        count += u32::from(game.world.happen(&MAP, PLAYER, &mut random).is_some());
        game.world.companies[0].affairs = Affairs::default();
    }
    f64::from(count) / f64::from(days)
}

#[test]
fn every_sector_has_six_events_with_real_choices() {
    for &sector in Sector::ALL {
        let events = sector.events();
        assert!(events.len() >= 6, "{sector:?}");
        for good in [true, false] {
            assert!(events.iter().filter(|e| e.good == good).count() >= 2);
        }
        for event in events {
            let name = event.name;
            assert!((2..=4).contains(&event.choices.len()), "{name}");
            assert!(!event.story.ru().is_empty());
            assert!(event.choices.iter().any(|c| c.cost == 0.0), "{name}");
            for c in event.choices {
                assert!(!c.label.ru().is_empty() && c.cost >= 0.0, "{name}");
                assert!((1..=100).contains(&c.chance), "{name}");
                for o in [c.outcome(true), c.outcome(false)] {
                    assert!(
                        !o.text.ru().is_empty() && o.reputation.abs() <= 25.0,
                        "{name}"
                    );
                }
                // при удаче не хуже, чем при неудаче
                let value = |o: &Outcome| o.reputation + o.money;
                assert!(
                    value(c.outcome(true)) >= value(c.outcome(false)),
                    "{name}: {}",
                    c.label
                );
            }
        }
    }
    let total: usize = Sector::ALL.iter().map(|s| s.events().len()).sum();
    assert!(total >= 90);
    for (i, industry) in crate::Industry::ALL.iter().enumerate() {
        assert_eq!(Sector::of(*industry).key(), industry.key());
        assert_eq!(Sector::ALL[i].industry(), Some(*industry));
        assert_eq!(Sector::ALL[i].def().name, industry.def().name);
    }
    assert!(Sector::ALL[10..].iter().all(|s| s.industry().is_none()));
}

#[test]
fn chances_follow_the_stage_and_the_industry() {
    let chance = |g: &Game| g.world.event_chance(&MAP, PLAYER);
    let close = |a: f64, b: f64| (a - b).abs() < 1e-12;
    // без предприятий ивентов нет
    assert_eq!(chance(&game(&[], CompanyStage::Public)), 0.0);
    for stage in [CompanyStage::Sole, CompanyStage::Limited] {
        assert!(close(chance(&game(&["bakery", "deli"], stage)), 0.001));
    }
    for (key, percent) in [("grocery", 0.05), ("farm_wheat", 0.06), ("bakery", 0.08)] {
        assert!(close(chance(&game(&[key], CompanyStage::Public)), percent));
    }
    // берётся наибольший шанс, а не сумма
    let mut both = game(&["grocery", "bakery"], CompanyStage::Public);
    assert!(close(chance(&both), 0.08));
    // настройки партии
    let mut events = Events {
        bad: Frequency::Never,
        ..Events::default()
    };
    both.world.setup.events = events;
    assert!(close(chance(&both), 0.08 / 3.0));
    events.good = Frequency::Never;
    both.world.setup.events = events;
    assert_eq!(chance(&both), 0.0);
}

#[test]
fn the_daily_roll_matches_the_chance_and_does_not_accumulate() {
    let mut big = game(&["grocery"], CompanyStage::Public);
    let days = 40_000;
    let share = share_of_days(&mut big, days);
    assert!((0.045..0.055).contains(&share), "{share}");
    let mut small = game(&["grocery"], CompanyStage::Sole);
    let share = share_of_days(&mut small, days);
    assert!((0.0004..0.0016).contains(&share), "{share}");
    // прошедшие без ивента дни ничего не меняют: после паузы доля та же
    let mut after = 0;
    let mut quiet = 0;
    let (mut hits, mut tries) = (0, 0);
    for day in 0..days {
        let mut random = Purpose::Affairs.random(11, day, 0);
        let hit = big.world.happen(&MAP, PLAYER, &mut random).is_some();
        big.world.companies[0].affairs = Affairs::default();
        if quiet >= 30 {
            tries += 1;
            hits += u32::from(hit);
        }
        quiet = if hit { 0 } else { quiet + 1 };
        after += u32::from(hit);
    }
    let late = f64::from(hits) / f64::from(tries);
    assert!(after > 0 && (0.04..0.06).contains(&late), "{late}");
}

#[test]
fn events_belong_to_the_owned_industries() {
    for (key, sector) in [
        ("farm_wheat", Sector::Agro),
        ("bakery", Sector::Food),
        ("textile", Sector::Textile),
        ("furniture", Sector::Wood),
        ("steelworks", Sector::Metal),
        ("brickworks", Sector::Materials),
        ("chips", Sector::Electronics),
        ("plastic_plant", Sector::Petro),
        ("pharma_plant", Sector::Pharma),
        ("car_plant", Sector::Auto),
        ("grocery", Sector::Trade),
        ("logistics_co", Sector::Transport),
    ] {
        let mut g = game(&[key], CompanyStage::Public);
        let mut general = 0;
        for day in 0..4000 {
            let mut random = Purpose::Affairs.random(3, day, 0);
            if g.world.happen(&MAP, PLAYER, &mut random).is_some() {
                let affairs = std::mem::take(&mut g.world.companies[0].affairs);
                let found = affairs.open[0].event.sector;
                assert!(
                    found == sector || found == Sector::General,
                    "{key}: {found:?}"
                );
                general += u32::from(found == Sector::General);
            }
        }
        assert!(general > 0, "{key}");
    }
    // общие ивенты — только у крупной компании
    let mut small = game(&["bakery"], CompanyStage::Limited);
    small.world.setup.events.bad = Frequency::Often;
    for day in 0..20_000 {
        let mut random = Purpose::Affairs.random(3, day, 0);
        if small.world.happen(&MAP, PLAYER, &mut random).is_some() {
            let affairs = std::mem::take(&mut small.world.companies[0].affairs);
            assert_eq!(affairs.open[0].event.sector, Sector::Food);
        }
    }
    let at = |kind| OwnedBuilding::new(crate::BuildingId(1), kind, PlotId(0));
    assert_eq!(sectors(&at(Building::Bank)), [Sector::Banks]);
    assert_eq!(sectors(&at(Building::Clinic)), [Sector::Property]);
    assert!(sectors(&at(Building::Academy)).is_empty());
}

fn open(game: &mut Game, event: EventId) -> u32 {
    let affairs = &mut game.world.companies[0].affairs;
    affairs.next += 1;
    let id = affairs.next - 1;
    affairs.open.push(Open {
        id,
        event,
        scene: Scene {
            kind: Building::Store,
            city: CityId(0),
        },
        day: game.world.cities.day,
        turnover: 1_000_000.0,
    });
    if event.sector == Sector::Staff {
        game.world.companies[0].buildings[0].spirit.event = Some(id);
    }
    id
}

#[test]
fn every_choice_applies_and_both_outcomes_happen() {
    let mut g = game(&["deli"], CompanyStage::Public);
    let choices = Sector::ALL.iter().flat_map(|&sector| {
        (0..sector.events().len() as u8).map(move |number| EventId { sector, number })
    });
    for event in choices.collect::<Vec<_>>() {
        for (i, choice) in event.def().choices.iter().enumerate() {
            let mut seen = [false; 2];
            for _ in 0..200 {
                // после отказа открылась забастовка
                g.world.companies[0].affairs.open.clear();
                g.world.companies[0].affairs.reputation = 60.0;
                g.world.companies[0].brand = [0.0; crate::Product::COUNT];
                let id = open(&mut g, event);
                let before = g.company().cash;
                let reply = g.apply(&MAP, Command::Decide(id, i as u8), Duration::ZERO);
                let c = g.company();
                let last = *c.affairs.log.last().unwrap();
                let outcome = choice.outcome(last.lucky);
                assert_eq!(reply.unwrap(), outcome.text.ru());
                assert!(c.affairs.open.iter().all(|o| o.id != id));
                assert!(last.by == By::Player && last.id == id);
                assert_eq!(c.affairs.reputation, 60.0 + outcome.reputation);
                let money = (outcome.money - choice.cost) * 10_000.0;
                assert!((c.cash - before - money).abs() < 0.01);
                assert!((last.money - money).abs() < 0.01);
                assert_eq!(c.brand.iter().any(|b| *b > 0.0), outcome.brand > 0.0);
                seen[usize::from(last.lucky)] = true;
                if seen[1] && (choice.sure() || seen[0]) {
                    break;
                }
            }
            assert!(seen[1] && (choice.sure() || seen[0]), "{}", choice.label);
        }
    }
}

#[test]
fn wrong_answers_are_refused_and_change_nothing() {
    let mut g = game(&["bakery"], CompanyStage::Public);
    let event = EventId {
        sector: Sector::Food,
        number: 0,
    };
    let id = open(&mut g, event);
    g.world.companies[0].cash = 10.0;
    let before = g.clone();
    for (event, choice) in [(id + 1, 0), (id, 9), (id, 0), (id, 2)] {
        assert!(
            g.apply(&MAP, Command::Decide(event, choice), Duration::ZERO)
                .is_err()
        );
        assert!(g == before);
    }
    // бесплатный ответ доступен и без денег, второй раз ответить нельзя
    assert!(
        g.apply(&MAP, Command::Decide(id, 1), Duration::ZERO)
            .is_ok()
    );
    assert!(
        g.apply(&MAP, Command::Decide(id, 1), Duration::ZERO)
            .is_err()
    );
}

#[test]
fn an_ignored_event_is_decided_after_fourteen_days() {
    let mut g = game(&["bakery"], CompanyStage::Sole);
    g.world.setup.events = Events {
        good: Frequency::Never,
        bad: Frequency::Never,
    };
    let mut chosen = [0; 3];
    for number in 0..40 {
        let event = EventId {
            sector: Sector::Food,
            number: number % 4,
        };
        open(&mut g, event);
        for _ in 0..DEADLINE - 1 {
            g.world.cities.day += 1;
            g.world.affairs_day(&MAP, PLAYER);
            assert_eq!(g.company().affairs.open.len(), 1);
        }
        g.world.cities.day += 1;
        g.world.affairs_day(&MAP, PLAYER);
        assert!(g.company().affairs.open.is_empty());
        let last = g.company().affairs.log.last().unwrap();
        assert_eq!(last.by, By::Chance);
        chosen[usize::from(last.choice)] += 1;
    }
    assert!(chosen.iter().all(|n| *n > 3), "{chosen:?}");
    assert!(g.company().affairs.log.len() <= MAX_LOG);
}

#[test]
fn reputation_recovers_and_changes_sales_prices_and_loans() {
    let mut a = Affairs::default();
    assert_eq!((a.demand(), a.wholesale(), a.loan()), (1.0, 1.0, 0.0));
    a.reputation = 49.0;
    assert!(a.demand() < 0.8 && a.wholesale() < 0.95 && a.loan() == 0.01);
    a.reputation = 0.0;
    assert_eq!((a.demand(), a.wholesale()), (0.6, 0.9));

    let mut g = game(&["bakery"], CompanyStage::Sole);
    g.world.companies[0].affairs.reputation = 40.0;
    for _ in 0..30 {
        g.world.affairs_day(&MAP, PLAYER);
    }
    assert!((g.company().affairs.reputation - 46.0).abs() < 1e-9);

    // магазины с плохой репутацией продают меньше
    let pool = TaskPoolBuilder::new().num_threads(2).build();
    let sold = |reputation: f64| {
        let mut g = game(&["grocery"], CompanyStage::Sole);
        g.world.setup.events.bad = Frequency::Never;
        g.world.setup.events.good = Frequency::Never;
        // дорогой товар: зал не упирается в свою мощность, и видно, сколько людей пришло
        for unit in g.world.companies[0].buildings[0].units.iter_mut().flatten() {
            let products: Vec<_> = unit.products().collect();
            unit.prices = products
                .iter()
                .map(|p| (*p, p.def().base_price * 2.5))
                .collect();
        }
        for _ in 0..25 {
            g.world.companies[0].affairs.reputation = reputation;
            g.run_day(&MAP, &pool);
        }
        let days = &g.company().journal.days;
        days.iter()
            .flat_map(|d| &d.goods)
            .fold(0.0, |sum, g| sum + g.sold)
    };
    let (best, worst) = (sold(100.0), sold(0.0));
    assert!(best > 0.0 && worst < best * 0.95, "{worst} {best}");
}

#[test]
fn campaigns_come_at_the_stated_rate_and_change_the_economy() {
    let mut g = game(&["bakery"], CompanyStage::Public);
    let (city, days) = (CityId(0), 8000);
    let (mut cities, mut state) = (0, 0);
    let mut seen = std::collections::HashSet::new();
    for _ in 0..days {
        g.world.cities.day += 1;
        g.world.campaigns_day(&MAP, PLAYER);
        for c in std::mem::take(&mut g.world.cities.campaigns) {
            assert!(c.valid(&MAP));
            seen.insert(c.kind);
            if c.city.is_some() {
                cities += 1;
            } else {
                state += 1;
            }
        }
    }
    let rate = |n: i32| f64::from(n) / f64::from(days);
    assert!((rate(cities) - CITY_CHANCE).abs() < 0.01, "{cities}");
    assert!((rate(state) - STATE_CHANCE).abs() < 0.004, "{state}");
    assert_eq!(seen.len(), CampaignKind::COUNT);
    assert!(!g.world.news.region.is_empty() && !g.world.news.world.is_empty());

    let food = Sector::Food;
    let mut add = |kind, city, sector| {
        let until = g.world.cities.day + 5;
        g.world.cities.campaigns = vec![Campaign {
            kind,
            city,
            sector,
            until,
        }];
        g.world.cities.clone()
    };
    let bread = crate::Product::Bread;
    use CampaignKind::*;
    let day = add(CityDay, Some(city), None);
    assert_eq!(
        (day.mood(city, bread), day.mood(CityId(1), bread)),
        (1.2, 1.0)
    );
    let fair = add(Fair, Some(city), Some(Sector::Textile));
    assert_eq!(fair.mood(city, bread), 1.0);
    let order = add(StateOrder, None, Some(food));
    assert_eq!(order.orders(CityId(9), bread), 1.15);
    assert_eq!(add(Relief, Some(city), None).fees(city), 0.75);
    let colds = add(Colds, None, Some(Sector::Pharma));
    assert_eq!(colds.mood(city, crate::Product::Drugs), 1.5);
    assert_eq!(colds.mood(city, crate::Product::MedEquip), 1.0);
    let bakery = g.world.companies[0].buildings[0].plot;
    let home = MAP.city_of(bakery).unwrap();
    let mut chance = |kind, city, sector| {
        g.world.cities.campaigns = vec![Campaign {
            kind,
            city,
            sector,
            until: u32::MAX,
        }];
        (g.world.event_chance(&MAP, PLAYER) * 100.0).round()
    };
    assert_eq!(chance(CityChecks, Some(home), None), 13.0);
    assert_eq!(chance(CityChecks, Some(CityId(home.0 + 1)), None), 8.0);
    assert_eq!(chance(CityIndustry, Some(home), Some(food)), 16.0);
    assert_eq!(chance(StateChecks, None, Some(Sector::Auto)), 8.0);
    assert_eq!(chance(Moratorium, None, None), 5.0);
    // меры кончаются в срок
    let c = &mut g.world.cities;
    c.campaigns[0].until = c.day + 1;
    c.day += 1;
    g.world.campaigns_day(&MAP, PLAYER);
    let old = |c: &Campaign| c.kind == Moratorium && c.until <= g.world.cities.day;
    assert!(!g.world.cities.campaigns.iter().any(old));
}

/// Все мелкие ивенты менеджеры решают в тот же день и без потерь, крупные ждут игрока.
#[test]
fn managers_solve_small_events_well_and_leave_the_big_ones() {
    let mut g = game(&["bakery"], CompanyStage::Public);
    g.world.setup.events = Events {
        good: Frequency::Never,
        bad: Frequency::Never,
    };
    let all: Vec<_> = Sector::ALL
        .iter()
        .flat_map(|&sector| {
            (0..sector.events().len() as u8).map(move |number| EventId { sector, number })
        })
        .collect();
    let major = all.iter().filter(|e| e.def().major()).count();
    assert!((10..30).contains(&major), "{major} из {}", all.len());
    let hire =
        |g: &mut Game, on| g.apply(&MAP, Command::Manager(Role::Affairs, on), Duration::ZERO);
    assert!(hire(&mut g, false).is_err());
    // пока менеджеров нет, ждут все ивенты; после найма мелкий решается сразу
    let small = *all.iter().find(|e| !e.def().major()).unwrap();
    open(&mut g, small);
    g.world.affairs_day(&MAP, PLAYER);
    assert_eq!(g.company().affairs.open.len(), 1);
    // наём стоит месячной зарплаты: нанять даром на минуту нельзя
    let fee = g.company().manager_pay(Role::Affairs);
    g.world.companies[0].cash = fee - 1.0;
    assert!(hire(&mut g, true).is_err() && !g.company().managers.any());
    g.world.companies[0].cash = fee * 1000.0;
    hire(&mut g, true).unwrap();
    assert!(g.company().affairs.open.is_empty());
    let solved = g.company().affairs.log.last().unwrap().money;
    assert!((g.company().cash - (fee * 999.0 + solved)).abs() < 1e-6);
    assert!(hire(&mut g, true).is_err());
    // второй раз денег хватает только на зарплату
    for cash in [50_000_000.0, 0.0] {
        for &event in &all {
            g.world.companies[0].affairs.reputation = 60.0;
            let id = open(&mut g, event);
            let pay = g.company().manager_pay(Role::Affairs) / 30.0;
            let cash = cash + pay;
            g.world.companies[0].cash = cash;
            g.world.affairs_day(&MAP, PLAYER);
            let c = &mut g.world.companies[0];
            let name = event.def().name;
            if event.def().major() {
                assert_eq!(c.affairs.open.pop().unwrap().id, id, "{name}");
                assert!((c.cash - (cash - pay)).abs() < 1e-6);
                continue;
            }
            assert!(c.affairs.open.is_empty(), "{name}");
            let last = c.affairs.log.last().unwrap();
            assert_eq!((last.id, last.by, last.lucky), (id, By::Managers, true));
            assert!((c.cash - (cash - pay + last.money)).abs() < 1e-6);
            assert!(c.notices.last().unwrap().ru().contains(name.ru()));
            if cash > pay {
                let o = last.outcome();
                assert!(
                    o.reputation + o.money + o.brand >= 0.0,
                    "{name}: {}",
                    o.text
                );
            }
        }
    }
    // при полной репутации за лишние очки не платят
    g.world.companies[0].cash = 50_000_000.0;
    let mut fair = false;
    for &event in all.iter().filter(|e| e.def().good && !e.def().major()) {
        g.world.companies[0].affairs.reputation = MAX_REPUTATION;
        open(&mut g, event);
        g.world.affairs_day(&MAP, PLAYER);
        if event.def().name == "Благотворительная ярмарка" {
            assert!(g.company().affairs.log.last().unwrap().money > 0.0);
            fair = true;
        }
    }
    assert!(fair);
    hire(&mut g, false).unwrap();
    open(&mut g, small);
    g.world.affairs_day(&MAP, PLAYER);
    assert_eq!(g.company().affairs.open.len(), 1);
}

/// Менеджеры сохраняются. Версия 6, где они решали только мелкие ивенты, открывается и остаётся рядом.
#[test]
fn managers_are_saved_and_old_saves_stay_readable() {
    let dir = std::env::temp_dir().join(format!("di-managers-{}", std::process::id()));
    let store = Store::new(&dir);
    let mut g = game(&["bakery"], CompanyStage::Public);
    let event = EventId {
        sector: Sector::Food,
        number: 0,
    };
    for by in [By::Player, By::Chance] {
        let id = open(&mut g, event);
        g.world.resolve(PLAYER, id, 1, by).unwrap();
    }
    let check = |g: &Game| {
        store.save(Slot::FIRST, g, &MAP).unwrap();
        assert!(store.load(Slot::FIRST, &MAP).unwrap().unwrap().game == *g);
    };
    check(&g);
    // так же записывались прежние «сам» и «срок вышел»
    let old = postcard::to_allocvec(&(false, true)).unwrap();
    assert_eq!(
        postcard::to_allocvec(&(By::Player, By::Chance)).unwrap(),
        old
    );
    // так писала версия 6: в конце — список «наняты ли», соперничества нет
    let path = store.path(Slot::FIRST);
    let mut data = std::fs::read(&path).unwrap().split_off(12);
    let company = g.company();
    let now = (
        vec![&company.managers],
        &g.world.rivalry,
        vec![company.spirits()],
    );
    let now = postcard::to_allocvec(&now).unwrap();
    data.truncate(data.len() - now.len());
    data.extend(postcard::to_allocvec(&vec![true]).unwrap());
    let mut old = b"DIWS".to_vec();
    old.extend(6u32.to_le_bytes());
    old.extend(crc32fast::hash(&data).to_le_bytes());
    old.extend(data);
    std::fs::write(&path, old).unwrap();
    let six = store.load(Slot::FIRST, &MAP).unwrap().unwrap().game;
    let managers = &six.company().managers;
    assert!(managers.get(Role::Affairs).unwrap().working && managers.get(Role::Buyer).is_none());
    assert!(six.company().affairs == g.company().affairs);
    g.apply(&MAP, Command::Manager(Role::Affairs, true), Duration::ZERO)
        .unwrap();
    check(&g);
    assert!(path.with_added_extension("v6").exists());
    std::fs::remove_dir_all(dir).unwrap();
}

/// Живая партия с ботами: одинакова на любом числе потоков и продолжается после загрузки.
#[test]
fn threads_and_saves_do_not_change_events() {
    let start = {
        let mut g = Game::with_setup(&MAP, 9, &Setup::default());
        g.world.setup.events = Events {
            good: Frequency::Often,
            bad: Frequency::Often,
        };
        let own = game(&["bakery", "grocery"], CompanyStage::Public);
        g.world.companies[0] = own.world.companies[0].clone();
        g
    };
    let run = |threads: usize| {
        let pool = TaskPoolBuilder::new().num_threads(threads).build();
        let mut g = start.clone();
        for _ in 0..60 {
            g.run_day(&MAP, &pool);
        }
        g
    };
    let (mut one, many) = (run(1), run(16));
    assert!(one == many);
    let affairs = &one.company().affairs;
    assert!(!affairs.log.is_empty(), "за 60 дней ни одного решения");
    if affairs.open.is_empty() {
        let event = EventId {
            sector: Sector::Food,
            number: 2,
        };
        open(&mut one, event);
    }
    one.world.companies[0].affairs.reputation = 33.5;
    let dir = std::env::temp_dir().join(format!("di-affairs-{}", std::process::id()));
    let store = Store::new(&dir);
    store.save(Slot::FIRST, &one, &MAP).unwrap();
    let mut loaded = store.load(Slot::FIRST, &MAP).unwrap().unwrap().game;
    std::fs::remove_dir_all(dir).unwrap();
    assert!(loaded == one);
    let pool = TaskPoolBuilder::new().num_threads(4).build();
    for _ in 0..20 {
        one.run_day(&MAP, &pool);
        loaded.run_day(&MAP, &pool);
    }
    assert!(loaded == one);
}

/// Боты решают сразу и хотя бы изредка попадают в ивенты.
#[test]
fn bots_answer_at_once() {
    let pool = TaskPoolBuilder::new().num_threads(8).build();
    let mut g = Game::with_setup(&MAP, 7, &Setup::default());
    for company in &mut g.world.companies[1..] {
        company.cash = 20_000_000.0;
    }
    for _ in 0..60 {
        g.run_day(&MAP, &pool);
        assert!(
            g.world.companies[1..]
                .iter()
                .all(|c| c.affairs.open.is_empty())
        );
    }
    let solved = g.world.companies[1..].iter().map(|c| c.affairs.log.len());
    assert!(solved.sum::<usize>() > 5);
}
