//! Окно «Бизнес» (`BuildingPanel.lua`): список предприятий, сетка отделов 3×3 и настройки выбранного
//! отдела — товар, цены, поставщики, перевозка, работники, исследования. Недвижимость — в [`super::property`].
//! Вид — по макету ветки `work/map-and-design`.

use bevy::color::Color;
use di_core::{
    Building, BuildingId, Carrier, CityId, Command, Company, Country, FirmId, Game, Line as Study,
    PlotId, Product, Source, Stat, Unit, UnitKind, UnitRef,
    command::UnitAction,
    company::{OwnedBuilding, UNIT_SLOTS},
    config::{MAX_UNIT_LEVEL, MULTI_MAX, PORT_QUALITY},
    research::{self, LineKind, generation_effects, generation_line},
    rules,
    units::{qualification_target, work_quality},
};
use di_lang::{Key, Num, num, percent, pieces, tr};

use super::{Action, Contents, Item, Line, cities::plain, property, spirit};
use crate::lines::money;
use crate::lines::{Card, Field, GREEN, PINK, Tone};
use crate::map::panel;
use crate::minimap::MiniMap;
use crate::stickers::Sticker;
use crate::widgets::LIGHT;

/// Предприятий на странице.
pub const PAGE: usize = 12;
/// Поставщиков на странице.
const OFFERS: usize = 10;

/// Раздел настроек отдела.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Main,
    Goods,
    Sources,
    Staff,
    /// Перевозчик, грузы в пути или свой автопарк.
    Freight,
}

/// Что выбирает игрок в разделе товара.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Product,
    /// Дополнительный товар с этим номером.
    Extra(usize),
    Generation,
    Line,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Who {
    #[default]
    All,
    Mine,
    Others,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    #[default]
    All,
    Here,
    Away,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Cheap,
    Dear,
    Worst,
    Best,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// Только недвижимость.
    pub estate: bool,
    pub query: String,
    pub page: usize,
    pub building: Option<BuildingId>,
    /// Место отдела; `None` — здание целиком.
    pub slot: Option<u8>,
    pub tab: Tab,
    pub choice: Option<Choice>,
    pub who: Who,
    pub place: Place,
    pub sort: Sort,
    /// Страница поставщиков.
    pub offers: usize,
    pub carriers: bool,
    /// Миникарта показывает весь город.
    pub full_map: bool,
    /// Команда, которую игрок ещё не подтвердил.
    pub confirm: Option<Command>,
}

/// Переход из окна «Бизнес».
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Link {
    Map(CityId, PlotId),
    Report(BuildingId),
    OwnBank(BuildingId),
    Mortgage(BuildingId),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Deed {
    Estate(bool),
    Page(usize),
    Open(BuildingId),
    /// К списку предприятий.
    Back,
    Slot(Option<u8>),
    Tab(Tab),
    /// Открыть список выбора, а если он открыт — закрыть.
    Choice(Choice),
    NextWho,
    NextPlace,
    NextSort,
    Offers(usize),
    FullMap,
    Send(Command),
    /// Первое нажатие спрашивает, второе отправляет.
    Confirm(Command),
    /// Кнопка о перевозках: те же, что в панели здания на карте.
    Freight(panel::Action),
    Go(Link),
}

impl State {
    /// Показать здание.
    pub fn show(&mut self, id: BuildingId) {
        *self = Self {
            building: Some(id),
            estate: self.estate,
            query: std::mem::take(&mut self.query),
            page: self.page,
            ..Self::default()
        };
    }

    /// Действие окна; команда экономике возвращается.
    pub fn act(&mut self, deed: Deed, game: &Game) -> Option<Command> {
        if !matches!(deed, Deed::Confirm(_)) {
            self.confirm = None;
        }
        match deed {
            Deed::Estate(estate) => {
                self.estate = estate;
                self.page = 0;
            }
            Deed::Page(page) => self.page = page,
            Deed::Open(id) => self.show(id),
            Deed::Back => self.building = None,
            Deed::Slot(slot) => {
                self.slot = slot;
                self.choice = None;
                self.carriers = false;
                self.offers = 0;
                let at = self.building.zip(slot);
                let unit =
                    at.and_then(|(building, slot)| game.company().unit(UnitRef { building, slot }));
                // новому отделу сначала нужен товар
                let blank = unit
                    .is_some_and(|u| !u.kind.def().bank && u.product.is_none() && u.line.is_none());
                self.tab = if blank { Tab::Goods } else { Tab::Main };
            }
            Deed::Tab(tab) => {
                self.tab = tab;
                self.choice = None;
            }
            Deed::Choice(choice) => {
                self.choice = (self.choice != Some(choice)).then_some(choice);
            }
            Deed::NextWho => {
                self.offers = 0;
                self.who = match self.who {
                    Who::All => Who::Mine,
                    Who::Mine => Who::Others,
                    Who::Others => Who::All,
                };
            }
            Deed::NextPlace => {
                self.offers = 0;
                self.place = match self.place {
                    Place::All => Place::Here,
                    Place::Here => Place::Away,
                    Place::Away => Place::All,
                };
            }
            Deed::NextSort => {
                self.offers = 0;
                self.sort = match self.sort {
                    Sort::Cheap => Sort::Dear,
                    Sort::Dear => Sort::Worst,
                    Sort::Worst => Sort::Best,
                    Sort::Best => Sort::Cheap,
                };
            }
            Deed::Offers(page) => self.offers = page,
            Deed::FullMap => self.full_map = !self.full_map,
            Deed::Send(command) => {
                self.choice = None;
                if let Command::SetUnit(_, kind) = command
                    && !kind.def().bank
                {
                    self.tab = Tab::Goods;
                }
                return Some(command);
            }
            Deed::Confirm(command) => {
                if self.confirm.as_ref() == Some(&command) {
                    self.confirm = None;
                    return Some(command);
                }
                self.confirm = Some(command);
            }
            Deed::Freight(action) => {
                let unit = |at, change| Some(Command::Unit(at, change));
                return match action {
                    panel::Action::Carriers(_) => {
                        self.carriers = !self.carriers;
                        None
                    }
                    panel::Action::Carrier(at, id) => {
                        self.carriers = false;
                        unit(at, UnitAction::Carrier(id))
                    }
                    panel::Action::OpenFleet(at, open) => unit(at, UnitAction::OpenFleet(open)),
                    panel::Action::Drive(id) => Some(Command::Drive(id)),
                    panel::Action::StopDrive => Some(Command::StopDrive),
                    _ => None,
                };
            }
            // переходами распоряжается [`super::Windows`]
            Deed::Go(_) => {}
        }
        None
    }
}

/// Команда поля: пределы проверяет экономика.
pub fn command(field: Field, value: f64) -> Option<Command> {
    Some(match field {
        Field::ShelfPrice(at, product) => Command::Unit(at, UnitAction::Price(product, value)),
        Field::Budget(at) => Command::Unit(at, UnitAction::Budget(value)),
        Field::Salary(at) => Command::Unit(at, UnitAction::Salary(Some(value))),
        Field::Rent(id) => Command::SetRent(id, value),
        Field::Limit(limit) => Command::ManagerLimit(limit, value),
        _ => return None,
    })
}

pub(super) fn item(label: impl Into<String>, deed: Deed, tone: Tone) -> Item {
    (label.into(), Action::Business(deed), tone)
}

pub(super) fn button(label: impl Into<String>, deed: Deed, tone: Tone) -> Line {
    Line::Button(label.into(), Action::Business(deed), tone)
}

pub(super) fn titled(sticker: Sticker, text: impl Into<String>) -> Line {
    Line::Sticker(sticker, Box::new(Line::Heading(text.into())))
}

/// Кнопка с вопросом: второе нажатие выполняет.
pub(super) fn careful(state: &State, label: String, sure: String, command: Command) -> Line {
    let asked = state.confirm.as_ref() == Some(&command);
    let label = if asked { sure } else { label };
    button(label, Deed::Confirm(command), Tone::Danger)
}

/// Цена единицы: у дешёвого сырья важны центы.
pub(super) fn price(x: f64) -> String {
    if x < 1000.0 {
        di_lang::price(x, 2).to_string()
    } else {
        money(x).to_string()
    }
}

/// Целое с разделителями тысяч.
pub(super) fn count(n: f64) -> Num {
    pieces(n.floor())
}

pub(super) fn name(b: &OwnedBuilding) -> String {
    super::numbered(b.kind, b.id)
}

/// Рисунок здания: последнее, что оно делает или продаёт.
fn art(b: &OwnedBuilding) -> &'static str {
    let def = b.kind.def();
    if def.property.is_some() {
        return "property";
    }
    if def.bank {
        return "bank";
    }
    let units = b.units().filter_map(|(_, u)| u.product);
    units.last().map_or("business", Product::key)
}

fn unit_art(unit: &Unit) -> Option<&'static str> {
    if unit.kind.def().bank {
        return Some("bank");
    }
    let studied = || unit.line.and_then(|l| l.def().products.last().copied());
    unit.product.or_else(studied).map(Product::key)
}

/// Чем занят отдел.
fn subject(unit: &Unit) -> String {
    if let Some(rate) = unit.bank_rate() {
        return tr!("{rate}% годовых", rate = num(rate * 100.0, 2));
    }
    if let Some(line) = unit.line {
        return line.def().name.into();
    }
    let Some(product) = unit.product else {
        return tr!("товар не выбран");
    };
    match unit.extra.len() {
        0 => product.def().name.to_string(),
        n => tr!(
            "{product} + ещё {count}",
            product = product.def().name,
            count = n
        ),
    }
}

fn recipe(product: Product) -> String {
    let parts = product.def().recipe.iter();
    let parts: Vec<_> = parts
        .map(|(p, n)| format!("{} ×{n}", p.def().name.to_lowercase()))
        .collect();
    parts.join(" + ")
}

pub fn contents(country: &Country, game: &Game, state: &State) -> Contents {
    let chosen = state.building.and_then(|id| game.company().building(id));
    let Some(b) = chosen.filter(|b| !b.stored) else {
        return list(country, game, state);
    };
    let right = if b.kind.def().property.is_some() {
        property::contents(country, game, b, state)
    } else {
        match state.slot.filter(|&s| usize::from(s) < UNIT_SLOTS) {
            Some(slot) => {
                let at = UnitRef {
                    building: b.id,
                    slot,
                };
                match game.company().unit(at) {
                    Some(unit) => department(country, game, b, at, unit, state),
                    None => empty(b, at),
                }
            }
            None => whole(country, game, b),
        }
    };
    Contents {
        left: building(country, b, state),
        right,
    }
}

/// Здания списка по поиску: название здания, его товары и город.
pub fn found<'a>(country: &Country, game: &'a Game, state: &State) -> Vec<&'a OwnedBuilding> {
    let query = plain(state.query.trim());
    let fits = |b: &&OwnedBuilding| {
        if b.stored || state.estate && b.kind.def().property.is_none() {
            return false;
        }
        let mut words = name(b);
        if let Some(city) = country.city_of(b.plot) {
            words += &country.city(city).name.to_string();
        }
        for (_, unit) in b.units() {
            words += &subject(unit);
        }
        plain(&words).contains(&query)
    };
    game.company().buildings.iter().filter(fits).collect()
}

fn list(country: &Country, game: &Game, state: &State) -> Contents {
    let company = game.company();
    let shown = found(country, game, state);
    let pages = shown.len().div_ceil(PAGE).max(1);
    let page = state.page.min(pages - 1);
    let tab = |name: String, estate| {
        item(
            name,
            Deed::Estate(estate),
            Tone::chosen(state.estate == estate),
        )
    };
    let mut left = vec![
        Line::Row(vec![
            tab(tr!("Все предприятия"), false),
            tab(tr!("Недвижимость"), true),
        ]),
        Line::Field {
            label: tr!("Поиск:"),
            field: Field::PlaceSearch,
            value: state.query.clone(),
            presets: Vec::new(),
        },
    ];
    let cards = shown.iter().skip(page * PAGE).take(PAGE).map(|b| {
        let city = country.city_of(b.plot).map(|c| &country.city(c).name);
        let work = match b.kind.def().property {
            Some(kind) => {
                let space = rules::property_space(kind, b.floors) - b.sold;
                tr!(
                    "занято {occupied} из {space}",
                    occupied = count(b.occupied),
                    space
                )
            }
            None => tr!(
                "отделов {units} из {max}",
                units = b.units().count(),
                max = UNIT_SLOTS
            ),
        };
        Card {
            art: Some(art(b)),
            head: city.cloned().unwrap_or_default().to_string(),
            name: name(b),
            note: match spirit::note(b) {
                Some(spirit) => format!("{work} · {spirit}"),
                None => work,
            },
            action: Action::Business(Deed::Open(b.id)),
            tone: if spirit::is_low(b) {
                Tone::Danger
            } else {
                Tone::Plain
            },
        }
    });
    let cards: Vec<_> = cards.collect();
    if !cards.is_empty() {
        left.push(Line::Cards(cards));
    } else if !state.query.trim().is_empty() {
        left.push(Line::Note(tr!(
            "Ничего не нашлось. Ищите по названию здания, товару или городу."
        )));
    } else {
        left.push(Line::Text(if state.estate {
            tr!("Недвижимости пока нет.")
        } else {
            tr!("Предприятий пока нет.")
        }));
        left.push(Line::Note(tr!("Откройте карту (M), выберите свободную клетку и постройте здание: по шаблону — с готовыми отделами, пустое — чтобы собрать цепочку самому.")));
    }
    if pages > 1 {
        left.push(super::pager(page, pages, |page| {
            Action::Business(Deed::Page(page))
        }));
    }

    let standing = || company.buildings.iter().filter(|b| !b.stored);
    let estate = standing().filter(|b| b.kind.def().property.is_some());
    let cities: std::collections::BTreeSet<_> =
        standing().filter_map(|b| country.city_of(b.plot)).collect();
    let staff: f64 = standing()
        .flat_map(|b| b.units())
        .map(|(_, u)| u.staff)
        .sum();
    let white = Color::WHITE;
    let mut right = vec![
        Line::Hero(
            if state.estate { "property" } else { "business" },
            [
                tr!("ВАША КОМПАНИЯ"),
                company.name.clone().to_string(),
                tr!("На счету {cash}", cash = money(company.cash)),
            ],
        ),
        Line::Tiles(vec![
            (standing().count().to_string(), tr!("предприятий"), white),
            (
                estate.count().to_string(),
                tr!("из них недвижимость"),
                white,
            ),
        ]),
        Line::Tiles(vec![
            (cities.len().to_string(), tr!("городов присутствия"), white),
            (count(staff).to_string(), tr!("работников"), white),
        ]),
    ];
    spirit::overview(&mut right, game);
    right.extend([
        titled(Sticker::Factory, tr!("Как устроено предприятие")),
        Line::Text(tr!(
            "Отделы связываются через «Поставщиков»: закупка → производство → продажа."
        )),
        Line::Note(tr!(
            "Производство и торговый зал берут товар только у отделов своего здания. Закупка берёт у фирм, порта и ваших зданий в любом городе."
        )),
        Line::Note(tr!(
            "Пример: ферма (посевы → оптовый сбыт) → фабрика (закупка пшеницы → мука → хлеб → сбыт) → магазин (закупка хлеба → торговый зал)."
        )),
        Line::Note(tr!(
            "Чтобы сбыт не продал товар городу раньше ваших отделов, выключите у него продажу оптом."
        )),
    ]);
    Contents { left, right }
}

/// Левый столбец: здание, его отделы и место на карте.
fn building(country: &Country, b: &OwnedBuilding, state: &State) -> Vec<Line> {
    let id = b.id;
    let mut head = vec![
        item(tr!("‹  Все предприятия"), Deed::Back, Tone::Plain),
        item(tr!("Отчёт"), Deed::Go(Link::Report(id)), Tone::Plain),
    ];
    if let Some(city) = country.city_of(b.plot) {
        let show = Deed::Go(Link::Map(city, b.plot));
        head.push(item(tr!("Показать на карте"), show, Tone::Template));
    }
    let mut out = vec![Line::Row(head)];
    let estate = b.kind.def().property.is_some();
    if !estate {
        let cards = (0..UNIT_SLOTS as u8).map(|slot| {
            let unit = b.units[usize::from(slot)].as_ref();
            let chosen = state.slot == Some(slot);
            let free = if chosen { Tone::Chosen } else { Tone::Plain };
            let action = Action::Business(Deed::Slot(Some(slot)));
            match unit {
                Some(unit) => Card {
                    art: unit_art(unit),
                    head: unit.kind.def().name.into(),
                    name: subject(unit),
                    note: tr!("ур. {level}", level = unit.level),
                    action,
                    tone: if chosen { free } else { Tone::Template },
                },
                None => Card {
                    art: None,
                    head: tr!("Место {slot}", slot = slot + 1),
                    name: "+".into(),
                    note: tr!("Открыть отдел"),
                    action,
                    tone: free,
                },
            }
        });
        out.push(Line::Cards(cards.collect()));
    }
    let map = MiniMap {
        plot: b.plot,
        full: state.full_map,
    };
    out.push(Line::Map(map, Action::Business(Deed::FullMap)));
    let mut place = place(country, b);
    place += &if state.full_map {
        tr!(" · нажмите на карту, чтобы вернуться к окрестностям")
    } else {
        tr!(" · нажмите на карту, чтобы увидеть город целиком")
    };
    out.push(Line::Note(place));
    out
}

pub(super) fn place(country: &Country, b: &OwnedBuilding) -> String {
    let Some(site) = country.site(b.plot) else {
        return String::new();
    };
    let district = site.district().name;
    tr!(
        "{city} · {district} · клетка #{plot}",
        city = &site.city.name,
        district,
        plot = b.plot.0 + 1
    )
}

/// Здание без выбранного отдела.
fn whole(country: &Country, game: &Game, b: &OwnedBuilding) -> Vec<Line> {
    let def = b.kind.def();
    let units = b.units().count();
    let mut out = vec![
        Line::Hero(
            art(b),
            [
                place(country, b).to_uppercase(),
                name(b),
                tr!("Содержание {cost} в день", cost = money(def.upkeep)),
            ],
        ),
        Line::Tiles(vec![
            (
                tr!("{units} из {max}", units, max = UNIT_SLOTS),
                tr!("отделов открыто"),
                Color::WHITE,
            ),
            (
                count(b.units().map(|(_, u)| u.staff).sum()).to_string(),
                tr!("работников"),
                Color::WHITE,
            ),
        ]),
    ];
    if matches!(
        b.kind,
        Building::Mine | Building::OilWell | Building::Forestry
    ) {
        out.push(Line::Text(if b.reserve_max > 0.0 {
            tr!(
                "Запас: {reserve} из {max}, лес отрастает",
                reserve = count(b.reserve),
                max = count(b.reserve_max)
            )
        } else {
            tr!("Запас: {reserve}", reserve = count(b.reserve))
        }));
    }
    if def.bank {
        let link = Deed::Go(Link::OwnBank(b.id));
        out.push(button(
            tr!("Хранилище, ставки и прибыль банка"),
            link,
            Tone::Go,
        ));
    }
    spirit::section(&mut out, country, game, b);
    out.push(titled(Sticker::Chart, tr!("Вчера")));
    for (_, unit) in b.units() {
        let what = format!("{} · {}", unit.kind.def().name, subject(unit));
        let words = super::pair(what, yesterday(unit));
        out.push(Line::Text(words));
    }
    out.push(Line::Note(if units == 0 {
        tr!("Здание пустое. Нажмите «+» слева и откройте первый отдел.")
    } else {
        tr!("Нажмите на отдел слева, чтобы выбрать товар, поставщиков, цены и зарплату.")
    }));
    out
}

/// Итог последнего дня отдела словами.
fn yesterday(unit: &Unit) -> String {
    match unit.kind {
        UnitKind::Retail | UnitKind::Sales => {
            tr!("продано {sold} шт.", sold = count(unit.report.sold))
        }
        UnitKind::Advertise => tr!("потрачено {done}", done = money(unit.report.done)),
        UnitKind::Research => tr!("{points} очков", points = num(unit.report.done, 1)),
        kind if kind.def().bank => tr!("работников {staff}", staff = count(unit.staff)),
        _ => tr!("получено {done} шт.", done = count(unit.report.done)),
    }
}

/// Пустое место: какой отдел открыть.
fn empty(b: &OwnedBuilding, at: UnitRef) -> Vec<Line> {
    let crumbs = tr!(
        "{building}  /  МЕСТО {slot}",
        building = name(b),
        slot = at.slot + 1
    )
    .to_uppercase();
    let mut out = vec![Line::Hero(
        "business",
        [crumbs, tr!("Новый отдел"), tr!("Выберите, чем он займётся")],
    )];
    for &kind in b.kind.def().units {
        let def = kind.def();
        let staff = match def.workers {
            0 => String::new(),
            n => tr!(" · работников: {n}", n),
        };
        out.push(button(
            format!("{} — {}{staff}\n{}", def.name, money(def.cost), duty(kind)),
            Deed::Send(Command::SetUnit(at, kind)),
            Tone::Plain,
        ));
    }
    out
}

/// Для чего нужен отдел.
fn duty(kind: UnitKind) -> Key {
    use UnitKind::*;
    match kind {
        Purchase => Key("привозит товар от фирм, из порта и ваших зданий"),
        Crop => Key("выращивает культуры, подходящие климату участка"),
        Livestock => Key("даёт молоко, скот и яйца"),
        Mining => Key("добывает руду или нефть этого месторождения"),
        Logging => Key("заготавливает древесину"),
        Quarrying => Key("копает песок, глину или известняк"),
        Manufacture => Key("делает товар из сырья закупки или соседнего производства"),
        Sales => Key("хранит товар для ваших зданий и продаёт его оптом городу"),
        Retail => Key("продаёт товар жителям по вашей цене"),
        Advertise => Key("поднимает известность товара"),
        Research => Key("изучает технологии и новые поколения товаров"),
        Fleet => Key("возит ваши грузы и заказы других компаний"),
        BankDeposits => Key("принимает вклады жителей и компаний"),
        BankLending => Key("выдаёт кредиты фирмам и компаниям"),
        BankMortgage => Key("выдаёт жителям ипотеку"),
    }
}

/// Настройки отдела.
fn department(
    country: &Country,
    game: &Game,
    b: &OwnedBuilding,
    at: UnitRef,
    unit: &Unit,
    state: &State,
) -> Vec<Line> {
    let kind = unit.kind;
    let crumbs = tr!(
        "{building}  /  {unit}  /  УРОВЕНЬ {level}",
        building = name(b),
        unit = kind.def().name,
        level = unit.level
    );
    let title = match unit.product {
        Some(p) => p.def().name,
        None if unit.line.is_some() => Key("Исследования"),
        None => kind.def().name,
    };
    let note = match unit.product.filter(|_| kind == UnitKind::Manufacture) {
        Some(p) => tr!("Сырьё: {recipe}", recipe = recipe(p)),
        None if unit.product.is_some() => duty(kind).to_string(),
        None => subject(unit),
    };
    let mut out = vec![Line::Hero(
        unit_art(unit).unwrap_or("business"),
        [crumbs.to_uppercase(), title.into(), note],
    )];
    let goods = match kind {
        UnitKind::Research => tr!("Направление"),
        UnitKind::Advertise => tr!("Бюджет"),
        UnitKind::Retail => tr!("Товар и цены"),
        _ if kind.def().bank => tr!("Ставка"),
        _ => tr!("Товар"),
    };
    let mut tabs = vec![(Tab::Main, tr!("Отдел")), (Tab::Goods, goods)];
    if kind.needs_sources() {
        tabs.push((Tab::Sources, tr!("Поставщики")));
    }
    if kind.def().workers > 0 {
        tabs.push((Tab::Staff, tr!("Персонал")));
    }
    match kind {
        UnitKind::Purchase | UnitKind::Sales => tabs.push((Tab::Freight, tr!("Перевозка"))),
        UnitKind::Fleet => tabs.push((Tab::Freight, tr!("Автопарк"))),
        _ => {}
    }
    let tab = if tabs.iter().any(|(t, _)| *t == state.tab) {
        state.tab
    } else {
        Tab::Main
    };
    out.push(Line::Row(
        tabs.into_iter()
            .map(|(t, name)| item(name, Deed::Tab(t), Tone::chosen(t == tab)))
            .collect(),
    ));
    let Some(city) = country.city_of(b.plot) else {
        return out;
    };
    let cx = Desk {
        country,
        game,
        building: b,
        at,
        unit,
        city,
    };
    match tab {
        Tab::Main => cx.main(&mut out, state),
        Tab::Goods if kind == UnitKind::Research => cx.studies(&mut out, state),
        Tab::Goods if kind.def().bank => cx.rate(&mut out),
        Tab::Goods => cx.goods(&mut out, state),
        Tab::Sources => cx.sources(&mut out, state),
        Tab::Staff => cx.staff(&mut out),
        Tab::Freight => {
            let mut lines = Vec::new();
            if kind == UnitKind::Fleet {
                panel::fleet(&mut lines, game.company(), at, unit);
            } else {
                let world = (country, game);
                panel::delivery(&mut lines, world, state.carriers, at, unit, city);
            }
            out.extend(lines.into_iter().filter_map(freight));
        }
    }
    out
}

/// Строка о перевозках из панели здания: действия те же.
fn freight(line: panel::Line) -> Option<Line> {
    Some(match line {
        panel::Line::Heading(t) => titled(Sticker::Truck, &t),
        panel::Line::Note(t) => Line::Note(t),
        panel::Line::Text(t) => Line::Text(t),
        panel::Line::Button(t, action, tone) => button(t, Deed::Freight(action), tone),
        panel::Line::Field(label, field, value) => Line::Field {
            label,
            field,
            value,
            presets: Vec::new(),
        },
        _ => return None,
    })
}

/// Предложение поставщика.
pub struct Offer {
    pub source: Source,
    /// Цена единицы с доставкой; у своих отделов её нет.
    pub price: Option<f64>,
    pub quality: Option<f64>,
    label: String,
}

/// Отдел, который настраивает игрок.
struct Desk<'a> {
    country: &'a Country,
    game: &'a Game,
    building: &'a OwnedBuilding,
    at: UnitRef,
    unit: &'a Unit,
    city: CityId,
}

impl Desk<'_> {
    fn send(&self, label: impl Into<String>, change: UnitAction, tone: Tone) -> Line {
        let command = Command::Unit(self.at, change);
        button(label, Deed::Send(command), tone)
    }

    fn company(&self) -> &Company {
        self.game.company()
    }

    fn allowed(&self, product: Product) -> bool {
        let (plot, kind) = (self.building.plot, self.building.kind);
        rules::product_allowed(
            self.country,
            self.unit.kind,
            product,
            Some(plot),
            Some(kind),
        )
    }

    /// Мощность в день с учётом людей и технологий.
    fn capacity(&self) -> f64 {
        let (unit, company) = (self.unit, self.company());
        unit.kind.effective_capacity(
            unit.level,
            unit.product,
            self.company()
                .building(self.at.building)
                .map_or(0.0, |b| b.effort(unit)),
            &company.stats,
            &company.studied,
        )
    }

    fn main(&self, out: &mut Vec<Line>, state: &State) {
        let (unit, kind) = (self.unit, self.unit.kind);
        let mut tiles = Vec::new();
        let selling = matches!(kind, UnitKind::Retail | UnitKind::Sales);
        let done = if selling {
            unit.report.sold
        } else {
            unit.report.done
        };
        let capacity = self.capacity();
        if kind == UnitKind::Advertise {
            tiles.push((money(done), tr!("потрачено вчера"), Color::WHITE));
        } else if kind == UnitKind::Research {
            tiles.push((num(done, 1).to_string(), tr!("очков вчера"), Color::WHITE));
        } else if kind.def().capacity > 0.0 {
            let what = if selling {
                tr!("продано вчера, шт.")
            } else {
                tr!("получено вчера, шт.")
            };
            tiles.push((count(done).to_string(), what, Color::WHITE));
            let load = if capacity > 0.0 { done / capacity } else { 0.0 };
            tiles.push((
                percent(load, 0).to_string(),
                tr!(
                    "загрузка (до {capacity} в день)",
                    capacity = count(capacity)
                ),
                if load < 0.5 { PINK } else { GREEN },
            ));
        }
        let need = kind.workers(unit.level);
        if need > 0 {
            let short = unit.staffing() < 1.0;
            tiles.push((
                tr!("{staff} из {need}", staff = count(unit.staff), need),
                tr!("работников"),
                if short { PINK } else { GREEN },
            ));
        }
        out.push(Line::Tiles(tiles));
        if kind.is_producing() && unit.product.is_some() {
            let effects = research::production(&self.company().studied, unit.product);
            let words = effects.describe();
            if !words.is_empty() {
                out.push(Line::Good(tr!("Технологии: {words}", words)));
            }
        }
        for sale in unit.report.sales.iter().filter(|_| !unit.extra.is_empty()) {
            let words = tr!(
                "{product}: продано {sold}",
                product = sale.product.def().name,
                sold = count(sale.sold)
            );
            out.push(Line::Note(words));
        }
        if kind != UnitKind::Research && kind != UnitKind::Advertise && !kind.def().bank {
            out.push(titled(Sticker::Briefcase, tr!("Склад")));
            let mut empty = true;
            for (product, lot) in unit
                .stock
                .lots()
                .iter()
                .filter(|(_, lot)| lot.amount >= 1.0)
            {
                empty = false;
                let stage = lot.generation.zip(generation_line(*product));
                let stage = stage.map_or(String::new(), |(g, line)| {
                    format!(" {}", super::quoted(line.stage_name(g.round() as u32)))
                });
                out.push(Line::Text(tr!(
                    "{product}{stage}: {amount} шт. · качество {quality}",
                    product = product.def().name,
                    stage,
                    amount = count(lot.amount),
                    quality = num(lot.quality.floor(), 0)
                )));
            }
            if empty {
                out.push(Line::Note(tr!("Пусто.")));
            }
        }
        if kind.needs_sources() && unit.sources.is_empty() {
            out.push(Line::Bad(tr!("Поставщиков нет: отдел стоит.")));
        }
        if unit.product.is_some() {
            let def = kind.def();
            out.push(Line::Note(tr!("Можно поработать самому: «{work}», характеристика «{stat}». Войдите в здание и встаньте у места отдела.", work = def.work, stat = def.stat.def().name)));
        }
        if unit.level < MAX_UNIT_LEVEL {
            let cost = money(kind.upgrade_cost(unit.level));
            let label = tr!(
                "Улучшить до уровня {level} — {cost}",
                level = unit.level + 1,
                cost
            );
            out.push(self.send(label, UnitAction::Upgrade, Tone::Go));
        } else {
            out.push(Line::Note(tr!("Уровень наибольший.")));
        }
        out.push(careful(
            state,
            tr!("Убрать отдел"),
            tr!("Точно убрать вместе со складом? Нажмите ещё раз"),
            Command::RemoveUnit(self.at),
        ));
    }

    /// Клетки товаров, которые примет отдел.
    fn choices(
        &self,
        change: impl Fn(Product) -> UnitAction,
        fits: impl Fn(Product) -> bool,
    ) -> Line {
        let list = Product::ALL.iter().copied().filter(|&p| fits(p));
        Line::Cards(
            list.map(|p| Card {
                art: Some(p.key()),
                head: tr!("рынок {price}", price = price(p.def().base_price)),
                name: p.def().name.into(),
                note: if self.unit.kind == UnitKind::Manufacture {
                    recipe(p)
                } else {
                    String::new()
                },
                action: Action::Business(Deed::Send(Command::Unit(self.at, change(p)))),
                tone: if self.unit.products().any(|q| q == p) {
                    Tone::Chosen
                } else {
                    Tone::Plain
                },
            })
            .collect(),
        )
    }

    fn goods(&self, out: &mut Vec<Line>, state: &State) {
        let (unit, kind) = (self.unit, self.unit.kind);
        let open = |choice| Tone::chosen(state.choice == Some(choice));
        let picking = state.choice == Some(Choice::Product) || unit.product.is_none();
        let main = unit
            .product
            .map_or(tr!("не выбран"), |p| p.def().name.to_string());
        let change = item(
            tr!("Сменить"),
            Deed::Choice(Choice::Product),
            open(Choice::Product),
        );
        let many = matches!(kind, UnitKind::Purchase | UnitKind::Retail);
        if unit.product.is_some() {
            out.push(Line::Entry(
                tr!("Товар: {product}", product = main),
                vec![change],
            ));
        } else {
            out.push(Line::Heading(tr!("Выберите товар отдела")));
        }
        if picking {
            if kind == UnitKind::Crop {
                self.climate(out);
            }
            out.push(self.choices(UnitAction::Product, |p| self.allowed(p)));
            return;
        }
        if many {
            for i in 0..MULTI_MAX - 1 {
                let choice = Choice::Extra(i);
                let command = |change| Deed::Send(Command::Unit(self.at, change));
                if let Some(p) = unit.extra.get(i) {
                    out.push(Line::Entry(
                        tr!(
                            "Товар {number}: {product}",
                            number = i + 2,
                            product = p.def().name
                        ),
                        vec![
                            item(tr!("Сменить"), Deed::Choice(choice), open(choice)),
                            item(
                                tr!("Убрать"),
                                command(UnitAction::Extra(i, None)),
                                Tone::Danger,
                            ),
                        ],
                    ));
                } else {
                    out.push(button(
                        tr!("+ Добавить товар {number} той же категории", number = i + 2),
                        Deed::Choice(choice),
                        open(choice),
                    ));
                }
                if state.choice == Some(choice) {
                    // заменяемый товар не мешает выбрать новый
                    let mut rest = unit.clone();
                    if i < rest.extra.len() {
                        rest.extra.remove(i);
                    }
                    let (plot, building) = (self.building.plot, self.building.kind);
                    let fits = |p| {
                        let place = (Some(plot), Some(building));
                        rules::extra_allowed(self.country, &rest, p, place.0, place.1).is_ok()
                    };
                    out.push(self.choices(|p| UnitAction::Extra(i, Some(p)), fits));
                }
                if i >= unit.extra.len() {
                    break;
                }
            }
        }
        match kind {
            UnitKind::Retail => self.shelf(out),
            UnitKind::Sales => {
                let label = if unit.export {
                    tr!("Продажа оптом в городе: включена")
                } else {
                    tr!("Продажа оптом: выключена, склад только для своих отделов")
                };
                let export = UnitAction::Export(!unit.export);
                out.push(self.send(label, export, Tone::chosen(unit.export)));
                out.push(Line::Note(tr!("Товар, который нужен вашим зданиям, оптом лучше не продавать: город заберёт его первым.")));
            }
            UnitKind::Advertise => {
                out.push(Line::Field {
                    label: tr!("Бюджет рекламы, $ в день:"),
                    field: Field::Budget(self.at),
                    value: format!("{}", unit.budget),
                    presets: Vec::new(),
                });
                self.brand(out);
                out.push(Line::Note(tr!("Реклама поднимает известность товара, до $100 000 в день. Без неё известность понемногу падает.")));
            }
            UnitKind::Manufacture => self.generations(out, state),
            UnitKind::Logging => {
                if let Some(site) = self.country.site(self.building.plot) {
                    let wood = rules::wood_of(site.plot).def();
                    out.push(Line::Good(tr!("Порода леса: {wood} (+{bonus} к качеству древесины — дороже доски и мебель)", wood = wood.name, bonus = wood.bonus)));
                }
            }
            UnitKind::Crop => self.climate(out),
            UnitKind::Fleet => {
                let cap = unit.product.and_then(|p| Carrier::from_key(p.key()));
                if let Some(carrier) = cap {
                    out.push(Line::Note(tr!("Одна машина увозит до {cap} шт. в день. Парку нужны машины и бензин: подключите закупку в «Поставщиках».", cap = carrier.def().cap)));
                }
            }
            _ => {}
        }
    }

    fn climate(&self, out: &mut Vec<Line>) {
        let Some(site) = self.country.site(self.building.plot) else {
            return;
        };
        let mut words = tr!(
            "Климат участка: {temp}°, влажность {humidity}%, почва {fertility}.",
            temp = site.plot.temp,
            humidity = site.plot.humidity,
            fertility = site.plot.fertility
        );
        let crops = UnitKind::Crop.def().products.unwrap_or_default();
        let no = crops
            .iter()
            .filter(|&&p| !rules::crop_suitable(p, site.plot));
        let no: Vec<_> = no.map(|p| p.def().name.to_lowercase()).collect();
        if !no.is_empty() {
            words += &tr!(" Здесь не растут: {crops}.", crops = no.join(", "));
        }
        if let Some(p) = self.unit.product {
            words += &tr!(
                " Урожай: ×{harvest}.",
                harvest = num(rules::crop_yield(p, site.plot), 2)
            );
        }
        out.push(Line::Note(words));
    }

    fn brand(&self, out: &mut Vec<Line>) {
        if let Some(p) = self.unit.product {
            let brand = self.company().brand[p.index()].floor();
            out.push(Line::Text(tr!(
                "Известность «{product}»: {brand} из 100",
                product = p.def().name,
                brand
            )));
        }
    }

    /// Цены зала, конкуренты и доля рынка.
    fn shelf(&self, out: &mut Vec<Line>) {
        let unit = self.unit;
        out.push(titled(Sticker::Coin, tr!("Цены")));
        for p in unit.products() {
            let base = p.def().base_price;
            let usual = UnitAction::Price(p, base);
            out.push(Line::Field {
                label: format!("{}, $:", p.def().name),
                field: Field::ShelfPrice(self.at, p),
                value: num(unit.price(p), 2).to_string(),
                presets: vec![item(
                    tr!("Рынок {price}", price = price(base)),
                    Deed::Send(Command::Unit(self.at, usual)),
                    Tone::Plain,
                )],
            });
            let bought = self.company().journal.bought_price(self.at.building, p);
            if let Some(cost) = bought {
                let words = tr!("Закупка с доставкой — {cost} за шт.", cost = price(cost));
                out.push(if unit.price(p) > cost {
                    Line::Note(words)
                } else {
                    Line::Bad(words + &tr!(" Вы продаёте в убыток: поднимите цену."))
                });
            }
        }
        let smart = self.company().stats.get(Stat::Intellect) >= 3;
        let firms = &self.game.world.firms;
        for p in unit.products() {
            let name = p.def().name;
            out.push(titled(Sticker::Cart, tr!("Конкуренты: {name}", name)));
            let brand = self.company().brand[p.index()].floor();
            out.push(Line::Text(tr!(
                "Вы: {price} · известность {brand}",
                price = price(unit.price(p)),
                brand
            )));
            for (i, firm) in self.country.firms.iter().enumerate() {
                if firm.city != self.city {
                    continue;
                }
                let shelves = firms.shelves_of(FirmId(i as u16)).iter();
                for shelf in shelves.filter(|s| s.product == p) {
                    out.push(Line::Note(tr!(
                        "{firm}: {price} · качество {quality} · известность {brand}",
                        firm = &firm.name,
                        price = price(shelf.price.now),
                        quality = num(shelf.quality, 0),
                        brand = num(shelf.brand, 0)
                    )));
                }
            }
            let sale = unit.report.sales.iter().find(|s| s.product == p);
            if let Some(sale) = sale.filter(|_| smart) {
                let share = if sale.demand > 0.0 {
                    sale.sold / sale.demand * 100.0
                } else {
                    0.0
                };
                out.push(Line::Good(tr!(
                    "Спрос города {demand} шт. в день · ваша доля {share}%",
                    demand = count(sale.demand),
                    share = num(share, 1)
                )));
            }
        }
        out.push(Line::Note(if smart {
            tr!("Магазины других компаний города тоже делят этот спрос.")
        } else {
            tr!("Спрос города и ваша доля откроются с Интеллектом 3.")
        }));
    }

    /// Какое поколение товара выпускать.
    fn generations(&self, out: &mut Vec<Line>, state: &State) {
        let line = self
            .unit
            .product
            .and_then(|p| Some((p, generation_line(p)?)));
        let Some((product, line)) = line else { return };
        let newest = self.company().studied.newest_generation(product);
        let now = self.unit.generation.unwrap_or(newest).min(newest);
        out.push(Line::Entry(
            tr!("Поколение: {stage}", stage = line.stage_name(now)),
            vec![item(
                tr!("Сменить"),
                Deed::Choice(Choice::Generation),
                Tone::chosen(state.choice == Some(Choice::Generation)),
            )],
        ));
        if state.choice == Some(Choice::Generation) {
            for n in (0..=newest).rev() {
                let effects = generation_effects(product, f64::from(n));
                let label = tr!(
                    "{stage} · цена ×{price} · затраты ×{cost}",
                    stage = line.stage_name(n),
                    price = num(effects.price, 2),
                    cost = num(effects.cost, 2)
                );
                out.push(self.send(label, UnitAction::Generation(n), Tone::chosen(n == now)));
            }
        }
        out.push(Line::Note(tr!("Новые поколения изучает отдел «Исследования», линия «{line}». Там, где на рынке есть новее, старые берут хуже.", line = line.def().name)));
    }

    fn rate(&self, out: &mut Vec<Line>) {
        let what = match self.unit.kind {
            UnitKind::BankDeposits => tr!("Ставка по вкладам жителей и компаний"),
            UnitKind::BankLending => tr!("Ставка по кредитам фирмам и компаниям"),
            _ => tr!("Ставка по ипотеке"),
        };
        let rate = self.unit.bank_rate().unwrap_or(0.0) * 100.0;
        out.push(Line::Text(super::pair(what, percent(rate / 100.0, 2))));
        let link = Deed::Go(Link::OwnBank(self.building.id));
        out.push(button(
            tr!("Изменить ставку в «Моём банке»"),
            link,
            Tone::Go,
        ));
        out.push(Line::Note(tr!(
            "Там же хранилище, прибыль за месяц и доля денег для других компаний."
        )));
    }

    /// Линия исследований: этапы и что они дают.
    fn studies(&self, out: &mut Vec<Line>, state: &State) {
        let company = self.company();
        let picking = state.choice == Some(Choice::Line) || self.unit.line.is_none();
        if let Some(line) = self.unit.line {
            out.push(Line::Entry(
                tr!("Линия: {line}", line = line.def().name),
                vec![item(
                    tr!("Сменить"),
                    Deed::Choice(Choice::Line),
                    Tone::chosen(state.choice == Some(Choice::Line)),
                )],
            ));
        } else {
            out.push(Line::Heading(tr!("Выберите линию исследований")));
        }
        if picking {
            let bank = self.building.kind.def().bank;
            let mut industry = None;
            for &line in Study::ALL {
                let def = line.def();
                if (def.kind == LineKind::Bank) != bank {
                    continue;
                }
                if industry != Some(def.industry) {
                    industry = Some(def.industry);
                    out.push(Line::Heading(line.industry_name().into()));
                }
                let stage = company.studied.get(line);
                let label = tr!(
                    "{line} · этап {number}/{count} — {stage}",
                    line = def.name,
                    number = stage,
                    count = line.stage_count(),
                    stage = line.stage_name(stage)
                );
                let chosen = Tone::chosen(self.unit.line == Some(line));
                out.push(self.send(label, UnitAction::Research(line), chosen));
            }
            return;
        }
        let Some(line) = self.unit.line else { return };
        let (def, stage) = (line.def(), company.studied.get(line));
        if stage >= line.stage_count() {
            out.push(Line::Good(tr!(
                "Линия изучена полностью: «{stage}»",
                stage = line.stage_name(stage)
            )));
        } else {
            let points = company.research[line.index()];
            let cost = line.stage_cost(stage + 1);
            out.push(Line::Good(tr!(
                "Следующий этап «{stage}»: {points} из {cost} очков ({share}%), {daily} в день",
                stage = line.stage_name(stage + 1),
                points = count(points),
                cost = count(cost),
                share = num(points / cost * 100.0, 0),
                daily = num(self.unit.report.done, 1)
            )));
        }
        let names: Vec<_> = def
            .products
            .iter()
            .map(|p| p.def().name.to_string())
            .collect();
        if !names.is_empty() {
            let names = names.join(", ");
            out.push(Line::Note(if def.kind == LineKind::Gen {
                tr!("Поколения товара: {names}", names)
            } else {
                tr!("Технологии для: {names}", names)
            }));
        }
        for n in 0..=line.stage_count() {
            let effect = match n {
                0 => tr!("исходный уровень"),
                n => def.stages[n as usize - 1].effects.describe().to_string(),
            };
            let words = format!("{n}. {} — {effect}", line.stage_name(n));
            out.push(match n.cmp(&(stage + 1)) {
                std::cmp::Ordering::Less => Line::Good(tr!("Изучено: {words}", words)),
                std::cmp::Ordering::Equal => Line::Text(tr!("Дальше: {words}", words)),
                std::cmp::Ordering::Greater => Line::Note(words),
            });
        }
    }

    fn source(&self, source: Source) -> String {
        match source {
            Source::Port => {
                let port = self.country.nearest_port(self.city);
                tr!(
                    "Импорт через порт ({port})",
                    port = &self.country.city(port).name
                )
            }
            Source::Firm(id) => {
                let firm = self.country.firm(id);
                format!("{} ({})", firm.name, self.country.city(firm.city).name)
            }
            Source::Unit(at) => {
                let company = self.company();
                let (Some(b), Some(unit)) = (company.building(at.building), company.unit(at))
                else {
                    return tr!("Отдел закрыт");
                };
                let work = format!("{} · {}", unit.kind.def().name, subject(unit));
                if at.building == self.at.building {
                    return tr!("{unit} · место {slot}", unit = work, slot = at.slot + 1);
                }
                let city = self.country.city_of(b.plot).filter(|&c| c != self.city);
                let city = city.map_or(String::new(), |c| {
                    format!(" ({})", self.country.city(c).name)
                });
                format!("{}{city} · {work}", name(b))
            }
        }
    }

    /// Кого ещё можно подключить: фильтры и порядок — из окна.
    fn offers(&self, state: &State) -> Vec<Offer> {
        let (country, company, unit) = (self.country, self.company(), self.unit);
        let allowed = |source| rules::source_allowed(country, company, self.at, source).is_ok();
        let here = |city: Option<CityId>| match state.place {
            Place::All => true,
            Place::Here => city == Some(self.city),
            Place::Away => city != Some(self.city),
        };
        let mut out = Vec::new();
        let port = country.nearest_port(self.city);
        if state.who != Who::Mine && here(Some(port)) && allowed(Source::Port) {
            let day = self.game.world.cities.day;
            let cost = unit
                .product
                .map(|p| rules::port_price(country, company, p, day, self.city));
            out.push(Offer {
                source: Source::Port,
                price: cost,
                quality: Some(PORT_QUALITY),
                label: String::new(),
            });
        }
        if state.who != Who::Mine {
            let firms = &self.game.world.firms;
            for (i, firm) in country.firms.iter().enumerate() {
                let (id, source) = (FirmId(i as u16), Source::Firm(FirmId(i as u16)));
                if !here(Some(firm.city)) || !allowed(source) {
                    continue;
                }
                let live = unit.products().filter_map(|p| {
                    let offer = &firms.offers[firms.offer_index(id, p)?];
                    let road = rules::transport_cost(country, p, firm.city, self.city);
                    Some((p, offer.price.now + road, offer))
                });
                let live: Vec<_> = live.collect();
                let Some(&(_, cost, first)) = live.first() else {
                    continue;
                };
                let words = live.iter().map(|(p, cost, offer)| {
                    let name = if unit.extra.is_empty() {
                        String::new()
                    } else {
                        p.def().name.to_lowercase() + " "
                    };
                    tr!(
                        "{product}{price} · качество {quality} · склад {stock}",
                        product = name,
                        price = price(*cost),
                        quality = num(offer.quality, 0),
                        stock = count(offer.stock)
                    )
                });
                out.push(Offer {
                    source,
                    price: Some(cost),
                    quality: Some(first.quality),
                    label: words.collect::<Vec<_>>().join("; "),
                });
            }
        }
        if state.who != Who::Others {
            for b in company.buildings.iter().filter(|b| !b.stored) {
                if !here(country.city_of(b.plot)) {
                    continue;
                }
                for (at, from) in b.units() {
                    if !allowed(Source::Unit(at)) {
                        continue;
                    }
                    let lots = unit.products().filter_map(|p| from.stock.get(p));
                    let lot = lots
                        .filter(|lot| lot.amount >= 1.0)
                        .max_by(|a, b| a.amount.total_cmp(&b.amount));
                    let label = lot.map_or(tr!("на складе пусто"), |lot| {
                        tr!(
                            "качество {quality} · склад {amount}",
                            quality = num(lot.quality, 0),
                            amount = count(lot.amount)
                        )
                    });
                    out.push(Offer {
                        source: Source::Unit(at),
                        price: None,
                        quality: lot.map(|lot| lot.quality),
                        label,
                    });
                }
            }
        }
        // без цены или качества — в конце; отделы своего здания — первыми
        let inside =
            |o: &Offer| !matches!(o.source, Source::Unit(at) if at.building == self.at.building);
        let key = |o: &Offer| match state.sort {
            Sort::Cheap => o.price,
            Sort::Dear => o.price.map(|x| -x),
            Sort::Worst => o.quality,
            Sort::Best => o.quality.map(|x| -x),
        };
        out.sort_by(|a, b| {
            let order = |o| (inside(o), key(o).unwrap_or(f64::INFINITY));
            let (a, b) = (order(a), order(b));
            a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
        });
        out
    }

    fn sources(&self, out: &mut Vec<Line>, state: &State) {
        let unit = self.unit;
        let max = rules::max_sources(unit.kind);
        out.push(titled(
            Sticker::Truck,
            tr!(
                "Подключены: {count} из {max}",
                count = unit.sources.len(),
                max
            ),
        ));
        for &source in &unit.sources {
            let words = self.source(source);
            let Source::Unit(at) = source else {
                out.push(Line::Text(words));
                continue;
            };
            let mut buttons = Vec::new();
            if at.building == self.at.building {
                buttons.push(item(tr!("Открыть"), Deed::Slot(Some(at.slot)), Tone::Plain));
            }
            out.push(Line::Entry(words, buttons));
            // частая причина простоя цепочки
            let from = self.company().unit(at);
            if from.is_some_and(|u| u.kind == UnitKind::Sales && u.export) {
                let off = Deed::Send(Command::Unit(at, UnitAction::Export(false)));
                out.push(Line::Entry(
                    tr!("Этот сбыт ещё и продаёт товар городу: вам может не хватить."),
                    vec![item(tr!("Не продавать"), off, Tone::Go)],
                ));
            }
        }
        if unit.sources.is_empty() {
            out.push(Line::Note(tr!("Никого: отделу нечего брать.")));
        } else {
            let clear = UnitAction::ClearSources;
            out.push(self.send(tr!("Отключить всех поставщиков"), clear, Tone::Danger));
        }
        if unit.sources.len() >= max {
            return;
        }
        out.push(titled(Sticker::Cart, tr!("Добавить поставщика")));
        let outside = unit.kind == UnitKind::Purchase;
        if outside {
            let who = match state.who {
                Who::All => tr!("Все поставщики"),
                Who::Mine => tr!("Только мои"),
                Who::Others => tr!("Фирмы и порт"),
            };
            let place = match state.place {
                Place::All => tr!("Все города"),
                Place::Here => tr!("Мой город"),
                Place::Away => tr!("Другие города"),
            };
            let sort = match state.sort {
                Sort::Cheap => tr!("Сначала дешёвые"),
                Sort::Dear => tr!("Сначала дорогие"),
                Sort::Worst => tr!("Качество ↑"),
                Sort::Best => tr!("Качество ↓"),
            };
            out.push(Line::Row(vec![
                item(who, Deed::NextWho, Tone::chosen(state.who != Who::All)),
                item(
                    place,
                    Deed::NextPlace,
                    Tone::chosen(state.place != Place::All),
                ),
                item(sort, Deed::NextSort, Tone::Plain),
            ]));
            if unit.product.is_none() {
                out.push(Line::Bad(tr!("Сначала выберите товар закупки.")));
            }
        }
        let offers = self.offers(state);
        let pages = offers.len().div_ceil(OFFERS).max(1);
        let page = state.offers.min(pages - 1);
        for offer in offers.iter().skip(page * OFFERS).take(OFFERS) {
            let add = UnitAction::AddSource(offer.source);
            let mut words = self.source(offer.source);
            if offer.source == Source::Port {
                let cost = offer.price.map_or(String::new(), price);
                words += &tr!(
                    "\n{price} · качество {quality} · есть всегда",
                    price = cost,
                    quality = PORT_QUALITY
                );
            } else {
                words += &format!("\n{}", offer.label);
            }
            let connect = Deed::Send(Command::Unit(self.at, add));
            out.push(Line::Entry(
                words,
                vec![item(tr!("Подключить"), connect, Tone::Template)],
            ));
        }
        if pages > 1 {
            out.push(super::pager(page, pages, |page| {
                Action::Business(Deed::Offers(page))
            }));
        }
        if offers.is_empty() {
            out.push(Line::Note(if outside {
                tr!("Подходящих поставщиков нет. Проверьте фильтры и товар закупки.")
            } else {
                tr!("Подходящих отделов нет. Откройте в этом здании закупку или производство.")
            }));
        } else if outside {
            out.push(Line::Note(tr!("Цена — за штуку вместе с перевозкой.")));
        }
    }

    fn staff(&self, out: &mut Vec<Line>) {
        let unit = self.unit;
        let need = unit.kind.workers(unit.level);
        let city = self.game.world.cities.get(self.city);
        let salary = unit.salary.unwrap_or(city.wage);
        let target = qualification_target(salary, city.wage);
        let trend = if target > unit.qualification + 1.0 {
            (tr!("квалификация, растёт"), GREEN)
        } else if target < unit.qualification - 1.0 {
            (tr!("квалификация, падает"), PINK)
        } else {
            (tr!("квалификация, держится"), LIGHT)
        };
        let quality = work_quality(
            unit.product,
            unit.qualification,
            unit.staffing(),
            &self.company().studied,
        );
        let short = unit.staff < f64::from(need);
        out.push(Line::Tiles(vec![
            (
                tr!("{staff} из {need}", staff = count(unit.staff), need),
                tr!("работников"),
                if short { PINK } else { GREEN },
            ),
            (
                format!("{:.0}", unit.qualification.floor()),
                trend.0,
                trend.1,
            ),
            (
                format!("{:.0}", quality.floor()),
                tr!("качество работы"),
                Color::WHITE,
            ),
        ]));
        if short {
            out.push(Line::Bad(if city.unemployment < 0.02 {
                tr!("Не хватает людей: в городе почти нет безработных.")
            } else {
                tr!("Не хватает людей: нанимаем каждый день.")
            }));
        }
        out.push(titled(Sticker::Money, tr!("Зарплата")));
        let average = Deed::Send(Command::Unit(self.at, UnitAction::Salary(None)));
        out.push(Line::Field {
            label: tr!("Работнику, $ в месяц:"),
            field: Field::Salary(self.at),
            value: format!("{:.0}", salary.floor()),
            presets: vec![item(
                tr!("Средняя {wage}", wage = money(city.wage)),
                average,
                Tone::chosen(unit.salary.is_none()),
            )],
        });
        out.push(Line::Text(tr!(
            "Расход на зарплату: {salary} в месяц",
            salary = money(unit.staff * salary)
        )));
        out.push(Line::Note(tr!(
            "Выше средней — квалификация растёт, ниже 60% средней — люди уходят."
        )));
        out.push(Line::Note(tr!(
            "Зарплата меняет и рабочий дух всего предприятия."
        )));
        out.push(Line::Note(tr!(
            "Средняя квалификация в городе: {qualification} — навыки растут ×{speed}.",
            qualification = num(city.qualification, 0),
            speed = num((city.qualification / 50.0).clamp(0.5, 1.5), 1)
        )));
    }
}
