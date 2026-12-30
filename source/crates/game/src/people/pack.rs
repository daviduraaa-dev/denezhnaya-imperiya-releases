//! `assets/models/citizens.bin` — все горожане одним файлом: оглавление и сжатый кусок на человека.
//! Собирает его `examples/pack_citizens.rs` из 500 GLB, игра читает нужных людей по одному в фоне.
//!
//! Скелет у всех один ([`BONES`]), вершины лежат в осях своей кости. Числа — целые по два байта, дорожки
//! движения записаны разностями соседних кадров: так они сжимаются в несколько раз лучше.
//! Русские строки здесь для журнала разработчика, без перевода.

use std::{
    io::{Read, Write},
    path::Path,
};

use bevy::math::{Quat, Vec3};
use flate2::{Compression, read::DeflateDecoder, write::DeflateEncoder};
use serde::{Deserialize, Serialize};

/// Кости и их родители; родитель всегда раньше.
pub const BONES: [(&str, usize); 20] = [
    ("root", 0),
    ("pelvis", 0),
    ("chest", 1),
    ("head", 2),
    ("hair", 3),
    ("headwear", 3),
    ("backpack", 2),
    ("upper_arm.L", 2),
    ("forearm.L", 7),
    ("hand.L", 8),
    ("upper_arm.R", 2),
    ("forearm.R", 10),
    ("hand.R", 11),
    ("tool", 12),
    ("thigh.L", 1),
    ("shin.L", 14),
    ("foot.L", 15),
    ("thigh.R", 1),
    ("shin.R", 17),
    ("foot.R", 18),
];
pub const COUNT: usize = BONES.len();
/// Подробность: 0 — полная модель, 1 и 2 — упрощённые.
pub const LEVELS: usize = 3;
/// Кадров в секунде у клипов.
pub const FPS: f32 = 30.0;

const MAGIC: &[u8; 8] = b"DICIT\0\0\x01";
/// Координаты и сдвиги: ±4 м с шагом 0,12 мм.
const METRE: f32 = 8192.0;
const UNIT: f32 = 32767.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Age {
    Child,
    Adult,
    Elder,
}

/// Строка оглавления.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// `street/city-001`, `logging/lumberjack-007`.
    pub id: String,
    /// `street` или ключ отдела (`UnitKind::key`).
    pub job: String,
    pub age: Age,
    /// Скорость шага без скольжения, м/с. У людей в пальто и халатах шаг короче.
    pub walk: f32,
    offset: u64,
    size: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Move {
    Idle,
    Walk,
    Run,
    Wave,
    Jump,
    Dance,
    Skip,
    Cartwheel,
    Work,
}

impl Move {
    pub const ALL: [Self; 9] = [
        Self::Idle,
        Self::Walk,
        Self::Run,
        Self::Wave,
        Self::Jump,
        Self::Dance,
        Self::Skip,
        Self::Cartwheel,
        Self::Work,
    ];

    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "idle" => Self::Idle,
            "walk" => Self::Walk,
            "run" => Self::Run,
            "wave" => Self::Wave,
            "jump" => Self::Jump,
            "dance" => Self::Dance,
            "skip" => Self::Skip,
            "cartwheel" => Self::Cartwheel,
            "work" => Self::Work,
            _ => return None,
        })
    }

    /// Клип, после которого человек возвращается к прежнему занятию.
    pub fn once(self) -> bool {
        matches!(self, Self::Wave | Self::Jump | Self::Cartwheel)
    }
}

/// Положение кости относительно родителя.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bone {
    pub at: Vec3,
    pub turn: Quat,
    pub scale: Vec3,
}

impl Default for Bone {
    fn default() -> Self {
        Self {
            at: Vec3::ZERO,
            turn: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }
}

type Packed = [i16; 10];

impl Bone {
    fn pack(&self) -> Packed {
        let mut out = [0; 10];
        let q = self.turn.normalize();
        let numbers = self.at.to_array().map(|v| v * METRE).into_iter();
        let numbers = numbers.chain(q.to_array().map(|v| v * UNIT));
        let numbers = numbers.chain(self.scale.to_array().map(|v| v * METRE));
        for (to, v) in out.iter_mut().zip(numbers) {
            *to = v.round() as i16;
        }
        out
    }

    fn unpack(p: &Packed) -> Self {
        let f = |i: usize, unit: f32| f32::from(p[i]) / unit;
        Self {
            at: Vec3::new(f(0, METRE), f(1, METRE), f(2, METRE)),
            turn: Quat::from_xyzw(f(3, UNIT), f(4, UNIT), f(5, UNIT), f(6, UNIT)),
            scale: Vec3::new(f(7, METRE), f(8, METRE), f(9, METRE)),
        }
    }

    /// `turn` соседних кадров лежат рядом: хватает прямой с нормировкой.
    pub fn lerp(&self, to: &Self, k: f32) -> Self {
        let near = if self.turn.dot(to.turn) < 0.0 {
            -to.turn
        } else {
            to.turn
        };
        Self {
            at: self.at.lerp(to.at, k),
            turn: (self.turn * (1.0 - k) + near * k).normalize(),
            scale: self.scale.lerp(to.scale, k),
        }
    }
}

pub type Pose = [Bone; COUNT];

#[derive(Clone, Debug, PartialEq)]
pub struct Clip {
    pub kind: Move,
    pub seconds: f32,
    /// Кадры подряд, в каждом — все кости.
    frames: Vec<[Packed; COUNT]>,
    /// Путь ступней назад от начала клипа по кадрам, м: на столько человек уходит вперёд.
    travel: Vec<f32>,
}

impl Clip {
    /// `travel` пустой у клипов, где человек стоит на месте.
    pub fn new(kind: Move, seconds: f32, frames: &[Pose], travel: Vec<f32>) -> Self {
        assert!(frames.len() > 1 && (travel.is_empty() || travel.len() == frames.len()));
        Self {
            kind,
            seconds,
            frames: frames.iter().map(|f| f.map(|b| b.pack())).collect(),
            travel,
        }
    }

    /// Кадр перед моментом `phase` (0..1) и доля до следующего.
    fn frame(&self, phase: f32) -> (usize, f32) {
        let last = self.frames.len() - 1;
        let at = phase.clamp(0.0, 1.0) * last as f32;
        let i = (at as usize).min(last - 1);
        (i, at - i as f32)
    }

    pub fn pose(&self, phase: f32) -> Pose {
        let (i, k) = self.frame(phase);
        let (a, b) = (&self.frames[i], &self.frames[i + 1]);
        std::array::from_fn(|n| Bone::unpack(&a[n]).lerp(&Bone::unpack(&b[n]), k))
    }

    /// Пройденное к этому моменту, м; `phase` — в кругах, больше единицы — следующие круги.
    pub fn travel(&self, phase: f32) -> f32 {
        let Some(&whole) = self.travel.last() else {
            return 0.0;
        };
        let (i, k) = self.frame(phase.fract());
        let part = self.travel[i] + (self.travel[i + 1] - self.travel[i]) * k;
        phase.floor() * whole + part
    }
}

/// Сетка человека одной подробности; вершины — в осях своих костей.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shape {
    pub points: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// sRGB.
    pub colors: Vec<[u8; 3]>,
    pub bones: Vec<u8>,
    pub indices: Vec<u16>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub levels: [Shape; LEVELS],
    pub clips: Vec<Clip>,
}

impl Person {
    /// Клипа нет только у чужого занятия (`work` у прохожего) — тогда человек стоит.
    pub fn clip(&self, kind: Move) -> &Clip {
        let find = |kind| self.clips.iter().find(|c| c.kind == kind);
        find(kind)
            .or_else(|| find(Move::Idle))
            .unwrap_or(&self.clips[0])
    }

    fn write(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for shape in &self.levels {
            put(&mut out, shape.points.len());
            put(&mut out, shape.indices.len());
            for axis in 0..3 {
                put_all(
                    &mut out,
                    shape
                        .points
                        .iter()
                        .map(|p| (p[axis] * METRE).round() as i16),
                );
            }
            for axis in 0..3 {
                out.extend(
                    shape
                        .normals
                        .iter()
                        .map(|n| (n[axis] * 127.0).round() as i8 as u8),
                );
            }
            for channel in 0..3 {
                out.extend(shape.colors.iter().map(|c| c[channel]));
            }
            out.extend(&shape.bones);
            put_all(&mut out, shape.indices.iter().map(|&i| i as i16));
        }
        put(&mut out, self.clips.len());
        for clip in &self.clips {
            put(&mut out, clip.kind as usize);
            put(&mut out, clip.frames.len());
            put(&mut out, usize::from(!clip.travel.is_empty()));
            out.extend(clip.seconds.to_le_bytes());
            out.extend(clip.travel.iter().flat_map(|v| v.to_le_bytes()));
            for bone in 0..COUNT {
                for number in 0..10 {
                    put_all(&mut out, clip.frames.iter().map(|f| f[bone][number]));
                }
            }
        }
        out
    }

    fn read(bytes: &[u8]) -> Result<Self, String> {
        let mut from = Reader(bytes);
        let mut levels: [Shape; LEVELS] = Default::default();
        for shape in &mut levels {
            let (points, indices) = (from.count()?, from.count()?);
            let axis = |from: &mut Reader| from.numbers(points);
            let (x, y, z) = (axis(&mut from)?, axis(&mut from)?, axis(&mut from)?);
            let metre = |v: i16| f32::from(v) / METRE;
            shape.points = (0..points)
                .map(|i| [metre(x[i]), metre(y[i]), metre(z[i])])
                .collect();
            let normals = from.take(points * 3)?;
            let side = |v: u8| f32::from(v as i8) / 127.0;
            shape.normals = (0..points)
                .map(|i| {
                    let n = [0, 1, 2].map(|a| side(normals[a * points + i]));
                    Vec3::from_array(n).normalize_or(Vec3::Y).to_array()
                })
                .collect();
            let colors = from.take(points * 3)?;
            shape.colors = (0..points)
                .map(|i| [0, 1, 2].map(|c| colors[c * points + i]))
                .collect();
            shape.bones = from.take(points)?.to_vec();
            shape.indices = from
                .numbers(indices)?
                .into_iter()
                .map(|i| i as u16)
                .collect();
            let known = shape.bones.iter().all(|&b| usize::from(b) < COUNT);
            if !known || shape.indices.iter().any(|&i| usize::from(i) >= points) {
                return Err("номер вершины или кости за пределами модели".into());
            }
        }
        let mut clips = Vec::new();
        for _ in 0..from.count()? {
            let kind = *Move::ALL.get(from.count()?).ok_or("неизвестный клип")?;
            let (count, walks) = (from.count()?, from.count()? != 0);
            if count < 2 {
                return Err("в клипе меньше двух кадров".into());
            }
            let seconds = from.float()?;
            let travel = (0..if walks { count } else { 0 })
                .map(|_| from.float())
                .collect::<Result<_, _>>()?;
            let mut frames = vec![[[0; 10]; COUNT]; count];
            for bone in 0..COUNT {
                for number in 0..10 {
                    for (frame, v) in frames.iter_mut().zip(from.numbers(count)?) {
                        frame[bone][number] = v;
                    }
                }
            }
            clips.push(Clip {
                kind,
                seconds,
                frames,
                travel,
            });
        }
        if clips.is_empty() {
            return Err("нет клипов".into());
        }
        Ok(Self { levels, clips })
    }
}

fn put(out: &mut Vec<u8>, count: usize) {
    out.extend((count as u32).to_le_bytes());
}

/// Ряд чисел разностями соседних: сначала младшие байты, потом старшие.
fn put_all(out: &mut Vec<u8>, numbers: impl Iterator<Item = i16>) {
    let mut last = 0i16;
    let steps: Vec<[u8; 2]> = numbers
        .map(|v| {
            let step = v.wrapping_sub(last);
            last = v;
            step.to_le_bytes()
        })
        .collect();
    out.extend(steps.iter().map(|b| b[0]));
    out.extend(steps.iter().map(|b| b[1]));
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], String> {
        let (head, rest) = self.0.split_at_checked(count).ok_or("файл обрезан")?;
        self.0 = rest;
        Ok(head)
    }

    fn word(&mut self) -> Result<[u8; 4], String> {
        Ok(self.take(4)?.try_into().expect("взято четыре байта"))
    }

    fn count(&mut self) -> Result<usize, String> {
        Ok(u32::from_le_bytes(self.word()?) as usize)
    }

    fn float(&mut self) -> Result<f32, String> {
        Ok(f32::from_le_bytes(self.word()?))
    }

    fn numbers(&mut self, count: usize) -> Result<Vec<i16>, String> {
        let (low, high) = self.take(count * 2)?.split_at(count);
        let mut last = 0i16;
        let steps = low
            .iter()
            .zip(high)
            .map(|(&a, &b)| i16::from_le_bytes([a, b]));
        Ok(steps
            .map(|step| {
                last = last.wrapping_add(step);
                last
            })
            .collect())
    }
}

/// Все горожане: оглавление и сжатые куски. Распаковываются только те, кто вышел на улицу.
pub struct Citizens {
    pub entries: Vec<Entry>,
    data: Vec<u8>,
}

impl Citizens {
    pub fn file(assets: &Path) -> std::path::PathBuf {
        assets.join("models/citizens.bin")
    }

    pub fn read(assets: &Path) -> Result<Self, String> {
        let path = Self::file(assets);
        let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut from = Reader(&bytes);
        if from.take(MAGIC.len())? != MAGIC {
            return Err("не тот вид файла горожан".into());
        }
        let size = from.count()?;
        let entries: Vec<Entry> =
            serde_json::from_slice(from.take(size)?).map_err(|e| e.to_string())?;
        let data = from.0.to_vec();
        for entry in &entries {
            if entry.offset.saturating_add(entry.size.into()) > data.len() as u64 {
                return Err(format!("{}: файл обрезан", entry.id));
            }
        }
        Ok(Self { entries, data })
    }

    pub fn person(&self, index: usize) -> Result<Person, String> {
        let entry = &self.entries[index];
        let start = entry.offset as usize;
        let mut bytes = Vec::new();
        DeflateDecoder::new(&self.data[start..start + entry.size as usize])
            .read_to_end(&mut bytes)
            .map_err(|e| format!("{}: {e}", entry.id))?;
        Person::read(&bytes).map_err(|e| format!("{}: {e}", entry.id))
    }

    /// Собрать файл. `people` — имя, занятие, возраст и человек.
    pub fn write(path: &Path, people: &[(String, String, Age, Person)]) -> std::io::Result<()> {
        let (mut entries, mut data) = (Vec::new(), Vec::new());
        for (id, job, age, person) in people {
            let mut packer = DeflateEncoder::new(Vec::new(), Compression::best());
            packer.write_all(&person.write())?;
            let part = packer.finish()?;
            let walk = person.clip(Move::Walk);
            entries.push(Entry {
                id: id.clone(),
                job: job.clone(),
                age: *age,
                walk: walk.travel(1.0) / walk.seconds,
                offset: data.len() as u64,
                size: part.len() as u32,
            });
            data.extend(part);
        }
        let list = serde_json::to_vec(&entries)?;
        let mut out = MAGIC.to_vec();
        put(&mut out, list.len());
        out.extend(list);
        out.extend(data);
        std::fs::write(path, out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Citizens {
        Citizens::read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets")).unwrap()
    }

    #[test]
    fn five_hundred_people_and_every_department_has_workers() {
        let all = all();
        assert_eq!(all.entries.len(), 500);
        let count = |job: &str| all.entries.iter().filter(|e| e.job == job).count();
        assert_eq!(count("street"), 200);
        for unit in di_core::UnitKind::ALL {
            assert_eq!(count(unit.key()), 20, "{unit:?}");
        }
        assert!(all.entries.iter().any(|e| e.age == Age::Child));
        assert!(all.entries.iter().any(|e| e.age == Age::Elder));
    }

    /// Каждый читается, упрощённые сетки легче, клипы идут по кругу без рывка.
    #[test]
    fn everyone_unpacks() {
        let all = all();
        for (i, entry) in all.entries.iter().enumerate() {
            let person = all.person(i).unwrap();
            let size = person.levels.each_ref().map(|l| l.indices.len());
            assert!(
                2 * size[0] > 3 * size[1] && size[1] > size[2] && size[2] > 300,
                "{size:?}"
            );
            let street = entry.job == "street";
            assert_ne!(
                person.clip(Move::Work).kind == Move::Work,
                street,
                "{}",
                entry.id
            );
            assert!(
                (0.6..3.0).contains(&entry.walk),
                "{}: {}",
                entry.id,
                entry.walk
            );
            for clip in &person.clips {
                let (first, last) = (clip.pose(0.0), clip.pose(1.0));
                for (a, b) in first.iter().zip(&last) {
                    assert!(a.at.distance(b.at) < 0.02, "{} {:?}", entry.id, clip.kind);
                }
            }
        }
    }

    #[test]
    fn broken_file_is_an_error_not_a_crash() {
        let all = all();
        let person = all.person(0).unwrap();
        let bytes = person.write();
        let again = Person::read(&bytes).unwrap();
        assert!(again.clips == person.clips && again.levels[0].points == person.levels[0].points);
        for size in [0, 5, 100, bytes.len() / 2, bytes.len() - 1] {
            assert!(Person::read(&bytes[..size]).is_err());
        }
    }
}
