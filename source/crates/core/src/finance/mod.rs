//! Финансы: государственный и частные банки, биржа и наём чужих транспортных компаний.
//!
//! Сделки между компаниями исполняются сразу: деньги и акции переходят из рук в руки в одном
//! вызове. «Ящиков», реестров и ведущего сервера исходной игры здесь нет — всё это состояние мира.
//!
//! Проценты, платежи, цены и выплаты считает вечер игрового дня, см. [`crate::World::run_day`].

use di_lang::Phrase;

mod bank;
mod exchange;
mod freight;
mod lenders;
mod private_bank;

pub use bank::*;
pub use exchange::*;
pub use freight::*;
pub use lenders::*;
pub use private_bank::*;

/// Ответ на действие игрока: текст для него и при удаче, и при отказе.
pub type Reply = Result<Phrase, Phrase>;

/// Дней в игровом месяце.
pub const MONTH: u32 = 30;

/// Уведомлений, которые ждут игрока; лишние старые пропадают.
pub const MAX_NOTICES: usize = 20;

/// Наименьшая сумма вклада, кредита, вложения и облигаций.
pub const MIN_AMOUNT: f64 = 1000.0;

/// Сумма от игрока: целые доллары, не меньше [`MIN_AMOUNT`]. Не число — тоже отказ.
fn whole_amount(amount: f64) -> Option<f64> {
    (MIN_AMOUNT..1e12).contains(&amount).then(|| amount.floor())
}
