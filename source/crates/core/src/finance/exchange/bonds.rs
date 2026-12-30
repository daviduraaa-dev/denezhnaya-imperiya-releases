//! Государственные и корпоративные облигации. У АО одновременно один выпуск.
//! Проданный номинал определяется по портфелям владельцев.

use super::*;
use di_lang::{Key, money, num, phrase};

pub const BOND_TERMS: [u32; 2] = [12, 36];
pub const DEFAULT_PENALTY: f64 = 20.0;

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Ofz {
    pub id: u64,
    pub amount: f64,
    pub coupon: f64,
    pub left: u32,
    pub next: u32,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct BondIssue {
    pub amount: f64,
    pub coupon: f64,
    pub months: u32,
    pub left: u32,
    pub next: u32,
}

pub fn ofz_rate(key: f64, months: u32) -> f64 {
    (key + if months >= 36 { 0.005 } else { -0.005 }).max(0.01)
}

impl World {
    pub fn buy_ofz(&mut self, id: CompanyId, amount: f64, months: u32) -> Reply {
        let amount = whole_amount(amount).ok_or(phrase!(
            "Сумма от {min}",
            min = money(crate::finance::MIN_AMOUNT)
        ))?;
        if !BOND_TERMS.contains(&months) {
            return Err(phrase!("Неверный срок"));
        }
        let c = &mut self.companies[id.index()];
        if c.cash < amount {
            return Err(phrase!("Не хватает денег"));
        }
        if c.portfolio.ofz.len() >= 10 {
            return Err(phrase!("Не больше 10 выпусков ОФЗ"));
        }
        let coupon = ofz_rate(c.credit.key, months);
        c.cash -= amount;
        self.exchange.cash += amount;
        c.portfolio.ofz.push(Ofz {
            id: self.exchange.next_id(),
            amount,
            coupon,
            left: months,
            next: c.day + MONTH,
        });
        Ok(phrase!(
            "ОФЗ на {months} мес.: {amount}, купон {coupon}% годовых",
            months,
            amount = money(amount),
            coupon = num(coupon * 100.0, 2)
        ))
    }

    pub fn sell_ofz(&mut self, id: CompanyId, bond: u64) -> Reply {
        let c = &mut self.companies[id.index()];
        let bonds = &mut c.portfolio.ofz;
        let pos = bonds
            .iter()
            .position(|b| b.id == bond)
            .ok_or(Key("ОФЗ не найдены"))?;
        let amount = bonds.remove(pos).amount * 0.99;
        self.exchange.cash -= amount;
        c.cash += amount;
        Ok(phrase!("ОФЗ проданы: {amount}", amount = money(amount)))
    }

    pub(super) fn service_ofz(&mut self, id: CompanyId) {
        let c = &mut self.companies[id.index()];
        for i in (0..c.portfolio.ofz.len()).rev() {
            let b = &mut c.portfolio.ofz[i];
            if c.day < b.next {
                continue;
            }
            b.next += MONTH;
            b.left -= 1;
            let coupon = b.amount * b.coupon / 12.0;
            if b.left == 0 {
                let amount = c.portfolio.ofz.remove(i).amount;
                self.exchange.cash -= amount;
                c.cash += amount;
                c.notify(phrase!(
                    "Биржа: ОФЗ погашены — {amount}",
                    amount = money(amount)
                ));
            }
            self.exchange.cash -= coupon;
            c.earn(coupon);
        }
    }

    pub fn issue_bond(&mut self, id: CompanyId, amount: f64, coupon: f64, months: u32) -> Reply {
        let c = &self.companies[id.index()];
        if c.stage != CompanyStage::Public {
            return Err(phrase!("Облигации выпускает АО"));
        }
        if c.portfolio.issue.is_some() {
            return Err(phrase!("Сначала погасите текущий выпуск"));
        }
        let cap = (self.net_worth(id) * 0.5).floor();
        if !(100_000.0..=cap).contains(&amount) {
            return Err(phrase!(
                "Выпуск от {min} до половины капитала ({cap})",
                min = money(100_000.0),
                cap = money(cap)
            ));
        }
        if !(0.01..=0.3).contains(&coupon) {
            return Err(phrase!("Купон от 1% до 30%"));
        }
        if !BOND_TERMS.contains(&months) {
            return Err(phrase!("Неверный срок"));
        }
        let amount = amount.floor();
        self.companies[id.index()].portfolio.issue = Some(BondIssue {
            amount,
            coupon,
            months,
            left: months,
            next: c.day + MONTH,
        });
        Ok(phrase!(
            "Выпуск облигаций: {amount} на {months} мес., купон {coupon}%",
            amount = money(amount),
            months,
            coupon = num(coupon * 100.0, 1)
        ))
    }

    pub fn bonds_sold(&self, issuer: CompanyId) -> f64 {
        self.companies
            .iter()
            .filter_map(|c| c.portfolio.bonds.get(&issuer))
            .sum()
    }

    pub fn buy_bond(&mut self, id: CompanyId, issuer: CompanyId, amount: f64) -> Reply {
        if id == issuer {
            return Err(phrase!("Свои облигации не покупают"));
        }
        let issue = self
            .companies
            .get(issuer.index())
            .and_then(|c| c.portfolio.issue)
            .ok_or(Key("У компании нет облигаций в продаже"))?;
        let amount = whole_amount(amount).ok_or(phrase!(
            "Сумма от {min}",
            min = money(crate::finance::MIN_AMOUNT)
        ))?;
        if self.bonds_sold(issuer) + amount > issue.amount {
            return Err(phrase!("Столько облигаций в выпуске уже нет"));
        }
        let c = &mut self.companies[id.index()];
        if c.cash < amount {
            return Err(phrase!("Не хватает денег"));
        }
        c.cash -= amount;
        *c.portfolio.bonds.entry(issuer).or_default() += amount;
        let owner = &mut self.companies[issuer.index()];
        owner.cash += amount;
        owner.notify(phrase!(
            "Биржа: куплены ваши облигации на {amount}",
            amount = money(amount)
        ));
        Ok(phrase!(
            "Куплены облигации на {amount}",
            amount = money(amount)
        ))
    }

    pub(super) fn service_bond(&mut self, id: CompanyId) {
        let owner = &self.companies[id.index()];
        let Some(mut b) = owner.portfolio.issue.filter(|b| owner.day >= b.next) else {
            return;
        };
        let sold = self.bonds_sold(id);
        let last = b.left == 1;
        let coupon = sold * b.coupon / 12.0;
        let due = coupon + if last { sold } else { 0.0 };
        let defaulted = sold > 0.0 && owner.cash < due;
        let owner = &mut self.companies[id.index()];
        b.next += MONTH;
        b.left -= 1;
        owner.portfolio.issue = (!last && !defaulted).then_some(b);
        if defaulted {
            owner.credit.rating -= DEFAULT_PENALTY;
            owner.notify(phrase!(
                "Биржа: дефолт по облигациям, рейтинг −{default_penalty}",
                default_penalty = DEFAULT_PENALTY
            ));
        } else {
            owner.cash -= due;
            owner.turnover.cost += coupon;
            if last {
                owner.notify(phrase!("Биржа: выпуск облигаций погашен"));
            }
        }
        if sold == 0.0 {
            return;
        }
        for holder in &mut self.companies {
            let Some(&amount) = holder.portfolio.bonds.get(&id) else {
                continue;
            };
            if defaulted {
                holder.notify(phrase!("Биржа: дефолт, облигации списаны"));
            } else {
                let pay = due * amount / sold;
                holder.cash += pay;
                let what = if last {
                    Key("погашение и купон")
                } else {
                    Key("купон")
                };
                holder.notify(phrase!(
                    "Биржа: {what} по облигациям {pay}",
                    what,
                    pay = money(pay)
                ));
            }
            if last || defaulted {
                holder.portfolio.bonds.remove(&id);
            }
        }
    }
}
