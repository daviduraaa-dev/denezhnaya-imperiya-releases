//! Перевозчики: карго-компании городов. Цены и сроки рейсов считает [`crate::rules`].
//!
//! Перевод: все строки этого файла — ключи.

use super::{City, CityId, SEED};
use crate::company::{CompanyId, UnitRef};
use crate::random::Random;
use crate::transport::Carrier;
use di_lang::{Phrase, phrase};

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HaulierId {
    /// Карго-компания города, номер с нуля.
    City { city: CityId, number: u8 },
    /// Свой отдел «Автопарк».
    Own(UnitRef),
    /// Транспортная компания другого владельца.
    Hired { owner: CompanyId, unit: UnitRef },
}

/// Как перевозчик считает цену рейса.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fare {
    /// Свой автопарк возит бесплатно.
    Own,
    /// Множитель к обычной цене перевозки.
    Share(f64),
    /// Тариф нанятой компании: $ за км на машину и $ за кг груза.
    Tariff { per_km: f64, per_kg: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Haulier {
    pub id: HaulierId,
    pub kind: Carrier,
    /// Расстояние карты за день.
    pub speed: f64,
    pub fare: Fare,
    pub city: CityId,
}

/// Карго-компания города.
#[derive(Clone, Debug, PartialEq)]
pub struct CityHaulier {
    pub name: Phrase,
    pub haulier: Haulier,
}

#[rustfmt::skip]
// Без перевода, как и строка ниже: имена марок, другим языкам — латиницей.
const FIRST: [&str; 10] = ["Север", "Магистраль", "Восток", "Гранд", "Быстрый", "Транзит", "Вектор", "Рейс", "Колесо", "Мост"];
// без перевода
const SECOND: [&str; 6] = ["Транс", "Логистик", "Карго", "Экспресс", "Авто", "Груз"];

/// 3–5 компаний города, у каждой свой вид транспорта, скорость и цена. Первая — грузовики с обычной
/// ценой: она возит, если перевозчик не выбран.
pub(super) fn of_city(id: CityId, city: &City) -> Vec<CityHaulier> {
    let mut rng = Random::new(SEED + 900 + id.seed());
    let mut kinds = vec![Carrier::Truck, Carrier::Semi, Carrier::Van];
    if city.population >= 200_000.0 || id.seed() % 2 == 0 {
        kinds.push(Carrier::Train);
    }
    if city.population >= 400_000.0 {
        kinds.push(Carrier::Plane);
    }
    let company = |(number, kind): (u8, Carrier)| {
        let name = format!("{}{}", rng.pick(&FIRST), rng.pick(&SECOND));
        let name = phrase!("«{name}»##название", name = Phrase::proper(name));
        let (speed, price) = if number == 0 {
            (1.0, 1.0)
        } else {
            let speed = 0.9 + rng.number() * 0.25;
            (speed, 0.85 + rng.number() * 0.35)
        };
        let def = kind.def();
        CityHaulier {
            name,
            haulier: Haulier {
                id: HaulierId::City { city: id, number },
                kind,
                speed: (def.speed * speed).floor(),
                fare: Fare::Share((def.price * price * 100.0).floor() / 100.0),
                city: id,
            },
        }
    };
    (0..).zip(kinds).map(company).collect()
}
