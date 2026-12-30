//! Новости: мировые (крупные компании, коллапсы, массовая миграция, первые технологии)
//! и региональные (всё помельче).

use super::cities::Cities;
use crate::company::Company;
use crate::country::{CityId, Country};
use crate::products::Product;
use crate::research::{Line, Studied};
use crate::units::UnitKind;
use di_lang::{Phrase, phrase};

/// Сколько последних мировых и региональных новостей хранится.
pub const MAX_WORLD: usize = 60;
pub const MAX_REGION: usize = 200;

/// Доли рынка страны, о которых пишут мировые новости.
const COUNTRY_SHARES: [f64; 3] = [0.1, 0.25, 0.5];
/// Доля рынка города, с которой компания — его лидер.
const CITY_LEADER: f64 = 0.4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    World,
    Region,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct NewsItem {
    /// День мира.
    pub day: u32,
    pub city: Option<CityId>,
    pub text: Phrase,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct News {
    /// От старых к новым, не больше [`MAX_WORLD`] и [`MAX_REGION`].
    pub world: Vec<NewsItem>,
    pub region: Vec<NewsItem>,
    /// Лучшие этапы исследований в стране.
    pub firsts: Studied,
}

/// О каких успехах компании уже написали: каждая новость — один раз.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Fame {
    /// Наибольшая объявленная доля рынка страны.
    pub country: Vec<(Product, f64)>,
    pub cities: Vec<(Product, CityId)>,
}

/// Спрос страны на товары сегодня: считается один раз и только на те, что кто-то продаёт.
pub(super) type CountryDemands = [Option<f64>; Product::COUNT];

/// Прибавить `n` к записи с этим ключом.
fn tally<K: PartialEq>(list: &mut Vec<(K, f64)>, key: K, n: f64) {
    match list.iter_mut().find(|(k, _)| *k == key) {
        Some((_, sum)) => *sum += n,
        None => list.push((key, n)),
    }
}

impl News {
    pub fn add(&mut self, scope: Scope, day: u32, city: Option<CityId>, text: Phrase) {
        let (list, max) = match scope {
            Scope::World => (&mut self.world, MAX_WORLD),
            Scope::Region => (&mut self.region, MAX_REGION),
        };
        if list.len() >= max {
            list.remove(0);
        }
        list.push(NewsItem { day, city, text });
    }

    /// Новый этап исследований: первый в стране — мировая новость.
    pub fn technology(&mut self, day: u32, company: &Phrase, line: Line, stage: u32) {
        let (what, name) = (line.stage_name(stage), line.def().name);
        if stage > self.firsts.get(line) {
            self.firsts.set(line, stage);
            let text = phrase!(
                "«{company}» первым в стране освоил «{what}» ({name}).",
                company,
                what,
                name
            );
            self.add(Scope::World, day, None, text);
        } else {
            let text = phrase!("«{company}» освоил «{what}» ({name}).", company, what, name);
            self.add(Scope::Region, day, None, text);
        }
    }

    /// Крупные продавцы: доля рынка страны и лидерство в городах по продажам за сегодня.
    pub(super) fn sales(
        &mut self,
        country: &Country,
        cities: &Cities,
        demands: &mut CountryDemands,
        company: &mut Company,
    ) {
        let (mut sold, mut by_city) = (Vec::new(), Vec::new());
        for building in company.buildings.iter().filter(|b| !b.stored) {
            let Some(city) = country.city_of(building.plot) else {
                continue;
            };
            for (_, unit) in building.units() {
                if unit.kind != UnitKind::Retail || unit.report.sold <= 0.0 {
                    continue;
                }
                for sale in &unit.report.sales {
                    tally(&mut sold, sale.product, sale.sold);
                    tally(&mut by_city, (sale.product, city), sale.sold);
                }
            }
        }
        let (day, name, fame) = (cities.day, &company.name, &mut company.fame);
        for (product, n) in sold {
            let demand = *demands[product.index()]
                .get_or_insert_with(|| cities.country_demand(country, product));
            let share = if demand > 0.0 { n / demand } else { 0.0 };
            for level in COUNTRY_SHARES {
                let known = fame.country.iter_mut().find(|(p, _)| *p == product);
                if share < level || known.as_ref().is_some_and(|(_, best)| *best >= level) {
                    continue;
                }
                match known {
                    Some((_, best)) => *best = level,
                    None => fame.country.push((product, level)),
                }
                let (what, percent) = (product.def().name, (share * 100.0).floor());
                let text = phrase!(
                    "«{name}» продаёт {percent}% всего товара «{what}» в стране.",
                    name,
                    percent,
                    what
                );
                self.add(Scope::World, day, None, text);
            }
        }
        for ((product, city), n) in by_city {
            let demand = cities.demand(country, city, product);
            let leader = demand > 0.0 && n / demand >= CITY_LEADER;
            if leader && !fame.cities.contains(&(product, city)) {
                fame.cities.push((product, city));
                let (what, place) = (product.def().name, &country.city(city).name);
                let percent = (n / demand * 100.0).floor();
                let text = phrase!(
                    "«{name}» — лидер рынка «{what}» в «{place}»: {percent}% покупок.",
                    name,
                    what,
                    place,
                    percent
                );
                self.add(Scope::Region, day, Some(city), text);
            }
        }
    }
}
