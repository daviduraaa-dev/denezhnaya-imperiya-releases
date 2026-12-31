//! Отрасли и устройство ивентов. Сами ивенты — в [`super::industries`] и [`super::services`].
//!
//! Перевод: все строки этого файла — ключи.

use super::{industries as i, services as s, staff};
use crate::products::Industry;
use di_lang::Key;

#[derive(Debug)]
pub struct EventDef {
    pub name: Key,
    pub good: bool,
    pub story: Key,
    pub choices: &'static [Choice],
}

/// С такой переменой репутации ивент уже крупный.
const MAJOR: f64 = 10.0;
/// С такой переменой рабочего духа — тоже.
const MAJOR_SPIRIT: f64 = 15.0;

impl EventDef {
    /// Крупный ивент: хоть один исход меняет репутацию на [`MAJOR`] и больше или рабочий дух на
    /// [`MAJOR_SPIRIT`].
    pub fn major(&self) -> bool {
        let outcomes = self.choices.iter().flat_map(|c| [&c.good, &c.bad]);
        outcomes
            .into_iter()
            .any(|o| o.reputation.abs() >= MAJOR || o.spirit.abs() >= MAJOR_SPIRIT)
    }

    /// Лучший из подходящих ответов, если всё сложится удачно: сначала те, после которых компании
    /// лучше, чем было, среди них — самый выгодный. `room` — сколько репутации не хватает до полной:
    /// больше компания не получит.
    pub(super) fn best(&self, room: f64, fits: impl Fn(&Choice) -> bool) -> Option<u8> {
        let gain = |c: &Choice| {
            c.good.reputation.min(room) + c.good.money + c.good.brand + c.good.spirit * SPIRIT_WORTH
        };
        let score = |c: &Choice| (gain(c) > 0.0, gain(c) - c.cost);
        let ready = (0..).zip(self.choices).filter(|(_, c)| fits(c));
        ready
            .max_by(|(_, a), (_, b)| {
                let ((x, n), (y, m)) = (score(a), score(b));
                x.cmp(&y).then(n.total_cmp(&m))
            })
            .map(|(i, _)| i)
    }
}

/// Сколько процентов месячных зарплат стоит очко рабочего духа.
const SPIRIT_WORTH: f64 = 5.0;

/// Ответ на ивент. Деньги везде — в процентах среднего месячного оборота, а у
/// ивентов о сотрудниках — месячных зарплат предприятия.
#[derive(Debug)]
pub struct Choice {
    pub label: Key,
    /// Платится сразу.
    pub cost: f64,
    /// Шанс удачи в процентах; 100 — исход известен заранее.
    pub chance: u8,
    good: Outcome,
    bad: Outcome,
}

#[derive(Clone, Copy, Debug)]
pub struct Outcome {
    pub text: Key,
    pub reputation: f64,
    /// Доход, а меньше нуля — расход.
    pub money: f64,
    /// Прибавка известности товаров.
    pub brand: f64,
    /// Перемена рабочего духа предприятия; бывает только у ивентов о сотрудниках.
    pub spirit: f64,
}

impl Choice {
    pub fn outcome(&self, lucky: bool) -> &Outcome {
        if lucky { &self.good } else { &self.bad }
    }

    /// Исход известен заранее.
    pub fn sure(&self) -> bool {
        self.chance >= 100
    }
}

pub(super) const fn good(
    name: &'static str,
    story: &'static str,
    choices: &'static [Choice],
) -> EventDef {
    EventDef {
        name: Key(name),
        good: true,
        story: Key(story),
        choices,
    }
}

pub(super) const fn bad(
    name: &'static str,
    story: &'static str,
    choices: &'static [Choice],
) -> EventDef {
    EventDef {
        name: Key(name),
        good: false,
        story: Key(story),
        choices,
    }
}

/// Известный заранее исход.
pub(super) const fn sure(label: &'static str, cost: f64, outcome: Outcome) -> Choice {
    odds(label, cost, 100, outcome, outcome)
}

pub(super) const fn odds(
    label: &'static str,
    cost: f64,
    chance: u8,
    good: Outcome,
    bad: Outcome,
) -> Choice {
    Choice {
        label: Key(label),
        cost,
        chance,
        good,
        bad,
    }
}

pub(super) const fn out(reputation: f64, text: &'static str) -> Outcome {
    Outcome {
        text: Key(text),
        reputation,
        money: 0.0,
        brand: 0.0,
        spirit: 0.0,
    }
}

impl Outcome {
    pub(super) const fn money(mut self, percent: f64) -> Self {
        self.money = percent;
        self
    }

    pub(super) const fn brand(mut self, points: f64) -> Self {
        self.brand = points;
        self
    }

    pub(super) const fn spirit(mut self, points: f64) -> Self {
        self.spirit = points;
        self
    }
}

#[derive(Debug)]
pub struct SectorDef {
    pub name: Key,
    /// Шанс ивента в день у акционерного общества: чем чаще проверки, тем выше.
    pub chance: f64,
    events: &'static [EventDef],
}

const fn sector(name: &'static str, chance: f64, events: &'static [EventDef]) -> SectorDef {
    SectorDef {
        name: Key(name),
        chance,
        events,
    }
}

keyed_table! {
    /// Чем занимается предприятие. Первые — отрасли [`Industry`] в том же порядке.
    pub enum Sector: SectorDef {
        Agro = "agro" => sector("Сельское хозяйство", 0.06, i::AGRO),
        Food = "food" => sector("Пищевая промышленность", 0.08, i::FOOD),
        Textile = "textile" => sector("Лёгкая промышленность", 0.05, i::TEXTILE),
        Wood = "wood" => sector("Лес и мебель", 0.05, i::WOOD),
        Metal = "metal" => sector("Металлургия", 0.07, i::METAL),
        Materials = "materials" => sector("Стройматериалы", 0.06, i::MATERIALS),
        Electronics = "electronics" => sector("Электроника", 0.06, i::ELECTRONICS),
        Petro = "petro" => sector("Нефтехимия", 0.08, i::PETRO),
        Pharma = "pharma" => sector("Фармацевтика", 0.08, i::PHARMA),
        Auto = "auto" => sector("Автопром", 0.07, i::AUTO),
        Trade = "trade" => sector("Торговля", 0.05, s::TRADE),
        Transport = "transport" => sector("Транспорт", 0.07, s::TRANSPORT),
        Banks = "banks" => sector("Банки", 0.07, s::BANKS),
        Property = "property" => sector("Недвижимость", 0.06, s::PROPERTY),
        General = "general" => sector("Компания", super::PUBLIC_CHANCE, s::GENERAL),
        // сами эти ивенты не случаются: их присылает [`crate::spirit`]
        Staff = "staff" => sector("Сотрудники", 0.0, staff::STAFF),
    }
}

impl Sector {
    pub fn of(industry: Industry) -> Self {
        Self::ALL[industry.index()]
    }

    /// Отрасль товаров; у торговли, транспорта, банков и недвижимости её нет.
    pub fn industry(self) -> Option<Industry> {
        Industry::from_index(self.index())
    }

    pub fn events(self) -> &'static [EventDef] {
        self.def().events
    }
}
