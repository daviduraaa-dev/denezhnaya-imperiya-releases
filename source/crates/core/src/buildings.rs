//! Здания, недвижимость и стадии компании.
//!
//! Перевод: все строки этого файла — ключи.

use crate::products::{
    Category, Industry,
    Product::{self, *},
};
use crate::units::UnitKind::{self, *};
use di_lang::Key;

/// Природное условие постройки.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SiteNeed {
    /// Месторождение.
    Deposit,
    /// Лес.
    Forest,
    /// Вне городской застройки.
    Open,
}

#[derive(Debug)]
pub struct BuildingDef {
    pub name: Key,
    /// Цена постройки, $.
    pub cost: f64,
    /// Содержание в день, $.
    pub upkeep: f64,
    /// Высота здания, у недвижимости — с одним этажом, стады.
    pub height: f64,
    pub color: [u8; 3],
    /// Какие отделы можно открыть.
    pub units: &'static [UnitKind],
    pub needs: Option<SiteNeed>,
    /// Множитель очков отдела исследований.
    pub research_mul: f64,
    /// Частный банк.
    pub bank: bool,
    /// С какой стадии компании можно строить.
    pub stage: CompanyStage,
    /// Торгует только этой категорией.
    pub sells: Option<Category>,
    pub property: Option<Property>,
}

/// Завод: закупка → производство → сбыт.
const PLANT: &[UnitKind] = &[Purchase, Manufacture, Sales, Research];
const SHOP: &[UnitKind] = &[Purchase, Retail, Advertise];

const fn building(
    name: &'static str,
    cost: f64,
    upkeep: f64,
    height: f64,
    color: [u8; 3],
    units: &'static [UnitKind],
) -> BuildingDef {
    BuildingDef {
        name: Key(name),
        cost,
        upkeep,
        height,
        color,
        units,
        needs: None,
        research_mul: 1.0,
        bank: false,
        stage: CompanyStage::Sole,
        sells: None,
        property: None,
    }
}

impl BuildingDef {
    const fn needs(mut self, need: SiteNeed) -> Self {
        self.needs = Some(need);
        self
    }

    const fn research_mul(mut self, mul: f64) -> Self {
        self.research_mul = mul;
        self
    }

    const fn bank(mut self) -> Self {
        self.bank = true;
        self
    }

    const fn since_stage(mut self, stage: CompanyStage) -> Self {
        self.stage = stage;
        self
    }

    const fn sells(mut self, category: Category) -> Self {
        self.sells = Some(category);
        self
    }

    const fn property(mut self, property: Property) -> Self {
        self.property = Some(property);
        self
    }
}

keyed_table! {
    /// Вид здания. Строить можно на любой клетке суши, если выполнено природное условие `needs`.
    pub enum Building: BuildingDef {
        Farm = "farm" => building("Ферма", 60_000.0, 100.0, 8.0, [139, 94, 60], &[Crop, Livestock, Sales, Purchase, Research]),
        Forestry = "forestry" => building("Лесхоз", 70_000.0, 120.0, 10.0, [70, 110, 60], &[Logging, Sales, Research]).needs(SiteNeed::Forest),
        Mine = "mine" => building("Шахта", 150_000.0, 200.0, 12.0, [80, 80, 88], &[Mining, Sales, Research]).needs(SiteNeed::Deposit),
        OilWell = "oilwell" => building("Нефтяная вышка", 180_000.0, 250.0, 24.0, [40, 40, 45], &[Mining, Sales, Research]).needs(SiteNeed::Deposit),
        // не в городской застройке
        Quarry = "quarry" => building("Карьер", 50_000.0, 90.0, 6.0, [196, 170, 120], &[Quarrying, Sales, Research]).needs(SiteNeed::Open),
        Factory = "factory" => building("Фабрика", 120_000.0, 200.0, 22.0, [70, 100, 140], PLANT),
        FoodPlant = "foodplant" => building("Пищевой комбинат", 130_000.0, 210.0, 16.0, [200, 160, 90], PLANT),
        Dairy = "dairy" => building("Молокозавод", 110_000.0, 180.0, 14.0, [235, 235, 225], PLANT),
        MeatPlant = "meatplant" => building("Мясокомбинат", 140_000.0, 220.0, 14.0, [170, 70, 60], PLANT),
        Confectionery = "confectionery" => building("Кондитерская фабрика", 120_000.0, 200.0, 14.0, [230, 150, 180], PLANT),
        Drinks = "drinks" => building("Завод напитков", 120_000.0, 200.0, 16.0, [90, 170, 210], PLANT),
        Petrochem = "petrochem" => building("Нефтехимический завод", 200_000.0, 300.0, 22.0, [150, 150, 160], PLANT),
        TechPlant = "techplant" => building("Завод техники", 220_000.0, 320.0, 18.0, [60, 70, 110], PLANT),
        CarPlant = "carplant" => building("Автозавод", 320_000.0, 420.0, 20.0, [70, 90, 150], PLANT),
        // учёные и оборудование: втрое больше очков, чем у лаборатории при заводе
        Academy = "academy" => building("Частная академия", 250_000.0, 350.0, 20.0, [120, 90, 160], &[Research]).research_mul(3.0),
        // частный банк: хранилище, вклады жителей и игроков, кредиты
        Bank = "bank" => building("Банк", 400_000.0, 450.0, 18.0, [60, 120, 90], &[BankDeposits, BankLending, BankMortgage, Research]).bank().since_stage(CompanyStage::Limited),
        Store = "store" => building("Магазин", 50_000.0, 120.0, 10.0, [220, 130, 50], SHOP),
        Pharmacy = "pharmacy" => building("Аптека", 60_000.0, 130.0, 8.0, [80, 190, 150], SHOP),
        // продаёт только топливо
        GasStation = "gasstation" => building("Заправка", 45_000.0, 100.0, 10.0, [220, 60, 50], SHOP).sells(Category::Fuel),
        // продаёт только автомобили
        CarShop = "carshop" => building("Автосалон", 90_000.0, 160.0, 12.0, [40, 90, 200], SHOP).sells(Category::Industry(Industry::Auto)),
        Logistics = "logistics" => building("Транспортная компания", 60_000.0, 150.0, 10.0, [230, 150, 40], &[Purchase, Fleet, Advertise]),
        // недвижимость: отделов нет, доход — аренда (см. Property)
        Housing = "housing" => building("Жилой дом", 165_000.0, 150.0, 8.0, [200, 170, 140], &[]).property(Property::Housing),
        Office = "office" => building("Бизнес-центр", 253_000.0, 250.0, 8.0, [110, 150, 190], &[]).property(Property::Office),
        Mall = "mall" => building("Торговый центр", 337_000.0, 400.0, 12.0, [190, 110, 150], &[]).property(Property::Mall),
        Clinic = "clinic" => building("Частная клиника", 210_000.0, 300.0, 8.0, [235, 240, 245], &[]).property(Property::Clinic),
    }
}

impl Building {
    /// Высота с учётом этажей недвижимости.
    pub fn height(self, floors: u32) -> f64 {
        let def = self.def();
        let extra = def
            .property
            .map_or(0.0, |p| p.def().floor_height * (f64::from(floors) - 1.0));
        def.height + extra
    }

    /// Вложено в здание: постройка, этажи и материалы, без земли.
    pub fn invested(self, floors: u32) -> f64 {
        let def = self.def();
        let Some(property) = def.property else {
            return def.cost;
        };
        let floors = f64::from(floors);
        def.cost
            + property.def().floor_cost * (floors - 1.0)
            + property.floor_materials_value() * floors
    }
}

#[derive(Debug)]
pub struct ZoneDef {
    pub name: Key,
    /// Множитель цены земли.
    pub land: f64,
    /// Множитель потока покупателей.
    pub traffic: f64,
    /// Поправка плодородия.
    pub fertility: f64,
    /// Асфальт и плотная застройка.
    pub urban: bool,
    /// Цвет на карте.
    pub color: [u8; 3],
}

const fn zone(
    name: &'static str,
    land: f64,
    traffic: f64,
    fertility: f64,
    urban: bool,
    color: [u8; 3],
) -> ZoneDef {
    ZoneDef {
        name: Key(name),
        land,
        traffic,
        fertility,
        urban,
        color,
    }
}

keyed_table! {
    /// Район города. Сам ничего не запрещает: меняет цену земли, поток покупателей и плодородие.
    pub enum Zone: ZoneDef {
        Center = "center" => zone("Центр", 2.2, 1.3, -35.0, true, [190, 170, 120]),
        Residential = "residential" => zone("Жилой район", 1.2, 1.0, -25.0, true, [120, 160, 200]),
        Industrial = "industrial" => zone("Промзона", 0.6, 0.6, -30.0, true, [150, 120, 110]),
        Suburb = "suburb" => zone("Частный сектор", 0.7, 0.7, 0.0, false, [200, 150, 190]),
        Coast = "coast" => zone("Побережье", 0.9, 0.8, -15.0, false, [230, 210, 140]),
        Farmland = "farmland" => zone("Поля", 0.3, 0.3, 15.0, false, [200, 190, 80]),
        Forest = "forest" => zone("Лес", 0.25, 0.2, 5.0, false, [60, 130, 70]),
        Hills = "hills" => zone("Холмы", 0.25, 0.2, -30.0, false, [130, 130, 135]),
    }
}

#[derive(Debug)]
pub struct PropertyDef {
    /// Как называются помещения («квартир», «офисов»…).
    pub unit: Key,
    /// Помещений на этаже.
    pub per_floor: u32,
    /// Работа по постройке одного этажа, $ (материалы отдельно).
    pub floor_cost: f64,
    pub floor_height: f64,
    pub max_floors: u32,
    /// Аренда помещения в месяц в городе с ценовым индексом 1; у клиники — плата за лечение.
    pub rent: f64,
    /// Спрос города: помещений на жителя.
    pub pool: f64,
    /// Спрос города: помещений на каждое предприятие.
    pub per_business: f64,
    /// Подпись цены, если это не аренда.
    pub price_label: Option<Key>,
    /// Стройматериалы на каждый этаж.
    pub materials: &'static [(Product, f64)],
    /// Привлекательность района, по номеру [`Zone`]:
    /// центр, жилой, промзона, частный сектор, побережье, поля, лес, холмы.
    pub zones: [f64; Zone::COUNT],
}

keyed_table! {
    /// Вид недвижимости.
    pub enum Property: PropertyDef {
        Housing = "housing" => PropertyDef {
            unit: Key("квартир"), per_floor: 12, floor_cost: 25_000.0, floor_height: 4.0, max_floors: 12,
            rent: 900.0, pool: 0.0006, per_business: 0.0, price_label: None,
            materials: &[(Brick, 3000.0), (Concrete, 1500.0), (Glass, 400.0), (Tiles, 300.0)],
            zones: [0.95, 1.0, 0.55, 0.9, 1.0, 0.6, 0.75, 0.7],
        },
        Office = "office" => PropertyDef {
            unit: Key("офисов"), per_floor: 8, floor_cost: 43_000.0, floor_height: 5.0, max_floors: 15,
            rent: 2500.0, pool: 0.00012, per_business: 3.0, price_label: None,
            materials: &[(Concrete, 3000.0), (Glass, 1200.0), (Brick, 1000.0)],
            zones: [1.2, 0.8, 0.75, 0.5, 0.7, 0.3, 0.3, 0.3],
        },
        Mall = "mall" => PropertyDef {
            unit: Key("павильонов"), per_floor: 10, floor_cost: 57_000.0, floor_height: 6.0, max_floors: 4,
            rent: 3500.0, pool: 0.00006, per_business: 0.0, price_label: None,
            materials: &[(Concrete, 4000.0), (Glass, 1500.0), (Brick, 1500.0)],
            zones: [1.2, 1.0, 0.5, 0.7, 0.9, 0.3, 0.3, 0.3],
        },
        Clinic = "clinic" => PropertyDef {
            unit: Key("коек"), per_floor: 8, floor_cost: 50_000.0, floor_height: 4.0, max_floors: 6,
            rent: 1500.0, pool: 0.0004, per_business: 0.0, price_label: Some(Key("Плата за лечение в месяц")),
            materials: &[(Concrete, 2000.0), (Glass, 600.0), (Brick, 1000.0), (MedEquip, 40.0)],
            zones: [1.1, 1.1, 0.6, 0.9, 0.9, 0.5, 0.6, 0.6],
        },
    }
}

impl Property {
    /// Стройматериалы одного этажа по базовым ценам, $.
    pub fn floor_materials_value(self) -> f64 {
        let materials = self.def().materials.iter();
        materials.map(|(p, n)| n * p.def().base_price).sum()
    }
}

#[derive(Debug)]
pub struct CompanyStageDef {
    pub name: Key,
    /// Нужный капитал, $.
    pub need: f64,
    pub perks: Key,
}

keyed_table! {
    /// Стадия компании по капиталу: ИП → ООО (банк, дешевле кредиты) → АО (биржа). Сравнение `<` — старшинство.
    pub enum CompanyStage: CompanyStageDef {
        Sole = "ip" => CompanyStageDef { name: Key("ИП"), need: 0.0, perks: Key("") },
        Limited = "ooo" => CompanyStageDef { name: Key("ООО"), need: 2_000_000.0, perks: Key("можно открыть банк, кредиты на 1% дешевле") },
        Public = "ao" => CompanyStageDef { name: Key("АО"), need: 10_000_000.0, perks: Key("акции на бирже, кредиты на 2% дешевле") },
    }
}

impl CompanyStage {
    pub fn next(self) -> Option<Self> {
        Self::from_index(self.index() + 1)
    }
}
