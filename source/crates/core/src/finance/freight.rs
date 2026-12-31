//! Наём чужих транспортных компаний: автопарк, открытый для заказов, возит грузы других по тарифу.
//!
//! Заказчик платит сразу, владелец получает деньги вечером: минус комиссия и бензин на рейсы.
//! Вместимость автопарка на день общая для всех заказчиков.

use super::Reply;
use crate::World;
use crate::company::{Company, CompanyId, OwnedBuilding, Unit, UnitRef};
use crate::config::{FREIGHT_FEE, FREIGHT_KG, FREIGHT_KM, PORT_MARKUP, Tariff};
use crate::country::{CityId, Country, Fare, Haulier, HaulierId};
use crate::format::money;
use crate::products::Product;
use crate::transport::Carrier;
use crate::units::UnitKind;
use di_lang::{Phrase, phrase, price};

/// На каких условиях автопарк возит чужие грузы.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Rental {
    /// Принимает заказы других компаний.
    pub open: bool,
    /// $ за км на одну машину.
    pub per_km: f64,
    /// $ за кг груза.
    pub per_kg: f64,
}

impl Default for Rental {
    fn default() -> Self {
        Self {
            open: false,
            per_km: FREIGHT_KM.default,
            per_kg: FREIGHT_KG.default,
        }
    }
}

/// Часть тарифа, которую меняет владелец.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum TariffPart {
    Km,
    Kg,
}

/// Что автопарк сделал для других сегодня.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
struct Rented {
    fleet: UnitRef,
    /// Занято вместимости, единиц груза.
    load: f64,
    /// Бензин, который спишется вечером.
    fuel: f64,
}

/// Доходы компании от перевозки чужих грузов.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct FreightIncome {
    /// За всё время: чистый доход, кг и рейсы.
    pub earned: f64,
    pub kg: f64,
    pub trips: u32,
    /// За сегодня, вечером придут на счёт.
    due: f64,
    due_kg: f64,
    due_trips: u32,
    rented: Vec<Rented>,
}

/// Рейс нанятого автопарка: его записывает заказчик, а доход получает владелец.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Trip {
    pub owner: CompanyId,
    pub fleet: UnitRef,
    pub load: f64,
    /// Сколько заплатил заказчик.
    pub cost: f64,
    pub kg: f64,
    pub fuel: f64,
}

/// Автопарки, открытые для найма, и сколько груза каждый ещё возьмёт сегодня.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OpenFleets {
    pub hauliers: Vec<Haulier>,
    pub free: Vec<f64>,
}

/// Открытый автопарк с машинами и бензином.
fn offer(owner: CompanyId, at: UnitRef, city: CityId, unit: &Unit) -> Option<(Haulier, f64)> {
    let product = unit
        .product
        .filter(|_| unit.kind == UnitKind::Fleet && unit.rental.open)?;
    let kind = Carrier::from_key(product.key())?;
    let cars = unit.stock.amount(product);
    if cars <= 0.0 || unit.stock.amount(Product::Fuel) <= 0.0 {
        return None;
    }
    let def = kind.def();
    let Rental { per_km, per_kg, .. } = unit.rental;
    let haulier = Haulier {
        id: HaulierId::Hired { owner, unit: at },
        kind,
        speed: (def.speed * 1.1 * (1.0 + unit.qualification / 200.0))
            .floor()
            .max(1.0),
        fare: Fare::Tariff { per_km, per_kg },
        city,
    };
    Some((haulier, cars * def.cap))
}

/// Все автопарки страны, открытые для найма.
pub(crate) fn open_fleets(country: &Country, companies: &[Company]) -> OpenFleets {
    let mut fleets = OpenFleets::default();
    for (owner, company) in (0..).map(CompanyId).zip(companies) {
        if company.away {
            continue;
        }
        let ready = |b: &&OwnedBuilding| !b.stored && !b.spirit.idle();
        for building in company.buildings.iter().filter(ready) {
            let Some(city) = country.city_of(building.plot) else {
                continue;
            };
            for (at, unit) in building.units() {
                if let Some((haulier, capacity)) = offer(owner, at, city, unit) {
                    let rented = company.freight.rented.iter().find(|r| r.fleet == at);
                    fleets.hauliers.push(haulier);
                    let busy = rented.map_or(0.0, |r| r.load);
                    fleets.free.push(capacity - busy);
                }
            }
        }
    }
    fleets
}

impl Company {
    fn fleet_mut(&mut self, at: UnitRef) -> Result<&mut Unit, Phrase> {
        let unit = self.unit_mut(at).filter(|u| u.kind == UnitKind::Fleet);
        unit.ok_or(phrase!("Тарифы задаются в автопарке"))
    }

    /// Принимать ли заказы других компаний.
    pub fn open_fleet(&mut self, at: UnitRef, open: bool) -> Reply {
        self.fleet_mut(at)?.rental.open = open;
        Ok(if open {
            phrase!("Автопарк принимает заказы других игроков")
        } else {
            phrase!("Заказы других игроков больше не принимаются")
        })
    }

    /// Изменить тариф автопарка.
    pub fn set_tariff(&mut self, at: UnitRef, part: TariffPart, value: f64) -> Reply {
        let rental = &mut self.fleet_mut(at)?.rental;
        let (field, Tariff { max, .. }) = match part {
            TariffPart::Km => (&mut rental.per_km, FREIGHT_KM),
            TariffPart::Kg => (&mut rental.per_kg, FREIGHT_KG),
        };
        if !(0.0..=max).contains(&value) {
            return Err(phrase!("Тариф — от 0 до {max}", max));
        }
        *field = (value * 1000.0 + 0.5).floor() / 1000.0;
        let rate = price(*field, 3);
        Ok(match part {
            TariffPart::Km => phrase!("Тариф: {rate} за км на машину", rate),
            TariffPart::Kg => phrase!("Тариф: {rate} за кг", rate),
        })
    }

    /// Вечер владельца: доход за сегодняшние рейсы минус бензин из запаса автопарка.
    /// Не хватило бензина — докупается по цене порта.
    fn collect_freight(&mut self) {
        let rented = std::mem::take(&mut self.freight.rented);
        let cash = std::mem::take(&mut self.freight.due);
        let kg = std::mem::take(&mut self.freight.due_kg);
        let trips = std::mem::take(&mut self.freight.due_trips);
        if cash <= 0.0 {
            return;
        }
        let mut bought = 0.0;
        for Rented { fleet, fuel, .. } in rented {
            let unit = self.unit_mut(fleet);
            let own = unit.map_or(0.0, |u| u.stock.take(Product::Fuel, fuel).amount);
            bought += (fuel - own) * Product::Fuel.def().base_price * PORT_MARKUP;
        }
        self.earn(cash);
        self.spend(bought);
        let net = cash - bought;
        self.freight.earned += net;
        self.freight.kg += kg;
        self.freight.trips += trips;
        self.notify(phrase!("Ваша транспортная компания: {trips} рейсов для других игроков, {kg} кг груза — доход {net}", trips, kg = kg.floor(), net = money(net)));
    }
}

impl World {
    /// Автопарки, которые сейчас можно нанять, и их свободная вместимость.
    pub fn open_fleets(&self, country: &Country) -> OpenFleets {
        open_fleets(country, &self.companies)
    }

    /// Название транспортной компании для заказчиков.
    pub fn fleet_name(&self, owner: CompanyId) -> Option<Phrase> {
        let owner = self.companies.get(owner.index())?;
        Some(phrase!("ТК «{owner}»", owner = &owner.name))
    }

    /// Записать владельцам рейсы, за которые заказчики уже заплатили. Бесплатный рейс занимает
    /// машины, но, как и в исходной игре, в доходах и бензине не учитывается.
    pub(crate) fn book_trips(&mut self, trips: &[Trip]) {
        for trip in trips {
            let freight = &mut self.companies[trip.owner.index()].freight;
            let i = freight.rented.iter().position(|r| r.fleet == trip.fleet);
            let i = i.unwrap_or_else(|| {
                freight.rented.push(Rented {
                    fleet: trip.fleet,
                    load: 0.0,
                    fuel: 0.0,
                });
                freight.rented.len() - 1
            });
            freight.rented[i].load += trip.load;
            if trip.cost > 0.0 {
                freight.rented[i].fuel += trip.fuel;
                freight.due += trip.cost * (1.0 - FREIGHT_FEE);
                freight.due_kg += trip.kg;
                freight.due_trips += 1;
            }
        }
    }

    /// Вечер транспортных компаний.
    pub(crate) fn settle_freight(&mut self) {
        for company in &mut self.companies {
            company.collect_freight();
        }
    }
}
