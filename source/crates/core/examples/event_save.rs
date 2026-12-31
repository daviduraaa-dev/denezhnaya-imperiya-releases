//! Партия для прогона `--demo-events`: акционерное общество, которое ждёт ответа на два ивента,
//! и действующие меры в городе и стране. `cargo run -p di_core --example event_save -- папка`
//! записывает её в пустую папку как партию 1.

use std::time::Duration;

use bevy_tasks::TaskPoolBuilder;
use di_core::affairs::{Campaign, CampaignKind, Sector};
use di_core::save::{Slot, Store};
use di_core::setup::{Events, Frequency, Setup};
use di_core::{CityId, Command, CompanyStage, Country, Game, PlotId};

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
    // «Моя компания» — вкладка новостей: прогон не должен спутать её с кнопкой наверху
    let name = Command::Rename("Пекарь".into());
    game.apply(&country, name, Duration::ZERO).unwrap();
    let mut plots = (0..country.city(CityId(0)).plot_count()).map(PlotId);
    for key in ["bakery", "grocery", "pharma_plant"] {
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
    game.world.companies[0].stage = CompanyStage::Public;
    game.world.companies[0].affairs.reputation = 74.0;
    while game.company().affairs.open.len() < 2 {
        game.run_day(&country, &pool);
    }
    // дальше новых ивентов нет: прогон знает, что увидит
    let never = Frequency::Never;
    game.world.setup.events = Events {
        good: never,
        bad: never,
    };
    let day = game.world.cities.day;
    game.world.cities.campaigns = [
        (CampaignKind::CityChecks, Some(CityId(0)), None, 21),
        (CampaignKind::Payments, None, None, 30),
        (CampaignKind::Fair, Some(CityId(4)), Some(Sector::Food), 9),
    ]
    .map(|(kind, city, sector, days)| Campaign {
        kind,
        city,
        sector,
        until: day + days,
    })
    .into();
    store.save(Slot::FIRST, &game, &country).unwrap();
    for open in &game.company().affairs.open {
        println!("{}: день {}, {}", open.id, open.day, open.event.def().name);
    }
    println!("день {day}, партия записана в {folder}");
}
