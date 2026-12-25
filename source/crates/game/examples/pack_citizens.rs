//! Собрать `assets/models/citizens.bin` из распакованного `docs/citizens/citizens-animated.zip`:
//!
//! `cargo run --release -p di_game --example pack_citizens -- ПАПКА_С_GLB [ФАЙЛ]`
//!
//! Проверяет скелет, пересчитывает клипы на общие 30 кадров, меряет длину шага по ступням, делает две
//! упрощённые сетки и печатает, сколько занимают и читаются 500 GLB и один файл.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::Instant,
};

use bevy::math::{IVec3, Quat, Vec3};
use di_game::people::{
    pack::{Age, BONES, Bone, COUNT, Citizens, Clip, FPS, LEVELS, Move, Person, Pose, Shape},
    pose::globals,
};
use gltf::animation::util::ReadOutputs;

type Packed = (String, String, Age, Person);

fn main() {
    let mut args = std::env::args().skip(1);
    let folder = PathBuf::from(args.next().expect("нужна папка с GLB"));
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let out = args
        .next()
        .map_or_else(|| Citizens::file(&assets), PathBuf::from);

    let mut files = Vec::new();
    for job in std::fs::read_dir(&folder).expect("папка моделей") {
        for file in std::fs::read_dir(job.unwrap().path()).expect("папка отдела") {
            files.push(file.unwrap().path());
        }
    }
    files.sort();
    let started = Instant::now();
    let size: u64 = files
        .iter()
        .map(|f| {
            let bytes = std::fs::read(f).unwrap();
            let file = gltf::Gltf::from_slice(&bytes).unwrap();
            assert!(file.blob.is_some());
            bytes.len() as u64
        })
        .sum();
    println!(
        "{} GLB: {:.1} МБ, чтение и разбор без сеток и клипов {:.0} мс",
        files.len(),
        size as f64 / 1e6,
        started.elapsed().as_secs_f64() * 1e3
    );

    let started = Instant::now();
    // каждый файл независим: по потоку на ядро, порядок — по именам
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let part = files.len().div_ceil(threads);
    let people: Vec<Packed> = std::thread::scope(|scope| {
        let work: Vec<_> = files
            .chunks(part)
            .map(|files| scope.spawn(|| files.iter().map(|f| convert(f)).collect::<Vec<_>>()))
            .collect();
        work.into_iter().flat_map(|w| w.join().unwrap()).collect()
    });
    let seconds = started.elapsed().as_secs_f64();
    println!("разбор GLB целиком, все потоки: {:.0} мс", seconds * 1e3);
    Citizens::write(&out, &people).unwrap();

    let started = Instant::now();
    let all = Citizens::read(out.parent().and_then(Path::parent).unwrap()).unwrap();
    let open = started.elapsed().as_secs_f64() * 1e3;
    let started = Instant::now();
    let mut triangles = [0; LEVELS];
    for i in 0..all.entries.len() {
        let person = all.person(i).unwrap();
        for (sum, level) in triangles.iter_mut().zip(&person.levels) {
            *sum += level.indices.len() / 3 / all.entries.len();
        }
    }
    println!(
        "{}: {:.1} МБ, открыть {open:.1} мс, распаковать всех одним потоком {:.0} мс; треугольников в среднем {triangles:?}",
        out.display(),
        std::fs::metadata(&out).unwrap().len() as f64 / 1e6,
        started.elapsed().as_secs_f64() * 1e3,
    );
    for age in [Age::Child, Age::Adult, Age::Elder] {
        let mut speeds: Vec<f32> = all
            .entries
            .iter()
            .filter(|e| e.age == age)
            .map(|e| e.walk)
            .collect();
        speeds.sort_by(f32::total_cmp);
        println!(
            "{age:?}: шаг {:.2}–{:.2} м/с, медиана {:.2}",
            speeds[0],
            speeds[speeds.len() - 1],
            speeds[speeds.len() / 2]
        );
    }
}

fn bone(name: &str) -> usize {
    let name = if name.starts_with("tool.") {
        "tool"
    } else {
        name
    };
    BONES
        .iter()
        .position(|(b, _)| *b == name)
        .unwrap_or_else(|| panic!("неизвестная кость {name}"))
}

fn convert(path: &Path) -> Packed {
    let bytes = std::fs::read(path).unwrap();
    let file = gltf::Gltf::from_slice(&bytes).unwrap();
    let blob = file.blob.as_deref().unwrap();
    let mut rest: Pose = [Bone::default(); COUNT];
    let mut full = Shape::default();
    for node in file.nodes() {
        let own = bone(node.name().unwrap());
        for child in node.children() {
            assert_eq!(
                BONES[bone(child.name().unwrap())].1,
                own,
                "{}",
                path.display()
            );
        }
        let (at, turn, scale) = node.transform().decomposed();
        rest[own] = Bone {
            at: at.into(),
            turn: Quat::from_array(turn),
            scale: scale.into(),
        };
        for primitive in node.mesh().iter().flat_map(|m| m.primitives()) {
            let reader = primitive.reader(|_| Some(blob));
            let first = full.points.len();
            full.points.extend(reader.read_positions().unwrap());
            full.normals.extend(reader.read_normals().unwrap());
            let colors = reader.read_colors(0).unwrap().into_rgb_f32();
            full.colors.extend(colors.map(|c| c.map(encode)));
            full.bones.resize(full.points.len(), own as u8);
            let indices = reader.read_indices().unwrap().into_u32();
            full.indices
                .extend(indices.map(|i| u16::try_from(first + i as usize).unwrap()));
        }
    }

    let soles = [16, 19].map(|foot| sole(&full, foot));
    let mut clips = Vec::new();
    for animation in file.animations() {
        let kind = Move::from_name(animation.name().unwrap()).expect("неизвестный клип");
        let mut tracks: Vec<(usize, Vec<f32>, Track)> = Vec::new();
        let mut seconds = 0.0f32;
        for channel in animation.channels() {
            let reader = channel.reader(|_| Some(blob));
            let times: Vec<f32> = reader.read_inputs().unwrap().collect();
            seconds = seconds.max(*times.last().unwrap());
            let track = match reader.read_outputs().unwrap() {
                ReadOutputs::Translations(v) => Track::At(v.map(Vec3::from).collect()),
                ReadOutputs::Scales(v) => Track::Scale(v.map(Vec3::from).collect()),
                ReadOutputs::Rotations(v) => {
                    Track::Turn(v.into_f32().map(Quat::from_array).collect())
                }
                ReadOutputs::MorphTargetWeights(_) => panic!("морфы не ждали"),
            };
            tracks.push((bone(channel.target().node().name().unwrap()), times, track));
        }
        let count = (seconds * FPS).round() as usize + 1;
        let frames: Vec<Pose> = (0..count)
            .map(|i| {
                let t = seconds * i as f32 / (count - 1) as f32;
                let mut pose = rest;
                for (bone, times, track) in &tracks {
                    let next = times.partition_point(|&x| x < t).min(times.len() - 1);
                    let from = next.saturating_sub(1);
                    let span = times[next] - times[from];
                    let k = if span > 0.0 {
                        ((t - times[from]) / span).clamp(0.0, 1.0)
                    } else {
                        1.0
                    };
                    let bone = &mut pose[*bone];
                    match track {
                        Track::At(v) => bone.at = v[from].lerp(v[next], k),
                        Track::Scale(v) => bone.scale = v[from].lerp(v[next], k),
                        Track::Turn(v) => bone.turn = v[from].slerp(v[next], k),
                    }
                }
                pose
            })
            .collect();
        let travel = if matches!(kind, Move::Walk | Move::Run | Move::Skip) {
            travel(&frames, &soles)
        } else {
            Vec::new()
        };
        clips.push(Clip::new(kind, seconds, &frames, travel));
    }
    let walk = clips.iter().find(|c| c.kind == Move::Walk).unwrap().seconds;
    let age = match walk {
        t if t < 0.6 => Age::Child,
        t if t < 0.8 => Age::Adult,
        _ => Age::Elder,
    };
    let job = path
        .parent()
        .unwrap()
        .file_name()
        .unwrap()
        .to_str()
        .unwrap();
    let name = path.file_stem().unwrap().to_str().unwrap();
    let levels = [simplify(&full, 0.055), simplify(&full, 0.12)];
    let [near, far] = levels;
    let person = Person {
        levels: [full, near, far],
        clips,
    };
    (format!("{job}/{name}"), job.into(), age, person)
}

enum Track {
    At(Vec<Vec3>),
    Scale(Vec<Vec3>),
    Turn(Vec<Quat>),
}

/// Линейный цвет → sRGB.
fn encode(v: f32) -> u8 {
    let v = if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    (v * 255.0).round().clamp(0.0, 255.0) as u8
}

/// Пятка, середина и носок подошвы в осях ступни.
fn sole(shape: &Shape, foot: u8) -> [Vec3; 3] {
    let own = shape.points.iter().zip(&shape.bones);
    let points: Vec<Vec3> = own
        .filter(|(_, b)| **b == foot)
        .map(|(p, _)| Vec3::from_array(*p))
        .collect();
    let low = points.iter().map(|p| p.y).fold(f32::MAX, f32::min);
    let flat = points.iter().filter(|p| p.y < low + 0.01).map(|p| p.z);
    let (back, front) = flat.fold((f32::MAX, f32::MIN), |(a, b), z| (a.min(z), b.max(z)));
    [back, (back + front) / 2.0, front].map(|z| Vec3::new(0.0, low, z))
}

/// Путь вперёд по кадрам: на каждом кадре человека несёт та точка подошвы, что стоит на земле.
/// В полёте (бег, вприпрыжку) скорость прежняя.
fn travel(frames: &[Pose], soles: &[[Vec3; 3]; 2]) -> Vec<f32> {
    const GROUND: f32 = 0.032;
    let points: Vec<Vec<Vec3>> = frames
        .iter()
        .map(|pose| {
            let bones = globals(pose);
            let foot = |n: usize| bones[[16, 19][n]];
            (0..2)
                .flat_map(|n| soles[n].map(|p| foot(n).transform_point3(p)))
                .collect()
        })
        .collect();
    let mut steps: Vec<Option<f32>> = points
        .windows(2)
        .map(|w| {
            let held = w[0].iter().zip(&w[1]);
            held.filter(|(a, b)| a.y < GROUND && b.y < GROUND)
                .map(|(a, b)| a.z - b.z)
                .filter(|v| *v > 0.0)
                .max_by(f32::total_cmp)
        })
        .collect();
    let known: Vec<f32> = steps.iter().flatten().copied().collect();
    assert!(!known.is_empty(), "ступни не касаются земли");
    let mut last = *known.last().unwrap();
    for step in &mut steps {
        last = step.unwrap_or(last);
        *step = Some(last);
    }
    let mut out = vec![0.0];
    for step in steps {
        out.push(out[out.len() - 1] + step.unwrap());
    }
    out
}

/// Упрощённая сетка: вершины одной кости в кубике со стороной `cell` сливаются в одну. Место у слитых
/// вершин общее для всех цветов, поэтому на границе цветов нет щелей.
fn simplify(full: &Shape, cell: f32) -> Shape {
    let place = |i: usize| -> (u8, IVec3) {
        let p = Vec3::from_array(full.points[i]) / cell;
        (full.bones[i], p.floor().as_ivec3())
    };
    let mut middles: HashMap<(u8, IVec3), (Vec3, f32)> = HashMap::new();
    for (i, point) in full.points.iter().enumerate() {
        let sum = middles.entry(place(i)).or_insert((Vec3::ZERO, 0.0));
        sum.0 += Vec3::from_array(*point);
        sum.1 += 1.0;
    }
    type Key = (u8, IVec3, [u8; 3]);
    let mut out = Shape::default();
    let mut numbers: HashMap<Key, u16> = HashMap::new();
    let mut normals: Vec<Vec3> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for t in full.indices.as_chunks::<3>().0 {
        let corners = t.map(usize::from);
        let places = corners.map(place);
        if places[0] == places[1] || places[1] == places[2] || places[0] == places[2] {
            continue;
        }
        let at = places.map(|p| {
            let (sum, count) = middles[&p];
            sum / count
        });
        let area = (at[1] - at[0]).cross(at[2] - at[0]);
        let mut sorted = places.map(|(b, c)| (b, c.to_array()));
        sorted.sort_unstable();
        if area.length_squared() < 1e-12 || !seen.insert(sorted) {
            continue;
        }
        for (n, &i) in corners.iter().enumerate() {
            // почти одинаковые оттенки — один цвет
            let color = full.colors[i];
            let key = (places[n].0, places[n].1, color.map(|c| c / 24));
            let number = *numbers.entry(key).or_insert_with(|| {
                out.points.push(at[n].to_array());
                out.colors.push(color);
                out.bones.push(places[n].0);
                normals.push(Vec3::ZERO);
                (out.points.len() - 1) as u16
            });
            normals[usize::from(number)] += area;
            out.indices.push(number);
        }
    }
    out.normals = normals
        .iter()
        .map(|n| n.normalize_or(Vec3::Y).to_array())
        .collect();
    out
}
