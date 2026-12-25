//! Вид транспорта. Легковые — модели `assets/models/props`, остальное собрано из тех же брусков, что
//! в `Traffic.lua` и `Drive.lua`. Все смотрят на −Z, середина — в начале координат.

use std::f32::consts::FRAC_PI_2;

use bevy::{
    camera::primitives::Aabb,
    math::{Vec2, Vec3},
    mesh::Mesh,
};
use di_game::{
    lobby::Quality,
    toon::{build::Builder, build::Placement},
};

use super::road::{Kind, SCALE};
use crate::{
    city::{catalog::Rgb, geometry::Triangles, models::Library, surface::Surface},
    person::shapes::{Frame, Kit, rgb},
};

/// Грузовики с товаром игрока.
const OWN: Rgb = rgb(230, 150, 40);
const WHEEL: Rgb = rgb(28, 28, 30);
const GLASS: Rgb = rgb(60, 95, 130);
/// Высота пола эстакады с рельсами (`RAIL + 1.3` исходной игры).
pub const RAILS: f32 = 26.0 + 1.3;
/// Середины вагонов отстоят от локомотива на столько.
const WAGON: f32 = 16.5;
const WAGONS: usize = 4;
/// Поезд от середины локомотива: вперёд и назад.
pub const TRAIN: (f32, f32) = (8.2, WAGON * WAGONS as f32 + 7.6);

pub struct Piece {
    pub mesh: Mesh,
    pub aabb: Aabb,
    pub clear: bool,
    /// С какого и до какого расстояния видна.
    pub from: Option<f32>,
    pub to: Option<f32>,
}

/// Готовые меши набора брусков.
pub fn pieces(kit: &Kit, scale: f32) -> Vec<Piece> {
    let (opaque, clear) = kit.triangles(Vec3::ZERO);
    [(opaque, false), (clear, true)]
        .into_iter()
        .filter_map(|(t, clear)| piece(t, clear, scale))
        .collect()
}

fn piece(t: Triangles, clear: bool, scale: f32) -> Option<Piece> {
    let (mesh, aabb) = t.into_mesh()?;
    let (mesh, aabb) = if scale == 1.0 {
        (mesh, aabb)
    } else {
        let aabb = Aabb {
            center: aabb.center * scale,
            half_extents: aabb.half_extents * scale,
        };
        (mesh.scaled_by(Vec3::splat(scale)), aabb)
    };
    Some(Piece {
        mesh,
        aabb,
        clear,
        from: None,
        to: None,
    })
}

/// Машина на дороге. Вдали у легковых — упрощённая модель.
pub fn vehicle(
    library: &Library,
    quality: Quality,
    kind: Kind,
    paint: u8,
    own: bool,
) -> Vec<Piece> {
    let colors = &library.catalog.car_colors;
    let color = if own {
        OWN
    } else {
        colors[usize::from(paint) % colors.len()]
    };
    let kit = match kind {
        Kind::Car(number) => return car(library, quality, number, color),
        Kind::Van => van(color),
        Kind::Truck => truck(13.0, color),
        Kind::Semi => truck(24.0, color),
    };
    pieces(&kit, SCALE)
}

fn car(library: &Library, quality: Quality, number: u8, color: Rgb) -> Vec<Piece> {
    let catalog = &library.catalog;
    let file = ["car_sedan", "car_hatch", "car_suv"][usize::from(number) % 3];
    let model = catalog.find(file);
    let turn = -FRAC_PI_2;
    let (middle, _) = catalog.model(model).footprint();
    let middle = Vec3::new(middle.x, 0.0, middle.y) * SCALE;
    let place = Placement {
        model,
        at: -(bevy::math::Quat::from_rotation_y(turn) * middle),
        turn,
        scale: SCALE,
        body: 0.0,
        pal: None,
        outline: false,
        paint: Some(color),
        small: false,
    };
    let (near, border) = match quality {
        Quality::High => (0, 260.0),
        Quality::Medium => (0, 160.0),
        Quality::Low => (1, 160.0),
        Quality::Minimal => (2, 0.0),
    };
    let mut out = Vec::new();
    for level in [near, 2] {
        let mut shape = Builder::default();
        shape.model(library, &place, Vec3::ZERO, level, 0);
        for (t, clear) in [(shape.opaque, false), (shape.clear, true)] {
            let Some(mut piece) = piece(t, clear, 1.0) else {
                continue;
            };
            if near != 2 {
                *(if level == near {
                    &mut piece.to
                } else {
                    &mut piece.from
                }) = Some(border);
            }
            out.push(piece);
        }
        if near == 2 {
            break;
        }
    }
    out
}

fn wheels(kit: &mut Kit, f: Frame, x: f32, rows: &[f32], size: (f32, f32), color: Rgb) {
    for &z in rows {
        for side in [-x, x] {
            let (width, d) = size;
            kit.log(f, side, d / 2.0, z, width, d, color, Surface::SmoothPlastic);
        }
    }
}

fn van(color: Rgb) -> Kit {
    let mut k = Kit::default();
    let f = Frame::at(Vec3::new(0.0, 0.0, -0.45));
    let s = Surface::SmoothPlastic;
    k.mid(f, 0.0, 3.4, 0.5, 5.8, 5.0, 12.0, color, s);
    k.mid(f, 0.0, 4.4, -5.55, 5.2, 1.6, 0.2, GLASS, s);
    k.mid(f, 0.0, 2.2, 0.5, 5.9, 0.8, 12.1, rgb(255, 255, 255), s);
    wheels(&mut k, f, 2.8, &[-3.6, 4.0], (0.9, 2.3), WHEEL);
    k
}

fn truck(len: f32, color: Rgb) -> Kit {
    let mut k = Kit::default();
    let f = Frame::at(Vec3::new(0.0, 0.0, 1.72));
    let s = Surface::SmoothPlastic;
    let nose = -len / 2.0;
    k.mid(f, 0.0, 4.0, nose - 1.6, 6.4, 4.8, 4.6, color, s);
    k.mid(f, 0.0, 4.8, nose - 3.95, 5.8, 2.0, 0.2, GLASS, s);
    k.mid(f, 0.0, 5.2, 0.6, 6.6, 6.4, len, rgb(238, 238, 240), s);
    k.mid(f, 0.0, 3.4, 0.6, 6.7, 1.2, len + 0.1, color, s);
    let rows = [nose - 1.6, len / 2.0 - 2.0, len / 2.0 - 5.0];
    wheels(&mut k, f, 3.2, &rows, (0.9, 2.8), WHEEL);
    k
}

/// Грузовик, который ведёт игрок (`Drive.lua`).
pub fn driven() -> Kit {
    let mut k = Kit::default();
    let f = Frame::at(Vec3::ZERO);
    let s = Surface::SmoothPlastic;
    let red = rgb(230, 80, 50);
    k.mid(
        f,
        0.0,
        2.6,
        0.0,
        7.0,
        1.6,
        17.0,
        rgb(50, 52, 60),
        Surface::Metal,
    );
    k.mid(f, 0.0, 5.0, -5.6, 6.6, 4.4, 4.6, red, s);
    k.mid(f, 0.0, 5.8, -7.95, 6.0, 2.0, 0.2, GLASS, s);
    k.mid(f, 0.0, 5.6, 2.8, 6.8, 5.6, 10.6, rgb(240, 240, 240), s);
    k.mid(f, 0.0, 4.4, 2.8, 6.9, 1.2, 10.7, red, s);
    wheels(&mut k, f, 3.5, &[-5.4, 4.4], (1.4, 3.2), rgb(30, 30, 32));
    k
}

/// Жёлтый луч над получателем.
pub fn beacon() -> Kit {
    let mut k = Kit::default();
    let f = Frame::at(Vec3::ZERO);
    k.mid(
        f,
        0.0,
        200.0,
        0.0,
        6.0,
        400.0,
        6.0,
        rgb(255, 210, 60),
        Surface::Neon,
    )
    .alpha(166);
    k
}

/// Поезд смотрит на −X.
pub fn train() -> Kit {
    let mut k = Kit::default();
    let f = Frame::at(Vec3::Y * RAILS);
    let s = Surface::SmoothPlastic;
    k.mid(f, 0.0, 3.5, 0.0, 16.0, 7.0, 6.6, rgb(200, 40, 40), s);
    k.mid(f, -8.05, 5.0, 0.0, 0.2, 2.4, 5.4, GLASS, s);
    k.mid(
        f,
        -8.1,
        2.0,
        0.0,
        0.3,
        1.0,
        1.4,
        rgb(255, 245, 200),
        Surface::Neon,
    );
    let colors = [
        rgb(70, 110, 170),
        rgb(150, 110, 70),
        rgb(80, 130, 80),
        rgb(190, 160, 60),
    ];
    for (i, color) in colors.into_iter().enumerate() {
        let x = (i + 1) as f32 * WAGON;
        k.mid(f, x, 3.6, 0.0, 15.0, 6.6, 6.4, color, s);
        k.mid(
            f,
            x,
            0.6,
            0.0,
            15.2,
            0.8,
            6.6,
            rgb(50, 50, 55),
            Surface::Metal,
        );
    }
    k
}

/// Самолёт смотрит на −X.
pub fn plane() -> Kit {
    let mut k = Kit::default();
    let f = Frame::at(Vec3::ZERO);
    let s = Surface::SmoothPlastic;
    let (white, wing, blue) = (rgb(240, 240, 245), rgb(220, 220, 228), rgb(40, 110, 200));
    k.log(f, 0.0, 0.0, 0.0, 40.0, 6.0, white, s);
    k.ball(f, -20.0, 0.0, 0.0, 6.0, white, s);
    k.mid(f, 2.0, -0.5, 0.0, 10.0, 0.8, 52.0, wing, s);
    k.mid(f, 18.0, 1.0, 0.0, 5.0, 0.6, 16.0, wing, s);
    k.mid(f, 18.0, 5.0, 0.0, 6.0, 8.0, 0.6, blue, s);
    k.mid(f, 0.0, 0.0, 0.0, 30.0, 1.2, 6.1, blue, s);
    k
}

/// Высота кузова: о него ударяется персонаж.
pub fn height(kind: Kind) -> f32 {
    SCALE
        * match kind {
            Kind::Car(_) => 5.0,
            Kind::Van => 5.9,
            Kind::Truck | Kind::Semi => 8.4,
        }
}

/// Размеры грузовика игрока: половины длины и ширины.
pub const DRIVEN: Vec2 = Vec2::new(8.5, 3.5);
