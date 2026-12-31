//! Рабочий дух в окнах «Бизнес» и «Сводки»: шкала, причины и поступки. Правила — в `di_core::spirit`.

use bevy::color::Color;
use di_core::{
    Command, Country, Game,
    affairs::capital,
    company::OwnedBuilding,
    managers::{Limit, Role},
    spirit::{self, BASE, Deed, HIGH, LOW},
};
use di_lang::{num, percent, tr};

use super::{Action, Line, business, event, managers};
use crate::lines::{GREEN, PINK, Tone, money};
use crate::stickers::Sticker;

/// Предприятий с низким духом в общем списке.
const WORST: usize = 6;

fn color(value: f64) -> Color {
    match value {
        x if x < LOW => PINK,
        x if x >= HIGH => GREEN,
        _ => Color::WHITE,
    }
}

/// Нужна ли предприятию помощь.
pub fn is_low(b: &OwnedBuilding) -> bool {
    b.has_spirit() && (b.spirit.value < LOW || b.spirit.strike > 0)
}

/// Дух одним предложением: `28 из 100, низкий`.
fn state(b: &OwnedBuilding) -> String {
    match b.spirit.strike {
        0 => tr!(
            "{spirit} из 100, {grade}",
            spirit = num(b.spirit.value.floor(), 0),
            grade = spirit::grade(b.spirit.value)
        ),
        left => tr!("забастовка, ещё {time}", time = event::days(left)),
    }
}

/// Строка о духе предприятия для сводки.
pub fn line(b: &OwnedBuilding) -> Option<Line> {
    let text = super::pair(tr!("Рабочий дух"), state(b));
    b.has_spirit().then(|| match is_low(b) {
        true => Line::Bad(text),
        false => Line::Text(text),
    })
}

/// Приписка к предприятию в списке.
pub fn note(b: &OwnedBuilding) -> Option<String> {
    b.has_spirit().then(|| match b.spirit.strike {
        0 => tr!("дух {spirit}", spirit = num(b.spirit.value.floor(), 0)),
        _ => tr!("забастовка"),
    })
}

/// Где дух низкий: худшие первыми.
pub fn overview(out: &mut Vec<Line>, game: &Game) {
    let all = game.company().buildings.iter();
    let staffed: Vec<_> = all.filter(|b| b.has_spirit()).collect();
    if staffed.is_empty() {
        return;
    }
    out.push(business::titled(Sticker::Office, tr!("Рабочий дух")));
    let sum: f64 = staffed.iter().map(|b| b.spirit.value).sum();
    let mean = num((sum / staffed.len() as f64).floor(), 0);
    out.push(Line::Text(tr!("В среднем {spirit} из 100", spirit = mean)));
    let mut low: Vec<_> = staffed.into_iter().filter(|b| is_low(b)).collect();
    low.sort_by(|a, b| {
        let strike = (b.spirit.strike > 0).cmp(&(a.spirit.strike > 0));
        strike.then(a.spirit.value.total_cmp(&b.spirit.value))
    });
    if low.is_empty() {
        out.push(Line::Note(tr!("Низкого духа нет ни на одном предприятии.")));
        return;
    }
    out.push(Line::Bad(tr!(
        "Низкий дух, предприятий: {count}",
        count = low.len()
    )));
    for b in low.iter().take(WORST) {
        out.push(Line::Entry(
            super::pair(business::name(b), state(b)),
            vec![(
                tr!("Открыть"),
                Action::Manager(managers::Deed::Building(b.id)),
                Tone::Plain,
            )],
        ));
    }
}

/// Раздел предприятия: шкала, из чего она сложилась и что можно сделать.
pub fn section(out: &mut Vec<Line>, country: &Country, game: &Game, b: &OwnedBuilding) {
    let Some(city) = country.city_of(b.plot).filter(|_| b.has_spirit()) else {
        return;
    };
    let (company, wage) = (game.company(), game.world.cities.get(city).wage);
    let (spirit, target) = (&b.spirit, company.spirit_target(b, wage));
    let value = spirit.value;
    out.push(business::titled(Sticker::Office, tr!("Рабочий дух")));
    let pace = spirit.pace();
    out.push(Line::Tiles(vec![
        (
            tr!("{spirit} из 100", spirit = num(value.floor(), 0)),
            spirit::grade(value).to_string(),
            color(value),
        ),
        (
            percent(pace, 0).to_string(),
            tr!("скорость работы"),
            match pace {
                x if x < 0.995 => PINK,
                x if x > 1.005 => GREEN,
                _ => Color::WHITE,
            },
        ),
    ]));
    out.push(Line::Scale(value.floor() as u8, color(value)));
    if spirit.strike > 0 {
        out.push(Line::Bad(tr!(
            "Забастовка: предприятие стоит, зарплату не платят. Кончится сама через {time}.",
            time = event::days(spirit.strike)
        )));
    }
    if let Some(open) = company.affairs.open.iter().find(|o| spirit.waits(o.id)) {
        let show = Action::Event(event::Deed::Show(open.id));
        out.push(Line::Button(
            tr!("Ответить: {event}", event = open.event.def().name),
            show,
            Tone::Danger,
        ));
    }
    if spirit.mode == spirit::Mode::DayOff {
        out.push(Line::Note(tr!("Завтра выходной: предприятие не работает.")));
    }
    if spirit.mode == spirit::Mode::Record {
        out.push(Line::Good(tr!("Завтра смена идёт на рекорд!")));
    }
    for (reason, points) in company.spirit_reasons(b, wage) {
        let text = format!(
            "{} {}",
            capital(&reason.name(points).to_string()),
            num(points, 0).plus().minus()
        );
        out.push(if points < 0.0 {
            Line::Bad(text)
        } else {
            Line::Good(text)
        });
    }
    out.push(Line::Note(tr!(
        "Основа {base}, вместе с причинами цель — {target}. К ней дух понемногу идёт каждый день.",
        base = num(BASE, 0),
        target = num(target.round(), 0)
    )));
    // причина на все поступки одна — и строка одна
    let closed = spirit.strike > 0 || b.staff() <= 0.0;
    if closed && let Err(reason) = spirit::deed_ready(b, Deed::Bonus, wage) {
        out.push(Line::Note(reason.to_string()));
    }
    for &deed in Deed::ALL.iter().filter(|_| !closed) {
        let def = deed.def();
        match spirit::deed_ready(b, deed, wage) {
            Ok(cost) => {
                let price = if cost > 0.0 {
                    money(cost)
                } else {
                    tr!("бесплатно")
                };
                let label = tr!(
                    "{deed} — {price}\nдух сразу +{now}, его цель +{points}, тает за {time}. {note}",
                    deed = def.name,
                    price,
                    now = num(spirit.at_once(deed), 0),
                    points = num(spirit.gain(deed), 0),
                    time = event::days(def.days),
                    note = def.note
                );
                let send = business::Deed::Send(Command::Encourage(b.id, deed));
                out.push(business::button(label, send, Tone::Plain));
            }
            Err(reason) => out.push(Line::Note(super::pair(def.name, reason))),
        }
    }
    let team = &company.managers;
    out.push(Line::Note(if team.get(Role::Staff).is_none() {
        tr!("Кадровик из окна «Менеджеры» может следить за духом сам.")
    } else if team.limit(Limit::Spirit) > 0.0 {
        tr!(
            "За духом следит кадровик: в этом месяце потратил {spent} из {limit}.",
            spent = money(team.spirit_spent()),
            limit = money(team.limit(Limit::Spirit))
        )
    } else {
        tr!("Кадровик не следит за духом: вы не дали ему на это денег.")
    }));
}
