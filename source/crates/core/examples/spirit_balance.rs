//! Баланс рабочего духа: одна и та же компания живёт три года с разными зарплатами и поступками.
//! «Без духа» — дух каждый день возвращается к начальному, где он ни на что не влияет.
//! `cargo run --release -p di_core --example spirit_balance`; с `-- папка` — два года каждой
//! партии из папки (только копии!), в которую никто не играет.

use std::time::Duration;

use bevy_tasks::{TaskPool, TaskPoolBuilder};
use di_core::affairs::{STRIKE, Sector, THREAT};
use di_core::managers::{Limit, Role};
use di_core::save::Store;
use di_core::setup::{Events, Frequency, Lineup, Setup};
use di_core::spirit::{Deed, Spirit};
use di_core::{BuildingId, CityId, Command, Country, Game, PlotId, UnitRef, command::UnitAction};

const DAYS: u32 = 1080;
const COMPANIES: [(&str, &[&str]); 3] = [
    ("магазины", &["grocery", "deli", "clothes"]),
    ("заводы", &["bakery", "furniture", "pharma_plant"]),
    (
        "смешанная",
        &["farm_wheat", "bakery", "grocery", "tech_store"],
    ),
];

fn game(country: &Country, templates: &[&str], city: CityId) -> Game {
    let setup = Setup {
        bots: Lineup {
            strong: 0,
            medium: 0,
            weak: 0,
        },
        ..Setup::default()
    };
    let mut game = Game::with_setup(country, 11, &setup);
    // только угрозы и забастовки: случайные ивенты не мешают сравнению
    let never = Frequency::Never;
    game.world.setup.events = Events {
        good: never,
        bad: never,
    };
    game.world.companies[0].cash = 5_000_000.0;
    let first = country.city(city).first_plot.0;
    let mut plots = (first..first + country.city(city).plot_count()).map(PlotId);
    for key in templates {
        let built = plots.any(|plot| {
            let command = Command::BuildTemplate {
                plot,
                key: (*key).into(),
                style: 0,
            };
            game.apply(country, command, Duration::ZERO).is_ok()
        });
        assert!(built, "{key}");
    }
    game
}

/// Как компания обращается с людьми.
#[derive(Clone, Copy)]
struct Plan {
    /// Доля средней зарплаты города.
    pay: f64,
    /// Дух не действует.
    off: bool,
    /// Эти поступки повторяются, как только можно.
    deeds: &'static [Deed],
    /// Ответ на угрозу и на забастовку.
    answers: (u8, u8),
    manager: bool,
}

struct Total {
    profit: f64,
    revenue: f64,
    spirit: f64,
    staffing: f64,
    strikes: u32,
}

fn live(country: &Country, pool: &TaskPool, mut game: Game, plan: Plan) -> Total {
    let city = game.company().buildings[0].plot;
    let city = country.city_of(city).unwrap();
    if plan.manager {
        let hire = Command::Manager(Role::Staff, true);
        game.apply(country, hire, Duration::ZERO).unwrap();
        for limit in [Limit::SalaryFrom, Limit::SalaryTo] {
            let command = Command::ManagerLimit(limit, plan.pay * 100.0);
            let _ = game.apply(country, command, Duration::ZERO);
        }
    }
    let before = game.company().cash;
    let mut total = Total {
        profit: 0.0,
        revenue: 0.0,
        spirit: 0.0,
        staffing: 0.0,
        strikes: 0,
    };
    for day in 0..DAYS {
        if day % 30 == 0 && !plan.manager {
            let salary = game.world.cities.get(city).wage * plan.pay;
            let units = game.company().buildings.iter().flat_map(|b| b.units());
            let units: Vec<UnitRef> = units.map(|(at, _)| at).collect();
            for at in units {
                let change = UnitAction::Salary(Some(salary.round()));
                let _ = game.apply(country, Command::Unit(at, change), Duration::ZERO);
            }
        }
        let buildings: Vec<BuildingId> = game.company().buildings.iter().map(|b| b.id).collect();
        for &deed in plan.deeds {
            for &id in &buildings {
                let _ = game.apply(country, Command::Encourage(id, deed), Duration::ZERO);
            }
        }
        game.run_day(country, pool);
        for open in game.company().affairs.open.clone() {
            let choice = match open.event {
                THREAT => plan.answers.0,
                STRIKE => {
                    total.strikes += u32::from(open.day == game.world.cities.day);
                    plan.answers.1
                }
                _ => continue,
            };
            let _ = game.apply(country, Command::Decide(open.id, choice), Duration::ZERO);
        }
        let company = &mut game.world.companies[0];
        if plan.off {
            for b in &mut company.buildings {
                b.spirit = Spirit::default();
            }
        }
        let n = company.buildings.len() as f64;
        for b in &company.buildings {
            total.spirit += b.spirit.value / n / f64::from(DAYS);
            total.staffing += b.staff() / b.need() / n / f64::from(DAYS);
        }
    }
    let company = game.company();
    // деньги, лежащие в товаре, — тоже прибыль
    let units = company.buildings.iter().flat_map(|b| b.units());
    let lots = units.flat_map(|(_, u)| u.stock.lots());
    let stock = lots.fold(0.0, |sum, (p, lot)| sum + lot.amount * p.def().base_price);
    total.profit = company.cash + stock - before;
    let months = company.months.iter().map(|m| m.turnover.revenue);
    total.revenue = months.sum::<f64>() / company.months.len().max(1) as f64 * 36.0;
    total
}

/// Старые партии: что с ними будет, если игрок ни на что не отвечает.
fn old(country: &Country, pool: &TaskPool, folder: &str) {
    let store = Store::new(folder);
    for slot in store.slots().unwrap() {
        let start = match store.load(slot, country) {
            Ok(loaded) => loaded.unwrap().game,
            Err(e) => {
                println!("{slot:?}: {e}");
                continue;
            }
        };
        for off in [true, false] {
            let mut game = start.clone();
            let cash = game.company().cash;
            let (mut lowest, mut strikes, mut events) = (100.0f64, 0, 0);
            for _ in 0..720 {
                game.run_day(country, pool);
                let day = game.world.cities.day;
                let company = &mut game.world.companies[0];
                for b in &mut company.buildings {
                    if off {
                        b.spirit = Spirit::default();
                    } else if b.has_spirit() {
                        lowest = lowest.min(b.spirit.value);
                    }
                }
                let new = company.affairs.open.iter().filter(|o| o.day == day);
                for open in new.filter(|o| o.event.sector == Sector::Staff) {
                    events += 1;
                    strikes += u32::from(open.event == STRIKE);
                }
            }
            let company = game.company();
            let staffed = company.buildings.iter().filter(|b| b.has_spirit());
            let spirits: Vec<f64> = staffed.map(|b| b.spirit.value).collect();
            println!(
                "{slot:?} {}: зданий {}, счёт {cash:.0} → {:.0}, дух сейчас {:.0}, ниже всего {lowest:.0}, ивентов {events}, забастовок {strikes}",
                if off {
                    "без духа"
                } else {
                    "с духом "
                },
                company.buildings.len(),
                company.cash,
                spirits.iter().sum::<f64>() / spirits.len().max(1) as f64,
            );
        }
    }
}

fn main() {
    let pool = TaskPoolBuilder::new().build();
    let country = Country::new(&pool);
    if let Some(folder) = std::env::args().nth(1) {
        old(&country, &pool, &folder);
        return;
    }
    let usual = Plan {
        pay: 1.0,
        off: false,
        deeds: &[],
        answers: (0, 0),
        manager: false,
    };
    use Deed::*;
    let plans: Vec<(String, Plan)> = [0.5, 0.65, 0.8, 0.9, 1.0, 1.1, 1.2, 1.3, 1.6]
        .into_iter()
        .map(|pay| {
            (
                format!("зарплата {:.0}%", pay * 100.0),
                Plan { pay, ..usual },
            )
        })
        .chain([
            (
                "65%, угрозам отказ, ждать".into(),
                Plan {
                    pay: 0.65,
                    answers: (2, 2),
                    ..usual
                },
            ),
            (
                "65%, переговоры".into(),
                Plan {
                    pay: 0.65,
                    answers: (1, 1),
                    ..usual
                },
            ),
            (
                "премии без перерыва".into(),
                Plan {
                    deeds: &[Bonus],
                    ..usual
                },
            ),
            (
                "праздники".into(),
                Plan {
                    deeds: &[Feast],
                    ..usual
                },
            ),
            (
                "комната отдыха".into(),
                Plan {
                    deeds: &[Room],
                    ..usual
                },
            ),
            (
                "обучение".into(),
                Plan {
                    deeds: &[Training],
                    ..usual
                },
            ),
            (
                "выходные".into(),
                Plan {
                    deeds: &[DayOff],
                    ..usual
                },
            ),
            (
                "всё сразу".into(),
                Plan {
                    deeds: Deed::ALL,
                    ..usual
                },
            ),
            (
                "120% и всё сразу".into(),
                Plan {
                    pay: 1.2,
                    deeds: Deed::ALL,
                    ..usual
                },
            ),
            (
                "65% и всё сразу".into(),
                Plan {
                    pay: 0.65,
                    deeds: Deed::ALL,
                    ..usual
                },
            ),
            (
                "кадровик, 100%".into(),
                Plan {
                    manager: true,
                    ..usual
                },
            ),
            (
                "кадровик, 80%".into(),
                Plan {
                    pay: 0.8,
                    manager: true,
                    ..usual
                },
            ),
        ])
        .collect();
    for (name, templates) in COMPANIES {
        for city in [CityId(0), CityId(2)] {
            let start = game(&country, templates, city);
            println!("\n{name}, {}", country.city(city).name);
            println!(
                "  {:<28}{:>12}{:>12}{:>12}{:>8}{:>8}{:>8}",
                "", "прибыль", "без духа*", "доход", "дух", "штат", "забаст."
            );
            for (label, plan) in &plans {
                let with = live(&country, &pool, start.clone(), *plan);
                let off = live(
                    &country,
                    &pool,
                    start.clone(),
                    Plan {
                        off: true,
                        deeds: &[],
                        ..*plan
                    },
                );
                println!(
                    "  {label:<28}{:>12.0}{:>12.0}{:>12.0}{:>8.0}{:>7.0}%{:>8}",
                    with.profit,
                    off.profit,
                    with.revenue,
                    with.spirit,
                    with.staffing * 100.0,
                    with.strikes
                );
            }
        }
    }
}
