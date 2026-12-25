//! Снимки-листы: виды по клеткам с подписями.

use bevy::{
    camera::ScalingMode,
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk},
};

use crate::{
    Args, Library, Materials, Stage,
    catalog::{Catalog, Model},
};

const COLS: usize = 6;
const ROWS: usize = 4;
/// Сторона клетки в мире; вид вписывается в неё целиком.
const CELL: Vec2 = Vec2::new(16.0, 13.5);

pub struct SheetsPlugin;

impl Plugin for SheetsPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(Color::srgb(0.62, 0.74, 0.86)))
            .insert_resource(GlobalAmbientLight {
                brightness: 600.0,
                ..default()
            })
            .add_systems(Startup, setup)
            .add_systems(OnEnter(Stage::Ready), plan)
            .add_systems(Update, turn_pages.run_if(resource_exists::<Pages>));
    }
}

/// Клетка листа: вид, уровень детализации и подпись.
struct Cell {
    model: Model,
    level: usize,
    title: String,
}

#[derive(Resource)]
struct Pages {
    name: String,
    cells: Vec<Cell>,
    page: usize,
    /// Когда показан лист; `None` — ещё не показан.
    since: Option<f32>,
    shot: bool,
}

#[derive(Component)]
struct OnPage;

/// Камера смотрит на фасад (+Z) справа сверху.
fn view() -> Quat {
    Transform::from_xyz(0.55, 0.5, 1.0)
        .looking_at(Vec3::ZERO, Vec3::Y)
        .rotation
}

fn setup(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::Fixed {
                width: CELL.x * COLS as f32,
                height: CELL.y * ROWS as f32,
            },
            far: 2000.0,
            ..OrthographicProjection::default_3d()
        }),
        Transform::from_rotation(view()).with_translation(view() * Vec3::Z * 500.0),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 9000.0,
            ..default()
        },
        Transform::from_xyz(-0.4, 1.0, 0.9).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

fn plan(mut commands: Commands, catalog: Res<Catalog>, args: Res<Args>) {
    let name = args.sheets.clone().expect("листы заказаны");
    let models = catalog
        .models
        .iter()
        .filter(|m| args.only.is_empty() || args.only.contains(&m.id));
    let cell = |m: &Model, level: usize| Cell {
        model: m.clone(),
        level,
        title: format!("{}  {}", m.id, m.tris[level]),
    };
    let cells = match name.as_str() {
        "near" => models.map(|m| cell(m, 0)).collect(),
        "lod1" => models.map(|m| cell(m, 1)).collect(),
        "lod2" => models.map(|m| cell(m, 2)).collect(),
        "compare" => models
            .flat_map(|m| (0..3).map(move |l| cell(m, l)))
            .collect(),
        // серии косметики перекрашивают любое здание
        "series" => models
            .flat_map(|m| {
                catalog.series.iter().map(move |(id, s)| {
                    let mut model = m.clone();
                    model.pal = s.pal.clone();
                    model.id.clone_from(&m.id);
                    Cell {
                        title: format!("{} {id}", m.id),
                        model,
                        level: 0,
                    }
                })
            })
            .collect(),
        other => panic!("--sheets {other}: near, lod1, lod2, compare или series"),
    };
    std::fs::create_dir_all(&args.shots).expect("папка снимков");
    commands.insert_resource(Pages {
        name,
        cells,
        page: 0,
        since: None,
        shot: false,
    });
}

#[allow(clippy::too_many_arguments)]
fn turn_pages(
    mut commands: Commands,
    mut pages: ResMut<Pages>,
    mut looks: ResMut<Materials>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    catalog: Res<Catalog>,
    library: Res<Library>,
    args: Res<Args>,
    time: Res<Time<Real>>,
    old: Query<Entity, With<OnPage>>,
    mut exit: MessageWriter<AppExit>,
) {
    if pages.shot {
        return;
    }
    let now = time.elapsed_secs();
    // ждём сборку шейдеров: сначала всех, потом — для новых сочетаний (прозрачность, палитры)
    let settle = if pages.page == 0 { 4.0 } else { 1.0 };
    let Some(since) = pages.since else {
        pages.since = Some(now);
        old.iter().for_each(|e| commands.entity(e).despawn());
        let from = pages.page * COLS * ROWS;
        if from >= pages.cells.len() {
            exit.write(AppExit::Success);
            return;
        }
        for (i, cell) in pages.cells[from..].iter().take(COLS * ROWS).enumerate() {
            let (col, row) = (i % COLS, i / COLS);
            let at = Vec2::new(
                (col as f32 + 0.5 - COLS as f32 / 2.0) * CELL.x,
                (ROWS as f32 / 2.0 - row as f32 - 0.5) * CELL.y,
            );
            spawn(
                &mut commands,
                &catalog,
                &library,
                &mut looks,
                &mut materials,
                &mut images,
                cell,
                at,
            );
            commands.spawn((
                OnPage,
                Text::new(cell.title.clone()),
                TextFont {
                    font_size: FontSize::Px(13.0),
                    ..default()
                },
                TextColor(Color::BLACK),
                Node {
                    position_type: PositionType::Absolute,
                    left: percent(col as f32 * 100.0 / COLS as f32 + 0.4),
                    top: percent(row as f32 * 100.0 / ROWS as f32 + 0.4),
                    max_width: percent(100.0 / COLS as f32 - 0.8),
                    ..default()
                },
            ));
        }
        return;
    };
    if now - since > settle {
        pages.shot = true;
        let path = args
            .shots
            .join(format!("{}-{:02}.png", pages.name, pages.page + 1));
        println!("{}", path.display());
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(path))
            .observe(|_: On<ScreenshotCaptured>, mut pages: ResMut<Pages>| {
                pages.page += 1;
                pages.since = None;
                pages.shot = false;
            });
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn(
    commands: &mut Commands,
    catalog: &Catalog,
    library: &Library,
    looks: &mut Materials,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    cell: &Cell,
    at: Vec2,
) {
    let model = &cell.model;
    let placed = model.assemble(44.0);
    let grown =
        placed.last().map_or(0.0, |p| p.y) - model.assemble(0.0).last().map_or(0.0, |p| p.y);
    let (lo, hi) = (model.min, model.max + Vec3::Y * grown);
    // вписать габарит в клетку по его проекции на экран
    let (right, up) = (view() * Vec3::X, view() * Vec3::Y);
    let size = hi - lo;
    let span = Vec2::new(right.abs().dot(size), up.abs().dot(size));
    let scale = ((CELL.x - 0.8) / span.x).min((CELL.y - 2.2) / span.y);
    let center = right * at.x + up * (at.y - 0.7);
    let root = Transform::from_translation(center - (lo + hi) / 2.0 * scale)
        .with_scale(Vec3::splat(scale));
    commands
        .spawn((OnPage, root, Visibility::default()))
        .with_children(|parent| {
            for p in placed {
                let transform =
                    Transform::from_xyz(0.0, p.y, 0.0).with_rotation(Quat::from_rotation_y(p.turn));
                if cell.level == 0 {
                    for key in &model.parts {
                        let name = format!("{}_{}_{key}", model.id, p.seg);
                        let Some(mesh) = library.meshes.get(&name) else {
                            continue;
                        };
                        if catalog.keys[key].hidden {
                            continue;
                        }
                        parent.spawn((
                            Mesh3d(mesh.clone()),
                            MeshMaterial3d(looks.near(materials, catalog, model, key)),
                            transform,
                        ));
                    }
                } else {
                    let name = format!("{}_{}_lod{}", model.id, p.seg, cell.level);
                    let Some(mesh) = library.meshes.get(&name) else {
                        continue;
                    };
                    parent.spawn((
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d(looks.far(materials, images, catalog, model)),
                        transform,
                    ));
                }
            }
        });
}
