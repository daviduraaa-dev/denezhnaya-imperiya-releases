//! Боты-конкуренты: обычные компании, которые играют теми же командами, что и игрок.
//!
//! Все боты играют на победу и решают одинаково хорошо: берут выгодное по справочнику [`knowledge`]
//! с учётом конкурентов, следят за ценами, людьми и запасом, выходят в АО, скупают других и
//! защищаются. Сила — только скорость ([`Strength`]): как часто бот думает и сколько успевает за раз.
//! Сильный вдобавок непредсказуем: у каждого свой вкус ([`Bot::taste`]), и из одинаково разумных путей
//! он выбирает свой. Тактика — сколько денег бот готов пустить в рост за одно решение.
//!
//! Боты распределены по дням так, чтобы думали не все сразу. Решения считаются одновременно
//! для всех ботов этого дня: каждый читает общий мир и пишет только свой список команд, со своим
//! генератором от (зерно мира, день, номер компании). Затем команды проходят обычные проверки
//! [`Game`] по порядку номеров компаний, поэтому итог не зависит от числа потоков.
//!
//! Перевод: все строки этого файла — ключи.

mod finance;
mod knowledge;

use bevy_tasks::TaskPool;
use di_lang::{Key, Phrase};

use crate::company::{Company, CompanyId, OwnedBuilding, UnitRef};
use crate::country::{CityId, Country, PlotId};
use crate::economy::{Purpose, World, parallel_map};
use crate::products::Product;
use crate::random::Random;
use crate::setup::{Lineup, MAX_BOTS, Setup};
use crate::spirit;
use crate::templates::{TEMPLATES, Template, TemplateGoods};
use crate::units::UnitKind;
use crate::{Command, CompanyStage, Game, command::UnitAction, rules};
use knowledge::KNOWLEDGE;

/// Города, в которых строятся боты: четыре города исходной игры.
/// Их клетки создаются при запуске партии, а не посреди игрового дня.
pub const CITIES: [CityId; 4] = [CityId(0), CityId(1), CityId(2), CityId(3)];

/// Больше зданий бот не строит: так день не дорожает без конца и игроку остаётся земля.
pub const MAX_BUILDINGS: usize = 200;

/// Капитал маленького дела: в нём бот любой тактики вкладывает не меньше такой доли, а когда денег
/// совсем мало — почти всё: иначе осторожный застревает навсегда.
const SMALL: f64 = 3e6;
const SMALL_SHARE: f64 = 0.6;
const LAST: (f64, f64) = (150e3, 0.9);

/// Вариант не хуже этой доли лучшего — хороший, на остальные денег не тратят.
const GOOD: f64 = 0.5;
/// Прибыль за полгода на доллар вложений, выше которой разницы уже нет: дело окупится за месяц.
const QUICK: f64 = 6.0;
/// Насколько вкус сильного бота к отрасли и к городу меняет оценку хорошего варианта.
const TRADE_TASTE: f64 = 0.5;
const CITY_TASTE: f64 = 0.3;
/// Наименьшая отдача постройки за полгода, на доллар цены: хуже никто не строит.
const LEAST: f64 = 0.05;

/// Скорость решений. На их качество сила не влияет.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strength {
    Weak,
    Medium,
    Strong,
}

impl Strength {
    /// Дней между решениями.
    pub fn interval(self) -> u32 {
        match self {
            Self::Weak => 8,
            Self::Medium => 4,
            Self::Strong => 2,
        }
    }

    /// Сколько отделов бот успевает улучшить за одно решение.
    fn upgrades(self) -> usize {
        match self {
            Self::Weak | Self::Medium => 1,
            Self::Strong => 2,
        }
    }

    pub fn name(self) -> Key {
        match self {
            Self::Weak => Key("слабый"),
            Self::Medium => Key("средний"),
            Self::Strong => Key("сильный"),
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tactic {
    Aggressive,
    Moderate,
    Passive,
}

impl Tactic {
    /// Доля денег, которую бот готов вложить за одно решение: остальное — запас.
    pub fn share(self) -> f64 {
        match self {
            Self::Aggressive => 0.9,
            Self::Moderate => 0.6,
            Self::Passive => 0.3,
        }
    }

    pub fn name(self) -> Key {
        match self {
            Self::Aggressive => Key("агрессивный"),
            Self::Moderate => Key("умеренный"),
            Self::Passive => Key("пассивный"),
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bot {
    pub company: CompanyId,
    pub strength: Strength,
    pub tactic: Tactic,
    /// Город, с которого бот начинает.
    pub home: CityId,
}

/// К чему у сильного бота есть вкус.
#[derive(Clone, Copy)]
enum Matter {
    /// Номер шаблона.
    Trade(usize),
    City(CityId),
    /// Откуда брать деньги.
    Money,
    /// Когда становиться АО.
    Public,
    /// Кого скупать.
    Target(CompanyId),
}

impl Bot {
    /// Насколько это по душе сильному боту, `0..=1`: постоянно всю партию, у каждого бота и в каждой
    /// партии по-своему. У остальных вкусов нет.
    fn taste(&self, seed: i64, matter: Matter) -> Option<f64> {
        if self.strength != Strength::Strong {
            return None;
        }
        let matter = match matter {
            Matter::Money => 1,
            Matter::Public => 2,
            Matter::City(c) => 1 << 8 | u64::from(c.0),
            Matter::Trade(i) => 2 << 8 | i as u64,
            Matter::Target(c) => 1 << 20 | u64::from(c.0),
        };
        // день 0: решения ботов начинаются с первого
        let part = matter << 32 | u64::from(self.company.0);
        Some(Purpose::Bots.random(seed, 0, part).number())
    }

    /// Во сколько раз такая постройка милее сильному боту, чем обычная. Свой город он любит больше других.
    fn liking(&self, seed: i64, trade: usize, city: CityId) -> f64 {
        let weigh =
            |taste: Option<f64>, weight| taste.map_or(1.0, |t: f64| 1.0 + (2.0 * t - 1.0) * weight);
        let place = self.taste(seed, Matter::City(city));
        let place = place.map(|t| if city == self.home { 1.0 } else { t });
        weigh(self.taste(seed, Matter::Trade(trade)), TRADE_TASTE) * weigh(place, CITY_TASTE)
    }
}

/// Вымышленные названия компаний ботов.
pub(crate) const NAMES: [&str; MAX_BOTS as usize] = [
    "Гранит-Групп",
    "Северный ветер",
    "Медный всадник",
    "Ладья",
    "Белый журавль",
    "Три кита",
    "Золотое руно",
    "Сосновый бор",
    "Звезда Востока",
    "Речная пристань",
    "Каменный цветок",
    "Синяя птица",
    "Полярный круг",
    "Тёплый ключ",
    "Малахит",
    "Огниво",
    "Жар-птица",
    "Старый маяк",
    "Добрый хлеб",
    "Купец и сыновья",
    "Небесный свод",
    "Железный конь",
    "Седьмое небо",
    "Солнечный двор",
    "Лунный камень",
    "Верхний город",
    "Тихая гавань",
    "Кедровый край",
    "Янтарный путь",
    "Серебряный ручей",
    "Красный угол",
    "Ясный сокол",
];

/// Создать компании ботов. Силы перемешаны генератором мира: порядок номеров даёт
/// преимущество при найме и закупке, и оно не должно доставаться только сильным.
pub(crate) fn spawn(world: &mut World, setup: &Setup) {
    let Lineup {
        strong,
        medium,
        weak,
    } = setup.bots;
    let mut strengths: Vec<_> = [
        (Strength::Strong, strong),
        (Strength::Medium, medium),
        (Strength::Weak, weak),
    ]
    .into_iter()
    .flat_map(|(s, n)| std::iter::repeat_n(s, usize::from(n)))
    .take(usize::from(MAX_BOTS))
    .collect();
    let mut rng = Purpose::Bots.random(world.seed, 0, u64::MAX);
    for i in (1..strengths.len()).rev() {
        strengths.swap(i, rng.integer(0, i as i32) as usize);
    }
    for (i, strength) in strengths.into_iter().enumerate() {
        let mut company = Company::new(CompanyStage::Sole);
        company.name = Phrase::proper(NAMES[i]);
        company.cash = setup.bot_cash;
        world.companies.push(company);
        world.bots.push(Bot {
            company: CompanyId(world.companies.len() as u32 - 1),
            strength,
            tactic: [Tactic::Aggressive, Tactic::Moderate, Tactic::Passive][i % 3],
            home: CITIES[i % CITIES.len()],
        });
    }
}

/// Решения ботов этого дня: одновременно по ботам, затем по порядку через проверки команд.
pub(crate) fn play(game: &mut Game, country: &Country, pool: &TaskPool) {
    let plans = decide_all(country, &game.world, pool);
    for (company, plan) in plans {
        for action in plan {
            // отказ — обычное дело: участок мог занять бот, который ходил раньше
            let _ = game.apply_bot(country, company, action);
        }
    }
}

/// Сыграть день за компанию игрока решениями бота: так прогоны баланса узнают, достижима ли победа.
pub fn autoplay(game: &mut Game, country: &Country, player: &Bot) {
    let world = &game.world;
    let day = world.cities.day;
    if !day.is_multiple_of(player.strength.interval()) {
        return;
    }
    let market = Market::new(country, world);
    for action in decide(country, world, &market, player, day) {
        let _ = game.act_for(country, player.company, action);
    }
}

/// Новая компания из корпорации сразу строит первые предприятия: обычными командами на свои деньги.
pub(crate) fn settle_in(game: &mut Game, country: &Country, id: CompanyId) {
    const FIRST: u64 = 12;
    let bots = &game.world.bots;
    let Ok(i) = bots.binary_search_by_key(&id, |b| b.company) else {
        return;
    };
    let bot = bots[i];
    for n in 1..=FIRST {
        let world = &game.world;
        let market = Market::new(country, world);
        let day = world.cities.day;
        let mut rng = Purpose::Bots.random(world.seed, day, n << 32 | u64::from(id.0));
        let company = &world.companies[id.index()];
        let budget = company.cash.max(0.0) * bot.tactic.share();
        let choice = choose_build(
            country,
            &market,
            company,
            &bot,
            (budget, company.cash),
            &mut rng,
        );
        if let Some((action, _)) = choice {
            let _ = game.apply_bot(country, id, action);
        }
    }
}

/// Только решения, без изменения мира. Отдельно — для замеров.
pub fn decide_all(
    country: &Country,
    world: &World,
    pool: &TaskPool,
) -> Vec<(CompanyId, Vec<Command>)> {
    let day = world.cities.day;
    let due: Vec<Bot> = world
        .bots
        .iter()
        .filter(|b| (day + b.company.0).is_multiple_of(b.strength.interval()))
        .copied()
        .collect();
    if due.is_empty() {
        return Vec::new();
    }
    let market = Market::new(country, world);
    // до четырёх ботов — без заданий: по замеру `bots_time` задание дороже самих решений
    parallel_map(pool, &due, 4, |bot| {
        (bot.company, decide(country, world, &market, bot, day))
    })
}

/// Общая картина рынка на день, только для чтения.
struct Market {
    /// Зерно мира: от него вкусы.
    seed: i64,
    /// Занятые участки, по возрастанию.
    occupied: Vec<PlotId>,
    /// Сколько отделов сбыта и торговых залов продают товар: `город бота × товар`.
    sellers: Vec<u16>,
    floor: finance::Floor,
}

impl Market {
    fn new(country: &Country, world: &World) -> Self {
        let mut occupied = Vec::new();
        let mut sellers = vec![0u16; CITIES.len() * Product::COUNT];
        for b in world.companies.iter().flat_map(|c| &c.buildings) {
            if b.stored {
                continue;
            }
            occupied.push(b.plot);
            let Some(ci) = country
                .city_of(b.plot)
                .and_then(|c| CITIES.iter().position(|&x| x == c))
            else {
                continue;
            };
            for u in b.units.iter().flatten() {
                if matches!(u.kind, UnitKind::Sales | UnitKind::Retail)
                    && let Some(p) = u.product
                {
                    let n = &mut sellers[ci * Product::COUNT + p.index()];
                    *n = n.saturating_add(1);
                }
            }
        }
        occupied.sort_unstable();
        Self {
            seed: world.seed,
            occupied,
            sellers,
            floor: finance::Floor::new(world),
        }
    }

    fn free(&self, plot: PlotId) -> bool {
        self.occupied.binary_search(&plot).is_err()
    }

    fn sellers(&self, city: usize, product: Option<Product>) -> f64 {
        product.map_or(0.0, |p| {
            f64::from(self.sellers[city * Product::COUNT + p.index()])
        })
    }
}

fn decide(country: &Country, world: &World, market: &Market, bot: &Bot, day: u32) -> Vec<Command> {
    let company = &world.companies[bot.company.index()];
    let mut rng = Purpose::Bots.random(world.seed, day, u64::from(bot.company.0));
    let mut plan = Vec::new();
    manage(world, country, company, &mut plan);
    let cash = finance::decide(country, world, &market.floor, bot, &mut plan);
    let small = market.floor.worth(bot.company) < SMALL;
    // на стройку может не остаться ничего, хотя деньги на счёте есть
    if small && start_over(company, cash.max(company.cash), &mut plan) {
        return plan;
    }
    let cash = cash - running(company) - pledged(country, company);
    let least = match small {
        true if cash < LAST.0 => LAST.1,
        true => SMALL_SHARE,
        false => 0.0,
    };
    let mut budget = cash.max(0.0) * bot.tactic.share().max(least);
    // предел — только ботам: за игрока в прогонах решает тот же код
    let room = company.buildings.len() < MAX_BUILDINGS || !world.is_bot(bot.company);
    let expand = (bot.tactic != Tactic::Passive || rng.number() < 0.5) && room;
    if expand
        && let Some((action, cost)) =
            choose_build(country, market, company, bot, (budget, cash), &mut rng)
    {
        budget -= cost;
        plan.push(action);
    }
    upgrade(company, bot, budget, &mut plan);
    plan
}

/// Дней, за которые судят о прибыли: разовая закупка их не определяет.
const RECENT: usize = 10;
/// Постройка моложе ещё не вышла на свой доход.
const GROWN_UP: usize = 25;
/// Убыточное дело ждёт сноса, пока денег хватает на столько дней.
const ENDURE: f64 = 20.0;

/// Маленькое дело прогорает, а денег почти нет: снести самую убыточную постройку и попробовать другое.
/// Стройка убытком не считается, иначе бот сносил бы здоровое дело сразу после вложений.
fn start_over(company: &Company, cash: f64, plan: &mut Vec<Command>) -> bool {
    let journal = &company.journal;
    let losing = |daily: f64| daily < 0.0 && cash <= -daily * ENDURE;
    if !journal.daily(RECENT).is_some_and(losing) {
        return false;
    }
    let free = |b: &&OwnedBuilding| company.credit.collateral(b.id).is_none();
    let list = company.buildings.iter().filter(free);
    let worst = list
        .filter_map(|b| Some((journal.daily_at(b.id, RECENT, GROWN_UP)?, b.id)))
        .min_by(|a, b| a.0.total_cmp(&b.0));
    let Some((_, id)) = worst.filter(|w| w.0 < 0.0) else {
        return false;
    };
    plan.push(Command::Demolish(id));
    true
}

/// Цены залов, зарплаты, рабочий дух и реклама.
fn manage(world: &World, country: &Country, company: &Company, plan: &mut Vec<Command>) {
    // не ждать, пока люди начнут работать медленнее и уходить
    let (below, share) = (spirit::LOW + 3.0, 0.05);
    let money = company.cash.max(0.0) * share;
    for help in company.cheer(country, &world.cities, below, money) {
        plan.push(Command::Encourage(help.building, help.deed));
    }
    let working = |b: &&OwnedBuilding| !b.stored && !b.spirit.idle();
    for b in company.buildings.iter().filter(working) {
        for (at, u) in b.units() {
            match u.kind {
                UnitKind::Retail => {
                    for sale in &u.report.sales {
                        let p = sale.product;
                        let (stock, price) = (u.stock.amount(p), u.price(p));
                        let base = p.def().base_price;
                        let wanted = if stock > 5.0 * sale.sold + 1.0 {
                            price * 0.95
                        } else if stock < 1.5 * sale.sold {
                            price * 1.05
                        } else {
                            continue;
                        };
                        let wanted = wanted.clamp(base * 0.6, base * 2.0);
                        if (wanted - price).abs() > price * 0.005 {
                            plan.push(Command::Unit(at, UnitAction::Price(p, wanted)));
                        }
                    }
                }
                UnitKind::Advertise if u.budget == 0.0 && company.cash > 100_000.0 => {
                    let budget = (company.cash * 0.0005).min(300.0).floor();
                    plan.push(Command::Unit(at, UnitAction::Budget(budget)));
                }
                kind if kind.workers(u.level) > 0 && u.salary.is_none() && u.staffing() < 0.8 => {
                    if let Some(city) = country.city_of(b.plot) {
                        let wage = (world.cities.get(city).wage * 1.3).floor();
                        plan.push(Command::Unit(at, UnitAction::Salary(Some(wage))));
                    }
                }
                _ => {}
            }
        }
    }
}

/// Дней, самый дорогой из которых показывает, сколько денег нужно работе.
const MEMORY: usize = 60;

/// Сколько денег нужно под рукой работающим предприятиям на сырьё, товар и зарплату: самый дорогой
/// день за два месяца. Без них лучший завод встаёт ради новой лавки, а оставленное по нынешним,
/// уже упавшим расходам его не поднимет.
fn running(company: &Company) -> f64 {
    company.journal.dearest(MEMORY)
}

/// Сколько денег ещё понадобится новым предприятиям, пока они не начнут кормить себя.
fn pledged(country: &Country, company: &Company) -> f64 {
    let new = company.buildings.iter().filter(|b| {
        let journal = &company.journal;
        !b.stored && journal.detailed() && journal.daily_at(b.id, 1, GROWN_UP).is_none()
    });
    new.filter_map(|b| {
        let city = country.city_of(b.plot)?;
        let city = CITIES.iter().position(|&c| c == city)?;
        let trade = |u: &&crate::Unit| matches!(u.kind, UnitKind::Sales | UnitKind::Retail);
        let product = b.units.iter().rev().flatten().find(trade)?.product;
        let known = TEMPLATES.iter().zip(KNOWLEDGE);
        let mut same = known.filter(|(t, _)| t.building == b.kind && sold_product(t) == product);
        let (_, _, need) = same.next()?.1.1[city]?;
        Some(f64::from(need) * 1e3)
    })
    .sum()
}

/// Товар, который продаёт шаблон: последний отдел сбыта или торговый зал.
fn sold_product(t: &Template) -> Option<Product> {
    let unit = t
        .units
        .iter()
        .rev()
        .find(|u| matches!(u.kind, UnitKind::Sales | UnitKind::Retail));
    match unit?.goods {
        TemplateGoods::Goods(p) => Some(p),
        _ => None,
    }
}

/// Вариант постройки: отдача, номер шаблона, город и хватает ли на него денег сейчас.
struct Choice {
    value: f64,
    trade: usize,
    city: CityId,
    ready: bool,
}

/// Сколько вариантов бот проверяет, пока не найдёт свободный участок.
const LOOK: usize = 6;

/// Что и где построить: команда и её цена. `None` — сейчас ничего. На стройку можно пустить
/// `budget`, а вместе с первым товаром она должна уложиться в `cash`.
fn choose_build(
    country: &Country,
    market: &Market,
    company: &Company,
    bot: &Bot,
    (budget, cash): (f64, f64),
    rng: &mut Random,
) -> Option<(Command, f64)> {
    // пока дело приносит деньги, маленькая компания подождёт и накопит на хорошее, а не потратит
    // последнее на что попало
    let worth = market.floor.worth(bot.company);
    let earns = company.journal.daily(RECENT).is_some_and(|d| d > 0.0);
    let reach = if worth < SMALL && earns {
        worth.max(cash)
    } else {
        cash
    };
    let strong = bot.strength == Strength::Strong;
    let mut options = Vec::new();
    for (trade, (t, (key, cells))) in TEMPLATES.iter().zip(KNOWLEDGE).enumerate() {
        debug_assert_eq!(t.key, *key);
        for (at, (&cell, city)) in cells.iter().zip(CITIES).enumerate() {
            let Some((profit, cost, need)) = cell else {
                continue;
            };
            // предприятию нужны и деньги на первый товар: без них оно встанет и прогорит
            let whole = f64::from(cost + need);
            let roi = f64::from(profit) / whole.max(1.0);
            let value = roi / (1.0 + 0.5 * market.sellers(at, sold_product(t)));
            if value > LEAST && whole * 1e3 <= reach {
                options.push(Choice {
                    value: value * rng.range(0.9, 1.1),
                    trade,
                    city,
                    ready: f64::from(cost) * 1e3 <= budget && whole * 1e3 <= cash,
                });
            }
        }
    }
    let mut place = |c: &Choice, money: f64| {
        let t = &TEMPLATES[c.trade];
        let (plot, cost) = find_plot(country, market, company, t, c.city, money, rng)?;
        let action = Command::BuildTemplate {
            plot,
            key: t.key.into(),
            style: rng.integer(0, i32::from(t.building.style_count()) - 1) as u8,
        };
        Some((action, cost))
    };
    // лучшее из того, под что есть участок: с ним сравнивается остальное
    options.sort_by(|a, b| b.value.total_cmp(&a.value));
    let mut top = options.iter().take(LOOK);
    let (best, built) = top.find_map(|c| Some((c, place(c, reach)?)))?;
    if !strong && best.ready && built.1 <= budget {
        return Some(built);
    }
    let good = best.value.min(QUICK) * GOOD;
    options.retain_mut(|c| {
        let keep = c.ready && c.value >= good;
        c.value = c.value.min(QUICK) * bot.liking(market.seed, c.trade, c.city);
        keep
    });
    options.sort_by(|a, b| b.value.total_cmp(&a.value));
    let mut top = options.iter().take(LOOK);
    top.find_map(|c| place(c, budget))
}

/// Сколько участков бот смотрит, выбирая место.
const TRIES: usize = 48;

/// Самый дешёвый подходящий участок из нескольких случайных и полная цена постройки.
fn find_plot(
    country: &Country,
    market: &Market,
    company: &Company,
    t: &Template,
    city: CityId,
    budget: f64,
    rng: &mut Random,
) -> Option<(PlotId, f64)> {
    let c = country.city(city);
    let deposit = matches!(
        t.building.def().needs,
        Some(crate::buildings::SiteNeed::Deposit)
    );
    let candidates: Vec<PlotId> = if deposit {
        let list = c.deposits.iter().filter_map(|&d| country.deposit_plot(d));
        list.collect()
    } else {
        let last = c.plot_count() as i32 - 1;
        (0..TRIES)
            .map(|_| PlotId(c.first_plot.0 + rng.integer(0, last) as u32))
            .collect()
    };
    let mut best: Option<(PlotId, f64)> = None;
    for plot in candidates {
        if !market.free(plot) {
            continue;
        }
        let Some(cost) = template_cost(country, company, plot, t) else {
            continue;
        };
        if cost > budget {
            continue;
        }
        if best.is_none_or(|(_, c)| cost < c) {
            best = Some((plot, cost));
        }
    }
    best
}

/// Полная цена шаблона на участке, если он туда подходит. Повторяет проверки постройки,
/// чтобы не тратить попытки; окончательно решает сама команда.
fn template_cost(country: &Country, company: &Company, plot: PlotId, t: &Template) -> Option<f64> {
    rules::can_build(country, company, plot, t.building).ok()?;
    let site = country.site(plot)?;
    let mut cost = t.building.def().cost + site.plot.price;
    for spec in t.units {
        let product = match spec.goods {
            TemplateGoods::Goods(p) => Some(p),
            TemplateGoods::Deposit => Some(country.deposit(site.plot.deposit?).resource),
            TemplateGoods::QuarryBest => rules::quarry_products(site.plot).last().copied(),
            TemplateGoods::Study(_) => None,
        };
        if product.is_some_and(|p| {
            !rules::product_allowed(country, spec.kind, p, Some(plot), Some(t.building))
        }) {
            return None;
        }
        cost += spec.kind.def().cost;
    }
    if let Some(property) = t.building.def().property {
        cost += rules::materials_plan(country, company, property, site.city_id, 1).cost;
    }
    Some(cost)
}

/// До какого уровня боты улучшают отделы.
const TOP_LEVEL: u32 = 6;
/// Отдел, у которого скопилось больше стольких дней выпуска, не улучшают: лишнее не купят, а людям платить.
const PILE: f64 = 3.0;

/// Улучшения производящих отделов, начиная с дешёвых.
fn upgrade(company: &Company, bot: &Bot, mut budget: f64, plan: &mut Vec<Command>) {
    let mut list: Vec<(f64, UnitRef)> = company
        .buildings
        .iter()
        .filter(|b| !b.stored)
        .flat_map(|b| b.units())
        .filter(|(_, u)| u.kind.is_producing() && u.level < TOP_LEVEL && u.staffing() >= 0.9)
        .filter(|(_, u)| {
            let stock = u.product.map_or(0.0, |p| u.stock.amount(p));
            stock <= u.report.done * PILE
        })
        .map(|(at, u)| (u.kind.upgrade_cost(u.level), at))
        .collect();
    list.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    for (cost, at) in list.into_iter().take(bot.strength.upgrades()) {
        if cost > budget {
            break;
        }
        budget -= cost;
        plan.push(Command::Unit(at, UnitAction::Upgrade));
    }
}

#[cfg(test)]
mod tests;
