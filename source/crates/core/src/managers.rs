//! Менеджеры компании: каждая должность снимает с игрока одну рутину в заданных им пределах.
//!
//! Менеджер действует теми же проверенными командами, что и игрок ([`Game::apply_manager`]), и только
//! с отделами своей компании. Он не строит, не продаёт, не закрывает отделы и не берёт кредиты.
//! Общий предел — [`Limit::Reserve`]: если зарплата увела бы счёт ниже него, менеджер в этот день не
//! работает и денег не берёт; решений, которые увели бы счёт ниже, он не принимает.
//!
//! Должность считает план по неизменному миру вечером, после расчёта дня, по порядку компаний,
//! поэтому итог не зависит от числа потоков. Боты менеджеров не нанимают.
//!
//! Перевод: все строки этого файла — ключи.

use di_lang::{Key, phrase};
use serde::{Deserialize, Serialize};

use crate::affairs::By;
use crate::buildings::Building;
use crate::command::{Game, UnitAction};
use crate::company::{Company, CompanyId, OwnedBuilding, Source, Unit, UnitRef};
use crate::config::{MAX_SOURCES, PORT_QUALITY, STOCK_DAYS, WHOLESALE_RATE};
use crate::country::{CityId, Country, FirmId, Haulier, HaulierId};
use crate::economy::World;
use crate::finance::{OpenFleets, Reply};
use crate::format::money;
use crate::products::Product;
use crate::research::generation_effects;
use crate::rules::{haulier_for, own_hauliers, port_price, transport_cost, travel_days, trip_cost};
use crate::spirit::{self, Deed, Reason};
use crate::units::UnitKind;

#[derive(Debug)]
pub struct RoleDef {
    pub name: Key,
    /// Что берёт на себя.
    pub does: Key,
    /// Что оставляет игроку.
    pub leaves: Key,
    /// Месячная зарплата, доля обычного месячного дохода компании.
    pub share: f64,
    /// Дней между обходами отделов.
    pub every: u32,
}

keyed_table! {
    /// Должность менеджера.
    pub enum Role: RoleDef {
        Affairs = "affairs" => RoleDef {
            name: Key("Управляющий делами"),
            does: Key("Каждый день сразу и удачно решает мелкие ивенты: проверки, жалобы, предложения."),
            leaves: Key("Крупные ивенты, где на кону 10 очков репутации и больше, и те, на которые не хватает денег сверх предела."),
            share: 0.01,
            every: 1,
        },
        Buyer = "buyer" => RoleDef {
            name: Key("Закупщик"),
            does: Key("Ищет отделам «Закупка» поставщиков выгоднее: сравнивает цену с доставкой, качество и сколько фирма делает в день."),
            leaves: Key("Свои отделы среди поставщиков не трогает. Закупке без поставщиков первого выбираете вы. Если лучше вашего предела качества никого нет, ничего не меняет."),
            share: 0.01,
            every: 5,
        },
        Prices = "prices" => RoleDef {
            name: Key("Менеджер по ценам"),
            does: Key("Меняет цены торговых залов шагом 5% туда, где прибыль больше: по спросу, доле рынка и цене закупки."),
            leaves: Key("Не продаёт дешевле закупки с вашей наценкой и дороже вашего потолка. Товары в залах выбираете вы."),
            share: 0.02,
            every: 2,
        },
        Staff = "staff" => RoleDef {
            name: Key("Кадровик"),
            does: Key("Держит зарплаты отделов вровень со средней по городу. Где не хватает людей и свободных рук в городе нет, платит больше, потом возвращает обычную. Следит за рабочим духом: отвечает на просьбы сотрудников, даёт премии и праздники там, где дух низкий."),
            leaves: Key("Выходных не даёт, потому что предприятие стояло бы. Если денег на забастовку не хватает, решаете вы. Отделы не открывает и не закрывает, их уровни не меняет."),
            share: 0.005,
            every: 5,
        },
        Logistics = "logistics" => RoleDef {
            name: Key("Логист"),
            does: Key("Подбирает перевозчика закупкам и оптовому сбыту, которые возят товар между городами: городского, нанятого или ваш автопарк."),
            leaves: Key("Машины не покупает, тарифы вашего автопарка не меняет."),
            share: 0.005,
            every: 5,
        },
    }
}

#[derive(Debug)]
pub struct LimitDef {
    pub name: Key,
    /// Чей предел; `None` — общий для всех.
    pub role: Option<Role>,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    /// Готовые значения для кнопок.
    pub presets: &'static [f64],
}

const fn limit(
    name: &'static str,
    role: Role,
    (min, default, max): (f64, f64, f64),
    presets: &'static [f64],
) -> LimitDef {
    LimitDef {
        name: Key(name),
        role: Some(role),
        min,
        max,
        default,
        presets,
    }
}

keyed_table! {
    /// Предел, который игрок задаёт менеджерам. Все, кроме денег и качества, — в процентах.
    /// [`Limit::Fare`] 0 — всегда самый дешёвый перевозчик. Ниже 60% средней зарплаты люди уходят
    /// ([`crate::economy`]), 65 — с запасом на округление и рост средней.
    pub enum Limit: LimitDef {
        Reserve = "reserve" => LimitDef {
            name: Key("Не тратить, если на счёте меньше"),
            role: None,
            min: 0.0,
            max: 1e12,
            default: 0.0,
            presets: &[0.0, 50_000.0, 200_000.0, 1_000_000.0],
        },
        Quality = "quality" => limit("Качество товара не ниже", Role::Buyer, (0.0, 40.0, 100.0), &[0.0, 40.0, 50.0, 55.0]),
        Markup = "markup" => limit("Наценка к закупке не меньше, %", Role::Prices, (0.0, 10.0, 400.0), &[0.0, 10.0, 25.0, 50.0]),
        PriceCap = "pricecap" => limit("Цена не выше обычной, %", Role::Prices, (50.0, 200.0, 1000.0), &[100.0, 150.0, 200.0, 300.0]),
        SalaryFrom = "salaryfrom" => limit("Обычная зарплата, % от средней", Role::Staff, (65.0, 100.0, 300.0), &[80.0, 100.0, 120.0, 140.0]),
        SalaryTo = "salaryto" => limit("Потолок зарплаты, % от средней", Role::Staff, (65.0, 130.0, 300.0), &[100.0, 130.0, 160.0, 200.0]),
        Fare = "fare" => limit("Самый быстрый не дороже, % от обычной цены", Role::Logistics, (0.0, 0.0, 1000.0), &[0.0, 100.0, 150.0, 250.0]),
        Spirit = "spirit" => limit("На рабочий дух, $ в месяц", Role::Staff, (0.0, 10_000.0, 1e9), &[0.0, 5000.0, 20_000.0, 100_000.0]),
    }
}

/// Нанятый менеджер.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Manager {
    /// День мира, когда нанят.
    pub since: u32,
    /// Сколько получил за всё время, $.
    pub paid: f64,
    /// Сколько решений принял.
    pub done: u32,
    /// Вышел ли сегодня на работу: зарплата не должна уводить счёт ниже предела.
    pub working: bool,
}

/// Что решил менеджер. Мелкие ивенты записаны в [`crate::affairs::Affairs::log`].
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub enum What {
    /// Новый первый поставщик. Цена с доставкой и качество — в среднем по всем поставщикам товара.
    Supplier {
        product: Product,
        first: Source,
        was: (f64, f64),
        now: (f64, f64),
    },
    /// `bound` — цену сдвинули пределы игрока, а не спрос.
    Price {
        product: Product,
        was: f64,
        now: f64,
        bound: bool,
    },
    /// `short` — подняли, потому что не хватает людей.
    Salary {
        unit: UnitKind,
        was: f64,
        now: f64,
        short: bool,
    },
    /// Цена рейсов на единицу груза и дни в пути, было и стало.
    Carrier {
        to: HaulierId,
        was: (f64, u32),
        now: (f64, u32),
    },
    /// Поднял дух предприятия: каким он был, во что обошлось и что сильнее всего мешало.
    Spirit {
        deed: Deed,
        was: f64,
        cost: f64,
        why: Option<Reason>,
    },
}

impl What {
    pub fn role(&self) -> Role {
        match self {
            Self::Supplier { .. } => Role::Buyer,
            Self::Price { .. } => Role::Prices,
            Self::Salary { .. } | Self::Spirit { .. } => Role::Staff,
            Self::Carrier { .. } => Role::Logistics,
        }
    }
}

/// Запись журнала решений.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Decision {
    /// День мира.
    pub day: u32,
    pub at: UnitRef,
    /// Здание могут снести, поэтому вид записан.
    pub building: Building,
    pub what: What,
}

/// Столько решений хранит журнал.
pub const MAX_LOG: usize = 100;

/// Менеджеры компании и пределы для них. В партию пишутся отдельно, см. [`crate::save`].
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Managers {
    hired: [Option<Manager>; Role::COUNT],
    /// По порядку [`Limit`]. Увольнение их не сбрасывает.
    limits: [f64; Limit::COUNT],
    /// От старых к новым.
    pub log: Vec<Decision>,
    /// Сколько ушло на рабочий дух в этом месяце, $.
    spirit: f64,
}

/// [`Managers`] партий версий 7 и 8: без предела и расходов на рабочий дух.
#[derive(Deserialize)]
pub(crate) struct OldManagers {
    hired: [Option<Manager>; Role::COUNT],
    limits: [f64; Limit::COUNT - 1],
    log: Vec<Decision>,
}

impl From<OldManagers> for Managers {
    fn from(old: OldManagers) -> Self {
        let mut managers = Self {
            hired: old.hired,
            log: old.log,
            ..Self::default()
        };
        managers.limits[..old.limits.len()].copy_from_slice(&old.limits);
        // уже нанятый кадровик не тратит деньги на то, о чём игрок ещё не знает
        if managers.get(Role::Staff).is_some() {
            managers.limits[Limit::Spirit.index()] = 0.0;
        }
        managers
    }
}

impl Default for Managers {
    fn default() -> Self {
        Self {
            hired: [None; Role::COUNT],
            limits: std::array::from_fn(|i| Limit::ALL[i].def().default),
            log: Vec::new(),
            spirit: 0.0,
        }
    }
}

impl Managers {
    /// Сколько ушло на рабочий дух в этом месяце, $.
    pub fn spirit_spent(&self) -> f64 {
        self.spirit
    }

    pub(crate) fn spend_on_spirit(&mut self, amount: f64) {
        self.spirit += amount;
    }

    pub fn get(&self, role: Role) -> Option<&Manager> {
        self.hired[role.index()].as_ref()
    }

    /// Нанят ли хоть кто-нибудь.
    pub fn any(&self) -> bool {
        self.hired.iter().any(Option::is_some)
    }

    pub fn limit(&self, limit: Limit) -> f64 {
        self.limits[limit.index()]
    }

    /// Партия версии 6: менеджеры были одни, на мелкие ивенты.
    pub(crate) fn from_old(day: u32, done: u32) -> Self {
        let mut managers = Self::default();
        managers.hired[Role::Affairs.index()] = Some(Manager {
            since: day,
            paid: 0.0,
            done,
            working: true,
        });
        managers
    }

    pub(crate) fn valid(&self, country: &Country) -> bool {
        let limits = Limit::ALL.iter().zip(self.limits);
        limits
            .into_iter()
            .all(|(l, x)| (l.def().min..=l.def().max).contains(&x))
            && self.limit(Limit::SalaryFrom) <= self.limit(Limit::SalaryTo)
            && self.hired.iter().flatten().all(|m| m.paid.is_finite())
            && self.log.len() <= MAX_LOG
            && self.spirit.is_finite()
            && self.log.iter().all(|d| match d.what {
                What::Supplier {
                    first: Source::Firm(id),
                    ..
                } => id.index() < country.firms.len(),
                _ => true,
            })
    }

    fn record(&mut self, decision: Decision) {
        if self.log.len() >= MAX_LOG {
            self.log.remove(0);
        }
        self.log.push(decision);
        self.count(decision.what.role());
    }

    pub(crate) fn count(&mut self, role: Role) {
        if let Some(m) = &mut self.hired[role.index()] {
            m.done += 1;
        }
    }
}

impl Company {
    /// Зарплата менеджера в месяц, $.
    pub fn manager_pay(&self, role: Role) -> f64 {
        self.usual_turnover() * role.def().share
    }

    /// Сколько менеджеры вправе потратить сегодня, $.
    pub(crate) fn spare(&self) -> f64 {
        self.cash - self.managers.limit(Limit::Reserve)
    }

    /// Сколько кадровик вправе потратить сегодня на рабочий дух, $.
    pub(crate) fn spirit_money(&self) -> f64 {
        let left = self.managers.limit(Limit::Spirit) - self.managers.spirit;
        left.min(self.spare())
    }
}

impl World {
    /// Зарплата менеджеров за день. Кому не хватает денег сверх предела, тот сегодня не работает.
    pub(crate) fn pay_managers(&mut self, id: CompanyId) {
        let company = &mut self.companies[id.index()];
        if company.day.is_multiple_of(30) {
            company.managers.spirit = 0.0;
        }
        for &role in Role::ALL {
            let pay = company.manager_pay(role) / 30.0;
            let ready = company.spare() >= pay;
            let Some(manager) = &mut company.managers.hired[role.index()] else {
                continue;
            };
            manager.working = ready;
            if ready {
                manager.paid += pay;
                company.spend(pay);
            }
        }
    }
}

/// Решение, которое ещё не прошло проверки команд.
type Plan = (UnitRef, Vec<UnitAction>, What);

impl Game {
    /// Нанять менеджера или уволить. За наём сразу платится месячная зарплата, иначе его нанимали бы
    /// на минуту. Первый обход отделов — сразу.
    pub(crate) fn set_manager(&mut self, country: &Country, role: Role, hire: bool) -> Reply {
        let (id, day) = (self.player, self.world.cities.day);
        let company = &mut self.world.companies[id.index()];
        let name = role.def().name;
        if company.managers.get(role).is_some() == hire {
            return Err(if hire {
                phrase!("{name} уже нанят", name)
            } else {
                phrase!("{name} не нанят", name)
            });
        }
        if !hire {
            company.managers.hired[role.index()] = None;
            return Ok(phrase!("{name} уволен, его дела снова ведёте вы", name));
        }
        let fee = company.manager_pay(role);
        if company.cash < fee {
            return Err(phrase!("Не хватает денег, нужно {fee}", fee = money(fee)));
        }
        company.spend(fee);
        company.managers.hired[role.index()] = Some(Manager {
            since: day,
            paid: fee,
            done: 0,
            working: true,
        });
        if role != Role::Affairs {
            self.review(country, id, role);
        }
        if matches!(role, Role::Affairs | Role::Staff) {
            self.world.manage(id);
        }
        let done = self.company().managers.get(role).map_or(0, |m| m.done);
        Ok(match done {
            0 => phrase!("{name} нанят, менять пока нечего", name),
            n => phrase!("{name} нанят, решений сразу: {n}", name, n),
        })
    }

    pub(crate) fn set_limit(&mut self, limit: Limit, value: f64) -> Reply {
        let def = limit.def();
        if !(def.min..=def.max).contains(&value) {
            return Err(phrase!(
                "{limit}: от {min} до {max}",
                limit = def.name,
                min = def.min,
                max = def.max
            ));
        }
        let managers = &mut self.world.companies[self.player.index()].managers;
        let mut limits = managers.limits;
        limits[limit.index()] = value;
        // пределы зарплаты не расходятся: второй сдвигается вслед за первым
        match limit {
            Limit::SalaryFrom => {
                let to = &mut limits[Limit::SalaryTo.index()];
                *to = to.max(value);
            }
            Limit::SalaryTo => {
                let from = &mut limits[Limit::SalaryFrom.index()];
                *from = from.min(value);
            }
            _ => {}
        }
        managers.limits = limits;
        Ok(phrase!(
            "Предел изменён, менеджеры учтут его при следующем обходе"
        ))
    }

    /// Обходы отделов этого вечера: игроки по порядку мест, у каждого — его менеджеры.
    pub(crate) fn managers_day(&mut self, country: &Country) {
        let seats = self.seats.iter().map(|s| s.player);
        let players: Vec<_> = std::iter::once(self.player).chain(seats).collect();
        let day = self.world.cities.day;
        for id in players {
            if self.world.companies[id.index()].away {
                continue;
            }
            for &role in &Role::ALL[1..] {
                let managers = &self.world.companies[id.index()].managers;
                let ready = managers.get(role).is_some_and(|m| m.working);
                if ready && (day + role as u32).is_multiple_of(role.def().every) {
                    self.review(country, id, role);
                }
            }
        }
    }

    pub(crate) fn review(&mut self, country: &Country, id: CompanyId, role: Role) {
        let office = Office {
            id,
            country,
            world: &self.world,
            company: &self.world.companies[id.index()],
        };
        let plans = match role {
            // мелкие ивенты решает [`World::manage`]
            Role::Affairs => Vec::new(),
            Role::Buyer => office.buy(),
            Role::Prices => office.price(),
            Role::Staff => office.staff(),
            Role::Logistics => office.carry(),
        };
        for (at, actions, what) in plans {
            if !self.apply_manager(country, id, at, actions) {
                continue;
            }
            let day = self.world.cities.day;
            let company = &mut self.world.companies[id.index()];
            if let Some(b) = company.building(at.building) {
                let building = b.kind;
                company.managers.record(Decision {
                    day,
                    at,
                    building,
                    what,
                });
            }
        }
        if role == Role::Staff {
            self.cheer(country, id);
        }
    }

    /// Кадровик поднимает дух там, где он ниже [`CHEER`] или идёт ниже.
    fn cheer(&mut self, country: &Country, id: CompanyId) {
        let company = &self.world.companies[id.index()];
        let cities = &self.world.cities;
        let day = cities.day;
        for help in company.cheer(country, cities, CHEER, company.spirit_money()) {
            let company = &self.world.companies[id.index()];
            let Some(b) = company.building(help.building) else {
                continue;
            };
            let kind = b.kind;
            let what = What::Spirit {
                deed: help.deed,
                was: b.spirit.value,
                cost: help.cost,
                why: help.why,
            };
            let done = self.encourage(country, id, help.building, help.deed);
            if done.is_err() {
                continue;
            }
            let managers = &mut self.world.companies[id.index()].managers;
            managers.spend_on_spirit(help.cost);
            managers.record(Decision {
                day,
                at: UnitRef {
                    building: help.building,
                    slot: 0,
                },
                building: kind,
                what,
            });
        }
    }
}

/// Ради меньшей выгоды поставщика и перевозчика не меняют.
const WORTH: f64 = 0.95;
/// Ниже этого духа кадровик вмешивается: чуть раньше, чем люди начнут работать медленнее.
const CHEER: f64 = spirit::LOW + 3.0;
/// Шаг цены торгового зала.
const PRICE_STEP: f64 = 0.05;

/// Товар отдела закупки.
struct Need {
    product: Product,
    /// Единиц в день.
    amount: f64,
    /// Цена в порту с доставкой.
    port: f64,
}

/// Что фирма продаёт из нужного: цена с доставкой, качество, сколько делает в день.
struct Seller {
    firm: FirmId,
    offers: Vec<Option<(f64, f64, f64)>>,
}

/// Средняя цена и качество товара `i`, если брать у этих фирм по порядку, а остальное — в порту.
fn mix(need: &Need, i: usize, sellers: &[&Seller]) -> (f64, f64) {
    let (mut left, mut paid, mut quality) = (need.amount, 0.0, 0.0);
    let port = (need.port, PORT_QUALITY, f64::INFINITY);
    for (price, q, per_day) in sellers.iter().filter_map(|s| s.offers[i]).chain([port]) {
        let n = left.min(per_day);
        paid += n * price;
        quality += n * q;
        left -= n;
    }
    (paid / need.amount, quality / need.amount)
}

/// Цена с поправкой на качество: для покупателя товар вдвое лучше стоит дороже в 2^0,4 раза,
/// см. [`crate::market::attractiveness`].
fn worth((price, quality): (f64, f64)) -> f64 {
    price / (quality.max(1.0) / 50.0).powf(0.4)
}

fn bill(needs: &[Need], sellers: &[&Seller]) -> f64 {
    let all = needs.iter().enumerate();
    all.fold(0.0, |sum, (i, n)| {
        sum + n.amount * worth(mix(n, i, sellers))
    })
}

/// Обход отделов одной компании: мир и компания только читаются.
struct Office<'a> {
    id: CompanyId,
    country: &'a Country,
    world: &'a World,
    company: &'a Company,
}

impl Office<'_> {
    fn limit(&self, limit: Limit) -> f64 {
        self.company.managers.limit(limit)
    }

    /// Работающие отделы и их города.
    fn units(&self) -> impl Iterator<Item = (&OwnedBuilding, CityId, UnitRef, &Unit)> {
        // по стоящему предприятию о ценах и закупках судить нельзя
        let working = |b: &&OwnedBuilding| !b.stored && !b.spirit.idle();
        let buildings = self.company.buildings.iter().filter(working);
        let places = buildings.filter_map(|b| Some((b, self.country.city_of(b.plot)?)));
        places.flat_map(|(b, city)| b.units().map(move |(at, u)| (b, city, at, u)))
    }

    /// Обычная мощность: забастовка и выходной пройдут, решать по ним нечего.
    fn capacity(&self, unit: &Unit) -> f64 {
        let (stats, studied) = (&self.company.stats, &self.company.studied);
        unit.kind
            .effective_capacity(unit.level, unit.product, unit.staffing(), stats, studied)
    }

    /// Сколько дней груз может ехать, чтобы отдел не простаивал: запас вместе с грузом в пути не больше
    /// [`STOCK_DAYS`] дней полной мощности.
    fn patience(&self, unit: &Unit, load: f64) -> f64 {
        let capacity = self.capacity(unit);
        capacity * STOCK_DAYS / load.min(capacity).max(1.0)
    }

    /// Сколько закупка берёт в день: как вчера, а если вчера не брала — сколько может.
    fn needs(&self, unit: &Unit, city: CityId) -> Vec<Need> {
        let day = self.world.cities.day;
        let all = match unit.report.done {
            done if done > 0.0 => done,
            _ => self.capacity(unit),
        };
        let amount = (all / unit.products().count().max(1) as f64).max(1.0);
        let need = |product| Need {
            product,
            amount,
            port: port_price(self.country, self.company, product, day, city),
        };
        unit.products().map(need).collect()
    }

    fn seller(&self, firm: FirmId, needs: &[Need], haulier: &Haulier, city: CityId) -> Seller {
        let from = self.country.firm(firm).city;
        let offer = |need: &Need| {
            let firms = &self.world.firms;
            let offer = &firms.offers[firms.offer_index(firm, need.product)?];
            let n = need.amount.min(offer.per_day).max(1.0);
            let trip = trip_cost(self.country, haulier, need.product, n, from, city) / n;
            Some((offer.price.now + trip, offer.quality, offer.per_day))
        };
        Seller {
            firm,
            offers: needs.iter().map(offer).collect(),
        }
    }

    fn buy(&self) -> Vec<Plan> {
        let least = self.limit(Limit::Quality);
        let fleets = self.world.open_fleets(self.country);
        let mut spare = self.company.spare();
        let mut plans = Vec::new();
        for (_, city, at, unit) in self.units() {
            let outside = |s: &Source| !matches!(s, Source::Unit(_));
            if unit.kind != UnitKind::Purchase
                || unit.product.is_none()
                || !unit.sources.iter().any(outside)
            {
                continue;
            }
            let needs = self.needs(unit, city);
            let haulier = haulier_for(
                self.country,
                self.company,
                &fleets.hauliers,
                unit.carrier,
                city,
            );
            let seller = |firm| self.seller(firm, &needs, &haulier, city);
            let good = |s: &Seller| s.offers.iter().flatten().all(|(_, q, _)| *q >= least);
            let old = unit.sources.iter().filter_map(|s| match s {
                Source::Firm(firm) => Some(seller(*firm)),
                _ => None,
            });
            let old: Vec<_> = old.collect();
            let poor = old.iter().any(|s| !good(s));
            let kept = unit
                .sources
                .iter()
                .filter(|s| !matches!(s, Source::Firm(_)));
            let room = MAX_SOURCES.saturating_sub(kept.count());
            let firms = (0..self.country.firms.len() as u16).map(FirmId);
            // дороже порта покупать незачем
            let useful = |s: &Seller| {
                let mut offers = s.offers.iter().zip(&needs);
                offers.any(|(o, need)| {
                    o.is_some_and(|(p, q, _)| worth((p, q)) < worth((need.port, PORT_QUALITY)))
                })
            };
            let sells = |firm: &FirmId| {
                let offers = self.world.firms.offers_of(*firm).iter();
                offers
                    .map(|o| o.product)
                    .any(|p| needs.iter().any(|n| n.product == p))
            };
            let market: Vec<_> = firms.filter(sells).map(seller).collect();
            let patience = self.patience(unit, needs.iter().map(|n| n.amount).sum());
            let near = |s: &Seller| {
                let from = self.country.firm(s.firm).city;
                let days = travel_days(self.country, from, city, &haulier, 1.0);
                from == city || f64::from(days) <= patience
            };
            let fits = |s: &&Seller| good(s) && useful(s) && near(s);
            let market: Vec<_> = market.iter().filter(fits).collect();
            let mut chosen = choose(&needs, &market, room);
            // счёт считает, что недостающее довезёт порт: значит, он нужен и в списке
            let port = unit.sources.contains(&Source::Port);
            let covers = |chosen: &[&Seller]| {
                needs.iter().enumerate().all(|(i, need)| {
                    let offers = chosen.iter().filter_map(|s| s.offers[i]);
                    offers.map(|o| o.2).sum::<f64>() >= need.amount
                })
            };
            let import = port || !covers(&chosen);
            if import && !port && chosen.len() == room {
                chosen = choose(&needs, &market, room.saturating_sub(1));
            }
            // порт тоже хуже предела качества: сам его менеджер не добавит
            if least > PORT_QUALITY && import && (!port || chosen.is_empty()) {
                continue;
            }
            let now = bill(&needs, &chosen);
            let was: Vec<_> = old.iter().filter(|s| good(s)).collect();
            if now >= bill(&needs, &was) * WORTH && !poor {
                continue;
            }
            // свои отделы — первыми, порт — последним
            let own = unit.sources.iter().filter(|s| matches!(s, Source::Unit(_)));
            let mut sources: Vec<_> = own.copied().collect();
            sources.extend(chosen.iter().map(|s| Source::Firm(s.firm)));
            if import {
                sources.push(Source::Port);
            }
            if sources == unit.sources {
                continue;
            }
            // в журнал — товар, на котором разница больше
            let all: Vec<_> = old.iter().collect();
            let paid = |list: &[&Seller]| {
                let all = needs.iter().enumerate();
                all.fold(0.0, |sum, (i, n)| sum + n.amount * mix(n, i, list).0)
            };
            // дороже прежнего — только на деньги сверх предела
            let extra = (paid(&chosen) - paid(&all)) * 30.0;
            if extra > 0.0 && extra > spare {
                continue;
            }
            spare -= extra.max(0.0);
            let change = |i: usize| (mix(&needs[i], i, &all), mix(&needs[i], i, &chosen));
            let gain = |i: &usize| (worth(change(*i).0) - worth(change(*i).1)) * needs[*i].amount;
            let i = (0..needs.len()).max_by(|a, b| gain(a).total_cmp(&gain(b)));
            let i = i.unwrap_or(0);
            let (was, now) = change(i);
            let what = What::Supplier {
                product: needs[i].product,
                first: chosen
                    .first()
                    .map_or(Source::Port, |s| Source::Firm(s.firm)),
                was,
                now,
            };
            let add = sources.into_iter().map(UnitAction::AddSource);
            let actions = std::iter::once(UnitAction::ClearSources).chain(add);
            plans.push((at, actions.collect(), what));
        }
        plans
    }

    /// Во что залу обходится единица товара: закупка с доставкой, а у своего товара — сколько за него
    /// дал бы город оптом.
    fn cost(
        &self,
        hall: &Unit,
        product: Product,
        novelty: f64,
        place: CityId,
        fleets: &OpenFleets,
    ) -> f64 {
        let supplier = |unit: &Unit| {
            unit.sources.iter().find_map(|s| match s {
                Source::Unit(at) => {
                    let unit = self.company.unit(*at)?;
                    let sells = unit.products().any(|p| p == product);
                    sells.then_some((*at, unit))
                }
                _ => None,
            })
        };
        let mut found = supplier(hall);
        // перекупленное у своего же склада ищем до настоящего продавца; цепочка бывает и кольцом
        for _ in 0..8 {
            let resold = found.filter(|(_, u)| {
                matches!(u.kind, UnitKind::Purchase | UnitKind::Sales)
                    && matches!(u.sources.first(), Some(Source::Unit(_)))
            });
            match resold.and_then(|(_, u)| supplier(u)) {
                Some(next) => found = Some(next),
                None => break,
            }
        }
        let outside = found.filter(|(_, u)| {
            u.kind == UnitKind::Purchase && !matches!(u.sources.first(), Some(Source::Unit(_)))
        });
        let outside = outside.and_then(|(at, unit)| {
            let plot = self.company.building(at.building)?.plot;
            Some((unit, self.country.city_of(plot)?))
        });
        let Some((unit, city)) = outside else {
            return product.def().base_price * novelty * WHOLESALE_RATE;
        };
        let needs = self.needs(unit, city);
        let haulier = haulier_for(
            self.country,
            self.company,
            &fleets.hauliers,
            unit.carrier,
            city,
        );
        let sellers = unit.sources.iter().filter_map(|s| match s {
            Source::Firm(firm) => Some(self.seller(*firm, &needs, &haulier, city)),
            _ => None,
        });
        let sellers: Vec<_> = sellers.collect();
        let all: Vec<_> = sellers.iter().collect();
        let i = needs.iter().position(|n| n.product == product).unwrap_or(0);
        mix(&needs[i], i, &all).0 + transport_cost(self.country, product, city, place)
    }

    fn price(&self) -> Vec<Plan> {
        let markup = 1.0 + self.limit(Limit::Markup) / 100.0;
        let cap = self.limit(Limit::PriceCap) / 100.0;
        let fleets = self.world.open_fleets(self.country);
        let mut plans = Vec::new();
        for (b, city, at, unit) in self.units().filter(|(.., u)| u.kind == UnitKind::Retail) {
            let count = unit.products().count().max(1) as f64;
            // с тем духом, с каким сегодня и торговали
            let served = (self.capacity(unit) * b.spirit.pace() / count).floor();
            for sale in &unit.report.sales {
                let product = sale.product;
                let Some(lot) = unit.stock.get(product) else {
                    continue;
                };
                // пустая полка и зал без людей о цене ничего не говорят
                let shelf = lot.amount + sale.sold;
                if shelf < 1.0
                    || served < 1.0
                    || sale.demand < 1.0
                    || !unit.products().any(|p| p == product)
                {
                    continue;
                }
                let novelty = generation_effects(product, lot.generation.unwrap_or(0.0)).price;
                let cost = self.cost(unit, product, novelty, city, &fleets);
                let (low, high) = (cost * markup, product.def().base_price * novelty * cap);
                // пределы игрока несовместимы: цену оставляем ему
                if low > high {
                    continue;
                }
                let was = unit.price(product);
                let start = was.clamp(low, high);
                let limit = shelf.min(served);
                let now = if start != was {
                    start
                } else {
                    better_price(start, cost, sale.sold, sale.demand, limit).clamp(low, high)
                };
                let now = crate::rounding::round2(now);
                if (now - was).abs() < was * 0.005 || now < 0.01 {
                    continue;
                }
                let bound = start != was;
                let what = What::Price {
                    product,
                    was,
                    now,
                    bound,
                };
                plans.push((at, vec![UnitAction::Price(product, now)], what));
            }
        }
        plans
    }

    fn staff(&self) -> Vec<Plan> {
        let from = self.limit(Limit::SalaryFrom) / 100.0;
        let to = self.limit(Limit::SalaryTo) / 100.0;
        let mut spare = self.company.spare();
        let mut plans = Vec::new();
        for (_, city, at, unit) in self.units() {
            let need = f64::from(unit.kind.workers(unit.level));
            if need <= 0.0 {
                continue;
            }
            let state = self.world.cities.get(city);
            let was = unit.salary.unwrap_or(state.wage);
            let ratio = was / state.wage;
            // пока в городе есть свободные руки, люди придут и за обычную зарплату
            let short = unit.staff < need && state.free < need - unit.staff;
            let wanted = if short {
                ratio + 0.1
            } else if state.free >= need {
                ratio - 0.05
            } else {
                // снизить рано: ушедших заменить некем
                ratio
            };
            let wanted = wanted.clamp(from, to);
            // обычная зарплата без записи сама следует за средней по городу
            let salary = (wanted != 1.0).then(|| (state.wage * wanted).floor());
            let now = salary.unwrap_or(state.wage);
            let extra = (now - was) * need;
            if (now - was).abs() < state.wage * 0.01 || extra > 0.0 && extra > spare {
                continue;
            }
            spare -= extra.max(0.0);
            let what = What::Salary {
                unit: unit.kind,
                was,
                now,
                short: short && now > was,
            };
            plans.push((at, vec![UnitAction::Salary(salary)], what));
        }
        plans
    }

    /// Рейсы отдела между городами в обычный день: товар, откуда, куда, сколько.
    fn routes(
        &self,
        at: UnitRef,
        unit: &Unit,
        city: CityId,
    ) -> Vec<(Product, CityId, CityId, f64)> {
        let mut routes = Vec::new();
        let mut add = |product, from: CityId, to: CityId, n: f64| {
            if from != to {
                routes.push((product, from, to, n));
            }
        };
        if unit.kind == UnitKind::Purchase {
            for need in self.needs(unit, city) {
                for source in &unit.sources {
                    match *source {
                        Source::Firm(firm) => {
                            let firms = &self.world.firms;
                            if let Some(i) = firms.offer_index(firm, need.product) {
                                let n = need.amount.min(firms.offers[i].per_day);
                                add(need.product, self.country.firm(firm).city, city, n);
                            }
                        }
                        Source::Unit(from) => {
                            // склад сбыта с выбранным перевозчиком отправляет сам
                            let supplier = self.company.unit(from).filter(|u| {
                                (u.kind != UnitKind::Sales || u.carrier.is_none())
                                    && u.products().any(|p| p == need.product)
                            });
                            let home = self.company.building(from.building);
                            let home = home.filter(|b| !b.stored && supplier.is_some());
                            if let Some(from) = home.and_then(|b| self.country.city_of(b.plot)) {
                                add(need.product, from, city, need.amount);
                            }
                        }
                        Source::Port => {}
                    }
                }
            }
        } else if let (UnitKind::Sales, Some(product), Some(_)) =
            (unit.kind, unit.product, unit.carrier)
        {
            // без своего перевозчика груз сбыта везёт перевозчик получателя, его и считаем

            for (_, to, _, buyer) in self.units() {
                let takes = buyer.kind == UnitKind::Purchase
                    && buyer.sources.contains(&Source::Unit(at))
                    && buyer.products().any(|p| p == product);
                if takes {
                    let needs = self.needs(buyer, to);
                    let need = needs.iter().find(|n| n.product == product);
                    add(product, city, to, need.map_or(1.0, |n| n.amount));
                }
            }
        }
        routes
    }

    fn carry(&self) -> Vec<Plan> {
        let dear = self.limit(Limit::Fare) / 100.0;
        let fleets = self.world.open_fleets(self.country);
        let mut plans = Vec::new();
        let of_fleet = |id: &HaulierId| !matches!(id, HaulierId::City { .. });
        let weigh =
            |routes: &[(Product, CityId, CityId, f64)]| routes.iter().fold(0.0, |sum, r| sum + r.3);
        // сколько груза отделы уже доверили автопаркам: машины у них общие
        let mut booked: Vec<(UnitRef, HaulierId, f64)> = Vec::new();
        for (_, city, at, unit) in self.units() {
            if let Some(id) = unit.carrier.filter(of_fleet) {
                booked.push((at, id, weigh(&self.routes(at, unit, city))));
            }
        }
        for (_, city, at, unit) in self.units() {
            let routes = self.routes(at, unit, city);
            if routes.is_empty() {
                continue;
            }
            let load = weigh(&routes);
            let busy = |id: HaulierId| {
                let others = booked.iter().filter(|b| b.0 != at && b.1 == id);
                others.fold(load, |sum, b| sum + b.2)
            };
            // цена единицы груза и дни в пути на всех рейсах отдела
            let of = |h: &Haulier| {
                let cost = routes.iter().fold(0.0, |sum, &(p, from, to, n)| {
                    sum + trip_cost(self.country, h, p, n, from, to)
                });
                let days = routes
                    .iter()
                    .map(|r| travel_days(self.country, r.1, r.2, h, 1.0));
                (cost / load, days.max().unwrap_or(1))
            };
            let local = self.country.city(city).hauliers.iter().map(|h| h.haulier);
            // свой автопарк — только если машины увезут весь груз
            let own = own_hauliers(self.country, self.company, city).filter(|h| {
                let HaulierId::Own(at) = h.id else {
                    return false;
                };
                self.company.unit(at).is_some_and(|fleet| {
                    let cars = fleet.product.map_or(0.0, |p| fleet.stock.amount(p));
                    cars * h.kind.def().cap >= busy(h.id)
                        && fleet.stock.amount(Product::Fuel) >= 1.0
                })
            });
            let hired = fleets
                .hauliers
                .iter()
                .zip(&fleets.free)
                .filter(|(h, free)| {
                    let HaulierId::Hired { owner, .. } = h.id else {
                        return false;
                    };
                    h.city == city && **free >= busy(h.id) && owner != self.id
                });
            let patience = self.patience(unit, load);
            let first = self.country.city(city).hauliers[0].haulier;
            let all: Vec<_> = local.chain(own).chain(hired.map(|(h, _)| *h)).collect();
            let ready: Vec<_> = all.iter().map(|h| h.id).collect();
            let all: Vec<_> = all
                .into_iter()
                .filter(|h| f64::from(of(h).1) <= patience)
                .collect();
            let used = haulier_for(
                self.country,
                self.company,
                &fleets.hauliers,
                unit.carrier,
                city,
            );
            // автопарк, которому не хватает машин или бензина, груз не возьмёт: его повезёт первая компания
            let used = if ready.contains(&used.id) {
                used
            } else {
                first
            };
            let usual = of(&first).0;
            let fast = |h: &&Haulier| dear > 0.0 && of(h).0 <= usual * dear;
            let quick = all.iter().filter(fast).min_by(|a, b| {
                let ((x, n), (y, m)) = (of(a), of(b));
                n.cmp(&m).then(x.total_cmp(&y))
            });
            let cheap = || {
                all.iter().min_by(|a, b| {
                    let ((x, n), (y, m)) = (of(a), of(b));
                    x.total_cmp(&y).then(n.cmp(&m))
                })
            };
            let Some(best) = quick.or_else(cheap) else {
                continue;
            };
            let (was, now) = (of(&used), of(best));
            // смена должна быть заметной: по цене, а в погоне за скоростью — и по дням
            let faster = quick.is_some() && now.1 < was.1;
            let dearer = quick.is_some() && was.0 > usual * dear;
            let cheaper = now.0 < was.0 * WORTH && (quick.is_none() || now.1 <= was.1);
            // дороже прежнего — только на деньги сверх предела
            let extra = (now.0 - was.0) * load * 30.0;
            if best.id == used.id
                || !(faster || dearer || cheaper)
                || extra > 0.0 && extra > self.company.spare()
            {
                continue;
            }
            let what = What::Carrier {
                to: best.id,
                was,
                now,
            };
            booked.retain(|b| b.0 != at);
            if of_fleet(&best.id) {
                booked.push((at, best.id, load));
            }
            plans.push((at, vec![UnitAction::Carrier(best.id)], what));
        }
        plans
    }
}

/// До `room` фирм, с которыми счёт меньше всего; первыми — те, у кого выгоднее.
fn choose<'a>(needs: &[Need], market: &[&'a Seller], room: usize) -> Vec<&'a Seller> {
    // насколько фирма выгоднее порта по товарам, которые продаёт
    let rank = |s: &Seller| {
        let offers = s.offers.iter().zip(needs);
        let shares = offers.filter_map(|(o, need)| {
            let (price, quality, _) = (*o)?;
            Some(worth((price, quality)) / worth((need.port, PORT_QUALITY)))
        });
        shares.fold(f64::INFINITY, f64::min)
    };
    let mut chosen: Vec<&Seller> = Vec::new();
    let mut best = bill(needs, &chosen);
    for _ in 0..room {
        let with = |s: &&'a Seller| {
            let mut list = chosen.clone();
            let i = list.partition_point(|c| rank(c) <= rank(s));
            list.insert(i, *s);
            (bill(needs, &list), list)
        };
        let fresh = market
            .iter()
            .filter(|s| !chosen.iter().any(|c| c.firm == s.firm));
        let next = fresh.map(with).min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((sum, list)) = next.filter(|(sum, _)| *sum < best) else {
            break;
        };
        (best, chosen) = (sum, list);
    }
    chosen
}

/// Цена на шаг ниже, та же или на шаг выше — смотря где прибыль больше. Доля рынка от цены меняется
/// так же, как в [`crate::market`]: привлекательность обратна её квадрату. `limit` — больше зал за день
/// не продаст.
fn better_price(price: f64, cost: f64, sold: f64, demand: f64, limit: f64) -> f64 {
    if sold < 1.0 {
        return price * (1.0 - PRICE_STEP);
    }
    if sold >= limit.floor() {
        // разбирают всё, что есть
        return price * (1.0 + PRICE_STEP);
    }
    let share = (sold / demand).min(0.99);
    let profit = |new: f64| {
        let pull = share * (price / new).powi(2);
        (new - cost) * limit.min(demand * pull / (pull + 1.0 - share))
    };
    let steps = [price * (1.0 - PRICE_STEP), price * (1.0 + PRICE_STEP)];
    let best = steps
        .into_iter()
        .max_by(|a, b| profit(*a).total_cmp(&profit(*b)));
    // меньше полпроцента выгоды — не повод дёргать цену
    best.filter(|&new| profit(new) > profit(price) + profit(price).abs() * 0.005)
        .unwrap_or(price)
}

/// Сколько мелких ивентов решили менеджеры: в партиях версии 6 счётчика нет.
pub(crate) fn solved(company: &Company) -> u32 {
    let log = company.affairs.log.iter();
    log.filter(|r| r.by == By::Managers).count() as u32
}

#[cfg(test)]
mod tests;
