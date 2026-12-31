//! Окно «Сводки»: деньги компании, предприятия и товары за последние дни (`core::journal`).
//! Таблица по месяцам — из `client/Reports.lua`, остальное — просьба пользователя.
//!
//! Здесь только содержимое: обычные функции без Bevy, их проверяют тесты.

use std::{collections::BTreeMap, sync::Arc};

use bevy::color::Color;
use di_core::{
    Building, BuildingId, CityId, CompanyId, Country, Game, Industry, Product,
    journal::{Day, Goods, Place},
};
use di_lang::{Key, Num, pieces, tr};

use super::{Action, Contents, Item, Line};
use crate::graph::{BLUE, Graph, ORANGE, Series, TEAL};
use crate::lines::{GREEN, PINK, Tone};
use crate::lines::{date, money};
use crate::stickers::Sticker;
use crate::widgets::{GOLD, LIGHT};

/// Строк на странице таблицы.
pub const PAGE: usize = 11;
/// Столбцов на графике не больше: длинный срок складывается по нескольку дней.
const COLUMNS: usize = 30;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Profit,
    Places,
    Goods,
    Rivals,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Profit,
    Revenue,
    Cost,
}

#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub tab: Tab,
    /// За сколько последних дней.
    pub days: usize,
    /// `None` — вся страна.
    pub city: Option<CityId>,
    pub sort: Sort,
    pub page: usize,
    pub place: Option<BuildingId>,
    pub product: Option<Product>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            tab: Tab::Profit,
            days: 30,
            city: None,
            sort: Sort::Profit,
            page: 0,
            place: None,
            product: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Deed {
    Tab(Tab),
    Days(usize),
    City(Option<CityId>),
    Sort(Sort),
    Page(usize),
    Place(BuildingId),
    Product(Option<Product>),
}

impl State {
    pub fn act(&mut self, deed: Deed) {
        if !matches!(deed, Deed::Place(_) | Deed::Product(_)) {
            self.page = 0;
        }
        match deed {
            Deed::Tab(tab) => self.tab = tab,
            Deed::Days(days) => self.days = days,
            Deed::City(city) => {
                self.city = city;
                self.place = None;
            }
            Deed::Sort(sort) => self.sort = sort,
            Deed::Page(page) => self.page = page,
            Deed::Place(id) => self.place = Some(id),
            Deed::Product(product) => self.product = product,
        }
    }
}

/// Доход и расход вместе с товаром для своих зданий: сумма по предприятиям та же, что без него.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Flow {
    pub revenue: f64,
    pub cost: f64,
}

impl Flow {
    pub fn profit(self) -> f64 {
        self.revenue - self.cost
    }

    fn add(&mut self, other: Self) {
        self.revenue += other.revenue;
        self.cost += other.cost;
    }

    fn of(place: &Place) -> Self {
        Self {
            revenue: place.revenue + place.given,
            cost: place.cost + place.taken,
        }
    }
}

/// Предприятие за выбранный срок.
#[derive(Clone, Debug, PartialEq)]
pub struct Business {
    pub id: BuildingId,
    pub kind: Building,
    pub city: CityId,
    pub flow: Flow,
    /// Отдано своим зданиям, $.
    pub given: f64,
    /// Товар, который принёс больше всего.
    pub main: Option<Product>,
}

/// Что известно о товаре за срок.
fn sum(total: &mut Goods, g: &Goods) {
    total.mined += g.mined;
    total.made += g.made;
    total.bought += g.bought;
    total.paid += g.paid;
    total.sold += g.sold;
    total.earned += g.earned;
}

fn base(product: Product) -> f64 {
    product.def().base_price
}

/// Дни срока и отбор по городу.
struct View<'a> {
    country: &'a Country,
    game: &'a Game,
    days: Vec<&'a Day>,
    city: Option<CityId>,
}

impl<'a> View<'a> {
    fn new(country: &'a Country, game: &'a Game, state: &State) -> Self {
        let all = &game.company().journal.days;
        let skip = all.len().saturating_sub(state.days);
        Self {
            country,
            game,
            days: all.iter().skip(skip).map(Arc::as_ref).collect(),
            city: state.city,
        }
    }

    fn city_of(&self, place: &Place) -> Option<CityId> {
        self.country.city_of(place.site?.1)
    }

    fn places(&self, day: &'a Day) -> impl Iterator<Item = &'a Place> {
        let shown = |p: &&Place| self.city.is_none() || self.city_of(p) == self.city;
        day.places.iter().filter(shown)
    }

    fn goods(&self, day: &'a Day) -> impl Iterator<Item = &'a Goods> {
        day.goods.iter().filter(|g| {
            self.city.is_none() || {
                let i = day.places.binary_search_by_key(&g.building, |p| p.building);
                i.is_ok_and(|i| self.city_of(&day.places[i]) == self.city)
            }
        })
    }

    /// Деньги дня: у страны — все, у города — только его предприятий.
    fn flow(&self, day: &'a Day) -> Flow {
        if self.city.is_none() {
            return Flow {
                revenue: day.turnover.revenue,
                cost: day.turnover.cost,
            };
        }
        let mut flow = Flow::default();
        self.places(day).for_each(|p| flow.add(Flow::of(p)));
        flow
    }

    /// Дата дня компании по календарю мира.
    fn date(&self, day: u32) -> String {
        let ago = self.game.company().day.saturating_sub(day) + 1;
        date(self.game.world.cities.day.saturating_sub(ago))
    }

    /// Дни группами по столбцам графика.
    fn columns(&self) -> impl Iterator<Item = &[&'a Day]> {
        let per = self.days.len().div_ceil(COLUMNS).max(1);
        // неполная группа — самая старая
        self.days.rchunks(per).rev()
    }

    fn dates(&self) -> Vec<String> {
        let name = |days: &[&Day]| {
            let (a, b) = (self.date(days[0].day), self.date(days[days.len() - 1].day));
            if a == b { a } else { format!("{a}–{b}") }
        };
        self.columns().map(name).collect()
    }

    /// Величина по столбцам графика.
    fn values(&self, of: impl Fn(&'a Day) -> f64) -> Vec<f64> {
        let total = |days: &[&'a Day]| days.iter().map(|d| of(d)).sum();
        self.columns().map(total).collect()
    }

    fn businesses(&self) -> Vec<Business> {
        let mut found = BTreeMap::<BuildingId, Business>::new();
        let mut goods = BTreeMap::<(BuildingId, usize), f64>::new();
        for day in &self.days {
            for p in self.places(day) {
                let (Some((kind, _)), Some(city)) = (p.site, self.city_of(p)) else {
                    continue;
                };
                let b = found.entry(p.building).or_insert(Business {
                    id: p.building,
                    kind,
                    city,
                    flow: Flow::default(),
                    given: 0.0,
                    main: None,
                });
                b.flow.add(Flow::of(p));
                b.given += p.given;
            }
            for g in self.goods(day) {
                let value = g.earned + (g.made + g.mined) * base(g.product);
                *goods.entry((g.building, g.product.index())).or_default() += value;
            }
        }
        let mut best = BTreeMap::new();
        for ((id, product), value) in goods {
            let top = best.entry(id).or_insert((0.0, None));
            if value > top.0 {
                *top = (value, Some(Product::ALL[product]));
            }
        }
        let mut list: Vec<_> = found.into_values().collect();
        for b in &mut list {
            b.main = best.get(&b.id).and_then(|(_, p)| *p);
        }
        list
    }

    /// Товары за срок, у каждого — сумма по предприятиям.
    fn products(&self) -> Vec<Goods> {
        let mut found = BTreeMap::<usize, Goods>::new();
        for day in &self.days {
            for g in self.goods(day) {
                match found.get_mut(&g.product.index()) {
                    Some(total) => sum(total, g),
                    None => {
                        found.insert(g.product.index(), *g);
                    }
                }
            }
        }
        let used = |g: &Goods| g.mined + g.made + g.bought + g.sold > 0.0;
        found.into_values().filter(used).collect()
    }
}

/// Предприятия за срок по порядку сортировки.
pub fn businesses(country: &Country, game: &Game, state: &State) -> Vec<Business> {
    let mut list = View::new(country, game, state).businesses();
    let key = |b: &Business| match state.sort {
        Sort::Profit => b.flow.profit(),
        Sort::Revenue => b.flow.revenue,
        Sort::Cost => b.flow.cost,
    };
    list.sort_by(|a, b| key(b).total_cmp(&key(a)).then(a.id.cmp(&b.id)));
    list
}

/// Города с предприятиями игрока, от самого прибыльного. Отбор по городу не действует.
pub fn cities(country: &Country, game: &Game, state: &State) -> Vec<(CityId, Flow, usize)> {
    let all = State {
        city: None,
        ..state.clone()
    };
    let mut found = BTreeMap::<CityId, (Flow, usize)>::new();
    for b in View::new(country, game, &all).businesses() {
        let (flow, count) = found.entry(b.city).or_default();
        flow.add(b.flow);
        *count += 1;
    }
    let mut list: Vec<_> = found.into_iter().map(|(c, (f, n))| (c, f, n)).collect();
    list.sort_by(|a, b| b.1.profit().total_cmp(&a.1.profit()).then(a.0.cmp(&b.0)));
    list
}

/// Кто делает товар: компания игрока, боты или фирма города.
#[derive(Clone, Debug, PartialEq)]
pub struct Maker {
    pub name: String,
    pub player: bool,
    /// Добыто и произведено за день в среднем.
    pub mined: f64,
    pub made: f64,
}

/// Все, кто добывает или производит. С товаром — в единицах, без него — в $ по обычной цене.
/// Город отбирает фирмы и предприятия игрока: у ботов известен только выпуск по стране.
pub fn makers(
    country: &Country,
    game: &Game,
    state: &State,
    city: Option<CityId>,
    product: Option<Product>,
) -> Vec<Maker> {
    let weight = |p: Product| match product {
        Some(wanted) => f64::from(u8::from(wanted == p)),
        None => base(p),
    };
    let mut list = Vec::new();
    for (i, company) in game.world.companies.iter().enumerate() {
        let player = CompanyId(i as u32) == game.player;
        if city.is_some() && !player {
            continue;
        }
        let mut maker = Maker {
            name: company.name.clone().to_string(),
            player,
            mined: 0.0,
            made: 0.0,
        };
        let all = &company.journal.days;
        let count = all.len().min(state.days);
        let view = State {
            city,
            ..state.clone()
        };
        let view = View::new(country, game, &view);
        for day in all.iter().skip(all.len() - count) {
            let mut add = |g: &Goods| {
                maker.mined += g.mined * weight(g.product);
                maker.made += g.made * weight(g.product);
            };
            if player {
                view.goods(day).for_each(&mut add);
            } else {
                day.goods.iter().for_each(&mut add);
            }
        }
        maker.mined /= count.max(1) as f64;
        maker.made /= count.max(1) as f64;
        list.push(maker);
    }
    for (i, firm) in country.firms.iter().enumerate() {
        if city.is_some_and(|c| c != firm.city) || firm.offers.is_empty() {
            continue;
        }
        let mut maker = Maker {
            // город выбран или уже есть в названии фирмы
            name: {
                let (place, name) = (
                    country.city(firm.city).name.to_string(),
                    firm.name.to_string(),
                );
                if city.is_some() || name.contains(&place) {
                    name
                } else {
                    format!("{name} · {place}")
                }
            },
            player: false,
            mined: 0.0,
            made: 0.0,
        };
        for offer in game.world.firms.offers_of(di_core::FirmId(i as u16)) {
            let amount = offer.per_day * weight(offer.product);
            if offer.product.def().recipe.is_empty() {
                maker.mined += amount;
            } else {
                maker.made += amount;
            }
        }
        list.push(maker);
    }
    list.retain(|m| m.mined + m.made > 0.0);
    list.sort_by(|a, b| (b.mined + b.made).total_cmp(&(a.mined + a.made)));
    list
}

/// Что делают в городе или во всей стране за день, единиц: от самого дорогого выпуска.
pub fn output(country: &Country, game: &Game, state: &State) -> Vec<(Product, f64)> {
    let mut total = [0.0; Product::COUNT];
    let mine = View::new(country, game, state);
    let days = mine.days.len().max(1) as f64;
    for day in &mine.days {
        for g in mine.goods(day) {
            total[g.product.index()] += (g.mined + g.made) / days;
        }
    }
    for (i, c) in game.world.companies.iter().enumerate() {
        if CompanyId(i as u32) == game.player || state.city.is_some() {
            continue;
        }
        let all = &c.journal.days;
        let count = all.len().min(state.days);
        for g in all.iter().skip(all.len() - count).flat_map(|d| &d.goods) {
            total[g.product.index()] += (g.mined + g.made) / count as f64;
        }
    }
    for (i, firm) in country.firms.iter().enumerate() {
        if state.city.is_none_or(|c| c == firm.city) {
            for o in game.world.firms.offers_of(di_core::FirmId(i as u16)) {
                total[o.product.index()] += o.per_day;
            }
        }
    }
    let all = Product::ALL.iter().map(|&p| (p, total[p.index()]));
    let mut list: Vec<_> = all.filter(|(_, n)| *n > 0.0).collect();
    list.sort_by(|a, b| (b.1 * base(b.0)).total_cmp(&(a.1 * base(a.0))));
    list
}

fn button(label: impl Into<String>, deed: Deed, tone: Tone) -> Item {
    (label.into(), Action::Report(deed), tone)
}

fn sign(x: f64) -> Color {
    if x < 0.0 { PINK } else { GREEN }
}

fn count(n: f64) -> Num {
    pieces(n)
}

fn product_sticker(product: Product) -> Sticker {
    match product.industry() {
        Industry::Agro => Sticker::Wheat,
        Industry::Food => Sticker::Bread,
        Industry::Textile => Sticker::Briefcase,
        Industry::Wood => Sticker::Tree,
        Industry::Metal => Sticker::Steel,
        Industry::Materials => Sticker::Bricks,
        Industry::Electronics => Sticker::Radio,
        Industry::Petro => Sticker::Oil,
        Industry::Pharma => Sticker::Pill,
        Industry::Auto => Sticker::Car,
    }
}

fn building_sticker(kind: Building) -> Sticker {
    match kind {
        Building::Farm => Sticker::Wheat,
        Building::Forestry => Sticker::Tree,
        Building::Mine | Building::Quarry => Sticker::Pickaxe,
        Building::OilWell | Building::Petrochem | Building::GasStation => Sticker::Oil,
        Building::Store | Building::Mall => Sticker::Cart,
        Building::Pharmacy | Building::Clinic => Sticker::Pill,
        Building::CarPlant | Building::CarShop => Sticker::Car,
        Building::Logistics => Sticker::Truck,
        Building::Bank => Sticker::Bank,
        Building::Academy | Building::Office | Building::Housing => Sticker::Office,
        _ => Sticker::Factory,
    }
}

fn title(b: &Business) -> String {
    let goods = b.main.map(|p| format!(" · {}", p.def().name));
    format!(
        "{}{}",
        super::numbered(b.kind, b.id),
        goods.unwrap_or_default()
    )
}

pub fn contents(country: &Country, game: &Game, state: &State) -> Contents {
    let mut left = head(country, game, state);
    if state.tab == Tab::Rivals {
        // дни и города к соперникам не относятся
        left.truncate(1);
        let shown = super::rivalry::rivals(game);
        left.extend(shown.left);
        return Contents {
            left,
            right: shown.right,
        };
    }
    let view = View::new(country, game, state);
    let right = match state.tab {
        Tab::Profit => {
            profit(&view, state, &mut left);
            ranking(country, game, state)
        }
        Tab::Places => {
            places(country, game, state, &mut left);
            let mut right = place(&view, state);
            right.extend(ranking(country, game, state));
            right
        }
        Tab::Goods => {
            goods(&view, state, &mut left);
            who(country, game, state)
        }
        Tab::Rivals => unreachable!("показано выше"),
    };
    Contents { left, right }
}

fn head(country: &Country, game: &Game, state: &State) -> Vec<Line> {
    let tab = |name: String, tab| button(name, Deed::Tab(tab), Tone::chosen(state.tab == tab));
    let days = |n: usize| {
        button(
            tr!("{n} дней", n),
            Deed::Days(n),
            Tone::chosen(state.days == n),
        )
    };
    // кнопка листает города с предприятиями по номерам, после последнего — вся страна
    let mut own: Vec<_> = cities(country, game, state).iter().map(|c| c.0).collect();
    own.sort();
    let next = own
        .into_iter()
        .find(|&c| state.city.is_none_or(|now| c > now));
    let name = state.city.map_or(tr!("все##города"), |id| {
        country.city(id).name.to_string()
    });
    let city = button(
        tr!("Город: {city}  ›", city = name),
        Deed::City(next),
        Tone::chosen(state.city.is_some()),
    );
    vec![
        Line::Row(vec![
            tab(tr!("Прибыль"), Tab::Profit),
            tab(tr!("Предприятия"), Tab::Places),
            tab(tr!("Товары"), Tab::Goods),
            tab(tr!("Соперники"), Tab::Rivals),
        ]),
        Line::Row(vec![days(7), days(30), days(90), city]),
    ]
}

const NO_DATA: Key =
    Key("По дням данных ещё нет: сводка пополняется в конце каждого игрового дня.");

fn profit(view: &View, state: &State, out: &mut Vec<Line>) {
    if view.days.is_empty() {
        out.push(Line::Note(NO_DATA.into()));
    } else {
        let mut total = Flow::default();
        view.days.iter().for_each(|d| total.add(view.flow(d)));
        let (n, profit) = (view.days.len(), total.profit());
        let (sum, daily) = if profit < 0.0 {
            (tr!("Убыток · дней: {n}", n), tr!("Убыток в день в среднем"))
        } else {
            (
                tr!("Прибыль · дней: {n}", n),
                tr!("Прибыль в день в среднем"),
            )
        };
        out.push(Line::Tiles(vec![
            (money(total.revenue), tr!("Доходы · дней: {n}", n), GOLD),
            (money(total.cost), tr!("Расходы · дней: {n}", n), LIGHT),
            (money(profit.abs()), sum, sign(profit)),
            (money(profit.abs() / n as f64), daily, sign(profit)),
        ]));
        let invested: f64 = view.days.iter().map(|d| d.invested).sum();
        if state.city.is_some() {
            out.push(Line::Note(
                tr!("Только работа предприятий города, без стройки, кредитов и биржи. Товар между своими зданиями — по оптовой цене."),
            ));
        } else if invested > 0.0 {
            out.push(Line::Note(tr!("Из расходов {invested} — стройка, отделы, обучение и разведка. Без них итог {total}.", invested = money(invested), total = money(profit + invested))));
        }
        out.push(Line::Heading(tr!("Доходы и расходы")));
        out.push(Line::Graph(Graph {
            series: vec![
                series(tr!("доходы"), BLUE, view.values(|d| view.flow(d).revenue)),
                series(tr!("расходы"), ORANGE, view.values(|d| view.flow(d).cost)),
            ],
            dates: view.dates(),
            money: true,
            height: 118.0,
            top: 0.0,
        }));
        out.push(Line::Heading(tr!("Прибыль и убыток")));
        out.push(profit_graph(view, 92.0, |d| view.flow(d).profit()));
    }
    if state.city.is_none() {
        months(view.game, out);
    }
}

fn series(name: String, color: Color, values: Vec<f64>) -> Series {
    Series {
        name,
        color: Some(color),
        values,
    }
}

fn profit_graph<'a>(view: &View<'a>, height: f32, of: impl Fn(&'a Day) -> f64) -> Line {
    Line::Graph(Graph {
        series: vec![Series {
            name: tr!("прибыль"),
            color: None,
            values: view.values(of),
        }],
        dates: view.dates(),
        money: true,
        height,
        top: 0.0,
    })
}

const MONTHS: [f32; 4] = [180., 185., 185., 185.];

/// Таблица исходного «Финансового отчёта»: текущий месяц и закрытые.
fn months(game: &Game, out: &mut Vec<Line>) {
    let c = game.company();
    let row = |name: String, revenue: f64, cost: f64| {
        let profit = revenue - cost;
        let cells = vec![name, money(revenue), money(cost), money(profit)];
        Line::Cells(
            cells,
            &MONTHS,
            if profit < 0.0 { PINK } else { Color::WHITE },
        )
    };
    out.push(Line::Heading(tr!("По месяцам")));
    let name = |m: &di_core::company::Month| {
        let ago = c.day.saturating_sub(m.day) + 1;
        date(game.world.cities.day.saturating_sub(ago))[3..].to_owned()
    };
    let profit = |m: &&di_core::company::Month| m.turnover.revenue - m.turnover.cost;
    let best = c
        .months
        .iter()
        .max_by(|a, b| profit(a).total_cmp(&profit(b)));
    if let Some(best) = best {
        out.push(Line::Text(tr!(
            "За {count} мес. — {sum}. Лучший — {month}: {best}.",
            count = c.months.len(),
            sum = money(c.months.iter().map(|m| profit(&m)).sum()),
            month = name(best),
            best = money(profit(&best))
        )));
    }
    let names = [tr!("Месяц"), tr!("Доходы"), tr!("Расходы"), tr!("Прибыль")].map(String::from);
    out.push(Line::Cells(names.into(), &MONTHS, LIGHT));
    out.push(row(tr!("Текущий"), c.turnover.revenue, c.turnover.cost));
    for m in c.months.iter().rev() {
        out.push(row(name(m), m.turnover.revenue, m.turnover.cost));
    }
}

const PLACES: [f32; 5] = [268., 128., 114., 114., 124.];

fn pages(page: usize, total: usize, out: &mut Vec<Line>) {
    let pages = total.div_ceil(PAGE);
    if pages > 1 {
        out.push(Line::Row(vec![
            button(
                tr!("‹  Назад"),
                Deed::Page((page + pages - 1) % pages),
                Tone::Plain,
            ),
            button(
                tr!(
                    "Страница {page} / {pages}  ·  Дальше  ›",
                    page = page + 1,
                    pages
                ),
                Deed::Page((page + 1) % pages),
                Tone::Plain,
            ),
        ]));
    }
}

fn places(country: &Country, game: &Game, state: &State, out: &mut Vec<Line>) {
    let list = businesses(country, game, state);
    if list.is_empty() {
        out.push(Line::Note(tr!(
            "Предприятий пока нет или они ещё не прожили ни одного дня."
        )));
        return;
    }
    let by = |name: String, sort| {
        let chosen = state.sort == sort;
        let mark = if chosen { " ↓" } else { "" };
        button(
            format!("{name}{mark}"),
            Deed::Sort(sort),
            Tone::chosen(chosen),
        )
    };
    out.push(Line::Header(
        vec![
            button(tr!("Предприятие"), Deed::Sort(state.sort), Tone::Plain),
            button(tr!("Город"), Deed::Sort(state.sort), Tone::Plain),
            by(tr!("Доходы"), Sort::Revenue),
            by(tr!("Расходы"), Sort::Cost),
            by(tr!("Прибыль"), Sort::Profit),
        ],
        &PLACES,
    ));
    let page = state.page.min((list.len() - 1) / PAGE);
    for b in list.iter().skip(page * PAGE).take(PAGE) {
        out.push(Line::Record(
            building_sticker(b.kind),
            vec![
                title(b),
                country.city(b.city).name.clone().to_string(),
                money(b.flow.revenue),
                money(b.flow.cost),
                money(b.flow.profit()),
            ],
            &PLACES,
            Action::Report(Deed::Place(b.id)),
            Tone::chosen(state.place == Some(b.id)),
        ));
    }
    pages(page, list.len(), out);
    let mut note = tr!(
        "Товар, переданный другому своему зданию, считается доходом по оптовой цене, полученный — расходом. Стройка сюда не входит."
    );
    if list.iter().any(|b| b.kind == Building::Bank) {
        note += &tr!(" Проценты банка копятся в его хранилище и здесь не видны.");
    }
    out.push(Line::Note(note));
}

/// Выбранное предприятие; без выбора — лучшее и худшее.
fn place(view: &View, state: &State) -> Vec<Line> {
    let list = businesses(view.country, view.game, state);
    let Some(b) = list.iter().find(|b| Some(b.id) == state.place) else {
        let profit = |b: &&Business| b.flow.profit();
        let best = list.iter().max_by(|a, b| profit(a).total_cmp(&profit(b)));
        let worst = list.iter().min_by(|a, b| profit(a).total_cmp(&profit(b)));
        let mut out = Vec::new();
        if let Some(b) = best {
            out.push(Line::Heading(tr!("Самое прибыльное")));
            out.push(Line::Text(super::pair(title(b), money(b.flow.profit()))));
        }
        if let Some(b) = worst.filter(|_| list.len() > 1) {
            out.push(Line::Heading(tr!("Наименее прибыльное")));
            out.push(Line::Text(super::pair(title(b), money(b.flow.profit()))));
        }
        super::spirit::overview(&mut out, view.game);
        if !list.is_empty() {
            out.push(Line::Note(tr!(
                "Нажмите на предприятие — покажу его график и товары."
            )));
        }
        return out;
    };
    let mut out = vec![
        Line::Sticker(building_sticker(b.kind), Box::new(Line::Heading(title(b)))),
        Line::Text(tr!(
            "Доходы {revenue}, расходы {cost}",
            revenue = money(b.flow.revenue),
            cost = money(b.flow.cost)
        )),
    ];
    if b.given > 0.0 {
        out.push(Line::Note(tr!(
            "Из доходов {sum} — товар своим зданиям.",
            sum = money(b.given)
        )));
    }
    let profit = b.flow.profit();
    let line = money(profit.abs());
    out.push(if profit < 0.0 {
        Line::Bad(tr!("Убыток {sum}", sum = line))
    } else {
        Line::Good(tr!("Прибыль {sum}", sum = line))
    });
    let id = b.id;
    let own = view.game.company().building(id);
    out.extend(own.and_then(super::spirit::line));
    out.push(profit_graph(view, 80.0, move |d| {
        let i = d.places.binary_search_by_key(&id, |p| p.building);
        i.map_or(0.0, |i| Flow::of(&d.places[i]).profit())
    }));
    let mut goods = BTreeMap::<usize, Goods>::new();
    for g in view
        .days
        .iter()
        .flat_map(|d| &d.goods)
        .filter(|g| g.building == id)
    {
        match goods.get_mut(&g.product.index()) {
            Some(total) => sum(total, g),
            None => {
                goods.insert(g.product.index(), *g);
            }
        }
    }
    for g in goods.values() {
        let parts = [
            (tr!("добыто"), g.mined),
            (tr!("сделано"), g.made),
            (tr!("куплено"), g.bought),
            (tr!("продано"), g.sold),
        ];
        let parts = parts.iter().filter(|(_, n)| *n > 0.0);
        let parts: Vec<_> = parts
            .map(|(name, n)| format!("{name} {}", count(*n)))
            .collect();
        if !parts.is_empty() {
            out.push(Line::Note(super::pair(
                g.product.def().name,
                parts.join(", "),
            )));
        }
    }
    out
}

const RANKING: [f32; 2] = [206., 132.];

fn ranking(country: &Country, game: &Game, state: &State) -> Vec<Line> {
    let list = cities(country, game, state);
    let mut out = vec![Line::Sticker(
        Sticker::City,
        Box::new(Line::Heading(tr!("Города по прибыли"))),
    )];
    if list.is_empty() {
        out.push(Line::Note(tr!(
            "Здесь появятся города с вашими предприятиями."
        )));
        return out;
    }
    out.push(Line::Note(tr!(
        "Нажмите на город, чтобы смотреть только его."
    )));
    for (id, flow, n) in list {
        let chosen = state.city == Some(id);
        out.push(Line::Record(
            Sticker::profile(country.city(id).profile),
            vec![
                tr!(
                    "{city} · зданий {count}",
                    city = &country.city(id).name,
                    count = n
                ),
                money(flow.profit()),
            ],
            &RANKING,
            Action::Report(Deed::City((!chosen).then_some(id))),
            Tone::chosen(chosen),
        ));
    }
    out
}

const GOODS: [f32; 6] = [196., 98., 104., 98., 98., 154.];

fn goods(view: &View, state: &State, out: &mut Vec<Line>) {
    let mut list = view.products();
    if list.is_empty() {
        out.push(Line::Note(if view.days.is_empty() {
            NO_DATA.into()
        } else {
            tr!("Ваши предприятия за этот срок ничего не делали, не покупали и не продавали.")
        }));
        return;
    }
    let product = state.product;
    // без товара складываются разные единицы, поэтому — деньги
    let graph = |of: fn(&Goods, bool) -> f64| {
        view.values(|d| {
            let shown = view
                .goods(d)
                .filter(|g| product.is_none_or(|p| p == g.product));
            shown.map(|g| of(g, product.is_some())).sum()
        })
    };
    let made = graph(|g, units| (g.mined + g.made) * if units { 1.0 } else { base(g.product) });
    let bought = graph(|g, units| if units { g.bought } else { g.paid });
    let sold = graph(|g, units| if units { g.sold } else { g.earned });
    let top = [&made, &bought, &sold]
        .into_iter()
        .flatten()
        .fold(0.0_f64, |a, &b| a.max(b));
    let name = product.map_or(tr!("все товары"), |p| p.def().name.to_lowercase());
    let show = |n: f64| match product {
        Some(_) => tr!("{n} ед.", n = count(n)),
        None => money(n),
    };
    for (what, short, color, values) in [
        (tr!("Производство и добыча"), tr!("сделано"), TEAL, made),
        (tr!("Закупки"), tr!("куплено"), ORANGE, bought),
        (tr!("Продажи"), tr!("продано"), BLUE, sold),
    ] {
        let total = show(values.iter().sum());
        let price = if product.is_none() && color == TEAL {
            tr!(" по обычной цене")
        } else {
            String::new()
        };
        out.push(Line::Text(super::pair(
            format!("{what} · {name}"),
            format!("{total}{price}"),
        )));
        out.push(Line::Graph(Graph {
            series: vec![series(short, color, values)],
            dates: view.dates(),
            money: product.is_none(),
            height: 58.0,
            top,
        }));
    }
    let value = |g: &Goods| (g.mined + g.made) * base(g.product) + g.paid + g.earned;
    list.sort_by(|a, b| value(b).total_cmp(&value(a)));
    out.push(Line::Row(vec![button(
        if product.is_some() {
            tr!("Показать все товары")
        } else {
            tr!("Все товары · выберите товар ниже")
        },
        Deed::Product(None),
        Tone::chosen(product.is_none()),
    )]));
    let names = [
        tr!("Товар"),
        tr!("Добыто"),
        tr!("Сделано"),
        tr!("Куплено"),
        tr!("Продано"),
        tr!("Выручка"),
    ];
    out.push(Line::Cells(names.map(String::from).into(), &GOODS, LIGHT));
    for g in &list {
        let n = |x: f64| {
            if x > 0.0 {
                count(x).to_string()
            } else {
                "—".into()
            }
        };
        out.push(Line::Record(
            product_sticker(g.product),
            vec![
                g.product.def().name.into(),
                n(g.mined),
                n(g.made),
                n(g.bought),
                n(g.sold),
                if g.earned > 0.0 {
                    money(g.earned)
                } else {
                    "—".into()
                },
            ],
            &GOODS,
            Action::Report(Deed::Product(Some(g.product))),
            Tone::chosen(product == Some(g.product)),
        ));
    }
}

const WHO: [f32; 2] = [232., 106.];

/// Первые места и игрок, если он ниже.
fn top(list: Vec<(String, bool, f64)>, places: usize, unit: &str, out: &mut Vec<Line>) {
    if list.is_empty() {
        out.push(Line::Note(tr!("Никто.")));
    }
    for (i, (name, player, n)) in list.into_iter().enumerate() {
        if i < places || player {
            let you = if player {
                tr!(" (вы)")
            } else {
                String::new()
            };
            let cells = vec![
                format!("{}. {name}{you}", i + 1),
                if unit == "$" {
                    money(n)
                } else {
                    count(n).to_string()
                },
            ];
            out.push(Line::Cells(
                cells,
                &WHO,
                if player { GOLD } else { Color::WHITE },
            ));
        }
    }
}

/// Кто больше добывает и производит, а без товара — и что вообще делают.
fn who(country: &Country, game: &Game, state: &State) -> Vec<Line> {
    let place = state.city.map_or(tr!("вся страна"), |c| {
        country.city(c).name.clone().to_string()
    });
    if let Some(product) = state.product {
        let list = makers(country, game, state, None, Some(product));
        let mut out = vec![
            Line::Sticker(
                product_sticker(product),
                Box::new(Line::Heading(tr!(
                    "{product}: кто делает больше",
                    product = product.def().name
                ))),
            ),
            Line::Note(tr!(
                "Единиц в день в среднем, вся страна. У городских фирм — сколько делают при свободном складе."
            )),
        ];
        let rows = list
            .into_iter()
            .map(|m| (m.name, m.player, m.mined + m.made));
        top(rows.collect(), 14, &tr!("ед."), &mut out);
        return out;
    }
    let list = makers(country, game, state, state.city, None);
    let part = |of: fn(&Maker) -> f64| {
        let mut rows: Vec<_> = list
            .iter()
            .filter(|m| of(m) > 0.0)
            .map(|m| (m.name.clone(), m.player, of(m)))
            .collect();
        rows.sort_by(|a, b| b.2.total_cmp(&a.2));
        rows
    };
    let mut out = vec![
        Line::Sticker(
            Sticker::Pickaxe,
            Box::new(Line::Heading(tr!("Кто больше добывает"))),
        ),
        Line::Note(tr!("В день по обычной цене, {place}.", place)),
    ];
    top(part(|m| m.mined), 5, "$", &mut out);
    out.push(Line::Sticker(
        Sticker::Factory,
        Box::new(Line::Heading(tr!("Кто больше производит"))),
    ));
    top(part(|m| m.made), 5, "$", &mut out);
    let all = output(country, game, state);
    for (name, raw) in [
        (tr!("Что добывают, ед. в день"), true),
        (tr!("Что производят, ед. в день"), false),
    ] {
        out.push(Line::Heading(name));
        let some = all.iter().filter(|(p, _)| p.def().recipe.is_empty() == raw);
        for &(p, n) in some.take(8) {
            out.push(Line::Record(
                product_sticker(p),
                vec![p.def().name.into(), count(n).to_string()],
                &WHO,
                Action::Report(Deed::Product(Some(p))),
                Tone::Plain,
            ));
        }
    }
    out
}
