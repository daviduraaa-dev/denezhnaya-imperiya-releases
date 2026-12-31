//! То, что умеет сама Windows: окно выбора файла, корзина и местное время.
#![allow(unsafe_code)]

use std::io;
use std::path::PathBuf;
use std::sync::{
    Mutex,
    mpsc::{self, Receiver, TryRecvError},
};
use std::time::SystemTime;

use di_lang::{Key, Phrase, tr};
use windows::{
    Win32::{
        Foundation::{ERROR_CANCELLED, FILETIME, HWND, SYSTEMTIME},
        System::{
            Com::{
                CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoTaskMemFree, CoUninitialize, IBindCtx,
            },
            Threading::GetCurrentProcessId,
            Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
        },
        UI::{
            Shell::{
                Common::COMDLG_FILTERSPEC, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_SILENT,
                FOF_WANTNUKEWARNING, FOFX_RECYCLEONDELETE, FOS_DONTADDTORECENT, FOS_FILEMUSTEXIST,
                FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FileOpenDialog, FileOperation,
                IFileOpenDialog, IFileOperation, IFileOperationProgressSink, IShellItem,
                SHCreateItemFromParsingName, SIGDN_FILESYSPATH,
            },
            WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
        },
    },
    core::{HRESULT, HSTRING, w},
};

/// Окно игры, если оно сейчас впереди: окна Windows откроются поверх него. Число, а не `HWND`,
/// потому что окну нужен другой поток.
fn game_window() -> Option<isize> {
    let mut process = 0;
    // SAFETY: Windows пишет только в `process`; чужое или закрытое окно даёт другой номер или ноль.
    let window = unsafe {
        let window = GetForegroundWindow();
        GetWindowThreadProcessId(window, Some(&raw mut process));
        (process == GetCurrentProcessId()).then_some(window.0 as isize)
    };
    window.filter(|w| *w != 0)
}

/// Ответ, которого ждут из другого потока.
pub struct Answer<T>(Mutex<Receiver<T>>);

impl<T> Answer<T> {
    /// Ответ, если он пришёл; `Some(None)` — поток сломался, и ответа не будет.
    pub fn ready(&self) -> Option<Option<T>> {
        match self.0.lock().unwrap().try_recv() {
            Ok(answer) => Some(Some(answer)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(None),
        }
    }
}

/// Выполнить `job` в своём потоке: окна Windows ждут игрока, а кадр и пул задач ждать не должны.
pub fn aside<T: Send + 'static>(
    job: impl FnOnce(Option<isize>) -> T + Send + 'static,
) -> Answer<T> {
    let (done, result) = mpsc::channel();
    let owner = game_window();
    let thread = std::thread::Builder::new().name("di-shell".into());
    if let Err(e) = thread.spawn(move || drop(done.send(job(owner)))) {
        bevy::log::error!("Поток для окна Windows не запустился: {e}");
    }
    Answer(Mutex::new(result))
}

/// COM включён, пока это живо.
struct Com;

impl Com {
    fn start() -> windows::core::Result<Self> {
        // SAFETY: поток свой, и `Drop` выключит COM ровно один раз.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok()?;
        Ok(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: пара к удачному `CoInitializeEx`.
        unsafe { CoUninitialize() }
    }
}

fn owner_window(owner: Option<isize>) -> Option<HWND> {
    owner.map(|w| HWND(w as *mut _))
}

fn is_cancelled(e: &windows::core::Error) -> bool {
    e.code() == HRESULT::from_win32(ERROR_CANCELLED.0)
}

/// Окно «Открыть» для PNG и JPEG. `None` — игрок передумал.
pub fn choose_picture(owner: Option<isize>) -> io::Result<Option<PathBuf>> {
    let _com = Com::start()?;
    let (title, kind) = (tr!("Логотип компании"), tr!("Картинки PNG и JPEG"));
    let (title, kind) = (HSTRING::from(title), HSTRING::from(kind));
    // SAFETY: строки живут до конца функции, путь выделяет Windows и он освобождается один раз.
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL)?;
        dialog.SetTitle(&title)?;
        dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
            pszName: windows::core::PCWSTR(kind.as_ptr()),
            pszSpec: w!("*.png;*.jpg;*.jpeg"),
        }])?;
        // текущую папку менять нельзя: от неё считается папка партий
        let options =
            FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST | FOS_NOCHANGEDIR | FOS_DONTADDTORECENT;
        dialog.SetOptions(options)?;
        match dialog.Show(owner_window(owner)) {
            Err(e) if is_cancelled(&e) => return Ok(None),
            shown => shown?,
        }
        let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let file = path.to_hstring().to_os_string().into();
        CoTaskMemFree(Some(path.0.cast()));
        Ok(Some(file))
    }
}

/// Убрать файлы в корзину одним действием. Если корзины на диске нет, Windows спросит игрока сама.
pub fn recycle(owner: Option<isize>, files: &[PathBuf]) -> io::Result<()> {
    let _com = Com::start()?;
    // SAFETY: объекты живут до конца функции, пути — до конца своих вызовов.
    unsafe {
        let work: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        work.SetOperationFlags(
            FOF_ALLOWUNDO
                | FOFX_RECYCLEONDELETE
                | FOF_NOCONFIRMATION
                | FOF_WANTNUKEWARNING
                | FOF_SILENT,
        )?;
        if let Some(window) = owner_window(owner) {
            work.SetOwnerWindow(window)?;
        }
        for file in files {
            // оболочка понимает только полный путь
            let file = HSTRING::from(std::path::absolute(file)?.as_path());
            let item: IShellItem = SHCreateItemFromParsingName(&file, None::<&IBindCtx>)?;
            work.DeleteItem(&item, None::<&IFileOperationProgressSink>)?;
        }
        work.PerformOperations()?;
        if work.GetAnyOperationsAborted()?.as_bool() {
            let stopped = Key("Удаление отменено");
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                Phrase::from(stopped),
            ));
        }
    }
    Ok(())
}

/// Местные год, месяц, день, час и минута.
pub fn local_time(time: SystemTime) -> Option<[u16; 5]> {
    // отсчёт Windows: сотни наносекунд с 1601 года
    let since = time.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    let ticks = u64::try_from(since.as_nanos() / 100).ok()? + 116_444_736_000_000_000;
    let file = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // SAFETY: все указатели — на свои переменные этой функции.
    unsafe {
        FileTimeToSystemTime(&raw const file, &raw mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &raw const utc, &raw mut local).ok()?;
    }
    Some([
        local.wYear,
        local.wMonth,
        local.wDay,
        local.wHour,
        local.wMinute,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn dates_follow_the_calendar() {
        // 31.12.2026 12:00 UTC: в любом поясе это 31 декабря или 1 января
        let noon = SystemTime::UNIX_EPOCH + Duration::from_secs(1_798_718_400);
        let [year, month, day, ..] = local_time(noon).unwrap();
        assert!(
            [(2026, 12, 31), (2027, 1, 1)].contains(&(year, month, day)),
            "{year} {month} {day}"
        );
    }

    #[test]
    fn a_broken_job_is_noticed() {
        let wait = |answer: Answer<u8>| {
            loop {
                if let Some(result) = answer.ready() {
                    break result;
                }
                std::thread::yield_now();
            }
        };
        assert_eq!(wait(aside(|_| 5)), Some(5));
        let broken = aside(|_| std::panic::resume_unwind(Box::new(())));
        assert_eq!(wait(broken), None);
    }
}
