//! Настройки новой партии: боты-конкуренты, начальный капитал, частота событий.
//! Меню одиночной игры и хост сетевого лобби передают их в [`crate::Game::with_setup`];
//! перед этим [`Setup::checked`] проверяет каждое поле.

use crate::config::START_CASH;
use di_lang::{Key, Phrase, phrase};

/// Ботов в партии по умолчанию.
pub const BOTS: u8 = 12;
/// Больше ботов не бывает: день и решения остаются дешёвыми.
pub const MAX_BOTS: u8 = 32;
/// Наибольший начальный капитал из своих настроек.
pub const MAX_CASH: f64 = 10_000_000.0;
/// Наименьший начальный капитал.
pub const MIN_CASH: f64 = 10_000.0;

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    /// Одиночная игра: треть ботов сильные, половина средние, остальные слабые.
    #[default]
    Single,
    /// Сетевая игра: в основном слабые, треть средних, сильных минимум.
    Network,
}

/// Как часто случаются хорошие или плохие события городов, по сравнению с исходной игрой.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Frequency {
    Never,
    Rare,
    #[default]
    Normal,
    Often,
}

impl Frequency {
    pub const ALL: [Self; 4] = [Self::Never, Self::Rare, Self::Normal, Self::Often];

    /// Множитель вероятности: ×0, ×0,5, ×1 (как в исходной игре), ×3.
    pub fn factor(self) -> f64 {
        match self {
            Self::Never => 0.0,
            Self::Rare => 0.5,
            Self::Normal => 1.0,
            Self::Often => 3.0,
        }
    }

    pub fn name(self) -> Key {
        match self {
            Self::Never => Key("Нет"),
            Self::Rare => Key("Реже"),
            Self::Normal => Key("Как в оригинале"),
            Self::Often => Key("Чаще"),
        }
    }

    pub fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }
}

/// Частота событий городов. Хорошее — мера правительства в пользу рождаемости,
/// плохие — урезанный бюджет роддомов и коллапс чёрного рынка.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Events {
    pub good: Frequency,
    pub bad: Frequency,
}

/// Сколько ботов какой силы.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lineup {
    pub strong: u8,
    pub medium: u8,
    pub weak: u8,
}

impl Lineup {
    pub fn total(self) -> u8 {
        self.strong + self.medium + self.weak
    }

    /// Состав по умолчанию для режима и `total` ботов.
    pub fn default_for(mode: Mode, total: u8) -> Self {
        let strong = match mode {
            Mode::Single => total / 3,
            Mode::Network => 1,
        };
        Self::with_strong(mode, total, strong)
    }

    /// Свои настройки: `strong` сильных, остальные делятся между средними и слабыми,
    /// как в составе по умолчанию. Ботов каждой силы — хотя бы по одному.
    pub fn with_strong(mode: Mode, total: u8, strong: u8) -> Self {
        let total = total.clamp(3, MAX_BOTS);
        let strong = strong.clamp(1, total - 2);
        let rest = total - strong;
        // доля средних среди не сильных: в одиночной игре половина всех из двух третей,
        // в сетевой — треть всех из остальных
        let medium = match mode {
            Mode::Single => f64::from(rest) * 0.75,
            Mode::Network => f64::from(rest) * f64::from(total / 3) / f64::from(total - 1),
        };
        let medium = (medium.round() as u8).clamp(1, rest - 1);
        Self {
            strong,
            medium,
            weak: rest - medium,
        }
    }

    /// Наибольшее число сильных при `total` ботах: средний и слабый остаются.
    pub fn max_strong(total: u8) -> u8 {
        total.clamp(3, MAX_BOTS) - 2
    }
}

/// Настройки партии.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Setup {
    pub mode: Mode,
    pub bots: Lineup,
    /// Начальный капитал игроков.
    pub start_cash: f64,
    /// Начальный капитал ботов.
    pub bot_cash: f64,
    pub events: Events,
}

impl Default for Setup {
    fn default() -> Self {
        Self::default_for(Mode::Single)
    }
}

impl Setup {
    /// «По умолчанию»: 12 ботов, у всех $500 000, события как в исходной игре.
    pub fn default_for(mode: Mode) -> Self {
        Self {
            mode,
            bots: Lineup::default_for(mode, BOTS),
            start_cash: START_CASH,
            bot_cash: START_CASH,
            events: Events::default(),
        }
    }

    /// Партия без ботов: так устроены старые тесты и замеры экономики.
    pub fn alone() -> Self {
        Self {
            bots: Lineup {
                strong: 0,
                medium: 0,
                weak: 0,
            },
            ..Self::default()
        }
    }

    /// Проверка настроек от меню или от клиента сети.
    pub fn checked(self) -> Result<Self, Phrase> {
        let cash_ok = |c: f64| (MIN_CASH..=MAX_CASH).contains(&c);
        if !cash_ok(self.start_cash) || !cash_ok(self.bot_cash) {
            return Err(phrase!(
                "Начальный капитал — от {min_cash} до {max_cash}",
                min_cash = crate::format::money(MIN_CASH),
                max_cash = crate::format::money(MAX_CASH)
            ));
        }
        let b = self.bots;
        if b.total() > MAX_BOTS {
            return Err(phrase!("Ботов не больше {max_bots}", max_bots = MAX_BOTS));
        }
        if b.total() > 0 && (b.strong == 0 || b.medium == 0 || b.weak == 0) {
            return Err(phrase!("Нужно хотя бы по одному боту каждой силы"));
        }
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_lineups_follow_the_request() {
        // одиночная: треть сильных, половина средних, остальное слабые
        let single = Lineup::default_for(Mode::Single, BOTS);
        assert_eq!((single.strong, single.medium, single.weak), (4, 6, 2));
        // сетевая: в основном слабые, треть средних, сильных минимум
        let net = Lineup::default_for(Mode::Network, BOTS);
        assert_eq!((net.strong, net.medium, net.weak), (1, 4, 7));
        for total in 3..=MAX_BOTS {
            for mode in [Mode::Single, Mode::Network] {
                for strong in 0..=total {
                    let l = Lineup::with_strong(mode, total, strong);
                    assert_eq!(l.total(), total);
                    assert!(l.strong >= 1 && l.medium >= 1 && l.weak >= 1, "{l:?}");
                }
            }
        }
    }

    #[test]
    fn checked_refuses_bad_values() {
        assert!(Setup::default().checked().is_ok());
        assert!(Setup::alone().checked().is_ok());
        let mut s = Setup {
            start_cash: 10_000_001.0,
            ..Setup::default()
        };
        assert!(s.checked().is_err());
        s.start_cash = f64::NAN;
        assert!(s.checked().is_err());
        let s = Setup {
            bot_cash: 0.0,
            ..Setup::default()
        };
        assert!(s.checked().is_err());
        let mut s = Setup::default();
        s.bots.weak = 0;
        assert!(s.checked().is_err());
        s.bots = Lineup {
            strong: 30,
            medium: 2,
            weak: 1,
        };
        assert!(s.checked().is_err());
    }
}
