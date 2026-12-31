//! Числа, деньги и даты. Русская запись — та же, что была до перевода игры.

use std::fmt;

use crate::{Lang, current};

/// Неразрывный пробел: число не рвётся между строками. В русской записи — обычный, как было.
const NBSP: char = '\u{a0}';

/// Число, как его видит игрок.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Num {
    pub value: f64,
    pub digits: u8,
    pub(crate) flags: u8,
}

/// Делить тысячи.
const GROUP: u8 = 1;
/// Писать «+» у положительных.
const PLUS: u8 = 2;
/// По-русски дробь через запятую.
const COMMA: u8 = 4;
/// Доллары игры.
const MONEY: u8 = 8;
/// Настоящий минус вместо дефиса.
const MINUS: u8 = 16;
/// Без нулей в конце дроби.
const SHORT: u8 = 32;
const PERCENT: u8 = 64;

/// Число с `digits` знаками после запятой, тысячи не делятся.
pub fn num(value: impl Into<f64>, digits: u8) -> Num {
    Num {
        value: value.into(),
        digits,
        flags: 0,
    }
}

/// Количество: целое, с делением тысяч.
pub fn pieces(value: f64) -> Num {
    Num {
        value: (value.abs() + 0.5).floor().copysign(value),
        digits: 0,
        flags: GROUP,
    }
}

/// `-1234567.8` → `-$1 234 568`.
pub fn money(value: f64) -> Num {
    let sign = if value < 0.0 { -1.0 } else { 1.0 };
    Num {
        value: (value.abs() + 0.5).floor().copysign(sign),
        digits: 0,
        flags: GROUP | MONEY,
    }
}

/// Цена с дробью: `$12.50`.
pub fn price(value: f64, digits: u8) -> Num {
    Num {
        value,
        digits,
        flags: MONEY,
    }
}

/// Доля в процентах: `0.125` → `12.5%`.
pub fn percent(share: f64, digits: u8) -> Num {
    Num {
        value: share * 100.0,
        digits,
        flags: PERCENT,
    }
}

impl Num {
    #[must_use]
    pub fn plus(mut self) -> Self {
        self.flags |= PLUS;
        self
    }

    #[must_use]
    pub fn comma(mut self) -> Self {
        self.flags |= COMMA;
        self
    }

    #[must_use]
    pub fn minus(mut self) -> Self {
        self.flags |= MINUS;
        self
    }

    #[must_use]
    pub fn short(mut self) -> Self {
        self.flags |= SHORT;
        self
    }

    fn has(self, flag: u8) -> bool {
        self.flags & flag != 0
    }
}

impl fmt::Display for Num {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let lang = current();
        let russian = matches!(lang, Lang::Ru | Lang::Long);
        let mut digits = format!("{:.*}", usize::from(self.digits), self.value.abs());
        if self.has(SHORT) && digits.contains('.') {
            digits.truncate(digits.trim_end_matches('0').trim_end_matches('.').len());
        }
        let (whole, fraction) = digits.split_once('.').unwrap_or((&digits, ""));
        let point = match lang {
            Lang::Ru | Lang::Long if !self.has(COMMA) => '.',
            Lang::En => '.',
            _ => ',',
        };
        // у денег с дробью и у долей тысячи в русской записи не делились
        let grouped = self.value.is_finite() && (self.has(GROUP) || self.has(MONEY) && !russian);
        let separator = match lang {
            Lang::Ru | Lang::Long => ' ',
            Lang::En => ',',
            Lang::Fr => NBSP,
            Lang::PtBr | Lang::Es => '.',
        };
        let mut out = String::new();
        // как у `{:.0}`: знак есть и у −0,4, округлённого до нуля
        let negative = self.value.is_sign_negative() && !self.value.is_nan();
        if negative && !(self.has(GROUP) && !self.has(MONEY) && self.value == 0.0) {
            out.push(if self.has(MINUS) { '−' } else { '-' });
        } else if self.has(PLUS) {
            out.push('+');
        }
        if self.has(MONEY) {
            match lang {
                Lang::Fr => {}
                Lang::PtBr => out.extend(['$', NBSP]),
                _ => out.push('$'),
            }
        }
        for (i, digit) in whole.chars().enumerate() {
            if grouped && i > 0 && (whole.len() - i).is_multiple_of(3) {
                out.push(separator);
            }
            out.push(digit);
        }
        if !fraction.is_empty() {
            out.push(point);
            out.push_str(fraction);
        }
        if self.has(MONEY) && lang == Lang::Fr {
            out.extend([NBSP, '$']);
        }
        if self.has(PERCENT) {
            if matches!(lang, Lang::Fr | Lang::Es) {
                out.push(NBSP);
            }
            out.push('%');
        }
        f.pad(&out)
    }
}

/// День мира: в месяце 30 дней, в году 360, день 0 — 01.01.1990.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Date(pub u32);

pub fn date(day: u32) -> Date {
    Date(day)
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let (year, month, day) = (1990 + self.0 / 360, self.0 % 360 / 30 + 1, self.0 % 30 + 1);
        f.pad(&calendar(year, month, day))
    }
}

/// Дата настоящего календаря, как её пишут на языке игрока.
pub fn calendar(year: u32, month: u32, day: u32) -> String {
    match current() {
        Lang::Ru | Lang::Long => format!("{day:02}.{month:02}.{year}"),
        Lang::En => format!("{month:02}/{day:02}/{year}"),
        _ => format!("{day:02}/{month:02}/{year}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scoped;

    #[test]
    fn numbers_follow_the_language() {
        let show = |lang| {
            scoped(lang, || {
                format!(
                    "{}|{}|{}|{}|{}",
                    money(-1_234_567.8),
                    price(12.5, 2),
                    num(3.25, 1),
                    pieces(1500.0),
                    date(395)
                )
            })
        };
        assert_eq!(show(Lang::Ru), "-$1 234 568|$12.50|3.2|1 500|06.02.1991");
        assert_eq!(show(Lang::En), "-$1,234,568|$12.50|3.2|1,500|02/06/1991");
        let fr = "-1\u{a0}234\u{a0}568\u{a0}$|12,50\u{a0}$|3,2|1\u{a0}500|06/02/1991";
        assert_eq!(show(Lang::Fr), fr);
        assert_eq!(
            show(Lang::PtBr),
            "-$\u{a0}1.234.568|$\u{a0}12,50|3,2|1.500|06/02/1991"
        );
        assert_eq!(show(Lang::Es), "-$1.234.568|$12,50|3,2|1.500|06/02/1991");
        let share = |lang| scoped(lang, || percent(0.125, 1).to_string());
        assert_eq!(share(Lang::Es), "12,5\u{a0}%");
        assert_eq!(share(Lang::PtBr), "12,5%");
        assert_eq!(money(-0.2).to_string(), "-$0");
        assert_eq!(num(-2.5, 1).plus().minus().comma().to_string(), "−2,5");
        assert_eq!(num(2.0, 1).plus().short().to_string(), "+2");
    }
}
