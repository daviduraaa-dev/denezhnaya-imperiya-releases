//! Окно «Города» (`client/CitiesPanel.lua`): справочник по всем городам страны с поиском,
//! отбором и сортировкой, карта страны и карточка города с просмотром и переездом.
//!
//! Здесь только содержимое: обычные функции без Bevy, их проверяют тесты.

use bevy::math::Vec2;
use di_core::{
    City, CityId, Country, Game,
    config::KM_PER_STUD,
    country::{Profile, Tier},
};
use di_lang::{Key, Num, num, pieces, tr};

use super::{Action, Contents, Item, Line, city_of_character};
use crate::lines::money;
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
    const COLUMNS: [(Self, Key); 8] = [
        (Self::Name, Key("Город")),
        (Self::Tier, Key("Размер")),
        (Self::People, Key("Жители")),
        (Self::Profile, Key("Профиль")),
        (Self::Temp, Key("°C")),
        (Self::Prices, Key("Цены")),
        (Self::Land, Key("Земля")),
        (Self::Distance, Key("От вас")),
    ];

    /// Большие числа интереснее сверху, а имена и расстояния — по возрастанию.
    fn starts_down(self) -> bool {
        matches!(self, Self::Tier | Self::People | Self::Temp)
    }
}

/// Ширина столбцов справочника.
const WIDTHS: [f32; 8] = [174., 92., 98., 112., 48., 62., 82., 84.];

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
            && plain(&city.name.to_string()).contains(&plain(self.query.trim()))
    }
}

/// В поиске «ё» — это «е», а буквы с надстрочными знаками — как без них.
pub(super) fn plain(name: &str) -> String {
    let plain = |c| match c {
        'ё' => 'е',
        'á' | 'à' | 'â' | 'ã' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'î' | 'ï' => 'i',
        'ó' | 'ô' | 'õ' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        c => c,
    };
    name.to_lowercase().chars().map(plain).collect()
}

fn following<T: Copy + PartialEq>(all: &[T], now: Option<T>) -> Option<T> {
    let next = now.map_or(0, |now| all.iter().position(|&x| x == now).unwrap_or(0) + 1);
    all.get(next).copied()
}

/// Число с пробелами: `1 234 567`.
fn count(n: f64) -> Num {
    pieces(n)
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
            Sort::Name => plain(&x.name.to_string()).cmp(&plain(&y.name.to_string())),
            Sort::Tier => x.tier.cmp(&y.tier),
            Sort::People => people(a).total_cmp(&people(b)),
            Sort::Profile => x
                .profile
                .def()
                .name
                .to_string()
                .cmp(&y.profile.def().name.to_string()),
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
    let tier = state.tier.map_or(tr!("все##размеры городов"), |t| {
        t.def().name.to_string()
    });
    let profile = state.profile.map_or(tr!("все##профили городов"), |p| {
        p.def().name.to_lowercase()
    });
    let button = |t: String, deed, tone| -> Item { (t, Action::City(deed), tone) };
    let mut out = vec![
        Line::Row(vec![
            button(
                tr!("Справочник"),
                Deed::Map(false),
                Tone::chosen(!state.map),
            ),
            button(
                tr!("Карта страны"),
                Deed::Map(true),
                Tone::chosen(state.map),
            ),
        ]),
        Line::Field {
            label: tr!("Поиск:"),
            field: Field::CitySearch,
            value: state.query.clone(),
            presets: vec![
                button(
                    tr!("Размер: {tier}", tier),
                    Deed::NextTier,
                    Tone::chosen(state.tier.is_some()),
                ),
                button(
                    tr!("Профиль: {profile}", profile),
                    Deed::NextProfile,
                    Tone::chosen(state.profile.is_some()),
                ),
                button(tr!("Сбросить"), Deed::Reset, Tone::Plain),
            ],
        },
    ];
    let found = list(country, game, state);
    if found.is_empty() {
        out.push(Line::Note(tr!(
            "Таких городов нет. Измените поиск или отбор."
        )));
        return out;
    }
    if state.map {
        out.push(Line::Note(tr!("Городов: {count}. Точка тем больше, чем больше жителей. Рамка: красная — выбран, белая — вы здесь, золотая — ваши здания. Колесо — масштаб, левая кнопка — двигать карту.", count = found.len())));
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
            tr!("вы здесь")
        } else {
            tr!("{distance} км", distance = count(km(country, here, id)))
        };
        let cells = vec![
            c.name.to_string(),
            c.tier.def().name.into(),
            count(game.world.cities.get(id).people()).to_string(),
            c.profile.def().name.into(),
            format!("{}", c.climate.temp),
            format!("×{}", num(c.price_index, 2)),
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
            tr!("‹  Назад"),
            Deed::Page((page + pages - 1) % pages),
            Tone::Plain,
        ),
        button(
            tr!(
                "Страница {page} / {pages}  ·  городов {count}  ·  Дальше  ›",
                page = page + 1,
                pages,
                count = found.len()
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
            Line::Sticker(Sticker::City, Box::new(Line::Title(tr!("Город")))),
            Line::Note(tr!("Выберите город в списке или на карте страны.")),
        ];
    };
    let c = country.city(id);
    let live = game.world.cities.get(id);
    let company = game.company();
    let port = if c.port {
        tr!(" · морской порт")
    } else {
        String::new()
    };
    let mut out = vec![
        Line::Sticker(
            Sticker::profile(c.profile),
            Box::new(Line::Title(c.name.clone().to_string())),
        ),
        Line::Text(format!(
            "{} · {}{port}",
            c.tier.def().name,
            c.profile.def().name.to_lowercase()
        )),
        Line::Note(c.desc.clone().to_string()),
    ];
    let own = buildings(country, game)[id.index()];
    let place = if here == id {
        tr!("вы здесь")
    } else {
        tr!(
            "от вас {distance} км",
            distance = count(km(country, here, id))
        )
    };
    out.push(Line::Text(tr!(
        "Ваших зданий: {count} · {place}",
        count = own,
        place
    )));
    out.push(Line::Button(
        tr!("Посмотреть город"),
        Action::City(Deed::View(id)),
        Tone::Go,
    ));
    if here == id {
        out.push(Line::Note(tr!("Откроется карта города, где вы сейчас.")));
    } else {
        out.push(Line::Note(tr!("Откроется карта: можно строить и управлять. Персонаж останется в городе {city}, кнопка «К персонажу» вернёт к нему.", city = &country.city(here).name)));
        out.push(Line::Button(
            tr!("Переехать сюда"),
            Action::City(Deed::Travel(id)),
            Tone::Template,
        ));
        out.push(Line::Note(tr!(
            "Персонаж сразу окажется в этом городе. Переезд бесплатный."
        )));
    }
    out.extend([
        Line::Text(tr!(
            "Жителей: {people} · достаток ×{wealth} · цены ×{prices}",
            people = count(live.people()),
            wealth = num(c.wealth, 2),
            prices = num(c.price_index, 2)
        )),
        Line::Text(tr!(
            "Земля от {price} · {temperature}°C · влажность {humidity}% · плодородие {fertility}",
            price = money(c.land_base),
            temperature = c.climate.temp,
            humidity = c.climate.humidity,
            fertility = c.climate.fertility
        )),
        Line::Text(tr!(
            "Безработица {unemployment}% · средняя зарплата {wage}/мес",
            unemployment = num(live.unemployment * 100.0, 1),
            wage = money(live.wage)
        )),
    ]);
    let skill = match live.qualification {
        q if q >= 55.0 => tr!("быстрее"),
        q if q <= 45.0 => tr!("медленнее"),
        _ => tr!("обычный"),
    };
    let taste = match live.age {
        a if a <= 36.0 => tr!("тянутся охотно"),
        a if a >= 44.0 => tr!("относятся настороженно"),
        _ => tr!("относятся спокойно"),
    };
    out.push(Line::Note(tr!("Средняя квалификация {qualification} — рост навыков у вас {speed}. Средний возраст {age} — к новинкам {attitude}.", qualification = num(live.qualification, 0), speed = skill, age = num(live.age, 1), attitude = taste)));
    let growth = live.birth - live.death + live.migration;
    let year = tr!(
        "За год: рождаемость {birth}% · смертность {death}% · миграция {migration}% · итого {growth}%",
        birth = num(live.birth * 100.0, 2),
        death = num(live.death * 100.0, 2),
        migration = num(live.migration * 100.0, 2).plus(),
        growth = num(growth * 100.0, 2).plus()
    );
    out.push(if growth < 0.0 {
        Line::Bad(year)
    } else {
        Line::Good(year)
    });
    out.push(Line::Note(tr!(
        "Медицина {medicine}/100: государственная {state} · частная {private}",
        medicine = num(live.medicine, 0),
        state = num(live.state_medicine, 0),
        private = num(live.private_medicine, 0)
    )));
    if live.economy < 1.0 {
        out.push(Line::Bad(tr!(
            "После коллапса чёрного рынка: экономика {economy}% от нормы, восстанавливается",
            economy = (live.economy * 100.0).floor()
        )));
    }
    if live.birth_bonus > 0.0 {
        out.push(Line::Good(tr!(
            "Мера правительства: выплаты семьям, рождаемость выше"
        )));
    } else if live.birth_bonus < 0.0 {
        out.push(Line::Bad(tr!(
            "Мера правительства: урезан бюджет роддомов, рождаемость ниже"
        )));
    }
    for campaign in game.world.cities.campaigns_in(id) {
        out.push(super::news::campaign_line(country, game, campaign));
    }
    // о скрытом месторождении карточка молчит, пока его не нашла разведка игрока
    let mut ores: Vec<String> = Vec::new();
    for &d in &c.deposits {
        let deposit = country.deposit(d);
        let name = deposit.resource.def().name.to_string();
        if company.knows(country, d) && !ores.contains(&name) {
            ores.push(name);
        }
    }
    let ores = if ores.is_empty() {
        tr!("не разведаны")
    } else {
        ores.join(", ")
    };
    out.push(Line::Text(tr!("Недра: {ores}", ores)));
    let firms: Vec<_> = c
        .firms
        .iter()
        .map(|&f| country.firm(f).name.to_string())
        .collect();
    let firms = if firms.is_empty() {
        tr!("нет")
    } else {
        firms.join(", ")
    };
    out.push(Line::Note(tr!("Фирмы: {firms}", firms)));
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
