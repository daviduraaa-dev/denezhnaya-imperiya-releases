//! Перевозка между городами.

use di_lang::Key;

#[derive(Debug)]
pub struct CarrierDef {
    pub name: Key,
    /// Расстояние карты за день.
    pub speed: f64,
    /// Множитель к стоимости перевозки.
    pub price: f64,
    /// Сколько единиц груза берёт одна машина своего автопарка за день.
    pub cap: f64,
}

keyed_table! {
    /// Вид транспорта между городами.
    pub enum Carrier: CarrierDef {
        Van = "van" => CarrierDef { name: Key("Фургоны"), speed: 450.0, price: 0.8, cap: 80.0 },
        Truck = "truck" => CarrierDef { name: Key("Грузовики"), speed: 550.0, price: 1.0, cap: 200.0 },
        Semi = "semi" => CarrierDef { name: Key("Фуры"), speed: 650.0, price: 1.15, cap: 500.0 },
        Train = "train" => CarrierDef { name: Key("Поезд"), speed: 900.0, price: 0.75, cap: 2000.0 },
        Plane = "plane" => CarrierDef { name: Key("Самолёт"), speed: 2400.0, price: 2.4, cap: 300.0 },
    }
}
