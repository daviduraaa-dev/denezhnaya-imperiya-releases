//! Банки, из которых выбирает компания: условия в списке — те же, что в договоре.

use std::time::Duration;

use di_core::command::Finance;
use di_core::finance::{
    AccountId, Bank, DEPOSIT_TERMS, LOAN_TERMS, MORTGAGE_TERMS, National, Terms, building_value,
};
use di_core::{Building, BuildingId, CityId, Command, CompanyStage, Game, World};

use crate::{A, B, COUNTRY, building, live, private_bank, world};

/// Заёмщик с магазином в столице и банк другой компании.
fn market() -> World {
    let mut world = world(2);
    world.companies[0].buildings = vec![building(1, Building::Store, vec![])];
    world.companies[1].buildings = vec![private_bank::bank(2, 0.06, 0.15)];
    world.companies[1]
        .set_bank_share(BuildingId(2), 0.5)
        .unwrap();
    live(&mut world, 1);
    world
}

fn terms(world: &World, bank: Bank) -> Terms {
    world.bank_terms(&COUNTRY, A, bank).unwrap()
}

/// Всё, что банк обещает в списке, он выдаёт на тех же условиях, и ни в чём не отказывает.
#[test]
fn every_offer_is_kept() {
    let world = market();
    let banks = world.banks(&COUNTRY, A);
    // госбанк, банки страны, 50 крупных городов и банк второй компании
    assert_eq!(banks.len(), 1 + National::COUNT + 50 + 1);
    for (rating, reputation) in [(5.0, 100.0), (45.0, 20.0), (100.0, 100.0)] {
        let mut world = world.clone();
        world.companies[0].credit.rating = rating;
        world.companies[0].affairs.reputation = reputation;
        for bank in banks.iter().map(|t| t.bank) {
            let offer = terms(&world, bank);
            for (rate, months) in offer.deposits.iter().zip(DEPOSIT_TERMS) {
                let mut world = world.clone();
                let reply = world.open_deposit(&COUNTRY, A, bank, 10_000.0, months);
                let promised = rate.filter(|_| offer.no_deposit.is_none());
                let given = world.companies[0].credit.deposits.first();
                assert_eq!(given.map(|d| d.rate), promised, "{} {reply:?}", offer.name);
                assert_eq!(
                    given.map(|d| Bank::of(d.bank.as_ref())),
                    promised.map(|_| bank)
                );
            }
            for months in LOAN_TERMS {
                let mut world = world.clone();
                let over = world.take_loan(&COUNTRY, A, bank, offer.limit + 1.0, months);
                assert!(over.is_err(), "{}: сверх предела", offer.name);
                let reply = world.take_loan(&COUNTRY, A, bank, offer.limit, months);
                let promised = offer
                    .loan
                    .filter(|_| offer.no_loan.is_none() && offer.limit >= 1000.0);
                let given = world.companies[0].credit.loans.first();
                assert_eq!(given.map(|l| l.rate), promised, "{} {reply:?}", offer.name);
            }
            for months in MORTGAGE_TERMS {
                let mut world = world.clone();
                let shop = &world.companies[0].buildings[0];
                let most = (building_value(shop) * offer.mortgage_share).floor();
                let id = shop.id;
                let over = world.take_mortgage(&COUNTRY, A, bank, most + 1.0, months, id);
                assert!(over.is_err());
                let reply = world.take_mortgage(&COUNTRY, A, bank, most, months, id);
                let promised = offer.mortgage.filter(|_| offer.no_loan.is_none());
                let given = world.companies[0].credit.loans.first();
                assert_eq!(given.map(|l| l.rate), promised, "{} {reply:?}", offer.name);
            }
        }
    }
}

/// Взять в долг и положить на вклад невыгодно ни в одной паре банков без хранилища.
#[test]
fn borrowing_never_pays_for_itself() {
    let mut world = market();
    // свой магазин в каждом городе: доступны все городские банки
    let shops = COUNTRY.cities.iter().enumerate().map(|(i, city)| {
        let mut shop = building(1, Building::Store, vec![]);
        (shop.id, shop.plot) = (BuildingId(i as u32), city.first_plot);
        shop
    });
    world.companies[0].buildings = shops.collect();
    for key in [0.03, 0.05, 0.075, 0.12, 0.2] {
        for stage in [
            CompanyStage::Sole,
            CompanyStage::Limited,
            CompanyStage::Public,
        ] {
            let company = &mut world.companies[0];
            (company.credit.key, company.credit.rating, company.stage) = (key, 100.0, stage);
            let banks = world.banks(&COUNTRY, A);
            let own = |t: &&Terms| !matches!(t.bank, Bank::Company(_));
            let deposits = banks.iter().filter(own).flat_map(|t| t.deposits).flatten();
            let best = deposits.fold(0.0, f64::max);
            let loans = banks.iter().filter(own).flat_map(|t| [t.loan, t.mortgage]);
            let cheap = loans.flatten().fold(f64::MAX, f64::min);
            // проценты по вкладу капают каждый день, по кредиту — раз в месяц
            let (earned, paid) = (
                (1.0 + best / 360.0).powi(360),
                (1.0 + cheap / 12.0).powi(12),
            );
            assert!(earned < paid, "ставка {key}: вклад {best}, кредит {cheap}");
        }
    }
}

#[test]
fn a_city_bank_serves_only_its_city() {
    let mut world = market();
    assert_eq!(terms(&world, Bank::City(CityId(0))).no_loan, None);
    let away = Bank::City(CityId(1));
    let refused = terms(&world, away).no_deposit.unwrap();
    assert!(refused.ru().contains(&COUNTRY.city(CityId(1)).name.ru()));
    assert_eq!(
        world.open_deposit(&COUNTRY, A, away, 5000.0, 0),
        Err(refused)
    );
    // в небольших городах своих банков нет
    assert!(
        world
            .bank_terms(&COUNTRY, A, Bank::City(CityId(2)))
            .is_err()
    );
    assert!(
        world
            .bank_terms(&COUNTRY, A, Bank::City(CityId(999)))
            .is_err()
    );
    // условия города не меняются от вызова к вызову, но у другой партии свои
    let mut other = world.clone();
    other.seed += 1;
    let here = Bank::City(CityId(0));
    assert_eq!(terms(&world, here), terms(&world, here));
    assert_ne!(terms(&world, here), terms(&other, here));
}

/// Договоры живут по общему графику: срочный вклад возвращается, кредит гасится, рейтинг общий.
#[test]
fn contracts_follow_the_common_schedule() {
    let mut world = market();
    let saver = Bank::National(National::Saver);
    world
        .open_deposit(&COUNTRY, A, saver, 100_000.0, 3)
        .unwrap();
    world.open_deposit(&COUNTRY, A, saver, 50_000.0, 0).unwrap();
    let home = Bank::City(CityId(0));
    world.take_loan(&COUNTRY, A, home, 60_000.0, 12).unwrap();
    let credit = &world.companies[0].credit;
    let (term, rating) = (credit.deposits[0].id, credit.rating);
    assert!(
        credit
            .log
            .iter()
            .any(|(_, t)| t.ru().contains("«Вкладчик»"))
    );
    // досрочно срочный вклад — без процентов, как в госбанке
    let mut early = world.clone();
    live(&mut early, 10);
    let text = early.withdraw(A, term).unwrap();
    assert_eq!(text, "Вклад закрыт: $100 000 (досрочно, без процентов)");
    live(&mut world, 90);
    let credit = &world.companies[0].credit;
    assert_eq!(credit.deposits.len(), 1);
    assert!(credit.deposits[0].amount > 50_000.0);
    live(&mut world, 280);
    let credit = &world.companies[0].credit;
    assert!(credit.loans.is_empty() && credit.rating > rating);
}

/// Банк другой компании снесли: условий больше нет, вклад возвращает страхование.
#[test]
fn a_closed_bank_is_gone_but_the_deposit_is_not() {
    let mut world = market();
    let bank = Bank::Company(AccountId {
        owner: B,
        building: BuildingId(2),
    });
    assert!(
        world.bank_terms(&COUNTRY, B, bank).is_err(),
        "свой банк не выбирают"
    );
    let refused = world.open_deposit(&COUNTRY, A, bank, 20_000.0, 3);
    assert!(refused.unwrap_err().ru().contains("до востребования"));
    world.open_deposit(&COUNTRY, A, bank, 20_000.0, 0).unwrap();
    world.companies[1].drop_building(&COUNTRY, BuildingId(2));
    assert!(world.bank_terms(&COUNTRY, A, bank).is_err());
    assert!(world.banks(&COUNTRY, A).iter().all(|t| t.bank != bank));
    let id = world.companies[0].credit.deposits[0].id;
    assert!(world.withdraw(A, id).unwrap().ru().contains("страхование"));
}

/// Договоры с банками без хранилища записываются в прежнем виде партии.
#[test]
fn contracts_and_prices_survive_the_save() {
    let mut game = Game::new(&COUNTRY, 7);
    let national = Bank::National(National::Express);
    let deal = |f| Command::Finance(f);
    let now = Duration::ZERO;
    let deposit = Finance::Deposit(Bank::National(National::Savings), 30_000.0, 12);
    game.apply(&COUNTRY, deal(deposit), now).unwrap();
    game.apply(&COUNTRY, deal(Finance::Borrow(national, 20_000.0, 12)), now)
        .unwrap();
    let pool = crate::pool(2);
    for _ in 0..40 {
        game.run_day(&COUNTRY, &pool);
    }
    let dir = std::env::temp_dir().join(format!("di-banks-{}", std::process::id()));
    let store = di_core::save::Store::new(&dir);
    let slot = di_core::save::Slot::FIRST;
    store.save(slot, &game, &COUNTRY).unwrap();
    let load = || store.load(slot, &COUNTRY).unwrap().unwrap().game;
    let loaded = load();
    assert!(loaded == game);
    let credit = &loaded.company().credit;
    assert_eq!(Bank::of(credit.loans[0].bank.as_ref()), national);
    let listing = loaded.world.exchange.listings.values().next().unwrap();
    assert_eq!(listing.days.len(), 40);
    assert_eq!(listing.days.back(), Some(&listing.price));

    // прошлая копия партии со сводками следующей: лишние дни цен отброшены
    let before = game.world.cities.day;
    game.run_day(&COUNTRY, &pool);
    store.save(slot, &game, &COUNTRY).unwrap();
    std::fs::remove_file(store.path(slot)).unwrap();
    let old = load();
    assert_eq!(old.world.cities.day, before);
    let prices = |g: &Game| {
        let list = g.world.exchange.listings.values();
        list.map(|l| l.days.clone()).collect::<Vec<_>>()
    };
    assert!(prices(&old) == prices(&loaded));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_limit_is_shared_by_all_banks() {
    let mut world = market();
    let state = terms(&world, Bank::State).limit;
    let big = terms(&world, Bank::National(National::Industry)).limit;
    assert!((big - state * 1.5).abs() < 2.0);
    world.companies[0].credit.rating = 60.0;
    let whole = terms(&world, Bank::State).limit;
    let trade = Bank::National(National::Trade);
    world
        .take_loan(&COUNTRY, A, trade, whole / 2.0, 12)
        .unwrap();
    assert!((terms(&world, Bank::State).limit - whole / 2.0).abs() < 2.0);
}
