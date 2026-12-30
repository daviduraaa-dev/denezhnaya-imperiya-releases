//! Загрузчик обновляет сам себя. Запущенный exe Windows удалить не даёт, а переименовать — даёт:
//! прежний становится `….exe.old`, новый встаёт на его место, `.old` удаляет уже новый (`tidy`).
//! Имя и место файла выбирал игрок, они не меняются.

use crate::{
    sys::{Site, file_version},
    update::{download, explain, read_release, remove, rename},
};
use di_lang::{Key, Phrase};
use std::{
    fs,
    path::{Path, PathBuf},
    thread::sleep,
    time::Duration,
};

const LOADER: &str = "denezhnaya-imperiya-loader.exe";
const LATEST: &str = "loader.txt";

/// `true` — на месте `exe` лежит новый загрузчик, его пора открыть. При ошибке остаётся прежний.
pub fn renew(exe: &Path, site: &Site, started: impl FnOnce()) -> Result<bool, Phrase> {
    let release = read_release(site, LATEST)?;
    if file_version(exe).is_none_or(|own| own >= release.version) {
        return Ok(false);
    }
    started();
    let new = with(exe, "new");
    let result = download(site, LOADER, &release, &new, &mut |_| true).and_then(|()| {
        if file_version(&new) != Some(release.version) {
            return Err(Key("На сервере лежит не тот загрузчик.").into());
        }
        let old = with(exe, "old");
        remove(&old)
            .and_then(|()| rename(exe, &old))
            .map_err(|e| explain(&e))?;
        // Без ожидания: пока имя свободно, загрузчика у игрока нет.
        fs::rename(&new, exe).map_err(|e| {
            let _ = rename(&old, exe);
            explain(&e)
        })
    });
    if result.is_err() {
        let _ = remove(&new);
    }
    result.map(|()| true)
}

/// Удаляет прежний загрузчик, как только он закроется.
pub fn tidy(exe: &Path) {
    for _ in 0..50 {
        if remove(&with(exe, "old")).is_ok() {
            return;
        }
        sleep(Duration::from_millis(100));
    }
}

fn with(exe: &Path, extension: &str) -> PathBuf {
    exe.with_added_extension(extension)
}
