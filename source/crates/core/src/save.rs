//! Версионные локальные сохранения. Все операции с диском выполняются на IoTaskPool.
//! Временный файл лежит в каталоге ячейки, поэтому замена не пересекает границы дисков.

use crate::affairs::{Affairs, Campaign};
use crate::command::Location;
use crate::managers::{self, Managers, OldManagers};
use crate::spirit::Spirit;
use crate::{Company, Country, Game};
use di_lang::{Key, Phrase, phrase};
use std::fs::{self, File};
use std::io::{self, Error, ErrorKind, Write};
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 4] = b"DIWS";
/// 3: после партии записаны репутация, ивенты и меры городов ([`Tail`]). Версия 2 кончается самой
/// партией и тоже читается: репутация в ней полная.
/// 4: в конце — имя хозяина и другие игроки сетевой партии ([`Game::seats`]).
/// 5: то же самое, но со скоростью «Максимум», которой прежние сборки не знают. Остальные партии
/// пишутся версией 4, и прежняя сборка их откроет.
/// 6: в самом конце — у каких компаний есть менеджеры: тогда они решали только мелкие ивенты.
/// 7: вместо этого — [`Managers`] каждой компании. Так пишутся только партии, где менеджеров нанимали
/// или меняли их пределы.
/// 8: тексты игры — ключ и данные вместо готовых русских слов; [`Managers`] есть всегда.
/// 9: у [`Managers`] новый предел; в конце — [`Rivalry`]: скупки, поглощённые и разорившиеся компании,
/// победа, за ним — рабочий дух каждого здания по компаниям.
pub const VERSION: u32 = 9;
const OLD: u32 = 2;
const HEADER: usize = 12;

/// Номер партии, с единицы: партий может быть сколько угодно.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Slot(u32);

impl Slot {
    pub const FIRST: Self = Self(1);

    pub fn number(self) -> u32 {
        self.0
    }

    pub fn from_number(n: u32) -> Option<Self> {
        (n > 0).then_some(Self(n))
    }

    /// Номер из имени `slot-N.di` или `slot-N.di.bak`.
    fn from_file(name: &str) -> Option<Self> {
        let n = name.strip_suffix(".bak").unwrap_or(name);
        let n = n.strip_prefix("slot-")?.strip_suffix(".di")?.parse().ok()?;
        Self::from_number(n)
    }
}

#[derive(Clone, Debug)]
pub struct Store {
    folder: PathBuf,
}

pub struct Loaded {
    pub game: Game,
    pub recovered: bool,
}

fn invalid(message: Key) -> Error {
    Error::new(ErrorKind::InvalidData, Phrase::from(message))
}

/// То, чего не было в партиях версии 2.
#[derive(serde::Serialize, serde::Deserialize)]
struct Tail {
    campaigns: Vec<Campaign>,
    /// По порядку компаний.
    companies: Vec<Affairs>,
}

fn encode(game: &Game) -> io::Result<Vec<u8>> {
    let world = &game.world;
    let tail = Tail {
        campaigns: world.cities.campaigns.clone(),
        companies: world.companies.iter().map(|c| c.affairs.clone()).collect(),
    };
    let players = (&game.nickname, &game.seats);
    let mut data = postcard::to_allocvec(&(game, tail, players)).map_err(Error::other)?;
    let managers: Vec<_> = world.companies.iter().map(|c| &c.managers).collect();
    data.extend(postcard::to_allocvec(&managers).map_err(Error::other)?);
    data.extend(postcard::to_allocvec(&world.rivalry).map_err(Error::other)?);
    let spirits: Vec<_> = world.companies.iter().map(Company::spirits).collect();
    data.extend(postcard::to_allocvec(&spirits).map_err(Error::other)?);
    let mut out = Vec::with_capacity(HEADER + data.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&crc32fast::hash(&data).to_le_bytes());
    out.extend(data);
    Ok(out)
}

fn version(bytes: &[u8]) -> io::Result<u32> {
    if bytes.len() < HEADER || !bytes.starts_with(MAGIC) {
        return Err(invalid(Key("Неверный заголовок сохранения")));
    }
    Ok(u32::from_le_bytes(bytes[4..8].try_into().unwrap()))
}

fn decode(bytes: &[u8]) -> io::Result<Game> {
    let version = version(bytes)?;
    if !(OLD..=VERSION).contains(&version) {
        return Err(Error::new(
            ErrorKind::Unsupported,
            phrase!("Не поддерживается версия сохранения {version}", version),
        ));
    }
    let data = &bytes[HEADER..];
    if crc32fast::hash(data).to_le_bytes() != bytes[8..12] {
        return Err(invalid(Key("Нарушена целостность сохранения")));
    }
    let unreadable = |_| invalid(Key("Не удаётся прочитать партию"));
    let (mut game, mut rest) = postcard::take_from_bytes::<Game>(data).map_err(unreadable)?;
    if version > OLD {
        let tail;
        (tail, rest) = postcard::take_from_bytes::<Tail>(rest).map_err(unreadable)?;
        let world = &mut game.world;
        if tail.companies.len() != world.companies.len() {
            return Err(invalid(Key("Репутация записана не для всех компаний")));
        }
        world.cities.campaigns = tail.campaigns;
        for (company, affairs) in world.companies.iter_mut().zip(tail.companies) {
            company.affairs = affairs;
        }
    }
    if version > 3 {
        ((game.nickname, game.seats), rest) =
            postcard::take_from_bytes(rest).map_err(unreadable)?;
        for seat in &game.seats {
            let company = game.world.companies.get_mut(seat.player.index());
            company
                .ok_or_else(|| invalid(Key("Нет компании игрока")))?
                .away = true;
        }
    }
    if version < 8 {
        // названия, которые дала сама игра, прежде писались готовыми словами
        let own = Key("Моя компания");
        for company in &mut game.world.companies {
            if company.name == Phrase::raw(own.0) {
                company.name = own.into();
            }
        }
        for bot in &game.world.bots {
            if let Some(company) = game.world.companies.get_mut(bot.company.index()) {
                company.name = Phrase::proper(company.name.ru());
            }
        }
    }
    if version > 5 {
        let world = &mut game.world;
        let managers: Vec<Managers>;
        if version == 6 {
            let hired: Vec<bool>;
            (hired, rest) = postcard::take_from_bytes(rest).map_err(unreadable)?;
            let day = world.cities.day;
            let old = |(hired, c): (bool, &Company)| match hired {
                true => Managers::from_old(day, managers::solved(c)),
                false => Managers::default(),
            };
            let same = hired.len() == world.companies.len();
            let all = hired.into_iter().zip(&world.companies).map(old);
            managers = if same { all.collect() } else { Vec::new() };
        } else if version < 9 {
            let old: Vec<OldManagers>;
            (old, rest) = postcard::take_from_bytes(rest).map_err(unreadable)?;
            managers = old.into_iter().map(Managers::from).collect();
        } else {
            (managers, rest) = postcard::take_from_bytes(rest).map_err(unreadable)?;
        }
        if managers.len() != world.companies.len() {
            return Err(invalid(Key("Менеджеры записаны не для всех компаний")));
        }
        for (company, managers) in world.companies.iter_mut().zip(managers) {
            company.managers = managers;
        }
    }
    if version > 8 {
        let world = &mut game.world;
        (world.rivalry, rest) = postcard::take_from_bytes(rest).map_err(unreadable)?;
        for fate in &world.rivalry.fates {
            let company = world.companies.get_mut(fate.company.index());
            company
                .ok_or_else(|| invalid(Key("Нет закрытой компании")))?
                .away = true;
        }
        let spirits: Vec<Vec<Spirit>>;
        (spirits, rest) = postcard::take_from_bytes(rest).map_err(unreadable)?;
        let companies = &mut game.world.companies;
        let same = spirits.len() == companies.len();
        if !same
            || !companies
                .iter_mut()
                .zip(spirits)
                .all(|(c, s)| c.set_spirits(s))
        {
            return Err(invalid(Key("Рабочий дух записан не для всех зданий")));
        }
    }
    if !rest.is_empty() {
        return Err(invalid(Key("Лишние данные в сохранении")));
    }
    // поездка прервалась вместе с прошлым сеансом: груз едет обычным рейсом
    for company in &mut game.world.companies {
        for shipment in &mut company.shipments {
            shipment.driving = false;
        }
    }
    Ok(game)
}

/// Партия подходит к карте: номера и числа в пределах.
pub(crate) fn validate(game: &Game, country: &Country) -> io::Result<()> {
    let w = &game.world;
    let mut players: Vec<_> = game.seats.iter().map(|s| s.player).collect();
    players.push(game.player);
    players.sort();
    let valid = players.iter().all(|p| p.index() < w.companies.len())
        && players.windows(2).all(|p| p[0] != p[1])
        && game.seats.iter().all(|s| {
            s.viewing.is_none_or(|id| id.index() < country.cities.len())
                && placed(s.location, &w.companies[s.player.index()], country)
        })
        && w.bots.windows(2).all(|p| p[0].company < p[1].company)
        && w.bots
            .iter()
            .all(|b| b.company.index() < w.companies.len() && !players.contains(&b.company))
        && w.cities.list.len() == country.cities.len()
        && w.firms.matches_country(country)
        && w.affairs_valid(country)
        && w.rivalry.valid(w)
        && players.iter().all(|&p| !w.rivalry.closed(p))
        && game
            .viewing
            .is_none_or(|id| id.index() < country.cities.len())
        && w.companies.iter().all(|c| {
            c.cash.is_finite()
                && c.managers.valid(country)
                && c.energy.is_finite()
                && c.buildings.windows(2).all(|p| p[0].id < p[1].id)
                && c.buildings.iter().all(|b| {
                    b.id.0 < c.next_building
                        && country.city_of(b.plot).is_some()
                        && b.style < b.kind.style_count()
                        && b.spirit.valid()
                })
                && c.portfolio
                    .shares
                    .keys()
                    .all(|s| w.exchange.listings.contains_key(s))
                && c.portfolio
                    .options
                    .iter()
                    .all(|o| w.exchange.listings.contains_key(&o.stock))
        });
    if !valid {
        return Err(invalid(Key(
            "Сохранение не соответствует карте и компаниям",
        )));
    }
    if placed(game.location, game.company(), country) {
        Ok(())
    } else {
        Err(invalid(Key("Неверное положение персонажа")))
    }
}

fn placed(location: Location, company: &crate::Company, country: &Country) -> bool {
    match location {
        Location::Street { city, x, z } => {
            city.index() < country.cities.len() && x.is_finite() && z.is_finite()
        }
        Location::Inside { building, .. } => company.building(building).is_some(),
    }
}

pub(crate) fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = path.with_added_extension("tmp");
    let mut file = File::create(&tmp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(tmp, path)?;
    #[cfg(unix)]
    File::open(path.parent().unwrap())?.sync_all()?;
    Ok(())
}

impl Store {
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self {
            folder: folder.into(),
        }
    }

    pub fn path(&self, slot: Slot) -> PathBuf {
        self.folder.join(format!("slot-{}.di", slot.number()))
    }

    /// Номера партий, от которых есть файл или хотя бы его копия, по порядку.
    pub fn slots(&self) -> io::Result<Vec<Slot>> {
        let dir = match fs::read_dir(&self.folder) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            dir => dir?,
        };
        let mut found = Vec::new();
        for file in dir {
            found.extend(file?.file_name().to_str().and_then(Slot::from_file));
        }
        found.sort();
        found.dedup();
        Ok(found)
    }

    /// Повреждённый основной файл не должен затереть последнюю исправную копию.
    pub fn save(&self, slot: Slot, game: &Game, country: &Country) -> io::Result<()> {
        validate(game, country)?;
        let bytes = encode(game)?;
        fs::create_dir_all(&self.folder)?;
        let path = self.path(slot);
        match fs::read(&path) {
            Ok(old) => match decode(&old).and_then(|g| validate(&g, country)) {
                Ok(()) => {
                    // прежняя сборка новую партию не откроет, поэтому старая остаётся рядом
                    let old_version = version(&old)?;
                    let keep = path.with_added_extension(format!("v{old_version}"));
                    if old_version < version(&bytes)? && !keep.exists() {
                        replace(&keep, &old)?;
                    }
                    replace(&path.with_added_extension("bak"), &old)?;
                }
                Err(e) if e.kind() == ErrorKind::InvalidData => {}
                Err(e) => return Err(e),
            },
            Err(e) if e.kind() == ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        // дневник сводок лежит рядом; без него партия всё равно цела
        let old = fs::read(&path).ok();
        if let Some(stats) = crate::journal::encode(&bytes, old.as_deref(), game)
            && let Err(e) = replace(&path.with_extension("stats"), &stats)
        {
            eprintln!("Сводки не записаны: {e}");
        }
        replace(&path, &bytes)
    }

    /// Пустой слот отличается от ошибки чтения. Новая версия не откатывается молча.
    pub fn load(&self, slot: Slot, country: &Country) -> io::Result<Option<Loaded>> {
        let path = self.path(slot);
        let stats = path.with_extension("stats");
        let read = |path: &Path| -> io::Result<Game> {
            let bytes = fs::read(path)?;
            let mut game = decode(&bytes)?;
            validate(&game, country)?;
            crate::journal::restore(&stats, &bytes, &mut game);
            Ok(game)
        };
        match read(&path) {
            Ok(game) => Ok(Some(Loaded {
                game,
                recovered: false,
            })),
            Err(e) if matches!(e.kind(), ErrorKind::InvalidData | ErrorKind::NotFound) => {
                match read(&path.with_added_extension("bak")) {
                    Ok(game) => Ok(Some(Loaded {
                        game,
                        recovered: true,
                    })),
                    Err(err)
                        if err.kind() == ErrorKind::NotFound && e.kind() == ErrorKind::NotFound =>
                    {
                        Ok(None)
                    }
                    Err(err) if err.kind() == ErrorKind::NotFound => Err(e),
                    Err(err) => Err(err),
                }
            }
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy_tasks::TaskPoolBuilder;

    /// Партия версии 2: только сама партия, без репутации и ивентов.
    #[test]
    fn version_two_opens_with_full_reputation_and_is_kept_aside() {
        let country = Country::new(&TaskPoolBuilder::new().num_threads(4).build());
        let game = Game::with_setup(&country, 5, &crate::setup::Setup::default());
        let data = postcard::to_allocvec(&game).unwrap();
        let mut old = MAGIC.to_vec();
        old.extend(OLD.to_le_bytes());
        old.extend(crc32fast::hash(&data).to_le_bytes());
        old.extend(data);
        let dir = std::env::temp_dir().join(format!("di-v2-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (store, slot) = (Store::new(&dir), Slot::FIRST);
        fs::write(store.path(slot), &old).unwrap();

        let mut loaded = store.load(slot, &country).unwrap().unwrap().game;
        assert!(loaded == game);
        let full = |c: &crate::Company| c.affairs == Affairs::default();
        assert!(loaded.world.companies.iter().all(full));
        loaded.world.companies[0].affairs.reputation = 12.0;
        store.save(slot, &loaded, &country).unwrap();
        store.save(slot, &loaded, &country).unwrap();
        // первая копия остаётся, список партий её не путает с партией
        let keep = store.path(slot).with_added_extension("v2");
        assert_eq!(fs::read(keep).unwrap(), old);
        assert_eq!(store.slots().unwrap(), [slot]);
        let again = store.load(slot, &country).unwrap().unwrap().game;
        assert_eq!(again.company().affairs.reputation, 12.0);

        // испорченная репутация не принимается
        loaded.world.companies[0].affairs.reputation = f64::NAN;
        assert!(store.save(slot, &loaded, &country).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
