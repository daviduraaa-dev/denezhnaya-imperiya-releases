//! Сверка карты и правил с исходной игрой. `reference.json` снят в Roblox Studio скриптом `studio.luau`.

mod game;
mod map;
mod rules;
mod threads;

use std::sync::LazyLock;

use bevy_tasks::{TaskPool, TaskPoolBuilder};
use di_core::{CityId, Country, FirmId, PlotId, Product};
use serde_json::Value;

static REFERENCE: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("reference.json")).unwrap());

static COUNTRY: LazyLock<Country> = LazyLock::new(|| Country::new(&pool(4)));

fn pool(threads: usize) -> TaskPool {
    TaskPoolBuilder::new().num_threads(threads).build()
}

/// Записи раздела эталона.
fn rows(section: &str) -> &'static [Value] {
    let rows = REFERENCE[section].as_array();
    rows.unwrap_or_else(|| panic!("нет раздела {section}"))
}

fn text(value: &Value) -> &str {
    value
        .as_str()
        .unwrap_or_else(|| panic!("не строка: {value}"))
}

fn num(value: &Value) -> f64 {
    value
        .as_f64()
        .unwrap_or_else(|| panic!("не число: {value}"))
}

fn nums(value: &Value) -> Vec<f64> {
    list(value).iter().map(num).collect()
}

fn list(value: &Value) -> &[Value] {
    value
        .as_array()
        .unwrap_or_else(|| panic!("не список: {value}"))
}

fn int(value: &Value) -> u32 {
    let n = num(value);
    assert_eq!(n, f64::from(n as u32));
    n as u32
}

fn product(value: &Value) -> Product {
    Product::from_key(text(value)).unwrap_or_else(|| panic!("нет товара {value}"))
}

/// Номера в Luau — с единицы.
fn city(value: &Value) -> CityId {
    CityId(int(value) as u16 - 1)
}

fn plot(value: &Value) -> PlotId {
    PlotId(int(value) - 1)
}

fn firm(key: &str) -> FirmId {
    let found = COUNTRY.firms.iter().position(|f| f.key == key);
    FirmId(found.unwrap_or_else(|| panic!("нет фирмы {key}")) as u16)
}

/// 32-битная свёртка целых, такая же, как в `studio.luau`.
struct Hash(u64);

impl Hash {
    fn new() -> Self {
        Self(7)
    }

    fn add(&mut self, value: u64) {
        self.0 = (self.0 * 1_000_003 + value) % 4_294_967_291;
    }

    /// Число бит в бит.
    fn add_bits(&mut self, value: f64) {
        self.add(value.to_bits() & 0xffff_ffff);
        self.add(value.to_bits() >> 32);
    }
}
