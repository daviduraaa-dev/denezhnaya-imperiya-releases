//! Работники у зданий: у фирм города и у компаний игроков. Каждый отдел, который работает под открытым
//! небом, получает на свободном месте участка своё оборудование и человека при нём.

use std::{collections::HashMap, f32::consts::PI, sync::Arc};

use bevy::{
    camera::primitives::Aabb,
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};
use di_core::{Building, Product, UnitKind};
use di_game::{
    people::{
        body::{Body, People},
        pack::Move,
        pose::Player,
    },
    toon::geometry::Triangles,
};

use super::{
    Crowd, LONG,
    nav::{self, Block, Flat, Track},
    street::GIRTH,
};
use crate::{
    city::{GameCountry, simulation::Current, stream::ActiveCity, surface::CityMaterials},
    person::{
        Shapes, Walker,
        collide::{Obb, Surroundings, Terrain},
        equipment,
        shapes::Kit,
    },
    traffic::{Traffic, road::Blocker},
};

/// Ближе этого работники выходят, дальше второго — уходят (`SITE_NEAR`, `SITE_FAR`).
pub(super) const NEAR: f32 = 230.0;
const FAR: f32 = 300.0;
/// Рабочих мест у фирмы города: только показ, отделов у неё в экономике нет.
const FIRM: usize = 3;

type Unit = (UnitKind, Option<Product>);

/// Отделы, которые работают под открытым небом (`OUTDOOR`).
fn outdoor(unit: UnitKind) -> bool {
    use UnitKind::*;
    matches!(
        unit,
        Logging | Crop | Livestock | Mining | Quarrying | Purchase | Sales | Fleet
    )
}

#[derive(Resource, Default)]
pub(super) struct Sites(HashMap<usize, Site>);

struct Site {
    key: (Building, Vec<Unit>),
    /// Тропы, по которым выбраны места: перестроили участок — выбрать заново.
    block: Arc<Block>,
    task: Option<Task<Crew>>,
    root: Option<Entity>,
    /// Оборудование — препятствие для персонажа игрока.
    props: Vec<Obb>,
}

/// Готовая площадка.
struct Crew {
    meshes: [Option<(Mesh, Aabb)>; 2],
    hands: Vec<Hand>,
    props: Vec<Obb>,
}

struct Hand {
    unit: UnitKind,
    at: Vec3,
    yaw: f32,
    /// Куда отойти передохнуть.
    rest: Option<Vec3>,
}

/// Работник на своём месте.
#[derive(Component)]
pub(super) struct Worker {
    track: Track,
    at: Vec3,
    yaw: f32,
    rest: Option<Vec3>,
    doing: Doing,
}

#[derive(Clone, Copy)]
enum Doing {
    Work(f32),
    /// Идёт отдыхать (`true`) или обратно.
    Walk(bool),
    Rest(f32),
}

impl Worker {
    pub(super) fn new(at: Vec3, yaw: f32, rest: Option<Vec3>, shift: f32) -> Self {
        Self {
            track: Track::new(at, yaw),
            at,
            yaw,
            rest,
            doing: Doing::Work(shift),
        }
    }
}

/// Чьи площадки сейчас рядом с камерой: собрать новые, убрать дальние и изменившиеся.
#[allow(clippy::too_many_arguments)]
pub(super) fn sites(
    mut commands: Commands,
    mut crowd: ResMut<Crowd>,
    mut people: ResMut<People>,
    mut sites: ResMut<Sites>,
    mut shapes: ResMut<Shapes>,
    active: Res<ActiveCity>,
    country: Res<GameCountry>,
    (current, walker): (Res<Current>, Res<Walker>),
    materials: Res<CityMaterials>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut frame: Local<u32>,
) {
    let crowd = &mut *crowd;
    let mut changed = false;
    // готовая площадка — в город, по одной за кадр
    let ready = sites.0.iter_mut().find_map(|(&cell, site)| {
        let crew = site.task.as_mut().and_then(check_ready)?;
        Some((cell, crew))
    });
    if let (Some((cell, crew)), Some(plan)) = (ready, &active.plan) {
        let origin = nav::center(plan, cell);
        let origin = Vec3::new(origin.x, 0.0, origin.y);
        let root = (
            ChildOf(active.root),
            Transform::default(),
            Visibility::default(),
        );
        let root = commands.spawn(root).id();
        for (mesh, material) in crew
            .meshes
            .into_iter()
            .zip([&materials.opaque, &materials.clear])
        {
            if let Some((mesh, aabb)) = mesh {
                commands.spawn((
                    ChildOf(root),
                    Mesh3d(meshes.add(mesh)),
                    MeshMaterial3d(material.clone()),
                    aabb,
                    Transform::from_translation(origin),
                ));
            }
        }
        for hand in crew.hands {
            let shift = crowd.between(6.0, 20.0);
            let look = crowd.someone(hand.unit.key());
            hire(&mut commands, &mut people, crowd, root, look, hand, shift);
        }
        let site = sites.0.get_mut(&cell).expect("найдена выше");
        site.task = None;
        site.root = Some(root);
        site.props = crew.props;
        changed = true;
    }

    *frame += 1;
    if frame.is_multiple_of(16) {
        let eye = crowd.eye.xz2();
        let wanted = if crowd.awake {
            wanted(crowd, &active, &country, &current, &walker)
        } else {
            HashMap::new()
        };
        let plan = active.plan.as_ref();
        sites.0.retain(|&cell, site| {
            let near = plan.is_some_and(|p| nav::center(p, cell).distance(eye) < FAR);
            let same = wanted.get(&cell).is_some_and(|key| *key == site.key)
                && crowd
                    .ground
                    .blocks
                    .get(&cell)
                    .is_some_and(|b| Arc::ptr_eq(b, &site.block));
            if near && same {
                return true;
            }
            if let Some(root) = site.root {
                commands.entity(root).despawn();
            }
            changed = true;
            false
        });
        for (cell, key) in wanted {
            let (Some(plan), Some(block)) = (plan, crowd.ground.blocks.get(&cell)) else {
                continue;
            };
            let middle = nav::center(plan, cell);
            if sites.0.contains_key(&cell) || middle.distance(eye) > NEAR {
                continue;
            }
            let (own, units, paved) = (block.clone(), key.clone(), plan.paved[cell]);
            let task = AsyncComputeTaskPool::get()
                .spawn(async move { crew(&own, middle, units.0, &units.1, paved) });
            let site = Site {
                key,
                block: block.clone(),
                task: Some(task),
                root: None,
                props: Vec::new(),
            };
            sites.0.insert(cell, site);
        }
    }
    if changed {
        shapes.props = sites.0.values().flat_map(|s| &s.props).copied().collect();
    }
}

fn hire(
    commands: &mut Commands,
    people: &mut People,
    crowd: &mut Crowd,
    root: Entity,
    look: usize,
    hand: Hand,
    shift: f32,
) {
    let player = Player::new(Move::Work, crowd.chance(), crowd.between(0.92, 1.08));
    let at = Transform::from_translation(hand.at).with_rotation(Quat::from_rotation_y(hand.yaw));
    if let Some(entity) = people.spawn(commands, root, look, 1.0, player, at) {
        let worker = Worker::new(hand.at, hand.yaw, hand.rest, shift);
        commands.entity(entity).insert(worker);
    }
}

/// Здания рядом с камерой и отделы под открытым небом в них.
fn wanted(
    crowd: &Crowd,
    active: &ActiveCity,
    country: &GameCountry,
    current: &Current,
    walker: &Walker,
) -> HashMap<usize, (Building, Vec<Unit>)> {
    let mut out = HashMap::new();
    let Some(plan) = &active.plan else { return out };
    let country = &country.0;
    let eye = crowd.eye.xz2();
    let plots = country.plots(active.id);
    let first = country.city(active.id).first_plot.index();
    for &cell in crowd.ground.blocks.keys() {
        if nav::center(plan, cell).distance(eye) > FAR || crowd.overrides.contains_key(&cell) {
            continue;
        }
        let Some(firm) = plots[cell].firm else {
            continue;
        };
        let firm = country.firm(firm);
        let units = firm.kind.def().units.iter().filter(|u| outdoor(**u));
        let units = units.take(FIRM).map(|&unit| {
            let known = unit.def().products;
            let own = firm.offers.iter().map(|o| o.product);
            let product = own
                .clone()
                .find(|p| known.is_none_or(|list| list.contains(p)));
            (
                unit,
                product.or(known.and_then(|list| list.first().copied())),
            )
        });
        out.insert(cell, (firm.kind, units.collect()));
    }
    let inside = walker.inside.map(|i| i.plot);
    let companies = current.0.iter().flat_map(|s| &s.game.world.companies);
    for b in companies.flat_map(|c| &c.buildings) {
        // пока игрок внутри, на месте дома стоит комната
        if b.stored || country.city_of(b.plot) != Some(active.id) || inside == Some(b.plot) {
            continue;
        }
        let units: Vec<Unit> = b
            .units()
            .filter(|(_, u)| outdoor(u.kind))
            .map(|(_, u)| (u.kind, u.product))
            .collect();
        if !units.is_empty() {
            out.insert(b.plot.index() - first, (b.kind, units));
        }
    }
    out.retain(|_, (_, units)| !units.is_empty());
    out
}

/// Разместить отделы на участке.
fn crew(block: &Block, middle: Vec2, building: Building, units: &[Unit], paved: bool) -> Crew {
    // оборудование вместе с человеком перед ним
    const HALF: Vec2 = Vec2::new(5.2, 4.6);
    let grid = &block.grid;
    let mut spots = Vec::new();
    for z in -17..=17 {
        for x in -17..=17 {
            let at = Vec2::new(x as f32, z as f32) * 1.5;
            // проход от двери к улице остаётся
            let doorway = paved && at.x.abs() < HALF.x + 2.5 && at.y > 0.0;
            if !doorway && grid.level(middle + at, HALF) {
                spots.push(at);
            }
        }
    }
    // ближе к улице, потом — к середине
    let price = |at: &Vec2| -at.y + at.x.abs() * 0.2;
    spots.sort_by(|a, b| price(a).total_cmp(&price(b)));
    let (mut opaque, mut clear) = (Triangles::default(), Triangles::default());
    let (mut hands, mut props) = (Vec::new(), Vec::new());
    let mut used: Vec<Vec2> = Vec::new();
    let free = |used: &[Vec2], at: Vec2, gap: Vec2| {
        used.iter()
            .all(|u| (u.x - at.x).abs() > gap.x || (u.y - at.y).abs() > gap.y)
    };
    for &(unit, product) in units {
        let spot = spots.iter().copied().find(|&s| free(&used, s, HALF * 2.0));
        if let Some(spot) = spot {
            used.push(spot);
            let mut kit = Kit::default();
            // оборудование встаёт в начало координат: пульт от него в 3,6 стада
            equipment::build(&mut kit, unit, product, building, Vec3::new(0.0, 0.0, 3.6));
            let parts: Vec<Obb> = kit.parts.iter().map(|p| p.obb()).collect();
            let height = grid.at(middle + spot).unwrap_or(0.0);
            // середина оборудования — чуть дальше от улицы, чем середина площадки
            let base = Vec3::new(spot.x, height, spot.y - 1.0);
            let whole = Vec3::new(middle.x, 0.0, middle.y) + base;
            let (a, b) = kit.triangles(base);
            opaque.append(a);
            clear.append(b);
            props.extend(kit.colliders().into_iter().map(|mut c| {
                c.center += whole;
                c
            }));
            let (at, yaw) = beside(&parts).unwrap_or((Vec2::new(0.0, 4.0), PI));
            let at = whole + Vec3::new(at.x, 0.0, at.y);
            let rest = [(3.0, 4.0), (-3.0, 4.0), (0.0, 4.5)]
                .map(|(x, z)| at + Vec3::new(x, 0.0, z))
                .into_iter()
                .find(|p| grid.at(p.xz2()).is_some_and(|y| (y - at.y).abs() < 0.4));
            hands.push(Hand {
                unit,
                at,
                yaw,
                rest,
            });
            continue;
        }
        // тесно: человек работает у стены без оборудования
        let wall = (-18..=18)
            .flat_map(|z| (-18..=18).map(move |x| Vec2::new(x as f32, z as f32) * 1.5))
            .filter(|p| !paved || p.x.abs() > 4.0 || p.y < 0.0)
            .filter(|&p| free(&used, p, Vec2::splat(4.0)))
            .filter(|p| grid.level(middle + *p, Vec2::splat(1.5)))
            .min_by(|a, b| price(a).total_cmp(&price(b)));
        if let Some(spot) = wall {
            used.push(spot);
            let y = grid.at(middle + spot).unwrap_or(0.0);
            hands.push(Hand {
                unit,
                at: Vec3::new(middle.x + spot.x, y, middle.y + spot.y),
                yaw: (-spot.x).atan2(-spot.y),
                rest: None,
            });
        }
    }
    Crew {
        meshes: [opaque.into_mesh(), clear.into_mesh()],
        hands,
        props,
    }
}

/// Место работника при оборудовании, которое стоит в начале координат: рядом, но не внутри деталей.
/// Возвращает точку и поворот к оборудованию.
pub(super) fn beside(parts: &[Obb]) -> Option<(Vec2, f32)> {
    let terrain = Terrain::default();
    let around = Surroundings {
        terrain: &terrain,
        shapes: Vec::new(),
        extra: parts,
    };
    // пола у деталей нет: проверяем только, что ничего не задето
    let free = |p: Vec2| {
        around
            .spans(p, 0.8)
            .iter()
            .all(|&(bottom, top)| top < 0.3 || bottom > 5.4)
    };
    // спереди и поближе
    let price = |p: &Vec2| p.length() + if p.y < 1.0 { 3.0 } else { 0.0 };
    (-5..=8)
        .flat_map(|z| (-10..=10).map(move |x| Vec2::new(x as f32, z as f32) * 0.6))
        .filter(|p| p.length() > 1.7 && free(*p))
        .min_by(|a, b| price(a).total_cmp(&price(b)))
        .map(|p| (p, (-p.x * 0.6).atan2(-p.y)))
}

/// Смена: поработать, отойти передохнуть, вернуться. На паузе игры все отдыхают.
pub(super) fn work(
    mut crowd: ResMut<Crowd>,
    mut workers: Query<(&mut Worker, &mut Body, &mut Transform)>,
    time: Res<Time<Real>>,
    mut traffic: ResMut<Traffic>,
) {
    traffic.workers.clear();
    if !crowd.awake {
        return;
    }
    let dt = time.delta_secs().min(LONG);
    for (mut worker, mut body, mut transform) in &mut workers {
        if !body.ready() {
            continue;
        }
        let w = &mut *worker;
        traffic.workers.push(Blocker {
            at: w.track.pos.xz2(),
            radius: GIRTH,
            waits: false,
        });
        let (path, over) = body.advance(dt);
        match w.doing {
            Doing::Work(left) => {
                w.track.face(w.yaw, dt);
                body.player
                    .play(if crowd.paused { Move::Idle } else { Move::Work });
                w.doing = Doing::Work(left - dt);
                if left < 0.0 && !crowd.paused {
                    if let Some(rest) = w.rest.filter(|_| crowd.chance() < 0.5) {
                        w.track.push(&[rest]);
                        w.doing = Doing::Walk(true);
                        body.player.play(Move::Walk);
                    } else {
                        w.doing = Doing::Rest(crowd.between(2.0, 4.0));
                        body.player.play(Move::Idle);
                    }
                }
            }
            Doing::Walk(out) => {
                if !w.track.advance(path, 0.0, dt, |_| Some(w.at.y)) {
                    if out {
                        w.doing = Doing::Rest(crowd.between(2.0, 6.0));
                        let wave = crowd.chance() < 0.3;
                        body.player.play(if wave { Move::Wave } else { Move::Idle });
                    } else {
                        w.doing = Doing::Work(crowd.between(10.0, 25.0));
                    }
                }
            }
            Doing::Rest(left) => {
                if over {
                    body.player.play(Move::Idle);
                }
                w.doing = Doing::Rest(left - dt);
                if left < 0.0 && !body.player.kind.once() && !crowd.paused {
                    if w.track.pos.xz2().distance(w.at.xz2()) > 0.5 {
                        w.track.push(&[w.at]);
                        w.doing = Doing::Walk(false);
                        body.player.play(Move::Walk);
                    } else {
                        w.doing = Doing::Work(crowd.between(10.0, 25.0));
                    }
                }
            }
        }
        transform.translation = w.track.pos;
        transform.rotation = Quat::from_rotation_y(w.track.yaw);
    }
}
