//! Люди города (`client/Crowd.lua`): прохожие на тротуарах, работники у зданий и люди в комнатах игрока.
//! Это только показ: экономика о них не знает. Рисует людей `di_game::people`, здесь — кто где и что делает.
//!
//! Людям идёт настоящее время, а не игровое: на скорости ×8 они не бегают. На паузе прохожие гуляют, а
//! работники отдыхают. Когда камера высоко (карта, облёт), людей нет.

mod demo;
pub mod nav;
pub mod rooms;
mod street;
mod work;

use std::collections::HashMap;

use bevy::{
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};
use di_core::{Zone, clock::Speed, country::Decor, random::Random};
use di_game::{
    lobby::Quality,
    people::{
        body::{BodyPlugin, People, Reach},
        pack::{Age, Citizens},
    },
};
use std::sync::Arc;

use crate::traffic::TrafficSystems;
use crate::{
    city::{
        GameCountry, arg, assets_folder,
        chunk::Overrides,
        simulation::Current,
        stream::{ActiveCity, CityStage},
    },
    person::{
        PersonSystems,
        collide::{Terrain, cell_shape},
    },
};
use nav::{Block, Flat, Ground};

/// Выше этого над городом людей не видно (`Crowd.lua`: 260).
const HIGH: f32 = 260.0;
/// Самый долгий шаг расчёта: после подвисания люди не прыгают.
const LONG: f32 = 0.1;

pub struct CrowdPlugin;

impl Plugin for CrowdPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(BodyPlugin {
            assets: assets_folder(),
        });
        if !app.world().contains_resource::<People>() {
            return;
        }
        let crowd = Crowd::new(&app.world().resource::<People>().citizens);
        app.insert_resource(crowd)
            .init_resource::<work::Sites>()
            .init_resource::<rooms::Hall>()
            .init_resource::<rooms::Showcase>()
            .add_plugins(demo::DemoPlugin)
            .add_systems(OnEnter(CityStage::Loading), forget)
            .add_systems(
                Update,
                (
                    survey,
                    (street::populate, work::sites, rooms::settle),
                    (street::walk, work::work, rooms::live),
                )
                    .chain()
                    .after(PersonSystems)
                    .after(TrafficSystems)
                    .run_if(in_state(CityStage::Ready))
                    .run_if(resource_exists::<ActiveCity>),
            );
    }
}

/// Общее для всех людей города.
#[derive(Resource)]
struct Crowd {
    ground: Ground,
    terrain: Arc<Terrain>,
    tasks: HashMap<usize, Task<Block>>,
    overrides: Arc<Overrides>,
    /// Люди по занятиям: номера в файле горожан.
    jobs: HashMap<String, Vec<usize>>,
    ages: Vec<Age>,
    rng: Random,
    /// Прохожих одновременно; из ключа `--people` или по качеству графики.
    want: usize,
    forced: Option<usize>,
    /// Камера над землёй и куда смотрит.
    eye: Vec3,
    look: Vec2,
    /// Люди видны: камера не слишком высоко.
    awake: bool,
    paused: bool,
    /// До следующего обхода окрестностей, с.
    wait: f32,
}

/// Докуда ходят прохожие и сколько их: дальше люди — точки в несколько пикселей.
fn limits(quality: Quality) -> (usize, Reach) {
    let (want, near, view) = match quality {
        Quality::High => (300, [70.0, 170.0], 450.0),
        Quality::Medium => (200, [50.0, 130.0], 360.0),
        Quality::Low => (110, [30.0, 90.0], 280.0),
        Quality::Minimal => (50, [0.0, 60.0], 200.0),
    };
    (want, Reach { near, view })
}

impl Crowd {
    fn new(citizens: &Citizens) -> Self {
        let mut jobs: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, entry) in citizens.entries.iter().enumerate() {
            jobs.entry(entry.job.clone()).or_default().push(i);
        }
        Self {
            ground: Ground::default(),
            terrain: Arc::default(),
            tasks: HashMap::new(),
            overrides: Arc::default(),
            jobs,
            ages: citizens.entries.iter().map(|e| e.age).collect(),
            rng: Random::new(7),
            want: 0,
            forced: arg("--people").and_then(|n| n.parse().ok()),
            eye: Vec3::ZERO,
            look: Vec2::Y,
            awake: false,
            paused: false,
            wait: 0.0,
        }
    }

    fn chance(&mut self) -> f32 {
        self.rng.number() as f32
    }

    fn between(&mut self, min: f32, max: f32) -> f32 {
        min + (max - min) * self.chance()
    }

    /// Человек с таким занятием: `street` или ключ отдела.
    fn someone(&mut self, job: &str) -> usize {
        let count = self.jobs.get(job).map_or(0, Vec::len);
        if count == 0 {
            return 0;
        }
        let i = self.rng.integer(0, count as i32 - 1) as usize;
        self.jobs[job][i]
    }

    /// Прохожий: чаще просто горожанин, иногда работник по дороге на смену.
    fn passer(&mut self) -> usize {
        if self.chance() < 0.88 {
            self.someone("street")
        } else {
            self.rng.integer(0, self.ages.len() as i32 - 1) as usize
        }
    }
}

fn forget(
    mut people: ResMut<People>,
    mut crowd: ResMut<Crowd>,
    mut sites: ResMut<work::Sites>,
    mut hall: ResMut<rooms::Hall>,
) {
    // сущности уходят вместе с корнем города
    people.clear();
    let old = std::mem::replace(&mut *crowd, Crowd::new(&people.citizens));
    let old = (old, std::mem::take(&mut *sites));
    // десятки мегабайт троп: освобождать их в кадре — 30–50 мс
    AsyncComputeTaskPool::get()
        .spawn(async move { drop(old) })
        .detach();
    *hall = default();
}

/// Держать готовыми кварталы вокруг камеры.
fn survey(
    mut crowd: ResMut<Crowd>,
    mut people: ResMut<People>,
    active: Res<ActiveCity>,
    country: Res<GameCountry>,
    current: Res<Current>,
    camera: Single<&GlobalTransform, With<Camera3d>>,
    time: Res<Time<Real>>,
) {
    let Some(plan) = active.plan.clone() else {
        return;
    };
    let crowd = &mut *crowd;
    crowd.eye = camera.translation();
    crowd.look = camera.forward().as_vec3().xz2();
    crowd.awake = crowd.eye.y < HIGH && crowd.forced != Some(0);
    crowd.paused = current
        .0
        .as_ref()
        .is_some_and(|s| s.pace.effective == Speed::Paused);
    let (want, reach) = limits(active.quality());
    crowd.want = crowd.forced.unwrap_or(want);
    let reach = if crowd.awake {
        reach
    } else {
        Reach { view: 0.0, ..reach }
    };
    if people.reach != reach {
        people.reach = reach;
    }
    if crowd.ground.size == 0 {
        crowd.ground.size = plan.size as usize;
        crowd.ground.half = plan.half;
        crowd.terrain = Arc::new(Terrain::of(&plan));
    }
    // изменилась застройка — тропы этих клеток прокладываются заново
    if !Arc::ptr_eq(&crowd.overrides, &active.overrides) {
        let old = std::mem::replace(&mut crowd.overrides, active.overrides.clone());
        let new = &active.overrides;
        for cell in old.keys().chain(new.keys()) {
            if old.get(cell) != new.get(cell) {
                crowd.ground.blocks.remove(cell);
                crowd.tasks.remove(cell);
            }
        }
    }
    let blocks = &mut crowd.ground.blocks;
    crowd.tasks.retain(|&cell, task| match check_ready(task) {
        Some(block) => {
            blocks.insert(cell, Arc::new(block));
            false
        }
        None => true,
    });
    crowd.wait -= time.delta_secs();
    if crowd.wait > 0.0 || !crowd.awake {
        return;
    }
    crowd.wait = 0.25;
    let eye = crowd.eye.xz2();
    let view = reach.view;
    let far = |cell: usize| nav::center(&plan, cell).distance(eye);
    crowd
        .ground
        .blocks
        .retain(|&cell, _| far(cell) < view + 200.0);
    let plots = country.0.plots(active.id);
    let mut wanted: Vec<(f32, usize)> = (0..plan.cells.len())
        .map(|cell| (far(cell), cell))
        .filter(|&(d, cell)| d < view + 60.0 && (plan.paved[cell] || d < work::NEAR))
        .filter(|(_, cell)| {
            !crowd.ground.blocks.contains_key(cell) && !crowd.tasks.contains_key(cell)
        })
        .collect();
    wanted.sort_by(|a, b| a.0.total_cmp(&b.0));
    // задача — несколько миллисекунд: столько не занимает все потоки сразу
    let room = 24usize.saturating_sub(crowd.tasks.len());
    for (_, cell) in wanted.into_iter().take(room) {
        let plot = &plots[cell];
        let home = matches!(
            plot.decor,
            Some(Decor::Tower | Decor::Midrise | Decor::Houses)
        );
        let house = plot.firm.is_some() || home || active.overrides.contains_key(&cell);
        let (plan, library) = (plan.clone(), active.library.clone());
        let (terrain, overrides) = (crowd.terrain.clone(), active.overrides.clone());
        let task = AsyncComputeTaskPool::get().spawn(async move {
            let own = overrides.get(&cell);
            let lot = own.unwrap_or(&plan.cells[cell].lot);
            let shape = cell_shape(&plan, &library, cell, lot);
            Block::new(&plan, &terrain, &shape, cell, house)
        });
        crowd.tasks.insert(cell, task);
    }
}

/// В центре людно, в промзоне пусто.
fn busy(zone: Zone) -> f32 {
    match zone {
        Zone::Center => 1.0,
        Zone::Residential => 0.55,
        _ => 0.35,
    }
}
