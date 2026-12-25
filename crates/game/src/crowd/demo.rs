//! Проверка людей запуском: `--demo-crowd` в городе `--city N` снимает улицу, прохожего крупно (шесть
//! кадров подряд — видно, что ступни не скользят) и работников у зданий. Снимки — в `--shots`.
//! `--people N` — столько прохожих вместо обычного; `0` — улицы пусты, для сравнения скорости.

use bevy::{camera_controller::free_camera::FreeCameraState, prelude::*};
use di_game::people::{body::Body, pack::Move};

use super::{
    nav::{Flat, cell_middle},
    street::Passer,
    work::Worker,
};
use crate::{
    city::{
        plan::CityPlan,
        stream::{ActiveCity, CityStage},
    },
    map::{MapView, demo::shot},
};

/// Подождать, пока улицы заполнятся, с.
const SETTLE: f32 = 6.0;
/// Между кадрами подряд, с.
const STEP: f32 = 0.12;
const ROW: usize = 6;

pub(super) struct DemoPlugin;

impl Plugin for DemoPlugin {
    fn build(&self, app: &mut App) {
        if std::env::args().any(|a| a == "--demo-crowd") {
            app.add_systems(
                Update,
                show.after(crate::map::MapSystems)
                    .run_if(in_state(CityStage::Ready)),
            );
        }
    }
}

/// От квартала к ближайшей улице.
fn outward(plan: &CityPlan, at: Vec3) -> Vec3 {
    let out = at.xz2() - cell_middle(plan, at.xz2());
    if out.x.abs() > out.y.abs() {
        Vec3::X * out.x.signum()
    } else {
        Vec3::Z * out.y.signum()
    }
}

#[derive(Default)]
struct Show {
    since: f32,
    step: usize,
    /// За кем следит камера и откуда.
    hero: Option<(Entity, Vec3)>,
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn show(
    mut commands: Commands,
    active: Res<ActiveCity>,
    time: Res<Time<Real>>,
    mut map: ResMut<MapView>,
    mut camera: Single<(&mut Transform, &mut FreeCameraState), With<Camera3d>>,
    passers: Query<(Entity, &Transform, &Body), (With<Passer>, Without<Camera3d>)>,
    workers: Query<(Entity, &Transform), (With<Worker>, Without<Camera3d>)>,
    mut show: Local<Show>,
) {
    let Some(plan) = &active.plan else { return };
    let (view, state) = &mut *camera;
    state.enabled = false;
    map.active = false;
    show.since += time.delta_secs();
    let start = plan.start;
    let street = |from: Vec3, to: Vec3| {
        Transform::from_translation(start + from).looking_at(start + to, Vec3::Y)
    };
    let first = ROW + 4;
    match show.step {
        // перекрёсток с угла и вдоль тротуара
        0 | 1 => {
            **view = if show.step == 0 {
                street(Vec3::new(2.0, 9.0, 4.0), Vec3::new(40.0, 1.0, 9.0))
            } else {
                street(Vec3::new(-26.0, 26.0, -26.0), Vec3::new(18.0, 0.0, 18.0))
            };
            let wait = if show.step == 0 { SETTLE } else { 2.0 };
            if show.since > wait {
                shot(&mut commands, &format!("street-{}", show.step + 1), false);
                show.step += 1;
                show.since = 0.0;
            }
        }
        // прохожий крупно, сбоку: камера стоит, он идёт
        n if n < 2 + ROW => {
            if show.hero.is_none() {
                let near = |t: &Transform| t.translation.distance(start);
                // идёт вдоль квартала, мимо камеры, а не на неё
                let walks = |t: &Transform, b: &Body| {
                    let out = outward(plan, t.translation);
                    b.player.kind == Move::Walk && (t.rotation * Vec3::Z).dot(out).abs() < 0.2
                };
                let hero = passers
                    .iter()
                    .filter(|(_, t, b)| walks(t, b))
                    .min_by(|a, b| near(a.1).total_cmp(&near(b.1)));
                let Some((hero, at, _)) = hero else { return };
                // с дороги, со стороны, где нет домов
                let out = outward(plan, at.translation);
                show.hero = Some((hero, at.translation + out * 7.0 + Vec3::Y * 2.6));
                show.since = 0.0;
            }
            let (hero, eye) = show.hero.expect("выбран выше");
            let Ok((_, at, _)) = passers.get(hero) else {
                show.hero = None;
                return;
            };
            // первый кадр ставит камеру: дальше она неподвижна, и видно, стоит ли ступня
            if n == 2 && show.since < 0.4 {
                let ahead = at.rotation * Vec3::Z * 1.6;
                let target = at.translation + ahead + Vec3::Y * 2.4;
                **view = Transform::from_translation(eye + ahead).looking_at(target, Vec3::Y);
                return;
            }
            if show.since > STEP {
                shot(&mut commands, &format!("walk-{}", n - 1), false);
                show.step += 1;
                show.since = 0.0;
            }
        }
        // работники: сначала найти, где они есть, потом два снимка через полсекунды
        n if n < first => {
            if n == 2 + ROW && show.since < 0.1 {
                let near = |t: &Transform| t.translation.distance(start);
                let hero = workers
                    .iter()
                    .min_by(|a, b| near(a.1).total_cmp(&near(b.1)));
                show.hero = hero.map(|(e, t)| {
                    let side = t.rotation * Vec3::new(8.0, 0.0, 1.0);
                    (e, t.translation + side + Vec3::Y * 4.5)
                });
            }
            if let Some((hero, eye)) = show.hero
                && let Ok((_, at)) = workers.get(hero)
            {
                let target = at.translation + Vec3::Y * 2.0;
                **view = Transform::from_translation(eye).looking_at(target, Vec3::Y);
            }
            if show.since > if n == 2 + ROW { 2.0 } else { 0.5 } {
                shot(
                    &mut commands,
                    &format!("work-{}", n - 1 - ROW),
                    n + 1 == first,
                );
                show.step += 1;
                show.since = 0.0;
            }
        }
        _ => {}
    }
}
