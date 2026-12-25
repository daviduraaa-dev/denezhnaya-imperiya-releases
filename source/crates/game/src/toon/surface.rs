//! Материал мира. Цвет и номер поверхности записаны в вершинах, поэтому весь город рисуется одним
//! материалом и кусок города — один меш. Кирпич, доски, трава и прочее рисует шейдер `surface.wesl`.

use bevy::{
    asset::embedded_asset,
    pbr::{ExtendedMaterial, MaterialExtension},
    prelude::*,
    render::{
        render_resource::{AsBindGroup, Face},
        storage::ShaderBuffer,
    },
    shader::ShaderRef,
};
use serde::Deserialize;

use super::{
    catalog::Catalog,
    motion::{Motion, MotionPlugin},
};
use crate::lobby::Preferences;

/// Порядок — номера в шейдере.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
pub enum Surface {
    SmoothPlastic,
    Concrete,
    Brick,
    Plaster,
    WoodPlanks,
    Wood,
    Metal,
    Glass,
    Water,
    Slate,
    RoofShingles,
    ClayRoofTiles,
    Limestone,
    Marble,
    Granite,
    CorrodedMetal,
    DiamondPlate,
    Foil,
    Neon,
    Grass,
    Ground,
    Sand,
    Fabric,
    Rubber,
    // дальше — поверхности мира, в каталоге моделей их нет
    Asphalt,
    Pavement,
    LeafyGrass,
    Rock,
    Snow,
    Sea,
    Sky,
    /// Надпись с общей картинки (`city/screens.rs`): цвет вершины — место на ней и номер надписи.
    Screen,
}

const COUNT: usize = 32;

pub type CityMaterial = ExtendedMaterial<StandardMaterial, SurfaceExtension>;

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct SurfaceExtension {
    /// Шероховатость и металличность поверхностей по номеру.
    #[uniform(100)]
    table: [Vec4; COUNT],
    #[uniform(101)]
    simple: u32,
    #[storage(102, read_only, visibility(vertex))]
    actors: Handle<ShaderBuffer>,
    #[storage(103, read_only, visibility(vertex))]
    joints: Handle<ShaderBuffer>,
    #[texture(104)]
    #[sampler(105)]
    screens: Handle<Image>,
}

const MOTION: &str = "embedded://di_game/toon/motion.wesl";

impl MaterialExtension for SurfaceExtension {
    fn vertex_shader() -> ShaderRef {
        MOTION.into()
    }

    /// Тень двигается вместе с моделью.
    fn prepass_vertex_shader() -> ShaderRef {
        MOTION.into()
    }

    fn fragment_shader() -> ShaderRef {
        "embedded://di_game/toon/surface.wesl".into()
    }
}

/// Материалы города: их всего три.
#[derive(Resource, Clone)]
pub struct CityMaterials {
    pub opaque: Handle<CityMaterial>,
    /// Вода фонтанов и стёкла машин.
    pub clear: Handle<CityMaterial>,
    /// Небо: шар виден изнутри, поэтому рисуются задние грани.
    pub sky: Handle<CityMaterial>,
    /// Картинка с надписями, см. [`Surface::Screen`].
    pub screens: Handle<Image>,
}

pub struct SurfacePlugin;

impl Plugin for SurfacePlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "surface.wesl");
        app.add_plugins((MotionPlugin, MaterialPlugin::<CityMaterial>::default()))
            .add_systems(
                Update,
                set_detail.run_if(resource_exists_and_changed::<Preferences>),
            );
    }
}

fn set_detail(
    prefs: Res<Preferences>,
    handles: Res<CityMaterials>,
    mut materials: ResMut<Assets<CityMaterial>>,
) {
    let simple = u32::from(!prefs.quality.detailed());
    for handle in [&handles.opaque, &handles.clear, &handles.sky] {
        if materials
            .get(handle)
            .is_some_and(|m| m.extension.simple != simple)
            && let Some(mut material) = materials.get_mut(handle)
        {
            material.extension.simple = simple;
        }
    }
}

impl CityMaterials {
    pub fn new(
        assets: &mut Assets<CityMaterial>,
        catalog: &Catalog,
        motion: &Motion,
        screens: Handle<Image>,
    ) -> Self {
        let mut table = [Vec4::new(0.95, 0.0, 0.0, 0.0); COUNT];
        for (surface, [roughness, metallic]) in &catalog.surfaces {
            table[*surface as usize] = Vec4::new(*roughness, *metallic, 0.0, 0.0);
        }
        table[Surface::Sea as usize].x = 0.12;
        let mut add = |alpha_mode, cull_mode| {
            assets.add(CityMaterial {
                base: StandardMaterial {
                    alpha_mode,
                    cull_mode: Some(cull_mode),
                    ..default()
                },
                extension: SurfaceExtension {
                    table,
                    simple: 0,
                    actors: motion.actors.clone(),
                    joints: motion.joints.clone(),
                    screens: screens.clone(),
                },
            })
        };
        Self {
            opaque: add(AlphaMode::Opaque, Face::Back),
            clear: add(AlphaMode::Blend, Face::Back),
            sky: add(AlphaMode::Opaque, Face::Front),
            screens,
        }
    }
}
