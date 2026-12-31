//! Корпорации с биржи изредка становятся полноценными компаниями: со своими зданиями, деньгами и
//! решениями. До первой победы — с пределом, чтобы соперники когда-нибудь кончились.

use super::{Story, World, YEAR};
use crate::CompanyStage;
use crate::bots::{Bot, CITIES, Strength, Tactic};
use crate::company::{Company, CompanyId};
use crate::country::Country;
use crate::economy::Purpose;
use crate::finance::{MONTH, NPC_FLOAT, Npc, SHARES, Stock};
use di_lang::{date, phrase};

/// Раньше этого дня корпорации в игру не вступают.
pub const FIRST_GROWN: u32 = 4 * YEAR;
/// Сколько корпораций может стать соперниками до победы.
pub const GROWN_BEFORE_VICTORY: usize = 2;
/// И сколько из них играют одновременно.
pub const GROWN_AT_ONCE: usize = 2;
/// Перерыв между ними.
const GAP: u32 = 2 * YEAR;
/// За сколько дней предупреждают новостью.
const NOTICE: u32 = 2 * MONTH;
/// Шанс за месяц: обычно и когда побеждать больше некого, а победителя ещё нет.
const CHANCE: f64 = 1.0 / 24.0;
const URGENT: f64 = 1.0 / 3.0;

impl World {
    /// Раз в месяц решается, просыпается ли корпорация. Возвращает только что созданную компанию.
    pub(super) fn awaken(&mut self, country: &Country) -> Option<CompanyId> {
        let r = &self.rivalry;
        // партия без ботов остаётся партией без ботов
        if self.setup.bots.total() == 0 && self.bots.is_empty() && r.grown.is_empty() {
            return None;
        }
        let day = self.cities.day;
        if let Some((npc, when)) = r.awakening {
            if day < when {
                return None;
            }
            self.rivalry.awakening = None;
            return Some(self.grow(country, npc));
        }
        if !day.is_multiple_of(MONTH) {
            return None;
        }
        let won = !r.winners.is_empty();
        let urgent = self.bots.is_empty() && !won;
        let alive = r.grown.iter().filter(|(_, id)| self.is_bot(*id)).count();
        let open = urgent
            || alive < GROWN_AT_ONCE
                && (won || day >= FIRST_GROWN && r.grown.len() < GROWN_BEFORE_VICTORY)
                && (r.grown.is_empty() || day >= r.last_grown + GAP);
        let mut random = Purpose::Rivals.random(self.seed, day, 0);
        if !open || random.number() >= if urgent { URGENT } else { CHANCE } {
            return None;
        }
        let ready = Npc::ALL.iter().copied();
        let ready: Vec<_> = ready
            .filter(|&n| self.exchange.listings.contains_key(&Stock::Npc(n)))
            .collect();
        if ready.is_empty() {
            return None;
        }
        let npc = *random.pick(&ready);
        let when = day + NOTICE;
        self.rivalry.awakening = Some((npc, when));
        let text = phrase!(
            "{name}: корпорация готовится строить свои предприятия и с {day} станет вашим соперником.",
            name = npc.def().name,
            day = date(when)
        );
        self.tell(Story::Awakening(npc), text);
        None
    }

    /// Корпорация становится компанией: капитал — её биржевая оценка, акции у держателей остаются.
    fn grow(&mut self, country: &Country, npc: Npc) -> CompanyId {
        let (id, old) = (CompanyId(self.companies.len() as u32), Stock::Npc(npc));
        let stock = Stock::Public(id);
        let mut company = Company::new(CompanyStage::Public);
        company.name = npc.def().name.into();
        company.cash = npc.value(country, &self.cities) * f64::from(SHARES);
        company.portfolio.shares.insert(stock, SHARES - NPC_FLOAT);
        self.companies.push(company);
        if let Some(mut listing) = self.exchange.listings.remove(&old) {
            listing.ipo = true;
            self.exchange.listings.insert(stock, listing);
        }
        for c in &mut self.companies {
            let p = &mut c.portfolio;
            if let Some(n) = p.shares.remove(&old) {
                p.shares.insert(stock, n);
            }
            for order in p.orders.iter_mut().filter(|o| o.stock == old) {
                order.stock = stock;
            }
            for option in p.options.iter_mut().filter(|o| o.stock == old) {
                option.stock = stock;
            }
        }
        let day = self.cities.day;
        let mut random = Purpose::Rivals.random(self.seed, day, 1);
        self.bots.push(Bot {
            company: id,
            strength: *random.pick(&[Strength::Medium, Strength::Strong]),
            tactic: *random.pick(&[Tactic::Aggressive, Tactic::Moderate, Tactic::Passive]),
            home: *random.pick(&CITIES),
        });
        self.rivalry.grown.push((npc, id));
        self.rivalry.last_grown = day;
        let text = phrase!(
            "{name}: корпорация строит свои предприятия: у вас новый соперник.",
            name = npc.def().name
        );
        self.tell(Story::Grown { company: id, npc }, text);
        id
    }
}
