//! Справочник ботов: сколько шаблон приносит за 180 дней в каждом из городов ботов.
//! Перегенерация: `cargo run --release -p di_core --example bot_knowledge > crates/core/src/bots/knowledge.rs`,
//! затем `cargo fmt`.
//!
//! Компания одна в мире, с запасом денег; на два участка города по шаблону, итог — среднее.

use bevy_tasks::TaskPoolBuilder;
use di_core::bots::CITIES;
use di_core::country::SEED;
use di_core::templates::TEMPLATES;
use di_core::{Command, CompanyId, Country, Game, PlotId};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

const DAYS: u32 = 180;
const PLOTS: usize = 2;

/// Прибыль и стоимость постройки, тысячи $, или `None`: шаблону в городе нет места.
fn probe(country: &Country, key: &str, city: di_core::CityId) -> Option<(f64, f64)> {
    let pool = TaskPoolBuilder::new().num_threads(1).build();
    let c = country.city(city);
    let mut runs = Vec::new();
    let mut next = 0;
    while runs.len() < PLOTS && next < c.plot_count() {
        let mut game = Game::new(country, SEED);
        game.world.companies[0].cash = 5e6;
        let mut cost = None;
        while next < c.plot_count() && cost.is_none() {
            let plot = PlotId(c.first_plot.0 + next);
            next += 7;
            let before = game.world.companies[0].cash;
            let build = Command::BuildTemplate {
                plot,
                key: key.into(),
                style: 0,
            };
            if game.apply(country, build, Duration::ZERO).is_ok() {
                cost = Some(before - game.world.companies[0].cash);
            }
        }
        let Some(cost) = cost else { break };
        let start = game.world.net_worth(CompanyId(0));
        for _ in 0..DAYS {
            game.run_day(country, &pool);
        }
        runs.push((game.world.net_worth(CompanyId(0)) - start, cost));
    }
    let n = runs.len() as f64;
    (n > 0.0).then(|| {
        let sum = runs.iter().fold((0.0, 0.0), |a, r| (a.0 + r.0, a.1 + r.1));
        (sum.0 / n / 1e3, sum.1 / n / 1e3)
    })
}

fn main() {
    let pool = TaskPoolBuilder::new().num_threads(8).build();
    let country = Country::new(&pool);
    country.prepare(&pool, &CITIES);
    drop(pool);
    let next = AtomicUsize::new(0);
    let mut rows: Vec<_> = std::thread::scope(|s| {
        let workers: Vec<_> = (0..16)
            .map(|_| {
                s.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(t) = TEMPLATES.get(i) else {
                            break done;
                        };
                        let cells = CITIES.map(|city| probe(&country, t.key, city));
                        done.push((i, cells));
                    }
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap())
            .collect()
    });
    rows.sort_by_key(|r| r.0);
    println!(
        "//! Создано `examples/bot_knowledge.rs`: прибыль шаблона за {DAYS} дней и цена постройки,"
    );
    println!("//! тысячи $, в городах [`super::CITIES`]. `None` — шаблону в городе нет места.");
    println!();
    println!("/// Шаблон и по городам: (прибыль, цена постройки).");
    println!("pub(super) type Row = (&'static str, [Option<(i32, i32)>; 4]);");
    println!();
    println!("pub(super) static KNOWLEDGE: &[Row] = &[");
    for (i, cells) in rows {
        let cells: Vec<_> = cells
            .iter()
            .map(|c| match c {
                Some((p, c)) => format!("Some(({}, {}))", p.round() as i32, c.round() as i32),
                None => "None".into(),
            })
            .collect();
        println!("    (\"{}\", [{}]),", TEMPLATES[i].key, cells.join(", "));
    }
    println!("];");
}
