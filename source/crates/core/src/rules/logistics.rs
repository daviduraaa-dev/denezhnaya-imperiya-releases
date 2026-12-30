//! Перевозка между городами: перевозчики, цены рейсов и время в пути.

use crate::character::Stat;
use crate::company::Company;
use crate::config::{KM_PER_STUD, PORT_MARKUP, TRANSPORT_RATE};
use crate::country::{CityId, Country, Fare, Haulier, HaulierId};
use crate::products::Product;
use crate::research::{generation_effects, npc_generation};
use crate::transport::Carrier;
use crate::units::UnitKind;
use di_lang::{Phrase, phrase};

/// Обычная цена перевозки единицы товара; внутри города — бесплатно.
pub fn transport_cost(country: &Country, product: Product, from: CityId, to: CityId) -> f64 {
    if from == to {
        return 0.0;
    }
    product.def().base_price * TRANSPORT_RATE * country.distance(from, to) / 1000.0
}

/// Цена единицы импорта с доставкой из ближайшего порта; `world_day` — день мира.
pub fn port_price(
    country: &Country,
    company: &Company,
    product: Product,
    world_day: u32,
    city: CityId,
) -> f64 {
    let generation = f64::from(npc_generation(product, f64::from(world_day), 0));
    let discount = 1.0 - 0.005 * (f64::from(company.stats.get(Stat::Trade)) - 1.0);
    product.def().base_price
        * generation_effects(product, generation).price
        * PORT_MARKUP
        * discount
        + transport_cost(country, product, country.nearest_port(city), city)
}

/// Расстояние между городами, км.
pub fn km(country: &Country, from: CityId, to: CityId) -> f64 {
    (country.distance(from, to) * KM_PER_STUD + 0.5).floor()
}

/// Цена перевозки `n` единиц этим перевозчиком.
pub fn trip_cost(
    country: &Country,
    haulier: &Haulier,
    product: Product,
    n: f64,
    from: CityId,
    to: CityId,
) -> f64 {
    match haulier.fare {
        Fare::Own => 0.0,
        Fare::Share(share) => transport_cost(country, product, from, to) * share * n,
        // км — за каждую машину, кг — за груз
        Fare::Tariff { per_km, per_kg } => {
            let cars = (n / haulier.kind.def().cap).ceil();
            km(country, from, to) * per_km * cars + n * product.def().kg * per_kg
        }
    }
}

/// Дней в пути, минимум 1. `speed_mul` — бонус склада, см. [`warehouse_mul`].
pub fn travel_days(
    country: &Country,
    from: CityId,
    to: CityId,
    haulier: &Haulier,
    speed_mul: f64,
) -> u32 {
    let days = country.distance(from, to) / (haulier.speed * speed_mul);
    days.ceil().max(1.0) as u32
}

/// Квалификация оптового сбыта: склад больше, а грузы быстрее.
pub fn warehouse_mul(qualification: f64) -> f64 {
    1.0 + qualification / 200.0
}

/// Свои автопарки в городе: отделы, которым выбраны машины.
pub fn own_hauliers(
    country: &Country,
    company: &Company,
    city: CityId,
) -> impl Iterator<Item = Haulier> {
    let buildings = company.buildings.iter();
    buildings
        .filter(move |b| !b.stored && country.city_of(b.plot) == Some(city))
        .flat_map(|b| b.units())
        .filter(|(_, unit)| unit.kind == UnitKind::Fleet)
        .filter_map(move |(at, unit)| {
            let kind = Carrier::from_key(unit.product?.key())?;
            let skill = 1.0 + unit.qualification / 200.0;
            Some(Haulier {
                id: HaulierId::Own(at),
                kind,
                speed: (kind.def().speed * 1.1 * skill).floor(),
                fare: Fare::Own,
                city,
            })
        })
}

/// Выбранный перевозчик города. Если его больше нет или он из другого города — первая компания города.
/// `hired` — транспортные компании, открытые для найма.
pub fn haulier_for(
    country: &Country,
    company: &Company,
    hired: &[Haulier],
    chosen: Option<HaulierId>,
    city: CityId,
) -> Haulier {
    let local = &country.city(city).hauliers;
    let same = |h: &Haulier| Some(h.id) == chosen;
    let found = match chosen {
        Some(HaulierId::Own(_)) => own_hauliers(country, company, city).find(same),
        Some(HaulierId::Hired { .. }) => hired.iter().copied().find(|h| same(h) && h.city == city),
        Some(HaulierId::City { .. }) => local.iter().map(|h| h.haulier).find(same),
        None => None,
    };
    found.unwrap_or(local[0].haulier)
}

/// Название перевозчика для игрока. У нанятых компаний его хранит общий реестр.
pub fn haulier_name(country: &Country, company: &Company, id: HaulierId) -> Option<Phrase> {
    match id {
        HaulierId::City { city, number } => {
            let hauliers = &country.cities.get(city.index())?.hauliers;
            Some(hauliers.get(usize::from(number))?.name.clone())
        }
        HaulierId::Own(at) => {
            let kind = company.building(at.building)?.kind;
            Some(phrase!("свой автопарк ({kind})", kind = kind.def().name))
        }
        HaulierId::Hired { .. } => None,
    }
}
