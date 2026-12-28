//! Партия для прогона `--demo-managers`: магазины и фабрика, которым есть чем занять каждого менеджера,
//! и мелкий ивент без ответа. `cargo run -p di_core --example managers_save -- папка`
//! записывает её в пустую папку как партию 1.

use std::time::Duration;

use bevy_tasks::TaskPoolBuilder;
use di_core::affairs::Open;
use di_core::save::{Slot, Store};
use di_core::setup::{Events, Frequency, Setup};
use di_core::{CityId, Command, Country, Game, PlotId};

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
    game.world.companies[0].cash = 12_000_000.0;
    let mut plots = (0..country.city(CityId(0)).plot_count()).map(PlotId);
    for key in ["bakery", "grocery", "clothes"] {
        let built = plots.any(|plot| {
            let command = Command::BuildTemplate {
                plot,
                key: key.into(),
                style: 0,
            };
            game.apply(&country, command, Duration::ZERO).is_ok()
        });
        assert!(built, "{key}");
    }
    let small = |o: &Open| !o.event.def().major();
    while !game.company().affairs.open.iter().any(small) {
        game.run_day(&country, &pool);
    }
    // дальше новых ивентов нет: прогон знает, что увидит. Один мелкий ждёт управляющего делами
    game.world.companies[0].affairs.open.retain(small);
    let never = Frequency::Never;
    game.world.setup.events = Events {
        good: never,
        bad: never,
    };
    let day = game.world.cities.day;
    store.save(Slot::FIRST, &game, &country).unwrap();
    println!("день {day}, партия записана в {folder}");
}
