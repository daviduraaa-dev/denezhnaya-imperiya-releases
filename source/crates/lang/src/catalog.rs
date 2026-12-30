//! Файлы переводов: строки `msgid`/`msgstr` формата PO, по файлу на язык.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::OnceLock;

use crate::Lang;

/// Строка файла перевода.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    /// Пояснения переводчику.
    pub notes: Vec<String>,
    pub key: String,
    pub text: String,
}

/// Прочитать файл перевода. Ошибка — номер строки и что в ней не так.
pub fn parse(source: &str) -> Result<Vec<Entry>, String> {
    let mut out: Vec<Entry> = Vec::new();
    let mut entry = Entry::default();
    // куда продолжается текст: ключ или перевод
    let mut in_text = false;
    let mut open = false;
    for (i, line) in source.lines().enumerate() {
        let line = line.trim();
        let wrong = |what: &str| format!("строка {}: {what}", i + 1);
        if line.is_empty() {
            if open {
                out.push(std::mem::take(&mut entry));
                (open, in_text) = (false, false);
            }
            // пояснение к файлу целиком, а не к первой строке
            entry.notes.clear();
        } else if let Some(note) = line.strip_prefix('#') {
            entry.notes.push(note.trim_start_matches('.').trim().into());
        } else if let Some(rest) = line.strip_prefix("msgid ") {
            if open {
                return Err(wrong("между строками перевода нужна пустая строка"));
            }
            entry.key = unquote(rest).ok_or_else(|| wrong("кавычки"))?;
            open = true;
        } else if let Some(rest) = line.strip_prefix("msgstr ") {
            if !open || in_text {
                return Err(wrong("msgstr без msgid"));
            }
            entry.text = unquote(rest).ok_or_else(|| wrong("кавычки"))?;
            in_text = true;
        } else if line.starts_with('"') && open {
            let more = unquote(line).ok_or_else(|| wrong("кавычки"))?;
            if in_text {
                entry.text += &more;
            } else {
                entry.key += &more;
            }
        } else {
            return Err(wrong("непонятная строка"));
        }
    }
    if open {
        out.push(entry);
    }
    Ok(out)
}

fn unquote(text: &str) -> Option<String> {
    let inner = text.trim().strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        out.push(match c {
            '"' => return None,
            '\\' => match chars.next()? {
                'n' => '\n',
                c @ ('"' | '\\') => c,
                _ => return None,
            },
            c => c,
        });
    }
    Some(out)
}

type Catalog = HashMap<String, String>;

static CATALOGS: [OnceLock<Catalog>; 6] = [const { OnceLock::new() }; 6];

/// Подключить перевод. Повторный вызов ничего не меняет; испорченный файл оставляет русский текст.
pub fn load(lang: Lang, source: &str) {
    CATALOGS[lang as usize].get_or_init(|| {
        let list = parse(source).unwrap_or_default();
        let done = list.into_iter().filter(|e| !e.text.is_empty());
        done.map(|e| (e.key, e.text)).collect()
    });
}

/// Перевод строки, если он есть.
pub fn translation(lang: Lang, key: &str) -> Option<&'static str> {
    CATALOGS[lang as usize].get()?.get(key).map(String::as_str)
}

/// Все строки языка: ключ и перевод.
pub fn translations(lang: Lang) -> impl Iterator<Item = (&'static str, &'static str)> {
    let list = CATALOGS[lang as usize].get().into_iter().flatten();
    list.map(|(key, text)| (key.as_str(), text.as_str()))
}

/// Ключ без пояснения после `##`: оно различает одинаковые русские строки.
pub(crate) fn visible(key: &str) -> &str {
    key.split_once("##").map_or(key, |(text, _)| text)
}

/// Текст строки и язык, на котором он написан.
pub(crate) fn find(key: &str, lang: Lang) -> (Cow<'_, str>, Lang) {
    match lang {
        Lang::Ru => (visible(key).into(), Lang::Ru),
        Lang::Long => (long(visible(key)).into(), Lang::Ru),
        _ => match translation(lang, key) {
            Some(text) => (text.into(), lang),
            None => (visible(key).into(), Lang::Ru),
        },
    }
}

pub(crate) fn proper(name: &str) -> String {
    let lang = crate::current();
    match lang {
        Lang::Ru => visible(name).into(),
        _ => translation(lang, name).map_or_else(|| latin(visible(name)), Into::into),
    }
}

/// Имя латиницей.
pub fn latin(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut before = ' ';
    for c in name.chars() {
        let lower = c.to_lowercase().next().unwrap_or(c);
        let start = !before.is_alphabetic();
        let vowel = "аеёиоуыэюяъь".contains(before.to_lowercase().next().unwrap_or(before));
        let letters = match lower {
            'а' => "a",
            'б' => "b",
            'в' => "v",
            'г' => "g",
            'д' => "d",
            'е' if start || vowel => "ye",
            'е' | 'э' => "e",
            'ё' if start || vowel => "yo",
            'ё' => "e",
            'ж' => "zh",
            'з' => "z",
            'и' => "i",
            'й' | 'ы' => "y",
            'к' => "k",
            'л' => "l",
            'м' => "m",
            'н' => "n",
            'о' => "o",
            'п' => "p",
            'р' => "r",
            'с' => "s",
            'т' => "t",
            'у' => "u",
            'ф' => "f",
            'х' => "kh",
            'ц' => "ts",
            'ч' => "ch",
            'ш' => "sh",
            'щ' => "shch",
            'ъ' | 'ь' => "",
            'ю' => "yu",
            'я' => "ya",
            _ => {
                out.push(c);
                before = c;
                continue;
            }
        };
        let mut letters = letters.chars();
        if let Some(first) = letters.next() {
            if c.is_uppercase() {
                out.extend(first.to_uppercase());
            } else {
                out.push(first);
            }
            out.extend(letters);
        }
        before = c;
    }
    out
}

/// Строка для проверки окон: латиницей и на треть длиннее. Подстановки остаются на месте.
fn long(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    let mut letters = 0;
    while !rest.is_empty() {
        let (words, slot) = rest.split_at(rest.find('{').unwrap_or(rest.len()));
        out += &latin(words);
        letters += words.chars().filter(|c| c.is_alphabetic()).count();
        let end = slot.find('}').map_or(slot.len(), |i| i + 1);
        out += &slot[..end]
            .split('|')
            .enumerate()
            .map(|(i, form)| if i == 0 { form.into() } else { latin(form) })
            .collect::<Vec<_>>()
            .join("|");
        rest = &slot[end..];
    }
    // латиница сама длиннее кириллицы: добираем до 4/3 исходной длины
    let shown = text.chars().count() + letters.div_ceil(3);
    let now = out.chars().count();
    let tail: String = " éçãñ"
        .chars()
        .cycle()
        .take(shown.saturating_sub(now))
        .collect();
    out + tail.trim_end()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Lang, scoped, tr};

    #[test]
    fn reads_po() {
        let source =
            "#. Кнопка\nmsgid \"Да\"\nmsgstr \"Yes\"\n\n\nmsgid \"а\\n\"\n\"б\"\nmsgstr \"\"\n";
        let list = parse(source).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].notes, ["Кнопка"]);
        assert_eq!((&*list[1].key, &*list[1].text), ("а\nб", ""));
        assert!(parse("msgid \"а\"\nmsgstr \"b\"\nmsgid \"в\"\n").is_err());
    }

    #[test]
    fn missing_translation_is_russian() {
        load(Lang::En, "msgid \"Да\"\nmsgstr \"Yes\"\n");
        scoped(Lang::En, || {
            assert_eq!(tr!("Да"), "Yes");
            assert_eq!(tr!("{n} {n|день|дня|дней}##срок", n = 5), "5 дней");
        });
    }

    #[test]
    fn long_language_is_latin_and_longer() {
        let shown = scoped(Lang::Long, || tr!("Осталось {n} {n|день|дня|дней}", n = 2));
        assert!(!shown.chars().any(|c| ('а'..='я').contains(&c)), "{shown}");
        assert!(shown.starts_with("Ostalos 2 dnya"), "{shown}");
        assert_eq!(
            latin("Берёзовск, Ельня, Щёлково"),
            "Berezovsk, Yelnya, Shchelkovo"
        );
    }
}
