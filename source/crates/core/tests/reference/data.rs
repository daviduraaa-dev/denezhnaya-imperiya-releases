//! Каждая запись Rust собирается обратно в вид исходной таблицы и сравнивается целиком,
//! поэтому лишняя, пропавшая или изменённая запись и неизвестное поле — ошибка.

use std::collections::BTreeMap;

use di_core::cosmetics::{self, CosmeticKind, Decor, Premium, Series};
use di_core::templates::{TEMPLATES, TemplateGoods};
use di_core::{
    Building, Carrier, CompanyStage, Industry, Line, Product, ProductKind, Property, Stat,
    UnitKind, Wood, Zone, config, research, settings,
};
use serde_json::{Map, Value, json};

use crate::normal;

fn data() -> Value {
    normal(serde_json::from_str(include_str!("data.json")).unwrap())
}

/// Объект без полей `null`: в Lua необязательное поле просто отсутствует.
fn record(value: Value) -> Value {
    let Value::Object(map) = normal(value) else {
        panic!("нужен объект");
    };
    map.into_iter().filter(|(_, v)| !v.is_null()).collect()
}

/// Пустую таблицу Lua нельзя отличить от пустого объекта: в эталоне она — `{}`.
fn list<T>(items: &[T], key: impl Fn(&T) -> Value) -> Value {
    if items.is_empty() {
        return Value::Object(Map::new());
    }
    items.iter().map(key).collect()
}

fn products(items: &[Product]) -> Value {
    list(items, |p| json!(p.key()))
}

fn amounts(items: &[(Product, f64)]) -> Value {
    items.iter().map(|(p, n)| (p.key(), json!(n))).collect()
}

/// Необязательное поле: значение по умолчанию в исходнике не пишут.
fn set<T: PartialEq + Into<Value>>(value: T, default: T) -> Value {
    if value == default {
        Value::Null
    } else {
        value.into()
    }
}

/// Сверить таблицу «ключ → запись» и порядок, если он задан в исходнике.
#[track_caller]
fn same_table<'a>(entries: impl Iterator<Item = (&'a str, Value)>, want: &Value, order: &Value) {
    let entries: Vec<_> = entries.collect();
    for (key, got) in &entries {
        assert_eq!(normal(got.clone()), want[*key], "{key}");
    }
    assert_eq!(entries.len(), want.as_object().unwrap().len());
    if !order.is_null() {
        let keys: Value = entries.iter().map(|(key, _)| json!(key)).collect();
        assert_eq!(keys, *order);
    }
}

#[test]
fn record_counts() {
    let items = cosmetics::catalog();
    let sets = items
        .iter()
        .filter(|i| matches!(i.kind, CosmeticKind::Set(_)));
    let template_units: usize = TEMPLATES.iter().map(|t| t.units.len()).sum();
    assert_eq!(Product::COUNT, 72);
    assert_eq!(Industry::COUNT, 10);
    assert_eq!(Building::COUNT, 25);
    assert_eq!(UnitKind::COUNT, 15);
    assert_eq!(Property::COUNT, 4);
    assert_eq!(Carrier::COUNT, 5);
    assert_eq!(Wood::COUNT, 4);
    assert_eq!(Stat::COUNT, 6);
    assert_eq!(CompanyStage::COUNT, 3);
    assert_eq!(Line::COUNT, 24);
    assert_eq!((TEMPLATES.len(), template_units), (69, 276));
    assert_eq!((items.len(), sets.count()), (102, 7));
}

#[test]
fn products_match() {
    let data = data();
    let entries = Product::ALL.iter().map(|p| {
        let def = p.def();
        let kind = match def.kind {
            ProductKind::Raw => "raw",
            ProductKind::Mid => "mid",
            ProductKind::Final => "final",
        };
        let sold = def.kind == ProductKind::Final;
        let recipe = (!def.recipe.is_empty()).then(|| amounts(def.recipe));
        let grow = def
            .grow
            .map(|g| json!({ "temp": g.temp, "hum": g.humidity }));
        let own_category = data["products"][p.key()].get("cat").is_some();
        let value = record(json!({
            "name": def.name,
            "kind": kind,
            "basePrice": def.base_price,
            "recipe": recipe,
            // обычная фабрика в исходнике не указывается
            "plant": def.plant.filter(|&b| b != Building::Factory).map(Building::key),
            "demand": sold.then_some(def.demand),
            "luxury": sold.then_some(def.luxury),
            "grow": grow,
            "mineRate": def.mine_rate,
            "pharmacy": set(def.pharmacy, false),
            "cat": own_category.then(|| p.category().key()),
        }));
        assert_eq!(def.plant.is_some(), !def.recipe.is_empty(), "{p:?}");
        assert_eq!(json!(def.kg), data["productKg"][p.key()], "{p:?}");
        assert_eq!(p.industry().key(), data["industryOf"][p.key()], "{p:?}");
        (p.key(), value)
    });
    same_table(entries, &data["products"], &data["productOrder"]);
}

#[test]
fn industries_woods_carriers_match() {
    let data = data();
    let industries = Industry::ALL.iter().map(|i| {
        let def = i.def();
        let value = json!({ "name": def.name, "products": products(def.products) });
        (i.key(), value)
    });
    same_table(industries, &data["industries"], &data["industryOrder"]);

    let woods = Wood::ALL.iter().map(|w| {
        let def = w.def();
        let max_temp = if def.max_temp.is_infinite() {
            json!("inf")
        } else {
            json!(def.max_temp)
        };
        record(json!({
            "id": w.key(),
            "name": def.name,
            "maxTemp": max_temp,
            "bonus": def.bonus,
            "tree": def.tree,
        }))
    });
    assert_eq!(woods.collect::<Value>(), data["woods"]);

    let carriers = Carrier::ALL.iter().map(|c| {
        let def = c.def();
        let value = json!({
            "name": def.name,
            "speed": def.speed,
            "price": def.price,
            "cap": def.cap,
        });
        (c.key(), value)
    });
    same_table(carriers, &data["carriers"], &data["carrierOrder"]);
}

#[test]
fn units_match() {
    let data = data();
    let entries = UnitKind::ALL.iter().map(|u| {
        let def = u.def();
        let producing = data["producing"].get(u.key()).is_some();
        assert_eq!(u.is_producing(), producing, "{u:?}");
        let value = record(json!({
            "name": def.name,
            "cost": def.cost,
            "workers": def.workers,
            "capacity": def.capacity,
            "products": def.products.map(products),
            "stat": def.stat.key(),
            "work": def.work,
            "bank": set(def.bank, false),
        }));
        (u.key(), value)
    });
    same_table(entries, &data["units"], &Value::Null);
}

#[test]
fn buildings_match() {
    let data = data();
    let entries = Building::ALL.iter().map(|b| {
        let def = b.def();
        let value = record(json!({
            "name": def.name,
            "cost": def.cost,
            "upkeep": def.upkeep,
            "height": def.height,
            "color": def.color,
            "units": list(def.units, |u| json!(u.key())),
            "needs": def.needs.map(|n| format!("{n:?}").to_lowercase()),
            "researchMul": set(def.research_mul, 1.0),
            "bank": set(def.bank, false),
            "stage": set(def.stage.key(), "ip"),
            "sells": def.sells.map(|c| c.key()),
            "property": def.property.map(Property::key),
        }));
        (b.key(), value)
    });
    same_table(entries, &data["buildings"], &data["buildingOrder"]);

    let properties = Property::ALL.iter().map(|p| {
        let def = p.def();
        let zones = Zone::ALL.iter();
        let zones: Value = zones
            .map(|z| (z.key(), json!(def.zones[z.index()])))
            .collect();
        let value = record(json!({
            "unit": def.unit,
            "perFloor": def.per_floor,
            "floorCost": def.floor_cost,
            "floorHeight": def.floor_height,
            "maxFloors": def.max_floors,
            "rent": def.rent,
            "pool": def.pool,
            "perBusiness": set(def.per_business, 0.0),
            "priceLabel": def.price_label,
            "materials": amounts(def.materials),
            "zones": zones,
        }));
        (p.key(), value)
    });
    same_table(properties, &data["property"], &Value::Null);

    let stages = CompanyStage::ALL.iter().map(|s| {
        let def = s.def();
        assert_eq!(json!(s.index() as f64 + 1.0), data["stageRank"][s.key()]);
        let value = record(json!({
            "name": def.name,
            "need": set(def.need, 0.0),
            "perks": set(def.perks.ru(), ""),
            "next": s.next().map(CompanyStage::key),
        }));
        (s.key(), value)
    });
    same_table(stages, &data["stages"], &Value::Null);
}

#[test]
fn stats_and_settings_match() {
    let data = data();
    let stats = Stat::ALL.iter().map(|s| {
        let def = s.def();
        (s.key(), json!({ "name": def.name, "desc": def.desc }))
    });
    same_table(stats, &data["stats"], &data["statOrder"]);

    let slider = |d: &settings::SliderDef| json!({ "name": d.name, "default": d.default, "min": d.min, "max": d.max });
    let toggle = |d: &settings::ToggleDef| json!({ "name": d.name, "default": d.default });
    let entries = [
        ("music", slider(&settings::MUSIC)),
        ("sfx", slider(&settings::SFX)),
        ("sens", slider(&settings::SENSITIVITY)),
        ("shadows", toggle(&settings::SHADOWS)),
        ("detail", toggle(&settings::DETAIL)),
    ];
    same_table(entries.into_iter(), &data["settings"], &Value::Null);
}

#[test]
fn constants_match() {
    let data = data();
    let mut want = data["scalars"].as_object().unwrap().clone();
    // версия сохранений Roblox: у новой игры свой формат (задача 06)
    want.remove("DATA_VERSION").unwrap();
    macro_rules! constants {
        ($($name:ident)*) => {
            Map::from_iter([$((stringify!($name).to_owned(), json!(config::$name as f64)),)*])
        };
    }
    let got = constants! {
        TICK_SECONDS START_CASH MAX_UNIT_LEVEL MAX_SOURCES MAX_SOURCES_MAKE STOCK_DAYS BASE_QUALITY
        PORT_MARKUP PORT_QUALITY WHOLESALE_RATE BRAND_DECAY BRAND_PER_DOLLAR DEMOLISH_REFUND NO_BUY_WEIGHT
        TRANSPORT_RATE FOREST_REGROW FOREST_RESERVE BASE_WAGE NEW_HIRE_QUAL QUAL_DRIFT HIRE_RATE QUIT_RATE
        WORKFORCE MULTI_MAX RAIL_Y MAX_SHIPMENTS FLEET_WEAR FLEET_FUEL_DAYS DRIVE_BONUS KM_PER_STUD
        FREIGHT_FEE FREIGHT_STALE PROPERTY_MOVE PROPERTY_SALE_MONTHS PROPERTY_VALUE_MONTHS MALL_BONUS
        MATERIAL_MARKUP MAX_STAT BASE_ENERGY ENERGY_REGEN WORK_ENERGY WORK_XP TRAIN_ENERGY TRAIN_XP
        TRAIN_COOLDOWN PROSPECT_COST PROSPECT_ENERGY PROSPECT_XP PROSPECT_COOLDOWN
    };
    assert_eq!(got, want);

    let tariff = |t: config::Tariff| json!({ "def": t.default, "max": t.max });
    assert_eq!(tariff(config::FREIGHT_KM), data["freightKm"]);
    assert_eq!(tariff(config::FREIGHT_KG), data["freightKg"]);
    assert_eq!(json!(research::BASE_COST), data["baseCost"]);
    assert_eq!(json!(research::MAX_QUALITY), data["maxQ"]);
    assert_eq!(json!(research::NPC_GEN_DAYS), data["npcGenDays"]);
    assert_eq!(json!(cosmetics::SET_SHARE), data["cosmetics"]["setShare"]);
}

#[test]
fn research_lines_match() {
    let data = data();
    let mut breakthroughs = Map::new();
    let mut hard = Map::new();
    let lines = Line::ALL.iter().map(|line| {
        let def = line.def();
        hard.insert(line.key().into(), json!(def.hard));
        let stages = def.stages.iter().map(|s| {
            if s.breakthrough != 1.0 {
                breakthroughs.insert(s.name.ru().into(), json!(s.breakthrough));
            }
            let e = &s.effects;
            record(json!({
                "name": s.name,
                "q": set(e.quality, 0.0),
                "out": set(e.output, 1.0),
                "cost": set(e.cost, 1.0),
                "price": set(e.price, 1.0),
                "clients": set(e.clients, 1.0),
                "risk": set(e.risk, 1.0),
            }))
        });
        json!({
            "id": line.key(),
            "name": def.name,
            "industry": def.industry.map_or("bank", Industry::key),
            "kind": format!("{:?}", def.kind).to_lowercase(),
            "products": products(def.products),
            "base": def.base,
            "stages": stages.collect::<Value>(),
        })
    });
    assert_eq!(lines.collect::<Value>(), data["lines"]);
    assert_eq!(Value::Object(hard), data["hard"]);
    assert_eq!(Value::Object(breakthroughs), data["breakthrough"]);
}

#[test]
fn templates_match() {
    let templates = TEMPLATES.iter().map(|t| {
        let units = t.units.iter().map(|u| {
            let (product, industry) = match u.goods {
                TemplateGoods::Goods(p) => (Some(p.key()), None),
                TemplateGoods::Deposit => (Some("$deposit"), None),
                TemplateGoods::QuarryBest => (Some("$quarry"), None),
                TemplateGoods::Study(industry) => (None, Some(industry.key())),
            };
            let sources = list(u.sources, |s| json!(s.to_string()));
            record(json!({
                "slot": u.slot.to_string(),
                "type": u.kind.key(),
                "product": product,
                "industry": industry,
                "extra": (!u.extra.is_empty()).then(|| products(u.extra)),
                "sources": (!u.sources.is_empty()).then_some(sources),
            }))
        });
        json!({
            "id": t.key,
            "name": t.name,
            "building": t.building.key(),
            "desc": t.desc,
            "units": units.collect::<Value>(),
        })
    });
    assert_eq!(templates.collect::<Value>(), data()["templates"]);
}

#[test]
fn cosmetics_match() {
    let data = &data()["cosmetics"];
    let series = Series::ALL.iter().map(|s| {
        let def = s.def();
        json!({ "id": s.key(), "name": def.name, "desc": def.desc })
    });
    assert_eq!(series.collect::<Value>(), data["series"]);

    let premium = |building: Building| -> Value {
        let own = Premium::ALL.iter().filter(|p| p.def().building == building);
        own.map(|p| {
            let def = p.def();
            record(json!({
                "id": p.key(),
                "bType": building.key(),
                "name": def.name,
                "price": def.price,
                "pair": def.pair.map(Premium::key),
                "desc": def.desc,
            }))
        })
        .collect()
    };
    assert_eq!(premium(Building::Office), data["premium"]);
    assert_eq!(premium(Building::Bank), data["premiumBank"]);

    let decor = Decor::ALL.iter().map(|d| {
        let def = d.def();
        record(json!({ "id": d.key(), "name": def.name, "price": def.price, "desc": def.desc }))
    });
    assert_eq!(decor.collect::<Value>(), data["decor"]);

    let skins = Building::ALL.iter();
    let skins = skins.filter_map(|&b| Some((b.key(), cosmetics::skin_price(b)?)));
    let prices: BTreeMap<_, _> = skins.clone().collect();
    assert_eq!(normal(json!(prices)), data["typePrice"]);
    let order: Value = skins.map(|(key, _)| json!(key)).collect();
    assert_eq!(order, data["skinTypes"]);

    let items = cosmetics::catalog().iter().map(|item| {
        let (kind, series, building) = match &item.kind {
            CosmeticKind::Series(series, b) => ("series", Some(series.key()), Some(*b)),
            CosmeticKind::Premium(p) => ("premium", None, Some(p.def().building)),
            CosmeticKind::Decor(_) => ("decor", None, None),
            CosmeticKind::Set(_) => ("set", None, None),
        };
        let contents = match &item.kind {
            CosmeticKind::Set(ids) => list(ids, |id| json!(id.item().key)),
            _ => Value::Null,
        };
        record(json!({
            "id": item.key,
            "name": item.name.ru(),
            "price": item.price,
            "kind": kind,
            "series": series,
            "bType": building.map(Building::key),
            "contents": contents,
            // товары разработчика Roblox не переносятся, но в исходнике созданы все
            "pending": false,
        }))
    });
    assert_eq!(items.collect::<Value>(), data["items"]);
}
