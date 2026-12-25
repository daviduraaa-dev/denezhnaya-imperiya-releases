//! Сколько длится игровой день на разном числе потоков: `cargo run --release -p di_core --example day_time`.
//!
//! Компании — торговые сети: свои фабрики и магазины с тремя товарами. Пшеницу берут в порту или сначала
//! у NPC-фирм: там её на всех не хватает, и спорящие компании считаются по очереди.

use std::time::Instant;

use bevy_tasks::TaskPoolBuilder;
use di_core::company::OwnedBuilding;
use di_core::country::SEED;
use di_core::economy::World;
use di_core::{
    Building, BuildingId, CityId, Company, CompanyStage, Country, FirmId, PlotId, Product, Source,
    Unit, UnitKind, UnitRef,
};

const DAYS: usize = 120;

fn unit(kind: UnitKind, product: Product, sources: Vec<Source>) -> Unit {
    let mut unit = Unit::new(kind, Some(product));
    unit.level = 3;
    unit.staff = f64::from(kind.workers(unit.level));
    unit.sources = sources;
    unit
}

/// Компания `i`: по фабрике и магазину в каждом из `cities` городов.
fn company(country: &Country, i: usize, cities: usize, compete: bool) -> Company {
    let mut company = Company::new(CompanyStage::Sole);
    company.cash = 1e12;
    for n in 0..cities {
        let city = CityId(((i * 7 + n * 13) % country.cities.len()) as u16);
        let plot = |k: usize| {
            PlotId(
                country.city(city).first_plot.0
                    + (i * 5 + k) as u32 % country.city(city).plot_count(),
            )
        };
        let bakers: Vec<_> = country.firms.iter().enumerate().collect();
        let seller = bakers.iter().cycle().skip(i * 31 + n * 17);
        let mut seller = seller.filter(|(_, f)| f.offer(Product::Wheat).is_some());
        let firm = Source::Firm(FirmId(seller.next().unwrap().0 as u16));
        let (factory, store) = (BuildingId(n as u32 * 2 + 1), BuildingId(n as u32 * 2 + 2));
        let of = |building, slot| Source::Unit(UnitRef { building, slot });
        let mut add = |id, kind, plot, units: Vec<Unit>| {
            let mut building = OwnedBuilding::new(id, kind, plot);
            for (slot, unit) in building.units.iter_mut().zip(units) {
                *slot = Some(unit);
            }
            company.buildings.push(building);
        };
        use Product::{Bread, Flour, Milk, Pasta, Wheat};
        let wheat = if compete {
            vec![firm, Source::Port]
        } else {
            vec![Source::Port]
        };
        add(
            factory,
            Building::Factory,
            plot(0),
            vec![
                unit(UnitKind::Purchase, Wheat, wheat),
                unit(UnitKind::Manufacture, Flour, vec![of(factory, 0)]),
                unit(UnitKind::Manufacture, Bread, vec![of(factory, 1)]),
                unit(UnitKind::Sales, Bread, vec![of(factory, 2)]),
            ],
        );
        let mut buy = unit(
            UnitKind::Purchase,
            Bread,
            vec![of(factory, 3), Source::Port],
        );
        let mut shop = unit(UnitKind::Retail, Bread, vec![of(store, 0)]);
        buy.extra = vec![Milk, Pasta];
        shop.extra = vec![Milk, Pasta];
        add(store, Building::Store, plot(1), vec![buy, shop]);
    }
    company.next_building = (cities * 2 + 1) as u32;
    company
}

fn main() {
    let pool = TaskPoolBuilder::new().num_threads(4).build();
    let country = Country::new(&pool);
    country.prepare(&pool, &country.city_ids().collect::<Vec<_>>());
    drop(pool);
    println!("Подготовлено городов: {}", country.cities.len());
    let sizes = [(0, 0), (1, 20), (8, 50), (100, 20), (500, 10)];
    let runs = sizes.map(|size| (size, false)).into_iter();
    for ((companies, cities), compete) in runs.chain([((100, 20), true)]) {
        let mut start = World::new(&country, SEED);
        start.companies = (0..companies)
            .map(|i| company(&country, i, cities, compete))
            .collect();
        let how = if compete {
            ", спорят за пшеницу"
        } else {
            ""
        };
        println!("компаний {companies}, зданий у каждой {}{how}:", cities * 2);
        let mut reference = None;
        for threads in [1, 4, 8, 16] {
            let pool = TaskPoolBuilder::new().num_threads(threads).build();
            let mut world = start.clone();
            let mut times: Vec<_> = (0..DAYS)
                .map(|_| {
                    let start = Instant::now();
                    world.run_day(&country, &pool);
                    start.elapsed().as_secs_f64() * 1000.0
                })
                .collect();
            // Вне измерения сравниваем все биты, включая дробные остатки и состояние биржи.
            let bytes = postcard::to_allocvec(&world).unwrap();
            if let Some(first) = &reference {
                assert!(&bytes == first, "мир отличается на {threads} потоках");
            } else {
                reference = Some(bytes);
            }
            times.sort_by(f64::total_cmp);
            println!(
                "  потоков {threads:2}: день {:.3} мс, самый долгий {:.3} мс",
                times[DAYS / 2],
                times[DAYS - 1]
            );
        }
    }
}
