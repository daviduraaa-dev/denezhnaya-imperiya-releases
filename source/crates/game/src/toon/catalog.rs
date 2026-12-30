//! Каталог видов `assets/models/catalog.json`: поля описаны в `assets/models/README.md`.
//! Русские строки здесь для журнала разработчика, без перевода.

use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
};

use bevy::math::Vec2;
use serde::Deserialize;

use super::surface::Surface;

pub type Rgb = [u8; 3];

/// Видов в каталоге не больше этого: под них отведена таблица суставов.
pub const MODELS: usize = 512;

/// Номер вида в [`Catalog::models`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ModelId(pub u16);

/// Чем покрашена часть.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    pub color: Rgb,
    pub alpha: u8,
    pub surface: Surface,
}

impl Paint {
    pub const fn new(color: Rgb, surface: Surface) -> Self {
        Self {
            color,
            alpha: 255,
            surface,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct Catalog {
    /// Ширина палитры: номер цвета ключа записан в развёртке упрощённых моделей.
    pub slots: usize,
    /// Материал → шероховатость и металличность.
    pub surfaces: BTreeMap<Surface, [f32; 2]>,
    keys: BTreeMap<String, Key>,
    by_building: HashMap<String, Vec<String>>,
    by_decor: HashMap<String, Vec<String>>,
    series: HashMap<String, Series>,
    premium: HashMap<String, String>,
    decor: HashMap<String, Decor>,
    /// Украшения у входа: на сколько впереди центра участка.
    pub decor_front_z: f32,
    pub car_colors: Vec<Rgb>,
    pub models: Vec<Model>,
    #[serde(skip)]
    ids: HashMap<String, ModelId>,
}

/// Серия косметики: перекраска, набор вокруг здания и украшение крыши.
#[derive(Debug, Deserialize)]
pub struct Series {
    pub pal: Palette,
    pub kit: String,
    pub roof: String,
    /// Украшение крыши не перекрашивается.
    #[serde(default)]
    pub roof_own_palette: bool,
}

/// Украшение, надетое на здание.
#[derive(Debug, Deserialize)]
pub struct Decor {
    pub model: String,
    pub mount: Mount,
    #[serde(default)]
    pub pal: Palette,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Mount {
    Roof,
    Front,
}

/// Чем красится часть с этим ключом.
#[derive(Debug, Deserialize)]
struct Key {
    slot: usize,
    pal: Option<String>,
    #[serde(default)]
    white: f32,
    color: Option<Rgb>,
    surface: Option<Surface>,
    alpha: Option<f32>,
    #[serde(default)]
    hidden: bool,
    #[serde(default)]
    mix: bool,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Palette {
    pub wall: Option<Rgb>,
    pub wall_mat: Option<Surface>,
    pub trim: Option<Rgb>,
    pub trim_mat: Option<Surface>,
    pub roof: Option<Rgb>,
    pub roof_mat: Option<Surface>,
    pub glass: Option<Rgb>,
    pub accent: Option<Rgb>,
}

impl Palette {
    /// Эта палитра, а чего в ней нет — из `base`.
    pub fn over(&self, base: &Self) -> Self {
        Self {
            wall: self.wall.or(base.wall),
            wall_mat: self.wall_mat.or(base.wall_mat),
            trim: self.trim.or(base.trim),
            trim_mat: self.trim_mat.or(base.trim_mat),
            roof: self.roof.or(base.roof),
            roof_mat: self.roof_mat.or(base.roof_mat),
            glass: self.glass.or(base.glass),
            accent: self.accent.or(base.accent),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct Model {
    pub id: String,
    /// Название вида для игрока.
    #[serde(default)]
    pub name: String,
    pub file: String,
    #[serde(default)]
    pub pal: Palette,
    /// Варианты цвета стен для городской застройки.
    #[serde(default)]
    pub walls: Vec<Rgb>,
    /// Материал, который вид задаёт сам и серия не меняет.
    #[serde(default)]
    mats: BTreeMap<String, Surface>,
    #[serde(default)]
    pub twist: f32,
    #[serde(default = "one")]
    pub scale: f32,
    pub stack: Vec<Segment>,
    /// Углы вида при одном блоке этажей; высоту здания даёт [`Model::assemble`].
    min: [f32; 3],
    max: [f32; 3],
    facade: BTreeMap<String, f32>,
}

fn one() -> f32 {
    1.0
}

/// Кусок здания: `share` — доля высоты корпуса, которую он заполняет повторами.
#[derive(Debug, Deserialize)]
pub struct Segment {
    pub seg: String,
    pub h: f32,
    share: Option<f32>,
}

impl Segment {
    pub fn repeats(&self) -> bool {
        self.share.is_some()
    }
}

/// Где стоит очередной кусок.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    /// Номер в [`Model::stack`].
    pub segment: usize,
    /// Высота низа.
    pub y: f32,
    /// Поворот вокруг Y, радианы.
    pub turn: f32,
}

impl Catalog {
    pub fn read(assets: &Path) -> Result<Self, String> {
        let path = assets.join("models/catalog.json");
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut catalog: Self =
            serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        catalog.ids = (0..)
            .map(ModelId)
            .zip(&catalog.models)
            .map(|(id, model)| (model.id.clone(), id))
            .collect();
        Ok(catalog)
    }

    pub fn model(&self, id: ModelId) -> &Model {
        &self.models[usize::from(id.0)]
    }

    /// Вид по имени. Имена приходят из самого каталога и из кода, поэтому отсутствие — ошибка данных.
    pub fn find(&self, name: &str) -> ModelId {
        *self
            .ids
            .get(name)
            .unwrap_or_else(|| panic!("в каталоге нет вида {name}"))
    }

    /// Виды здания по его постоянному имени; первый — вид по умолчанию.
    pub fn for_building(&self, key: &str) -> &[String] {
        self.by_building.get(key).map_or(&[], Vec::as_slice)
    }

    /// Виды городской застройки.
    pub fn for_decor(&self, key: &str) -> &[String] {
        self.by_decor.get(key).map_or(&[], Vec::as_slice)
    }

    pub fn series(&self, key: &str) -> Option<&Series> {
        self.series.get(key)
    }

    pub fn premium(&self, key: &str) -> Option<ModelId> {
        self.premium.get(key).map(|name| self.find(name))
    }

    pub fn decor(&self, key: &str) -> Option<&Decor> {
        self.decor.get(key)
    }

    /// Цвет и материал части; у невидимой — `None`. `pal` — палитра вида, уже перекрашенная.
    /// Мультяшный контур отдельного материала не требует: его оболочка вывернута уже в модели.
    pub fn look(&self, model: &Model, pal: &Palette, key: &str) -> Result<Option<Paint>, String> {
        let k = self
            .keys
            .get(key)
            .ok_or_else(|| format!("{}: нет ключа {key}", model.id))?;
        if k.hidden {
            return Ok(None);
        }
        self.paint(model, pal, key, k).map(Some)
    }

    /// Цвет века или ресницы: в покое их не видно, рисует их только движение.
    pub fn lid(&self, model: &Model, pal: &Palette, key: &str) -> Option<Paint> {
        let k = self.keys.get(key).filter(|k| k.hidden)?;
        self.paint(model, pal, key, k).ok()
    }

    /// Имена цветов по номеру из развёртки.
    pub fn slot_names(&self) -> Vec<&str> {
        let mut names = vec![""; self.slots];
        for (name, key) in &self.keys {
            names[key.slot] = name;
        }
        names
    }

    /// Номер цвета кузова машин в развёртке упрощённых моделей.
    pub fn paint_slot(&self) -> usize {
        self.keys["Paint"].slot
    }

    /// Цвета упрощённых моделей по номеру из развёртки; чего в палитре вида нет — `None`.
    pub fn slots(&self, model: &Model, pal: &Palette) -> Vec<Option<Paint>> {
        let mut slots = vec![None; self.slots];
        for (name, key) in &self.keys {
            slots[key.slot] = self.paint(model, pal, name, key).ok();
        }
        slots
    }

    fn paint(&self, model: &Model, pal: &Palette, name: &str, k: &Key) -> Result<Paint, String> {
        if k.mix {
            // стена с подмешанными окнами
            let mut sum = [0.0; 3];
            for (part, share) in &model.facade {
                let Some(key) = self.keys.get(part) else {
                    continue;
                };
                let color = self.paint(model, pal, part, key)?.color;
                for (sum, c) in sum.iter_mut().zip(color) {
                    *sum += f32::from(c) * share;
                }
            }
            let wall = self.paint(model, pal, "wall", &self.keys["wall"])?;
            return Ok(Paint {
                color: sum.map(|c| c.round() as u8),
                ..wall
            });
        }
        let missing = |what: &str| format!("{}, ключ {name}: нет {what}", model.id);
        let (mut color, own) = match k.pal.as_deref() {
            Some(from) => {
                let (color, surface) = match from {
                    "wall" => (pal.wall, pal.wall_mat),
                    "trim" => (pal.trim, pal.trim_mat),
                    "roof" => (pal.roof, pal.roof_mat),
                    "glass" => (pal.glass, None),
                    _ => (pal.accent, None),
                };
                (color.ok_or_else(|| missing(from))?, surface)
            }
            None => (k.color.ok_or_else(|| missing("цвета"))?, None),
        };
        for c in &mut color {
            *c = (f32::from(*c) + (255.0 - f32::from(*c)) * k.white).round() as u8;
        }
        // материал, заданный видом, главнее постоянного, а постоянный главнее палитры
        let set = k.pal.as_ref().and_then(|from| model.mats.get(from));
        let surface = match set {
            Some(&set) if name != "glow" => Some(set),
            _ => k.surface.or(own),
        };
        Ok(Paint {
            color,
            alpha: (k.alpha.unwrap_or(1.0) * 255.0).round() as u8,
            surface: surface.ok_or_else(|| missing("материала"))?,
        })
    }
}

impl Model {
    /// Середина и половина стороны вида сверху.
    pub fn footprint(&self) -> (Vec2, Vec2) {
        let (min, max) = (self.min, self.max);
        let side = |a: f32, b: f32| ((a + b) / 2.0, (b - a) / 2.0);
        let ((x, w), (z, d)) = (side(min[0], max[0]), side(min[2], max[2]));
        (Vec2::new(x, z), Vec2::new(w, d))
    }

    /// Сложить здание из кусков: `body` — высота корпуса без верха. Вторым — высота верха.
    pub fn assemble(&self, body: f32) -> (Vec<Placed>, f32) {
        let fixed = match self.stack.first() {
            Some(s) if s.share.is_none() => s.h,
            _ => 0.0,
        };
        let (mut out, mut y, mut turn) = (Vec::new(), 0.0, 0.0);
        for (segment, s) in self.stack.iter().enumerate() {
            let repeat = |share: f32| ((body - fixed) * share / s.h + 0.5).floor().max(1.0) as u32;
            for i in 0..s.share.map_or(1, repeat) {
                if i > 0 {
                    turn += self.twist.to_radians();
                }
                out.push(Placed { segment, y, turn });
                y += s.h;
            }
        }
        (out, y * self.scale)
    }
}

/// Каталог из исходников проекта: нужен проверкам и игры, и библиотеки.
#[doc(hidden)]
pub fn of_project() -> Catalog {
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    Catalog::read(&assets).expect("каталог читается")
}

#[cfg(test)]
mod tests {
    use super::of_project as catalog;

    #[test]
    fn names_resolve() {
        let c = catalog();
        for name in c.by_building.values().chain(c.by_decor.values()).flatten() {
            c.find(name);
        }
        for building in di_core::Building::ALL {
            assert_eq!(
                c.for_building(building.key()).len(),
                usize::from(building.style_count()),
                "{building:?}"
            );
        }
        for series in di_core::cosmetics::Series::ALL {
            let series = c.series(series.key()).expect("серия есть");
            c.find(&series.kit);
            c.find(&series.roof);
        }
        for premium in di_core::cosmetics::Premium::ALL {
            assert!(c.premium(premium.key()).is_some());
        }
        for decor in di_core::cosmetics::Decor::ALL {
            c.find(&c.decor(decor.key()).expect("украшение есть").model);
        }
    }

    #[test]
    fn tower_grows_by_blocks() {
        let c = catalog();
        let model = c.model(c.find("t001")); // низ 12, блок 16, верх 14
        let (placed, top) = model.assemble(60.0);
        assert_eq!(placed.len(), 5);
        assert_eq!(top, 12.0 + 3.0 * 16.0 + 14.0);
        assert_eq!(model.assemble(0.0).0.len(), 3);
    }
}
