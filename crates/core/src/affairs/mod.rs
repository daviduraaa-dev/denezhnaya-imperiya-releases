//! Ивенты и репутация: происшествия компаний с выбором ответа, новости городов и государства.
//!
//! [`World::affairs_day`] бросает один жребий на компанию в день, шанс не накапливается. Ивент ждёт
//! ответа [`DEADLINE`] дней, потом выбор делается случайно. Мелкие ивенты могут решать менеджеры:
//! сразу и удачно, крупные ([`EventDef::major`]) остаются игроку. Тексты и числа — в [`EventDef`],
//! действующие меры городов и государства — [`Campaign`].

mod campaigns;
mod catalog;
mod industries;
mod services;

use serde::{Deserialize, Serialize};

use crate::buildings::{Building, CompanyStage, Property};
use crate::company::{Company, CompanyId, OwnedBuilding};
use crate::country::{CityId, Country};
use crate::economy::{Purpose, World};
use crate::finance::Reply;
use crate::format::money;
use crate::random::Random;

pub use campaigns::{Campaign, CampaignDef, CampaignKind, Effect, capital};
pub use catalog::{Choice, EventDef, Outcome, Sector, SectorDef};

/// Репутация новой компании и наибольшая возможная.
pub const MAX_REPUTATION: f64 = 100.0;
/// Репутация сама растёт на столько в день.
pub const RECOVERY: f64 = 0.2;
/// Дней на ответ.
pub const DEADLINE: u32 = 14;
/// Шанс ивента в день до акционерного общества.
pub const SMALL_CHANCE: f64 = 0.001;
/// Наименьший шанс у акционерного общества.
pub const PUBLIC_CHANCE: f64 = 0.05;
/// Меньшего месячного оборота ивенты не считают, $.
const MIN_TURNOVER: f64 = 20_000.0;
/// Сколько последних месяцев усредняется.
const MONTHS: usize = 3;
/// У акционерного общества такая доля ивентов — общие для любой крупной компании.
const GENERAL_SHARE: f64 = 0.2;
/// Доля плохих среди ивентов при обычных настройках.
const BAD_SHARE: f64 = 2.0 / 3.0;
/// Столько дней ивент старается не повторяться.
const REPEAT: u32 = 90;
/// Месячная зарплата менеджеров, доля обычного месячного дохода.
pub const MANAGERS_SHARE: f64 = 0.01;
/// Сколько решённых ивентов помнит компания.
const MAX_LOG: usize = 40;

/// Ивент из каталога. Номер входит в сохранения: новые ивенты добавлять только в конец отрасли.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventId {
    pub sector: Sector,
    pub number: u8,
}

impl EventId {
    pub fn def(self) -> &'static EventDef {
        &self.sector.events()[usize::from(self.number)]
    }

    fn valid(self) -> bool {
        usize::from(self.number) < self.sector.events().len()
    }
}

/// Где случился ивент: здание могут снести, поэтому вид и город записаны.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scene {
    pub kind: Building,
    pub city: CityId,
}

/// Ивент ждёт решения.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Open {
    pub id: u32,
    pub event: EventId,
    pub scene: Scene,
    /// День мира, когда ивент случился.
    pub day: u32,
    /// Месячный оборот, от которого считаются деньги, $.
    pub turnover: f64,
}

impl Open {
    /// В этот день выбор будет сделан сам.
    pub fn deadline(&self) -> u32 {
        self.day + DEADLINE
    }

    /// Доля оборота в деньгах.
    pub fn share(&self, percent: f64) -> f64 {
        (self.turnover * percent / 100.0).round()
    }
}

/// Кто выбрал ответ. Первые два записываются как прежние `false` и `true`, порядок не менять.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Player,
    /// Срок вышел, и выбор сделан случайно.
    Chance,
    Managers,
}

/// Решённый ивент.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Resolved {
    pub id: u32,
    pub event: EventId,
    pub scene: Scene,
    pub day: u32,
    pub choice: u8,
    /// Какой из двух исходов выпал.
    pub lucky: bool,
    pub by: By,
    /// Деньги вместе с оплатой выбора, $.
    pub money: f64,
    /// На сколько изменилась репутация.
    pub reputation: f64,
}

impl Resolved {
    pub fn choice(&self) -> &'static Choice {
        &self.event.def().choices[usize::from(self.choice)]
    }

    pub fn outcome(&self) -> &'static Outcome {
        self.choice().outcome(self.lucky)
    }
}

/// Репутация и ивенты компании. В партию записываются отдельно, см. [`crate::save`].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Affairs {
    /// `0..=100`.
    pub reputation: f64,
    /// Ждут решения, от старых к новым.
    pub open: Vec<Open>,
    /// Решённые, от старых к новым.
    pub log: Vec<Resolved>,
    next: u32,
    /// Наняты ли менеджеры. Записывается отдельно: в прежних партиях их нет.
    #[serde(skip)]
    pub managers: bool,
}

impl Default for Affairs {
    fn default() -> Self {
        Self {
            reputation: MAX_REPUTATION,
            open: Vec::new(),
            log: Vec::new(),
            next: 1,
            managers: false,
        }
    }
}

impl Affairs {
    /// Множитель привлекательности магазинов: при полной репутации ровно 1.
    pub fn demand(&self) -> f64 {
        0.6 + 0.4 * (self.reputation / MAX_REPUTATION)
    }

    /// Множитель оптовой цены: при полной репутации ровно 1.
    pub fn wholesale(&self) -> f64 {
        0.9 + 0.1 * (self.reputation / MAX_REPUTATION)
    }

    /// Надбавка к ставке кредитов, годовых.
    pub fn loan(&self) -> f64 {
        if self.reputation < 50.0 { 0.01 } else { 0.0 }
    }

    /// Репутация словом.
    pub fn grade(&self) -> &'static str {
        match self.reputation {
            90.0.. => "отличная",
            70.0.. => "хорошая",
            50.0.. => "средняя",
            25.0.. => "плохая",
            _ => "ужасная",
        }
    }

    fn valid(&self, country: &Country) -> bool {
        let place = |s: &Scene| s.city.index() < country.cities.len();
        (0.0..=MAX_REPUTATION).contains(&self.reputation)
            && self.open.iter().all(|o| {
                o.event.valid() && place(&o.scene) && o.turnover.is_finite() && o.id < self.next
            })
            && self.log.iter().all(|r| {
                r.event.valid()
                    && place(&r.scene)
                    && usize::from(r.choice) < r.event.def().choices.len()
            })
    }
}

/// Предприятие, с которым может случиться ивент.
#[derive(Clone, Copy, Debug)]
struct Spot {
    scene: Scene,
    sector: Sector,
    /// Шанс в день у акционерного общества.
    chance: f64,
}

/// Отрасли здания: по товарам производства, а у магазинов, транспорта, банков и недвижимости — своя.
fn sectors(building: &OwnedBuilding) -> Vec<Sector> {
    use crate::units::UnitKind::*;
    let own = match building.kind {
        Building::Store | Building::Pharmacy | Building::GasStation | Building::CarShop => {
            Some(Sector::Trade)
        }
        Building::Logistics => Some(Sector::Transport),
        Building::Bank => Some(Sector::Banks),
        kind => kind.def().property.map(|_: Property| Sector::Property),
    };
    if let Some(own) = own {
        return vec![own];
    }
    let mut found = Vec::new();
    for (_, unit) in building.units() {
        let makes = matches!(
            unit.kind,
            Crop | Livestock | Mining | Logging | Quarrying | Manufacture
        );
        let product = unit.product.filter(|_| makes);
        let sector = product.map(|p| Sector::of(p.industry()));
        found.extend(sector.filter(|s| !found.contains(s)));
    }
    found
}

impl World {
    fn spots(&self, country: &Country, company: &Company) -> Vec<Spot> {
        let mut spots = Vec::new();
        for building in company.buildings.iter().filter(|b| !b.stored) {
            let Some(city) = country.city_of(building.plot) else {
                continue;
            };
            for sector in sectors(building) {
                let scene = Scene {
                    kind: building.kind,
                    city,
                };
                spots.push(Spot {
                    scene,
                    sector,
                    chance: self.cities.inspections(city, sector),
                });
            }
        }
        spots
    }

    /// Крупная ли компания: акционерное общество. Боты стадию не меняют, у них смотрим капитал.
    fn is_public(&self, id: CompanyId) -> bool {
        self.companies[id.index()].stage == CompanyStage::Public
            || self.is_bot(id) && self.net_worth(id) >= CompanyStage::Public.def().need
    }

    fn is_bot(&self, id: CompanyId) -> bool {
        self.bots.binary_search_by_key(&id, |b| b.company).is_ok()
    }

    /// Шанс ивента компании сегодня, `0..=1`, с учётом настроек партии.
    pub fn event_chance(&self, country: &Country, id: CompanyId) -> f64 {
        let spots = self.spots(country, &self.companies[id.index()]);
        let (bad, good) = self.odds(&spots, self.is_public(id));
        bad + good
    }

    /// Шансы плохого и хорошего ивента. Без предприятий ивентов нет.
    fn odds(&self, spots: &[Spot], public: bool) -> (f64, f64) {
        let chance = match spots {
            [] => 0.0,
            _ if public => spots.iter().fold(0.0, |most: f64, s| most.max(s.chance)),
            _ => SMALL_CHANCE,
        };
        let events = self.setup.events;
        (
            chance * BAD_SHARE * events.bad.factor(),
            chance * (1.0 - BAD_SHARE) * events.good.factor(),
        )
    }

    /// Вечер новостей и ивентов: меры городов и государства, затем каждая компания по порядку.
    pub(crate) fn affairs_day(&mut self, country: &Country, player: CompanyId) {
        self.campaigns_day(country, player);
        let day = self.cities.day;
        for id in (0..self.companies.len() as u32).map(CompanyId) {
            if self.companies[id.index()].away {
                continue;
            }
            let affairs = &mut self.companies[id.index()].affairs;
            affairs.reputation = (affairs.reputation + RECOVERY).min(MAX_REPUTATION);
            let mut random = Purpose::Affairs.random(self.seed, day, u64::from(id.0));
            let late = affairs.open.iter().filter(|o| o.deadline() <= day);
            for open in late.map(|o| o.id).collect::<Vec<_>>() {
                self.decide_for(id, open, &mut random);
            }
            let open = self.happen(country, id, &mut random);
            if let Some(open) = open.filter(|_| self.is_bot(id)) {
                self.decide_for(id, open, &mut random);
            }
            let company = &mut self.companies[id.index()];
            if company.affairs.managers {
                company.spend(company.managers_pay() / 30.0);
                self.manage(id);
            }
        }
    }

    /// Один жребий дня. Возвращает номер нового ивента.
    fn happen(&mut self, country: &Country, id: CompanyId, random: &mut Random) -> Option<u32> {
        let roll = random.number();
        let company = &self.companies[id.index()];
        let spots = self.spots(country, company);
        // капитал считается, только если жребий вообще может сыграть
        let (bad, good) = self.odds(&spots, true);
        if roll >= bad + good {
            return None;
        }
        let public = self.is_public(id);
        let (bad, good) = self.odds(&spots, public);
        if roll >= bad + good {
            return None;
        }
        let good = roll >= bad;
        // чаще проверяют тех, у кого шанс выше
        let total = spots.iter().fold(0.0, |sum, s| sum + s.chance);
        let mut left = random.number() * total;
        let spot = spots.iter().find(|s| {
            left -= s.chance;
            left <= 0.0
        });
        let spot = *spot.or(spots.last())?;
        let general = random.number() < GENERAL_SHARE;
        let sector = if public && general {
            Sector::General
        } else {
            spot.sector
        };
        self.open_event(id, sector, spot.scene, good, random)
    }

    fn open_event(
        &mut self,
        id: CompanyId,
        sector: Sector,
        scene: Scene,
        good: bool,
        random: &mut Random,
    ) -> Option<u32> {
        let (day, company) = (self.cities.day, &mut self.companies[id.index()]);
        let turnover = company.usual_turnover();
        let affairs = &mut company.affairs;
        let all = (0..sector.events().len() as u8).map(|number| EventId { sector, number });
        let free = |e: &EventId| affairs.open.iter().all(|o| o.event != *e);
        let mut events: Vec<_> = all.filter(|e| e.def().good == good).filter(free).collect();
        let recent = |e: &EventId| {
            let mut log = affairs.log.iter();
            log.any(|r| r.event == *e && r.day + REPEAT > day)
        };
        if events.iter().any(|e| !recent(e)) {
            events.retain(|e| !recent(e));
        }
        if events.is_empty() {
            return None;
        }
        let event = *random.pick(&events);
        let open = Open {
            id: affairs.next,
            event,
            scene,
            day,
            turnover,
        };
        affairs.next += 1;
        affairs.open.push(open);
        Some(open.id)
    }

    /// Случайный выбор из тех, на которые хватает денег.
    fn decide_for(&mut self, id: CompanyId, open: u32, random: &mut Random) {
        let company = &self.companies[id.index()];
        let Some(event) = company.affairs.open.iter().find(|o| o.id == open) else {
            return;
        };
        let choices = event.event.def().choices.iter().enumerate();
        let ready = choices.filter(|(_, c)| c.cost <= 0.0 || event.share(c.cost) <= company.cash);
        let ready: Vec<_> = ready.map(|(i, _)| i as u8).collect();
        let choice = *random.pick(&ready);
        // выбор взят из каталога, отказа не бывает
        let _ = self.resolve(id, open, choice, By::Chance);
    }

    /// Нанять менеджеров или уволить. За наём сразу платится месячная зарплата, иначе их нанимали бы
    /// на минуту. Мелкие ивенты, которые уже ждут ответа, решаются сразу.
    pub fn set_managers(&mut self, id: CompanyId, hired: bool) -> Reply {
        let company = &mut self.companies[id.index()];
        if company.affairs.managers == hired {
            let state = if hired {
                "уже наняты"
            } else {
                "не наняты"
            };
            return Err(format!("Менеджеры {state}"));
        }
        let fee = company.managers_pay();
        if hired && company.cash < fee {
            return Err(format!("Не хватает денег, нужно {}", money(fee)));
        }
        company.affairs.managers = hired;
        if !hired {
            return Ok("Менеджеры уволены, все ивенты снова решаете вы".into());
        }
        company.spend(fee);
        self.manage(id);
        Ok("Менеджеры наняты и берут мелкие ивенты на себя".into())
    }

    /// Менеджеры отвечают на все мелкие ивенты, исход у них всегда удачный.
    fn manage(&mut self, id: CompanyId) {
        let open = self.companies[id.index()].affairs.open.clone();
        for open in open.iter().filter(|o| !o.event.def().major()) {
            let company = &self.companies[id.index()];
            let (cash, room) = (company.cash, MAX_REPUTATION - company.affairs.reputation);
            let def = open.event.def();
            let fits = |c: &Choice| c.cost <= 0.0 || open.share(c.cost) <= cash;
            let Some(choice) = def.best(room, fits) else {
                continue;
            };
            if let Ok(text) = self.resolve(id, open.id, choice, By::Managers) {
                self.companies[id.index()].notify(format!("Менеджеры: «{}». {text}", def.name));
            }
        }
    }

    /// Ответить на ивент. Исход зависит от партии, ивента и ответа: загрузка его не меняет.
    pub fn decide(&mut self, id: CompanyId, open: u32, choice: u8) -> Reply {
        self.resolve(id, open, choice, By::Player)
    }

    fn resolve(&mut self, id: CompanyId, open: u32, choice: u8, by: By) -> Reply {
        let (seed, day) = (self.seed, self.cities.day);
        let company = &mut self.companies[id.index()];
        let index = company.affairs.open.iter().position(|o| o.id == open);
        let index = index.ok_or("Этот ивент уже решён")?;
        let event = company.affairs.open[index];
        let def = event.event.def().choices.get(usize::from(choice));
        let def = def.ok_or("Нет такого ответа")?;
        let price = event.share(def.cost);
        if price > 0.0 && company.cash < price {
            return Err(format!("Не хватает денег, нужно {}", money(price)));
        }
        let part = u64::from(id.0) << 40 | u64::from(open) << 8 | u64::from(choice);
        let mut random = Purpose::Choices.random(seed, event.day, part);
        let lucky = by == By::Managers || random.number() * 100.0 < f64::from(def.chance);
        let outcome = def.outcome(lucky);
        if price > 0.0 {
            company.spend(price);
        }
        let result = event.share(outcome.money);
        if result > 0.0 {
            company.earn(result);
        } else if result < 0.0 {
            company.spend(-result);
        }
        if outcome.brand > 0.0 {
            company.praise(event.event.sector, outcome.brand);
        }
        let affairs = &mut company.affairs;
        let before = affairs.reputation;
        affairs.reputation = (before + outcome.reputation).clamp(0.0, MAX_REPUTATION);
        affairs.open.remove(index);
        if affairs.log.len() >= MAX_LOG {
            affairs.log.remove(0);
        }
        affairs.log.push(Resolved {
            id: open,
            event: event.event,
            scene: event.scene,
            day,
            choice,
            lucky,
            by,
            money: result - price,
            reputation: affairs.reputation - before,
        });
        Ok(outcome.text.into())
    }

    /// Проверка прочитанной партии.
    pub(crate) fn affairs_valid(&self, country: &Country) -> bool {
        self.companies.iter().all(|c| c.affairs.valid(country))
            && self.cities.campaigns.iter().all(|c| c.valid(country))
    }
}

impl Company {
    /// Зарплата менеджеров в месяц, $.
    pub fn managers_pay(&self) -> f64 {
        self.usual_turnover() * MANAGERS_SHARE
    }

    /// Средний доход за последние месяцы, не меньше [`MIN_TURNOVER`].
    fn usual_turnover(&self) -> f64 {
        let last = &self.months[self.months.len().saturating_sub(MONTHS)..];
        let sum = last.iter().fold(0.0, |sum, m| sum + m.turnover.revenue);
        let mean = if last.is_empty() {
            self.turnover.revenue
        } else {
            sum / last.len() as f64
        };
        mean.max(MIN_TURNOVER)
    }

    /// Известнее становятся товары отрасли, а если компания их не делает — все её товары.
    fn praise(&mut self, sector: Sector, points: f64) {
        let units = self.buildings.iter().flat_map(|b| b.units());
        let all: Vec<_> = units.flat_map(|(_, unit)| unit.products()).collect();
        let mut products: Vec<_> = all.clone();
        products.retain(|p| Sector::of(p.industry()) == sector);
        if products.is_empty() {
            products = all;
        }
        products.sort_unstable();
        products.dedup();
        for product in products {
            let brand = &mut self.brand[product.index()];
            *brand = (*brand + points).min(100.0);
        }
    }
}

#[cfg(test)]
mod tests;
