//! Государственный банк: вклады, кредиты бизнесу, ипотека под залог, овердрафт, кредитный рейтинг,
//! взыскание и банкротство. Ставки годовые, в месяце 30 дней.
//!
//! Здесь же хранятся вклады и кредиты компании в частных банках: график платежей у них общий.

use super::lenders::STATE;
use super::{MIN_AMOUNT, MONTH, Reply, whole_amount};
use crate::World;
use crate::buildings::{Building, CompanyStage};
use crate::company::{BuildingId, Company, CompanyId, OwnedBuilding, Source};
use crate::config::DEMOLISH_REFUND;
use crate::country::Country;
use crate::format::money;
use crate::rules::property_value;
use di_lang::{Key, Phrase, num, phrase};

pub const START_RATING: f64 = 50.0;
/// Плохая кредитная история после банкротства.
pub const BANKRUPT_RATING: f64 = 20.0;
pub const BANKRUPT_CASH: f64 = 500_000.0;
/// Сроки, месяцев. У вклада 0 — до востребования.
pub const LOAN_TERMS: [u32; 3] = [12, 24, 60];
pub const MORTGAGE_TERMS: [u32; 2] = [60, 120];
pub const DEPOSIT_TERMS: [u32; 3] = [0, 3, 12];
pub const MAX_LOANS: usize = 6;
pub const MAX_DEPOSITS: usize = 6;
/// Доля оценки здания, которую дают под залог.
pub const MORTGAGE_SHARE: f64 = 0.7;
/// Пеня за пропущенный платёж.
pub const MISSED_FEE: f64 = 0.02;
/// Месяцев просрочки до взыскания.
pub const COLLECT_MISSED: u32 = 2;
/// Дней в минусе до взыскания.
pub const COLLECT_OVERDRAFT_DAYS: u32 = 60;
/// Здание при взыскании уходит за полцены.
pub(crate) const FIRE_SALE: f64 = 0.5;
const LOG_MAX: usize = 20;
/// Ставка до первого дня компании.
const START_KEY: f64 = 0.08;

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoanKind {
    /// Кредит бизнесу: сколько дадут, зависит от капитала и рейтинга.
    Business,
    /// Ипотека под залог здания.
    Mortgage,
}

/// Счёт частного банка для других компаний.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccountId {
    pub owner: CompanyId,
    pub building: BuildingId,
}

/// Частный банк другой компании.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Partner {
    pub account: AccountId,
    pub name: Phrase,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Deposit {
    pub id: u32,
    /// Сколько на вкладе с процентами.
    pub amount: f64,
    /// Сколько внесено.
    pub paid_in: f64,
    pub rate: f64,
    pub months: u32,
    /// День возврата; `None` — до востребования.
    pub ends: Option<u32>,
    /// `None` — государственный банк.
    pub bank: Option<Partner>,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Loan {
    pub id: u32,
    pub kind: LoanKind,
    pub amount: f64,
    /// Остаток долга.
    pub balance: f64,
    pub rate: f64,
    pub months: u32,
    /// Осталось платежей.
    pub left: u32,
    /// Платёж в месяц.
    pub pay: f64,
    /// Пропущено платежей подряд и пеня за них.
    pub missed: u32,
    pub fee: f64,
    pub collateral: Option<BuildingId>,
    /// День следующего платежа.
    pub next: u32,
    /// `None` — государственный банк.
    pub bank: Option<Partner>,
}

impl Loan {
    /// Пропущенные платежи вместе с пенёй.
    pub fn overdue(&self) -> f64 {
        self.pay * f64::from(self.missed) + self.fee
    }

    /// Один месяц по графику: часть долга погашена. Возвращает проценты.
    fn amortize(&mut self) -> f64 {
        let interest = self.balance * self.rate / 12.0;
        self.balance -= self.balance.min(self.pay - interest);
        self.left = self.left.saturating_sub(1);
        interest
    }

    fn closed(&self) -> bool {
        self.balance < 1.0 || self.left == 0
    }
}

/// Платёж заёмщика, который надо передать частному банку.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub(super) struct Payment {
    pub account: AccountId,
    pub loan: u32,
    pub amount: f64,
    /// Остаток долга после платежа.
    pub balance: f64,
}

/// Отношения компании с банками.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Credit {
    /// `-100..=100`, ниже нуля — порог банкротства.
    pub rating: f64,
    pub deposits: Vec<Deposit>,
    pub loans: Vec<Loan>,
    /// Номер следующего вклада или кредита.
    pub(super) next_id: u32,
    /// Дней подряд в минусе.
    pub overdraft_days: u32,
    /// Ключевая ставка страны прошлым вечером.
    pub key: f64,
    /// Последние события: день и текст.
    pub log: Vec<(u32, Phrase)>,
    pub(super) payments: Vec<Payment>,
}

impl Default for Credit {
    fn default() -> Self {
        Self {
            rating: START_RATING,
            deposits: Vec::new(),
            loans: Vec::new(),
            next_id: 1,
            overdraft_days: 0,
            key: START_KEY,
            log: Vec::new(),
            payments: Vec::new(),
        }
    }
}

/// Ключевая ставка страны: выше, когда экономика городов проседает; цикл — 3 игровых года.
/// `economies` — экономика городов.
pub fn key_rate(day: u32, economies: impl Iterator<Item = f64>) -> f64 {
    let (sum, n) = economies.fold((0.0, 0.0), |(sum, n), e| (sum + e, n + 1.0));
    let economy = if n > 0.0 { sum / n } else { 1.0 };
    let cycle = 0.02 * (f64::from(day) / f64::from(360 * 3) * 2.0 * std::f64::consts::PI).sin();
    (0.075 + cycle + 0.1 * (1.0 - economy)).clamp(0.03, 0.2)
}

/// Платёж в месяц, одинаковый весь срок.
pub fn annuity(principal: f64, annual: f64, months: u32) -> f64 {
    let rate = annual / 12.0;
    if rate <= 0.0 {
        return principal / f64::from(months);
    }
    principal * rate / (1.0 - (1.0 + rate).powf(-f64::from(months)))
}

/// Рыночная оценка здания: недвижимость — по доходу, остальное — по вложенному вместе с отделами.
pub fn building_value(building: &OwnedBuilding) -> f64 {
    let units = building.units();
    units.fold(shell_value(building), |sum, (_, unit)| {
        sum + unit.kind.upgrade_cost(unit.level) * DEMOLISH_REFUND
    })
}

/// Оценка здания без отделов.
pub(crate) fn shell_value(building: &OwnedBuilding) -> f64 {
    let kind = building.kind;
    if kind.def().property.is_some() {
        property_value(kind, building.floors, building.occupied, building.rent)
    } else {
        kind.invested(building.floors) * DEMOLISH_REFUND
    }
}

fn discount(stage: CompanyStage) -> f64 {
    match stage {
        CompanyStage::Sole => 0.0,
        CompanyStage::Limited => 0.01,
        CompanyStage::Public => 0.02,
    }
}

impl Credit {
    /// Банки других компаний, где открыты вклады и взяты кредиты.
    pub(crate) fn partners_mut(&mut self) -> impl Iterator<Item = &mut Partner> {
        let deposits = self.deposits.iter_mut().map(|d| &mut d.bank);
        let loans = self.loans.iter_mut().map(|l| &mut l.bank);
        deposits.chain(loans).flatten()
    }

    pub fn loan_rate(&self, kind: LoanKind, stage: CompanyStage) -> f64 {
        let risk = (100.0 - self.rating.clamp(0.0, 100.0)) / 100.0;
        match kind {
            LoanKind::Mortgage => self.key + 0.02 + 0.04 * risk - discount(stage) / 2.0,
            LoanKind::Business => self.key + 0.04 + 0.1 * risk - discount(stage),
        }
    }

    pub fn deposit_rate(&self, months: u32) -> f64 {
        match months {
            12.. => (self.key - 0.01).max(0.015),
            3.. => (self.key - 0.025).max(0.01),
            _ => (self.key - 0.05).max(0.005),
        }
    }

    pub fn overdraft_rate(&self) -> f64 {
        self.key + 0.18
    }

    /// Сколько ещё можно взять кредитом бизнесу: доля капитала по рейтингу минус уже взятое во
    /// всех банках. `factor` и `min_rating` — условия банка.
    pub(super) fn loan_limit(&self, net_worth: f64, factor: f64, min_rating: f64) -> f64 {
        if self.rating < min_rating {
            return 0.0;
        }
        let business = self.loans.iter().filter(|l| l.kind == LoanKind::Business);
        let taken = business.fold(0.0, |sum, l| sum + l.balance);
        let share = (0.1 + 0.5 * self.rating.max(0.0) / 100.0) * factor;
        (net_worth.max(0.0) * share - taken).floor().max(0.0)
    }

    /// Кредит, под который заложено здание. Заложенное нельзя снести и продать.
    pub fn collateral(&self, building: BuildingId) -> Option<&Loan> {
        self.loans.iter().find(|l| l.collateral == Some(building))
    }

    /// Вклады минус кредиты с пенёй.
    pub(crate) fn balance(&self, start: f64) -> f64 {
        let saved = self.deposits.iter().fold(start, |sum, d| sum + d.amount);
        let loans = self.loans.iter();
        loans.fold(saved, |sum, l| sum - (l.balance + l.fee))
    }

    fn write(&mut self, day: u32, text: Phrase) {
        if self.log.len() >= LOG_MAX {
            self.log.remove(0);
        }
        self.log.push((day, text));
    }

    pub(crate) fn new_id(&mut self) -> u32 {
        self.next_id += 1;
        self.next_id - 1
    }

    /// Место для ещё одного вклада.
    pub(super) fn check_deposit(&self) -> Result<(), Phrase> {
        if self.deposits.len() >= MAX_DEPOSITS {
            return Err(phrase!(
                "Не больше {max_deposits} вкладов",
                max_deposits = MAX_DEPOSITS
            ));
        }
        Ok(())
    }

    /// Дадут ли ещё один кредит, кроме проверки суммы.
    pub(super) fn check_loan(
        &self,
        kind: LoanKind,
        months: u32,
        min_rating: f64,
    ) -> Result<(), Phrase> {
        let terms = match kind {
            LoanKind::Business => &LOAN_TERMS[..],
            LoanKind::Mortgage => &MORTGAGE_TERMS[..],
        };
        if !terms.contains(&months) {
            return Err(phrase!("Неверный срок"));
        }
        self.check_borrower(min_rating)
    }

    /// Дают ли компании в долг вообще. `min_rating` — требование банка.
    pub(super) fn check_borrower(&self, min_rating: f64) -> Result<(), Phrase> {
        if self.loans.len() >= MAX_LOANS {
            return Err(phrase!(
                "Не больше {max_loans} кредитов",
                max_loans = MAX_LOANS
            ));
        }
        if self.rating < min_rating {
            return Err(phrase!(
                "Кредитный рейтинг слишком низкий: банку нужен от {min_rating}",
                min_rating
            ));
        }
        if self.loans.iter().any(|l| l.missed > 0) {
            return Err(phrase!("Сначала погасите просрочку"));
        }
        Ok(())
    }

    /// Платёж по кредиту частного банка уйдёт этому банку.
    fn route(&mut self, loan: usize, amount: f64) {
        let loan = &self.loans[loan];
        if let Some(bank) = loan.bank.as_ref().filter(|_| amount > 0.0) {
            self.payments.push(Payment {
                account: bank.account,
                loan: loan.id,
                amount,
                balance: loan.balance,
            });
        }
    }
}

impl Company {
    pub(super) fn bank_note(&mut self, text: Phrase) {
        self.notify(phrase!("Банк: {text}", text = &text));
        self.credit.write(self.day, text);
    }

    /// Долг перед банками: остатки кредитов с пенёй и минус на счёте.
    pub fn debt(&self) -> f64 {
        let loans = self.credit.loans.iter();
        loans.fold((-self.cash).max(0.0), |sum, l| sum + (l.balance + l.fee))
    }

    /// Открыть вклад в госбанке.
    pub fn open_deposit(&mut self, amount: f64, months: u32) -> Reply {
        self.place_deposit(amount, months, self.credit.deposit_rate(months), None)
    }

    /// Открыть вклад в банке без хранилища; `None` — госбанк.
    pub(super) fn place_deposit(
        &mut self,
        amount: f64,
        months: u32,
        rate: f64,
        bank: Option<Partner>,
    ) -> Reply {
        let min = || phrase!("Вклад от {min_amount}", min_amount = money(MIN_AMOUNT));
        let amount = whole_amount(amount).ok_or_else(min)?;
        if !DEPOSIT_TERMS.contains(&months) {
            return Err(phrase!("Неверный срок вклада"));
        }
        self.credit.check_deposit()?;
        if self.cash < amount {
            return Err(phrase!("Не хватает денег"));
        }
        self.cash -= amount;
        let name = bank.as_ref().map(|b| b.name.clone());
        let deposit = Deposit {
            id: self.credit.new_id(),
            amount,
            paid_in: amount,
            rate,
            months,
            ends: (months > 0).then(|| self.day + months * MONTH),
            bank,
        };
        self.credit.deposits.push(deposit);
        let (amount, percent) = (money(amount), rate * 100.0);
        let percent = num(percent, 1);
        let text = match name {
            Some(bank) => phrase!(
                "Вклад («{bank}») {amount} под {percent}%",
                bank,
                amount,
                percent
            ),
            None => phrase!("Вклад {amount} под {percent}%", amount, percent),
        };
        self.credit.write(self.day, text);
        Ok(phrase!(
            "Вклад открыт: {amount} под {percent}% годовых",
            amount,
            percent
        ))
    }

    /// Закрыть вклад банка без хранилища: срочный раньше срока вернётся без процентов.
    pub(super) fn close_deposit(&mut self, id: u32) -> Reply {
        let mut deposits = self.credit.deposits.iter();
        let i = deposits.position(|d| d.id == id);
        let deposit = self
            .credit
            .deposits
            .remove(i.ok_or(Key("Вклад не найден"))?);
        let early = deposit.ends.is_some_and(|ends| self.day < ends);
        let out = if early {
            deposit.paid_in
        } else {
            deposit.amount
        };
        self.cash += out;
        Ok(if out < deposit.amount {
            phrase!(
                "Вклад закрыт: {sum} (досрочно, без процентов)",
                sum = money(out)
            )
        } else {
            phrase!("Вклад закрыт: {sum}", sum = money(out))
        })
    }

    /// Кредит бизнесу в банке без хранилища на его условиях.
    pub(super) fn borrow_loan(
        &mut self,
        amount: f64,
        months: u32,
        rate: f64,
        limit: f64,
        min_rating: f64,
        bank: Option<Partner>,
    ) -> Reply {
        let amount = loan_amount(amount)?;
        let kind = LoanKind::Business;
        self.credit.check_loan(kind, months, min_rating)?;
        if amount > limit {
            return Err(phrase!("Банк одобряет до {limit}", limit = money(limit)));
        }
        Ok(self.issue(kind, amount, rate, months, None, bank))
    }

    /// Ипотека госбанка под залог здания: до 70% его оценки.
    pub fn borrow_mortgage(&mut self, amount: f64, months: u32, building: BuildingId) -> Reply {
        self.mortgage_by(&STATE, None, amount, months, building)
    }

    /// Ипотека на условиях банка: до доли `share` оценки здания.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn pledge(
        &mut self,
        amount: f64,
        months: u32,
        building: BuildingId,
        rate: f64,
        share: f64,
        min_rating: f64,
        bank: Option<Partner>,
    ) -> Reply {
        let amount = loan_amount(amount)?;
        let kind = LoanKind::Mortgage;
        self.credit.check_loan(kind, months, min_rating)?;
        let Some(owned) = self.building(building) else {
            return Err(phrase!("Выберите здание в залог"));
        };
        if self.credit.collateral(building).is_some() {
            return Err(phrase!("Здание уже в залоге"));
        }
        let limit = (building_value(owned) * share).floor();
        if amount > limit {
            return Err(phrase!("Под это здание — до {limit}", limit = money(limit)));
        }
        Ok(self.issue(kind, amount, rate, months, Some(building), bank))
    }

    /// Выдать проверенный кредит: деньги на счёт, первый платёж через месяц.
    pub(super) fn issue(
        &mut self,
        kind: LoanKind,
        amount: f64,
        rate: f64,
        months: u32,
        collateral: Option<BuildingId>,
        bank: Option<Partner>,
    ) -> Phrase {
        let name = bank.as_ref().map(|b| b.name.clone());
        let loan = Loan {
            id: self.credit.new_id(),
            kind,
            amount,
            balance: amount,
            rate,
            months,
            left: months,
            pay: annuity(amount, rate, months),
            missed: 0,
            fee: 0.0,
            collateral,
            next: self.day + MONTH,
            bank,
        };
        let pay = money(loan.pay);
        self.credit.loans.push(loan);
        self.cash += amount;
        let (amount, percent) = (money(amount), rate * 100.0);
        let (kind, percent) = (kind.name(), num(percent, 1));
        let text = match name {
            Some(bank) => phrase!(
                "{kind} («{bank}») {amount} на {months} мес. под {percent}%",
                kind,
                bank,
                amount,
                months,
                percent
            ),
            None => phrase!(
                "{kind} {amount} на {months} мес. под {percent}%",
                kind,
                amount,
                months,
                percent
            ),
        };
        self.credit.write(self.day, text);
        phrase!(
            "Выдано {amount} под {percent}%: платёж {pay} в месяц",
            amount,
            percent,
            pay
        )
    }

    /// Погасить кредит досрочно: сначала просрочку целиком, потом долг; платёж пересчитывается.
    pub(super) fn repay_loan(&mut self, id: u32, amount: f64) -> Reply {
        if amount.is_nan() || amount <= 0.0 {
            return Err(phrase!("Неверная сумма"));
        }
        let i = self.credit.loans.iter().position(|l| l.id == id);
        let i = i.ok_or(Key("Кредит не найден"))?;
        let loan = &mut self.credit.loans[i];
        let overdue = loan.overdue();
        let mut amount = amount.min(overdue + loan.balance).min(self.cash.max(0.0));
        if amount <= 0.0 {
            return Err(phrase!("Не хватает денег"));
        }
        if loan.missed > 0 {
            if amount < overdue {
                return Err(phrase!(
                    "Просрочка гасится целиком: {overdue}",
                    overdue = money(overdue)
                ));
            }
            self.settle_overdue(i, overdue);
            amount -= overdue;
        }
        let loan = &mut self.credit.loans[i];
        let part = amount.min(loan.balance);
        loan.balance -= part;
        self.cash -= part;
        self.credit.route(i, part);
        let loan = &mut self.credit.loans[i];
        if loan.closed() {
            self.close_loan(i);
            return Ok(phrase!("Кредит погашен"));
        }
        loan.pay = annuity(loan.balance, loan.rate, loan.left);
        Ok(phrase!(
            "Погашено. Новый платёж {pay} в месяц",
            pay = money(loan.pay)
        ))
    }

    /// Заплатить всю просрочку кредита.
    fn settle_overdue(&mut self, i: usize, overdue: f64) {
        let loan = &mut self.credit.loans[i];
        for _ in 0..std::mem::take(&mut loan.missed) {
            self.turnover.cost += loan.amortize();
        }
        loan.fee = 0.0;
        self.cash -= overdue;
        self.credit.route(i, overdue);
    }

    fn close_loan(&mut self, i: usize) {
        let loan = self.credit.loans.remove(i);
        self.credit.rating = (self.credit.rating + 5.0).min(100.0);
        let name = loan.kind.name();
        self.bank_note(phrase!("{name} погашен(а) полностью — рейтинг +5", name));
    }

    /// Убрать здание: отделы теряют его как поставщика, остаток недр запоминается.
    pub fn drop_building(&mut self, country: &Country, id: BuildingId) -> Option<OwnedBuilding> {
        let i = self.buildings.binary_search_by_key(&id, |b| b.id).ok()?;
        let units = self.buildings.iter_mut().flat_map(|b| &mut b.units);
        for unit in units.flatten() {
            let here = |s: &Source| matches!(s, Source::Unit(at) if at.building == id);
            unit.sources.retain(|s| !here(s));
        }
        let building = self.buildings.remove(i);
        if matches!(building.kind, Building::Mine | Building::OilWell) {
            let site = country.site(building.plot);
            if let Some(deposit) = site.and_then(|site| site.plot.deposit) {
                self.reserves.retain(|(d, _)| *d != deposit);
                self.reserves.push((deposit, building.reserve));
            }
        }
        Some(building)
    }

    /// Взыскание: самое дорогое здание продано за полцены, деньги ушли в долги. `false` — продавать нечего.
    fn collect_debts(&mut self, country: &Country) -> bool {
        let mut best: Option<(BuildingId, f64)> = None;
        for building in &self.buildings {
            let value = building_value(building);
            if best.is_none_or(|(_, most)| value > most) {
                best = Some((building.id, value));
            }
        }
        let Some((id, value)) = best else {
            return false;
        };
        let Some(building) = self.drop_building(country, id) else {
            return false;
        };
        let proceeds = (value * FIRE_SALE).floor();
        self.cash += proceeds;
        self.bank_note(phrase!(
            "Банк продал «{kind}» за долги: {proceeds} (полцены)",
            kind = building.kind.def().name,
            proceeds = money(proceeds)
        ));
        // ипотека под это здание закрывается из выручки, просрочки гасятся
        for i in (0..self.credit.loans.len()).rev() {
            if self.credit.loans[i].collateral == Some(id) {
                let loan = self.credit.loans.remove(i);
                self.cash -= loan.balance + loan.fee;
            }
        }
        for i in 0..self.credit.loans.len() {
            let overdue = self.credit.loans[i].overdue();
            if self.credit.loans[i].missed > 0 && self.cash >= overdue {
                self.settle_overdue(i, overdue);
            }
        }
        true
    }

    /// Банкротство: компания и персонаж начинают заново, остаются имя и слава в новостях.
    pub(crate) fn go_bankrupt(&mut self) {
        let mut fresh = Self::new(CompanyStage::Sole);
        fresh.name = std::mem::take(&mut self.name);
        fresh.fame = std::mem::take(&mut self.fame);
        fresh.notices = std::mem::take(&mut self.notices);
        fresh.credit.payments = std::mem::take(&mut self.credit.payments);
        fresh.cash = BANKRUPT_CASH;
        fresh.credit.rating = BANKRUPT_RATING;
        *self = fresh;
        self.bank_note(phrase!(
            "Банкротство: компания закрыта, всё начинается заново с {bankrupt_cash}",
            bankrupt_cash = money(BANKRUPT_CASH)
        ));
    }

    /// Вечер в банке: проценты по вкладам и овердрафту, платежи по графику; раз в месяц — рейтинг,
    /// взыскание и банкротство. `net_worth` — капитал перед этим вечером. `true` — миру нужно закрыть компанию.
    pub(crate) fn bank_day(&mut self, country: &Country, key: f64, net_worth: f64) -> bool {
        self.credit.key = key;
        self.grow_deposits();
        // минус на счёте — кредит под высокую ставку
        if self.cash < 0.0 {
            let interest = -self.cash * self.credit.overdraft_rate() / 360.0;
            self.spend(interest);
            self.credit.overdraft_days += 1;
        } else {
            self.credit.overdraft_days = 0;
        }
        let missed = self.pay_loans();
        if !self.day.is_multiple_of(MONTH) {
            return false;
        }
        self.rate_month(net_worth, missed);
        // взыскание: долгая просрочка или два месяца в минусе
        let worst = self.credit.loans.iter().map(|l| l.missed).max();
        let worst = worst.unwrap_or(0);
        let late = worst >= COLLECT_MISSED || self.credit.overdraft_days >= COLLECT_OVERDRAFT_DAYS;
        let hopeless = self.credit.rating < 0.0;
        let nothing_left = late && !self.collect_debts(country);
        let in_debt = self.buildings.is_empty() && (self.cash < 0.0 || worst > 0);
        // долгов больше, чем стоит всё имущество: ждать распродажи по одному зданию незачем
        hopeless && (nothing_left || in_debt || net_worth < 0.0)
    }

    /// Проценты по вкладам; срочные в свой день возвращаются на счёт.
    fn grow_deposits(&mut self) {
        for i in (0..self.credit.deposits.len()).rev() {
            let deposit = &mut self.credit.deposits[i];
            deposit.amount += deposit.amount * deposit.rate / 360.0;
            if deposit.ends.is_some_and(|ends| self.day >= ends) {
                let deposit = self.credit.deposits.remove(i);
                self.cash += deposit.amount;
                self.turnover.revenue += deposit.amount - deposit.paid_in;
                let amount = money(deposit.amount);
                self.bank_note(phrase!("Вклад закрыт по сроку: на счёт {amount}", amount));
            }
        }
    }

    /// Платежи по графику. `true` — какой-то пропущен.
    fn pay_loans(&mut self) -> bool {
        let mut missed = false;
        for i in (0..self.credit.loans.len()).rev() {
            let loan = &mut self.credit.loans[i];
            if self.day < loan.next {
                continue;
            }
            loan.next += MONTH;
            let due = loan.pay * (f64::from(loan.missed) + 1.0) + loan.fee;
            if self.cash >= due {
                for _ in 0..=loan.missed {
                    self.turnover.cost += loan.amortize();
                }
                self.cash -= due;
                self.turnover.cost += loan.fee;
                (loan.missed, loan.fee) = (0, 0.0);
                let closed = loan.closed();
                self.credit.route(i, due);
                if closed {
                    self.close_loan(i);
                }
            } else {
                let fee = loan.pay * MISSED_FEE;
                loan.missed += 1;
                loan.fee += fee;
                let pay = money(loan.pay);
                self.credit.rating -= 8.0;
                missed = true;
                let fee = money(fee);
                self.bank_note(phrase!(
                    "Пропущен платёж {pay} — рейтинг −8, пеня {fee}",
                    pay,
                    fee
                ));
            }
        }
        missed
    }

    /// Рейтинг за месяц: минус на счёте и большая доля долга снижают, аккуратная история поднимает.
    fn rate_month(&mut self, net_worth: f64, missed: bool) {
        if self.cash < 0.0 {
            self.credit.rating -= 3.0;
            self.bank_note(phrase!("Месяц в минусе (овердрафт) — рейтинг −3"));
        }
        let debt = self.debt();
        let credit = &mut self.credit;
        if debt > 0.9 * (net_worth + debt).max(1.0) {
            credit.rating -= 2.0;
        } else if !missed && self.cash >= 0.0 && credit.rating < 100.0 {
            let paying = if credit.loans.is_empty() { 0.0 } else { 1.0 };
            let recovery = if credit.rating < START_RATING {
                1.0
            } else {
                0.0
            };
            credit.rating = (credit.rating + paying + recovery).min(100.0);
        }
        credit.rating = credit.rating.max(-100.0);
    }
}

impl World {
    /// Взять кредит бизнесу в госбанке.
    pub fn borrow(&mut self, company: CompanyId, amount: f64, months: u32) -> Reply {
        self.borrow_by(company, &STATE, None, amount, months)
    }
}

impl LoanKind {
    pub fn name(self) -> Key {
        match self {
            Self::Business => Key("Кредит"),
            Self::Mortgage => Key("Ипотека"),
        }
    }
}

/// Сумма кредита от игрока.
pub(super) fn loan_amount(amount: f64) -> Result<f64, Phrase> {
    whole_amount(amount)
        .ok_or_else(|| phrase!("Кредит от {min_amount}", min_amount = money(MIN_AMOUNT)))
}
