//! Случайные числа, города, недра, фирмы, клетки и дороги — против эталона.

use di_core::country::{Axis, Water};
use di_core::noise::noise;
use di_core::random::Random;
use di_core::{Building, CityId, DepositId, FirmId, Product, Zone};
use serde_json::{Value, json};

use crate::{COUNTRY, Hash, city, int, list, num, nums, plot, product, rows, text};

#[test]
fn random_matches_roblox() {
    for row in rows("random") {
        let mut rng = Random::new(num(&row[0]) as i64);
        for (i, want) in list(row)[1..].chunks(5).enumerate() {
            let got = [
                rng.number(),
                f64::from(rng.integer(1, 6)),
                f64::from(rng.integer(-200, 200)),
                rng.range(-0.08, 0.08),
                rng.range(15_000.0, 60_000.0),
            ];
            assert_eq!(
                got.as_slice(),
                nums(&json!(want)),
                "зерно {}, шаг {i}",
                row[0]
            );
        }
    }
}

#[test]
fn noise_matches_roblox() {
    for row in rows("noise") {
        let v = nums(row);
        assert_eq!(noise(v[0], v[1], v[2]), v[3], "{row}");
    }
}

#[test]
fn cities_match_roblox() {
    assert_eq!(COUNTRY.cities.len(), rows("cities").len());
    for (city, want) in COUNTRY.cities.iter().zip(rows("cities")) {
        let districts = city.districts.iter();
        let water = city.water.iter().map(|w| match *w {
            Water::Circle { x, z, r } => json!([x, z, r]),
            Water::Rect { x1, z1, x2, z2 } => json!([x1, z1, x2, z2]),
        });
        let mountains = city.mountains.iter();
        let tastes = city.tastes.iter();
        let got = json!({
            "id": city.key,
            "name": city.name.ru(),
            "desc": city.desc.ru(),
            "profile": city.profile.key(),
            "tier": city.tier.def().name,
            "size": f64::from(city.size),
            "x": city.map_x,
            "z": city.map_z,
            "population": city.population,
            "wealth": city.wealth,
            "priceIndex": city.price_index,
            "landBase": city.land_base,
            "density": city.density,
            "temp": city.climate.temp,
            "hum": city.climate.humidity,
            "fert": city.climate.fertility,
            "port": city.port,
            "coastal": city.coastal,
            "generated": city.generated,
            "demandMul": tastes.map(|(p, mul)| (p.key().to_owned(), json!(mul))).collect::<serde_json::Map<_, _>>(),
            "districts": districts.map(|d| json!([d.name, d.zone.key(), d.x, d.z, d.weight])).collect::<Vec<_>>(),
            "water": water.collect::<Vec<_>>(),
            "mountains": mountains.map(|m| json!([m.x, m.z, m.r])).collect::<Vec<_>>(),
            "firstId": f64::from(city.first_plot.0 + 1),
            "originX": city.origin_x,
            "originZ": city.origin_z,
        });
        assert_eq!(got, floats(want), "город {}", city.key);
    }
}

/// Все числа — f64, иначе `3` и `3.0` в JSON считаются разными.
fn floats(value: &Value) -> Value {
    match value {
        Value::Number(n) => json!(n.as_f64().unwrap()),
        Value::Array(list) => list.iter().map(floats).collect(),
        Value::Object(map) => map.iter().map(|(k, v)| (k.clone(), floats(v))).collect(),
        other => other.clone(),
    }
}

#[test]
fn deposits_match_roblox() {
    assert_eq!(COUNTRY.deposits.len(), rows("deposits").len());
    for (i, (deposit, want)) in COUNTRY.deposits.iter().zip(rows("deposits")).enumerate() {
        assert_eq!(deposit.key, text(&want[0]));
        assert_eq!(deposit.city, city(&want[1]), "{want}");
        assert_eq!(deposit.resource, product(&want[2]), "{want}");
        assert_eq!(deposit.richness, num(&want[5]), "{want}");
        assert_eq!(deposit.reserve, num(&want[6]), "{want}");
        assert_eq!(json!(deposit.hidden), want[7], "{want}");
        let place = (!want[9].is_null()).then(|| plot(&want[9]));
        assert_eq!(COUNTRY.deposit_plot(DepositId(i as u16)), place, "{want}");
    }
}

#[test]
fn firms_match_roblox() {
    assert_eq!(COUNTRY.firms.len(), rows("firms").len());
    for (i, (firm, want)) in COUNTRY.firms.iter().zip(rows("firms")).enumerate() {
        assert_eq!(firm.key, text(&want[0]));
        assert_eq!(firm.name, text(&want[1]), "{want}");
        assert_eq!(firm.city, city(&want[2]), "{want}");
        assert_eq!(Some(firm.zone), Zone::from_key(text(&want[3])), "{want}");
        let kind = Building::from_key(text(&want[4]));
        assert_eq!(Some(firm.kind), kind, "{want}");
        let goods = |v: &Value| (product(&v[0]), num(&v[1]), num(&v[2]), num(&v[3]));
        let offers = firm.offers.iter();
        assert_eq!(
            offers
                .map(|o| (o.product, o.price, o.quality, o.per_day))
                .collect::<Vec<_>>(),
            list(&want[6]).iter().map(goods).collect::<Vec<_>>(),
            "{want}"
        );
        let retail = firm.retail.iter();
        assert_eq!(
            retail
                .map(|s| (s.product, s.price, s.quality, s.brand))
                .collect::<Vec<_>>(),
            list(&want[7]).iter().map(goods).collect::<Vec<_>>(),
            "{want}"
        );
        let place = COUNTRY.firm_plot(FirmId(i as u16));
        assert_eq!(place, plot(&want[5]), "{want}");
    }
}

/// Все 190 948 клеток: свёртка каждого поля по городу.
#[test]
fn plots_match_roblox() {
    const FIELDS: [&str; 14] = [
        "район",
        "номер района",
        "вода",
        "берег",
        "скрыто",
        "земля",
        "цена",
        "плодородие",
        "температура",
        "влажность",
        "застройка",
        "недра",
        "фирма",
        "место",
    ];
    for (id, want) in COUNTRY.city_ids().zip(rows("cells")) {
        let city = COUNTRY.city(id);
        let mut hash = FIELDS.map(|_| Hash::new());
        for (i, p) in (0..).zip(COUNTRY.plots(id).iter()) {
            let plot = di_core::PlotId(city.first_plot.0 + i);
            let (x, z) = city.plot_center(plot);
            let (col, row) = city.col_row(plot);
            let number = |n: Option<u16>| n.map_or(0, |n| u64::from(n) + 1);
            let values = [
                p.zone.index() as u64 + 1,
                u64::from(p.district) + 1,
                u64::from(p.water),
                u64::from(p.shore),
                u64::from(p.hidden),
                p.land as u64,
                p.price as u64,
                u64::from(p.fertility),
                (i64::from(p.temp) + 1000) as u64,
                u64::from(p.humidity),
                p.decor.map_or(0, |d| d.index() as u64 + 1),
                number(p.deposit.map(|d| d.0)),
                number(p.firm.map(|f| f.0)),
                (city.origin_x + x + 100_000.0) as u64,
            ];
            for (hash, value) in hash.iter_mut().zip(values) {
                hash.add(value);
            }
            let place = &mut hash[FIELDS.len() - 1];
            place.add((city.origin_z + z + 100_000.0) as u64);
            place.add(u64::from((col + 1) * 100 + row + 1));
        }
        for ((field, hash), want) in FIELDS.iter().zip(hash).zip(list(want)) {
            assert_eq!(hash.0, num(want) as u64, "город {}: {field}", city.key);
        }
    }
}

#[test]
fn roads_match_roblox() {
    for (id, want) in COUNTRY.city_ids().zip(rows("roads")) {
        let city = COUNTRY.city(id);
        assert_eq!(city.mid(), int(&want[0]), "{}", city.key);
        assert_eq!(city.highway(), num(&want[1]), "{}", city.key);
        let crossroads = (num(&want[2]), num(&want[3]));
        assert_eq!(city.crossroads(), crossroads, "{}", city.key);
        let roads = COUNTRY.highways(id);
        let runs = roads.runs.iter();
        let runs = runs.map(|r| json!([r.axis == Axis::X, r.cells.start + 1, r.cells.end + 1]));
        assert_eq!(runs.collect::<Value>(), want[4], "{}", city.key);
        let bridges = roads.bridges.iter();
        let bridges = bridges.map(|(axis, i)| json!([*axis == Axis::X, i + 1]));
        assert_eq!(bridges.collect::<Value>(), want[5], "{}", city.key);
    }
}

/// Порт, расстояния и спрос: для каждого города бит в бит по всем городам и товарам.
#[test]
fn distances_and_demand_match_roblox() {
    let order: Vec<Product> = text_products();
    for (id, want) in COUNTRY.city_ids().zip(rows("cityMath")) {
        let city = COUNTRY.city(id);
        assert_eq!(COUNTRY.nearest_port(id), crate::city(&want[0]), "{id:?}");
        let mut distance = Hash::new();
        for other in COUNTRY.city_ids() {
            distance.add_bits(COUNTRY.distance(id, other));
        }
        assert_eq!(distance.0, num(&want[2]) as u64, "расстояния {id:?}");
        let mut demand = Hash::new();
        for &product in &order {
            demand.add_bits(city.demand(product, city.population, 1.0));
        }
        assert_eq!(demand.0, num(&want[3]) as u64, "спрос {id:?}");
    }
}

/// Товары по порядку `Config.ProductOrder`.
fn text_products() -> Vec<Product> {
    Product::ALL.to_vec()
}

#[test]
fn points_match_roblox() {
    for row in rows("points") {
        let (x, z) = (num(&row[0]), num(&row[1]));
        let want = (!row[2].is_null()).then(|| plot(&row[2]));
        assert_eq!(COUNTRY.plot_at(x, z), want, "{row}");
        let want = (!row[3].is_null()).then(|| city(&row[3]));
        assert_eq!(COUNTRY.city_at(x, z), want, "{row}");
    }
    assert_eq!(COUNTRY.plot_at(f64::NAN, 0.0), None);
    assert_eq!(COUNTRY.city_at(1e12, -1e12), None::<CityId>);
}
