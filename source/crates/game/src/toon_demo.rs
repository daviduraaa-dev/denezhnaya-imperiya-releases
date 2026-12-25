//! `--demo-toon`: проверка мультяшного движения запуском. В столице без партии ставятся все премиальные
//! здания, серии, украшения и предприятия; каждая группа снимается в трёх фазах движения (часы шейдера
//! остановлены на заданной секунде, поэтому снимки повторяются), затем идут события: стройка, новые этажи,
//! наведение, щелчок, прохожий, пауза. Снимки — в `--shots папка`; без неё вместо снимков в консоль идёт
//! худший кадр каждой сцены: сам снимок экрана задерживает кадр на 20–30 мс.

use bevy::{
    camera_controller::free_camera::FreeCameraState,
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk},
};
use di_core::{
    Building, PlotId,
    cosmetics::{Decor, Premium, Series},
};
use di_game::toon::motion::{Event, Motion};

use crate::city::{
    GameCountry, PlayerBuildings, arg,
    life::{LifeSystems, Poke},
    plan::{PlayerBuilding, Skin},
    stream::{ActiveCity, CityStage},
};

/// Секунды шейдера для трёх фаз: у соседей разный сдвиг, поэтому в кадр попадают разные «выходки».
const PHASES: [f64; 3] = [1.1, 34.6, 70.3];
/// Кадров на подгрузку подробных домов после перелёта камеры.
const SETTLE: u32 = 90;

pub struct ToonDemoPlugin;

impl Plugin for ToonDemoPlugin {
    fn build(&self, app: &mut App) {
        if std::env::args().any(|a| a == "--demo-toon") {
            app.init_resource::<Demo>().add_systems(
                Update,
                run.after(LifeSystems).run_if(in_state(CityStage::Ready)),
            );
        }
    }
}

#[derive(Clone, Debug)]
enum Act {
    /// Часы стоят на этой секунде.
    Freeze(f64),
    /// Поставить или перестроить дом и подождать секунд.
    Build(PlayerBuilding, f32),
    Poke(PlotId, Event, f32),
    /// Скорость игры и сколько ждать.
    Speed(f32, f32),
    Wait(f32),
}

struct Step {
    name: String,
    view: Transform,
    act: Act,
}

#[derive(Resource, Default)]
struct Demo {
    steps: Vec<Step>,
    next: usize,
    ready: bool,
    started: bool,
    frames: u32,
    wait: f32,
    speed: Option<f32>,
    busy: bool,
    /// Худший кадр сцены, мс.
    worst: f32,
}

fn building(
    plot: PlotId,
    kind: Building,
    skin: Option<Skin>,
    decor: Option<Decor>,
) -> PlayerBuilding {
    PlayerBuilding {
        plot,
        kind,
        floors: if kind.def().property.is_some() { 6 } else { 1 },
        style: None,
        skin,
        decor,
        label: String::new(),
    }
}

/// Сценарий: ряды зданий у центра столицы и виды на них.
fn plan(
    active: &ActiveCity,
    country: &di_core::Country,
    buildings: &mut PlayerBuildings,
) -> Vec<Step> {
    let city = country.city(active.id);
    let size = active.plan.as_ref().map_or(0, |p| p.size) as usize;
    let (x, z) = city.crossroads();
    let step = di_core::country::CELL;
    let line = |v: f64| ((v + city.half()) / step) as usize;
    let (col, row) = (line(x).clamp(5, size - 6), line(z).clamp(9, size - 4));
    let plot = |r: usize, c: usize| PlotId(city.first_plot.0 + (r * size + c) as u32);
    let spot = |plot: PlotId| {
        let (x, z) = city.plot_center(plot);
        Vec3::new(x as f32, 0.0, z as f32)
    };
    let premium = Premium::ALL
        .iter()
        .map(|&p| (p.def().building, Some(Skin::Premium(p)), None));
    let series = Series::ALL
        .iter()
        .map(|&s| (Building::Store, Some(Skin::Series(s)), None));
    let decor = Decor::ALL
        .iter()
        .map(|&d| (Building::Housing, None, Some(d)));
    let works = Building::ALL.iter().map(|&k| (k, None, None));
    let groups: [(&str, Vec<_>); 3] = [
        ("premium", premium.collect()),
        ("cosmetics", series.chain(decor).collect()),
        ("works", works.collect()),
    ];
    let mut steps = Vec::new();
    let mut film = |name: String, view: Transform| {
        for (n, &at) in PHASES.iter().enumerate() {
            steps.push(Step {
                name: format!("{name}-{}", n + 1),
                view,
                act: Act::Freeze(at),
            });
        }
    };
    let look =
        |at: Vec3, from: Vec3| Transform::from_translation(at + from).looking_at(at, Vec3::Y);
    // ряды идут на север через один, перед каждым свободная улица
    let mut r = row + 2;
    for (name, list) in groups {
        for (n, four) in list.chunks(4).enumerate() {
            let c = col - 4 + n % 2 * 4;
            if n > 0 && n % 2 == 0 {
                r -= 1;
            }
            for (i, &(kind, skin, decor)) in four.iter().enumerate() {
                buildings
                    .0
                    .push(building(plot(r, c + i), kind, skin, decor));
            }
            let middle = (spot(plot(r, c)) + spot(plot(r, c + 3))) / 2.0;
            let back = if name == "works" { 105.0 } else { 78.0 };
            let from = Vec3::new(18.0, back * 0.75, 135.0);
            film(
                format!("{name}-{}", n + 1),
                look(middle + Vec3::Y * 14.0, from),
            );
        }
        r -= 1;
    }
    let half = city.half() as f32;
    let center = Vec3::new(x as f32, 0.0, z as f32);
    film(
        "street".into(),
        look(center + Vec3::new(0.0, 8.0, 0.0), Vec3::new(9.0, 6.0, 90.0)),
    );
    film(
        "towers".into(),
        look(
            center + Vec3::new(-60.0, 60.0, -260.0),
            Vec3::new(60.0, 60.0, 260.0),
        ),
    );
    for (name, zone) in [
        ("houses", di_core::Zone::Suburb),
        ("park", di_core::Zone::Residential),
    ] {
        let plots = country.plots(active.id);
        if let Some(i) = plots.iter().position(|p| p.zone == zone) {
            let at = spot(PlotId(city.first_plot.0 + i as u32));
            film(
                name.into(),
                look(
                    at + Vec3::new(60.0, 5.0, 60.0),
                    Vec3::new(30.0, 60.0, 130.0),
                ),
            );
        }
    }
    film(
        "far".into(),
        look(center, Vec3::new(0.0, half * 0.35, half * 0.7)),
    );

    // события — на часах, которые идут
    let place = plot(row + 2, col + 5);
    let view = look(spot(place) + Vec3::Y * 18.0, Vec3::new(25.0, 45.0, 105.0));
    let mut live = |name: &str, act: Act| {
        steps.push(Step {
            name: name.into(),
            view,
            act,
        });
    };
    live("event-0-empty", Act::Wait(1.0));
    let pig = building(
        place,
        Building::ALL[0],
        Some(Skin::Premium(Premium::ALL[6])),
        None,
    );
    live("event-1-build-a", Act::Build(pig.clone(), 0.12));
    for n in ["b", "c", "d", "e", "f"] {
        live(&format!("event-1-build-{n}"), Act::Wait(0.1));
    }
    let dressed = PlayerBuilding {
        decor: Some(Decor::ALL[0]),
        ..pig
    };
    live("event-2-decor-a", Act::Build(dressed, 0.2));
    live("event-2-decor-b", Act::Wait(0.15));
    for (name, event) in [
        ("3-hover", Event::Hover),
        ("4-click", Event::Click),
        ("5-greet", Event::Greet),
    ] {
        live(&format!("event-{name}-0"), Act::Wait(3.0));
        live(&format!("event-{name}-a"), Act::Poke(place, event, 0.2));
        for n in ["b", "c", "d"] {
            live(&format!("event-{name}-{n}"), Act::Wait(0.1));
        }
    }
    // трубы: на паузе дым тает, на ×8 валит гуще
    let factory = building(place, Building::Factory, None, None);
    live("event-6-speed-1", Act::Build(factory, 5.0));
    live("event-6-pause", Act::Speed(0.0, 2.5));
    live("event-6-speed-8", Act::Speed(8.0, 2.5));
    steps
}

#[allow(clippy::too_many_arguments)]
fn run(
    mut commands: Commands,
    mut demo: ResMut<Demo>,
    active: Res<ActiveCity>,
    country: Res<GameCountry>,
    time: Res<Time<Real>>,
    mut buildings: ResMut<PlayerBuildings>,
    mut motion: ResMut<Motion>,
    mut pokes: MessageWriter<Poke>,
    mut camera: Single<(&mut Transform, &mut FreeCameraState), With<Camera3d>>,
    mut exit: MessageWriter<AppExit>,
) {
    let demo = &mut *demo;
    let (transform, state) = &mut *camera;
    state.enabled = false;
    if !demo.ready {
        demo.ready = true;
        demo.steps = plan(&active, &country.0, &mut buildings);
    }
    if let Some(speed) = demo.speed {
        motion.speed = speed;
    }
    if demo.busy {
        return;
    }
    demo.worst = demo.worst.max(time.delta_secs() * 1000.0);
    let Some(step) = demo.steps.get(demo.next) else {
        exit.write(AppExit::Success);
        return;
    };
    if !demo.started {
        demo.started = true;
        let moved = **transform != step.view;
        demo.frames = if moved { SETTLE } else { 4 };
        **transform = step.view;
        motion.freeze = None;
        demo.wait = 0.0;
        match step.act.clone() {
            Act::Freeze(at) => motion.freeze = Some(at),
            Act::Build(building, wait) => {
                buildings.0.retain(|b| b.plot != building.plot);
                buildings.0.push(building);
                demo.wait = wait;
            }
            Act::Poke(plot, event, wait) => {
                pokes.write(Poke { plot, event });
                demo.wait = wait;
            }
            Act::Speed(speed, wait) => {
                demo.speed = Some(speed);
                demo.wait = wait;
            }
            Act::Wait(wait) => demo.wait = wait,
        }
        return;
    }
    demo.frames = demo.frames.saturating_sub(1);
    demo.wait -= time.delta_secs();
    if demo.frames > 0 || demo.wait > 0.0 {
        return;
    }
    let Some(folder) = arg("--shots") else {
        println!("{}: худший кадр {:.1} мс", step.name, demo.worst);
        demo.worst = 0.0;
        demo.next += 1;
        demo.started = false;
        return;
    };
    demo.busy = true;
    if let Err(error) = std::fs::create_dir_all(&folder) {
        error!("папка {folder}: {error}");
    }
    commands
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(format!("{folder}/{}.png", step.name)))
        .observe(|_: On<ScreenshotCaptured>, mut demo: ResMut<Demo>| {
            demo.next += 1;
            demo.started = false;
            demo.busy = false;
        });
}
