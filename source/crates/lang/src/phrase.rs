//! Фраза с подстановками: хранится ключом и данными, показывается на языке игрока.

use std::borrow::Cow;
use std::fmt::{self, Write};
use std::sync::Arc;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{Date, Lang, Num, catalog, current, num};

/// Неизменяемая строка игры: название товара, подпись кнопки. Показывается на языке игрока.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key(pub &'static str);

impl Key {
    /// Русский текст: для проверок и журналов разработки, не для экрана.
    pub fn ru(self) -> &'static str {
        catalog::visible(self.0)
    }

    /// На языке игрока строчными: название посреди фразы.
    pub fn to_lowercase(self) -> String {
        lower(&self.to_string())
    }
}

/// Строчными. Сокращения и названия с заглавной внутри остаются: TV, PC portable, T-shirt.
fn lower(text: &str) -> String {
    if matches!(current(), Lang::Ru | Lang::Long) {
        return text.to_lowercase();
    }
    let keep = |word: &str| {
        let mut rest = word.chars().skip(1);
        word.starts_with("T-") || rest.any(char::is_uppercase)
    };
    let words = text.split(' ').map(|word| match keep(word) {
        true => word.into(),
        false => word.to_lowercase(),
    });
    words.collect::<Vec<_>>().join(" ")
}

macro_rules! shown {
    ($($type:ty),*) => {$(
        /// Текст на языке игрока.
        impl From<$type> for String {
            fn from(value: $type) -> Self {
                value.to_string()
            }
        }
    )*};
}
shown!(Key, Phrase, &Phrase, Num, Date);

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.pad(&render(self.0, &[], 0))
    }
}

/// Русский текст, на каком бы языке ни шла игра.
impl Serialize for Key {
    fn serialize<S: Serializer>(&self, out: S) -> Result<S::Ok, S::Error> {
        out.serialize_str(self.ru())
    }
}

/// Сравнение с русским текстом: от языка игры ответ не зависит.
impl PartialEq<&str> for Key {
    fn eq(&self, other: &&str) -> bool {
        self.ru() == *other
    }
}

impl PartialEq<&str> for Phrase {
    fn eq(&self, other: &&str) -> bool {
        self.ru() == *other
    }
}

type Args = Arc<[(Cow<'static, str>, Arg)]>;

/// Подстановка.
#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    Phrase(Phrase),
    Num(Num),
    Date(Date),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Kind {
    /// Показывается как есть: имена от игрока, готовые фразы старых партий.
    #[default]
    Raw,
    Key,
    /// Имя собственное: есть перевод — перевод, нет — латиницей.
    Proper,
}

/// Текст для игрока. В сохранении и в сети — одна строка, поэтому прежние партии с готовыми
/// фразами читаются тем же кодом.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Phrase {
    kind: Kind,
    text: Cow<'static, str>,
    args: Option<Args>,
}

impl Phrase {
    /// Пустой текст.
    pub const EMPTY: Self = Self {
        kind: Kind::Raw,
        text: Cow::Borrowed(""),
        args: None,
    };

    /// Для [`crate::phrase!`].
    pub fn new<const N: usize>(key: &'static str, args: [(&'static str, Arg); N]) -> Self {
        Self {
            kind: Kind::Key,
            text: key.into(),
            args: Some(args.map(|(name, arg)| (name.into(), arg)).into()),
        }
    }

    /// Текст, который не переводится: введён игроком или пришёл от системы.
    pub fn raw(text: impl Into<Cow<'static, str>>) -> Self {
        Self {
            text: text.into(),
            ..Self::default()
        }
    }

    /// Имя собственное: города, фирмы.
    pub fn proper(name: impl Into<Cow<'static, str>>) -> Self {
        Self {
            kind: Kind::Proper,
            text: name.into(),
            args: None,
        }
    }

    /// Фраза и её продолжение. Знаки и пробел между ними — в начале продолжения.
    #[must_use]
    pub fn then(self, next: impl Into<Self>) -> Self {
        crate::phrase!("{a}{b}", a = self, b = next.into())
    }

    /// Перечисление через запятую.
    pub fn list(mut items: Vec<Self>) -> Self {
        match items.len() {
            0 => Self::default(),
            1 => items.remove(0),
            n => {
                let rest = items.split_off(n.div_ceil(2));
                crate::phrase!("{a}, {b}", a = Self::list(items), b = Self::list(rest))
            }
        }
    }

    /// Пропустить через `f` все тексты: свой и вложенные. Для слов, пришедших по сети.
    #[must_use]
    pub fn map_text(self, f: &impl Fn(&str) -> String) -> Self {
        let args = self.args.map(|args| {
            let args = args.iter().map(|(name, arg)| {
                let arg = match arg.clone() {
                    Arg::Phrase(p) => Arg::Phrase(p.map_text(f)),
                    arg => arg,
                };
                (name.clone(), arg)
            });
            args.collect()
        });
        Self {
            text: f(&self.text).into(),
            args,
            ..self
        }
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Та же фраза, что записана этим русским ключом, с любыми подстановками.
    pub fn is(&self, key: Key) -> bool {
        self.kind == Kind::Key && self.text == key.0
    }

    /// Русский текст: для проверок и журналов разработки, не для экрана.
    pub fn ru(&self) -> String {
        crate::scoped(Lang::Ru, || self.to_string())
    }

    fn show(&self, depth: usize) -> String {
        match self.kind {
            Kind::Raw => self.text.to_string(),
            Kind::Key => render(&self.text, self.args.as_deref().unwrap_or_default(), depth),
            Kind::Proper => catalog::proper(&self.text),
        }
    }
}

impl From<Key> for Phrase {
    fn from(key: Key) -> Self {
        Self {
            kind: Kind::Key,
            text: key.0.into(),
            args: None,
        }
    }
}

/// Причина ошибки ввода-вывода: своя — на языке игрока, системная — как её назвала Windows.
impl From<std::io::Error> for Phrase {
    fn from(error: std::io::Error) -> Self {
        let own = error.get_ref().and_then(|e| e.downcast_ref::<Self>());
        own.cloned().unwrap_or_else(|| Self::raw(error.to_string()))
    }
}

/// Отказ как ошибка ввода-вывода: язык выбирается при показе.
impl std::error::Error for Phrase {}

impl fmt::Display for Phrase {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.pad(&self.show(0))
    }
}

impl From<Phrase> for Arg {
    fn from(phrase: Phrase) -> Self {
        Self::Phrase(phrase)
    }
}
impl From<&Phrase> for Arg {
    fn from(phrase: &Phrase) -> Self {
        Self::Phrase(phrase.clone())
    }
}
impl From<std::io::Error> for Arg {
    fn from(e: std::io::Error) -> Self {
        Phrase::from(e).into()
    }
}

impl From<Key> for Arg {
    fn from(key: Key) -> Self {
        Self::Phrase(key.into())
    }
}
impl From<Num> for Arg {
    fn from(num: Num) -> Self {
        Self::Num(num)
    }
}
impl From<Date> for Arg {
    fn from(date: Date) -> Self {
        Self::Date(date)
    }
}
/// Готовый текст: введённое игроком или уже показанное на его языке.
impl From<String> for Arg {
    fn from(text: String) -> Self {
        Self::Phrase(Phrase::raw(text))
    }
}
impl From<&String> for Arg {
    fn from(text: &String) -> Self {
        text.clone().into()
    }
}
impl From<&str> for Arg {
    fn from(text: &str) -> Self {
        text.to_owned().into()
    }
}
macro_rules! whole {
    ($($type:ty)+) => {$(
        impl From<$type> for Arg {
            fn from(n: $type) -> Self {
                // целые игры меньше 2⁵³
                #[allow(clippy::cast_precision_loss, clippy::cast_lossless)]
                Self::Num(num(n as f64, 0))
            }
        }
    )+};
}
whole!(i8 u8 u16 u32 u64 usize i32 i64);

/// Столько знаков после запятой, сколько есть у самого числа.
impl From<f64> for Arg {
    fn from(n: f64) -> Self {
        let digits = n.to_string().split_once('.').map_or(0, |(_, d)| d.len());
        Self::Num(num(n, digits.min(15) as u8))
    }
}

/// Вложенных фраз больше не бывает: глубже может быть только испорченный файл или чужой хозяин.
const MAX_DEPTH: usize = 8;
/// И длиннее, байт. Настоящие фразы короче тысячи.
const MAX_SHOWN: usize = 4096;

/// Показать строку `key` на текущем языке.
fn render(key: &str, args: &[(Cow<'static, str>, Arg)], depth: usize) -> String {
    if depth > MAX_DEPTH {
        return String::new();
    }
    let (text, lang) = catalog::find(key, current());
    fill(&text, args, lang, depth)
}

/// Знак рода в конце перевода названия: `Ferme{f}`. Подстановка с таким именем — не знак: `… {n}`.
fn mark(text: &str, args: &[(Cow<'static, str>, Arg)]) -> Option<&'static str> {
    ["m", "f", "n", "p", "mp", "fp"]
        .into_iter()
        .find(|m| text.ends_with(&format!("{{{m}}}")))
        .filter(|m| args.iter().all(|(name, _)| name != m))
}

/// Подставить `args`. `lang` — язык самого `text`: у непереведённой строки формы русские.
fn fill(text: &str, args: &[(Cow<'static, str>, Arg)], lang: Lang, depth: usize) -> String {
    let mut out = String::with_capacity(text.len() + args.len() * 8);
    let mut rest = match mark(text, args) {
        Some(m) => &text[..text.len() - m.len() - 2],
        None => text,
    };
    // каждая подстановка готовится один раз, сколько бы раз она ни стояла в тексте
    let mut ready: Vec<Option<String>> = vec![None; args.len()];
    while let Some((before, tail)) = rest.split_once('{') {
        if out.len() > MAX_SHOWN {
            return out;
        }
        out.push_str(before);
        let Some((slot, after)) = tail.split_once('}') else {
            out.push('{');
            rest = tail;
            continue;
        };
        rest = after;
        let end = slot.find(['|', '?']).unwrap_or(slot.len());
        let (name, forms) = slot.split_at(end);
        let (name, capital) = match name.strip_prefix('^') {
            Some(name) => (name, true),
            None => (name, false),
        };
        let Some(i) = args.iter().position(|(n, _)| n == name) else {
            let _ = write!(out, "{{{slot}}}");
            continue;
        };
        let arg = &args[i].1;
        if let Some(forms) = forms.strip_prefix('|') {
            let forms: Vec<&str> = forms.split('|').collect();
            let n = match arg {
                Arg::Num(n) => n.value,
                _ => 0.0,
            };
            out.push_str(forms[lang.plural(n).min(forms.len() - 1)]);
        } else if let Some(forms) = forms.strip_prefix('?') {
            out.push_str(gendered(forms, arg));
        } else {
            let shown = ready[i].get_or_insert_with(|| match arg {
                Arg::Phrase(phrase) => phrase.show(depth + 1),
                Arg::Num(n) => n.to_string(),
                Arg::Date(date) => date.to_string(),
            });
            let mut letters = shown.chars();
            match letters.next().filter(|_| capital) {
                Some(first) => out.extend(first.to_uppercase().chain(letters)),
                None => out.push_str(shown),
            }
        }
    }
    out.push_str(rest);
    out
}

/// `m=vendu|f=vendue`: форма по роду названия, без него — первая.
fn gendered<'a>(forms: &'a str, arg: &Arg) -> &'a str {
    let gender = match arg {
        Arg::Phrase(p) if p.kind != Kind::Raw => {
            let args = p.args.as_deref().unwrap_or_default();
            mark(&catalog::find(&p.text, current()).0, args)
        }
        _ => None,
    };
    let forms = || forms.split('|').filter_map(|f| f.split_once('='));
    let same = forms().find(|(g, _)| Some(*g) == gender);
    same.or_else(|| forms().next()).map_or("", |(_, form)| form)
}

// --- запись одной строкой ---

const MAGIC: char = '\u{1}';

fn put(out: &mut String, text: &str) {
    let _ = write!(out, "{}:{text}", text.len());
}

fn take<'a>(rest: &mut &'a str) -> Option<&'a str> {
    let (len, tail) = rest.split_once(':')?;
    let len = len.parse().ok()?;
    let (text, tail) = tail.split_at_checked(len)?;
    *rest = tail;
    Some(text)
}

impl Phrase {
    fn encode(&self) -> Cow<'_, str> {
        let plain = self.kind == Kind::Raw;
        if plain && !self.text.starts_with(MAGIC) {
            return Cow::Borrowed(&self.text);
        }
        let mut out = String::from(MAGIC);
        out.push(match self.kind {
            Kind::Raw => 'r',
            Kind::Key => 'k',
            Kind::Proper => 'p',
        });
        put(&mut out, &self.text);
        for (name, arg) in self.args.as_deref().unwrap_or_default() {
            put(&mut out, name);
            match arg {
                Arg::Phrase(p) => {
                    out.push('t');
                    put(&mut out, &p.encode());
                }
                Arg::Num(n) => {
                    out.push('n');
                    put(&mut out, &format!("{} {} {}", n.value, n.digits, n.flags));
                }
                Arg::Date(day) => {
                    out.push('d');
                    put(&mut out, &day.0.to_string());
                }
            }
        }
        Cow::Owned(out)
    }

    /// Непонятная запись показывается как есть, без паники: она могла прийти по сети.
    fn decode(text: String, depth: usize) -> Self {
        Self::read(&text, depth).unwrap_or_else(|| Self::raw(text))
    }

    fn read(text: &str, depth: usize) -> Option<Self> {
        let mut rest = text.strip_prefix(MAGIC).filter(|_| depth <= MAX_DEPTH)?;
        let kind = match rest.chars().next()? {
            'r' => Kind::Raw,
            'k' => Kind::Key,
            'p' => Kind::Proper,
            _ => return None,
        };
        rest = &rest[1..];
        let text = take(&mut rest)?.to_owned().into();
        let mut args = Vec::new();
        while !rest.is_empty() {
            let name = take(&mut rest)?.to_owned().into();
            let tag = rest.chars().next().filter(char::is_ascii)?;
            rest = &rest[1..];
            let value = take(&mut rest)?;
            let arg = match tag {
                't' => Arg::Phrase(Self::decode(value.into(), depth + 1)),
                'n' => {
                    let mut parts = value.split(' ');
                    let value = parts.next()?.parse().ok()?;
                    let digits = parts.next()?.parse().ok().filter(|&d| d < 16)?;
                    let flags = parts.next()?.parse().ok()?;
                    Arg::Num(Num {
                        value,
                        digits,
                        flags,
                    })
                }
                'd' => Arg::Date(Date(value.parse().ok()?)),
                _ => return None,
            };
            args.push((name, arg));
        }
        Some(Self {
            kind,
            text,
            args: (!args.is_empty()).then(|| args.into()),
        })
    }
}

impl Serialize for Phrase {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.encode())
    }
}

impl<'de> Deserialize<'de> for Phrase {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer).map(|text| Self::decode(text, 0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{money, phrase, scoped, tr};

    #[test]
    fn forms_and_order() {
        let days = |n: u32| tr!("Осталось {n} {n|день|дня|дней}", n);
        assert_eq!(days(1), "Осталось 1 день");
        assert_eq!(days(3), "Осталось 3 дня");
        assert_eq!(days(11), "Осталось 11 дней");
        assert_eq!(tr!("Дом «{name}»", name = "{n}"), "Дом «{n}»");
        assert_eq!(
            tr!("{^what}: {sum}", what = "ремонт", sum = money(5.0)),
            "Ремонт: $5"
        );
        assert_eq!(tr!("Открыть##дверь"), "Открыть");
    }

    #[test]
    fn number_at_the_end_is_not_a_gender() {
        crate::load(
            Lang::PtBr,
            "msgid \"Продано: {n}\"\nmsgstr \"Vendidos: {n}\"\n\nmsgid \"Телевизор\"\nmsgstr \"TV LED Grande{f}\"\n",
        );
        scoped(Lang::PtBr, || {
            assert_eq!(tr!("Продано: {n}", n = 3), "Vendidos: 3");
            assert_eq!(Key("Телевизор").to_string(), "TV LED Grande");
            assert_eq!(Key("Телевизор").to_lowercase(), "TV LED grande");
            assert_eq!(lower("T-shirt Bio"), "T-shirt bio");
        });
    }

    #[test]
    fn genders_come_from_the_translated_name() {
        crate::load(
            Lang::Fr,
            "msgid \"Ферма\"\nmsgstr \"Ferme{f}\"\n\nmsgid \"{x} построена\"\nmsgstr \"{x} {x?m=construit|f=construite}\"\n",
        );
        let phrase = phrase!("{x} построена", x = Key("Ферма"));
        assert_eq!(scoped(Lang::Fr, || phrase.to_string()), "Ferme construite");
        assert_eq!(phrase.to_string(), "Ферма построена");
    }

    #[test]
    fn written_as_one_string() {
        let phrases = [
            Phrase::raw("Готовая фраза старой партии"),
            Phrase::raw("\u{1}k3:abc"),
            Key("Ферма").into(),
            phrase!(
                "{who}: {sum} до {day}, {n}",
                who = Phrase::proper("Берёзовск"),
                sum = money(-7.25),
                day = Date(5),
                n = phrase!("x{a}", a = "я:1"),
            ),
        ];
        for phrase in phrases {
            assert_eq!(Phrase::decode(phrase.encode().into_owned(), 0), phrase);
        }
        for broken in ["\u{1}", "\u{1}k9:я", "\u{1}k1:a1:bя", "\u{1}k1:a1:bn3:1 2"] {
            assert_eq!(Phrase::decode(broken.into(), 0), Phrase::raw(broken));
        }
    }

    #[test]
    fn deep_nesting_is_cut() {
        let mut phrase = phrase!("Ферма");
        for _ in 0..100 {
            phrase = phrase!("({a})", a = phrase);
        }
        assert!(phrase.to_string().len() < 100);
        let mut bomb = phrase!("");
        for _ in 0..7 {
            bomb = phrase!(
                "я{a}{a}{a}{a}{a}{a}{a}{a}{a}{a}{a}{a}{a}{a}{a}{a}",
                a = bomb
            );
        }
        assert!(bomb.to_string().len() < 20_000);
        let _ = Phrase::decode(phrase.encode().into_owned(), 0).to_string();
    }
}
