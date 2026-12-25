//! Окошко «Разведка недр» у кнопок слева: условия, цена, место поиска и ответ экономики.
//! Поиск идёт вокруг персонажа, поэтому видно, где он стоит. Все проверки — в `core`.

use bevy::prelude::*;
use di_core::{
    Country, Game, Stat,
    character::{prospect_chance, prospect_radius},
    command::Location,
    config::{PROSPECT_COST, PROSPECT_ENERGY},
    format::money,
};

use super::{Action, LEFT, Line, TOP, Windows};
use crate::city::{GameCountry, simulation::Current};
use crate::lines::{self, Live, Shown, Tone};
use crate::widgets::{UiFont, card, card_node};

#[derive(Default)]
pub struct State {
    pub open: bool,
    /// Последний ответ экономики на разведку.
    pub reply: Option<Result<String, String>>,
}

pub fn contents(country: &Country, game: &Game, state: &State) -> Vec<Line> {
    let company = game.company();
    let level = company.stats.get(Stat::Intellect);
    let mut out = vec![
        Line::Title("Разведка недр".into()),
        Line::Note(format!(
            "Ищет скрытую руду вокруг персонажа. Радиус {} м, шанс {:.0}% — растут с «Интеллектом».",
            prospect_radius(level),
            prospect_chance(level) * 100.0
        )),
        Line::Text(format!(
            "Одна попытка: {} и {PROSPECT_ENERGY} энергии (есть {:.0})",
            money(PROSPECT_COST),
            company.energy.floor()
        )),
    ];
    if let Location::Street { city, x, z } = game.location {
        let town = country.city(city);
        let site = town.plot_under(x, z).and_then(|p| country.site(p));
        let zone = site.map_or("", |s| s.plot.zone.def().name);
        out.push(Line::Text(format!("Персонаж: {} · {zone}", town.name)));
    }
    match game.can_prospect(country) {
        Ok(()) => out.push(Line::Button(
            format!("Искать руду — {}", money(PROSPECT_COST)),
            Action::Prospect,
            Tone::Go,
        )),
        Err(why) => out.push(Line::Bad(format!("Недоступно. {why}"))),
    }
    match &state.reply {
        Some(Ok(t)) => out.push(Line::Good(t.clone())),
        Some(Err(t)) => out.push(Line::Bad(format!("Не вышло: {t}"))),
        None => {}
    }
    out.push(Line::Note(
        "Известные залежи — на карте (M), слой «Недра».".into(),
    ));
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
