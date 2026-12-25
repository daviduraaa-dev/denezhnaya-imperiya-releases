//! Свет, тени, туман и небо. Числа — из `Lighting` исходного места: 14:00, окружение 0.5, яркость 1.

use bevy::{
    camera::{Exposure, visibility::NoFrustumCulling},
    core_pipeline::tonemapping::{DebandDither, Tonemapping},
    light::{
        CascadeShadowConfig, CascadeShadowConfigBuilder, DirectionalLightShadowMap,
        GlobalAmbientLight, NotShadowCaster, NotShadowReceiver,
    },
    pbr::{DistanceFog, FogFalloff},
    prelude::*,
};
use di_game::lobby::{Preferences, Quality};

use super::{
    catalog::Paint,
    geometry::Triangles,
    surface::{CityMaterials, Surface},
};

/// Направление на солнце: `Lighting:GetSunDirection()` в 14:00.
const SUN: Vec3 = Vec3::new(-0.4749, 0.8225, 0.3129);
/// Яркость белой поверхности на экране: доля от солнца прямо в лоб и от окружения.
const SUN_SHARE: f32 = 0.62;
const AMBIENT_SHARE: f32 = 0.46;
/// Дальше не видно ничего, кроме тумана.
const VIEW: f32 = 7000.0;

pub struct LightPlugin;

impl Plugin for LightPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(DirectionalLightShadowMap { size: 2048 })
            .insert_resource(GlobalAmbientLight {
                color: Color::WHITE,
                brightness: AMBIENT_SHARE / Exposure::default().exposure(),
                ..default()
            })
            .add_systems(Startup, (spawn_sun, spawn_sky.after(super::load_assets)))
            .add_systems(
                Update,
                apply_quality.run_if(resource_changed::<Preferences>),
            )
            .add_systems(PostUpdate, sky_follows.before(TransformSystems::Propagate));
    }
}

/// Туман и вид камеры города.
pub fn camera() -> impl Bundle {
    (
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            fov: 70f32.to_radians(), // как у камеры Roblox
            near: 0.5,
            far: VIEW * 1.2,
            ..default()
        }),
        Tonemapping::None,
        DebandDither::Disabled,
        DistanceFog {
            color: Color::linear_rgb(0.46, 0.76, 0.88),
            falloff: FogFalloff::Linear {
                start: 2600.0,
                end: VIEW * 1.3,
            },
            ..default()
        },
    )
}

fn spawn_sun(mut commands: Commands) {
    commands.spawn((
        DirectionalLight {
            illuminance: SUN_SHARE * std::f32::consts::PI / Exposure::default().exposure(),
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_translation(SUN).looking_at(Vec3::ZERO, Vec3::Y),
    ));
}

// Настройки могут измениться в меню после выхода из партии. Камера и солнце
// живут до закрытия приложения, поэтому обновляем их и после запуска.
fn apply_quality(
    prefs: Res<Preferences>,
    mut msaa: Single<&mut Msaa, With<Camera3d>>,
    mut shadow_map: ResMut<DirectionalLightShadowMap>,
    mut sun: Single<(&mut DirectionalLight, &mut CascadeShadowConfig)>,
) {
    let high = prefs.quality == Quality::High;
    msaa.set_if_neq(if high { Msaa::Sample4 } else { Msaa::Off });
    let shadows = prefs.shadows
        && prefs.quality.detailed()
        && !std::env::args().any(|arg| arg == "--no-shadows");
    let (light, cascades) = &mut *sun;
    light.shadow_maps_enabled = shadows;
    shadow_map.size = if high { 2048 } else { 1024 };
    **cascades = CascadeShadowConfigBuilder {
        num_cascades: if high { 3 } else { 2 },
        minimum_distance: 1.0,
        first_cascade_far_bound: 130.0,
        maximum_distance: if high { 900.0 } else { 450.0 },
        ..default()
    }
    .build();
}

#[derive(Component)]
struct Sky;

/// Небо — шар вокруг камеры; цвет и облака рисует шейдер поверхности.
fn spawn_sky(
    mut commands: Commands,
    materials: Res<CityMaterials>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let mut ball = Triangles::default();
    let paint = Paint::new([255; 3], Surface::Sky);
    ball.ball(Vec3::ZERO, VIEW, 24, paint, |_| 1.0, f32::MIN);
    let Some((mesh, _)) = ball.into_mesh() else {
        return;
    };
    commands.spawn((
        Sky,
        Mesh3d(meshes.add(mesh)),
        // изнутри видны задние грани
        MeshMaterial3d(materials.sky.clone()),
        NoFrustumCulling,
        NotShadowCaster,
        NotShadowReceiver,
    ));
}

fn sky_follows(
    camera: Single<&Transform, With<Camera3d>>,
    mut sky: Single<&mut Transform, (With<Sky>, Without<Camera3d>)>,
) {
    sky.translation = camera.translation;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changing_presets_updates_existing_camera_and_restores_shadow_preference() {
        let mut app = App::new();
        app.init_resource::<Preferences>()
            .init_resource::<DirectionalLightShadowMap>()
            .add_systems(
                Update,
                apply_quality.run_if(resource_changed::<Preferences>),
            );
        let camera = app.world_mut().spawn((Camera3d::default(), Msaa::Off)).id();
        let light = app.world_mut().spawn(DirectionalLight::default()).id();
        for (quality, samples, shadows, count) in [
            (Quality::High, Msaa::Sample4, true, 3),
            (Quality::Low, Msaa::Off, false, 2),
            (Quality::Minimal, Msaa::Off, false, 2),
            (Quality::Medium, Msaa::Off, true, 2),
        ] {
            app.world_mut().resource_mut::<Preferences>().quality = quality;
            app.update();
            let world = app.world();
            assert_eq!(*world.get::<Msaa>(camera).unwrap(), samples);
            assert_eq!(
                world
                    .get::<DirectionalLight>(light)
                    .unwrap()
                    .shadow_maps_enabled,
                shadows
            );
            assert_eq!(
                world
                    .get::<CascadeShadowConfig>(light)
                    .unwrap()
                    .bounds
                    .len(),
                count
            );
        }
        app.world_mut().resource_mut::<Preferences>().shadows = false;
        app.update();
        assert!(
            !app.world()
                .get::<DirectionalLight>(light)
                .unwrap()
                .shadow_maps_enabled
        );
    }
}
