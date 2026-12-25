//! Правила: где можно строить, что производить, откуда брать товар, сколько стоит аренда и перевозка.
//! Одни и те же проверки выполняют команды игрока и показывает интерфейс.

mod logistics;
mod property;
mod refusal;
mod site;
mod supply;

pub use logistics::*;
pub use property::*;
pub use refusal::Refusal;
pub use site::*;
pub use supply::*;

use crate::config::BASE_WAGE;
use crate::country::City;

/// Средняя зарплата работника в городе, $ в месяц, до влияния игроков.
pub fn base_wage(city: &City) -> f64 {
    (BASE_WAGE * city.price_index).floor()
}
