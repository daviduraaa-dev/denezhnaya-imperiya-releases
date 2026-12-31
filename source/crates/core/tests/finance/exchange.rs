//! Биржевые проверки из server/Tests.lua и инварианты расчётов.

use crate::{A, B, C, close, live, world};
use di_core::finance::*;
use di_core::random::Random;
use di_core::{CompanyId, CompanyStage, World};

pub(super) const STOCK: Stock = Stock::Public(A);
pub(super) const FOOD: Stock = Stock::Npc(Npc::Food);

pub(super) fn listed() -> World {
    let mut w = world(3);
    w.companies[0].cash = 2e7;
    w.upgrade_stage(A).unwrap();
    w.upgrade_stage(A).unwrap();
    w
}

pub(super) fn invested() -> World {
    let mut w = listed();
    w.offer_investment(B, A, 100_000.0, 0.05).unwrap();
    let offer = w.companies[1].portfolio.offers[0].id;
    w.respond_investment(A, offer, true).unwrap();
    w.ipo(A, 440_000, 12.0).unwrap();
    w.order(B, STOCK, Side::Buy, 1000, 13.0).unwrap();
    w
}

fn cash(w: &World) -> f64 {
    w.exchange.cash
        + w.companies
            .iter()
            .map(|c| c.cash + c.portfolio.reserved_cash())
            .sum::<f64>()
}

#[test]
fn stages_require_capital_and_publish_once() {
    let mut w = world(1);
    assert!(w.upgrade_stage(A).is_err());
    w.companies[0].cash = 2e6;
    w.upgrade_stage(A).unwrap();
    assert_eq!(w.companies[0].stage, CompanyStage::Limited);
    assert!(w.upgrade_stage(A).is_err());
    assert!(w.ipo(A, 1000, 1.5).is_err());
    w.companies[0].cash = 1e7;
    w.companies[0].open_deposit(1e6, 3).unwrap();
    w.upgrade_stage(A).unwrap();
    assert!(w.upgrade_stage(A).is_err());
    close(w.exchange.listings[&STOCK].price, 10.0);
    w.ipo(A, 100, 5.0).unwrap();
    live(&mut w, 1);
    assert_eq!(w.companies[0].portfolio.available(STOCK), SHARES - 100);
}

#[test]
fn offers_ipo_and_dividends_include_shares_for_sale() {
    let mut w = listed();
    assert!(w.offer_investment(B, A, 100_000.0, 0.6).is_err());
    assert!(w.ipo(A, 1000, 25.0).is_err());
    assert!(w.ipo(A, 1000, 9.99).is_err());
    w.offer_investment(B, A, 100_000.0, 0.05).unwrap();
    let id = w.companies[1].portfolio.offers[0].id;
    close(w.net_worth(B), 1e6);
    close(w.companies[1].cash, 900_000.0);
    assert!(w.respond_investment(C, id, true).is_err());
    w.respond_investment(A, id, true).unwrap();
    assert!(w.respond_investment(A, id, true).is_err());
    assert!(w.cancel_investment(B, id).is_err());
    assert!(w.ipo(A, 440_001, 12.0).is_err());
    w.ipo(A, 440_000, 12.0).unwrap();
    assert!(w.ipo(A, 1, 12.0).is_err());
    w.order(B, STOCK, Side::Buy, 1000, 13.0).unwrap();
    assert_eq!(w.companies[0].portfolio.orders[0].count, 439_000);
    close(w.companies[0].cash, 20_112_000.0);
    close(w.companies[1].cash, 888_000.0);
    close(w.net_worth(B), 1_500_000.0);
    w.order(B, STOCK, Side::Sell, 50_000, 15.0).unwrap();
    assert!(w.order(B, STOCK, Side::Sell, 1001, 15.0).is_err());
    w.set_dividend(A, 0.5).unwrap();
    w.companies[0].turnover.revenue = 300_000.0;
    w.companies[0].turnover.cost = 100_000.0;
    live(&mut w, 31);
    close(w.companies[0].cash, 20_112_000.0 - 5100.0);
    close(w.companies[1].cash, 888_000.0 + 5100.0);
    close(cash(&w), 22e6);
}

#[test]
fn rejected_and_cancelled_offers_release_cash_once() {
    let mut w = listed();
    for _ in 0..2 {
        w.offer_investment(B, A, 20_000.0, 0.1).unwrap();
    }
    let ids: Vec<_> = w.incoming_offers(A).map(|(_, o)| o.id).collect();
    w.ipo(A, 450_000, 12.0).unwrap();
    assert!(w.respond_investment(A, ids[0], true).is_err());
    w.respond_investment(A, ids[0], false).unwrap();
    w.cancel_investment(B, ids[1]).unwrap();
    assert!(w.respond_investment(A, ids[1], true).is_err());
    close(w.companies[1].cash, 1e6);
    assert_eq!(w.incoming_offers(A).count(), 0);
}

#[test]
fn best_price_then_first_in_line_and_partial_cancellation() {
    let mut w = listed();
    w.order(C, STOCK, Side::Buy, 10, 11.0).unwrap();
    w.order(B, STOCK, Side::Buy, 10, 11.0).unwrap();
    w.order(B, STOCK, Side::Buy, 10, 12.0).unwrap();
    w.ipo(A, 17, 10.0).unwrap();
    close(w.companies[0].cash, 2e7 + 197.0);
    assert_eq!(w.companies[1].portfolio.held(STOCK), 10);
    assert_eq!(w.companies[2].portfolio.held(STOCK), 7);
    let bids = w.order_book(STOCK, Side::Buy);
    assert_eq!((bids[0].0, bids[0].1.count), (C, 3));
    assert!(w.cancel_order(B, bids[0].1.id).is_err());
    w.cancel_order(C, bids[0].1.id).unwrap();
    assert!(w.cancel_order(C, bids[0].1.id).is_err());
    close(w.companies[2].cash, 1e6 - 77.0);
    close(cash(&w), 22e6);
}

#[test]
fn margin_call_sells_and_repays_the_exchange() {
    let mut w = world(1);
    let set_price = |w: &mut World, price| {
        let r = w.exchange.listings.get_mut(&FOOD).unwrap();
        r.value = price;
        r.price = price;
    };
    set_price(&mut w, 10.0);
    w.order(A, FOOD, Side::Buy, 5000, 10.2).unwrap();
    assert!(w.buy_on_margin(A, FOOD, 20_000, 10.2).is_err());
    w.buy_on_margin(A, FOOD, 4000, 10.2).unwrap();
    close(w.companies[0].portfolio.margin, 40_400.0);
    set_price(&mut w, 5.0);
    assert!(w.margin_call(A));
    let debt = w.companies[0].portfolio.margin;
    assert!(debt > 0.0 && debt < 40_400.0);
    assert!((w.holdings(A) - debt) / w.holdings(A) >= MARGIN_CALL);
    assert!(!w.margin_call(A));
    w.repay_margin(A, 1e6).unwrap();
    close(w.companies[0].portfolio.margin, 0.0);
    close(cash(&w), 1e6);
}

#[test]
fn calls_and_puts_are_paid_once_at_expiry() {
    let mut w = world(1);
    let call = OptionKind::Call;
    assert!(
        call.premium(10.0, 10.0, 30.0 / 360.0, 0.6) > call.premium(10.0, 10.0, 30.0 / 360.0, 0.2)
    );
    w.exchange.listings.get_mut(&FOOD).unwrap().price = 10.0;
    for kind in [call, OptionKind::Put] {
        w.buy_option(A, FOOD, kind, 1.0, 30, 100).unwrap();
    }
    let paid = 1e6 - w.companies[0].cash;
    assert!(paid > 0.0 && paid < 1000.0);
    live(&mut w, 29);
    assert_eq!(w.companies[0].portfolio.options.len(), 2);
    w.exchange.listings.get_mut(&FOOD).unwrap().price = 15.0;
    live(&mut w, 2);
    assert!(w.companies[0].portfolio.options.is_empty());
    close(w.companies[0].cash, 1e6 - paid + 500.0);
    close(cash(&w), 1e6);
}

#[test]
fn bond_default_and_new_issue_are_separate() {
    let mut w = listed();
    w.issue_bond(A, 200_000.0, 0.12, 12).unwrap();
    assert!(w.buy_bond(A, A, 1000.0).is_err());
    w.buy_bond(B, A, 150_000.0).unwrap();
    w.buy_bond(B, A, 50_000.0).unwrap();
    assert!(w.buy_bond(C, A, 1000.0).is_err());
    w.companies[0].cash = 0.0;
    live(&mut w, 30);
    assert!(w.companies[0].portfolio.issue.is_none());
    assert!(w.companies[1].portfolio.bonds.is_empty());
    close(w.companies[0].credit.rating, START_RATING - DEFAULT_PENALTY);
    close(w.companies[1].cash, 800_000.0);
    w.companies[0].cash = 1e6;
    w.issue_bond(A, 200_000.0, 0.12, 12).unwrap();
    close(w.bonds_sold(A), 0.0);
}

#[test]
fn coupons_redemption_and_early_ofz_sale() {
    let mut w = listed();
    w.issue_bond(A, 300_000.0, 0.12, 12).unwrap();
    w.buy_bond(B, A, 100_000.0).unwrap();
    w.buy_bond(C, A, 200_000.0).unwrap();
    w.buy_ofz(B, 100_000.0, 12).unwrap();
    w.buy_ofz(C, 100_000.0, 36).unwrap();
    let id = w.companies[2].portfolio.ofz[0].id;
    w.sell_ofz(C, id).unwrap();
    assert!(w.sell_ofz(C, id).is_err());
    live(&mut w, 360);
    close(w.companies[0].cash, 2e7 - 36_000.0);
    close(w.companies[1].cash, 1e6 + 12_000.0 + 7500.0);
    close(w.companies[2].cash, 1e6 + 24_000.0 - 1000.0);
    close(cash(&w), 22e6);
    assert!(w.companies[0].portfolio.issue.is_none());
    assert!(w.companies[1].portfolio.ofz.is_empty());
    assert_eq!(w.bonds_sold(A), 0.0);
}

#[test]
fn bankruptcy_delists_and_releases_reserves_before_relisting() {
    let mut w = invested();
    w.order(A, FOOD, Side::Buy, 100, 60.0).unwrap();
    w.order(A, FOOD, Side::Sell, 50, 100.0).unwrap();
    w.order(B, STOCK, Side::Sell, 100, 18.0).unwrap();
    w.issue_bond(A, 1e6, 0.1, 12).unwrap();
    w.buy_bond(B, A, 5000.0).unwrap();
    w.buy_option(C, STOCK, OptionKind::Call, 1.0, 90, 100)
        .unwrap();
    w.order(C, STOCK, Side::Buy, 100, 10.0).unwrap();
    w.offer_investment(C, A, 50_000.0, 0.02).unwrap();
    let remaining = w.companies[2].cash;
    w.exchange.listings.get_mut(&STOCK).unwrap().price = 15.0;
    let owner = &mut w.companies[0];
    owner.day = 29;
    owner.cash = -1e6;
    owner.credit.rating = -10.0;
    live(&mut w, 1);
    assert_eq!(w.companies[0].stage, CompanyStage::Sole);
    close(w.companies[0].cash, BANKRUPT_CASH);
    assert!(!w.exchange.listings.contains_key(&STOCK));
    assert_eq!(w.exchange.listings[&FOOD].inventory, NPC_FLOAT);
    close(w.companies[2].cash, remaining + 51_000.0 + 300.0);
    for c in &w.companies {
        assert_eq!(c.portfolio, Portfolio::default());
    }
    w.companies[0].cash = 2e7;
    w.upgrade_stage(A).unwrap();
    w.upgrade_stage(A).unwrap();
    assert_eq!(w.companies[0].portfolio.held(STOCK), SHARES);
    assert_eq!(w.companies[1].portfolio.held(STOCK), 0);
}

#[test]
fn invalid_arguments_do_not_change_balances_or_books() {
    let mut w = listed();
    let before = w.clone();
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1.0] {
        assert!(w.order(A, STOCK, Side::Sell, 10, bad).is_err());
        assert!(w.ipo(A, 100, bad).is_err());
        assert!(w.set_dividend(A, bad).is_err());
        assert!(w.buy_ofz(B, bad, 12).is_err());
        assert!(w.issue_bond(A, 1e6, bad, 12).is_err());
        assert!(
            w.buy_option(A, FOOD, OptionKind::Put, bad, 90, 100)
                .is_err()
        );
        assert!(w.offer_investment(B, A, 1e4, bad).is_err());
    }
    assert!(w.order(B, FOOD, Side::Buy, 0, 12.0).is_err());
    assert!(w.order(B, Stock::Public(C), Side::Buy, 1, 1.0).is_err());
    assert!(w == before);
}

#[test]
fn ten_thousand_actions_conserve_money_and_shares() {
    let mut w = invested();
    let start = cash(&w);
    let mut rng = Random::new(1990);
    for _ in 0..10_000 {
        let id = CompanyId(rng.integer(0, 2) as u32);
        let stock = if rng.integer(0, 1) == 0 { STOCK } else { FOOD };
        let price = f64::from(rng.integer(5, 55));
        let count = rng.integer(1, 1000) as u32;
        let p = &w.companies[id.index()].portfolio;
        let _result = match rng.integer(0, 12) {
            0 | 1 => w.order(id, stock, Side::Buy, count, price),
            2 | 3 => w.order(id, stock, Side::Sell, count, price),
            4 => w.buy_on_margin(id, stock, count, price),
            5 => w.repay_margin(id, 500.0),
            6 => w.offer_investment(id, A, 5000.0, 0.002),
            7 => {
                let offer = w.incoming_offers(A).next().map_or(0, |(_, o)| o.id);
                w.respond_investment(A, offer, rng.integer(0, 1) == 1)
            }
            8 => w.buy_ofz(id, 1500.0, 12),
            9 => w.sell_ofz(id, p.ofz.first().map_or(0, |b| b.id)),
            10 => w.buy_option(id, stock, OptionKind::Call, 1.0, 30, count),
            _ => w.cancel_order(id, p.orders.first().map_or(0, |o| o.id)),
        };
        assert!((cash(&w) - start).abs() < 1e-5);
        for (stock, total) in [(STOCK, SHARES), (FOOD, NPC_FLOAT)] {
            let held: u32 = w.companies.iter().map(|c| c.portfolio.held(stock)).sum();
            assert_eq!(held + w.exchange.listings[&stock].inventory, total);
        }
        assert!(w.companies[0].portfolio.available(STOCK) >= CONTROL);
    }
}

#[test]
fn simultaneous_bankruptcies_do_not_refund_the_new_companies() {
    let mut w = listed();
    w.offer_investment(B, A, 20_000.0, 0.02).unwrap();
    w.order(B, STOCK, Side::Buy, 10, 10.0).unwrap();
    w.buy_option(B, STOCK, OptionKind::Call, 0.9, 30, 10)
        .unwrap();
    let reserved = w.companies[1].portfolio.reserved_cash();
    let cash = w.exchange.cash;
    for c in &mut w.companies[..2] {
        c.day = 29;
        c.cash = -100.0;
        c.credit.rating = -10.0;
    }
    live(&mut w, 1);
    // минус на счёте B с процентами за день сначала гасится возвращённым резервом
    let overdraft = 100.0 * (1.0 + (w.companies[2].credit.key + 0.18) / 360.0);
    close(w.exchange.cash, cash + reserved - overdraft);
    for c in &w.companies[..2] {
        close(c.cash, BANKRUPT_CASH);
        assert_eq!(c.portfolio, Portfolio::default());
    }
}
