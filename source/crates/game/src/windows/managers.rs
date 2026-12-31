//! Окно «Менеджеры» (H): кого можно нанять, сколько это стоит, в каких пределах они работают и что
//! уже решили. Правила — в `di_core::managers`.
//!
//! Здесь только содержимое: обычные функции без Bevy, их проверяют тесты.

use di_core::{
    BuildingId, Command, Country, Game, Source, UnitKind, UnitRef,
    affairs::{By, Resolved, capital},
    managers::{Decision, Limit, LimitDef, Role, What},
};
use di_lang::{Key, num, tr};

use super::{Action, Contents, Item, Line, business, event};
use crate::lines::{Field, Tone};
use crate::lines::{date, money};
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
    /// Открыть предприятие, если решение — о нём целиком.
    Building(BuildingId),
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
            Deed::Unit(_) | Deed::Building(_) => {}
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
fn idle(game: &Game, role: Role) -> Option<Key> {
    let buildings = &game.company().buildings;
    let has = |fits: fn(UnitKind) -> bool| {
        let mut units = buildings.iter().flat_map(|b| b.units());
        units.any(|(_, u)| fits(u.kind))
    };
    let (busy, need) = match role {
        Role::Affairs => (!buildings.is_empty(), Key("предприятия")),
        Role::Buyer => (has(|k| k == UnitKind::Purchase), Key("отделы «Закупка»")),
        Role::Prices => (has(|k| k == UnitKind::Retail), Key("торговые залы")),
        Role::Staff => (has(|k| k.def().workers > 0), Key("отделы с работниками")),
        Role::Logistics => (
            has(|k| matches!(k, UnitKind::Purchase | UnitKind::Sales)),
            Key("закупка и оптовый сбыт"),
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
    let mut out = vec![Line::Note(tr!(
        "Менеджер берёт на себя одну рутину и держится пределов, которые задаёте вы. Строить, продавать и брать кредиты он не станет."
    ))];
    let head = [
        tr!("Должность"),
        tr!("Состояние"),
        tr!("В месяц"),
        tr!("Решений"),
    ];
    let head = head.to_vec();
    out.push(Line::Cells(head, &WIDTHS, GOLD));
    for &role in Role::ALL {
        let manager = managers.get(role);
        let status = match manager {
            None => tr!("не нанят"),
            Some(m) if !m.working => tr!("ждёт денег"),
            Some(_) if idle(game, role).is_some() => tr!("нечего вести"),
            Some(_) => tr!("работает"),
        };
        let cells = vec![
            role.def().name.into(),
            status,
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
        out.push(Line::Text(tr!("Все вместе: {sum} в месяц. Зарплата списывается каждый день и растёт вместе с доходом компании.", sum = money(pay))));
    }
    out.extend(limit(game, Limit::Reserve));
    out.push(Line::Note(
        tr!("Общий предел: ниже него счёт не опустят ни решения менеджеров, ни их зарплата. Кому не хватает, тот ждёт и денег не берёт."),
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
    let events = company.affairs.log.iter();
    let events = events.filter(|r| matches!(r.by, By::Managers | By::Staff));
    let units = company.managers.log.iter().map(Entry::Unit);
    let mut log: Vec<Entry> = events.map(Entry::Event).chain(units).collect();
    log.sort_by_key(Entry::day);
    out.push(Line::Heading(tr!("Журнал решений")));
    if log.is_empty() {
        out.push(Line::Note(tr!(
            "Пока пусто. Здесь видно, что, где и почему изменил каждый менеджер."
        )));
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
                    match solved.by {
                        By::Staff => Role::Staff,
                        _ => Role::Affairs,
                    }
                    .def()
                    .name,
                    event::place(country, solved.event, solved.scene)
                )));
                let change = event::changes(solved.reputation, solved.money, solved.outcome());
                out.push(Line::Text(super::pair(
                    solved.event.def().name,
                    format!(
                        "{}. {}",
                        solved.choice().label.to_lowercase(),
                        capital(&change)
                    ),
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
        "{} · {} · {}",
        date(d.day),
        d.what.role().def().name,
        super::numbered(d.building, d.at.building)
    )));
    // здание могли продать или снести
    let company = game.company();
    let (open, deed) = match d.what {
        What::Spirit { .. } => {
            let id = d.at.building;
            (company.building(id).is_some(), Deed::Building(id))
        }
        _ => (company.unit(d.at).is_some(), Deed::Unit(d.at)),
    };
    let link = open.then(|| item(tr!("Открыть"), deed, Tone::Plain));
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
                Source::Firm(id) => country.firm(id).name.to_string(),
                Source::Port => tr!("импорт через порт"),
                Source::Unit(_) => tr!("ваш отдел"),
            };
            tr!(
                "{product}: первый поставщик — {supplier}. С доставкой {was} → {now}, качество {quality} → {new_quality}",
                product = product.def().name,
                supplier = first,
                was = price(was.0),
                now = price(now.0),
                quality = num(was.1, 0),
                new_quality = num(now.1, 0)
            )
        }
        What::Price {
            product,
            was,
            now,
            bound,
        } => {
            let why = if bound {
                tr!("по вашим пределам наценки и цены")
            } else if now > was {
                tr!("покупатели готовы платить больше")
            } else {
                tr!("дешевле купят больше")
            };
            let name = product.def().name;
            tr!(
                "{product}: цена {was} → {now}, {reason}",
                product = name,
                was = price(was),
                now = price(now),
                reason = why
            )
        }
        What::Salary {
            unit,
            was,
            now,
            short,
        } => {
            let why = if short {
                tr!("не хватает людей")
            } else {
                tr!("обычная по вашему пределу")
            };
            let name = unit.def().name;
            tr!(
                "{unit}: зарплата {was} → {now}, {reason}",
                unit = name,
                was = money(was),
                now = money(now),
                reason = why
            )
        }
        What::Carrier { to, was, now } => tr!(
            "Перевозчик — {haulier}. Доставка единицы {was} → {now}, в пути {days} → {new_time}",
            haulier = game.haulier_name(country, to),
            was = price(was.0),
            now = price(now.0),
            days = was.1,
            new_time = event::days(now.1)
        ),
        What::Spirit {
            deed,
            was,
            cost,
            why,
        } => {
            let (deed, cost, spirit) = (deed.def().name, money(cost), num(was, 0));
            match why {
                Some(reason) => tr!(
                    "{deed} за {cost}: рабочий дух был {spirit}, мешает {reason}",
                    deed,
                    cost,
                    spirit,
                    reason = reason.name(-1.0)
                ),
                None => tr!(
                    "{deed} за {cost}: рабочий дух был {spirit}",
                    deed,
                    cost,
                    spirit
                ),
            }
        }
    }
}

/// Название предела, под ним поле с готовыми значениями.
fn limit(game: &Game, limit: Limit) -> [Line; 2] {
    let LimitDef { name, presets, .. } = *limit.def();
    let value = game.company().managers.limit(limit);
    let label = |x: f64| match limit {
        Limit::Reserve | Limit::Spirit => money(x),
        Limit::Quality if x == 0.0 => tr!("Любое"),
        Limit::Quality => num(x, 0).to_string(),
        Limit::Fare if x == 0.0 => tr!("Самый дешёвый"),
        _ => di_lang::percent(x / 100.0, 0).to_string(),
    };
    let presets = presets.iter().map(|&x| {
        let tone = Tone::chosen(x == value);
        item(label(x), Deed::Limit(limit, x), tone)
    });
    let field = Line::Field {
        label: tr!("Предел:"),
        field: Field::Limit(limit),
        value: if matches!(limit, Limit::Reserve | Limit::Spirit) {
            money(value)
        } else {
            num(value, 2).short().to_string()
        },
        presets: presets.collect(),
    };
    [Line::Text(name.into()), field]
}

/// Кнопка найма с ценой.
pub fn hire(game: &Game, role: Role, label: impl Into<String>) -> Line {
    let pay = money(game.company().manager_pay(role));
    Line::Button(
        tr!(
            "{label}  ·  {pay} сразу и столько же в месяц",
            label = label.into(),
            pay
        ),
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
        Line::Heading(tr!("Что остаётся вам")),
        Line::Note(def.leaves.into()),
    ];
    let share = di_lang::percent(def.share, 2).comma().short();
    let every = match def.every {
        1 => tr!("каждый день"),
        n => tr!("раз в {time}", time = event::days(n)),
    };
    out.push(Line::Note(tr!(
        "Проверяет дела {often}. Зарплата — {share} обычного месячного дохода компании.",
        often = every,
        share
    )));
    if let Some(need) = idle(game, role) {
        out.push(Line::Bad(tr!(
            "Сейчас ему нечего вести: нужны {need}",
            need
        )));
    }
    match company.managers.get(role) {
        Some(m) => {
            out.push(if m.working {
                Line::Good(tr!("Работает с {day}", day = date(m.since)))
            } else {
                Line::Bad(tr!("Не работает: зарплата увела бы счёт ниже предела"))
            });
            let tile = |value: String, name: String| (value, name, GOLD);
            out.push(Line::Tiles(vec![
                tile(m.done.to_string(), tr!("решений")),
                tile(money(m.paid), tr!("получил всего")),
            ]));
            out.push(Line::Button(
                tr!("Уволить"),
                Action::Manager(Deed::Hire(role, false)),
                Tone::Danger,
            ));
        }
        None => {
            out.push(hire(game, role, tr!("Нанять")));
            let pay = company.manager_pay(role);
            if company.cash < pay {
                let cash = money(company.cash);
                out.push(Line::Bad(tr!("Не хватает денег: на счёте {cash}", cash)));
            }
        }
    }
    let own = Limit::ALL.iter().filter(|l| l.def().role == Some(role));
    let limits: Vec<Line> = own.flat_map(|&l| limit(game, l)).collect();
    if !limits.is_empty() {
        out.push(Line::Heading(tr!("Пределы")));
        out.extend(limits);
    }
    out
}
