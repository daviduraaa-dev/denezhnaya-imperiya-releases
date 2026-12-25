//! Один и тот же мир на одном потоке и на всех — побитово одинаков.

use std::thread::available_parallelism;

use di_core::economy::World;

use crate::setup::{play_events, world};
use crate::{COUNTRY, pool};

/// Прожить `days` дней. `Debug` печатает `f64` без потерь: одинаковый текст — одинаковые биты.
fn lived(mut world: World, threads: usize, days: u32, events: bool) -> String {
    let pool = pool(threads);
    for day in 1..=days {
        if events {
            play_events(&mut world, day);
        }
        world.run_day(&COUNTRY, &pool);
    }
    format!("{world:?}")
}

fn check(world: &World, days: u32, events: bool) {
    let one = lived(world.clone(), 1, days, events);
    let all = available_parallelism().unwrap().get();
    for threads in [2, all.max(4)] {
        let many = lived(world.clone(), threads, days, events);
        assert!(many == one, "потоков: {threads}");
    }
}

#[test]
fn the_year_of_seven_companies_is_the_same_on_any_number_of_threads() {
    check(&world(), 360, true);
}

/// 210 компаний: делят склады NPC-фирм, работников и покупателей одних и тех же городов.
#[test]
fn crowded_country_is_the_same_on_any_number_of_threads() {
    let mut world = world();
    let seven = world.companies.clone();
    world.companies = (0..30).flat_map(|_| seven.clone()).collect();
    check(&world, 60, false);
}
