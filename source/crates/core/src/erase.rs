//! Удаление сохранённой партии: какие файлы ей принадлежат и не открыта ли она.

use di_lang::{Key, Phrase, phrase};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};

use crate::save::{Slot, Store};

/// Окончания файлов партии после `slot-N.`; ещё бывают `di.v2`, `di.v4` и дальше — копии от прежних
/// версий игры. Недописанные файлы кончаются на `.tmp`.
const PARTS: [&str; 5] = ["di", "di.bak", "stats", "logos", LOCK];
const LOCK: &str = "lock";

/// Файл партии `slot`, а не соседней и не чужой: имя совпадает целиком.
fn belongs(name: &str, slot: Slot) -> bool {
    let rest = name.strip_prefix(&format!("slot-{}.", slot.number()));
    let Some(part) = rest.map(|r| r.strip_suffix(".tmp").unwrap_or(r)) else {
        return false;
    };
    let old = part.strip_prefix("di.v");
    let digits = |v: &str| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit());
    PARTS.contains(&part) || old.is_some_and(digits)
}

/// Партия открыта, пока это живо: другое окно игры её не удалит.
pub struct Hold {
    file: Option<File>,
    path: PathBuf,
}

impl Drop for Hold {
    fn drop(&mut self) {
        let Some(file) = self.file.take() else { return };
        // последний закрывший убирает за собой
        if file.unlock().is_ok() && file.try_lock().is_ok() {
            let _ = fs::remove_file(&self.path);
        }
    }
}

impl Store {
    fn lock_path(&self, slot: Slot) -> PathBuf {
        self.path(slot).with_extension(LOCK)
    }

    fn lock_file(&self, slot: Slot) -> Result<File> {
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        options.open(self.lock_path(slot))
    }

    /// Отметить партию открытой. Не вышло — играть это не мешает.
    pub(crate) fn hold(&self, slot: Slot) -> Hold {
        let path = self.lock_path(slot);
        let file = fs::create_dir_all(path.parent().unwrap_or(&path))
            .and_then(|()| self.lock_file(slot))
            .ok()
            .filter(|f| f.try_lock_shared().is_ok());
        Hold { file, path }
    }

    /// Файлы партии `slot` и только они.
    pub fn files(&self, slot: Slot) -> Result<Vec<PathBuf>> {
        let any = self.path(slot);
        let folder = any.parent().unwrap_or(Path::new("."));
        let mut files = Vec::new();
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            let own = entry.file_name().to_str().is_some_and(|n| belongs(n, slot));
            if own && entry.file_type()?.is_file() {
                files.push(entry.path());
            }
        }
        files.sort();
        Ok(files)
    }

    /// Удалить партию. Сначала проверяется, что она закрыта и все файлы доступны, и только потом
    /// `remove` убирает их разом: в корзину или насовсем.
    pub fn delete(&self, slot: Slot, remove: impl FnOnce(&[PathBuf]) -> Result<()>) -> Result<()> {
        let lock = self.lock_file(slot)?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                let open = Key("Партия открыта в другом окне игры. Сначала закройте её там");
                return Err(Error::new(ErrorKind::ResourceBusy, Phrase::from(open)));
            }
            Err(TryLockError::Error(e)) => return Err(e),
        }
        let own_lock = self.lock_path(slot);
        let games = || -> Result<Vec<PathBuf>> {
            let mut files = self.files(slot)?;
            files.retain(|f| *f != own_lock);
            Ok(files)
        };
        let done = (|| {
            let files = games()?;
            for file in &files {
                removable(file).map_err(|e| {
                    let file = file.file_name().unwrap_or_default().to_string_lossy();
                    let file = file.into_owned();
                    Error::new(e.kind(), phrase!("Файл {file}: {reason}", file, reason = e))
                })?;
            }
            if !files.is_empty() {
                remove(&files)?;
            }
            match games()?.len() {
                0 => Ok(()),
                left => Err(Error::other(phrase!("Осталось файлов: {left}", left))),
            }
        })();
        drop(lock);
        let _ = fs::remove_file(own_lock);
        done
    }
}

/// Файл можно удалить: у него нет запрета, и его не держит другая программа.
#[cfg(windows)]
fn removable(file: &Path) -> Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    const DELETE: u32 = 0x0001_0000;
    let mut options = OpenOptions::new();
    options.access_mode(DELETE).open(file).map(drop)
}

#[cfg(not(windows))]
fn removable(_: &Path) -> Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    const OWN: [&str; 10] = [
        "slot-1.di",
        "slot-1.di.bak",
        "slot-1.di.tmp",
        "slot-1.di.bak.tmp",
        "slot-1.di.v2",
        "slot-1.di.v12.tmp",
        "slot-1.stats",
        "slot-1.stats.tmp",
        "slot-1.logos",
        "slot-1.lock",
    ];
    const OTHER: [&str; 14] = [
        "slot-11.di",
        "slot-11.stats",
        "slot-2.di",
        "slot-2.di.bak",
        "slot-2.logos",
        "slot-01.di",
        "slot-1.di.v",
        "slot-1.di.v2 — копия",
        "slot-1.di.old",
        "slot-1.txt",
        "slot-1",
        "display.json",
        "network.json",
        "company.json",
    ];

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("di-erase-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("slot-1.di.v3")).unwrap();
        fs::create_dir_all(dir.join("backup-v1")).unwrap();
        fs::write(dir.join("backup-v1/slot-1.di"), "копия игрока").unwrap();
        for file in OWN.iter().chain(&OTHER) {
            fs::write(dir.join(file), file).unwrap();
        }
        dir
    }

    /// Все файлы папки с содержимым.
    fn contents(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut all = BTreeMap::new();
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                all.extend(contents(&path));
                all.insert(path, Vec::new());
            } else {
                all.insert(path.clone(), fs::read(path).unwrap());
            }
        }
        all
    }

    fn erase(files: &[PathBuf]) -> Result<()> {
        files.iter().try_for_each(fs::remove_file)
    }

    #[test]
    fn deleting_takes_the_whole_game_and_nothing_else() {
        let dir = folder("all");
        let (store, slot) = (Store::new(&dir), Slot::FIRST);
        let mut expected = contents(&dir);
        for file in OWN {
            assert!(expected.remove(&dir.join(file)).is_some());
        }
        store.delete(slot, erase).unwrap();
        assert!(contents(&dir) == expected);
        // второй раз удалять нечего
        store.delete(slot, |_| panic!("файлов уже нет")).unwrap();
        assert!(contents(&dir) == expected);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_open_game_stays_until_every_window_closes_it() {
        let dir = folder("open");
        let (store, slot) = (Store::new(&dir), Slot::FIRST);
        let before = contents(&dir);
        let refuse = || {
            let refused = store.delete(slot, |_| panic!("партия открыта"));
            assert_eq!(refused.unwrap_err().kind(), ErrorKind::ResourceBusy);
        };
        let (first, second) = (store.hold(slot), store.hold(slot));
        refuse();
        drop(first);
        refuse();
        for (file, bytes) in &before {
            if !file.ends_with("slot-1.lock") && file.is_file() {
                assert_eq!(&fs::read(file).unwrap(), bytes);
            }
        }
        // соседняя партия при этом свободна
        store.delete(Slot::from_number(2).unwrap(), erase).unwrap();
        drop(second);
        assert!(!dir.join("slot-1.lock").exists());
        store.delete(slot, erase).unwrap();
        assert!(store.files(slot).unwrap().is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_failure_is_reported() {
        let dir = folder("fail");
        let store = Store::new(&dir);
        let refused = store.delete(Slot::FIRST, |_| Err(ErrorKind::PermissionDenied.into()));
        assert_eq!(refused.unwrap_err().kind(), ErrorKind::PermissionDenied);
        // корзина ответила «готово», а файлы на месте
        assert!(store.delete(Slot::FIRST, |_| Ok(())).is_err());
        assert!(store.path(Slot::FIRST).exists());
        fs::remove_dir_all(dir).unwrap();
        // папки партий нет вовсе
        assert!(store.delete(Slot::FIRST, erase).is_err());
    }

    /// Один занятый файл — ни один не удалён.
    #[cfg(windows)]
    #[test]
    fn a_busy_file_keeps_the_whole_game() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = folder("busy");
        let store = Store::new(&dir);
        let mut options = OpenOptions::new();
        let busy = options.read(true).share_mode(1);
        let busy = busy.open(dir.join("slot-1.stats")).unwrap();
        let refused = store.delete(Slot::FIRST, |_| panic!("файл занят"));
        let reason = Phrase::from(refused.unwrap_err()).ru();
        assert!(reason.contains("slot-1.stats"), "{reason}");
        for file in OWN.iter().filter(|f| !f.ends_with("lock")) {
            assert!(dir.join(file).exists(), "{file}");
        }
        drop(busy);
        store.delete(Slot::FIRST, erase).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }
}
