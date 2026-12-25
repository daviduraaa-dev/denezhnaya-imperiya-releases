//! Сборка мешей куска города из коробок, шаров и моделей.

use bevy::{
    asset::RenderAssetUsages,
    camera::primitives::Aabb,
    math::{Affine3A, Vec3},
    mesh::{Indices, Mesh, MeshAttributeCompressionFlags, MeshCompressionArgs, PrimitiveTopology},
};

use super::{catalog::Paint, models::Part, surface::Surface};

/// Верх земли вне города.
pub const LAND: f32 = -4.0;
/// Уровень воды: чуть ниже суши, чтобы был виден берег.
pub const SEA: f32 = LAND - 0.7;

/// Грани коробки: низ не рисуется никогда.
pub mod face {
    pub const TOP: u8 = 1;
    pub const EAST: u8 = 2;
    pub const WEST: u8 = 4;
    pub const SOUTH: u8 = 8;
    pub const NORTH: u8 = 16;
    pub const ALL: u8 = 31;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Solid {
    Box {
        center: Vec3,
        size: Vec3,
        paint: Paint,
        faces: u8,
    },
    Ball {
        center: Vec3,
        radius: f32,
        paint: Paint,
    },
}

/// Треугольники одного будущего меша.
#[derive(Default)]
pub struct Triangles {
    points: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    /// sRGB и прозрачность, как их ждёт `surface.wesl`.
    colors: Vec<[f32; 4]>,
    /// Номер поверхности + 32 × номер сустава и номер актёра, как их ждёт `motion.wesl`.
    surfaces: Vec<[f32; 2]>,
    indices: Vec<u32>,
    /// Чьи вершины добавляются сейчас; 0 — неподвижные.
    pub actor: u32,
    pub joint: u8,
    alive: bool,
}

impl Triangles {
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    /// Добавить треугольники другого меша.
    pub fn append(&mut self, mut other: Self) {
        let start = self.points.len() as u32;
        self.alive |= other.alive;
        self.points.append(&mut other.points);
        self.normals.append(&mut other.normals);
        self.colors.append(&mut other.colors);
        self.surfaces.append(&mut other.surfaces);
        self.indices
            .extend(other.indices.into_iter().map(|i| i + start));
    }

    /// Сделать всё не плотнее `alpha`: полупрозрачный макет.
    pub fn fade(&mut self, alpha: f32) {
        for color in &mut self.colors {
            color[3] = color[3].min(alpha);
        }
    }

    pub fn vertex(&mut self, at: Vec3, normal: Vec3, paint: Paint) -> u32 {
        let index = self.points.len() as u32;
        self.points.push(at.to_array());
        self.normals.push(normal.to_array());
        let [r, g, b] = paint.color;
        self.colors
            .push([r, g, b, paint.alpha].map(|c| f32::from(c) / 255.0));
        self.alive |= self.actor != 0;
        self.surfaces.push([
            f32::from(paint.surface as u8) + 32.0 * f32::from(self.joint),
            self.actor as f32,
        ]);
        index
    }

    pub fn triangle(&mut self, a: u32, b: u32, c: u32) {
        self.indices.extend([a, b, c]);
    }

    /// Четырёхугольник, углы против часовой стрелки, если смотреть снаружи.
    pub fn quad(&mut self, corners: [Vec3; 4], normal: Vec3, paint: Paint) {
        let [a, b, c, d] = corners.map(|at| self.vertex(at, normal, paint));
        self.indices.extend([a, b, c, a, c, d]);
    }

    /// Надпись `id` с общей картинки: углы — левый нижний, правый нижний, правый верхний, левый верхний.
    pub fn screen(&mut self, corners: [Vec3; 4], normal: Vec3, id: u8) {
        let first = self.points.len() as u32;
        for (at, [u, v]) in corners
            .into_iter()
            .zip([[0, 255], [255, 255], [255, 0], [0, 0]])
        {
            self.vertex(at, normal, Paint::new([u, v, id], Surface::Screen));
        }
        self.indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
    }

    /// Готовая часть модели: `paint` — по номеру вершины, `joints` — суставы вершин или пусто.
    pub fn part(
        &mut self,
        transform: &Affine3A,
        part: &Part,
        joints: &[u8],
        paint: impl Fn(usize) -> Paint,
    ) {
        let vertex = |out: &mut Self, i: usize| {
            out.joint = joints.get(i).copied().unwrap_or(0);
            let normal = transform.transform_vector3(part.normals[i].into());
            out.vertex(
                transform.transform_point3(part.points[i].into()),
                normal.normalize_or_zero(),
                paint(i),
            )
        };
        // Модели города вращаются только вокруг Y. Обычные части копируем
        // целиком, только для заглублённых строим новую нумерацию вершин.
        let height = |y| transform.translation.y + transform.matrix3.y_axis.y * y;
        if height(part.min_y) < SEA {
            let mut remap = vec![u32::MAX; part.points.len()];
            for tri in part.indices.as_chunks::<3>().0 {
                if tri
                    .iter()
                    .all(|&i| height(part.points[i as usize][1]) < SEA)
                {
                    continue;
                }
                for &i in tri {
                    let id = &mut remap[i as usize];
                    if *id == u32::MAX {
                        *id = vertex(self, i as usize);
                    }
                    self.indices.push(*id);
                }
            }
        } else {
            let first = self.points.len() as u32;
            self.points.reserve(part.points.len());
            for i in 0..part.points.len() {
                vertex(self, i);
            }
            self.indices.extend(part.indices.iter().map(|i| first + i));
        }
    }

    /// Шар дыма, капля или монета: гранёный, этого хватает.
    pub fn ellipsoid(&mut self, transform: &Affine3A, at: Vec3, radii: Vec3, paint: Paint) {
        const RINGS: u32 = 5;
        const AROUND: u32 = 8;
        let first = self.points.len() as u32;
        for ring in 0..=RINGS {
            let (sin, cos) = (ring as f32 / RINGS as f32 * std::f32::consts::PI).sin_cos();
            for step in 0..AROUND {
                let (s, c) = (step as f32 / AROUND as f32 * std::f32::consts::TAU).sin_cos();
                let dir = Vec3::new(sin * c, cos, sin * s);
                let normal = transform.transform_vector3(dir / radii).normalize();
                self.vertex(transform.transform_point3(at + dir * radii), normal, paint);
            }
        }
        for ring in 0..RINGS {
            for step in 0..AROUND {
                let next = (step + 1) % AROUND;
                let id = |r: u32, s: u32| first + r * AROUND + s;
                if ring > 0 {
                    self.triangle(id(ring, step), id(ring, next), id(ring + 1, next));
                }
                if ring + 1 < RINGS {
                    self.triangle(id(ring, step), id(ring + 1, next), id(ring + 1, step));
                }
            }
        }
    }

    /// Планка: `half` — половины её сторон.
    pub fn plank(&mut self, transform: &Affine3A, at: Vec3, half: [Vec3; 3], paint: Paint) {
        for (i, sign) in [
            (0, 1.0),
            (0, -1.0),
            (1, 1.0),
            (1, -1.0),
            (2, 1.0),
            (2, -1.0),
        ] {
            let n = half[i] * sign;
            let u = half[(i + 1) % 3];
            // вторая ось — по правилу правой руки, чтобы грань смотрела наружу
            let v = half[(i + 2) % 3];
            let v = v * n.cross(u).dot(v).signum();
            let corners = [n - u - v, n + u - v, n + u + v, n - u + v];
            let normal = transform.transform_vector3(n).normalize();
            self.quad(
                corners.map(|c| transform.transform_point3(at + c)),
                normal,
                paint,
            );
        }
    }

    pub fn solid(&mut self, solid: &Solid, offset: Vec3, rings: u32) {
        match *solid {
            Solid::Box {
                center,
                size,
                paint,
                faces,
            } => {
                let top = center.y + size.y / 2.0;
                if top <= SEA {
                    return;
                }
                // Дно и подводная часть опор не видны даже на берегу.
                let h = size.y.min(top - SEA);
                self.cuboid(
                    center.with_y(top - h / 2.0) + offset,
                    size.with_y(h),
                    paint,
                    faces,
                );
            }
            Solid::Ball {
                center,
                radius,
                paint,
            } => {
                self.ball(center + offset, radius, rings, paint, |_| 1.0, SEA);
            }
        }
    }

    fn cuboid(&mut self, center: Vec3, size: Vec3, paint: Paint, faces: u8) {
        for (bit, normal, u) in [
            (face::TOP, Vec3::Y, Vec3::X),
            (face::EAST, Vec3::X, Vec3::NEG_Z),
            (face::WEST, Vec3::NEG_X, Vec3::Z),
            (face::SOUTH, Vec3::Z, Vec3::X),
            (face::NORTH, Vec3::NEG_Z, Vec3::NEG_X),
        ] {
            if faces & bit == 0 {
                continue;
            }
            let half = size / 2.0;
            let (n, u, v) = (normal * half, u * half, normal.cross(u) * half);
            let at = center + n;
            self.quad(
                [at - u - v, at + u - v, at + u + v, at - u + v],
                normal,
                paint,
            );
        }
    }

    /// Шар из `rings` колец; `shape` — множитель радиуса по направлению. Что ниже `floor`, не строится.
    pub fn ball(
        &mut self,
        center: Vec3,
        radius: f32,
        rings: u32,
        paint: Paint,
        shape: impl Fn(Vec3) -> f32,
        floor: f32,
    ) {
        let around = rings * 2;
        let point = |ring: f32, step: f32| {
            let (sin, cos) = (ring / rings as f32 * std::f32::consts::PI).sin_cos();
            let (s, c) = (step / around as f32 * std::f32::consts::TAU).sin_cos();
            let dir = Vec3::new(sin * c, cos, sin * s);
            center + dir * radius * shape(dir)
        };
        // Две соседние полосы. Нормаль (ещё четыре вызова shape) нужна
        // только для вершин, на которые ссылается видимый треугольник.
        let row = |r: u32| (0..=around).map(move |s| (point(r as f32, s as f32), u32::MAX));
        let mut upper: Vec<_> = row(0).collect();
        let mut lower = Vec::with_capacity(upper.len());
        for ring in 0..rings {
            lower.clear();
            lower.extend(row(ring + 1));
            for step in 0..around {
                let mut emit = |corners: [(u32, u32); 3]| {
                    let mut rows = [&mut upper, &mut lower];
                    if corners
                        .iter()
                        .all(|&(r, s)| rows[r as usize][s as usize].0.y < floor)
                    {
                        return;
                    }
                    let [a, b, c] = corners.map(|(r, s)| {
                        let (at, id) = &mut rows[r as usize][s as usize];
                        if *id == u32::MAX {
                            let (r, s) = ((ring + r) as f32, s as f32);
                            let normal = if r == 0.0 || r == rings as f32 {
                                (*at - center).normalize()
                            } else {
                                let along = point(r, s + 0.5) - point(r, s - 0.5);
                                let down = point(r + 0.5, s) - point(r - 0.5, s);
                                along.cross(down).normalize()
                            };
                            *id = self.vertex(*at, normal, paint);
                        }
                        *id
                    });
                    self.triangle(a, b, c);
                };
                if ring > 0 {
                    emit([(0, step), (0, step + 1), (1, step + 1)]);
                }
                if ring + 1 < rings {
                    emit([(0, step), (1, step + 1), (1, step)]);
                }
            }
            std::mem::swap(&mut upper, &mut lower);
        }
    }

    /// Меш для видеокарты: из основной памяти он уйдёт сразу после передачи.
    pub fn into_mesh(self) -> Option<(Mesh, Aabb)> {
        if self.is_empty() {
            return None;
        }
        let points = self.points.iter().map(|p| Vec3::from_array(*p));
        let mut aabb = Aabb::enclosing(points)?;
        if self.alive {
            // запас на прыжки, наклоны и дым, чтобы кусок не пропадал у края экрана
            aabb.center.y += 14.0;
            aabb.half_extents += bevy::math::Vec3A::new(10.0, 16.0, 10.0);
        }
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.points)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, self.surfaces)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
        .with_inserted_indices(Indices::U32(self.indices));
        // 48 байт на вершину → 24. Координаты не сжимать: Bevy 0.20.1 при передаче меша на видеокарту
        // теряет их границы (`Mesh::take_gpu_data`), и всё схлопывается в точку.
        let mut args = MeshCompressionArgs::regular();
        args.compress_attributes
            .remove(MeshAttributeCompressionFlags::COMPRESS_POSITION);
        if let Err(error) = mesh.compress_mesh(&args) {
            bevy::log::warn!("меш не сжат: {error:?}");
        }
        Some((mesh, aabb))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAINT: Paint = Paint::new([255; 3], Surface::Rock);

    #[test]
    fn keeps_crossing_triangles_and_discards_buried_vertices() {
        let part = Part {
            segment: 0,
            key: String::new(),
            points: vec![[0., -10., 0.], [1., -8., 0.], [1., -9., 1.], [1., 1., 0.]],
            min_y: -10.,
            normals: vec![[0., 1., 0.]; 4],
            slots: Vec::new(),
            indices: vec![0, 1, 2, 1, 3, 2],
        };
        let mut out = Triangles::default();
        out.part(&Affine3A::IDENTITY, &part, &[], |_| PAINT);
        assert_eq!(out.indices, [0, 1, 2]);
        assert_eq!(out.points, [part.points[1], part.points[3], part.points[2]]);
        let mut raised = Triangles::default();
        raised.part(
            &Affine3A::from_translation(Vec3::Y * 12.),
            &part,
            &[],
            |_| PAINT,
        );
        assert_eq!(raised.indices, part.indices);
    }

    #[test]
    fn no_submerged_boxes_or_unused_sphere_vertices() {
        let mut out = Triangles::default();
        let pier = Solid::Box {
            center: Vec3::Y * -13.,
            size: Vec3::new(4., 14., 4.),
            paint: PAINT,
            faces: face::ALL,
        };
        out.solid(&pier, Vec3::ZERO, 12);
        assert!(out.points.is_empty());
        out.ball(Vec3::Y * SEA, 10., 12, PAINT, |_| 1., SEA);
        assert!(!out.is_empty());
        assert!(out.indices.len() < 12 * 24 * 6);
        assert!(
            out.indices
                .as_chunks::<3>()
                .0
                .iter()
                .all(|tri| { tri.iter().any(|&i| out.points[i as usize][1] >= SEA) })
        );
        for i in 0..out.points.len() {
            assert!(out.indices.contains(&(i as u32)));
        }
    }
}
