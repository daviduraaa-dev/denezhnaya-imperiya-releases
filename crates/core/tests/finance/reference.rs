//! Прогон finance.luau из исходных модулей игры.

use super::exchange::{FOOD, STOCK, invested};
use super::private_bank::bank;
use super::{A, B, C, COUNTRY, close, pool};
use di_core::finance::{AccountId, Npc, OptionKind, Side, Stock, volatility};
use di_core::{BuildingId, CompanyStage};
use serde_json::Value;

#[test]
fn three_companies_match_luau_for_90_days() {
    let reference: Value = serde_json::from_str(include_str!("finance.json")).unwrap();
    let sig = volatility(&[10.0, 11.0, 9.8, 10.2, 10.4]);
    let formulas = [
        sig,
        OptionKind::Call.premium(12.0, 11.0, 0.25, sig),
        OptionKind::Put.premium(12.0, 13.0, 0.25, sig),
    ];
    for (i, value) in formulas.into_iter().enumerate() {
        close(value, reference["formulas"][i].as_f64().unwrap());
    }
    let mut w = invested();
    for &npc in Npc::ALL {
        close(
            w.exchange.listings[&Stock::Npc(npc)].value,
            reference["initial"][npc.index()].as_f64().unwrap(),
        );
    }
    let banker = &mut w.companies[2];
    banker.cash = 2e6;
    banker.stage = CompanyStage::Limited;
    banker.buildings.push(bank(1, 0.06, 0.15));
    banker.set_bank_share(BuildingId(1), 0.5).unwrap();
    w.issue_bond(A, 1e6, 0.12, 12).unwrap();
    w.buy_bond(B, A, 200_000.0).unwrap();
    w.buy_ofz(B, 100_000.0, 12).unwrap();
    w.buy_option(B, STOCK, OptionKind::Call, 1.0, 30, 100)
        .unwrap();
    w.order(B, FOOD, Side::Buy, 500, 60.0).unwrap();
    w.buy_on_margin(B, FOOD, 100, 60.0).unwrap();
    w.companies[1].open_deposit(20_000.0, 3).unwrap();
    let mut parallel = w.clone();
    let (one, many) = (pool(1), pool(16));
    for day in 1..=90 {
        for (world, pool) in [(&mut w, &one), (&mut parallel, &many)] {
            if day == 2 {
                let account = AccountId {
                    owner: C,
                    building: BuildingId(1),
                };
                world.borrow_from_bank(B, account, 100_000.0, 12).unwrap();
            }
            world.run_day(&COUNTRY, pool);
        }
        let [a, b, c] = w.companies.as_slice() else {
            unreachable!()
        };
        let vault = c.buildings[0].vault.as_ref().unwrap();
        let npc = &w.exchange.listings[&FOOD];
        let loan = b.credit.loans.first().map_or(0.0, |l| l.balance);
        let row = [
            a.cash,
            b.cash,
            c.cash,
            vault.cash,
            vault.liquidity,
            vault.deposits,
            vault.lent,
            b.portfolio.margin,
            loan,
            w.exchange.listings[&STOCK].price,
            npc.price,
            npc.value,
            w.net_worth(B),
        ];
        for (column, value) in row.into_iter().enumerate() {
            let want = reference["daily"][day - 1][column].as_f64().unwrap();
            assert!(
                (value - want).abs() <= 1e-9 * want.abs().max(1.0),
                "день {day}, поле {column}: {value} вместо {want}"
            );
        }
    }
    assert!(format!("{parallel:?}") == format!("{w:?}"));
}
