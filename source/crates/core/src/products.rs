//! Товары, отрасли и породы леса.
//!
//! Перевод: все строки этого файла — ключи.

use crate::buildings::Building::{self, *};
use crate::research::Line;
use di_lang::Key;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ProductKind {
    /// Сырьё.
    Raw,
    /// Полуфабрикат.
    Mid,
    /// Товар для магазинов.
    Final,
}

/// Лучшие для культуры температура и влажность.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Climate {
    pub temp: f64,
    pub humidity: f64,
}

#[derive(Debug)]
pub struct ProductDef {
    pub name: Key,
    pub kind: ProductKind,
    /// Базовая цена, $.
    pub base_price: f64,
    /// Сколько входа нужно на единицу выхода; пусто — товар добывают или растят.
    pub recipe: &'static [(Product, f64)],
    /// В каком здании товар делают; `None`, если рецепта нет.
    pub plant: Option<Building>,
    /// Покупок на жителя в день.
    pub demand: f64,
    /// 0..1: насколько спрос растёт с достатком города.
    pub luxury: f64,
    /// Климат фермерской культуры.
    pub grow: Option<Climate>,
    /// Добыча отдела первого уровня в день.
    pub mine_rate: Option<f64>,
    /// Продаётся только в аптеках.
    pub pharmacy: bool,
    /// Вес единицы, кг.
    pub kg: f64,
}

const fn product(name: &'static str, kind: ProductKind, base_price: f64, kg: f64) -> ProductDef {
    ProductDef {
        name: Key(name),
        kind,
        base_price,
        recipe: &[],
        plant: None,
        demand: 0.0,
        luxury: 0.0,
        grow: None,
        mine_rate: None,
        pharmacy: false,
        kg,
    }
}

const fn raw(name: &'static str, base_price: f64) -> ProductDef {
    product(name, ProductKind::Raw, base_price, 100.0)
}

const fn mid(name: &'static str, base_price: f64) -> ProductDef {
    product(name, ProductKind::Mid, base_price, 40.0)
}

/// Товар для магазинов: цена, покупок на жителя в день, доля роскоши.
const fn goods(name: &'static str, base_price: f64, demand: f64, luxury: f64) -> ProductDef {
    ProductDef {
        demand,
        luxury,
        ..product(name, ProductKind::Final, base_price, 5.0)
    }
}

impl ProductDef {
    const fn made(mut self, plant: Building, recipe: &'static [(Product, f64)]) -> Self {
        self.plant = Some(plant);
        self.recipe = recipe;
        self
    }

    const fn grow(mut self, temp: f64, humidity: f64) -> Self {
        self.grow = Some(Climate { temp, humidity });
        self
    }

    const fn mined(mut self, rate: f64) -> Self {
        self.mine_rate = Some(rate);
        self
    }

    const fn pharmacy(mut self) -> Self {
        self.pharmacy = true;
        self
    }

    const fn kg(mut self, kg: f64) -> Self {
        self.kg = kg;
        self
    }
}

use Product::*;

keyed_table! {
    /// Товар.
    pub enum Product: ProductDef {
        // первая очередь: сырьё, полуфабрикаты, товары
        Wheat = "wheat" => raw("Пшеница", 4.0).grow(15.0, 55.0),
        Cotton = "cotton" => raw("Хлопок", 5.0).grow(24.0, 65.0),
        Timber = "timber" => raw("Древесина", 3.0),
        Gold = "gold" => raw("Золото", 60.0).mined(20.0).kg(1.0),
        Iron = "iron" => raw("Железная руда", 6.0).mined(220.0).kg(200.0),
        Coal = "coal" => raw("Уголь", 4.0).mined(260.0).kg(200.0),
        Milk = "milk" => goods("Молоко", 6.0, 0.015, 0.0).grow(12.0, 65.0),
        Flour = "flour" => mid("Мука", 9.0).made(Factory, &[(Wheat, 2.0)]),
        Fabric = "fabric" => mid("Ткань", 14.0).made(Factory, &[(Cotton, 2.0)]),
        Planks = "planks" => mid("Доски", 8.0).made(Factory, &[(Timber, 2.0)]),
        Steel = "steel" => mid("Сталь", 22.0).made(Factory, &[(Iron, 2.0), (Coal, 1.0)]).kg(120.0),
        Bread = "bread" => goods("Хлеб", 18.0, 0.02, 0.0).made(Factory, &[(Flour, 1.0)]),
        TShirt = "tshirt" => goods("Футболка", 45.0, 0.004, 0.4).made(Factory, &[(Fabric, 1.0)]),
        Ring = "ring" => goods("Золотое кольцо", 320.0, 0.0004, 1.0).made(Factory, &[(Gold, 1.0)]).kg(0.02),
        Furniture = "furniture" => goods("Мебель", 60.0, 0.002, 0.6).made(Factory, &[(Planks, 4.0)]).kg(40.0),
        Tools = "tools" => goods("Инструменты", 55.0, 0.003, 0.2).made(Factory, &[(Steel, 1.0)]),
        // стройматериалы (идут и на постройку недвижимости)
        Sand = "sand" => raw("Песок", 1.5).kg(150.0),
        Clay = "clay" => raw("Глина", 1.5).kg(150.0),
        Limestone = "limestone" => raw("Известняк", 2.0).kg(200.0),
        Brick = "brick" => mid("Кирпич", 4.0).made(Factory, &[(Clay, 2.0)]).kg(60.0),
        Tiles = "tiles" => mid("Черепица", 5.0).made(Factory, &[(Clay, 2.0)]),
        Cement = "cement" => mid("Цемент", 7.0).made(Factory, &[(Limestone, 2.0), (Clay, 1.0)]).kg(100.0),
        Concrete = "concrete" => mid("Бетон", 10.0).made(Factory, &[(Cement, 1.0), (Sand, 2.0)]).kg(200.0),
        Glass = "glass" => mid("Стекло", 6.0).made(Factory, &[(Sand, 2.0)]),
        // микросхемы и электроника
        CopperOre = "copperOre" => raw("Медная руда", 8.0).mined(180.0).kg(200.0),
        Copper = "copper" => mid("Медь", 22.0).made(Factory, &[(CopperOre, 2.0), (Coal, 1.0)]),
        Silicon = "silicon" => mid("Кремний", 14.0).made(Factory, &[(Sand, 3.0), (Coal, 1.0)]),
        Wafer = "wafer" => mid("Кремниевая пластина", 30.0).made(Factory, &[(Silicon, 1.0)]).kg(0.2),
        Chip = "chip" => mid("Микросхема", 90.0).made(Factory, &[(Wafer, 1.0), (Copper, 1.0)]).kg(0.05),
        Phone = "phone" => goods("Телефон", 260.0, 0.0015, 0.6).made(Factory, &[(Chip, 1.0), (Glass, 2.0)]).kg(0.3),
        Computer = "computer" => goods("Компьютер", 700.0, 0.0005, 0.8).made(Factory, &[(Chip, 3.0), (Steel, 2.0)]).kg(8.0),
        // медицина: травы + химикаты → лекарства; микросхемы + сталь + стекло → медтехника
        Herbs = "herbs" => raw("Лекарственные травы", 6.0).grow(20.0, 60.0),
        Chemicals = "chemicals" => mid("Химикаты", 12.0).made(Factory, &[(Limestone, 1.0), (Coal, 1.0)]),
        Drugs = "drugs" => goods("Лекарства", 40.0, 0.004, 0.2).made(Factory, &[(Herbs, 2.0), (Chemicals, 1.0)]).pharmacy().kg(0.2),
        MedEquip = "medequip" => mid("Медтехника", 420.0).made(Factory, &[(Chip, 1.0), (Steel, 2.0), (Glass, 2.0)]).kg(30.0),
        // поля и скот
        SugarBeet = "sugarbeet" => raw("Сахарная свёкла", 3.0).grow(14.0, 60.0),
        Sunflower = "sunflower" => raw("Подсолнечник", 4.0).grow(22.0, 45.0),
        Potato = "potato" => raw("Картофель", 3.0).grow(14.0, 70.0),
        Fruit = "fruit" => raw("Фрукты", 5.0).grow(22.0, 60.0),
        Coffee = "coffee" => raw("Кофейные зёрна", 9.0).grow(26.0, 75.0),
        Cattle = "cattle" => raw("Скот на мясо", 12.0).grow(14.0, 60.0).kg(400.0),
        Eggs = "eggs" => goods("Яйца", 5.0, 0.012, 0.0).grow(16.0, 55.0),
        // пищевая промышленность
        Sugar = "sugar" => mid("Сахар", 11.0).made(FoodPlant, &[(SugarBeet, 3.0)]),
        SunOil = "sunoil" => goods("Подсолнечное масло", 16.0, 0.004, 0.1).made(FoodPlant, &[(Sunflower, 3.0)]),
        Pasta = "pasta" => goods("Макароны", 24.0, 0.006, 0.1).made(FoodPlant, &[(Flour, 2.0)]),
        Crisps = "crisps" => goods("Чипсы", 12.0, 0.006, 0.3).made(FoodPlant, &[(Potato, 2.0)]),
        CoffeePack = "coffeepack" => goods("Молотый кофе", 30.0, 0.003, 0.5).made(FoodPlant, &[(Coffee, 2.0)]),
        Cheese = "cheese" => goods("Сыр", 35.0, 0.004, 0.4).made(Dairy, &[(Milk, 4.0)]),
        Butter = "butter" => goods("Сливочное масло", 26.0, 0.004, 0.2).made(Dairy, &[(Milk, 3.0)]),
        Meat = "meat" => goods("Мясо", 22.0, 0.008, 0.3).made(MeatPlant, &[(Cattle, 1.0)]),
        Sausage = "sausage" => goods("Колбаса", 34.0, 0.005, 0.3).made(MeatPlant, &[(Meat, 1.0)]),
        Leather = "leather" => mid("Кожа", 18.0).made(MeatPlant, &[(Cattle, 1.0)]),
        Candy = "candy" => goods("Конфеты", 28.0, 0.005, 0.4).made(Confectionery, &[(Sugar, 1.0), (Milk, 1.0)]),
        Juice = "juice" => goods("Сок", 15.0, 0.006, 0.3).made(Drinks, &[(Fruit, 2.0)]),
        Soda = "soda" => goods("Газировка", 14.0, 0.007, 0.2).made(Drinks, &[(Sugar, 1.0)]),
        // лёгкая промышленность
        Jeans = "jeans" => goods("Джинсы", 60.0, 0.003, 0.4).made(Factory, &[(Fabric, 2.0)]),
        Shoes = "shoes" => goods("Обувь", 75.0, 0.003, 0.4).made(Factory, &[(Leather, 2.0)]),
        // нефть и пластик
        Crude = "crude" => raw("Нефть", 10.0).mined(200.0).kg(150.0),
        Plastic = "plastic" => mid("Пластик", 25.0).made(Petrochem, &[(Crude, 2.0)]),
        Toys = "toys" => goods("Игрушки", 40.0, 0.004, 0.3).made(Petrochem, &[(Plastic, 1.0)]),
        // бытовая электроника
        Battery = "battery" => mid("Аккумулятор", 65.0).made(TechPlant, &[(Copper, 1.0), (Chemicals, 2.0)]),
        Tv = "tv" => goods("Телевизор", 480.0, 0.0006, 0.6).made(TechPlant, &[(Chip, 2.0), (Glass, 3.0), (Plastic, 2.0)]),
        Laptop = "laptop" => goods("Ноутбук", 950.0, 0.0004, 0.8).made(TechPlant, &[(Chip, 3.0), (Battery, 1.0), (Plastic, 2.0)]),
        Console = "console" => goods("Игровая приставка", 420.0, 0.0005, 0.7).made(TechPlant, &[(Chip, 2.0), (Plastic, 2.0)]),
        Appliance = "appliance" => goods("Бытовая техника", 560.0, 0.0005, 0.5).made(TechPlant, &[(Steel, 3.0), (Plastic, 2.0), (Chip, 1.0)]),
        // топливо и автомобили
        Fuel = "fuel" => goods("Бензин", 20.0, 0.01, 0.2).made(Petrochem, &[(Crude, 2.0)]).kg(40.0),
        Rubber = "rubber" => mid("Резина", 18.0).made(Petrochem, &[(Crude, 1.0), (Chemicals, 1.0)]),
        Tires = "tires" => mid("Шины", 45.0).made(CarPlant, &[(Rubber, 2.0)]).kg(10.0),
        Engine = "engine" => mid("Двигатель", 260.0).made(CarPlant, &[(Steel, 4.0), (Copper, 1.0)]).kg(180.0),
        Car = "car" => goods("Легковой автомобиль", 2400.0, 0.00012, 0.8).made(CarPlant, &[(Engine, 1.0), (Steel, 6.0), (Tires, 4.0), (Glass, 4.0), (Chip, 1.0), (Plastic, 3.0)]).kg(1300.0),
        Van = "van" => goods("Фургон", 3200.0, 0.00004, 0.3).made(CarPlant, &[(Engine, 1.0), (Steel, 9.0), (Tires, 4.0), (Glass, 3.0), (Chip, 1.0)]).kg(2200.0),
        Truck = "truck" => goods("Грузовик", 5200.0, 0.00003, 0.2).made(CarPlant, &[(Engine, 2.0), (Steel, 14.0), (Tires, 6.0), (Glass, 3.0), (Chip, 1.0)]).kg(7000.0),
    }
}

#[derive(Debug)]
pub struct IndustryDef {
    pub name: Key,
    pub products: &'static [Product],
}

keyed_table! {
    /// Отрасль: группа товаров для категорий магазинов и линий исследований.
    pub enum Industry: IndustryDef {
        Agro = "agro" => IndustryDef { name: Key("Сельское хозяйство"), products: &[Wheat, Cotton, Milk, Herbs, SugarBeet, Sunflower, Potato, Fruit, Coffee, Cattle, Eggs] },
        Food = "food" => IndustryDef { name: Key("Пищевая промышленность"), products: &[Flour, Bread, Sugar, SunOil, Pasta, Crisps, CoffeePack, Cheese, Butter, Meat, Sausage, Candy, Juice, Soda] },
        Textile = "textile" => IndustryDef { name: Key("Лёгкая промышленность"), products: &[Fabric, TShirt, Leather, Jeans, Shoes] },
        Wood = "wood" => IndustryDef { name: Key("Лес и мебель"), products: &[Timber, Planks, Furniture] },
        Metal = "metal" => IndustryDef { name: Key("Металлургия"), products: &[Iron, Coal, Gold, Steel, Tools, Ring] },
        Materials = "materials" => IndustryDef { name: Key("Стройматериалы"), products: &[Sand, Clay, Limestone, Brick, Tiles, Cement, Concrete, Glass] },
        Electronics = "electronics" => IndustryDef { name: Key("Электроника"), products: &[CopperOre, Copper, Silicon, Wafer, Chip, Phone, Computer, Battery, Tv, Laptop, Console, Appliance] },
        Petro = "petro" => IndustryDef { name: Key("Нефтехимия"), products: &[Crude, Plastic, Toys, Fuel, Rubber] },
        Pharma = "pharma" => IndustryDef { name: Key("Фармацевтика"), products: &[Chemicals, Drugs, MedEquip] },
        Auto = "auto" => IndustryDef { name: Key("Автопром"), products: &[Tires, Engine, Car, Van, Truck] },
    }
}

/// Категория товара: в одном отделе закупки или зале уживаются товары одной категории.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    Industry(Industry),
    /// Бензин продают отдельно от остальной нефтехимии — на заправках.
    Fuel,
}

impl Category {
    pub const fn key(self) -> &'static str {
        match self {
            Self::Industry(industry) => industry.key(),
            Self::Fuel => "fuel",
        }
    }
}

const INDUSTRY_OF: [Industry; Product::COUNT] = {
    let mut of = [Industry::Agro; Product::COUNT];
    let mut i = 0;
    while i < Industry::COUNT {
        let products = Industry::ALL[i].def().products;
        let mut j = 0;
        while j < products.len() {
            of[products[j].index()] = Industry::ALL[i];
            j += 1;
        }
        i += 1;
    }
    of
};

const LINE_OF: [Line; Product::COUNT] = {
    let mut of = [Line::Farming; Product::COUNT];
    let mut i = 0;
    while i < Line::COUNT {
        let products = Line::ALL[i].def().products;
        let mut j = 0;
        while j < products.len() {
            of[products[j].index()] = Line::ALL[i];
            j += 1;
        }
        i += 1;
    }
    of
};

impl Product {
    pub const fn industry(self) -> Industry {
        INDUSTRY_OF[self.index()]
    }

    /// Линия исследований товара: у каждого товара она ровно одна.
    pub const fn line(self) -> Line {
        LINE_OF[self.index()]
    }

    pub const fn category(self) -> Category {
        match self {
            // молоко и яйца — продукция ферм, но на полке стоят с едой
            Milk | Eggs => Category::Industry(Industry::Food),
            Fuel => Category::Fuel,
            _ => Category::Industry(self.industry()),
        }
    }
}

#[derive(Debug)]
pub struct WoodDef {
    pub name: Key,
    /// Порода растёт там, где не теплее.
    pub max_temp: f64,
    /// Прибавка к качеству древесины.
    pub bonus: f64,
    /// Модель дерева.
    pub tree: &'static str,
}

keyed_table! {
    /// Порода леса по климату участка: прибавляет качество древесины, а с ним дорожают доски и мебель.
    pub enum Wood: WoodDef {
        Pine = "pine" => WoodDef { name: Key("Сосна"), max_temp: 7.0, bonus: 0.0, tree: "tree_pine" },
        Birch = "birch" => WoodDef { name: Key("Берёза"), max_temp: 13.0, bonus: 10.0, tree: "tree_tall" },
        Oak = "oak" => WoodDef { name: Key("Дуб"), max_temp: 20.0, bonus: 22.0, tree: "tree_round" },
        Mahogany = "mahogany" => WoodDef { name: Key("Красное дерево"), max_temp: f64::INFINITY, bonus: 38.0, tree: "tree_round" },
    }
}
