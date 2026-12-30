//! Проверки «Готово, когда» задачи 12 без окна: у каждого вида здания есть интерьер, у каждого
//! отдела — оборудование, и в собранной комнате можно стоять и ходить, не проваливаясь.

use bevy::math::{Vec2, Vec3};
use di_core::{Building, UnitKind};

use super::{
    collide::{Body, Obb, Surroundings, Terrain},
    equipment, room,
    scene::{RoomKey, room_kit},
    shapes::Kit,
};

#[test]
fn every_building_has_an_interior() {
    for &b in Building::ALL {
        let r = room::build(b);
        assert!(r.kit.parts.len() > 20, "{b:?}: мало деталей");
        assert!(!r.kit.lights.is_empty(), "{b:?}: нет света");
        assert!(!r.kit.colliders().is_empty(), "{b:?}: нет стен");
        let (opaque, _) = r.kit.triangles(Vec3::ZERO);
        assert!(opaque.into_mesh().is_some(), "{b:?}: пустой меш");
    }
}

#[test]
fn every_unit_has_equipment_in_every_building_that_has_it() {
    let mut seen = std::collections::HashSet::new();
    for &b in Building::ALL {
        if !room::has_stations(b) {
            assert!(b.def().units.is_empty() || b.def().property.is_some());
            continue;
        }
        for &unit in room::units_of(b) {
            let products: Vec<_> = match unit.def().products {
                Some(list) => list.iter().copied().map(Some).collect(),
                None => vec![None],
            };
            for product in products {
                let mut kit = Kit::default();
                equipment::build(
                    &mut kit,
                    unit,
                    product,
                    b,
                    room::station(room::RoomKind::of(b), 4),
                );
                assert!(
                    kit.parts.len() >= 3,
                    "{b:?}/{unit:?}/{product:?}: нет оборудования"
                );
            }
            seen.insert(unit);
        }
    }
    for unit in UnitKind::ALL {
        assert!(
            seen.contains(unit),
            "{unit:?} не встречается ни в одном здании"
        );
    }
}

/// В полной комнате со всеми отделами персонаж стоит на полу, упирается в стены и не уходит
/// сквозь пол, даже если долго идти в каждую сторону и прыгать.
#[test]
fn cannot_fall_through_or_walk_out_of_any_room() {
    for &b in Building::ALL {
        let kind = room::RoomKind::of(b);
        let units = room::units_of(b)
            .iter()
            .enumerate()
            .map(|(i, &u)| {
                (
                    i as u8,
                    u,
                    u.def().products.and_then(|p| p.first().copied()),
                    1,
                )
            })
            .collect();
        let kit = room_kit(&RoomKey {
            lang: di_lang::current(),
            building: di_core::BuildingId(0),
            kind: b,
            units,
            skin: None,
        });
        // комната на высоте пола над землёй, как в городе
        let origin = Vec3::new(0.0, room::FLOOR, 0.0);
        let mut boxes = kit.colliders();
        for c in &mut boxes {
            c.center += origin;
        }
        let terrain = Terrain::default();
        let world = Surroundings {
            terrain: &terrain,
            shapes: Vec::new(),
            extra: &boxes,
        };
        let dims = kind.dims();
        for dir in [Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y, Vec2::new(0.7, -0.7)] {
            let mut body = Body {
                pos: origin + room::entry(kind),
                ..Body::default()
            };
            for i in 0..600 {
                world.step(&mut body, dir * 16.0, i % 50 == 0, 1.0 / 60.0);
                assert!(
                    body.pos.y >= room::FLOOR - 0.05,
                    "{b:?}: провалился до {}",
                    body.pos.y
                );
                let local = body.pos - origin;
                assert!(
                    local.x.abs() < dims.w / 2.0 && local.z.abs() < dims.d / 2.0 + 0.5,
                    "{b:?}: вышел сквозь стену в {local:?}"
                );
            }
        }
    }
}

/// Любой облик меняет комнату своего здания, но не то, обо что можно удариться: люди и персонаж
/// ходят в ней так же. Убранство не вылезает за стены и потолок.
#[test]
fn every_skin_dresses_the_room_without_new_walls() {
    use di_core::cosmetics::Skin;
    for &b in Building::ALL {
        let room = |skin| {
            room_kit(&RoomKey {
                lang: di_lang::current(),
                building: di_core::BuildingId(0),
                kind: b,
                units: Vec::new(),
                skin,
            })
        };
        let (plain, k) = (room(None), room::RoomKind::of(b).dims());
        let base = plain.colliders();
        let mut rooms = vec![plain.clone()];
        for skin in Skin::all_for(b) {
            let kit = room(Some(skin));
            assert!(kit.parts.len() > plain.parts.len() + 15, "{b:?} {skin:?}");
            assert_eq!(kit.colliders(), base, "{b:?} {skin:?}");
            assert_ne!(kit.parts[0].paint, plain.parts[0].paint, "{b:?}: пол");
            let added = kit.parts.iter().filter(|p| !p.solid && p.center.y > 0.05);
            for p in added.filter(|p| !plain.parts.iter().any(|q| q.center == p.center)) {
                let (at, half) = (p.center, p.size.min_element() / 2.0);
                // сердце эмблемы — из шаров: спинка утоплена в стену, как в оригинале
                assert!(
                    at.x.abs() < k.w / 2.0 && at.z.abs() < k.d / 2.0,
                    "{b:?} {skin:?}: {p:?} за стеной"
                );
                assert!(at.y + half < k.h, "{b:?} {skin:?}: {p:?} над потолком");
            }
            rooms.push(kit);
        }
        // розовая серия и розовый офис оформлены одинаково, как в оригинале; остальное — разное
        let colors: std::collections::HashSet<_> =
            rooms.iter().map(|r| r.parts[0].paint.color).collect();
        assert_eq!(colors.len(), 1 + Skin::all_for(b).count().min(4), "{b:?}");
    }
}

/// Грузовик разгоняется, упирается в стену, отъезжает назад и поворачивает вправо по D.
#[test]
fn the_truck_stops_at_walls_and_can_back_off() {
    use super::drive::Truck;
    use crate::traffic::road::Blocker;
    let terrain = Terrain {
        limit: 1000.0,
        ..Default::default()
    };
    let wall = [Obb::new(
        Vec3::new(0.0, 5.0, -60.0),
        Vec3::new(20.0, 5.0, 2.0),
        0.0,
    )];
    let world = Surroundings {
        terrain: &terrain,
        shapes: Vec::new(),
        extra: &wall,
    };
    let mut truck = Truck {
        pos: Vec3::ZERO,
        yaw: 0.0,
        speed: 0.0,
    };
    for _ in 0..240 {
        truck.step(&world, &[], 1.0, 0.0, 1.0 / 60.0);
        assert!(truck.fits(&world));
    }
    assert!((-54.0..-50.0).contains(&truck.pos.z), "{:?}", truck.pos);
    for _ in 0..120 {
        truck.step(&world, &[], -1.0, 0.0, 1.0 / 60.0);
    }
    assert!(truck.pos.z > -25.0 && truck.speed < -20.0);
    // человек впереди: грузовик встаёт перед ним и может отъехать
    let person = [Blocker {
        at: Vec2::new(0.5, truck.pos.z - 20.0),
        radius: 0.6,
        waits: true,
    }];
    let clear = |t: &Truck| !t.shape().near(person[0].at, person[0].radius);
    truck.speed = 0.0;
    for _ in 0..180 {
        truck.step(&world, &person, 1.0, 0.0, 1.0 / 60.0);
        assert!(clear(&truck));
    }
    let stop = truck.pos.z;
    assert!(stop < person[0].at.y + 9.0, "{stop} {person:?}");
    for _ in 0..60 {
        truck.step(&world, &person, -1.0, 0.0, 1.0 / 60.0);
    }
    assert!(truck.pos.z > stop + 5.0);
    // вперёд и вправо: нос с −Z поворачивает к +X
    truck.speed = 20.0;
    for _ in 0..30 {
        truck.step(&world, &[], 0.3, 1.0, 1.0 / 60.0);
    }
    assert!(truck.yaw < -0.5 && truck.pos.x > 0.5, "{truck:?}");
}
