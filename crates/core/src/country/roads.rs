//! Линии дорог: две магистрали города и мосты на них.
//!
//! Магистрали идут по линии сетки между клетками `mid − 1` и `mid`: при нечётной стороне центр города —
//! середина квартала, и дорога ровно по центру прошла бы сквозь застройку.

use std::ops::Range;

use super::{CELL, City, CityId, CityPlots, Country};

/// Вдоль какой оси идёт дорога.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    X,
    Z,
}

/// Непрерывный кусок магистрали.
#[derive(Clone, Debug, PartialEq)]
pub struct Highway {
    pub axis: Axis,
    /// Клетки вдоль оси, мимо которых идёт кусок.
    pub cells: Range<u32>,
}

/// Магистрали города. Узкую воду они пересекают мостом, в море обрываются.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Highways {
    pub runs: Vec<Highway>,
    /// Клетки вдоль оси, где дорога идёт мостом.
    pub bridges: Vec<(Axis, u32)>,
}

impl City {
    /// Номер линии сетки, по которой идут обе магистрали.
    pub const fn mid(&self) -> u32 {
        self.size / 2
    }

    /// Где линия сетки с номером `0..=size` лежит в координатах города.
    pub fn grid_line(&self, line: u32) -> f64 {
        f64::from(line) * CELL - self.half()
    }

    /// Положение обеих магистралей: x той, что идёт вдоль z, и z той, что вдоль x.
    pub fn highway(&self) -> f64 {
        self.grid_line(self.mid())
    }

    /// Перекрёсток, ближайший к центральному району: здесь появляется игрок.
    pub fn crossroads(&self) -> (f64, f64) {
        let line = |v: f64| {
            let nearest = ((v + self.half()) / CELL + 0.5).floor();
            self.grid_line(nearest.clamp(1.0, f64::from(self.size) - 1.0) as u32)
        };
        let core = &self.districts[0];
        (line(core.x), line(core.z))
    }
}

/// Мост строится, если суша не дальше стольких клеток с обеих сторон.
const BRIDGE_REACH: u32 = 4;

impl Country {
    pub fn highways(&self, city: CityId) -> Highways {
        let mut out = Highways::default();
        for axis in [Axis::X, Axis::Z] {
            add_highway(self.city(city), self.plots(city), axis, &mut out);
        }
        out
    }
}

fn add_highway(city: &City, plots: &CityPlots, axis: Axis, out: &mut Highways) {
    let mid = city.mid();
    // есть ли суша хотя бы с одной стороны магистрали
    let land = |i: u32| {
        [mid - 1, mid].into_iter().any(|side| {
            let (col, row) = match axis {
                Axis::X => (i, side),
                Axis::Z => (side, i),
            };
            !plots[(row * city.size + col) as usize].water
        })
    };
    let mut start = None;
    for i in 0..city.size {
        let on_land = land(i);
        let bridge = !on_land
            && (i.saturating_sub(BRIDGE_REACH)..i).any(land)
            && (i + 1..city.size.min(i + 1 + BRIDGE_REACH)).any(land);
        if bridge {
            out.bridges.push((axis, i));
        }
        if on_land || bridge {
            start.get_or_insert(i);
        } else if let Some(from) = start.take() {
            out.runs.push(Highway {
                axis,
                cells: from..i,
            });
        }
    }
    if let Some(from) = start {
        out.runs.push(Highway {
            axis,
            cells: from..city.size,
        });
    }
}
