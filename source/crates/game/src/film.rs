//! Съёмка роликов. `--film файл.mp4` записывает кадры игры через ffmpeg (`--ffmpeg путь`, иначе из
//! PATH). Часы игры при этом идут ровно по 1/60 с на кадр, поэтому видео плавное на любой машине, а
//! окно открывается за краем экрана и не мешает. Работает вместе с любым прогоном `--demo-…`.
//!
//! `--fly "с,x,y,z,tx,ty,tz,x,y,z,tx,ty,tz;…"` — пролёт без интерфейса: длительность, откуда и куда
//! смотреть в начале и в конце (координаты города), участки через «;».
//! `--film-looks office` или `bank` — все облики здания снаружи и внутри, с названиями.
//! `--caption "Заголовок|пояснение"` — надпись пролёта, `--film-wait 5` — секунд до начала записи.
//! Русские строки здесь для журнала разработчика, без перевода.

use std::{
    collections::BTreeMap,
    io::Write,
    process::{Command as Program, Stdio},
    sync::mpsc::{SyncSender, sync_channel},
    thread::JoinHandle,
    time::Duration,
};

use bevy::{
    asset::RenderAssetUsages,
    camera::visibility::VisibilitySystems,
    camera_controller::free_camera::FreeCameraState,
    prelude::*,
    render::{
        render_resource::{Extent3d, TextureDimension, TextureFormat},
        view::screenshot::{Screenshot, ScreenshotCaptured},
    },
    time::TimeUpdateStrategy,
    ui::IsDefaultUiCamera,
    window::WindowEvent,
    winit::WinitSettings,
};
use di_core::{
    Building, Command, UnitKind,
    company::UnitRef,
    cosmetics::{Premium, Skin},
};
use di_game::toon::motion::Event;

use crate::{
    city::{
        GameCountry, arg,
        life::Poke,
        simulation::{Current, Session},
        stream::{ActiveCity, CityStage},
    },
    map::{MapSystems, MapView, plot_center},
    person::{PersonSystems, Walker, scene::Person},
    widgets::UiFont,
};

const FPS: u32 = 60;
/// Этажей у здания в ролике об обликах.
const FLOORS: u32 = 5;
const OUTSIDE: f32 = 5.0;
const INSIDE: f32 = 3.0;
/// Дома под сериями: круглый, с куполом, полосатый, уступами.
const STYLES: [u8; 4] = [4, 10, 5, 2];

/// Идёт ли съёмка: окно тогда не показывается на экране.
pub fn filming() -> bool {
    arg("--film").is_some()
}

pub struct FilmPlugin;

impl Plugin for FilmPlugin {
    fn build(&self, app: &mut App) {
        let Some(path) = arg("--film") else { return };
        let step = Duration::from_secs(1) / FPS;
        app.insert_resource(TimeUpdateStrategy::ManualDuration(step))
            .insert_resource(WinitSettings::continuous())
            .insert_resource(Film::new(path))
            .init_resource::<Caption>()
            .add_systems(Last, (record, finish).chain());
        if let Some(text) = arg("--fly") {
            app.insert_resource(Flight(parse(&text)))
                .add_systems(Startup, hide_interface)
                .add_systems(
                    Update,
                    (
                        fly.after(PersonSystems)
                            .after(MapSystems)
                            .run_if(resource_exists::<ActiveCity>),
                        caption,
                    ),
                )
                .add_systems(Update, still);
        } else if let Some(kind) = arg("--film-looks").and_then(|k| Building::from_key(&k)) {
            app.insert_resource(Looks(kind))
                .add_systems(
                    PostUpdate,
                    hide_person.before(VisibilitySystems::VisibilityPropagate),
                )
                .add_systems(Startup, hide_interface)
                .add_systems(
                    Update,
                    (
                        looks
                            .after(PersonSystems)
                            .after(MapSystems)
                            .run_if(resource_exists::<Session>),
                        caption,
                        still,
                    ),
                );
        } else {
            app.add_systems(Startup, spawn_pointer)
                .add_systems(Update, (start, move_pointer));
        }
    }
}

fn wait() -> f32 {
    let wait = arg("--film-wait").and_then(|s| s.parse().ok());
    wait.unwrap_or(4.0)
}

type Frame = (u32, Image);

#[derive(Resource)]
struct Film {
    frames: Option<SyncSender<Frame>>,
    writer: Option<JoinHandle<()>>,
    count: u32,
    on: bool,
}

impl Film {
    fn new(path: String) -> Self {
        let (frames, received) = sync_channel::<Frame>(16);
        let writer = std::thread::spawn(move || {
            let mut ffmpeg = None;
            // снимки приходят не всегда по порядку
            let (mut early, mut next) = (BTreeMap::new(), 0);
            for (number, image) in received {
                early.insert(number, image);
                while let Some(image) = early.remove(&next) {
                    next += 1;
                    let ffmpeg = ffmpeg.get_or_insert_with(|| encoder(&path, &image));
                    let input = ffmpeg.stdin.as_mut().expect("вход ffmpeg");
                    let pixels = image.data.as_deref().unwrap_or_default();
                    input.write_all(pixels).expect("ffmpeg закрылся");
                }
            }
            if let Some(mut ffmpeg) = ffmpeg {
                drop(ffmpeg.stdin.take());
                let _ = ffmpeg.wait();
            }
            info!("снято кадров: {next}");
        });
        Self {
            frames: Some(frames),
            writer: Some(writer),
            count: 0,
            on: false,
        }
    }
}

fn encoder(path: &str, image: &Image) -> std::process::Child {
    let format = match image.texture_descriptor.format {
        TextureFormat::Bgra8Unorm | TextureFormat::Bgra8UnormSrgb => "bgra",
        _ => "rgba",
    };
    let size = format!("{}x{}", image.width(), image.height());
    let rate = FPS.to_string();
    let input = ["-y", "-f", "rawvideo", "-pix_fmt", format, "-s", &size];
    let output = ["-c:v", "libx264", "-preset", "fast", "-crf", "14"];
    Program::new(arg("--ffmpeg").unwrap_or("ffmpeg".into()))
        .args(["-hide_banner", "-loglevel", "error"])
        .args(input)
        .args(["-r", &rate, "-i", "-"])
        .args(output)
        .args(["-pix_fmt", "yuv420p", path])
        .stdin(Stdio::piped())
        .spawn()
        .expect("не запустился ffmpeg: укажите --ffmpeg путь")
}

fn record(mut commands: Commands, mut film: ResMut<Film>) {
    if !film.on {
        return;
    }
    let number = film.count;
    film.count += 1;
    commands.spawn(Screenshot::primary_window()).observe(
        move |shot: On<ScreenshotCaptured>, film: Res<Film>| {
            if let Some(frames) = &film.frames {
                let _ = frames.send((number, shot.image.clone()));
            }
        },
    );
}

/// Программа выходит: дописать видео.
fn finish(mut exits: MessageReader<AppExit>, mut film: ResMut<Film>) {
    if exits.read().next().is_some() {
        film.frames = None;
        if let Some(writer) = film.writer.take() {
            let _ = writer.join();
        }
    }
}

/// Запись вместе с другим прогоном начинается, когда город готов.
fn start(
    stage: Res<State<CityStage>>,
    time: Res<Time<Real>>,
    mut film: ResMut<Film>,
    mut ready: Local<f32>,
) {
    if *stage.get() == CityStage::Ready {
        *ready += time.delta_secs();
    }
    film.on = *ready > wait();
}

/// Интерфейс уходит на выключенную камеру; надпись ролика остаётся на камере города.
fn hide_interface(mut commands: Commands) {
    commands.spawn((
        Camera2d,
        Camera {
            is_active: false,
            ..default()
        },
        IsDefaultUiCamera,
    ));
}

fn still(mut state: Single<&mut FreeCameraState, With<Camera3d>>, mut map: ResMut<MapView>) {
    state.enabled = false;
    if map.active {
        map.request_toggle = true;
    }
}

#[derive(Component)]
struct Pointer;

/// Указатель мыши не попадает на снимки, поэтому рисуется свой.
fn spawn_pointer(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    const SIZE: u32 = 48;
    // стрелка: правее левого края, ниже верхнего луча, выше нижнего
    let inside = |x: f32, y: f32| x >= 0.0 && y >= x && y <= 36.0 - x * 0.41;
    let mut image = Image::new_fill(
        Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0; 4],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    let pixels = image
        .data
        .iter_mut()
        .flat_map(|data| data.as_chunks_mut::<4>().0);
    for (i, pixel) in (0..).zip(pixels) {
        let (x, y) = ((i % SIZE) as f32 - 3.0, (i / SIZE) as f32 - 6.0);
        if inside(x, y) {
            *pixel = [255; 4];
        } else if [(2.5, 0.0), (-2.5, 0.0), (0.0, 2.5), (0.0, -2.5)]
            .iter()
            .any(|(dx, dy)| inside(x + dx, y + dy))
        {
            *pixel = [15, 20, 35, 255];
        }
    }
    commands.spawn((
        Pointer,
        ImageNode::new(images.add(image)),
        Node {
            position_type: PositionType::Absolute,
            ..default()
        },
        GlobalZIndex(i32::MAX),
        Pickable::IGNORE,
    ));
}

fn move_pointer(
    mut events: MessageReader<WindowEvent>,
    scale: Res<UiScale>,
    mut pointer: Single<&mut Node, With<Pointer>>,
) {
    for event in events.read() {
        if let WindowEvent::CursorMoved(moved) = event {
            let at = moved.position / scale.0;
            (pointer.left, pointer.top) = (px(at.x - 3.0), px(at.y - 6.0));
        }
    }
}

#[derive(Resource, Default)]
struct Caption {
    title: String,
    note: String,
    since: f32,
}

#[derive(Component)]
struct CaptionPart;

#[allow(clippy::too_many_arguments)]
fn caption(
    mut commands: Commands,
    mut caption: ResMut<Caption>,
    film: Res<Film>,
    time: Res<Time<Real>>,
    camera: Single<Entity, With<Camera3d>>,
    font: Option<Res<UiFont>>,
    root: Query<Entity, (With<CaptionPart>, Without<ChildOf>)>,
    mut colors: Query<(&mut TextColor, &mut TextShadow), With<CaptionPart>>,
    mut drawn: Local<String>,
) {
    let Some(font) = font else { return };
    if film.on {
        caption.since += time.delta_secs();
    }
    let alpha = ((caption.since - 0.2) / 0.5).clamp(0.0, 1.0);
    for (mut color, mut shadow) in &mut colors {
        color.0.set_alpha(alpha);
        shadow.color.set_alpha(alpha * alpha * 0.75);
    }
    if *drawn == caption.title {
        return;
    }
    drawn.clone_from(&caption.title);
    for old in &root {
        commands.entity(old).despawn();
    }
    let line = |text: &str, size: f32, color: Color| {
        (
            CaptionPart,
            Text::new(text),
            TextFont::from_font_size(size).with_font(font.0.clone()),
            TextColor(color.with_alpha(0.0)),
            TextShadow {
                offset: Vec2::splat(3.0),
                color: Color::NONE,
            },
        )
    };
    commands
        .spawn((
            CaptionPart,
            UiTargetCamera(*camera),
            Node {
                position_type: PositionType::Absolute,
                left: px(56),
                bottom: px(44),
                max_width: px(900),
                flex_direction: FlexDirection::Column,
                row_gap: px(6),
                ..default()
            },
        ))
        .with_children(|p| {
            p.spawn(line(&caption.title, 52.0, Color::srgb_u8(255, 214, 120)));
            p.spawn(line(&caption.note, 24.0, Color::WHITE));
        });
}

/// Участок пролёта: секунды, начало и конец.
type Leg = (f32, [Vec3; 2], [Vec3; 2]);

#[derive(Resource)]
struct Flight(Vec<Leg>);

fn parse(text: &str) -> Vec<Leg> {
    let leg = |leg: &str| {
        let n = leg.split(',').map(|n| n.trim().parse::<f32>());
        let n: Vec<_> = n.collect::<Result<_, _>>().expect("--fly: нужны числа");
        assert_eq!(n.len(), 13, "--fly: секунды и четыре точки");
        let at = |i: usize| Vec3::from_slice(&n[1 + i * 3..]);
        (n[0], [at(0), at(1)], [at(2), at(3)])
    };
    text.split(';').map(leg).collect()
}

fn view([from, to]: [Vec3; 2]) -> Transform {
    Transform::from_translation(from).looking_at(to, Vec3::Y)
}

#[allow(clippy::too_many_arguments)]
fn fly(
    flight: Res<Flight>,
    time: Res<Time<Real>>,
    stage: Res<State<CityStage>>,
    (active, country): (Res<ActiveCity>, Res<GameCountry>),
    mut film: ResMut<Film>,
    mut words: ResMut<Caption>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
    mut passed: Local<f32>,
    mut exit: MessageWriter<AppExit>,
) {
    if *stage.get() != CityStage::Ready {
        return;
    }
    if *passed == 0.0 {
        let city = country.0.city(active.id);
        let (x, z) = city.crossroads();
        info!("половина города {}, перекрёсток {x}, {z}", city.half());
    }
    if words.title.is_empty()
        && let Some(text) = arg("--caption")
    {
        let (title, note) = text.split_once('|').unwrap_or((&text, ""));
        (words.title, words.note) = (title.into(), note.into());
    }
    let mut at = *passed - wait();
    *passed += time.delta_secs();
    film.on = at >= 0.0;
    for &(length, from, to) in &flight.0 {
        if at < length {
            let part = (at / length).clamp(0.0, 1.0);
            // мягкий разгон и остановка
            let part = part.lerp(part * part * (3.0 - 2.0 * part), 0.6);
            let point = |i: usize| from[i].lerp(to[i], part);
            **camera = view([point(0), point(1)]);
            return;
        }
        at -= length;
    }
    exit.write(AppExit::Success);
}

/// Персонаж закрывал бы комнату.
fn hide_person(mut people: Query<&mut Visibility, With<Person>>) {
    for mut person in &mut people {
        person.set_if_neq(Visibility::Hidden);
    }
}

/// Сколько места по высоте занимает облик: премиальные здания не зависят от вида банка и офиса.
fn tall(skin: Skin, plain: f32) -> f32 {
    match skin {
        Skin::Premium(Premium::Poop) => 34.0,
        Skin::Premium(Premium::CrystalBank) => 56.0,
        Skin::Premium(Premium::GoldSky) => 62.0,
        Skin::Premium(Premium::Twist) => 54.0,
        Skin::Premium(Premium::VaultBank | Premium::PiggyBank) => 30.0,
        Skin::Premium(Premium::MoneyBag) => 34.0,
        _ => plain,
    }
}

#[derive(Resource)]
struct Looks(Building);

#[allow(clippy::too_many_arguments)]
fn looks(
    kind: Res<Looks>,
    (session, current, country): (Res<Session>, Res<Current>, Res<GameCountry>),
    (time, walker): (Res<Time<Real>>, Res<Walker>),
    stage: Res<State<CityStage>>,
    mut film: ResMut<Film>,
    mut words: ResMut<Caption>,
    mut pokes: MessageWriter<Poke>,
    mut camera: Single<&mut Transform, With<Camera3d>>,
    (mut index, mut since, mut asked): (Local<usize>, Local<f32>, Local<bool>),
    mut exit: MessageWriter<AppExit>,
) {
    let Some(snapshot) = current
        .0
        .as_ref()
        .filter(|_| *stage.get() == CityStage::Ready)
    else {
        return;
    };
    let (kind, game) = (kind.0, &snapshot.game);
    let Some(b) = game.company().buildings.iter().find(|b| b.kind == kind) else {
        return;
    };
    let skins: Vec<_> = Skin::all_for(kind).collect();
    // сначала все облики снаружи, затем все комнаты
    let inside = *index >= skins.len();
    let Some(&skin) = skins
        .get(*index % skins.len())
        .filter(|_| *index < skins.len() * 2)
    else {
        exit.write(AppExit::Success);
        return;
    };
    // серия красит обычный дом: у каждой свой
    let style = STYLES[*index % STYLES.len()] % kind.style_count();
    let Some(center) = plot_center(&country.0, b.plot) else {
        return;
    };
    if !*asked {
        *asked = true;
        if *index == 0 && kind.def().property.is_some() {
            for _ in b.floors..FLOORS {
                session.send(Command::AddFloor(b.id));
            }
        }
        if *index == 0 && kind == Building::Bank {
            let desks = [
                UnitKind::BankDeposits,
                UnitKind::BankLending,
                UnitKind::BankMortgage,
            ];
            for (slot, desk) in (0..).zip(desks) {
                let at = UnitRef {
                    building: b.id,
                    slot,
                };
                session.send(Command::SetUnit(at, desk));
            }
        }
        if *index == skins.len() {
            session.send(Command::Enter(b.id));
        }
        session.send(Command::Wear(Some(kind), Some(skin)));
        session.send(Command::SetStyle(b.id, style));
        let (title, note) = match skin {
            Skin::Series(s) => (s.def().name, s.def().desc),
            Skin::Premium(p) => (p.def().name, p.def().desc),
        };
        let note = if inside { "Внутри" } else { note.ru() };
        *words = Caption {
            title: title.into(),
            note: note.into(),
            since: 0.0,
        };
    }
    let worn = game.looks.0[kind.index()].skin == Some(skin);
    let room = walker.inside.filter(|i| i.building == b.id);
    if !worn || b.style != style || (inside && room.is_none()) {
        *since = 0.0;
        return;
    }
    let before = *since;
    *since += time.delta_secs();
    let settle = if *index == 0 { wait() + 3.0 } else { 2.5 };
    let length = if inside { INSIDE } else { OUTSIDE };
    let at = *since - settle;
    let part = (at / length).clamp(0.0, 1.0);
    film.on = at >= 0.0 && at < length;
    if let Some(room) = room.filter(|_| inside) {
        let k = room.kind.dims();
        let side = 0.42 - 0.3 * part;
        let from = room.origin + Vec3::new(k.w * side, k.h * 0.72, k.d * 0.44);
        let to = room.origin + Vec3::new(-k.w * 0.25, k.h * 0.32, -k.d * 0.2);
        **camera = view([from, to]);
    } else {
        let height = tall(skin, kind.height(b.floors) as f32);
        let angle = (part * 80.0 - 40.0).to_radians();
        let far = 40.0 + height * 1.02;
        let from = Vec3::new(angle.sin() * far, 12.0 + height * 0.75, angle.cos() * far);
        let to = center + Vec3::Y * height * 0.44;
        **camera = view([center + from, to]);
        // в середине здание показывает, что оно живое
        let middle = settle + length * 0.45;
        if before < middle && *since >= middle {
            let event = Event::Click;
            pokes.write(Poke {
                plot: b.plot,
                event,
            });
        }
    }
    if at >= length {
        *index += 1;
        (*since, *asked) = (0.0, false);
    }
}
