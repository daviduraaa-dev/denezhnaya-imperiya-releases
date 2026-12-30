//! Чат сетевой партии. Живёт только в памяти, пока партия открыта. Имя автора ставит хозяин.
//!
//! Очередей нет: каждый пишущий поток сам забирает строки новее показанных, как точки персонажей.
//! Поэтому вошедший снова получает недавнюю историю тем же путём.

use di_lang::{Phrase, phrase};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde::{Deserialize, Serialize};

use super::hidden;
use crate::{CompanyId, command::Token};

/// Самое длинное сообщение, знаков.
pub const CHAT_TEXT: usize = 200;
/// Столько последних строк помнят хозяин и друзья.
pub const CHAT_LINES: usize = 50;
/// Сообщений в секунду от одного игрока и запас на рывок.
const RATE: f64 = 0.5;
const BURST: f64 = 5.0;
/// То же для строк о входе и выходе: частые переподключения не вытесняют переписку.
const VISITS: (f64, f64) = (1.0 / 60.0, 6.0);

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ChatLine {
    /// Растёт с каждой строкой партии.
    pub number: u64,
    /// Кто написал и его имя; `None` — сообщение самой игры.
    pub author: Option<(CompanyId, String)>,
    /// Слова игрока как есть или фраза самой игры: каждый видит её на своём языке.
    pub text: Phrase,
}

/// Строки по порядку; замена `Arc` означает, что они изменились.
pub type Lines = Arc<Vec<ChatLine>>;

/// Одна строка видимых знаков: управляющие и скрытые убраны, пробелы не повторяются.
fn clean(text: &str) -> String {
    let words = text.split(|c: char| c.is_whitespace() || c.is_control());
    let words = words.map(|w| w.chars().filter(|&c| !hidden(c)).collect::<String>());
    words
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Чистый текст не длиннее `most`.
pub(super) fn cut(text: &str, most: usize) -> String {
    clean(&text.chars().take(most).collect::<String>())
}

fn keep_recent(lines: &mut Vec<ChatLine>) {
    lines.drain(..lines.len().saturating_sub(CHAT_LINES));
}

/// Запас: сколько ещё можно сразу и когда его считали.
type Budgets = BTreeMap<Token, (f64, Instant)>;

/// Потратить единицу запаса игрока; `false` — пока нечего.
fn spend(budgets: &mut Budgets, key: Token, (rate, burst): (f64, f64)) -> bool {
    let now = Instant::now();
    let (budget, last) = budgets.entry(key).or_insert((burst, now));
    *budget = (*budget + now.duration_since(*last).as_secs_f64() * rate).min(burst);
    *last = now;
    let enough = *budget >= 1.0;
    if enough {
        *budget -= 1.0;
    }
    enough
}

/// Чат у хозяина. Игрока узнаём по ключу, а не по компании: под новым именем он тот же.
#[derive(Default)]
pub(super) struct Chat {
    pub lines: Lines,
    number: u64,
    pub muted: BTreeSet<Token>,
    /// Повторный вход запас не пополняет.
    budgets: Budgets,
    visits: Budgets,
}

impl Chat {
    fn push(&mut self, author: Option<(CompanyId, String)>, text: Phrase) {
        self.number += 1;
        let lines = Arc::make_mut(&mut self.lines);
        lines.push(ChatLine {
            number: self.number,
            author,
            text,
        });
        keep_recent(lines);
    }

    /// Сообщение от самой игры.
    pub fn tell(&mut self, text: Phrase) {
        self.push(None, text);
    }

    /// Игрок вошёл или вышел.
    pub fn visit(&mut self, key: Token, text: Phrase) {
        if spend(&mut self.visits, key, VISITS) {
            self.tell(text);
        }
    }

    pub fn say(
        &mut self,
        key: Token,
        author: (CompanyId, String),
        text: &str,
    ) -> Result<(), Phrase> {
        if self.muted.contains(&key) {
            return Err(phrase!("Хозяин отключил вам чат"));
        }
        let text = clean(text);
        if text.is_empty() {
            return Err(phrase!("Сообщение пустое"));
        }
        if text.chars().count() > CHAT_TEXT {
            return Err(phrase!(
                "Сообщение длиннее {chat_text} знаков",
                chat_text = CHAT_TEXT
            ));
        }
        if !spend(&mut self.budgets, key, (RATE, BURST)) {
            return Err(phrase!("Слишком часто. Подождите пару секунд"));
        }
        self.push(Some(author), Phrase::raw(text));
        Ok(())
    }

    /// Строки новее `number` и номер последней.
    pub fn since(&self, number: u64) -> Option<(u64, Vec<ChatLine>)> {
        let new = self.lines.iter().filter(|l| l.number > number);
        (self.number > number).then(|| (self.number, new.cloned().collect()))
    }
}

/// Принять строки хозяина. Хозяину тоже не доверяем: лишнее отбрасываем до чистки, а не после.
pub(super) fn receive(known: &Mutex<Lines>, mut new: Vec<ChatLine>) {
    keep_recent(&mut new);
    for line in &mut new {
        line.text = std::mem::take(&mut line.text).map_text(&|t| cut(t, CHAT_TEXT));
        if let Some((_, name)) = &mut line.author {
            *name = cut(name, 20);
        }
    }
    // чистка — до замка: окно спрашивает строки каждый кадр
    let mut lines = known.lock().unwrap();
    let last = lines.last().map_or(0, |l| l.number);
    new.retain(|l| l.number > last);
    if !new.is_empty() {
        let lines = Arc::make_mut(&mut lines);
        lines.extend(new);
        keep_recent(lines);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_cleaned_and_limited() {
        let mut chat = Chat::default();
        let mut say = |text: &str| chat.say([1; 16], (CompanyId(1), "Боб".into()), text);
        assert!(say(" \n\u{200b}\u{202e}\t").is_err());
        assert!(say(&"я".repeat(CHAT_TEXT + 1)).is_err());
        say("  Привет,\r\n\u{202e}мир\u{0}!  Ёжик ").unwrap();
        say(&"я".repeat(CHAT_TEXT)).unwrap();
        assert_eq!(chat.lines[0].text, "Привет, мир ! Ёжик");
        assert_eq!(chat.lines.len(), 2);
    }

    #[test]
    fn rate_history_and_mute() {
        let mut chat = Chat::default();
        let (bob, vera) = ([1; 16], [2; 16]);
        let who = |n| (CompanyId(n), "Игрок".to_string());
        for _ in 0..BURST as usize {
            chat.say(bob, who(1), "а").unwrap();
        }
        assert!(chat.say(bob, who(1), "а").is_err());
        // под новым именем и с новой компанией запас тот же
        assert!(chat.say(bob, who(7), "а").is_err());
        // чужой запас не тратится
        chat.say(vera, who(2), "б").unwrap();
        chat.muted.insert(vera);
        assert!(chat.say(vera, who(8), "б").is_err());
        // сто переподключений переписку не вытесняют
        for _ in 0..100 {
            chat.visit(bob, Phrase::raw("вход"));
        }
        assert_eq!(chat.lines.len(), 6 + VISITS.1 as usize);
        for i in 0..100 {
            chat.tell(Phrase::raw(i.to_string()));
        }
        assert_eq!(chat.lines.len(), CHAT_LINES);
        let (last, new) = chat.since(109).unwrap();
        assert_eq!((last, new.len()), (112, 3));
        assert_eq!(chat.since(112), None);
    }

    #[test]
    fn a_hostile_host_cannot_flood_a_friend() {
        let known = Mutex::<Lines>::default();
        let line = |number| ChatLine {
            number,
            author: Some((CompanyId(0), "х\u{202e}".repeat(99))),
            text: Phrase::raw("\u{7}ы".repeat(9999)),
        };
        receive(&known, (1..500).map(line).collect());
        let lines = known.lock().unwrap().clone();
        assert_eq!(lines.len(), CHAT_LINES);
        assert!(lines.iter().all(|l| {
            l.text.ru().chars().count() <= CHAT_TEXT
                && l.author.as_ref().unwrap().1 == "х".repeat(10)
        }));
        // уже известное не повторяется
        receive(&known, vec![line(499), line(3)]);
        assert!(Arc::ptr_eq(&lines, &known.lock().unwrap()));
        receive(&known, vec![line(500)]);
        assert_eq!(known.lock().unwrap().last().unwrap().number, 500);
        // десятки мегабайт от хозяина не чистятся целиком
        let begun = Instant::now();
        let huge = ChatLine {
            text: Phrase::raw("а ".repeat(10 << 20)),
            ..line(501)
        };
        receive(&known, vec![huge]);
        assert!(begun.elapsed().as_millis() < 500);
    }
}
