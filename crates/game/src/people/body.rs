//! Показ горожан. Человек — одна сущность с одним мешем: сетки всех костей склеены, а гнёт их вершинный
//! шейдер `people.wesl` по матрицам из общего буфера. Меши разных людей рисуются одним материалом,
//! поэтому видеокарта получает их пачкой. Позы считаются только видимым, вдали — реже.

use std::{collections::HashMap, sync::Arc};

use bevy::{
    asset::{RenderAssetUsages, embedded_asset},
    camera::{
        primitives::Aabb,
        visibility::{ViewVisibility, VisibilitySystems},
    },
    light::{NotShadowCaster, SimulationLightSystems},
    mesh::{
        Indices, MeshAttributeCompressionFlags, MeshCompressionArgs, MeshTag, PrimitiveTopology,
    },
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::{
        ExtractSchedule, MainWorld, Render, RenderApp, RenderSystems,
        render_asset::RenderAssets,
        render_resource::AsBindGroup,
        renderer::RenderQueue,
        storage::{GpuShaderBuffer, ShaderBuffer},
    },
    shader::ShaderRef,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};

use super::{
    pack::{Citizens, LEVELS, Person, Shape},
    pose::{Player, ROWS},
};

/// Людей одновременно, вместе с работниками.
pub const PEOPLE: usize = 1400;
/// Новых людей в кадр: столько мешей передаётся на видеокарту без заметной задержки.
const PER_FRAME: usize = 2;
/// Столько разных людей держать в памяти; лишние, которых сейчас нет в городе, забываются.
const LOOKS: usize = 260;

pub type PeopleMaterial = ExtendedMaterial<StandardMaterial, Bend>;

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct Bend {
    #[storage(100, read_only, visibility(vertex))]
    bones: Handle<ShaderBuffer>,
}

const SHADER: &str = "embedded://di_game/people/people.wesl";

impl MaterialExtension for Bend {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    /// Тень машет руками вместе с человеком.
    fn prepass_vertex_shader() -> ShaderRef {
        SHADER.into()
    }
}

/// Границы подробности и показа, стады от камеры; зависят от качества графики.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reach {
    /// Полная модель ближе первого числа, упрощённая — ближе второго, дальше — самая простая, без тени.
    pub near: [f32; LEVELS - 1],
    /// Дальше человека не видно.
    pub view: f32,
}

struct Look {
    person: Arc<Person>,
    meshes: [Handle<Mesh>; LEVELS],
}

type Loaded = Result<(Person, [Mesh; LEVELS]), String>;

/// Горожане города: кто загружен, их матрицы и свободные места в буфере.
#[derive(Resource)]
pub struct People {
    pub citizens: Arc<Citizens>,
    pub reach: Reach,
    material: Handle<PeopleMaterial>,
    buffer: Handle<ShaderBuffer>,
    looks: HashMap<usize, Look>,
    tasks: HashMap<usize, Task<Loaded>>,
    rows: Vec<Vec4>,
    free: Vec<u32>,
    camera: Vec3,
}

impl People {
    /// Город выгружен: недоделанное не нужно. Готовые модели остаются — люди во всех городах одни и те же,
    /// а лишние сверх `LOOKS` убирает `detail`. Сущности убирает тот, кто их создал.
    pub fn clear(&mut self) {
        self.tasks.clear();
    }

    /// Поставить человека; `grow` — доля роста, `None` — мест больше нет. Виден он станет, когда модель распакуется.
    pub fn spawn(
        &mut self,
        commands: &mut Commands,
        root: Entity,
        look: usize,
        grow: f32,
        player: Player,
        at: Transform,
    ) -> Option<Entity> {
        let slot = self.free.pop()?;
        let body = Body {
            look,
            slot,
            player,
            person: None,
            level: None,
            grow,
            wait: 0,
        };
        let entity = commands.spawn((
            body,
            ChildOf(root),
            at,
            Rows {
                rows: [Vec4::ZERO; ROWS],
                fresh: false,
            },
            Visibility::Hidden,
            MeshMaterial3d(self.material.clone()),
            MeshTag::new(slot),
            // с запасом на прыжок, инструмент и поднятые руки
            Aabb::from_min_max(Vec3::new(-3.0, -0.3, -3.0), Vec3::new(3.0, 8.0, 3.0)),
        ));
        Some(entity.id())
    }
}

#[derive(Component)]
pub struct Body {
    pub look: usize,
    pub player: Player,
    /// Появляется и исчезает у двери: доля роста.
    pub grow: f32,
    slot: u32,
    person: Option<Arc<Person>>,
    level: Option<usize>,
    /// Кадров до следующей позы: вдали позы считаются реже.
    wait: u32,
}

impl Body {
    /// Прошло `dt` секунд: пройденный путь, стады, и закончился ли одноразовый клип.
    pub fn advance(&mut self, dt: f32) -> (f32, bool) {
        match &self.person {
            Some(person) => self.player.advance(person, dt),
            None => (0.0, false),
        }
    }

    pub fn ready(&self) -> bool {
        self.person.is_some()
    }
}

/// Позы: после движения людей и проверки видимости.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PoseSystems;

pub struct BodyPlugin {
    pub assets: std::path::PathBuf,
}

impl Plugin for BodyPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "people.wesl");
        app.add_plugins(MaterialPlugin::<PeopleMaterial>::default());
        // без файла горожан город просто пустой
        let citizens = match Citizens::read(&self.assets) {
            Ok(citizens) => citizens,
            Err(error) => {
                error!("горожане не загружены: {error}");
                return;
            }
        };
        let world = app.world_mut();
        let size = (PEOPLE * ROWS * size_of::<Vec4>()) as u64;
        let buffer = world
            .resource_mut::<Assets<ShaderBuffer>>()
            .add(ShaderBuffer::with_size(
                size,
                RenderAssetUsages::RENDER_WORLD,
            ));
        let material = world
            .resource_mut::<Assets<PeopleMaterial>>()
            .add(PeopleMaterial {
                base: StandardMaterial {
                    perceptual_roughness: 0.9,
                    reflectance: 0.3,
                    ..default()
                },
                extension: Bend {
                    bones: buffer.clone(),
                },
            });
        app.insert_resource(People {
            citizens: Arc::new(citizens),
            reach: Reach {
                near: [70.0, 180.0],
                view: 650.0,
            },
            material,
            buffer,
            looks: HashMap::new(),
            tasks: HashMap::new(),
            rows: vec![Vec4::ZERO; PEOPLE * ROWS],
            free: (0..PEOPLE as u32).rev().collect(),
            camera: Vec3::ZERO,
        })
        .add_observer(leave)
        .add_systems(
            PostUpdate,
            detail.before(VisibilitySystems::VisibilityPropagate),
        )
        .add_systems(
            PostUpdate,
            pose.in_set(PoseSystems)
                .after(VisibilitySystems::CheckVisibility)
                .after(SimulationLightSystems::CheckLightVisibility),
        );
        if let Some(render) = app.get_sub_app_mut(RenderApp) {
            render
                .init_resource::<Upload>()
                .add_systems(ExtractSchedule, extract)
                .add_systems(Render, upload.in_set(RenderSystems::PrepareResources));
        }
    }
}

/// Человека убрали — его место свободно.
fn leave(gone: On<Remove<Body>>, bodies: Query<&Body>, mut people: ResMut<People>) {
    if let Ok(body) = bodies.get(gone.entity) {
        people.free.push(body.slot);
    }
}

/// Распаковать появившихся людей в фоне и выбрать подробность по расстоянию.
fn detail(
    mut commands: Commands,
    mut people: ResMut<People>,
    mut meshes: ResMut<Assets<Mesh>>,
    camera: Single<&GlobalTransform, With<Camera3d>>,
    mut bodies: Query<(Entity, &mut Body, &mut Transform, &mut Visibility)>,
) {
    let people = &mut *people;
    people.camera = camera.translation();
    let mut left = PER_FRAME;
    let looks = &mut people.looks;
    people.tasks.retain(|&look, task| {
        if left == 0 {
            return true;
        }
        let Some(done) = check_ready(task) else {
            return true;
        };
        left -= 1;
        match done {
            Ok((person, three)) => {
                let person = Arc::new(person);
                let meshes = three.map(|m| meshes.add(m));
                looks.insert(look, Look { person, meshes });
            }
            Err(error) => error!("горожанин {error}"),
        }
        false
    });
    if looks.len() > LOOKS
        && let Some(look) = looks
            .iter()
            .find(|(_, l)| Arc::strong_count(&l.person) == 1)
            .map(|(&look, _)| look)
    {
        looks.remove(&look);
    }
    let reach = people.reach;
    for (entity, mut body, mut at, mut visibility) in &mut bodies {
        let far = at.translation.distance(people.camera);
        let shown = far < reach.view && body.grow > 0.02 && body.person.is_some();
        visibility.set_if_neq(if shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        let scale = Vec3::splat(body.grow.max(0.02));
        if at.scale != scale {
            at.scale = scale;
        }
        if far > reach.view {
            continue;
        }
        let Some(look) = people.looks.get(&body.look) else {
            // испорченная модель второй раз не читается: задача уже завершилась ошибкой
            if body.level.is_none() && !people.tasks.contains_key(&body.look) {
                let (citizens, look) = (people.citizens.clone(), body.look);
                let task = AsyncComputeTaskPool::get().spawn(async move {
                    let person = citizens.person(look)?;
                    let meshes = person.levels.each_ref().map(mesh);
                    Ok((person, meshes))
                });
                people.tasks.insert(look, task);
            }
            continue;
        };
        if body.person.is_none() {
            body.person = Some(look.person.clone());
        }
        // на границе подробность не мигает: обратно — на десятую ближе
        let edge = |i: usize| {
            let coarser = body.level.is_some_and(|l| l > i);
            reach.near[i] * if coarser { 0.9 } else { 1.0 }
        };
        let level = (0..LEVELS - 1)
            .find(|&i| far < edge(i))
            .unwrap_or(LEVELS - 1);
        if body.level != Some(level) {
            let mut entity = commands.entity(entity);
            entity.insert(Mesh3d(look.meshes[level].clone()));
            if level == LEVELS - 1 {
                entity.insert(NotShadowCaster);
            } else {
                entity.remove::<NotShadowCaster>();
            }
            body.level = Some(level);
        }
    }
}

fn mesh(shape: &Shape) -> Mesh {
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, shape.points.clone())
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, shape.normals.clone())
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_UV_0,
        shape
            .bones
            .iter()
            .map(|&b| [f32::from(b), 0.0])
            .collect::<Vec<_>>(),
    )
    .with_inserted_attribute(
        Mesh::ATTRIBUTE_COLOR,
        shape
            .colors
            .iter()
            .map(|c| {
                let [r, g, b] = c.map(|v| f32::from(v) / 255.0);
                [r, g, b, 1.0]
            })
            .collect::<Vec<_>>(),
    )
    .with_inserted_indices(Indices::U16(shape.indices.clone()));
    // координаты не сжимать: см. `toon::geometry::Triangles::into_mesh`
    let mut args = MeshCompressionArgs::regular();
    args.compress_attributes
        .remove(MeshAttributeCompressionFlags::COMPRESS_POSITION);
    if let Err(error) = mesh.compress_mesh(&args) {
        warn!("меш не сжат: {error:?}");
    }
    mesh
}

/// Позы видимых людей: вблизи каждый кадр, дальше — через кадр и через три.
fn pose(
    mut people: ResMut<People>,
    mut bodies: Query<(&mut Body, &ViewVisibility, &Transform, &mut Rows)>,
) {
    let camera = people.camera;
    let near = people.reach.near;
    bodies
        .par_iter_mut()
        .for_each(|(mut body, seen, at, mut rows)| {
            rows.fresh = false;
            if !seen.get() {
                body.wait = 0;
                return;
            }
            if body.wait > 0 {
                body.wait -= 1;
                return;
            }
            let far = at.translation.distance(camera);
            body.wait = match far {
                d if d < near[0] * 1.5 => 0,
                d if d < near[1] * 1.2 => 1,
                _ => 3,
            };
            let Some(person) = body.person.clone() else {
                return;
            };
            body.player.rows(&person, &mut rows.rows);
            rows.fresh = true;
        });
    for (body, _, _, rows) in &bodies {
        if rows.fresh {
            let start = body.slot as usize * ROWS;
            people.rows[start..start + ROWS].copy_from_slice(&rows.rows);
        }
    }
}

/// Матрицы одного человека, посчитанные своим потоком.
#[derive(Component)]
struct Rows {
    rows: [Vec4; ROWS],
    fresh: bool,
}

#[derive(Resource, Default)]
struct Upload {
    buffer: Option<AssetId<ShaderBuffer>>,
    rows: Vec<Vec4>,
}

fn extract(mut main: ResMut<MainWorld>, mut upload: ResMut<Upload>) {
    let world = &mut **main;
    // места выдаются с начала буфера: дальше последнего занятого передавать нечего
    let last = world
        .query::<&Body>()
        .iter(world)
        .map(|b| b.slot as usize + 1)
        .max()
        .unwrap_or(0);
    let Some(people) = world.get_resource::<People>() else {
        return;
    };
    upload.buffer = Some(people.buffer.id());
    upload.rows.clear();
    upload.rows.extend_from_slice(&people.rows[..last * ROWS]);
}

fn upload(
    upload: Res<Upload>,
    buffers: Res<RenderAssets<GpuShaderBuffer>>,
    queue: Res<RenderQueue>,
    mut bytes: Local<Vec<u8>>,
) {
    let buffer = upload.buffer.and_then(|id| buffers.get(id));
    let Some(buffer) = buffer.filter(|_| !upload.rows.is_empty()) else {
        return;
    };
    bytes.clear();
    bytes.extend(
        upload
            .rows
            .iter()
            .flat_map(|v| v.to_array())
            .flat_map(f32::to_le_bytes),
    );
    queue.write_buffer(&buffer.buffer, 0, &bytes);
}
