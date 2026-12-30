use super::*;
use crate::own;
use std::{
    io::{BufRead, BufReader, Cursor},
    net::TcpListener,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};
use zip::{ZipWriter, write::SimpleFileOptions};

/// Папка игры во временном месте; исчезает вместе с тестом.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("di-loader-{}-{id}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn put(&self, name: &str, data: &[u8]) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
    }

    fn text(&self, name: &str) -> String {
        fs::read_to_string(self.0.join(name)).unwrap_or_default()
    }

    /// Установленная версия 0.2.0 с партиями и настройками игрока.
    fn with_game() -> Self {
        let folder = Self::new();
        folder.put(GAME, &exe([0, 2, 0, 0]));
        folder.put(LAUNCHER, b"old launcher");
        folder.put(CATALOG, b"old");
        folder.put("assets/dropped.txt", b"old");
        folder.put("saves/slot-1.di", b"party");
        folder.put("saves/display.json", b"settings");
        folder.put("saves.txt", b"F:\\my saves");
        folder.put("screenshots/1.png", b"shot");
        folder.put("notes.txt", b"mine");
        folder
    }

    fn assert_players_files(&self) {
        assert_eq!(self.text("saves/slot-1.di"), "party");
        assert_eq!(self.text("saves/display.json"), "settings");
        assert_eq!(self.text("saves.txt"), "F:\\my saves");
        assert_eq!(self.text("screenshots/1.png"), "shot");
        assert_eq!(self.text("notes.txt"), "mine");
    }

    fn assert_old_version(&self) {
        self.assert_players_files();
        assert_eq!(installed(&self.0), Some([0, 2, 0, 0]));
        assert_eq!(self.text(LAUNCHER), "old launcher");
        assert_eq!(self.text(CATALOG), "old");
        assert_eq!(self.text("assets/dropped.txt"), "old");
        // От неудачи остаться может только скачанный архив.
        for entry in fs::read_dir(self.0.join(WORK)).into_iter().flatten() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            assert!(name.ends_with(".zip"), "остался мусор обновления: {name}");
        }
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Настоящий exe Windows с подставленной версией.
fn exe(version: Version) -> Vec<u8> {
    let system = std::env::var("SystemRoot").unwrap();
    let mut data = fs::read(Path::new(&system).join("System32/hostname.exe")).unwrap();
    let mark = 0xFEEF_04BD_u32.to_le_bytes();
    let at = data.windows(4).position(|bytes| bytes == mark).unwrap() + 8;
    for (i, part) in [version[1], version[0], version[3], version[2]]
        .into_iter()
        .enumerate()
    {
        data[at + i * 2..at + i * 2 + 2].copy_from_slice(&part.to_le_bytes());
    }
    data
}

fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, data) in files {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(data).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn new_game() -> Vec<u8> {
    archive(&[
        (GAME, &exe([0, 10, 0, 0])),
        (LAUNCHER, b"new launcher"),
        (CATALOG, b"new"),
        // Чужая партия в архиве не должна заменить партию игрока.
        ("saves/slot-1.di", b"stranger"),
        ("SAVES.TXT", b"stranger"),
        (".update/old/x", b"stranger"),
    ])
}

fn sha256(data: &[u8]) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(data);
    hash.finish()
}

fn release(archive: &[u8]) -> Release {
    Release {
        version: [0, 10, 0, 0],
        size: archive.len() as u64,
        sha256: sha256(archive),
    }
}

/// Сервер на один ответ: обещает `size` байт, отдаёт `body` и закрывает связь.
fn serve(size: usize, body: Vec<u8>) -> Site {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    thread::spawn(move || {
        let (mut stream, _) = server.accept().unwrap();
        let mut request = BufReader::new(stream.try_clone().unwrap());
        let mut line = String::new();
        while request.read_line(&mut line).unwrap() > 2 {
            line.clear();
        }
        let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {size}\r\n\r\n");
        let _ = stream.write_all(&body);
    });
    Site::parse(&format!("http://127.0.0.1:{port}/files/")).unwrap()
}

/// Сервер с файлами выпуска. `resume` — умеет ли продолжать. Второй ответ — с каких мест просили.
fn publish(files: Vec<(&'static str, Vec<u8>)>, resume: bool) -> (Site, Arc<Mutex<Vec<usize>>>) {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = server.local_addr().unwrap().port();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let log = asked.clone();
    thread::spawn(move || {
        for stream in server.incoming() {
            let mut stream = stream.unwrap();
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
            let path = lines.next().unwrap().unwrap();
            let mut from = 0;
            for line in lines.map(Result::unwrap).take_while(|l| !l.is_empty()) {
                if let Some(range) = line.strip_prefix("Range: bytes=") {
                    from = range.trim_end_matches('-').parse().unwrap();
                }
            }
            log.lock().unwrap().push(from);
            let file = files.iter().find(|(name, _)| path.contains(name));
            let (status, body) = match file {
                None => ("404 Not Found", &[][..]),
                Some((_, data)) if from > data.len() => ("416 Range Not Satisfiable", &data[..0]),
                Some((_, data)) if from > 0 && resume => ("206 Partial Content", &data[from..]),
                Some((_, data)) => ("200 OK", &data[..]),
            };
            let size = body.len();
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all(body);
        }
    });
    let site = Site::parse(&format!("http://127.0.0.1:{port}/files/")).unwrap();
    (site, asked)
}

fn run(folder: &Folder, archive: Vec<u8>, release: &Release) -> Result<(), Phrase> {
    let site = serve(archive.len(), archive);
    update(&folder.0, &site, release, &mut |_| true)
}

#[test]
fn versions_compare_as_numbers() {
    let version = |text| parse_version(text).unwrap();
    assert!(version("0.10.0") > version("0.9.9"));
    assert!(version("1.0") > version("0.99.99"));
    assert!(version("0.2.0") == version("0.2"));
    assert!(version("0.2.0.1") > version("0.2.0"));
    for bad in ["", "v0.2.0", "0.2.x", "0..2", "1.2.3.4.5", "0.70000"] {
        assert_eq!(parse_version(bad), None, "{bad}");
    }
}

#[test]
fn latest_line_is_checked() {
    let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    let release = parse_release(&format!("\u{feff}0.3.0 127 {hash}\r\n")).unwrap();
    assert_eq!(release.version, [0, 3, 0, 0]);
    assert_eq!(release.size, 127);
    assert_eq!(release.sha256, sha256(b"abc"));
    for bad in [
        String::new(),
        format!("0.3.0 {hash}"),
        format!("0.3.0 -1 {hash}"),
        format!("0.3.0 127 {}", &hash[1..]),
        format!("0.3.0 127 {}zz", &hash[2..]),
        format!("0.3.0 127 {hash} https://example.com"),
        "<html>404</html>".into(),
    ] {
        assert_eq!(parse_release(&bad), None, "{bad}");
    }
}

#[test]
fn only_https_or_this_computer() {
    for good in ["https://example.com/a/", "http://127.0.0.1:8000/"] {
        assert!(Site::parse(good).is_some(), "{good}");
    }
    for bad in [
        "http://example.com/",
        "http://127.0.0.1.example.com/",
        "ftp://example.com/",
        "https:///a",
        "https://example.com",
        "",
    ] {
        assert!(Site::parse(bad).is_none(), "{bad}");
    }
}

#[test]
fn paths_stay_inside_the_folder() {
    assert_eq!(
        safe_path("assets\\ui/play.png"),
        Some(PathBuf::from("assets/ui/play.png"))
    );
    assert_eq!(safe_path("assets/"), Some(PathBuf::from("assets")));
    for bad in [
        "../evil.exe",
        "assets/../../evil.exe",
        "..\\evil.exe",
        "/evil.exe",
        "\\\\server\\share\\evil.exe",
        "C:/evil.exe",
        "C:evil.exe",
        "saves./slot-1.di",
        "saves /slot-1.di",
        "saves::$INDEX_ALLOCATION/slot-1.di",
        "a//b",
        "",
    ] {
        assert_eq!(safe_path(bad), None, "{bad}");
    }
}

#[test]
fn update_replaces_the_game_and_keeps_the_player() {
    let folder = Folder::with_game();
    let archive = new_game();
    let release = release(&archive);
    run(&folder, archive, &release).unwrap();
    folder.assert_players_files();
    assert_eq!(installed(&folder.0), Some([0, 10, 0, 0]));
    assert_eq!(folder.text(LAUNCHER), "new launcher");
    assert_eq!(folder.text(CATALOG), "new");
    assert!(!folder.0.join("assets/dropped.txt").exists());
    assert!(!folder.0.join(WORK).exists());
    assert!(!folder.0.join(".update.lock").exists());
}

#[test]
fn first_install_into_a_missing_folder() {
    let folder = Folder::new();
    let inner = Folder(folder.0.join("Денежная империя"));
    let archive = new_game();
    let release = release(&archive);
    run(&inner, archive, &release).unwrap();
    assert_eq!(installed(&inner.0), Some([0, 10, 0, 0]));
    assert!(!inner.0.join("saves").exists());
}

#[test]
fn foreign_folder_is_left_alone() {
    let folder = Folder::new();
    folder.put("assets/photo.jpg", b"mine");
    let archive = new_game();
    let release = release(&archive);
    assert!(run(&folder, archive, &release).is_err());
    assert_eq!(folder.text("assets/photo.jpg"), "mine");
}

#[test]
fn wrong_hash_wrong_size_and_broken_link_change_nothing() {
    let folder = Folder::with_game();
    let good = new_game();
    let release = release(&good);

    let mut spoiled = good.clone();
    spoiled[100] ^= 1;
    run(&folder, spoiled, &release).unwrap_err();
    folder.assert_old_version();

    let mut long = good.clone();
    long.push(0);
    run(&folder, long, &release).unwrap_err();
    folder.assert_old_version();

    let site = serve(good.len(), good[..good.len() / 2].to_vec());
    let error = update(&folder.0, &site, &release, &mut |_| true).unwrap_err();
    assert_eq!(error, BROKEN.ru());
    folder.assert_old_version();
}

#[test]
fn bad_archives_change_nothing() {
    let folder = Folder::with_game();
    let exe = exe([0, 10, 0, 0]);
    let mut archives = vec![
        b"not a zip".to_vec(),
        archive(&[(CATALOG, b"new")]),
        // Версия внутри не та, что обещана: иначе загрузчик обновлялся бы по кругу.
        archive(&[(GAME, &exe[..1000]), (CATALOG, b"new")]),
    ];
    archives.push(archive(&[
        (GAME, &exe),
        (CATALOG, b"new"),
        ("../evil.txt", b"evil"),
    ]));
    for archive in archives {
        let release = release(&archive);
        run(&folder, archive, &release).unwrap_err();
        folder.assert_old_version();
    }
    assert!(!folder.0.with_file_name("evil.txt").exists());
}

#[test]
fn running_game_and_second_loader_are_reported() {
    let folder = Folder::with_game();
    let archive = new_game();
    let release = release(&archive);
    let game = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(folder.0.join(GAME))
        .unwrap();
    let error = run(&folder, archive.clone(), &release).unwrap_err();
    assert!(error.ru().contains("Закройте игру"), "{error}");
    drop(game);
    folder.assert_old_version();

    let other = lock(&folder.0).unwrap();
    let error = run(&folder, archive, &release).unwrap_err();
    assert!(error.ru().contains("в другом окне"), "{error}");
    drop(other);
    folder.assert_old_version();
}

/// Занятый файл виден только посреди подмены, когда `assets` уже новая: её надо вернуть.
#[test]
fn failed_swap_is_undone() {
    const GUIDE: &str = "Как играть.txt";
    let folder = Folder::with_game();
    folder.put(GUIDE, b"old");
    let archive = archive(&[
        (GAME, &exe([0, 10, 0, 0])),
        (CATALOG, b"new"),
        (GUIDE, b"new"),
    ]);
    let release = release(&archive);
    let busy = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(folder.0.join(GUIDE))
        .unwrap();
    run(&folder, archive, &release).unwrap_err();
    drop(busy);
    folder.assert_old_version();
}

/// Свет погас посреди подмены: часть файлов новая, прежние лежат в `.update/old`.
#[test]
fn interrupted_swap_is_repaired_on_next_start() {
    let folder = Folder::with_game();
    let old = folder.0.join(WORK).join("old");
    fs::create_dir_all(&old).unwrap();
    fs::rename(folder.0.join("assets"), old.join("assets")).unwrap();
    folder.put(CATALOG, b"new");
    folder.put(".update/new/denezhnaya-imperiya.exe", b"new");
    fs::rename(folder.0.join(LAUNCHER), old.join(LAUNCHER)).unwrap();
    assert_eq!(installed(&folder.0), None);

    repair(&folder.0).unwrap();
    let _ = fs::remove_dir_all(folder.0.join(WORK));
    folder.assert_old_version();
}

#[test]
fn broken_download_goes_on_from_the_same_place() {
    let good = new_game();
    let release = release(&good);
    let half = good.len() / 2;
    for resume in [true, false] {
        let folder = Folder::with_game();
        let site = serve(good.len(), good[..half].to_vec());
        update(&folder.0, &site, &release, &mut |_| true).unwrap_err();
        folder.assert_old_version();

        let (site, asked) = publish(vec![(ARCHIVE, good.clone())], resume);
        let mut first = None;
        update(&folder.0, &site, &release, &mut |stage| {
            first.get_or_insert(stage);
            true
        })
        .unwrap();
        // Сервер, который продолжать не умеет, присылает всё сначала.
        let from = if resume { half as u64 } else { 0 };
        assert_eq!(first, Some(Stage::Download(from)));
        assert_eq!(*asked.lock().unwrap(), [half]);
        assert_eq!(installed(&folder.0), Some([0, 10, 0, 0]));
        folder.assert_players_files();
        assert!(!folder.0.join(WORK).exists());
    }
}

/// Испорченный кусок выбрасывается, иначе повтор ошибался бы вечно.
#[test]
fn spoiled_part_is_dropped() {
    let folder = Folder::with_game();
    let good = new_game();
    let release = release(&good);
    let part = format!("{WORK}/{}.zip", hex(&release.sha256));
    folder.put(&part, b"garbage");
    let (site, _) = publish(vec![(ARCHIVE, good)], true);
    update(&folder.0, &site, &release, &mut |_| true).unwrap_err();
    folder.assert_old_version();
    assert!(!folder.0.join(&part).exists());
    update(&folder.0, &site, &release, &mut |_| true).unwrap();
    folder.assert_players_files();
}

#[test]
fn player_can_stop_before_the_swap() {
    let good = new_game();
    let release = release(&good);
    for last in [Stage::Download(0), Stage::Unpack(0.), Stage::Swap] {
        let folder = Folder::with_game();
        let (site, _) = publish(vec![(ARCHIVE, good.clone())], true);
        let error = update(&folder.0, &site, &release, &mut |stage| stage != last).unwrap_err();
        assert_eq!(error, CANCELLED.ru());
        folder.assert_old_version();
        let part = format!("{WORK}/{}.zip", hex(&release.sha256));
        assert!(folder.0.join(part).exists(), "скачанное пропало");
    }
}

#[test]
fn tidy_keeps_the_part_and_an_unfinished_swap() {
    let folder = Folder::with_game();
    folder.put(".update/trash/x", b"old");
    folder.put(".update/new/x", b"new");
    folder.put(".update/part.zip", b"part");
    tidy(&folder.0);
    folder.assert_old_version();
    assert_eq!(folder.text(".update/part.zip"), "part");
    folder.put(".update/old/x", b"old");
    tidy(&folder.0);
    assert_eq!(folder.text(".update/old/x"), "old");
}

#[test]
fn changes_belong_to_their_version() {
    let text = "\u{feff}0.3.0\r\n\r\nМенеджеры\r\nЧат\u{7}\r\n";
    let list = vec!["Менеджеры".to_string(), "Чат".into()];
    assert_eq!(parse_changes(text), Some(([0, 3, 0, 0], list.clone())));
    let (site, _) = publish(vec![(CHANGES, text.into())], true);
    assert_eq!(changes(&site, [0, 3, 0, 0]), list);
    assert!(changes(&site, [0, 4, 0, 0]).is_empty());
    let (site, _) = publish(Vec::new(), true);
    assert!(changes(&site, [0, 3, 0, 0]).is_empty());
}

#[test]
fn loader_replaces_itself_only_with_a_newer_checked_one() {
    const FILE: &str = "denezhnaya-imperiya-loader.exe";
    let folder = Folder::new();
    let own_exe = folder.0.join("Мой загрузчик.exe");
    let old = exe([1, 1, 0, 0]);
    let new = exe([1, 2, 0, 0]);
    let line = |version: &str, data: &[u8]| {
        format!("{version} {} {}", data.len(), hex(&sha256(data))).into_bytes()
    };
    let renew = |line: Vec<u8>, data: &[u8]| {
        fs::write(&own_exe, &old).unwrap();
        let (site, _) = publish(vec![("loader.txt", line), (FILE, data.to_vec())], true);
        let result = own::renew(&own_exe, &site, || {});
        let names = fs::read_dir(&folder.0).unwrap().count();
        (result, fs::read(&own_exe).unwrap(), names)
    };
    // та же версия, чужая сумма, версия внутри не та
    assert_eq!(
        renew(line("1.1.0", &old), &old),
        (Ok(false), old.clone(), 1)
    );
    let (result, now, files) = renew(line("1.2.0", &new), &old);
    assert!(result.is_err() && now == old && files == 1);
    let (result, now, files) = renew(line("1.3.0", &new), &new);
    assert!(result.is_err() && now == old && files == 1);
    // прежний ждёт рядом, пока его не уберёт новый
    assert_eq!(renew(line("1.2.0", &new), &new), (Ok(true), new.clone(), 2));
    own::tidy(&own_exe);
    assert_eq!(fs::read_dir(&folder.0).unwrap().count(), 1);
}
