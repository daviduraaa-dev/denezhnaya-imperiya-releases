//! Недвижимость в окне «Бизнес» (`PropertyPanel.lua`): заселённость, спрос, аренда, доход и окупаемость,
//! этажи, продажа квартир и всего здания.

use bevy::color::Color;
use di_core::{
    Building, Command, Country, Game, Property, company::OwnedBuilding, config::MALL_BONUS,
    economy::SaleDemand, format::money, rules,
};

use super::Line;
use super::business::{Deed, Link, State, button, careful, count, item, name, place, titled};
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
    let price_label = property.price_label.unwrap_or("Аренда в месяц");
    let mut out = vec![
        Line::Hero(
            "property",
            [
                place(country, b).to_uppercase(),
                name(b),
                format!("Этажей {} из {}", b.floors, property.max_floors),
            ],
        ),
        Line::Tiles(vec![
            (
                format!("{share:.0}%"),
                format!("занято: {occupied} из {rentable}"),
                if share >= 40.0 {
                    tint(share >= 80.0)
                } else {
                    PINK
                },
            ),
            (money(b.rent), price_label.to_lowercase(), Color::WHITE),
            (money(net), "чистыми в месяц".into(), tint(net >= 0.0)),
        ]),
        titled(Sticker::Office, "Заселённость"),
    ];
    let sold = match b.sold {
        0 => String::new(),
        n => format!(", продано {n}"),
    };
    out.push(Line::Text(format!(
        "Всего {}: {space}{sold} · занято стремится к {:.0}",
        property.unit,
        b.estate.target.round()
    )));
    if b.estate.pool > 0.0 {
        out.push(Line::Note(format!(
            "Городу нужно {}: {} · все предлагают: {}",
            property.unit,
            count(b.estate.pool),
            count(b.estate.offered)
        )));
    }
    let bonus = if kind == Property::Mall {
        let more = (MALL_BONUS - 1.0) * 100.0;
        format!(" · магазинам рядом +{more:.0}% покупателей")
    } else {
        String::new()
    };
    let location = rules::property_location(kind, &site);
    out.push(Line::Note(format!(
        "Место: ×{location:.2} (район и соседи){bonus}"
    )));

    out.push(titled(Sticker::Money, price_label));
    let accept = rules::rent_acceptance(b.rent, market) * 100.0;
    out.push(Line::Field {
        label: "Ваша цена, $:".into(),
        field: Field::Rent(b.id),
        value: format!("{:.0}", b.rent),
        presets: vec![item(
            format!("Рыночная {}", money(market)),
            Deed::Send(Command::SetRent(b.id, market)),
            Tone::chosen(b.rent == market),
        )],
    });
    out.push(Line::Note(format!(
        "На такую цену согласны {:.0}% желающих. Можно от 20 до 500% рыночной.",
        accept.floor()
    )));

    out.push(titled(Sticker::Coin, "Деньги"));
    out.push(Line::Text(format!(
        "Доход {} · содержание {} в месяц",
        money(income),
        money(upkeep)
    )));
    let invested = b.kind.invested(b.floors) + site.plot.price;
    let back = if net > 0.0 {
        format!("окупится за {:.0} мес.", (invested / net).ceil())
    } else {
        "пока не окупается".into()
    };
    out.push(Line::Text(format!("Вложено {} · {back}", money(invested))));

    let demand = game.world.sale_demand(country, b);
    if let Some(demand) = &demand {
        out.extend(sale(demand));
    }
    let (sells, buyers) = demand.map_or((false, 0), |d| (d.enough(), d.homes));

    out.push(titled(Sticker::Bricks, "Действия"));
    if b.floors < property.max_floors {
        let plan = rules::materials_plan(country, game.company(), kind, site.city_id, 1);
        out.push(button(
            format!(
                "Надстроить этаж (+{} {}) — {}\n{}",
                property.per_floor,
                property.unit,
                money(property.floor_cost + plan.cost),
                plan.note()
            ),
            Deed::Send(Command::AddFloor(b.id)),
            Tone::Go,
        ));
    }
    if b.kind == Building::Housing {
        let free = rentable.saturating_sub(occupied as u32);
        let price = rules::apartment_price(&site);
        let one = money(price);
        out.push(Line::Text(format!(
            "Свободных квартир: {free} · цена квартиры {one} · покупателей: {buyers}"
        )));
        let most = free.min(buyers);
        let mut lots = vec![1, 5, most];
        lots.retain(|&n| n > 0 && n <= most);
        lots.dedup();
        let sell = lots.iter().map(|&n| {
            let words = if n == free && n > 1 {
                format!("Все {n} за ")
            } else {
                format!("Продать {n} за ")
            };
            item(
                words + &money(f64::from(n) * price),
                Deed::Send(Command::SellUnits(b.id, n)),
                Tone::Template,
            )
        });
        if !lots.is_empty() {
            out.push(Line::Row(sell.collect()));
        }
    }
    out.push(button(
        "Взять ипотеку под это здание",
        Deed::Go(Link::Mortgage(b.id)),
        Tone::Plain,
    ));
    if !sells {
        return out;
    }
    let value = money(rules::property_value(b.kind, b.floors, b.occupied, b.rent));
    out.push(careful(
        state,
        format!("Продать здание городу за {value}"),
        "Точно продать? Нажмите ещё раз",
        Command::SellBuilding(b.id),
    ));
    out
}

/// Спрос на покупку: есть ли покупатель и из чего сложилось число.
fn sale(demand: &SaleDemand) -> Vec<Line> {
    let mark = |points: f64, text: String| {
        let line = format!("{points:+.0} · {text}");
        if points < 0.0 {
            Line::Bad(line)
        } else {
            Line::Good(line)
        }
    };
    let (rate, bank) = demand.mortgage;
    let bank = match bank {
        Some(cells) => format!("банк рядом, клеток до него {cells}"),
        None => "частного банка рядом нет, в государственном".into(),
    };
    let (jobless, works) = demand.work;
    let services = demand.services.iter();
    let mut services: Vec<_> = services.map(|k| k.def().name.to_lowercase()).collect();
    if demand.parks > 0 {
        services.push(format!("скверов {}", demand.parks));
    }
    if services.is_empty() {
        services.push("рядом ничего нет".into());
    }
    let [mortgage, work, near, birth, place] = demand.points;
    let score = demand.score.floor();
    vec![
        titled(Sticker::City, "Спрос на покупку"),
        if demand.enough() {
            Line::Good(format!("Спрос {score:.0} из 100: покупатель есть"))
        } else {
            let need = SaleDemand::ENOUGH;
            Line::Bad(format!(
                "Спрос {score:.0} из 100: покупателя нет, нужно {need:.0}"
            ))
        },
        mark(mortgage, format!("Ипотека {:.1}%: {bank}", rate * 100.0)),
        mark(
            work,
            format!(
                "Работа: безработица {:.1}%, предприятий рядом {works}",
                jobless * 100.0
            ),
        ),
        mark(near, format!("Инфраструктура: {}", services.join(", "))),
        mark(
            birth,
            format!(
                "Рождаемость {:.2}% в год: медицина, работа, выплаты семьям",
                demand.birth * 100.0
            ),
        ),
        mark(place, format!("Район: ×{:.2}", demand.location)),
        Line::Note(
            "Спрос поднимут банк с недорогой ипотекой, магазины, аптека, клиника, академия и \
             рабочие места рядом."
                .into(),
        ),
    ]
}
