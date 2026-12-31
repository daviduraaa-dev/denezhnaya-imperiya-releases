//! Финансы. Цены сделок, доступный кредит и выплаты определяют банки и биржа мира.

use super::{Duration, Game, Reply};
use crate::finance::{Bank, OptionKind, Side, Stock};
use crate::{BuildingId, CompanyId, Country, UnitRef};
use di_lang::phrase;

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Copy, PartialEq)]
pub enum Finance {
    UpgradeStage,
    Deposit(Bank, f64, u32),
    Withdraw(u32),
    Borrow(Bank, f64, u32),
    Mortgage(Bank, f64, u32, BuildingId),
    Repay(u32, f64),
    Rate(UnitRef, f64),
    Vault(BuildingId, f64),
    Share(BuildingId, f64),
    Order(Stock, Side, u32, f64),
    MarginBuy(Stock, u32, f64),
    Cancel(u64),
    Ipo(u32, f64),
    Dividend(f64),
    Offer(CompanyId, f64, f64),
    Respond(u64, bool),
    CancelOffer(u64),
    BuyOfz(f64, u32),
    SellOfz(u64),
    Issue(f64, f64, u32),
    BuyBond(CompanyId, f64),
    Option(Stock, OptionKind, f64, u32, u32),
    RepayMargin(f64),
    /// Объявить скупку компании: цена за акцию.
    Bid(CompanyId, f64),
    /// Отбиться от скупки: выкупить пакет покупателя по его цене.
    Repel,
}

impl Game {
    pub(super) fn deal(&mut self, country: &Country, deal: Finance, now: Duration) -> Reply {
        use Finance::*;
        let id = self.player;
        let w = &mut self.world;
        match deal {
            UpgradeStage => w.upgrade_stage(id),
            Deposit(bank, amount, months) => w.open_deposit(country, id, bank, amount, months),
            Withdraw(n) => w.withdraw(id, n),
            Borrow(bank, amount, months) => w.take_loan(country, id, bank, amount, months),
            Mortgage(bank, amount, months, b) => {
                w.take_mortgage(country, id, bank, amount, months, b)
            }
            Repay(n, amount) => w.repay(id, n, amount),
            Rate(at, rate) => w.companies[id.index()].set_bank_rate(at, rate),
            Vault(b, amount) => w.companies[id.index()].move_to_vault(b, amount),
            Share(b, share) => w.companies[id.index()].set_bank_share(b, share),
            Order(stock, side, count, price) => w.order(id, stock, side, count, price),
            MarginBuy(stock, count, price) => w.buy_on_margin(id, stock, count, price),
            Cancel(n) => w.cancel_order(id, n),
            Ipo(count, price) => w.ipo(id, count, price),
            Dividend(share) => w.set_dividend(id, share),
            Offer(issuer, amount, share) => w.offer_investment(id, issuer, amount, share),
            Respond(_, true) if now < self.cooldowns.entered + Duration::from_secs(5) => {
                Err(phrase!("Подтвердить можно через 5 секунд после входа"))
            }
            Respond(n, accept) => w.respond_investment(id, n, accept),
            CancelOffer(n) => w.cancel_investment(id, n),
            BuyOfz(amount, months) => w.buy_ofz(id, amount, months),
            SellOfz(n) => w.sell_ofz(id, n),
            Issue(amount, coupon, months) => w.issue_bond(id, amount, coupon, months),
            BuyBond(issuer, amount) => w.buy_bond(id, issuer, amount),
            Option(stock, kind, multiple, days, count) => {
                w.buy_option(id, stock, kind, multiple, days, count)
            }
            RepayMargin(amount) => w.repay_margin(id, amount),
            Bid(target, price) => w.open_bid(id, target, price),
            Repel => w.repel_bid(id),
        }
    }
}
