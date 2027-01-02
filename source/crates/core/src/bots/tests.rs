//! Решения ботов: одинаково хорошие при любой силе, разные у разных сильных.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use bevy_tasks::TaskPoolBuilder;

use super::*;
use crate::BuildingId;
use crate::command::Finance;
use crate::finance::{SHARES, Side, Stock};

static MAP: LazyLock<Country> = LazyLock::new(|| {
    let pool = TaskPoolBuilder::new().num_threads(4).build();
    let country = Country::new(&pool);
    country.prepare(&pool, &CITIES);
    country
});

const ALL: [Strength; 3] = [Strength::Weak, Strength::Medium, Strength::Strong];

/// Партия, где есть только игрок и один бот.
fn duel(seed: i64, strength: Strength) -> Game {
    let mut g = Game::new(&MAP, seed);
    g.world.companies.push(Company::new(CompanyStage::Sole));
    g.world.bots.push(Bot {
        company: CompanyId(1),
        strength,
        tactic: Tactic::Aggressive,
        home: CITIES[0],
    });
    g
}

fn think(g: &Game) -> Vec<Command> {
    let market = Market::new(&MAP, &g.world);
    decide(
        &MAP,
        &g.world,
        &market,
        &g.world.bots[0],
        g.world.cities.day,
    )
}

fn build(g: &mut Game, key: &str) -> BuildingId {
    let city = MAP.city(CITIES[0]);
    let plots = city.first_plot.0..city.first_plot.0 + city.plot_count();
    for plot in plots.step_by(7) {
        let action = Command::BuildTemplate {
            plot: PlotId(plot),
            key: key.into(),
            style: 0,
        };
        if g.act_for(&MAP, CompanyId(1), action).is_ok() {
            return g.world.companies[1].buildings.last().unwrap().id;
        }
    }
    panic!("{key}: нет места");
}

fn live(g: &mut Game, days: u32) {
    let pool = TaskPoolBuilder::new().num_threads(1).build();
    // только экономика: бот сам не ходит
    let bots = std::mem::take(&mut g.world.bots);
    for _ in 0..days {
        g.run_day(&MAP, &pool);
    }
    g.world.bots = bots;
}

#[test]
fn knowledge_lists_every_template_in_order() {
    assert_eq!(KNOWLEDGE.len(), TEMPLATES.len());
    for (t, (key, _)) in TEMPLATES.iter().zip(KNOWLEDGE) {
        assert_eq!(t.key, *key);
    }
}

#[test]
fn strength_is_only_speed() {
    assert!(ALL.is_sorted_by(|a, b| a.interval() > b.interval()));
    assert!(ALL.is_sorted_by(|a, b| a.upgrades() <= b.upgrades()));
    // в одном положении слабый и средний решают одинаково
    for seed in 1..=10 {
        let [weak, medium] = [Strength::Weak, Strength::Medium].map(|s| think(&duel(seed, s)));
        assert_eq!(weak, medium);
        assert!(!weak.is_empty());
    }
}

#[test]
fn strong_bots_start_differently_and_well() {
    let first = |strength| {
        let trades = (1..=40).filter_map(|seed| {
            let plan = think(&duel(seed, strength));
            plan.into_iter().find_map(|c| match c {
                Command::BuildTemplate { plot, key, .. } => Some((key, MAP.city_of(plot))),
                _ => None,
            })
        });
        trades.collect::<Vec<_>>()
    };
    let trades = |list: &[(String, Option<CityId>)]| {
        let keys = list.iter().map(|(key, _)| key.clone());
        keys.collect::<BTreeSet<_>>().len()
    };
    let (strong, medium) = (first(Strength::Strong), first(Strength::Medium));
    assert_eq!((strong.len(), medium.len()), (40, 40));
    assert!(trades(&strong) >= 3, "{strong:?}");
    assert!(trades(&strong) > trades(&medium));
    // всё это — хорошие дела, а не промахи: вложенное вернётся за два месяца
    for (key, city) in strong {
        let row = KNOWLEDGE.iter().find(|r| r.0 == key).unwrap();
        let at = CITIES.iter().position(|&c| Some(c) == city).unwrap();
        let (profit, cost, need) = row.1[at].unwrap();
        assert!(profit >= (cost + need) * 5 / 2, "{key}: {profit} {cost}");
        assert!(f64::from(cost + need) * 1e3 <= crate::config::START_CASH);
    }
}

#[test]
fn money_for_new_places_is_kept() {
    let mut g = duel(3, Strength::Medium);
    build(&mut g, "medequip_plant");
    live(&mut g, 2);
    let company = &g.world.companies[1];
    let held = pledged(&MAP, company);
    assert!(held > 100e3, "{held}");
    // через месяц завод кормит себя сам
    live(&mut g, 30);
    assert_eq!(pledged(&MAP, &g.world.companies[1]), 0.0);
}

/// Так чахли сильные: деньги на сырьё уходили на новую лавку, и главный завод вставал на годы.
#[test]
fn working_places_keep_their_money() {
    let mut g = duel(3, Strength::Medium);
    build(&mut g, "medequip_plant");
    live(&mut g, 40);
    let kept = running(&g.world.companies[1]);
    assert!(kept > 5e3, "{kept}");
    let grows = |g: &mut Game, cash| {
        g.world.companies[1].cash = cash;
        builds(&think(g))
    };
    assert!(!grows(&mut g, kept));
    assert!(grows(&mut g, kept + 500e3));
}

/// Так закрывались средние боты на третьем месяце: стройка считалась убытком дела.
#[test]
fn construction_is_not_a_loss() {
    let mut g = duel(3, Strength::Medium);
    build(&mut g, "farm_wheat");
    live(&mut g, 26);
    build(&mut g, "farm_wheat");
    g.world.companies[1].cash = 5e3;
    live(&mut g, 2);
    let company = &g.world.companies[1];
    assert!(company.turnover.cost > company.turnover.revenue + 50e3);
    let mut plan = Vec::new();
    assert!(!start_over(company, company.cash, &mut plan), "{plan:?}");

    // а настоящий убыток виден, и сносится именно убыточное, а не последнее
    let mut g = duel(3, Strength::Medium);
    let bad = build(&mut g, "hardware");
    build(&mut g, "farm_wheat");
    live(&mut g, 40);
    let company = &g.world.companies[1];
    assert!(start_over(company, 0.0, &mut plan));
    assert_eq!(plan, [Command::Demolish(bad)]);
}

#[test]
fn overstocked_units_are_not_upgraded() {
    let mut g = duel(3, Strength::Medium);
    build(&mut g, "farm_wheat");
    live(&mut g, 30);
    let upgrades = |g: &Game| {
        let mut plan = Vec::new();
        upgrade(&g.world.companies[1], &g.world.bots[0], 1e6, &mut plan);
        plan.len()
    };
    let crops = |g: &mut Game, done| {
        let units = g.world.companies[1].buildings[0].units.iter_mut().flatten();
        for u in units.filter(|u| u.kind.is_producing()) {
            (u.staff, u.report.done) = (f64::from(u.kind.workers(u.level)), done);
            u.stock = Default::default();
            u.stock.add(
                u.product.unwrap(),
                crate::company::Lot {
                    amount: 1000.0,
                    ..Default::default()
                },
            );
        }
    };
    crops(&mut g, 500.0);
    assert!(upgrades(&g) > 0);
    crops(&mut g, 100.0);
    assert_eq!(upgrades(&g), 0);
}

/// Так застревала победа: последний соперник с просрочкой строил дальше и никому не продавал акций.
#[test]
fn overdue_bot_sells_shares_and_stops_building() {
    let mut g = listed(Strength::Medium, 100e6);
    let w = &mut g.world;
    let stock = Stock::Public(CompanyId(1));
    w.companies[0].portfolio.shares.clear();
    w.companies[1].portfolio.shares.insert(stock, SHARES);
    w.borrow(CompanyId(1), 20e6, 60).unwrap();
    assert!(builds(&think(&g)));
    let me = &mut g.world.companies[1];
    me.cash = 1e6;
    me.credit.loans[0].missed = 3;
    let plan = think(&g);
    assert!(!builds(&plan), "{plan:?}");
    let sells = |c: &Command| matches!(c, Command::Finance(Finance::Ipo(..)));
    assert!(plan.iter().any(sells), "{plan:?}");
}

fn builds(plan: &[Command]) -> bool {
    let build = |c: &Command| matches!(c, Command::BuildTemplate { .. });
    plan.iter().any(build)
}

/// Акции бывшей корпорации лежат у биржи: без них её никто не скупит.
#[test]
fn bots_buy_shares_left_at_the_exchange() {
    let bought = (1..=100).any(|seed| {
        let mut g = listed(Strength::Medium, 200e6);
        let w = &mut g.world;
        w.seed = seed;
        let prey = Stock::Public(CompanyId(0));
        w.companies[0].portfolio.shares.insert(prey, 600_000);
        w.companies[0].day = 5 * crate::rivalry::YEAR;
        w.exchange.listings.get_mut(&prey).unwrap().inventory = 400_000;
        for action in think(&g) {
            let _ = g.act_for(&MAP, CompanyId(1), action);
        }
        g.world.companies[1].portfolio.held(prey) > 0
    });
    assert!(bought);
}

/// Компания бота — АО, у игрока её пакет.
fn listed(strength: Strength, cash: f64) -> Game {
    let mut g = duel(5, strength);
    let w = &mut g.world;
    for c in &mut w.companies {
        c.stage = CompanyStage::Limited;
        c.cash = 100e6;
    }
    w.upgrade_stage(CompanyId(0)).unwrap();
    w.upgrade_stage(CompanyId(1)).unwrap();
    w.companies[1].cash = cash;
    let stock = Stock::Public(CompanyId(1));
    let own = w.companies[1].portfolio.shares.get_mut(&stock).unwrap();
    *own = SHARES - 300_000;
    let shares = &mut w.companies[0].portfolio.shares;
    shares.insert(stock, 300_000);
    g
}

#[test]
fn any_bot_defends_itself() {
    for strength in ALL {
        for seed in 1..=5 {
            let mut g = listed(strength, 100e6);
            g.world.seed = seed;
            let price = g.world.least_bid(CompanyId(1));
            g.world.open_bid(CompanyId(0), CompanyId(1), price).unwrap();
            let plan = think(&g);
            let repels = plan.contains(&Command::Finance(Finance::Repel));
            assert!(repels, "{strength:?}: {plan:?}");
        }
    }
}

#[test]
fn hunter_names_a_price_the_owner_cannot_match() {
    // охотник — бот, жертва — игрок
    let hunt = |strength, owner_cash| {
        let mut g = listed(strength, 1e9);
        let w = &mut g.world;
        let prey = Stock::Public(CompanyId(0));
        w.companies[0].cash = owner_cash;
        w.companies[0].day = 5 * crate::rivalry::YEAR;
        w.companies[0]
            .portfolio
            .shares
            .insert(prey, SHARES - 400_000);
        w.companies[1].portfolio.shares.insert(prey, 400_000);
        think(&g).into_iter().find_map(|c| match c {
            Command::Finance(Finance::Bid(target, price)) => Some((target, price)),
            _ => None,
        })
    };
    for strength in ALL {
        let (target, price) = hunt(strength, 50e6).expect("скупка");
        assert_eq!(target, CompanyId(0));
        assert!(price * 400_000.0 > 50e6, "{price}");
        // заведомо слишком дорогая скупка не объявляется
        assert_eq!(hunt(strength, 900e6), None);
    }
}

#[test]
fn last_rival_is_worth_more_money() {
    // сколько денег может быть у жертвы, чтобы бот всё-таки решился
    let most = |others: bool| {
        let bids = |owner_cash: f64| {
            let mut g = listed(Strength::Medium, 1e9);
            let w = &mut g.world;
            let prey = Stock::Public(CompanyId(0));
            w.companies[0].cash = owner_cash;
            w.companies[0].day = 5 * crate::rivalry::YEAR;
            let own = &mut w.companies[0].portfolio.shares;
            own.insert(prey, SHARES - 400_000);
            w.companies[1].portfolio.shares.insert(prey, 400_000);
            if others {
                w.companies.push(Company::new(CompanyStage::Sole));
            }
            let bid = |c: &Command| matches!(c, Command::Finance(Finance::Bid(..)));
            think(&g).iter().any(bid)
        };
        (1..90).filter(|n| bids(f64::from(*n) * 10e6)).count()
    };
    let (usual, last) = (most(true), most(false));
    assert!(0 < usual && usual < last, "{usual} {last}");
}

#[test]
fn bid_counts_shares_and_bonds_that_vanish() {
    // пакет акций бота у жертвы и её облигации после слияния исчезнут: за них не переплачивают
    let bids = |pack: u32, bonds: f64| {
        let mut g = listed(Strength::Medium, 1e9);
        let w = &mut g.world;
        let (prey, own) = (Stock::Public(CompanyId(0)), Stock::Public(CompanyId(1)));
        w.companies[0].cash = 50e6;
        w.companies[0].day = 5 * crate::rivalry::YEAR;
        let shares = &mut w.companies[0].portfolio.shares;
        shares.insert(prey, SHARES - 400_000);
        shares.insert(own, pack);
        w.exchange.listings.get_mut(&own).unwrap().price = 1e5;
        w.companies[1].portfolio.shares.insert(prey, 400_000);
        w.companies.push(Company::new(CompanyStage::Sole));
        w.companies[2].portfolio.bonds.insert(CompanyId(0), bonds);
        let bid = |c: &Command| matches!(c, Command::Finance(Finance::Bid(..)));
        think(&g).iter().any(bid)
    };
    assert!(bids(0, 0.0));
    assert!(!bids(300_000, 0.0), "пакет акций");
    assert!(!bids(0, 1e12), "облигации");
}

#[test]
fn leftover_at_the_exchange_does_not_hide_other_shares() {
    let prey = Stock::Public(CompanyId(0));
    let bought = (1..=100).any(|seed| {
        let mut g = listed(Strength::Medium, 200e6);
        let w = &mut g.world;
        w.seed = seed;
        w.companies[0].day = 5 * crate::rivalry::YEAR;
        let listing = w.exchange.listings.get_mut(&prey).unwrap();
        listing.inventory = 50;
        let price = (listing.price * 110.0).ceil() / 100.0;
        let sell = Finance::Order(prey, Side::Sell, 200_000, price);
        g.act_for(&MAP, CompanyId(0), Command::Finance(sell))
            .unwrap();
        let buy = |c: &Command| matches!(c, Command::Finance(Finance::Order(s, Side::Buy, ..)) if *s == prey);
        think(&g).iter().any(buy)
    });
    assert!(bought);
}

#[test]
fn bidder_does_not_pay_the_defender() {
    let offers = |bid: bool| {
        (1..=300).any(|seed| {
            let mut g = listed(Strength::Medium, 1e9);
            let w = &mut g.world;
            w.seed = seed;
            let prey = Stock::Public(CompanyId(0));
            w.companies[0].day = 5 * crate::rivalry::YEAR;
            let shares = &mut w.companies[0].portfolio.shares;
            shares.insert(prey, SHARES - 250_000);
            w.companies[1].portfolio.shares.insert(prey, 250_000);
            if bid {
                let price = w.least_bid(CompanyId(0));
                w.open_bid(CompanyId(1), CompanyId(0), price).unwrap();
            } else {
                // скупать рано: бот только собирает пакет
                w.companies[0].cash = 2e9;
                w.companies[1].cash = 3e9;
            }
            let offer = |c: &Command| matches!(c, Command::Finance(Finance::Offer(..)));
            think(&g).iter().any(offer)
        })
    };
    assert!(offers(false));
    assert!(!offers(true));
}
