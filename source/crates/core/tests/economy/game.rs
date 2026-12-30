//! Экономические проверки исходной игры (`Tests.lua`).

use di_core::Phrase;
use di_core::company::{Lot, OwnedBuilding};
use di_core::country::{DepositId, Haulier, HaulierId, SEED};
use di_core::economy::{Cities, MAX_REGION, News, Scope, World, drift, firm_by_key};
use di_core::random::Random;
use di_core::{
    Building, BuildingId, CityId, Company, CompanyId, CompanyStage, Line, PlotId, Product,
    Property, Source, Stat, Unit, UnitKind, UnitRef, Zone, rules,
};

use crate::{COUNTRY, pool};

const CAPITAL: CityId = CityId(0);
const RIVER: CityId = CityId(2);

fn free(id: PlotId) -> bool {
    let plot = COUNTRY.site(id).unwrap().plot;
    !plot.water && plot.firm.is_none() && plot.deposit.is_none()
}

/// Первая свободная клетка района.
fn plot_of(city: CityId, zone: Zone) -> PlotId {
    let first = COUNTRY.city(city).first_plot.0;
    let ids = (first..first + COUNTRY.city(city).plot_count()).map(PlotId);
    let found = ids.into_iter().find(|&id| {
        let plot = COUNTRY.site(id).unwrap().plot;
        // в холмах и лесу застройка — скалы и деревья
        let built = plot.decor.is_some() && zone.def().urban;
        plot.zone == zone && free(id) && !built
    });
    found.unwrap_or_else(|| panic!("нет клетки {} в городе {}", zone.key(), city.0))
}

fn neighbor(plot: PlotId) -> PlotId {
    let site = COUNTRY.site(plot).unwrap();
    site.city.neighbors(plot, 1).find(|&id| free(id)).unwrap()
}

/// Отдел с полным штатом.
fn unit(kind: UnitKind, product: Product, sources: &[Source]) -> Unit {
    let mut unit = Unit::new(kind, Some(product));
    unit.staff = f64::from(kind.workers(1));
    unit.sources = sources.to_vec();
    unit
}

fn stock(unit: &mut Unit, product: Product, amount: f64, quality: f64) {
    let generation = None;
    *unit.stock.entry(product) = Lot {
        amount,
        quality,
        generation,
    };
}

fn building(id: u32, kind: Building, plot: PlotId, units: Vec<Unit>) -> OwnedBuilding {
    let mut building = OwnedBuilding::new(BuildingId(id), kind, plot);
    for (slot, unit) in building.units.iter_mut().zip(units) {
        *slot = Some(unit);
    }
    building
}

fn estate(id: u32, kind: Property, plot: PlotId, floors: u32, rent: f64) -> OwnedBuilding {
    let all = Building::ALL.iter();
    let house = all.copied().find(|b| b.def().property == Some(kind));
    let mut building = OwnedBuilding::new(BuildingId(id), house.unwrap(), plot);
    building.floors = floors;
    building.rent = (rules::market_rent(kind, &COUNTRY.site(plot).unwrap()) * rent).floor();
    building
}

fn at(building: u32, slot: u8) -> UnitRef {
    UnitRef {
        building: BuildingId(building),
        slot: slot - 1,
    }
}

fn from(building: u32, slot: u8) -> Source {
    Source::Unit(at(building, slot))
}

fn world(buildings: Vec<OwnedBuilding>) -> World {
    let mut company = Company::new(CompanyStage::Sole);
    company.cash = 1e6;
    company.buildings = buildings;
    let mut world = World::new(&COUNTRY, SEED);
    world.companies = vec![company];
    world
}

fn live(world: &mut World, days: u32) {
    let pool = pool(2);
    for _ in 0..days {
        world.run_day(&COUNTRY, &pool);
    }
}

fn got(world: &World, building: u32, slot: u8) -> &Unit {
    world.companies[0].unit(at(building, slot)).unwrap()
}

fn people(cities: &Cities) -> f64 {
    cities.list.iter().map(|s| s.population).sum()
}

#[test]
fn bread_chain_sells_in_ten_days() {
    use Product::{Bread, Flour, Wheat};
    let mut shop = unit(UnitKind::Retail, Bread, &[from(3, 1)]);
    shop.prices = vec![(Bread, 18.0)];
    let mut world = world(vec![
        building(
            1,
            Building::Farm,
            plot_of(CAPITAL, Zone::Farmland),
            vec![unit(UnitKind::Crop, Wheat, &[])],
        ),
        building(
            2,
            Building::Factory,
            plot_of(CAPITAL, Zone::Industrial),
            vec![
                unit(UnitKind::Purchase, Wheat, &[from(1, 1)]),
                unit(UnitKind::Manufacture, Flour, &[from(2, 1)]),
                unit(UnitKind::Manufacture, Bread, &[from(2, 2)]),
            ],
        ),
        building(
            3,
            Building::Store,
            plot_of(CAPITAL, Zone::Center),
            vec![unit(UnitKind::Purchase, Bread, &[from(2, 3)]), shop],
        ),
    ]);
    live(&mut world, 10);
    assert!(got(&world, 3, 2).report.sold > 0.0);
    let turnover = world.companies[0].turnover;
    assert!(turnover.revenue > 0.0 && turnover.cost > 0.0);

    // ручная работа добавляет товар, сильный персонаж делает больше
    let weak = world.work(&COUNTRY, CompanyId(0), at(1, 1), 1.0).unwrap();
    world.companies[0].stats.set(Stat::Strength, 10);
    let before = got(&world, 1, 1).stock.amount(Wheat);
    let strong = world.work(&COUNTRY, CompanyId(0), at(1, 1), 1.0).unwrap();
    assert!(strong.amount > weak.amount && weak.amount > 0.0);
    assert_eq!(
        got(&world, 1, 1).stock.amount(Wheat),
        before + strong.amount
    );
    assert_eq!(world.work(&COUNTRY, CompanyId(0), at(1, 2), 1.0), None);
}

#[test]
fn purchase_from_another_city_pays_for_delivery() {
    let firm = firm_by_key(&COUNTRY, "n_port_agro").unwrap();
    let buy = unit(UnitKind::Purchase, Product::Wheat, &[Source::Firm(firm)]);
    let plot = plot_of(CAPITAL, Zone::Industrial);
    let mut world = world(vec![building(1, Building::Factory, plot, vec![buy])]);
    let offer = world.firms.offers_of(firm)[0].clone();
    live(&mut world, 1);
    let coming = world.companies[0].in_transit(at(1, 1), Product::Wheat);
    assert!(coming > 0.0);
    let left = world.firms.offers_of(firm)[0].stock;
    assert_eq!(left, offer.stock + offer.per_day - coming);
    let port = COUNTRY.firm(firm).city;
    let delivery = rules::transport_cost(&COUNTRY, Product::Wheat, port, CAPITAL);
    let paid = coming * (offer.price.now + delivery);
    assert!(world.companies[0].turnover.cost >= paid * 0.9);
}

#[test]
fn mine_stops_when_the_deposit_is_empty() {
    let deposits = (0..).map(DepositId).zip(&COUNTRY.deposits);
    let (iron, _) = deposits
        .into_iter()
        .find(|(_, d)| d.resource == Product::Iron && !d.hidden)
        .unwrap();
    let plot = COUNTRY.deposit_plot(iron).unwrap();
    let mine = vec![unit(UnitKind::Mining, Product::Iron, &[])];
    let mut mine = building(1, Building::Mine, plot, mine);
    mine.reserve = 100.0;
    let mut world = world(vec![mine]);
    live(&mut world, 3);
    assert_eq!(world.companies[0].buildings[0].reserve, 0.0);
    assert_eq!(got(&world, 1, 1).stock.amount(Product::Iron), 100.0);
}

#[test]
fn quarry_digs_limestone_in_the_hills() {
    let pit = vec![unit(UnitKind::Quarrying, Product::Limestone, &[])];
    let hills = plot_of(CityId(1), Zone::Hills);
    let mut world = world(vec![building(1, Building::Quarry, hills, pit)]);
    live(&mut world, 1);
    assert!(got(&world, 1, 1).stock.amount(Product::Limestone) > 0.0);
}

#[test]
fn homes_fill_up_unless_the_rent_is_too_high() {
    let home = estate(
        1,
        Property::Housing,
        plot_of(CAPITAL, Zone::Residential),
        2,
        1.0,
    );
    // маленький город: 12 этажей целиком не заселить
    let big = estate(
        2,
        Property::Housing,
        plot_of(RIVER, Zone::Residential),
        12,
        0.7,
    );
    let mut world = world(vec![home, big]);
    live(&mut world, 60);
    let company = &mut world.companies[0];
    let home = &company.buildings[0];
    assert!(home.occupied > 0.0 && home.occupied <= 24.0);
    assert!((home.occupied - home.estate.target).abs() < 0.5);
    assert!(home.estate.income > 0.0);
    assert!(company.months.last().unwrap().turnover.revenue > 0.0);
    let pool = COUNTRY.city(RIVER).population * Property::Housing.def().pool;
    let target = company.buildings[1].estate.target;
    assert!(
        target < 144.0 && target <= pool * 1.01,
        "{target} из {pool}"
    );
    let invested = home.kind.invested(2) * 0.5;
    assert!(rules::property_value(home.kind, 2, home.occupied, home.rent) >= invested);

    company.buildings[0].rent *= 2.0;
    live(&mut world, 1);
    assert_eq!(world.companies[0].buildings[0].estate.target, 0.0);
}

#[test]
fn mall_brings_customers_to_the_shop_nearby() {
    let sold = |with_mall: bool| {
        let plot = plot_of(CAPITAL, Zone::Center);
        let mut shop = unit(UnitKind::Retail, Product::Bread, &[]);
        shop.prices = vec![(Product::Bread, 200.0)];
        stock(&mut shop, Product::Bread, 100_000.0, 50.0);
        let mut list = vec![building(1, Building::Store, plot, vec![shop])];
        if with_mall {
            list.push(estate(2, Property::Mall, neighbor(plot), 1, 1.0));
        }
        let mut world = world(list);
        live(&mut world, 1);
        got(&world, 1, 1).report.sold
    };
    let (plain, with_mall) = (sold(false), sold(true));
    assert!(with_mall > plain && plain > 0.0, "{plain} → {with_mall}");
}

#[test]
fn several_products_have_their_own_prices_and_sales() {
    use Product::{Bread, Milk};
    let mut shop = unit(UnitKind::Retail, Bread, &[]);
    shop.extra = vec![Milk];
    shop.prices = vec![(Bread, 18.0), (Milk, 6.0)];
    stock(&mut shop, Bread, 50_000.0, 50.0);
    stock(&mut shop, Milk, 50_000.0, 50.0);
    let mut buy = unit(UnitKind::Purchase, Bread, &[Source::Port]);
    buy.extra = vec![Milk];
    let plot = plot_of(CAPITAL, Zone::Center);
    let mut world = world(vec![building(1, Building::Store, plot, vec![shop, buy])]);
    live(&mut world, 1);
    let report = &got(&world, 1, 1).report;
    let [bread, milk] = report.sales[..] else {
        panic!("продаж: {:?}", report.sales)
    };
    assert!(bread.sold > 0.0 && milk.sold > 0.0);
    assert_eq!(report.sold, bread.sold + milk.sold);
    let revenue = world.companies[0].turnover.revenue;
    assert_eq!(revenue, bread.sold * 18.0 + milk.sold * 6.0);
    let stock = &got(&world, 1, 2).stock;
    assert!(stock.amount(Bread) > 0.0 && stock.amount(Milk) > 0.0);
}

#[test]
fn experience_raises_levels() {
    let mut company = Company::new(CompanyStage::Sole);
    assert!(company.add_xp(Stat::Strength, 250.0));
    assert_eq!(company.stats.get(Stat::Strength), 2);
    assert_eq!(company.xp[Stat::Strength.index()], 150.0);
    assert_eq!(company.stats.max_energy(), 105.0);
    assert!(!company.add_xp(Stat::Strength, 10.0));
    company.stats.set(Stat::Leadership, 11);
    let field = unit(UnitKind::Crop, Product::Wheat, &[]);
    let (stats, studied) = (&company.stats, &company.studied);
    let capacity =
        field
            .kind
            .effective_capacity(1, field.product, field.staffing(), stats, studied);
    assert_eq!(capacity, 330.0);
}

#[test]
fn people_come_for_good_pay_and_leave_bad() {
    let wage = rules::base_wage(COUNTRY.city(CAPITAL));
    let field = |staff: f64, salary: Option<f64>| {
        let mut unit = unit(UnitKind::Crop, Product::Wheat, &[]);
        unit.staff = staff;
        unit.salary = salary;
        unit
    };
    let mut cheap = field(4.0, Some(wage * 0.5));
    cheap.qualification = 30.0;
    let units = vec![field(0.0, None), field(0.0, Some(wage * 1.4)), cheap];
    let plot = plot_of(CAPITAL, Zone::Farmland);
    let mut world = world(vec![building(1, Building::Farm, plot, units)]);
    live(&mut world, 30);
    let [usual, rich, cheap] = [1, 2, 3].map(|slot| got(&world, 1, slot));
    assert_eq!((usual.staff, rich.staff), (4.0, 4.0));
    assert!(cheap.staff < 4.0);
    assert!(rich.qualification > usual.qualification);
    assert!(usual.qualification > cheap.qualification);
    assert!(
        cheap.staffing() < usual.staffing(),
        "недобор людей снижает мощность"
    );

    // опытный город учит быстрее, навык теряется одинаково
    assert!(drift(30.0, 1800.0, 900.0, 1.5) > drift(30.0, 1800.0, 900.0, 0.5));
    assert_eq!(
        drift(80.0, 450.0, 900.0, 1.5),
        drift(80.0, 450.0, 900.0, 0.5)
    );
}

#[test]
fn research_moves_through_stages() {
    let lab = |kind: Building, id: u32| {
        let mut lab = Unit::new(UnitKind::Research, None);
        lab.line = Some(if kind == Building::Academy {
            Line::Livestock
        } else {
            Line::Farming
        });
        lab.staff = f64::from(UnitKind::Research.workers(1));
        let plot = plot_of(CAPITAL, Zone::Industrial);
        building(id, kind, plot, vec![lab])
    };
    let labs = vec![lab(Building::Farm, 1), lab(Building::Academy, 2)];
    let mut world = world(labs);
    live(&mut world, 1);
    let research = &world.companies[0].research;
    let (farm, academy) = (
        research[Line::Farming.index()],
        research[Line::Livestock.index()],
    );
    assert!(farm > 0.0 && (academy - 3.0 * farm).abs() < 1e-6);

    live(&mut world, 199);
    let stage = world.companies[0].studied.get(Line::Farming);
    assert!(stage >= 1);
    assert_eq!(world.news.firsts.get(Line::Farming), stage);
    let title = Line::Farming.stage_name(1);
    assert!(
        world
            .news
            .world
            .iter()
            .any(|n| n.text.ru().contains(title.ru()))
    );
}

#[test]
fn generation_of_a_batch_is_the_average() {
    let mut unit = unit(UnitKind::Sales, Product::Phone, &[]);
    for generation in [2.0, 6.0] {
        unit.stock.add(
            Product::Phone,
            Lot {
                amount: 10.0,
                quality: 60.0,
                generation: Some(generation),
            },
        );
    }
    let lot = unit.stock.take(Product::Phone, 5.0);
    assert_eq!(lot.generation, Some(4.0));
}

#[test]
fn goods_travel_between_cities() {
    use Product::{Fuel, Steel, Truck};
    let mut warehouse = unit(UnitKind::Sales, Steel, &[]);
    warehouse.export = false;
    warehouse.qualification = 0.0;
    stock(&mut warehouse, Steel, 5000.0, 60.0);
    let buy = unit(UnitKind::Purchase, Steel, &[from(1, 1)]);
    let far = plot_of(RIVER, Zone::Industrial);
    let factory = plot_of(CAPITAL, Zone::Industrial);
    let mut fleet = unit(UnitKind::Fleet, Truck, &[]);
    stock(&mut fleet, Truck, 2.0, 50.0);
    stock(&mut fleet, Fuel, 100.0, 50.0);
    let mut world = world(vec![
        building(1, Building::Factory, far, vec![warehouse]),
        building(2, Building::Factory, factory, vec![buy]),
        building(3, Building::Logistics, neighbor(far), vec![fleet]),
    ]);
    let usual: Haulier = COUNTRY.city(RIVER).hauliers[0].haulier;
    let days = rules::travel_days(&COUNTRY, RIVER, CAPITAL, &usual, 1.0);
    live(&mut world, 1);
    let company = &world.companies[0];
    let sent = company.in_transit(at(2, 1), Steel);
    assert!(sent > 0.0);
    assert_eq!(got(&world, 2, 1).stock.amount(Steel), 0.0);
    let [shipment] = &company.shipments[..] else {
        panic!("рейсов: {}", company.shipments.len())
    };
    assert_eq!((shipment.from_city, shipment.to_city), (RIVER, CAPITAL));
    live(&mut world, 1);
    assert!(world.companies[0].in_transit(at(2, 1), Steel) <= sent * 2.0);
    live(&mut world, days + 1);
    assert!(got(&world, 2, 1).stock.amount(Steel) > 0.0);

    // груз, который везёт сам игрок, ждёт его, а не расписания
    let company = &mut world.companies[0];
    let (id, cost) = (company.shipments[0].id, company.shipments[0].cost);
    assert!(company.set_driving(id, true));
    live(&mut world, days + 2);
    let company = &mut world.companies[0];
    assert_eq!(company.shipments[0].id, id);
    let (cash, shipments) = (company.cash, company.shipments.len());
    let pay = company.finish_drive(id).unwrap();
    assert_eq!(pay, (cost * 1.5).floor().max(300.0));
    assert_eq!(company.cash, cash + pay);
    assert_eq!(company.shipments.len(), shipments - 1);
    assert_eq!(company.xp[Stat::Strength.index()], 30.0);
    assert!(!company.set_driving(id, true) && company.finish_drive(id).is_none());

    // свой автопарк возит бесплатно, пока хватает машин и бензина
    company.shipments.clear();
    let own = HaulierId::Own(at(3, 1));
    company.unit_mut(at(1, 1)).unwrap().carrier = Some(own);
    stock(company.unit_mut(at(2, 1)).unwrap(), Steel, 0.0, 0.0);
    let fuel = company.unit(at(3, 1)).unwrap().stock.amount(Fuel);
    live(&mut world, 1);
    let shipment = &world.companies[0].shipments[0];
    assert_eq!((shipment.haulier, shipment.cost), (own, 0.0));
    assert!(got(&world, 3, 1).stock.amount(Fuel) < fuel);
}

#[test]
fn year_without_players_keeps_the_population() {
    let mut world = world(Vec::new());
    let before = people(&world.cities);
    live(&mut world, 360);
    let cities = &world.cities;
    let after = people(cities);
    assert!((after / before - 1.0).abs() < 0.01, "{}", after / before);
    let moved: f64 = cities.list.iter().map(|s| s.migration * s.population).sum();
    assert!(moved.abs() < after * 1e-4, "переезды не создают людей");
    let well = |s: &di_core::economy::CityState| s.population > 0.0 && s.medicine > 0.0;
    assert!(cities.list.iter().all(well));
}

#[test]
fn clinics_improve_medicine_and_births() {
    let (mut cities, mut news) = (Cities::new(&COUNTRY), News::default());
    let mut random = Random::new(1);
    let city = CityId(4);
    cities.begin_day(&COUNTRY, &[]);
    cities.end_day(&COUNTRY, &mut random, &mut news);
    let birth = cities.get(city).birth;
    cities.begin_day(&COUNTRY, &[]);
    let state = cities.get_mut(city);
    state.beds = state.population * Property::Clinic.def().pool;
    cities.end_day(&COUNTRY, &mut random, &mut news);
    let state = cities.get(city);
    assert!(state.private_medicine >= 59.0);
    assert!(state.medicine > state.state_medicine && state.birth > birth);
}

#[test]
fn collapse_passes_in_time() {
    let mut world = world(Vec::new());
    let city = CityId(6);
    let before = people(&world.cities);
    let demand = world.cities.demand(&COUNTRY, city, Product::Bread);
    world.collapse(&COUNTRY, city, &mut Random::new(1));
    let cities = &world.cities;
    assert!(cities.get(city).economy < 0.8);
    assert!(cities.demand(&COUNTRY, city, Product::Bread) < demand);
    assert!((people(cities) - before).abs() < 1.0);
    let [news] = &world.news.world[..] else {
        panic!("новостей: {}", world.news.world.len())
    };
    assert_eq!(news.city, Some(city));
    live(&mut world, 900);
    let state = world.cities.get(city);
    assert_eq!((state.economy, state.collapsed), (1.0, false));
}

#[test]
fn government_changes_births_for_a_while() {
    let (mut cities, mut news) = (Cities::new(&COUNTRY), News::default());
    let city = CityId(7);
    cities.government(&COUNTRY, city, true, &mut Random::new(1), &mut news);
    let state = cities.get(city);
    assert_eq!(state.birth_bonus, 0.004);
    assert!((180..=360).contains(&state.bonus_days));
    assert_eq!((news.region.len(), news.world.len()), (1, 0));
}

#[test]
fn births_keep_the_city_young() {
    let age_after = |bonus: f64| {
        let (mut cities, mut news) = (Cities::new(&COUNTRY), News::default());
        let mut random = Random::new(5);
        for _ in 0..360 * 5 {
            for state in &mut cities.list {
                (state.birth_bonus, state.bonus_days) = (bonus, 999);
            }
            cities.begin_day(&COUNTRY, &[]);
            cities.end_day(&COUNTRY, &mut random, &mut news);
        }
        cities.list[1].age
    };
    assert!(age_after(0.02) < age_after(-0.009) - 0.5);
    let ages = Cities::new(&COUNTRY).list.into_iter().map(|s| s.age);
    assert!(ages.into_iter().all(|age| (25.0..=55.0).contains(&age)));
}

#[test]
fn news_keeps_only_the_latest() {
    let mut news = News::default();
    for day in 0..MAX_REGION as u32 + 2 {
        news.add(
            Scope::Region,
            day,
            None,
            Phrase::raw(format!("новость {day}")),
        );
    }
    assert_eq!(news.region.len(), MAX_REGION);
    assert_eq!(news.region[0].day, 2);
    assert_eq!(news.region.last().unwrap().day, MAX_REGION as u32 + 1);

    // первый в стране — мировая новость, второй — региональная
    news.technology(5, &Phrase::raw("А"), Line::Farming, 1);
    news.technology(6, &Phrase::raw("Б"), Line::Farming, 1);
    assert_eq!(news.world.len(), 1);
    assert!(
        news.region
            .last()
            .unwrap()
            .text
            .ru()
            .starts_with("«Б» освоил")
    );
}

#[test]
fn generations_of_firms_grow_with_the_world() {
    let mut world = world(Vec::new());
    let phone = |world: &World| {
        let offers = &world.firms.offers;
        let offer = offers.iter().find(|o| o.product == Product::Phone);
        offer.unwrap().price
    };
    world.firms.begin_day(0);
    let young = phone(&world);
    world.firms.begin_day(60_000);
    let old = phone(&world);
    assert!(old.generation > young.generation);
    assert!(old.base > young.base && old.now > young.now);
}

/// Здание покупают только при спросе: банк с дешёвой ипотекой, работа, магазины и рождаемость
/// его поднимают, а их отсутствие оставляет продавца без покупателя.
#[test]
fn a_building_sells_only_when_there_is_demand() {
    let at = plot_of(CAPITAL, Zone::Residential);
    let home = estate(1, Property::Housing, at, 2, 1.0);
    let demand = |w: &World| w.sale_demand(&COUNTRY, &home).unwrap();
    let mut world = world(vec![home.clone()]);
    let plain = demand(&world);
    assert_eq!(plain.mortgage.1, None);
    assert!(plain.score > 0.0 && plain.score < 100.0);

    // свой банк рядом помогает, только когда в нём есть люди и деньги, и тем больше, чем дешевле
    let mut desk = Unit::new(UnitKind::BankMortgage, None);
    desk.rate = Some(0.06);
    let mut bank = building(2, Building::Bank, neighbor(at), vec![desk]);
    bank.vault = Some(Default::default());
    world.companies[0].buildings.push(bank);
    assert_eq!(demand(&world).mortgage, plain.mortgage);
    let bank = &mut world.companies[0].buildings[1];
    bank.vault.as_mut().unwrap().cash = 1e6;
    let unit = bank.units[0].as_mut().unwrap();
    unit.staff = unit.kind.workers(unit.level).into();
    let cheap = demand(&world);
    assert_eq!(cheap.mortgage, (0.06, Some(1)));
    assert!(cheap.points[0] > plain.points[0] + 10.0);
    world.companies[0].buildings[1].units[0]
        .as_mut()
        .unwrap()
        .rate = Some(0.3);
    assert!(demand(&world).points[0] <= cheap.points[0] - 10.0);

    // магазин рядом — и работа, и инфраструктура
    let shop = building(3, Building::Pharmacy, neighbor(neighbor(at)), vec![]);
    world.companies[0].buildings.push(shop);
    let served = demand(&world);
    assert!(served.services.contains(&Building::Pharmacy));
    assert!(served.score >= cheap.score.min(plain.score));

    // всё, что меняет рождаемость и работу, меняет и спрос
    let state = world.cities.get_mut(CAPITAL);
    (state.birth, state.unemployment) = (0.005, 0.2);
    let poor = demand(&world);
    assert!(poor.score < served.score && poor.check().is_err() && poor.homes == 0);
    let state = world.cities.get_mut(CAPITAL);
    (state.birth, state.unemployment) = (0.014, 0.03);
    let rich = demand(&world);
    assert!(rich.check().is_ok() && rich.homes > 0);
    // проданные квартиры город уже купил
    let mut other = estate(
        4,
        Property::Housing,
        neighbor(neighbor(neighbor(at))),
        12,
        1.0,
    );
    other.sold = 100;
    world.companies[0].buildings.push(other);
    let less = demand(&world);
    assert!(less.homes < rich.homes && less.homes + 101 >= rich.homes);
}
