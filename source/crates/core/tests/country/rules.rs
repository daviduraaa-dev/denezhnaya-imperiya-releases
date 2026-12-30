//! Правила участков, недвижимости, поставок и перевозок — против эталона.

use di_core::company::{BuildingId, Lot, OwnedBuilding};
use di_core::country::{Fare, Haulier, HaulierId};
use di_core::rules::{self, Refusal};
use di_core::{
    Building, Carrier, CityId, Company, CompanyId, CompanyStage, DepositId, Product, Property,
    Source, Unit, UnitKind, UnitRef, Wood,
};
use serde_json::{Value, json};

use crate::{COUNTRY, Hash, city, firm, int, list, num, nums, plot, product, rows, text};

/// Номер причины в эталоне → её текст. 0 — разрешено.
fn check(got: Result<(), Refusal>, want: &Value, what: &dyn std::fmt::Debug) {
    let got = got.err().map(|r| r.message(&COUNTRY).ru());
    let want = int(want).checked_sub(1);
    let want = want.map(|i| text(&rows("reasons")[i as usize]).to_owned());
    assert_eq!(got, want, "{what:?}");
}

/// Строка из нулей и единиц: по знаку на каждый товар.
fn bits(allowed: impl Fn(Product) -> bool) -> String {
    let bit = |p: &Product| if allowed(*p) { '1' } else { '0' };
    Product::ALL.iter().map(bit).collect()
}

pub fn at(building: u32, slot: u8) -> UnitRef {
    UnitRef {
        building: BuildingId(building),
        slot: slot - 1,
    }
}

pub fn unit(kind: UnitKind, product: Option<Product>, sources: &[Source]) -> Unit {
    let mut unit = Unit::new(kind, product);
    unit.sources = sources.to_vec();
    unit
}

/// `number` участка и мест — с единицы, как в Luau.
pub fn building(id: u32, kind: Building, number: u32, units: &[(u8, Unit)]) -> OwnedBuilding {
    let mut building = OwnedBuilding::new(BuildingId(id), kind, di_core::PlotId(number - 1));
    for (slot, unit) in units {
        building.units[usize::from(*slot) - 1] = Some(unit.clone());
    }
    building
}

pub fn stocked(mut unit: Unit, lots: &[(Product, f64)]) -> Unit {
    for &(product, amount) in lots {
        let quality = 50.0;
        *unit.stock.entry(product) = Lot {
            amount,
            quality,
            generation: None,
        };
    }
    unit
}

/// Та же компания, что `data` в `studio.luau`.
fn company() -> Company {
    use Product::*;
    use UnitKind::*;
    let inside = |b, s| Source::Unit(at(b, s));
    let mut company = Company::new(CompanyStage::Sole);

    let mut mixed = unit(Purchase, Some(Wheat), &[inside(1, 1), Source::Port]);
    mixed.extra = vec![Coal];
    let iron = [
        Source::Firm(firm("n_prom_base")),
        Source::Port,
        inside(1, 2),
    ];
    let car = [inside(2, 1), inside(2, 2), inside(2, 3), inside(2, 5)];
    let mut fleet = unit(Fleet, Some(Truck), &[]);
    fleet.qualification = 40.0;
    let mut stored = building(
        6,
        Building::Factory,
        15,
        &[
            (
                1,
                stocked(unit(Sales, Some(Brick), &[]), &[(Brick, 9999.0)]),
            ),
            (2, unit(Fleet, Some(Van), &[])),
        ],
    );
    stored.stored = true;
    let yard = [(Brick, 5000.7), (Glass, 100.0)];
    let far = [(Concrete, 2000.0), (Brick, 300.0)];
    let near = [(Brick, 1500.0), (Tiles, 10.0)];
    company.buildings = vec![
        building(
            1,
            Building::Farm,
            11,
            &[
                (1, unit(Crop, Some(Wheat), &[])),
                (2, unit(Sales, Some(Wheat), &[inside(1, 1)])),
            ],
        ),
        building(
            2,
            Building::Factory,
            12,
            &[
                (1, mixed),
                (2, unit(Manufacture, Some(Flour), &[inside(2, 1)])),
                (3, stocked(unit(Sales, Some(Brick), &[]), &yard)),
                (4, unit(Purchase, None, &[])),
                (5, unit(Purchase, Some(Iron), &iron)),
                (6, unit(Advertise, Some(Bread), &[])),
                (7, unit(Manufacture, Some(Car), &car)),
            ],
        ),
        building(
            3,
            Building::Store,
            13,
            &[
                (1, unit(Purchase, Some(Bread), &[])),
                (2, unit(Retail, Some(Bread), &[inside(3, 1)])),
            ],
        ),
        building(
            4,
            Building::Factory,
            2600,
            &[(1, stocked(unit(Sales, Some(Concrete), &[]), &far))],
        ),
        building(
            5,
            Building::Logistics,
            14,
            &[
                (1, fleet),
                (2, unit(Fleet, None, &[])),
                (3, unit(Fleet, Some(Van), &[])),
            ],
        ),
        stored,
        building(
            7,
            Building::Factory,
            16,
            &[(1, stocked(unit(Sales, Some(Brick), &[]), &near))],
        ),
    ];
    // в эталоне у этого автопарка квалификации ещё нет
    company.unit_mut(at(5, 3)).unwrap().qualification = 0.0;
    company
}

#[test]
fn units_allow_the_same_products() {
    assert_eq!(
        rows("allowed").len(),
        UnitKind::COUNT * (Building::COUNT + 1)
    );
    for row in rows("allowed") {
        let unit = UnitKind::from_key(text(&row[0])).unwrap();
        let building = row[1].as_str().map(|b| Building::from_key(b).unwrap());
        let got = bits(|p| rules::product_allowed(&COUNTRY, unit, p, None, building));
        assert_eq!(got, text(&row[2]), "{} в {:?}", row[0], row[1]);
    }
}

/// Стройка, недра, климат, аренда и соседи на выборке клеток со всей страны.
#[test]
fn plots_follow_the_same_rules() {
    let poor = Company::new(CompanyStage::Sole);
    let mut rich = Company::new(CompanyStage::Public);
    rich.discovered = (0..COUNTRY.deposits.len() as u16).map(DepositId).collect();
    rich.buildings = vec![
        building(1, Building::Store, 100, &[]),
        building(2, Building::Store, 1995, &[]),
    ];
    rich.buildings[1].stored = true;

    for want in rows("plots") {
        let id = plot(&want["id"]);
        let site = COUNTRY.site(id).unwrap();
        let p = site.plot;
        let crops = || Product::ALL.iter().filter(|p| p.def().grow.is_some());
        let yields: Vec<_> = crops().map(|c| rules::crop_yield(*c, p)).collect();
        assert_eq!(yields, nums(&want["yields"]), "урожай {id:?}");
        let suitable = crops().map(|c| {
            if rules::crop_suitable(*c, p) {
                '1'
            } else {
                '0'
            }
        });
        assert_eq!(suitable.collect::<String>(), text(&want["suitable"]));
        let wood = Wood::from_index(int(&want["wood"]) as usize - 1);
        assert_eq!(Some(rules::wood_of(p)), wood, "лес {id:?}");

        let mut near = Hash::new();
        for radius in 1..=3 {
            for other in site.city.neighbors(id, radius) {
                near.add(u64::from(other.0) + 1);
            }
        }
        assert_eq!(near.0, num(&want["near"]) as u64, "соседи {id:?}");

        let rent = Property::ALL.iter().map(|k| rules::market_rent(*k, &site));
        assert_eq!(rent.collect::<Vec<_>>(), nums(&want["rent"]), "{id:?}");
        let location = Property::ALL.iter();
        let location = location.map(|k| rules::property_location(*k, &site));
        let expected = nums(&want["location"]);
        assert_eq!(location.collect::<Vec<_>>(), expected, "{id:?}");
        let apartment = rules::apartment_price(&site);
        assert_eq!(apartment, num(&want["apartment"]), "{id:?}");

        let quarry = rules::quarry_products(p);
        let expected: Vec<_> = list(&want["quarry"]).iter().map(product).collect();
        assert_eq!(quarry, expected, "{id:?}");
        let only = |unit| bits(|p| rules::product_allowed(&COUNTRY, unit, p, Some(id), None));
        assert_eq!(only(UnitKind::Mining), text(&want["mining"]), "{id:?}");
        assert_eq!(only(UnitKind::Quarrying), text(&want["quarrying"]));
        assert_eq!(only(UnitKind::Crop), text(&want["crop"]), "{id:?}");
        assert_eq!(site.district().name, text(&want["district"]), "{id:?}");
        assert_eq!(json!(p.zone.def().urban), want["urban"], "{id:?}");

        for (i, &kind) in Building::ALL.iter().enumerate() {
            let what = (id, kind);
            let built = rules::can_build(&COUNTRY, &poor, id, kind);
            check(built, &want["poor"][i], &what);
            let built = rules::can_build(&COUNTRY, &rich, id, kind);
            check(built, &want["rich"][i], &what);
        }
    }
}

#[test]
fn suppliers_connect_the_same() {
    let company = company();
    let mut sources = vec![
        Source::Port,
        Source::Firm(firm("n_cap_agro")),
        Source::Firm(firm("n_prom_base")),
        Source::Firm(firm("n_cap_style")),
        Source::Unit(at(9, 1)),
    ];
    let units = company.buildings.iter().flat_map(|b| b.units());
    sources.extend(units.map(|(at, _)| Source::Unit(at)));
    for row in rows("sources") {
        let to = at(int(&row[0]), int(&row[1]) as u8);
        assert_eq!(list(&row[2]).len(), sources.len());
        for (&from, want) in sources.iter().zip(list(&row[2])) {
            let got = rules::source_allowed(&COUNTRY, &company, to, from);
            check(got, want, &(to, from));
        }
    }
}

#[test]
fn extra_products_match() {
    for row in rows("extra") {
        let kind = UnitKind::from_key(text(&row[0])).unwrap();
        let main = (!row[1].is_null()).then(|| product(&row[1]));
        let mut unit = unit(kind, main, &[]);
        unit.extra = list(&row[2]).iter().map(product).collect();
        let building = row[3].as_str().map(|b| Building::from_key(b).unwrap());
        for (&product, want) in Product::ALL.iter().zip(list(&row[4])) {
            let got = rules::extra_allowed(&COUNTRY, &unit, product, None, building);
            check(got, want, &(kind, main, product));
        }
    }
}

#[test]
fn materials_match() {
    let company = company();
    for row in rows("materials") {
        let kind = Property::from_key(text(&row[0])).unwrap();
        let (city, floors) = (city(&row[1]), int(&row[2]));
        let plan = rules::materials_plan(&COUNTRY, &company, kind, city, floors);
        assert_eq!(plan.cost, num(&row[3]), "{row}");
        assert_eq!(plan.note(), text(&row[4]), "{row}");
        assert_eq!(plan.materials.len(), list(&row[5]).len(), "{row}");
        for want in list(&row[5]) {
            let product = product(&want[0]);
            let m = plan.materials.iter().find(|m| m.product == product);
            let m = m.unwrap();
            let got = [m.need, m.own, m.buy, m.cost];
            assert_eq!(got.as_slice(), nums(&json!(list(want)[1..])), "{row}");
            assert_eq!(m.takes.iter().map(|(_, n)| n).sum::<f64>(), m.own);
        }
    }
}

#[test]
fn property_values_match() {
    for row in rows("property") {
        let property = Property::from_key(text(&row[0])).unwrap();
        let mut kinds = Building::ALL.iter().copied();
        let kind = kinds.find(|b| b.def().property == Some(property)).unwrap();
        let (floors, occupied, rent) = (int(&row[1]), num(&row[2]), num(&row[3]));
        assert_eq!(rules::property_space(property, floors), int(&row[4]));
        let value = rules::property_value(kind, floors, occupied, rent);
        assert_eq!(value, num(&row[5]), "{row}");
    }
    for row in rows("acceptance") {
        let got = rules::rent_acceptance(num(&row[0]), 100.0);
        assert_eq!(got, num(&row[1]), "{row}");
    }
}

#[test]
fn hauliers_match() {
    for (id, want) in COUNTRY.city_ids().zip(rows("carriers")) {
        let city = COUNTRY.city(id);
        let got = city.hauliers.iter().map(|h| {
            let Fare::Share(price) = h.haulier.fare else {
                panic!("карго-компания без цены")
            };
            let kind = h.haulier.kind.key();
            json!([h.name.ru(), kind, h.haulier.speed as u32, price])
        });
        let got = got.collect::<Value>();
        assert_eq!(list(&got).len(), list(want).len(), "{}", city.key);
        for (got, want) in list(&got).iter().zip(list(want)) {
            assert_eq!(got[0], want[0]);
            assert_eq!(got[1], want[1]);
            assert_eq!(num(&got[2]), num(&want[2]), "{want}");
            assert_eq!(num(&got[3]), num(&want[3]), "{want}");
        }
        let wage = num(&rows("cityMath")[id.index()][1]);
        assert_eq!(rules::base_wage(city), wage, "{}", city.key);
    }

    let company = company();
    for (id, want) in COUNTRY.city_ids().zip(rows("own")) {
        let own: Vec<_> = rules::own_hauliers(&COUNTRY, &company, id).collect();
        assert_eq!(own.len(), list(want).len(), "{id:?}");
        for (haulier, want) in own.iter().zip(list(want)) {
            let HaulierId::Own(unit) = haulier.id else {
                panic!("чужой автопарк")
            };
            let key = format!("own:{}:{}", unit.building.0, unit.slot + 1);
            assert_eq!(key, text(&want[0]));
            let name = rules::haulier_name(&COUNTRY, &company, haulier.id);
            assert_eq!(name.map(|n| n.ru()).as_deref(), want[1].as_str());
            assert_eq!(haulier.kind.key(), text(&want[2]));
            assert_eq!(haulier.speed, num(&want[3]));
            assert_eq!(haulier.fare, Fare::Own);
        }
    }
}

pub fn hired(per_km: f64, per_kg: f64) -> Haulier {
    Haulier {
        id: HaulierId::Hired {
            owner: CompanyId(999),
            unit: at(5, 1),
        },
        kind: Carrier::Truck,
        speed: 600.0,
        fare: Fare::Tariff { per_km, per_kg },
        city: CityId(2),
    }
}

#[test]
fn trips_cost_and_last_the_same() {
    for row in rows("trips") {
        let (a, b) = (city(&row[0]), city(&row[1]));
        let haulier = &COUNTRY.city(a).hauliers[int(&row[2]) as usize - 1].haulier;
        assert_eq!(rules::km(&COUNTRY, a, b), num(&row[3]), "{row}");
        for (mul, want) in [(1.0, &row[4]), (1.3, &row[5])] {
            let days = rules::travel_days(&COUNTRY, a, b, haulier, mul);
            assert_eq!(days, int(want), "{row}");
        }
        let cost = rules::transport_cost(&COUNTRY, Product::Car, a, b);
        assert_eq!(cost, num(&row[6]), "{row}");
        let cost = rules::trip_cost(&COUNTRY, haulier, Product::Steel, 250.0, a, b);
        assert_eq!(cost, num(&row[7]), "{row}");
    }
    let hired = hired(1.3, 0.013);
    for row in rows("hire") {
        let (product, n) = (product(&row[0]), num(&row[1]));
        let (a, b) = (city(&row[2]), city(&row[3]));
        let cost = rules::trip_cost(&COUNTRY, &hired, product, n, a, b);
        assert_eq!(cost, num(&row[4]), "{row}");
    }
}
