use std::path::PathBuf;

use bevy::{
    audio::{AudioSource, Decodable, Source as _},
    ecs::system::RunSystemOnce,
    prelude::*,
};
use di_core::{Building, BuildingId, Command, PlotId, UnitRef, clock::Speed};

use super::{
    Cue, Effect, Outcome, effects,
    engines::{self, Heard, Motor, Source, VOICES, choose},
    files,
};
use di_game::lobby::Preferences;

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets")
}

struct Wave {
    rate: usize,
    channels: usize,
    data: Vec<f32>,
}

impl Wave {
    /// Декодирует тем же кодом, что и игра.
    fn read(file: &str) -> Self {
        let bytes = std::fs::read(folder().join(file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        let source = AudioSource {
            bytes: bytes.into(),
        }
        .decoder();
        Self {
            rate: source.sample_rate().get() as usize,
            channels: source.channels().get().into(),
            data: source.collect(),
        }
    }

    fn seconds(&self) -> f32 {
        (self.data.len() / self.channels) as f32 / self.rate as f32
    }

    fn peak(&self) -> f32 {
        self.data.iter().fold(0.0, |a, s| a.max(s.abs()))
    }

    fn loudness(data: &[f32]) -> f32 {
        (data.iter().map(|s| s * s).sum::<f32>() / data.len() as f32).sqrt()
    }
}

#[test]
fn every_file_decodes_without_clipping_or_clicks() {
    for file in files() {
        let wave = Wave::read(file);
        let (peak, loud) = (wave.peak(), Wave::loudness(&wave.data));
        assert!((0.3..0.95).contains(&peak), "{file}: пик {peak}");
        assert!((0.03..0.3).contains(&loud), "{file}: громкость {loud}");
        let ends = wave.data[0].abs().max(wave.data[wave.data.len() - 1].abs());
        let seconds = wave.seconds();
        if engines::FILES.contains(&file) {
            assert_eq!(wave.channels, 1, "{file}");
            assert!((seconds - 4.0).abs() < 0.01, "{file}: {seconds} с");
            // на стыке круга волна ломается не сильнее, чем внутри него
            let d = &wave.data;
            let bend = |i: usize| {
                let at = |k: usize| d[(i + k) % d.len()];
                (at(0) - 2.0 * at(1) + at(2)).abs()
            };
            let inside = (0..d.len() - 2).map(bend).fold(0.0, f32::max);
            let seam = bend(d.len() - 2).max(bend(d.len() - 1));
            assert!(seam <= inside, "{file}: стык {seam}, внутри {inside}");
            continue;
        }
        assert!(ends < 0.02, "{file}: на краях {ends}");
        let long = Cue::ALL.iter().all(|c| c.file().0 != file);
        let limits = if long { 60.0..180.0 } else { 0.05..1.6 };
        assert!(limits.contains(&seconds), "{file}: {seconds} с");
        // тишины внутри трека нет
        if long {
            let half = wave.rate * wave.channels / 2;
            let body = &wave.data[half * 2..wave.data.len() - half * 12];
            let quiet = body.chunks(half).map(Wave::loudness).fold(1.0, f32::min);
            assert!(quiet > 0.01, "{file}: провал {quiet}");
        }
    }
}

/// Каждый файл звука записан в лицензиях и нужен игре.
#[test]
fn every_file_has_a_licence_and_a_use() {
    let text = std::fs::read_to_string(folder().join("LICENSES.md")).unwrap();
    for entry in std::fs::read_dir(folder().join("sounds")).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        assert!(text.contains(&format!("`sounds/{name}`")), "{name}");
        assert!(files().any(|f| f == format!("sounds/{name}")), "{name}");
    }
}

/// `SUCCESS_SOUND` и отказ в `client/Store.lua`.
#[test]
fn commands_sound_as_in_the_original() {
    let id = BuildingId(1);
    let plot = PlotId(0);
    let kind = Building::Store;
    let key = String::new();
    let sounds = [
        (
            Command::Build {
                plot,
                kind,
                style: 0,
            },
            Some(Cue::Build),
        ),
        (
            Command::BuildTemplate {
                plot,
                key,
                style: 0,
            },
            Some(Cue::Build),
        ),
        (Command::AddFloor(id), Some(Cue::Build)),
        (Command::SellUnits(id, 1), Some(Cue::Cash)),
        (Command::SellBuilding(id), Some(Cue::Cash)),
        (Command::Demolish(id), Some(Cue::Cash)),
        (Command::Speed(Speed::Normal), None),
        (Command::SetRent(id, 1.0), None),
    ];
    for (command, cue) in sounds {
        let outcome = Outcome::of(&command);
        assert_eq!(outcome.cue(true), cue, "{command:?}");
        assert_eq!(outcome.cue(false), Some(Cue::Error), "{command:?}");
    }
    let at = UnitRef {
        building: id,
        slot: 0,
    };
    assert_eq!(Outcome::of(&Command::AtStation(at)).cue(false), None);
}

fn car(id: u32, x: f32) -> Heard {
    Heard {
        source: Source::Vehicle(id),
        motor: Motor::Car,
        at: Vec3::X * x,
        speed: 30.0,
    }
}

#[test]
fn only_the_nearest_engines_are_heard() {
    let mut all: Vec<_> = (0..40).map(|i| car(i, 5.0 + i as f32 * 4.0)).collect();
    // свой грузовик слышно всегда, даже когда рядом много машин
    all.push(Heard {
        source: Source::Own,
        motor: Motor::Truck,
        at: Vec3::X * 60.0,
        speed: 0.0,
    });
    let heard = choose(&all, Vec3::ZERO, |_| false);
    assert_eq!(heard.len(), VOICES);
    assert_eq!(heard[0].0.source, Source::Own);
    for (i, (h, gain)) in heard[1..].iter().enumerate() {
        assert_eq!(h.source, Source::Vehicle(i as u32));
        assert!(*gain > 0.0);
    }
    // дальше — тише, за пределом — тишина; быстрее — громче и выше
    let near = car(0, 0.0);
    assert!(near.gain(10.0) > near.gain(50.0) && near.gain(50.0) > 0.0);
    assert_eq!(near.gain(200.0), 0.0);
    let idle = Heard { speed: 0.0, ..near };
    assert!(idle.gain(10.0) < near.gain(10.0) && idle.pitch() < near.pitch());
    // звучащий мотор не сменяется соседним из-за мелкой разницы
    let pair: Vec<_> = (0..=VOICES as u32)
        .map(|i| car(i, 30.0 + i as f32 * 0.01))
        .collect();
    let last = Source::Vehicle(VOICES as u32);
    let kept = choose(&pair, Vec3::ZERO, |s| s == last);
    assert!(kept.iter().any(|(h, _)| h.source == last));
}

#[test]
fn short_sounds_are_limited_and_can_be_switched_off() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<AudioSource>()
        .add_message::<Cue>()
        .init_resource::<Preferences>();
    let world = app.world_mut();
    let count = |world: &mut World| {
        world.write_message(Cue::Error);
        world.write_message(Cue::Error);
        world.run_system_once(effects).unwrap();
        let count = world.query::<&Effect>().iter(world).count();
        world.resource_mut::<Messages<Cue>>().clear();
        count
    };
    assert_eq!(count(world), 1);
    for _ in 0..20 {
        count(world);
    }
    assert_eq!(count(world), super::EFFECTS);
    let entities: Vec<_> = world
        .query_filtered::<Entity, With<Effect>>()
        .iter(world)
        .collect();
    for e in entities {
        world.despawn(e);
    }
    world.resource_mut::<Preferences>().sound = false;
    assert_eq!(count(world), 0);
}
