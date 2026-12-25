//! Каталог видов `assets/models/catalog.json`: поля описаны в `assets/models/README.md`.

use std::{collections::BTreeMap, path::Path};

use bevy::prelude::*;
use serde::Deserialize;

pub type Rgb = [u8; 3];

#[derive(Resource, Deserialize)]
pub struct Catalog {
    /// Ширина палитры: номер цвета ключа записан в развёртке упрощённых моделей.
    pub slots: usize,
    /// Материал → шероховатость и металличность; `Neon` светится.
    pub surfaces: BTreeMap<String, [f32; 2]>,
    pub keys: BTreeMap<String, Key>,
    pub series: BTreeMap<String, Series>,
    pub models: Vec<Model>,
}

#[derive(Deserialize)]
pub struct Series {
    pub pal: Palette,
}

/// Чем красится часть с этим ключом.
#[derive(Deserialize)]
pub struct Key {
    pub slot: usize,
    pub pal: Option<String>,
    #[serde(default)]
    pub white: f32,
    pub color: Option<Rgb>,
    pub surface: Option<String>,
    pub alpha: Option<f32>,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub mix: bool,
}

#[derive(Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Palette {
    pub wall: Option<Rgb>,
    pub wall_mat: Option<String>,
    pub trim: Option<Rgb>,
    pub trim_mat: Option<String>,
    pub roof: Option<Rgb>,
    pub roof_mat: Option<String>,
    pub glass: Option<Rgb>,
    pub accent: Option<Rgb>,
}

#[derive(Deserialize, Clone)]
pub struct Model {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub file: String,
    #[serde(default)]
    pub pal: Palette,
    #[serde(default)]
    pub mats: BTreeMap<String, String>,
    #[serde(default)]
    pub twist: f32,
    pub stack: Vec<Segment>,
    pub facade: BTreeMap<String, f32>,
    /// Ключи частей, которые должны быть в файле.
    pub parts: Vec<String>,
    /// Треугольников: рядом, lod1, lod2.
    pub tris: [usize; 3],
    pub min: Vec3,
    pub max: Vec3,
}

/// Кусок здания: `share` — доля высоты корпуса, которую он заполняет повторами.
#[derive(Deserialize, Clone)]
pub struct Segment {
    pub seg: String,
    pub h: f32,
    pub share: Option<f32>,
}

/// Как выглядит часть: готовые числа для материала.
#[derive(Clone, PartialEq)]
pub struct Look {
    pub color: Vec3,
    pub alpha: f32,
    pub roughness: f32,
    pub metallic: f32,
    pub glow: bool,
}

/// Где стоит очередной кусок: имя, высота низа, поворот.
pub struct Placed<'a> {
    pub seg: &'a str,
    pub y: f32,
    pub turn: f32,
}

impl Catalog {
    pub fn read(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn look(&self, model: &Model, key: &str) -> Result<Look, String> {
        let k = self
            .keys
            .get(key)
            .ok_or_else(|| format!("нет ключа {key}"))?;
        if k.mix {
            let mut color = Vec3::ZERO;
            for (part, share) in &model.facade {
                color += self.look(model, part)?.color * *share;
            }
            return Ok(Look {
                color,
                ..self.look(model, "wall")?
            });
        }
        let pal = &model.pal;
        let (mut color, own) = match k.pal.as_deref() {
            Some(from) => {
                let (rgb, mat) = match from {
                    "wall" => (pal.wall, &pal.wall_mat),
                    "trim" => (pal.trim, &pal.trim_mat),
                    "roof" => (pal.roof, &pal.roof_mat),
                    "glass" => (pal.glass, &None),
                    "accent" => (pal.accent, &None),
                    _ => return Err(format!("ключ {key}: неизвестный цвет палитры {from}")),
                };
                let rgb = rgb.ok_or_else(|| format!("нет цвета {from}"))?;
                (rgb, model.mats.get(from).or(mat.as_ref()))
            }
            None => (
                k.color.ok_or_else(|| format!("ключ {key} без цвета"))?,
                None,
            ),
        };
        for c in &mut color {
            *c = (f32::from(*c) + (255.0 - f32::from(*c)) * k.white).round() as u8;
        }
        // постоянный материал ключа главнее палитры, но не главнее того, что вид задал сам
        let surface = match (k.pal.as_deref().and_then(|p| model.mats.get(p)), &k.surface) {
            (Some(own), _) if key != "glow" => own,
            (_, Some(fixed)) => fixed,
            _ => own.ok_or_else(|| format!("ключ {key} без материала"))?,
        };
        let [roughness, metallic] = *self
            .surfaces
            .get(surface)
            .ok_or_else(|| format!("нет материала {surface}"))?;
        Ok(Look {
            color: Vec3::from_array(color.map(|c| f32::from(c) / 255.0)),
            alpha: k.alpha.unwrap_or(1.0),
            roughness,
            metallic,
            glow: surface == "Neon",
        })
    }
}

impl Model {
    /// Сложить здание из кусков. `body` — желаемая высота корпуса без верха (`h` исходной игры).
    pub fn assemble(&self, body: f32) -> Vec<Placed<'_>> {
        let fixed = self
            .stack
            .first()
            .filter(|s| s.share.is_none())
            .map_or(0.0, |s| s.h);
        let (mut out, mut y, mut turn) = (Vec::new(), 0.0, 0.0);
        for s in &self.stack {
            let n = s
                .share
                .map_or(1.0, |share| ((body - fixed) * share / s.h).round().max(1.0))
                as usize;
            for i in 0..n {
                if i > 0 {
                    turn += self.twist.to_radians();
                }
                out.push(Placed {
                    seg: &s.seg,
                    y,
                    turn,
                });
                y += s.h;
            }
        }
        out
    }
}
