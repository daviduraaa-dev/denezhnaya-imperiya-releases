//! Город для проверки дальних моделей: здания всех видов по сетке, вблизи — части, дальше lod1 и lod2.
//! Меряет кадры и собственно пользу упрощения: запуск с `--no-lod` рисует всё полными моделями.

use bevy::{
    camera::visibility::VisibilityRange,
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk},
};

use crate::{Args, Library, Materials, Stage, catalog::Catalog};

/// Клетка застройки исходной игры с улицей (`Region.LOT` + дорога).
const CELL: f32 = 76.0;
/// Где полная модель сменяется упрощёнными.
const LOD1: f32 = 260.0;
const LOD2: f32 = 700.0;

pub struct CityPlugin;

impl Plugin for CityPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(ClearColor(Color::srgb(0.62, 0.74, 0.86)))
            .insert_resource(GlobalAmbientLight {
                brightness: 500.0,
                ..default()
            })
            .add_systems(OnEnter(Stage::Ready), build)
            .add_systems(Update, measure.run_if(in_state(Stage::Ready)));
    }
}

#[allow(clippy::too_many_arguments)]
fn build(
    mut commands: Commands,
    catalog: Res<Catalog>,
    library: Res<Library>,
    args: Res<Args>,
    mut looks: ResMut<Materials>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let n = args.city.expect("город заказан");
    let models: Vec<_> = catalog
        .models
        .iter()
        .filter(|m| ["house", "tower", "work"].contains(&m.kind.as_str()))
        .collect();
    let side = n as f32 * CELL;
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(side * 1.5, side * 1.5))),
        MeshMaterial3d(materials.add(Color::srgb(0.45, 0.46, 0.48))),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 9000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(-0.4, 1.0, 0.9).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.spawn((
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            far: 6000.0,
            ..default()
        }),
        Transform::from_xyz(0.0, 110.0, side * 0.5)
            .looking_at(Vec3::new(0.0, 0.0, side * 0.1), Vec3::Y),
    ));
    let (mut entities, mut tris) = (0usize, 0usize);
    for cell in 0..n * n {
        let model = models[(cell * 2_654_435_761) % models.len()];
        let at = Vec3::new(
            ((cell % n) as f32 + 0.5 - n as f32 / 2.0) * CELL,
            0.0,
            ((cell / n) as f32 + 0.5 - n as f32 / 2.0) * CELL,
        );
        let far = looks.far(&mut materials, &mut images, &catalog, model);
        for p in model.assemble(30.0 + (cell * 37 % 70) as f32) {
            let transform = Transform::from_translation(at + Vec3::Y * p.y)
                .with_rotation(Quat::from_rotation_y(p.turn));
            let mut put = |name: String, material: Handle<StandardMaterial>, from: f32, to: f32| {
                let Some(mesh) = library.meshes.get(&name) else {
                    return;
                };
                let mut e =
                    commands.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(material), transform));
                if !args.no_lod {
                    e.insert(VisibilityRange::abrupt(from, to));
                }
                entities += 1;
                tris += meshes
                    .get(mesh)
                    .and_then(|m| m.indices())
                    .map_or(0, |i| i.len() / 3);
            };
            for key in model.parts.iter().filter(|k| !catalog.keys[*k].hidden) {
                let material = looks.near(&mut materials, &catalog, model, key);
                put(format!("{}_{}_{key}", model.id, p.seg), material, 0.0, LOD1);
            }
            if !args.no_lod {
                put(
                    format!("{}_{}_lod1", model.id, p.seg),
                    far.clone(),
                    LOD1,
                    LOD2,
                );
                put(
                    format!("{}_{}_lod2", model.id, p.seg),
                    far.clone(),
                    LOD2,
                    1e6,
                );
            }
        }
    }
    println!("Город {n}×{n}: сущностей {entities}, треугольников во всех уровнях {tris}");
}

/// Прогреть, померить время кадра, снять и выйти.
fn measure(
    mut commands: Commands,
    time: Res<Time<Real>>,
    args: Res<Args>,
    mut start: Local<Option<f32>>,
    mut frames: Local<Vec<f32>>,
    mut done: Local<bool>,
) {
    let begin = *start.get_or_insert(time.elapsed_secs());
    let passed = time.elapsed_secs() - begin;
    if *done || passed < 6.0 {
        return;
    }
    frames.push(time.delta_secs() * 1000.0);
    if passed < 16.0 {
        return;
    }
    *done = true;
    frames.sort_by(f32::total_cmp);
    let average = frames.iter().sum::<f32>() / frames.len() as f32;
    println!(
        "{}: кадров/с {:.0}, кадр в среднем {average:.2} мс, 99% быстрее {:.2} мс",
        if args.no_lod {
            "без упрощения"
        } else {
            "с упрощением"
        },
        1000.0 / average,
        frames[frames.len() * 99 / 100]
    );
    std::fs::create_dir_all(&args.shots).expect("папка снимков");
    let path = args.shots.join(if args.no_lod {
        "city-full.png"
    } else {
        "city-lod.png"
    });
    commands
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(path))
        .observe(
            |_: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
                exit.write(AppExit::Success);
            },
        );
}
