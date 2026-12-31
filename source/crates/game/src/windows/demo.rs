//! `--demo-windows`: проверка окон «Города» и «Банк» (раздел «Биржа») и тарифов без человека. Прогон водит
//! указатель и нажимает кнопки мыши и клавиши событиями окна, как игрок, и после каждого шага
//! сверяет состояние партии. Снимки — в `--shots папка`, итог — в `--out файл`.
//! `--demo-bank` — банки, вклады, кредиты и график акций. `--demo-reports` — то же для окна «Сводки», `--demo-events` — для ивентов и новостей: ему нужна
//! партия из `cargo run -p di_core --example event_save -- папка` и `--saves папка`.
//! `--demo-accounts` — вклады, кредиты и свой банк, партия из примера `bank_save`.
//! `--demo-business` — окно «Бизнес»: цепочка «пшеница → мука → хлеб → магазин» руками и жилой дом.
//! `--demo-managers` — окно «Менеджеры», партия из примера `managers_save`.
//! `--demo-spirit` — рабочий дух, партия из примера `spirit_save`.
//! `--demo-bid`, `--demo-victory`, `--demo-ruin` — скупка вашей компании, победа и разорение, партии
//! из примера `rivals_save`.
//! `--demo-film` — игра для ролика (`film.rs`), партия из примера `event_save`.
//! `--demo-prospect` — разведка и слой «Недра», партия из примера `prospect_save`.
//! Партия пишется во временную папку, если не задан `--saves`.

use bevy::{
    input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
        mouse::{MouseButtonInput, MouseScrollUnit, MouseWheel},
    },
    prelude::*,
    ui::UiGlobalTransform,
    window::{CursorMoved, PrimaryWindow, WindowEvent},
};
use di_core::affairs::By;
use di_core::{
    Building, CityId, Command, Game, Product, UnitKind,
    clock::Speed,
    finance::{Npc, Stock},
    managers::{Limit, Role, What},
    rules,
    spirit::Deed,
};

use super::city_of_character;
use crate::city::{
    GameCountry,
    simulation::{Current, Session},
    stream::{ActiveCity, CityStage},
};
use crate::film;
use crate::lines::FieldBox;
use crate::map::{
    MapView,
    demo::{free_plot, report, shot},
};
use crate::widgets::Pressable;

pub struct DemoPlugin;

impl Plugin for DemoPlugin {
    fn build(&self, app: &mut App) {
        if std::env::args().any(|a| a == "--demo-windows") {
            app.insert_resource(Script(SCRIPT));
        } else if std::env::args().any(|a| a == "--demo-business") {
            app.insert_resource(Script(BUSINESS));
        } else if std::env::args().any(|a| a == "--demo-bank") {
            app.insert_resource(Script(BANK));
        } else if std::env::args().any(|a| a == "--demo-accounts") {
            app.insert_resource(Script(ACCOUNTS));
        } else if std::env::args().any(|a| a == "--demo-reports") {
            app.insert_resource(Script(REPORTS));
        } else if std::env::args().any(|a| a == "--demo-prospect") {
            app.insert_resource(Script(PROSPECT));
        } else if std::env::args().any(|a| a == "--demo-events") {
            app.insert_resource(Script(EVENTS));
        } else if std::env::args().any(|a| a == "--demo-managers") {
            app.insert_resource(Script(MANAGERS));
        } else if std::env::args().any(|a| a == "--demo-spirit") {
            app.insert_resource(Script(SPIRIT));
        } else if std::env::args().any(|a| a == "--demo-bid") {
            app.insert_resource(Script(BID));
        } else if std::env::args().any(|a| a == "--demo-victory") {
            app.insert_resource(Script(VICTORY));
        } else if std::env::args().any(|a| a == "--demo-ruin") {
            app.insert_resource(Script(RUIN));
        } else if std::env::args().any(|a| a == "--demo-film") {
            app.insert_resource(Script(FILM));
        } else {
            return;
        }
        app.add_systems(First, run.run_if(resource_exists::<Session>));
    }
}

#[derive(Resource)]
struct Script(&'static [Step]);

type Check = fn(&Game, &di_core::Country) -> bool;

#[derive(Clone, Copy)]
enum Step {
    /// Нажать видимую кнопку, в надписи которой есть этот текст.
    Click(&'static str),
    /// Нажать верхнюю такую кнопку в правом столбце окна.
    Pick(&'static str),
    /// Щёлкнуть поле ввода с таким номером на экране.
    Field(usize),
    /// Стереть поле и напечатать.
    Type(&'static str),
    Key(KeyCode),
    Shot(&'static str),
    Speed(Speed),
    /// Ждать, пока партия станет такой.
    Until(&'static str, Check),
    /// Ждать, пока на экране появится текст.
    See(&'static str),
    /// Ждать, пока текст пропадёт с экрана.
    Gone(&'static str),
    /// Ждать постройки показанного города.
    City,
    /// Построить транспортную компанию в показанном городе и выбрать её на карте.
    Fleet,
    /// Построить здание по шаблону или пустое в этом городе, где разрешат правила.
    Build(&'static str, CityId),
    /// Навести указатель на середину графика с таким номером.
    Graph(usize),
    /// Повернуть колесо: больше нуля — от себя.
    Wheel(f32),
    /// Ничего не делать столько секунд: зритель читает.
    Wait(f32),
    /// Плавно подвести карту к свободному участку у центра и выбрать его.
    Plot,
}

/// Речной: в нём прогон смотрит карту и строит автопарк.
const RIVER: CityId = CityId(2);
const STEEL: Stock = Stock::Npc(Npc::Steel);

const SCRIPT: &[Step] = {
    use Step::*;
    &[
        City,
        Speed(di_core::clock::Speed::Octuple),
        Click("Города\nG"),
        See("Страница 1 / 17"),
        Shot("1-cities"),
        Field(0),
        Type("ново"),
        See("Новомедведевск"),
        Shot("2-search"),
        Click("Сбросить"),
        Click("Земля"),
        See("Земля ↑"),
        Click("Размер: все"),
        Click("Размер: посёлок"),
        See("Размер: город"),
        Shot("3-sorted"),
        Click("Сбросить"),
        Click("Карта страны"),
        Shot("4-country"),
        Click("+"),
        Click("+"),
        Shot("4-country-near"),
        Wheel(-1.0),
        Click("−"),
        Shot("4-country-far"),
        Click("−"),
        Click("Справочник"),
        Field(0),
        Type("речной"),
        Click("Речной"),
        Shot("5-card"),
        Click("Посмотреть город"),
        Until(
            "просмотр не двигает персонажа",
            |g, c| g.viewing == Some(RIVER) && city_of_character(g, c) == CityId(0),
        ),
        City,
        Shot("6-view"),
        Key(KeyCode::KeyG),
        Click("Переехать сюда"),
        Until(
            "переезд двигает персонажа",
            |g, c| g.viewing.is_none() && city_of_character(g, c) == RIVER,
        ),
        City,
        Shot("7-travel"),
        Until("два месяца торгов", |g, _| {
            g.world.cities.day > 62
        }),
        // дальше дни не нужны: новый ивент закрыл бы окно посреди прогона
        Speed(di_core::clock::Speed::Paused),
        Click("Банк\nB"),
        Click("Биржа"),
        Click("Уральская сталь"),
        See("капитализация"),
        Shot("8-stock"),
        Click("+5%"),
        Field(2),
        Type("60"),
        Click("Купить 100"),
        Until("куплено 100 акций", |g, _| {
            g.company().portfolio.held(STEEL) == 100
        }),
        // дорогая покупка: экономика отказывает, окно объясняет почему
        Click("Радиозавод"),
        Field(1),
        Type("1 000 000"),
        Key(KeyCode::Enter),
        Click("Купить 1 000 000"),
        See("Не вышло"),
        Shot("9-refused"),
        // список бумаг длиннее окна: облигации ниже, указатель — над списком
        Click("Уральская сталь"),
        Wheel(-30.0),
        Click("Купить: 12 мес."),
        Until("куплены ОФЗ", |g, _| {
            g.company().portfolio.ofz.len() == 1
        }),
        Wheel(30.0),
        Click("Портфель"),
        Shot("10-portfolio"),
        Click("Продать по рынку"),
        Until("акции проданы", |g, _| {
            g.company().portfolio.held(STEEL) == 0
        }),
        Click("Компания"),
        Shot("11-company"),
        Key(KeyCode::Escape),
        Fleet,
        See("Автопарк"),
        Shot("12-tariffs"),
        Click("не принимаем"),
        Field(0),
        Type("1,25"),
        Key(KeyCode::Enter),
        Until(
            "тариф за км 1,25, заказы открыты",
            |g, _| rental(g).is_some_and(|r| r.per_km == 1.25 && r.open),
        ),
        Field(1),
        Type("5"),
        Key(KeyCode::Enter),
        See("Не вышло: Тариф — от 0 до 1"),
        Shot("13-tariff-refused"),
        Field(1),
        Type("0,02"),
        Key(KeyCode::Enter),
        Until("тариф за кг 0,02", |g, _| {
            rental(g).is_some_and(|r| r.per_kg == 0.02)
        }),
        Click("Персонаж\nC"),
        Click("Занятие"),
        See("+60 опыта"),
        Shot("15-person"),
        Key(KeyCode::KeyC),
        Gone("Энергия:"),
        Click("Настройки\nи помощь"),
        See("Чувствительность мыши     100 %"),
        Shot("16-settings"),
        Click("Чувствительность"),
        See("Чувствительность мыши     120 %"),
        Click("Тени"),
        See("Тени     Выкл."),
        Shot("17-settings-changed"),
        Click("Тени"),
        Key(KeyCode::Escape),
        Shot("14-tariffs-set"),
    ]
};

const BANK: &[Step] = {
    use Step::*;
    &[
        City,
        Click("Банк\nB"),
        See("Вы работаете с: Государственный банк"),
        Shot("1-banks"),
        Click("По стране"),
        See("Банк (7)"),
        Click("В городе: Столица"),
        See("Банк (1)"),
        Click("Городской банк"),
        See("Нужно ваше здание"),
        Shot("2-city-bank"),
        Click("Все места"),
        Click("Частные"),
        Click("Кредит"),
        Field(0),
        Type("200 000"),
        Key(KeyCode::Enter),
        Click("Только те, кто"),
        Shot("3-filters"),
        Click("Только те, кто"),
        Click("Все банки"),
        Click("По стране"),
        Click("Ипотечный дом"),
        See("Ипотека под здание"),
        Click("Вкладчик"),
        Click("Работать с этим банком"),
        See("Вы работаете с: Вкладчик"),
        Shot("4-chosen"),
        Click("Биржа"),
        Click("Уральская сталь"),
        Speed(di_core::clock::Speed::Octuple),
        Until("полгода торгов", |g, _| {
            g.world.cities.day > 95
        }),
        See("Видно 90 дней"),
        Graph(0),
        See("откр."),
        Shot("5-candles"),
        Click("Бары"),
        Shot("6-bars"),
        Click("Линия"),
        Shot("7-line"),
        Click("Столбцы"),
        Click("+"),
        See("Видно 30 дней"),
        Shot("8-columns"),
        Graph(0),
        Wheel(1.0),
        See("Видно 14 дней"),
        Wheel(-1.0),
        See("Видно 30 дней"),
        Click("−"),
        Click("−"),
        See("Видно 180 дней"),
        Click("Свечи"),
        Shot("9-far"),
    ]
};

/// Вся цепочка собирается кнопками окна: здания построены пустыми.
const BUSINESS: &[Step] = {
    use Step::*;
    const HOME: CityId = CityId(0);
    &[
        City,
        Key(KeyCode::KeyF),
        See("Предприятий пока нет"),
        Shot("1-empty"),
        Build("farm", HOME),
        Build("factory", HOME),
        Build("store", HOME),
        See("Магазин №3"),
        Shot("2-list"),
        // ферма: посевы → сбыт
        Click("Ферма №1"),
        See("Здание пустое"),
        Shot("3-building"),
        Click("Место 1"),
        Shot("4-new-unit"),
        Click("Посевы — "),
        See("Выберите товар отдела"),
        Shot("5-crops"),
        Pick("Пшеница"),
        See("Сменить"),
        Click("Место 2"),
        Click("Оптовый сбыт — "),
        See("Выберите товар отдела"),
        Pick("Пшеница"),
        Click("Продажа оптом в городе"),
        See("Продажа оптом: выключена"),
        Click("Поставщики"),
        Pick("Подключить"),
        See("Подключены: 1 из 3"),
        Shot("6-farm"),
        // фабрика: закупка → мука → хлеб → сбыт
        Click("Все предприятия"),
        Click("Фабрика №2"),
        Click("Место 1"),
        Click("Закупка — "),
        See("Выберите товар отдела"),
        Pick("Пшеница"),
        See("Сменить"),
        Click("Поставщики"),
        Shot("7-suppliers"),
        Click("Все поставщики"),
        See("Только мои"),
        Pick("Подключить"),
        See("Подключены: 1 из 3"),
        Click("Место 2"),
        Click("Производство — "),
        See("Выберите товар отдела"),
        Shot("8-products"),
        Pick("Мука"),
        See("Сменить"),
        Click("Поставщики"),
        Pick("Подключить"),
        See("Подключены: 1 из 6"),
        Click("Место 3"),
        Click("Производство — "),
        See("Выберите товар отдела"),
        Pick("Хлеб"),
        See("Сменить"),
        Click("Поставщики"),
        Pick("Подключить"),
        See("Подключены: 1 из 6"),
        Click("Место 4"),
        Click("Оптовый сбыт — "),
        See("Выберите товар отдела"),
        Pick("Хлеб"),
        Click("Продажа оптом в городе"),
        Click("Поставщики"),
        Pick("Подключить"),
        See("Подключены: 1 из 3"),
        Shot("9-factory"),
        // магазин
        Click("Все предприятия"),
        Click("Магазин №3"),
        Click("Место 1"),
        Click("Закупка — "),
        See("Выберите товар отдела"),
        Pick("Хлеб"),
        See("Сменить"),
        Click("Поставщики"),
        Pick("Подключить"),
        See("Подключены: 1 из 3"),
        Click("Место 2"),
        Click("Торговый зал — "),
        See("Выберите товар отдела"),
        Pick("Хлеб"),
        Field(0),
        Type("17,5"),
        Key(KeyCode::Enter),
        Until("цена хлеба задана в поле", |g, _| {
            let units = g.company().buildings.iter().flat_map(|b| b.units());
            let mut halls = units.filter(|(_, u)| u.kind == UnitKind::Retail);
            halls.any(|(_, u)| u.price(Product::Bread) == 17.5)
        }),
        Click("Поставщики"),
        Pick("Подключить"),
        See("Подключены: 1 из 3"),
        Speed(di_core::clock::Speed::Octuple),
        Until("хлеб своей цепочки продан", |g, _| {
            let units = g.company().buildings.iter().flat_map(|b| b.units());
            let mut halls = units.filter(|(_, u)| u.kind == UnitKind::Retail);
            halls.any(|(_, u)| u.report.sold > 0.0)
        }),
        Speed(di_core::clock::Speed::Paused),
        Shot("10-sources"),
        Click("Отдел"),
        See("загрузка"),
        Shot("11-shop"),
        Click("Товар и цены"),
        See("Конкуренты"),
        Shot("12-prices"),
        Click("Персонал"),
        See("квалификация"),
        Shot("13-staff"),
        Click("Все предприятия"),
        Click("Фабрика №2"),
        Shot("14-overview"),
        Click("Показать на карте"),
        Gone("Все предприятия"),
        See("Управлять: отделы"),
        City,
        Shot("15-map"),
        Click("Управлять: отделы"),
        See("Все предприятия"),
        // деньги на дом даёт снос фабрики; её страница сменяется списком
        Click("Закрыть"),
        Click("Снести"),
        Click("Точно снести"),
        Until("фабрика снесена", |g, _| {
            g.company().buildings.len() == 2
        }),
        Key(KeyCode::KeyF),
        See("Ферма №1"),
        Build("housing", HOME),
        Click("Недвижимость"),
        See("из них недвижимость"),
        Click("Жилой дом №4"),
        See("Заселённость"),
        Field(0),
        Type("900"),
        Key(KeyCode::Enter),
        Until("аренда задана в поле", |g, _| {
            g.company()
                .buildings
                .last()
                .is_some_and(|b| b.rent == 900.0)
        }),
        Shot("16-property"),
        Wheel(-30.0),
        Click("Продать здание"),
        See("Точно продать?"),
        Shot("17-confirm"),
        Click("Точно продать?"),
        See("Недвижимости пока нет"),
        Click("Закрыть"),
        Gone("Все предприятия"),
        Shot("18-closed"),
    ]
};

const ACCOUNTS: &[Step] = {
    use Step::*;
    &[
        City,
        Click("Банк\nB"),
        Click("Мои счета"),
        See("Просрочка: платежей 1"),
        Shot("1-overdue"),
        Click("Погасить $"),
        See("Погашено"),
        Click("График"),
        See("Процентов до конца срока"),
        Shot("2-schedule"),
        Click("График"),
        Field(0),
        Type("300 000"),
        Key(KeyCode::Enter),
        Click("Без срока"),
        See("снять можно в любой день"),
        Click("Положить $300 000"),
        See("без срока"),
        Click("24 мес."),
        See("переплата"),
        Shot("3-loan"),
        Click("Взять $300 000"),
        See("Выдано $300 000"),
        Click("Другой банк"),
        Click("По стране"),
        Click("Государственный банк"),
        Click("Работать с этим банком"),
        Click("Открыть вклад или взять кредит"),
        Click("120 мес."),
        See("не больше"),
        Click("$100 тыс."),
        See("Взять $100 000"),
        Shot("4-mortgage"),
        Click("Взять $100 000"),
        See("Выдано $100 000"),
        Shot("5-contracts"),
        Field(0),
        Type("90 000 000"),
        Key(KeyCode::Enter),
        Click("60 мес."),
        See("Не оформят"),
        Shot("6-refused"),
        Click("Снять"),
        See("Вкладов нет"),
        Click("Мой банк"),
        See("вклады жителей"),
        Shot("7-own"),
        Field(0),
        Type("400 000"),
        Key(KeyCode::Enter),
        Click("Внести $400 000"),
        See("В хранилище банка"),
        Click("+0,5"),
        See("Ставка"),
        Field(1),
        Type("6,75"),
        Key(KeyCode::Enter),
        Click("Задать"),
        See("Ставка 6.75%"),
        Click("25%"),
        See("25% хранилища"),
        Shot("8-own-set"),
    ]
};

/// Персонаж стоит у скрытой залежи; всё идёт при открытой карте, кроме последних шагов.
const PROSPECT: &[Step] = {
    use Step::*;
    &[
        City,
        Click("Недра"),
        Shot("1-layer"),
        See("запас"),
        Click("Разведка\nнедр"),
        See("Недоступно. Нужна «Академия наук о жизни»"),
        Shot("1-closed"),
        Build("academy_tech", CityId(0)),
        Until(
            "технический университет не помогает",
            |g, c| g.can_prospect(c).is_err(),
        ),
        See("Недоступно."),
        Build("academy_life", CityId(0)),
        See("Искать руду"),
        Shot("2-open"),
        Click("Искать руду"),
        See("Найдено месторождение"),
        Until("залежь найдена", |g, _| {
            g.company().discovered.len() == 1
        }),
        Shot("3-found"),
        Click("Сетка"),
        Shot("4-grid"),
        Key(KeyCode::KeyM),
        // между попытками — 4 секунды
        City,
        Click("Искать руду"),
        See("энергии (есть 50)"),
        Shot("5-street"),
        Key(KeyCode::Escape),
        Gone("Искать руду"),
        Shot("6-closed"),
    ]
};

type AnyGraph = Or<(With<crate::graph::Graph>, With<crate::quotes::Quotes>)>;

const REPORTS: &[Step] = {
    use Step::*;
    &[
        City,
        Key(KeyCode::KeyR),
        See("По месяцам"),
        Click("Закрыть"),
        Build("farm_wheat", CityId(0)),
        Build("grocery", CityId(0)),
        Build("farm_dairy", RIVER),
        Speed(di_core::clock::Speed::Octuple),
        Until("сорок дней", |g, _| g.world.cities.day >= 40),
        Click("Сводки\nR"),
        See("Доходы и расходы"),
        Graph(0),
        See("·  расходы $"),
        Shot("1-profit"),
        Click("7 дней"),
        See("дней: 7"),
        Click("Речной"),
        See("Город: Речной"),
        See("Только работа предприятий города"),
        Shot("2-city"),
        Click("Город: Речной"),
        Click("30 дней"),
        Click("Предприятия"),
        Click("Расходы"),
        See("Расходы ↓"),
        Click("Магазин №2"),
        See("Доходы $"),
        Shot("3-places"),
        Click("Товары"),
        See("Кто больше добывает"),
        Click("Город: все"),
        See("Город: Столица"),
        Shot("4-goods-city"),
        Click("Город: Столица"),
        Click("Город: Речной"),
        Shot("4-goods"),
        Click("Пшеница"),
        See("Пшеница: кто делает больше"),
        Graph(1),
        Shot("5-product"),
        Click("Показать все товары"),
        Key(KeyCode::Escape),
        Shot("6-closed"),
    ]
};

/// Партия начинается с двух ивентов без ответа.
const EVENTS: &[Step] = {
    use Step::*;
    &[
        See("Что делать?"),
        City,
        Until("ивент остановил время", |g, _| {
            g.speed == di_core::clock::Speed::Paused
        }),
        Shot("1-event"),
        Click("бесплатно"),
        Until("ответ принят", |g, _| {
            let affairs = &g.company().affairs;
            affairs.open.len() == 1 && affairs.log.iter().any(|r| r.by == By::Player)
        }),
        See("Ваш ответ"),
        Shot("2-result"),
        Click("Продолжить"),
        See("Что делать?"),
        Shot("3-second"),
        Click("Решить позже"),
        Until("время снова идёт", |g, _| {
            g.speed == di_core::clock::Speed::Normal
        }),
        See("Ивент\n"),
        Click("Новости\nN"),
        See("Репутация"),
        Shot("4-news-country"),
        Click("Все города"),
        Shot("5-news-cities"),
        Click("Мои города"),
        Click("Моя компания"),
        See("Ваш ответ"),
        Shot("6-news-company"),
        Click("Города\nG"),
        Click("Столица"),
        See("серия проверок бизнеса"),
        Shot("7-city"),
        Key(KeyCode::KeyN),
        Click("Открыть"),
        See("Что делать?"),
        Key(KeyCode::Escape),
        Key(KeyCode::Escape),
        // ивент выскочит, пока игрок печатает: Esc закрывает его с первого раза
        Click("Города\nG"),
        Field(0),
        Type("ново"),
        Speed(di_core::clock::Speed::Octuple),
        Until(
            "срок вышел, ответ выбран сам",
            |g, _| {
                let affairs = &g.company().affairs;
                affairs.open.is_empty() && affairs.log.iter().any(|r| r.by == By::Chance)
            },
        ),
        See("Срок вышел"),
        Shot("8-auto"),
        Key(KeyCode::Escape),
        Gone("Срок вышел"),
        Shot("9-closed"),
        Key(KeyCode::Escape),
        Key(KeyCode::KeyN),
        Click("Открыть окно «Менеджеры»"),
        Click("Нанять"),
        Until("управляющий делами нанят", |g, _| {
            hired(g, Role::Affairs)
        }),
        See("Работает с "),
        Shot("9-managers"),
        Key(KeyCode::Escape),
        // у персонажа: окно закрывают Esc и карта
        Key(KeyCode::KeyM),
        Key(KeyCode::KeyC),
        See("Энергия: "),
        Shot("10-person"),
        Key(KeyCode::Escape),
        Gone("Энергия: "),
        Key(KeyCode::KeyC),
        See("Энергия: "),
        Key(KeyCode::KeyM),
        Gone("Энергия: "),
        Shot("11-map"),
    ]
};

/// Компанию игрока скупают: окно, отсрочка, кнопка слева, выкуп пакета и список соперников.
const BID: &[Step] = {
    use Step::*;
    &[
        See("Вашу компанию скупают"),
        City,
        Shot("1-bid"),
        Click("Решить позже"),
        Gone("Решить позже"),
        See("Скупка\n"),
        Click("Сводки\nR"),
        Click("Соперники"),
        See("Как победить"),
        Shot("2-rivals"),
        Key(KeyCode::Escape),
        Click("Скупка\n"),
        Click("Отбиться за "),
        Until("скупка отбита", |g, _| {
            g.world.rivalry.bids.is_empty() && g.world.rivalry.truces.len() == 1
        }),
        See("отбилась от"),
        Shot("3-repelled"),
        Click("Банк\nB"),
        Click("Биржа"),
        Click("Северный ветер"),
        See("Поглотить компанию"),
        Shot("4-paper"),
        Field(1),
        Wheel(-6.0),
        Wait(9.0),
        Shot("5-takeover"),
    ]
};

/// Последний соперник поглощён: экран победы и продолжение игры.
const VICTORY: &[Step] = {
    use Step::*;
    &[
        City,
        See("Соперников не осталось"),
        Shot("1-victory"),
        Until(
            "победа записана, время стоит",
            |g, _| {
                g.world.rivalry.winners == [g.player] && g.speed == di_core::clock::Speed::Paused
            },
        ),
        Click("Продолжить игру"),
        Gone("Соперников не осталось"),
        Until("время снова идёт", |g, _| {
            g.world.rivalry.recaps.is_empty() && g.speed == di_core::clock::Speed::Normal
        }),
        Shot("2-continued"),
        Click("Сводки\nR"),
        Click("Соперники"),
        See("Кого уже нет"),
        Shot("3-rivals"),
    ]
};

/// Соперник и игрок разоряются в один день: карточка, экран и новая компания в той же партии.
const RUIN: &[Step] = {
    use Step::*;
    &[
        City,
        See("Ваша компания закрыта"),
        Shot("1-ruin"),
        Click("Начать заново"),
        Gone("Ваша компания закрыта"),
        Until("новая компания с деньгами", |g, _| {
            g.company().cash > 4e5 && g.world.rivalry.recaps.is_empty()
        }),
        Shot("2-again"),
    ]
};

/// Менеджеры: наём, пределы, журнал, увольнение, нехватка денег.
const MANAGERS: &[Step] = {
    use Step::*;
    &[
        See("Нанять управляющего делами"),
        City,
        Shot("0-event"),
        Click("Решить позже"),
        Key(KeyCode::KeyH),
        See("не нанят"),
        Shot("1-empty"),
        Click("Нанять"),
        Until("управляющий делами нанят", |g, _| {
            hired(g, Role::Affairs)
        }),
        Click("Закупщик"),
        See("Качество товара не ниже"),
        Pick("Нанять"),
        Until(
            "закупщик нанят и сразу сменил поставщиков",
            |g, _| log(g, Role::Buyer) > 0,
        ),
        See("Работает с "),
        Shot("2-buyer"),
        Click("Менеджер по ценам"),
        // поля: слева общий предел, справа наценка и потолок цены
        Field(1),
        Type("35"),
        Key(KeyCode::Enter),
        Until("наценка 35%", |g, _| {
            g.company().managers.limit(Limit::Markup) == 35.0
        }),
        Pick("300%"),
        Until("потолок цены 300%", |g, _| {
            g.company().managers.limit(Limit::PriceCap) == 300.0
        }),
        Pick("Нанять"),
        Until("менеджер по ценам нанят", |g, _| {
            hired(g, Role::Prices)
        }),
        Click("Кадровик"),
        // первые «120%» — обычная зарплата
        Pick("120%"),
        Until("обычная зарплата 120%", |g, _| {
            g.company().managers.limit(Limit::SalaryFrom) == 120.0
        }),
        Pick("Нанять"),
        Until("кадровик нанят", |g, _| hired(g, Role::Staff)),
        Click("Логист"),
        Pick("Нанять"),
        Until("логист нанят", |g, _| hired(g, Role::Logistics)),
        Speed(di_core::clock::Speed::Octuple),
        Until("цены и зарплаты меняются", |g, _| {
            log(g, Role::Staff) > 0 && log(g, Role::Prices) > 3
        }),
        Speed(di_core::clock::Speed::Paused),
        Shot("3-team"),
        Click("Менеджер по ценам"),
        Shot("4-journal"),
        Click("Дальше"),
        Shot("5-next-page"),
        // запись журнала открывает отдел
        Click("Открыть"),
        See("Бизнес · "),
        Shot("6-unit"),
        Key(KeyCode::Escape),
        Click("Менеджеры\nH"),
        Click("Кадровик"),
        Pick("Уволить"),
        Until("кадровик уволен", |g, _| {
            !hired(g, Role::Staff)
        }),
        See("дела снова ведёте вы"),
        Shot("7-fired"),
        // предел выше счёта: менеджеры ждут и денег не берут.
        Field(0),
        Type("900000000"),
        Key(KeyCode::Enter),
        Speed(di_core::clock::Speed::Octuple),
        Until("менеджеры не работают", |g, _| {
            let team = &g.company().managers;
            team.get(Role::Buyer).is_some_and(|m| !m.working)
        }),
        Speed(di_core::clock::Speed::Paused),
        Click("Закупщик"),
        See("ждёт денег"),
        Shot("8-reserve"),
        Key(KeyCode::KeyH),
        Gone("ждёт денег"),
        Shot("9-closed"),
    ]
};

/// Рабочий дух: угроза и забастовка, шкала предприятия, поступки, кадровик.
const SPIRIT: &[Step] = {
    use Step::*;
    &[
        See("Угроза забастовки"),
        City,
        Shot("1-threat"),
        Click("Отказать"),
        See("Ваш ответ"),
        Shot("2-refused"),
        Click("Продолжить"),
        Until("забастовка началась", |g, _| {
            g.company().buildings[0].spirit.strike > 0
        }),
        See("Выполнить требования"),
        Shot("3-strike"),
        Click("Решить позже"),
        Speed(di_core::clock::Speed::Paused),
        Key(KeyCode::KeyF),
        See("Низкий дух, предприятий"),
        Shot("4-list"),
        Click("№1"),
        See("предприятие стоит"),
        Shot("5-strike-building"),
        Click("Ответить: "),
        Click("Выполнить требования"),
        See("Ваш ответ"),
        Shot("6-agreed"),
        Click("Продолжить"),
        Until("забастовка кончилась", |g, _| {
            g.company().buildings[0].spirit.strike == 0
        }),
        Click("Все предприятия"),
        Click("№2"),
        See("Выдать премию — "),
        Shot("7-low"),
        Click("Выдать премию — "),
        Until("премия выдана", |g, _| {
            g.company().buildings[1].spirit.left(Deed::Bonus) > 0
        }),
        See("Ещё действует"),
        Shot("8-bonus"),
        Key(KeyCode::Escape),
        Key(KeyCode::KeyH),
        Click("Кадровик"),
        See("На рабочий дух"),
        Pick("Нанять"),
        Until("кадровик нанят", |g, _| hired(g, Role::Staff)),
        Speed(di_core::clock::Speed::Octuple),
        Until("кадровик поднял дух", |g, _| {
            let mut log = g.company().managers.log.iter();
            log.any(|d| matches!(d.what, What::Spirit { .. }))
        }),
        Speed(di_core::clock::Speed::Paused),
        See("рабочий дух был"),
        Shot("9-manager"),
        Key(KeyCode::Escape),
        Key(KeyCode::KeyN),
        Click("Моя компания"),
        See("Забастовка"),
        Shot("10-news"),
    ]
};

fn hired(game: &Game, role: Role) -> bool {
    game.company().managers.get(role).is_some()
}

/// Сколько решений менеджера в журнале.
fn log(game: &Game, role: Role) -> usize {
    let log = &game.company().managers.log;
    log.iter().filter(|d| d.what.role() == role).count()
}

/// Геймплей для ролика: ивент, стройка, предприятие, биржа, менеджеры, страна.
const FILM: &[Step] = {
    use Step::*;
    &[
        City,
        See("Что делать?"),
        Wait(3.5),
        Click("бесплатно"),
        See("Ваш ответ"),
        Wait(1.5),
        Click("Продолжить"),
        See("Что делать?"),
        Wait(1.0),
        Click("Признать и возместить"),
        See("Ваш ответ"),
        Wait(0.6),
        Click("Продолжить"),
        Plot,
        Wait(0.8),
        Click("Продуктовый магазин — "),
        Wait(1.2),
        Click("Построить: "),
        Until("магазин построен", |g, _| {
            g.company().buildings.len() == 4
        }),
        Wait(2.5),
        Click("×8"),
        Wait(2.0),
        Click("Бизнес\nF"),
        Wait(1.5),
        Click("Фабрика №1"),
        Wait(2.5),
        Key(KeyCode::Escape),
        Click("Банк\nB"),
        Wait(0.8),
        Click("Биржа"),
        Wait(0.6),
        Click("Уральская сталь"),
        Wait(1.0),
        Graph(0),
        Wait(2.5),
        Key(KeyCode::Escape),
        Click("Менеджеры\nH"),
        Wait(0.8),
        Click("Нанять"),
        See("Работает с "),
        Wait(2.0),
        Key(KeyCode::Escape),
        Click("Города\nG"),
        Wait(0.6),
        Click("Карта страны"),
        Wait(3.0),
        Shot("film"),
    ]
};

fn rental(game: &Game) -> Option<di_core::finance::Rental> {
    let buildings = &game.company().buildings;
    let mut units = buildings.iter().flat_map(|b| b.units());
    let fleet = units.find(|(_, u)| u.kind == UnitKind::Fleet);
    fleet.map(|(_, u)| u.rental)
}

/// Пауза между шагами: окно успевает перерисоваться, с.
const PAUSE: f32 = 0.35;
const GIVE_UP: f32 = 45.0;
/// Сколько едет указатель в ролике, с.
const GLIDE: f32 = 0.6;
/// Предел в общей игре: скорость в ней задаёт хозяин, она может быть и ×1.
const GIVE_UP_NET: f32 = 600.0;

#[derive(Default)]
struct Demo {
    step: usize,
    since: f32,
    /// Часть шага, который длится несколько кадров.
    phase: u8,
    at: Vec2,
    /// Откуда едут указатель и карта в ролике.
    from: Vec2,
}

/// Русские слова сценария на языке запуска: любой из переводов, где они есть, и все его куски
/// между подстановками. Под `--lang long` — те же слова латиницей.
///
/// Надпись, собранная из нескольких строк («Земля ↑», «Размер: все»), ищется по частям.
pub(crate) struct Wanted(Vec<Vec<Vec<String>>>);

impl Wanted {
    pub(crate) fn new(words: &str) -> Self {
        use di_lang::Lang::{Long, Ru};
        let exact = match di_lang::current() {
            Ru => Some(words.to_string()),
            Long => Some(plain(&di_lang::latin(words)).into_owned()),
            _ => None,
        };
        if let Some(words) = exact {
            return Self(vec![vec![vec![words]]]);
        }
        let ways = Self::ways(words);
        if ways.len() > 1 {
            return Self(vec![ways]);
        }
        let words = words.replace("     ", "\n").replace(". ", "\n");
        // «120 мес.» — число и слово, «300 000» — два числа
        let kind = |c: char| (c.is_numeric(), c.is_alphabetic() || " ,.-".contains(c));
        let chars: Vec<char> = words.chars().collect();
        let parts = chars.chunk_by(|a, b| kind(*a) == kind(*b));
        let parts = parts.map(|part| part.iter().collect::<String>().trim().to_string());
        let parts = parts.filter(|part| !part.is_empty() && !":«»,.—".contains(part.as_str()));
        Self(parts.map(|part| Self::ways(&part)).collect())
    }

    /// Сами слова, они же латиницей (имена городов) и переводы всех строк, где они есть.
    fn ways(words: &str) -> Vec<Vec<String>> {
        let list = di_lang::translations(di_lang::current());
        let pieces = list
            .filter(|(key, _)| key.to_lowercase().contains(&words.to_lowercase()))
            .flat_map(|(_, text)| [(text, false), (text, true)])
            .map(|(text, many)| {
                let text = text.to_lowercase();
                let pieces = text.split('{').enumerate().filter_map(|(i, piece)| {
                    if i == 0 {
                        return Some(piece.to_string());
                    }
                    // от форм числа — первая или последняя: «{n|día|días}» — «día» и «días»
                    let (slot, rest) = piece.split_once('}')?;
                    let mut forms = slot.split('|').skip(1).filter(|_| !slot.contains('?'));
                    let form = if many { forms.last() } else { forms.next() };
                    Some(form.unwrap_or_default().to_string() + rest)
                });
                pieces.filter(|p| !p.trim().is_empty()).collect::<Vec<_>>()
            });
        let pieces = pieces.filter(|p| p.iter().map(|p| p.trim().len()).sum::<usize>() > 1);
        let mut out = vec![vec![di_lang::latin(words).to_lowercase()]];
        out.extend(pieces);
        out
    }

    pub(crate) fn within(&self, text: &str) -> bool {
        use di_lang::Lang::{Long, Ru};
        let text = match di_lang::current() {
            Ru | Long => plain(text).into_owned(),
            _ => text.to_lowercase(),
        };
        let has = |pieces: &Vec<String>| pieces.iter().all(|p| text.contains(p.as_str()));
        self.0.iter().all(|ways| ways.iter().any(has))
    }
}

/// Что сценарий набирает с клавиатуры.
fn typing(text: &str) -> String {
    let lang = di_lang::current();
    if lang == di_lang::Lang::Ru {
        return text.into();
    }
    let words = text.to_lowercase();
    let same = |key: &str| key.to_lowercase().split("##").next() == Some(words.as_str());
    if let Some((key, _)) = di_lang::translations(lang).find(|(key, _)| same(key)) {
        return di_lang::translated(key);
    }
    // «Место 2» — перевод строки «Место {slot}» с этим числом
    let number: String = text.chars().filter(char::is_ascii_digit).collect();
    let mut filled = di_lang::translations(lang).filter_map(|(key, text)| {
        let (_, rest) = key.split_once('{')?;
        let slot = format!("{{{}}}", rest.split_once('}')?.0);
        same(&key.replace(&slot, &number)).then(|| text.replace(&slot, &number))
    });
    filled.next().unwrap_or_else(|| di_lang::latin(text))
}

/// Надпись без хвоста, которым длинный язык добирает длину: он стоит и посреди фразы.
fn plain(text: &str) -> std::borrow::Cow<'_, str> {
    if di_lang::current() == di_lang::Lang::Long {
        text.replace(['é', 'ç', 'ã', 'ñ', ' '], "").into()
    } else {
        text.into()
    }
}

/// Кнопки, поля и надписи на экране.
#[derive(bevy::ecs::system::SystemParam)]
struct Screen<'w, 's> {
    texts: Query<'w, 's, (Entity, &'static Text, &'static InheritedVisibility)>,
    parents: Query<'w, 's, &'static ChildOf>,
    buttons: Query<'w, 's, &'static UiGlobalTransform, With<Pressable>>,
    graphs: Query<'w, 's, (&'static UiGlobalTransform, &'static InheritedVisibility), AnyGraph>,
    fields:
        Query<'w, 's, (&'static UiGlobalTransform, &'static InheritedVisibility), With<FieldBox>>,
}

impl Screen<'_, '_> {
    fn sees(&self, words: &str) -> bool {
        let words = Wanted::new(words);
        let mut texts = self.texts.iter();
        texts.any(|(_, t, seen)| seen.get() && words.within(&t.0))
    }

    /// Середина кнопки в точках экрана. Знак ищется целой надписью, слова — внутри неё.
    fn button(&self, words: &str) -> Option<Vec2> {
        let find = |found: &dyn Fn(&str) -> bool| {
            self.texts.iter().find_map(|(e, t, seen)| {
                let shown = seen.get() && found(&t.0);
                let mut above = self.parents.iter_ancestors(e).filter(|_| shown);
                above.find_map(|p| self.buttons.get(p).ok().map(|at| at.translation))
            })
        };
        if words.chars().count() == 1 {
            return find(&|text| text == words);
        }
        // сначала перевод самих слов: похожих строк в переводах много
        let same = match words.strip_suffix(" — ") {
            Some(name) => typing(name) + " — ",
            None => typing(words),
        };
        let wanted = Wanted::new(words);
        find(&|text| text == same)
            .or_else(|| find(&|text| text.contains(&same)))
            .or_else(|| find(&|text| wanted.within(text)))
    }

    /// Верхняя кнопка с этими словами в правом столбце окна.
    fn choice(&self, words: &str, split: f32) -> Option<Vec2> {
        let words = Wanted::new(words);
        let texts = self.texts.iter();
        let shown = texts.filter(|(_, t, seen)| seen.get() && words.within(&t.0));
        let places = shown.filter_map(|(e, ..)| {
            let mut above = self.parents.iter_ancestors(e);
            above.find_map(|p| self.buttons.get(p).ok().map(|at| at.translation))
        });
        places.max_by(|a, b| {
            let column = |p: &Vec2| p.x > split;
            column(a).cmp(&column(b)).then(b.y.total_cmp(&a.y))
        })
    }

    /// Графики сверху вниз.
    fn graph(&self, index: usize) -> Option<Vec2> {
        let shown = self.graphs.iter().filter(|(_, seen)| seen.get());
        let mut places: Vec<Vec2> = shown.map(|(at, _)| at.translation).collect();
        places.sort_by(|a, b| a.y.total_cmp(&b.y));
        places.get(index).copied()
    }

    /// Поля сверху вниз и слева направо.
    fn field(&self, index: usize) -> Option<Vec2> {
        let shown = self.fields.iter().filter(|(_, seen)| seen.get());
        let mut places: Vec<Vec2> = shown.map(|(at, _)| at.translation).collect();
        // столбец один, хоть подписи перед полями и разной длины
        let column = |p: &Vec2| (p.x / 200.) as i32;
        places.sort_by(|a, b| column(a).cmp(&column(b)).then(a.y.total_cmp(&b.y)));
        places.get(index).copied()
    }
}

fn key(window: Entity, code: KeyCode, text: Option<String>) -> [WindowEvent; 1] {
    [WindowEvent::KeyboardInput(KeyboardInput {
        key_code: code,
        logical_key: Key::Unidentified(bevy::input::keyboard::NativeKey::Unidentified),
        state: ButtonState::Pressed,
        text: text.map(Into::into),
        repeat: false,
        window,
    })]
}

#[allow(clippy::too_many_arguments)]
fn run(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut demo: Local<Demo>,
    screen: Screen,
    window: Single<(Entity, &Window), With<PrimaryWindow>>,
    mut events: MessageWriter<WindowEvent>,
    mut presses: MessageWriter<MouseButtonInput>,
    mut typed: MessageWriter<KeyboardInput>,
    mut wheel: MessageWriter<MouseWheel>,
    current: Res<Current>,
    country: Res<GameCountry>,
    session: Res<Session>,
    stage: Res<State<CityStage>>,
    active: Option<Res<ActiveCity>>,
    mut map: ResMut<MapView>,
    script: Res<Script>,
) {
    let script = script.0;
    let (Some(snapshot), Some(active)) = (&current.0, active) else {
        return;
    };
    let game = &snapshot.game;
    let (window, view) = *window;
    demo.since += time.delta_secs();
    let Some(&step) = script.get(demo.step) else {
        return;
    };
    let alone = game.seats.is_empty();
    if demo.since > if alone { GIVE_UP } else { GIVE_UP_NET } {
        report(&format!("шаг {} не закончился", demo.step));
        commands.write_message(AppExit::error());
        return;
    }
    if demo.since < PAUSE && demo.phase == 0 {
        return;
    }
    let mut press = |code: KeyCode, text: Option<String>| {
        for event in key(window, code, text) {
            if let WindowEvent::KeyboardInput(input) = &event {
                typed.write(input.clone());
                // отпустить сразу же: удержание прогону не нужно
                typed.write(KeyboardInput {
                    state: ButtonState::Released,
                    text: None,
                    ..input.clone()
                });
            }
        }
    };
    let done = match step {
        Step::Click(_) | Step::Pick(_) | Step::Field(_) => {
            // навести, нажать, отпустить — по кадру на каждое
            if demo.phase == 0 {
                let at = match step {
                    Step::Click(words) => screen.button(words),
                    Step::Pick(words) => screen.choice(words, view.physical_width() as f32 * 0.53),
                    Step::Field(index) => screen.field(index),
                    _ => None,
                };
                let Some(at) = at else { return };
                demo.at = at / view.scale_factor();
                if film::filming() {
                    let part = ((demo.since - PAUSE) / GLIDE).min(1.0);
                    let position = demo.from.lerp(demo.at, part.smoothstep(0.0, 1.0));
                    events.write(WindowEvent::CursorMoved(CursorMoved {
                        window,
                        position,
                        delta: None,
                    }));
                    if demo.since < PAUSE + GLIDE + 0.2 {
                        return;
                    }
                    demo.from = demo.at;
                }
            }
            events.write(WindowEvent::CursorMoved(CursorMoved {
                window,
                position: demo.at,
                delta: None,
            }));
            if demo.phase == 2 || demo.phase == 4 {
                let input = MouseButtonInput {
                    button: MouseButton::Left,
                    state: if demo.phase == 2 {
                        ButtonState::Pressed
                    } else {
                        ButtonState::Released
                    },
                    window,
                };
                presses.write(input);
                events.write(WindowEvent::MouseButtonInput(input));
            }
            demo.phase += 1;
            demo.phase == 6
        }
        Step::Type(text) => {
            for _ in 0..24 {
                press(KeyCode::Backspace, None);
            }
            for c in typing(text).chars() {
                press(KeyCode::KeyM, Some(c.into()));
            }
            true
        }
        Step::Key(code) => {
            press(code, None);
            true
        }
        Step::Shot(name) => {
            // кадр берётся в конце кадра: дальше — уже после снимка
            if demo.phase == 0 {
                shot(&mut commands, name, demo.step + 1 == script.len());
                demo.phase = 1;
                demo.since = 0.0;
            }
            demo.since > PAUSE
        }
        Step::Speed(speed) => {
            session.send(Command::Speed(speed));
            true
        }
        Step::Until(what, check) => {
            let yes = check(game, &country.0);
            if yes {
                report(&format!("день {}: {what}", game.world.cities.day));
            }
            yes
        }
        Step::See(words) => screen.sees(words),
        Step::Gone(words) => !screen.sees(words),
        Step::City => {
            let wanted = game.viewing.unwrap_or(city_of_character(game, &country.0));
            *stage.get() == CityStage::Ready && active.id == wanted && demo.since > 1.5
        }
        Step::Graph(index) => {
            let Some(at) = screen.graph(index) else {
                return;
            };
            demo.from = at / view.scale_factor();
            events.write(WindowEvent::CursorMoved(CursorMoved {
                window,
                position: demo.from,
                delta: None,
            }));
            demo.phase += 1;
            demo.phase == 3
        }
        Step::Wheel(turn) => {
            wheel.write(MouseWheel {
                unit: MouseScrollUnit::Line,
                x: 0.0,
                y: turn,
                window,
                phase: bevy::input::touch::TouchPhase::Moved,
            });
            true
        }
        Step::Wait(seconds) => demo.since > seconds,
        Step::Plot => {
            let Some(plot) = free_plot(&country.0, game, active.id) else {
                return;
            };
            let Some(center) = crate::map::plot_center(&country.0, plot) else {
                return;
            };
            // едет к участку, пока не окажется рядом
            let part = 1.0 - (-3.0 * time.delta_secs()).exp();
            let center = Vec2::new(center.x, center.z);
            map.focus = map.focus.lerp(center, part);
            map.height = map.height.lerp(260.0, part);
            let there = map.focus.distance(center) < 3.0 && map.height < 265.0;
            if there {
                map.select(Some(plot));
            }
            there
        }
        Step::Build(key, city) => {
            let built = game.company().buildings.len();
            if demo.phase == 0 {
                let city = country.0.city(city);
                let template = di_core::templates::Template::by_key(key);
                let kind = template.map(|t| t.building).or(Building::from_key(key));
                let first = city.first_plot.0;
                let plot = (first..first + city.plot_count())
                    .map(di_core::PlotId)
                    .find(|&p| {
                        let site = country.0.site(p);
                        let free = site.is_some_and(|s| {
                            // ферма прогона растит пшеницу
                            let grows = rules::crop_suitable(Product::Wheat, s.plot);
                            !s.plot.water
                                && s.plot.firm.is_none()
                                && (kind != Some(Building::Farm) || grows)
                        });
                        free && kind.is_some_and(|kind| {
                            rules::can_build(&country.0, game.company(), p, kind).is_ok()
                        })
                    });
                let Some(plot) = plot else { return };
                session.send(match (template, kind) {
                    (None, Some(kind)) => Command::Build {
                        plot,
                        kind,
                        style: 0,
                    },
                    _ => Command::BuildTemplate {
                        plot,
                        key: key.into(),
                        style: 0,
                    },
                });
                demo.phase = 1 + built as u8;
            }
            built == usize::from(demo.phase)
        }
        Step::Fleet => {
            if demo.phase == 0 {
                let Some(plot) = free_plot(&country.0, game, active.id) else {
                    return;
                };
                session.send(Command::BuildTemplate {
                    plot,
                    key: "logistics_co".into(),
                    style: 0,
                });
                demo.phase = 1;
            }
            let built = game.company().buildings.first().map(|b| b.plot);
            if let Some(plot) = built {
                map.open();
                map.select(Some(plot));
                if let Some(center) = crate::map::plot_center(&country.0, plot) {
                    map.focus = Vec2::new(center.x, center.z);
                    map.height = 300.0;
                }
            }
            built.is_some()
        }
    };
    if done {
        demo.step += 1;
        demo.phase = 0;
        demo.since = 0.0;
    }
}
