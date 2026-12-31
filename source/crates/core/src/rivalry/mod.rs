//! Соперничество компаний: скупка и поглощение, разорение, победа и новые соперники из корпораций.
//!
//! Владелец АО всегда держит контрольный пакет, поэтому взять его можно только скупкой ([`bid`]):
//! акционер с пакетом от [`BLOCK`] называет цену и сразу вносит деньги за все остальные акции.
//! До срока владелец может выкупить его пакет по той же цене. Не выкупил — компания переходит
//! покупателю целиком ([`absorb`]). Правила для игроков и ботов одни.
//!
//! Компания, которой больше нет, остаётся в списке пустой и закрытой: номера компаний не меняются.

mod absorb;
mod bid;
mod grow;
mod ruin;
#[cfg(test)]
mod tests;

use crate::company::CompanyId;
use crate::country::Country;
use crate::economy::{Scope, World};
use crate::finance::{MONTH, Npc, SHARES, Stock};
use di_lang::{Phrase, phrase};

pub use bid::*;
pub use grow::*;

/// Год игры, дней.
pub(crate) const YEAR: u32 = 360;
/// Сколько последних крупных событий хранится: их показывают карточками на экране.
const MAX_STORIES: usize = 30;

/// Объявленная скупка компании.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Bid {
    pub bidder: CompanyId,
    pub target: CompanyId,
    /// Цена одной акции: и для покупателя, и для владельца, который отбивается.
    pub price: f64,
    /// Деньги покупателя за все остальные акции: лежат отдельно до конца скупки.
    pub escrow: f64,
    /// Дни мира: объявлена и закончится.
    pub started: u32,
    pub ends: u32,
}

/// Чем кончилась закрытая компания.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Fate {
    pub company: CompanyId,
    pub day: u32,
    /// Кто поглотил; `None` — разорилась.
    pub by: Option<CompanyId>,
    /// Сколько зданий досталось покупателю.
    pub buildings: u32,
}

/// Почему компания игрока в опасности.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Danger {
    /// Счёт в минусе; дней до продажи зданий за долги.
    Overdraft(u32),
    /// Просрочен кредит.
    Overdue,
    /// Рейтинг около нуля: ещё немного — и банкротство.
    Rating,
}

/// Крупное событие: карточка на экране и новость страны.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub enum Story {
    /// Соперник разорился. Сколько осталось кредиторам и держателям акций.
    Ruined {
        company: CompanyId,
        left: f64,
    },
    /// Компания поглощена.
    Absorbed {
        by: CompanyId,
        company: CompanyId,
        buildings: u32,
        cash: f64,
        debt: f64,
        paid: f64,
    },
    /// Объявлена скупка.
    Bid {
        by: CompanyId,
        company: CompanyId,
    },
    /// Владелец отбился.
    Repelled {
        by: CompanyId,
        company: CompanyId,
    },
    /// Корпорация скоро станет соперником; потом — стала.
    Awakening(Npc),
    Grown {
        company: CompanyId,
        npc: Npc,
    },
    /// Игрок победил.
    Won(CompanyId),
    /// Компании игрока грозит разорение. В новости не попадает.
    Danger {
        company: CompanyId,
        why: Danger,
    },
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Happening {
    pub id: u32,
    pub day: u32,
    pub story: Story,
    /// Одна фраза: она же в новостях.
    pub text: Phrase,
}

/// Итог, который игрок ещё не закрыл: победа, разорение или поглощение его компании.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub enum Ending {
    Victory,
    Ruined,
    /// Кто поглотил и сколько получил прежний владелец.
    Absorbed(Phrase, f64),
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Recap {
    pub company: CompanyId,
    pub ending: Ending,
    pub day: u32,
    /// Дней прожила компания.
    pub lived: u32,
    pub built: u32,
    pub worth: f64,
    pub debt: f64,
}

/// Всё о соперничестве. В партию пишется отдельно, см. [`crate::save`].
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Rivalry {
    pub bids: Vec<Bid>,
    /// После отбитой скупки компанию не трогают до этого дня.
    pub truces: Vec<(CompanyId, u32)>,
    pub fates: Vec<Fate>,
    /// От старых к новым.
    pub stories: Vec<Happening>,
    next_story: u32,
    /// Итоги, которые игроки ещё не закрыли.
    pub recaps: Vec<Recap>,
    /// Кто уже победил: второй раз победы не бывает.
    pub winners: Vec<CompanyId>,
    /// Какая корпорация станет компанией и в какой день.
    pub awakening: Option<(Npc, u32)>,
    /// Корпорации, которые уже ими стали, и день последней.
    pub grown: Vec<(Npc, CompanyId)>,
    last_grown: u32,
}

impl Rivalry {
    pub fn closed(&self, id: CompanyId) -> bool {
        self.fates.iter().any(|f| f.company == id)
    }

    /// Скупка этой компании.
    pub fn against(&self, target: CompanyId) -> Option<&Bid> {
        self.bids.iter().find(|b| b.target == target)
    }

    /// Скупка, которую ведёт компания.
    pub fn by(&self, bidder: CompanyId) -> Option<&Bid> {
        self.bids.iter().find(|b| b.bidder == bidder)
    }

    pub fn truce(&self, target: CompanyId, day: u32) -> Option<u32> {
        let mut found = self.truces.iter();
        found
            .find(|(c, until)| *c == target && *until > day)
            .map(|(_, until)| *until)
    }

    /// Соперники, которых компания поглотила сама.
    pub fn absorbed_by(&self, id: CompanyId) -> impl Iterator<Item = CompanyId> + '_ {
        let mine = self.fates.iter().filter(move |f| f.by == Some(id));
        mine.map(|f| f.company)
    }

    pub fn recap(&self, id: CompanyId) -> Option<&Recap> {
        self.recaps.iter().find(|r| r.company == id)
    }

    /// Данные из файла: номера и числа в пределах.
    pub(crate) fn valid(&self, w: &World) -> bool {
        let known = |id: CompanyId| id.index() < w.companies.len();
        self.bids.iter().all(|b| {
            let listed = w.exchange.listings.contains_key(&Stock::Public(b.target));
            known(b.bidder)
                && known(b.target)
                && b.bidder != b.target
                && listed
                && b.price.is_finite()
                && b.price > 0.0
                && b.escrow.is_finite()
                && b.escrow >= 0.0
        }) && self
            .fates
            .iter()
            .all(|f| known(f.company) && f.by.is_none_or(known))
            && self.awakening.is_none_or(|(npc, _)| {
                let stock = Stock::Npc(npc);
                w.exchange.listings.contains_key(&stock)
            })
            && self.recaps.iter().all(|r| known(r.company))
            && w.bots.iter().all(|b| !self.closed(b.company))
    }
}

impl World {
    pub fn is_bot(&self, id: CompanyId) -> bool {
        self.bots.binary_search_by_key(&id, |b| b.company).is_ok()
    }

    /// Записать событие: карточка на экране и мировая новость.
    fn tell(&mut self, story: Story, text: Phrase) {
        let day = self.cities.day;
        if !matches!(story, Story::Danger { .. }) {
            self.news.add(Scope::World, day, None, text.clone());
        }
        let r = &mut self.rivalry;
        if r.stories.len() >= MAX_STORIES {
            r.stories.remove(0);
        }
        r.next_story += 1;
        r.stories.push(Happening {
            id: r.next_story,
            day,
            story,
            text,
        });
    }

    /// Запомнить итог для экрана игрока: у каждого хранится только последний.
    fn recap(&mut self, id: CompanyId, ending: Ending) {
        let worth = self.net_worth(id);
        let c = &self.companies[id.index()];
        // здания поглощённых получили новые номера: сам их владелец не строил
        let fates = self.rivalry.fates.iter();
        let taken = fates.filter(|f| f.by == Some(id) && f.day + c.day >= self.cities.day);
        let taken: u32 = taken.map(|f| f.buildings).sum();
        let recap = Recap {
            company: id,
            ending,
            day: self.cities.day,
            lived: c.day,
            built: (c.next_building - 1).saturating_sub(taken),
            worth,
            debt: c.debt(),
        };
        self.rivalry.recaps.retain(|r| r.company != id);
        self.rivalry.recaps.push(recap);
    }

    /// Вечер соперничества: сроки скупок, сдавшиеся боты, опасности игроков, корпорации и победа.
    /// Возвращает компанию, которая только что выросла из корпорации.
    pub(crate) fn rivals_day(
        &mut self,
        country: &Country,
        players: &[CompanyId],
    ) -> Option<CompanyId> {
        self.settle_bids();
        if self.cities.day.is_multiple_of(MONTH) {
            self.close_empty_bots();
            for &player in players {
                self.warn(player);
            }
        }
        let grown = self.awaken(country);
        self.crown(players);
        grown
    }

    /// Победа: соперников не осталось, и хотя бы одного игрок поглотил сам. В сетевой партии
    /// побеждает каждый, за кем есть поглощённый соперник.
    fn crown(&mut self, players: &[CompanyId]) {
        if !self.bots.is_empty() {
            return;
        }
        for &player in players {
            let won = self.rivalry.winners.contains(&player);
            if !won && self.rivalry.absorbed_by(player).next().is_some() {
                self.rivalry.winners.push(player);
                self.recap(player, Ending::Victory);
                let text = phrase!(
                    "«{company}» поглотила последних соперников и осталась первой в стране.",
                    company = &self.companies[player.index()].name
                );
                self.tell(Story::Won(player), text);
            }
        }
    }
}

/// Доля акций, `0..=1`.
pub fn part(count: u32) -> f64 {
    f64::from(count) / f64::from(SHARES)
}
