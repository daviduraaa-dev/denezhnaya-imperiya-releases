//! Поиск открытых партий в локальной сети без внешних серверов. Игрок рассылает короткий запрос на
//! порты [`PORTS`], хозяева отвечают ему напрямую. Код входа в ответе не назван.

use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::{FINGERPRINT, PORTS, check_nickname};

const QUERY: &[u8; 8] = b"DI-FIND1";
const ANSWER: &[u8; 8] = b"DI-HERE1";
/// Больше игр в списке не показать.
const MANY: usize = 32;

/// То, что хозяин рассказывает о партии до входа.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub(super) struct About {
    /// Случайный номер: хозяин может ответить и по сети, и по 127.0.0.1.
    pub id: u64,
    pub data: u32,
    pub host: String,
    pub players: u8,
    pub port: u16,
}

/// Найденная партия.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub addr: SocketAddr,
    pub host: String,
    pub players: u8,
    /// Та же версия игры: войти можно.
    pub same_version: bool,
}

/// Партии, ответившие за `wait`, по имени хозяина. `local` — искать только на этом компьютере.
pub fn discover(wait: Duration, local: bool) -> std::io::Result<Vec<Found>> {
    let bind = if local {
        Ipv4Addr::LOCALHOST
    } else {
        Ipv4Addr::UNSPECIFIED
    };
    let socket = UdpSocket::bind((bind, 0))?;
    for port in PORTS {
        let _ = socket.send_to(QUERY, (Ipv4Addr::LOCALHOST, port));
        if !local && socket.set_broadcast(true).is_ok() {
            // без сети запрос не уйдёт: останется этот компьютер
            let _ = socket.send_to(QUERY, (Ipv4Addr::BROADCAST, port));
        }
    }
    let until = Instant::now() + wait;
    let mut found: Vec<(u64, Found)> = Vec::new();
    let mut buf = [0u8; 512];
    while found.len() < MANY {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        socket.set_read_timeout(Some(left))?;
        let (n, from) = match socket.recv_from(&mut buf) {
            Ok(got) => got,
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => break,
            // так Windows сообщает о порте, который никто не слушает
            Err(e) if e.kind() == ErrorKind::ConnectionReset => continue,
            // пакет длиннее буфера — не наш
            Err(_) => continue,
        };
        let about = buf[..n].strip_prefix(ANSWER);
        let about = about.and_then(|b| postcard::from_bytes::<About>(b).ok());
        let Some((about, host)) =
            about.and_then(|a| Some((check_nickname(&a.host).ok()?, a)).map(|(h, a)| (a, h)))
        else {
            continue;
        };
        if found.iter().all(|(id, _)| *id != about.id) {
            let game = Found {
                addr: SocketAddr::new(from.ip(), about.port),
                host,
                players: about.players,
                same_version: about.data == *FINGERPRINT,
            };
            found.push((about.id, game));
        }
    }
    found.sort_by(|a, b| (&a.1.host, a.0).cmp(&(&b.1.host, b.0)));
    Ok(found.into_iter().map(|(_, game)| game).collect())
}

/// Ответить на один запрос, если он пришёл.
pub(super) fn answer(socket: &UdpSocket, about: impl FnOnce() -> About) {
    let mut buf = [0u8; 64];
    if let Ok((n, from)) = socket.recv_from(&mut buf)
        && &buf[..n] == QUERY
        && let Ok(reply) = postcard::to_extend(&about(), ANSWER.to_vec())
    {
        let _ = socket.send_to(&reply, from);
    }
}

/// Адрес этого компьютера в локальной сети. Соединение UDP ничего не отправляет: система лишь
/// выбирает сетевую карту.
pub fn own_address() -> Option<IpAddr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_unspecified()).then_some(ip)
}
