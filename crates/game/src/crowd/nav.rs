//! Где горожанин может пройти. Клетка города превращается в сетку с шагом полстада: стена, дерево,
//! фонарь, вода — закрыто. По сетке один раз прокладываются тропы вдоль четырёх тротуаров, на каждом —
//! две полосы встречного движения. Дороги переходят на углах кварталов. Считается в фоне.

use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashMap, VecDeque},
    f32::consts::{PI, TAU},
    sync::Arc,
};

use bevy::math::{Vec2, Vec3};

use crate::{
    city::plan::{CityPlan, LAND},
    person::collide::{CellShape, Surroundings, Terrain},
};

/// Шаг сетки, стады.
const FINE: f32 = 0.5;
/// Столько свободного места нужно вокруг середины тела; сетка моделей сама с запасом до стада.
const BODY: f32 = 0.65;
/// На такую высоту горожанин ступает: бордюр, плита участка, но не скамейка.
const STEP: f32 = 1.0;
const TALL: f32 = 5.6;
/// Верх тротуара.
const PAVEMENT: f32 = 0.6;
/// Полосы движения от середины клетки: внутренняя у домов, внешняя у бордюра.
const LANES: [f32; 2] = [35.2, 32.8];
/// Углы клетки по часовой стрелке, если смотреть сверху: север — вверху.
const CORNERS: [Vec2; 4] = [
    Vec2::new(-1.0, -1.0),
    Vec2::new(1.0, -1.0),
    Vec2::new(1.0, 1.0),
    Vec2::new(-1.0, 1.0),
];
/// Куда можно перейти дорогу с угла: сдвиг клетки и угол соседнего квартала.
pub const CROSSINGS: [[((i32, i32), usize); 2]; 4] = [
    [((0, -1), 3), ((-1, 0), 1)],
    [((0, -1), 2), ((1, 0), 0)],
    [((0, 1), 1), ((1, 0), 3)],
    [((0, 1), 0), ((-1, 0), 2)],
];

/// Высота опоры в каждой точке; `NAN` — не пройти.
pub struct Grid {
    corner: Vec2,
    size: (i32, i32),
    height: Vec<f32>,
}

impl Grid {
    /// `base` — высота, на которой здесь ходят.
    pub fn new(around: &Surroundings, corner: Vec2, size: Vec2, base: f32) -> Self {
        let count = (size / FINE).ceil();
        let size = (count.x as i32, count.y as i32);
        let mut height = Vec::with_capacity((size.0 * size.1) as usize);
        for z in 0..size.1 {
            for x in 0..size.0 {
                let p = corner + Vec2::new(x as f32 + 0.5, z as f32 + 0.5) * FINE;
                height.push(stand(around, p, BODY, base).unwrap_or(f32::NAN));
            }
        }
        Self {
            corner,
            size,
            height,
        }
    }

    fn index(&self, p: Vec2) -> Option<usize> {
        let l = ((p - self.corner) / FINE).floor();
        let (x, z) = (l.x as i32, l.y as i32);
        let inside = l.x >= 0.0 && l.y >= 0.0 && x < self.size.0 && z < self.size.1;
        inside.then(|| (z * self.size.0 + x) as usize)
    }

    fn center(&self, i: usize) -> Vec2 {
        let w = self.size.0 as usize;
        self.corner + (Vec2::new((i % w) as f32, (i / w) as f32) + 0.5) * FINE
    }

    /// Высота опоры, если здесь можно стоять.
    pub fn at(&self, p: Vec2) -> Option<f32> {
        self.index(p)
            .map(|i| self.height[i])
            .filter(|h| !h.is_nan())
    }

    fn point(&self, p: Vec2) -> Option<Vec3> {
        self.at(p).map(|y| Vec3::new(p.x, y, p.y))
    }

    /// Ближайшее свободное место не дальше `reach`.
    pub fn nearest(&self, p: Vec2, reach: f32) -> Option<Vec3> {
        let n = (reach / FINE) as i32;
        (-n..=n)
            .flat_map(|z| (-n..=n).map(move |x| Vec2::new(x as f32, z as f32) * FINE))
            .filter(|d| d.length() <= reach && self.at(p + *d).is_some())
            .min_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
            .and_then(|d| self.point(p + d))
    }

    /// Вся площадка свободна и ровная.
    pub fn level(&self, center: Vec2, half: Vec2) -> bool {
        let Some(y) = self.at(center) else {
            return false;
        };
        let n = (half / FINE).ceil();
        (-n.y as i32..=n.y as i32).all(|z| {
            (-n.x as i32..=n.x as i32).all(|x| {
                self.at(center + Vec2::new(x as f32, z as f32) * FINE)
                    .is_some_and(|h| (h - y).abs() < 0.3)
            })
        })
    }

    fn clear(&self, a: Vec2, b: Vec2) -> bool {
        clear(a, b, |p| self.at(p).is_some())
    }

    /// Самый дешёвый путь; `cost` — во сколько раз дороже идти через точку, `None` — туда нельзя.
    /// Углы срезаются, пока путь не дальше `stray` от найденного.
    pub fn path(
        &self,
        from: Vec3,
        to: Vec3,
        stray: f32,
        cost: impl Fn(Vec2) -> Option<f32>,
    ) -> Option<Vec<Vec3>> {
        let (from2, to2) = (from.xz2(), to.xz2());
        let (start, goal) = (self.index(from2)?, self.index(to2)?);
        let mut best: HashMap<usize, (f32, usize)> = HashMap::from([(start, (0.0, start))]);
        let mut queue = BinaryHeap::from([(Reverse(0u32), start)]);
        let rank =
            |cost: f32, i: usize| Reverse(((cost + self.center(i).distance(to2)) * 64.0) as u32);
        while let Some((Reverse(seen), i)) = queue.pop() {
            if i == goal {
                break;
            }
            let g = best[&i].0;
            if rank(g, i).0 < seen {
                continue;
            }
            let here = self.center(i);
            for (dx, dz) in [
                (1, 0),
                (-1, 0),
                (0, 1),
                (0, -1),
                (1, 1),
                (1, -1),
                (-1, 1),
                (-1, -1),
            ] {
                let d = Vec2::new(dx as f32, dz as f32) * FINE;
                let p = here + d;
                let Some(next) = self.index(p).filter(|&n| !self.height[n].is_nan()) else {
                    continue;
                };
                let Some(price) = cost(p) else { continue };
                let g = g + d.length() * price;
                if best.get(&next).is_none_or(|b| g < b.0 - 1e-4) {
                    best.insert(next, (g, i));
                    queue.push((rank(g, next), next));
                }
            }
        }
        best.get(&goal)?;
        let mut raw = vec![to2];
        let mut i = goal;
        while i != start {
            i = best[&i].1;
            raw.push(self.center(i));
        }
        raw.push(from2);
        raw.reverse();
        let mut out = vec![from];
        let mut i = 0;
        while i + 1 < raw.len() {
            let straight = |j: usize| {
                let (a, b) = (raw[i], raw[j]);
                raw[i..j].iter().all(|p| off(*p, a, b) <= stray) && self.clear(a, b)
            };
            let next = (i + 2..raw.len())
                .take_while(|&j| straight(j))
                .last()
                .unwrap_or(i + 1);
            let y = self.at(raw[next]).unwrap_or(to.y);
            out.push(Vec3::new(raw[next].x, y, raw[next].y));
            i = next;
        }
        Some(out)
    }
}

pub trait Flat {
    fn xz2(self) -> Vec2;
}

impl Flat for Vec3 {
    fn xz2(self) -> Vec2 {
        Vec2::new(self.x, self.z)
    }
}

/// Расстояние от точки до отрезка.
fn off(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let d = b - a;
    let t = (p - a).dot(d) / d.length_squared().max(1e-6);
    p.distance(a + d * t.clamp(0.0, 1.0))
}

fn clear(a: Vec2, b: Vec2, open: impl Fn(Vec2) -> bool) -> bool {
    let n = (a.distance(b) / (FINE * 0.5)).ceil().max(1.0) as i32;
    (0..=n).all(|i| open(a.lerp(b, i as f32 / n as f32)))
}

/// Высота, на которой человек радиусом `r` стоит в точке; `None` — стена, вода или обрыв.
pub fn stand(around: &Surroundings, p: Vec2, r: f32, base: f32) -> Option<f32> {
    let (land, water) = around.terrain.floor(p.x, p.y);
    let mut floor = if water { f32::MIN } else { land };
    for (bottom, top) in around.spans(p, r) {
        if top <= base + STEP {
            floor = floor.max(top);
        } else if bottom < base + TALL {
            return None;
        }
    }
    (floor > base - 1.5 && floor <= base + STEP).then_some(floor)
}

/// Тропы одного городского квартала.
pub struct Block {
    pub grid: Grid,
    /// Начала полос на углах.
    nodes: [[Option<Vec3>; 2]; 4],
    /// Тропы вдоль сторон: полоса 0 — по часовой стрелке, 1 — навстречу.
    pub sides: [[Vec<Vec3>; 2]; 4],
    /// От полосы южного тротуара до парадной двери дома.
    pub doors: [Vec<Vec3>; 2],
}

/// Угол плана клетки с меньшими x и z и её сторона.
fn frame(plan: &CityPlan, cell: usize) -> (Vec2, f32) {
    let step = plan.half * 2.0 / plan.size as f32;
    let at = Vec2::new(
        (cell % plan.size as usize) as f32,
        (cell / plan.size as usize) as f32,
    );
    (at * step - plan.half, step)
}

pub fn center(plan: &CityPlan, cell: usize) -> Vec2 {
    let (corner, step) = frame(plan, cell);
    corner + step / 2.0
}

/// Середина клетки, в которой точка.
pub fn cell_middle(plan: &CityPlan, p: Vec2) -> Vec2 {
    let step = plan.half * 2.0 / plan.size as f32;
    ((p + plan.half) / step).floor() * step - plan.half + step / 2.0
}

/// На какой высоте ходят в клетке.
pub fn base(plan: &CityPlan, cell: usize) -> f32 {
    if plan.paved[cell] { PAVEMENT } else { LAND }
}

impl Block {
    /// `house` — на участке здание, в которое ходят люди.
    pub fn new(
        plan: &CityPlan,
        terrain: &Terrain,
        shape: &CellShape,
        cell: usize,
        house: bool,
    ) -> Self {
        let (corner, step) = frame(plan, cell);
        let around = Surroundings {
            terrain,
            shapes: vec![shape],
            extra: &[],
        };
        let grid = Grid::new(&around, corner, Vec2::splat(step), base(plan, cell));
        let mut block = Self {
            grid,
            nodes: Default::default(),
            sides: Default::default(),
            doors: Default::default(),
        };
        if plan.paved[cell] {
            block.streets(corner + step / 2.0);
            if house {
                block.door(corner + step / 2.0);
            }
        }
        block
    }

    fn streets(&mut self, middle: Vec2) {
        for (corner, nodes) in CORNERS.iter().zip(&mut self.nodes) {
            for (node, lane) in nodes.iter_mut().zip(LANES) {
                *node = self.grid.nearest(middle + *corner * lane, 2.6);
            }
        }
        for side in 0..4 {
            let next = (side + 1) % 4;
            // наружу от квартала
            let out = (CORNERS[side] + CORNERS[next]) / 2.0;
            for lane in 0..2 {
                let ends = [self.nodes[side][lane], self.nodes[next][lane]];
                let [Some(a), Some(b)] = (if lane == 0 { ends } else { [ends[1], ends[0]] }) else {
                    continue;
                };
                let path = self.grid.path(a, b, 0.45, |p| {
                    let u = (p - middle).dot(out);
                    // с тротуара ни во двор, ни на дорогу
                    (31.0..37.0).contains(&u).then(|| {
                        let road = if u > 36.0 { 3.0 } else { 0.0 };
                        1.0 + (u - LANES[lane]).abs() * 0.8 + road
                    })
                });
                self.sides[side][lane] = path.unwrap_or_default();
            }
        }
    }

    /// Парадный вход: от южного тротуара прямо к стене дома.
    fn door(&mut self, middle: Vec2) {
        for x in [0.0, 3.0, -3.0, 6.0, -6.0] {
            let column = |z: f32| middle + Vec2::new(x, z);
            let mut z = 31.0;
            while z > 6.0 && self.grid.at(column(z - FINE)).is_some() {
                z -= FINE;
            }
            // стены нет — это проход или пустой двор
            let Some(door) = self.grid.point(column(z)).filter(|_| z > 6.0 && z < 30.0) else {
                continue;
            };
            for lane in 0..2 {
                let path = &self.sides[2][lane];
                self.doors[lane] = split(path, column(0.0).x)
                    .and_then(|(at, _)| self.grid.path(at, door, f32::MAX, |_| Some(1.0)))
                    .unwrap_or_default();
            }
            return;
        }
    }
}

/// Точка тропы южной стороны против двери и номер отрезка, на котором она лежит.
fn split(path: &[Vec3], x: f32) -> Option<(Vec3, usize)> {
    path.windows(2).enumerate().find_map(|(i, w)| {
        let (a, b) = (w[0], w[1]);
        let t = (x - a.x) / (b.x - a.x);
        (0.0..=1.0).contains(&t).then(|| (a.lerp(b, t), i))
    })
}

/// Где человек на улицах: квартал, угол, к которому он идёт, и полоса.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub cell: usize,
    pub corner: usize,
    pub lane: usize,
}

/// Следующий отрезок пути.
#[derive(Clone, Debug)]
pub struct Leg {
    pub points: Vec<Vec3>,
    pub place: Place,
    pub kind: LegKind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LegKind {
    Side,
    /// Через дорогу.
    Crossing,
    /// К двери: там человек исчезает.
    Door,
}

/// Кварталы вокруг камеры.
#[derive(Default)]
pub struct Ground {
    pub blocks: HashMap<usize, Arc<Block>>,
    /// Клеток по стороне города и половина города.
    pub size: usize,
    pub half: f32,
}

impl Ground {
    pub fn cell(&self, p: Vec2) -> Option<usize> {
        let step = self.half * 2.0 / self.size as f32;
        let l = ((p + self.half) / step).floor();
        let inside = |v: f32| v >= 0.0 && v < self.size as f32;
        (inside(l.x) && inside(l.y)).then(|| l.y as usize * self.size + l.x as usize)
    }

    pub fn at(&self, p: Vec2) -> Option<f32> {
        self.blocks.get(&self.cell(p)?)?.grid.at(p)
    }

    fn neighbour(&self, cell: usize, (dx, dz): (i32, i32)) -> Option<usize> {
        let size = self.size as i32;
        let (x, z) = (cell as i32 % size + dx, cell as i32 / size + dz);
        ((0..size).contains(&x) && (0..size).contains(&z)).then_some((z * size + x) as usize)
    }

    /// Куда с угла: дальше вдоль квартала, иногда через дорогу или в дом. `chance` — случайное 0..1.
    pub fn next(&self, at: Place, mut chance: impl FnMut() -> f32) -> Option<Leg> {
        // с угла через дорогу уходит примерно каждый пятый в каждую сторону
        let roll = chance();
        let pick = if roll < 0.22 {
            Some(0)
        } else if roll < 0.44 {
            Some(1)
        } else {
            None
        };
        let along = || self.along(at);
        let cross = |i: usize| self.cross(at, i);
        let leg = pick
            .and_then(cross)
            .or_else(along)
            .or_else(|| cross(0))
            .or_else(|| cross(1))?;
        let block = &self.blocks[&at.cell];
        let door = &block.doors[at.lane];
        let south = leg.kind == LegKind::Side && Self::side(at) == 2;
        if south && !door.is_empty() && chance() < 0.3 {
            let (_, i) = split(&leg.points, door[0].x)?;
            let mut points = leg.points[..=i].to_vec();
            points.extend(door);
            return Some(Leg {
                points,
                kind: LegKind::Door,
                ..leg
            });
        }
        Some(leg)
    }

    fn side(at: Place) -> usize {
        if at.lane == 0 {
            at.corner
        } else {
            (at.corner + 3) % 4
        }
    }

    pub fn along(&self, at: Place) -> Option<Leg> {
        let block = self.blocks.get(&at.cell)?;
        let points = &block.sides[Self::side(at)][at.lane];
        (!points.is_empty()).then(|| Leg {
            points: points.clone(),
            place: Place {
                corner: (at.corner + if at.lane == 0 { 1 } else { 3 }) % 4,
                ..at
            },
            kind: LegKind::Side,
        })
    }

    fn cross(&self, at: Place, option: usize) -> Option<Leg> {
        let (shift, corner) = CROSSINGS[at.corner][option];
        let cell = self.neighbour(at.cell, shift)?;
        let a = self.blocks.get(&at.cell)?.nodes[at.corner][at.lane]?;
        let b = self.blocks.get(&cell)?.nodes[corner][at.lane]?;
        clear(a.xz2(), b.xz2(), |p| self.at(p).is_some()).then(|| Leg {
            points: vec![a, b],
            place: Place { cell, corner, ..at },
            kind: LegKind::Crossing,
        })
    }

    /// Из двери дома на улицу.
    pub fn exit(&self, cell: usize, lane: usize) -> Option<Leg> {
        let block = self.blocks.get(&cell)?;
        let door = &block.doors[lane];
        let side = &block.sides[2][lane];
        let (_, i) = split(side, door.first()?.x)?;
        let mut points: Vec<Vec3> = door.iter().rev().copied().collect();
        points.extend(&side[i + 1..]);
        Some(Leg {
            points,
            place: Place {
                cell,
                corner: if lane == 0 { 3 } else { 2 },
                lane,
            },
            kind: LegKind::Side,
        })
    }
}

/// Человек на тропе. Он всегда идёт туда, куда смотрит, поэтому ступни не едут вбок: на углах путь
/// скругляется сам.
#[derive(Clone, Debug)]
pub struct Track {
    pub pos: Vec3,
    pub yaw: f32,
    from: Vec2,
    points: VecDeque<Vec3>,
    /// Сдвиг вправо от тропы: обойти встречного.
    side: f32,
}

/// На столько впереди точка, к которой человек поворачивается.
const AHEAD: f32 = 2.2;
/// Поворот, рад/с.
const TURN: f32 = 5.0;

impl Track {
    pub fn new(pos: Vec3, yaw: f32) -> Self {
        Self {
            pos,
            yaw,
            from: pos.xz2(),
            points: VecDeque::new(),
            side: 0.0,
        }
    }

    /// Встать на тропу в доле `t` её длины.
    pub fn along(points: &[Vec3], t: f32) -> Self {
        let lengths: Vec<f32> = points.windows(2).map(|w| w[0].distance(w[1])).collect();
        let mut left = lengths.iter().sum::<f32>() * t;
        let mut i = 0;
        while i + 1 < lengths.len() && left > lengths[i] {
            left -= lengths[i];
            i += 1;
        }
        let k = left / lengths[i].max(1e-3);
        let pos = points[i].lerp(points[i + 1], k.min(1.0));
        let d = points[i + 1] - points[i];
        let mut track = Self::new(pos, d.x.atan2(d.z));
        track.points.extend(&points[i + 1..]);
        track
    }

    pub fn push(&mut self, points: &[Vec3]) {
        self.points.extend(points);
    }

    pub fn dir(&self) -> Vec2 {
        Vec2::new(self.yaw.sin(), self.yaw.cos())
    }

    /// Сколько осталось до конца известного пути.
    pub fn left(&self) -> f32 {
        let mut at = self.pos.xz2();
        self.points
            .iter()
            .map(|p| {
                let d = at.distance(p.xz2());
                at = p.xz2();
                d
            })
            .sum()
    }

    /// Повернуться на месте.
    pub fn face(&mut self, yaw: f32, dt: f32) {
        let d = (yaw - self.yaw + PI).rem_euclid(TAU) - PI;
        self.yaw += d.clamp(-TURN * dt, TURN * dt);
    }

    /// Точка тропы в `left` стадах от начала отрезка и направление тропы в ней.
    fn point(&self, mut left: f32) -> (Vec2, Vec2) {
        let mut a = self.from;
        let mut course = Vec2::ZERO;
        for (i, p) in self.points.iter().enumerate() {
            let b = p.xz2();
            let length = a.distance(b);
            if length > 1e-3 {
                course = (b - a) / length;
            }
            if left <= length || i + 1 == self.points.len() {
                return (a + course * left.min(length), course);
            }
            left -= length;
            a = b;
        }
        (a, course)
    }

    /// Пройти `path` стадов; `aside` — на сколько отойти вправо. `false` — путь кончился.
    pub fn advance(
        &mut self,
        path: f32,
        aside: f32,
        dt: f32,
        ground: impl Fn(Vec2) -> Option<f32>,
    ) -> bool {
        let at = self.pos.xz2();
        // точки, мимо которых человек уже прошёл
        let along = loop {
            let Some(next) = self.points.front().map(|p| p.xz2()) else {
                return false;
            };
            let d = next - self.from;
            let length = d.length();
            let along = if length > 1e-3 {
                (at - self.from).dot(d / length)
            } else {
                0.0
            };
            let end = if self.points.len() == 1 { 0.12 } else { 0.02 };
            if along < length - end {
                break along.max(0.0);
            }
            self.from = next;
            self.points.pop_front();
        };
        self.side += (aside - self.side).clamp(-2.5 * dt, 2.5 * dt);
        let open = |p: Vec2| ground(p).is_some();
        // у препятствия смотреть ближе: иначе угол срезался бы сквозь него
        let mut target = at;
        let mut course = Vec2::ZERO;
        for ahead in [AHEAD, AHEAD * 0.5, AHEAD * 0.2] {
            (target, course) = self.point(along + ahead);
            if clear(at, target, open) {
                break;
            }
        }
        let shifted = target + Vec2::new(-course.y, course.x) * self.side;
        if self.side.abs() > 0.02 && clear(at, shifted, open) {
            target = shifted;
        }
        let to = target - at;
        let wish = to.x.atan2(to.y);
        self.face(wish, dt);
        let error = (wish - self.yaw + PI).rem_euclid(TAU) - PI;
        // на крутом повороте человек притормаживает
        let step = path * error.cos().max(0.0);
        let ways = [self.dir(), to.normalize_or_zero(), course];
        let next = ways
            .map(|d| at + d * step)
            .into_iter()
            .find(|&p| open(p) || !open(at))
            .unwrap_or(at);
        let y = ground(next).unwrap_or(self.pos.y);
        let y = self.pos.y + (y - self.pos.y).clamp(-6.0 * dt, 6.0 * dt);
        self.pos = Vec3::new(next.x, y, next.y);
        true
    }
}

#[cfg(test)]
mod tests {
    use bevy::tasks::ComputeTaskPool;
    use di_core::{CityId, Country, random::Random};

    use super::*;
    use crate::{
        city::{catalog::of_project, models::Library},
        person::collide::cell_shape,
    };

    /// Прохожие часами ходят по центру столицы и ещё двух городов и ни разу не оказываются в стене,
    /// в дереве или в воде.
    #[test]
    fn walkers_never_enter_walls_or_water() {
        let country = Country::new(ComputeTaskPool::get_or_init(Default::default));
        let catalog = Arc::new(of_project());
        let library = Library::new(catalog.clone(), &crate::city::assets_folder(), 0);
        for id in [0, 7, 120] {
            let plan = CityPlan::new(&country, &catalog, CityId(id));
            let terrain = Terrain::of(&plan);
            let mut ground = Ground {
                blocks: HashMap::new(),
                size: plan.size as usize,
                half: plan.half,
            };
            let (col, row) = {
                let c = ground.cell(plan.start.xz2()).unwrap();
                (c % ground.size, c / ground.size)
            };
            let mut shapes = HashMap::new();
            for r in row.saturating_sub(3)..(row + 3).min(ground.size) {
                for c in col.saturating_sub(3)..(col + 3).min(ground.size) {
                    let cell = r * ground.size + c;
                    let shape = cell_shape(&plan, &library, cell, &plan.cells[cell].lot);
                    let block = Block::new(&plan, &terrain, &shape, cell, true);
                    ground.blocks.insert(cell, Arc::new(block));
                    shapes.insert(cell, shape);
                }
            }
            let paved = ground.blocks.keys().filter(|&&c| plan.paved[c]).count();
            let whole = |b: &Arc<Block>| b.sides.iter().flatten().all(|p| !p.is_empty());
            let good = ground.blocks.values().filter(|b| whole(b)).count();
            let doors = ground
                .blocks
                .values()
                .filter(|b| !b.doors[0].is_empty())
                .count();
            println!(
                "{}: кварталов {paved}, обходятся кругом {good}, с дверью {doors}",
                plan.name
            );
            assert!(good * 10 >= paved * 8, "{}: {good} из {paved}", plan.name);

            let mut rng = Random::new(id as i64 + 1);
            let mut cells: Vec<usize> = ground.blocks.keys().copied().collect();
            cells.sort_unstable();
            let (mut crossed, mut entered) = (0, 0);
            for (n, &cell) in cells.iter().cycle().take(120).enumerate() {
                let mut place = Place {
                    cell,
                    corner: n % 4,
                    lane: n / 4 % 2,
                };
                let Some(first) = ground.along(place) else {
                    continue;
                };
                place = first.place;
                let mut track = Track::along(&first.points, 0.3);
                let (mut finished, dt) = (false, 1.0 / 30.0);
                for frame in 0..30 * 90 {
                    if !finished && track.left() < 4.0 {
                        let Some(leg) = ground.next(place, || rng.number() as f32) else {
                            break;
                        };
                        crossed += usize::from(leg.kind == LegKind::Crossing);
                        finished = leg.kind == LegKind::Door;
                        entered += usize::from(finished);
                        place = leg.place;
                        track.push(&leg.points);
                    }
                    let aside = if frame / 60 % 4 == 0 { 0.9 } else { 0.0 };
                    if !track.advance(6.0 * dt, aside, dt, |p| ground.at(p)) {
                        break;
                    }
                    let p = track.pos.xz2();
                    let cell = ground.cell(p).unwrap();
                    let around = Surroundings {
                        terrain: &terrain,
                        shapes: shapes.get(&cell).into_iter().collect(),
                        extra: &[],
                    };
                    assert!(
                        stand(&around, p, 0.3, PAVEMENT).is_some(),
                        "{}: человек в стене или воде: {p:?}, клетка {cell}",
                        plan.name
                    );
                }
            }
            println!("переходов {crossed}, вошли в дом {entered}");
            assert!(crossed > 20 && entered > 5);
        }
    }

    #[test]
    fn track_reaches_the_end_and_faces_where_it_goes() {
        let points = [
            Vec3::ZERO,
            Vec3::new(20.0, 0.0, 0.0),
            Vec3::new(20.0, 0.0, 20.0),
        ];
        let mut track = Track::along(&points, 0.0);
        let mut seconds = 0.0;
        while track.advance(0.1, 0.0, 1.0 / 60.0, |_| Some(0.0)) {
            seconds += 1.0 / 60.0;
            assert!(seconds < 10.0, "не дошёл: {track:?}");
        }
        assert!(track.pos.distance(points[2]) < 0.4, "{track:?}");
        assert!(track.yaw.abs() < 0.2, "смотрит на юг: {track:?}");
    }
}
