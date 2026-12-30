//! Надписи над фирмами, рудой и зданиями игрока. В Roblox это были таблички в мире; здесь — текст
//! интерфейса, который следует за точкой мира и уменьшается с расстоянием.

use crate::widgets::said;
use bevy::prelude::*;

use super::{
    catalog::Catalog,
    chunk::Overrides,
    plan::{CityPlan, Placement, Sign},
    stream::{ActiveCity, CityStage},
};
use crate::{
    map::MapView,
    person::{Walker, hidden_lot},
};

/// Мельче надпись не прочесть.
const MIN_PIXELS: f32 = 9.0;
const MAX_PIXELS: f32 = 34.0;
/// Ниже этого дом надпись над фирмой не закроет.
const TALL: f32 = 18.0;
/// Размер, в котором рисуются буквы; на экране он масштабируется.
const FONT: f32 = 32.0;

pub struct SignsPlugin;

impl Plugin for SignsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Towers>()
            .add_systems(Update, spawn.run_if(in_state(CityStage::Ready)))
            .add_systems(OnEnter(CityStage::Loading), clear)
            .add_systems(
                PostUpdate,
                follow
                    .run_if(in_state(CityStage::Ready))
                    .before(bevy::ui::UiSystems::Layout),
            );
    }
}

/// Высокие здания города: надписи за ними не видны, как таблички в исходной игре.
#[derive(Resource, Default)]
struct Towers(Vec<Tower>);

struct Tower {
    at: Vec3,
    /// Поворот из мира в оси здания.
    turn: Quat,
    half: Vec3,
}

impl Tower {
    fn new(catalog: &Catalog, place: &Placement) -> Option<Self> {
        let model = catalog.model(place.model);
        let top = model.assemble(place.body).1 * place.scale;
        if place.small || top < TALL || model.file.starts_with("props") {
            return None;
        }
        let (middle, half) = model.footprint();
        // края вида — крыльцо, козырёк и двор; стены уже
        let half = (half * 0.8 * place.scale).extend(top / 2.0).xzy();
        let middle = (middle * place.scale).extend(top / 2.0).xzy();
        Some(Self {
            at: place.at + place.rotation() * middle,
            turn: place.rotation().inverse(),
            half,
        })
    }

    /// Пересекает ли здание отрезок от глаза до надписи.
    fn hides(&self, eye: Vec3, sign: Vec3) -> bool {
        let from = self.turn * (eye - self.at);
        let step = self.turn * (sign - eye);
        let (mut enter, mut leave) = (0.0f32, 1.0f32);
        for axis in 0..3 {
            if step[axis].abs() < 1e-4 {
                if from[axis].abs() > self.half[axis] {
                    return false;
                }
                continue;
            }
            let a = (-self.half[axis] - from[axis]) / step[axis];
            let b = (self.half[axis] - from[axis]) / step[axis];
            enter = enter.max(a.min(b));
            leave = leave.min(a.max(b));
        }
        enter < leave
    }
}

fn towers(plan: &CityPlan, overrides: &Overrides, catalog: &Catalog) -> Vec<Tower> {
    let lots = plan.cells.iter().enumerate();
    lots.flat_map(|(i, cell)| &overrides.get(&i).unwrap_or(&cell.lot).models)
        .filter_map(|place| Tower::new(catalog, place))
        .collect()
}

#[derive(Component)]
struct SignLabel(Sign);

fn clear(mut commands: Commands, labels: Query<Entity, With<SignLabel>>) {
    for entity in &labels {
        commands.entity(entity).despawn();
    }
}

/// Город построен или в нём что-то построили: поставить новые надписи и убрать лишние. Остальные не
/// трогаем: разметка сразу всех надписей города занимает больше 10 мс.
fn spawn(
    mut commands: Commands,
    active: Res<ActiveCity>,
    assets: Res<AssetServer>,
    old: Query<(Entity, &SignLabel)>,
    mut shown: Local<Vec<Sign>>,
    mut high: ResMut<Towers>,
) {
    let Some(plan) = &active.plan else { return };
    let signs = plan.signs.iter().chain(&active.player_signs);
    if !old.is_empty() && signs.clone().eq(shown.iter()) {
        return;
    }
    *shown = signs.cloned().collect();
    let mut fresh: Vec<&Sign> = shown.iter().collect();
    for (entity, label) in &old {
        match fresh.iter().position(|sign| **sign == label.0) {
            Some(i) => {
                fresh.swap_remove(i);
            }
            None => commands.entity(entity).despawn(),
        }
    }
    high.0 = towers(plan, &active.overrides, &active.library.catalog);
    let bold = assets.load("fonts/FiraSans-Bold.ttf");
    for sign in fresh {
        let [r, g, b] = sign.color;
        commands.spawn((
            SignLabel(sign.clone()),
            said(sign.text.clone()),
            TextFont::from_font_size(FONT).with_font(bold.clone()),
            TextColor(Color::srgb_u8(r, g, b)),
            TextShadow {
                offset: Vec2::splat(2.0),
                color: Color::srgba(0.0, 0.0, 0.0, 0.8),
            },
            TextLayout::no_wrap(),
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            Visibility::Hidden,
        ));
    }
}

fn follow(
    scale: Res<UiScale>,
    (walker, map): (Res<Walker>, Res<MapView>),
    camera: Single<(&Camera, &Projection, &Transform), With<Camera3d>>,
    towers: Res<Towers>,
    mut labels: Query<(
        &SignLabel,
        &ComputedNode,
        &mut UiTransform,
        &mut Visibility,
        &mut ZIndex,
    )>,
) {
    let (camera, projection, transform) = *camera;
    let Projection::Perspective(lens) = projection else {
        return;
    };
    let Some(view) = camera.logical_viewport_size() else {
        return;
    };
    let place = GlobalTransform::from(*transform);
    // стены комнаты закрывают улицу
    let indoors = hidden_lot(&walker, &map).is_some();
    // пикселей в одном стаде на расстоянии 1
    let zoom = view.y / 2.0 / (lens.fov / 2.0).tan();
    for (label, node, mut ui, mut visibility, mut order) in &mut labels {
        let far = transform.translation.distance(label.0.at);
        let pixels = label.0.size * 0.45 * zoom / far.max(1.0);
        // Не проецируем мелкие надписи и не проверяем перекрытие домами
        // для табличек, целиком ушедших за границу окна.
        let size = node.size() * node.inverse_scale_factor();
        let factor = pixels.min(MAX_PIXELS) / (FONT * scale.0);
        let margin = size * factor * scale.0 * 0.5;
        let spot = (pixels > MIN_PIXELS && !indoors)
            .then(|| camera.world_to_viewport(&place, label.0.at).ok())
            .flatten()
            .filter(|p| p.cmpge(-margin).all() && p.cmple(view + margin).all())
            .filter(|_| {
                !towers
                    .0
                    .iter()
                    .any(|t| t.hides(transform.translation, label.0.at))
            });
        let Some(spot) = spot else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        visibility.set_if_neq(Visibility::Inherited);
        order.set_if_neq(ZIndex(-(far as i32)));
        // UiScale растягивает и сдвиги: делим, чтобы надпись осталась над своей точкой
        let corner = spot / scale.0 - size / 2.0;
        ui.set_if_neq(UiTransform {
            translation: Val2::px(corner.x, corner.y),
            scale: Vec2::splat(factor),
            ..default()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tower_hides_only_what_is_behind_it() {
        let tower = Tower {
            at: Vec3::new(0.0, 50.0, 0.0),
            turn: Quat::from_rotation_y(0.5),
            half: Vec3::new(20.0, 50.0, 15.0),
        };
        let eye = Vec3::new(0.0, 30.0, 200.0);
        assert!(tower.hides(eye, Vec3::new(0.0, 20.0, -100.0)));
        assert!(!tower.hides(eye, Vec3::new(0.0, 20.0, 60.0)), "перед домом");
        assert!(!tower.hides(eye, Vec3::new(150.0, 20.0, -100.0)), "сбоку");
        assert!(
            !tower.hides(eye, Vec3::new(0.0, 250.0, -100.0)),
            "над крышей"
        );
    }
}
