//! Маржинальный кредит и денежный расчёт опционов.

use super::*;

pub const MARGIN_MAX: f64 = 0.5;
pub const MARGIN_CALL: f64 = 0.3;
pub const MARGIN_SPREAD: f64 = 0.03;
pub const FIRE: f64 = 0.95;
pub const OPTION_DAYS: [u32; 2] = [30, 90];
pub const OPTION_STRIKES: [f64; 3] = [0.9, 1.0, 1.1];

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Contract {
    pub stock: Stock,
    pub kind: OptionKind,
    pub strike: f64,
    pub count: u32,
    pub expires: u32,
    pub premium: f64,
}

impl World {
    pub fn repay_margin(&mut self, id: CompanyId, amount: f64) -> Reply {
        let c = &mut self.companies[id.index()];
        if c.portfolio.margin <= 0.0 {
            return Err("Маржинального долга нет".into());
        }
        if !amount.is_finite() || amount <= 0.0 {
            return Err("Неверная сумма".into());
        }
        let pay = amount.min(c.portfolio.margin).min(c.cash);
        if pay <= 0.0 {
            return Err("Не хватает денег".into());
        }
        c.cash -= pay;
        c.portfolio.margin -= pay;
        self.exchange.cash += pay;
        Ok(format!("Маржинальный долг погашен на {}", money(pay)))
    }

    pub(super) fn service_margin(&mut self, id: CompanyId) {
        let c = &mut self.companies[id.index()];
        if c.portfolio.margin <= 0.0 {
            return;
        }
        let interest = c.portfolio.margin * (c.credit.key + MARGIN_SPREAD) / 360.0;
        c.portfolio.margin += interest;
        c.turnover.cost += interest;
        self.margin_call(id);
    }

    /// Ниже 30% собственного капитала продаём крупнейшие позиции до восстановления 50%.
    pub fn margin_call(&mut self, id: CompanyId) -> bool {
        let p = &self.companies[id.index()].portfolio;
        let value = self.holdings(id);
        if p.margin <= 0.0 || (value > 0.0 && (value - p.margin) / value >= MARGIN_CALL) {
            return false;
        }
        let mut positions: Vec<_> = p
            .shares
            .keys()
            .copied()
            .filter(|&s| s != Stock::Public(id) && p.available(s) > 0)
            .map(|s| {
                (
                    s,
                    self.exchange.listings[&s].price * f64::from(p.available(s)),
                )
            })
            .collect();
        positions.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut sold = 0.0;
        for (stock, _) in positions {
            let value = self.holdings(id);
            let c = &self.companies[id.index()];
            if c.portfolio.margin <= MARGIN_MAX * value {
                break;
            }
            let need = (c.portfolio.margin - MARGIN_MAX * value) / (FIRE - MARGIN_MAX);
            let price = self.exchange.listings[&stock].price;
            let count = c
                .portfolio
                .available(stock)
                .min((need / price.max(0.01)).ceil().max(1.0) as u32);
            let before = c.cash;
            if self.liquidate(id, stock, count).is_ok() {
                let c = &mut self.companies[id.index()];
                let got = c.cash - before;
                let pay = c.portfolio.margin.min(got);
                sold += got;
                c.cash -= pay;
                c.portfolio.margin -= pay;
                self.exchange.cash += pay;
            }
        }
        let c = &mut self.companies[id.index()];
        let p = &mut c.portfolio;
        if !p
            .shares
            .keys()
            .any(|&s| s != Stock::Public(id) && p.available(s) > 0)
        {
            c.cash -= p.margin;
            self.exchange.cash += p.margin;
            p.margin = 0.0;
        }
        c.notify(format!(
            "Биржа: маржин-колл, акции проданы на {}",
            money(sold)
        ));
        true
    }

    pub fn buy_option(
        &mut self,
        id: CompanyId,
        stock: Stock,
        kind: OptionKind,
        multiple: f64,
        days: u32,
        count: u32,
    ) -> Reply {
        let listing = self
            .exchange
            .listings
            .get(&stock)
            .ok_or("Компания не найдена")?;
        if !OPTION_DAYS.contains(&days) || !OPTION_STRIKES.contains(&multiple) {
            return Err("Неверный страйк или срок".into());
        }
        if !(1..=100_000).contains(&count) {
            return Err("От 1 до 100 000 акций".into());
        }
        let c = &mut self.companies[id.index()];
        if c.portfolio.options.len() >= 10 {
            return Err("Не больше 10 опционов".into());
        }
        let strike = round2(listing.price * multiple);
        let premium = kind.premium(
            listing.price,
            strike,
            f64::from(days) / 360.0,
            volatility(&listing.history),
        ) * f64::from(count);
        if premium <= 0.0 || c.cash < premium {
            return Err(format!("Премия {} — не хватает денег", money(premium)));
        }
        c.cash -= premium;
        self.exchange.cash += premium;
        let expires = c.day + days;
        c.portfolio.options.push(Contract {
            stock,
            kind,
            strike,
            count,
            expires,
            premium,
        });
        Ok(format!(
            "Опцион на {count} акций, страйк {}, премия {}",
            px(strike),
            money(premium)
        ))
    }

    /// При снятии бумаги с торгов досрочно рассчитываем только опционы на неё.
    pub(super) fn settle_options(&mut self, id: CompanyId, delisting: Option<Stock>) {
        let c = &mut self.companies[id.index()];
        for i in (0..c.portfolio.options.len()).rev() {
            let o = c.portfolio.options[i];
            if delisting.map_or(c.day >= o.expires, |stock| o.stock == stock) {
                let price = self.exchange.listings[&o.stock].price;
                let pay = o.kind.payoff(price, o.strike) * f64::from(o.count);
                c.portfolio.options.remove(i);
                c.cash += pay;
                self.exchange.cash -= pay;
                c.notify(format!("Биржа: опцион исполнен, выплата {}", money(pay)));
            }
        }
    }
}
