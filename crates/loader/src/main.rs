//! Загрузчик: один exe, который скачивает игру, обновляет её и запускает.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod sys;
mod update;
mod window;

use std::{
    path::PathBuf,
    process::Command,
    thread,
    time::{Duration, Instant},
};
use sys::Site;
use update::{GAME, Stage, Version, show_version};
use window::{Action, View};

/// Единственная настройка: папка на сервере, где лежат `latest.txt` и архив игры.
/// Для проверки её можно подменить при сборке: `LOADER_ADDRESS=http://127.0.0.1:8000/`.
const ADDRESS: &str = match option_env!("LOADER_ADDRESS") {
    Some(address) => address,
    None => {
        "https://github.com/daviduraaa-dev/denezhnaya-imperiya-releases/releases/latest/download/"
    }
};

fn main() {
    window::run(|action| {
        let result = match action {
            Action::Check => check(),
            Action::Update => update(),
            Action::Play => play(),
        };
        if let Err(text) = result {
            let version = folder().ok().and_then(|dir| update::installed(&dir));
            fail(text, action, version);
        }
    });
}

fn site() -> Result<Site, String> {
    Site::parse(ADDRESS).ok_or_else(|| "Адрес сервера в загрузчике записан неверно.".into())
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
    let release = match (update::latest(&site()?), installed) {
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
    let new = show_version(release.version);
    let size = megabytes(release.size);
    match installed {
        Some(version) if version >= release.version => return play(),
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
                "Нужно скачать {size:.0} МБ. Игра и партии будут в папке\n{}",
                dir.display()
            ),
            main: Some(("Скачать", Action::Update)),
            ..View::default()
        }),
    }
    Ok(())
}

fn update() -> Result<(), String> {
    window::show(View {
        title: "Скачиваем".into(),
        text: "Соединяемся с сервером".into(),
        progress: Some(0.),
        ..View::default()
    });
    let dir = folder()?;
    let site = site()?;
    let release = update::latest(&site)?;
    let version = show_version(release.version);
    let total = megabytes(release.size);
    let mut shown = Instant::now();
    let mut mark = (Instant::now(), 0);
    let mut speed = None;
    update::update(&dir, &site, &release, &mut |stage| {
        if matches!(stage, Stage::Download(_) | Stage::Unpack(_))
            && shown.elapsed() < Duration::from_millis(100)
        {
            return;
        }
        shown = Instant::now();
        window::show(match stage {
            Stage::Download(done) => {
                let seconds = mark.0.elapsed().as_secs_f64();
                if seconds >= 1. {
                    speed = Some(megabytes(done - mark.1) / seconds);
                    mark = (Instant::now(), done);
                }
                let speed = speed.map_or(String::new(), |s| {
                    format!("\n{s:.1} МБ/с").replace('.', ",")
                });
                View {
                    title: format!("Скачиваем версию {version}"),
                    text: format!("{:.0} из {total:.0} МБ{speed}", megabytes(done)),
                    progress: Some((done as f64 / release.size as f64) as f32),
                    ..View::default()
                }
            }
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
    })?;
    play()
}

fn play() -> Result<(), String> {
    window::show(View {
        title: "Запускаем игру".into(),
        ..View::default()
    });
    let dir = folder()?;
    Command::new(dir.join(GAME))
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

fn megabytes(bytes: u64) -> f64 {
    bytes as f64 / 1e6
}
