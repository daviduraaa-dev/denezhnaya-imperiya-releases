//! Боты-конкуренты: обычные компании, которые играют теми же командами, что и игрок.
//!
//! Решения принимаются не каждый день: сильный бот думает раз в 2 дня, средний — в 4, слабый — в 8,
//! и боты распределены по дням так, чтобы думали не все сразу. Решения считаются одновременно
//! для всех ботов этого дня: каждый читает общий мир и пишет только свой список команд, со своим
//! генератором от (зерно мира, день, номер компании). Затем команды проходят обычные проверки
//! [`Game`] по порядку номеров компаний, поэтому итог не зависит от числа потоков.
//!
//! Сила — качество решений: сильный выбирает самое выгодное по справочнику [`knowledge`] с учётом
//! конкурентов и следит за ценами, зарплатами и улучшениями; слабый выбирает почти наугад и ничего
//! не пересматривает. Тактика — сколько денег бот готов пустить в рост за одно решение.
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
        let choice = choose_build(country, &market, company, &bot, budget, &mut rng);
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
    manage(world, country, company, bot, &mut plan);
    let cash = finance::decide(country, world, &market.floor, bot, &mut plan);
    let small = market.floor.worth(bot.company) < SMALL;
    if small && start_over(company, bot, cash, &mut plan) {
        return plan;
    }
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
        && let Some((action, cost)) = choose_build(country, market, company, bot, budget, &mut rng)
    {
        budget -= cost;
        plan.push(action);
    }
    upgrade(company, bot, budget, &mut plan);
    plan
}

/// Маленькое дело прогорает, а денег почти нет: снести последнюю постройку и попробовать другое.
/// Слабый замечает это, только когда счёт уже пуст.
fn start_over(company: &Company, bot: &Bot, cash: f64, plan: &mut Vec<Command>) -> bool {
    let month = &company.turnover;
    let days = f64::from(company.day % crate::finance::MONTH).max(1.0);
    let daily = (month.revenue - month.cost) / days;
    let reserve = if bot.strength == Strength::Weak {
        0.0
    } else {
        20.0
    };
    // постройка, которой меньше месяца, ещё не вышла на свой доход
    let ready = company.day >= 25 && days >= 10.0;
    let Some(last) = company.buildings.last() else {
        return false;
    };
    if !ready
        || daily >= 0.0
        || cash > -daily * reserve
        || company.credit.collateral(last.id).is_some()
    {
        return false;
    }
    plan.push(Command::Demolish(last.id));
    true
}

/// Насколько выбор бота случаен: с годами средний и слабый ошибаются реже.
fn whim(company: &Company, strength: Strength) -> f64 {
    let years = f64::from(company.day) / 360.0;
    let pace = if strength == Strength::Weak { 0.3 } else { 0.6 };
    1.0 / (1.0 + years * pace)
}

/// Цены залов, зарплаты и реклама. Слабые боты этим не занимаются.
fn manage(world: &World, country: &Country, company: &Company, bot: &Bot, plan: &mut Vec<Command>) {
    if bot.strength == Strength::Weak {
        return;
    }
    // сильный не даёт людям работать медленнее, средний спохватывается, когда они уже уходят
    let (below, share) = match bot.strength {
        Strength::Strong => (spirit::LOW + 3.0, 0.05),
        _ => (spirit::LEAVE, 0.03),
    };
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
                kind if bot.strength == Strength::Strong
                    && kind.workers(u.level) > 0
                    && u.salary.is_none()
                    && u.staffing() < 0.8 =>
                {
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

/// Что и где построить: команда и её цена. `None` — сейчас ничего.
fn choose_build(
    country: &Country,
    market: &Market,
    company: &Company,
    bot: &Bot,
    budget: f64,
    rng: &mut Random,
) -> Option<(Command, f64)> {
    let mut options = Vec::new();
    let whim = whim(company, bot.strength);
    for (t, (key, cells)) in TEMPLATES.iter().zip(KNOWLEDGE) {
        debug_assert_eq!(t.key, *key);
        for (ci, cell) in cells.iter().enumerate() {
            let Some((profit, cost)) = *cell else {
                continue;
            };
            let home = CITIES[ci] == bot.home;
            if (bot.strength == Strength::Weak && !home) || f64::from(cost) * 1e3 > budget {
                continue;
            }
            let roi = f64::from(profit) / f64::from(cost.max(1));
            let value = roi / (1.0 + 0.5 * market.sellers(ci, sold_product(t)));
            let score = match bot.strength {
                Strength::Strong if value > 0.05 => value * rng.range(0.9, 1.1),
                Strength::Medium => {
                    let away = if home { 0.0 } else { 0.3 };
                    value.clamp(-2.0, 2.0) + rng.range(0.0, 1.5) * whim - away * whim
                }
                Strength::Weak => value.clamp(-1.0, 1.0) + rng.range(0.0, 4.0) * whim,
                Strength::Strong => continue,
            };
            if bot.strength != Strength::Medium || score > 0.5 * whim {
                options.push((score, t, CITIES[ci]));
            }
        }
    }
    options.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, t, city) in options.into_iter().take(3) {
        if let Some((plot, cost)) = find_plot(country, market, company, bot, t, city, budget, rng) {
            let action = Command::BuildTemplate {
                plot,
                key: t.key.into(),
                style: rng.integer(0, i32::from(t.building.style_count()) - 1) as u8,
            };
            return Some((action, cost));
        }
    }
    None
}

/// Свободный подходящий участок и полная цена постройки. Сильный бот выбирает самый дешёвый
/// из найденных, остальные берут первый.
#[allow(clippy::too_many_arguments)]
fn find_plot(
    country: &Country,
    market: &Market,
    company: &Company,
    bot: &Bot,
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
        let tries = match bot.strength {
            Strength::Strong => 48,
            Strength::Medium => 24,
            Strength::Weak => 12,
        };
        let last = c.plot_count() as i32 - 1;
        (0..tries)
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
        if bot.strength != Strength::Strong {
            return Some((plot, cost));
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

/// Улучшения производящих отделов: средний — до 3-го уровня по одному за раз, сильный — до 6-го по два.
fn upgrade(company: &Company, bot: &Bot, mut budget: f64, plan: &mut Vec<Command>) {
    let (cap, count) = match bot.strength {
        Strength::Weak => return,
        Strength::Medium => (3, 1),
        Strength::Strong => (6, 2),
    };
    let mut list: Vec<(f64, UnitRef)> = company
        .buildings
        .iter()
        .filter(|b| !b.stored)
        .flat_map(|b| b.units())
        .filter(|(_, u)| u.kind.is_producing() && u.level < cap && u.staffing() >= 0.9)
        .map(|(at, u)| (u.kind.upgrade_cost(u.level), at))
        .collect();
    list.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    for (cost, at) in list.into_iter().take(count) {
        if cost > budget {
            break;
        }
        budget -= cost;
        plan.push(Command::Unit(at, UnitAction::Upgrade));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knowledge_lists_every_template_in_order() {
        assert_eq!(KNOWLEDGE.len(), TEMPLATES.len());
        for (t, (key, _)) in TEMPLATES.iter().zip(KNOWLEDGE) {
            assert_eq!(t.key, *key);
        }
    }
}
