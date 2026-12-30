//! NPC-магазины и оптовики, чтобы каждый товар продавался и покупался по всей стране.
//! У каждого города свой генератор случайных чисел, поэтому города считаются независимо.
//!
//! Перевод: все строки этого файла — ключи.

use bevy_tasks::{ParallelSlice, TaskPool};
use di_lang::{Key, Phrase, phrase};

use super::{City, CityId, Firm, Offer, Profile, SEED, Shelf};
use crate::buildings::{
    Building::{self, *},
    Zone,
};
use crate::products::Product::{self, *};
use crate::random::Random;
use crate::rounding::{round1, round2};

/// Оптовый товар: базовая цена, партия в день и профили городов, где завод вероятнее.
struct Producer {
    product: Product,
    price: f64,
    per_day: f64,
    homes: &'static [Profile],
}

const fn producer(
    product: Product,
    price: f64,
    per_day: f64,
    homes: &'static [Profile],
) -> Producer {
    Producer {
        product,
        price,
        per_day,
        homes,
    }
}

static PRODUCERS: [Producer; 45] = {
    use Profile::{Agro, Business, Industrial, Mining, Port, Resort, Timber};
    [
        producer(Eggs, 5.0, 600.0, &[Agro]),
        producer(Coffee, 9.5, 200.0, &[Agro, Resort]),
        producer(SunOil, 15.0, 300.0, &[Agro, Industrial]),
        producer(Pasta, 22.0, 300.0, &[Agro, Industrial]),
        producer(Crisps, 11.0, 300.0, &[Agro, Industrial]),
        producer(CoffeePack, 28.0, 150.0, &[Port, Resort]),
        producer(Cheese, 32.0, 150.0, &[Agro]),
        producer(Butter, 24.0, 150.0, &[Agro]),
        producer(Meat, 20.0, 300.0, &[Agro]),
        producer(Sausage, 31.0, 200.0, &[Agro, Industrial]),
        producer(Leather, 17.0, 200.0, &[Agro, Industrial]),
        producer(Candy, 26.0, 200.0, &[Industrial, Business]),
        producer(Juice, 14.0, 300.0, &[Agro, Resort]),
        producer(Soda, 13.0, 400.0, &[Industrial, Resort]),
        producer(TShirt, 42.0, 150.0, &[Industrial, Port]),
        producer(Jeans, 56.0, 100.0, &[Industrial, Port]),
        producer(Shoes, 70.0, 100.0, &[Industrial]),
        producer(Toys, 37.0, 150.0, &[Industrial, Port]),
        producer(Ring, 300.0, 10.0, &[Business, Resort]),
        producer(Furniture, 56.0, 80.0, &[Timber]),
        producer(Tools, 52.0, 100.0, &[Industrial, Mining]),
        producer(Sand, 1.6, 3000.0, &[Port, Resort]),
        producer(Clay, 1.6, 3000.0, &[Industrial, Agro]),
        producer(Limestone, 2.1, 2500.0, &[Mining]),
        producer(Tiles, 5.2, 1500.0, &[Industrial]),
        producer(Copper, 21.0, 200.0, &[Mining, Industrial]),
        producer(Wafer, 29.0, 100.0, &[Business]),
        producer(Phone, 245.0, 30.0, &[Business]),
        producer(Computer, 660.0, 12.0, &[Business]),
        producer(Drugs, 38.0, 200.0, &[Business, Industrial]),
        producer(MedEquip, 400.0, 10.0, &[Business]),
        producer(Tv, 450.0, 15.0, &[Business, Industrial]),
        producer(Laptop, 900.0, 10.0, &[Business]),
        producer(Console, 400.0, 15.0, &[Business]),
        producer(Appliance, 530.0, 15.0, &[Industrial]),
        producer(Fuel, 19.0, 600.0, &[Port, Mining, Industrial]),
        producer(Rubber, 17.0, 200.0, &[Industrial]),
        producer(Tires, 43.0, 120.0, &[Industrial]),
        producer(Engine, 250.0, 20.0, &[Industrial]),
        producer(Car, 2300.0, 3.0, &[Industrial]),
        producer(Van, 3050.0, 2.0, &[Industrial]),
        producer(Truck, 5000.0, 1.0, &[Industrial]),
        producer(Bread, 15.0, 300.0, &[Agro, Industrial]),
        producer(Sunflower, 4.4, 400.0, &[Agro]),
        producer(Fruit, 5.5, 400.0, &[Agro, Resort]),
    ]
};

/// В каком здании NPC делает товар.
const fn plant_of(product: Product) -> Building {
    match product {
        Eggs | Coffee | Sunflower | Fruit => Farm,
        Sand | Clay | Limestone => Quarry,
        Fuel => Petrochem,
        _ => Factory,
    }
}

/// Вид NPC-магазина: здание, название, с какого населения открывается, товары с базовыми ценами.
struct Chain {
    kind: Building,
    title: &'static str,
    population: f64,
    goods: &'static [(Product, f64)],
}

const fn chain(
    kind: Building,
    title: &'static str,
    population: f64,
    goods: &'static [(Product, f64)],
) -> Chain {
    Chain {
        kind,
        title,
        population,
        goods,
    }
}

#[rustfmt::skip]
static CHAINS: [Chain; 8] = [
    chain(Store, "Продукты", 0.0, &[(Eggs, 5.0), (Pasta, 24.0), (SunOil, 16.0), (Crisps, 12.0), (CoffeePack, 30.0), (Juice, 15.0), (Soda, 14.0)]),
    chain(Store, "Мясо и молоко", 0.0, &[(Cheese, 35.0), (Butter, 26.0), (Meat, 22.0), (Sausage, 34.0), (Candy, 28.0)]),
    chain(Pharmacy, "Аптека", 0.0, &[(Drugs, 40.0)]),
    chain(GasStation, "АЗС", 0.0, &[(Fuel, 20.0)]),
    chain(Store, "Одежда и обувь", 60_000.0, &[(Jeans, 60.0), (Shoes, 75.0), (TShirt, 45.0)]),
    chain(Store, "Игрушки", 60_000.0, &[(Toys, 40.0)]),
    chain(Store, "Техника", 150_000.0, &[(Tv, 480.0), (Laptop, 950.0), (Console, 420.0), (Appliance, 560.0)]),
    chain(CarShop, "Автосалон", 250_000.0, &[(Car, 2400.0), (Van, 3200.0), (Truck, 5200.0)]),
];

// Без перевода: имена марок, другим языкам — латиницей.
#[rustfmt::skip]
const BRANDS: [&str; 12] = ["Мир", "Сфера", "Вектор", "Радуга", "Орбита", "Квадрат", "Простор", "Восход", "Метро", "Глобус", "Магнит", "Пульс"];

/// Не больше стольких товаров на одно предприятие, остальное — второй корпус.
const GOODS_PER_PLANT: usize = 4;
/// Каждый товар есть хотя бы у стольких оптовиков страны.
const MIN_WHOLESALERS: usize = 4;
/// Городов в одной задаче: на город уходят микросекунды.
const CITIES_PER_TASK: usize = 25;

pub(super) fn fill(pool: &TaskPool, cities: &[City], firms: &mut Vec<Firm>) {
    let parts = cities.par_chunk_map(pool, CITIES_PER_TASK, |chunk, part| {
        let first = chunk * CITIES_PER_TASK;
        let ids = (first as u16..).map(CityId);
        let mut out = Vec::new();
        for (id, city) in ids.zip(part) {
            fill_city(id, city, &mut out);
        }
        out
    });
    firms.extend(parts.into_iter().flatten());
    add_missing(cities, firms);
}

fn fill_city(id: CityId, city: &City, out: &mut Vec<Firm>) {
    let mut rng = Random::new(SEED + 7000 + id.seed());
    let scale = (city.population / 300_000.0).sqrt().clamp(0.4, 2.2);
    let price_index = city.price_index;

    for (i, chain) in CHAINS.iter().enumerate() {
        if city.population < chain.population {
            continue;
        }
        let shelf = |&(product, base): &(Product, f64)| Shelf {
            product,
            price: round1(base * price_index * rng.range(1.0, 1.12)),
            quality: f64::from(rng.integer(35, 55)),
            brand: (f64::from(rng.integer(5, 20)) * scale).floor(),
        };
        let retail = chain.goods.iter().map(shelf).collect();
        out.push(Firm {
            key: format!("x{}_s{}", id.seed(), i + 1),
            name: phrase!(
                "{title} «{name}»##фирма",
                title = Key(chain.title),
                name = Phrase::proper(*rng.pick(&BRANDS))
            ),
            city: id,
            zone: match chain.kind {
                GasStation | CarShop => city.zone_or_center(Zone::Residential),
                _ => Zone::Center,
            },
            kind: chain.kind,
            offers: Vec::new(),
            retail,
        });
    }

    // оптовые склады: товары профиля города и случайные другие
    let stray = if city.population >= 200_000.0 {
        0.12
    } else {
        0.04
    };
    let mut plants: Vec<(Building, Vec<Offer>)> = Vec::new();
    for p in &PRODUCERS {
        let home = p.homes.contains(&city.profile);
        if rng.number() >= if home { 0.75 } else { stray } {
            continue;
        }
        let price = p.price * rng.range(0.95, 1.15) * price_index.sqrt();
        let offer = Offer {
            product: p.product,
            price: round2(price),
            quality: f64::from(rng.integer(38, 55)),
            per_day: (p.per_day * scale).floor().max(1.0),
        };
        let kind = plant_of(p.product);
        match plants.iter_mut().find(|(k, _)| *k == kind) {
            Some((_, offers)) => offers.push(offer),
            None => plants.push((kind, vec![offer])),
        }
    }
    sort_as_luau(&mut plants);
    let mut number = 0;
    for (kind, offers) in plants {
        let zone = city.zone_or_center(match kind {
            Farm => Zone::Farmland,
            Quarry => Zone::Hills,
            _ => Zone::Industrial,
        });
        for part in offers.chunks(GOODS_PER_PLANT) {
            number += 1;
            out.push(Firm {
                key: format!("x{}_w{number}", id.seed()),
                name: phrase!(
                    "Оптовый склад «{name}»",
                    name = Phrase::proper(*rng.pick(&BRANDS))
                ),
                city: id,
                zone,
                kind,
                offers: part.to_vec(),
                retail: Vec::new(),
            });
        }
    }
}

/// Порядок обхода таблицы `plants` в Luau: от него зависят названия и клетки складов.
/// Он снят в Studio для всех порядков вставки: таблица из двух ключей — две ячейки,
/// из трёх и четырёх — четыре, и там порядок уже не зависит от вставки.
fn sort_as_luau(plants: &mut [(Building, Vec<Offer>)]) {
    let cell = |kind: Building| usize::from(matches!(kind, Farm | Quarry));
    if let [(first, _), (second, _)] = plants {
        let (a, b) = (cell(*first), cell(*second));
        // при совпадении ячейки второй ключ уходит в свободную: после нулевой, но перед первой
        if a > b || (a == 1 && b == 1) {
            plants.swap(0, 1);
        }
    } else {
        let order = [Factory, Quarry, Petrochem, Farm];
        plants.sort_by_key(|(kind, _)| order.iter().position(|k| k == kind));
    }
}

/// Товарам, которых мало у оптовиков, добавить заводы в самых больших городах нужного профиля.
fn add_missing(cities: &[City], firms: &mut Vec<Firm>) {
    let mut count = [0; Product::COUNT];
    for offer in firms.iter().flat_map(|f| &f.offers) {
        count[offer.product.index()] += 1;
    }
    let mut by_population: Vec<_> = (0..).map(CityId).zip(cities).collect();
    by_population.sort_by(|(_, a), (_, b)| b.population.total_cmp(&a.population));
    for p in &PRODUCERS {
        let need = MIN_WHOLESALERS.saturating_sub(count[p.product.index()]);
        let home = by_population
            .iter()
            .filter(|(_, c)| p.homes.contains(&c.profile));
        firms.extend(home.take(need).map(|&(id, city)| Firm {
            key: format!("x{}_e{}", id.seed(), p.product.key()),
            name: phrase!("Завод «{name}»", name = &city.name),
            city: id,
            zone: Zone::Industrial,
            kind: plant_of(p.product),
            offers: vec![Offer {
                product: p.product,
                price: round2(p.price * 1.05),
                quality: 45.0,
                per_day: p.per_day,
            }],
            retail: Vec::new(),
        }));
    }
}
