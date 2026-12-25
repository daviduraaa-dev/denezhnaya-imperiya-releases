//! Какая клетка под указателем. В Roblox луч попадал в детали мира: щелчок по крыше высокого дома
//! выбирал этот дом, а не клетку за ним. Здесь у каждой клетки есть верх застройки, и луч
//! спускается по нему шагами.

use std::sync::{Arc, Weak};

use bevy::{ecs::resource::Resource, math::Vec3};
use di_core::country::LOT;

use crate::city::{
    catalog::Catalog,
    chunk::Overrides,
    plan::{CityPlan, LAND, Solid},
};

/// Шаг луча по горизонтали, стады: уже самой узкой застройки.
const STEP: f32 = 2.0;
const HALF_LOT: f32 = LOT as f32 / 2.0;

/// Верх застройки каждой клетки города, пересчитывается, когда игрок строит.
#[derive(Default, Resource)]
pub struct Heights {
    pub(super) tops: Vec<f32>,
    /// По каким плану и зданиям посчитано.
    source: Option<(Weak<CityPlan>, Weak<Overrides>)>,
}

impl Heights {
    pub fn update(&mut self, plan: &Arc<CityPlan>, overrides: &Arc<Overrides>, catalog: &Catalog) {
        let same = self.source.as_ref().is_some_and(|(p, o)| {
            Weak::as_ptr(p) == Arc::as_ptr(plan) && Weak::as_ptr(o) == Arc::as_ptr(overrides)
        });
        if same {
            return;
        }
        self.source = Some((Arc::downgrade(plan), Arc::downgrade(overrides)));
        self.tops = plan
            .cells
            .iter()
            .enumerate()
            .map(|(i, cell)| {
                let lot = overrides.get(&i).unwrap_or(&cell.lot);
                let models = lot.models.iter().map(|place| {
                    let model = catalog.model(place.model);
                    place.at.y + model.assemble(place.body).1 * place.scale
                });
                let solids = lot.solids.iter().map(|solid| match solid {
                    Solid::Box { center, size, .. } => center.y + size.y / 2.0,
                    Solid::Ball { center, radius, .. } => center.y + radius,
                });
                models.chain(solids).fold(LAND, f32::max)
            })
            .collect();
    }

    /// Первая точка, где луч упирается в застройку или землю.
    pub fn hit(&self, plan: &CityPlan, origin: Vec3, direction: Vec3) -> Option<Vec3> {
        if direction.y >= -1e-4 {
            return None;
        }
        let ceiling = self.tops.iter().copied().fold(LAND, f32::max);
        // от высоты самой высокой крыши (или от камеры, если она ниже) до земли за городом
        let start = ((origin.y - ceiling) / -direction.y).max(0.0);
        let end = (origin.y - LAND) / -direction.y;
        let flat = direction.x.hypot(direction.z);
        let step = if flat > 1e-4 {
            STEP / flat
        } else {
            (end - start).max(1.0)
        };
        let mut t = start;
        while t <= end + step {
            let at = origin + direction * t.min(end);
            if self.blocks(plan, at) {
                return Some(at);
            }
            t += step;
        }
        None
    }

    fn blocks(&self, plan: &CityPlan, at: Vec3) -> bool {
        let half = plan.half;
        if at.x.abs() >= half || at.z.abs() >= half {
            return at.y <= LAND;
        }
        if at.y <= 0.0 {
            return true;
        }
        let line = |v: f32| (((v + half) / super::STEP) as u32).min(plan.size - 1);
        let (col, row) = (line(at.x), line(at.z));
        let middle = |i: u32| (i as f32 + 0.5) * super::STEP - half;
        let inside = (at.x - middle(col)).abs() < HALF_LOT && (at.z - middle(row)).abs() < HALF_LOT;
        let top = self.tops[(row * plan.size + col) as usize];
        inside && at.y <= top
    }
}
