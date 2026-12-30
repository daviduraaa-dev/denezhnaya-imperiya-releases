//! То, что умеет сама Windows: запрос по сети, sha256 и версия exe.
#![allow(unsafe_code)]

use di_lang::{Key, Lang, Phrase, phrase};
use std::{ffi::c_void, io, os::windows::ffi::OsStrExt, path::Path, ptr};
use windows_sys::Win32::{
    Globalization::GetUserDefaultLocaleName,
    Networking::WinHttp::*,
    Security::Cryptography::*,
    Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
    },
};

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Откуда качаем. Другого адреса, кроме этого, загрузчик не знает: в `latest.txt` ссылок нет.
pub struct Site {
    secure: bool,
    host: String,
    port: u16,
    folder: String,
}

impl Site {
    /// Только HTTPS. Обычный HTTP — лишь для проверки на этом же компьютере.
    pub fn parse(address: &str) -> Option<Self> {
        let (secure, rest) = match address.strip_prefix("https://") {
            Some(rest) => (true, rest),
            None => (false, address.strip_prefix("http://")?),
        };
        let (server, folder) = rest.split_once('/')?;
        let (host, port) = match server.split_once(':') {
            Some((host, port)) => (host, port.parse().ok()?),
            None => (server, if secure { 443 } else { 80 }),
        };
        if host.is_empty() || !(secure || host == "127.0.0.1") {
            return None;
        }
        Some(Self {
            secure,
            host: host.into(),
            port,
            folder: format!("/{}", folder.trim_end_matches('/')),
        })
    }

    /// Открывает файл на сервере. Ошибка — готовый текст для игрока.
    /// `from` — сколько байт уже есть: сервер, который это умеет, пришлёт только остаток.
    pub fn open(&self, file: &str, from: u64) -> Result<Response, Phrase> {
        let agent = wide("loader");
        let host = wide(&self.host);
        let path = wide(&format!("{}/{file}", self.folder.trim_end_matches('/')));
        let secure = if self.secure { WINHTTP_FLAG_SECURE } else { 0 };
        // SAFETY: строки живут до конца функции, каждый дескриптор проверен и закрывается один раз.
        // Переходы на другой адрес WinHTTP делает сам, но с HTTPS на HTTP не переходит.
        unsafe {
            let session = Handle::new(WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                ptr::null(),
                ptr::null(),
                0,
            ))?;
            WinHttpSetTimeouts(session.0, 10_000, 10_000, 20_000, 20_000);
            let connection = Handle::new(WinHttpConnect(session.0, host.as_ptr(), self.port, 0))?;
            let request = Handle::new(WinHttpOpenRequest(
                connection.0,
                ptr::null(),
                path.as_ptr(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                // Прокси не должен отдать вчерашний latest.txt.
                secure | WINHTTP_FLAG_REFRESH,
            ))?;
            let range = wide(&format!("Range: bytes={from}-"));
            if from > 0
                && WinHttpAddRequestHeaders(
                    request.0,
                    range.as_ptr(),
                    u32::MAX,
                    WINHTTP_ADDREQ_FLAG_ADD,
                ) == 0
            {
                return Err(offline());
            }
            if WinHttpSendRequest(request.0, ptr::null(), 0, ptr::null(), 0, 0, 0) == 0
                || WinHttpReceiveResponse(request.0, ptr::null_mut()) == 0
            {
                return Err(offline());
            }
            let mut status = 0_u32;
            let mut size = size_of::<u32>() as u32;
            if WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                ptr::null(),
                (&raw mut status).cast(),
                &mut size,
                ptr::null_mut(),
            ) == 0
            {
                return Err(offline());
            }
            match status {
                200 | 206 => Ok(Response {
                    from: if status == 206 { from } else { 0 },
                    request,
                    _connection: connection,
                    _session: session,
                }),
                // Продолжать нечего: файл на сервере короче нашего куска.
                416 if from > 0 => self.open(file, 0),
                404 => Err(Key("На сервере пока нет файлов игры.").into()),
                _ => Err(phrase!("Сервер ответил ошибкой {status}.", status)),
            }
        }
    }
}

/// Язык Windows.
pub fn system_language() -> Lang {
    let mut name = [0_u16; 85];
    // SAFETY: длина буфера передана вместе с ним
    let length = unsafe { GetUserDefaultLocaleName(name.as_mut_ptr(), name.len() as i32) };
    let length = usize::try_from(length).unwrap_or_default().max(1) - 1;
    Lang::from_system(&String::from_utf16_lossy(&name[..length]))
}

fn offline() -> Phrase {
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(ERROR_WINHTTP_SECURE_FAILURE as i32) {
        return Key(
            "Защищённая связь с сервером не установилась. Проверьте дату и время на компьютере.",
        )
        .into();
    }
    Key("Сервер не отвечает. Проверьте интернет.").into()
}

struct Handle(*mut c_void);

impl Handle {
    fn new(raw: *mut c_void) -> Result<Self, Phrase> {
        if raw.is_null() {
            Err(offline())
        } else {
            Ok(Self(raw))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: дескриптор получен от WinHTTP и больше никем не закрывается.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// Поля закрываются сверху вниз: сначала запрос, потом то, на чём он держится.
pub struct Response {
    /// С какого байта сервер продолжает; 0 — прислал файл целиком.
    pub from: u64,
    request: Handle,
    _connection: Handle,
    _session: Handle,
}

impl io::Read for Response {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let mut read = 0;
        let size = buffer.len().min(u32::MAX as usize) as u32;
        // SAFETY: WinHTTP пишет не больше `size` байт в `buffer`.
        let done =
            unsafe { WinHttpReadData(self.request.0, buffer.as_mut_ptr().cast(), size, &mut read) };
        if done == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(read as usize)
    }
}

pub struct Sha256(BCRYPT_HASH_HANDLE);

impl Sha256 {
    pub fn new() -> Self {
        let mut hash = ptr::null_mut();
        // SAFETY: память под расчёт Windows выделяет сама (размер 0), ключа нет.
        let status = unsafe {
            BCryptCreateHash(
                BCRYPT_SHA256_ALG_HANDLE,
                &mut hash,
                ptr::null_mut(),
                0,
                ptr::null(),
                0,
                0,
            )
        };
        // без перевода: паника
        assert_eq!(status, 0, "в Windows не нашёлся sha256");
        Self(hash)
    }

    pub fn update(&mut self, data: &[u8]) {
        // SAFETY: размер — длина того же среза.
        let status = unsafe { BCryptHashData(self.0, data.as_ptr(), data.len() as u32, 0) };
        assert_eq!(status, 0);
    }

    pub fn finish(self) -> [u8; 32] {
        let mut result = [0; 32];
        // SAFETY: у sha256 ровно 32 байта.
        let status = unsafe { BCryptFinishHash(self.0, result.as_mut_ptr(), 32, 0) };
        assert_eq!(status, 0);
        result
    }
}

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for Sha256 {
    fn drop(&mut self) {
        // SAFETY: дескриптор свой, закрывается один раз.
        unsafe { BCryptDestroyHash(self.0) };
    }
}

/// Версия, записанная в самом exe (`game.rc`). Отдельного файла с версией нет: он мог бы соврать.
pub fn file_version(file: &Path) -> Option<[u16; 4]> {
    let name: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: Windows заполняет буфер указанного ею же размера, `info` указывает внутрь него.
    unsafe {
        let size = GetFileVersionInfoSizeW(name.as_ptr(), ptr::null_mut());
        let mut data = vec![0_u8; size as usize];
        let mut info: *mut c_void = ptr::null_mut();
        let mut length = 0;
        if size == 0
            || GetFileVersionInfoW(name.as_ptr(), 0, size, data.as_mut_ptr().cast()) == 0
            || VerQueryValueW(
                data.as_ptr().cast(),
                wide("\\").as_ptr(),
                &mut info,
                &mut length,
            ) == 0
            || (length as usize) < size_of::<VS_FIXEDFILEINFO>()
        {
            return None;
        }
        let info = info.cast::<VS_FIXEDFILEINFO>().read_unaligned();
        let (high, low) = (info.dwFileVersionMS, info.dwFileVersionLS);
        Some([
            (high >> 16) as u16,
            high as u16,
            (low >> 16) as u16,
            low as u16,
        ])
    }
}
