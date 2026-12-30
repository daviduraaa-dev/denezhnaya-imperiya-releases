//! Что карта рисует поверх города: сетку, цветной слой, рамку выбранной клетки и найденные
//! разведкой месторождения; о ненайденных она молчит. Всё, кроме найденных месторождений, видно только на карте.

use crate::widgets::said;
use bevy::{
    asset::RenderAssetUsages,
    gizmos::{config::GizmoLineConfig, retained::Gizmo},
    light::NotShadowCaster,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};
use di_core::{CityId, Country, DepositId, Game};
use di_lang::{Phrase, phrase, pieces, tr};

use super::{Layer, MapView, STEP, labels::MapLabel};
use crate::city::{
    GameCountry,
    simulation::Current,
    stream::{ActiveCity, CityStage},
};

/// Высота сетки над асфальтом: чуть выше тротуаров и участков.
const GRID_Y: f32 = 1.6;
/// Слой — над застройкой средней высоты, под небоскрёбами.
const LAYER_Y: f32 = GRID_Y + 40.0;
const GOLD: Color = Color::srgb_u8(255, 196, 46);

pub struct OverlayPlugin;

impl Plugin for OverlayPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup)
            .add_systems(OnEnter(CityStage::Loading), clear)
            .add_systems(
                Update,
                (
                    rebuild_city,
                    rebuild_layer,
                    show,
                    move_selection,
                    deposits,
                    hide_gizmos,
                )
                    .chain()
                    .after(super::MapSystems)
                    .run_if(resource_exists::<ActiveCity>),
            );
    }
}

/// Общие меши и материалы карты: одинаковые метки рисуются одним вызовом.
#[derive(Resource)]
struct Look {
    tiles: Handle<StandardMaterial>,
    rock_mesh: Handle<Mesh>,
    rock: Handle<StandardMaterial>,
    /// Клетка с залежью на слое «Недра».
    ore_mesh: Handle<Mesh>,
    ore: Handle<StandardMaterial>,
    /// Пустые линии: сохранённые гизмо Bevy рисуются и со скрытой видимостью.
    no_lines: Handle<GizmoAsset>,
}

/// Линии гизмо, когда оно видно.
#[derive(Component)]
struct Lines(Handle<GizmoAsset>);

/// Сетка и подписи одного города.
#[derive(Component)]
struct CityOverlay;

#[derive(Component)]
struct LayerTiles(Layer);

#[derive(Component)]
struct Selection;

/// Метка известного игроку месторождения: подпись, камень или цветная клетка.
#[derive(Component)]
struct Mark(DepositId);

fn flat(color: Color) -> StandardMaterial {
    StandardMaterial {
        base_color: color,
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        cull_mode: None,
        ..default()
    }
}

fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut gizmos: ResMut<Assets<GizmoAsset>>,
) {
    let mut outline = GizmoAsset::new();
    let half = STEP / 2.0;
    let corners = [
        (-1.0, -1.0),
        (1.0, -1.0),
        (1.0, 1.0),
        (-1.0, 1.0),
        (-1.0, -1.0),
    ];
    outline.linestrip(
        corners.map(|(x, z)| Vec3::new(x * half, 0.0, z * half)),
        GOLD,
    );
    let outline = gizmos.add(outline);
    commands.spawn((
        Selection,
        Mesh3d(meshes.add(Plane3d::new(Vec3::Y, Vec2::splat(half)))),
        MeshMaterial3d(materials.add(flat(GOLD.with_alpha(0.25)))),
        Lines(outline.clone()),
        Gizmo {
            handle: outline,
            line_config: GizmoLineConfig {
                width: 3.0,
                ..default()
            },
            ..default()
        },
        NotShadowCaster,
        Transform::default(),
        Visibility::Hidden,
    ));
    commands.insert_resource(Look {
        ore_mesh: meshes.add(Plane3d::new(Vec3::Y, Vec2::splat((STEP - 6.0) / 2.0))),
        ore: materials.add(flat(GOLD.with_alpha(0.55))),
        no_lines: gizmos.add(GizmoAsset::new()),
        tiles: materials.add(flat(Color::WHITE)),
        rock_mesh: meshes.add(Sphere::new(9.0).mesh().ico(2).expect("шар собирается")),
        rock: materials.add(StandardMaterial {
            base_color: Color::srgb_u8(150, 120, 60),
            perceptual_roughness: 0.95,
            ..default()
        }),
    });
}

#[allow(clippy::type_complexity)]
fn clear(
    mut commands: Commands,
    old: Query<Entity, Or<(With<CityOverlay>, With<LayerTiles>, With<Mark>)>>,
) {
    for entity in &old {
        commands.entity(entity).despawn();
    }
}

/// Город готов: сетка и подписи (`World.lua`, `buildLabels`).
fn rebuild_city(
    mut commands: Commands,
    active: Res<ActiveCity>,
    country: Res<GameCountry>,
    mut gizmos: ResMut<Assets<GizmoAsset>>,
    mut built: Local<Option<CityId>>,
    old: Query<(), With<CityOverlay>>,
) {
    if active.plan.is_none() || *built == Some(active.id) && !old.is_empty() {
        return;
    }
    *built = Some(active.id);
    let country = &country.0;
    let city = country.city(active.id);
    let half = city.half() as f32;
    let mut grid = GizmoAsset::new();
    let white = Color::srgba(1.0, 1.0, 1.0, 0.2);
    for i in 0..=city.size {
        let off = i as f32 * STEP - half;
        grid.line(
            Vec3::new(-half, GRID_Y, off),
            Vec3::new(half, GRID_Y, off),
            white,
        );
        grid.line(
            Vec3::new(off, GRID_Y, -half),
            Vec3::new(off, GRID_Y, half),
            white,
        );
    }
    let grid = gizmos.add(grid);
    commands.spawn((
        CityOverlay,
        Lines(grid.clone()),
        Gizmo {
            handle: grid,
            line_config: GizmoLineConfig {
                width: 1.0,
                ..default()
            },
            ..default()
        },
        Transform::default(),
        Visibility::Hidden,
    ));

    for (district, label) in labels_of(city) {
        commands.spawn((CityOverlay, district, label, Visibility::Hidden));
    }
}

/// Подписи районов и лесов, как в `buildLabels`.
fn labels_of(city: &di_core::City) -> Vec<(MapLabel, impl Bundle + use<>)> {
    city.districts
        .iter()
        .map(|d| {
            let at = Vec3::new(d.x as f32, 70.0, d.z as f32);
            if d.zone == di_core::Zone::Forest {
                let label = MapLabel::new(at, 34.0, [150, 230, 150]);
                (label, said(phrase!("{name}\nлесозаготовка", name = d.name)))
            } else {
                let [r, g, b] = d.zone.def().color;
                let mix = |c: u8| ((f32::from(c) + 255.0) / 2.0).round() as u8;
                let label = MapLabel::new(at, 48.0, [mix(r), mix(g), mix(b)]);
                (label, said(Phrase::from(d.name)))
            }
        })
        .collect()
}

/// Цвет клетки слоя: от «плохо» (красный) к «хорошо» (зелёный); температура — от синего к красному.
pub fn layer_color(
    layer: Layer,
    plot: &di_core::country::Plot,
    city: &di_core::City,
) -> Option<Color> {
    let hsv = |h: f32, s: f32, v: f32| Some(Color::hsv(h * 360.0, s, v));
    match layer {
        Layer::Grid | Layer::Deposits => None,
        Layer::Zones => {
            let [r, g, b] = plot.zone.def().color;
            Some(Color::srgb_u8(r, g, b))
        }
        Layer::Soil => hsv(0.33 * f32::from(plot.fertility) / 100.0, 0.75, 0.85),
        Layer::Temperature => {
            let t = ((f64::from(plot.temp) - city.climate.temp + 8.0) / 16.0).clamp(0.0, 1.0);
            hsv(0.66 * (1.0 - t as f32), 0.75, 0.9)
        }
        Layer::Humidity => hsv(0.08 + 0.5 * f32::from(plot.humidity) / 100.0, 0.7, 0.9),
    }
}

/// Слой сменился: одна сетка квадратов на весь город, цвета — в вершинах.
fn rebuild_layer(
    mut commands: Commands,
    map: Res<MapView>,
    active: Res<ActiveCity>,
    country: Res<GameCountry>,
    look: Res<Look>,
    mut meshes: ResMut<Assets<Mesh>>,
    old: Query<(Entity, &LayerTiles)>,
) {
    let wanted = (map.active && active.plan.is_some()).then_some(map.layer);
    let current = old.iter().next().map(|(_, l)| l.0);
    if wanted == current && (wanted.is_none() || !active.is_changed()) {
        return;
    }
    for (entity, _) in &old {
        commands.entity(entity).despawn();
    }
    let Some(layer) = wanted.filter(|l| !matches!(l, Layer::Grid | Layer::Deposits)) else {
        return;
    };
    let city = country.0.city(active.id);
    let plots = country.0.plots(active.id);
    let side = (STEP - 6.0) / 2.0;
    let (mut points, mut colors, mut indices) = (Vec::new(), Vec::new(), Vec::new());
    for (i, plot) in plots.iter().enumerate() {
        let Some(color) = layer_color(layer, plot, city).filter(|_| !plot.water) else {
            continue;
        };
        let (x, z) = city.plot_center(di_core::PlotId(city.first_plot.0 + i as u32));
        let (x, z) = (x as f32, z as f32);
        let start = points.len() as u32;
        for (dx, dz) in [(-1.0, -1.0), (-1.0, 1.0), (1.0, 1.0), (1.0, -1.0)] {
            points.push([x + dx * side, LAYER_Y, z + dz * side]);
            colors.push(color.with_alpha(0.55).to_linear().to_f32_array());
        }
        indices.extend([start, start + 1, start + 2, start, start + 2, start + 3]);
    }
    let normals = vec![[0.0, 1.0, 0.0]; points.len()];
    let mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, points)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices));
    commands.spawn((
        LayerTiles(layer),
        Mesh3d(meshes.add(mesh)),
        MeshMaterial3d(look.tiles.clone()),
        NotShadowCaster,
        Transform::default(),
    ));
}

/// Сетка и подписи видны только на карте.
fn show(
    map: Res<MapView>,
    mut parts: Query<&mut Visibility, (With<CityOverlay>, Without<MapLabel>)>,
) {
    let wanted = if map.active {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut visibility in &mut parts {
        visibility.set_if_neq(wanted);
    }
}

fn move_selection(
    map: Res<MapView>,
    country: Res<GameCountry>,
    mut selection: Single<(&mut Transform, &mut Visibility), With<Selection>>,
) {
    let (transform, visibility) = &mut *selection;
    let at = map
        .selected
        .filter(|_| map.active)
        .and_then(|plot| super::plot_center(&country.0, plot));
    match at {
        Some(at) => {
            transform.translation = at + Vec3::Y * 2.0;
            visibility.set_if_neq(Visibility::Inherited);
        }
        None => {
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
}

/// Подписи месторождений города, о которых игрок знает. На слое «Недра» — все и с остатком руды,
/// без него — только найденные разведкой: у открытых есть вывеска в самом городе.
pub fn marks(
    country: &Country,
    game: &Game,
    city: CityId,
    layer: bool,
) -> Vec<(DepositId, String)> {
    let known = country.city(city).deposits.iter().copied();
    known
        .filter(|&id| game.company().knows(country, id))
        .filter(|&id| layer || country.deposit(id).hidden)
        .map(|id| {
            let deposit = country.deposit(id);
            let name = deposit.resource.def().name;
            let text = if layer {
                let left = pieces(game.reserve_left(country, id).floor());
                tr!("{name}\nзапас {reserve}", name, reserve = left)
            } else {
                tr!("{name} (разведано)", name)
            };
            (id, text)
        })
        .collect()
}

/// Метки месторождений: у найденного разведкой камень и подпись видны и вне карты
/// (`showDiscovered`), на слое «Недра» подписи крупнее, а клетки залежей цветные.
#[allow(clippy::too_many_arguments)]
fn deposits(
    mut commands: Commands,
    map: Res<MapView>,
    current: Res<Current>,
    active: Res<ActiveCity>,
    country: Res<GameCountry>,
    look: Res<Look>,
    mut shown: Query<(Entity, &Mark, Option<&mut Text>)>,
    mut last: Local<Option<(CityId, bool, Vec<DepositId>)>>,
) {
    let (Some(snapshot), true) = (&current.0, active.plan.is_some()) else {
        *last = None;
        return;
    };
    let layer = map.active && map.layer == Layer::Deposits;
    let same = |l: &(CityId, bool, Vec<DepositId>)| (l.0, l.1) == (active.id, layer);
    if last.as_ref().is_some_and(same) && !current.is_changed() && !active.is_changed() {
        return;
    }
    let country = &country.0;
    let marks = marks(country, &snapshot.game, active.id, layer);
    let now = (active.id, layer, marks.iter().map(|m| m.0).collect());
    // те же залежи — меняется только остаток; после смены города меток ещё нет
    if last.as_ref() == Some(&now) && shown.is_empty() == marks.is_empty() {
        for (_, mark, text) in &mut shown {
            let new = marks.iter().find(|m| m.0 == mark.0);
            if let (Some(mut text), Some((_, new))) = (text, new) {
                text.set_if_neq(Text(new.clone()));
            }
        }
        return;
    }
    *last = Some(now);
    for (entity, ..) in &shown {
        commands.entity(entity).despawn();
    }
    for (id, text) in marks {
        let Some(at) = country
            .deposit_plot(id)
            .and_then(|p| super::plot_center(country, p))
        else {
            continue;
        };
        let found = country.deposit(id).hidden;
        if found {
            commands.spawn((
                Mark(id),
                Mesh3d(look.rock_mesh.clone()),
                MeshMaterial3d(look.rock.clone()),
                Transform::from_translation(at),
            ));
        }
        let color = if found { [255, 196, 46] } else { [255; 3] };
        let label = if layer {
            commands.spawn((
                Mark(id),
                Mesh3d(look.ore_mesh.clone()),
                MeshMaterial3d(look.ore.clone()),
                NotShadowCaster,
                Transform::from_translation(at + Vec3::Y * LAYER_Y),
            ));
            // к северу от клетки: вывеска города остаётся видна
            MapLabel::new(at + Vec3::new(0.0, LAYER_Y, -STEP), 40.0, color)
        } else {
            let mut label = MapLabel::new(at + Vec3::Y * 14.0, 9.0, color);
            label.always = true;
            label
        };
        commands.spawn((Mark(id), label, Text::new(text)));
    }
}

/// Скрытое гизмо получает пустые линии, видимое — свои.
fn hide_gizmos(
    look: Res<Look>,
    mut gizmos: Query<(&Visibility, &Lines, &mut Gizmo), Changed<Visibility>>,
) {
    for (visibility, lines, mut gizmo) in &mut gizmos {
        gizmo.handle = if visibility == Visibility::Hidden {
            look.no_lines.clone()
        } else {
            lines.0.clone()
        };
    }
}
