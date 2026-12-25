use bevy::tasks::TaskPool;
use di_core::{Building, cosmetics};

use super::{super::catalog::of_project as catalog, *};

fn country() -> Country {
    Country::new(&TaskPool::new())
}

fn boxes(plan: &CityPlan, paint: Paint) -> impl Iterator<Item = (usize, Vec3, Vec3)> + '_ {
    plan.cells.iter().enumerate().flat_map(move |(i, cell)| {
        cell.street.solids.iter().filter_map(move |s| match s {
            Solid::Box {
                center,
                size,
                paint: p,
                ..
            } if *p == paint => Some((i, *center, *size)),
            _ => None,
        })
    })
}

/// `checkCity` исходной игры, но во всех 200 городах.
#[test]
fn roads_follow_the_grid() {
    let (country, catalog) = (country(), catalog());
    for id in country.city_ids() {
        let city = country.city(id);
        let plan = CityPlan::new(&country, &catalog, id);
        let line = city.highway() as f32;
        let roads: Vec<_> = boxes(&plan, ASPHALT)
            .filter(|(_, _, size)| size.x == 18.0 || size.z == 18.0)
            .collect();
        assert!(!roads.is_empty(), "{}: нет магистралей", city.name);
        for (_, center, size) in &roads {
            let across = if size.x == 18.0 { center.x } else { center.z };
            assert_eq!(across, line, "{}: магистраль не на линии", city.name);
        }
        // двойная сплошная — только на магистрали: две полосы на каждый кусок
        assert_eq!(boxes(&plan, YELLOW_LINE).count(), 2 * roads.len());
        // белая разметка не идёт по магистрали и не пересекает её
        for (_, center, size) in boxes(&plan, WHITE_LINE) {
            let (along, half, across) = if size.x > size.z {
                (center.x, size.x / 2.0, center.z)
            } else {
                (center.z, size.z / 2.0, center.x)
            };
            assert_ne!(across, line);
            assert!((along - line).abs() >= half + 5.9, "{}", city.name);
        }
        // под каждым мостом вода, у каждого куска моста есть дорога
        for (axis, i) in country.highways(id).bridges {
            let along = plan.half.mul_add(-1.0, (i as f32 + 0.5) * STEP);
            assert!(roads.iter().any(|(_, c, size)| match axis {
                Axis::X => size.z == 18.0 && c.x == along,
                Axis::Z => size.x == 18.0 && c.z == along,
            }));
        }
    }
}

#[test]
fn every_building_stands_on_its_lot() {
    let (country, catalog) = (country(), catalog());
    for id in country.city_ids().take(20) {
        let plan = CityPlan::new(&country, &catalog, id);
        let plots = country.plots(id);
        for (i, (cell, plot)) in plan.cells.iter().zip(plots.iter()).enumerate() {
            for place in &cell.lot.models {
                assert_eq!(cell_at(plan.size, plan.half, place.at), i);
            }
            assert!(!plot.water || cell.lot == Items::default());
            assert!(
                plot.firm.is_none() || !cell.lot.models.is_empty(),
                "у фирмы есть здание"
            );
        }
        assert!(plan.signs.len() >= country.city(id).firms.len());
    }
}

/// План не зависит от запуска: тот же город — те же здания.
#[test]
fn plan_repeats() {
    let (country, catalog) = (country(), catalog());
    let plans = [0, 1].map(|_| CityPlan::new(&country, &catalog, CityId(0)));
    for (a, b) in plans[0].cells.iter().zip(&plans[1].cells) {
        assert_eq!(a.lot, b.lot);
        assert_eq!(a.street, b.street);
    }
}

#[test]
fn player_building_wears_cosmetics() {
    let catalog = catalog();
    let mut building = PlayerBuilding {
        plot: PlotId(0),
        kind: Building::Office,
        floors: 5,
        style: None,
        skin: None,
        decor: None,
        label: String::new(),
    };
    let ids = |b: &PlayerBuilding| {
        let (items, sign) = b.items(&catalog, Vec3::ZERO);
        let ids: Vec<_> = items.models.iter().map(|m| m.model).collect();
        (ids, sign.at.y)
    };
    let find = |name| catalog.find(name);
    let (plain, height) = ids(&building);
    assert_eq!(plain, [find("glass")]);

    building.skin = Some(Skin::Series(cosmetics::Series::Gold));
    let gold = [find("glass"), find("kitgold"), find("dcorbg")];
    assert_eq!(ids(&building), (gold.to_vec(), height));

    // украшение крыши вытесняет украшение серии и поднимает надпись
    building.decor = Some(cosmetics::Decor::DollarGold);
    let (with_coin, higher) = ids(&building);
    assert_eq!(
        with_coin,
        [find("glass"), find("kitgold"), find("dcdollar")]
    );
    assert!(higher > height);

    building.skin = Some(Skin::Premium(cosmetics::Premium::Twist));
    building.decor = Some(cosmetics::Decor::Cats);
    assert_eq!(ids(&building).0, [find("prtwist"), find("dccats")]);
}

/// Столица исходной игры, снятая в Studio: модель, число, сумма x, y, z и размеров.
const CAPITAL_PROPS: [(&str, u32, [f64; 4]); 12] = [
    ("lamp", 468, [107528.00, 280.80, -18872.00, 280.800]),
    (
        "tree_tall",
        1472,
        [-1531990.99, -4411.40, -1592460.55, 1595.219],
    ),
    ("car_hatch", 77, [21797.23, 0.0, 6980.55, 46.2]),
    ("car_suv", 69, [12064.88, 0.0, -7831.05, 41.4]),
    ("tree_pine", 131, [-104920.79, -299.0, -128361.03, 142.723]),
    ("bench", 68, [-1062.96, 62.4, -11846.0, 54.4]),
    ("car_sedan", 59, [14942.24, 0.0, -612.66, 35.4]),
    ("fountain", 54, [832.0, 54.0, -12512.0, 37.8]),
    ("trashbin", 14, [-1006.96, 8.4, -738.0, 11.2]),
    ("trafficlight", 76, [17280.0, 45.6, 12800.0, 53.2]),
    ("busstop", 3, [2520.0, 1.8, 21.0, 2.1]),
    (
        "tree_round",
        1317,
        [-698329.21, -2409.2, -1294765.37, 1320.426],
    ),
];
/// То же для «Портового» и Верхнезаречневска: по числу.
const OTHER_PROPS: [(u16, [(&str, u32); 3]); 2] = [
    (3, [("car_suv", 36), ("tree_round", 1072), ("lamp", 259)]),
    (5, [("car_suv", 25), ("tree_round", 602), ("lamp", 122)]),
];

/// Уличные модели стоят там же, где в исходной игре. Суммы совпадают, только если генератор прошёл
/// город в том же порядке и с теми же случайными числами.
#[test]
fn props_match_the_original() {
    let (country, catalog) = (country(), catalog());
    let props = |city: u16| {
        let plan = CityPlan::new(&country, &catalog, CityId(city));
        let mut sums = std::collections::BTreeMap::<String, (u32, [f64; 4])>::new();
        for cell in &plan.cells {
            for m in cell.street.models.iter().chain(&cell.lot.models) {
                let model = catalog.model(m.model);
                if !model.file.starts_with("props") {
                    continue;
                }
                let sum = sums.entry(model.id.clone()).or_default();
                sum.0 += 1;
                for (sum, v) in sum.1.iter_mut().zip([m.at.x, m.at.y, m.at.z, m.scale]) {
                    *sum += f64::from(v);
                }
            }
        }
        sums
    };
    let capital = props(0);
    assert_eq!(capital.len(), CAPITAL_PROPS.len());
    for (name, count, sums) in CAPITAL_PROPS {
        let (n, ours) = capital[name];
        assert_eq!(n, count, "{name}");
        for (a, b) in ours.iter().zip(sums) {
            assert!((a - b).abs() < 0.02, "{name}: {ours:?}, в игре {sums:?}");
        }
    }
    for (city, expected) in OTHER_PROPS {
        let ours = props(city);
        for (name, count) in expected {
            assert_eq!(ours[name].0, count, "город {city}, {name}");
        }
    }
}
