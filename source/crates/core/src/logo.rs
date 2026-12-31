//! Логотипы компаний. На расчёт они не влияют, поэтому ни в [`Game`](crate::Game), ни в файл партии
//! не входят: лежат рядом, в `slot-N.logos`. Нет файла или он испорчен — логотип стандартный.
//!
//! По сети и на диске логотип — номер готового значка или квадрат точек постоянного размера.
//! Распаковывать нечего, поэтому и картинка с чужого компьютера проверяется одной длиной.

use bevy_tasks::{IoTaskPool, TaskPoolBuilder};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::CompanyId;

/// Сторона своей картинки, точек.
pub const SIDE: usize = 128;
/// Байт в ней: красный, зелёный, синий.
pub const PIXELS: usize = SIDE * SIDE * 3;
/// Готовых значков и цветов.
pub const ICONS: u8 = 12;
pub const COLORS: u8 = 8;
/// Самая длинная запись логотипа.
pub(crate) const MAX_BYTES: usize = PIXELS + 1;
/// Номера компаний больше этого — мусор из файла или сети: своих компаний, ботов и друзей намного меньше.
const MAX_COMPANY: u32 = 256;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Logo {
    Ready {
        icon: u8,
        color: u8,
    },
    /// Точки по строкам сверху вниз, ровно [`PIXELS`] байт.
    Own(Arc<[u8]>),
}

impl Default for Logo {
    fn default() -> Self {
        Self::standard(CompanyId(0))
    }
}

impl Logo {
    /// Пока игрок не выбрал свой: у соседних компаний разные.
    pub fn standard(company: CompanyId) -> Self {
        Self::Ready {
            icon: (company.0 % u32::from(ICONS)) as u8,
            color: (company.0 % u32::from(COLORS)) as u8,
        }
    }

    pub fn own(pixels: Vec<u8>) -> Option<Self> {
        (pixels.len() == PIXELS).then(|| Self::Own(pixels.into()))
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        match self {
            Self::Ready { icon, color } => vec![0, *icon, *color],
            Self::Own(pixels) => [&[1], &**pixels].concat(),
        }
    }

    /// `None` — запись негодная.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        match bytes {
            &[0, icon, color] if icon < ICONS && color < COLORS => {
                Some(Self::Ready { icon, color })
            }
            [1, pixels @ ..] => Self::own(pixels.to_vec()),
            _ => None,
        }
    }
}

/// Логотипы партии по компаниям.
pub type List = BTreeMap<CompanyId, Logo>;

/// Логотипы из файла; непонятные пропускаются.
pub fn read(path: &Path) -> List {
    let most = u64::from(MAX_COMPANY) * (MAX_BYTES as u64 + 16);
    let file = std::fs::metadata(path).ok().filter(|m| m.len() <= most);
    let bytes = file.and_then(|_| std::fs::read(path).ok());
    let list = bytes.and_then(|b| postcard::from_bytes::<Vec<(CompanyId, Vec<u8>)>>(&b).ok());
    let known = list.unwrap_or_default().into_iter();
    known
        .filter(|(id, _)| id.0 < MAX_COMPANY)
        .filter_map(|(id, bytes)| Some((id, Logo::read(&bytes)?)))
        .collect()
}

/// Логотипы открытой партии: их меняет окно и сервер, читают окно и рассылка друзьям.
#[derive(Default)]
pub struct Logos {
    list: Mutex<Versions>,
    /// Где хранить; у гостя логотипы хранит хозяин.
    file: Option<PathBuf>,
    /// Какая версия уже на диске. Замок держится всю запись: последней ложится последняя версия.
    written: Mutex<u64>,
}

#[derive(Default)]
struct Versions {
    last: u64,
    /// Логотип и версия, в которой он появился.
    logos: BTreeMap<CompanyId, (u64, Logo)>,
}

impl Logos {
    pub(crate) fn stored(file: PathBuf) -> Self {
        Self {
            file: Some(file),
            ..Self::default()
        }
    }

    /// Прочитать файл. То, что игрок успел выбрать раньше, остаётся.
    pub(crate) fn load(&self) {
        let Some(file) = &self.file else { return };
        let old = read(file);
        let mut list = self.list.lock().unwrap();
        for (id, logo) in old {
            let version = list.last + 1;
            list.logos.entry(id).or_insert((version, logo));
        }
        list.last += 1;
        let untouched = list.last == 1;
        drop(list);
        if untouched {
            *self.written.lock().unwrap() = 1;
        }
    }

    pub fn get(&self, company: CompanyId) -> Logo {
        self.chosen(company)
            .unwrap_or_else(|| Logo::standard(company))
    }

    /// `None` — игрок ещё ничего не выбирал.
    pub fn chosen(&self, company: CompanyId) -> Option<Logo> {
        let list = self.list.lock().unwrap();
        list.logos.get(&company).map(|(_, logo)| logo.clone())
    }

    /// Растёт с каждым изменением.
    pub fn version(&self) -> u64 {
        self.list.lock().unwrap().last
    }

    /// Изменения после версии `seen` и новая версия.
    pub(crate) fn since(&self, seen: u64) -> (u64, Vec<(CompanyId, Logo)>) {
        let list = self.list.lock().unwrap();
        let new = list
            .logos
            .iter()
            .filter(|(_, (version, _))| *version > seen);
        let new = new.map(|(id, (_, logo))| (*id, logo.clone())).collect();
        (list.last, new)
    }

    /// Сменить логотип и записать его в фоне.
    pub fn set(self: &Arc<Self>, company: CompanyId, logo: Logo) {
        let mut list = self.list.lock().unwrap();
        let same = list
            .logos
            .get(&company)
            .is_some_and(|(_, old)| *old == logo);
        if same || company.0 >= MAX_COMPANY {
            return;
        }
        list.last += 1;
        let version = list.last;
        list.logos.insert(company, (version, logo));
        drop(list);
        if self.file.is_some() {
            let own = self.clone();
            let pool = IoTaskPool::get_or_init(|| TaskPoolBuilder::new().num_threads(1).build());
            pool.spawn(async move { own.write() }).detach();
        }
    }

    /// Записать, если есть что.
    pub(crate) fn write(&self) {
        let Some(file) = &self.file else { return };
        let mut written = self.written.lock().unwrap();
        let (version, logos) = self.since(0);
        if *written == version {
            return;
        }
        let list: Vec<_> = logos.iter().map(|(id, l)| (id, l.to_bytes())).collect();
        let saved = postcard::to_allocvec(&list)
            .map_err(io::Error::other)
            .and_then(|bytes| {
                std::fs::create_dir_all(file.parent().unwrap_or(file))?;
                crate::save::replace(file, &bytes)
            });
        match saved {
            Ok(()) => *written = version,
            Err(e) => eprintln!("Логотипы не записаны: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own(byte: u8) -> Logo {
        Logo::own(vec![byte; PIXELS]).unwrap()
    }

    #[test]
    fn only_exact_records_are_read() {
        for logo in [own(7), Logo::default(), Logo::standard(CompanyId(99))] {
            let bytes = logo.to_bytes();
            assert_eq!(Logo::read(&bytes), Some(logo));
            assert_eq!(Logo::read(&bytes[..bytes.len() - 1]), None);
            assert_eq!(Logo::read(&[&bytes[..], &[0]].concat()), None);
        }
        let png = b"\x89PNG\r\n\x1a\n";
        for bad in [&[][..], &[0, ICONS, 0], &[0, 0, COLORS], &[2, 0, 0], png] {
            assert_eq!(Logo::read(bad), None);
        }
        assert_eq!(Logo::own(vec![0; PIXELS * 2]), None);
    }

    #[test]
    fn logos_live_beside_the_game_and_a_broken_file_is_harmless() {
        let dir = std::env::temp_dir().join(format!("di-logos-{}", std::process::id()));
        let file = dir.join("slot-3.logos");
        let logos = Arc::new(Logos::stored(file.clone()));
        logos.set(CompanyId(0), own(1));
        logos.set(CompanyId(0), own(2));
        logos.set(CompanyId(20), own(3));
        logos.set(CompanyId(u32::MAX), own(4));
        logos.write();
        let again = Logos::stored(file.clone());
        again.load();
        assert_eq!(again.get(CompanyId(0)), own(2));
        assert_eq!(again.get(CompanyId(20)), own(3));
        assert_eq!(again.get(CompanyId(5)), Logo::standard(CompanyId(5)));
        assert_eq!(again.since(0).1.len(), 2);
        assert_eq!(again.since(again.version()).1, []);

        // один негодный логотип не портит остальные
        let mixed = vec![
            (CompanyId(1), vec![9, 9, 9]),
            (CompanyId(2), own(5).to_bytes()),
            (CompanyId(u32::MAX), own(6).to_bytes()),
        ];
        std::fs::write(&file, postcard::to_allocvec(&mixed).unwrap()).unwrap();
        assert_eq!(read(&file), List::from([(CompanyId(2), own(5))]));
        for broken in [&b"\xff\xff\xff\xff\xff"[..], b"", b"\x89PNG"] {
            std::fs::write(&file, broken).unwrap();
            assert_eq!(read(&file), List::new());
        }
        // хранить негде: у гостя
        let guest = Arc::new(Logos::default());
        guest.set(CompanyId(1), own(1));
        guest.write();
        std::fs::remove_dir_all(dir).unwrap();
    }
}
