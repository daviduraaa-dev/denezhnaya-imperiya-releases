//! Недвижимость: аренда, привлекательность места, оценка и стройматериалы.

use crate::buildings::{Building, Property};
use crate::company::{Company, UnitRef};
use crate::config::{
    DEMOLISH_REFUND, MATERIAL_MARKUP, PROPERTY_SALE_MONTHS, PROPERTY_VALUE_MONTHS,
};
use crate::country::{CityId, Country, Decor, PlotId, Site};
use crate::format::money;
use crate::products::Product;
use crate::rounding::round2;
use di_lang::{Phrase, phrase};

/// Клетки одного города не дальше `radius` друг от друга по каждой оси.
pub fn near(country: &Country, a: PlotId, b: PlotId, radius: u32) -> bool {
    let city = match (country.city_of(a), country.city_of(b)) {
        (Some(a), Some(b)) if a == b => country.city(a),
        _ => return false,
    };
    let ((ax, ay), (bx, by)) = (city.col_row(a), city.col_row(b));
    ax.abs_diff(bx) <= radius && ay.abs_diff(by) <= radius
}

/// Рыночная аренда помещения в месяц: чем дороже земля, тем престижнее место.
pub fn market_rent(kind: Property, site: &Site) -> f64 {
    let prestige = (0.7 + 0.3 * site.plot.land / site.city.land_base).clamp(0.75, 1.6);
    (kind.def().rent * site.city.price_index * prestige / 10.0 + 0.5).floor() * 10.0
}

/// Привлекательность места, `0..=1.4`: район и застройка в двух клетках вокруг.
/// Здания игроков не считаются, как и в исходной игре.
pub fn property_location(kind: Property, site: &Site) -> f64 {
    let base = kind.def().zones[site.plot.zone.index()];
    let (mut parks, mut works, mut homes) = (0.0f64, 0.0f64, 0.0f64);
    for plot in site.neighbors(2) {
        match plot.decor {
            Some(Decor::Park) => parks += 1.0,
            Some(Decor::Warehouse) => works += 1.0,
            Some(Decor::Tower) => homes += 2.0,
            Some(Decor::Midrise) => homes += 1.5,
            Some(Decor::Houses) => homes += 1.0,
            _ => {}
        }
    }
    round2(match kind {
        Property::Housing => base * (1.0 + 0.05 * parks.min(3.0) - 0.05 * works.min(4.0)),
        // торговый центр живёт покупателями из домов вокруг
        Property::Mall => base * (0.7 + 0.03 * homes.min(20.0)),
        Property::Office | Property::Clinic => base * (1.0 + 0.02 * homes.min(10.0)),
    })
}

/// Какая доля людей согласна на такую аренду: дешевле 75% рынка — все, от 175% — никто.
pub fn rent_acceptance(rent: f64, market: f64) -> f64 {
    (1.75 - rent / market).clamp(0.0, 1.0)
}

/// Помещений в здании вместе с проданными квартирами.
pub fn property_space(kind: Property, floors: u32) -> u32 {
    kind.def().per_floor * floors
}

/// Цена продажи одной квартиры.
pub fn apartment_price(site: &Site) -> f64 {
    let market = market_rent(Property::Housing, site);
    let location = property_location(Property::Housing, site).min(1.2);
    (market * PROPERTY_SALE_MONTHS * location).floor()
}

/// Сколько город заплатит за здание: не меньше половины вложенного.
pub fn property_value(kind: Building, floors: u32, occupied: f64, rent: f64) -> f64 {
    let monthly = occupied.floor() * rent - kind.def().upkeep * 30.0;
    let invested = kind.invested(floors) * DEMOLISH_REFUND;
    invested.max(monthly * PROPERTY_VALUE_MONTHS).floor()
}

/// Сколько одного материала нужно и где его взять.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialNeed {
    pub product: Product,
    pub need: f64,
    /// Есть на своих складах города.
    pub own: f64,
    /// Докупить на рынке.
    pub buy: f64,
    /// Цена докупки, $.
    pub cost: f64,
    /// С каких складов сколько взять.
    pub takes: Vec<(UnitRef, f64)>,
}

/// Стройматериалы для этажей: сначала со своих складов города, остаток — с рынка с наценкой.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialsPlan {
    pub materials: Vec<MaterialNeed>,
    /// Цена всей докупки, $.
    pub cost: f64,
}

pub fn materials_plan(
    country: &Country,
    company: &Company,
    kind: Property,
    city: CityId,
    floors: u32,
) -> MaterialsPlan {
    let buildings = company.buildings.iter().filter(|b| {
        !b.stored && b.kind.def().property.is_none() && country.city_of(b.plot) == Some(city)
    });
    let units: Vec<_> = buildings.flat_map(|b| b.units()).collect();
    let materials = kind.def().materials.iter().map(|&(product, per_floor)| {
        let need = per_floor * f64::from(floors);
        let mut left = need;
        let mut takes = Vec::new();
        for (at, unit) in &units {
            let n = unit.stock.amount(product).floor().min(left);
            if n > 0.0 {
                takes.push((*at, n));
                left -= n;
            }
        }
        MaterialNeed {
            product,
            need,
            own: need - left,
            buy: left,
            cost: (left * product.def().base_price * MATERIAL_MARKUP).ceil(),
            takes,
        }
    });
    let materials: Vec<_> = materials.collect();
    MaterialsPlan {
        cost: materials.iter().map(|m| m.cost).sum(),
        materials,
    }
}

impl MaterialsPlan {
    /// Подпись для кнопки: какая доля материалов своя и на сколько докупить.
    pub fn note(&self) -> Phrase {
        let value = |amount: fn(&MaterialNeed) -> f64| -> f64 {
            let materials = self.materials.iter();
            materials
                .map(|m| amount(m) * m.product.def().base_price)
                .sum()
        };
        let share = value(|m| m.own) / value(|m| m.need);
        phrase!(
            "стройматериалы: своих {share}%, докупить на {cost}",
            share = (share * 100.0).floor(),
            cost = money(self.cost)
        )
    }

    /// Списать со складов материалы этого плана — сразу после оплаты.
    pub fn consume(&self, company: &mut Company) {
        for material in &self.materials {
            for &(at, n) in &material.takes {
                if let Some(unit) = company.unit_mut(at) {
                    unit.stock.entry(material.product).amount -= n;
                }
            }
        }
    }
}
