//! Настройки игрока: значения по умолчанию и пределы.
//!
//! Перевод: все строки этого файла — ключи.

use di_lang::Key;

#[derive(Debug)]
pub struct SliderDef {
    pub name: Key,
    pub default: f64,
    pub min: f64,
    pub max: f64,
}

#[derive(Debug)]
pub struct ToggleDef {
    pub name: Key,
    pub default: bool,
}

const fn slider(name: &'static str, default: f64, min: f64, max: f64) -> SliderDef {
    SliderDef {
        name: Key(name),
        default,
        min,
        max,
    }
}

const fn toggle(name: &'static str, default: bool) -> ToggleDef {
    ToggleDef {
        name: Key(name),
        default,
    }
}

pub static MUSIC: SliderDef = slider("Музыка", 0.5, 0.0, 1.0);
pub static SFX: SliderDef = slider("Звуки", 0.7, 0.0, 1.0);
pub static SENSITIVITY: SliderDef = slider("Чувствительность карты", 1.0, 0.3, 3.0);
pub static SHADOWS: ToggleDef = toggle("Тени", true);
pub static DETAIL: ToggleDef = toggle("Детали зданий", true);

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Settings {
    pub music: f64,
    pub sfx: f64,
    pub sensitivity: f64,
    pub shadows: bool,
    pub detail: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            music: MUSIC.default,
            sfx: SFX.default,
            sensitivity: SENSITIVITY.default,
            shadows: SHADOWS.default,
            detail: DETAIL.default,
        }
    }
}

impl SliderDef {
    /// Значение в пределах; нечисло становится значением по умолчанию.
    pub fn sanitize(&self, value: f64) -> f64 {
        if value.is_finite() {
            value.clamp(self.min, self.max)
        } else {
            self.default
        }
    }
}

impl Settings {
    #[must_use]
    pub fn sanitized(self) -> Self {
        Self {
            music: MUSIC.sanitize(self.music),
            sfx: SFX.sanitize(self.sfx),
            sensitivity: SENSITIVITY.sanitize(self.sensitivity),
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_limits_and_rejects_nan() {
        let bad = Settings {
            music: 7.0,
            sfx: f64::NAN,
            sensitivity: -1.0,
            ..Settings::default()
        };
        let clean = bad.sanitized();
        assert_eq!((clean.music, clean.sfx, clean.sensitivity), (1.0, 0.7, 0.3));
    }
}
