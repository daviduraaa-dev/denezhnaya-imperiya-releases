//! Движение машин без графики: маршруты города, объезд опор и припаркованных машин, очередь на
//! перекрёстках. Маршруты — как в `Traffic.lua`: магистраль и каждая третья улица, где город с обеих
//! сторон; доехала до конца — появляется в начале другого маршрута. В Roblox машины проезжали друг
//! друга и опоры насквозь, здесь — нет.
//!
//! Проезжая часть между тротуарами — 8 стадов. Посреди поперечной магистрали стоят опоры эстакады,
//! поэтому вдоль неё машины не ездят, а только пересекают её.
//!
//! Перекрёсток и узкое место у припаркованной машины — участки ([`Zone`]), куда въезжает тот, кто
//! занял их целиком. Пешеходов это тоже касается: в занятый участок они не выходят, а машина не
//! занимает участок, пока по нему идут.

use bevy::math::{Vec2, Vec2Swizzles};
use di_core::{
    City, CityId, Country,
    country::{Axis, CELL},
    random::Random,
};

use crate::city::plan::{CityPlan, Solid};

const STEP: f32 = CELL as f32;
/// Машины города стоят в масштабе 0,6; у едущих чуть меньше, иначе две не разойдутся.
pub const SCALE: f32 = 0.52;
/// От середины дороги до середины полосы: между тротуарами и на широкой магистрали за городом.
const LANE: f32 = 2.05;
const RURAL: f32 = 4.5;
/// Дальше от середины дороги объезжать справа нельзя: там люди.
const EDGE: f32 = 3.7;
/// Зазор до препятствия сбоку.
const GAP: f32 = 0.07;
/// На стольких стадах машина переходит с полосы на объезд.
const RAMP: f32 = 24.0;
/// Перекрёсток с переходами от своей середины.
const NODE: f32 = 8.5;
/// Половина ширины участка, где людям нельзя: дорога; у опоры машины задевают угол тротуара.
const ROAD: f32 = 4.6;
const ROAD_BY_PIER: f32 = 5.9;
/// Меньше четырёх клеток — не маршрут (`runs` исходной игры).
const MIN_CELLS: u32 = 4;
/// Разгон и торможение, стадов/с².
const SPEED_UP: f32 = 12.0;
const BRAKE: f32 = 24.0;
/// Дольше этого ждёт машина — люди пропускают её, с.
const PATIENCE: f32 = 2.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Один из трёх видов легковых.
    Car(u8),
    Van,
    Truck,
    Semi,
}

impl Kind {
    /// Половины длины и ширины, стады.
    pub fn half(self) -> Vec2 {
        let (length, width) = match self {
            Self::Car(_) => (7.95, 3.45),
            Self::Van => (6.3, 2.95),
            Self::Truck => (8.95, 3.35),
            Self::Semi => (14.4, 3.35),
        };
        Vec2::new(length, width) * SCALE
    }
}

/// Препятствие на дороге: место вдоль неё и края поперёк.
#[derive(Clone, Copy, Debug)]
struct Bump {
    at: f32,
    half: f32,
    low: f32,
    high: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Claim {
    /// Перекрёсток линий сетки: делят поперечные маршруты.
    Node(u32, u32),
    /// Узкое место одного маршрута: делят встречные.
    Narrow(u32),
}

/// Участок, который занимают целиком.
#[derive(Clone, Debug)]
struct Zone {
    from: f32,
    to: f32,
    claims: Vec<Claim>,
    /// Где в это время нельзя людям: от, до, половина ширины.
    shut: Vec<(f32, f32, f32)>,
}

#[derive(Clone, Debug)]
pub struct Route {
    axis: Axis,
    /// Координата середины дороги поперёк.
    line: f32,
    from: f32,
    to: f32,
    pub highway: bool,
    /// Где магистраль идёт за городом во всю ширину.
    rural: Vec<(f32, f32)>,
    bumps: Vec<Bump>,
    zones: Vec<Zone>,
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Прямоугольник сверху: середина, направление, половины длины и ширины.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    pub at: Vec2,
    pub dir: Vec2,
    pub half: Vec2,
}

impl Shape {
    /// Точка в осях машины: вдоль и вправо.
    pub fn local(&self, p: Vec2) -> Vec2 {
        let d = p - self.at;
        Vec2::new(d.dot(self.dir), d.dot(self.dir.perp()))
    }

    pub fn near(&self, p: Vec2, reach: f32) -> bool {
        let l = self.local(p);
        (l - l.clamp(-self.half, self.half)).length() < reach
    }

    pub fn overlaps(&self, other: &Self) -> bool {
        let reach = |s: &Self, axis: Vec2| {
            s.dir.dot(axis).abs() * s.half.x + s.dir.perp().dot(axis).abs() * s.half.y
        };
        let axes = [self.dir, self.dir.perp(), other.dir, other.dir.perp()];
        axes.iter().all(|&axis| {
            (other.at - self.at).dot(axis).abs() < reach(self, axis) + reach(other, axis)
        })
    }
}

/// Прямоугольник по осям города.
#[derive(Clone, Copy, Debug)]
pub struct Shut {
    low: Vec2,
    high: Vec2,
}

impl Shut {
    pub fn contains(&self, p: Vec2) -> bool {
        p.cmpge(self.low).all() && p.cmple(self.high).all()
    }
}

impl Route {
    pub fn length(&self) -> f32 {
        self.to - self.from
    }

    fn place(&self, along: f32, across: f32) -> Vec2 {
        match self.axis {
            Axis::X => Vec2::new(along, self.line + across),
            Axis::Z => Vec2::new(self.line + across, along),
        }
    }

    /// Вдоль дороги и поперёк от её середины.
    fn local(&self, p: Vec2) -> Vec2 {
        match self.axis {
            Axis::X => Vec2::new(p.x, p.y - self.line),
            Axis::Z => Vec2::new(p.y, p.x - self.line),
        }
    }

    /// Знак правой стороны: движение правостороннее, x на восток, z на юг.
    fn right(&self, dir: f32) -> f32 {
        match self.axis {
            Axis::X => dir,
            Axis::Z => -dir,
        }
    }

    /// Вправо от середины дороги для машины с серединой в `along`.
    fn lateral(&self, dir: f32, along: f32, half: Vec2) -> f32 {
        let rural = self.rural.iter().map(|&(a, b)| (along - a).min(b - along));
        let wide = smooth(rural.fold(0.0, f32::max) / 24.0);
        let base = LANE + (RURAL - LANE) * wide;
        let side = self.right(dir);
        let (mut sum, mut total) = (0.0, 0.0f32);
        for b in &self.bumps {
            let away = (along - b.at).abs() - (b.half + half.x + 1.0);
            if away >= RAMP {
                continue;
            }
            let (low, high) = if side > 0.0 {
                (b.low, b.high)
            } else {
                (-b.high, -b.low)
            };
            let (by_right, by_left) = (high + GAP + half.y, low - GAP - half.y);
            let target = if by_right <= base || by_left >= base {
                continue;
            } else if by_right <= EDGE {
                by_right
            } else {
                by_left
            };
            // небольшой сдвиг — на коротком пути
            let ramp = ((target - base).abs() * 9.0).clamp(10.0, RAMP);
            let weight = 1.0 - smooth(away / ramp);
            sum += (target - base) * weight;
            total += weight;
        }
        base + sum / total.max(1.0)
    }

    /// Машина на дороге: обе оси идут по своей линии, кузов — между ними.
    fn shape(&self, dir: f32, along: f32, half: Vec2) -> Shape {
        let axle = |shift: f32| {
            let along = along + dir * shift;
            self.place(along, self.right(dir) * self.lateral(dir, along, half))
        };
        let (front, rear) = (axle(half.x * 0.6), axle(-half.x * 0.6));
        Shape {
            at: (front + rear) / 2.0,
            dir: (front - rear).normalize(),
            half,
        }
    }

    /// То же по пути от начала маршрута.
    pub fn at(&self, dir: f32, done: f32, half: Vec2) -> Shape {
        let along = if dir > 0.0 {
            self.from + done
        } else {
            self.to - done
        };
        self.shape(dir, along, half)
    }

    /// Самая длинная машина маршрута: фуры — только по магистрали.
    fn longest(&self) -> Vec2 {
        if self.highway {
            Kind::Semi
        } else {
            Kind::Truck
        }
        .half()
    }

    /// Можно ли объехать препятствие, не задев соседние.
    fn passable(&self, bump: &Bump) -> bool {
        let reach = bump.half + self.longest().x * 2.0 + RAMP;
        let near = |b: &&Bump| (b.at - bump.at).abs() < reach * 2.0;
        let around: Vec<Shape> = self
            .bumps
            .iter()
            .filter(near)
            .map(|b| Shape {
                at: self.place(b.at, (b.low + b.high) / 2.0),
                dir: self.place(1.0, 0.0) - self.place(0.0, 0.0),
                half: Vec2::new(b.half, (b.high - b.low) / 2.0),
            })
            .collect();
        [Kind::Car(0), Kind::Van, Kind::Truck, Kind::Semi]
            .iter()
            .filter(|k| self.highway || **k != Kind::Semi)
            .flat_map(|k| [(k.half(), 1.0), (k.half(), -1.0)])
            .all(|(half, dir)| {
                (0..=(reach * 2.0) as i32).all(|i| {
                    let shape = self.shape(dir, bump.at - reach + i as f32, half);
                    !around.iter().any(|b| b.overlaps(&shape))
                })
            })
    }

    /// Участки: перекрёстки и узкие места; близкие сливаются, чтобы между ними никто не застрял.
    fn mark(&mut self, city: &City, narrow: &mut u32) {
        let line = |i: u32| i as f32 * STEP - city.half() as f32;
        let own = ((self.line + city.half() as f32) / STEP).round() as u32;
        let mut zones = Vec::new();
        for i in 1..city.size {
            let at = line(i);
            if at < self.from - NODE || at > self.to + NODE {
                continue;
            }
            let pier = self.bumps.iter().any(|b| (b.at - at).abs() < 1.0);
            let claim = match self.axis {
                Axis::X => Claim::Node(i, own),
                Axis::Z => Claim::Node(own, i),
            };
            // опору машины объезжают по краю дороги ещё до перекрёстка
            let (reach, across) = if pier {
                (1.5 + self.longest().x * 2.0 + 9.0, ROAD_BY_PIER)
            } else {
                (NODE, ROAD)
            };
            let shut = (at - reach, at + reach, across);
            zones.push(Zone {
                from: at - reach,
                to: at + reach,
                claims: vec![claim],
                shut: vec![shut],
            });
        }
        let long = self.longest().x;
        for b in &self.bumps {
            // опору обе полосы объезжают каждая со своей стороны
            if b.low + b.high == 0.0 {
                continue;
            }
            let reach = b.half + long * 2.0 + 1.0 + RAMP * 0.8;
            *narrow += 1;
            zones.push(Zone {
                from: b.at - reach,
                to: b.at + reach,
                claims: vec![Claim::Narrow(*narrow)],
                // угол фуры на объезде выходит к самому бордюру
                shut: vec![(
                    b.at - reach,
                    b.at + reach,
                    ROAD + if self.highway { 0.6 } else { 0.0 },
                )],
            });
        }
        zones.sort_by(|a, b| a.from.total_cmp(&b.from));
        let room = long * 2.0 + 3.0;
        for zone in zones {
            match self.zones.last_mut() {
                Some(last) if zone.from - last.to < room => {
                    last.to = last.to.max(zone.to);
                    last.claims.extend(zone.claims);
                    last.shut.extend(zone.shut);
                }
                _ => self.zones.push(zone),
            }
        }
    }

    fn shut(&self, zone: usize) -> impl Iterator<Item = Shut> + '_ {
        self.zones[zone].shut.iter().map(|&(from, to, across)| {
            let (a, b) = (self.place(from, -across), self.place(to, across));
            Shut {
                low: a.min(b),
                high: a.max(b),
            }
        })
    }
}

/// Препятствия у линии дороги: опоры эстакады и припаркованные машины.
fn bumps(plan: &CityPlan, catalog: &crate::city::catalog::Catalog) -> Vec<(Vec2, Vec2)> {
    let mut out = Vec::new();
    for cell in &plan.cells {
        for solid in &cell.street.solids {
            if let Solid::Box { center, size, .. } = *solid
                && size.x == 3.0
                && size.z == 3.0
                && size.y > 10.0
            {
                out.push((Vec2::new(center.x, center.z), Vec2::splat(1.5)));
            }
        }
        for place in &cell.street.models {
            let model = catalog.model(place.model);
            if !model.file.starts_with("props/car_") {
                continue;
            }
            let half = model.footprint().1 * place.scale;
            let along_x = place.turn == 0.0;
            let half = if along_x { half } else { half.yx() };
            out.push((Vec2::new(place.at.x, place.at.z), half));
        }
    }
    out
}

/// Маршруты города (`buildRoutes`).
pub fn routes(
    country: &Country,
    catalog: &crate::city::catalog::Catalog,
    id: CityId,
    plan: &CityPlan,
) -> Vec<Route> {
    let city = country.city(id);
    let n = city.size;
    let line = |i: u32| i as f32 * STEP - plan.half;
    let paved = |col: u32, row: u32| plan.paved[(row * n + col) as usize];
    let blocks = bumps(plan, catalog);
    let (mut out, mut narrow) = (Vec::new(), 0);
    let mut add = |axis, k: u32, cells: std::ops::Range<u32>, highway: bool| {
        // улица начинается за перекрёстком, магистраль — от края города
        let trim = |i: u32| if i == 0 || i == n { 0.0 } else { NODE + 1.0 };
        let mut from = line(cells.start) + trim(cells.start);
        let end = line(cells.end) - trim(cells.end);
        let mut route = Route {
            axis,
            line: line(k),
            from,
            to: end,
            highway,
            rural: Vec::new(),
            bumps: Vec::new(),
            zones: Vec::new(),
        };
        for i in cells.filter(|_| highway) {
            let near = [(k - 1, i), (k, i)].map(|(a, i)| match axis {
                Axis::X => paved(i, a),
                Axis::Z => paved(a, i),
            });
            if near == [false; 2] {
                match route.rural.last_mut() {
                    Some(last) if last.1 == line(i) => last.1 = line(i + 1),
                    _ => route.rural.push((line(i), line(i + 1))),
                }
            }
        }
        for &(at, half) in &blocks {
            let l = route.local(at);
            let half = if axis == Axis::X { half } else { half.yx() };
            if l.y.abs() < EDGE + half.y && l.x > from - 20.0 && l.x < end + 20.0 {
                route.bumps.push(Bump {
                    at: l.x,
                    half: half.x,
                    low: l.y - half.y,
                    high: l.y + half.y,
                });
            }
        }
        route.bumps.sort_by(|a, b| a.at.total_cmp(&b.at));
        // где не объехать, маршрут прерывается
        let mut stops: Vec<f32> = route
            .bumps
            .iter()
            .filter(|b| !route.passable(b))
            .map(|b| b.at)
            .collect();
        stops.push(f32::MAX);
        for stop in stops {
            let reach = 26.0;
            let to = (stop - reach).min(end);
            if to - from >= STEP * MIN_CELLS as f32 - 2.0 * (NODE + 1.0) {
                let mut part = Route {
                    from,
                    to,
                    ..route.clone()
                };
                part.mark(city, &mut narrow);
                out.push(part);
            }
            from = stop + reach;
        }
    };
    let highways = country.highways(id);
    for run in &highways.runs {
        let pier = blocks.iter().any(|(_, half)| *half == Vec2::splat(1.5));
        if run.cells.len() >= MIN_CELLS as usize && !(run.axis == Axis::X && pier) {
            add(run.axis, city.mid(), run.cells.clone(), true);
        }
    }
    for k in (1..n).step_by(3).filter(|&k| k != city.mid()) {
        for axis in [Axis::X, Axis::Z] {
            let street = |i: u32| match axis {
                Axis::X => paved(i, k - 1) && paved(i, k),
                Axis::Z => paved(k - 1, i) && paved(k, i),
            };
            let mut start = None;
            for i in 0..=n {
                if i < n && street(i) {
                    start.get_or_insert(i);
                } else if let Some(first) = start.take().filter(|&s| i - s >= MIN_CELLS) {
                    add(axis, k, first..i, false);
                }
            }
        }
    }
    out
}

#[derive(Clone, Debug)]
pub struct Vehicle {
    pub id: u32,
    pub kind: Kind,
    /// Номер цвета; берётся остаток от числа цветов.
    pub paint: u8,
    /// Груз приехал: машина исчезает.
    pub leaving: bool,
    pub half: Vec2,
    /// Крейсерская скорость.
    pace: f32,
    route: usize,
    dir: f32,
    /// Пройдено от начала маршрута до середины машины.
    done: f32,
    pub speed: f32,
    /// Занятые участки маршрута.
    holds: Vec<usize>,
    /// Участок, перед которым стоит, и сколько уже.
    waits: Option<(usize, f32)>,
    /// Размер: у края маршрута машина вырастает и уменьшается.
    pub grow: f32,
    /// Ещё не выехала: начало маршрута занято.
    pub hidden: bool,
    /// Груз компании игрока.
    pub ship: Option<u32>,
}

/// Кого машины объехать не могут и поэтому ждут: люди и грузовик игрока.
#[derive(Clone, Copy, Debug)]
pub struct Blocker {
    pub at: Vec2,
    pub radius: f32,
    /// Сам стоит и пропускает машину.
    pub waits: bool,
}

pub struct Roads {
    pub routes: Vec<Route>,
    pub vehicles: Vec<Vehicle>,
    /// Куда людям сейчас нельзя выходить.
    pub shut: Vec<Shut>,
    last: u32,
    rng: Random,
}

impl Roads {
    pub fn new(routes: Vec<Route>, seed: i64) -> Self {
        Self {
            routes,
            vehicles: Vec::new(),
            shut: Vec::new(),
            last: 0,
            rng: Random::new(seed),
        }
    }

    /// Обычные машины города (`setupCity`): число — от размера города.
    pub fn fill(&mut self, size: u32) {
        if self.routes.is_empty() {
            return;
        }
        for _ in 0..(f64::from(size) * 0.6).floor().clamp(8.0, 30.0) as usize {
            let kind = match self.rng.integer(1, 7) {
                1..=4 => Kind::Car(self.rng.integer(0, 2) as u8),
                5 => Kind::Van,
                6 => Kind::Truck,
                _ => Kind::Semi,
            };
            let (low, high) = match kind {
                Kind::Car(_) => (32.0, 46.0),
                _ => (24.0, 32.0),
            };
            let pace = low + (high - low) * self.rng.number() as f32;
            self.add(kind, pace, None, true);
        }
    }

    /// Новая машина; `inside` — сразу посреди маршрута, иначе — в его начале.
    pub fn add(&mut self, kind: Kind, pace: f32, ship: Option<u32>, inside: bool) {
        if self.routes.is_empty() {
            return;
        }
        // улицы для фуры тесны, а магистрали в городке может не быть
        let kind = match kind {
            Kind::Semi if !self.routes.iter().any(|r| r.highway) => Kind::Truck,
            kind => kind,
        };
        self.last += 1;
        let mut vehicle = Vehicle {
            id: self.last,
            paint: self.rng.integer(0, 255) as u8,
            leaving: false,
            kind,
            half: kind.half(),
            pace,
            route: 0,
            dir: 1.0,
            done: 0.0,
            speed: 0.0,
            holds: Vec::new(),
            waits: None,
            grow: 0.0,
            hidden: true,
            ship,
        };
        self.start(&mut vehicle, Vec2::splat(f32::MAX));
        if inside {
            for _ in 0..20 {
                let long = self.routes[vehicle.route].length() - 2.0 * vehicle.half.x;
                vehicle.done = vehicle.half.x + self.rng.number() as f32 * long;
                if self.free(&vehicle, usize::MAX) && self.zones_at(&vehicle, 2.0).is_empty() {
                    vehicle.hidden = false;
                    vehicle.grow = 1.0;
                    vehicle.speed = pace;
                    break;
                }
                self.start(&mut vehicle, Vec2::splat(f32::MAX));
            }
        }
        if vehicle.hidden {
            vehicle.done = vehicle.half.x;
        }
        self.vehicles.push(vehicle);
    }

    /// Выбрать маршрут: фуры и грузы игрока — по магистрали. Не на глазах у камеры.
    fn start(&mut self, v: &mut Vehicle, eye: Vec2) {
        let highway = v.kind == Kind::Semi || v.ship.is_some();
        for attempt in 0..16 {
            v.route = self.rng.integer(0, self.routes.len() as i32 - 1) as usize;
            v.dir = if self.rng.number() < 0.5 { 1.0 } else { -1.0 };
            v.done = v.half.x;
            let route = &self.routes[v.route];
            let far = route.at(v.dir, v.done, v.half).at.distance(eye) > 200.0;
            if (route.highway || !highway) && (far || attempt > 10) {
                return;
            }
        }
        // у городка может не быть магистрали
        if highway && let Some(i) = self.routes.iter().position(|r| r.highway) {
            v.route = i;
        }
    }

    fn along(&self, v: &Vehicle) -> f32 {
        let route = &self.routes[v.route];
        if v.dir > 0.0 {
            route.from + v.done
        } else {
            route.to - v.done
        }
    }

    pub fn shape(&self, v: &Vehicle) -> Shape {
        self.routes[v.route].at(v.dir, v.done, v.half)
    }

    pub fn highway(&self, v: &Vehicle) -> bool {
        self.routes[v.route].highway
    }

    /// Начало и конец участка в пути машины.
    fn span(&self, v: &Vehicle, zone: usize) -> (f32, f32) {
        let route = &self.routes[v.route];
        let z = &route.zones[zone];
        if v.dir > 0.0 {
            (z.from - route.from, z.to - route.from)
        } else {
            (route.to - z.to, route.to - z.from)
        }
    }

    /// Участки, которых касается машина с запасом.
    fn zones_at(&self, v: &Vehicle, extra: f32) -> Vec<usize> {
        let reach = v.half.x + extra;
        (0..self.routes[v.route].zones.len())
            .filter(|&z| {
                let (from, to) = self.span(v, z);
                v.done + reach > from && v.done - reach < to
            })
            .collect()
    }

    /// Рядом на той же полосе никого.
    fn free(&self, v: &Vehicle, me: usize) -> bool {
        self.vehicles.iter().enumerate().all(|(i, o)| {
            i == me
                || o.hidden
                || (o.route, o.dir) != (v.route, v.dir)
                || (o.done - v.done).abs() > o.half.x + v.half.x + 5.0
        })
    }

    /// Можно ли занять участок: он не у чужих, за ним есть место, и на нём нет людей.
    fn open(&self, me: usize, zone: usize, people: &[Blocker]) -> bool {
        let v = &self.vehicles[me];
        let route = &self.routes[v.route];
        let claims = &route.zones[zone].claims;
        let taken = self.vehicles.iter().enumerate().any(|(i, o)| {
            i != me
                && o.holds.iter().any(|&h| {
                    let theirs = &self.routes[o.route].zones[h].claims;
                    claims.iter().any(|c| {
                        theirs.contains(c)
                            && match c {
                                Claim::Node(..) => o.route != v.route,
                                Claim::Narrow(_) => o.dir != v.dir,
                            }
                    })
                })
        });
        if taken {
            return false;
        }
        let end = self.span(v, zone).1;
        let jammed = self.vehicles.iter().enumerate().any(|(i, o)| {
            let rear = o.done - o.half.x;
            i != me
                && !o.hidden
                && (o.route, o.dir) == (v.route, v.dir)
                && o.done > v.done
                && o.speed < 5.0
                && rear < end + v.half.x * 2.0 + 3.0
        });
        // стоящий человек и машина не ждут друг друга вечно
        let polite = v.waits.is_some_and(|w| w.0 == zone && w.1 > PATIENCE * 2.0);
        !jammed
            && !route.shut(zone).any(|s| {
                let mut there = people.iter().filter(|p| !(polite && p.waits));
                there.any(|p| s.contains(p.at))
            })
    }

    /// Предельная скорость машины из-за всего, что впереди.
    fn limit(&self, me: usize, people: &[Blocker], close: &[Blocker]) -> (f32, Option<usize>) {
        let v = &self.vehicles[me];
        let route = &self.routes[v.route];
        let along = self.along(v);
        let front = v.done + v.half.x;
        let stop = |distance: f32| (2.0 * BRAKE * distance.max(0.0)).sqrt();
        // на объезде — медленнее
        let slope = [0.0, 6.0, 12.0].map(|d| {
            let at = |x: f32| route.lateral(v.dir, along + v.dir * x, v.half);
            (at(d + 2.0) - at(d - 2.0)).abs() / 4.0
        });
        let mut limit = v.pace / (1.0 + 5.0 * slope.iter().fold(0.0, |a, b| f32::max(a, *b)));
        for (i, o) in self.vehicles.iter().enumerate() {
            if i != me && !o.hidden && (o.route, o.dir) == (v.route, v.dir) && o.done > v.done {
                let gap = o.done - o.half.x - front - 2.5;
                limit = limit.min((o.speed * o.speed + 2.0 * BRAKE * gap.max(0.0)).sqrt());
                if gap <= 0.0 {
                    limit = limit.min(o.speed * 0.8);
                }
            }
        }
        for b in people.iter().chain(close) {
            let l = route.local(b.at);
            let ahead = (l.x - along) * v.dir - v.half.x - b.radius;
            if !(-2.0 * (v.half.x + b.radius)..45.0).contains(&ahead) {
                continue;
            }
            let lane = route.right(v.dir) * route.lateral(v.dir, l.x, v.half);
            if (l.y - lane).abs() < v.half.y + b.radius + 0.1 {
                limit = limit.min(stop(ahead - 1.5));
            }
        }
        let next = (0..route.zones.len())
            .filter(|z| !v.holds.contains(z))
            .map(|z| (self.span(v, z).0 - 1.0 - front, z))
            .filter(|(d, _)| *d > -1.5)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((distance, zone)) = next
            && distance < v.speed * v.speed / (2.0 * BRAKE) + 4.0
        {
            if self.open(me, zone, people) && self.open(me, zone, close) {
                return (limit, Some(zone));
            }
            limit = limit.min(stop(distance));
        }
        (limit, None)
    }

    /// Шаг движения. `people` — прохожие и персонаж, `truck` — грузовик игрока. На паузе машины
    /// останавливаются, но сначала освобождают перекрёстки.
    pub fn step(
        &mut self,
        dt: f32,
        paused: bool,
        people: &[Blocker],
        truck: &[Blocker],
        eye: Vec2,
    ) {
        for v in self.vehicles.iter_mut().filter(|v| v.leaving) {
            v.grow -= dt * 6.0;
        }
        self.vehicles
            .retain(|v| !v.leaving || (v.grow > 0.0 && !v.hidden));
        for i in 0..self.vehicles.len() {
            if self.vehicles[i].hidden {
                if !paused {
                    self.enter(i, people, truck);
                }
                continue;
            }
            let (mut limit, zone) = self.limit(i, people, truck);
            if paused && self.vehicles[i].holds.is_empty() && !self.pushed(i) {
                limit = 0.0;
            }
            let route_end = self.routes[self.vehicles[i].route].length();
            let waited = self.vehicles[i].waits;
            let v = &mut self.vehicles[i];
            if let Some(zone) = zone.filter(|_| !paused || !v.holds.is_empty()) {
                v.holds.push(zone);
            }
            v.speed += (limit - v.speed).clamp(-BRAKE * 1.6 * dt, SPEED_UP * dt);
            v.done += v.speed * dt;
            v.grow = (v.grow + dt * 4.0).min(1.0);
            let rear = v.done - v.half.x;
            // за концом маршрута машина уменьшается и начинает другой
            if v.done + v.half.x >= route_end {
                v.speed = v.speed.min(8.0);
                v.done = route_end - v.half.x;
                v.grow -= dt * 8.0;
                if v.grow <= 0.0 {
                    let mut v = self.vehicles[i].clone();
                    (v.hidden, v.speed, v.grow, v.waits) = (true, 0.0, 0.0, None);
                    v.holds.clear();
                    self.start(&mut v, eye);
                    self.vehicles[i] = v;
                    continue;
                }
            }
            let v = &self.vehicles[i];
            let holds: Vec<usize> = v
                .holds
                .iter()
                .copied()
                .filter(|&z| rear < self.span(v, z).1)
                .collect();
            let next = (0..self.routes[v.route].zones.len())
                .filter(|z| !holds.contains(z))
                .find(|&z| (-1.0..3.0).contains(&(self.span(v, z).0 - v.done - v.half.x)));
            let waits = next.filter(|_| v.speed < 1.0 && !paused).map(|z| {
                let before = waited.filter(|w| w.0 == z).map_or(0.0, |w| w.1);
                (z, before + dt)
            });
            let v = &mut self.vehicles[i];
            v.holds = holds;
            v.waits = waits;
        }
        self.shut.clear();
        for v in &self.vehicles {
            let waits = v.waits.filter(|w| w.1 > PATIENCE).map(|w| w.0);
            for zone in v.holds.iter().copied().chain(waits) {
                self.shut.extend(self.routes[v.route].shut(zone));
            }
        }
    }

    /// Сзади машина на перекрёстке: ей нужно место, чтобы его освободить.
    fn pushed(&self, me: usize) -> bool {
        let v = &self.vehicles[me];
        self.vehicles.iter().any(|o| {
            (o.route, o.dir) == (v.route, v.dir)
                && !o.holds.is_empty()
                && (0.0..50.0).contains(&(v.done - o.done))
        })
    }

    /// Выехать в начало маршрута, когда там свободно.
    fn enter(&mut self, i: usize, people: &[Blocker], truck: &[Blocker]) {
        let v = &self.vehicles[i];
        let shape = self.shape(v);
        let blocked = |b: &Blocker| shape.near(b.at, b.radius + 6.0);
        if !self.free(v, i) || people.iter().chain(truck).any(blocked) {
            return;
        }
        let zones = self.zones_at(v, 1.5);
        let open = |&z: &usize| self.open(i, z, people) && self.open(i, z, truck);
        if !zones.iter().all(open) {
            return;
        }
        let v = &mut self.vehicles[i];
        (v.hidden, v.holds) = (false, zones);
    }
}
