//! Окошко «Моя компания» под названием наверху: сменить название и логотип во время партии.
//! Название — обычная команда экономике, логотип расчёта не касается и хранится рядом с партией.

use bevy::{picking::events::PointerClick, prelude::*};
use di_core::{
    Command,
    logo::{COLORS, ICONS, Logo},
    naming,
};
use di_game::{
    lobby::{Lobby, Picking, button_finish, pick, picked},
    logo::{LogoImages, icons, picture, tint},
};
use di_lang::{Lang, Phrase, tr};

use crate::{
    city::simulation::{Current, Session},
    hud,
    lines::{Field, FieldBox, PINK, Scrolls, Typed, Typing},
    widgets::{CELL, EDGE, GOLD, LIGHT, Pressable, SEA, UiFont, button, card, card_node, text},
};

pub struct CompanyPlugin;

impl Plugin for CompanyPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Card>()
            .add_systems(
                PreUpdate,
                escape
                    .after(crate::lines::typing)
                    .run_if(not(resource_exists::<Lobby>)),
            )
            .add_systems(
                Update,
                (press, draw)
                    .chain()
                    .after(crate::map::MapSystems)
                    .run_if(not(resource_exists::<Lobby>)),
            );
    }
}

#[derive(Resource, Default)]
pub struct Card {
    pub open: bool,
    /// Цвет готовых значков, пока у компании своя картинка.
    color: u8,
    picking: Option<Picking>,
    /// Выбранный логотип, пока гостю не ответил хозяин: следующий щелчок меняет его, а не прежний.
    sent: Option<Logo>,
    message: Option<Phrase>,
}

#[derive(Component, Clone, Copy)]
enum Deed {
    Icon(u8),
    Tint(u8),
    Upload,
    Hide,
}

/// Esc закрывает окошко раньше, чем окна под ним.
fn escape(mut card: ResMut<Card>, mut keys: ResMut<ButtonInput<KeyCode>>) {
    if card.open && keys.clear_just_pressed(KeyCode::Escape) {
        card.open = false;
    }
}

fn press(
    mut clicks: MessageReader<PointerClick>,
    mut typed: MessageReader<Typed>,
    deeds: Query<&Deed>,
    session: Option<Res<Session>>,
    current: Res<Current>,
    mut card: ResMut<Card>,
) {
    let (Some(session), Some(snapshot)) = (session, &current.0) else {
        // партию закрыли: окошко и выбор файла больше не нужны
        if card.open || card.picking.is_some() || card.sent.is_some() {
            *card = Card::default();
        }
        return;
    };
    let me = snapshot.game.player;
    let shown = session.logos().get(me);
    if card.sent.as_ref() == Some(&shown) {
        card.sent = None;
    }
    let mut chosen: Option<Logo> = None;
    for click in clicks.read() {
        let Ok(&deed) = deeds.get(click.entity) else {
            continue;
        };
        card.message = None;
        let last = chosen.as_ref().or(card.sent.as_ref()).unwrap_or(&shown);
        match (deed, last.clone()) {
            (Deed::Icon(icon), Logo::Ready { color, .. }) => {
                chosen = Some(Logo::Ready { icon, color });
            }
            (Deed::Icon(icon), Logo::Own(_)) => {
                let color = card.color;
                chosen = Some(Logo::Ready { icon, color });
            }
            (Deed::Tint(color), Logo::Ready { icon, .. }) => {
                chosen = Some(Logo::Ready { icon, color });
            }
            (Deed::Tint(color), Logo::Own(_)) => card.color = color,
            (Deed::Upload, _) => drop(card.picking.get_or_insert_with(pick)),
            (Deed::Hide, _) => card.open = false,
        }
    }
    if card.picking.is_some() {
        match picked(&mut card.picking) {
            Some(Ok(logo)) => chosen = Some(logo),
            Some(Err(reason)) => card.message = Some(reason),
            None => {}
        }
    }
    if let Some(logo) = chosen {
        card.sent = Some(logo.clone());
        if let Err(reason) = session.set_logo(me, logo) {
            card.sent = None;
            card.message = Some(reason);
        }
    }
    for typed in typed.read() {
        if typed.field != Field::CompanyName {
            continue;
        }
        card.message = None;
        if typed.done {
            // занято ли название, знает партия: её отказ виден в ленте сообщений
            match naming::check(&typed.text) {
                Ok(name) => session.send(Command::Rename(name)),
                Err(reason) => card.message = Some(reason),
            }
        }
    }
}

/// Что показано.
#[derive(Clone, PartialEq)]
struct Shown {
    lang: Lang,
    name: String,
    /// Набранное, пока игрок печатает.
    typing: Option<String>,
    logo: Logo,
    color: u8,
    picking: bool,
    message: Option<Phrase>,
}

#[derive(Component)]
struct Root;

#[allow(clippy::too_many_arguments)]
fn draw(
    mut commands: Commands,
    font: Option<Res<UiFont>>,
    session: Option<Res<Session>>,
    current: Res<Current>,
    state: Res<Card>,
    typing: Res<Typing>,
    old: Query<Entity, With<Root>>,
    mut last: Local<Option<Shown>>,
    mut logos: ResMut<LogoImages>,
    mut images: ResMut<Assets<Image>>,
) {
    let ready = session.zip(current.0.as_ref()).zip(font);
    let Some(((session, snapshot), font)) = ready.filter(|_| state.open) else {
        if last.take().is_some() {
            old.iter().for_each(|e| commands.entity(e).despawn());
        }
        return;
    };
    let logo = session.logos().get(snapshot.game.player);
    let next = Shown {
        lang: di_lang::current(),
        name: snapshot.game.company().name.to_string(),
        typing: (typing.field == Some(Field::CompanyName)).then(|| typing.text.clone()),
        color: match logo {
            Logo::Ready { color, .. } => color,
            Logo::Own(_) => state.color,
        },
        logo,
        picking: state.picking.is_some(),
        message: state.message.clone(),
    };
    if last.as_ref() == Some(&next) {
        return;
    }
    old.iter().for_each(|e| commands.entity(e).despawn());
    let font = &font.0;
    let line = || Node {
        align_items: AlignItems::Center,
        column_gap: px(6),
        row_gap: px(6),
        flex_wrap: FlexWrap::Wrap,
        ..default()
    };
    let mut image = |logo: &Logo| logos.get(&mut images, logo);
    commands
        .spawn((
            Root,
            GlobalZIndex(29),
            card(),
            Node {
                // правее кнопок города
                left: px(118),
                top: px(hud::HEIGHT + 12.),
                width: px(344),
                max_height: percent(88),
                overflow: Overflow::scroll_y(),
                ..card_node()
            },
            Scrolls,
            ScrollPosition::default(),
        ))
        .with_children(|p| {
            p.spawn(text(font, tr!("Ваша компания"), 19., GOLD));
            p.spawn(Node {
                flex_wrap: FlexWrap::NoWrap,
                column_gap: px(12),
                ..line()
            })
            .with_children(|p| {
                p.spawn(picture(image(&next.logo), 72.));
                p.spawn(Node {
                    flex_direction: FlexDirection::Column,
                    flex_grow: 1.,
                    flex_basis: px(0),
                    row_gap: px(5),
                    ..default()
                })
                .with_children(|p| {
                    p.spawn(text(font, tr!("Название"), 12., LIGHT));
                    let active = next.typing.is_some();
                    let shown = match &next.typing {
                        Some(text) => format!("{text}|"),
                        None => next.name.clone(),
                    };
                    p.spawn((
                        FieldBox(Field::CompanyName, next.name.clone()),
                        BackgroundColor(Color::srgb_u8(8, 16, 29)),
                        BorderColor::all(if active { GOLD } else { EDGE }),
                        Node {
                            height: px(32),
                            align_items: AlignItems::Center,
                            padding: UiRect::axes(px(9), px(4)),
                            border: UiRect::all(px(if active { 2 } else { 1 })),
                            border_radius: BorderRadius::all(px(5)),
                            overflow: Overflow::clip(),
                            ..default()
                        },
                    ))
                    .with_child((text(font, shown, 14., Color::WHITE), TextLayout::no_wrap()));
                    let hint = if active {
                        tr!("Enter — записать, Esc — оставить прежнее")
                    } else {
                        tr!("Щёлкните по названию, чтобы изменить его")
                    };
                    p.spawn(text(font, hint, 12., LIGHT));
                });
            });
            p.spawn(line()).with_children(|p| {
                for (i, logo) in (0..ICONS).zip(icons(next.color)) {
                    let chosen = logo == next.logo;
                    tile(p, Deed::Icon(i), CELL, (46., 46.), chosen)
                        .with_child(picture(image(&logo), 36.));
                }
            });
            p.spawn(line()).with_children(|p| {
                for i in 0..COLORS {
                    let chosen = matches!(next.logo, Logo::Ready { color, .. } if color == i);
                    tile(p, Deed::Tint(i), tint(i), (33., 26.), chosen);
                }
            });
            let upload = if next.picking {
                tr!("Выбираем файл…")
            } else {
                tr!("Загрузить свой логотип")
            };
            button(p, font, upload, SEA, Deed::Upload);
            p.spawn(text(
                font,
                tr!("PNG или JPEG, лучше квадратный"),
                12.,
                LIGHT,
            ));
            if let Some(message) = &next.message {
                p.spawn(text(font, message, 14., PINK));
            }
            button(p, font, tr!("Скрыть"), CELL, Deed::Hide);
        });
    *last = Some(next);
}

/// Клетка выбора.
fn tile<'a>(
    p: &'a mut ChildSpawnerCommands,
    deed: Deed,
    base: Color,
    (w, h): (f32, f32),
    chosen: bool,
) -> EntityCommands<'a> {
    p.spawn((
        deed,
        Pressable,
        button_finish(base),
        BorderColor::all(if chosen { GOLD } else { Color::NONE }),
        Node {
            width: px(w),
            height: px(h),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            border: UiRect::all(px(2)),
            border_radius: BorderRadius::all(px(7)),
            ..default()
        },
    ))
}
