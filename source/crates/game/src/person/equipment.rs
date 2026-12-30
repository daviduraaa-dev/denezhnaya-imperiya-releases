//! Оборудование рабочих мест (`server/Equipment.lua`): у каждого отдела своё, за его пультом.
//! В оригинале набор зависел только от вида отдела; здесь — ещё от товара и здания, как в жизни:
//! доярка работает у коровы, а птичница у курятника, нефтяник — у станка-качалки, а не у забоя,
//! кассир аптеки стоит за прилавком с лекарствами, кассир заправки — у колонки.
//! Есть оборудование и у отделов банка, которых в оригинале не было.

use bevy::math::Vec3;
use di_core::{Building, Product, UnitKind};
use di_lang::tr;
use std::f32::consts::FRAC_PI_2;

use super::shapes::{Frame, Kit, lerp, rgb};
use crate::city::{catalog::Rgb, surface::Surface};
use Surface::*;

const WOOD: Rgb = rgb(130, 90, 55);
const STEEL: Rgb = rgb(150, 155, 165);
const DARK: Rgb = rgb(45, 45, 50);
const CARDBOARD: Rgb = rgb(196, 150, 96);

/// Оборудование отдела у пульта `desk` (середина пульта от центра пола).
pub fn build(
    kit: &mut Kit,
    unit: UnitKind,
    product: Option<Product>,
    building: Building,
    desk: Vec3,
) {
    // пол за пультом, дальше от входа; «лицом» к входу (+Z)
    let o = Frame::at(Vec3::new(desk.x, 0.0, desk.z - 3.6));
    use UnitKind::*;
    match unit {
        Purchase => purchase(kit, o),
        Crop => crop(kit, o, product),
        Livestock => livestock(kit, o, product),
        Mining => mining(kit, o, product),
        Logging => logging(kit, o),
        Quarrying => quarrying(kit, o, product),
        Manufacture => manufacture(kit, o, building),
        Sales => sales(kit, o),
        Retail => retail(kit, o, building),
        Advertise => advertise(kit, o),
        Research => research(kit, o, building),
        Fleet => fleet(kit, o, product),
        BankDeposits => deposits(kit, o),
        BankLending => lending(kit, o),
        BankMortgage => mortgage(kit, o),
    }
}

/// Цвет товара в оборудовании и мини-играх.
pub fn color(p: Product) -> Rgb {
    use Product::*;
    match p {
        Wheat => rgb(230, 195, 80),
        Cotton => rgb(245, 245, 240),
        Herbs => rgb(110, 170, 90),
        SugarBeet => rgb(170, 60, 90),
        Sunflower => rgb(250, 200, 40),
        Potato => rgb(190, 150, 90),
        Fruit => rgb(220, 60, 50),
        Coffee => rgb(150, 40, 40),
        Milk => rgb(250, 250, 245),
        Cattle => rgb(120, 80, 50),
        Eggs => rgb(240, 225, 190),
        Gold => rgb(250, 200, 60),
        Iron => rgb(150, 90, 60),
        Coal => rgb(35, 35, 38),
        CopperOre => rgb(70, 160, 130),
        Crude => rgb(25, 22, 20),
        Timber => rgb(150, 105, 60),
        Sand => rgb(220, 195, 135),
        Clay => rgb(190, 110, 70),
        Limestone => rgb(225, 222, 210),
        _ => {
            // остальное — по цвету здания, где товар делают
            p.def().plant.map_or(rgb(230, 170, 40), |b| b.def().color)
        }
    }
}

fn boxes(k: &mut Kit, o: Frame, x: f32, z: f32, n: usize) {
    for i in 0..n {
        let (bx, by) = (x + (i % 2) as f32 * 1.3 - 0.65, 0.3 + (i / 2) as f32 * 1.15);
        let c = if i % 3 == 0 {
            rgb(205, 165, 110)
        } else {
            rgb(185, 145, 95)
        };
        k.bx(o, bx, by, z, 1.1, 1.05, 1.1, c, SmoothPlastic);
        k.bx(
            o,
            bx,
            by + 1.05,
            z,
            0.25,
            0.04,
            1.12,
            rgb(225, 200, 150),
            SmoothPlastic,
        );
    }
}

fn pallet(k: &mut Kit, o: Frame, x: f32, z: f32) {
    k.bx(o, x, 0.0, z, 3.0, 0.3, 3.0, rgb(170, 130, 80), WoodPlanks);
}

/// Разгрузка фуры: задний борт кузова с открытыми створками, рохля, поддоны.
fn purchase(k: &mut Kit, o: Frame) {
    let body = rgb(235, 235, 240);
    k.bx(o, -1.0, 0.8, -1.5, 6.0, 5.4, 3.0, body, Metal).solid();
    k.bx(
        o,
        -1.0,
        1.4,
        -0.02,
        5.0,
        4.4,
        0.1,
        rgb(60, 60, 65),
        SmoothPlastic,
    );
    boxes(k, o, -2.2, 0.2, 4);
    for (x, turn) in [(-4.0, -1.2f32), (2.0, 1.2)] {
        k.bx(
            o.shift(x, 0.0, 0.0).turn(turn),
            0.0,
            0.8,
            1.2,
            0.2,
            5.4,
            2.6,
            body,
            Metal,
        );
    }
    k.bx(o, -1.0, 0.0, 0.2, 6.2, 0.8, 0.6, DARK, Rubber); // отбойник рампы
    pallet(k, o, 3.2, 1.0);
    boxes(k, o, 3.2, 1.0, 3);
    // рохля
    k.bx(o, 3.2, 0.1, -1.8, 1.6, 0.25, 2.6, rgb(220, 60, 50), Metal);
    k.bx(o, 3.2, 0.3, -3.2, 0.3, 3.0, 0.3, rgb(220, 60, 50), Metal)
        .tilt(-0.25, 0.0, 0.0);
}

/// Посевы: грядки той культуры, которую растит отдел.
fn crop(k: &mut Kit, o: Frame, product: Option<Product>) {
    let p = product.unwrap_or(Product::Wheat);
    let c = color(p);
    let leaf = rgb(80, 160, 70);
    for r in [-1.0, 0.0, 1.0] {
        k.bx(o, r * 2.4, 0.0, 0.0, 1.8, 0.6, 6.0, rgb(95, 65, 40), Ground);
        for z in [-2.2, -0.7, 0.8, 2.3] {
            let x = r * 2.4;
            match p {
                Product::Wheat => {
                    for dx in [-0.4, 0.0, 0.4] {
                        k.bx(o, x + dx, 0.6, z, 0.12, 2.2, 0.12, rgb(200, 180, 90), Grass);
                        k.mid(o, x + dx, 3.0, z, 0.3, 0.7, 0.3, c, Grass);
                    }
                }
                Product::Sunflower => {
                    k.bx(o, x, 0.6, z, 0.2, 3.4, 0.2, leaf, Grass);
                    k.mid(o, x, 4.2, z + 0.15, 1.3, 1.3, 0.2, c, SmoothPlastic);
                    k.mid(
                        o,
                        x,
                        4.2,
                        z + 0.27,
                        0.6,
                        0.6,
                        0.05,
                        rgb(80, 50, 30),
                        SmoothPlastic,
                    );
                }
                Product::Cotton => {
                    k.bx(o, x, 0.6, z, 0.15, 1.6, 0.15, rgb(90, 120, 60), Grass);
                    k.ball(o, x, 2.4, z, 0.8, c, Fabric);
                }
                Product::Fruit | Product::Coffee => {
                    k.ball(o, x, 1.6, z, 1.6, leaf, Grass);
                    k.ball(o, x + 0.5, 1.9, z + 0.5, 0.4, c, SmoothPlastic);
                    k.ball(o, x - 0.4, 1.5, z + 0.6, 0.35, c, SmoothPlastic);
                }
                Product::SugarBeet | Product::Potato => {
                    k.ball(o, x, 0.9, z, 1.0, leaf, Grass);
                    k.ball(o, x + 0.4, 0.55, z + 0.4, 0.5, c, SmoothPlastic);
                }
                _ => {
                    k.ball(o, x, 1.0, z, 1.0, c, Grass);
                }
            }
        }
    }
    // лейка и мешок семян
    k.cyl(o, 4.6, 0.0, 2.0, 1.4, 1.3, rgb(70, 140, 200), Metal);
    k.log(o, 5.3, 1.0, 2.0, 1.4, 0.25, rgb(70, 140, 200), Metal);
    k.bx(o, 4.6, 0.0, -1.5, 1.4, 1.8, 1.0, rgb(220, 205, 160), Fabric);
}

/// Скотный двор: корова с ведром и скамеечкой, курятник с гнёздами или бык в загоне.
fn livestock(k: &mut Kit, o: Frame, product: Option<Product>) {
    let fence = rgb(150, 110, 70);
    for x in [-3.6, 3.6] {
        k.bx(o, x, 0.0, 0.0, 0.3, 2.4, 6.0, fence, WoodPlanks);
    }
    k.bx(o, 0.0, 0.0, -3.0, 7.5, 2.4, 0.3, fence, WoodPlanks);
    match product.unwrap_or(Product::Milk) {
        Product::Eggs => {
            // курятник: домик с насестом, гнёзда с яйцами, куры
            k.bx(
                o,
                -1.0,
                0.0,
                -1.6,
                4.0,
                3.0,
                2.4,
                rgb(190, 70, 50),
                WoodPlanks,
            );
            k.bx(
                o,
                -1.0,
                3.0,
                -1.6,
                4.4,
                0.4,
                2.8,
                rgb(90, 60, 40),
                WoodPlanks,
            );
            for i in 0..3 {
                let x = -2.4 + i as f32 * 1.4;
                k.bx(o, x, 0.8, -0.3, 1.2, 0.6, 0.6, rgb(220, 190, 110), Grass);
                k.ball(o, x, 1.5, -0.3, 0.45, color(Product::Eggs), SmoothPlastic);
            }
            for (x, z) in [(1.8, 1.0), (0.4, 1.8), (2.4, -0.4)] {
                k.ball(o, x, 0.7, z, 1.0, rgb(250, 250, 245), SmoothPlastic);
                k.ball(o, x, 1.4, z + 0.4, 0.55, rgb(250, 250, 245), SmoothPlastic);
                k.mid(
                    o,
                    x,
                    1.75,
                    z + 0.4,
                    0.15,
                    0.3,
                    0.3,
                    rgb(220, 40, 40),
                    SmoothPlastic,
                );
                k.mid(
                    o,
                    x,
                    1.4,
                    z + 0.75,
                    0.15,
                    0.12,
                    0.25,
                    rgb(250, 170, 40),
                    SmoothPlastic,
                );
            }
        }
        Product::Cattle => {
            cow(k, o, rgb(120, 80, 50), true);
            k.bx(o, 0.0, 0.0, 2.6, 2.4, 0.8, 0.8, rgb(200, 170, 80), Grass);
        }
        _ => {
            cow(k, o, rgb(245, 245, 240), false);
            // ведро и скамеечка доярки
            k.cyl(o, 1.6, 0.0, 0.4, 1.1, 0.9, STEEL, Metal);
            k.cyl(
                o,
                1.6,
                1.05,
                0.4,
                0.05,
                0.8,
                color(Product::Milk),
                SmoothPlastic,
            );
            k.cyl(o, 2.6, 0.0, 0.8, 1.2, 1.2, WOOD, Wood);
            k.bx(o, 0.0, 0.0, 2.6, 2.4, 0.8, 0.8, rgb(200, 170, 80), Grass);
        }
    }
}

fn cow(k: &mut Kit, o: Frame, hide: Rgb, bull: bool) {
    k.bx(o, 0.0, 1.4, 0.0, 2.2, 1.8, 3.6, hide, SmoothPlastic);
    if !bull {
        k.bx(
            o,
            0.4,
            2.6,
            -0.4,
            1.0,
            0.1,
            1.2,
            rgb(30, 30, 30),
            SmoothPlastic,
        );
        k.mid(
            o,
            0.0,
            1.3,
            0.6,
            0.9,
            0.4,
            0.9,
            rgb(240, 170, 170),
            SmoothPlastic,
        ); // вымя
    }
    k.bx(o, 0.0, 2.2, -2.2, 1.3, 1.3, 1.2, hide, SmoothPlastic);
    k.bx(
        o,
        0.0,
        2.0,
        -2.85,
        0.9,
        0.6,
        0.2,
        rgb(240, 170, 170),
        SmoothPlastic,
    );
    if bull {
        for x in [-0.8, 0.8] {
            k.mid(
                o,
                x,
                3.5,
                -2.2,
                0.8,
                0.2,
                0.2,
                rgb(240, 235, 220),
                SmoothPlastic,
            );
        }
    }
    for (x, z) in [(-0.7, -1.2), (0.7, -1.2), (-0.7, 1.2), (0.7, 1.2)] {
        k.bx(
            o,
            x,
            0.0,
            z,
            0.4,
            1.4,
            0.4,
            lerp(hide, rgb(60, 60, 60), 0.15),
            SmoothPlastic,
        );
    }
}

/// Добыча: забой с жилой той руды, что добывают, вагонетка на рельсах, кирка и каска;
/// у нефти — станок-качалка и бочки.
fn mining(k: &mut Kit, o: Frame, product: Option<Product>) {
    let p = product.unwrap_or(Product::Coal);
    if p == Product::Crude {
        k.bx(o, 0.0, 0.0, 0.0, 6.0, 0.6, 2.0, rgb(80, 80, 85), Concrete);
        k.bx(o, 0.0, 0.6, 0.0, 0.6, 4.4, 0.6, rgb(60, 60, 65), Metal)
            .tilt(0.0, 0.0, 0.15);
        k.bx(o, 1.6, 0.6, 0.0, 0.6, 4.4, 0.6, rgb(60, 60, 65), Metal)
            .tilt(0.0, 0.0, -0.15);
        k.mid(o, 0.6, 5.2, 0.0, 7.0, 0.6, 0.6, rgb(240, 170, 30), Metal)
            .tilt(0.0, 0.0, 0.12);
        k.mid(o, -2.8, 4.6, 0.0, 1.0, 2.4, 0.8, rgb(240, 170, 30), Metal); // «голова»
        k.mid(o, -2.8, 2.4, 0.0, 0.1, 2.6, 0.1, DARK, Metal);
        k.cyl(o, -2.8, 0.6, 0.0, 0.8, 0.5, DARK, Metal);
        for i in 0..2 {
            k.cyl(
                o,
                3.6 + i as f32 * 1.3,
                0.0,
                2.0,
                2.4,
                1.2,
                rgb(30, 90, 160),
                Metal,
            );
        }
        return;
    }
    let ore = color(p);
    k.bx(o, 0.0, 0.0, 0.0, 7.0, 6.0, 1.6, rgb(90, 85, 80), Slate);
    for (x, y) in [(-2.0, 2.5), (1.5, 4.0), (2.4, 1.4), (-0.6, 4.6)] {
        k.ball(
            o,
            x,
            y,
            0.9,
            1.0,
            ore,
            if p == Product::Gold { Neon } else { Slate },
        );
    }
    // крепь
    for x in [-3.6, 3.6] {
        k.bx(o, x, 0.0, 1.2, 0.5, 6.4, 0.5, WOOD, Wood);
    }
    k.bx(o, 0.0, 6.0, 1.2, 7.8, 0.5, 0.5, WOOD, Wood);
    // рельсы, вагонетка с рудой
    for x in [-0.6, 0.6] {
        k.bx(o, x, 0.0, 3.2, 0.15, 0.15, 4.0, STEEL, Metal);
    }
    k.bx(
        o,
        0.0,
        0.5,
        3.2,
        2.2,
        1.4,
        2.0,
        rgb(110, 110, 115),
        DiamondPlate,
    );
    k.ball(o, 0.0, 2.0, 3.2, 1.4, ore, Slate);
    for (x, z) in [(-1.1, 2.6), (1.1, 2.6), (-1.1, 3.8), (1.1, 3.8)] {
        k.log(o, x, 0.4, z, 0.3, 0.7, DARK, Metal);
    }
    // кирка и каска с фонарём
    k.bx(o, -3.0, 0.0, 2.4, 0.25, 3.0, 0.25, WOOD, Wood)
        .tilt(0.0, 0.0, 0.26);
    k.mid(o, -3.4, 3.0, 2.4, 2.2, 0.3, 0.3, STEEL, Metal)
        .tilt(0.0, 0.0, 0.26);
    k.ball(o, 3.2, 0.5, 3.0, 1.1, rgb(250, 200, 40), SmoothPlastic);
    k.mid(o, 3.2, 0.7, 3.55, 0.35, 0.35, 0.1, rgb(255, 250, 210), Neon);
}

/// Лесозаготовка: пень с топором, штабель брёвен, бензопила.
fn logging(k: &mut Kit, o: Frame) {
    k.cyl(o, 0.0, 0.0, 0.0, 2.4, 3.2, WOOD, Wood);
    k.cyl(o, 0.0, 2.4, 0.0, 0.1, 2.9, rgb(215, 180, 130), Wood);
    k.mid(o, 0.4, 3.6, 0.0, 0.3, 3.0, 0.3, rgb(120, 80, 45), Wood)
        .tilt(0.0, 0.0, -0.44);
    k.mid(o, 1.1, 4.85, 0.0, 0.9, 0.25, 1.3, STEEL, Metal)
        .tilt(0.0, 0.0, -0.44);
    for i in 0..3 {
        let fi = i as f32;
        k.log(
            o,
            4.4,
            0.6 + fi * 1.05,
            -1.2 + (i % 2) as f32 * 1.2,
            4.0,
            1.2,
            rgb(120, 85, 50),
            Wood,
        );
    }
    k.log(o, 4.4, 0.6, 1.2, 4.0, 1.2, rgb(130, 90, 55), Wood);
    // бензопила
    k.bx(
        o,
        -3.0,
        0.0,
        1.4,
        1.0,
        0.9,
        1.6,
        rgb(240, 110, 30),
        SmoothPlastic,
    );
    k.bx(o, -3.0, 0.3, 2.9, 0.15, 0.4, 1.8, STEEL, Metal);
}

/// Карьер: куча того, что добывают, лопата, сито и тачка.
fn quarrying(k: &mut Kit, o: Frame, product: Option<Product>) {
    let p = product.unwrap_or(Product::Sand);
    let c = color(p);
    if p == Product::Limestone {
        for (x, y, z) in [
            (-2.0, 0.0, 0.0),
            (-0.4, 0.0, 0.4),
            (-1.2, 1.4, 0.2),
            (-2.6, 0.0, 1.6),
        ] {
            k.bx(o, x, y, z, 1.6, 1.4, 1.6, c, Limestone);
        }
    } else {
        k.ball(
            o,
            -1.0,
            0.5,
            0.5,
            5.0,
            c,
            if p == Product::Clay { Ground } else { Sand },
        )
        .size
        .y = 3.0;
    }
    k.mid(o, 1.6, 1.8, 0.0, 0.2, 3.4, 0.2, WOOD, Wood)
        .tilt(0.0, 0.0, 0.35);
    k.mid(o, 2.2, 0.35, 0.0, 1.0, 1.2, 0.15, STEEL, Metal)
        .tilt(0.0, 0.0, 0.35);
    k.bx(o, 3.2, 0.6, -1.5, 1.6, 0.8, 2.6, rgb(200, 60, 40), Metal);
    k.bx(o, 3.2, 1.4, -1.5, 1.4, 0.1, 2.4, c, Sand);
    k.log(o, 3.2, 0.4, -3.0, 0.3, 0.8, DARK, Rubber);
    // сито на козлах
    k.bx(o, -3.4, 2.0, -2.0, 2.4, 0.2, 2.4, STEEL, Metal)
        .tilt(0.3, 0.0, 0.0);
    for x in [-4.4, -2.4] {
        k.bx(o, x, 0.0, -2.0, 0.2, 2.0, 0.2, WOOD, Wood);
    }
}

/// Производство: станок с пультом и лента конвейера с изделиями цвета продукции завода.
fn manufacture(k: &mut Kit, o: Frame, building: Building) {
    let item = building.def().color;
    k.bx(o, -2.5, 0.0, 0.0, 3.0, 3.0, 3.0, rgb(70, 110, 160), Metal);
    k.bx(o, -2.5, 3.0, 0.0, 1.2, 1.4, 1.2, rgb(60, 60, 65), Metal);
    k.bx(o, -2.5, 1.5, 1.6, 1.6, 0.8, 0.2, rgb(40, 220, 120), Neon);
    k.bx(o, -1.6, 2.4, 1.55, 0.4, 0.4, 0.1, rgb(230, 40, 40), Neon); // аварийная кнопка
    k.bx(o, 2.0, 1.6, 0.0, 5.0, 0.4, 1.8, rgb(40, 40, 45), Fabric);
    for i in 0..3 {
        k.bx(
            o,
            0.2 + i as f32 * 1.5,
            2.0,
            0.0,
            0.8,
            0.6,
            0.8,
            item,
            SmoothPlastic,
        );
    }
    for i in 0..3 {
        k.bx(
            o,
            i as f32 * 2.0,
            0.0,
            0.0,
            0.3,
            1.6,
            1.6,
            rgb(90, 90, 95),
            Metal,
        );
    }
    k.log(o, 2.0, 1.6, 0.0, 5.2, 0.5, STEEL, Metal).size.x = 0.5;
    // ящик готовой продукции и стенд с техкартой
    k.bx(o, 5.2, 0.0, 0.6, 1.6, 1.2, 1.6, CARDBOARD, SmoothPlastic);
    k.sign(
        o,
        -2.5,
        4.6,
        0.0,
        2.6,
        1.4,
        tr!("ТЕХКАРТА"),
        rgb(250, 250, 250),
        rgb(40, 60, 120),
        false,
    );
}

/// Оптовый сбыт: стеллаж с коробками и погрузчик.
fn sales(k: &mut Kit, o: Frame) {
    for y in [0.2, 2.6, 5.0] {
        k.bx(o, -1.5, y, 1.0, 5.0, 0.25, 2.0, rgb(80, 120, 200), Metal);
    }
    for x in [-3.9, 0.9] {
        k.bx(o, x, 0.0, 1.0, 0.25, 6.4, 2.0, rgb(230, 140, 40), Metal);
    }
    boxes(k, o, -2.6, 1.0, 2);
    boxes(k, o, -0.4, 1.0, 2);
    k.bx(o, -1.5, 2.85, 1.0, 4.2, 1.2, 1.6, CARDBOARD, SmoothPlastic);
    // погрузчик с вилами
    k.bx(
        o,
        3.0,
        0.6,
        -2.0,
        2.0,
        1.8,
        3.0,
        rgb(245, 190, 30),
        SmoothPlastic,
    );
    k.bx(o, 3.0, 2.4, -1.4, 1.8, 1.6, 1.4, rgb(60, 60, 65), Glass)
        .glass();
    k.bx(o, 3.0, 0.0, 0.0, 1.6, 4.0, 0.2, DARK, Metal);
    for x in [2.5, 3.5] {
        k.bx(o, x, 0.1, 0.9, 0.2, 0.15, 1.8, DARK, Metal);
    }
    for (x, z) in [(2.0, -3.0), (4.0, -3.0), (2.0, -1.0), (4.0, -1.0)] {
        k.log(o, x, 0.5, z, 0.5, 1.0, DARK, Rubber);
    }
}

/// Торговый зал: касса с лентой, терминалом и стеллажом; в аптеке — прилавок с лекарствами,
/// на заправке — топливная колонка, в автосалоне — стол консультанта.
fn retail(k: &mut Kit, o: Frame, building: Building) {
    match building {
        Building::Pharmacy => {
            k.bx(
                o,
                0.0,
                0.0,
                0.0,
                5.0,
                3.0,
                2.0,
                rgb(250, 250, 250),
                SmoothPlastic,
            );
            k.bx(
                o,
                0.0,
                3.0,
                0.0,
                5.2,
                0.2,
                2.2,
                rgb(40, 170, 110),
                SmoothPlastic,
            );
            k.bx(
                o,
                0.0,
                0.0,
                -2.6,
                5.4,
                6.0,
                1.0,
                rgb(240, 245, 245),
                SmoothPlastic,
            );
            for i in 0..12 {
                let c = [rgb(250, 250, 250), rgb(80, 160, 230), rgb(240, 90, 90)][i % 3];
                k.bx(
                    o,
                    -2.0 + (i % 4) as f32 * 1.3,
                    1.0 + (i / 4) as f32 * 1.6,
                    -2.1,
                    0.8,
                    0.9,
                    0.5,
                    c,
                    SmoothPlastic,
                );
            }
            k.mid(o, 0.0, 6.6, -2.1, 0.6, 1.8, 0.1, rgb(60, 220, 120), Neon);
            k.mid(o, 0.0, 6.6, -2.1, 1.8, 0.6, 0.1, rgb(60, 220, 120), Neon);
            k.bx(o, 1.6, 3.2, 0.2, 1.3, 0.8, 1.0, rgb(70, 70, 80), Metal);
        }
        Building::GasStation => {
            k.bx(o, 0.0, 0.0, 0.0, 2.4, 0.4, 2.4, rgb(90, 90, 95), Concrete);
            k.bx(
                o,
                0.0,
                0.4,
                0.0,
                1.8,
                4.6,
                1.2,
                rgb(220, 50, 40),
                SmoothPlastic,
            );
            k.bx(o, 0.0, 3.0, 0.62, 1.2, 0.8, 0.05, rgb(255, 220, 80), Neon);
            for x in [-1.1, 1.1] {
                k.bx(o, x, 1.4, 0.2, 0.3, 1.4, 0.4, DARK, Rubber);
            }
            k.bx(
                o,
                3.4,
                0.0,
                0.0,
                3.0,
                3.0,
                2.0,
                rgb(240, 240, 240),
                SmoothPlastic,
            );
            k.bx(o, 3.4, 3.0, 0.0, 1.0, 0.8, 0.8, rgb(70, 70, 80), Metal);
        }
        Building::CarShop => {
            k.bx(
                o,
                0.0,
                0.0,
                0.0,
                5.0,
                2.6,
                2.6,
                rgb(240, 240, 245),
                SmoothPlastic,
            );
            k.bx(
                o,
                0.0,
                2.6,
                0.0,
                5.2,
                0.2,
                2.8,
                rgb(40, 90, 200),
                SmoothPlastic,
            );
            k.bx(o, -1.2, 2.8, -0.4, 1.8, 1.2, 0.1, DARK, SmoothPlastic);
            k.bx(
                o,
                -1.2,
                2.85,
                -0.35,
                1.6,
                1.0,
                0.05,
                rgb(60, 150, 255),
                Neon,
            );
            k.bx(
                o,
                1.4,
                2.8,
                0.2,
                0.8,
                0.05,
                1.0,
                rgb(250, 250, 250),
                SmoothPlastic,
            ); // договор
            k.mid(o, 1.0, 2.9, -0.4, 0.4, 0.1, 0.25, rgb(220, 180, 60), Metal); // ключи
        }
        _ => {
            k.bx(
                o,
                0.0,
                0.0,
                0.0,
                5.0,
                3.0,
                2.0,
                rgb(240, 240, 240),
                SmoothPlastic,
            );
            k.bx(
                o,
                0.0,
                3.0,
                -0.1,
                5.2,
                0.2,
                2.2,
                rgb(40, 40, 45),
                SmoothPlastic,
            );
            k.bx(o, -1.2, 3.2, 0.0, 2.4, 0.15, 1.6, rgb(30, 30, 30), Fabric);
            k.bx(o, 1.6, 3.2, 0.2, 1.3, 0.8, 1.0, rgb(70, 70, 80), Metal);
            k.bx(o, 1.6, 4.0, 0.5, 1.2, 0.8, 0.1, rgb(40, 200, 120), Neon);
            k.bx(o, 0.6, 3.2, 0.7, 0.4, 0.6, 0.25, DARK, SmoothPlastic); // терминал для карт
            k.bx(
                o,
                -2.0,
                3.2,
                0.5,
                0.6,
                0.6,
                0.6,
                rgb(200, 60, 60),
                SmoothPlastic,
            ); // сканер
            k.bx(o, 0.0, 0.0, -2.6, 5.0, 4.0, 1.0, rgb(200, 200, 205), Metal);
            let colors = [
                rgb(220, 60, 60),
                rgb(60, 140, 220),
                rgb(250, 200, 50),
                rgb(80, 180, 90),
            ];
            for i in 0..8 {
                k.bx(
                    o,
                    -2.0 + (i % 4) as f32 * 1.3,
                    1.0 + (i / 4) as f32 * 1.6,
                    -2.2,
                    0.9,
                    1.0,
                    0.6,
                    colors[i % 4],
                    SmoothPlastic,
                );
            }
        }
    }
}

/// Реклама: стойка с листовками, плакат на мольберте и съёмочный уголок с кольцевой лампой.
fn advertise(k: &mut Kit, o: Frame) {
    for x in [-1.2, 1.2] {
        k.mid(o, x, 2.4, 0.0, 0.3, 5.0, 0.3, rgb(120, 80, 45), Wood)
            .tilt(-0.17, 0.0, 0.0);
    }
    k.mid(
        o,
        0.0,
        3.4,
        -0.4,
        3.4,
        2.6,
        0.2,
        rgb(255, 210, 60),
        SmoothPlastic,
    )
    .tilt(-0.17, 0.0, 0.0);
    k.mid(o, 0.0, 3.6, -0.6, 2.6, 0.6, 0.1, rgb(220, 50, 60), Neon)
        .tilt(-0.17, 0.0, 0.0);
    k.bx(
        o,
        3.0,
        0.0,
        0.0,
        1.4,
        3.2,
        1.0,
        rgb(250, 250, 250),
        SmoothPlastic,
    );
    for i in 0..3 {
        k.bx(
            o,
            3.0,
            3.2 + i as f32 * 0.05,
            0.0,
            1.1,
            0.05,
            0.8,
            [rgb(255, 210, 60), rgb(80, 160, 230), rgb(240, 90, 90)][i],
            SmoothPlastic,
        );
    }
    // кольцевая лампа на штативе
    k.bx(o, -3.4, 0.0, 1.0, 0.15, 5.0, 0.15, DARK, Metal);
    k.log(
        o.shift(-3.4, 5.4, 1.0).turn(FRAC_PI_2),
        0.0,
        0.0,
        0.0,
        0.2,
        1.6,
        rgb(255, 250, 235),
        Neon,
    );
}

/// Исследования: лабораторный стол с колбами и вытяжкой; в банке — аналитика с графиками,
/// в академии — ещё и доска с формулами.
fn research(k: &mut Kit, o: Frame, building: Building) {
    if building.def().bank {
        k.bx(o, 0.0, 2.6, 0.0, 6.0, 0.3, 2.6, rgb(235, 225, 205), Wood);
        for x in [-2.6, 2.6] {
            k.bx(o, x, 0.0, 0.0, 0.3, 2.6, 2.4, rgb(80, 80, 85), Metal);
        }
        for (x, c) in [(-1.6, rgb(80, 220, 160)), (1.6, rgb(250, 190, 70))] {
            k.bx(o, x, 2.9, -0.6, 2.6, 1.7, 0.15, DARK, SmoothPlastic)
                .tilt(0.0, (x / 8.0).abs() * x.signum(), 0.0);
            k.bx(o, x, 3.0, -0.52, 2.3, 1.4, 0.05, c, Neon);
        }
        k.sign(
            o,
            0.0,
            4.6,
            -1.2,
            5.0,
            1.6,
            tr!("ИНДЕКС +1,8%"),
            rgb(20, 30, 50),
            rgb(80, 220, 160),
            false,
        );
        return;
    }
    k.bx(
        o,
        0.0,
        0.0,
        0.0,
        6.0,
        2.8,
        2.4,
        rgb(235, 238, 240),
        SmoothPlastic,
    );
    k.bx(
        o,
        0.0,
        2.8,
        0.0,
        6.2,
        0.2,
        2.6,
        rgb(40, 50, 60),
        SmoothPlastic,
    );
    let glow = [rgb(80, 220, 120), rgb(80, 160, 255), rgb(240, 90, 200)];
    for (i, c) in glow.into_iter().enumerate() {
        let x = -2.4 + (i + 1) as f32 * 0.9;
        k.ball(o, x, 3.5, 0.3, 0.9, c, Neon).alpha(210);
        k.cyl(o, x, 3.8, 0.3, 0.6, 0.3, rgb(220, 230, 240), Glass)
            .glass();
    }
    k.bx(o, 2.0, 3.0, 0.0, 0.8, 0.3, 0.8, rgb(30, 30, 35), Metal);
    k.mid(o, 2.0, 4.0, 0.0, 0.3, 1.6, 0.3, rgb(30, 30, 35), Metal)
        .tilt(0.0, 0.0, 0.26);
    // вытяжной шкаф
    k.bx(o, 0.0, 3.0, -1.0, 6.0, 4.0, 0.2, rgb(200, 220, 235), Glass)
        .glass();
    k.bx(o, 0.0, 7.0, -0.2, 6.2, 0.6, 2.2, rgb(220, 225, 230), Metal);
    if building == Building::Academy {
        k.sign(
            o,
            0.0,
            7.8,
            -1.4,
            6.0,
            2.4,
            "∫ f(x) dx",
            rgb(30, 60, 45),
            rgb(240, 240, 230),
            false,
        );
    }
}

/// Автопарк: машина отдела на подъёмнике, шиномонтаж и стенд с инструментом.
fn fleet(k: &mut Kit, o: Frame, product: Option<Product>) {
    let truck = product == Some(Product::Truck);
    let len = if truck { 7.4 } else { 6.4 };
    k.bx(
        o,
        0.0,
        0.0,
        0.5,
        4.6,
        0.4,
        len + 0.6,
        rgb(200, 60, 40),
        Metal,
    );
    k.bx(
        o,
        0.0,
        0.9,
        0.5,
        4.0,
        2.2,
        len,
        rgb(240, 240, 245),
        SmoothPlastic,
    );
    let cab = if truck {
        rgb(40, 90, 170)
    } else {
        rgb(240, 240, 245)
    };
    k.bx(
        o,
        0.0,
        3.1,
        -len / 2.0 + 1.6,
        3.6,
        1.6,
        2.2,
        cab,
        SmoothPlastic,
    );
    if truck {
        k.bx(o, 0.0, 3.1, 1.6, 4.0, 3.0, 4.2, rgb(235, 235, 240), Metal);
    }
    k.bx(
        o,
        0.0,
        3.3,
        -len / 2.0 + 0.45,
        3.2,
        1.0,
        0.1,
        rgb(60, 95, 130),
        Glass,
    )
    .glass();
    k.bx(
        o,
        0.0,
        1.6,
        0.5,
        4.05,
        0.5,
        len + 0.05,
        rgb(230, 150, 40),
        SmoothPlastic,
    );
    for z in [-len / 2.0 + 1.5, len / 2.0 - 1.0] {
        for x in [-2.0, 2.0] {
            k.log(o, x, 1.0, z + 0.5, 0.6, 1.5, DARK, Rubber);
        }
    }
    k.bx(
        o,
        -3.6,
        0.0,
        2.5,
        1.2,
        3.0,
        0.9,
        rgb(220, 50, 40),
        SmoothPlastic,
    );
    k.bx(o, -3.6, 2.0, 2.97, 0.8, 0.6, 0.05, rgb(255, 220, 80), Neon);
    for i in 0..4 {
        k.cyl(
            o,
            3.6,
            0.3 + i as f32 * 0.6,
            2.5,
            0.55,
            1.8,
            rgb(30, 30, 32),
            Rubber,
        );
    }
}

/// Вклады: окно кассира со стеклом, счётная машинка, стопки купюр и стена ячеек.
fn deposits(k: &mut Kit, o: Frame) {
    k.bx(o, 0.0, 0.0, 0.0, 6.0, 3.4, 2.0, rgb(240, 238, 230), Marble);
    k.bx(
        o,
        0.0,
        3.4,
        0.0,
        6.2,
        0.2,
        2.2,
        rgb(60, 120, 90),
        SmoothPlastic,
    );
    k.bx(o, 0.0, 3.6, 0.9, 6.0, 3.6, 0.15, rgb(200, 225, 240), Glass)
        .glass();
    k.bx(o, 0.0, 3.6, 0.95, 1.6, 0.3, 0.2, rgb(60, 60, 65), Metal); // лоток под стеклом
    k.bx(o, -1.6, 3.6, -0.2, 1.4, 0.9, 1.2, rgb(60, 62, 70), Metal); // счётная машинка
    k.bx(o, -1.6, 4.5, 0.0, 0.8, 0.3, 0.5, rgb(80, 220, 120), Neon);
    for i in 0..4 {
        k.bx(
            o,
            1.0 + (i % 2) as f32 * 1.1,
            3.6,
            -0.4 + (i / 2) as f32 * 0.7,
            0.9,
            0.25 + (i % 3) as f32 * 0.15,
            0.45,
            rgb(110, 170, 110),
            SmoothPlastic,
        );
    }
    // ячейки хранилища
    k.bx(o, 0.0, 0.0, -2.4, 6.0, 6.0, 0.6, rgb(170, 175, 185), Metal);
    for i in 0..15 {
        k.bx(
            o,
            -2.2 + (i % 5) as f32 * 1.1,
            0.6 + (i / 5) as f32 * 1.8,
            -2.05,
            0.9,
            1.4,
            0.1,
            rgb(200, 180, 90),
            Foil,
        );
    }
}

/// Кредиты бизнесу: стол с папками заявок, калькулятором и кресла для заёмщика.
fn lending(k: &mut Kit, o: Frame) {
    k.bx(o, 0.0, 2.6, 0.0, 6.0, 0.3, 3.0, rgb(90, 60, 40), Wood);
    for x in [-2.6, 2.6] {
        k.bx(o, x, 0.0, 0.0, 0.3, 2.6, 2.8, rgb(70, 50, 35), Wood);
    }
    for i in 0..4 {
        k.bx(
            o,
            -1.8,
            2.9 + i as f32 * 0.3,
            -0.2,
            1.4,
            0.25,
            1.8,
            [
                rgb(200, 60, 50),
                rgb(60, 110, 200),
                rgb(230, 200, 60),
                rgb(80, 160, 90),
            ][i],
            SmoothPlastic,
        );
    }
    k.bx(o, 0.4, 2.9, 0.2, 0.8, 0.15, 1.1, DARK, SmoothPlastic); // калькулятор
    k.bx(
        o,
        0.4,
        3.05,
        -0.1,
        0.6,
        0.02,
        0.35,
        rgb(170, 200, 160),
        Neon,
    );
    k.bx(
        o,
        1.8,
        2.9,
        0.4,
        1.4,
        0.05,
        1.8,
        rgb(250, 250, 250),
        SmoothPlastic,
    ); // договор
    k.bx(
        o,
        2.2,
        2.95,
        0.6,
        0.12,
        0.12,
        0.9,
        rgb(30, 60, 160),
        SmoothPlastic,
    )
    .tilt(0.0, 0.5, 0.0); // ручка
    // шкаф с делами
    k.bx(o, 0.0, 0.0, -2.4, 4.0, 5.4, 1.2, rgb(150, 155, 160), Metal);
    for i in 0..4 {
        k.bx(
            o,
            0.0,
            0.5 + i as f32 * 1.25,
            -1.78,
            3.6,
            1.0,
            0.05,
            rgb(175, 180, 185),
            Metal,
        );
    }
    k.sign(
        o,
        0.0,
        5.6,
        -2.4,
        4.0,
        1.0,
        tr!("ЗАЯВКИ"),
        rgb(30, 50, 90),
        rgb(255, 255, 255),
        false,
    );
}

/// Ипотека: стол оценщика с макетом дома, планом квартиры и рулеткой.
fn mortgage(k: &mut Kit, o: Frame) {
    k.bx(o, 0.0, 2.6, 0.0, 6.0, 0.3, 3.0, rgb(235, 230, 220), Wood);
    for x in [-2.6, 2.6] {
        k.bx(o, x, 0.0, 0.0, 0.3, 2.6, 2.8, rgb(80, 80, 85), Metal);
    }
    // макет дома
    k.bx(
        o,
        -1.4,
        2.9,
        -0.2,
        2.0,
        1.6,
        1.6,
        rgb(230, 200, 160),
        Plaster,
    );
    let roof = o.shift(-1.4, 4.5, -0.2);
    k.mid(
        roof,
        -0.55,
        0.35,
        0.0,
        1.5,
        0.15,
        1.8,
        rgb(180, 70, 50),
        ClayRoofTiles,
    )
    .tilt(0.0, 0.0, 0.6);
    k.mid(
        roof,
        0.55,
        0.35,
        0.0,
        1.5,
        0.15,
        1.8,
        rgb(180, 70, 50),
        ClayRoofTiles,
    )
    .tilt(0.0, 0.0, -0.6);
    for (x, y) in [(-1.9, 3.4), (-0.9, 3.4), (-1.9, 4.0), (-0.9, 4.0)] {
        k.mid(o, x, y, 0.62, 0.4, 0.4, 0.05, rgb(120, 180, 230), Glass);
    }
    // план квартиры: лист с перегородками
    k.bx(
        o,
        1.4,
        2.9,
        0.2,
        2.4,
        0.04,
        1.8,
        rgb(250, 250, 250),
        SmoothPlastic,
    );
    for (x, z, sx, sz) in [
        (1.4, 0.2, 2.2, 0.06),
        (0.8, -0.2, 0.06, 0.9),
        (2.0, 0.6, 0.06, 0.8),
    ] {
        k.bx(o, x, 2.95, z, sx, 0.05, sz, rgb(40, 60, 120), SmoothPlastic);
    }
    k.cyl(
        o,
        2.4,
        2.9,
        -0.9,
        0.3,
        0.7,
        rgb(250, 200, 40),
        SmoothPlastic,
    ); // рулетка
    k.sign(
        o,
        0.0,
        5.0,
        -2.0,
        4.4,
        1.2,
        tr!("ОЦЕНКА $/м²"),
        rgb(240, 240, 240),
        rgb(40, 90, 60),
        false,
    );
    k.bx(
        o,
        0.0,
        0.0,
        -2.0,
        4.6,
        5.0,
        0.3,
        rgb(225, 225, 230),
        SmoothPlastic,
    );
}
