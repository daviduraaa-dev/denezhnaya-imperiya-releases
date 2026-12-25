//! Подписи карты: районы, леса и месторождения. В Roblox это
//! `BillboardGui` с размером в стадах — подпись растёт и мельчает вместе с картой.

use bevy::prelude::*;

use super::MapView;
use crate::person::Walker;

/// Дальше подпись не видна (`MaxDistance`).
const MAX_DISTANCE: f32 = 6000.0;
const MIN_PIXELS: f32 = 7.0;
const MAX_PIXELS: f32 = 80.0;
/// Размер, в котором рисуются буквы; на экране он масштабируется.
const FONT: f32 = 40.0;
/// `TextScaled` оставляет поля: строка занимает не всю высоту рамки.
const FILL: f32 = 0.8;

pub struct LabelsPlugin;

impl Plugin for LabelsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, dress)
            .add_systems(PostUpdate, follow.before(bevy::ui::UiSystems::Layout));
    }
}

/// Подпись в точке мира; `line` — высота строки в стадах.
#[derive(Component, Clone, Debug)]
pub struct MapLabel {
    pub at: Vec3,
    pub line: f32,
    pub color: [u8; 3],
    /// Видна и вне карты.
    pub always: bool,
}

impl MapLabel {
    pub fn new(at: Vec3, line: f32, color: [u8; 3]) -> Self {
        Self {
            at,
            line,
            color,
            always: false,
        }
    }
}

/// Новой подписи — шрифт, цвет и тень.
fn dress(
    mut commands: Commands,
    assets: Res<AssetServer>,
    added: Query<(Entity, &MapLabel), Added<MapLabel>>,
) {
    for (entity, label) in &added {
        let [r, g, b] = label.color;
        commands.entity(entity).insert((
            TextFont::from_font_size(FONT).with_font(assets.load("fonts/FiraSans-Bold.ttf")),
            TextColor(Color::srgb_u8(r, g, b)),
            TextShadow {
                offset: Vec2::splat(2.0),
                color: Color::srgba(0.0, 0.0, 0.0, 0.6),
            },
            TextLayout::justify(Justify::Center).with_no_wrap(),
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            Pickable::IGNORE,
        ));
    }
}

fn follow(
    scale: Res<UiScale>,
    map: Res<MapView>,
    walker: Res<Walker>,
    camera: Single<(&Camera, &Projection, &Transform), With<Camera3d>>,
    mut labels: Query<(
        &MapLabel,
        &ComputedNode,
        &mut UiTransform,
        &mut Visibility,
        &mut ZIndex,
    )>,
) {
    let (camera, projection, transform) = *camera;
    // камеру карты двигают в этом же кадре, глобальное положение ещё старое
    let place = &GlobalTransform::from(*transform);
    let (Projection::Perspective(lens), Some(view)) = (projection, camera.logical_viewport_size())
    else {
        return;
    };
    // пикселей в одном стаде на расстоянии 1
    let zoom = view.y / 2.0 / (lens.fov / 2.0).tan();
    let eye = place.translation();
    // из комнаты видно только её подписи: улицу закрывают стены
    let room = walker.inside.filter(|_| !map.active);
    for (label, node, mut ui, mut visibility, mut order) in &mut labels {
        let far = eye.distance(label.at);
        let pixels = label.line * FILL * zoom / far.max(1.0);
        let wanted = (map.active || label.always)
            && far < MAX_DISTANCE
            && pixels > MIN_PIXELS
            && room.is_none_or(|r| r.holds(label.at));
        let spot = camera.world_to_viewport(place, label.at).ok();
        let Some(spot) = spot.filter(|_| wanted) else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        visibility.set_if_neq(Visibility::Inherited);
        order.set_if_neq(ZIndex(-(far as i32)));
        let size = node.size() * node.inverse_scale_factor();
        // UiScale растягивает и сдвиги: делим, чтобы надпись осталась над своей точкой
        let corner = spot / scale.0 - size / 2.0;
        ui.translation = Val2::px(corner.x, corner.y);
        ui.scale = Vec2::splat(pixels.min(MAX_PIXELS) / (FONT * scale.0));
    }
}
