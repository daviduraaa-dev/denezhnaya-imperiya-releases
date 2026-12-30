//! Госбанк: проверки из `server/Tests.lua`.

use di_core::company::Company;
use di_core::finance::{BANKRUPT_CASH, BANKRUPT_RATING, annuity, building_value, key_rate};
use di_core::{Building, BuildingId, DepositId, Line, Source, Unit, UnitKind, UnitRef, World};

use crate::{A, COUNTRY, building, close, live, unit, world};

fn one(world: &mut World) -> &mut Company {
    &mut world.companies[0]
}

#[test]
fn annuity_and_key_rate() {
    assert!((annuity(120_000.0, 0.12, 12) - 10_661.85).abs() < 0.1);
    assert_eq!(annuity(1200.0, 0.0, 12), 100.0);
    let key = |economy: f64| key_rate(0, [economy; 3].into_iter());
    close(key(1.0), 0.075);
    assert!(key(0.5) > key(1.0));
    assert_eq!(key(0.0), 0.175);
}

#[test]
fn deposits_grow_and_return() {
    let mut world = world(1);
    one(&mut world).credit.key = 0.1;
    one(&mut world).open_deposit(100_000.0, 0).unwrap();
    one(&mut world).open_deposit(100_000.0, 3).unwrap();
    assert_eq!(one(&mut world).cash, 800_000.0);
    assert!(one(&mut world).open_deposit(5e6, 0).is_err());
    live(&mut world, 30);
    let [demand, term] = &world.companies[0].credit.deposits[..] else {
        panic!("вкладов не два");
    };
    assert!(demand.amount > 100_000.0 && term.amount > demand.amount);
    let term = term.id;
    let text = world.withdraw(A, term).unwrap();
    assert_eq!(text, "Вклад закрыт: $100 000 (досрочно, без процентов)");
    assert_eq!(one(&mut world).cash, 900_000.0);
    assert!(world.withdraw(A, term).is_err());

    let mut world = crate::world(1);
    one(&mut world).open_deposit(100_000.0, 3).unwrap();
    live(&mut world, 90);
    let company = one(&mut world);
    assert!(company.credit.deposits.is_empty() && company.cash > 1e6);
    assert_eq!(company.notices.len(), 1);
}

#[test]
fn bad_sums_and_terms_are_refused() {
    let mut world = world(1);
    let before = world.clone();
    for amount in [f64::NAN, f64::INFINITY, -5000.0, 0.0, 999.0, 1e12] {
        assert!(one(&mut world).open_deposit(amount, 0).is_err());
        assert!(world.borrow(A, amount, 12).is_err());
        let id = BuildingId(1);
        assert!(one(&mut world).borrow_mortgage(amount, 60, id).is_err());
    }
    assert!(one(&mut world).open_deposit(5000.0, 7).is_err());
    assert!(world.borrow(A, 5000.0, 13).is_err());
    assert!(world.repay(A, 1, 5000.0).is_err());
    assert!(world.withdraw(A, 1).is_err());
    assert_eq!(world, before);
}

#[test]
fn loan_is_repaid_on_schedule() {
    let mut world = world(1);
    live(&mut world, 1);
    let rating = one(&mut world).credit.rating;
    assert!(world.borrow(A, 5e6, 12).is_err());
    world.borrow(A, 120_000.0, 12).unwrap();
    assert_eq!(one(&mut world).cash, 1_120_000.0);
    live(&mut world, 360);
    let company = one(&mut world);
    assert!(company.credit.loans.is_empty() && company.credit.rating > rating);
    let paid = 1e6 - company.cash;
    assert!((0.0..20_000.0).contains(&paid), "переплата {paid}");
}

#[test]
fn missed_payment_costs_rating_until_repaid() {
    let mut world = world(1);
    live(&mut world, 1);
    world.borrow(A, 100_000.0, 12).unwrap();
    one(&mut world).cash = 0.0;
    let rating = one(&mut world).credit.rating;
    live(&mut world, 30);
    let credit = &one(&mut world).credit;
    let loan = credit.loans[0].clone();
    assert!(loan.missed == 1 && loan.fee > 0.0 && credit.rating <= rating - 6.0);
    assert!(world.borrow(A, 1000.0, 12).is_err());
    one(&mut world).cash = 1e6;
    let overdue = loan.pay + loan.fee;
    assert!(world.repay(A, loan.id, overdue - 1.0).is_err());
    world.repay(A, loan.id, overdue).unwrap();
    let loan = &one(&mut world).credit.loans[0];
    assert!(loan.missed == 0 && loan.fee == 0.0);
    close(one(&mut world).cash, 1e6 - overdue);
}

/// Капитал не меняется, когда компания берёт кредит или открывает вклад.
#[test]
fn loans_and_deposits_do_not_change_net_worth() {
    let mut world = world(1);
    let worth = world.net_worth(A);
    world.borrow(A, 100_000.0, 12).unwrap();
    one(&mut world).open_deposit(50_000.0, 0).unwrap();
    close(world.net_worth(A), worth);
    assert_eq!(one(&mut world).debt(), 100_000.0);
}

#[test]
fn two_months_of_overdraft_sell_the_dearest_building() {
    let mut world = world(1);
    let shop = building(1, Building::Store, vec![]);
    let mut farm = building(2, Building::Farm, vec![unit(UnitKind::Crop)]);
    assert!(building_value(&farm) > building_value(&shop));
    // поставщик исчезнет вместе со зданием
    let mut purchase = Unit::new(UnitKind::Purchase, None);
    purchase.sources = vec![
        Source::Unit(UnitRef {
            building: BuildingId(2),
            slot: 0,
        }),
        Source::Port,
    ];
    farm.stored = true;
    let mut shop = shop;
    shop.stored = true;
    shop.units[0] = Some(purchase);
    one(&mut world).buildings = vec![shop, farm];
    one(&mut world).cash = -100_000.0;
    live(&mut world, 1);
    assert!(one(&mut world).cash < -100_000.0);
    live(&mut world, 59);
    let company = one(&mut world);
    assert!(company.building(BuildingId(2)).is_none());
    let shop = company.building(BuildingId(1)).unwrap();
    assert_eq!(shop.units[0].as_ref().unwrap().sources, [Source::Port]);
    assert!(company.credit.rating < 50.0);
}

#[test]
fn mortgage_needs_a_free_building_and_stops_at_the_limit() {
    let mut world = world(1);
    let shop = building(1, Building::Store, vec![]);
    let limit = (building_value(&shop) * 0.7).floor();
    let id = shop.id;
    one(&mut world).buildings = vec![shop];
    let company = one(&mut world);
    let refused = company.borrow_mortgage(limit + 1000.0, 60, id);
    assert_eq!(refused.unwrap_err(), "Под это здание — до $17 500");
    assert!(company.borrow_mortgage(limit, 12, id).is_err());
    company.borrow_mortgage(limit, 60, id).unwrap();
    assert!(company.credit.collateral(id).is_some());
    let again = company.borrow_mortgage(1000.0, 60, id);
    assert_eq!(again.unwrap_err(), "Здание уже в залоге");
}

#[test]
fn bankruptcy_starts_over_but_keeps_the_name() {
    let mut world = world(1);
    let company = one(&mut world);
    company.studied.set(Line::Phones, 3);
    company.credit.rating = -1.0;
    company.cash = -50_000.0;
    company.reserves.push((DepositId(0), 5.0));
    live(&mut world, 30);
    let company = one(&mut world);
    assert_eq!(company.cash, BANKRUPT_CASH);
    assert_eq!(company.credit.rating, BANKRUPT_RATING);
    assert_eq!(company.studied.get(Line::Phones), 0);
    assert!(company.buildings.is_empty() && company.reserves.is_empty());
    assert_eq!(company.name, "Компания 0");
    assert_eq!(company.day, 0);
    assert!(company.notices.last().unwrap().ru().contains("Банкротство"));
}

/// Снесённая шахта помнит остаток недр.
#[test]
fn dropped_mine_leaves_its_reserve() {
    let mut world = world(1);
    let deposit = DepositId(0);
    let plot = COUNTRY.deposit_plot(deposit).unwrap();
    let mut mine = building(1, Building::Mine, vec![]);
    (mine.plot, mine.reserve) = (plot, 777.0);
    one(&mut world).buildings = vec![mine];
    let id = BuildingId(1);
    let dropped = one(&mut world).drop_building(&COUNTRY, id);
    assert!(dropped.is_some());
    assert_eq!(one(&mut world).reserves, [(deposit, 777.0)]);
    assert!(one(&mut world).drop_building(&COUNTRY, id).is_none());
}
