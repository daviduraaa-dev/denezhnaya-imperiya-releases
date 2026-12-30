//! Окошко «Разведка недр» у кнопок слева: условия, цена, место поиска и ответ экономики.
//! Поиск идёт вокруг персонажа, поэтому видно, где он стоит. Все проверки — в `core`.

use bevy::prelude::*;
use di_core::{
    Country, Game, Stat,
    character::{prospect_chance, prospect_radius},
    command::Location,
    config::{PROSPECT_COST, PROSPECT_ENERGY},
};
use di_lang::{Key, num, tr};

use super::{Action, LEFT, Line, TOP, Windows};
use crate::city::{GameCountry, simulation::Current};
use crate::lines::money;
use crate::lines::{self, Live, Shown, Tone};
use crate::widgets::{UiFont, card, card_node};

#[derive(Default)]
pub struct State {
    pub open: bool,
    /// Последний ответ экономики на разведку.
    pub reply: Option<di_core::finance::Reply>,
}

pub fn contents(country: &Country, game: &Game, state: &State) -> Vec<Line> {
    let company = game.company();
    let level = company.stats.get(Stat::Intellect);
    let mut out = vec![
        Line::Title(tr!("Разведка недр")),
        Line::Note(tr!(
            "Ищет скрытую руду вокруг персонажа. Радиус {radius} м, шанс {chance}% — растут с «Интеллектом».",
            radius = prospect_radius(level),
            chance = num(prospect_chance(level) * 100.0, 0)
        )),
        Line::Text(tr!(
            "Одна попытка: {cost} и {spent} энергии (есть {energy})",
            cost = money(PROSPECT_COST),
            spent = PROSPECT_ENERGY,
            energy = num(company.energy.floor(), 0)
        )),
    ];
    if let Location::Street { city, x, z } = game.location {
        let town = country.city(city);
        let site = town.plot_under(x, z).and_then(|p| country.site(p));
        let zone = site.map_or(Key(""), |s| s.plot.zone.def().name);
        out.push(Line::Text(tr!(
            "Персонаж: {city} · {zone}",
            city = &town.name,
            zone
        )));
    }
    match game.can_prospect(country) {
        Ok(()) => out.push(Line::Button(
            tr!("Искать руду — {cost}", cost = money(PROSPECT_COST)),
            Action::Prospect,
            Tone::Go,
        )),
        Err(why) => out.push(Line::Bad(tr!("Недоступно. {reason}", reason = why))),
    }
    match &state.reply {
        Some(Ok(t)) => out.push(Line::Good(t.into())),
        Some(Err(t)) => out.push(Line::Bad(tr!("Не вышло: {reason}", reason = t))),
        None => {}
    }
    out.push(Line::Note(tr!(
        "Известные залежи — на карте (M), слой «Недра»."
    )));
    out
}

#[derive(Component)]
pub(super) struct Root;

pub(super) fn spawn(mut commands: Commands) {
    commands.spawn((
        Root,
        card(),
        // под большими окнами
        GlobalZIndex(12),
        Visibility::Hidden,
        Node {
            left: px(LEFT),
            top: px(TOP + 48.0),
            width: px(370),
            ..card_node()
        },
    ));
}

#[allow(clippy::too_many_arguments)]
pub(super) fn refresh(
    mut commands: Commands,
    windows: Res<Windows>,
    current: Res<Current>,
    country: Option<Res<GameCountry>>,
    font: Option<Res<UiFont>>,
    root: Single<(Entity, &mut Visibility), With<Root>>,
    mut shown: Local<Shown<Action>>,
    mut live: Live<Action>,
) {
    let (root, mut visibility) = root.into_inner();
    let (true, Some(snapshot), Some(country), Some(font)) =
        (windows.prospect.open, &current.0, country, font)
    else {
        visibility.set_if_neq(Visibility::Hidden);
        return;
    };
    if *visibility != Visibility::Hidden
        && !current.is_changed()
        && !windows.is_changed()
        && !live.due()
    {
        return;
    }
    visibility.set_if_neq(Visibility::Inherited);
    let lines = contents(&country.0, &snapshot.game, &windows.prospect);
    lines::draw(&mut commands, root, &font.0, lines, &mut shown, &mut live);
}
