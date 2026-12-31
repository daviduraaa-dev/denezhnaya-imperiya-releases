//! Большие окна партии: «Бизнес» (F), «Города» (G), «Банк» (B), «Сводки» (R), «Менеджеры» (H),
//! «Новости» (N) и «Настройки». Открываются кнопками слева под верхней
//! строкой, закрываются крестиком, Esc или той же кнопкой.
//!
//! Ивент компании выскакивает поверх них: [`event`]. Рядом с кнопками открывается разведка: [`prospect`].
//!
//! Содержимое собирают `contents` модулей [`business`], [`cities`], [`exchange`], [`reports`], [`managers`] и [`news`] из последнего снимка, вид —
//! [`crate::lines`]. Экономику окна меняют только командами.

pub mod accounts;
mod atlas;
pub mod bank;
pub mod business;
pub mod cities;
pub(crate) mod demo;
pub mod event;
pub mod exchange;
mod hour;
pub mod managers;
pub mod news;
mod property;
pub mod prospect;
pub mod reports;
pub mod rivalry;
pub mod spirit;
#[cfg(test)]
mod tests;

use bevy::{picking::events::PointerClick, prelude::*, window::PrimaryWindow};
use di_core::{Building, BuildingId, CityId, Command, Country, Game, PlotId, command::Location};
use di_game::lobby::{HELP, Lobby, Pref, Preferences, Spoken};
use di_lang::{Key, tr};

use crate::art::{Art, Gallery};
use crate::city::{
    GameCountry,
    simulation::{ActionReply, Current, SaveState, Session},
};
use crate::display::Vsync;
use crate::lines::money;
use crate::lines::{self, Act, Field, Live, Scrolls, Shown, Tone, Typed};
use crate::map::MapView;
use crate::person::{Work, ui::SheetOpen};
use crate::quotes::Zoomed;
use crate::sound::Cue;
use crate::stickers::Sticker;
use crate::widgets::{
    CELL, EDGE, LIGHT, OFF, Said, UiFont, button, button_with, card, card_node, row, text,
};

pub type Line = lines::Line<Action>;
pub type Item = lines::Item<Action>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Business,
    Cities,
    Bank,
    Reports,
    Managers,
    News,
    Settings,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Открыть окно, а если оно открыто — закрыть.
    Toggle(Kind),
    Close,
    Business(business::Deed),
    City(cities::Deed),
    Exchange(exchange::Deed),
    Report(reports::Deed),
    Manager(managers::Deed),
    /// Вкладка новостей и её страница.
    News(news::Tab, usize),
    Event(event::Deed),
    /// Скупка, победа и разорение.
    Rivalry(rivalry::Deed),
    /// Открыть или закрыть окошко разведки.
    Survey,
    /// Искать руду вокруг персонажа.
    Prospect,
    /// Открыть или закрыть окно персонажа.
    Person,
    /// Следующее значение настройки.
    Pref(Pref),
}

/// Столбцы окна.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contents {
    pub left: Vec<Line>,
    pub right: Vec<Line>,
}

/// Какая команда окна ждёт ответа экономики.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Waiting {
    /// Показать ответ.
    Reply,
    /// При удаче закрыть окно и открыть карту.
    View,
    /// При удаче закрыть окно и показать участок на карте.
    Plot(PlotId),
    /// При удаче закрыть окно.
    Travel,
    /// Показать ответ в окошке разведки.
    Prospect,
}

#[derive(Resource, Default)]
pub struct Windows {
    pub open: Option<Kind>,
    pub business: business::State,
    pub cities: cities::State,
    pub exchange: exchange::State,
    pub reports: reports::State,
    pub managers: managers::State,
    pub news: (news::Tab, usize),
    pub event: event::State,
    pub rivalry: rivalry::State,
    pub prospect: prospect::State,
    /// Последний ответ экономики на команду окна или ошибка ввода.
    pub status: Option<di_core::finance::Reply>,
    waiting: Option<Waiting>,
}

impl Windows {
    fn toggle(&mut self, kind: Kind) {
        self.open = (self.open != Some(kind)).then_some(kind);
        self.status = None;
    }

    /// Открыть здание в окне «Бизнес».
    pub fn manage(&mut self, id: BuildingId) {
        self.open = Some(Kind::Business);
        self.status = None;
        self.business.show(id);
    }

    fn follow(&mut self, link: business::Link, send: &mut impl FnMut(Command)) {
        use business::Link;
        match link {
            Link::Map(city, plot) => {
                self.waiting = Some(Waiting::Plot(plot));
                send(Command::ViewCity(Some(city)));
            }
            Link::Report(id) => {
                self.open = Some(Kind::Reports);
                self.reports.act(reports::Deed::Tab(reports::Tab::Places));
                self.reports.act(reports::Deed::City(None));
                self.reports.act(reports::Deed::Place(id));
            }
            Link::OwnBank(id) => self.account(exchange::Tab::Own, accounts::Deed::Own(id)),
            Link::Mortgage(id) => self.account(exchange::Tab::Accounts, accounts::Deed::Pledge(id)),
        }
    }

    fn account(&mut self, tab: exchange::Tab, deed: accounts::Deed) {
        self.open = Some(Kind::Bank);
        self.exchange.tab = tab;
        self.exchange.bank.deal(deed);
    }

    /// Выполнить действие; команды экономике уходят в `send`.
    pub fn act(&mut self, action: Action, game: &Game, mut send: impl FnMut(Command)) {
        match action {
            Action::Toggle(kind) => self.toggle(kind),
            Action::Close => self.open = None,
            Action::Business(business::Deed::Go(link)) => {
                self.status = None;
                self.follow(link, &mut send);
            }
            Action::Business(deed) => {
                self.status = None;
                if let Some(command) = self.business.act(deed, game) {
                    self.waiting = Some(Waiting::Reply);
                    send(command);
                }
            }
            Action::City(deed) => {
                self.cities.act(deed);
                match deed {
                    cities::Deed::View(id) => {
                        self.waiting = Some(Waiting::View);
                        send(Command::ViewCity(Some(id)));
                    }
                    cities::Deed::Travel(id) => {
                        self.waiting = Some(Waiting::Travel);
                        send(Command::Travel(id));
                    }
                    _ => {}
                }
            }
            Action::Survey => {
                self.prospect.open = !self.prospect.open;
                self.prospect.reply = None;
            }
            Action::Prospect => {
                self.waiting = Some(Waiting::Prospect);
                send(Command::Prospect);
            }
            // эти два меняют не окна: их выполняет `clicks`
            Action::Person | Action::Pref(_) => {}
            Action::Report(deed) => self.reports.act(deed),
            Action::Manager(managers::Deed::Unit(at)) => {
                self.manage(at.building);
                self.business.slot = Some(at.slot);
            }
            Action::Manager(managers::Deed::Building(id)) => self.manage(id),
            Action::Manager(deed) => {
                self.status = None;
                if let Some(command) = self.managers.act(deed) {
                    self.waiting = Some(Waiting::Reply);
                    send(command);
                }
            }
            Action::News(tab, page) => self.news = (tab, page),
            Action::Event(deed) => {
                if let Some(command) = self.event.act(deed) {
                    send(command);
                }
            }
            Action::Rivalry(deed) => {
                if deed == rivalry::Deed::Bank {
                    self.open = Some(Kind::Bank);
                    self.exchange.tab = exchange::Tab::Accounts;
                }
                if let Some(command) = self.rivalry.act(deed) {
                    send(command);
                }
            }
            Action::Exchange(deed) => {
                self.status = None;
                if let exchange::Deed::Select(_) = deed {
                    // и из списка соперников в сводках
                    self.open = Some(Kind::Bank);
                    self.exchange.tab = exchange::Tab::Market;
                }
                if let Some(command) = self.exchange.act(deed, game) {
                    self.waiting = Some(Waiting::Reply);
                    send(command);
                }
            }
        }
    }

    /// Игрок ввёл значение в поле окна; `false` — оно не годится.
    fn typed(&mut self, typed: &Typed, mut send: impl FnMut(Command)) -> bool {
        match typed.field {
            Field::PlaceSearch => {
                self.business.query.clone_from(&typed.text);
                self.business.page = 0;
            }
            Field::CitySearch => {
                self.cities.query.clone_from(&typed.text);
                self.cities.page = 0;
            }
            // команду отправляет окошко компании
            Field::CompanyName => {}
            // команду отправляет панель здания; ответ виден и здесь
            Field::Tariff(..) => {
                if typed.done && self.open == Some(Kind::Business) {
                    self.waiting = Some(Waiting::Reply);
                }
            }
            field if typed.done => {
                let value = lines::number(&typed.text);
                if let Ok(Some(command)) = value.clone().map(|v| business::command(field, v)) {
                    self.waiting = Some(Waiting::Reply);
                    send(command);
                    return true;
                }
                let result = value.and_then(|v| self.exchange.enter(field, v));
                self.status = result.err().map(Err);
                return self.status.is_none();
            }
            _ => {}
        }
        true
    }
}

/// Город, в котором персонаж.
pub fn city_of_character(game: &Game, country: &Country) -> CityId {
    match game.location {
        Location::Street { city, .. } => city,
        Location::Inside { building, .. } => {
            let building = game.company().building(building);
            let city = building.and_then(|b| country.city_of(b.plot));
            city.unwrap_or(CityId(0))
        }
    }
}

pub struct WindowsPlugin;

impl Plugin for WindowsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Windows>()
            .add_plugins((
                atlas::AtlasPlugin,
                demo::DemoPlugin,
                event::EventPlugin,
                hour::HourPlugin,
                rivalry::RivalryPlugin,
            ))
            .add_systems(Startup, (spawn, prospect::spawn))
            .add_systems(
                PreUpdate,
                (
                    close_event.after(crate::chat::typing).before(lines::typing),
                    keys.after(lines::typing),
                )
                    .run_if(resource_exists::<Session>),
            )
            .add_systems(
                Update,
                (
                    reset.run_if(resource_added::<Lobby>),
                    // щелчок по «Купить» завершает ввод: сначала число, потом сделка
                    (typed.pipe(clicks), replies).chain(),
                    zoomed,
                    renew.run_if(resource_exists_and_changed::<Spoken>),
                    refresh,
                    prospect::refresh,
                    tools,
                )
                    .chain()
                    .in_set(WindowSystems)
                    .after(crate::map::MapSystems),
            );
    }
}

/// Системы окон: ввод и показ.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WindowSystems;

const TOP: f32 = crate::hud::HEIGHT + 12.0;
const LEFT: f32 = 122.0;
const WIDTH: f32 = 1144.0;
const HEIGHT: f32 = 636.0;
/// Шапка окна с рисунком раздела.
const BANNER: f32 = 60.0;
const RIGHT_WIDTH: [f32; 7] = [566.0, 344.0, 540.0, 350.0, 440.0, 400.0, 540.0];

#[derive(Component)]
struct Root;
#[derive(Component)]
struct TitleText;
#[derive(Component)]
struct Banner;
#[derive(Component)]
struct Status;
/// Столбец окна: 0 — левый, 1 — правый.
#[derive(Component)]
pub struct Column(usize);
#[derive(Component)]
struct Tools;

fn spawn(mut commands: Commands, assets: Res<AssetServer>) {
    let font = &assets.load("fonts/FiraSans-Bold.ttf");
    let column = |index: usize| {
        (
            Column(index),
            Scrolls,
            ScrollPosition::default(),
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(5),
                overflow: Overflow::scroll_y(),
                min_height: px(0),
                min_width: px(0),
                flex_grow: if index == 0 { 1. } else { 0. },
                flex_basis: px(0),
                flex_shrink: 0.,
                ..default()
            },
        )
    };
    commands
        .spawn((
            Root,
            card(),
            GlobalZIndex(18),
            Visibility::Hidden,
            Node {
                left: px(LEFT),
                top: px(TOP),
                width: px(WIDTH),
                height: px(HEIGHT),
                border: UiRect::all(px(1)),
                row_gap: px(10),
                overflow: Overflow::clip(),
                ..card_node()
            },
        ))
        .with_children(|p| {
            p.spawn((
                BorderColor::all(EDGE),
                Node {
                    height: px(BANNER),
                    margin: UiRect::new(px(-14), px(-14), px(-14), px(0)),
                    padding: UiRect::axes(px(18), px(0)),
                    border: UiRect::bottom(px(1)),
                    overflow: Overflow::clip(),
                    ..row()
                },
            ))
            .with_children(|r| {
                r.spawn((
                    Banner,
                    Node {
                        position_type: PositionType::Absolute,
                        right: px(0),
                        top: px(-90),
                        width: px(720),
                        ..default()
                    },
                ));
                r.spawn((TitleText, text(font, "", 25., Color::WHITE)));
                r.spawn((
                    Status,
                    text(font, "", 14., LIGHT),
                    TextLayout::justify(Justify::Right),
                    Node {
                        flex_grow: 1.,
                        flex_basis: px(0),
                        padding: UiRect::horizontal(px(14)),
                        ..default()
                    },
                ));
                r.spawn(Node::default()).with_children(|b| {
                    let close = Key("Закрыть  ×");
                    let said = Said(close.into());
                    button_with(b, font, close, CELL, Act(Action::Close), said);
                });
            });
            p.spawn(Node {
                column_gap: px(18),
                flex_grow: 1.,
                flex_basis: px(0),
                min_height: px(0),
                ..default()
            })
            .with_children(|body| {
                body.spawn(column(0));
                atlas::spawn(body);
                body.spawn(column(1));
            });
        });
    commands.spawn((
        Tools,
        Visibility::Hidden,
        GlobalZIndex(12),
        Node {
            position_type: PositionType::Absolute,
            left: px(14),
            top: px(TOP + 42.0),
            width: px(96),
            flex_direction: FlexDirection::Column,
            // с кнопкой ивента столбец кончается над слоями карты
            row_gap: px(4),
            ..default()
        },
    ));
}

/// Партия закрыта: следующая начнёт с окон по умолчанию.
fn reset(mut windows: ResMut<Windows>) {
    *windows = Windows::default();
}

/// Ивент закрывается раньше, чем Esc достанется полю ввода: поле под затемнением игрок не видит.
fn close_event(mut keys: ResMut<ButtonInput<KeyCode>>, mut windows: ResMut<Windows>) {
    if windows.rivalry.is_open() && keys.clear_just_pressed(KeyCode::Escape) {
        windows.rivalry.later();
    }
    if windows.event.is_open() && keys.clear_just_pressed(KeyCode::Escape) {
        windows.event.act(event::Deed::Close);
    }
}

/// F, G, B, R, H и N открывают окна. Esc закрывает верхнее — мини-игру, окно, персонажа, разведку — и
/// дальше не идёт.
fn keys(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut windows: ResMut<Windows>,
    mut work: ResMut<Work>,
    mut sheet: ResMut<SheetOpen>,
) {
    if keys.just_pressed(KeyCode::KeyF) {
        match work.here.filter(|_| windows.open != Some(Kind::Business)) {
            // у пульта — сразу этот отдел
            Some(at) => {
                windows.manage(at.building);
                windows.business.slot = Some(at.slot);
            }
            None => windows.toggle(Kind::Business),
        }
    }
    if keys.just_pressed(KeyCode::KeyG) {
        windows.toggle(Kind::Cities);
    }
    if keys.just_pressed(KeyCode::KeyB) {
        windows.toggle(Kind::Bank);
    }
    if keys.just_pressed(KeyCode::KeyR) {
        windows.toggle(Kind::Reports);
    }
    if keys.just_pressed(KeyCode::KeyH) {
        windows.toggle(Kind::Managers);
    }
    if keys.just_pressed(KeyCode::KeyN) {
        windows.toggle(Kind::News);
    }
    if work.game.is_some()
        && keys.clear_just_pressed(KeyCode::Escape)
        && let Some(game) = &mut work.game
    {
        game.give_up();
    }
    if windows.open.is_some() && keys.clear_just_pressed(KeyCode::Escape) {
        windows.open = None;
    }
    if sheet.0 && keys.clear_just_pressed(KeyCode::Escape) {
        sheet.0 = false;
    }
    if windows.prospect.open && keys.clear_just_pressed(KeyCode::Escape) {
        windows.prospect.open = false;
    }
}

/// Другой язык: окна, строка наверху, панель и вывески сверяются с партией и пишутся заново.
fn renew(
    mut current: ResMut<Current>,
    mut windows: ResMut<Windows>,
    mut panel: ResMut<crate::map::panel::Panel>,
    mut chat: ResMut<crate::chat::Chat>,
) {
    current.set_changed();
    windows.set_changed();
    chat.set_changed();
    // подпись выбранного вида хранится готовой
    panel.picker = None;
}

/// Настройки во время партии: те же пункты, что в меню, действуют сразу.
fn settings(prefs: &Preferences) -> Contents {
    let mut left = vec![Line::Heading(tr!("Настройки"))];
    for (pref, name) in prefs.rows() {
        left.push(Line::Button(name, Action::Pref(pref), Tone::Plain));
        if pref == Pref::Quality {
            left.push(Line::Note(tr!("{quality}. Тени и сглаживание меняются сразу, модели зданий — когда город откроется заново.", quality = prefs.quality.text().1)));
        }
    }
    let mut right = Vec::new();
    for (name, text) in HELP {
        right.push(Line::Heading(name.into()));
        right.push(Line::Text(text.into()));
    }
    Contents { left, right }
}

#[allow(clippy::too_many_arguments)]
fn clicks(
    In(entered): In<bool>,
    mut clicks: MessageReader<PointerClick>,
    targets: Query<&Act<Action>>,
    mut windows: ResMut<Windows>,
    current: Res<Current>,
    session: Option<Res<Session>>,
    mut sheet: ResMut<SheetOpen>,
    (mut prefs, mut vsync, mut state): (ResMut<Preferences>, ResMut<Vsync>, ResMut<SaveState>),
    mut window: Single<&mut Window, With<PrimaryWindow>>,
) {
    for click in clicks.read() {
        let (Ok(Act(action)), Some(snapshot), Some(session)) =
            (targets.get(click.entity), &current.0, &session)
        else {
            continue;
        };
        // с непонятным числом в поле сделка не уходит: игрок видит ошибку ввода
        if !entered
            && matches!(
                action,
                Action::Exchange(
                    exchange::Deed::Trade(_) | exchange::Deed::Account(accounts::Deed::Deal(_))
                )
            )
        {
            continue;
        }
        match *action {
            Action::Person => sheet.0 ^= true,
            Action::Pref(pref) => {
                prefs.turn(pref, 1);
                windows.status = prefs.save().err().map(|e| Err(e.into()));
                match pref {
                    Pref::Fullscreen | Pref::Resolution => prefs.show(&mut window),
                    Pref::Vsync => {
                        vsync.0 = prefs.vsync;
                        session.send(Command::Vsync(prefs.vsync));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        windows.act(action.clone(), &snapshot.game, |c| session.send(c));
        // итоги уже закрыты: партия сохранится без них
        if *action == Action::Rivalry(rivalry::Deed::Menu) {
            state.return_to_menu(session);
        }
    }
}

/// `false` — в поле осталось то, что не годится.
fn typed(
    mut messages: MessageReader<Typed>,
    mut windows: ResMut<Windows>,
    session: Option<Res<Session>>,
    mut cues: MessageWriter<Cue>,
) -> bool {
    let mut good = true;
    for message in messages.read() {
        good &= windows.typed(message, |c| {
            if let Some(session) = &session {
                session.send(c);
            }
        });
    }
    if !good {
        cues.write(Cue::Error);
    }
    good
}

/// Колесо над графиком акции.
fn zoomed(mut messages: MessageReader<Zoomed>, mut windows: ResMut<Windows>) {
    for message in messages.read() {
        windows.exchange.zoom(message.closer);
    }
}

fn replies(
    mut replies: MessageReader<ActionReply>,
    mut windows: ResMut<Windows>,
    mut map: ResMut<MapView>,
) {
    for reply in replies.read() {
        let Some(waiting) = windows.waiting.take() else {
            continue;
        };
        if waiting == Waiting::Prospect {
            // на ходу персонаж сообщает, где он: это ответ не на разведку
            if reply.0.as_ref().is_ok_and(|t| t.is(Key("На месте"))) {
                windows.waiting = Some(waiting);
            } else {
                windows.prospect.reply = Some(reply.0.clone());
            }
            continue;
        }
        if reply.0.is_ok() && waiting != Waiting::Reply {
            windows.open = None;
            match waiting {
                Waiting::View => map.open(),
                Waiting::Plot(plot) => map.show(plot),
                _ => {}
            }
        } else {
            windows.status = Some(reply.0.clone());
        }
    }
}

/// Что показывает столбец: при смене он листается к началу.
#[derive(Clone, Debug, Default, PartialEq)]
struct Place {
    kind: Kind,
    tab: exchange::Tab,
    page: usize,
    city: Option<CityId>,
    stock: Option<di_core::finance::Stock>,
    bank: Option<di_core::finance::Bank>,
    banks: (bank::Place, bank::Kind),
    report: (reports::Tab, Option<CityId>, usize),
    manager: Option<di_core::managers::Role>,
    place: Option<di_core::BuildingId>,
    product: Option<di_core::Product>,
    news: (news::Tab, usize),
    business: (Option<BuildingId>, Option<u8>, business::Tab),
    /// Страница предприятий и поставщиков.
    lists: (bool, usize, usize),
}

/// Листание страниц: с последней — снова на первую.
/// Название здания с номером: «Ферма №3».
fn numbered(kind: Building, id: BuildingId) -> String {
    tr!("{name} №{number}", name = kind.def().name, number = id.0)
}

/// «Подпись: значение»: во французском перед двоеточием пробел.
pub(crate) fn pair(what: impl Into<di_lang::Arg>, value: impl Into<di_lang::Arg>) -> String {
    tr!(
        "{what}: {value}##подпись и значение",
        what = what.into(),
        value = value.into()
    )
}

fn quoted(name: impl Into<di_lang::Arg>) -> String {
    tr!("«{name}»", name = name.into())
}

fn pager(page: usize, pages: usize, turn: impl Fn(usize) -> Action) -> Line {
    Line::Row(vec![
        (
            tr!("‹  Назад"),
            turn((page + pages - 1) % pages),
            Tone::Plain,
        ),
        (
            tr!("{page} / {pages}  ·  Дальше  ›", page = page + 1, pages),
            turn((page + 1) % pages),
            Tone::Plain,
        ),
    ])
}

type StatusText<'w, 's> = Single<
    'w,
    's,
    (&'static mut Text, &'static mut TextColor),
    (With<Status>, Without<TitleText>, Without<lines::Slot>),
>;

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn refresh(
    mut commands: Commands,
    (windows, prefs): (Res<Windows>, Res<Preferences>),
    current: Res<Current>,
    country: Option<Res<GameCountry>>,
    font: Option<Res<UiFont>>,
    mut root: Single<&mut Visibility, With<Root>>,
    mut title: Single<&mut Text, (With<TitleText>, Without<lines::Slot>)>,
    banner: Single<(Entity, Option<&Art>), With<Banner>>,
    mut gallery: ResMut<Gallery>,
    status: StatusText,
    mut columns: Query<(Entity, &Column, &mut Node, &mut ScrollPosition)>,
    mut live: Live<Action>,
    mut shown: Local<[Shown<Action>; 2]>,
    mut last: Local<Option<[Place; 2]>>,
) {
    let open = windows.open.zip(current.0.as_ref()).zip(country);
    let (Some(((kind, snapshot), country)), Some(font)) = (open, font) else {
        root.set_if_neq(Visibility::Hidden);
        if last.take().is_some() {
            gallery.clear();
        }
        return;
    };
    // пока ничего не менялось, содержимое то же
    let fresh =
        last.is_none() || current.is_changed() || windows.is_changed() || prefs.is_changed();
    if !fresh && !live.due() {
        return;
    }
    root.set_if_neq(Visibility::Inherited);
    let game = &snapshot.game;
    let (name, contents) = match kind {
        Kind::Business => (
            tr!(
                "Бизнес · {company} · {cash}",
                company = &game.company().name,
                cash = money(game.company().cash)
            ),
            business::contents(&country.0, game, &windows.business),
        ),
        Kind::Cities => (
            tr!("Города страны · {count}", count = country.0.cities.len()),
            cities::contents(&country.0, game, &windows.cities),
        ),
        Kind::Bank => (
            tr!(
                "Банк · у вас {cash}",
                cash = di_core::format::money(game.company().cash)
            ),
            exchange::contents(&country.0, game, &windows.exchange),
        ),
        Kind::Reports => (
            tr!("Сводки · {company}", company = &game.company().name),
            reports::contents(&country.0, game, &windows.reports),
        ),
        Kind::Managers => (
            tr!(
                "Менеджеры · у вас {cash}",
                cash = di_core::format::money(game.company().cash)
            ),
            managers::contents(&country.0, game, &windows.managers),
        ),
        Kind::News => (
            tr!("Новости"),
            news::contents(&country.0, game, windows.news),
        ),
        Kind::Settings => (tr!("Настройки и подсказки"), settings(&prefs)),
    };
    title.set_if_neq(Text(name));
    let art = Art {
        name: match (kind, windows.exchange.tab) {
            (Kind::Business, _) if windows.business.estate => "property",
            (Kind::Business, _) => "business",
            (Kind::Cities, _) => "city",
            (Kind::Bank, exchange::Tab::Market | exchange::Tab::Portfolio) => "stocks",
            (Kind::Bank, exchange::Tab::Company) => "company",
            (Kind::Bank, _) => "bank",
            (Kind::Reports, _) => "report",
            (Kind::News, _) => "news",
            (Kind::Managers | Kind::Settings, _) => "company",
        },
        small: false,
    };
    let (banner, painted) = banner.into_inner();
    if painted != Some(&art) {
        commands.entity(banner).insert(art);
    }
    let (mut line, mut color) = status.into_inner();
    let (words, tint) = match &windows.status {
        Some(Ok(t)) => (t.to_string(), lines::GREEN),
        Some(Err(t)) => (tr!("Не вышло: {reason}", reason = t), lines::PINK),
        None => (String::new(), LIGHT),
    };
    line.set_if_neq(Text(words));
    color.set_if_neq(TextColor(tint));
    // другое окно, страница, вкладка или выбор — столбец с начала
    let (cities, exchange) = (&windows.cities, &windows.exchange);
    let reports = &windows.reports;
    let business = &windows.business;
    let places = [
        Place {
            kind,
            tab: exchange.tab,
            banks: (exchange.bank.place, exchange.bank.kind),
            page: cities.page,
            report: (reports.tab, reports.city, reports.page),
            news: windows.news,
            business: (business.building, None, business::Tab::Main),
            lists: (business.estate, business.page, 0),
            ..default()
        },
        Place {
            kind,
            tab: exchange.tab,
            city: cities.selected,
            stock: exchange.stock,
            bank: exchange.bank.viewed,
            report: (reports.tab, None, 0),
            manager: Some(windows.managers.role),
            place: reports.place,
            product: reports.product,
            business: (business.building, business.slot, business.tab),
            lists: (false, 0, business.offers),
            ..default()
        },
    ];
    let mut parts = [Some(contents.left), Some(contents.right)];
    for (entity, column, mut node, mut position) in &mut columns {
        let width = px(RIGHT_WIDTH[kind as usize]);
        if column.0 == 1 && node.width != width {
            node.width = width;
            node.flex_basis = width;
        }
        if last
            .as_ref()
            .is_none_or(|l| l[column.0] != places[column.0])
        {
            position.0 = Vec2::ZERO;
        }
        if let Some(lines) = parts[column.0].take() {
            lines::draw(
                &mut commands,
                entity,
                &font.0,
                lines,
                &mut shown[column.0],
                &mut live,
            );
        }
    }
    *last = Some(places);
}

/// Надпись кнопки, которая ждёт ответа: сколько дней осталось.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum DaysLeft {
    Event,
    Bid,
}

/// Кнопки окон слева: в партии видны всегда, кнопка открытого окна золотая.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn tools(
    mut commands: Commands,
    (windows, sheet): (Res<Windows>, Res<SheetOpen>),
    session: Option<Res<Session>>,
    font: Option<Res<UiFont>>,
    bar: Single<(Entity, &mut Visibility), With<Tools>>,
    current: Res<Current>,
    mut drawn: Local<Option<(Option<Kind>, Option<u32>, bool, Color, bool, di_lang::Lang)>>,
    mut days: Query<(&mut Text, &DaysLeft)>,
) {
    let (bar, mut visibility) = bar.into_inner();
    visibility.set_if_neq(if session.is_some() {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
    let Some(font) = font else { return };
    let waiting = current.0.as_ref().and_then(|s| event::waiting(&s.game));
    let label = waiting.map(|w| {
        let name = if w.count == 1 {
            tr!("Ивент")
        } else {
            tr!("Ивенты")
        };
        format!("{name}\n{}", event::days(w.left))
    });
    let bid = current.0.as_ref().and_then(|s| rivalry::waiting(&s.game));
    let bid = bid.map(|left| format!("{}\n{}", tr!("Скупка"), event::days(left)));
    // без академии кнопка серая, но нажимается: окошко объясняет, что построить
    let known = current.0.as_ref();
    let survey = if windows.prospect.open {
        Tone::Chosen.color()
    } else if known.is_some_and(|s| s.game.company().prospecting_open().is_ok()) {
        CELL
    } else {
        OFF
    };
    let lang = di_lang::current();
    let now = Some((
        windows.open,
        waiting.map(|w| w.id),
        bid.is_some(),
        survey,
        sheet.0,
        lang,
    ));
    if *drawn == now {
        // новый день меняет только надпись: пересозданная кнопка теряла бы начатый щелчок
        for (mut text, what) in &mut days {
            let label = match what {
                DaysLeft::Event => &label,
                DaysLeft::Bid => &bid,
            };
            if let Some(label) = label {
                text.set_if_neq(Text(label.clone()));
            }
        }
        return;
    }
    *drawn = now;
    commands.entity(bar).despawn_children();
    commands.entity(bar).with_children(|p| {
        let window = |kind, label: String, sticker| {
            let color = Tone::chosen(windows.open == Some(kind)).color();
            (label.to_owned(), sticker, color, Action::Toggle(kind))
        };
        let mut list = vec![
            window(Kind::Business, tr!("Бизнес\nF"), Sticker::Factory),
            window(Kind::Cities, tr!("Города\nG"), Sticker::City),
            window(Kind::Bank, tr!("Банк\nB"), Sticker::Bank),
            window(Kind::Reports, tr!("Сводки\nR"), Sticker::Money),
            window(Kind::Managers, tr!("Менеджеры\nH"), Sticker::Chart),
            window(Kind::News, tr!("Новости\nN"), Sticker::Bond),
            (
                tr!("Разведка\nнедр"),
                Sticker::Pickaxe,
                survey,
                Action::Survey,
            ),
            (
                tr!("Персонаж\nC"),
                Sticker::Office,
                Tone::chosen(sheet.0).color(),
                Action::Person,
            ),
            window(
                Kind::Settings,
                tr!("Настройки\nи помощь"),
                Sticker::Briefcase,
            ),
        ];
        // отложенный ивент ждёт ответа
        if let (Some(w), Some(label)) = (waiting, label) {
            let show = Action::Event(event::Deed::Show(w.id));
            list.push((label, Sticker::Briefcase, Tone::Danger.color(), show));
        }
        if let Some(label) = bid {
            let show = Action::Rivalry(rivalry::Deed::Show);
            list.push((label, Sticker::Chart, Tone::Danger.color(), show));
        }
        for (label, sticker, color, action) in list {
            p.spawn(Node {
                flex_direction: FlexDirection::Column,
                ..default()
            })
            .with_children(|b| {
                let days = match action {
                    Action::Event(_) => Some(DaysLeft::Event),
                    Action::Rivalry(_) => Some(DaysLeft::Bid),
                    _ => None,
                };
                if let Some(days) = days {
                    button_with(b, &font.0, &label, color, Act(action), days);
                } else {
                    button(b, &font.0, &label, color, Act(action));
                }
                // наклеен на угол кнопки
                b.spawn((
                    sticker,
                    UiTransform::from_rotation(Rot2::degrees(-10.)),
                    Node {
                        position_type: PositionType::Absolute,
                        left: px(-13),
                        top: px(-6),
                        width: px(26),
                        height: px(26),
                        ..default()
                    },
                ));
            });
        }
    });
}
