//! Банки, из которых выбирает компания: государственный, банки страны, городские и банки других
//! компаний ([`super::private_bank`]).
//!
//! У банков страны и городских нет ни денег, ни состояния: их условия — поправки [`Policy`] к
//! условиям госбанка, поэтому в партии они не хранятся. Они не разоряются. Поправки подобраны так,
//! что ни один кредит не дешевле самого выгодного вклада (тест `borrowing_never_pays_for_itself`).

use super::{
    AccountId, DEPOSIT_TERMS, INSURED, LoanKind, MORTGAGE_SHARE, Partner, Reply, bank_offers,
};
use crate::company::{BuildingId, Company, CompanyId};
use crate::country::{CityId, Country, Tier};
use crate::economy::{Purpose, World};
use crate::rounding::round2;
use di_lang::{Key, Phrase, phrase};

/// Условия банка относительно госбанка.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Policy {
    pub name: Key,
    pub about: Key,
    /// Надбавки к ставкам; `None` — банк этого не предлагает.
    deposits: Option<f64>,
    loan: Option<f64>,
    mortgage: Option<f64>,
    /// Доля оценки здания, которую дают под залог.
    mortgage_share: f64,
    /// Множитель предела кредита бизнесу.
    limit: f64,
    /// С какого рейтинга дают в долг.
    min_rating: f64,
}

pub(super) const STATE: Policy = Policy {
    name: Key("Государственный банк"),
    about: Key("Принимает вклады, выдаёт кредиты и ипотеку, покрывает минус на счёте"),
    deposits: Some(0.0),
    loan: Some(0.0),
    mortgage: Some(0.0),
    mortgage_share: MORTGAGE_SHARE,
    limit: 1.0,
    min_rating: 10.0,
};

keyed_table! {
    /// Банки страны. Номер входит в сохранения: новые добавлять только в конец.
    pub enum National: Policy {
        Saver = "saver" => Policy { name: Key("Вкладчик"), about: Key("Лучшие вклады страны, в долг не даёт"), deposits: Some(0.01), loan: None, mortgage: None, mortgage_share: 0.0, limit: 0.0, min_rating: 10.0 },
        Savings = "savings" => Policy { name: Key("Сберкасса"), about: Key("Хорошие вклады, небольшие кредиты"), deposits: Some(0.005), loan: Some(0.01), mortgage: None, mortgage_share: 0.0, limit: 0.8, min_rating: 30.0 },
        Trade = "trade" => Policy { name: Key("Деловой##банк"), about: Key("Дешёвые кредиты надёжным заёмщикам"), deposits: Some(-0.005), loan: Some(-0.005), mortgage: None, mortgage_share: 0.0, limit: 1.0, min_rating: 60.0 },
        Industry = "industry" => Policy { name: Key("Индустриальный"), about: Key("Крупные кредиты на стройку"), deposits: Some(0.0), loan: Some(0.02), mortgage: None, mortgage_share: 0.0, limit: 1.5, min_rating: 50.0 },
        Homes = "homes" => Policy { name: Key("Ипотечный дом"), about: Key("Только ипотека: больше и дешевле под залог здания"), deposits: None, loan: None, mortgage: Some(-0.003), mortgage_share: 0.8, limit: 0.0, min_rating: 40.0 },
        Express = "express" => Policy { name: Key("Экспресс"), about: Key("Дорого, зато при любом рейтинге"), deposits: None, loan: Some(0.08), mortgage: None, mortgage_share: 0.0, limit: 0.5, min_rating: -100.0 },
    }
}

impl Policy {
    /// Городской банк: у каждого города свои условия, одни и те же всю партию.
    fn of_city(seed: i64, city: CityId) -> Self {
        let mut random = Purpose::Lenders.random(seed, 0, u64::from(city.0));
        let mut step = |min, max, step: f64| f64::from(random.integer(min, max)) * step;
        Self {
            name: Key("Городской банк"),
            about: Key("Выгоднее госбанка, но работает только с предприятиями своего города"),
            deposits: Some(step(3, 8, 0.001)),
            loan: Some(step(-8, 5, 0.001)),
            mortgage: None,
            mortgage_share: 0.0,
            limit: round2(step(6, 12, 0.05)),
            min_rating: step(2, 5, 10.0),
        }
    }

    fn deposit_rate(&self, client: &Company, months: u32) -> Option<f64> {
        let state = client.credit.deposit_rate(months);
        Some((state + self.deposits?).max(0.001))
    }

    fn loan_rate(&self, client: &Company, kind: LoanKind) -> Option<f64> {
        let extra = match kind {
            LoanKind::Business => self.loan?,
            LoanKind::Mortgage => self.mortgage?,
        };
        let state = client.credit.loan_rate(kind, client.stage);
        Some(state + extra + client.affairs.loan())
    }

    /// Сколько банк даст бизнесу при капитале `net_worth`.
    fn limit(&self, client: &Company, net_worth: f64) -> f64 {
        client
            .credit
            .loan_limit(net_worth, self.limit, self.min_rating)
    }
}

/// Банк, с которым работает компания.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Bank {
    #[default]
    State,
    National(National),
    City(CityId),
    Company(AccountId),
}

/// Владелец счёта у банков страны и городских: такой компании не бывает. Благодаря этому вклады и
/// кредиты в них хранятся в прежнем виде партии.
const NOBODY: CompanyId = CompanyId(u32::MAX);
/// С этого номера идут городские банки, до него — [`National`].
const CITY_BANKS: u32 = 1000;

impl Bank {
    /// Банк вклада или кредита.
    pub fn of(partner: Option<&Partner>) -> Self {
        let Some(account) = partner.map(|p| p.account) else {
            return Self::State;
        };
        if account.owner != NOBODY {
            return Self::Company(account);
        }
        let number = account.building.0;
        if let Some(city) = number.checked_sub(CITY_BANKS) {
            return Self::City(CityId(city as u16));
        }
        National::from_index(number as usize).map_or(Self::State, Self::National)
    }

    fn account(self) -> Option<AccountId> {
        let number = match self {
            Self::State => return None,
            Self::Company(account) => return Some(account),
            Self::National(bank) => bank.index() as u32,
            Self::City(city) => CITY_BANKS + u32::from(city.0),
        };
        Some(AccountId {
            owner: NOBODY,
            building: BuildingId(number),
        })
    }
}

/// Условия банка для одной компании сегодня: ровно на них банк и выдаст деньги.
#[derive(Clone, Debug, PartialEq)]
pub struct Terms {
    pub bank: Bank,
    pub name: Phrase,
    pub about: Key,
    /// `None` — работает по всей стране.
    pub city: Option<CityId>,
    /// Ставки вкладов по [`DEPOSIT_TERMS`].
    pub deposits: [Option<f64>; DEPOSIT_TERMS.len()],
    pub loan: Option<f64>,
    pub mortgage: Option<f64>,
    /// Доля оценки здания, которую дают под залог.
    pub mortgage_share: f64,
    /// Сколько ещё дадут кредитом бизнесу.
    pub limit: f64,
    pub min_rating: f64,
    /// Сколько вклада вернёт государство, если банка не станет. `None` — банк не разоряется.
    pub insured: Option<f64>,
    /// Почему сейчас не примут вклад и не дадут в долг.
    pub no_deposit: Option<Phrase>,
    pub no_loan: Option<Phrase>,
}

impl World {
    /// Все банки, с которыми может работать компания: госбанк, банки страны, городские, банки компаний.
    pub fn banks(&self, country: &Country, client: CompanyId) -> Vec<Terms> {
        let national = National::ALL.iter().map(|&bank| Bank::National(bank));
        let cities = country.city_ids().map(Bank::City);
        let offers = bank_offers(country, &self.companies);
        let private = offers.iter().map(|offer| Bank::Company(offer.account));
        std::iter::once(Bank::State)
            .chain(national)
            .chain(cities)
            .chain(private)
            .filter_map(|bank| self.bank_terms(country, client, bank).ok())
            .collect()
    }

    /// Условия банка для компании. Ошибка — банка нет или он её собственный.
    pub fn bank_terms(
        &self,
        country: &Country,
        client: CompanyId,
        bank: Bank,
    ) -> Result<Terms, Phrase> {
        let company = &self.companies[client.index()];
        let credit = &company.credit;
        let worth = self.net_worth(client);
        if let Bank::Company(account) = bank {
            let (partner, deposit, loan) =
                self.partner(client, account, Key("Это ваш собственный банк"))?;
            let owner = &self.companies[account.owner.index()];
            let building = owner.building(account.building);
            let vault = building.and_then(|b| b.vault.as_ref());
            let liquidity = vault.map_or(0.0, |v| v.liquidity);
            return Ok(Terms {
                bank,
                name: partner.name,
                about: Key("Банк другой компании: деньги, ставки и риск — её владельца"),
                city: building.and_then(|b| country.city_of(b.plot)),
                deposits: [deposit, None, None],
                loan,
                mortgage: None,
                mortgage_share: 0.0,
                limit: STATE.limit(company, worth).min(liquidity.floor()),
                min_rating: STATE.min_rating,
                insured: Some(INSURED),
                no_deposit: credit.check_deposit().err(),
                no_loan: credit.check_borrower(STATE.min_rating).err(),
            });
        }
        let (policy, city) = self.policy(country, bank)?;
        let name = match city {
            Some(id) => phrase!(
                "{bank}, {city}##городской банк",
                bank = policy.name,
                city = &country.city(id).name
            ),
            None => policy.name.into(),
        };
        let outsider = city.and_then(|id| outsider(country, company, id));
        Ok(Terms {
            bank,
            name,
            about: policy.about,
            city,
            deposits: DEPOSIT_TERMS.map(|months| policy.deposit_rate(company, months)),
            loan: policy.loan_rate(company, LoanKind::Business),
            mortgage: policy.loan_rate(company, LoanKind::Mortgage),
            mortgage_share: policy.mortgage_share,
            limit: policy.limit(company, worth),
            min_rating: policy.min_rating,
            insured: None,
            no_deposit: outsider.clone().or(credit.check_deposit().err()),
            no_loan: outsider.or(credit.check_borrower(policy.min_rating).err()),
        })
    }

    /// Поправки банка без хранилища и его город.
    fn policy(&self, country: &Country, bank: Bank) -> Result<(Policy, Option<CityId>), Phrase> {
        match bank {
            Bank::State => Ok((STATE, None)),
            Bank::National(bank) => Ok((*bank.def(), None)),
            Bank::City(id)
                if country
                    .cities
                    .get(id.index())
                    .is_some_and(|c| c.tier >= Tier::BigCity) =>
            {
                Ok((Policy::of_city(self.seed, id), Some(id)))
            }
            _ => Err(phrase!("Банк не найден")),
        }
    }

    /// Поправки банка и его имя для договора, если он работает с этой компанией.
    fn contract(
        &self,
        country: &Country,
        client: CompanyId,
        bank: Bank,
    ) -> Result<(Policy, Option<Partner>), Phrase> {
        let (policy, city) = self.policy(country, bank)?;
        let company = &self.companies[client.index()];
        if let Some(why) = city.and_then(|id| outsider(country, company, id)) {
            return Err(why);
        }
        let name = self.bank_terms(country, client, bank)?.name;
        let partner = bank.account().map(|account| Partner { account, name });
        Ok((policy, partner))
    }

    /// Открыть вклад в любом банке.
    pub fn open_deposit(
        &mut self,
        country: &Country,
        client: CompanyId,
        bank: Bank,
        amount: f64,
        months: u32,
    ) -> Reply {
        if let Bank::Company(account) = bank {
            if months != 0 {
                return Err(phrase!("Банк принимает вклады только до востребования"));
            }
            return self.deposit_in_bank(client, account, amount);
        }
        let (policy, partner) = self.contract(country, client, bank)?;
        let company = &mut self.companies[client.index()];
        let rate = policy.deposit_rate(company, months);
        let rate = rate.ok_or(Key("Банк не принимает вклады"))?;
        company.place_deposit(amount, months, rate, partner)
    }

    /// Взять кредит бизнесу в любом банке.
    pub fn take_loan(
        &mut self,
        country: &Country,
        client: CompanyId,
        bank: Bank,
        amount: f64,
        months: u32,
    ) -> Reply {
        if let Bank::Company(account) = bank {
            return self.borrow_from_bank(client, account, amount, months);
        }
        let (policy, partner) = self.contract(country, client, bank)?;
        self.borrow_by(client, &policy, partner, amount, months)
    }

    /// Взять ипотеку под своё здание в любом банке.
    pub fn take_mortgage(
        &mut self,
        country: &Country,
        client: CompanyId,
        bank: Bank,
        amount: f64,
        months: u32,
        building: BuildingId,
    ) -> Reply {
        if let Bank::Company(_) = bank {
            return Err(phrase!("Банк не выдаёт ипотеку"));
        }
        let (policy, partner) = self.contract(country, client, bank)?;
        let company = &mut self.companies[client.index()];
        company.mortgage_by(&policy, partner, amount, months, building)
    }

    pub(super) fn borrow_by(
        &mut self,
        client: CompanyId,
        policy: &Policy,
        partner: Option<Partner>,
        amount: f64,
        months: u32,
    ) -> Reply {
        let net_worth = self.net_worth(client);
        let company = &mut self.companies[client.index()];
        let rate = policy.loan_rate(company, LoanKind::Business);
        let rate = rate.ok_or(Key("Банк не выдаёт кредиты бизнесу"))?;
        let limit = policy.limit(company, net_worth);
        company.borrow_loan(amount, months, rate, limit, policy.min_rating, partner)
    }
}

impl Company {
    pub(super) fn mortgage_by(
        &mut self,
        policy: &Policy,
        partner: Option<Partner>,
        amount: f64,
        months: u32,
        building: BuildingId,
    ) -> Reply {
        let rate = policy.loan_rate(self, LoanKind::Mortgage);
        let rate = rate.ok_or(Key("Банк не выдаёт ипотеку"))?;
        let (share, min_rating) = (policy.mortgage_share, policy.min_rating);
        self.pledge(amount, months, building, rate, share, min_rating, partner)
    }
}

/// Почему городской банк не работает с компанией: у неё нет здания в этом городе.
fn outsider(country: &Country, company: &Company, city: CityId) -> Option<Phrase> {
    let mut open = company.buildings.iter().filter(|b| !b.stored);
    let here = open.any(|b| country.city_of(b.plot) == Some(city));
    (!here).then(|| {
        let name = &country.city(city).name;
        phrase!("Нужно ваше здание в этом городе: {name}", name)
    })
}
