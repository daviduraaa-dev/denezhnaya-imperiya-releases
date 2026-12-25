//! Столкновения персонажа. В Roblox их считал движок по деталям; здесь мир описан тремя слоями:
//! - земля и дно воды — по тем же формулам, по которым строится рельеф ([`ground::land_height`]), и горы;
//! - плиты, мосты и всё, что в плане города задано коробкой, — повёрнутые коробки [`Obb`];
//! - модели (дома, деревья, фонари, машины) — сетка высот клетки города с шагом 1 стад: в каждой
//!   ячейке нижний и верхний край треугольников модели. Под кроной дерева и козырьком, где низ выше
//!   головы, пройти можно; сквозь стену — нет.
//!
//! Сетки строятся в фоне только вокруг персонажа. Провалиться нельзя: ниже земли персонаж не опускается
//! никогда, в воде он плывёт у поверхности.

use bevy::math::{Vec2, Vec3};
use di_core::country::Water;

use crate::city::{
    catalog::Catalog,
    ground::{WATER_LEVEL, land_height},
    models::Library,
    plan::{CityPlan, Items, Solid},
};

/// Рост персонажа (R15 в Roblox — около 5 стад), стады.
pub const HEIGHT: f32 = 5.2;
pub const RADIUS: f32 = 1.1;
/// На такую высоту персонаж шагает без прыжка (бордюр, ступенька, фундамент).
pub const STEP: f32 = 2.1;
/// Скорость ходьбы и прыжок — как у персонажа Roblox по умолчанию (WalkSpeed 16, JumpPower 50).
pub const WALK: f32 = 16.0;
pub const JUMP: f32 = 50.0;
pub const GRAVITY: f32 = 196.2;
/// В воде ноги на столько ниже поверхности: голова над водой.
const SWIM_DEPTH: f32 = 3.6;
const SWIM_SPEED: f32 = 0.55;
/// Шаг сетки высот, стады.
const FINE: f32 = 1.0;
/// Тоньше этого коробки (разметка, швы) не мешают: через них перешагивают.
const THIN: f32 = 0.35;
/// Шаг расчёта: больший кадр делится.
const SUBSTEP: f32 = 1.0 / 120.0;

/// Повёрнутая вокруг вертикали коробка.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Obb {
    pub center: Vec3,
    pub half: Vec3,
    cos: f32,
    sin: f32,
}

impl Obb {
    pub fn new(center: Vec3, half: Vec3, yaw: f32) -> Self {
        let (sin, cos) = yaw.sin_cos();
        Self {
            center,
            half: half.abs(),
            cos,
            sin,
        }
    }

    pub fn top(&self) -> f32 {
        self.center.y + self.half.y
    }

    pub fn bottom(&self) -> f32 {
        self.center.y - self.half.y
    }

    /// Точка в осях коробки (вид сверху).
    fn local(&self, p: Vec2) -> Vec2 {
        let d = p - Vec2::new(self.center.x, self.center.z);
        Vec2::new(
            d.x * self.cos - d.y * self.sin,
            d.x * self.sin + d.y * self.cos,
        )
    }

    fn world(&self, v: Vec2) -> Vec2 {
        Vec2::new(
            v.x * self.cos + v.y * self.sin,
            -v.x * self.sin + v.y * self.cos,
        )
    }

    /// Насколько вытолкнуть круг из коробки сверху; `None` — не пересекаются.
    fn push(&self, p: Vec2, r: f32) -> Option<Vec2> {
        let l = self.local(p);
        let h = Vec2::new(self.half.x, self.half.z);
        let q = l.clamp(-h, h);
        let d = l - q;
        let len = d.length();
        if len >= r {
            return None;
        }
        let out = if len > 1e-5 {
            d / len * (r - len)
        } else {
            // центр внутри: наружу по ближайшей стороне
            let gap = h - l.abs();
            if gap.x < gap.y {
                Vec2::new((gap.x + r) * l.x.signum(), 0.0)
            } else {
                Vec2::new(0.0, (gap.y + r) * l.y.signum())
            }
        };
        Some(self.world(out))
    }

    fn overlaps(&self, p: Vec2, r: f32) -> bool {
        let l = self.local(p);
        let h = Vec2::new(self.half.x, self.half.z);
        (l - l.clamp(-h, h)).length() < r
    }

    /// Доля отрезка до входа в коробку.
    fn ray(&self, from: Vec3, to: Vec3) -> Option<f32> {
        let a = self.local(Vec2::new(from.x, from.z));
        let b = self.local(Vec2::new(to.x, to.z));
        let start = Vec3::new(a.x, from.y - self.center.y, a.y);
        let step = Vec3::new(b.x - a.x, to.y - from.y, b.y - a.y);
        let (mut enter, mut leave) = (0.0f32, 1.0f32);
        for axis in 0..3 {
            let (s, d, h) = (start[axis], step[axis], self.half[axis]);
            if d.abs() < 1e-6 {
                if s.abs() > h {
                    return None;
                }
                continue;
            }
            let (t0, t1) = ((-h - s) / d, (h - s) / d);
            enter = enter.max(t0.min(t1));
            leave = leave.min(t0.max(t1));
            if enter > leave {
                return None;
            }
        }
        Some(enter)
    }
}

/// Сетка высот моделей одной клетки города.
#[derive(Clone, Debug)]
pub struct Field {
    /// Угол клетки (меньшие x и z).
    pub corner: Vec2,
    pub side: usize,
    /// Низ и верх треугольников в ячейке; пустая — `(MAX, MIN)`.
    spans: Vec<(f32, f32)>,
}

impl Field {
    fn new(corner: Vec2, size: f32) -> Self {
        let side = (size / FINE).ceil() as usize;
        Self {
            corner,
            side,
            spans: vec![(f32::MAX, f32::MIN); side * side],
        }
    }

    fn index(&self, x: i32, z: i32) -> Option<usize> {
        let side = self.side as i32;
        (x >= 0 && z >= 0 && x < side && z < side).then(|| z as usize * self.side + x as usize)
    }

    /// Ячейки, задетые кругом, с их серединами.
    fn near(&self, p: Vec2, r: f32) -> impl Iterator<Item = (Vec2, (f32, f32))> + '_ {
        let l = (p - self.corner) / FINE;
        let reach = (r / FINE).ceil() as i32 + 1;
        let (cx, cz) = (l.x.floor() as i32, l.y.floor() as i32);
        (cz - reach..=cz + reach)
            .flat_map(move |z| (cx - reach..=cx + reach).map(move |x| (x, z)))
            .filter_map(move |(x, z)| {
                let span = self.spans[self.index(x, z)?];
                (span.1 > f32::MIN).then(|| {
                    let lo = self.corner + Vec2::new(x as f32, z as f32) * FINE;
                    (lo, span)
                })
            })
            .filter(move |(lo, _)| {
                let q = p.clamp(*lo, *lo + Vec2::splat(FINE));
                q.distance(p) < r
            })
    }

    /// Треугольник: в каждой задетой ячейке расширить её высоты.
    fn triangle(&mut self, t: [Vec3; 3]) {
        let flat = t.map(|p| Vec2::new(p.x, p.z) - self.corner);
        let lo = flat[0].min(flat[1]).min(flat[2]) / FINE;
        let hi = flat[0].max(flat[1]).max(flat[2]) / FINE;
        let side = self.side as i32;
        let (x0, z0) = ((lo.x.floor() as i32).max(0), (lo.y.floor() as i32).max(0));
        let (x1, z1) = (
            (hi.x.floor() as i32).min(side - 1),
            (hi.y.floor() as i32).min(side - 1),
        );
        if x0 > x1 || z0 > z1 {
            return;
        }
        let bottom = t[0].y.min(t[1].y).min(t[2].y);
        let top = t[0].y.max(t[1].y).max(t[2].y);
        let big = x1 > x0 + 1 || z1 > z0 + 1;
        for z in z0..=z1 {
            for x in x0..=x1 {
                let cell = Vec2::new(x as f32, z as f32) * FINE;
                if big && !touches(flat, cell, cell + Vec2::splat(FINE)) {
                    continue;
                }
                let i = z as usize * self.side + x as usize;
                let span = &mut self.spans[i];
                span.0 = span.0.min(bottom);
                span.1 = span.1.max(top);
            }
        }
    }
}

/// Пересекает ли треугольник прямоугольник (вид сверху): разделяющие оси.
fn touches(t: [Vec2; 3], lo: Vec2, hi: Vec2) -> bool {
    let corners = [lo, Vec2::new(hi.x, lo.y), hi, Vec2::new(lo.x, hi.y)];
    let mut axes = vec![Vec2::X, Vec2::Y];
    for i in 0..3 {
        let e = t[(i + 1) % 3] - t[i];
        if e.length_squared() > 1e-8 {
            axes.push(e.perp());
        }
    }
    axes.iter().all(|&axis| {
        let range = |points: &[Vec2]| {
            points
                .iter()
                .map(|p| p.dot(axis))
                .fold((f32::MAX, f32::MIN), |(a, b), v| (a.min(v), b.max(v)))
        };
        let (a0, a1) = range(&t);
        let (b0, b1) = range(&corners);
        a0 <= b1 + 1e-4 && b0 <= a1 + 1e-4
    })
}

/// Форма одной клетки города: коробки плана и сетка высот моделей.
#[derive(Clone, Debug)]
pub struct CellShape {
    pub boxes: Vec<Obb>,
    pub field: Field,
}

/// Коробки из плана: плиты, мосты, опоры. Тонкая разметка пропускается.
pub fn solids(items: &Items, out: &mut Vec<Obb>) {
    for solid in &items.solids {
        match *solid {
            Solid::Box { center, size, .. } if size.y >= THIN => {
                out.push(Obb::new(center, size / 2.0, 0.0));
            }
            Solid::Ball { center, radius, .. } => {
                out.push(Obb::new(center, Vec3::splat(radius * 0.85), 0.0));
            }
            Solid::Box { .. } => {}
        }
    }
}

/// Форма клетки `cell` плана; `lot` — застройка участка с учётом зданий игрока. Считается в фоне.
pub fn cell_shape(plan: &CityPlan, library: &Library, cell: usize, lot: &Items) -> CellShape {
    let step = plan.half * 2.0 / plan.size as f32;
    let (col, row) = (cell % plan.size as usize, cell / plan.size as usize);
    let corner = Vec2::new(col as f32 * step - plan.half, row as f32 * step - plan.half);
    let mut shape = CellShape {
        boxes: Vec::new(),
        field: Field::new(corner, step),
    };
    let street = &plan.cells[cell].street;
    for items in [street, lot] {
        solids(items, &mut shape.boxes);
        for place in &items.models {
            rasterize(&library.catalog, library, place, &mut shape.field);
        }
    }
    shape
}

fn rasterize(
    catalog: &Catalog,
    library: &Library,
    place: &crate::city::plan::Placement,
    field: &mut Field,
) {
    let model = catalog.model(place.model);
    let pal = match &place.pal {
        Some(over) => over.over(&model.pal),
        None => model.pal.clone(),
    };
    let root = bevy::math::Affine3A::from_scale_rotation_translation(
        Vec3::splat(place.scale),
        place.rotation(),
        place.at,
    );
    let (stack, _) = model.assemble(place.body);
    for part in library.parts(place.model, 0) {
        // невидимые части (габариты, метки) не мешают, как прозрачные детали без столкновений
        if !matches!(catalog.look(model, &pal, &part.key), Ok(Some(_))) {
            continue;
        }
        for piece in stack.iter().filter(|p| p.segment == part.segment) {
            let at = root
                * bevy::math::Affine3A::from_rotation_translation(
                    bevy::math::Quat::from_rotation_y(piece.turn),
                    Vec3::Y * piece.y,
                );
            let points: Vec<Vec3> = part
                .points
                .iter()
                .map(|p| at.transform_point3(Vec3::from_array(*p)))
                .collect();
            for t in part.indices.as_chunks::<3>().0 {
                field.triangle([
                    points[t[0] as usize],
                    points[t[1] as usize],
                    points[t[2] as usize],
                ]);
            }
        }
    }
}

/// Рельеф города: земля, дно, горы. Плиты и модели — в [`CellShape`].
#[derive(Clone, Debug, Default)]
pub struct Terrain {
    pub water: Vec<Water>,
    pub mountains: Vec<(Vec3, f32)>,
    /// Дальше этого от центра земли нет: край мира.
    pub limit: f32,
}

impl Terrain {
    pub fn of(plan: &CityPlan) -> Self {
        Self {
            water: plan.water.clone(),
            mountains: plan.mountains.clone(),
            // рельеф продолжен за край города на четыре плитки (ground.rs)
            limit: plan.half + 4.0 * 16.0 * di_core::country::CELL as f32 - 20.0,
        }
    }

    /// Высота опоры в точке и вода ли это.
    pub fn floor(&self, x: f32, z: f32) -> (f32, bool) {
        let mut land = land_height(&self.water, x, z);
        for &(at, r) in &self.mountains {
            let c = at + Vec3::Y * (-r * 0.35);
            let d = Vec2::new(x - c.x, z - c.z).length();
            if d < r {
                land = land.max(c.y + (r * r - d * d).sqrt());
            }
        }
        let swim = WATER_LEVEL - SWIM_DEPTH;
        if land < swim {
            (swim, true)
        } else {
            (land, false)
        }
    }
}

/// Всё, обо что персонаж может удариться рядом с ним.
pub struct Surroundings<'a> {
    pub terrain: &'a Terrain,
    pub shapes: Vec<&'a CellShape>,
    /// Комната, в которой персонаж, и прочее вне плана.
    pub extra: &'a [Obb],
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Body {
    /// Ступни.
    pub pos: Vec3,
    pub vel: Vec3,
    pub grounded: bool,
    pub swimming: bool,
}

impl Surroundings<'_> {
    fn boxes(&self) -> impl Iterator<Item = &Obb> {
        self.shapes
            .iter()
            .flat_map(|s| s.boxes.iter())
            .chain(self.extra.iter())
    }

    /// Низ и верх всего, что задевает круг в точке `p`.
    pub fn spans(&self, p: Vec2, r: f32) -> Vec<(f32, f32)> {
        let mut out: Vec<(f32, f32)> = self
            .boxes()
            .filter(|b| b.overlaps(p, r))
            .map(|b| (b.bottom(), b.top()))
            .collect();
        for s in &self.shapes {
            let f = &s.field;
            let size = f.side as f32 * FINE;
            let inside = p.x > f.corner.x - r
                && p.y > f.corner.y - r
                && p.x < f.corner.x + size + r
                && p.y < f.corner.y + size + r;
            if inside {
                out.extend(f.near(p, r).map(|(_, span)| span));
            }
        }
        out
    }

    /// Опора под ступнями: самая высокая поверхность не выше шага над ними.
    pub fn floor(&self, pos: Vec3) -> (f32, bool) {
        let p = Vec2::new(pos.x, pos.z);
        let (mut floor, mut water) = self.terrain.floor(pos.x, pos.z);
        for (bottom, top) in self.spans(p, RADIUS * 0.7) {
            if top <= pos.y + STEP && top > floor && bottom < pos.y + STEP {
                floor = top;
                water = false;
            }
        }
        (floor, water)
    }

    /// Вытолкнуть из стен по горизонтали.
    fn push_out(&self, pos: &mut Vec3) {
        for _ in 0..3 {
            let p = Vec2::new(pos.x, pos.z);
            let feet = pos.y;
            let mut moved = Vec2::ZERO;
            for b in self.boxes() {
                if b.top() > feet + STEP
                    && b.bottom() < feet + HEIGHT
                    && let Some(out) = b.push(p + moved, RADIUS)
                {
                    moved += out;
                }
            }
            for s in &self.shapes {
                let f = &s.field;
                let walls: Vec<Vec2> = f
                    .near(p + moved, RADIUS)
                    .filter(|(_, (bottom, top))| *top > feet + STEP && *bottom < feet + HEIGHT)
                    .map(|(lo, _)| lo)
                    .collect();
                for lo in walls {
                    let cell = Obb::new(
                        Vec3::new(lo.x + FINE / 2.0, 0.0, lo.y + FINE / 2.0),
                        Vec3::new(FINE / 2.0, 1.0, FINE / 2.0),
                        0.0,
                    );
                    if let Some(out) = cell.push(p + moved, RADIUS) {
                        moved += out;
                    }
                }
            }
            if moved == Vec2::ZERO {
                return;
            }
            pos.x += moved.x;
            pos.z += moved.y;
        }
    }

    /// Ниже всего над головой: потолок.
    fn ceiling(&self, pos: Vec3) -> f32 {
        let p = Vec2::new(pos.x, pos.z);
        self.spans(p, RADIUS * 0.7)
            .into_iter()
            .filter(|(bottom, _)| *bottom >= pos.y + STEP)
            .map(|(bottom, _)| bottom)
            .fold(f32::MAX, f32::min)
    }

    /// Шаг персонажа: `wish` — желаемая скорость по горизонтали.
    pub fn step(&self, body: &mut Body, wish: Vec2, jump: bool, dt: f32) {
        let n = (dt / SUBSTEP).ceil().clamp(1.0, 8.0) as u32;
        let dt = dt.min(SUBSTEP * 8.0) / n as f32;
        for _ in 0..n {
            self.substep(body, wish, jump, dt);
        }
    }

    fn substep(&self, body: &mut Body, wish: Vec2, jump: bool, dt: f32) {
        let speed = if body.swimming { SWIM_SPEED } else { 1.0 };
        body.vel.x = wish.x * speed;
        body.vel.z = wish.y * speed;
        let mut pos = body.pos;
        pos.x += body.vel.x * dt;
        pos.z += body.vel.z * dt;
        let limit = self.terrain.limit;
        pos.x = pos.x.clamp(-limit, limit);
        pos.z = pos.z.clamp(-limit, limit);
        self.push_out(&mut pos);

        if jump && (body.grounded || body.swimming) {
            body.vel.y = JUMP;
            body.grounded = false;
        }
        let was_grounded = body.grounded;
        body.vel.y -= GRAVITY * dt;
        let old = pos.y;
        pos.y += body.vel.y * dt;
        if body.vel.y > 0.0 {
            let roof = self.ceiling(Vec3::new(pos.x, old, pos.z));
            if pos.y + HEIGHT > roof {
                pos.y = (roof - HEIGHT).max(old);
                body.vel.y = 0.0;
            }
        }
        let (floor, water) = self.floor(Vec3::new(pos.x, old.max(pos.y), pos.z));
        // вниз по ступенькам и склонам персонаж идёт, а не падает
        let snap = was_grounded && body.vel.y <= 0.0 && pos.y - floor < STEP * 0.6;
        if pos.y <= floor || snap {
            pos.y = floor;
            body.vel.y = 0.0;
            body.grounded = true;
        } else {
            body.grounded = false;
        }
        body.swimming = water && pos.y <= floor + 0.01;
        // земля — нижняя граница при любых обстоятельствах
        let (ground, _) = self.terrain.floor(pos.x, pos.z);
        if pos.y < ground {
            pos.y = ground;
            body.vel.y = body.vel.y.max(0.0);
        }
        body.pos = pos;
    }

    /// Камера от третьего лица не заходит за стены: доля пути от головы до камеры.
    pub fn camera_reach(&self, head: Vec3, camera: Vec3) -> f32 {
        let mut t = 1.0f32;
        for b in self.boxes() {
            if let Some(hit) = b.ray(head, camera) {
                t = t.min(hit);
            }
        }
        // по сетке высот — шагами вдоль луча
        let length = head.distance(camera);
        let steps = (length / (FINE * 0.5)).ceil().max(1.0) as u32;
        'walk: for i in 1..=steps {
            let k = i as f32 / steps as f32;
            if k >= t {
                break;
            }
            let at = head.lerp(camera, k);
            for s in &self.shapes {
                for (_, (bottom, top)) in s.field.near(Vec2::new(at.x, at.z), 0.3) {
                    if at.y >= bottom && at.y <= top {
                        t = t.min(k);
                        break 'walk;
                    }
                }
            }
            if at.y < self.terrain.floor(at.x, at.z).0 {
                t = t.min(k);
                break;
            }
        }
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat() -> Terrain {
        Terrain {
            water: vec![Water::Circle {
                x: 200.0,
                z: 0.0,
                r: 60.0,
            }],
            mountains: Vec::new(),
            limit: 1000.0,
        }
    }

    fn run(s: &Surroundings, body: &mut Body, wish: Vec2, jump: bool, seconds: f32) {
        let frames = (seconds * 60.0) as u32;
        for i in 0..frames {
            s.step(body, wish, jump && i == 0, 1.0 / 60.0);
        }
    }

    #[test]
    fn never_below_ground_even_after_a_long_frame() {
        let terrain = flat();
        let s = Surroundings {
            terrain: &terrain,
            shapes: vec![],
            extra: &[],
        };
        let mut body = Body {
            pos: Vec3::new(0.0, 300.0, 0.0),
            ..default()
        };
        // кадр в две секунды (подгрузка): шаг ограничен, но земля держит
        for _ in 0..40 {
            s.step(&mut body, Vec2::ZERO, false, 2.0);
        }
        let ground = terrain.floor(0.0, 0.0).0;
        assert!((body.pos.y - ground).abs() < 1e-3, "{body:?}");
        assert!(body.grounded);
    }

    #[test]
    fn walls_stop_and_steps_are_climbed() {
        let terrain = flat();
        let wall = Obb::new(Vec3::new(10.0, 0.0, 0.0), Vec3::new(1.0, 20.0, 30.0), 0.3);
        let kerb = Obb::new(Vec3::new(-10.0, -3.5, 0.0), Vec3::new(4.0, 1.0, 30.0), 0.0);
        let extra = [wall, kerb];
        let s = Surroundings {
            terrain: &terrain,
            shapes: vec![],
            extra: &extra,
        };
        let start = Vec3::new(0.0, terrain.floor(0.0, 0.0).0, 0.0);
        let mut body = Body {
            pos: start,
            grounded: true,
            ..default()
        };
        run(&s, &mut body, Vec2::X * WALK, false, 3.0);
        // стена повёрнута: персонаж скользит вдоль её грани, но не входит и не проходит насквозь
        let p = Vec2::new(body.pos.x, body.pos.z);
        assert!(
            wall.local(p).x < 0.0 && !wall.overlaps(p, RADIUS * 0.99),
            "{body:?}"
        );
        let mut body = Body {
            pos: start,
            grounded: true,
            ..default()
        };
        run(&s, &mut body, -Vec2::X * WALK, false, 0.8);
        assert!(
            (body.pos.y - kerb.top()).abs() < 1e-3,
            "бордюр высотой 2 — шаг: {body:?}"
        );
    }

    #[test]
    fn jump_reaches_roblox_height_and_ceiling_stops_it() {
        let terrain = flat();
        let s = Surroundings {
            terrain: &terrain,
            shapes: vec![],
            extra: &[],
        };
        let ground = terrain.floor(0.0, 0.0).0;
        let mut body = Body {
            pos: Vec3::new(0.0, ground, 0.0),
            grounded: true,
            ..default()
        };
        let mut top = ground;
        for i in 0..90 {
            s.step(&mut body, Vec2::ZERO, i == 0, 1.0 / 60.0);
            top = top.max(body.pos.y);
        }
        // v² / 2g = 50² / 392.4 ≈ 6.4 стада
        assert!((top - ground - 6.37).abs() < 0.3, "{}", top - ground);
        let roof = [Obb::new(
            Vec3::new(0.0, ground + HEIGHT + 2.5, 0.0),
            Vec3::new(5.0, 0.5, 5.0),
            0.0,
        )];
        let s = Surroundings {
            terrain: &terrain,
            shapes: vec![],
            extra: &roof,
        };
        let mut top = ground;
        for i in 0..90 {
            s.step(&mut body, Vec2::ZERO, i == 0, 1.0 / 60.0);
            top = top.max(body.pos.y);
        }
        assert!(top + HEIGHT <= roof[0].bottom() + 1e-3);
    }

    #[test]
    fn water_holds_the_swimmer_at_the_surface() {
        let terrain = flat();
        let s = Surroundings {
            terrain: &terrain,
            shapes: vec![],
            extra: &[],
        };
        let mut body = Body {
            pos: Vec3::new(200.0, 20.0, 0.0),
            ..default()
        };
        run(&s, &mut body, Vec2::ZERO, false, 3.0);
        assert!(body.swimming);
        assert!((body.pos.y - (WATER_LEVEL - SWIM_DEPTH)).abs() < 1e-3);
        assert!(body.pos.y + HEIGHT > WATER_LEVEL, "голова над водой");
    }

    #[test]
    fn field_blocks_trunks_but_not_crowns() {
        let terrain = flat();
        let mut field = Field::new(Vec2::new(-40.0, -40.0), 80.0);
        let ground = terrain.floor(0.0, 0.0).0;
        // ствол: вертикальный треугольник у x = 5
        field.triangle([
            Vec3::new(5.0, ground, -0.4),
            Vec3::new(5.0, ground + 20.0, 0.4),
            Vec3::new(5.4, ground, 0.4),
        ]);
        // крона над дорогой у x = -5: низ выше головы
        field.triangle([
            Vec3::new(-9.0, ground + 8.0, -4.0),
            Vec3::new(-1.0, ground + 8.0, -4.0),
            Vec3::new(-5.0, ground + 14.0, 4.0),
        ]);
        let shape = CellShape {
            boxes: Vec::new(),
            field,
        };
        let s = Surroundings {
            terrain: &terrain,
            shapes: vec![&shape],
            extra: &[],
        };
        let mut body = Body {
            pos: Vec3::new(0.0, ground, 0.0),
            grounded: true,
            ..default()
        };
        run(&s, &mut body, Vec2::X * WALK, false, 1.0);
        assert!(body.pos.x < 5.0, "ствол держит: {body:?}");
        let mut body = Body {
            pos: Vec3::new(0.0, ground, -0.0),
            grounded: true,
            ..default()
        };
        run(&s, &mut body, -Vec2::X * WALK, false, 1.0);
        assert!(body.pos.x < -12.0, "под кроной проходим: {body:?}");
        assert!(
            s.camera_reach(
                Vec3::new(0.0, ground + 4.0, 0.0),
                Vec3::new(20.0, ground + 4.0, 0.0)
            ) < 0.3
        );
    }

    fn default() -> Body {
        Body::default()
    }
}
