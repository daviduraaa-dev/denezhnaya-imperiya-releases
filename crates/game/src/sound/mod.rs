//! Звук (`client/Sound.lua`): щелчок кнопок, ответы экономики, музыка меню и игры, моторы.
//! Файлы — свои, их считает `tools/sounds/make.mjs`.
//!
//! Громкость — в настройках экрана ([`Preferences`]), F4 выключает и включает весь звук. Пока открыты
//! настройки меню, слышно ещё не применённое значение.

mod demo;
mod engines;
mod output;
#[cfg(test)]
mod tests;

use std::time::Duration;

use bevy::{
    audio::{AudioSinkPlayback, PlaybackMode, Volume},
    picking::{PickingSystems, events::PointerClick},
    prelude::*,
};
use di_core::Command;
use di_game::lobby::{Chosen, Lobby, Preferences};

use crate::widgets::Pressable;

/// Событие исходной игры, у которого есть звук.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cue {
    /// Нажата кнопка.
    Click,
    /// Продажа здания, квартир, снос.
    Cash,
    /// Стройка здания, предприятия по шаблону, этажа.
    Build,
    /// Экономика отказала.
    Error,
}

impl Cue {
    pub const ALL: [Self; 4] = [Self::Click, Self::Cash, Self::Build, Self::Error];

    /// Файл и громкость (`EFFECTS`).
    fn file(self) -> (&'static str, f32) {
        match self {
            Self::Click => ("sounds/click.ogg", 0.6),
            Self::Cash => ("sounds/cash.ogg", 0.7),
            Self::Build => ("sounds/build.ogg", 0.6),
            Self::Error => ("sounds/error.ogg", 0.35),
        }
    }

    /// Звук успешной команды (`SUCCESS_SOUND`).
    fn success(command: &Command) -> Option<Self> {
        match command {
            Command::Build { .. } | Command::BuildTemplate { .. } | Command::AddFloor(_) => {
                Some(Self::Build)
            }
            Command::SellUnits(..) | Command::SellBuilding(_) | Command::Demolish(_) => {
                Some(Self::Cash)
            }
            _ => None,
        }
    }

    /// Звук отказа. Служебные команды игра отправляет сама: их отказ игроку не слышен.
    fn refusal(command: &Command) -> Option<Self> {
        let own = matches!(
            command,
            Command::AtStation(_) | Command::FinishDrive(_) | Command::Vsync(_)
        );
        (!own).then_some(Self::Error)
    }
}

/// Звуки команды: при успехе и при отказе. Экономика отвечает по порядку, поэтому [`Session`]
/// помнит их очередью.
///
/// [`Session`]: crate::city::simulation::Session
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outcome {
    success: Option<Cue>,
    refusal: Option<Cue>,
}

impl Outcome {
    pub fn of(command: &Command) -> Self {
        Self {
            success: Cue::success(command),
            refusal: Cue::refusal(command),
        }
    }

    pub fn cue(self, ok: bool) -> Option<Cue> {
        if ok { self.success } else { self.refusal }
    }
}

/// Музыка меню — один трек, в игре — три по кругу, начиная со случайного (`MUSIC`).
const MENU: [&str; 1] = ["sounds/menu.ogg"];
const GAME: [&str; 3] = [
    "sounds/game-1.ogg",
    "sounds/game-2.ogg",
    "sounds/game-3.ogg",
];

/// Переход между музыкой меню и игры, с.
const FADE: f32 = 2.0;
/// Коротких звуков одновременно не больше.
const EFFECTS: usize = 6;

pub struct SoundPlugin;

impl Plugin for SoundPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Cue>()
            .add_plugins((
                engines::EnginesPlugin,
                demo::DemoPlugin,
                output::OutputPlugin,
            ))
            .add_systems(Startup, load)
            // раньше обработчиков: нажатая кнопка часто исчезает в том же кадре
            .add_systems(PreUpdate, clicks.after(PickingSystems::Last))
            .add_systems(Update, toggle);
    }
}

/// Файлы держатся в памяти: звук начинается в кадре события.
#[derive(Resource)]
struct Loaded(#[allow(dead_code)] Vec<Handle<AudioSource>>);

fn files() -> impl Iterator<Item = &'static str> {
    let cues = Cue::ALL.into_iter().map(|c| c.file().0);
    cues.chain(MENU).chain(GAME).chain(engines::FILES)
}

fn load(mut commands: Commands, assets: Res<AssetServer>) {
    commands.insert_resource(Loaded(files().map(|f| assets.load(f)).collect()));
}

/// Громкость сейчас: в меню — та, что выбирают, в партии — сохранённая.
fn heard(prefs: &Preferences, lobby: Option<&Lobby>) -> Preferences {
    lobby.map_or(*prefs, Lobby::draft)
}

fn clicks(
    mut pressed: MessageReader<PointerClick>,
    mut chosen: MessageReader<Chosen>,
    buttons: Query<(), With<Pressable>>,
    mut cues: MessageWriter<Cue>,
) {
    let count = pressed
        .read()
        .filter(|c| buttons.contains(c.entity))
        .count();
    if count + chosen.read().count() > 0 {
        cues.write(Cue::Click);
    }
}

fn toggle(
    keys: Res<ButtonInput<KeyCode>>,
    mut prefs: ResMut<Preferences>,
    lobby: Option<Res<Lobby>>,
) {
    // в меню то же делает кнопка настроек
    if lobby.is_none() && keys.just_pressed(KeyCode::F4) {
        prefs.sound = !prefs.sound;
        if let Err(e) = prefs.save() {
            warn!("Не удалось записать настройки. {e}");
        }
    }
}

/// Играющий короткий звук.
#[derive(Component)]
struct Effect(#[allow(dead_code)] Cue);

fn effects(
    mut commands: Commands,
    mut cues: MessageReader<Cue>,
    playing: Query<(), With<Effect>>,
    assets: Res<AssetServer>,
    prefs: Res<Preferences>,
    lobby: Option<Res<Lobby>>,
) {
    let level = heard(&prefs, lobby.as_deref()).sound_level();
    let mut count = playing.iter().count();
    let mut now = Vec::new();
    for &cue in cues.read() {
        // одинаковые в одном кадре сливаются в один
        if level == 0.0 || count >= EFFECTS || now.contains(&cue) {
            continue;
        }
        let (file, volume) = cue.file();
        commands.spawn((
            Effect(cue),
            AudioPlayer::new(assets.load(file)),
            PlaybackSettings::DESPAWN.with_volume(Volume::Linear(volume * level)),
        ));
        now.push(cue);
        count += 1;
        debug!("звук {cue:?}");
    }
}

#[derive(Component, Debug)]
struct Track {
    menu: bool,
    index: usize,
    /// Доля громкости: растёт у своего трека и убывает у чужого.
    fade: f32,
}

/// Трек режима звучит, прошлый затихает; кончился — следующий.
fn music(
    mut commands: Commands,
    mut tracks: Query<(Entity, &mut Track, Option<&mut AudioSink>)>,
    assets: Res<AssetServer>,
    prefs: Res<Preferences>,
    lobby: Option<Res<Lobby>>,
    time: Res<Time<Real>>,
) {
    let menu = lobby.is_some();
    let level = heard(&prefs, lobby.as_deref()).music_level();
    let step = time.delta_secs().min(0.1) / FADE;
    let mut next = Some(None);
    for (entity, mut track, sink) in &mut tracks {
        let own = track.menu == menu;
        // пока файл читается, перехода нет
        let Some(mut sink) = sink else {
            if own {
                next = None;
            } else {
                commands.entity(entity).despawn();
            }
            continue;
        };
        if own && sink.empty() {
            next = Some(Some(track.index + 1));
        } else if own {
            next = None;
        }
        track.fade = (track.fade + if own { step } else { -step }).clamp(0.0, 1.0);
        sink.set_volume(Volume::Linear(track.fade * level));
        if sink.empty() || !own && track.fade == 0.0 {
            commands.entity(entity).despawn();
        }
    }
    let Some(follows) = next else { return };
    let list: &[&str] = if menu { &MENU } else { &GAME };
    let index = follows.unwrap_or_else(|| {
        let now = std::time::SystemTime::UNIX_EPOCH.elapsed();
        now.unwrap_or(Duration::ZERO).subsec_millis() as usize
    }) % list.len();
    debug!("музыка {}", list[index]);
    commands.spawn((
        Track {
            menu,
            index,
            fade: 0.0,
        },
        AudioPlayer::new(assets.load(list[index])),
        PlaybackSettings {
            mode: PlaybackMode::Once,
            volume: Volume::Linear(0.0),
            ..default()
        },
    ));
}
