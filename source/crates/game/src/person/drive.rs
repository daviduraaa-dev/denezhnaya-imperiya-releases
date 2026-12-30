//! «Повезти самому» (`server/Drive.lua`): грузовик с товаром появляется на дороге рядом с персонажем,
//! жёлтый луч отмечает получателя. Довёз — премия, вышло время или передумал — груз едет обычным
//! рейсом. Кому и сколько платить, решает `core`; здесь руль, столкновения и вид.

use bevy::prelude::*;
use di_core::{
    Command,
    config::{DRIVE_ARRIVE, DRIVE_LIMIT},
};
use di_lang::{num, tr};

use super::{Shapes, Toast, Walker, Walking, collide::Surroundings, send_place};
use crate::{
    city::{
        GameCountry,
        plan::CityPlan,
        simulation::{Current, Session},
        stream::ActiveCity,
        surface::CityMaterials,
    },
    map::MapView,
    traffic::{
        Traffic, kits,
        road::{Blocker, Shape},
        spawn_kit,
    },
};

/// Скорость вперёд и назад, стадов/с; поворот, рад/с; разгон и торможение (`Drive.lua`).
const SPEED: f32 = 75.0;
const REVERSE: f32 = 25.0;
const TURN: f32 = 1.6;
const SPEED_UP: f32 = 30.0;
const BRAKE: f32 = 60.0;
/// Как припаркованные машины: в полный размер мимо них не проехать.
pub const SCALE: f32 = 0.6;
/// На такую высоту грузовик заезжает (бордюр) и такой он высоты.
const CLIMB: f32 = 1.3;
const TALL: f32 = 5.0;
/// Как далеко перед персонажем появляется грузовик.
const AHEAD: f32 = 14.0;
/// Не чаще этого спрашивать, доставлен ли груз, с.
const ASK: f32 = 1.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Truck {
    pub pos: Vec3,
    pub yaw: f32,
    pub speed: f32,
}

#[derive(Resource, Default)]
pub struct Ride {
    ship: Option<u32>,
    pub truck: Option<Truck>,
    /// Середина участка получателя.
    pub dest: Vec2,
    /// Сколько уже едет, с.
    time: f32,
    asked: f32,
    shown: Option<[Entity; 2]>,
}

impl Ride {
    /// Город выгружается: сущности уходят с его корнем, поездка и её время остаются.
    pub fn forget_city(&mut self) {
        self.truck = None;
        self.shown = None;
    }

    /// Подсказка внизу экрана, пока едем.
    pub fn prompt(&self) -> Option<String> {
        let truck = self.truck?;
        let far = Vec2::new(truck.pos.x, truck.pos.z).distance(self.dest);
        let left = (DRIVE_LIMIT as f32 - self.time).max(0.0) as u32;
        Some(tr!(
            "WASD — руль · до получателя {distance} · осталось {minutes}:{seconds} · X — отказаться",
            distance = num(far, 0),
            minutes = left / 60,
            seconds = format!("{:02}", left % 60)
        ))
    }
}

fn forward(yaw: f32) -> Vec2 {
    Vec2::new(-yaw.sin(), -yaw.cos())
}

impl Truck {
    fn half() -> Vec2 {
        kits::DRIVEN * SCALE
    }

    pub fn shape(&self) -> Shape {
        Shape {
            at: Vec2::new(self.pos.x, self.pos.z),
            dir: forward(self.yaw),
            half: Self::half(),
        }
    }

    /// Не задевает ли что-нибудь кузов: он проверяется пятью кругами.
    pub fn fits(&self, world: &Surroundings) -> bool {
        let half = Self::half();
        let dir = forward(self.yaw);
        let limit = world.terrain.limit;
        (-2..=2).all(|i| {
            let p = Vec2::new(self.pos.x, self.pos.z) + dir * (half.x - half.y) * i as f32 / 2.0;
            p.abs().max_element() < limit
                && !world.floor(Vec3::new(p.x, self.pos.y, p.y)).1
                && world
                    .spans(p, half.y)
                    .iter()
                    .all(|&(bottom, top)| top <= self.pos.y + CLIMB || bottom >= self.pos.y + TALL)
        })
    }

    /// Проехать: газ и руль от −1 до 1.
    /// Перед людьми стоит: наехать нельзя, отъехать от того, кто уже вплотную, можно.
    pub fn step(
        &mut self,
        world: &Surroundings,
        people: &[Blocker],
        throttle: f32,
        steer: f32,
        dt: f32,
    ) {
        let start = self.shape();
        let hits = |t: &Self| {
            let now = t.shape();
            let new = |p: &Blocker| now.near(p.at, p.radius) && !start.near(p.at, p.radius);
            people.iter().any(new)
        };
        let steps = (dt * 120.0).ceil().clamp(1.0, 12.0);
        let dt = dt.min(0.1) / steps;
        for _ in 0..steps as u32 {
            let target = throttle * if throttle >= 0.0 { SPEED } else { REVERSE };
            self.speed += (target - self.speed).clamp(-BRAKE * dt, SPEED_UP * dt);
            let back = if self.speed < 0.0 { -1.0 } else { 1.0 };
            let turn = -steer * TURN * (self.speed.abs() / 20.0).min(1.0) * back;
            let free = self.fits(world);
            let mut next = *self;
            next.yaw += turn * dt;
            let path = forward(next.yaw) * self.speed * dt;
            next.pos += Vec3::new(path.x, 0.0, path.y);
            let floor = world.floor(next.pos).0;
            next.pos.y += (floor - next.pos.y) * (dt * 14.0).min(1.0);
            // если машина уже касается чего-то, ей дают отъехать
            if (next.fits(world) || !free) && !hits(&next) {
                *self = next;
                continue;
            }
            self.speed = 0.0;
        }
    }
}

/// Свободное место на ближайшей дороге, носом туда, куда смотрит персонаж.
pub fn spot(plan: &CityPlan, shapes: &Shapes, from: Vec3, facing: f32) -> Option<Truck> {
    let step = plan.half * 2.0 / plan.size as f32;
    let look = forward(facing);
    let want = Vec2::new(from.x, from.z) + look * AHEAD;
    let line = |v: f32| {
        let i = ((v + plan.half) / step)
            .round()
            .clamp(1.0, plan.size as f32 - 1.0);
        i * step - plan.half
    };
    let mut places = Vec::new();
    for dir in [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y] {
        for k in -20..=20 {
            let along = k as f32 * 6.0;
            let middle = if dir.x != 0.0 {
                Vec2::new(want.x + along, line(want.y))
            } else {
                Vec2::new(line(want.x), want.y + along)
            };
            let at = middle + dir.perp() * 2.05;
            let cost = at.distance(want) - look.dot(dir) * 10.0;
            places.push((cost, at, (-dir.x).atan2(-dir.y)));
        }
    }
    places.sort_by(|a, b| a.0.total_cmp(&b.0));
    places.into_iter().find_map(|(_, at, yaw)| {
        let pos = Vec3::new(at.x, 0.0, at.y);
        if !shapes.ready(plan, pos) {
            return None;
        }
        let world = shapes.around(plan, pos);
        let pos = pos.with_y(world.floor(pos).0);
        let truck = Truck {
            pos,
            yaw,
            speed: 0.0,
        };
        truck.fits(&world).then_some(truck)
    })
}

/// Поездка: от появления грузовика до ответа экономики.
#[allow(clippy::too_many_arguments)]
pub(super) fn ride(
    mut commands: Commands,
    mut ride: ResMut<Ride>,
    mut walker: ResMut<Walker>,
    mut traffic: ResMut<Traffic>,
    mut toast: ResMut<Toast>,
    mut map: ResMut<MapView>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut places: Query<&mut Transform, Without<Camera3d>>,
    (active, country, current): (Res<ActiveCity>, Res<GameCountry>, Res<Current>),
    (shapes, materials, session): (Res<Shapes>, Res<CityMaterials>, Res<Session>),
    (walking, keys, time): (Res<Walking>, Res<ButtonInput<KeyCode>>, Res<Time<Real>>),
) {
    let (Some(plan), Some(snapshot)) = (&active.plan, &current.0) else {
        return;
    };
    let ride = &mut *ride;
    let walker = &mut *walker;
    let game = &snapshot.game;
    let driven = game.driven();
    if driven.map(|s| s.id) != ride.ship {
        ride.ship = driven.map(|s| s.id);
        (ride.time, ride.asked, ride.truck) = (0.0, 0.0, None);
    }
    let here = driven.filter(|_| walker.city == Some(active.id) && walker.inside.is_none());
    let Some(ship) = here.filter(|s| s.to_city == active.id) else {
        ride.truck = None;
        traffic.truck = None;
        for entity in ride.shown.take().into_iter().flatten() {
            commands.entity(entity).despawn();
        }
        return;
    };
    let dt = time.delta_secs();
    let now = time.elapsed_secs();
    ride.time += dt;
    let receiver = game.company().building(ship.to.building);
    if let Some(b) = receiver {
        let (x, z) = country.0.city(active.id).plot_center(b.plot);
        ride.dest = Vec2::new(x as f32, z as f32);
    }
    let Some(mut truck) = ride.truck else {
        for old in ride.shown.take().into_iter().flatten() {
            commands.entity(old).despawn();
        }
        ride.truck = spot(plan, &shapes, walker.body.pos, walker.facing);
        if let Some(truck) = ride.truck {
            walker.yaw = truck.yaw;
            // за руль — прямо с карты, где нажали «Повезти самому»
            if map.active {
                map.request_toggle = true;
            }
            let mut spawn = |kit, scale, at| {
                let at = Transform::from_translation(at);
                spawn_kit(
                    &mut commands,
                    &mut meshes,
                    &materials,
                    active.root,
                    kit,
                    scale,
                    at,
                )
            };
            let dest = Vec3::new(ride.dest.x, 0.0, ride.dest.y);
            ride.shown = Some([
                spawn(&kits::driven(), SCALE, truck.pos),
                spawn(&kits::beacon(), 1.0, dest),
            ]);
        }
        return;
    };
    let (mut throttle, mut steer) = (0.0, 0.0);
    if walking.0 {
        if let Some(target) = walker.script.and_then(|s| s.target) {
            let to = Vec2::new(target.x - truck.pos.x, target.z - truck.pos.z);
            let dir = forward(truck.yaw);
            let side = dir.perp().dot(to.normalize_or_zero());
            steer = if dir.dot(to) < 0.0 {
                side.signum()
            } else {
                (side * 4.0).clamp(-1.0, 1.0)
            };
            let calm = 0.45 - 0.25 * steer.abs();
            throttle = if to.length() > 3.0 { calm } else { 0.0 };
        } else if walker.script.is_none() {
            let axis = |plus, minus| {
                f32::from(u8::from(keys.pressed(plus))) - f32::from(u8::from(keys.pressed(minus)))
            };
            throttle = axis(KeyCode::KeyW, KeyCode::KeyS);
            steer = axis(KeyCode::KeyD, KeyCode::KeyA);
            if keys.just_pressed(KeyCode::KeyX) {
                session.send(Command::StopDrive);
                toast.wait(now);
            }
        }
    }
    let world = shapes.around(plan, truck.pos);
    if shapes.ready(plan, truck.pos) {
        let at = Vec2::new(truck.pos.x, truck.pos.z);
        let close = traffic.people.iter().chain(&traffic.workers);
        let close: Vec<_> = close
            .filter(|p| p.at.distance(at) < 30.0)
            .copied()
            .collect();
        truck.step(&world, &close, throttle, steer, dt);
    }
    ride.truck = Some(truck);
    traffic.truck = Some(truck.shape());
    if let Some(mut at) = ride.shown.and_then(|s| places.get_mut(s[0]).ok()) {
        let place =
            Transform::from_translation(truck.pos).with_rotation(Quat::from_rotation_y(truck.yaw));
        at.set_if_neq(place);
    }
    let body = &mut walker.body;
    (body.pos, body.vel) = (truck.pos, Vec3::ZERO);
    (body.grounded, body.swimming) = (true, false);
    (walker.facing, walker.moving) = (truck.yaw, 0.0);

    let far = Vec2::new(truck.pos.x, truck.pos.z).distance(ride.dest);
    let arrived = far < DRIVE_ARRIVE as f32 - 2.0;
    let over = ride.time > DRIVE_LIMIT as f32 + 1.0 || receiver.is_none();
    if (arrived || over) && now - ride.asked > ASK {
        ride.asked = now;
        // экономика проверяет расстояние по своей точке персонажа
        send_place(walker, &session, active.id, now);
        session.send(Command::FinishDrive(ship.id));
        toast.wait(now);
    }
}
