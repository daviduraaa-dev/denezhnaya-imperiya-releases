//! Постройка города в фоне и показ: план, земля и куски считаются в задачах, в мир попадают готовыми
//! мешами по нескольку штук за кадр. Дальние уровни кусков есть всегда, подробные — только у камеры.

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use bevy::{
    camera::{primitives::Aabb, visibility::VisibilityRange},
    light::NotShadowCaster,
    prelude::*,
    render::{
        Render, RenderApp, mesh::allocator::MeshAllocatorSettings, render_resource::PipelineCache,
        slab_allocator::SlabAllocatorSettings,
    },
    tasks::{AsyncComputeTaskPool, ComputeTaskPool, Task, futures::check_ready},
};
use di_core::{CityId, Country};
use di_game::{
    lobby::{Preferences, Quality},
    toon::motion::Motion,
};
use di_lang::tr;

use super::{
    CityAssets, GameCountry, HiddenLot, PlayerBuildings, ShowCity,
    chunk::{self, ChunkMeshes, Overrides},
    ground::{self, GroundMesh},
    life::{Event, Slots},
    models::{LEVELS, Library},
    plan::{CityPlan, Sign},
    surface::{CityMaterial, CityMaterials},
};
use di_game::toon::catalog::MODELS;

/// Границы переходов между соседними уровнями. Пропущенный уровень
/// не заказываем даже при загрузке города. Дальний остаётся на всех режимах.
type Fades = [Option<(f32, f32)>; LEVELS - 1];

fn fades(quality: Quality) -> Fades {
    match quality {
        Quality::High => [Some((440., 500.)), Some((1150., 1250.))],
        Quality::Medium => [Some((280., 340.)), Some((760., 840.))],
        Quality::Low => [None, Some((480., 550.))],
        Quality::Minimal => [None, None],
    }
}

/// Готовить уровень заранее и убирать не сразу, чтобы камера на границе не пересобирала куски.
const AHEAD: f32 = 160.0;
const KEEP: f32 = 320.0;
/// Мешей в кадр: столько передаётся на видеокарту без заметной задержки.
const PER_FRAME: usize = 2;
const PER_FRAME_LOADING: usize = 6;

pub struct StreamPlugin;

impl Plugin for StreamPlugin {
    fn build(&self, app: &mut App) {
        let shaders = PendingShaders::default();
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render
                .insert_resource(shaders.clone())
                .add_systems(Render, count_shaders)
                .insert_resource(MeshAllocatorSettings {
                    slab_allocator_settings: SlabAllocatorSettings {
                        // город занимает больше 100 МБ. С обычного 1 МБ блок рос бы шагами по полтора
                        // раза, и на каждом старый и новый лежали бы в памяти вместе
                        min_slab_size: 16 << 20,
                        growth_factor: 2.0,
                        ..default()
                    },
                    ..default()
                });
        }
        app.insert_resource(shaders)
            .init_state::<CityStage>()
            .add_systems(Startup, found_country)
            .add_systems(
                Update,
                (
                    take_country.run_if(not(resource_exists::<GameCountry>)),
                    (start, take_plan, request, take_chunks, take_ground, finish)
                        .chain()
                        .run_if(resource_exists::<GameCountry>),
                ),
            );
    }
}

#[derive(States, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CityStage {
    #[default]
    Loading,
    Ready,
}

/// Сколько шейдеров ещё собирается: без них город пока не виден.
#[derive(Resource, Clone, Default)]
struct PendingShaders(Arc<AtomicUsize>);

fn count_shaders(cache: Res<PipelineCache>, pending: Res<PendingShaders>) {
    let count = cache.waiting_pipelines().count();
    pending.0.store(count, Ordering::Relaxed);
}

#[derive(Resource)]
struct CountryTask(Task<Country>);

/// План города, который строится или уже стоит.
#[derive(Resource)]
pub struct ActiveCity {
    pub id: CityId,
    started: f32,
    quality: Quality,
    requested_from: Option<Vec3>,
    pub(crate) root: Entity,
    pub library: Arc<Library>,
    plan_task: Option<Task<CityPlan>>,
    pub plan: Option<Arc<CityPlan>>,
    pub overrides: Arc<Overrides>,
    slots: Arc<Slots>,
    /// Виды, чьи суставы уже на видеокарте.
    rigged: Vec<bool>,
    pub player_signs: Vec<Sign>,
    ground_tasks: Vec<Task<Option<GroundMesh>>>,
    chunks: Vec<Chunk>,
    /// Сделано и всего задач первой загрузки: для полосы на экране.
    pub progress: (usize, usize),
    /// Кадров после последнего меша: видеокарта успевает всё принять.
    settled: u32,
}

#[derive(Default)]
struct Chunk {
    levels: [Level; LEVELS],
    /// Что стоит на участках куска; растёт, когда игрок строит.
    version: u32,
    /// Участки, которые оживут, когда новый вид куска будет показан целиком.
    fresh: Vec<(usize, Event)>,
}

/// Столько новостроек вырастают на глазах; больше сразу — это загрузка партии.
const SHOW: usize = 4;

impl ActiveCity {
    pub fn quality(&self) -> Quality {
        self.quality
    }

    /// Событие со всем, что стоит на участке; украшения на крыше повторяют за домом сами.
    pub fn wake(&self, motion: &mut Motion, cell: usize, event: Event, delay: f32) {
        let Some(plan) = &self.plan else { return };
        let Some(content) = plan.cells.get(cell) else {
            return;
        };
        let lot = self.overrides.get(&cell).unwrap_or(&content.lot);
        // наведение и щелчок трогают дом, а новостройка появляется вся
        let whole = matches!(event, Event::Hidden | Event::Appear);
        let count = if whole {
            lot.models.len()
        } else {
            1.min(lot.models.len())
        };
        for i in 0..count {
            let delay = delay + i as f32 * 0.18;
            motion.event(self.slots.lot(plan, cell, i), event, delay);
        }
    }

    /// Соседние участки: их встряхивает новостройка.
    fn around(plan: &CityPlan, cell: usize) -> impl Iterator<Item = usize> {
        let size = plan.size as i32;
        let (col, row) = (cell as i32 % size, cell as i32 / size);
        (-1..=1)
            .flat_map(move |r| (-1..=1).map(move |c| (col + c, row + r)))
            .filter(move |&(c, r)| {
                (c, r) != (col, row) && (0..size).contains(&c) && (0..size).contains(&r)
            })
            .map(move |(c, r)| (r * size + c) as usize)
    }
}

#[derive(Default)]
struct Level {
    task: Option<(u32, Task<ChunkMeshes>)>,
    /// Показанные меши и версия участков, по которой они собраны.
    shown: Option<(u32, Vec<Entity>)>,
}

fn found_country(mut commands: Commands) {
    let task = AsyncComputeTaskPool::get().spawn(async { Country::new(ComputeTaskPool::get()) });
    commands.insert_resource(CountryTask(task));
}

fn take_country(mut commands: Commands, task: Option<ResMut<CountryTask>>) {
    if let Some(country) = task.and_then(|mut task| check_ready(&mut task.0)) {
        commands.remove_resource::<CountryTask>();
        commands.insert_resource(GameCountry(Arc::new(country)));
    }
}

/// Попросили другой город: убрать прежний и начать строить новый.
#[allow(clippy::too_many_arguments)]
fn start(
    mut commands: Commands,
    mut wanted: MessageReader<ShowCity>,
    (country, assets): (Res<GameCountry>, Res<CityAssets>),
    active: Option<Res<ActiveCity>>,
    time: Res<Time<Real>>,
    prefs: Res<Preferences>,
    mut stage: ResMut<NextState<CityStage>>,
    mut motion: ResMut<Motion>,
) {
    let Some(&ShowCity(id)) = wanted.read().last() else {
        return;
    };
    if usize::from(id.0) >= country.0.cities.len() {
        warn!("нет города {}", id.0);
        return;
    }
    if let Some(active) = active {
        if active.id == id {
            return;
        }
        // незаконченные задачи отменяются вместе с `ActiveCity`
        commands.entity(active.root).despawn();
    }
    motion.clear();
    let first = fades(prefs.quality)
        .iter()
        .take_while(|f| f.is_none())
        .count();
    let library = Arc::new(Library::new(assets.catalog.clone(), &assets.folder, first));
    let (world, catalog) = (country.0.clone(), assets.catalog.clone());
    let plan =
        AsyncComputeTaskPool::get().spawn(async move { CityPlan::new(&world, &catalog, id) });
    let root = (
        Name::new(tr!("Город")),
        Transform::default(),
        Visibility::default(),
    );
    let root = commands.spawn(root).id();
    commands.insert_resource(ActiveCity {
        id,
        started: time.elapsed_secs(),
        quality: prefs.quality,
        requested_from: None,
        root,
        library,
        plan_task: Some(plan),
        plan: None,
        overrides: Arc::default(),
        slots: Arc::default(),
        rigged: vec![false; MODELS],
        player_signs: Vec::new(),
        ground_tasks: Vec::new(),
        chunks: Vec::new(),
        progress: (0, 0),
        settled: 0,
    });
    stage.set(CityStage::Loading);
}

/// План готов: поставить камеру и раздать задачи земли.
fn take_plan(
    active: Option<ResMut<ActiveCity>>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
    view: Option<Res<super::StartView>>,
) {
    let Some(mut active) = active else { return };
    let Some(plan) = active.plan_task.as_mut().and_then(check_ready) else {
        return;
    };
    active.plan_task = None;
    let plan = Arc::new(plan);
    **camera = match view {
        Some(view) => view.0,
        None => Transform::from_translation(plan.start + Vec3::new(0.0, 60.0, 130.0))
            .looking_at(plan.start + Vec3::Y * 20.0, Vec3::Y),
    };

    let pool = AsyncComputeTaskPool::get();
    for tile in ground::tiles(&plan) {
        let plan = plan.clone();
        active
            .ground_tasks
            .push(pool.spawn(async move { ground::build_tile(&plan, tile) }));
    }
    let detailed = active.quality.detailed();
    for &(at, radius) in &plan.mountains {
        active
            .ground_tasks
            .push(pool.spawn(async move { ground::mountain(at, radius, detailed) }));
    }
    active.slots = Arc::new(Slots::new(&plan));
    let n = chunk::per_side(plan.size);
    active.chunks = (0..n * n).map(|_| Chunk::default()).collect();
    active.progress = (0, active.ground_tasks.len() + active.chunks.len());
    active.plan = Some(plan);
}

/// Какие уровни кусков нужны: дальний всем, подробные — рядом с камерой. Лишние убрать.
#[allow(clippy::too_many_arguments)]
fn request(
    mut commands: Commands,
    active: Option<ResMut<ActiveCity>>,
    buildings: Res<PlayerBuildings>,
    hidden: Res<HiddenLot>,
    country: Res<GameCountry>,
    camera: Single<&Transform, With<Camera3d>>,
    stage: Res<State<CityStage>>,
    mut motion: ResMut<Motion>,
) {
    let Some(mut active) = active else { return };
    let active = &mut *active;
    let Some(plan) = active.plan.clone() else {
        return;
    };

    if buildings.is_changed() || hidden.is_changed() || active.requested_from.is_none() {
        let motion = (*stage.get() == CityStage::Ready).then_some(&mut *motion);
        place_buildings(active, &plan, &buildings, hidden.0, &country.0, motion);
    } else if active.requested_from == Some(camera.translation)
        || active.quality == Quality::Minimal
    {
        return;
    }
    active.requested_from = Some(camera.translation);
    let quality = active.quality;
    let fades = fades(quality);
    for (index, chunk) in active.chunks.iter_mut().enumerate() {
        let index = index as u32;
        let far = chunk::center(&plan, index).distance(camera.translation);
        for (number, level) in chunk.levels.iter_mut().enumerate() {
            let reach = match fades.get(number) {
                Some(Some((_, end))) => *end,
                Some(None) => continue,
                None => f32::INFINITY,
            };
            if far > reach + KEEP {
                level.task = None;
                for entity in level.shown.take().into_iter().flat_map(|(_, e)| e) {
                    commands.entity(entity).despawn();
                }
            }
            let version = match (&level.task, &level.shown) {
                (Some((version, _)), _) | (None, Some((version, _))) => Some(*version),
                (None, None) => None,
            };
            if far < reach + AHEAD && version != Some(chunk.version) {
                let (plan, library) = (plan.clone(), active.library.clone());
                let (overrides, slots) = (active.overrides.clone(), active.slots.clone());
                let task = AsyncComputeTaskPool::get().spawn(async move {
                    chunk::build(&plan, &library, &overrides, &slots, index, number, quality)
                });
                level.task = Some((chunk.version, task));
            }
        }
    }
}

/// Разложить здания игрока по клеткам и пометить куски, где что-то изменилось. `motion` есть, когда
/// город уже виден и стройку стоит показать.
fn place_buildings(
    active: &mut ActiveCity,
    plan: &CityPlan,
    buildings: &PlayerBuildings,
    hidden: Option<di_core::PlotId>,
    country: &Country,
    motion: Option<&mut Motion>,
) {
    let city = country.city(active.id);
    let first = city.first_plot.index();
    let (mut overrides, mut signs) = (Overrides::new(), Vec::new());
    for building in &buildings.0 {
        if country.city_of(building.plot) != Some(active.id) {
            continue;
        }
        let (x, z) = city.plot_center(building.plot);
        let at = Vec3::new(x as f32, 0.0, z as f32);
        let (items, sign) = building.items(&active.library.catalog, at);
        overrides.insert(building.plot.index() - first, items);
        signs.push(sign);
    }
    if let Some(plot) = hidden.filter(|&p| country.city_of(p) == Some(active.id)) {
        overrides.insert(plot.index() - first, Default::default());
    }
    let old = std::mem::replace(&mut active.overrides, Arc::new(overrides));
    let new = &active.overrides;
    let mut cells: Vec<usize> = old
        .keys()
        .chain(new.keys())
        .copied()
        .filter(|cell| old.get(cell) != new.get(cell))
        .collect();
    cells.sort_unstable();
    cells.dedup();
    active.slots = Arc::new(active.slots.renew(plan, new, &cells));
    if let Some(motion) = motion {
        let main = |lots: &Overrides, cell| Some(lots.get(&cell)?.models.first()?.model);
        let fresh: Vec<_> = cells
            .iter()
            .filter_map(|&cell| {
                let model = main(new, cell)?;
                let same = main(&old, cell) == Some(model);
                Some((cell, if same { Event::Grow } else { Event::Appear }))
            })
            .collect();
        for &(cell, event) in fresh.iter().filter(|_| fresh.len() <= SHOW) {
            if event == Event::Appear {
                active.wake(motion, cell, Event::Hidden, 0.0);
            }
            let chunk = chunk::of_cell(plan.size, cell) as usize;
            active.chunks[chunk].fresh.push((cell, event));
        }
    }
    let mut changed: Vec<u32> = cells
        .iter()
        .map(|&cell| chunk::of_cell(plan.size, cell))
        .collect();
    changed.dedup();
    changed.sort_unstable();
    changed.dedup();
    for chunk in changed {
        active.chunks[chunk as usize].version += 1;
    }
    active.player_signs = signs;
}

/// Готовые куски — в мир, понемногу за кадр.
fn take_chunks(
    mut commands: Commands,
    active: Option<ResMut<ActiveCity>>,
    materials: Res<CityMaterials>,
    mut meshes: ResMut<Assets<Mesh>>,
    stage: Res<State<CityStage>>,
    mut motion: ResMut<Motion>,
) {
    let Some(mut active) = active else { return };
    let active = &mut *active;
    let Some(plan) = active.plan.clone() else {
        return;
    };
    let mut awake = Vec::new();
    let loading = *stage.get() == CityStage::Loading;
    let mut left = if loading {
        PER_FRAME_LOADING
    } else {
        PER_FRAME
    };
    for (index, chunk) in active.chunks.iter_mut().enumerate() {
        let mut changed = false;
        // сначала дальний уровень: он закрывает дыры
        for level in chunk.levels.iter_mut().rev() {
            if left == 0 {
                break;
            }
            let Some((version, task)) = &mut level.task else {
                continue;
            };
            let Some(built) = check_ready(task) else {
                continue;
            };
            let version = *version;
            level.task = None;
            left -= 1;
            changed = true;
            active.settled = 0;
            for entity in level.shown.take().into_iter().flat_map(|(_, e)| e) {
                commands.entity(entity).despawn();
            }
            for model in built.rigs {
                let known = &mut active.rigged[usize::from(model.0)];
                if let Some(rig) = active.library.rig(model).filter(|_| !*known) {
                    *known = true;
                    motion.rig(model, rig);
                }
            }
            for (actor, rows) in built.actors {
                motion.place(actor, rows);
            }
            let at = Transform::from_translation(chunk::center(&plan, index as u32));
            let mut shown = Vec::new();
            for (mesh, material, shadow) in [
                (built.opaque, &materials.opaque, true),
                (built.clear, &materials.clear, false),
            ] {
                let Some((mesh, aabb)) = mesh else { continue };
                let mesh = meshes.add(mesh);
                let mut entity = commands.spawn(part(mesh, material, at, aabb));
                entity.insert(ChildOf(active.root));
                if !shadow {
                    entity.insert(NotShadowCaster);
                }
                shown.push(entity.id());
            }
            level.shown = Some((version, shown));
        }
        if changed {
            set_ranges(&mut commands, chunk, fades(active.quality));
            let current = |l: &Level| {
                l.task.is_none() && l.shown.as_ref().is_none_or(|s| s.0 == chunk.version)
            };
            if chunk.levels.iter().all(current) {
                awake.append(&mut chunk.fresh);
            }
        }
    }
    for (cell, event) in awake {
        active.wake(&mut motion, cell, event, 0.0);
        if event == Event::Appear {
            for near in ActiveCity::around(&plan, cell) {
                active.wake(&mut motion, near, Event::Hover, 0.25);
            }
        }
    }
}

fn part(
    mesh: Handle<Mesh>,
    material: &Handle<CityMaterial>,
    at: Transform,
    aabb: Aabb,
) -> impl Bundle {
    (Mesh3d(mesh), MeshMaterial3d(material.clone()), at, aabb)
}

/// Самый подробный из готовых уровней рисуется вплотную к камере, остальные — со своей границы.
fn set_ranges(commands: &mut Commands, chunk: &Chunk, fades: Fades) {
    let mut from = 0.0..0.0;
    let ready: Vec<usize> = (0..LEVELS)
        .filter(|&i| chunk.levels[i].shown.is_some())
        .collect();
    for (n, &level) in ready.iter().enumerate() {
        // граница двух соседних готовых уровней — у более грубого из них
        let to = match ready.get(n + 1) {
            Some(&next) => {
                let (start, end) = fades[next - 1].expect("переход между включёнными уровнями");
                start..end
            }
            None => f32::MAX..f32::MAX,
        };
        let range = VisibilityRange {
            start_margin: from,
            end_margin: to.clone(),
            use_aabb: false,
        };
        from = to;
        for &entity in chunk.levels[level].shown.iter().flat_map(|(_, e)| e) {
            commands.entity(entity).insert(range.clone());
        }
    }
}

fn take_ground(
    mut commands: Commands,
    active: Option<ResMut<ActiveCity>>,
    materials: Res<CityMaterials>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let Some(mut active) = active else { return };
    let root = active.root;
    let before = active.ground_tasks.len();
    let mut left = PER_FRAME_LOADING;
    active.ground_tasks.retain_mut(|task| {
        if left == 0 {
            return true;
        }
        let Some(built) = check_ready(task) else {
            return true;
        };
        left -= 1;
        if let Some(GroundMesh { at, mesh, aabb }) = built {
            let at = Transform::from_translation(at);
            let mesh = meshes.add(mesh);
            commands
                .spawn(part(mesh, &materials.opaque, at, aabb))
                .insert(ChildOf(root));
        }
        false
    });
    if active.ground_tasks.len() != before {
        active.settled = 0;
    }
}

/// Город готов, когда показано всё, что нужно с этого места, и видеокарта приняла меши.
fn finish(
    active: Option<ResMut<ActiveCity>>,
    time: Res<Time<Real>>,
    shaders: Res<PendingShaders>,
    stage: Res<State<CityStage>>,
    mut next: ResMut<NextState<CityStage>>,
) {
    const SETTLE: u32 = 8;
    let Some(mut active) = active else { return };
    if *stage.get() == CityStage::Ready || active.plan.is_none() {
        return;
    }
    let far = active
        .chunks
        .iter()
        .filter(|c| c.levels[LEVELS - 1].shown.is_some());
    let total = active.progress.1;
    let ground = total - active.chunks.len() - active.ground_tasks.len();
    active.progress.0 = far.count() + ground;
    let mut levels = active.chunks.iter().flat_map(|c| &c.levels);
    let busy = !active.ground_tasks.is_empty() || levels.any(|l| l.task.is_some());
    if busy || active.progress.0 < total {
        return;
    }
    if shaders.0.load(Ordering::Relaxed) > 0 {
        active.settled = 0;
        return;
    }
    active.settled += 1;
    if active.settled > SETTLE {
        let seconds = time.elapsed_secs() - active.started;
        let name = active.plan.as_ref().map_or("", |p| p.name.as_str());
        info!("{name}: город построен за {seconds:.2} с");
        next.set(CityStage::Ready);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lighter_presets_drop_near_levels_but_keep_the_far_city() {
        for (quality, levels) in [
            (Quality::High, 3),
            (Quality::Medium, 3),
            (Quality::Low, 2),
            (Quality::Minimal, 1),
        ] {
            let transitions = fades(quality);
            let first = transitions.iter().take_while(|f| f.is_none()).count();
            assert_eq!(LEVELS - first, levels);
            let mut previous = 0.;
            for transition in &transitions[first..] {
                let (start, end) = transition.unwrap();
                assert!(previous < start && start < end);
                previous = end;
            }
        }
    }
}
