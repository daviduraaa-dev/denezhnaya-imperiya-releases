//! Окно «Города» (`client/CitiesPanel.lua`): справочник по всем городам страны с поиском,
//! отбором и сортировкой, карта страны и карточка города с просмотром и переездом.
//!
//! Здесь только содержимое: обычные функции без Bevy, их проверяют тесты.

use bevy::math::Vec2;
use di_core::{
    City, CityId, Country, Game,
    config::KM_PER_STUD,
    country::{Profile, Tier},
    format::money,
};

use super::{Action, Contents, Item, Line, city_of_character};
use crate::lines::{Field, Tone};
use crate::stickers::Sticker;

/// Городов на странице справочника.
pub const PAGE: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Sort {
    Name,
    Tier,
    #[default]
    People,
    Profile,
    Temp,
    Prices,
    Land,
    Distance,
}

impl Sort {
    const COLUMNS: [(Self, &'static str); 8] = [
        (Self::Name, "Город"),
        (Self::Tier, "Размер"),
        (Self::People, "Жители"),
        (Self::Profile, "Профиль"),
        (Self::Temp, "°C"),
        (Self::Prices, "Цены"),
        (Self::Land, "Земля"),
        (Self::Distance, "От вас"),
    ];

    /// Большие числа интереснее сверху, а имена и расстояния — по возрастанию.
    fn starts_down(self) -> bool {
        matches!(self, Self::Tier | Self::People | Self::Temp)
    }
}

/// Ширина столбцов справочника.
const WIDTHS: [f32; 8] = [174., 92., 88., 122., 48., 62., 82., 84.];

#[derive(Clone, Debug, PartialEq)]
pub struct State {
    /// Карта страны вместо списка.
    pub map: bool,
    pub query: String,
    pub sort: Sort,
    pub down: bool,
    pub tier: Option<Tier>,
    pub profile: Option<Profile>,
    pub page: usize,
    pub selected: Option<CityId>,
    /// Масштаб карты страны, от 1 до [`CLOSEST`].
    pub zoom: f32,
    /// Левый верхний угол видимой части карты, доли всей карты.
    pub corner: Vec2,
}

/// Предел приближения карты страны.
const CLOSEST: f32 = 6.0;

impl Default for State {
    fn default() -> Self {
        Self {
            map: false,
            query: String::new(),
            sort: Sort::People,
            down: true,
            tier: None,
            profile: None,
            page: 0,
            selected: None,
            zoom: 1.0,
            corner: Vec2::ZERO,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Deed {
    /// Список или карта страны.
    Map(bool),
    /// Приблизить карту страны к середине или отдалить.
    Zoom(bool),
    Sort(Sort),
    /// Следующий размер в отборе, после последнего — все.
    NextTier,
    NextProfile,
    Reset,
    Page(usize),
    Select(CityId),
    /// Посмотреть город, персонаж остаётся на месте.
    View(CityId),
    /// Переехать: персонаж окажется в этом городе.
    Travel(CityId),
}

impl State {
    /// Действие внутри окна. Команды экономике отправляет модуль окон.
    pub fn act(&mut self, deed: Deed) {
        match deed {
            Deed::Map(on) => self.map = on,
            Deed::Zoom(closer) => {
                self.zoom_at(if closer { 1.5 } else { 1.0 / 1.5 }, Vec2::splat(0.5));
            }
            Deed::Sort(sort) => {
                self.down = if self.sort == sort {
                    !self.down
                } else {
                    sort.starts_down()
                };
                self.sort = sort;
                self.page = 0;
            }
            Deed::NextTier => {
                self.tier = following(Tier::ALL, self.tier);
                self.page = 0;
            }
            Deed::NextProfile => {
                self.profile = following(Profile::ALL, self.profile);
                self.page = 0;
            }
            Deed::Reset => {
                *self = Self {
                    map: self.map,
                    selected: self.selected,
                    zoom: self.zoom,
                    corner: self.corner,
                    ..Self::default()
                };
            }
            Deed::Page(page) => self.page = page,
            Deed::Select(id) | Deed::View(id) | Deed::Travel(id) => self.selected = Some(id),
        }
    }

    /// Приблизить карту страны в `times` раз. Место `at` (доли окна карты) остаётся под указателем.
    pub fn zoom_at(&mut self, times: f32, at: Vec2) {
        let before = at / self.zoom;
        self.zoom = (self.zoom * times).clamp(1.0, CLOSEST);
        self.corner += before - at / self.zoom;
        self.drag(Vec2::ZERO);
    }

    /// Сдвинуть карту страны вслед за указателем, доли окна карты.
    pub fn drag(&mut self, by: Vec2) {
        let edge = Vec2::splat(1.0 - 1.0 / self.zoom);
        self.corner = (self.corner - by / self.zoom).clamp(Vec2::ZERO, edge);
    }

    /// Подходит ли город под поиск и отбор.
    pub fn shows(&self, city: &City) -> bool {
        self.tier.is_none_or(|t| t == city.tier)
            && self.profile.is_none_or(|p| p == city.profile)
            && plain(&city.name).contains(&plain(self.query.trim()))
    }
}

/// «Ё» и «е» в поиске не различаются.
fn plain(name: &str) -> String {
    name.to_lowercase().replace('ё', "е")
}

fn following<T: Copy + PartialEq>(all: &[T], now: Option<T>) -> Option<T> {
    let next = now.map_or(0, |now| all.iter().position(|&x| x == now).unwrap_or(0) + 1);
    all.get(next).copied()
}

/// Число с пробелами: `1 234 567`.
fn count(n: f64) -> String {
    money(n).trim_start_matches('$').into()
}

fn km(country: &Country, a: CityId, b: CityId) -> f64 {
    (country.distance(a, b) * KM_PER_STUD).round()
}

/// Подходящие города по порядку сортировки.
pub fn list(country: &Country, game: &Game, state: &State) -> Vec<CityId> {
    let here = city_of_character(game, country);
    let mut found: Vec<CityId> = country
        .city_ids()
        .filter(|&id| state.shows(country.city(id)))
        .collect();
    let people = |id| game.world.cities.get(id).people();
    found.sort_by(|&a, &b| {
        let (x, y) = (country.city(a), country.city(b));
        let order = match state.sort {
            Sort::Name => plain(&x.name).cmp(&plain(&y.name)),
            Sort::Tier => x.tier.cmp(&y.tier),
            Sort::People => people(a).total_cmp(&people(b)),
            Sort::Profile => x.profile.def().name.cmp(y.profile.def().name),
            Sort::Temp => x.climate.temp.total_cmp(&y.climate.temp),
            Sort::Prices => x.price_index.total_cmp(&y.price_index),
            Sort::Land => x.land_base.total_cmp(&y.land_base),
            Sort::Distance => country
                .distance(here, a)
                .total_cmp(&country.distance(here, b)),
        };
        let order = if state.down { order.reverse() } else { order };
        order.then(a.cmp(&b))
    });
    found
}

pub fn contents(country: &Country, game: &Game, state: &State) -> Contents {
    Contents {
        left: catalog(country, game, state),
        right: card(country, game, state.selected),
    }
}

fn catalog(country: &Country, game: &Game, state: &State) -> Vec<Line> {
    let here = city_of_character(game, country);
    let tier = state.tier.map_or("все", |t| t.def().name);
    let profile = state
        .profile
        .map_or("все".into(), |p| p.def().name.to_lowercase());
    let button = |t: String, deed, tone| -> Item { (t, Action::City(deed), tone) };
    let mut out = vec![
        Line::Row(vec![
            button(
                "Справочник".into(),
                Deed::Map(false),
                Tone::chosen(!state.map),
            ),
            button(
                "Карта страны".into(),
                Deed::Map(true),
                Tone::chosen(state.map),
            ),
        ]),
        Line::Field {
            label: "Поиск:".into(),
            field: Field::CitySearch,
            value: state.query.clone(),
            presets: vec![
                button(
                    format!("Размер: {tier}"),
                    Deed::NextTier,
                    Tone::chosen(state.tier.is_some()),
                ),
                button(
                    format!("Профиль: {profile}"),
                    Deed::NextProfile,
                    Tone::chosen(state.profile.is_some()),
                ),
                button("Сбросить".into(), Deed::Reset, Tone::Plain),
            ],
        },
    ];
    let found = list(country, game, state);
    if found.is_empty() {
        out.push(Line::Note(
            "Таких городов нет. Измените поиск или отбор.".into(),
        ));
        return out;
    }
    if state.map {
        out.push(Line::Note(format!(
            "Городов: {}. Точка тем больше, чем больше жителей. Рамка: красная — выбран, белая — вы здесь, золотая — ваши здания. Колесо — масштаб, левая кнопка — двигать карту.",
            found.len()
        )));
        return out;
    }
    let header = Sort::COLUMNS.map(|(sort, name)| {
        let chosen = state.sort == sort;
        let mark = match (chosen, state.down) {
            (true, true) => " ↓",
            (true, false) => " ↑",
            _ => "",
        };
        button(
            format!("{name}{mark}"),
            Deed::Sort(sort),
            Tone::chosen(chosen),
        )
    });
    out.push(Line::Header(header.into(), &WIDTHS));
    let pages = found.len().div_ceil(PAGE);
    let page = state.page.min(pages - 1);
    for &id in found.iter().skip(page * PAGE).take(PAGE) {
        let c = country.city(id);
        let distance = if id == here {
            "вы здесь".into()
        } else {
            format!("{} км", count(km(country, here, id)))
        };
        let cells = vec![
            c.name.clone(),
            c.tier.def().name.into(),
            count(game.world.cities.get(id).people()),
            c.profile.def().name.into(),
            format!("{}", c.climate.temp),
            format!("×{:.2}", c.price_index),
            money(c.land_base),
            distance,
        ];
        out.push(Line::Record(
            Sticker::profile(c.profile),
            cells,
            &WIDTHS,
            Action::City(Deed::Select(id)),
            Tone::chosen(state.selected == Some(id)),
        ));
    }
    out.push(Line::Row(vec![
        button(
            "‹  Назад".into(),
            Deed::Page((page + pages - 1) % pages),
            Tone::Plain,
        ),
        button(
            format!(
                "Страница {} / {pages}  ·  городов {}  ·  Дальше  ›",
                page + 1,
                found.len()
            ),
            Deed::Page((page + 1) % pages),
            Tone::Plain,
        ),
    ]));
    out
}

/// Карточка города (`renderCard`).
fn card(country: &Country, game: &Game, selected: Option<CityId>) -> Vec<Line> {
    let here = city_of_character(game, country);
    let Some(id) = selected else {
        return vec![
            Line::Sticker(Sticker::City, Box::new(Line::Title("Город".into()))),
            Line::Note("Выберите город в списке или на карте страны.".into()),
        ];
    };
    let c = country.city(id);
    let live = game.world.cities.get(id);
    let company = game.company();
    let port = if c.port {
        " · морской порт"
    } else {
        ""
    };
    let mut out = vec![
        Line::Sticker(
            Sticker::profile(c.profile),
            Box::new(Line::Title(c.name.clone())),
        ),
        Line::Text(format!(
            "{} · {}{port}",
            c.tier.def().name,
            c.profile.def().name.to_lowercase()
        )),
        Line::Note(c.desc.clone()),
    ];
    let own = buildings(country, game)[id.index()];
    let place = if here == id {
        "вы здесь".into()
    } else {
        format!("от вас {} км", count(km(country, here, id)))
    };
    out.push(Line::Text(format!("Ваших зданий: {own} · {place}")));
    out.push(Line::Button(
        "Посмотреть город".into(),
        Action::City(Deed::View(id)),
        Tone::Go,
    ));
    if here == id {
        out.push(Line::Note("Откроется карта города, где вы сейчас.".into()));
    } else {
        out.push(Line::Note(format!(
        "Откроется карта: можно строить и управлять. Персонаж останется в городе {}, кнопка «К персонажу» вернёт к нему.",
        country.city(here).name
    )));
        out.push(Line::Button(
            "Переехать сюда".into(),
            Action::City(Deed::Travel(id)),
            Tone::Template,
        ));
        out.push(Line::Note(
            "Персонаж сразу окажется в этом городе. Переезд бесплатный.".into(),
        ));
    }
    out.extend([
        Line::Text(format!(
            "Жителей: {} · достаток ×{:.2} · цены ×{:.2}",
            count(live.people()),
            c.wealth,
            c.price_index
        )),
        Line::Text(format!(
            "Земля от {} · {}°C · влажность {}% · плодородие {}",
            money(c.land_base),
            c.climate.temp,
            c.climate.humidity,
            c.climate.fertility
        )),
        Line::Text(format!(
            "Безработица {:.1}% · средняя зарплата {}/мес",
            live.unemployment * 100.0,
            money(live.wage)
        )),
    ]);
    let skill = match live.qualification {
        q if q >= 55.0 => "быстрее",
        q if q <= 45.0 => "медленнее",
        _ => "обычный",
    };
    let taste = match live.age {
        a if a <= 36.0 => "тянутся охотно",
        a if a >= 44.0 => "относятся настороженно",
        _ => "относятся спокойно",
    };
    out.push(Line::Note(format!(
        "Средняя квалификация {:.0} — рост навыков у вас {skill}. Средний возраст {:.1} — к новинкам {taste}.",
        live.qualification, live.age
    )));
    let growth = live.birth - live.death + live.migration;
    let year = format!(
        "За год: рождаемость {:.2}% · смертность {:.2}% · миграция {:+.2}% · итого {:+.2}%",
        live.birth * 100.0,
        live.death * 100.0,
        live.migration * 100.0,
        growth * 100.0
    );
    out.push(if growth < 0.0 {
        Line::Bad(year)
    } else {
        Line::Good(year)
    });
    out.push(Line::Note(format!(
        "Медицина {:.0}/100: государственная {:.0} · частная {:.0}",
        live.medicine, live.state_medicine, live.private_medicine
    )));
    if live.economy < 1.0 {
        out.push(Line::Bad(format!(
            "После коллапса чёрного рынка: экономика {}% от нормы, восстанавливается",
            (live.economy * 100.0).floor()
        )));
    }
    if live.birth_bonus > 0.0 {
        out.push(Line::Good(
            "Мера правительства: выплаты семьям, рождаемость выше".into(),
        ));
    } else if live.birth_bonus < 0.0 {
        out.push(Line::Bad(
            "Мера правительства: урезан бюджет роддомов, рождаемость ниже".into(),
        ));
    }
    for campaign in game.world.cities.campaigns_in(id) {
        out.push(super::news::campaign_line(country, game, campaign));
    }
    // о скрытом месторождении карточка молчит, пока его не нашла разведка игрока
    let mut ores: Vec<&str> = Vec::new();
    for &d in &c.deposits {
        let deposit = country.deposit(d);
        let name = deposit.resource.def().name;
        if company.knows(country, d) && !ores.contains(&name) {
            ores.push(name);
        }
    }
    let ores = if ores.is_empty() {
        "не разведаны".into()
    } else {
        ores.join(", ")
    };
    out.push(Line::Text(format!("Недра: {ores}")));
    let firms: Vec<_> = c
        .firms
        .iter()
        .map(|&f| country.firm(f).name.as_str())
        .collect();
    let firms = if firms.is_empty() {
        "нет".into()
    } else {
        firms.join(", ")
    };
    out.push(Line::Note(format!("Фирмы: {firms}")));
    out
}

/// Сколько зданий игрока в каждом городе.
pub fn buildings(country: &Country, game: &Game) -> Vec<usize> {
    let mut out = vec![0; country.cities.len()];
    let company = game.company();
    for b in company.buildings.iter().filter(|b| !b.stored) {
        if let Some(city) = country.city_of(b.plot) {
            out[city.index()] += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_map_zooms_around_the_pointer_and_stays_inside() {
        let mut state = State::default();
        let at = Vec2::new(0.25, 0.75);
        let under = |s: &State| s.corner + at / s.zoom;
        state.zoom_at(2.0, at);
        assert_eq!((state.zoom, under(&state)), (2.0, at));
        state.drag(Vec2::new(-9.0, 9.0));
        assert_eq!(state.corner, Vec2::new(0.5, 0.0));
        state.zoom_at(100.0, at);
        assert_eq!(state.zoom, CLOSEST);
        state.zoom_at(0.0, at);
        assert_eq!((state.zoom, state.corner), (1.0, Vec2::ZERO));
    }
}
