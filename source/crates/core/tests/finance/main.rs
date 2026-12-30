//! Банки, биржа и транспортные компании против исходной игры и их собственные правила.

mod bank;
mod exchange;
mod freight;
mod lenders;
mod private_bank;
mod reference;

use std::sync::LazyLock;

use bevy_tasks::{TaskPool, TaskPoolBuilder};
use di_core::Phrase;
use di_core::company::OwnedBuilding;
use di_core::country::SEED;
use di_core::{
    Building, BuildingId, CityId, Company, CompanyId, CompanyStage, Country, PlotId, Unit,
    UnitKind, World,
};

static COUNTRY: LazyLock<Country> = LazyLock::new(|| Country::new(&pool(4)));

const A: CompanyId = CompanyId(0);
const B: CompanyId = CompanyId(1);
const C: CompanyId = CompanyId(2);

fn pool(threads: usize) -> TaskPool {
    TaskPoolBuilder::new().num_threads(threads).build()
}

/// Свободные клетки города.
fn plots(city: CityId) -> impl Iterator<Item = PlotId> {
    let city = COUNTRY.city(city);
    let first = city.first_plot.0;
    (first..first + city.plot_count())
        .map(PlotId)
        .filter(|&id| {
            let plot = COUNTRY.site(id).unwrap().plot;
            !plot.water && plot.firm.is_none() && plot.deposit.is_none()
        })
}

/// Здание на свободной клетке столицы: номер здания — номер клетки.
fn building(id: u32, kind: Building, units: Vec<Unit>) -> OwnedBuilding {
    let plot = plots(CityId(0)).nth(id as usize).unwrap();
    let mut building = OwnedBuilding::new(BuildingId(id), kind, plot);
    for (slot, unit) in building.units.iter_mut().zip(units) {
        *slot = Some(unit);
    }
    building
}

/// Отдел с полным штатом.
fn unit(kind: UnitKind) -> Unit {
    let mut unit = Unit::new(kind, None);
    unit.staff = f64::from(kind.workers(1));
    unit
}

/// Компании без зданий, у каждой миллион.
fn world(companies: usize) -> World {
    let mut world = World::new(&COUNTRY, SEED);
    world.companies = (0..companies)
        .map(|i| {
            let mut company = Company::new(CompanyStage::Sole);
            company.name = Phrase::raw(format!("Компания {i}"));
            company.cash = 1e6;
            company
        })
        .collect();
    world
}

fn live(world: &mut World, days: u32) {
    let pool = pool(2);
    for _ in 0..days {
        world.run_day(&COUNTRY, &pool);
    }
}

fn close(got: f64, want: f64) {
    let off = (got - want).abs() / want.abs().max(1.0);
    assert!(off < 1e-9, "получено {got}, нужно {want}");
}
