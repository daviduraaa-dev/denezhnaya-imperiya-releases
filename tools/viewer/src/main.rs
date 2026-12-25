//! Проверка моделей `assets/` в Bevy.
//!
//! ```text
//! cargo run -- --check                  открыть каждый вид, сверить части с каталогом, выйти (код 1 при ошибках)
//! cargo run -- --sheets near            то же и снимки-листы всех видов в shots/ (near, lod1, lod2, compare, series)
//! cargo run -- --sheets near --only prpoop,h001
//! cargo run -- --toon                   окно с живыми моделями: стрелки листают, пробел и Enter — появление и щелчок
//! cargo run -- --sheets toon            снимки живых моделей в нескольких фазах (--times 0.9,2.3 --grid 6x4 --level 0)
//! cargo run --release -- --city 40      город 40×40 зданий с дальними моделями: счётчик кадров и треугольников
//! ```

mod catalog;
mod city;
mod sheets;
mod toon;

use std::{collections::HashMap, path::PathBuf};

use bevy::{
    asset::{LoadState, RenderAssetUsages},
    gltf::{Gltf, GltfLoaderSettings, GltfMesh},
    image::{ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    mesh::VertexAttributeValues,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    window::{PresentMode, WindowResolution},
};
use catalog::{Catalog, Look, Model};

#[derive(Resource, Clone)]
pub struct Args {
    pub sheets: Option<String>,
    pub city: Option<usize>,
    pub only: Vec<String>,
    pub shots: PathBuf,
    pub no_lod: bool,
    pub assets: PathBuf,
    /// Живые модели: клеток на листе, подробность и секунды, в которые сняты листы.
    pub grid: (usize, usize),
    pub level: usize,
    pub times: Vec<f64>,
    /// Те же листы без движения — для сравнения.
    pub still: bool,
}

#[derive(States, Debug, Clone, PartialEq, Eq, Hash, Default)]
pub enum Stage {
    #[default]
    Loading,
    Ready,
}

#[derive(Resource)]
struct Loading(Vec<Handle<Gltf>>);

/// Меши по имени «вид_часть_ключ»: один меш на все здания этого вида.
#[derive(Resource, Default)]
pub struct Library {
    pub meshes: HashMap<String, Handle<Mesh>>,
}

/// Материалы без повторов: одинаковый вид части — один материал на весь мир.
#[derive(Resource, Default)]
pub struct Materials {
    known: Vec<(Look, Handle<StandardMaterial>)>,
    palettes: HashMap<String, Handle<StandardMaterial>>,
}

fn main() -> AppExit {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut args = Args {
        sheets: None,
        city: None,
        only: Vec::new(),
        shots: root.join("shots"),
        no_lod: false,
        assets: root.join("../../assets"),
        grid: (6, 4),
        level: 0,
        still: false,
        times: vec![0.9, 2.3, 5.1],
    };
    let mut live = false;
    let mut check = false;
    let mut input = std::env::args().skip(1);
    while let Some(arg) = input.next() {
        let mut value = || {
            input
                .next()
                .unwrap_or_else(|| panic!("{arg}: нужно значение"))
        };
        match arg.as_str() {
            "--check" => check = true,
            "--sheets" => args.sheets = Some(value()),
            "--city" => args.city = Some(value().parse().expect("--city: число зданий в ряду")),
            "--only" => args.only = value().split(',').map(str::to_owned).collect(),
            "--assets" => args.assets = value().into(),
            "--toon" => live = true,
            "--still" => args.still = true,
            "--level" => args.level = value().parse().expect("--level: 0, 1 или 2"),
            "--grid" => {
                let text = value();
                let (cols, rows) = text.split_once('x').expect("--grid: 6x4");
                let number = |t: &str| t.parse().expect("--grid: 6x4");
                args.grid = (number(cols), number(rows));
            }
            "--times" => {
                let list = value();
                let numbers = list
                    .split(',')
                    .map(|t| t.parse().expect("--times: секунды"));
                args.times = numbers.collect();
            }
            "--no-lod" => args.no_lod = true,
            "--shots" => args.shots = value().into(),
            _ => panic!("неизвестный ключ {arg}"),
        }
    }
    assert!(
        check || live || args.sheets.is_some() || args.city.is_some(),
        "укажите --check, --toon, --sheets или --city"
    );

    let assets = args.assets.clone();
    let catalog = match Catalog::read(&assets.join("models/catalog.json")) {
        Ok(catalog) => catalog,
        Err(error) => {
            eprintln!("{error}");
            return AppExit::from_code(1);
        }
    };
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(AssetPlugin {
                file_path: assets.to_string_lossy().into_owned(),
                ..default()
            })
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Денежная империя: модели".into(),
                    resolution: WindowResolution::new(1920, 1080).with_scale_factor_override(1.0),
                    present_mode: PresentMode::AutoNoVsync,
                    visible: !check,
                    ..default()
                }),
                ..default()
            }),
    );
    if live || args.sheets.as_deref() == Some("toon") {
        app.insert_resource(args).add_plugins(toon::ToonPlugin);
        return app.run();
    }
    app.init_state::<Stage>()
        .insert_resource(catalog)
        .insert_resource(args.clone())
        .init_resource::<Library>()
        .init_resource::<Materials>()
        .add_systems(Startup, load)
        .add_systems(Update, verify.run_if(in_state(Stage::Loading)));
    if args.sheets.is_some() {
        app.add_plugins(sheets::SheetsPlugin);
    } else if args.city.is_some() {
        app.add_plugins(city::CityPlugin);
    }
    app.run()
}

fn load(mut commands: Commands, assets: Res<AssetServer>, catalog: Res<Catalog>, args: Res<Args>) {
    let handles = catalog
        .models
        .iter()
        .filter(|m| args.only.is_empty() || args.only.contains(&m.id))
        .map(|m| {
            assets
                .load_builder()
                .with_settings(|s: &mut GltfLoaderSettings| {
                    s.load_materials = RenderAssetUsages::empty(); // материалы — из каталога
                    s.load_cameras = false;
                    s.load_lights = false;
                })
                .load(format!("models/{}", m.file))
        })
        .collect();
    commands.insert_resource(Loading(handles));
}

/// Когда все файлы прочитаны — сверить каждый вид с каталогом.
#[allow(clippy::too_many_arguments)]
fn verify(
    loading: Res<Loading>,
    server: Res<AssetServer>,
    catalog: Res<Catalog>,
    args: Res<Args>,
    gltfs: Res<Assets<Gltf>>,
    gltf_meshes: Res<Assets<GltfMesh>>,
    meshes: Res<Assets<Mesh>>,
    time: Res<Time<Real>>,
    mut library: ResMut<Library>,
    mut next: ResMut<NextState<Stage>>,
    mut exit: MessageWriter<AppExit>,
) {
    let mut errors = Vec::new();
    for handle in &loading.0 {
        match server.load_state(handle) {
            LoadState::Failed(error) => errors.push(error.to_string()),
            _ if server.is_loaded_with_dependencies(handle) => {}
            _ => return,
        }
    }
    let models: Vec<&Model> = catalog
        .models
        .iter()
        .filter(|m| args.only.is_empty() || args.only.contains(&m.id))
        .collect();
    let mut total = [0usize; 3];
    for (model, handle) in models.iter().zip(&loading.0) {
        let Some(gltf) = gltfs.get(handle) else {
            continue;
        };
        match check_model(&catalog, model, gltf, &gltf_meshes, &meshes, &mut library) {
            Ok(tris) => (0..3).for_each(|i| total[i] += tris[i]),
            Err(list) => errors.extend(list.into_iter().map(|e| format!("{}: {e}", model.id))),
        }
    }
    println!(
        "Видов {}, мешей {}, треугольников рядом/lod1/lod2 {total:?}, загрузка {:.2} с, ошибок {}",
        models.len(),
        library.meshes.len(),
        time.elapsed_secs(),
        errors.len()
    );
    for error in &errors {
        println!("  ! {error}");
    }
    if !errors.is_empty() {
        exit.write(AppExit::from_code(1));
    } else if args.sheets.is_none() && args.city.is_none() {
        exit.write(AppExit::Success);
    }
    next.set(Stage::Ready);
}

fn check_model(
    catalog: &Catalog,
    model: &Model,
    gltf: &Gltf,
    gltf_meshes: &Assets<GltfMesh>,
    meshes: &Assets<Mesh>,
    library: &mut Library,
) -> Result<[usize; 3], Vec<String>> {
    let mut errors = Vec::new();
    let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
    let mut tris = [0usize; 3];
    let mut found: Vec<&str> = Vec::new();
    // высота низа каждого куска при одном блоке этажей — как стоят узлы в файле
    let base: HashMap<&str, f32> = model.assemble(0.0).iter().map(|p| (p.seg, p.y)).collect();
    for (name, handle) in &gltf.named_meshes {
        let Some(part) = name.strip_prefix(&format!("{}_", model.id)) else {
            errors.push(format!("чужая часть {name}"));
            continue;
        };
        let Some((seg, key)) = part.split_once('_') else {
            errors.push(format!("имя части {name}"));
            continue;
        };
        let Some(&y) = base.get(seg) else {
            errors.push(format!("кусок {seg} не записан в stack"));
            continue;
        };
        let primitives = &gltf_meshes.get(handle).expect("меш загружен").primitives;
        if primitives.len() != 1 {
            errors.push(format!("{name}: примитивов {}", primitives.len()));
            continue;
        }
        let mesh = meshes.get(&primitives[0].mesh).expect("меш загружен");
        let level = match key {
            "lod1" => 1,
            "lod2" => 2,
            _ => 0,
        };
        tris[level] += mesh.indices().map_or(0, |i| i.len() / 3);
        for attribute in [Mesh::ATTRIBUTE_NORMAL, Mesh::ATTRIBUTE_UV_0] {
            if !mesh.contains_attribute(attribute) {
                errors.push(format!("{name}: нет {}", attribute.name));
            }
        }
        if level == 0 {
            match catalog.keys.keys().find(|k| *k == key) {
                Some(known) => found.push(known),
                None => errors.push(format!("{name}: неизвестный ключ")),
            }
            if let Err(error) = catalog.look(model, key) {
                errors.push(error);
            }
            let Some(VertexAttributeValues::Float32x3(points)) =
                mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            else {
                errors.push(format!("{name}: нет вершин"));
                continue;
            };
            for p in points {
                let p = Vec3::from_array(*p) + Vec3::Y * y;
                lo = lo.min(p);
                hi = hi.max(p);
            }
        }
        library
            .meshes
            .insert(name.to_string(), primitives[0].mesh.clone());
    }
    found.sort_unstable();
    found.dedup();
    let mut want: Vec<&str> = model.parts.iter().map(String::as_str).collect();
    want.sort_unstable();
    if found != want {
        errors.push(format!("части {found:?}, в каталоге {want:?}"));
    }
    if tris != model.tris {
        errors.push(format!(
            "треугольников {tris:?}, в каталоге {:?}",
            model.tris
        ));
    }
    if (lo - model.min).abs().max_element() > 0.02 || (hi - model.max).abs().max_element() > 0.02 {
        errors.push(format!(
            "размер {lo}..{hi}, в каталоге {}..{}",
            model.min, model.max
        ));
    }
    if errors.is_empty() {
        Ok(tris)
    } else {
        Err(errors)
    }
}

fn glow(look: &Look) -> LinearRgba {
    if look.glow {
        to_color(look).to_linear() * 1.0
    } else {
        LinearRgba::BLACK
    }
}

fn to_color(look: &Look) -> Color {
    Color::srgba(look.color.x, look.color.y, look.color.z, look.alpha)
}

impl Materials {
    /// Материал части рядом с камерой.
    pub fn near(
        &mut self,
        assets: &mut Assets<StandardMaterial>,
        catalog: &Catalog,
        model: &Model,
        key: &str,
    ) -> Handle<StandardMaterial> {
        let look = catalog.look(model, key).expect("проверено при загрузке");
        if let Some((_, handle)) = self.known.iter().find(|(l, _)| *l == look) {
            return handle.clone();
        }
        let handle = assets.add(StandardMaterial {
            base_color: to_color(&look),
            emissive: glow(&look) * 2.0,
            perceptual_roughness: look.roughness,
            metallic: look.metallic,
            alpha_mode: if look.alpha < 1.0 {
                AlphaMode::Blend
            } else {
                AlphaMode::Opaque
            },
            ..default()
        });
        self.known.push((look, handle.clone()));
        handle
    }

    /// Материал дальних моделей вида: все цвета — в палитре шириной `slots`, номер цвета — в развёртке.
    pub fn far(
        &mut self,
        assets: &mut Assets<StandardMaterial>,
        images: &mut Assets<Image>,
        catalog: &Catalog,
        model: &Model,
    ) -> Handle<StandardMaterial> {
        if let Some(handle) = self.palettes.get(&model.id) {
            return handle.clone();
        }
        let (mut base, mut light) = (vec![255u8; catalog.slots * 4], vec![0u8; catalog.slots * 4]);
        for (name, key) in &catalog.keys {
            let Ok(look) = catalog.look(model, name) else {
                continue;
            };
            let at = key.slot * 4;
            for i in 0..3 {
                base[at + i] = (look.color[i] * 255.0) as u8;
                if look.glow {
                    light[at + i] = base[at + i];
                }
            }
        }
        let mut row = |data: Vec<u8>| {
            let size = Extent3d {
                width: catalog.slots as u32,
                height: 1,
                depth_or_array_layers: 1,
            };
            let mut image = Image::new(
                size,
                TextureDimension::D2,
                data,
                TextureFormat::Rgba8UnormSrgb,
                RenderAssetUsages::RENDER_WORLD,
            );
            image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                mag_filter: ImageFilterMode::Nearest,
                min_filter: ImageFilterMode::Nearest,
                ..default()
            });
            images.add(image)
        };
        let handle = assets.add(StandardMaterial {
            base_color_texture: Some(row(base)),
            emissive: LinearRgba::WHITE * 2.0,
            emissive_texture: Some(row(light)),
            perceptual_roughness: 0.8,
            ..default()
        });
        self.palettes.insert(model.id.clone(), handle.clone());
        handle
    }
}
