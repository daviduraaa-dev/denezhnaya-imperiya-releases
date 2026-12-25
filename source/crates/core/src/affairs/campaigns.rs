//! Меры городов и государства: действуют несколько недель и меняют спрос, расходы и частоту проверок.
//! О них пишет окно «Новости».

use serde::{Deserialize, Serialize};

use super::{PUBLIC_CHANCE, Sector, sectors};
use crate::company::CompanyId;
use crate::country::{CityId, Country};
use crate::economy::{Cities, Purpose, Scope, World};
use crate::products::Product;
use crate::random::Random;

/// Шанс новой меры города: один жребий в день на всю страну.
pub const CITY_CHANCE: f64 = 0.05;
/// Шанс новой меры государства в день.
pub const STATE_CHANCE: f64 = 0.01;
/// В такой доле случаев новость касается города или отрасли игрока: городов двести.
const NEAR: f64 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Effect {
    /// Прибавка к шансу ивента акционерных обществ.
    Inspections(f64),
    /// Шанс ивента не выше обычных 5 %.
    Calm,
    /// Множитель спроса.
    Demand(f64),
    /// Множитель содержания зданий.
    Upkeep(f64),
    /// Множитель оптовой цены.
    Wholesale(f64),
}

#[derive(Debug)]
pub struct CampaignDef {
    pub name: &'static str,
    /// Мера одного города, а не всей страны.
    pub city: bool,
    /// Касается одной отрасли.
    pub narrow: bool,
    pub good: bool,
    pub days: u32,
    pub effect: Effect,
    /// Новость. `{}` — отрасль.
    story: &'static str,
}

keyed_table! {
    /// Мера города или государства.
    pub enum CampaignKind: CampaignDef {
        CityChecks = "city_checks" => CampaignDef { name: "Серия проверок бизнеса", city: true, narrow: false, good: false, days: 30, effect: Effect::Inspections(0.05), story: "город начал серию проверок бизнеса. Инспекторы обойдут все предприятия." },
        CityIndustry = "city_industry" => CampaignDef { name: "Проверки отрасли", city: true, narrow: true, good: false, days: 30, effect: Effect::Inspections(0.08), story: "после жалоб жителей город проверяет одну отрасль: {}." },
        CityDay = "city_day" => CampaignDef { name: "День города", city: true, narrow: false, good: true, days: 7, effect: Effect::Demand(1.2), story: "город празднует день рождения. На улицах толпы, в магазинах больше покупателей." },
        Fair = "fair" => CampaignDef { name: "Ярмарка", city: true, narrow: true, good: true, days: 14, effect: Effect::Demand(1.3), story: "открылась большая ярмарка. Лучше всего покупают товары отрасли «{}»." },
        Relief = "relief" => CampaignDef { name: "Льготы предпринимателям", city: true, narrow: false, good: true, days: 60, effect: Effect::Upkeep(0.75), story: "город снизил сборы для бизнеса. Содержать здания стало дешевле." },
        Blackout = "blackout" => CampaignDef { name: "Авария на электростанции", city: true, narrow: false, good: false, days: 14, effect: Effect::Upkeep(1.3), story: "авария на электростанции. Предприятия работают на дорогих генераторах." },
        Flood = "flood" => CampaignDef { name: "Наводнение", city: true, narrow: false, good: false, days: 14, effect: Effect::Demand(0.8), story: "река вышла из берегов. Часть улиц затоплена, покупателей стало меньше." },
        Closure = "closure" => CampaignDef { name: "Закрылось крупное предприятие", city: true, narrow: false, good: false, days: 60, effect: Effect::Demand(0.9), story: "закрылось крупное предприятие. Семьи экономят на покупках." },
        StateChecks = "state_checks" => CampaignDef { name: "Кампания проверок отрасли", city: false, narrow: true, good: false, days: 45, effect: Effect::Inspections(0.05), story: "Государство начинает проверки по всей стране. Отрасль: {}." },
        Moratorium = "moratorium" => CampaignDef { name: "Мораторий на проверки", city: false, narrow: false, good: true, days: 45, effect: Effect::Calm, story: "Государство приостановило лишние проверки бизнеса." },
        Payments = "payments" => CampaignDef { name: "Выплаты населению", city: false, narrow: false, good: true, days: 30, effect: Effect::Demand(1.1), story: "Правительство выплатило семьям помощь. Люди покупают больше." },
        Recession = "recession" => CampaignDef { name: "Экономический спад", city: false, narrow: false, good: false, days: 60, effect: Effect::Demand(0.9), story: "В стране экономический спад. Покупатели берегут деньги." },
        StateOrder = "state_order" => CampaignDef { name: "Госзаказ отрасли", city: false, narrow: true, good: true, days: 45, effect: Effect::Wholesale(1.15), story: "Государство закупает товары оптом и платит больше обычного. Отрасль: {}." },
        Energy = "energy" => CampaignDef { name: "Подорожала энергия", city: false, narrow: false, good: false, days: 45, effect: Effect::Upkeep(1.2), story: "По всей стране подорожала энергия. Содержать здания стало дороже." },
        Fashion = "fashion" => CampaignDef { name: "Мода на отечественное", city: false, narrow: true, good: true, days: 30, effect: Effect::Demand(1.2), story: "Покупатели выбирают отечественное. Больше всего спрос вырос в отрасли «{}»." },
        Colds = "colds" => CampaignDef { name: "Волна простуд", city: false, narrow: true, good: false, days: 30, effect: Effect::Demand(1.5), story: "По стране идёт волна простуд. В аптеках очереди за лекарствами." },
    }
}

/// С большой буквы.
pub fn capital(text: &str) -> String {
    let mut chars = text.chars();
    let first = chars.next().map(|c| c.to_uppercase().to_string());
    first.unwrap_or_default() + chars.as_str()
}

/// Действующая мера.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Campaign {
    pub kind: CampaignKind,
    /// `None` — вся страна.
    pub city: Option<CityId>,
    /// `None` — все отрасли.
    pub sector: Option<Sector>,
    /// Последний день действия — перед этим днём мира.
    pub until: u32,
}

impl Campaign {
    fn covers(&self, city: CityId) -> bool {
        self.city.is_none_or(|c| c == city)
    }

    fn concerns(&self, product: Product) -> bool {
        if self.kind == CampaignKind::Colds {
            return product == Product::Drugs;
        }
        let sector = Sector::of(product.industry());
        self.sector.is_none_or(|s| s == sector)
    }

    /// Что мера меняет, одной строкой.
    pub fn effect_text(&self) -> String {
        let change = |mul: f64| format!("{:+.0}%", (mul - 1.0) * 100.0).replace('-', "−");
        let whose = match self.kind {
            CampaignKind::Colds => " на лекарства".into(),
            _ => self
                .sector
                .map_or(String::new(), |s| format!(" («{}»)", s.def().name)),
        };
        match self.kind.def().effect {
            Effect::Inspections(add) => {
                format!("шанс ивента у АО{whose} выше на {:.0}%", add * 100.0)
            }
            Effect::Calm => "шанс ивента у АО не выше 5%".into(),
            Effect::Demand(mul) => format!("спрос{whose} {}", change(mul)),
            Effect::Upkeep(mul) => format!("содержание зданий {}", change(mul)),
            Effect::Wholesale(mul) => format!("оптовая цена{whose} {}", change(mul)),
        }
    }

    fn story(&self, country: &Country) -> String {
        let sector = self.sector.map_or("", |s| s.def().name);
        let story = self.kind.def().story.replace("{}", sector);
        match self.city {
            Some(city) => format!("«{}»: {story}", country.city(city).name),
            None => story,
        }
    }

    pub(super) fn valid(&self, country: &Country) -> bool {
        let def = self.kind.def();
        def.city == self.city.is_some()
            && def.narrow == self.sector.is_some()
            && self.city.is_none_or(|c| c.index() < country.cities.len())
    }
}

impl Cities {
    fn product_effect(
        &self,
        city: CityId,
        product: Product,
        pick: impl Fn(Effect) -> Option<f64>,
    ) -> f64 {
        let active = self.campaigns.iter();
        let active = active.filter(|c| c.covers(city) && c.concerns(product));
        let effects = active.filter_map(|c| pick(c.kind.def().effect));
        effects.fold(1.0, |all, mul| all * mul)
    }

    /// Множитель спроса от действующих мер.
    pub(crate) fn mood(&self, city: CityId, product: Product) -> f64 {
        self.product_effect(city, product, |e| match e {
            Effect::Demand(mul) => Some(mul),
            _ => None,
        })
    }

    /// Множитель оптовой цены.
    pub(crate) fn orders(&self, city: CityId, product: Product) -> f64 {
        self.product_effect(city, product, |e| match e {
            Effect::Wholesale(mul) => Some(mul),
            _ => None,
        })
    }

    /// Множитель содержания зданий.
    pub(crate) fn fees(&self, city: CityId) -> f64 {
        let active = self.campaigns.iter().filter(|c| c.covers(city));
        active.fold(1.0, |all, c| match c.kind.def().effect {
            Effect::Upkeep(mul) => all * mul,
            _ => all,
        })
    }

    /// Шанс ивента в день у предприятия акционерного общества.
    pub(super) fn inspections(&self, city: CityId, sector: Sector) -> f64 {
        let active = self.campaigns.iter().filter(|c| c.covers(city));
        let mut chance = sector.def().chance;
        for campaign in active {
            match campaign.kind.def().effect {
                Effect::Calm => return PUBLIC_CHANCE,
                Effect::Inspections(add) if campaign.sector.is_none_or(|s| s == sector) => {
                    chance += add;
                }
                _ => {}
            }
        }
        chance
    }

    /// Меры, которые касаются города: свои и всей страны.
    pub fn campaigns_in(&self, city: CityId) -> impl Iterator<Item = &Campaign> {
        self.campaigns.iter().filter(move |c| c.covers(city))
    }
}

impl World {
    /// Закончить старые меры и, если выпадет жребий, начать новые.
    pub(super) fn campaigns_day(&mut self, country: &Country, player: CompanyId) {
        let day = self.cities.day;
        self.cities.campaigns.retain(|c| c.until > day);
        for (part, chance, city) in [(0, CITY_CHANCE, true), (1, STATE_CHANCE, false)] {
            let mut random = Purpose::Campaigns.random(self.seed, day, part);
            let roll = random.number();
            let kinds: Vec<_> = CampaignKind::ALL
                .iter()
                .filter(|k| k.def().city == city)
                .map(|&k| (k, self.weight(k)))
                .collect();
            let total = kinds.iter().fold(0.0, |sum, (_, w)| sum + w);
            if roll >= chance * total / kinds.len() as f64 {
                continue;
            }
            let mut left = random.number() * total;
            let kind = kinds.iter().find(|(_, w)| {
                left -= w;
                *w > 0.0 && left <= 0.0
            });
            if let Some(&(kind, _)) = kind {
                self.launch(country, player, kind, &mut random);
            }
        }
    }

    /// Настройки партии: множитель хороших или плохих новостей.
    fn weight(&self, kind: CampaignKind) -> f64 {
        let events = self.setup.events;
        if kind.def().good {
            events.good.factor()
        } else {
            events.bad.factor()
        }
    }

    fn launch(
        &mut self,
        country: &Country,
        player: CompanyId,
        kind: CampaignKind,
        random: &mut Random,
    ) {
        let def = kind.def();
        // предприятия игрока: их города и отрасли встречаются в новостях чаще
        let mut own = Vec::new();
        for building in &self.companies[player.index()].buildings {
            if let Some(city) = country.city_of(building.plot).filter(|_| !building.stored) {
                own.extend(sectors(building).into_iter().map(|s| (city, s)));
            }
        }
        let city = def.city.then(|| {
            if !own.is_empty() && random.number() < NEAR {
                random.pick(&own).0
            } else {
                *random.pick(&country.city_ids().collect::<Vec<_>>())
            }
        });
        let fits = |s: &Sector| match def.effect {
            Effect::Demand(_) => s
                .industry()
                .is_some_and(|i| i.def().products.iter().any(|p| p.def().demand > 0.0)),
            Effect::Wholesale(_) => s.industry().is_some(),
            _ => *s != Sector::General,
        };
        let sector = def.narrow.then(|| {
            if kind == CampaignKind::Colds {
                return Sector::Pharma;
            }
            let near: Vec<_> = own
                .iter()
                .filter(|(at, s)| city.is_none_or(|c| c == *at) && fits(s))
                .map(|(_, s)| *s)
                .collect();
            if !near.is_empty() && random.number() < NEAR {
                *random.pick(&near)
            } else {
                let all: Vec<_> = Sector::ALL.iter().copied().filter(fits).collect();
                *random.pick(&all)
            }
        });
        let campaign = Campaign {
            kind,
            city,
            sector,
            until: self.cities.day + def.days,
        };
        let same = |c: &Campaign| c.kind == kind && c.city == city;
        if self.cities.campaigns.iter().any(same) {
            return;
        }
        let text = format!(
            "{} Дней: {}. {}.",
            campaign.story(country),
            def.days,
            capital(&campaign.effect_text())
        );
        let scope = if def.city {
            Scope::Region
        } else {
            Scope::World
        };
        self.news.add(scope, self.cities.day, city, text);
        self.cities.campaigns.push(campaign);
    }
}
