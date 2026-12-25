//! Живой город: какой номер актёра у какой модели и что с ней случилось. Само движение считает
//! `toon/motion.wesl`, номера и события ему передаёт [`Motion`].

use std::collections::HashMap;

use bevy::prelude::*;
use di_core::PlotId;
pub use di_game::toon::motion::Event;
use di_game::{
    lobby::Quality,
    toon::motion::{ACTORS, Motion},
};

use super::{
    GameCountry,
    chunk::Overrides,
    plan::CityPlan,
    simulation::{Current, Session},
    stream::ActiveCity,
};

/// Моделей на участке игрока: дом, набор серии и два украшения. Номера выдаются с запасом.
const LOT: u32 = 8;

/// Номера актёров по клеткам. Застройка плана пронумерована подряд, участки игрока получают новые номера
/// при каждой перестройке: старый меш, пока его не заменили, двигается по-старому.
#[derive(Clone, Debug, Default)]
pub struct Slots {
    /// Номер первой уличной модели клетки, за ней идут модели участка.
    first: Vec<u32>,
    lots: HashMap<usize, u32>,
    next: u32,
}

impl Slots {
    pub fn new(plan: &CityPlan) -> Self {
        let mut next = 1;
        let first = plan.cells.iter().map(|cell| {
            let start = next;
            next += (cell.street.models.len() + cell.lot.models.len()) as u32;
            start
        });
        Self {
            first: first.collect(),
            lots: HashMap::new(),
            next,
        }
    }

    /// Номер модели `index` на улице клетки; 0 — номера кончились, модель стоит.
    pub fn street(&self, cell: usize, index: usize) -> u32 {
        bounded(self.first[cell] + index as u32)
    }

    pub fn lot(&self, plan: &CityPlan, cell: usize, index: usize) -> u32 {
        match self.lots.get(&cell) {
            Some(_) if index as u32 >= LOT => 0,
            Some(first) => bounded(first + index as u32),
            None => {
                bounded(self.first[cell] + (plan.cells[cell].street.models.len() + index) as u32)
            }
        }
    }

    /// Выдать новые номера изменившимся участкам. Занятые `self` номера не выдаются.
    pub fn renew(&self, plan: &CityPlan, overrides: &Overrides, changed: &[usize]) -> Self {
        let start = Self::new(plan).next;
        let mut out = self.clone();
        for cell in changed {
            out.lots.remove(cell);
        }
        let room = (ACTORS as u32).saturating_sub(start) / LOT;
        for &cell in changed.iter().filter(|c| overrides.contains_key(c)) {
            let busy = |n: u32| self.lots.values().chain(out.lots.values()).any(|&l| l == n);
            let free = (0..room)
                .map(|i| start + ((out.next - start) / LOT + i) % room * LOT)
                .find(|&n| !busy(n));
            let Some(free) = free else { continue };
            out.next = free + LOT;
            out.lots.insert(cell, free);
        }
        out
    }
}

fn bounded(actor: u32) -> u32 {
    if (actor as usize) < ACTORS { actor } else { 0 }
}

/// Тронуть здание на участке: навели, щёлкнули, подошли.
#[derive(Message, Clone, Copy, Debug)]
pub struct Poke {
    pub plot: PlotId,
    pub event: Event,
}

#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LifeSystems;

pub struct LifePlugin;

impl Plugin for LifePlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Poke>().add_systems(
            Update,
            (pace, poke.run_if(resource_exists::<ActiveCity>)).in_set(LifeSystems),
        );
    }
}

/// Скорость станков — по скорости партии, граница движения — по качеству графики.
fn pace(
    session: Option<Res<Session>>,
    current: Res<Current>,
    active: Option<Res<ActiveCity>>,
    mut motion: ResMut<Motion>,
) {
    let speed = match (&session, &current.0) {
        (Some(_), Some(snapshot)) => snapshot.pace.rate as f32,
        _ => 1.0,
    };
    let fade = match active.map(|a| a.quality()) {
        Some(Quality::Medium) => (550.0, 750.0),
        Some(Quality::Low) => (350.0, 480.0),
        Some(Quality::Minimal) => (260.0, 380.0),
        _ => (850.0, 1100.0),
    };
    if motion.speed != speed || motion.fade != fade {
        (motion.speed, motion.fade) = (speed, fade);
    }
}

fn poke(
    mut pokes: MessageReader<Poke>,
    active: Res<ActiveCity>,
    country: Res<GameCountry>,
    mut motion: ResMut<Motion>,
) {
    for poke in pokes.read() {
        if country.0.city_of(poke.plot) != Some(active.id) {
            continue;
        }
        let cell = poke.plot.index() - country.0.city(active.id).first_plot.index();
        active.wake(&mut motion, cell, poke.event, 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::city::plan::Items;

    fn plan() -> CityPlan {
        let country =
            di_core::Country::new(bevy::tasks::ComputeTaskPool::get_or_init(Default::default));
        CityPlan::new(
            &country,
            &crate::city::catalog::of_project(),
            di_core::CityId(0),
        )
    }

    #[test]
    fn numbers_do_not_repeat_and_change_with_the_lot() {
        let plan = plan();
        let slots = Slots::new(&plan);
        let mut seen = std::collections::HashSet::new();
        for (i, cell) in plan.cells.iter().enumerate() {
            let street = (0..cell.street.models.len()).map(|n| slots.street(i, n));
            let lot = (0..cell.lot.models.len()).map(|n| slots.lot(&plan, i, n));
            for actor in street.chain(lot) {
                assert!(actor > 0, "столица помещается в таблицу");
                assert!(seen.insert(actor));
            }
        }
        let overrides: Overrides = [(3, Items::default()), (4, Items::default())].into();
        let built = slots.renew(&plan, &overrides, &[3, 4]);
        let again = built.renew(&plan, &overrides, &[3]);
        let main = |s: &Slots, cell| s.lot(&plan, cell, 0);
        assert!(!seen.contains(&main(&built, 3)));
        assert_ne!(main(&built, 3), main(&built, 4));
        assert_ne!(
            main(&built, 3),
            main(&again, 3),
            "перестройка — новый номер"
        );
        assert_eq!(main(&built, 4), main(&again, 4), "сосед не тронут");
        let sold = again.renew(&plan, &Overrides::new(), &[3, 4]);
        assert_eq!(main(&sold, 3), main(&slots, 3));
    }

    /// Одинаковые соседи не двигаются строем: у каждого свой сдвиг по времени.
    #[test]
    fn neighbours_are_out_of_step() {
        let plan = plan();
        let phase = |cell: &crate::city::plan::Cell| {
            let place = cell.lot.models.first()?;
            Some(di_game::toon::motion::phase(place))
        };
        let (mut pairs, mut same) = (0, 0);
        for two in plan.cells.windows(2) {
            if let (Some(a), Some(b)) = (phase(&two[0]), phase(&two[1])) {
                let gap = (a - b).abs();
                pairs += 1;
                same += usize::from(gap.min(1.0 - gap) < 0.02);
            }
        }
        assert!(pairs > 100);
        assert!(same * 12 < pairs, "строем двигаются {same} из {pairs}");
    }
}
