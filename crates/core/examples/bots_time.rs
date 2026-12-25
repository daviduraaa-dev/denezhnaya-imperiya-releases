//! Боты: сколько стоят день и решения, и кто к концу года богаче.
//! `cargo run --release -p di_core --example bots_time [дней]`.

use std::time::Instant;

use bevy_tasks::{TaskPool, TaskPoolBuilder};
use di_core::bots::{CITIES, Strength, decide_all};
use di_core::country::SEED;
use di_core::setup::{Lineup, MAX_BOTS, Mode, Setup};
use di_core::{Country, Game};

fn median(mut v: Vec<f64>) -> (f64, f64) {
    v.sort_by(f64::total_cmp);
    (v[v.len() / 2], *v.last().unwrap())
}

/// Прожить `days` дней, вернуть время дня целиком и отдельно решений ботов, мс.
fn run(country: &Country, setup: &Setup, days: u32, pool: &TaskPool) -> (Game, Vec<f64>, Vec<f64>) {
    let mut game = Game::with_setup(country, SEED, setup);
    let (mut day, mut decide) = (Vec::new(), Vec::new());
    for _ in 0..days {
        let t = Instant::now();
        let plans = decide_all(country, &game.world, pool);
        decide.push(t.elapsed().as_secs_f64() * 1e3);
        drop(plans);
        let t = Instant::now();
        game.run_day(country, pool);
        day.push(t.elapsed().as_secs_f64() * 1e3);
    }
    (game, day, decide)
}

fn main() {
    let days: u32 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(360);
    let pool = TaskPoolBuilder::new().num_threads(8).build();
    let country = Country::new(&pool);
    country.prepare(&pool, &CITIES);
    drop(pool);

    let setups = [
        ("без ботов", Setup::alone()),
        ("12 ботов, одиночная", Setup::default()),
        ("12 ботов, сетевая", Setup::default_for(Mode::Network)),
        (
            "32 бота",
            Setup {
                bots: Lineup::default_for(Mode::Single, MAX_BOTS),
                ..Setup::default()
            },
        ),
    ];
    for (name, setup) in setups {
        println!("{name}, {days} дней:");
        let mut reference = None;
        for threads in [1, 16] {
            let pool = TaskPoolBuilder::new().num_threads(threads).build();
            let (game, day, decide) = run(&country, &setup, days, &pool);
            let bytes = postcard::to_allocvec(&game).unwrap();
            match &reference {
                None => reference = Some(bytes),
                Some(first) => assert!(first == &bytes, "мир отличается на {threads} потоках"),
            }
            let (dm, dx) = median(day);
            let (rm, rx) = median(decide);
            println!(
                "  {threads:>2} потоков: день {dm:.3} мс (худший {dx:.1}), решения {rm:.3} мс (худший {rx:.2})"
            );
            if threads == 16 && !game.world.bots.is_empty() {
                for s in [Strength::Strong, Strength::Medium, Strength::Weak] {
                    let worth: Vec<_> = game
                        .world
                        .bots
                        .iter()
                        .filter(|b| b.strength == s)
                        .map(|b| {
                            let c = &game.world.companies[b.company.index()];
                            (game.world.net_worth(b.company) / 1e6, c.buildings.len())
                        })
                        .collect();
                    let text: Vec<_> = worth.iter().map(|(w, n)| format!("{w:.1}м/{n}")).collect();
                    println!("    {:8} капитал/зданий: {}", s.name(), text.join("  "));
                }
            }
        }
    }
}
