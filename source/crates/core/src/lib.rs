//! Ядро «Денежной империи»: данные, правила и экономика. Ни графики, ни ECS.
//!
//! Сущности — перечисления с номером `u8`: [`index`](Product::index) ведёт в плотный массив
//! `[T; Product::COUNT]`, [`key`](Product::key) — постоянное имя для сохранений и эталонов,
//! [`def`](Product::def) — неизменяемые данные. Ссылки между данными проверяет компилятор.
//!
//! Числа, порядок и формулы сверены с исходными `shared/*.lua` тестом `tests/reference`,
//! карта и правила — с Roblox Studio тестом `tests/country`, 360 дней экономики — с исходными
//! `server/*.lua` тестом `tests/economy`.

pub use di_lang::{Key, Phrase, phrase, tr};

#[macro_use]
mod keyed;

pub mod affairs;
pub mod bots;
pub mod buildings;
pub mod character;
pub mod clock;
pub mod command;
pub mod company;
pub mod config;
pub mod cosmetics;
pub mod country;
pub mod economy;
mod erase;
pub mod finance;
pub mod format;
pub mod journal;
pub mod logo;
pub mod managers;
pub mod market;
pub mod naming;
pub mod net;
pub mod noise;
pub mod products;
pub mod random;
pub mod research;
pub mod rivalry;
mod rounding;
pub mod rules;
pub mod save;
pub mod settings;
pub mod setup;
pub mod simulation;
pub mod spirit;
pub mod templates;
pub mod transport;
pub mod units;

pub use buildings::{Building, CompanyStage, Property, Zone};
pub use character::{Stat, Stats};
pub use command::{Command, Game};
pub use company::{BuildingId, Company, CompanyId, Source, Unit, UnitRef};
pub use country::{City, CityId, Country, DepositId, FirmId, PlotId, Site};
pub use economy::World;
pub use products::{Category, Industry, Product, ProductKind, Wood};
pub use research::{Line, Studied};
pub use transport::Carrier;
pub use units::UnitKind;
