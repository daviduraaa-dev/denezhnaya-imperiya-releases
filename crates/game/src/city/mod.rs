//! Город в 3D. Порядок: [`plan`] решает, что где стоит; [`ground`] и [`chunk`] в фоновых задачах
//! собирают из плана меши; [`stream`] показывает их и следит за подробностью вокруг камеры.

pub(crate) mod chunk;
pub(crate) mod ground;
pub mod life;
mod light;
mod loading;
pub mod plan;
pub mod screens;
mod signs;
pub mod simulation;
pub mod stream;

pub use di_game::toon::{catalog, geometry, models, surface};

use std::{path::PathBuf, sync::Arc};

use bevy::{camera_controller::free_camera::FreeCamera, prelude::*};
use di_core::{Building, CityId, Country, PlotId, country::Decor};
use di_game::toon::motion::Motion;

use catalog::Catalog;
use plan::{PlayerBuilding, Skin};
use stream::{ActiveCity, CityStage};
use surface::{CityMaterial, CityMaterials};

pub struct CityPlugin;

impl Plugin for CityPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<ShowCity>()
            .init_resource::<PlayerBuildings>()
            .init_resource::<TryOn>()
            .init_resource::<HiddenLot>()
            .add_plugins((
                surface::SurfacePlugin,
                stream::StreamPlugin,
                life::LifePlugin,
                light::LightPlugin,
                loading::LoadingPlugin,
                signs::SignsPlugin,
                screens::ScreensPlugin,
                simulation::SimulationPlugin,
            ))
            .add_systems(Startup, (load_assets, spawn_camera))
            .add_systems(
                Update,
                (
                    // из меню город покажет партия, выбранная игроком
                    first_city
                        .run_if(resource_added::<GameCountry>)
                        .run_if(not(resource_exists::<di_game::lobby::Lobby>)),
                    change_city.run_if(in_state(CityStage::Ready)),
                ),
            );
        if let Some(view) = arg("--view") {
            app.insert_resource(StartView(parse_view(&view)));
        }
    }
}

/// Значение ключа запуска.
pub fn arg(name: &str) -> Option<String> {
    let mut args = std::env::args().skip_while(|a| a != name);
    args.nth(1)
}

/// Показать город; прежний выгружается.
#[derive(Message, Clone, Copy, Debug)]
pub struct ShowCity(pub CityId);

/// Страна: одна на игру.
#[derive(Resource)]
pub struct GameCountry(pub Arc<Country>);

/// Здания игроков. Город перестраивает только куски, где список изменился.
#[derive(Resource, Default)]
pub struct PlayerBuildings(pub Vec<PlayerBuilding>);

/// Что примеряют на здании игрока: видно только на этой клетке, в партии ничего не меняется.
#[derive(Resource, Default, PartialEq)]
pub struct TryOn(pub Option<(di_core::PlotId, di_core::cosmetics::Look)>);

/// Откуда смотреть при запуске: `--view x,y,z,tx,ty,tz`, координаты города.
#[derive(Resource)]
struct StartView(Transform);

#[derive(Resource)]
pub(crate) struct CityAssets {
    pub folder: PathBuf,
    pub catalog: Arc<Catalog>,
}

/// Участок, застройку которого не показывать: на нём стоит макет будущего здания.
#[derive(Resource, Default, PartialEq)]
pub struct HiddenLot(pub Option<PlotId>);

/// Папка `assets`: рядом с программой, а при разработке — в корне проекта. Общая с лаунчером.
pub use di_game::lobby::assets_folder;

fn load_assets(
    mut commands: Commands,
    mut materials: ResMut<Assets<CityMaterial>>,
    mut images: ResMut<Assets<Image>>,
    motion: Res<Motion>,
) {
    let folder = assets_folder();
    let catalog = Catalog::read(&folder)
        .unwrap_or_else(|error| panic!("папка assets испорчена или не найдена: {error}"));
    commands.insert_resource(CityMaterials::new(
        &mut materials,
        &catalog,
        &motion,
        images.add(screens::picture()),
    ));
    commands.insert_resource(CityAssets {
        folder,
        catalog: Arc::new(catalog),
    });
}

/// Вне карты правая кнопка мыши и WASD двигают камеру; персонаж — задача 12.
fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        light::camera(),
        FreeCamera {
            walk_speed: 120.0,
            run_speed: 600.0,
            // M открывает карту
            keyboard_key_toggle_cursor_grab: KeyCode::F8,
            ..default()
        },
    ));
}

/// Первый город — столица или номер из `--city` (с единицы, как в исходной игре).
fn first_city(
    country: Res<GameCountry>,
    mut show: MessageWriter<ShowCity>,
    mut buildings: ResMut<PlayerBuildings>,
) {
    let number = arg("--city").and_then(|n| n.parse::<u16>().ok());
    let id = CityId(number.unwrap_or(1).saturating_sub(1));
    if std::env::args().any(|a| a == "--sample-buildings") {
        buildings.0 = sample_buildings(&country.0, id);
    }
    show.write(ShowCity(id));
}

/// PageUp и PageDown — соседний город, пока нет карты страны.
fn change_city(
    keys: Res<ButtonInput<KeyCode>>,
    country: Res<GameCountry>,
    active: Res<ActiveCity>,
    session: Option<Res<simulation::Session>>,
    mut show: MessageWriter<ShowCity>,
) {
    let count = country.0.cities.len() as u16;
    let step = if keys.just_pressed(KeyCode::PageDown) {
        1
    } else if keys.just_pressed(KeyCode::PageUp) {
        count - 1
    } else {
        return;
    };
    let id = CityId((active.id.0 + step) % count);
    if let Some(session) = session {
        session.send(di_core::Command::ViewCity(Some(id)));
    } else {
        show.write(ShowCity(id));
    }
}

/// Здания всех видов и вся косметика на ближайших к центру домах: проверка показа зданий игрока.
fn sample_buildings(country: &Country, id: CityId) -> Vec<PlayerBuilding> {
    use di_core::cosmetics::{Decor as Ornament, Premium, Series};
    let (city, plots) = (country.city(id), country.plots(id));
    let (x, z) = city.crossroads();
    let mut spots: Vec<_> = (0..city.plot_count())
        .map(|i| di_core::PlotId(city.first_plot.0 + i))
        .zip(plots.iter())
        .filter(|(_, p)| matches!(p.decor, Some(Decor::Tower | Decor::Midrise | Decor::Park)))
        .map(|(plot, _)| {
            let (px, pz) = city.plot_center(plot);
            ((px - x).hypot(pz - z), plot)
        })
        .collect();
    spots.sort_by(|a, b| a.0.total_cmp(&b.0));

    let plain = Building::ALL.iter().map(|&kind| (kind, None, None));
    let series = Series::ALL
        .iter()
        .map(|&s| (Building::Store, Some(Skin::Series(s)), None));
    let premium = Premium::ALL
        .iter()
        .map(|&p| (p.def().building, Some(Skin::Premium(p)), None));
    let decor = Ornament::ALL
        .iter()
        .map(|&d| (Building::Housing, None, Some(d)));
    let all = premium.chain(series).chain(decor).chain(plain);
    all.zip(spots)
        .map(|((kind, skin, decor), (_, plot))| PlayerBuilding {
            plot,
            kind,
            floors: if kind.def().property.is_some() { 6 } else { 1 },
            style: None,
            skin,
            decor,
            label: kind.def().name.into(),
        })
        .collect()
}

fn parse_view(text: &str) -> Transform {
    let v: Vec<f32> = text.split(',').filter_map(|n| n.parse().ok()).collect();
    let [x, y, z, tx, ty, tz] = v[..] else {
        panic!("--view: нужно шесть чисел x,y,z,tx,ty,tz");
    };
    Transform::from_xyz(x, y, z).looking_at(Vec3::new(tx, ty, tz), Vec3::Y)
}
