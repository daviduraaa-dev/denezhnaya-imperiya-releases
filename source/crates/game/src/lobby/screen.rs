use super::{slots::PER_SHEET, *};
use di_core::format::money;

pub(super) mod launcher;

const GOLD: Color = Color::srgb_u8(239, 193, 111);
const IVORY: Color = Color::srgb_u8(248, 243, 228);
const SOFT: Color = Color::srgb_u8(184, 202, 222);
const INK: Color = Color::srgb_u8(9, 19, 33);
const PANEL: Color = Color::srgba(0.037, 0.081, 0.138, 0.96);
const BRASS: Color = Color::srgb_u8(164, 131, 80);
const TILE: Color = Color::srgb_u8(22, 41, 66);

#[derive(Component)]
pub(super) struct Button {
    pub action: Action,
    pub index: usize,
}

fn label(s: impl Into<String>, font: &Handle<Font>, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(s.into()),
        TextFont::from_font_size(size).with_font(font.clone()),
        TextColor(color),
    )
}

fn rule(parent: &mut ChildSpawnerCommands, width: f32) {
    parent.spawn((
        Node {
            width: px(width),
            height: px(1),
            ..default()
        },
        BackgroundColor(BRASS),
    ));
}

/// Знак компании из трёх башен. Остаётся чётким при любом масштабе.
fn logo(parent: &mut ChildSpawnerCommands) {
    parent
        .spawn(Node {
            align_items: AlignItems::End,
            height: px(44),
            column_gap: px(4),
            ..default()
        })
        .with_children(|p| {
            for h in [18, 30, 42] {
                p.spawn((
                    Node {
                        width: px(12),
                        height: px(h),
                        border: UiRect {
                            right: px(3),
                            top: px(2),
                            ..default()
                        },
                        ..default()
                    },
                    BackgroundColor(GOLD),
                    BorderColor::all(BRASS),
                ));
            }
        });
}

pub(super) struct Layout {
    font: Handle<Font>,
    next: usize,
}

/// Подсказки из исходного меню, клавиши — этой версии.
pub const HELP: [(&str, &str); 7] = [
    (
        "Цель",
        "Построить самую дорогую компанию страны. Следите, чтобы деньги не ушли в минус.",
    ),
    (
        "Карта — M",
        "Выберите клетку и постройте готовое предприятие или пустое здание.",
    ),
    (
        "Бизнес — F",
        "Цепочка: ферма или шахта → завод → магазин. Магазин продаёт жителям, оптовый сбыт — городу. Дома, офисы и торговые центры приносят аренду.",
    ),
    (
        "Работники",
        "Платите выше средней — растут навыки и качество, ниже 60% средней — люди уходят. Отдел «Исследования» открывает технологии.",
    ),
    (
        "Персонаж — C",
        "Работайте руками в своих зданиях и учитесь: растут навыки и доход.",
    ),
    (
        "Города — G, новости — N",
        "В городах разные цены, климат и недра. Люди едут туда, где есть работа, зарплаты и медицина.",
    ),
    (
        "Банк — B, сводки — R",
        "Кредиты, вклады, биржа и прибыль по месяцам. Скорость — клавиши 1–6, пауза — P, сохранить — F5.",
    ),
];

impl Layout {
    fn control(&mut self, action: Action) -> Button {
        let index = self.next;
        self.next += 1;
        Button { action, index }
    }

    pub(super) fn button(
        &mut self,
        p: &mut ChildSpawnerCommands,
        action: Action,
        name: &str,
        primary: bool,
    ) {
        let base = if primary { GOLD } else { TILE };
        let color = if primary { INK } else { IVORY };
        let edge = if primary {
            Color::srgb_u8(255, 223, 155)
        } else {
            BRASS
        };
        p.spawn((
            self.control(action),
            Node {
                width: percent(100),
                min_height: px(46),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::SpaceBetween,
                column_gap: px(12),
                padding: UiRect::axes(px(18), px(8)),
                border_radius: BorderRadius::all(px(7)),
                border: UiRect {
                    bottom: px(3),
                    ..UiRect::all(px(1))
                },
                ..default()
            },
            button_finish(base),
            BorderColor::all(edge),
            BoxShadow::new(Color::srgba(0., 0., 0., 0.36), px(0), px(3), px(0), px(7)),
        ))
        .with_children(|b| {
            b.spawn(label(name, &self.font, 18., color));
            b.spawn(label(
                "›",
                &self.font,
                22.,
                if primary { INK } else { GOLD },
            ));
        });
    }

    pub(super) fn note(&self, p: &mut ChildSpawnerCommands, s: &str) {
        p.spawn(label(s, &self.font, 14., SOFT));
    }

    pub(super) fn title(&self, p: &mut ChildSpawnerCommands, s: &str) {
        p.spawn(label(s, &self.font, 32., IVORY));
        rule(p, 76.);
    }

    fn contents(&mut self, p: &mut ChildSpawnerCommands, lobby: &Lobby) {
        let home = Action::Page(Page::Home);
        match lobby.page {
            Page::Home => {
                logo(p);
                p.spawn(label("ДЕНЕЖНАЯ", &self.font, 53., IVORY));
                p.spawn(label("ИМПЕРИЯ", &self.font, 57., GOLD));
                rule(p, 290.);
                if let Some(catalog) = &lobby.catalog {
                    let latest = catalog.latest();
                    if let Some((slot, _)) = latest {
                        self.button(p, Action::Select(slot), "Продолжить", true);
                    }
                    self.button(p, Action::New, "Новая игра", latest.is_none());
                    self.button(p, Action::Page(Page::Load), "Загрузить игру", false);
                    self.button(p, Action::Page(Page::Friends), "Игра по сети", false);
                } else {
                    p.spawn(label("Читаем сохранения…", &self.font, 16., SOFT));
                }
                self.button(p, Action::Page(Page::Settings), "Настройки", false);
                self.button(p, Action::Page(Page::Help), "Как играть", false);
                self.button(p, Action::Exit, "Выход", false);
            }
            Page::Friends => self.friends(p, lobby),
            Page::Join => self.join(p, lobby),
            Page::Help => {
                self.title(p, "Как играть");
                for (name, note) in HELP {
                    p.spawn(label(name, &self.font, 16., GOLD));
                    self.note(p, note);
                }
                self.button(p, home, "Назад", true);
            }
            Page::News => {
                self.title(p, "Что нового");
                for (name, note) in [
                    (
                        "Карта города",
                        "Выберите участок, сравните условия и примерьте макет предприятия.",
                    ),
                    (
                        "Банки и биржа",
                        "Вклады, ипотека, акции и облигации влияют на капитал компании.",
                    ),
                    (
                        "Темп игры",
                        "Клавиши 1–5 меняют скорость, P ставит экономику на паузу, F5 сохраняет партию.",
                    ),
                ] {
                    p.spawn(label(name, &self.font, 21., GOLD));
                    p.spawn(label(note, &self.font, 17., IVORY));
                }
                self.button(p, home, "Назад", false);
            }
            Page::Settings => {
                self.title(p, "Настройки");
                for (pref, name) in lobby.draft.rows() {
                    let action = Action::Pref(pref);
                    match pref {
                        // громкости — в одну строку
                        Pref::Effects => continue,
                        Pref::Music => {
                            p.spawn(Node {
                                column_gap: px(8),
                                ..default()
                            })
                            .with_children(|p| {
                                self.button(p, action, &name, false);
                                for (pref, name) in lobby.draft.rows() {
                                    if pref == Pref::Effects {
                                        self.button(p, Action::Pref(pref), &name, false);
                                    }
                                }
                            });
                        }
                        _ => self.button(p, action, &name, false),
                    }
                    if pref == Pref::Quality {
                        self.note(p, lobby.draft.quality.text().1);
                    }
                }
                self.button(p, Action::Apply, "Применить", true);
                self.button(p, home, "Отмена", false);
            }
            Page::Setup => {
                self.title(p, "Новая игра");
                if let Some(catalog) = &lobby.catalog {
                    p.spawn(label(
                        format!("Партия {}", catalog.free.number()),
                        &self.font,
                        16.,
                        SOFT,
                    ));
                }
                let d = Setup::default();
                self.button(p, Action::Default, "По умолчанию", true);
                p.spawn(label(
                    format!(
                        "{} ботов: сильных {}, средних {}, слабых {}. У всех {}. События как в оригинале.",
                        d.bots.total(),
                        d.bots.strong,
                        d.bots.medium,
                        d.bots.weak,
                        money(d.start_cash)
                    ),
                    &self.font,
                    14.,
                    SOFT,
                ));
                self.button(p, Action::Custom, "Свои настройки", false);
                self.button(p, home, "Назад", false);
            }
            Page::Custom => {
                self.title(p, "Свои настройки");
                let s = lobby.setup;
                let b = s.bots;
                self.button(
                    p,
                    Action::Strong,
                    &format!("Сильные боты     {} из {}", b.strong, b.total()),
                    false,
                );
                p.spawn(label(
                    format!(
                        "Средних {}, слабых {}. Каждой силы — хотя бы один.",
                        b.medium, b.weak
                    ),
                    &self.font,
                    14.,
                    SOFT,
                ));
                self.button(
                    p,
                    Action::Cash,
                    &format!("Начальный капитал     {}", money(s.start_cash)),
                    false,
                );
                let bots = if lobby.same_cash {
                    "как у игрока".into()
                } else {
                    money(s.bot_cash)
                };
                self.button(
                    p,
                    Action::BotCash,
                    &format!("Капитал ботов     {bots}"),
                    false,
                );
                self.button(
                    p,
                    Action::Good,
                    &format!("Хорошие события     {}", s.events.good.name()),
                    false,
                );
                self.button(
                    p,
                    Action::Bad,
                    &format!("Плохие события     {}", s.events.bad.name()),
                    false,
                );
                p.spawn(label(
                    "Щелчок или стрелки ← → меняют значение",
                    &self.font,
                    14.,
                    SOFT,
                ));
                self.button(p, Action::Start, "Начать", true);
                self.button(p, Action::Page(Page::Setup), "Назад", false);
            }
            Page::Load => {
                self.title(p, "Загрузить игру");
                if let Some(catalog) = &lobby.catalog {
                    if catalog.list.is_empty() {
                        p.spawn(label("Партий пока нет", &self.font, 16., SOFT));
                    }
                    let sheet = catalog.list.iter().skip(lobby.sheet * PER_SHEET);
                    for (slot, entry) in sheet.take(PER_SHEET) {
                        let n = slot.number();
                        match &entry.game {
                            Err(reason) => {
                                let text = format!("{n:02}    {reason}");
                                p.spawn(label(text, &self.font, 15., GOLD));
                            }
                            Ok(game) => {
                                let name = format!("{n:02}    {}", game.name);
                                self.button(p, Action::Select(*slot), &name, false);
                                let suffix = if game.backup {
                                    "   ·   из копии"
                                } else {
                                    ""
                                };
                                let text = format!("{}{suffix}", game.details);
                                p.spawn(label(text, &self.font, 15., GOLD));
                            }
                        }
                    }
                    if catalog.sheets() > 1 {
                        let text =
                            format!("Ещё партии     {} из {}", lobby.sheet + 1, catalog.sheets());
                        self.button(p, Action::Sheet, &text, false);
                    }
                }
                self.button(p, home, "Назад", false);
            }
        }
        if let Some(error) = &lobby.message {
            p.spawn(label(error, &self.font, 15., Color::srgb_u8(255, 162, 138)));
        }
    }
}

pub(super) fn remove(commands: &mut Commands, lobby: &mut Lobby) {
    if let Some(root) = lobby.root.take() {
        commands.entity(root).despawn();
    }
}

pub(super) fn render(
    mut commands: Commands,
    lobby: Option<ResMut<Lobby>>,
    assets: Res<AssetServer>,
    artwork: Option<Res<launcher::Artwork>>,
) {
    let Some(mut lobby) = lobby else { return };
    if !lobby.dirty {
        return;
    }
    lobby.dirty = false;
    remove(&mut commands, &mut lobby);
    let mut layout = Layout {
        font: assets.load("fonts/FiraSans-Bold.ttf"),
        next: 0,
    };
    if let Some(title) = lobby.launcher {
        let art = artwork
            .as_deref()
            .expect("заставки загружаются при старте лаунчера");
        let root = launcher::draw(&mut commands, &mut layout, title, &lobby, art);
        lobby.root = Some(root);
        lobby.selected = lobby.selected.min(layout.next.saturating_sub(1));
        return;
    }
    let root = commands
        .spawn((
            GlobalZIndex(2000),
            Node {
                width: percent(100),
                height: percent(100),
                position_type: PositionType::Absolute,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(INK),
        ))
        .with_children(|p| {
            p.spawn((
                ImageNode::new(assets.load("ui/river.png")),
                Node {
                    position_type: PositionType::Absolute,
                    width: percent(100),
                    height: percent(100),
                    ..default()
                },
            ));
            p.spawn((
                Node {
                    width: px(450),
                    flex_direction: FlexDirection::Column,
                    margin: UiRect::left(percent(4)),
                    padding: UiRect::all(px(27)),
                    row_gap: px(10),
                    border_radius: BorderRadius::all(px(14)),
                    border: UiRect::all(px(1)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.025, 0.055, 0.1, 0.87)),
                BorderColor::all(BRASS),
                BoxShadow::new(Color::srgba(0., 0., 0., 0.56), px(4), px(13), px(2), px(36)),
            ))
            .with_children(|parent| layout.contents(parent, &lobby));
            let card = lobby.catalog.as_ref().and_then(|c| {
                let (_, game) = c.latest()?;
                Some(("ПОСЛЕДНЯЯ ПАРТИЯ", game.name.clone(), game.details.clone()))
            });
            if let Some((heading, name, details)) = card {
                p.spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        right: percent(4),
                        bottom: percent(6),
                        width: px(340),
                        padding: UiRect::all(px(20)),
                        row_gap: px(6),
                        flex_direction: FlexDirection::Column,
                        border: UiRect::all(px(1)),
                        border_radius: BorderRadius::all(px(10)),
                        ..default()
                    },
                    BackgroundColor(PANEL),
                    BorderColor::all(BRASS),
                    BoxShadow::new(Color::srgba(0., 0., 0., 0.54), px(0), px(9), px(1), px(24)),
                ))
                .with_children(|b| {
                    b.spawn(label(heading, &layout.font, 13., GOLD));
                    b.spawn(label(name, &layout.font, 24., IVORY));
                    b.spawn(label(details, &layout.font, 16., SOFT));
                });
            }
        })
        .id();
    lobby.root = Some(root);
    lobby.selected = lobby.selected.min(layout.next.saturating_sub(1));
}
