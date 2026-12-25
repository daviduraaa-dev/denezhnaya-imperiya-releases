//! Раздел «Банки» окна «Банк»: список банков с фильтрами, карточка условий и выбор банка, с
//! которым работает компания. Условия считает `core` ([`di_core::finance::Terms`]), здесь — только показ.

use di_core::{
    BuildingId, Country, Game, UnitRef,
    finance::{Bank, DEPOSIT_TERMS, LOAN_TERMS, MORTGAGE_TERMS, Terms, annuity, building_value},
    format::money,
};

use super::accounts::Draft;
use super::exchange::{Deed as Window, Tab, field, item, percent, titled};
use super::{Item, Line, city_of_character};
use crate::lines::{Field, Tone};
use crate::stickers::Sticker;
use crate::widgets::LIGHT;

/// Где работает банк.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    #[default]
    Anywhere,
    /// Банки всей страны.
    Country,
    /// Банки города, в котором персонаж.
    Here,
    /// Банки городов, где у компании есть здания.
    Mine,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    All,
    State,
    Private,
    /// Банки, где у компании вклад или кредит.
    Clients,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    Name,
    Place,
    #[default]
    Deposit,
    Loan,
    Limit,
}

#[derive(Clone, Debug, PartialEq)]
pub struct State {
    /// С кем работаем: банк и его имя — на случай, если банка не станет.
    chosen: Option<(Bank, String)>,
    /// Чья карточка открыта; `None` — выбранного банка.
    pub viewed: Option<Bank>,
    pub place: Place,
    pub kind: Kind,
    pub sort: Sort,
    /// Только банки, которые дадут в долг [`State::amount`].
    pub lends: bool,
    /// Сумма вклада или кредита, для которой считаются выплаты.
    pub amount: f64,
    /// Договор, который игрок проверяет перед подписью.
    pub draft: Option<Draft>,
    /// Здание в залог; `None` — самое дорогое.
    pub pledge: Option<BuildingId>,
    /// Кредит, график которого открыт.
    pub schedule: Option<u32>,
    /// Какой из своих банков показан.
    pub own: Option<BuildingId>,
    /// Введённая, но ещё не заданная ставка отдела своего банка, %.
    pub rate: Option<(UnitRef, f64)>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            chosen: None,
            viewed: None,
            place: Place::default(),
            kind: Kind::default(),
            sort: Sort::default(),
            lends: false,
            amount: 100_000.0,
            draft: None,
            pledge: None,
            schedule: None,
            own: None,
            rate: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Deed {
    View(Bank),
    Choose(Bank, String),
    Place(Place),
    Kind(Kind),
    Sort(Sort),
    Lends(bool),
}

impl State {
    pub fn act(&mut self, deed: Deed) {
        match deed {
            Deed::View(bank) => self.viewed = Some(bank),
            Deed::Choose(bank, name) => {
                self.chosen = Some((bank, name));
                self.draft = None;
            }
            Deed::Place(place) => self.place = place,
            Deed::Kind(kind) => self.kind = kind,
            Deed::Sort(sort) => self.sort = sort,
            Deed::Lends(yes) => self.lends = yes,
        }
    }

    /// Банк, с которым работает компания: выбранный, а без выбора — банк последнего договора.
    /// Закрывшийся банк заменяет государственный.
    pub fn chosen(&self, country: &Country, game: &Game) -> Terms {
        let credit = &game.company().credit;
        let deposits = credit.deposits.iter().map(|d| (d.id, d.bank.as_ref()));
        let loans = credit.loans.iter().map(|l| (l.id, l.bank.as_ref()));
        let last = deposits.chain(loans).max_by_key(|(id, _)| *id);
        let terms = |bank| game.world.bank_terms(country, game.player, bank);
        let chosen = match &self.chosen {
            Some((bank, _)) => Some(*bank),
            None => last.map(|(_, partner)| Bank::of(partner)),
        };
        chosen
            .and_then(|bank| terms(bank).ok())
            .or_else(|| terms(Bank::State).ok())
            .expect("госбанк есть всегда")
    }

    /// Имя выбранного банка, которого больше нет.
    fn lost(&self, country: &Country, game: &Game) -> Option<&str> {
        let (bank, name) = self.chosen.as_ref()?;
        let gone = game.world.bank_terms(country, game.player, *bank).is_err();
        gone.then_some(name)
    }
}

/// Вклады и долги компании в этом банке, $.
fn accounts(game: &Game, bank: Bank) -> (f64, f64) {
    let credit = &game.company().credit;
    let deposits = credit.deposits.iter();
    let deposits = deposits.filter(|d| Bank::of(d.bank.as_ref()) == bank);
    let loans = credit.loans.iter();
    let loans = loans.filter(|l| Bank::of(l.bank.as_ref()) == bank);
    (
        deposits.map(|d| d.amount).sum::<f64>() + 0.0,
        loans.map(|l| l.balance + l.fee).sum::<f64>() + 0.0,
    )
}

/// Есть ли у компании договоры с банком: вклад или кредит.
fn is_client(game: &Game, bank: Bank) -> bool {
    let credit = &game.company().credit;
    let mut deposits = credit.deposits.iter();
    let mut loans = credit.loans.iter();
    deposits.any(|d| Bank::of(d.bank.as_ref()) == bank)
        || loans.any(|l| Bank::of(l.bank.as_ref()) == bank)
}

/// Самое дорогое здание без залога: больше под одно здание не дадут.
fn best_pledge(game: &Game) -> f64 {
    let company = game.company();
    let free = company.buildings.iter();
    let free = free.filter(|b| company.credit.collateral(b.id).is_none());
    free.map(building_value).fold(0.0, f64::max)
}

/// Поле суммы: одно на все разделы банка.
pub fn amount_field(state: &State) -> Line {
    field(
        "Сумма:",
        Field::BankAmount,
        money(state.amount),
        &[("$10 тыс.", 1e4), ("$100 тыс.", 1e5), ("$1 млн", 1e6)],
    )
}

/// Банки по фильтрам и порядку окна.
pub fn list(country: &Country, game: &Game, state: &State) -> Vec<Terms> {
    let here = city_of_character(game, country);
    let buildings = game.company().buildings.iter().filter(|b| !b.stored);
    let mine: Vec<_> = buildings.filter_map(|b| country.city_of(b.plot)).collect();
    let pledge = best_pledge(game);
    let mut banks = game.world.banks(country, game.player);
    banks.retain(|t| {
        let place = match state.place {
            Place::Anywhere => true,
            Place::Country => t.city.is_none(),
            Place::Here => t.city == Some(here),
            Place::Mine => t.city.is_some_and(|c| mine.contains(&c)),
        };
        let kind = match state.kind {
            Kind::All => true,
            Kind::State => t.bank == Bank::State,
            Kind::Private => t.bank != Bank::State,
            Kind::Clients => is_client(game, t.bank),
        };
        place && kind && (!state.lends || lends(t, state.amount, pledge))
    });
    // стабильная сортировка: равные остаются в порядке «госбанк, банки страны, городские»
    let down = |x: Option<f64>| -x.unwrap_or(-1.0);
    banks.sort_by(|a, b| match state.sort {
        Sort::Name => a.name.cmp(&b.name),
        Sort::Place => {
            let place = |t: &Terms| t.city.map(|c| country.city(c).name.as_str());
            place(a).cmp(&place(b))
        }
        Sort::Deposit => down(best_deposit(a)).total_cmp(&down(best_deposit(b))),
        Sort::Loan => {
            let rate = |t: &Terms| t.loan.or(t.mortgage).unwrap_or(f64::MAX);
            rate(a).total_cmp(&rate(b))
        }
        Sort::Limit => b.limit.total_cmp(&a.limit),
    });
    banks
}

/// Даст ли банк в долг эту сумму кредитом или под залог лучшего здания.
fn lends(t: &Terms, amount: f64, pledge: f64) -> bool {
    let loan = t.loan.is_some() && t.limit >= amount;
    let mortgage = t.mortgage.is_some() && (pledge * t.mortgage_share).floor() >= amount;
    t.no_loan.is_none() && (loan || mortgage)
}

fn best_deposit(t: &Terms) -> Option<f64> {
    t.deposits.iter().flatten().copied().reduce(f64::max)
}

fn deed(label: impl Into<String>, deed: Deed, tone: Tone) -> Item {
    item(label, Window::Bank(deed), tone)
}

/// Банк, где работает, лучший вклад, кредит, сколько даст.
const WIDTHS: [f32; 5] = [198., 124., 64., 66., 98.];

fn or_dash(rate: Option<f64>) -> String {
    rate.map_or("—".into(), percent)
}

pub fn contents(country: &Country, game: &Game, state: &State) -> (Vec<Line>, Vec<Line>) {
    let chosen = state.chosen(country, game);
    let viewed = state
        .viewed
        .and_then(|bank| game.world.bank_terms(country, game.player, bank).ok())
        .unwrap_or_else(|| chosen.clone());
    let credit = &game.company().credit;
    let mut left = vec![Line::Text(format!(
        "→ Вы работаете с: {} · ключевая ставка {} · ваш рейтинг {:.0}",
        chosen.name,
        percent(credit.key),
        credit.rating.floor()
    ))];
    if let Some(name) = state.lost(country, game) {
        left.push(Line::Bad(format!(
            "Банка «{name}» больше нет. Пока вы работаете с государственным."
        )));
    }
    let here = city_of_character(game, country);
    let place = |place, name: &str| {
        let tone = Tone::chosen(state.place == place);
        deed(name, Deed::Place(place), tone)
    };
    left.push(Line::Row(vec![
        place(Place::Anywhere, "Все места"),
        place(Place::Country, "По стране"),
        place(
            Place::Here,
            &format!("В городе: {}", country.city(here).name),
        ),
        place(Place::Mine, "Где мои здания"),
    ]));
    let kind = |kind, name: &str| deed(name, Deed::Kind(kind), Tone::chosen(state.kind == kind));
    left.push(Line::Row(vec![
        kind(Kind::All, "Все банки"),
        kind(Kind::State, "Государственный"),
        kind(Kind::Private, "Частные"),
        kind(Kind::Clients, "Где мои счета"),
    ]));
    left.push(amount_field(state));
    left.push(Line::Row(vec![deed(
        "Только те, кто даст мне эту сумму в долг",
        Deed::Lends(!state.lends),
        Tone::chosen(state.lends),
    )]));
    let header = |sort, name: &str| {
        let tone = Tone::chosen(state.sort == sort);
        deed(name, Deed::Sort(sort), tone)
    };
    let banks = list(country, game, state);
    left.push(Line::Header(
        vec![
            header(Sort::Name, &format!("Банк ({})", banks.len())),
            header(Sort::Place, "Где"),
            header(Sort::Deposit, "Вклад"),
            header(Sort::Loan, "Кредит"),
            header(Sort::Limit, "Даст до"),
        ],
        &WIDTHS,
    ));
    for t in &banks {
        let mark = if t.bank == chosen.bank { "→ " } else { "" };
        // у городского банка город и так в соседнем столбце
        let name = match t.bank {
            Bank::City(_) => "Городской банк",
            _ => t.name.as_str(),
        };
        let limit = match t.loan.filter(|_| t.no_loan.is_none()) {
            Some(_) => money(t.limit),
            None if t.mortgage.is_some() && t.no_loan.is_none() => "под залог".into(),
            None if t.no_loan.is_some() => "отказ".into(),
            None => "—".into(),
        };
        left.push(Line::Record(
            Sticker::Bank,
            vec![
                format!("{mark}{name}"),
                t.city.map_or("вся страна".into(), |c| {
                    country.city(c).name.clone()
                }),
                or_dash(best_deposit(t)),
                or_dash(t.loan.or(t.mortgage)),
                limit,
            ],
            &WIDTHS,
            super::Action::Exchange(Window::Bank(Deed::View(t.bank))),
            Tone::chosen(t.bank == viewed.bank),
        ));
    }
    if banks.is_empty() {
        left.push(Line::Note(
            match (state.place, state.lends) {
                (_, true) => "Такую сумму никто не даст. Уменьшите её или уберите другие фильтры.",
                (Place::Here, _) => {
                    "Своих банков в этом городе нет: они есть в крупных городах. Банки «По стране» работают и здесь."
                }
                (Place::Mine, _) => {
                    "В городах, где стоят ваши здания, своих банков нет. Банки «По стране» работают везде."
                }
                _ => "Таких банков нет. Уберите часть фильтров.",
            }
            .into(),
        ));
    }
    (left, card(country, game, state, &viewed, &chosen))
}

/// Столбцы таблиц карточки: срок, ставка или платёж, итог.
const TERMS: [f32; 3] = [170., 150., 200.];

fn cells(a: impl Into<String>, b: impl Into<String>, c: impl Into<String>) -> Line {
    Line::Cells(
        vec![a.into(), b.into(), c.into()],
        &TERMS,
        bevy::color::Color::WHITE,
    )
}

fn head(a: &str, b: &str, c: &str) -> Line {
    Line::Cells(vec![a.into(), b.into(), c.into()], &TERMS, LIGHT)
}

/// Проценты по вкладу за срок: начисляются каждый день.
pub fn interest(amount: f64, rate: f64, months: u32) -> f64 {
    amount * ((1.0 + rate / 360.0).powf(f64::from(months) * 30.0) - 1.0)
}

/// Платёж в месяц и переплата за весь срок.
fn schedule(amount: f64, rate: f64, terms: &[u32]) -> Vec<Line> {
    let mut out = vec![head("Срок", "Платёж в месяц", "Переплата за срок")];
    out.extend(terms.iter().map(|&months| {
        let pay = annuity(amount, rate, months);
        cells(
            format!("{months} мес."),
            money(pay),
            money(pay * f64::from(months) - amount),
        )
    }));
    out
}

/// Карточка: всё, что банк предлагает компании сегодня.
fn card(country: &Country, game: &Game, state: &State, t: &Terms, chosen: &Terms) -> Vec<Line> {
    let (credit, sum) = (&game.company().credit, state.amount);
    let owner = match t.bank {
        Bank::State => "государство".into(),
        Bank::National(_) => "частный банк".into(),
        Bank::City(_) => "частный банк города".into(),
        Bank::Company(account) => {
            format!("«{}»", game.world.companies[account.owner.index()].name)
        }
    };
    let place = t.city.map_or("работает по всей стране".into(), |c| {
        format!("город {}", country.city(c).name)
    });
    let mut out = vec![
        titled(Sticker::Bank, Line::Title(t.name.clone())),
        Line::Text(format!("{}.", t.about)),
        Line::Note(format!("Владелец: {owner} · {place}")),
        if t.bank == chosen.bank {
            Line::Entry(
                "→ Вы работаете с этим банком".into(),
                vec![item(
                    "Открыть вклад или взять кредит",
                    Window::Tab(Tab::Accounts),
                    Tone::Go,
                )],
            )
        } else {
            let choose = Deed::Choose(t.bank, t.name.clone());
            Line::Row(vec![deed("Работать с этим банком", choose, Tone::Go)])
        },
    ];

    out.push(titled(Sticker::Coin, Line::Heading("Вклады".into())));
    if t.deposits.iter().all(Option::is_none) {
        out.push(Line::Note("Вкладов не принимает.".into()));
    } else {
        out.push(head(
            "Срок",
            "Ставка в год",
            &format!("Проценты с {}", money(sum)),
        ));
        for (months, rate) in DEPOSIT_TERMS.into_iter().zip(t.deposits) {
            let Some(rate) = rate else { continue };
            out.push(if months == 0 {
                let year = money(interest(sum, rate, 12));
                cells("до востребования", percent(rate), format!("{year} за год"))
            } else {
                let paid = money(interest(sum, rate, months));
                cells(format!("{months} мес."), percent(rate), paid)
            });
        }
        out.push(Line::Note(match t.insured {
            None => "Вклад вернётся целиком: банк не разоряется. Срочный вклад досрочно — без процентов."
                .into(),
            Some(most) => format!(
                "Если банк закроется, государство вернёт до {}, остальное пропадёт.",
                money(most)
            ),
        }));
        out.extend(t.no_deposit.clone().map(|why| refusal("Вклад", why)));
    }

    out.push(titled(
        Sticker::Money,
        Line::Heading("Кредит бизнесу".into()),
    ));
    match t.loan {
        None => out.push(Line::Note("Кредитов бизнесу не выдаёт.".into())),
        Some(rate) => {
            out.push(Line::Text(format!(
                "Ставка {} в год · {} {}",
                percent(rate),
                if t.no_loan.is_none() {
                    "сейчас дадут до"
                } else {
                    "предел для вас"
                },
                money(t.limit)
            )));
            out.push(Line::Note(format!("Расчёт на {}:", money(sum))));
            out.extend(schedule(sum, rate, &LOAN_TERMS));
        }
    }
    if let Some(rate) = t.mortgage {
        out.push(titled(
            Sticker::Office,
            Line::Heading("Ипотека под здание".into()),
        ));
        let best = (best_pledge(game) * t.mortgage_share).floor();
        out.push(Line::Text(format!(
            "Ставка {} в год · до {:.0}% оценки здания{}",
            percent(rate),
            t.mortgage_share * 100.0,
            if best > 0.0 {
                format!(" · под ваше лучшее — {}", money(best))
            } else {
                " · свободных зданий нет".into()
            }
        )));
        out.extend(schedule(sum, rate, &MORTGAGE_TERMS));
    }
    if t.loan.is_some() || t.mortgage.is_some() {
        out.push(if t.min_rating > -100.0 {
            Line::Note(format!(
                "Нужен рейтинг от {}, у вас {:.0}. Предел зависит от капитала, рейтинга и уже взятых кредитов.",
                t.min_rating,
                credit.rating.floor()
            ))
        } else {
            Line::Note("Даёт при любом рейтинге. Предел зависит от капитала, рейтинга и уже взятых кредитов.".into())
        });
        if game.company().affairs.loan() > 0.0 && !matches!(t.bank, Bank::Company(_)) {
            out.push(Line::Note(
                "В ставку входит +1% за плохую репутацию компании.".into(),
            ));
        }
        out.extend(t.no_loan.clone().map(|why| refusal("Кредит", why)));
    }

    out.push(titled(
        Sticker::Briefcase,
        Line::Heading("Ваши счета здесь".into()),
    ));
    let (saved, debt) = accounts(game, t.bank);
    out.push(if is_client(game, t.bank) {
        Line::Text(format!(
            "На вкладах {} · долг {}",
            money(saved),
            money(debt)
        ))
    } else {
        Line::Note("Вкладов и кредитов здесь нет.".into())
    });
    out
}

fn refusal(what: &str, why: String) -> Line {
    Line::Bad(format!("{what} сейчас не оформят. {why}."))
}
