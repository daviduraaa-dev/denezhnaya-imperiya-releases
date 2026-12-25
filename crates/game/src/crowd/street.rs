//! Прохожие: выходят из домов, идут вдоль кварталов, переходят дороги на углах, останавливаются,
//! машут, заходят в двери. Дети скачут и бегают.

use std::collections::HashMap;

use bevy::prelude::*;
use di_game::people::{
    body::{Body, People},
    pack::{Age, Move},
    pose::Player,
};

use super::{
    Crowd, LONG, busy,
    nav::{self, Flat, LegKind, Place, Track},
};
use crate::{
    city::{GameCountry, stream::ActiveCity},
    traffic::{Traffic, road::Blocker},
};

/// Дальше обходить встречных незачем: этого не видно.
const POLITE: f32 = 220.0;
/// Новые прохожие не возникают на глазах ближе этого.
const NEAR: f32 = 90.0;
/// Рост от нуля до полного у двери, в секунду.
const GROW: f32 = 4.0;

/// Радиус человека для машин и на сколько вперёд он смотрит, выходя на дорогу.
pub(super) const GIRTH: f32 = 0.6;
const LOOK: f32 = 1.4;
/// Как быстро уходят с пути грузовика игрока, стадов/с.
const DODGE: f32 = 6.0;

#[derive(Component)]
pub(super) struct Passer {
    track: Track,
    place: Place,
    /// Чем кончается известный путь.
    end: LegKind,
    age: Age,
    /// Своя скорость шага.
    pace: f32,
    mode: Mode,
    /// Пропускает машину: чем шёл до этого.
    waits: Option<Move>,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Walk,
    /// Дойти до угла и остановиться.
    Stop,
    Rest(f32),
    /// Скрывается за дверью.
    Leave,
}

/// Держать нужное число прохожих вокруг камеры.
#[allow(clippy::too_many_arguments)]
pub(super) fn populate(
    mut commands: Commands,
    mut crowd: ResMut<Crowd>,
    mut people: ResMut<People>,
    active: Res<ActiveCity>,
    country: Res<GameCountry>,
    passers: Query<(Entity, &Passer)>,
    traffic: Res<Traffic>,
    mut frame: Local<u32>,
) {
    *frame += 1;
    if !crowd.awake || !frame.is_multiple_of(8) {
        return;
    }
    let Some(plan) = &active.plan else { return };
    let crowd = &mut *crowd;
    let eye = crowd.eye.xz2();
    let view = people.reach.view;
    let mut count = 0;
    for (entity, passer) in &passers {
        if passer.track.pos.xz2().distance(eye) > view + 60.0 {
            commands.entity(entity).despawn();
        } else {
            count += 1;
        }
    }
    let plots = country.0.plots(active.id);
    let near = |cell: usize| nav::center(plan, cell).distance(eye) < view;
    let mut cells: Vec<(usize, f32)> = crowd
        .ground
        .blocks
        .iter()
        .filter(|&(&cell, block)| near(cell) && block.sides.iter().flatten().any(|s| !s.is_empty()))
        .map(|(&cell, _)| (cell, busy(plots[cell].zone)))
        .collect();
    // порядок таблицы случаен, а люди от него зависеть не должны
    cells.sort_unstable_by_key(|c| c.0);
    // в городке из десяти кварталов не толпится столица; больше заданного ключом не ограничиваем
    let room = match crowd.forced {
        Some(_) => usize::MAX,
        None => (cells.iter().map(|c| c.1).sum::<f32>() * 10.0) as usize,
    };
    let want = crowd.want.min(room);
    let total: f32 = cells.iter().map(|c| c.1).sum();
    let filling = count < want / 2;
    let mut left = want.saturating_sub(count).min(if filling { 60 } else { 6 });
    for _ in 0..left * 4 {
        if left == 0 || cells.is_empty() {
            break;
        }
        let mut at = crowd.chance() * total;
        let pick = cells.iter().find(|c| {
            at -= c.1;
            at <= 0.0
        });
        let cell = pick.unwrap_or(&cells[0]).0;
        let lane = usize::from(crowd.chance() < 0.5);
        let from_door = !filling && crowd.chance() < 0.6;
        let (leg, t, grow) = if from_door {
            (crowd.ground.exit(cell, lane), 0.0, 0.0)
        } else {
            let corner = (crowd.chance() * 4.0) as usize % 4;
            let place = Place { cell, corner, lane };
            (crowd.ground.along(place), crowd.chance(), 1.0)
        };
        let Some(leg) = leg else { continue };
        let track = Track::along(&leg.points, t);
        let to = track.pos.xz2() - eye;
        let seen = to.length() < NEAR || (to.length() < view * 0.6 && to.dot(crowd.look) > 0.0);
        if !from_door && seen && !filling || traffic.closed(track.pos.xz2()) {
            continue;
        }
        let look = crowd.passer();
        let player = Player::new(Move::Walk, crowd.chance(), 1.0);
        let at =
            Transform::from_translation(track.pos).with_rotation(Quat::from_rotation_y(track.yaw));
        let Some(entity) = people.spawn(&mut commands, active.root, look, grow, player, at) else {
            break;
        };
        commands.entity(entity).insert(Passer {
            track,
            place: leg.place,
            end: leg.kind,
            age: crowd.ages[look],
            pace: crowd.between(0.9, 1.1),
            mode: Mode::Walk,
            waits: None,
        });
        left -= 1;
    }
}

/// Где и куда идёт сосед.
pub(super) struct Other {
    entity: Entity,
    at: Vec2,
    dir: Vec2,
    walks: bool,
}

const TILE: f32 = 4.0;

fn tile(p: Vec2) -> (i32, i32) {
    let t = (p / TILE).floor();
    (t.x as i32, t.y as i32)
}

pub(super) fn walk(
    mut commands: Commands,
    mut crowd: ResMut<Crowd>,
    mut passers: Query<(Entity, &mut Passer, &mut Body, &mut Transform)>,
    time: Res<Time<Real>>,
    mut traffic: ResMut<Traffic>,
    mut near: Local<HashMap<(i32, i32), Vec<Other>>>,
) {
    traffic.people.clear();
    if !crowd.awake {
        return;
    }
    let crowd = &mut *crowd;
    let dt = time.delta_secs().min(LONG);
    let eye = crowd.eye.xz2();
    near.clear();
    for (entity, p, _, _) in &passers {
        let at = p.track.pos.xz2();
        traffic.people.push(Blocker {
            at,
            radius: GIRTH,
            waits: p.waits.is_some(),
        });
        if at.distance(eye) < POLITE {
            near.entry(tile(at)).or_default().push(Other {
                entity,
                at,
                dir: p.track.dir(),
                walks: matches!(p.mode, Mode::Walk | Mode::Stop),
            });
        }
    }
    for (entity, mut passer, mut body, mut transform) in &mut passers {
        // модель ещё распаковывается
        if !body.ready() {
            continue;
        }
        let p = &mut *passer;
        let (path, over) = body.advance(dt);
        let at = p.track.pos.xz2();
        if let Some(away) = traffic.aside(at).filter(|_| p.mode != Mode::Leave) {
            let ground = &crowd.ground;
            let free = |to: Vec2| {
                let hit = traffic.truck.is_some_and(|t| t.near(to, GIRTH));
                (ground.at(to).is_some() || ground.at(at).is_none()) && !hit
            };
            // у стены — в другую сторону, перед кабиной
            let ways = [away, -away].map(|d| (d, at + d * DODGE * dt));
            if let Some((dir, to)) = ways.into_iter().find(|w| free(w.1)) {
                if let Some(gait) = p.waits.take() {
                    body.player.play(gait);
                } else if matches!(p.mode, Mode::Rest(_)) {
                    (p.mode, p.end) = (Mode::Walk, LegKind::Crossing);
                    body.player.play(Move::Walk);
                }
                p.track.pos.x = to.x;
                p.track.pos.z = to.y;
                p.track.face(dir.x.atan2(dir.y), dt * 2.0);
                transform.translation = p.track.pos;
                transform.rotation = Quat::from_rotation_y(p.track.yaw);
                continue;
            }
        }
        match p.mode {
            Mode::Walk | Mode::Stop => {
                if traffic.stops(at, at + p.track.dir() * LOOK) {
                    if p.waits.is_none() {
                        p.waits = Some(body.player.kind);
                        body.player.play(Move::Idle);
                    }
                    continue;
                }
                if let Some(gait) = p.waits.take() {
                    body.player.play(gait);
                }
                if p.mode == Mode::Walk && p.end != LegKind::Door && p.track.left() < 4.0 {
                    if p.end == LegKind::Side && crowd.chance() < 0.11 {
                        p.mode = Mode::Stop;
                    } else if let Some(leg) =
                        crowd.ground.next(p.place, || crowd.rng.number() as f32)
                    {
                        p.track.push(&leg.points);
                        p.place = leg.place;
                        p.end = leg.kind;
                        body.player
                            .play(gait(p.age, leg.kind, crowd.rng.number() as f32));
                    } else {
                        // квартал перестроили — идти некуда
                        p.mode = Mode::Leave;
                    }
                }
                let (aside, slow) = give_way(&near, entity, p);
                let rate = p.pace * slow;
                body.player.rate += (rate - body.player.rate) * (dt * 6.0).min(1.0);
                body.grow = (body.grow + GROW * dt).min(1.0);
                let ground = &crowd.ground;
                if !p.track.advance(path, aside, dt, |at| ground.at(at)) {
                    if p.end == LegKind::Door {
                        p.mode = Mode::Leave;
                    } else {
                        p.mode = Mode::Rest(crowd.between(1.5, 5.0));
                        body.player.rate = 1.0;
                        body.player.play(pastime(p.age, crowd.chance()));
                    }
                }
            }
            Mode::Rest(left) => {
                if over {
                    body.player.play(Move::Idle);
                }
                let left = left - dt;
                p.mode = Mode::Rest(left);
                // прыжок или колесо доделать до конца
                if left < 0.0 && !body.player.kind.once() {
                    p.mode = Mode::Walk;
                    p.end = LegKind::Crossing;
                    body.player.play(Move::Walk);
                }
            }
            Mode::Leave => {
                body.grow -= GROW * dt;
                if body.grow <= 0.0 {
                    commands.entity(entity).despawn();
                    continue;
                }
            }
        }
        transform.translation = p.track.pos;
        transform.rotation = Quat::from_rotation_y(p.track.yaw);
    }
}

/// Как идти: дети скачут и бегают, взрослые иногда перебегают дорогу.
fn gait(age: Age, leg: LegKind, roll: f32) -> Move {
    match age {
        _ if leg == LegKind::Door => Move::Walk,
        Age::Child if roll < 0.3 => Move::Skip,
        Age::Child if roll < 0.45 => Move::Run,
        Age::Adult if leg == LegKind::Crossing && roll < 0.2 => Move::Run,
        _ => Move::Walk,
    }
}

/// Чем заняться на остановке.
fn pastime(age: Age, roll: f32) -> Move {
    match age {
        Age::Child if roll < 0.2 => Move::Jump,
        Age::Child if roll < 0.35 => Move::Cartwheel,
        Age::Child if roll < 0.5 => Move::Dance,
        _ if roll < 0.3 => Move::Wave,
        _ => Move::Idle,
    }
}

/// На сколько отойти вправо от тропы и во сколько раз сбавить шаг из-за тех, кто впереди.
fn give_way(near: &HashMap<(i32, i32), Vec<Other>>, me: Entity, p: &Passer) -> (f32, f32) {
    let at = p.track.pos.xz2();
    let dir = p.track.dir();
    let right = Vec2::new(-dir.y, dir.x);
    let (cx, cz) = tile(at);
    let (mut aside, mut slow, mut closest) = (0.0, 1.0f32, f32::MAX);
    for x in cx - 1..=cx + 1 {
        for z in cz - 1..=cz + 1 {
            for o in near.get(&(x, z)).into_iter().flatten() {
                let to = o.at - at;
                let (ahead, side) = (to.dot(dir), to.dot(right));
                if o.entity == me || !(0.1..4.0).contains(&ahead) || side.abs() > 1.5 {
                    continue;
                }
                if o.walks && o.dir.dot(dir) > 0.3 {
                    // попутчик: идти за ним, а не сквозь него
                    if ahead < 3.2 {
                        slow = slow.min(0.5 + (ahead - 1.0).max(0.0) * 0.2);
                    }
                } else if ahead < closest {
                    closest = ahead;
                    // встречного обходят справа, стоящего — с ближней стороны
                    let left = side > if o.walks { 0.4 } else { 0.0 };
                    aside = if left { -1.3 } else { 1.3 };
                }
            }
        }
    }
    (aside, slow)
}
