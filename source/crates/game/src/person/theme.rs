//! Оформление комнаты по облику здания (`Rooms.theme`): цвет пола, стен и потолка, ковровая дорожка,
//! карниз и молдинг, эмблема на задней стене, украшения под потолком, пара фигур у входа и свой декор
//! премиум-банков. Всё это сквозное: люди ходят, как в обычной комнате.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_3, FRAC_PI_4, FRAC_PI_6, PI, TAU};

use bevy::math::{Quat, Vec3};
use di_core::cosmetics::{Premium, Series, Skin};

use super::{
    room::{DOOR_W, Dims, Room, RoomKind, Windows, bands},
    shapes::{Frame, Kit, rgb},
};
use crate::city::{
    catalog::{Paint, Rgb},
    surface::Surface::{self, *},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Pink,
    Choc,
    Silver,
    Gold,
    Money,
}

struct Theme {
    kind: Kind,
    floor: (Rgb, Surface),
    wall: (Rgb, Surface),
    ceil: Rgb,
    trim: Rgb,
    accent: Rgb,
    carpet: Rgb,
    edge: Rgb,
}

const WHITE: Rgb = rgb(255, 255, 255);
const BLACK: Rgb = rgb(25, 22, 28);
const COIN: Rgb = rgb(255, 200, 60);
const CRYSTAL: Rgb = rgb(220, 240, 255);

fn theme(skin: Skin) -> Theme {
    let kind = match skin {
        Skin::Series(Series::Pink) | Skin::Premium(Premium::PinkOffice | Premium::PiggyBank) => {
            Kind::Pink
        }
        Skin::Series(Series::Chocolate) | Skin::Premium(Premium::Poop) => Kind::Choc,
        Skin::Series(Series::Silver) | Skin::Premium(Premium::Twist | Premium::CrystalBank) => {
            Kind::Silver
        }
        Skin::Series(Series::Gold) | Skin::Premium(Premium::GoldSky | Premium::VaultBank) => {
            Kind::Gold
        }
        Skin::Premium(Premium::MoneyBag) => Kind::Money,
    };
    match kind {
        Kind::Pink => Theme {
            kind,
            floor: (rgb(255, 214, 230), SmoothPlastic),
            wall: (rgb(255, 196, 220), SmoothPlastic),
            ceil: rgb(255, 242, 248),
            trim: rgb(255, 250, 252),
            accent: rgb(255, 80, 160),
            carpet: rgb(255, 120, 180),
            edge: rgb(255, 250, 252),
        },
        Kind::Choc => Theme {
            kind,
            floor: (rgb(96, 58, 32), WoodPlanks),
            wall: (rgb(150, 98, 60), SmoothPlastic),
            ceil: rgb(246, 232, 208),
            trim: rgb(246, 232, 208),
            accent: rgb(255, 120, 170),
            carpet: rgb(240, 222, 192),
            edge: rgb(110, 66, 36),
        },
        Kind::Silver => Theme {
            kind,
            floor: (rgb(64, 68, 78), DiamondPlate),
            wall: (rgb(212, 216, 224), Metal),
            ceil: rgb(232, 234, 238),
            trim: rgb(170, 176, 186),
            accent: rgb(110, 210, 255),
            carpet: rgb(40, 60, 110),
            edge: rgb(200, 205, 214),
        },
        Kind::Gold => Theme {
            kind,
            floor: (rgb(238, 230, 212), Marble),
            wall: (rgb(248, 238, 210), SmoothPlastic),
            ceil: rgb(255, 249, 230),
            trim: rgb(225, 180, 60),
            accent: rgb(255, 210, 80),
            carpet: rgb(170, 25, 40),
            edge: rgb(230, 185, 65),
        },
        Kind::Money => Theme {
            kind,
            floor: (rgb(36, 78, 54), Marble),
            wall: (rgb(222, 236, 214), SmoothPlastic),
            ceil: rgb(246, 250, 240),
            trim: rgb(226, 182, 62),
            accent: rgb(70, 175, 95),
            carpet: rgb(28, 108, 60),
            edge: rgb(226, 182, 62),
        },
    }
}

/// Перекрасить комнату под облик здания и добавить убранство.
pub fn dress(room: &mut Room, skin: Skin) {
    let t = &theme(skin);
    let k = room.kind.dims();
    let (_, _, wall_c, wall_s, _) = room.kind.style();
    let wall = Paint::new(wall_c, wall_s);
    let kit = &mut room.kit;
    for (i, p) in kit.parts.iter_mut().enumerate() {
        let rug = p.size.y <= 0.3 && p.size.x * p.size.z > 300.0 && p.center.y < 0.4;
        let (color, surface) = match i {
            0 => t.floor,
            1 => (t.ceil, SmoothPlastic),
            _ if p.solid && p.paint == wall => t.wall,
            _ if rug => t.floor,
            _ => continue,
        };
        p.paint = Paint::new(color, surface);
    }

    let o = Frame::at(Vec3::ZERO);
    let (hw, hd) = (k.w / 2.0, k.d / 2.0);
    // ковровая дорожка от двери с каймой
    let run = (k.d * 0.4).min(14.0);
    let z = hd - 0.4 - run / 2.0;
    let pile = if t.kind == Kind::Pink {
        SmoothPlastic
    } else {
        Fabric
    };
    kit.bx(o, 0.0, 0.0, z, 6.4, 0.12, run, t.edge, SmoothPlastic);
    kit.bx(o, 0.0, 0.0, z, 5.4, 0.16, run - 0.6, t.carpet, pile);
    // карниз под потолком по всем стенам, молдинг — по глухим: на передней дверь и витрины
    let gilt = if t.kind == Kind::Gold {
        Foil
    } else {
        SmoothPlastic
    };
    for (x, z, sx, sz, front) in [
        (0.0, hd - 0.5, k.w, 0.4, true),
        (0.0, -hd + 0.5, k.w, 0.4, false),
        (hw - 0.5, 0.0, 0.4, k.d, false),
        (-hw + 0.5, 0.0, 0.4, k.d, false),
    ] {
        kit.bx(o, x, k.h - 0.7, z, sx, 0.5, sz, t.trim, gilt);
        if t.kind == Kind::Silver {
            let (sx, y) = (sx * 0.98 + 0.01, k.h - 0.85);
            kit.bx(o, x, y, z, sx, 0.15, sz, t.accent, Neon);
        }
        if !front {
            kit.bx(o, x, 2.5, z, sx, 0.3, sz, t.trim, gilt);
        }
    }
    let (y, size) = emblem_place(k);
    emblem(kit, o.shift(0.0, y, -hd + 0.75), size, t);
    // под потолком — между светильниками
    let nx = (k.w / 18.0).floor().max(1.0);
    let nz = (k.d / 18.0).floor().max(1.0);
    for i in 0..nx as u32 {
        for j in 0..nz as u32 {
            let x = -hw + 6.0 + (k.w - 12.0) * (i as f32 + 0.5) / nx;
            let z = -hd + 6.0 + (k.d - 12.0) * (j as f32 + 0.5) / nz;
            hanging(kit, o.shift(x, k.h, z), x, z, t);
        }
    }
    for side in [-1.0, 1.0] {
        greeter(kit, o.shift(side * (DOOR_W / 2.0 + 2.2), 0.0, hd - 2.0), t);
    }
    if let (RoomKind::Office, Skin::Premium(premium)) = (room.kind, skin) {
        bank(kit, o, k, premium, t);
    }
}

/// Высота и размер эмблемы: в глухой полосе задней стены.
fn emblem_place(k: Dims) -> (f32, f32) {
    let bands = bands(k, false);
    match k.windows {
        Windows::Shop => (k.h - 4.2, 5.0),
        // под окнами
        Windows::High => (bands[0].1 - 3.5, 5.0),
        // над окнами, под карнизом
        Windows::Band => {
            let (low, high) = (bands[2].0, k.h - 0.8);
            ((low + high) / 2.0, ((high - low) * 0.9).clamp(2.4, 5.0))
        }
    }
}

/// Диск толщиной `th` лицом к +Z системы `f`.
#[allow(clippy::too_many_arguments)]
fn disc(kit: &mut Kit, f: Frame, z: f32, d: f32, th: f32, color: Rgb, s: Surface) {
    kit.cyl(f, 0.0, -th / 2.0, z, th, d, color, s)
        .tilt(FRAC_PI_2, 0.0, 0.0);
}

/// Пирамидка золотых слитков в три ряда.
fn bars(kit: &mut Kit, f: Frame, color: Rgb) {
    for row in 0..3 {
        let count = 3 - row;
        for i in 0..count {
            let x = (i as f32 - (count - 1) as f32 / 2.0) * 0.85;
            kit.bx(f, x, row as f32 * 0.45, 0.0, 0.8, 0.45, 1.5, color, Foil);
        }
    }
}

fn heart(kit: &mut Kit, f: Frame, size: f32, color: Rgb) {
    let r = size * 0.29;
    for side in [-1.0, 1.0] {
        kit.ball(f, side * r * 0.95, r * 0.35, 0.0, r * 2.0, color, Neon);
    }
    let (y, w) = (-r * 0.55, r * 2.05);
    kit.mid(f, 0.0, y, 0.0, w, w, r * 1.6, color, Neon)
        .tilt(0.0, 0.0, FRAC_PI_4);
}

/// Весёлая какашка из шаров с глазками; начало `f` — низ.
fn poop(kit: &mut Kit, f: Frame, s: f32) {
    let brown = rgb(120, 72, 38);
    for (y, d) in [(1.2, 2.4), (1.95, 1.85), (2.55, 1.3), (3.0, 0.75)] {
        kit.ball(f, 0.0, y * s, 0.0, d * s, brown, SmoothPlastic);
    }
    for side in [-0.32, 0.32] {
        let x = side * s;
        kit.ball(f, x, 2.08 * s, 0.82 * s, 0.5 * s, WHITE, SmoothPlastic);
        kit.ball(f, x, 2.04 * s, 1.0 * s, 0.24 * s, BLACK, SmoothPlastic);
    }
    let mouth = rgb(40, 20, 15);
    let (y, z) = (1.5 * s, 1.12 * s);
    kit.mid(
        f,
        0.0,
        y,
        z,
        0.7 * s,
        0.22 * s,
        0.2 * s,
        mouth,
        SmoothPlastic,
    );
}

fn emblem(kit: &mut Kit, f: Frame, s: f32, t: &Theme) {
    match t.kind {
        Kind::Pink => heart(kit, f, s, t.accent),
        Kind::Money => {
            disc(kit, f, 0.0, s, 0.5, t.trim, Foil);
            dollar(kit, f.shift(0.0, 0.0, 0.3), s * 0.62, t.accent);
        }
        Kind::Choc => {
            // шары выступают далеко: отодвинуть от стены и чуть наклонить вперёд
            let s = s / 2.6;
            let mut c = f.shift(0.0, -1.8 * s, 1.3 * s);
            c.rot *= Quat::from_rotation_x(0.12);
            poop(kit, c, s);
        }
        Kind::Silver => {
            for i in 0..4u8 {
                let len = s * if i % 2 == 0 { 1.0 } else { 0.6 };
                kit.mid(f, 0.0, 0.0, 0.0, len, 0.35, 0.3, t.trim, Metal)
                    .tilt(0.0, 0.0, f32::from(i) * FRAC_PI_4);
            }
            kit.ball(f, 0.0, 0.0, 0.0, s * 0.3, t.accent, Neon);
        }
        Kind::Gold => {
            kit.mid(f, 0.0, -s * 0.2, 0.0, s, s * 0.28, 0.4, t.trim, Foil);
            for i in -2..=2i8 {
                let (x, even) = (f32::from(i) * s * 0.2, i % 2 == 0);
                let (tooth, gem) = if even { (0.02, 0.2) } else { (-0.04, 0.14) };
                kit.mid(f, x, s * tooth, 0.0, s * 0.2, s * 0.2, 0.35, t.trim, Foil)
                    .tilt(0.0, 0.0, FRAC_PI_4);
                let color = if i == 0 {
                    rgb(220, 30, 60)
                } else {
                    rgb(60, 140, 255)
                };
                kit.ball(f, x, s * gem, 0.1, 0.45, color, Neon);
            }
        }
    }
}

/// Знак доллара высотой `s` лицом к +Z: в оригинале это надпись, здесь — детали.
fn dollar(kit: &mut Kit, f: Frame, s: f32, color: Rgb) {
    let (w, h, line) = (s * 0.56, s * 0.76, s * 0.13);
    let mut bar = |x: f32, y: f32, sx: f32, sy: f32| {
        kit.mid(f, x, y, 0.0, sx, sy, 0.12, color, SmoothPlastic);
    };
    for y in [-1.0, 0.0, 1.0] {
        bar(0.0, y * (h - line) / 2.0, w, line);
    }
    for side in [-1.0, 1.0] {
        let (x, y) = (-side * (w - line) / 2.0, side * h / 4.0);
        bar(x, y, line, h / 2.0);
    }
    bar(0.0, 0.0, line * 0.8, s);
}

/// Украшение под потолком: `f` — точка потолка, `x` и `z` — её место, от него длина нитки.
fn hanging(kit: &mut Kit, f: Frame, x: f32, z: f32, t: &Theme) {
    let around = |i: u8, n: u8| (f32::from(i) * TAU / f32::from(n)).sin_cos();
    let thread = |kit: &mut Kit, len: f32| {
        kit.bx(f, 0.0, -len, 0.0, 0.06, len, 0.06, WHITE, SmoothPlastic);
    };
    match t.kind {
        Kind::Gold => {
            // люстра: стержень, чаша, рожки со свечами и хрустальные капли
            kit.cyl(f, 0.0, -1.6, 0.0, 1.6, 0.15, t.trim, Metal);
            kit.ball(f, 0.0, -2.0, 0.0, 1.3, t.trim, Foil);
            kit.ball(f, 0.0, -2.8, 0.0, 0.7, CRYSTAL, Glass).glass();
            for i in 0..8 {
                let (sin, cos) = around(i, 8);
                let turn = -f32::from(i) * FRAC_PI_4;
                kit.mid(
                    f,
                    cos * 0.95,
                    -2.0,
                    sin * 0.95,
                    1.9,
                    0.18,
                    0.18,
                    t.trim,
                    Foil,
                )
                .tilt(0.0, turn, 0.0);
                let (px, pz) = (cos * 1.9, sin * 1.9);
                kit.cyl(
                    f,
                    px,
                    -2.0,
                    pz,
                    0.75,
                    0.25,
                    rgb(255, 250, 240),
                    SmoothPlastic,
                );
                kit.ball(f, px, -1.1, pz, 0.3, rgb(255, 220, 140), Neon);
                let (sin, cos) = (0.4 - turn).sin_cos();
                kit.ball(f, cos * 1.5, -2.6, sin * 1.5, 0.4, CRYSTAL, Glass)
                    .glass();
            }
        }
        Kind::Money => {
            // веер купюр
            let len = 1.4 + (x * 5.0 + z * 3.0).abs() % 2.0;
            thread(kit, len);
            for i in 0..3u8 {
                kit.mid(
                    f,
                    0.0,
                    -len - 0.6,
                    0.0,
                    2.6,
                    1.2,
                    0.08,
                    t.accent,
                    SmoothPlastic,
                )
                .tilt(0.0, f32::from(i) * FRAC_PI_3, 0.0);
            }
            kit.bx(f, 0.0, -len - 0.75, 0.0, 0.5, 0.3, 0.5, t.trim, Foil);
        }
        Kind::Pink => {
            let len = 1.5 + (x * 7.0 + z * 3.0).abs() % 2.5;
            thread(kit, len);
            heart(kit, f.shift(0.0, -len - 0.8, 0.0), 1.8, t.accent);
        }
        Kind::Choc => {
            // конфета-фонарик в фантике
            let len = 1.4 + (x * 5.0 + z * 3.0).abs() % 2.0;
            thread(kit, len);
            let y = -len - 0.6;
            kit.ball(f, 0.0, y, 0.0, 1.2, rgb(255, 245, 220), Neon);
            for side in [-0.85, 0.85] {
                kit.mid(f, side, y, 0.0, 0.62, 0.62, 0.5, t.accent, SmoothPlastic)
                    .tilt(0.0, 0.0, FRAC_PI_4);
            }
        }
        Kind::Silver => {
            // хромированное кольцо с неоновым светом
            kit.cyl(f, 0.0, -1.2, 0.0, 1.2, 0.12, t.trim, Metal);
            kit.cyl(f, 0.0, -1.5, 0.0, 0.3, 3.2, t.trim, Metal);
            kit.cyl(f, 0.0, -1.54, 0.0, 0.32, 2.6, t.accent, Neon);
        }
    }
}

/// Фигура сбоку от двери; `f` — её место на полу.
fn greeter(kit: &mut Kit, f: Frame, t: &Theme) {
    match t.kind {
        Kind::Pink => {
            // пуф и ваза с цветами
            kit.cyl(f, 0.0, 0.0, 0.0, 1.2, 2.4, t.carpet, SmoothPlastic);
            kit.cyl(f, 0.0, 1.2, 0.0, 1.4, 0.9, WHITE, SmoothPlastic);
            for i in 0..5u8 {
                let (sin, cos) = (f32::from(i) * TAU / 5.0).sin_cos();
                let color = if i % 2 == 0 {
                    t.accent
                } else {
                    rgb(255, 240, 120)
                };
                kit.ball(f, cos * 0.45, 2.9, sin * 0.45, 0.6, color, SmoothPlastic);
            }
            kit.ball(f, 0.0, 3.1, 0.0, 0.6, WHITE, SmoothPlastic);
        }
        Kind::Money => {
            kit.bx(f, 0.0, 0.0, 0.0, 2.6, 1.6, 2.6, t.carpet, Marble);
            bars(kit, f.shift(0.0, 1.6, 0.0), t.trim);
        }
        Kind::Choc => {
            kit.cyl(f, 0.0, 0.0, 0.0, 1.6, 2.4, t.trim, SmoothPlastic);
            // лицом в комнату, а не к двери
            poop(kit, f.shift(0.0, 1.6, 0.0).turn(PI), 0.75);
        }
        Kind::Silver => {
            // зеркальный шар на хромированной тумбе
            kit.cyl(f, 0.0, 0.0, 0.0, 2.6, 1.6, t.trim, Metal);
            kit.ball(f, 0.0, 3.7, 0.0, 2.2, rgb(235, 240, 248), Metal);
        }
        Kind::Gold => {
            // колонна с вазой
            kit.bx(f, 0.0, 0.0, 0.0, 2.2, 0.5, 2.2, t.trim, Foil);
            kit.cyl(f, 0.0, 0.5, 0.0, 3.2, 1.4, rgb(250, 246, 236), Marble);
            kit.bx(f, 0.0, 3.7, 0.0, 2.0, 0.4, 2.0, t.trim, Foil);
            kit.ball(f, 0.0, 4.9, 0.0, 1.6, t.trim, Foil);
        }
    }
}

/// Премиум-банки: свой декор у левой стены.
fn bank(kit: &mut Kit, o: Frame, k: Dims, premium: Premium, t: &Theme) {
    let hw = k.w / 2.0;
    match premium {
        Premium::VaultBank => {
            // дверь хранилища со штурвалом; +Z системы — в комнату
            let c = o.shift(-hw + 0.9, 5.6, 1.0).turn(FRAC_PI_2);
            disc(kit, c, 0.0, 10.4, 0.6, t.trim, Foil);
            disc(kit, c, 0.35, 9.4, 0.1, t.accent, Neon);
            disc(kit, c, 0.75, 8.8, 0.7, rgb(150, 156, 166), DiamondPlate);
            for i in 0..12u8 {
                let (sin, cos) = (f32::from(i) * FRAC_PI_6).sin_cos();
                kit.ball(c, cos * 3.8, sin * 3.8, 1.2, 0.6, rgb(120, 126, 136), Metal);
            }
            disc(kit, c, 1.4, 1.6, 0.5, t.trim, Foil);
            for i in 0..3u8 {
                kit.mid(c, 0.0, 0.0, 1.5, 5.2, 0.35, 0.35, t.trim, Foil)
                    .tilt(0.0, 0.0, f32::from(i) * FRAC_PI_3);
            }
            for i in 0..6u8 {
                let (sin, cos) = (f32::from(i) * FRAC_PI_3).sin_cos();
                kit.ball(c, cos * 2.7, sin * 2.7, 1.5, 0.7, t.trim, Foil);
            }
            for y in [-3.2, 2.0] {
                kit.bx(c, -4.9, y, 0.9, 1.4, 1.2, 1.2, rgb(70, 72, 78), Metal);
            }
            for z in [-6.5, 8.5] {
                let f = o.shift(-hw + 2.2, 0.0, z);
                kit.bx(f, 0.0, 0.0, 0.0, 2.8, 0.6, 3.4, t.carpet, Marble);
                bars(kit, f.shift(0.0, 0.6, 0.0), t.trim);
            }
        }
        Premium::CrystalBank => {
            // табло котировок и хрустальные друзы на тумбах
            kit.bx(o, -hw + 0.8, 2.6, 1.0, 0.3, 7.2, 15.2, t.accent, Neon);
            kit.bx(
                o,
                -hw + 1.0,
                3.0,
                1.0,
                0.3,
                6.4,
                14.4,
                rgb(14, 16, 24),
                SmoothPlastic,
            );
            let face = o.shift(-hw + 1.2, 6.2, 1.0).turn(FRAC_PI_2);
            kit.screen(face, 14.4, 6.4, 1);
            for z in [-6.0, 8.0] {
                let f = o.shift(-hw + 2.4, 0.0, z);
                kit.cyl(f, 0.0, 0.0, 0.0, 1.2, 2.4, t.trim, Metal);
                kit.bx(f, 0.0, 1.2, 0.0, 1.1, 3.2, 1.1, t.accent, Glass)
                    .alpha(190)
                    .tilt(0.0, FRAC_PI_4, 8f32.to_radians());
            }
        }
        Premium::PiggyBank => {
            // витрина с монетами, на ней свинка, над ней сердце
            let f = o.shift(-hw + 2.4, 0.0, 1.0);
            kit.bx(f, 0.0, 0.0, 0.0, 3.0, 3.0, 11.0, t.trim, SmoothPlastic);
            kit.bx(f, 0.0, 3.0, 0.0, 2.8, 2.2, 10.8, rgb(220, 235, 245), Glass)
                .glass();
            for i in -2..=2i8 {
                for j in 0..=(i + 3) % 3 + 1 {
                    let (y, z) = (3.0 + f32::from(j) * 0.25, f32::from(i) * 2.0);
                    kit.cyl(f, 0.0, y, z, 0.22, 1.1, COIN, Foil);
                }
            }
            let pink = rgb(255, 170, 200);
            kit.ball(f, 0.0, 6.6, 0.0, 2.6, pink, SmoothPlastic);
            kit.log(f, 1.4, 6.4, 0.0, 0.8, 1.1, pink, SmoothPlastic);
            for z in [-0.5, 0.5] {
                kit.ball(f, 1.15, 7.1, z, 0.35, BLACK, SmoothPlastic);
            }
            kit.log(f, 0.0, 8.1, 0.0, 0.25, 1.2, COIN, Foil);
            let wall = o.shift(-hw + 0.9, 10.0, 1.0).turn(FRAC_PI_2);
            heart(kit, wall, 2.6, t.accent);
        }
        Premium::MoneyBag => {
            // купюры в золотых рамах на боковых стенах
            for (side, z) in [(-1.0, -4.0), (-1.0, 5.0), (1.0, -6.0), (1.0, 2.0)] {
                let f = o.shift(side * (hw - 0.7), 6.0, z).turn(-side * FRAC_PI_2);
                kit.mid(f, 0.0, 0.0, 0.0, 6.6, 3.6, 0.2, t.trim, Foil);
                kit.mid(f, 0.0, 0.0, 0.1, 5.8, 2.8, 0.2, t.accent, SmoothPlastic);
                hundred(kit, f.shift(0.0, 0.0, 0.22));
            }
        }
        Premium::Poop | Premium::Twist | Premium::GoldSky | Premium::PinkOffice => {}
    }
}

/// «$100» на купюре лицом к +Z.
fn hundred(kit: &mut Kit, f: Frame) {
    let ink = rgb(235, 250, 230);
    dollar(kit, f.shift(-1.9, 0.0, 0.0), 1.9, ink);
    let mut bar = |x: f32, y: f32, w: f32, h: f32| {
        kit.mid(f, x, y, 0.0, w, h, 0.12, ink, SmoothPlastic);
    };
    bar(-0.75, 0.0, 0.26, 1.45);
    for x in [0.35, 1.75] {
        for side in [-1.0, 1.0] {
            bar(x + side * 0.4, 0.0, 0.26, 1.45);
            bar(x, side * 0.6, 0.8, 0.26);
        }
    }
}
