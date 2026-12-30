//! Инструмент переводчика: собирает русские строки из кода в файлы `po` и проверяет переводы.
//!
//! `cargo run -p di_lang -- update` — обновить файлы после правки русских текстов.
//! `cargo run -p di_lang -- check en` — проверить язык, `--strict` требует полного перевода.

use std::collections::{BTreeSet, HashMap};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use di_lang::{Entry, Lang, parse};

/// Весь файл — таблица игровых названий: каждая его русская строка — ключ.
const TABLE: &str = "//! Перевод: все строки этого файла — ключи.";
/// Русские строки этого файла или следующего объявления игрок не видит.
const SKIP: &str = "без перевода";
/// Список новшеств: строка файла и есть ключ.
const NEWS: &str = "docs/Что нового.txt";
/// Каталог моделей: названия видов зданий, части через точку.
const MODELS: &str = "assets/models/catalog.json";

fn main() -> ExitCode {
    let root = root();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args[..] {
        ["update"] => update(&root),
        ["check", code] => check(&root, code, false),
        ["check", code, "--strict"] | ["check", "--strict", code] => check(&root, code, true),
        _ => Err("команды: update; check <en|fr|pt-BR|es> [--strict]".into()),
    };
    match result {
        Ok(text) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Err(text) => {
            println!("{text}");
            ExitCode::FAILURE
        }
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn po(root: &Path, code: &str) -> PathBuf {
    root.join(format!("crates/lang/po/{code}.po"))
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn entries(root: &Path, code: &str) -> Result<Vec<Entry>, String> {
    parse(&read(&po(root, code))?).map_err(|e| format!("{code}.po, {e}"))
}

// --- строки в коде ---

/// Строка для перевода и файлы, где она стоит.
struct Found {
    key: String,
    files: BTreeSet<String>,
}

/// Русские строки кода: ключи по порядку и строки, которые попадут на экран мимо перевода.
fn scan(root: &Path) -> Result<(Vec<Found>, Vec<String>), String> {
    let mut paths = Vec::new();
    for part in ["core/src", "game/src", "loader/src"] {
        walk(&root.join("crates").join(part), &mut paths)?;
    }
    paths.sort();
    let mut found: Vec<Found> = Vec::new();
    let mut places: HashMap<String, usize> = HashMap::new();
    let mut add = |key: String, file: &str| {
        let i = *places.entry(key.clone()).or_insert_with(|| {
            found.push(Found {
                key,
                files: BTreeSet::new(),
            });
            found.len() - 1
        });
        found[i].files.insert(file.into());
    };
    let mut astray = Vec::new();
    for path in paths {
        let name = path.strip_prefix(root).unwrap_or(&path);
        let name = name.to_string_lossy().replace('\\', "/");
        if name.ends_with("tests.rs") || name.contains("demo") {
            continue;
        }
        let (keys, loose) = file_strings(&read(&path)?);
        for key in keys {
            add(key, &name);
        }
        astray.extend(loose.into_iter().map(|(n, s)| format!("{name}:{n}: {s}")));
    }
    for line in read(&root.join(NEWS))?.lines().map(str::trim) {
        if cyrillic(line) {
            add(line.into(), NEWS);
        }
    }
    for line in read(&root.join(MODELS))?.lines() {
        let name = line
            .split_once("\"name\":\"")
            .and_then(|(_, l)| l.split_once('"'));
        for part in name.into_iter().flat_map(|(name, _)| name.split(" · ")) {
            // «вариант 3», «вид 3» собирает игра: panel::style_name
            if cyrillic(part) && !part.starts_with("вариант ") && !part.starts_with("вид ")
            {
                add(part.into(), MODELS);
            }
        }
    }
    Ok((found, astray))
}

fn walk(folder: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let list = std::fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    for item in list.flatten() {
        let path = item.path();
        if path.is_dir() {
            walk(&path, out)?;
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
    Ok(())
}

fn cyrillic(text: &str) -> bool {
    text.chars().any(|c| ('\u{400}'..='\u{4ff}').contains(&c))
}

/// Ключи файла и русские строки мимо перевода с номерами строк.
fn file_strings(source: &str) -> (Vec<String>, Vec<(usize, String)>) {
    let (mut keys, mut loose) = (Vec::new(), Vec::new());
    let table = source.contains(TABLE);
    // пометка без отступа в самом верху снимает проверку со всего файла
    if source
        .lines()
        .take_while(|l| l.starts_with("//!"))
        .any(|l| l.to_lowercase().contains(SKIP))
    {
        return (keys, loose);
    }
    // номер последней строки с пометкой «без перевода» — до конца объявления под ней
    let skipped = skipped(source);
    for (at, text) in literals(source) {
        let before = source[..at].trim_end();
        let line = source[..at].matches('\n').count() + 1;
        // номер и кавычки в каждом языке свои
        if !cyrillic(&text) && !text.contains(['№', '«']) {
            continue;
        }
        let call = ["phrase!(", "tr!(", "Key(", "proper("];
        let path = before.ends_with("include_str!(");
        if !path && call.iter().any(|c| before.ends_with(c)) {
            keys.push(text);
        } else if path || skipped.iter().any(|r| r.contains(&line)) || service(before) {
        } else if table {
            keys.push(text);
        } else {
            loose.push((line, text));
        }
    }
    (keys, loose)
}

/// Строки кода под пометкой «без перевода»: до пустой строки или до конца объявления.
fn skipped(source: &str) -> Vec<std::ops::RangeInclusive<usize>> {
    let lines: Vec<&str> = source.lines().collect();
    let marks = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.trim_start().starts_with("//") && l.to_lowercase().contains(SKIP));
    marks
        .map(|(i, mark)| {
            let depth = mark.len() - mark.trim_start().len();
            let end = lines[i + 1..].iter().position(|l| {
                let same = l.len() - l.trim_start().len() <= depth;
                l.trim().is_empty() || same && l.trim_end().ends_with([';', '}', ','])
            });
            i + 1..=end.map_or(lines.len(), |n| i + n + 2)
        })
        .collect()
}

/// Сообщение для журнала разработчика или паники.
fn service(before: &str) -> bool {
    [
        "println!(",
        "eprintln!(",
        "print!(",
        "info!(",
        "warn!(",
        "error!(",
        "debug!(",
        "panic!(",
        "unreachable!(",
        "todo!(",
        "expect(",
        "report(",
        "report(&format!(",
        "reason =",
    ]
    .iter()
    .any(|call| before.ends_with(call))
}

/// Строковые литералы файла без тестов: место открывающей кавычки и сам текст.
fn literals(source: &str) -> Vec<(usize, String)> {
    // тесты внизу файла; `mod tests;` вверху — только объявление, код под ним игровой
    let end = source
        .match_indices("\n#[cfg(test)]\nmod ")
        .find(|(at, _)| {
            let line = source[at + 1..].lines().nth(1);
            line.is_some_and(|l| l.trim_end().ends_with('{'))
        })
        .map_or(source.len(), |(at, _)| at);
    let bytes = &source.as_bytes()[..end];
    let mut out = Vec::new();
    let mut i = 0;
    let find = |from: usize, what: &str| source[from..end].find(what).map_or(end, |n| from + n);
    while i < end {
        let rest = &source[i..end];
        match bytes[i] {
            b'/' if rest.starts_with("//") => i = find(i, "\n"),
            b'/' if rest.starts_with("/*") => i = find(i, "*/") + 2,
            b'"' => {
                let from = i + 1;
                i = from;
                while i < end && bytes[i] != b'"' {
                    i += 1 + usize::from(bytes[i] == b'\\');
                }
                out.push((from - 1, unescape(&source[from..i])));
                i += 1;
            }
            b'r' if rest.starts_with("r\"") || rest.starts_with("r#\"") => {
                let hash = if rest.starts_with("r#") { "\"#" } else { "\"" };
                let from = i + 1 + hash.len();
                i = find(from, hash);
                out.push((from - 1, source[from..i].into()));
                i += hash.len();
            }
            // символ в кавычках, но не время жизни
            b'\'' => {
                let mut chars = rest[1..].chars();
                let first = chars.next().unwrap_or(' ');
                if first == '\\' {
                    i = find(i + 3, "'") + 1;
                } else if chars.next() == Some('\'') {
                    i += first.len_utf8() + 2;
                } else {
                    i += 1;
                }
            }
            _ => i += rest.chars().next().map_or(1, char::len_utf8),
        }
    }
    out
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            // перенос литерала на следующую строку
            Some('\n' | '\r') => while chars.next_if(|c| c.is_whitespace()).is_some() {},
            Some(c) => out.push(c),
            None => {}
        }
    }
    out
}

// --- файлы po ---

fn quote(text: &str) -> String {
    let text = text.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{}\"", text.replace('\n', "\\n"))
}

/// Пояснения строки без ссылок на файлы: ссылки пишутся заново.
fn notes(entry: &Entry) -> impl Iterator<Item = &String> {
    entry.notes.iter().filter(|n| !n.starts_with(':'))
}

fn render(code: &str, found: &[Found], source: &[Entry], done: &HashMap<&str, &str>) -> String {
    let notes: HashMap<&str, Vec<&String>> = source
        .iter()
        .map(|e| (e.key.as_str(), notes(e).collect()))
        .collect();
    let mut out = if code == "ru" {
        "# Русский исходный список. Пояснения «#.» пишутся здесь руками, остальное собирает\n\
         # команда cargo run -p di_lang -- update. Переводить этот файл не нужно.\n"
            .to_owned()
    } else {
        format!(
            "# Перевод {code}. Заполняйте только msgstr. Правила — docs/Перевод.md.\n\
             # Проверка: cargo run -p di_lang -- check {code}\n"
        )
    };
    for f in found {
        out.push('\n');
        for note in notes.get(f.key.as_str()).into_iter().flatten() {
            let _ = writeln!(out, "#. {note}");
        }
        let files: Vec<&str> = f.files.iter().map(String::as_str).collect();
        let _ = writeln!(out, "#: {}", files.join(" | "));
        let _ = writeln!(out, "msgid {}", quote(&f.key));
        let text = done.get(f.key.as_str()).copied().unwrap_or_default();
        let _ = writeln!(out, "msgstr {}", quote(text));
    }
    out
}

fn update(root: &Path) -> Result<String, String> {
    let (found, _) = scan(root)?;
    let source = entries(root, "ru")?;
    let mut lost = 0;
    for lang in Lang::ALL {
        let code = lang.code();
        let old = entries(root, code)?;
        let done: HashMap<&str, &str> = old.iter().map(|e| (&*e.key, &*e.text)).collect();
        lost += old
            .iter()
            .filter(|e| !e.text.is_empty() && !found.iter().any(|f| f.key == e.key))
            .inspect(|e| println!("{code}: строки больше нет в коде: {} = {}", e.key, e.text))
            .count();
        let text = render(code, &found, &source, &done);
        std::fs::write(po(root, code), text).map_err(|e| e.to_string())?;
    }
    Ok(format!("строк: {}, убрано переводов: {lost}", found.len()))
}

// --- проверка перевода ---

/// Подстановка `{…}`: имя и формы после `|` или `?`.
#[derive(Debug, PartialEq)]
struct Slot<'a> {
    name: &'a str,
    /// `|` — число, `?` — род, пробел — само значение.
    kind: char,
    forms: Vec<&'a str>,
}

/// Подстановки текста и текст без них. `None` — скобки не сходятся.
fn slots(text: &str) -> Option<(Vec<Slot<'_>>, String)> {
    let (mut out, mut plain, mut rest) = (Vec::new(), String::new(), text);
    while let Some(at) = rest.find(['{', '}']) {
        plain += &rest[..at];
        let (slot, after) = rest[at..].strip_prefix('{')?.split_once('}')?;
        let cut = slot.find(['|', '?']).unwrap_or(slot.len());
        let kind = slot[cut..].chars().next().unwrap_or(' ');
        let forms = slot[cut..].get(1..).unwrap_or_default();
        out.push(Slot {
            name: slot[..cut].trim_start_matches('^'),
            kind,
            forms: forms.split('|').filter(|_| kind != ' ').collect(),
        });
        rest = after;
    }
    plain += rest;
    Some((out, plain))
}

const GENDERS: [&str; 6] = ["m", "f", "n", "p", "mp", "fp"];

/// Что не так с переводом строки.
fn faults(lang: Lang, entry: &Entry, limit: Option<usize>) -> Vec<String> {
    let mut out = Vec::new();
    let key = entry.key.split("##").next().unwrap_or_default();
    let mut text = entry.text.as_str();
    let named = |name: &str| slots(key).is_some_and(|(s, _)| s.iter().any(|s| s.name == name));
    for gender in GENDERS.into_iter().filter(|g| !named(g)) {
        if let Some(name) = text.strip_suffix(&format!("{{{gender}}}")) {
            text = name;
            break;
        }
    }
    let Some((wanted, _)) = slots(key) else {
        return vec!["в русской строке не сходятся скобки".into()];
    };
    let Some((given, plain)) = slots(text) else {
        return vec!["не сходятся скобки { }".into()];
    };
    for slot in &given {
        if !wanted.iter().any(|w| w.name == slot.name) {
            out.push(format!("лишняя подстановка {{{}}}", slot.name));
        }
        if slot.kind == '|' && slot.forms.len() != lang.plural_forms() {
            let need = lang.plural_forms();
            out.push(format!("у {{{}|…}} нужно форм: {need}", slot.name));
        }
        let known = |f: &&str| f.split_once('=').is_some_and(|(g, _)| GENDERS.contains(&g));
        if slot.kind == '?' && !slot.forms.iter().all(known) {
            out.push(format!("род в {{{}?…}} пишется m=…|f=…", slot.name));
        }
    }
    for slot in wanted.iter().filter(|w| w.kind == ' ') {
        if !given.iter().any(|g| g.name == slot.name && g.kind == ' ') {
            out.push(format!("нет подстановки {{{}}}", slot.name));
        }
    }
    if cyrillic(text) {
        out.push("осталась кириллица".into());
    }
    if text.contains('\u{202f}') {
        out.push("узкого пробела U+202F нет в шрифте игры, нужен U+00A0".into());
    }
    if key.matches('\n').count() != text.matches('\n').count() {
        out.push("другое число переносов строки".into());
    }
    let edges = |t: &str| (t.starts_with(' '), t.ends_with(' '));
    if edges(key) != edges(text) {
        out.push("пробел в начале или в конце не как в русской строке".into());
    }
    let long = plain.chars().count();
    if let Some(max) = limit.filter(|&max| long > max) {
        out.push(format!("длина {long}, помещается {max}"));
    }
    out
}

/// Предел длины из пояснения `[max 14]`.
fn limit(entry: &Entry) -> Option<usize> {
    entry.notes.iter().find_map(|n| {
        let (number, _) = n.split_once("[max ")?.1.split_once(']')?;
        number.trim().parse().ok()
    })
}

struct Report {
    total: usize,
    missing: Vec<String>,
    extra: Vec<String>,
    faults: Vec<String>,
}

fn examine(root: &Path, lang: Lang) -> Result<Report, String> {
    let code = lang.code();
    let (found, _) = scan(root)?;
    let list = entries(root, code)?;
    let source = entries(root, "ru")?;
    let limits: HashMap<&str, usize> = source
        .iter()
        .filter_map(|e| Some((e.key.as_str(), limit(e)?)))
        .collect();
    let mut seen: HashMap<&str, &Entry> = HashMap::new();
    let mut report = Report {
        total: found.len(),
        missing: Vec::new(),
        extra: Vec::new(),
        faults: Vec::new(),
    };
    for entry in &list {
        if seen.insert(&entry.key, entry).is_some() {
            report
                .faults
                .push(format!("{}: ключ повторяется", quote(&entry.key)));
        }
        if !found.iter().any(|f| f.key == entry.key) {
            report.extra.push(quote(&entry.key));
        }
        if !entry.text.is_empty() {
            for fault in faults(lang, entry, limits.get(&*entry.key).copied()) {
                let (key, text) = (quote(&entry.key), quote(&entry.text));
                report
                    .faults
                    .push(format!("{fault}\n    {key}\n    {text}"));
            }
        }
    }
    for f in &found {
        if seen.get(&*f.key).is_none_or(|e| e.text.is_empty()) {
            report.missing.push(quote(&f.key));
        }
    }
    Ok(report)
}

fn check(root: &Path, code: &str, strict: bool) -> Result<String, String> {
    let lang = Lang::from_code(code)
        .filter(|l| Lang::ALL.contains(l) && *l != Lang::Ru)
        .ok_or("языки: en, fr, pt-BR, es")?;
    let report = examine(root, lang)?;
    let mut out = String::new();
    for (title, list) in [
        ("Не переведено", &report.missing),
        ("Лишние ключи (в коде их нет)", &report.extra),
        ("Ошибки", &report.faults),
    ] {
        let _ = writeln!(out, "{title}: {}", list.len());
        for line in list.iter().take(40) {
            let _ = writeln!(out, "  {line}");
        }
        if list.len() > 40 {
            let _ = writeln!(out, "  … и ещё {}", list.len() - 40);
        }
    }
    let done = report.total - report.missing.len();
    let _ = write!(out, "{code}: переведено {done} из {}", report.total);
    let bad = !report.extra.is_empty() || !report.faults.is_empty();
    if bad || strict && !report.missing.is_empty() {
        return Err(out);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn literals_are_read_from_code() {
        let source = "// \"нет\"; ниже игровой код\n#[cfg(test)]\nmod tests;\nlet a = tr!(\n    \"Да \\\"{x}\\\"\"); let b = 'ж'; let c: &'static str = \"мимо\";\n\
            // без перевода: журнал\nconst D: &str = \"служебное\";\nconst E: &str = \"снова мимо\";\n\
            warn!(\"журнал\");\n#[cfg(test)]\nmod tests {\n\"тест\" }";
        let (keys, loose) = file_strings(source);
        assert_eq!(keys, ["Да \"{x}\""]);
        let loose: Vec<_> = loose.iter().map(|(n, s)| (*n, s.as_str())).collect();
        assert_eq!(loose, [(5, "мимо"), (8, "снова мимо")]);
        assert_eq!(unescape("а\\\n   б\\nв"), "аб\nв");
    }

    #[test]
    fn faults_are_found() {
        let faults = |key: &str, text: &str| {
            let entry = Entry {
                key: key.into(),
                text: text.into(),
                ..Default::default()
            };
            faults(Lang::Fr, &entry, Some(20)).len()
        };
        let key = "{shop}: {n} {n|день|дня|дней}";
        assert_eq!(faults(key, "{n} {n|jour|jours}, {^shop}"), 0);
        assert_eq!(faults(key, "{n} {n|jour|jours|jours}, {shop}"), 1);
        assert_eq!(faults(key, "{n} jours, {magasin}"), 2);
        assert_eq!(faults(key, "{n} jours, {shop"), 1);
        assert_eq!(faults("Ферма", "Ferme{f}"), 0);
        assert_eq!(faults("Ферма ##вид", "Fermа"), 2);
        assert_eq!(faults("Да", "Oui, mais c'est trop long"), 1);
        assert_eq!(faults("{x} продан", "{x} {x?m=vendu|f=vendue}"), 0);
        assert_eq!(faults("{x} продан", "{x} {x?vendu|vendue}"), 1);
    }

    /// Файлы собраны заново после правки текстов, а переводы не ломают строк.
    /// Непереведённые строки не ошибка: полноту требует `check --strict`.
    /// Нет перевода — новая русская строка: переведите её во всех файлах языков.
    #[test]
    fn translations_are_complete() {
        for lang in Lang::ALL.into_iter().filter(|l| *l != Lang::Ru) {
            if let Err(report) = check(&root(), lang.code(), true) {
                panic!("{report}");
            }
        }
    }

    #[test]
    fn files_follow_the_code() {
        let root = root();
        let found: Vec<String> = scan(&root).unwrap().0.into_iter().map(|f| f.key).collect();
        for lang in Lang::ALL {
            let code = lang.code();
            let list = entries(&root, code).unwrap();
            let keys: Vec<String> = list.into_iter().map(|e| e.key).collect();
            assert!(
                keys == found,
                "{code}.po отстал от кода: cargo run -p di_lang -- update"
            );
            if lang != Lang::Ru {
                assert_eq!(examine(&root, lang).unwrap().faults, [""; 0], "{code}");
            }
        }
    }

    #[test]
    fn russian_strings_go_through_the_layer() {
        let astray = scan(&root()).unwrap().1;
        assert!(
            astray.is_empty(),
            "русские строки мимо перевода (tr!, phrase!, Key) — или пометьте «{SKIP}»:\n{}",
            astray.join("\n")
        );
    }
}
