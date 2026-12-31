//! Партия для прогона `--demo-spirit`: на хлебозаводе вот-вот забастовка, в магазине дух низкий.
//! `cargo run -p di_core --example spirit_save -- папка` записывает её в пустую папку как партию 1.

use std::time::Duration;

use bevy_tasks::TaskPoolBuilder;
use di_core::affairs::THREAT;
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
    let mut setup = Setup::default();
    // случайных ивентов нет: прогон знает, что увидит
    let never = Frequency::Never;
    setup.events = Events {
        good: never,
        bad: never,
    };
    let mut game = Game::with_setup(&country, 11, &setup);
    game.world.companies[0].cash = 12_000_000.0;
    // «Моя компания» — вкладка новостей: прогон не должен спутать её с кнопкой наверху
    let name = Command::Rename("Пекарь".into());
    game.apply(&country, name, Duration::ZERO).unwrap();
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
    for _ in 0..200 {
        for (b, spirit) in game.world.companies[0]
            .buildings
            .iter_mut()
            .zip([14.0, 33.0])
        {
            b.spirit.value = spirit;
        }
        game.run_day(&country, &pool);
        if !game.company().affairs.open.is_empty() {
            break;
        }
    }
    assert_eq!(game.company().affairs.open[0].event, THREAT);
    store.save(Slot::FIRST, &game, &country).unwrap();
    println!("день {}, партия записана в {folder}", game.world.cities.day);
}
