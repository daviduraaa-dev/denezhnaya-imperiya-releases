//! Столбчатый график окна: одна или несколько величин по дням, общая шкала, нуль — линией.
//! Под указателем — дата и точные числа дня. Меняются данные — перерисовывается только он сам.

use bevy::{picking::hover::HoverMap, prelude::*};
use di_lang::{pieces, tr};

use crate::lines::money;
use crate::lines::{GREEN, PINK};
use crate::widgets::{LIGHT, UiFont, text};

/// Цвета величин: различимы при дальтонизме на тёмной подложке.
pub const BLUE: Color = Color::srgb_u8(57, 135, 229);
pub const ORANGE: Color = Color::srgb_u8(217, 89, 38);
pub const TEAL: Color = Color::srgb_u8(25, 158, 112);
const WELL: Color = Color::srgb_u8(8, 16, 29);
const HOVER: Color = Color::srgb_u8(30, 48, 72);

#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    pub name: String,
    /// `None` — прибыль: выше нуля зелёная, ниже красная.
    pub color: Option<Color>,
    pub values: Vec<f64>,
}

#[derive(Component, Clone, Debug, PartialEq)]
pub struct Graph {
    pub series: Vec<Series>,
    /// Подписи столбцов.
    pub dates: Vec<String>,
    /// Числа — деньги, иначе единицы товара.
    pub money: bool,
    pub height: f32,
    /// Верх шкалы, если он общий у нескольких графиков.
    pub top: f64,
}

impl Graph {
    fn value(&self, x: f64) -> String {
        if self.money {
            money(x).to_string()
        } else {
            tr!("{n} ед.", n = pieces(x))
        }
    }

    /// Низ и верх шкалы: нуль на ней всегда есть.
    fn scale(&self) -> (f64, f64) {
        let all = self.series.iter().flat_map(|s| &s.values);
        let (lo, hi) = all.fold((0.0_f64, self.top), |(lo, hi), &x| (lo.min(x), hi.max(x)));
        (lo, if hi - lo > 0.0 { hi } else { 1.0 })
    }

    fn summary(&self, column: Option<usize>) -> String {
        let Some(i) = column.filter(|&i| i < self.dates.len()) else {
            return match (self.dates.first(), self.dates.last()) {
                (Some(a), Some(b)) if a != b => format!("{a} — {b}"),
                (Some(a), _) => a.clone(),
                _ => tr!("Данных пока нет"),
            };
        };
        let mut out = self.dates[i].clone();
        for s in &self.series {
            out += &format!("  ·  {} {}", s.name, self.value(s.values[i]));
        }
        out
    }
}

/// Столбец графика: номер и сам график.
#[derive(Component)]
struct Column(usize, Entity);

/// Строка под графиком.
#[derive(Component)]
struct Caption(Entity);

pub struct GraphPlugin;

impl Plugin for GraphPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            (paint, hover).chain().before(bevy::ui::UiSystems::Layout),
        );
    }
}

fn paint(
    mut commands: Commands,
    graphs: Query<(Entity, &Graph), Changed<Graph>>,
    font: Option<Res<UiFont>>,
) {
    let Some(font) = font else { return };
    for (root, graph) in &graphs {
        commands
            .entity(root)
            .despawn_children()
            .with_children(|p| draw(p, root, graph, &font.0));
    }
}

fn draw(p: &mut ChildSpawnerCommands, root: Entity, graph: &Graph, font: &Handle<Font>) {
    let (lo, hi) = graph.scale();
    let part = |x: f64| (100.0 * x / (hi - lo)) as f32;
    let zero = part(-lo);
    if graph.series.len() > 1 {
        p.spawn(Node {
            column_gap: px(6),
            align_items: AlignItems::Center,
            ..default()
        })
        .with_children(|legend| {
            for s in &graph.series {
                legend.spawn((
                    BackgroundColor(s.color.unwrap_or(GREEN)),
                    Node {
                        width: px(11),
                        height: px(11),
                        border_radius: BorderRadius::all(px(2)),
                        ..default()
                    },
                ));
                legend.spawn((
                    text(font, &s.name, 13., LIGHT),
                    Node {
                        margin: UiRect::right(px(10)),
                        ..default()
                    },
                ));
            }
        });
    }
    p.spawn((
        BackgroundColor(WELL),
        Node {
            height: px(graph.height),
            padding: UiRect::axes(px(6), px(4)),
            border_radius: BorderRadius::all(px(6)),
            column_gap: px(8),
            ..default()
        },
    ))
    .with_children(|well| {
        // шкала: верх, нуль и низ
        well.spawn(Node {
            width: px(82),
            height: percent(100),
            flex_shrink: 0.,
            ..default()
        })
        .with_children(|scale| {
            let mut mark = |at: Val, bottom: Val, x: f64| {
                scale.spawn((
                    text(font, graph.value(x), 11., LIGHT),
                    Node {
                        position_type: PositionType::Absolute,
                        right: px(0),
                        top: at,
                        bottom,
                        ..default()
                    },
                ));
            };
            mark(px(-3), Val::Auto, hi);
            if lo < 0.0 {
                mark(Val::Auto, px(-3), lo);
            } else {
                mark(Val::Auto, px(-3), 0.0);
            }
        });
        well.spawn(Node {
            flex_grow: 1.,
            flex_basis: px(0),
            height: percent(100),
            ..default()
        })
        .with_children(|plot| {
            let wide = 94.0 / graph.series.len() as f32;
            for i in 0..graph.dates.len() {
                plot.spawn((
                    Column(i, root),
                    BackgroundColor(Color::NONE),
                    Node {
                        flex_grow: 1.,
                        flex_basis: px(0),
                        max_width: px(56),
                        height: percent(100),
                        ..default()
                    },
                ))
                .with_children(|column| {
                    for (n, s) in graph.series.iter().enumerate() {
                        let x = s.values[i];
                        if x == 0.0 {
                            continue;
                        }
                        let sign = if x < 0.0 { PINK } else { GREEN };
                        let (r, z) = (px(2), px(0));
                        column.spawn((
                            Pickable::IGNORE,
                            BackgroundColor(s.color.unwrap_or(sign)),
                            Node {
                                position_type: PositionType::Absolute,
                                left: percent(3.0 + wide * n as f32),
                                width: percent(wide - 4.0),
                                bottom: percent(zero + part(x.min(0.0))),
                                height: percent(part(x.abs())),
                                min_height: px(1),
                                border_radius: if x < 0.0 {
                                    BorderRadius::new(z, z, r, r)
                                } else {
                                    BorderRadius::new(r, r, z, z)
                                },
                                ..default()
                            },
                        ));
                    }
                });
            }
            plot.spawn((
                Pickable::IGNORE,
                BackgroundColor(LIGHT.with_alpha(0.45)),
                Node {
                    position_type: PositionType::Absolute,
                    left: px(0),
                    right: px(0),
                    bottom: percent(zero),
                    height: px(1),
                    ..default()
                },
            ));
        });
    });
    p.spawn((
        Caption(root),
        text(font, graph.summary(None), 12., LIGHT),
        Node::default(),
    ));
}

/// Столбец под указателем подсвечен, его числа — в строке под графиком.
fn hover(
    map: Res<HoverMap>,
    graphs: Query<&Graph>,
    mut columns: Query<(Entity, &Column, &mut BackgroundColor)>,
    mut captions: Query<(&Caption, &mut Text)>,
) {
    if columns.is_empty() {
        return;
    }
    let mut over = None;
    for (entity, column, mut color) in &mut columns {
        let yes = map.0.values().any(|hits| hits.contains_key(&entity));
        color.set_if_neq(BackgroundColor(if yes { HOVER } else { Color::NONE }));
        if yes {
            over = Some((column.1, column.0));
        }
    }
    for (caption, mut line) in &mut captions {
        if let Ok(graph) = graphs.get(caption.0) {
            let column = over.filter(|(root, _)| *root == caption.0).map(|(_, i)| i);
            line.set_if_neq(Text(graph.summary(column)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scale_keeps_zero_and_the_caption_names_the_day() {
        let mut graph = Graph {
            series: vec![Series {
                name: "прибыль".to_string(),
                color: None,
                values: vec![-50.0, 1500.0],
            }],
            dates: vec!["01.01.1990".into(), "02.01.1990".into()],
            money: true,
            height: 90.0,
            top: 0.0,
        };
        assert_eq!(graph.scale(), (-50.0, 1500.0));
        assert_eq!(graph.summary(None), "01.01.1990 — 02.01.1990");
        assert_eq!(graph.summary(Some(1)), "02.01.1990  ·  прибыль $1 500");
        graph.money = false;
        assert!(graph.summary(Some(0)).ends_with("прибыль -50 ед."));
        graph.series[0].values = vec![0.0, 0.0];
        assert_eq!(graph.scale(), (0.0, 1.0));
        graph.series[0].values = vec![-5.0, -1.0];
        assert_eq!(graph.scale(), (-5.0, 0.0));
    }
}
