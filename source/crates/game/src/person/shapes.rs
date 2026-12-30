//! Детали интерьера: коробки, шары, цилиндры и таблички, как детали Roblox, из которых
//! `Rooms.lua` и `Equipment.lua` собирали комнаты. Здесь они складываются в один-два меша на комнату
//! и в коробки для столкновений.

use bevy::math::{Quat, Vec3};

use crate::city::{
    catalog::{Paint, Rgb},
    geometry::Triangles,
    surface::Surface,
};

use super::collide::Obb;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Box,
    Ball,
    /// Ось — вертикаль детали.
    Cylinder,
    /// Надпись с общей картинки лицом к +Z детали; номер — в синем цвете.
    Screen,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub shape: Shape,
    pub center: Vec3,
    pub size: Vec3,
    pub rot: Quat,
    pub paint: Paint,
    /// Об эту деталь можно удариться.
    pub solid: bool,
}

impl Part {
    pub fn solid(&mut self) -> &mut Self {
        self.solid = true;
        self
    }

    /// Стекло Roblox: прозрачность 0,55.
    pub fn glass(&mut self) -> &mut Self {
        self.paint.surface = Surface::Glass;
        self.paint.alpha = 115;
        self
    }

    pub fn alpha(&mut self, alpha: u8) -> &mut Self {
        self.paint.alpha = alpha;
        self
    }

    /// Повернуть вокруг собственной середины (оси детали).
    pub fn tilt(&mut self, x: f32, y: f32, z: f32) -> &mut Self {
        self.rot *= Quat::from_euler(bevy::math::EulerRot::YXZ, y, x, z);
        self
    }

    /// Невидимая деталь: только для столкновений.
    pub fn hidden(&mut self) -> &mut Self {
        self.paint.alpha = 0;
        self.solid = true;
        self
    }

    /// Коробка столкновений (повороты учитываются только вокруг вертикали).
    pub fn obb(&self) -> Obb {
        let (yaw, _, _) = self.rot.to_euler(bevy::math::EulerRot::YXZ);
        // наклонённая деталь: берём охватывающий размер
        let tilted = self.rot * Vec3::Y;
        let size = if tilted.y < 0.999 {
            let corners = [
                Vec3::new(1.0, 1.0, 1.0),
                Vec3::new(-1.0, 1.0, 1.0),
                Vec3::new(1.0, -1.0, 1.0),
                Vec3::new(1.0, 1.0, -1.0),
            ];
            let back = Quat::from_rotation_y(-yaw) * self.rot;
            corners
                .iter()
                .map(|c| (back * (*c * self.size / 2.0)).abs())
                .fold(Vec3::ZERO, Vec3::max)
                * 2.0
        } else {
            self.size
        };
        Obb::new(self.center, size / 2.0, yaw)
    }
}

/// Надпись на табличке: смотрит по `normal`.
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub at: Vec3,
    pub normal: Vec3,
    pub text: String,
    pub color: Rgb,
    /// Высота строки, стады.
    pub size: f32,
}

/// Система координат: как `CFrame` у Roblox, только поворот и сдвиг.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub rot: Quat,
    pub at: Vec3,
}

impl Frame {
    pub fn at(at: Vec3) -> Self {
        Self {
            rot: Quat::IDENTITY,
            at,
        }
    }

    pub fn shift(self, x: f32, y: f32, z: f32) -> Self {
        Self {
            rot: self.rot,
            at: self.point(Vec3::new(x, y, z)),
        }
    }

    pub fn turn(self, yaw: f32) -> Self {
        Self {
            rot: self.rot * Quat::from_rotation_y(yaw),
            at: self.at,
        }
    }

    pub fn point(&self, v: Vec3) -> Vec3 {
        self.at + self.rot * v
    }
}

pub const fn rgb(r: u8, g: u8, b: u8) -> Rgb {
    [r, g, b]
}

/// Смешать цвета, как `Color3:Lerp`.
pub fn lerp(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let mix = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    [mix(a[0], b[0]), mix(a[1], b[1]), mix(a[2], b[2])]
}

/// Набор деталей с надписями и светильниками.
#[derive(Default, Debug, Clone)]
pub struct Kit {
    pub parts: Vec<Part>,
    pub labels: Vec<Label>,
    pub lights: Vec<Vec3>,
}

impl Kit {
    fn push(
        &mut self,
        shape: Shape,
        center: Vec3,
        size: Vec3,
        rot: Quat,
        color: Rgb,
        s: Surface,
    ) -> &mut Part {
        self.parts.push(Part {
            shape,
            center,
            size,
            rot,
            paint: Paint::new(color, s),
            solid: false,
        });
        self.parts.last_mut().expect("только что добавлена")
    }

    /// Коробка: (x, y, z) — середина низа в системе `f`, как `box` в `Rooms.lua`.
    #[allow(clippy::too_many_arguments)]
    pub fn bx(
        &mut self,
        f: Frame,
        x: f32,
        y: f32,
        z: f32,
        sx: f32,
        sy: f32,
        sz: f32,
        color: Rgb,
        s: Surface,
    ) -> &mut Part {
        let center = f.point(Vec3::new(x, y + sy / 2.0, z));
        self.push(Shape::Box, center, Vec3::new(sx, sy, sz), f.rot, color, s)
    }

    /// Коробка с серединой в (x, y, z).
    #[allow(clippy::too_many_arguments)]
    pub fn mid(
        &mut self,
        f: Frame,
        x: f32,
        y: f32,
        z: f32,
        sx: f32,
        sy: f32,
        sz: f32,
        color: Rgb,
        s: Surface,
    ) -> &mut Part {
        let center = f.point(Vec3::new(x, y, z));
        self.push(Shape::Box, center, Vec3::new(sx, sy, sz), f.rot, color, s)
    }

    /// Шар с серединой в (x, y, z).
    #[allow(clippy::too_many_arguments)]
    pub fn ball(
        &mut self,
        f: Frame,
        x: f32,
        y: f32,
        z: f32,
        d: f32,
        color: Rgb,
        s: Surface,
    ) -> &mut Part {
        let center = f.point(Vec3::new(x, y, z));
        self.push(Shape::Ball, center, Vec3::splat(d), f.rot, color, s)
    }

    /// Вертикальный цилиндр: y — низ.
    #[allow(clippy::too_many_arguments)]
    pub fn cyl(
        &mut self,
        f: Frame,
        x: f32,
        y: f32,
        z: f32,
        h: f32,
        d: f32,
        color: Rgb,
        s: Surface,
    ) -> &mut Part {
        let center = f.point(Vec3::new(x, y + h / 2.0, z));
        self.push(Shape::Cylinder, center, Vec3::new(d, h, d), f.rot, color, s)
    }

    /// Цилиндр вдоль оси X системы `f` (бревно, труба, колесо) с серединой в (x, y, z).
    #[allow(clippy::too_many_arguments)]
    pub fn log(
        &mut self,
        f: Frame,
        x: f32,
        y: f32,
        z: f32,
        len: f32,
        d: f32,
        color: Rgb,
        s: Surface,
    ) -> &mut Part {
        let center = f.point(Vec3::new(x, y, z));
        let rot = f.rot * Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        self.push(Shape::Cylinder, center, Vec3::new(d, len, d), rot, color, s)
    }

    /// Табличка с надписью; надпись смотрит на +Z системы `f`, а с `back` — на −Z.
    #[allow(clippy::too_many_arguments)]
    pub fn sign(
        &mut self,
        f: Frame,
        x: f32,
        y: f32,
        z: f32,
        w: f32,
        h: f32,
        text: impl ToString,
        bg: Rgb,
        fg: Rgb,
        back: bool,
    ) -> &mut Part {
        let text = text.to_string();
        let normal = f.rot * if back { -Vec3::Z } else { Vec3::Z };
        let center = f.point(Vec3::new(x, y + h / 2.0, z));
        self.labels.push(Label {
            at: center + normal * 0.2,
            normal,
            size: (h * 0.55).min(w / text.chars().count().max(1) as f32 * 1.6),
            text,
            color: fg,
        });
        self.bx(f, x, y, z, w, h, 0.3, bg, Surface::SmoothPlastic)
    }

    /// Живая надпись `id` лицом к +Z системы `f` с серединой в её начале, см. `city/screens.rs`.
    pub fn screen(&mut self, f: Frame, w: f32, h: f32, id: u8) {
        let size = Vec3::new(w, h, 0.0);
        self.push(
            Shape::Screen,
            f.at,
            size,
            f.rot,
            [0, 0, id],
            Surface::Screen,
        );
    }

    /// Деталь, которой нет в Roblox-версии: надпись без таблички.
    pub fn text(&mut self, at: Vec3, normal: Vec3, text: impl ToString, color: Rgb, size: f32) {
        self.labels.push(Label {
            at,
            normal,
            text: text.to_string(),
            color,
            size,
        });
    }

    /// Меши: непрозрачный и прозрачный. `offset` — сдвиг к началу меша.
    pub fn triangles(&self, offset: Vec3) -> (Triangles, Triangles) {
        let (mut opaque, mut clear) = (Triangles::default(), Triangles::default());
        for p in &self.parts {
            let out = match p.paint.alpha {
                0 => continue,
                255 => &mut opaque,
                _ => &mut clear,
            };
            shape(out, p, offset);
        }
        (opaque, clear)
    }

    pub fn colliders(&self) -> Vec<Obb> {
        self.parts
            .iter()
            .filter(|p| p.solid)
            .map(Part::obb)
            .collect()
    }
}

fn shape(out: &mut Triangles, p: &Part, offset: Vec3) {
    let c = p.center + offset;
    let h = p.size / 2.0;
    match p.shape {
        Shape::Box => {
            for (normal, u) in [
                (Vec3::Y, Vec3::X),
                (Vec3::NEG_Y, Vec3::X),
                (Vec3::X, Vec3::NEG_Z),
                (Vec3::NEG_X, Vec3::Z),
                (Vec3::Z, Vec3::X),
                (Vec3::NEG_Z, Vec3::NEG_X),
            ] {
                let v = normal.cross(u);
                let (n, u, v) = (normal * h, u * h, v * h);
                let corners = [n - u - v, n + u - v, n + u + v, n - u + v].map(|k| c + p.rot * k);
                out.quad(corners, p.rot * normal, p.paint);
            }
        }
        Shape::Screen => {
            let at = |x: f32, y: f32| c + p.rot * Vec3::new(x * h.x, y * h.y, 0.0);
            let corners = [at(-1.0, -1.0), at(1.0, -1.0), at(1.0, 1.0), at(-1.0, 1.0)];
            out.screen(corners, p.rot * Vec3::Z, p.paint.color[2]);
        }
        Shape::Ball => {
            let r = h.min_element();
            out.ball(c, r, 8, p.paint, |_| 1.0, f32::MIN);
        }
        Shape::Cylinder => {
            const SIDES: usize = 14;
            let ring = |i: usize, y: f32| {
                let (s, k) = (i as f32 / SIDES as f32 * std::f32::consts::TAU).sin_cos();
                Vec3::new(k * h.x, y, s * h.z)
            };
            for i in 0..SIDES {
                let (a, b) = (ring(i, 0.0), ring(i + 1, 0.0));
                let normal = p.rot * ((a + b) / 2.0).normalize_or_zero();
                let quad = [a.with_y(-h.y), a.with_y(h.y), b.with_y(h.y), b.with_y(-h.y)]
                    .map(|k| c + p.rot * k);
                out.quad(quad, normal, p.paint);
                for (y, normal) in [(h.y, Vec3::Y), (-h.y, Vec3::NEG_Y)] {
                    let n = p.rot * normal;
                    let m = out.vertex(c + p.rot * Vec3::new(0.0, y, 0.0), n, p.paint);
                    let ia = out.vertex(c + p.rot * a.with_y(y), n, p.paint);
                    let ib = out.vertex(c + p.rot * b.with_y(y), n, p.paint);
                    if y > 0.0 {
                        out.triangle(m, ib, ia);
                    } else {
                        out.triangle(m, ia, ib);
                    }
                }
            }
        }
    }
}
