//! Окно «Новости»: что случилось в стране и в городах, действующие меры, репутация и решения компании.
//!
//! Здесь только содержимое: обычные функции без Bevy, их проверяют тесты.

use di_core::{
    Country, Game,
    affairs::{By, Campaign, DEADLINE, RECOVERY, capital},
    economy::NewsItem,
    managers::Role,
};
use di_lang::{Key, num, tr};

use super::{Action, Contents, Line, event};
use crate::lines::Tone;
use crate::lines::date;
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
    const ALL: [(Self, Key); 4] = [
        (Self::Country, Key("Страна")),
        (Self::Cities, Key("Все города")),
        (Self::Mine, Key("Мои города")),
        (Self::Company, Key("Моя компания")),
    ];
}

pub fn contents(country: &Country, game: &Game, (tab, page): (Tab, usize)) -> Contents {
    let tabs = Tab::ALL.iter().map(|&(t, name)| {
        let tone = Tone::chosen(t == tab);
        (name.to_string(), Action::News(t, 0), tone)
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
        out.push(Line::Text(item.text.clone().to_string()));
    }
    if count == 0 {
        out.push(Line::Note(tr!("Пока новостей нет.")));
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
        out.push(Line::Note(tr!(
            "Здесь появятся ивенты вашей компании и чем они закончились."
        )));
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
            By::Player => tr!("Ваш ответ"),
            By::Chance => tr!("Выбрано случайно"),
            By::Managers => tr!("Решил управляющий делами"),
            By::Staff => tr!("Решил кадровик"),
        };
        out.push(Line::Text(super::pair(how, solved.choice().label)));
        let change = event::changes(solved.reputation, solved.money, solved.outcome());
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
            Box::new(Line::Title(tr!(
                "Репутация {reputation} из 100",
                reputation = num(affairs.reputation.floor(), 0)
            ))),
        ),
        Line::Text(tr!("Сейчас {grade}", grade = affairs.grade())),
    ];
    if affairs.demand() < 1.0 {
        let mut text = tr!(
            "Покупателей тянет к вам слабее на {demand}%, оптовая цена ниже на {wholesale}%",
            demand = percent(affairs.demand()),
            wholesale = percent(affairs.wholesale())
        );
        if affairs.loan() > 0.0 {
            text += &tr!(", кредиты дороже на 1%");
        }
        out.push(Line::Bad(text));
        out.push(Line::Note(tr!(
            "Восстанавливается на {points} в месяц.",
            points = num(RECOVERY * 30.0, 0)
        )));
    } else {
        out.push(Line::Good(tr!("Покупатели и банки вам доверяют")));
    }
    let chance = world.event_chance(country, game.player) * 100.0;
    let chance = num(chance, 1).comma().short();
    out.push(Line::Note(tr!(
        "Шанс ивента компании сегодня: {chance}%. У АО он выше: крупных чаще проверяют.",
        chance
    )));
    if !affairs.open.is_empty() {
        out.push(Line::Heading(tr!("Ждут ответа")));
        for open in &affairs.open {
            let left = open.deadline().saturating_sub(world.cities.day);
            let show = Action::Event(event::Deed::Show(open.id));
            out.push(Line::Entry(
                format!("{} · {}", open.event.def().name, event::days(left)),
                vec![(tr!("Открыть"), show, Tone::Go)],
            ));
        }
        out.push(Line::Note(tr!(
            "Через {time} после начала ответ выберется случайно.",
            time = event::days(DEADLINE)
        )));
    }
    out.push(Line::Heading(tr!("Менеджеры")));
    let team = &company.managers;
    let hired = Role::ALL.iter().filter(|&&r| team.get(r).is_some()).count();
    out.push(Line::Note(match hired {
        0 => tr!("Мелкие ивенты, закупки, цены, зарплаты и перевозки можно поручить им."),
        n => tr!("Нанято {hired} из {total}.", hired = n, total = Role::COUNT),
    }));
    out.push(Line::Button(
        tr!("Открыть окно «Менеджеры»"),
        Action::Toggle(super::Kind::Managers),
        Tone::Template,
    ));
    out.push(Line::Heading(tr!("Сейчас действует")));
    let own = super::cities::buildings(country, game);
    let near = |c: &&Campaign| c.city.is_none_or(|city| own[city.index()] > 0);
    let (ours, others): (Vec<_>, Vec<_>) = world.cities.campaigns.iter().partition(near);
    if ours.is_empty() {
        out.push(Line::Note(tr!(
            "В стране и в ваших городах всё как обычно."
        )));
    }
    out.extend(ours.into_iter().map(|c| campaign_line(country, game, c)));
    if !others.is_empty() {
        out.push(Line::Heading(tr!("В других городах")));
        out.extend(others.into_iter().map(|c| campaign_line(country, game, c)));
    }
    out
}

/// Действующая мера одной строкой.
pub fn campaign_line(country: &Country, game: &Game, campaign: &Campaign) -> Line {
    let def = campaign.kind.def();
    let place = campaign.city.map_or(tr!("Вся страна"), |c| {
        country.city(c).name.to_string()
    });
    let left = campaign.until.saturating_sub(game.world.cities.day);
    let text = tr!(
        "{place}: {campaign}. {effect}, ещё {time}",
        place,
        campaign = def.name.to_lowercase(),
        effect = capital(&campaign.effect_text().to_string()),
        time = event::days(left)
    );
    if def.good {
        Line::Good(text)
    } else {
        Line::Bad(text)
    }
}
