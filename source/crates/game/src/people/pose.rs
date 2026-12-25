//! Поза человека: клип, плавный переход между клипами и матрицы костей для шейдера.

use bevy::math::{Affine3A, Quat, Vec3, Vec4};

use super::pack::{BONES, Bone, COUNT, Move, Person, Pose};

/// Стадов в метре: взрослый — около 5 стад, как персонаж Roblox.
pub const SCALE: f32 = 3.0;
/// Переход между клипами, с.
const BLEND: f32 = 0.22;
/// Строк шейдера на человека: по три на кость.
pub const ROWS: usize = COUNT * 3;

const PELVIS: usize = 1;
const LEGS: [(usize, usize, usize); 2] = [(14, 15, 16), (17, 18, 19)];

/// Что человек делает сейчас и из какой позы к этому перешёл.
#[derive(Clone, Debug)]
pub struct Player {
    pub kind: Move,
    /// Момент клипа, 0..1.
    pub phase: f32,
    /// Во сколько раз быстрее записанного.
    pub rate: f32,
    /// Сидит: высота сиденья над полом, стады.
    pub seat: Option<f32>,
    from: Option<Box<Pose>>,
    blend: f32,
    /// Сделанная в последний раз поза: с неё начнётся следующий переход.
    last: Option<Box<Pose>>,
}

impl Player {
    pub fn new(kind: Move, phase: f32, rate: f32) -> Self {
        Self {
            kind,
            phase,
            rate,
            seat: None,
            from: None,
            blend: 1.0,
            last: None,
        }
    }

    /// Перейти к другому клипу; тот же клип продолжается. Одноразовый начинается с начала.
    pub fn play(&mut self, kind: Move) {
        if self.kind == kind {
            return;
        }
        // шаг не сбивается при переходе с ходьбы на бег
        let steps = |k| matches!(k, Move::Walk | Move::Run | Move::Skip);
        if !(steps(self.kind) && steps(kind)) {
            self.phase = 0.0;
        }
        self.kind = kind;
        self.start_blend();
    }

    pub fn sit(&mut self, seat: Option<f32>) {
        if self.seat != seat {
            self.seat = seat;
            self.start_blend();
        }
    }

    fn start_blend(&mut self) {
        self.from = self.last.clone();
        self.blend = if self.from.is_some() { 0.0 } else { 1.0 };
    }

    /// Прошло `dt` секунд. Возвращает, сколько стадов человек прошёл, и закончился ли одноразовый клип.
    pub fn advance(&mut self, person: &Person, dt: f32) -> (f32, bool) {
        let clip = person.clip(self.kind);
        let next = self.phase + dt * self.rate / clip.seconds;
        // пока ноги входят в шаг, человек разгоняется
        let part = ease(self.blend + dt / BLEND * 0.5);
        let path = (clip.travel(next) - clip.travel(self.phase)) * SCALE * part;
        self.blend = (self.blend + dt / BLEND).min(1.0);
        let over = next >= 1.0 && self.kind.once();
        self.phase = if over { 1.0 } else { next.fract() };
        (path, over)
    }

    /// Поза с переходом и матрицы костей: строки аффинных матриц в стадах.
    pub fn rows(&mut self, person: &Person, out: &mut [Vec4]) {
        let mut pose = person.clip(self.kind).pose(self.phase);
        if let Some(seat) = self.seat {
            sit(&mut pose, seat / SCALE);
        }
        if let Some(from) = self.from.as_ref().filter(|_| self.blend < 1.0) {
            let k = ease(self.blend);
            for (bone, old) in pose.iter_mut().zip(from.iter()) {
                *bone = old.lerp(bone, k);
            }
        } else {
            self.from = None;
        }
        write(&pose, out);
        match &mut self.last {
            Some(last) => **last = pose,
            None => self.last = Some(Box::new(pose)),
        }
    }
}

fn ease(k: f32) -> f32 {
    let k = k.clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

/// Посадить: таз на сиденье, бёдра вперёд, голени вниз. Верх тела остаётся из клипа.
fn sit(pose: &mut Pose, seat: f32) {
    // от оси таза до низа бедра
    const UNDER: f32 = 0.09;
    pose[PELVIS].at = Vec3::new(0.0, seat + UNDER, 0.0);
    pose[PELVIS].turn = Quat::IDENTITY;
    for (thigh, shin, foot) in LEGS {
        pose[thigh].turn = Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
        pose[shin].turn = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        pose[foot].turn = Quat::IDENTITY;
    }
}

/// Кости в осях человека, метры.
pub fn globals(pose: &Pose) -> [Affine3A; COUNT] {
    let mut out = [Affine3A::IDENTITY; COUNT];
    for (i, Bone { at, turn, scale }) in pose.iter().enumerate() {
        let own = Affine3A::from_scale_rotation_translation(*scale, *turn, *at);
        out[i] = if i == 0 { own } else { out[BONES[i].1] * own };
    }
    out
}

fn write(pose: &Pose, out: &mut [Vec4]) {
    for (bone, rows) in globals(pose).iter().zip(out.as_chunks_mut::<3>().0) {
        let (m, at) = (bone.matrix3 * SCALE, bone.translation * SCALE);
        let t = m.transpose();
        *rows = [
            Vec3::from(t.x_axis).extend(at.x),
            Vec3::from(t.y_axis).extend(at.y),
            Vec3::from(t.z_axis).extend(at.z),
        ];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::people::pack::Citizens;

    /// Точки подошвы в осях ступни: пятка, середина, носок.
    fn sole(person: &Person, foot: usize) -> [Vec4; 3] {
        let shape = &person.levels[0];
        let own = shape.points.iter().zip(&shape.bones);
        let own: Vec<_> = own.filter(|(_, b)| usize::from(**b) == foot).collect();
        let low = own.iter().map(|(p, _)| p[1]).fold(f32::MAX, f32::min);
        let flat = own.iter().filter(|(p, _)| p[1] < low + 0.01);
        let (back, front) = flat.fold((f32::MAX, f32::MIN), |(a, b), (p, _)| {
            (a.min(p[2]), b.max(p[2]))
        });
        [back, (back + front) / 2.0, front].map(|z| Vec4::new(0.0, low, z, 1.0))
    }

    /// Опорная ступня стоит на месте, пока человек идёт: его путь считается по самому клипу.
    #[test]
    fn feet_do_not_slide() {
        let assets = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let citizens = Citizens::read(&assets).unwrap();
        const DT: f32 = 1.0 / 120.0;
        let mut shares = Vec::new();
        for index in (0..citizens.entries.len()).step_by(9) {
            let person = citizens.person(index).unwrap();
            let soles = LEGS.map(|(_, _, foot)| (foot, sole(&person, foot)));
            for kind in [Move::Walk, Move::Run, Move::Skip] {
                if person.clip(kind).kind != kind {
                    continue;
                }
                let mut player = Player::new(kind, 0.0, 1.0);
                let mut rows = [Vec4::ZERO; ROWS];
                let (mut at, mut slid, mut walked) = (0.0, 0.0, 0.0);
                let mut last: Option<Vec<Vec3>> = None;
                for _ in 0..240 {
                    let (path, _) = player.advance(&person, DT);
                    at += path;
                    player.rows(&person, &mut rows);
                    let points: Vec<Vec3> = soles
                        .iter()
                        .flat_map(|(foot, points)| points.map(|p| (*foot, p)))
                        .map(|(foot, p)| {
                            let row = |i: usize| rows[foot * 3 + i].dot(p);
                            Vec3::new(row(0), row(1), row(2) + at)
                        })
                        .collect();
                    if let Some(last) = last {
                        // сдвиг точек, прижатых к земле; в полёте прижатых нет
                        let held = points.iter().zip(&last);
                        let held = held.filter(|(a, b)| a.y < 0.08 && b.y < 0.08);
                        let moved = held.map(|(a, b)| (a.z - b.z).abs());
                        if let Some(least) = moved.min_by(f32::total_cmp) {
                            slid += least;
                            walked += path;
                        }
                    }
                    last = Some(points);
                }
                shares.push((slid / walked, &citizens.entries[index].id, kind));
            }
        }
        for (kind, limit) in [(Move::Walk, 0.12), (Move::Skip, 0.15), (Move::Run, 0.4)] {
            let own = shares.iter().filter(|s| s.2 == kind);
            let worst = own.max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
            println!("{kind:?}: сдвиг ступни до {:.0} % пути", worst.0 * 100.0);
            // бег короткий и с полётом: ступня касается земли на два-три кадра
            assert!(worst.0 < limit, "ступня скользит: {worst:?}");
        }
    }
}
