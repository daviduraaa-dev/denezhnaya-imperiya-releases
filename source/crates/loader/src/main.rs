//! Загрузчик: один exe, который ставит игру со значком на рабочем столе, обновляет её и запускает.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod shortcut;
mod window;

use di_lang::{Key, Phrase, num, phrase};
use di_loader::{
    language, own,
    update::{self, GAME, LAUNCHER, Meter, Stage, Version, megabytes, show_version, site},
};
use std::{
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};
use window::{Action, View};

fn main() {
    let exe = std::env::current_exe().unwrap_or_default();
    language::choose(&place(&exe));
    thread::spawn(|| std::env::current_exe().map(|exe| own::tidy(&exe)));
    window::run(|action| {
        let result = match action {
            Action::Check => check(),
            Action::Update => update(),
            Action::Play => play(GAME),
        };
        if let Err(text) = result {
            let version = folder().ok().and_then(|dir| update::installed(&dir));
            fail(text, action, version);
        }
    });
}

/// Игра лежит рядом с загрузчиком, а если загрузчик положили в папку игры — в ней же.
fn folder() -> Result<PathBuf, Phrase> {
    let exe = std::env::current_exe()?;
    let near = exe.parent().unwrap_or(&exe);
    // Проводник открывает exe из архива во временной папке: игра и партии там пропадут.
    let temp = std::env::temp_dir();
    if temp
        .canonicalize()
        .is_ok_and(|temp| near.canonicalize().is_ok_and(|near| near.starts_with(temp)))
    {
        return Err(
            Key("Сначала переложите загрузчик из архива, например, на рабочий стол.").into(),
        );
    }
    Ok(place(&exe))
}

fn place(exe: &Path) -> PathBuf {
    let near = exe.parent().unwrap_or(exe);
    if update::is_game(near) {
        near.into()
    } else {
        // без перевода: по этому имени загрузчик находит установленную игру
        near.join("Денежная империя")
    }
}

fn check() -> Result<(), Phrase> {
    window::show(View {
        title: Key("Проверяем обновления").into(),
        ..View::default()
    });
    let dir = folder()?;
    update::repair(&dir)?;
    let installed = update::installed(&dir);
    let site = site()?;
    let release = match (update::latest(&site), installed) {
        (Ok(release), _) => release,
        (Err(text), Some(version)) => {
            window::show(View {
                title: Key("Не удалось узнать об обновлениях").into(),
                text: phrase!(
                    "{reason}\nМожно играть в установленную версию {version}.",
                    reason = text,
                    version = show_version(version)
                ),
                main: Some((Key("Играть"), Action::Play)),
                second: Some((Key("Повторить"), Action::Check)),
                ..View::default()
            });
            return Ok(());
        }
        (Err(text), None) => return Err(text),
    };
    // Не вышло обновить загрузчик — не беда: игре он пригодится и прежний.
    if renew(&site).unwrap_or(false) {
        window::close();
        return Ok(());
    }
    let new = show_version(release.version);
    let size = num(megabytes(release.size), 0);
    match installed {
        Some(version) if version >= release.version => return play(GAME),
        Some(version) => window::show(View {
            title: phrase!("Вышла версия {version}", version = new),
            text: phrase!(
                "У вас {version}. Нужно скачать {size} МБ.\nПартии и настройки останутся.",
                version = show_version(version),
                size
            ),
            main: Some((Key("Обновить"), Action::Update)),
            second: Some((Key("Играть"), Action::Play)),
            ..View::default()
        }),
        None => window::show(View {
            title: phrase!("Установим версию {version}", version = new),
            text: phrase!(
                "Нужно скачать {size} МБ. Игра и партии будут в папке\n{folder}\n\
                 На рабочем столе появится значок игры.",
                size,
                folder = dir.display().to_string()
            ),
            main: Some((Key("Установить"), Action::Update)),
            ..View::default()
        }),
    }
    Ok(())
}

/// Ставит новый загрузчик, если он вышел, и открывает его вместо этого.
fn renew(site: &di_loader::sys::Site) -> Result<bool, Phrase> {
    let exe = std::env::current_exe()?;
    let renewed = own::renew(&exe, site, || {
        window::show(View {
            title: Key("Обновляем загрузчик").into(),
            text: Key("Это займёт несколько секунд").into(),
            ..View::default()
        });
    })?;
    if renewed {
        Command::new(exe).spawn()?;
    }
    Ok(renewed)
}

fn update() -> Result<(), Phrase> {
    window::show(View {
        title: Key("Скачиваем").into(),
        text: Key("Соединяемся с сервером").into(),
        progress: Some(0.),
        ..View::default()
    });
    let dir = folder()?;
    let first = update::installed(&dir).is_none();
    let site = site()?;
    let release = update::latest(&site)?;
    let version = show_version(release.version);
    let mut shown = Instant::now();
    let mut meter = Meter::default();
    update::update(&dir, &site, &release, &mut |stage| {
        if matches!(stage, Stage::Download(_) | Stage::Unpack(_))
            && shown.elapsed() < Duration::from_millis(100)
        {
            return true;
        }
        shown = Instant::now();
        window::show(match stage {
            Stage::Download(done) => View {
                title: phrase!("Скачиваем версию {version}", version = &version),
                text: meter.text(done, release.size),
                progress: Some((done as f64 / release.size as f64) as f32),
                ..View::default()
            },
            Stage::Unpack(done) => View {
                title: Key("Распаковываем").into(),
                text: Key("Осталось совсем немного").into(),
                progress: Some(done),
                ..View::default()
            },
            Stage::Swap => View {
                title: Key("Ставим новую версию").into(),
                text: Key("Не выключайте компьютер").into(),
                progress: Some(1.),
                ..View::default()
            },
        });
        true
    })?;
    // Значок — удобство: без него игра всё равно установлена и сейчас откроется.
    let _ = shortcut::place(&dir.join(LAUNCHER));
    // После установки открываем то же, что и значок: дальше игра обновляется из лаунчера.
    play(if first { LAUNCHER } else { GAME })
}

fn play(exe: &str) -> Result<(), Phrase> {
    window::show(View {
        title: Key("Запускаем игру").into(),
        ..View::default()
    });
    let dir = folder()?;
    Command::new(dir.join(exe))
        .current_dir(&dir)
        .spawn()
        .map_err(|e| {
            phrase!(
                "Игра не запустилась. Возможно, её файлы удалил антивирус.\n{error}",
                error = e
            )
        })?;
    // Окно игры появляется не сразу: без паузы кажется, что ничего не произошло.
    thread::sleep(Duration::from_secs(2));
    window::close();
    Ok(())
}

fn fail(text: Phrase, action: Action, installed: Option<Version>) {
    let play = installed.filter(|_| action != Action::Play);
    window::show(View {
        title: Key("Не получилось").into(),
        text,
        failed: true,
        main: Some((Key("Повторить"), action)),
        second: play.map(|_| (Key("Играть"), Action::Play)),
        ..View::default()
    });
}
