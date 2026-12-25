//! Маршруты и движение без окна.

use std::path::Path;

use bevy::{math::Vec2, tasks::TaskPool};
use di_core::{CityId, Country, random::Random};

use super::{Traffic, road::*};
use crate::{
    city::{catalog::of_project, models::Library, plan::CityPlan},
    person::collide::{Surroundings, Terrain, cell_shape},
};

const KINDS: [Kind; 4] = [Kind::Car(0), Kind::Van, Kind::Truck, Kind::Semi];

fn city(id: u16) -> (Country, CityPlan, Vec<Route>) {
    let country = Country::new(&TaskPool::new());
    let catalog = of_project();
    let plan = CityPlan::new(&country, &catalog, CityId(id));
    let routes = routes(&country, &catalog, CityId(id), &plan);
    (country, plan, routes)
}

/// Во всех городах есть где ездить.
#[test]
fn every_city_has_routes() {
    let country = Country::new(&TaskPool::new());
    let catalog = of_project();
    for id in country.city_ids() {
        let plan = CityPlan::new(&country, &catalog, id);
        let routes = routes(&country, &catalog, id, &plan);
        assert!(!routes.is_empty(), "{}", plan.name);
        assert!(routes.iter().all(|r| r.length() > 200.0));
    }
}

/// Машины любого размера проезжают маршруты, не задевая домов, столбов, опор и припаркованных
/// машин: сверка с теми же формами, о которые ударяется персонаж.
#[test]
fn routes_are_clear_of_everything_solid() {
    let (_, plan, routes) = city(0);
    let library = Library::new(
        of_project().into(),
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets")),
        0,
    );
    let terrain = Terrain::of(&plan);
    let mut cells = std::collections::HashMap::new();
    let highway = routes.iter().position(|r| r.highway).unwrap();
    let mut checked = 0;
    // магистраль и по улице каждого направления: форма клетки считается долго
    for i in [highway, highway + 1, routes.len() - 1] {
        let route = &routes[i];
        for (kind, dir) in KINDS.iter().flat_map(|k| [(k, 1.0), (k, -1.0)]) {
            if *kind == Kind::Semi && !route.highway {
                continue;
            }
            let half = kind.half();
            let mut along = half.x;
            while along < route.length() - half.x {
                let shape = route.at(dir, along, half);
                along += 2.0;
                let n = (half.x / half.y).ceil() as i32;
                for k in -n..=n {
                    let shift = k as f32 / n as f32 * (half.x - half.y * 0.8);
                    let p = shape.at + shape.dir * shift;
                    let cell = |v: f32| ((v + plan.half) / 80.0).floor() as i32;
                    let (col, row) = (cell(p.x), cell(p.y));
                    let mut shapes = Vec::new();
                    for (c, r) in [
                        (col, row),
                        (col - 1, row),
                        (col, row - 1),
                        (col - 1, row - 1),
                        (col + 1, row),
                        (col, row + 1),
                    ] {
                        let size = plan.size as i32;
                        if (0..size).contains(&c) && (0..size).contains(&r) {
                            shapes.push((r * size + c) as usize);
                        }
                    }
                    for &c in &shapes {
                        cells
                            .entry(c)
                            .or_insert_with(|| cell_shape(&plan, &library, c, &plan.cells[c].lot));
                    }
                    let around = Surroundings {
                        terrain: &terrain,
                        shapes: shapes.iter().map(|c| &cells[c]).collect(),
                        extra: &[],
                    };
                    for (bottom, top) in around.spans(p, half.y * 0.8) {
                        assert!(
                            top < 1.3 || bottom > 4.5,
                            "{kind:?} задевает {bottom}..{top} в {p:?}, маршрут {i}"
                        );
                    }
                    checked += 1;
                }
            }
        }
    }
    assert!(checked > 10_000);
}

/// Пешеход из угла в угол через дорогу: ждёт, пока участок закрыт, и не идёт в машину.
struct Walker {
    at: Vec2,
    dir: Vec2,
    left: f32,
    waits: bool,
}

fn crossing(rng: &mut Random, plan: &CityPlan) -> Walker {
    // люди ходят только там, где вокруг перекрёстка город
    let node = loop {
        let (c, r) = [(); 2]
            .map(|()| rng.integer(1, plan.size as i32 - 1) as usize)
            .into();
        let n = plan.size as usize;
        if [(c - 1, r - 1), (c, r - 1), (c - 1, r), (c, r)]
            .iter()
            .all(|(c, r)| plan.paved[r * n + c])
        {
            break Vec2::new(c as f32, r as f32) * 80.0 - plan.half;
        }
    };
    let side = if rng.number() < 0.5 { 4.8 } else { -7.2 };
    let (dir, start) = if rng.number() < 0.5 {
        (Vec2::X, Vec2::new(-10.0, side))
    } else {
        (Vec2::Y, Vec2::new(side, -10.0))
    };
    Walker {
        at: node + start,
        dir,
        left: 20.0,
        waits: false,
    }
}

/// Десять минут столицы: никто не проезжает друг сквозь друга и сквозь людей, никто не застревает.
#[test]
fn nobody_passes_through_anybody() {
    // столица и город без эстакады; зёрна — разные стечения машин
    std::thread::scope(|s| {
        for (id, seed) in [
            (0, 5),
            (0, 6),
            (0, 7),
            (0, 8),
            (132, 5),
            (187, 6),
            (55, 1),
            (120, 2),
        ] {
            s.spawn(move || ten_minutes(id, seed));
        }
    });
}

fn ten_minutes(id: u16, seed: i64) {
    let (_, plan, routes) = city(id);
    let mut roads = Roads::new(routes, seed);
    roads.fill(plan.size);
    for ship in 0..6 {
        roads.add(KINDS[1 + ship as usize % 3], 34.0, Some(ship), true);
    }
    let mut rng = Random::new(seed + 100);
    let mut people: Vec<Walker> = (0..400).map(|_| crossing(&mut rng, &plan)).collect();
    let dt = 1.0 / 30.0;
    let mut stuck = vec![0.0f32; roads.vehicles.len()];
    let mut worst = 0.0f32;
    let (mut trips, mut waits) = (0, 0);
    for frame in 0..18_000 {
        let blockers: Vec<Blocker> = people
            .iter()
            .map(|p| Blocker {
                at: p.at,
                radius: 0.6,
                waits: p.waits,
            })
            .collect();
        // порой медленный кадр
        let dt = if frame % 97 == 0 { 0.1 } else { dt };
        roads.step(dt, false, &blockers, &[], Vec2::ZERO);
        let shapes: Vec<_> = roads
            .vehicles
            .iter()
            .filter(|v| !v.hidden && v.grow > 0.9)
            .map(|v| roads.shape(v))
            .collect();
        for (i, a) in shapes.iter().enumerate() {
            for b in &shapes[i + 1..] {
                assert!(!a.overlaps(b), "кадр {frame}: {a:?} и {b:?}");
            }
            for p in &people {
                assert!(!a.near(p.at, 0.5), "кадр {frame}: {a:?} и человек {}", p.at);
            }
        }
        for p in &mut people {
            let next = p.at + p.dir * 1.4;
            let stop = roads
                .shut
                .iter()
                .any(|s| s.contains(next) && !s.contains(p.at))
                || shapes.iter().any(|s| s.near(next, 0.7));
            p.waits = stop;
            if stop {
                waits += 1;
                continue;
            }
            p.at += p.dir * 4.0 * dt;
            p.left -= 4.0 * dt;
            if p.left < 0.0 {
                trips += 1;
                // в закрытом месте никто не появляется
                *p = loop {
                    let new = crossing(&mut rng, &plan);
                    if !roads.shut.iter().any(|s| s.contains(new.at)) {
                        break new;
                    }
                };
            }
        }
        for (v, stuck) in roads.vehicles.iter().zip(&mut stuck) {
            *stuck = if v.speed > 1.0 { 0.0 } else { *stuck + dt };
            worst = worst.max(*stuck);
        }
    }
    assert!(worst < 45.0, "машина стояла {worst} с");
    assert!(
        trips > 1000 && waits > 0,
        "{trips} переходов, {waits} ожиданий"
    );
}

/// На паузе машины стоят, и ни одна — на перекрёстке; потом едут дальше.
#[test]
fn pause_stops_the_traffic_off_the_crossings() {
    let (_, plan, routes) = city(0);
    let mut roads = Roads::new(routes, 11);
    roads.fill(plan.size);
    let run = |roads: &mut Roads, seconds: f32, paused| {
        for _ in 0..(seconds * 60.0) as u32 {
            roads.step(1.0 / 60.0, paused, &[], &[], Vec2::ZERO);
        }
    };
    run(&mut roads, 20.0, false);
    run(&mut roads, 25.0, true);
    let places: Vec<Vec2> = roads.vehicles.iter().map(|v| roads.shape(v).at).collect();
    assert!(roads.vehicles.iter().all(|v| v.speed < 0.01));
    assert!(roads.shut.is_empty(), "занятых перекрёстков нет");
    run(&mut roads, 5.0, true);
    let same = |roads: &Roads| {
        let now = roads.vehicles.iter().map(|v| roads.shape(v).at);
        now.zip(&places)
            .filter(|(a, b)| a.distance(**b) < 0.1)
            .count()
    };
    assert_eq!(same(&roads), places.len());
    run(&mut roads, 5.0, false);
    assert!(same(&roads) < places.len() / 4);
}

/// Груз игрока ездит по магистрали и исчезает, когда прибыл.
#[test]
fn shipments_keep_to_the_highway() {
    let (_, _, routes) = city(0);
    let mut roads = Roads::new(routes, 2);
    roads.add(Kind::Truck, 34.0, Some(9), false);
    for _ in 0..60 * 300 {
        roads.step(1.0 / 60.0, false, &[], &[], Vec2::ZERO);
        assert!(roads.highway(&roads.vehicles[0]));
    }
    assert!(roads.vehicles[0].speed > 5.0);
    roads.vehicles[0].leaving = true;
    for _ in 0..60 {
        roads.step(1.0 / 60.0, false, &[], &[], Vec2::ZERO);
    }
    assert!(roads.vehicles.is_empty());
}

#[test]
fn people_clear_the_way_for_the_players_truck() {
    let traffic = Traffic {
        truck: Some(Shape {
            at: Vec2::ZERO,
            dir: Vec2::Y,
            half: Vec2::new(5.0, 2.0),
        }),
        ..Default::default()
    };
    for x in [-1.5, 1.5] {
        // идёт навстречу кабине — уходит в свою сторону, а не ждёт
        let at = Vec2::new(x, 9.0);
        assert!(!traffic.stops(at, at - Vec2::Y));
        let away = traffic.aside(at).unwrap();
        assert!(away.x * x > 0.0 && away.y.abs() < 1e-6);
        // отошёл: обратно под колёса не шагает
        let beside = at + away * 2.0;
        assert!(traffic.aside(beside).is_none() && traffic.stops(beside, at));
    }
    assert!(traffic.aside(Vec2::new(0.0, 25.0)).is_none());
}
