//! Оформление окон в партии по макету интерфейса (ветка `work/map-and-design`, `docs/design`):
//! тёмно-синие панели с латунной кромкой, золото — главное действие и текущий выбор, кнопки с
//! объёмом и бликом при наведении (`di_game::lobby::button_finish`). Здесь только вид: что
//! показывать, решают модули окон.

use bevy::{
    input::{
        InputSystems,
        keyboard::{Key, KeyboardInput, keyboard_input_system},
    },
    picking::hover::HoverMap,
    prelude::*,
};
use di_game::lobby::{Feedback, Spoken, button_finish};
use di_lang::Phrase;

pub const INK: Color = Color::srgba(0.035, 0.076, 0.13, 0.97);
pub const EDGE: Color = Color::srgb_u8(170, 139, 88);
pub const CELL: Color = Color::srgb_u8(26, 47, 73);
pub const LIGHT: Color = Color::srgb_u8(189, 208, 227);
pub const GOLD: Color = Color::srgb_u8(243, 199, 123);
pub const RED: Color = Color::srgb_u8(139, 53, 60);
pub const SEA: Color = Color::srgb_u8(26, 64, 78);
/// Недоступная кнопка.
pub const OFF: Color = Color::srgb_u8(57, 58, 62);

pub struct WidgetsPlugin;

impl Plugin for WidgetsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, load_font)
            .add_systems(Update, retell.run_if(resource_exists_and_changed::<Spoken>))
            .add_systems(
                Update,
                astray.run_if(|| di_lang::current() == di_lang::Lang::Long),
            )
            .add_systems(
                PreUpdate,
                letter_m.after(keyboard_input_system).in_set(InputSystems),
            )
            .add_systems(PreUpdate, hover.after(bevy::picking::PickingSystems::Last));
    }
}

/// Шрифт окон с кириллицей.
#[derive(Resource, Clone)]
pub struct UiFont(pub Handle<Font>);

fn load_font(mut commands: Commands, assets: Res<AssetServer>) {
    commands.insert_resource(UiFont(assets.load("fonts/FiraSans-Bold.ttf")));
}

/// Надпись, которая ставится один раз и живёт долго: при смене языка её надо написать заново.
#[derive(Component, Clone)]
#[require(Text)]
pub struct Said(pub Phrase);

fn retell(mut labels: Query<(&Said, &mut Text)>) {
    for (said, mut text) in &mut labels {
        text.0 = said.0.to_string();
    }
}

/// Такая надпись вместе с текстом на нынешнем языке.
pub fn said(phrase: impl Into<Phrase>) -> impl Bundle {
    let phrase = phrase.into();
    (Text::new(phrase.to_string()), Said(phrase))
}

/// Игра читает место клавиши, а «M» на французской клавиатуре стоит справа от «L»: карту
/// открывает и буква. Остальные буквы подсказок стоят на своих местах.
fn letter_m(mut typed: MessageReader<KeyboardInput>, mut keys: ResMut<ButtonInput<KeyCode>>) {
    for input in typed.read().filter(|i| i.key_code != KeyCode::KeyM) {
        if matches!(&input.logical_key, Key::Character(c) if c.eq_ignore_ascii_case("m")) {
            if input.state.is_pressed() {
                keys.press(KeyCode::KeyM);
            } else {
                keys.release(KeyCode::KeyM);
            }
        }
    }
}

/// `--lang long`: кириллица на экране — надпись, которая обошла перевод.
fn astray(texts: Query<&Text, Changed<Text>>, mut told: Local<std::collections::HashSet<String>>) {
    for text in &texts {
        let russian = text.0.chars().any(|c| ('А'..='я').contains(&c));
        if russian && told.insert(text.0.clone()) {
            println!("мимо перевода: {:?}", text.0);
        }
    }
}

/// Кнопка окна в партии: наведение и нажатие подсвечивают её.
#[derive(Component)]
pub struct Pressable;

/// Наведение берётся из выбора указателем Bevy, как и щелчки.
fn hover(
    map: Res<HoverMap>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut buttons: Query<(Entity, &mut Feedback), With<Pressable>>,
) {
    let held = mouse.pressed(MouseButton::Left);
    for (entity, mut feedback) in &mut buttons {
        let over = map.0.values().any(|hits| hits.contains_key(&entity));
        feedback.set_if_neq(Feedback::new(over, false, held));
    }
}

pub fn text(font: &Handle<Font>, s: impl ToString, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(s.to_string()),
        TextFont::from_font_size(size).with_font(font.clone()),
        TextColor(color),
        Pickable::IGNORE,
    )
}

/// Панель: тёмная подложка, латунная кромка, тень.
pub fn card() -> impl Bundle {
    (
        BackgroundColor(INK),
        BorderColor::all(EDGE),
        BoxShadow::new(Color::srgba(0., 0., 0., 0.46), px(0), px(8), px(1), px(20)),
    )
}

/// Разметка панели: столбец с отступами и скруглением.
pub fn card_node() -> Node {
    Node {
        position_type: PositionType::Absolute,
        flex_direction: FlexDirection::Column,
        border: UiRect::all(px(2)),
        padding: UiRect::all(px(14)),
        row_gap: px(6),
        border_radius: BorderRadius::all(px(10)),
        ..default()
    }
}

/// Строка: элементы по краям, посередине по высоте.
pub fn row() -> Node {
    Node {
        align_items: AlignItems::Center,
        column_gap: px(6),
        justify_content: JustifyContent::SpaceBetween,
        flex_shrink: 0.0,
        ..default()
    }
}

/// Кнопка с объёмом: золотая — главное действие или выбранное, прочие — тёмные.
pub fn button(
    parent: &mut ChildSpawnerCommands,
    font: &Handle<Font>,
    label: impl ToString,
    color: Color,
    key: impl Bundle,
) {
    button_with(parent, font, label, color, key, ());
}

/// То же, но с меткой на надписи: её текст можно менять, не пересоздавая кнопку.
pub fn button_with(
    parent: &mut ChildSpawnerCommands,
    font: &Handle<Font>,
    label: impl ToString,
    color: Color,
    key: impl Bundle,
    label_key: impl Bundle,
) {
    let label = label.to_string();
    let size = if label.contains('\n') { 13. } else { 14. };
    let fg = if color == GOLD { INK } else { Color::WHITE };
    parent
        .spawn((
            key,
            Pressable,
            button_finish(color),
            BorderColor::all(if color == GOLD {
                EDGE
            } else {
                Color::srgb_u8(10, 22, 39)
            }),
            Node {
                min_height: px(34),
                padding: UiRect::axes(px(8), px(6)),
                border_radius: BorderRadius::all(px(6)),
                border: UiRect {
                    bottom: px(3),
                    ..default()
                },
                flex_grow: 1.,
                flex_shrink: 0.,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .with_child((
            label_key,
            text(font, label, size, fg),
            TextLayout::justify(Justify::Center),
        ));
}
