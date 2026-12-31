//! Рабочий дух предприятия, `0..=100`: из чего он складывается, что меняет и чем его поднимают.
//!
//! Каждый вечер дух на [`DRIFT`] приближается к цели: [`BASE`] плюс причины ([`Reason`]). От
//! [`LOW`] до [`HIGH`] он ни на что не влияет; выше отделы работают быстрее, ниже — медленнее, а у
//! самого дна люди уходят и бастуют. Качество товара от духа не зависит: на него уже действуют
//! зарплата и нехватка людей.
//!
//! Дух лежит в [`OwnedBuilding::spirit`] и меняет хозяина вместе со зданием; в партию пишется
//! отдельно, см. [`crate::save`]. У зданий без сотрудников шкалы нет ([`OwnedBuilding::has_spirit`]).
//! Просьбы и забастовки — обычные ивенты отрасли [`Sector::Staff`](crate::affairs::Sector): здание
//! помнит номер своего ивента.
//!
//! Перевод: все строки этого файла — ключи.

use di_lang::{Key, phrase};
use serde::{Deserialize, Serialize};

use crate::affairs::{self, EventId, Open, STRIKE, Scene, THREAT};
use crate::command::Game;
use crate::company::{BuildingId, Company, CompanyId, OwnedBuilding, Unit};
use crate::country::{CityId, Country};
use crate::economy::{Cities, Purpose, World};
use crate::finance::Reply;
use crate::format::money;

/// Дух нового предприятия и предприятий партии, начатой до появления духа.
pub const START: f64 = 60.0;
/// Цель без единой причины.
pub const BASE: f64 = 50.0;
/// Ниже — отделы работают медленнее.
pub const LOW: f64 = 40.0;
/// Выше — быстрее.
pub const HIGH: f64 = 65.0;
/// Ниже люди уходят.
pub const LEAVE: f64 = 30.0;
/// Ниже несколько дней подряд — грозят забастовкой.
pub const ANGRY: f64 = 25.0;
/// С таким духом бывают рекорды смены.
pub const PROUD: f64 = 75.0;
/// Прибавка к скорости при духе 100.
const BOOST: f64 = 0.08;
/// Потеря скорости при духе 0.
const SLUMP: f64 = 0.20;
/// Скорость в день рекорда.
const RECORD: f64 = 1.25;
/// Доля пути до цели за день.
const DRIFT: f64 = 0.04;
/// Какая доля прибавки от поступка видна сразу.
const AT_ONCE: f64 = 0.5;
/// К этому стабильность приходит сама, если ничего не случается.
const CALM: f64 = 6.0;
const CALMING: f64 = 0.01;
const MAX_STABILITY: f64 = 12.0;
/// Стабильность сразу после смены хозяина.
const TAKEN_OVER: f64 = -35.0;
/// Повторы приедаются: каждый прошлый раз ослабляет следующий, память о нём тает на 1% в день.
const HABIT: f64 = 0.5;
const FORGET: f64 = 0.01;
/// Доля штата, которая уходит за день при духе 0.
const QUIT: f64 = 0.03;
/// Столько дней подряд терпят, прежде чем пригрозить забастовкой.
const PATIENCE: u32 = 10;
/// Забастовка сама длится столько дней.
pub const STRIKE_DAYS: u32 = 12;
/// Дух, с которым возвращаются после забастовки.
const BACK: f64 = 40.0;
/// Между просьбами сотрудников одной компании — не меньше стольких дней, потом шанс каждый день.
const REQUEST_GAP: u32 = 90;
const REQUEST_CHANCE: f64 = 1.0 / 90.0;
/// Между угрозами забастовок в одной компании.
const THREAT_GAP: u32 = 30;
/// Между рекордами смены в одной компании, и шанс в день.
const RECORD_GAP: u32 = 60;
const RECORD_CHANCE: f64 = 1.0 / 60.0;
/// Сколько квалификации даёт обучение.
const LESSON: f64 = 8.0;

#[derive(Debug)]
pub struct DeedDef {
    pub name: Key,
    pub note: Key,
    /// Прибавка к духу в первый день; к концу срока убывает до нуля.
    pub points: f64,
    pub days: u32,
    /// Цена на одного работника, месячных средних зарплат города.
    pub cost: f64,
}

keyed_table! {
    /// Что можно сделать для сотрудников предприятия.
    pub enum Deed: DeedDef {
        Bonus = "bonus" => DeedDef { name: Key("Выдать премию"), note: Key("Деньги радуют всех, но недолго."), points: 14.0, days: 45, cost: 0.3 },
        Feast = "feast" => DeedDef { name: Key("Провести праздник"), note: Key("Недорого, но быстро забывается."), points: 8.0, days: 30, cost: 0.12 },
        Room = "room" => DeedDef { name: Key("Отремонтировать комнату отдыха"), note: Key("Дорого, зато на целый год."), points: 12.0, days: 360, cost: 1.5 },
        Training = "training" => DeedDef { name: Key("Обучить людей"), note: Key("Ещё и поднимает квалификацию. Удержит её только зарплата."), points: 6.0, days: 90, cost: 0.25 },
        DayOff = "dayoff" => DeedDef { name: Key("Дать выходной"), note: Key("Бесплатно, но завтра предприятие не работает."), points: 8.0, days: 20, cost: 0.0 },
    }
}

/// Из чего складывается дух.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Pay,
    Load,
    Stability,
    Success,
    Debt,
    Deed(Deed),
}

impl Reason {
    /// Название причины: рядом с числом.
    pub fn name(self, points: f64) -> Key {
        match self {
            Self::Pay => Key("зарплата"),
            Self::Load => Key("нехватка людей"),
            Self::Stability if points < 0.0 => Key("тревога из-за перемен"),
            Self::Stability => Key("стабильность"),
            Self::Success if points < 0.0 => Key("неудачи компании"),
            Self::Success => Key("успехи компании"),
            Self::Debt => Key("компания в минусе"),
            Self::Deed(Deed::Bonus) => Key("премия"),
            Self::Deed(Deed::Feast) => Key("праздник"),
            Self::Deed(Deed::Room) => Key("комната отдыха"),
            Self::Deed(Deed::Training) => Key("обучение"),
            Self::Deed(Deed::DayOff) => Key("выходной"),
        }
    }
}

/// Сколько ещё действует поступок и насколько приелся.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
struct Act {
    /// Прибавка первого дня.
    points: f64,
    left: u32,
    habit: f64,
    /// На сколько рабочих мест потрачены деньги.
    people: f64,
}

impl Act {
    /// Доля штата, которой поступок достался: выросло предприятие — каждому меньше.
    fn reach(&self, need: f64) -> f64 {
        (self.people / need.max(1.0)).min(1.0)
    }
}

/// Как предприятие работает сегодня.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Usual,
    DayOff,
    Record,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Spirit {
    /// `0..=100`.
    pub value: f64,
    pub mode: Mode,
    /// Сколько ещё дней бастуют; 0 — работают.
    pub strike: u32,
    /// Ивент этого предприятия, который ждёт ответа.
    pub(crate) event: Option<u32>,
    stability: f64,
    acts: [Act; Deed::COUNT],
    /// Дней подряд ниже [`ANGRY`].
    angry: u32,
    /// Доля следующего ушедшего.
    leaving: f64,
    /// Дней до следующего возможного рекорда.
    proud: u32,
}

impl Default for Spirit {
    fn default() -> Self {
        Self {
            value: START,
            mode: Mode::Usual,
            strike: 0,
            event: None,
            stability: 0.0,
            acts: [Act::default(); Deed::COUNT],
            angry: 0,
            leaving: 0.0,
            proud: 0,
        }
    }
}

impl Spirit {
    /// Множитель скорости всех отделов предприятия.
    pub fn pace(&self) -> f64 {
        if self.strike > 0 {
            return 0.0;
        }
        match self.mode {
            Mode::DayOff => 0.0,
            Mode::Record => pace(self.value) * RECORD,
            Mode::Usual => pace(self.value),
        }
    }

    /// Стоит ли предприятие: забастовка или выходной.
    pub fn idle(&self) -> bool {
        self.strike > 0 || self.mode == Mode::DayOff
    }

    /// Ждёт ли ответа ивент с этим номером.
    pub fn waits(&self, open: u32) -> bool {
        self.event == Some(open)
    }

    /// Сколько ещё дней действует поступок; 0 — его можно повторить.
    pub fn left(&self, deed: Deed) -> u32 {
        self.acts[deed.index()].left
    }

    /// Сколько очков поступок прибавил бы сейчас: повтор слабее.
    pub fn gain(&self, deed: Deed) -> f64 {
        deed.def().points / (1.0 + HABIT * self.acts[deed.index()].habit)
    }

    /// Сколько из них дух получит сразу.
    pub fn at_once(&self, deed: Deed) -> f64 {
        self.gain(deed) * AT_ONCE
    }

    fn act(&mut self, deed: Deed, people: f64) {
        let points = self.gain(deed);
        let act = &mut self.acts[deed.index()];
        act.points = points;
        act.left = deed.def().days;
        act.people = people;
        act.habit += 1.0;
        self.lift(points * AT_ONCE);
    }

    fn lift(&mut self, points: f64) {
        self.value = (self.value + points).clamp(0.0, 100.0);
    }

    /// Итог ивента: меняет дух сразу и запоминается как стабильность.
    fn remember(&mut self, points: f64) {
        self.lift(points);
        self.stability = (self.stability + points).clamp(TAKEN_OVER, MAX_STABILITY);
    }

    /// Предприятие сменило хозяина: люди не знают, чего ждать.
    pub(crate) fn taken_over(&mut self) {
        self.stability = TAKEN_OVER;
        self.lift(TAKEN_OVER * AT_ONCE);
        self.event = None;
    }

    pub(crate) fn valid(&self) -> bool {
        (0.0..=100.0).contains(&self.value)
            && (TAKEN_OVER..=MAX_STABILITY).contains(&self.stability)
            && self.strike <= STRIKE_DAYS
            && (0.0..=1.0).contains(&self.leaving)
            && self.acts.iter().zip(Deed::ALL).all(|(a, d)| {
                a.left <= d.def().days
                    && (0.0..=d.def().points).contains(&a.points)
                    && (0.0..1e3).contains(&a.habit)
                    && (0.0..1e6).contains(&a.people)
            })
    }
}

/// Множитель скорости при таком духе в обычный день.
pub fn pace(value: f64) -> f64 {
    if value > HIGH {
        1.0 + BOOST * (value - HIGH) / (100.0 - HIGH)
    } else if value < LOW {
        1.0 - SLUMP * (LOW - value) / LOW
    } else {
        1.0
    }
}

/// Дух словом.
pub fn grade(value: f64) -> Key {
    match value {
        PROUD.. => Key("отличный"),
        HIGH.. => Key("хороший"),
        LOW.. => Key("обычный##рабочий дух"),
        ANGRY.. => Key("низкий"),
        _ => Key("на грани забастовки"),
    }
}

impl OwnedBuilding {
    /// Сколько работников нужно всем отделам.
    pub fn need(&self) -> f64 {
        let need = |(_, u): (_, &Unit)| f64::from(u.kind.workers(u.level));
        self.units().map(need).fold(0.0, |sum, n| sum + n)
    }

    pub fn staff(&self) -> f64 {
        self.units().fold(0.0, |sum, (_, u)| sum + u.staff)
    }

    /// Есть ли у предприятия сотрудники, а значит, и дух.
    pub fn has_spirit(&self) -> bool {
        !self.stored && self.need() > 0.0
    }

    /// Доля полной мощности отдела: сколько людей на месте и с каким духом они работают.
    pub fn effort(&self, unit: &Unit) -> f64 {
        unit.staffing() * self.spirit.pace()
    }

    /// Зарплаты за месяц: от них считаются деньги в просьбах сотрудников.
    fn payroll(&self, wage: f64) -> f64 {
        let pay =
            |(_, u): (_, &Unit)| f64::from(u.kind.workers(u.level)) * u.salary.unwrap_or(wage);
        self.units().map(pay).fold(0.0, |sum, n| sum + n)
    }
}

/// Поступок, который стоит сделать, и что сильнее всего мешает духу.
pub(crate) struct Help {
    pub building: BuildingId,
    pub deed: Deed,
    pub cost: f64,
    pub why: Option<Reason>,
}

impl Company {
    /// Дух всех зданий по порядку: в партии и в сети он идёт отдельно от зданий.
    pub(crate) fn spirits(&self) -> Vec<&Spirit> {
        self.buildings.iter().map(|b| &b.spirit).collect()
    }

    /// `false` — записано не столько, сколько зданий.
    pub(crate) fn set_spirits(&mut self, spirits: Vec<Spirit>) -> bool {
        let same = spirits.len() == self.buildings.len();
        for (b, spirit) in self.buildings.iter_mut().zip(spirits) {
            b.spirit = spirit;
        }
        same
    }

    /// Что думает о компании любой её сотрудник.
    fn standing(&self) -> [(Reason, f64); 2] {
        let fame = (self.affairs.reputation - 70.0) / 6.0;
        let trend = match self.months[..] {
            [.., a, b] if a.turnover.revenue > 0.0 => {
                (20.0 * (b.turnover.revenue / a.turnover.revenue - 1.0)).clamp(-4.0, 4.0)
            }
            _ => 0.0,
        };
        let debt = if self.cash < 0.0 { -10.0 } else { 0.0 };
        [(Reason::Success, fame + trend), (Reason::Debt, debt)]
    }

    /// Из чего складывается дух предприятия, самые заметные причины первыми.
    pub fn spirit_reasons(&self, b: &OwnedBuilding, wage: f64) -> Vec<(Reason, f64)> {
        let need = b.need();
        if need <= 0.0 {
            return Vec::new();
        }
        let ratio = b.payroll(wage) / (need * wage);
        // недоплата обижает сильнее, чем радует надбавка
        let pay = if ratio < 1.0 {
            (100.0 * (ratio - 1.0)).max(-30.0)
        } else {
            (40.0 * (ratio - 1.0)).min(15.0)
        };
        let mut all = vec![
            (Reason::Pay, pay),
            (Reason::Load, -20.0 * (1.0 - (b.staff() / need).min(1.0))),
            (Reason::Stability, b.spirit.stability),
        ];
        all.extend(self.standing());
        for (&deed, act) in Deed::ALL.iter().zip(&b.spirit.acts) {
            let share = f64::from(act.left) / f64::from(deed.def().days);
            all.push((Reason::Deed(deed), act.points * share * act.reach(need)));
        }
        all.retain(|(_, points)| points.abs() >= 0.5);
        all.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
        all
    }

    /// К чему дух идёт при нынешних причинах.
    pub fn spirit_target(&self, b: &OwnedBuilding, wage: f64) -> f64 {
        let reasons = self.spirit_reasons(b, wage);
        let sum = reasons.iter().fold(BASE, |sum, (_, points)| sum + points);
        sum.clamp(0.0, 100.0)
    }

    /// Кому помочь на эти деньги: предприятия, где дух ниже `below` или идёт ниже, начиная с
    /// худшего. Каждому — один поступок, который даёт больше очков на деньги. Без выходных: они
    /// останавливают работу.
    pub(crate) fn cheer(
        &self,
        country: &Country,
        cities: &Cities,
        below: f64,
        mut money: f64,
    ) -> Vec<Help> {
        let mut sad = Vec::new();
        for b in self.buildings.iter().filter(|b| b.has_spirit()) {
            // дешёвая проверка раньше причин: у ботов сотни предприятий
            let Some(city) = country.city_of(b.plot).filter(|_| b.staff() > 0.0) else {
                continue;
            };
            let wage = cities.get(city).wage;
            let least = b.spirit.value.min(self.spirit_target(b, wage));
            if least < below {
                sad.push((least, b, wage));
            }
        }
        sad.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.id.cmp(&b.1.id)));
        let mut out = Vec::new();
        for (_, b, wage) in sad {
            let worth = |(deed, cost): &(Deed, f64)| {
                b.spirit.gain(*deed) * f64::from(deed.def().days) / cost.max(1.0)
            };
            let deeds = Deed::ALL.iter().filter(|&&d| d != Deed::DayOff);
            let ready = deeds.filter_map(|&d| Some((d, deed_ready(b, d, wage).ok()?)));
            let best = ready
                .filter(|(_, cost)| *cost <= money)
                .max_by(|a, b| worth(a).total_cmp(&worth(b)));
            if let Some((deed, cost)) = best {
                money -= cost;
                let reasons = self.spirit_reasons(b, wage);
                out.push(Help {
                    building: b.id,
                    deed,
                    cost,
                    why: reasons.iter().find(|r| r.1 < 0.0).map(|r| r.0),
                });
            }
        }
        out
    }

    /// Дней с последнего ивента о сотрудниках; `None` — сейчас ждёт ответа.
    fn calm_days(&self, day: u32) -> Option<u32> {
        let staff = |e: EventId| e.sector == affairs::Sector::Staff;
        if self.affairs.open.iter().any(|o| staff(o.event)) {
            return None;
        }
        let last = self.affairs.log.iter().rev().find(|r| staff(r.event));
        Some(last.map_or(u32::MAX, |r| day.saturating_sub(r.day)))
    }
}

/// Цена поступка: от числа людей и средней зарплаты города.
pub fn deed_cost(b: &OwnedBuilding, deed: Deed, wage: f64) -> f64 {
    (deed.def().cost * wage * b.need()).round()
}

/// Можно ли сделать это сейчас и сколько оно стоит.
pub fn deed_ready(b: &OwnedBuilding, deed: Deed, wage: f64) -> Result<f64, di_lang::Phrase> {
    if !b.has_spirit() || b.staff() <= 0.0 {
        return Err(phrase!("Здесь нет сотрудников"));
    }
    if b.spirit.strike > 0 {
        return Err(phrase!("Пока сотрудники бастуют, поднять дух нельзя"));
    }
    // предприятие выросло вдвое и больше — новым людям тоже можно помочь
    let grown = b.spirit.acts[deed.index()].reach(b.need()) <= 0.5;
    match b.spirit.left(deed) {
        0 => Ok(deed_cost(b, deed, wage)),
        _ if grown => Ok(deed_cost(b, deed, wage)),
        left => Err(phrase!(
            "Ещё действует, повторить можно через {left} дн.",
            left
        )),
    }
}

/// Люди уходят по одному: первыми — из отдела, где их больше всего.
fn quit(b: &mut OwnedBuilding) {
    let units = b.units.iter_mut().flatten();
    let most = units.reduce(|a, b| if b.staff > a.staff { b } else { a });
    if let Some(unit) = most.filter(|u| u.staff >= 1.0) {
        unit.staff -= 1.0;
    }
}

impl World {
    /// Вечер сотрудников: дух идёт к цели, у недовольных уходят люди, начинаются и кончаются
    /// забастовки, раз в несколько месяцев приходит просьба.
    pub(crate) fn spirit_day(&mut self, country: &Country) {
        let day = self.cities.day;
        for id in (0..self.companies.len() as u32).map(CompanyId) {
            let company = &mut self.companies[id.index()];
            if company.away {
                continue;
            }
            company.close_strikes();
            if company.buildings.is_empty() {
                continue;
            }
            for i in 0..company.buildings.len() {
                company.live(country, &self.cities, i);
            }
            let mut random = Purpose::Spirit.random(self.seed, day, u64::from(id.0));
            self.unrest(country, id, day, &mut random);
            // кадровик отвечает раньше, чем ивент увидит игрок
            self.manage(id);
        }
    }

    /// Новые угрозы, просьбы и рекорды компании: не больше одного ивента за раз.
    fn unrest(
        &mut self,
        country: &Country,
        id: CompanyId,
        day: u32,
        random: &mut crate::random::Random,
    ) {
        // число чисел из генератора от условий не зависит
        let (ask, record) = (random.number(), random.number());
        let (place, topic) = (random.number(), random.number());
        let (bad, good) = (
            self.setup.events.bad.factor(),
            self.setup.events.good.factor(),
        );
        let company = &self.companies[id.index()];
        let calm = company.calm_days(day);
        let ready = |b: &&OwnedBuilding| b.has_spirit() && !b.spirit.idle();
        if calm.is_some_and(|days| days >= THREAT_GAP) {
            let angry = company.buildings.iter().filter(ready);
            let angry = angry.filter(|b| b.spirit.angry >= PATIENCE);
            let worst = angry.min_by(|a, b| a.spirit.value.total_cmp(&b.spirit.value));
            if let Some(building) = worst.map(|b| b.id) {
                self.ask(country, id, building, THREAT);
                return;
            }
        }
        if calm.is_some_and(|days| days >= REQUEST_GAP) && ask < REQUEST_CHANCE * (bad + good) / 2.0
        {
            let staffed: Vec<_> = company.buildings.iter().filter(ready).collect();
            let staffed: Vec<_> = staffed.iter().filter(|b| b.staff() > 0.0).collect();
            if !staffed.is_empty() {
                let building = staffed[(place * staffed.len() as f64) as usize].id;
                let fits = |e: &EventId| if e.def().good { good > 0.0 } else { bad > 0.0 };
                let topics: Vec<_> = affairs::requests().filter(fits).collect();
                // последняя просьба не повторяется
                let log = company.affairs.log.iter().rev();
                let last = log.map(|r| r.event).find(|e| topics.contains(e));
                let topics: Vec<_> = topics.iter().filter(|e| Some(**e) != last).collect();
                if !topics.is_empty() {
                    let event = *topics[(topic * topics.len() as f64) as usize];
                    self.ask(country, id, building, event);
                }
            }
            return;
        }
        let company = &mut self.companies[id.index()];
        let rested = company.buildings.iter().all(|b| b.spirit.proud == 0);
        if rested && record < RECORD_CHANCE {
            let proud = |b: &&OwnedBuilding| ready(b) && b.spirit.value >= PROUD;
            let proud: Vec<_> = company
                .buildings
                .iter()
                .filter(proud)
                .map(|b| b.id)
                .collect();
            if proud.is_empty() {
                return;
            }
            let building = proud[(place * proud.len() as f64) as usize];
            if let Some(b) = company.building_mut(building) {
                b.spirit.mode = Mode::Record;
                b.spirit.proud = RECORD_GAP;
                let kind = b.kind.def().name;
                company.notify(phrase!(
                    "«{kind}»: смена идёт на рекорд! Завтра предприятие сделает на четверть больше",
                    kind
                ));
            }
        }
    }

    /// Открыть ивент о сотрудниках предприятия. Боты отвечают сразу.
    fn ask(&mut self, country: &Country, id: CompanyId, building: BuildingId, event: EventId) {
        let company = &mut self.companies[id.index()];
        let Some(b) = company.building(building) else {
            return;
        };
        let Some(city) = country.city_of(b.plot) else {
            return;
        };
        let payroll = b.payroll(self.cities.get(city).wage);
        let scene = Scene { kind: b.kind, city };
        self.open_staff(id, building, event, scene, payroll);
    }

    fn open_staff(
        &mut self,
        id: CompanyId,
        building: BuildingId,
        event: EventId,
        scene: Scene,
        payroll: f64,
    ) {
        let company = &mut self.companies[id.index()];
        let open = company.affairs.ask(event, scene, self.cities.day, payroll);
        if let Some(b) = company.building_mut(building) {
            b.spirit.event = Some(open);
        }
        self.answer_for_bot(id, open);
    }

    /// Ответ на ивент о сотрудниках подействовал на предприятие.
    pub(crate) fn settle_staff(&mut self, id: CompanyId, open: &Open, points: f64) {
        let event = open.event;
        let company = &mut self.companies[id.index()];
        let mut buildings = company.buildings.iter_mut();
        let Some(b) = buildings.find(|b| b.spirit.event == Some(open.id)) else {
            return;
        };
        b.spirit.event = None;
        b.spirit.angry = 0;
        b.spirit.remember(points);
        if event == STRIKE && points > 0.0 {
            b.spirit.strike = 0;
        } else if event == THREAT && points < 0.0 {
            b.spirit.strike = STRIKE_DAYS;
            let building = b.id;
            self.open_staff(id, building, STRIKE, open.scene, open.turnover);
        }
    }
}

impl Company {
    /// Забастовка кончается сама; ивент снесённого предприятия и угроза успокоившихся снимаются.
    fn close_strikes(&mut self) {
        let mut over = Vec::new();
        let wait = STRIKE.def().choices.last().map(|c| c.outcome(true));
        for b in &mut self.buildings {
            let spirit = &mut b.spirit;
            if spirit.strike > 0 {
                spirit.strike -= 1;
                if spirit.strike == 0 {
                    // молчание — то же, что ответ «Ждать»
                    if let Some(wait) = wait.filter(|_| spirit.event.is_some()) {
                        spirit.remember(wait.spirit);
                        let reputation = &mut self.affairs.reputation;
                        *reputation = (*reputation + wait.reputation).max(0.0);
                    }
                    spirit.value = spirit.value.max(BACK);
                    spirit.angry = 0;
                    // платить за уже кончившуюся забастовку не за что
                    spirit.event = None;
                    over.push(phrase!(
                        "«{kind}»: забастовка закончилась, люди вернулись к работе",
                        kind = b.kind.def().name
                    ));
                }
            }
        }
        let threat = |id: u32| {
            let mut open = self.affairs.open.iter();
            open.any(|o| o.id == id && o.event == THREAT)
        };
        for b in &mut self.buildings {
            if b.spirit.value >= LOW && b.spirit.event.is_some_and(threat) {
                b.spirit.event = None;
                over.push(phrase!(
                    "«{kind}»: сотрудники передумали бастовать",
                    kind = b.kind.def().name
                ));
            }
        }
        let known: Vec<_> = self
            .buildings
            .iter()
            .filter_map(|b| b.spirit.event)
            .collect();
        self.affairs
            .open
            .retain(|o| o.event.sector != affairs::Sector::Staff || known.contains(&o.id));
        for text in over {
            self.notify(text);
        }
    }

    /// Вечер одного предприятия.
    fn live(&mut self, country: &Country, cities: &Cities, i: usize) {
        let b = &self.buildings[i];
        let Some(city) = country.city_of(b.plot).filter(|_| b.has_spirit()) else {
            return;
        };
        let wage = cities.get(city).wage;
        let target = self.spirit_target(b, wage);
        // за нищенскую зарплату уходят и так, см. [`Cities::staff`]: второй раз не считаем
        let poor = b.payroll(wage) < 0.6 * wage * b.need();
        let b = &mut self.buildings[i];
        let staff = b.staff();
        let s = &mut b.spirit;
        // пока никого не наняли, радоваться и обижаться некому
        if staff > 0.0 {
            s.value += (target - s.value) * DRIFT;
        }
        s.mode = Mode::Usual;
        s.stability += (CALM - s.stability) * CALMING;
        s.proud = s.proud.saturating_sub(1);
        for act in &mut s.acts {
            act.left = act.left.saturating_sub(1);
            act.habit *= 1.0 - FORGET;
        }
        s.angry = if s.value < ANGRY && s.strike == 0 && staff > 0.0 {
            s.angry.saturating_add(1)
        } else {
            0
        };
        if s.value < LEAVE && s.strike == 0 && !poor {
            s.leaving += staff * QUIT * (LEAVE - s.value) / LEAVE;
            let gone = s.leaving.floor();
            s.leaving -= gone;
            for _ in 0..gone as u32 {
                quit(b);
            }
        }
    }

    /// Сделать доброе дело для сотрудников. Проверки и цена — [`deed_ready`].
    fn treat(&mut self, id: BuildingId, deed: Deed, cost: f64) {
        if cost > 0.0 {
            self.spend_at(id, cost);
        }
        let Some(b) = self.building_mut(id) else {
            return;
        };
        if deed == Deed::Training {
            let lesson = LESSON * b.spirit.gain(deed) / deed.def().points;
            for unit in b.units.iter_mut().flatten().filter(|u| u.staff > 0.0) {
                unit.qualification = (unit.qualification + lesson).min(100.0);
            }
        }
        if deed == Deed::DayOff {
            b.spirit.mode = Mode::DayOff;
        }
        let need = b.need();
        b.spirit.act(deed, need);
    }
}

impl Game {
    /// Поступок игрока, менеджера или бота: проверки одни.
    pub(crate) fn encourage(
        &mut self,
        country: &Country,
        owner: CompanyId,
        id: BuildingId,
        deed: Deed,
    ) -> Reply {
        let company = &self.world.companies[owner.index()];
        let b = company.building(id).ok_or(Key("Здание не найдено"))?;
        let city = country.city_of(b.plot).ok_or(Key("Город не найден"))?;
        let cost = deed_ready(b, deed, self.wage(city))?;
        if company.cash < cost {
            return Err(phrase!(
                "Не хватает денег, нужно {cost}",
                cost = money(cost)
            ));
        }
        let points = b.spirit.gain(deed).round();
        let now = b.spirit.at_once(deed).round();
        self.world.companies[owner.index()].treat(id, deed, cost);
        Ok(phrase!(
            "Рабочий дух сразу +{now}, его цель +{points}: тает за {days} дн.",
            now,
            points,
            days = deed.def().days
        ))
    }

    fn wage(&self, city: CityId) -> f64 {
        self.world.cities.get(city).wage
    }
}

#[cfg(test)]
mod tests;
