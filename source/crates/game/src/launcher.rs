//! Отдельное окно запуска. Ищет игру рядом с собой, не зависит от PATH.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use bevy::prelude::*;
use di_game::lobby::{self, LobbyPlugin};

fn main() -> AppExit {
    if lobby::repaired() {
        return AppExit::Success;
    }
    lobby::speak(lobby::Preferences::read());
    App::new()
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: lobby::launcher_title(),
                        resolution: (1120, 630).into(),
                        ..default()
                    }),
                    ..default()
                })
                .set(AssetPlugin {
                    file_path: lobby::assets_folder().to_string_lossy().into_owned(),
                    ..default()
                }),
        )
        .add_plugins(LobbyPlugin::Launcher)
        .add_systems(Startup, |mut commands: Commands| {
            commands.spawn(Camera2d);
        })
        .run()
}
