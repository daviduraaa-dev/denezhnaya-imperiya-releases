//! Верхняя строка в партии (макет `docs/design/game-ui.png`, `city/map/ui/hud.rs` ветки
//! `work/map-and-design`): компания, баланс, дата; пауза и скорости, карта, запись, выход в меню.
//! Третьей строкой, как в `Hud.lua`, — место, капитал, прибыль месяца и энергия персонажа.
//! Под строкой — сообщение о записи партии или о снижении скорости из-за нагрузки.
//!
//! Экономике строка только отправляет `Command::Speed`, запись — через [`Session::save`].

use bevy::{picking::events::PointerClick, prelude::*};
use di_core::{
    Command, Country, Game,
    clock::Speed,
    command::Location,
    config::WORK_ENERGY,
    format::{date, money},
    logo::Logo,
};
use di_game::{
    lobby::button_finish,
    logo::{LogoImages, picture},
};
use di_lang::{Lang, Phrase, num, phrase, tr};

use crate::city::{
    GameCountry,
    simulation::{Current, SaveState, Session},
};
use crate::lines::{GREEN, PINK};
use crate::map::MapView;
use crate::sound::Cue;
use crate::widgets::{
    CELL, EDGE, GOLD, INK, LIGHT, OFF, Pressable, SEA, UiFont, button, button_with, row, text,
};

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (press, draw)
                .chain()
                .after(crate::map::MapSystems)
                .run_if(not(resource_exists::<di_game::lobby::Lobby>)),
        );
    }
}

#[derive(Component, Clone, Copy, Debug, PartialEq)]
enum Tool {
    /// Окошко своей компании.
    Company,
    /// Пауза или продолжить.
    Pause,
    Speed(Speed),
    Map,
    /// Окошко игры по сети.
    Friends,
    Save,
    Menu,
}

#[derive(Component)]
struct Hud;

/// Значение в строке: 0 — компания, 1 — баланс, 2 — дата, 3 — репутация, 4 — место, 5 — капитал,
/// 6 — прибыль месяца, 7 — энергия, 8 — темп «Максимума».
#[derive(Component)]
struct Value(usize);

/// Что меняет набор кнопок; суммы и дата обновляются на месте.
#[derive(PartialEq, Clone)]
struct Layout {
    lang: Lang,
    logo: Logo,
    /// Размер букв названия: длинное мельче.
    name_size: f32,
    /// Выбранная скорость, действительная и потолок. Длительность дня сюда не входит: она меняется
    /// каждый день, а строка от неё не зависит.
    speeds: [Speed; 3],
    map: bool,
    /// Чужая партия: скорость видна, но меняет её хозяин.
    guest: bool,
    info: Phrase,
    /// Цвет репутации: 0 — хорошая, 1 — средняя, 2 — плохая.
    mood: u8,
    /// Баланс в минусе, месяц убыточный, сил на смену не хватает.
    bad: [bool; 3],
}

/// Знаков названия помещается в строку.
const FITS: usize = 21;

/// Высота строки: окна карты и персонажа начинаются ниже.
pub const HEIGHT: f32 = 62.0;

#[allow(clippy::too_many_arguments)]
fn press(
    mut clicks: MessageReader<PointerClick>,
    tools: Query<&Tool>,
    session: Option<Res<Session>>,
    current: Res<Current>,
    mut state: ResMut<SaveState>,
    mut map: ResMut<MapView>,
    mut cues: MessageWriter<Cue>,
    mut friends: ResMut<crate::network::Card>,
    mut company: ResMut<crate::company::Card>,
) {
    for click in clicks.read() {
        let Ok(&tool) = tools.get(click.entity) else {
            continue;
        };
        let (Some(session), Some(snapshot)) = (&session, &current.0) else {
            continue;
        };
        if state.returning {
            continue;
        }
        let pace = snapshot.pace;
        match tool {
            Tool::Company => company.open ^= true,
            Tool::Pause => session.send(Command::Speed(state.toggle_pause(pace))),
            // гостю откажет хозяин: ответ виден в ленте сообщений
            Tool::Speed(speed) if !session.is_guest() && !pace.allows(speed) => {
                state.info = phrase!(
                    "Высокая нагрузка. Доступно до ×{limit}",
                    limit = factor(pace.limit)
                );
                cues.write(Cue::Error);
            }
            Tool::Speed(speed) => {
                state.info = Phrase::EMPTY;
                session.send(Command::Speed(speed));
            }
            Tool::Map => map.request_toggle = true,
            Tool::Friends => friends.open ^= true,
            Tool::Save => match session.save() {
                Ok(()) => state.info = phrase!("Сохраняем партию…"),
                Err(e) => state.info = e,
            },
            Tool::Menu => state.return_to_menu(session),
        }
    }
}

fn factor(speed: Speed) -> String {
    num(speed.factor(), 2).comma().short().to_string()
}

/// Город и район персонажа.
fn place(country: &Country, game: &Game) -> String {
    let (city, plot) = match game.location {
        Location::Street { city, x, z } => (city, country.city(city).plot_under(x, z)),
        Location::Inside { building, .. } => {
            let plot = game.company().building(building).map(|b| b.plot);
            (crate::windows::city_of_character(game, country), plot)
        }
    };
    let name = &country.city(city).name;
    match plot.and_then(|p| country.site(p)) {
        Some(site) => format!("{name} · {}", site.district().name),
        None => name.clone().to_string(),
    }
}

/// Перестроить строку, когда меняются кнопки; суммы и дату — на месте.
#[allow(clippy::too_many_arguments)]
fn draw(
    mut commands: Commands,
    font: Option<Res<UiFont>>,
    current: Res<Current>,
    (session, country): (Option<Res<Session>>, Option<Res<GameCountry>>),
    map: Res<MapView>,
    state: Res<SaveState>,
    old: Query<Entity, With<Hud>>,
    mut values: Query<(&Value, &mut Text)>,
    mut last: Local<Option<Layout>>,
    (mut logos, mut images, mut seen): (ResMut<LogoImages>, ResMut<Assets<Image>>, Local<u64>),
) {
    let (Some(snapshot), Some(session), Some(font), Some(country)) =
        (&current.0, &session, &font, &country)
    else {
        if last.take().is_some() {
            for e in &old {
                commands.entity(e).despawn();
            }
        }
        return;
    };
    let version = session.logos().version();
    let changed =
        current.is_changed() || map.is_changed() || state.is_changed() || version != *seen;
    if !old.is_empty() && !changed {
        return;
    }
    *seen = version;
    let font = &font.0;
    let company = snapshot.game.company();
    let pace = snapshot.pace;
    let profit = company.turnover.revenue - company.turnover.cost;
    let mut name = company.name.to_string();
    let long = name.chars().count();
    if long > FITS {
        name = name.chars().take(FITS - 1).chain(['…']).collect();
    }
    let texts = [
        name,
        money(company.cash).to_string(),
        date(snapshot.game.world.cities.day).to_string(),
        num(company.affairs.reputation.floor(), 0).to_string(),
        place(&country.0, &snapshot.game),
        tr!(
            "капитал {worth}",
            worth = money(snapshot.game.world.net_worth(snapshot.game.player))
        ),
        tr!("за месяц {profit}", profit = money(profit)),
        tr!(
            "энергия {energy}/{max}",
            energy = num(company.energy.floor(), 0),
            max = num(company.stats.max_energy(), 0)
        ),
        if pace.effective == Speed::Max {
            tr!("Макс ×{rate}", rate = num(pace.rate, 0))
        } else {
            tr!("Макс")
        },
    ];
    let layout = Layout {
        lang: di_lang::current(),
        logo: session.logos().get(snapshot.game.player),
        name_size: match long {
            ..=13 => 17.,
            14..=16 => 15.,
            _ => 12.5,
        },
        speeds: [pace.selected, pace.effective, pace.limit],
        map: map.active,
        guest: session.is_guest(),
        info: state.info.clone(),
        mood: match company.affairs.reputation {
            70.0.. => 0,
            50.0.. => 1,
            _ => 2,
        },
        bad: [
            company.cash < 0.0,
            profit < 0.0,
            company.energy < WORK_ENERGY,
        ],
    };
    if !old.is_empty() && last.as_ref() == Some(&layout) {
        for (key, mut value) in &mut values {
            if value.0 != texts[key.0] {
                value.0.clone_from(&texts[key.0]);
            }
        }
        return;
    }
    for e in &old {
        commands.entity(e).despawn();
    }
    commands
        .spawn((
            Hud,
            GlobalZIndex(30),
            BackgroundColor(INK),
            BorderColor::all(EDGE),
            BoxShadow::new(Color::srgba(0., 0., 0., 0.40), px(0), px(5), px(0), px(13)),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: px(HEIGHT),
                border: UiRect::bottom(px(2)),
                padding: UiRect {
                    left: px(10),
                    ..UiRect::axes(px(18), px(3))
                },
                ..row()
            },
        ))
        .with_children(|bar| {
            for (index, title) in [
                tr!("КОМПАНИЯ"),
                tr!("БАЛАНС"),
                tr!("ДАТА"),
                tr!("РЕПУТАЦИЯ"),
            ]
            .into_iter()
            .enumerate()
            {
                let column = (
                    Node {
                        flex_direction: FlexDirection::Column,
                        max_width: px([165, 150, 140, 104][index]),
                        // тесно — первым уступает название
                        min_width: if index == 0 { px(0) } else { auto() },
                        overflow: Overflow::clip(),
                        ..default()
                    },
                    Pickable::IGNORE,
                );
                let fill = |column: &mut ChildSpawnerCommands| {
                    column.spawn(text(font, title, 11., LIGHT));
                    let color = match index {
                        1 if layout.bad[0] => PINK,
                        1 => GOLD,
                        3 => [GREEN, GOLD, PINK][usize::from(layout.mood)],
                        _ => Color::WHITE,
                    };
                    column.spawn((
                        Value(index),
                        text(
                            font,
                            &texts[index],
                            if index == 0 { layout.name_size } else { 17. },
                            color,
                        ),
                        TextLayout::no_wrap(),
                    ));
                    let color = match index {
                        2 if layout.bad[1] => PINK,
                        2 => GREEN,
                        3 if layout.bad[2] => PINK,
                        _ => LIGHT,
                    };
                    column.spawn((
                        Value(index + 4),
                        text(font, &texts[index + 4], 11., color),
                        TextLayout::no_wrap(),
                    ));
                };
                if index > 0 {
                    bar.spawn(column).with_children(fill);
                    continue;
                }
                // логотип и название — кнопка: открывает окошко компании
                bar.spawn((
                    Tool::Company,
                    Pressable,
                    button_finish(INK),
                    Node {
                        align_items: AlignItems::Center,
                        min_width: px(150),
                        column_gap: px(8),
                        padding: UiRect::all(px(3)).with_right(px(8)),
                        border_radius: BorderRadius::all(px(8)),
                        ..default()
                    },
                ))
                .with_children(|p| {
                    p.spawn(picture(logos.get(&mut images, &layout.logo), 46.));
                    p.spawn(column).with_children(fill);
                });
            }
            bar.spawn(Node {
                width: px(700),
                ..row()
            })
            .with_children(|p| {
                let paused = pace.selected == Speed::Paused;
                let (label, color) = match (paused, layout.guest) {
                    (true, false) => (tr!("Далее##снять игру с паузы"), GOLD),
                    (true, true) => (tr!("Пауза"), GOLD),
                    (false, true) => (tr!("Пауза"), OFF),
                    (false, false) => (tr!("Пауза"), CELL),
                };
                button(p, font, label, color, Tool::Pause);
                for speed in Speed::LEVELS {
                    let color = if speed == pace.effective {
                        GOLD
                    } else if layout.guest || !pace.allows(speed) {
                        OFF
                    } else {
                        CELL
                    };
                    button(
                        p,
                        font,
                        format!("×{}", factor(speed)),
                        color,
                        Tool::Speed(speed),
                    );
                }
                let color = match (pace.effective, layout.guest) {
                    (Speed::Max, _) => GOLD,
                    (_, true) => OFF,
                    _ => CELL,
                };
                button_with(p, font, &texts[8], color, Tool::Speed(Speed::Max), Value(8));
                let toggle = if layout.map {
                    tr!("К персонажу")
                } else {
                    tr!("Карта")
                };
                button(p, font, toggle, CELL, Tool::Map);
                button(p, font, tr!("Друзья"), CELL, Tool::Friends);
                button(p, font, tr!("Сохранить"), SEA, Tool::Save);
                button(p, font, tr!("В меню"), CELL, Tool::Menu);
            });
        });
    let mut info = layout.info.to_string();
    if pace.selected != pace.effective && pace.selected != Speed::Paused {
        info = tr!(
            "Выбрано ×{selected}   ·   сейчас ×{effective} из-за нагрузки",
            selected = factor(pace.selected),
            effective = factor(pace.effective)
        ) + "    "
            + &info;
    }
    if !info.is_empty() {
        commands.spawn((
            Hud,
            // под большими окнами: сообщение не закрывает их заголовок
            GlobalZIndex(17),
            BackgroundColor(INK),
            text(font, info.trim_end(), 15., LIGHT),
            Node {
                position_type: PositionType::Absolute,
                left: px(16),
                top: px(HEIGHT + 15.),
                max_width: px(620),
                padding: UiRect::axes(px(14), px(9)),
                border_radius: BorderRadius::all(px(7)),
                ..default()
            },
        ));
    }
    *last = Some(layout);
}
