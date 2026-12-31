//! Баланс соперничества: кто из ботов доходит до АО, кто разоряется, кого поглощают и когда может
//! победить игрок. За игрока решает такой же бот.
//! `cargo run --release -p di_core --example rivals [лет] [зёрен] [ботов] [игрок: 0 — нет, 1–3 — слабый, средний, сильный]`.

use bevy_tasks::TaskPoolBuilder;
use di_core::bots::{Bot, CITIES, Strength, Tactic, autoplay};
use di_core::setup::{Lineup, Mode, Setup};
use di_core::{CompanyId, CompanyStage, Country, Game};

struct Life {
    bot: Bot,
    public: Option<u32>,
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let number = |i: usize, or: u32| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(or);
    let (years, seeds, total) = (number(1, 20), number(2, 4), number(3, 12) as u8);
    let hero = match args.get(4).map(String::as_str) {
        Some("1") => Some(Strength::Weak),
        Some("2") => Some(Strength::Medium),
        Some("3") => Some(Strength::Strong),
        _ => None,
    };
    let pool = TaskPoolBuilder::new().num_threads(8).build();
    let country = Country::new(&pool);
    country.prepare(&pool, &CITIES);
    let setup = Setup {
        bots: Lineup::default_for(Mode::Single, total),
        ..Setup::default()
    };
    let mut all = Vec::new();
    for seed in 1..=i64::from(seeds) {
        let mut game = Game::with_setup(&country, seed, &setup);
        let mut lives: Vec<Life> = Vec::new();
        let player = hero.map(|strength| Bot {
            company: game.player,
            strength,
            tactic: Tactic::Aggressive,
            home: CITIES[0],
        });
        let mut line = Vec::new();
        for day in 1..=years * 360 {
            game.run_day(&country, &pool);
            if let Some(player) = &player {
                autoplay(&mut game, &country, player);
                // человек после неудачного начала пробует снова
                let me = &mut game.world.companies[game.player.index()];
                if me.buildings.is_empty() && me.cash < 60e3 {
                    me.cash = 500e3;
                }
            }
            // дальше победы смотреть нечего
            if !game.world.rivalry.winners.is_empty() {
                break;
            }
            let w = &game.world;
            for bot in &w.bots {
                if !lives.iter().any(|l| l.bot.company == bot.company) {
                    lives.push(Life {
                        bot: *bot,
                        public: None,
                    });
                }
            }
            for life in &mut lives {
                let c = &w.companies[life.bot.company.index()];
                if life.public.is_none() && c.stage == CompanyStage::Public {
                    life.public = Some(day);
                }
            }
            if day.is_multiple_of(5 * 360) {
                let top = w
                    .bots
                    .iter()
                    .map(|b| w.net_worth(b.company))
                    .fold(0.0, f64::max);
                let public = w
                    .bots
                    .iter()
                    .filter(|b| w.companies[b.company.index()].stage == CompanyStage::Public)
                    .count();
                line.push(format!(
                    "{}г: ботов {} (АО {public}), лучший {:.0}м, игрок {:.0}м/{}зд",
                    day / 360,
                    w.bots.len(),
                    top / 1e6,
                    w.net_worth(game.player) / 1e6,
                    w.companies[game.player.index()].buildings.len()
                ));
            }
        }
        let w = &game.world;
        println!(
            "зерно {seed} ({:.1} г): {}",
            f64::from(w.cities.day) / 360.0,
            line.join(" | ")
        );
        for f in &w.rivalry.fates {
            let bot = lives
                .iter()
                .find(|l| l.bot.company == f.company)
                .map(|l| l.bot);
            let Some(bot) = bot else { continue };
            let how = match f.by {
                None => "разорилась".to_owned(),
                Some(by) if by == game.player => "поглощена ИГРОКОМ".to_owned(),
                Some(by) => format!("поглощена {}", w.companies[by.index()].name),
            };
            println!(
                "   {:.1}г {} ({}, {}) — {how}",
                f64::from(f.day) / 360.0,
                w.companies[f.company.index()].name,
                bot.strength.name(),
                bot.tactic.name()
            );
        }
        for b in &w.bots {
            let c = &w.companies[b.company.index()];
            println!(
                "   жива: {} ({}, {}) {} {:.1}м, счёт {:.1}м, зданий {}, долг {:.1}м, рейтинг {:.0}, своих акций {}, прибыль/мес {:.2}м, доли {:?}",
                c.name,
                b.strength.name(),
                b.tactic.name(),
                c.stage.def().name,
                w.net_worth(b.company) / 1e6,
                c.cash / 1e6,
                c.buildings.len(),
                c.debt() / 1e6,
                c.credit.rating,
                c.portfolio.held(di_core::finance::Stock::Public(b.company)),
                c.months
                    .last()
                    .map_or(0.0, |m| (m.turnover.revenue - m.turnover.cost) / 1e6),
                c.portfolio
                    .shares
                    .iter()
                    .filter(
                        |(s, _)| matches!(s, di_core::finance::Stock::Public(c) if *c != b.company)
                    )
                    .map(|(_, n)| n / 1000)
                    .collect::<Vec<_>>(),
            );
        }
        if let Some(day) = w.rivalry.recaps.iter().find(|r| r.company == game.player) {
            println!(
                "   итог игрока: {:?} на {:.1} году",
                day.ending,
                f64::from(day.day) / 360.0
            );
        }
        println!(
            "   корпорации: {}, победители: {:?}",
            w.rivalry.grown.len(),
            w.rivalry.winners
        );
        let fates: Vec<(CompanyId, Option<CompanyId>)> =
            w.rivalry.fates.iter().map(|f| (f.company, f.by)).collect();
        all.extend(lives.into_iter().map(|l| {
            let fate = fates.iter().find(|f| f.0 == l.bot.company).map(|f| f.1);
            (l.bot.strength, l.public, fate)
        }));
    }
    for s in [Strength::Strong, Strength::Medium, Strength::Weak] {
        let mine: Vec<_> = all.iter().filter(|x| x.0 == s).collect();
        let mut public: Vec<_> = mine.iter().filter_map(|x| x.1).collect();
        public.sort_unstable();
        let median = public
            .get(public.len() / 2)
            .map_or(0.0, |&d| f64::from(d) / 360.0);
        println!(
            "{}: всего {}, дошли до АО {} (в среднем за {median:.1} г), разорились {}, поглощены {}",
            s.name(),
            mine.len(),
            public.len(),
            mine.iter().filter(|x| x.2 == Some(None)).count(),
            mine.iter().filter(|x| matches!(x.2, Some(Some(_)))).count(),
        );
    }
}
