//! Окна без Bevy: содержимое и команды.

use std::{sync::LazyLock, time::Duration};

use bevy::tasks::TaskPool;
use di_core::{
    Building, BuildingId, CityId, Command, CompanyStage, Country, DepositId, Game, PlotId, UnitRef,
    command::{Finance, Location, UnitAction},
    country::{Profile, Tier},
    finance::{Npc, Side, Stock, TariffPart},
    managers::{Limit, Role},
};
use di_lang::{Key, Phrase};

use super::{
    Action, Kind, Line, Windows, cities, city_of_character, event,
    exchange::{self, Trade},
    managers, news, prospect, reports,
};
use crate::lines::{Field, Typed};

static MAP: LazyLock<Country> = LazyLock::new(|| Country::new(&TaskPool::new()));

fn words(lines: &[Line]) -> String {
    let texts = lines.iter().map(|l| format!("{l:?}\n"));
    texts.collect()
}

fn typed(field: Field, text: &str) -> Typed {
    Typed {
        field,
        text: text.into(),
        done: true,
    }
}

/// Нажать кнопку окна и выполнить её команду в партии.
fn press(
    windows: &mut Windows,
    game: &mut Game,
    action: Action,
) -> Option<di_core::finance::Reply> {
    let mut sent = Vec::new();
    windows.act(action, game, |c| sent.push(c));
    assert!(sent.len() <= 1);
    let command = sent.pop()?;
    Some(game.apply(&MAP, command, Duration::from_secs(10)))
}

#[test]
fn every_city_is_listed_once() {
    let game = Game::new(&MAP, 7);
    let mut state = cities::State::default();
    let mut seen = Vec::new();
    let pages = MAP.cities.len().div_ceil(cities::PAGE);
    for page in 0..pages {
        state.act(cities::Deed::Page(page));
        for line in cities::contents(&MAP, &game, &state).left {
            if let Line::Record(_, _, _, Action::City(cities::Deed::Select(id)), _) = line {
                seen.push(id);
            }
        }
    }
    assert_eq!(seen.len(), 200);
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), 200);
}

#[test]
fn search_filters_and_sorting() {
    let game = Game::new(&MAP, 7);
    let mut windows = Windows::default();
    let list = |w: &Windows| cities::list(&MAP, &game, &w.cities);

    // поиск не различает регистр и «ё»
    let target = MAP
        .cities
        .iter()
        .find(|c| c.name.ru().contains('ё'))
        .unwrap();
    let query = target.name.ru().to_uppercase().replace('Ё', "Е");
    windows.typed(&typed(Field::CitySearch, &query), |_| {});
    let found = list(&windows);
    assert!(found.iter().any(|&id| MAP.city(id).name == target.name));
    assert!(found.len() < 10);
    windows.typed(&typed(Field::CitySearch, "нет такого города"), |_| {});
    assert!(list(&windows).is_empty());
    assert!(
        words(&cities::contents(&MAP, &game, &windows.cities).left).contains("Таких городов нет")
    );

    windows.cities.act(cities::Deed::Reset);
    windows.cities.act(cities::Deed::NextTier);
    assert_eq!(windows.cities.tier, Some(Tier::Town));
    assert!(
        list(&windows)
            .iter()
            .all(|&id| MAP.city(id).tier == Tier::Town)
    );
    for _ in 0..Tier::COUNT {
        windows.cities.act(cities::Deed::NextTier);
    }
    assert_eq!(windows.cities.tier, None);
    windows.cities.act(cities::Deed::NextProfile);
    assert_eq!(windows.cities.profile, Some(Profile::Agro));
    windows.cities.act(cities::Deed::Reset);

    windows.cities.act(cities::Deed::Sort(cities::Sort::Land));
    let land: Vec<f64> = list(&windows)
        .iter()
        .map(|&id| MAP.city(id).land_base)
        .collect();
    assert!(land.is_sorted());
    windows.cities.act(cities::Deed::Sort(cities::Sort::Land));
    let land: Vec<f64> = list(&windows)
        .iter()
        .map(|&id| MAP.city(id).land_base)
        .collect();
    assert!(land.iter().rev().is_sorted());
    // ближайший к персонажу город — его собственный
    windows
        .cities
        .act(cities::Deed::Sort(cities::Sort::Distance));
    assert_eq!(list(&windows)[0], city_of_character(&game, &MAP));
}

/// Город, где всё месторождение одного вида скрыто: карточка молчит до разведки.
#[test]
fn hidden_deposits_stay_secret() {
    let mut game = Game::new(&MAP, 7);
    let known = |city: CityId, name: &str| {
        let deposits = MAP.city(city).deposits.iter();
        let mut open = deposits.map(|&d| MAP.deposit(d)).filter(|d| !d.hidden);
        open.any(|d| d.resource.def().name == name)
    };
    let (id, secret) = (0..MAP.deposits.len() as u16)
        .map(|i| (DepositId(i), MAP.deposit(DepositId(i))))
        .find(|(_, d)| d.hidden && !known(d.city, d.resource.def().name.ru()))
        .unwrap();
    let state = cities::State {
        selected: Some(secret.city),
        ..Default::default()
    };
    let ores = |game: &Game| {
        let card = cities::contents(&MAP, game, &state).right;
        let line = card.into_iter().find_map(|l| match l {
            Line::Text(t) if t.starts_with("Недра") => Some(t),
            _ => None,
        });
        line.unwrap()
    };
    let name = secret.resource.def().name.ru();
    assert!(!ores(&game).contains(name));
    let player = game.player.index();
    game.world.companies[player].discovered.push(id);
    assert!(ores(&game).contains(name));
}

/// Окошко разведки: без академии — причина вместо кнопки, с академией — поиск и ответ.
#[test]
fn prospecting_opens_with_the_life_academy() {
    let mut game = Game::new(&MAP, 7);
    game.world.companies[0].cash = 5_000_000.0;
    let mut windows = Windows::default();
    assert_eq!(press(&mut windows, &mut game, Action::Survey), None);
    assert!(windows.prospect.open);
    let button = |game: &Game, windows: &Windows| {
        let lines = prospect::contents(&MAP, game, &windows.prospect);
        let found = lines
            .iter()
            .any(|l| matches!(l, Line::Button(_, Action::Prospect, _)));
        (found, words(&lines))
    };
    let (found, text) = button(&game, &windows);
    assert!(!found && text.contains("Академия наук о жизни") && text.contains("$5 000"));

    let mut free = (0..MAP.plot_count()).map(PlotId).filter(|&p| {
        let can = di_core::rules::can_build(&MAP, game.company(), p, Building::Academy);
        can.is_ok() && !MAP.site(p).unwrap().plot.zone.def().urban
    });
    let (plot, field) = (free.next().unwrap(), free.next().unwrap());
    let build = Command::BuildTemplate {
        plot,
        key: "academy_life".into(),
        style: 0,
    };
    game.apply(&MAP, build, Duration::ZERO).unwrap();
    // в городе искать нельзя: вместо кнопки причина
    game.location = Location::Inside {
        building: BuildingId(1),
        station: None,
    };
    let (found, text) = button(&game, &windows);
    assert!(!found && text.contains("выйдите из здания"));
    let city = MAP.city_of(field).unwrap();
    let (x, z) = MAP.city(city).plot_center(field);
    game.location = Location::Street { city, x, z };
    assert!(button(&game, &windows).0);
    let cash = game.company().cash;
    let reply = press(&mut windows, &mut game, Action::Prospect).unwrap();
    assert!(reply.is_ok());
    assert_eq!(game.company().cash, cash - 5000.0);
    windows.prospect.reply = Some(reply.clone());
    assert!(button(&game, &windows).1.contains(&reply.unwrap().ru()));
}

#[test]
fn viewing_leaves_the_character_and_travel_moves_it() {
    let mut game = Game::new(&MAP, 7);
    let mut windows = Windows::default();
    let (home, far) = (CityId(0), CityId(42));
    let cash = game.company().cash;
    let view = Action::City(cities::Deed::View(far));
    press(&mut windows, &mut game, view).unwrap().unwrap();
    assert_eq!(game.viewing, Some(far));
    assert_eq!(city_of_character(&game, &MAP), home);

    let travel = Action::City(cities::Deed::Travel(far));
    press(&mut windows, &mut game, travel).unwrap().unwrap();
    assert_eq!(game.viewing, None);
    assert_eq!(city_of_character(&game, &MAP), far);
    assert_eq!(game.company().cash, cash, "как в исходной игре, без платы");
    let card = words(&cities::contents(&MAP, &game, &windows.cities).right);
    assert!(card.contains("вы здесь") && !card.contains("Переехать"));
}

#[test]
fn exchange_trades_with_values_from_the_fields() {
    let mut game = Game::new(&MAP, 7);
    let mut windows = Windows::default();
    let stock = Stock::Npc(Npc::Steel);
    let deed = |d| Action::Exchange(d);
    let trade = |t| Action::Exchange(exchange::Deed::Trade(t));
    // без выбранной бумаги торговать нечем
    assert!(press(&mut windows, &mut game, trade(Trade::Buy)).is_none());

    press(&mut windows, &mut game, deed(exchange::Deed::Select(stock)));
    let listed = exchange::contents(&MAP, &game, &windows.exchange);
    let rows = listed.left.iter().filter(|l| matches!(l, Line::Record(..)));
    assert_eq!(rows.count(), Npc::COUNT);
    assert!(words(&listed.right).contains("Уральская сталь"));

    windows.typed(&typed(Field::Shares, "1 500"), |_| {});
    windows.typed(&typed(Field::Price, "много"), |_| {});
    assert_eq!(windows.status, Some(Err(Key("Введите число").into())));
    windows.typed(&typed(Field::Price, "100,5"), |_| {});
    assert_eq!(windows.status, None);
    let mut sent = Vec::new();
    windows.act(trade(Trade::Buy), &game, |c| sent.push(c));
    assert!(matches!(
        sent[..],
        [Command::Finance(Finance::Order(s, Side::Buy, 1500, 100.5))] if s == stock
    ));
    press(&mut windows, &mut game, trade(Trade::Buy))
        .unwrap()
        .unwrap();
    assert_eq!(game.company().portfolio.held(stock), 1500);

    // не по карману: отказывает экономика
    windows.typed(&typed(Field::Shares, "1000000"), |_| {});
    let refused = press(&mut windows, &mut game, trade(Trade::Buy)).unwrap();
    assert!(refused.unwrap_err().ru().contains("Не хватает денег"));

    press(&mut windows, &mut game, trade(Trade::BuyOfz(12)))
        .unwrap()
        .unwrap();
    let id = game.company().portfolio.ofz[0].id;
    press(
        &mut windows,
        &mut game,
        deed(exchange::Deed::Tab(exchange::Tab::Portfolio)),
    );
    let portfolio = exchange::contents(&MAP, &game, &windows.exchange);
    assert!(words(&portfolio.left).contains("1 500 акций"));
    assert!(words(&portfolio.right).contains("ОФЗ"));
    press(&mut windows, &mut game, trade(Trade::SellOfz(id)))
        .unwrap()
        .unwrap();
    press(&mut windows, &mut game, trade(Trade::SellAll(stock)))
        .unwrap()
        .unwrap();
    assert_eq!(game.company().portfolio.held(stock), 0);
}

#[test]
fn company_tab_leads_to_the_ipo() {
    let mut game = Game::new(&MAP, 7);
    let mut windows = Windows::default();
    let trade = |t| Action::Exchange(exchange::Deed::Trade(t));
    press(
        &mut windows,
        &mut game,
        Action::Exchange(exchange::Deed::Tab(exchange::Tab::Company)),
    );
    let early = press(&mut windows, &mut game, trade(Trade::UpgradeStage)).unwrap();
    assert!(early.is_err());
    assert!(!words(&exchange::contents(&MAP, &game, &windows.exchange).left).contains("IPO"));

    let player = game.player.index();
    game.world.companies[player].cash = 5e7;
    for _ in 0..2 {
        press(&mut windows, &mut game, trade(Trade::UpgradeStage))
            .unwrap()
            .unwrap();
    }
    assert_eq!(game.company().stage, CompanyStage::Public);
    let shown = exchange::contents(&MAP, &game, &windows.exchange);
    assert!(words(&shown.left).contains("IPO") && words(&shown.right).contains("Дивиденды"));
    press(&mut windows, &mut game, trade(Trade::Ipo))
        .unwrap()
        .unwrap();
    press(&mut windows, &mut game, trade(Trade::Dividend(0.25)))
        .unwrap()
        .unwrap();
    assert_eq!(game.company().portfolio.dividend, 0.25);
    windows.exchange.amount = 1e6;
    press(&mut windows, &mut game, trade(Trade::Issue(12)))
        .unwrap()
        .unwrap();
    assert!(
        words(&exchange::contents(&MAP, &game, &windows.exchange).right)
            .contains("Выпуск $1 000 000")
    );
    // своя компания появилась в списке бумаг
    windows.exchange.tab = exchange::Tab::Market;
    assert!(words(&exchange::contents(&MAP, &game, &windows.exchange).left).contains("(ваша)"));
}

/// Название записывает окошко компании: для окон это не число и не ошибка.
#[test]
fn a_company_name_is_not_a_number() {
    let mut windows = Windows::default();
    let name = typed(Field::CompanyName, "Две сосны");
    assert!(windows.typed(&name, |_| panic!("лишняя команда")));
    assert!(windows.status.is_none());
}

#[test]
fn tariff_field_becomes_a_command() {
    use crate::map::panel::tariff;
    let at = UnitRef {
        building: BuildingId(1),
        slot: 1,
    };
    let field = Field::Tariff(at, TariffPart::Km);
    assert!(matches!(
        tariff(&typed(field, "1,25")),
        Some(Ok(Command::Unit(a, UnitAction::Tariff(TariffPart::Km, v)))) if a == at && v == 1.25
    ));
    assert!(matches!(tariff(&typed(field, "")), Some(Err(_))));
    assert!(tariff(&typed(Field::Price, "1")).is_none());
    let unfinished = Typed {
        done: false,
        ..typed(field, "1")
    };
    assert!(tariff(&unfinished).is_none());
}

/// Партия с тремя предприятиями в двух городах, прожитая `days` дней вместе с ботами.
fn business(days: u32) -> Game {
    let mut game = Game::with_setup(&MAP, 7, &di_core::setup::Setup::default());
    for (key, city) in [("farm_wheat", 0), ("grocery", 0), ("farm_dairy", 2)] {
        let city = MAP.city(CityId(city));
        let kind = di_core::templates::Template::by_key(key).unwrap().building;
        let plots = city.first_plot.0..city.first_plot.0 + city.plot_count();
        let plot = plots.map(di_core::PlotId).find(|&p| {
            let site = MAP.site(p).unwrap().plot;
            !site.water
                && site.firm.is_none()
                && di_core::rules::can_build(&MAP, game.company(), p, kind).is_ok()
        });
        let build = Command::BuildTemplate {
            plot: plot.unwrap(),
            key: key.into(),
            style: 0,
        };
        game.apply(&MAP, build, Duration::ZERO).unwrap();
    }
    let pool = TaskPool::new();
    for _ in 0..days {
        game.run_day(&MAP, &pool);
    }
    game
}

#[test]
fn reports_agree_with_the_company_books() {
    let game = business(40);
    let mut state = reports::State {
        days: 90,
        ..Default::default()
    };
    let all = reports::businesses(&MAP, &game, &state);
    assert_eq!(all.len(), 3);
    let sum: f64 = all.iter().map(|b| b.flow.profit()).sum();
    // всё, что не предприятия, — стройка: займов и акций у компании нет
    let c = game.company();
    let days = &c.journal.days;
    let total: f64 = days
        .iter()
        .map(|d| d.turnover.revenue - d.turnover.cost)
        .sum();
    let invested: f64 = days.iter().map(|d| d.invested).sum();
    assert!(
        (sum - total - invested).abs() < 0.01,
        "{sum} {total} {invested}"
    );

    // города складываются из своих предприятий, лучшие — сверху
    let cities = reports::cities(&MAP, &game, &state);
    assert_eq!(cities.len(), 2);
    assert!(cities[0].1.profit() >= cities[1].1.profit());
    assert!((cities.iter().map(|c| c.1.profit()).sum::<f64>() - sum).abs() < 0.01);
    state.act(reports::Deed::City(Some(CityId(2))));
    let there = reports::businesses(&MAP, &game, &state);
    assert_eq!(there.len(), 1);
    assert_eq!(there[0].main, Some(di_core::Product::Milk));
    state.act(reports::Deed::City(None));
    state.act(reports::Deed::Sort(reports::Sort::Cost));
    let sorted = reports::businesses(&MAP, &game, &state);
    assert!(sorted.is_sorted_by(|a, b| a.flow.cost >= b.flow.cost));
}

#[test]
fn makers_are_ranked_for_the_country_and_for_a_city() {
    use di_core::Product;
    let game = business(40);
    let state = reports::State::default();
    let wheat = reports::makers(&MAP, &game, &state, None, Some(Product::Wheat));
    assert!(wheat.is_sorted_by(|a, b| a.mined + a.made >= b.mined + b.made));
    let me = wheat.iter().find(|m| m.player).unwrap();
    assert!(me.mined > 0.0 && me.made == 0.0, "пшеницу растят");
    assert!(wheat.len() > 1, "есть и фирмы городов");
    // сумма по производителям — выпуск страны
    let output = reports::output(&MAP, &game, &state);
    let total = output.iter().find(|(p, _)| *p == Product::Wheat).unwrap().1;
    let sum: f64 = wheat.iter().map(|m| m.mined).sum();
    assert!((total - sum).abs() < 0.01 * total, "{total} {sum}");
    // боты видны только в списке страны
    let bots = |list: &[reports::Maker]| {
        let names = game
            .world
            .bots
            .iter()
            .map(|b| &game.world.companies[b.company.index()].name);
        names
            .filter(|n| list.iter().any(|m| n.ru() == m.name))
            .count()
    };
    assert!(bots(&reports::makers(&MAP, &game, &state, None, None)) > 0);
    assert_eq!(
        bots(&reports::makers(&MAP, &game, &state, Some(CityId(0)), None)),
        0
    );
}

#[test]
fn every_reports_tab_has_contents() {
    use reports::{Deed, Tab};
    let graphs = |lines: &[Line]| {
        let all = lines.iter().filter_map(|l| match l {
            Line::Graph(g) => Some(g.clone()),
            _ => None,
        });
        all.collect::<Vec<_>>()
    };
    let mut windows = Windows::default();
    let mut empty = Game::new(&MAP, 7);
    for tab in [Tab::Profit, Tab::Places, Tab::Goods] {
        assert!(press(&mut windows, &mut empty, Action::Report(Deed::Tab(tab))).is_none());
        let shown = reports::contents(&MAP, &empty, &windows.reports);
        assert!(graphs(&shown.left).is_empty());
        assert!(words(&shown.left).contains("ет"), "объясняет, почему пусто");
    }
    let mut game = business(70);
    let mut show = |windows: &mut Windows, deed| {
        press(windows, &mut game, Action::Report(deed));
        reports::contents(&MAP, &game, &windows.reports)
    };
    let shown = show(&mut windows, Deed::Tab(Tab::Profit));
    assert!(words(&shown.left).contains("По месяцам") && words(&shown.left).contains("Текущий"));
    assert_eq!(graphs(&shown.left)[0].dates.len(), 30);
    let long = show(&mut windows, Deed::Days(90));
    // 70 дней — по три в столбце
    let graph = &graphs(&long.left)[0];
    assert_eq!(graph.dates.len(), 24);
    assert!(graph.series.iter().all(|s| s.values.len() == 24));
    assert!(
        graph.dates.last().unwrap().ends_with("10.03.1990"),
        "{:?}",
        graph.dates
    );

    let shown = show(&mut windows, Deed::Tab(Tab::Goods));
    let three = graphs(&shown.left);
    assert_eq!(three.len(), 3);
    assert!(three.iter().all(|g| g.money && g.top == three[0].top));
    let bread = show(&mut windows, Deed::Product(Some(di_core::Product::Bread)));
    let bread = graphs(&bread.left);
    assert!(!bread[0].money && bread[0].series[0].values.iter().all(|&x| x == 0.0));
    assert!(
        bread[1].series[0].values.iter().sum::<f64>() > 0.0,
        "магазин хлеб покупает"
    );

    show(&mut windows, Deed::Tab(Tab::Places));
    let shop = BuildingId(2);
    let shown = show(&mut windows, Deed::Place(shop));
    assert!(words(&shown.right).contains("Магазин №2"));
    assert_eq!(graphs(&shown.right).len(), 1);
}

/// Партия с ивентами: дни идут, пока их не станет `count`.
fn eventful(count: usize) -> Game {
    let mut game = business(0);
    let company = &mut game.world.companies[0];
    company.stage = CompanyStage::Public;
    company.cash = 9_000_000.0;
    let pool = TaskPool::new();
    for _ in 0..2000 {
        game.run_day(&MAP, &pool);
        if game.company().affairs.open.len() >= count {
            return game;
        }
    }
    panic!("ивентов так и не случилось");
}

#[test]
fn an_event_pops_up_once_and_shows_its_result() {
    let mut game = eventful(2);
    let mut windows = Windows::default();
    windows.event.follow(&game);
    assert!(windows.event.is_open());
    let first = game.company().affairs.open[0];
    let lines = event::contents(&MAP, &game, &windows.event);
    let text = words(&lines);
    assert!(text.contains(first.event.def().name.ru()) && text.contains("Решить позже"));
    for choice in first.event.def().choices {
        assert!(text.contains(choice.label.ru()));
    }
    // ответ уходит командой один раз
    let free = first.event.def().choices.iter().position(|c| c.cost == 0.0);
    let choose = Action::Event(event::Deed::Choose(free.unwrap() as u8));
    press(&mut windows, &mut game, choose.clone())
        .unwrap()
        .unwrap();
    assert!(press(&mut windows, &mut game, choose).is_none());
    windows.event.follow(&game);
    let text = words(&event::contents(&MAP, &game, &windows.event));
    assert!(
        text.contains("Ваш ответ") && text.contains("Продолжить"),
        "{text}"
    );
    // за первым показывается второй, отложенный больше не выскакивает
    windows.act(Action::Event(event::Deed::Close), &game, |_| {});
    windows.event.follow(&game);
    let second = game.company().affairs.open[0];
    assert!(
        words(&event::contents(&MAP, &game, &windows.event))
            .contains(second.event.def().story.ru())
    );
    windows.act(Action::Event(event::Deed::Close), &game, |_| {});
    windows.event.follow(&game);
    assert!(!windows.event.is_open());
    assert_eq!(event::waiting(&game).unwrap().id, second.id);
    windows.act(Action::Event(event::Deed::Show(second.id)), &game, |_| {});
    assert!(windows.event.is_open());
    // в сетевой игре время идёт и при открытом окне: итог, который игрок уже видит, не повторится
    let mut watching = windows.event.clone();
    windows.act(Action::Event(event::Deed::Close), &game, |_| {});
    // срок вышел: итог показывается сам и один раз
    use di_core::setup::Frequency::Never;
    game.world.setup.events.good = Never;
    game.world.setup.events.bad = Never;
    let pool = TaskPool::new();
    while !game.company().affairs.open.is_empty() {
        game.run_day(&MAP, &pool);
    }
    watching.follow(&game);
    assert!(words(&event::contents(&MAP, &game, &watching)).contains("Срок вышел"));
    watching.act(event::Deed::Close);
    watching.follow(&game);
    assert!(!watching.is_open());
    windows.event.follow(&game);
    let text = words(&event::contents(&MAP, &game, &windows.event));
    assert!(text.contains("Срок вышел"), "{text}");
    windows.act(Action::Event(event::Deed::Close), &game, |_| {});
    windows.event.follow(&game);
    assert!(!windows.event.is_open());
}

/// Управляющего делами нанимают из окна мелкого ивента: он тут же решается, и видно, кто его решил.
#[test]
fn managers_are_hired_from_the_event_window() {
    let mut game = eventful(1);
    let sector = di_core::affairs::Sector::Trade;
    let small = sector.events().iter().position(|e| !e.major()).unwrap();
    let open = &mut game.world.companies[0].affairs.open[0];
    open.event = di_core::affairs::EventId {
        sector,
        number: small as u8,
    };
    let mut windows = Windows::default();
    windows.event.follow(&game);
    let page = |game: &Game, windows: &Windows| words(&event::contents(&MAP, game, &windows.event));
    assert!(page(&game, &windows).contains("Нанять управляющего делами"));
    let hire = |on| Action::Manager(managers::Deed::Hire(Role::Affairs, on));
    press(&mut windows, &mut game, hire(true)).unwrap().unwrap();
    windows.event.follow(&game);
    assert!(page(&game, &windows).contains("Решил управляющий делами"));
    let news = |game: &Game| news::contents(&MAP, game, (news::Tab::Company, 0));
    assert!(words(&news(&game).left).contains("Решил управляющий делами"));
    assert!(words(&news(&game).right).contains("Нанято 1 из 5"));
    let journal = managers::contents(&MAP, &game, &windows.managers).left;
    assert!(words(&journal).contains("Управляющий делами ·"));
    press(&mut windows, &mut game, hire(false))
        .unwrap()
        .unwrap();
    assert!(words(&news(&game).right).contains("можно поручить им"));
}

/// Наём, пределы, журнал и увольнение — из окна «Менеджеры».
#[test]
fn managers_window_hires_limits_and_shows_the_journal() {
    let mut game = Game::new(&MAP, 7);
    game.world.companies[0].cash = 5_000_000.0;
    let mut windows = Windows::default();
    windows.act(Action::Toggle(Kind::Managers), &game, |_| {});
    let page = |game: &Game, windows: &Windows| {
        let all = managers::contents(&MAP, game, &windows.managers);
        [words(&all.left), words(&all.right)]
    };
    let role = |r| Action::Manager(managers::Deed::Select(r));
    press(&mut windows, &mut game, role(Role::Prices));
    let [left, right] = page(&game, &windows);
    assert!(left.contains("Пока пусто") && right.contains("нужны торговые залы"));
    let built = (0..MAP.plot_count()).map(PlotId).any(|plot| {
        let key = "grocery".into();
        let command = Command::BuildTemplate {
            plot,
            key,
            style: 0,
        };
        game.apply(&MAP, command, Duration::ZERO).is_ok()
    });
    assert!(built);
    for &r in Role::ALL {
        press(&mut windows, &mut game, role(r));
        let [_, right] = page(&game, &windows);
        assert!(right.contains(r.def().does.ru()) && !right.contains("нечего вести"));
        let hire = Action::Manager(managers::Deed::Hire(r, true));
        assert!(right.contains(&format!("{hire:?}")));
        press(&mut windows, &mut game, hire).unwrap().unwrap();
        assert!(page(&game, &windows)[1].contains("Работает с"));
    }
    // предел из поля и кнопкой
    let mut sent = Vec::new();
    let field = Field::Limit(Limit::Reserve);
    assert!(windows.typed(&typed(field, "$90 000 000"), |c| sent.push(c)));
    let command = sent.pop().unwrap();
    game.apply(&MAP, command, Duration::ZERO).unwrap();
    let pool = TaskPool::new();
    game.run_day(&MAP, &pool);
    let [left, right] = page(&game, &windows);
    assert!(left.contains("ждёт денег") && right.contains("ниже предела"));
    let any = Action::Manager(managers::Deed::Limit(Limit::Reserve, 0.0));
    press(&mut windows, &mut game, any).unwrap().unwrap();
    for _ in 0..90 {
        game.run_day(&MAP, &pool);
    }
    let log = &game.company().managers.log;
    let (count, at) = (log.len(), log.last().unwrap().at);
    assert!(count > 8);
    let [first, _] = page(&game, &windows);
    press(
        &mut windows,
        &mut game,
        Action::Manager(managers::Deed::Page(1)),
    );
    assert_ne!(first, page(&game, &windows)[0]);
    // страницы за концом журнала нет
    windows.managers.page = 99;
    page(&game, &windows);
    press(
        &mut windows,
        &mut game,
        Action::Manager(managers::Deed::Unit(at)),
    );
    assert_eq!(windows.open, Some(Kind::Business));
    assert_eq!(windows.business.slot, Some(at.slot));
    let fire = Action::Manager(managers::Deed::Hire(Role::Prices, false));
    press(&mut windows, &mut game, fire).unwrap().unwrap();
    assert!(page(&game, &windows)[1].contains("Нанять"));
}

#[test]
fn old_news_are_on_the_next_pages() {
    let mut game = eventful(1);
    let item = |n: u32| di_core::economy::NewsItem {
        day: n,
        text: Phrase::raw(format!("Новость №{n}.")),
        city: None,
    };
    game.world.news.region = (0..30).map(item).collect();
    let page = |n| words(&news::contents(&MAP, &game, (news::Tab::Cities, n)).left);
    assert!(page(0).contains("№29.") && !page(0).contains("№17."));
    assert!(page(1).contains("№17.") && page(2).contains("№0."));
    assert_eq!(page(9), page(2));
}

#[test]
fn news_show_measures_reputation_and_answers() {
    use di_core::affairs::{Campaign, CampaignKind};
    let mut game = eventful(1);
    game.world.companies[0].affairs.reputation = 40.0;
    let campaign = |city| Campaign {
        kind: CampaignKind::CityChecks,
        city: Some(CityId(city)),
        sector: None,
        until: game.world.cities.day + 21,
    };
    game.world.cities.campaigns = vec![campaign(0), campaign(9)];
    let id = game.company().affairs.open[0].id;
    let free = game.company().affairs.open[0].event.def().choices;
    let free = free.iter().position(|c| c.cost == 0.0).unwrap();
    let open = words(&news::contents(&MAP, &game, (news::Tab::Country, 0)).right);
    assert!(open.contains("Репутация 40") && open.contains("кредиты дороже"));
    assert!(open.contains("ещё 21 день") && open.contains("В других городах"));
    assert!(open.contains("Ждут ответа"));
    game.apply(&MAP, Command::Decide(id, free as u8), Duration::ZERO)
        .unwrap();
    let answers = words(&news::contents(&MAP, &game, (news::Tab::Company, 0)).left);
    assert!(answers.contains("Ваш ответ"));
    let card = cities::State {
        selected: Some(CityId(0)),
        ..Default::default()
    };
    assert!(words(&cities::contents(&MAP, &game, &card).right).contains("серия проверок бизнеса"));
    for (n, text) in [
        (1, "1 день"),
        (3, "3 дня"),
        (11, "11 дней"),
        (21, "21 день"),
    ] {
        assert_eq!(event::days(n), text);
    }
}

mod banks {
    use super::*;
    use crate::windows::accounts;
    use crate::windows::bank::{self, Deed, Kind, Place, Sort};
    use di_core::finance::{AccountId, Bank, National, Terms, annuity};
    use di_core::{Building, Company};

    fn deed(d: Deed) -> Action {
        Action::Exchange(exchange::Deed::Bank(d))
    }

    /// Партия с магазинами в Столице и Речном и банком второй компании в Промграде.
    fn game() -> Game {
        let mut game = business(0);
        let mut rival = Company::new(CompanyStage::Limited);
        rival.name = Phrase::raw("Соперник");
        rival.cash = 1e7;
        game.world.companies.push(rival);
        let me = std::mem::replace(
            &mut game.player,
            di_core::CompanyId(game.world.companies.len() as u32 - 1),
        );
        let city = MAP.city(CityId(1));
        let plot = (city.first_plot.0..city.first_plot.0 + city.plot_count())
            .map(di_core::PlotId)
            .find(|&plot| {
                let build = Command::Build {
                    plot,
                    kind: Building::Bank,
                    style: 0,
                };
                game.apply(&MAP, build, Duration::ZERO).is_ok()
            });
        assert!(plot.is_some());
        let id = game.company().buildings[0].id;
        for (slot, kind) in [
            (0, di_core::UnitKind::BankDeposits),
            (1, di_core::UnitKind::BankLending),
        ] {
            let at = UnitRef { building: id, slot };
            let _ = game.apply(&MAP, Command::RemoveUnit(at), Duration::ZERO);
            game.apply(&MAP, Command::SetUnit(at, kind), Duration::ZERO)
                .unwrap();
        }
        for deal in [Finance::Vault(id, 2e6), Finance::Share(id, 0.5)] {
            game.apply(&MAP, Command::Finance(deal), Duration::ZERO)
                .unwrap();
        }
        game.player = me;
        game.run_day(&MAP, &TaskPool::new());
        game
    }

    fn list(game: &Game, windows: &Windows) -> Vec<Terms> {
        bank::list(&MAP, game, &windows.exchange.bank)
    }

    fn rival(game: &Game) -> Bank {
        let owner = di_core::CompanyId(game.world.companies.len() as u32 - 1);
        Bank::Company(AccountId {
            owner,
            building: game.world.companies[owner.index()].buildings[0].id,
        })
    }

    #[test]
    fn filters_find_banks_by_place_kind_and_sum() {
        let mut game = game();
        let mut windows = Windows::default();
        assert_eq!(windows.exchange.tab, exchange::Tab::Banks);
        let mut set = |windows: &mut Windows, d| {
            assert!(press(windows, &mut game, deed(d)).is_none());
            list(&game, windows)
        };
        let all = set(&mut windows, Deed::Place(Place::Anywhere));
        assert_eq!(all.len(), 1 + National::COUNT + 50 + 1);
        let country = set(&mut windows, Deed::Place(Place::Country));
        assert_eq!(country.len(), 1 + National::COUNT);
        let here = set(&mut windows, Deed::Place(Place::Here));
        assert_eq!(here.len(), 1);
        assert_eq!(here[0].bank, Bank::City(CityId(0)));
        // магазин в Речном есть, а своего банка у этого города нет
        assert_eq!(set(&mut windows, Deed::Place(Place::Mine)), here);
        set(&mut windows, Deed::Place(Place::Anywhere));
        let state = set(&mut windows, Deed::Kind(Kind::State));
        assert_eq!((state.len(), state[0].bank), (1, Bank::State));
        assert_eq!(
            set(&mut windows, Deed::Kind(Kind::Private)).len(),
            all.len() - 1
        );
        assert!(set(&mut windows, Deed::Kind(Kind::Clients)).is_empty());
        set(&mut windows, Deed::Kind(Kind::All));

        let best = |t: &Terms| t.deposits.iter().flatten().copied().fold(0.0, f64::max);
        let sorted = set(&mut windows, Deed::Sort(Sort::Deposit));
        assert!(sorted.is_sorted_by(|a, b| best(a) >= best(b)));
        let sorted = set(&mut windows, Deed::Sort(Sort::Limit));
        assert!(sorted.is_sorted_by(|a, b| a.limit >= b.limit));
        let sorted = set(&mut windows, Deed::Sort(Sort::Loan));
        assert!(
            sorted
                .iter()
                .filter_map(|t| t.loan.or(t.mortgage))
                .is_sorted()
        );

        // сумма: остаются только банки, которые её действительно выдадут
        windows.typed(&typed(Field::BankAmount, "60 000"), |_| {});
        assert_eq!(windows.exchange.bank.amount, 60_000.0);
        let lends = set(&mut windows, Deed::Lends(true));
        assert!(!lends.is_empty() && lends.len() < all.len());
        for t in lends.iter().filter(|t| t.loan.is_some()) {
            let mut game = game.clone();
            let deal = Finance::Borrow(t.bank, 60_000.0, 12);
            game.apply(&MAP, Command::Finance(deal), Duration::ZERO)
                .unwrap();
        }
    }

    /// Карточка показывает ровно то, что потом стоит в договоре.
    #[test]
    fn the_card_agrees_with_the_contract() {
        let mut game = game();
        let mut windows = Windows::default();
        windows.exchange.bank.amount = 40_000.0;
        for bank in [
            Bank::State,
            Bank::National(National::Savings),
            Bank::City(CityId(0)),
            rival(&game),
        ] {
            press(&mut windows, &mut game, deed(Deed::View(bank)));
            let card = words(&exchange::contents(&MAP, &game, &windows.exchange).right);
            let mut after = game.clone();
            for deal in [
                Finance::Deposit(bank, 40_000.0, 0),
                Finance::Borrow(bank, 40_000.0, 24),
            ] {
                after
                    .apply(&MAP, Command::Finance(deal), Duration::ZERO)
                    .unwrap();
            }
            let credit = &after.company().credit;
            let (deposit, loan) = (&credit.deposits[0], &credit.loans[0]);
            let money = crate::lines::money;
            for text in [
                format!("{:.1}%", deposit.rate * 100.0),
                format!("Ставка {:.1}% в год", loan.rate * 100.0),
                money(loan.pay),
                money(annuity(40_000.0, loan.rate, 24) * 24.0 - 40_000.0),
            ] {
                assert!(card.contains(&text), "{bank:?}: нет «{text}» в {card}");
            }
            let card = words(&exchange::contents(&MAP, &after, &windows.exchange).right);
            assert!(card.contains("На вкладах $40 000 · долг $40 000"), "{card}");
        }
        // отказ объясняется
        let away = Deed::View(Bank::City(CityId(1)));
        press(&mut windows, &mut game, deed(away));
        let card = words(&exchange::contents(&MAP, &game, &windows.exchange).right);
        assert!(card.contains("Нужно ваше здание в этом городе: Промград"));
    }

    #[test]
    fn the_chosen_bank_is_marked_and_replaced_when_it_closes() {
        let mut game = game();
        let mut windows = Windows::default();
        let chosen = |w: &Windows, g: &Game| w.exchange.bank.chosen(&MAP, g).bank;
        assert_eq!(chosen(&windows, &game), Bank::State);
        let bank = rival(&game);
        // выбор — кнопкой карточки
        press(&mut windows, &mut game, deed(Deed::View(bank)));
        let shown = exchange::contents(&MAP, &game, &windows.exchange);
        let choose = shown.right.iter().find_map(|l| match l {
            Line::Row(items) => items.iter().find(|i| i.0 == "Работать с этим банком"),
            _ => None,
        });
        press(&mut windows, &mut game, choose.unwrap().1.clone());
        assert_eq!(chosen(&windows, &game), bank);
        let shown = exchange::contents(&MAP, &game, &windows.exchange);
        assert!(words(&shown.left).contains("→ Банк «Соперник»"));
        assert!(words(&shown.right).contains("→ Вы работаете с этим банком"));

        // банк продан, снесён или его владелец разорился: здания больше нет
        let owner = game.world.companies.last_mut().unwrap();
        owner.buildings.clear();
        assert_eq!(chosen(&windows, &game), Bank::State);
        let left = words(&exchange::contents(&MAP, &game, &windows.exchange).left);
        assert!(
            left.contains("Банка «Банк «Соперник»» больше нет"),
            "{left}"
        );
    }

    /// Выбор в партию не записан: после загрузки это банк последнего договора.
    #[test]
    fn without_a_choice_the_last_contract_decides() {
        let mut game = game();
        let windows = Windows::default();
        for bank in [National::Saver, National::Savings] {
            let deal = Finance::Deposit(Bank::National(bank), 5_000.0, 0);
            game.apply(&MAP, Command::Finance(deal), Duration::ZERO)
                .unwrap();
        }
        let chosen = windows.exchange.bank.chosen(&MAP, &game);
        assert_eq!(chosen.bank, Bank::National(National::Savings));
        let mut windows = windows;
        press(&mut windows, &mut game, deed(Deed::Kind(Kind::Clients)));
        assert_eq!(list(&game, &windows).len(), 2);
    }

    fn tab(windows: &mut Windows, game: &Game, tab: exchange::Tab) {
        windows.act(Action::Exchange(exchange::Deed::Tab(tab)), game, |_| {});
    }

    fn shown(windows: &Windows, game: &Game) -> String {
        let shown = exchange::contents(&MAP, game, &windows.exchange);
        words(&shown.left) + &words(&shown.right)
    }

    /// Нажать кнопку окна, надпись которой начинается так; ответ экономики.
    fn click(
        windows: &mut Windows,
        game: &mut Game,
        label: &str,
    ) -> Option<di_core::finance::Reply> {
        let shown = exchange::contents(&MAP, game, &windows.exchange);
        let mut found = None;
        for line in shown.left.iter().chain(&shown.right) {
            let items = match line {
                Line::Row(items) | Line::Entry(_, items) => items,
                Line::Field { presets, .. } => presets,
                _ => continue,
            };
            found = found.or(items.iter().find(|i| i.0.starts_with(label)));
        }
        let action = found
            .unwrap_or_else(|| panic!("нет кнопки «{label}»"))
            .1
            .clone();
        press(windows, game, action)
    }

    /// Все сделки раздела «Мои счета»: цифры до подписи совпадают с договором.
    #[test]
    fn deposits_loans_and_mortgage_go_through_the_window() {
        let mut game = game();
        let mut windows = Windows::default();
        let money = crate::lines::money;
        tab(&mut windows, &game, exchange::Tab::Accounts);
        let choose = Deed::Choose(Bank::National(National::Savings), "Сберкасса".into());
        press(&mut windows, &mut game, deed(choose));
        windows.typed(&typed(Field::BankAmount, "30 000"), |_| {});

        // вклад: обещанная сумма приходит в обещанный день
        assert!(click(&mut windows, &mut game, "3 мес.").is_none());
        let promise = shown(&windows, &game);
        click(&mut windows, &mut game, "Положить $30 000")
            .unwrap()
            .unwrap();
        let deposit = game.company().credit.deposits[0].clone();
        assert_eq!(
            Bank::of(deposit.bank.as_ref()),
            Bank::National(National::Savings)
        );
        let back = 30_000.0 * (1.0 + deposit.rate / 360.0).powi(90);
        for text in [money(back), crate::lines::date(deposit.ends.unwrap())] {
            assert!(promise.contains(&text), "нет «{text}» в {promise}");
        }
        assert!(windows.exchange.bank.draft.is_none());
        assert!(shown(&windows, &game).contains("пропадут, если снять раньше"));
        click(&mut windows, &mut game, "Снять досрочно")
            .unwrap()
            .unwrap();
        assert!(game.company().credit.deposits.is_empty());

        // кредит: платёж и переплата видны до подписи
        click(&mut windows, &mut game, "24 мес.");
        let promise = shown(&windows, &game);
        let before = game.company().cash;
        click(&mut windows, &mut game, "Взять $30 000")
            .unwrap()
            .unwrap();
        let loan = game.company().credit.loans[0].clone();
        assert_eq!(game.company().cash, before + 30_000.0);
        for text in [money(loan.pay), money(loan.pay * 24.0 - 30_000.0)] {
            assert!(promise.contains(&text), "нет «{text}» в {promise}");
        }

        // досрочно: частью и целиком
        windows.typed(&typed(Field::BankAmount, "10 000"), |_| {});
        click(&mut windows, &mut game, "Погасить $10 000")
            .unwrap()
            .unwrap();
        assert_eq!(game.company().credit.loans[0].balance, 20_000.0);
        click(&mut windows, &mut game, "Погасить всё")
            .unwrap()
            .unwrap();
        assert!(game.company().credit.loans.is_empty());

        // ипотека: в этом банке её нет, в «Ипотечном доме» — под выбранное здание
        assert!(shown(&windows, &game).contains("Этот банк ипотеки не выдаёт"));
        let homes = Deed::Choose(Bank::National(National::Homes), "Ипотечный дом".into());
        press(&mut windows, &mut game, deed(homes));
        click(&mut windows, &mut game, "120 мес.");
        let promise = shown(&windows, &game);
        click(&mut windows, &mut game, "Взять $10 000")
            .unwrap()
            .unwrap();
        let loan = &game.company().credit.loans[0];
        assert!(promise.contains(&money(loan.pay)));
        let pledged = loan.collateral.unwrap();
        let kind = game.company().building(pledged).unwrap().kind.def().name;
        assert!(promise.contains(&format!("В залог: {kind} №{}", pledged.0)));
    }

    #[test]
    fn a_double_click_signs_one_contract() {
        let mut game = game();
        let mut windows = Windows::default();
        tab(&mut windows, &game, exchange::Tab::Accounts);
        click(&mut windows, &mut game, "12 мес. · 6");
        let sign = Action::Exchange(exchange::Deed::Account(accounts::Deed::Deal(
            Finance::Deposit(Bank::State, 5_000.0, 12),
        )));
        assert!(
            press(&mut windows, &mut game, sign.clone())
                .unwrap()
                .is_ok()
        );
        assert!(press(&mut windows, &mut game, sign).is_none());
        assert_eq!(game.company().credit.deposits.len(), 1);
    }

    /// Отказ объяснён до подписи, кнопки «Взять» нет.
    #[test]
    fn a_refusal_is_explained_before_signing() {
        let mut game = game();
        let mut windows = Windows::default();
        tab(&mut windows, &game, exchange::Tab::Accounts);
        for (sum, months, why) in [
            ("900", "24 мес.", "Сумма — от $1 000"),
            ("900 000 000", "24 мес.", "Банк даст не больше"),
            ("900 000 000", "Без срока", "Не хватает денег на счёте"),
        ] {
            windows.typed(&typed(Field::BankAmount, sum), |_| {});
            windows.exchange.bank.draft = None;
            click(&mut windows, &mut game, months);
            let text = shown(&windows, &game);
            assert!(text.contains(why), "нет «{why}» в {text}");
            assert!(!text.contains("Взять $") && !text.contains("Положить $"));
        }
        windows.typed(&typed(Field::BankAmount, "20 000"), |_| {});
        game.world.companies[game.player.index()].credit.rating = -5.0;
        windows.exchange.bank.draft = None;
        click(&mut windows, &mut game, "24 мес.");
        assert!(shown(&windows, &game).contains("Кредитный рейтинг слишком низкий"));
    }

    /// График обещает то, что спишет экономика, и с просрочкой тоже.
    #[test]
    fn the_schedule_agrees_with_the_payments() {
        for missed in [0, 1] {
            let mut game = game();
            let mut windows = Windows::default();
            tab(&mut windows, &game, exchange::Tab::Accounts);
            let deal = Finance::Borrow(Bank::State, 50_000.0, 12);
            game.apply(&MAP, Command::Finance(deal), Duration::ZERO)
                .unwrap();
            let me = game.player.index();
            let loan = &mut game.world.companies[me].credit.loans[0];
            loan.missed = missed;
            loan.fee = loan.pay * 0.02 * f64::from(missed);
            let (id, due) = (loan.id, loan.pay + loan.overdue());
            assert_eq!(shown(&windows, &game).contains("Просрочка"), missed > 0);
            click(&mut windows, &mut game, "График");
            let plan = exchange::contents(&MAP, &game, &windows.exchange).right;
            let rows: Vec<_> = plan
                .iter()
                .filter_map(|l| match l {
                    Line::Cells(cells, ..) => Some(cells.clone()),
                    _ => None,
                })
                .skip(1)
                .collect();
            assert_eq!(rows.len() as u32, 12 - missed);
            assert_eq!(rows[0][1], crate::lines::money(due));
            // долг до копейки, как в таблице, во все дни платежей
            for row in &rows {
                for _ in 0..30 {
                    game.run_day(&MAP, &TaskPool::new());
                }
                let loans = &game.company().credit.loans;
                let left = loans.iter().find(|l| l.id == id).map_or(0.0, |l| l.balance);
                assert_eq!(row[3], crate::lines::money(left), "{missed}: {row:?}");
            }
            assert!(game.company().credit.loans.is_empty());
        }
    }

    /// «Мой банк» видит только владелец; ставки, хранилище и доля меняются из окна.
    #[test]
    fn the_owner_runs_the_bank_from_the_window() {
        let mut game = game();
        let mut windows = Windows::default();
        assert!(!has_tab(&windows, &game));
        let Bank::Company(account) = rival(&game) else {
            unreachable!()
        };
        game.player = account.owner;
        assert!(has_tab(&windows, &game));
        tab(&mut windows, &game, exchange::Tab::Own);
        let vault = |game: &Game| game.company().buildings[0].vault.clone().unwrap();
        let before = vault(&game).cash;
        windows.typed(&typed(Field::BankAmount, "100 000"), |_| {});
        click(&mut windows, &mut game, "Внести $100 000")
            .unwrap()
            .unwrap();
        assert_eq!(vault(&game).cash, before + 100_000.0);
        click(&mut windows, &mut game, "Вывести $100 000")
            .unwrap()
            .unwrap();
        assert_eq!(vault(&game).cash, before);
        windows.typed(&typed(Field::BankAmount, "900 000 000"), |_| {});
        assert!(click(&mut windows, &mut game, "Вывести").unwrap().is_err());
        click(&mut windows, &mut game, "25%").unwrap().unwrap();
        assert_eq!(vault(&game).share, 0.25);

        let at = UnitRef {
            building: account.building,
            slot: 0,
        };
        let rate = |game: &Game| game.company().unit(at).unwrap().bank_rate().unwrap();
        let old = rate(&game);
        click(&mut windows, &mut game, "+0,5").unwrap().unwrap();
        assert!((rate(&game) - old - 0.005).abs() < 1e-9);
        windows.typed(&typed(Field::BankRate(at), "7,25"), |_| {});
        click(&mut windows, &mut game, "Задать").unwrap().unwrap();
        assert_eq!(rate(&game), 0.0725);
        assert!(shown(&windows, &game).contains("7.25"));
        // банк продан: раздел не падает
        game.world.companies[account.owner.index()]
            .buildings
            .clear();
        assert!(shown(&windows, &game).contains("Своего банка нет"));
    }

    fn has_tab(windows: &Windows, game: &Game) -> bool {
        let left = exchange::contents(&MAP, game, &windows.exchange).left;
        matches!(&left[0], Line::Row(items) if items.iter().any(|i| i.0 == "Мой банк"))
    }
}

#[test]
fn the_chart_zooms_and_changes_its_look() {
    use crate::quotes::{Look, ZOOMS};
    let mut game = business(45);
    let mut windows = Windows::default();
    let deed = |d| Action::Exchange(d);
    let stock = Stock::Npc(Npc::Steel);
    press(&mut windows, &mut game, deed(exchange::Deed::Select(stock)));
    let chart = |w: &Windows| {
        let right = exchange::contents(&MAP, &game, &w.exchange).right;
        right.into_iter().find_map(|l| match l {
            Line::Quotes(q) => Some(q),
            _ => None,
        })
    };
    let first = chart(&windows).unwrap();
    assert_eq!(first.look, Look::Candles);
    for (look, _) in Look::ALL {
        windows.act(deed(exchange::Deed::Look(look)), &game, |_| {});
        assert_eq!(chart(&windows).unwrap().look, look);
    }
    // дальше крайних масштабов не уходит
    for (closer, end) in [(true, 0), (false, ZOOMS.len() - 1)] {
        for _ in 0..ZOOMS.len() + 2 {
            windows.act(deed(exchange::Deed::Zoom(closer)), &game, |_| {});
        }
        assert_eq!(windows.exchange.zoom, end);
        assert!(chart(&windows).unwrap().candles.len() >= 2);
    }
}

/// Esc закрывает то, что лежит сверху, с первого нажатия.
#[test]
fn escape_closes_whatever_is_on_top() {
    use crate::lines::{Typing, typing};
    use crate::person::{Work, minigame, ui::SheetOpen};
    use bevy::{input::keyboard::KeyboardInput, picking::events::PointerClick, prelude::*};

    let mut app = App::new();
    app.init_resource::<Windows>()
        .init_resource::<Typing>()
        .init_resource::<Work>()
        .init_resource::<SheetOpen>()
        .init_resource::<ButtonInput<KeyCode>>()
        .add_message::<Typed>()
        .add_message::<KeyboardInput>()
        .add_message::<PointerClick>()
        .add_systems(Update, (super::close_event, typing, super::keys).chain());
    app.world_mut()
        .spawn(crate::lines::FieldBox(Field::Price, "1".into()));
    let escape = |app: &mut App| {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(KeyCode::Escape);
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::Escape,
            logical_key: bevy::input::keyboard::Key::Escape,
            state: bevy::input::ButtonState::Pressed,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
        app.update();
    };

    // ивент выскочил, пока игрок печатал цену в окне «Банк»; под ним открыто и всё остальное
    let world = app.world_mut();
    let mut windows = world.resource_mut::<Windows>();
    windows.open = Some(super::Kind::Bank);
    windows.event.act(event::Deed::Show(1));
    world.resource_mut::<Typing>().field = Some(Field::Price);
    world.resource_mut::<SheetOpen>().0 = true;
    let cx = minigame::Context {
        unit: di_core::UnitKind::Logging,
        building: di_core::Building::ALL[0],
        product: None,
        goods: Vec::new(),
    };
    world.resource_mut::<Work>().game = Some(minigame::MiniGame::new(&cx, 1));

    let state = |app: &App| {
        let world = app.world();
        let game = world.resource::<Work>().game.as_ref().unwrap();
        let windows = world.resource::<Windows>();
        (
            windows.event.is_open(),
            game.result(),
            windows.open.is_some(),
            world.resource::<SheetOpen>().0,
        )
    };
    escape(&mut app);
    assert_eq!(state(&app), (false, None, true, true));
    escape(&mut app);
    assert_eq!(state(&app), (false, Some(0.0), true, true));
    // итог мини-игры ещё на экране: Esc его не меняет и не проходит под него
    escape(&mut app);
    assert_eq!(state(&app), (false, Some(0.0), true, true));
    app.world_mut().resource_mut::<Work>().game = None;
    escape(&mut app);
    let world = app.world();
    assert!(world.resource::<Windows>().open.is_none() && world.resource::<SheetOpen>().0);
    escape(&mut app);
    assert!(!app.world().resource::<SheetOpen>().0);

    // F у пульта открывает этот отдел, второе нажатие закрывает окно
    let at = UnitRef {
        building: BuildingId(3),
        slot: 4,
    };
    app.world_mut().resource_mut::<Work>().here = Some(at);
    for open in [true, false] {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        keys.press(KeyCode::KeyF);
        app.update();
        let windows = app.world().resource::<Windows>();
        assert_eq!(windows.open.is_some(), open);
        assert_eq!(windows.business.building, Some(at.building));
        assert_eq!(windows.business.slot, Some(at.slot));
    }
}

/// Окно «Бизнес»: нажимаются те же кнопки и поля, что у игрока.
mod business {
    use di_core::{Product, Source, UnitKind};

    use super::super::business::{self, Choice, Deed, Tab, contents};
    use super::*;
    use crate::lines::Tone;

    struct Office {
        game: Game,
        windows: Windows,
    }

    impl Office {
        fn new() -> Self {
            let mut game = Game::new(&MAP, 7);
            game.world.companies[0].cash = 50_000_000.0;
            Self {
                game,
                windows: Windows::default(),
            }
        }

        fn build(&mut self, kind: Building) -> BuildingId {
            let game = &mut self.game;
            let plot = (0..MAP.city(CityId(0)).plot_count())
                .map(PlotId)
                .find(|&p| {
                    let site = MAP.site(p).unwrap();
                    let wheat = di_core::rules::crop_suitable(Product::Wheat, site.plot);
                    let free = !game.company().buildings.iter().any(|b| b.plot == p);
                    free && (kind != Building::Farm || wheat)
                        && di_core::rules::can_build(&MAP, game.company(), p, kind).is_ok()
                })
                .unwrap();
            let style = 0;
            let command = Command::Build { plot, kind, style };
            game.apply(&MAP, command, Duration::ZERO).unwrap();
            game.company().buildings.last().unwrap().id
        }

        fn lines(&self) -> Vec<Line> {
            let shown = contents(&MAP, &self.game, &self.windows.business);
            // выбор справа важнее одноимённых карточек слева
            shown.right.into_iter().chain(shown.left).collect()
        }

        /// Кнопки окна: слова рядом с кнопкой и действие.
        fn buttons(&self) -> Vec<(String, Action, Tone)> {
            let mut out = Vec::new();
            for line in self.lines() {
                match line {
                    Line::Button(t, a, tone) => out.push((t, a, tone)),
                    Line::Row(items) => out.extend(items),
                    Line::Entry(t, items)
                    | Line::Field {
                        label: t,
                        presets: items,
                        ..
                    } => {
                        let near = items.into_iter();
                        out.extend(near.map(|(l, a, tone)| (format!("{t} | {l}"), a, tone)));
                    }
                    Line::Cards(cards) => out.extend(cards.into_iter().map(|c| {
                        (
                            format!("{} {} {}", c.head, c.name, c.note),
                            c.action,
                            c.tone,
                        )
                    })),
                    Line::Map(_, a) => out.push(("миникарта".into(), a, Tone::Plain)),
                    _ => {}
                }
            }
            out
        }

        fn press(&mut self, words: &str) -> Option<di_core::finance::Reply> {
            let found = self.buttons();
            let action = found.iter().find(|(t, ..)| t.contains(words));
            let names: Vec<_> = found.iter().map(|(t, ..)| t).collect();
            let action = action.unwrap_or_else(|| panic!("нет «{words}»: {names:#?}"));
            press(&mut self.windows, &mut self.game, action.1.clone())
        }

        fn done(&mut self, words: &str) {
            self.press(words).expect("кнопка без команды").unwrap();
        }

        /// Ввести число в поле окна.
        fn enter(&mut self, label: &str, text: &str) -> di_core::finance::Reply {
            let field = self.lines().into_iter().find_map(|l| match l {
                Line::Field {
                    label: t, field, ..
                } if t.contains(label) => Some(field),
                _ => None,
            });
            let field = field.unwrap_or_else(|| panic!("нет поля «{label}»"));
            let mut sent = Vec::new();
            assert!(self.windows.typed(&typed(field, text), |c| sent.push(c)));
            self.game.apply(&MAP, sent.pop().unwrap(), Duration::ZERO)
        }

        fn open(&mut self, building: BuildingId, slot: u8) -> UnitRef {
            self.windows.manage(building);
            assert!(self.press(&format!("Место {}", slot + 1)).is_none());
            UnitRef { building, slot }
        }

        fn hire(&mut self, building: BuildingId, slot: u8, kind: UnitKind) -> UnitRef {
            let at = self.open(building, slot);
            self.done(&format!("{} — ", kind.def().name));
            assert_eq!(self.unit(at).kind, kind);
            at
        }

        fn unit(&self, at: UnitRef) -> &di_core::Unit {
            self.game.company().unit(at).unwrap()
        }

        fn tab(&mut self, tab: Tab) {
            self.windows.business.act(Deed::Tab(tab), &self.game);
        }

        fn connect(&mut self, to: UnitRef, from: Source) {
            self.tab(Tab::Sources);
            let add = Command::Unit(to, UnitAction::AddSource(from));
            let wanted = Action::Business(Deed::Send(add));
            let found = (0..40).any(|page| {
                self.windows.business.act(Deed::Offers(page), &self.game);
                self.buttons().into_iter().any(|(_, a, _)| a == wanted)
            });
            assert!(found, "поставщика нет в списке");
            press(&mut self.windows, &mut self.game, wanted)
                .unwrap()
                .unwrap();
        }
    }

    #[test]
    fn a_chain_built_by_hand_sells_bread() {
        use Product::{Bread, Flour, Wheat};
        use UnitKind::*;
        let mut office = Office::new();
        let farm = office.build(Building::Farm);
        let factory = office.build(Building::Factory);
        let store = office.build(Building::Store);
        let mut last = None;
        for (building, slot, kind, product) in [
            (farm, 0, Crop, Wheat),
            (farm, 1, Sales, Wheat),
            (factory, 0, Purchase, Wheat),
            (factory, 1, Manufacture, Flour),
            (factory, 2, Manufacture, Bread),
            (factory, 3, Sales, Bread),
            (store, 0, Purchase, Bread),
            (store, 1, Retail, Bread),
        ] {
            let at = office.hire(building, slot, kind);
            office.done(&format!(" {} ", product.def().name));
            assert_eq!(office.unit(at).product, Some(product));
            if kind == Sales {
                office.done("Продажа оптом в городе: включена");
                assert!(!office.unit(at).export);
            }
            if let Some(from) = last {
                office.connect(at, Source::Unit(from));
            }
            if kind == Retail {
                office.tab(Tab::Goods);
                office.enter("Хлеб, $", "17,5").unwrap();
                assert_eq!(office.unit(at).price(Bread), 17.5);
            }
            last = Some(at);
        }
        let pool = TaskPool::new();
        let sold = (0..90).any(|_| {
            office.game.run_day(&MAP, &pool);
            office.unit(last.unwrap()).report.sold > 0.0
        });
        assert!(sold, "за 90 дней хлеб не дошёл до покупателя");
        office.tab(Tab::Main);
        assert!(words(&office.lines()).contains("продано вчера"));
        office.tab(Tab::Goods);
        assert!(words(&office.lines()).contains("Конкуренты: Хлеб"));
    }

    #[test]
    fn every_setting_of_a_unit_works() {
        use UnitKind::*;
        let mut office = Office::new();
        let store = office.build(Building::Store);
        let buy = office.hire(store, 0, Purchase);
        office.done(" Хлеб ");
        assert!(office.press("Добавить товар 2").is_none());
        let other = office.buttons();
        let other = other.iter().find_map(|(_, a, _)| match a {
            Action::Business(Deed::Send(Command::Unit(_, UnitAction::Extra(0, Some(p))))) => {
                Some(p.def().name)
            }
            _ => None,
        });
        office.done(&format!(" {} ", other.unwrap()));
        assert_eq!(office.unit(buy).extra.len(), 1);
        office.done("Убрать");
        assert!(office.unit(buy).extra.is_empty());

        // поставщики: порт, фирма по фильтрам, отключение
        office.connect(buy, Source::Port);
        office.done("Отключить всех");
        assert!(office.press("Все поставщики").is_none());
        assert!(office.press("Только мои").is_none());
        let price = |o: &Office| -> Vec<String> {
            let all = o.buttons().into_iter();
            all.filter(|(t, ..)| t.contains("Подключить"))
                .map(|(t, ..)| t)
                .collect()
        };
        let cheap = price(&office);
        assert_eq!(cheap.len(), 10);
        assert!(office.press("Дальше").is_none());
        assert_ne!(price(&office), cheap);
        assert!(office.press("Сначала дешёвые").is_none());
        assert_ne!(price(&office), cheap, "порядок не изменился");
        office.done("Подключить");
        assert_eq!(office.unit(buy).sources.len(), 1);

        // перевозчик — те же кнопки, что на карте
        office.tab(Tab::Freight);
        assert!(office.press("Перевозчик: ").is_none());
        let last = MAP.city(CityId(0)).hauliers.last().unwrap();
        let name = format!("{} — ", last.name);
        let all = office.buttons();
        let pick = all.iter().rfind(|(t, ..)| t.contains(&name)).unwrap();
        press(&mut office.windows, &mut office.game, pick.1.clone())
            .unwrap()
            .unwrap();
        assert_eq!(office.unit(buy).carrier, Some(last.haulier.id));

        // люди
        office.tab(Tab::Staff);
        office.enter("Работнику", "1500").unwrap();
        assert_eq!(office.unit(buy).salary, Some(1500.0));
        assert!(
            office
                .enter("Работнику", "1")
                .unwrap_err()
                .ru()
                .contains("от 30%")
        );
        office.done("Средняя");
        assert_eq!(office.unit(buy).salary, None);
        office.tab(Tab::Main);
        office.done("Улучшить до уровня 2");
        assert_eq!(office.unit(buy).level, 2);

        let ad = office.hire(store, 1, Advertise);
        office.done(" Хлеб ");
        office.enter("Бюджет", "345").unwrap();
        assert_eq!(office.unit(ad).budget, 345.0);
        office.enter("Бюджет", "0").unwrap();
        office.tab(Tab::Main);
        assert!(office.press("Убрать отдел").is_none(), "сначала вопрос");
        office.done("Точно убрать");
        assert!(office.game.company().unit(ad).is_none());

        // исследования и поколение
        let plant = office.build(Product::Phone.def().plant.unwrap());
        let lab = office.hire(plant, 0, Research);
        office.done("Телефоны · этап 0");
        assert_eq!(office.unit(lab).line, Some(di_core::Line::Phones));
        assert!(words(&office.lines()).contains("Дальше: 1. "));
        let make = office.hire(plant, 1, Manufacture);
        office.done(" Телефон ");
        office.game.world.companies[0]
            .studied
            .set(di_core::Line::Phones, 2);
        let state = &mut office.windows.business;
        state.act(Deed::Choice(Choice::Generation), &office.game);
        office.done(di_core::Line::Phones.stage_name(1).ru());
        assert_eq!(office.unit(make).generation, Some(1));

        // автопарк: приём заказов; тариф из поля отправляет панель здания
        let depot = office.build(Building::Logistics);
        let fleet = office.hire(depot, 0, Fleet);
        office.done(" Грузовик ");
        office.tab(Tab::Freight);
        office.done("не принимаем");
        assert!(office.unit(fleet).rental.open);
        let mut sent = 0;
        let field = Field::Tariff(fleet, TariffPart::Km);
        office.windows.typed(&typed(field, "1"), |_| sent += 1);
        assert_eq!(sent, 0);
    }

    #[test]
    fn a_house_is_let_grown_and_sold() {
        let mut office = Office::new();
        let id = office.build(Building::Housing);
        office.windows.manage(id);
        let b = |o: &Office| o.game.company().building(id).cloned().unwrap();
        let market = b(&office).rent;
        office
            .enter("Ваша цена", &format!("{}", market * 2.0))
            .unwrap();
        assert_eq!(b(&office).rent, market * 2.0);
        assert!(office.enter("Ваша цена", "1").is_err());
        office.done("Рыночная");
        assert_eq!(b(&office).rent, market);
        office.done("Надстроить этаж");
        assert_eq!(b(&office).floors, 2);
        // без спроса продать нельзя, и окно говорит почему
        let city = |office: &mut Office, birth, unemployment| {
            let id = MAP.city_of(b(office).plot).unwrap();
            let state = office.game.world.cities.get_mut(id);
            (state.birth, state.unemployment) = (birth, unemployment);
        };
        city(&mut office, 0.0, 0.5);
        assert!(words(&office.lines()).contains("покупателя нет"));
        let sells = |o: &Office| o.buttons().iter().any(|(t, ..)| t.starts_with("Продать"));
        assert!(!sells(&office));
        city(&mut office, 0.02, 0.0);
        assert!(sells(&office));
        office.done("Продать 1 за");
        office.done("Продать 5 за");
        assert_eq!(b(&office).sold, 6);
        office.done("Все ");
        assert!(
            !office
                .buttons()
                .iter()
                .any(|(t, ..)| t.starts_with("Продать 1"))
        );
        assert!(office.press("Продать здание").is_none());
        office.done("Точно продать");
        assert!(office.game.company().buildings.is_empty());
        // здания нет — окно возвращается к списку
        assert!(words(&office.lines()).contains("Предприятий пока нет"));
    }

    #[test]
    fn search_links_and_guests() {
        let mut office = Office::new();
        let farm = office.build(Building::Farm);
        let bank = {
            office.game.world.companies[0].stage = CompanyStage::Limited;
            office.build(Building::Bank)
        };
        office
            .windows
            .typed(&typed(Field::PlaceSearch, "ФЕРМ"), |_| {});
        let found = business::found(&MAP, &office.game, &office.windows.business);
        assert_eq!(found.iter().map(|b| b.id).collect::<Vec<_>>(), [farm]);

        office.windows.manage(farm);
        let plot = office.game.company().building(farm).unwrap().plot;
        let view = office.buttons();
        let view = view.iter().find(|(t, ..)| t.contains("на карте")).unwrap();
        let mut sent = Vec::new();
        office
            .windows
            .act(view.1.clone(), &office.game, |c| sent.push(c));
        assert_eq!(sent, [Command::ViewCity(MAP.city_of(plot))]);
        assert!(office.press("Отчёт").is_none());
        assert_eq!(office.windows.open, Some(super::super::Kind::Reports));
        office.windows.manage(bank);
        assert!(office.press("Хранилище").is_none());
        assert_eq!(office.windows.exchange.tab, exchange::Tab::Own);

        // другой игрок той же партии не видит и не меняет чужих зданий
        let guest = office
            .game
            .join(
                "Гость",
                di_core::command::Token::default(),
                Default::default(),
            )
            .unwrap();
        let mine = office.game.player;
        office.game.player = guest;
        office.windows.manage(farm);
        assert!(!words(&office.lines()).contains("Ферма №1"));
        let at = UnitRef {
            building: farm,
            slot: 0,
        };
        let steal = Command::SetUnit(at, UnitKind::Crop);
        assert!(office.game.apply(&MAP, steal, Duration::ZERO).is_err());
        office.game.player = mine;
        assert!(words(&office.lines()).contains("Ферма №1"));
    }
}

/// Шкала, причины и поступки — в окне предприятия, низкий дух виден в списке и сводках.
#[test]
fn spirit_is_shown_and_raised_from_the_business_window() {
    let mut game = business(3);
    let id = game.company().buildings[0].id;
    let mut windows = Windows::default();
    windows.act(Action::Toggle(Kind::Business), &game, |_| {});
    let list = |game: &Game, windows: &Windows| {
        let all = super::business::contents(&MAP, game, &windows.business);
        words(&all.left) + &words(&all.right)
    };
    assert!(list(&game, &windows).contains("Низкого духа нет"));
    game.world.companies[0].buildings[0].spirit.value = 22.0;
    let text = list(&game, &windows);
    assert!(text.contains("дух 22") && text.contains("Danger"), "{text}");
    assert!(text.contains("22 из 100, на грани"), "{text}");
    windows.manage(id);
    let text = list(&game, &windows);
    assert!(
        text.contains("Scale(22") && text.contains("Основа 50"),
        "{text}"
    );
    let deed = di_core::spirit::Deed::Bonus;
    let send = Action::Business(super::business::Deed::Send(Command::Encourage(id, deed)));
    assert!(text.contains(&format!("{send:?}")));
    press(&mut windows, &mut game, send.clone())
        .unwrap()
        .unwrap();
    let text = list(&game, &windows);
    assert!(
        text.contains("Премия +14") && !text.contains(&format!("{send:?}")),
        "{text}"
    );
    use super::reports::{Deed, Tab};
    windows.reports.act(Deed::Tab(Tab::Places));
    let report = super::reports::contents(&MAP, &game, &windows.reports);
    assert!(words(&report.right).contains("Рабочий дух"));
    // у жилья сотрудников нет, шкалы тоже
    game.world.companies[0].buildings[0].units = Default::default();
    assert!(!list(&game, &windows).contains("Scale("));
}
