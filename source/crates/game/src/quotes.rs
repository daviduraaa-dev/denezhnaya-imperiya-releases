//! График цены акции: линия, столбцы, свечи или бары, сетка с ценами и датами. Колесо над графиком
//! приближает и отдаляет ([`Zoomed`]), под указателем — даты и цены столбца.

use bevy::{picking::hover::HoverMap, prelude::*};
use di_core::finance::{Listing, MONTH, px as price_text};
use di_lang::{Key, num, tr};

use crate::lines::date;
use crate::lines::{GREEN, PINK};
use crate::widgets::{GOLD, LIGHT, UiFont, text};

const WELL: Color = Color::srgb_u8(8, 16, 29);
const HOVER: Color = Color::srgb_u8(30, 48, 72);
/// Поле графика, точек: наклон отрезков линии считается в них.
const WIDE: f32 = 456.0;
const HIGH: f32 = 176.0;
/// Место цен справа от поля.
const SCALE: f32 = 64.0;
/// Шире столбец не бывает: первые дни торгов не растягиваются на всё поле.
const MAX_STEP: f32 = 30.0;

/// Масштабы: сколько дней видно и сколько дней в одном столбце.
pub const ZOOMS: [(u32, u32); 6] = [(14, 1), (30, 1), (90, 3), (180, 6), (360, 12), (900, 30)];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Look {
    Line,
    Columns,
    #[default]
    Candles,
    Bars,
}

impl Look {
    pub const ALL: [(Self, Key); 4] = [
        (Self::Line, Key("Линия")),
        (Self::Columns, Key("Столбцы")),
        (Self::Candles, Key("Свечи")),
        (Self::Bars, Key("Бары")),
    ];
}

/// Цены за несколько дней подряд. Открытие — закрытие прошлого столбца.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Candle {
    pub first: u32,
    pub last: u32,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
}

#[derive(Component, Clone, Debug, PartialEq)]
pub struct Quotes {
    pub candles: Vec<Candle>,
    pub look: Look,
}

/// Игрок крутит колесо над графиком.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct Zoomed {
    pub closer: bool,
}

/// Цены бумаги по дням, от старых к новым: сначала месячные отметки, потом дневные цены.
fn points(listing: &Listing, today: u32) -> Vec<(u32, f64)> {
    let daily = today + 1 - (listing.days.len() as u32).min(today + 1);
    let last_mark = today - today % MONTH;
    let marks = listing.history.iter().rev().enumerate();
    let mut out: Vec<_> = marks
        .filter_map(|(i, &price)| Some((last_mark.checked_sub(i as u32 * MONTH)?, price)))
        .filter(|&(day, _)| day < daily)
        .collect();
    out.reverse();
    out.extend((daily..).zip(listing.days.iter().copied()));
    // сделка игрока видна сразу, а не вечером
    out.retain(|&(day, _)| day < today);
    out.push((today, listing.price));
    out
}

/// Столбцы графика при масштабе `zoom` из [`ZOOMS`].
pub fn candles(listing: &Listing, today: u32, zoom: usize) -> Vec<Candle> {
    let (span, step) = ZOOMS[zoom];
    let start = (today + 1).saturating_sub(span);
    let mut out: Vec<Candle> = Vec::new();
    let mut before = None;
    for (day, price) in points(listing, today) {
        let open = before.replace(price).unwrap_or(price);
        if day < start {
            continue;
        }
        match out.last_mut().filter(|c| c.first / step == day / step) {
            Some(c) => {
                (c.last, c.close) = (day, price);
                (c.high, c.low) = (c.high.max(price), c.low.min(price));
            }
            None => out.push(Candle {
                first: day,
                last: day,
                open,
                high: open.max(price),
                low: open.min(price),
                close: price,
            }),
        }
    }
    out
}

/// Круглый шаг сетки: на поле помещается от трёх до шести линий.
fn grid(low: f64, high: f64) -> Vec<f64> {
    let rough = (high - low) / 5.0;
    let power = 10_f64.powf(rough.log10().floor());
    let steps = [1.0, 2.0, 5.0, 10.0].map(|k| k * power);
    let step = steps.into_iter().find(|&s| s >= rough).unwrap_or(rough);
    let first = (low / step).ceil() as i64;
    let last = (high / step).floor() as i64;
    (first..=last).map(|i| i as f64 * step).collect()
}

impl Quotes {
    /// Низ и верх поля с небольшим запасом.
    fn range(&self) -> (f64, f64) {
        let all = self.candles.iter();
        let (low, high) = all.fold((f64::MAX, 0.0_f64), |(low, high), c| {
            (low.min(c.low), high.max(c.high))
        });
        let pad = ((high - low) * 0.06).max(high * 0.005).max(0.01);
        ((low - pad).max(0.0), high + pad)
    }

    fn summary(&self, column: Option<usize>) -> String {
        let Some(c) = column.and_then(|i| self.candles.get(i)) else {
            return match (self.candles.first(), self.candles.last()) {
                (Some(a), Some(b)) => tr!(
                    "{first} — {last} · колесо над графиком меняет масштаб",
                    first = date(a.first),
                    last = date(b.last)
                ),
                _ => String::new(),
            };
        };
        let mut out = date(c.first);
        if c.last != c.first {
            out += &format!(" — {}", date(c.last));
        }
        let change = (c.close / c.open - 1.0) * 100.0;
        out += &tr!(
            " · откр. {open} · макс. {high} · мин. {low} · закр. {close} ({change}%)",
            open = price_text(c.open),
            high = price_text(c.high),
            low = price_text(c.low),
            close = price_text(c.close),
            change = num(change, 1).plus()
        );
        out
    }
}

/// Столбец под указатель: номер и график.
#[derive(Component)]
struct Column(usize, Entity);

/// Строка под графиком.
#[derive(Component)]
struct Caption(Entity);

pub struct QuotesPlugin;

impl Plugin for QuotesPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Zoomed>().add_systems(
            PostUpdate,
            (paint, hover).chain().before(bevy::ui::UiSystems::Layout),
        );
    }
}

fn paint(
    mut commands: Commands,
    graphs: Query<(Entity, &Quotes), Changed<Quotes>>,
    font: Option<Res<UiFont>>,
) {
    let Some(font) = font else { return };
    for (root, quotes) in &graphs {
        commands
            .entity(root)
            .despawn_children()
            .with_children(|p| draw(p, root, quotes, &font.0));
    }
}

/// Прямоугольник поля: левый верхний угол и размер, точек.
fn block(p: &mut ChildSpawnerCommands, color: Color, at: Vec2, size: Vec2) {
    p.spawn((
        Pickable::IGNORE,
        BackgroundColor(color),
        Node {
            position_type: PositionType::Absolute,
            left: px(at.x),
            top: px(at.y),
            width: px(size.x),
            height: px(size.y),
            ..default()
        },
    ));
}

fn draw(p: &mut ChildSpawnerCommands, root: Entity, quotes: &Quotes, font: &Handle<Font>) {
    let (low, high) = quotes.range();
    let y = |price: f64| ((high - price) / (high - low)) as f32 * HIGH;
    let step = (WIDE / quotes.candles.len().max(1) as f32).min(MAX_STEP);
    let x = |i: usize| (i as f32 + 0.5) * step;
    p.spawn((
        BackgroundColor(WELL),
        Node {
            height: px(HIGH + 26.0),
            padding: UiRect::all(px(6)),
            border_radius: BorderRadius::all(px(6)),
            ..default()
        },
    ))
    .with_children(|well| {
        well.spawn(Node {
            width: px(WIDE),
            height: px(HIGH),
            flex_shrink: 0.,
            ..default()
        })
        .with_children(|plot| {
            for i in 0..quotes.candles.len() {
                plot.spawn((
                    Column(i, root),
                    BackgroundColor(Color::NONE),
                    Node {
                        position_type: PositionType::Absolute,
                        left: px(i as f32 * step),
                        width: px(step),
                        height: px(HIGH),
                        ..default()
                    },
                ));
            }
            let line = LIGHT.with_alpha(0.16);
            let label = |plot: &mut ChildSpawnerCommands, words: String, left: f32, top: f32| {
                plot.spawn((
                    text(font, words, 11., LIGHT),
                    TextLayout::no_wrap(),
                    Node {
                        position_type: PositionType::Absolute,
                        left: px(left),
                        top: px(top),
                        ..default()
                    },
                ));
            };
            for price in grid(low, high) {
                block(plot, line, Vec2::new(0.0, y(price)), Vec2::new(WIDE, 1.0));
                label(
                    plot,
                    price_text(price).to_string(),
                    WIDE + 6.0,
                    y(price) - 7.0,
                );
            }
            // даты: не чаще, чем помещаются их подписи
            let every = (90.0 / step).ceil() as usize;
            for (i, c) in quotes.candles.iter().enumerate().step_by(every) {
                block(plot, line, Vec2::new(x(i), 0.0), Vec2::new(1.0, HIGH));
                if x(i) + 62.0 < WIDE + SCALE {
                    label(plot, date(c.first), x(i) - step * 0.5, HIGH + 2.0);
                }
            }
            for (i, c) in quotes.candles.iter().enumerate() {
                let color = if c.close < c.open { PINK } else { GREEN };
                let (top, bottom) = (y(c.open.max(c.close)), y(c.open.min(c.close)));
                let body = (step * 0.64).max(2.0);
                let wick = |plot: &mut ChildSpawnerCommands, wide: f32| {
                    let tall = (y(c.low) - y(c.high)).max(1.0);
                    let at = Vec2::new(x(i) - wide * 0.5, y(c.high));
                    block(plot, color, at, Vec2::new(wide, tall));
                };
                match quotes.look {
                    Look::Candles => {
                        wick(plot, 1.0);
                        let at = Vec2::new(x(i) - body * 0.5, top);
                        block(plot, color, at, Vec2::new(body, (bottom - top).max(2.0)));
                    }
                    Look::Bars => {
                        wick(plot, 2.0);
                        let half = Vec2::new(body * 0.5, 2.0);
                        let open = Vec2::new(x(i) - half.x, y(c.open) - 1.0);
                        block(plot, color, open, half);
                        block(plot, color, Vec2::new(x(i), y(c.close) - 1.0), half);
                    }
                    Look::Columns => {
                        let at = Vec2::new(x(i) - step * 0.42, y(c.close));
                        block(plot, color, at, Vec2::new(step * 0.84, HIGH - at.y));
                    }
                    Look::Line => {
                        let Some(next) = quotes.candles.get(i + 1) else {
                            continue;
                        };
                        let from = Vec2::new(x(i), y(c.close));
                        let to = Vec2::new(x(i + 1), y(next.close));
                        let middle = (from + to) * 0.5;
                        let long = from.distance(to) + 1.0;
                        plot.spawn((
                            Pickable::IGNORE,
                            BackgroundColor(GOLD),
                            UiTransform::from_rotation(Rot2::radians((to - from).to_angle())),
                            Node {
                                position_type: PositionType::Absolute,
                                left: px(middle.x - long * 0.5),
                                top: px(middle.y - 1.0),
                                width: px(long),
                                height: px(2),
                                ..default()
                            },
                        ));
                    }
                }
            }
        });
    });
    p.spawn((
        Caption(root),
        text(font, quotes.summary(None), 12., LIGHT),
        Node::default(),
    ));
}

/// Столбец под указателем подсвечен, его цены — в строке под графиком.
fn hover(
    map: Res<HoverMap>,
    graphs: Query<&Quotes>,
    mut columns: Query<(Entity, &Column, &mut BackgroundColor)>,
    mut captions: Query<(&Caption, &mut Text)>,
) {
    let mut over = None;
    for (entity, column, mut color) in &mut columns {
        let yes = map.0.values().any(|hits| hits.contains_key(&entity));
        color.set_if_neq(BackgroundColor(if yes { HOVER } else { Color::NONE }));
        if yes {
            over = Some((column.1, column.0));
        }
    }
    for (caption, mut line) in &mut captions {
        if let Ok(quotes) = graphs.get(caption.0) {
            let column = over.filter(|(root, _)| *root == caption.0).map(|(_, i)| i);
            line.set_if_neq(Text(quotes.summary(column)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use di_core::{Country, World, finance::Stock};

    /// Бумага с ценами 1, 2, 3… по дням.
    fn listing(days: u32, history: &[f64]) -> Listing {
        let country = Country::new(&bevy::tasks::TaskPool::new());
        let world = World::new(&country, 7);
        let stock = Stock::Npc(di_core::finance::Npc::Steel);
        let mut listing = world.exchange.listings[&stock].clone();
        listing.days = (1..=days).map(f64::from).collect();
        listing.price = f64::from(days.max(1));
        listing.history = history.to_vec();
        listing
    }

    #[test]
    fn zooming_out_joins_days_and_keeps_the_extremes() {
        // день 100: дневные цены с 1-го дня, цена равна номеру дня
        let mut paper = listing(100, &[]);
        let near = candles(&paper, 100, 0);
        assert_eq!(near.len(), 14);
        let last = near.last().unwrap();
        assert_eq!((last.first, last.open, last.close), (100, 99.0, 100.0));
        for (zoom, (span, _)) in ZOOMS.iter().enumerate() {
            let list = candles(&paper, 100, zoom);
            assert_eq!(list.last().unwrap().close, 100.0);
            assert_eq!(list[0].first, 101_u32.saturating_sub(*span).max(1));
            assert!(list.len() <= 32, "{} столбцов", list.len());
            for pair in list.windows(2) {
                assert_eq!(pair[1].open, pair[0].close);
                assert!(pair[0].last < pair[1].first);
            }
        }
        // выброс внутри столбца виден хвостом свечи
        paper.days[97] = 500.0;
        let wide = candles(&paper, 100, 2);
        assert!(wide.iter().any(|c| c.high == 500.0 && c.close < 500.0));
        // сделка сегодня меняет последнюю цену сразу
        paper.price = 7.0;
        let last = *candles(&paper, 100, 1).last().unwrap();
        assert_eq!((last.close, last.low), (7.0, 7.0));
    }

    /// В старой партии дневных цен нет: месяцы берутся из отметок.
    #[test]
    fn months_come_from_the_old_marks() {
        let paper = listing(0, &[10.0, 12.0, 11.0]);
        let list = candles(&paper, 65, 5);
        let closes: Vec<_> = list.iter().map(|c| (c.first, c.close)).collect();
        assert_eq!(closes, [(0, 10.0), (30, 12.0), (60, 1.0)]);
        assert_eq!(list[2].high, 12.0);
        let fresh = listing(5, &[10.0, 12.0, 11.0]);
        let days: Vec<_> = points(&fresh, 65).iter().map(|p| p.0).collect();
        assert_eq!(days, [0, 30, 60, 61, 62, 63, 64, 65]);
    }

    #[test]
    fn grid_lines_are_round_and_few() {
        for (low, high) in [(29.3, 41.8), (0.4, 0.43), (900.0, 5100.0)] {
            let lines = grid(low, high);
            assert!((3..=6).contains(&lines.len()), "{lines:?}");
            assert!(lines.iter().all(|x| (low..=high).contains(x)));
        }
    }
}
