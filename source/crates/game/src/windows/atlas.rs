//! Карта страны в окне «Города» (`CitiesPanel.lua`, `buildMap`): море на юге и точка на город —
//! размер по числу жителей, цвет по профилю. Щелчок по точке выбирает город, колесо приближает,
//! нажатая левая кнопка двигает карту.

use bevy::{
    input::mouse::{AccumulatedMouseScroll, MouseScrollPixelsPerLine},
    prelude::*,
    ui::RelativeCursorPosition,
};
use di_core::{
    CityId,
    country::{Profile, Tier, coast_z},
};
use di_lang::Lang;

use super::{Action, Kind, Windows, cities, city_of_character};
use crate::city::{GameCountry, simulation::Current};
use crate::lines::Act;
use crate::stickers::Sticker;
use crate::widgets::{CELL, EDGE, GOLD, INK, LIGHT, UiFont, button, text};

/// Область карты страны: чуть шире мест городов.
const X: (f64, f64) = (-6250.0, 6250.0);
const Z: (f64, f64) = (-1950.0, 7250.0);
const SIZE: Vec2 = Vec2::new(556.0, 409.0);
/// Под переключателем, поиском и пояснением.
const TOP: f32 = 122.0;
/// Столько городов и меньше подписываются все.
const FEW: usize = 30;

pub struct AtlasPlugin;

impl Plugin for AtlasPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (steer, draw)
                .chain()
                .after(super::refresh)
                .in_set(super::WindowSystems),
        );
    }
}

#[derive(Component)]
struct Atlas;

/// Видимое окно карты и сама карта внутри него.
#[derive(Component)]
struct View;
#[derive(Component)]
struct Sheet;

/// Колесо и перетаскивание над картой.
fn steer(
    mut windows: ResMut<Windows>,
    view: Option<Single<&RelativeCursorPosition, With<View>>>,
    buttons: Res<ButtonInput<MouseButton>>,
    scroll: Res<AccumulatedMouseScroll>,
    pixels: Res<MouseScrollPixelsPerLine>,
    mut held: Local<Option<Vec2>>,
) {
    if windows.open != Some(Kind::Cities) || !windows.cities.map {
        *held = None;
        return;
    }
    // доли окна карты от левого верхнего угла
    let Some((over, at)) = view.and_then(|v| Some((v.cursor_over, v.normalized? + 0.5))) else {
        return;
    };
    let wheel = scroll.to_lines(&pixels).delta.y;
    if over && wheel != 0.0 {
        let times = if wheel > 0.0 { 1.25 } else { 0.8 };
        windows.cities.zoom_at(times, at);
    }
    if !buttons.pressed(MouseButton::Left) {
        *held = None;
    } else if over && buttons.just_pressed(MouseButton::Left) {
        *held = Some(at);
    } else if let Some(from) = *held
        && from != at
    {
        windows.cities.drag(at - from);
        *held = Some(at);
    }
}

pub fn spawn(body: &mut ChildSpawnerCommands) {
    body.spawn((
        Atlas,
        Visibility::Hidden,
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            top: px(TOP),
            ..default()
        },
    ));
}

fn color(profile: Profile) -> Color {
    let [r, g, b] = match profile {
        Profile::Agro => [150, 200, 80],
        Profile::Industrial => [200, 140, 90],
        Profile::Mining => [160, 160, 170],
        Profile::Timber => [40, 120, 70],
        Profile::Port => [80, 170, 230],
        Profile::Resort => [240, 200, 90],
        Profile::Business => [190, 130, 230],
    };
    Color::srgb_u8(r, g, b)
}

/// Место на карте в долях: север вверху.
fn place(x: f64, z: f64) -> Vec2 {
    Vec2::new(
        ((x - X.0) / (X.1 - X.0)) as f32,
        (1.0 - (z - Z.0) / (Z.1 - Z.0)) as f32,
    )
}

/// Что нарисовано: города, выбранный, свой, города со зданиями, масштаб.
type Drawn = (Vec<CityId>, Option<CityId>, CityId, Vec<bool>, f32, Lang);

/// Подписан ли город: чем ближе карта, тем меньшие города подписаны.
fn named(tier: Tier, zoom: f32) -> bool {
    tier == Tier::Metropolis || zoom >= 1.5 && tier == Tier::BigCity || zoom >= 2.5
}

#[allow(clippy::too_many_arguments)]
fn draw(
    mut commands: Commands,
    windows: Res<Windows>,
    current: Res<Current>,
    country: Option<Res<GameCountry>>,
    font: Option<Res<UiFont>>,
    atlas: Single<(Entity, &mut Visibility), With<Atlas>>,
    mut sheets: Query<&mut Node, With<Sheet>>,
    mut drawn: Local<Option<Drawn>>,
) {
    let (root, mut visibility) = atlas.into_inner();
    let open = windows.open == Some(Kind::Cities) && windows.cities.map;
    let (true, Some(snapshot), Some(country), Some(font)) = (open, &current.0, country, font)
    else {
        visibility.set_if_neq(Visibility::Hidden);
        return;
    };
    visibility.set_if_neq(Visibility::Inherited);
    if drawn.is_some() && !windows.is_changed() && !current.is_changed() {
        return;
    }
    let zoom = windows.cities.zoom;
    let corner = -windows.cities.corner * SIZE * zoom;
    let (country, game) = (&country.0, &snapshot.game);
    let mut shown: Vec<CityId> = country
        .city_ids()
        .filter(|&id| windows.cities.shows(country.city(id)))
        .collect();
    // маленькие точки — поверх больших
    shown.sort_by(|&a, &b| {
        let people = |id| country.city(id).population;
        people(b).total_cmp(&people(a)).then(a.cmp(&b))
    });
    let here = city_of_character(game, country);
    let own = cities::buildings(country, game);
    let own = own.into_iter().map(|n| n > 0).collect();
    let lang = di_lang::current();
    let next: Drawn = (shown, windows.cities.selected, here, own, zoom, lang);
    if drawn.as_ref() == Some(&next) {
        for mut node in &mut sheets {
            (node.left, node.top) = (px(corner.x), px(corner.y));
        }
        return;
    }
    let (shown, selected, _, own, ..) = &next;
    commands.entity(root).despawn_children();
    commands.entity(root).with_children(|p| {
        p.spawn((
            View,
            RelativeCursorPosition::default(),
            BackgroundColor(Color::srgb_u8(74, 112, 66)),
            BorderColor::all(EDGE),
            Node {
                width: px(SIZE.x),
                height: px(SIZE.y),
                border: UiRect::all(px(1)),
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .with_children(|view| {
            view.spawn((
                Sheet,
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    left: px(corner.x),
                    top: px(corner.y),
                    width: px(SIZE.x * zoom),
                    height: px(SIZE.y * zoom),
                    ..default()
                },
            ))
            .with_children(|map| {
                const STRIPS: usize = 80;
                for i in 0..STRIPS {
                    let share = |i: f64| X.0 + (X.1 - X.0) * i / STRIPS as f64;
                    let top = place(0.0, coast_z(share(i as f64 + 0.5))).y;
                    map.spawn((
                        BackgroundColor(Color::srgb_u8(47, 98, 146)),
                        Pickable::IGNORE,
                        Node {
                            position_type: PositionType::Absolute,
                            left: percent(100.0 * i as f32 / STRIPS as f32),
                            top: percent(100.0 * top),
                            width: percent(100.0 / STRIPS as f32 + 0.15),
                            height: percent(100.0 * (1.0 - top)),
                            ..default()
                        },
                    ));
                }
                for &id in shown {
                    let c = country.city(id);
                    let at = place(c.map_x, c.map_z) * SIZE * zoom;
                    let size = (8.0 + 12.0 * (c.population / 1.4e6).sqrt() as f32).floor();
                    let (ring, width) = if *selected == Some(id) {
                        (Color::srgb_u8(255, 80, 80), 3.0)
                    } else if id == here {
                        (Color::WHITE, 2.5)
                    } else if own[id.index()] {
                        (GOLD, 2.5)
                    } else {
                        (INK, 1.0)
                    };
                    let size = size + 2.0 * width;
                    map.spawn((
                        Act(Action::City(cities::Deed::Select(id))),
                        BackgroundColor(color(c.profile)),
                        BorderColor::all(ring),
                        Node {
                            position_type: PositionType::Absolute,
                            left: px(at.x - size / 2.0),
                            top: px(at.y - size / 2.0),
                            width: px(size),
                            height: px(size),
                            border: UiRect::all(px(width)),
                            border_radius: BorderRadius::MAX,
                            ..default()
                        },
                    ));
                }
                // подписи — поверх всех точек
                for &id in shown {
                    let c = country.city(id);
                    let named = named(c.tier, zoom)
                        || shown.len() <= FEW
                        || *selected == Some(id)
                        || id == here;
                    if !named {
                        continue;
                    }
                    let at = place(c.map_x, c.map_z) * SIZE * zoom;
                    map.spawn((
                        Pickable::IGNORE,
                        Node {
                            position_type: PositionType::Absolute,
                            left: px(at.x - 80.0),
                            top: px(at.y + 9.0),
                            width: px(160),
                            justify_content: JustifyContent::Center,
                            ..default()
                        },
                    ))
                    .with_child((
                        text(&font.0, &c.name, 11., Color::WHITE),
                        TextShadow {
                            offset: Vec2::splat(1.0),
                            color: Color::BLACK,
                        },
                    ));
                }
            });
            view.spawn(Node {
                position_type: PositionType::Absolute,
                right: px(8),
                top: px(8),
                flex_direction: FlexDirection::Column,
                row_gap: px(6),
                width: px(40),
                ..default()
            })
            .with_children(|p| {
                for (label, closer) in [("+", true), ("−", false)] {
                    let act = Act(Action::City(cities::Deed::Zoom(closer)));
                    button(p, &font.0, label, CELL, act);
                }
            });
        });
        // условные цвета справа от карты
        p.spawn(Node {
            flex_direction: FlexDirection::Column,
            position_type: PositionType::Absolute,
            left: px(SIZE.x + 14.0),
            row_gap: px(8),
            width: px(170),
            ..default()
        })
        .with_children(|legend| {
            for &profile in Profile::ALL {
                legend
                    .spawn(Node {
                        align_items: AlignItems::Center,
                        column_gap: px(8),
                        ..default()
                    })
                    .with_children(|r| {
                        r.spawn((
                            BackgroundColor(color(profile)),
                            Node {
                                width: px(14),
                                height: px(14),
                                border_radius: BorderRadius::MAX,
                                ..default()
                            },
                        ));
                        r.spawn(Sticker::profile(profile).sized(28.));
                        r.spawn(text(&font.0, profile.def().name, 13., LIGHT));
                    });
            }
        });
    });
    *drawn = Some(next);
}
