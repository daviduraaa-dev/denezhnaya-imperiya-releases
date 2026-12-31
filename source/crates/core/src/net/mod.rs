//! Сетевая партия. Экономику считает только хозяин; друзья присылают [`Command`] и получают
//! партию глазами своего игрока, по сети идут только изменения ([`parts`]).
//!
//! Связь — TCP: четыре байта длины и сообщение postcard. Первым идёт [`Hello`], в ответ —
//! `Result<CompanyId, Phrase>`: эти два сообщения не меняются, чтобы разные версии игры понимали
//! отказ. Игры в локальной сети ищутся по UDP ([`discovery`]). Шифрования нет.
//!
//! Потоки сети ждут сокеты и сжимают снимки; ни кадр, ни расчёт дня их не ждут.

mod chat;
mod client;
pub mod discovery;
mod host;
mod parts;

pub use chat::{CHAT_LINES, CHAT_TEXT, ChatLine, Lines};
pub use client::{Client, Status};
pub use discovery::{Found, discover};
pub use host::Host;

use di_lang::{Key, Phrase, phrase};
use std::hash::{BuildHasher, RandomState};
use std::io::{self, ErrorKind, Read, Write};
use std::sync::LazyLock;
use std::time::Duration;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::command::Token;
use crate::finance::Reply;
use crate::{Building, CityId, Command, CompanyId, Product, UnitKind};

/// Меняется при любой несовместимой правке сообщений.
/// 2 — чат и скорость времени, которую задаёт хозяин.
/// 3 — название и логотип компании.
const PROTOCOL: u32 = 3;
/// Хозяин занимает первый свободный порт из этого ряда, один номер для TCP и UDP.
pub const PORTS: std::ops::Range<u16> = 47_820..47_828;
/// Игроков в игре одновременно, вместе с хозяином.
pub const MAX_PLAYERS: usize = 8;
/// Чужих компаний в одной партии, вместе с теми, чьи хозяева не в игре.
pub const MAX_COMPANIES: usize = 32;
/// Самое большое приветствие и ответ на него.
const MAX_GREETING: usize = 4 << 10;
/// Самое большое сообщение вошедшего игрока: его логотип. Команды занимают десятки байт.
const MAX_REQUEST: usize = crate::logo::MAX_BYTES + 16;
/// Самое большое сообщение хозяина и партия после распаковки.
const MAX_FRAME: usize = 64 << 20;
/// Молчание дольше этого — связь потеряна.
const SILENCE: Duration = Duration::from_secs(20);
/// Так часто напоминают о себе, когда сказать нечего.
const PULSE: Duration = Duration::from_secs(5);
/// Перерыв между точками персонажа.
const STEP: Duration = Duration::from_millis(100);

#[derive(Serialize, Deserialize, Clone, Debug)]
struct Hello {
    protocol: u32,
    /// Отпечаток данных игры, см. [`FINGERPRINT`].
    data: u32,
    nickname: String,
    token: Token,
    code: String,
}

#[derive(Serialize, Deserialize, Debug)]
enum ToHost {
    Command(Command),
    Place(Place),
    Pulse,
    Chat(String),
    /// Логотип своей компании, см. [`Logo::to_bytes`](crate::logo::Logo::to_bytes).
    Logo(Vec<u8>),
}

#[derive(Serialize, Deserialize, Debug)]
enum ToClient {
    /// Сжатые изменения партии, см. [`parts`].
    Game(Vec<u8>),
    Reply(Reply),
    /// Где сейчас другие игроки.
    Places(Vec<(CompanyId, Place)>),
    Pulse,
    Closed(Phrase),
    /// Новые строки чата; вошедшему — недавняя история.
    Chat(Vec<ChatLine>),
    /// Сообщение не принято: причина.
    ChatRefused(Phrase),
    /// Новый логотип компании; вошедшему — все, раньше первого снимка.
    Logo(CompanyId, Vec<u8>),
}

/// Чем занят персонаж другого игрока.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Doing {
    #[default]
    Walk,
    /// В своём здании: на улице не виден.
    Inside,
    Drive,
}

/// Где персонаж игрока: координаты города, как у модели. На экономику не влияет.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub city: CityId,
    pub at: [f32; 3],
    pub yaw: f32,
    pub doing: Doing,
}

impl Place {
    /// Числа из сети: нечисла и точки далеко за городом не принимаются.
    fn sane(&self) -> bool {
        self.yaw.abs() < 1e4 && self.at.iter().all(|v| v.abs() < 1e5)
    }
}

/// Отпечаток версии: другой состав товаров, зданий или формат партии — другая игра.
static FINGERPRINT: LazyLock<u32> = LazyLock::new(|| {
    let data = (
        PROTOCOL,
        crate::save::VERSION,
        env!("CARGO_PKG_VERSION"),
        Product::ALL,
        Building::ALL,
        UnitKind::ALL,
        crate::templates::TEMPLATES
            .iter()
            .map(|t| t.key)
            .collect::<Vec<_>>(),
    );
    crc32fast::hash(format!("{data:?}").as_bytes())
});

/// Отказ гостю с другой сборкой игры. Уходит готовым русским текстом: ту сборку мы не знаем.
const OUTDATED: Key = Key("У хозяина другая версия игры. Обновите игру у всех игроков");

/// Управляющие и невидимые знаки, в том числе меняющие направление письма.
pub(crate) fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{61c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}')
}

/// Имя игрока: 1–20 видимых знаков.
pub fn check_nickname(name: &str) -> Result<String, Phrase> {
    let name = name.trim();
    match name.chars().count() {
        0 => Err(phrase!("Введите имя игрока")),
        1..=20 if !name.chars().any(hidden) => Ok(name.into()),
        _ => Err(phrase!("Имя — до 20 знаков без служебных символов")),
    }
}

/// Случайные байты. `RandomState` берёт ключи SipHash у системы, поэтому угадать их нельзя.
fn random() -> u64 {
    RandomState::new().hash_one(std::time::Instant::now())
}

/// Новый ключ игрока: хранится у него и в партии хозяина.
pub fn new_token() -> Token {
    let mut token = [0; 16];
    token[..8].copy_from_slice(&random().to_le_bytes());
    token[8..].copy_from_slice(&random().to_le_bytes());
    token
}

/// Знаков в коде входа.
pub const CODE: usize = 8;

/// Код входа без похожих знаков: 32⁸ вариантов.
fn new_code() -> String {
    const ALPHABET: &[u8; 32] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    let bits = random();
    (0..CODE)
        .map(|i| ALPHABET[(bits >> (i * 5)) as usize % 32] as char)
        .collect()
}

/// Код, как его набрал игрок: без пробелов и дефисов, строчные буквы годятся.
fn clean_code(code: &str) -> String {
    let code = code.chars().filter(|c| c.is_alphanumeric());
    code.flat_map(char::to_uppercase).take(CODE + 1).collect()
}

fn invalid(message: Key) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, Phrase::from(message))
}

/// Записать сообщение; возвращает, сколько байт ушло.
fn write_frame(out: &mut impl Write, message: &impl Serialize) -> io::Result<usize> {
    let mut frame = postcard::to_extend(message, vec![0; 4]).map_err(io::Error::other)?;
    let len = frame.len() - 4;
    frame[..4].copy_from_slice(&(len as u32).to_le_bytes());
    out.write_all(&frame)?;
    Ok(frame.len())
}

/// Прочитать сообщение не длиннее `max`. Память выделяется по мере прихода данных.
fn read_frame<T: DeserializeOwned>(input: &mut impl Read, max: usize) -> io::Result<(T, usize)> {
    let mut len = [0; 4];
    input.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len) as usize;
    if len > max {
        return Err(invalid(Key("Слишком большое сообщение")));
    }
    let mut body = Vec::new();
    input.take(len as u64).read_to_end(&mut body)?;
    if body.len() < len {
        return Err(ErrorKind::UnexpectedEof.into());
    }
    match postcard::take_from_bytes(&body) {
        Ok((message, [])) => Ok((message, len + 4)),
        _ => Err(invalid(Key("Неверное сообщение"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn broken_and_oversized_frames_are_refused() {
        let mut good = Vec::new();
        write_frame(&mut good, &ToHost::Command(Command::Prospect)).unwrap();
        let read = |bytes: &[u8]| read_frame::<ToHost>(&mut &bytes[..], MAX_REQUEST);
        assert!(matches!(
            read(&good),
            Ok((ToHost::Command(Command::Prospect), n)) if n == good.len()
        ));
        // обрыв в любом месте
        for n in 0..good.len() {
            assert!(read(&good[..n]).is_err());
        }
        // длина больше предела не выделяет память и не читает тело
        assert_eq!(read(&[0xff; 4]).unwrap_err().kind(), ErrorKind::InvalidData);
        // лишние байты в сообщении и неизвестный вариант
        let mut long = good.clone();
        long.push(0);
        long[0] += 1;
        assert!(read(&long).is_err());
        assert!(read(&[1, 0, 0, 0, 200]).is_err());
        let endless = Place {
            city: CityId(0),
            at: [0.0, f32::NAN, 0.0],
            yaw: 0.0,
            doing: Doing::Walk,
        };
        assert!(!endless.sane());
    }

    #[test]
    fn codes_and_names_are_clean() {
        let code = new_code();
        assert_eq!(code.len(), CODE);
        assert_ne!(code, new_code());
        assert_ne!(new_token(), new_token());
        assert_eq!(clean_code(&format!(" {}-", code.to_lowercase())), code);
        assert_eq!(check_nickname("  Боб ").unwrap(), "Боб");
        for bad in ["", "   ", "а\nб", "\u{202e}боб", "очень длинное имя игрока"]
        {
            assert!(check_nickname(bad).is_err(), "{bad:?}");
        }
    }
}
