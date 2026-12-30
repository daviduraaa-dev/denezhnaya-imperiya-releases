//! Оценка NPC-корпораций и опционов по shared/Market.lua.

use super::super::MONTH;
use crate::Country;
use crate::economy::Cities;
use crate::noise::noise;
use di_lang::{Key, Num, price};

pub struct Corporation {
    pub name: Key,
    pub base: f64,
}

keyed_table! {
    pub enum Npc: Corporation {
        Food = "n1" => Corporation { name: Key("Столичный продовольственный трест"), base: 38.0 },
        Oil = "n2" => Corporation { name: Key("Северная нефтегазовая"), base: 64.0 },
        Steel = "n3" => Corporation { name: Key("Уральская сталь"), base: 45.0 },
        Radio = "n4" => Corporation { name: Key("Радиозавод «Импульс»"), base: 52.0 },
        Cars = "n5" => Corporation { name: Key("Автоконцерн «Магистраль»"), base: 71.0 },
        Pharma = "n6" => Corporation { name: Key("Фармкомбинат «Здравица»"), base: 57.0 },
        Materials = "n7" => Corporation { name: Key("Стройматериалы «Монолит»"), base: 29.0 },
        Retail = "n8" => Corporation { name: Key("Торговая сеть «Каждый день»"), base: 33.0 },
        Transport = "n9" => Corporation { name: Key("Транспортная группа «Пути»"), base: 41.0 },
        Bank = "n10" => Corporation { name: Key("Народный сберегательный банк"), base: 60.0 },
    }
}

impl Npc {
    /// Каждая корпорация связана с пятью городами, у первой — 1, 11, 21, 31 и 41.
    pub fn value(self, country: &Country, cities: &Cities) -> f64 {
        let mut sum = 0.0;
        for i in 0..5 {
            let index = self.index() + i * Self::COUNT;
            let state = &cities.list[index];
            sum += state.economy * (state.people() / country.cities[index].population).powf(0.7);
        }
        let t = f64::from(cities.day) / f64::from(MONTH);
        let cycle = noise(
            t / 12.0 + 0.37,
            (self.index() + 1) as f64 * 1.71 + 0.13,
            0.0,
        );
        self.def().base * (sum / 5.0) * (1.0 + 0.3 * cycle)
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionKind {
    Call,
    Put,
}

fn ncdf(x: f64) -> f64 {
    let t = 1.0 / (1.0 + 0.2316419 * x.abs());
    let d = 0.3989423 * (-x * x / 2.0).exp();
    let p =
        d * t * (0.3193815 + t * (-0.3565638 + t * (1.781478 + t * (-1.821256 + t * 1.330274))));
    if x > 0.0 { 1.0 - p } else { p }
}

impl OptionKind {
    /// Блэк — Шоулз без процентов, с наценкой 5%. Цена за одну акцию.
    pub fn premium(self, spot: f64, strike: f64, years: f64, sigma: f64) -> f64 {
        if spot <= 0.0 || strike <= 0.0 || years <= 0.0 {
            return 0.0;
        }
        let st = sigma.max(0.01) * years.sqrt();
        let d1 = ((spot / strike).ln() + st * st / 2.0) / st;
        let call = spot * ncdf(d1) - strike * ncdf(d1 - st);
        let value = match self {
            Self::Call => call,
            Self::Put => call - spot + strike,
        };
        value.max(0.0) * 1.05
    }

    pub fn payoff(self, spot: f64, strike: f64) -> f64 {
        match self {
            Self::Call => spot - strike,
            Self::Put => strike - spot,
        }
        .max(0.0)
    }
}

/// Годовая волатильность по месячным ценам.
pub fn volatility(history: &[f64]) -> f64 {
    let returns = history
        .windows(2)
        .filter(|p| p[0] > 0.0 && p[1] > 0.0)
        .map(|p| (p[1] / p[0]).ln());
    let n = returns.clone().count();
    if n < 3 {
        return 0.35;
    }
    let mean = returns.clone().sum::<f64>() / n as f64;
    let var = returns.map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1) as f64;
    (var.sqrt() * 12.0_f64.sqrt()).clamp(0.15, 1.2)
}

pub fn px(value: f64) -> Num {
    price(value, if value >= 1000.0 { 0 } else { 2 })
}
