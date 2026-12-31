//! Встречные заявки исполняются по цене из книги, при равной цене — по очереди.

use super::*;
use di_lang::{Key, Phrase, money, phrase};

const SPREAD: f64 = 0.01;
pub const MAX_ORDERS: usize = 20;

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Buy,
    Sell,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Order {
    pub id: u64,
    pub stock: Stock,
    pub side: Side,
    pub count: u32,
    pub price: f64,
}

impl Order {
    pub fn cost(&self) -> f64 {
        f64::from(self.count) * self.price
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Limit,
    Margin,
    Liquidate,
}

impl crate::Company {
    /// Деньги покупателя уже в резерве, а акции продавца до сделки лежат в портфеле.
    fn fill_order(&mut self, order: Order, count: u32, amount: f64) {
        let orders = &mut self.portfolio.orders;
        let i = orders
            .iter()
            .position(|o| o.id == order.id)
            .expect("заявка из книги");
        orders[i].count -= count;
        if orders[i].count == 0 {
            orders.remove(i);
        }
        match order.side {
            Side::Buy => *self.portfolio.shares.entry(order.stock).or_default() += count,
            Side::Sell => {
                self.portfolio.take(order.stock, count);
                self.cash += amount;
                self.notify(phrase!(
                    "Биржа: продано {count} акций по {price}",
                    count,
                    price = px(order.price)
                ));
            }
        }
    }
}

impl World {
    /// Снимок одной стороны книги. Лучшие цены первыми.
    pub fn order_book(&self, stock: Stock, side: Side) -> Vec<(CompanyId, Order)> {
        let mut book = Vec::new();
        for (i, company) in self.companies.iter().enumerate() {
            for &o in &company.portfolio.orders {
                if o.stock == stock && o.side == side {
                    book.push((CompanyId(i as u32), o));
                }
            }
        }
        book.sort_unstable_by(|(_, a), (_, b)| {
            let price = match side {
                Side::Sell => a.price.total_cmp(&b.price),
                Side::Buy => b.price.total_cmp(&a.price),
            };
            price.then(a.id.cmp(&b.id))
        });
        book
    }

    pub fn ipo(&mut self, id: CompanyId, count: u32, price: f64) -> Reply {
        if self.companies[id.index()].stage != CompanyStage::Public {
            return Err(phrase!("Акции выпускает только АО"));
        }
        let value = self.net_worth(id) / f64::from(SHARES);
        if !(0.01..=1e7).contains(&price) || price > value + 0.005 || price < value * 0.5 {
            return Err(phrase!(
                "Цена размещения от {from} до {to}",
                from = px(value * 0.5),
                to = px(value)
            ));
        }
        let stock = Stock::Public(id);
        let portfolio = &self.companies[id.index()].portfolio;
        let free = if self.exchange.listings.contains_key(&stock) {
            portfolio.available(stock)
        } else {
            SHARES
        };
        if !(1..=free.saturating_sub(CONTROL)).contains(&count) {
            return Err(phrase!(
                "До лимита 49% можно выставить ещё {free} акций",
                free = free.saturating_sub(CONTROL)
            ));
        }
        if portfolio.orders.len() >= MAX_ORDERS {
            return Err(phrase!(
                "Не больше {max_orders} заявок",
                max_orders = MAX_ORDERS
            ));
        }
        self.publish(id);
        let message = self.order(id, stock, Side::Sell, count, price)?;
        self.exchange.listings.get_mut(&stock).unwrap().ipo = true;
        Ok(phrase!(
            "IPO: выставлено {count} акций по {price}. {message}",
            count,
            price = px(price),
            message
        ))
    }

    pub fn order(
        &mut self,
        id: CompanyId,
        stock: Stock,
        side: Side,
        count: u32,
        price: f64,
    ) -> Reply {
        self.trade(id, stock, side, count, price, Mode::Limit)
    }

    pub fn buy_on_margin(&mut self, id: CompanyId, stock: Stock, count: u32, price: f64) -> Reply {
        self.trade(id, stock, Side::Buy, count, price, Mode::Margin)
    }

    pub(crate) fn liquidate(&mut self, id: CompanyId, stock: Stock, count: u32) -> Reply {
        let price = self.exchange.listings[&stock].price * FIRE;
        self.trade(
            id,
            stock,
            Side::Sell,
            count,
            (price * 100.0).floor() / 100.0,
            Mode::Liquidate,
        )
    }

    pub fn cancel_order(&mut self, id: CompanyId, order: u64) -> Reply {
        let c = &mut self.companies[id.index()];
        let orders = &mut c.portfolio.orders;
        let index = orders
            .iter()
            .position(|o| o.id == order)
            .ok_or(Key("Заявка не найдена"))?;
        let o = orders.remove(index);
        if o.side == Side::Buy {
            c.cash += o.cost();
        }
        Ok(phrase!("Заявка снята"))
    }

    fn check_order(
        &self,
        id: CompanyId,
        stock: Stock,
        side: Side,
        count: u32,
        price: f64,
        mode: Mode,
    ) -> Result<f64, Phrase> {
        if !self.exchange.listings.contains_key(&stock) {
            return Err(phrase!("Компания не найдена"));
        }
        if !(1..=SHARES).contains(&count) {
            return Err(phrase!("От 1 до 1 000 000 акций"));
        }
        if mode != Mode::Liquidate && !(0.01..=1e7).contains(&price) {
            return Err(phrase!("Неверная цена"));
        }
        let price = round2(price);
        let cost = f64::from(count) * price;
        let c = &self.companies[id.index()];
        let p = &c.portfolio;
        let own = stock == Stock::Public(id);
        if mode == Mode::Limit && p.orders.len() >= MAX_ORDERS {
            return Err(phrase!(
                "Не больше {max_orders} заявок",
                max_orders = MAX_ORDERS
            ));
        }
        // иначе владелец на деньги компании, которая уходит, скупил бы акции и сам получил за них выплату
        if own && side == Side::Buy && self.rivalry.against(id).is_some() {
            return Err(phrase!("Пока компанию скупают, свои акции не выкупить"));
        }
        match side {
            Side::Buy if mode == Mode::Margin => {
                if own {
                    return Err(phrase!("Свои акции с плечом не покупают"));
                }
                if p.margin + cost > MARGIN_MAX * (self.holdings(id) + cost) {
                    return Err(phrase!("Плечо не больше ×2"));
                }
            }
            Side::Buy if c.cash < cost => {
                return Err(phrase!(
                    "Не хватает денег: нужно {cost}",
                    cost = money(cost)
                ));
            }
            Side::Sell if own && p.available(stock) < count + CONTROL => {
                return Err(phrase!(
                    "Контроль остаётся у владельца: продать можно до 49%"
                ));
            }
            Side::Sell if self.locked(id, stock) => {
                return Err(phrase!("Пока идёт скупка, этот пакет не продать"));
            }
            Side::Sell if p.available(stock) < count => {
                return Err(phrase!("Недостаточно свободных акций"));
            }
            _ => {}
        }
        Ok(price)
    }

    fn trade(
        &mut self,
        id: CompanyId,
        stock: Stock,
        side: Side,
        count: u32,
        price: f64,
        mode: Mode,
    ) -> Reply {
        let price = self.check_order(id, stock, side, count, price, mode)?;
        let opposite = if side == Side::Buy {
            Side::Sell
        } else {
            Side::Buy
        };
        let book = self.order_book(stock, opposite);
        let mut left = count;
        let mut paid = 0.0;
        let mut last = None;
        for (other, o) in book {
            if left == 0
                || id == other
                || (side == Side::Buy && o.price > price)
                || (side == Side::Sell && o.price < price)
            {
                break;
            }
            let n = left.min(o.count);
            let amount = f64::from(n) * o.price;
            self.companies[other.index()].fill_order(o, n, amount);
            last = Some(o.price);
            paid += amount;
            left -= n;
        }

        // Остаток забирает биржа, когда позволяет лимит. При ликвидации действует
        // скидка от цены до начала торгов, обычной покупки акций игроков биржей нет.
        let r = self.exchange.listings.get_mut(&stock).unwrap();
        let npc = matches!(stock, Stock::Npc(_));
        let ask = if npc { r.value } else { r.price } * (1.0 + SPREAD);
        let bid = if mode == Mode::Liquidate {
            r.price * FIRE
        } else {
            r.value * (1.0 - SPREAD)
        };
        if left > 0 && side == Side::Buy && ask <= price && r.inventory > 0 {
            let n = left.min(r.inventory);
            r.inventory -= n;
            let amount = f64::from(n) * ask;
            self.exchange.cash += amount;
            paid += amount;
            last = Some(ask);
            left -= n;
        } else if left > 0 && side == Side::Sell && (npc || mode == Mode::Liquidate) && bid >= price
        {
            r.inventory += left;
            let amount = f64::from(left) * bid;
            self.exchange.cash -= amount;
            paid += amount;
            last = Some(bid);
            left = 0;
        }
        let filled = count - left;
        let c = &mut self.companies[id.index()];
        let mut message = if let Some(last) = last {
            r.price = last;
            r.traded = true;
            let done = match side {
                Side::Buy => {
                    *c.portfolio.shares.entry(stock).or_default() += filled;
                    if mode == Mode::Margin {
                        c.portfolio.margin += paid;
                        self.exchange.cash -= paid;
                    } else {
                        c.cash -= paid;
                    }
                    Key("Куплено {n} акций по {price}")
                }
                Side::Sell => {
                    c.portfolio.take(stock, filled);
                    c.cash += paid;
                    Key("Продано {n} акций по {price}")
                }
            };
            let price = px(paid / f64::from(filled));
            Phrase::new(done.0, [("n", filled.into()), ("price", price.into())])
        } else if mode != Mode::Limit {
            return Err(phrase!("Сделок нет"));
        } else {
            phrase!("Сделок нет")
        };
        if left > 0 && mode == Mode::Limit {
            let order = Order {
                id: self.exchange.next_id(),
                stock,
                side,
                count: left,
                price,
            };
            if side == Side::Buy {
                c.cash -= order.cost();
            }
            c.portfolio.orders.push(order);
            message = message.then(phrase!(
                " · в книге {left} по {price}",
                left,
                price = px(price)
            ));
        }
        Ok(message)
    }
}
