//! Партии для прогонов `--demo-bid`, `--demo-victory` и `--demo-ruin`: бот скупает компанию игрока,
//! игрок вот-вот поглотит последнего соперника, игрок и бот на грани разорения.
//! `cargo run -p di_core --example rivals_save -- папка` записывает их в `папка/bid`, `папка/victory`
//! и `папка/ruin` как партию 1.

use std::path::Path;

use bevy_tasks::TaskPoolBuilder;
use di_core::finance::SHARES;
use di_core::rivalry::Fate;
use di_core::save::{Slot, Store};
use di_core::setup::{Events, Frequency, Setup};
use di_core::{CompanyId, CompanyStage, Country, Game};

fn game(country: &Country) -> Game {
    let never = Frequency::Never;
    let setup = Setup {
        events: Events {
            good: never,
            bad: never,
        },
        ..Setup::default()
    };
    let mut game = Game::with_setup(country, 11, &setup);
    game.world.cities.day = 1200;
    game.world.companies[0].day = 1200;
    public(&mut game, CompanyId(0), 6e7);
    game
}

fn public(game: &mut Game, id: CompanyId, cash: f64) {
    let company = &mut game.world.companies[id.index()];
    company.cash = cash;
    company.stage = CompanyStage::Limited;
    game.world.upgrade_stage(id).unwrap();
}

/// Продать пакет `share` компании `of`.
fn block(game: &mut Game, of: CompanyId, to: CompanyId, share: f64) {
    let world = &mut game.world;
    let amount = world.fair_price(of) * f64::from(SHARES) * share;
    world.offer_investment(to, of, amount, share).unwrap();
    let offer = world.companies[to.index()].portfolio.offers[0].id;
    world.respond_investment(of, offer, true).unwrap();
}

fn main() {
    let folder = std::env::args().nth(1).expect("укажите папку");
    let pool = TaskPoolBuilder::new().build();
    let country = Country::new(&pool);
    let me = CompanyId(0);
    let save = |name: &str, game: &Game| {
        let store = Store::new(Path::new(&folder).join(name));
        assert!(store.slots().unwrap().is_empty(), "в папке уже есть партии");
        store.save(Slot::FIRST, game, &country).unwrap();
    };

    let mut bid = game(&country);
    let raider = bid.world.bots[0].company;
    public(&mut bid, raider, 3e8);
    block(&mut bid, me, raider, 0.26);
    let small = bid.world.bots[1].company;
    public(&mut bid, small, 1.2e7);
    block(&mut bid, small, me, 0.3);
    let price = bid.world.least_bid(me);
    bid.world.open_bid(raider, me, price).unwrap();
    save("bid", &bid);

    let mut victory = game(&country);
    let last = victory.world.bots[3].company;
    public(&mut victory, last, 2.4e7);
    block(&mut victory, last, me, 0.3);
    let price = victory.world.least_bid(last);
    victory.world.open_bid(me, last, price).unwrap();
    victory.world.rivalry.bids[0].ends = 1202;
    for bot in std::mem::take(&mut victory.world.bots) {
        if bot.company == last {
            victory.world.bots.push(bot);
        } else {
            victory.world.rivalry.fates.push(Fate {
                company: bot.company,
                day: 700,
                by: None,
                buildings: 0,
            });
        }
    }
    save("victory", &victory);

    let mut ruin = game(&country);
    for id in [me, ruin.world.bots[1].company] {
        let company = &mut ruin.world.companies[id.index()];
        company.day = 1198;
        company.cash = -4e6;
        company.credit.rating = -5.0;
    }
    save("ruin", &ruin);
    println!("партии записаны в {folder}");
}
