//! Карта без окна: панель клетки, действия и выбор клетки лучом.

use std::{sync::Arc, time::Duration};

use bevy::{math::Vec3, tasks::TaskPool};
use di_core::{Building, CityId, Command, Country, Game, PlotId, UnitKind};

use super::{
    MapView,
    panel::{self, Act, Action, Context, Line, Panel, Picker},
    pick::Heights,
};
use crate::city::{catalog::of_project as catalog, chunk::Overrides, plan::CityPlan};

fn country() -> Country {
    Country::new(&TaskPool::new())
}

fn lines(country: &Country, game: &Game, plot: PlotId, panel: &Panel) -> Vec<Line> {
    let catalog = catalog();
    let cx = Context {
        country,
        game,
        catalog: &catalog,
        plot,
    };
    panel::contents(&cx, panel)
}

/// Свободная городская клетка столицы, где магазин по карману.
fn free_plot(country: &Country, game: &Game) -> PlotId {
    let city = country.city(CityId(0));
    (0..city.plot_count())
        .map(|i| PlotId(city.first_plot.0 + i))
        .find(|&plot| {
            let p = country.site(plot).unwrap().plot;
            !p.water
                && p.firm.is_none()
                && p.decor.is_none()
                && p.zone.def().urban
                && p.price < game.company().cash / 3.0
        })
        .expect("в столице есть пустой участок")
}

fn template_pick(lines: &[Line], key: &'static str) -> Option<Picker> {
    lines.iter().find_map(|l| match l {
        Line::Button(_, Action::Pick(p), _) if p.act == Act::Template(key) => Some(p.clone()),
        _ => None,
    })
}

fn count(kind: Building) -> usize {
    usize::from(kind.style_count())
}

/// Готово, когда: с пустой клетки строится магазин по шаблону и через несколько дней что-то продано.
#[test]
fn store_from_template_sells() {
    let pool = TaskPool::new();
    let country = country();
    let mut game = Game::new(&country, 7);
    let plot = free_plot(&country, &game);
    let mut map = MapView::new(true);
    map.select(Some(plot));
    let mut panel = Panel::default();

    let shown = lines(&country, &game, plot, &panel);
    assert!(matches!(&shown[0], Line::Title(t) if t == "Свободная клетка"));
    let pick = template_pick(&shown, "grocery").expect("шаблон магазина в панели");
    let mut sent = Vec::new();
    panel::act(Action::Pick(pick), &mut panel, &mut map, count, |c| {
        sent.push(c)
    });
    panel::act(Action::Turn(-1), &mut panel, &mut map, count, |c| {
        sent.push(c)
    });
    let picker = lines(&country, &game, plot, &panel);
    assert!(matches!(&picker[0], Line::Title(t) if t == "Вид здания"));
    assert!(
        picker
            .iter()
            .any(|l| matches!(l, Line::Text(t) if t.contains("3 из 3")))
    );
    panel::act(Action::Confirm, &mut panel, &mut map, count, |c| {
        sent.push(c)
    });
    let [
        Command::BuildTemplate {
            plot: at,
            key,
            style,
        },
    ] = &sent[..]
    else {
        panic!("ожидалась одна команда стройки: {sent:?}");
    };
    assert_eq!((*at, key.as_str(), *style), (plot, "grocery", 2));
    assert!(panel.picker.is_none());

    let reply = game.apply(&country, sent.remove(0), Duration::ZERO);
    assert!(reply.is_ok(), "{reply:?}");
    let shown = lines(&country, &game, plot, &panel);
    assert!(matches!(&shown[0], Line::Title(t) if t == "Магазин"));

    let sold = |game: &Game| -> f64 {
        let b = game
            .company()
            .buildings
            .iter()
            .find(|b| b.plot == plot)
            .unwrap();
        b.units()
            .filter(|(_, u)| u.kind == UnitKind::Retail)
            .map(|(_, u)| u.report.sold)
            .sum()
    };
    let mut days = 0;
    while sold(&game) == 0.0 {
        game.run_day(&country, &pool);
        days += 1;
        assert!(days < 30, "за 30 дней ни одной продажи");
    }
}

#[test]
fn demolish_asks_twice_and_style_turns_around() {
    let country = country();
    let mut game = Game::new(&country, 7);
    let plot = free_plot(&country, &game);
    game.apply(
        &country,
        Command::Build {
            plot,
            kind: Building::Store,
            style: 0,
        },
        Duration::ZERO,
    )
    .unwrap();
    let id = game.company().buildings[0].id;
    let mut map = MapView::new(true);
    map.select(Some(plot));
    let mut panel = Panel::default();
    let mut sent = Vec::new();

    let shown = lines(&country, &game, plot, &panel);
    let change = shown.iter().find_map(|l| match l {
        Line::Button(_, Action::Pick(p), _) if p.act == Act::SetStyle(id) => Some(p.clone()),
        _ => None,
    });
    panel::act(
        Action::Pick(change.unwrap()),
        &mut panel,
        &mut map,
        count,
        |c| sent.push(c),
    );
    panel::act(Action::Turn(-1), &mut panel, &mut map, count, |c| {
        sent.push(c)
    });
    assert_eq!(
        panel.picker.as_ref().unwrap().index,
        2,
        "с первого вида назад — последний"
    );
    panel::act(Action::Cancel, &mut panel, &mut map, count, |c| {
        sent.push(c)
    });
    assert!(sent.is_empty());

    panel::act(Action::Demolish(id), &mut panel, &mut map, count, |c| {
        sent.push(c)
    });
    assert!(sent.is_empty(), "первое нажатие только спрашивает");
    let asked = lines(&country, &game, plot, &panel);
    assert!(
        asked
            .iter()
            .any(|l| matches!(l, Line::Button(t, ..) if t.starts_with("Точно снести")))
    );
    panel::act(Action::Demolish(id), &mut panel, &mut map, count, |c| {
        sent.push(c)
    });
    assert!(matches!(sent[..], [Command::Demolish(b)] if b == id));
}

#[test]
fn water_and_hidden_deposits() {
    let country = country();
    let mut game = Game::new(&country, 7);
    // шахта — пустое здание отрасли «Добыча и лес»
    let mut panel = Panel::default();
    panel.tab = panel::Tab::Build;
    panel.sector = crate::map::sector::Sector::Resources;
    let water = (0..country.plot_count())
        .map(PlotId)
        .find(|&p| country.site(p).unwrap().plot.water)
        .unwrap();
    let shown = lines(&country, &game, water, &panel);
    assert!(matches!(&shown[0], Line::Title(t) if t == "Вода"));
    assert!(!shown.iter().any(|l| matches!(l, Line::Button(..))));

    let deposit = (0..country.deposits.len() as u16)
        .map(di_core::DepositId)
        .find(|&d| country.deposit(d).hidden && country.deposit_plot(d).is_some())
        .unwrap();
    let plot = country.deposit_plot(deposit).unwrap();
    let mine = |lines: &[Line]| {
        lines.iter().any(|l| match l {
            Line::Button(_, Action::Pick(p), _) => {
                matches!(p.kind, Building::Mine | Building::OilWell)
            }
            _ => false,
        })
    };
    let mut land = Panel::default();
    land.tab = panel::Tab::Land;
    let hidden = lines(&country, &game, plot, &panel);
    assert!(!mine(&hidden));
    assert!(
        !hidden
            .iter()
            .any(|l| matches!(l, Line::Text(t) if t.contains("месторождение")))
    );
    let hidden_land = lines(&country, &game, plot, &land);
    assert!(
        !hidden_land
            .iter()
            .any(|l| matches!(l, Line::Text(t) if t.starts_with("Недра")))
    );

    let city = country.deposit(deposit).city;
    let marked = |game: &Game, layer| {
        let marks = super::overlay::marks(&country, game, city, layer);
        let mark = marks.into_iter().find(|m| m.0 == deposit);
        mark.map(|m| m.1)
    };
    assert_eq!((marked(&game, true), marked(&game, false)), (None, None));

    // разведка нашла месторождение
    let player = game.player.index();
    game.world.companies[player].discovered.push(deposit);
    assert!(marked(&game, false).unwrap().ends_with("(разведано)"));
    assert!(marked(&game, true).unwrap().contains("запас"));
    // на карте и в панели — остаток после снесённой шахты
    game.world.companies[player]
        .reserves
        .push((deposit, 1234.5));
    assert!(marked(&game, true).unwrap().ends_with("запас 1 234"));
    let left = lines(&country, &game, plot, &land);
    assert!(
        left.iter()
            .any(|l| matches!(l, Line::Text(t) if t.ends_with("запас 1234")))
    );
    assert!(mine(&lines(&country, &game, plot, &panel)));
    let found = lines(&country, &game, plot, &land);
    assert!(
        found
            .iter()
            .any(|l| matches!(l, Line::Text(t) if t.starts_with("Недра")))
    );
}

/// Слой «Недра» показывает все открытые залежи города и ни одной ненайденной.
#[test]
fn deposits_layer_lists_only_known_ones() {
    let country = country();
    let game = Game::new(&country, 7);
    let mut listed = 0;
    for city in country.city_ids() {
        assert!(super::overlay::marks(&country, &game, city, false).is_empty());
        for (id, _) in super::overlay::marks(&country, &game, city, true) {
            let deposit = country.deposit(id);
            assert!(!deposit.hidden && deposit.city == city);
            listed += 1;
        }
    }
    let mut map = MapView::new(true);
    let layer = Action::Layer(super::Layer::Deposits);
    panel::act(layer, &mut Panel::default(), &mut map, count, |_| {});
    assert_eq!(map.layer, super::Layer::Deposits, "клетка не выбрана");
    let open = country.deposits.iter().filter(|d| !d.hidden).count();
    assert!(open > 0 && open < country.deposits.len());
    assert_eq!(listed, open);
}

/// Луч к крыше высокого дома выбирает этот дом, а не клетку за ним.
#[test]
fn ray_stops_at_the_roof() {
    let (country, catalog) = (country(), catalog());
    let plan = Arc::new(CityPlan::new(&country, &catalog, CityId(0)));
    let overrides = Arc::new(Overrides::new());
    let mut heights = Heights::default();
    heights.update(&plan, &overrides, &catalog);
    let (cell, top) = heights
        .tops
        .iter()
        .copied()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap();
    assert!(top > 60.0, "в столице есть высотки: {top}");
    let city = country.city(CityId(0));
    let tower = PlotId(city.first_plot.0 + cell as u32);
    let (x, z) = city.plot_center(tower);
    let roof = Vec3::new(x as f32, top - 1.0, z as f32);
    // камера карты: на 700 выше и на 245 южнее
    let eye = roof + Vec3::new(0.0, 700.0, 245.0);
    let hit = heights.hit(&plan, eye, (roof - eye).normalize()).unwrap();
    let picked = city.plot_under(f64::from(hit.x), f64::from(hit.z));
    assert_eq!(picked, Some(tower));
    // прямо вниз на пустой участок — земля этой клетки
    let free = free_plot(&country, &Game::new(&country, 1));
    let (fx, fz) = city.plot_center(free);
    let down = heights
        .hit(&plan, Vec3::new(fx as f32, 500.0, fz as f32), Vec3::NEG_Y)
        .unwrap();
    assert_eq!(
        city.plot_under(f64::from(down.x), f64::from(down.z)),
        Some(free)
    );
}

/// Счётчики отраслей учитывают правила строительства до разбиения на страницы.
#[test]
fn sector_counts_come_before_paging() {
    use crate::map::sector::Sector;
    let country = country();
    let game = Game::new(&country, 7);
    let plot = free_plot(&country, &game);
    let picks = |panel: &Panel| {
        let shown = lines(&country, &game, plot, panel);
        let index = Sector::LIST
            .iter()
            .position(|&(s, _)| s == panel.sector)
            .unwrap();
        let total = shown
            .iter()
            .find_map(|l| match l {
                Line::Filters(c) => Some(c[index].1),
                _ => None,
            })
            .unwrap_or(0);
        let list: Vec<Picker> = shown
            .into_iter()
            .filter_map(|l| match l {
                Line::Button(_, Action::Pick(p), _) => Some(p),
                _ => None,
            })
            .collect();
        (total, list)
    };
    let mut panel = Panel::default();
    panel.sector = Sector::Industry;
    let (total, first) = picks(&panel);
    assert!(total > panel::PAGE && first.len() == panel::PAGE);
    panel.page = 1;
    let (_, next) = picks(&panel);
    assert!(!next.is_empty() && next.iter().all(|p| !first.contains(p)));
    panel.page = 0;
    panel.sector = Sector::Health;
    let (total, health) = picks(&panel);
    assert_eq!((total, health.len()), (4, 4));
    panel.tab = panel::Tab::Build;
    let kinds: Vec<_> = picks(&panel).1.iter().map(|p| p.kind).collect();
    assert_eq!(kinds, [Building::Pharmacy, Building::Clinic]);
    panel.tab = panel::Tab::Land;
    let land = lines(&country, &game, plot, &panel);
    assert!(!land.iter().any(|l| matches!(l, Line::Filters(_))));
}

/// Панель транспортной компании: приём заказов, поля тарифов и пределы экономики.
#[test]
fn fleet_tariffs_in_the_building_panel() {
    use di_core::{command::UnitAction, finance::TariffPart};
    let country = country();
    let mut game = Game::new(&country, 7);
    let plot = free_plot(&country, &game);
    let build = Command::BuildTemplate {
        plot,
        key: "logistics_co".into(),
        style: 0,
    };
    game.apply(&country, build, Duration::ZERO).unwrap();
    let panel = Panel::default();
    let shown = lines(&country, &game, plot, &panel);
    let fields: Vec<_> = shown
        .iter()
        .filter_map(|l| match l {
            Line::Field(_, _, value) => Some(value.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(fields, ["0.5", "0.01"]);
    let (at, open) = shown
        .iter()
        .find_map(|l| match l {
            Line::Button(_, Action::OpenFleet(at, open), _) => Some((*at, *open)),
            _ => None,
        })
        .unwrap();
    assert!(open, "кнопка предлагает начать приём заказов");

    let mut map = MapView::new(true);
    map.select(Some(plot));
    let mut sent = Vec::new();
    panel::act(
        Action::OpenFleet(at, open),
        &mut Panel::default(),
        &mut map,
        count,
        |c| sent.push(c),
    );
    sent.push(Command::Unit(at, UnitAction::Tariff(TariffPart::Km, 1.25)));
    for command in sent {
        game.apply(&country, command, Duration::ZERO).unwrap();
    }
    let rental = game.company().unit(at).unwrap().rental;
    assert!(rental.open && rental.per_km == 1.25);
    let over = Command::Unit(at, UnitAction::Tariff(TariffPart::Kg, 1.5));
    let refused = game.apply(&country, over, Duration::ZERO).unwrap_err();
    assert_eq!(refused, "Тариф — от 0 до 1");
}

/// Закупка: список перевозчиков, выбор, груз в пути с ценой и сроком, поездка и отказ.
#[test]
fn deliveries_in_the_building_panel() {
    let pool = TaskPool::new();
    let country = country();
    let mut game = Game::new(&country, 7);
    let plot = free_plot(&country, &game);
    let build = Command::BuildTemplate {
        plot,
        key: "grocery".into(),
        style: 0,
    };
    game.apply(&country, build, Duration::ZERO).unwrap();
    let (mut map, mut panel) = (MapView::new(true), Panel::default());
    map.select(Some(plot));
    let press = |game: &mut Game, panel: &mut Panel, map: &mut MapView, action| {
        let mut sent = Vec::new();
        panel::act(action, panel, map, count, |c| sent.push(c));
        for command in sent {
            game.apply(&country, command, Duration::ZERO).unwrap();
        }
    };
    let button = |lines: &[Line], words: &str| {
        lines.iter().find_map(|l| match l {
            Line::Button(text, action, _) if text.contains(words) => Some(action.clone()),
            _ => None,
        })
    };
    let shown = lines(&country, &game, plot, &panel);
    let open = button(&shown, "Перевозчик: ").unwrap();
    let Action::Carriers(at) = open else {
        panic!("{open:?}");
    };
    press(&mut game, &mut panel, &mut map, open);
    let hauliers = &country.city(CityId(0)).hauliers;
    let shown = lines(&country, &game, plot, &panel);
    for h in hauliers {
        assert!(
            button(&shown, &h.name.to_string()).is_some(),
            "нет {}",
            h.name
        );
    }
    let chosen = hauliers.last().unwrap();
    press(
        &mut game,
        &mut panel,
        &mut map,
        Action::Carrier(at, chosen.haulier.id),
    );
    assert_eq!(
        game.company().unit(at).unwrap().carrier,
        Some(chosen.haulier.id)
    );
    let shown = lines(&country, &game, plot, &panel);
    assert!(button(&shown, &format!("Перевозчик: {}", chosen.name)).is_some());
    assert!(button(&shown, "• ").is_none(), "после выбора список закрыт");

    // поставщик в другом городе — груз едет
    let product = game.company().unit(at).unwrap().product.unwrap();
    let far = |id: di_core::FirmId| {
        let firm = country.firm(id);
        firm.offer(product).is_some() && country.city_of(country.firm_plot(id)) != Some(CityId(0))
    };
    let firm = (0..country.firms.len() as u16)
        .map(di_core::FirmId)
        .find(|&id| far(id))
        .unwrap();
    for action in [
        di_core::command::UnitAction::ClearSources,
        di_core::command::UnitAction::AddSource(di_core::Source::Firm(firm)),
    ] {
        game.apply(&country, Command::Unit(at, action), Duration::ZERO)
            .unwrap();
    }
    for _ in 0..60 {
        if !game.company().shipments.is_empty() {
            break;
        }
        game.run_day(&country, &pool);
    }
    let ship = game.company().shipments[0].clone();
    let shown = lines(&country, &game, plot, &panel);
    let from = format!("из {}", country.city(ship.from_city).name);
    assert!(
        shown.iter().any(
            |l| matches!(l, Line::Note(t) if t.contains(&from) && t.contains(" дн.") && t.contains('$'))
        ),
        "{shown:?}"
    );
    press(&mut game, &mut panel, &mut map, Action::Drive(ship.id));
    assert_eq!(game.driven().unwrap().id, ship.id);
    let shown = lines(&country, &game, plot, &panel);
    let stop = button(&shown, "Отказаться").unwrap();
    press(&mut game, &mut panel, &mut map, stop);
    assert!(game.driven().is_none());
}

/// Оформление: примерка ничего не меняет в партии, «Надеть» — меняет, снять можно тем же списком.
#[test]
fn looks_are_tried_on_then_worn_in_the_building_panel() {
    use di_core::cosmetics::{Decor, Look, Premium, Series, Skin};
    let country = country();
    let mut game = Game::new(&country, 7);
    let plot = free_plot(&country, &game);
    let build = Command::BuildTemplate {
        plot,
        key: "grocery".into(),
        style: 0,
    };
    game.apply(&country, build, Duration::ZERO).unwrap();
    let mut map = MapView::new(true);
    map.select(Some(plot));
    let mut panel = Panel::default();
    let mut press = |panel: &mut Panel, game: &mut Game, words: &str| {
        let shown = lines(&country, game, plot, panel);
        let action = shown.iter().find_map(|l| match l {
            Line::Button(t, a, _) if t.contains(words) => Some(a.clone()),
            _ => None,
        });
        let mut sent = Vec::new();
        let action = action.unwrap_or_else(|| panic!("нет кнопки «{words}»: {shown:?}"));
        panel::act(action, panel, &mut map, count, |c| sent.push(c));
        for command in sent {
            game.apply(&country, command, Duration::ZERO).unwrap();
        }
        lines(&country, game, plot, panel)
    };
    let store = |game: &Game| game.looks.0[Building::Store.index()];
    let has = |shown: &[Line], words: &str| {
        shown.iter().any(|l| {
            matches!(l, Line::Button(t, ..) | Line::Text(t) | Line::Note(t) if t.contains(words))
        })
    };
    let shown = press(&mut panel, &mut game, "Оформление");
    for series in Series::ALL {
        assert!(has(&shown, series.def().name.ru()));
    }
    for decor in Decor::ALL {
        assert!(has(&shown, decor.def().name.ru()));
    }
    for premium in Premium::ALL {
        assert!(
            !has(&shown, premium.def().name.ru()),
            "премиум не для магазина"
        );
    }
    assert!(!has(&shown, "Надеть на все здания"));
    press(&mut panel, &mut game, "Розовая серия");
    let shown = press(&mut panel, &mut game, "Фонтан");
    let look = Look {
        skin: Some(Skin::Series(Series::Pink)),
        decor: Some(Decor::Fountain),
    };
    assert_eq!(panel.fitting.unwrap().look, look);
    assert_eq!(store(&game), Look::default());
    assert!(has(&shown, "Примеряете: Розовая серия · Фонтан"));
    let shown = press(&mut panel, &mut game, "Надеть на все здания «Магазин»");
    assert_eq!(store(&game), look);
    assert_eq!(game.looks.0[Building::Farm.index()], Look::default());
    assert!(has(&shown, "Надето: Розовая серия · Фонтан"));
    press(&mut panel, &mut game, "на всех видах");
    assert_eq!(game.looks.0[Building::Farm.index()], look);
    // банку серия не идёт, украшение — да
    let bank = game.looks.0[Building::Bank.index()];
    assert_eq!((bank.skin, bank.decor), (None, look.decor));
    press(&mut panel, &mut game, "Обычный облик");
    press(&mut panel, &mut game, "Без украшения");
    press(&mut panel, &mut game, "Надеть на все здания");
    assert_eq!(store(&game), Look::default());
    assert_eq!(game.looks.0[Building::Farm.index()], look);
    press(&mut panel, &mut game, "Назад");
    assert!(panel.fitting.is_none());
}
