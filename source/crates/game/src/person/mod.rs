//! Персонаж: ходьба, прыжок, камера от третьего лица, столкновения, вход в свои здания, рабочие места
//! и ручная работа (`client/CharacterPanel.lua`, `client/Interior.lua`, `client/MiniGame.lua`,
//! `shared/Interiors.lua`, `server/Rooms.lua`, `server/Equipment.lua`).
//!
//! Экономике персонаж только отправляет команды через [`Session::send`] (`Teleport`, `Enter`,
//! `AtStation`, `Work`, `Train`) и читает [`Current`]. Где персонаж — решает `core`: на улице его точка
//! время от времени отправляется туда же, где он стоит, а телепорт с карты или вход в здание переносят
//! его сюда.
//!
//! WASD — идти, Пробел — прыжок, правая кнопка мыши — повернуть камеру, колесо — приблизить,
//! E — действие (войти, работать, выйти), C — персонаж, Esc — закрыть.

pub mod collide;
mod demo;
pub mod drive;
pub mod equipment;
pub mod minigame;
pub mod room;
pub(crate) mod scene;
pub mod shapes;
pub mod sheet;
#[cfg(test)]
mod tests;
mod theme;
pub mod ui;

use std::collections::{HashMap, VecDeque};
use std::f32::consts::{PI, TAU};
use std::sync::{Arc, Weak};

use bevy::{
    camera_controller::free_camera::FreeCameraState,
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollPixelsPerLine},
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};
use di_core::{
    BuildingId, CityId, Command, PlotId, UnitRef, command::Location, config::WORK_ENERGY,
    country::LOT,
};
use di_lang::{Key, Phrase, num, tr};

use crate::city::{
    GameCountry, HiddenLot,
    chunk::Overrides,
    plan::CityPlan,
    simulation::{ActionReply, Current, Session},
    stream::{ActiveCity, CityStage},
};
use crate::map::MapView;
use crate::sound::Cue;
use collide::{Body, CellShape, Obb, Surroundings, Terrain};
use minigame::{Input, MiniGame};
use room::RoomKind;

/// Сколько клеток города вокруг персонажа держать готовыми к столкновениям.
const REACH: i32 = 2;
/// Не чаще этого точка персонажа уходит в экономику, с; и только если он отошёл дальше [`SYNC_MOVE`].
const SYNC_EVERY: f32 = 1.0;
const SYNC_MOVE: f32 = 6.0;
/// Подсказка «Войти» — ближе этого к середине своего участка (`prompt(body, "Войти", …, 40)`).
const ENTER_REACH: f32 = 40.0;
/// Камера: как у Roblox, расстояние меняется колесом.
const ZOOM: (f32, f32, f32) = (6.0, 18.0, 120.0);
/// Поворот камеры: радиан на точку экрана.
const TURN: f32 = 0.005;

pub struct PersonPlugin;

impl Plugin for PersonPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Walker>()
            .init_resource::<Walking>()
            .init_resource::<Shapes>()
            .init_resource::<Work>()
            .init_resource::<Toast>()
            .init_resource::<drive::Ride>()
            .add_plugins((scene::ScenePlugin, ui::UiPlugin, demo::DemoPlugin));
        // проверочные полёты камеры ведут камеру сами: персонаж им не мешает
        if camera_checks() {
            return;
        }
        app.add_systems(
            Update,
            (
                follow_location,
                shapes.run_if(resource_exists::<ActiveCity>),
                walk,
                drive::ride,
                camera,
                greet,
                interact,
                sync_street,
                play,
                toasts,
            )
                .chain()
                .in_set(PersonSystems)
                .after(crate::map::MapSystems)
                .run_if(in_state(CityStage::Ready))
                .run_if(resource_exists::<Session>),
        )
        .configure_sets(
            Update,
            PersonSystems
                .run_if(not(resource_exists::<di_game::lobby::Lobby>))
                .run_if(not(resource_exists::<demo::Gallery>)),
        )
        .add_systems(OnEnter(CityStage::Loading), forget_city);
    }
}

/// Запуски, где камерой управляет проверка (`bench.rs`, `--view`, `--screenshot`).
fn camera_checks() -> bool {
    const CHECKS: [&str; 8] = [
        "--bench",
        "--bench-map",
        "--tour",
        "--view",
        "--screenshot",
        "--sample-buildings",
        "--demo-toon",
        "--demo-crowd",
    ];
    std::env::args().any(|a| CHECKS.contains(&a.as_str()))
}

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PersonSystems;

/// Персонаж управляет камерой (на улице или в здании, карта закрыта).
#[derive(Resource, Default, Debug, PartialEq)]
pub struct Walking(pub bool);

/// Здание, в котором персонаж.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Inside {
    pub building: BuildingId,
    pub plot: PlotId,
    pub kind: RoomKind,
    /// Центр пола комнаты в координатах города.
    pub origin: Vec3,
}

impl Inside {
    /// Точка в стенах этой комнаты.
    pub fn holds(&self, at: Vec3) -> bool {
        let dims = self.kind.dims();
        let from = (at - self.origin).abs();
        from.x <= dims.w / 2.0 && from.z <= dims.d / 2.0
    }
}

#[derive(Resource, Debug)]
pub struct Walker {
    pub body: Body,
    /// Куда смотрит персонаж.
    pub facing: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    /// Персонаж поставлен в этом городе.
    pub city: Option<CityId>,
    pub inside: Option<Inside>,
    /// Где по снимку был персонаж в прошлый раз.
    seen: Option<Location>,
    /// Точки, отправленные в экономику и ещё не подтверждённые снимком.
    sent: VecDeque<Location>,
    last_sync: (f32, Vec3),
    /// Прошлое движение для анимации шага.
    pub stride: f32,
    pub moving: f32,
    /// Ввод, заданный сценарием проверки вместо клавиш.
    pub script: Option<Script>,
}

/// Управление из сценарной проверки.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Script {
    /// Идти к точке (координаты города).
    pub target: Option<Vec3>,
    pub jump: bool,
    pub act: bool,
}

impl Default for Walker {
    fn default() -> Self {
        Self {
            body: Body::default(),
            facing: 0.0,
            yaw: 0.0,
            pitch: -0.35,
            zoom: ZOOM.1,
            city: None,
            inside: None,
            seen: None,
            sent: VecDeque::new(),
            last_sync: (0.0, Vec3::ZERO),
            stride: 0.0,
            moving: 0.0,
            script: None,
        }
    }
}

impl Walker {
    pub fn placed(&self) -> bool {
        self.city.is_some()
    }
}

/// Формы клеток города для столкновений вокруг персонажа.
#[derive(Resource, Default)]
pub struct Shapes {
    terrain: Terrain,
    cells: HashMap<usize, Arc<CellShape>>,
    tasks: HashMap<usize, Task<CellShape>>,
    source: Option<(Weak<CityPlan>, Weak<Overrides>)>,
    overrides: Option<Arc<Overrides>>,
    /// Коробки комнаты, в которой персонаж.
    pub room: Vec<Obb>,
    /// Оборудование работников на участках (`crowd/work.rs`).
    pub props: Vec<Obb>,
    /// Оно же и машины рядом с персонажем (`traffic`).
    pub street: Vec<Obb>,
}

impl Shapes {
    /// Готова ли клетка под точкой.
    fn ready(&self, plan: &CityPlan, at: Vec3) -> bool {
        cell_of(plan, at).is_none_or(|i| self.cells.contains_key(&i))
    }

    pub fn around<'a>(&'a self, plan: &CityPlan, at: Vec3) -> Surroundings<'a> {
        let mut shapes = Vec::new();
        if let Some((col, row)) = cell_xy(plan, at) {
            for dz in -1..=1 {
                for dx in -1..=1 {
                    let (c, r) = (col + dx, row + dz);
                    if c < 0 || r < 0 || c >= plan.size as i32 || r >= plan.size as i32 {
                        continue;
                    }
                    if let Some(s) = self.cells.get(&((r * plan.size as i32 + c) as usize)) {
                        shapes.push(s.as_ref());
                    }
                }
            }
        }
        Surroundings {
            terrain: &self.terrain,
            shapes,
            extra: if self.room.is_empty() {
                &self.street
            } else {
                &self.room
            },
        }
    }
}

fn cell_xy(plan: &CityPlan, at: Vec3) -> Option<(i32, i32)> {
    let step = plan.half * 2.0 / plan.size as f32;
    let col = ((at.x + plan.half) / step).floor() as i32;
    let row = ((at.z + plan.half) / step).floor() as i32;
    let inside = 0..plan.size as i32;
    (inside.contains(&col) && inside.contains(&row)).then_some((col, row))
}

fn cell_of(plan: &CityPlan, at: Vec3) -> Option<usize> {
    cell_xy(plan, at).map(|(c, r)| (r * plan.size as i32 + c) as usize)
}

/// Дом, мимо которого идёт персонаж, здоровается.
fn greet(
    walker: Res<Walker>,
    walking: Res<Walking>,
    active: Res<ActiveCity>,
    country: Res<GameCountry>,
    mut last: Local<Option<usize>>,
    mut pokes: MessageWriter<crate::city::life::Poke>,
) {
    let plan = active
        .plan
        .as_ref()
        .filter(|_| walking.0 && walker.inside.is_none());
    let cell = plan.and_then(|plan| cell_of(plan, walker.body.pos));
    if cell == *last {
        return;
    }
    *last = cell;
    if let Some(cell) = cell {
        let first = country.0.city(active.id).first_plot.0;
        pokes.write(crate::city::life::Poke {
            plot: di_core::PlotId(first + cell as u32),
            event: crate::city::life::Event::Greet,
        });
    }
}

/// Ручная работа: какой отдел и мини-игра; ответ на свою команду ждём для подсказки.
#[derive(Resource, Default)]
pub struct Work {
    pub at: Option<UnitRef>,
    pub game: Option<MiniGame>,
    /// Последний отдел, у которого отметились (`AtStation`).
    station: Option<UnitRef>,
    /// Место отдела, у которого персонаж стоит сейчас, даже пустое.
    pub here: Option<UnitRef>,
    pub seed: u64,
}

/// Сообщение игроку внизу экрана: подсказка действия и ответ экономики.
#[derive(Resource, Default, Debug)]
pub struct Toast {
    /// «E — войти» и подобное.
    pub prompt: Option<String>,
    pub message: Option<(Phrase, bool)>,
    message_left: f32,
    /// Ждём ответа на свою команду до этого времени.
    awaiting: f32,
}

impl Toast {
    fn wait(&mut self, now: f32) {
        self.awaiting = now + 3.0;
    }
}

/// Город сменился: формы и место персонажа — заново.
fn forget_city(
    mut walker: ResMut<Walker>,
    mut shapes: ResMut<Shapes>,
    mut ride: ResMut<drive::Ride>,
) {
    ride.forget_city();
    walker.city = None;
    walker.seen = None;
    walker.sent.clear();
    *shapes = Shapes::default();
}

/// Где персонаж по снимку. Новое место, которого персонаж сам не отправлял (телепорт с карты,
/// вход в здание, загрузка партии), переносит его туда.
#[allow(clippy::too_many_arguments)]
fn follow_location(
    mut walker: ResMut<Walker>,
    current: Res<Current>,
    country: Res<GameCountry>,
    active: Res<ActiveCity>,
    mut shapes: ResMut<Shapes>,
    mut work: ResMut<Work>,
) {
    let Some(snapshot) = &current.0 else { return };
    let Some(plan) = active.plan.clone() else {
        return;
    };
    let game = &snapshot.game;
    let location = game.location;
    let city = match location {
        Location::Street { city, .. } => Some(city),
        Location::Inside { building, .. } => game
            .company()
            .building(building)
            .and_then(|b| country.0.city_of(b.plot)),
    };
    // персонаж в другом городе: этот город только смотрят
    if city != Some(active.id) {
        walker.city = None;
        return;
    }
    let own = walker.sent.iter().position(|l| *l == location);
    if let Some(i) = own {
        walker.sent.drain(..=i);
        walker.seen = Some(location);
        return;
    }
    let same_room = |a: Option<Location>, b: Location| match (a, b) {
        (Some(Location::Inside { building: x, .. }), Location::Inside { building: y, .. }) => {
            x == y
        }
        (a, b) => a == Some(b),
    };
    if walker.city == Some(active.id) && same_room(walker.seen, location) {
        walker.seen = Some(location);
        return;
    }
    walker.seen = Some(location);
    walker.sent.clear();
    let walker = &mut *walker;
    let body = &mut walker.body;
    body.vel = Vec3::ZERO;
    work.game = None;
    work.at = None;
    work.station = None;
    match location {
        Location::Street { x, z, .. } => {
            let at = if x == 0.0 && z == 0.0 {
                // начало партии: на перекрёстке, где Roblox ставил персонажа
                plan.start
            } else {
                Vec3::new(x as f32, 0.0, z as f32)
            };
            body.pos = at.with_y(3.0);
            body.grounded = false;
            walker.inside = None;
            shapes.room.clear();
        }
        Location::Inside { building, .. } => {
            let Some(b) = game.company().building(building) else {
                return;
            };
            let (px, pz) = country.0.city(active.id).plot_center(b.plot);
            let kind = RoomKind::of(b.kind);
            let origin = Vec3::new(px as f32, room::FLOOR, pz as f32);
            walker.inside = Some(Inside {
                building,
                plot: b.plot,
                kind,
                origin,
            });
            body.pos = origin + room::entry(kind);
            body.grounded = true;
            walker.facing = PI;
            walker.yaw = 0.0;
        }
    }
    walker.city = Some(active.id);
    walker.last_sync = (0.0, walker.body.pos);
}

/// Готовить формы клеток вокруг персонажа в фоне; изменившиеся участки пересчитать.
fn shapes(mut shapes: ResMut<Shapes>, active: Res<ActiveCity>, walker: Res<Walker>) {
    let Some(plan) = &active.plan else { return };
    let shapes = &mut *shapes;
    let same = shapes.source.as_ref().is_some_and(|(p, o)| {
        Weak::as_ptr(p) == Arc::as_ptr(plan) && Weak::as_ptr(o) == Arc::as_ptr(&active.overrides)
    });
    if !same {
        let same_plan = shapes
            .source
            .as_ref()
            .is_some_and(|(p, _)| Weak::as_ptr(p) == Arc::as_ptr(plan));
        if same_plan {
            // участки, где здания поменялись: форму заново
            let old = shapes.overrides.take().unwrap_or_default();
            let new = &active.overrides;
            let changed: Vec<usize> = old
                .keys()
                .chain(new.keys())
                .filter(|cell| old.get(cell) != new.get(cell))
                .copied()
                .collect();
            for cell in changed {
                shapes.cells.remove(&cell);
                shapes.tasks.remove(&cell);
            }
        } else {
            shapes.cells.clear();
            shapes.tasks.clear();
            shapes.terrain = Terrain::of(plan);
        }
        shapes.source = Some((Arc::downgrade(plan), Arc::downgrade(&active.overrides)));
        shapes.overrides = Some(active.overrides.clone());
    }
    // готовые — в работу
    let done: Vec<usize> = shapes
        .tasks
        .iter_mut()
        .filter_map(|(&cell, task)| check_ready(task).map(|shape| (cell, shape)))
        .map(|(cell, shape)| {
            shapes.cells.insert(cell, Arc::new(shape));
            cell
        })
        .collect();
    for cell in done {
        shapes.tasks.remove(&cell);
    }
    let center = if walker.placed() {
        walker.body.pos
    } else {
        plan.start
    };
    let Some((col, row)) = cell_xy(plan, center) else {
        return;
    };
    let pool = AsyncComputeTaskPool::get();
    let size = plan.size as i32;
    for dz in -REACH..=REACH {
        for dx in -REACH..=REACH {
            let (c, r) = (col + dx, row + dz);
            if c < 0 || r < 0 || c >= size || r >= size {
                continue;
            }
            let cell = (r * size + c) as usize;
            if shapes.cells.contains_key(&cell) || shapes.tasks.contains_key(&cell) {
                continue;
            }
            let (plan, library) = (plan.clone(), active.library.clone());
            let lot = active
                .overrides
                .get(&cell)
                .unwrap_or(&plan.cells[cell].lot)
                .clone();
            shapes.tasks.insert(
                cell,
                pool.spawn(async move { collide::cell_shape(&plan, &library, cell, &lot) }),
            );
        }
    }
    // дальние клетки не держим
    let far = |cell: &usize| {
        let (c, r) = ((*cell as i32) % size, (*cell as i32) / size);
        (c - col).abs() > REACH + 1 || (r - row).abs() > REACH + 1
    };
    shapes.cells.retain(|cell, _| !far(cell));
}

/// Ходьба: WASD относительно камеры, прыжок, столкновения.
#[allow(clippy::too_many_arguments)]
fn walk(
    mut walker: ResMut<Walker>,
    mut walking: ResMut<Walking>,
    shapes: Res<Shapes>,
    active: Res<ActiveCity>,
    map: Res<MapView>,
    work: Res<Work>,
    ride: Res<drive::Ride>,
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
) {
    walking.set_if_neq(Walking(walker.placed() && !map.active));
    let Some(plan) = &active.plan else { return };
    // внутри — ждать, пока соберётся комната, иначе ступни встали бы на фундамент участка
    let room_ready = walker.inside.is_none() || !shapes.room.is_empty();
    if !walking.0 || !room_ready || ride.truck.is_some() || !shapes.ready(plan, walker.body.pos) {
        return;
    }
    let walker = &mut *walker;
    let mut wish = Vec2::ZERO;
    let mut jump = false;
    if work.game.is_none() {
        if let Some(script) = walker.script {
            if let Some(target) = script.target {
                let d = Vec2::new(target.x - walker.body.pos.x, target.z - walker.body.pos.z);
                if d.length() > 0.6 {
                    wish = d.normalize();
                }
            }
            jump = script.jump;
            if let Some(s) = walker.script.as_mut() {
                s.jump = false;
            }
        } else {
            let forward = Vec2::new(-walker.yaw.sin(), -walker.yaw.cos());
            let right = Vec2::new(-forward.y, forward.x);
            for (key, dir) in [
                (KeyCode::KeyW, forward),
                (KeyCode::KeyS, -forward),
                (KeyCode::KeyD, right),
                (KeyCode::KeyA, -right),
            ] {
                if keys.pressed(key) {
                    wish += dir;
                }
            }
            wish = wish.normalize_or_zero();
            jump = keys.just_pressed(KeyCode::Space);
        }
    }
    let dt = time.delta_secs();
    let world = shapes.around(plan, walker.body.pos);
    world.step(&mut walker.body, wish * collide::WALK, jump, dt);
    if wish != Vec2::ZERO {
        let target = (-wish.x).atan2(-wish.y);
        let mut delta = (target - walker.facing).rem_euclid(TAU);
        if delta > PI {
            delta -= TAU;
        }
        walker.facing += delta * (dt * 12.0).min(1.0);
    }
    let speed = Vec2::new(walker.body.vel.x, walker.body.vel.z).length();
    walker.moving = speed / collide::WALK;
    walker.stride += dt * speed * 0.55;
}

/// Камера от третьего лица: правая кнопка поворачивает, колесо приближает, стены не пропускают.
#[allow(clippy::too_many_arguments)]
fn camera(
    mut walker: ResMut<Walker>,
    walking: Res<Walking>,
    shapes: Res<Shapes>,
    active: Res<ActiveCity>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    pixels: Res<MouseScrollPixelsPerLine>,
    prefs: Res<di_game::lobby::Preferences>,
    (work, ride, time): (Res<Work>, Res<drive::Ride>, Res<Time>),
    over_ui: crate::map::OverUi,
    mut camera: Single<(&mut Transform, &mut FreeCameraState), With<Camera3d>>,
) {
    let (transform, state) = &mut *camera;
    if !walking.0 {
        return;
    }
    state.enabled = false;
    let Some(plan) = &active.plan else { return };
    let sens = prefs.sensitivity();
    if buttons.pressed(MouseButton::Right) && work.game.is_none() {
        walker.yaw -= motion.delta.x * TURN * sens;
        walker.pitch = (walker.pitch - motion.delta.y * TURN * sens).clamp(-1.35, 0.6);
    }
    let wheel = scroll.to_lines(&pixels).delta.y;
    if wheel != 0.0 && !over_ui.any() && work.game.is_none() {
        walker.zoom = (walker.zoom * (1.0 - wheel * 0.12)).clamp(ZOOM.0, ZOOM.2);
    }
    let mut zoom = walker.zoom;
    if let Some(truck) = ride.truck {
        // за рулём камера дальше и сама поворачивается за грузовиком
        zoom = (zoom * 1.6).min(ZOOM.2);
        if !buttons.pressed(MouseButton::Right) && truck.speed.abs() > 2.0 {
            let turn = (truck.yaw - walker.yaw + PI).rem_euclid(TAU) - PI;
            walker.yaw += turn * (time.delta_secs() * 2.5).min(1.0);
        }
    }
    let head = walker.body.pos + Vec3::Y * (collide::HEIGHT - 0.6);
    let rot = Quat::from_euler(EulerRot::YXZ, walker.yaw, walker.pitch, 0.0);
    let wanted = head + rot * Vec3::new(0.0, 0.0, zoom);
    let mut world = shapes.around(plan, walker.body.pos);
    // проезжающие машины камеру не дёргают
    if walker.inside.is_none() {
        world.extra = &shapes.props;
    }
    let reach = world.camera_reach(head, wanted);
    // чуть ближе препятствия, чтобы не видеть сквозь стену
    let dist = (zoom * reach - 0.8).max(0.5);
    let eye = head + rot * Vec3::new(0.0, 0.0, dist);
    **transform = Transform::from_translation(eye).looking_at(head, Vec3::Y);
}

/// Что можно сделать здесь и сейчас: войти, выйти, работать.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Enter(BuildingId, String),
    Exit(PlotId),
    Work(UnitRef, String),
    Empty(UnitRef),
}

/// Ближайшее действие персонажа: логика отдельно от ввода.
pub fn nearest_action(
    walker: &Walker,
    game: &di_core::Game,
    country: &di_core::Country,
    city: CityId,
) -> Option<Action> {
    let pos = walker.body.pos;
    let company = game.company();
    if let Some(inside) = walker.inside {
        let local = pos - inside.origin;
        if local.distance(room::door(inside.kind).with_y(0.0)) <= room::DOOR_REACH {
            return Some(Action::Exit(inside.plot));
        }
        let b = company.building(inside.building)?;
        if !room::has_stations(b.kind) {
            return None;
        }
        let (slot, d) = (0..9u8)
            .map(|s| {
                (
                    s,
                    local
                        .with_y(0.0)
                        .distance(room::station(inside.kind, s).with_y(0.0)),
                )
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))?;
        if d > room::DESK_REACH {
            return None;
        }
        let at = UnitRef {
            building: inside.building,
            slot,
        };
        return Some(match company.unit(at) {
            Some(u) => Action::Work(at, u.kind.def().work.into()),
            None => Action::Empty(at),
        });
    }
    let town = country.city(city);
    company
        .buildings
        .iter()
        .filter(|b| !b.stored && country.city_of(b.plot) == Some(city))
        .map(|b| {
            let (x, z) = town.plot_center(b.plot);
            (b, Vec2::new(x as f32 - pos.x, z as f32 - pos.z).length())
        })
        .filter(|(_, d)| *d <= ENTER_REACH)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(b, _)| Action::Enter(b.id, b.kind.def().name.into()))
}

/// E — действие. У пульта персонаж отмечается (`AtStation`), смена начинается мини-игрой.
#[allow(clippy::too_many_arguments)]
fn interact(
    mut walker: ResMut<Walker>,
    mut work: ResMut<Work>,
    mut toast: ResMut<Toast>,
    walking: Res<Walking>,
    keys: Res<ButtonInput<KeyCode>>,
    current: Res<Current>,
    country: Res<GameCountry>,
    active: Res<ActiveCity>,
    session: Res<Session>,
    ride: Res<drive::Ride>,
    time: Res<Time<Real>>,
    mut cues: MessageWriter<Cue>,
) {
    toast.prompt = ride.prompt().filter(|_| walking.0);
    work.here = None;
    if !walking.0 || work.game.is_some() || ride.truck.is_some() {
        return;
    }
    let Some(snapshot) = &current.0 else { return };
    let game = &snapshot.game;
    let action = nearest_action(&walker, game, &country.0, active.id);
    work.here = match &action {
        Some(Action::Work(at, _) | Action::Empty(at)) => Some(*at),
        _ => None,
    };
    // у рабочего места — отметиться, как `World.nearStation`
    if let Some(Action::Work(at, _)) = &action
        && work.station != Some(*at)
    {
        session.send(Command::AtStation(*at));
        work.station = Some(*at);
    }
    let pressed = keys.just_pressed(KeyCode::KeyE)
        || walker
            .script
            .as_mut()
            .is_some_and(|s| std::mem::take(&mut s.act));
    let now = time.elapsed_secs();
    let energy = game.company().energy;
    toast.prompt = action.as_ref().map(|a| match a {
        Action::Enter(_, name) => tr!("E — войти: {name}", name),
        Action::Exit(_) => tr!("E — выйти на улицу"),
        Action::Work(_, what) => {
            tr!(
                "E — {what} (−{cost} энергии, есть {energy}) · F — настроить",
                what,
                cost = num(WORK_ENERGY, 0),
                energy = num(energy, 0)
            )
        }
        Action::Empty(at) => tr!(
            "Место {slot} пустое · F — открыть отдел",
            slot = at.slot + 1
        ),
    });
    if !pressed {
        return;
    }
    match action {
        Some(Action::Enter(id, _)) => {
            session.send(Command::Enter(id));
            toast.wait(now);
        }
        Some(Action::Exit(plot)) => {
            // на тротуар перед входом (вход комнаты — с +Z)
            let city = country.0.city(active.id);
            let (x, z) = city.plot_center(plot);
            let z = z + LOT / 2.0 + 3.0;
            session.send(Command::Teleport {
                city: active.id,
                x,
                z,
            });
            toast.wait(now);
        }
        Some(Action::Work(at, _)) => {
            if energy < WORK_ENERGY {
                toast.message =
                    Some((Key("Не хватает энергии: отдохните до завтра").into(), false));
                toast.message_left = 3.0;
                cues.write(Cue::Error);
                return;
            }
            let Some(b) = game.company().building(at.building) else {
                return;
            };
            let Some(unit) = game.company().unit(at) else {
                return;
            };
            let mut goods: Vec<(di_core::Product, f64)> = unit
                .product
                .iter()
                .chain(unit.extra.iter())
                .map(|&p| {
                    let price = unit
                        .prices
                        .iter()
                        .find(|(q, _)| *q == p)
                        .map_or(p.def().base_price, |(_, v)| *v);
                    (p, price)
                })
                .collect();
            goods.dedup_by_key(|g| g.0);
            let cx = minigame::Context {
                unit: unit.kind,
                building: b.kind,
                product: unit.product,
                goods,
            };
            work.seed = work.seed.wrapping_mul(6364136223846793005).wrapping_add(
                1442695040888963407 ^ u64::from(game.world.cities.day) ^ (now.to_bits() as u64),
            );
            work.game = Some(MiniGame::new(&cx, work.seed));
            work.at = Some(at);
            walker.body.vel = Vec3::ZERO;
        }
        Some(Action::Empty(_)) | None => {}
    }
}

/// На улице точка персонажа время от времени уходит в экономику (разведка, рейсы, сохранение).
fn sync_street(
    mut walker: ResMut<Walker>,
    walking: Res<Walking>,
    session: Res<Session>,
    country: Res<GameCountry>,
    active: Res<ActiveCity>,
    time: Res<Time<Real>>,
) {
    if !walking.0 || walker.inside.is_some() || walker.body.swimming || !walker.body.grounded {
        return;
    }
    let now = time.elapsed_secs();
    let pos = walker.body.pos;
    let (last, from) = walker.last_sync;
    if now - last < SYNC_EVERY || pos.distance(from) < SYNC_MOVE {
        return;
    }
    let town = country.0.city(active.id);
    let (x, z) = (f64::from(pos.x), f64::from(pos.z));
    let land = town
        .plot_under(x, z)
        .and_then(|p| country.0.site(p))
        .is_some_and(|s| !s.plot.water);
    if !land {
        return;
    }
    send_place(&mut walker, &session, active.id, now);
}

/// Сообщить экономике, где персонаж стоит на улице.
fn send_place(walker: &mut Walker, session: &Session, city: CityId, now: f32) {
    let pos = walker.body.pos;
    let (x, z) = (f64::from(pos.x), f64::from(pos.z));
    let place = Location::Street { city, x, z };
    session.send(Command::Teleport { city, x, z });
    walker.sent.push_back(place);
    if walker.sent.len() > 16 {
        walker.sent.pop_front();
    }
    walker.last_sync = (now, pos);
}

/// Мини-игра: ввод игрока или сценария, итог — `Command::Work`.
#[allow(clippy::too_many_arguments)]
fn play(
    mut work: ResMut<Work>,
    mut toast: ResMut<Toast>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    session: Res<Session>,
    walker: Res<Walker>,
    over_ui: crate::map::OverUi,
    picks: Res<ui::Picks>,
    time: Res<Time<Real>>,
) {
    let work = &mut *work;
    let Some(game) = &mut work.game else { return };
    game.update(time.delta_secs());
    if walker.script.is_some() {
        // сценарий: бот начинает через секунду, чтобы игру успели снять
        if let Some(input) = game.bot().filter(|_| game.elapsed > 1.0) {
            game.input(input);
        }
    } else {
        for &i in &picks.0 {
            game.input(Input::Pick(i));
        }
        let field = buttons.just_pressed(MouseButton::Left) && picks.0.is_empty() && !over_ui.any();
        if keys.just_pressed(KeyCode::Space) || field {
            game.input(Input::Act);
        }
    }
    if game.result().is_some() && game.closed() {
        if let (Some(at), Some(accuracy)) = (work.at, game.result()) {
            session.send(Command::Work(at, accuracy));
            toast.wait(time.elapsed_secs());
        }
        work.game = None;
        work.at = None;
    }
}

/// Ответы экономики на свои команды — внизу экрана на несколько секунд.
fn toasts(
    mut toast: ResMut<Toast>,
    mut replies: MessageReader<ActionReply>,
    time: Res<Time<Real>>,
) {
    let now = time.elapsed_secs();
    for reply in replies.read() {
        if now <= toast.awaiting {
            let (text, ok) = match &reply.0 {
                Ok(t) => (t.clone(), true),
                Err(e) => (e.clone(), false),
            };
            // отметки у пульта и шаги по улице не объявляем
            if text.is(Key("У рабочего места")) || text.is(Key("На месте")) {
                continue;
            }
            toast.message = Some((text, ok));
            toast.message_left = 4.0;
            toast.awaiting = 0.0;
        }
    }
    toast.message_left -= time.delta_secs();
    if toast.message_left <= 0.0 {
        toast.message = None;
    }
}

/// Пока персонаж внутри, внешний вид здания спрятан (`Interior.lua`).
pub fn hidden_lot(walker: &Walker, map: &MapView) -> Option<PlotId> {
    walker.inside.filter(|_| !map.active).map(|i| i.plot)
}

/// Держать внешний вид спрятанным, пока карта не просит своё.
pub(crate) fn keep_hidden(
    walker: Res<Walker>,
    map: Res<MapView>,
    mut hidden: ResMut<HiddenLot>,
    mut was: Local<Option<PlotId>>,
) {
    let want = hidden_lot(&walker, &map);
    if map.active {
        *was = None;
        return;
    }
    if want.is_some() {
        hidden.set_if_neq(HiddenLot(want));
    } else if was.is_some() && hidden.0 == *was {
        hidden.set_if_neq(HiddenLot(None));
    }
    *was = want;
}
