//! Чат партии по сети: кнопка и свежие строки внизу, по Enter — окошко с историей и вводом.
//! Пока оно открыто, клавиши игры не срабатывают; Esc закрывает. Правила и защита — в `di_core::net`.

use bevy::{
    input::{ButtonState, keyboard::KeyboardInput},
    picking::events::PointerClick,
    prelude::*,
    text::LineBreak,
};
use di_core::net::{CHAT_TEXT, ChatLine, Lines};
use di_lang::{Lang, Phrase, tr};
use std::sync::Arc;

use crate::{
    city::simulation::{Current, Session},
    lines::{PINK, Scrolls, Typing},
    widgets::{CELL, GOLD, INK, LIGHT, UiFont, button, card, card_node, text},
};

/// Сколько свежих строк видно при закрытом окошке и сколько секунд.
const SHOWN: usize = 5;
const LIFE: f32 = 12.0;

pub struct ChatPlugin;

impl Plugin for ChatPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Chat>()
            .add_systems(
                PreUpdate,
                typing
                    .after(bevy::input::InputSystems)
                    .before(crate::lines::typing),
            )
            .add_systems(
                Update,
                (press, collect, draw).chain().after(crate::map::MapSystems),
            );
    }
}

#[derive(Resource, Default)]
pub struct Chat {
    pub open: bool,
    /// Недописанное сообщение остаётся, даже если окошко закрыть.
    text: String,
    /// Последнее отправленное: возвращается в строку, если хозяин его не принял.
    sent: String,
    /// Почему сообщение не ушло.
    error: Option<Phrase>,
    lines: Lines,
    unread: usize,
    /// Сколько последних строк ещё видно при закрытом окошке и до какого времени.
    recent: usize,
    until: f32,
}

/// Ввод сообщения. Стоит раньше всех, кто читает клавиши.
pub fn typing(
    mut chat: ResMut<Chat>,
    session: Option<Res<Session>>,
    field: Res<Typing>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut input: MessageReader<KeyboardInput>,
) {
    let Some(session) = session.filter(|s| s.is_shared()) else {
        input.clear();
        return;
    };
    // клавиатуру заняло поле большого окна
    if field.field.is_some() {
        if chat.open {
            chat.open = false;
        }
        input.clear();
        return;
    }
    // удержанная клавиша второй раз не открывает, не отправляет и не закрывает
    let is_enter = |k: &KeyboardInput| {
        !k.repeat && matches!(k.key_code, KeyCode::Enter | KeyCode::NumpadEnter)
    };
    let mut pressed = input.read().filter(|k| k.state == ButtonState::Pressed);
    if !chat.open {
        if pressed.any(is_enter) {
            chat.open = true;
            keys.reset_all();
        }
        input.clear();
        return;
    }
    for key in pressed {
        if is_enter(key) {
            if chat.text.trim().is_empty() {
                continue;
            }
            chat.error = session.say(&chat.text).err();
            if chat.error.is_none() {
                chat.sent = std::mem::take(&mut chat.text);
            }
        } else if key.key_code == KeyCode::Escape {
            chat.open &= key.repeat;
        } else if key.key_code == KeyCode::Backspace {
            chat.text.pop();
            chat.error = None;
        } else if let Some(typed) = &key.text {
            let free = CHAT_TEXT.saturating_sub(chat.text.chars().count());
            let typed = typed.chars().filter(|c| !c.is_control()).take(free);
            chat.text.extend(typed);
            chat.error = None;
        }
    }
    // клавиши этого кадра достались чату; удержанный Esc не закроет и то, что под ним
    let held = keys.pressed(KeyCode::Escape);
    keys.reset_all();
    if held {
        keys.press(KeyCode::Escape);
        keys.clear_just_pressed(KeyCode::Escape);
    }
}

/// Кнопка чата: открыть или закрыть.
#[derive(Component)]
struct Toggle;

fn press(
    mut clicks: MessageReader<PointerClick>,
    toggles: Query<(), With<Toggle>>,
    mut chat: ResMut<Chat>,
) {
    for click in clicks.read() {
        if toggles.contains(click.entity) {
            chat.open ^= true;
        }
    }
}

/// Забрать новые строки; закрытая партия забывает и чат, и недописанное.
fn collect(mut chat: ResMut<Chat>, session: Option<Res<Session>>, time: Res<Time<Real>>) {
    if let Some(reason) = session.as_ref().and_then(|s| s.refusal()) {
        chat.error = Some(reason);
        if chat.text.is_empty() {
            chat.text = std::mem::take(&mut chat.sent);
        }
    }
    let Some(lines) = session.and_then(|s| s.chat()) else {
        if chat.open || !chat.lines.is_empty() || !chat.text.is_empty() {
            *chat = Chat::default();
        }
        return;
    };
    let now = time.elapsed_secs();
    if !Arc::ptr_eq(&lines, &chat.lines) {
        let last = chat.lines.last().map_or(0, |l| l.number);
        let new = lines.iter().filter(|l| l.number > last);
        let (all, said) = (
            new.clone().count(),
            new.filter(|l| l.author.is_some()).count(),
        );
        chat.unread += said;
        chat.recent = (chat.recent + all).min(SHOWN);
        chat.until = now + LIFE;
        chat.lines = lines;
    }
    if chat.recent > 0 && now > chat.until {
        chat.recent = 0;
    }
    if chat.open && chat.unread > 0 {
        chat.unread = 0;
    }
}

#[derive(Component)]
struct Root;
/// Список строк открытого окошка.
#[derive(Component)]
struct History;
#[derive(Component)]
struct Entry;

/// То, от чего зависит разметка; набираемый текст меняется на месте.
#[derive(PartialEq, Clone)]
struct View {
    lang: Lang,
    open: bool,
    lines: Vec<ChatLine>,
    unread: usize,
    error: Option<Phrase>,
}

fn entry(text: &str) -> String {
    format!("{text}|")
}

#[allow(clippy::too_many_arguments)]
fn draw(
    mut commands: Commands,
    chat: Res<Chat>,
    session: Option<Res<Session>>,
    current: Res<Current>,
    font: Option<Res<UiFont>>,
    old: Query<Entity, With<Root>>,
    mut input: Query<&mut Text, With<Entry>>,
    history: Query<(&ScrollPosition, &ComputedNode), With<History>>,
    mut last: Local<Option<View>>,
) {
    let shared = session.is_some_and(|s| s.is_shared());
    let (Some(snapshot), Some(font), true) = (&current.0, font, shared) else {
        if last.take().is_some() {
            old.iter().for_each(|e| commands.entity(e).despawn());
        }
        return;
    };
    if last.is_some() && !chat.is_changed() {
        return;
    }
    let from = if chat.open {
        0
    } else {
        chat.lines.len().saturating_sub(chat.recent)
    };
    let view = View {
        lang: di_lang::current(),
        open: chat.open,
        lines: chat.lines[from..].to_vec(),
        unread: chat.unread,
        error: chat.error.clone(),
    };
    if last.as_ref() == Some(&view) {
        for mut text in &mut input {
            text.0 = entry(&chat.text);
        }
        return;
    }
    old.iter().for_each(|e| commands.entity(e).despawn());
    // кто читает старое, остаётся на месте; остальным видна новая строка внизу
    let bottom = 1e6;
    let scroll = history.iter().next().map_or(bottom, |(at, node)| {
        let hidden = (node.content_size().y - node.size().y) * node.inverse_scale_factor;
        if at.0.y < hidden - 2.0 {
            at.0.y
        } else {
            bottom
        }
    });
    let (me, font) = (snapshot.game.player, &font.0);
    // длинное слово без пробелов переносится, а не вылезает за край
    let wrap = || TextLayout::linebreak(LineBreak::WordOrCharacter);
    let line = |p: &mut ChildSpawnerCommands, line: &ChatLine| {
        let Some((player, name)) = &line.author else {
            p.spawn((text(font, &line.text, 14., LIGHT), wrap()));
            return;
        };
        let color = if *player == me { GOLD } else { PINK };
        p.spawn((text(font, format!("{name}: "), 14., color), wrap()))
            .with_child((
                TextSpan::new(&line.text),
                TextFont::from_font_size(14.).with_font(font.clone()),
                TextColor(Color::WHITE),
            ));
    };
    commands
        .spawn((
            Root,
            // открытое окошко — поверх всего, иначе не видно, куда идут буквы
            GlobalZIndex(if view.open { 42 } else { 11 }),
            Node {
                position_type: PositionType::Absolute,
                left: px(122),
                bottom: px(150),
                width: px(420),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::FlexStart,
                row_gap: px(6),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|p| {
            let node = Node {
                position_type: PositionType::Relative,
                width: percent(100),
                padding: UiRect::all(px(10)),
                row_gap: px(4),
                ..card_node()
            };
            if view.open {
                p.spawn((card(), node)).with_children(|p| {
                    p.spawn((
                        History,
                        Scrolls,
                        ScrollPosition(Vec2::new(0., scroll)),
                        Node {
                            flex_direction: FlexDirection::Column,
                            row_gap: px(4),
                            max_height: px(230),
                            overflow: Overflow::scroll_y(),
                            ..default()
                        },
                    ))
                    .with_children(|p| {
                        for l in &view.lines {
                            line(p, l);
                        }
                    });
                    p.spawn((
                        BackgroundColor(CELL),
                        Node {
                            padding: UiRect::axes(px(8), px(6)),
                            border_radius: BorderRadius::all(px(6)),
                            ..default()
                        },
                    ))
                    .with_child((
                        Entry,
                        text(font, entry(&chat.text), 15., Color::WHITE),
                        wrap(),
                    ));
                    if let Some(error) = &view.error {
                        p.spawn((text(font, error, 13., PINK), wrap()));
                    }
                    p.spawn(text(
                        font,
                        tr!("Enter — отправить   ·   Esc — закрыть"),
                        12.,
                        LIGHT,
                    ));
                });
            } else if !view.lines.is_empty() {
                p.spawn((node, BackgroundColor(INK.with_alpha(0.8)), Pickable::IGNORE))
                    .with_children(|p| {
                        for l in &view.lines {
                            line(p, l);
                        }
                    });
            }
            if !view.open {
                let (label, color) = match view.unread {
                    0 => (tr!("Чат · Enter"), CELL),
                    n => (tr!("Чат · Enter · новых: {n}", n), GOLD),
                };
                p.spawn(Node::default())
                    .with_children(|p| button(p, font, &label, color, Toggle));
            }
        });
    *last = Some(view);
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::{
        input::keyboard::Key,
        tasks::{ComputeTaskPool, TaskPoolBuilder},
    };
    use di_core::{
        Country,
        save::{Slot, Store},
        simulation::Simulation,
    };

    /// Enter открывает и отправляет, Esc закрывает; ни одна клавиша не доходит до игры.
    #[test]
    fn typing_belongs_to_the_chat() {
        let pool = ComputeTaskPool::get_or_init(|| TaskPoolBuilder::new().num_threads(2).build());
        let country = Arc::new(Country::new(pool));
        let dir = std::env::temp_dir().join(format!("di-app-chat-{}", std::process::id()));
        let sim = Simulation::start(country, Store::new(&dir), Slot::FIRST, None).unwrap();
        while sim.snapshot().is_none() {
            std::thread::yield_now();
        }
        let mut app = App::new();
        app.init_resource::<Chat>()
            .init_resource::<Typing>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Time<Real>>()
            .add_message::<KeyboardInput>()
            .insert_resource(Session::own(sim))
            .add_systems(Update, (typing, collect).chain());
        let press = |app: &mut App, code: KeyCode, text: &str| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            keys.press(code);
            app.world_mut().write_message(KeyboardInput {
                key_code: code,
                logical_key: Key::Character(text.into()),
                state: ButtonState::Pressed,
                text: (!text.is_empty()).then(|| text.into()),
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
            app.update();
            // дошла ли клавиша до игры
            let keys = app.world().resource::<ButtonInput<KeyCode>>();
            keys.just_pressed(code)
        };
        // в одиночной партии чата нет
        assert!(press(&mut app, KeyCode::Enter, "\r"));
        assert!(!app.world().resource::<Chat>().open);

        let mut session = app.world_mut().resource_mut::<Session>();
        session.open("Алиса").unwrap();
        // пока чат закрыт, пауза работает
        assert!(press(&mut app, KeyCode::KeyP, "з"));
        assert!(!press(&mut app, KeyCode::Enter, "\r"));
        for (code, letter) in [
            (KeyCode::KeyG, "П"),
            (KeyCode::KeyH, "р"),
            (KeyCode::KeyP, "з"),
            (KeyCode::Backspace, "\u{8}"),
            (KeyCode::Digit1, "1"),
        ] {
            assert!(!press(&mut app, code, letter));
        }
        assert_eq!(app.world().resource::<Chat>().text, "Пр1");
        assert!(!press(&mut app, KeyCode::Enter, "\r"));
        let chat = app.world().resource::<Chat>();
        assert!(chat.open && chat.text.is_empty());
        assert_eq!(chat.lines.last().unwrap().text, "Пр1");
        // длиннее предела не набрать
        press(&mut app, KeyCode::KeyA, &"ф".repeat(CHAT_TEXT + 5));
        let count = app.world().resource::<Chat>().text.chars().count();
        assert_eq!(count, CHAT_TEXT);
        assert!(!press(&mut app, KeyCode::Escape, ""));
        assert!(!app.world().resource::<Chat>().open);
        // клавишу держат: повтор от Windows не закроет окно под чатом
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::Escape);
        assert!(!keys.just_pressed(KeyCode::Escape));
        // отпустили и нажали снова: Esc достаётся игре
        assert!(press(&mut app, KeyCode::Escape, ""));
        // поле большого окна важнее
        app.world_mut().resource_mut::<Typing>().field = Some(crate::lines::Field::Price);
        press(&mut app, KeyCode::Enter, "\r");
        assert!(!app.world().resource::<Chat>().open);
        // партия закрыта для друзей: чат забыт
        app.world_mut().resource_mut::<Session>().close();
        app.update();
        let chat = app.world().resource::<Chat>();
        assert!(chat.lines.is_empty() && chat.text.is_empty());
        app.world_mut().remove_resource::<Session>();
        let _ = std::fs::remove_dir_all(dir);
    }
}
