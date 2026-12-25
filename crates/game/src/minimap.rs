//! Миникарта участка: одна текстура на окрестности или весь город и золотая метка на своей клетке.
//! Столбцы и строки — как у генератора города, север вверху.

use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use di_core::{City, Country, PlotId, Zone, country::Decor};

use crate::city::GameCountry;
use crate::widgets::GOLD;

/// Клеток на миникарте окрестностей.
const NEAR: UVec2 = UVec2::new(30, 9);
/// Точек на клетку.
const CELL: u32 = 14;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
#[component(immutable)]
pub struct MiniMap {
    pub plot: PlotId,
    /// Весь город, а не окрестности.
    pub full: bool,
}

impl MiniMap {
    /// Ширина к высоте.
    pub fn aspect(self) -> f32 {
        if self.full {
            1.0
        } else {
            NEAR.x as f32 / NEAR.y as f32
        }
    }
}

pub struct MiniMapPlugin;

impl Plugin for MiniMapPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(paint);
    }
}

/// Левая верхняя клетка, размер в клетках и место метки в долях.
fn bounds(city: &City, map: MiniMap) -> (UVec2, UVec2, Vec2) {
    let all = UVec2::splat(city.size);
    let size = if map.full { all } else { NEAR.min(all) };
    let at = UVec2::from(city.col_row(map.plot));
    let base = at.saturating_sub(size / 2).min(all - size);
    let mark = ((at - base).as_vec2() + 0.5) / size.as_vec2();
    (base, size, mark)
}

fn draw(country: &Country, map: MiniMap) -> Option<(Image, UVec2, Vec2)> {
    let city = country.city(country.city_of(map.plot)?);
    let (base, size, mark) = bounds(city, map);
    let pixels = size * CELL;
    let mut bytes = Vec::with_capacity((pixels.x * pixels.y * 4) as usize);
    for y in 0..pixels.y {
        for x in 0..pixels.x {
            let (col, row) = (base.x + x / CELL, base.y + y / CELL);
            let plot = country.site(city.plot_at(col, row))?.plot;
            let (u, v) = (x % CELL, y % CELL);
            let green =
                matches!(plot.decor, Some(Decor::Park | Decor::Trees)) || plot.zone == Zone::Forest;
            let highway = (col == city.mid() && u < 2) || (row == city.mid() && v < 2);
            let inside = |n: u32| (2..CELL - 2).contains(&n);
            let [r, g, b] = if plot.water {
                [39, 102, 147]
            } else if highway {
                [191, 164, 114]
            } else if green {
                if (x * 7 + y * 5) % 13 < 4 {
                    [55, 120, 94]
                } else {
                    [35, 92, 77]
                }
            } else if u == 0 || v == 0 {
                [26, 46, 62]
            } else if plot.firm.is_none() && plot.decor.is_none() {
                [65, 88, 106]
            } else if !inside(u) || !inside(v) || u == CELL / 2 {
                [55, 78, 97]
            } else if plot.firm.is_some() {
                [132, 172, 176]
            } else {
                [136, 151, 163]
            };
            bytes.extend([r, g, b, 255]);
        }
    }
    let extent = Extent3d {
        width: pixels.x,
        height: pixels.y,
        depth_or_array_layers: 1,
    };
    let image = Image::new(
        extent,
        TextureDimension::D2,
        bytes,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    Some((image, size, mark))
}

fn paint(
    inserted: On<Insert<MiniMap>>,
    maps: Query<&MiniMap>,
    country: Option<Res<GameCountry>>,
    mut images: ResMut<Assets<Image>>,
    mut commands: Commands,
) {
    let (Ok(&map), Some(country)) = (maps.get(inserted.entity), country) else {
        return;
    };
    let Some((image, size, mark)) = draw(&country.0, map) else {
        return;
    };
    // метка чуть больше клетки, но не теряется на карте всего города
    let side = (100.0 / size.x as f32).max(3.2) * 1.3;
    commands
        .entity(inserted.entity)
        .insert(ImageNode::new(images.add(image)))
        .despawn_children()
        .with_child((
            Pickable::IGNORE,
            BackgroundColor(GOLD),
            Outline::new(px(2), px(1), Color::WHITE),
            Node {
                position_type: PositionType::Absolute,
                left: percent(mark.x * 100.0 - side / 2.0),
                top: percent(mark.y * 100.0 - side * map.aspect() / 2.0),
                width: percent(side),
                aspect_ratio: Some(1.0),
                border_radius: BorderRadius::all(px(2)),
                ..default()
            },
        ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_stands_on_its_plot_in_every_city() {
        let country = Country::new(&bevy::tasks::TaskPool::new());
        for city in &country.cities {
            for plot in [
                city.first_plot,
                city.plot_at(city.size - 1, city.size - 1),
                city.plot_at(city.mid(), city.mid()),
            ] {
                for full in [false, true] {
                    let (base, size, mark) = bounds(city, MiniMap { plot, full });
                    let cell = base + (mark * size.as_vec2()).as_uvec2();
                    assert_eq!(cell, UVec2::from(city.col_row(plot)));
                    assert!((base + size).max_element() <= city.size);
                }
            }
        }
        let plot = country.cities[0].first_plot;
        let (image, size, _) = draw(&country, MiniMap { plot, full: true }).unwrap();
        assert_eq!(image.size(), size * CELL);
    }
}
