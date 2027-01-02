//! Баланс соперничества: кто из ботов доходит до АО, кто и почему разоряется, кого поглощают, чем
//! сильные отличаются друг от друга и когда может победить игрок. За игрока решает такой же бот.
//! `cargo run --release -p di_core --example rivals [лет] [зёрен] [ботов] [игрок: 0 — нет, 1–3 — слабый, средний, сильный] [подробно]`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU32, Ordering};

use bevy_tasks::TaskPoolBuilder;
use di_core::bots::{Bot, CITIES, Strength, Tactic, autoplay};
use di_core::finance::{SHARES, Stock};
use di_core::rivalry::Story;
use di_core::setup::{Lineup, Mode, Setup};
use di_core::{Building, BuildingId, CityId, Company, CompanyStage, Country, Game, Product};

/// Где и что: вид здания, его товар и город.
type Trade = (Building, Option<Product>, CityId);

/// Годы, на концы которых запоминается капитал.
const MARKS: [u32; 4] = [1, 2, 5, 10];

struct Life {
    bot: Bot,
    /// Был в партии с первого дня, а не вырос из корпорации.
    first: bool,
    public: Option<u32>,
    worth: [Option<f64>; MARKS.len()],
    /// Постройки по порядку.
    built: Vec<(u32, BuildingId, Trade)>,
    /// Чем торговал в конце первого года.
    trades: BTreeSet<Trade>,
    /// День первого кредита, выпуска облигаций и продажи своих акций.
    money: [Option<u32>; 3],
    /// Наименьший счёт за первый год и день, когда он таким был.
    low: (f64, u32),
    diary: Vec<String>,
}

struct Party {
    seed: i64,
    lives: Vec<Life>,
    game: Game,
    /// Чем кончались компании игрока: день и что случилось.
    player: Vec<(u32, String)>,
    /// Скупок объявлено и отбито: ботами между собой, у игрока, игроком.
    bids: [[u32; 2]; 3],
}

fn years(day: u32) -> f64 {
    f64::from(day) / 360.0
}

fn trades(country: &Country, c: &Company) -> Vec<(BuildingId, Trade)> {
    let list = c.buildings.iter().filter(|b| !b.stored);
    list.filter_map(|b| {
        let goods = b.units.iter().flatten().rev().find_map(|u| u.product);
        Some((b.id, (b.kind, goods, country.city_of(b.plot)?)))
    })
    .collect()
}

fn play(country: &Country, setup: &Setup, seed: i64, length: u32, hero: Option<Strength>) -> Party {
    let pool = TaskPoolBuilder::new().num_threads(1).build();
    let mut game = Game::with_setup(country, seed, setup);
    let mut lives: Vec<Life> = Vec::new();
    let mut player = Vec::new();
    let (mut bids, mut told) = ([[0; 2]; 3], 0);
    let hero = hero.map(|strength| Bot {
        company: game.player,
        strength,
        tactic: Tactic::Aggressive,
        home: CITIES[0],
    });
    for day in 1..=length * 360 {
        game.run_day(country, &pool);
        if let Some(hero) = &hero {
            autoplay(&mut game, country, hero);
            // человек после неудачного начала пробует снова
            let me = &mut game.world.companies[game.player.index()];
            if me.buildings.is_empty() && me.cash < 60e3 {
                me.cash = 500e3;
            }
            if let Some(r) = game.world.rivalry.recap(game.player)
                && r.day == game.world.cities.day
            {
                player.push((r.day, format!("{:?}", r.ending)));
            }
        }
        let w = &game.world;
        for happening in w.rivalry.stories.iter().filter(|h| h.id > told) {
            let (by, company, end) = match happening.story {
                Story::Bid { by, company } => (by, company, 0),
                Story::Repelled { by, company } => (by, company, 1),
                _ => continue,
            };
            let whose = if company == game.player {
                1
            } else {
                usize::from(by == game.player) * 2
            };
            bids[whose][end] += 1;
        }
        told = w.rivalry.stories.last().map_or(told, |h| h.id);
        for bot in &w.bots {
            if !lives.iter().any(|l| l.bot.company == bot.company) {
                lives.push(Life {
                    bot: *bot,
                    first: day == 1,
                    public: None,
                    worth: [None; MARKS.len()],
                    built: Vec::new(),
                    trades: BTreeSet::new(),
                    money: [None; 3],
                    low: (f64::MAX, 0),
                    diary: Vec::new(),
                });
            }
        }
        for life in &mut lives {
            let id = life.bot.company;
            let c = &w.companies[id.index()];
            if c.away {
                continue;
            }
            if life.public.is_none() && c.stage == CompanyStage::Public {
                life.public = Some(day);
            }
            let sold = c.portfolio.held(Stock::Public(id)) < SHARES && life.public.is_some();
            let now = [
                !c.credit.loans.is_empty(),
                c.portfolio.issue.is_some(),
                sold,
            ];
            for (since, now) in life.money.iter_mut().zip(now) {
                *since = since.or(now.then_some(day));
            }
            if let Some(i) = MARKS.iter().position(|y| y * 360 == day) {
                life.worth[i] = Some(w.net_worth(id));
            }
            // дальше первого года подробности не нужны
            if day > 360 {
                continue;
            }
            let now = trades(country, c);
            for &(at, trade) in &now {
                if !life.built.iter().any(|b| b.1 == at) {
                    life.built.push((day, at, trade));
                    life.diary
                        .push(format!("{day}: построил {trade:?}, счёт {:.0}", c.cash));
                }
            }
            if c.cash < life.low.0 {
                life.low = (c.cash, day);
            }
            if day.is_multiple_of(10) {
                life.diary.push(format!(
                    "{day}: счёт {:.0}, капитал {:.0}, долг {:.0}, зданий {}, месяц {:+.0}",
                    c.cash,
                    w.net_worth(id),
                    c.debt(),
                    c.buildings.len(),
                    c.turnover.revenue - c.turnover.cost,
                ));
            }
            if day == 360 {
                life.trades = now.iter().map(|x| x.1).collect();
            }
        }
        // дальше победы смотреть нечего
        if !game.world.rivalry.winners.is_empty() {
            break;
        }
    }
    Party {
        seed,
        lives,
        game,
        player,
        bids,
    }
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(f64::NAN)
}

fn mean(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / v.len() as f64
}

fn percent(part: usize, all: usize) -> f64 {
    100.0 * part as f64 / all.max(1) as f64
}

fn detail(p: &Party) {
    let w = &p.game.world;
    println!("зерно {} ({:.1} г):", p.seed, years(w.cities.day));
    for f in &w.rivalry.fates {
        let Some(life) = p.lives.iter().find(|l| l.bot.company == f.company) else {
            continue;
        };
        let how = match f.by {
            None => "разорилась".to_owned(),
            Some(by) if by == p.game.player => "поглощена ИГРОКОМ".to_owned(),
            Some(by) => format!("поглощена {}", w.companies[by.index()].name),
        };
        println!(
            "   {:.1}г {} ({}, {}) — {how}",
            years(f.day),
            w.companies[f.company.index()].name,
            life.bot.strength.name(),
            life.bot.tactic.name()
        );
        if f.day <= 360 {
            for line in &life.diary {
                println!("        {line}");
            }
        }
    }
    for b in &w.bots {
        let c = &w.companies[b.company.index()];
        if c.stage != CompanyStage::Public {
            let life = p.lives.iter().find(|l| l.bot.company == b.company);
            for line in life.iter().flat_map(|l| &l.diary) {
                println!("        {line}");
            }
        }
        println!(
            "   жива: {} ({}, {}) {} {:.1}м, счёт {:.1}м, зданий {}, долг {:.1}м, рейтинг {:.0}, своих акций {}",
            c.name,
            b.strength.name(),
            b.tactic.name(),
            c.stage.def().name,
            w.net_worth(b.company) / 1e6,
            c.cash / 1e6,
            c.buildings.len(),
            c.debt() / 1e6,
            c.credit.rating,
            c.portfolio.held(Stock::Public(b.company)),
        );
    }
}

fn by_strength(parties: &[Party], s: Strength, length: u32) {
    let all: Vec<_> = parties
        .iter()
        .flat_map(|p| {
            let mine = p.lives.iter().filter(|l| l.first && l.bot.strength == s);
            mine.map(|l| {
                let mut fates = p.game.world.rivalry.fates.iter();
                (l, fates.find(|f| f.company == l.bot.company))
            })
        })
        .collect();
    let n = all.len();
    let ruined = |days: u32| {
        let gone = |f: &di_core::rivalry::Fate| f.by.is_none() && f.day <= days;
        all.iter().filter(|x| x.1.is_some_and(gone)).count()
    };
    let public: Vec<_> = all
        .iter()
        .filter_map(|x| x.0.public)
        .map(f64::from)
        .collect();
    let absorbed = all
        .iter()
        .filter(|x| x.1.is_some_and(|f| f.by.is_some()))
        .count();
    println!(
        "{} — {n}: разорились за 3 мес {} ({:.0}%), за год {} ({:.0}%), за 3 года {}, всего {} ({:.0}%); поглощены {absorbed} ({:.0}%); до АО {} ({:.0}%), медиана {:.0} дн.",
        s.name(),
        ruined(100),
        percent(ruined(100), n),
        ruined(360),
        percent(ruined(360), n),
        ruined(1080),
        ruined(u32::MAX),
        percent(ruined(u32::MAX), n),
        percent(absorbed, n),
        public.len(),
        percent(public.len(), n),
        median(public.clone()),
    );
    for (i, y) in MARKS.iter().enumerate().filter(|(_, y)| **y <= length) {
        // разорившиеся считаются за ноль, поглощённые не считаются
        let worth: Vec<_> = all
            .iter()
            .filter(|x| x.0.worth[i].is_some() || x.1.is_some_and(|f| f.by.is_none()))
            .map(|x| x.0.worth[i].unwrap_or(0.0) / 1e6)
            .collect();
        println!(
            "   капитал через {y} г, млн: средний {:.1}, медиана {:.1}, {}",
            mean(&worth),
            median(worth.clone()),
            worth.len()
        );
    }
}

/// Насколько разные пути у ботов одной силы.
fn variety(parties: &[Party], s: Strength) {
    let mine: Vec<_> = parties
        .iter()
        .flat_map(|p| &p.lives)
        .filter(|l| l.first && l.bot.strength == s)
        .collect();
    let mut first: BTreeMap<String, usize> = BTreeMap::new();
    let mut paths = BTreeSet::new();
    let mut cities = [0; CITIES.len()];
    for l in &mine {
        let Some((_, _, t)) = l.built.first() else {
            continue;
        };
        *first.entry(format!("{:?}/{:?}", t.0, t.1)).or_default() += 1;
        if let Some(i) = CITIES.iter().position(|&c| c == t.2) {
            cities[i] += 1;
        }
        let path: Vec<_> = l.built.iter().take(3).map(|b| b.2).collect();
        paths.insert(path);
    }
    let mut top: Vec<_> = first.iter().map(|(k, n)| (*n, k)).collect();
    top.sort();
    top.reverse();
    let begun: usize = first.values().sum();
    // сходство: общая часть занятий двух ботов через год
    let sets: Vec<_> = mine.iter().map(|l| &l.trades).collect();
    let sets: Vec<_> = sets.into_iter().filter(|t| !t.is_empty()).collect();
    let mut same = Vec::new();
    for (i, a) in sets.iter().enumerate() {
        for b in &sets[i + 1..] {
            let both = a.intersection(b).count() as f64;
            same.push(both / a.union(b).count() as f64);
        }
    }
    println!(
        "{}: первых дел {} видов, самое частое {:.0}% ({}), городов начала {cities:?}, разных троек первых построек {} из {begun}; занятий через год {:.1}, сходство двух ботов {:.2}",
        s.name(),
        first.len(),
        percent(top.first().map_or(0, |t| t.0), begun),
        top.iter()
            .take(4)
            .map(|t| format!("{} {}", t.1, t.0))
            .collect::<Vec<_>>()
            .join(", "),
        paths.len(),
        mean(&sets.iter().map(|s| s.len() as f64).collect::<Vec<_>>()),
        mean(&same),
    );
    let mut public: Vec<_> = mine.iter().filter_map(|l| l.public).collect();
    public.sort_unstable();
    let at = |q: usize| public.get(public.len() * q / 4).copied().unwrap_or(0);
    let used = |i: usize| {
        let days = mine.iter().filter_map(|l| l.money[i]).map(f64::from);
        let days: Vec<_> = days.collect();
        format!(
            "{:.0}% (день {:.0})",
            percent(days.len(), mine.len()),
            median(days.clone())
        )
    };
    println!(
        "   АО: четверти {} / {} / {} дн.; кредит {}, облигации {}, свои акции {}",
        at(1),
        at(2),
        at(3),
        used(0),
        used(1),
        used(2)
    );
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let number = |i: usize, or: u32| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(or);
    let (length, seeds, total) = (number(1, 20), number(2, 4), number(3, 12) as u8);
    let hero = match args.get(4).map(String::as_str) {
        Some("1") => Some(Strength::Weak),
        Some("2") => Some(Strength::Medium),
        Some("3") => Some(Strength::Strong),
        _ => None,
    };
    let pool = TaskPoolBuilder::new().num_threads(8).build();
    let country = Country::new(&pool);
    country.prepare(&pool, &CITIES);
    drop(pool);
    let setup = Setup {
        bots: Lineup::default_for(Mode::Single, total),
        ..Setup::default()
    };
    // партии независимы: по одной на поток
    let next = AtomicU32::new(1);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let mut parties: Vec<Party> = std::thread::scope(|scope| {
        let work = || {
            let mut done = Vec::new();
            loop {
                let seed = next.fetch_add(1, Ordering::Relaxed);
                if seed > seeds {
                    break done;
                }
                done.push(play(&country, &setup, i64::from(seed), length, hero));
            }
        };
        let workers: Vec<_> = (0..threads.min(12)).map(|_| scope.spawn(work)).collect();
        let parties = workers.into_iter().flat_map(|w| w.join().expect("партия"));
        parties.collect()
    });
    parties.sort_by_key(|p| p.seed);
    if args.get(5).is_some() {
        parties.iter().for_each(detail);
    }
    for s in [Strength::Strong, Strength::Medium, Strength::Weak] {
        by_strength(&parties, s, length);
    }
    for s in [Strength::Strong, Strength::Medium, Strength::Weak] {
        variety(&parties, s);
    }
    let fates = parties.iter().flat_map(|p| &p.game.world.rivalry.fates);
    let taken: Vec<_> = fates.filter_map(|f| f.by.map(|by| (by, f.day))).collect();
    let first = taken.iter().map(|x| years(x.1)).fold(f64::NAN, f64::min);
    let alive: usize = parties.iter().map(|p| p.game.world.bots.len()).sum();
    println!(
        "поглощений {} за {seeds} партий, первое на {first:.1} году; ботов осталось в среднем {:.1}",
        taken.len(),
        alive as f64 / f64::from(seeds)
    );
    for (i, name) in ["между ботами", "против игрока", "игроком"]
        .iter()
        .enumerate()
    {
        let sum = |end: usize| parties.iter().map(|p| p.bids[i][end]).sum::<u32>();
        println!("скупок {name}: {}, отбито {}", sum(0), sum(1));
    }
    if hero.is_none() {
        return;
    }
    let mut wins = Vec::new();
    for p in &parties {
        let w = &p.game.world;
        let won = p.player.iter().find(|x| x.1 == "Victory");
        wins.extend(won.map(|x| years(x.0)));
        let events: Vec<_> = p
            .player
            .iter()
            .map(|(day, what)| format!("{what} {:.1}", years(*day)))
            .collect();
        println!(
            "игрок, зерно {}: {}; капитал {:.0} млн, поглотил {}, ботов {}",
            p.seed,
            events.join(", "),
            w.net_worth(p.game.player) / 1e6,
            w.rivalry.absorbed_by(p.game.player).count(),
            w.bots.len()
        );
    }
    let hit = |what: &str| {
        let hit = |p: &&Party| p.player.iter().any(|x| x.1.starts_with(what));
        parties.iter().filter(hit).count()
    };
    println!(
        "ИГРОК: побед {} из {seeds}, медиана {:.1} г (от {:.1} до {:.1}); поглощали в {} партиях, разорялся в {}",
        wins.len(),
        median(wins.clone()),
        wins.iter().copied().fold(f64::NAN, f64::min),
        wins.iter().copied().fold(f64::NAN, f64::max),
        hit("Absorbed"),
        hit("Ruined"),
    );
}
