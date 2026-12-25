//! Семь компаний за 360 дней: деньги каждый день, всё остальное раз в месяц.

use di_core::company::{OwnedBuilding, Shipment, Unit};
use di_core::economy::{CityState, NewsItem, World};
use di_core::{CompanyId, Line, Product, Stat};
use serde_json::Value;

use crate::setup::{
    at, haulier, num, num_or_0, numbered, pairs, play_events, product, rows, text, world,
};
use crate::{COUNTRY, pool};

/// Допуск на одно число: доля от величины, но не меньше доли от единицы.
///
/// Формулы и порядок действий те же, и на машине, где снят эталон, все числа совпали бит в бит.
/// Допуск нужен только для `powf`: последний знак зависит от системной библиотеки, а в ценах и
/// качестве такая разница за 360 дней накапливается.
const TOLERANCE: f64 = 1e-9;

/// Наибольшее расхождение и где оно.
#[derive(Default)]
struct Check {
    worst: f64,
    place: String,
    count: usize,
}

impl Check {
    fn num(&mut self, got: f64, want: f64, place: &dyn Fn() -> String) {
        let off = (got - want).abs() / want.abs().max(1.0);
        assert!(
            off <= TOLERANCE,
            "{}: получено {got}, в эталоне {want}",
            place()
        );
        self.count += 1;
        if off > self.worst {
            (self.worst, self.place) = (off, place());
        }
    }

    /// Поле таблицы Luau; пустое — 0.
    fn field(&mut self, got: f64, row: &Value, name: &str, place: &dyn Fn() -> String) {
        let place = || format!("{} · {name}", place());
        self.num(got, num_or_0(&row[name]), &place);
    }
}

#[test]
fn seven_companies_match_luau_for_360_days() {
    let pool = pool(4);
    let mut world = world();
    let mut check = Check::default();
    start(&mut check, &world);
    for (day, cash) in (1..).zip(rows("daily")) {
        play_events(&mut world, day);
        world.run_day(&COUNTRY, &pool);
        for (company, want) in world.companies.iter().zip(cash.as_array().unwrap()) {
            let place = || format!("день {day} · {} · деньги", company.name);
            check.num(company.cash, num(want), &place);
        }
        if day % 30 == 0 {
            let month = day as usize / 30 - 1;
            let rows = rows("monthly")[month].as_array().unwrap();
            for (id, row) in (0..).map(CompanyId).zip(rows) {
                self::company(&mut check, day, &world, id, row);
            }
        }
        if day % 90 == 0 {
            let i = day as usize / 90 - 1;
            cities(&mut check, day, &world, &rows("towns")[i]);
            firms(&mut check, day, &world, &rows("prices")[i]);
        }
    }
    news(&world.news.world, rows("world"));
    news(&world.news.region, rows("region"));
    assert!(check.count > 60_000, "сверено чисел: {}", check.count);
    println!(
        "сверено чисел: {}, наибольшее расхождение {:e}: {}",
        check.count, check.worst, check.place
    );
}

/// Страна до первого дня.
fn start(check: &mut Check, world: &World) {
    for (i, (state, row)) in world.cities.list.iter().zip(rows("firstTown")).enumerate() {
        let got = [
            state.population,
            state.age,
            state.wage,
            state.unemployment,
            state.qualification,
            state.medicine,
        ];
        for (j, got) in got.into_iter().enumerate() {
            check.num(got, num(&row[j]), &|| {
                format!("старт · город {i} · число {j}")
            });
        }
    }
}

fn company(check: &mut Check, day: u32, world: &World, id: CompanyId, row: &Value) {
    let company = &world.companies[id.index()];
    let place = || format!("день {day} · {}", company.name);
    check.field(world.net_worth(id), row, "worth", &place);
    check.field(company.credit.rating, &row["bank"], "rating", &place);
    let days = f64::from(company.credit.overdraft_days);
    check.field(days, &row["bank"], "odDays", &place);
    check.field(company.energy, row, "energy", &place);
    check.field(f64::from(company.day), row, "day", &place);
    for &stat in Stat::ALL {
        let level = f64::from(company.stats.get(stat));
        check.field(level, &row["stats"], stat.key(), &place);
        check.field(company.xp[stat.index()], &row["xp"], stat.key(), &place);
    }
    for &line in Line::ALL {
        let stage = f64::from(company.studied.get(line));
        check.field(stage, &row["res"], line.key(), &place);
        let points = company.research[line.index()];
        check.field(points, &row["resPts"], line.key(), &place);
    }
    for &product in Product::ALL {
        let brand = company.brand[product.index()];
        check.field(brand, &row["brand"], product.key(), &place);
    }
    let months = row["months"].as_array().unwrap();
    assert_eq!(company.months.len(), months.len(), "{}", place());
    for (month, row) in company.months.iter().zip(months) {
        check.field(f64::from(month.day), row, "day", &place);
        check.field(month.turnover.revenue, row, "rev", &place);
        check.field(month.turnover.cost, row, "cost", &place);
    }
    let empty = Vec::new();
    let shipments = row["shipments"].as_array().unwrap_or(&empty);
    assert_eq!(company.shipments.len(), shipments.len(), "{}", place());
    for (shipment, row) in company.shipments.iter().zip(shipments) {
        self::shipment(check, shipment, row, &place);
    }
    let buildings = numbered(&row["buildings"]);
    assert_eq!(company.buildings.len(), buildings.len());
    for (building, (id, row)) in company.buildings.iter().zip(buildings) {
        assert_eq!(building.id.0, id);
        let place = || format!("{} · {} №{id}", place(), building.kind.def().name);
        self::building(check, building, row, &place);
    }
}

fn shipment(check: &mut Check, shipment: &Shipment, row: &Value, place: &dyn Fn() -> String) {
    let place = || format!("{} · рейс {}", place(), shipment.id);
    assert_eq!(shipment.product, product(text(&row["p"])), "{}", place());
    assert_eq!(shipment.haulier, haulier(text(&row["cid"])), "{}", place());
    assert_eq!(shipment.kind.key(), text(&row["m"]), "{}", place());
    let to = at(text(&row["b"]), text(&row["s"]));
    assert_eq!(shipment.to, to, "{}", place());
    check.field(f64::from(shipment.id), row, "id", &place);
    check.field(shipment.lot.amount, row, "n", &place);
    check.field(shipment.lot.quality, row, "q", &place);
    check.field(shipment.lot.generation.unwrap_or(0.0), row, "g", &place);
    check.field(f64::from(shipment.from_city.0) + 1.0, row, "from", &place);
    check.field(f64::from(shipment.to_city.0) + 1.0, row, "to", &place);
    check.field(f64::from(shipment.sent), row, "t0", &place);
    check.field(f64::from(shipment.arrives), row, "t1", &place);
    check.field(shipment.cost, row, "cost", &place);
}

fn building(check: &mut Check, building: &OwnedBuilding, row: &Value, place: &dyn Fn() -> String) {
    check.field(building.reserve, row, "reserve", place);
    check.field(building.occupied, row, "occupied", place);
    check.field(building.estate.target, row, "target", place);
    check.field(building.estate.pool, row, "pool", place);
    check.field(building.estate.offered, row, "offered", place);
    check.field(building.estate.income, row, "income", place);
    let units: Vec<_> = building.units().collect();
    let rows = numbered(&row["units"]);
    assert_eq!(units.len(), rows.len(), "{}", place());
    for ((at, unit), (slot, row)) in units.into_iter().zip(rows) {
        assert_eq!(u32::from(at.slot) + 1, slot);
        let place = || format!("{} · отдел {slot} {}", place(), unit.kind.def().name);
        self::unit(check, unit, row, &place);
    }
}

fn unit(check: &mut Check, unit: &Unit, row: &Value, place: &dyn Fn() -> String) {
    check.field(unit.staff, row, "staff", place);
    // у отделов без работников Luau квалификацию не записывает
    if let Some(want) = row["qual"].as_f64() {
        check.num(unit.qualification, want, place);
    }
    check.field(unit.report.done, row, "last", place);
    check.field(unit.report.sold, row, "sold", place);
    check.field(unit.wear, row, "wear", place);
    check.field(unit.used, row, "used", place);
    for sale in &unit.report.sales {
        check.field(sale.sold, &row["soldBy"], sale.product.key(), place);
        check.field(sale.demand, &row["demandBy"], sale.product.key(), place);
    }
    for (key, row) in pairs(&row["stock"]) {
        let lot = unit.stock.get(product(key)).copied().unwrap_or_default();
        let place = || format!("{} · склад {key}", place());
        check.field(lot.amount, row, "n", &place);
        check.field(lot.quality, row, "q", &place);
        check.field(lot.generation.unwrap_or(0.0), row, "g", &place);
    }
}

fn cities(check: &mut Check, day: u32, world: &World, rows: &Value) {
    for (i, (state, row)) in world
        .cities
        .list
        .iter()
        .zip(rows.as_array().unwrap())
        .enumerate()
    {
        let CityState {
            population,
            age,
            wage,
            unemployment,
            qualification,
            medicine,
            birth,
            economy,
            migration,
            free,
            ..
        } = *state;
        let got = [
            population,
            age,
            wage,
            unemployment,
            qualification,
            medicine,
            birth,
            economy,
            migration,
            free,
        ];
        for (j, got) in got.into_iter().enumerate() {
            let place = || format!("день {day} · город {i} · число {j}");
            check.num(got, num(&row[j]), &place);
        }
    }
}

fn firms(check: &mut Check, day: u32, world: &World, rows: &Value) {
    let rows = rows.as_array().unwrap();
    let ids = (0..).map(di_core::FirmId);
    for (id, row) in ids.zip(rows) {
        let offers = world.firms.offers_of(id).iter();
        let offers = offers.flat_map(|o| [o.price.now, o.stock]);
        let shelves = world.firms.shelves_of(id).iter().map(|s| s.price.now);
        let got: Vec<_> = offers.chain(shelves).collect();
        let row = row.as_array().map_or(&[][..], |row| row);
        assert_eq!(got.len(), row.len(), "фирма {}", id.0);
        for (j, (got, want)) in got.into_iter().zip(row).enumerate() {
            let place = || format!("день {day} · {} · число {j}", COUNTRY.firm(id).key);
            check.num(got, num(want), &place);
        }
    }
}

/// Эталон хранит все новости, игра — последние.
fn news(got: &[NewsItem], want: &[Value]) {
    let first = want.len().saturating_sub(got.len());
    assert!(!got.is_empty());
    for (item, row) in got.iter().zip(&want[first..]) {
        let city = item.city.map_or(0, |city| u32::from(city.0) + 1);
        assert_eq!(item.text, text(&row[2]));
        assert_eq!(
            (item.day, city),
            (num(&row[0]) as u32, num(&row[1]) as u32),
            "{}",
            item.text
        );
    }
}
