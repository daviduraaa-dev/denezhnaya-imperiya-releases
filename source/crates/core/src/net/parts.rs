//! Партия по частям. Каждая часть — байты postcard; клиенту уходят только изменившиеся, а если
//! длина прежняя — их отличие от прошлых (XOR), которое сжимается намного лучше. TCP доставляет всё
//! и по порядку, поэтому хозяин точно знает, что у клиента уже есть.

use di_lang::Key;
use std::collections::{BTreeMap, VecDeque};
use std::io::{self, Read, Write};
use std::sync::Arc;

use flate2::{Compression, read::DeflateDecoder, write::DeflateEncoder};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use super::{MAX_FRAME, invalid};
use crate::affairs::{Affairs, Campaign};
use crate::bots::Bot;
use crate::clock::Pace;
use crate::command::{Location, Seat};
use crate::cosmetics::Looks;
use crate::economy::{Cities, World};
use crate::finance::{Exchange, PRICE_DAYS, Stock};
use crate::journal::{DAYS, Day};
use crate::managers::Managers;
use crate::setup::Setup;
use crate::simulation::Snapshot;
use crate::spirit::Spirit;
use crate::{CityId, Company, CompanyId, Country, Game};

/// Части одной партии: номер и байты.
pub(super) type Parts = BTreeMap<u32, Vec<u8>>;

const HEAD: u32 = 0;
const CITIES: u32 = 1;
const FIRMS: u32 = 2;
const NEWS: u32 = 3;
const EXCHANGE: u32 = 4;
const PRICES: u32 = 5;
const RIVALRY: u32 = 6;
const COMPANIES: u32 = 1 << 16;
/// Дневники: [`DAYS`] частей на компанию.
const JOURNALS: u32 = 1 << 24;

/// Игрок и мелочи мира.
#[derive(Serialize, Deserialize)]
struct Head {
    player: CompanyId,
    nickname: String,
    location: Location,
    viewing: Option<CityId>,
    looks: Looks,
    prospect_attempt: u64,
    /// Остальные игроки: ключи входа не уходят никому.
    others: Vec<(String, CompanyId, Looks)>,
    seed: i64,
    setup: Setup,
    bots: Vec<Bot>,
    campaigns: Vec<Campaign>,
}

#[derive(Serialize, Deserialize)]
struct Message {
    pace: Pace,
    /// Номер части, отличие ли это от прошлой, байты.
    changed: Vec<(u32, bool, Vec<u8>)>,
    gone: Vec<u32>,
}

fn bytes(value: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(value).expect("партия всегда записывается")
}

fn head(game: &Game, player: CompanyId) -> Option<Head> {
    let world = &game.world;
    let host = (game.nickname.clone(), game.player, game.looks.clone());
    let own = game.seats.iter().find(|s| s.player == player)?;
    let rest = game.seats.iter().filter(|s| s.player != player);
    let rest = rest.map(|s| (s.nickname.clone(), s.player, s.looks.clone()));
    Some(Head {
        player,
        nickname: own.nickname.clone(),
        location: own.location,
        viewing: own.viewing,
        looks: own.looks.clone(),
        prospect_attempt: own.prospect_attempt,
        others: std::iter::once(host).chain(rest).collect(),
        seed: world.seed,
        setup: world.setup,
        bots: world.bots.clone(),
        campaigns: world.cities.campaigns.clone(),
    })
}

/// Партия глазами игрока `player`; `None` — его в ней ещё нет.
pub(super) fn split(game: &Game, player: CompanyId) -> Option<Parts> {
    let world = &game.world;
    let mut parts = Parts::new();
    parts.insert(HEAD, bytes(&head(game, player)?));
    parts.insert(CITIES, bytes(&world.cities));
    parts.insert(FIRMS, bytes(&world.firms));
    parts.insert(NEWS, bytes(&world.news));
    parts.insert(EXCHANGE, bytes(&world.exchange));
    parts.insert(RIVALRY, bytes(&world.rivalry));
    // цена дня всегда на одном месте кольца: за день меняется одно число на бумагу
    let day = world.cities.day as usize;
    let rings: Vec<(Stock, Vec<f64>)> = world
        .exchange
        .listings
        .iter()
        .map(|(&stock, l)| {
            let mut ring = vec![f64::NAN; PRICE_DAYS];
            for (ago, &price) in l.days.iter().rev().enumerate().take(PRICE_DAYS) {
                ring[(day + PRICE_DAYS - ago) % PRICE_DAYS] = price;
            }
            (stock, ring)
        })
        .collect();
    parts.insert(PRICES, bytes(&rings));
    for (i, company) in (0..).zip(&world.companies) {
        parts.insert(
            COMPANIES + i,
            bytes(&(
                company,
                &company.affairs,
                &company.managers,
                company.away,
                company.spirits(),
            )),
        );
        for day in &company.journal.days {
            let slot = day.day % DAYS as u32;
            parts.insert(JOURNALS + i * DAYS as u32 + slot, bytes(&**day));
        }
    }
    Some(parts)
}

/// Сжатое сообщение: чем `new` отличается от `old`.
pub(super) fn pack(old: &Parts, new: &Parts, pace: Pace) -> io::Result<Vec<u8>> {
    let changed = new.iter().filter(|(key, now)| old.get(key) != Some(now));
    let changed = changed.map(|(&key, now)| match old.get(&key) {
        Some(was) if was.len() == now.len() => {
            (key, true, now.iter().zip(was).map(|(a, b)| a ^ b).collect())
        }
        _ => (key, false, now.clone()),
    });
    let message = Message {
        pace,
        changed: changed.collect(),
        gone: old
            .keys()
            .filter(|k| !new.contains_key(k))
            .copied()
            .collect(),
    };
    let mut out = DeflateEncoder::new(Vec::new(), Compression::fast());
    out.write_all(&bytes(&message))?;
    out.finish()
}

/// Применить сообщение хозяина к частям клиента.
pub(super) fn unpack(parts: &mut Parts, packed: &[u8]) -> io::Result<Pace> {
    let mut data = Vec::new();
    let mut input = DeflateDecoder::new(packed).take(MAX_FRAME as u64 + 1);
    input.read_to_end(&mut data)?;
    if data.len() > MAX_FRAME {
        return Err(invalid(Key("Слишком большая партия")));
    }
    let message: Message = read(&data)?;
    for key in message.gone {
        parts.remove(&key);
    }
    for (key, differs, mut now) in message.changed {
        if differs {
            let was = parts.get(&key).filter(|was| was.len() == now.len());
            let was = was.ok_or_else(|| invalid(Key("Часть партии пропущена")))?;
            now.iter_mut().zip(was).for_each(|(a, b)| *a ^= b);
        }
        parts.insert(key, now);
    }
    if parts.values().map(Vec::len).sum::<usize>() > MAX_FRAME {
        return Err(invalid(Key("Слишком большая партия")));
    }
    Ok(message.pace)
}

fn read<T: DeserializeOwned>(data: &[u8]) -> io::Result<T> {
    match postcard::take_from_bytes(data) {
        Ok((value, [])) => Ok(value),
        _ => Err(invalid(Key("Не удаётся прочитать партию"))),
    }
}

/// Собрать партию из частей и проверить её, как сохранение.
pub(super) fn join(parts: &Parts, pace: Pace, country: &Country) -> io::Result<Snapshot> {
    let part = |key| {
        parts
            .get(&key)
            .ok_or_else(|| invalid(Key("Партия пришла не целиком")))
    };
    let head: Head = read(part(HEAD)?)?;
    let mut cities: Cities = read(part(CITIES)?)?;
    cities.campaigns = head.campaigns;
    let mut exchange: Exchange = read(part(EXCHANGE)?)?;
    let rings: Vec<(Stock, Vec<f64>)> = read(part(PRICES)?)?;
    for (stock, mut ring) in rings {
        if let Some(listing) = exchange.listings.get_mut(&stock) {
            if ring.is_empty() {
                continue;
            }
            // самый старый день — сразу за сегодняшним
            let oldest = (cities.day as usize + 1) % ring.len();
            ring.rotate_left(oldest);
            listing.days = ring.into_iter().filter(|p| !p.is_nan()).collect();
        }
    }
    let mut companies = Vec::new();
    for (_, data) in parts.range(COMPANIES..JOURNALS) {
        let (mut company, affairs, managers, away, spirits): (
            Company,
            Affairs,
            Managers,
            bool,
            Vec<Spirit>,
        ) = read(data)?;
        if !company.set_spirits(spirits) {
            return Err(invalid(Key("Не удаётся прочитать партию")));
        }
        (company.affairs, company.away) = (affairs, away);
        company.managers = managers;
        companies.push(company);
    }
    let mut journals = vec![Vec::new(); companies.len()];
    for (key, data) in parts.range(JOURNALS..) {
        let owner = (key - JOURNALS) as usize / DAYS;
        let list = journals.get_mut(owner);
        list.ok_or_else(|| invalid(Key("Дневник неизвестной компании")))?
            .push(Arc::new(read::<Day>(data)?));
    }
    for (company, mut days) in companies.iter_mut().zip(journals) {
        days.sort_by_key(|d| d.day);
        company.journal.days = VecDeque::from(days);
    }
    let world = World {
        seed: head.seed,
        cities,
        firms: read(part(FIRMS)?)?,
        companies,
        news: read(part(NEWS)?)?,
        exchange,
        setup: head.setup,
        bots: head.bots,
        rivalry: read(part(RIVALRY)?)?,
    };
    let others = head.others.into_iter();
    let seats = others.map(|(name, player, looks)| Seat::seen(name, player, looks));
    let mut game = Game::seen(world, head.player, seats.collect());
    game.nickname = head.nickname;
    game.location = head.location;
    game.viewing = head.viewing;
    game.looks = head.looks;
    game.prospect_attempt = head.prospect_attempt;
    crate::save::validate(&game, country)?;
    Ok(Snapshot {
        game: Arc::new(game),
        pace,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::{Clock, Speed};
    use crate::country::SEED;
    use crate::{Building, Command, PlotId};
    use bevy_tasks::TaskPoolBuilder;

    #[test]
    fn a_client_rebuilds_the_same_game_from_changes() {
        let pool = TaskPoolBuilder::new().num_threads(4).build();
        let country = Country::new(&pool);
        let mut game = Game::with_setup(&country, SEED, &Setup::default());
        game.nickname = "Алиса".into();
        let bob = game.join("Боб", [7; 16], Default::default()).unwrap();
        let free = |id: &PlotId| {
            let p = country.site(*id).unwrap().plot;
            !p.water && p.firm.is_none() && p.price < 400_000.0
        };
        let mut plots = (0..country.plot_count()).map(PlotId).filter(free);
        for _ in 0..2 {
            let build = Command::Build {
                plot: plots.next().unwrap(),
                kind: Building::Store,
                style: 0,
            };
            let _ = game.apply_as(bob, &country, build, Default::default());
        }
        let pace = Clock::new(Speed::Normal).pace();
        let (mut sent, mut got) = (Parts::new(), Parts::new());
        let mut sizes = Vec::new();
        for day in 0..100 {
            let now = split(&game, bob).unwrap();
            let packed = pack(&sent, &now, pace).unwrap();
            sizes.push(packed.len());
            sent = now;
            assert_eq!(unpack(&mut got, &packed).unwrap(), pace);
            assert!(got == sent);
            if day % 33 == 0 || day == 99 {
                let seen = join(&got, pace, &country).unwrap().game;
                assert_eq!((seen.player, seen.nickname.as_str()), (bob, "Боб"));
                assert_eq!(seen.company().buildings.len(), 2);
                // мир тот же, кроме незаконченных записей дневника
                assert_eq!(bytes(&seen.world), bytes(&game.world));
                assert!(seen.world.rivalry == game.world.rivalry);
                assert_eq!(seen.world.rivalry.stories.is_empty(), day <= 40);
                for (a, b) in seen.world.companies.iter().zip(&game.world.companies) {
                    assert!(a.affairs == b.affairs && a.away == b.away);
                    assert!(a.journal.days == b.journal.days);
                }
                let (a, b) = (&seen.world.exchange.listings, &game.world.exchange.listings);
                assert!(a == b);
                // чужие ключи входа не ушли
                assert!(!packed.windows(16).any(|w| w == [7; 16]));
                assert!(got.values().all(|p| !p.windows(16).any(|w| w == [7; 16])));
            }
            if day == 40 {
                // разорение соперника гость тоже увидит
                let bot = game.world.bots[0].company;
                game.world.wind_up(bot);
            }
            game.run_day(&country, &pool);
        }
        // испорченные сообщения не роняют клиента
        let packed = pack(&Parts::new(), &sent, pace).unwrap();
        // сотый день — только изменения
        assert!(sizes[99] * 2 < packed.len(), "{} {sizes:?}", packed.len());
        for i in (0..packed.len()).step_by(packed.len() / 60) {
            let mut bad = packed.clone();
            bad[i] ^= 0x55;
            let mut parts = Parts::new();
            if unpack(&mut parts, &bad).is_ok() {
                let _ = join(&parts, pace, &country);
            }
        }
        let mut bad = sent.clone();
        bad.remove(&FIRMS);
        assert!(join(&bad, pace, &country).is_err());
        assert!(split(&game, CompanyId(0)).is_none());
    }
}
