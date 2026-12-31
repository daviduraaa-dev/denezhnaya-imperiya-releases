//! Какие компании можно считать одновременно.
//!
//! Компании мешают друг другу только на складах NPC-фирм и в нанятых автопарках. Если заказов
//! всех компаний вместе не больше, чем есть на складе, порядок неважен. Иначе компании, которым
//! нужен этот склад, объединяются в группу и считаются в ней по очереди, как в исходной игре.
//! Нанимателей одного автопарка — тоже. Группы независимы, и итог в точности равен расчёту всех
//! компаний подряд.

use bevy_tasks::{ParallelSliceMut, TaskPool};

use super::shift::{Results, Shift, Today, Trade};
use crate::company::{Company, CompanyId, Source};
use crate::country::HaulierId;
use crate::units::UnitKind;

/// Рабочий день всех компаний. Возвращает их итоги и покупки у NPC-фирм, по порядку компаний.
pub(super) fn run(
    pool: &TaskPool,
    today: Today,
    companies: &mut [Company],
) -> (Vec<Results>, Vec<(usize, f64)>) {
    let groups = groups(today, companies);
    run_groups(pool, today, companies, &groups)
}

fn run_groups(
    pool: &TaskPool,
    today: Today,
    companies: &mut [Company],
    groups: &[Vec<usize>],
) -> (Vec<Results>, Vec<(usize, f64)>) {
    let mut companies: Vec<_> = companies.iter_mut().map(Some).collect();
    let mut groups: Vec<Vec<_>> = groups
        .iter()
        .map(|group| {
            group
                .iter()
                .filter_map(|&i| Some((i, companies[i].take()?)))
                .collect()
        })
        .collect();
    let work = |group: &mut Vec<(usize, &mut Company)>| {
        let mut trade = Trade::default();
        let run = |(i, company): &mut (usize, &mut Company)| {
            let results = Shift::new(today, CompanyId(*i as u32), company, &mut trade).run();
            (*i, results, std::mem::take(&mut trade.taken))
        };
        group.iter_mut().map(run).collect::<Vec<_>>()
    };
    let mut done: Vec<_> = if let [only] = &mut groups[..] {
        work(only)
    } else {
        let parts = groups.par_chunk_map_mut(pool, 1, |_, part| {
            part.iter_mut().flat_map(work).collect::<Vec<_>>()
        });
        parts.into_iter().flatten().collect()
    };
    done.sort_unstable_by_key(|(i, ..)| *i);
    let mut taken = Vec::new();
    let results = done.into_iter().map(|(_, results, mut bought)| {
        taken.append(&mut bought);
        results
    });
    (results.collect(), taken)
}

/// Группы компаний, внутри которых нужен порядок. И группы, и компании в них — по возрастанию.
fn groups(today: Today, companies: &[Company]) -> Vec<Vec<usize>> {
    let Today { firms, hired, .. } = today;
    // наибольший возможный заказ каждой компании на каждый склад
    let mut orders: Vec<(usize, usize, f64)> = Vec::new();
    // кто какой автопарк нанимает
    let mut renters: Vec<(usize, usize)> = Vec::new();
    for (i, company) in companies.iter().enumerate() {
        let buildings = company.buildings.iter().filter(|b| !b.stored);
        for (b, unit) in buildings.flat_map(|b| b.units().map(move |(_, u)| (b, u))) {
            if let Some(chosen @ HaulierId::Hired { .. }) = unit.carrier {
                let fleet = hired.hauliers.iter().position(|h| h.id == chosen);
                renters.extend(fleet.map(|fleet| (fleet, i)));
            }
            let products = unit.products().count() as f64;
            // заказ закупки ограничен её мощностью; остальным NPC не продают, но проверим и их
            let most = if unit.kind == UnitKind::Purchase {
                let capacity = unit.kind.effective_capacity(
                    unit.level,
                    unit.product,
                    b.effort(unit),
                    &company.stats,
                    &company.studied,
                );
                (capacity / products).floor()
            } else {
                f64::INFINITY
            };
            for source in &unit.sources {
                let Source::Firm(firm) = *source else {
                    continue;
                };
                let offers = unit.products().filter_map(|p| firms.offer_index(firm, p));
                orders.extend(offers.map(|offer| (offer, i, most)));
            }
        }
    }
    orders.sort_unstable_by_key(|&(offer, company, _)| (offer, company));

    let mut leaders: Vec<_> = (0..companies.len()).collect();
    for orders in orders.chunk_by(|a, b| a.0 == b.0) {
        let wanted = orders.iter().fold(0.0, |sum, (_, _, most)| sum + most);
        if wanted > firms.offers[orders[0].0].stock.floor() {
            for pair in orders.windows(2) {
                unite(&mut leaders, pair[0].1, pair[1].1);
            }
        }
    }
    renters.sort_unstable();
    for pair in renters.windows(2).filter(|pair| pair[0].0 == pair[1].0) {
        unite(&mut leaders, pair[0].1, pair[1].1);
    }
    let mut groups: Vec<Vec<usize>> = vec![Vec::new(); companies.len()];
    for i in 0..companies.len() {
        groups[leader(&leaders, i)].push(i);
    }
    groups.retain(|group| !group.is_empty());
    groups
}

fn unite(leaders: &mut [usize], a: usize, b: usize) {
    let (a, b) = (leader(leaders, a), leader(leaders, b));
    leaders[a.max(b)] = a.min(b);
}

/// Первая компания группы.
fn leader(leaders: &[usize], mut i: usize) -> usize {
    while leaders[i] != i {
        i = leaders[i];
    }
    i
}

#[cfg(test)]
mod tests {
    use bevy_tasks::TaskPoolBuilder;

    use super::*;
    use crate::buildings::{Building, CompanyStage};
    use crate::company::{BuildingId, OwnedBuilding, Unit};
    use crate::country::{Country, FirmId, SEED};
    use crate::economy::World;
    use crate::finance::OpenFleets;

    /// 60 компаний закупают у тех же 12 фирм: кому-то товара хватает, кому-то нет.
    #[test]
    fn groups_give_the_same_day_as_one_queue() {
        let pool = TaskPoolBuilder::new().num_threads(4).build();
        let country = Country::new(&pool);
        let mut world = World::new(&country, SEED);
        let sellers = country.firms.iter().enumerate();
        let sellers = sellers.filter(|(_, firm)| !firm.offers.is_empty()).take(12);
        let sellers: Vec<_> = sellers.collect();
        let company = |i: usize| {
            let mut company = Company::new(CompanyStage::Sole);
            let plot = country.cities[i % 5].first_plot;
            let mut building = OwnedBuilding::new(BuildingId(1), Building::Store, plot);
            // первые 20 компаний спорят за три склада, у остальных покупки мельче
            let (index, firm) = if i < 20 {
                sellers[i % 3]
            } else {
                sellers[3 + i % 9]
            };
            let mut unit = Unit::new(UnitKind::Purchase, Some(firm.offers[0].product));
            unit.level = if i < 20 { 9 } else { 1 };
            unit.staff = f64::from(unit.kind.workers(unit.level));
            unit.sources = vec![Source::Firm(FirmId(index as u16)), Source::Port];
            building.units[0] = Some(unit);
            company.buildings = vec![building];
            company
        };
        let mut companies: Vec<_> = (0..60).map(company).collect();
        let mut queue = companies.clone();
        world.firms.begin_day(0);
        let today = Today {
            country: &country,
            cities: &world.cities,
            firms: &world.firms,
            banks: &[],
            hired: &OpenFleets::default(),
        };
        let found = groups(today, &companies);
        assert!((4..=45).contains(&found.len()), "групп: {}", found.len());
        assert!(found.iter().any(|group| group.len() > 3));
        let (_, taken) = run_groups(&pool, today, &mut companies, &found);
        let everyone = [(0..60).collect()];
        let (_, expected) = run_groups(&pool, today, &mut queue, &everyone);
        assert_eq!(taken, expected);
        assert!(companies == queue);
        assert!(taken.len() >= 30, "покупок: {}", taken.len());
    }
}
