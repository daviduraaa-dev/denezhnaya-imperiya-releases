//! Страна не зависит от числа потоков и порядка, в котором понадобились города.

use std::thread::available_parallelism;

use di_core::Country;

use crate::pool;

/// `Debug` печатает `f64` без потерь, поэтому одинаковый текст — одинаковые биты.
fn print(country: &Country) -> String {
    let plots: Vec<_> = country.city_ids().map(|id| country.plots(id)).collect();
    let lists = (&country.cities, &country.deposits, &country.firms);
    format!("{lists:?}{plots:?}")
}

fn built(threads: usize) -> Country {
    let pool = pool(threads);
    let country = Country::new(&pool);
    country.prepare(&pool, &country.city_ids().collect::<Vec<_>>());
    country
}

#[test]
fn country_is_the_same_on_any_number_of_threads() {
    let one = print(&built(1));
    let all = available_parallelism().unwrap().get();
    for threads in [2, all.max(4)] {
        assert!(print(&built(threads)) == one, "потоков: {threads}");
    }
}

#[test]
fn cities_are_the_same_in_any_order() {
    let country = Country::new(&pool(1));
    let mut ids: Vec<_> = country.city_ids().collect();
    ids.reverse();
    for id in ids {
        country.plots(id);
    }
    // несколько потоков просят одни и те же города одновременно
    let shared = Country::new(&pool(1));
    std::thread::scope(|scope| {
        for start in 0..4 {
            let shared = &shared;
            scope.spawn(move || {
                for id in shared.city_ids().skip(start) {
                    shared.plots(id);
                }
            });
        }
    });
    let one = print(&built(1));
    assert!(print(&country) == one, "обратный порядок");
    assert!(print(&shared) == one, "общий доступ");
}
