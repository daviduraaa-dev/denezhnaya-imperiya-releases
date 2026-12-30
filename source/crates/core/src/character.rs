//! Характеристики персонажа и связанные с ними формулы.

use crate::config::{BASE_ENERGY, MAX_STAT};
use di_lang::Key;

#[derive(Debug)]
pub struct StatDef {
    pub name: Key,
    pub desc: Key,
}

keyed_table! {
    /// Характеристика персонажа, уровень `1..=MAX_STAT`: растёт от работы и обучения.
    pub enum Stat: StatDef {
        Intellect = "int" => StatDef { name: Key("Интеллект"), desc: Key("+5% опыта за ур.; аналитика с 3 ур.; разведка недр") },
        Charisma = "cha" => StatDef { name: Key("Харизма"), desc: Key("+1% привлекательности магазинов и +0.5% к оптовой цене за ур.; касса и реклама") },
        Strength = "str" => StatDef { name: Key("Сила"), desc: Key("+5 к макс. энергии и +10% к ручной работе с грузами за ур.") },
        Dexterity = "dex" => StatDef { name: Key("Ловкость"), desc: Key("+10% к ручной сборке и +0.5 к качеству за ур.") },
        Leadership = "lead" => StatDef { name: Key("Лидерство"), desc: Key("+1% к мощности всех отделов за ур.") },
        Trade = "trade" => StatDef { name: Key("Торговля"), desc: Key("−0.5% к цене импорта и +0.5% к оптовой цене за ур.") },
    }
}

/// Уровни характеристик персонажа, каждый не меньше 1.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Stats([u32; Stat::COUNT]);

impl Default for Stats {
    fn default() -> Self {
        Self([1; Stat::COUNT])
    }
}

impl Stats {
    pub const fn get(&self, stat: Stat) -> u32 {
        self.0[stat.index()]
    }

    /// Уровень обрезается до `1..=MAX_STAT`.
    pub fn set(&mut self, stat: Stat, level: u32) {
        self.0[stat.index()] = level.clamp(1, MAX_STAT);
    }

    /// Множитель вида `1 + per × (уровень − 1)`.
    pub fn bonus(&self, stat: Stat, per: f64) -> f64 {
        1.0 + per * above_first(self.get(stat))
    }

    pub fn max_energy(&self) -> f64 {
        BASE_ENERGY + 5.0 * above_first(self.get(Stat::Strength))
    }
}

fn above_first(level: u32) -> f64 {
    f64::from(level) - 1.0
}

/// Опыт до следующего уровня.
pub fn xp_need(level: u32) -> f64 {
    100.0 * f64::from(level)
}

pub fn train_cost(level: u32) -> f64 {
    2000.0 * f64::from(level)
}

/// Секунд между нажатиями ручной работы: опытный персонаж работает быстрее.
pub fn work_cooldown(level: u32) -> f64 {
    (2.5 - 0.05 * above_first(level)).max(0.6)
}

/// Радиус поиска скрытого месторождения, стады.
pub fn prospect_radius(intellect: u32) -> f64 {
    150.0 + 10.0 * above_first(intellect)
}

/// Шанс найти скрытое месторождение.
pub fn prospect_chance(intellect: u32) -> f64 {
    (0.35 + 0.03 * above_first(intellect)).min(0.9)
}
