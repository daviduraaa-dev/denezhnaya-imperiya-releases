//! Недвижимость в окне «Бизнес» (`PropertyPanel.lua`): заселённость, спрос, аренда, доход и окупаемость,
//! этажи, продажа квартир и всего здания.

use bevy::color::Color;
use di_core::{
    Building, Command, Country, Game, Property, company::OwnedBuilding, config::MALL_BONUS,
    economy::SaleDemand, rules,
};
use di_lang::{Key, num, percent, tr};

use super::Line;
use super::business::{Deed, Link, State, button, careful, count, item, name, place, titled};
use crate::lines::money;
use crate::lines::{Field, GREEN, PINK, Tone};
use crate::stickers::Sticker;

pub fn contents(country: &Country, game: &Game, b: &OwnedBuilding, state: &State) -> Vec<Line> {
    let def = b.kind.def();
    let (Some(kind), Some(site)) = (def.property, country.site(b.plot)) else {
        return Vec::new();
    };
    let property = kind.def();
    let space = rules::property_space(kind, b.floors);
    let rentable = space.saturating_sub(b.sold);
    let occupied = b.occupied.floor();
    let market = rules::market_rent(kind, &site);
    let share = if rentable > 0 {
        (occupied / f64::from(rentable) * 100.0).round()
    } else {
        0.0
    };
    let income = b.estate.income * 30.0;
    let upkeep = def.upkeep * 30.0;
    let net = income - upkeep;
    let tint = |good: bool| if good { GREEN } else { PINK };
    let price_label = property.price_label.unwrap_or(Key("Аренда в месяц"));
    let mut out = vec![
        Line::Hero(
            "property",
            [
                place(country, b).to_uppercase(),
                name(b),
                tr!(
                    "Этажей {floors} из {max}",
                    floors = b.floors,
                    max = property.max_floors
                ),
            ],
        ),
        Line::Tiles(vec![
            (
                percent(share / 100.0, 0).to_string(),
                tr!("занято: {occupied} из {total}", occupied, total = rentable),
                if share >= 40.0 {
                    tint(share >= 80.0)
                } else {
                    PINK
                },
            ),
            (money(b.rent), price_label.to_lowercase(), Color::WHITE),
            (money(net), tr!("чистыми в месяц"), tint(net >= 0.0)),
        ]),
        titled(Sticker::Office, tr!("Заселённость")),
    ];
    let sold = match b.sold {
        0 => String::new(),
        n => tr!(", продано {count}", count = n),
    };
    out.push(Line::Text(tr!(
        "Всего {unit}: {space}{sold} · занято стремится к {target}",
        unit = property.unit,
        space,
        sold,
        target = num(b.estate.target.round(), 0)
    )));
    if b.estate.pool > 0.0 {
        out.push(Line::Note(tr!(
            "Городу нужно {unit}: {needed} · все предлагают: {offered}",
            unit = property.unit,
            needed = count(b.estate.pool),
            offered = count(b.estate.offered)
        )));
    }
    let bonus = if kind == Property::Mall {
        let more = (MALL_BONUS - 1.0) * 100.0;
        tr!(
            " · магазинам рядом +{more}% покупателей",
            more = num(more, 0)
        )
    } else {
        String::new()
    };
    let location = rules::property_location(kind, &site);
    out.push(Line::Note(tr!(
        "Место: ×{location} (район и соседи){bonus}",
        location = num(location, 2),
        bonus
    )));

    out.push(titled(Sticker::Money, price_label));
    let accept = rules::rent_acceptance(b.rent, market) * 100.0;
    out.push(Line::Field {
        label: tr!("Ваша цена, $:"),
        field: Field::Rent(b.id),
        value: num(b.rent, 0).to_string(),
        presets: vec![item(
            tr!("Рыночная {price}", price = money(market)),
            Deed::Send(Command::SetRent(b.id, market)),
            Tone::chosen(b.rent == market),
        )],
    });
    out.push(Line::Note(tr!(
        "На такую цену согласны {accept}% желающих. Можно от 20 до 500% рыночной.",
        accept = num(accept.floor(), 0)
    )));

    out.push(titled(Sticker::Coin, tr!("Деньги")));
    out.push(Line::Text(tr!(
        "Доход {income} · содержание {upkeep} в месяц",
        income = money(income),
        upkeep = money(upkeep)
    )));
    let invested = b.kind.invested(b.floors) + site.plot.price;
    let back = if net > 0.0 {
        tr!(
            "окупится за {months} мес.",
            months = num((invested / net).ceil(), 0)
        )
    } else {
        tr!("пока не окупается")
    };
    out.push(Line::Text(tr!(
        "Вложено {sum} · {payback}",
        sum = money(invested),
        payback = back
    )));

    let demand = game.world.sale_demand(country, b);
    if let Some(demand) = &demand {
        out.extend(sale(demand));
    }
    let (sells, buyers) = demand.map_or((false, 0), |d| (d.enough(), d.homes));

    out.push(titled(Sticker::Bricks, tr!("Действия")));
    if b.floors < property.max_floors {
        let plan = rules::materials_plan(country, game.company(), kind, site.city_id, 1);
        out.push(button(
            tr!(
                "Надстроить этаж (+{count} {unit}) — {cost}\n{note}",
                count = property.per_floor,
                unit = property.unit,
                cost = money(property.floor_cost + plan.cost),
                note = plan.note()
            ),
            Deed::Send(Command::AddFloor(b.id)),
            Tone::Go,
        ));
    }
    if b.kind == Building::Housing {
        let free = rentable.saturating_sub(occupied as u32);
        let price = rules::apartment_price(&site);
        let one = money(price);
        out.push(Line::Text(tr!(
            "Свободных квартир: {free} · цена квартиры {price} · покупателей: {buyers}",
            free,
            price = one,
            buyers
        )));
        let most = free.min(buyers);
        let mut lots = vec![1, 5, most];
        lots.retain(|&n| n > 0 && n <= most);
        lots.dedup();
        let sell = lots.iter().map(|&n| {
            let price = money(f64::from(n) * price);
            let words = if n == free && n > 1 {
                tr!("Все {count} за {price}", count = n, price)
            } else {
                tr!("Продать {count} за {price}", count = n, price)
            };
            item(
                words,
                Deed::Send(Command::SellUnits(b.id, n)),
                Tone::Template,
            )
        });
        if !lots.is_empty() {
            out.push(Line::Row(sell.collect()));
        }
    }
    out.push(button(
        tr!("Взять ипотеку под это здание"),
        Deed::Go(Link::Mortgage(b.id)),
        Tone::Plain,
    ));
    if !sells {
        return out;
    }
    let value = money(rules::property_value(b.kind, b.floors, b.occupied, b.rent));
    out.push(careful(
        state,
        tr!("Продать здание городу за {price}", price = value),
        tr!("Точно продать? Нажмите ещё раз"),
        Command::SellBuilding(b.id),
    ));
    out
}

/// Спрос на покупку: есть ли покупатель и из чего сложилось число.
fn sale(demand: &SaleDemand) -> Vec<Line> {
    let mark = |points: f64, text: String| {
        let line = format!("{} · {text}", num(points, 0).plus());
        if points < 0.0 {
            Line::Bad(line)
        } else {
            Line::Good(line)
        }
    };
    let (rate, bank) = demand.mortgage;
    let bank = match bank {
        Some(cells) => tr!("банк рядом, клеток до него {distance}", distance = cells),
        None => tr!("частного банка рядом нет, в государственном"),
    };
    let (jobless, works) = demand.work;
    let services = demand.services.iter();
    let mut services: Vec<_> = services.map(|k| k.def().name.to_lowercase()).collect();
    if demand.parks > 0 {
        services.push(tr!("скверов {count}", count = demand.parks));
    }
    if services.is_empty() {
        services.push(tr!("рядом ничего нет"));
    }
    let [mortgage, work, near, birth, place] = demand.points;
    let score = demand.score.floor();
    vec![
        titled(Sticker::City, tr!("Спрос на покупку")),
        if demand.enough() {
            Line::Good(tr!(
                "Спрос {score} из 100: покупатель есть",
                score = num(score, 0)
            ))
        } else {
            let need = SaleDemand::ENOUGH;
            Line::Bad(tr!(
                "Спрос {score} из 100: покупателя нет, нужно {need}",
                score = num(score, 0),
                need = num(need, 0)
            ))
        },
        mark(
            mortgage,
            tr!("Ипотека {rate}%: {bank}", rate = num(rate * 100.0, 1), bank),
        ),
        mark(
            work,
            tr!(
                "Работа: безработица {share}%, предприятий рядом {count}",
                share = num(jobless * 100.0, 1),
                count = works
            ),
        ),
        mark(
            near,
            tr!("Инфраструктура: {places}", places = services.join(", ")),
        ),
        mark(
            birth,
            tr!(
                "Рождаемость {share}% в год: медицина, работа, выплаты семьям",
                share = num(demand.birth * 100.0, 2)
            ),
        ),
        mark(
            place,
            tr!("Район: ×{location}", location = num(demand.location, 2)),
        ),
        Line::Note(tr!(
            "Спрос поднимут банк с недорогой ипотекой, магазины, аптека, клиника, академия и \
             рабочие места рядом."
        )),
    ]
}
