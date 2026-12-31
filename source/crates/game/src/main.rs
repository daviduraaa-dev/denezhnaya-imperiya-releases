//! Приложение «Денежная империя»: графика, ввод, интерфейс и звук на Bevy.
//! Экономика и данные — в `di_core`.
//!
//! Ключи запуска для проверок: `--city N`, `--view x,y,z,tx,ty,tz`, `--sample-buildings`,
//! `--screenshot файл.png`, `--bench`, `--tour`, `--bench-map` и `--bench-pace` (см. `bench.rs`), `--size ШхВ`, `--no-vsync`,
//! `--map` (открыть карту и в проверочных запусках), `--demo-store` (см. `map/demo.rs`), `--demo-menu` (см. `menu_demo.rs`), `--demo-person` и `--demo-rooms` (см. `person/demo.rs`), `--demo-windows`, `--demo-business`, `--demo-bank`, `--demo-accounts`, `--demo-reports`, `--demo-prospect`, `--demo-bid`, `--demo-victory`, `--demo-ruin` и `--demo-events` (см. `windows/demo.rs`), `--demo-toon` (см. `toon_demo.rs`), `--demo-crowd` и `--people N` (см. `crowd/demo.rs`), `--demo-freight` (см. `traffic/demo.rs`), `--demo-looks` (см. `map/looks_demo.rs`), `--demo-sound` (см. `sound/demo.rs`), `--demo-net-host` и `--demo-net-join` (см. `network_demo.rs`), `--saves папка`, `--logo-file картинка` (вместо окна выбора файла), `--erase` (`--demo-menu` удаляет партию), `--net-local` (сеть только внутри компьютера), `--net-host` (открыть партию для друзей, адрес и код — в консоль).
//!
//! Без ключей игра открывается главным меню (`di_game::lobby`); `--direct` и `--slot N` сразу
//! открывают партию, как и все проверочные ключи. Отдельное окно запуска — `launcher.rs`.

// В выпускной сборке рядом с игрой не открывается консоль.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod art;
mod bench;
mod chat;
mod city;
mod company;
mod crowd;
mod display;
mod film;
mod frame_counter;
mod graph;
mod hud;
mod lines;
mod map;
mod menu_demo;
mod minimap;
mod navigation;
mod network;
mod network_demo;
mod notices;
mod person;
#[cfg(feature = "profile")]
mod profile;
mod quotes;
mod screenshot;
mod sound;
mod stickers;
mod toon_demo;
mod traffic;
mod widgets;
mod windows;

use bevy::{
    camera_controller::free_camera::FreeCameraPlugin, log::LogPlugin, prelude::*,
    window::WindowResolution,
};
use di_game::lobby::{LobbyPlugin, Preferences};
use di_lang::tr;

/// Ключи, с которыми меню не показывается: партия или проверка открываются сразу.
const DIRECT: [&str; 36] = [
    "--direct",
    "--slot",
    "--city",
    "--view",
    "--bench",
    "--tour",
    "--screenshot",
    "--sample-buildings",
    "--bench-map",
    "--bench-pace",
    "--demo-store",
    "--demo-person",
    "--demo-rooms",
    "--demo-windows",
    "--demo-bank",
    "--demo-business",
    "--demo-accounts",
    "--demo-reports",
    "--demo-prospect",
    "--demo-events",
    "--demo-managers",
    "--demo-spirit",
    "--demo-bid",
    "--demo-victory",
    "--demo-ruin",
    "--demo-hour",
    "--demo-toon",
    "--demo-crowd",
    "--demo-freight",
    "--demo-looks",
    "--demo-sound",
    "--map",
    "--layer",
    "--fly",
    "--film-looks",
    "--demo-film",
];

fn main() -> AppExit {
    // Обновление оборвалось, и лаунчера может не быть на месте: прежнюю версию вернёт игра.
    if di_game::lobby::repaired() {
        return AppExit::Success;
    }
    // `--net-wait` — прогон окон в чужой партии: к ней идут через меню
    let direct = std::env::args().any(|a| DIRECT.contains(&a.as_str()))
        && !std::env::args().any(|a| a == "--net-wait");
    let prefs = Preferences::read();
    di_game::lobby::speak(prefs);
    let size = city::arg("--size").and_then(|text| {
        let (w, h) = text.split_once('x')?;
        Some((w.parse().ok()?, h.parse().ok()?))
    });
    // заданный размер — в точках экрана, а не в единицах Windows
    let resolution = match size {
        Some((w, h)) => WindowResolution::new(w, h).with_scale_factor_override(1.0),
        None if direct => WindowResolution::new(1280, 720),
        None => {
            let (w, h) = prefs.size();
            WindowResolution::new(w, h).with_scale_factor_override(1.0)
        }
    };
    let mut vsync = display::Vsync::from_args();
    if !direct {
        vsync.0 &= prefs.vsync;
    }
    let window = Window {
        title: tr!("Денежная империя"),
        resolution,
        present_mode: vsync.present_mode(),
        decorations: !film::filming(),
        position: if film::filming() {
            // за краем экрана: съёмка не мешает работать
            WindowPosition::At(IVec2::new(-6000, 0))
        } else {
            WindowPosition::Automatic
        },
        mode: if direct {
            bench::window_mode()
        } else {
            prefs.mode()
        },
        ..default()
    };
    App::new()
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(window),
                    ..default()
                })
                .set(AssetPlugin {
                    file_path: city::assets_folder().to_string_lossy().into_owned(),
                    ..default()
                })
                .set(LogPlugin {
                    #[cfg(feature = "profile")]
                    custom_layer: profile::layer,
                    ..default()
                }),
        )
        .add_plugins((
            if direct {
                LobbyPlugin::Direct
            } else {
                LobbyPlugin::Game
            },
            navigation::NavigationPlugin,
            (menu_demo::MenuDemoPlugin, network_demo::NetworkDemoPlugin),
            FreeCameraPlugin,
            (city::CityPlugin, crowd::CrowdPlugin, traffic::TrafficPlugin),
            map::MapPlugin,
            person::PersonPlugin,
            widgets::WidgetsPlugin,
            (
                hud::HudPlugin,
                network::NetworkPlugin,
                company::CompanyPlugin,
                chat::ChatPlugin,
                notices::NoticesPlugin,
            ),
            lines::LinesPlugin,
            windows::WindowsPlugin,
            (display::DisplayPlugin(vsync), sound::SoundPlugin),
            frame_counter::FrameCounterPlugin,
            (screenshot::ScreenshotPlugin, toon_demo::ToonDemoPlugin),
            (bench::BenchPlugin, film::FilmPlugin),
        ))
        .run()
}
