//! Разорение: имущество распродаётся, выручку получают банки, затем держатели облигаций, остаток —
//! держатели акций. Компания бота закрывается навсегда, игрок начинает заново в той же партии.

use super::{Danger, Ending, Fate, Story, World};
use crate::CompanyStage;
use crate::company::{Company, CompanyId};
use crate::finance::{
    BANKRUPT_CASH, Bank, COLLECT_OVERDRAFT_DAYS, FIRE, FIRE_SALE, SHARES, Stock, building_value,
};
use crate::format::money;
use di_lang::phrase;

/// Без зданий и с таким капиталом бот дело уже не поднимет: дешевле здания с участком не бывает.
const HOPELESS: f64 = 60_000.0;
/// Столько лет даётся боту, чтобы дойти до АО. Дальше живёт только дело, которое ещё растёт.
const PATIENCE: u32 = 5 * super::YEAR;
/// Прибыль за год от капитала, при которой дело ещё растёт.
const GROWTH: f64 = 0.1;
/// С такого рейтинга игрока предупреждают: ниже нуля — банкротство.
const LOW_RATING: f64 = 15.0;

/// Разделить `pool` между требованиями: каждому поровну от его суммы, но не больше неё.
fn ratio(pool: f64, claims: f64) -> f64 {
    if claims > 0.0 {
        (pool / claims).clamp(0.0, 1.0)
    } else {
        0.0
    }
}

impl World {
    /// Закрыть разорившуюся компанию и раздать остаток.
    pub(crate) fn wind_up(&mut self, id: CompanyId) {
        let player = !self.is_bot(id);
        if player {
            self.recap(id, Ending::Ruined);
        }
        self.drop_bids(|b| b.bidder == id || b.target == id);
        self.recall_orders(id);
        self.sell_everything(id);

        // минус на счёте уже погашен выручкой
        let mut pool = self.companies[id.index()].cash.max(0.0);
        let mut paid = self.pay_banks(id, pool);
        pool -= paid;
        let bonds = self.pay_bonds(id, pool);
        pool -= bonds;
        paid += bonds;

        let stock = Stock::Public(id);
        let owner = &mut self.companies[id.index()].portfolio;
        let own = owner.shares.remove(&stock).unwrap_or(SHARES);
        let price = pool / f64::from(SHARES);
        self.delist(id, price);
        let rest = f64::from(own) * price;
        paid += pool - rest;
        self.forget_bank_client(id);

        let name = self.name(id);
        let text = if paid >= 1.0 {
            phrase!(
                "«{company}» разорилась: имущество продано, кредиторы и акционеры получили {paid}.",
                company = &name,
                paid = money(paid)
            )
        } else {
            phrase!(
                "«{company}» разорилась: кредиторам и акционерам не осталось ничего.",
                company = &name
            )
        };
        let company = &mut self.companies[id.index()];
        if player {
            company.go_bankrupt();
            // остатка больше обычных денег на новое начало — он и достаётся игроку
            if rest > BANKRUPT_CASH {
                company.cash = rest;
            } else {
                self.exchange.cash += rest;
            }
        } else {
            self.exchange.cash += rest;
            self.close(id, None, 0);
        }
        let story = Story::Ruined {
            company: id,
            left: paid,
        };
        self.tell(story, text);
    }

    /// Продать бумаги, вклады и здания; деньги приходят на счёт компании.
    fn sell_everything(&mut self, id: CompanyId) {
        let i = id.index();
        for option in std::mem::take(&mut self.companies[i].portfolio.options) {
            let price = self.exchange.listings[&option.stock].price;
            let pay = option.kind.payoff(price, option.strike) * f64::from(option.count);
            self.companies[i].cash += pay;
            self.exchange.cash -= pay;
        }
        let shares: Vec<_> = self.companies[i]
            .portfolio
            .shares
            .iter()
            .map(|(&s, &n)| (s, n))
            .filter(|(s, _)| *s != Stock::Public(id))
            .collect();
        for (stock, n) in shares {
            let _ = self.liquidate(id, stock, n);
        }
        let bonds = std::mem::take(&mut self.companies[i].portfolio.ofz);
        let bonds: f64 = bonds.iter().map(|b| b.amount * 0.99).sum();
        self.companies[i].cash += bonds;
        self.exchange.cash -= bonds;
        // облигации компаний выкупает сам должник со скидкой; на что не хватило — списано
        for (issuer, amount) in std::mem::take(&mut self.companies[i].portfolio.bonds) {
            let debtor = &mut self.companies[issuer.index()];
            let price = (amount * FIRE).min(debtor.cash.max(0.0));
            debtor.cash -= price;
            debtor.notify(phrase!(
                "Биржа: держатель ваших облигаций разорился, они выкуплены за {sum}",
                sum = money(price)
            ));
            self.companies[i].cash += price;
        }
        let deposits: Vec<_> = self.companies[i]
            .credit
            .deposits
            .iter()
            .map(|d| d.id)
            .collect();
        for deposit in deposits {
            let _ = self.withdraw(id, deposit);
        }
        let company = &mut self.companies[i];
        for building in std::mem::take(&mut company.buildings) {
            let vault = building.vault.as_ref().map_or(0.0, |v| v.worth());
            company.cash += (building_value(&building) * FIRE_SALE).floor() + vault.max(0.0);
        }
    }

    /// Кредиты и маржинальный долг. Возвращает, сколько выплачено.
    fn pay_banks(&mut self, id: CompanyId, pool: f64) -> f64 {
        let c = &mut self.companies[id.index()];
        let loans = std::mem::take(&mut c.credit.loans);
        let margin = std::mem::take(&mut c.portfolio.margin);
        let owed = loans.iter().fold(margin, |sum, l| sum + l.balance + l.fee);
        let share = ratio(pool, owed);
        for loan in loans {
            if let Bank::Company(account) = Bank::of(loan.bank.as_ref())
                && let Some(vault) = self.vault(account)
            {
                vault.cash += (loan.balance + loan.fee) * share;
            }
        }
        self.exchange.cash += margin * share;
        owed * share
    }

    fn pay_bonds(&mut self, id: CompanyId, pool: f64) -> f64 {
        let owed = self.bonds_sold(id);
        let share = ratio(pool, owed);
        self.companies[id.index()].portfolio.issue = None;
        for c in &mut self.companies {
            if let Some(amount) = c.portfolio.bonds.remove(&id) {
                c.cash += amount * share;
                c.notify(phrase!(
                    "Биржа: эмитент облигаций разорился, выплачено {sum}",
                    sum = money(amount * share)
                ));
            }
        }
        owed * share
    }

    /// Компании больше нет: место в списке остаётся пустым, имя — для новостей.
    pub(super) fn close(&mut self, id: CompanyId, by: Option<CompanyId>, buildings: u32) {
        let mut empty = Company::new(crate::CompanyStage::Sole);
        empty.name = self.name(id);
        empty.cash = 0.0;
        empty.away = true;
        self.companies[id.index()] = empty;
        self.bots.retain(|b| b.company != id);
        self.rivalry.fates.push(Fate {
            company: id,
            day: self.cities.day,
            by,
            buildings,
        });
    }

    /// Бот закрывает дело сам, когда на самое дешёвое здание уже нет денег или когда за годы оно так и
    /// не доросло до АО и больше не растёт. Так в партии не остаётся тех, кого нельзя поглотить.
    pub(super) fn close_empty_bots(&mut self) {
        let broke = |w: &Self, id: CompanyId| {
            let c = &w.companies[id.index()];
            let worth = w.net_worth(id);
            let year = c.months.iter().rev().take(12);
            let year: f64 = year.map(|m| m.turnover.revenue - m.turnover.cost).sum();
            // стройка — не убыток: кто вкладывает всю прибыль, тот растёт
            let pace = c.journal.daily(crate::journal::DAYS).unwrap_or_default();
            let year = year.max(pace * f64::from(super::YEAR));
            // у каждого свой срок: иначе все неудачники закроются в один день
            let patience = PATIENCE + id.0 % 12 * 2 * crate::finance::MONTH;
            // капитала на АО хватает — станет им в ближайшие дни; так бывает в партиях прежних версий
            let stale = c.stage != CompanyStage::Public
                && worth < CompanyStage::Public.def().need
                && c.day >= patience
                && (year < worth * GROWTH || c.day >= patience * 2);
            (c.buildings.is_empty() && worth < HOPELESS, stale)
        };
        let list: Vec<_> = self.bots.iter().map(|b| b.company).collect();
        let mut gave_up = false;
        for id in list {
            let (broke, stale) = broke(self, id);
            if broke || stale && !gave_up {
                gave_up |= !broke;
                self.wind_up(id);
            }
        }
    }

    /// Раз в месяц: предупредить игрока, если дело идёт к разорению.
    pub(super) fn warn(&mut self, id: CompanyId) {
        let c = &self.companies[id.index()];
        if c.away {
            return;
        }
        let name = &c.name;
        let (why, text) = if c.credit.overdraft_days > 0 {
            let left = COLLECT_OVERDRAFT_DAYS.saturating_sub(c.credit.overdraft_days);
            let text = if left > 0 {
                phrase!(
                    "Счёт «{company}» в минусе. Через {n} {n|день|дня|дней} банк начнёт продавать здания за полцены.",
                    company = name,
                    n = left
                )
            } else {
                phrase!(
                    "Счёт «{company}» давно в минусе: банк продаёт здания за полцены.",
                    company = name
                )
            };
            (Danger::Overdraft(left), text)
        } else if c.credit.loans.iter().any(|l| l.missed > 0) {
            let text = phrase!(
                "«{company}» просрочила кредит. Два пропущенных платежа — и банк продаст здание за полцены.",
                company = name
            );
            (Danger::Overdue, text)
        } else if c.credit.rating < LOW_RATING {
            let text = phrase!(
                "Кредитный рейтинг «{company}» почти нулевой. Ниже нуля при долгах — разорение.",
                company = name
            );
            (Danger::Rating, text)
        } else {
            return;
        };
        self.tell(Story::Danger { company: id, why }, text);
    }
}
