//! Содержимое окон строками: окно составляет список [`Line`], а [`draw`] рисует его виджетами из
//! [`crate::widgets`]. Когда меняются только надписи (новый день — новые цены), строки
//! обновляются на месте: кнопка под указателем не пересоздаётся, и щелчок не теряется.
//!
//! Здесь же поле ввода. Пока игрок печатает, клавиши не доходят до карты, персонажа и часов.

use bevy::{
    ecs::system::SystemParam,
    input::{
        ButtonState,
        keyboard::KeyboardInput,
        mouse::{AccumulatedMouseScroll, MouseScrollUnit},
    },
    picking::{events::PointerClick, hover::HoverMap},
    prelude::*,
};
use di_core::{BuildingId, Product, UnitRef, finance::TariffPart, managers::Limit, spirit};
use di_lang::{Key, Lang, Phrase};

use crate::art::Art;
use crate::graph::Graph;
use crate::minimap::MiniMap;
use crate::quotes::{Quotes, Zoomed};
use crate::stickers::Sticker;
use crate::widgets::{CELL, EDGE, GOLD, INK, LIGHT, RED, SEA, button_with, row, text};

pub const GREEN: Color = Color::srgb_u8(146, 214, 140);
pub const PINK: Color = Color::srgb_u8(255, 138, 132);

pub struct LinesPlugin;

impl Plugin for LinesPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            crate::art::ArtPlugin,
            crate::minimap::MiniMapPlugin,
            crate::stickers::StickersPlugin,
            crate::graph::GraphPlugin,
            crate::quotes::QuotesPlugin,
        ))
        .init_resource::<Typing>()
        .add_message::<Typed>()
        .add_systems(
            PreUpdate,
            typing
                .after(bevy::input::InputSystems)
                .after(bevy::picking::PickingSystems::Last),
        )
        .add_systems(Update, scroll);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Go,
    Template,
    Danger,
    Chosen,
}

impl Tone {
    pub fn color(self) -> Color {
        match self {
            Self::Plain => CELL,
            Self::Go | Self::Chosen => GOLD,
            Self::Template => SEA,
            Self::Danger => RED,
        }
    }

    /// Выбранное — золотое, прочее — обычное.
    pub fn chosen(yes: bool) -> Self {
        if yes { Self::Chosen } else { Self::Plain }
    }
}

/// Что вводит игрок.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    CitySearch,
    Shares,
    Price,
    Amount,
    /// Сумма вклада или кредита.
    BankAmount,
    /// Ставка отдела своего банка, %.
    BankRate(UnitRef),
    /// Доля вложения, %.
    Stake,
    IpoCount,
    IpoPrice,
    /// Купон, %.
    Coupon,
    Tariff(UnitRef, TariffPart),
    /// Поиск по своим предприятиям.
    PlaceSearch,
    /// Цена товара в торговом зале.
    ShelfPrice(UnitRef, Product),
    /// Реклама, $ в день.
    Budget(UnitRef),
    /// Зарплата, $ в месяц.
    Salary(UnitRef),
    /// Аренда помещения, $ в месяц.
    Rent(BuildingId),
    /// Предел для менеджеров.
    Limit(Limit),
    /// Название своей компании.
    CompanyName,
}

impl Field {
    /// Поле с названием: остальные принимают только число.
    fn is_text(self) -> bool {
        matches!(
            self,
            Self::CitySearch | Self::PlaceSearch | Self::CompanyName
        )
    }
}

/// Кнопка строки: надпись, действие, вид.
pub type Item<A> = (String, A, Tone);

/// Клетка списка с рисунком: надпись сверху, название, пояснение.
#[derive(Clone, Debug, PartialEq)]
pub struct Card<A> {
    /// Ключ рисунка из `ui/cards`.
    pub art: Option<&'static str>,
    pub head: String,
    pub name: String,
    pub note: String,
    pub action: A,
    pub tone: Tone,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Line<A> {
    Title(String),
    Heading(String),
    /// Строка со стикером слева.
    Sticker(Sticker, Box<Self>),
    /// Пояснение приглушённым цветом.
    Note(String),
    /// Сведения обычным цветом.
    Text(String),
    Good(String),
    Bad(String),
    Button(String, A, Tone),
    /// Кнопки в одну строку.
    Row(Vec<Item<A>>),
    /// Запись списка и кнопки справа от неё.
    Entry(String, Vec<Item<A>>),
    /// Поле ввода с быстрыми значениями.
    Field {
        label: String,
        field: Field,
        value: String,
        presets: Vec<Item<A>>,
    },
    /// Строка таблицы: ширина столбцов общая с заголовком.
    Record(Sticker, Vec<String>, &'static [f32], A, Tone),
    /// Заголовок таблицы: столбцы нажимаются.
    Header(Vec<Item<A>>, &'static [f32]),
    /// Строка таблицы без действия.
    Cells(Vec<String>, &'static [f32], Color),
    /// Крупные числа с подписями в ряд.
    Tiles(Vec<(String, String, Color)>),
    /// Шкала `0..=100` с отметками рабочего духа: где начинается низкий и где хороший.
    Scale(u8, Color),
    /// График по дням с датами и шкалой.
    Graph(Graph),
    /// Цена акции.
    Quotes(Quotes),
    /// Шапка с рисунком: надпись сверху, крупное название, пояснение.
    Hero(&'static str, [String; 3]),
    /// Клетки по три в ряд.
    Cards(Vec<Card<A>>),
    /// Миникарта: щелчок выполняет действие.
    Map(MiniMap, A),
}

/// Действие кнопки окна.
#[derive(Component)]
pub struct Act<A: Send + Sync + 'static>(pub A);

/// Номер надписи или кнопки в окне: по нему она обновляется на месте.
#[derive(Component, Clone, Copy, PartialEq)]
pub struct Slot {
    root: Entity,
    index: usize,
}

/// Нарисованное поле ввода.
#[derive(Component)]
pub struct FieldBox(pub Field, pub String);

/// Окно, которое листается колесом.
#[derive(Component)]
pub struct Scrolls;

/// Поле, в котором печатает игрок.
#[derive(Resource, Default, Debug, PartialEq)]
pub struct Typing {
    pub field: Option<Field>,
    pub text: String,
    /// Что было в поле до ввода: без изменений команда не нужна.
    before: String,
}

/// Игрок изменил поле. `done` — ввод закончен: Enter или щелчок мимо поля.
#[derive(Message, Clone, Debug, PartialEq)]
pub struct Typed {
    pub field: Field,
    pub text: String,
    pub done: bool,
}

/// Деньги для показа: `$1 234`.
pub fn money(x: f64) -> String {
    di_core::format::money(x).to_string()
}

/// Игровая дата для показа.
pub fn date(day: u32) -> String {
    di_core::format::date(day).to_string()
}

/// `$1 234,5` → 1234.5. Точка и запятая — как принято в языке игры.
pub fn number(text: &str) -> Result<f64, Phrase> {
    let digits: String = text
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '$' | '%'))
        .collect();
    // знак тысяч: за ним везде ровно три цифры
    let thousands = match di_lang::current() {
        Lang::En => ',',
        Lang::Es | Lang::PtBr => '.',
        _ => ' ',
    };
    let mut groups = digits.split(['.', ',']);
    let first = groups.next().unwrap_or_default();
    let split = digits.split(thousands).skip(1);
    let grouped = !first.starts_with('0')
        && (1..=3).contains(&first.len())
        && split.clone().count() > 0
        && split
            .map(|g| g.split(['.', ',']).next())
            .all(|g| g.is_some_and(|g| g.len() == 3));
    let digits = if grouped {
        digits.replace(thousands, "")
    } else {
        digits
    };
    let value = digits.replace(',', ".").parse::<f64>().ok();
    value
        .filter(|v| v.is_finite())
        .ok_or(Key("Введите число").into())
}

const MAX_TEXT: usize = 24;

pub fn typing(
    mut state: ResMut<Typing>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut input: MessageReader<KeyboardInput>,
    mut clicks: MessageReader<PointerClick>,
    boxes: Query<&FieldBox>,
    mut typed: MessageWriter<Typed>,
) {
    let mut finish = |state: &mut Typing| {
        if let Some(field) = state.field.take() {
            let text = std::mem::take(&mut state.text);
            if text == state.before {
                return;
            }
            typed.write(Typed {
                field,
                text,
                done: true,
            });
        }
    };
    for click in clicks.read() {
        let target = boxes.get(click.entity).ok();
        if target.is_some_and(|b| Some(b.0) == state.field) {
            continue;
        }
        if state.field.is_some() {
            finish(&mut state);
        }
        if let Some(FieldBox(field, value)) = target {
            state.field = Some(*field);
            state.text.clone_from(value);
            state.before.clone_from(value);
        }
    }
    // окно закрыли — поля больше нет
    if let Some(field) = state.field
        && !boxes.iter().any(|b| b.0 == field)
    {
        *state = Typing::default();
    }
    if state.field.is_none() {
        input.clear();
        return;
    }
    let mut changed = false;
    for key in input.read() {
        if key.state != ButtonState::Pressed {
            continue;
        }
        let Some(field) = state.field else { break };
        match key.key_code {
            KeyCode::Enter | KeyCode::NumpadEnter => {
                finish(&mut state);
                changed = false;
            }
            KeyCode::Escape => {
                *state = Typing::default();
                changed = false;
            }
            KeyCode::Backspace => changed |= state.text.pop().is_some(),
            _ => {
                let most = if field == Field::CompanyName {
                    di_core::naming::NAME
                } else {
                    MAX_TEXT
                };
                for c in key.text.iter().flat_map(|t| t.chars()) {
                    let fits = if field.is_text() {
                        !c.is_control()
                    } else {
                        c.is_ascii_digit() || matches!(c, '.' | ',' | ' ')
                    };
                    if fits && state.text.chars().count() < most {
                        state.text.push(c);
                        changed = true;
                    }
                }
            }
        }
    }
    // клавиши этого кадра достались полю
    keys.reset_all();
    if let Some(field) = state.field.filter(|_| changed) {
        typed.write(Typed {
            field,
            text: state.text.clone(),
            done: false,
        });
    }
}

/// Колесо листает то окно, над которым указатель, и не дальше его содержимого. Над графиком акции
/// оно меняет масштаб.
#[allow(clippy::too_many_arguments)]
fn scroll(
    wheel: Res<AccumulatedMouseScroll>,
    hover: Res<HoverMap>,
    parents: Query<&ChildOf>,
    mut roots: Query<(&mut ScrollPosition, &ComputedNode), With<Scrolls>>,
    quotes: Query<(), With<Quotes>>,
    mut zoomed: MessageWriter<Zoomed>,
    mut turned: Local<f32>,
) {
    if wheel.delta.y == 0.0 {
        return;
    }
    let lines = match wheel.unit {
        MouseScrollUnit::Line => wheel.delta.y * 40.0,
        MouseScrollUnit::Pixel => wheel.delta.y,
    };
    let hovered = hover.0.values().flat_map(|hits| hits.keys().copied());
    let mut over = hovered
        .clone()
        .flat_map(|e| std::iter::once(e).chain(parents.iter_ancestors(e)));
    if over.any(|e| quotes.contains(e)) {
        // тачпад шлёт мелкие сдвиги: шаг масштаба — один щелчок колеса
        *turned += lines;
        if turned.abs() >= 40.0 {
            zoomed.write(Zoomed {
                closer: *turned > 0.0,
            });
            *turned = 0.0;
        }
        return;
    }
    let root = hovered
        .flat_map(|e| std::iter::once(e).chain(parents.iter_ancestors(e)))
        .find(|&e| roots.contains(e));
    if let Some((mut position, node)) = root.and_then(|e| roots.get_mut(e).ok()) {
        let hidden = (node.content_size().y - node.size().y) * node.inverse_scale_factor;
        // «до самого низа» задают числом больше высоты: сначала вернуть его в пределы
        position.0.y = (position.0.y.min(hidden) - lines).clamp(0.0, hidden.max(0.0));
    }
}

/// Надписи и действия уже нарисованного окна.
#[derive(SystemParam)]
pub struct Live<'w, 's, A: Send + Sync + 'static> {
    typing: Res<'w, Typing>,
    mouse: Res<'w, ButtonInput<MouseButton>>,
    texts: Query<'w, 's, (&'static Slot, &'static mut Text)>,
    acts: Query<'w, 's, (&'static Slot, &'static mut Act<A>)>,
    boxes: Query<'w, 's, (&'static Slot, &'static mut FieldBox)>,
    graphs: Query<'w, 's, (&'static Slot, &'static mut Graph)>,
    quotes: Query<'w, 's, (&'static Slot, &'static mut Quotes)>,
}

impl<A: Send + Sync + 'static> Live<'_, '_, A> {
    /// Рисовать, даже если данные прежние: игрок печатает или только что отпустил кнопку мыши,
    /// и перестройка окна ждала этого.
    pub fn due(&self) -> bool {
        self.typing.is_changed()
            || self.typing.field.is_some()
            || self.mouse.just_released(MouseButton::Left)
    }
}

/// Всё, что меняется без перестройки окна, по порядку [`Slot`].
struct Changing<'a, A> {
    texts: Vec<&'a str>,
    acts: Vec<&'a A>,
    values: Vec<&'a str>,
    graphs: Vec<&'a Graph>,
    quotes: Vec<&'a Quotes>,
}

impl<A> Changing<'_, A> {
    fn new() -> Self {
        Self {
            texts: Vec::new(),
            acts: Vec::new(),
            values: Vec::new(),
            graphs: Vec::new(),
            quotes: Vec::new(),
        }
    }
}

fn changing<A>(lines: &[Line<A>]) -> Changing<'_, A> {
    let mut out = Changing::new();
    fn items<'a, A>(out: &mut Changing<'a, A>, list: &'a [Item<A>]) {
        for (t, a, _) in list {
            out.texts.push(t);
            out.acts.push(a);
        }
    }
    for line in lines {
        let line = match line {
            Line::Sticker(_, inner) => inner,
            line => line,
        };
        match line {
            // стикер в стикере не бывает
            Line::Sticker(..) => {}
            Line::Title(t)
            | Line::Heading(t)
            | Line::Note(t)
            | Line::Text(t)
            | Line::Good(t)
            | Line::Bad(t) => out.texts.push(t),
            Line::Button(t, a, _) => {
                out.texts.push(t);
                out.acts.push(a);
            }
            Line::Row(list) | Line::Header(list, _) => items(&mut out, list),
            Line::Entry(t, list) => {
                out.texts.push(t);
                items(&mut out, list);
            }
            Line::Field {
                label,
                value,
                presets,
                ..
            } => {
                out.texts.push(label);
                out.texts.push(value);
                out.values.push(value);
                items(&mut out, presets);
            }
            Line::Record(_, cells, _, a, _) => {
                out.texts.extend(cells.iter().map(String::as_str));
                out.acts.push(a);
            }
            Line::Cells(cells, ..) => out.texts.extend(cells.iter().map(String::as_str)),
            Line::Tiles(tiles) => {
                let pairs = tiles.iter().flat_map(|(value, note, _)| [value, note]);
                out.texts.extend(pairs.map(String::as_str));
            }
            Line::Scale(..) => {}
            Line::Graph(graph) => out.graphs.push(graph),
            Line::Quotes(quotes) => out.quotes.push(quotes),
            Line::Hero(_, words) => out.texts.extend(words.iter().map(String::as_str)),
            Line::Cards(cards) => {
                for card in cards {
                    let words = [&card.head, &card.name, &card.note];
                    out.texts.extend(words.map(String::as_str));
                    out.acts.push(&card.action);
                }
            }
            Line::Map(_, action) => out.acts.push(action),
        }
    }
    out
}

/// Одинаковы ли окна с точностью до надписей и действий.
fn same_shape<A: PartialEq>(a: &[Line<A>], b: &[Line<A>]) -> bool {
    let items = |x: &[Item<A>], y: &[Item<A>]| {
        x.len() == y.len() && x.iter().zip(y).all(|(x, y)| x.2 == y.2)
    };
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| match (a, b) {
            (Line::Button(_, _, x), Line::Button(_, _, y)) => x == y,
            (Line::Row(x), Line::Row(y)) | (Line::Entry(_, x), Line::Entry(_, y)) => items(x, y),
            (Line::Header(x, w), Line::Header(y, v)) => w == v && items(x, y),
            (
                Line::Field {
                    field: f,
                    presets: x,
                    ..
                },
                Line::Field {
                    field: g,
                    presets: y,
                    ..
                },
            ) => f == g && items(x, y),
            (Line::Sticker(s, x), Line::Sticker(q, y)) => {
                s == q && same_shape(std::slice::from_ref(&**x), std::slice::from_ref(&**y))
            }
            (Line::Record(s, x, w, _, t), Line::Record(q, y, v, _, u)) => {
                s == q && w == v && t == u && x.len() == y.len()
            }
            (Line::Cells(x, w, c), Line::Cells(y, v, d)) => w == v && c == d && x.len() == y.len(),
            (Line::Tiles(x), Line::Tiles(y)) => {
                x.len() == y.len() && x.iter().zip(y).all(|(x, y)| x.2 == y.2)
            }
            (Line::Scale(x, c), Line::Scale(y, d)) => x == y && c == d,
            (Line::Hero(x, _), Line::Hero(y, _)) => x == y,
            (Line::Cards(x), Line::Cards(y)) => {
                let same = |(x, y): (&Card<A>, &Card<A>)| x.art == y.art && x.tone == y.tone;
                x.len() == y.len() && x.iter().zip(y).all(same)
            }
            (Line::Map(x, _), Line::Map(y, _)) => x == y,
            _ => std::mem::discriminant(a) == std::mem::discriminant(b),
        })
}

/// Что нарисовано в окне.
pub struct Shown<A> {
    lines: Vec<Line<A>>,
    typing: Option<Field>,
    lang: Lang,
}

impl<A> Default for Shown<A> {
    fn default() -> Self {
        Self {
            lines: Vec::new(),
            typing: None,
            lang: di_lang::current(),
        }
    }
}

/// Нарисовать строки в `root`: надписи — на месте, остальное — перестроить.
pub fn draw<A: Clone + PartialEq + Send + Sync + 'static>(
    commands: &mut Commands,
    root: Entity,
    font: &Handle<Font>,
    lines: Vec<Line<A>>,
    shown: &mut Shown<A>,
    live: &mut Live<A>,
) {
    let typing = live.typing.field.filter(|f| {
        let mut fields = lines.iter();
        fields.any(|l| matches!(l, Line::Field { field, .. } if field == f))
    });
    let lang = di_lang::current();
    if shown.lang == lang && shown.lines == lines && typing.is_none() && shown.typing.is_none() {
        return;
    }
    let Changing {
        mut texts,
        acts,
        values,
        graphs,
        quotes,
    } = changing(&lines);
    let entered = format!("{}|", live.typing.text);
    if let Some(field) = typing {
        // надпись поля идёт следом за его подписью
        let mut n = 0;
        for line in &lines {
            if matches!(line, Line::Field { field: f, .. } if *f == field) {
                texts[n + 1] = &entered;
                break;
            }
            n += changing(std::slice::from_ref(line)).texts.len();
        }
    }
    // подписи внутри графиков со строками не сверяются: другой язык рисует окно заново
    if shown.lang == lang && typing == shown.typing && same_shape(&shown.lines, &lines) {
        for (slot, mut text) in &mut live.texts {
            if slot.root == root && text.0 != texts[slot.index] {
                text.0 = texts[slot.index].into();
            }
        }
        for (slot, mut act) in &mut live.acts {
            if slot.root == root && act.0 != *acts[slot.index] {
                act.0 = acts[slot.index].clone();
            }
        }
        for (slot, mut field) in &mut live.boxes {
            if slot.root == root && field.1 != values[slot.index] {
                field.1 = values[slot.index].into();
            }
        }
        for (slot, mut graph) in &mut live.graphs {
            if slot.root == root && *graph != *graphs[slot.index] {
                *graph = graphs[slot.index].clone();
            }
        }
        for (slot, mut shown) in &mut live.quotes {
            if slot.root == root && *shown != *quotes[slot.index] {
                *shown = quotes[slot.index].clone();
            }
        }
    } else if live.mouse.pressed(MouseButton::Left) && !shown.lines.is_empty() {
        // кнопка под указателем должна дожить до отпускания, иначе щелчок пропадёт
        return;
    } else {
        commands.entity(root).despawn_children();
        commands.entity(root).with_children(|p| {
            let mut painter = Painter {
                root,
                font,
                texts: &texts,
                text: 0,
                act: 0,
                field: 0,
                graph: 0,
                quotes: 0,
            };
            for line in &lines {
                painter.line(p, line, typing);
            }
        });
    }
    *shown = Shown {
        lines,
        typing,
        lang,
    };
}

struct Painter<'a> {
    root: Entity,
    font: &'a Handle<Font>,
    texts: &'a [&'a str],
    text: usize,
    act: usize,
    field: usize,
    graph: usize,
    quotes: usize,
}

impl Painter<'_> {
    fn next(&mut self) -> (Slot, String) {
        let index = self.text;
        self.text += 1;
        let slot = Slot {
            root: self.root,
            index,
        };
        (slot, self.texts[index].into())
    }

    fn act<A: Clone + Send + Sync + 'static>(&mut self, action: &A) -> impl Bundle + use<A> {
        let index = self.act;
        self.act += 1;
        let slot = Slot {
            root: self.root,
            index,
        };
        (Act(action.clone()), slot)
    }

    fn text(&mut self, p: &mut ChildSpawnerCommands, size: f32, color: Color) {
        let (slot, t) = self.next();
        p.spawn((slot, text(self.font, t, size, color), Node::default()));
    }

    fn button<A: Clone + Send + Sync + 'static>(
        &mut self,
        p: &mut ChildSpawnerCommands,
        (_, action, tone): &Item<A>,
    ) {
        let (slot, label) = self.next();
        let key = self.act(action);
        button_with(p, self.font, &label, tone.color(), key, slot);
    }

    fn line<A: Clone + Send + Sync + 'static>(
        &mut self,
        p: &mut ChildSpawnerCommands,
        line: &Line<A>,
        typing: Option<Field>,
    ) {
        match line {
            Line::Title(_) => self.text(p, 20., Color::WHITE),
            Line::Heading(_) => self.text(p, 16., GOLD),
            Line::Sticker(sticker, inner) => {
                let title = matches!(**inner, Line::Title(_));
                p.spawn(Node {
                    justify_content: JustifyContent::Start,
                    ..row()
                })
                .with_children(|r| {
                    r.spawn(sticker.sized(if title { 46. } else { 26. }));
                    self.line(r, inner, typing);
                });
            }
            Line::Note(_) => self.text(p, 13., LIGHT),
            Line::Text(_) => self.text(p, 14., Color::WHITE),
            Line::Good(_) => self.text(p, 14., GREEN),
            Line::Bad(_) => self.text(p, 14., PINK),
            // кнопка шириной со столбец: длинная надпись переносится, а не вылезает за край
            Line::Button(t, a, tone) => {
                p.spawn(Node {
                    flex_direction: FlexDirection::Column,
                    flex_shrink: 0.,
                    ..default()
                })
                .with_children(|r| {
                    self.button(r, &(t.clone(), a.clone(), *tone));
                });
            }
            Line::Row(items) => {
                p.spawn(row()).with_children(|r| {
                    for item in items {
                        self.button(r, item);
                    }
                });
            }
            Line::Entry(_, items) => {
                p.spawn(row()).with_children(|r| {
                    let (slot, t) = self.next();
                    r.spawn((
                        slot,
                        text(self.font, t, 13., Color::WHITE),
                        Node {
                            flex_grow: 1.,
                            flex_basis: px(0),
                            ..default()
                        },
                    ));
                    // кнопки не растягиваются: всё лишнее место — записи
                    r.spawn(Node {
                        column_gap: px(6),
                        flex_shrink: 0.,
                        ..default()
                    })
                    .with_children(|b| {
                        for item in items {
                            self.button(b, item);
                        }
                    });
                });
            }
            Line::Field {
                field,
                value,
                presets,
                ..
            } => {
                p.spawn(row()).with_children(|r| {
                    let (slot, t) = self.next();
                    r.spawn((
                        slot,
                        text(self.font, t, 13., LIGHT),
                        // поля друг под другом начинаются с одного места
                        if presets.is_empty() {
                            let node = Node {
                                width: percent(48),
                                flex_shrink: 0.,
                                ..default()
                            };
                            (TextLayout::default(), node)
                        } else {
                            let node = Node {
                                min_width: px(50),
                                flex_shrink: 0.,
                                ..default()
                            };
                            (TextLayout::no_wrap(), node)
                        },
                    ));
                    self.input(r, *field, value, typing == Some(*field));
                    for item in presets {
                        self.button(r, item);
                    }
                });
            }
            Line::Record(sticker, cells, widths, action, tone) => {
                let key = self.act(action);
                let chosen = *tone == Tone::Chosen;
                p.spawn((
                    key,
                    crate::widgets::Pressable,
                    di_game::lobby::button_finish(tone.color()),
                    Node {
                        height: px(27),
                        align_items: AlignItems::Center,
                        flex_shrink: 0.,
                        border_radius: BorderRadius::all(px(4)),
                        ..default()
                    },
                ))
                .with_children(|r| {
                    r.spawn((
                        *sticker,
                        Node {
                            position_type: PositionType::Absolute,
                            left: px(4),
                            width: px(25),
                            height: px(25),
                            ..default()
                        },
                    ));
                    for (i, (_, &width)) in cells.iter().zip(*widths).enumerate() {
                        let (slot, t) = self.next();
                        r.spawn((
                            slot,
                            text(self.font, t, 13., if chosen { INK } else { Color::WHITE }),
                            TextLayout::no_wrap(),
                            Node {
                                width: px(width),
                                padding: UiRect::left(px(if i == 0 { 34 } else { 8 })),
                                overflow: Overflow::clip(),
                                ..default()
                            },
                        ));
                    }
                });
            }
            Line::Header(items, widths) => {
                p.spawn(Node {
                    flex_shrink: 0.,
                    ..default()
                })
                .with_children(|r| {
                    for (item, &width) in items.iter().zip(*widths) {
                        r.spawn(Node {
                            width: px(width),
                            padding: UiRect::right(px(3)),
                            ..default()
                        })
                        .with_children(|cell| self.button(cell, item));
                    }
                });
            }
            Line::Cells(cells, widths, color) => {
                p.spawn(Node {
                    flex_shrink: 0.,
                    ..default()
                })
                .with_children(|r| {
                    for (_, &width) in cells.iter().zip(*widths) {
                        let (slot, t) = self.next();
                        // обрезает родитель: сам себя текст не режет
                        r.spawn(Node {
                            width: px(width),
                            padding: UiRect::left(px(8)),
                            overflow: Overflow::clip(),
                            ..default()
                        })
                        .with_child((
                            slot,
                            text(self.font, t, 13., *color),
                            TextLayout::no_wrap(),
                        ));
                    }
                });
            }
            Line::Tiles(tiles) => {
                p.spawn(row()).with_children(|r| {
                    for (_, _, color) in tiles {
                        r.spawn((
                            BackgroundColor(CELL),
                            Node {
                                flex_direction: FlexDirection::Column,
                                flex_grow: 1.,
                                flex_basis: px(0),
                                padding: UiRect::axes(px(10), px(6)),
                                border_radius: BorderRadius::all(px(6)),
                                ..default()
                            },
                        ))
                        .with_children(|tile| {
                            self.text(tile, 20., *color);
                            self.text(tile, 12., LIGHT);
                        });
                    }
                });
            }
            Line::Scale(value, color) => {
                p.spawn((
                    BackgroundColor(CELL),
                    Node {
                        height: px(12),
                        flex_shrink: 0.,
                        border_radius: BorderRadius::all(px(6)),
                        overflow: Overflow::clip(),
                        ..default()
                    },
                ))
                .with_children(|bar| {
                    let width = percent(f32::from(*value));
                    bar.spawn((BackgroundColor(*color), Node { width, ..default() }));
                    for mark in [spirit::LOW, spirit::HIGH] {
                        bar.spawn((
                            BackgroundColor(INK),
                            Node {
                                position_type: PositionType::Absolute,
                                left: percent(mark as f32),
                                width: px(2),
                                height: percent(100),
                                ..default()
                            },
                        ));
                    }
                });
            }
            Line::Graph(graph) => {
                let index = self.graph;
                self.graph += 1;
                p.spawn((
                    graph.clone(),
                    Slot {
                        root: self.root,
                        index,
                    },
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: px(2),
                        flex_shrink: 0.,
                        ..default()
                    },
                ));
            }
            Line::Quotes(quotes) => {
                let index = self.quotes;
                self.quotes += 1;
                p.spawn((
                    quotes.clone(),
                    Slot {
                        root: self.root,
                        index,
                    },
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: px(2),
                        flex_shrink: 0.,
                        ..default()
                    },
                ));
            }
            Line::Hero(art, _) => self.hero(p, art),
            Line::Cards(cards) => self.cards(p, cards),
            Line::Map(map, action) => {
                let key = self.act(action);
                p.spawn((
                    key,
                    *map,
                    Node {
                        width: percent(if map.full { 78 } else { 100 }),
                        aspect_ratio: Some(map.aspect()),
                        align_self: AlignSelf::Center,
                        flex_shrink: 0.,
                        border: UiRect::all(px(1)),
                        border_radius: BorderRadius::all(px(7)),
                        overflow: Overflow::clip(),
                        ..default()
                    },
                    BorderColor::all(EDGE),
                ));
            }
        }
    }

    /// Рисунок светлеет справа, слова — на его тёмной левой части.
    fn hero(&mut self, p: &mut ChildSpawnerCommands, art: &'static str) {
        p.spawn((
            BackgroundColor(INK),
            BorderColor::all(EDGE),
            Node {
                height: px(136),
                flex_shrink: 0.,
                border: UiRect::all(px(1)),
                border_radius: BorderRadius::all(px(8)),
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .with_children(|hero| {
            hero.spawn((
                Art {
                    name: art,
                    small: false,
                },
                Node {
                    position_type: PositionType::Absolute,
                    width: percent(100),
                    top: px(-20),
                    ..default()
                },
            ));
            hero.spawn(Node {
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                width: percent(100),
                padding: UiRect::axes(px(18), px(8)),
                row_gap: px(5),
                ..default()
            })
            .with_children(|words| {
                self.text(words, 13., GOLD);
                self.text(words, 34., Color::WHITE);
                self.text(words, 14., LIGHT);
            });
        });
    }

    fn cards<A: Clone + Send + Sync + 'static>(
        &mut self,
        p: &mut ChildSpawnerCommands,
        cards: &[Card<A>],
    ) {
        p.spawn(Node {
            display: Display::Grid,
            grid_template_columns: RepeatedGridTrack::flex(3, 1.),
            column_gap: px(6),
            row_gap: px(6),
            flex_shrink: 0.,
            ..default()
        })
        .with_children(|grid| {
            for card in cards {
                let (key, color) = (self.act(&card.action), card.tone.color());
                let chosen = card.tone == Tone::Chosen;
                grid.spawn((
                    key,
                    crate::widgets::Pressable,
                    // золотая заливка закрыла бы рисунок: выбранная клетка — в золотой рамке
                    di_game::lobby::button_finish(if chosen { SEA } else { color }),
                    BorderColor::all(if chosen { GOLD } else { EDGE.with_alpha(0.45) }),
                    Node {
                        height: px(92),
                        border: UiRect::all(px(if chosen { 3 } else { 1 })),
                        border_radius: BorderRadius::all(px(7)),
                        overflow: Overflow::clip(),
                        ..default()
                    },
                ))
                .with_children(|cell| {
                    if let Some(name) = card.art {
                        cell.spawn((
                            Art { name, small: true },
                            Node {
                                position_type: PositionType::Absolute,
                                width: percent(100),
                                ..default()
                            },
                        ));
                    }
                    cell.spawn((
                        Pickable::IGNORE,
                        Node {
                            flex_direction: FlexDirection::Column,
                            justify_content: JustifyContent::SpaceBetween,
                            width: percent(100),
                            padding: UiRect::axes(px(9), px(6)),
                            ..default()
                        },
                    ))
                    .with_children(|words| {
                        self.text(words, 12., GOLD);
                        self.text(words, 15., Color::WHITE);
                        self.text(words, 12., LIGHT);
                    });
                });
            }
        });
    }

    fn input(&mut self, p: &mut ChildSpawnerCommands, field: Field, value: &str, active: bool) {
        let (slot, t) = self.next();
        let index = self.field;
        self.field += 1;
        p.spawn((
            FieldBox(field, value.into()),
            Slot {
                root: self.root,
                index,
            },
            BackgroundColor(Color::srgb_u8(8, 16, 29)),
            BorderColor::all(if active { GOLD } else { EDGE }),
            Node {
                width: px(if field.is_text() { 210 } else { 116 }),
                height: px(32),
                flex_grow: 1.,
                align_items: AlignItems::Center,
                padding: UiRect::axes(px(9), px(4)),
                border: UiRect::all(px(if active { 2 } else { 1 })),
                border_radius: BorderRadius::all(px(5)),
                overflow: Overflow::clip(),
                ..default()
            },
        ))
        .with_child((
            slot,
            text(self.font, t, 14., Color::WHITE),
            TextLayout::no_wrap(),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_read_as_players_write_them() {
        assert_eq!(number("$1 234,5"), Ok(1234.5));
        assert_eq!(number(" 12% "), Ok(12.0));
        let read = |lang, text| di_lang::scoped(lang, || number(text));
        assert_eq!(read(Lang::En, "$1,234.5"), Ok(1234.5));
        assert_eq!(read(Lang::En, "12,5"), Ok(12.5));
        assert_eq!(read(Lang::Es, "$1.234.567"), Ok(1_234_567.0));
        assert_eq!(read(Lang::Es, "0,125"), Ok(0.125));
        assert_eq!(read(Lang::PtBr, "1.50"), Ok(1.5));
        assert_eq!(read(Lang::Fr, "1\u{a0}234,5\u{a0}$"), Ok(1234.5));
        for bad in ["", "1.2.3", "много", "inf"] {
            assert!(number(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_new_words_keep_the_window_in_place() {
        let a = [
            Line::Text("$1".into()),
            Line::Button("Да".into(), 1, Tone::Go),
        ];
        let b = [
            Line::Text("$2".into()),
            Line::Button("Нет".into(), 2, Tone::Go),
        ];
        assert!(same_shape(&a, &b));
        let c = [
            Line::Text("$2".into()),
            Line::Button("Нет".into(), 2, Tone::Danger),
        ];
        assert!(!same_shape(&b, &c));
        assert!(!same_shape(&a, &a[..1]));
    }

    /// Щелчок по полю, ввод и Enter; клавиши не доходят до остальной игры.
    #[test]
    fn typing_takes_the_keyboard() {
        let mut app = App::new();
        app.init_resource::<Typing>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_message::<Typed>()
            .add_message::<KeyboardInput>()
            .add_message::<PointerClick>()
            .add_systems(Update, typing);
        app.world_mut()
            .spawn(FieldBox(Field::Price, "1".to_string()));
        *app.world_mut().resource_mut::<Typing>() = Typing {
            field: Some(Field::Price),
            text: "1".into(),
            before: "1".into(),
        };
        let press = |app: &mut App, code: KeyCode, text: &str| {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(code);
            app.world_mut().write_message(KeyboardInput {
                key_code: code,
                logical_key: bevy::input::keyboard::Key::Character(text.into()),
                state: ButtonState::Pressed,
                text: Some(text.into()),
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
            app.update();
            let keys = app.world().resource::<ButtonInput<KeyCode>>();
            assert!(!keys.pressed(code) && !keys.just_pressed(code));
        };
        press(&mut app, KeyCode::Digit5, "5");
        press(&mut app, KeyCode::KeyM, "ь");
        assert_eq!(app.world().resource::<Typing>().text, "15");
        press(&mut app, KeyCode::Enter, "\r");
        assert_eq!(app.world().resource::<Typing>().field, None);
        let messages = app.world().resource::<Messages<Typed>>();
        let last = messages.iter_current_update_messages().last().unwrap();
        assert_eq!(
            *last,
            Typed {
                field: Field::Price,
                text: "15".into(),
                done: true
            }
        );
    }
}
