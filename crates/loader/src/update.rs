//! Скачать, проверить и подменить файлы игры так, чтобы обрыв в любом месте её не сломал.
//!
//! Всё новое собирается в папке `.update` внутри папки игры. Сама игра меняется только в `swap`:
//! прежние файлы переезжают в `.update/old`, новые встают на их место. Пока `old` существует,
//! подмена не закончена, и следующий запуск вернёт прежнюю версию (`rollback`).

use crate::sys::{Sha256, Site, file_version};
use std::{
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    thread::sleep,
    time::Duration,
};

pub const GAME: &str = "denezhnaya-imperiya.exe";
const LAUNCHER: &str = "Денежная империя.exe";
const CATALOG: &str = "assets/models/catalog.json";
const ARCHIVE: &str = "denezhnaya-imperiya-windows.zip";
const LATEST: &str = "latest.txt";
const WORK: &str = ".update";
/// Этого в папке игры загрузчик не меняет, даже если оно окажется в архиве.
const PLAYER: [&str; 3] = ["saves", "saves.txt", "screenshots"];

const SHARING_VIOLATION: i32 = 32;

pub type Version = [u16; 4];

pub fn parse_version(text: &str) -> Option<Version> {
    let mut version = [0; 4];
    let mut parts = text.split('.');
    for slot in &mut version {
        match parts.next() {
            Some(part) => *slot = part.parse().ok()?,
            None => break,
        }
    }
    parts.next().is_none().then_some(version)
}

pub fn show_version(version: Version) -> String {
    let [a, b, c, _] = version;
    format!("{a}.{b}.{c}")
}

/// Строка `latest.txt`: «0.3.0 127079001 533b5e…» — версия, размер архива и его sha256.
#[derive(Debug, PartialEq)]
pub struct Release {
    pub version: Version,
    pub size: u64,
    pub sha256: [u8; 32],
}

fn parse_release(text: &str) -> Option<Release> {
    let mut words = text.trim_start_matches('\u{feff}').split_whitespace();
    let version = parse_version(words.next()?)?;
    let size = words.next()?.parse().ok()?;
    let hex = words.next()?;
    if hex.len() != 64 || !hex.is_ascii() || words.next().is_some() {
        return None;
    }
    let mut sha256 = [0; 32];
    for (i, byte) in sha256.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(Release {
        version,
        size,
        sha256,
    })
}

pub fn latest(site: &Site) -> Result<Release, String> {
    let mut text = String::new();
    site.open(LATEST)?
        .take(1024)
        .read_to_string(&mut text)
        .map_err(|_| BROKEN)?;
    parse_release(&text).ok_or_else(|| "Сервер прислал непонятный ответ о версии игры.".into())
}

pub enum Stage {
    Download(u64),
    Unpack(f32),
    Swap,
}

const BROKEN: &str = "Связь прервалась, файл скачался не до конца.";

/// Игра ли лежит в этой папке. Одного exe мало: его мог удалить антивирус.
pub fn is_game(dir: &Path) -> bool {
    [GAME, LAUNCHER, "assets/LICENSES.md", CATALOG]
        .iter()
        .any(|file| dir.join(file).is_file())
}

/// Версия целой установленной игры.
pub fn installed(dir: &Path) -> Option<Version> {
    if dir.join(WORK).join("old").exists() || !dir.join(CATALOG).is_file() {
        return None;
    }
    file_version(&dir.join(GAME))
}

/// Заканчивает то, что оборвалось в прошлый раз: возвращает прежнюю версию.
pub fn repair(dir: &Path) -> Result<(), String> {
    if !dir.join(WORK).join("old").exists() {
        return Ok(());
    }
    let _lock = lock(dir)?;
    rollback(dir)
}

pub fn update(
    dir: &Path,
    site: &Site,
    release: &Release,
    report: &mut dyn FnMut(Stage),
) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| explain(&e))?;
    let _lock = lock(dir)?;
    rollback(dir)?;
    if !is_game(dir) && holds_strange_files(dir) {
        return Err(format!(
            "В папке {} лежат чужие файлы. Уберите их или переложите загрузчик в другое место.",
            dir.display()
        ));
    }
    check_closed(dir)?;

    let work = dir.join(WORK);
    remove(&work).map_err(|e| explain(&e))?;
    fs::create_dir(&work).map_err(|e| explain(&e))?;
    let result = (|| {
        let archive = work.join("game.zip");
        download(site, release, &archive, report)?;
        let new = work.join("new");
        unpack(&archive, &new, report)?;
        if !new.join(CATALOG).is_file() || file_version(&new.join(GAME)) != Some(release.version) {
            return Err("В архиве не та версия игры. Попробуйте позже.".into());
        }
        report(Stage::Swap);
        check_closed(dir)?;
        swap(dir)
    })();
    // Пока подмена не закончена и не отменена, `.update` нужна для возврата прежней версии.
    if !work.join("old").exists() {
        let _ = remove(&work);
    }
    result
}

fn download(
    site: &Site,
    release: &Release,
    to: &Path,
    report: &mut dyn FnMut(Stage),
) -> Result<(), String> {
    let mut body = site.open(ARCHIVE)?;
    let mut file = File::create(to).map_err(|e| explain(&e))?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 256 * 1024];
    let mut done = 0;
    loop {
        report(Stage::Download(done));
        let read = body.read(&mut buffer).map_err(|_| BROKEN)?;
        if read == 0 {
            break;
        }
        done += read as u64;
        if done > release.size {
            break;
        }
        hash.update(&buffer[..read]);
        file.write_all(&buffer[..read]).map_err(|e| explain(&e))?;
    }
    if done < release.size {
        return Err(BROKEN.into());
    }
    if done > release.size || hash.finish() != release.sha256 {
        return Err("Скачанный файл не прошёл проверку, поэтому он не установлен.".into());
    }
    Ok(())
}

/// Путь внутри папки распаковки или `None`, если имя ведёт наружу или Windows прочтёт его иначе.
fn safe_path(name: &str) -> Option<PathBuf> {
    let name = name.replace('\\', "/");
    let parts = name.strip_suffix('/').unwrap_or(&name).split('/');
    let mut path = PathBuf::new();
    for part in parts {
        // «..», «.», «saves.» и «saves » — последние две Windows откроет как «saves».
        let bad = part.is_empty()
            || part.ends_with(['.', ' '])
            || part.contains(|c: char| c.is_control() || r#":*?"<>|"#.contains(c));
        if bad {
            return None;
        }
        path.push(part);
    }
    Some(path)
}

fn is_players(path: &Path) -> bool {
    let top = path.iter().next().unwrap_or_default().to_string_lossy();
    top.eq_ignore_ascii_case(WORK) || PLAYER.iter().any(|name| top.eq_ignore_ascii_case(name))
}

fn unpack(archive: &Path, to: &Path, report: &mut dyn FnMut(Stage)) -> Result<(), String> {
    let damaged = |_| "Архив с игрой повреждён.".to_string();
    let file = File::open(archive).map_err(|e| explain(&e))?;
    let mut zip = zip::ZipArchive::new(io::BufReader::new(file)).map_err(damaged)?;
    for i in 0..zip.len() {
        report(Stage::Unpack(i as f32 / zip.len() as f32));
        let mut entry = zip.by_index(i).map_err(damaged)?;
        let name = entry.name().map_err(damaged)?.into_owned();
        let path = safe_path(&name).ok_or_else(|| format!("В архиве опасное имя файла: {name}"))?;
        if is_players(&path) {
            continue;
        }
        let target = to.join(path);
        let write = |entry: &mut dyn Read| {
            if name.ends_with(['/', '\\']) {
                return fs::create_dir_all(&target);
            }
            fs::create_dir_all(target.parent().unwrap_or(to))?;
            io::copy(entry, &mut File::create(&target)?).map(drop)
        };
        write(&mut entry).map_err(|e| explain(&e))?;
    }
    Ok(())
}

/// Меняет только то, что есть в архиве; остальное в папке игры остаётся.
fn swap(dir: &Path) -> Result<(), String> {
    let work = dir.join(WORK);
    let (new, old) = (work.join("new"), work.join("old"));
    let replace = || -> io::Result<()> {
        let mut names: Vec<OsString> = fs::read_dir(&new)?
            .map(|entry| Ok(entry?.file_name()))
            .collect::<io::Result<_>>()?;
        // Игра последней: пока её версия прежняя, обновление не считается сделанным.
        names.sort_by_key(|name| name == GAME);
        fs::create_dir(&old)?;
        for name in names {
            let place = dir.join(&name);
            if place.exists() {
                rename(&place, &old.join(&name))?;
            }
            rename(&new.join(&name), &place)?;
        }
        // Одно переименование — и обновление закончено; удалять прежнее можно не спеша.
        rename(&old, &work.join("trash"))
    };
    replace().map_err(|error| match rollback(dir) {
        Ok(()) => explain(&error),
        Err(again) => again,
    })
}

fn rollback(dir: &Path) -> Result<(), String> {
    let old = dir.join(WORK).join("old");
    if !old.exists() {
        return Ok(());
    }
    check_closed(dir)?;
    let restore = || -> io::Result<()> {
        for entry in fs::read_dir(&old)? {
            let entry = entry?;
            let place = dir.join(entry.file_name());
            remove(&place)?;
            rename(&entry.path(), &place)?;
        }
        fs::remove_dir(&old)
    };
    restore().map_err(|e| explain(&e))
}

/// Антивирус на мгновение держит только что записанные файлы, поэтому попыток несколько.
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    for _ in 0..10 {
        if fs::rename(from, to).is_ok() {
            return Ok(());
        }
        sleep(Duration::from_millis(200));
    }
    fs::rename(from, to)
}

fn remove(path: &Path) -> io::Result<()> {
    let result = if path.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    match result {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// Запущенный exe Windows переименовать даёт, а открыть на запись — нет: по этому и видно, что
/// игра открыта.
fn check_closed(dir: &Path) -> Result<(), String> {
    for name in [GAME, LAUNCHER] {
        match OpenOptions::new().write(true).open(dir.join(name)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(explain(&e)),
            _ => {}
        }
    }
    Ok(())
}

/// Второй загрузчик в той же папке ждёт. Файл-замок исчезает сам, даже если загрузчик убили.
fn lock(dir: &Path) -> Result<File, String> {
    const DELETE_ON_CLOSE: u32 = 0x0400_0000;
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .custom_flags(DELETE_ON_CLOSE)
        .open(dir.join(".update.lock"))
        .map_err(|e| match e.raw_os_error() {
            Some(SHARING_VIOLATION) => "Игру уже обновляет другой загрузчик. Подождите его.".into(),
            _ => explain(&e),
        })
}

fn holds_strange_files(dir: &Path) -> bool {
    fs::read_dir(dir).is_ok_and(|mut entries| {
        entries.any(|entry| {
            entry.is_ok_and(|e| {
                e.file_name() != ".update.lock" && !is_players(Path::new(&e.file_name()))
            })
        })
    })
}

/// Ошибка диска простыми словами.
fn explain(error: &io::Error) -> String {
    match error.kind() {
        _ if error.raw_os_error() == Some(SHARING_VIOLATION) => {
            "Файлы игры заняты. Закройте игру и повторите.".into()
        }
        io::ErrorKind::StorageFull => "На диске не хватает места.".into(),
        io::ErrorKind::PermissionDenied => "Windows не даёт менять файлы игры. Закройте игру и \
             её папку, а если не поможет — переложите загрузчик, например, на рабочий стол."
            .into(),
        _ => format!("Не получилось записать файлы игры: {error}"),
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
