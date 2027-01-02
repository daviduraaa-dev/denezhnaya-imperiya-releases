//! Деньги ботов: стадии, биржа, банки, дивиденды и поглощения.
//!
//! Всё — обычными командами, с теми же проверками, что у игрока. Решения у всех ботов одинаково
//! хорошие, а сила меняет только их частоту. У сильного свой вкус: откуда брать деньги, когда
//! становиться АО и кого скупать. Тактика меняет смелость: сколько акций продать, сколько занять,
//! сколько отложить.

use std::collections::BTreeMap;

use super::{Bot, GOOD, MAX_BUILDINGS, Matter, SMALL, Tactic};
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

/// Акция в продаже: цена, количество и продавец; `None` — запас биржи.
type Ask = (f64, u32, Option<CompanyId>);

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
                    asks.entry(of)
                        .or_default()
                        .push((o.price, o.count, Some(id)));
                }
            }
            if let Some(issue) = c.portfolio.issue.filter(|_| !c.away) {
                let left = issue.amount - world.bonds_sold(id);
                if left >= 1000.0 {
                    bonds.push((id, left, issue.coupon));
                }
            }
        }
        // у корпорации, ставшей компанией, часть акций осталась у биржи; мелочь меньше 100 не берут
        for (&stock, listing) in &world.exchange.listings {
            if let (Stock::Public(of), 100..) = (stock, listing.inventory) {
                let price = (listing.ask(false) * 100.0).ceil() / 100.0;
                let list = asks.entry(of).or_default();
                list.push((price, listing.inventory, None));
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
/// Сколько акций бот просит за раз, когда пакет для скупки уже есть.
const STEP: u32 = 50_000;
/// Чужой пакет, при котором бот перестаёт продавать свои акции.
const ALARM: u32 = 150_000;
/// Перерыв между поглощениями одного бота.
const DIGEST: u32 = 3 * YEAR;

/// Прибыль в месяц, при которой доллар кредита на пять лет не опасен: два платежа.
const MONTHLY: f64 = 0.048;

/// Сколько своего капитала бот готов переплатить сверх стоимости чужой компании: победа дорога, но
/// разориться ради неё нельзя. За последнего соперника отдают больше: дальше беречь деньги незачем.
const OVERPAY: f64 = 0.6;
const LAST_OVERPAY: f64 = 0.9;
/// Запас сверх всего, что владелец соберёт на защиту: за 60 дней он ещё заработает.
const SURE: f64 = 1.1;

/// Прибыль компании за последний месяц, без вложений в рост.
fn profit(company: &Company) -> f64 {
    let daily = company.journal.daily(MONTH as usize);
    daily.unwrap_or_default() * f64::from(MONTH)
}

/// Бумаги и кредиты пересматриваются в среднем раз в столько решений.
const REVIEW: f64 = 15.0;
/// Капитал, при котором самый осторожный из сильных становится АО, в долях необходимого.
const LATEST: f64 = 4.0;

/// Откуда бот охотнее берёт деньги на рост.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Banks,
    Bonds,
    Shares,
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
        if next.is_some_and(|s| self.worth() >= s.def().need * self.patience(s)) {
            self.act(Finance::UpgradeStage);
        }
        self.answer_offers();
        if self.world.rivalry.against(self.bot.company).is_some() {
            return self.defend();
        }
        let public = self.me.stage == CompanyStage::Public;
        if self.cash < 0.0 || self.me.credit.loans.iter().any(|l| l.missed > 0) {
            self.raise(self.me.debt() * 1.1);
            // в долг больше не дадут: остаются свои акции, а стройка ждёт расчёта с банком
            if public {
                self.tidy();
                self.sell_shares();
            }
            return 0.0;
        }
        // деньги копятся на скупку
        let saving = public && self.hunt();
        if self.rng.number() * REVIEW < 1.0 {
            self.tidy();
            if public {
                self.sell_shares();
                self.issue();
                self.collect();
            }
            self.loans();
            if self.worth() >= SMALL {
                self.save();
            }
        }
        // маленькому делу деньги нужнее в работе
        if self.worth() < SMALL {
            self.gather(f64::MAX);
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

    fn taste(&self, matter: Matter) -> Option<f64> {
        self.bot.taste(self.world.seed, matter)
    }

    /// Во сколько раз больше необходимого должен стать капитал. АО даёт дешёвые деньги, но и скупить
    /// его можно, поэтому сильные выходят на биржу в разное время — но не позже первого года.
    fn patience(&self, next: CompanyStage) -> f64 {
        match self.taste(Matter::Public) {
            Some(taste) if next == CompanyStage::Public && self.me.day < YEAR => {
                1.0 + taste * (LATEST - 1.0)
            }
            _ => 1.0,
        }
    }

    fn source(&self) -> Option<Source> {
        let taste = self.taste(Matter::Money)?;
        Some(match (taste * 3.0) as u32 {
            0 => Source::Banks,
            1 => Source::Bonds,
            _ => Source::Shares,
        })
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
            let fair = if big { 1.6 } else { 1.05 };
            let price = offer.amount / f64::from(offer.count.max(1));
            let yes = price >= value * fair && free >= CONTROL + offer.count;
            if yes {
                free -= offer.count;
                self.cash += offer.amount;
            }
            self.act(Finance::Respond(offer.id, yes));
        }
    }

    /// Собрать деньги, пока их меньше `need`: свои, затем кредит.
    fn raise(&mut self, need: f64) {
        self.gather(need);
        if self.cash < need {
            self.borrow(need - self.cash, 60);
        }
    }

    /// Вернуть на счёт вклады, ОФЗ и чужие акции, пока денег меньше `need`.
    fn gather(&mut self, need: f64) {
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
    }

    /// Занять до `amount` в лучшем для бота банке.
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
        // сначала те, кто даст нужное, среди них — самый дешёвый
        open.sort_by(|a, b| {
            let short = |x: &(Bank, f64, f64)| x.2 < amount;
            short(a).cmp(&short(b)).then(a.1.total_cmp(&b.1))
        });
        let (bank, _, limit) = open[0];
        let amount = amount.min(limit).floor();
        if amount >= 10_000.0 {
            self.act(Finance::Borrow(bank, amount, months));
            self.cash += amount;
        }
    }

    /// Отбить скупку: проигравший её выбывает из игры, поэтому бот защищается всегда.
    fn defend(&mut self) -> f64 {
        let cost = self.world.repel_cost(self.bot.company);
        let cost = cost.unwrap_or(f64::MAX);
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
            // за меньшую цену владелец отобьётся: деньги два месяца пролежат зря
            let least = self.world.least_bid(target);
            let price = self.sure_price(target, held).max(least);
            let price = (price * 100.0).ceil() / 100.0;
            let need = f64::from(SHARES - held) * price;
            let prey = &self.world.companies[target.index()];
            let extra = need + self.vanishing(target) - self.floor.worth(target);
            let most = if self.last_rival() {
                LAST_OVERPAY
            } else {
                OVERPAY
            };
            if extra > self.worth() * most {
                continue;
            }
            if self.cash >= need {
                self.act(Finance::Bid(target, price));
                self.cash -= need;
                return false;
            }
            // остальное — вклады, бумаги и кредит, который вернёт прибыль обеих компаний
            let own = self.liquid(id, self.cash);
            let debt = (need - own).max(0.0);
            // вклады и ОФЗ уйдут на скупку и больше ничего не принесут
            let interest = (own - self.cash).max(0.0) * self.me.credit.key / 12.0;
            let income = self.profit() - interest + profit(prey) * 0.8;
            let safe = debt * MONTHLY <= income;
            let reach = own + self.credit(id) * self.by_tactic(0.9, 0.6, 0.3);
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

    /// Что исчезнет при слиянии с `target`: пакеты акций друг друга по ценам биржи, как в капитале, и
    /// деньги за его облигации — их возвращать покупателю.
    fn vanishing(&self, target: CompanyId) -> f64 {
        let pack = |of: CompanyId, holder: CompanyId| {
            let stock = Stock::Public(of);
            let price = self.world.exchange.listings[&stock].price;
            f64::from(self.world.companies[holder.index()].portfolio.held(stock)) * price
        };
        let id = self.bot.company;
        pack(target, id) + pack(id, target) + self.world.bonds_sold(target)
    }

    /// Цена, по которой у владельца не хватит денег выкупить пакет `held`, даже если он распродаст
    /// бумаги и займёт в банке.
    fn sure_price(&self, target: CompanyId, held: u32) -> f64 {
        let cash = self.world.companies[target.index()].cash.max(0.0);
        let means = self.liquid(target, cash) + self.credit(target);
        means * SURE / f64::from(held.max(1))
    }

    /// Сколько сейчас даст компании самый щедрый банк.
    fn credit(&self, id: CompanyId) -> f64 {
        let banks = [National::Industry, National::Trade, National::Express];
        let terms = banks.map(|b| {
            let terms = self.world.bank_terms(self.country, id, Bank::National(b));
            terms.map_or(0.0, |t| if t.no_loan.is_none() { t.limit } else { 0.0 })
        });
        terms.into_iter().fold(0.0, f64::max)
    }

    /// Остался ли в партии, кроме самого бота, только один соперник.
    fn last_rival(&self) -> bool {
        self.world.companies.iter().filter(|c| !c.away).count() == 2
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
    fn liquid(&self, id: CompanyId, cash: f64) -> f64 {
        let me = &self.world.companies[id.index()];
        let npc = |(s, n): (&Stock, &u32)| match s {
            Stock::Npc(_) => self.world.exchange.listings[s].value * f64::from(*n),
            Stock::Public(_) => 0.0,
        };
        cash + me.credit.deposits.iter().map(|d| d.paid_in).sum::<f64>()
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
        let sold = SHARES - self.me.portfolio.held(own).min(SHARES);
        let most = match self.source() {
            Some(Source::Shares) => SHARES - CONTROL,
            _ => float(self.bot.tactic),
        };
        let left = most.saturating_sub(sold);
        if largest.unwrap_or(0) >= ALARM || left == 0 {
            return;
        }
        let count = left.min(self.rng.integer(8, 15) as u32 * 10_000);
        let price = self.floor.value(id) * 0.985;
        let price = (price * 100.0).floor().max(1.0) / 100.0;
        self.act(Finance::Ipo(count, price));
    }

    /// Выпуск облигаций: деньги на рост дешевле, чем в банке.
    fn issue(&mut self) {
        let p = &self.me.portfolio;
        let chance = match self.source() {
            Some(Source::Bonds) => 0.6,
            _ => self.by_tactic(0.2, 0.1, 0.03),
        };
        let wants = self.rng.number() < chance;
        if p.issue.is_some() || !wants || self.worth() < 20e6 || self.profit() <= 0.0 {
            return;
        }
        let amount = (self.worth() * 0.1).floor();
        let coupon = self.me.credit.key + 0.025;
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
        let limit = self.floor.value(goal) * 1.35;
        let mut budget = self.cash.max(0.0) * self.by_tactic(0.6, 0.4, 0.25);
        for &(price, count, seller) in asks {
            if price > limit || seller == Some(id) {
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

    /// Попросить у владельца недостающее до пакета, с которого начинается скупка, а потом и больше: чем
    /// крупнее пакет, тем дороже владельцу отбиться. За это платят дорого.
    fn ask_for_block(&mut self, goal: CompanyId) {
        // скупка уже идёт: эти деньги помогли бы владельцу отбиться
        if self.world.rivalry.by(self.bot.company).is_some() {
            return;
        }
        let held = self.me.portfolio.held(Stock::Public(goal));
        let missing = match BLOCK.saturating_sub(held) {
            0 => STEP,
            missing => missing,
        };
        let owner = &self.world.companies[goal.index()].portfolio;
        let free = owner.available(Stock::Public(goal)).saturating_sub(CONTROL);
        if free < missing || self.rng.number() > 0.35 {
            return;
        }
        // акция из доли берётся с округлением вниз
        let share = (f64::from(missing) + 0.5) / f64::from(SHARES);
        let amount = (self.floor.value(goal) * 1.62 * f64::from(missing)).ceil();
        if share >= 0.001 && amount <= self.cash * self.by_tactic(0.8, 0.6, 0.4) {
            self.act(Finance::Offer(goal, amount, share));
            self.cash -= amount;
        }
    }

    /// Какую компанию бот собирает: где пакет уже крупнее, иначе — посильную из тех, что продаются.
    fn goal(&self, stakes: &[(CompanyId, u32)]) -> Option<CompanyId> {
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
        // самую крупную из посильных; сильный — любую из крупных, какая ему по душе
        let worth = |t: CompanyId| self.floor.worth[t.index()];
        let open = self.floor.asks.keys().copied().filter(|&t| able(t));
        let best = open.clone().map(worth).fold(0.0, f64::max);
        let liking = |t: CompanyId| {
            let taste = self.taste(Matter::Target(t));
            let good = worth(t) >= best * GOOD;
            taste.map_or(worth(t), |taste| if good { taste } else { -1.0 })
        };
        open.max_by(|&a, &b| liking(a).total_cmp(&liking(b)))
    }

    /// Кредит на рост, когда дело прибыльно, и досрочное погашение, когда денег много.
    fn loans(&mut self) {
        let me = self.me;
        let worth = self.worth().max(0.0);
        if let Some(loan) = me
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
        let busy = me.credit.loans.len() >= 3;
        if busy || me.buildings.is_empty() || me.buildings.len() >= MAX_BUILDINGS {
            return;
        }
        let year = self.profit() * 12.0 / worth.max(1.0);
        if year <= me.credit.key + 0.06 || self.cash > worth * 0.25 {
            return;
        }
        let share = match self.source() {
            Some(Source::Banks) => 0.3,
            _ => self.by_tactic(0.3, 0.15, 0.06),
        };
        self.borrow(worth * share, LOAN_TERMS[2]);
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
            .filter(|&(id, _, _)| id != self.bot.company && rated(id))
            .max_by(|a, b| a.2.total_cmp(&b.2));
        // выгоднее всего: облигации компаний, потом ОФЗ и вклад; четверть — акции корпораций
        let choice = match () {
            _ if self.rng.number() < 0.25 => 3,
            _ if bond.is_some_and(|b| b.2 > ofz_rate(key, 36)) => 2,
            _ if ofz => 1,
            _ => 0,
        };
        match choice {
            0 if deposits => {
                let bank = Bank::National(National::Saver);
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
                self.act(Finance::Order(stock, Side::Buy, n, price));
            }
            _ => return,
        }
        self.cash -= amount;
    }
}
