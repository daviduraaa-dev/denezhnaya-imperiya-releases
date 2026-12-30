//! Партия для прогона `--demo-prospect`: персонаж стоит в поле у скрытой залежи, рядом есть открытая; академии
//! ещё нет, время на паузе. `cargo run -p di_core --example prospect_save -- папка` записывает её
//! в пустую папку как партию 1.

use std::time::Duration;

use bevy_tasks::TaskPoolBuilder;
use di_core::clock::Speed;
use di_core::save::{Slot, Store};
use di_core::{CityId, Command, Country, DepositId, Game, PlotId, Stat};

fn main() {
    let folder = std::env::args().nth(1).expect("укажите папку");
    let store = Store::new(&folder);
    assert!(
        store.slots().unwrap().is_empty(),
        "в папке уже есть партии: {folder}"
    );
    let country = Country::new(&TaskPoolBuilder::new().build());
    let mut game = Game::new(&country, 11);
    game.speed = Speed::Paused;
    let company = &mut game.world.companies[0];
    company.cash = 12_000_000.0;
    company.stats.set(Stat::Intellect, 20);
    // прогон ищет один раз: подходит залежь, которая найдётся с первой попытки
    let found = (0..country.deposits.len() as u16).map(DepositId).any(|id| {
        let deposit = country.deposit(id);
        let (city, town) = (deposit.city, country.city(deposit.city));
        let Some(plot) = country.deposit_plot(id) else {
            return false;
        };
        let (x, z) = town.plot_center(plot);
        // рядом есть открытая залежь: обе видны на карте сразу
        let near = |&d: &DepositId| {
            let place = country.deposit_plot(d).map(|p| town.plot_center(p));
            let close = place.is_some_and(|(a, b)| (a - x).abs() < 400.0 && (b - z).abs() < 200.0);
            close && !country.deposit(d).hidden
        };
        if !deposit.hidden || !town.deposits.iter().any(near) {
            return false;
        }
        let (x, z) = (x + 25.0, z + 25.0);
        let mut trial = game.clone();
        let mut run = |command| trial.apply(&country, command, Duration::ZERO);
        let academy = |plot| Command::BuildTemplate {
            plot,
            key: "academy_life".into(),
            style: 0,
        };
        let mut plots = (0..country.city(CityId(0)).plot_count()).map(PlotId);
        assert!(plots.any(|plot| run(academy(plot)).is_ok()));
        let there = run(Command::Teleport { city, x, z }).is_ok();
        let lucky = there && run(Command::Prospect).is_ok_and(|t| t.ru().starts_with("Найдено"));
        if lucky {
            game.apply(&country, Command::Teleport { city, x, z }, Duration::ZERO)
                .unwrap();
            println!("{}: {}", town.name, deposit.resource.def().name);
        }
        lucky
    });
    assert!(found);
    store.save(Slot::FIRST, &game, &country).unwrap();
    println!("партия записана в {folder}");
}
