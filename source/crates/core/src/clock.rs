//! Часы симуляции. Время измеряется в реальных секундах, один шаг всегда равен одному дню.

use crate::config::TICK_SECONDS;
use di_lang::{Phrase, phrase};
use std::time::Duration;

#[derive(
    serde::Serialize,
    serde::Deserialize,
    Debug,
    Default,
    PartialEq,
    Eq,
    Clone,
    Copy,
    PartialOrd,
    Ord,
)]
pub enum Speed {
    Paused,
    Half,
    #[default]
    Normal,
    Double,
    Quadruple,
    Octuple,
    /// Так быстро, как успевает компьютер, пока кадры держатся на 60 в секунду: см. [`Clock::tune`].
    Max,
}

impl Speed {
    pub const LEVELS: [Self; 5] = [
        Self::Half,
        Self::Normal,
        Self::Double,
        Self::Quadruple,
        Self::Octuple,
    ];

    /// У «Максимума» — предел: день на каждый кадр при 60 кадрах/с. Сколько выходит, см. [`Pace::rate`].
    pub fn factor(self) -> f64 {
        match self {
            Self::Paused => 0.0,
            Self::Half => 0.5,
            Self::Normal => 1.0,
            Self::Double => 2.0,
            Self::Quadruple => 4.0,
            Self::Octuple => 8.0,
            Self::Max => 60.0 * TICK_SECONDS,
        }
    }

    pub fn interval(self) -> Option<Duration> {
        (self != Self::Paused).then(|| Duration::from_secs_f64(TICK_SECONDS / self.factor()))
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Pace {
    pub selected: Speed,
    pub effective: Speed,
    pub limit: Speed,
    pub day: Duration,
    pub frame: Duration,
    /// Во сколько раз время сейчас идёт быстрее обычного.
    pub rate: f64,
}

impl Pace {
    /// Доступна ли скорость при нынешней нагрузке. «Максимум» подстраивается под неё сам.
    pub fn allows(&self, speed: Speed) -> bool {
        speed <= self.limit || speed == Speed::Max
    }

    /// Скорость, которая получится из выбранной.
    fn fit(&self, speed: Speed) -> Speed {
        if self.allows(speed) {
            speed
        } else {
            self.limit
        }
    }
}

/// Кадр дольше этого — уже не 60 в секунду (с запасом на дрожание вертикальной синхронизации).
pub const LATE: Duration = Duration::from_micros(18_300);
/// Как часто «Максимум» меняет темп.
pub const WINDOW: Duration = Duration::from_secs(1);
/// Столько долгих кадров за [`WINDOW`] ещё не считается сбоем: подгрузка города.
const SPARE: u32 = 1;
/// Прибавка темпа после сбоя и самая большая; между ними она растёт каждое спокойное окно.
const GAIN: (f64, f64) = (0.01, 0.5);
/// Доля времени, которую могут занимать дни на «Максимуме».
const BUSY: f64 = 0.9;

#[derive(Debug)]
pub struct Clock {
    pace: Pace,
    progress: f64,
    slow: u8,
    fast: u8,
    /// «Максимум»: заданный темп, его следующая прибавка, средняя длительность дня в секундах
    /// и сколько дней прошло за окно.
    target: f64,
    gain: f64,
    cost: f64,
    days: u32,
}

impl Clock {
    pub fn new(selected: Speed) -> Self {
        Self {
            pace: Pace {
                selected,
                effective: selected,
                limit: Speed::Octuple,
                day: Duration::ZERO,
                frame: Duration::ZERO,
                rate: 0.0,
            },
            progress: 0.0,
            slow: 0,
            fast: 0,
            target: 0.0,
            gain: 0.0,
            cost: 0.0,
            days: 0,
        }
        .started()
    }

    pub fn pace(&self) -> Pace {
        self.pace
    }

    fn started(mut self) -> Self {
        self.force(self.pace.selected);
        self
    }

    fn interval(&self) -> Option<Duration> {
        match self.pace.effective {
            Speed::Max => Some(Duration::from_secs_f64(TICK_SECONDS / self.target)),
            speed => speed.interval(),
        }
    }

    pub fn select(&mut self, speed: Speed) -> Result<(), Phrase> {
        if !self.pace.allows(speed) && speed != self.pace.selected {
            return Err(phrase!(
                "При текущей нагрузке доступно до ×{factor}",
                factor = self.pace.limit.factor()
            ));
        }
        self.force(speed);
        Ok(())
    }

    /// Выбрать скорость, даже если по нагрузке она сейчас недоступна: действует потолок.
    fn force(&mut self, speed: Speed) {
        self.pace.selected = speed;
        self.settle();
    }

    /// Действительная скорость по выбранной и потолку. «Максимум» начинает с потолка, а после паузы
    /// продолжает с прежнего темпа.
    fn settle(&mut self) {
        let speed = self.pace.fit(self.pace.selected);
        let same = speed == self.pace.effective;
        self.pace.effective = speed;
        if speed != Speed::Max {
            self.pace.rate = speed.factor();
            return;
        }
        if self.target == 0.0 {
            (self.target, self.gain) = (self.pace.limit.factor(), GAIN.1);
        }
        if !same || self.pace.rate == 0.0 {
            (self.pace.rate, self.days) = (self.target, 0);
        }
    }

    pub fn remaining(&self) -> Option<Duration> {
        self.interval().map(|t| t.mul_f64(1.0 - self.progress))
    }

    /// При опоздании начинаем следующий интервал заново. Долг по дням не накапливается.
    pub fn advance(&mut self, elapsed: Duration) -> bool {
        let Some(step) = self.interval() else {
            return false;
        };
        if elapsed >= step.mul_f64(1.0 - self.progress) {
            self.progress = 0.0;
            true
        } else {
            self.progress = (self.progress + elapsed.as_secs_f64() / step.as_secs_f64()).min(1.0);
            false
        }
    }

    /// Ухудшение два дня подряд снижает потолок. Для возврата на ступень нужно
    /// пять спокойных дней. У кадра и расчёта разные бюджеты, у повышения запас больше.
    pub fn observe(&mut self, day: Duration, frame: Duration) {
        self.pace.day = day;
        self.pace.frame = frame;
        if self.pace.effective == Speed::Max {
            self.days += 1;
            let day = day.as_secs_f64();
            self.cost += (day - self.cost) * if day > self.cost { 0.3 } else { 0.05 };
            return;
        }
        self.restrain();
    }

    /// Раз в [`WINDOW`] подобрать темп «Максимума». `late` — кадров дольше [`LATE`] за это время,
    /// `None` — кадров не было: город грузится или окно свёрнуто.
    ///
    /// Кадры сбились — темп сразу падает и снова растёт понемногу, всё смелее: у предела он
    /// пробует ускориться раз в несколько секунд. Медленнее обычных скоростей не идёт.
    pub fn tune(&mut self, elapsed: Duration, late: Option<u32>) {
        let days = std::mem::take(&mut self.days);
        let (Speed::Max, Some(late)) = (self.pace.effective, late) else {
            return;
        };
        self.pace.rate = f64::from(days) * TICK_SECONDS / elapsed.as_secs_f64();
        self.restrain();
        let least = self.pace.limit.factor();
        if late > SPARE {
            // на самом медленном темпе кадры сбились не из-за дней: разгону это не мешает
            if self.target > least {
                self.gain = GAIN.0;
            }
            self.target *= 0.7;
        } else {
            self.target *= 1.0 + self.gain;
            self.gain = (self.gain * 1.5).min(GAIN.1);
        }
        let most = (BUSY * TICK_SECONDS / self.cost.max(1e-6)).min(Speed::Max.factor());
        self.target = self.target.min(most).max(least);
    }

    fn restrain(&mut self) {
        let Pace {
            day, frame, limit, ..
        } = self.pace;
        let now = self.pace.effective.min(limit);
        let fits =
            |speed: Speed, share: f64| day.as_secs_f64() * speed.factor() <= TICK_SECONDS * share;
        // Долгий кадр сам по себе не говорит, сколько стоит день. Снижаем
        // скорость на одну ступень и снова замеряем под меньшей нагрузкой.
        let safe = Speed::LEVELS
            .into_iter()
            .rev()
            .find(|&s| fits(s, 0.75) && (frame <= Duration::from_millis(33) || s < now))
            .unwrap_or(Speed::Half);
        if safe < limit {
            self.fast = 0;
            self.slow += 1;
            if self.slow >= 2 {
                self.slow = 0;
                self.pace.limit = safe;
            }
        } else {
            self.slow = 0;
            let next = Speed::LEVELS.into_iter().find(|&s| s > limit);
            if let Some(up) = next.filter(|&s| fits(s, 0.55) && frame <= Duration::from_millis(25))
            {
                self.fast += 1;
                if self.fast >= 5 {
                    self.fast = 0;
                    self.pace.limit = up;
                }
            } else {
                self.fast = 0;
            }
        }
        self.settle();
    }
}
