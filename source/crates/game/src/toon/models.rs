//! Модели `assets/models/*.glb` в основной памяти. Читаются в фоне по требованию, по одной на вид:
//! на видеокарту уходят не они, а собранные из них куски города.
//! Русские строки здесь для журнала разработчика, без перевода.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

use bevy::{log::error, math::Vec3};

use super::{
    catalog::{Catalog, Model, ModelId},
    rig::{self, Marks, Rig},
};

/// Подробность: 0 — полная модель, 1 и 2 — упрощённые.
pub const LEVELS: usize = 3;

/// Часть модели одного цвета; у упрощённых моделей цвет свой у каждой вершины.
pub struct Part {
    /// Номер куска в [`Model::stack`].
    pub segment: usize,
    pub key: String,
    pub points: Vec<[f32; 3]>,
    pub min_y: f32,
    pub normals: Vec<[f32; 3]>,
    /// Номера цветов вершин, только у упрощённых моделей.
    pub slots: Vec<u8>,
    pub indices: Vec<u32>,
}

impl Part {
    /// Вывернутая оболочка на `thick` шире части: видна только каёмкой по краям, как контур у моделей,
    /// где она вшита. Мелкие куски не обводятся — линия съела бы их целиком.
    pub fn shell(&self, marks: &[u8], thick: f32) -> Part {
        const SMALL: f32 = 0.8;
        // вершины одного места с разными нормалями расходятся вместе, иначе на рёбрах будут щели
        let mut groups: HashMap<([i32; 3], u8), usize> = HashMap::new();
        let mut normals: Vec<Vec<Vec3>> = Vec::new();
        let group: Vec<usize> = (0..self.points.len())
            .map(|i| {
                let place = self.points[i].map(|v| (v * 500.0).round() as i32);
                let mark = marks.get(i).copied().unwrap_or(0);
                let id = *groups.entry((place, mark)).or_insert_with(|| {
                    normals.push(Vec::new());
                    normals.len() - 1
                });
                let normal = Vec3::from(self.normals[i]);
                if normals[id].iter().all(|n| n.dot(normal) < 0.98) {
                    normals[id].push(normal);
                }
                id
            })
            .collect();
        let faces = self.indices.as_chunks::<3>().0;
        // связные куски: у каждой группы — номер соседа, корень указывает на себя
        let mut parent: Vec<usize> = (0..normals.len()).collect();
        fn root(parent: &mut [usize], mut i: usize) -> usize {
            while parent[i] != i {
                parent[i] = parent[parent[i]];
                i = parent[i];
            }
            i
        }
        for [a, b, c] in faces {
            let a = root(&mut parent, group[*a as usize]);
            for other in [b, c] {
                let other = root(&mut parent, group[*other as usize]);
                parent[other] = a;
            }
        }
        let mut bounds = vec![(Vec3::INFINITY, Vec3::NEG_INFINITY); normals.len()];
        for (point, &id) in self.points.iter().zip(&group) {
            let (low, high) = &mut bounds[root(&mut parent, id)];
            *low = low.min(Vec3::from(*point));
            *high = high.max(Vec3::from(*point));
        }
        let big = |parent: &mut [usize], id| {
            let (low, high) = bounds[root(parent, id)];
            (high - low).max_element() >= SMALL
        };
        // на ребре грани отходят каждая на свою толщину: сдвиг длиннее, но острый угол не вытягивается
        let shift: Vec<Vec3> = normals
            .iter()
            .map(|list| {
                let mean = list.iter().sum::<Vec3>().normalize_or_zero();
                let tight = list.iter().map(|n| n.dot(mean)).fold(1.0, f32::min);
                mean * thick / tight.max(0.5)
            })
            .collect();
        let mut indices = Vec::with_capacity(self.indices.len());
        for &[a, b, c] in faces {
            if big(&mut parent, group[a as usize]) {
                indices.extend([a, c, b]);
            }
        }
        let points = self.points.iter().zip(&group);
        Part {
            segment: self.segment,
            key: "ink".into(),
            points: points
                .map(|(p, &id)| (Vec3::from(*p) + shift[id]).to_array())
                .collect(),
            min_y: self.min_y - thick,
            normals: self.normals.clone(),
            slots: Vec::new(),
            indices,
        }
    }
}

#[derive(Default)]
pub struct Parts {
    pub levels: [Vec<Part>; LEVELS],
    rig: Rig,
    /// Суставы вершин по уровням.
    marks: Vec<Marks>,
}

/// Модели, прочитанные для одного города. Город выгружен — память свободна.
pub struct Library {
    pub catalog: Arc<Catalog>,
    folder: PathBuf,
    first_level: usize,
    models: Vec<OnceLock<Parts>>,
    previews: Vec<OnceLock<Parts>>,
}

impl Library {
    pub fn new(catalog: Arc<Catalog>, assets: &Path, first_level: usize) -> Self {
        Self {
            first_level,
            previews: catalog.models.iter().map(|_| OnceLock::new()).collect(),
            models: catalog.models.iter().map(|_| OnceLock::new()).collect(),
            folder: assets.join("models"),
            catalog,
        }
    }

    /// Части модели; первый вызов читает файл, остальные потоки ждут.
    /// Испорченная модель — ошибка в журнале и пустое место в городе, а не падение игры.
    pub fn parts(&self, id: ModelId, level: usize) -> &[Part] {
        // Для слабых машин не распаковываем пропущенные уровни всего города.
        // Только выбранный макет может дополнительно запросить уровень 0.
        let (cache, levels) = if level < self.first_level {
            (&self.previews, 0..1)
        } else {
            (&self.models, self.first_level..LEVELS)
        };
        let parts = cache[usize::from(id.0)].get_or_init(|| {
            let model = self.catalog.model(id);
            let mut parts = read(
                &self.folder.join(&model.file),
                model,
                self.catalog.slots,
                levels,
            )
            .unwrap_or_else(|e| {
                error!("модель {}: {e}", model.file);
                Parts::default()
            });
            // макет неподвижен
            if level >= self.first_level {
                (parts.rig, parts.marks) = rig::build(&self.catalog, model, &parts.levels);
            }
            parts
        });
        &parts.levels[level]
    }

    /// Движение вида; есть, когда модель уже прочитана вызовом [`Self::parts`].
    pub fn rig(&self, id: ModelId) -> Option<&Rig> {
        self.models[usize::from(id.0)].get().map(|p| &p.rig)
    }

    /// Суставы вершин части; пусто — двигается только тело целиком.
    pub fn marks(&self, id: ModelId, level: usize, part: usize) -> &[u8] {
        let marks = self.models[usize::from(id.0)].get().map(|p| &p.marks);
        marks
            .and_then(|m| m.get(level)?.get(part))
            .map_or(&[], Vec::as_slice)
    }
}

fn read(
    path: &Path,
    model: &Model,
    slots: usize,
    levels: std::ops::Range<usize>,
) -> Result<Parts, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let file = gltf::Gltf::from_slice(&bytes).map_err(|e| e.to_string())?;
    let blob = file.blob.as_deref().ok_or("нет двоичной части")?;
    let mut out = Parts::default();
    for mesh in file.meshes() {
        let name = mesh.name().ok_or("меш без имени")?;
        // вид_кусок_ключ
        let (segment, key) = name
            .strip_prefix(model.id.as_str())
            .and_then(|rest| rest.strip_prefix('_'))
            .and_then(|rest| rest.split_once('_'))
            .ok_or_else(|| format!("имя части {name}"))?;
        let segment = model
            .stack
            .iter()
            .position(|s| s.seg == segment)
            .ok_or_else(|| format!("кусок {segment} не записан в stack"))?;
        let level = match key {
            "lod1" => 1,
            "lod2" => 2,
            _ => 0,
        };
        if !levels.contains(&level) {
            continue;
        }
        for primitive in mesh.primitives() {
            let reader = primitive.reader(|_| Some(blob));
            let missing = || format!("{name}: нет данных вершин");
            let points: Vec<_> = reader.read_positions().ok_or_else(missing)?.collect();
            let normals = reader.read_normals().ok_or_else(missing)?.collect();
            let indices = reader.read_indices().ok_or_else(missing)?;
            let slots = if level == 0 {
                Vec::new()
            } else {
                let uv = reader.read_tex_coords(0).ok_or_else(missing)?.into_f32();
                uv.map(|[u, _]| (u * slots as f32) as u8).collect()
            };
            out.levels[level].push(Part {
                segment,
                key: key.into(),
                min_y: points.iter().map(|v| v[1]).fold(f32::INFINITY, f32::min),
                points,
                normals,
                slots,
                indices: indices.into_u32().collect(),
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::toon::catalog::of_project as catalog;

    #[test]
    fn minimal_detail_decodes_only_far_models_until_preview() {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let library = Library::new(Arc::new(catalog()), &assets, 2);
        let id = library.catalog.find("glass");
        let index = usize::from(id.0);
        assert!(!library.parts(id, 2).is_empty());
        let normal = &library.models[index].get().unwrap().levels;
        assert!(normal[0].is_empty() && normal[1].is_empty());
        assert!(library.previews[index].get().is_none());
        assert!(!library.parts(id, 0).is_empty());
        assert!(library.previews[index].get().unwrap().levels[2].is_empty());
    }

    /// Оболочка куба ровно на толщину больше, вывернута и без щелей; крошка рядом не обводится.
    #[test]
    fn the_shell_is_an_inverted_bigger_box() {
        let mut part = Part {
            segment: 0,
            key: "wall".into(),
            points: Vec::new(),
            min_y: 0.0,
            normals: Vec::new(),
            slots: Vec::new(),
            indices: Vec::new(),
        };
        for (center, half) in [(Vec3::Y, 1.0), (Vec3::X * 9.0, 0.2)] {
            for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
                for n in [axis, -axis] {
                    let (u, v) = n.any_orthonormal_pair();
                    let first = part.points.len() as u32;
                    for corner in [-u - v, u - v, u + v, v - u] {
                        part.points.push((center + (n + corner) * half).to_array());
                        part.normals.push(n.to_array());
                    }
                    part.indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
                }
            }
        }
        let shell = part.shell(&[], 0.3);
        assert_eq!(shell.indices.len(), 36, "мелкий куб остался без контура");
        for tri in shell.indices.as_chunks::<3>().0 {
            let [a, b, c] = tri.map(|i| Vec3::from(shell.points[i as usize]) - Vec3::Y);
            for p in [a, b, c] {
                assert!((p.abs() - 1.3).abs().max_element() < 1e-4, "{p}");
            }
            let normal = Vec3::from(shell.normals[tri[0] as usize]);
            assert!((b - a).cross(c - a).dot(normal) < 0.0, "грань не вывернута");
        }
    }

    /// Каждая часть каждого вида читается и красится во всех трёх уровнях.
    #[test]
    fn every_model_reads() {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let library = Library::new(Arc::new(catalog()), &assets, 0);
        let catalog = &library.catalog;
        for (i, model) in catalog.models.iter().enumerate() {
            let slots = catalog.slots(model, &model.pal);
            for level in 0..LEVELS {
                let parts = library.parts(ModelId(i as u16), level);
                assert!(
                    !parts.is_empty() || (level > 0 && model.id == "inkprim"),
                    "{}",
                    model.id
                );
                for part in parts {
                    if level == 0 {
                        let look = catalog.look(model, &model.pal, &part.key);
                        assert!(look.is_ok(), "{look:?}");
                    } else {
                        for slot in &part.slots {
                            assert!(slots[usize::from(*slot)].is_some(), "{}", model.id);
                        }
                    }
                }
            }
        }
    }
}
