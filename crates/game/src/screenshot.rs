//! Снимок экрана: F12 — в папку `screenshots`; `--screenshot файл.png` — сделать снимок и выйти,
//! чтобы проверять графику запуском без участия человека.

use std::path::PathBuf;

use crate::city::{arg, stream::CityStage};
use bevy::{
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk},
};

/// Через сколько секунд после постройки города снимать по ключу: успевает обновиться счётчик кадров.
const DELAY: f32 = 1.5;

pub struct ScreenshotPlugin;

impl Plugin for ScreenshotPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, capture_on_key);
        let mut args = std::env::args_os().skip_while(|arg| arg != "--screenshot");
        if let Some(path) = args.nth(1) {
            app.insert_resource(CaptureAndExit {
                path: path.into(),
                delay: arg("--delay").and_then(|s| s.parse().ok()).unwrap_or(DELAY),
            })
            .add_systems(Update, capture_and_exit);
        }
    }
}

fn capture_on_key(keys: Res<ButtonInput<KeyCode>>, time: Res<Time<Real>>, mut commands: Commands) {
    if keys.just_pressed(KeyCode::F12) {
        if let Err(error) = std::fs::create_dir_all("screenshots") {
            error!("папка screenshots: {error}");
            return;
        }
        let path = format!("screenshots/{}.png", time.elapsed().as_millis());
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(path));
    }
}

#[derive(Resource)]
struct CaptureAndExit {
    path: PathBuf,
    /// Секунд после постройки города.
    delay: f32,
}

fn capture_and_exit(
    target: Res<CaptureAndExit>,
    time: Res<Time<Real>>,
    stage: Res<State<CityStage>>,
    mut ready: Local<f32>,
    mut taken: Local<bool>,
    mut commands: Commands,
) {
    if *stage.get() == CityStage::Ready {
        *ready += time.delta_secs();
    }
    if *taken || *ready < target.delay {
        return;
    }
    *taken = true;
    commands
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(target.path.clone()))
        .observe(
            |_: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>| {
                exit.write(AppExit::Success);
            },
        );
}
