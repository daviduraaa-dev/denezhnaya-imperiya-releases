//! Дневник предприятий для сводок: что каждое здание заработало, потратило, сделало, купило и
//! продало за каждый из последних [`DAYS`] дней.
//!
//! Расчёты экономики дневник не читают, по нему решают только боты: приносит ли дело прибыль.
//! В партию он не входит: лежит рядом, в файле `slot-N.stats`.
//! Без этого файла партия открывается как обычно, а сводки начинаются заново. Там же — дневные цены
//! акций для графика биржи.

use std::collections::{BTreeMap, VecDeque};
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::buildings::Building;
use crate::command::Game;
use crate::company::{BuildingId, Company, OwnedBuilding, Turnover};
use crate::config::WHOLESALE_RATE;
use crate::country::PlotId;
use crate::finance::Stock;
use crate::products::Product;

/// Сколько дней хранится.
pub const DAYS: usize = 90;

/// До стольких зданий у бота хранятся и деньги каждого предприятия: маленькому делу важно знать, какое
/// из них убыточно, а у большого такой дневник занял бы десятки мегабайт.
const FEW: usize = 24;

/// Деньги предприятия за день, $.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub building: BuildingId,
    /// Здание могут снести, поэтому вид и участок записаны здесь. `None` — его снесли в тот же день.
    pub site: Option<(Building, PlotId)>,
    pub revenue: f64,
    pub cost: f64,
    /// Товар, отданный другим своим зданиям и полученный от них, по оптовой цене.
    pub given: f64,
    pub taken: f64,
}

/// Товар предприятия за день: единицы и $.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Goods {
    pub building: BuildingId,
    pub product: Product,
    /// Добыто или выращено.
    pub mined: f64,
    /// Произведено из сырья.
    pub made: f64,
    /// Куплено у фирм и в порту.
    pub bought: f64,
    /// Заплачено за купленное вместе с доставкой, $.
    pub paid: f64,
    /// Продано покупателям и оптом.
    pub sold: f64,
    pub earned: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Day {
    /// День компании.
    pub day: u32,
    /// Все доходы и расходы компании, не только предприятий.
    pub turnover: Turnover,
    /// Из расходов — стройка, отделы, обучение и разведка.
    pub invested: f64,
    /// По возрастанию номеров зданий.
    pub places: Vec<Place>,
    /// По возрастанию номеров зданий и товаров.
    pub goods: Vec<Goods>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Journal {
    today: Day,
    /// Оборот месяца на конец прошлого дня.
    seen: Turnover,
    /// От старых к новым. Снимок партии делит дни с самой партией.
    pub days: VecDeque<Arc<Day>>,
}

impl Day {
    fn place(&mut self, id: BuildingId) -> &mut Place {
        let i = self.places.binary_search_by_key(&id, |p| p.building);
        let i = i.unwrap_or_else(|i| {
            let new = Place {
                building: id,
                site: None,
                revenue: 0.0,
                cost: 0.0,
                given: 0.0,
                taken: 0.0,
            };
            self.places.insert(i, new);
            i
        });
        &mut self.places[i]
    }
}

/// Здание в записях, где предприятия не различаются.
const ANY: BuildingId = BuildingId(0);

impl Day {
    fn shorten(&mut self, places: bool) {
        if !places {
            self.places.clear();
        }
        let mut goods = std::mem::take(&mut self.goods);
        goods.retain(|g| g.mined + g.made > 0.0);
        goods.sort_by_key(|g| g.product.index());
        goods.dedup_by(|new, sum| {
            let same = new.product == sum.product;
            if same {
                sum.mined += new.mined;
                sum.made += new.made;
            }
            same
        });
        for g in &mut goods {
            *g = Goods {
                mined: g.mined,
                made: g.made,
                ..Goods::new(ANY, g.product)
            };
        }
        self.goods = goods;
    }
}

impl Goods {
    fn new(building: BuildingId, product: Product) -> Self {
        Self {
            building,
            product,
            mined: 0.0,
            made: 0.0,
            bought: 0.0,
            paid: 0.0,
            sold: 0.0,
            earned: 0.0,
        }
    }
}

impl Journal {
    /// Во что зданию обходится штука купленного товара с доставкой, в среднем за последнюю неделю.
    pub fn bought_price(&self, building: BuildingId, product: Product) -> Option<f64> {
        let week = self.days.iter().rev().take(7);
        let goods = week
            .flat_map(|day| &day.goods)
            .filter(|g| g.building == building && g.product == product);
        let (n, paid) = goods.fold((0.0, 0.0), |(n, paid), g| (n + g.bought, paid + g.paid));
        (n > 0.0).then_some(paid / n)
    }

    /// Прибыль за день в среднем за последние `days` дней, без вложений в рост. `None` — записей меньше.
    pub(crate) fn daily(&self, days: usize) -> Option<f64> {
        let last = self.days.iter().rev().take(days);
        let profit = |d: &Arc<Day>| d.turnover.revenue - d.turnover.cost + d.invested;
        (self.days.len() >= days).then(|| last.map(profit).sum::<f64>() / days as f64)
    }

    /// Самые большие расходы одного дня из последних `days`, без вложений в рост.
    pub(crate) fn dearest(&self, days: usize) -> f64 {
        let last = self.days.iter().rev().take(days);
        last.map(|d| d.turnover.cost - d.invested)
            .fold(0.0, f64::max)
    }

    /// Есть ли в дневнике деньги предприятий: у большого бота их нет.
    pub(crate) fn detailed(&self) -> bool {
        self.days.back().is_some_and(|day| !day.places.is_empty())
    }

    /// То же, что [`Self::daily`], у одного здания, вместе с товаром, который оно отдало своим и взяло
    /// у них. `None` — здание моложе `age` дней: оно ещё закупает первый товар и нанимает людей.
    pub(crate) fn daily_at(&self, id: BuildingId, days: usize, age: usize) -> Option<f64> {
        let place = |d: &Arc<Day>| {
            let i = d.places.binary_search_by_key(&id, |p| p.building).ok()?;
            Some(d.places[i])
        };
        place(self.days.iter().rev().nth(age)?)?;
        let last = self.days.iter().rev().take(days).filter_map(place);
        Some(
            last.map(|p| p.revenue - p.cost + p.given - p.taken)
                .sum::<f64>()
                / days as f64,
        )
    }

    fn close(&mut self, day: u32, turnover: Turnover, buildings: &[OwnedBuilding]) {
        let mut today = std::mem::take(&mut self.today);
        today.day = day;
        today.turnover = Turnover {
            revenue: turnover.revenue - self.seen.revenue,
            cost: turnover.cost - self.seen.cost,
        };
        self.seen = turnover;
        for place in &mut today.places {
            let found = buildings.binary_search_by_key(&place.building, |b| b.id);
            place.site = found
                .ok()
                .map(|i| (buildings[i].kind, buildings[i].plot))
                .or(place.site);
        }
        if self.days.len() >= DAYS {
            self.days.pop_front();
        }
        self.days.push_back(Arc::new(today));
    }

    pub(crate) fn invest(&mut self, amount: f64) {
        self.today.invested += amount;
    }

    /// Начать новый месяц: оборот обнулён.
    pub(crate) fn new_month(&mut self) {
        self.seen = Turnover::default();
    }
}

impl Company {
    /// Доход здания.
    pub(crate) fn earn_at(&mut self, id: BuildingId, amount: f64) {
        self.earn(amount);
        self.journal.today.place(id).revenue += amount;
    }

    /// Расход здания.
    pub(crate) fn spend_at(&mut self, id: BuildingId, amount: f64) {
        self.spend(amount);
        self.journal.today.place(id).cost += amount;
    }

    /// Запись о товаре здания за сегодня.
    pub(crate) fn goods_at(&mut self, building: BuildingId, product: Product) -> &mut Goods {
        let goods = &mut self.journal.today.goods;
        let key = |g: &Goods| (g.building, g.product.index());
        let i = goods.binary_search_by_key(&(building, product.index()), key);
        let i = i.unwrap_or_else(|i| {
            goods.insert(i, Goods::new(building, product));
            i
        });
        &mut goods[i]
    }

    /// Одно своё здание отдало товар другому.
    pub(crate) fn hand_over(&mut self, from: BuildingId, to: BuildingId, product: Product, n: f64) {
        if from != to && n > 0.0 {
            let value = n * product.def().base_price * WHOLESALE_RATE;
            self.journal.today.place(from).given += value;
            self.journal.today.place(to).taken += value;
        }
    }

    /// Конец дня. Подробности нужны только игроку: у бота (`brief`) остаётся выпуск по товарам, а пока
    /// дело маленькое — и деньги предприятий.
    pub(crate) fn close_journal(&mut self, brief: bool) {
        if brief {
            self.journal.today.shorten(self.buildings.len() <= FEW);
        }
        self.journal.close(self.day, self.turnover, &self.buildings);
    }
}

const MAGIC: &[u8; 4] = b"DIJ1";

/// Контрольная сумма партии из заголовка её файла.
fn mark(save: &[u8]) -> Option<[u8; 4]> {
    save.get(8..12)?.try_into().ok()
}

/// Содержимое файла дневников для партии `save`. Подходит и к прошлой копии партии `old`.
pub(crate) fn encode(save: &[u8], old: Option<&[u8]>, game: &Game) -> Option<Vec<u8>> {
    let new = mark(save)?;
    let companies = game.world.companies.iter().map(|c| {
        let j = &c.journal;
        let days: Vec<&Day> = j.days.iter().map(|d| &**d).collect();
        (&j.today, j.seen, days)
    });
    // цены — после дневников: прежние сборки лишнее в конце не читают
    let listings = game.world.exchange.listings.iter();
    let prices: BTreeMap<Stock, &VecDeque<f64>> = listings.map(|(&s, l)| (s, &l.days)).collect();
    let prices = (game.world.cities.day, prices);
    let data = postcard::to_allocvec(&(companies.collect::<Vec<_>>(), prices)).ok()?;
    let mut out = MAGIC.to_vec();
    out.extend(new);
    out.extend(old.and_then(mark).unwrap_or(new));
    out.extend(crc32fast::hash(&data).to_le_bytes());
    out.extend(data);
    Some(out)
}

/// Вернуть партии `save` её дневники. Чужой или испорченный файл не читается.
pub(crate) fn restore(file: &Path, save: &[u8], game: &mut Game) {
    let bytes = std::fs::read(file).unwrap_or_default();
    let read = decode(&bytes, save).filter(|r| r.1.len() == game.world.companies.len());
    let Some((exact, list, (day, prices))) = read else {
        for company in &mut game.world.companies {
            company.journal.seen = company.turnover;
        }
        return;
    };
    for (company, (today, seen, days)) in game.world.companies.iter_mut().zip(list) {
        let day = company.day;
        let days = days.into_iter().filter(|d| d.day <= day).map(Arc::new);
        company.journal = Journal {
            today: if exact { today } else { Day::default() },
            seen: if exact { seen } else { company.turnover },
            days: days.collect(),
        };
    }
    // файл мог записаться вместе со следующей партией: лишние дни отбрасываются
    let extra = day.saturating_sub(game.world.cities.day) as usize;
    for (stock, mut days) in prices {
        if let Some(listing) = game.world.exchange.listings.get_mut(&stock) {
            days.truncate(days.len().saturating_sub(extra));
            listing.days = days;
        }
    }
}

type Saved = Vec<(Day, Turnover, Vec<Day>)>;
/// День мира и дневные цены бумаг до него.
type Prices = (u32, BTreeMap<Stock, VecDeque<f64>>);

/// `true` — дневник записан вместе с этой партией, `false` — вместе со следующей за ней.
fn decode(bytes: &[u8], save: &[u8]) -> Option<(bool, Saved, Prices)> {
    let (head, data) = bytes.split_at_checked(16)?;
    let mark = mark(save)?;
    let exact = head[4..8] == mark;
    let good = head.starts_with(MAGIC)
        && (exact || head[8..12] == mark)
        && head[12..16] == crc32fast::hash(data).to_le_bytes();
    let (list, rest) = postcard::take_from_bytes(data).ok().filter(|_| good)?;
    // в файлах до задачи 26 цен нет
    Some((exact, list, postcard::from_bytes(rest).unwrap_or_default()))
}
