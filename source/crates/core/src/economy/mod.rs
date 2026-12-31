//! Живая экономика страны: один вызов [`World::run_day`] — один игровой день.
//!
//! Порядок дня: NPC-фирмы пополняют склады → города считают занятость и нанимают людей →
//! компании закупают, производят и продают оптом → недвижимость → розница → NPC-фирмы меняют
//! цены → вечер городов → вечер компаний и новости.
//!
//! Компании и рынки «город × товар» считаются одновременно. Каждая часть пишет только своё,
//! итоги сводятся в порядке компаний и рынков, а случайные числа у каждой части свои
//! ([`Purpose`]), поэтому результат побитово одинаков на любом числе потоков.

mod cities;
mod firms;
mod ledger;
mod markets;
mod news;
mod sale;
mod schedule;
mod shift;
mod work;

use bevy_tasks::{ParallelSlice, TaskPool};
use di_lang::phrase;

use crate::bots::Bot;
use crate::company::{Company, CompanyId};
use crate::country::{CityId, Country, FirmId};
use crate::finance::{Exchange, bank_offers, key_rate, open_fleets};
use crate::products::Product;
use crate::random::Random;
use crate::rivalry::Rivalry;
use crate::setup::Setup;

pub use cities::{Cities, CityState};
pub use firms::{Firms, Price, Retail, Wholesale};
pub use news::{Fame, MAX_REGION, MAX_WORLD, News, NewsItem, Scope};
pub use sale::SaleDemand;
pub use shift::drift;
pub use work::Worked;

use shift::{Results, Today};

/// Для чего нужен генератор случайных чисел: у каждой части дня он свой.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u64)]
pub enum Purpose {
    /// Цены NPC-магазинов: (день, фирма).
    Prices = 1,
    /// События городов: (день, 0). Города проходят по порядку: коллапс одного меняет остальные.
    Events = 2,
    /// Решения ботов: (день, номер компании).
    Bots = 3,
    /// Ивенты компаний и случайные ответы: (день, номер компании).
    Affairs = 4,
    /// Исход ответа на ивент: (день ивента, компания, ивент и ответ).
    Choices = 5,
    /// Меры городов и государства: (день, 0 или 1).
    Campaigns = 6,
    /// Условия городских банков: (0, город).
    Lenders = 7,
    /// Корпорации, которые становятся компаниями: (день, 0).
    Rivals = 8,
    /// Просьбы сотрудников, рекорды смен и ответы ботов: (день, номер компании и ивента).
    Spirit = 20,
}

impl Purpose {
    pub fn random(self, seed: i64, day: u32, part: u64) -> Random {
        Random::part(seed, &[self as u64, u64::from(day), part])
    }
}

/// Живое состояние страны: города, NPC-фирмы, компании и новости.
/// Неизменная карта — [`Country`] — хранится отдельно.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct World {
    /// Зерно случайных событий.
    pub seed: i64,
    pub cities: Cities,
    pub firms: Firms,
    /// По порядку номеров: первые раньше закупают и нанимают.
    pub companies: Vec<Company>,
    pub news: News,
    pub exchange: Exchange,
    /// Настройки партии.
    pub setup: Setup,
    /// Компании-боты, по возрастанию номеров.
    pub bots: Vec<Bot>,
    /// Скупки, поглощения и победа; в партию пишется отдельно, см. [`crate::save`].
    #[serde(skip)]
    pub rivalry: Rivalry,
}

impl World {
    pub fn new(country: &Country, seed: i64) -> Self {
        let cities = Cities::new(country);
        let exchange = Exchange::new(country, &cities);
        Self {
            seed,
            cities,
            exchange,
            firms: Firms::new(country),
            companies: Vec::new(),
            news: News::default(),
            setup: Setup::alone(),
            bots: Vec::new(),
            rivalry: Rivalry::default(),
        }
    }

    /// Прожить один день.
    pub fn run_day(&mut self, country: &Country, pool: &TaskPool) {
        let Self {
            seed,
            cities,
            firms,
            companies,
            news,
            ..
        } = self;
        firms.begin_day(cities.day);
        cities.begin_day(country, companies);
        hire(country, cities, companies);

        let banks = bank_offers(country, companies);
        let hired = open_fleets(country, companies);
        let today = Today {
            country,
            cities,
            firms,
            banks: &banks,
            hired: &hired,
        };
        let (results, taken) = schedule::run(pool, today, companies);
        for (offer, amount) in taken {
            firms.offers[offer].stock -= amount;
        }
        let estates = entries(&results, |r| &r.estates);
        let counters = entries(&results, |r| &r.counters);
        let malls = markets::rent_out(country, cities, companies, &estates);
        markets::sell(pool, country, cities, firms, companies, &counters, &malls);

        let day = cities.day;
        firms.end_day(|firm| Purpose::Prices.random(*seed, day, u64::from(firm.0)));
        let mut random = Purpose::Events.random(*seed, day, 0);
        cities.end_day(country, &mut random, news);
        let key = key_rate(cities.day, cities.list.iter().map(|c| c.economy));
        for results in &results {
            self.book_trips(&results.trips);
        }
        self.evening(country, key);
        self.exchange_day(country);
        let mut demands = [None; Product::COUNT];
        let (cities, news) = (&self.cities, &mut self.news);
        for (company, results) in self.companies.iter_mut().zip(results) {
            for (line, stage) in results.discoveries {
                news.technology(cities.day, &company.name, line, stage);
                company.notify(phrase!(
                    "Исследования · {line}: «{stage}» освоено!",
                    line = line.def().name,
                    stage = line.stage_name(stage)
                ));
            }
            if company.away {
                continue;
            }
            news.sales(country, cities, &mut demands, company);
        }
    }

    /// Вечер компаний: банки, бренд и месяц, затем расчёты между компаниями.
    fn evening(&mut self, country: &Country, key: f64) {
        let mut bankrupts = Vec::new();
        for id in (0..self.companies.len() as u32).map(CompanyId) {
            if self.companies[id.index()].away {
                continue;
            }
            let worth = self.net_worth(id);
            let company = &mut self.companies[id.index()];
            if company.bank_day(country, key, worth) {
                bankrupts.push(id);
            }
            let bot = self.bots.binary_search_by_key(&id, |b| b.company).is_ok();
            company.close_day(bot);
        }
        self.settle_banks();
        self.settle_freight();
        for id in bankrupts {
            self.wind_up(id);
        }
    }

    /// Коллапс чёрного рынка в городе: его вызывают события и чёрный рынок игрока.
    pub fn collapse(&mut self, country: &Country, city: CityId, random: &mut Random) {
        self.cities.collapse(country, city, random, &mut self.news);
    }
}

/// Отделы по очереди нанимают людей: свободные руки города общие для всех компаний.
fn hire(country: &Country, cities: &mut Cities, companies: &mut [Company]) {
    let here = companies.iter_mut().filter(|c| !c.away);
    let buildings = here.flat_map(|c| &mut c.buildings);
    for building in buildings.filter(|b| !b.stored) {
        let Some(city) = country.city_of(building.plot) else {
            continue;
        };
        for unit in building.units.iter_mut().flatten() {
            if unit.kind.workers(unit.level) > 0 {
                cities.staff(city, unit);
            }
        }
    }
}

/// Записи всех компаний подряд, с номером компании.
fn entries<T: Copy>(results: &[Results], list: impl Fn(&Results) -> &Vec<T>) -> Vec<(usize, T)> {
    let all = results.iter().enumerate();
    all.flat_map(|(i, r)| list(r).iter().map(move |entry| (i, *entry)))
        .collect()
}

/// Посчитать все элементы по порядку; мелкий список — без заданий, они дороже самой работы.
pub(crate) fn parallel_map<T: Sync, R: Send + 'static>(
    pool: &TaskPool,
    list: &[T],
    per_task: usize,
    count: impl Fn(&T) -> R + Send + Sync,
) -> Vec<R> {
    if list.len() <= per_task {
        return list.iter().map(count).collect();
    }
    let parts = list.par_chunk_map(pool, per_task, |_, part| {
        part.iter().map(&count).collect::<Vec<_>>()
    });
    parts.into_iter().flatten().collect()
}

/// Номер фирмы по её постоянному имени.
pub fn firm_by_key(country: &Country, key: &str) -> Option<FirmId> {
    let found = country.firms.iter().position(|f| f.key == key);
    found.map(|i| FirmId(i as u16))
}
