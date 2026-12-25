//! Кусок города: 4×4 клетки, всё неподвижное содержимое склеено в один-два меша.
//!
//! В исходной игре столица — ~24 700 деталей. Здесь у куска три уровня подробности, и каждый — один
//! меш непрозрачного и, если нужно, меш прозрачного.

use std::collections::HashMap;

use bevy::{
    camera::primitives::Aabb,
    math::{Vec3, Vec4},
    mesh::Mesh,
};
use di_core::country::CELL;
use di_game::{
    lobby::Quality,
    toon::{build::Builder, motion},
};

use super::{
    catalog::ModelId,
    life::Slots,
    models::Library,
    plan::{CityPlan, Items},
};

/// Клеток по стороне куска.
pub const SPAN: u32 = 4;
pub const SIDE: f32 = SPAN as f32 * CELL as f32;

/// Здания игрока по номеру клетки в городе.
pub type Overrides = HashMap<usize, Items>;

#[derive(Default)]
pub struct ChunkMeshes {
    pub opaque: Option<(Mesh, Aabb)>,
    pub clear: Option<(Mesh, Aabb)>,
    /// Описания актёров куска и виды, чьи суставы им нужны.
    pub actors: Vec<(u32, [Vec4; 4])>,
    pub rigs: Vec<ModelId>,
}

/// Кусков по стороне города.
pub fn per_side(size: u32) -> u32 {
    size.div_ceil(SPAN)
}

/// Середина куска: от неё считаются расстояние до камеры и координаты вершин.
pub fn center(plan: &CityPlan, chunk: u32) -> Vec3 {
    let n = per_side(plan.size);
    let at = |i: u32| (i as f32 + 0.5) * SIDE - plan.half;
    Vec3::new(at(chunk % n), 0.0, at(chunk / n))
}

pub fn cells(size: u32, chunk: u32) -> impl Iterator<Item = usize> {
    let n = per_side(size);
    let (col, row) = (chunk % n * SPAN, chunk / n * SPAN);
    (row..(row + SPAN).min(size))
        .flat_map(move |r| (col..(col + SPAN).min(size)).map(move |c| (r * size + c) as usize))
}

/// Кусок, в котором лежит клетка.
pub fn of_cell(size: u32, cell: usize) -> u32 {
    let (col, row) = (cell as u32 % size, cell as u32 / size);
    row / SPAN * per_side(size) + col / SPAN
}

#[allow(clippy::too_many_arguments)]
pub fn build(
    plan: &CityPlan,
    library: &Library,
    overrides: &Overrides,
    slots: &Slots,
    chunk: u32,
    level: usize,
    quality: Quality,
) -> ChunkMeshes {
    let offset = -center(plan, chunk);
    let mut out = Cells::default();
    let rings = match (quality, level) {
        (Quality::Minimal, _) => 5,
        (_, 2) => 6,
        (_, 1) => 9,
        _ => 12,
    };
    for cell in cells(plan.size, chunk) {
        let Some(content) = plan.cells.get(cell) else {
            continue;
        };
        let lot = overrides.get(&cell).unwrap_or(&content.lot);
        for (items, street) in [(&content.street, true), (lot, false)] {
            let actor = |i| match street {
                true => slots.street(cell, i),
                false => slots.lot(plan, cell, i),
            };
            out.items(library, items, offset, level, rings, quality, street, actor);
        }
    }
    out.rigs.sort_unstable();
    out.rigs.dedup();
    ChunkMeshes {
        opaque: out.shape.opaque.into_mesh(),
        clear: out.shape.clear.into_mesh(),
        actors: out.actors,
        rigs: out.rigs,
    }
}

/// Полупрозрачный макет здания с полной подробностью; `offset` переносит его к началу координат.
pub fn mockup(library: &Library, items: &Items, offset: Vec3, alpha: f32) -> Option<(Mesh, Aabb)> {
    let mut out = Cells::default();
    out.items(library, items, offset, 0, 12, Quality::High, false, |_| 0);
    let mut shape = out.shape.opaque;
    shape.append(out.shape.clear);
    shape.fade(alpha);
    shape.into_mesh()
}

#[derive(Default)]
struct Cells {
    shape: Builder,
    actors: Vec<(u32, [Vec4; 4])>,
    rigs: Vec<ModelId>,
}

impl Cells {
    /// `street` — уличные мелочи: на минимальном качестве их нет, дороги и разметка остаются.
    #[allow(clippy::too_many_arguments)]
    fn items(
        &mut self,
        library: &Library,
        items: &Items,
        offset: Vec3,
        level: usize,
        rings: u32,
        quality: Quality,
        street: bool,
        actor: impl Fn(usize) -> u32,
    ) {
        for solid in &items.solids {
            self.shape.opaque.solid(solid, offset, rings);
        }
        if street && quality == Quality::Minimal {
            return;
        }
        for (i, place) in items.models.iter().enumerate() {
            if place.small && (level == 2 || !quality.detailed()) {
                continue;
            }
            let number = actor(i);
            self.shape.model(library, place, offset, level, number);
            let Some(rig) = library.rig(place.model).filter(|_| number != 0) else {
                continue;
            };
            // украшение на крыше двигается вместе с домом под ним
            let main = &items.models[0];
            let above = i > 0 && !street && place.at.y > main.at.y + 3.0;
            let carrier = if above { actor(0) } else { 0 };
            let rows = motion::rows(&library.catalog, place, rig, carrier);
            self.actors.push((number, rows));
            self.rigs.push(place.model);
        }
    }
}
