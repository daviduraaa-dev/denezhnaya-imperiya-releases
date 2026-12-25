//! Суставы моделей: что в модели двигается и вокруг чего. Описание движений — в `motion.wesl`.
//!
//! Модель делится на связные куски одного цвета. Правила ниже узнают в них дым, деревья, баки, машины,
//! глаза и прочее по цвету, форме и месту и выдают каждому сустав. Всё, чему сустава не нашлось, двигается
//! вместе с телом модели. Так новый вид, собранный из знакомых частей, оживает без ручной разметки.

use std::{collections::HashMap, f32::consts::TAU};

use bevy::math::{Vec2, Vec3, Vec4};

use super::{
    catalog::{Catalog, Model, Paint, Rgb},
    models::Part,
    surface::Surface,
};

/// Суставов на модель: столько места у каждой в общей таблице.
pub const MAX_JOINTS: usize = 128;

/// Движение всего тела; порядок — номера в шейдере.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Body {
    #[default]
    Still,
    House,
    Shop,
    Tower,
    Works,
    Toy,
    Jelly,
    Car,
    Prop,
    Deco,
}

/// Движение сустава; порядок — номера в шейдере.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Still,
    Spin,
    Swing,
    Bend,
    Flag,
    Puff,
    Blink,
    Bob,
    Jiggle,
    Flame,
    Lid,
    Pupil,
    Lash,
    Travel,
    Critter,
    Coin,
    Door,
    Wheel,
    Field,
    Car,
}

mod flag {
    /// Стоит на земле рядом с телом и с ним не двигается.
    pub const NO_BODY: u8 = 1;
    /// Ось считается от верхнего куска здания.
    pub const TOP: u8 = 2;
    /// Идёт по рабочим часам: быстрее с игрой и стоит на паузе.
    pub const WORK: u8 = 4;
    /// Ось считается от повтора среднего куска.
    pub const MID: u8 = 8;
}

/// Сустав: `a`, `b` и `c` каждый вид движения понимает по-своему, см. `joint()` в `motion.wesl`.
#[derive(Clone, Copy, Debug, Default)]
pub struct Joint {
    pub kind: Kind,
    pub parent: u8,
    flags: u8,
    phase: f32,
    pivot: Vec3,
    a: f32,
    axis: Vec3,
    b: f32,
    c: Vec4,
}

impl Joint {
    fn new(kind: Kind, pivot: Vec3) -> Self {
        Self {
            kind,
            pivot,
            ..Self::default()
        }
    }

    /// Четыре строки таблицы шейдера.
    pub fn pack(&self) -> [Vec4; 4] {
        [
            Vec4::new(
                f32::from(self.kind as u8),
                f32::from(self.parent),
                f32::from(self.flags),
                self.phase,
            ),
            self.pivot.extend(self.a),
            self.axis.extend(self.b),
            self.c,
        ]
    }

    fn parent(self, parent: u8) -> Self {
        Self { parent, ..self }
    }

    fn phase(self, phase: f32) -> Self {
        Self { phase, ..self }
    }

    fn with(self, flags: u8) -> Self {
        Self {
            flags: self.flags | flags,
            ..self
        }
    }

    fn ground(self) -> Self {
        self.with(flag::NO_BODY)
    }

    fn work(self) -> Self {
        self.with(flag::WORK)
    }

    fn set(self, a: f32, axis: Vec3, b: f32, c: Vec4) -> Self {
        Self {
            a,
            axis,
            b,
            c,
            ..self
        }
    }
}

/// Частота, при которой часы шейдера переходят через 1024 секунды без рывка.
fn hz(rate: f32) -> f32 {
    (rate * 1024.0).round().max(1.0) / 1024.0
}

fn spin(pivot: Vec3, axis: Vec3, rate: f32) -> Joint {
    Joint::new(Kind::Spin, pivot).set(hz(rate), axis, 0.0, Vec4::ZERO)
}

/// `turns` оборотов рывком каждые четыре секунды; между рывками покачивание на `idle` радиан.
fn burst(pivot: Vec3, axis: Vec3, turns: f32, idle: f32) -> Joint {
    Joint::new(Kind::Spin, pivot).set(turns, axis, 1.0, Vec4::new(0.0, idle, 0.0, 0.0))
}

fn scan(pivot: Vec3, axis: Vec3, rate: f32, angle: f32) -> Joint {
    Joint::new(Kind::Spin, pivot).set(hz(rate), axis, 2.0, Vec4::new(0.0, angle, 0.0, 0.0))
}

fn swing(pivot: Vec3, axis: Vec3, angle: f32, rate: f32, kick: f32) -> Joint {
    Joint::new(Kind::Swing, pivot).set(angle, axis, hz(rate), Vec4::new(kick, 0.0, 0.0, 0.0))
}

fn bend(pivot: Vec3, height: f32, sway: f32, rate: f32, rustle: f32) -> Joint {
    Joint::new(Kind::Bend, pivot).set(
        sway,
        Vec3::new(hz(rate), rustle, 0.0),
        height.max(0.5),
        Vec4::ZERO,
    )
}

/// Дышит от основания; `kick` — редкий прыжок-дрожь, `tilt` — на сколько отклоняется верх.
fn jiggle(pivot: Vec3, height: f32, squash: f32, rate: f32, kick: f32, tilt: f32) -> Joint {
    Joint::new(Kind::Jiggle, pivot).set(
        squash,
        Vec3::ZERO,
        hz(rate),
        Vec4::new(tilt, kick, height.max(0.5), 0.0),
    )
}

fn bob(pivot: Vec3, by: Vec3, rate: f32, pulse: f32) -> Joint {
    Joint::new(Kind::Bob, pivot).set(1.0, by, hz(rate), Vec4::new(pulse, 0.0, 0.0, 0.0))
}

fn heart(pivot: Vec3, pulse: f32) -> Joint {
    Joint::new(Kind::Bob, pivot).set(1.0, Vec3::ZERO, hz(0.8), Vec4::new(pulse, 1.0, 0.0, 0.0))
}

fn critter(pivot: Vec3, height: f32, order: usize, count: usize) -> Joint {
    Joint::new(Kind::Critter, pivot).set(order as f32, Vec3::Y * height, count as f32, Vec4::ZERO)
}

/// Как мигает огонёк.
#[derive(Clone, Copy)]
enum Glow {
    Beacon,
    /// Бегущие огни: номер и сколько всего.
    Chase(usize, usize),
    Neon,
    /// Окно; доля времени со светом.
    Window(f32),
    /// Доли круга светофора и мигание перед концом.
    Traffic(f32, f32, bool),
    Sparkle,
}

fn blink(pivot: Vec3, glow: Glow) -> Joint {
    let (mode, rate, c, phase) = match glow {
        Glow::Beacon => (0.0, 0.5, Vec4::ZERO, 0.0),
        Glow::Chase(i, n) => (
            1.0,
            0.5,
            Vec4::new(0.4, 0.0, 0.0, 0.0),
            i as f32 / n.max(1) as f32,
        ),
        Glow::Neon => (2.0, 0.375, Vec4::ZERO, 0.0),
        Glow::Window(share) => (3.0, 1.0, Vec4::new(share, 0.0, 0.0, 0.0), 0.0),
        Glow::Traffic(from, to, flash) => (
            4.0,
            0.0625,
            Vec4::new(from, to, f32::from(u8::from(flash)), 0.0),
            0.0,
        ),
        Glow::Sparkle => (5.0, 0.25, Vec4::ZERO, 0.0),
    };
    Joint::new(Kind::Blink, pivot)
        .set(hz(rate), Vec3::ZERO, mode, c)
        .phase(phase)
}

/// Деталь, которой в модели нет, а движению она нужна: клуб дыма, капля, лопасти.
#[derive(Clone, Copy, Debug)]
pub struct Extra {
    pub joint: u8,
    pub segment: usize,
    pub shape: Shape,
    pub paint: Paint,
}

#[derive(Clone, Copy, Debug)]
pub enum Shape {
    Ball {
        at: Vec3,
        radii: Vec3,
    },
    /// Крест из планок в плоскости, перпендикулярной `axis`.
    Blades {
        at: Vec3,
        radius: f32,
        axis: Vec3,
        width: f32,
    },
}

/// Всё о движении одного вида.
#[derive(Default, Debug)]
pub struct Rig {
    pub body: Body,
    /// Верх площадки: выше неё начинается то, что гнётся и прыгает.
    pub base: f32,
    /// Нулевой сустав — «нет сустава».
    pub joints: Vec<Joint>,
    pub extras: Vec<Extra>,
}

/// Связный кусок одного цвета.
#[derive(Clone, Debug)]
struct Isle {
    part: usize,
    segment: usize,
    key: String,
    lo: Vec3,
    hi: Vec3,
    /// Вершины части, из которых он состоит.
    points: Vec<u32>,
    /// Куда поднимается: знак и сила связи высоты с x и z.
    slope: Vec3,
    joint: u8,
}

impl Isle {
    fn nowhere() -> Self {
        Self {
            part: 0,
            segment: 0,
            key: String::new(),
            lo: Vec3::NAN,
            hi: Vec3::NAN,
            points: Vec::new(),
            slope: Vec3::ZERO,
            joint: 0,
        }
    }

    fn size(&self) -> Vec3 {
        self.hi - self.lo
    }

    fn center(&self) -> Vec3 {
        (self.lo + self.hi) / 2.0
    }

    fn foot(&self) -> Vec3 {
        self.center().with_y(self.lo.y)
    }

    fn top(&self) -> Vec3 {
        self.center().with_y(self.hi.y)
    }

    fn flat(&self) -> Vec2 {
        Vec2::new(self.size().x, self.size().z)
    }

    /// Стоит столбом: выше ширины хотя бы в `times` раз.
    fn slender(&self, times: f32) -> bool {
        self.size().y > self.flat().max_element() * times
    }

    /// Круглый или квадратный сверху.
    fn square(&self) -> bool {
        let f = self.flat();
        (f.x - f.y).abs() < 0.12 * f.max_element() + 0.2
    }

    fn ink(&self) -> bool {
        self.key.starts_with("ink")
    }

    /// Насколько не совпадают углы.
    fn apart(&self, other: &Self) -> f32 {
        (self.lo - other.lo).abs().element_sum() + (self.hi - other.hi).abs().element_sum()
    }
}

/// Связные куски уровня. Имя цвета у упрощённых моделей берётся по номеру вершины.
fn isles(parts: &[Part], names: &[&str]) -> Vec<Isle> {
    let mut out = Vec::new();
    for (number, part) in parts.iter().enumerate() {
        let mut root: Vec<u32> = (0..part.points.len() as u32).collect();
        fn find(root: &mut [u32], mut x: u32) -> u32 {
            while root[x as usize] != x {
                root[x as usize] = root[root[x as usize] as usize];
                x = root[x as usize];
            }
            x
        }
        let slot = |i: usize| part.slots.get(i).copied().unwrap_or(0);
        let mut seen = HashMap::with_capacity(part.points.len());
        for (i, p) in part.points.iter().enumerate() {
            let place = p.map(|v| (v * 500.0).round() as i32);
            let first = *seen.entry((place, slot(i))).or_insert(i as u32);
            let (a, b) = (find(&mut root, first), find(&mut root, i as u32));
            root[b as usize] = a;
        }
        for &[a, b, c] in part.indices.as_chunks::<3>().0 {
            for other in [b, c] {
                let (x, y) = (find(&mut root, a), find(&mut root, other));
                root[y as usize] = x;
            }
        }
        let mut index = HashMap::new();
        for i in 0..part.points.len() as u32 {
            let top = find(&mut root, i);
            let at = Vec3::from(part.points[i as usize]);
            let isle = *index.entry(top).or_insert_with(|| {
                out.push(Isle {
                    part: number,
                    segment: part.segment,
                    key: if part.slots.is_empty() {
                        part.key.clone()
                    } else {
                        names
                            .get(usize::from(slot(i as usize)))
                            .map_or_else(String::new, |n| (*n).into())
                    },
                    lo: Vec3::INFINITY,
                    hi: Vec3::NEG_INFINITY,
                    points: Vec::new(),
                    slope: Vec3::ZERO,
                    joint: 0,
                });
                out.len() - 1
            });
            let isle: &mut Isle = &mut out[isle];
            isle.lo = isle.lo.min(at);
            isle.hi = isle.hi.max(at);
            isle.points.push(i);
        }
    }
    for isle in &mut out {
        let c = isle.center();
        for &i in &isle.points {
            let d = Vec3::from(parts[isle.part].points[i as usize]) - c;
            isle.slope += d * d.y;
        }
    }
    // порядок не зависит от случайности хеш-таблиц: куски идут по первой вершине
    out
}

const GROUND: [&str; 9] = [
    "grass", "stone", "pile", "asphalt", "dock", "marble", "Stone", "hole", "rail",
];
const TRUNKS: [&str; 3] = ["bark", "trunk", "Bark"];
const LEAVES: [&str; 3] = ["leaves", "crown", "Leaves"];
const SMOKE: Rgb = [236, 238, 242];
const SOOT: Rgb = [120, 122, 130];
const STEAM: Rgb = [250, 252, 255];
const COIN: Rgb = [255, 200, 60];
const WATER: Rgb = [120, 195, 245];

struct Rigger<'a> {
    model: &'a Model,
    isles: Vec<Isle>,
    rig: Rig,
    /// Номера кусков здания: сверху и посередине.
    top: Option<usize>,
    mids: Vec<usize>,
}

impl Rigger<'_> {
    fn pick(&self, keys: &[&str], test: impl Fn(&Isle) -> bool) -> Vec<usize> {
        (0..self.isles.len())
            .filter(|&i| {
                let isle = &self.isles[i];
                isle.joint == 0
                    && !isle.ink()
                    && (keys.is_empty() || keys.contains(&isle.key.as_str()))
                    && test(isle)
            })
            .collect()
    }

    /// Свободные куски внутри коробки.
    fn within(&self, segment: usize, lo: Vec3, hi: Vec3, pad: f32) -> Vec<usize> {
        self.pick(&[], |i| {
            i.segment == segment && i.lo.cmpge(lo - pad).all() && i.hi.cmple(hi + pad).all()
        })
    }

    /// Первый из кусков; у упрощённой модели его может не быть — тогда место «нигде», и сустав на нём
    /// не появится.
    fn first(&self, isles: &[usize]) -> Isle {
        isles
            .first()
            .map_or_else(Isle::nowhere, |&i| self.isles[i].clone())
    }

    fn bounds(&self, isles: &[usize]) -> (Vec3, Vec3) {
        isles
            .iter()
            .fold((Vec3::INFINITY, Vec3::NEG_INFINITY), |(lo, hi), &i| {
                (lo.min(self.isles[i].lo), hi.max(self.isles[i].hi))
            })
    }

    /// Разложить куски на кучки: чьи коробки сверху ближе `gap`.
    fn heaps(&self, isles: &[usize], gap: f32) -> Vec<Vec<usize>> {
        let mut heaps: Vec<(Vec3, Vec3, Vec<usize>)> = Vec::new();
        for &i in isles {
            let (mut lo, mut hi, mut all) = (self.isles[i].lo, self.isles[i].hi, vec![i]);
            let mut k = 0;
            while k < heaps.len() {
                let (l, h, _) = &heaps[k];
                let touch =
                    lo.x - gap < h.x && hi.x + gap > l.x && lo.z - gap < h.z && hi.z + gap > l.z;
                if touch {
                    let (l, h, mut more) = heaps.swap_remove(k);
                    lo = lo.min(l);
                    hi = hi.max(h);
                    all.append(&mut more);
                    k = 0;
                } else {
                    k += 1;
                }
            }
            heaps.push((lo, hi, all));
        }
        for (_, _, heap) in &mut heaps {
            heap.sort_unstable();
        }
        heaps.sort_by_key(|(_, _, heap)| heap[0]);
        heaps.into_iter().map(|(_, _, heap)| heap).collect()
    }

    /// Новый сустав для кусков; верх и середина здания узнаются по самим кускам.
    fn bind(&mut self, isles: &[usize], joint: Joint) -> u8 {
        if isles.is_empty() {
            return 0;
        }
        let segment = isles.first().map(|&i| self.isles[i].segment);
        let id = self.add(segment, joint);
        if id != 0 {
            for &i in isles {
                self.isles[i].joint = id;
            }
        }
        id
    }

    fn add(&mut self, segment: Option<usize>, joint: Joint) -> u8 {
        let sane = joint.pivot.is_finite() && joint.axis.is_finite() && joint.c.is_finite();
        if !sane
            || !joint.a.is_finite()
            || !joint.b.is_finite()
            || self.rig.joints.len() >= MAX_JOINTS
        {
            return 0;
        }
        let place = match segment {
            Some(s) if Some(s) == self.top => flag::TOP,
            Some(s) if self.mids.contains(&s) => flag::MID,
            _ => 0,
        };
        self.rig.joints.push(joint.with(place));
        (self.rig.joints.len() - 1) as u8
    }

    fn extra(&mut self, joint: u8, segment: usize, shape: Shape, paint: Paint) {
        if joint != 0 {
            self.rig.extras.push(Extra {
                joint,
                segment,
                shape,
                paint,
            });
        }
    }

    /// Клубы дыма из точки: растут, плывут и тают.
    fn smoke(&mut self, segment: usize, from: Vec3, radius: f32, count: usize, color: Rgb) {
        for i in 0..count {
            let up = Vec3::new(radius * 0.8, radius * 6.5, radius * 0.4);
            let drift = Vec4::new(radius * 2.2, 0.0, radius * 1.3, 0.0);
            let puff = Joint::new(Kind::Puff, from)
                .set(radius, up, 4.0, drift)
                .phase(i as f32 / count as f32)
                .work();
            let id = self.add(Some(segment), puff);
            // клуб — три шара, а не один: так похоже на мультфильм
            for (dx, dy, r) in [(0.0, 0.0, 1.0), (0.62, -0.25, 0.66), (-0.55, -0.2, 0.72)] {
                let at = from + Vec3::new(dx, dy, dx * 0.5) * radius;
                let shape = Shape::Ball {
                    at,
                    radii: Vec3::splat(radius * r),
                };
                self.extra(
                    id,
                    segment,
                    shape,
                    Paint::new(color, Surface::SmoothPlastic),
                );
            }
        }
    }

    /// Капли, монеты и прочая мелочь: летят с начальной скоростью и падают.
    #[allow(clippy::too_many_arguments)]
    fn toss(
        &mut self,
        segment: usize,
        from: Vec3,
        speed: Vec3,
        fall: f32,
        radii: Vec3,
        period: f32,
        phase: f32,
        paint: Paint,
    ) -> u8 {
        let puff = Joint::new(Kind::Puff, from)
            .set(radii.x, speed, period, Vec4::new(0.0, -fall, 0.0, 1.0))
            .phase(phase);
        let id = self.add(Some(segment), puff);
        self.extra(id, segment, Shape::Ball { at: from, radii }, paint);
        id
    }

    /// Площадка, дорожки, заборы: стоят неподвижно, с телом не двигаются.
    fn ground(&mut self) {
        let wide = |i: &Isle| i.flat().min_element() > 30.0;
        let first = self.model.stack.len() == 1;
        let plates = self.pick(&GROUND, |i| {
            i.segment == 0
                && i.lo.y < 0.15
                && (i.hi.y < 1.45 && (wide(i) || (first && i.hi.y < 0.9)))
        });
        let toy = matches!(
            self.rig.body,
            Body::Toy | Body::Jelly | Body::House | Body::Works
        );
        if toy || self.rig.body == Body::Shop {
            for &i in &plates {
                let isle = &self.isles[i];
                if wide(isle) {
                    self.rig.base = self.rig.base.max(isle.hi.y);
                }
            }
        }
        let fences = self.pick(&["wood", "trim", "metal"], |i| {
            let edge = i.lo.abs().max(i.hi.abs());
            first
                && i.hi.y < 4.2
                && i.lo.y < 1.2
                && edge.x.max(edge.z) > 25.0
                && i.flat().min_element() < 0.9
        });
        let all: Vec<_> = plates.into_iter().chain(fences).collect();
        if !all.is_empty() {
            self.bind(&all, Joint::new(Kind::Still, Vec3::ZERO).ground());
        }
    }

    /// Деревья гнутся, кроны отстают, кусты дышат, грядки колышутся волной.
    fn plants(&mut self) {
        let alone = self.model.id.starts_with("tree");
        for trunk in self.pick(&TRUNKS, |i| i.slender(2.0) && i.flat().max_element() < 4.0) {
            let t = self.isles[trunk].clone();
            if self.isles[trunk].joint != 0 {
                continue;
            }
            use bevy::math::Vec3Swizzles;
            // к стволу — листва, для которой он ближайший
            let trunks = self.pick(&TRUNKS, |i| i.slender(2.0) && i.lo.y < t.lo.y + 1.0);
            let near = |i: &Isle| {
                let d = |c: Vec3| (i.center().xz() - c.xz()).length();
                let own = d(t.center());
                own < 10.0
                    && trunks
                        .iter()
                        .all(|&o| own <= d(self.isles[o].center()) + 0.01)
            };
            let blobs = self.pick(&LEAVES, |i| {
                i.segment == t.segment && i.lo.y > t.lo.y + 1.5 && near(i)
            });
            let branches = self.pick(&TRUNKS, |i| {
                i.segment == t.segment && i.lo.y > t.lo.y + 3.0 && near(i)
            });
            let height = blobs
                .iter()
                .map(|&i| self.isles[i].hi.y)
                .fold(t.hi.y, f32::max)
                - t.lo.y;
            let mut wood = vec![trunk];
            wood.extend(branches);
            let mut tree = bend(t.foot(), height, height * 0.075, 0.21875, 0.0);
            if t.lo.y < 2.0 && t.segment == 0 {
                tree = tree.ground();
            }
            let tree = self.bind(&wood, tree);
            for (n, &blob) in blobs.iter().enumerate() {
                let b = self.isles[blob].clone();
                let size = b.size().y;
                let kick = if alone { 0.10 } else { 0.06 };
                let crown = jiggle(b.foot(), size, 0.035, 0.375, kick, size * 0.05)
                    .parent(tree)
                    .phase(n as f32 * 0.13);
                self.bind(&[blob], crown);
            }
        }
        let rows = self.pick(&LEAVES, |i| {
            i.flat().max_element() > 18.0 && i.size().y < 1.5
        });
        if let Some(&first) = rows.first() {
            let (lo, hi) = (self.isles[first].lo, self.isles[first].hi);
            let row = Joint::new(Kind::Field, Vec3::Y * lo.y)
                .set(0.55, Vec3::ZERO, hi.y - lo.y, Vec4::ZERO)
                .ground();
            self.bind(&rows, row);
        }
        for bush in self.pick(&LEAVES, |_| true) {
            let b = self.isles[bush].clone();
            let mut joint = jiggle(b.foot(), b.size().y, 0.05, 0.4375, 0.16, b.size().y * 0.07)
                .phase(bush as f32 * 0.29);
            if b.segment == 0 && b.lo.y < 2.0 && self.model.id != "bush" {
                joint = joint.ground();
            }
            // цветы на кусте — вместе с ним
            let mut all = vec![bush];
            all.extend(self.pick(&["accent"], |i| {
                i.segment == b.segment
                    && i.size().max_element() < 1.6
                    && (i.center() - b.center()).length() < b.size().max_element() * 0.8
            }));
            self.bind(&all, joint);
        }
    }

    /// Машины целиком: корпус, кабина, стёкла и колёса прыгают вместе.
    fn vehicles(&mut self) {
        let wheels = self.pick(&["tire", "dark"], |i| {
            i.lo.y < 0.7
                && (2.0..3.0).contains(&i.size().y)
                && i.flat().max_element() < 3.6
                && i.flat().min_element() > 0.8
        });
        for heap in self.heaps(&wheels, 2.0) {
            if heap.len() < 4 {
                // колёса далеко друг от друга — собрать кучки пошире
                continue;
            }
            self.car(&heap);
        }
        let rest: Vec<_> = wheels
            .into_iter()
            .filter(|&i| self.isles[i].joint == 0)
            .collect();
        for heap in self.heaps(&rest, 4.8) {
            if heap.len() >= 4 {
                self.car(&heap);
            }
        }
    }

    fn car(&mut self, wheels: &[usize]) {
        let (lo, hi) = self.bounds(wheels);
        let mut all = self.pick(&[], |i| {
            let c = i.center();
            i.segment == 0
                && i.lo.y > lo.y + 0.4
                && i.hi.y < lo.y + 9.0
                && i.lo.y < lo.y + 4.3
                && i.flat().max_element() < 24.0
                && c.x > lo.x - 2.0
                && c.x < hi.x + 2.0
                && c.z > lo.z - 2.0
                && c.z < hi.z + 2.0
        });
        let foot = ((lo + hi) / 2.0).with_y(lo.y);
        let phase = (foot.x * 0.37 + foot.z * 0.71).rem_euclid(1.0);
        all.extend(wheels);
        let (_, top) = self.bounds(&all);
        let car = Joint::new(Kind::Car, foot)
            .set(1.0, Vec3::X, top.y - lo.y, Vec4::ZERO)
            .phase(phase)
            .ground();
        self.bind(&all, car);
    }

    /// Мачты гнутся, красный огонь на верхушке мигает.
    fn masts(&mut self) {
        let lights = self.pick(&["red", "Red", "light", "glow", "accent"], |i| {
            i.size().max_element() < 3.0 && i.square() && i.size().y > 0.8
        });
        for light in lights {
            let l = self.isles[light].clone();
            let below = self.pick(&["metal", "steel", "trim", "accent", "wood"], |i| {
                i.segment == l.segment
                    && i.slender(4.5)
                    && i.size().y > 6.0
                    && (i.center() - l.center()).with_y(0.0).length() < 1.2
                    && (i.hi.y - l.lo.y).abs() < 2.5
            });
            let Some(&mast) = below.first() else { continue };
            let m = self.isles[mast].clone();
            let mut all = vec![mast];
            all.extend(self.pick(&["metal", "steel", "trim"], |i| {
                i.segment == m.segment
                    && i.size().max_element() < 4.0
                    && i.lo.y > m.lo.y + 2.0
                    && (i.center() - m.center()).with_y(0.0).length() < 1.0
            }));
            let h = m.size().y;
            let stem = self.bind(&all, bend(m.foot(), h, h * 0.05, 0.3125, 0.0));
            self.bind(&[light], blink(l.center(), Glow::Beacon).parent(stem));
        }
        for spire in self.pick(&["accent", "metal", "steel", "trim"], |i| {
            Some(i.segment) == self.top && i.slender(5.0) && i.size().y > 9.0 && i.lo.y > 1.0
        }) {
            let m = self.isles[spire].clone();
            self.bind(
                &[spire],
                bend(m.foot(), m.size().y, m.size().y * 0.045, 0.3125, 0.0),
            );
        }
    }

    /// Трубы: пухнут перед клубом дыма.
    fn chimneys(&mut self) {
        // заводские: красные кольца на толстой трубе
        let rings = self.pick(&["red"], |i| i.square() && i.flat().max_element() > 1.8);
        for heap in self.heaps(&rings, 0.0) {
            let (lo, hi) = self.bounds(&heap);
            let c = (lo + hi) / 2.0;
            let pipes = self.pick(&[], |i| {
                i.slender(2.2)
                    && i.square()
                    && (i.center() - c).with_y(0.0).length() < 0.8
                    && i.hi.y > hi.y - 1.0
            });
            let Some(&pipe) = pipes.first() else { continue };
            let p = self.isles[pipe].clone();
            let mut all = self.within(p.segment, p.lo, p.hi.with_y(p.hi.y + 3.0), 0.6);
            all.extend(&heap);
            all.sort_unstable();
            all.dedup();
            let h = p.size().y;
            self.bind(
                &all,
                jiggle(p.foot(), h, 0.030, 0.5, 0.09, h * 0.022).work(),
            );
            let r = p.flat().max_element() * 0.42;
            self.smoke(p.segment, p.top() - Vec3::Y * r * 0.6, r, 5, SOOT);
        }
        // домашние: кирпичный столбик с тёмной крышкой
        for cap in self.pick(&["dark", "soot"], |i| {
            i.square() && i.size().y < 1.2 && i.lo.y > 9.0 && i.flat().max_element() < 5.5
        }) {
            let c = self.isles[cap].clone();
            let pipes = self.pick(&["stone", "wall", "flue", "trim", "white"], |i| {
                i.slender(1.6)
                    && (i.center() - c.center()).with_y(0.0).length() < 0.5
                    && (i.hi.y - c.lo.y).abs() < 0.8
            });
            let Some(&pipe) = pipes.first() else { continue };
            let p = self.isles[pipe].clone();
            let (h, r) = (p.size().y, p.flat().max_element());
            let wide = if h > 20.0 { 0.04 } else { 0.06 };
            self.bind(
                &[pipe, cap],
                jiggle(p.foot(), h, wide, 0.5, 0.14, h * 0.03).work(),
            );
            let color = if c.key == "soot" { SOOT } else { SMOKE };
            self.smoke(p.segment, c.top() - Vec3::Y * r * 0.2, r * 0.55, 4, color);
        }
        for pipe in self.pick(&["flue", "trim"], |i| {
            i.slender(1.5)
                && i.lo.y > 9.0
                && i.flat().max_element() < 4.0
                && i.square()
                && Some(i.segment) != self.top
        }) {
            let p = self.isles[pipe].clone();
            let (h, r) = (p.size().y, p.flat().max_element());
            self.bind(
                &[pipe],
                jiggle(p.foot(), h, 0.05, 0.5, 0.12, h * 0.03).work(),
            );
            self.smoke(p.segment, p.top() - Vec3::Y * r * 0.3, r * 0.55, 4, SMOKE);
        }
    }

    /// Баки, силосы и цистерны: дышат по очереди, изредка вздрагивают.
    fn tanks(&mut self) {
        let mut n = 0;
        for tank in self.pick(
            &["steel", "white", "rust", "tank", "shed", "stone", "glass"],
            |i| {
                let w = i.flat().max_element();
                i.square()
                    && (3.5..20.0).contains(&w)
                    && (4.0..45.0).contains(&i.size().y)
                    && w < i.size().y * 1.35
            },
        ) {
            let t = self.isles[tank].clone();
            if t.joint != 0 || (t.key == "glass" && !self.model.id.starts_with("drin")) {
                continue;
            }
            if self.isles[tank].joint != 0 {
                continue;
            }
            let mut all = self.pick(&[], |i| {
                i.segment == t.segment
                    && i.lo.x > t.lo.x - 1.2
                    && i.lo.z > t.lo.z - 1.2
                    && i.hi.x < t.hi.x + 1.2
                    && i.hi.z < t.hi.z + 1.2
                    && i.lo.y >= t.lo.y - 7.0
            });
            if !all.contains(&tank) {
                all.push(tank);
            }
            let (lo, hi) = self.bounds(&all);
            let h = hi.y - lo.y;
            let foot = t.center().with_y(lo.y);
            // тонкие вздрагивают сильнее
            let joint = jiggle(foot, h, 0.022, 0.4375, 0.075, h * 0.012)
                .phase(n as f32 * 0.21)
                .work();
            self.bind(&all, joint);
            if t.key == "stone" && t.size().y > 20.0 {
                // градирня парит
                self.smoke(
                    t.segment,
                    foot.with_y(hi.y - 3.0),
                    t.flat().x * 0.20,
                    5,
                    STEAM,
                );
            }
            n += 1;
        }
    }

    /// Вентиляторы: тёмные круглые крышки получают лопасти и крутятся.
    fn fans(&mut self) {
        for fan in self.pick(&["dark"], |i| {
            i.square() && i.size().y < 0.6 && (2.0..6.0).contains(&i.flat().x) && i.lo.y > 1.5
        }) {
            let f = self.isles[fan].clone();
            let joint = spin(f.center(), Vec3::Y, 1.25)
                .work()
                .phase(fan as f32 * 0.3);
            let id = self.bind(&[fan], joint);
            let shape = Shape::Blades {
                at: f.top() + Vec3::Y * 0.08,
                radius: f.flat().x * 0.46,
                axis: Vec3::Y,
                width: f.flat().x * 0.16,
            };
            let paint = Paint::new([196, 202, 212], Surface::Metal);
            self.extra(id, f.segment, shape, paint);
        }
    }

    /// Колесо на оси: крутится рывками, на диске — спицы.
    fn wheel(&mut self, wheel: usize, rate: f32) {
        let w = self.isles[wheel].clone();
        let s = w.size();
        let axis = if s.x < s.z { Vec3::X } else { Vec3::Z };
        let joint = spin(w.center(), axis, rate).work();
        let id = self.bind(&[wheel], joint);
        let shape = Shape::Blades {
            at: w.center(),
            radius: s.y * 0.44,
            axis,
            width: s.min_element() + 0.5,
        };
        self.extra(
            id,
            w.segment,
            shape,
            Paint::new([214, 170, 60], Surface::Metal),
        );
    }

    /// Наклонная лента: по ней ползут комья.
    fn conveyors(&mut self, keys: &[&str], color: Rgb) {
        for belt in self.pick(keys, |i| {
            (i.size().y > 5.0 || i.key == "gear")
                && i.flat().max_element() > 9.0
                && i.flat().max_element() > i.size().y * 0.8
        }) {
            let b = self.isles[belt].clone();
            let (low, high) = Self::ends(&b);
            let way = high - low;
            let id = self.bind(
                &[belt],
                jiggle(low, way.y.max(1.0), 0.006, 6.0, 0.0, 0.0).work(),
            );
            if id == 0 || way.length() < 6.0 {
                continue;
            }
            let count = 5;
            for n in 0..count {
                let from = low + Vec3::Y * 0.9;
                let joint = Joint::new(Kind::Travel, from)
                    .set(8.0, way, 1.0, Vec4::new(9.0, 0.35, 0.0, 0.0))
                    .phase(n as f32 / count as f32)
                    .work();
                let lump = self.add(Some(b.segment), joint);
                let shape = Shape::Ball {
                    at: from,
                    radii: Vec3::new(1.0, 0.8, 0.9) * (0.9 + 0.2 * (n % 3) as f32),
                };
                self.extra(lump, b.segment, shape, Paint::new(color, Surface::Slate));
            }
        }
    }

    /// Середины нижнего и верхнего торцов наклонной балки.
    fn ends(isle: &Isle) -> (Vec3, Vec3) {
        let c = isle.center();
        let s = isle.size();
        let along = if s.x > s.z { Vec3::X } else { Vec3::Z };
        let (lo, hi) = (isle.lo, isle.hi);
        let tilt = |axis: Vec3| isle.slope.dot(axis).signum();
        let sign = tilt(along);
        let half = (hi - lo) / 2.0 * 0.86;
        let side = if along == Vec3::X {
            Vec3::X * half.x
        } else {
            Vec3::Z * half.z
        };
        let other = if along == Vec3::X {
            Vec3::Z * half.z
        } else {
            Vec3::X * half.x
        };
        let cross = tilt(if along == Vec3::X { Vec3::Z } else { Vec3::X });
        // узкая лента вдоль оси вбок не уходит
        let other = if other.length() < 3.0 {
            Vec3::ZERO
        } else {
            other * cross
        };
        // ровная лента: высота — толщина, а не подъём
        let up = Vec3::Y * if isle.size().y < 3.0 { 0.0 } else { half.y };
        (c - side * sign - other - up, c + side * sign + other + up)
    }

    /// Окна: по вечерам люди включают свет — здесь это случайные вспышки.
    fn windows(&mut self) {
        const GROUPS: usize = 6;
        for segment in 0..self.model.stack.len() {
            let panes = self.pick(&["glass"], |i| i.segment == segment && i.size().y < 10.5);
            if panes.is_empty() {
                continue;
            }
            let share = if panes.len() < 4 { 0.12 } else { 0.24 };
            let mut groups = vec![Vec::new(); GROUPS.min(panes.len())];
            let count = groups.len();
            for &pane in &panes {
                let c = self.isles[pane].center();
                let mix = (c.x * 3.1).round() as i32 * 7
                    + (c.y * 1.9).round() as i32 * 13
                    + (c.z * 2.7).round() as i32 * 5;
                groups[mix.rem_euclid(count as i32) as usize].push(pane);
            }
            for (n, group) in groups.into_iter().enumerate() {
                if !group.is_empty() {
                    let joint = blink(Vec3::ZERO, Glow::Window(share))
                        .phase((n as f32 * 0.381 + segment as f32 * 0.17).fract());
                    self.bind(&group, joint);
                }
            }
        }
    }

    /// Что стоит на крыше башни: баки, будки, купола — подпрыгивают своими кучками.
    fn rooftops(&mut self) {
        let Some(top) = self.top else { return };
        let width = self
            .isles
            .iter()
            .filter(|i| i.segment == top)
            .map(|i| i.flat().max_element())
            .fold(0.0, f32::max);
        let things = self.pick(&[], |i| {
            i.segment == top
                && i.lo.y > 0.9
                && i.size().y > 0.5
                && i.flat().max_element() < width * 0.86
                && i.key != "glass"
        });
        for (n, heap) in self.heaps(&things, -0.1).into_iter().enumerate() {
            let (lo, hi) = self.bounds(&heap);
            let h = hi.y - lo.y;
            if h < 1.0 {
                continue;
            }
            let foot = ((lo + hi) / 2.0).with_y(lo.y);
            let w = (hi - lo).with_y(0.0).max_element();
            let kick = if w > 18.0 { 0.07 } else { 0.15 };
            let joint = jiggle(foot, h, 0.03, 0.5, kick, h * 0.035).phase(n as f32 * 0.27);
            self.bind(&heap, joint);
        }
    }

    /// Вывески и витринный неон.
    fn signs(&mut self) {
        for sign in self.pick(
            &["glow", "sign", "bulb", "light", "Light", "red", "Sign"],
            |_| true,
        ) {
            let s = self.isles[sign].clone();
            let glow = if s.key == "bulb" {
                Glow::Sparkle
            } else {
                Glow::Neon
            };
            self.bind(&[sign], blink(s.center(), glow).phase(sign as f32 * 0.31));
        }
        for awning in self.pick(&["awning"], |_| true) {
            let a = self.isles[awning].clone();
            let back = Vec3::new(a.center().x, a.hi.y, a.lo.z);
            self.bind(&[awning], swing(back, Vec3::X, 0.05, 0.5, 0.16));
        }
        for board in self.pick(&["accent"], |i| {
            i.lo.y > 8.0
                && i.size().y > 1.8
                && i.flat().min_element() < 1.7
                && i.flat().max_element() > 5.0
        }) {
            let b = self.isles[board].clone();
            self.bind(&[board], heart(b.center(), 0.05).phase(board as f32 * 0.21));
        }
    }
}

/// Правила отдельных семейств.
impl Rigger<'_> {
    fn industry(&mut self) {
        self.pumpjacks();
        self.excavator();
        self.carts();
        // копёр: колесо наверху
        for wheel in self.pick(&["dark", "gear"], |i| {
            let s = i.size();
            i.lo.y > 15.0 && (s.y - s.x.max(s.z)).abs() < 1.0 && s.min_element() < s.y * 0.6
        }) {
            self.wheel(wheel, 0.375);
        }
        self.conveyors(&["metal", "gear"], [92, 84, 78]);
        // факел
        for flame in self.pick(&["light"], |i| i.lo.y > 20.0 && i.size().y > 3.0) {
            let f = self.isles[flame].clone();
            let joint =
                Joint::new(Kind::Flame, f.foot()).set(0.0, Vec3::ZERO, f.size().y, Vec4::ZERO);
            self.bind(&[flame], joint);
        }
        // тарелка антенны ищет сигнал
        for dish in self.pick(&["white"], |i| {
            i.lo.y > 8.0 && i.size().y < 2.2 && i.square() && (4.0..10.0).contains(&i.flat().x)
        }) {
            let d = self.isles[dish].clone();
            let masts = self.pick(&["metal"], |i| {
                i.slender(3.0) && (i.center() - d.center()).with_y(0.0).length() < 7.0
            });
            let Some(&mast) = masts.first() else { continue };
            let m = self.isles[mast].clone();
            self.bind(&[dish], scan(m.center(), Vec3::Y, 0.0625, 1.3).work());
        }
        self.candy();
        // сырьё в кучах вздрагивает
        let heaps = self.pick(&["pile", "ore", "wood", "bark", "loga", "logb"], |i| {
            i.lo.y < 8.0
                && i.hi.y < 11.0
                && i.size().y > 0.8
                && i.flat().max_element() < 24.0
                && !i.slender(1.5)
        });
        for (n, heap) in self.heaps(&heaps, 0.05).into_iter().enumerate() {
            let (lo, hi) = self.bounds(&heap);
            let foot = ((lo + hi) / 2.0).with_y(lo.y);
            let joint = jiggle(foot, hi.y - lo.y, 0.012, 0.375, 0.10, 0.0)
                .phase(n as f32 * 0.23)
                .ground();
            self.bind(&heap, joint);
        }
        // кран-балка
        let crane = self.pick(&["crane"], |_| true);
        if !crane.is_empty() {
            let (lo, hi) = self.bounds(&crane);
            let foot = ((lo + hi) / 2.0).with_y(lo.y);
            self.bind(
                &crane,
                jiggle(foot, hi.y - lo.y, 0.015, 0.5, 0.06, 0.5).work(),
            );
        }
        // железные ящики на крыше гудят
        for vent in self.pick(&["metal", "trim"], |i| {
            // тонкое — рамы окон, их трогать нельзя
            i.lo.y > 8.0
                && (1.2..7.0).contains(&i.size().y)
                && i.flat().max_element() < 9.0
                && i.flat().min_element() > 1.1
        }) {
            let v = self.isles[vent].clone();
            let joint = jiggle(v.foot(), v.size().y, 0.035, 3.0, 0.12, 0.0)
                .phase(vent as f32 * 0.17)
                .work();
            self.bind(&[vent], joint);
        }
        // ворота погромыхивают
        for gate in self.pick(&["gate"], |_| true) {
            let g = self.isles[gate].clone();
            let mut joint =
                jiggle(g.top(), g.size().y, 0.006, 5.0, 0.05, 0.0).phase(gate as f32 * 0.37);
            joint.pivot = g.top();
            self.bind(&[gate], joint.work());
        }
    }

    /// Дома и лавки: крыша подскакивает, как шляпа, двери хлопают, соседние корпуса пружинят по очереди.
    fn homes(&mut self) {
        if self.model.stack.len() > 1 {
            return;
        }
        let id = self.model.id.clone();
        match id.as_str() {
            // три домика или три теплицы — каждый сам по себе
            "townhouses" | "farm_green" => {
                let all = self.pick(&[], |i| i.lo.y >= 0.0 && i.lo.z > -18.0);
                for (n, heap) in self.heaps(&all, -0.05).into_iter().enumerate() {
                    let (lo, hi) = self.bounds(&heap);
                    let foot = ((lo + hi) / 2.0).with_y(lo.y);
                    let h = hi.y - lo.y;
                    self.bind(
                        &heap,
                        jiggle(foot, h, 0.02, 0.375, 0.11, 0.25).phase(n as f32 * 0.21),
                    );
                }
                return;
            }
            "farm_modern" => {
                let silos = self.pick(&[], |i| i.hi.x < -10.0);
                for (n, heap) in self.heaps(&silos, -0.05).into_iter().enumerate() {
                    let (lo, hi) = self.bounds(&heap);
                    let foot = ((lo + hi) / 2.0).with_y(lo.y);
                    self.bind(
                        &heap,
                        jiggle(foot, hi.y - lo.y, 0.03, 0.375, 0.10, 0.6).phase(n as f32 * 0.4),
                    );
                }
            }
            "q_pit" => {
                let digger = self.pick(&["accent"], |_| true);
                let joint = Joint::new(Kind::Swing, Vec3::new(-4.0, 7.5, 0.0));
                let joint = joint.set(0.6, Vec3::Y, hz(0.125), Vec4::new(0.0, 0.25, 0.0, 0.0));
                self.bind(&digger, joint.work());
            }
            "mine_adit" => self.smoke(0, Vec3::new(0.0, 7.0, 12.0), 1.6, 4, [206, 190, 168]),
            "villa" => {
                let pool = self.pick(&["pool"], |_| true);
                let at = self.first(&pool).center();
                self.bind(&pool, bob(at, Vec3::Y * 0.22, 0.5, 0.0));
                let above = self.pick(&[], |i| i.lo.y > 8.5);
                self.bind(
                    &above,
                    jiggle(Vec3::new(-6.0, 9.0, 2.0), 9.0, 0.02, 0.375, 0.13, 0.35),
                );
            }
            "mansion" => {
                let columns = self.pick(&["trim"], |i| i.slender(4.0));
                for (n, column) in columns.into_iter().enumerate() {
                    let c = self.isles[column].clone();
                    let joint = jiggle(c.foot(), c.size().y, 0.015, 0.375, 0.05, 0.0);
                    self.bind(&[column], joint.phase(n as f32 * 0.05));
                }
            }
            _ => {}
        }
        let solar = self.pick(&["solar"], |_| true);
        let hats = self.pick(&["roof", "accent", "shed"], |i| {
            i.lo.y > 6.0 && i.size().y > 1.4 && i.flat().min_element() > 9.0
        });
        for (n, hat) in hats.into_iter().enumerate() {
            let h = self.isles[hat].clone();
            let joint = jiggle(h.foot(), h.size().y, 0.03, 0.375, 0.09, 0.0).phase(n as f32 * 0.13);
            let hat = self.bind(&[hat], joint);
            let at = self.first(&solar).center();
            self.bind(&solar, swing(at, Vec3::X, 0.05, 0.125, 0.12).parent(hat));
        }
        for door in self.pick(&["trim", "accent", "gate"], |i| {
            let s = i.size();
            i.lo.y < 1.2 && i.lo.y > -0.1 && s.y > 3.0 && s.z < 1.2 && (2.0..15.0).contains(&s.x)
        }) {
            let d = self.isles[door].clone();
            let joint = jiggle(d.foot(), d.size().y, 0.01, 0.75, 0.09, 0.0);
            self.bind(&[door], joint.phase(door as f32 * 0.37));
        }
    }

    /// Качалки: балансир кивает, противовес крутится в такт.
    fn pumpjacks(&mut self) {
        const RATE: f32 = 0.375;
        for (n, beam) in self
            .pick(&["accent"], |i| {
                i.lo.y > 6.0 && i.flat().max_element() > 10.0 && i.size().y < 4.5
            })
            .into_iter()
            .enumerate()
        {
            if !self.model.id.starts_with("oilw") {
                return;
            }
            let b = self.isles[beam].clone();
            let close = |i: &Isle, gap: f32| {
                i.lo.x > b.lo.x - gap
                    && i.hi.x < b.hi.x + gap
                    && i.lo.z > b.lo.z - gap
                    && i.hi.z < b.hi.z + gap
            };
            let legs = self.pick(&["accent"], |i| {
                i.lo.y < 1.5 && i.hi.y > 6.0 && close(i, 2.5)
            });
            let head = self.pick(&["accent"], |i| {
                i.lo.y > 5.5 && i.flat().max_element() < 3.0 && close(i, 2.5)
            });
            let (Some(&head), false) = (head.first(), legs.is_empty()) else {
                continue;
            };
            let (lo, hi) = self.bounds(&legs);
            let pivot = ((lo + hi) / 2.0).with_y(hi.y);
            let way = (self.isles[head].center() - pivot)
                .with_y(0.0)
                .normalize_or_zero();
            let axis = way.cross(Vec3::Y);
            let phase = n as f32 * 0.3;
            self.bind(
                &[beam, head],
                swing(pivot, axis, 0.17, RATE, 0.0).phase(phase).work(),
            );
            // станина стоит, а противовес ходит вокруг своей оси
            let hub = self.pick(&["metal"], |i| {
                (0.8..1.4).contains(&i.lo.y)
                    && i.hi.y < 4.0
                    && close(i, 3.0)
                    && i.center().dot(way) < pivot.dot(way)
            });
            let weight = self.pick(&["dark"], |i| i.lo.y > 1.5 && i.hi.y < 7.0 && close(i, 3.0));
            if let Some(&hub) = hub.first() {
                let mut all = vec![hub];
                all.extend(weight);
                let at = self.isles[hub].center();
                self.bind(&all, spin(at, axis, RATE).phase(phase).work());
            }
            self.bind(&legs, Joint::new(Kind::Still, Vec3::ZERO).ground());
        }
    }

    /// Экскаватор водит стрелой из стороны в сторону.
    fn excavator(&mut self) {
        if !self.model.id.starts_with("mine") {
            return;
        }
        let bucket = self.pick(&["dark"], |i| {
            (2.0..3.0).contains(&i.lo.y) && i.square() && i.size().y < 3.0
        });
        let Some(&bucket) = bucket.first() else {
            return;
        };
        let mut all = self.pick(&["accent"], |i| {
            i.flat().min_element() > 0.8 && i.lo.x < 9.0 && i.hi.x < 9.0
        });
        let cab = all
            .iter()
            .copied()
            .find(|&i| self.isles[i].lo.y < 1.5 && self.isles[i].flat().min_element() > 4.0);
        let Some(cab) = cab else { return };
        all.push(bucket);
        let c = self.isles[cab].clone();
        all.extend(self.pick(&["dark"], |i| {
            i.lo.y > c.hi.y - 0.5 && i.hi.y < c.hi.y + 4.0 && i.lo.x > c.lo.x
        }));
        all.sort_unstable();
        all.dedup();
        let joint = Joint::new(Kind::Swing, c.foot()).set(
            0.42,
            Vec3::Y,
            hz(0.125),
            Vec4::new(0.0, 0.25, 0.0, 0.0),
        );
        self.bind(&all, joint.work().ground());
    }

    /// Вагонетки ездят по рельсам туда и обратно.
    fn carts(&mut self) {
        let rails = self.pick(&["metal", "rail"], |i| {
            i.size().y < 0.6 && i.hi.y < 1.2 && i.flat().max_element() > 15.0
        });
        if rails.is_empty() || !self.model.id.starts_with("mine") {
            return;
        }
        let (lo, hi) = self.bounds(&rails);
        let long = hi.x - lo.x > hi.z - lo.z;
        let axis = if long { Vec3::X } else { Vec3::Z };
        let carts = self.pick(&["rust", "accent"], |i| {
            i.lo.y < 1.5
                && i.size().y < 4.0
                && i.flat().max_element() < 8.0
                && i.flat().min_element() > 3.0
        });
        if carts.is_empty() {
            return;
        }
        let (a, b) = self.bounds(&carts);
        // вбок — в сторону, где больше свободных рельсов
        let (back, ahead) = ((a - lo).dot(axis), (hi - b).dot(axis));
        let way = if back > ahead { -back } else { ahead };
        let joint = Joint::new(Kind::Travel, ((a + b) / 2.0).with_y(a.y)).set(
            16.0,
            axis * way * 0.92,
            0.0,
            Vec4::ZERO,
        );
        self.bind(&carts, joint.work().ground());
    }

    /// Еда-великан на крыше: леденец крутится, конфета и бутылка подпрыгивают.
    fn candy(&mut self) {
        let id = self.model.id.clone();
        let food = ["conf", "dair", "drin", "meat"]
            .iter()
            .any(|f| id.starts_with(f));
        if !food {
            return;
        }
        // леденец: тонкая палочка и круг над ней
        for stick in self.pick(&["white", "metal"], |i| {
            i.slender(6.0) && i.size().y > 4.5 && i.flat().max_element() < 1.6
        }) {
            let s = self.isles[stick].clone();
            let around = |i: &Isle| (i.center() - s.center()).with_y(0.0).length() < 1.5;
            let sweet = self.pick(&["accent", "white"], |i| {
                around(i)
                    && i.lo.y > s.center().y
                    && i.flat().max_element() < 11.0
                    && i.flat().max_element() > 3.0
            });
            if sweet.is_empty() {
                continue;
            }
            let (_, hi) = self.bounds(&sweet);
            let h = hi.y - s.lo.y;
            let stem = self.bind(&[stick], bend(s.foot(), h, h * 0.10, 0.4375, 0.0));
            self.bind(&sweet, burst(s.top(), Vec3::Y, 1.0, 0.25).parent(stem));
        }
        let toys = self.pick(&["accent"], |i| {
            i.size().max_element() < 9.0
                && i.size().y > 0.6
                && i.flat().min_element() > 1.0
                && (i.lo.y > 9.0 || i.lo.y < 4.5)
                && !(1.1..1.3).contains(&i.lo.y)
        });
        for (n, heap) in self.heaps(&toys, 0.6).into_iter().enumerate() {
            let (lo, hi) = self.bounds(&heap);
            let mut all = self.pick(&[], |i| {
                let c = i.center();
                i.size().max_element() < 16.0
                    && i.lo.x > lo.x - 1.0
                    && i.hi.x < hi.x + 1.0
                    && i.lo.z > lo.z - 1.0
                    && i.hi.z < hi.z + 1.0
                    && (c.y - (lo.y + hi.y) / 2.0).abs() < 9.0
            });
            all.extend(heap);
            all.sort_unstable();
            all.dedup();
            let (lo, hi) = self.bounds(&all);
            let foot = ((lo + hi) / 2.0).with_y(lo.y);
            self.bind(&all, critter(foot, hi.y - lo.y, n * 2, 4));
        }
    }

    /// Универсальное для магазинов, заправок и автосалонов.
    fn trade(&mut self) {
        // вывеска на столбе вертится
        for pole in self.pick(&["rail"], |i| i.slender(5.0) && i.size().y > 9.0) {
            let p = self.isles[pole].clone();
            let mut sign = self.pick(&["accent", "sign", "light"], |i| {
                i.lo.y > 9.0 && (i.center() - p.center()).with_y(0.0).length() < 2.5
            });
            sign.sort_unstable();
            if !sign.is_empty() {
                self.bind(&sign, burst(p.top(), Vec3::Y, 1.0, 0.12).ground());
            }
            self.bind(&[pole], Joint::new(Kind::Still, Vec3::ZERO).ground());
        }
        // флаги на стоянке
        for cloth in self.pick(&["awning"], |i| i.flat().min_element() < 0.3) {
            let c = self.isles[cloth].clone();
            let poles = self.pick(&["steel"], |i| {
                i.slender(5.0) && (i.center() - c.center()).with_y(0.0).length() < 3.0
            });
            let Some(&pole) = poles.first() else { continue };
            let from = self.isles[pole].center().with_y(c.center().y);
            self.flag(&[cloth], from, c.flat().x, None);
        }
        for gate in self.pick(&["gate"], |_| true) {
            let g = self.isles[gate].clone();
            self.bind(&[gate], jiggle(g.top(), g.size().y, 0.006, 5.0, 0.05, 0.0));
        }
    }

    fn flag(&mut self, cloth: &[usize], from: Vec3, length: f32, parent: Option<u8>) {
        let way = if self.first(cloth).center().x > from.x {
            Vec3::X
        } else {
            Vec3::NEG_X
        };
        let joint = Joint::new(Kind::Flag, from)
            .set(
                length * 0.13,
                way,
                length,
                Vec4::new(0.0, 0.0, 1.0, hz(0.9)),
            )
            .phase(from.x * 0.13)
            .parent(parent.unwrap_or(0));
        self.bind(cloth, joint);
    }

    /// Университеты: часы идут, купол обсерватории ищет звёзды, статуя иногда прыгает.
    fn academy(&mut self) {
        let clock = self.pick(&["white"], |i| {
            i.lo.y > 14.0 && i.flat().min_element() < 0.7 && i.size().y > 3.0
        });
        for clock in clock {
            let c = self.isles[clock].clone();
            for (rate, long, wide) in [(0.125, 0.86, 0.35), (0.0107, 0.55, 0.5)] {
                let at = c.center().with_z(c.hi.z + 0.15);
                let hand = self.add(Some(c.segment), spin(at, Vec3::NEG_Z, rate));
                let shape = Shape::Ball {
                    at: at + Vec3::Y * c.size().y * 0.25 * long,
                    radii: Vec3::new(wide * 0.6, c.size().y * 0.25 * long, 0.12),
                };
                self.extra(
                    hand,
                    c.segment,
                    shape,
                    Paint::new([35, 36, 40], Surface::SmoothPlastic),
                );
            }
        }
        let dome = self.pick(&["white"], |i| {
            i.lo.y > 14.0 && i.square() && i.flat().x > 8.0
        });
        if let Some(&dome) = dome.first() {
            let d = self.isles[dome].clone();
            let mut all = self.within(d.segment, d.lo, d.hi.with_y(d.hi.y + 3.0), 2.0);
            all.push(dome);
            all.sort_unstable();
            all.dedup();
            self.bind(&all, scan(d.center(), Vec3::Y, 0.046875, 1.1));
        }
        let statue = self.pick(&["metal"], |i| {
            i.slender(2.0) && i.size().y < 8.0 && i.lo.y < 5.0
        });
        for statue in statue {
            let s = self.isles[statue].clone();
            self.bind(&[statue], critter(s.foot(), s.size().y, 0, 1).ground());
        }
        let panels = self.pick(&["dark"], |i| {
            i.lo.y > 10.0 && i.flat().max_element() > 10.0
        });
        for (n, panel) in panels.into_iter().enumerate() {
            let p = self.isles[panel].clone();
            self.bind(
                &[panel],
                swing(p.center(), Vec3::X, 0.05, 0.125, 0.10).phase(n as f32 * 0.12),
            );
        }
    }

    fn props(&mut self) {
        match self.model.id.as_str() {
            "lamp" => {
                let all = self.pick(&["Metal"], |_| true);
                let light = self.pick(&["Light"], |_| true);
                let foot = Vec3::new(2.7, 0.0, 0.0);
                let stem = self.bind(&all, bend(foot, 21.0, 0.9, 0.25, 0.0));
                let at = self.first(&light).center();
                self.bind(&light, blink(at, Glow::Neon).parent(stem));
            }
            "trafficlight" => {
                for (key, from, to, flash) in [
                    ("Green", 0.0, 0.42, true),
                    ("Amber", 0.42, 0.52, false),
                    ("Red", 0.52, 1.0, false),
                ] {
                    let lamp = self.pick(&[key], |_| true);
                    let at = self.first(&lamp).center();
                    self.bind(&lamp, blink(at, Glow::Traffic(from, to, flash)));
                }
            }
            "trashbin" => {
                let lid = self.pick(&["Metal"], |i| i.lo.y > 2.0);
                let l = self.first(&lid);
                let back = Vec3::new(0.0, l.lo.y, l.lo.z);
                self.bind(&lid, swing(back, Vec3::NEG_X, 0.03, 0.25, 0.55));
            }
            "busstop" => {
                let sign = self.pick(&["Sign"], |_| true);
                let s = self.first(&sign);
                self.bind(&sign, burst(s.center(), Vec3::Y, 1.0, 0.15));
            }
            "bench" => {
                // доски пробегают волной
                for (n, board) in self.pick(&["Wood"], |_| true).into_iter().enumerate() {
                    let b = self.isles[board].clone();
                    let joint = bob(b.center(), Vec3::Y * 0.05, 0.5, 0.0).phase(n as f32 * 0.12);
                    self.bind(&[board], joint);
                }
            }
            "fountain" => self.fountain(&["Water"], 11.8, 8.0),
            id if id.starts_with("car_") => {
                // кабина отстаёт от кузова, колёса плющатся
                let cabin = self.pick(&["Paint", "Glass"], |i| i.lo.y > 2.4);
                let (lo, hi) = self.bounds(&cabin);
                let foot = ((lo + hi) / 2.0).with_y(lo.y);
                self.bind(&cabin, jiggle(foot, hi.y - lo.y, 0.05, 0.75, 0.22, 0.25));
                for (n, tire) in self.pick(&["Tire"], |_| true).into_iter().enumerate() {
                    let w = self.isles[tire].clone();
                    let joint = jiggle(w.foot(), w.size().y, 0.03, 1.0, 0.14, 0.0);
                    self.bind(&[tire], joint.phase(n as f32 * 0.1));
                }
            }
            _ => {}
        }
    }

    /// Струя пульсирует, капли летят по кругу в чашу.
    fn fountain(&mut self, keys: &[&str], from: f32, reach: f32) {
        let jets = self.pick(keys, |i| i.slender(1.2));
        for jet in jets {
            let j = self.isles[jet].clone();
            self.bind(&[jet], jiggle(j.foot(), j.size().y, 0.16, 1.5, 0.5, 0.15));
        }
        for bowl in self.pick(keys, |i| i.size().max_element() > 1.0) {
            let b = self.isles[bowl].clone();
            self.bind(
                &[bowl],
                bob(b.center(), Vec3::Y * 0.08, 0.75, 0.0).phase(bowl as f32 * 0.4),
            );
        }
        let paint = Paint::new(WATER, Surface::SmoothPlastic);
        let r = reach * 0.045;
        for n in 0..12 {
            let a = n as f32 / 12.0 * TAU;
            let out = Vec3::new(a.cos(), 0.0, a.sin()) * reach;
            let up = from * 0.75;
            self.toss(
                0,
                Vec3::Y * from,
                out + Vec3::Y * up,
                up + from - 1.6,
                Vec3::splat(r),
                1.6,
                (n * 5 % 12) as f32 / 12.0,
                paint,
            );
        }
    }
}

/// Игрушки и украшения: у каждой своя роль.
impl Rigger<'_> {
    fn skin(&mut self) {
        self.eyes();
        match self.model.id.as_str() {
            "prpoop" | "chpoop" => self.poop(),
            "prpiggy" => self.piggy(),
            "prbag" => self.bag(),
            "prvault" => self.vault(),
            "prgold" => self.gold(),
            "prpink" => self.pink(),
            "prtwist" => self.twist(),
            "prcrystal" => self.crystal(),
            "dcdollar" => {
                let coin = self.pick(&["accent", "trim"], |i| i.lo.y > 3.0);
                self.bind(&coin, burst(Vec3::ZERO, Vec3::Y, 1.0, 0.30));
            }
            "dccats" => {
                let cats = [0.0_f32, 6.8, -6.8];
                for (n, x) in cats.into_iter().enumerate() {
                    let cat = self.pick(&[], |i| {
                        i.key != "glow" && i.lo.y > 0.95 && i.flat().max_element() < 9.0 && {
                            let c = i.center().x;
                            cats.iter().all(|o| (c - x).abs() <= (c - o).abs())
                        }
                    });
                    let (_, hi) = self.bounds(&cat);
                    self.bind(
                        &cat,
                        critter(Vec3::new(x, 1.0, 0.0), hi.y - 1.0, n, 3).phase(n as f32 * 0.37),
                    );
                }
                for (n, love) in self.pick(&["glow"], |_| true).into_iter().enumerate() {
                    let at = self.isles[love].center();
                    let joint = Joint::new(Kind::Bob, at).set(
                        0.0,
                        Vec3::ZERO,
                        hz(0.8),
                        Vec4::new(0.22, 1.0, 0.5, 0.0),
                    );
                    self.bind(&[love], joint.phase(n as f32 * 0.3));
                }
            }
            "dcflags" => self.flags(),
            "dcneon" => {
                let bulbs = self.pick(&["light"], |_| true);
                self.chase(&bulbs, None);
                for (n, love) in self
                    .pick(&["glow"], |i| i.flat().x < 4.0)
                    .into_iter()
                    .enumerate()
                {
                    let at = self.isles[love].center();
                    let beat = self.add(Some(0), heart(at, 0.25).phase(n as f32 * 0.5));
                    self.bind(&[love], blink(at, Glow::Neon).parent(beat));
                }
            }
            "dcbow" => {
                let tails = self.pick(&["accent"], |i| i.lo.y < 1.0);
                for (n, tail) in tails.into_iter().enumerate() {
                    let t = self.isles[tail].clone();
                    self.bind(
                        &[tail],
                        swing(Vec3::new(0.0, 6.0, 0.4), Vec3::Z, 0.10, 0.4375, 0.35)
                            .phase(n as f32 * 0.5),
                    );
                    debug_assert!(t.hi.y > 5.0);
                }
                let loops = self.pick(&["accent", "trim"], |i| i.lo.y > 3.5);
                self.bind(
                    &loops,
                    jiggle(Vec3::new(0.0, 5.5, 0.0), 5.0, 0.05, 0.625, 0.30, 0.3),
                );
                let knot = self.pick(&["roof"], |i| i.lo.y > 4.0);
                self.bind(&knot, heart(Vec3::new(0.0, 6.5, 0.0), 0.14));
            }
            "dcorbs" | "dcorbg" => {
                let float = self.add(
                    Some(0),
                    bob(Vec3::new(0.0, 7.0, 0.0), Vec3::Y * 0.35, 0.3125, 0.02),
                );
                let turn = self.add(
                    Some(0),
                    spin(Vec3::new(0.0, 7.0, 0.0), Vec3::Y, 0.125).parent(float),
                );
                let lights = self.pick(&["light", "red"], |_| true);
                self.chase(&lights, Some(turn));
                for ball in self.pick(&["glow"], |_| true) {
                    let at = self.isles[ball].center();
                    self.bind(&[ball], blink(at, Glow::Neon).parent(turn));
                }
                let rest = self.pick(&["trim"], |i| i.lo.y > 4.0);
                for part in rest {
                    self.isles[part].joint = turn;
                }
            }
            "dcfount" => {
                let flowers = self.pick(&["accent", "grass"], |i| i.lo.y < 3.0);
                for (n, heap) in self.heaps(&flowers, 0.3).into_iter().enumerate() {
                    let (lo, hi) = self.bounds(&heap);
                    let foot = ((lo + hi) / 2.0).with_y(lo.y);
                    self.bind(
                        &heap,
                        jiggle(foot, hi.y - lo.y, 0.08, 0.5, 0.3, 0.15).phase(n as f32 * 0.3),
                    );
                }
                self.fountain(&["water"], 7.6, 3.6);
            }
            id if id.starts_with("kit") => self.kit(),
            _ => {}
        }
        // общее: блёстки, огни и сердечки, которым ничего не досталось
        for glow in self.pick(&["glow", "ring", "light", "red"], |_| true) {
            let g = self.isles[glow].clone();
            let small = g.size().max_element() < 4.5;
            let mut joint = blink(g.center(), if small { Glow::Sparkle } else { Glow::Neon });
            joint = joint.phase(glow as f32 * 0.37);
            self.bind(&[glow], joint);
        }
        self.plants();
        // всё мелкое на площадке, до чего не дошло дело, стоит на месте, а не прыгает с домом
        if self.rig.body == Body::Toy {
            let base = self.rig.base;
            let litter = self.pick(
                &[
                    "trim", "gold", "bill", "accent", "stone", "wood", "white", "leaves", "steel",
                ],
                |i| {
                    i.hi.y < base + 6.0
                        && i.center().with_y(0.0).length() > 14.5
                        && i.flat().max_element() < 9.0
                },
            );
            let mut calm = Vec::new();
            for (n, heap) in self.heaps(&litter, 0.2).into_iter().enumerate() {
                let (lo, hi) = self.bounds(&heap);
                let foot = ((lo + hi) / 2.0).with_y(lo.y);
                let money = heap
                    .iter()
                    .any(|&i| ["gold", "bill"].contains(&self.isles[i].key.as_str()));
                if money {
                    let joint =
                        jiggle(foot, hi.y - lo.y, 0.03, 0.5, 0.28, 0.0).phase(n as f32 * 0.23);
                    self.bind(&heap, joint.ground());
                } else {
                    calm.extend(heap);
                }
            }
            self.bind(&calm, Joint::new(Kind::Still, Vec3::ZERO).ground());
        }
    }

    /// Веки, ресницы и зрачки. Веко — оболочка глаза: шейдер срезает её снизу.
    fn eyes(&mut self) {
        for (side, sign) in [("l", 1.0), ("r", -1.0)] {
            let key = |name: &str| format!("{name}{side}");
            let lid = self.pick(&[&key("lid")], |_| true);
            let Some(&lid) = lid.first() else { continue };
            let l = self.isles[lid].clone();
            let shell = l.size() / 2.0;
            let eye = Joint::new(Kind::Lid, l.center()).set(sign, shell, 0.0, Vec4::ZERO);
            self.bind(&[lid], eye);
            let lash = self.pick(&[&key("lash")], |_| true);
            let (lo, hi) = self.bounds(&lash);
            let at = (lo + hi) / 2.0;
            self.bind(
                &lash,
                Joint::new(Kind::Lash, at).set(sign, Vec3::ZERO, 0.0, Vec4::ZERO),
            );
            let pupil = self.pick(&[&key("pup"), &key("spark")], |_| true);
            let white = self.pick(&["white"], |i| {
                (i.center() - l.center()).with_z(0.0).length() < 1.5
                    && i.size().y > l.size().y * 0.7
            });
            let ball = white
                .first()
                .map_or(l.center(), |&w| self.isles[w].center());
            let (lo, hi) = self.bounds(&pupil[..pupil.len().min(1)]);
            let ahead = (lo + hi) / 2.0 - ball;
            self.bind(
                &pupil,
                Joint::new(Kind::Pupil, ball).set(0.0, ahead, 0.0, Vec4::ZERO),
            );
        }
    }

    fn poop(&mut self) {
        // завиток на макушке отстаёт от головы
        let tip = self.pick(&["tip"], |_| true);
        let t = self.first(&tip);
        self.bind(
            &tip,
            swing(Vec3::new(0.0, t.lo.y, 2.0), Vec3::Z, 0.16, 0.3515625, 0.40),
        );
        // одна рука машет, другая упёрта в бок
        for (right, arm) in self
            .pick(&["wall"], |i| i.size().max_element() < 9.0)
            .into_iter()
            .map(|i| (self.isles[i].center().x > 0.0, i))
            .collect::<Vec<_>>()
        {
            let a = self.isles[arm].clone();
            let mut all = self.pick(&["white"], |i| {
                (i.center() - a.center()).length() < 6.5
                    && (i.center().x > 0.0) == right
                    && i.center().x.abs() > 12.0
            });
            all.push(arm);
            let (shoulder, angle, kick) = if right {
                (Vec3::new(a.lo.x, a.lo.y + 1.0, a.center().z), 0.16, 0.75)
            } else {
                (Vec3::new(a.hi.x, a.hi.y - 0.5, a.center().z), 0.10, 0.25)
            };
            self.bind(&all, swing(shoulder, Vec3::Z, angle, 0.5, kick));
        }
        let mouth = self.pick(&["dark"], |i| i.size().x > 7.0);
        let tongue = self.pick(&["accent"], |i| {
            i.hi.y < self.first(&mouth).hi.y && i.lo.y > 10.0
        });
        let m = self.first(&mouth);
        let talk = self.bind(&mouth, jiggle(m.top(), m.size().y, 0.10, 0.4375, 0.45, 0.0));
        let t = self.first(&tongue);
        self.bind(
            &tongue,
            bob(t.center(), Vec3::new(0.35, 0.0, 0.0), 0.875, 0.05).parent(talk),
        );
        self.brows();
        self.cheeks();
        // сливки стекают и подтягиваются
        for (n, drip) in self
            .pick(&["trim"], |i| i.lo.y > 15.0)
            .into_iter()
            .enumerate()
        {
            let d = self.isles[drip].clone();
            self.bind(
                &[drip],
                jiggle(d.top(), d.size().y, 0.10, 0.25, 0.35, 0.0).phase(n as f32 * 0.17),
            );
        }
        let own = self.model.id == "prpoop";
        let color = if own {
            [206, 226, 150]
        } else {
            [248, 240, 230]
        };
        for (n, x) in [(0, -13.0), (1, 13.0), (2, 2.0)] {
            // душок: завитки поднимаются по бокам
            let y = if n == 2 { 47.0 } else { 36.0 };
            self.whiff(Vec3::new(x, y, 6.0), color, n);
        }
        if own {
            // две мухи кружат наперегонки
            for (n, (r, y, rate)) in [(17.0, 36.0, 0.296875), (15.0, 41.0, -0.234375)]
                .into_iter()
                .enumerate()
            {
                let orbit = self.add(
                    Some(0),
                    Joint {
                        a: rate,
                        ..spin(Vec3::new(0.0, y, 0.0), Vec3::Y, 0.25)
                    },
                );
                let at = Vec3::new(r, y, 0.0);
                let fly = self.add(
                    Some(0),
                    bob(at, Vec3::Y * 2.2, 0.8125 + n as f32 * 0.25, 0.0).parent(orbit),
                );
                self.extra(
                    fly,
                    0,
                    Shape::Ball {
                        at,
                        radii: Vec3::new(0.8, 0.8, 1.1),
                    },
                    Paint::new([30, 30, 36], Surface::SmoothPlastic),
                );
                for side in [-1.0, 1.0] {
                    let wing = Shape::Ball {
                        at: at + Vec3::new(side * 0.8, 0.8, 0.0),
                        radii: Vec3::new(0.9, 0.18, 0.55),
                    };
                    self.extra(
                        fly,
                        0,
                        wing,
                        Paint::new([225, 240, 255], Surface::SmoothPlastic),
                    );
                }
            }
        }
    }

    fn whiff(&mut self, from: Vec3, color: Rgb, n: usize) {
        let puff = Joint::new(Kind::Puff, from)
            .set(1.6, Vec3::new(0.0, 15.0, 1.0), 4.0, Vec4::ZERO)
            .phase(n as f32 / 3.0);
        let id = self.add(Some(0), puff);
        // змейка из трёх шариков, а не яйцо
        for (dx, dy, r) in [(0.7, 1.7, 0.7), (-0.5, 0.2, 1.0), (0.6, -1.3, 0.8)] {
            let shape = Shape::Ball {
                at: from + Vec3::new(dx, dy, 0.0),
                radii: Vec3::new(r, r * 1.2, r),
            };
            self.extra(id, 0, shape, Paint::new(color, Surface::SmoothPlastic));
        }
    }

    fn brows(&mut self) {
        let lids = self
            .isles
            .iter()
            .filter(|i| i.key.starts_with("lid"))
            .map(|i| i.hi.y)
            .fold(0.0, f32::max);
        for (n, brow) in self
            .pick(&["dark"], |i| {
                i.lo.y > lids - 1.0 && i.size().x > 2.0 && i.size().x < 6.0
            })
            .into_iter()
            .enumerate()
        {
            let b = self.isles[brow].clone();
            self.bind(
                &[brow],
                swing(b.center(), Vec3::Z, 0.10, 0.1875, 0.30).phase(n as f32 * 0.5),
            );
        }
    }

    fn cheeks(&mut self) {
        for cheek in self.pick(&["accent", "blush"], |i| {
            i.center().x.abs() > 5.0 && i.lo.y > 10.0 && i.size().x > 2.5 && i.size().z < 2.5
        }) {
            let c = self.isles[cheek].clone();
            self.bind(&[cheek], bob(c.center(), Vec3::ZERO, 0.3515625, 0.14));
        }
    }

    fn piggy(&mut self) {
        for (key, sign) in [("earl", 1.0), ("earr", -1.0)] {
            let ear = self.pick(&[key], |_| true);
            let e = self.first(&ear);
            let root = Vec3::new(
                if sign > 0.0 {
                    e.lo.x + 1.0
                } else {
                    e.hi.x - 1.0
                },
                e.lo.y + 1.0,
                e.center().z,
            );
            self.bind(
                &ear,
                swing(root, Vec3::Z, 0.12, 0.3515625, 0.55 * sign).phase(sign * 0.12),
            );
        }
        let tail = self.pick(&["tail"], |_| true);
        let t = self.first(&tail);
        self.bind(&tail, burst(t.center().with_z(t.hi.z), Vec3::Z, 2.0, 0.5));
        let coin = self.pick(&["coin"], |_| true);
        let (lo, hi) = self.bounds(&coin);
        let at = (lo + hi) / 2.0;
        let joint = Joint::new(Kind::Coin, at).set(hi.y - lo.y + 1.5, Vec3::Y, 0.0, Vec4::ZERO);
        self.bind(&coin, joint);
        // пятачок принюхивается
        let snout = self.pick(&["wall", "accent", "dark"], |i| {
            i.lo.z > 12.8 && i.lo.y > 9.0 && i.hi.y < 20.5 && i.center().x.abs() < 3.0
        });
        let sniff = Joint::new(Kind::Bob, Vec3::new(0.0, 14.6, 14.0)).set(
            0.45,
            Vec3::Z,
            hz(0.8),
            Vec4::new(0.06, 1.0, 0.10, 0.0),
        );
        self.bind(&snout, sniff);
        let mouth = self.pick(&["dark"], |i| i.size().x > 10.0 && i.lo.y > 7.0);
        for mouth in mouth {
            let m = self.isles[mouth].clone();
            self.bind(
                &[mouth],
                jiggle(m.top(), m.size().y, 0.08, 0.4375, 0.40, 0.0),
            );
        }
        self.brows();
        self.cheeks();
        let base = self.rig.base;
        // клумбы у входа — на земле
        for heap in self.heaps(
            &self.pick(&["accent", "leaves"], |i| {
                i.hi.y < base + 3.5 && i.lo.z > 10.0
            }),
            0.4,
        ) {
            let (lo, hi) = self.bounds(&heap);
            let foot = ((lo + hi) / 2.0).with_y(lo.y);
            self.bind(
                &heap,
                jiggle(foot, hi.y - lo.y, 0.05, 0.5, 0.18, 0.2).ground(),
            );
        }
    }

    fn bag(&mut self) {
        // хохолок и бант
        let tuft = self.pick(&["tip"], |i| i.lo.y > 20.0);
        let (lo, hi) = self.bounds(&tuft);
        self.bind(
            &tuft,
            jiggle(Vec3::Y * lo.y, hi.y - lo.y, 0.07, 0.3515625, 0.30, 0.9),
        );
        let bow = self.pick(&["trim"], |i| i.lo.y > 20.0 && i.flat().x < 9.0);
        self.bind(
            &bow,
            swing(Vec3::new(0.0, 26.5, 7.5), Vec3::Z, 0.10, 0.4375, 0.30),
        );
        let badge = self.pick(&["accent", "trim", "white"], |i| {
            i.lo.z > 15.0 && i.center().x.abs() < 1.5 && i.lo.y > 4.0
        });
        self.bind(&badge, heart(Vec3::new(0.0, 10.2, 17.0), 0.10));
        self.cheeks();
        // монеты и купюры лежат кучками
        let base = self.rig.base;
        let money = self.pick(&["gold", "bill", "white"], |i| {
            i.hi.y < base + 5.0 && i.lo.y > base - 0.3
        });
        for (n, heap) in self.heaps(&money, 0.1).into_iter().enumerate() {
            let (lo, hi) = self.bounds(&heap);
            let foot = ((lo + hi) / 2.0).with_y(lo.y);
            self.bind(
                &heap,
                jiggle(foot, hi.y - lo.y, 0.04, 0.5, 0.35, 0.0)
                    .phase(n as f32 * 0.19)
                    .ground(),
            );
        }
        // из горловины выпрыгивают монеты и купюры
        for n in 0..7 {
            let a = n as f32 / 7.0 * TAU + 0.4;
            let speed = Vec3::new(a.cos() * 17.0, 20.0, a.sin() * 17.0);
            let bill = n % 3 == 2;
            let (radii, paint) = if bill {
                (
                    Vec3::new(1.6, 0.16, 0.9),
                    Paint::new([118, 182, 104], Surface::SmoothPlastic),
                )
            } else {
                (Vec3::new(0.95, 0.95, 0.25), Paint::new(COIN, Surface::Foil))
            };
            self.toss(
                0,
                Vec3::Y * 31.0,
                speed,
                50.0,
                radii,
                4.0,
                n as f32 * 0.43,
                paint,
            );
        }
    }

    fn vault(&mut self) {
        let wheel = self.pick(&["wheel"], |_| true);
        let door = self.pick(&["door"], |_| true);
        let hinge = Vec3::new(5.6, 9.1, 8.6);
        let door = self.bind(
            &door,
            Joint::new(Kind::Door, hinge).set(0.62, Vec3::Y, 0.0, Vec4::ZERO),
        );
        let (lo, hi) = self.bounds(&wheel);
        let turn = Joint::new(Kind::Wheel, (lo + hi) / 2.0).set(0.0, Vec3::Z, 0.0, Vec4::ZERO);
        self.bind(&wheel, turn.parent(door));
        // корона с монетой на куполе плывёт по кругу
        let crown = self.pick(&["accent", "white"], |i| i.lo.y > 28.0);
        self.bind(&crown, spin(Vec3::new(0.0, 28.3, -4.0), Vec3::Y, 0.0625));
        let ring = self.pick(&["glow"], |i| i.lo.y > 23.0 && i.hi.y < 27.0);
        self.chase(&ring, None);
        // из кранов льются монеты
        let paint = Paint::new(COIN, Surface::Foil);
        for key in ["spoutl", "spoutr"] {
            let spout = self.pick(&[key], |_| true);
            let s = self.first(&spout);
            self.bind(&spout, jiggle(s.foot(), s.size().y, 0.06, 2.0, 0.2, 0.0));
            for n in 0..4 {
                let from = Vec3::new(s.center().x, s.lo.y + 0.4, s.center().z);
                let side = (n as f32 - 1.5) * 0.7;
                self.toss(
                    0,
                    from,
                    Vec3::new(side, 0.4, 0.2),
                    4.2,
                    Vec3::new(0.62, 0.62, 0.2),
                    1.0,
                    n as f32 * 0.25,
                    paint,
                );
            }
            for n in 0..2 {
                // всплески
                let from = Vec3::new(s.center().x, 5.0, s.center().z);
                let side = if n == 0 { 2.2 } else { -2.2 };
                self.toss(
                    0,
                    from,
                    Vec3::new(side, 3.4, 1.0),
                    3.6,
                    Vec3::new(0.4, 0.4, 0.15),
                    0.8,
                    n as f32 * 0.5,
                    paint,
                );
            }
        }
        let gold = self.pick(&["gold"], |i| i.lo.y < 6.0 && i.size().max_element() < 7.0);
        for (n, heap) in self.heaps(&gold, 0.1).into_iter().enumerate().take(12) {
            let (lo, hi) = self.bounds(&heap);
            let foot = ((lo + hi) / 2.0).with_y(lo.y);
            self.bind(
                &heap,
                jiggle(foot, hi.y - lo.y, 0.02, 0.5, 0.18, 0.0)
                    .phase(n as f32 * 0.23)
                    .ground(),
            );
        }
    }

    fn gold(&mut self) {
        // ярусы наверху складываются друг в друга, как подзорная труба
        let mut below = 0;
        let mut tiers = Vec::new();
        for (from, to, foot) in [(9.3, 17.0, 9.6), (17.0, 24.0, 17.4), (24.0, 37.0, 24.2)] {
            let tier = self.pick(&[], |i| {
                Some(i.segment) == self.top
                    && i.key != "glow"
                    && i.lo.y > from
                    && i.lo.y < to
                    && i.hi.y < 38.0
            });
            let joint = jiggle(Vec3::Y * foot, 8.0, 0.02, 0.375, 0.17, 0.25)
                .parent(below)
                .phase(tiers.len() as f32 * -0.05);
            below = self.bind(&tier, joint);
            tiers.push(below);
        }
        for (n, globe) in self
            .pick(&["glow"], |i| i.segment == 0)
            .into_iter()
            .enumerate()
        {
            let at = self.isles[globe].center();
            let swell = self.add(Some(0), heart(at, 0.2).phase(n as f32 * 0.5));
            self.bind(&[globe], blink(at, Glow::Neon).parent(swell));
        }
        let rings = self.pick(&["glow"], |i| i.size().max_element() > 10.0);
        for (n, ring) in rings.into_iter().enumerate() {
            let at = self.isles[ring].center();
            let parent = if n == 0 { 0 } else { tiers[(n - 1).min(1)] };
            self.bind(&[ring], blink(at, Glow::Chase(n, 3)).parent(parent));
        }
        // шпиль гнётся, монета на нём крутится целиком: диск вместе со знаком
        let spire = self.pick(&[], |i| {
            Some(i.segment) == self.top && i.lo.y > 24.0 && i.lo.y < 36.0 && i.hi.y > 38.0
        });
        let s = self.first(&spire);
        let stem = self.bind(
            &spire,
            bend(s.foot(), s.size().y, 0.5, 0.3125, 0.0).parent(below),
        );
        let sign = self.pick(&[], |i| Some(i.segment) == self.top && i.lo.y > 36.0);
        let (lo, hi) = self.bounds(&sign);
        self.bind(
            &sign,
            burst((lo + hi) / 2.0, Vec3::Y, 1.0, 0.35).parent(stem),
        );
        let bulbs = self.pick(&["glow"], |i| {
            Some(i.segment) == self.top && i.size().max_element() < 2.0
        });
        self.chase(&bulbs, Some(below));
    }

    fn pink(&mut self) {
        // сердечки на этажах бьются волной снизу вверх
        for (n, love) in self
            .pick(&["accent"], |i| {
                i.lo.y > 1.0 && i.size().max_element() < 2.0 && i.lo.z > 11.0
            })
            .into_iter()
            .enumerate()
        {
            let at = self.isles[love].center();
            self.bind(
                &[love],
                heart(at, 0.35).phase(at.y * 0.04 + n as f32 * 0.02),
            );
        }
        let love = self.pick(&["accent"], |i| {
            Some(i.segment) == self.top && i.lo.y > 6.5 && i.lo.z > 11.0
        });
        if !love.is_empty() {
            let (lo, hi) = self.bounds(&love);
            self.bind(&love, heart((lo + hi) / 2.0, 0.16));
        }
        let big = self.pick(&["glow"], |i| {
            Some(i.segment) == self.top && i.size().y > 6.0
        });
        for big in big {
            let b = self.isles[big].clone();
            let turn = self.add(Some(b.segment), burst(b.foot(), Vec3::Y, 1.0, 0.25));
            let beat = self.add(Some(b.segment), heart(b.foot(), 0.13).parent(turn));
            self.bind(&[big], blink(b.center(), Glow::Neon).parent(beat));
        }
    }

    fn twist(&mut self) {
        let ball = self.pick(&["white"], |i| Some(i.segment) == self.top && i.lo.y > 15.0);
        let b = self.first(&ball);
        let bounce = self.bind(&ball, jiggle(b.foot(), 18.0, 0.05, 0.4375, 0.20, 1.2));
        let mast = self.pick(&["steel", "accent"], |i| {
            Some(i.segment) == self.top && i.lo.y > 20.0
        });
        let (lo, _) = self.bounds(&mast);
        let stem = self.bind(
            &mast,
            bend(Vec3::Y * lo.y, 12.0, 1.3, 0.4375, 0.0).parent(bounce),
        );
        for light in self.pick(&["light"], |i| Some(i.segment) == self.top) {
            let at = self.isles[light].center();
            self.bind(&[light], blink(at, Glow::Beacon).parent(stem));
        }
        let bulbs = self.pick(&["glow"], |i| {
            Some(i.segment) == self.top && i.size().max_element() < 2.0
        });
        self.chase(&bulbs, None);
        for (n, bit) in self
            .pick(&["accent"], |i| i.segment == 0 && i.size().y < 0.6)
            .into_iter()
            .enumerate()
        {
            let at = self.isles[bit].center();
            self.bind(
                &[bit],
                bob(at, Vec3::Y * 0.12, 0.75, 0.0).phase(n as f32 * 0.2),
            );
        }
    }

    fn crystal(&mut self) {
        // кристалл медленно плывёт и пульсирует, вокруг него кольцо
        let gem = self.pick(&["glass", "glow"], |i| {
            Some(i.segment) == self.top && i.lo.y > 13.1 && i.size().y > 10.0
        });
        let (lo, hi) = self.bounds(&gem);
        let foot = Vec3::Y * lo.y;
        self.bind(&gem, jiggle(foot, hi.y - lo.y, 0.030, 0.3125, 0.12, 0.5));
        let ring = self.pick(&["ring"], |_| true);
        let (lo, hi) = self.bounds(&ring);
        let at = ((lo + hi) / 2.0).with_x(0.0).with_z(0.0);
        let float = self.add(self.top, bob(at, Vec3::Y * 0.7, 0.25, 0.0));
        self.bind(&ring, spin(at, Vec3::Y, 0.125).parent(float));
        for light in self.pick(&["light"], |_| true) {
            let l = self.isles[light].clone();
            self.bind(&[light], blink(l.center(), Glow::Sparkle).parent(float));
        }
        // друзы у входа переливаются
        for (n, gem) in self
            .pick(&["glass"], |i| {
                i.segment == 0 && i.flat().max_element() < 5.0 && i.lo.z > 15.0
            })
            .into_iter()
            .enumerate()
        {
            let g = self.isles[gem].clone();
            self.bind(
                &[gem],
                jiggle(g.foot(), g.size().y, 0.05, 0.5, 0.16, 0.0)
                    .phase(n as f32 * 0.21)
                    .ground(),
            );
        }
    }

    fn flags(&mut self) {
        let poles = [-6.5_f32, 0.0, 6.5];
        let cloths = self.pick(&["accent", "trim", "wall"], |i| i.flat().x > 3.0);
        for heap in self.heaps(&cloths, -0.2) {
            let (lo, hi) = self.bounds(&heap);
            // полотно крепится краем к ближайшему древку
            let gap = |x: f32| poles.iter().map(|p| (p - x).abs()).fold(f32::MAX, f32::min);
            let (edge, y) = (
                if gap(lo.x) < gap(hi.x) { lo.x } else { hi.x },
                (lo.y + hi.y) / 2.0,
            );
            self.flag(&heap, Vec3::new(edge, y, 0.0), hi.x - lo.x, None);
        }
        for (n, bit) in self
            .pick(&["accent", "trim"], |i| i.flat().x < 1.5)
            .into_iter()
            .enumerate()
        {
            let b = self.isles[bit].clone();
            self.bind(
                &[bit],
                swing(b.top(), Vec3::X, 0.35, 0.625, 0.5)
                    .phase(b.center().x * 0.06 + n as f32 * 0.01),
            );
        }
    }

    /// Набор серии: четыре фонаря по углам и стела.
    fn kit(&mut self) {
        for (n, (x, z)) in [(29.5, 29.5), (-29.5, 29.5), (29.5, -29.5), (-29.5, -29.5)]
            .into_iter()
            .enumerate()
        {
            let near = |i: &Isle| (i.center().x - x).abs() < 3.0 && (i.center().z - z).abs() < 3.0;
            let post = self.pick(&["roof", "trim"], near);
            let foot = Vec3::new(x, 0.0, z);
            let stem = self.bind(&post, bend(foot, 14.0, 0.8, 0.28125, 0.0).ground());
            for lamp in self.pick(&["glow", "light"], near) {
                let at = self.isles[lamp].center();
                self.bind(
                    &[lamp],
                    blink(at, Glow::Neon).parent(stem).phase(n as f32 * 0.25),
                );
            }
            let basket = self.pick(&[], near);
            if !basket.is_empty() {
                let (lo, hi) = self.bounds(&basket);
                let hook = ((lo + hi) / 2.0).with_y(hi.y);
                self.bind(
                    &basket,
                    swing(hook, Vec3::Z, 0.12, 0.4375, 0.35)
                        .parent(stem)
                        .phase(n as f32 * 0.2),
                );
            }
        }
        let strip = self.pick(&["glow"], |_| true);
        for strip in strip {
            let at = self.isles[strip].center();
            self.bind(&[strip], blink(at, Glow::Neon).ground());
        }
        let stele = self.pick(&[], |i| i.lo.y > 0.4);
        let (lo, hi) = self.bounds(&stele);
        let foot = ((lo + hi) / 2.0).with_y(lo.y);
        self.bind(
            &stele,
            jiggle(foot, hi.y - lo.y, 0.02, 0.4375, 0.14, 0.35).ground(),
        );
        let rest = self.pick(&[], |_| true);
        self.bind(&rest, Joint::new(Kind::Still, Vec3::ZERO).ground());
    }

    /// Бегущие огни по кругу: порядок — по углу вокруг общей середины.
    fn chase(&mut self, lights: &[usize], parent: Option<u8>) {
        if lights.is_empty() {
            return;
        }
        let (lo, hi) = self.bounds(lights);
        let mid = (lo + hi) / 2.0;
        let flat = (hi - lo).y > (hi - lo).z;
        let mut order: Vec<_> = lights
            .iter()
            .map(|&i| {
                let d = self.isles[i].center() - mid;
                (if flat { d.y.atan2(d.x) } else { d.z.atan2(d.x) }, i)
            })
            .collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        let count = order.len();
        for (n, (_, light)) in order.into_iter().enumerate() {
            let at = self.isles[light].center();
            // три огня подряд горят, волна обходит круг трижды
            let joint = blink(at, Glow::Chase(n * 3 % count.max(1), count));
            self.bind(&[light], joint.parent(parent.unwrap_or(0)));
        }
    }
}

/// Семейство вида: имя без номера.
fn family(id: &str) -> &str {
    id.trim_end_matches(|c: char| c.is_ascii_digit())
}

fn body(id: &str) -> Body {
    match id {
        "prpoop" | "chpoop" | "prpiggy" | "prbag" => Body::Toy,
        "prtwist" | "prgold" | "prpink" | "prcrystal" | "prvault" => Body::Jelly,
        // котики и набор двигаются каждый сам
        "dccats" => Body::Still,
        "dcfount" | "bench" | "busstop" | "trashbin" | "fountain" | "lamp" | "trafficlight"
        | "bush" => Body::Prop,
        "townhouses" | "cottage" | "wooden" | "mansard" | "villa" | "mansion" | "terracotta"
        | "ecohouse" | "farm_barn" | "farm_green" | "farm_modern" | "wood_hut" => Body::House,
        _ if id.starts_with("kit") || id.starts_with("tree") => Body::Still,
        _ if id.starts_with("dc") || id == "inkprim" => Body::Deco,
        _ if id.starts_with("car_") => match id {
            "car_garage" | "car_show" | "car_lot" => Body::Shop,
            "car_plant" => Body::Works,
            _ => Body::Car,
        },
        _ if id.starts_with("s_") || id.starts_with("gas_") => Body::Shop,
        _ if ["wood_", "mine_", "q_", "f_", "log_"]
            .iter()
            .any(|p| id.starts_with(p)) =>
        {
            Body::Works
        }
        _ => match family(id) {
            "h" | "acad" => Body::House,
            "farm" | "fore" | "mine" | "quar" | "oilw" | "fact" | "food" | "dair" | "meat"
            | "conf" | "drin" | "petr" | "tech" => Body::Works,
            _ => Body::Tower,
        },
    }
}

/// Номера суставов вершин: по уровням, частям и вершинам; пустой список — сустава нет ни у одной.
pub type Marks = Vec<Vec<u8>>;

fn marks(parts: &[Part], isles: &[Isle]) -> Marks {
    let mut out: Marks = parts.iter().map(|_| Vec::new()).collect();
    for isle in isles.iter().filter(|i| i.joint != 0) {
        let part = &mut out[isle.part];
        part.resize(parts[isle.part].points.len(), 0);
        for &i in &isle.points {
            part[i as usize] = isle.joint;
        }
    }
    out
}

/// Разметить вид. `levels` — уровни от подробного к дальнему; правила смотрят на первый непустой,
/// остальные повторяют его.
pub fn build(catalog: &Catalog, model: &Model, levels: &[Vec<Part>]) -> (Rig, Vec<Marks>) {
    let names = catalog.slot_names();
    let mut all: Vec<Vec<Isle>> = levels.iter().map(|parts| isles(parts, &names)).collect();
    let Some(first) = all.iter().position(|l| !l.is_empty()) else {
        let marks = levels.iter().map(|p| marks(p, &[])).collect();
        return (Rig::default(), marks);
    };
    let count = model.stack.len();
    let mids = (0..count)
        .filter(|&i| i > 0 && i + 1 < count || model.stack[i].repeats())
        .collect();
    let mut rigger = Rigger {
        model,
        isles: std::mem::take(&mut all[first]),
        rig: Rig {
            body: body(&model.id),
            joints: vec![Joint::default()],
            ..Rig::default()
        },
        top: (count > 1).then(|| count - 1),
        mids,
    };
    rigger.rules();
    rigger.outline();
    let Rigger { isles, rig, .. } = rigger;
    for next in all.iter_mut().skip(first + 1) {
        follow(next, &isles);
    }
    all[first] = isles;
    let marks = levels.iter().zip(&all).map(|(p, i)| marks(p, i)).collect();
    (rig, marks)
}

impl Rigger<'_> {
    fn rules(&mut self) {
        let body = self.rig.body;
        let id = self.model.id.as_str();
        let skin = body == Body::Toy
            || body == Body::Jelly
            || id.starts_with("dc")
            || id.starts_with("kit")
            || id == "inkprim";
        self.ground();
        if skin {
            self.skin();
            return;
        }
        if body == Body::Prop || body == Body::Car {
            self.props();
            self.plants();
            self.signs();
            return;
        }
        self.plants();
        self.vehicles();
        self.masts();
        self.chimneys();
        if family(id) == "acad" {
            self.academy();
        }
        if body == Body::Shop {
            self.trade();
        }
        if body == Body::Works
            || body == Body::House && (id.starts_with("farm") || id.starts_with("wood"))
        {
            self.industry();
            self.fans();
            self.tanks();
        }
        self.rooftops();
        self.homes();
        self.signs();
        self.windows();
    }

    /// Чёрный контур двигается вместе с тем, что он обводит.
    fn outline(&mut self) {
        for i in 0..self.isles.len() {
            if !self.isles[i].ink() {
                continue;
            }
            let ink = &self.isles[i];
            let key = &ink.key[3..];
            let best = self
                .isles
                .iter()
                .filter(|o| {
                    !o.ink()
                        && o.segment == ink.segment
                        && (key.is_empty()
                            || o.key == key
                            || !self.isles.iter().any(|k| k.key == key))
                        && !o.key.starts_with("lid")
                        && !o.key.starts_with("lash")
                })
                .min_by(|a, b| a.apart(ink).total_cmp(&b.apart(ink)));
            self.isles[i].joint = best.map_or(0, |b| b.joint);
        }
    }
}

/// Упрощённая модель: кусок получает сустав похожего куска подробной.
fn follow(far: &mut [Isle], near: &[Isle]) {
    for isle in far {
        let size = isle.size().max_element();
        let best = near
            .iter()
            .filter(|o| o.segment == isle.segment && o.key == isle.key)
            .min_by(|a, b| a.apart(isle).total_cmp(&b.apart(isle)));
        if let Some(best) = best
            && best.apart(isle) < size * 0.9 + 1.0
        {
            isle.joint = best.joint;
        }
    }
}

#[cfg(test)]
#[path = "rig_tests.rs"]
mod tests;
