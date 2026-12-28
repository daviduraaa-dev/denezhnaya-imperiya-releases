//! Загрузчик: один exe, который ставит игру со значком на рабочем столе, обновляет её и запускает.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod shortcut;
mod window;

use di_loader::{
    own,
    update::{self, GAME, LAUNCHER, Meter, Stage, Version, megabytes, show_version, site},
};
use std::{
    path::PathBuf,
    process::Command,
    thread,
    time::{Duration, Instant},
};
use window::{Action, View};

fn main() {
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
fn folder() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let near = exe.parent().unwrap_or(&exe);
    // Проводник открывает exe из архива во временной папке: игра и партии там пропадут.
    let temp = std::env::temp_dir();
    if temp
        .canonicalize()
        .is_ok_and(|temp| near.canonicalize().is_ok_and(|near| near.starts_with(temp)))
    {
        return Err(
            "Сначала переложите загрузчик из архива, например, на рабочий стол.".to_string(),
        );
    }
    Ok(if update::is_game(near) {
        near.into()
    } else {
        near.join("Денежная империя")
    })
}

fn check() -> Result<(), String> {
    window::show(View {
        title: "Проверяем обновления".into(),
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
                title: "Не удалось узнать об обновлениях".into(),
                text: format!(
                    "{text}\nМожно играть в установленную версию {}.",
                    show_version(version)
                ),
                main: Some(("Играть", Action::Play)),
                second: Some(("Повторить", Action::Check)),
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
    let size = megabytes(release.size);
    match installed {
        Some(version) if version >= release.version => return play(GAME),
        Some(version) => window::show(View {
            title: format!("Вышла версия {new}"),
            text: format!(
                "У вас {}. Нужно скачать {size:.0} МБ.\nПартии и настройки останутся.",
                show_version(version)
            ),
            main: Some(("Обновить", Action::Update)),
            second: Some(("Играть", Action::Play)),
            ..View::default()
        }),
        None => window::show(View {
            title: format!("Установим версию {new}"),
            text: format!(
                "Нужно скачать {size:.0} МБ. Игра и партии будут в папке\n{}\n\
                 На рабочем столе появится значок игры.",
                dir.display()
            ),
            main: Some(("Установить", Action::Update)),
            ..View::default()
        }),
    }
    Ok(())
}

/// Ставит новый загрузчик, если он вышел, и открывает его вместо этого.
fn renew(site: &di_loader::sys::Site) -> Result<bool, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let renewed = own::renew(&exe, site, || {
        window::show(View {
            title: "Обновляем загрузчик".into(),
            text: "Это займёт несколько секунд".into(),
            ..View::default()
        });
    })?;
    if renewed {
        Command::new(exe).spawn().map_err(|e| e.to_string())?;
    }
    Ok(renewed)
}

fn update() -> Result<(), String> {
    window::show(View {
        title: "Скачиваем".into(),
        text: "Соединяемся с сервером".into(),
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
                title: format!("Скачиваем версию {version}"),
                text: meter.text(done, release.size),
                progress: Some((done as f64 / release.size as f64) as f32),
                ..View::default()
            },
            Stage::Unpack(done) => View {
                title: "Распаковываем".into(),
                text: "Осталось совсем немного".into(),
                progress: Some(done),
                ..View::default()
            },
            Stage::Swap => View {
                title: "Ставим новую версию".into(),
                text: "Не выключайте компьютер".into(),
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

fn play(exe: &str) -> Result<(), String> {
    window::show(View {
        title: "Запускаем игру".into(),
        ..View::default()
    });
    let dir = folder()?;
    Command::new(dir.join(exe))
        .current_dir(&dir)
        .spawn()
        .map_err(|e| format!("Игра не запустилась. Возможно, её файлы удалил антивирус.\n{e}"))?;
    // Окно игры появляется не сразу: без паузы кажется, что ничего не произошло.
    thread::sleep(Duration::from_secs(2));
    window::close();
    Ok(())
}

fn fail(text: String, action: Action, installed: Option<Version>) {
    let play = installed.filter(|_| action != Action::Play);
    window::show(View {
        title: "Не получилось".into(),
        text,
        failed: true,
        main: Some(("Повторить", action)),
        second: play.map(|_| ("Играть", Action::Play)),
        ..View::default()
    });
}
