//! Часы, актёры и события мультяшного движения.
//!
//! Считает всё вершинный шейдер `motion.wesl`: город остаётся склеенным в куски, лишних сущностей и вызовов
//! отрисовки нет. Процессор раз в кадр отправляет шестнадцать строк — часы и камеру, а строки актёров и
//! суставов — только когда кусок города собран или с моделью что-то случилось.

use bevy::{
    asset::{RenderAssetUsages, embedded_asset},
    camera::Camera3d,
    prelude::*,
    render::{
        ExtractSchedule, MainWorld, Render, RenderApp, RenderSystems,
        render_asset::RenderAssets,
        renderer::RenderQueue,
        storage::{GpuShaderBuffer, ShaderBuffer},
    },
};

use super::{
    build::Placement,
    catalog::{Catalog, ModelId},
    rig::{MAX_JOINTS, Rig},
};

/// Актёров на город; нулевой — всё неподвижное.
pub const ACTORS: usize = 32768;
const LIVE: usize = 16;
const ACTOR: usize = 5;
const JOINT: usize = 4;
/// Через сколько секунд часы шейдера начинаются сначала: все частоты кратны этому кругу.
const LAP: f64 = 1024.0;
/// Сколько длится любое событие.
const EVENT: f32 = 2.6;

/// Что случилось с моделью; порядок — номера в шейдере.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Меш уже есть, а показывать рано.
    Hidden = 1,
    Appear,
    Grow,
    Hover,
    Click,
    Greet,
}

/// Строки буфера с номера `row`.
struct Patch {
    joints: bool,
    row: usize,
    data: Vec<Vec4>,
}

#[derive(Resource)]
pub struct Motion {
    pub actors: Handle<ShaderBuffer>,
    pub joints: Handle<ShaderBuffer>,
    /// Скорость игры, 0 — пауза. Без партии — 1.
    pub speed: f32,
    /// Где движение гаснет: начало и конец, стады от камеры.
    pub fade: (f32, f32),
    /// Часы стоят на этом месте: снимок одной фазы для проверок.
    pub freeze: Option<f64>,
    life: f64,
    work: f64,
    pace: f32,
    level: f32,
    live: [Vec4; LIVE],
    patches: Vec<Patch>,
    events: Vec<(u32, Event, f32)>,
}

/// Во сколько раз быстрее живут станки и дым при скорости игры `speed`. Вшестнадцатеро быстрый дым —
/// уже рябь, поэтому скорость растёт по логарифму.
fn pace(speed: f32) -> f32 {
    if speed <= 0.0 {
        0.0
    } else {
        (1.0 + 0.45 * speed.log2()).max(0.4)
    }
}

impl Motion {
    fn new(buffers: &mut Assets<ShaderBuffer>) -> Self {
        let mut add = |rows: usize| {
            let size = (rows * size_of::<Vec4>()) as u64;
            buffers.add(ShaderBuffer::with_size(
                size,
                RenderAssetUsages::RENDER_WORLD,
            ))
        };
        Self {
            actors: add(LIVE + ACTORS * ACTOR),
            joints: add(super::catalog::MODELS * MAX_JOINTS * JOINT),
            speed: 1.0,
            fade: (850.0, 1100.0),
            freeze: None,
            life: 0.0,
            work: 0.0,
            pace: 1.0,
            level: 1.0,
            live: [Vec4::ZERO; LIVE],
            patches: Vec::new(),
            events: Vec::new(),
        }
    }

    pub fn life(&self) -> f32 {
        self.freeze.unwrap_or(self.life) as f32
    }

    /// Забыть всех актёров: город выгружен.
    pub fn clear(&mut self) {
        self.events.clear();
        self.patches.clear();
        self.patches.push(Patch {
            joints: false,
            row: LIVE,
            data: vec![Vec4::ZERO; ACTORS * ACTOR],
        });
    }

    /// Описание актёра: где стоит и как двигается. Событие не трогает.
    pub fn place(&mut self, actor: u32, rows: [Vec4; 4]) {
        debug_assert!(actor > 0 && (actor as usize) < ACTORS);
        self.patches.push(Patch {
            joints: false,
            row: LIVE + actor as usize * ACTOR,
            data: rows.into(),
        });
    }

    pub fn rig(&mut self, model: ModelId, rig: &Rig) {
        self.patches.push(Patch {
            joints: true,
            row: usize::from(model.0) * MAX_JOINTS * JOINT,
            data: rig.joints.iter().flat_map(|j| j.pack()).collect(),
        });
    }

    /// Случилось событие. `delay` — через сколько секунд начать.
    pub fn event(&mut self, actor: u32, event: Event, delay: f32) {
        if actor == 0 {
            return;
        }
        // наведение и приветствие не прерывают то, что уже играет
        let mild = matches!(event, Event::Hover | Event::Greet);
        if mild && self.events.iter().any(|e| e.0 == actor) {
            return;
        }
        self.events.retain(|e| e.0 != actor);
        self.events.push((actor, event, EVENT + delay));
        let start = (self.life + f64::from(delay)) % LAP;
        self.write(actor, event as u8, start as f32);
    }

    fn write(&mut self, actor: u32, event: u8, start: f32) {
        self.patches.push(Patch {
            joints: false,
            row: LIVE + actor as usize * ACTOR + 4,
            data: vec![Vec4::new(f32::from(event), start, 0.0, 0.0)],
        });
    }

    fn advance(&mut self, delta: f32, camera: Vec3) {
        self.life = (self.life + f64::from(delta)) % LAP;
        // на паузе станки не встают рывком, а останавливаются
        let ease = 1.0 - (-delta * 5.0).exp();
        self.pace += (pace(self.speed) - self.pace) * ease;
        self.level += (f32::from(self.speed > 0.0) - self.level) * ease;
        self.work = (self.work + f64::from(delta * self.pace)) % LAP;
        let mut over = Vec::new();
        self.events.retain_mut(|(actor, event, left)| {
            if *event == Event::Hidden {
                return true;
            }
            *left -= delta;
            if *left <= 0.0 {
                over.push(*actor);
            }
            *left > 0.0
        });
        for actor in over {
            self.write(actor, 0, 0.0);
        }
        let (life, work) = match self.freeze {
            Some(at) => (at, at),
            None => (self.life, self.work),
        };
        self.live[0] = Vec4::new(life as f32, work as f32, self.level, 0.0);
        self.live[1] = camera.extend(self.fade.0);
        self.live[2] = Vec4::new(0.0, 0.0, 0.0, self.fade.1);
    }
}

/// Строки актёра для шейдера.
pub fn rows(catalog: &Catalog, place: &Placement, rig: &Rig, carrier: u32) -> [Vec4; 4] {
    let model = catalog.model(place.model);
    let (stack, height) = model.assemble(place.body);
    let last = model.stack.len() - 1;
    let top = stack.iter().rfind(|p| p.segment == last);
    let mid = stack.iter().find(|p| model.stack[p.segment].repeats());
    [
        place.at.extend(place.turn),
        Vec4::new(place.scale, phase(place), height, rig.base),
        Vec4::new(
            f32::from(rig.body as u8),
            (usize::from(place.model.0) * MAX_JOINTS) as f32,
            carrier as f32,
            0.0,
        ),
        Vec4::new(
            top.map_or(0.0, |p| p.y),
            top.map_or(0.0, |p| p.turn),
            mid.map_or(0.0, |p| p.y),
            mid.map_or(1.0, |p| model.stack[p.segment].h),
        ),
    ]
}

/// Сдвиг по времени из места на карте: одинаковые соседи не двигаются строем, а в каждом запуске всё
/// одинаково.
pub fn phase(place: &Placement) -> f32 {
    let bits = |v: f32| (v * 4.0).round() as i32 as u32;
    let mut h =
        bits(place.at.x).wrapping_mul(1_597_334_677) ^ bits(place.at.z).wrapping_mul(3_812_015_801);
    h = (h ^ (h >> 16)).wrapping_mul(2_246_822_519);
    h ^= h >> 13;
    (h & 0xffff) as f32 / 65536.0
}

pub struct MotionPlugin;

impl Plugin for MotionPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "motion.wesl");
        let mut buffers = app.world_mut().resource_mut::<Assets<ShaderBuffer>>();
        let motion = Motion::new(&mut buffers);
        app.insert_resource(motion).add_systems(
            PostUpdate,
            advance.after(bevy::transform::TransformSystems::Propagate),
        );
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render
                .init_resource::<Upload>()
                .add_systems(ExtractSchedule, extract)
                .add_systems(Render, upload.in_set(RenderSystems::PrepareResources));
        }
    }
}

fn advance(
    time: Res<Time<Real>>,
    mut motion: ResMut<Motion>,
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
) {
    let camera = cameras.iter().find(|(c, _)| c.is_active);
    let at = camera.map_or(Vec3::ZERO, |(_, at)| at.translation());
    // после долгой заминки мир не перескакивает вперёд
    motion.advance(time.delta_secs().min(0.1), at);
}

#[derive(Resource, Default)]
struct Upload {
    buffers: Option<[AssetId<ShaderBuffer>; 2]>,
    live: [Vec4; LIVE],
    patches: Vec<Patch>,
}

fn extract(mut main: ResMut<MainWorld>, mut upload: ResMut<Upload>) {
    let Some(mut motion) = main.get_resource_mut::<Motion>() else {
        return;
    };
    upload.buffers = Some([motion.actors.id(), motion.joints.id()]);
    upload.live = motion.live;
    upload.patches.append(&mut motion.patches);
}

fn upload(
    mut upload: ResMut<Upload>,
    buffers: Res<RenderAssets<GpuShaderBuffer>>,
    queue: Res<RenderQueue>,
) {
    let Some([actors, joints]) = upload.buffers else {
        return;
    };
    // буферы ещё не созданы — строки подождут
    let (Some(actors), Some(joints)) = (buffers.get(actors), buffers.get(joints)) else {
        return;
    };
    let mut bytes = Vec::new();
    let mut write = |joints_too: bool, row: usize, data: &[Vec4]| {
        bytes.clear();
        bytes.extend(
            data.iter()
                .flat_map(|v| v.to_array())
                .flat_map(f32::to_le_bytes),
        );
        let buffer = if joints_too { joints } else { actors };
        queue.write_buffer(&buffer.buffer, (row * size_of::<Vec4>()) as u64, &bytes);
    };
    for patch in std::mem::take(&mut upload.patches) {
        write(patch.joints, patch.row, &patch.data);
    }
    write(false, 0, &upload.live);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn motion() -> Motion {
        Motion::new(&mut Assets::default())
    }

    #[test]
    fn pause_stops_machines_but_not_breath() {
        let mut m = motion();
        m.speed = 0.0;
        for _ in 0..120 {
            m.advance(1.0 / 60.0, Vec3::ZERO);
        }
        let stopped = m.work;
        m.advance(1.0, Vec3::ZERO);
        assert!(m.level < 0.01, "{}", m.level);
        assert!(m.work - stopped < 0.01);
        assert!((m.life - 3.0).abs() < 0.01);
    }

    #[test]
    fn faster_game_works_faster_but_not_eight_times() {
        let speeds = [0.0, 0.5, 1.0, 2.0, 4.0, 8.0].map(pace);
        assert!(speeds.is_sorted(), "{speeds:?}");
        assert_eq!(speeds[2], 1.0);
        assert!(speeds[5] < 3.0);
    }

    #[test]
    fn events_end_and_mild_ones_do_not_interrupt() {
        let mut m = motion();
        m.event(5, Event::Click, 0.0);
        m.event(5, Event::Hover, 0.0);
        assert_eq!(m.events, [(5, Event::Click, EVENT)]);
        m.advance(EVENT, Vec3::ZERO);
        assert!(m.events.is_empty());
        let last = m.patches.last().unwrap();
        assert_eq!((last.row, last.data[0]), (LIVE + 5 * ACTOR + 4, Vec4::ZERO));
        // спрятанное ждёт, сколько нужно
        m.event(6, Event::Hidden, 0.0);
        m.advance(100.0, Vec3::ZERO);
        assert_eq!(m.events.len(), 1);
    }
}
