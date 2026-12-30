//! Исследования по этапам: очки отдела «Исследования» идут в выбранную линию.
//!
//! Два основных вида линий:
//! - поколения товара (телефоны, компьютеры, авто…): этап — новое поколение со своим названием. Товар на складе
//!   помнит поколение; новое дороже и привлекательнее, старые продаются хуже там, где на рынке есть новее;
//! - технологии производства (топор → бензопила → харвестер): качество, выработка, затраты на единицу.
//!
//! Перевод: все строки этого файла — ключи.

use crate::products::{
    Industry,
    Product::{self, *},
};
use di_lang::{Key, Phrase, num, phrase};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LineKind {
    /// Технологии производства.
    Tech,
    /// Поколения товара.
    Gen,
    /// Банковские технологии: клиенты, невозвраты, обслуживание.
    Bank,
}

/// Действие этапа или накопленное действие линии.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Effects {
    /// Прибавка к качеству работы отдела.
    pub quality: f64,
    /// Множитель выработки.
    pub output: f64,
    /// Множитель затрат на единицу: больше 1 — дороже производить.
    pub cost: f64,
    /// Множитель рыночной цены поколения.
    pub price: f64,
    /// Множитель числа клиентов банка.
    pub clients: f64,
    /// Множитель невозвратов банка.
    pub risk: f64,
}

impl Effects {
    pub const NONE: Self = Self {
        quality: 0.0,
        output: 1.0,
        cost: 1.0,
        price: 1.0,
        clients: 1.0,
        risk: 1.0,
    };

    fn then(self, next: &Self) -> Self {
        Self {
            quality: self.quality + next.quality,
            output: self.output * next.output,
            cost: self.cost * next.cost,
            price: self.price * next.price,
            clients: self.clients * next.clients,
            risk: self.risk * next.risk,
        }
    }

    /// Действие словами, для окна исследований.
    pub fn describe(&self) -> Phrase {
        let mut parts = Vec::new();
        if self.quality != 0.0 {
            parts.push(phrase!("качество +{quality}", quality = self.quality));
        }
        for (key, mul) in [
            (Key("выработка {change}%"), self.output),
            (Key("цена {change}%"), self.price),
            (Key("затраты на ед. {change}%"), self.cost),
            (Key("клиенты {change}%"), self.clients),
            (Key("невозвраты {change}%"), self.risk),
        ] {
            if mul != 1.0 {
                let change = num(((mul - 1.0) * 100.0 + 0.5).floor(), 0).plus();
                parts.push(Phrase::new(key.0, [("change", change.into())]));
            }
        }
        Phrase::list(parts)
    }
}

#[derive(Debug)]
pub struct StageDef {
    pub name: Key,
    pub effects: Effects,
    /// Прорыв: этап, который в истории стоил особенно дорого (множитель к цене).
    pub breakthrough: f64,
}

#[derive(Debug)]
pub struct LineDef {
    pub name: Key,
    /// Отрасль; `None` — банки.
    pub industry: Option<Industry>,
    pub kind: LineKind,
    /// Сложность: во сколько раз этап дороже этапа простейшей линии (топор, плуг).
    pub hard: f64,
    pub products: &'static [Product],
    /// Как делали до исследований (этап 0).
    pub base: Key,
    pub stages: &'static [StageDef],
}

const fn stage(name: &'static str) -> StageDef {
    StageDef {
        name: Key(name),
        effects: Effects::NONE,
        breakthrough: 1.0,
    }
}

impl StageDef {
    const fn q(mut self, quality: f64) -> Self {
        self.effects.quality = quality;
        self
    }

    const fn out(mut self, mul: f64) -> Self {
        self.effects.output = mul;
        self
    }

    const fn cost(mut self, mul: f64) -> Self {
        self.effects.cost = mul;
        self
    }

    const fn price(mut self, mul: f64) -> Self {
        self.effects.price = mul;
        self
    }

    const fn clients(mut self, mul: f64) -> Self {
        self.effects.clients = mul;
        self
    }

    const fn risk(mut self, mul: f64) -> Self {
        self.effects.risk = mul;
        self
    }

    const fn breakthrough(mut self, mul: f64) -> Self {
        self.breakthrough = mul;
        self
    }
}

keyed_table! {
    /// Линия исследований.
    pub enum Line: LineDef {
        Farming = "farming" => LineDef { name: Key("Земледелие"), industry: Some(Industry::Agro), kind: LineKind::Tech, hard: 1.0, products: &[Wheat, Cotton, Herbs, SugarBeet, Sunflower, Potato, Fruit, Coffee], base: Key("Соха и серп"), stages: &[
            stage("Железный плуг").q(2.0).out(1.1),
            stage("Конная сеялка").q(2.0).out(1.1),
            stage("Севооборот").q(4.0),
            stage("Паровой трактор").out(1.2).cost(1.08),
            stage("Минеральные удобрения").q(4.0).out(1.15).cost(1.06),
            stage("Зерноуборочный комбайн").out(1.2).cost(1.05),
            stage("Капельный полив").q(5.0).out(1.1),
            stage("Селекция сортов").q(8.0).breakthrough(1.2),
            stage("Защита растений").q(3.0).out(1.1),
            stage("GPS-агротехника и дроны").out(1.1).cost(0.88).breakthrough(1.4),
        ] },
        Livestock = "livestock" => LineDef { name: Key("Животноводство"), industry: Some(Industry::Agro), kind: LineKind::Tech, hard: 1.0, products: &[Milk, Cattle, Eggs], base: Key("Пастбище и ручная дойка"), stages: &[
            stage("Тёплый хлев").q(3.0),
            stage("Сенокосилка").out(1.1),
            stage("Комбикорм").q(4.0).out(1.1).cost(1.05),
            stage("Доильный аппарат").out(1.2),
            stage("Ветеринарные прививки").q(6.0),
            stage("Племенная селекция").q(6.0).out(1.1),
            stage("Птицефабрика").out(1.2).cost(0.95),
            stage("Доильный робот").out(1.15).cost(0.85).breakthrough(1.3),
        ] },
        Milling = "milling" => LineDef { name: Key("Мука, хлеб и макароны"), industry: Some(Industry::Food), kind: LineKind::Tech, hard: 1.1, products: &[Flour, Bread, Pasta], base: Key("Ручные жернова"), stages: &[
            stage("Водяная мельница").out(1.15),
            stage("Паровая мельница").out(1.15).cost(1.05),
            stage("Вальцовая мельница").q(5.0),
            stage("Печь с конвейером").out(1.2),
            stage("Тестомесильная машина").q(4.0).cost(0.95),
            stage("Макаронный пресс").q(4.0).out(1.1),
            stage("Автоматическая линия").out(1.2).cost(0.9),
        ] },
        FoodProcessing = "foodproc" => LineDef { name: Key("Переработка продуктов"), industry: Some(Industry::Food), kind: LineKind::Tech, hard: 1.3, products: &[Sugar, SunOil, Crisps, CoffeePack, Juice, Soda, Candy], base: Key("Ручная выжимка"), stages: &[
            stage("Винтовой пресс").out(1.15),
            stage("Пастеризация").q(6.0),
            stage("Консервирование").q(3.0).out(1.1),
            stage("Холодильная цепь").q(5.0).cost(1.05),
            stage("Вакуумная упаковка").q(4.0),
            stage("Асептический розлив").q(4.0).out(1.1),
            stage("Роботизированная линия").out(1.25).cost(0.9),
        ] },
        DairyMeat = "dairymeat" => LineDef { name: Key("Молоко и мясо"), industry: Some(Industry::Food), kind: LineKind::Tech, hard: 1.2, products: &[Cheese, Butter, Meat, Sausage, Leather], base: Key("Погреб-ледник"), stages: &[
            stage("Сепаратор сливок").out(1.15),
            stage("Пастеризация молока").q(6.0),
            stage("Холодильные камеры").q(5.0).cost(1.05),
            stage("Колбасный шприц").out(1.2),
            stage("Дубление хромом").q(4.0),
            stage("Вакуумная упаковка").q(4.0),
            stage("Автоматическая линия разделки").out(1.2).cost(0.9),
        ] },
        Textile = "textile" => LineDef { name: Key("Ткани и одежда"), industry: Some(Industry::Textile), kind: LineKind::Tech, hard: 1.2, products: &[Fabric, TShirt, Jeans, Shoes], base: Key("Прялка"), stages: &[
            stage("Самопрялка «Дженни»").out(1.15),
            stage("Механический ткацкий станок").out(1.2),
            stage("Швейная машина").q(4.0).out(1.1),
            stage("Анилиновые красители").q(5.0),
            stage("Синтетические волокна").q(3.0).cost(0.92),
            stage("Конвейерный пошив").out(1.2),
            stage("Раскрой с ЧПУ").q(4.0).cost(0.95),
            stage("3D-трикотаж").q(6.0).cost(1.05),
        ] },
        Logging = "logging" => LineDef { name: Key("Лесозаготовка"), industry: Some(Industry::Wood), kind: LineKind::Tech, hard: 1.0, products: &[Timber], base: Key("Топор"), stages: &[
            stage("Двуручная пила").out(1.15),
            stage("Лучковая пила").q(2.0).out(1.1),
            stage("Бензопила").out(1.4).cost(1.15).breakthrough(1.2),
            stage("Трелёвочный трактор").out(1.15).cost(1.05),
            stage("Валочно-пакетирующая машина").out(1.2),
            stage("Харвестер").q(4.0).out(1.2).cost(0.95).breakthrough(1.3),
            stage("Аэрофотосъёмка леса").q(5.0).cost(0.9),
        ] },
        Woodwork = "woodwork" => LineDef { name: Key("Деревообработка"), industry: Some(Industry::Wood), kind: LineKind::Tech, hard: 1.4, products: &[Planks, Furniture], base: Key("Ручной рубанок"), stages: &[
            stage("Водяная пилорама").out(1.2),
            stage("Паровая лесопилка").out(1.15).cost(1.05),
            stage("Ленточная пила").q(3.0).cost(0.95),
            stage("Сушильная камера").q(6.0),
            stage("Фуговальный станок").q(4.0),
            stage("Станок с ЧПУ").q(5.0).out(1.15).cost(1.05).breakthrough(1.3),
            stage("Лазерный раскрой").q(4.0).cost(0.9).breakthrough(1.3),
        ] },
        Mining = "mining" => LineDef { name: Key("Горное дело"), industry: Some(Industry::Metal), kind: LineKind::Tech, hard: 1.5, products: &[Iron, Coal, Gold, CopperOre], base: Key("Кайло и лопата"), stages: &[
            stage("Шахтная крепь").out(1.1),
            stage("Чёрный порох").out(1.15),
            stage("Динамит").out(1.2).cost(1.05).breakthrough(1.2),
            stage("Отбойный молоток").out(1.15),
            stage("Электровоз в шахте").out(1.1).cost(0.95),
            stage("Обогатительная фабрика").q(8.0).cost(1.05),
            stage("Проходческий комбайн").out(1.2),
            stage("Автономные самосвалы").out(1.1).cost(0.88).breakthrough(1.4),
        ] },
        Steel = "steel" => LineDef { name: Key("Сталь и металлоизделия"), industry: Some(Industry::Metal), kind: LineKind::Tech, hard: 2.0, products: &[Steel, Tools, Ring], base: Key("Сыродутная печь"), stages: &[
            stage("Доменная печь").out(1.2),
            stage("Бессемеровский конвертер").out(1.15).cost(0.95),
            stage("Мартеновская печь").q(5.0),
            stage("Прокатный стан").out(1.15),
            stage("Кислородный конвертер").q(4.0).cost(0.92).breakthrough(1.2),
            stage("Электродуговая печь").q(4.0).cost(1.05),
            stage("Непрерывная разливка").out(1.15).cost(0.9),
        ] },
        Materials = "materials" => LineDef { name: Key("Стройматериалы"), industry: Some(Industry::Materials), kind: LineKind::Tech, hard: 1.5, products: &[Sand, Clay, Limestone, Brick, Tiles, Cement, Concrete, Glass], base: Key("Ручная формовка"), stages: &[
            stage("Кольцевая печь Гофмана").out(1.2),
            stage("Портландцемент").q(6.0),
            stage("Вращающаяся печь").out(1.15).cost(1.05),
            stage("Ленточный пресс").out(1.15),
            stage("Флоат-стекло").q(6.0),
            stage("Автоклавный газобетон").q(3.0).cost(0.9),
            stage("Роботизированный завод").out(1.2).cost(0.92),
        ] },
        Chips = "chips" => LineDef { name: Key("Компоненты электроники"), industry: Some(Industry::Electronics), kind: LineKind::Tech, hard: 5.0, products: &[Copper, Silicon, Wafer, Chip, Battery], base: Key("Электронная лампа"), stages: &[
            stage("Транзистор").q(4.0).out(1.1).breakthrough(1.3),
            stage("Интегральная схема").q(4.0).out(1.15).breakthrough(1.3),
            stage("Микропроцессор").q(5.0).breakthrough(1.4),
            stage("Фотолитография 1 мкм").out(1.15).cost(1.05),
            stage("Литий-ионный аккумулятор").q(4.0),
            stage("Техпроцесс 90 нм").q(4.0).out(1.1),
            stage("FinFET 14 нм").q(5.0).cost(1.08),
            stage("EUV-литография 3 нм").q(8.0).cost(1.15).breakthrough(1.6),
        ] },
        Phones = "phones" => LineDef { name: Key("Телефоны"), industry: Some(Industry::Electronics), kind: LineKind::Gen, hard: 5.5, products: &[Phone], base: Key("Автомобильный радиотелефон"), stages: &[
            stage("Портативный «кирпич» 1G").q(3.0).cost(1.04).price(1.1),
            stage("Кнопочный GSM-телефон").q(3.0).cost(0.95).price(1.1),
            stage("Раскладушка с цветным экраном").q(3.0).cost(1.04).price(1.08),
            stage("Камерофон").q(3.0).cost(1.04).price(1.08),
            stage("Смартфон с клавиатурой").q(3.0).cost(1.06).price(1.12),
            stage("Сенсорный смартфон").q(4.0).cost(1.08).price(1.18).breakthrough(1.5),
            stage("4G-смартфон").q(3.0).cost(1.03).price(1.08),
            stage("Безрамочный с биометрией").q(3.0).cost(1.05).price(1.1),
            stage("Складной 5G-смартфон").q(4.0).cost(1.1).price(1.15).breakthrough(1.3),
        ] },
        Computers = "computers" => LineDef { name: Key("Компьютеры и ноутбуки"), industry: Some(Industry::Electronics), kind: LineKind::Gen, hard: 5.0, products: &[Computer, Laptop], base: Key("Ламповая ЭВМ"), stages: &[
            stage("Транзисторная ЭВМ").q(3.0).cost(0.95).price(1.08),
            stage("Мини-ЭВМ на микросхемах").q(3.0).price(1.08),
            stage("Персональный компьютер").q(4.0).cost(0.92).price(1.15).breakthrough(1.4),
            stage("Графический интерфейс и мышь").q(4.0).cost(1.03).price(1.1),
            stage("Мультимедийный ПК с CD").q(3.0).cost(1.04).price(1.08),
            stage("Ноутбук с Wi-Fi").q(3.0).cost(1.05).price(1.1),
            stage("Ультрабук с SSD").q(4.0).cost(1.06).price(1.12),
            stage("ПК с ИИ-ускорителем").q(4.0).cost(1.1).price(1.15).breakthrough(1.4),
        ] },
        Tvs = "tvs" => LineDef { name: Key("Телевизоры"), industry: Some(Industry::Electronics), kind: LineKind::Gen, hard: 4.0, products: &[Tv], base: Key("Механическое телевидение"), stages: &[
            stage("Чёрно-белый ламповый").q(3.0).cost(0.95).price(1.1),
            stage("Цветной кинескоп").q(4.0).cost(1.06).price(1.15).breakthrough(1.3),
            stage("Пульт дистанционного управления").q(2.0).price(1.05),
            stage("Плазменная панель").q(4.0).cost(1.08).price(1.15),
            stage("ЖК Full HD").q(3.0).cost(0.95).price(1.08),
            stage("Smart TV").q(3.0).cost(1.04).price(1.1),
            stage("4K OLED").q(4.0).cost(1.08).price(1.12).breakthrough(1.3),
            stage("8K MicroLED").q(4.0).cost(1.12).price(1.15).breakthrough(1.4),
        ] },
        Consoles = "consoles" => LineDef { name: Key("Игровые приставки"), industry: Some(Industry::Electronics), kind: LineKind::Gen, hard: 4.5, products: &[Console], base: Key("Телеигра «пинг-понг»"), stages: &[
            stage("Сменные картриджи").q(3.0).price(1.1),
            stage("8-битная приставка").q(3.0).cost(0.96).price(1.08),
            stage("16-битная приставка").q(3.0).cost(1.03).price(1.1),
            stage("CD-приставка с 3D").q(4.0).cost(1.05).price(1.15).breakthrough(1.3),
            stage("DVD и онлайн-игры").q(3.0).cost(1.04).price(1.1),
            stage("Контроллер движения").q(3.0).cost(1.03).price(1.08),
            stage("Облачный гейминг").q(3.0).cost(0.95).price(1.08),
            stage("VR-приставка").q(4.0).cost(1.1).price(1.15).breakthrough(1.4),
        ] },
        Appliances = "appliances" => LineDef { name: Key("Бытовая техника"), industry: Some(Industry::Electronics), kind: LineKind::Gen, hard: 3.5, products: &[Appliance], base: Key("Ручная стиральная машина"), stages: &[
            stage("Электромотор").q(3.0).cost(1.04).price(1.1),
            stage("Холодильник с компрессором").q(4.0).cost(1.05).price(1.12),
            stage("Автоматическая стиральная машина").q(4.0).cost(1.04).price(1.12),
            stage("Микроволновая печь").q(3.0).price(1.08),
            stage("Посудомоечная машина").q(3.0).cost(1.03).price(1.08),
            stage("Инверторный мотор").q(3.0).cost(0.95).price(1.06),
            stage("Умный дом").q(4.0).cost(1.08).price(1.15),
        ] },
        Refining = "refining" => LineDef { name: Key("Нефть и пластик"), industry: Some(Industry::Petro), kind: LineKind::Tech, hard: 2.5, products: &[Crude, Plastic, Rubber, Toys, Fuel], base: Key("Перегонка в кубах"), stages: &[
            stage("Термический крекинг").out(1.15),
            stage("Каталитический крекинг").q(4.0).out(1.1),
            stage("Полиэтилен").q(4.0),
            stage("Синтетический каучук").q(3.0).cost(0.95),
            stage("Полипропилен и литьё под давлением").out(1.15),
            stage("Неэтилированный бензин Евро-5").q(5.0).cost(1.06),
            stage("Вторичная переработка пластика").cost(0.88),
            stage("Биопластик").q(7.0).cost(1.12),
        ] },
        Chemistry = "chemistry" => LineDef { name: Key("Химия"), industry: Some(Industry::Pharma), kind: LineKind::Tech, hard: 2.5, products: &[Chemicals], base: Key("Перегонка"), stages: &[
            stage("Серная кислота").out(1.15),
            stage("Содовый процесс Сольве").out(1.1).cost(0.92),
            stage("Синтез аммиака").q(5.0),
            stage("Нефтехимический синтез").out(1.15).cost(1.04),
            stage("Катализаторы").q(5.0).cost(0.95),
            stage("Зелёная химия").q(5.0).cost(1.08),
        ] },
        Drugs = "drugs" => LineDef { name: Key("Лекарства"), industry: Some(Industry::Pharma), kind: LineKind::Gen, hard: 6.0, products: &[Drugs], base: Key("Травяные настойки"), stages: &[
            stage("Синтетический аспирин").q(4.0).cost(0.96).price(1.1),
            stage("Сульфаниламиды").q(4.0).cost(1.03).price(1.1),
            stage("Пенициллин").q(6.0).cost(1.05).price(1.15).breakthrough(1.4),
            stage("Вакцины").q(5.0).cost(1.06).price(1.12).breakthrough(1.2),
            stage("Статины").q(4.0).cost(1.04).price(1.1),
            stage("Моноклональные антитела").q(5.0).cost(1.12).price(1.18).breakthrough(1.4),
            stage("мРНК-препараты").q(4.0).cost(1.06).price(1.12).breakthrough(1.3),
            stage("Генная терапия").q(6.0).cost(1.18).price(1.25).breakthrough(1.6),
        ] },
        MedEquip = "medequip" => LineDef { name: Key("Медтехника"), industry: Some(Industry::Pharma), kind: LineKind::Gen, hard: 5.5, products: &[MedEquip], base: Key("Стетоскоп"), stages: &[
            stage("Рентген").q(5.0).cost(1.06).price(1.15).breakthrough(1.3),
            stage("Электрокардиограф").q(4.0).cost(1.04).price(1.1),
            stage("УЗИ").q(4.0).cost(1.05).price(1.12),
            stage("Компьютерная томография").q(5.0).cost(1.08).price(1.15),
            stage("МРТ").q(5.0).cost(1.1).price(1.15).breakthrough(1.4),
            stage("Роботизированная хирургия").q(6.0).cost(1.12).price(1.2).breakthrough(1.5),
        ] },
        AutoParts = "autoparts" => LineDef { name: Key("Автокомпоненты"), industry: Some(Industry::Auto), kind: LineKind::Tech, hard: 3.0, products: &[Tires, Engine], base: Key("Литой чугунный блок"), stages: &[
            stage("Вулканизация резины").q(5.0),
            stage("Радиальные шины").q(4.0).out(1.1),
            stage("Алюминиевый блок").q(3.0).cost(1.05),
            stage("Турбонаддув").q(4.0).cost(1.05),
            stage("Роботизированная сварка").out(1.2).cost(0.9),
            stage("Аддитивное производство").q(5.0).cost(0.95),
        ] },
        Cars = "cars" => LineDef { name: Key("Автомобили"), industry: Some(Industry::Auto), kind: LineKind::Gen, hard: 4.0, products: &[Car, Van, Truck], base: Key("Паровая повозка"), stages: &[
            stage("Бензиновый мотор").q(4.0).cost(1.04).price(1.12).breakthrough(1.3),
            stage("Конвейерная сборка").q(2.0).cost(0.82).price(1.02).breakthrough(1.2),
            stage("Закрытый стальной кузов").q(4.0).cost(1.05).price(1.1),
            stage("Автоматическая коробка").q(3.0).cost(1.04).price(1.08),
            stage("Ремни и подушки безопасности").q(4.0).cost(1.04).price(1.08),
            stage("Инжектор и ABS").q(3.0).cost(1.03).price(1.08),
            stage("Гибрид").q(3.0).cost(1.06).price(1.1),
            stage("Электромобиль").q(4.0).cost(1.1).price(1.15).breakthrough(1.4),
            stage("Автопилот").q(4.0).cost(1.1).price(1.18).breakthrough(1.6),
        ] },
        Banking = "banking" => LineDef { name: Key("Банковские технологии"), industry: None, kind: LineKind::Bank, hard: 3.0, products: &[], base: Key("Сберегательные книжки"), stages: &[
            stage("Чековые книжки").clients(1.05),
            stage("Пластиковые карты").clients(1.12),
            stage("Банкоматы").cost(0.95).clients(1.08),
            stage("Интернет-банк").cost(0.92).clients(1.1).breakthrough(1.2),
            stage("Мобильный банк").clients(1.12),
            stage("Бесконтактная оплата").clients(1.08),
            stage("Кредитный скоринг").risk(0.75).breakthrough(1.2),
            stage("Голосовой ассистент").cost(0.92).clients(1.06),
            stage("ИИ-советник по финансам").clients(1.08).risk(0.85).breakthrough(1.5),
        ] },
    }
}

/// Очков за первый этап простейшей линии.
pub const BASE_COST: f64 = 400.0;
/// Прибавка качества от исследований не больше этой.
pub const MAX_QUALITY: f64 = 50.0;
/// Дней мира на поколение NPC-товаров при сложности 1.
pub const NPC_GEN_DAYS: f64 = 6000.0;

impl Line {
    pub const fn stage_count(self) -> u32 {
        self.def().stages.len() as u32
    }

    /// Очков на этап `stage` (с 1): база × сложность × номер^1.6 × прорыв;
    /// этап после прорыва не дешевле прорыва (+10%).
    pub fn stage_cost(self, stage: u32) -> f64 {
        let def = self.def();
        let mut cost: f64 = 0.0;
        for number in 1..=stage {
            let known = def.stages.get(number as usize - 1);
            let breakthrough = known.map_or(1.0, |s| s.breakthrough);
            let own = BASE_COST * def.hard * f64::from(number).powf(1.6) * breakthrough;
            cost = own.max(cost * 1.1);
        }
        (cost / 50.0 + 0.5).floor() * 50.0
    }

    /// Название этапа; 0 — исходный, до исследований.
    pub fn stage_name(self, stage: u32) -> Key {
        let def = self.def();
        match stage.min(self.stage_count()) {
            0 => def.base,
            n => def.stages[n as usize - 1].name,
        }
    }

    /// Накопленное действие этапов до `stage` включительно.
    pub fn effects(self, stage: u32) -> Effects {
        let stages = self.def().stages.iter().take(stage as usize);
        stages.fold(Effects::NONE, |sum, s| sum.then(&s.effects))
    }

    /// Первая линия отрасли (`None` — банки): её выбирает новый отдел исследований.
    pub fn first_of(industry: Option<Industry>) -> Option<Self> {
        let mut lines = Self::ALL.iter().copied();
        lines.find(|line| line.def().industry == industry)
    }

    /// Название отрасли линии.
    pub fn industry_name(self) -> Key {
        self.def().industry.map_or(Key("Банки"), |i| i.def().name)
    }
}

/// Сколько этапов каждой линии изучила компания.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct Studied([u8; Line::COUNT]);

impl Studied {
    pub const fn get(&self, line: Line) -> u32 {
        self.0[line.index()] as u32
    }

    /// Этап не может быть больше числа этапов линии.
    pub fn set(&mut self, line: Line, stage: u32) {
        self.0[line.index()] = stage.min(line.stage_count()) as u8;
    }

    /// Самое новое изученное поколение товара; 0, если поколений у него нет.
    pub fn newest_generation(&self, product: Product) -> u32 {
        generation_line(product).map_or(0, |line| self.get(line))
    }
}

/// Линия поколений товара, если они у него есть.
pub fn generation_line(product: Product) -> Option<Line> {
    let line = product.line();
    (line.def().kind == LineKind::Gen).then_some(line)
}

/// Технологии производства товара (качество ограничено [`MAX_QUALITY`]).
/// Поколения действуют иначе: через выбранное поколение, см. [`generation_effects`].
pub fn production(studied: &Studied, product: Option<Product>) -> Effects {
    let line = product.map(Product::line);
    let Some(line) = line.filter(|l| l.def().kind == LineKind::Tech) else {
        return Effects::NONE;
    };
    let mut effects = line.effects(studied.get(line));
    effects.quality = effects.quality.min(MAX_QUALITY);
    effects
}

/// Действие поколения товара. Поколение дробное: на складе смешиваются партии.
pub fn generation_effects(product: Product, generation: f64) -> Effects {
    // `as` превращает отрицательное и нечисло в 0
    let stage = (generation + 0.5).floor() as u32;
    generation_line(product).map_or(Effects::NONE, |line| line.effects(stage))
}

/// Поколение NPC-товаров: медленно растёт с днями мира, два последних NPC не достаются.
/// `salt` — номер фирмы: разброс ±1, чтобы на рынке были и отстающие, и передовые.
pub fn npc_generation(product: Product, world_day: f64, salt: u32) -> u32 {
    let Some(line) = generation_line(product) else {
        return 0;
    };
    let age = (world_day / (NPC_GEN_DAYS * line.def().hard)).floor();
    let generation = age + 1.0 + (f64::from(salt % 3) - 1.0);
    generation.clamp(0.0, f64::from(line.stage_count() - 2)) as u32
}

/// Чувствительность к новизне по среднему возрасту жителей: молодые ~1, пожилые ~0.3.
pub fn novelty_sensitivity(age: f64) -> f64 {
    ((60.0 - age) / 30.0).clamp(0.3, 1.0)
}

/// Множитель привлекательности поколения, когда на рынке города есть `newest`.
pub fn novelty_factor(generation: f64, newest: f64, age: f64) -> f64 {
    let gap = (newest - generation).max(0.0);
    (1.0 - 0.25 * novelty_sensitivity(age)).powf(gap)
}

/// Цена, которую покупатель считает справедливой: пожилые меньше доплачивают за новинку.
pub fn fair_price(product: Product, base_price: f64, generation: f64, age: f64) -> f64 {
    let price = generation_effects(product, generation).price;
    base_price * price.powf(novelty_sensitivity(age))
}
