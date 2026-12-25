//! Земля, берега, вода и горы.
//!
//! В исходной игре это воксели: суша на −4, вода до того же уровня, дно песчаное. Здесь — сетка, мелкая
//! только у воды. Рельеф продолжен за край города до тумана, чтобы не было видно края мира.

use bevy::{camera::primitives::Aabb, math::Vec3, mesh::Mesh};
use di_core::{country::CELL, country::Water, noise::noise};

use super::{
    catalog::Paint,
    geometry::{SEA, Triangles},
    plan::{CityPlan, LAND, Soil},
    surface::Surface,
};

/// Плитка земли — отдельный меш: невидимые отсекаются.
const TILE: f32 = CELL as f32 * 16.0;
/// Плиток от города до края видимости.
const RING: i32 = 4;
/// Мельчайший шаг сетки у берега.
const FINE: f32 = 5.0;
const DEPTH: f32 = 6.0;
const BANK: f32 = 10.0;

const GRASS: Paint = Paint::new([106, 127, 63], Surface::Grass);
const BED: Paint = Paint::new([143, 126, 95], Surface::Sand);
const WATER: Paint = Paint::new([40, 130, 198], Surface::Sea);
const STONE: Paint = Paint::new([102, 108, 111], Surface::Rock);
const SNOW: Paint = Paint::new([195, 199, 218], Surface::Snow);

pub struct GroundMesh {
    pub at: Vec3,
    pub mesh: Mesh,
    pub aabb: Aabb,
}

impl Soil {
    /// Цвета материалов рельефа Roblox по умолчанию.
    const fn paint(self) -> Paint {
        match self {
            Self::Field => Paint::new([102, 92, 59], Surface::Ground),
            Self::Forest => Paint::new([115, 132, 74], Surface::LeafyGrass),
            Self::Rock => Paint::new([102, 108, 111], Surface::Rock),
            Self::Sand => BED,
        }
    }
}

/// Номера всех мешей земли: по задаче на каждый.
pub fn tiles(plan: &CityPlan) -> Vec<(i32, i32)> {
    let across = (2.0 * plan.half / TILE).ceil() as i32;
    let range = -RING..across + RING;
    range
        .clone()
        .flat_map(|row| range.clone().map(move |col| (col, row)))
        .collect()
}

pub fn build_tile(plan: &CityPlan, (col, row): (i32, i32)) -> Option<GroundMesh> {
    let corner = |i: i32| i as f32 * TILE - plan.half;
    let at = Vec3::new(corner(col), 0.0, corner(row));
    let mut tile = Tile {
        plan,
        at,
        out: Triangles::default(),
    };
    tile.split(at.x, at.z, TILE);
    let (mesh, aabb) = tile.out.into_mesh()?;
    Some(GroundMesh { at, mesh, aabb })
}

/// Расстояние до берега: больше нуля — суша.
pub fn shore(water: &[Water], x: f32, z: f32) -> f32 {
    let far = |w: &Water| match *w {
        Water::Circle { x: cx, z: cz, r } => (x - cx as f32).hypot(z - cz as f32) - r as f32,
        Water::Rect { x1, z1, x2, z2 } => {
            let dx = (x1 as f32 - x).max(x - x2 as f32);
            let dz = (z1 as f32 - z).max(z - z2 as f32);
            dx.max(0.0).hypot(dz.max(0.0)) + dx.max(dz).min(0.0)
        }
    };
    water.iter().map(far).fold(f32::MAX, f32::min)
}

/// Высота земли (дна под водой) в точке: так её строит [`build_tile`].
pub fn land_height(water: &[Water], x: f32, z: f32) -> f32 {
    LAND - (-shore(water, x, z) / BANK).clamp(0.0, 1.0) * DEPTH
}

/// Уровень воды.
pub const WATER_LEVEL: f32 = SEA;

struct Tile<'a> {
    plan: &'a CityPlan,
    at: Vec3,
    out: Triangles,
}

impl Tile<'_> {
    fn shore(&self, x: f32, z: f32) -> f32 {
        shore(&self.plan.water, x, z)
    }

    fn cell(&self, x: f32, z: f32) -> Option<usize> {
        let line = |v: f32| ((v + self.plan.half) / CELL as f32).floor();
        let (col, row) = (line(x), line(z));
        let inside = 0.0..self.plan.size as f32;
        (inside.contains(&col) && inside.contains(&row))
            .then(|| row as usize * self.plan.size as usize + col as usize)
    }

    /// Делить квадрат, пока в нём есть граница почв или берег.
    fn split(&mut self, x: f32, z: f32, side: f32) {
        let (cx, cz) = (x + side / 2.0, z + side / 2.0);
        let half = self.plan.half;
        let in_city = x < half && z < half && x + side > -half && z + side > -half;
        let shore = self.shore(cx, cz);
        let reach = side * 0.71 + BANK + 1.0;
        let near_shore = shore.abs() < reach;
        if (in_city && side > CELL as f32) || (near_shore && side > FINE) {
            let s = side / 2.0;
            for (dx, dz) in [(0.0, 0.0), (s, 0.0), (0.0, s), (s, s)] {
                self.split(x + dx, z + dz, s);
            }
            return;
        }
        let cell = self.cell(cx, cz);
        if cell.is_some_and(|i| self.plan.paved[i]) {
            return; // под асфальтом земли не видно
        }
        // Вода непрозрачна. Для смешанного квадрата берега нужны оба слоя,
        // для остальных сразу строим только видимый. Вдали не считаем шум берега.
        let height = |p: Vec3| {
            if !near_shore {
                return if shore < 0.0 { LAND - DEPTH } else { LAND };
            }
            land_height(&self.plan.water, p.x, p.z)
        };
        let corners = square(x, z, side, 0.0).map(|p| p.with_y(height(p)));
        if corners.iter().any(|p| p.y < SEA) {
            self.out
                .quad(corners.map(|p| p.with_y(SEA) - self.at), Vec3::Y, WATER);
            if corners.iter().all(|p| p.y < SEA) {
                return;
            }
        }
        let wet = corners.iter().any(|p| p.y < LAND);
        let paint = match cell.and_then(|i| self.plan.soil[i]) {
            _ if wet => BED,
            Some(soil) => soil.paint(),
            None => GRASS,
        };
        let normal = (corners[2] - corners[0]).cross(corners[3] - corners[1]);
        self.out
            .quad(corners.map(|p| p - self.at), normal.normalize(), paint);
    }
}

/// Углы квадрата против часовой стрелки, если смотреть сверху.
fn square(x: f32, z: f32, side: f32, y: f32) -> [Vec3; 4] {
    [
        Vec3::new(x, y, z + side),
        Vec3::new(x + side, y, z + side),
        Vec3::new(x + side, y, z),
        Vec3::new(x, y, z),
    ]
}

/// Гора: каменный шар, утопленный в землю, и снежная шапка.
pub fn mountain(at: Vec3, radius: f32, detailed: bool) -> Option<GroundMesh> {
    let seed = f64::from(at.x * 0.37 + at.z * 0.11);
    let bumps = |dir: Vec3| {
        let p = (dir * 2.6).as_dvec3();
        let q = (dir * 7.0).as_dvec3();
        1.0 + 0.10 * noise(p.x + seed, p.y, p.z) as f32 + 0.035 * noise(q.x, q.y + seed, q.z) as f32
    };
    let mut out = Triangles::default();
    let middle = Vec3::Y * (-radius * 0.35);
    out.ball(
        middle,
        radius,
        if detailed { 40 } else { 20 },
        STONE,
        bumps,
        SEA,
    );
    let cap = middle + Vec3::Y * radius * 0.72;
    out.ball(
        cap,
        radius * 0.34,
        if detailed { 24 } else { 12 },
        SNOW,
        bumps,
        SEA,
    );
    let (mesh, aabb) = out.into_mesh()?;
    Some(GroundMesh { at, mesh, aabb })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_mixed_coast_cells_need_both_water_and_land() {
        let plan = CityPlan {
            name: String::new(),
            size: 0,
            half: 0.,
            start: Vec3::ZERO,
            cells: vec![],
            soil: vec![],
            paved: vec![],
            mountains: vec![],
            signs: vec![],
            water: vec![Water::Rect {
                x1: -100.,
                z1: -100.,
                x2: 0.,
                z2: 100.,
            }],
        };
        let layers = |x| {
            let mut tile = Tile {
                plan: &plan,
                at: Vec3::ZERO,
                out: Triangles::default(),
            };
            tile.split(x, 0., FINE);
            let (mesh, _) = tile.out.into_mesh().unwrap();
            mesh.indices().unwrap().len() / 6
        };
        assert_eq!(layers(-10.), 1, "скрытое дно");
        assert_eq!(layers(-5.), 2, "граница берега");
        assert_eq!(layers(0.), 1, "вода под сушей");
    }
}
