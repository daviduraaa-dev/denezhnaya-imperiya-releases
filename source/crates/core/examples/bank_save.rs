//! Партия для прогона `--demo-accounts`: ООО с магазинами и своим банком в столице и кредитом с
//! просрочкой. `cargo run -p di_core --example bank_save -- папка` записывает её в пустую папку как партию 1.

use std::time::Duration;

use bevy_tasks::TaskPoolBuilder;
use di_core::command::Finance;
use di_core::finance::{Bank, National};
use di_core::save::{Slot, Store};
use di_core::setup::{Events, Frequency, Setup};
use di_core::{
    Building, BuildingId, CityId, Command, CompanyStage, Country, Game, PlotId, UnitKind, UnitRef,
};

fn main() {
    let folder = std::env::args().nth(1).expect("укажите папку");
    let store = Store::new(&folder);
    assert!(
        store.slots().unwrap().is_empty(),
        "в папке уже есть партии: {folder}"
    );
    let pool = TaskPoolBuilder::new().build();
    let country = Country::new(&pool);
    let mut game = Game::with_setup(&country, 11, &Setup::default());
    // ивенты закрыли бы окно посреди прогона
    let never = Frequency::Never;
    game.world.setup.events = Events {
        good: never,
        bad: never,
    };
    game.world.companies[0].cash = 12_000_000.0;
    game.world.companies[0].stage = CompanyStage::Limited;
    let mut plots = (0..country.city(CityId(0)).plot_count()).map(PlotId);
    let mut build = |game: &mut Game, command: fn(PlotId) -> Command| -> BuildingId {
        let built = plots.any(|p| game.apply(&country, command(p), Duration::ZERO).is_ok());
        assert!(built);
        game.company().buildings.last().unwrap().id
    };
    for _ in 0..2 {
        build(&mut game, |plot| Command::BuildTemplate {
            plot,
            key: "grocery".into(),
            style: 0,
        });
    }
    let bank = build(&mut game, |plot| Command::Build {
        plot,
        kind: Building::Bank,
        style: 0,
    });
    let act = |game: &mut Game, command| {
        game.apply(&country, command, Duration::ZERO).unwrap();
    };
    let desks = [
        UnitKind::BankDeposits,
        UnitKind::BankLending,
        UnitKind::BankMortgage,
    ];
    for (slot, kind) in (0..).zip(desks) {
        let at = UnitRef {
            building: bank,
            slot,
        };
        let empty = game.company().unit(at).is_none();
        if !empty {
            act(&mut game, Command::RemoveUnit(at));
        }
        act(&mut game, Command::SetUnit(at, kind));
    }
    act(&mut game, Command::Finance(Finance::Vault(bank, 2e6)));
    let trade = Bank::National(National::Savings);
    act(&mut game, Command::Finance(Finance::Borrow(trade, 5e5, 24)));
    for _ in 0..40 {
        game.run_day(&country, &pool);
    }
    let loan = &mut game.world.companies[0].credit.loans[0];
    loan.missed = 1;
    loan.fee = loan.pay * 0.02;
    store.save(Slot::FIRST, &game, &country).unwrap();
    println!("день {}, партия записана в {folder}", game.world.cities.day);
}
