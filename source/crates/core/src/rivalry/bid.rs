//! Скупка компании. Покупатель называет цену, и по ней же владелец может выкупить его пакет:
//! заниженная цена даёт дёшево отбиться, завышенную платит сам покупатель.

use super::{Bid, Story, World, YEAR};
use crate::CompanyStage;
use crate::company::CompanyId;
use crate::finance::{Reply, SHARES, Side, Stock, px};
use crate::format::money;
use crate::rounding::round2;
use di_lang::{Key, Phrase, date, num, phrase};

/// Пакет, с которого можно объявить скупку.
pub const BLOCK: u32 = 250_000;
/// Сколько дней у владельца, чтобы отбиться.
pub const BID_DAYS: u32 = 60;
/// Наименьшая надбавка к справедливой цене.
pub const PREMIUM: f64 = 1.2;
/// Сколько дней после отбитой скупки компанию не трогают.
pub const TRUCE_DAYS: u32 = YEAR;
/// Сделка с бумагой по случайной цене не должна защищать от скупки: выше этой доли оценки рынок не
/// учитывается.
const MARKET_CAP: f64 = 2.0;
/// Выше этого цену акции не назвать, как и в заявках.
const MAX_PRICE: f64 = 1e7;

impl World {
    /// Справедливая цена акции: рынок или капитал на акцию, что больше.
    pub fn fair_price(&self, target: CompanyId) -> f64 {
        let value = (self.net_worth(target) / f64::from(SHARES)).max(0.01);
        let market = self.exchange.listings.get(&Stock::Public(target));
        let price = market.map_or(value, |l| value.max(l.price.min(value * MARKET_CAP)));
        // проданные облигации в капитал не входят, а покупателю их возвращать
        (price - self.bonds_sold(target) / f64::from(SHARES)).max(0.01)
    }

    /// Наименьшая цена скупки, вверх до цента.
    pub fn least_bid(&self, target: CompanyId) -> f64 {
        (self.fair_price(target) * PREMIUM * 100.0).ceil() / 100.0
    }

    /// Можно ли сейчас скупать эту компанию, кроме проверки денег и цены.
    pub fn check_bid(&self, bidder: CompanyId, target: CompanyId) -> Result<(), Phrase> {
        let stock = Stock::Public(target);
        if bidder == target || !self.exchange.listings.contains_key(&stock) {
            return Err(phrase!("Скупить можно только чужое АО"));
        }
        let buyer = &self.companies[bidder.index()];
        if buyer.stage != CompanyStage::Public {
            return Err(phrase!("Поглощать другие компании может только АО"));
        }
        if buyer.portfolio.held(stock) < BLOCK {
            return Err(phrase!(
                "Нужен пакет от {share}% акций",
                share = num(super::part(BLOCK) * 100.0, 0)
            ));
        }
        if buyer.portfolio.margin > 0.0 {
            return Err(phrase!("Сначала погасите маржинальный долг"));
        }
        if self.companies[target.index()].away {
            return Err(phrase!("Владелец компании не в игре"));
        }
        if self.rivalry.by(bidder).is_some() {
            return Err(phrase!("Одна скупка уже идёт"));
        }
        if self.rivalry.against(target).is_some() {
            return Err(phrase!("Эту компанию уже скупают"));
        }
        if let Some(until) = self.rivalry.truce(target, self.cities.day) {
            return Err(phrase!(
                "Владелец недавно отбился: новая скупка — с {day}",
                day = date(until)
            ));
        }
        Ok(())
    }

    /// Объявить скупку: деньги за все остальные акции вносятся сразу и отозвать её нельзя.
    pub fn open_bid(&mut self, bidder: CompanyId, target: CompanyId, price: f64) -> Reply {
        let stock = Stock::Public(target);
        self.companies
            .get(target.index())
            .ok_or(Key("Компания не найдена"))?;
        self.check_bid(bidder, target)?;
        let least = self.least_bid(target);
        if !(0.01..=MAX_PRICE).contains(&price) || price < least - 0.005 {
            return Err(phrase!("Цена скупки — от {price}", price = px(least)));
        }
        let price = round2(price);
        // свои заявки на эти акции снимаются: пакет должен остаться у покупателя
        let own: Vec<_> = self.companies[bidder.index()]
            .portfolio
            .orders
            .iter()
            .filter(|o| o.stock == stock)
            .map(|o| o.id)
            .collect();
        let buyer = &self.companies[bidder.index()];
        let back = buyer.portfolio.orders.iter();
        let back = back.filter(|o| o.stock == stock && o.side == Side::Buy);
        let back: f64 = back.map(|o| o.cost()).sum();
        let held = buyer.portfolio.held(stock);
        let escrow = f64::from(SHARES - held) * price;
        if buyer.cash + back < escrow {
            return Err(phrase!(
                "Не хватает денег: за остальные акции нужно {escrow}",
                escrow = money(escrow)
            ));
        }
        for order in own {
            let _ = self.cancel_order(bidder, order);
        }
        // владелец больше не выкупает свои акции с рынка, см. `check_order`
        let orders = self.companies[target.index()].portfolio.orders.iter();
        let buying: Vec<_> = orders
            .filter(|o| o.stock == stock && o.side == Side::Buy)
            .map(|o| o.id)
            .collect();
        for order in buying {
            let _ = self.cancel_order(target, order);
        }
        self.companies[bidder.index()].cash -= escrow;
        let day = self.cities.day;
        let ends = day + BID_DAYS;
        self.rivalry.bids.push(Bid {
            bidder,
            target,
            price,
            escrow,
            started: day,
            ends,
        });
        let (by, company) = (self.name(bidder), self.name(target));
        let text = phrase!(
            "«{by}» скупает «{company}»: {price} за акцию, срок — {day}.",
            by = &by,
            company = &company,
            price = px(price),
            day = date(ends)
        );
        self.companies[target.index()].notify(text.clone());
        let story = Story::Bid {
            by: bidder,
            company: target,
        };
        self.tell(story, text);
        Ok(phrase!(
            "Скупка объявлена: внесено {escrow}, решится {day}",
            escrow = money(escrow),
            day = date(ends)
        ))
    }

    /// Сколько стоит владельцу отбиться: пакет покупателя по его же цене.
    pub fn repel_cost(&self, target: CompanyId) -> Option<f64> {
        let bid = self.rivalry.against(target)?;
        let held = self.companies[bid.bidder.index()]
            .portfolio
            .held(Stock::Public(target));
        Some(f64::from(held) * bid.price)
    }

    /// Владелец отбивается: выкупает пакет покупателя по объявленной цене.
    pub fn repel_bid(&mut self, target: CompanyId) -> Reply {
        let cost = self
            .repel_cost(target)
            .ok_or(Key("Вашу компанию никто не скупает"))?;
        let bid = *self.rivalry.against(target).expect("скупка найдена выше");
        let owner = &mut self.companies[target.index()];
        if owner.cash < cost {
            return Err(phrase!(
                "Не хватает денег: нужно {cost}",
                cost = money(cost)
            ));
        }
        let stock = Stock::Public(target);
        owner.cash -= cost;
        let raider = &mut self.companies[bid.bidder.index()];
        let held = raider.portfolio.shares.remove(&stock).unwrap_or_default();
        raider.cash += cost;
        *self.companies[target.index()]
            .portfolio
            .shares
            .entry(stock)
            .or_default() += held;
        self.drop_bids(|b| b.target == target);
        let day = self.cities.day;
        self.rivalry
            .truces
            .retain(|(c, until)| *c != target && *until > day);
        self.rivalry.truces.push((target, day + TRUCE_DAYS));
        let (by, company) = (self.name(bid.bidder), self.name(target));
        let text = phrase!(
            "«{company}» отбилась от «{by}»: выкупила пакет за {cost}.",
            company = &company,
            by = &by,
            cost = money(cost)
        );
        self.companies[bid.bidder.index()].notify(text.clone());
        let story = Story::Repelled {
            by: bid.bidder,
            company: target,
        };
        self.tell(story, text);
        Ok(phrase!(
            "Скупка отбита: пакет выкуплен за {cost}",
            cost = money(cost)
        ))
    }

    /// Снять скупки: внесённые деньги возвращаются покупателю.
    pub(super) fn drop_bids(&mut self, which: impl Fn(&Bid) -> bool) {
        for bid in self.rivalry.bids.extract_if(.., |b| which(b)) {
            self.companies[bid.bidder.index()].cash += bid.escrow;
        }
    }

    /// Чей срок вышел — та компания переходит покупателю. Пока владелец не в игре, срок стоит, но не
    /// вечно: иначе уходом из игры можно было бы навсегда запереть чужие деньги.
    pub(super) fn settle_bids(&mut self) {
        let day = self.cities.day;
        let gone = |w: &Self, b: &Bid| {
            w.companies[b.target.index()].away && b.ends >= b.started + 2 * BID_DAYS
        };
        let bids = self.rivalry.bids.iter().copied();
        let gone: Vec<_> = bids.filter(|b| gone(self, b)).collect();
        for bid in gone {
            let text = phrase!(
                "Скупка «{company}» снята: владелец давно не в игре. Вам вернулось {sum}.",
                company = self.name(bid.target),
                sum = money(bid.escrow)
            );
            self.companies[bid.bidder.index()].notify(text);
            self.drop_bids(|b| b.target == bid.target);
        }
        for bid in &mut self.rivalry.bids {
            if self.companies[bid.target.index()].away {
                bid.ends += 1;
            }
        }
        // поглощение снимает чужие скупки, поэтому список каждый раз читается заново
        while let Some(bid) = self.rivalry.bids.iter().find(|b| b.ends <= day).copied() {
            self.absorb(bid);
        }
    }

    pub(super) fn name(&self, id: CompanyId) -> Phrase {
        self.companies[id.index()].name.clone()
    }

    /// Деньги компании, внесённые за чужие акции.
    pub(crate) fn escrow(&self, id: CompanyId) -> f64 {
        self.rivalry.by(id).map_or(0.0, |b| b.escrow)
    }

    /// Пакет, под который объявлена скупка, продавать нельзя.
    pub(crate) fn locked(&self, id: CompanyId, stock: Stock) -> bool {
        let bid = self.rivalry.by(id);
        bid.is_some_and(|b| Stock::Public(b.target) == stock)
    }
}
