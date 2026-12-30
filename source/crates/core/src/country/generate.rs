//! Генератор городов: добавляет к ручным городам созданные, с недрами и первыми NPC-фирмами.
//!
//! Все города берут числа из одной последовательности [`Random`], а место города зависит от прежних,
//! поэтому список создаётся строго по порядку. Порядок обращений к генератору менять нельзя:
//! сдвинется вся страна.
//!
//! Перевод: все строки этого файла — ключи.

use di_lang::{Key, Phrase, phrase};
use std::collections::HashSet;
use std::f64::consts::TAU;

use super::{
    CITY_COUNT, City, CityClimate, CityId, Deposit, District, Firm, Mountain, Offer, Profile, SEED,
    Shelf, Tier, UNPLACED, Water, length,
};
use crate::buildings::{
    Building::{self, Factory, Farm, Store},
    Zone::{self, *},
};
use crate::noise::noise;
use crate::products::Product::{self, *};
use crate::random::Random;
use crate::rounding::{round1, round2, round1000};

/// Прямоугольник на карте страны.
#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub x1: f64,
    pub x2: f64,
    pub z1: f64,
    pub z2: f64,
}

pub const BOUNDS: Bounds = Bounds {
    x1: -6000.0,
    x2: 6000.0,
    z1: -1500.0,
    z2: 7000.0,
};
/// Минимум между городами на карте страны.
const MIN_DISTANCE: f64 = 420.0;
/// Столько первых созданных городов встают у моря.
const COASTAL_FIRST: usize = 20;

// Без перевода, как и части ниже: из них складывается имя города, другим языкам — латиницей.
#[rustfmt::skip]
const STEMS: [&str; 48] = [
    "берёзов", "соснов", "дубов", "кедров", "лугов", "ключев", "ольхов", "липов", "елов", "рябинов",
    "калинов", "малинов", "озёров", "боров", "яров", "камышов", "медведев", "волков", "орлов", "соколов",
    "журавлёв", "лебедев", "гусев", "зайцев", "вишнёв", "клёнов", "грибов", "родников", "ручьёв", "железнов",
    "светлов", "ясенев", "тополев", "черёмухов", "снегов", "морозов", "громов", "ветров", "солнцев",
    "каменев", "лесков", "полев", "садов", "мостов", "заречнев", "зорин", "красилов", "ковалёв",
];
// без перевода
const SUFFIXES: [&str; 5] = ["ск", "ск", "о", "ка", "ец"];
// без перевода
#[rustfmt::skip]
const PREFIXES: [&str; 10] = ["", "", "", "", "Ново", "Старо", "Верхне", "Нижне", "Красно", "Бело"];

/// Названия районов. Порядок строк — порядок обхода таблицы в Luau: в нём списки перемешиваются.
#[rustfmt::skip]
const DISTRICT_NAMES: [(Zone, &[&str]); 7] = [
    (Coast, &["Пляжи", "Набережная", "Побережье"]),
    (Forest, &["Бор", "Роща", "Тайга", "Лесничество", "Дубрава"]),
    (Suburb, &["Частный сектор", "Слобода", "Дачный", "Посёлок", "Садовый"]),
    (Hills, &["Холмы", "Скалы", "Предгорье", "Рудник", "Утёсы"]),
    (Residential, &["Северный", "Южный", "Заречный", "Солнечный", "Молодёжный", "Парковый", "Восточный", "Западный", "Новый", "Центральный"]),
    (Farmland, &["Поля", "Нива", "Луга", "Агрополе", "Хутора", "Пашни"]),
    (Industrial, &["Промзона", "Заводской", "Индустриальный", "Депо", "Фабричный"]),
];

/// Линия берега на карте страны: южнее неё море.
pub fn coast_z(x: f64) -> f64 {
    -1100.0 + 300.0 * noise(x / 2500.0, 0.5, 7.3)
}

pub(super) fn extend(cities: &mut Vec<City>, deposits: &mut Vec<Deposit>, firms: &mut Vec<Firm>) {
    let mut rng = Random::new(SEED * 7 + 11);
    let mut names: HashSet<String> = cities.iter().map(|c| c.name.ru()).collect();
    let handmade = cities.len();
    while cities.len() < CITY_COUNT {
        let id = CityId(cities.len() as u16);
        let by_sea = cities.len() < handmade + COASTAL_FIRST;
        let (x, z) = free_spot(&mut rng, cities, by_sea);
        let city = new_city(&mut rng, id, x, z, &mut names);
        add_deposits(&mut rng, &city, id, deposits);
        add_firms(&mut rng, &city, id, firms);
        cities.push(city);
    }
}

/// Место не ближе [`MIN_DISTANCE`] к другим городам. Если у моря тесно — в глубине страны.
fn free_spot(rng: &mut Random, cities: &[City], by_sea: bool) -> (f64, f64) {
    for _ in 0..400 {
        let x = rng.range(BOUNDS.x1, BOUNDS.x2);
        let z = if by_sea {
            coast_z(x) + rng.range(150.0, 420.0)
        } else {
            rng.range(BOUNDS.z1, BOUNDS.z2)
        };
        // вычитание тоже в f32, как у Vector3
        let (x32, z32) = (f64::from(x as f32), f64::from(z as f32));
        let far = |c: &City| length(x32 - c.map_x, z32 - c.map_z) >= MIN_DISTANCE;
        if z > coast_z(x) + 120.0 && cities.iter().all(far) {
            return (x.floor(), z.floor());
        }
    }
    assert!(by_sea, "не нашлось места для города");
    free_spot(rng, cities, false)
}

fn new_name(rng: &mut Random, taken: &mut HashSet<String>) -> String {
    for _ in 0..200 {
        let stem = *rng.pick(&STEMS);
        let prefix = *rng.pick(&PREFIXES);
        let mut name = if prefix.is_empty() {
            capitalized(stem)
        } else {
            format!("{prefix}{stem}")
        };
        name.push_str(rng.pick(&SUFFIXES));
        if taken.insert(name.clone()) {
            return name;
        }
    }
    panic!("кончились названия городов");
}

fn capitalized(word: &str) -> String {
    let mut chars = word.chars();
    let first = chars.next().into_iter().flat_map(char::to_uppercase);
    first.chain(chars).collect()
}

fn pick_tier(rng: &mut Random) -> Tier {
    let total: f64 = Tier::ALL.iter().map(|t| t.def().weight).sum();
    let mut roll = rng.number() * total;
    for &tier in Tier::ALL {
        roll -= tier.def().weight;
        if roll <= 0.0 {
            return tier;
        }
    }
    Tier::Metropolis
}

fn new_city(
    rng: &mut Random,
    id: CityId,
    map_x: f64,
    map_z: f64,
    names: &mut HashSet<String>,
) -> City {
    let tier = pick_tier(rng);
    let t = tier.def();
    let size = rng.integer(t.size.0, t.size.1) as u32;
    let half = f64::from(size) * 40.0;
    let name = new_name(rng, names);

    let north = (map_z - BOUNDS.z1) / (BOUNDS.z2 - BOUNDS.z1);
    let mountain = noise(map_x / 2200.0, map_z / 2200.0, 3.1) > 0.22;
    let coastal = map_z < coast_z(map_x) + 450.0;
    let climate = climate_at(map_x, map_z, north, mountain, coastal);
    let CityClimate {
        temp,
        humidity,
        fertility,
    } = climate;

    let profile = if coastal {
        if temp > 15.0 && rng.number() < 0.4 {
            Profile::Resort
        } else {
            Profile::Port
        }
    } else if mountain {
        Profile::Mining
    } else if t.homes >= 3 {
        if rng.number() < 0.55 {
            Profile::Business
        } else {
            Profile::Industrial
        }
    } else if fertility >= 62.0 {
        Profile::Agro
    } else if humidity > 60.0 && temp < 12.0 {
        Profile::Timber
    } else {
        *rng.pick(&[Profile::Agro, Profile::Industrial, Profile::Timber])
    };
    let p = profile.def();

    let wealth = round2(t.wealth + p.wealth + rng.range(-0.08, 0.08));
    let population = round1000(rng.range(t.population.0, t.population.1));
    let price_index = round2(0.75 + 0.25 * wealth + rng.range(-0.03, 0.03));
    let water = new_water(rng, half, coastal);
    let mountains = new_mountains(rng, half, profile, coastal);
    let districts = new_districts(rng, tier, profile, coastal, half);
    let land = 25_000.0 * wealth.powf(1.5) * (population / 1e6).powf(0.35);
    let density = (t.density + rng.range(-0.05, 0.05)).clamp(0.15, 1.0);
    City {
        key: format!("g{}", id.seed()),
        name: Phrase::proper(name),
        desc: phrase!(
            "{profile} {tier}: {about}.##описание города",
            profile = p.name,
            tier = t.name,
            about = p.desc
        ),
        profile,
        tier,
        size,
        map_x,
        map_z,
        population,
        wealth,
        price_index,
        land_base: round1000(land).max(3000.0),
        density,
        climate,
        tastes: p.tastes,
        port: coastal && profile == Profile::Port,
        coastal,
        districts,
        water,
        mountains,
        generated: true,
        ..UNPLACED
    }
}

fn climate_at(x: f64, z: f64, north: f64, mountain: bool, coastal: bool) -> CityClimate {
    let chill = if mountain { 4.0 } else { 0.0 };
    let temp = 22.0 - north * 26.0 + 3.0 * noise(x / 1800.0, z / 1800.0, 5.7) - chill;
    let temp = (temp + 0.5).floor();
    let sea = if coastal { 15.0 } else { 0.0 };
    let humidity = 55.0 + 25.0 * noise(x / 3000.0, z / 3000.0, 11.2) + sea;
    let humidity = humidity.clamp(20.0, 95.0).floor();
    let stones = if mountain { 25.0 } else { 0.0 };
    let fertility = 78.0 - (temp - 15.0).abs() * 2.2 - (humidity - 60.0).abs() * 0.6
        + 10.0 * noise(x / 1500.0, z / 1500.0, 2.4)
        - stones;
    CityClimate {
        temp,
        humidity,
        fertility: fertility.clamp(10.0, 95.0).floor(),
    }
}

/// Море с юга либо река с севера на юг, и иногда озеро.
fn new_water(rng: &mut Random, half: f64, coastal: bool) -> Vec<Water> {
    let mut water = Vec::new();
    if coastal {
        water.push(Water::Rect {
            x1: -half - 800.0,
            z1: (half * 0.62).floor(),
            x2: half + 800.0,
            z2: half + 900.0,
        });
    } else if rng.number() < 0.22 {
        let x = (rng.range(-0.3, 0.3) * half).floor();
        water.push(Water::Rect {
            x1: x - 80.0,
            z1: -half - 800.0,
            x2: x + 80.0,
            z2: half + 800.0,
        });
    }
    if rng.number() < 0.5 {
        let angle = rng.number() * TAU;
        let from_center = half * rng.range(0.5, 0.8);
        let z = angle.sin() * from_center;
        if !(coastal && z > 0.0) {
            water.push(Water::Circle {
                x: (angle.cos() * from_center).floor(),
                z: z.floor(),
                r: f64::from(rng.integer(120, 220)),
            });
        }
    }
    water
}

/// Горы за краем города, с одной стороны.
fn new_mountains(rng: &mut Random, half: f64, profile: Profile, coastal: bool) -> Vec<Mountain> {
    let side = rng.number() * TAU;
    let count = if profile == Profile::Mining {
        4
    } else {
        rng.integer(1, 3)
    };
    let mut mountains = Vec::new();
    for i in 0..count {
        let angle = side + f64::from(i) * 0.6;
        let from_center = half + rng.range(300.0, 520.0);
        let z = angle.sin() * from_center;
        if !(coastal && z > 0.0) {
            mountains.push(Mountain {
                x: (angle.cos() * from_center).floor(),
                z: z.floor(),
                r: f64::from(rng.integer(280, 450)),
            });
        }
    }
    mountains
}

/// Районы: центр и кольцо остальных вокруг. Побережье всегда с юга.
fn new_districts(
    rng: &mut Random,
    tier: Tier,
    profile: Profile,
    coastal: bool,
    half: f64,
) -> Vec<District> {
    let homes = tier.def().homes;
    let industrial = match profile {
        Profile::Industrial | Profile::Mining => 2,
        _ => usize::from(homes >= 2),
    };
    let farmland = match profile {
        Profile::Agro => 3,
        Profile::Mining | Profile::Business => 1,
        _ => 2,
    };
    let hills = if profile == Profile::Mining {
        3
    } else {
        rng.integer(0, 1) as usize
    };
    let mut ring = [
        (Residential, homes),
        (Industrial, industrial),
        (Suburb, if homes >= 3 { 2 } else { 1 }),
        (Farmland, farmland),
        (Forest, if profile == Profile::Timber { 3 } else { 1 }),
        (Hills, hills),
    ]
    .into_iter()
    .flat_map(|(zone, count)| std::iter::repeat_n(zone, count))
    .collect::<Vec<_>>();

    let mut names: [std::iter::Cycle<std::vec::IntoIter<Key>>; Zone::COUNT] =
        std::array::from_fn(|_| Vec::new().into_iter().cycle());
    for (zone, list) in DISTRICT_NAMES {
        let mut list: Vec<_> = list.iter().map(|&name| Key(name)).collect();
        rng.shuffle(&mut list);
        names[zone.index()] = list.into_iter().cycle();
    }
    let mut name = |zone: Zone| names[zone.index()].next().expect("у района есть названия");

    let mut districts = vec![District {
        name: Key("Центр"),
        zone: Center,
        x: 0.0,
        z: 0.0,
        weight: 0.6,
    }];
    if coastal {
        districts.push(District {
            name: name(Coast),
            zone: Coast,
            x: 0.0,
            z: half * 0.72,
            weight: 0.9,
        });
    }
    rng.shuffle(&mut ring);
    // у побережья круг начинается не с юга
    let start = if coastal { 1.0 } else { 0.0 };
    let step = TAU / (ring.len() as f64 + start);
    let offset = rng.number() * TAU;
    for (i, zone) in ring.into_iter().enumerate() {
        let angle = offset + (i as f64 + start * 0.5) * step;
        let from_center = half * ring_radius(zone) * (0.9 + rng.number() * 0.2);
        let x = angle.cos() * from_center;
        let mut z = angle.sin() * from_center;
        if coastal {
            z = z.min(half * 0.45); // не залезать в море
        }
        districts.push(District {
            name: name(zone),
            zone,
            x: x.floor(),
            z: z.floor(),
            weight: if zone == Residential {
                1.0
            } else {
                0.9 + rng.number() * 0.3
            },
        });
    }
    districts
}

/// Как далеко от центра лежит район, в долях половины города: жилые ближе.
const fn ring_radius(zone: Zone) -> f64 {
    match zone {
        Center => 0.0,
        Residential => 0.38,
        Industrial => 0.6,
        Suburb => 0.62,
        Coast => 0.72,
        Farmland => 0.8,
        Forest => 0.82,
        Hills => 0.85,
    }
}

/// Пределы запаса месторождения.
const fn reserve_range(resource: Product) -> (f64, f64) {
    match resource {
        Gold => (5000.0, 15_000.0),
        Iron => (80_000.0, 220_000.0),
        Coal => (80_000.0, 200_000.0),
        CopperOre => (60_000.0, 140_000.0),
        _ => (150_000.0, 400_000.0), // нефть
    }
}

fn add_deposits(rng: &mut Random, city: &City, id: CityId, out: &mut Vec<Deposit>) {
    let half = city.half();
    let (open, hidden) = match city.profile {
        Profile::Mining => (rng.integer(3, 4), 2),
        Profile::Industrial => (rng.integer(1, 2), 1),
        _ => (rng.integer(0, 1), 1),
    };
    let wild = |d: &&District| matches!(d.zone, Hills | Forest);
    let hills: Vec<_> = city.districts.iter().filter(wild).collect();
    for k in 0..open + hidden {
        let resource = *rng.pick(&[Iron, Coal, CopperOre, Gold]);
        let (x, z) = if !hills.is_empty() && rng.number() < 0.75 {
            let d = *rng.pick(&hills);
            let x = d.x + f64::from(rng.integer(-200, 200));
            (x, d.z + f64::from(rng.integer(-200, 200)))
        } else {
            let angle = rng.number() * TAU;
            let from_center = half * rng.range(0.55, 0.9);
            (angle.cos() * from_center, angle.sin() * from_center)
        };
        let inside = |v: f64| v.clamp(-half + 60.0, half - 60.0).floor();
        let range = reserve_range(resource);
        out.push(Deposit {
            key: format!("{}_d{}", city.key, k + 1),
            city: id,
            resource,
            x: inside(x),
            z: inside(z),
            richness: round1(rng.range(0.7, 1.5)),
            reserve: round1000(rng.range(range.0, range.1)),
            hidden: k >= open,
            nearest: true,
            late: false,
        });
    }

    // нефть появилась в игре позже: свой генератор, чтобы не сдвинуть остальное
    let mut rng = Random::new(SEED * 31 + id.seed());
    let chance = match city.profile {
        Profile::Mining => 0.6,
        Profile::Industrial | Profile::Port => 0.35,
        _ => 0.15,
    };
    if rng.number() < chance {
        let angle = rng.number() * TAU;
        let from_center = half * rng.range(0.5, 0.9);
        let range = reserve_range(Crude);
        out.push(Deposit {
            key: format!("{}_oil", city.key),
            city: id,
            resource: Crude,
            x: (angle.cos() * from_center).floor(),
            z: (angle.sin() * from_center).floor(),
            richness: round1(rng.range(0.7, 1.5)),
            reserve: round1000(rng.range(range.0, range.1)),
            hidden: rng.number() < 0.5,
            nearest: true,
            late: true,
        });
    }
}

/// Первые фирмы города: магазин, бутик, производство по профилю, стройбаза.
fn add_firms(rng: &mut Random, city: &City, id: CityId, out: &mut Vec<Firm>) {
    let tier = city.tier.def();
    let name = &city.name;
    let mut firm = |suffix, title, zone, kind, offers, retail| {
        out.push(Firm {
            key: format!("{}_{suffix}", city.key),
            name: phrase!("{title} «{name}»##фирма", title = Key(title), name),
            city: id,
            zone,
            kind,
            offers,
            retail,
        });
    };
    let shelf = |rng: &mut Random, product, base: f64| Shelf {
        product,
        price: round1(base * city.price_index * rng.range(1.0, 1.1)),
        quality: f64::from(rng.integer(35, 55)),
        brand: (f64::from(rng.integer(5, 20)) * tier.scale).floor(),
    };
    let wholesale_index = city.price_index.sqrt();
    let offer = |rng: &mut Random, product, base: f64, per_day: f64| Offer {
        product,
        price: round1(base * rng.range(0.95, 1.15) * wholesale_index),
        quality: f64::from(rng.integer(38, 55)),
        per_day: (per_day * tier.scale).floor(),
    };
    // товары, добавленные в игру позже, генератор не тратят
    let fixed = |product, base: f64, per_day: f64| Offer {
        product,
        price: round1(base * wholesale_index),
        quality: 45.0,
        per_day: (per_day * tier.scale).floor(),
    };
    let zone_or_center = |zone| city.zone_or_center(zone);

    let mut shelves = vec![shelf(rng, Bread, 18.0), shelf(rng, Milk, 6.0)];
    if tier.homes >= 2 {
        shelves.push(shelf(rng, TShirt, 45.0));
    }
    if tier.homes >= 3 {
        shelves.push(shelf(rng, Tools, 55.0));
        shelves.push(shelf(rng, Furniture, 60.0));
    }
    let titles = ["Универсам", "Гастроном", "Магазин", "Супермаркет", "Лавка"];
    let title = *rng.pick(&titles);
    firm("s", title, Center, Store, Vec::new(), shelves);

    let business = city.profile == Profile::Business;
    if business || city.profile == Profile::Resort || tier.homes >= 4 {
        let mut shelves = vec![shelf(rng, Ring, 320.0), shelf(rng, Phone, 260.0)];
        if business {
            shelves.push(shelf(rng, Computer, 700.0));
        }
        let zone = zone_or_center(Residential);
        firm("l", "Бутик", zone, Store, Vec::new(), shelves);
    }

    let mut plant = |title, zone, kind: Building, offers| {
        firm("f", title, zone_or_center(zone), kind, offers, Vec::new());
    };
    match city.profile {
        Profile::Agro => {
            let temp = city.climate.temp;
            let mut offers = vec![offer(rng, Wheat, 4.0, 600.0), offer(rng, Milk, 5.6, 300.0)];
            if temp > 18.0 {
                offers.push(offer(rng, Cotton, 5.0, 300.0));
            }
            if temp > 12.0 {
                offers.push(fixed(Herbs, 6.5, 200.0));
            }
            offers.push(fixed(SugarBeet, 3.3, 500.0));
            offers.push(fixed(Potato, 3.3, 500.0));
            offers.push(fixed(Cattle, 13.0, 150.0));
            if temp > 18.0 {
                offers.push(fixed(Sunflower, 4.4, 400.0));
                offers.push(fixed(Fruit, 5.5, 400.0));
            }
            if temp > 24.0 {
                offers.push(fixed(Coffee, 10.0, 200.0));
            }
            plant("Агрофирма", Farmland, Farm, offers);
        }
        Profile::Industrial => {
            let steel = offer(rng, Steel, 23.0, 150.0);
            let light = if rng.number() < 0.5 { Flour } else { Fabric };
            let offers = vec![
                steel,
                offer(rng, light, 12.0, 250.0),
                fixed(Chemicals, 13.0, 200.0),
                fixed(Sugar, 12.0, 200.0),
                fixed(Plastic, 27.0, 150.0),
            ];
            plant("Завод", Industrial, Factory, offers);
        }
        Profile::Mining => {
            let offers = vec![
                offer(rng, Iron, 6.2, 400.0),
                offer(rng, Coal, 4.4, 400.0),
                offer(rng, CopperOre, 8.5, 200.0),
                fixed(Crude, 11.0, 300.0),
            ];
            plant("Горный комбинат", Industrial, Factory, offers);
        }
        Profile::Timber => {
            let offers = vec![
                offer(rng, Timber, 3.3, 500.0),
                offer(rng, Planks, 8.5, 200.0),
            ];
            plant("Леспромхоз", Industrial, Factory, offers);
        }
        Profile::Port => {
            let offers = vec![
                offer(rng, Cotton, 5.3, 300.0),
                offer(rng, Iron, 6.3, 300.0),
                offer(rng, Gold, 60.0, 30.0),
            ];
            plant("Порт", Industrial, Factory, offers);
        }
        Profile::Business => {
            let offers = vec![
                offer(rng, Silicon, 16.0, 200.0),
                offer(rng, Chip, 105.0, 40.0),
                fixed(Battery, 72.0, 40.0),
            ];
            plant("Технопарк", Industrial, Factory, offers);
        }
        Profile::Resort => {}
    }
    if tier.homes >= 3 {
        let offers = vec![
            offer(rng, Brick, 4.6, 3000.0),
            offer(rng, Cement, 8.0, 1000.0),
            offer(rng, Concrete, 11.5, 1500.0),
            offer(rng, Glass, 7.0, 1000.0),
        ];
        let zone = zone_or_center(Industrial);
        firm("b", "Стройбаза", zone, Factory, offers, Vec::new());
    }
}

impl City {
    /// Район такого вида, а если его в городе нет — центр.
    pub(super) fn zone_or_center(&self, zone: Zone) -> Zone {
        if self.districts.iter().any(|d| d.zone == zone) {
            zone
        } else {
            Center
        }
    }
}
