//! Режим карты, он же режим строительства (`MapMode.lua`): камера сверху над городом, сетка клеток,
//! выбор клетки щелчком, двойной щелчок — телепорт. Слои: районы, почва, температура, влажность, недра.
//! Сетка, слои и подписи видны только здесь.
//!
//! Экономике карта только отправляет команды через [`Session::send`] и читает снимок [`Current`].
//! M — войти и выйти, WASD — двигать, колесо — масштаб, L — следующий слой, Esc — отменить выбор.

pub(crate) mod demo;
pub(crate) mod labels;
mod looks_demo;
mod overlay;
pub mod panel;
mod pick;
mod preview;
pub mod sector;
#[cfg(test)]
mod tests;

use bevy::{
    camera_controller::free_camera::FreeCameraState,
    input::mouse::{AccumulatedMouseScroll, MouseScrollPixelsPerLine},
    picking::hover::HoverMap,
    prelude::*,
    window::PrimaryWindow,
};
use di_core::{
    CityId, Command, PlotId,
    command::Location,
    country::{CELL, MARGIN},
};
use di_lang::Key;

use crate::city::{
    GameCountry,
    life::{Event, Poke},
    simulation::{ActionReply, Current, Session},
    stream::{ActiveCity, CityStage},
};
use crate::sound::Cue;

/// Два щелчка по одной клетке быстрее этого — телепорт, с.
const DOUBLE_CLICK: f32 = 0.4;
const START_HEIGHT: f32 = 700.0;
const MIN_HEIGHT: f32 = 120.0;
const MAX_HEIGHT: f32 = 2600.0;
/// Камера смотрит на точку карты чуть с юга: на столько высот южнее.
const TILT: f32 = 0.35;

pub struct MapPlugin;

impl Plugin for MapPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(MapView::new(starts_in_map()))
            .init_resource::<panel::Panel>()
            .init_resource::<pick::Heights>()
            .add_plugins((
                overlay::OverlayPlugin,
                labels::LabelsPlugin,
                panel::PanelPlugin,
                preview::PreviewPlugin,
                demo::DemoPlugin,
                looks_demo::DemoPlugin,
            ))
            .add_systems(
                Update,
                (
                    toggle,
                    focus_city.run_if(resource_exists::<ActiveCity>),
                    steer,
                    (hover, click).run_if(in_state(CityStage::Ready)),
                    await_teleport,
                )
                    .chain()
                    .in_set(MapSystems),
            )
            // пока открыто меню, клавиши и мышь принадлежат ему
            .configure_sets(
                Update,
                MapSystems.run_if(not(resource_exists::<di_game::lobby::Lobby>)),
            );
    }
}

/// Системы карты: ввод, камера и выбор клетки.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MapSystems;

fn has(name: &str) -> bool {
    std::env::args().any(|a| a == name)
}

/// Игра начинается с карты, как в исходной. Замеры и снимки города без `--map` её не открывают.
fn starts_in_map() -> bool {
    let checks = [
        "--bench",
        "--tour",
        "--screenshot",
        "--sample-buildings",
        "--demo-toon",
        "--view",
    ];
    has("--map") || has("--bench-map") || has("--demo-store") || !checks.iter().any(|c| has(c))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layer {
    #[default]
    Grid,
    Zones,
    Soil,
    Temperature,
    Humidity,
    Deposits,
}

impl Layer {
    pub const ALL: [Self; 6] = [
        Self::Grid,
        Self::Zones,
        Self::Soil,
        Self::Temperature,
        Self::Humidity,
        Self::Deposits,
    ];

    pub fn name(self) -> Key {
        match self {
            Self::Grid => Key("Сетка"),
            Self::Zones => Key("Районы"),
            Self::Soil => Key("Почва"),
            Self::Temperature => Key("Температура"),
            Self::Humidity => Key("Влажность"),
            Self::Deposits => Key("Недра"),
        }
    }

    pub fn legend(self) -> Key {
        match self {
            Self::Grid => Key(""),
            Self::Zones => Key(
                "Районы: центр, жилые, частный сектор, промзона, поля, лес, холмы. Строить можно везде — район влияет на цену земли и поток покупателей.",
            ),
            Self::Soil => Key(
                "Плодородие почвы: зелёный — богатая земля, красный — бедная. Влияет на урожай ферм.",
            ),
            Self::Temperature => Key(
                "Температура (от средней по городу ±8°): синий — холоднее, красный — теплее. Пшенице и скоту нужно 12–15°, хлопку — около 24°.",
            ),
            Self::Humidity => Key("Влажность: жёлтый — сухо, голубой — влажно. У воды влажнее."),
            Self::Deposits => Key(
                "Недра: руда и сколько её осталось. Белым подписаны открытые залежи, золотым — найденные вашей разведкой.",
            ),
        }
    }

    fn next(self) -> Self {
        let i = Self::ALL.iter().position(|&l| l == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

#[derive(Resource, Debug)]
pub struct MapView {
    pub active: bool,
    /// Точка карты под камерой в координатах города; север (−Z) вверху.
    pub focus: Vec2,
    pub height: f32,
    pub selected: Option<PlotId>,
    pub layer: Layer,
    /// Город, на который поставлен фокус; `None` — поставить заново у персонажа.
    city: Option<CityId>,
    /// Участок, который нужно показать, когда откроется его город.
    goal: Option<PlotId>,
    /// Ждём телепорта: карта закроется, когда персонаж окажется здесь.
    teleport: Option<Location>,
    /// Фокус поставлен до первого снимка: персонажа ещё не было видно.
    waiting: bool,
    last_click: Option<(f32, Option<PlotId>)>,
    /// Кнопка «Карта» / «К персонажу» в верхней строке: переключить, как клавишей M.
    pub request_toggle: bool,
}

impl MapView {
    fn new(active: bool) -> Self {
        Self {
            active,
            focus: Vec2::ZERO,
            height: crate::city::arg("--map-height")
                .and_then(|h| h.parse::<f32>().ok())
                .map_or(START_HEIGHT, |h| h.clamp(MIN_HEIGHT, MAX_HEIGHT)),
            selected: None,
            // `--layer 0..5` — слой сразу, для снимков
            layer: crate::city::arg("--layer")
                .and_then(|n| n.parse::<usize>().ok())
                .and_then(|n| Layer::ALL.get(n).copied())
                .unwrap_or_default(),
            city: None,
            goal: None,
            teleport: None,
            waiting: false,
            last_click: None,
            request_toggle: false,
        }
    }

    /// Где камера карты и куда смотрит.
    pub fn camera(&self) -> Transform {
        let focus = Vec3::new(self.focus.x, 0.0, self.focus.y);
        Transform::from_translation(focus + Vec3::new(0.0, self.height, self.height * TILT))
            .looking_at(focus, Vec3::Y)
    }

    /// Как при запуске: следующая партия откроется на карте у своего персонажа.
    pub fn reset(&mut self) {
        *self = Self::new(starts_in_map());
    }

    /// Открыть карту города, который сейчас показан.
    pub fn open(&mut self) {
        if !self.active {
            self.active = true;
            self.city = None;
        }
    }

    /// Открыть карту на этом участке; его город показывает `Command::ViewCity`.
    pub fn show(&mut self, plot: PlotId) {
        self.active = true;
        self.goal = Some(plot);
    }

    pub fn select(&mut self, plot: Option<PlotId>) {
        self.selected = plot;
    }
}

/// M — войти в карту и выйти из неё.
fn toggle(
    keys: Res<ButtonInput<KeyCode>>,
    mut map: ResMut<MapView>,
    session: Option<Res<Session>>,
    current: Res<Current>,
    country: Option<Res<GameCountry>>,
    mut camera: Single<(&mut Transform, &mut FreeCameraState), With<Camera3d>>,
) {
    let asked = std::mem::take(&mut map.request_toggle);
    if !keys.just_pressed(KeyCode::KeyM) && !asked {
        return;
    }
    if map.active {
        let (transform, state) = &mut *camera;
        leave(
            &mut map,
            session.as_deref(),
            &current,
            country.as_deref(),
            transform,
            state,
        );
    } else {
        map.open();
    }
}

/// Выйти из карты: камера встаёт у персонажа, город снова тот, где он.
fn leave(
    map: &mut MapView,
    session: Option<&Session>,
    current: &Current,
    country: Option<&GameCountry>,
    transform: &mut Transform,
    state: &mut FreeCameraState,
) {
    map.active = false;
    map.goal = None;
    map.selected = None;
    map.teleport = None;
    if let Some(session) = session {
        session.send(Command::ViewCity(None));
    }
    let spot = current
        .0
        .as_ref()
        .zip(country)
        .and_then(|(s, c)| character(&s.game, &c.0));
    if let Some((_, at)) = spot {
        let at = Vec3::new(at.x, 0.0, at.y);
        *transform = Transform::from_translation(at + Vec3::new(0.0, 60.0, 130.0))
            .looking_at(at + Vec3::Y * 20.0, Vec3::Y);
    }
    // свободная камера продолжает с того же взгляда
    let (yaw, pitch, _) = transform.rotation.to_euler(EulerRot::YXZ);
    state.yaw = yaw;
    state.pitch = pitch;
}

/// Город и место персонажа в координатах города.
fn character(game: &di_core::Game, country: &di_core::Country) -> Option<(CityId, Vec2)> {
    match game.location {
        Location::Street { city, x, z } => Some((city, Vec2::new(x as f32, z as f32))),
        Location::Inside { building, .. } => {
            let plot = game.company().building(building)?.plot;
            let city = country.city_of(plot)?;
            let (x, z) = country.city(city).plot_center(plot);
            Some((city, Vec2::new(x as f32, z as f32)))
        }
    }
}

/// Город сменился или карту только открыли: фокус — на персонажа, если он здесь, иначе на центр.
fn focus_city(
    mut map: ResMut<MapView>,
    active: Res<ActiveCity>,
    country: Res<GameCountry>,
    current: Res<Current>,
) {
    if let Some(plot) = map.goal
        && country.0.city_of(plot) == Some(active.id)
    {
        let (x, z) = country.0.city(active.id).plot_center(plot);
        map.focus = Vec2::new(x as f32, z as f32);
        map.city = Some(active.id);
        map.waiting = false;
        map.selected = map.goal.take();
        return;
    }
    let early = map.city == Some(active.id) && map.waiting && current.0.is_some();
    if !map.active || map.city == Some(active.id) && !early {
        return;
    }
    let city = country.0.city(active.id);
    let here = current
        .0
        .as_ref()
        .and_then(|s| character(&s.game, &country.0))
        .filter(|(id, _)| *id == active.id);
    map.focus = match (here, city.districts.first()) {
        (Some((_, at)), _) => at,
        (None, Some(d)) => Vec2::new(d.x as f32, d.z as f32),
        (None, None) => Vec2::ZERO,
    };
    map.city = Some(active.id);
    map.waiting = current.0.is_none();
    if !early {
        map.selected = None;
    }
}

/// Камера карты: WASD двигает, колесо меняет высоту. Над окном колесо листает окно.
#[allow(clippy::too_many_arguments)]
fn steer(
    mut map: ResMut<MapView>,
    keys: Res<ButtonInput<KeyCode>>,
    scroll: Res<AccumulatedMouseScroll>,
    pixels: Res<MouseScrollPixelsPerLine>,
    time: Res<Time<Real>>,
    prefs: Res<di_game::lobby::Preferences>,
    active: Option<Res<ActiveCity>>,
    country: Option<Res<GameCountry>>,
    over_ui: OverUi,
    walking: Res<crate::person::Walking>,
    mut camera: Single<(&mut Transform, &mut FreeCameraState), With<Camera3d>>,
) {
    let (transform, state) = &mut *camera;
    state.enabled = !map.active && !walking.0;
    if !map.active {
        return;
    }
    if keys.just_pressed(KeyCode::KeyL) {
        map.layer = map.layer.next();
    }
    let sens = prefs.sensitivity();
    let wheel = scroll.to_lines(&pixels).delta.y;
    if wheel != 0.0 && !over_ui.any() {
        map.height = (map.height * (1.0 - wheel * 0.1 * sens)).clamp(MIN_HEIGHT, MAX_HEIGHT);
    }
    let mut step = Vec2::ZERO;
    for (key, dir) in [
        (KeyCode::KeyW, -Vec2::Y),
        (KeyCode::KeyS, Vec2::Y),
        (KeyCode::KeyA, -Vec2::X),
        (KeyCode::KeyD, Vec2::X),
    ] {
        if keys.pressed(key) {
            step += dir;
        }
    }
    let height = map.height;
    map.focus += step * height * 1.2 * time.delta_secs() * sens;
    if let (Some(active), Some(country)) = (active, country) {
        let limit = (country.0.city(active.id).half() + MARGIN / 2.0) as f32;
        map.focus = map.focus.clamp(Vec2::splat(-limit), Vec2::splat(limit));
    }
    **transform = map.camera();
}

/// Указатель над окном интерфейса: щелчки и колесо достаются окну, а не карте.
#[derive(bevy::ecs::system::SystemParam)]
pub struct OverUi<'w, 's> {
    hover: Res<'w, HoverMap>,
    nodes: Query<'w, 's, (), With<Node>>,
}

impl OverUi<'_, '_> {
    pub fn any(&self) -> bool {
        let mut hovered = self.hover.0.values().flat_map(|hits| hits.keys());
        hovered.any(|&e| self.nodes.contains(e))
    }
}

/// Куда на карте показывает мышь.
#[derive(bevy::ecs::system::SystemParam)]
struct Pointer<'w, 's> {
    window: Single<'w, 's, &'static Window, With<PrimaryWindow>>,
    camera: Single<'w, 's, (&'static Camera, &'static GlobalTransform), With<Camera3d>>,
    active: Res<'w, ActiveCity>,
    heights: ResMut<'w, pick::Heights>,
    over_ui: OverUi<'w, 's>,
}

impl Pointer<'_, '_> {
    fn hit(&mut self) -> Option<Vec3> {
        if self.over_ui.any() {
            return None;
        }
        let (plan, cursor) = (self.active.plan.as_ref()?, self.window.cursor_position()?);
        let (camera, place) = *self.camera;
        let ray = camera.viewport_to_world(place, cursor).ok()?;
        let catalog = &self.active.library.catalog;
        self.heights.update(plan, &self.active.overrides, catalog);
        self.heights.hit(plan, ray.origin, *ray.direction)
    }
}

/// Здание под мышью вздрагивает: видно, что его можно выбрать.
fn hover(
    map: Res<MapView>,
    mut pointer: Pointer,
    country: Res<GameCountry>,
    mut last: Local<(Option<Vec2>, Option<PlotId>)>,
    mut pokes: MessageWriter<Poke>,
) {
    let cursor = pointer.window.cursor_position();
    if !map.active || cursor == last.0 {
        return;
    }
    let city = country.0.city(pointer.active.id);
    let hit = pointer.hit();
    let plot = hit.and_then(|at| city.plot_under(f64::from(at.x), f64::from(at.z)));
    if let Some(plot) = plot.filter(|_| plot != last.1) {
        let event = Event::Hover;
        pokes.write(Poke { plot, event });
    }
    *last = (cursor, plot);
}

/// Щелчок — выбрать клетку; двойной щелчок по той же — телепорт в здание или в точку.
#[allow(clippy::too_many_arguments)]
fn click(
    mut map: ResMut<MapView>,
    buttons: Res<ButtonInput<MouseButton>>,
    time: Res<Time<Real>>,
    mut pointer: Pointer,
    country: Res<GameCountry>,
    current: Res<Current>,
    session: Option<Res<Session>>,
    (mut pokes, mut cues): (MessageWriter<Poke>, MessageWriter<Cue>),
    mut panel: ResMut<panel::Panel>,
) {
    if !map.active || !buttons.just_pressed(MouseButton::Left) {
        return;
    }
    let Some(hit) = pointer.hit() else {
        return;
    };
    let city = country.0.city(pointer.active.id);
    let plot = city.plot_under(f64::from(hit.x), f64::from(hit.z));
    let now = time.elapsed_secs();
    let double = map
        .last_click
        .is_some_and(|(t, key)| now - t < DOUBLE_CLICK && key == plot);
    if !double {
        map.last_click = Some((now, plot));
        map.select(plot);
        if let Some(plot) = plot {
            let event = Event::Click;
            pokes.write(Poke { plot, event });
        }
        return;
    }
    map.last_click = None;
    let (Some(session), Some(snapshot)) = (session, &current.0) else {
        return;
    };
    if snapshot.game.driven().is_some() {
        // иначе груз «доехал» бы двойным щелчком
        let why = Key("Сначала доставьте груз или откажитесь от поездки");
        panel.status = Some(Err(why.into()));
        cues.write(Cue::Error);
        return;
    }
    let company = snapshot.game.company();
    let own = plot.and_then(|p| company.buildings.iter().find(|b| b.plot == p && !b.stored));
    let (action, place) = match own {
        Some(b) => (
            Command::Enter(b.id),
            Location::Inside {
                building: b.id,
                station: None,
            },
        ),
        None => {
            let (x, z) = (f64::from(hit.x), f64::from(hit.z));
            let city = pointer.active.id;
            (
                Command::Teleport { city, x, z },
                Location::Street { city, x, z },
            )
        }
    };
    session.send(action);
    map.teleport = Some(place);
}

/// Телепорт удался — выйти из карты; отказ — остаться и показать причину.
fn await_teleport(
    mut map: ResMut<MapView>,
    mut replies: MessageReader<ActionReply>,
    session: Option<Res<Session>>,
    current: Res<Current>,
    country: Option<Res<GameCountry>>,
    mut camera: Single<(&mut Transform, &mut FreeCameraState), With<Camera3d>>,
) {
    let Some(place) = map.teleport else {
        replies.clear();
        return;
    };
    if replies.read().any(|r| r.0.is_err()) {
        map.teleport = None;
        return;
    }
    let arrived = current.0.as_ref().is_some_and(|s| s.game.location == place);
    if arrived {
        let (transform, state) = &mut *camera;
        leave(
            &mut map,
            session.as_deref(),
            &current,
            country.as_deref(),
            transform,
            state,
        );
    }
}

/// Середина клетки в координатах города.
pub fn plot_center(country: &di_core::Country, plot: PlotId) -> Option<Vec3> {
    let city = country.city(country.city_of(plot)?);
    let (x, z) = city.plot_center(plot);
    Some(Vec3::new(x as f32, 0.0, z as f32))
}

/// Ширина клетки.
pub const STEP: f32 = CELL as f32;
