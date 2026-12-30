//! Окно персонажа (`client/CharacterPanel.lua`): энергия, характеристики, опыт и занятия.
//! Здесь только содержимое: строки, которые нарисует временное окно или будущий интерфейс.

use di_core::{
    Game, Stat,
    character::{train_cost, xp_need},
    config::{ENERGY_REGEN, MAX_STAT, TRAIN_ENERGY, WORK_ENERGY},
};
use di_lang::{num, tr};

#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Energy(String),
    Stat {
        stat: Stat,
        title: String,
        desc: String,
        /// Доля опыта до следующего уровня.
        progress: f32,
        /// Кнопка занятия: подпись; `None` — уровень предельный.
        train: Option<String>,
        /// Хватает ли денег и энергии.
        can: bool,
    },
}

pub fn contents(game: &Game) -> Vec<Line> {
    let c = game.company();
    let mut out = vec![Line::Energy(tr!(
        "Энергия: {energy} / {max}  (+{regen} в день; работа −{work}, занятие −{training})",
        energy = num(c.energy, 0),
        max = num(c.stats.max_energy(), 0),
        regen = num(ENERGY_REGEN, 0),
        work = num(WORK_ENERGY, 0),
        training = num(TRAIN_ENERGY, 0)
    ))];
    for &stat in Stat::ALL {
        let level = c.stats.get(stat);
        let xp = c.xp[stat.index()];
        let cost = train_cost(level);
        out.push(Line::Stat {
            stat,
            title: format!("{} · {level}", stat.def().name),
            desc: stat.def().desc.into(),
            progress: (xp / xp_need(level)).clamp(0.0, 1.0) as f32,
            train: (level < MAX_STAT)
                .then(|| tr!("Занятие {cost}", cost = di_core::format::money(cost))),
            can: c.cash >= cost && c.energy >= TRAIN_ENERGY,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::tasks::{ComputeTaskPool, TaskPoolBuilder};

    #[test]
    fn lists_energy_and_all_stats() {
        let pool = ComputeTaskPool::get_or_init(|| TaskPoolBuilder::new().num_threads(2).build());
        let country = di_core::Country::new(pool);
        let game = Game::new(&country, 1);
        let lines = contents(&game);
        assert_eq!(lines.len(), 1 + Stat::COUNT);
        assert!(matches!(&lines[0], Line::Energy(t) if t.starts_with("Энергия: 100 / 100")));
        assert!(
            matches!(&lines[1], Line::Stat { train: Some(t), can: true, .. } if t == "Занятие $2 000")
        );
    }
}
