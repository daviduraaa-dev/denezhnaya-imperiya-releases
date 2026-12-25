//! Государственные и корпоративные облигации. У АО одновременно один выпуск.
//! Проданный номинал определяется по портфелям владельцев.

use super::*;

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
        let amount = whole_amount(amount).ok_or("Сумма от $1 000")?;
        if !BOND_TERMS.contains(&months) {
            return Err("Неверный срок".into());
        }
        let c = &mut self.companies[id.index()];
        if c.cash < amount {
            return Err("Не хватает денег".into());
        }
        if c.portfolio.ofz.len() >= 10 {
            return Err("Не больше 10 выпусков ОФЗ".into());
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
        Ok(format!(
            "ОФЗ на {months} мес.: {}, купон {:.2}% годовых",
            money(amount),
            coupon * 100.0
        ))
    }

    pub fn sell_ofz(&mut self, id: CompanyId, bond: u64) -> Reply {
        let c = &mut self.companies[id.index()];
        let bonds = &mut c.portfolio.ofz;
        let pos = bonds
            .iter()
            .position(|b| b.id == bond)
            .ok_or("ОФЗ не найдены")?;
        let amount = bonds.remove(pos).amount * 0.99;
        self.exchange.cash -= amount;
        c.cash += amount;
        Ok(format!("ОФЗ проданы: {}", money(amount)))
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
                c.notify(format!("Биржа: ОФЗ погашены — {}", money(amount)));
            }
            self.exchange.cash -= coupon;
            c.earn(coupon);
        }
    }

    pub fn issue_bond(&mut self, id: CompanyId, amount: f64, coupon: f64, months: u32) -> Reply {
        let c = &self.companies[id.index()];
        if c.stage != CompanyStage::Public {
            return Err("Облигации выпускает АО".into());
        }
        if c.portfolio.issue.is_some() {
            return Err("Сначала погасите текущий выпуск".into());
        }
        let cap = (self.net_worth(id) * 0.5).floor();
        if !(100_000.0..=cap).contains(&amount) {
            return Err(format!(
                "Выпуск от $100 000 до половины капитала ({})",
                money(cap)
            ));
        }
        if !(0.01..=0.3).contains(&coupon) {
            return Err("Купон от 1% до 30%".into());
        }
        if !BOND_TERMS.contains(&months) {
            return Err("Неверный срок".into());
        }
        let amount = amount.floor();
        self.companies[id.index()].portfolio.issue = Some(BondIssue {
            amount,
            coupon,
            months,
            left: months,
            next: c.day + MONTH,
        });
        Ok(format!(
            "Выпуск облигаций: {} на {months} мес., купон {:.1}%",
            money(amount),
            coupon * 100.0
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
            return Err("Свои облигации не покупают".into());
        }
        let issue = self
            .companies
            .get(issuer.index())
            .and_then(|c| c.portfolio.issue)
            .ok_or("У компании нет облигаций в продаже")?;
        let amount = whole_amount(amount).ok_or("Сумма от $1 000")?;
        if self.bonds_sold(issuer) + amount > issue.amount {
            return Err("Столько облигаций в выпуске уже нет".into());
        }
        let c = &mut self.companies[id.index()];
        if c.cash < amount {
            return Err("Не хватает денег".into());
        }
        c.cash -= amount;
        *c.portfolio.bonds.entry(issuer).or_default() += amount;
        let owner = &mut self.companies[issuer.index()];
        owner.cash += amount;
        owner.notify(format!(
            "Биржа: куплены ваши облигации на {}",
            money(amount)
        ));
        Ok(format!("Куплены облигации на {}", money(amount)))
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
            owner.notify(format!(
                "Биржа: дефолт по облигациям, рейтинг −{DEFAULT_PENALTY}"
            ));
        } else {
            owner.cash -= due;
            owner.turnover.cost += coupon;
            if last {
                owner.notify("Биржа: выпуск облигаций погашен".into());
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
                holder.notify("Биржа: дефолт, облигации списаны".into());
            } else {
                let pay = due * amount / sold;
                holder.cash += pay;
                let what = if last {
                    "погашение и купон"
                } else {
                    "купон"
                };
                holder.notify(format!("Биржа: {what} по облигациям {}", money(pay)));
            }
            if last || defaulted {
                holder.portfolio.bonds.remove(&id);
            }
        }
    }
}
