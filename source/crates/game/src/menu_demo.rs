//! `--demo-menu`: проверка меню без человека. Главное меню → «Новая игра» →
//! «Свои настройки» (6 сильных ботов, капитал $2 500 000) → партия на ×8, пока боты строятся
//! первый месяц → улица → «В меню» (сохранение и возврат) → меню с «Продолжить» →
//! «Загрузить игру», обе страницы, если партий много → «Настройки», музыка громче → «Как играть». Снимки — в `--shots папка`.
//! Партии пишутся во временную папку, если не задан `--saves`.
use crate::{
    city::{
        GameCountry, PlayerBuildings,
        simulation::{Current, SaveState, Session},
        stream::CityStage,
    },
    map::demo::shot,
};
use bevy::prelude::*;
use di_game::lobby::Lobby;

pub struct MenuDemoPlugin;

impl Plugin for MenuDemoPlugin {
    fn build(&self, app: &mut App) {
        if std::env::args().any(|a| a == "--demo-menu") {
            app.init_resource::<Demo>()
                .add_systems(PreUpdate, step.after(bevy::input::InputSystems));
        }
    }
}

#[derive(Default, Debug, PartialEq, Eq, Clone, Copy)]
enum Step {
    #[default]
    Menu,
    PressNew,
    Setup,
    Custom,
    Changed,
    Slot,
    Game,
    Street,
    Back,
    Load,
    Loaded,
    More,
    LastShot,
    Settings,
    Louder,
    Help,
    Helped,
    Done,
}

#[derive(Resource, Default)]
struct Demo {
    step: Step,
    /// Когда начался шаг, с.
    since: f32,
    /// Отпустить клавишу в следующем кадре.
    release: Option<KeyCode>,
    /// Клавиши, которые нажать по одной.
    queue: Vec<KeyCode>,
    /// Скорость ×8 уже включена.
    fast: bool,
}

/// Через сколько секунд после условия снимать: картинки и город успевают появиться.
const SETTLE: f32 = 2.0;
const GIVE_UP: f32 = 120.0;
/// Сколько дней партия идёт до снимка: боты успевают построиться.
const DAYS: u32 = 30;

#[allow(clippy::too_many_arguments)]
fn step(
    mut commands: Commands,
    mut demo: ResMut<Demo>,
    time: Res<Time<Real>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    lobby: Option<Res<Lobby>>,
    country: Option<Res<GameCountry>>,
    stage: Res<State<CityStage>>,
    current: Res<Current>,
    session: Option<Res<Session>>,
    mut state: ResMut<SaveState>,
    mut exit: MessageWriter<AppExit>,
    shown: Res<PlayerBuildings>,
) {
    let now = time.elapsed_secs();
    if let Some(key) = demo.release.take() {
        keys.release(key);
    }
    // очередь клавиш: по одной, меню успевает перерисоваться
    if !demo.queue.is_empty() {
        if now - demo.since > 0.3 && lobby.as_ref().is_none_or(|l| !l.is_dirty()) {
            let key = demo.queue.remove(0);
            keys.press(key);
            demo.release = Some(key);
            demo.since = now;
        }
        return;
    }
    let waited = now - demo.since;
    if waited > GIVE_UP && demo.step != Step::Done {
        error!("--demo-menu: шаг {:?} не закончился", demo.step);
        exit.write(AppExit::error());
        return;
    }
    let menu_ready = lobby
        .as_ref()
        .is_some_and(|l| !l.needs_catalog() && country.is_some());
    let next = |demo: &mut Demo, step: Step| {
        demo.step = step;
        demo.since = now;
    };
    match demo.step {
        Step::Menu if menu_ready && waited > SETTLE => {
            shot(&mut commands, "1-menu", false);
            next(&mut demo, Step::PressNew);
        }
        // снимок берёт кадр целиком: нажимать — уже после него
        Step::PressNew if waited > 0.5 => {
            // в пустой папке первая кнопка — «Новая игра», иначе перед ней «Продолжить»
            demo.queue = vec![KeyCode::Enter];
            if lobby.is_some_and(|l| l.has_games()) {
                demo.queue.insert(0, KeyCode::ArrowDown);
            }
            next(&mut demo, Step::Setup);
        }
        Step::Setup if waited > SETTLE => {
            shot(&mut commands, "2-setup", false);
            demo.queue = vec![KeyCode::ArrowDown, KeyCode::Enter];
            next(&mut demo, Step::Custom);
        }
        Step::Custom if waited > SETTLE => {
            shot(&mut commands, "3-custom", false);
            use KeyCode::{ArrowDown, ArrowRight};
            // сильных 4 → 6, капитал $500 000 → $2 500 000
            demo.queue = vec![ArrowRight, ArrowRight, ArrowDown, ArrowRight, ArrowRight];
            next(&mut demo, Step::Changed);
        }
        Step::Changed if waited > SETTLE => {
            shot(&mut commands, "4-custom-changed", false);
            // к «Начать»: капитал ботов, хорошие и плохие события, «Начать»
            demo.queue = vec![KeyCode::ArrowDown; 4];
            demo.queue.push(KeyCode::Enter);
            next(&mut demo, Step::Slot);
        }
        Step::Slot if lobby.is_none() => {
            info!("--demo-menu: партия началась, меню закрыто");
            next(&mut demo, Step::Game);
        }
        Step::Game if !demo.fast && current.0.is_some() => {
            if let Some(session) = &session {
                session.send(di_core::Command::Speed(di_core::clock::Speed::Octuple));
                demo.fast = true;
            }
        }
        Step::Game
            if *stage.get() == CityStage::Ready
                && current
                    .0
                    .as_ref()
                    .is_some_and(|s| s.game.world.cities.day >= DAYS) =>
        {
            let w = &current.0.as_ref().unwrap().game.world;
            let bots: Vec<_> = w
                .bots
                .iter()
                .map(|b| {
                    let c = &w.companies[b.company.index()];
                    let n = c.buildings.len();
                    format!(
                        "{} ({}, {}) {n}",
                        c.name,
                        b.strength.name(),
                        b.tactic.name()
                    )
                })
                .collect();
            let total: usize = w
                .companies
                .iter()
                .map(|c| c.buildings.iter().filter(|b| !b.stored).count())
                .sum();
            info!(
                "--demo-menu: день {}, в отрисовке зданий {} из {total}, настройки {:?}; боты и их здания: {}",
                w.cities.day,
                shown.0.len(),
                w.setup,
                bots.join("; ")
            );
            shot(&mut commands, "5-game", false);
            // партия открылась картой: M — на улицу, к зданиям
            demo.queue = vec![KeyCode::KeyM];
            next(&mut demo, Step::Street);
        }
        Step::Street if waited > 2.0 * SETTLE => {
            shot(&mut commands, "6-street", false);
            if let Some(session) = &session {
                state.return_to_menu(session);
            }
            next(&mut demo, Step::Back);
        }
        Step::Back if menu_ready && waited > SETTLE => {
            info!("--demo-menu: партия сохранена, снова меню");
            shot(&mut commands, "7-menu-again", false);
            next(&mut demo, Step::Load);
        }
        Step::Load if waited > 0.5 => {
            // «Продолжить», «Новая игра», «Загрузить игру»
            demo.queue = vec![KeyCode::ArrowDown, KeyCode::ArrowDown, KeyCode::Enter];
            next(&mut demo, Step::Loaded);
        }
        Step::Loaded if waited > SETTLE => {
            shot(&mut commands, "8-load", false);
            next(&mut demo, Step::More);
        }
        Step::More if waited > 0.5 => {
            // предпоследняя кнопка: следующая страница, а если партия одна — она сама
            demo.queue = vec![KeyCode::ArrowUp, KeyCode::ArrowUp];
            if lobby.is_some_and(|l| l.has_more()) {
                demo.queue.push(KeyCode::Enter);
            }
            next(&mut demo, Step::LastShot);
        }
        Step::LastShot if waited > SETTLE => {
            shot(&mut commands, "9-load-more", false);
            next(&mut demo, Step::Settings);
        }
        Step::Settings if waited > 0.5 => {
            use KeyCode::{ArrowDown, ArrowRight, ArrowUp, Enter, Escape};
            // «Настройки» — пятая; снизу вверх: «Отмена», «Применить», «Чувствительность», «Звуки», «Музыка»
            demo.queue = vec![Escape, ArrowDown, ArrowDown, ArrowDown, ArrowDown, Enter];
            demo.queue
                .extend([ArrowUp, ArrowUp, ArrowUp, ArrowUp, ArrowUp, ArrowRight]);
            next(&mut demo, Step::Louder);
        }
        Step::Louder if waited > SETTLE => {
            shot(&mut commands, "10-settings", false);
            next(&mut demo, Step::Help);
        }
        Step::Help if waited > 0.5 => {
            demo.queue = vec![KeyCode::ArrowDown; 5];
            demo.queue.insert(0, KeyCode::Escape);
            demo.queue.push(KeyCode::Enter);
            next(&mut demo, Step::Helped);
        }
        Step::Helped if waited > SETTLE => {
            shot(&mut commands, "11-help", true);
            next(&mut demo, Step::Done);
        }
        _ => {}
    }
}
