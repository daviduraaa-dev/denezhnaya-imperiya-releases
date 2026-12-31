//! Поглощение: всё, что было у компании, переходит покупателю, а держатели акций получают деньги,
//! которые он внёс при объявлении скупки.

use super::{Bid, Ending, Story, World};
use crate::Line;
use crate::company::{BuildingId, Company, CompanyId, Source, UnitRef};
use crate::country::HaulierId;
use crate::finance::{BANKRUPT_CASH, Bank, SHARES, Stock, bank_name};
use crate::format::money;
use di_lang::{num, phrase};
use std::collections::BTreeMap;

/// Кому и под какими номерами достались здания.
struct Move {
    from: CompanyId,
    to: CompanyId,
    buildings: BTreeMap<BuildingId, BuildingId>,
}

impl Move {
    fn building(&self, id: BuildingId) -> BuildingId {
        self.buildings.get(&id).copied().unwrap_or(id)
    }

    fn unit(&self, at: UnitRef) -> UnitRef {
        UnitRef {
            building: self.building(at.building),
            ..at
        }
    }

    /// Перевозчик заказчика `client`: чужой автопарк, ставший своим, возит бесплатно.
    fn haulier(&self, client: CompanyId, id: HaulierId) -> HaulierId {
        match id {
            HaulierId::Own(at) if client == self.from => HaulierId::Own(self.unit(at)),
            HaulierId::Hired { owner, unit } => {
                let (owner, unit) = if owner == self.from {
                    (self.to, self.unit(unit))
                } else {
                    (owner, unit)
                };
                let own = owner == self.to && (client == self.from || client == self.to);
                if own {
                    HaulierId::Own(unit)
                } else {
                    HaulierId::Hired { owner, unit }
                }
            }
            other => other,
        }
    }
}

/// Перенести день: у компаний свои календари.
fn shift(day: u32, from: u32, to: u32) -> u32 {
    (i64::from(day) + i64::from(to) - i64::from(from)).max(0) as u32
}

impl World {
    /// Срок скупки вышел: компания переходит покупателю. Деньги держателям акций уже внесены.
    pub(super) fn absorb(&mut self, bid: Bid) {
        let Bid {
            bidder,
            target,
            price,
            escrow,
            ..
        } = bid;
        let stock = Stock::Public(target);
        self.rivalry.bids.retain(|b| b.target != target);
        let player = !self.is_bot(target);
        // скупки, которые вела сама поглощённая, и скупки, начатые против неё раньше
        self.drop_bids(|b| b.bidder == target);
        self.recall_orders(target);
        self.settle_between(bidder, target);

        // за что заплачено: докупленное покупателем за время скупки ему возвращается
        let own = self.companies[target.index()].portfolio.held(stock);
        let founder = f64::from(own) * price;
        // за компанию в долгах дают гроши: меньше, чем после разорения, игрок не получит
        let start = founder.max(BANKRUPT_CASH);
        if player {
            let by = self.name(bidder);
            self.recap(target, Ending::Absorbed(by, start));
        }
        let bidder_held = self.companies[bidder.index()].portfolio.held(stock);
        let paid = f64::from(SHARES - bidder_held) * price;
        self.companies[bidder.index()].cash += escrow - paid;
        self.companies[bidder.index()]
            .portfolio
            .shares
            .remove(&stock);
        self.companies[target.index()]
            .portfolio
            .shares
            .remove(&stock);
        self.delist(target, price);

        let old = self.take_over(bidder, target);
        let story = Story::Absorbed {
            by: bidder,
            company: target,
            buildings: old.buildings,
            cash: old.cash,
            debt: old.debt,
            paid,
        };
        let (by, name) = (self.name(bidder), self.name(target));
        let text = phrase!(
            "«{by}» поглотила «{company}» за {paid}. Получено зданий — {buildings}, денег — {cash}, долгов — {debt}.",
            by = &by,
            company = &name,
            paid = money(paid),
            buildings = num(f64::from(old.buildings), 0),
            cash = money(old.cash),
            debt = money(old.debt)
        );
        self.companies[bidder.index()].notify(text.clone());
        if player {
            // владелец забирает свои деньги и может начать на них заново
            self.companies[target.index()].cash = start;
            self.exchange.cash -= start - founder;
        } else {
            self.exchange.cash += founder;
            self.close(target, Some(bidder), old.buildings);
        }
        self.tell(story, text);
    }

    /// Снять все заявки и предложения компании: деньги возвращаются ей.
    pub(super) fn recall_orders(&mut self, id: CompanyId) {
        let c = &mut self.companies[id.index()];
        c.cash += c.portfolio.reserved_cash();
        c.portfolio.orders.clear();
        c.portfolio.offers.clear();
    }

    /// Свои счета в банках друг друга закрываются: вклады возвращаются, долг самому себе исчезает.
    fn settle_between(&mut self, a: CompanyId, b: CompanyId) {
        for (client, owner) in [(a, b), (b, a)] {
            let with = |partner: &Option<_>| matches!(Bank::of(partner.as_ref()), Bank::Company(account) if account.owner == owner);
            let credit = &self.companies[client.index()].credit;
            let deposits: Vec<_> = credit.deposits.iter().filter(|d| with(&d.bank)).collect();
            for id in deposits.iter().map(|d| d.id).collect::<Vec<_>>() {
                let _ = self.withdraw(client, id);
            }
            let credit = &mut self.companies[client.index()].credit;
            credit.loans.retain(|l| !with(&l.bank));
            for building in &mut self.companies[owner.index()].buildings {
                if let Some(vault) = &mut building.vault {
                    vault.client_loans.retain(|e| e.client != client);
                }
            }
        }
        // облигации друг друга тоже гасятся: проданное считается по держателям
        self.companies[a.index()].portfolio.bonds.remove(&b);
        self.companies[b.index()].portfolio.bonds.remove(&a);
    }

    /// Передать имущество и долги. Возвращает, что перешло.
    fn take_over(&mut self, to: CompanyId, from: CompanyId) -> Taken {
        let mut old = std::mem::replace(
            &mut self.companies[from.index()],
            Company::new(crate::CompanyStage::Sole),
        );
        self.companies[from.index()].name = old.name.clone();
        self.companies[from.index()].notices = std::mem::take(&mut old.notices);
        let bonds = self.bonds_sold(from);
        let taken = Taken {
            buildings: old.buildings.len() as u32,
            cash: old.cash,
            debt: old
                .credit
                .loans
                .iter()
                .map(|l| l.balance + l.fee)
                .sum::<f64>()
                + bonds,
        };
        let heir = &mut self.companies[to.index()];
        let days = (old.day, heir.day);
        let first = heir
            .next_building
            .max(heir.buildings.last().map_or(1, |b| b.id.0 + 1));
        let ids = old.buildings.iter().map(|b| b.id);
        let route = Move {
            from,
            to,
            buildings: ids.zip((first..).map(BuildingId)).collect(),
        };
        heir.next_building = first + old.buildings.len() as u32;
        heir.cash += old.cash;

        // здания, отделы и грузы в пути
        for mut building in old.buildings {
            building.spirit.taken_over();
            building.id = route.building(building.id);
            for unit in building.units.iter_mut().flatten() {
                for source in &mut unit.sources {
                    if let Source::Unit(at) = source {
                        *at = route.unit(*at);
                    }
                }
                unit.carrier = unit.carrier.map(|id| route.haulier(from, id));
            }
            heir.buildings.push(building);
        }
        for mut shipment in old.shipments {
            heir.last_shipment += 1;
            shipment.id = heir.last_shipment;
            shipment.to = route.unit(shipment.to);
            shipment.haulier = route.haulier(from, shipment.haulier);
            shipment.sent = shift(shipment.sent, days.0, days.1);
            shipment.arrives = shift(shipment.arrives, days.0, days.1);
            shipment.driving = false;
            heir.shipments.push(shipment);
        }

        // знания, известность и недра: лучшее из двух
        for &line in Line::ALL {
            let (a, b) = (heir.studied.get(line), old.studied.get(line));
            let i = line.index();
            if b > a {
                heir.studied.set(line, b);
                heir.research[i] = old.research[i];
            } else if a == b {
                heir.research[i] = heir.research[i].max(old.research[i]);
            }
        }
        for (mine, other) in heir.brand.iter_mut().zip(old.brand) {
            *mine = mine.max(other);
        }
        for deposit in old.discovered {
            if !heir.discovered.contains(&deposit) {
                heir.discovered.push(deposit);
            }
        }
        for (deposit, left) in old.reserves {
            if let Some((_, n)) = heir.reserves.iter_mut().find(|(d, _)| *d == deposit) {
                *n = n.min(left);
            } else {
                heir.reserves.push((deposit, left));
            }
        }

        // вклады и кредиты: номера новые, банки-владельцы узнают их
        let mut deposits = Vec::new();
        let mut loans = Vec::new();
        for mut deposit in old.credit.deposits {
            let id = heir.credit.new_id();
            deposits.push((deposit.id, id));
            deposit.id = id;
            deposit.ends = deposit.ends.map(|day| shift(day, days.0, days.1));
            heir.credit.deposits.push(deposit);
        }
        for mut loan in old.credit.loans {
            let id = heir.credit.new_id();
            loans.push((loan.id, id));
            loan.id = id;
            loan.collateral = loan.collateral.map(|b| route.building(b));
            loan.next = shift(loan.next, days.0, days.1);
            heir.credit.loans.push(loan);
        }

        // бумаги; акции самого покупателя возвращаются ему
        let mine = &mut heir.portfolio;
        for (stock, n) in old.portfolio.shares {
            *mine.shares.entry(stock).or_default() += n;
        }
        mine.margin += old.portfolio.margin;
        for mut option in old.portfolio.options {
            option.expires = shift(option.expires, days.0, days.1);
            mine.options.push(option);
        }
        for mut bond in old.portfolio.ofz {
            bond.next = shift(bond.next, days.0, days.1);
            mine.ofz.push(bond);
        }
        for (issuer, amount) in old.portfolio.bonds {
            *mine.bonds.entry(issuer).or_default() += amount;
        }
        let issue = old.portfolio.issue.map(|mut issue| {
            issue.next = shift(issue.next, days.0, days.1);
            issue
        });
        self.pass_bonds(to, from, issue);
        self.redirect(&route, &deposits, &loans);
        taken
    }

    /// Облигации поглощённой теперь должен покупатель. Выпуск у компании один: два складываются.
    fn pass_bonds(
        &mut self,
        to: CompanyId,
        from: CompanyId,
        issue: Option<crate::finance::BondIssue>,
    ) {
        let Some(issue) = issue else { return };
        let (mine, other) = (self.bonds_sold(to), self.bonds_sold(from));
        let own = &mut self.companies[to.index()].portfolio.issue;
        *own = Some(match *own {
            // из своего выпуска ничего не продано: условия — как у чужого
            Some(old) if mine > 0.0 => crate::finance::BondIssue {
                amount: old.amount + issue.amount,
                coupon: (old.coupon * mine + issue.coupon * other) / (mine + other),
                months: old.months.max(issue.months),
                left: old.left.max(issue.left),
                next: old.next,
            },
            _ => issue,
        });
        for c in &mut self.companies {
            if let Some(amount) = c.portfolio.bonds.remove(&from) {
                *c.portfolio.bonds.entry(to).or_default() += amount;
            }
        }
    }

    /// Чужие ссылки на поглощённую: счета в её банках, найм её автопарков и её собственные счета.
    fn redirect(&mut self, route: &Move, deposits: &[(u32, u32)], loans: &[(u32, u32)]) {
        let new = |list: &[(u32, u32)], id| {
            let found = list.iter().find(|(old, _)| *old == id);
            found.map_or(id, |(_, new)| *new)
        };
        let bank = bank_name(&self.companies[route.to.index()]);
        for (i, company) in self.companies.iter_mut().enumerate() {
            let client = CompanyId(i as u32);
            for partner in company.credit.partners_mut() {
                let account = &mut partner.account;
                if account.owner == route.from {
                    account.owner = route.to;
                    account.building = route.building(account.building);
                    partner.name = bank.clone();
                }
            }
            for building in &mut company.buildings {
                for unit in building.units.iter_mut().flatten() {
                    unit.carrier = unit.carrier.map(|id| route.haulier(client, id));
                }
                let Some(vault) = &mut building.vault else {
                    continue;
                };
                for (list, ids) in [
                    (&mut vault.client_deposits, deposits),
                    (&mut vault.client_loans, loans),
                ] {
                    for entry in list.iter_mut().filter(|e| e.client == route.from) {
                        (entry.client, entry.id) = (route.to, new(ids, entry.id));
                    }
                }
            }
            for shipment in &mut company.shipments {
                shipment.haulier = route.haulier(client, shipment.haulier);
            }
        }
    }
}

/// Что перешло покупателю.
struct Taken {
    buildings: u32,
    cash: f64,
    debt: f64,
}
