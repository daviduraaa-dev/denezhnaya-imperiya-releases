//! Отделы зданий: данные, штат, мощность и качество работы.

use crate::character::{
    Stat::{self, *},
    Stats,
};
use crate::products::Product::{self, *};
use crate::research::{self, Studied};
use di_lang::Key;

#[derive(Debug)]
pub struct UnitDef {
    pub name: Key,
    /// Цена постройки, $.
    pub cost: f64,
    /// Работников на уровень: нанимаются из жителей города, зарплату задаёт игрок.
    pub workers: u32,
    /// Мощность первого уровня, единиц в день.
    pub capacity: f64,
    /// С какими товарами работает; `None` — зависит от здания.
    pub products: Option<&'static [Product]>,
    /// Характеристика для ручной работы.
    pub stat: Stat,
    /// Название ручной работы.
    pub work: Key,
    /// Отдел частного банка.
    pub bank: bool,
}

keyed_table! {
    /// Вид отдела здания.
    pub enum UnitKind: UnitDef {
        Purchase = "purchase" => UnitDef { name: Key("Закупка"), cost: 5000.0, workers: 2, capacity: 300.0, products: None, stat: Strength, work: Key("Разгрузка фуры"), bank: false },
        Crop = "crop" => UnitDef { name: Key("Посевы"), cost: 8000.0, workers: 4, capacity: 300.0, products: Some(&[Wheat, Cotton, Herbs, SugarBeet, Sunflower, Potato, Fruit, Coffee]), stat: Strength, work: Key("Работа в поле"), bank: false },
        Livestock = "livestock" => UnitDef { name: Key("Скотный двор"), cost: 12_000.0, workers: 5, capacity: 200.0, products: Some(&[Milk, Cattle, Eggs]), stat: Strength, work: Key("Уход за скотом"), bank: false },
        Mining = "mining" => UnitDef { name: Key("Добыча"), cost: 20_000.0, workers: 8, capacity: 20.0, products: Some(&[Gold, Iron, Coal, CopperOre, Crude]), stat: Strength, work: Key("Работа в забое"), bank: false },
        Logging = "logging" => UnitDef { name: Key("Лесозаготовка"), cost: 9000.0, workers: 4, capacity: 250.0, products: Some(&[Timber]), stat: Strength, work: Key("Рубка леса"), bank: false },
        Quarrying = "quarrying" => UnitDef { name: Key("Карьер"), cost: 7000.0, workers: 4, capacity: 300.0, products: Some(&[Sand, Clay, Limestone]), stat: Strength, work: Key("Работа в карьере"), bank: false },
        Manufacture = "manufacture" => UnitDef { name: Key("Производство"), cost: 10_000.0, workers: 5, capacity: 150.0, products: None, stat: Dexterity, work: Key("Ручная сборка"), bank: false },
        Sales = "sales" => UnitDef { name: Key("Оптовый сбыт"), cost: 4000.0, workers: 2, capacity: 400.0, products: None, stat: Strength, work: Key("Погрузка опта"), bank: false },
        Retail = "retail" => UnitDef { name: Key("Торговый зал"), cost: 6000.0, workers: 4, capacity: 150.0, products: None, stat: Charisma, work: Key("Работа за кассой"), bank: false },
        Advertise = "advertise" => UnitDef { name: Key("Реклама"), cost: 3000.0, workers: 0, capacity: 0.0, products: None, stat: Charisma, work: Key("Раздача листовок"), bank: false },
        Research = "research" => UnitDef { name: Key("Исследования"), cost: 15_000.0, workers: 6, capacity: 0.0, products: None, stat: Intellect, work: Key("Опыты в лаборатории"), bank: false },
        Fleet = "fleet" => UnitDef { name: Key("Автопарк"), cost: 8000.0, workers: 3, capacity: 2.0, products: Some(&[Van, Truck]), stat: Dexterity, work: Key("Погрузка машин"), bank: false },
        BankDeposits = "bankdep" => UnitDef { name: Key("Вклады"), cost: 20_000.0, workers: 4, capacity: 0.0, products: None, stat: Charisma, work: Key("Обслуживание вкладчиков"), bank: true },
        BankLending = "banklend" => UnitDef { name: Key("Кредиты бизнесу"), cost: 25_000.0, workers: 4, capacity: 0.0, products: None, stat: Intellect, work: Key("Проверка заёмщиков"), bank: true },
        BankMortgage = "bankmort" => UnitDef { name: Key("Ипотека"), cost: 25_000.0, workers: 3, capacity: 0.0, products: None, stat: Intellect, work: Key("Оценка квартир"), bank: true },
    }
}

impl UnitKind {
    /// Отдел создаёт товар: на его выработку действуют технологии.
    pub const fn is_producing(self) -> bool {
        matches!(
            self,
            Self::Crop
                | Self::Livestock
                | Self::Mining
                | Self::Logging
                | Self::Quarrying
                | Self::Manufacture
        )
    }

    /// Отдел берёт товар у поставщиков.
    pub const fn needs_sources(self) -> bool {
        matches!(
            self,
            Self::Purchase | Self::Manufacture | Self::Retail | Self::Sales | Self::Fleet
        )
    }

    /// Сколько работников нужно отделу.
    pub const fn workers(self, level: u32) -> u32 {
        self.def().workers * level
    }

    /// Мощность без учёта людей и технологий. У каждого ископаемого своя скорость добычи.
    pub fn capacity(self, level: u32, product: Option<Product>) -> f64 {
        let mined = match self {
            Self::Mining => product.and_then(|p| p.def().mine_rate),
            _ => None,
        };
        let base = mined.unwrap_or(self.def().capacity);
        (base * (1.0 + 0.5 * (f64::from(level) - 1.0))).floor()
    }

    /// Цена перехода с уровня `level` на следующий.
    pub fn upgrade_cost(self, level: u32) -> f64 {
        self.def().cost * f64::from(level)
    }

    /// Укомплектованность 0..=1.
    pub fn staffing(self, level: u32, staff: f64) -> f64 {
        let need = f64::from(self.workers(level));
        if need <= 0.0 {
            1.0
        } else {
            (staff / need).min(1.0)
        }
    }

    /// Мощность с учётом лидерства владельца, нехватки работников и технологий.
    pub fn effective_capacity(
        self,
        level: u32,
        product: Option<Product>,
        staffing: f64,
        stats: &Stats,
        studied: &Studied,
    ) -> f64 {
        // станки и машины: больше выработка
        let output = if self.is_producing() {
            research::production(studied, product).output
        } else {
            1.0
        };
        (self.capacity(level, product) * stats.bonus(Stat::Leadership, 0.01) * staffing * output)
            .floor()
    }
}

/// Качество работы отдела: квалификация и технология поровну; при нехватке людей работают в спешке.
pub fn work_quality(
    product: Option<Product>,
    qualification: f64,
    staffing: f64,
    studied: &Studied,
) -> f64 {
    let tech = 50.0 + research::production(studied, product).quality;
    (0.5 * qualification + 0.5 * tech) * (0.8 + 0.2 * staffing)
}

/// К какой квалификации тянется штат при зарплате `salary` и средней по городу `average`:
/// платишь больше — учатся, меньше — теряют навык.
pub fn qualification_target(salary: f64, average: f64) -> f64 {
    let ratio = salary / average;
    (50.0 * (ratio * ratio)).clamp(0.0, 100.0)
}
