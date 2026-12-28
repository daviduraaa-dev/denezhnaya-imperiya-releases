//! Окно ивента компании: рассказ, ответы с ценой и последствиями, потом итог.
//!
//! Окно выскакивает само и ставит игру на паузу. Ивент можно отложить: время пойдёт дальше,
//! а слева останется кнопка со счётчиком дней. Правила и тексты — в `di_core::affairs`.

use std::cmp::Ordering;

use bevy::prelude::*;
use di_core::{
    Command, Country, Game,
    affairs::{By, Choice, EventId, Open, Outcome, Resolved, Scene, Sector, capital},
    clock::Speed,
    format::money,
    managers::Role,
};

use super::{Action, Line, WindowSystems, Windows, managers};
use crate::city::{
    GameCountry,
    simulation::{ActionReply, Current, SaveState, Session},
};
use crate::lines::{self, GREEN, Live, PINK, Scrolls, Shown, Tone};
use crate::stickers::Sticker;
use crate::widgets::{LIGHT, UiFont, card, card_node};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deed {
    /// Открыть отложенный ивент.
    Show(u32),
    /// Выбрать ответ.
    Choose(u8),
    /// Отложить ивент или закрыть итог.
    Close,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// Ивент на экране.
    shown: Option<u32>,
    /// Уже выскакивали: второй раз сами не открываются.
    seen: Vec<u32>,
    /// Паузу поставило это окно.
    paused: bool,
    /// Ивент открыт кнопкой, а не выскочил сам.
    by_hand: bool,
    /// Ответ отправлен, экономика его ещё не приняла.
    sent: bool,
    refusal: Option<String>,
    /// Время общее с друзьями.
    shared: bool,
}

impl State {
    pub fn is_open(&self) -> bool {
        self.shown.is_some()
    }

    pub fn act(&mut self, deed: Deed) -> Option<Command> {
        match deed {
            Deed::Show(id) => {
                self.show(id);
                self.by_hand = true;
                None
            }
            Deed::Choose(choice) => {
                let id = self.shown.filter(|_| !self.sent)?;
                self.sent = true;
                self.refusal = None;
                Some(Command::Decide(id, choice))
            }
            Deed::Close => {
                self.shown = None;
                None
            }
        }
    }

    fn show(&mut self, id: u32) {
        self.shown = Some(id);
        self.sent = false;
        self.by_hand = false;
        self.refusal = None;
        if !self.seen.contains(&id) {
            self.seen.push(id);
        }
    }

    /// Новый день: показать новый ивент или итог ивента, который решился сам.
    pub fn follow(&mut self, game: &Game) {
        let affairs = &game.company().affairs;
        let known = |id: u32| {
            affairs.open.iter().any(|o| o.id == id) || affairs.log.iter().any(|r| r.id == id)
        };
        // банкротство начинает счёт ивентов заново
        self.seen.retain(|&id| known(id));
        self.shown = self.shown.filter(|&id| known(id));
        if let Some(id) = self.shown {
            // итог уже на экране: второй раз сам не откроется
            if affairs.log.iter().any(|r| r.id == id) {
                self.seen.retain(|&s| s != id);
            }
            return;
        }
        let solved = affairs
            .log
            .iter()
            .find(|r| r.by == By::Chance && self.seen.contains(&r.id));
        if let Some(solved) = solved {
            let id = solved.id;
            self.show(id);
            // итог показывается один раз
            self.seen.retain(|&s| s != id);
        } else if let Some(open) = affairs.open.iter().find(|o| !self.seen.contains(&o.id)) {
            self.show(open.id);
        }
    }
}

/// Ивенты, которые ждут ответа, — для кнопки слева.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Waiting {
    pub count: usize,
    /// Самый срочный.
    pub id: u32,
    pub left: u32,
}

pub fn waiting(game: &Game) -> Option<Waiting> {
    let open = &game.company().affairs.open;
    let first = open.iter().min_by_key(|o| o.deadline())?;
    Some(Waiting {
        count: open.len(),
        id: first.id,
        left: first.deadline().saturating_sub(game.world.cities.day),
    })
}

/// `1 день`, `3 дня`, `14 дней`.
pub fn days(n: u32) -> String {
    let word = match (n % 10, n % 100) {
        (_, 11..=14) => "дней",
        (1, _) => "день",
        (2..=4, _) => "дня",
        _ => "дней",
    };
    format!("{n} {word}")
}

/// Отрасль и место ивента.
pub fn place(country: &Country, event: EventId, scene: Scene) -> String {
    let city = &country.city(scene.city).name;
    if event.sector == Sector::General {
        return format!("Вся компания · {city}");
    }
    format!(
        "{} · {}, {city}",
        event.sector.def().name,
        scene.kind.def().name.to_lowercase()
    )
}

/// Перемены словами: «репутация +8, расход $20 000».
pub fn changes(reputation: f64, cash: f64, brand: f64) -> String {
    let mut parts = Vec::new();
    if reputation.abs() >= 0.05 {
        let sign = if reputation > 0.0 { '+' } else { '−' };
        let points = format!("{:.1}", reputation.abs()).replace(".0", "");
        parts.push(format!("репутация {sign}{}", points.replace('.', ",")));
    }
    if cash > 0.0 {
        parts.push(format!("доход {}", money(cash)));
    } else if cash < 0.0 {
        parts.push(format!("расход {}", money(-cash)));
    }
    if brand > 0.0 {
        parts.push(format!("известность товаров +{brand:.0}"));
    }
    if parts.is_empty() {
        return "ничего не изменится".into();
    }
    parts.join(", ")
}

/// Хороший, плохой или нейтральный исход.
pub fn verdict(outcome: &Outcome, cash: f64) -> Ordering {
    let good = outcome.reputation + outcome.money + outcome.brand;
    good.total_cmp(&0.0).then(if cash < 0.0 {
        Ordering::Less
    } else {
        Ordering::Equal
    })
}

pub fn tinted(verdict: Ordering, text: String) -> Line {
    match verdict {
        Ordering::Greater => Line::Good(text),
        Ordering::Less => Line::Bad(text),
        Ordering::Equal => Line::Text(text),
    }
}

fn sticker(sector: Sector) -> Sticker {
    match sector {
        Sector::Agro => Sticker::Wheat,
        Sector::Food => Sticker::Bread,
        Sector::Textile => Sticker::Factory,
        Sector::Wood => Sticker::Tree,
        Sector::Metal => Sticker::Steel,
        Sector::Materials => Sticker::Bricks,
        Sector::Electronics => Sticker::Radio,
        Sector::Petro => Sticker::Oil,
        Sector::Pharma => Sticker::Pill,
        Sector::Auto => Sticker::Car,
        Sector::Trade => Sticker::Cart,
        Sector::Transport => Sticker::Truck,
        Sector::Banks => Sticker::Bank,
        Sector::Property => Sticker::Office,
        Sector::General => Sticker::Briefcase,
    }
}

/// Возможные последствия ответа.
fn consequences(open: &Open, choice: &Choice) -> String {
    let of = |o: &Outcome| changes(o.reputation, open.share(o.money), o.brand);
    if choice.sure() {
        return capital(&of(choice.outcome(true)));
    }
    format!(
        "{}%: {}    ·    {}%: {}",
        choice.chance,
        of(choice.outcome(true)),
        100 - choice.chance,
        of(choice.outcome(false))
    )
}

fn title(country: &Country, event: EventId, scene: Scene) -> [Line; 2] {
    let name = Line::Title(event.def().name.into());
    [
        Line::Sticker(sticker(event.sector), Box::new(name)),
        Line::Note(place(country, event, scene)),
    ]
}

/// Ивент ждёт ответа.
fn question(country: &Country, game: &Game, open: &Open, state: &State) -> Vec<Line> {
    let company = game.company();
    let mut out = title(country, open.event, open.scene).to_vec();
    let def = open.event.def();
    out.push(Line::Text(def.story.into()));
    out.push(Line::Heading("Что делать?".into()));
    for (i, choice) in def.choices.iter().enumerate() {
        let price = open.share(choice.cost);
        let label = if price > 0.0 {
            format!("{}  ·  {}", choice.label, money(price))
        } else {
            format!("{}  ·  бесплатно", choice.label)
        };
        let act = Action::Event(Deed::Choose(i as u8));
        out.push(Line::Button(label, act, Tone::Plain));
        if price > company.cash.max(0.0) {
            let cash = money(company.cash);
            out.push(Line::Bad(format!("Не хватает денег: на счёте {cash}")));
        }
        out.push(Line::Note(consequences(open, choice)));
    }
    if let Some(refusal) = &state.refusal {
        out.push(Line::Bad(format!("Не вышло: {refusal}")));
    }
    let left = open.deadline().saturating_sub(game.world.cities.day);
    out.push(Line::Heading(format!("На ответ: {}", days(left))));
    if state.shared {
        out.push(Line::Note(
            "Время общее, но на ответ есть не меньше 40 секунд при любой скорости.".into(),
        ));
    }
    out.push(Line::Note(format!(
        "Потом ответ выберется случайно. Репутация сейчас: {:.0} из 100.",
        company.affairs.reputation.floor()
    )));
    if company.managers.get(Role::Affairs).is_none() {
        if !def.major() {
            let label = "Нанять управляющего делами: мелкое решит он";
            out.push(managers::hire(game, Role::Affairs, label));
        }
    } else if def.major() {
        out.push(Line::Note(
            "Это крупный ивент: такие управляющий делами оставляет вам.".into(),
        ));
    } else {
        out.push(Line::Note(
            "Управляющему делами не хватило денег сверх предела, который вы задали.".into(),
        ));
    }
    let later = Action::Event(Deed::Close);
    out.push(Line::Button("Решить позже".into(), later, Tone::Template));
    out
}

/// Чем закончился ивент.
fn result(country: &Country, game: &Game, solved: &Resolved) -> Vec<Line> {
    let mut out = title(country, solved.event, solved.scene).to_vec();
    let outcome = solved.outcome();
    let how = match solved.by {
        By::Player => "Ваш ответ",
        By::Chance => "Срок вышел, ответ выбран случайно",
        By::Managers => "Решил управляющий делами",
    };
    out.push(Line::Text(format!("{how}: {}", solved.choice().label)));
    out.push(Line::Text(outcome.text.into()));
    let color = |n: f64| match n.total_cmp(&0.0) {
        Ordering::Greater => GREEN,
        Ordering::Less => PINK,
        Ordering::Equal => LIGHT,
    };
    let signed = |n: f64, text: String| match n.total_cmp(&0.0) {
        Ordering::Greater => format!("+{text}"),
        Ordering::Less => format!("−{text}"),
        Ordering::Equal => text,
    };
    let (points, cash) = (solved.reputation, solved.money + 0.0);
    let points = (points * 10.0).round() / 10.0 + 0.0;
    let mut tiles = vec![
        (
            signed(points, format!("{}", points.abs()).replace('.', ",")),
            format!(
                "репутация, теперь {:.0}",
                game.company().affairs.reputation.floor()
            ),
            color(points),
        ),
        (
            signed(cash, money(cash.abs())),
            "деньги".into(),
            color(cash),
        ),
    ];
    if outcome.brand > 0.0 {
        tiles.push((
            format!("+{:.0}", outcome.brand),
            "известность".into(),
            GREEN,
        ));
    }
    out.push(Line::Tiles(tiles));
    let close = Action::Event(Deed::Close);
    out.push(Line::Button("Продолжить".into(), close, Tone::Go));
    out
}

pub fn contents(country: &Country, game: &Game, state: &State) -> Vec<Line> {
    let affairs = &game.company().affairs;
    let Some(id) = state.shown else {
        return Vec::new();
    };
    if let Some(open) = affairs.open.iter().find(|o| o.id == id) {
        return question(country, game, open, state);
    }
    let solved = affairs.log.iter().find(|r| r.id == id);
    solved.map_or(Vec::new(), |r| result(country, game, r))
}

pub struct EventPlugin;

impl Plugin for EventPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn)
            .add_systems(Update, (follow, pause, draw).chain().after(WindowSystems));
    }
}

/// Затемнение на весь экран: пока ивент открыт, карта и кнопки под ним не нажимаются.
#[derive(Component)]
struct Shade;
#[derive(Component)]
struct Body;

fn spawn(mut commands: Commands) {
    commands
        .spawn((
            Shade,
            Visibility::Hidden,
            GlobalZIndex(41),
            BackgroundColor(Color::srgba(0.01, 0.02, 0.05, 0.55)),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .with_child((
            Body,
            Scrolls,
            ScrollPosition::default(),
            card(),
            Node {
                position_type: PositionType::Relative,
                width: px(680),
                max_height: percent(94),
                overflow: Overflow::scroll_y(),
                padding: UiRect::all(px(20)),
                row_gap: px(8),
                ..card_node()
            },
        ));
}

fn follow(
    mut windows: ResMut<Windows>,
    current: Res<Current>,
    session: Option<Res<Session>>,
    mut replies: MessageReader<ActionReply>,
) {
    let Some(snapshot) = &current.0 else { return };
    let refusal = replies.read().find_map(|r| r.0.clone().err());
    let mut next = windows.event.clone();
    if next.sent && refusal.is_some() {
        next.sent = false;
        next.refusal = refusal;
    }
    next.shared = session.is_some_and(|s| s.is_shared());
    next.follow(&snapshot.game);
    // окна перерисовываются, только если что-то изменилось
    if next != windows.event {
        windows.event = next;
    }
}

/// Пока окно открыто, время стоит. Итог отложенного ивента игру не останавливает.
fn pause(
    mut windows: ResMut<Windows>,
    current: Res<Current>,
    session: Option<Res<Session>>,
    mut state: ResMut<SaveState>,
    mut inherited: Local<Option<bool>>,
) {
    let (Some(snapshot), Some(session)) = (&current.0, session) else {
        *inherited = None;
        return;
    };
    if session.is_guest() {
        return;
    }
    // время общее с друзьями: окно его не останавливает, но паузу, с которой партия открылась,
    // после ответа снимает, как и в одиночной игре
    let shared = session.is_shared();
    let stood = snapshot.pace.selected == Speed::Paused;
    let inherited = inherited.get_or_insert(stood);
    *inherited &= stood;
    let (event, pace) = (&windows.event, snapshot.pace);
    let open = &snapshot.game.company().affairs.open;
    let asks = event
        .shown
        .is_some_and(|id| open.iter().any(|o| o.id == id));
    if asks && !event.paused {
        if !stood {
            if !shared {
                session.send(Command::Speed(state.toggle_pause(pace)));
                windows.event.paused = true;
            }
        } else if !event.by_hand && (!shared || *inherited) {
            // партия, сохранённая с открытым ивентом, уже стоит: после ответа время пойдёт.
            // Паузу самого игрока окно не снимает
            windows.event.paused = true;
        }
    } else if event.shown.is_none() && event.paused {
        if pace.selected == Speed::Paused {
            session.send(Command::Speed(state.toggle_pause(pace)));
        }
        windows.event.paused = false;
    }
}

#[allow(clippy::too_many_arguments)]
fn draw(
    mut commands: Commands,
    windows: Res<Windows>,
    current: Res<Current>,
    session: Option<Res<Session>>,
    country: Option<Res<GameCountry>>,
    font: Option<Res<UiFont>>,
    mut shade: Single<&mut Visibility, With<Shade>>,
    body: Single<(Entity, &mut ScrollPosition), With<Body>>,
    mut live: Live<Action>,
    mut shown: Local<Shown<Action>>,
    mut last: Local<Option<u32>>,
) {
    let (Some(snapshot), Some(country), Some(font), Some(_), true) =
        (&current.0, country, font, session, windows.event.is_open())
    else {
        shade.set_if_neq(Visibility::Hidden);
        return;
    };
    shade.set_if_neq(Visibility::Inherited);
    if !(current.is_changed() || windows.is_changed()) {
        return;
    }
    let (root, mut position) = body.into_inner();
    if *last != windows.event.shown {
        *last = windows.event.shown;
        position.0 = Vec2::ZERO;
    }
    let lines = contents(&country.0, &snapshot.game, &windows.event);
    lines::draw(&mut commands, root, &font.0, lines, &mut shown, &mut live);
}
