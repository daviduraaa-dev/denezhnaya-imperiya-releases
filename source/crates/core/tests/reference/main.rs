//! Сверка данных и формул с исходным Luau. Эталоны `*.json` создаёт `luau.mjs`,
//! выполняя исходные модули игры.

mod data;
mod formulas;
mod links;

use di_core::Product;
use serde_json::{Value, json};

/// Все числа — f64, иначе `3` и `3.0` в JSON считаются разными.
fn normal(value: Value) -> Value {
    match value {
        Value::Number(n) => json!(n.as_f64().unwrap()),
        Value::Array(list) => list.into_iter().map(normal).collect(),
        Value::Object(map) => map.into_iter().map(|(k, v)| (k, normal(v))).collect(),
        other => other,
    }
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

fn int(value: &Value) -> u32 {
    let n = num(value);
    assert_eq!(n, f64::from(n as u32));
    n as u32
}

fn product(value: &Value) -> Product {
    Product::from_key(text(value)).unwrap_or_else(|| panic!("нет товара {value}"))
}
