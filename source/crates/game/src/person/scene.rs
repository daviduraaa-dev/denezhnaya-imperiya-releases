//! Что видно: тело персонажа и комната здания, в которой он стоит.
//! Комната — один-два меша (как кусок города, тем же материалом), надписи — подписи над точками мира.

use std::f32::consts::PI;

use bevy::{
    camera::primitives::Aabb,
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};
use di_core::{BuildingId, Product, UnitKind, cosmetics::Skin};
use di_lang::{Lang, tr};

use super::{Walker, Walking, room, shapes::Kit};
use crate::city::{simulation::Current, stream::CityStage, surface::CityMaterials};
use crate::map::labels::MapLabel;

pub struct ScenePlugin;

impl Plugin for ScenePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_body)
            .add_systems(
                Update,
                (
                    super::keep_hidden.after(crate::map::MapSystems),
                    room_scene,
                    pose,
                )
                    .after(super::PersonSystems)
                    .run_if(in_state(CityStage::Ready)),
            )
            .add_systems(OnEnter(CityStage::Loading), clear_room);
    }
}

/// Тело персонажа: корень в ступнях.
#[derive(Component)]
pub struct Person;

/// Рука или нога: качается вокруг плеча или бедра.
#[derive(Component)]
struct Limb {
    /// +1 или −1: левая и правая в противофазе.
    side: f32,
    arm: bool,
}

const SKIN: Color = Color::srgb(0.96, 0.80, 0.66);
const SUIT: Color = Color::srgb(0.13, 0.17, 0.30);
const TROUSERS: Color = Color::srgb(0.16, 0.16, 0.20);
const SHIRT: Color = Color::srgb(0.95, 0.95, 0.97);
const TIE: Color = Color::srgb(0.82, 0.16, 0.20);
const HAIR: Color = Color::srgb(0.30, 0.19, 0.11);
const SHOES: Color = Color::srgb(0.10, 0.08, 0.07);

/// Свой простой человечек в деловом костюме вместо R15 (своя модель людей — задача 13).
fn spawn_body(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut mat = |c: Color| {
        materials.add(StandardMaterial {
            base_color: c,
            perceptual_roughness: 0.8,
            ..default()
        })
    };
    let (skin, suit, trousers, shirt, tie, hair, shoes) = (
        mat(SKIN),
        mat(SUIT),
        mat(TROUSERS),
        mat(SHIRT),
        mat(TIE),
        mat(HAIR),
        mat(SHOES),
    );
    let cube = |m: &mut Assets<Mesh>, x: f32, y: f32, z: f32| m.add(Cuboid::new(x, y, z));
    let leg = cube(&mut meshes, 0.85, 2.2, 0.9);
    let shoe = cube(&mut meshes, 0.9, 0.35, 1.2);
    let torso = cube(&mut meshes, 2.0, 2.0, 1.0);
    let arm = cube(&mut meshes, 0.75, 2.0, 0.8);
    let hand = cube(&mut meshes, 0.6, 0.45, 0.6);
    let head = meshes.add(Sphere::new(0.62).mesh().uv(16, 10));
    let collar = cube(&mut meshes, 0.7, 0.9, 0.05);
    let knot = cube(&mut meshes, 0.22, 1.1, 0.05);
    let fringe = cube(&mut meshes, 1.2, 0.35, 1.25);
    let root = commands
        .spawn((Person, Transform::default(), Visibility::Hidden))
        .id();
    let piece =
        |c: &mut Commands, mesh: &Handle<Mesh>, mat: &Handle<StandardMaterial>, at: Vec3| {
            c.spawn((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(mat.clone()),
                Transform::from_translation(at),
            ))
            .id()
        };
    // ноги и руки — на шарнирах в бедре и плече
    for side in [-1.0f32, 1.0] {
        let hip = commands
            .spawn((
                Limb { side, arm: false },
                Transform::from_xyz(side * 0.48, 2.2, 0.0),
                Visibility::Inherited,
            ))
            .id();
        let l = piece(&mut commands, &leg, &trousers, Vec3::new(0.0, -1.1, 0.0));
        let s = piece(&mut commands, &shoe, &shoes, Vec3::new(0.0, -2.05, -0.12));
        commands.entity(hip).add_children(&[l, s]);
        let shoulder = commands
            .spawn((
                Limb {
                    side: -side,
                    arm: true,
                },
                Transform::from_xyz(side * 1.38, 4.0, 0.0),
                Visibility::Inherited,
            ))
            .id();
        let a = piece(&mut commands, &arm, &suit, Vec3::new(0.0, -0.9, 0.0));
        let h = piece(&mut commands, &hand, &skin, Vec3::new(0.0, -2.0, 0.0));
        commands.entity(shoulder).add_children(&[a, h]);
        commands.entity(root).add_children(&[hip, shoulder]);
    }
    let parts = [
        piece(&mut commands, &torso, &suit, Vec3::new(0.0, 3.2, 0.0)),
        piece(&mut commands, &collar, &shirt, Vec3::new(0.0, 3.75, -0.51)),
        piece(&mut commands, &knot, &tie, Vec3::new(0.0, 3.5, -0.54)),
        piece(&mut commands, &head, &skin, Vec3::new(0.0, 4.75, 0.0)),
        piece(&mut commands, &fringe, &hair, Vec3::new(0.0, 5.22, 0.04)),
    ];
    commands.entity(root).add_children(&parts);
}

/// Поставить тело на место персонажа и качать руками и ногами в такт шагу.
fn pose(
    walker: Res<Walker>,
    walking: Res<Walking>,
    ride: Res<super::drive::Ride>,
    mut body: Single<(&mut Transform, &mut Visibility), With<Person>>,
    mut limbs: Query<(&Limb, &mut Transform), Without<Person>>,
) {
    let (transform, visibility) = &mut *body;
    // на карте персонаж тоже виден, если стоит на улице
    let shown = walker.placed() && (walking.0 || walker.inside.is_none()) && ride.truck.is_none();
    visibility.set_if_neq(if shown {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    if !shown {
        return;
    }
    transform.translation = walker.body.pos;
    transform.rotation = Quat::from_rotation_y(walker.facing);
    let swing = walker.stride.sin() * 0.7 * walker.moving.min(1.0);
    let air = !walker.body.grounded && !walker.body.swimming;
    for (limb, mut t) in &mut limbs {
        let angle = if air {
            if limb.arm { -2.6 } else { 0.25 * limb.side }
        } else if walker.body.swimming && limb.arm {
            -1.4 + walker.stride.sin() * 0.8 * limb.side
        } else {
            swing * limb.side
        };
        t.rotation = Quat::from_rotation_x(angle);
    }
}

/// Показанная комната и всё, из чего она собрана.
#[derive(Component, Clone)]
struct RoomPart;

#[derive(Default)]
struct Shown {
    key: Option<RoomKey>,
    task: Option<Task<(Kit, Built)>>,
    origin: Vec3,
}

/// Комната пересобирается, когда меняется здание, его облик или отделы в нём.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct RoomKey {
    pub building: BuildingId,
    pub kind: di_core::Building,
    pub units: Vec<(u8, UnitKind, Option<Product>, u32)>,
    pub skin: Option<Skin>,
    /// Таблички комнаты написаны на этом языке.
    pub lang: Lang,
}

fn clear_room(mut commands: Commands, parts: Query<Entity, With<RoomPart>>) {
    for e in &parts {
        commands.entity(e).despawn();
    }
}

/// Персонаж вошёл в здание — собрать его комнату в фоне и поставить; вышел — убрать.
#[allow(clippy::too_many_arguments)]
fn room_scene(
    mut commands: Commands,
    walker: Res<Walker>,
    current: Res<Current>,
    mut shapes: ResMut<super::Shapes>,
    materials: Res<CityMaterials>,
    mut meshes: ResMut<Assets<Mesh>>,
    parts: Query<Entity, With<RoomPart>>,
    mut shown: Local<Shown>,
) {
    let key = walker
        .inside
        .zip(current.0.as_ref())
        .and_then(|(inside, s)| {
            let b = s.game.company().building(inside.building)?;
            let units = b
                .units()
                .map(|(at, u)| (at.slot, u.kind, u.product, u.level))
                .collect();
            Some(RoomKey {
                building: inside.building,
                kind: b.kind,
                units,
                lang: di_lang::current(),
                skin: s.game.looks.0[b.kind.index()].skin,
            })
        });
    if key != shown.key {
        for e in &parts {
            commands.entity(e).despawn();
        }
        shown.task = None;
        shapes.room.clear();
        shown.key = key.clone();
        let (Some(key), Some(inside)) = (key, walker.inside) else {
            return;
        };
        shown.origin = inside.origin;
        shown.task = Some(AsyncComputeTaskPool::get().spawn(async move {
            let kit = room_kit(&key);
            let (opaque, clear) = kit.triangles(Vec3::ZERO);
            (kit, (opaque.into_mesh(), clear.into_mesh()))
        }));
        return;
    }
    let Some((kit, (opaque, clear))) = shown.task.as_mut().and_then(check_ready) else {
        return;
    };
    shown.task = None;
    let origin = shown.origin;
    let mut colliders = kit.colliders();
    for c in &mut colliders {
        c.center += origin;
    }
    shapes.room = colliders;
    spawn_kit(
        &mut commands,
        &mut meshes,
        &materials,
        &kit,
        (opaque, clear),
        origin,
        RoomPart,
    );
}

type Built = (Option<(Mesh, Aabb)>, Option<(Mesh, Aabb)>);

/// Поставить собранную комнату: меши тем же материалом, что город, лампы и надписи.
pub(super) fn spawn_kit(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &CityMaterials,
    kit: &Kit,
    built: Built,
    origin: Vec3,
    marker: impl Component + Clone,
) {
    let (opaque, clear) = built;
    for (mesh, material) in [(opaque, &materials.opaque), (clear, &materials.clear)] {
        if let Some((mesh, aabb)) = mesh {
            commands.spawn((
                marker.clone(),
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(material.clone()),
                aabb,
                Transform::from_translation(origin),
            ));
        }
    }
    // свет: не больше шести ламп, отбор равномерный
    let step = kit.lights.len().div_ceil(6).max(1);
    let exposure = bevy::camera::Exposure::default().exposure();
    for at in kit.lights.iter().step_by(step) {
        commands.spawn((
            marker.clone(),
            PointLight {
                intensity: 0.25 * PI / exposure * 100.0 * 4.0 * PI,
                range: 34.0,
                shadow_maps_enabled: false,
                color: Color::srgb(1.0, 0.96, 0.88),
                ..default()
            },
            Transform::from_translation(origin + *at),
        ));
    }
    for label in &kit.labels {
        let mut l = MapLabel::new(origin + label.at, label.size, label.color);
        l.always = true;
        commands.spawn((marker.clone(), Text::new(label.text.clone()), l));
    }
}

/// Комната вместе с пультами, оборудованием и подписями отделов.
pub(super) fn room_kit(key: &RoomKey) -> Kit {
    let mut built = room::build(key.kind);
    if let Some(skin) = key.skin {
        super::theme::dress(&mut built, skin);
    }
    let mut kit = built.kit;
    if room::has_stations(key.kind) {
        for slot in 0..di_core::company::UNIT_SLOTS as u8 {
            let desk = room::station(built.kind, slot);
            let Some((_, kind, product, level)) = key.units.iter().find(|u| u.0 == slot) else {
                // свободное место: разметка на полу, отдел ставится в окне здания
                let f = super::shapes::Frame::at(desk.with_y(0.0));
                kit.bx(
                    f,
                    0.0,
                    0.0,
                    0.0,
                    6.0,
                    0.04,
                    4.0,
                    [214, 196, 120],
                    crate::city::surface::Surface::SmoothPlastic,
                );
                kit.bx(
                    f,
                    0.0,
                    0.0,
                    0.0,
                    5.4,
                    0.06,
                    3.4,
                    [92, 96, 108],
                    crate::city::surface::Surface::SmoothPlastic,
                );
                kit.text(
                    desk.with_y(0.8),
                    Vec3::Y,
                    tr!("Место {slot} свободно", slot = slot + 1),
                    [200, 205, 220],
                    0.6,
                );
                continue;
            };
            room::desk(&mut kit, desk);
            super::equipment::build(&mut kit, *kind, *product, key.kind, desk);
            let text = match product {
                Some(p) => tr!(
                    "{unit} ур.{level}\n{product}",
                    unit = kind.def().name,
                    level = *level,
                    product = p.def().name
                ),
                None => tr!("{unit} ур.{level}", unit = kind.def().name, level = *level),
            };
            kit.text(desk + Vec3::Y * 3.4, Vec3::Z, &text, [235, 240, 255], 0.9);
        }
    }
    kit
}
