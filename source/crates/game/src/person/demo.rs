//! Проверки задачи 12 запуском.
//!
//! `--demo-person`: в столице строится магазин по шаблону, персонаж подходит к нему пешком, входит
//! по E, идёт к пульту, отрабатывает смену мини-игрой (за игрока играет бот), берёт занятие,
//! выходит, бегает и прыгает по улице. Всё время проверяется, что персонаж не ниже земли.
//!
//! `--demo-rooms`: галерея — комнаты всех видов зданий со всеми их отделами и оборудованием,
//! по снимку на здание. Экономика здесь не нужна: комнаты ставятся высоко над городом.
//!
//! Снимки — в `--shots`, итог — в `--out`. Партия пишется во временную папку, а не в `saves`.

use bevy::{camera_controller::free_camera::FreeCameraState, prelude::*};
use di_core::{Building, Command, PlotId, Stat, UnitKind, command::Location, country::LOT};

use super::{
    Action, Walker, Work, room,
    scene::{RoomKey, room_kit, spawn_kit},
    ui::SheetOpen,
};
use crate::city::{
    GameCountry, arg,
    simulation::{Current, Session},
    stream::{ActiveCity, CityStage},
    surface::CityMaterials,
};
use crate::map::{MapView, demo::shot};

const TEMPLATE: &str = "grocery";
const PAUSE: f32 = 1.5;

pub struct DemoPlugin;

impl Plugin for DemoPlugin {
    fn build(&self, app: &mut App) {
        let args: Vec<String> = std::env::args().collect();
        if args.iter().any(|a| a == "--demo-person") {
            app.add_systems(
                Update,
                (
                    to_street
                        .before(crate::map::MapSystems)
                        .run_if(resource_exists::<Session>),
                    person
                        .after(super::PersonSystems)
                        .run_if(in_state(CityStage::Ready))
                        .run_if(resource_exists::<Session>),
                ),
            );
        }
        if args.iter().any(|a| a == "--demo-rooms") {
            app.insert_resource(Gallery::default()).add_systems(
                Update,
                gallery
                    .after(crate::map::MapSystems)
                    .run_if(in_state(CityStage::Ready)),
            );
        }
    }
}

/// Партия открывается картой: закрыть её клавишей M, как игрок, когда снимок готов.
fn to_street(
    map: Res<MapView>,
    current: Res<Current>,
    stage: Res<State<CityStage>>,
    time: Res<Time<Real>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut since: Local<f32>,
) {
    keys.release(KeyCode::KeyM);
    *since += time.delta_secs();
    let ready = *stage.get() == CityStage::Ready && current.0.is_some();
    if map.active && ready && *since > PAUSE {
        keys.press(KeyCode::KeyM);
        *since = 0.0;
    }
}

fn report(text: &str) {
    info!("{text}");
    if let Some(path) = arg("--out") {
        use std::io::Write;
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path);
        if let Err(error) = file.and_then(|mut f| writeln!(f, "{text}")) {
            error!("запись итога: {error}");
        }
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq)]
enum Step {
    #[default]
    Build,
    WaitBuilt,
    Street,
    Approach,
    Enter,
    Room,
    ToDesk,
    Play,
    Train,
    Sheet,
    ToDoor,
    Outside,
    Run,
    Exit,
}

#[derive(Default)]
struct Demo {
    step: Step,
    since: f32,
    plot: Option<PlotId>,
    energy: f64,
    xp: f64,
    cash: f64,
    stat: u32,
    lowest: f32,
    jumps: u32,
    peak: f32,
    plays: u32,
    /// Кадры по шагам: (шаг, число, сумма, худший, дольше 33 мс).
    frames: Vec<(Step, u32, f32, f32, u32)>,
    /// Кадров с последнего снимка: снимок кодирует PNG в кадре и в замер не идёт.
    after_shot: u32,
    shot_frames: Vec<f32>,
    day: u32,
}

fn fail(commands: &mut Commands, demo: &mut Demo, text: &str) {
    report(&format!("ОШИБКА: {text}"));
    shot(commands, "fail", true);
    demo.step = Step::Exit;
    demo.since = -1e9;
}

#[allow(clippy::too_many_arguments)]
fn person(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut demo: Local<Demo>,
    mut walker: ResMut<Walker>,
    work: Res<Work>,
    mut sheet: ResMut<SheetOpen>,
    map: Res<MapView>,
    shapes: Res<super::Shapes>,
    current: Res<Current>,
    country: Res<GameCountry>,
    active: Res<ActiveCity>,
    session: Res<Session>,
    mut replies: MessageReader<crate::city::simulation::ActionReply>,
) {
    for reply in replies.read() {
        if let Err(e) = &reply.0 {
            report(&format!("отказ: {e}"));
        }
    }
    let Some(snapshot) = &current.0 else { return };
    let game = &snapshot.game;
    let company = game.company();
    demo.since += time.delta_secs();
    let dt = time.delta_secs();
    let step = demo.step;
    demo.after_shot += 1;
    if demo.after_shot <= 3 {
        demo.shot_frames.push(dt);
    } else {
        match demo.frames.last_mut() {
            Some(f) if f.0 == step => {
                f.1 += 1;
                f.2 += dt;
                f.3 = f.3.max(dt);
                f.4 += u32::from(dt > 0.033);
            }
            _ => demo.frames.push((step, 1, dt, dt, u32::from(dt > 0.033))),
        }
    }
    let day = game.world.cities.day;
    if dt > 0.033 && demo.after_shot > 3 {
        report(&format!(
            "долгий кадр {:.1} мс: шаг {step:?} на {:.1} с, день {day}{}, клеток столкновений {} (в работе {}), персонаж {:?}",
            dt * 1000.0,
            demo.since,
            if day != demo.day {
                " (сменился)"
            } else {
                ""
            },
            shapes.cells.len(),
            shapes.tasks.len(),
            walker.body.pos
        ));
    }
    demo.day = day;
    if walker.script.is_none() {
        walker.script = Some(super::Script::default());
    }
    // всё время: не ниже земли
    if walker.placed() && demo.step != Step::Exit {
        let floor = match walker.inside {
            Some(i) => i.origin.y,
            None => {
                // сама земля (рельеф и дно воды): ниже неё быть нельзя никогда
                shapes.terrain.floor(walker.body.pos.x, walker.body.pos.z).0
            }
        };
        let below = walker.body.pos.y - floor;
        demo.lowest = demo.lowest.min(below);
        if below < -0.5 {
            let text = format!(
                "персонаж ниже земли на {:.2} в {:?}",
                -below, walker.body.pos
            );
            fail(&mut commands, &mut demo, &text);
            return;
        }
    }
    let store = demo
        .plot
        .and_then(|p| company.buildings.iter().find(|b| b.plot == p && !b.stored));
    let center = demo
        .plot
        .and_then(|p| crate::map::plot_center(&country.0, p))
        .unwrap_or_default();
    let action = super::nearest_action(&walker, game, &country.0, active.id);
    match demo.step {
        Step::Build => {
            if demo.since < PAUSE || map.active || !walker.placed() {
                return;
            }
            let Some(plot) = crate::map::demo::free_plot(&country.0, game, active.id) else {
                return fail(
                    &mut commands,
                    &mut demo,
                    "нет свободной клетки для магазина",
                );
            };
            session.send(Command::BuildTemplate {
                plot,
                key: TEMPLATE.into(),
                style: 0,
            });
            demo.plot = Some(plot);
            demo.step = Step::WaitBuilt;
            demo.since = 0.0;
        }
        Step::WaitBuilt => {
            if store.is_some_and(|b| b.units().next().is_some()) {
                // на тротуар перед магазином, в 30 стадах от входа
                let city = active.id;
                let (x, z) = (
                    f64::from(center.x) + 30.0,
                    f64::from(center.z) + LOT / 2.0 + 5.0,
                );
                session.send(Command::Teleport { city, x, z });
                demo.step = Step::Street;
                demo.since = 0.0;
            } else if demo.since > 10.0 {
                fail(&mut commands, &mut demo, "магазин не построился")
            }
        }
        Step::Street => {
            let near =
                Vec2::new(walker.body.pos.x - center.x, walker.body.pos.z - center.z).length();
            if near < 80.0 && walker.body.grounded && demo.since > PAUSE * 2.0 {
                report(&format!(
                    "магазин на клетке #{}, персонаж на улице в {near:.0} от середины",
                    demo.plot.unwrap().0 + 1
                ));
                shot(&mut commands, "1-street", false);
                demo.after_shot = 0;
                demo.step = Step::Approach;
                demo.since = 0.0;
            } else if demo.since > 15.0 {
                let text = format!(
                    "телепорт к магазину не сработал: персонаж в {:?}, место {:?}",
                    walker.body.pos, game.location
                );
                fail(&mut commands, &mut demo, &text)
            }
        }
        Step::Approach => {
            // идти к входу (середина южной стороны участка), пока не появится «Войти»
            let target = center + Vec3::new(0.0, 0.0, LOT as f32 / 2.0 + 2.0);
            walker.script.as_mut().unwrap().target = Some(target);
            if matches!(action, Some(Action::Enter(id, _)) if Some(id) == store.map(|b| b.id)) {
                let walked = demo.since;
                report(&format!(
                    "подошёл к магазину пешком за {walked:.1} с: «E — войти»"
                ));
                let s = walker.script.as_mut().unwrap();
                s.target = None;
                s.act = true;
                demo.step = Step::Enter;
                demo.since = 0.0;
            } else if demo.since > 20.0 {
                fail(&mut commands, &mut demo, "не дошёл до магазина")
            }
        }
        Step::Enter => {
            let inside = matches!(game.location, Location::Inside { building, .. } if Some(building) == store.map(|b| b.id));
            if let Some(room) = walker
                .inside
                .filter(|_| inside && !shapes.room.is_empty() && demo.since > PAUSE)
            {
                report(&format!(
                    "внутри: комната {:?}, {} коробок столкновений",
                    room.kind,
                    shapes.room.len()
                ));
                shot(&mut commands, "2-room", false);
                demo.after_shot = 0;
                demo.step = Step::Room;
                demo.since = 0.0;
            } else if demo.since > 10.0 {
                fail(&mut commands, &mut demo, "не вошёл в магазин")
            }
        }
        Step::Room => {
            demo.energy = company.energy;
            demo.cash = company.cash;
            demo.step = Step::ToDesk;
            demo.since = 0.0;
        }
        Step::ToDesk => {
            let Some(inside) = walker.inside else { return };
            let Some(store) = store else { return };
            // к пульту розницы: у кассы мини-игра «Касса»
            let Some((at, unit)) = store
                .units()
                .find(|(_, u)| u.kind == UnitKind::Retail)
                .or_else(|| store.units().next())
            else {
                return fail(&mut commands, &mut demo, "в магазине нет отделов");
            };
            demo.xp = company.xp[unit.kind.def().stat.index()];
            // встать перед пультом, со стороны входа
            let desk =
                inside.origin + room::station(inside.kind, at.slot) + Vec3::new(0.0, 0.0, 3.0);
            // по проходу между рядами пультов, как прошёл бы игрок
            let aisle = desk.x + if desk.x > inside.origin.x { -7.5 } else { 7.5 };
            let pos = walker.body.pos;
            let target = if pos.z > desk.z + 1.5 && (pos.x - aisle).abs() > 0.8 {
                Vec3::new(aisle, pos.y, pos.z)
            } else if pos.z > desk.z + 1.5 {
                Vec3::new(aisle, pos.y, desk.z)
            } else {
                desk
            };
            walker.script.as_mut().unwrap().target = Some(target);
            if matches!(action, Some(Action::Work(a, _)) if a == at) {
                let s = walker.script.as_mut().unwrap();
                s.target = None;
                s.act = true;
                demo.step = Step::Play;
                demo.since = 0.0;
            } else if demo.since > 15.0 {
                let text = format!(
                    "не дошёл до пульта {}: стоит в {:?} от центра комнаты, цель {:?}, действие {action:?}",
                    at.slot,
                    walker.body.pos - inside.origin,
                    desk - inside.origin
                );
                fail(&mut commands, &mut demo, &text)
            }
        }
        Step::Play => {
            if let Some(g) = &work.game {
                if demo.plays == 0 && g.elapsed > 0.6 {
                    shot(&mut commands, "3-minigame", false);
                    demo.after_shot = 0;
                    demo.plays = 1;
                }
                return;
            }
            let spent = demo.energy - company.energy;
            if spent > 0.0 {
                report(&format!(
                    "смена отработана: энергия {:.0} → {:.0}, деньги {} → {}",
                    demo.energy,
                    company.energy,
                    di_core::format::money(demo.cash),
                    di_core::format::money(company.cash)
                ));
                demo.stat = company.stats.get(Stat::Charisma);
                demo.cash = company.cash;
                demo.energy = company.energy;
                session.send(Command::Train(Stat::Charisma));
                demo.step = Step::Train;
                demo.since = 0.0;
            } else if demo.since > 40.0 {
                fail(&mut commands, &mut demo, "работа не засчитана")
            }
        }
        Step::Train => {
            let xp = company.xp[Stat::Charisma.index()];
            if company.cash < demo.cash || company.stats.get(Stat::Charisma) > demo.stat {
                report(&format!(
                    "занятие «{}»: деньги {} → {}, энергия {:.0} → {:.0}, опыт {xp:.0}",
                    Stat::Charisma.def().name,
                    di_core::format::money(demo.cash),
                    di_core::format::money(company.cash),
                    demo.energy,
                    company.energy
                ));
                sheet.0 = true;
                demo.step = Step::Sheet;
                demo.since = 0.0;
            } else if demo.since > 10.0 {
                fail(&mut commands, &mut demo, "занятие не прошло")
            }
        }
        Step::Sheet => {
            if demo.since > PAUSE {
                shot(&mut commands, "4-sheet", false);
                demo.after_shot = 0;
                sheet.0 = false;
                demo.step = Step::ToDoor;
                demo.since = 0.0;
            }
        }
        Step::ToDoor => {
            let Some(inside) = walker.inside else { return };
            let door = inside.origin + room::door(inside.kind).with_y(0.0) - Vec3::Z * 3.0;
            walker.script.as_mut().unwrap().target = Some(door);
            if matches!(action, Some(Action::Exit(_))) {
                let s = walker.script.as_mut().unwrap();
                s.target = None;
                s.act = true;
                demo.step = Step::Outside;
                demo.since = 0.0;
            } else if demo.since > 15.0 {
                fail(&mut commands, &mut demo, "не дошёл до двери")
            }
        }
        Step::Outside => {
            if walker.inside.is_none()
                && matches!(game.location, Location::Street { .. })
                && demo.since > PAUSE
            {
                report("вышел на улицу");
                demo.step = Step::Run;
                demo.since = 0.0;
                demo.peak = walker.body.pos.y;
            } else if demo.since > 10.0 {
                fail(&mut commands, &mut demo, "не вышел на улицу")
            }
        }
        Step::Run => {
            // пробежка вдоль улицы и обратно, с прыжками
            let back = (demo.since / 3.0) as u32 % 2 == 1;
            let target =
                center + Vec3::new(if back { -60.0 } else { 60.0 }, 0.0, LOT as f32 / 2.0 + 8.0);
            let grounded = walker.body.grounded;
            let s = walker.script.as_mut().unwrap();
            s.target = Some(target);
            if grounded && demo.since > demo.jumps as f32 * 1.2 + 0.5 {
                s.jump = true;
                demo.jumps += 1;
            }
            demo.peak = demo.peak.max(walker.body.pos.y);
            if demo.since > 8.0 {
                report(&format!(
                    "пробежка 8 с: {} прыжков, ниже земли не опускался (запас {:.2}), высшая точка {:.1}",
                    demo.jumps, demo.lowest, demo.peak
                ));
                walker.script.as_mut().unwrap().target = None;
                demo.step = Step::Exit;
                demo.since = 0.0;
            }
        }
        Step::Exit => {
            if demo.since > PAUSE {
                for (step, n, sum, worst, long) in &demo.frames {
                    report(&format!(
                        "кадры {step:?}: {n} шт., в среднем {:.1} кадр/с, худший {:.1} мс, дольше 33 мс: {long}",
                        *n as f32 / sum,
                        worst * 1000.0
                    ));
                }
                let worst = demo.shot_frames.iter().fold(0.0f32, |a, &b| a.max(b));
                report(&format!(
                    "кадры со снимком экрана (не в замере): {} шт., худший {:.1} мс",
                    demo.shot_frames.len(),
                    worst * 1000.0
                ));
                report("проверка персонажа пройдена");
                shot(&mut commands, "5-street", true);
                demo.after_shot = 0;
                demo.since = -1e9;
            }
        }
    }
}

/// Галерея комнат: какое здание снимается сейчас.
#[derive(Resource, Default)]
pub struct Gallery {
    index: usize,
    since: f32,
    shown: bool,
}

#[derive(Component, Clone)]
struct GalleryPart;

/// Высота, на которой стоят комнаты галереи: над домами, но не выше, чем видно людей.
const ABOVE: f32 = 230.0;

#[allow(clippy::too_many_arguments)]
fn gallery(
    mut commands: Commands,
    mut gallery: ResMut<Gallery>,
    time: Res<Time<Real>>,
    materials: Res<CityMaterials>,
    mut meshes: ResMut<Assets<Mesh>>,
    parts: Query<Entity, With<GalleryPart>>,
    mut map: ResMut<MapView>,
    mut camera: Single<(&mut Transform, &mut FreeCameraState), With<Camera3d>>,
    (mut shapes, showcase): (
        ResMut<super::Shapes>,
        Option<ResMut<crate::crowd::rooms::Showcase>>,
    ),
) {
    let (transform, state) = &mut *camera;
    state.enabled = false;
    // без карты: её сетка и подписи районов закрыли бы комнату
    map.active = false;
    gallery.since += time.delta_secs();
    let Some(&kind) = Building::ALL.get(gallery.index) else {
        return;
    };
    let origin = Vec3::new(0.0, ABOVE, 0.0);
    let dims = room::RoomKind::of(kind).dims();
    // от дальней от пультов стены, чуть сверху: видно все места отделов
    let eye = origin + Vec3::new(0.0, dims.h * 0.8, dims.d / 2.0 - 1.5);
    **transform = Transform::from_translation(eye)
        .looking_at(origin + Vec3::new(0.0, 1.0, -dims.d * 0.15), Vec3::Y);
    if !gallery.shown {
        for e in &parts {
            commands.entity(e).despawn();
        }
        // все отделы здания по порядку, с первым товаром отдела
        let units: Vec<_> = room::units_of(kind)
            .iter()
            .enumerate()
            .map(|(i, &u)| {
                (
                    i as u8,
                    u,
                    u.def().products.and_then(|p| p.first().copied()),
                    1,
                )
            })
            .collect();
        let building = di_core::BuildingId(gallery.index as u32);
        if let Some(mut showcase) = showcase {
            let inside = super::Inside {
                building,
                plot: PlotId(0),
                kind: room::RoomKind::of(kind),
                origin,
            };
            let units = units
                .iter()
                .map(|&(slot, unit, product, _)| (slot, unit, product));
            showcase.0 = Some((inside, kind, units.collect()));
        }
        let key = RoomKey {
            lang: di_lang::current(),
            building,
            kind,
            units,
            skin: None,
        };
        let kit = room_kit(&key);
        shapes.room = kit.colliders();
        for wall in &mut shapes.room {
            wall.center += origin;
        }
        let (opaque, clear) = kit.triangles(Vec3::ZERO);
        let built = (opaque.into_mesh(), clear.into_mesh());
        spawn_kit(
            &mut commands,
            &mut meshes,
            &materials,
            &kit,
            built,
            origin,
            GalleryPart,
        );
        report(&format!(
            "{}: комната «{}», отделов {}, деталей {}",
            kind.def().name,
            room::RoomKind::of(kind).dims().name,
            room::units_of(kind).len(),
            kit.parts.len()
        ));
        gallery.shown = true;
        gallery.since = 0.0;
    } else if gallery.since > 1.5 {
        let last = gallery.index + 1 == Building::ALL.len();
        shot(
            &mut commands,
            &format!("room-{:02}-{:?}", gallery.index + 1, kind),
            last,
        );
        gallery.index += 1;
        gallery.shown = false;
    }
}
