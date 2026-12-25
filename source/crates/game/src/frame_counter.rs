//! Счётчик кадров в углу экрана: кадры/с, среднее и худшее время кадра за последние полсекунды.
//! Худший кадр важен: цель проекта — без кадров дольше 33 мс. F3 скрывает и показывает.

use bevy::{prelude::*, time::Real};

use crate::display::Vsync;

/// Как часто обновляется надпись, с.
const PERIOD: f32 = 0.5;

pub struct FrameCounterPlugin;

impl Plugin for FrameCounterPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_label)
            .add_systems(Update, (toggle_label, count_frames));
    }
}

#[derive(Component)]
struct FrameLabel;

#[derive(Default)]
struct Frames {
    count: u32,
    total: f32,
    worst: f32,
}

impl Frames {
    /// Учесть кадр; раз в [`PERIOD`] — вернуть надпись и начать заново.
    fn add(&mut self, seconds: f32) -> Option<String> {
        self.count += 1;
        self.total += seconds;
        self.worst = self.worst.max(seconds);
        if self.total < PERIOD {
            return None;
        }
        let Self {
            count,
            total,
            worst,
        } = std::mem::take(self);
        let mean = total / count as f32;
        Some(format!(
            "{:.0} FPS   {:.1} ms   max {:.1} ms",
            1.0 / mean,
            mean * 1000.0,
            worst * 1000.0
        ))
    }
}

fn spawn_label(mut commands: Commands) {
    commands.spawn((
        FrameLabel,
        Text::default(),
        TextFont::from_font_size(16.0),
        TextShadow {
            offset: Vec2::ONE,
            ..default()
        },
        Node {
            position_type: PositionType::Absolute,
            bottom: px(6),
            right: px(12),
            ..default()
        },
        GlobalZIndex(i32::MAX),
        if crate::film::filming() {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        },
    ));
}

fn count_frames(
    time: Res<Time<Real>>,
    vsync: Res<Vsync>,
    mut frames: Local<Frames>,
    mut label: Single<&mut Text, With<FrameLabel>>,
) {
    if let Some(text) = frames.add(time.delta_secs()) {
        let vsync = if vsync.0 { "on" } else { "off" };
        label.0 = format!("{text}   VSync {vsync}");
    }
}

fn toggle_label(
    keys: Res<ButtonInput<KeyCode>>,
    mut label: Single<&mut Visibility, With<FrameLabel>>,
) {
    if keys.just_pressed(KeyCode::F3) {
        label.toggle_visible_hidden();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_mean_and_worst_then_starts_over() {
        let mut frames = Frames::default();
        for _ in 0..8 {
            assert_eq!(frames.add(0.05), None);
        }
        let text = frames.add(0.14).unwrap();
        assert_eq!(text, "17 FPS   60.0 ms   max 140.0 ms");
        assert_eq!(frames.count, 0);
    }
}
