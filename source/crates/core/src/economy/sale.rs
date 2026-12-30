//! Спрос на покупку недвижимости. Здание и квартиры покупают, только когда спрос не ниже
//! [`SaleDemand::ENOUGH`]. Он складывается из ипотеки рядом, работы, инфраструктуры, рождаемости и
//! района. Считается из мира при каждом обращении и в партии не хранится.

use super::World;
use crate::buildings::{Building, Property};
use crate::company::OwnedBuilding;
use crate::country::{Country, Decor, PlotId};
use crate::finance::key_rate;
use crate::rules::property_location;
use crate::units::UnitKind;
use di_lang::{Phrase, num, phrase};

/// «Рядом» — не дальше стольких клеток.
const NEAR: u32 = 4;
/// Дальше банк уже не помогает продать.
const BANK_REACH: u32 = 12;
/// Инфраструктура: магазины, медицина и учёба.
const SERVICES: [Building; 6] = [
    Building::Store,
    Building::Pharmacy,
    Building::GasStation,
    Building::Mall,
    Building::Clinic,
    Building::Academy,
];

/// Из чего сложился спрос. `points` — прибавки к 50, по порядку полей.
#[derive(Clone, Debug, PartialEq)]
pub struct SaleDemand {
    /// Лучшая ипотека для жителей: ставка и сколько клеток до банка; `None` — госбанк.
    pub mortgage: (f64, Option<u32>),
    /// Безработица города и сколько предприятий рядом.
    pub work: (f64, u32),
    /// Какие службы есть рядом и сколько скверов.
    pub services: Vec<Building>,
    pub parks: u32,
    /// Рождаемость города в год: в ней медицина, работа и меры правительства.
    pub birth: f64,
    /// Место для такого здания.
    pub location: f64,
    pub points: [f64; 5],
    /// Спрос, `0..=100`.
    pub score: f64,
    /// Сколько квартир город купит сейчас.
    pub homes: u32,
}

impl SaleDemand {
    /// С такого спроса находится покупатель.
    pub const ENOUGH: f64 = 50.0;

    pub fn enough(&self) -> bool {
        self.score >= Self::ENOUGH
    }

    pub fn check(&self) -> Result<(), Phrase> {
        if self.enough() {
            return Ok(());
        }
        Err(phrase!(
            "Нет покупателя: спрос {score} из 100, нужно {enough}",
            score = num(self.score.floor(), 0),
            enough = num(Self::ENOUGH, 0)
        ))
    }
}

impl World {
    /// Спрос на здание или квартиры в нём. `None` — это не недвижимость.
    pub fn sale_demand(&self, country: &Country, b: &OwnedBuilding) -> Option<SaleDemand> {
        let kind = b.kind.def().property?;
        let site = country.site(b.plot)?;
        let state = self.cities.get(site.city_id);
        let (col, row) = site.city.col_row(b.plot);
        let distance = |plot: PlotId| {
            let (c, r) = site.city.col_row(plot);
            c.abs_diff(col).max(r.abs_diff(row))
        };

        let firms = site.neighbors(NEAR).filter_map(|p| p.firm);
        let mut near: Vec<_> = firms.map(|f| country.firms[f.index()].kind).collect();
        let key = key_rate(self.cities.day, self.cities.list.iter().map(|c| c.economy));
        let state_rate = key + 0.03;
        // дешевле — лучше, ближе — лучше
        let value = |(rate, bank): (f64, Option<u32>)| {
            let close = bank.map_or(0, |d| BANK_REACH.saturating_sub(d));
            ((0.105 - rate) * 300.0).clamp(-12.0, 12.0) + f64::from(close)
        };
        let mut mortgage = (state_rate, None);
        let mut sold = 0;
        for owned in self.companies.iter().filter(|c| !c.away) {
            let here = owned.buildings.iter().filter(|other| {
                !other.stored
                    && other.plot != b.plot
                    && country.city_of(other.plot) == Some(site.city_id)
            });
            for other in here {
                let far = distance(other.plot);
                sold += other.sold;
                if far <= NEAR {
                    near.push(other.kind);
                }
                // банк без людей и денег ипотеку не выдаёт
                let ready = other.vault.as_ref().is_some_and(|v| v.free() > 0.0);
                let mut desks = other
                    .units()
                    .map(|(_, unit)| unit)
                    .filter(|u| ready && u.kind == UnitKind::BankMortgage && u.staffing() > 0.0);
                if let Some(rate) = desks.next().and_then(|u| u.bank_rate())
                    && far <= BANK_REACH
                    && value((rate, Some(far))) > value(mortgage)
                {
                    mortgage = (rate, Some(far));
                }
            }
        }

        let works = near.iter().filter(|k| k.def().property.is_none()).count() as u32;
        let services: Vec<_> = SERVICES.into_iter().filter(|k| near.contains(k)).collect();
        let parks = site.neighbors(NEAR);
        let parks = parks.filter(|p| p.decor == Some(Decor::Park)).count() as u32;
        let location = property_location(kind, &site);
        let points = [
            value(mortgage),
            ((0.07 - state.unemployment) * 150.0).clamp(-10.0, 6.0) + f64::from(works.min(6)) - 2.0,
            3.0 * services.len() as f64 + f64::from(parks.min(3)) - 6.0,
            ((state.birth - 0.01) / 0.004 * 10.0).clamp(-15.0, 15.0),
            ((location - 0.9) * 30.0).clamp(-15.0, 10.0),
        ];
        let score = points.iter().fold(50.0, |sum, p| sum + p).clamp(0.0, 100.0);
        // проданные квартиры город уже купил
        let need = state.people() * Property::Housing.def().pool - f64::from(sold + b.sold);
        let homes = if kind == Property::Housing && score >= SaleDemand::ENOUGH {
            (need.max(0.0) * score / 100.0).floor() as u32
        } else {
            0
        };
        Some(SaleDemand {
            mortgage,
            work: (state.unemployment, works),
            services,
            parks,
            birth: state.birth,
            location,
            points,
            score,
            homes,
        })
    }
}
