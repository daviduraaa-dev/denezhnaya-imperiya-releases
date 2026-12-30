//! Устройство вывода. Bevy открывает его один раз при запуске: отключили наушники — и звука нет до
//! перезапуска. Поэтому звук идёт через свой поток вывода: он следит за устройством Windows по
//! умолчанию и открывает новое, а всё, что играло, начинается на нём заново.
//! Русские строки здесь для журнала разработчика, без перевода.

use std::{
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, channel},
    },
    time::Duration,
};

use bevy::{
    audio::{AudioSinkPlayback, Decodable, PlaybackMode, SpatialListener},
    prelude::*,
};
use rodio::{
    DeviceSinkBuilder, Player, Source, SpatialPlayer,
    cpal::traits::{DeviceTrait, HostTrait},
    mixer::Mixer,
};

use super::Effect;

/// Как часто проверять, не сменилось ли устройство.
const CHECK: Duration = Duration::from_secs(1);

/// Проверка `--demo-sound` просит открыть устройство заново, как после его смены.
pub static REOPEN: AtomicBool = AtomicBool::new(false);

#[derive(Resource)]
pub struct Output {
    mixer: Option<Mixer>,
    /// Новое устройство или `None`, если его не стало.
    changes: Mutex<Receiver<Option<Mixer>>>,
}

pub struct OutputPlugin;

impl Plugin for OutputPlugin {
    fn build(&self, app: &mut App) {
        let (tx, changes) = channel();
        // открытие занимает десятки мс, а само устройство живёт в этом потоке до замены
        let watch = std::thread::Builder::new().name("di-sound".into());
        let started = watch.spawn(move || {
            let (mut now, mut stream) = (None, None);
            loop {
                let device = rodio::cpal::default_host().default_output_device();
                let id = device.as_ref().and_then(|d| d.id().ok());
                if id != now || REOPEN.swap(false, Ordering::Relaxed) {
                    drop(stream.take());
                    let opened = device.and_then(|d| {
                        let sink = DeviceSinkBuilder::from_device(d).and_then(|d| d.open_stream());
                        sink.inspect_err(|e| warn!("Звук не открылся: {e}")).ok()
                    });
                    // не открылось — попробуем через секунду ещё раз
                    now = id.filter(|_| opened.is_some());
                    stream = opened.map(|mut sink| {
                        sink.log_on_drop(false);
                        sink
                    });
                    let mixer = stream.as_ref().map(|s| s.mixer().clone());
                    if tx.send(mixer).is_err() {
                        return;
                    }
                }
                std::thread::sleep(CHECK);
            }
        });
        if let Err(e) = started {
            warn!("Нет потока звука: {e}");
        }
        app.insert_resource(Output {
            mixer: None,
            changes: Mutex::new(changes),
        })
        .add_systems(
            PostUpdate,
            // раньше Bevy: он берёт только звуки, которые ещё не играют
            (super::effects, super::music, switch, play)
                .chain()
                .before(TransformSystems::Propagate),
        );
    }
}

type Playing = Or<(With<AudioSink>, With<SpatialAudioSink>)>;

/// Устройство сменилось: короткие звуки пропадают, музыка и моторы начинаются на новом.
fn switch(
    mut commands: Commands,
    mut output: ResMut<Output>,
    playing: Query<(Entity, Has<Effect>), Playing>,
) {
    let Some(mixer) = output.changes.get_mut().unwrap().try_iter().last() else {
        return;
    };
    info!(
        "устройство звука {}",
        if mixer.is_some() {
            "открыто"
        } else {
            "пропало"
        }
    );
    output.mixer = mixer;
    for (entity, short) in &playing {
        if short {
            commands.entity(entity).try_despawn();
        } else {
            commands
                .entity(entity)
                .try_remove::<(AudioSink, SpatialAudioSink)>();
        }
    }
}

type Waiting = (Without<AudioSink>, Without<SpatialAudioSink>);

/// То же, что делает Bevy со своим устройством, для настроек, которые есть в игре.
/// Вставка через `try_`: машину с мотором в этом же кадре могла убрать смена города.
fn play(
    mut commands: Commands,
    output: Res<Output>,
    sources: Res<Assets<AudioSource>>,
    queued: Query<(Entity, &AudioPlayer, &PlaybackSettings, Option<&Transform>), Waiting>,
    ended: Query<(Entity, &AudioSink), With<Effect>>,
) {
    for (entity, sink) in &ended {
        if sink.empty() {
            commands.entity(entity).try_despawn();
        }
    }
    let Some(mixer) = &output.mixer else { return };
    for (entity, player, settings, at) in &queued {
        let Some(source) = sources.get(&player.0) else {
            continue;
        };
        let looped = matches!(settings.mode, PlaybackMode::Loop);
        if settings.spatial {
            let scale = settings.spatial_scale.map_or(Vec3::ONE, |s| s.0);
            let ears = SpatialListener::default();
            let at = at.map_or(Vec3::ZERO, |t| t.translation);
            let place = |v: Vec3| (v * scale).to_array();
            let (left, right) = (ears.left_ear_offset, ears.right_ear_offset);
            let sink = SpatialPlayer::connect_new(mixer, place(at), place(left), place(right));
            if looped {
                sink.append(source.decoder().repeat_infinite());
            } else {
                sink.append(source.decoder());
            }
            let mut sink = SpatialAudioSink::new(sink);
            sink.set_speed(settings.speed);
            sink.set_volume(settings.volume);
            commands.entity(entity).try_insert(sink);
        } else {
            let sink = Player::connect_new(mixer);
            if looped {
                sink.append(source.decoder().repeat_infinite());
            } else {
                sink.append(source.decoder());
            }
            let mut sink = AudioSink::new(sink);
            sink.set_speed(settings.speed);
            sink.set_volume(settings.volume);
            commands.entity(entity).try_insert(sink);
        }
    }
}
