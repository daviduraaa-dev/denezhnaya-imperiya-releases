//! Четыре города, составленные вручную, с их месторождениями и NPC-фирмами.
//!
//! Перевод: все строки этого файла — ключи.

use super::{
    City, CityClimate, CityId, Deposit, District, Firm, Mountain, Offer, Profile, Shelf, Tier,
    UNPLACED, Water,
};
use crate::buildings::{
    Building::{self, Factory, Farm, Store},
    Zone,
};
use crate::products::Product::{self, *};
use di_lang::{Key, Phrase, phrase};

const fn district(name: &'static str, zone: Zone, x: f64, z: f64, weight: f64) -> District {
    District {
        name: Key(name),
        zone,
        x,
        z,
        weight,
    }
}

/// Номер города в этих таблицах — с единицы, как в исходных данных.
const fn city_no(number: u16) -> CityId {
    CityId(number - 1)
}

#[expect(clippy::too_many_arguments, reason = "строка таблицы")]
fn deposit(
    key: &str,
    city: u16,
    resource: Product,
    x: f64,
    z: f64,
    richness: f64,
    reserve: f64,
    hidden: bool,
    late: bool,
) -> Deposit {
    Deposit {
        key: key.into(),
        city: city_no(city),
        resource,
        x,
        z,
        richness,
        reserve,
        hidden,
        nearest: late,
        late,
    }
}

/// Магазин. Полка: товар, цена, качество, бренд.
fn retail(
    key: &str,
    name: &'static str,
    city: u16,
    zone: Zone,
    kind: Building,
    goods: &[(Product, f64, f64, f64)],
) -> Firm {
    let shelf = |&(product, price, quality, brand): &_| Shelf {
        product,
        price,
        quality,
        brand,
    };
    Firm {
        key: key.into(),
        name: Phrase::proper(name),
        city: city_no(city),
        zone,
        kind,
        offers: Vec::new(),
        retail: goods.iter().map(shelf).collect(),
    }
}

/// Оптовик. Предложение: товар, цена, качество, партия в день.
fn wholesale(
    key: &str,
    name: &'static str,
    city: u16,
    zone: Zone,
    kind: Building,
    goods: &[(Product, f64, f64, f64)],
) -> Firm {
    let offer = |&(product, price, quality, per_day): &_| Offer {
        product,
        price,
        quality,
        per_day,
    };
    Firm {
        key: key.into(),
        name: Phrase::proper(name),
        city: city_no(city),
        zone,
        kind,
        offers: goods.iter().map(offer).collect(),
        retail: Vec::new(),
    }
}

pub(super) fn cities() -> Vec<City> {
    vec![
        City {
            key: "capital".into(),
            name: Phrase::proper("Столица##город"),
            desc: phrase!("Огромный богатый город: дорогая земля, высокий спрос на роскошь."),
            profile: Profile::Business,
            tier: Tier::Metropolis,
            size: 50,
            map_x: 0.0,
            map_z: 0.0,
            population: 1200000.0,
            wealth: 1.6,
            price_index: 1.15,
            land_base: 40000.0,
            density: 1.0,
            climate: CityClimate {
                temp: 14.0,
                humidity: 60.0,
                fertility: 60.0,
            },
            tastes: &[],
            port: false,
            coastal: false,
            districts: vec![
                district("Центр", Zone::Center, 0.0, 0.0, 0.6),
                district("Арбатский", Zone::Residential, -700.0, -450.0, 1.0),
                district("Заречье", Zone::Residential, 650.0, -550.0, 1.0),
                district("Южный", Zone::Residential, 100.0, 700.0, 1.0),
                district("Сокольники", Zone::Suburb, -1350.0, 300.0, 1.0),
                district("Дачный", Zone::Suburb, 1300.0, 850.0, 1.0),
                district("Промзона «Восток»", Zone::Industrial, 1450.0, -250.0, 0.9),
                district("Заводской", Zone::Industrial, -500.0, 1350.0, 0.8),
                district("Южные поля", Zone::Farmland, -1350.0, 1550.0, 1.1),
                district("Агрополе", Zone::Farmland, 1100.0, 1650.0, 1.1),
                district("Северный бор", Zone::Forest, -1450.0, -1350.0, 1.05),
                district("Каменные холмы", Zone::Hills, 1550.0, -1550.0, 0.9),
            ],
            water: vec![Water::Circle {
                x: 250.0,
                z: -1450.0,
                r: 230.0,
            }],
            mountains: vec![
                Mountain {
                    x: 2300.0,
                    z: -2200.0,
                    r: 420.0,
                },
                Mountain {
                    x: 1600.0,
                    z: -2400.0,
                    r: 300.0,
                },
                Mountain {
                    x: 2450.0,
                    z: -1500.0,
                    r: 300.0,
                },
            ],
            ..UNPLACED
        },
        City {
            key: "prom".into(),
            name: Phrase::proper("Промград##город"),
            desc: phrase!("Промышленный город у гор: дешёвая промзона, рядом руда и уголь."),
            profile: Profile::Industrial,
            tier: Tier::BigCity,
            size: 44,
            map_x: 1200.0,
            map_z: 100.0,
            population: 450000.0,
            wealth: 0.9,
            price_index: 0.95,
            land_base: 15000.0,
            density: 0.7,
            climate: CityClimate {
                temp: 8.0,
                humidity: 50.0,
                fertility: 45.0,
            },
            tastes: &[(Tools, 1.6), (TShirt, 1.2)],
            port: false,
            coastal: false,
            districts: vec![
                district("Центр", Zone::Center, 0.0, 0.0, 0.6),
                district("Рабочий", Zone::Residential, -650.0, -300.0, 1.0),
                district("Новый", Zone::Residential, 500.0, 450.0, 1.0),
                district("Промзона «Север»", Zone::Industrial, 0.0, -1150.0, 1.2),
                district("Металлургический", Zone::Industrial, 1200.0, -250.0, 1.0),
                district("Частный сектор", Zone::Suburb, -1200.0, 700.0, 1.0),
                district("Поля", Zone::Farmland, -700.0, 1400.0, 1.1),
                district("Тайга", Zone::Forest, -1350.0, -1250.0, 1.1),
                district("Рудные горы", Zone::Hills, 1300.0, 1200.0, 1.2),
            ],
            water: vec![Water::Circle {
                x: -200.0,
                z: 1000.0,
                r: 180.0,
            }],
            mountains: vec![
                Mountain {
                    x: 2100.0,
                    z: 1900.0,
                    r: 450.0,
                },
                Mountain {
                    x: 2300.0,
                    z: 1000.0,
                    r: 350.0,
                },
                Mountain {
                    x: 1300.0,
                    z: 2200.0,
                    r: 320.0,
                },
            ],
            ..UNPLACED
        },
        City {
            key: "river".into(),
            name: Phrase::proper("Речной##город"),
            desc: phrase!("Тихий город на реке: плодородные земли, леса и мало конкурентов."),
            profile: Profile::Agro,
            tier: Tier::City,
            size: 36,
            map_x: -1100.0,
            map_z: 600.0,
            population: 150000.0,
            wealth: 0.8,
            price_index: 0.9,
            land_base: 8000.0,
            density: 0.4,
            climate: CityClimate {
                temp: 16.0,
                humidity: 75.0,
                fertility: 80.0,
            },
            tastes: &[(Furniture, 1.3)],
            port: false,
            coastal: false,
            districts: vec![
                district("Центр", Zone::Center, 250.0, 0.0, 0.6),
                district("Набережная", Zone::Residential, -550.0, -300.0, 1.0),
                district("Слобода", Zone::Suburb, 700.0, 700.0, 1.0),
                district("Мастерские", Zone::Industrial, 900.0, -700.0, 0.9),
                district("Заливные луга", Zone::Farmland, -900.0, 900.0, 1.2),
                district("Нива", Zone::Farmland, 400.0, 1150.0, 1.0),
                district("Сосновый бор", Zone::Forest, -1000.0, -1000.0, 1.2),
                district("Дубрава", Zone::Forest, 1150.0, -1200.0, 0.9),
            ],
            water: vec![Water::Rect {
                x1: -160.0,
                z1: -1440.0,
                x2: -80.0,
                z2: 1440.0,
            }],
            mountains: vec![
                Mountain {
                    x: -1900.0,
                    z: -1900.0,
                    r: 380.0,
                },
                Mountain {
                    x: 1950.0,
                    z: 1800.0,
                    r: 300.0,
                },
            ],
            ..UNPLACED
        },
        City {
            key: "port".into(),
            name: Phrase::proper("Портовый##город"),
            desc: phrase!("Тёплый морской порт: импорт отсюда дешевле всего, есть побережье."),
            profile: Profile::Port,
            tier: Tier::BigCity,
            size: 44,
            map_x: -200.0,
            map_z: -1150.0,
            population: 350000.0,
            wealth: 1.1,
            price_index: 1.05,
            land_base: 20000.0,
            density: 0.8,
            climate: CityClimate {
                temp: 20.0,
                humidity: 72.0,
                fertility: 55.0,
            },
            tastes: &[],
            port: true,
            coastal: true,
            districts: vec![
                district("Центр", Zone::Center, 0.0, -450.0, 0.6),
                district("Портовый квартал", Zone::Industrial, -750.0, -850.0, 0.9),
                district("Приморский", Zone::Residential, 700.0, -750.0, 1.0),
                district("Нагорный", Zone::Residential, 0.0, 350.0, 1.0),
                district("Пляжи", Zone::Coast, -1350.0, -950.0, 0.9),
                district("Частный сектор", Zone::Suburb, -1100.0, 500.0, 1.0),
                district("Виноградники", Zone::Farmland, 1100.0, 900.0, 1.1),
                district("Сады", Zone::Farmland, -600.0, 1350.0, 1.0),
                district("Роща", Zone::Forest, 1350.0, -100.0, 0.8),
                district("Скалистый мыс", Zone::Hills, 1350.0, 1450.0, 0.8),
            ],
            water: vec![Water::Rect {
                x1: -2400.0,
                z1: -2400.0,
                x2: 2400.0,
                z2: -1180.0,
            }],
            mountains: vec![
                Mountain {
                    x: 2200.0,
                    z: 2100.0,
                    r: 400.0,
                },
                Mountain {
                    x: 1500.0,
                    z: 2300.0,
                    r: 300.0,
                },
            ],
            ..UNPLACED
        },
    ]
}

/// Нефть (`o1`…) получает клетку после фирм: она появилась в игре позже и не должна сдвигать остальное.
#[rustfmt::skip]
pub(super) fn deposits() -> Vec<Deposit> {
    vec![
        deposit("d1", 1, Iron, 1600.0, -1650.0, 1.0, 120000.0, false, false),
        deposit("d2", 1, Coal, 1350.0, -1350.0, 1.1, 150000.0, false, false),
        deposit("h1", 1, Gold, -1700.0, -1500.0, 1.4, 15000.0, true, false),
        deposit("h2", 1, Iron, 1700.0, 1900.0, 1.5, 200000.0, true, false),
        deposit("d3", 2, Iron, 1400.0, 1350.0, 1.2, 200000.0, false, false),
        deposit("d4", 2, Coal, 1100.0, 1550.0, 1.1, 180000.0, false, false),
        deposit("d5", 2, Coal, 1600.0, 900.0, 0.9, 120000.0, false, false),
        deposit("h3", 2, Iron, -1500.0, -1500.0, 1.4, 220000.0, true, false),
        deposit("h4", 2, Gold, 1600.0, -1550.0, 1.1, 12000.0, true, false),
        deposit("d6", 3, Gold, -1250.0, 350.0, 0.7, 6000.0, false, false),
        deposit("h5", 3, Gold, 1250.0, 1250.0, 1.3, 12000.0, true, false),
        deposit("d7", 4, Coal, 1500.0, 1600.0, 0.9, 100000.0, false, false),
        deposit("h6", 4, Gold, 1600.0, 1350.0, 1.2, 10000.0, true, false),
        deposit("d8", 2, CopperOre, 1650.0, 1550.0, 1.0, 90000.0, false, false),
        deposit("d9", 3, CopperOre, -1300.0, -1300.0, 0.9, 70000.0, false, false),
        deposit("h7", 4, CopperOre, 1150.0, 1650.0, 1.3, 120000.0, true, false),
        deposit("h8", 1, CopperOre, -1600.0, 1700.0, 1.2, 100000.0, true, false),
        deposit("o1", 2, Crude, -1200.0, 1500.0, 1.1, 260000.0, false, true),
        deposit("o2", 4, Crude, -1500.0, -1200.0, 1.3, 300000.0, true, true),
        deposit("o3", 1, Crude, -1800.0, -400.0, 0.9, 180000.0, true, true),
    ]
}

#[rustfmt::skip]
pub(super) fn firms() -> Vec<Firm> {
    vec![
        retail("n_cap_bread", "Хлебный дом", 1, Zone::Center, Store, &[(Bread, 19.0, 45.0, 30.0), (Milk, 6.5, 45.0, 25.0)]),
        retail("n_cap_style", "Стиль-М", 1, Zone::Center, Store, &[(TShirt, 48.0, 50.0, 35.0)]),
        retail("n_cap_lux", "Ювелир-Люкс", 1, Zone::Residential, Store, &[(Ring, 360.0, 60.0, 50.0)]),
        retail("n_cap_home", "Уютный дом", 1, Zone::Residential, Store, &[(Furniture, 65.0, 50.0, 30.0), (Tools, 60.0, 45.0, 20.0)]),
        wholesale("n_cap_agro", "Агро-Юг", 1, Zone::Farmland, Farm, &[(Wheat, 4.2, 45.0, 600.0), (Milk, 5.6, 45.0, 300.0)]),
        wholesale("n_cap_bakery", "Столичный хлебозавод", 1, Zone::Industrial, Factory, &[(Flour, 9.5, 45.0, 300.0), (Bread, 15.0, 45.0, 300.0)]),
        wholesale("n_cap_chip", "Электрон", 1, Zone::Industrial, Factory, &[(Silicon, 16.0, 50.0, 300.0), (Chip, 105.0, 50.0, 60.0)]),
        retail("n_cap_tech", "Техно-Мир", 1, Zone::Center, Store, &[(Phone, 300.0, 55.0, 40.0), (Computer, 800.0, 55.0, 40.0)]),
        retail("n_prom_food", "Колосок", 2, Zone::Residential, Store, &[(Bread, 17.0, 38.0, 15.0), (Milk, 5.8, 35.0, 10.0)]),
        retail("n_prom_tex", "Текстиль+", 2, Zone::Residential, Store, &[(TShirt, 40.0, 35.0, 10.0)]),
        retail("n_prom_tools", "Инструмент-Про", 2, Zone::Center, Store, &[(Tools, 52.0, 50.0, 30.0), (Furniture, 58.0, 40.0, 15.0)]),
        wholesale("n_prom_base", "Оптовая база «Металл»", 2, Zone::Industrial, Factory, &[(Iron, 6.5, 45.0, 400.0), (Coal, 4.5, 45.0, 400.0), (Steel, 24.0, 45.0, 150.0)]),
        wholesale("n_prom_spin", "Прядильня", 2, Zone::Industrial, Factory, &[(Cotton, 5.5, 40.0, 400.0), (Fabric, 15.0, 40.0, 200.0)]),
        wholesale("n_prom_build", "Стройбаза", 2, Zone::Industrial, Factory, &[(Brick, 4.6, 45.0, 4000.0), (Cement, 8.0, 45.0, 1500.0), (Concrete, 11.5, 45.0, 2500.0), (Glass, 7.0, 45.0, 1500.0)]),
        retail("n_riv_shop", "Лавка у реки", 3, Zone::Center, Store, &[(Bread, 18.0, 40.0, 10.0), (Milk, 6.0, 50.0, 15.0), (Furniture, 60.0, 45.0, 10.0)]),
        wholesale("n_riv_wood", "Речной лесхоз", 3, Zone::Industrial, Factory, &[(Timber, 3.3, 50.0, 500.0), (Planks, 8.5, 45.0, 200.0)]),
        wholesale("n_riv_farm", "Речная ферма", 3, Zone::Farmland, Farm, &[(Milk, 5.5, 55.0, 400.0), (Cotton, 5.0, 45.0, 300.0)]),
        retail("n_port_market", "Портовый рынок", 4, Zone::Center, Store, &[(Bread, 18.5, 42.0, 20.0), (TShirt, 44.0, 45.0, 20.0), (Ring, 330.0, 50.0, 25.0), (Tools, 54.0, 45.0, 15.0), (Phone, 290.0, 45.0, 20.0)]),
        wholesale("n_port_terminal", "Импорт-Терминал", 4, Zone::Industrial, Factory, &[(Gold, 58.0, 50.0, 50.0), (Iron, 6.0, 40.0, 300.0), (Cotton, 5.2, 40.0, 300.0)]),
        wholesale("n_port_agro", "Агро-Сады", 4, Zone::Farmland, Farm, &[(Wheat, 4.0, 40.0, 600.0)]),
    ]
}
