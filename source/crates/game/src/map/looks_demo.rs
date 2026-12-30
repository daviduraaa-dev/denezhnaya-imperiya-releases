//! `--demo-looks`: проверка оформления запуском. В своей временной партии стоят магазин, завод, офис,
//! банк и жилой дом. Сценарий проходит кнопками панели, как игрок: каждый облик и каждое украшение
//! примеряет (снимок `try-…`, в партии при этом ничего не меняется), надевает, в конце снимает всё.
//! Затем каждый предмет снимается с улицы (`city-…`), каждая тема — в комнате (`room-…`), и партия
//! сохраняется и читается заново. Снимки — в `--shots`, итог — в `--out`.

use bevy::{prelude::*, tasks::TaskPool};
use di_core::{
    Building, BuildingId, Command, Country, Game, PlotId,
    buildings::CompanyStage,
    clock::Speed,
    cosmetics::{Decor, Look, Skin},
    save::{Slot, Store},
};
use di_game::lobby::saves_folder;

use super::{
    MapView,
    demo::{report, shot},
    panel::{self, Context, Line, Panel},
};
use crate::city::{
    CityAssets, GameCountry, TryOn,
    simulation::{Current, Session},
    stream::{ActiveCity, CityStage},
};
use crate::person::{PersonSystems, Walker};

const KINDS: [Building; 5] = [
    Building::Store,
    Building::Factory,
    Building::Office,
    Building::Bank,
    Building::Housing,
];
/// Сколько ждать, пока кусок города пересоберётся и здание допрыгает, с.
const SETTLE: f32 = 2.2;

pub struct DemoPlugin;

impl Plugin for DemoPlugin {
    fn build(&self, app: &mut App) {
        let given = |name: &str| std::env::args().any(|a| a == name);
        if (given("--demo-looks") || given("--film-looks"))
            && let Err(error) = prepare()
        {
            panic!("партия для проверки: {error}");
        }
        if given("--demo-looks") {
            app.add_systems(
                Update,
                run.after(PersonSystems)
                    .after(super::MapSystems)
                    .run_if(in_state(CityStage::Ready))
                    .run_if(resource_exists::<Session>),
            );
        }
    }
}

/// Партия с деньгами и пятью зданиями в столице — во временной папке проверок.
fn prepare() -> std::io::Result<()> {
    let country = Country::new(&TaskPool::new());
    let mut game = Game::new(&country, 14);
    let company = &mut game.world.companies[game.player.index()];
    company.cash = 1e9;
    company.stage = CompanyStage::Public;
    let city = country.city(di_core::CityId(0));
    let (cx, cz) = city.crossroads();
    let mut plots: Vec<_> = (0..city.plot_count())
        .map(|i| PlotId(city.first_plot.0 + i))
        .collect();
    let far = |&plot: &PlotId| {
        let (x, z) = city.plot_center(plot);
        (x - cx).hypot(z - cz)
    };
    plots.sort_by(|a, b| far(a).total_cmp(&far(b)));
    // снимок делается с юга: там не должно быть ни домов, ни эстакады
    let mut busy: Vec<(f64, f64)> = plots
        .iter()
        .filter(|&&p| {
            let site = country.site(p).map(|s| s.plot);
            site.is_some_and(|p| p.firm.is_some() || p.decor.is_some())
        })
        .map(|&p| city.plot_center(p))
        .collect();
    for kind in KINDS {
        let built = plots.iter().any(|&plot| {
            let (x, z) = city.plot_center(plot);
            let near = |&(bx, bz): &(f64, f64)| (bx - x).abs() < 1.0 && (bz - z).abs() < 150.0;
            if z < cz || busy.iter().any(near) {
                return false;
            }
            let build = Command::Build {
                plot,
                kind,
                style: 0,
            };
            let ok = game.apply(&country, build, Default::default()).is_ok();
            if ok {
                busy.push((x, z));
            }
            ok
        });
        assert!(built, "негде построить {kind:?}");
    }
    let homes = game.company().buildings.last().map(|b| b.id);
    for _ in 0..4 {
        let floor = Command::AddFloor(homes.unwrap_or(BuildingId(0)));
        let _ = game.apply(&country, floor, Default::default());
    }
    // прошлый месяц биржи, чтобы на табло были и рост, и падение
    for (i, listing) in (0u8..).zip(game.world.exchange.listings.values_mut()) {
        let before = listing.price * (0.96 + 0.02 * f64::from(i % 5));
        listing.history = vec![before, listing.price];
    }
    Store::new(saves_folder()).save(Slot::FIRST, &game, &country)
}

/// Один предмет на одном виде зданий.
#[derive(Clone, Copy, Debug)]
struct Case {
    kind: Building,
    look: Look,
}

impl Case {
    fn name(&self) -> String {
        let item = match (self.look.skin, self.look.decor) {
            (Some(Skin::Series(s)), _) => s.key(),
            (Some(Skin::Premium(p)), _) => p.key(),
            (None, Some(d)) => d.key(),
            (None, None) => "plain",
        };
        format!("{}-{item}", self.kind.key())
    }
}

fn cases() -> Vec<Case> {
    let skins = KINDS[..4].iter().flat_map(|&kind| {
        Skin::all_for(kind).map(move |skin| Case {
            kind,
            look: Look {
                skin: Some(skin),
                decor: None,
            },
        })
    });
    let decor = Decor::ALL.iter().map(|&decor| Case {
        kind: Building::Housing,
        look: Look {
            skin: None,
            decor: Some(decor),
        },
    });
    skins.chain(decor).collect()
}

#[derive(Default, Debug, Clone, Copy, PartialEq)]
enum Step {
    #[default]
    Start,
    Try,
    Tried,
    Worn,
    Undress,
    Bare,
    City,
    Enter,
    Room,
    Save,
    Load,
    Exit,
}

#[derive(Default)]
struct Demo {
    step: Step,
    case: usize,
    since: f32,
    shot: bool,
    /// Худший кадр без снимков экрана, мс, и сколько кадров было дольше 33 мс.
    worst: f32,
    long: u32,
    after_shot: u32,
    failed: u32,
}

impl Demo {
    fn go(&mut self, step: Step) {
        (self.step, self.since, self.shot) = (step, 0.0, false);
    }

    fn check(&mut self, ok: bool, what: &str) {
        if !ok {
            self.failed += 1;
            report(&format!("ОШИБКА: {what}"));
        }
    }

    fn picture(&mut self, commands: &mut Commands, name: &str) {
        shot(commands, name, false);
        self.shot = true;
        self.after_shot = 0;
    }
}

#[allow(clippy::too_many_arguments)]
fn run(
    mut commands: Commands,
    mut demo: Local<Demo>,
    time: Res<Time<Real>>,
    (mut map, mut panel, walker): (ResMut<MapView>, ResMut<Panel>, Res<Walker>),
    mut camera: Single<&mut Transform, With<Camera3d>>,
    (current, country, assets): (Res<Current>, Res<GameCountry>, Res<CityAssets>),
    (active, session, tried): (Res<ActiveCity>, Res<Session>, Res<TryOn>),
) {
    let demo = &mut *demo;
    let (Some(snapshot), Some(_)) = (&current.0, &active.plan) else {
        return;
    };
    let game = &snapshot.game;
    demo.since += time.delta_secs();
    demo.after_shot += 1;
    if demo.after_shot > 12 && demo.step != Step::Start {
        let ms = time.delta_secs() * 1000.0;
        demo.worst = demo.worst.max(ms);
        if ms > 33.0 {
            demo.long += 1;
            let (step, case) = (demo.step, demo.case + 1);
            report(&format!("долгий кадр {ms:.0} мс: {step:?}, предмет {case}"));
        }
    }
    if demo.since > 30.0 {
        report(&format!("ОШИБКА: шаг {:?} не закончился", demo.step));
        shot(&mut commands, "fail", true);
        demo.since = f32::MIN;
        return;
    }
    let cases = cases();
    let house = |kind: Building| {
        let all = &game.company().buildings;
        all.iter().find(|b| b.kind == kind).map(|b| (b.id, b.plot))
    };
    let worn = |kind: Building| game.looks.0[kind.index()];
    // нажать кнопку панели, какой её видит игрок
    let press = |panel: &mut Panel, map: &mut MapView, plot: PlotId, words: &str| {
        let cx = Context {
            country: &country.0,
            game,
            catalog: &assets.catalog,
            plot,
        };
        let wanted = crate::windows::demo::Wanted::new(words);
        let action = panel::contents(&cx, panel)
            .into_iter()
            .find_map(|l| match l {
                Line::Button(text, action, _) if wanted.within(&text) => Some(action),
                _ => None,
            });
        let found = action.is_some();
        if let Some(action) = action {
            let count = |k: Building| assets.catalog.for_building(k.key()).len();
            panel::act(action, panel, map, count, |c| session.send(c));
        }
        found
    };
    let wear = |case: &Case| {
        session.send(Command::Wear(Some(case.kind), case.look.skin));
        session.send(Command::Decorate(Some(case.kind), case.look.decor));
    };
    let case = cases.get(demo.case).copied();
    let spot = case.and_then(|c| {
        let (id, plot) = house(c.kind)?;
        Some((id, plot, super::plot_center(&country.0, plot)?))
    });
    match demo.step {
        Step::Start => {
            if demo.since > 2.0 && map.active {
                // окно события закрыло бы здание
                session.send(Command::Speed(Speed::Paused));
                demo.go(Step::Try);
            }
        }
        Step::Try => {
            let (Some(case), Some((_, plot, center))) = (case, spot) else {
                demo.go(Step::Undress);
                return;
            };
            map.focus = Vec2::new(center.x, center.z - 10.0);
            map.height = 120.0;
            if map.selected != Some(plot) {
                map.select(Some(plot));
                return;
            }
            // панель сама закрывает оформление, когда выбрана другая клетка
            if demo.since < 0.4 {
                return;
            }
            if panel.fitting.is_none() {
                demo.check(
                    press(&mut panel, &mut map, plot, "Оформление"),
                    "нет кнопки «Оформление»",
                );
            }
            let (skin, decor) = (case.look.skin, case.look.decor);
            for name in [
                skin.map_or("Обычный облик", |s| s.name().ru()),
                decor.map_or("Без украшения", |d| d.def().name.ru()),
            ] {
                let ok = press(&mut panel, &mut map, plot, name);
                demo.check(ok, &format!("нет кнопки «{name}»"));
            }
            demo.go(Step::Tried);
        }
        Step::Tried => {
            let (Some(case), Some((_, plot, _))) = (case, spot) else {
                return;
            };
            if demo.since > SETTLE && !demo.shot {
                demo.check(
                    tried.0 == Some((plot, case.look)),
                    &format!("{}: не примерилось", case.name()),
                );
                demo.check(
                    worn(case.kind) != case.look,
                    &format!("{}: примерка изменила партию", case.name()),
                );
                let name = format!("try-{:02}-{}", demo.case + 1, case.name());
                demo.picture(&mut commands, &name);
            } else if demo.shot && demo.since > SETTLE + 0.3 {
                let ok = press(&mut panel, &mut map, plot, "Надеть на все здания");
                demo.check(ok, "нет кнопки «Надеть»");
                demo.go(Step::Worn);
            }
        }
        Step::Worn => {
            if let Some(case) = case
                && worn(case.kind) == case.look
            {
                demo.case += 1;
                demo.go(Step::Try);
            }
        }
        Step::Undress => {
            report(&format!("примерено и надето предметов: {}", demo.case));
            let Some((_, plot)) = house(Building::Housing) else {
                return;
            };
            for words in ["Обычный облик", "Без украшения", "на всех видах"]
            {
                let ok = press(&mut panel, &mut map, plot, words);
                demo.check(ok, &format!("нет кнопки «{words}»"));
            }
            demo.go(Step::Bare);
        }
        Step::Bare => {
            if game.looks == default() {
                report("всё снято со всех зданий");
                map.request_toggle = true;
                demo.case = 0;
                demo.go(Step::City);
            }
        }
        Step::City => {
            let (Some(case), Some((_, _, center))) = (case, spot) else {
                demo.case = 0;
                demo.go(Step::Enter);
                return;
            };
            let from = center + Vec3::new(20.0, 34.0, 62.0);
            **camera = Transform::from_translation(from)
                .looking_at(center + Vec3::new(0.0, 16.0, 0.0), Vec3::Y);
            if worn(case.kind) != case.look {
                if demo.since < 0.05 {
                    wear(&case);
                }
            } else if demo.since > SETTLE && !demo.shot {
                let name = format!("city-{:02}-{}", demo.case + 1, case.name());
                demo.picture(&mut commands, &name);
            } else if demo.shot && demo.since > SETTLE + 0.3 {
                demo.case += 1;
                demo.go(Step::City);
            }
        }
        Step::Enter | Step::Room => {
            let (Some(case), Some((id, ..))) = (case.filter(|c| c.look.skin.is_some()), spot)
            else {
                demo.go(Step::Save);
                return;
            };
            if demo.step == Step::Enter {
                session.send(Command::Enter(id));
                wear(&case);
                demo.go(Step::Room);
                return;
            }
            let Some(inside) = walker.inside.filter(|i| i.building == id) else {
                return;
            };
            let k = inside.kind.dims();
            // из правого переднего угла: видны задняя и левая стены
            let from = inside.origin + Vec3::new(k.w * 0.42, k.h * 0.72, k.d * 0.44);
            let to = inside.origin + Vec3::new(-k.w * 0.3, k.h * 0.32, -k.d * 0.2);
            **camera = Transform::from_translation(from).looking_at(to, Vec3::Y);
            if demo.since > SETTLE && !demo.shot {
                demo.check(worn(case.kind) == case.look, "облик комнаты не тот");
                let name = format!("room-{:02}-{}", demo.case + 1, case.name());
                demo.picture(&mut commands, &name);
            } else if demo.shot && demo.since > SETTLE + 0.3 {
                demo.case += 1;
                demo.go(Step::Enter);
            }
        }
        Step::Save => {
            demo.go(Step::Load);
            if let Err(error) = session.save() {
                demo.check(false, &error.to_string());
            }
        }
        Step::Load => {
            if demo.since < 2.0 {
                return;
            }
            let loaded = Store::new(saves_folder()).load(Slot::FIRST, &country.0);
            let same = matches!(&loaded, Ok(Some(l)) if l.game.looks == game.looks);
            demo.check(same, "оформление не сохранилось");
            demo.check(game.looks != default(), "сохранять было нечего");
            report("партия сохранена и прочитана: оформление то же");
            report(&format!(
                "худший кадр без снимков экрана {:.1} мс, дольше 33 мс: {}",
                demo.worst, demo.long
            ));
            report(&if demo.failed == 0 {
                "проверка оформления пройдена".into()
            } else {
                format!("ОШИБОК: {}", demo.failed)
            });
            shot(&mut commands, "end", true);
            demo.go(Step::Exit);
        }
        Step::Exit => {}
    }
}
