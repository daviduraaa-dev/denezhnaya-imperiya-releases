//! Живые модели: тот же код и шейдер, что в игре. Листы снимаются в нескольких фазах движения,
//! а без снимков окно просто показывает, как всё двигается.

use std::{path::Path, sync::Arc};

use bevy::{
    camera::ScalingMode,
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk},
};
use di_game::toon::{
    build::{Builder, Placement},
    catalog::{Catalog, ModelId},
    models::Library,
    motion::{self, Event, Motion},
    surface::{CityMaterials, SurfacePlugin},
};

use crate::Args;

/// Секунд от запуска до первого снимка.
const WARMUP: f32 = 8.0;
/// Листы висят над морем: всё, что ниже его уровня, игра из мешей выбрасывает.
const LIFT: Vec3 = Vec3::new(0.0, 300.0, 0.0);
const CELL: Vec2 = Vec2::new(16.0, 13.5);

pub struct ToonPlugin;

#[derive(Resource)]
struct Show {
    library: Library,
    models: Vec<ModelId>,
    page: usize,
    /// Показанный лист и который его снимок ждёт; `None` — лист ещё не собран.
    shown: Option<usize>,
    wait: u32,
    frames: u32,
}

#[derive(Component)]
struct OnPage;

impl Plugin for ToonPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(SurfacePlugin)
            .insert_resource(ClearColor(Color::srgb(0.62, 0.74, 0.86)))
            .insert_resource(GlobalAmbientLight {
                brightness: 600.0,
                ..default()
            })
            .add_systems(Startup, setup)
            .add_systems(Update, (keys, turn_pages).chain());
    }
}

fn view() -> Quat {
    Transform::from_xyz(0.55, 0.5, 1.0)
        .looking_at(Vec3::ZERO, Vec3::Y)
        .rotation
}

fn setup(
    mut commands: Commands,
    args: Res<Args>,
    mut motion: ResMut<Motion>,
    mut materials: ResMut<Assets<di_game::toon::surface::CityMaterial>>,
) {
    let assets: &Path = &args.assets;
    let catalog = Catalog::read(assets).expect("каталог");
    let models = (0..catalog.models.len() as u16)
        .map(ModelId)
        .filter(|&id| args.only.is_empty() || args.only.contains(&catalog.model(id).id))
        .collect();
    commands.insert_resource(CityMaterials::new(
        &mut materials,
        &catalog,
        &motion,
        Handle::default(),
    ));
    commands.insert_resource(Show {
        library: Library::new(Arc::new(catalog), assets, 0),
        models,
        page: 0,
        shown: None,
        wait: 0,
        frames: 0,
    });
    // камера ортогональная и далеко, а движение нужно полное
    motion.fade = (1e6, 2e6);
    let (cols, rows) = args.grid;
    commands.spawn((
        Camera3d::default(),
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::Fixed {
                width: CELL.x * cols as f32,
                height: CELL.y * rows as f32,
            },
            far: 2000.0,
            ..OrthographicProjection::default_3d()
        }),
        Transform::from_rotation(view()).with_translation(LIFT + view() * Vec3::Z * 500.0),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 9000.0,
            ..default()
        },
        Transform::from_xyz(-0.4, 1.0, 0.9).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

/// Стрелки листают, пробел — «здание построили», Enter — «по зданию щёлкнули».
fn keys(
    input: Res<ButtonInput<KeyCode>>,
    args: Res<Args>,
    mut show: ResMut<Show>,
    mut motion: ResMut<Motion>,
) {
    let count = args.grid.0 * args.grid.1;
    let pages = show.models.len().div_ceil(count).max(1);
    let step = if input.just_pressed(KeyCode::ArrowRight) {
        1
    } else if input.just_pressed(KeyCode::ArrowLeft) {
        pages - 1
    } else {
        0
    };
    if step > 0 {
        show.page = (show.page + step) % pages;
        show.shown = None;
    }
    for (key, event) in [
        (KeyCode::Space, Event::Appear),
        (KeyCode::Enter, Event::Click),
    ] {
        if input.just_pressed(key) {
            for actor in 1..=count as u32 {
                motion.event(actor, event, 0.0);
            }
        }
    }
}

fn place(library: &Library, id: ModelId, at: Vec2) -> Placement {
    let model = library.catalog.model(id);
    let (_, height) = model.assemble(44.0);
    let (middle, half) = model.footprint();
    let (right, up) = (view() * Vec3::X, view() * Vec3::Y);
    let size = Vec3::new(half.x * 2.0, height, half.y * 2.0);
    let span = Vec2::new(right.abs().dot(size), up.abs().dot(size));
    // запас сверху — на прыжки и дым
    let scale = ((CELL.x - 1.6) / span.x).min((CELL.y - 3.4) / span.y);
    let center = LIFT + right * at.x + up * (at.y - 1.0);
    Placement {
        model: id,
        at: center - Vec3::new(middle.x, height / 2.0, middle.y) * scale,
        turn: 0.0,
        scale,
        body: 44.0,
        pal: None,
        outline: false,
        paint: None,
        small: false,
    }
}

#[allow(clippy::too_many_arguments)]
fn turn_pages(
    mut commands: Commands,
    mut show: ResMut<Show>,
    mut motion: ResMut<Motion>,
    mut meshes: ResMut<Assets<Mesh>>,
    materials: Res<CityMaterials>,
    (args, time): (Res<Args>, Res<Time<Real>>),
    old: Query<Entity, With<OnPage>>,
    mut exit: MessageWriter<AppExit>,
) {
    let show = &mut *show;
    show.frames += 1;
    let (cols, rows) = args.grid;
    let Some(shot) = show.shown else {
        old.iter().for_each(|e| commands.entity(e).despawn());
        let from = show.page * cols * rows;
        if from >= show.models.len() {
            exit.write(AppExit::Success);
            return;
        }
        for (i, &id) in show.models[from..].iter().take(cols * rows).enumerate() {
            let (col, row) = (i % cols, i / cols);
            let at = Vec2::new(
                (col as f32 + 0.5 - cols as f32 / 2.0) * CELL.x,
                (rows as f32 / 2.0 - row as f32 - 0.5) * CELL.y,
            );
            let library = &show.library;
            let place = place(library, id, at);
            let actor = if args.still { 0 } else { i as u32 + 1 };
            let mut out = Builder::default();
            out.model(library, &place, Vec3::ZERO, args.level, actor);
            let rig = library.rig(id).expect("модель прочитана");
            if actor != 0 {
                motion.rig(id, rig);
                motion.place(actor, motion::rows(&library.catalog, &place, rig, 0));
            }
            for (part, material) in [
                (out.opaque, &materials.opaque),
                (out.clear, &materials.clear),
            ] {
                if let Some((mesh, aabb)) = part.into_mesh() {
                    commands.spawn((
                        OnPage,
                        Mesh3d(meshes.add(mesh)),
                        MeshMaterial3d(material.clone()),
                        aabb,
                    ));
                }
            }
            commands.spawn((
                OnPage,
                Text::new(library.catalog.model(id).id.clone()),
                TextFont {
                    font_size: FontSize::Px(13.0),
                    ..default()
                },
                TextColor(Color::BLACK),
                Node {
                    position_type: PositionType::Absolute,
                    left: percent(col as f32 * 100.0 / cols as f32 + 0.4),
                    top: percent(row as f32 * 100.0 / rows as f32 + 0.4),
                    ..default()
                },
            ));
        }
        show.shown = Some(0);
        show.wait = 12;
        motion.freeze = args.sheets.as_ref().map(|_| args.times[0]);
        return;
    };
    if args.sheets.is_none() || show.wait == u32::MAX {
        return;
    }
    show.wait = show.wait.saturating_sub(1);
    // сборка шейдеров идёт в фоне и ошибок до её конца не показывает
    if show.wait > 0 || time.elapsed_secs() < WARMUP {
        return;
    }
    show.wait = u32::MAX;
    let path = args
        .shots
        .join(format!("toon-{:02}-{}.png", show.page + 1, shot + 1));
    println!("{}", path.display());
    std::fs::create_dir_all(&args.shots).expect("папка снимков");
    commands
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(path))
        .observe(
            |_: On<ScreenshotCaptured>,
             args: Res<Args>,
             mut show: ResMut<Show>,
             mut motion: ResMut<Motion>| {
                let next = show.shown.map_or(0, |s| s + 1);
                if let Some(&time) = args.times.get(next) {
                    motion.freeze = Some(time);
                    show.shown = Some(next);
                    show.wait = 4;
                } else {
                    show.page += 1;
                    show.shown = None;
                }
            },
        );
}
