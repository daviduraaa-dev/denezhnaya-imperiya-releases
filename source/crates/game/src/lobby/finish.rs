//! Кнопки лаунчера, меню и города. Блик проходит один раз при наведении
//! или выборе с клавиатуры. В покое ни цвет, ни градиент не меняются.
use super::{Preferences, Quality};
use bevy::prelude::*;

#[derive(Component, Clone, Copy, Default, PartialEq, Eq)]
pub enum Feedback {
    #[default]
    Idle,
    Focus,
    Hover,
    Pressed,
}

impl Feedback {
    pub fn new(hover: bool, selected: bool, held: bool) -> Self {
        match (hover, selected, held) {
            (true, _, true) => Self::Pressed,
            (true, _, _) => Self::Hover,
            (_, true, _) => Self::Focus,
            _ => Self::Idle,
        }
    }
}

#[derive(Component)]
pub(super) struct Finish {
    base: Color,
    progress: f32,
}

pub fn button_finish(base: Color) -> impl Bundle {
    let bevel = LinearGradient::to_bottom(vec![
        ColorStop::new(Color::srgba(1., 1., 1., 0.24), percent(0)),
        ColorStop::new(Color::srgba(1., 1., 1., 0.07), percent(9)),
        ColorStop::new(Color::srgba(1., 1., 1., 0.01), percent(52)),
        ColorStop::new(Color::srgba(0., 0., 0., 0.18), percent(100)),
    ]);
    (
        Feedback::Idle,
        Finish { base, progress: 1. },
        BackgroundColor(base),
        BackgroundGradient::from(bevel),
    )
}

pub(super) fn animate(
    time: Res<Time<Real>>,
    prefs: Res<Preferences>,
    mut buttons: Query<(
        Ref<Feedback>,
        &mut Finish,
        &mut BackgroundColor,
        &mut BackgroundGradient,
    )>,
) {
    for (state, mut finish, mut color, mut gradient) in &mut buttons {
        if state.is_changed() {
            let base = finish.base;
            let tint = match *state {
                Feedback::Idle => base,
                Feedback::Focus => base.mix(&Color::WHITE, 0.12),
                Feedback::Hover => base.mix(&Color::WHITE, 0.20),
                Feedback::Pressed => base.mix(&Color::BLACK, 0.24),
            };
            color.set_if_neq(BackgroundColor(tint));
            finish.progress = if matches!(*state, Feedback::Hover | Feedback::Focus)
                && prefs.quality != Quality::Minimal
            {
                0.
            } else {
                1.
            };
            if finish.progress == 1. && gradient.0.len() > 1 {
                gradient.0.truncate(1);
            }
        }
        if finish.progress >= 1. {
            continue;
        }
        finish.progress += time.delta_secs().min(0.08) / 0.65;
        if finish.progress >= 1. {
            gradient.0.truncate(1);
            continue;
        }
        if gradient.0.len() == 1 {
            let shine = LinearGradient::new(
                1.9,
                vec![
                    ColorStop::auto(Color::NONE),
                    ColorStop::auto(Color::srgba(1., 0.96, 0.82, 0.28)),
                    ColorStop::auto(Color::NONE),
                ],
            );
            gradient.0.push(Gradient::Linear(shine));
        }
        if let Gradient::Linear(shine) = &mut gradient.0[1] {
            let x = finish.progress * 140. - 20.;
            for (stop, offset) in shine.stops.iter_mut().zip([-19., 0., 19.]) {
                stop.point = percent(x + offset);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn sheen_ends_and_minimal_quality_still_highlights_hover() {
        let mut app = App::new();
        app.init_resource::<Time<Real>>()
            .init_resource::<Preferences>()
            .add_systems(Update, animate);
        let id = app.world_mut().spawn(button_finish(Color::BLACK)).id();
        let layers = |app: &App| app.world().get::<BackgroundGradient>(id).unwrap().0.len();
        app.world_mut().entity_mut(id).insert(Feedback::Hover);
        app.update();
        assert_eq!(layers(&app), 2);
        for _ in 0..15 {
            app.world_mut()
                .resource_mut::<Time<Real>>()
                .advance_by(Duration::from_millis(60));
            app.update();
        }
        assert_eq!(layers(&app), 1);
        app.world_mut().entity_mut(id).insert(Feedback::Idle);
        app.update();
        app.world_mut().resource_mut::<Preferences>().quality = Quality::Minimal;
        app.world_mut().entity_mut(id).insert(Feedback::Hover);
        app.update();
        assert_eq!(layers(&app), 1);
        assert_ne!(
            app.world().get::<BackgroundColor>(id).unwrap().0,
            Color::BLACK
        );
    }
}
