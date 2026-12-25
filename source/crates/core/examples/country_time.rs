//! Сколько длится создание страны на одном потоке и на всех: `cargo run --release -p di_core --example country_time`.

use std::thread::available_parallelism;
use std::time::Instant;

use bevy_tasks::TaskPoolBuilder;
use di_core::{CityId, Country};

const RUNS: usize = 15;

/// Медиана времени, мс.
fn median(mut run: impl FnMut() -> f64) -> f64 {
    let mut times: Vec<_> = (0..RUNS).map(|_| run()).collect();
    times.sort_by(f64::total_cmp);
    times[RUNS / 2]
}

fn main() {
    let all = available_parallelism().map_or(1, |n| n.get());
    for threads in [1, 2, 4, 8, all] {
        let pool = TaskPoolBuilder::new().num_threads(threads).build();
        let timed = |cities: Option<&[CityId]>| {
            median(|| {
                let mut start = Instant::now();
                let country = Country::new(&pool);
                if let Some(cities) = cities {
                    start = Instant::now();
                    country.prepare(&pool, cities);
                }
                start.elapsed().as_secs_f64() * 1000.0
            })
        };
        let every: Vec<_> = (0..200).map(CityId).collect();
        println!(
            "потоков {threads:2}: список городов, недра и фирмы {:.2} мс; клетки столицы {:.2} мс; клетки всех 200 городов {:.2} мс",
            timed(None),
            timed(Some(&every[..1])),
            timed(Some(&every)),
        );
    }
}
