//! Связи между данными. Существование записей гарантирует компилятор; здесь — что связи имеют смысл.

use di_core::cosmetics::{Decor, Premium, Series};
use di_core::research::LineKind;
use di_core::templates::{TEMPLATES, TemplateGoods, TemplateUnit};
use di_core::{
    Building, Carrier, CompanyStage, Industry, Line, Product, ProductKind, Property, Stat,
    UnitKind, Wood, Zone, config,
};

#[test]
fn products_have_one_origin_industry_and_line() {
    for &p in Product::ALL {
        let def = p.def();
        let count = |lists: &mut dyn Iterator<Item = &'static [Product]>| {
            lists.flatten().filter(|&&x| x == p).count()
        };
        let industries = count(&mut Industry::ALL.iter().map(|i| i.def().products));
        assert_eq!(industries, 1, "{p:?}: отрасль");
        let lines = count(&mut Line::ALL.iter().map(|l| l.def().products));
        assert_eq!(lines, 1, "{p:?}: линия");

        // товар либо делают по рецепту, либо добывает ровно один вид отдела
        let producing = UnitKind::ALL.iter().filter(|u| u.is_producing());
        let gathered = count(&mut producing.filter_map(|u| u.def().products));
        let made = !def.recipe.is_empty();
        assert_eq!(gathered, usize::from(!made), "{p:?}: откуда берётся");
        if let Some(plant) = def.plant {
            let units = plant.def().units;
            assert!(units.contains(&UnitKind::Manufacture), "{p:?}: завод");
        }
        for (input, amount) in def.recipe {
            assert!(*amount > 0.0, "{p:?}: {input:?}");
        }
        assert!(depth(p, 0) > 0, "{p:?}");

        let grown = |unit: UnitKind| unit.def().products.unwrap().contains(&p);
        assert_eq!(def.mine_rate.is_some(), grown(UnitKind::Mining), "{p:?}");
        let farm = grown(UnitKind::Crop) || grown(UnitKind::Livestock);
        assert_eq!(def.grow.is_some(), farm, "{p:?}: климат");
    }
}

/// Длина цепочки до сырья; рецепт по кругу никогда бы не закончился.
fn depth(p: Product, above: usize) -> usize {
    assert!(above <= Product::COUNT, "{p:?}: рецепт по кругу");
    let inputs = p.def().recipe.iter();
    1 + inputs.map(|(i, _)| depth(*i, above + 1)).max().unwrap_or(0)
}

#[test]
fn lines_and_buildings_are_consistent() {
    for &line in Line::ALL {
        let def = line.def();
        // NPC не получают два последних поколения
        assert!(
            def.kind != LineKind::Gen || def.stages.len() > 2,
            "{line:?}"
        );
        assert_eq!(
            def.industry.is_none(),
            def.kind == LineKind::Bank,
            "{line:?}"
        );
    }
    for &b in Building::ALL {
        let def = b.def();
        assert_eq!(def.units.is_empty(), def.property.is_some(), "{b:?}");
        if let Some(category) = def.sells {
            let mut goods = Product::ALL.iter();
            let sold = |p: &Product| p.def().kind == ProductKind::Final && p.category() == category;
            assert!(goods.any(sold), "{b:?}: нечего продавать");
        }
    }
}

#[test]
fn templates_are_consistent() {
    let mut keys: Vec<_> = TEMPLATES.iter().map(|t| t.key).collect();
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(keys.len(), TEMPLATES.len(), "ключи повторяются");

    for t in TEMPLATES {
        let key = t.key;
        for (i, u) in t.units.iter().enumerate() {
            let slot = u.slot;
            assert!((1..=9).contains(&slot), "{key}: слот {slot}");
            let twice = t.units[..i].iter().any(|x| x.slot == slot);
            assert!(!twice, "{key}: слот {slot} дважды");
            let allowed = t.building.def().units.contains(&u.kind);
            assert!(allowed, "{key}: отдел {:?}", u.kind);

            match u.goods {
                TemplateGoods::Study(industry) => {
                    assert_eq!(u.kind, UnitKind::Research, "{key}");
                    assert!(Line::first_of(Some(industry)).is_some(), "{key}");
                }
                TemplateGoods::Deposit => {
                    let mines = [Building::Mine, Building::OilWell];
                    assert!(mines.contains(&t.building), "{key}: месторождение");
                }
                TemplateGoods::QuarryBest => assert_eq!(t.building, Building::Quarry, "{key}"),
                TemplateGoods::Goods(p) => check_goods(t.building, u.kind, p, key),
            }
            for &extra in u.extra {
                let TemplateGoods::Goods(main) = u.goods else {
                    panic!("{key}: дополнительный товар без основного");
                };
                assert_eq!(extra.category(), main.category(), "{key}: {extra:?}");
                check_goods(t.building, u.kind, extra, key);
            }
            assert!(u.extra.len() < config::MULTI_MAX, "{key}: товаров");
            assert!(u.sources.len() <= config::MAX_SOURCES_MAKE, "{key}: связей");
            assert!(u.sources.is_empty() || u.kind.needs_sources(), "{key}");
            for &source in u.sources {
                let from = t.units.iter().find(|x| x.slot == source);
                let from = from.unwrap_or_else(|| panic!("{key}: пустой слот {source}"));
                assert!(
                    source != slot && provides(from, u),
                    "{key}: {source} → {slot}"
                );
            }
        }
    }
}

/// Правило `Rules.productAllowed` без условий клетки (они — в задаче 03).
fn check_goods(building: Building, unit: UnitKind, p: Product, key: &str) {
    let def = p.def();
    let ok = match unit {
        UnitKind::Manufacture => def.plant == Some(building),
        UnitKind::Retail | UnitKind::Advertise => {
            // топливо и автомобили — только в своих магазинах, а там — только они
            let special = matches!(p.category().key(), "fuel" | "auto");
            def.kind == ProductKind::Final
                && building.def().sells == special.then(|| p.category())
                && def.pharmacy == (building == Building::Pharmacy)
        }
        _ => unit.def().products.is_none_or(|list| list.contains(&p)),
    };
    assert!(ok, "{key}: {unit:?} не работает с {p:?}");
}

/// Поставщик даёт то, что нужно получателю.
fn provides(from: &TemplateUnit, to: &TemplateUnit) -> bool {
    let (TemplateGoods::Goods(main), TemplateGoods::Goods(wanted)) = (from.goods, to.goods) else {
        return from.goods == to.goods;
    };
    let gives = |p: Product| main == p || from.extra.contains(&p);
    match to.kind {
        UnitKind::Manufacture => wanted.def().recipe.iter().any(|(p, _)| gives(*p)),
        // автопарку нужны и машины, и бензин
        UnitKind::Fleet if gives(Product::Fuel) => true,
        _ => gives(wanted) || to.extra.iter().any(|&p| gives(p)),
    }
}

#[test]
fn keys_and_indexes_round_trip() {
    macro_rules! check {
        ($($name:ident)*) => {$(
            for (i, &x) in $name::ALL.iter().enumerate() {
                assert_eq!(x.index(), i);
                assert_eq!($name::from_index(i), Some(x));
                assert_eq!($name::from_key(x.key()), Some(x));
            }
            assert_eq!($name::from_index($name::COUNT), None);
            assert_eq!($name::from_key("нет такого"), None);
        )*};
    }
    check!(Product Industry Wood UnitKind Building Zone Property);
    check!(CompanyStage Carrier Stat Line Series Premium Decor);
}
