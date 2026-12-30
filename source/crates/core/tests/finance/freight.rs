//! Наём чужих автопарков: проверки из `server/Tests.lua` и общая вместимость.

use di_core::company::{Lot, OwnedBuilding, Unit};
use di_core::country::{Haulier, HaulierId};
use di_core::finance::TariffPart;
use di_core::{
    Building, BuildingId, CityId, Company, CompanyId, Product, Source, UnitKind, UnitRef, World,
    rules,
};

use crate::{A, COUNTRY, building, close, live, plots, pool, unit, world};

const RIVER: CityId = CityId(2);
const FLEET: UnitRef = at(5, 0);

const fn at(building: u32, slot: u8) -> UnitRef {
    UnitRef {
        building: BuildingId(building),
        slot,
    }
}

fn stock(unit: &mut Unit, product: Product, amount: f64) {
    *unit.stock.entry(product) = Lot {
        amount,
        quality: 50.0,
        generation: None,
    };
}

/// Открытый автопарк в Речном: сам он ничего не докупает.
fn fleet(trucks: f64) -> OwnedBuilding {
    let mut fleet = unit(UnitKind::Fleet);
    fleet.product = Some(Product::Truck);
    fleet.rental.open = true;
    stock(&mut fleet, Product::Truck, trucks);
    stock(&mut fleet, Product::Fuel, 1000.0);
    let mut building = building(5, Building::Logistics, vec![fleet]);
    building.plot = plots(RIVER).next().unwrap();
    building
}

/// Склад в Речном отправляет сталь на фабрику столицы нанятым автопарком.
fn customer(company: &mut Company) {
    let mut warehouse = unit(UnitKind::Sales);
    warehouse.product = Some(Product::Steel);
    warehouse.export = false;
    warehouse.carrier = Some(HaulierId::Hired {
        owner: A,
        unit: FLEET,
    });
    stock(&mut warehouse, Product::Steel, 1e6);
    let mut buy = unit(UnitKind::Purchase);
    buy.product = Some(Product::Steel);
    buy.sources = vec![Source::Unit(at(1, 0))];
    let mut origin = building(1, Building::Factory, vec![warehouse]);
    origin.plot = plots(RIVER).nth(1).unwrap();
    company.buildings = vec![origin, building(2, Building::Factory, vec![buy])];
}

fn rented(trucks: f64, customers: usize) -> World {
    let mut world = world(customers + 1);
    world.companies[0].buildings = vec![fleet(trucks)];
    for company in &mut world.companies[1..] {
        customer(company);
    }
    world
}

#[test]
fn customer_pays_the_tariff_and_the_owner_gets_it() {
    let mut world = rented(20.0, 1);
    let owner = &mut world.companies[0];
    owner.set_tariff(FLEET, TariffPart::Km, 1.0).unwrap();
    let text = owner.set_tariff(FLEET, TariffPart::Kg, 0.0123).unwrap();
    assert_eq!(text, "Тариф: $0.012 за кг");
    let haulier: Haulier = world.open_fleets(&COUNTRY).hauliers[0];
    // содержание здания и работники стоят одинаково с заказами и без них
    let mut idle = world.clone();
    idle.companies[0].open_fleet(FLEET, false).unwrap();
    live(&mut world, 1);
    live(&mut idle, 1);
    let shipment = &world.companies[1].shipments[0];
    assert_eq!(shipment.haulier, haulier.id);
    let (n, steel) = (shipment.lot.amount, Product::Steel);
    let cost = rules::trip_cost(&COUNTRY, &haulier, steel, n, RIVER, CityId(0));
    close(shipment.cost, cost);
    let (busy, quiet) = (&world.companies[0], &idle.companies[0]);
    close(busy.cash - quiet.cash, cost * 0.95);
    close(busy.freight.earned, cost * 0.95);
    assert_eq!(
        (busy.freight.trips, busy.freight.kg),
        (1, n * steel.def().kg)
    );
    let fuel = |c: &Company| c.unit(FLEET).unwrap().stock.amount(Product::Fuel);
    assert!(fuel(busy) < fuel(quiet));
    assert!(
        busy.notices[0]
            .ru()
            .starts_with("Ваша транспортная компания: 1 рейсов")
    );
    // закрытый автопарк не возит
    let usual = COUNTRY.city(RIVER).hauliers[0].haulier.id;
    assert_eq!(idle.companies[1].shipments[0].haulier, usual);
}

#[test]
fn tariffs_have_limits() {
    let mut world = rented(1.0, 0);
    let owner = &mut world.companies[0];
    for bad in [-0.1, 20.1, f64::NAN, f64::INFINITY] {
        assert!(owner.set_tariff(FLEET, TariffPart::Km, bad).is_err());
    }
    assert!(owner.set_tariff(FLEET, TariffPart::Kg, 1.1).is_err());
    assert!(owner.set_tariff(at(5, 3), TariffPart::Kg, 0.5).is_err());
    assert!(owner.open_fleet(at(9, 0), true).is_err());
}

/// Машин на всех не хватает: берут первые по очереди, остальным возит компания города.
/// Итог не зависит от числа потоков.
#[test]
fn customers_share_the_capacity_in_order() {
    let start = rented(5.0, 40);
    let lived = |threads| {
        let mut world = start.clone();
        let pool = pool(threads);
        for _ in 0..5 {
            world.run_day(&COUNTRY, &pool);
        }
        world
    };
    let one = lived(1);
    for threads in [2, 16] {
        assert!(format!("{:?}", lived(threads)) == format!("{one:?}"));
    }
    let mut first = start.clone();
    live(&mut first, 1);
    let capacity = start.open_fleets(&COUNTRY).free[0];
    let customers = (1..41).map(CompanyId);
    let sent = customers.map(|id| &first.companies[id.index()].shipments[0]);
    let hired: Vec<_> = sent
        .map(|s| matches!(s.haulier, HaulierId::Hired { .. }).then_some(s.lot.amount))
        .collect();
    let carried = hired.iter().flatten().sum::<f64>();
    assert!(carried > 0.0 && carried <= capacity);
    assert!(hired[0].is_some() && hired[39].is_none());
}

#[test]
fn five_trips_match_luau() {
    let reference: serde_json::Value = serde_json::from_str(include_str!("finance.json")).unwrap();
    let mut totals = [0.0; 4];
    for row in reference["freight"].as_array().unwrap() {
        let mut w = rented(20.0, 1);
        let owner = &mut w.companies[0];
        owner.set_tariff(FLEET, TariffPart::Km, 1.0).unwrap();
        owner.set_tariff(FLEET, TariffPart::Kg, 0.012).unwrap();
        let expected = |i: usize| row[i].as_f64().unwrap();
        let sender = &mut w.companies[1];
        stock(
            sender.unit_mut(at(1, 0)).unwrap(),
            Product::Steel,
            expected(0),
        );
        let buy = sender.unit_mut(at(2, 0)).unwrap();
        buy.level = 9;
        buy.staff = f64::from(buy.kind.workers(buy.level));
        let mut idle = w.clone();
        idle.companies[0].open_fleet(FLEET, false).unwrap();
        live(&mut idle, 1);
        live(&mut w, 1);
        let shipment = &w.companies[1].shipments[0];
        close(shipment.lot.amount, expected(0));
        close(shipment.cost, expected(1));
        let income = &w.companies[0].freight;
        let fuel = |w: &World| {
            w.companies[0]
                .unit(FLEET)
                .unwrap()
                .stock
                .amount(Product::Fuel)
        };
        let actual = [
            income.earned,
            income.kg,
            f64::from(income.trips),
            fuel(&idle) - fuel(&w),
        ];
        for (i, value) in actual.into_iter().enumerate() {
            totals[i] += value;
            close(totals[i], expected(i + 2));
        }
    }
}
