//! Что дают менеджеры: одна и та же компания живёт год без них и с каждым по отдельности.
//! `cargo run --release -p di_core --example managers_effect`

use std::time::{Duration, Instant};

use bevy_tasks::{TaskPool, TaskPoolBuilder};
use di_core::managers::Role;
use di_core::setup::Setup;
use di_core::{CityId, Command, Country, Game, PlotId, Source, UnitKind, command::UnitAction};

const DAYS: u32 = 360;
const COMPANIES: [(&str, &[&str]); 4] = [
    ("магазины", &["grocery", "deli", "clothes"]),
    ("заводы", &["bakery", "furniture", "pharma_plant"]),
    (
        "смешанная",
        &["farm_wheat", "bakery", "grocery", "tech_store"],
    ),
    (
        "торговля техникой",
        &["tech_store", "home_tech", "toy_store"],
    ),
];

fn game(country: &Country, templates: &[&str], city: CityId) -> Game {
    let mut game = Game::with_setup(country, 11, &Setup::default());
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

/// Поставщики «как подключил новичок»: первые попавшиеся фирмы и порт.
fn careless(country: &Country, game: &mut Game) {
    let units = game.company().buildings.iter().flat_map(|b| b.units());
    let purchases = units.filter(|(_, u)| u.kind == UnitKind::Purchase);
    for (at, unit) in purchases.map(|(at, u)| (at, u.clone())).collect::<Vec<_>>() {
        let sells = |i: &u16| {
            let firm = country.firm(di_core::FirmId(*i));
            unit.product.is_some_and(|p| firm.offer(p).is_some())
        };
        let firms = (0..country.firms.len() as u16).filter(sells).take(2);
        let firms = firms.map(|i| Source::Firm(di_core::FirmId(i)));
        let sources: Vec<_> = firms.chain([Source::Port]).collect();
        let clear = std::iter::once(UnitAction::ClearSources);
        for action in clear.chain(sources.into_iter().map(UnitAction::AddSource)) {
            let command = Command::Unit(at, action);
            game.apply(country, command, Duration::ZERO).unwrap();
        }
    }
}

fn year(country: &Country, pool: &TaskPool, mut game: Game) -> (Game, f64, Duration) {
    let before = game.company().cash;
    let start = Instant::now();
    for _ in 0..DAYS {
        game.run_day(country, pool);
        // ивенты не мешают сравнению
        game.world.companies[0].affairs.open.clear();
    }
    let profit = game.company().cash - before;
    (game, profit, start.elapsed())
}

fn main() {
    let pool = TaskPoolBuilder::new().build();
    let country = Country::new(&pool);
    for (name, templates) in COMPANIES {
        for city in [CityId(0), CityId(2)] {
            for messy in [false, true] {
                let mut start = game(&country, templates, city);
                if messy {
                    careless(&country, &mut start);
                }
                let (plain, profit, time) = year(&country, &pool, start.clone());
                let revenue: f64 = plain
                    .company()
                    .months
                    .iter()
                    .map(|m| m.turnover.revenue)
                    .sum();
                println!(
                    "\n{name}, {}, {}: доход {:.0}, прибыль {profit:.0} за год, {:.2} мс на день",
                    country.city(city).name,
                    if messy {
                        "поставщики наугад"
                    } else {
                        "как в шаблоне"
                    },
                    revenue,
                    time.as_secs_f64() * 1000.0 / f64::from(DAYS)
                );
                for roles in [
                    &[Role::Buyer][..],
                    &[Role::Prices],
                    &[Role::Staff],
                    &[Role::Logistics],
                    Role::ALL,
                ] {
                    let mut managed = start.clone();
                    for &role in roles {
                        let hire = Command::Manager(role, true);
                        managed.apply(&country, hire, Duration::ZERO).unwrap();
                    }
                    let (managed, sum, time) = year(&country, &pool, managed);
                    let managers = &managed.company().managers;
                    let paid: f64 = roles
                        .iter()
                        .filter_map(|&r| managers.get(r))
                        .map(|m| m.paid)
                        .sum();
                    let done: u32 = roles
                        .iter()
                        .filter_map(|&r| managers.get(r))
                        .map(|m| m.done)
                        .sum();
                    println!(
                        "  {:<22} {:>+10.0} сверх, зарплата {paid:>8.0}, решений {done:>4}, {:.2} мс",
                        if roles.len() == 1 {
                            roles[0].def().name.ru()
                        } else {
                            "все пятеро"
                        },
                        sum - profit,
                        time.as_secs_f64() * 1000.0 / f64::from(DAYS)
                    );
                }
            }
        }
    }
}
