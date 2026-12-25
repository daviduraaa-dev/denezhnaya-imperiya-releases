//! Вертикальная синхронизация. F2 переключает её на ходу, ключ `--no-vsync` выключает при запуске.
//! Окно настроек (задача 09) меняет тот же ресурс [`Vsync`].

use bevy::{
    prelude::*,
    window::{PresentMode, PrimaryWindow},
};

/// Включена — кадров не больше частоты экрана и картинка не рвётся; выключена — без ограничения.
#[derive(Resource, Clone, Copy, PartialEq, Eq, Debug)]
pub struct Vsync(pub bool);

impl Vsync {
    /// В замерах частоту экрана не ждём.
    pub fn from_args() -> Self {
        let off = ["--no-vsync", "--bench", "--tour"];
        Self(!std::env::args().any(|a| off.contains(&a.as_str())))
    }

    /// `Auto…` сам берёт режим, который умеет видеокарта.
    pub fn present_mode(self) -> PresentMode {
        if self.0 {
            PresentMode::AutoVsync
        } else {
            PresentMode::AutoNoVsync
        }
    }
}

pub struct DisplayPlugin(pub Vsync);

impl Plugin for DisplayPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(self.0).add_systems(
            Update,
            (toggle, apply.run_if(resource_changed::<Vsync>)).chain(),
        );
    }
}

fn toggle(
    keys: Res<ButtonInput<KeyCode>>,
    mut vsync: ResMut<Vsync>,
    session: Option<Res<crate::city::simulation::Session>>,
) {
    if keys.just_pressed(KeyCode::F2) {
        vsync.0 = !vsync.0;
        if let Some(session) = session {
            session.send(di_core::Command::Vsync(vsync.0));
        }
    }
}

fn apply(vsync: Res<Vsync>, mut window: Single<&mut Window, With<PrimaryWindow>>) {
    window.present_mode = vsync.present_mode();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn f2_switches_the_window_there_and_back() {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .add_plugins(DisplayPlugin(Vsync(true)));
        let window = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        let mut press = || {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            keys.press(KeyCode::F2);
            app.update();
            app.world().get::<Window>(window).unwrap().present_mode
        };
        assert_eq!(press(), PresentMode::AutoNoVsync);
        assert_eq!(press(), PresentMode::AutoVsync);
    }
}
