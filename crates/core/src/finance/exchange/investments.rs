//! Прямые вложения с согласия владельца и распределение прибыли.

use super::*;

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Investment {
    pub id: u64,
    pub issuer: CompanyId,
    pub amount: f64,
    pub count: u32,
}

impl World {
    pub fn incoming_offers(
        &self,
        issuer: CompanyId,
    ) -> impl Iterator<Item = (CompanyId, Investment)> + '_ {
        self.companies.iter().enumerate().flat_map(move |(i, c)| {
            c.portfolio
                .offers
                .iter()
                .filter(move |o| o.issuer == issuer)
                .map(move |&o| (CompanyId(i as u32), o))
        })
    }

    pub fn offer_investment(
        &mut self,
        investor: CompanyId,
        issuer: CompanyId,
        amount: f64,
        share: f64,
    ) -> Reply {
        if investor == issuer || !self.exchange.listings.contains_key(&Stock::Public(issuer)) {
            return Err("Вкладывать можно в чужие АО".into());
        }
        let amount = whole_amount(amount).ok_or("Сумма от $1 000")?;
        if !(0.001..=0.49).contains(&share) {
            return Err("Доля от 0,1% до 49%".into());
        }
        if self.incoming_offers(issuer).count() >= 20 {
            return Err("У владельца слишком много заявок".into());
        }
        let c = &mut self.companies[investor.index()];
        if c.cash < amount {
            return Err("Не хватает денег".into());
        }
        let count = (share * f64::from(SHARES)).floor() as u32;
        c.cash -= amount;
        c.portfolio.offers.push(Investment {
            id: self.exchange.next_id(),
            issuer,
            amount,
            count,
        });
        let note = format!("{} предлагает {} за {count} акций", c.name, money(amount));
        self.companies[issuer.index()].notify(note);
        Ok("Заявка отправлена. Деньги ждут ответа владельца".into())
    }

    pub fn cancel_investment(&mut self, id: CompanyId, offer: u64) -> Reply {
        let c = &mut self.companies[id.index()];
        let offers = &mut c.portfolio.offers;
        let i = offers
            .iter()
            .position(|o| o.id == offer)
            .ok_or("Заявка не найдена")?;
        c.cash += offers.remove(i).amount;
        Ok("Заявка отозвана, деньги возвращены".into())
    }

    pub fn respond_investment(&mut self, issuer: CompanyId, offer: u64, accept: bool) -> Reply {
        let (investor, o) = self
            .incoming_offers(issuer)
            .find(|(_, o)| o.id == offer)
            .ok_or("Заявка не найдена")?;
        let stock = Stock::Public(issuer);
        let owner = &mut self.companies[issuer.index()];
        if accept {
            if owner.stage != CompanyStage::Public
                || owner.portfolio.available(stock) < CONTROL + o.count
            {
                return Err("Контроль остаётся у владельца".into());
            }
            owner.portfolio.take(stock, o.count);
            owner.cash += o.amount;
        }
        let c = &mut self.companies[investor.index()];
        c.portfolio.offers.retain(|o| o.id != offer);
        if accept {
            *c.portfolio.shares.entry(stock).or_default() += o.count;
            c.notify(format!(
                "Биржа: вложение принято, получено {} акций",
                o.count
            ));
            self.publish(issuer);
            Ok("Вложение принято".into())
        } else {
            c.cash += o.amount;
            c.notify(format!(
                "Биржа: вложение отклонено, возвращено {}",
                money(o.amount)
            ));
            Ok("Заявка отклонена".into())
        }
    }

    pub fn set_dividend(&mut self, id: CompanyId, share: f64) -> Reply {
        let company = &mut self.companies[id.index()];
        if company.stage != CompanyStage::Public {
            return Err("Дивиденды платит АО".into());
        }
        if !(0.0..=1.0).contains(&share) {
            return Err("Доля прибыли от 0 до 100%".into());
        }
        company.portfolio.dividend = share;
        Ok(format!(
            "Дивиденды: {:.0}% месячной прибыли держателям акций",
            share * 100.0
        ))
    }

    pub(super) fn pay_dividends(&mut self, id: CompanyId) {
        let c = &self.companies[id.index()];
        let Some(month) = c.months.last().filter(|m| m.day == c.day) else {
            return;
        };
        let profit = (month.turnover.revenue - month.turnover.cost) * c.portfolio.dividend;
        if profit <= 0.0 {
            return;
        }
        let mut total = 0.0;
        for (i, holder) in self.companies.iter_mut().enumerate() {
            let count = holder.portfolio.held(Stock::Public(id));
            if i == id.index() || count == 0 {
                continue;
            }
            let amount = profit * f64::from(count) / f64::from(SHARES);
            total += amount;
            holder.cash += amount;
            holder.notify(format!(
                "Биржа: дивиденды {} за {count} акций",
                money(amount)
            ));
        }
        if total > 0.0 {
            let c = &mut self.companies[id.index()];
            c.spend(total);
            c.notify(format!("Биржа: выплачены дивиденды {}", money(total)));
        }
    }
}
