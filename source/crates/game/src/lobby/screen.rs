use super::{slots::PER_SHEET, *};
use crate::logo::{LogoImages, picture};
use di_core::format::money;
use di_lang::{Key, tr};

pub(super) mod launcher;

pub(super) const GOLD: Color = Color::srgb_u8(239, 193, 111);
pub(super) const IVORY: Color = Color::srgb_u8(248, 243, 228);
const SOFT: Color = Color::srgb_u8(184, 202, 222);
pub(super) const INK: Color = Color::srgb_u8(9, 19, 33);
pub(super) const PANEL: Color = Color::srgba(0.037, 0.081, 0.138, 0.96);
pub(super) const BRASS: Color = Color::srgb_u8(164, 131, 80);
const TILE: Color = Color::srgb_u8(22, 41, 66);
pub(super) const ALARM: Color = Color::srgb_u8(255, 168, 144);

#[derive(Component)]
pub(super) struct Button {
    pub action: Action,
    pub index: usize,
}

pub(super) fn label(s: impl ToString, font: &Handle<Font>, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(s.to_string()),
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

/// Знак игры из трёх башен. Остаётся чётким при любом масштабе.
fn towers(parent: &mut ChildSpawnerCommands) {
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

pub(super) struct Layout<'a> {
    pub(super) font: Handle<Font>,
    next: usize,
    logos: &'a mut LogoImages,
    images: &'a mut Assets<Image>,
}

/// Подсказки из исходного меню, клавиши — этой версии.
pub const HELP: [(Key, Key); 7] = [
    (
        Key("Цель"),
        Key("Построить самую дорогую компанию страны. Следите, чтобы деньги не ушли в минус."),
    ),
    (
        Key("Карта — M"),
        Key("Выберите клетку и постройте готовое предприятие или пустое здание."),
    ),
    (
        Key("Бизнес — F"),
        Key(
            "Цепочка: ферма или шахта → завод → магазин. Магазин продаёт жителям, оптовый сбыт — городу. Дома, офисы и торговые центры приносят аренду.",
        ),
    ),
    (
        Key("Работники и менеджеры — H"),
        Key(
            "Платите выше средней — растут навыки и качество, ниже 60% средней — люди уходят. Менеджеры сами ведут закупки, цены, зарплаты и перевозки в ваших пределах.",
        ),
    ),
    (
        Key("Персонаж — C"),
        Key("Работайте руками в своих зданиях и учитесь: растут навыки и доход."),
    ),
    (
        Key("Города — G, новости — N"),
        Key(
            "В городах разные цены, климат и недра. Люди едут туда, где есть работа, зарплаты и медицина.",
        ),
    ),
    (
        Key("Банк — B, сводки — R"),
        Key(
            "Кредиты, вклады, биржа и прибыль по месяцам. Скорость — клавиши 1–6, пауза — P, сохранить — F5.",
        ),
    ),
];

impl Layout<'_> {
    fn control(&mut self, action: Action) -> Button {
        let index = self.next;
        self.next += 1;
        Button { action, index }
    }

    pub(super) fn button(
        &mut self,
        p: &mut ChildSpawnerCommands,
        action: Action,
        name: impl ToString,
        primary: bool,
    ) {
        self.wide(p, action, name, primary, None);
    }

    /// Кнопка с логотипом перед надписью.
    pub(super) fn with_logo(
        &mut self,
        p: &mut ChildSpawnerCommands,
        action: Action,
        logo: &Logo,
        name: impl ToString,
    ) {
        self.wide(p, action, name, false, Some(logo));
    }

    fn wide(
        &mut self,
        p: &mut ChildSpawnerCommands,
        action: Action,
        name: impl ToString,
        primary: bool,
        logo: Option<&Logo>,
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
            if let Some(logo) = logo {
                self.logo(b, logo, 30.);
            }
            b.spawn((
                label(name, &self.font, 18., color),
                Node {
                    flex_grow: 1.,
                    flex_shrink: 1.,
                    ..default()
                },
            ));
            b.spawn(label(
                "›",
                &self.font,
                22.,
                if primary { INK } else { GOLD },
            ));
        });
    }

    /// Кнопка по размеру надписи.
    pub(super) fn small(&mut self, p: &mut ChildSpawnerCommands, action: Action, name: String) {
        p.spawn((
            self.control(action),
            Node {
                flex_shrink: 0.,
                padding: UiRect::axes(px(10), px(3)),
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(5)),
                ..default()
            },
            button_finish(TILE),
            BorderColor::all(BRASS),
        ))
        .with_children(|b| {
            b.spawn(label(name, &self.font, 14., IVORY));
        });
    }

    /// Клетка выбора: значок или цвет.
    pub(super) fn tile(
        &mut self,
        p: &mut ChildSpawnerCommands,
        action: Action,
        tint: Option<Color>,
        (w, h): (f32, f32),
        chosen: bool,
        logo: Option<&Logo>,
    ) {
        let edge = if chosen { GOLD } else { Color::NONE };
        p.spawn((
            self.control(action),
            Node {
                width: px(w),
                height: px(h),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                border: UiRect::all(px(3)),
                border_radius: BorderRadius::all(px(9)),
                ..default()
            },
            button_finish(tint.unwrap_or(TILE)),
            BorderColor::all(edge),
        ))
        .with_children(|p| {
            if let Some(logo) = logo {
                self.logo(p, logo, h - 14.);
            }
        });
    }

    pub(super) fn logo(&mut self, p: &mut ChildSpawnerCommands, logo: &Logo, side: f32) {
        p.spawn(picture(self.logos.get(self.images, logo), side));
    }

    /// Логотип и название компании.
    pub(super) fn named(&mut self, p: &mut ChildSpawnerCommands, logo: &Logo, name: String) {
        p.spawn(Node {
            column_gap: px(12),
            align_items: AlignItems::Center,
            ..default()
        })
        .with_children(|p| {
            self.logo(p, logo, 48.);
            p.spawn(label(name, &self.font, 22., IVORY));
        });
    }

    pub(super) fn fact(&self, p: &mut ChildSpawnerCommands, s: impl ToString) {
        p.spawn(label(s, &self.font, 16., GOLD));
    }

    pub(super) fn note(&self, p: &mut ChildSpawnerCommands, s: impl ToString) {
        p.spawn(label(s, &self.font, 14., SOFT));
    }

    pub(super) fn title(&self, p: &mut ChildSpawnerCommands, s: impl ToString) {
        p.spawn(label(s, &self.font, 32., IVORY));
        rule(p, 76.);
    }

    fn contents(&mut self, p: &mut ChildSpawnerCommands, lobby: &Lobby) {
        let home = Action::Page(Page::Home);
        match lobby.page {
            Page::Home => {
                towers(p);
                p.spawn(label(tr!("ДЕНЕЖНАЯ"), &self.font, 53., IVORY));
                p.spawn(label(tr!("ИМПЕРИЯ"), &self.font, 57., GOLD));
                rule(p, 290.);
                if let Some(catalog) = &lobby.catalog {
                    let latest = catalog.latest();
                    if let Some((slot, _)) = latest {
                        self.button(p, Action::Select(slot), tr!("Продолжить"), true);
                    }
                    self.button(p, Action::New, tr!("Новая игра"), latest.is_none());
                    self.button(p, Action::Page(Page::Load), tr!("Загрузить игру"), false);
                    self.button(p, Action::Page(Page::Friends), tr!("Игра по сети"), false);
                } else {
                    p.spawn(label(tr!("Читаем сохранения…"), &self.font, 16., SOFT));
                }
                p.spawn(Node {
                    column_gap: px(8),
                    ..default()
                })
                .with_children(|p| {
                    self.button(p, Action::Page(Page::Settings), tr!("Настройки"), false);
                    self.button(p, Action::Language, lobby.draft.language.name(), false);
                });
                self.button(p, Action::Page(Page::Help), tr!("Как играть"), false);
                self.button(p, Action::Exit, tr!("Выход"), false);
            }
            Page::Company => self.company(p, lobby),
            Page::Erase => self.erase(p, lobby),
            Page::Friends => self.friends(p, lobby),
            Page::Join => self.join(p, lobby),
            Page::Help => {
                self.title(p, tr!("Как играть"));
                for (name, note) in HELP {
                    p.spawn(label(name, &self.font, 16., GOLD));
                    self.note(p, note);
                }
                self.button(p, home, tr!("Назад"), true);
            }
            Page::News => {
                self.updates(p, lobby);
                self.button(p, home, tr!("Назад"), false);
            }
            Page::Settings => {
                self.title(p, tr!("Настройки"));
                let mut rows = lobby.draft.rows().into_iter().peekable();
                while let Some((pref, name)) = rows.next() {
                    // размер окна и вторая громкость — в одну строку с предыдущим пунктом
                    let pair =
                        rows.next_if(|(pref, _)| matches!(pref, Pref::Resolution | Pref::Effects));
                    p.spawn(Node {
                        column_gap: px(8),
                        ..default()
                    })
                    .with_children(|p| {
                        self.button(p, Action::Pref(pref), &name, false);
                        if let Some((pref, name)) = pair {
                            self.button(p, Action::Pref(pref), &name, false);
                        }
                    });
                    if pref == Pref::Quality {
                        self.note(p, lobby.draft.quality.text().1);
                    }
                }
                if lobby.updates.is_some() {
                    let on = if lobby.draft.auto_update {
                        tr!("Вкл.")
                    } else {
                        tr!("Выкл.")
                    };
                    let name = tr!("Обновлять автоматически     {on}", on);
                    self.button(p, Action::Pref(Pref::AutoUpdate), &name, false);
                }
                p.spawn(Node {
                    column_gap: px(8),
                    ..default()
                })
                .with_children(|p| {
                    self.button(p, Action::Apply, tr!("Применить"), true);
                    self.button(p, home, tr!("Отмена"), false);
                });
            }
            Page::Setup => {
                self.title(p, tr!("Новая игра"));
                if let Some(catalog) = &lobby.catalog {
                    p.spawn(label(
                        tr!("Партия {number}", number = catalog.free.number()),
                        &self.font,
                        16.,
                        SOFT,
                    ));
                }
                let d = Setup::default();
                self.button(p, Action::Default, tr!("По умолчанию"), true);
                p.spawn(label(
                    tr!("{total} ботов: сильных {strong}, средних {medium}, слабых {weak}. У всех {start_cash}. События как в оригинале.", total = d.bots.total(), strong = d.bots.strong, medium = d.bots.medium, weak = d.bots.weak, start_cash = money(d.start_cash)),
                    &self.font,
                    14.,
                    SOFT,
                ));
                self.button(p, Action::Custom, tr!("Свои настройки"), false);
                self.button(p, Action::Page(Page::Company), tr!("Назад"), false);
            }
            Page::Custom => {
                self.title(p, tr!("Свои настройки"));
                let s = lobby.setup;
                let b = s.bots;
                self.button(
                    p,
                    Action::Strong,
                    tr!(
                        "Сильные боты     {strong} из {total}",
                        strong = b.strong,
                        total = b.total()
                    ),
                    false,
                );
                p.spawn(label(
                    tr!(
                        "Средних {medium}, слабых {weak}. Каждой силы — хотя бы один.",
                        medium = b.medium,
                        weak = b.weak
                    ),
                    &self.font,
                    14.,
                    SOFT,
                ));
                self.button(
                    p,
                    Action::Cash,
                    tr!(
                        "Начальный капитал     {start_cash}",
                        start_cash = money(s.start_cash)
                    ),
                    false,
                );
                let bots = if lobby.same_cash {
                    tr!("как у игрока")
                } else {
                    money(s.bot_cash).to_string()
                };
                self.button(
                    p,
                    Action::BotCash,
                    tr!("Капитал ботов     {bots}", bots),
                    false,
                );
                self.button(
                    p,
                    Action::Good,
                    tr!("Хорошие события     {good}", good = s.events.good.name()),
                    false,
                );
                self.button(
                    p,
                    Action::Bad,
                    tr!("Плохие события     {bad}", bad = s.events.bad.name()),
                    false,
                );
                p.spawn(label(
                    tr!("Щелчок или стрелки ← → меняют значение"),
                    &self.font,
                    14.,
                    SOFT,
                ));
                self.button(p, Action::Start, tr!("Начать"), true);
                self.button(p, Action::Page(Page::Setup), tr!("Назад"), false);
            }
            Page::Load => {
                self.title(p, tr!("Загрузить игру"));
                if let Some(catalog) = &lobby.catalog {
                    if catalog.list.is_empty() {
                        p.spawn(label(tr!("Партий пока нет"), &self.font, 16., SOFT));
                    }
                    let sheet = catalog.list.iter().skip(lobby.sheet * PER_SHEET);
                    for (slot, entry) in sheet.take(PER_SHEET) {
                        let n = slot.number();
                        let text = match &entry.game {
                            Err(reason) => format!("{n:02}    {reason}"),
                            Ok(game) => {
                                let name = format!("{n:02}    {}", game.name);
                                self.with_logo(p, Action::Select(*slot), &game.logo, name);
                                let mut text = game.details();
                                if game.backup {
                                    text += &tr!("   ·   из копии");
                                }
                                text
                            }
                        };
                        p.spawn(Node {
                            justify_content: JustifyContent::SpaceBetween,
                            align_items: AlignItems::Center,
                            column_gap: px(10),
                            margin: UiRect::vertical(px(-4)),
                            ..default()
                        })
                        .with_children(|p| {
                            p.spawn((
                                label(text, &self.font, 15., GOLD),
                                Node {
                                    flex_shrink: 1.,
                                    ..default()
                                },
                            ));
                            self.small(p, Action::AskErase(*slot), tr!("Удалить"));
                        });
                    }
                    if catalog.sheets() > 1 {
                        let text = tr!(
                            "Ещё партии     {sheet} из {sheets}",
                            sheet = lobby.sheet + 1,
                            sheets = catalog.sheets()
                        );
                        self.button(p, Action::Sheet, &text, false);
                    }
                } else {
                    p.spawn(label(tr!("Читаем сохранения…"), &self.font, 16., SOFT));
                }
                self.button(p, home, tr!("Назад"), false);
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
    mut logos: ResMut<LogoImages>,
    mut images: ResMut<Assets<Image>>,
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
        logos: &mut logos,
        images: &mut images,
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
                Some((tr!("ПОСЛЕДНЯЯ ПАРТИЯ"), game))
            });
            if let Some((heading, game)) = card {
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
                    layout.named(b, &game.logo, game.name.to_string());
                    b.spawn(label(game.details(), &layout.font, 16., SOFT));
                });
            }
        })
        .id();
    lobby.root = Some(root);
    lobby.selected = lobby.selected.min(layout.next.saturating_sub(1));
}
