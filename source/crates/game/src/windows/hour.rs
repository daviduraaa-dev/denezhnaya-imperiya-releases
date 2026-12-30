//! `--demo-hour [минут]`: долгая игра без человека, по умолчанию час. Прогон сам нажимает случайные
//! видимые кнопки, места города и клавиши, печатает в полях, крутит колесо и переезжает, а время
//! идёт на ×8. Падение любой системы завершает программу с ошибкой. Раз в минуту в `--out файл`
//! пишется строка: день, деньги, кадры и самый долгий кадр. Каждый кадр дольше 33 мс записан
//! вместе с последним действием.
//! Русские строки здесь для журнала разработчика, без перевода.

use bevy::{
    input::{
        ButtonState,
        keyboard::{Key, KeyboardInput, NativeKey},
        mouse::{MouseButtonInput, MouseScrollUnit, MouseWheel},
    },
    prelude::*,
    ui::UiGlobalTransform,
    window::{CursorMoved, PrimaryWindow, WindowEvent},
};
use di_core::{CityId, Command, clock::Speed, format::money, random::Random, templates::TEMPLATES};

use crate::city::{
    GameCountry, arg,
    simulation::{Current, Session},
};
use crate::map::demo::{free_plot, report};
use crate::widgets::Pressable;

/// Секунд между действиями.
const PAUSE: f32 = 0.3;
/// Эти кнопки закрывают партию, открывают её для сети или меняют окно на экране.
const FORBIDDEN: [&str; 6] = [
    "В меню",
    "Друзья",
    "Выйти",
    "Во весь экран",
    "Оконный режим",
    "Окно  ",
];
const KEYS: [KeyCode; 21] = [
    KeyCode::KeyW,
    KeyCode::KeyA,
    KeyCode::KeyS,
    KeyCode::KeyD,
    KeyCode::KeyW,
    KeyCode::KeyM,
    KeyCode::KeyF,
    KeyCode::KeyG,
    KeyCode::KeyB,
    KeyCode::KeyR,
    KeyCode::KeyN,
    KeyCode::KeyH,
    KeyCode::KeyC,
    KeyCode::KeyE,
    KeyCode::KeyL,
    KeyCode::KeyX,
    KeyCode::Space,
    KeyCode::Enter,
    KeyCode::Escape,
    KeyCode::Escape,
    KeyCode::ArrowRight,
];

pub struct HourPlugin;

impl Plugin for HourPlugin {
    fn build(&self, app: &mut App) {
        if std::env::args().any(|a| a == "--demo-hour") {
            app.add_systems(First, run.run_if(resource_exists::<Session>));
        }
    }
}

struct Play {
    random: Random,
    /// Сколько прошло и сколько длится прогон, с.
    since: f32,
    length: f32,
    /// Когда следующее действие и какая сейчас минута.
    next: f32,
    minute: u32,
    /// Нажатая кнопка мыши и клавиша: отпустить перед следующим действием.
    held: Option<KeyboardInput>,
    pressed: bool,
    actions: u32,
    /// Что прогон сделал последним.
    did: String,
    frames: u32,
    longest: f32,
    long: u32,
}

impl Default for Play {
    fn default() -> Self {
        let minutes: f32 = arg("--demo-hour")
            .and_then(|m| m.parse().ok())
            .unwrap_or(60.0);
        Self {
            random: Random::new(7),
            since: 0.0,
            length: minutes * 60.0,
            next: 5.0,
            minute: 0,
            held: None,
            pressed: false,
            actions: 0,
            did: String::new(),
            frames: 0,
            longest: 0.0,
            long: 0,
        }
    }
}

type Buttons<'w, 's> = Query<
    'w,
    's,
    (
        &'static UiGlobalTransform,
        &'static InheritedVisibility,
        &'static Children,
    ),
    With<Pressable>,
>;

#[allow(clippy::too_many_arguments)]
fn run(
    mut commands: Commands,
    mut play: Local<Play>,
    time: Res<Time<Real>>,
    (current, session, country): (Res<Current>, Res<Session>, Option<Res<GameCountry>>),
    window: Single<(Entity, &Window), With<PrimaryWindow>>,
    (buttons, texts): (Buttons, Query<&Text>),
    mut events: MessageWriter<WindowEvent>,
    mut clicks: MessageWriter<MouseButtonInput>,
    mut typed: MessageWriter<KeyboardInput>,
    mut wheel: MessageWriter<MouseWheel>,
) {
    let (Some(snapshot), Some(country)) = (&current.0, country) else {
        return;
    };
    let (window, view) = *window;
    let play = &mut *play;
    let frame = time.delta_secs();
    play.since += frame;
    play.frames += 1;
    if play.since > 5.0 {
        play.longest = play.longest.max(frame);
        if frame > 0.033 {
            play.long += 1;
            report(&format!(
                "  {:.1} с: кадр {:.0} мс, перед ним: {}",
                play.since,
                frame * 1000.0,
                play.did
            ));
        }
    }
    let minute = (play.since / 60.0) as u32;
    if minute > play.minute {
        play.minute = minute;
        let game = &snapshot.game;
        let company = game.company();
        report(&format!(
            "минута {minute}: день {}, {}, зданий {}, действий {}, кадров/с {}, самый долгий {:.0} мс, дольше 33 мс {}",
            game.world.cities.day,
            money(company.cash),
            company.buildings.len(),
            play.actions,
            play.frames / 60,
            play.longest * 1000.0,
            play.long,
        ));
        (play.frames, play.longest, play.long) = (0, 0.0, 0);
        if minute.is_multiple_of(3) {
            let city = play.random.integer(0, country.0.cities.len() as i32 - 1);
            session.send(Command::Travel(CityId(city as u16)));
            play.did = format!("переезд, {:.1} с", play.since);
        }
        // дело, которым управляют кнопки: без него половина окон пуста
        let city = CityId(play.random.integer(0, 3) as u16);
        if company.buildings.len() < 12
            && let Some(plot) = free_plot(&country.0, game, city)
        {
            session.send(Command::BuildTemplate {
                plot,
                key: play.random.pick(TEMPLATES).key.into(),
                style: 0,
            });
        }
        // случайная кнопка могла поставить паузу
        session.send(Command::Speed(Speed::Octuple));
    }
    if play.since > play.length {
        report("прогон закончен без падений");
        commands.write_message(AppExit::Success);
        return;
    }
    if play.since < play.next {
        return;
    }
    let mut mouse = |events: &mut MessageWriter<WindowEvent>, state| {
        let input = MouseButtonInput {
            button: MouseButton::Left,
            state,
            window,
        };
        clicks.write(input);
        events.write(WindowEvent::MouseButtonInput(input));
    };
    if play.pressed {
        play.pressed = false;
        mouse(&mut events, ButtonState::Released);
        play.next = play.since + PAUSE;
        return;
    }
    if let Some(key) = play.held.take() {
        typed.write(KeyboardInput {
            state: ButtonState::Released,
            text: None,
            ..key
        });
    }
    play.actions += 1;
    play.next = play.since + PAUSE;
    let size = view.size();
    let random = &mut play.random;
    let (x, y) = (random.number() as f32, random.number() as f32);
    let dice = random.number();
    // верхняя строка меняет только скорость: ей хватит редких нажатий
    let top = if random.number() < 0.1 {
        0.0
    } else {
        crate::hud::HEIGHT
    };
    if dice < 0.75 {
        // видимые кнопки, а каждый восьмой раз — любое место экрана
        let mut places: Vec<(Vec2, String)> = Vec::new();
        for (at, seen, children) in &buttons {
            let names = texts.iter_many(children).flatten();
            let name: String = names.map(|t| t.0.replace('\n', " ")).collect();
            let forbidden = FORBIDDEN.iter().any(|f| name.contains(f));
            let at = at.translation / view.scale_factor();
            if seen.get() && !forbidden && Rect::new(0.0, top, size.x, size.y).contains(at) {
                places.push((at, name));
            }
        }
        let (at, name) = if places.is_empty() || dice < 0.1 {
            // верхняя строка — только через разрешённые кнопки
            (Vec2::new(x, 0.1 + 0.9 * y) * size, "место".into())
        } else {
            random.pick(&places).clone()
        };
        play.did = format!("щелчок «{name}», {:.1} с", play.since);
        events.write(WindowEvent::CursorMoved(CursorMoved {
            window,
            position: at,
            delta: None,
        }));
        mouse(&mut events, ButtonState::Pressed);
        play.pressed = true;
        play.next = play.since + 0.08;
    } else if dice < 0.95 {
        let digit = dice < 0.8;
        let input = KeyboardInput {
            key_code: if digit {
                KeyCode::Digit5
            } else {
                *random.pick(&KEYS)
            },
            logical_key: Key::Unidentified(NativeKey::Unidentified),
            state: ButtonState::Pressed,
            text: digit.then(|| "5".into()),
            repeat: false,
            window,
        };
        typed.write(input.clone());
        play.did = format!("клавиша {:?}, {:.1} с", input.key_code, play.since);
        play.held = Some(input);
        // клавиши ходьбы держат подольше
        play.next = play.since + PAUSE + 1.5 * x;
    } else {
        play.did = format!("колесо, {:.1} с", play.since);
        wheel.write(MouseWheel {
            unit: MouseScrollUnit::Line,
            x: 0.0,
            y: if x < 0.5 { -2.0 } else { 2.0 },
            window,
            phase: bevy::input::touch::TouchPhase::Moved,
        });
    }
}
