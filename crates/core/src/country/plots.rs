//! Клетки города: районы, вода, цена земли, климат, застройка, недра и участки фирм.

use std::ops::Deref;

use super::{City, CityId, Country, Decor, Deposit, DepositId, FirmId, PlotId, SEED, length};
use crate::buildings::Zone;
use crate::noise::noise;
use crate::random::Random;
use crate::rounding::round1000;

#[derive(Clone, Debug, PartialEq)]
pub struct Plot {
    /// Цена земли без построек.
    pub land: f64,
    /// Цена покупки: с выкупом и сносом застройки или с правом на недра.
    pub price: f64,
    pub zone: Zone,
    /// Номер района в [`City::districts`].
    pub district: u8,
    pub water: bool,
    /// Суша рядом с водой.
    pub shore: bool,
    /// Плодородие `5..=100`.
    pub fertility: u8,
    /// Температура, °C.
    pub temp: i8,
    /// Влажность `5..=100`, %.
    pub humidity: u8,
    pub decor: Option<Decor>,
    pub deposit: Option<DepositId>,
    /// Месторождение находит только разведка.
    pub hidden: bool,
    /// Участок занят NPC-фирмой.
    pub firm: Option<FirmId>,
}

/// Клетки одного города рядами с севера; разыменовывается в срез.
#[derive(Debug, PartialEq)]
pub struct CityPlots {
    plots: Box<[Plot]>,
    /// Клетки месторождений и фирм в порядке списков [`City::deposits`] и [`City::firms`].
    pub(super) deposits: Vec<Option<PlotId>>,
    pub(super) firms: Vec<PlotId>,
}

impl Deref for CityPlots {
    type Target = [Plot];

    fn deref(&self) -> &[Plot] {
        &self.plots
    }
}

/// Какой бывает застройка района. Вероятности умножаются на плотность города, кроме леса и холмов.
const fn decor_chances(zone: Zone) -> &'static [(Decor, f64)] {
    match zone {
        Zone::Center => &[(Decor::Tower, 0.62), (Decor::Park, 0.1)],
        Zone::Residential => &[
            (Decor::Midrise, 0.42),
            (Decor::Houses, 0.15),
            (Decor::Park, 0.07),
        ],
        Zone::Suburb => &[(Decor::Houses, 0.6)],
        Zone::Coast => &[(Decor::Houses, 0.2)],
        Zone::Industrial => &[(Decor::Warehouse, 0.35)],
        Zone::Farmland => &[(Decor::Barn, 0.04)],
        Zone::Hills => &[(Decor::Rocks, 0.2)],
        Zone::Forest => &[(Decor::Trees, 1.0)],
    }
}

fn pick_decor(zone: Zone, density: f64, rng: &mut Random) -> Option<Decor> {
    let scale = match zone {
        Zone::Forest | Zone::Hills => 1.0,
        _ => density,
    };
    let mut roll = rng.number();
    for &(decor, chance) in decor_chances(zone) {
        if roll < chance * scale {
            return Some(decor);
        }
        roll -= chance * scale;
    }
    None
}

/// Номер района: ближайший с учётом веса.
fn district_at(city: &City, x: f64, z: f64) -> usize {
    let mut best = (0, f64::INFINITY);
    for (i, d) in city.districts.iter().enumerate() {
        let dist = distance((x, z), (d.x, d.z)) / d.weight;
        if dist < best.1 {
            best = (i, dist);
        }
    }
    best.0
}

fn distance(a: (f64, f64), b: (f64, f64)) -> f64 {
    ((a.0 - b.0) * (a.0 - b.0) + (a.1 - b.1) * (a.1 - b.1)).sqrt()
}

impl CityPlots {
    pub(super) fn new(country: &Country, id: CityId) -> Self {
        let mut draft = Draft::new(country.city(id), id);
        draft.mark_shores();
        let mut deposits = draft.place_deposits(country, false);
        draft.add_decor_price();
        let firms = draft.place_firms(country);
        for (plot, late) in deposits.iter_mut().zip(draft.place_deposits(country, true)) {
            *plot = plot.or(late);
        }
        Self {
            plots: draft.plots.into_boxed_slice(),
            deposits,
            firms,
        }
    }
}

/// Черновик города: клетки и их центры.
struct Draft<'a> {
    city: &'a City,
    plots: Vec<Plot>,
    centers: Vec<(f64, f64)>,
}

impl<'a> Draft<'a> {
    fn new(city: &'a City, id: CityId) -> Self {
        let first = city.first_plot.0;
        let ids = (first..first + city.plot_count()).map(PlotId);
        let centers: Vec<_> = ids.map(|id| city.plot_center(id)).collect();
        let mut rng = Random::new(SEED + id.seed());
        let seed = id.seed() as f64 * 13.7;
        let plots = centers.iter();
        let plots = plots
            .map(|&at| new_plot(city, at, seed, &mut rng))
            .collect();
        Self {
            city,
            plots,
            centers,
        }
    }

    fn id(&self, index: usize) -> PlotId {
        PlotId(self.city.first_plot.0 + index as u32)
    }

    fn index(&self, plot: PlotId) -> usize {
        plot.index() - self.city.first_plot.index()
    }

    /// Берег: суша, у которой хотя бы одна из восьми соседних клеток — вода. Там влажнее.
    fn mark_shores(&mut self) {
        for i in 0..self.plots.len() {
            if self.plots[i].water {
                continue;
            }
            let mut near = self.city.neighbors(self.id(i), 1);
            if near.any(|id| self.plots[self.index(id)].water) {
                self.plots[i].shore = true;
                self.plots[i].humidity = (self.plots[i].humidity + 15).min(100);
            }
        }
    }

    /// Подходящая клетка, ближайшая к точке; из равных — первая.
    fn nearest(&self, x: f64, z: f64, fits: impl Fn(&Plot) -> bool) -> Option<usize> {
        let mut best = (None, f64::INFINITY);
        for (i, (plot, &(px, pz))) in self.plots.iter().zip(&self.centers).enumerate() {
            if fits(plot) {
                let dist = length(px - x, pz - z);
                if dist < best.1 {
                    best = (Some(i), dist);
                }
            }
        }
        best.0
    }

    /// Месторождения: сначала обычные, а после фирм — поздние (нефть), на пустых клетках.
    fn place_deposits(&mut self, country: &Country, late: bool) -> Vec<Option<PlotId>> {
        let ids = self.city.deposits.iter();
        ids.map(|&id| {
            let deposit = country.deposit(id);
            if deposit.late != late {
                return None;
            }
            let index = if late {
                self.nearest(deposit.x, deposit.z, is_empty)?
            } else {
                self.deposit_spot(deposit)
            };
            let plot = &mut self.plots[index];
            plot.deposit = Some(id);
            plot.hidden = deposit.hidden;
            plot.decor = None;
            plot.price = round1000(25_000.0 * deposit.richness);
            Some(self.id(index))
        })
        .collect()
    }

    fn deposit_spot(&self, deposit: &Deposit) -> usize {
        let free = |p: &Plot| !p.water && p.deposit.is_none();
        let under = self.city.plot_under(deposit.x, deposit.z);
        under
            .map(|id| self.index(id))
            .filter(|&i| free(&self.plots[i]))
            .or_else(|| {
                let near = || self.nearest(deposit.x, deposit.z, free);
                deposit.nearest.then(near).flatten()
            })
            .unwrap_or_else(|| panic!("плохая клетка месторождения {}", deposit.key))
    }

    fn add_decor_price(&mut self) {
        for plot in &mut self.plots {
            if let Some(decor) = plot.decor {
                let def = decor.def();
                plot.price = round1000(plot.land * def.land + def.add);
            }
        }
    }

    /// Фирма занимает свободную клетку своего района, ближайшую к центру города.
    /// В созданном городе подойдёт любая свободная, если в районе места нет.
    fn place_firms(&mut self, country: &Country) -> Vec<PlotId> {
        let core = self.city.districts[0];
        let ids = self.city.firms.iter();
        ids.map(|&id| {
            let firm = country.firm(id);
            let own = |p: &Plot| p.zone == firm.zone && is_empty(p);
            let index = self
                .nearest(core.x, core.z, own)
                .or_else(|| {
                    let any = || self.nearest(core.x, core.z, is_empty);
                    self.city.generated.then(any).flatten()
                })
                .unwrap_or_else(|| panic!("нет клетки для фирмы {}", firm.key));
            self.plots[index].firm = Some(id);
            self.id(index)
        })
        .collect()
    }
}

/// Суша без застройки, руды и фирм.
fn is_empty(plot: &Plot) -> bool {
    !plot.water && plot.decor.is_none() && plot.firm.is_none() && plot.deposit.is_none()
}

/// Клетка с центром `at`: район, вода, цена земли, климат и застройка. `seed` — сдвиг шума города.
fn new_plot(city: &City, at: (f64, f64), seed: f64, rng: &mut Random) -> Plot {
    let (x, z) = at;
    let district = district_at(city, x, z);
    let zone = city.districts[district].zone;
    let water = city.water.iter().any(|w| w.contains(x, z));

    let core = city.districts[0];
    let from_core = distance(at, (core.x, core.z));
    let near_core = (1.0 - from_core / (city.half() * 1.2)).max(0.0);
    let land = round1000(city.land_base * zone.def().land * (0.5 + near_core)).max(1000.0);

    // климат клетки: плавный шум и особенности района
    let climate = &city.climate;
    let fertility =
        climate.fertility + 45.0 * noise(x / 600.0, z / 600.0, seed) + zone.def().fertility;
    let chill = if zone == Zone::Hills { 3.0 } else { 0.0 };
    let temp = climate.temp + 6.0 * noise(x / 900.0, z / 900.0, seed + 5.0) - chill;
    let humidity = climate.humidity + 30.0 * noise(x / 700.0, z / 700.0, seed + 9.0);

    Plot {
        land,
        price: land,
        zone,
        district: district as u8,
        water,
        shore: false,
        fertility: fertility.clamp(5.0, 100.0) as u8,
        temp: (temp + 0.5).floor() as i8,
        humidity: humidity.clamp(5.0, 100.0) as u8,
        // у воды генератор не тратится
        decor: if water {
            None
        } else {
            pick_decor(zone, city.density, rng)
        },
        deposit: None,
        hidden: false,
        firm: None,
    }
}
