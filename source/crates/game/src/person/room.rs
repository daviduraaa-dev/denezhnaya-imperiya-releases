//! Интерьеры зданий игрока (`shared/Interiors.lua`, `server/Rooms.lua`): комната стоит на участке на
//! уровне улицы, внутри внешнего вида здания. Пока персонаж внутри, внешний вид этого здания спрятан,
//! и в окна видна настоящая улица.
//!
//! Здесь только данные: детали, надписи, светильники, места отделов и точки для людей (задача 13).
//! Оборудование отделов — [`super::equipment`].

use bevy::math::Vec3;
use di_core::{Building, UnitKind};
use di_lang::{Key, tr};
use std::f32::consts::{FRAC_PI_2, PI};

use super::shapes::{Frame, Kit, lerp, rgb};
use crate::city::{catalog::Rgb, surface::Surface};
use Surface::*;

pub(super) const DOOR_W: f32 = 6.0;
const DOOR_H: f32 = 9.0;
/// Верх плиты пола над центром участка (фундамент участка — до +1).
pub const FLOOR: f32 = 1.4;
/// Подсказка у пульта — ближе этого.
pub const DESK_REACH: f32 = 8.0;
/// Подсказка у двери.
pub const DOOR_REACH: f32 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RoomKind {
    Lodge,
    Hall,
    Shop,
    Showroom,
    Lab,
    Garage,
    Office,
    Mall,
    Lobby,
    Clinic,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Windows {
    /// Витрина во всю переднюю стену.
    Shop,
    /// Окна под потолком.
    High,
    /// Ленточные окна по всем стенам.
    Band,
}

/// Размеры: w — ширина (X), d — глубина (Z, вход с +Z), h — высота потолка.
#[derive(Clone, Copy, Debug)]
pub struct Dims {
    pub name: Key,
    pub w: f32,
    pub d: f32,
    pub h: f32,
    pub(super) windows: Windows,
}

impl RoomKind {
    /// Вид комнаты по виду здания (`Interiors.KIND_OF`).
    pub fn of(b: Building) -> Self {
        use Building::*;
        match b {
            Farm | Forestry | Mine | Quarry | OilWell => Self::Lodge,
            Factory | FoodPlant | Dairy | MeatPlant | Confectionery | Drinks | Petrochem
            | TechPlant | CarPlant => Self::Hall,
            Store | Pharmacy | GasStation => Self::Shop,
            CarShop => Self::Showroom,
            Academy => Self::Lab,
            Logistics => Self::Garage,
            Office | Bank => Self::Office,
            Mall => Self::Mall,
            Housing => Self::Lobby,
            Clinic => Self::Clinic,
        }
    }

    pub fn dims(self) -> Dims {
        let d = |name, w, d, h, windows| Dims {
            name,
            w,
            d,
            h,
            windows,
        };
        match self {
            Self::Lodge => d(Key("Контора"), 40.0, 34.0, 12.0, Windows::Band),
            Self::Hall => d(Key("Цех"), 50.0, 46.0, 20.0, Windows::High),
            Self::Shop => d(Key("Торговый зал"), 42.0, 34.0, 14.0, Windows::Shop),
            Self::Showroom => d(Key("Автосалон"), 50.0, 42.0, 16.0, Windows::Shop),
            Self::Lab => d(Key("Лаборатории"), 46.0, 42.0, 14.0, Windows::Band),
            Self::Garage => d(Key("Гараж"), 50.0, 46.0, 17.0, Windows::High),
            Self::Office => d(Key("Офис"), 48.0, 44.0, 13.0, Windows::Band),
            Self::Mall => d(Key("Торговый центр"), 50.0, 48.0, 24.0, Windows::Shop),
            Self::Lobby => d(Key("Холл"), 40.0, 34.0, 14.0, Windows::Band),
            Self::Clinic => d(Key("Клиника"), 46.0, 42.0, 13.0, Windows::Band),
        }
    }

    /// Пол, стены (цвет, поверхность), потолок.
    pub(super) fn style(self) -> (Rgb, Surface, Rgb, Surface, Rgb) {
        match self {
            Self::Lodge => (
                rgb(140, 100, 65),
                WoodPlanks,
                rgb(190, 145, 95),
                WoodPlanks,
                rgb(160, 120, 80),
            ),
            Self::Hall => (
                rgb(150, 150, 150),
                Concrete,
                rgb(205, 205, 200),
                Concrete,
                rgb(120, 120, 125),
            ),
            Self::Shop => (
                rgb(225, 222, 215),
                Marble,
                rgb(236, 230, 218),
                SmoothPlastic,
                rgb(222, 222, 218),
            ),
            Self::Showroom => (
                rgb(40, 40, 45),
                Marble,
                rgb(228, 228, 232),
                SmoothPlastic,
                rgb(222, 222, 218),
            ),
            Self::Lab => (
                rgb(225, 232, 235),
                SmoothPlastic,
                rgb(232, 238, 240),
                SmoothPlastic,
                rgb(222, 222, 218),
            ),
            Self::Garage => (
                rgb(120, 120, 120),
                Concrete,
                rgb(170, 175, 180),
                Concrete,
                rgb(110, 110, 115),
            ),
            Self::Office => (
                rgb(150, 150, 155),
                SmoothPlastic,
                rgb(228, 224, 214),
                SmoothPlastic,
                rgb(222, 222, 218),
            ),
            Self::Mall => (
                rgb(235, 228, 215),
                Marble,
                rgb(226, 214, 198),
                SmoothPlastic,
                rgb(222, 218, 210),
            ),
            Self::Lobby => (
                rgb(200, 190, 175),
                Marble,
                rgb(235, 225, 205),
                SmoothPlastic,
                rgb(245, 240, 230),
            ),
            Self::Clinic => (
                rgb(215, 232, 232),
                SmoothPlastic,
                rgb(228, 240, 238),
                SmoothPlastic,
                rgb(222, 222, 218),
            ),
        }
    }
}

/// Точка для людей (`Spot` в `Rooms.lua`): туда встают работники и посетители.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub kind: &'static str,
    pub at: Vec3,
    pub yaw: f32,
}

/// Комната в координатах относительно центра пола.
#[derive(Clone, Debug)]
pub struct Room {
    pub kind: RoomKind,
    pub kit: Kit,
    /// Места для людей: продавцы, врачи, посетители (`crowd/rooms.rs`).
    pub spots: Vec<Spot>,
}

/// Пульт отдела `slot` (0–8): сетка 3×3, у входа остаётся проход. Середина пульта от центра пола.
pub fn station(kind: RoomKind, slot: u8) -> Vec3 {
    let k = kind.dims();
    let (gx, gy) = (f32::from(slot % 3), f32::from(slot / 3));
    let sx = 15.0f32.min((k.w - 14.0) / 2.0);
    let sz = 14.0f32.min((k.d - 18.0) / 2.0);
    let zc = -k.d / 2.0 + 9.0 + sz;
    Vec3::new((gx - 1.0) * sx, 1.5, zc + (gy - 1.0) * sz)
}

/// Где появляется вошедший: ступни у двери, лицом в комнату (−Z).
pub fn entry(kind: RoomKind) -> Vec3 {
    Vec3::new(0.0, 0.0, kind.dims().d / 2.0 - 4.0)
}

/// Дверь (выход) от центра пола.
pub fn door(kind: RoomKind) -> Vec3 {
    Vec3::new(0.0, DOOR_H / 2.0, kind.dims().d / 2.0)
}

struct Builder {
    kit: Kit,
    spots: Vec<Spot>,
}

impl Builder {
    fn spot(&mut self, f: Frame, kind: &'static str, x: f32, z: f32, yaw: f32) {
        let (y, _, _) = f.rot.to_euler(bevy::math::EulerRot::YXZ);
        self.spots.push(Spot {
            kind,
            at: f.point(Vec3::new(x, 0.0, z)),
            yaw: y + yaw,
        });
    }

    fn plant(&mut self, f: Frame, x: f32, z: f32, s: f32) {
        let k = &mut self.kit;
        k.cyl(f, x, 0.0, z, 1.6 * s, 1.8 * s, rgb(190, 110, 70), Slate);
        k.ball(f, x, 2.6 * s, z, 2.6 * s, rgb(70, 150, 70), Grass);
        k.ball(
            f,
            x + 0.6 * s,
            3.4 * s,
            z - 0.3 * s,
            1.8 * s,
            rgb(90, 170, 80),
            Grass,
        );
    }

    fn chair(&mut self, f: Frame, x: f32, z: f32, angle: f32, color: Rgb) {
        let c = f.shift(x, 0.0, z).turn(angle);
        let k = &mut self.kit;
        k.bx(c, 0.0, 1.6, 0.0, 1.8, 0.3, 1.8, color, SmoothPlastic);
        k.bx(c, 0.0, 1.9, 0.8, 1.8, 1.8, 0.25, color, SmoothPlastic);
        k.cyl(c, 0.0, 0.0, 0.0, 1.6, 0.3, rgb(60, 60, 65), Metal);
    }

    fn lamp(&mut self, f: Frame, x: f32, y: f32, z: f32) {
        self.kit
            .bx(f, x, y, z, 4.0, 0.3, 4.0, rgb(255, 250, 235), Neon);
        self.kit.lights.push(f.point(Vec3::new(x, y - 0.5, z)));
    }
}

/// Полосы стены снизу вверх: (низ, верх, стекло).
pub(super) fn bands(k: Dims, front: bool) -> Vec<(f32, f32, bool)> {
    let h = k.h;
    match k.windows {
        Windows::Shop if front => {
            vec![(0.0, 1.2, false), (1.2, h - 2.6, true), (h - 2.6, h, false)]
        }
        // у магазина боковые и задняя стены глухие: там полки
        Windows::Shop => vec![(0.0, h, false)],
        Windows::High => vec![
            (0.0, h - 6.0, false),
            (h - 6.0, h - 1.6, true),
            (h - 1.6, h, false),
        ],
        Windows::Band => {
            let top = (h - 2.4).min(9.0);
            vec![(0.0, 3.2, false), (3.2, top, true), (top, h, false)]
        }
    }
}

/// Стена длиной `len` (ось X — вдоль стены, −Z — внутрь комнаты), у передней — дверной проём.
fn wall(b: &mut Builder, f: Frame, len: f32, k: Dims, color: Rgb, s: Surface, door: bool) {
    let t = 0.6;
    for (y0, y1, glass) in bands(k, door) {
        let mut pieces = vec![(-len / 2.0, len / 2.0)];
        if door && y0 < DOOR_H {
            pieces = vec![(-len / 2.0, -DOOR_W / 2.0), (DOOR_W / 2.0, len / 2.0)];
            if y1 > DOOR_H {
                let lintel = b
                    .kit
                    .bx(f, 0.0, DOOR_H, 0.0, DOOR_W, y1 - DOOR_H, t, color, s);
                lintel.solid();
                if glass {
                    lintel.glass();
                }
            }
        }
        for (a, z) in pieces {
            let p = b
                .kit
                .bx(f, (a + z) / 2.0, y0, 0.0, z - a, y1 - y0, t, color, s);
            p.solid();
            if glass {
                p.glass();
                let n = ((z - a) / 8.0).floor().max(1.0) as u32;
                for i in 0..=n {
                    let u = a + (z - a) * i as f32 / n as f32;
                    b.kit.bx(
                        f,
                        u,
                        y0,
                        0.0,
                        0.4,
                        y1 - y0,
                        t + 0.15,
                        rgb(70, 72, 80),
                        Metal,
                    );
                }
                b.kit.bx(
                    f,
                    (a + z) / 2.0,
                    y0 - 0.1,
                    -0.4,
                    z - a,
                    0.25,
                    0.5,
                    rgb(235, 235, 235),
                    SmoothPlastic,
                );
            }
        }
    }
}

/// Построить комнату вида здания. Отделы и их оборудование ставит [`super::equipment`].
pub fn build(building: Building) -> Room {
    let kind = RoomKind::of(building);
    let k = kind.dims();
    let (floor, floor_s, wall_c, wall_s, ceil) = kind.style();
    let o = Frame::at(Vec3::ZERO);
    let mut b = Builder {
        kit: Kit::default(),
        spots: Vec::new(),
    };
    let (hw, hd) = (k.w / 2.0, k.d / 2.0);
    b.kit
        .bx(o, 0.0, -0.4, 0.0, k.w, 0.4, k.d, floor, floor_s)
        .solid();
    b.kit
        .bx(o, 0.0, k.h, 0.0, k.w, 0.4, k.d, ceil, SmoothPlastic)
        .solid();
    wall(&mut b, o.shift(0.0, 0.0, hd), k.w, k, wall_c, wall_s, true);
    wall(
        &mut b,
        o.shift(0.0, 0.0, -hd).turn(PI),
        k.w,
        k,
        wall_c,
        wall_s,
        false,
    );
    wall(
        &mut b,
        o.shift(hw, 0.0, 0.0).turn(FRAC_PI_2),
        k.d,
        k,
        wall_c,
        wall_s,
        false,
    );
    wall(
        &mut b,
        o.shift(-hw, 0.0, 0.0).turn(-FRAC_PI_2),
        k.d,
        k,
        wall_c,
        wall_s,
        false,
    );
    let skirting = lerp(wall_c, rgb(60, 50, 40), 0.5);
    for (x, z, sx, sz) in [
        (0.0, hd - 0.4, k.w, 0.2),
        (0.0, -hd + 0.4, k.w, 0.2),
        (hw - 0.4, 0.0, 0.2, k.d),
        (-hw + 0.4, 0.0, 0.2, k.d),
    ] {
        b.kit.bx(o, x, 0.0, z, sx, 0.5, sz, skirting, SmoothPlastic);
    }
    // дверь: полотно со стеклом и ручкой, над ней «Выход»
    b.kit
        .bx(
            o,
            0.0,
            0.0,
            hd,
            DOOR_W - 0.2,
            DOOR_H - 0.1,
            0.4,
            rgb(110, 75, 45),
            Wood,
        )
        .solid();
    b.kit
        .bx(
            o,
            0.0,
            3.6,
            hd - 0.25,
            3.2,
            4.4,
            0.1,
            rgb(190, 220, 240),
            Glass,
        )
        .glass();
    b.kit.bx(
        o,
        2.2,
        4.0,
        hd - 0.35,
        0.3,
        0.3,
        0.5,
        rgb(220, 190, 80),
        Metal,
    );
    b.kit
        .sign(
            o,
            0.0,
            DOOR_H + 0.4,
            hd - 0.4,
            4.0,
            1.0,
            tr!("ВЫХОД"),
            rgb(30, 150, 70),
            rgb(255, 255, 255),
            true,
        )
        .paint
        .surface = Neon;
    // свет: панели на потолке
    let nx = (k.w / 18.0).floor().max(1.0) as u32;
    let nz = (k.d / 18.0).floor().max(1.0) as u32;
    for i in 0..=nx {
        for j in 0..=nz {
            let x = -hw + 6.0 + (k.w - 12.0) * i as f32 / nx as f32;
            let z = -hd + 6.0 + (k.d - 12.0) * j as f32 / nz as f32;
            b.lamp(o, x, k.h - 0.3, z);
        }
    }
    match kind {
        RoomKind::Shop => shop(&mut b, o, k, building),
        RoomKind::Showroom => showroom(&mut b, o, k),
        RoomKind::Hall => hall(&mut b, o, k),
        RoomKind::Lodge => lodge(&mut b, o, k, building),
        RoomKind::Lab => lab(&mut b, o, k),
        RoomKind::Garage => garage(&mut b, o, k),
        RoomKind::Office => office(&mut b, o, k, building),
        RoomKind::Mall => mall(&mut b, o, k),
        RoomKind::Lobby => lobby(&mut b, o, k),
        RoomKind::Clinic => clinic(&mut b, o, k),
    }
    Room {
        kind,
        kit: b.kit,
        spots: b.spots,
    }
}

const GOODS: [Rgb; 5] = [
    rgb(230, 70, 70),
    rgb(70, 150, 230),
    rgb(250, 200, 60),
    rgb(90, 190, 100),
    rgb(200, 110, 220),
];

fn shop(b: &mut Builder, o: Frame, k: Dims, building: Building) {
    let (hw, hd) = (k.w / 2.0, k.d / 2.0);
    // аптека — белые с зелёным полки, заправка — масла и закуски; вывеска по зданию
    let (title, accent) = match building {
        Building::Pharmacy => (tr!("АПТЕКА"), rgb(40, 170, 110)),
        Building::GasStation => (tr!("АЗС · МАГАЗИН"), rgb(220, 60, 50)),
        _ => (tr!("ОТКРЫТО"), rgb(80, 255, 140)),
    };
    for sx in [-1.0, 1.0] {
        let x = sx * (hw - 9.0);
        b.kit
            .bx(o, x, 0.0, hd - 5.0, 7.0, 2.6, 3.2, rgb(245, 240, 230), Wood)
            .solid();
        for i in 0..6 {
            let fi = i as f32;
            b.kit.bx(
                o,
                x - 2.6 + fi * 1.05,
                2.6,
                hd - 5.0 + ((i % 2) as f32 - 0.5) * 1.2,
                0.8,
                0.9 + (i % 3) as f32 * 0.3,
                0.8,
                GOODS[i % 5],
                SmoothPlastic,
            );
        }
        b.kit
            .sign(
                o,
                x,
                3.6,
                hd - 6.7,
                2.4,
                1.0,
                "−20%",
                rgb(230, 40, 60),
                rgb(255, 255, 255),
                false,
            )
            .tilt(-0.26, 0.0, 0.0);
        b.plant(o, sx * (hw - 2.5), hd - 2.5, 1.1);
    }
    b.kit.bx(
        o,
        0.0,
        0.0,
        hd - 2.2,
        5.0,
        0.06,
        3.0,
        rgb(160, 40, 50),
        Fabric,
    );
    b.kit
        .sign(
            o,
            -6.0,
            k.h - 4.2,
            hd - 0.9,
            5.0,
            1.6,
            title,
            rgb(20, 20, 30),
            accent,
            true,
        )
        .paint
        .surface = Neon;
    // полки по боковым стенам — высоко, над рядами пультов
    for sx in [-1.0f32, 1.0] {
        let mut z = -hd + 4.0;
        let mut n = 0usize;
        while z <= hd - 9.0 {
            b.kit.bx(
                o,
                sx * (hw - 0.9),
                6.2,
                z,
                1.2,
                0.25,
                5.0,
                rgb(200, 205, 210),
                Metal,
            );
            for i in 0..4 {
                b.kit.bx(
                    o,
                    sx * (hw - 0.9),
                    6.45,
                    z - 1.8 + i as f32 * 1.2,
                    0.8,
                    0.9,
                    0.8,
                    GOODS[(i + n) % 5],
                    SmoothPlastic,
                );
            }
            z += 6.0;
            n += 1;
        }
    }
}

fn car(b: &mut Builder, f: Frame, color: Rgb) {
    let k = &mut b.kit;
    k.bx(f, 0.0, 0.9, 0.0, 6.0, 1.8, 13.0, color, Metal).solid();
    k.bx(f, 0.0, 2.7, -0.6, 5.4, 1.8, 6.6, color, Metal);
    k.bx(f, 0.0, 2.8, -0.6, 5.5, 1.4, 6.0, rgb(40, 60, 80), Glass)
        .glass();
    for (x, z) in [(-2.8, -4.0), (2.8, -4.0), (-2.8, 4.0), (2.8, 4.0)] {
        k.log(f, x, 1.1, z, 0.9, 2.2, rgb(25, 25, 28), Rubber);
    }
    k.bx(f, -2.0, 1.4, 6.5, 1.2, 0.5, 0.1, rgb(255, 250, 220), Neon);
    k.bx(f, 2.0, 1.4, 6.5, 1.2, 0.5, 0.1, rgb(255, 250, 220), Neon);
}

fn showroom(b: &mut Builder, o: Frame, k: Dims) {
    let (hw, hd) = (k.w / 2.0, k.d / 2.0);
    b.kit
        .cyl(
            o,
            -15.0,
            0.0,
            hd - 6.0,
            0.4,
            15.0,
            rgb(60, 62, 70),
            DiamondPlate,
        )
        .solid();
    car(
        b,
        o.shift(-15.0, 0.4, hd - 6.0).turn(FRAC_PI_2 * 0.6),
        rgb(220, 40, 50),
    );
    let mut x = -hw + 3.0;
    while x <= hw - 3.0 {
        let c = if ((x / 6.0).floor() as i32) % 2 == 0 {
            rgb(230, 40, 50)
        } else {
            rgb(250, 220, 60)
        };
        b.kit
            .bx(o, x, k.h - 2.2, hd - 1.2, 1.4, 1.6, 0.1, c, SmoothPlastic);
        x += 6.0;
    }
    b.kit.sign(
        o,
        hw - 12.0,
        k.h - 4.4,
        hd - 0.9,
        9.0,
        2.0,
        tr!("АВТОСАЛОН"),
        rgb(30, 40, 60),
        rgb(255, 220, 80),
        true,
    );
    b.plant(o, hw - 3.0, hd - 3.0, 1.2);
}

fn hall(b: &mut Builder, o: Frame, k: Dims) {
    let (hw, hd) = (k.w / 2.0, k.d / 2.0);
    let yellow = rgb(250, 200, 40);
    for x in [-hw + 4.0, hw - 4.0] {
        b.kit
            .bx(o, x, 0.02, 0.0, 0.6, 0.03, k.d - 4.0, yellow, SmoothPlastic);
    }
    b.kit.bx(
        o,
        0.0,
        0.02,
        hd - 6.0,
        k.w - 8.0,
        0.03,
        0.6,
        yellow,
        SmoothPlastic,
    );
    for x in [-hw + 1.2, hw - 1.2] {
        b.kit.bx(
            o,
            x,
            k.h - 4.0,
            0.0,
            1.2,
            1.2,
            k.d - 2.0,
            rgb(240, 170, 30),
            Metal,
        );
    }
    // кран-балка с талью
    b.kit.bx(
        o,
        0.0,
        k.h - 4.2,
        -4.0,
        k.w - 2.0,
        1.4,
        1.6,
        rgb(240, 170, 30),
        Metal,
    );
    b.kit.bx(
        o,
        -6.0,
        k.h - 5.8,
        -4.0,
        2.0,
        1.4,
        1.6,
        rgb(60, 60, 65),
        Metal,
    );
    b.kit.bx(
        o,
        -6.0,
        k.h - 10.0,
        -4.0,
        0.15,
        4.2,
        0.15,
        rgb(40, 40, 40),
        Metal,
    );
    b.kit.bx(
        o,
        -6.0,
        k.h - 10.6,
        -4.0,
        1.0,
        0.6,
        1.0,
        rgb(230, 60, 40),
        Metal,
    );
    let pipes = [rgb(60, 120, 200), rgb(200, 60, 50), rgb(160, 165, 170)];
    for (i, c) in pipes.into_iter().enumerate() {
        let fi = i as f32;
        b.kit.log(
            o,
            0.0,
            k.h - 2.55 - fi * 1.4,
            -hd + 1.4 + fi * 0.2,
            k.w - 2.0,
            0.9,
            c,
            Metal,
        );
    }
    for sx in [-1.0, 1.0] {
        let x = sx * (hw - 3.0);
        b.kit
            .cyl(o, x, 0.0, hd - 9.0, 1.6, 0.7, rgb(220, 30, 30), Metal);
        b.kit
            .bx(
                o,
                x,
                0.0,
                hd - 4.0,
                3.2,
                0.5,
                3.2,
                rgb(170, 130, 80),
                WoodPlanks,
            )
            .solid();
        b.kit
            .bx(
                o,
                x,
                0.5,
                hd - 4.0,
                2.6,
                2.0,
                2.6,
                rgb(200, 160, 110),
                SmoothPlastic,
            )
            .solid();
    }
    b.kit.sign(
        o,
        0.0,
        k.h - 7.0,
        -hd + 0.9,
        12.0,
        2.0,
        tr!("ТЕХНИКА БЕЗОПАСНОСТИ — ПРЕЖДЕ ВСЕГО"),
        rgb(40, 120, 60),
        rgb(255, 255, 255),
        false,
    );
}

fn lodge(b: &mut Builder, o: Frame, k: Dims, building: Building) {
    let (hw, hd) = (k.w / 2.0, k.d / 2.0);
    // печка с трубой, вешалка с куртками, доска с картой участков, ковёр
    b.kit
        .bx(
            o,
            -hw + 3.0,
            0.0,
            hd - 4.0,
            2.6,
            2.6,
            2.6,
            rgb(50, 50, 55),
            Metal,
        )
        .solid();
    b.kit.bx(
        o,
        -hw + 3.0,
        2.6,
        hd - 4.0,
        0.8,
        k.h - 2.6,
        0.8,
        rgb(40, 40, 45),
        Metal,
    );
    b.kit.bx(
        o,
        -hw + 3.0,
        0.6,
        hd - 2.65,
        1.4,
        1.0,
        0.05,
        rgb(255, 140, 40),
        Neon,
    );
    b.kit.bx(
        o,
        hw - 2.0,
        0.0,
        hd - 3.0,
        0.3,
        5.6,
        0.3,
        rgb(110, 75, 45),
        Wood,
    );
    let coats = [rgb(200, 60, 40), rgb(60, 110, 60), rgb(240, 200, 50)];
    for (i, c) in coats.into_iter().enumerate() {
        let d = i as f32 - 1.0;
        b.kit.bx(
            o,
            hw - 2.0 + d * 0.5,
            4.6,
            hd - 3.0 + d * 0.5,
            0.9,
            1.6,
            0.3,
            c,
            Fabric,
        );
    }
    let title = match building {
        Building::Mine | Building::OilWell => tr!("КАРТА НЕДР"),
        Building::Forestry => tr!("КАРТА ДЕЛЯНОК"),
        Building::Quarry => tr!("ПЛАН КАРЬЕРА"),
        _ => tr!("КАРТА УЧАСТКОВ"),
    };
    b.kit.sign(
        o,
        0.0,
        6.0,
        -hd + 0.9,
        10.0,
        4.0,
        title,
        rgb(120, 160, 90),
        rgb(40, 50, 30),
        false,
    );
    b.kit.bx(
        o,
        0.0,
        0.02,
        hd - 6.0,
        10.0,
        0.05,
        6.0,
        rgb(150, 60, 50),
        Fabric,
    );
    b.plant(o, hw - 3.0, -hd + 3.0, 1.0);
}

fn lab(b: &mut Builder, o: Frame, k: Dims) {
    let (hw, hd) = (k.w / 2.0, k.d / 2.0);
    let glow = [
        rgb(80, 220, 120),
        rgb(80, 160, 255),
        rgb(240, 90, 200),
        rgb(250, 200, 60),
    ];
    for sx in [-1.0, 1.0] {
        b.kit
            .bx(
                o,
                sx * (hw - 1.2),
                0.0,
                hd - 6.0,
                1.6,
                7.0,
                4.0,
                rgb(235, 238, 242),
                SmoothPlastic,
            )
            .solid();
        for (i, c) in glow.into_iter().enumerate() {
            b.kit.ball(
                o,
                sx * (hw - 2.1),
                2.0 + i as f32 * 1.3,
                hd - 7.0 + (i % 2) as f32 * 2.0,
                0.7,
                c,
                Neon,
            );
        }
    }
    b.kit.sign(
        o,
        -8.0,
        6.5,
        -hd + 0.9,
        7.0,
        3.0,
        "H₂O + CO₂",
        rgb(40, 90, 160),
        rgb(255, 255, 255),
        false,
    );
    b.kit.sign(
        o,
        8.0,
        6.5,
        -hd + 0.9,
        7.0,
        3.0,
        "E = mc²",
        rgb(60, 60, 70),
        rgb(255, 255, 255),
        false,
    );
    // аварийный душ
    b.kit.bx(
        o,
        hw - 3.0,
        0.0,
        hd - 2.5,
        0.3,
        8.0,
        0.3,
        rgb(60, 180, 80),
        Metal,
    );
    b.kit.bx(
        o,
        hw - 3.0,
        8.0,
        hd - 3.2,
        1.6,
        0.3,
        1.6,
        rgb(60, 180, 80),
        Metal,
    );
    b.plant(o, -hw + 3.0, hd - 2.5, 1.0);
}

fn garage(b: &mut Builder, o: Frame, k: Dims) {
    let (hw, hd) = (k.w / 2.0, k.d / 2.0);
    b.kit.bx(
        o,
        0.0,
        3.0,
        -hd + 0.9,
        14.0,
        6.0,
        0.3,
        rgb(60, 70, 90),
        DiamondPlate,
    );
    for i in 0..7 {
        b.kit.bx(
            o,
            -6.0 + i as f32 * 2.0,
            4.0 + (i % 3) as f32 * 1.2,
            -hd + 1.1,
            0.3,
            1.6,
            0.2,
            rgb(220, 60, 40),
            Metal,
        );
    }
    let drums = [rgb(30, 90, 170), rgb(200, 50, 40), rgb(40, 140, 60)];
    for (i, c) in drums.into_iter().enumerate() {
        b.kit
            .cyl(
                o,
                hw - 3.0,
                0.0,
                -hd + 4.0 + i as f32 * 2.4,
                3.0,
                2.0,
                c,
                Metal,
            )
            .solid();
    }
    for i in 0..5 {
        b.kit
            .cyl(
                o,
                -hw + 3.0,
                i as f32 * 0.85,
                hd - 4.0,
                0.8,
                2.4,
                rgb(25, 25, 28),
                Rubber,
            )
            .solid();
    }
    let mut x = -hw + 8.0;
    while x <= hw - 8.0 {
        b.kit.bx(
            o,
            x,
            0.02,
            0.0,
            0.5,
            0.03,
            k.d - 10.0,
            rgb(240, 240, 240),
            SmoothPlastic,
        );
        x += 14.0;
    }
}

fn office(b: &mut Builder, o: Frame, k: Dims, building: Building) {
    let (hw, hd) = (k.w / 2.0, k.d / 2.0);
    b.kit.bx(
        o,
        0.0,
        0.02,
        0.0,
        k.w - 1.0,
        0.04,
        k.d - 1.0,
        rgb(90, 100, 120),
        Fabric,
    );
    let bank = building == Building::Bank;
    if !bank {
        // бизнес-центр сдаёт столы арендаторам: открытое пространство
        let screens = [rgb(60, 150, 255), rgb(80, 220, 160), rgb(250, 190, 70)];
        for (i, x) in [-4.0, 7.0, 18.0].into_iter().enumerate() {
            for (j, z) in [-15.0, -5.0, 5.0].into_iter().enumerate() {
                b.kit
                    .bx(o, x, 2.6, z, 6.0, 0.3, 3.0, rgb(235, 225, 205), Wood)
                    .solid();
                for lx in [-2.6, 2.6] {
                    b.kit
                        .bx(o, x + lx, 0.0, z, 0.3, 2.6, 2.6, rgb(80, 80, 85), Metal)
                        .solid();
                }
                b.kit.bx(
                    o,
                    x,
                    2.9,
                    z - 0.8,
                    0.3,
                    0.8,
                    0.3,
                    rgb(40, 40, 45),
                    SmoothPlastic,
                );
                b.kit.bx(
                    o,
                    x,
                    3.6,
                    z - 0.8,
                    2.6,
                    1.6,
                    0.15,
                    rgb(30, 30, 35),
                    SmoothPlastic,
                );
                b.kit.bx(
                    o,
                    x,
                    3.7,
                    z - 0.72,
                    2.3,
                    1.3,
                    0.05,
                    screens[(i + j) % 3],
                    Neon,
                );
                b.kit.bx(
                    o,
                    x,
                    2.9,
                    z + 0.3,
                    1.6,
                    0.1,
                    0.6,
                    rgb(50, 50, 55),
                    SmoothPlastic,
                );
                b.chair(o, x, z + 2.4, 0.0, rgb(40, 60, 110));
                b.spot(o, "desk", x, z + 2.4, 0.0);
            }
        }
    }
    // переговорная за стеклом в заднем левом углу
    let (mx, mz) = (-hw + 7.5, -hd + 7.5);
    b.kit
        .bx(
            o,
            mx,
            0.0,
            mz + 7.5,
            15.0,
            8.0,
            0.3,
            rgb(200, 220, 235),
            Glass,
        )
        .solid()
        .glass();
    b.kit
        .bx(
            o,
            mx + 7.5,
            0.0,
            mz + 2.5,
            0.3,
            8.0,
            10.0,
            rgb(200, 220, 235),
            Glass,
        )
        .solid()
        .glass();
    b.kit
        .bx(o, mx, 2.6, mz, 8.0, 0.3, 4.0, rgb(70, 50, 35), Wood);
    b.kit.cyl(o, mx, 0.0, mz, 2.6, 1.0, rgb(60, 60, 65), Metal);
    for cx in [-3.0, 0.0, 3.0] {
        b.chair(o, mx + cx, mz - 3.0, PI, rgb(30, 30, 35));
        b.chair(o, mx + cx, mz + 3.0, 0.0, rgb(30, 30, 35));
    }
    let plan = if bank {
        tr!("КУРСЫ ВАЛЮТ")
    } else {
        tr!("ПЛАН ПРОДАЖ ↑")
    };
    b.kit.sign(
        o,
        mx,
        4.0,
        -hd + 0.9,
        8.0,
        3.4,
        plan,
        rgb(250, 250, 250),
        rgb(40, 90, 200),
        false,
    );
    b.spot(o, "board", mx, -hd + 2.5, PI);
    // ресепшен, кулер, принтер, диван
    b.kit
        .bx(
            o,
            -hw + 7.0,
            0.0,
            hd - 6.0,
            8.0,
            3.4,
            2.4,
            rgb(240, 240, 245),
            SmoothPlastic,
        )
        .solid();
    b.kit.bx(
        o,
        -hw + 7.0,
        3.4,
        hd - 6.0,
        8.4,
        0.3,
        2.8,
        rgb(70, 130, 200),
        SmoothPlastic,
    );
    let title = if bank {
        tr!("БАНК")
    } else {
        tr!("БИЗНЕС-ЦЕНТР")
    };
    b.kit.sign(
        o,
        0.0,
        k.h - 3.6,
        hd - 0.9,
        10.0,
        1.8,
        title,
        rgb(30, 50, 90),
        rgb(255, 255, 255),
        true,
    );
    b.spot(o, "reception", -hw + 7.0, hd - 8.0, PI);
    b.kit
        .cyl(
            o,
            hw - 3.0,
            0.0,
            -hd + 3.0,
            3.0,
            1.6,
            rgb(240, 240, 245),
            SmoothPlastic,
        )
        .solid();
    b.kit
        .cyl(
            o,
            hw - 3.0,
            3.0,
            -hd + 3.0,
            1.8,
            1.4,
            rgb(120, 190, 240),
            Glass,
        )
        .glass();
    b.spot(o, "cooler", hw - 3.0, -hd + 5.5, 0.0);
    b.kit
        .bx(
            o,
            hw - 3.0,
            0.0,
            10.0,
            2.6,
            2.6,
            2.0,
            rgb(230, 230, 235),
            SmoothPlastic,
        )
        .solid();
    b.kit.bx(
        o,
        hw - 3.0,
        2.6,
        10.0,
        2.2,
        0.4,
        1.6,
        rgb(60, 60, 65),
        SmoothPlastic,
    );
    b.spot(o, "printer", hw - 5.5, 10.0, -FRAC_PI_2);
    b.kit
        .bx(
            o,
            hw - 8.0,
            0.0,
            hd - 4.0,
            8.0,
            1.6,
            3.0,
            rgb(200, 90, 60),
            Fabric,
        )
        .solid();
    b.kit.bx(
        o,
        hw - 8.0,
        1.6,
        hd - 2.8,
        8.0,
        2.0,
        0.8,
        rgb(200, 90, 60),
        Fabric,
    );
    b.spot(o, "sofa", hw - 8.0, hd - 4.4, 0.0);
    b.plant(o, -hw + 2.5, 12.0, 1.2);
    b.plant(o, hw - 2.5, hd - 8.0, 1.2);
}

const SHOPS: [(Key, Rgb); 6] = [
    (Key("МОДА"), rgb(230, 80, 150)),
    (Key("ГАДЖЕТЫ"), rgb(60, 140, 230)),
    (Key("ИГРУШКИ"), rgb(250, 190, 40)),
    (Key("КНИГИ"), rgb(90, 170, 90)),
    (Key("ОБУВЬ"), rgb(170, 100, 60)),
    (Key("СПОРТ"), rgb(230, 70, 60)),
];

fn boutique(b: &mut Builder, o: Frame, x: f32, z: f32, side: f32, (name, color): (Key, Rgb)) {
    // side: −1 — у левой стены, 1 — у правой; «вперёд» (−Z) — в проход
    let c = o.shift(x, 0.0, z).turn(side * FRAC_PI_2);
    let white = rgb(245, 245, 245);
    b.kit
        .bx(c, 0.0, 0.0, 4.5, 11.0, 9.0, 0.4, white, SmoothPlastic)
        .solid();
    for sx in [-5.5, 5.5] {
        b.kit
            .bx(c, sx, 0.0, 1.5, 0.4, 9.0, 6.0, white, SmoothPlastic)
            .solid();
    }
    b.kit.sign(
        c,
        0.0,
        7.2,
        -1.6,
        11.0,
        1.8,
        name,
        color,
        rgb(255, 255, 255),
        true,
    );
    for i in 0..5 {
        let stripe = if i % 2 == 0 { color } else { white };
        b.kit.bx(
            c,
            -4.4 + i as f32 * 2.2,
            6.4,
            -2.4,
            2.2,
            0.3,
            1.6,
            stripe,
            SmoothPlastic,
        );
    }
    b.kit
        .bx(
            c,
            0.0,
            0.0,
            0.5,
            6.0,
            3.0,
            1.6,
            lerp(color, white, 0.5),
            Wood,
        )
        .solid();
    for i in 0..6 {
        b.kit.bx(
            c,
            -4.5 + i as f32 * 1.8,
            4.0,
            3.8,
            1.2,
            1.2,
            0.8,
            lerp(color, rgb(30, 30, 30), (i % 3) as f32 * 0.25),
            SmoothPlastic,
        );
    }
    b.kit
        .bx(c, 0.0, 3.6, 3.9, 10.0, 0.2, 1.0, rgb(200, 200, 205), Metal);
    b.spot(c, "shop", 0.0, 2.6, 0.0);
    b.spot(c, "browse", 0.0, -2.2, PI);
}

fn mall(b: &mut Builder, o: Frame, k: Dims) {
    let (hw, hd) = (k.w / 2.0, k.d / 2.0);
    let marble = rgb(235, 228, 215);
    b.kit.bx(
        o,
        0.0,
        0.02,
        0.0,
        k.w - 1.0,
        0.03,
        k.d - 1.0,
        marble,
        Marble,
    );
    let mut z = -hd + 4.0;
    while z <= hd - 4.0 {
        b.kit.bx(
            o,
            0.0,
            0.04,
            z,
            k.w - 1.0,
            0.03,
            0.4,
            rgb(200, 180, 150),
            Marble,
        );
        z += 8.0;
    }
    for (i, z) in [-8.0, 6.0].into_iter().enumerate() {
        boutique(b, o, -hw + 5.0, z, -1.0, SHOPS[i * 2]);
        boutique(b, o, hw - 5.0, z, 1.0, SHOPS[i * 2 + 1]);
    }
    // галерея второго этажа вдоль задней стены, стеклянное ограждение, лавки наверху
    let (gy, gd) = (11.0, 13.0);
    b.kit
        .bx(
            o,
            0.0,
            gy - 0.6,
            -hd + gd / 2.0,
            k.w - 1.0,
            0.6,
            gd,
            marble,
            Marble,
        )
        .solid();
    for sx in [-1.0, 1.0] {
        let len = hw - 3.0;
        b.kit
            .bx(
                o,
                sx * (3.0 + len / 2.0),
                gy,
                -hd + gd,
                len,
                3.0,
                0.3,
                rgb(200, 225, 240),
                Glass,
            )
            .solid()
            .glass();
        b.kit.bx(
            o,
            sx * (3.0 + len / 2.0),
            gy + 3.0,
            -hd + gd,
            len,
            0.3,
            0.5,
            rgb(200, 200, 205),
            Metal,
        );
    }
    for (i, x) in [-14.0, 14.0].into_iter().enumerate() {
        let (name, color) = SHOPS[4 + i];
        let c = o.shift(x, gy, -hd + 1.0);
        b.kit.sign(
            c,
            0.0,
            5.4,
            0.3,
            10.0,
            1.6,
            name,
            color,
            rgb(255, 255, 255),
            false,
        );
        b.kit
            .bx(
                c,
                0.0,
                0.0,
                3.0,
                7.0,
                3.0,
                1.4,
                lerp(color, rgb(255, 255, 255), 0.5),
                Wood,
            )
            .solid();
        b.spot(c, "shop", 0.0, 1.4, PI);
    }
    for x in [-16.0, 16.0] {
        b.kit
            .cyl(
                o,
                x,
                0.0,
                -hd + gd - 0.5,
                gy - 0.6,
                1.4,
                rgb(230, 230, 235),
                Marble,
            )
            .solid();
    }
    // эскалатор: наклонная лента с поручнями; по ступеням-невидимкам можно подняться
    let (z0, z1) = (-hd + gd + 16.0, -hd + gd);
    let len = ((z0 - z1) * (z0 - z1) + gy * gy).sqrt();
    let ang = gy.atan2(z0 - z1);
    b.kit
        .mid(
            o,
            0.0,
            gy / 2.0 - 0.3,
            (z0 + z1) / 2.0,
            4.0,
            0.6,
            len,
            rgb(60, 60, 65),
            DiamondPlate,
        )
        .tilt(ang, 0.0, 0.0);
    for sx in [-2.2, 2.2] {
        b.kit
            .mid(
                o,
                sx,
                gy / 2.0 + 1.2,
                (z0 + z1) / 2.0,
                0.4,
                2.6,
                len,
                rgb(210, 220, 230),
                Glass,
            )
            .tilt(ang, 0.0, 0.0)
            .glass();
        // поручни не пускают сойти с ленты вбок
        b.kit
            .bx(
                o,
                sx,
                0.0,
                (z0 + z1) / 2.0,
                0.4,
                gy + 3.0,
                z0 - z1,
                rgb(0, 0, 0),
                SmoothPlastic,
            )
            .hidden();
    }
    let steps = 16;
    for i in 0..steps {
        let t = (i as f32 + 0.5) / steps as f32;
        let top = gy * (i + 1) as f32 / steps as f32;
        let z = z0 + (z1 - z0) * t;
        b.kit
            .bx(
                o,
                0.0,
                0.0,
                z,
                3.8,
                top,
                (z0 - z1) / steps as f32,
                rgb(0, 0, 0),
                SmoothPlastic,
            )
            .hidden();
    }
    // фудкорт: столики со стульями, киоск с кофе
    for (tx, tz) in [(-9.0, 10.0), (9.0, 10.0), (-9.0, 18.0), (9.0, 18.0)] {
        b.kit
            .cyl(o, tx, 0.0, tz, 2.6, 0.5, rgb(80, 80, 85), Metal)
            .solid();
        b.kit
            .cyl(o, tx, 2.6, tz, 0.25, 3.4, rgb(250, 250, 250), SmoothPlastic);
        for a in [0.0, PI] {
            let (x, z) = (tx + a.sin() * 2.4, tz + a.cos() * 2.4);
            b.chair(o, x, z, a, rgb(240, 120, 60));
            b.spot(o, "table", x, z, a);
        }
    }
    b.kit
        .bx(o, 0.0, 0.0, 14.0, 5.0, 3.2, 3.0, rgb(120, 70, 40), Wood)
        .solid();
    b.kit.sign(
        o,
        0.0,
        5.6,
        14.0,
        5.0,
        1.4,
        tr!("КОФЕ"),
        rgb(70, 40, 25),
        rgb(255, 230, 180),
        false,
    );
    b.spot(o, "shop", 0.0, 11.8, 0.0);
    for x in [-6.0, 6.0] {
        // скамейка
        b.kit
            .bx(o, x, 1.4, 4.0, 6.0, 0.4, 1.8, rgb(150, 105, 65), WoodPlanks)
            .solid();
        b.kit
            .bx(o, x, 1.8, 4.9, 6.0, 1.8, 0.3, rgb(150, 105, 65), WoodPlanks);
        for lx in [-2.6, 2.6] {
            b.kit
                .bx(o, x + lx, 0.0, 4.0, 0.3, 1.4, 1.6, rgb(60, 60, 65), Metal);
        }
        b.spot(o, "bench", x, 4.0, PI);
        b.plant(o, x * 2.6, 0.0, 1.3);
    }
    b.kit.sign(
        o,
        0.0,
        k.h - 4.0,
        hd - 0.9,
        14.0,
        2.4,
        tr!("ТОРГОВЫЙ ЦЕНТР"),
        rgb(150, 40, 90),
        rgb(255, 240, 250),
        true,
    );
    b.lamp(o, 0.0, k.h - 0.6, -hd + gd / 2.0);
}

fn lobby(b: &mut Builder, o: Frame, k: Dims) {
    let (hw, hd) = (k.w / 2.0, k.d / 2.0);
    b.kit.bx(
        o,
        0.0,
        0.02,
        2.0,
        10.0,
        0.05,
        14.0,
        rgb(140, 40, 50),
        Fabric,
    );
    for i in 0..12 {
        b.kit.bx(
            o,
            -hw + 0.9,
            2.0 + (i / 4) as f32 * 1.4,
            -hd + 6.0 + (i % 4) as f32 * 1.6,
            0.4,
            1.2,
            1.4,
            rgb(160, 165, 175),
            Metal,
        );
    }
    for x in [-5.0, 5.0] {
        b.kit.bx(
            o,
            x,
            0.0,
            -hd + 0.75,
            6.0,
            9.0,
            0.3,
            rgb(190, 195, 205),
            Metal,
        );
        b.kit.bx(
            o,
            x,
            0.0,
            -hd + 0.95,
            0.15,
            8.0,
            0.2,
            rgb(90, 95, 105),
            Metal,
        );
        b.kit
            .bx(o, x, 9.4, -hd + 0.9, 2.0, 0.8, 0.2, rgb(255, 120, 40), Neon);
        b.spot(o, "lift", x, -hd + 3.0, PI);
    }
    b.kit
        .bx(
            o,
            hw - 6.0,
            0.0,
            hd - 7.0,
            7.0,
            3.2,
            2.2,
            rgb(110, 75, 45),
            Wood,
        )
        .solid();
    b.spot(o, "reception", hw - 6.0, hd - 9.0, PI);
    b.kit
        .bx(
            o,
            -hw + 6.0,
            0.0,
            hd - 4.0,
            7.0,
            1.6,
            3.0,
            rgb(70, 110, 150),
            Fabric,
        )
        .solid();
    b.kit.bx(
        o,
        -hw + 6.0,
        1.6,
        hd - 2.8,
        7.0,
        2.0,
        0.8,
        rgb(70, 110, 150),
        Fabric,
    );
    b.spot(o, "sofa", -hw + 6.0, hd - 4.4, 0.0);
    // лестница вдоль правой стены: по ней можно подняться
    for i in 0..8 {
        let fi = i as f32;
        b.kit
            .bx(
                o,
                hw - 2.5,
                0.0,
                -hd + 14.0 - fi * 1.4,
                4.0,
                1.0 + fi,
                1.4,
                rgb(200, 195, 185),
                Concrete,
            )
            .solid();
    }
    b.plant(o, -hw + 2.5, hd - 8.0, 1.3);
    b.kit.sign(
        o,
        0.0,
        k.h - 3.6,
        hd - 0.9,
        8.0,
        1.6,
        tr!("ДОБРО ПОЖАЛОВАТЬ"),
        rgb(60, 40, 30),
        rgb(255, 220, 160),
        true,
    );
}

fn clinic(b: &mut Builder, o: Frame, k: Dims) {
    let (hw, hd) = (k.w / 2.0, k.d / 2.0);
    let green = rgb(60, 170, 120);
    b.kit.bx(
        o,
        0.0,
        0.02,
        0.0,
        k.w - 1.0,
        0.03,
        k.d - 1.0,
        rgb(220, 235, 235),
        SmoothPlastic,
    );
    b.kit
        .bx(
            o,
            -hw + 8.0,
            0.0,
            hd - 8.0,
            10.0,
            3.4,
            2.4,
            rgb(250, 250, 250),
            SmoothPlastic,
        )
        .solid();
    b.kit.bx(
        o,
        -hw + 8.0,
        3.4,
        hd - 8.0,
        10.4,
        0.3,
        2.8,
        green,
        SmoothPlastic,
    );
    b.kit.sign(
        o,
        -hw + 8.0,
        5.2,
        hd - 9.3,
        7.0,
        1.4,
        tr!("РЕГИСТРАТУРА"),
        green,
        rgb(255, 255, 255),
        false,
    );
    b.spot(o, "reception", -hw + 8.0, hd - 10.4, PI);
    for row in 0..2 {
        for i in 0..5 {
            let (x, z) = (2.0 + i as f32 * 2.4, 4.0 + row as f32 * 5.0);
            b.chair(o, x, z, 0.0, rgb(70, 140, 200));
            b.spot(o, "chair", x, z, 0.0);
        }
    }
    for (name, x) in [
        (tr!("ТЕРАПЕВТ"), -14.0),
        (tr!("ХИРУРГ"), 0.0),
        (tr!("ПЕДИАТР"), 14.0),
    ] {
        b.kit.bx(
            o,
            x,
            0.0,
            -hd + 0.75,
            4.0,
            8.0,
            0.3,
            rgb(240, 240, 245),
            SmoothPlastic,
        );
        b.kit.bx(
            o,
            x + 1.4,
            3.6,
            -hd + 0.95,
            0.5,
            0.3,
            0.3,
            rgb(180, 180, 185),
            Metal,
        );
        b.kit.sign(
            o,
            x,
            8.4,
            -hd + 0.9,
            6.0,
            1.2,
            name,
            rgb(40, 110, 170),
            rgb(255, 255, 255),
            false,
        );
        b.spot(o, "doctor", x, -hd + 3.0, PI);
    }
    b.kit
        .bx(
            o,
            hw - 6.0,
            0.0,
            -6.0,
            7.0,
            2.4,
            3.0,
            rgb(250, 250, 250),
            SmoothPlastic,
        )
        .solid();
    b.kit.bx(
        o,
        hw - 9.0,
        2.4,
        -6.0,
        1.6,
        0.6,
        2.6,
        rgb(220, 240, 255),
        SmoothPlastic,
    );
    b.kit
        .bx(
            o,
            hw - 6.0,
            0.0,
            -3.8,
            8.0,
            7.0,
            0.2,
            rgb(160, 210, 200),
            Fabric,
        )
        .glass();
    let cross = rgb(60, 220, 120);
    b.kit
        .bx(o, 0.0, k.h - 4.6, hd - 0.9, 1.2, 3.6, 0.3, cross, Neon);
    b.kit
        .bx(o, 0.0, k.h - 3.4, hd - 0.9, 3.6, 1.2, 0.3, cross, Neon);
    b.kit
        .bx(
            o,
            hw - 2.5,
            0.0,
            hd - 5.0,
            2.6,
            6.0,
            2.0,
            rgb(40, 120, 200),
            SmoothPlastic,
        )
        .solid();
    b.kit.bx(
        o,
        hw - 2.5,
        2.5,
        hd - 6.02,
        2.0,
        2.6,
        0.05,
        rgb(160, 220, 255),
        Neon,
    );
    b.plant(o, -hw + 2.5, -hd + 3.0, 1.2);
}

/// Пульт отдела: тёмная стойка с экраном, как `Station_N` в `World.lua`.
pub fn desk(kit: &mut Kit, at: Vec3) {
    let f = Frame::at(at - Vec3::Y * 1.5);
    kit.bx(
        f,
        0.0,
        0.0,
        0.0,
        3.4,
        3.0,
        1.6,
        rgb(45, 52, 66),
        SmoothPlastic,
    )
    .solid();
    kit.bx(
        f,
        0.0,
        3.0,
        -0.2,
        2.6,
        1.6,
        0.2,
        rgb(30, 34, 44),
        SmoothPlastic,
    )
    .tilt(-0.3, 0.0, 0.0);
    kit.bx(f, 0.0, 3.1, -0.08, 2.3, 1.3, 0.05, rgb(70, 170, 255), Neon)
        .tilt(-0.3, 0.0, 0.0);
}

/// Есть ли у здания рабочие места.
pub fn has_stations(b: Building) -> bool {
    b.def().property.is_none() && !b.def().units.is_empty()
}

/// Отдел, оборудование которого ставится в эту комнату (для проверки).
pub fn units_of(b: Building) -> &'static [UnitKind] {
    b.def().units
}
