//! Интерфейс персонажа: окно мини-игры, подсказка действия внизу экрана и окно персонажа (C).
//! Данные — [`super::minigame::MiniGame::view`] и [`super::sheet::contents`].

use bevy::{picking::events::PointerClick, prelude::*};
use di_core::{Command, Stat};
use di_lang::tr;

use super::{
    Toast, Walking, Work,
    minigame::Shape,
    sheet::{self, Line},
};
use crate::city::{
    catalog::Rgb,
    simulation::{Current, Session},
};
use crate::widgets::{
    CELL, EDGE, GOLD, INK as PANEL, LIGHT as MUTED, OFF, button, card, card_node,
};

/// Поле мини-игры в точках интерфейса.
const FIELD: Vec2 = Vec2::new(600.0, 270.0);
const TEXT: Color = Color::WHITE;

pub struct UiPlugin;

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Picks>()
            .init_resource::<SheetOpen>()
            .add_systems(Startup, spawn)
            .add_systems(
                PreUpdate,
                collect.after(bevy::picking::PickingSystems::Last),
            )
            .add_systems(
                Update,
                (bar, field, sheet_toggle, sheet_draw)
                    .after(super::PersonSystems)
                    .run_if(not(resource_exists::<di_game::lobby::Lobby>)),
            );
    }
}

/// Кнопки мини-игры, нажатые в этом кадре.
#[derive(Resource, Default)]
pub struct Picks(pub Vec<usize>);

#[derive(Resource, Default, PartialEq)]
pub struct SheetOpen(pub bool);

#[derive(Component)]
struct Bar;
#[derive(Component)]
struct GameRoot;
#[derive(Component)]
struct GameTitle;
#[derive(Component)]
struct GameHint;
#[derive(Component)]
struct GameField;
#[derive(Component)]
struct GameButton(usize);
#[derive(Component)]
struct SheetRoot;
#[derive(Component)]
struct TrainButton(Stat);

#[derive(Resource)]
struct Font(Handle<bevy::text::Font>);

fn color(c: Rgb) -> Color {
    Color::srgb_u8(c[0], c[1], c[2])
}

fn spawn(mut commands: Commands, assets: Res<AssetServer>) {
    let font = assets.load("fonts/FiraSans-Bold.ttf");
    commands.insert_resource(Font(font.clone()));
    let text = |size: f32, c: Color| {
        (
            TextFont::from_font_size(size).with_font(font.clone()),
            TextColor(c),
        )
    };
    commands.spawn((
        Bar,
        Text::default(),
        text(17.0, TEXT),
        TextLayout::justify(Justify::Center),
        Node {
            position_type: PositionType::Absolute,
            bottom: px(70),
            left: percent(50),
            padding: UiRect::axes(px(14), px(8)),
            border_radius: BorderRadius::all(px(8)),
            ..default()
        },
        UiTransform::from_translation(Val2::percent(-50.0, 0.0)),
        BackgroundColor(Color::srgba(0.06, 0.07, 0.11, 0.82)),
        GlobalZIndex(20),
        Visibility::Hidden,
    ));
    // мини-игра: затемнение во весь экран ловит щелчки, посередине карточка
    commands
        .spawn((
            GameRoot,
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.45)),
            GlobalZIndex(40),
            Visibility::Hidden,
        ))
        .with_children(|root| {
            root.spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::all(px(16)),
                    row_gap: px(6),
                    border: UiRect::all(px(4)),
                    border_radius: BorderRadius::all(px(18)),
                    ..default()
                },
                BackgroundColor(PANEL),
                BorderColor::all(EDGE),
            ))
            .with_children(|card| {
                card.spawn((GameTitle, Text::default(), text(22.0, GOLD)));
                card.spawn((GameHint, Text::default(), text(14.0, MUTED)));
                card.spawn((
                    GameField,
                    Node {
                        width: px(FIELD.x),
                        height: px(FIELD.y),
                        border_radius: BorderRadius::all(px(12)),
                        overflow: Overflow::clip(),
                        ..default()
                    },
                    BackgroundColor(Color::srgb_u8(30, 34, 52)),
                ));
            });
        });
    commands.spawn((
        SheetRoot,
        Node {
            right: px(14),
            top: px(crate::hud::HEIGHT + 12.0),
            width: px(560),
            ..card_node()
        },
        card(),
        GlobalZIndex(15),
        Visibility::Hidden,
    ));
}

fn collect(
    mut picks: ResMut<Picks>,
    mut clicks: MessageReader<PointerClick>,
    buttons: Query<&GameButton>,
    train: Query<&TrainButton>,
    session: Option<Res<Session>>,
    mut toast: ResMut<Toast>,
    time: Res<Time<Real>>,
) {
    picks.0.clear();
    for click in clicks.read() {
        if let Ok(b) = buttons.get(click.entity) {
            picks.0.push(b.0);
        }
        if let (Ok(t), Some(session)) = (train.get(click.entity), &session) {
            session.send(Command::Train(t.0));
            toast.wait(time.elapsed_secs());
        }
    }
}

/// Подсказка действия или ответ экономики.
fn bar(
    toast: Res<Toast>,
    walking: Res<Walking>,
    work: Res<Work>,
    bar: Single<(&mut Text, &mut TextColor, &mut Visibility), With<Bar>>,
) {
    let (mut text, mut tint, mut visibility) = bar.into_inner();
    let (line, c) = match (&toast.message, &toast.prompt) {
        (Some((m, ok)), _) => (
            m.to_string(),
            if *ok {
                Color::srgb_u8(150, 240, 140)
            } else {
                Color::srgb_u8(255, 120, 120)
            },
        ),
        (None, Some(p)) => (p.clone(), TEXT),
        (None, None) => (String::new(), TEXT),
    };
    // ответ на занятие виден и на карте
    let show = (walking.0 || toast.message.is_some()) && work.game.is_none() && !line.is_empty();
    visibility.set_if_neq(if show {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    if text.0 != line {
        text.0 = line;
    }
    tint.set_if_neq(TextColor(c));
}

/// Поле мини-игры: перестроить, только если поменялся состав фигур; иначе подвинуть.
#[allow(clippy::too_many_arguments)]
fn field(
    mut commands: Commands,
    work: Res<Work>,
    font: Res<Font>,
    root: Single<&mut Visibility, With<GameRoot>>,
    mut title: Single<&mut Text, (With<GameTitle>, Without<GameHint>)>,
    mut hint: Single<&mut Text, (With<GameHint>, Without<GameTitle>)>,
    area: Single<(Entity, Option<&Children>), With<GameField>>,
    mut nodes: Query<(&mut Node, &mut UiTransform, &mut BackgroundColor), Without<GameField>>,
    mut shown: Local<Vec<Shape>>,
) {
    let mut visibility = root.into_inner();
    let Some(game) = &work.game else {
        visibility.set_if_neq(Visibility::Hidden);
        shown.clear();
        return;
    };
    visibility.set_if_neq(Visibility::Inherited);
    title.set_if_neq(Text(game.title.to_string()));
    let hint_text = game.verdict().map_or_else(
        || tr!("{hint}   ·   Esc — сдаться", hint = game.hint),
        String::from,
    );
    if hint.0 != hint_text {
        hint.0 = hint_text;
    }
    let view = game.view();
    let (area, children) = area.into_inner();
    let same_set = view.len() == shown.len()
        && view
            .iter()
            .zip(shown.iter())
            .all(|(a, b)| a.text == b.text && a.button == b.button && a.color == b.color);
    if same_set && children.is_some_and(|c| c.len() == view.len()) {
        for (s, &child) in view.iter().zip(children.into_iter().flatten()) {
            if let Ok((mut node, mut ui, _)) = nodes.get_mut(child) {
                node.left = px(s.x * FIELD.x);
                node.top = px(s.y * FIELD.y);
                node.width = px(s.w * FIELD.x);
                node.height = px(s.h * FIELD.y);
                ui.rotation = Rot2::degrees(s.turn);
            }
        }
        *shown = view;
        return;
    }
    commands.entity(area).despawn_children();
    for s in &view {
        let mut e = commands.spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(s.x * FIELD.x),
                top: px(s.y * FIELD.y),
                width: px(s.w * FIELD.x),
                height: px(s.h * FIELD.y),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                border_radius: BorderRadius::all(px(6)),
                ..default()
            },
            UiTransform::from_rotation(Rot2::degrees(s.turn)),
            BackgroundColor(s.color.map_or(Color::NONE, color)),
            ChildOf(area),
        ));
        if let Some(id) = s.button {
            e.insert(GameButton(id));
        }
        if !s.text.is_empty() {
            // ступенями: каждый новый размер шрифта заново рисует буквы, а это долгий кадр
            let size = ((s.h * FIELD.y * 0.42 / 2.0).round() * 2.0).clamp(12.0, 18.0);
            e.with_child((
                Text::new(s.text.clone()),
                TextFont::from_font_size(size).with_font(font.0.clone()),
                TextColor(color(s.text_color)),
                TextLayout::justify(Justify::Center),
                Pickable::IGNORE,
            ));
        }
    }
    *shown = view;
}

fn sheet_toggle(
    keys: Res<ButtonInput<KeyCode>>,
    mut open: ResMut<SheetOpen>,
    map: Res<crate::map::MapView>,
    mut on_map: Local<bool>,
) {
    // переход на карту закрывает окно: справа там панель здания
    if map.active && !*on_map {
        open.set_if_neq(SheetOpen(false));
    }
    *on_map = map.active;
    if keys.just_pressed(KeyCode::KeyC) {
        open.0 = !open.0;
    }
}

/// Окно персонажа: перерисовать, только если строки поменялись.
fn sheet_draw(
    mut commands: Commands,
    open: Res<SheetOpen>,
    current: Res<Current>,
    font: Res<Font>,
    root: Single<(Entity, &mut Visibility), With<SheetRoot>>,
    mut shown: Local<Vec<Line>>,
    mouse: Res<ButtonInput<MouseButton>>,
) {
    let (root, mut visibility) = root.into_inner();
    let lines = match (&current.0, open.0) {
        (Some(s), true) => sheet::contents(&s.game),
        _ => Vec::new(),
    };
    visibility.set_if_neq(if lines.is_empty() {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    });
    // нажатая кнопка должна дожить до отпускания, иначе щелчок пропадёт
    if lines == *shown || open.0 && !shown.is_empty() && mouse.pressed(MouseButton::Left) {
        return;
    }
    commands.entity(root).despawn_children();
    let f = |size: f32| TextFont::from_font_size(size).with_font(font.0.clone());
    if !lines.is_empty() {
        commands.spawn((
            Text::new(tr!("Персонаж  ·  C — закрыть")),
            f(20.0),
            TextColor(GOLD),
            ChildOf(root),
        ));
    }
    for line in &lines {
        match line {
            Line::Energy(t) => {
                commands.spawn((
                    Text::new(t.clone()),
                    f(14.0),
                    TextColor(Color::srgb_u8(120, 200, 255)),
                    ChildOf(root),
                ));
            }
            Line::Stat {
                stat,
                title,
                desc,
                progress,
                train,
                can,
            } => {
                let row = commands
                    .spawn((
                        Node {
                            column_gap: px(10),
                            padding: UiRect::all(px(8)),
                            align_items: AlignItems::Center,
                            border_radius: BorderRadius::all(px(10)),
                            ..default()
                        },
                        BackgroundColor(CELL),
                        ChildOf(root),
                    ))
                    .id();
                let col = commands
                    .spawn((
                        Node {
                            flex_direction: FlexDirection::Column,
                            flex_grow: 1.0,
                            row_gap: px(3),
                            ..default()
                        },
                        ChildOf(row),
                    ))
                    .id();
                commands.spawn((
                    Text::new(title.clone()),
                    f(15.0),
                    TextColor(TEXT),
                    ChildOf(col),
                ));
                commands.spawn((
                    Text::new(desc.clone()),
                    f(11.0),
                    TextColor(MUTED),
                    ChildOf(col),
                ));
                let track = commands
                    .spawn((
                        Node {
                            width: percent(100),
                            height: px(6),
                            border_radius: BorderRadius::all(px(3)),
                            ..default()
                        },
                        BackgroundColor(Color::srgb_u8(28, 30, 46)),
                        ChildOf(col),
                    ))
                    .id();
                commands.spawn((
                    Node {
                        width: percent(progress * 100.0),
                        height: percent(100),
                        border_radius: BorderRadius::all(px(3)),
                        ..default()
                    },
                    BackgroundColor(GOLD),
                    ChildOf(track),
                ));
                if let Some(label) = train {
                    let place = Node {
                        width: px(150),
                        flex_shrink: 0.0,
                        ..default()
                    };
                    commands.spawn((place, ChildOf(row))).with_children(|p| {
                        let color = if *can { GOLD } else { OFF };
                        button(p, &font.0, label, color, TrainButton(*stat));
                    });
                }
            }
        }
    }
    *shown = lines;
}
