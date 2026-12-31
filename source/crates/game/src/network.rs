//! Игра с друзьями в партии: окошко «Друзья» (открыть и закрыть партию, код входа, кто в игре) и
//! персонажи других игроков в городе. Правила и связь — в `di_core::net`.

use std::collections::HashMap;

use bevy::{picking::events::PointerClick, prelude::*};
use di_core::logo::Logo;
use di_core::{
    CompanyId, Game,
    net::{self, Doing, Place, Status},
};
use di_game::{
    lobby::{Lobby, Profile, local_only},
    logo::{LogoImages, picture},
    people::{
        body::{Body, People},
        pack::{Age, Move},
        pose::Player,
    },
};
use di_lang::tr;

use crate::{
    city::{
        simulation::{Current, SaveState, Session},
        stream::{ActiveCity, CityStage},
        surface::CityMaterials,
    },
    hud,
    lines::Scrolls,
    map::labels::MapLabel,
    person::{PersonSystems, Walker, drive},
    traffic::{kits, spawn_kit},
    widgets::{CELL, GOLD, LIGHT, UiFont, button, card, card_node, row, text},
};

pub struct NetworkPlugin;

impl Plugin for NetworkPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Card>()
            .add_systems(
                Update,
                (
                    (press, draw)
                        .chain()
                        .after(crate::map::MapSystems)
                        .run_if(not(resource_exists::<Lobby>)),
                    (report_place, show, follow)
                        .chain()
                        .after(PersonSystems)
                        .run_if(in_state(CityStage::Ready))
                        .run_if(resource_exists::<Session>)
                        .run_if(resource_exists::<People>),
                ),
            )
            .add_systems(OnEnter(CityStage::Loading), forget);
    }
}

/// В кадр смены города `show` успевает поставить друга уже в новый, но без имени: прежнее ещё живо.
/// Поэтому убираются и имена, и друзья, а в готовом городе они появляются вместе.
fn forget(
    mut commands: Commands,
    tags: Query<Entity, With<Tag>>,
    friends: Query<Entity, With<Friend>>,
) {
    let old = tags.iter().chain(&friends);
    old.for_each(|e| commands.entity(e).despawn());
}

/// Окошко «Друзья».
#[derive(Resource, Default)]
pub struct Card {
    pub open: bool,
}

#[derive(Component, Clone, Copy, PartialEq)]
enum Deed {
    Open,
    Close,
    Hide,
    /// Отключить игроку чат или вернуть.
    Mute(CompanyId, bool),
}

fn press(
    mut clicks: MessageReader<PointerClick>,
    deeds: Query<&Deed>,
    session: Option<ResMut<Session>>,
    mut card: ResMut<Card>,
    mut state: ResMut<SaveState>,
) {
    let Some(mut session) = session else { return };
    for click in clicks.read() {
        match deeds.get(click.entity) {
            Ok(Deed::Open) => {
                if let Err(e) = session.open(&Profile::read().host_name()) {
                    state.info = e;
                }
            }
            Ok(Deed::Close) => session.close(),
            Ok(Deed::Hide) => card.open = false,
            Ok(&Deed::Mute(player, on)) => {
                session.host().iter().for_each(|h| h.mute(player, on));
            }
            Err(_) => {}
        }
    }
}

#[derive(PartialEq, Clone)]
enum Line {
    Title(String),
    /// Код входа: крупно.
    Code(String),
    Text(String),
    Button(String, Color, Deed),
    /// Логотип, компания и игрок; у хозяина рядом кнопка его чата: отключён ли он сейчас.
    Player(Logo, [String; 2], Option<(CompanyId, bool)>),
}

/// Имена остальных игроков: кто в игре, а чья компания ждёт хозяина.
fn players(session: &Session, game: &Game) -> Vec<Line> {
    let host = session.host();
    let mut lines = Vec::new();
    for seat in &game.seats {
        let company = &game.world.companies[seat.player.index()];
        let status = if company.away {
            tr!("не в игре")
        } else {
            tr!("в игре")
        };
        let muted = host.map(|h| (seat.player, h.is_muted(seat.player)));
        let name = format!("{} — {status}", seat.nickname);
        let logo = session.logos().get(seat.player);
        lines.push(Line::Player(logo, [company.name.to_string(), name], muted));
    }
    lines
}

fn contents(session: &Session, game: &Game, address: &str) -> Vec<Line> {
    let title = Line::Title;
    let line = Line::Text;
    let mut lines = match (session.guest(), session.host()) {
        (Some(client), _) => {
            let mut lines = vec![title(tr!("Партия по сети"))];
            lines.push(line(match client.status() {
                Status::Lost => tr!("Связь пропала, подключаемся снова…"),
                _ => {
                    tr!("Вы в гостях. Партию хранит хозяин, он же задаёт скорость и паузу. Чат — Enter.")
                }
            }));
            lines.extend(players(session, game));
            lines
        }
        (_, Some(host)) => {
            let (a, b) = host.code().split_at(net::CODE / 2);
            let mut lines = vec![
                title(tr!("Партия открыта для друзей")),
                line(tr!("Код входа:")),
                Line::Code(format!("{a}-{b}")),
                Line::Text(tr!("Адрес: {address}:{port}", address, port = host.port())),
            ];
            lines.extend(players(session, game));
            lines.push(line(tr!(
                "Скорость и пауза действуют у всех, меняете их только вы. Чат — Enter."
            )));
            lines.push(line(tr!(
                "Пока друга нет, его компания ждёт и не работает."
            )));
            lines.push(Line::Button(tr!("Закрыть для друзей"), CELL, Deed::Close));
            lines
        }
        _ => vec![
            title(tr!("Игра с друзьями")),
            line(tr!("Сейчас партия закрыта: войти в неё нельзя.")),
            line(tr!(
                "Друзья войдут по коду, у каждого будет своя компания. Скорость и паузу для всех задаёте вы."
            )),
            Line::Button(tr!("Открыть для друзей"), GOLD, Deed::Open),
        ],
    };
    lines.push(Line::Button(tr!("Скрыть"), CELL, Deed::Hide));
    lines
}

#[derive(Component)]
struct Root;

#[allow(clippy::too_many_arguments)]
fn draw(
    mut commands: Commands,
    font: Option<Res<UiFont>>,
    session: Option<Res<Session>>,
    current: Res<Current>,
    mut state: ResMut<Card>,
    old: Query<Entity, With<Root>>,
    mut last: Local<Vec<Line>>,
    mut address: Local<Option<String>>,
    (mut logos, mut images): (ResMut<LogoImages>, ResMut<Assets<Image>>),
) {
    if session.is_none() && state.open {
        state.open = false;
    }
    let open = session.as_ref().zip(current.0.as_ref()).zip(font);
    let (lines, font) = match open.filter(|_| state.open) {
        Some(((session, snapshot), font)) => {
            // адрес спрашивается у системы один раз на открытие окошка
            let address = address.get_or_insert_with(|| {
                let own = net::discovery::own_address().filter(|_| !local_only());
                own.map_or("127.0.0.1".into(), |ip| ip.to_string())
            });
            (contents(session, &snapshot.game, address), Some(font))
        }
        None => {
            *address = None;
            (Vec::new(), None)
        }
    };
    if *last == lines {
        return;
    }
    old.iter().for_each(|e| commands.entity(e).despawn());
    last.clone_from(&lines);
    let Some(font) = font else { return };
    let font = &font.0;
    commands
        .spawn((
            Root,
            GlobalZIndex(29),
            card(),
            Node {
                right: px(16),
                top: px(hud::HEIGHT + 12.),
                width: px(330),
                max_height: percent(88),
                overflow: Overflow::scroll_y(),
                ..card_node()
            },
            Scrolls,
            ScrollPosition::default(),
        ))
        .with_children(|p| {
            for line in lines {
                match line {
                    Line::Title(s) => drop(p.spawn(text(font, s, 19., GOLD))),
                    Line::Code(s) => drop(p.spawn(text(font, s, 30., Color::WHITE))),
                    Line::Text(s) => drop(p.spawn(text(font, s, 14., LIGHT))),
                    Line::Button(s, color, deed) => button(p, font, s, color, deed),
                    Line::Player(logo, [company, player], mute) => {
                        p.spawn(Node {
                            justify_content: JustifyContent::Start,
                            column_gap: px(9),
                            ..row()
                        })
                        .with_children(|p| {
                            p.spawn(picture(logos.get(&mut images, &logo), 34.));
                            p.spawn(Node {
                                flex_direction: FlexDirection::Column,
                                flex_grow: 1.,
                                flex_basis: px(0),
                                ..default()
                            })
                            .with_children(|p| {
                                p.spawn(text(font, company, 14., Color::WHITE));
                                p.spawn(text(font, player, 13., LIGHT));
                            });
                            let Some((player, muted)) = mute else { return };
                            let label = if muted {
                                tr!("Вернуть чат")
                            } else {
                                tr!("Отключить чат")
                            };
                            p.spawn(Node::default()).with_children(|p| {
                                button(p, font, label, CELL, Deed::Mute(player, !muted));
                            });
                        });
                    }
                }
            }
        });
}

/// Как часто сообщать своё место; стоящий на месте напоминает о себе редко.
const STEP: f32 = 0.1;
const REMIND: f32 = 3.0;

/// Сообщить остальным, где свой персонаж.
fn report_place(
    session: Res<Session>,
    current: Res<Current>,
    walker: Res<Walker>,
    ride: Res<drive::Ride>,
    time: Res<Time<Real>>,
    mut last: Local<Option<(f32, Place)>>,
) {
    let (Some(snapshot), Some(city), true) = (&current.0, walker.city, walker.placed()) else {
        return;
    };
    if !session.is_shared() {
        return;
    }
    let now = time.elapsed_secs();
    let place = Place {
        city,
        at: walker.body.pos.to_array(),
        yaw: walker.facing.rem_euclid(std::f32::consts::TAU),
        doing: if walker.inside.is_some() {
            Doing::Inside
        } else if ride.truck.is_some() {
            Doing::Drive
        } else {
            Doing::Walk
        },
    };
    let due = last.is_none_or(|(at, old)| now - at >= if old == place { REMIND } else { STEP });
    if due {
        session.place(snapshot.game.player, place);
        *last = Some((now, place));
    }
}

/// Другой игрок в городе: пеший или в грузовике.
#[derive(Component)]
pub struct Friend {
    pub player: CompanyId,
    doing: Doing,
    to: Vec3,
    yaw: f32,
    /// Скорость, с которой он сейчас идёт, стадов/с.
    pace: f32,
}

/// Имя над игроком.
#[derive(Component)]
pub struct Tag(CompanyId);

/// Дальше этого персонаж не бежит к новой точке, а появляется в ней.
const JUMP: f32 = 40.0;

/// Кто из игроков сейчас в этом городе на улице.
#[allow(clippy::too_many_arguments)]
fn show(
    mut commands: Commands,
    session: Res<Session>,
    current: Res<Current>,
    active: Res<ActiveCity>,
    mut people: ResMut<People>,
    mut meshes: ResMut<Assets<Mesh>>,
    materials: Res<CityMaterials>,
    mut friends: Query<(Entity, &mut Friend)>,
    tags: Query<(Entity, &Tag)>,
) {
    let Some(snapshot) = &current.0 else { return };
    let game = &snapshot.game;
    let mut here: HashMap<CompanyId, Place> = session
        .places(game.player)
        .into_iter()
        .filter(|(_, p)| p.city == active.id && p.doing != Doing::Inside)
        .collect();
    for (entity, tag) in &tags {
        if !here.contains_key(&tag.0) {
            commands.entity(entity).despawn();
        }
    }
    for (entity, mut friend) in &mut friends {
        match here.get(&friend.player) {
            Some(place) if place.doing == friend.doing => {
                (friend.to, friend.yaw) = (Vec3::from(place.at), place.yaw);
                here.remove(&friend.player);
            }
            _ => commands.entity(entity).despawn(),
        }
    }
    for (player, place) in here {
        let Some(seat) = game.seats.iter().find(|s| s.player == player) else {
            continue;
        };
        let at = Transform::from_translation(place.at.into());
        let entity = if place.doing == Doing::Drive {
            let kit = kits::driven();
            let root = active.root;
            Some(spawn_kit(
                &mut commands,
                &mut meshes,
                &materials,
                root,
                &kit,
                drive::SCALE,
                at,
            ))
        } else {
            // у каждого игрока свой горожанин, один и тот же на всех компьютерах
            let adults = people.citizens.entries.iter().enumerate();
            let adults: Vec<_> = adults
                .filter(|(_, e)| e.age == Age::Adult)
                .map(|(i, _)| i)
                .collect();
            let look = adults.get(player.index() * 7 % adults.len().max(1));
            let player = Player::new(Move::Idle, 0.0, 1.0);
            look.and_then(|&look| people.spawn(&mut commands, active.root, look, 1.0, player, at))
        };
        let Some(entity) = entity else { continue };
        commands.entity(entity).insert(Friend {
            player,
            doing: place.doing,
            to: place.at.into(),
            yaw: place.yaw,
            pace: 0.0,
        });
        if tags.iter().all(|(_, tag)| tag.0 != player) {
            commands.spawn((
                Tag(player),
                Text::new(seat.nickname.clone()),
                MapLabel {
                    always: true,
                    ..MapLabel::new(place.at.into(), 1.6, [255, 226, 150])
                },
            ));
        }
    }
}

/// Плавно вести персонажей к последним точкам: они приходят десять раз в секунду.
fn follow(
    time: Res<Time<Real>>,
    mut friends: Query<(&mut Friend, &mut Transform, Option<&mut Body>)>,
    mut tags: Query<(&Tag, &mut MapLabel)>,
) {
    let dt = time.delta_secs();
    for (mut friend, mut at, body) in &mut friends {
        let k = 1.0 - (-dt / 0.12).exp();
        let from = at.translation;
        at.translation = if from.distance(friend.to) > JUMP {
            friend.to
        } else {
            from.lerp(friend.to, k)
        };
        // горожане смотрят в другую сторону, чем персонаж и грузовик
        let turn = if body.is_some() {
            std::f32::consts::PI
        } else {
            0.0
        };
        at.rotation = at
            .rotation
            .slerp(Quat::from_rotation_y(friend.yaw + turn), k);
        if let Some(mut body) = body {
            let pace = from.distance(at.translation) / dt.max(1e-3);
            friend.pace += (pace.min(30.0) - friend.pace) * k;
            let kind = match friend.pace {
                ..0.8 => Move::Idle,
                ..9.0 => Move::Walk,
                _ => Move::Run,
            };
            body.player.play(kind);
            body.advance(dt);
        }
        for (tag, mut label) in &mut tags {
            if tag.0 == friend.player {
                label.at = at.translation + Vec3::Y * 7.0;
            }
        }
    }
}
