//! Раздел «Банки» окна «Банк»: список банков с фильтрами, карточка условий и выбор банка, с
//! которым работает компания. Условия считает `core` ([`di_core::finance::Terms`]), здесь — только показ.

use di_core::{
    BuildingId, Country, Game, UnitRef,
    finance::{Bank, DEPOSIT_TERMS, LOAN_TERMS, MORTGAGE_TERMS, Terms, annuity, building_value},
};
use di_lang::{Key, Phrase, num, phrase, tr};

use super::accounts::Draft;
use super::exchange::{Deed as Window, Tab, field, item, percent, titled};
use super::{Item, Line, city_of_character};
use crate::lines::money;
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
        tr!("Сумма:"),
        Field::BankAmount,
        money(state.amount),
        &[
            (Key("$10 тыс."), 1e4),
            (Key("$100 тыс."), 1e5),
            (Key("$1 млн"), 1e6),
        ],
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
        Sort::Name => a.name.to_string().cmp(&b.name.to_string()),
        Sort::Place => {
            let place = |t: &Terms| t.city.map(|c| country.city(c).name.to_string());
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
const WIDTHS: [f32; 5] = [178., 124., 74., 78., 96.];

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
    let mut left = vec![Line::Text(tr!(
        "→ Вы работаете с: {bank} · ключевая ставка {key} · ваш рейтинг {rating}",
        bank = &chosen.name,
        key = percent(credit.key),
        rating = num(credit.rating.floor(), 0)
    ))];
    if let Some(name) = state.lost(country, game) {
        left.push(Line::Bad(tr!(
            "Банка «{name}» больше нет. Пока вы работаете с государственным.",
            name
        )));
    }
    let here = city_of_character(game, country);
    let place = |place, name: String| {
        let tone = Tone::chosen(state.place == place);
        deed(name, Deed::Place(place), tone)
    };
    left.push(Line::Row(vec![
        place(Place::Anywhere, tr!("Все места")),
        place(Place::Country, tr!("По стране")),
        place(
            Place::Here,
            tr!("В городе: {city}", city = &country.city(here).name),
        ),
        place(Place::Mine, tr!("Где мои здания")),
    ]));
    let kind = |kind, name: String| deed(name, Deed::Kind(kind), Tone::chosen(state.kind == kind));
    left.push(Line::Row(vec![
        kind(Kind::All, tr!("Все банки")),
        kind(Kind::State, tr!("Государственный")),
        kind(Kind::Private, tr!("Частные")),
        kind(Kind::Clients, tr!("Где мои счета")),
    ]));
    left.push(amount_field(state));
    left.push(Line::Row(vec![deed(
        tr!("Только те, кто даст мне эту сумму в долг"),
        Deed::Lends(!state.lends),
        Tone::chosen(state.lends),
    )]));
    let header = |sort, name: String| {
        let tone = Tone::chosen(state.sort == sort);
        deed(name, Deed::Sort(sort), tone)
    };
    let banks = list(country, game, state);
    left.push(Line::Header(
        vec![
            header(Sort::Name, tr!("Банк ({count})", count = banks.len())),
            header(Sort::Place, tr!("Где")),
            header(Sort::Deposit, tr!("Вклад")),
            header(Sort::Loan, tr!("Кредит")),
            header(Sort::Limit, tr!("Даст до")),
        ],
        &WIDTHS,
    ));
    for t in &banks {
        let mark = if t.bank == chosen.bank { "→ " } else { "" };
        // у городского банка город и так в соседнем столбце
        let name = match t.bank {
            Bank::City(_) => tr!("Городской банк"),
            _ => t.name.to_string(),
        };
        let limit = match t.loan.filter(|_| t.no_loan.is_none()) {
            Some(_) => money(t.limit),
            None if t.mortgage.is_some() && t.no_loan.is_none() => tr!("под залог"),
            None if t.no_loan.is_some() => tr!("отказ"),
            None => "—".into(),
        };
        left.push(Line::Record(
            Sticker::Bank,
            vec![
                format!("{mark}{name}"),
                t.city.map_or(tr!("вся страна"), |c| {
                    country.city(c).name.to_string()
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
                (_, true) => tr!("Такую сумму никто не даст. Уменьшите её или уберите другие фильтры."),
                (Place::Here, _) => {
                    tr!("Своих банков в этом городе нет: они есть в крупных городах. Банки «По стране» работают и здесь.")
                }
                (Place::Mine, _) => {
                    tr!("В городах, где стоят ваши здания, своих банков нет. Банки «По стране» работают везде.")
                }
                _ => tr!("Таких банков нет. Уберите часть фильтров."),
            },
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

fn head(a: String, b: String, c: String) -> Line {
    Line::Cells(vec![a, b, c], &TERMS, LIGHT)
}

/// Проценты по вкладу за срок: начисляются каждый день.
pub fn interest(amount: f64, rate: f64, months: u32) -> f64 {
    amount * ((1.0 + rate / 360.0).powf(f64::from(months) * 30.0) - 1.0)
}

/// Платёж в месяц и переплата за весь срок.
fn schedule(amount: f64, rate: f64, terms: &[u32]) -> Vec<Line> {
    let mut out = vec![head(
        tr!("Срок"),
        tr!("Платёж в месяц"),
        tr!("Переплата за срок"),
    )];
    out.extend(terms.iter().map(|&months| {
        let pay = annuity(amount, rate, months);
        cells(
            tr!("{months} мес.", months),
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
        Bank::State => tr!("государство"),
        Bank::National(_) => tr!("частный банк"),
        Bank::City(_) => tr!("частный банк города"),
        Bank::Company(account) => super::quoted(&game.world.companies[account.owner.index()].name),
    };
    let place = t.city.map_or(tr!("работает по всей стране"), |c| {
        tr!("город {city}", city = &country.city(c).name)
    });
    let mut out = vec![
        titled(Sticker::Bank, Line::Title(t.name.clone().to_string())),
        Line::Text(format!("{}.", t.about)),
        Line::Note(tr!("Владелец: {owner} · {place}", owner, place)),
        if t.bank == chosen.bank {
            Line::Entry(
                tr!("→ Вы работаете с этим банком"),
                vec![item(
                    tr!("Открыть вклад или взять кредит"),
                    Window::Tab(Tab::Accounts),
                    Tone::Go,
                )],
            )
        } else {
            let choose = Deed::Choose(t.bank, t.name.clone().to_string());
            Line::Row(vec![deed(tr!("Работать с этим банком"), choose, Tone::Go)])
        },
    ];

    out.push(titled(Sticker::Coin, Line::Heading(tr!("Вклады"))));
    if t.deposits.iter().all(Option::is_none) {
        out.push(Line::Note(tr!("Вкладов не принимает.")));
    } else {
        out.push(head(
            tr!("Срок"),
            tr!("Ставка в год"),
            tr!("Проценты с {sum}", sum = money(sum)),
        ));
        for (months, rate) in DEPOSIT_TERMS.into_iter().zip(t.deposits) {
            let Some(rate) = rate else { continue };
            out.push(if months == 0 {
                let year = money(interest(sum, rate, 12));
                cells(
                    tr!("до востребования"),
                    percent(rate),
                    tr!("{sum} за год", sum = year),
                )
            } else {
                let paid = money(interest(sum, rate, months));
                cells(tr!("{months} мес.", months), percent(rate), paid)
            });
        }
        out.push(Line::Note(match t.insured {
            None => tr!("Вклад вернётся целиком: банк не разоряется. Срочный вклад досрочно — без процентов."),
            Some(most) => tr!("Если банк закроется, государство вернёт до {sum}, остальное пропадёт.", sum = money(most)),
        }));
        out.extend(
            t.no_deposit
                .clone()
                .map(|why| refusal(phrase!("Вклад сейчас не оформят. {reason}.", reason = why))),
        );
    }

    out.push(titled(Sticker::Money, Line::Heading(tr!("Кредит бизнесу"))));
    match t.loan {
        None => out.push(Line::Note(tr!("Кредитов бизнесу не выдаёт."))),
        Some(rate) => {
            let limit = money(t.limit);
            out.push(Line::Text(if t.no_loan.is_none() {
                tr!(
                    "Ставка {rate} в год · сейчас дадут до {limit}",
                    rate = percent(rate),
                    limit
                )
            } else {
                tr!(
                    "Ставка {rate} в год · предел для вас {limit}",
                    rate = percent(rate),
                    limit
                )
            }));
            out.push(Line::Note(tr!("Расчёт на {sum}:", sum = money(sum))));
            out.extend(schedule(sum, rate, &LOAN_TERMS));
        }
    }
    if let Some(rate) = t.mortgage {
        out.push(titled(
            Sticker::Office,
            Line::Heading(tr!("Ипотека под здание")),
        ));
        let best = (best_pledge(game) * t.mortgage_share).floor();
        out.push(Line::Text(tr!(
            "Ставка {rate} в год · до {share}% оценки здания{pledge}",
            rate = percent(rate),
            share = num(t.mortgage_share * 100.0, 0),
            pledge = if best > 0.0 {
                tr!(" · под ваше лучшее — {sum}", sum = money(best))
            } else {
                tr!(" · свободных зданий нет")
            }
        )));
        out.extend(schedule(sum, rate, &MORTGAGE_TERMS));
    }
    if t.loan.is_some() || t.mortgage.is_some() {
        out.push(if t.min_rating > -100.0 {
            Line::Note(tr!("Нужен рейтинг от {needed}, у вас {rating}. Предел зависит от капитала, рейтинга и уже взятых кредитов.", needed = t.min_rating, rating = num(credit.rating.floor(), 0)))
        } else {
            Line::Note(tr!("Даёт при любом рейтинге. Предел зависит от капитала, рейтинга и уже взятых кредитов."))
        });
        if game.company().affairs.loan() > 0.0 && !matches!(t.bank, Bank::Company(_)) {
            out.push(Line::Note(tr!(
                "В ставку входит +1% за плохую репутацию компании."
            )));
        }
        out.extend(
            t.no_loan
                .clone()
                .map(|why| refusal(phrase!("Кредит сейчас не оформят. {reason}.", reason = why))),
        );
    }

    out.push(titled(
        Sticker::Briefcase,
        Line::Heading(tr!("Ваши счета здесь")),
    ));
    let (saved, debt) = accounts(game, t.bank);
    out.push(if is_client(game, t.bank) {
        Line::Text(tr!(
            "На вкладах {saved} · долг {debt}",
            saved = money(saved),
            debt = money(debt)
        ))
    } else {
        Line::Note(tr!("Вкладов и кредитов здесь нет."))
    });
    out
}

fn refusal(why: Phrase) -> Line {
    Line::Bad(why.into())
}
