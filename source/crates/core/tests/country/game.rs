//! Проверки карты и правил, перенесённые из `Tests.lua`.

use std::collections::HashSet;

use di_core::config::MATERIAL_MARKUP;
use di_core::country::{CELL, CITY_SPACING, Decor, Haulier, HaulierId};
use di_core::rules::{self, Refusal};
use di_core::templates::{TEMPLATES, TemplateGoods};
use di_core::{
    Building, Carrier, City, CityId, Company, CompanyStage, DepositId, PlotId, Product, Property,
    Source, UnitKind, Wood, Zone,
};

use crate::rules::{at, building, hired, stocked, unit};
use crate::{COUNTRY, firm};

const CAPITAL: CityId = CityId(0);
const RIVER: CityId = CityId(2);

fn all_plots() -> impl Iterator<Item = di_core::Site<'static>> {
    let ids = (0..COUNTRY.plot_count()).map(PlotId);
    ids.map(|id| COUNTRY.site(id).unwrap())
}

/// Первая свободная клетка района без застройки.
fn plot_of(city: CityId, zone: Zone) -> PlotId {
    empty_plot(city, zone, false)
}

/// В лесу и холмах у всех клеток есть деревья и скалы.
fn empty_plot(city: CityId, zone: Zone, decor: bool) -> PlotId {
    let first = COUNTRY.city(city).first_plot.0;
    let plots = COUNTRY.plots(city).iter().zip(first..);
    let mut free = plots.filter(|(p, _)| {
        let empty = !p.water && p.firm.is_none() && p.deposit.is_none();
        p.zone == zone && empty && (decor || p.decor.is_none())
    });
    PlotId(free.next().unwrap().1)
}

fn deposit(key: &str) -> (DepositId, PlotId) {
    let i = COUNTRY.deposits.iter().position(|d| d.key == key);
    let id = DepositId(i.unwrap() as u16);
    (id, COUNTRY.deposit_plot(id).unwrap())
}

fn can_build(company: &Company, plot: PlotId, kind: Building) -> bool {
    rules::can_build(&COUNTRY, company, plot, kind).is_ok()
}

fn allowed(unit: UnitKind, product: Product, plot: Option<PlotId>, in_: Option<Building>) -> bool {
    rules::product_allowed(&COUNTRY, unit, product, plot, in_)
}

/// Во всех городах, а не выборочно, как в исходной игре.
#[test]
fn firms_stand_on_their_own_plots() {
    let mut taken = HashSet::new();
    for (i, firm) in COUNTRY.firms.iter().enumerate() {
        let id = di_core::FirmId(i as u16);
        let plot = COUNTRY.firm_plot(id);
        let site = COUNTRY.site(plot).unwrap();
        assert_eq!(COUNTRY.city_of(plot), Some(firm.city), "{}", firm.key);
        assert!(!site.plot.water, "{}", firm.key);
        assert_eq!(site.plot.firm, Some(id), "{}", firm.key);
        assert!(site.plot.zone == firm.zone || firm.city.0 >= 4);
        assert!(taken.insert(plot), "две фирмы на участке {plot:?}");
    }
    for (i, deposit) in COUNTRY.deposits.iter().enumerate() {
        let id = DepositId(i as u16);
        let Some(plot) = COUNTRY.deposit_plot(id) else {
            continue;
        };
        let site = COUNTRY.site(plot).unwrap();
        assert_eq!(COUNTRY.city_of(plot), Some(deposit.city));
        assert!(!site.plot.water && site.plot.deposit == Some(id));
    }
    assert!(all_plots().all(|s| s.plot.price > 0.0));
}

#[test]
fn prices_and_demand_differ_between_cities() {
    let price = |city, zone| COUNTRY.site(plot_of(city, zone)).unwrap().plot.price;
    assert!(price(CAPITAL, Zone::Center) > price(CAPITAL, Zone::Industrial));
    assert!(price(CAPITAL, Zone::Center) > price(RIVER, Zone::Center));
    let demand = |city: CityId, product| {
        let city = COUNTRY.city(city);
        city.demand(product, city.population, 1.0)
    };
    assert!(demand(CAPITAL, Product::Bread) > demand(RIVER, Product::Bread));
    let each = |id: CityId| demand(id, Product::Tools) / COUNTRY.city(id).population;
    assert!(
        each(CityId(1)) > each(CAPITAL),
        "Промград любит инструменты"
    );
    let cost = |to| rules::transport_cost(&COUNTRY, Product::Wheat, CAPITAL, to);
    assert!(cost(CAPITAL) == 0.0 && cost(CityId(1)) > 0.0);

    let tower = all_plots().find(|s| s.plot.decor == Some(Decor::Tower));
    let tower = tower.unwrap().plot;
    assert!(tower.price > tower.land, "застроенная клетка дороже");
}

#[test]
fn world_coordinates_lead_back_to_the_plot() {
    for id in COUNTRY.city_ids() {
        let city = COUNTRY.city(id);
        for plot in (city.first_plot.0..city.first_plot.0 + city.plot_count()).map(PlotId) {
            let (x, z) = city.plot_center(plot);
            let (x, z) = (city.origin_x + x, city.origin_z + z);
            assert_eq!(COUNTRY.plot_at(x, z), Some(plot));
        }
        assert_eq!(COUNTRY.city_at(city.origin_x, city.origin_z), Some(id));
    }
    let capital = COUNTRY.city(CAPITAL);
    let between = capital.origin_x + CITY_SPACING / 2.0;
    assert_eq!(COUNTRY.plot_at(between, capital.origin_z), None);
}

#[test]
fn country_has_200_cities_apart() {
    let cities = &COUNTRY.cities;
    assert_eq!(cities.len(), 200);
    assert_eq!(cities[3].first_plot.0 + cities[3].plot_count(), 7668);
    let names: HashSet<_> = cities.iter().map(|c| c.name.ru()).collect();
    assert_eq!(names.len(), cities.len(), "имена городов повторяются");
    assert!(cities.iter().filter(|c| c.port).count() >= 3);
    let mut next = 0;
    for (id, city) in COUNTRY.city_ids().zip(cities) {
        assert_eq!(city.first_plot.0, next, "клетки подряд");
        next += city.plot_count();
        assert!(city.population > 0.0 && city.wealth > 0.0 && city.land_base > 0.0);
        assert!(city.districts.len() >= 3, "{}", city.name);
        assert!(!city.firms.is_empty(), "{}", city.name);
        assert!(COUNTRY.city(COUNTRY.nearest_port(id)).port);
        for other in COUNTRY.city_ids().skip(id.index() + 1) {
            let far = COUNTRY.distance(id, other) >= 400.0;
            assert!(far || other.0 < 4, "слишком близко: {id:?} и {other:?}");
        }
    }
}

#[test]
fn templates_fit_their_buildings() {
    for template in TEMPLATES {
        let mut slots = HashSet::new();
        for unit in template.units {
            let product = match unit.goods {
                TemplateGoods::Goods(product) => product,
                TemplateGoods::Deposit if template.building == Building::OilWell => Product::Crude,
                TemplateGoods::Deposit => Product::Iron,
                TemplateGoods::QuarryBest => Product::Clay,
                TemplateGoods::Study(_) => {
                    assert_eq!(unit.kind, UnitKind::Research, "{}", template.key);
                    assert!(slots.insert(unit.slot));
                    continue;
                }
            };
            let fits = allowed(unit.kind, product, None, Some(template.building));
            assert!(fits, "{}: {product:?}", template.key);
            assert!(slots.insert(unit.slot), "{}: слот дважды", template.key);
        }
        let mut sources = template.units.iter().flat_map(|u| u.sources);
        assert!(sources.all(|s| slots.contains(s)), "{}", template.key);
    }
}

#[test]
fn crops_depend_on_the_place() {
    let dry = all_plots().filter(|s| !s.plot.water);
    let yields: Vec<_> = dry
        .map(|s| rules::crop_yield(Product::Wheat, s.plot))
        .collect();
    assert!(yields.iter().all(|y| (0.01..=1.2).contains(y)));
    assert!(yields.iter().any(|y| *y > 1.0) && yields.iter().any(|y| *y < 0.6));

    let crops = UnitKind::Crop.def().products.unwrap();
    let cities = (0..6).map(CityId).flat_map(|id| COUNTRY.plots(id).iter());
    let fields: Vec<_> = cities
        .filter(|p| p.zone == Zone::Farmland && !p.water)
        .collect();
    let picky = fields
        .iter()
        .filter(|p| crops.iter().any(|c| !rules::crop_suitable(*c, p)));
    assert!(
        picky.count() * 2 > fields.len(),
        "на полях растёт всё подряд"
    );
    let farm = plot_of(CAPITAL, Zone::Farmland);
    assert!(!allowed(UnitKind::Crop, Product::Coffee, Some(farm), None));
    assert!(allowed(UnitKind::Crop, Product::Wheat, Some(farm), None));
    assert!(Wood::ALL[3].def().bonus > Wood::ALL[0].def().bonus);
}

#[test]
fn buildings_need_the_right_place() {
    let mut company = Company::new(CompanyStage::Sole);
    let shop = plot_of(CAPITAL, Zone::Center);
    let farm = plot_of(CAPITAL, Zone::Farmland);
    let find = |f: fn(&di_core::country::Plot) -> bool| all_plots().find(|s| f(s.plot)).unwrap().id;
    assert!(
        can_build(&company, shop, Building::Farm),
        "строить можно везде"
    );
    assert!(can_build(&company, shop, Building::Store));
    assert!(!can_build(&company, shop, Building::Mine));
    assert!(!can_build(&company, shop, Building::Forestry));
    assert!(!can_build(&company, shop, Building::Quarry));
    assert!(can_build(&company, farm, Building::Quarry));
    let forest = empty_plot(CAPITAL, Zone::Forest, true);
    assert!(can_build(&company, forest, Building::Forestry));
    assert!(!can_build(&company, find(|p| p.water), Building::Store));
    let tower = find(|p| p.decor == Some(Decor::Tower));
    assert!(can_build(&company, tower, Building::Store));
    let bakery = COUNTRY.firm_plot(firm("n_cap_bread"));
    assert!(!can_build(&company, bakery, Building::Store));

    let (hidden, place) = deposit("h1");
    assert!(!can_build(&company, place, Building::Mine));
    company.discovered.push(hidden);
    assert!(can_build(&company, place, Building::Mine));
    let mines = |product, plot| allowed(UnitKind::Mining, product, Some(plot), None);
    assert!(mines(Product::Gold, place) && !mines(Product::Iron, place));
    let (_, copper) = deposit("d8");
    assert!(mines(Product::CopperOre, copper) && !mines(Product::Iron, copper));
    let (_, oil) = deposit("o1");
    assert!(mines(Product::Crude, oil));
    assert!(can_build(&company, oil, Building::OilWell));
    assert!(!can_build(&company, oil, Building::Mine));
    assert!(!can_build(&company, copper, Building::OilWell));

    assert!(!can_build(&company, shop, Building::Bank));
    company.stage = CompanyStage::Limited;
    assert!(can_build(&company, shop, Building::Bank));

    // занятый своим зданием участок; снятое на хранение здание места не занимает
    company.buildings = vec![building(1, Building::Store, shop.0 + 1, &[])];
    let again = rules::can_build(&COUNTRY, &company, shop, Building::Store);
    assert_eq!(again, Err(Refusal::AlreadyYours));
    company.buildings[0].stored = true;
    assert!(can_build(&company, shop, Building::Store));
    let nowhere = PlotId(COUNTRY.plot_count());
    let nowhere = rules::can_build(&COUNTRY, &company, nowhere, Building::Store);
    assert_eq!(nowhere, Err(Refusal::NoSuchPlot));
}

#[test]
fn plants_and_shops_keep_to_their_products() {
    use Building::{Dairy, Factory, Pharmacy, Store};
    let makes = |product, plant| allowed(UnitKind::Manufacture, product, None, Some(plant));
    assert!(makes(Product::Cheese, Dairy) && !makes(Product::Cheese, Factory));
    assert!(makes(Product::Bread, Factory) && !makes(Product::Bread, Dairy));
    let sells = |product, shop| allowed(UnitKind::Retail, product, None, Some(shop));
    assert!(sells(Product::Drugs, Pharmacy) && !sells(Product::Drugs, Store));
    assert!(!sells(Product::Bread, Pharmacy));
    let drives = |product| allowed(UnitKind::Fleet, product, None, None);
    assert!(drives(Product::Van) && !drives(Product::Car));

    let mut shelf = unit(UnitKind::Retail, Some(Product::Bread), &[]);
    shelf.extra = vec![Product::Milk];
    let plot = Some(plot_of(CAPITAL, Zone::Center));
    let extra = |product| rules::extra_allowed(&COUNTRY, &shelf, product, plot, Some(Store));
    assert_eq!(extra(Product::Pasta), Ok(()));
    assert_eq!(extra(Product::TShirt), Err(Refusal::OtherCategory));
    assert_eq!(extra(Product::Milk), Err(Refusal::ProductRepeated));

    let hill = empty_plot(CityId(1), Zone::Hills, true);
    let farm = plot_of(CAPITAL, Zone::Farmland);
    let digs = |product, plot| allowed(UnitKind::Quarrying, product, Some(plot), None);
    assert!(digs(Product::Limestone, hill) && !digs(Product::Limestone, farm));
    assert!(digs(Product::Clay, farm));
}

#[test]
fn units_take_goods_from_the_right_places() {
    use Product::{Bread, Flour, Wheat};
    use UnitKind::{Crop, Manufacture, Purchase, Retail};
    let from = |b, s| Source::Unit(at(b, s));
    let mut company = Company::new(CompanyStage::Sole);
    company.buildings = vec![
        building(1, Building::Farm, 1, &[(1, unit(Crop, Some(Wheat), &[]))]),
        building(
            2,
            Building::Factory,
            2,
            &[
                (1, unit(Purchase, Some(Wheat), &[from(1, 1)])),
                (2, unit(Manufacture, Some(Flour), &[from(2, 1)])),
            ],
        ),
        building(
            3,
            Building::Store,
            3,
            &[
                (1, unit(Purchase, Some(Bread), &[])),
                (2, unit(Retail, Some(Bread), &[from(3, 1)])),
            ],
        ),
    ];
    let ok = |to, from| rules::source_allowed(&COUNTRY, &company, to, from).is_ok();
    assert!(!ok(at(2, 2), Source::Port), "импорт только для закупки");
    assert!(!ok(at(3, 2), from(1, 1)), "торговый зал — внутри здания");
    assert!(ok(at(2, 1), Source::Firm(firm("n_cap_agro"))));
    assert!(!ok(at(2, 1), Source::Firm(firm("n_cap_style"))));
    let missing = Source::Firm(di_core::FirmId(u16::MAX));
    assert!(!ok(at(2, 1), missing), "несуществующая фирма");
    let no_slot = di_core::UnitRef {
        slot: 200,
        ..at(2, 1)
    };
    assert!(!ok(no_slot, Source::Port), "места 200 в здании нет");
}

#[test]
fn rent_and_neighbours() {
    let rent = |kind, city, zone| {
        let site = COUNTRY.site(plot_of(city, zone)).unwrap();
        rules::market_rent(kind, &site)
    };
    let office = |zone| rent(Property::Office, CAPITAL, zone);
    assert!(office(Zone::Center) > office(Zone::Industrial));
    let home = |city| rent(Property::Housing, city, Zone::Residential);
    assert!(home(CAPITAL) > home(RIVER));

    let near = |a, b, r| rules::near(&COUNTRY, a, b, r);
    let farm = plot_of(CAPITAL, Zone::Farmland);
    assert!(near(farm, farm, 1));
    let (here, there) = (CAPITAL, RIVER);
    let far = plot_of(there, Zone::Center);
    assert!(!near(plot_of(here, Zone::Center), far, 50));
    let city = COUNTRY.city(CAPITAL);
    let (a, b) = (city.plot_at(10, 10), city.plot_at(12, 9));
    assert!(near(a, b, 2) && !near(a, b, 1));
    // последняя клетка ряда и первая следующего идут подряд, но не соседи
    assert!(!near(city.plot_at(city.size - 1, 0), city.plot_at(0, 1), 1));
}

#[test]
fn own_materials_go_first() {
    let plot = plot_of(CAPITAL, Zone::Industrial);
    let brick = [(Product::Brick, 1000.0)];
    let yard = stocked(unit(UnitKind::Sales, Some(Product::Brick), &[]), &brick);
    let mut company = Company::new(CompanyStage::Sole);
    company.buildings = vec![building(1, Building::Factory, plot.0 + 1, &[(1, yard)])];
    let plan = |company: &Company, city| {
        rules::materials_plan(&COUNTRY, company, Property::Housing, city, 1)
    };
    let bricks = |plan: &rules::MaterialsPlan| {
        let brick = plan.materials.iter().find(|m| m.product == Product::Brick);
        brick.map(|m| (m.own, m.buy)).unwrap()
    };
    let own = plan(&company, CAPITAL);
    assert_eq!(bricks(&own), (1000.0, 2000.0));
    let bought = plan(&Company::new(CompanyStage::Sole), CAPITAL);
    let price = |n: f64| (n * 4.0 * MATERIAL_MARKUP).ceil();
    assert_eq!(bought.cost - own.cost, price(3000.0) - price(2000.0));
    let elsewhere = plan(&company, RIVER);
    assert_eq!(bricks(&elsewhere).0, 0.0, "склад в другом городе");
    own.consume(&mut company);
    let left = company.unit(at(1, 1)).unwrap().stock.amount(Product::Brick);
    assert_eq!(left, 0.0);
}

#[test]
fn hauliers_carry_between_cities() {
    let local = &COUNTRY.city(CAPITAL).hauliers;
    let of = |kind| {
        let found = local.iter().find(|h| h.haulier.kind == kind);
        found.unwrap().haulier
    };
    let (plane, truck) = (of(Carrier::Plane), of(Carrier::Truck));
    let days = |h, mul| rules::travel_days(&COUNTRY, CAPITAL, RIVER, h, mul);
    assert!(days(&plane, 1.0) < days(&truck, 1.0));
    assert!(days(&truck, 1.5) <= days(&truck, 1.0) && days(&plane, 1.0) >= 1);
    assert!(rules::warehouse_mul(100.0) == 1.5 && rules::warehouse_mul(0.0) == 1.0);
    assert!(COUNTRY.cities.iter().all(|c| c.hauliers.len() >= 3));

    let mut company = Company::new(CompanyStage::Sole);
    let fleet = unit(UnitKind::Fleet, Some(Product::Truck), &[]);
    let place = plot_of(RIVER, Zone::Industrial);
    company.buildings = vec![building(3, Building::Logistics, place.0 + 1, &[(1, fleet)])];
    let hired = hired(1.0, 0.01);
    let offers = [hired];
    let choose = |id, city| rules::haulier_for(&COUNTRY, &company, &offers, id, city);
    let own = HaulierId::Own(at(3, 1));
    assert_eq!(choose(Some(own), RIVER).id, own);
    let usual = COUNTRY.city(CAPITAL).hauliers[0].haulier;
    assert_eq!(choose(Some(own), CAPITAL), usual, "автопарк чужого города");
    assert_eq!(choose(None, CAPITAL), usual);
    assert_eq!(choose(Some(plane.id), CAPITAL), plane);
    assert_eq!(choose(Some(hired.id), RIVER), hired);
    let cost = |h: &Haulier, n| rules::trip_cost(&COUNTRY, h, Product::Wheat, n, RIVER, CAPITAL);
    assert_eq!(cost(&choose(Some(own), RIVER), 250.0), 0.0);
    // км × две машины + кг
    let km = rules::km(&COUNTRY, RIVER, CAPITAL);
    assert_eq!(cost(&hired, 250.0), km * 2.0 + 250.0 * 100.0 * 0.01);
}

/// Магистрали всех 200 городов: по линии сетки, непрерывны, мосты только через узкую воду.
#[test]
fn highways_run_in_all_cities() {
    let on_line = |v: f64, city: &City| {
        let line = (v + city.half()) / CELL;
        let inside = (1.0..=f64::from(city.size) - 1.0).contains(&line);
        (line - line.round()).abs() < 1e-6 && inside
    };
    for id in COUNTRY.city_ids() {
        let city = COUNTRY.city(id);
        let name = &city.name;
        assert!(on_line(city.highway(), city), "{name}: магистраль");
        let (x, z) = city.crossroads();
        assert!(on_line(x, city) && on_line(z, city), "{name}: перекрёсток");

        let roads = COUNTRY.highways(id);
        assert!(!roads.runs.is_empty(), "{name}: нет магистралей");
        for pair in roads.runs.windows(2) {
            let gap = pair[0].axis != pair[1].axis || pair[0].cells.end < pair[1].cells.start;
            assert!(gap, "{name}: куски не разделены");
        }
        let plots = COUNTRY.plots(id);
        let mid = city.mid();
        for run in &roads.runs {
            assert!(!run.cells.is_empty() && run.cells.end <= city.size);
            for i in run.cells.clone() {
                let wet = [mid - 1, mid].iter().all(|&side| {
                    let (col, row) = match run.axis {
                        di_core::country::Axis::X => (i, side),
                        di_core::country::Axis::Z => (side, i),
                    };
                    plots[(row * city.size + col) as usize].water
                });
                let bridge = roads.bridges.contains(&(run.axis, i));
                assert_eq!(wet, bridge, "{name}: вода без моста или мост на суше");
            }
        }
        for (axis, i) in &roads.bridges {
            let mut runs = roads.runs.iter().filter(|r| r.axis == *axis);
            assert!(runs.any(|r| r.cells.contains(i)), "{name}: мост без дороги");
        }
    }
}
