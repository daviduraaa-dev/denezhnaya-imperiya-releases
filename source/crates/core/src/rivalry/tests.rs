//! Поглощение, разорение, победа: права, деньги и ссылки на исчезнувшую компанию.

use std::sync::LazyLock;

use bevy_tasks::{TaskPool, TaskPoolBuilder};

use super::*;
use crate::bots::{Bot, CITIES, Strength, Tactic};
use crate::company::OwnedBuilding;
use crate::country::SEED;
use crate::finance::{BANKRUPT_CASH, OptionKind, Side};
use crate::setup::{Lineup, Setup};
use crate::{Building, BuildingId, CityId, Command, Company, CompanyStage, Game, PlotId};

static MAP: LazyLock<Country> = LazyLock::new(|| {
    let country = Country::new(&pool(4));
    country.prepare(&pool(4), &CITIES);
    country
});

const ME: CompanyId = CompanyId(0);
const RIVAL: CompanyId = CompanyId(1);
const OTHER: CompanyId = CompanyId(2);

fn pool(threads: usize) -> TaskPool {
    TaskPoolBuilder::new().num_threads(threads).build()
}

fn building(id: u32, nth: usize) -> OwnedBuilding {
    let city = MAP.city(CityId(0));
    let mut plots = (city.first_plot.0..city.first_plot.0 + city.plot_count()).map(PlotId);
    let plot = plots.nth(nth).unwrap();
    OwnedBuilding::new(BuildingId(id), Building::Office, plot)
}

/// Игрок и два бота, все — АО по 20 млн. Боты в тестах сами не ходят: день целиком не идёт.
fn world() -> World {
    let mut w = World::new(&MAP, SEED);
    w.companies.clear();
    for i in 0..3 {
        let mut c = Company::new(CompanyStage::Limited);
        c.name = Phrase::raw(format!("Компания {i}"));
        c.cash = 2e7;
        w.companies.push(c);
        if i > 0 {
            w.bots.push(Bot {
                company: CompanyId(i),
                strength: Strength::Medium,
                tactic: Tactic::Moderate,
                home: CITIES[0],
            });
        }
    }
    for id in [ME, RIVAL, OTHER] {
        w.upgrade_stage(id).unwrap();
    }
    w
}

/// Передать `count` акций компании `of` за деньги через вложение.
fn sell(w: &mut World, of: CompanyId, to: CompanyId, count: u32, amount: f64) {
    let share = (f64::from(count) + 0.5) / f64::from(SHARES);
    w.offer_investment(to, of, amount, share).unwrap();
    let id = w.companies[to.index()].portfolio.offers.last().unwrap().id;
    w.respond_investment(of, id, true).unwrap();
}

/// Все деньги мира: счета, заявки, скупки, вклады и биржа, минус долги банкам и ОФЗ.
fn money_of(w: &World) -> f64 {
    let own = |c: &Company| {
        c.cash
            + c.portfolio.reserved_cash()
            + c.portfolio.ofz.iter().map(|b| b.amount).sum::<f64>()
            + c.credit.deposits.iter().map(|d| d.amount).sum::<f64>()
            - c.credit
                .loans
                .iter()
                .map(|l| l.balance + l.fee)
                .sum::<f64>()
    };
    w.exchange.cash
        + w.companies.iter().map(own).sum::<f64>()
        + w.rivalry.bids.iter().map(|b| b.escrow).sum::<f64>()
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 0.01, "{a} и {b}");
}

/// Дождаться конца скупки.
fn finish(w: &mut World) {
    w.cities.day = w.rivalry.bids[0].ends;
    w.settle_bids();
}

#[test]
fn absorption_moves_everything_and_keeps_money() {
    let mut w = world();
    let country = &*MAP;
    w.companies[0].cash = 1e8;
    w.companies[0].buildings = vec![building(1, 10)];
    w.companies[0].next_building = 2;
    w.companies[1].buildings = vec![building(1, 20), building(2, 30)];
    w.companies[1].next_building = 3;
    let bank = crate::finance::Bank::State;
    w.take_loan(country, RIVAL, bank, 1e6, 60).unwrap();
    w.take_mortgage(country, RIVAL, bank, 5e4, 60, BuildingId(2))
        .unwrap();
    w.open_deposit(country, RIVAL, bank, 2e6, 12).unwrap();
    w.buy_ofz(RIVAL, 1e6, 36).unwrap();
    w.issue_bond(RIVAL, 1e6, 0.1, 36).unwrap();
    w.buy_bond(OTHER, RIVAL, 4e5).unwrap();
    // взаимное владение и посторонний держатель
    sell(&mut w, RIVAL, ME, 250_000, 5e6);
    sell(&mut w, ME, RIVAL, 100_000, 5e6);
    sell(&mut w, RIVAL, OTHER, 50_000, 1e6);
    // открытые заявки и опционы на обе стороны
    let stock = Stock::Public(RIVAL);
    w.ipo(RIVAL, 100_000, 15.0).unwrap();
    w.order(OTHER, stock, Side::Buy, 1000, 5.0).unwrap();
    w.buy_option(OTHER, stock, OptionKind::Call, 1.0, 90, 100)
        .unwrap();

    let price = w.least_bid(RIVAL);
    assert!(w.open_bid(ME, RIVAL, price * 0.9).is_err());
    let before = money_of(&w);
    w.open_bid(ME, RIVAL, price).unwrap();
    close(money_of(&w), before);
    assert!(w.open_bid(ME, RIVAL, price).is_err());
    assert!(w.order(ME, stock, Side::Sell, 10, 1.0).is_err());
    assert!(w.is_bot(RIVAL));
    let other = w.companies[2].cash + w.companies[2].portfolio.reserved_cash();
    finish(&mut w);

    // облигации перешли покупателю, кредиты и ипотека тоже: в сумме ничего не появилось и не пропало
    close(money_of(&w), before);
    let me = &w.companies[0];
    assert_eq!(me.buildings.len(), 3);
    let ids: Vec<_> = me.buildings.iter().map(|b| b.id.0).collect();
    assert_eq!(ids, [1, 2, 3]);
    assert_eq!(me.next_building, 4);
    // люди купленных предприятий встревожены, у своих всё по-прежнему
    let spirit = |i: usize| me.buildings[i].spirit.value;
    assert_eq!(spirit(0), crate::spirit::START);
    assert!(spirit(1) < 45.0 && spirit(2) < 45.0);
    assert_eq!(me.credit.loans.len(), 2);
    assert_eq!(me.credit.loans[1].collateral, Some(BuildingId(3)));
    assert_eq!(me.credit.deposits.len(), 1);
    assert_eq!(me.portfolio.ofz.len(), 1);
    assert!(me.portfolio.issue.is_some());
    // свои акции вернулись от поглощённой
    assert_eq!(me.portfolio.held(Stock::Public(ME)), SHARES);
    let other_now = &w.companies[2];
    assert_eq!(other_now.portfolio.bonds.get(&ME), Some(&4e5));
    assert!(other_now.portfolio.options.is_empty() && other_now.portfolio.orders.is_empty());
    assert!(other_now.cash >= other + 50_000.0 * price - 0.01);
    assert!(!w.exchange.listings.contains_key(&stock));
    assert!(w.companies.iter().all(|c| c.portfolio.held(stock) == 0));
    assert!(!w.is_bot(RIVAL) && w.rivalry.closed(RIVAL));
    assert_eq!(w.rivalry.absorbed_by(ME).collect::<Vec<_>>(), [RIVAL]);
    let gone = &w.companies[1];
    assert!(gone.away && gone.buildings.is_empty() && gone.cash == 0.0);
    assert_eq!(gone.name.ru(), "Компания 1");
    assert!(w.rivalry.valid(&w));
}

#[test]
fn owner_can_repel_the_bid_and_gets_a_truce() {
    let mut w = world();
    w.companies[0].cash = 1e8;
    sell(&mut w, RIVAL, ME, 240_000, 5e6);
    let price = w.least_bid(RIVAL);
    assert!(w.open_bid(ME, RIVAL, price).is_err(), "пакета ещё мало");
    sell(&mut w, RIVAL, ME, 10_000, 1e5);
    let price = w.least_bid(RIVAL);
    let before = money_of(&w);
    assert!(w.repel_bid(RIVAL).is_err());
    w.open_bid(ME, RIVAL, price).unwrap();
    let cash = w.companies[0].cash;
    let escrow = w.escrow(ME);
    w.repel_bid(RIVAL).unwrap();
    close(money_of(&w), before);
    close(w.companies[0].cash, cash + escrow + 250_000.0 * price);
    assert_eq!(w.companies[1].portfolio.held(Stock::Public(RIVAL)), SHARES);
    assert!(w.rivalry.bids.is_empty());
    sell(&mut w, RIVAL, ME, 300_000, 5e6);
    let again = |w: &mut World| {
        let price = w.least_bid(RIVAL);
        w.open_bid(ME, RIVAL, price)
    };
    assert!(again(&mut w).is_err(), "год компанию не трогают");
    w.cities.day += TRUCE_DAYS;
    again(&mut w).unwrap();
}

#[test]
fn ruin_pays_banks_then_bonds_then_shareholders() {
    let mut w = world();
    let stock = Stock::Public(RIVAL);
    sell(&mut w, RIVAL, OTHER, 100_000, 2e6);
    w.issue_bond(RIVAL, 1e6, 0.1, 36).unwrap();
    w.buy_bond(OTHER, RIVAL, 1e6).unwrap();
    w.take_loan(&MAP, RIVAL, crate::finance::Bank::State, 3e6, 60)
        .unwrap();
    // хватает банку и облигациям, акционерам — остаток
    w.companies[1].cash = 6e6;
    let before = w.exchange.cash;
    let other = w.companies[2].cash;
    w.wind_up(RIVAL);
    let rest = 6e6 - 3e6 - 1e6;
    close(w.companies[2].cash, other + 1e6 + rest * 0.1);
    close(w.exchange.cash, before + rest * 0.9);
    assert!(!w.exchange.listings.contains_key(&stock));
    assert!(w.rivalry.fates[0].by.is_none() && !w.is_bot(RIVAL));
    assert!(
        matches!(w.rivalry.stories.last().unwrap().story, Story::Ruined { company, .. } if company == RIVAL)
    );

    // денег меньше долга банку: остальным ничего
    let mut w = world();
    sell(&mut w, RIVAL, OTHER, 100_000, 2e6);
    w.issue_bond(RIVAL, 1e6, 0.1, 36).unwrap();
    w.buy_bond(OTHER, RIVAL, 1e6).unwrap();
    w.take_loan(&MAP, RIVAL, crate::finance::Bank::State, 3e6, 60)
        .unwrap();
    w.companies[1].cash = 2e6;
    let other = w.companies[2].cash;
    w.wind_up(RIVAL);
    close(w.companies[2].cash, other);
    assert!(w.companies[2].portfolio.bonds.is_empty());
}

/// Разорение не бросает чужие деньги: скупка снимается, внесённое возвращается.
#[test]
fn ruin_cancels_bids_of_both_sides() {
    for gone in [RIVAL, OTHER] {
        let mut w = world();
        w.companies[2].cash = 1e8;
        sell(&mut w, RIVAL, OTHER, 300_000, 5e6);
        let price = w.least_bid(RIVAL);
        w.open_bid(OTHER, RIVAL, price).unwrap();
        w.wind_up(gone);
        assert!(w.rivalry.bids.is_empty());
        if gone == RIVAL {
            assert!(w.companies[2].cash > 9e7);
        }
    }
}

#[test]
fn victory_needs_an_absorbed_rival_and_happens_once() {
    let players = [ME];
    // все разорились сами: побеждать некого
    let mut w = world();
    w.wind_up(RIVAL);
    w.wind_up(OTHER);
    w.crown(&players);
    assert!(w.rivalry.winners.is_empty() && w.rivalry.recaps.is_empty());

    let mut w = world();
    w.companies[0].cash = 1e8;
    sell(&mut w, RIVAL, ME, 250_000, 5e6);
    let price = w.least_bid(RIVAL);
    w.open_bid(ME, RIVAL, price).unwrap();
    finish(&mut w);
    w.crown(&players);
    assert!(w.rivalry.winners.is_empty(), "ещё жив соперник");
    w.wind_up(OTHER);
    w.crown(&players);
    assert_eq!(w.rivalry.winners, [ME]);
    assert_eq!(w.rivalry.recap(ME).unwrap().ending, Ending::Victory);
    // «Продолжить» закрывает итоги навсегда
    let mut game = Game::with_setup(&MAP, SEED, &Setup::alone());
    game.world = w;
    game.apply(&MAP, Command::Continue, std::time::Duration::ZERO)
        .unwrap();
    game.world.crown(&players);
    assert!(game.world.rivalry.recaps.is_empty());
}

#[test]
fn absorbed_player_starts_over_with_the_payment() {
    let mut w = world();
    w.companies[1].cash = 1e8;
    w.companies[0].day = 900;
    w.companies[0].buildings = vec![building(1, 10)];
    sell(&mut w, ME, RIVAL, 250_000, 5e6);
    let price = w.least_bid(ME);
    w.open_bid(RIVAL, ME, price).unwrap();
    // пока игрок не в игре, срок стоит
    w.companies[0].away = true;
    let ends = w.rivalry.bids[0].ends;
    w.cities.day = ends;
    w.settle_bids();
    assert_eq!(w.rivalry.bids[0].ends, ends + 1);
    w.companies[0].away = false;
    finish(&mut w);
    let me = &w.companies[0];
    close(me.cash, 750_000.0 * price);
    assert_eq!((me.day, me.stage), (0, CompanyStage::Sole));
    assert!(me.buildings.is_empty() && !me.away && !w.rivalry.closed(ME));
    assert_eq!(w.companies[1].buildings.len(), 1);
    let recap = w.rivalry.recap(ME).unwrap();
    assert!(matches!(recap.ending, Ending::Absorbed(_, paid) if (paid - me.cash).abs() < 0.01));
    assert_eq!(recap.lived, 900);
}

#[test]
fn ruined_player_starts_over_in_the_same_party() {
    let mut w = world();
    w.companies[0].cash = -5e6;
    w.wind_up(ME);
    let me = &w.companies[0];
    assert_eq!(me.cash, BANKRUPT_CASH);
    assert_eq!(me.stage, CompanyStage::Sole);
    assert_eq!(w.rivalry.recap(ME).unwrap().ending, Ending::Ruined);
    assert!(!w.rivalry.closed(ME) && w.bots.len() == 2);
}

#[test]
fn player_is_warned_before_ruin() {
    let mut w = world();
    w.warn(ME);
    assert!(w.rivalry.stories.is_empty());
    w.companies[0].credit.overdraft_days = 10;
    w.warn(ME);
    let last = w.rivalry.stories.last().unwrap();
    assert!(matches!(
        last.story,
        Story::Danger {
            why: Danger::Overdraft(50),
            ..
        }
    ));
    assert!(
        w.news.world.iter().all(|n| n.text != last.text),
        "это дело только игрока"
    );
}

/// Корпорация становится соперником: акции у держателей те же, всего их по-прежнему миллион.
#[test]
fn corporation_grows_into_a_rival() {
    let country = &*MAP;
    let mut w = world();
    let npc = Npc::Food;
    w.order(ME, Stock::Npc(npc), Side::Buy, 1000, 1e6)
        .unwrap_err();
    let price = w.exchange.listings[&Stock::Npc(npc)].value * 1.02;
    w.order(ME, Stock::Npc(npc), Side::Buy, 1000, price)
        .unwrap();
    w.rivalry.awakening = Some((npc, 30));
    w.cities.day = 29;
    assert!(w.awaken(country).is_none());
    w.cities.day = 30;
    let id = w.awaken(country).unwrap();
    assert!(w.is_bot(id));
    let stock = Stock::Public(id);
    assert!(!w.exchange.listings.contains_key(&Stock::Npc(npc)));
    let held: u32 = w.companies.iter().map(|c| c.portfolio.held(stock)).sum();
    assert_eq!(held + w.exchange.listings[&stock].inventory, SHARES);
    assert_eq!(w.companies[0].portfolio.held(stock), 1000);
    assert!(w.companies[id.index()].cash > 0.0);
    // без ботов в партии корпорации остаются корпорациями
    let mut alone = World::new(country, SEED);
    alone.setup = Setup::alone();
    for day in (0..40 * YEAR).step_by(30) {
        alone.cities.day = day;
        assert!(alone.awaken(country).is_none() && alone.rivalry.awakening.is_none());
    }
}

/// Живая партия на много лет: одинакова на любом числе потоков, сохраняется и продолжается.
#[test]
fn long_party_is_the_same_on_any_number_of_threads() {
    let run = |threads| {
        let setup = Setup {
            bots: Lineup {
                strong: 3,
                medium: 4,
                weak: 2,
            },
            ..Setup::default()
        };
        let mut game = Game::with_setup(&MAP, 3, &setup);
        let pool = pool(threads);
        for _ in 0..720 {
            game.run_day(&MAP, &pool);
        }
        game
    };
    let (one, many) = (run(1), run(16));
    assert!(postcard::to_allocvec(&one).unwrap() == postcard::to_allocvec(&many).unwrap());
    assert!(one == many);
    // боты дошли до биржи
    let w = &one.world;
    let public = |b: &&Bot| w.companies[b.company.index()].stage == CompanyStage::Public;
    assert!(w.bots.iter().filter(public).count() >= 2);
    let traded = w.bots.iter().any(|b| {
        let p = &w.companies[b.company.index()].portfolio;
        p.shares.len() > 1 || !p.ofz.is_empty() || p.dividend > 0.0
    });
    assert!(traded);

    let dir = std::env::temp_dir().join(format!("di-rivals-{}", std::process::id()));
    let store = crate::save::Store::new(&dir);
    let slot = crate::save::Slot::FIRST;
    store.save(slot, &one, &MAP).unwrap();
    let mut loaded = store.load(slot, &MAP).unwrap().unwrap().game;
    assert!(loaded == one);
    let mut one = one;
    let pool = pool(4);
    for _ in 0..40 {
        one.run_day(&MAP, &pool);
        loaded.run_day(&MAP, &pool);
    }
    assert!(loaded == one);
    std::fs::remove_dir_all(dir).unwrap();
}

/// В партиях прежних версий боты не росли до АО: богатые остаются, неудачники уходят по одному.
#[test]
fn old_party_keeps_rich_bots_and_loses_failures_one_by_one() {
    let mut w = world();
    let mut third = Company::new(CompanyStage::Sole);
    third.name = Phrase::raw("Компания 3".to_owned());
    w.companies.push(third);
    w.bots.push(Bot {
        company: CompanyId(3),
        ..w.bots[0]
    });
    for c in &mut w.companies[1..] {
        c.stage = CompanyStage::Sole;
        c.day = 12 * YEAR;
        c.cash = 1e6;
    }
    w.companies[1].cash = 3e8;
    w.close_empty_bots();
    assert!(w.is_bot(RIVAL) && !w.is_bot(OTHER) && w.is_bot(CompanyId(3)));
    w.close_empty_bots();
    assert_eq!(w.bots.len(), 1);
}

#[test]
fn bid_on_an_absent_owner_does_not_lock_the_money_forever() {
    let mut w = world();
    w.companies[1].cash = 1e8;
    sell(&mut w, ME, RIVAL, 250_000, 5e6);
    let before = money_of(&w);
    let price = w.least_bid(ME);
    w.open_bid(RIVAL, ME, price).unwrap();
    w.companies[0].away = true;
    for _ in 0..=BID_DAYS {
        w.cities.day += 1;
        w.settle_bids();
    }
    assert!(w.rivalry.bids.is_empty() && !w.rivalry.closed(ME));
    close(money_of(&w), before);
}

/// Два выпуска облигаций складываются: держатели ничего не теряют, долг виден в цене и в итогах.
#[test]
fn bonds_of_the_absorbed_join_the_own_issue() {
    let mut w = world();
    w.companies[0].cash = 1e8;
    sell(&mut w, RIVAL, ME, 250_000, 5e6);
    let clean = w.fair_price(RIVAL);
    w.issue_bond(ME, 2e6, 0.1, 12).unwrap();
    w.buy_bond(OTHER, ME, 1e6).unwrap();
    w.issue_bond(RIVAL, 4e6, 0.2, 36).unwrap();
    w.buy_bond(OTHER, RIVAL, 3e6).unwrap();
    // занятые деньги компанию не удорожают
    close(w.fair_price(RIVAL), clean);
    let price = w.least_bid(RIVAL);
    let before = money_of(&w);
    w.open_bid(ME, RIVAL, price).unwrap();
    finish(&mut w);
    close(money_of(&w), before);
    let issue = w.companies[0].portfolio.issue.unwrap();
    assert_eq!((issue.amount, issue.left), (6e6, 36));
    close(issue.coupon, (0.1 * 1e6 + 0.2 * 3e6) / 4e6);
    close(w.bonds_sold(ME), 4e6);
    assert!(matches!(
        w.rivalry.stories.last().unwrap().story,
        Story::Absorbed { debt, .. } if debt == 3e6
    ));
}

#[test]
fn owner_cannot_buy_own_shares_during_the_bid() {
    let mut w = world();
    w.companies[1].cash = 1e8;
    sell(&mut w, ME, RIVAL, 250_000, 5e6);
    let stock = Stock::Public(ME);
    w.order(ME, stock, Side::Buy, 100, 1.0).unwrap();
    let price = w.least_bid(ME);
    w.open_bid(RIVAL, ME, price).unwrap();
    assert!(w.companies[0].portfolio.orders.is_empty());
    assert!(w.order(ME, stock, Side::Buy, 100, 1.0).is_err());
}

/// Компания в долгах уходит за гроши, но игроку есть на что начать заново.
#[test]
fn cheaply_absorbed_player_can_start_over() {
    let mut w = world();
    sell(&mut w, ME, RIVAL, 250_000, 5e6);
    w.companies[0].cash = 1000.0;
    let before = money_of(&w);
    let price = w.least_bid(ME);
    w.open_bid(RIVAL, ME, price).unwrap();
    finish(&mut w);
    assert_eq!(w.companies[0].cash, BANKRUPT_CASH);
    close(money_of(&w), before);
}

/// Должник платит держателю-банкроту сколько есть, а здания поглощённых не считаются построенными.
#[test]
fn ruined_bond_holder_is_paid_what_the_issuer_has() {
    let mut w = world();
    w.issue_bond(ME, 5e6, 0.1, 36).unwrap();
    w.buy_bond(RIVAL, ME, 5e6).unwrap();
    w.companies[0].cash = 1e6;
    let before = money_of(&w);
    w.wind_up(RIVAL);
    close(w.companies[0].cash, 0.0);
    close(money_of(&w), before);

    w.companies[0].cash = 1e8;
    w.companies[0].buildings = vec![building(1, 10)];
    w.companies[0].next_building = 2;
    w.companies[2].buildings = vec![building(1, 20), building(2, 30)];
    sell(&mut w, OTHER, ME, 250_000, 5e6);
    let price = w.least_bid(OTHER);
    w.open_bid(ME, OTHER, price).unwrap();
    finish(&mut w);
    w.crown(&[ME]);
    assert_eq!(w.rivalry.recap(ME).unwrap().built, 1);
}
