//! Значок лаунчера на рабочем столе.
#![allow(unsafe_code)]

use std::path::{Path, PathBuf};
use windows::{
    Win32::{
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, IPersistFile, STGM_READ,
        },
        UI::Shell::{
            FOLDERID_Desktop, IShellLinkW, KF_FLAG_DEFAULT, SHGetKnownFolderPath, ShellLink,
        },
    },
    core::{HSTRING, Interface, Result},
};

// без перевода: по имени значок находят при обновлении
const NAME: &str = "Денежная империя.lnk";

/// Ставит на рабочий стол значок, который открывает `exe`.
pub fn place(exe: &Path) -> Result<()> {
    place_in(&desktop()?, exe)
}

/// Значок другой рабочей копии игры не трогает: у неё могут быть свои партии.
fn place_in(folder: &Path, exe: &Path) -> Result<()> {
    let link = folder.join(NAME);
    if target(&link).is_ok_and(|exe| exe.is_file()) {
        return Ok(());
    }
    let shell = shell_link()?;
    // SAFETY: строки живут до конца вызовов, COM включён в `shell_link`.
    unsafe {
        shell.SetPath(&HSTRING::from(exe))?;
        shell.SetWorkingDirectory(&HSTRING::from(exe.parent().unwrap_or(exe)))?;
        shell
            .cast::<IPersistFile>()?
            .Save(&HSTRING::from(link.as_path()), true)
    }
}

fn target(link: &Path) -> Result<PathBuf> {
    let shell = shell_link()?;
    let mut path = [0; 1024];
    // SAFETY: Windows пишет не дальше конца `path`; данные о файле (null) не нужны.
    unsafe {
        shell
            .cast::<IPersistFile>()?
            .Load(&HSTRING::from(link), STGM_READ)?;
        shell.GetPath(&mut path, std::ptr::null_mut(), 0)?;
    }
    let length = path.iter().position(|&c| c == 0).unwrap_or(path.len());
    Ok(String::from_utf16_lossy(&path[..length]).into())
}

fn shell_link() -> Result<IShellLinkW> {
    // SAFETY: повторное включение COM в том же потоке безвредно.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
    }
}

/// Рабочий стол бывает и в OneDrive, поэтому место называет Windows.
fn desktop() -> Result<PathBuf> {
    // SAFETY: строку выделяет Windows, освобождаем её один раз после копирования.
    unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None)?;
        let folder = path.to_hstring().to_os_string().into();
        CoTaskMemFree(Some(path.0.cast()));
        Ok(folder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn icon_opens_the_launcher_and_spares_a_working_one() {
        let folder = std::env::temp_dir().join(format!("di-значок-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let folder = fs::canonicalize(&folder).unwrap();
        // без `\\?\`: так пути видит и сам загрузчик
        let folder = PathBuf::from(folder.to_str().unwrap().trim_start_matches(r"\\?\"));
        let exe = |name: &str| {
            let path = folder.join(name);
            fs::write(&path, "exe").unwrap();
            path
        };
        let (first, second) = (exe("Первая.exe"), exe("Вторая.exe"));
        let link = folder.join(NAME);
        place_in(&folder, &first).unwrap();
        assert_eq!(target(&link).unwrap(), first);
        place_in(&folder, &second).unwrap();
        assert_eq!(target(&link).unwrap(), first);
        fs::remove_file(&first).unwrap();
        place_in(&folder, &second).unwrap();
        assert_eq!(target(&link).unwrap(), second);
        fs::remove_dir_all(folder).unwrap();
        assert!(desktop().unwrap().is_dir());
    }
}
