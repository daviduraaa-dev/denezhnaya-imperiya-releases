//! Шаблоны предприятий: здание сразу с отделами, товарами и внутренними связями.

use crate::buildings::Building;
use crate::products::{
    Industry,
    Product::{self, *},
};
use crate::units::UnitKind::{self, *};
use TemplateGoods::*;
use di_lang::Key;

/// Чем занят отдел шаблона.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TemplateGoods {
    Goods(Product),
    /// Ископаемое месторождения, на котором стоит шахта.
    Deposit,
    /// Самый ценный материал карьера на этой клетке (известняк > песок > глина).
    QuarryBest,
    /// Исследования: первая линия отрасли.
    Study(Industry),
}

#[derive(Debug)]
pub struct TemplateUnit {
    /// Место отдела в здании, 1..=9.
    pub slot: u8,
    pub kind: UnitKind,
    pub goods: TemplateGoods,
    /// Дополнительные товары той же категории.
    pub extra: &'static [Product],
    /// Отделы-поставщики этого же здания. Закупке поставщик подбирается при постройке.
    pub sources: &'static [u8],
}

#[derive(Debug)]
pub struct Template {
    pub key: &'static str,
    pub name: Key,
    pub building: Building,
    pub desc: Key,
    pub units: &'static [TemplateUnit],
}

const fn unit(slot: u8, kind: UnitKind, goods: TemplateGoods) -> TemplateUnit {
    TemplateUnit {
        slot,
        kind,
        goods,
        extra: &[],
        sources: &[],
    }
}

impl TemplateUnit {
    const fn extra(mut self, extra: &'static [Product]) -> Self {
        self.extra = extra;
        self
    }

    const fn from(mut self, sources: &'static [u8]) -> Self {
        self.sources = sources;
        self
    }
}

impl Template {
    pub fn by_key(key: &str) -> Option<&'static Self> {
        TEMPLATES.iter().find(|t| t.key == key)
    }
}

pub static TEMPLATES: &[Template] = &[
    Template {
        key: "farm_wheat",
        name: Key("Зерновая ферма"),
        building: Building::Farm,
        desc: Key("2 поля пшеницы + оптовый сбыт"),
        units: &[
            unit(1, Crop, Goods(Wheat)),
            unit(2, Crop, Goods(Wheat)),
            unit(5, Sales, Goods(Wheat)).from(&[1, 2]),
        ],
    },
    Template {
        key: "farm_dairy",
        name: Key("Молочная ферма"),
        building: Building::Farm,
        desc: Key("2 скотных двора + оптовый сбыт молока"),
        units: &[
            unit(1, Livestock, Goods(Milk)),
            unit(2, Livestock, Goods(Milk)),
            unit(5, Sales, Goods(Milk)).from(&[1, 2]),
        ],
    },
    Template {
        key: "farm_cotton",
        name: Key("Хлопковая плантация"),
        building: Building::Farm,
        desc: Key("2 поля хлопка + оптовый сбыт"),
        units: &[
            unit(1, Crop, Goods(Cotton)),
            unit(2, Crop, Goods(Cotton)),
            unit(5, Sales, Goods(Cotton)).from(&[1, 2]),
        ],
    },
    Template {
        key: "forestry",
        name: Key("Лесозаготовка"),
        building: Building::Forestry,
        desc: Key("2 бригады лесорубов + оптовый сбыт"),
        units: &[
            unit(1, Logging, Goods(Timber)),
            unit(2, Logging, Goods(Timber)),
            unit(5, Sales, Goods(Timber)).from(&[1, 2]),
        ],
    },
    Template {
        key: "mine",
        name: Key("Рудник"),
        building: Building::Mine,
        desc: Key("2 забоя + оптовый сбыт"),
        units: &[
            unit(1, Mining, Deposit),
            unit(2, Mining, Deposit),
            unit(5, Sales, Deposit).from(&[1, 2]),
        ],
    },
    Template {
        key: "quarry",
        name: Key("Карьер"),
        building: Building::Quarry,
        desc: Key("2 участка добычи + оптовый сбыт (глина, песок у воды, известняк в холмах)"),
        units: &[
            unit(1, Quarrying, QuarryBest),
            unit(2, Quarrying, QuarryBest),
            unit(5, Sales, QuarryBest).from(&[1, 2]),
        ],
    },
    Template {
        key: "bakery",
        name: Key("Хлебозавод"),
        building: Building::Factory,
        desc: Key("Пшеница → мука → хлеб → опт"),
        units: &[
            unit(1, Purchase, Goods(Wheat)),
            unit(2, Manufacture, Goods(Flour)).from(&[1]),
            unit(3, Manufacture, Goods(Bread)).from(&[2]),
            unit(6, Sales, Goods(Bread)).from(&[3]),
        ],
    },
    Template {
        key: "textile",
        name: Key("Швейная фабрика"),
        building: Building::Factory,
        desc: Key("Хлопок → ткань → футболки → опт"),
        units: &[
            unit(1, Purchase, Goods(Cotton)),
            unit(2, Manufacture, Goods(Fabric)).from(&[1]),
            unit(3, Manufacture, Goods(TShirt)).from(&[2]),
            unit(6, Sales, Goods(TShirt)).from(&[3]),
        ],
    },
    Template {
        key: "jewelry",
        name: Key("Ювелирная мастерская"),
        building: Building::Factory,
        desc: Key("Золото → кольца → опт"),
        units: &[
            unit(1, Purchase, Goods(Gold)),
            unit(2, Manufacture, Goods(Ring)).from(&[1]),
            unit(3, Sales, Goods(Ring)).from(&[2]),
        ],
    },
    Template {
        key: "furniture",
        name: Key("Мебельная фабрика"),
        building: Building::Factory,
        desc: Key("Древесина → доски → мебель → опт"),
        units: &[
            unit(1, Purchase, Goods(Timber)),
            unit(2, Manufacture, Goods(Planks)).from(&[1]),
            unit(3, Manufacture, Goods(Furniture)).from(&[2]),
            unit(6, Sales, Goods(Furniture)).from(&[3]),
        ],
    },
    Template {
        key: "steelworks",
        name: Key("Металлургический завод"),
        building: Building::Factory,
        desc: Key("Железо + уголь → сталь → инструменты → опт"),
        units: &[
            unit(1, Purchase, Goods(Iron)),
            unit(4, Purchase, Goods(Coal)),
            unit(2, Manufacture, Goods(Steel)).from(&[1, 4]),
            unit(3, Manufacture, Goods(Tools)).from(&[2]),
            unit(6, Sales, Goods(Tools)).from(&[3]),
        ],
    },
    Template {
        key: "brickworks",
        name: Key("Кирпичный завод"),
        building: Building::Factory,
        desc: Key("Глина → кирпич и черепица → опт"),
        units: &[
            unit(1, Purchase, Goods(Clay)),
            unit(2, Manufacture, Goods(Brick)).from(&[1]),
            unit(3, Manufacture, Goods(Tiles)).from(&[1]),
            unit(6, Sales, Goods(Brick)).from(&[2]),
            unit(7, Sales, Goods(Tiles)).from(&[3]),
        ],
    },
    Template {
        key: "cement",
        name: Key("Цементный завод"),
        building: Building::Factory,
        desc: Key("Известняк + глина → цемент; + песок → бетон → опт"),
        units: &[
            unit(1, Purchase, Goods(Limestone)),
            unit(4, Purchase, Goods(Clay)),
            unit(2, Manufacture, Goods(Cement)).from(&[1, 4]),
            unit(5, Purchase, Goods(Sand)),
            unit(3, Manufacture, Goods(Concrete)).from(&[2, 5]),
            unit(6, Sales, Goods(Concrete)).from(&[3]),
        ],
    },
    Template {
        key: "glassworks",
        name: Key("Стекольный завод"),
        building: Building::Factory,
        desc: Key("Песок → стекло → опт"),
        units: &[
            unit(1, Purchase, Goods(Sand)),
            unit(2, Manufacture, Goods(Glass)).from(&[1]),
            unit(6, Sales, Goods(Glass)).from(&[2]),
        ],
    },
    Template {
        key: "copperworks",
        name: Key("Медеплавильный завод"),
        building: Building::Factory,
        desc: Key("Медная руда + уголь → медь → опт"),
        units: &[
            unit(1, Purchase, Goods(CopperOre)),
            unit(4, Purchase, Goods(Coal)),
            unit(2, Manufacture, Goods(Copper)).from(&[1, 4]),
            unit(6, Sales, Goods(Copper)).from(&[2]),
        ],
    },
    Template {
        key: "chips",
        name: Key("Завод микросхем"),
        building: Building::Factory,
        desc: Key("Песок + уголь → кремний → пластины; + медь → микросхемы → опт"),
        units: &[
            unit(1, Purchase, Goods(Sand)),
            unit(4, Purchase, Goods(Coal)),
            unit(2, Manufacture, Goods(Silicon)).from(&[1, 4]),
            unit(3, Manufacture, Goods(Wafer)).from(&[2]),
            unit(5, Purchase, Goods(Copper)),
            unit(7, Manufacture, Goods(Chip)).from(&[3, 5]),
            unit(6, Sales, Goods(Chip)).from(&[7]),
        ],
    },
    Template {
        key: "electronics",
        name: Key("Сборка телефонов"),
        building: Building::Factory,
        desc: Key("Микросхемы + стекло → телефоны → опт"),
        units: &[
            unit(1, Purchase, Goods(Chip)),
            unit(4, Purchase, Goods(Glass)),
            unit(2, Manufacture, Goods(Phone)).from(&[1, 4]),
            unit(6, Sales, Goods(Phone)).from(&[2]),
        ],
    },
    Template {
        key: "grocery",
        name: Key("Продуктовый магазин"),
        building: Building::Store,
        desc: Key("Хлеб и молоко + реклама хлеба"),
        units: &[
            unit(1, Purchase, Goods(Bread)),
            unit(2, Retail, Goods(Bread)).from(&[1]),
            unit(4, Purchase, Goods(Milk)),
            unit(5, Retail, Goods(Milk)).from(&[4]),
            unit(3, Advertise, Goods(Bread)),
        ],
    },
    Template {
        key: "clothes",
        name: Key("Магазин одежды"),
        building: Building::Store,
        desc: Key("Футболки + реклама"),
        units: &[
            unit(1, Purchase, Goods(TShirt)),
            unit(2, Retail, Goods(TShirt)).from(&[1]),
            unit(3, Advertise, Goods(TShirt)),
        ],
    },
    Template {
        key: "jewelry_store",
        name: Key("Ювелирный салон"),
        building: Building::Store,
        desc: Key("Кольца + реклама"),
        units: &[
            unit(1, Purchase, Goods(Ring)),
            unit(2, Retail, Goods(Ring)).from(&[1]),
            unit(3, Advertise, Goods(Ring)),
        ],
    },
    Template {
        key: "tech_store",
        name: Key("Магазин электроники"),
        building: Building::Store,
        desc: Key("Телефоны и компьютеры + реклама телефонов"),
        units: &[
            unit(1, Purchase, Goods(Phone)),
            unit(2, Retail, Goods(Phone)).from(&[1]),
            unit(4, Purchase, Goods(Computer)),
            unit(5, Retail, Goods(Computer)).from(&[4]),
            unit(3, Advertise, Goods(Phone)),
        ],
    },
    Template {
        key: "hardware",
        name: Key("Дом и инструмент"),
        building: Building::Store,
        desc: Key("Мебель и инструменты"),
        units: &[
            unit(1, Purchase, Goods(Furniture)),
            unit(2, Retail, Goods(Furniture)).from(&[1]),
            unit(4, Purchase, Goods(Tools)),
            unit(5, Retail, Goods(Tools)).from(&[4]),
        ],
    },
    Template {
        key: "farm_herbs",
        name: Key("Плантация лекарственных трав"),
        building: Building::Farm,
        desc: Key("2 поля трав + оптовый сбыт (любят тепло, около 20°)"),
        units: &[
            unit(1, Crop, Goods(Herbs)),
            unit(2, Crop, Goods(Herbs)),
            unit(5, Sales, Goods(Herbs)).from(&[1, 2]),
        ],
    },
    Template {
        key: "chem_plant",
        name: Key("Химический завод"),
        building: Building::Factory,
        desc: Key("Известняк + уголь → химикаты"),
        units: &[
            unit(1, Purchase, Goods(Limestone)),
            unit(4, Purchase, Goods(Coal)),
            unit(2, Manufacture, Goods(Chemicals)).from(&[1, 4]),
            unit(3, Sales, Goods(Chemicals)).from(&[2]),
        ],
    },
    Template {
        key: "pharma_plant",
        name: Key("Фармацевтический завод"),
        building: Building::Factory,
        desc: Key("Травы + химикаты → лекарства"),
        units: &[
            unit(1, Purchase, Goods(Herbs)),
            unit(4, Purchase, Goods(Chemicals)),
            unit(2, Manufacture, Goods(Drugs)).from(&[1, 4]),
            unit(3, Sales, Goods(Drugs)).from(&[2]),
        ],
    },
    Template {
        key: "medequip_plant",
        name: Key("Завод медтехники"),
        building: Building::Factory,
        desc: Key("Микросхемы + сталь + стекло → медтехника для клиник"),
        units: &[
            unit(1, Purchase, Goods(Chip)),
            unit(4, Purchase, Goods(Steel)),
            unit(7, Purchase, Goods(Glass)),
            unit(2, Manufacture, Goods(MedEquip)).from(&[1, 4, 7]),
            unit(3, Sales, Goods(MedEquip)).from(&[2]),
        ],
    },
    Template {
        key: "pharmacy",
        name: Key("Аптека"),
        building: Building::Pharmacy,
        desc: Key("Лекарства + реклама: делает частную медицину города сильнее"),
        units: &[
            unit(1, Purchase, Goods(Drugs)),
            unit(2, Retail, Goods(Drugs)).from(&[1]),
            unit(3, Advertise, Goods(Drugs)),
        ],
    },
    Template {
        key: "farm_sugar",
        name: Key("Свекловичное поле"),
        building: Building::Farm,
        desc: Key("2 поля сахарной свёклы + опт (прохладно и влажно, около 14°)"),
        units: &[
            unit(1, Crop, Goods(SugarBeet)),
            unit(2, Crop, Goods(SugarBeet)),
            unit(5, Sales, Goods(SugarBeet)).from(&[1, 2]),
        ],
    },
    Template {
        key: "farm_sunflower",
        name: Key("Поле подсолнечника"),
        building: Building::Farm,
        desc: Key("2 поля подсолнечника + опт (тепло и сухо, около 22°)"),
        units: &[
            unit(1, Crop, Goods(Sunflower)),
            unit(2, Crop, Goods(Sunflower)),
            unit(5, Sales, Goods(Sunflower)).from(&[1, 2]),
        ],
    },
    Template {
        key: "farm_potato",
        name: Key("Картофельное поле"),
        building: Building::Farm,
        desc: Key("2 поля картофеля + опт (прохладно и влажно)"),
        units: &[
            unit(1, Crop, Goods(Potato)),
            unit(2, Crop, Goods(Potato)),
            unit(5, Sales, Goods(Potato)).from(&[1, 2]),
        ],
    },
    Template {
        key: "orchard",
        name: Key("Фруктовый сад"),
        building: Building::Farm,
        desc: Key("2 сада + опт (тепло, около 22°)"),
        units: &[
            unit(1, Crop, Goods(Fruit)),
            unit(2, Crop, Goods(Fruit)),
            unit(5, Sales, Goods(Fruit)).from(&[1, 2]),
        ],
    },
    Template {
        key: "coffee_farm",
        name: Key("Кофейная плантация"),
        building: Building::Farm,
        desc: Key("2 плантации кофе + опт (жарко и влажно, около 26°)"),
        units: &[
            unit(1, Crop, Goods(Coffee)),
            unit(2, Crop, Goods(Coffee)),
            unit(5, Sales, Goods(Coffee)).from(&[1, 2]),
        ],
    },
    Template {
        key: "ranch",
        name: Key("Животноводческая ферма"),
        building: Building::Farm,
        desc: Key("2 скотных двора (скот на мясо) + опт"),
        units: &[
            unit(1, Livestock, Goods(Cattle)),
            unit(2, Livestock, Goods(Cattle)),
            unit(5, Sales, Goods(Cattle)).from(&[1, 2]),
        ],
    },
    Template {
        key: "poultry",
        name: Key("Птицефабрика"),
        building: Building::Farm,
        desc: Key("2 птичника + опт яиц"),
        units: &[
            unit(1, Livestock, Goods(Eggs)),
            unit(2, Livestock, Goods(Eggs)),
            unit(5, Sales, Goods(Eggs)).from(&[1, 2]),
        ],
    },
    Template {
        key: "sugar_mill",
        name: Key("Сахарный завод"),
        building: Building::FoodPlant,
        desc: Key("Свёкла → сахар → опт"),
        units: &[
            unit(1, Purchase, Goods(SugarBeet)),
            unit(2, Manufacture, Goods(Sugar)).from(&[1]),
            unit(3, Sales, Goods(Sugar)).from(&[2]),
        ],
    },
    Template {
        key: "oil_mill",
        name: Key("Маслобойня"),
        building: Building::FoodPlant,
        desc: Key("Подсолнечник → масло → опт"),
        units: &[
            unit(1, Purchase, Goods(Sunflower)),
            unit(2, Manufacture, Goods(SunOil)).from(&[1]),
            unit(3, Sales, Goods(SunOil)).from(&[2]),
        ],
    },
    Template {
        key: "pasta_plant",
        name: Key("Макаронная фабрика"),
        building: Building::FoodPlant,
        desc: Key("Мука → макароны → опт"),
        units: &[
            unit(1, Purchase, Goods(Flour)),
            unit(2, Manufacture, Goods(Pasta)).from(&[1]),
            unit(3, Sales, Goods(Pasta)).from(&[2]),
        ],
    },
    Template {
        key: "crisps_plant",
        name: Key("Завод чипсов"),
        building: Building::FoodPlant,
        desc: Key("Картофель → чипсы → опт"),
        units: &[
            unit(1, Purchase, Goods(Potato)),
            unit(2, Manufacture, Goods(Crisps)).from(&[1]),
            unit(3, Sales, Goods(Crisps)).from(&[2]),
        ],
    },
    Template {
        key: "coffee_roaster",
        name: Key("Кофеобжарочный цех"),
        building: Building::FoodPlant,
        desc: Key("Кофейные зёрна → молотый кофе → опт"),
        units: &[
            unit(1, Purchase, Goods(Coffee)),
            unit(2, Manufacture, Goods(CoffeePack)).from(&[1]),
            unit(3, Sales, Goods(CoffeePack)).from(&[2]),
        ],
    },
    Template {
        key: "dairy_plant",
        name: Key("Молокозавод"),
        building: Building::Dairy,
        desc: Key("Молоко → сыр и сливочное масло → опт"),
        units: &[
            unit(1, Purchase, Goods(Milk)),
            unit(4, Purchase, Goods(Milk)),
            unit(2, Manufacture, Goods(Cheese)).from(&[1]),
            unit(5, Manufacture, Goods(Butter)).from(&[4]),
            unit(3, Sales, Goods(Cheese)).from(&[2]),
            unit(6, Sales, Goods(Butter)).from(&[5]),
        ],
    },
    Template {
        key: "meat_plant",
        name: Key("Мясокомбинат"),
        building: Building::MeatPlant,
        desc: Key("Скот → мясо → колбаса → опт"),
        units: &[
            unit(1, Purchase, Goods(Cattle)),
            unit(2, Manufacture, Goods(Meat)).from(&[1]),
            unit(5, Manufacture, Goods(Sausage)).from(&[2]),
            unit(3, Sales, Goods(Meat)).from(&[2]),
            unit(6, Sales, Goods(Sausage)).from(&[5]),
        ],
    },
    Template {
        key: "tannery",
        name: Key("Кожевенный завод"),
        building: Building::MeatPlant,
        desc: Key("Скот → кожа → опт (для обуви)"),
        units: &[
            unit(1, Purchase, Goods(Cattle)),
            unit(2, Manufacture, Goods(Leather)).from(&[1]),
            unit(3, Sales, Goods(Leather)).from(&[2]),
        ],
    },
    Template {
        key: "candy_plant",
        name: Key("Кондитерская фабрика"),
        building: Building::Confectionery,
        desc: Key("Сахар + молоко → конфеты → опт"),
        units: &[
            unit(1, Purchase, Goods(Sugar)),
            unit(4, Purchase, Goods(Milk)),
            unit(2, Manufacture, Goods(Candy)).from(&[1, 4]),
            unit(3, Sales, Goods(Candy)).from(&[2]),
        ],
    },
    Template {
        key: "juice_plant",
        name: Key("Сокозавод"),
        building: Building::Drinks,
        desc: Key("Фрукты → сок → опт"),
        units: &[
            unit(1, Purchase, Goods(Fruit)),
            unit(2, Manufacture, Goods(Juice)).from(&[1]),
            unit(3, Sales, Goods(Juice)).from(&[2]),
        ],
    },
    Template {
        key: "soda_plant",
        name: Key("Завод газировки"),
        building: Building::Drinks,
        desc: Key("Сахар → газировка → опт"),
        units: &[
            unit(1, Purchase, Goods(Sugar)),
            unit(2, Manufacture, Goods(Soda)).from(&[1]),
            unit(3, Sales, Goods(Soda)).from(&[2]),
        ],
    },
    Template {
        key: "jeans_plant",
        name: Key("Джинсовая фабрика"),
        building: Building::Factory,
        desc: Key("Хлопок → ткань → джинсы → опт"),
        units: &[
            unit(1, Purchase, Goods(Cotton)),
            unit(2, Manufacture, Goods(Fabric)).from(&[1]),
            unit(5, Manufacture, Goods(Jeans)).from(&[2]),
            unit(6, Sales, Goods(Jeans)).from(&[5]),
        ],
    },
    Template {
        key: "shoe_plant",
        name: Key("Обувная фабрика"),
        building: Building::Factory,
        desc: Key("Кожа → обувь → опт"),
        units: &[
            unit(1, Purchase, Goods(Leather)),
            unit(2, Manufacture, Goods(Shoes)).from(&[1]),
            unit(3, Sales, Goods(Shoes)).from(&[2]),
        ],
    },
    Template {
        key: "oil_well",
        name: Key("Нефтяная вышка"),
        building: Building::OilWell,
        desc: Key("2 скважины + оптовый сбыт нефти (только на нефтяном месторождении)"),
        units: &[
            unit(1, Mining, Deposit),
            unit(2, Mining, Deposit),
            unit(5, Sales, Deposit).from(&[1, 2]),
        ],
    },
    Template {
        key: "plastic_plant",
        name: Key("Завод пластмасс"),
        building: Building::Petrochem,
        desc: Key("Нефть → пластик → опт"),
        units: &[
            unit(1, Purchase, Goods(Crude)),
            unit(2, Manufacture, Goods(Plastic)).from(&[1]),
            unit(3, Sales, Goods(Plastic)).from(&[2]),
        ],
    },
    Template {
        key: "toy_plant",
        name: Key("Фабрика игрушек"),
        building: Building::Petrochem,
        desc: Key("Нефть → пластик → игрушки → опт"),
        units: &[
            unit(1, Purchase, Goods(Crude)),
            unit(2, Manufacture, Goods(Plastic)).from(&[1]),
            unit(5, Manufacture, Goods(Toys)).from(&[2]),
            unit(6, Sales, Goods(Toys)).from(&[5]),
        ],
    },
    Template {
        key: "battery_plant",
        name: Key("Завод аккумуляторов"),
        building: Building::TechPlant,
        desc: Key("Медь + химикаты → аккумуляторы → опт"),
        units: &[
            unit(1, Purchase, Goods(Copper)),
            unit(4, Purchase, Goods(Chemicals)),
            unit(2, Manufacture, Goods(Battery)).from(&[1, 4]),
            unit(3, Sales, Goods(Battery)).from(&[2]),
        ],
    },
    Template {
        key: "tv_plant",
        name: Key("Завод телевизоров"),
        building: Building::TechPlant,
        desc: Key("Микросхемы + стекло + пластик → телевизоры → опт"),
        units: &[
            unit(1, Purchase, Goods(Chip)),
            unit(4, Purchase, Goods(Glass)),
            unit(7, Purchase, Goods(Plastic)),
            unit(2, Manufacture, Goods(Tv)).from(&[1, 4, 7]),
            unit(3, Sales, Goods(Tv)).from(&[2]),
        ],
    },
    Template {
        key: "laptop_plant",
        name: Key("Завод ноутбуков"),
        building: Building::TechPlant,
        desc: Key("Микросхемы + аккумуляторы + пластик → ноутбуки → опт"),
        units: &[
            unit(1, Purchase, Goods(Chip)),
            unit(4, Purchase, Goods(Battery)),
            unit(7, Purchase, Goods(Plastic)),
            unit(2, Manufacture, Goods(Laptop)).from(&[1, 4, 7]),
            unit(3, Sales, Goods(Laptop)).from(&[2]),
        ],
    },
    Template {
        key: "console_plant",
        name: Key("Завод приставок"),
        building: Building::TechPlant,
        desc: Key("Микросхемы + пластик → игровые приставки → опт"),
        units: &[
            unit(1, Purchase, Goods(Chip)),
            unit(4, Purchase, Goods(Plastic)),
            unit(2, Manufacture, Goods(Console)).from(&[1, 4]),
            unit(3, Sales, Goods(Console)).from(&[2]),
        ],
    },
    Template {
        key: "appliance_plant",
        name: Key("Завод бытовой техники"),
        building: Building::TechPlant,
        desc: Key("Сталь + пластик + микросхемы → техника → опт"),
        units: &[
            unit(1, Purchase, Goods(Steel)),
            unit(4, Purchase, Goods(Plastic)),
            unit(7, Purchase, Goods(Chip)),
            unit(2, Manufacture, Goods(Appliance)).from(&[1, 4, 7]),
            unit(3, Sales, Goods(Appliance)).from(&[2]),
        ],
    },
    Template {
        key: "deli",
        name: Key("Гастроном"),
        building: Building::Store,
        desc: Key("Сыр, колбаса и конфеты + реклама сыра"),
        units: &[
            unit(1, Purchase, Goods(Cheese)),
            unit(2, Retail, Goods(Cheese)).from(&[1]),
            unit(4, Purchase, Goods(Sausage)),
            unit(5, Retail, Goods(Sausage)).from(&[4]),
            unit(7, Purchase, Goods(Candy)),
            unit(8, Retail, Goods(Candy)).from(&[7]),
            unit(3, Advertise, Goods(Cheese)),
        ],
    },
    Template {
        key: "market",
        name: Key("Продукты у дома"),
        building: Building::Store,
        desc: Key("Яйца, макароны и масло + реклама"),
        units: &[
            unit(1, Purchase, Goods(Eggs)),
            unit(2, Retail, Goods(Eggs)).from(&[1]),
            unit(4, Purchase, Goods(Pasta)),
            unit(5, Retail, Goods(Pasta)).from(&[4]),
            unit(7, Purchase, Goods(SunOil)),
            unit(8, Retail, Goods(SunOil)).from(&[7]),
            unit(3, Advertise, Goods(Eggs)),
        ],
    },
    Template {
        key: "snacks",
        name: Key("Напитки и снеки"),
        building: Building::Store,
        desc: Key("Газировка, сок и чипсы + реклама"),
        units: &[
            unit(1, Purchase, Goods(Soda)),
            unit(2, Retail, Goods(Soda)).from(&[1]),
            unit(4, Purchase, Goods(Juice)),
            unit(5, Retail, Goods(Juice)).from(&[4]),
            unit(7, Purchase, Goods(Crisps)),
            unit(8, Retail, Goods(Crisps)).from(&[7]),
            unit(3, Advertise, Goods(Soda)),
        ],
    },
    Template {
        key: "fashion",
        name: Key("Джинсы и обувь"),
        building: Building::Store,
        desc: Key("Джинсы и обувь + реклама"),
        units: &[
            unit(1, Purchase, Goods(Jeans)),
            unit(2, Retail, Goods(Jeans)).from(&[1]),
            unit(4, Purchase, Goods(Shoes)),
            unit(5, Retail, Goods(Shoes)).from(&[4]),
            unit(3, Advertise, Goods(Jeans)),
        ],
    },
    Template {
        key: "toy_store",
        name: Key("Детский мир"),
        building: Building::Store,
        desc: Key("Игрушки и приставки + реклама"),
        units: &[
            unit(1, Purchase, Goods(Toys)),
            unit(2, Retail, Goods(Toys)).from(&[1]),
            unit(4, Purchase, Goods(Console)),
            unit(5, Retail, Goods(Console)).from(&[4]),
            unit(3, Advertise, Goods(Toys)),
        ],
    },
    Template {
        key: "home_tech",
        name: Key("Техника для дома"),
        building: Building::Store,
        desc: Key("Телевизоры, ноутбуки, бытовая техника + реклама"),
        units: &[
            unit(1, Purchase, Goods(Tv)),
            unit(2, Retail, Goods(Tv)).from(&[1]),
            unit(4, Purchase, Goods(Laptop)),
            unit(5, Retail, Goods(Laptop)).from(&[4]),
            unit(7, Purchase, Goods(Appliance)),
            unit(8, Retail, Goods(Appliance)).from(&[7]),
            unit(3, Advertise, Goods(Tv)),
        ],
    },
    Template {
        key: "coffee_shop",
        name: Key("Кофейня"),
        building: Building::Store,
        desc: Key("Молотый кофе и конфеты + реклама"),
        units: &[
            unit(1, Purchase, Goods(CoffeePack)),
            unit(2, Retail, Goods(CoffeePack)).from(&[1]),
            unit(4, Purchase, Goods(Candy)),
            unit(5, Retail, Goods(Candy)).from(&[4]),
            unit(3, Advertise, Goods(CoffeePack)),
        ],
    },
    Template {
        key: "academy_life",
        name: Key("Академия наук о жизни"),
        building: Building::Academy,
        desc: Key(
            "4 лаборатории: сельское хозяйство, пищевая, лёгкая промышленность, фармацевтика (втрое сильнее заводских)",
        ),
        units: &[
            unit(1, Research, Study(Industry::Agro)),
            unit(2, Research, Study(Industry::Food)),
            unit(3, Research, Study(Industry::Textile)),
            unit(4, Research, Study(Industry::Pharma)),
        ],
    },
    Template {
        key: "academy_tech",
        name: Key("Технический университет"),
        building: Building::Academy,
        desc: Key(
            "4 лаборатории: металлургия, стройматериалы, электроника, нефтехимия (втрое сильнее заводских)",
        ),
        units: &[
            unit(1, Research, Study(Industry::Metal)),
            unit(2, Research, Study(Industry::Materials)),
            unit(3, Research, Study(Industry::Electronics)),
            unit(4, Research, Study(Industry::Petro)),
        ],
    },
    Template {
        key: "refinery",
        name: Key("Нефтеперерабатывающий завод"),
        building: Building::Petrochem,
        desc: Key("Нефть → бензин → опт (для заправок)"),
        units: &[
            unit(1, Purchase, Goods(Crude)),
            unit(2, Manufacture, Goods(Fuel)).from(&[1]),
            unit(3, Sales, Goods(Fuel)).from(&[2]),
        ],
    },
    Template {
        key: "gas_station",
        name: Key("Заправка"),
        building: Building::GasStation,
        desc: Key("Бензин + реклама"),
        units: &[
            unit(1, Purchase, Goods(Fuel)),
            unit(2, Retail, Goods(Fuel)).from(&[1]),
            unit(3, Advertise, Goods(Fuel)),
        ],
    },
    Template {
        key: "car_dealer",
        name: Key("Автосалон"),
        building: Building::CarShop,
        desc: Key("Легковые, фургоны и грузовики в одном зале + реклама"),
        units: &[
            unit(1, Purchase, Goods(Car)).extra(&[Van, Truck]),
            unit(2, Retail, Goods(Car)).extra(&[Van, Truck]).from(&[1]),
            unit(3, Advertise, Goods(Car)),
        ],
    },
    Template {
        key: "car_plant",
        name: Key("Автозавод"),
        building: Building::CarPlant,
        desc: Key("Двигатели, шины, сталь, стекло, микросхемы, пластик → легковые → опт"),
        units: &[
            unit(1, Purchase, Goods(Engine)).extra(&[Tires]),
            unit(2, Purchase, Goods(Steel)),
            unit(3, Purchase, Goods(Glass)),
            unit(4, Purchase, Goods(Chip)),
            unit(6, Purchase, Goods(Plastic)),
            unit(5, Manufacture, Goods(Car)).from(&[1, 2, 3, 4, 6]),
            unit(8, Sales, Goods(Car)).from(&[5]),
        ],
    },
    Template {
        key: "logistics_co",
        name: Key("Транспортная компания"),
        building: Building::Logistics,
        desc: Key(
            "Грузовики и бензин → свой автопарк: возит ваши грузы между городами без платы перевозчику",
        ),
        units: &[
            unit(1, Purchase, Goods(Truck)),
            unit(4, Purchase, Goods(Fuel)),
            unit(2, Fleet, Goods(Truck)).from(&[1, 4]),
        ],
    },
];
