//! Замеры: `--bench` — облёт города с записью кадров, `--tour` — смена городов туда и обратно
//! с записью памяти, `--bench-map` — облёт столицы в режиме карты, `--bench-pace` — скорость времени
//! сразу после загрузки партии. `--bench` с ключом `--saves папка` идёт вместе с экономикой на ×8. Итог печатается в `--out файл` и программа выходит.
//! Русские строки здесь для отчёта разработчику, без перевода.

use bevy::{camera::visibility::ViewVisibility, prelude::*, window::WindowMode};
use di_core::CityId;

use di_core::{Command, clock::Speed};

use crate::{
    city::{
        ShowCity, arg,
        simulation::{Current, Session},
        stream::{ActiveCity, CityStage},
    },
    map::{Layer, MapView},
    person::PersonSystems,
};

fn has(name: &str) -> bool {
    std::env::args().any(|a| a == name)
}

/// В замерах окно — во весь экран, без рамки: с рамкой 1920×1080 на такой же экран не помещается.
pub fn window_mode() -> WindowMode {
    if (has("--bench") || has("--bench-map") || has("--bench-pace")) && arg("--size").is_none() {
        WindowMode::BorderlessFullscreen(MonitorSelection::Primary)
    } else {
        WindowMode::Windowed
    }
}

pub struct BenchPlugin;

impl Plugin for BenchPlugin {
    fn build(&self, app: &mut App) {
        #[cfg(feature = "profile")]
        {
            app.add_plugins(bevy::render::diagnostic::RenderDiagnosticsPlugin);
            crate::profile::begin();
        }
        if has("--bench-map") {
            app.add_systems(
                Update,
                fly_map
                    .after(crate::map::MapSystems)
                    .run_if(in_state(CityStage::Ready)),
            );
        } else if has("--bench") {
            app.add_systems(
                Update,
                // персонаж партии тоже двигает камеру: облёт — последним
                fly.after(PersonSystems).run_if(in_state(CityStage::Ready)),
            );
        } else if has("--bench-pace") {
            app.add_systems(Update, pace);
        } else if has("--tour") {
            app.init_resource::<WorstFrame>()
                .add_systems(PreUpdate, watch_frames)
                .add_systems(Update, tour.run_if(in_state(CityStage::Ready)));
        }
    }
}

fn report(text: &str) {
    info!("{text}");
    if let Some(path) = arg("--out") {
        use std::io::Write;
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path);
        if let Err(error) = file.and_then(|mut f| writeln!(f, "{text}")) {
            error!("запись замера: {error}");
        }
    }
}

/// Отрезок облёта: имя, секунд, откуда и куда. Доли — от половины города.
const LEGS: [(&str, f32, [f32; 3], [f32; 3]); 4] = [
    (
        "улица, 60 стад/с",
        10.0,
        [-0.3, 9.0, 0.02],
        [0.1, 9.0, 0.02],
    ),
    (
        "над домами, 150 стад/с",
        10.0,
        [0.5, 90.0, 0.5],
        [-0.3, 90.0, -0.3],
    ),
    (
        "высоко, 300 стад/с",
        10.0,
        [-0.9, 260.0, 0.9],
        [0.8, 260.0, -0.7],
    ),
    (
        "весь город сверху",
        6.0,
        [0.0, 900.0, 1.3],
        [0.2, 900.0, 1.2],
    ),
];
/// Прогрев перед отрезком: камера прыгает, подробные куски строятся.
const WARMUP: f32 = 2.5;

#[derive(Default)]
struct Flight {
    leg: usize,
    time: f32,
    frames: Vec<f32>,
    seen: (usize, usize),
}

#[allow(clippy::too_many_arguments)]
fn fly(
    time: Res<Time<Real>>,
    active: Res<ActiveCity>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
    visible: Query<&ViewVisibility, With<Mesh3d>>,
    (entities, window): (Query<()>, Single<&Window>),
    (session, current): (Option<Res<Session>>, Res<Current>),
    mut flight: Local<Flight>,
    mut exit: MessageWriter<AppExit>,
    #[cfg(feature = "profile")] store: Res<bevy::diagnostic::DiagnosticsStore>,
) {
    let Some(plan) = &active.plan else { return };
    let day = current.0.as_ref().map(|s| s.game.world.cities.day);
    if let Some(session) = session.filter(|_| flight.leg == 0 && flight.time == 0.0) {
        session.send(Command::Speed(Speed::Octuple));
    }
    let Some(&(name, length, from, to)) = LEGS.get(flight.leg) else {
        return;
    };
    let at = |p: [f32; 3]| Vec3::new(p[0] * plan.half, p[1], p[2] * plan.half);
    let (from, to) = (at(from), at(to));
    let part = ((flight.time - WARMUP) / length).clamp(0.0, 1.0);
    let place = from.lerp(to, part);
    let look = (to - from).normalize() - Vec3::Y * (place.y / 700.0).min(0.9);
    **camera = Transform::from_translation(place).looking_to(look, Vec3::Y);

    flight.time += time.delta_secs();
    if flight.time > WARMUP {
        #[cfg(feature = "profile")]
        if flight.frames.is_empty() {
            crate::profile::begin();
        }
        flight.frames.push(time.delta_secs() * 1000.0);
        let seen = visible.iter().filter(|v| v.get()).count();
        flight.seen.0 = flight.seen.0.max(seen);
        flight.seen.1 = visible.iter().count();
    }
    if flight.time < WARMUP + length {
        return;
    }
    let Flight {
        leg,
        mut frames,
        seen,
        ..
    } = std::mem::take(&mut *flight);
    frames.sort_by(f32::total_cmp);
    let mean = frames.iter().sum::<f32>() / frames.len() as f32;
    let share = |p: f32| frames[((frames.len() - 1) as f32 * p) as usize];
    report(&format!(
        "{} {}×{} · {name}: {:.0} кадров/с, медиана {:.2} мс, 99% {:.2} мс, худший {:.2} мс; мешей видно до {} из {}, сущностей {}",
        plan.name,
        window.physical_width(),
        window.physical_height(),
        1000.0 / mean,
        share(0.5),
        share(0.99),
        share(1.0),
        seen.0,
        seen.1,
        entities.iter().count(),
    ));
    if let Some(day) = day {
        report(&format!("день {day}"));
    }
    #[cfg(feature = "profile")]
    report(&(crate::profile::end(frames.len()) + &crate::profile::gpu(&store)));
    flight.leg = leg + 1;
    if flight.leg == LEGS.len() {
        exit.write(AppExit::Success);
    }
}

/// Отрезок облёта карты: имя, секунд, высота, слой, откуда и куда (доли от половины города).
type MapLeg = (&'static str, f32, f32, Layer, [f32; 2], [f32; 2]);
const MAP_LEGS: [MapLeg; 4] = [
    (
        "карта 700, сетка",
        10.0,
        700.0,
        Layer::Grid,
        [-0.8, 0.3],
        [0.8, -0.3],
    ),
    (
        "карта 700, слой районов",
        10.0,
        700.0,
        Layer::Zones,
        [0.8, 0.6],
        [-0.8, -0.6],
    ),
    (
        "карта 300, сетка",
        10.0,
        300.0,
        Layer::Grid,
        [-0.6, -0.2],
        [0.6, 0.2],
    ),
    (
        "карта 2600, весь город",
        6.0,
        2600.0,
        Layer::Soil,
        [0.0, 0.0],
        [0.1, 0.1],
    ),
];

/// Облёт столицы в режиме карты; экономика идёт на ×8, чтобы дни сменялись во время замера.
#[allow(clippy::too_many_arguments)]
fn fly_map(
    time: Res<Time<Real>>,
    active: Res<ActiveCity>,
    mut map: ResMut<MapView>,
    session: Option<Res<Session>>,
    current: Res<Current>,
    visible: Query<&ViewVisibility, With<Mesh3d>>,
    (entities, window): (Query<()>, Single<&Window>),
    mut flight: Local<(Flight, Option<u32>)>,
    mut exit: MessageWriter<AppExit>,
) {
    let (Some(plan), Some(session), Some(snapshot)) = (&active.plan, session, &current.0) else {
        return;
    };
    let (flight, first_day) = &mut *flight;
    let day = snapshot.game.world.cities.day;
    if first_day.is_none() {
        session.send(Command::Speed(Speed::Octuple));
        *first_day = Some(day);
    }
    let Some(&(name, length, height, layer, from, to)) = MAP_LEGS.get(flight.leg) else {
        return;
    };
    let at = |p: [f32; 2]| Vec2::new(p[0], p[1]) * plan.half;
    let part = ((flight.time - WARMUP) / length).clamp(0.0, 1.0);
    map.active = true;
    map.height = height;
    map.layer = layer;
    map.focus = at(from).lerp(at(to), part);

    flight.time += time.delta_secs();
    if flight.time > WARMUP {
        flight.frames.push(time.delta_secs() * 1000.0);
        let seen = visible.iter().filter(|v| v.get()).count();
        flight.seen.0 = flight.seen.0.max(seen);
        flight.seen.1 = visible.iter().count();
    }
    if flight.time < WARMUP + length {
        return;
    }
    let Flight {
        leg,
        mut frames,
        seen,
        ..
    } = std::mem::take(flight);
    frames.sort_by(f32::total_cmp);
    let mean = frames.iter().sum::<f32>() / frames.len() as f32;
    let share = |p: f32| frames[((frames.len() - 1) as f32 * p) as usize];
    report(&format!(
        "{} {}×{} · {name}: {:.0} кадров/с, медиана {:.2} мс, 99% {:.2} мс, худший {:.2} мс; мешей видно до {} из {}, сущностей {}; день {}",
        plan.name,
        window.physical_width(),
        window.physical_height(),
        1000.0 / mean,
        share(0.5),
        share(0.99),
        share(1.0),
        seen.0,
        seen.1,
        entities.iter().count(),
        day,
    ));
    flight.leg = leg + 1;
    if flight.leg == MAP_LEGS.len() {
        report(&format!(
            "дней за замер: {}",
            day - first_day.unwrap_or(day)
        ));
        exit.write(AppExit::Success);
    }
}

/// Сколько дней проходит за 20 с после загрузки партии и где скорость меняется.
/// `--bench-pace max` — то же на скорости «Максимум».
#[allow(clippy::too_many_arguments)]
fn pace(
    time: Res<Time<Real>>,
    stage: Res<State<CityStage>>,
    current: Res<Current>,
    session: Option<Res<Session>>,
    mut worst: Local<[f32; 2]>,
    (mut frames, mut second): (Local<Vec<f32>>, Local<u32>),
    mut last: Local<Option<Speed>>,
    mut ready: Local<Option<(f32, u32)>>,
    mut exit: MessageWriter<AppExit>,
) {
    let now = time.elapsed_secs();
    let shown = *stage.get() == CityStage::Ready;
    let longest = &mut worst[usize::from(shown)];
    *longest = longest.max(time.delta_secs() * 1000.0);
    let worst = *worst;
    let (Some(snapshot), Some(session)) = (&current.0, session) else {
        return;
    };
    let (pace, day) = (snapshot.pace, snapshot.game.world.cities.day);
    if *last != Some(pace.effective) {
        *last = Some(pace.effective);
        report(&format!(
            "{now:.2} с, день {day}: ×{} (выбрано ×{}), расчёт дня {:.1} мс, кадр {:.1} мс, город {}",
            pace.effective.factor(),
            pace.selected.factor(),
            pace.day.as_secs_f64() * 1000.0,
            pace.frame.as_secs_f64() * 1000.0,
            if shown {
                "показан"
            } else {
                "загружается"
            },
        ));
        let speed = if arg("--bench-pace").as_deref() == Some("max") {
            Speed::Max
        } else {
            Speed::Octuple
        };
        if pace.selected != speed {
            session.send(Command::Speed(speed));
        }
    }
    if !shown {
        return;
    }
    let (from, first) = *ready.get_or_insert_with(|| {
        report(&format!(
            "{now:.2} с: город показан, худший кадр загрузки {:.1} мс",
            worst[0]
        ));
        (now, day)
    });
    frames.push(time.delta_secs() * 1000.0);
    if pace.effective == Speed::Max && (now - from) as u32 > *second {
        *second = (now - from) as u32;
        report(&format!("{} с: ×{:.1}, день {day}", *second, pace.rate));
    }
    if now - from >= 20.0 {
        let late = frames.iter().filter(|ms| **ms > 1000.0 / 60.0).count();
        report(&format!(
            "за 20 с прошло дней: {}, {:.0} кадров/с, дольше 16,7 мс {:.1}% кадров, худший кадр {:.1} мс",
            day - first,
            frames.len() as f32 / (now - from),
            100.0 * late as f32 / frames.len() as f32,
            worst[1]
        ));
        exit.write(AppExit::Success);
    }
}

/// Самый долгий кадр с последней записи: город подгружается в фоне и не должен мешать.
#[derive(Resource, Default)]
struct WorstFrame {
    frames: u32,
    ms: f32,
}

fn watch_frames(time: Res<Time<Real>>, mut worst: ResMut<WorstFrame>) {
    worst.frames += 1;
    // первые кадры после записи ждут замер памяти, он вне игры
    if worst.frames > 2 {
        worst.ms = worst.ms.max(time.delta_secs() * 1000.0);
    }
}

/// Столица и ещё два города по кругу. `--dwell` — секунд в каждом: выходят и люди.
#[allow(clippy::too_many_arguments)]
fn tour(
    active: Res<ActiveCity>,
    time: Res<Time<Real>>,
    meshes: Res<Assets<Mesh>>,
    mut worst: ResMut<WorstFrame>,
    mut last: Local<(usize, f32)>,
    (mut stay, mut left): (Local<f32>, Local<Option<CityId>>),
    mut show: MessageWriter<ShowCity>,
    mut exit: MessageWriter<AppExit>,
) {
    const CITIES: [u16; 3] = [0, 5, 3];
    let rounds = arg("--rounds").and_then(|s| s.parse().ok()).unwrap_or(16);
    // уже попросили следующий город, но этот ещё не убран
    if *left == Some(active.id) || active.plan.is_none() {
        return;
    }
    let dwell = arg("--dwell").and_then(|s| s.parse().ok()).unwrap_or(0.0);
    *stay += time.delta_secs();
    if *stay < dwell {
        return;
    }
    *stay = 0.0;
    *left = Some(active.id);
    let (step, started) = *last;
    let now = time.elapsed_secs();
    report(&format!(
        "{step}: город {} готов за {:.2} с, худший кадр {:.1} мс, мешей {}, память {} МБ",
        active.id.0 + 1,
        now - started - dwell,
        worst.ms,
        meshes.len(),
        memory(),
    ));
    #[cfg(feature = "profile")]
    {
        report(&crate::profile::worst(worst.frames as usize));
        crate::profile::begin();
    }
    *worst = WorstFrame::default();
    *last = (step + 1, now);
    if step + 1 == rounds * CITIES.len() {
        exit.write(AppExit::Success);
        return;
    }
    show.write(ShowCity(CityId(CITIES[(step + 1) % CITIES.len()])));
}

/// Память программы и видеопамять всех программ, МБ.
fn memory() -> String {
    let run = |program: &str, args: &[&str]| {
        let out = std::process::Command::new(program).args(args).output();
        out.map_or(String::new(), |o| {
            String::from_utf8_lossy(&o.stdout).trim().to_owned()
        })
    };
    let script = format!(
        "(Get-Process -Id {}).PrivateMemorySize64 / 1MB -as [int]",
        std::process::id()
    );
    let own = run("pwsh", &["-NoProfile", "-Command", &script]);
    let gpu = run(
        "nvidia-smi",
        &["--query-gpu=memory.used", "--format=csv,noheader,nounits"],
    );
    format!("{own} (видеокарта {gpu})")
}
