//! Окно «Новости»: что случилось в стране и в городах, действующие меры, репутация и решения компании.
//!
//! Здесь только содержимое: обычные функции без Bevy, их проверяют тесты.

use di_core::{
    Country, Game,
    affairs::{By, Campaign, DEADLINE, RECOVERY, capital},
    economy::NewsItem,
    format::{date, money},
};

use super::{Action, Contents, Line, event};
use crate::lines::Tone;
use crate::stickers::Sticker;

/// Записей на странице: каждая надпись стоит времени, а новость дня сдвигает их все.
const PAGE: usize = 12;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Country,
    Cities,
    /// Только города, где у игрока есть предприятия.
    Mine,
    Company,
}

impl Tab {
    const ALL: [(Self, &'static str); 4] = [
        (Self::Country, "Страна"),
        (Self::Cities, "Все города"),
        (Self::Mine, "Мои города"),
        (Self::Company, "Моя компания"),
    ];
}

pub fn contents(country: &Country, game: &Game, (tab, page): (Tab, usize)) -> Contents {
    let tabs = Tab::ALL.iter().map(|&(t, name)| {
        let tone = Tone::chosen(t == tab);
        (name.to_owned(), Action::News(t, 0), tone)
    });
    let mut left = vec![Line::Row(tabs.collect())];
    let news = &game.world.news;
    match tab {
        Tab::Country => list(&mut left, news.world.iter(), tab, page),
        Tab::Cities => list(&mut left, news.region.iter(), tab, page),
        Tab::Mine => {
            let own = super::cities::buildings(country, game);
            let near = |n: &&NewsItem| n.city.is_some_and(|c| own[c.index()] > 0);
            // в общей ленте страны тоже бывают новости этих городов
            let mut found: Vec<_> = news.world.iter().chain(&news.region).filter(near).collect();
            found.sort_by_key(|n| n.day);
            list(&mut left, found.into_iter(), tab, page);
        }
        Tab::Company => company(&mut left, country, game, page),
    }
    Contents {
        left,
        right: summary(country, game),
    }
}

/// Новости от свежих к старым.
fn list<'a>(
    out: &mut Vec<Line>,
    news: impl DoubleEndedIterator<Item = &'a NewsItem> + ExactSizeIterator,
    tab: Tab,
    page: usize,
) {
    let count = news.len();
    let page = page.min(count.div_ceil(PAGE).saturating_sub(1));
    for item in news.rev().skip(page * PAGE).take(PAGE) {
        out.push(Line::Note(date(item.day)));
        out.push(Line::Text(item.text.clone()));
    }
    if count == 0 {
        out.push(Line::Note("Пока новостей нет.".into()));
    }
    pager(out, count, tab, page);
}

/// Листание, если записей больше одной страницы.
fn pager(out: &mut Vec<Line>, count: usize, tab: Tab, page: usize) {
    let pages = count.div_ceil(PAGE);
    if pages > 1 {
        out.push(super::pager(page, pages, |page| Action::News(tab, page)));
    }
}

/// Решения компании от свежих к старым.
fn company(out: &mut Vec<Line>, country: &Country, game: &Game, page: usize) {
    let log = &game.company().affairs.log;
    if log.is_empty() {
        out.push(Line::Note(
            "Здесь появятся ивенты вашей компании и чем они закончились.".into(),
        ));
    }
    let page = page.min(log.len().div_ceil(PAGE).saturating_sub(1));
    for solved in log.iter().rev().skip(page * PAGE).take(PAGE) {
        out.push(Line::Heading(solved.event.def().name.into()));
        out.push(Line::Note(format!(
            "{} · {}",
            date(solved.day),
            event::place(country, solved.event, solved.scene)
        )));
        let how = match solved.by {
            By::Player => "Ваш ответ",
            By::Chance => "Выбрано случайно",
            By::Managers => "Решили менеджеры",
        };
        out.push(Line::Text(format!("{how}: {}", solved.choice().label)));
        let change = event::changes(solved.reputation, solved.money, solved.outcome().brand);
        out.push(Line::Text(solved.outcome().text.into()));
        out.push(event::tinted(
            event::verdict(solved.outcome(), solved.money),
            capital(&change),
        ));
    }
    pager(out, log.len(), Tab::Company, page);
}

/// Правый столбец: репутация, ивенты без ответа, действующие меры.
fn summary(country: &Country, game: &Game) -> Vec<Line> {
    let (company, world) = (game.company(), &game.world);
    let affairs = &company.affairs;
    let percent = |mul: f64| ((1.0 - mul) * 100.0).round();
    let mut out = vec![
        Line::Sticker(
            Sticker::Briefcase,
            Box::new(Line::Title(format!(
                "Репутация {:.0} из 100",
                affairs.reputation.floor()
            ))),
        ),
        Line::Text(format!("Сейчас {}", affairs.grade())),
    ];
    if affairs.demand() < 1.0 {
        let mut text = format!(
            "Покупателей тянет к вам слабее на {}%, оптовая цена ниже на {}%",
            percent(affairs.demand()),
            percent(affairs.wholesale())
        );
        if affairs.loan() > 0.0 {
            text.push_str(", кредиты дороже на 1%");
        }
        out.push(Line::Bad(text));
        out.push(Line::Note(format!(
            "Восстанавливается на {:.0} в месяц.",
            RECOVERY * 30.0
        )));
    } else {
        out.push(Line::Good("Покупатели и банки вам доверяют".into()));
    }
    let chance = world.event_chance(country, game.player) * 100.0;
    let chance = format!("{chance:.1}").replace(".0", "").replace('.', ",");
    out.push(Line::Note(format!(
        "Шанс ивента компании сегодня: {chance}%. У АО он выше: крупных чаще проверяют."
    )));
    if !affairs.open.is_empty() {
        out.push(Line::Heading("Ждут ответа".into()));
        for open in &affairs.open {
            let left = open.deadline().saturating_sub(world.cities.day);
            let show = Action::Event(event::Deed::Show(open.id));
            out.push(Line::Entry(
                format!("{} · {}", open.event.def().name, event::days(left)),
                vec![("Открыть".into(), show, Tone::Go)],
            ));
        }
        out.push(Line::Note(format!(
            "Через {} после начала ответ выберется случайно.",
            event::days(DEADLINE)
        )));
    }
    out.push(Line::Heading("Менеджеры".into()));
    if affairs.managers {
        out.push(Line::Good(
            "Мелкие ивенты решают сами и удачно, крупные оставляют вам".into(),
        ));
        out.push(Line::Note(format!(
            "Зарплата {} в месяц: 1% обычного дохода.",
            money(company.managers_pay())
        )));
        out.push(Line::Button(
            "Уволить менеджеров".into(),
            Action::Event(event::Deed::Managers(false)),
            Tone::Danger,
        ));
    } else {
        out.push(Line::Note(
            "Сразу и удачно решают мелкие ивенты. Крупные, где на кону 10 очков репутации и больше, остаются вам."
                .into(),
        ));
        out.push(event::hire(game, "Нанять менеджеров"));
    }
    out.push(Line::Heading("Сейчас действует".into()));
    let own = super::cities::buildings(country, game);
    let near = |c: &&Campaign| c.city.is_none_or(|city| own[city.index()] > 0);
    let (ours, others): (Vec<_>, Vec<_>) = world.cities.campaigns.iter().partition(near);
    if ours.is_empty() {
        out.push(Line::Note(
            "В стране и в ваших городах всё как обычно.".into(),
        ));
    }
    out.extend(ours.into_iter().map(|c| campaign_line(country, game, c)));
    if !others.is_empty() {
        out.push(Line::Heading("В других городах".into()));
        out.extend(others.into_iter().map(|c| campaign_line(country, game, c)));
    }
    out
}

/// Действующая мера одной строкой.
pub fn campaign_line(country: &Country, game: &Game, campaign: &Campaign) -> Line {
    let def = campaign.kind.def();
    let place = campaign
        .city
        .map_or("Вся страна", |c| &country.city(c).name);
    let left = campaign.until.saturating_sub(game.world.cities.day);
    let text = format!(
        "{place}: {}. {}, ещё {}",
        def.name.to_lowercase(),
        capital(&campaign.effect_text()),
        event::days(left)
    );
    if def.good {
        Line::Good(text)
    } else {
        Line::Bad(text)
    }
}
