//! Значок окна и панели задач: тот же, что у exe (`game.rc`).

use bevy::{ecs::system::NonSendMarker, prelude::*, window::PrimaryWindow, winit::WINIT_WINDOWS};

pub struct IconPlugin;

impl Plugin for IconPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            set.run_if(|mut done: Local<bool>| !std::mem::replace(&mut *done, true)),
        );
    }
}

/// Окна winit живут в главном потоке.
fn set(_: NonSendMarker, window: Single<Entity, With<PrimaryWindow>>) {
    use winit::{
        dpi::PhysicalSize,
        platform::windows::{IconExtWindows, WindowExtWindows},
        window::Icon,
    };
    let icon = |size| {
        Icon::from_resource(1, Some(PhysicalSize::new(size, size)))
            .inspect_err(|error| warn!("Значок окна не загрузился: {error}"))
            .ok()
    };
    WINIT_WINDOWS.with_borrow(|windows| {
        if let Some(window) = windows.get_window(*window) {
            window.set_window_icon(icon(32));
            window.set_taskbar_icon(icon(256));
        }
    });
}
