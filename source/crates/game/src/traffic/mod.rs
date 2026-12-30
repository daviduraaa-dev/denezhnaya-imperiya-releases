//! Транспорт города (`client/Traffic.lua`): машины на улицах и магистралях, поезд на эстакаде,
//! грузовой самолёт, грузовики с товаром игрока. Рейс, который он ведёт сам, — `person/drive.rs`.
//! Это показ: сроки и цены перевозок считает экономика.
//!
//! Едут по настоящему времени, как в исходной игре: на скорости ×8 не быстрее. На паузе машины
//! освобождают перекрёстки и стоят, поезд тоже, самолёт долетает. Вдали легковые рисуются
//! упрощённой моделью, а когда камера высоко и людей нет, уступать некому.

mod demo;
pub mod kits;
pub mod road;
#[cfg(test)]
mod tests;

use crate::widgets::said;
use di_lang::{Phrase, num, phrase};
use std::collections::HashMap;

use bevy::{
    camera::{primitives::Aabb, visibility::VisibilityRange},
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};
use di_core::{Carrier, CityId, Country, Game, clock::Speed};
use di_game::lobby::Quality;

use crate::{
    city::{
        GameCountry,
        catalog::Rgb,
        simulation::Current,
        stream::{ActiveCity, CityStage},
        surface::CityMaterials,
    },
    map::labels::MapLabel,
    person::{
        PersonSystems, Shapes, Walker,
        collide::{self, Obb},
        shapes::Kit,
    },
};
use kits::{Piece, TRAIN};
use road::{Blocker, Kind, Roads, SCALE, Shape};

/// Полоса перед грузовиком игрока, с которой люди уходят: вперёд, назад и вбок от кузова.
const PATH: (f32, f32, f32) = (14.0, 3.0, 0.9);

/// Самый долгий шаг: после подвисания машины не прыгают.
const LONG: f32 = 0.1;
/// Грузов игрока на дорогах города не больше (`syncShipments`).
const SHIPS: usize = 6;
const SHIP_PACE: f32 = 34.0;
/// Подпись груза: цвет, высота над дорогой, видимость, стады.
const LABEL: Rgb = [255, 220, 90];
const LABEL_UP: f32 = 12.0 * SCALE;
const LABEL_FAR: f32 = 700.0;
const LABEL_LINE: f32 = 3.0;
const TRAIN_SPEED: f32 = 55.0;
const TRAIN_POWER: f32 = 9.0;
/// Пролёт самолёта, с.
const FLIGHT: f32 = 28.0;

pub struct TrafficPlugin;

impl Plugin for TrafficPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(demo::DemoPlugin)
            .init_resource::<Traffic>()
            .add_systems(OnEnter(CityStage::Loading), clear)
            .add_systems(
                Update,
                (open, ships, drive_on, show, travel, obstacles)
                    .chain()
                    .in_set(TrafficSystems)
                    .after(PersonSystems)
                    .run_if(in_state(CityStage::Ready))
                    .run_if(resource_exists::<ActiveCity>),
            );
    }
}

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TrafficSystems;

/// Вид машины: одинаковые делят меши.
type Look = (Kind, u8, bool);
/// Меши вида: сам меш, границы, прозрачный ли, на каких расстояниях виден.
type Model = Vec<(Handle<Mesh>, Aabb, bool, Option<VisibilityRange>)>;

#[derive(Resource, Default)]
pub struct Traffic {
    roads: Option<Roads>,
    task: Option<Task<Roads>>,
    /// Что стоит на дорогах сейчас: формы машин и высота их кузова.
    shapes: Vec<(Shape, f32)>,
    /// Прохожие на улицах; их сообщает `crowd`.
    pub people: Vec<Blocker>,
    /// Работники на участках: их объезжает только грузовик игрока.
    pub workers: Vec<Blocker>,
    /// Грузовик игрока.
    pub truck: Option<Shape>,
    bodies: HashMap<u32, Entity>,
    labels: HashMap<u32, Entity>,
    models: HashMap<Look, Option<Model>>,
    tasks: Vec<(Look, Task<Vec<Piece>>)>,
    quality: Option<Quality>,
    /// До следующей сверки грузов, с.
    wait: f32,
}

impl Traffic {
    /// Машины на дорогах и их места: по ним звучат моторы.
    pub fn vehicles(&self) -> impl Iterator<Item = (&road::Vehicle, Vec2)> {
        let roads = self.roads.iter();
        roads.flat_map(|r| {
            let seen = r.vehicles.iter().filter(|v| !v.hidden);
            seen.map(|v| (v, r.shape(v).at))
        })
    }

    /// Занято ли место машинами: прохожие здесь не появляются.
    pub fn closed(&self, at: Vec2) -> bool {
        self.stops(Vec2::splat(f32::MAX), at)
    }

    /// Нельзя ли человеку шагнуть вперёд: перекрёсток занят или там машина.
    pub fn stops(&self, at: Vec2, ahead: Vec2) -> bool {
        let shut = self.roads.iter().flat_map(|r| &r.shut);
        shut.clone().any(|s| s.contains(ahead) && !s.contains(at))
            || self.shapes.iter().any(|(s, _)| s.near(ahead, 0.7))
            || self.aside(ahead).is_some() && self.aside(at).is_none()
    }

    /// Человек на пути грузовика игрока: в какую сторону отойти.
    pub fn aside(&self, at: Vec2) -> Option<Vec2> {
        let truck = self.truck?;
        let l = truck.local(at);
        let along = -truck.half.x - PATH.1..truck.half.x + PATH.0;
        (along.contains(&l.x) && l.y.abs() < truck.half.y + PATH.2)
            .then(|| truck.dir.perp() * if l.y < 0.0 { -1.0 } else { 1.0 })
    }
}

/// Поезд: место локомотива вдоль эстакады, скорость и направление.
#[derive(Component)]
pub struct Train {
    line: f32,
    half: f32,
    x: f32,
    pub speed: f32,
    dir: f32,
}

#[derive(Component)]
pub struct Plane {
    half: f32,
    time: f32,
}

/// Город сменился: сущности уходят с его корнем, готовые виды машин пригодятся в следующем.
fn clear(mut commands: Commands, mut traffic: ResMut<Traffic>) {
    for (_, label) in traffic.labels.drain() {
        commands.entity(label).despawn();
    }
    let traffic = &mut *traffic;
    (traffic.roads, traffic.task, traffic.truck) = (None, None, None);
    traffic.shapes.clear();
    traffic.people.clear();
    traffic.workers.clear();
    traffic.bodies.clear();
    traffic.wait = 0.0;
}

fn part(
    commands: &mut Commands,
    root: Entity,
    materials: &CityMaterials,
    model: &Model,
    at: Transform,
) -> Entity {
    let parent = commands
        .spawn((at, Visibility::default(), ChildOf(root)))
        .id();
    for (mesh, aabb, clear, range) in model {
        let material = if *clear {
            &materials.clear
        } else {
            &materials.opaque
        };
        let mut child = commands.spawn((
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            *aabb,
            ChildOf(parent),
        ));
        if let Some(range) = range {
            child.insert(range.clone());
        }
    }
    parent
}

fn upload(meshes: &mut Assets<Mesh>, pieces: Vec<Piece>) -> Model {
    let add = |p: Piece| {
        let edge = |at: Option<f32>, open: f32| match at {
            Some(at) => at - 20.0..at,
            None => open..open,
        };
        let range = (p.from.is_some() || p.to.is_some()).then(|| VisibilityRange {
            start_margin: edge(p.from, 0.0),
            end_margin: edge(p.to, f32::MAX),
            use_aabb: false,
        });
        (meshes.add(p.mesh), p.aabb, p.clear, range)
    };
    pieces.into_iter().map(add).collect()
}

/// Поставить в городе набор брусков.
pub fn spawn_kit(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &CityMaterials,
    root: Entity,
    kit: &Kit,
    scale: f32,
    at: Transform,
) -> Entity {
    let model = upload(meshes, kits::pieces(kit, scale));
    part(commands, root, materials, &model, at)
}

/// Город показан: дороги считаются в фоне, поезд и самолёт выезжают сразу.
fn open(
    mut commands: Commands,
    mut traffic: ResMut<Traffic>,
    active: Res<ActiveCity>,
    country: Res<GameCountry>,
    materials: Res<CityMaterials>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let traffic = &mut *traffic;
    let Some(plan) = &active.plan else { return };
    if traffic.quality != Some(active.quality()) {
        traffic.quality = Some(active.quality());
        traffic.models.clear();
        traffic.tasks.clear();
    }
    if traffic.roads.is_some() {
        return;
    }
    if let Some(task) = &mut traffic.task {
        if let Some(roads) = check_ready(task) {
            traffic.roads = Some(roads);
            traffic.task = None;
        }
        return;
    }
    let id = active.id;
    let (world, plan, library) = (country.0.clone(), plan.clone(), active.library.clone());
    let city = world.city(id);
    let (half, line) = (plan.half, city.highway() as f32);
    let has = |kind| city.hauliers.iter().any(|h| h.haulier.kind == kind);
    if has(Carrier::Train) {
        let x = -half + TRAIN.0 + 10.0;
        let at = Transform::from_xyz(x, 0.0, line);
        let kit = kits::train();
        let train = spawn_kit(
            &mut commands,
            &mut meshes,
            &materials,
            active.root,
            &kit,
            1.0,
            at,
        );
        commands.entity(train).insert(Train {
            line,
            half,
            x,
            speed: 0.0,
            dir: 1.0,
        });
    }
    if has(Carrier::Plane) {
        let at = flight(half, 0.0);
        let kit = kits::plane();
        let plane = spawn_kit(
            &mut commands,
            &mut meshes,
            &materials,
            active.root,
            &kit,
            1.0,
            at,
        );
        commands.entity(plane).insert(Plane { half, time: 0.0 });
    }
    traffic.task = Some(AsyncComputeTaskPool::get().spawn(async move {
        let routes = road::routes(&world, &library.catalog, id, &plan);
        let mut roads = Roads::new(routes, i64::from(id.0) + 1);
        roads.fill(plan.size);
        roads
    }));
}

/// Рейсы игрока через этот город: номер, машина, подпись.
pub fn cargo(country: &Country, game: &Game, city: CityId) -> Vec<(u32, Kind, Phrase)> {
    let ships = game.company().shipments.iter();
    ships
        .filter(|s| (s.from_city == city || s.to_city == city) && !s.driving)
        .take(SHIPS)
        .map(|s| {
            let kind = match s.kind {
                Carrier::Van => Kind::Van,
                Carrier::Truck | Carrier::Plane => Kind::Truck,
                Carrier::Semi | Carrier::Train => Kind::Semi,
            };
            let (arrow, other) = if s.from_city == city {
                ("→", s.to_city)
            } else {
                ("←", s.from_city)
            };
            let (what, amount) = (s.product.def().name, s.lot.amount);
            let other = &country.city(other).name;
            let text = phrase!(
                "{what} ×{amount} {arrow} {other}",
                what,
                amount = num(amount, 0),
                arrow,
                other
            );
            (s.id, kind, text)
        })
        .collect()
}

/// Раз в секунду сверить грузовики на дорогах с грузами в пути.
fn ships(
    mut commands: Commands,
    mut traffic: ResMut<Traffic>,
    current: Res<Current>,
    country: Res<GameCountry>,
    active: Res<ActiveCity>,
    time: Res<Time<Real>>,
) {
    traffic.wait -= time.delta_secs();
    if traffic.wait > 0.0 {
        return;
    }
    traffic.wait = 1.0;
    let traffic = &mut *traffic;
    let (Some(roads), Some(snapshot)) = (&mut traffic.roads, &current.0) else {
        return;
    };
    let cargo = cargo(&country.0, &snapshot.game, active.id);
    for v in &mut roads.vehicles {
        v.leaving |= v.ship.is_some_and(|id| cargo.iter().all(|c| c.0 != id));
    }
    for (id, kind, text) in cargo {
        if roads.vehicles.iter().any(|v| v.ship == Some(id)) {
            continue;
        }
        roads.add(kind, SHIP_PACE, Some(id), false);
        let Some(v) = roads.vehicles.last().filter(|v| v.ship == Some(id)) else {
            return;
        };
        let mut label = MapLabel::new(Vec3::ZERO, 0.0, LABEL);
        label.always = true;
        let label = commands
            .spawn((
                said(text),
                label,
                BackgroundColor(Color::srgba_u8(20, 24, 32, 191)),
            ))
            .id();
        traffic.labels.insert(v.id, label);
    }
}

fn drive_on(
    mut traffic: ResMut<Traffic>,
    current: Res<Current>,
    walker: Option<Res<Walker>>,
    camera: Single<&Transform, With<Camera3d>>,
    time: Res<Time<Real>>,
) {
    let traffic = &mut *traffic;
    let Some(roads) = &mut traffic.roads else {
        return;
    };
    let paused = current
        .0
        .as_ref()
        .is_some_and(|s| s.pace.effective == Speed::Paused);
    let mut close = Vec::new();
    let on_foot = |w: &&Res<Walker>| w.placed() && w.inside.is_none() && w.body.pos.y < 5.0;
    if let Some(truck) = &traffic.truck {
        // кузов — три круга
        for k in [-1.0, 0.0, 1.0] {
            close.push(Blocker {
                at: truck.at + truck.dir * k * (truck.half.x - truck.half.y),
                radius: truck.half.y,
                waits: false,
            });
        }
    } else if let Some(w) = walker.as_ref().filter(on_foot) {
        close.push(Blocker {
            at: Vec2::new(w.body.pos.x, w.body.pos.z),
            radius: collide::RADIUS,
            waits: false,
        });
    }
    let eye = camera.translation;
    roads.step(
        time.delta_secs().min(LONG),
        paused,
        &traffic.people,
        &close,
        Vec2::new(eye.x, eye.z),
    );
    let seen = roads.vehicles.iter().filter(|v| !v.hidden);
    traffic.shapes.clear();
    traffic
        .shapes
        .extend(seen.map(|v| (roads.shape(v), kits::height(v.kind))));
}

/// Поставить машины на места; вид новой собирается в фоне.
#[allow(clippy::too_many_arguments)]
fn show(
    mut commands: Commands,
    mut traffic: ResMut<Traffic>,
    active: Res<ActiveCity>,
    materials: Res<CityMaterials>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut places: Query<&mut Transform, Without<Camera3d>>,
    mut labels: Query<&mut MapLabel>,
    camera: Single<&Transform, With<Camera3d>>,
) {
    let traffic = &mut *traffic;
    let Some(roads) = &traffic.roads else { return };
    // по одному виду за кадр: видеокарта не ждёт
    if let Some(i) = traffic.tasks.iter().position(|(_, t)| t.is_finished()) {
        let (look, mut task) = traffic.tasks.swap_remove(i);
        let pieces = check_ready(&mut task).unwrap_or_default();
        let model = upload(&mut meshes, pieces);
        traffic.models.insert(look, Some(model));
    }
    let gone = |id: &u32| roads.vehicles.iter().all(|v| v.id != *id);
    for map in [&mut traffic.bodies, &mut traffic.labels] {
        map.retain(|id, &mut entity| {
            let gone = gone(id);
            if gone {
                commands.entity(entity).despawn();
            }
            !gone
        });
    }
    let quality = active.quality();
    let colors = active.library.catalog.car_colors.len().max(1);
    for v in &roads.vehicles {
        let own = v.ship.is_some();
        let paint = if own { 0 } else { v.paint % colors as u8 };
        let look = (v.kind, paint, own);
        let shape = roads.shape(v);
        let ground = if roads.highway(v) { 0.1 } else { 0.0 };
        let at = Transform {
            translation: Vec3::new(shape.at.x, ground, shape.at.y),
            rotation: Quat::from_rotation_y((-shape.dir.x).atan2(-shape.dir.y)),
            scale: Vec3::splat(if v.hidden {
                0.0
            } else {
                v.grow.clamp(0.0, 1.0)
            }),
        };
        if let Some(&label) = traffic.labels.get(&v.id)
            && let Ok(mut label) = labels.get_mut(label)
        {
            label.at = at.translation + Vec3::Y * (LABEL_UP + kits::height(v.kind) * 0.5);
            let near = label.at.distance(camera.translation) < LABEL_FAR && !v.hidden;
            label.line = if near { LABEL_LINE } else { 0.0 };
        }
        if let Some(&body) = traffic.bodies.get(&v.id) {
            if let Ok(mut place) = places.get_mut(body) {
                place.set_if_neq(at);
            }
            continue;
        }
        match traffic.models.get(&look) {
            Some(Some(model)) => {
                let body = part(&mut commands, active.root, &materials, model, at);
                traffic.bodies.insert(v.id, body);
            }
            Some(None) => {}
            None => {
                let library = active.library.clone();
                let task = AsyncComputeTaskPool::get()
                    .spawn(async move { kits::vehicle(&library, quality, look.0, look.1, look.2) });
                traffic.tasks.push((look, task));
                traffic.models.insert(look, None);
            }
        }
    }
}

/// Самолёт в доле пролёта `k`: через весь город по диагонали (`Traffic.lua`).
fn flight(half: f32, k: f32) -> Transform {
    let from = Vec3::new(-half - 600.0, 260.0, -half * 0.3);
    let to = Vec3::new(half + 600.0, 200.0, half * 0.4);
    let nose = Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2);
    let mut at = Transform::from_translation(from.lerp(to, k)).looking_at(to * 2.0 - from, Vec3::Y);
    at.rotation *= nose;
    at
}

fn travel(
    current: Res<Current>,
    time: Res<Time<Real>>,
    mut trains: Query<(&mut Train, &mut Transform), Without<Plane>>,
    mut planes: Query<(&mut Plane, &mut Transform), Without<Train>>,
) {
    let paused = current
        .0
        .as_ref()
        .is_some_and(|s| s.pace.effective == Speed::Paused);
    let dt = time.delta_secs().min(LONG);
    for (mut train, mut at) in &mut trains {
        train.step(dt, paused);
        let place = Vec3::new(train.x, 0.0, train.line);
        if at.translation != place {
            at.translation = place;
        }
    }
    for (mut plane, mut at) in &mut planes {
        // новый пролёт на паузе не начинается
        if paused && plane.time == 0.0 {
            continue;
        }
        plane.time += dt;
        if plane.time >= FLIGHT {
            plane.time = 0.0;
        }
        *at = flight(plane.half, plane.time / FLIGHT);
    }
}

impl Train {
    /// Челнок: у края эстакады тормозит и идёт обратно хвостом вперёд, вагоны не перескакивают.
    fn step(&mut self, dt: f32, paused: bool) {
        let (low, high) = (-self.half + TRAIN.0 + 10.0, self.half - TRAIN.1 - 10.0);
        let left = if self.dir > 0.0 {
            high - self.x
        } else {
            self.x - low
        };
        if left < 0.5 {
            self.dir = -self.dir;
            self.speed = 0.0;
            return;
        }
        let braking = (2.0 * TRAIN_POWER * left).sqrt().max(1.0);
        let want = if paused {
            0.0
        } else {
            TRAIN_SPEED.min(braking)
        };
        let change = (want - self.speed).clamp(-TRAIN_POWER * 1.5 * dt, TRAIN_POWER * dt);
        self.speed += change;
        self.x = (self.x + self.dir * self.speed * dt).clamp(low, high);
    }
}

/// Машины рядом с персонажем — препятствия, как и оборудование на участках.
fn obstacles(traffic: Res<Traffic>, walker: Option<Res<Walker>>, mut shapes: ResMut<Shapes>) {
    let shapes = &mut *shapes;
    shapes.street.clone_from(&shapes.props);
    let Some(walker) = walker.filter(|w| w.placed() && w.inside.is_none()) else {
        return;
    };
    let me = Vec2::new(walker.body.pos.x, walker.body.pos.z);
    let near = traffic.shapes.iter().filter(|(s, _)| s.near(me, 60.0));
    shapes.street.extend(near.map(|(s, height)| {
        let half = Vec3::new(s.half.y, height / 2.0, s.half.x);
        let center = Vec3::new(s.at.x, height / 2.0, s.at.y);
        Obb::new(center, half, (-s.dir.x).atan2(-s.dir.y))
    }));
}
