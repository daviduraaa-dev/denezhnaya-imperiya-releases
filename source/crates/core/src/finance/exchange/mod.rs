//! Биржа одного мира. Заявка хранится только у подавшей её компании. Книга собирается
//! по запросу, держатели определяются по портфелям. Расчёт по сделке немедленный.

mod bonds;
mod investments;
mod orders;
mod pricing;
mod risk;

use super::{MONTH, Reply, whole_amount};
use crate::economy::Cities;
use crate::format::money;
use crate::rounding::round2;
use crate::{CompanyId, CompanyStage, Country, World};
use di_lang::{Key, phrase};
use std::collections::{BTreeMap, VecDeque};

pub use bonds::*;
pub use investments::*;
pub use orders::*;
pub use pricing::*;
pub use risk::*;

pub const SHARES: u32 = 1_000_000;
pub const CONTROL: u32 = 510_000;
pub const NPC_FLOAT: u32 = 400_000;
/// Сколько дневных цен хранится: столько же, сколько месячных отметок.
pub const PRICE_DAYS: usize = 900;

#[derive(
    serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord,
)]
pub enum Stock {
    Npc(Npc),
    Public(CompanyId),
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Listing {
    pub value: f64,
    pub price: f64,
    pub history: Vec<f64>,
    /// Цены по дням за последние [`PRICE_DAYS`]; последняя — за сегодня. На торги не влияют и
    /// лежат в файле сводок, см. [`crate::journal`].
    #[serde(skip)]
    pub days: VecDeque<f64>,
    /// Запас биржи, включая акции от принудительных продаж.
    pub inventory: u32,
    pub ipo: bool,
    traded: bool,
}

impl Listing {
    fn new(value: f64, npc: bool) -> Self {
        Self {
            value,
            price: value,
            history: vec![round2(value)],
            days: VecDeque::new(),
            inventory: if npc { NPC_FLOAT } else { 0 },
            ipo: npc,
            traded: false,
        }
    }

    /// По какой цене биржа продаёт акции из своего запаса.
    pub(crate) fn ask(&self, npc: bool) -> f64 {
        (if npc { self.value } else { self.price }) * (1.0 + orders::SPREAD)
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Default, Debug, PartialEq)]
pub struct Portfolio {
    /// Все акции, включая зарезервированные заявками на продажу.
    pub shares: BTreeMap<Stock, u32>,
    pub orders: Vec<Order>,
    pub offers: Vec<Investment>,
    pub dividend: f64,
    pub margin: f64,
    pub options: Vec<Contract>,
    pub ofz: Vec<Ofz>,
    pub bonds: BTreeMap<CompanyId, f64>,
    pub issue: Option<BondIssue>,
}

impl Portfolio {
    pub fn held(&self, stock: Stock) -> u32 {
        self.shares.get(&stock).copied().unwrap_or_default()
    }

    pub fn available(&self, stock: Stock) -> u32 {
        self.held(stock)
            - self
                .orders
                .iter()
                .filter(|o| o.stock == stock && o.side == Side::Sell)
                .map(|o| o.count)
                .sum::<u32>()
    }

    pub fn reserved_cash(&self) -> f64 {
        self.orders
            .iter()
            .filter(|o| o.side == Side::Buy)
            .map(Order::cost)
            .sum::<f64>()
            + self.offers.iter().map(|o| o.amount).sum::<f64>()
    }

    fn take(&mut self, stock: Stock, count: u32) {
        let left = self.held(stock) - count;
        if left == 0 {
            self.shares.remove(&stock);
        } else {
            self.shares.insert(stock, left);
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Exchange {
    pub listings: BTreeMap<Stock, Listing>,
    /// Денежный поток биржи, включая выдачу маржинальных займов и расчёты по ОФЗ.
    pub cash: f64,
    next: u64,
}

impl Exchange {
    pub(crate) fn new(country: &Country, cities: &Cities) -> Self {
        let listings = Npc::ALL
            .iter()
            .map(|&npc| {
                (
                    Stock::Npc(npc),
                    Listing::new(npc.value(country, cities), true),
                )
            })
            .collect();
        Self {
            listings,
            cash: 0.0,
            next: 1,
        }
    }

    fn next_id(&mut self) -> u64 {
        let id = self.next;
        self.next += 1;
        id
    }
}

impl World {
    pub fn holdings(&self, id: CompanyId) -> f64 {
        self.companies[id.index()]
            .portfolio
            .shares
            .iter()
            .filter(|&(&s, _)| s != Stock::Public(id))
            .map(|(s, &n)| self.exchange.listings[s].price * f64::from(n))
            .sum()
    }

    pub(crate) fn securities_worth(&self, id: CompanyId) -> f64 {
        let p = &self.companies[id.index()].portfolio;
        self.holdings(id) - p.margin
            + p.reserved_cash()
            + self.escrow(id)
            + p.ofz.iter().map(|b| b.amount).sum::<f64>()
            + p.bonds.values().sum::<f64>()
    }

    pub fn upgrade_stage(&mut self, id: CompanyId) -> Reply {
        let next = self.companies[id.index()]
            .stage
            .next()
            .ok_or(Key("Высшая стадия уже достигнута"))?;
        let def = next.def();
        let worth = self.net_worth(id);
        if worth < def.need {
            return Err(phrase!(
                "Для {stage} нужен капитал {need} (сейчас {worth})",
                stage = def.name,
                need = money(def.need),
                worth = money(worth)
            ));
        }
        self.companies[id.index()].stage = next;
        if next == CompanyStage::Public {
            self.publish(id);
        }
        Ok(phrase!(
            "Компания стала {stage}: {perks}",
            stage = def.name,
            perks = def.perks
        ))
    }

    /// Повторная публикация меняет оценку, но не создаёт новый выпуск.
    fn publish(&mut self, id: CompanyId) {
        let stock = Stock::Public(id);
        let value = (self.net_worth(id) / f64::from(SHARES)).max(0.01);
        self.exchange
            .listings
            .entry(stock)
            .and_modify(|r| r.value = value)
            .or_insert_with(|| {
                self.companies[id.index()]
                    .portfolio
                    .shares
                    .insert(stock, SHARES);
                Listing::new(value, false)
            });
    }

    pub(crate) fn exchange_day(&mut self, country: &Country) {
        let ids = (0..self.companies.len() as u32).map(CompanyId);
        let ids: Vec<_> = ids.filter(|id| !self.companies[id.index()].away).collect();
        for &id in &ids {
            self.service_margin(id);
            self.settle_options(id, None);
            self.service_ofz(id);
            if self.companies[id.index()].stage == CompanyStage::Public {
                self.pay_dividends(id);
                self.service_bond(id);
            }
        }
        // Все оценки АО считаются по одному набору цен, в том числе при взаимном владении.
        for id in ids {
            if self.companies[id.index()].stage == CompanyStage::Public {
                self.publish(id);
            }
        }
        for (stock, r) in &mut self.exchange.listings {
            if let Stock::Npc(npc) = stock {
                r.value = npc.value(country, &self.cities);
            }
            if !r.traded {
                r.price += (r.value - r.price) * (1.0 - 0.97_f64.powf(1.0 / 20.0));
            }
            r.traded = false;
            if r.days.len() >= PRICE_DAYS {
                r.days.pop_front();
            }
            r.days.push_back(r.price);
            if self.cities.day.is_multiple_of(MONTH) {
                if r.history.len() >= 30 {
                    r.history.remove(0);
                }
                r.history.push(round2(r.price));
            }
        }
    }

    /// Снять бумагу с торгов: держатели, включая биржу, получают `price` за акцию, заявки и
    /// вложения возвращаются. Своих акций у компании к этому времени уже нет.
    pub(crate) fn delist(&mut self, id: CompanyId, price: f64) {
        let stock = Stock::Public(id);
        if !self.exchange.listings.contains_key(&stock) {
            return;
        }
        for i in 0..self.companies.len() {
            self.settle_options(CompanyId(i as u32), Some(stock));
            let c = &mut self.companies[i];
            let p = &mut c.portfolio;
            let held = p.shares.remove(&stock).unwrap_or_default();
            p.orders.retain(|o| {
                if o.stock == stock && o.side == Side::Buy {
                    c.cash += o.cost();
                }
                o.stock != stock
            });
            p.offers.retain(|o| {
                if o.issuer == id {
                    c.cash += o.amount;
                }
                o.issuer != id
            });
            if held > 0 && price > 0.0 {
                let sum = f64::from(held) * price;
                c.cash += sum;
                c.notify(phrase!(
                    "Биржа: за {count} акций выплачено {sum}",
                    count = held,
                    sum = money(sum)
                ));
            }
        }
        if let Some(listing) = self.exchange.listings.remove(&stock) {
            self.exchange.cash += f64::from(listing.inventory) * price;
        }
    }
}
