//! Моторы: машины города, поезд, самолёт и грузовик, который ведёт игрок. Слышны ближайшие,
//! не больше [`VOICES`]: чем дальше от камеры, тем тише, слева и справа — по-разному.

use bevy::{
    audio::{AudioSinkPlayback, SpatialAudioSink, SpatialScale, Volume},
    prelude::*,
};
use di_core::clock::Speed;
use di_game::lobby::{Lobby, Preferences};

use crate::{
    city::simulation::Current,
    person::{Walker, drive::Ride},
    traffic::{Plane, Traffic, TrafficSystems, Train, road::Kind},
};

/// Моторов одновременно не больше.
pub const VOICES: usize = 8;
/// Доля громкости в секунду: мотор появляется и затихает плавно, без щелчка.
const CHANGE: f32 = 2.5;
/// Уже звучащий мотор уступает место, только если новый заметно громче.
const STICKY: f32 = 1.25;
/// Уши в полуметре от середины, источник ближе метра: Bevy меняет только стороны,
/// а расстояние считается здесь.
const EARS: SpatialScale = SpatialScale(Vec3::splat(0.25));
const SIDE: f32 = 1.6;

pub const FILES: [&str; 4] = [
    "sounds/car.ogg",
    "sounds/truck.ogg",
    "sounds/train.ogg",
    "sounds/plane.ogg",
];

pub struct EnginesPlugin;

impl Plugin for EnginesPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, run.after(TrafficSystems));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Vehicle(u32),
    Train,
    Plane,
    Own,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motor {
    Car,
    Truck,
    Train,
    Plane,
}

impl Motor {
    pub fn file(self) -> &'static str {
        FILES[self as usize]
    }

    /// Громкость вблизи; до какого расстояния она полная и с какого мотора не слышно.
    fn reach(self) -> (f32, f32, f32) {
        match self {
            Self::Car => (0.35, 8.0, 110.0),
            Self::Truck => (0.5, 10.0, 150.0),
            Self::Train => (0.7, 30.0, 380.0),
            Self::Plane => (0.6, 60.0, 650.0),
        }
    }

    /// Крейсерская скорость: от неё зависит высота звука.
    fn pace(self) -> f32 {
        match self {
            Self::Car => 40.0,
            Self::Truck => 34.0,
            Self::Train => 55.0,
            Self::Plane => 1.0,
        }
    }
}

/// Мотор в мире.
#[derive(Clone, Copy, Debug)]
pub struct Heard {
    pub source: Source,
    pub motor: Motor,
    pub at: Vec3,
    pub speed: f32,
}

impl Heard {
    /// Громкость в `far` от уха.
    pub fn gain(&self, far: f32) -> f32 {
        let (near, full, end) = self.motor.reach();
        let k = ((end - far) / (end - full)).clamp(0.0, 1.0);
        // стоит — работает на холостом ходу
        let work = 0.4 + 0.6 * (self.speed.abs() / self.motor.pace()).min(1.0);
        near * k * k * work
    }

    pub fn pitch(&self) -> f32 {
        0.75 + 0.45 * (self.speed.abs() / self.motor.pace()).min(1.4)
    }
}

/// Что слышно из всего списка: не больше [`VOICES`], громкие первыми. Свой грузовик — всегда.
pub fn choose(all: &[Heard], ear: Vec3, playing: impl Fn(Source) -> bool) -> Vec<(Heard, f32)> {
    let mut list: Vec<_> = all
        .iter()
        .map(|h| (*h, h.gain(h.at.distance(ear))))
        .filter(|(_, gain)| *gain > 0.002)
        .collect();
    let rank = |(h, gain): &(Heard, f32)| match h.source {
        Source::Own => f32::MAX,
        source if playing(source) => gain * STICKY,
        _ => *gain,
    };
    list.sort_by(|a, b| rank(b).total_cmp(&rank(a)));
    list.truncate(VOICES);
    list
}

#[derive(Component)]
pub(super) struct Voice {
    pub source: Source,
    pub gain: f32,
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn run(
    mut commands: Commands,
    mut voices: Query<
        (
            Entity,
            &mut Voice,
            &mut Transform,
            Option<&mut SpatialAudioSink>,
        ),
        Without<Camera3d>,
    >,
    camera: Single<&Transform, With<Camera3d>>,
    (trains, planes): (
        Query<(&Train, &Transform), (Without<Camera3d>, Without<Voice>)>,
        Query<&Transform, (With<Plane>, Without<Camera3d>, Without<Voice>)>,
    ),
    (traffic, ride, walker): (Res<Traffic>, Res<Ride>, Res<Walker>),
    (current, lobby): (Res<Current>, Option<Res<Lobby>>),
    (assets, prefs, time): (Res<AssetServer>, Res<Preferences>, Res<Time<Real>>),
    map: Res<crate::map::MapView>,
) {
    let level = prefs.sound_level();
    let mut all = Vec::new();
    // в меню и в комнате улицу не слышно
    if level > 0.0 && lobby.is_none() && (walker.inside.is_none() || map.active) {
        let paused = current
            .0
            .as_ref()
            .is_some_and(|s| s.pace.effective == Speed::Paused);
        // на паузе стоящие машины молчат
        let runs = |speed: f32| !paused || speed.abs() > 0.5;
        all.extend(traffic.vehicles().map(|(v, at)| Heard {
            source: Source::Vehicle(v.id),
            motor: match v.kind {
                Kind::Car(_) | Kind::Van => Motor::Car,
                Kind::Truck | Kind::Semi => Motor::Truck,
            },
            at: Vec3::new(at.x, 1.0, at.y),
            speed: v.speed,
        }));
        all.extend(trains.iter().map(|(train, at)| Heard {
            source: Source::Train,
            motor: Motor::Train,
            at: at.translation,
            speed: train.speed,
        }));
        all.retain(|h| runs(h.speed));
        all.extend(planes.iter().map(|at| Heard {
            source: Source::Plane,
            motor: Motor::Plane,
            at: at.translation,
            speed: 1.0,
        }));
        all.extend(ride.truck.iter().map(|truck| Heard {
            source: Source::Own,
            motor: Motor::Truck,
            at: truck.pos,
            speed: truck.speed,
        }));
    }
    let playing: Vec<_> = voices.iter().map(|(_, v, ..)| v.source).collect();
    let mut chosen = choose(&all, camera.translation, |s| playing.contains(&s));
    let side = |at: Vec3| {
        let to = camera.rotation.inverse() * (at - camera.translation);
        Transform::from_translation(to.normalize_or_zero() * SIDE)
    };
    let step = CHANGE * time.delta_secs().min(0.1);
    let mut count = 0;
    for (entity, mut voice, mut place, sink) in &mut voices {
        let found = chosen.iter().position(|(h, _)| h.source == voice.source);
        let target = found.map(|i| chosen.swap_remove(i));
        let goal = target.map_or(0.0, |(_, gain)| gain);
        voice.gain += (goal - voice.gain).clamp(-step, step);
        // звук выключили — тишина сразу
        if target.is_none() && (voice.gain <= 0.0 || level == 0.0) {
            commands.entity(entity).despawn();
            continue;
        }
        count += 1;
        if let Some((heard, _)) = target {
            *place = side(heard.at);
        }
        if let Some(mut sink) = sink {
            sink.set_volume(Volume::Linear(voice.gain * level));
            if let Some((heard, _)) = target {
                sink.set_speed(heard.pitch());
            }
        }
    }
    chosen.sort_by(|a, b| b.1.total_cmp(&a.1));
    // затихающие тоже занимают место: предел общий
    for (heard, _) in chosen.into_iter().take(VOICES.saturating_sub(count)) {
        debug!("мотор {:?} {:?}", heard.motor, heard.source);
        commands.spawn((
            Voice {
                source: heard.source,
                gain: 0.0,
            },
            side(heard.at),
            AudioPlayer::new(assets.load(heard.motor.file())),
            PlaybackSettings::LOOP
                .with_volume(Volume::Linear(0.0))
                .with_speed(heard.pitch())
                .with_spatial(true)
                .with_spatial_scale(EARS),
        ));
    }
}
