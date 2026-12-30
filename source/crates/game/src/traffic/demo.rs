//! `--demo-freight`: проверка логистики запуском. В столице строится магазин, в панели выбирается
//! перевозчик, груз едет из другого города и приходит; снимаются улицы, грузовик с подписью, поезд
//! и самолёт; проверяется пауза; потом игрок берёт рейс сам, отказывается, берёт снова и довозит.
//! Кнопки — из той же панели, что видит игрок. Снимки — в `--shots`, итог — в `--out`.
//! Партия — во временной папке `--saves`.

use bevy::prelude::*;
use di_core::{
    Command, FirmId, PlotId, Source, UnitKind, UnitRef, clock::Speed, command::UnitAction,
};

use super::{Plane, Traffic, TrafficSystems, Train};
use crate::{
    city::{
        CityAssets, GameCountry,
        simulation::{ActionReply, Current, Session},
        stream::{ActiveCity, CityStage},
    },
    map::{
        MapView,
        demo::{free_plot, report, shot},
        panel::{self, Action, Context, Line, Panel},
    },
    person::{PersonSystems, Script, Walker, drive::Ride},
};

pub struct DemoPlugin;

impl Plugin for DemoPlugin {
    fn build(&self, app: &mut App) {
        if std::env::args().any(|a| a == "--demo-freight") {
            app.init_resource::<Refusal>()
                .add_systems(Update, refuse.before(PersonSystems));
            app.add_systems(
                Update,
                // камеру ставит сценарий, до подписей над машинами
                run.after(PersonSystems)
                    .before(TrafficSystems)
                    .run_if(in_state(CityStage::Ready))
                    .run_if(resource_exists::<Session>),
            );
        }
    }
}

/// Нажать X в следующем кадре, до систем персонажа.
#[derive(Resource, Default)]
struct Refusal(bool);

fn refuse(mut refusal: ResMut<Refusal>, mut keys: ResMut<ButtonInput<KeyCode>>) {
    if std::mem::take(&mut refusal.0) {
        keys.press(KeyCode::KeyX);
    } else {
        keys.release(KeyCode::KeyX);
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq)]
enum Step {
    #[default]
    Build,
    Source,
    Carriers,
    Choose,
    Sent,
    Truck,
    Arrives,
    Street,
    Train,
    Plane,
    Pause,
    Next,
    Drive,
    Refuse,
    Ride,
    Exit,
}

#[derive(Default)]
struct Demo {
    step: Step,
    since: f32,
    shots: u32,
    plot: Option<PlotId>,
    at: Option<UnitRef>,
    ship: Option<(u32, f64)>,
    cash: f64,
    places: Vec<Vec2>,
    tries: u32,
    still: f32,
    refused: bool,
    exit: bool,
}

impl Demo {
    fn go(&mut self, step: Step) {
        (self.step, self.since, self.shots) = (step, 0.0, 0);
    }
}

#[allow(clippy::too_many_arguments)]
fn run(
    mut commands: Commands,
    mut demo: Local<Demo>,
    (mut map, mut panel, mut walker): (ResMut<MapView>, ResMut<Panel>, ResMut<Walker>),
    mut camera: Single<&mut Transform, With<Camera3d>>,
    trains: Query<&Transform, (With<Train>, Without<Camera3d>)>,
    planes: Query<&Transform, (With<Plane>, Without<Camera3d>)>,
    mut refusal: ResMut<Refusal>,
    mut replies: MessageReader<ActionReply>,
    (current, country, assets): (Res<Current>, Res<GameCountry>, Res<CityAssets>),
    (active, session, traffic): (Res<ActiveCity>, Res<Session>, Res<Traffic>),
    (ride, time): (Res<Ride>, Res<Time<Real>>),
) {
    for reply in replies.read() {
        match &reply.0 {
            Ok(text) if text.ru() != "На месте" => report(&format!("ответ: {text}")),
            Err(text) => report(&format!("отказ: {text}")),
            Ok(_) => {}
        }
    }
    let demo = &mut *demo;
    let (Some(snapshot), Some(plan)) = (&current.0, &active.plan) else {
        return;
    };
    let game = &snapshot.game;
    demo.since += time.delta_secs();
    if demo.exit {
        return;
    }
    if demo.since > 40.0 {
        report(&format!(
            "ОШИБКА: шаг {:?} не закончился за 40 с; персонаж {:?} {:?}, место {:?}, грузовик {:?}, карта {}, грузов {}",
            demo.step,
            walker.city,
            walker.body.pos,
            game.location,
            ride.truck,
            map.active,
            game.company().shipments.len()
        ));
        shot(&mut commands, "fail", true);
        demo.exit = true;
        return;
    }
    let shelf = |plot: PlotId| {
        let b = game.company().buildings.iter().find(|b| b.plot == plot)?;
        let (at, _) = b.units().find(|(_, u)| u.kind == UnitKind::Purchase)?;
        Some(at)
    };
    // кнопка из панели, какой её видит игрок
    let button = |panel: &Panel, words: &str| {
        let cx = Context {
            country: &country.0,
            game,
            catalog: &assets.catalog,
            plot: demo.plot?,
        };
        panel::contents(&cx, panel)
            .into_iter()
            .find_map(|l| match l {
                Line::Button(text, action, _) if text.contains(words) => Some(action),
                _ => None,
            })
    };
    let count = |k: di_core::Building| assets.catalog.for_building(k.key()).len();
    let press = |panel: &mut Panel, map: &mut MapView, action: Action| {
        panel::act(action, panel, map, count, |c| session.send(c));
    };
    let ships = &game.company().shipments;
    let view = |from: Vec3, to: Vec3| Transform::from_translation(from).looking_at(to, Vec3::Y);
    let roads = traffic.roads.as_ref();
    match demo.step {
        Step::Build => {
            if demo.since < 2.0 || !map.active {
                return;
            }
            demo.plot = free_plot(&country.0, game, active.id);
            let Some(plot) = demo.plot else { return };
            session.send(Command::BuildTemplate {
                plot,
                key: "grocery".into(),
                style: 0,
            });
            let center = crate::map::plot_center(&country.0, plot).unwrap_or_default();
            map.focus = Vec2::new(center.x, center.z);
            map.height = 300.0;
            map.select(Some(plot));
            demo.go(Step::Source);
        }
        Step::Source => {
            let Some(at) = demo.plot.and_then(shelf) else {
                return;
            };
            demo.at = Some(at);
            let Some(product) = game.company().unit(at).and_then(|u| u.product) else {
                return;
            };
            // поставщик в самом близком другом городе: выбора поставщика в панели пока нет
            let town = |id: FirmId| country.0.city_of(country.0.firm_plot(id));
            let firm = (0..country.0.firms.len() as u16)
                .map(FirmId)
                .filter(|&id| country.0.firm(id).offer(product).is_some())
                .filter_map(|id| town(id).filter(|&c| c != active.id).map(|c| (id, c)))
                .min_by(|a, b| {
                    let far = |c| country.0.distance(active.id, c);
                    far(a.1).total_cmp(&far(b.1))
                });
            let Some((firm, _)) = firm else { return };
            for action in [
                UnitAction::ClearSources,
                UnitAction::AddSource(Source::Firm(firm)),
            ] {
                session.send(Command::Unit(at, action));
            }
            demo.go(Step::Carriers);
        }
        Step::Carriers => {
            let Some(at) = demo.at else { return };
            if demo.shots == 0 && demo.since > 1.0 {
                if let Some(open) = button(&panel, "Перевозчик: ") {
                    press(&mut panel, &mut map, open);
                    demo.shots = 1;
                }
            } else if demo.shots == 1 && demo.since > 2.5 {
                shot(&mut commands, "1-carriers", false);
                demo.shots = 2;
            } else if demo.shots == 2 && demo.since > 3.5 {
                // самый быстрый из городских
                let city = country.0.city(active.id);
                let best = city.hauliers.iter().max_by(|a, b| {
                    let speed = |h: &di_core::country::CityHaulier| h.haulier.kind.def().speed;
                    speed(a).total_cmp(&speed(b))
                });
                let Some(best) = best else { return };
                report(&format!("выбираю перевозчика: {}", best.name));
                press(&mut panel, &mut map, Action::Carrier(at, best.haulier.id));
                demo.go(Step::Choose);
            }
        }
        Step::Choose => {
            let unit = demo.at.and_then(|at| game.company().unit(at));
            if demo.since > 1.5 && unit.is_some_and(|u| u.carrier.is_some()) {
                report("перевозчик выбран: экономика это подтвердила");
                session.send(Command::Speed(Speed::Normal));
                demo.go(Step::Sent);
            }
        }
        Step::Sent => {
            let Some(ship) = ships.first() else { return };
            if demo.ship.is_none() {
                session.send(Command::Speed(Speed::Paused));
                demo.ship = Some((ship.id, ship.lot.amount));
                demo.since = 0.0;
                report(&format!(
                    "день {}: груз {} ×{:.0} в пути, цена {}, прибудет в день {}",
                    ship.sent,
                    ship.product.def().name,
                    ship.lot.amount,
                    di_core::format::money(ship.cost),
                    ship.arrives
                ));
            } else if demo.shots == 0 && demo.since > 1.5 {
                shot(&mut commands, "2-cargo", false);
                demo.shots = 1;
            } else if demo.shots == 1 && demo.since > 2.5 {
                map.request_toggle = true;
                session.send(Command::Speed(Speed::Normal));
                demo.go(Step::Truck);
            }
        }
        Step::Truck => {
            let truck = roads.and_then(|r| {
                let v = r.vehicles.iter().find(|v| v.ship.is_some() && !v.hidden)?;
                Some(r.shape(v))
            });
            if let Some(s) = truck {
                let at = Vec3::new(s.at.x, 2.0, s.at.y);
                let back = Vec3::new(-s.dir.x, 0.0, -s.dir.y);
                let side = back.cross(Vec3::Y);
                **camera = view(
                    at - back * 26.0 + side * 7.0 + Vec3::Y * 9.0,
                    at + Vec3::Y * 3.0,
                );
                demo.still += time.delta_secs();
                if demo.shots == 0 && demo.still > 2.0 {
                    shot(&mut commands, "3-own-truck", false);
                    session.send(Command::Speed(Speed::Octuple));
                    demo.go(Step::Arrives);
                }
            }
        }
        Step::Arrives => {
            let Some((id, amount)) = demo.ship else {
                return;
            };
            if ships.iter().all(|s| s.id != id) {
                let day = game.world.cities.day;
                report(&format!("день {day}: груз ×{amount:.0} пришёл"));
                session.send(Command::Speed(Speed::Normal));
                demo.go(Step::Street);
            }
        }
        Step::Street => {
            // камера стоит на пути машины, подряд несколько кадров: видно движение
            if demo.places.is_empty() {
                let car = roads.and_then(|r| {
                    let near = |v: &&super::road::Vehicle| {
                        r.shape(v).at.length() < plan.half * 0.5 && !v.hidden && !r.highway(v)
                    };
                    r.vehicles.iter().find(near).map(|v| r.shape(v))
                });
                let Some(s) = car else { return };
                demo.places = vec![s.at, s.dir];
            }
            let (at, dir) = (demo.places[0], demo.places[1]);
            let at = Vec3::new(at.x, 0.0, at.y);
            let dir = Vec3::new(dir.x, 0.0, dir.y);
            **camera = view(at - dir * 16.0 + Vec3::Y * 6.0, at + dir * 25.0);
            if demo.since > 0.6 + demo.shots as f32 * 0.8 {
                demo.shots += 1;
                shot(&mut commands, &format!("4-street-{}", demo.shots), false);
                if demo.shots == 4 {
                    demo.places.clear();
                    demo.go(Step::Train);
                }
            }
        }
        Step::Train => {
            let Some(train) = trains.iter().next() else {
                return demo.go(Step::Plane);
            };
            let at = train.translation + Vec3::new(30.0, 30.0, 0.0);
            **camera = view(at + Vec3::new(-60.0, 25.0, 75.0), at);
            if demo.since > 2.0 {
                shot(&mut commands, "5-train", false);
                demo.go(Step::Plane);
            }
        }
        Step::Plane => {
            let Some(plane) = planes.iter().next() else {
                return demo.go(Step::Pause);
            };
            // подождать, пока он над городом
            let at = plane.translation;
            **camera = view(at + Vec3::new(-60.0, 35.0, 75.0), at);
            if demo.since > 1.0 && at.x.abs() < plan.half * 0.5 {
                shot(&mut commands, "6-plane", false);
                session.send(Command::Speed(Speed::Paused));
                demo.go(Step::Pause);
            }
        }
        Step::Pause => {
            if demo.since < 20.0 {
                return;
            }
            let moving = roads.map_or(0, |r| r.vehicles.iter().filter(|v| v.speed > 0.01).count());
            let busy = roads.map_or(0, |r| r.shut.len());
            report(&format!(
                "пауза 20 с: едет машин {moving}, занято перекрёстков {busy}"
            ));
            session.send(Command::Speed(Speed::Normal));
            demo.go(Step::Next);
        }
        Step::Next => {
            // следующий груз в пути — этот повезём сами
            let Some(ship) = ships.iter().find(|s| s.to_city == active.id) else {
                return;
            };
            demo.ship = Some((ship.id, ship.lot.amount));
            demo.cash = game.company().cash;
            session.send(Command::Speed(Speed::Paused));
            if !walker.placed() {
                return;
            }
            let center = demo
                .plot
                .and_then(|p| crate::map::plot_center(&country.0, p));
            let c = center.unwrap_or_default();
            // улицы с четырёх сторон участка, издалека
            if demo.places.is_empty() {
                for far in [260.0, -260.0] {
                    demo.places.push(Vec2::new(c.x + 34.0, c.z + far));
                    demo.places.push(Vec2::new(c.x + far, c.z + 34.0));
                    demo.places.push(Vec2::new(c.x - 34.0, c.z + far));
                    demo.places.push(Vec2::new(c.x + far, c.z - 34.0));
                }
            }
            let p = demo.places[demo.tries as usize % demo.places.len()];
            session.send(Command::Teleport {
                city: active.id,
                x: p.x.into(),
                z: p.y.into(),
            });
            map.request_toggle = true;
            demo.go(Step::Drive);
        }
        Step::Drive => {
            let Some((ship, _)) = demo.ship else { return };
            if demo.since < 4.0 {
                return;
            }
            if demo.shots == 0 {
                // персонаж смотрит к получателю: туда же встанет грузовик
                let to = ride_target(demo, &country.0) - walker.body.pos;
                walker.facing = (-to.x).atan2(-to.z);
                map.select(demo.plot);
                press(&mut panel, &mut map, Action::Drive(ship));
                demo.shots = 1;
            } else if ride.truck.is_some() && demo.since > 6.0 {
                let step = if demo.refused {
                    Step::Ride
                } else {
                    Step::Refuse
                };
                shot(&mut commands, "7-wheel", false);
                demo.still = 0.0;
                demo.go(step);
            }
        }
        Step::Refuse => {
            if demo.shots == 0 && demo.since > 1.0 {
                refusal.0 = true;
                demo.shots = 1;
            } else if demo.shots == 1 && demo.since > 2.5 && game.driven().is_none() {
                let gone = ride.truck.is_none();
                report(&format!(
                    "отказ от поездки: грузовик убран — {gone}, груз в пути"
                ));
                demo.refused = true;
                shot(&mut commands, "8-refused", false);
                demo.go(Step::Next);
            }
        }
        Step::Ride => {
            let (id, _) = demo.ship.unwrap_or_default();
            if let Some(truck) = ride.truck {
                let c = ride_target(demo, &country.0);
                // прямо по своей улице до середины участка
                let along_x = truck_axis(&truck);
                let target = if along_x {
                    Vec3::new(c.x, 0.0, lane(truck.pos.z, truck.yaw, plan.half, true))
                } else {
                    Vec3::new(lane(truck.pos.x, truck.yaw, plan.half, false), 0.0, c.z)
                };
                walker.script = Some(Script {
                    target: Some(target),
                    ..default()
                });
                if demo.shots == 0 && demo.since > 3.0 {
                    shot(&mut commands, "9-ride", false);
                    demo.shots = 1;
                }
                demo.still = if truck.speed.abs() < 1.0 {
                    demo.still + time.delta_secs()
                } else {
                    0.0
                };
                if demo.still > 6.0 {
                    report(&format!("застрял в {}: другая улица", truck.pos));
                    walker.script = None;
                    session.send(Command::StopDrive);
                    demo.tries += 1;
                    demo.go(Step::Next);
                }
            } else if game.driven().is_none() && ships.iter().all(|s| s.id != id) {
                walker.script = None;
                let got = game.company().cash - demo.cash;
                report(&format!(
                    "груз доставлен самому: премия {}",
                    di_core::format::money(got)
                ));
                demo.go(Step::Exit);
            }
        }
        Step::Exit => {
            shot(&mut commands, "10-delivered", true);
            demo.exit = true;
        }
    }
}

fn ride_target(demo: &Demo, country: &di_core::Country) -> Vec3 {
    let center = demo.plot.and_then(|p| crate::map::plot_center(country, p));
    center.unwrap_or_default()
}

/// Едет ли грузовик вдоль X.
fn truck_axis(truck: &crate::person::drive::Truck) -> bool {
    truck.yaw.sin().abs() > 0.7
}

/// Правая полоса ближайшей линии сетки.
fn lane(v: f32, yaw: f32, half: f32, along_x: bool) -> f32 {
    let line = ((v + half) / 80.0).round() * 80.0 - half;
    let right = if along_x { -yaw.sin() } else { yaw.cos() };
    line + 2.05 * right.signum()
}
