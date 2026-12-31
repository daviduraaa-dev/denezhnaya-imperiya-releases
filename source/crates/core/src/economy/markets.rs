//! Общие рынки дня: недвижимость и розница. Спрос города делят все компании и NPC-магазины.

use bevy_tasks::TaskPool;

use super::cities::Cities;
use super::firms::{Firms, market};
use super::shift::{Counter, Estate};
use crate::buildings::Property;
use crate::character::Stat;
use crate::company::{Company, EstateReport, Sale, UnitRef};
use crate::config::{MALL_BONUS, NO_BUY_WEIGHT, PROPERTY_MOVE};
use crate::country::{CityId, Country, PlotId};
use crate::market::{Seller, attractiveness, split_demand};
use crate::products::Product;
use crate::research::{fair_price, generation_line, novelty_factor};
use crate::rules::near;

/// Запись компании с номером `0`.
pub(super) type Of<T> = (usize, T);

/// Записи с одинаковым ключом вместе, группы — в порядке первого появления.
/// Порядок не зависит от потоков, поэтому и деньги складываются одинаково.
/// `key` — номер группы, меньше `count`.
fn groups<T: Copy>(entries: &[T], count: usize, key: impl Fn(&T) -> usize) -> Vec<Vec<T>> {
    const NONE: usize = usize::MAX;
    let mut places = vec![NONE; count];
    let mut groups: Vec<Vec<T>> = Vec::new();
    for entry in entries {
        let place = &mut places[key(entry)];
        if *place == NONE {
            *place = groups.len();
            groups.push(Vec::new());
        }
        groups[*place].push(*entry);
    }
    groups
}

/// Недвижимость: спрос города делится между зданиями одного вида, дома заселяются постепенно.
/// Возвращает клетки торговых центров.
pub(super) fn rent_out(
    country: &Country,
    cities: &mut Cities,
    companies: &mut [Company],
    estates: &[Of<Estate>],
) -> Vec<PlotId> {
    if estates.is_empty() {
        return Vec::new();
    }
    // офисам нужны предприятия: NPC-фирмы и здания компаний
    let mut businesses: Vec<_> = country
        .cities
        .iter()
        .map(|c| c.firms.len() as f64)
        .collect();
    let buildings = companies.iter().flat_map(|c| &c.buildings);
    for building in buildings.filter(|b| !b.stored && b.kind.def().property.is_none()) {
        if let Some(city) = country.city_of(building.plot) {
            businesses[city.index()] += 1.0;
        }
    }
    let count = country.cities.len() * Property::COUNT;
    let key = |(_, e): &Of<Estate>| e.city.index() * Property::COUNT + e.kind.index();
    for list in groups(estates, count, key) {
        let Estate { city, kind, .. } = list[0].1;
        let def = kind.def();
        let people = cities.get(city).people();
        let pool = people * def.pool + def.per_business * businesses[city.index()];
        let pool = list
            .iter()
            .fold(pool, |pool, (_, e)| pool - e.sold)
            .max(0.0);
        let total = list.iter().fold(0.0, |sum, (_, e)| sum + e.desired);
        let scale = if total > pool { pool / total } else { 1.0 };
        for (owner, estate) in list {
            let company = &mut companies[owner];
            let Some(building) = company.building_mut(estate.building) else {
                continue;
            };
            let target = estate.desired * scale;
            let mut occupied = building.occupied;
            occupied += (target - occupied) * PROPERTY_MOVE;
            if (target - occupied).abs() < 0.5 {
                occupied = target;
            }
            let income = occupied.floor() * building.rent / 30.0;
            building.occupied = occupied;
            building.estate = EstateReport {
                target,
                pool: pool.floor(),
                offered: (total + 0.5).floor(),
                income,
            };
            company.earn_at(estate.building, income);
            if kind == Property::Clinic {
                // клиники — частная медицина города
                cities.get_mut(city).beds += occupied;
            }
        }
    }
    let malls = estates.iter().filter(|(_, e)| e.kind == Property::Mall);
    malls.map(|(_, e)| e.plot).collect()
}

/// Рынок одного товара в одном городе.
struct Market {
    city: CityId,
    product: Product,
    counters: Vec<Of<Counter>>,
}

/// Кто сколько продаёт на рынке за день.
struct Outcome {
    demand: f64,
    /// Сначала прилавки компаний, затем NPC-магазины.
    sold: Vec<f64>,
}

/// Розница: спрос каждого города делится между магазинами компаний и NPC. Рынки считаются
/// одновременно, а продажи записываются по порядку.
pub(super) fn sell(
    pool: &TaskPool,
    country: &Country,
    cities: &mut Cities,
    firms: &mut Firms,
    companies: &mut [Company],
    counters: &[Of<Counter>],
    malls: &[PlotId],
) {
    let count = country.cities.len() * Product::COUNT;
    let markets = groups(counters, count, |(_, c)| market(c.city, c.product));
    let markets = markets.into_iter().map(|counters| Market {
        city: counters[0].1.city,
        product: counters[0].1.product,
        counters,
    });
    let markets: Vec<_> = markets.collect();
    let count = |m: &Market| outcome(country, cities, firms, companies, m, malls);
    let outcomes = super::parallel_map(pool, &markets, MARKETS_PER_TASK, count);
    for (market, Outcome { demand, sold }) in markets.iter().zip(outcomes) {
        let (ours, theirs) = sold.split_at(market.counters.len());
        for (&(owner, counter), &sold) in market.counters.iter().zip(ours) {
            let sold = record_sale(
                &mut companies[owner],
                counter.unit,
                market.product,
                sold,
                demand,
            );
            if market.product.def().pharmacy {
                cities.get_mut(market.city).drugs += sold;
            }
        }
        let shelves = firms.shelves_in(market.city, market.product).to_vec();
        for (shelf, sold) in shelves.into_iter().zip(theirs) {
            let share = if demand > 0.0 { sold / demand } else { 0.0 };
            firms.shelves[shelf as usize].share = Some(share);
        }
    }
}

/// Меньше рынков одним заданием считать невыгодно.
const MARKETS_PER_TASK: usize = 50;

fn record_sale(
    company: &mut Company,
    at: UnitRef,
    product: Product,
    sold: f64,
    demand: f64,
) -> f64 {
    let Some(unit) = company.unit_mut(at) else {
        return 0.0;
    };
    let sold = unit.stock.take(product, sold).amount;
    let money = sold * unit.price(product);
    unit.report.sold += sold;
    unit.report.sales.push(Sale {
        product,
        sold,
        demand,
    });
    company.earn_at(at.building, money);
    let goods = company.goods_at(at.building, product);
    goods.sold += sold;
    goods.earned += money;
    sold
}

fn outcome(
    country: &Country,
    cities: &Cities,
    firms: &Firms,
    companies: &[Company],
    market: &Market,
    malls: &[PlotId],
) -> Outcome {
    let Market { city, product, .. } = *market;
    let base = product.def().base_price;
    let shelves = firms.shelves_in(city, product).iter();
    let shelves = || shelves.clone().map(|&i| &firms.shelves[i as usize]);
    let stock = |(owner, counter): &Of<Counter>| {
        let unit = companies[*owner].unit(counter.unit);
        unit.and_then(|u| u.stock.get(product))
            .copied()
            .unwrap_or_default()
    };

    // покупатели сравнивают поколение с самым новым на рынке города, с поправкой на свой возраст
    let has_generations = generation_line(product).is_some();
    let age = cities.get(city).age;
    let whole = |generation: f64| (generation + 0.5).floor();
    let newest = if has_generations {
        let ours = market.counters.iter().map(stock);
        let ours = ours.filter(|lot| lot.amount > 0.0);
        let ours = ours.map(|lot| whole(lot.generation.unwrap_or(0.0)));
        let theirs = shelves().map(|s| f64::from(s.price.generation));
        ours.chain(theirs).fold(0.0, f64::max)
    } else {
        0.0
    };
    let appeal = |price: f64, quality: f64, brand: f64, generation: f64| {
        if !has_generations {
            return attractiveness(price, quality, brand, base);
        }
        let generation = whole(generation);
        let fair = fair_price(product, base, generation, age);
        attractiveness(price, quality, brand, fair) * novelty_factor(generation, newest, age)
    };

    let ours = market.counters.iter().map(|entry| {
        let (owner, counter) = entry;
        let (company, lot) = (&companies[*owner], stock(entry));
        let building = company.building(counter.unit.building);
        let Some((building, unit)) = building.zip(company.unit(counter.unit)) else {
            return Seller {
                attractiveness: 0.0,
                cap: 0.0,
            };
        };
        let mut attractiveness = 0.0;
        if lot.amount > 0.0 {
            let brand = company.brand[product.index()];
            let mall = malls
                .iter()
                .any(|&mall| near(country, mall, counter.plot, 1));
            attractiveness = appeal(
                unit.price(product),
                lot.quality,
                brand,
                lot.generation.unwrap_or(0.0),
            ) * company.stats.bonus(Stat::Charisma, 0.01)
                * company.affairs.demand()
                * counter.traffic
                * if mall { MALL_BONUS } else { 1.0 };
        }
        let capacity = unit.kind.effective_capacity(
            unit.level,
            unit.product,
            building.effort(unit),
            &company.stats,
            &company.studied,
        );
        Seller {
            attractiveness,
            cap: lot.amount.min((capacity * counter.share).floor()),
        }
    });
    let theirs = shelves().map(|shelf| Seller {
        attractiveness: appeal(
            shelf.price.now,
            shelf.quality,
            shelf.brand,
            f64::from(shelf.price.generation),
        ),
        cap: f64::INFINITY,
    });
    let sellers: Vec<_> = ours.chain(theirs).collect();
    let demand = cities.demand(country, city, product);
    Outcome {
        demand,
        sold: split_demand(demand, &sellers, NO_BUY_WEIGHT),
    }
}
