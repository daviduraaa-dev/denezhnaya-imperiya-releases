//! Деньги ботов: стадии, биржа, банки, дивиденды и поглощения.
//!
//! Всё — обычными командами, с теми же проверками, что у игрока. Сила меняет качество: сильный
//! сравнивает доходность, следит за ценой и защищается, слабый платит лишнее, занимает не вовремя и
//! чаще сдаётся. Тактика меняет смелость: сколько акций продать, сколько занять, сколько отложить.

use std::collections::BTreeMap;

use super::{Bot, MAX_BUILDINGS, Strength, Tactic};
use crate::company::{Company, CompanyId};
use crate::country::Country;
use crate::economy::{Purpose, World};
use crate::finance::{
    Bank, CONTROL, LOAN_TERMS, MAX_DEPOSITS, MONTH, National, Npc, SHARES, Side, Stock, ofz_rate,
};
use crate::random::Random;
use crate::rivalry::{BLOCK, YEAR};
use crate::rounding::round2;
use crate::{Command, CompanyStage, command::Finance};

/// Акция в продаже: цена, количество и продавец.
type Ask = (f64, u32, CompanyId);

/// Биржа на день, общая для всех ботов.
pub(super) struct Floor {
    /// Капитал каждой компании.
    worth: Vec<f64>,
    /// Продажа акций компаний, от дешёвых к дорогим.
    asks: BTreeMap<CompanyId, Vec<Ask>>,
    /// Облигации компаний: издатель, сколько осталось и купон.
    bonds: Vec<(CompanyId, f64, f64)>,
}

impl Floor {
    pub(super) fn new(world: &World) -> Self {
        let ids = (0..world.companies.len() as u32).map(CompanyId);
        let mut asks: BTreeMap<_, Vec<Ask>> = BTreeMap::new();
        let mut bonds = Vec::new();
        for (id, c) in ids.clone().zip(&world.companies) {
            for o in &c.portfolio.orders {
                if let (Stock::Public(of), Side::Sell) = (o.stock, o.side) {
                    asks.entry(of).or_default().push((o.price, o.count, id));
                }
            }
            if let Some(issue) = c.portfolio.issue.filter(|_| !c.away) {
                let left = issue.amount - world.bonds_sold(id);
                if left >= 1000.0 {
                    bonds.push((id, left, issue.coupon));
                }
            }
        }
        for list in asks.values_mut() {
            list.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        Self {
            worth: ids.map(|id| world.net_worth(id)).collect(),
            asks,
            bonds,
        }
    }

    pub(super) fn worth(&self, id: CompanyId) -> f64 {
        self.worth[id.index()]
    }

    /// Капитал на акцию.
    fn value(&self, id: CompanyId) -> f64 {
        (self.worth[id.index()] / f64::from(SHARES)).max(0.01)
    }
}

/// Какую часть компании бот готов продать.
fn float(tactic: Tactic) -> u32 {
    match tactic {
        Tactic::Aggressive => SHARES - CONTROL,
        Tactic::Moderate => 420_000,
        Tactic::Passive => 330_000,
    }
}

/// Компанию моложе боты не скупают.
const YOUNG: u32 = 2 * YEAR;
/// Перерыв между поглощениями одного бота.
const DIGEST: u32 = 3 * YEAR;

/// Платёж в месяц на доллар кредита на пять лет, с запасом.
const MONTHLY: f64 = 0.024;

/// Во сколько раз дороже наименьшей цены бот готов скупать, чтобы владелец не отбился.
const MAX_RAISE: f64 = 2.6;

/// Прибыль компании за последний месяц.
fn profit(company: &Company) -> f64 {
    let month = company.months.last();
    month.map_or(0.0, |m| m.turnover.revenue - m.turnover.cost)
}

struct Desk<'a> {
    country: &'a Country,
    world: &'a World,
    floor: &'a Floor,
    bot: &'a Bot,
    me: &'a Company,
    rng: Random,
    /// Сколько денег ещё не разошлось по командам этого дня.
    cash: f64,
    plan: &'a mut Vec<Command>,
}

/// Решения о деньгах. Возвращает, сколько останется на стройку.
pub(super) fn decide(
    country: &Country,
    world: &World,
    floor: &Floor,
    bot: &Bot,
    plan: &mut Vec<Command>,
) -> f64 {
    let me = &world.companies[bot.company.index()];
    let part = u64::from(bot.company.0) | 1 << 33;
    let mut desk = Desk {
        country,
        world,
        floor,
        bot,
        me,
        rng: Purpose::Bots.random(world.seed, world.cities.day, part),
        cash: me.cash,
        plan,
    };
    desk.think()
}

impl Desk<'_> {
    fn think(&mut self) -> f64 {
        let next = self.me.stage.next();
        if next.is_some_and(|s| self.worth() >= s.def().need) {
            self.act(Finance::UpgradeStage);
        }
        self.answer_offers();
        if self.world.rivalry.against(self.bot.company).is_some() {
            return self.defend();
        }
        if self.cash < 0.0 || self.me.credit.loans.iter().any(|l| l.missed > 0) {
            self.raise(self.me.debt() * 1.1);
            return self.cash;
        }
        let public = self.me.stage == CompanyStage::Public;
        // деньги копятся на скупку
        let saving = public && self.hunt();
        // остальное — примерно раз в месяц
        if self.rng.number() * f64::from(MONTH) < f64::from(self.bot.strength.interval()) {
            self.tidy();
            if public {
                self.sell_shares();
                self.issue();
                self.collect();
            }
            self.loans();
            self.save();
        }
        // строить уже некуда: улучшения подождут, деньги нужнее для скупок
        let full = public && self.me.buildings.len() >= MAX_BUILDINGS;
        match (saving, full) {
            (true, _) => 0.0,
            (_, true) => self.cash * 0.35,
            _ => self.cash,
        }
    }

    fn act(&mut self, deal: Finance) {
        self.plan.push(Command::Finance(deal));
    }

    fn worth(&self) -> f64 {
        self.floor.worth[self.bot.company.index()]
    }

    fn by_strength<T>(&self, weak: T, medium: T, strong: T) -> T {
        match self.bot.strength {
            Strength::Weak => weak,
            Strength::Medium => medium,
            Strength::Strong => strong,
        }
    }

    fn by_tactic<T>(&self, aggressive: T, moderate: T, passive: T) -> T {
        match self.bot.tactic {
            Tactic::Aggressive => aggressive,
            Tactic::Moderate => moderate,
            Tactic::Passive => passive,
        }
    }

    fn profit(&self) -> f64 {
        profit(self.me)
    }

    /// Предложения о вложениях: продать дорого можно, отдать крупный пакет дёшево — нет.
    fn answer_offers(&mut self) {
        let id = self.bot.company;
        let value = self.floor.value(id);
        let mut free = self.me.portfolio.available(Stock::Public(id));
        let offers: Vec<_> = self.world.incoming_offers(id).collect();
        for (from, offer) in offers {
            let held = self.world.companies[from.index()]
                .portfolio
                .held(Stock::Public(id));
            let big = held + offer.count >= BLOCK;
            let fair = match (big, self.bot.strength) {
                (_, Strength::Weak) => 0.95,
                (false, _) => 1.05,
                (true, Strength::Medium) => 1.25,
                (true, Strength::Strong) => 1.6,
            };
            let price = offer.amount / f64::from(offer.count.max(1));
            let yes = price >= value * fair && free >= CONTROL + offer.count;
            if yes {
                free -= offer.count;
                self.cash += offer.amount;
            }
            self.act(Finance::Respond(offer.id, yes));
        }
    }

    /// Собрать деньги, пока их меньше `need`: вклады, ОФЗ, чужие акции, затем кредит.
    fn raise(&mut self, need: f64) {
        let me = self.me;
        for d in &me.credit.deposits {
            if self.cash >= need {
                return;
            }
            self.act(Finance::Withdraw(d.id));
            self.cash += d.paid_in;
        }
        for b in &me.portfolio.ofz {
            if self.cash >= need {
                return;
            }
            self.act(Finance::SellOfz(b.id));
            self.cash += b.amount * 0.99;
        }
        for (&stock, listing) in &self.world.exchange.listings {
            let n = me.portfolio.available(stock);
            if n == 0 || stock == Stock::Public(self.bot.company) {
                continue;
            }
            if self.cash >= need {
                return;
            }
            // корпорации биржа выкупает сразу, акции компаний ждут покупателя
            let price = match stock {
                Stock::Npc(_) => listing.value * 0.98,
                Stock::Public(of) => self.floor.value(of) * 0.95,
            };
            let price = (price * 100.0).floor().max(1.0) / 100.0;
            self.act(Finance::Order(stock, Side::Sell, n, price));
            if matches!(stock, Stock::Npc(_)) {
                self.cash += f64::from(n) * price;
            }
        }
        if self.cash < need {
            self.borrow(need - self.cash, 60);
        }
    }

    /// Занять до `amount` в лучшем для бота банке. Слабый идёт в первый попавшийся.
    fn borrow(&mut self, amount: f64, months: u32) {
        let id = self.bot.company;
        let banks = [
            Bank::State,
            Bank::National(National::Trade),
            Bank::National(National::Savings),
            Bank::National(National::Industry),
            Bank::National(National::Express),
        ];
        let terms = banks.iter();
        let terms = terms.filter_map(|&b| self.world.bank_terms(self.country, id, b).ok());
        let mut open: Vec<_> = terms
            .filter(|t| t.no_loan.is_none() && t.limit >= 10_000.0)
            .filter_map(|t| Some((t.bank, t.loan?, t.limit)))
            .collect();
        if open.is_empty() {
            return;
        }
        if self.bot.strength == Strength::Weak {
            self.rng.shuffle(&mut open);
        } else {
            // сначала те, кто даст нужное, среди них — самый дешёвый
            open.sort_by(|a, b| {
                let short = |x: &(Bank, f64, f64)| x.2 < amount;
                short(a).cmp(&short(b)).then(a.1.total_cmp(&b.1))
            });
        }
        let (bank, _, limit) = open[0];
        let amount = amount.min(limit).floor();
        if amount >= 10_000.0 {
            self.act(Finance::Borrow(bank, amount, months));
            self.cash += amount;
        }
    }

    /// Отбить скупку. Решение одно на всю скупку: бот не передумывает каждый день.
    fn defend(&mut self) -> f64 {
        let id = self.bot.company;
        let Some(bid) = self.world.rivalry.against(id) else {
            return self.cash;
        };
        let cost = self.world.repel_cost(id).unwrap_or(f64::MAX);
        let part = u64::from(id.0) | 1 << 34;
        let will = Purpose::Bots
            .random(self.world.seed, bid.started, part)
            .number();
        let fights = will < self.by_strength(0.35, 0.7, 0.93)
            && (self.bot.strength != Strength::Strong || bid.price < self.floor.value(id) * 3.0);
        if !fights {
            // слишком хорошая цена или растерянность: дела идут как обычно
            return self.cash.max(0.0) * 0.5;
        }
        self.raise(cost);
        if self.cash >= cost {
            self.act(Finance::Repel);
            self.cash -= cost;
            return self.cash;
        }
        // денег пока не хватает: не тратить ничего
        0.0
    }

    /// Чужие АО, в которых у бота есть пакет: сначала самый крупный.
    fn stakes(&self) -> Vec<(CompanyId, u32)> {
        let mut list: Vec<_> = self
            .me
            .portfolio
            .shares
            .iter()
            .filter_map(|(s, &n)| match *s {
                Stock::Public(t) if t != self.bot.company => Some((t, n)),
                _ => None,
            })
            .collect();
        list.sort_by_key(|&(t, n)| (std::cmp::Reverse(n), t));
        list
    }

    /// Объявить скупку, если пакет собран. `true` — деньги на неё копятся.
    fn hunt(&mut self) -> bool {
        let id = self.bot.company;
        if self.world.rivalry.by(id).is_some() || self.digests() {
            return false;
        }
        for (target, held) in self.stakes() {
            if held < BLOCK || self.world.check_bid(id, target).is_err() || self.spares(target) {
                continue;
            }
            // слабый переплачивает: за такую цену от него труднее отбиться, но и стоит она дороже
            let extra = self.by_strength(1.4, 1.15, 1.03);
            let least = self.world.least_bid(target);
            let need = f64::from(SHARES - held) * least;
            let mut price = least * self.rng.range(1.0, extra);
            if !self.is_weak() {
                // у владельца есть деньги на выкуп: назвать цену, при которой их не хватит
                let owner = &self.world.companies[target.index()];
                let saved: f64 = owner.credit.deposits.iter().map(|d| d.paid_in).sum();
                let mut most = MAX_RAISE;
                let mut funds = owner.cash.max(0.0) + saved;
                // человек смотрит и на то, сколько владельцу даст банк
                if !self.world.is_bot(id) {
                    most = 5.0;
                    funds += self.floor.worth(target).max(0.0) * 0.8;
                }
                price = price.max((funds * 1.3 / f64::from(held)).min(least * most));
            }
            let price = price.min(self.cash / f64::from(SHARES - held));
            if price >= least {
                let price = (price * 100.0).floor() / 100.0;
                self.act(Finance::Bid(target, price.max(least)));
                self.cash -= f64::from(SHARES - held) * price;
                return false;
            }
            // остальное — вклады, бумаги и кредит, который вернёт прибыль обеих компаний
            let own = self.liquid();
            let debt = (need - own).max(0.0);
            let income = self.profit() + profit(&self.world.companies[target.index()]) * 0.8;
            let safe = self.bot.strength != Strength::Strong || debt * MONTHLY <= income;
            let reach = own + self.credit() * self.by_tactic(0.9, 0.6, 0.3);
            if need <= reach && safe {
                self.raise(need * 1.02);
                return true;
            }
            if need <= reach * 1.3 {
                return true;
            }
        }
        false
    }

    /// Сколько сейчас даст самый щедрый банк.
    fn credit(&self) -> f64 {
        let banks = [National::Industry, National::Trade, National::Express];
        let terms = banks.map(|b| {
            let terms = self
                .world
                .bank_terms(self.country, self.bot.company, Bank::National(b));
            terms.map_or(0.0, |t| if t.no_loan.is_none() { t.limit } else { 0.0 })
        });
        terms.into_iter().fold(0.0, f64::max)
    }

    /// Молодые компании боты не скупают. За игрока в прогонах этих двух ограничений нет.
    fn spares(&self, target: CompanyId) -> bool {
        self.world.is_bot(self.bot.company) && self.world.companies[target.index()].day < YOUNG
    }

    /// Недавно купленное ещё осваивается: иначе один бот за несколько лет съел бы всех.
    fn digests(&self) -> bool {
        let id = self.bot.company;
        let mine = self.world.rivalry.fates.iter().filter(|f| f.by == Some(id));
        let last = mine.map(|f| f.day).max();
        self.world.is_bot(id) && last.is_some_and(|day| self.world.cities.day < day + DIGEST)
    }

    /// Деньги, вклады, ОФЗ и акции корпораций.
    fn liquid(&self) -> f64 {
        let me = self.me;
        let npc = |(s, n): (&Stock, &u32)| match s {
            Stock::Npc(_) => self.world.exchange.listings[s].value * f64::from(*n),
            Stock::Public(_) => 0.0,
        };
        self.cash
            + me.credit.deposits.iter().map(|d| d.paid_in).sum::<f64>()
            + me.portfolio.ofz.iter().map(|b| b.amount).sum::<f64>()
            + me.portfolio.shares.iter().map(npc).sum::<f64>()
    }

    /// Снять старые заявки: цены за месяц изменились.
    fn tidy(&mut self) {
        for o in &self.me.portfolio.orders {
            self.act(Finance::Cancel(o.id));
            if o.side == Side::Buy {
                self.cash += o.cost();
            }
        }
        for o in &self.me.portfolio.offers {
            self.act(Finance::CancelOffer(o.id));
            self.cash += o.amount;
        }
    }

    /// Выпустить свои акции и назначить дивиденды.
    fn sell_shares(&mut self) {
        let id = self.bot.company;
        let own = Stock::Public(id);
        if self.me.portfolio.dividend == 0.0 {
            self.act(Finance::Dividend(self.by_tactic(0.1, 0.2, 0.3)));
        }
        // у кого-то уже крупный пакет: дальше продавать опасно
        let others = self.world.companies.iter().enumerate();
        let largest = others
            .filter(|&(i, _)| i != id.index())
            .map(|(_, c)| c.portfolio.held(own))
            .max();
        let alarm = self.by_strength(u32::MAX, 200_000, 150_000);
        let sold = SHARES - self.me.portfolio.held(own).min(SHARES);
        let left = float(self.bot.tactic).saturating_sub(sold);
        if largest.unwrap_or(0) >= alarm || left == 0 {
            return;
        }
        let count = left.min(self.rng.integer(8, 15) as u32 * 10_000);
        // слабый продаёт себя дёшево
        let price = self.floor.value(id) * self.by_strength(0.8, 0.93, 0.985);
        let price = (price * 100.0).floor().max(1.0) / 100.0;
        self.act(Finance::Ipo(count, price));
    }

    /// Выпуск облигаций: деньги на рост дешевле, чем в банке.
    fn issue(&mut self) {
        let p = &self.me.portfolio;
        let wants = self.rng.number() < self.by_tactic(0.2, 0.1, 0.03);
        if p.issue.is_some() || !wants || self.worth() < 20e6 || self.profit() <= 0.0 {
            return;
        }
        let amount = (self.worth() * 0.1).floor();
        let coupon = self.me.credit.key + self.by_strength(0.06, 0.035, 0.025);
        self.act(Finance::Issue(amount, coupon.clamp(0.01, 0.3), 36));
    }

    /// Акции компаний: один пакет бот собирает под скупку, остальные держит ради роста и продаёт.
    fn collect(&mut self) {
        let id = self.bot.company;
        let stakes = self.stakes();
        let mut goal = self.goal(&stakes);
        // пакет давно не растёт: продать и освободить дорогу другому покупателю
        let stuck = |t| stakes.iter().any(|&(s, n)| s == t && n < BLOCK);
        if goal.is_some_and(stuck) && self.rng.number() < 0.07 {
            goal = None;
        }
        for &(target, held) in &stakes {
            if Some(target) == goal || held == 0 {
                continue;
            }
            let price = self.floor.value(target) * self.rng.range(1.05, 1.35);
            self.act(Finance::Order(
                Stock::Public(target),
                Side::Sell,
                held,
                round2(price).max(0.01),
            ));
        }
        let Some(goal) = goal else { return };
        self.ask_for_block(goal);
        let Some(asks) = self.floor.asks.get(&goal) else {
            return;
        };
        let limit = self.floor.value(goal) * self.by_strength(1.5, 1.25, 1.35);
        let mut budget = self.cash.max(0.0) * self.by_tactic(0.6, 0.4, 0.25);
        for &(price, count, seller) in asks {
            if price > limit || seller == id {
                continue;
            }
            let n = f64::from(count).min((budget / price).floor()) as u32;
            if n < 100 {
                break;
            }
            self.act(Finance::Order(Stock::Public(goal), Side::Buy, n, price));
            budget -= f64::from(n) * price;
            self.cash -= f64::from(n) * price;
        }
    }

    /// Попросить у владельца недостающее до пакета, с которого начинается скупка: за это платят дорого.
    fn ask_for_block(&mut self, goal: CompanyId) {
        let held = self.me.portfolio.held(Stock::Public(goal));
        let missing = BLOCK.saturating_sub(held);
        let owner = &self.world.companies[goal.index()].portfolio;
        let free = owner.available(Stock::Public(goal)).saturating_sub(CONTROL);
        if missing == 0 || free < missing || self.rng.number() > 0.35 {
            return;
        }
        // акция из доли берётся с округлением вниз
        let share = (f64::from(missing) + 0.5) / f64::from(SHARES);
        let extra = self.by_strength(1.7, 1.3, 1.62);
        let amount = (self.floor.value(goal) * extra * f64::from(missing)).ceil();
        if share >= 0.001 && amount <= self.cash * self.by_tactic(0.8, 0.6, 0.4) {
            self.act(Finance::Offer(goal, amount, share));
            self.cash -= amount;
        }
    }

    /// Какую компанию бот собирает: где пакет уже крупнее, иначе — посильную из тех, что продаются.
    fn goal(&mut self, stakes: &[(CompanyId, u32)]) -> Option<CompanyId> {
        let mine = self.worth();
        let day = self.world.cities.day;
        let able = |t: CompanyId| {
            let worth = self.floor.worth[t.index()];
            t != self.bot.company
                && worth <= mine * self.by_tactic(1.5, 0.9, 0.5)
                && !self.world.companies[t.index()].away
                && (self.world.is_bot(t) || !self.spares(t))
                && self.world.rivalry.truce(t, day).is_none()
        };
        if let Some(&(t, _)) = stakes.iter().find(|&&(t, _)| able(t)) {
            return Some(t);
        }
        let mut open: Vec<_> = self
            .floor
            .asks
            .keys()
            .copied()
            .filter(|&t| able(t))
            .collect();
        if self.bot.strength == Strength::Strong {
            // сильный берёт самую крупную из посильных
            open.sort_by(|a, b| {
                let worth = |t: &CompanyId| self.floor.worth[t.index()];
                worth(b).total_cmp(&worth(a))
            });
            return open.first().copied();
        }
        (!open.is_empty()).then(|| *self.rng.pick(&open))
    }

    /// Кредит на рост, когда дело прибыльно, и досрочное погашение, когда денег много.
    fn loans(&mut self) {
        let me = self.me;
        let worth = self.worth().max(0.0);
        if self.bot.strength != Strength::Weak
            && let Some(loan) = me
                .credit
                .loans
                .iter()
                .max_by(|a, b| a.rate.total_cmp(&b.rate))
            && self.cash > loan.balance * 4.0
        {
            self.act(Finance::Repay(loan.id, (loan.balance + loan.fee).ceil()));
            self.cash -= loan.balance + loan.fee;
            return;
        }
        let busy = me.credit.loans.len() >= self.by_strength(4, 2, 3);
        if busy || me.buildings.is_empty() || me.buildings.len() >= MAX_BUILDINGS {
            return;
        }
        let year = self.profit() * 12.0 / worth.max(1.0);
        // слабый занимает, даже когда дело стоит на месте
        let good = year > self.by_strength(-0.05, 0.05, me.credit.key + 0.06);
        if !good || self.cash > worth * 0.25 {
            return;
        }
        let room = worth * self.by_tactic(0.3, 0.15, 0.06);
        let terms = LOAN_TERMS[self.by_strength(0, 1, 2)];
        self.borrow(room, terms);
    }

    /// Свободные деньги: вклады, ОФЗ, облигации и акции корпораций.
    fn save(&mut self) {
        let me = self.me;
        let full = me.buildings.len() >= MAX_BUILDINGS;
        let share = if full {
            0.5
        } else {
            self.by_tactic(0.05, 0.15, 0.3)
        };
        let amount = (self.cash.max(0.0) * share).floor();
        if amount < 50_000.0 {
            return;
        }
        let key = me.credit.key;
        let deposits = me.credit.deposits.len() < MAX_DEPOSITS;
        let ofz = me.portfolio.ofz.len() < 10;
        let rated = |id: CompanyId| self.world.companies[id.index()].credit.rating >= 40.0;
        let bond = self.floor.bonds.iter().copied();
        let bond = bond
            .filter(|&(id, _, _)| id != self.bot.company && (self.is_weak() || rated(id)))
            .max_by(|a, b| a.2.total_cmp(&b.2));
        let choice = match self.bot.strength {
            // выгоднее всего: облигации компаний, потом ОФЗ и вклад; четверть — акции корпораций
            Strength::Strong if self.rng.number() < 0.25 => 3,
            Strength::Strong if bond.is_some_and(|b| b.2 > ofz_rate(key, 36)) => 2,
            Strength::Strong if ofz => 1,
            Strength::Strong => 0,
            _ => self.rng.integer(0, 3),
        };
        match choice {
            0 if deposits => {
                let bank = if self.is_weak() {
                    Bank::State
                } else {
                    Bank::National(National::Saver)
                };
                self.act(Finance::Deposit(bank, amount, 12));
            }
            1 if ofz => self.act(Finance::BuyOfz(amount, 36)),
            2 if bond.is_some() => {
                let (issuer, left, _) = bond.expect("проверено");
                self.act(Finance::BuyBond(issuer, amount.min(left).floor()));
            }
            3 => {
                let list = Npc::ALL.iter().map(|&n| Stock::Npc(n));
                let list: Vec<_> = list
                    .filter_map(|s| Some((s, self.world.exchange.listings.get(&s)?)))
                    .filter(|(_, l)| l.inventory > 0)
                    .collect();
                if list.is_empty() {
                    return;
                }
                let (stock, listing) = *self.rng.pick(&list);
                let price = round2(listing.value * 1.02).max(0.01);
                let n = f64::from(listing.inventory).min((amount / price).floor()) as u32;
                if n == 0 {
                    return;
                }
                // смелый и неопытный покупает в долг: на падении это и губит
                if self.is_weak() && self.bot.tactic == Tactic::Aggressive {
                    self.act(Finance::MarginBuy(stock, n, price));
                    return;
                }
                self.act(Finance::Order(stock, Side::Buy, n, price));
            }
            _ => return,
        }
        self.cash -= amount;
    }

    fn is_weak(&self) -> bool {
        self.bot.strength == Strength::Weak
    }
}
