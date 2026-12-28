//! Окно «Менеджеры» (H): кого можно нанять, сколько это стоит, в каких пределах они работают и что
//! уже решили. Правила — в `di_core::managers`.
//!
//! Здесь только содержимое: обычные функции без Bevy, их проверяют тесты.

use di_core::{
    Command, Country, Game, Source, UnitKind, UnitRef,
    affairs::{By, Resolved, capital},
    format::{date, money},
    managers::{Decision, Limit, LimitDef, Role, What},
};

use super::{Action, Contents, Item, Line, business, event};
use crate::lines::{Field, Tone};
use crate::stickers::Sticker;
use crate::widgets::GOLD;

/// Решений на странице журнала.
const PAGE: usize = 8;
/// Должность, состояние, зарплата в месяц, решений.
const WIDTHS: [f32; 4] = [208., 176., 118., 84.];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Deed {
    Select(Role),
    Hire(Role, bool),
    Limit(Limit, f64),
    /// Страница журнала.
    Page(usize),
    /// Открыть отдел, о котором запись журнала.
    Unit(UnitRef),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    pub role: Role,
    pub page: usize,
}

impl Default for State {
    fn default() -> Self {
        Self {
            role: Role::Affairs,
            page: 0,
        }
    }
}

impl State {
    pub fn act(&mut self, deed: Deed) -> Option<Command> {
        match deed {
            Deed::Select(role) => self.role = role,
            Deed::Page(page) => self.page = page,
            Deed::Hire(role, hire) => {
                self.role = role;
                return Some(Command::Manager(role, hire));
            }
            Deed::Limit(limit, value) => return Some(Command::ManagerLimit(limit, value)),
            // отдел открывает [`super::Windows`]
            Deed::Unit(_) => {}
        }
        None
    }
}

fn item(label: impl Into<String>, deed: Deed, tone: Tone) -> Item {
    (label.into(), Action::Manager(deed), tone)
}

fn sticker(role: Role) -> Sticker {
    match role {
        Role::Affairs => Sticker::Briefcase,
        Role::Buyer => Sticker::Cart,
        Role::Prices => Sticker::Coin,
        Role::Staff => Sticker::Office,
        Role::Logistics => Sticker::Truck,
    }
}

/// Чего нет у компании, чтобы менеджеру было чем заняться.
fn idle(game: &Game, role: Role) -> Option<&'static str> {
    let buildings = &game.company().buildings;
    let has = |fits: fn(UnitKind) -> bool| {
        let mut units = buildings.iter().flat_map(|b| b.units());
        units.any(|(_, u)| fits(u.kind))
    };
    let (busy, need) = match role {
        Role::Affairs => (!buildings.is_empty(), "предприятия"),
        Role::Buyer => (has(|k| k == UnitKind::Purchase), "отделы «Закупка»"),
        Role::Prices => (has(|k| k == UnitKind::Retail), "торговые залы"),
        Role::Staff => (has(|k| k.def().workers > 0), "отделы с работниками"),
        Role::Logistics => (
            has(|k| matches!(k, UnitKind::Purchase | UnitKind::Sales)),
            "закупка и оптовый сбыт",
        ),
    };
    (!busy).then_some(need)
}

pub fn contents(country: &Country, game: &Game, state: &State) -> Contents {
    Contents {
        left: team(country, game, state),
        right: role(game, state.role),
    }
}

/// Левый столбец: общий предел, должности и журнал.
fn team(country: &Country, game: &Game, state: &State) -> Vec<Line> {
    let company = game.company();
    let managers = &company.managers;
    let mut out = vec![Line::Note(
        "Менеджер берёт на себя одну рутину и держится пределов, которые задаёте вы. Строить, продавать и брать кредиты он не станет."
            .into(),
    )];
    let head = ["Должность", "Состояние", "В месяц", "Решений"];
    let head = head.map(str::to_owned).to_vec();
    out.push(Line::Cells(head, &WIDTHS, GOLD));
    for &role in Role::ALL {
        let manager = managers.get(role);
        let status = match manager {
            None => "не нанят",
            Some(m) if !m.working => "ждёт денег",
            Some(_) if idle(game, role).is_some() => "нечего вести",
            Some(_) => "работает",
        };
        let cells = vec![
            role.def().name.into(),
            status.into(),
            money(company.manager_pay(role)),
            manager.map_or("—".into(), |m| m.done.to_string()),
        ];
        let tone = Tone::chosen(state.role == role);
        let select = Action::Manager(Deed::Select(role));
        out.push(Line::Record(sticker(role), cells, &WIDTHS, select, tone));
    }
    let pay: f64 = Role::ALL
        .iter()
        .filter(|&&r| managers.get(r).is_some())
        .map(|&r| company.manager_pay(r))
        .sum();
    if managers.any() {
        out.push(Line::Text(format!(
            "Все вместе: {} в месяц. Зарплата списывается каждый день и растёт вместе с доходом компании.",
            money(pay)
        )));
    }
    out.extend(limit(game, Limit::Reserve));
    out.push(Line::Note(
        "Общий предел: ниже него счёт не опустят ни решения менеджеров, ни их зарплата. Кому не хватает, тот ждёт и денег не берёт."
            .into(),
    ));
    journal(&mut out, country, game, state.page);
    out
}

/// Запись журнала: ивент или решение об отделе.
enum Entry<'a> {
    Event(&'a Resolved),
    Unit(&'a Decision),
}

impl Entry<'_> {
    fn day(&self) -> u32 {
        match self {
            Self::Event(r) => r.day,
            Self::Unit(d) => d.day,
        }
    }
}

/// Решения всех менеджеров от свежих к старым.
fn journal(out: &mut Vec<Line>, country: &Country, game: &Game, page: usize) {
    let company = game.company();
    let events = company.affairs.log.iter().filter(|r| r.by == By::Managers);
    let units = company.managers.log.iter().map(Entry::Unit);
    let mut log: Vec<Entry> = events.map(Entry::Event).chain(units).collect();
    log.sort_by_key(Entry::day);
    out.push(Line::Heading("Журнал решений".into()));
    if log.is_empty() {
        out.push(Line::Note(
            "Пока пусто. Здесь видно, что, где и почему изменил каждый менеджер.".into(),
        ));
        return;
    }
    let pages = log.len().div_ceil(PAGE);
    let page = page.min(pages - 1);
    for entry in log.iter().rev().skip(page * PAGE).take(PAGE) {
        match entry {
            Entry::Event(solved) => {
                out.push(Line::Note(format!(
                    "{} · {} · {}",
                    date(solved.day),
                    Role::Affairs.def().name,
                    event::place(country, solved.event, solved.scene)
                )));
                let brand = solved.outcome().brand;
                let change = event::changes(solved.reputation, solved.money, brand);
                out.push(Line::Text(format!(
                    "{}: {}. {}",
                    solved.event.def().name,
                    solved.choice().label.to_lowercase(),
                    capital(&change)
                )));
            }
            Entry::Unit(decision) => unit(out, country, game, decision),
        }
    }
    if pages > 1 {
        let turn = |page| Action::Manager(Deed::Page(page));
        out.push(super::pager(page, pages, turn));
    }
}

fn unit(out: &mut Vec<Line>, country: &Country, game: &Game, d: &Decision) {
    out.push(Line::Note(format!(
        "{} · {} · {} №{}",
        date(d.day),
        d.what.role().def().name,
        d.building.def().name,
        d.at.building.0
    )));
    // здание могли продать или снести
    let open = game.company().unit(d.at).is_some();
    let link = open.then(|| item("Открыть", Deed::Unit(d.at), Tone::Plain));
    let words = what(country, game, &d.what);
    out.push(Line::Entry(words, link.into_iter().collect()));
}

/// Решение словами: что было, что стало и почему.
fn what(country: &Country, game: &Game, what: &What) -> String {
    let price = business::price;
    match *what {
        What::Supplier {
            product,
            first,
            was,
            now,
        } => {
            let first = match first {
                Source::Firm(id) => country.firm(id).name.clone(),
                Source::Port => "импорт через порт".into(),
                Source::Unit(_) => "ваш отдел".into(),
            };
            format!(
                "{}: первый поставщик — {first}. С доставкой {} → {}, качество {:.0} → {:.0}",
                product.def().name,
                price(was.0),
                price(now.0),
                was.1,
                now.1
            )
        }
        What::Price {
            product,
            was,
            now,
            bound,
        } => {
            let why = if bound {
                "по вашим пределам наценки и цены"
            } else if now > was {
                "покупатели готовы платить больше"
            } else {
                "дешевле купят больше"
            };
            let name = product.def().name;
            format!("{name}: цена {} → {}, {why}", price(was), price(now))
        }
        What::Salary {
            unit,
            was,
            now,
            short,
        } => {
            let why = if short {
                "не хватает людей"
            } else {
                "обычная по вашему пределу"
            };
            let name = unit.def().name;
            format!("{name}: зарплата {} → {}, {why}", money(was), money(now))
        }
        What::Carrier { to, was, now } => format!(
            "Перевозчик — {}. Доставка единицы {} → {}, в пути {} → {}",
            game.haulier_name(country, to),
            price(was.0),
            price(now.0),
            was.1,
            event::days(now.1)
        ),
    }
}

/// Название предела, под ним поле с готовыми значениями.
fn limit(game: &Game, limit: Limit) -> [Line; 2] {
    let LimitDef { name, presets, .. } = *limit.def();
    let value = game.company().managers.limit(limit);
    let label = |x: f64| match limit {
        Limit::Reserve => money(x),
        Limit::Quality if x == 0.0 => "Любое".into(),
        Limit::Quality => format!("{x:.0}"),
        Limit::Fare if x == 0.0 => "Самый дешёвый".into(),
        _ => format!("{x:.0}%"),
    };
    let presets = presets.iter().map(|&x| {
        let tone = Tone::chosen(x == value);
        item(label(x), Deed::Limit(limit, x), tone)
    });
    let field = Line::Field {
        label: "Предел:".into(),
        field: Field::Limit(limit),
        value: if limit == Limit::Reserve {
            money(value)
        } else {
            value.to_string()
        },
        presets: presets.collect(),
    };
    [Line::Text(name.into()), field]
}

/// Кнопка найма с ценой.
pub fn hire(game: &Game, role: Role, label: &str) -> Line {
    let pay = money(game.company().manager_pay(role));
    Line::Button(
        format!("{label}  ·  {pay} сразу и столько же в месяц"),
        Action::Manager(Deed::Hire(role, true)),
        Tone::Go,
    )
}

/// Правый столбец: чем занят менеджер, его цена и пределы.
fn role(game: &Game, role: Role) -> Vec<Line> {
    let (company, def) = (game.company(), role.def());
    let title = Line::Title(def.name.into());
    let mut out = vec![
        Line::Sticker(sticker(role), Box::new(title)),
        Line::Text(def.does.into()),
        Line::Heading("Что остаётся вам".into()),
        Line::Note(def.leaves.into()),
    ];
    let share = format!("{}%", def.share * 100.0).replace('.', ",");
    let every = match def.every {
        1 => "каждый день".into(),
        n => format!("раз в {}", event::days(n)),
    };
    out.push(Line::Note(format!(
        "Проверяет дела {every}. Зарплата — {share} обычного месячного дохода компании."
    )));
    if let Some(need) = idle(game, role) {
        out.push(Line::Bad(format!("Сейчас ему нечего вести: нужны {need}")));
    }
    match company.managers.get(role) {
        Some(m) => {
            out.push(if m.working {
                Line::Good(format!("Работает с {}", date(m.since)))
            } else {
                Line::Bad("Не работает: зарплата увела бы счёт ниже предела".into())
            });
            let tile = |value: String, name: &str| (value, name.to_owned(), GOLD);
            out.push(Line::Tiles(vec![
                tile(m.done.to_string(), "решений"),
                tile(money(m.paid), "получил всего"),
            ]));
            out.push(Line::Button(
                "Уволить".into(),
                Action::Manager(Deed::Hire(role, false)),
                Tone::Danger,
            ));
        }
        None => {
            out.push(hire(game, role, "Нанять"));
            let pay = company.manager_pay(role);
            if company.cash < pay {
                let cash = money(company.cash);
                out.push(Line::Bad(format!("Не хватает денег: на счёте {cash}")));
            }
        }
    }
    let own = Limit::ALL.iter().filter(|l| l.def().role == Some(role));
    let limits: Vec<Line> = own.flat_map(|&l| limit(game, l)).collect();
    if !limits.is_empty() {
        out.push(Line::Heading("Пределы".into()));
        out.extend(limits);
    }
    out
}
