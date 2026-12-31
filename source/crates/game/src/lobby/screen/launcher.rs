//! Единый лаунчер. Профиль игры определяет оформление и доступные действия.
use super::*;
use bevy::ui::UiGlobalTransform;
use di_lang::tr;

const ICE: Color = Color::srgb_u8(117, 234, 225);
const BAR: Color = Color::srgb_u8(6, 16, 26);
const DIM: Color = Color::srgba(0.02, 0.048, 0.087, 0.9);
const FRAME: Vec2 = Vec2::new(400., 480.);
const COLUMNS: usize = 8;
const FRAMES: usize = 32;

struct Scene {
    panorama: Handle<Image>,
    actor: Handle<Image>,
}

#[derive(Resource)]
pub(in crate::lobby) struct Artwork {
    empire: Scene,
    iskromir: Scene,
    play_icon: Handle<Image>,
}

pub(in crate::lobby) fn load(mut commands: Commands, assets: Res<AssetServer>) {
    // Держим обе сцены в памяти при смене вкладок. Атласы содержат
    // по 32 ракурса, рассчитанных из 3D-моделей в tools/launcher.
    commands.insert_resource(Artwork {
        empire: Scene {
            panorama: assets.load("ui/river.png"),
            actor: assets.load("ui/entrepreneur.png"),
        },
        iskromir: Scene {
            panorama: assets.load("ui/valley.png"),
            actor: assets.load("ui/traveller.png"),
        },
        play_icon: assets.load("ui/play.png"),
    });
}

#[derive(Component)]
pub(in crate::lobby) struct Figure;

#[derive(Component)]
pub(in crate::lobby) struct Backdrop;

fn frame(turn: f32) -> Rect {
    let i = turn.round().rem_euclid(FRAMES as f32) as usize;
    let min = Vec2::new((i % COLUMNS) as f32, (i / COLUMNS) as f32) * FRAME;
    Rect {
        min,
        max: min + FRAME,
    }
}

fn crop(source: Vec2, viewport: Vec2, cursor: Option<Vec2>) -> Rect {
    let scale = (source / viewport).min_element();
    let visible = viewport * scale;
    // Короткий ход фона в пределах исходной текстуры, даже в узком окне.
    if let Some(offset) = cursor {
        let travel = visible * 0.016;
        let center = source / 2. + travel * offset.clamp(Vec2::NEG_ONE, Vec2::ONE);
        Rect::from_center_size(center, visible - travel * 2.)
    } else {
        Rect::from_center_size(source / 2., visible)
    }
}

#[derive(Component)]
pub(in crate::lobby) struct Link;

type ChangedLinks = (With<Link>, Changed<Feedback>);

pub(in crate::lobby) fn highlight(
    mut links: Query<(&Feedback, &mut BackgroundColor), ChangedLinks>,
) {
    for (state, mut background) in &mut links {
        background.0 = match state {
            Feedback::Idle => Color::NONE,
            Feedback::Pressed => Color::srgba(1., 1., 1., 0.2),
            Feedback::Hover | Feedback::Focus => Color::srgba(1., 1., 1., 0.10),
        };
    }
}

pub(in crate::lobby) fn panorama(
    window: Single<&Window, With<PrimaryWindow>>,
    prefs: Res<Preferences>,
    time: Res<Time<Real>>,
    images: Res<Assets<Image>>,
    mut cursor: Local<Vec2>,
    mut back: Query<&mut ImageNode, With<Backdrop>>,
) {
    let size = window.size();
    if size.min_element() <= 0. {
        return;
    }
    let offset = (prefs.quality != Quality::Minimal).then(|| {
        let target = window.cursor_position().unwrap_or(size * 0.5) / size * 2. - Vec2::ONE;
        *cursor = if target.distance_squared(*cursor) < 0.000001 {
            target
        } else {
            cursor.lerp(target, 1. - (-9. * time.delta_secs()).exp())
        };
        *cursor
    });
    for mut image in &mut back {
        if let Some(asset) = images.get(&image.image) {
            let rect = Some(crop(asset.size_f32(), size, offset));
            if image.rect != rect {
                image.rect = rect;
            }
        }
    }
}

pub(in crate::lobby) fn rotate(
    mut lobby: ResMut<Lobby>,
    window: Single<&Window, With<PrimaryWindow>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut drag: Local<Option<f32>>,
    mut figures: Query<(&ComputedNode, &UiGlobalTransform, &mut ImageNode), With<Figure>>,
) {
    let Ok((node, tr, mut image)) = figures.single_mut() else {
        *drag = None;
        return;
    };
    if mouse.pressed(MouseButton::Left)
        && let Some(pos) = window.physical_cursor_position()
    {
        if mouse.just_pressed(MouseButton::Left) {
            *drag = node.contains_point(*tr, pos).then_some(pos.x);
        }
        if let Some(prev) = drag.as_mut() {
            if *prev != pos.x && node.size().x > 0. {
                lobby.rotation = (lobby.rotation - (pos.x - *prev) * FRAMES as f32 / node.size().x)
                    .rem_euclid(FRAMES as f32);
            }
            *prev = pos.x;
        }
    } else {
        *drag = None;
    }
    let next = Some(frame(lobby.rotation));
    if image.rect != next {
        image.rect = next;
    }
}

fn stretch() -> Node {
    Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        height: percent(100),
        ..default()
    }
}

fn center() -> Node {
    Node {
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        ..default()
    }
}

fn accent(title: Title) -> Color {
    match title {
        Title::Empire => GOLD,
        Title::Iskromir => ICE,
    }
}

fn emblem(p: &mut ChildSpawnerCommands, title: Title) {
    match title {
        Title::Empire => {
            p.spawn(Node {
                height: px(28),
                column_gap: px(3),
                align_items: AlignItems::End,
                ..default()
            })
            .with_children(|p| {
                for h in [12, 19, 27] {
                    p.spawn((
                        Node {
                            width: px(7),
                            height: px(h),
                            ..default()
                        },
                        BackgroundGradient::from(LinearGradient::to_bottom(vec![
                            ColorStop::percent(Color::srgb_u8(255, 226, 158), 0),
                            ColorStop::percent(Color::srgb_u8(210, 143, 54), 100),
                        ])),
                    ));
                }
            });
        }
        Title::Iskromir => {
            p.spawn((
                Node {
                    width: px(20),
                    height: px(20),
                    margin: UiRect::horizontal(px(5)),
                    ..default()
                },
                UiTransform::from_rotation(Rot2::degrees(45.)),
                BackgroundGradient::from(LinearGradient::to_bottom_right(vec![
                    ColorStop::percent(Color::WHITE, 0),
                    ColorStop::percent(ICE, 48),
                    ColorStop::percent(Color::srgb_u8(29, 147, 160), 49),
                    ColorStop::percent(Color::srgb_u8(13, 76, 122), 100),
                ])),
            ));
        }
    }
}

impl Layout<'_> {
    fn link(
        &mut self,
        p: &mut ChildSpawnerCommands,
        action: Action,
        name: impl ToString,
        active: bool,
        news: bool,
    ) {
        let game = if let Action::Choose(title) = action {
            Some(title)
        } else {
            None
        };
        let color = if active {
            game.map_or(GOLD, accent)
        } else {
            IVORY
        };
        p.spawn((
            self.control(action),
            Link,
            Feedback::Idle,
            BackgroundColor(Color::NONE),
            Node {
                height: percent(100),
                column_gap: px(13),
                padding: UiRect::horizontal(px(if game.is_some() { 26 } else { 20 })),
                border: UiRect::bottom(px(4)),
                ..center()
            },
            BorderColor::all(if active { color } else { Color::NONE }),
        ))
        .with_children(|p| {
            if let Some(game) = game {
                emblem(p, game)
            }
            p.spawn(label(
                name,
                &self.font,
                if game.is_some() { 22. } else { 19. },
                color,
            ));
            if news {
                p.spawn((
                    Node {
                        width: px(10),
                        height: px(10),
                        border_radius: BorderRadius::MAX,
                        ..default()
                    },
                    BackgroundColor(GOLD),
                ));
            }
        });
    }

    fn header(&mut self, p: &mut ChildSpawnerCommands, title: Title, lobby: &Lobby) {
        let page = lobby.page;
        p.spawn((
            Node {
                position_type: PositionType::Absolute,
                top: px(0),
                width: percent(100),
                height: px(78),
                padding: UiRect::horizontal(px(30)),
                align_items: AlignItems::Center,
                border: UiRect::bottom(px(1)),
                ..default()
            },
            BackgroundColor(BAR),
            BorderColor::all(Color::srgb_u8(49, 71, 84)),
        ))
        .with_children(|p| {
            for (id, name) in [
                (Title::Empire, tr!("Денежная империя")),
                (Title::Iskromir, tr!("Искромир")),
            ] {
                self.link(p, Action::Choose(id), name, title == id, false)
            }
            p.spawn(Node {
                flex_grow: 1.,
                ..default()
            });
            if title == Title::Empire {
                self.link(
                    p,
                    Action::Page(Page::News),
                    tr!("Обновления"),
                    page == Page::News,
                    lobby.updates.as_ref().is_some_and(|u| u.has_new()),
                );
                self.link(
                    p,
                    Action::Page(Page::Settings),
                    tr!("Настройки"),
                    page == Page::Settings,
                    false,
                );
            }
            let language = lobby.draft.language.name();
            self.link(p, Action::Language, language, false, false);
            p.spawn((
                Node {
                    width: px(1),
                    height: px(25),
                    margin: UiRect::horizontal(px(10)),
                    ..default()
                },
                BackgroundColor(Color::srgb_u8(65, 80, 96)),
            ));
            self.link(p, Action::Exit, tr!("Выход"), false, false);
        });
    }

    fn play(&mut self, p: &mut ChildSpawnerCommands, icon: &Handle<Image>, ready: bool) {
        let base = Color::srgb_u8(167, 66, 19);
        p.spawn((
            self.control(Action::Run),
            Node {
                width: percent(100),
                height: px(72),
                column_gap: px(16),
                border: UiRect::all(px(2)),
                border_radius: BorderRadius::all(px(7)),
                ..center()
            },
            button_finish(base),
            BorderColor::all(Color::srgb_u8(255, 179, 76)),
            BoxShadow::new(Color::srgba(0., 0., 0., 0.45), px(0), px(6), px(1), px(18)),
        ))
        .with_children(|p| {
            p.spawn((
                ImageNode::new(icon.clone()),
                Node {
                    width: px(27),
                    height: px(30),
                    ..default()
                },
            ));
            p.spawn(label(tr!("ИГРАТЬ"), &self.font, 30., IVORY));
        });
        p.spawn(Node {
            width: percent(100),
            column_gap: px(9),
            align_items: AlignItems::Center,
            ..default()
        })
        .with_children(|p| {
            p.spawn((
                Node {
                    width: px(9),
                    height: px(9),
                    border_radius: BorderRadius::MAX,
                    ..default()
                },
                BackgroundColor(if ready { ICE } else { GOLD }),
            ));
            p.spawn(label(
                if ready {
                    tr!("Игра готова")
                } else {
                    tr!("Проверьте установку")
                },
                &self.font,
                15.,
                SOFT,
            ));
            p.spawn(Node {
                flex_grow: 1.,
                ..default()
            });
            p.spawn(label(
                tr!("Версия {version}", version = env!("CARGO_PKG_VERSION")),
                &self.font,
                15.,
                SOFT,
            ));
        });
    }

    fn pitch(
        &mut self,
        p: &mut ChildSpawnerCommands,
        title: Title,
        lobby: &Lobby,
        icon: &Handle<Image>,
    ) {
        let empire = title == Title::Empire;
        let color = accent(title);
        let genre = if empire {
            tr!("ЭКОНОМИЧЕСКАЯ СТРАТЕГИЯ")
        } else {
            tr!("ВОКСЕЛЬНАЯ ПЕСОЧНИЦА")
        };
        p.spawn(Node {
            width: px(490),
            flex_direction: FlexDirection::Column,
            row_gap: px(18),
            ..default()
        })
        .with_children(|p| {
            p.spawn(Node {
                align_items: AlignItems::Center,
                column_gap: px(12),
                ..default()
            })
            .with_children(|p| {
                p.spawn((
                    Node {
                        width: px(37),
                        height: px(2),
                        ..default()
                    },
                    BackgroundColor(color),
                ));
                p.spawn(label(genre, &self.font, 17., color));
            });
            if empire {
                p.spawn(Node {
                    flex_direction: FlexDirection::Column,
                    ..default()
                })
                .with_children(|p| {
                    for (name, fg) in [(tr!("ДЕНЕЖНАЯ"), IVORY), (tr!("ИМПЕРИЯ"), GOLD)]
                    {
                        p.spawn((
                            label(name, &self.font, 74., fg),
                            bevy::text::LineHeight::Px(77.),
                        ));
                    }
                });
            } else {
                p.spawn(label(tr!("СКОРО"), &self.font, 91., IVORY));
            }
            p.spawn((
                Node {
                    width: percent(100),
                    flex_direction: FlexDirection::Column,
                    row_gap: px(18),
                    padding: UiRect::all(px(23)),
                    border: UiRect::all(px(1)),
                    border_radius: BorderRadius::all(px(10)),
                    ..default()
                },
                BackgroundColor(DIM),
                BorderColor::all(if empire {
                    BRASS
                } else {
                    Color::srgb_u8(83, 164, 177)
                }),
            ))
            .with_children(|p| match title {
                Title::Empire => self.empire(p, icon, lobby),
                Title::Iskromir => self.iskromir(p),
            });
            if empire {
                self.update_notice(p, lobby);
            }
        });
    }

    fn empire(&mut self, p: &mut ChildSpawnerCommands, icon: &Handle<Image>, lobby: &Lobby) {
        let text = tr!(
            "Откройте первый магазин, наладьте поставки и постройте сеть предприятий в 200 городах."
        );
        // Уведомлению об обновлении нужно место.
        if !lobby.updates.as_ref().is_some_and(|u| u.is_notable()) {
            p.spawn(label(text, &self.font, 21., IVORY));
        }
        self.play(p, icon, game_path().is_ok());
        if let Some(error) = &lobby.message {
            p.spawn(label(error, &self.font, 16., ALARM));
        }
    }

    fn iskromir(&self, p: &mut ChildSpawnerCommands) {
        let world = tr!(
            "Исследуйте мир из блоков в одиночку или вместе с друзьями. \
                     Добывайте руду, мастерите инструменты и стройте поселения."
        );
        let night =
            tr!("До темноты успейте поставить оберег. Ночью на охоту выходят катуны и тенники.");
        p.spawn(label(world, &self.font, 22., IVORY));
        p.spawn(label(night, &self.font, 20., ICE));
    }

    fn character(&mut self, p: &mut ChildSpawnerCommands, title: Title, scene: &Scene, turn: f32) {
        let color = accent(title);
        p.spawn(Node {
            width: px(490),
            height: px(526),
            ..center()
        })
        .with_children(|p| {
            p.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    top: px(286),
                    width: px(326),
                    height: px(326),
                    border_radius: BorderRadius::MAX,
                    border: UiRect {
                        left: px(3),
                        right: px(3),
                        top: px(14),
                        bottom: px(14),
                    },
                    ..default()
                },
                UiTransform {
                    scale: Vec2::new(1., 0.16),
                    ..default()
                },
                BackgroundColor(DIM),
                BorderColor::all(color),
            ));
            p.spawn((
                Figure,
                ImageNode {
                    rect: Some(frame(turn)),
                    ..ImageNode::new(scene.actor.clone())
                },
                Node {
                    position_type: PositionType::Absolute,
                    top: px(0),
                    width: px(FRAME.x),
                    height: px(FRAME.y),
                    ..default()
                },
            ));
            for (step, glyph) in [(-1, "‹"), (1, "›")] {
                p.spawn((
                    self.control(Action::Turn(step)),
                    Node {
                        position_type: PositionType::Absolute,
                        left: px(if step < 0 { 10 } else { 426 }),
                        top: px(217),
                        width: px(54),
                        height: px(54),
                        border_radius: BorderRadius::MAX,
                        border: UiRect::all(px(2)),
                        ..center()
                    },
                    BorderColor::all(color),
                    button_finish(DIM),
                ))
                .with_children(|p| {
                    p.spawn(label(glyph, &self.font, 38., IVORY));
                });
            }
            p.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    bottom: px(0),
                    padding: UiRect::axes(px(15), px(7)),
                    border_radius: BorderRadius::all(px(17)),
                    ..center()
                },
                BackgroundColor(DIM),
            ))
            .with_children(|p| {
                p.spawn(label(tr!("Вращать мышью"), &self.font, 16., IVORY));
            });
        });
    }
}

pub(super) fn draw(
    commands: &mut Commands,
    layout: &mut Layout<'_>,
    title: Title,
    lobby: &Lobby,
    art: &Artwork,
) -> Entity {
    let scene = if title == Title::Empire {
        &art.empire
    } else {
        &art.iskromir
    };
    commands
        .spawn((GlobalZIndex(2000), stretch(), BackgroundColor(INK)))
        .with_children(|p| {
            p.spawn((Backdrop, ImageNode::new(scene.panorama.clone()), stretch()));
            p.spawn((
                stretch(),
                BackgroundGradient::from(LinearGradient::to_right(vec![
                    ColorStop::percent(Color::srgba(0.012, 0.036, 0.071, 0.90), 0),
                    ColorStop::percent(Color::srgba(0.017, 0.04, 0.08, 0.73), 30),
                    ColorStop::percent(Color::srgba(0.01, 0.02, 0.05, 0.06), 57),
                    ColorStop::percent(Color::srgba(0.01, 0.02, 0.05, 0.26), 100),
                ])),
            ));
            p.spawn(Node {
                position_type: PositionType::Absolute,
                top: px(78),
                bottom: px(0),
                width: percent(100),
                padding: UiRect::horizontal(percent(5)),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::SpaceBetween,
                ..default()
            })
            .with_children(|p| {
                if lobby.page == Page::Home {
                    layout.pitch(p, title, lobby, &art.play_icon);
                    layout.character(p, title, scene, lobby.rotation);
                } else {
                    p.spawn((
                        Node {
                            width: px(490),
                            flex_direction: FlexDirection::Column,
                            padding: UiRect::all(px(23)),
                            row_gap: px(9),
                            border: UiRect::all(px(1)),
                            border_radius: BorderRadius::all(px(10)),
                            ..default()
                        },
                        BackgroundColor(PANEL),
                        BorderColor::all(BRASS),
                    ))
                    .with_children(|p| layout.contents(p, lobby));
                }
            });
            layout.header(p, title, lobby);
        })
        .id()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_wrap_in_both_directions() {
        assert_eq!(frame(-1.), frame(31.));
        assert_eq!(frame(32.), frame(0.));
        assert_eq!(frame(7.6).min, Vec2::new(0., FRAME.y));
        assert_eq!(frame(-1.).max, Vec2::new(3200., 1920.));
    }

    #[test]
    fn panorama_fills_the_window_without_stretching_or_sampling_outside() {
        let image = Vec2::new(1586., 992.);
        for size in [Vec2::new(2560., 1080.), Vec2::new(720., 960.)] {
            for offset in [None, Some(Vec2::NEG_ONE), Some(Vec2::ONE)] {
                let area = crop(image, size, offset);
                assert!(area.min.min_element() >= -0.001);
                assert!((area.max - image).max_element() <= 0.001);
                assert!((area.width() / area.height() - size.x / size.y).abs() < 0.0001);
            }
        }
    }
}
