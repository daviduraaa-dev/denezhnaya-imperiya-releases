//! Частный банк — здание компании со стадии ООО. Деньги банка лежат в его хранилище, отдельно
//! от наличных компании.
//!
//! Жители города несут вклады, NPC-фирмы берут кредиты, жители — ипотеку: сколько, зависит от
//! ставок против госбанка и других банков города, от технологий и штата отделов. Другие компании
//! кладут вклады и берут кредиты из доли хранилища, которую выделил владелец.

use super::{
    AccountId, Bank, Deposit, LoanKind, MIN_AMOUNT, MONTH, Partner, Reply, loan_amount,
    whole_amount,
};
use crate::World;
use crate::company::{BuildingId, Company, CompanyId, OwnedBuilding, Unit, UnitRef};
use crate::country::{CityId, Country};
use crate::economy::CityState;
use crate::format::money;
use crate::research::{Effects, Line};
use crate::units::UnitKind;
use di_lang::{Key, Phrase, num, phrase};

/// В хранилище остаётся не меньше этой доли вкладов.
pub const RESERVE: f64 = 0.1;
/// Сбережений на жителя (× ценовой индекс), $.
const SAVINGS: f64 = 60.0;
/// Спрос NPC-фирмы на кредиты при ставке госбанка, $.
const CREDIT_PER_FIRM: f64 = 150_000.0;
/// Спрос жителей на ипотеку, $ на жителя.
const MORTGAGE_PER_RESIDENT: f64 = 4.0;
/// За день вклады и кредиты сдвигаются к цели на эту долю.
const FLOW: f64 = 0.03;
/// Страхование вклада компании.
pub const INSURED: f64 = 1_400_000.0;
pub const MAX_RATE: f64 = 0.5;
/// Больше этой доли хранилища другим компаниям не выделить.
pub const MAX_SHARE: f64 = 0.5;

/// Деньги другой компании в банке: её вклад или остаток её кредита.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct ClientEntry {
    pub client: CompanyId,
    /// Номер вклада или кредита у клиента.
    pub id: u32,
    pub amount: f64,
}

/// Итог банка за день или месяц, $.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct BankReport {
    /// Проценты по кредитам и ипотеке.
    pub income: f64,
    /// Проценты вкладчикам.
    pub interest: f64,
    /// Невозвраты.
    pub lost: f64,
    pub service: f64,
}

/// Хранилище и книги частного банка.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Vault {
    pub cash: f64,
    /// Вклады жителей.
    pub deposits: f64,
    /// Выдано NPC-фирмам.
    pub lent: f64,
    /// Выдано жителям.
    pub mortgages: f64,
    /// Какую долю хранилища владелец выделяет другим компаниям, `0..=0.5`.
    pub share: f64,
    /// Выделенные деньги: из них выдаются кредиты компаниям и возвращаются их вклады.
    pub liquidity: f64,
    /// Вклады и кредиты других компаний.
    pub client_deposits: Vec<ClientEntry>,
    pub client_loans: Vec<ClientEntry>,
    /// Платежи заёмщиков за сегодня: вечером уйдут в хранилище.
    pub flow: f64,
    /// Что за сегодня вернуло вкладчикам государство: вечером спишется с компании.
    pub owed: f64,
    /// Когда вкладчикам последний раз не хватило денег.
    run_day: Option<u32>,
    pub today: BankReport,
    pub month: BankReport,
    pub last_month: Option<BankReport>,
}

fn sum(entries: &[ClientEntry]) -> f64 {
    entries.iter().fold(0.0, |sum, e| sum + e.amount)
}

impl Vault {
    /// Вклад банка в капитал владельца: деньги и выданное минус вклады.
    pub fn worth(&self) -> f64 {
        let own = self.cash + self.liquidity + self.lent + self.mortgages;
        own + sum(&self.client_loans) - self.deposits - sum(&self.client_deposits)
    }

    /// Сколько можно выдать или вывести: хранилище сверх резерва.
    pub fn free(&self) -> f64 {
        let deposits = self.deposits + sum(&self.client_deposits);
        (self.cash - RESERVE * deposits).max(0.0)
    }

    /// Кредиты фирмам или ипотека: выданное тянется к спросу, погашенное возвращается в хранилище.
    fn lend(&mut self, mortgage: bool, target: f64, rate: f64, default_rate: f64) {
        let free = self.free();
        let book = if mortgage {
            &mut self.mortgages
        } else {
            &mut self.lent
        };
        let mut change = (target - *book) * FLOW;
        if change > 0.0 {
            change = change.min(free);
        }
        *book += change;
        self.cash -= change;
        let interest = *book * rate / 360.0;
        let bad = *book * default_rate / 360.0;
        *book -= bad;
        self.cash += interest;
        self.today.income += interest;
        self.today.lost += bad;
    }
}

/// Отделы банка со ставками.
#[derive(Clone, Copy, Debug, Default)]
struct Desks<'a> {
    deposits: Option<(f64, &'a Unit)>,
    lending: Option<(f64, &'a Unit)>,
    mortgage: Option<(f64, &'a Unit)>,
}

impl<'a> Desks<'a> {
    fn new(building: &'a OwnedBuilding) -> Self {
        let mut desks = Self::default();
        for (_, unit) in building.units() {
            let Some(rate) = unit.bank_rate() else {
                continue;
            };
            let desk = match unit.kind {
                UnitKind::BankDeposits => &mut desks.deposits,
                UnitKind::BankLending => &mut desks.lending,
                _ => &mut desks.mortgage,
            };
            *desk = Some((rate, unit));
        }
        desks
    }
}

impl Unit {
    /// Ставка отдела банка, годовых.
    pub fn bank_rate(&self) -> Option<f64> {
        let default = match self.kind {
            UnitKind::BankDeposits => 0.05,
            UnitKind::BankLending => 0.14,
            UnitKind::BankMortgage => 0.1,
            _ => return None,
        };
        Some(self.rate.unwrap_or(default))
    }
}

/// Частный банк, каким его видят город и другие компании.
#[derive(Clone, Debug, PartialEq)]
pub struct BankOffer {
    pub account: AccountId,
    pub city: CityId,
    /// Ставка вкладов, если такой отдел есть.
    pub deposit: Option<f64>,
    /// Ставка кредитов бизнесу.
    pub lending: Option<f64>,
    /// Множитель числа клиентов от банковских технологий.
    clients: f64,
    /// Сколько банк может выдать компаниям.
    pub liquidity: f64,
}

fn effects(company: &Company) -> Effects {
    Line::Banking.effects(company.studied.get(Line::Banking))
}

/// Открытые частные банки страны по порядку компаний и зданий.
pub(crate) fn bank_offers(country: &Country, companies: &[Company]) -> Vec<BankOffer> {
    let mut offers = Vec::new();
    for (owner, company) in (0..).map(CompanyId).zip(companies) {
        if company.away {
            continue;
        }
        let open = company.buildings.iter().filter(|b| !b.stored);
        for building in open {
            let (Some(vault), Some(city)) = (&building.vault, country.city_of(building.plot))
            else {
                continue;
            };
            let desks = Desks::new(building);
            offers.push(BankOffer {
                account: AccountId {
                    owner,
                    building: building.id,
                },
                city,
                deposit: desks.deposits.map(|(rate, _)| rate),
                lending: desks.lending.map(|(rate, _)| rate),
                clients: effects(company).clients,
                liquidity: vault.liquidity,
            });
        }
    }
    offers
}

fn weight(rate: f64, state_rate: f64, clients: f64) -> f64 {
    (rate.max(0.001) / state_rate.max(0.001)).powf(4.0) * clients
}

/// Город глазами банка.
#[derive(Clone, Copy)]
pub(crate) struct BankTown<'a> {
    pub id: CityId,
    pub state: &'a CityState,
    pub price_index: f64,
    /// NPC-фирм в городе.
    pub firms: usize,
    /// Все открытые частные банки страны.
    pub banks: &'a [BankOffer],
}

impl Company {
    /// День банка в здании с местом `index`: вклады жителей, кредиты фирмам, ипотека, невозвраты.
    pub(crate) fn run_bank(&mut self, own: CompanyId, index: usize, town: BankTown) {
        let Some(mut vault) = self.buildings[index].vault.take() else {
            return;
        };
        let building = &self.buildings[index];
        let effects = effects(self);
        let key = self.credit.key;
        let (people, economy) = (town.state.people(), town.state.economy);
        let prices = town.price_index;
        let desks = Desks::new(building);
        vault.today = BankReport::default();
        // доля работы, на которую хватает людей и уровня отдела
        let served = |work: f64, unit: &Unit| {
            work * building.effort(unit) * (1.0 + 0.15 * (f64::from(unit.level) - 1.0))
        };
        let mut shortage = 0.0;
        if let Some((rate, unit)) = desks.deposits {
            let state_rate = (key - 0.025).max(0.01);
            let mine = served(weight(rate, state_rate, effects.clients), unit);
            let itself = AccountId {
                owner: own,
                building: building.id,
            };
            let rivals = town.banks.iter();
            let rivals = rivals.filter(|b| b.city == town.id && b.account != itself);
            // вес госбанка — 1
            let total = rivals
                .filter_map(|b| Some(weight(b.deposit?, state_rate, b.clients)))
                .fold(1.0 + mine, |sum, w| sum + w);
            let target = people * SAVINGS * prices * mine / total;
            let change = (target - vault.deposits) * FLOW;
            vault.deposits += change;
            if change < 0.0 && -change > vault.cash {
                // вклады забирают, а в хранилище не хватает: доплачивает компания
                shortage = -change - vault.cash;
                vault.cash = 0.0;
            } else {
                vault.cash += change;
            }
            let interest = vault.deposits * rate / 360.0;
            vault.deposits += interest;
            vault.today.interest = interest;
        }
        let mut book =
            |desk: Option<(f64, &Unit)>, mortgage, demand: f64, base: f64, risk: (f64, f64)| {
                let Some((rate, unit)) = desk else {
                    return;
                };
                // дорогие кредиты берут реже и рискованнее
                let appeal = (base / rate.max(0.001)).powf(3.0).clamp(0.0, 3.0);
                let target = served(demand * appeal, unit);
                let risk = risk.0 + risk.1 * (rate - key - 0.03).max(0.0);
                vault.lend(
                    mortgage,
                    target,
                    rate,
                    risk * (2.0 - economy) * effects.risk,
                );
            };
        let firms = town.firms as f64 * CREDIT_PER_FIRM * prices * economy;
        book(desks.lending, false, firms, key + 0.06, (0.01, 0.6));
        let homes = people * MORTGAGE_PER_RESIDENT * prices * economy;
        book(desks.mortgage, true, homes, key + 0.03, (0.004, 0.3));
        // технологии удешевляют обслуживание
        let service =
            (vault.deposits + vault.lent + vault.mortgages) * 0.004 / 360.0 * effects.cost;
        vault.cash -= service;
        vault.today.service = service;
        let (today, month) = (vault.today, &mut vault.month);
        month.income += today.income;
        month.interest += today.interest;
        month.lost += today.lost;
        month.service += today.service;
        if self.day.is_multiple_of(MONTH) {
            vault.last_month = Some(std::mem::take(&mut vault.month));
        }
        if shortage > 0.0 {
            self.cash -= shortage;
            if vault.run_day.is_none_or(|day| self.day - day >= MONTH) {
                vault.run_day = Some(self.day);
                self.credit.rating -= 10.0;
                self.notify(phrase!("Банк: Вкладчикам не хватило денег в хранилище банка: доплачено из компании, рейтинг −10"));
            }
        }
        self.buildings[index].vault = Some(vault);
    }
}

/// Имя банка для вкладчиков и заёмщиков.
pub(crate) fn bank_name(owner: &Company) -> Phrase {
    phrase!("Банк «{owner}»", owner = &owner.name)
}

/// Проверка ставки отдела и доли: число от 0 до предела.
fn within(value: f64, max: f64) -> bool {
    (0.0..=max).contains(&value)
}

impl Company {
    fn vault_mut(&mut self, building: BuildingId) -> Result<&mut Vault, Phrase> {
        let vault = self.building_mut(building).and_then(|b| b.vault.as_mut());
        vault.map(AsMut::as_mut).ok_or(phrase!("Это не банк"))
    }

    /// Ставка отдела банка, годовых.
    pub fn set_bank_rate(&mut self, at: UnitRef, rate: f64) -> Reply {
        let desk = self.unit_mut(at).filter(|u| u.kind.def().bank);
        let desk = desk.ok_or(Key("Ставку задают отделам банка"))?;
        if !within(rate, MAX_RATE) {
            return Err(phrase!("Ставка от 0 до 50%"));
        }
        let rate = (rate * 10_000.0 + 0.5).floor() / 10_000.0;
        desk.rate = Some(rate);
        Ok(phrase!("Ставка {rate}%", rate = num(rate * 100.0, 2)))
    }

    /// Перевести деньги компании в хранилище банка; с минусом — из хранилища на счёт компании.
    pub fn move_to_vault(&mut self, building: BuildingId, amount: f64) -> Reply {
        let cash = self.cash;
        let vault = self.vault_mut(building)?;
        if !amount.is_finite() || amount == 0.0 || amount.abs() > 1e12 {
            return Err(phrase!("Неверная сумма"));
        }
        let amount = amount.floor();
        if amount > 0.0 && cash < amount {
            return Err(phrase!("Не хватает денег у компании"));
        }
        if -amount > vault.free() {
            let free = money(vault.free());
            return Err(phrase!(
                "Можно вывести до {free} (резерв 10% вкладов)",
                free
            ));
        }
        vault.cash += amount;
        self.cash -= amount;
        Ok(if amount > 0.0 {
            phrase!("В хранилище банка: {amount}", amount = money(amount))
        } else {
            phrase!("Выведено в компанию: {amount}", amount = money(-amount))
        })
    }

    /// Какую долю хранилища банк отдаёт другим компаниям. Деньги переложит ближайший вечер.
    pub fn set_bank_share(&mut self, building: BuildingId, share: f64) -> Reply {
        let vault = self.vault_mut(building)?;
        if !within(share, MAX_SHARE) {
            return Err(phrase!("Доля от 0 до 50%"));
        }
        vault.share = share;
        let percent = (share * 100.0 + 0.5).floor();
        Ok(phrase!("Для игроков: {percent}% хранилища", percent))
    }

    /// Вечер владельца банка: платежи заёмщиков — в хранилище, долг перед страхованием — со счёта
    /// компании, выделенные другим компаниям деньги — до заданной доли.
    fn collect_bank(&mut self, index: usize) {
        let Some(vault) = &mut self.buildings[index].vault else {
            return;
        };
        let flow = std::mem::take(&mut vault.flow);
        let owed = std::mem::take(&mut vault.owed);
        let want = vault.share * (vault.cash + vault.liquidity) - vault.liquidity;
        let moved = if want > 0.0 {
            want.min((vault.cash + flow).max(0.0))
        } else {
            want.max(-vault.liquidity)
        };
        vault.liquidity += moved;
        vault.cash += flow - moved;
        if owed > 0.0 {
            self.cash -= owed;
            self.credit.rating -= 10.0;
            self.notify(phrase!(
                "Банк: вклады игроков вернуло страхование — с компании {owed}, рейтинг −10",
                owed = money(owed)
            ));
        }
    }
}

impl World {
    /// Открытые частные банки: условия для вкладчиков и заёмщиков.
    pub fn bank_offers(&self, country: &Country) -> Vec<BankOffer> {
        bank_offers(country, &self.companies)
    }

    pub(crate) fn vault(&mut self, account: AccountId) -> Option<&mut Vault> {
        let owner = self.companies.get_mut(account.owner.index())?;
        owner.building_mut(account.building)?.vault.as_deref_mut()
    }

    /// Открытый банк другой компании: имя и ставки вкладов и кредитов.
    pub(super) fn partner(
        &self,
        client: CompanyId,
        account: AccountId,
        own: Key,
    ) -> Result<(Partner, Option<f64>, Option<f64>), Phrase> {
        let owner = self.companies.get(account.owner.index());
        let building = owner.and_then(|o| Some((o, o.building(account.building)?)));
        let open = building.filter(|(_, b)| b.vault.is_some() && !b.stored);
        let (owner, building) = open.ok_or(Key("Банк не найден"))?;
        if account.owner == client {
            return Err(own.into());
        }
        let desks = Desks::new(building);
        let name = bank_name(owner);
        let partner = Partner { account, name };
        let rate = |desk: Option<(f64, &Unit)>| desk.map(|(rate, _)| rate);
        Ok((partner, rate(desks.deposits), rate(desks.lending)))
    }

    /// Вклад до востребования в частном банке другой компании.
    pub fn deposit_in_bank(&mut self, client: CompanyId, account: AccountId, amount: f64) -> Reply {
        let own = Key("В свой банк вклад не положить");
        let (partner, rate, _) = self.partner(client, account, own)?;
        let rate = rate.ok_or(Key("Банк не принимает вклады"))?;
        let min = || phrase!("Вклад от {min_amount}", min_amount = money(MIN_AMOUNT));
        let amount = whole_amount(amount).ok_or_else(min)?;
        let company = &mut self.companies[client.index()];
        if company.cash < amount {
            return Err(phrase!("Не хватает денег"));
        }
        company.credit.check_deposit()?;
        company.cash -= amount;
        let id = company.credit.new_id();
        let percent = rate * 100.0;
        let text = phrase!(
            "Вклад в «{partner}»: {amount} под {percent}%",
            partner = &partner.name,
            amount = money(amount),
            percent = num(percent, 1)
        );
        company.credit.deposits.push(Deposit {
            id,
            amount,
            paid_in: amount,
            rate,
            months: 0,
            ends: None,
            bank: Some(partner),
        });
        if let Some(vault) = self.vault(account) {
            vault.liquidity += amount;
            vault
                .client_deposits
                .push(ClientEntry { client, id, amount });
        }
        Ok(text)
    }

    /// Кредит бизнесу в частном банке другой компании: деньги — из выделенной доли хранилища.
    pub fn borrow_from_bank(
        &mut self,
        client: CompanyId,
        account: AccountId,
        amount: f64,
        months: u32,
    ) -> Reply {
        let own = Key("У своего банка кредит не взять");
        let (partner, _, rate) = self.partner(client, account, own)?;
        let rate = rate.ok_or(Key("Банк не выдаёт кредиты"))?;
        let amount = loan_amount(amount)?;
        // в исходной игре деньги банка списывались до этих проверок и при отказе пропадали
        let credit = &self.companies[client.index()].credit;
        credit.check_loan(LoanKind::Business, months, 10.0)?;
        let limit = credit.loan_limit(self.net_worth(client), 1.0, 10.0);
        if amount > limit {
            return Err(phrase!(
                "Ваш кредитный лимит: {limit}",
                limit = money(limit)
            ));
        }
        let id = credit.next_id;
        let vault = self.vault(account).ok_or(Key("Банк не найден"))?;
        if vault.liquidity < amount {
            return Err(phrase!("У банка нет столько свободных денег"));
        }
        vault.liquidity -= amount;
        vault.client_loans.push(ClientEntry { client, id, amount });
        let company = &mut self.companies[client.index()];
        let kind = LoanKind::Business;
        Ok(company.issue(kind, amount, rate, months, None, Some(partner)))
    }

    /// Закрыть вклад любого банка.
    pub fn withdraw(&mut self, client: CompanyId, deposit: u32) -> Reply {
        let company = &mut self.companies[client.index()];
        let private = |d: &Deposit| matches!(Bank::of(d.bank.as_ref()), Bank::Company(_));
        let found = |d: &Deposit| d.id == deposit && private(d);
        let Some(i) = company.credit.deposits.iter().position(found) else {
            return company.close_deposit(deposit);
        };
        let Deposit { amount, bank, .. } = company.credit.deposits.remove(i);
        let vault = bank.and_then(|bank| self.vault(bank.account));
        // чего нет у банка, возвращает государственное страхование, а банк остаётся ему должен
        let liquidity = vault.as_ref().map_or(0.0, |v| v.liquidity);
        let paid = liquidity.min(amount);
        let insured = (amount - paid).min((INSURED - paid).max(0.0));
        if let Some(vault) = vault {
            vault.liquidity -= paid;
            vault.owed += insured;
            let same = |e: &ClientEntry| (e.client, e.id) == (client, deposit);
            vault.client_deposits.retain(|e| !same(e));
        }
        let back = paid + insured;
        self.companies[client.index()].cash += back;
        let mut text = phrase!("Вклад закрыт: {sum}", sum = money(back));
        if insured > 0.0 {
            text = text.then(phrase!(
                " (из них {insured} — страхование вкладов)",
                insured = money(insured)
            ));
        }
        if back < amount - 0.5 {
            text = text.then(phrase!(
                ". Не застраховано и потеряно: {lost}",
                lost = money(amount - back)
            ));
        }
        Ok(text)
    }

    /// Погасить кредит любого банка досрочно.
    pub fn repay(&mut self, company: CompanyId, loan: u32, amount: f64) -> Reply {
        let reply = self.companies[company.index()].repay_loan(loan, amount);
        self.send_payments(company);
        reply
    }

    /// Передать частным банкам платежи их заёмщика. Банка уже нет — деньги получает государство.
    fn send_payments(&mut self, client: CompanyId) {
        let payments = std::mem::take(&mut self.companies[client.index()].credit.payments);
        for payment in payments {
            let Some(vault) = self.vault(payment.account) else {
                continue;
            };
            vault.flow += payment.amount;
            let same = |e: &ClientEntry| (e.client, e.id) == (client, payment.loan);
            if payment.balance < 1.0 {
                vault.client_loans.retain(|e| !same(e));
            } else if let Some(entry) = vault.client_loans.iter_mut().find(|e| same(e)) {
                entry.amount = payment.balance;
            }
        }
    }

    /// Банкрот больше не клиент: его кредиты банки списывают в убыток, вклады остаются банкам.
    pub(crate) fn forget_bank_client(&mut self, client: CompanyId) {
        let buildings = self.companies.iter_mut().flat_map(|c| &mut c.buildings);
        for vault in buildings.filter_map(|b| b.vault.as_mut()) {
            vault.client_deposits.retain(|e| e.client != client);
            vault.client_loans.retain(|e| e.client != client);
        }
    }

    /// Вечер частных банков: платежи заёмщиков и расчёты владельцев.
    pub(crate) fn settle_banks(&mut self) {
        for client in (0..self.companies.len() as u32).map(CompanyId) {
            if !self.companies[client.index()].credit.payments.is_empty() {
                self.send_payments(client);
            }
        }
        for owner in &mut self.companies {
            for index in 0..owner.buildings.len() {
                owner.collect_bank(index);
            }
        }
    }
}
