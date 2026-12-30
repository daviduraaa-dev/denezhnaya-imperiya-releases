//! Живые надписи на самих моделях: имя компании на неоновой вывеске (`Architect.neonLabel`), бегущая
//! строка хрустального банка и табло котировок в его зале (`Toon.lua`).
//!
//! Все три лежат на одной картинке: её рисует обычный интерфейс Bevy отдельной камерой, но только когда
//! надписи изменились, и камера сразу убирается. На модели картинку кладёт поверхность `Screen` общего
//! материала города, поэтому надпись качается вместе со зданием и не стоит ни одного вызова отрисовки.
//! Где на картинке что лежит — здесь и в `surface.wesl`; менять вместе.

use bevy::{
    camera::{ClearColorConfig, ImageRenderTarget, RenderTarget},
    prelude::*,
    render::render_resource::TextureFormat,
};
use di_core::{
    Building, Game,
    cosmetics::{Decor, Premium, Skin},
    finance::px as cost,
};
use di_game::toon::surface::CityMaterials;
use di_lang::tr;

use super::{PlayerBuildings, simulation::Current};
use crate::{
    widgets::UiFont,
    windows::exchange::{change, stock_name},
};

const SIZE: UVec2 = UVec2::new(2048, 1024);
const NEON: Rect = Rect {
    min: Vec2::ZERO,
    max: Vec2::new(1024.0, 351.0),
};
const BOARD: Rect = Rect {
    min: Vec2::new(1024.0, 0.0),
    max: Vec2::new(2048.0, 455.0),
};
/// Бегущая строка: ряды одинаковых мест, шейдер читает их подряд и по кругу.
const TICKER_TOP: f32 = 512.0;
const TICKER_ROW: f32 = 48.0;
const ROWS: usize = 10;
const IN_ROW: usize = 3;
/// Строк с ценами на табло.
const BOARD_LINES: usize = 9;

const DARK: Color = Color::srgb_u8(14, 16, 24);
const TEXT: Color = Color::srgb_u8(235, 240, 255);
const TITLE: Color = Color::srgb_u8(120, 220, 255);
const UP: Color = Color::srgb_u8(91, 227, 125);
const DOWN: Color = Color::srgb_u8(255, 107, 107);
const PINK: Color = Color::srgb_u8(255, 120, 220);
const NEON_BACK: Color = Color::srgb_u8(28, 26, 40);

/// Не чаще: на быстрой игре дни сменяются несколько раз в секунду.
const EVERY: f32 = 3.0;
/// Кадров на вёрстку и рисование: шрифт давно загружен интерфейсом.
const FRAMES: u32 = 4;

pub struct ScreensPlugin;

impl Plugin for ScreensPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, draw.run_if(resource_exists::<CityMaterials>));
    }
}

pub fn picture() -> Image {
    Image::new_target_texture(SIZE.x, SIZE.y, TextureFormat::Rgba8UnormSrgb, None)
}

/// Бумага: название, цена, изменение за месяц в процентах.
type Quote = (String, String, f64);

#[derive(Debug, PartialEq)]
struct Content {
    name: String,
    quotes: Vec<Quote>,
}

impl Content {
    /// Что сейчас нужно показать: без вывески и хрустального банка картинка не меняется. Первый раз
    /// рисуется всё — пока грузится город, чтобы шрифт и конвейер не задержали кадр посреди игры.
    fn of(buildings: &PlayerBuildings, game: &Game, old: Option<&Self>) -> Self {
        let neon = |b: &&super::PlayerBuilding| b.decor == Some(Decor::Neon);
        let crystal = |b: &super::PlayerBuilding| {
            b.kind == Building::Bank && b.skin == Some(Skin::Premium(Premium::CrystalBank))
        };
        let mut quotes = old.map(|o| o.quotes.clone()).unwrap_or_default();
        if old.is_none() || buildings.0.iter().any(crystal) {
            quotes.clear();
            let listings = &game.world.exchange.listings;
            quotes.extend(listings.iter().map(|(&stock, l)| {
                let percent = (change(&l.history, l.price) * 1000.0).round() / 10.0 + 0.0;
                (stock_name(game, stock), cost(l.price).to_string(), percent)
            }));
            quotes.sort_by(|a, b| a.0.cmp(&b.0));
        }
        let name = match (buildings.0.iter().find(neon), old) {
            (Some(b), _) => b.label.clone(),
            (None, Some(old)) => old.name.clone(),
            (None, None) => game.company().name.clone().to_string(),
        };
        Self { name, quotes }
    }
}

#[derive(Default)]
struct Drawn {
    content: Option<Content>,
    /// Камера и корень вёрстки, пока картинка рисуется.
    busy: Option<([Entity; 2], u32)>,
    since: f32,
    /// Партия изменилась, а картинка ещё не сверена с ней.
    stale: bool,
}

#[allow(clippy::too_many_arguments)]
fn draw(
    mut commands: Commands,
    mut drawn: Local<Drawn>,
    time: Res<Time<Real>>,
    scale: Res<UiScale>,
    materials: Res<CityMaterials>,
    (assets, font): (Res<AssetServer>, Option<Res<UiFont>>),
    buildings: Res<PlayerBuildings>,
    current: Res<Current>,
) {
    drawn.since += time.delta_secs();
    drawn.stale |= buildings.is_changed() || current.is_changed();
    if let Some((entities, left)) = &mut drawn.busy {
        *left -= 1;
        if *left == 0 {
            for entity in *entities {
                commands.entity(entity).despawn();
            }
            drawn.busy = None;
        }
        return;
    }
    let (Some(snapshot), Some(font)) = (&current.0, font) else {
        return;
    };
    // без шрифта надписи вышли бы пустыми; новый облик виден сразу, цены — раз в несколько секунд
    let wait = drawn.since < EVERY && !buildings.is_changed() && drawn.content.is_some();
    if !drawn.stale || wait || !assets.is_loaded(&font.0) {
        return;
    }
    drawn.stale = false;
    let next = Content::of(&buildings, &snapshot.game, drawn.content.as_ref());
    if drawn.content.as_ref() == Some(&next) {
        return;
    }
    let camera = commands
        .spawn((
            Camera2d,
            Camera {
                order: -1,
                clear_color: ClearColorConfig::Custom(DARK),
                ..default()
            },
            // размеры вёрстки — в точках картинки, а не в долях окна
            RenderTarget::Image(ImageRenderTarget {
                handle: materials.screens.clone(),
                scale_factor: 1.0 / scale.0,
            }),
            Msaa::Off,
        ))
        .id();
    let root = commands
        .spawn((
            UiTargetCamera(camera),
            Pickable::IGNORE,
            Node {
                width: percent(100),
                height: percent(100),
                ..default()
            },
        ))
        .with_children(|p| page(p, &next, &font.0))
        .id();
    drawn.busy = Some(([camera, root], FRAMES));
    drawn.since = 0.0;
    drawn.content = Some(next);
}

fn page(p: &mut ChildSpawnerCommands, content: &Content, font: &Handle<Font>) {
    let line = |text: &str, size: f32, color: Color| {
        (
            Text::new(text),
            TextFont::from_font_size(size).with_font(font.clone()),
            TextColor(color),
            TextLayout::default().with_no_wrap(),
        )
    };
    let place = |min: Vec2, size: Vec2| Node {
        position_type: PositionType::Absolute,
        left: px(min.x),
        top: px(min.y),
        width: px(size.x),
        height: px(size.y),
        align_items: AlignItems::Center,
        overflow: Overflow::clip(),
        ..default()
    };
    let sign = Node {
        justify_content: JustifyContent::Center,
        ..place(NEON.min, NEON.size())
    };
    p.spawn((sign, BackgroundColor(NEON_BACK)))
        .with_children(|p| {
            // светлая обводка: та же надпись со сдвигом во все стороны, поверх неё — розовая
            for step in 0..9u8 {
                let shift = match step {
                    8 => Vec2::ZERO,
                    _ => Vec2::from_angle(f32::from(step) * std::f32::consts::FRAC_PI_4) * 5.0,
                };
                let color = if step == 8 {
                    PINK
                } else {
                    Color::srgb(1.0, 0.8, 0.95)
                };
                p.spawn((
                    line(&content.name, fit(&content.name), color),
                    Node {
                        position_type: PositionType::Absolute,
                        ..default()
                    },
                    UiTransform::from_translation(Val2::px(shift.x, shift.y)),
                ));
            }
        });
    let shown = |percent: f64| {
        let color = if percent < 0.0 { DOWN } else { UP };
        (
            di_lang::percent(percent / 100.0, 1)
                .plus()
                .minus()
                .to_string(),
            color,
        )
    };
    for (i, (name, price, percent)) in content.quotes.iter().take(BOARD_LINES).enumerate() {
        let height = BOARD.height() / (BOARD_LINES + 1) as f32;
        let at = BOARD.min + Vec2::new(36.0, height * (i + 1) as f32);
        let (percent, color) = shown(*percent);
        for (x, text, color) in [
            (0.0, name, TEXT),
            (610.0, price, TEXT),
            (810.0, &percent, color),
        ] {
            let width = if x == 0.0 { 590.0 } else { 200.0 };
            p.spawn(place(at + Vec2::X * x, Vec2::new(width, height)))
                .with_child(line(text, 30.0, color));
        }
        if i == 0 {
            let title = place(BOARD.min + Vec2::X * 36.0, Vec2::new(900.0, height));
            p.spawn(title)
                .with_child(line(&tr!("БИРЖА · котировки"), 34.0, TITLE));
        }
    }
    let mut quotes = content.quotes.iter().cycle();
    for row in 0..ROWS {
        let at = Vec2::new(0.0, TICKER_TOP + row as f32 * TICKER_ROW);
        let node = Node {
            justify_content: JustifyContent::SpaceAround,
            ..place(at, Vec2::new(SIZE.x as f32, TICKER_ROW))
        };
        p.spawn(node).with_children(|p| {
            for (name, price, percent) in quotes.by_ref().take(IN_ROW) {
                let (percent, color) = shown(*percent);
                p.spawn(line(&format!("{name}  {price}"), 30.0, TEXT));
                p.spawn(line(&percent, 30.0, color));
                p.spawn(line("·", 30.0, TITLE));
            }
        });
    }
}

/// Примерная ширина имени при буквах размером 1: заглавные шире.
fn width(name: &str) -> f32 {
    let letter = |c: char| if c.is_uppercase() { 0.72 } else { 0.55 };
    name.chars().map(letter).sum::<f32>().max(0.5)
}

/// Размер букв, при котором имя помещается на вывеску.
fn fit(name: &str) -> f32 {
    (NEON.width() * 0.94 / width(name)).min(NEON.height() * 0.7)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Числа раскладки записаны и в шейдере: разойдутся — на модели окажется чужой кусок картинки.
    #[test]
    fn the_shader_reads_the_same_layout() {
        let shader = include_str!("../toon/surface.wesl");
        for (name, value) in [
            ("SCREEN_SIZE", format!("vec2({}.0, {}.0)", SIZE.x, SIZE.y)),
            (
                "NEON_SIZE",
                format!("vec2({:.1}, {:.1})", NEON.width(), NEON.height()),
            ),
            (
                "BOARD_AT",
                format!("vec2({:.1}, {:.1})", BOARD.min.x, BOARD.min.y),
            ),
            (
                "BOARD_SIZE",
                format!("vec2({:.1}, {:.1})", BOARD.width(), BOARD.height()),
            ),
            ("TICKER_TOP", format!("{TICKER_TOP:.1}")),
            ("TICKER_ROW", format!("{TICKER_ROW:.1}")),
            ("TICKER_ROWS", format!("{:.1}", ROWS as f32)),
        ] {
            let line = format!("const {name} = {value};");
            assert!(shader.contains(&line), "в surface.wesl нет «{line}»");
        }
        assert!(TICKER_TOP + TICKER_ROW * ROWS as f32 <= SIZE.y as f32);
        const { assert!(BOARD.max.y <= TICKER_TOP && NEON.max.y <= TICKER_TOP) };
    }

    #[test]
    fn names_of_any_length_fit_the_sign() {
        for name in ["Я", "Моя компания", "Очень длинное название компании"]
        {
            let wide = fit(name) * width(name);
            assert!(wide <= NEON.width() && fit(name) > 20.0, "{name}");
        }
    }
}
