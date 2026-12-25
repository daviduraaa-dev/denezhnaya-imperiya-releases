//! Модель на своём месте: треугольники с цветами, суставами и номером актёра.

use bevy::math::{Affine3A, Quat, Vec3};

use super::{
    catalog::{ModelId, Paint, Palette, Rgb},
    geometry::Triangles,
    models::{Library, Part},
    rig::Shape,
    surface::Surface,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    pub model: ModelId,
    pub at: Vec3,
    pub turn: f32,
    pub scale: f32,
    /// Высота корпуса: по ней многоэтажка набирает блоки этажей.
    pub body: f32,
    /// Чем заменить цвета вида.
    pub pal: Option<Box<Palette>>,
    /// Обвести контуром вид, у которого своего в модели нет.
    pub outline: bool,
    /// Цвет машины.
    pub paint: Option<Rgb>,
    /// Мелочь, которой издалека не видно.
    pub small: bool,
}

impl Placement {
    pub fn rotation(&self) -> Quat {
        Quat::from_rotation_y(self.turn)
    }
}

/// Живая надпись на щите неоновой вывески или на поясе хрустального банка: чуть перед самой деталью.
fn label(out: &mut Triangles, t: &Affine3A, part: &Part) {
    let mut put = |turn: f32, half: Vec3, y: f32, id: u8| {
        let t = *t * Affine3A::from_rotation_y(turn);
        let at =
            |x: f32, up: f32| t.transform_point3(Vec3::new(x * half.x, y + up * half.y, half.z));
        let corners = [at(-1.0, -1.0), at(1.0, -1.0), at(1.0, 1.0), at(-1.0, 1.0)];
        out.screen(corners, t.transform_vector3(Vec3::Z).normalize(), id);
    };
    match part.key.as_str() {
        "board" => put(0.0, Vec3::new(6.535, 2.24, 0.34), 7.8, 0),
        "ticker" => {
            for side in 0..4u8 {
                let turn = f32::from(side) * std::f32::consts::FRAC_PI_2;
                put(turn, Vec3::new(15.5, 1.1, 15.55), 9.5, 2 + side);
            }
        }
        _ => {}
    }
}

#[derive(Default)]
pub struct Builder {
    pub opaque: Triangles,
    pub clear: Triangles,
}

/// Толщина контура, стады: как у оболочек, вшитых в модели.
const INK: f32 = 0.3;

const FALLBACK: Paint = Paint::new([128; 3], Surface::SmoothPlastic);

impl Builder {
    /// `actor` — номер строк модели в `motion.rs`; 0 — модель стоит неподвижно.
    pub fn model(
        &mut self,
        library: &Library,
        place: &Placement,
        offset: Vec3,
        level: usize,
        actor: u32,
    ) {
        let catalog = &library.catalog;
        let model = catalog.model(place.model);
        let pal = match &place.pal {
            Some(over) => over.over(&model.pal),
            None => model.pal.clone(),
        };
        let root = Affine3A::from_scale_rotation_translation(
            Vec3::splat(place.scale),
            place.rotation(),
            place.at + offset,
        );
        let slots = if level > 0 {
            catalog.slots(model, &pal)
        } else {
            Vec::new()
        };
        let body = |paint: Paint| match place.paint {
            Some(color) => Paint { color, ..paint },
            None => paint,
        };
        let (stack, _) = model.assemble(place.body);
        let pieces = |segment: usize| {
            let pieces = stack.iter().filter(move |p| p.segment == segment);
            pieces.map(|p| {
                let up = Vec3::Y * p.y;
                root * Affine3A::from_rotation_translation(Quat::from_rotation_y(p.turn), up)
            })
        };
        for out in [&mut self.opaque, &mut self.clear] {
            out.actor = actor;
        }
        for (number, part) in library.parts(place.model, level).iter().enumerate() {
            let marks = match actor {
                0 => &[][..],
                _ => library.marks(place.model, level, number),
            };
            if level > 0 {
                let paint_slot = catalog.paint_slot();
                let color = |i: usize| {
                    let slot = usize::from(part.slots[i]);
                    let paint = slots[slot].unwrap_or(FALLBACK);
                    let paint = if slot == paint_slot {
                        body(paint)
                    } else {
                        paint
                    };
                    // вдали стекло машин и вода непрозрачные
                    Paint {
                        alpha: 255,
                        ..paint
                    }
                };
                for t in pieces(part.segment) {
                    self.opaque.part(&t, part, marks, color);
                }
                continue;
            }
            let paint = match catalog.look(model, &pal, &part.key) {
                Ok(Some(paint)) => paint,
                // веки и ресницы есть только у живых
                Ok(None) if !marks.is_empty() => match catalog.lid(model, &pal, &part.key) {
                    Some(paint) => paint,
                    None => continue,
                },
                _ => continue,
            };
            let target = if paint.alpha < 255 {
                &mut self.clear
            } else {
                &mut self.opaque
            };
            let paint = if part.key == "Paint" {
                body(paint)
            } else {
                paint
            };
            for t in pieces(part.segment) {
                target.part(&t, part, marks, |_| paint);
            }
            let solid =
                paint.alpha == 255 && !matches!(paint.surface, Surface::Glass | Surface::Neon);
            if place.outline
                && actor != 0
                && solid
                && let Ok(Some(ink)) = catalog.look(model, &pal, "ink")
            {
                let shell = part.shell(marks, INK);
                for t in pieces(part.segment) {
                    self.opaque.part(&t, &shell, marks, |_| ink);
                }
            }
        }
        if level == 0 && actor != 0 {
            for (number, part) in library.parts(place.model, 0).iter().enumerate() {
                let joint = library.marks(place.model, 0, number).first();
                self.opaque.joint = joint.copied().unwrap_or(0);
                for t in pieces(part.segment) {
                    label(&mut self.opaque, &t, part);
                }
            }
        }
        if actor != 0
            && level <= 1
            && let Some(rig) = library.rig(place.model)
        {
            for extra in &rig.extras {
                let Some(t) = pieces(extra.segment).next() else {
                    continue;
                };
                self.opaque.joint = extra.joint;
                match extra.shape {
                    Shape::Ball { at, radii } => {
                        self.opaque.ellipsoid(&t, at, radii, extra.paint);
                    }
                    Shape::Blades {
                        at,
                        radius,
                        axis,
                        width,
                    } => {
                        let (u, v) = axis.any_orthonormal_pair();
                        for (long, wide) in [(u, v), (v, u)] {
                            let half = [long * radius, wide * width / 2.0, axis * 0.12];
                            self.opaque.plank(&t, at, half, extra.paint);
                        }
                    }
                }
            }
        }
        for out in [&mut self.opaque, &mut self.clear] {
            (out.actor, out.joint) = (0, 0);
        }
    }
}
