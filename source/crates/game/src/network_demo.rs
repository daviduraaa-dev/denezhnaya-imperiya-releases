//! `--demo-net-host` и `--demo-net-join`: проверка игры по сети двумя запущенными играми без человека,
//! только на 127.0.0.1. Обеим даётся одна папка `--net-folder` (в ней хозяин оставляет код входа) и
//! разные `--saves` и `--shots`.
//!
//! Алиса через меню называет компанию, выбирает значок и открывает новую партию, Боб находит её в списке и входит по коду.
//! Логотип Боба — картинка из `--logo-file`, если она задана. Оба строят,
//! нанимают управляющего делами и видят дома друг друга. Алиса меняет название и логотип, ускоряет время и сворачивает окно, переписывается с Бобом, ставит
//! паузу; у Боба клавиша паузы не действует. Алиса смотрит соседний город и возвращается: имя над Бобом на месте. Потом они встречаются на улице; Боб выходит в меню и возвращается в свою компанию;
//! Алиса сохраняет партию, выходит и открывает её снова — компании обоих на месте.
//! С ключом `--net-wait` оба после входа Боба только держат партию открытой: у гостя так проверяется
//! другой прогон, например `--demo-net-join --net-wait --demo-business`.

use std::path::PathBuf;

use bevy::{
    input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
    },
    prelude::*,
    window::PrimaryWindow,
};
use di_core::{
    Building, CityId, Command, CompanyId, Game, PlotId, clock::Speed, command::Location,
    logo::Logo, managers::Role,
};
use di_game::lobby::Lobby;

use crate::{
    city::{
        GameCountry, arg,
        simulation::{Current, SaveState, Session},
        stream::{ActiveCity, CityStage},
    },
    map::{
        MapView,
        demo::{free_plot, report, shot},
    },
    network::{Card, Friend, Tag},
    person::{Script, Walker},
};

pub struct NetworkDemoPlugin;

impl Plugin for NetworkDemoPlugin {
    fn build(&self, app: &mut App) {
        let role = std::env::args().find_map(|a| match a.as_str() {
            "--demo-net-host" => Some(true),
            "--demo-net-join" => Some(false),
            _ => None,
        });
        if let Some(host) = role {
            app.insert_resource(Demo {
                host,
                step: 0,
                since: 0.0,
                wait: std::env::args().any(|a| a == "--net-wait"),
                queue: Vec::new(),
                release: None,
                plot: None,
                mark: 0.0,
            })
            .add_systems(PreUpdate, run.before(bevy::input::InputSystems));
        }
    }
}

enum Press {
    Key(KeyCode),
    Char(char),
}

#[derive(Resource)]
struct Demo {
    host: bool,
    step: usize,
    since: f32,
    /// После входа ничего не делать.
    wait: bool,
    queue: Vec<Press>,
    release: Option<KeyCode>,
    plot: Option<PlotId>,
    /// Момент, который запомнил шаг, с.
    mark: f32,
}

impl Demo {
    fn keys(&mut self, keys: &[KeyCode]) {
        self.queue.extend(keys.iter().map(|&k| Press::Key(k)));
    }

    fn text(&mut self, text: &str) {
        self.queue.extend(text.chars().map(Press::Char));
    }
}

fn file(name: &str) -> PathBuf {
    PathBuf::from(arg("--net-folder").expect("нужен ключ --net-folder папка")).join(name)
}

/// Дома компании, которые видны в этом снимке.
fn houses(game: &Game, id: CompanyId) -> Vec<PlotId> {
    let company = &game.world.companies[id.index()];
    company.buildings.iter().map(|b| b.plot).collect()
}

/// У обоих игроков есть управляющий делами.
fn managed(game: &Game) -> bool {
    let mut players = game.seats.iter().map(|s| s.player).chain([game.player]);
    players.all(|p| {
        let company = &game.world.companies[p.index()];
        company.managers.get(Role::Affairs).is_some()
    })
}

/// Алиса и её новый значок после переименования.
const RENAMED: &str = "Рога и копыта";
const REDRAWN: Logo = Logo::Ready { icon: 6, color: 2 };
const BOB: &str = "Bob & Fils";

/// Чем одна игра видит компанию другой.
fn seen(session: Option<&Session>, game: &Game, id: CompanyId) -> (String, Option<Logo>) {
    let name = game.world.companies[id.index()].name.to_string();
    (name, session.and_then(|s| s.logos().chosen(id)))
}

const GIVE_UP: f32 = 90.0;

#[allow(clippy::too_many_arguments)]
fn run(
    mut commands: Commands,
    mut demo: ResMut<Demo>,
    time: Res<Time<Real>>,
    mut typed: MessageWriter<KeyboardInput>,
    mut window: Single<(Entity, &mut Window), With<PrimaryWindow>>,
    lobby: Option<Res<Lobby>>,
    session: Option<Res<Session>>,
    (country, current, stage): (
        Option<Res<GameCountry>>,
        Res<Current>,
        Res<State<CityStage>>,
    ),
    active: Option<Res<ActiveCity>>,
    (mut state, mut card, mut map, mut walker): (
        ResMut<SaveState>,
        ResMut<Card>,
        ResMut<MapView>,
        ResMut<Walker>,
    ),
    friends: Query<(&Friend, &Transform)>,
    tags: Query<(), With<Tag>>,
    mut exit: MessageWriter<AppExit>,
) {
    use KeyCode::{ArrowDown, ArrowRight, Enter};
    let now = time.elapsed_secs();
    let demo = &mut *demo;
    let mut event = |code, text: Option<char>, state| {
        let text = text.map(|c| c.to_string());
        typed.write(KeyboardInput {
            key_code: code,
            logical_key: text.as_ref().map_or(
                Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
                |t| Key::Character(t.into()),
            ),
            state,
            text: text.map(Into::into),
            repeat: false,
            window: window.0,
        });
    };
    if let Some(key) = demo.release.take() {
        event(key, None, ButtonState::Released);
    }
    if !demo.queue.is_empty() {
        if now - demo.since > 0.12 && lobby.as_ref().is_none_or(|l| !l.is_dirty()) {
            demo.since = now;
            match demo.queue.remove(0) {
                Press::Key(key) => {
                    event(key, None, ButtonState::Pressed);
                    demo.release = Some(key);
                }
                Press::Char(c) => event(KeyCode::F24, Some(c), ButtonState::Pressed),
            }
        }
        return;
    }
    if demo.wait && demo.step == 3 {
        return;
    }
    let waited = now - demo.since;
    let who = if demo.host {
        "хозяин"
    } else {
        "друг"
    };
    if waited > GIVE_UP {
        report(&format!(
            "ОШИБКА: {who}, шаг {} не закончился; {}",
            demo.step, state.info
        ));
        shot(&mut commands, "fail", true);
        demo.since = f32::MAX;
        return;
    }
    let menu = lobby.is_some_and(|l| !l.needs_catalog() && !l.is_dirty()) && country.is_some();
    let game = current.0.as_ref().map(|s| s.game.clone());
    let city = (*stage.get() == CityStage::Ready)
        .then_some(active)
        .flatten();
    let other = game.as_ref().and_then(|g| Some(g.seats.first()?.player));
    let home = game.as_ref().and_then(|g| match g.location {
        Location::Street { city, .. } => Some(city),
        Location::Inside { .. } => None,
    });
    let next = |demo: &mut Demo, text: String| {
        report(&format!("{who}: {text}"));
        demo.step += 1;
        demo.since = now;
        demo.mark = 0.0;
    };
    let build = |demo: &mut Demo, session: &Session, game: &Game| {
        let (Some(country), Some(city)) = (&country, &city) else {
            return false;
        };
        // рядом с домом другого игрока, если он уже есть, но не на его участке
        let town = country.0.city(city.id);
        let first = other.and_then(|o| houses(game, o).first().copied());
        demo.plot = first.map_or_else(
            || free_plot(&country.0, game, city.id),
            |first| {
                let (x, z) = town.plot_center(first);
                let free = |&id: &PlotId| {
                    let p = country.0.site(id).unwrap().plot;
                    let free = !p.water && p.firm.is_none() && p.decor.is_none();
                    let mut all = game.world.companies.iter().flat_map(|c| &c.buildings);
                    free && p.price < 250_000.0 && all.all(|b| b.plot != id)
                };
                let far = |id: &PlotId| {
                    let (a, b) = town.plot_center(*id);
                    (a - x).hypot(b - z)
                };
                let all = (0..town.plot_count()).map(|i| PlotId(town.first_plot.0 + i));
                all.filter(free).min_by(|a, b| far(a).total_cmp(&far(b)))
            },
        );
        let Some(plot) = demo.plot else { return false };
        session.send(Command::Build {
            plot,
            kind: Building::Store,
            style: 0,
        });
        session.send(Command::Manager(Role::Affairs, true));
        true
    };
    // камера карты над своим домом
    let look = |map: &mut MapView, plot: Option<PlotId>| {
        let Some((country, plot)) = country.as_ref().zip(plot) else {
            return;
        };
        let at = crate::map::plot_center(&country.0, plot).unwrap_or_default();
        map.focus = Vec2::new(at.x, at.z);
        map.height = 260.0;
    };
    // один снимок на шаг: через `mark` секунд идём дальше
    let mut snap = |demo: &mut Demo, name: &str| {
        if demo.mark == 0.0 {
            shot(&mut commands, name, false);
            demo.mark = now;
        }
        now - demo.mark > 1.0
    };
    // к Бобу на улицу: оба идут к точке между собой и смотрят друг на друга
    let meet = |walker: &mut Walker| {
        let Some((_, friend)) = friends.iter().next() else {
            return false;
        };
        let to = friend.translation - walker.body.pos;
        walker.yaw = (-to.x).atan2(-to.z);
        walker.zoom = 16.0;
        true
    };
    let walk = |walker: &mut Walker, by: Vec3| {
        let target = walker.body.pos + by;
        walker.script = Some(Script {
            target: Some(target),
            ..default()
        });
    };
    let speed = current.0.as_ref().map(|s| s.pace.selected);
    let day = game.as_ref().map_or(0, |g| g.world.cities.day);
    let chat = session.as_ref().and_then(|s| s.chat()).unwrap_or_default();
    let heard = chat.iter().any(|l| {
        let name = if demo.host { "Боб" } else { "Алиса" };
        l.author.as_ref().is_some_and(|(_, n)| n == name)
    });
    match (demo.host, demo.step) {
        (true, 0) if menu && waited > 2.0 => {
            // пустая папка: «Новая игра», «Загрузить игру», «Игра по сети»
            demo.keys(&[ArrowDown, ArrowDown, Enter]);
            demo.text("Алиса");
            next(demo, "меню открыто".into());
        }
        (true, 1) if waited > 1.5 && snap(demo, "h1-menu") => {
            demo.keys(&[ArrowDown, Enter]);
            demo.text("Копыта");
            // «Загрузить свой», значки, цвета, «Открыть партию»
            demo.keys(&[ArrowDown, ArrowDown, ArrowRight, Enter]);
            demo.keys(&[ArrowDown, ArrowDown, Enter]);
            next(demo, "открываю новую партию для друзей".into());
        }
        (true, 2) => {
            let Some(host) = session.as_ref().and_then(|s| s.host()) else {
                return;
            };
            if city.is_none() || game.is_none() {
                return;
            }
            card.open = true;
            if waited > 3.0 && snap(demo, "h2-open") {
                std::fs::write(file("code.tmp"), host.code()).expect("папка --net-folder");
                std::fs::rename(file("code.tmp"), file("code.txt")).expect("папка --net-folder");
                next(demo, format!("код записан, порт {}", host.port()));
            }
        }
        (true, 3) => {
            let (Some(game), Some(session), Some(_)) = (&game, &session, other) else {
                return;
            };
            if build(demo, session, game) {
                next(demo, "Боб вошёл, строю магазин".into());
            }
        }
        (true, 4) => {
            let (Some(game), Some(other)) = (&game, other) else {
                return;
            };
            let (mine, theirs) = (houses(game, game.player), houses(game, other));
            if mine.is_empty() || theirs.is_empty() || !managed(game) {
                return;
            }
            look(&mut map, demo.plot);
            if demo.mark == 0.0 {
                demo.since = now;
                demo.mark = -now;
            }
            if demo.mark < 0.0 && now + demo.mark < 4.0 {
                return;
            }
            demo.mark = demo.mark.max(0.0);
            if snap(demo, "h3-both-built") {
                card.open = true;
                let session = session.as_ref().unwrap();
                let me = seen(Some(session), game, game.player);
                assert_eq!(
                    me,
                    ("Копыта".into(), Some(Logo::Ready { icon: 1, color: 0 }))
                );
                let bob = seen(Some(session), game, other);
                let own = std::env::args().any(|a| a == "--logo-file");
                assert_eq!(bob.0, BOB);
                assert_eq!(matches!(bob.1, Some(Logo::Own(_))), own);
                session.send(Command::Rename(RENAMED.into()));
                session.set_logo(game.player, REDRAWN).unwrap();
                demo.keys(&[KeyCode::Digit5]);
                demo.step = 39;
                next(
                    demo,
                    format!("вижу свой дом {mine:?} и дом Боба {theirs:?}; включаю ×8"),
                );
            }
        }
        (true, 40) if speed == Some(Speed::Octuple) && waited > 3.0 => {
            window.1.set_minimized(true);
            next(demo, format!("×8, день {day}; сворачиваю окно"));
            demo.mark = day as f32;
        }
        (true, 41) if waited > 6.0 => {
            let days = day - demo.mark as u32;
            let pace = current.0.as_ref().unwrap().pace;
            window.1.set_minimized(false);
            demo.keys(&[KeyCode::Enter]);
            demo.text("Привет, Боб! Ёжик, как дела?");
            demo.keys(&[KeyCode::Enter]);
            next(
                demo,
                format!(
                    "за 6 с со свёрнутым окном прошло дней {days}, скорость {:?}",
                    pace.effective
                ),
            );
        }
        (true, 42) if heard && waited > 2.0 && snap(demo, "h3a-chat") => {
            // буквы при открытом чате игру не трогают: здесь пауза и бизнес
            demo.keys(&[KeyCode::KeyP, KeyCode::KeyF, KeyCode::Escape]);
            next(demo, format!("Боб ответил, строк в чате {}", chat.len()));
        }
        (true, 43) if waited > 1.0 => {
            assert_eq!(speed, Some(Speed::Octuple), "клавиша из чата дошла до игры");
            demo.keys(&[KeyCode::KeyP]);
            next(demo, "чат закрыт, ставлю паузу".into());
        }
        (true, 44) if speed == Some(Speed::Paused) && waited > 5.0 => {
            if snap(demo, "h3b-pause") {
                demo.keys(&[KeyCode::Digit2]);
                next(demo, format!("пауза, день {day}; возвращаю ×1"));
            }
        }
        (true, 45) if speed == Some(Speed::Normal) => {
            card.open = false;
            map.request_toggle = true;
            demo.step = 4;
            next(demo, "время идёт дальше".into());
        }
        (true, 5) if !friends.is_empty() && waited > 2.0 => {
            let (Some(session), Some(country), Some(city)) = (&session, &country, &city) else {
                return;
            };
            let near = CityId((city.id.0 + 1) % country.0.cities.len() as u16);
            session.send(Command::ViewCity(Some(near)));
            demo.step = 45;
            next(demo, "Боб виден на улице; смотрю соседний город".into());
        }
        (true, 46) if waited > 1.0 => {
            let (Some(session), Some(city)) = (&session, &city) else {
                return;
            };
            if Some(city.id) != home {
                session.send(Command::ViewCity(None));
                next(demo, "соседний город показан, возвращаюсь".into());
            }
        }
        (true, 47) if city.as_ref().map(|c| c.id) == home && !friends.is_empty() => {
            if waited > 1.0 && snap(demo, "h3c-named") {
                assert_eq!(tags.iter().count(), 1, "над Бобом нет имени");
                walk(&mut walker, Vec3::new(9.0, 0.0, 0.0));
                demo.step = 5;
                next(demo, "имя над Бобом на месте".into());
            }
        }
        (true, 6) if waited > 3.0 && meet(&mut walker) && waited > 4.0 => {
            if snap(demo, "h4-street") {
                std::fs::write(file("street.txt"), "").expect("папка --net-folder");
                next(demo, "снимок улицы сделан".into());
            }
        }
        (true, 7) => {
            let (Some(game), Some(other)) = (&game, other) else {
                return;
            };
            let company = &game.world.companies[other.index()];
            if company.away && waited > 1.0 && friends.is_empty() && snap(demo, "h5-friend-left") {
                next(
                    demo,
                    format!("Боб вышел, домов у него {}", company.buildings.len()),
                );
            }
        }
        (true, 8) => {
            let (Some(game), Some(other), Some(session)) = (&game, other, &session) else {
                return;
            };
            if game.world.companies[other.index()].away || !file("back.txt").exists() {
                return;
            }
            if snap(demo, "h6-friend-back") {
                state.return_to_menu(session);
                next(demo, "Боб вернулся; сохраняю партию и закрываю".into());
            }
        }
        (true, 9) if menu && waited > 1.0 => {
            // «Продолжить», «Новая игра», «Загрузить игру», «Игра по сети»; затем первая партия
            demo.keys(&[ArrowDown, ArrowDown, ArrowDown, Enter, ArrowDown]);
            next(demo, "снова меню".into());
        }
        (true, 10) if waited > 1.0 && snap(demo, "h7-menu-again") => {
            demo.keys(&[Enter]);
            next(demo, "открываю сохранённую партию".into());
        }
        (true, 11) => {
            let (Some(game), Some(_)) = (&game, &city) else {
                return;
            };
            let Some(other) = other else { return };
            let (mine, theirs) = (houses(game, game.player), houses(game, other));
            let open = session.as_ref().is_some_and(|s| s.host().is_some());
            let session = session.as_deref();
            assert_eq!(
                seen(session, game, game.player),
                (RENAMED.into(), Some(REDRAWN))
            );
            assert_eq!(seen(session, game, other).0, BOB);
            assert!(
                open && mine.len() == 1 && theirs.len() == 1 && managed(game),
                "{mine:?} {theirs:?}"
            );
            card.open = true;
            if waited > 4.0 {
                shot(&mut commands, "h8-loaded", true);
                next(
                    demo,
                    format!("партия открылась: мой дом {mine:?}, дом Боба {theirs:?}"),
                );
            }
        }

        (false, 0) if menu && waited > 2.0 && file("code.txt").exists() => {
            demo.keys(&[ArrowDown, ArrowDown, Enter]);
            demo.text("Боб");
            // имя, «Новая партия», «Подключиться»
            demo.keys(&[ArrowDown, ArrowDown, Enter]);
            next(demo, "иду на страницу входа".into());
        }
        (false, 1 | 5) if waited > 3.0 => {
            let code = std::fs::read_to_string(file("code.txt")).unwrap();
            // первая строка — найденная партия; после неё выбран код
            demo.keys(&[Enter]);
            demo.text(&code.to_lowercase());
            next(demo, "партия найдена, ввожу код".into());
        }
        (false, 2 | 6) if waited > 1.0 => {
            let name = if demo.step == 2 {
                "j1-join"
            } else {
                "j5-join-again"
            };
            if snap(demo, name) {
                if demo.step == 2 {
                    // «Компания»: название, картинка или значок, «Готово»
                    demo.keys(&[ArrowDown, Enter]);
                    demo.text(BOB);
                    demo.keys(&[ArrowDown, Enter, ArrowDown]);
                    if !std::env::args().any(|a| a == "--logo-file") {
                        demo.keys(&[Enter]);
                    }
                    demo.step = 59;
                    next(demo, "называю компанию".into());
                } else {
                    demo.keys(&[ArrowDown, ArrowDown, Enter]);
                    next(demo, "вхожу".into());
                }
            }
        }
        (false, 60) if waited > 1.0 && snap(demo, "j1a-company") => {
            demo.keys(&[ArrowDown, ArrowDown, Enter]);
            // партия, адрес, код, компания, «Войти»
            demo.keys(&[ArrowDown, ArrowDown, ArrowDown, ArrowDown, Enter]);
            demo.step = 2;
            next(demo, "вхожу".into());
        }
        (false, 3) => {
            let (Some(game), Some(session), Some(_), Some(other)) = (&game, &session, &city, other)
            else {
                return;
            };
            let Some(&first) = houses(game, other).first() else {
                return;
            };
            if demo.plot.is_none() {
                build(demo, session, game);
            } else if let [mine] = houses(game, game.player)[..] {
                look(&mut map, Some(mine));
                card.open = true;
                if demo.mark == 0.0 {
                    demo.mark = -now;
                }
                if demo.mark < 0.0 && now + demo.mark < 4.0 {
                    return;
                }
                demo.mark = demo.mark.max(0.0);
                if snap(demo, "j2-both-built") {
                    demo.step = 40;
                    demo.since = now;
                    demo.mark = 0.0;
                    report(&format!("друг: вижу дом Алисы {first:?} и свой {mine:?}"));
                }
            }
        }
        (false, 40) if speed == Some(Speed::Octuple) => {
            demo.keys(&[KeyCode::KeyP, KeyCode::Digit1]);
            next(demo, "хозяин включил ×8; жму паузу и ×0,5".into());
        }
        (false, 41) if waited > 2.0 && snap(demo, "j2a-refused") => {
            assert_eq!(speed, Some(Speed::Octuple), "гость изменил скорость");
            next(demo, "скорость не изменилась".into());
        }
        (false, 42) if heard => {
            demo.keys(&[KeyCode::Enter]);
            demo.text("Привет, Алиса! Всё хорошо");
            demo.keys(&[KeyCode::Enter]);
            next(demo, "Алиса написала, отвечаю".into());
        }
        (false, 43) if waited > 1.5 && snap(demo, "j2b-chat") => {
            demo.keys(&[KeyCode::Escape]);
            next(demo, "чат закрыт".into());
        }
        (false, 44) if speed == Some(Speed::Paused) && waited > 1.0 => {
            let (Some(game), Some(other)) = (&game, other) else {
                return;
            };
            assert_eq!(
                seen(session.as_deref(), game, other),
                (RENAMED.into(), Some(REDRAWN))
            );
            if snap(demo, "j2c-pause") {
                next(demo, format!("хозяин поставил паузу, день {day}"));
            }
        }
        (false, 45) if speed == Some(Speed::Normal) => {
            card.open = false;
            map.request_toggle = true;
            demo.step = 29;
            next(demo, format!("время идёт дальше, день {day}"));
        }
        (false, 30) if !friends.is_empty() && waited > 2.0 => {
            walk(&mut walker, Vec3::new(-9.0, 0.0, 0.0));
            next(demo, "Алиса видна на улице".into());
        }
        (false, 31) if waited > 3.0 && meet(&mut walker) && waited > 4.0 => {
            if snap(demo, "j3-street") {
                next(demo, "снимок улицы сделан".into());
            }
        }
        // хозяин успевает снять улицу
        (false, 32) if file("street.txt").exists() => {
            if let Some(session) = &session {
                state.return_to_menu(session);
                next(demo, "выхожу в меню".into());
            }
        }
        (false, 33) if menu && waited > 5.0 && snap(demo, "j4-menu") => {
            demo.keys(&[ArrowDown, ArrowDown, Enter, ArrowDown, ArrowDown, Enter]);
            demo.step = 4;
            next(demo, "возвращаюсь".into());
        }
        (false, 7) => {
            let (Some(game), Some(_)) = (&game, &city) else {
                return;
            };
            let mine = houses(game, game.player);
            assert!(
                mine == demo.plot.into_iter().collect::<Vec<_>>(),
                "{mine:?}"
            );
            assert_eq!(seen(session.as_deref(), game, game.player).0, BOB);
            if waited > 4.0 && snap(demo, "j6-back") {
                std::fs::write(file("back.txt"), "").expect("папка --net-folder");
                next(demo, format!("снова в своей компании, дом {mine:?}"));
            }
        }
        (false, 8) if menu && waited > 2.0 => {
            shot(&mut commands, "j7-closed", true);
            next(demo, "хозяин закрыл партию, я в меню".into());
        }
        _ => {}
    }
    if demo.step > 100 {
        exit.write(AppExit::Success);
    }
}
