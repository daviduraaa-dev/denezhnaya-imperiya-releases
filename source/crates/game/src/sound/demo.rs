//! `--demo-sound`: проверка звука запуском. Стройка, отказ и снос звучат сразу после ответа
//! экономики; моторы слышны рядом с машиной, поездом и самолётом и молчат издали; F4 выключает и
//! включает всё. Итог — в журнале и в `--out`. Щелчки, музыку меню и свой грузовик проверяют
//! `--demo-bank`, `--demo-menu` и `--demo-freight` с `RUST_LOG=info,denezhnaya_imperiya=debug`.

use bevy::{audio::AudioSinkPlayback, prelude::*};
use di_core::{Building, Command, PlotId, clock::Speed};

use super::{
    Cue, Effect, Track,
    engines::{Source, VOICES, Voice},
};
use crate::{
    city::{
        GameCountry,
        simulation::{Current, Session},
        stream::{ActiveCity, CityStage},
    },
    map::{MapView, demo::free_plot, demo::report},
    person::PersonSystems,
    traffic::{Plane, Traffic, TrafficSystems, Train},
};

pub struct DemoPlugin;

impl Plugin for DemoPlugin {
    fn build(&self, app: &mut App) {
        if std::env::args().any(|a| a == "--demo-sound") {
            app.add_systems(
                Update,
                // камеру ставит сценарий, до моторов
                run.after(PersonSystems)
                    .before(TrafficSystems)
                    // F4 видно только в кадре нажатия
                    .before(super::toggle)
                    .run_if(in_state(CityStage::Ready))
                    .run_if(resource_exists::<Session>),
            );
        }
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq)]
enum Step {
    #[default]
    Build,
    Refuse,
    Demolish,
    Street,
    Car,
    Train,
    Plane,
    Far,
    Mute,
    Unmute,
    /// Устройство вывода сменилось: музыка и моторы продолжаются на новом.
    Device,
    Done,
}

#[derive(Default)]
struct Demo {
    step: Step,
    since: f32,
    sent: bool,
    plot: Option<PlotId>,
    /// Наибольшее число моторов сразу.
    most: usize,
    /// Наибольшая громкость нужного мотора за шаг.
    peak: f32,
    bad: bool,
}

impl Demo {
    fn go(&mut self, step: Step) {
        (self.step, self.since, self.sent, self.peak) = (step, 0.0, false, 0.0);
    }

    fn check(&mut self, good: bool, text: &str) {
        self.bad |= !good;
        report(&format!(
            "{}: {text}",
            if good { "верно" } else { "ОШИБКА" }
        ));
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn run(
    mut commands: Commands,
    mut demo: Local<Demo>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
    trains: Query<&Transform, (With<Train>, Without<Camera3d>)>,
    planes: Query<&Transform, (With<Plane>, Without<Camera3d>)>,
    started: Query<&Effect, Added<AudioSink>>,
    voices: Query<(&Voice, Option<&SpatialAudioSink>), Without<Camera3d>>,
    tracks: Query<(&Track, &AudioSink)>,
    mut map: ResMut<MapView>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    (current, country, session): (Res<Current>, Res<GameCountry>, Res<Session>),
    (active, traffic, time): (Res<ActiveCity>, Res<Traffic>, Res<Time<Real>>),
) {
    let demo = &mut *demo;
    let Some(snapshot) = &current.0 else { return };
    let game = &snapshot.game;
    demo.since += time.delta_secs();
    demo.most = demo.most.max(voices.iter().count());
    let heard = |source: fn(Source) -> bool| {
        let own = voices.iter().filter(|(v, _)| source(v.source));
        own.filter_map(|(_, sink)| Some(sink?.volume().to_linear()))
            .fold(0.0, f32::max)
    };
    if demo.since > 40.0 && demo.step != Step::Done {
        demo.check(false, &format!("шаг {:?} не закончился за 40 с", demo.step));
        demo.go(Step::Done);
    }
    let sound = |cue: Cue| started.iter().any(|e| e.0 == cue);
    let view = |from: Vec3, to: Vec3| Transform::from_translation(from).looking_at(to, Vec3::Y);
    match demo.step {
        Step::Build | Step::Refuse => {
            if !demo.sent {
                if demo.since < 2.0 || !map.active {
                    return;
                }
                let free = || free_plot(&country.0, game, active.id);
                let Some(plot) = demo.plot.or_else(free) else {
                    return;
                };
                demo.plot = Some(plot);
                session.send(Command::Build {
                    plot,
                    kind: Building::Store,
                    style: 0,
                });
                (demo.sent, demo.since) = (true, 0.0);
            }
            let (cue, next) = if demo.step == Step::Build {
                (Cue::Build, Step::Refuse)
            } else {
                (Cue::Error, Step::Demolish)
            };
            if sound(cue) {
                let ms = demo.since * 1000.0;
                demo.check(
                    ms < 200.0,
                    &format!("{cue:?} через {ms:.0} мс после команды"),
                );
                demo.go(next);
            }
        }
        Step::Demolish => {
            if !demo.sent
                && demo.since > 2.0
                && let Some(b) = game
                    .company()
                    .buildings
                    .iter()
                    .find(|b| Some(b.plot) == demo.plot)
            {
                session.send(Command::Demolish(b.id));
                (demo.sent, demo.since) = (true, 0.0);
            }
            if sound(Cue::Cash) {
                let ms = demo.since * 1000.0;
                demo.check(ms < 200.0, &format!("Cash через {ms:.0} мс после команды"));
                session.send(Command::Speed(Speed::Normal));
                map.request_toggle = true;
                demo.go(Step::Street);
            }
        }
        Step::Street => {
            if demo.since > 3.0 && traffic.vehicles().next().is_some() {
                demo.go(Step::Car);
            }
        }
        Step::Car => {
            let Some((v, at)) = traffic.vehicles().find(|(v, _)| v.speed > 5.0) else {
                return;
            };
            let _ = v;
            let at = Vec3::new(at.x, 1.0, at.y);
            **camera = view(at + Vec3::new(4.0, 5.0, 4.0), at);
            demo.peak = demo.peak.max(heard(|s| matches!(s, Source::Vehicle(_))));
            if demo.since > 3.0 {
                demo.check(demo.peak > 0.1, &format!("машина рядом: {:.2}", demo.peak));
                demo.go(Step::Train);
            }
        }
        Step::Train => {
            let Some(train) = trains.iter().next() else {
                report("поезда в городе нет");
                return demo.go(Step::Plane);
            };
            let at = train.translation + Vec3::Y * 30.0;
            **camera = view(at + Vec3::new(-20.0, 10.0, 25.0), at);
            demo.peak = demo.peak.max(heard(|s| s == Source::Train));
            if demo.since > 3.0 {
                demo.check(demo.peak > 0.1, &format!("поезд рядом: {:.2}", demo.peak));
                demo.go(Step::Plane);
            }
        }
        Step::Plane => {
            let Some(plane) = planes.iter().next() else {
                report("самолёта в городе нет");
                return demo.go(Step::Far);
            };
            let at = plane.translation;
            **camera = view(at + Vec3::new(-60.0, 35.0, 75.0), at);
            demo.peak = demo.peak.max(heard(|s| s == Source::Plane));
            if demo.since > 3.0 {
                demo.check(demo.peak > 0.1, &format!("самолёт рядом: {:.2}", demo.peak));
                demo.go(Step::Far);
            }
        }
        Step::Far => {
            **camera = view(Vec3::new(0.0, 3000.0, 1.0), Vec3::ZERO);
            if demo.since > 2.0 {
                let left = voices.iter().count();
                demo.check(left == 0, &format!("высоко над городом моторов: {left}"));
                demo.go(Step::Mute);
            }
        }
        Step::Mute | Step::Unmute => {
            let mute = demo.step == Step::Mute;
            if !demo.sent {
                keys.press(KeyCode::F4);
                demo.sent = true;
                return;
            }
            keys.release(KeyCode::F4);
            if demo.since < 3.0 {
                return;
            }
            let music = tracks.iter().map(|(_, s)| s.volume().to_linear());
            let music = music.fold(0.0, f32::max);
            let name = tracks.iter().next().map(|(t, _)| t.index + 1);
            demo.check(
                (music == 0.0) == mute && name.is_some(),
                &format!("F4: громкость музыки {music:.2}, трек {name:?}"),
            );
            demo.go(if mute { Step::Unmute } else { Step::Device });
        }
        Step::Device => {
            if !demo.sent {
                super::output::REOPEN.store(true, std::sync::atomic::Ordering::Relaxed);
                demo.sent = true;
                return;
            }
            // музыка началась сначала — значит, играет уже новое устройство
            let place = |(_, s): (&Track, &AudioSink)| s.position().as_secs_f32();
            let music = tracks.iter().map(place).fold(0.0, f32::max);
            if demo.since > 6.0 {
                demo.check(
                    (0.5..demo.since).contains(&music),
                    &format!("новое устройство: музыка играет {music:.1} с"),
                );
                demo.go(Step::Done);
            }
        }
        Step::Done => {
            if demo.sent {
                return;
            }
            demo.sent = true;
            let most = demo.most;
            demo.check(most <= VOICES, &format!("моторов сразу не больше {most}"));
            commands.write_message(if demo.bad {
                AppExit::error()
            } else {
                AppExit::Success
            });
        }
    }
}
