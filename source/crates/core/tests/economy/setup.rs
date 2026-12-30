//! Компании и события сценария `economy.luau`, прочитанные из эталона.

use std::sync::LazyLock;

use di_core::Phrase;
use di_core::company::OwnedBuilding;
use di_core::country::HaulierId;
use di_core::economy::{Purpose, World, firm_by_key};
use di_core::{
    Building, BuildingId, CityId, Company, CompanyId, CompanyStage, Line, PlotId, Product, Source,
    Stat, Unit, UnitKind, UnitRef, config,
};
use serde_json::Value;

use crate::COUNTRY;

pub static REFERENCE: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("economy.json")).unwrap());

pub const SEED: i64 = 1990;

/// Записи раздела эталона.
pub fn rows(section: &str) -> &'static [Value] {
    let rows = REFERENCE[section].as_array();
    rows.unwrap_or_else(|| panic!("нет раздела {section}"))
}

pub fn text(value: &Value) -> &str {
    value
        .as_str()
        .unwrap_or_else(|| panic!("не строка: {value}"))
}

pub fn num(value: &Value) -> f64 {
    value
        .as_f64()
        .unwrap_or_else(|| panic!("не число: {value}"))
}

/// Отсутствующее в таблице Luau число — 0.
pub fn num_or_0(value: &Value) -> f64 {
    value.as_f64().unwrap_or(0.0)
}

fn int(value: &Value) -> u32 {
    num(value) as u32
}

pub fn product(key: &str) -> Product {
    Product::from_key(key).unwrap_or_else(|| panic!("нет товара {key}"))
}

/// Записи таблицы Luau со строковыми ключами; пустая таблица может быть и списком.
pub fn pairs(table: &Value) -> impl Iterator<Item = (&str, &Value)> {
    let map = table.as_object().into_iter().flatten();
    map.map(|(key, value)| (key.as_str(), value))
}

/// Здания и отделы по возрастанию номеров.
pub fn numbered(table: &Value) -> Vec<(u32, &Value)> {
    let mut list: Vec<_> = match table.as_array() {
        Some(list) => (1..).zip(list).collect(),
        None => pairs(table)
            .map(|(key, value)| (key.parse().unwrap(), value))
            .collect(),
    };
    list.sort_by_key(|(number, _)| *number);
    list
}

pub fn at(building: &str, slot: &str) -> UnitRef {
    UnitRef {
        building: BuildingId(building.parse().unwrap()),
        slot: slot.parse::<u8>().unwrap() - 1,
    }
}

pub fn haulier(key: &str) -> HaulierId {
    if let Some(own) = key.strip_prefix("own:") {
        let (building, slot) = own.split_once(':').unwrap();
        return HaulierId::Own(at(building, slot));
    }
    let (city, number) = key[1..].split_once('_').unwrap();
    HaulierId::City {
        city: CityId(city.parse::<u16>().unwrap() - 1),
        number: number.parse::<u8>().unwrap() - 1,
    }
}

fn unit(row: &Value) -> Unit {
    let main = row["product"].as_str().map(product);
    let mut unit = Unit::new(UnitKind::from_key(text(&row["type"])).unwrap(), main);
    unit.level = int(&row["level"]);
    unit.staff = num(&row["staff"]);
    unit.qualification = row["qual"].as_f64().unwrap_or(unit.qualification);
    unit.salary = row["salary"].as_f64();
    unit.budget = num_or_0(&row["budget"]);
    unit.export = row["export"] != false;
    unit.carrier = row["carrier"].as_str().map(haulier);
    unit.line = row["line"].as_str().and_then(Line::from_key);
    let extra = row["extra"].as_array().into_iter().flatten();
    unit.extra = extra.map(|p| product(text(p))).collect();
    let main_price = row["price"].as_f64().map(|price| (main.unwrap(), price));
    let extra_prices = pairs(&row["prices"]).map(|(p, price)| (product(p), num(price)));
    unit.prices = main_price.into_iter().chain(extra_prices).collect();
    let sources = row["sources"].as_array().into_iter().flatten();
    let source = |row: &Value| match (&row["port"], row["npc"].as_str()) {
        (Value::Bool(true), _) => Source::Port,
        (_, Some(key)) => Source::Firm(firm_by_key(&COUNTRY, key).unwrap()),
        _ => Source::Unit(at(text(&row["b"]), text(&row["s"]))),
    };
    unit.sources = sources.map(source).collect();
    unit
}

fn building(id: u32, row: &Value) -> OwnedBuilding {
    let kind = Building::from_key(text(&row["type"])).unwrap();
    let mut building = OwnedBuilding::new(BuildingId(id), kind, PlotId(int(&row["plot"]) - 1));
    building.floors = row["floors"].as_u64().unwrap_or(1) as u32;
    building.occupied = num_or_0(&row["occupied"]);
    building.rent = num_or_0(&row["rent"]);
    building.sold = num_or_0(&row["soldUnits"]) as u32;
    building.reserve = num_or_0(&row["reserve"]);
    building.reserve_max = num_or_0(&row["reserveMax"]);
    building.stored = row["stored"] == true;
    for (slot, row) in numbered(&row["units"]) {
        building.units[slot as usize - 1] = Some(unit(row));
    }
    building
}

fn company(row: &Value) -> Company {
    let mut company = Company::new(CompanyStage::Sole);
    company.name = Phrase::raw(text(&row["name"]).to_owned());
    company.cash = num(&row["cash"]);
    company.energy = num(&row["energy"]);
    for (stat, level) in pairs(&row["stats"]) {
        company.stats.set(Stat::from_key(stat).unwrap(), int(level));
    }
    for (line, stage) in pairs(&row["res"]) {
        company
            .studied
            .set(Line::from_key(line).unwrap(), int(stage));
    }
    for (line, points) in pairs(&row["resPts"]) {
        company.research[Line::from_key(line).unwrap().index()] = num(points);
    }
    let buildings = numbered(&row["buildings"]).into_iter();
    company.buildings = buildings.map(|(id, row)| building(id, row)).collect();
    company
}

/// Мир сценария до первого дня.
pub fn world() -> World {
    let mut world = World::new(&COUNTRY, SEED);
    world.companies = rows("start").iter().map(company).collect();
    world
}

/// Действия игроков и мира перед утром дня `day`.
pub fn play_events(world: &mut World, day: u32) {
    for event in rows("events").iter().filter(|e| int(&e["day"]) == day) {
        let owner = int(&event["c"]) as usize - 1;
        let id = event["b"].as_str().map(|b| at(b, "1").building);
        let place = event["s"].as_str().map(|s| at(text(&event["b"]), s));
        let value = num_or_0(&event["value"]);
        let company = &mut world.companies[owner];
        match text(&event["kind"]) {
            "work" => {
                let kind = unit_at(company, place).kind;
                let done = world
                    .work(&COUNTRY, CompanyId(owner as u32), place.unwrap(), value)
                    .unwrap();
                assert_eq!(done.text, text(&event["text"]), "день {day}");
                assert_eq!(done.amount, num(&event["made"]), "день {day}");
                let xp = config::WORK_XP * (0.5 + 0.5 * value);
                world.companies[owner].add_xp(kind.def().stat, xp);
            }
            "price" => {
                let unit = unit_at(company, place);
                let main = unit.product.unwrap();
                let price = unit.prices.iter_mut().find(|(p, _)| *p == main);
                price.unwrap().1 = value;
            }
            "salary" => unit_at(company, place).salary = Some(value),
            "gen" => unit_at(company, place).generation = Some(value as u32),
            "level" => unit_at(company, place).level = value as u32,
            "budget" => unit_at(company, place).budget = value,
            "unlink" => unit_at(company, place).sources.clear(),
            "rent" => company.building_mut(id.unwrap()).unwrap().rent = value,
            "store" => company.building_mut(id.unwrap()).unwrap().stored = value == 1.0,
            "collapse" => {
                let mut random = Purpose::Events.random(SEED, 100_000 + day, 0);
                world.collapse(&COUNTRY, CityId(value as u16 - 1), &mut random);
            }
            "xp" => {
                company.add_xp(Stat::Leadership, value);
            }
            "cash" => company.cash += value,
            other => panic!("неизвестное событие {other}"),
        }
    }
}

fn unit_at(company: &mut Company, place: Option<UnitRef>) -> &mut Unit {
    company.unit_mut(place.unwrap()).unwrap()
}
