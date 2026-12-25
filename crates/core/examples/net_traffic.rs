//! Трафик игры по сети, только на 127.0.0.1.
//! Без аргументов: партия с ботами, `ДНЕЙ` прожито заранее, затем три друга минуту на ×1.
//! С адресом и кодом: друзья без окна входят в запущенную игру (`--net-host`) — замер кадров.
//! `cargo run --release -p di_core --example net_traffic -- [адрес код секунд друзей]`
use bevy_tasks::{ComputeTaskPool, TaskPoolBuilder};
use di_core::{
    CityId, Country, Game,
    country::SEED,
    net::{Client, Doing, Host, Place, new_token},
    save::{Slot, Store},
    setup::{Mode, Setup},
    simulation::{Event, Simulation},
};
use std::{
    net::Ipv4Addr,
    sync::Arc,
    thread::sleep,
    time::{Duration, Instant},
};

/// Друзья ходят по городу `time` и ничего не строят; возвращает байт в секунду на каждого.
fn play(address: &str, code: &str, country: &Arc<Country>, time: Duration, friends: usize) {
    let join = |i| {
        let name = format!("Друг {i}");
        Client::connect(address, &name, new_token(), code, country.clone()).unwrap()
    };
    let all: Vec<_> = (0..friends).map(join).collect();
    let until = Instant::now() + Duration::from_secs(30);
    while all.iter().any(|c| c.snapshot().is_none()) {
        for client in &all {
            if let Some(Event::Closed(e)) = client.event() {
                panic!("{e}");
            }
        }
        assert!(Instant::now() < until, "хозяин не ответил");
        sleep(Duration::from_millis(20));
    }
    let first: Vec<_> = all.iter().map(Client::received).collect();
    let day = |c: &Client| c.snapshot().unwrap().game.world.cities.day;
    let (start, from) = (Instant::now(), day(&all[0]));
    while start.elapsed() < time {
        let t = start.elapsed().as_secs_f32();
        for (i, client) in all.iter().enumerate() {
            client.place(Place {
                city: CityId(0),
                at: [t.sin() * 20.0, 1.0, i as f32 * 4.0],
                yaw: 0.0,
                doing: Doing::Walk,
            });
        }
        sleep(Duration::from_millis(100));
    }
    let days = day(&all[0]) - from;
    for (client, first) in all.iter().zip(first) {
        let bytes = client.received() - first;
        println!(
            "вход {} КБ; затем {:.1} КБ/с, {:.0} КБ за день ({days} дней)",
            first / 1024,
            bytes as f64 / 1024.0 / time.as_secs_f64(),
            bytes as f64 / 1024.0 / f64::from(days.max(1)),
        );
    }
}

fn main() {
    let pool = ComputeTaskPool::get_or_init(|| TaskPoolBuilder::new().build());
    let country = Arc::new(Country::new(pool));
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [address, code, seconds, friends] = &args[..] {
        let time = Duration::from_secs(seconds.parse().unwrap());
        return play(address, code, &country, time, friends.parse().unwrap());
    }
    for days in [3, 400] {
        let dir = std::env::temp_dir().join(format!("di-traffic-{}", std::process::id()));
        let setup = Setup::default_for(Mode::Network);
        let mut game = Game::with_setup(&country, SEED, &setup);
        for _ in 0..days {
            game.run_day(&country, pool);
        }
        Store::new(&dir).save(Slot::FIRST, &game, &country).unwrap();
        let simulation =
            Simulation::start(country.clone(), Store::new(&dir), Slot::FIRST, None).unwrap();
        while simulation.snapshot().is_none() {
            sleep(Duration::from_millis(5));
        }
        let host = Host::open(&simulation, "Хозяин", Ipv4Addr::LOCALHOST.into()).unwrap();
        println!("прожито дней: {days}");
        let address = format!("127.0.0.1:{}", host.port());
        play(&address, host.code(), &country, Duration::from_secs(60), 3);
        drop((host, simulation));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
