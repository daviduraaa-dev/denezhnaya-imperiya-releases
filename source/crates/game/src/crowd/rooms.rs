//! Люди в комнате, где стоит игрок: работники у оборудования отделов, продавцы, врачи, офисные за
//! столами, посетители торгового центра и клиники, жильцы в холле.

use std::f32::consts::PI;

use bevy::{
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};
use di_core::{Building, BuildingId, Product, UnitKind};
use di_game::people::{
    body::{Body, People},
    pack::Move,
    pose::Player,
};

use super::{
    Crowd, LONG,
    nav::{Flat, Grid, Track},
    work::{Worker, beside},
};
use crate::{
    city::{simulation::Current, stream::ActiveCity},
    person::{
        Inside, Shapes, Walker,
        collide::{Obb, Surroundings, Terrain},
        equipment,
        room::{self, RoomKind},
        shapes::Kit,
    },
};

/// Кто стоит на рабочем месте: вид точки и занятие.
const STAFF: [(&str, &str); 4] = [
    ("desk", "advertise"),
    ("reception", "bankdep"),
    ("shop", "retail"),
    ("doctor", "research"),
];

/// Куда ходят посетители.
fn visited(kind: RoomKind) -> &'static [&'static str] {
    match kind {
        RoomKind::Office => &["cooler", "printer", "board", "sofa"],
        RoomKind::Mall => &["browse", "table", "bench"],
        RoomKind::Clinic => &["chair"],
        RoomKind::Lobby => &["lift", "sofa"],
        _ => &[],
    }
}

/// Высота сиденья, стады; `None` — здесь стоят.
fn seat(kind: &str) -> Option<f32> {
    match kind {
        "desk" | "table" | "chair" => Some(1.9),
        "sofa" => Some(1.6),
        "bench" => Some(1.5),
        _ => None,
    }
}

type Units = Vec<(u8, UnitKind, Option<Product>)>;
type Key = (BuildingId, Units);

/// Комната проверочной галереи (`--demo-rooms`): партии нет, а люди в ней нужны.
#[derive(Resource, Default)]
pub struct Showcase(pub Option<(Inside, Building, Units)>);

/// Комната, в которой сейчас стоит игрок.
#[derive(Resource, Default)]
pub(super) struct Hall {
    key: Option<Key>,
    /// Кадров с появления: стены комнаты готовятся отдельно.
    age: u32,
    task: Option<Task<Plan>>,
    root: Option<Entity>,
    kind: Option<RoomKind>,
    grid: Option<Grid>,
    spots: Vec<Spot>,
}

struct Spot {
    kind: &'static str,
    at: Vec3,
    yaw: f32,
    busy: bool,
    /// На первом этаже: на галерею не ходят.
    ground: bool,
}

struct Plan {
    grid: Grid,
    spots: Vec<Spot>,
    hands: Vec<(UnitKind, Vec3, f32)>,
}

/// Человек, который ходит по комнате между точками.
#[derive(Component)]
pub(super) struct Guest {
    staff: bool,
    home: usize,
    /// Точка, на которой он или к которой идёт.
    spot: usize,
    walks: bool,
    until: f32,
    track: Track,
}

/// Вошли в здание — позвать людей, вышли — отпустить.
#[allow(clippy::too_many_arguments)]
pub(super) fn settle(
    mut commands: Commands,
    mut crowd: ResMut<Crowd>,
    mut people: ResMut<People>,
    mut hall: ResMut<Hall>,
    active: Res<ActiveCity>,
    current: Res<Current>,
    (walker, showcase): (Res<Walker>, Res<Showcase>),
    shapes: Res<Shapes>,
) {
    let hall = &mut *hall;
    let shown = showcase.0.clone();
    let shown = shown.map(|(inside, kind, units)| (inside, kind, (inside.building, units)));
    let here = walker.inside.zip(current.0.as_ref()).and_then(|(i, s)| {
        let b = s.game.company().building(i.building)?;
        let units = b.units().map(|(at, u)| (at.slot, u.kind, u.product));
        Some((i, b.kind, (i.building, units.collect())))
    });
    let here = shown.or(here);
    let key = here.as_ref().map(|h| &h.2);
    if key != hall.key.as_ref() || crowd.forced == Some(0) {
        if let Some(root) = hall.root {
            commands.entity(root).despawn();
        }
        *hall = Hall {
            key: key.cloned(),
            ..default()
        };
        return;
    }
    let Some((inside, building, key)) = here else {
        return;
    };
    hall.age += 1;
    if hall.root.is_none() && hall.task.is_none() && hall.age > 3 && !shapes.room.is_empty() {
        let walls = shapes.room.clone();
        hall.task = Some(
            AsyncComputeTaskPool::get()
                .spawn(async move { plan(&walls, inside, building, &key.1) }),
        );
    }
    let Some(mut plan) = hall.task.as_mut().and_then(check_ready) else {
        return;
    };
    hall.task = None;
    let root = (
        ChildOf(active.root),
        Transform::default(),
        Visibility::default(),
    );
    let root = commands.spawn(root).id();
    for (unit, at, yaw) in plan.hands {
        let look = crowd.someone(unit.key());
        let player = Player::new(Move::Work, crowd.chance(), crowd.between(0.92, 1.08));
        let place = Transform::from_translation(at).with_rotation(Quat::from_rotation_y(yaw));
        if let Some(entity) = people.spawn(&mut commands, root, look, 1.0, player, place) {
            let rest = [Vec3::new(2.5, 0.0, 1.5), Vec3::new(-2.5, 0.0, 1.5)]
                .map(|d| at + d)
                .into_iter()
                .find(|p| {
                    plan.grid
                        .at(p.xz2())
                        .is_some_and(|y| (y - at.y).abs() < 0.3)
                });
            let shift = crowd.between(5.0, 20.0);
            commands
                .entity(entity)
                .insert(Worker::new(at, yaw, rest, shift));
        }
    }
    let mut guests = Vec::new();
    for (i, spot) in plan.spots.iter_mut().enumerate() {
        if let Some((_, job)) = STAFF.iter().find(|(kind, _)| *kind == spot.kind) {
            spot.busy = true;
            guests.push((i, crowd.someone(job), true));
        }
    }
    let visit = visited(inside.kind);
    let mut free: Vec<usize> = (0..plan.spots.len())
        .filter(|&i| {
            let s = &plan.spots[i];
            !s.busy && s.ground && visit.contains(&s.kind)
        })
        .collect();
    crowd.rng.shuffle(&mut free);
    let want = match inside.kind {
        RoomKind::Mall => free.len().min(9),
        RoomKind::Clinic => (free.len() * 3).div_ceil(5),
        RoomKind::Lobby => 2,
        _ => 0,
    };
    for &i in free.iter().take(want) {
        plan.spots[i].busy = true;
        guests.push((i, crowd.someone("street"), false));
    }
    for (i, look, staff) in guests {
        let spot = &plan.spots[i];
        let mut player = Player::new(pose(spot.kind), crowd.chance(), crowd.between(0.92, 1.08));
        player.sit(seat(spot.kind));
        let place =
            Transform::from_translation(spot.at).with_rotation(Quat::from_rotation_y(spot.yaw));
        if let Some(entity) = people.spawn(&mut commands, root, look, 1.0, player, place) {
            commands.entity(entity).insert(Guest {
                staff,
                home: i,
                spot: i,
                walks: false,
                until: crowd.between(4.0, 14.0),
                track: Track::new(spot.at, spot.yaw),
            });
        }
    }
    hall.root = Some(root);
    hall.kind = Some(inside.kind);
    hall.grid = Some(plan.grid);
    hall.spots = plan.spots;
}

/// Чем заняты на точке: продавцы, врачи и офисные работают, остальные стоят или сидят.
fn pose(kind: &str) -> Move {
    match kind {
        "desk" | "doctor" => Move::Work,
        _ => Move::Idle,
    }
}

fn plan(walls: &[Obb], inside: Inside, building: Building, units: &Units) -> Plan {
    let k = inside.kind.dims();
    let size = Vec2::new(k.w, k.d);
    let terrain = Terrain::default();
    let around = Surroundings {
        terrain: &terrain,
        shapes: Vec::new(),
        extra: walls,
    };
    let origin = inside.origin;
    let grid = Grid::new(&around, origin.xz2() - size / 2.0, size, origin.y);
    // `yaw` точки, как у персонажа, отсчитан от взгляда на −Z, а люди смотрят на +Z
    let mut spots: Vec<Spot> = room::build(building)
        .spots
        .iter()
        .map(|s| Spot {
            kind: s.kind,
            at: origin + s.at,
            yaw: s.yaw + PI,
            busy: false,
            ground: s.at.y < 2.0,
        })
        .collect();
    let consults: Vec<Spot> = spots
        .iter()
        .filter(|s| s.kind == "doctor")
        .map(|s| Spot {
            kind: "consult",
            at: s.at + Quat::from_rotation_y(s.yaw) * Vec3::Z * 2.6,
            yaw: s.yaw + PI,
            busy: false,
            ground: true,
        })
        .collect();
    spots.extend(consults);
    let mut hands = Vec::new();
    if room::has_stations(building) {
        for &(slot, unit, product) in units {
            let desk = room::station(inside.kind, slot);
            let mut kit = Kit::default();
            equipment::build(&mut kit, unit, product, building, Vec3::new(0.0, 0.0, 3.6));
            // пульт отдела тоже мешает
            room::desk(&mut kit, Vec3::new(0.0, 1.5, 3.6));
            let parts: Vec<Obb> = kit.parts.iter().map(|p| p.obb()).collect();
            if let Some((at, yaw)) = beside(&parts) {
                let at = origin + Vec3::new(desk.x + at.x, 0.0, desk.z - 3.6 + at.y);
                hands.push((unit, at, yaw));
            }
        }
    }
    Plan { grid, spots, hands }
}

/// Перерывы офисных, прогулки покупателей, пациенты к врачу.
pub(super) fn live(
    mut crowd: ResMut<Crowd>,
    mut hall: ResMut<Hall>,
    mut guests: Query<(&mut Guest, &mut Body, &mut Transform)>,
    time: Res<Time<Real>>,
) {
    let hall = &mut *hall;
    let (Some(grid), Some(kind)) = (&hall.grid, hall.kind) else {
        return;
    };
    let dt = time.delta_secs().min(LONG);
    let mut away = guests
        .iter()
        .filter(|(g, _, _)| g.staff && g.spot != g.home)
        .count();
    for (mut guest, mut body, mut transform) in &mut guests {
        if !body.ready() {
            continue;
        }
        let g = &mut *guest;
        let (path, over) = body.advance(dt);
        let floor = hall.spots[g.home].at.y;
        if g.walks {
            let ground = |p: Vec2| grid.at(p).or(Some(floor));
            if !g.track.advance(path, 0.0, dt, ground) {
                let spot = &hall.spots[g.spot];
                g.walks = false;
                g.until = crowd.between(6.0, 14.0);
                body.player.play(pose(spot.kind));
                body.player.sit(seat(spot.kind));
            }
        } else {
            let spot = &hall.spots[g.spot];
            g.track.pos = g.track.pos.lerp(spot.at, (dt * 8.0).min(1.0));
            g.track.face(spot.yaw, dt);
            g.until -= dt;
            if over {
                body.player.play(pose(spot.kind));
            }
            if g.until < 0.0 {
                g.until = crowd.between(6.0, 14.0);
                let to = if g.staff {
                    if g.spot != g.home {
                        Some(g.home)
                    } else if spot.kind == "shop" && crowd.chance() < 0.4 {
                        body.player.play(Move::Wave);
                        None
                    } else if kind == RoomKind::Office
                        && spot.kind == "desk"
                        && away < 2
                        && crowd.chance() < 0.12
                    {
                        free(hall, crowd.chance(), visited(kind))
                    } else {
                        None
                    }
                } else if spot.kind == "chair" && crowd.chance() < 0.3 {
                    free(hall, crowd.chance(), &["consult"])
                } else {
                    free(hall, crowd.chance(), visited(kind))
                };
                if let Some(to) = to
                    && let Some(path) = way(grid, g.track.pos, hall.spots[to].at)
                {
                    away += usize::from(g.staff && to != g.home);
                    hall.spots[g.spot].busy = g.staff && g.spot == g.home;
                    hall.spots[to].busy = true;
                    g.spot = to;
                    g.walks = true;
                    g.track.push(&path);
                    body.player.sit(None);
                    body.player.play(Move::Walk);
                }
            }
        }
        transform.translation = g.track.pos;
        transform.rotation = Quat::from_rotation_y(g.track.yaw);
    }
}

fn free(hall: &Hall, roll: f32, kinds: &[&str]) -> Option<usize> {
    let list: Vec<usize> = (0..hall.spots.len())
        .filter(|&i| {
            let s = &hall.spots[i];
            !s.busy && s.ground && kinds.contains(&s.kind)
        })
        .collect();
    list.get((roll * list.len() as f32) as usize).copied()
}

/// Путь между точками: из-за стола — на ближайшее свободное место, дальше по проходам.
fn way(grid: &Grid, from: Vec3, to: Vec3) -> Option<Vec<Vec3>> {
    let a = grid.nearest(from.xz2(), 3.5)?;
    let b = grid.nearest(to.xz2(), 3.5)?;
    let mut path = grid.path(a, b, f32::MAX, |_| Some(1.0))?;
    path.push(to);
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use di_core::PlotId;

    /// В каждой комнате с посетителями от любой точки можно дойти до любой другой.
    #[test]
    fn guests_can_walk_between_spots() {
        for &building in Building::ALL {
            let kind = RoomKind::of(building);
            let inside = Inside {
                building: BuildingId(0),
                plot: PlotId(0),
                kind,
                origin: Vec3::new(120.0, room::FLOOR, -40.0),
            };
            let mut walls = room::build(building).kit.colliders();
            for w in &mut walls {
                w.center += inside.origin;
            }
            let units: Vec<_> = room::units_of(building)
                .iter()
                .enumerate()
                .map(|(i, &u)| (i as u8, u, None))
                .collect();
            let plan = plan(&walls, inside, building, &units);
            assert_eq!(
                plan.hands.len(),
                if room::has_stations(building) {
                    units.len()
                } else {
                    0
                },
                "{building:?}: не всем работникам нашлось место"
            );
            let visit = visited(kind);
            let spots: Vec<_> = plan
                .spots
                .iter()
                .filter(|s| s.ground && visit.contains(&s.kind))
                .collect();
            for pair in spots.windows(2) {
                assert!(
                    way(&plan.grid, pair[0].at, pair[1].at).is_some(),
                    "{building:?}: нет пути {} → {}",
                    pair[0].kind,
                    pair[1].kind
                );
            }
        }
    }
}
