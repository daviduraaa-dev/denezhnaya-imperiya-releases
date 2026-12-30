//! Общие формулы на сетке аргументов из `formulas.luau`.

use di_core::cosmetics::{CosmeticId, CosmeticKind, Premium, Series, Skin, Wardrobe};
use di_core::{
    Building, Industry, Line, Property, Stat, Stats, Studied, UnitKind, character, format,
    research, units,
};
use serde_json::{Value, json};

use crate::{int, num, product, text};

/// Строки одной таблицы. Пустая таблица — ошибка: сверять было бы нечего.
fn formula(name: &str) -> Vec<Vec<Value>> {
    let all: Value = serde_json::from_str(include_str!("formulas.json")).unwrap();
    let rows = all[name].as_array().expect(name);
    assert!(!rows.is_empty(), "{name}");
    rows.iter().map(|r| r.as_array().unwrap().clone()).collect()
}

/// Бит в бит: сложение, умножение и округление обязаны совпасть точно.
#[track_caller]
fn exact(got: f64, want: &Value, row: &[Value]) {
    assert_eq!(
        got.to_bits(),
        num(want).to_bits(),
        "{got} ≠ {want}: {row:?}"
    );
}

/// Возведение в степень в разных библиотеках расходится в последнем знаке.
#[track_caller]
fn close(got: f64, want: &Value, row: &[Value]) {
    let want = num(want);
    let gap = (got - want).abs() / want.abs();
    assert!(gap < 1e-14, "{got} ≠ {want}: {row:?}");
}

/// `n` этапов в каждой линии; `set` сам обрежет лишнее.
fn studied(n: u32) -> Studied {
    let mut studied = Studied::default();
    for &line in Line::ALL {
        studied.set(line, n);
    }
    studied
}

#[test]
fn character_formulas() {
    for row in formula("character") {
        let level = int(&row[0]);
        let mut stats = Stats::default();
        stats.set(Stat::Strength, level);
        stats.set(Stat::Leadership, level);
        exact(stats.bonus(Stat::Leadership, 0.01), &row[1], &row);
        exact(character::xp_need(level), &row[2], &row);
        exact(stats.max_energy(), &row[3], &row);
        exact(character::train_cost(level), &row[4], &row);
        exact(character::work_cooldown(level), &row[5], &row);
        exact(character::prospect_radius(level), &row[6], &row);
        exact(character::prospect_chance(level), &row[7], &row);
    }
}

#[test]
fn unit_formulas() {
    let unit = |v: &Value| UnitKind::from_key(text(v)).unwrap();
    for row in formula("capacity") {
        let (unit, level, p) = (unit(&row[0]), int(&row[1]), product(&row[2]));
        exact(unit.capacity(level, Some(p)), &row[3], &row);
        exact(unit.upgrade_cost(level), &row[4], &row);
        assert_eq!(unit.workers(level), int(&row[5]), "{row:?}");
        assert_eq!(json!(unit.needs_sources()), row[6], "{row:?}");
    }
    for row in formula("effective") {
        let (unit, p) = (unit(&row[0]), Some(product(&row[1])));
        let (n, lead, staff) = (int(&row[2]), int(&row[3]), num(&row[4]));
        let studied = studied(n);
        let mut stats = Stats::default();
        stats.set(Stat::Leadership, lead);
        let staffing = unit.staffing(4, staff);
        let quality = units::work_quality(p, 10.0 * f64::from(n), staffing, &studied);
        let capacity = unit.effective_capacity(4, p, staffing, &stats, &studied);
        exact(staffing, &row[5], &row);
        exact(quality, &row[6], &row);
        exact(capacity, &row[7], &row);
    }
    for row in formula("qualTarget") {
        let got = units::qualification_target(num(&row[0]), num(&row[1]));
        exact(got, &row[2], &row);
    }
}

#[test]
fn building_formulas() {
    for row in formula("building") {
        let building = Building::from_key(text(&row[0])).unwrap();
        let floors = int(&row[1]);
        exact(building.height(floors), &row[2], &row);
        exact(building.invested(floors), &row[3], &row);
    }
    for row in formula("floorMaterials") {
        let property = Property::from_key(text(&row[0])).unwrap();
        exact(property.floor_materials_value(), &row[1], &row);
    }
    for row in formula("category") {
        assert_eq!(product(&row[0]).category().key(), row[1], "{row:?}");
    }
}

#[test]
fn money_and_dates() {
    for row in formula("money") {
        assert_eq!(format::money(num(&row[0])).to_string(), row[1], "{row:?}");
    }
    for row in formula("date") {
        assert_eq!(format::date(int(&row[0])).to_string(), row[1], "{row:?}");
    }
    assert_eq!(format::money(f64::INFINITY).to_string(), "$inf");
}

#[test]
fn research_stages() {
    for row in formula("stages") {
        let line = Line::from_key(text(&row[0])).unwrap();
        let stage = int(&row[1]);
        exact(line.stage_cost(stage), &row[2], &row);
        assert_eq!(line.stage_name(stage).ru(), row[3], "{row:?}");
        let mut stages = line.def().stages.iter();
        let own = (stage > 0).then(|| stages.nth(stage as usize - 1));
        let described = own
            .flatten()
            .map_or(String::new(), |s| s.effects.describe().ru());
        assert_eq!(described, row[4], "{row:?}");
        let e = line.effects(stage);
        let got = [e.quality, e.output, e.cost, e.price, e.clients, e.risk];
        for (got, want) in got.into_iter().zip(&row[5..]) {
            exact(got, want, &row);
        }
    }
}

#[test]
fn research_effects_on_products() {
    for row in formula("production") {
        let p = product(&row[0]);
        let studied = studied(int(&row[1]));
        let e = research::production(&studied, Some(p));
        exact(e.quality, &row[2], &row);
        exact(e.output, &row[3], &row);
        exact(e.cost, &row[4], &row);
        // исходник хранил бы и несуществующий этап, если его записать; `Studied` — нет
        let last = research::generation_line(p).map_or(0, Line::stage_count);
        let want = int(&row[5]).min(last);
        assert_eq!(studied.newest_generation(p), want, "{row:?}");
    }
    for row in formula("generation") {
        let (p, generation) = (product(&row[0]), num(&row[1]));
        let e = research::generation_effects(p, generation);
        exact(e.quality, &row[2], &row);
        exact(e.price, &row[3], &row);
        exact(e.cost, &row[4], &row);
        let fair = |base, age| research::fair_price(p, base, generation, age);
        close(fair(100.0, 20.0), &row[5], &row);
        close(fair(260.0, 47.3), &row[6], &row);
    }
    for row in formula("npcGen") {
        let (p, day, salt) = (product(&row[0]), num(&row[1]), int(&row[2]));
        let got = research::npc_generation(p, day, salt);
        assert_eq!(got, int(&row[3]), "{row:?}");
    }
    for row in formula("novelty") {
        let (generation, newest, age) = (num(&row[0]), num(&row[1]), num(&row[2]));
        exact(research::novelty_sensitivity(age), &row[3], &row);
        let factor = research::novelty_factor(generation, newest, age);
        close(factor, &row[4], &row);
    }
    for row in formula("industry") {
        let line = Line::first_of(Industry::from_key(text(&row[0]))).unwrap();
        assert_eq!(line.key(), row[1], "{row:?}");
        assert_eq!(line.industry_name().ru(), row[2], "{row:?}");
    }
}

#[test]
fn cosmetic_rules() {
    let mut wardrobe = Wardrobe::default();
    for key in ["pink.farm", "poop", "vaultbank", "set.decor"] {
        wardrobe.grant(CosmeticId::from_key(key).unwrap());
    }
    for row in formula("cosmetics") {
        let id = CosmeticId::from_key(text(&row[0])).unwrap();
        assert_eq!(json!(wardrobe.owns(id)), row[1], "{row:?}");
        if matches!(id.item().kind, CosmeticKind::Set(_)) {
            assert_eq!(wardrobe.missing_price(id), int(&row[2]), "{row:?}");
        }
    }
    for row in formula("wear") {
        let building = Building::from_key(text(&row[0])).unwrap();
        let key = text(&row[1]);
        let skin = match Series::from_key(key) {
            Some(series) => Skin::Series(series),
            None => Skin::Premium(Premium::from_key(key).unwrap()),
        };
        let got = wardrobe.can_wear(building, skin);
        assert_eq!(json!(got), row[2], "{row:?}");
    }
}
