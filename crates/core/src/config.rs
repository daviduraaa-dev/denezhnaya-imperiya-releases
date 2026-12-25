//! Общие постоянные игры. 1 тик = 1 игровой день, все цены в $.
//! Постоянные исследований — в [`crate::research`], косметики — в [`crate::cosmetics`].

/// Секунд на игровой день.
pub const TICK_SECONDS: f64 = 3.0;
pub const START_CASH: f64 = 500_000.0;

// Отделы
pub const MAX_UNIT_LEVEL: u32 = 9;
pub const MAX_SOURCES: usize = 3;
/// Производству со сложным рецептом (автомобиль) нужно больше цехов-поставщиков.
pub const MAX_SOURCES_MAKE: usize = 6;
/// Закупка и торговый зал: до 3 товаров одной категории.
pub const MULTI_MAX: usize = 3;
/// Склад отдела вмещает столько дней мощности.
pub const STOCK_DAYS: f64 = 5.0;
/// Качество сырья без технологий.
pub const BASE_QUALITY: f64 = 50.0;

// Торговля
pub const PORT_MARKUP: f64 = 1.15;
pub const PORT_QUALITY: f64 = 40.0;
pub const WHOLESALE_RATE: f64 = 0.75;
pub const BRAND_DECAY: f64 = 0.01;
pub const BRAND_PER_DOLLAR: f64 = 1.0 / 2000.0;
/// Доля покупателей, которые ничего не купят.
pub const NO_BUY_WEIGHT: f64 = 1.5;

// Стройка и лес
pub const DEMOLISH_REFUND: f64 = 0.5;
/// Единиц древесины в день на участок леса.
pub const FOREST_REGROW: f64 = 120.0;
/// Запас древесины участка леса (восстанавливается).
pub const FOREST_RESERVE: f64 = 60_000.0;

// Работники. Средняя зарплата города в месяц = BASE_WAGE × ценовой индекс, игроки сдвигают её своей оплатой.
pub const BASE_WAGE: f64 = 900.0;
/// Квалификация новичка с улицы.
pub const NEW_HIRE_QUAL: f64 = 30.0;
/// Доля разрыва до целевой квалификации за день.
pub const QUAL_DRIFT: f64 = 0.01;
/// За день нанимается до этой доли штата.
pub const HIRE_RATE: f64 = 0.2;
/// При зарплате ниже 60% средней в день уходит эта доля.
pub const QUIT_RATE: f64 = 0.05;
/// Доля жителей, которые работают или ищут работу.
pub const WORKFORCE: f64 = 0.5;

// Перевозка
/// Доля базовой цены за перевозку на 1000 стадов.
pub const TRANSPORT_RATE: f64 = 0.15;
/// Высота эстакады железной дороги над магистралью.
pub const RAIL_Y: f64 = 26.0;
/// Грузов в пути у одного игрока; сверх — доставка сразу.
pub const MAX_SHIPMENTS: usize = 80;
/// Износ машин автопарка в день.
pub const FLEET_WEAR: f64 = 0.01;
/// Запас бензина автопарка, дней (по 1 на машину в день).
pub const FLEET_FUEL_DAYS: f64 = 3.0;
/// «Повезти самому»: возврат стоимости перевозки с этим множителем.
pub const DRIVE_BONUS: f64 = 1.5;
/// Ближе этого к середине участка получателя груз считается доставленным.
pub const DRIVE_ARRIVE: f64 = 50.0;
/// Реальных секунд на поездку: дольше — груз едет обычным рейсом.
pub const DRIVE_LIMIT: f64 = 600.0;
/// Расстояние карты → километры.
pub const KM_PER_STUD: f64 = 0.1;

/// Тариф перевозчика: значение по умолчанию и предел.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tariff {
    pub default: f64,
    pub max: f64,
}

/// $ за км на одну машину.
pub const FREIGHT_KM: Tariff = Tariff {
    default: 0.5,
    max: 20.0,
};
/// $ за кг.
pub const FREIGHT_KG: Tariff = Tariff {
    default: 0.01,
    max: 1.0,
};
/// Комиссия игры с дохода перевозчика.
pub const FREIGHT_FEE: f64 = 0.05;
/// Секунд: компания пропадает из списков, если владелец не заходил неделю.
pub const FREIGHT_STALE: f64 = 7.0 * 86_400.0;

// Недвижимость
/// Доля разрыва до целевой заселённости за день.
pub const PROPERTY_MOVE: f64 = 0.1;
/// Квартира продаётся за столько месяцев рыночной аренды.
pub const PROPERTY_SALE_MONTHS: f64 = 100.0;
/// Здание целиком — за столько месяцев чистого дохода.
pub const PROPERTY_VALUE_MONTHS: f64 = 60.0;
/// Покупателей у магазинов рядом с ТЦ.
pub const MALL_BONUS: f64 = 1.3;
/// Недостающие стройматериалы покупаются на рынке дороже базовой цены.
pub const MATERIAL_MARKUP: f64 = 1.15;

// Персонаж
pub const MAX_STAT: u32 = 50;
pub const BASE_ENERGY: f64 = 100.0;
/// Энергии в игровой день.
pub const ENERGY_REGEN: f64 = 2.0;
pub const WORK_ENERGY: f64 = 10.0;
pub const WORK_XP: f64 = 10.0;
pub const TRAIN_ENERGY: f64 = 20.0;
pub const TRAIN_XP: f64 = 60.0;
/// Секунд между занятиями.
pub const TRAIN_COOLDOWN: f64 = 5.0;

// Геологоразведка
pub const PROSPECT_COST: f64 = 5000.0;
pub const PROSPECT_ENERGY: f64 = 25.0;
pub const PROSPECT_XP: f64 = 25.0;
/// Секунд между попытками.
pub const PROSPECT_COOLDOWN: f64 = 4.0;
