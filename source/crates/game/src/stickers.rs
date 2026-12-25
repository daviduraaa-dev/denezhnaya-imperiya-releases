//! Стикеры: рисованные значки городов, корпораций и окон.
//!
//! Все лежат на одном листе `ui/stickers.png` (рисует `tools/stickers/sheet.mjs`), поэтому
//! интерфейс не переключает картинки. Достаточно повесить [`Sticker`] на узел с размером.

use bevy::prelude::*;
use di_core::{
    country::Profile,
    finance::{Npc, Stock},
};

/// Порядок — как у клеток листа.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
#[require(Pickable = Pickable::IGNORE)]
pub enum Sticker {
    Wheat,
    Factory,
    Pickaxe,
    Tree,
    Anchor,
    Beach,
    Towers,
    Oil,
    Steel,
    Bread,
    Car,
    Radio,
    Pill,
    Bricks,
    Cart,
    Truck,
    Bank,
    City,
    Chart,
    Briefcase,
    Bond,
    Coin,
    Office,
    Money,
}

/// Клетка листа, точек.
const CELL: f32 = 128.0;
const COLUMNS: u8 = 6;

impl Sticker {
    fn rect(self) -> Rect {
        let index = self as u8;
        let at = Vec2::new(f32::from(index % COLUMNS), f32::from(index / COLUMNS)) * CELL;
        Rect::from_corners(at, at + CELL)
    }

    pub fn profile(profile: Profile) -> Self {
        match profile {
            Profile::Agro => Self::Wheat,
            Profile::Industrial => Self::Factory,
            Profile::Mining => Self::Pickaxe,
            Profile::Timber => Self::Tree,
            Profile::Port => Self::Anchor,
            Profile::Resort => Self::Beach,
            Profile::Business => Self::Towers,
        }
    }

    pub fn stock(stock: Stock) -> Self {
        let Stock::Npc(npc) = stock else {
            return Self::Office;
        };
        match npc {
            Npc::Food => Self::Bread,
            Npc::Oil => Self::Oil,
            Npc::Steel => Self::Steel,
            Npc::Radio => Self::Radio,
            Npc::Cars => Self::Car,
            Npc::Pharma => Self::Pill,
            Npc::Materials => Self::Bricks,
            Npc::Retail => Self::Cart,
            Npc::Transport => Self::Truck,
            Npc::Bank => Self::Bank,
        }
    }

    /// Стикер в строке окна.
    pub fn sized(self, size: f32) -> impl Bundle {
        let node = Node {
            width: px(size),
            height: px(size),
            flex_shrink: 0.,
            ..default()
        };
        (self, node)
    }
}

#[derive(Resource)]
struct Sheet(Handle<Image>);

pub struct StickersPlugin;

impl Plugin for StickersPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PreStartup, load).add_observer(paint);
    }
}

fn load(mut commands: Commands, assets: Res<AssetServer>) {
    commands.insert_resource(Sheet(assets.load("ui/stickers.png")));
}

fn paint(
    added: On<Add<Sticker>>,
    stickers: Query<&Sticker>,
    sheet: Res<Sheet>,
    mut commands: Commands,
) {
    if let Ok(sticker) = stickers.get(added.entity) {
        commands.entity(added.entity).insert(ImageNode {
            image: sheet.0.clone(),
            rect: Some(sticker.rect()),
            ..default()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Размер листа из заголовка PNG: последняя клетка перечисления — последняя на листе.
    #[test]
    fn the_sheet_has_every_sticker() {
        let png = include_bytes!("../../../assets/ui/stickers.png");
        let side = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as f32;
        assert_eq!(Sticker::Money.rect().max, Vec2::new(side(16), side(20)));
        assert_eq!(Sticker::Oil.rect().min, Vec2::new(CELL, CELL));
    }
}
