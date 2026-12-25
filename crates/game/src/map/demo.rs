//! `--demo-store`: проверка задачи 08 запуском. С пустой клетки столицы через панель карты строится
//! «Продуктовый магазин» по шаблону, время идёт на ×8, и прогон ждёт первой продажи. По пути
//! снимаются кадры: выбранная клетка, макет, магазин с продажей; затем двойной щелчок мышью
//! по магазину должен закрыть карту и привести персонажа внутрь. Итог — в `--out файл`.
//! Партия пишется во временную папку, а не в `saves`.

use bevy::window::PrimaryWindow;
use bevy::{
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk},
};
use di_core::{
    Building, Command, PlotId, UnitKind, clock::Speed, command::Location, templates::Template,
};

use super::{
    MapView,
    panel::{self, Act, Action, Context, Line, Panel},
};
use crate::city::{
    CityAssets, GameCountry, arg,
    simulation::{Current, Session},
    stream::{ActiveCity, CityStage},
};

const TEMPLATE: &str = "grocery";
/// Сколько ждать, пока макет и кадры успеют показаться, с.
const PAUSE: f32 = 2.0;

pub struct DemoPlugin;

impl Plugin for DemoPlugin {
    fn build(&self, app: &mut App) {
        if std::env::args().any(|a| a == "--demo-store") {
            app.init_resource::<Clicks>().add_systems(
                Update,
                (
                    press.before(super::MapSystems),
                    run.after(super::MapSystems)
                        .run_if(in_state(CityStage::Ready))
                        .run_if(resource_exists::<Session>),
                ),
            );
        }
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq)]
enum Step {
    #[default]
    Choose,
    Pick,
    /// Снимок списка снят — выбрать шаблон.
    Template,
    Mockup,
    Build,
    Wait,
    Done,
    Click,
    Inside,
    /// Последний снимок снят, программа выходит.
    Exit,
}

#[derive(Default)]
struct Demo {
    step: Step,
    since: f32,
    plot: Option<PlotId>,
    built_day: u32,
}

pub(crate) fn report(text: &str) {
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

pub(crate) fn shot(commands: &mut Commands, name: &str, exit: bool) {
    let folder = arg("--shots").unwrap_or_else(|| "screenshots".into());
    let _ = std::fs::create_dir_all(&folder);
    let mut shot = commands.spawn(Screenshot::primary_window());
    shot.observe(save_to_disk(format!("{folder}/{name}.png")));
    if exit {
        shot.observe(
            |_: On<ScreenshotCaptured>, mut out: MessageWriter<AppExit>| {
                out.write(AppExit::Success);
            },
        );
    }
}

/// Сколько кадров ещё нажимать левую кнопку: нажать, отпустить, нажать, отпустить.
#[derive(Resource, Default)]
struct Clicks(u8);

fn press(mut clicks: ResMut<Clicks>, mut buttons: ResMut<ButtonInput<MouseButton>>) {
    if clicks.0 == 0 {
        return;
    }
    if clicks.0.is_multiple_of(2) {
        buttons.press(MouseButton::Left);
    } else {
        buttons.release(MouseButton::Left);
    }
    clicks.0 -= 1;
}

#[allow(clippy::too_many_arguments)]
fn run(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut demo: Local<Demo>,
    mut map: ResMut<MapView>,
    mut panel: ResMut<Panel>,
    current: Res<Current>,
    country: Res<GameCountry>,
    assets: Res<CityAssets>,
    active: Res<ActiveCity>,
    session: Res<Session>,
    mut clicks: ResMut<Clicks>,
    mut window: Single<&mut Window, With<PrimaryWindow>>,
) {
    let Some(snapshot) = &current.0 else { return };
    let game = &snapshot.game;
    demo.since += time.delta_secs();
    let send = |c: Command| session.send(c);
    let count = |k: Building| assets.catalog.for_building(k.key()).len();
    match demo.step {
        Step::Choose => {
            if demo.since < PAUSE || !map.active {
                return;
            }
            let Some(plot) = free_plot(&country.0, game, active.id) else {
                report("нет свободной клетки для магазина");
                commands.write_message(AppExit::error());
                return;
            };
            let center = super::plot_center(&country.0, plot).unwrap_or_default();
            map.focus = Vec2::new(center.x, center.z);
            map.height = 300.0;
            map.select(Some(plot));
            demo.plot = Some(plot);
            demo.step = Step::Pick;
            demo.since = 0.0;
        }
        Step::Pick => {
            if demo.since > PAUSE {
                // кадр берётся в конце кадра: выбирать шаблон — уже после снимка
                shot(&mut commands, "1-cell", false);
                demo.step = Step::Template;
                demo.since = 0.0;
            }
        }
        Step::Template => {
            if demo.since < 0.5 {
                return;
            }
            let Some(plot) = demo.plot else { return };
            let cx = Context {
                country: &country.0,
                game,
                catalog: &assets.catalog,
                plot,
            };
            // кнопка шаблона — из той же панели, что видит игрок
            let pick = panel::contents(&cx, &panel)
                .into_iter()
                .find_map(|l| match l {
                    Line::Button(_, Action::Pick(p), _) if p.act == Act::Template(TEMPLATE) => {
                        Some(p)
                    }
                    _ => None,
                });
            let Some(pick) = pick else {
                report("в панели нет шаблона магазина");
                commands.write_message(AppExit::error());
                return;
            };
            act(Action::Pick(pick), &mut panel, &mut map, count, send);
            act(Action::Turn(1), &mut panel, &mut map, count, send);
            demo.step = Step::Mockup;
            demo.since = 0.0;
        }
        Step::Mockup => {
            if demo.since > PAUSE {
                shot(&mut commands, "2-mockup", false);
                demo.step = Step::Build;
                demo.since = 0.0;
            }
        }
        Step::Build => {
            if demo.since > 0.5 {
                act(Action::Confirm, &mut panel, &mut map, count, send);
                send(Command::Speed(Speed::Octuple));
                demo.built_day = game.world.cities.day;
                let cost = Template::by_key(TEMPLATE).map_or(0.0, |t| {
                    let price = country.0.site(demo.plot.unwrap()).unwrap().plot.price;
                    panel::template_cost(t, price)
                });
                report(&format!(
                    "день {}: магазин по шаблону на клетке #{} за {}",
                    demo.built_day,
                    demo.plot.unwrap().0 + 1,
                    di_core::format::money(cost)
                ));
                demo.step = Step::Wait;
                demo.since = 0.0;
            }
        }
        Step::Wait => {
            let company = game.company();
            let store = company
                .buildings
                .iter()
                .find(|b| Some(b.plot) == demo.plot && !b.stored);
            let sold: f64 = store.map_or(0.0, |b| {
                b.units()
                    .filter(|(_, u)| u.kind == UnitKind::Retail)
                    .map(|(_, u)| u.report.sold)
                    .sum()
            });
            if sold > 0.0 {
                report(&format!(
                    "день {}: первая продажа, продано {sold:.0} ед. за день; через {} дн. после постройки, деньги {}",
                    game.world.cities.day,
                    game.world.cities.day - demo.built_day,
                    di_core::format::money(company.cash),
                ));
                demo.step = Step::Done;
                demo.since = 0.0;
            } else if demo.since > 180.0 {
                report("за 3 минуты продаж не было");
                commands.write_message(AppExit::error());
                demo.step = Step::Exit;
                demo.since = -1e9;
            }
        }
        Step::Done => {
            if demo.since > PAUSE {
                send(Command::Speed(Speed::Paused));
                shot(&mut commands, "3-first-sale", false);
                demo.step = Step::Click;
                demo.since = 0.0;
            }
        }
        Step::Click => {
            // магазин под серединой экрана: камера карты смотрит на выбранную клетку
            if demo.since > 1.0 && clicks.0 == 0 {
                let size = window.size();
                window.set_cursor_position(Some(size / 2.0));
                clicks.0 = 4;
                demo.step = Step::Inside;
                demo.since = 0.0;
            }
        }
        Step::Inside => {
            let store = game
                .company()
                .buildings
                .iter()
                .find(|b| Some(b.plot) == demo.plot);
            let inside = matches!(game.location, Location::Inside { building, .. } if Some(building) == store.map(|b| b.id));
            if inside && !map.active {
                report("двойной щелчок по магазину: персонаж внутри, карта закрыта");
                demo.step = Step::Exit;
                demo.since = 0.0;
            } else if demo.since > 10.0 {
                report("двойной щелчок не привёл в магазин");
                commands.write_message(AppExit::error());
                demo.step = Step::Exit;
                demo.since = -1e9;
            }
        }
        Step::Exit => {
            if demo.since > PAUSE {
                shot(&mut commands, "4-inside", true);
                demo.since = -1e9;
            }
        }
    }
}

fn act(
    action: Action,
    panel: &mut Panel,
    map: &mut MapView,
    count: impl Fn(Building) -> usize,
    send: impl FnMut(Command),
) {
    panel::act(action, panel, map, count, send);
}

/// Свободная городская клетка поближе к центру, где магазин по карману.
pub(crate) fn free_plot(
    country: &di_core::Country,
    game: &di_core::Game,
    id: di_core::CityId,
) -> Option<PlotId> {
    let city = country.city(id);
    let template = Template::by_key(TEMPLATE)?;
    let (cx, cz) = city.crossroads();
    let mut plots: Vec<_> = (0..city.plot_count())
        .map(|i| PlotId(city.first_plot.0 + i))
        .filter_map(|plot| {
            let site = country.site(plot)?;
            let p = site.plot;
            let free = !p.water && p.firm.is_none() && p.decor.is_none() && p.zone.def().urban;
            let cheap = panel::template_cost(template, p.price) < game.company().cash;
            let ok = di_core::rules::can_build(country, game.company(), plot, Building::Store);
            (free && cheap && ok.is_ok()).then(|| {
                let (x, z) = city.plot_center(plot);
                ((x - cx).hypot(z - cz), plot)
            })
        })
        .collect();
    plots.sort_by(|a, b| a.0.total_cmp(&b.0));
    plots.first().map(|&(_, plot)| plot)
}
