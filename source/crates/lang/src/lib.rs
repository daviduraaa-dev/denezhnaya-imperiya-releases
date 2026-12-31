//! Перевод игры. Ключ строки — сам русский текст с именованными местами: нет перевода — игрок
//! видит русский. Что где лежит и как переводить — `docs/Перевод.md`.
//!
//! - [`Key`] — неизменяемая строка из таблиц игры, [`phrase!`] — фраза с подстановками. Обе хранят
//!   ключ и данные, а не готовый текст: язык выбирается при показе (`Display`).
//! - [`tr!`] — сразу готовая строка на текущем языке, для окон.
//! - [`Num`] и [`Date`] — числа, деньги и даты в записи текущего языка.
//!
//! Язык — свойство процесса, а не партии: на расчёты он не влияет.

mod catalog;
mod number;
mod phrase;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::cell::Cell;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

pub use catalog::{Entry, latin, load, parse, translation, translations};

/// Подключить переводы всех языков.
pub fn load_all() {
    load(Lang::En, include_str!("../po/en.po"));
    load(Lang::Fr, include_str!("../po/fr.po"));
    load(Lang::PtBr, include_str!("../po/pt-BR.po"));
    load(Lang::Es, include_str!("../po/es.po"));
}

/// Перевод строки, известной только при запуске: строка списка новшеств. Нет перевода — она сама.
pub fn translated(text: &str) -> String {
    catalog::find(text, current()).0.into_owned()
}

pub use number::{Date, Num, calendar, date, money, num, percent, pieces, price};
pub use phrase::{Arg, Key, Phrase};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Lang {
    #[default]
    Ru,
    En,
    Fr,
    PtBr,
    Es,
    /// Только для разработки: русские строки латиницей и на треть длиннее. Кириллица на экране при
    /// этом языке — строка в обход перевода.
    Long,
}

impl Lang {
    /// Языки, которые выбирает игрок.
    pub const ALL: [Self; 5] = [Self::Ru, Self::En, Self::Fr, Self::PtBr, Self::Es];

    /// Постоянное обозначение: имя файла перевода и значение в настройках.
    pub fn code(self) -> &'static str {
        match self {
            Self::Ru => "ru",
            Self::En => "en",
            Self::Fr => "fr",
            Self::PtBr => "pt-BR",
            Self::Es => "es",
            Self::Long => "long",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        let mut all = Self::ALL.into_iter().chain([Self::Long]);
        all.find(|l| l.code().eq_ignore_ascii_case(code))
    }

    /// Название на самом языке.
    pub fn name(self) -> &'static str {
        match self {
            Self::Ru => "Русский",
            Self::En => "English",
            Self::Fr => "Français",
            Self::PtBr => "Português (Brasil)",
            Self::Es => "Español",
            Self::Long => "Long",
        }
    }

    /// Язык по обозначению Windows (`fr-CA`); незнакомый — английский.
    pub fn from_system(tag: &str) -> Self {
        let main = tag.split(['-', '_']).next().unwrap_or_default();
        match main.to_ascii_lowercase().as_str() {
            "ru" => Self::Ru,
            "fr" => Self::Fr,
            "pt" => Self::PtBr,
            "es" => Self::Es,
            _ => Self::En,
        }
    }

    /// Номер формы множественного числа. Формы: в русском «1 день, 2 дня, 5 дней», в остальных
    /// «один, много».
    pub fn plural(self, n: f64) -> usize {
        let n = n.abs();
        match self {
            Self::Ru | Self::Long => {
                if n.fract() != 0.0 {
                    return 1;
                }
                match (n % 10.0, n % 100.0) {
                    (_, 11.0..=14.0) => 2,
                    (1.0, _) => 0,
                    (2.0..=4.0, _) => 1,
                    _ => 2,
                }
            }
            Self::En | Self::Es => usize::from(n != 1.0),
            Self::Fr | Self::PtBr => usize::from(n >= 2.0),
        }
    }

    /// Сколько форм множественного числа пишет переводчик.
    pub fn plural_forms(self) -> usize {
        if matches!(self, Self::Ru | Self::Long) {
            3
        } else {
            2
        }
    }
}

impl Serialize for Lang {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(self.code())
    }
}

/// Незнакомый язык — английский: из-за него не теряются остальные настройки.
impl<'de> Deserialize<'de> for Lang {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let code = String::deserialize(from)?;
        Ok(Self::from_code(&code).unwrap_or(Self::En))
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

thread_local! {
    static SCOPED: Cell<Option<Lang>> = const { Cell::new(None) };
}

/// Язык, на котором сейчас показывают тексты.
pub fn current() -> Lang {
    if let Some(lang) = SCOPED.get() {
        return lang;
    }
    match CURRENT.load(Relaxed) {
        1 => Lang::En,
        2 => Lang::Fr,
        3 => Lang::PtBr,
        4 => Lang::Es,
        5 => Lang::Long,
        _ => Lang::Ru,
    }
}

pub fn select(lang: Lang) {
    CURRENT.store(lang as u8, Relaxed);
}

/// Выполнить `f` на языке `lang` в этом потоке: для проверок, которые идут рядом с другими.
pub fn scoped<T>(lang: Lang, f: impl FnOnce() -> T) -> T {
    struct Restore(Option<Lang>);
    impl Drop for Restore {
        fn drop(&mut self) {
            SCOPED.set(self.0);
        }
    }
    let _restore = Restore(SCOPED.replace(Some(lang)));
    f()
}

/// Фраза: русский текст и именованные подстановки. `phrase!("Склад полон: {goods}", goods = name)`.
#[macro_export]
macro_rules! phrase {
    ($key:literal $(,)?) => {
        $crate::Phrase::from($crate::Key($key))
    };
    ($key:literal, $($name:ident $(= $value:expr)?),+ $(,)?) => {
        $crate::Phrase::new($key, [$((stringify!($name), $crate::phrase!(@ $name $($value)?))),+])
    };
    (@ $name:ident) => { $crate::Arg::from($name) };
    (@ $name:ident $value:expr) => { $crate::Arg::from($value) };
}

/// Готовая строка на текущем языке; пишется как [`phrase!`].
#[macro_export]
macro_rules! tr {
    ($($all:tt)+) => { $crate::phrase!($($all)+).to_string() };
}
