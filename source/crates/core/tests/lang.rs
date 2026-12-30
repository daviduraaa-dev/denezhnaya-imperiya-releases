//! Язык игрока не влияет на расчёты и сохранение. Файл отдельный: язык у процесса один.

use bevy_tasks::TaskPoolBuilder;
use di_core::setup::Setup;
use di_core::{Country, Game};
use di_lang::{Lang, load, select};

#[test]
fn language_does_not_change_the_economy() {
    load(
        Lang::Es,
        "msgid \"Пшеница\"\nmsgstr \"Zzz\"\n\nmsgid \"Моя компания\"\nmsgstr \"Aaa\"\n",
    );
    let mut reference = None;
    let mut shown = Vec::new();
    for (lang, threads) in [
        (Lang::Ru, 1),
        (Lang::Es, 16),
        (Lang::Long, 1),
        (Lang::En, 16),
    ] {
        select(lang);
        let pool = TaskPoolBuilder::new().num_threads(threads).build();
        let country = Country::new(&pool);
        let mut game = Game::with_setup(&country, 11, &Setup::default());
        for _ in 0..90 {
            game.run_day(&country, &pool);
        }
        let data = postcard::to_allocvec(&(&game.world, &country.cities[0].name)).unwrap();
        assert!(
            &data == reference.get_or_insert_with(|| data.clone()),
            "{lang:?}"
        );
        let news = game.world.news.region.last().unwrap();
        shown.push(news.text.to_string());
    }
    // те же новости, а слова — на языке игрока
    assert_ne!(shown[0], shown[2]);
}
