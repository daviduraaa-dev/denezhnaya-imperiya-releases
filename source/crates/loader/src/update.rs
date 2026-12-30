//! Скачать, проверить и подменить файлы игры так, чтобы обрыв в любом месте её не сломал.
//!
//! Всё новое собирается в папке `.update` внутри папки игры. Сама игра меняется только в `swap`:
//! прежние файлы переезжают в `.update/old`, новые встают на их место. Пока `old` существует,
//! подмена не закончена, и следующий запуск вернёт прежнюю версию (`rollback`).

use crate::sys::{Sha256, Site, file_version};
use di_lang::{Key, Phrase, num, phrase};
use std::{
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, Write},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    thread::sleep,
    time::{Duration, Instant},
};

/// Единственная настройка: папка на сервере, где лежат файлы выпуска (`tools/release.ps1`).
/// Для проверки её можно подменить при сборке: `LOADER_ADDRESS=http://127.0.0.1:8000/`.
const ADDRESS: &str = match option_env!("LOADER_ADDRESS") {
    Some(address) => address,
    None => {
        "https://github.com/daviduraaa-dev/denezhnaya-imperiya-releases/releases/latest/download/"
    }
};

pub fn site() -> Result<Site, Phrase> {
    Site::parse(ADDRESS).ok_or_else(|| Key("Адрес сервера записан неверно.").into())
}

pub const GAME: &str = "denezhnaya-imperiya.exe";
// без перевода: имя файла
pub const LAUNCHER: &str = "Денежная империя.exe";
const CATALOG: &str = "assets/models/catalog.json";
const ARCHIVE: &str = "denezhnaya-imperiya-windows.zip";
const LATEST: &str = "latest.txt";
const CHANGES: &str = "changes.txt";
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
/// Так же записан сам загрузчик в `loader.txt`. Добавлять слова нельзя: загрузчик 1.0.0 из выпуска
/// 0.2.0 такую строку отвергнет, поэтому всё новое лежит в отдельных файлах.
#[derive(Clone, Debug, PartialEq)]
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

pub fn latest(site: &Site) -> Result<Release, Phrase> {
    read_release(site, LATEST)
}

pub(crate) fn read_release(site: &Site, file: &str) -> Result<Release, Phrase> {
    parse_release(&read_text(site, file)?)
        .ok_or_else(|| Key("Сервер прислал непонятный ответ о новой версии.").into())
}

fn read_text(site: &Site, file: &str) -> Result<String, Phrase> {
    let mut text = String::new();
    site.open(file, 0)?
        .take(16 * 1024)
        .read_to_string(&mut text)
        .map_err(|_| Key("Связь с сервером прервалась."))?;
    Ok(text)
}

/// Список изменений: первая строка — версия, дальше по пункту на строку.
pub fn parse_changes(text: &str) -> Option<(Version, Vec<String>)> {
    let mut lines = text.trim_start_matches('\u{feff}').lines().map(str::trim);
    let version = parse_version(lines.next()?)?;
    let lines = lines
        .filter(|line| !line.is_empty())
        // Столько помещается в окно лаунчера; `tools/release.ps1` проверяет то же самое.
        .take(7)
        .map(|line| line.chars().filter(|c| !c.is_control()).take(110).collect());
    Some((version, lines.collect()))
}

/// Что нового в этой версии. Без списка обновиться всё равно можно, поэтому ошибка — пустой список.
pub fn changes(site: &Site, version: Version) -> Vec<String> {
    read_text(site, CHANGES)
        .ok()
        .and_then(|text| parse_changes(&text))
        .filter(|(of, _)| *of == version)
        .map_or(Vec::new(), |(_, lines)| lines)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage {
    Download(u64),
    Unpack(f32),
    Swap,
}

/// Сообщает о ходе; ответ `false` прекращает обновление. После `Swap` прекратить уже нельзя.
pub type Report<'a> = &'a mut dyn FnMut(Stage) -> bool;

/// «45 из 127 МБ» и скорость за последнюю секунду.
#[derive(Default)]
pub struct Meter {
    mark: Option<(Instant, u64)>,
    speed: Phrase,
}

impl Meter {
    pub fn text(&mut self, done: u64, total: u64) -> Phrase {
        // Отсчёт от первого замера: продолженная загрузка начинается не с нуля.
        let (since, before) = *self.mark.get_or_insert_with(|| (Instant::now(), done));
        let seconds = since.elapsed().as_secs_f64();
        if seconds >= 1. {
            let speed = megabytes(done.saturating_sub(before)) / seconds;
            self.speed = phrase!("\n{speed} МБ/с", speed = num(speed, 1).comma());
            self.mark = Some((Instant::now(), done));
        }
        let (done, total) = (megabytes(done), megabytes(total));
        phrase!(
            "{done} из {total} МБ",
            done = num(done, 0),
            total = num(total, 0)
        )
        .then(self.speed.clone())
    }
}

pub fn megabytes(bytes: u64) -> f64 {
    bytes as f64 / 1e6
}

const CANCELLED: Key = Key("Загрузка остановлена.");
const BROKEN: Key = Key("Связь прервалась. Повторите: загрузка продолжится с того же места.");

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
/// `true` — файлы игры, в том числе лаунчер, сейчас сменились.
pub fn repair(dir: &Path) -> Result<bool, Phrase> {
    if !dir.join(WORK).join("old").exists() {
        return Ok(false);
    }
    let _lock = lock(dir)?;
    rollback(dir)?;
    Ok(true)
}

/// Убирает за обновлением прежнюю версию: лаунчер не может удалить сам себя, это делает новый.
pub fn tidy(dir: &Path) {
    let work = dir.join(WORK);
    if !work.exists() {
        return;
    }
    for _ in 0..20 {
        let Ok(_lock) = lock(dir) else { return };
        // Недокачанный архив нужен, чтобы продолжить; `old` — чтобы вернуть прежнюю версию.
        let done = work.join("old").exists()
            || (remove(&work.join("new")).is_ok() && remove(&work.join("trash")).is_ok());
        let _ = fs::remove_dir(&work);
        if done {
            return;
        }
        drop(_lock);
        sleep(Duration::from_millis(200));
    }
}

pub fn update(dir: &Path, site: &Site, release: &Release, report: Report) -> Result<(), Phrase> {
    fs::create_dir_all(dir).map_err(|e| explain(&e))?;
    let _lock = lock(dir)?;
    rollback(dir)?;
    // Пока ждали, игру мог обновить другой загрузчик или лаунчер.
    if installed(dir) >= Some(release.version) {
        return Ok(());
    }
    if !is_game(dir) && holds_strange_files(dir) {
        return Err(phrase!(
            "В папке {folder} лежат чужие файлы. Уберите их или выберите для игры другое место.",
            folder = dir.display().to_string()
        ));
    }
    check_closed(dir)?;

    let work = dir.join(WORK);
    // В имени — сумма: недокачанный архив другого выпуска продолжать нельзя.
    let name = format!("{}.zip", hex(&release.sha256));
    let archive = work.join(&name);
    fs::create_dir_all(&work)
        .and_then(|()| clear(&work, &name))
        .map_err(|e| explain(&e))?;
    let result = (|| {
        download(site, ARCHIVE, release, &archive, report)?;
        let new = work.join("new");
        unpack(&archive, &new, release, report)?;
        check_closed(dir)?;
        if !report(Stage::Swap) {
            return Err(CANCELLED.into());
        }
        swap(dir)
    })();
    // Пока подмена не закончена и не отменена, `.update` нужна для возврата прежней версии.
    if !work.join("old").exists() {
        // Скачанное остаётся: повтор продолжит с того же места.
        let _ = match result {
            Ok(()) => remove(&work),
            Err(_) => clear(&work, &name).and_then(|()| fs::remove_dir(&work)),
        };
    }
    result
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn clear(work: &Path, keep: &str) -> io::Result<()> {
    for entry in fs::read_dir(work)? {
        let entry = entry?;
        if entry.file_name() != keep {
            remove(&entry.path())?;
        }
    }
    Ok(())
}

/// Скачивает файл или продолжает скачанный раньше кусок. Сумма всегда считается по всему файлу.
pub(crate) fn download(
    site: &Site,
    name: &str,
    release: &Release,
    to: &Path,
    report: Report,
) -> Result<(), Phrase> {
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(to)
        .map_err(|e| explain(&e))?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 256 * 1024];
    let mut done = 0;
    loop {
        let read = file.read(&mut buffer).map_err(|e| explain(&e))?;
        if read == 0 {
            break;
        }
        hash.update(&buffer[..read]);
        done += read as u64;
    }
    if done < release.size {
        let mut body = site.open(name, done)?;
        if body.from != done {
            file.set_len(0)
                .and_then(|()| file.rewind())
                .map_err(|e| explain(&e))?;
            hash = Sha256::new();
            done = 0;
        }
        loop {
            if !report(Stage::Download(done)) {
                return Err(CANCELLED.into());
            }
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
    }
    file.sync_all().map_err(|e| explain(&e))?;
    drop(file);
    if done > release.size || hash.finish() != release.sha256 {
        let _ = remove(to);
        return Err(Key("Скачанный файл не прошёл проверку, поэтому он не установлен.").into());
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

fn unpack(archive: &Path, to: &Path, release: &Release, report: Report) -> Result<(), Phrase> {
    let damaged = |_| Phrase::from(Key("Архив с игрой повреждён."));
    let file = File::open(archive).map_err(|e| explain(&e))?;
    let mut zip = zip::ZipArchive::new(io::BufReader::new(file)).map_err(damaged)?;
    for i in 0..zip.len() {
        if !report(Stage::Unpack(i as f32 / zip.len() as f32)) {
            return Err(CANCELLED.into());
        }
        let mut entry = zip.by_index(i).map_err(damaged)?;
        let name = entry.name().map_err(damaged)?.into_owned();
        let path = safe_path(&name)
            .ok_or_else(|| phrase!("В архиве опасное имя файла: {name}", name = &name))?;
        if is_players(&path) {
            continue;
        }
        let target = to.join(path);
        let write = |entry: &mut dyn Read| {
            if name.ends_with(['/', '\\']) {
                return fs::create_dir_all(&target);
            }
            fs::create_dir_all(target.parent().unwrap_or(to))?;
            let mut file = File::create(&target)?;
            io::copy(entry, &mut file)?;
            // Прежнюю версию сотрём сразу после подмены: новая к тому времени должна быть на диске.
            file.sync_all()
        };
        write(&mut entry).map_err(|e| explain(&e))?;
    }
    if !to.join(CATALOG).is_file() || file_version(&to.join(GAME)) != Some(release.version) {
        return Err(Key("В архиве не та версия игры. Попробуйте позже.").into());
    }
    Ok(())
}

/// Меняет только то, что есть в архиве; остальное в папке игры остаётся.
fn swap(dir: &Path) -> Result<(), Phrase> {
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

fn rollback(dir: &Path) -> Result<(), Phrase> {
    let work = dir.join(WORK);
    let old = work.join("old");
    if !old.exists() {
        return Ok(());
    }
    check_closed(dir)?;
    let restore = || -> io::Result<()> {
        for entry in fs::read_dir(&old)? {
            let entry = entry?;
            let place = dir.join(entry.file_name());
            // Новый лаунчер, запущенный посреди подмены, себя удалить не может, а отодвинуть — да.
            if remove(&place).is_err() {
                rename(&place, &work.join("trash"))?;
            }
            rename(&entry.path(), &place)?;
        }
        fs::remove_dir(&old)
    };
    restore().map_err(|e| explain(&e))
}

/// Антивирус на мгновение держит только что записанные файлы, поэтому попыток несколько.
pub(crate) fn rename(from: &Path, to: &Path) -> io::Result<()> {
    for _ in 0..10 {
        if fs::rename(from, to).is_ok() {
            return Ok(());
        }
        sleep(Duration::from_millis(200));
    }
    fs::rename(from, to)
}

pub(crate) fn remove(path: &Path) -> io::Result<()> {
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
/// игра открыта. Лаунчер, который сам ставит обновление, себе не мешает: его exe отодвигают.
fn check_closed(dir: &Path) -> Result<(), Phrase> {
    let own = std::env::current_exe().ok();
    for name in [GAME, LAUNCHER] {
        let path = dir.join(name);
        if own.as_ref() == Some(&path) {
            continue;
        }
        match OpenOptions::new().write(true).open(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(explain(&e)),
            _ => {}
        }
    }
    Ok(())
}

/// Второй загрузчик или лаунчер в той же папке ждёт. Файл-замок исчезает сам, даже если их убили.
fn lock(dir: &Path) -> Result<File, Phrase> {
    const DELETE_ON_CLOSE: u32 = 0x0400_0000;
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .custom_flags(DELETE_ON_CLOSE)
        .open(dir.join(".update.lock"))
        .map_err(|e| match e.raw_os_error() {
            Some(SHARING_VIOLATION) => Key("Игра уже обновляется в другом окне. Подождите.").into(),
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
pub(crate) fn explain(error: &io::Error) -> Phrase {
    match error.kind() {
        _ if error.raw_os_error() == Some(SHARING_VIOLATION) => {
            Key("Файлы игры заняты. Закройте игру и повторите.").into()
        }
        io::ErrorKind::StorageFull => Key("На диске не хватает места.").into(),
        io::ErrorKind::PermissionDenied => {
            Key("Windows не даёт менять файлы игры. Закройте игру и \
             её папку, а если не поможет — переложите её, например, на рабочий стол.")
            .into()
        }
        _ => phrase!(
            "Не получилось записать файлы игры: {error}",
            error = error.to_string()
        ),
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
