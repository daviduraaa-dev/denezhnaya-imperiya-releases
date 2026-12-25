//! Вечер компании и её стоимость.

use super::World;
use crate::company::{Company, CompanyId, Month};
use crate::config::{BRAND_DECAY, DEMOLISH_REFUND, WHOLESALE_RATE};
use crate::finance::shell_value;

/// Сколько закрытых месяцев хранится.
const MONTHS: usize = 12;

impl Company {
    /// Вечер: бренд выветривается, раз в 30 дней закрывается месяц.
    pub(super) fn close_day(&mut self, bot: bool) {
        for brand in &mut self.brand {
            *brand *= 1.0 - BRAND_DECAY;
        }
        self.close_journal(bot);
        if self.day.is_multiple_of(30) {
            if self.months.len() >= MONTHS {
                self.months.remove(0);
            }
            self.months.push(Month {
                day: self.day,
                turnover: std::mem::take(&mut self.turnover),
            });
            self.journal.new_month();
        }
    }

    /// Деньги, вклады, здания, отделы и товар на складах минус долги. `securities` — бумаги биржи.
    pub(super) fn worth(&self, securities: f64) -> f64 {
        let mut total = self.credit.balance(self.cash + securities);
        for building in &self.buildings {
            total += shell_value(building);
            if let Some(vault) = &building.vault {
                total += vault.worth();
            }
            for (_, unit) in building.units() {
                total += unit.kind.upgrade_cost(unit.level) * DEMOLISH_REFUND;
                for (product, lot) in unit.stock.lots() {
                    total += lot.amount * product.def().base_price * WHOLESALE_RATE;
                }
            }
        }
        total
    }
}

impl World {
    /// Капитал компании.
    pub fn net_worth(&self, company: CompanyId) -> f64 {
        self.companies[company.index()].worth(self.securities_worth(company))
    }
}
