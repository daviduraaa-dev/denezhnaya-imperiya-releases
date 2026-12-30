//! Язык загрузчика: тот же, что выбран в настройках игры.

use crate::sys::system_language;
use di_lang::Lang;
use std::{fs, path::Path};

/// Только строки загрузчика: их отбирает `build.rs`.
const TEXTS: [(Lang, &str); 4] = [
    (Lang::En, include_str!(concat!(env!("OUT_DIR"), "/en.po"))),
    (Lang::Fr, include_str!(concat!(env!("OUT_DIR"), "/fr.po"))),
    (
        Lang::PtBr,
        include_str!(concat!(env!("OUT_DIR"), "/pt-BR.po")),
    ),
    (Lang::Es, include_str!(concat!(env!("OUT_DIR"), "/es.po"))),
];

/// Включить язык игры, которая лежит в `dir`; игры ещё нет — язык Windows.
pub fn choose(dir: &Path) {
    for (lang, source) in TEXTS {
        di_lang::load(lang, source);
    }
    let other = fs::read_to_string(dir.join("saves.txt")).unwrap_or_default();
    let other = other.trim_start_matches('\u{feff}').trim();
    let saves = dir.join(if other.is_empty() { "saves" } else { other });
    let settings = fs::read_to_string(saves.join("display.json")).ok();
    di_lang::select(settings.map_or_else(system_language, |text| saved(&text)));
}

/// Язык из настроек игры. До перевода его там не было: игра шла только по-русски.
fn saved(settings: &str) -> Lang {
    let value = settings.split_once("\"language\"").and_then(|(_, rest)| {
        let value = rest.trim_start().strip_prefix(':')?.trim_start();
        value.strip_prefix('"')?.split('"').next()
    });
    value.and_then(Lang::from_code).unwrap_or(Lang::Ru)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_of_the_game_settings_is_found() {
        assert_eq!(
            saved("{\n  \"vsync\": true,\n  \"language\": \"pt-BR\"\n}"),
            Lang::PtBr
        );
        assert_eq!(saved("{\"vsync\": true}"), Lang::Ru);
        assert_eq!(saved("{\"language\": 5}"), Lang::Ru);
    }
}
