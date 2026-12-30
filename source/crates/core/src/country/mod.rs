//! Страна: 200 городов с районами, водой, недрами, климатом, застройкой и NPC-фирмами.
//!
//! Карта неизменна и одинакова в каждой игре; живое состояние (население, цены) хранит экономика.
//! Список городов готов сразу, клетки города создаются при первом обращении из любого потока
//! ([`Country::plots`]) или заранее в задачах ([`Country::prepare`]): итог один и тот же.
//!
//! Координаты города — стады от его центра: x на восток, z на юг. Клетки идут рядами с севера,
//! внутри ряда с запада. На карте страны наоборот: z растёт на север, море на юге.

mod firms;
mod generate;
mod handmade;
mod hauliers;
mod plots;
mod roads;

use di_lang::{Key, Phrase};
use std::sync::OnceLock;

use bevy_tasks::{ParallelSlice, TaskPool};

use crate::buildings::{Building, Zone};
use crate::products::Product;

pub use generate::{BOUNDS, coast_z};
pub use hauliers::{CityHaulier, Fare, Haulier, HaulierId};
pub use plots::{CityPlots, Plot};
pub use roads::{Axis, Highway, Highways};

/// Зерно мира: от него зависят все города и клетки.
pub const SEED: i64 = 1990;
pub const CITY_COUNT: usize = 200;
/// Шаг сетки, стады.
pub const CELL: f64 = 80.0;
/// Застраиваемая часть клетки, остальное — улица.
pub const LOT: f64 = 64.0;
/// Расстояние между местами городов в 3D-мире.
pub const CITY_SPACING: f64 = 6000.0;
/// Рельеф за краем города, чтобы не было видно края мира.
pub const MARGIN: f64 = 700.0;

/// Места городов в 3D-мире — сетка `GRID_COLS × GRID_ROWS`, ближние к середине отданы первым городам.
const GRID_COLS: usize = 15;
const GRID_ROWS: usize = CITY_COUNT.div_ceil(GRID_COLS);

macro_rules! id {
    ($(#[$meta:meta])* $name:ident($int:ty)) => {
        $(#[$meta])*
        #[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(pub $int);

        impl $name {
            pub const fn index(self) -> usize {
                self.0 as usize
            }
        }
    };
}

id! {
    /// Номер города с нуля.
    CityId(u16)
}
id! {
    /// Сквозной номер клетки страны с нуля; у города номера идут подряд.
    PlotId(u32)
}
id! {
    /// Номер месторождения с нуля.
    DepositId(u16)
}
id! {
    /// Номер NPC-фирмы с нуля.
    FirmId(u16)
}

impl CityId {
    /// Номер с единицы: от него в исходной игре посеяны генераторы города.
    pub(crate) fn seed(self) -> i64 {
        i64::from(self.0) + 1
    }
}

#[derive(Debug)]
pub struct TierDef {
    pub name: Key,
    /// Доля среди созданных городов.
    weight: f64,
    size: (i32, i32),
    population: (f64, f64),
    wealth: f64,
    density: f64,
    /// Размах NPC-фирм.
    scale: f64,
    /// Жилых районов.
    homes: usize,
}

keyed_table! {
    /// Размер города. Сравнение `<` — старшинство.
    pub enum Tier: TierDef {
        Town = "town" => TierDef { name: Key("посёлок"), weight: 0.48, size: (20, 26), population: (15_000.0, 60_000.0), wealth: 0.72, density: 0.25, scale: 0.5, homes: 1 },
        City = "city" => TierDef { name: Key("город"), weight: 0.32, size: (28, 34), population: (60_000.0, 200_000.0), wealth: 0.85, density: 0.45, scale: 1.0, homes: 2 },
        BigCity = "bigcity" => TierDef { name: Key("крупный город"), weight: 0.15, size: (36, 42), population: (200_000.0, 550_000.0), wealth: 1.0, density: 0.65, scale: 1.5, homes: 3 },
        Metropolis = "metropolis" => TierDef { name: Key("мегаполис"), weight: 0.05, size: (44, 50), population: (550_000.0, 1_400_000.0), wealth: 1.25, density: 0.9, scale: 2.0, homes: 4 },
    }
}

/// Во сколько раз спрос города на товар выше обычного; остальные товары — 1.
pub type Tastes = &'static [(Product, f64)];

#[derive(Debug)]
pub struct ProfileDef {
    pub name: Key,
    pub desc: Key,
    /// Поправка достатка.
    wealth: f64,
    tastes: Tastes,
}

keyed_table! {
    /// Чем живёт город.
    pub enum Profile: ProfileDef {
        Agro = "agro" => ProfileDef { name: Key("Аграрный"), desc: Key("плодородные поля и фермы"), wealth: -0.1, tastes: &[(Product::Tools, 1.2)] },
        Industrial = "industrial" => ProfileDef { name: Key("Промышленный"), desc: Key("заводы и дешёвая промзона"), wealth: 0.0, tastes: &[(Product::Tools, 1.3), (Product::TShirt, 1.1)] },
        Mining = "mining" => ProfileDef { name: Key("Шахтёрский"), desc: Key("горы и богатые недра"), wealth: -0.05, tastes: &[(Product::Tools, 1.4)] },
        Timber = "timber" => ProfileDef { name: Key("Лесной"), desc: Key("леса и лесопилки"), wealth: -0.08, tastes: &[(Product::Furniture, 1.3)] },
        Port = "port" => ProfileDef { name: Key("Портовый"), desc: Key("морской порт, дешёвый импорт"), wealth: 0.05, tastes: &[(Product::Furniture, 1.1)] },
        Resort = "resort" => ProfileDef { name: Key("Курортный"), desc: Key("тёплое море и туристы"), wealth: 0.15, tastes: &[(Product::Ring, 1.4), (Product::TShirt, 1.3)] },
        Business = "business" => ProfileDef { name: Key("Деловой"), desc: Key("офисы и богатые жители"), wealth: 0.25, tastes: &[(Product::Computer, 1.4), (Product::Phone, 1.3)] },
    }
}

#[derive(Debug)]
pub struct DecorDef {
    pub name: Key,
    /// Цена клетки = земля × `land` + `add`: выкуп и снос.
    pub land: f64,
    pub add: f64,
}

keyed_table! {
    /// Застройка клетки. Строить можно и поверх — дороже.
    pub enum Decor: DecorDef {
        Tower = "tower" => DecorDef { name: Key("Многоэтажка"), land: 2.5, add: 60_000.0 },
        Midrise = "midrise" => DecorDef { name: Key("Жилой дом"), land: 2.0, add: 30_000.0 },
        Houses = "houses" => DecorDef { name: Key("Частные дома"), land: 1.6, add: 15_000.0 },
        Warehouse = "warehouse" => DecorDef { name: Key("Склады"), land: 1.3, add: 10_000.0 },
        Park = "park" => DecorDef { name: Key("Сквер"), land: 1.2, add: 5000.0 },
        Barn = "barn" => DecorDef { name: Key("Хутор"), land: 1.3, add: 5000.0 },
        Trees = "trees" => DecorDef { name: Key("Лес"), land: 1.0, add: 0.0 },
        Rocks = "rocks" => DecorDef { name: Key("Скалы"), land: 1.0, add: 0.0 },
    }
}

/// Район города.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct District {
    pub name: Key,
    pub zone: Zone,
    /// Центр района.
    pub x: f64,
    pub z: f64,
    /// Чем больше, тем шире район.
    pub weight: f64,
}

/// Водоём. Море и река — прямоугольники, они уходят за край города.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Water {
    Circle { x: f64, z: f64, r: f64 },
    Rect { x1: f64, z1: f64, x2: f64, z2: f64 },
}

impl Water {
    pub fn contains(&self, x: f64, z: f64) -> bool {
        match *self {
            Self::Circle { x: cx, z: cz, r } => (x - cx) * (x - cx) + (z - cz) * (z - cz) <= r * r,
            Self::Rect { x1, z1, x2, z2 } => x >= x1 && x <= x2 && z >= z1 && z <= z2,
        }
    }
}

/// Гора за краем города: шар радиуса `r`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mountain {
    pub x: f64,
    pub z: f64,
    pub r: f64,
}

/// Средний климат города.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CityClimate {
    /// °C.
    pub temp: f64,
    /// %.
    pub humidity: f64,
    /// `0..=100`.
    pub fertility: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct City {
    /// Постоянное имя: сохранения и эталоны.
    pub key: String,
    pub name: Phrase,
    pub desc: Phrase,
    pub profile: Profile,
    pub tier: Tier,
    /// Клеток по стороне.
    pub size: u32,
    /// Место на карте страны: от него считаются перевозки.
    pub map_x: f64,
    pub map_z: f64,
    /// Население на старте игры.
    pub population: f64,
    /// Достаток: 1 — средний.
    pub wealth: f64,
    pub price_index: f64,
    /// Обычная цена земли.
    pub land_base: f64,
    /// Плотность застройки `0..=1`.
    pub density: f64,
    pub climate: CityClimate,
    pub tastes: Tastes,
    /// Морской порт: через него идёт импорт.
    pub port: bool,
    pub coastal: bool,
    /// Первый район — центр города.
    pub districts: Vec<District>,
    pub water: Vec<Water>,
    pub mountains: Vec<Mountain>,
    /// Создан генератором, а не вручную.
    pub generated: bool,

    /// Центр города в 3D-мире.
    pub origin_x: f64,
    pub origin_z: f64,
    pub first_plot: PlotId,
    /// Месторождения и фирмы города по возрастанию номеров.
    pub deposits: Vec<DepositId>,
    pub firms: Vec<FirmId>,
    /// Карго-компании города; первая — обычная, она есть всегда.
    pub hauliers: Vec<CityHaulier>,
}

/// Заготовка города: место в мире и списки заполняет [`Country::new`].
const UNPLACED: City = City {
    key: String::new(),
    name: Phrase::EMPTY,
    desc: Phrase::EMPTY,
    profile: Profile::Agro,
    tier: Tier::Town,
    size: 0,
    map_x: 0.0,
    map_z: 0.0,
    population: 0.0,
    wealth: 1.0,
    price_index: 1.0,
    land_base: 0.0,
    density: 0.0,
    climate: CityClimate {
        temp: 0.0,
        humidity: 0.0,
        fertility: 0.0,
    },
    tastes: &[],
    port: false,
    coastal: false,
    districts: Vec::new(),
    water: Vec::new(),
    mountains: Vec::new(),
    generated: false,
    origin_x: 0.0,
    origin_z: 0.0,
    first_plot: PlotId(0),
    deposits: Vec::new(),
    firms: Vec::new(),
    hauliers: Vec::new(),
};

impl City {
    /// Половина стороны города.
    pub fn half(&self) -> f64 {
        f64::from(self.size) * CELL / 2.0
    }

    pub const fn plot_count(&self) -> u32 {
        self.size * self.size
    }

    /// Клетка в столбце `col` и ряду `row`, оба `0..size`.
    pub fn plot_at(&self, col: u32, row: u32) -> PlotId {
        debug_assert!(col < self.size && row < self.size);
        PlotId(self.first_plot.0 + row * self.size + col)
    }

    /// Столбец и ряд клетки этого города.
    pub const fn col_row(&self, plot: PlotId) -> (u32, u32) {
        let i = plot.0 - self.first_plot.0;
        (i % self.size, i / self.size)
    }

    /// Центр клетки в координатах города.
    pub fn plot_center(&self, plot: PlotId) -> (f64, f64) {
        let (col, row) = self.col_row(plot);
        let at = |i: u32| (f64::from(i) + 0.5) * CELL - self.half();
        (at(col), at(row))
    }

    /// Клетка, в которой лежит точка города.
    pub fn plot_under(&self, x: f64, z: f64) -> Option<PlotId> {
        let half = self.half();
        if x.abs() < half && z.abs() < half {
            let cell = |v: f64| ((v + half) / CELL).floor() as u32;
            Some(self.plot_at(cell(x), cell(z)))
        } else {
            None
        }
    }

    /// Клетки города не дальше `radius` по каждой оси, без самой клетки.
    pub fn neighbors(&self, plot: PlotId, radius: u32) -> impl Iterator<Item = PlotId> + use<'_> {
        let (col, row) = self.col_row(plot);
        let span = move |i: u32| i.saturating_sub(radius)..=(i + radius).min(self.size - 1);
        span(row)
            .flat_map(move |row| span(col).map(move |col| self.plot_at(col, row)))
            .filter(move |&near| near != plot)
    }

    fn distance(&self, other: &Self) -> f64 {
        length(self.map_x - other.map_x, self.map_z - other.map_z)
    }

    /// Дневной спрос города на товар. `economy` меньше 1 — город после коллапса чёрного рынка.
    pub fn demand(&self, product: Product, population: f64, economy: f64) -> f64 {
        let def = product.def();
        let taste = self.tastes.iter().find(|(p, _)| *p == product);
        population
            * def.demand
            * (1.0 + def.luxury * (self.wealth - 1.0))
            * taste.map_or(1.0, |(_, mul)| *mul)
            * economy
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Deposit {
    pub key: String,
    pub city: CityId,
    pub resource: Product,
    /// Множитель добычи.
    pub richness: f64,
    pub reserve: f64,
    /// Найти можно только разведкой.
    pub hidden: bool,
    /// Где искать клетку; где она на самом деле — [`Country::deposit_plot`].
    x: f64,
    z: f64,
    /// Если клетка занята, взять ближайшую.
    nearest: bool,
    /// Получает клетку после фирм.
    late: bool,
}

/// Товар, который фирма продаёт оптом. Цена — на старте игры.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Offer {
    pub product: Product,
    pub price: f64,
    pub quality: f64,
    pub per_day: f64,
}

/// Товар на полке NPC-магазина. Цена — на старте игры.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shelf {
    pub product: Product,
    pub price: f64,
    pub quality: f64,
    pub brand: f64,
}

/// NPC-фирма: либо продаёт оптом, либо держит магазин.
#[derive(Clone, Debug, PartialEq)]
pub struct Firm {
    pub key: String,
    pub name: Phrase,
    pub city: CityId,
    /// В каком районе фирма ищет клетку.
    pub zone: Zone,
    /// Вид здания.
    pub kind: Building,
    pub offers: Vec<Offer>,
    pub retail: Vec<Shelf>,
}

impl Firm {
    pub fn offer(&self, product: Product) -> Option<&Offer> {
        self.offers.iter().find(|o| o.product == product)
    }
}

#[derive(Debug)]
pub struct Country {
    pub cities: Vec<City>,
    pub deposits: Vec<Deposit>,
    pub firms: Vec<Firm>,
    /// Клетки городов: появляются при первом обращении.
    plots: Vec<OnceLock<CityPlots>>,
    /// Какой город стоит на месте `ряд × GRID_COLS + столбец` в 3D-мире.
    slots: [Option<CityId>; GRID_COLS * GRID_ROWS],
    /// Ближайший морской порт каждого города: импорт спрашивает его тысячи раз в день.
    nearest_ports: Vec<CityId>,
}

impl Country {
    /// Города, недра и фирмы. Клетки здесь не создаются.
    pub fn new(pool: &TaskPool) -> Self {
        let mut cities = handmade::cities();
        let mut deposits = handmade::deposits();
        let mut firms = handmade::firms();
        generate::extend(&mut cities, &mut deposits, &mut firms);
        firms::fill(pool, &cities, &mut firms);

        let mut slots = [None; GRID_COLS * GRID_ROWS];
        let mut next = 0;
        for ((id, city), (col, row)) in (0..).map(CityId).zip(&mut cities).zip(world_places()) {
            city.hauliers = hauliers::of_city(id, city);
            (city.origin_x, city.origin_z) = place_origin(col, row);
            city.first_plot = PlotId(next);
            next += city.plot_count();
            slots[row * GRID_COLS + col] = Some(id);
        }
        for (id, deposit) in (0..).map(DepositId).zip(&deposits) {
            cities[deposit.city.index()].deposits.push(id);
        }
        for (id, firm) in (0..).map(FirmId).zip(&firms) {
            cities[firm.city.index()].firms.push(id);
        }
        Self {
            nearest_ports: nearest_ports(&cities),
            plots: cities.iter().map(|_| OnceLock::new()).collect(),
            cities,
            deposits,
            firms,
            slots,
        }
    }

    pub fn city(&self, id: CityId) -> &City {
        &self.cities[id.index()]
    }

    pub fn city_ids(&self) -> impl Iterator<Item = CityId> + use<> {
        (0..self.cities.len() as u16).map(CityId)
    }

    pub fn deposit(&self, id: DepositId) -> &Deposit {
        &self.deposits[id.index()]
    }

    pub fn firm(&self, id: FirmId) -> &Firm {
        &self.firms[id.index()]
    }

    /// Клеток во всей стране.
    pub fn plot_count(&self) -> u32 {
        let last = self.cities.last();
        last.map_or(0, |c| c.first_plot.0 + c.plot_count())
    }

    /// Клетки города. Первый вызов создаёт их, остальные потоки ждут готовых.
    pub fn plots(&self, city: CityId) -> &CityPlots {
        self.plots[city.index()].get_or_init(|| CityPlots::new(self, city))
    }

    /// Создать клетки городов заранее, по задаче на город.
    pub fn prepare(&self, pool: &TaskPool, cities: &[CityId]) {
        cities.par_chunk_map(pool, 1, |_, city| {
            self.plots(city[0]);
        });
    }

    /// Город клетки; `None` — такой клетки нет.
    pub fn city_of(&self, plot: PlotId) -> Option<CityId> {
        let next = self.cities.partition_point(|c| c.first_plot <= plot);
        (plot.0 < self.plot_count()).then(|| CityId(next as u16 - 1))
    }

    /// Клетка вместе с её городом; `None` — такой клетки нет.
    pub fn site(&self, plot: PlotId) -> Option<Site<'_>> {
        let city_id = self.city_of(plot)?;
        let city = self.city(city_id);
        let plots = self.plots(city_id);
        Some(Site {
            id: plot,
            city_id,
            city,
            plots,
            plot: &plots[plot.index() - city.first_plot.index()],
        })
    }

    /// Клетка месторождения; `None` — позднему месторождению не нашлось места.
    pub fn deposit_plot(&self, id: DepositId) -> Option<PlotId> {
        let city = self.deposit(id).city;
        let i = self.city(city).deposits.binary_search(&id).ok()?;
        self.plots(city).deposits[i]
    }

    pub fn firm_plot(&self, id: FirmId) -> PlotId {
        let city = self.firm(id).city;
        let found = self.city(city).firms.binary_search(&id);
        self.plots(city).firms[found.expect("фирма есть в списке своего города")]
    }

    /// Расстояние между городами на карте страны.
    pub fn distance(&self, a: CityId, b: CityId) -> f64 {
        self.city(a).distance(self.city(b))
    }

    /// Ближайший к городу морской порт.
    pub fn nearest_port(&self, to: CityId) -> CityId {
        self.nearest_ports[to.index()]
    }

    /// Город, в котором или не дальше [`MARGIN`] от которого лежит точка 3D-мира.
    pub fn city_at(&self, x: f64, z: f64) -> Option<CityId> {
        self.city_near(x, z, MARGIN)
    }

    /// Клетка под точкой 3D-мира.
    pub fn plot_at(&self, x: f64, z: f64) -> Option<PlotId> {
        let city = self.city(self.city_near(x, z, 0.0)?);
        city.plot_under(x - city.origin_x, z - city.origin_z)
    }

    fn city_near(&self, x: f64, z: f64, extra: f64) -> Option<CityId> {
        let slot = |v: f64, count: usize| {
            let i = (v / CITY_SPACING + count as f64 / 2.0).floor();
            (i >= 0.0 && i < count as f64).then_some(i as usize)
        };
        let id = self.slots[slot(z, GRID_ROWS)? * GRID_COLS + slot(x, GRID_COLS)?]?;
        let city = self.city(id);
        let reach = city.half() + extra;
        let near = (x - city.origin_x).abs() < reach && (z - city.origin_z).abs() < reach;
        near.then_some(id)
    }
}

/// Клетка и всё, что нужно правилам вокруг неё.
#[derive(Clone, Copy, Debug)]
pub struct Site<'a> {
    pub id: PlotId,
    pub city_id: CityId,
    pub city: &'a City,
    pub plots: &'a CityPlots,
    pub plot: &'a Plot,
}

impl<'a> Site<'a> {
    pub fn district(&self) -> &'a District {
        &self.city.districts[usize::from(self.plot.district)]
    }

    /// Соседние клетки не дальше `radius`.
    pub fn neighbors(&self, radius: u32) -> impl Iterator<Item = &'a Plot> + use<'a> {
        let (first, plots) = (self.city.first_plot.index(), self.plots);
        let near = self.city.neighbors(self.id, radius);
        near.map(move |id| &plots[id.index() - first])
    }
}

fn nearest_ports(cities: &[City]) -> Vec<CityId> {
    let ports = (0..).map(CityId).zip(cities).filter(|(_, city)| city.port);
    let ports: Vec<_> = ports.collect();
    let nearest = |to: &City| {
        let ports = ports.iter();
        let nearest = ports.min_by(|(_, a), (_, b)| a.distance(to).total_cmp(&b.distance(to)));
        nearest.map_or(CityId(0), |(id, _)| *id)
    };
    cities.iter().map(nearest).collect()
}

/// Места городов в сетке мира (столбец, ряд): от середины к краям.
fn world_places() -> Vec<(usize, usize)> {
    let mut places: Vec<_> = (0..GRID_ROWS)
        .flat_map(|row| (0..GRID_COLS).map(move |col| (col, row)))
        .collect();
    // удвоенные отклонения от середины сетки — целые
    let off = |i: usize, count: usize| (2 * i).abs_diff(count - 1).pow(2);
    places.sort_by_key(|&(col, row)| (off(col, GRID_COLS) + off(row, GRID_ROWS), row, col));
    places
}

fn place_origin(col: usize, row: usize) -> (f64, f64) {
    let at = |i: usize, count: usize| (i as f64 - (count - 1) as f64 / 2.0) * CITY_SPACING;
    (at(col, GRID_COLS), at(row, GRID_ROWS))
}

/// `Vector3.Magnitude`: Roblox считает в `f32`, и от этого зависит выбор ближайшей клетки.
fn length(dx: f64, dz: f64) -> f64 {
    let (dx, dz) = (dx as f32, dz as f32);
    f64::from((dx * dx + dz * dz).sqrt())
}
