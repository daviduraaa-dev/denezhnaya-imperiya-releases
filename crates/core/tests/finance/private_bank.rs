//! Частные банки: проверки из `server/Tests.lua`.

use di_core::company::OwnedBuilding;
use di_core::finance::{AccountId, RESERVE, Vault};
use di_core::{Building, BuildingId, UnitKind, UnitRef, World};

use crate::{A, B, C, building, close, live, unit, world};

const BANK: AccountId = AccountId {
    owner: A,
    building: BuildingId(1),
};

pub(super) fn bank(id: u32, deposits: f64, lending: f64) -> OwnedBuilding {
    let mut desks = vec![unit(UnitKind::BankDeposits), unit(UnitKind::BankLending)];
    (desks[0].rate, desks[1].rate) = (Some(deposits), Some(lending));
    let mut bank = building(id, Building::Bank, desks);
    bank.vault.as_mut().unwrap().cash = 2e6;
    bank
}

/// У первой компании банк, который отдаёт половину хранилища другим.
fn with_bank(companies: usize) -> World {
    let mut world = world(companies);
    world.companies[0].buildings = vec![bank(1, 0.06, 0.15)];
    let company = &mut world.companies[0];
    company.set_bank_share(BANK.building, 0.5).unwrap();
    live(&mut world, 1);
    world
}

fn vault(world: &World) -> &Vault {
    let bank = world.companies[0].building(BANK.building).unwrap();
    bank.vault.as_ref().unwrap()
}

#[test]
fn rates_decide_how_many_clients_come() {
    let mut high = world(1);
    high.companies[0].buildings = vec![bank(1, 0.09, 0.12)];
    let mut low = world(1);
    low.companies[0].buildings = vec![bank(1, 0.02, 0.3)];
    live(&mut high, 90);
    live(&mut low, 90);
    let (high, low) = ((vault(&high), high.net_worth(A)), vault(&low));
    assert!(high.0.deposits > low.deposits * 3.0);
    assert!(high.0.lent > low.lent);
    assert!(high.0.last_month.unwrap().income > 0.0);
    assert!(high.0.worth() > 0.0);
}

/// Два банка одного города делят вкладчиков.
#[test]
fn rival_bank_takes_depositors() {
    let mut alone = world(1);
    alone.companies[0].buildings = vec![bank(1, 0.06, 0.15)];
    let mut rivals = world(2);
    rivals.companies[0].buildings = vec![bank(1, 0.06, 0.15)];
    rivals.companies[1].buildings = vec![bank(2, 0.06, 0.15)];
    live(&mut alone, 60);
    live(&mut rivals, 60);
    assert!(vault(&rivals).deposits < vault(&alone).deposits * 0.9);
}

#[test]
fn run_on_the_bank_hits_the_company() {
    let mut world = world(1);
    world.companies[0].buildings = vec![bank(1, 0.09, 0.12)];
    live(&mut world, 35);
    let free = vault(&world).free().floor();
    let company = &mut world.companies[0];
    company.move_to_vault(BANK.building, -free).unwrap();
    let desk = UnitRef {
        building: BANK.building,
        slot: 0,
    };
    company.set_bank_rate(desk, 0.001).unwrap();
    let rating = company.credit.rating;
    live(&mut world, 10);
    let company = &world.companies[0];
    assert_eq!(company.credit.rating, rating - 10.0);
    assert!(
        company
            .notices
            .iter()
            .any(|n| n.contains("Вкладчикам не хватило"))
    );
}

#[test]
fn owner_moves_money_within_the_reserve() {
    let mut world = with_bank(1);
    let (cash, before) = (world.companies[0].cash, vault(&world).clone());
    let all = before.cash + before.deposits;
    assert!(before.free() <= all - RESERVE * before.deposits);
    let too_much = -(before.free() + 1000.0);
    let company = &mut world.companies[0];
    assert!(company.move_to_vault(BANK.building, too_much).is_err());
    for bad in [f64::NAN, f64::INFINITY, 0.0, 1e13, cash + 1.0] {
        assert!(company.move_to_vault(BANK.building, bad).is_err());
    }
    company.move_to_vault(BANK.building, -1000.0).unwrap();
    assert_eq!(company.cash, cash + 1000.0);
    let desk = |slot| UnitRef {
        building: BANK.building,
        slot,
    };
    for bad in [0.9, -0.1, f64::NAN] {
        assert!(company.set_bank_rate(desk(0), bad).is_err());
        assert!(company.set_bank_share(BANK.building, bad).is_err());
    }
    assert!(company.set_bank_rate(desk(8), 0.1).is_err());
    assert!(company.set_bank_share(BuildingId(9), 0.1).is_err());
}

#[test]
fn loan_payments_reach_the_owner() {
    let mut world = with_bank(2);
    assert!(vault(&world).liquidity >= 0.49 * (vault(&world).cash + vault(&world).liquidity));
    let before = world.clone();
    for (client, account) in [(A, BANK), (B, AccountId { owner: B, ..BANK })] {
        let refused = world.borrow_from_bank(client, account, 100_000.0, 12);
        assert!(refused.is_err());
    }
    // отказ не трогает деньги банка, даже если сумма и лимит подходят
    assert!(world.borrow_from_bank(B, BANK, 100_000.0, 13).is_err());
    assert!(world.borrow_from_bank(B, BANK, 1e9, 12).is_err());
    assert_eq!(world, before);
    let liquidity = vault(&world).liquidity;
    world.borrow_from_bank(B, BANK, 100_000.0, 12).unwrap();
    assert_eq!(vault(&world).liquidity, liquidity - 100_000.0);
    let client = &world.companies[1];
    assert_eq!(client.cash, 1_100_000.0);
    assert_eq!(client.credit.loans[0].rate, 0.15);
    let pay = client.credit.loans[0].pay;
    // досрочный платёж ждёт вечера в банке
    let loan = client.credit.loans[0].id;
    world.repay(B, loan, 10_000.0).unwrap();
    assert_eq!(vault(&world).flow, 10_000.0);
    live(&mut world, 30);
    let balance = world.companies[1].credit.loans[0].balance;
    assert!(balance < 90_000.0 && world.companies[1].cash < 1_090_000.0 - pay * 0.8);
    assert_eq!(vault(&world).client_loans[0].amount, balance);
    assert_eq!(vault(&world).flow, 0.0);
    live(&mut world, 360);
    assert!(vault(&world).client_loans.is_empty());
    assert!(world.companies[1].credit.loans.is_empty());
}

#[test]
fn state_insures_deposits_and_the_owner_repays() {
    let mut world = with_bank(3);
    world.deposit_in_bank(B, BANK, 50_000.0).unwrap();
    world.deposit_in_bank(C, BANK, 50_000.0).unwrap();
    assert!(world.deposit_in_bank(A, BANK, 50_000.0).is_err());
    let id = |world: &World| world.companies[1].credit.deposits[0].id;
    // у банка деньги есть — вклад возвращает он сам
    let deposit = world.companies[2].credit.deposits[0].id;
    assert_eq!(
        world.withdraw(C, deposit),
        Ok("Вклад закрыт: $50 000".into())
    );
    let bank = world.companies[0].building_mut(BANK.building).unwrap();
    bank.vault.as_mut().unwrap().liquidity = 0.0;
    let deposit = id(&world);
    let text = world.withdraw(B, deposit).unwrap();
    assert!(text.contains("страхование"), "{text}");
    assert_eq!(world.companies[1].cash, 1e6);
    let (cash, rating) = (world.companies[0].cash, world.companies[0].credit.rating);
    assert_eq!(vault(&world).owed, 50_000.0);
    live(&mut world, 1);
    let owner = &world.companies[0];
    assert!(owner.cash < cash - 50_000.0 && owner.credit.rating == rating - 10.0);
    close(vault(&world).owed, 0.0);
}
