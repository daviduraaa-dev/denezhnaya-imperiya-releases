//! План города: что и где стоит. Чистые данные без графики, по ним куски собираются в фоне.
//!
//! Выбор зданий, цветов и деревьев повторяет `World.lua` точь-в-точь: те же зёрна и порядок случайных
//! чисел. Генератор на город один, поэтому план составляется последовательно.
//!
//! Координаты — от центра города: x на восток, z на юг, y = 0 — уровень асфальта.

use di_lang::{Phrase, phrase};
use std::f32::consts::{PI, TAU};

use bevy::math::Vec3;
use di_core::{
    Carrier, CityId, Country, PlotId, Zone,
    country::{Axis, CELL, Decor, LOT, Plot, SEED, Water},
    random::Random,
    rules,
};

use super::{
    catalog::{Catalog, ModelId, Mount, Paint, Palette, Rgb},
    surface::Surface,
};
pub use di_game::toon::{
    build::Placement,
    geometry::{LAND, Solid, face},
};

/// Высота эстакады железной дороги над магистралью.
const RAIL: f32 = 26.0;
const STEP: f32 = CELL as f32;
const LOT_SIDE: f32 = LOT as f32;
/// Середина тротуара от центра клетки.
const SIDEWALK: f32 = LOT_SIDE / 2.0 + 2.0;

const ASPHALT: Paint = Paint::new([58, 60, 66], Surface::Asphalt);
const PIER: Paint = Paint::new([165, 165, 172], Surface::Concrete);
const RAIL_METAL: Paint = Paint::new([105, 105, 112], Surface::Metal);
/// Белая разметка улиц и жёлтая двойная сплошная магистралей.
/// Полный оборот, как он записан в исходной игре: от него зависят повороты всех деревьев.
#[allow(clippy::approx_constant)]
const FULL_TURN: f64 = 6.28;
const WHITE_LINE: Paint = Paint::new([235, 235, 225], Surface::SmoothPlastic);
const YELLOW_LINE: Paint = Paint::new([240, 200, 60], Surface::SmoothPlastic);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Items {
    pub models: Vec<Placement>,
    pub solids: Vec<Solid>,
}

impl Items {
    fn block(&mut self, center: Vec3, size: Vec3, paint: Paint, faces: u8) {
        self.solids.push(Solid::Box {
            center,
            size,
            paint,
            faces,
        });
    }

    /// Плита с верхом на высоте `top`.
    fn slab(&mut self, at: Vec3, top: f32, side: f32, height: f32, paint: Paint) {
        let center = Vec3::new(at.x, top - height / 2.0, at.z);
        self.block(center, Vec3::new(side, height, side), paint, face::ALL);
    }

    fn model(&mut self, model: ModelId, at: Vec3, turn: f32, scale: f32) -> &mut Placement {
        self.models.push(Placement {
            model,
            at,
            turn,
            scale,
            body: 0.0,
            pal: None,
            outline: false,
            paint: None,
            small: false,
        });
        self.models.last_mut().expect("только что добавлен")
    }
}

#[derive(Clone, Debug, Default)]
pub struct Cell {
    /// Улица: остаётся при любой застройке участка.
    pub street: Items,
    /// Застройка участка; её заменяет здание игрока.
    pub lot: Items,
}

/// Надпись в мире.
#[derive(Clone, Debug, PartialEq)]
pub struct Sign {
    pub at: Vec3,
    pub text: Phrase,
    pub color: Rgb,
    /// Высота строки, стады.
    pub size: f32,
}

#[derive(Debug)]
pub struct CityPlan {
    pub name: String,
    /// Клеток по стороне.
    pub size: u32,
    pub half: f32,
    /// Перекрёсток, где появляется игрок.
    pub start: Vec3,
    pub cells: Vec<Cell>,
    /// Почва клеток вне города; `None` — трава или асфальт.
    pub soil: Vec<Option<Soil>>,
    /// Под клеткой асфальт, землю не видно.
    pub paved: Vec<bool>,
    pub water: Vec<Water>,
    /// Горы: место и радиус шара.
    pub mountains: Vec<(Vec3, f32)>,
    pub signs: Vec<Sign>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Soil {
    Field,
    Forest,
    Rock,
    Sand,
}

impl Soil {
    fn of(plot: &Plot) -> Option<Self> {
        if plot.shore {
            return Some(Self::Sand);
        }
        match plot.zone {
            Zone::Farmland => Some(Self::Field),
            Zone::Forest => Some(Self::Forest),
            Zone::Hills => Some(Self::Rock),
            Zone::Coast => Some(Self::Sand),
            _ => None,
        }
    }
}

pub fn is_urban(zone: Zone) -> bool {
    matches!(zone, Zone::Center | Zone::Residential | Zone::Industrial)
}

impl CityPlan {
    pub fn new(country: &Country, catalog: &Catalog, id: CityId) -> Self {
        let city = country.city(id);
        let mut draft = Draft::new(country, catalog, id);
        draft.streets();
        draft.highways();
        draft.street_details();
        draft.lane_lines();
        draft.crossings();
        draft.lots();
        draft.port();

        let (x, z) = city.crossroads();
        let at = |x: f64, z: f64| Vec3::new(x as f32, 0.0, z as f32);
        let plots = country.plots(id);
        Self {
            name: city.name.clone().to_string(),
            size: city.size,
            half: city.half() as f32,
            start: at(x, z),
            soil: plots.iter().map(Soil::of).collect(),
            paved: plots.iter().map(|p| is_urban(p.zone) && !p.water).collect(),
            water: city
                .water
                .iter()
                .map(|w| to_horizon(*w, city.half()))
                .collect(),
            mountains: city
                .mountains
                .iter()
                .map(|m| (at(m.x, m.z), m.r as f32))
                .collect(),
            cells: draft.cells,
            signs: draft.signs,
        }
    }
}

/// Клетка, к которой относится точка; за краем города — крайняя.
fn cell_at(size: u32, half: f32, at: Vec3) -> usize {
    let line = |v: f32| ((v + half) / STEP).floor().clamp(0.0, size as f32 - 1.0) as usize;
    line(at.z) * size as usize + line(at.x)
}

/// Море и реки, уходящие далеко за край города, продолжить до горизонта.
fn to_horizon(water: Water, half: f64) -> Water {
    const FAR: f64 = 1e5;
    let edge = half + 500.0;
    match water {
        Water::Rect { x1, z1, x2, z2 } => Water::Rect {
            x1: if x1 <= -edge { -FAR } else { x1 },
            z1: if z1 <= -edge { -FAR } else { z1 },
            x2: if x2 >= edge { FAR } else { x2 },
            z2: if z2 >= edge { FAR } else { z2 },
        },
        circle => circle,
    }
}

struct Draft<'a> {
    country: &'a Country,
    catalog: &'a Catalog,
    id: CityId,
    size: u32,
    half: f32,
    /// Номер линии сетки, по которой идут магистрали, и её координата.
    mid: u32,
    highway: f32,
    plots: &'a [Plot],
    cells: Vec<Cell>,
    signs: Vec<Sign>,
}

impl<'a> Draft<'a> {
    fn new(country: &'a Country, catalog: &'a Catalog, id: CityId) -> Self {
        let city = country.city(id);
        Self {
            country,
            catalog,
            id,
            size: city.size,
            half: city.half() as f32,
            mid: city.mid(),
            highway: city.highway() as f32,
            plots: country.plots(id),
            cells: vec![Cell::default(); city.plot_count() as usize],
            signs: Vec::new(),
        }
    }

    /// Генератор города: `salt` — назначение, как в исходной игре.
    fn rng(&self, salt: i64) -> Random {
        Random::new(SEED + salt + i64::from(self.id.0) + 1)
    }

    fn index(&self, col: u32, row: u32) -> usize {
        (row * self.size + col) as usize
    }

    fn urban(&self, col: i32, row: i32) -> bool {
        let inside = 0..self.size as i32;
        inside.contains(&col) && inside.contains(&row) && {
            let plot = &self.plots[self.index(col as u32, row as u32)];
            is_urban(plot.zone) && !plot.water
        }
    }

    /// Линия сетки с номером `0..=size`.
    fn line(&self, i: u32) -> f32 {
        i as f32 * STEP - self.half
    }

    fn center(&self, col: u32, row: u32) -> Vec3 {
        Vec3::new(
            self.line(col) + STEP / 2.0,
            0.0,
            self.line(row) + STEP / 2.0,
        )
    }

    /// Клетка `i` вдоль оси, к которой относится дорога между рядами `line − 1` и `line`.
    fn road_cell(&mut self, axis: Axis, line: u32, i: u32) -> &mut Items {
        let index = match axis {
            Axis::X => self.index(i, line - 1),
            Axis::Z => self.index(line - 1, i),
        };
        &mut self.cells[index].street
    }

    /// Асфальт под городскими кварталами.
    fn streets(&mut self) {
        for row in 0..self.size {
            for col in 0..self.size {
                let (c, r) = (col as i32, row as i32);
                if !self.urban(c, r) {
                    continue;
                }
                let mut faces = face::TOP;
                for (side, c, r) in [
                    (face::EAST, c + 1, r),
                    (face::WEST, c - 1, r),
                    (face::SOUTH, c, r + 1),
                    (face::NORTH, c, r - 1),
                ] {
                    if !self.urban(c, r) {
                        faces |= side;
                    }
                }
                let at = self.center(col, row) - Vec3::Y * 2.5;
                let index = self.index(col, row);
                let size = Vec3::new(STEP, 5.0, STEP);
                self.cells[index].street.block(at, size, ASPHALT, faces);
            }
        }
    }

    /// Магистрали с двойной сплошной, мосты и эстакада железной дороги.
    fn highways(&mut self) {
        let roads = self.country.highways(self.id);
        for run in &roads.runs {
            for i in run.cells.clone() {
                let mut faces = face::TOP | side_faces(run.axis);
                if i == run.cells.start {
                    faces |= start_face(run.axis);
                }
                if i + 1 == run.cells.end {
                    faces |= end_face(run.axis);
                }
                let along = self.line(i) + STEP / 2.0;
                self.strip(
                    run.axis,
                    i,
                    (along, STEP),
                    (0.0, 18.0),
                    (-2.4, 5.0),
                    ASPHALT,
                    faces,
                );
                for side in [-0.6, 0.6] {
                    let across = (side, 0.4);
                    self.strip(
                        run.axis,
                        i,
                        (along, STEP),
                        across,
                        (0.15, 0.1),
                        YELLOW_LINE,
                        face::TOP,
                    );
                }
            }
        }
        for &(axis, i) in &roads.bridges {
            self.bridge(axis, i);
        }
        let city = self.country.city(self.id);
        let mut hauliers = city.hauliers.iter();
        if hauliers.any(|h| h.haulier.kind == Carrier::Train) {
            self.viaduct();
        }
    }

    /// Брусок вдоль магистрали: (место, размер) вдоль, поперёк от её линии и по высоте.
    #[allow(clippy::too_many_arguments)]
    fn strip(
        &mut self,
        axis: Axis,
        i: u32,
        along: (f32, f32),
        across: (f32, f32),
        height: (f32, f32),
        paint: Paint,
        faces: u8,
    ) {
        let side = self.highway + across.0;
        let (center, size) = match axis {
            Axis::X => (
                Vec3::new(along.0, height.0, side),
                Vec3::new(along.1, height.1, across.1),
            ),
            Axis::Z => (
                Vec3::new(side, height.0, along.0),
                Vec3::new(across.1, height.1, along.1),
            ),
        };
        let mid = self.mid;
        self.road_cell(axis, mid, i)
            .block(center, size, paint, faces);
    }

    /// Мост над одной клеткой воды: перила, балки, опоры до дна и фонари.
    fn bridge(&mut self, axis: Axis, i: u32) {
        let at = self.line(i) + STEP / 2.0;
        let red = Paint::new([200, 70, 60], Surface::Metal);
        let beam = Paint::new([125, 125, 132], Surface::Concrete);
        let post = Paint::new([70, 70, 75], Surface::Metal);
        let light = Paint::new([255, 240, 190], Surface::Neon);
        for side in [-9.6, 9.6] {
            for (along, across, height, paint) in [
                (STEP, (side, 0.8), (1.3, 2.4), PIER),
                (STEP, (side, 1.2), (2.7, 0.4), red),
                (STEP, (side, 1.4), (-6.0, 3.0), beam),
                (4.0, (side * 0.6, 4.0), (-13.0, 14.0), PIER),
                (0.6, (side, 0.6), (6.0, 9.0), post),
                (1.4, (side, 1.4), (10.8, 0.8), light),
            ] {
                self.strip(axis, i, (at, along), across, height, paint, face::ALL);
            }
        }
    }

    fn viaduct(&mut self) {
        let bed = Paint::new([150, 150, 156], Surface::Concrete);
        let sides = face::TOP | side_faces(Axis::X);
        for i in 0..self.size {
            let mut faces = sides;
            if i == 0 {
                faces |= start_face(Axis::X);
            }
            if i + 1 == self.size {
                faces |= end_face(Axis::X);
            }
            let along = (self.line(i) + STEP / 2.0, STEP);
            self.strip(Axis::X, i, along, (0.0, 9.0), (RAIL, 1.6), bed, faces);
            for side in [-2.4, 2.4] {
                self.strip(
                    Axis::X,
                    i,
                    along,
                    (side, 0.5),
                    (RAIL + 1.05, 0.5),
                    RAIL_METAL,
                    faces,
                );
            }
        }
        for i in 0..=self.size {
            let along = (self.line(i), 3.0);
            let height = ((RAIL - 4.0) / 2.0, RAIL + 4.0);
            let cell = i.min(self.size - 1);
            self.strip(Axis::X, cell, along, (0.0, 3.0), height, PIER, face::ALL);
        }
    }

    /// Тротуары, деревья, скамейки, машины и остановки.
    fn street_details(&mut self) {
        let mut rng = self.rng(300);
        let find = |name| self.catalog.find(name);
        let trees = [find("tree_round"), find("tree_tall"), find("tree_round")];
        let cars = [find("car_sedan"), find("car_hatch"), find("car_suv")];
        let (bench, bin, stop) = (find("bench"), find("trashbin"), find("busstop"));
        let pavement = Paint::new([178, 176, 170], Surface::Pavement);

        for row in 0..self.size {
            for col in 0..self.size {
                if !self.urban(col as i32, row as i32) {
                    continue;
                }
                let index = self.index(col, row);
                let plot = &self.plots[index];
                let at = self.center(col, row);
                let mut street = std::mem::take(&mut self.cells[index].street);
                street.slab(at, 0.6, LOT_SIDE + 8.0, 0.6, pavement);

                let curb = at + Vec3::Y * 0.6;
                if plot.zone == Zone::Residential && rng.number() < 0.6 {
                    let reach = f64::from(SIDEWALK) - 6.0;
                    for _ in 0..2 {
                        let along = rng.range(-reach, reach) as f32;
                        let off = match rng.integer(1, 4) {
                            1 => Vec3::new(along, 0.0, SIDEWALK),
                            2 => Vec3::new(along, 0.0, -SIDEWALK),
                            3 => Vec3::new(SIDEWALK, 0.0, along),
                            _ => Vec3::new(-SIDEWALK, 0.0, along),
                        };
                        let model = *rng.pick(&trees);
                        let turn = rng.range(0.0, FULL_TURN) as f32;
                        street.model(model, curb + off, turn, rng.range(0.7, 0.95) as f32);
                    }
                }
                let center = plot.zone == Zone::Center;
                if center && rng.number() < 0.3 {
                    let x = rng.range(-20.0, 20.0) as f32;
                    let at = curb + Vec3::new(x, 0.0, SIDEWALK - 1.0);
                    street.model(bench, at, PI, 0.8).small = true;
                    // урна — справа от повёрнутой скамейки
                    street.model(bin, at - Vec3::X * 6.0, PI, 0.8).small = true;
                }
                if rng.number() < if center { 0.35 } else { 0.18 } {
                    let along_x = rng.number() < 0.5;
                    let side = if rng.number() < 0.5 { 1.0 } else { -1.0 } * (SIDEWALK + 4.5);
                    let along = rng.range(-20.0, 20.0) as f32;
                    let (off, turn) = if along_x {
                        (Vec3::new(along, 0.0, side), 0.0)
                    } else {
                        (Vec3::new(side, 0.0, along), PI / 2.0)
                    };
                    let model = *rng.pick(&cars);
                    let car = street.model(model, at + off, turn, 0.6);
                    car.paint = Some(*rng.pick(&self.catalog.car_colors));
                }
                let free = plot.decor.is_none() && plot.firm.is_none();
                if free && (row + 1 == self.mid || row == self.mid) && (col + 1) % 6 == 0 {
                    let (side, turn) = if row + 1 == self.mid {
                        (1.0, PI)
                    } else {
                        (-1.0, 0.0)
                    };
                    let off = Vec3::Z * side * (SIDEWALK - 1.0);
                    street.model(stop, curb + off, turn, 0.7);
                }
                self.cells[index].street = street;
            }
        }
    }

    /// Белая разметка посередине улиц, кроме магистралей. У поперечной магистрали она прерывается.
    fn lane_lines(&mut self) {
        for axis in [Axis::X, Axis::Z] {
            let highway = self.mid;
            for line in (1..self.size).filter(|&line| line != highway) {
                let city = |i: i32| {
                    let line = line as i32;
                    match axis {
                        Axis::X => self.urban(i, line - 1) && self.urban(i, line),
                        Axis::Z => self.urban(line - 1, i) && self.urban(line, i),
                    }
                };
                let mid = self.mid as i32;
                let marked: Vec<_> = (0..self.size as i32)
                    .filter(|&i| city(i))
                    .map(|i| (i, !city(i - 1) || i == mid, !city(i + 1) || i + 1 == mid))
                    .collect();
                for (i, first, last) in marked {
                    let i = i as u32;
                    let from = self.line(i) + if first { 6.0 } else { 0.0 };
                    let to = self.line(i + 1) - if last { 6.0 } else { 0.0 };
                    let (along, across) = ((from + to) / 2.0, self.line(line));
                    let (center, size) = match axis {
                        Axis::X => (
                            Vec3::new(along, 0.05, across),
                            Vec3::new(to - from, 0.1, 0.5),
                        ),
                        Axis::Z => (
                            Vec3::new(across, 0.05, along),
                            Vec3::new(0.5, 0.1, to - from),
                        ),
                    };
                    self.road_cell(axis, line, i)
                        .block(center, size, WHITE_LINE, face::TOP);
                }
            }
        }
    }

    /// Перекрёстки: фонари через один, светофоры на магистралях.
    fn crossings(&mut self) {
        let light = self.catalog.find("trafficlight");
        let lamp = self.catalog.find("lamp");
        for row in 1..self.size {
            for col in 1..self.size {
                let (c, r) = (col as i32, row as i32);
                let quarters = [(c - 1, r - 1), (c, r - 1), (c - 1, r), (c, r)];
                if !quarters.iter().all(|&(c, r)| self.urban(c, r)) {
                    continue;
                }
                let corner = Vec3::new(self.line(col), 0.6, self.line(row));
                let index = self.index(col - 1, row - 1);
                let street = &mut self.cells[index].street;
                if (col == self.mid || row == self.mid) && (col + row) % 4 == 0 {
                    for k in 0..4 {
                        let angle = k as f32 * PI / 2.0;
                        let (sin, cos) = angle.sin_cos();
                        let off = Vec3::new(cos + sin, 0.0, sin - cos) * 11.0;
                        street.model(light, corner + off, -angle, 0.7);
                    }
                } else if (col + row) % 2 == 0 {
                    let off = Vec3::new(6.0, 0.0, 6.0);
                    street.model(lamp, corner + off, 225f32.to_radians(), 0.6);
                }
            }
        }
    }

    /// Застройка участков: фирмы, руда, дома, леса и пустые площадки.
    fn lots(&mut self) {
        let mut rng = self.rng(100);
        let empty = Paint::new([165, 165, 168], Surface::Concrete);
        for index in 0..self.plots.len() {
            let plot = &self.plots[index];
            let (col, row) = (index as u32 % self.size, index as u32 / self.size);
            let urban = is_urban(plot.zone);
            let at = self.center(col, row);
            let ground = at + Vec3::Y * if urban { 0.0 } else { LAND };
            let mut lot = Items::default();
            if let Some(firm) = plot.firm {
                let firm = self.country.firm(firm);
                let styles = self.catalog.for_building(firm.kind.key());
                let body = firm.kind.def().height as f32;
                let top = self.building(&mut lot, styles, ground, |_| body, &mut rng);
                self.signs.push(Sign {
                    at: ground + Vec3::Y * (top + 6.0),
                    text: firm.name.clone(),
                    color: [200, 210, 230],
                    size: 10.0,
                });
            } else if let Some(deposit) = plot.deposit.filter(|_| !plot.hidden) {
                lot.solids.push(Solid::Ball {
                    center: at,
                    radius: 9.0,
                    paint: Paint::new([90, 85, 80], Surface::Rock),
                });
                let resource = self.country.deposit(deposit).resource;
                self.signs.push(Sign {
                    at: at + Vec3::Y * 14.0,
                    text: resource.def().name.into(),
                    color: [255; 3],
                    size: 9.0,
                });
            } else if let Some(decor) = plot.decor {
                self.decor(&mut lot, decor, plot, ground, &mut rng);
            } else if urban && !plot.water {
                lot.slab(at, 1.0, LOT_SIDE, 1.0, empty);
            }
            self.cells[index].lot = lot;
        }
    }

    /// Поставить случайный вид из списка. Порядок чисел — как в `Architect.build`: вид, высота, цвет стен.
    fn building(
        &self,
        out: &mut Items,
        styles: &[String],
        at: Vec3,
        body: impl FnOnce(&mut Random) -> f32,
        rng: &mut Random,
    ) -> f32 {
        let id = self.catalog.find(rng.pick(styles));
        let body = body(rng);
        let model = self.catalog.model(id);
        let place = out.model(id, at, 0.0, model.scale);
        place.body = body;
        if !model.walls.is_empty() {
            place.pal = Some(Box::new(Palette {
                wall: Some(*rng.pick(&model.walls)),
                ..Palette::default()
            }));
        }
        model.assemble(body).1
    }

    fn decor(&self, out: &mut Items, decor: Decor, plot: &Plot, at: Vec3, rng: &mut Random) {
        let styles = self.catalog.for_decor(decor.key());
        match decor {
            Decor::Tower => {
                let density = self.country.city(self.id).density;
                let body = f64::from(rng.integer(50, 140)) * (0.6 + 0.4 * density);
                self.building(out, styles, at, |_| body as f32, rng);
            }
            Decor::Midrise => {
                self.building(out, styles, at, |rng| rng.integer(18, 38) as f32, rng);
            }
            Decor::Houses => {
                self.building(out, styles, at, |_| 20.0, rng);
            }
            Decor::Barn => {
                self.building(out, &["farm_barn".into()], at, |_| 20.0, &mut rng.clone());
            }
            Decor::Warehouse => out.block(
                at + Vec3::Y * 7.0,
                Vec3::new(56.0, 14.0, 34.0),
                Paint::new([150, 150, 140], Surface::CorrodedMetal),
                face::ALL,
            ),
            Decor::Park => {
                let lawn = Paint::new([90, 150, 70], Surface::Grass);
                out.slab(at, at.y + 1.0, LOT_SIDE, 1.0, lawn);
                let top = at + Vec3::Y;
                self.tree(out, top + Vec3::new(-14.0, 0.0, -10.0), 1.0, None, rng);
                self.tree(out, top + Vec3::new(14.0, 0.0, 12.0), 0.9, None, rng);
                let find = |name| self.catalog.find(name);
                out.model(find("fountain"), top + Vec3::new(8.0, 0.0, -8.0), 0.0, 0.7);
                out.model(find("bench"), top + Vec3::new(-10.0, 0.0, 18.0), 0.0, 0.8)
                    .small = true;
            }
            Decor::Trees => {
                // порода зависит от климата клетки: от неё качество древесины лесхоза
                let wood = self.catalog.find(rules::wood_of(plot).def().tree);
                for i in 1..=6 {
                    let angle = (i as f32 + rng.range(-0.3, 0.3) as f32) * TAU / 6.0;
                    let r = if i == 6 {
                        rng.range(0.0, 6.0)
                    } else {
                        rng.range(14.0, 30.0)
                    } as f32;
                    let off = Vec3::new(angle.cos() * r, 0.0, angle.sin() * r);
                    let scale = rng.range(0.8, 1.5) as f32;
                    let kind = (rng.number() < 0.85).then_some(wood);
                    self.tree(out, at + off, scale, kind, rng);
                }
            }
            Decor::Rocks => {
                let size = rng.range(12.0, 24.0) as f32;
                let x = rng.range(-15.0, 15.0) as f32;
                let z = rng.range(-15.0, 15.0) as f32;
                out.solids.push(Solid::Ball {
                    center: at + Vec3::new(x, size * 0.25, z),
                    radius: size / 2.0,
                    paint: Paint::new([110, 108, 105], Surface::Slate),
                });
            }
        }
    }

    fn tree(&self, out: &mut Items, at: Vec3, scale: f32, kind: Option<ModelId>, rng: &mut Random) {
        let model = kind.unwrap_or_else(|| {
            self.catalog
                .find(rng.pick(&["tree_round", "tree_pine", "tree_tall"]))
        });
        out.model(model, at, rng.range(0.0, FULL_TURN) as f32, scale);
    }

    /// Причал и корабль морского порта.
    fn port(&mut self) {
        let city = self.country.city(self.id);
        if !city.port {
            return;
        }
        let x = city.districts[1].x as f32;
        let mut edge = -self.half;
        for water in &city.water {
            if let Water::Rect { z2, .. } = water {
                edge = *z2 as f32;
            }
        }
        let pier = Vec3::new(x, -2.4, edge - 100.0);
        let ship = Vec3::new(x + 45.0, 2.0, edge - 180.0);
        let cell = cell_at(self.size, self.half, pier);
        let street = &mut self.cells[cell].street;
        let planks = Paint::new([120, 90, 60], Surface::WoodPlanks);
        let hull = Paint::new([150, 40, 40], Surface::SmoothPlastic);
        street.block(pier, Vec3::new(30.0, 5.0, 240.0), planks, face::ALL);
        street.block(ship, Vec3::new(40.0, 18.0, 110.0), hull, face::ALL);
        self.signs.push(Sign {
            at: ship + Vec3::Y * 14.0,
            text: phrase!("Морской порт · импорт"),
            color: [255; 3],
            size: 9.0,
        });
    }
}

const fn side_faces(axis: Axis) -> u8 {
    match axis {
        Axis::X => face::SOUTH | face::NORTH,
        Axis::Z => face::EAST | face::WEST,
    }
}

const fn start_face(axis: Axis) -> u8 {
    match axis {
        Axis::X => face::WEST,
        Axis::Z => face::NORTH,
    }
}

const fn end_face(axis: Axis) -> u8 {
    match axis {
        Axis::X => face::EAST,
        Axis::Z => face::SOUTH,
    }
}

/// Здание игрока: вид и косметика.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerBuilding {
    pub plot: PlotId,
    pub kind: di_core::Building,
    pub floors: u32,
    /// Вид из каталога; неподходящий заменяется видом по умолчанию.
    pub style: Option<String>,
    pub skin: Option<Skin>,
    pub decor: Option<di_core::cosmetics::Decor>,
    /// Надпись над зданием.
    pub label: String,
}

pub use di_core::cosmetics::Skin;

impl PlayerBuilding {
    /// Что стоит на участке с центром `at` и надпись (`Architect.buildLook`).
    pub fn items(&self, catalog: &Catalog, at: Vec3) -> (Items, Sign) {
        let mut out = Items::default();
        out.slab(
            at,
            1.0,
            LOT_SIDE,
            5.0,
            Paint::new([150; 3], Surface::Concrete),
        );
        let base = at + Vec3::Y;

        let styles = catalog.for_building(self.kind.key());
        let style = self.style.as_ref().filter(|s| styles.contains(s));
        let mut id = catalog.find(style.unwrap_or(&styles[0]));
        let mut body = self.kind.height(self.floors) as f32;
        let mut series = None;
        match self.skin {
            Some(Skin::Series(s)) => series = catalog.series(s.key()),
            Some(Skin::Premium(p)) => {
                if let Some(model) = catalog.premium(p.key()) {
                    id = model;
                    body = body.max(30.0);
                }
            }
            None => {}
        }
        let paint = series.map(|s| Box::new(s.pal.clone()));
        let mut put = |id: ModelId, at: Vec3, body: f32, pal: Option<Box<Palette>>| {
            let model = catalog.model(id);
            let place = out.model(id, at, 0.0, model.scale);
            place.body = body;
            place.pal = pal;
            model.assemble(body).1
        };
        let mut top = put(id, base, body, paint.clone());

        let decor = self.decor.and_then(|d| catalog.decor(d.key()));
        if let Some(series) = series {
            put(catalog.find(&series.kit), base, 0.0, paint.clone());
            if decor.is_none_or(|d| d.mount != Mount::Roof) {
                let pal = paint.filter(|_| !series.roof_own_palette);
                put(catalog.find(&series.roof), base + Vec3::Y * top, 0.0, pal);
            }
        }
        if let Some(decor) = decor {
            let off = match decor.mount {
                Mount::Roof => Vec3::Y * top,
                Mount::Front => Vec3::Z * catalog.decor_front_z,
            };
            let pal = Some(Box::new(decor.pal.clone()));
            let height = put(catalog.find(&decor.model), base + off, 0.0, pal);
            if decor.mount == Mount::Roof {
                top += height;
            }
        }
        // у премиум-зданий, набора серии и украшений контур уже в модели
        out.models[0].outline = series.is_some();
        let sign = Sign {
            at: base + Vec3::Y * (top + 6.0),
            // подпись составляется заново по каждому снимку партии
            text: Phrase::raw(self.label.clone()),
            color: [255; 3],
            size: 10.0,
        };
        (out, sign)
    }
}

#[cfg(test)]
#[path = "plan_tests.rs"]
mod tests;
