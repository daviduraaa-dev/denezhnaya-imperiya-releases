//! Вид логотипов: рисунки готовых значков и картинка игрока из файла. Всё рисуется здесь,
//! чужих материалов нет. Что такое логотип и где он хранится — [`di_core::logo`].

use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::Path;

use bevy::{
    asset::RenderAssetUsages,
    image::{ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
};
use di_core::logo::{COLORS, ICONS, Logo, SIDE};
use di_lang::{Key, Phrase, phrase};
use image::{
    DynamicImage, ImageDecoder, ImageError, ImageFormat, ImageReader, Limits, RgbaImage,
    imageops::FilterType,
};

/// Самый большой файл картинки, МБ, и её сторона, точек: дальше растёт только расход памяти.
const FILE_MB: u64 = 32;
const MAX_SIDE: u32 = 8192;
/// Памяти на распаковку: столько нужно самой большой картинке с прозрачностью.
const MEMORY: u64 = 300 << 20;

/// Картинка с диска: обрезана до квадрата по середине и уменьшена. Исходный файл больше не нужен.
pub fn from_file(path: &Path) -> Result<Logo, Phrase> {
    let unread = |e| phrase!("Файл не читается. {reason}", reason = e);
    let file = std::fs::File::open(path).map_err(unread)?;
    let mut bytes = Vec::new();
    let most = FILE_MB << 20;
    file.take(most + 1)
        .read_to_end(&mut bytes)
        .map_err(unread)?;
    if bytes.len() as u64 > most {
        return Err(phrase!("Файл больше {mb} МБ", mb = FILE_MB));
    }
    from_bytes(&bytes)
}

fn too_large() -> Phrase {
    phrase!("Картинка больше {side} точек по стороне", side = MAX_SIDE)
}

fn from_bytes(bytes: &[u8]) -> Result<Logo, Phrase> {
    let broken = |e: ImageError| match e {
        ImageError::Limits(_) => too_large(),
        _ => Key("Картинка повреждена или записана необычным способом").into(),
    };
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(Phrase::from)?;
    // вид узнаётся по содержимому, а не по имени файла
    if !matches!(reader.format(), Some(ImageFormat::Png | ImageFormat::Jpeg)) {
        return Err(Key("Нужна картинка PNG или JPEG").into());
    }
    let mut limits = Limits::no_limits();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MEMORY);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(broken)?;
    let (w, h) = decoder.dimensions();
    if w.max(h) > MAX_SIDE {
        return Err(too_large());
    }
    // свой предел `image` проверяет не весь: 16 бит на цвет заняли бы вдвое больше
    if decoder.total_bytes() > MEMORY {
        return Err(Key("Картинка повреждена или записана необычным способом").into());
    }
    // телефон пишет снимок боком и рядом — как его повернуть
    let turn = decoder.orientation().map_err(broken)?;
    let mut picture = DynamicImage::from_decoder(decoder).map_err(broken)?;
    let side = w.min(h);
    picture = picture.crop_imm((w - side) / 2, (h - side) / 2, side, side);
    picture.apply_orientation(turn);
    let pixels = shrink(picture.into_rgba8());
    Logo::own(pixels).ok_or(Key("Картинка повреждена или записана необычным способом").into())
}

/// До [`SIDE`] точек. Под прозрачной картинкой — светлый фон, под светлой прозрачной — тёмный.
fn shrink(mut picture: RgbaImage) -> Vec<u8> {
    for p in picture.pixels_mut() {
        let a = u16::from(p.0[3]);
        for c in &mut p.0[..3] {
            *c = (u16::from(*c) * a / 255) as u8;
        }
    }
    let side = SIDE as u32;
    let small = image::imageops::resize(&picture, side, side, FilterType::Triangle);
    let sum = |i: usize| small.pixels().map(|p| u64::from(p.0[i])).sum::<u64>();
    let light = (sum(0) + sum(1) + sum(2)) / 3 > sum(3) * 7 / 10;
    let back: [u16; 3] = if light { [22, 41, 66] } else { [248, 243, 228] };
    let over = |p: &image::Rgba<u8>| {
        let clear = 255 - u16::from(p.0[3]);
        std::array::from_fn::<u8, 3, _>(|i| {
            (u16::from(p.0[i]) + back[i] * clear / 255).min(255) as u8
        })
    };
    small.pixels().flat_map(over).collect()
}

// --- готовые значки ---

/// Цвета фона и рисунка.
const PAIRS: [[[u8; 3]; 2]; COLORS as usize] = [
    [[24, 48, 82], [243, 199, 123]],
    [[24, 96, 74], [240, 236, 214]],
    [[130, 38, 52], [250, 226, 190]],
    [[84, 56, 134], [232, 220, 255]],
    [[22, 112, 132], [226, 248, 246]],
    [[214, 122, 38], [48, 28, 16]],
    [[62, 66, 74], [226, 230, 236]],
    [[226, 214, 184], [70, 46, 34]],
];

/// Цвет фона: для кнопки выбора.
pub fn tint(color: u8) -> Color {
    let [r, g, b] = PAIRS[usize::from(color % COLORS)][0];
    Color::srgb_u8(r, g, b)
}

fn rect(x: f32, y: f32, l: f32, t: f32, r: f32, b: f32) -> bool {
    (l..r).contains(&x) && (t..b).contains(&y)
}

fn disc(x: f32, y: f32, cx: f32, cy: f32, r: f32) -> bool {
    (x - cx).hypot(y - cy) < r
}

/// Внутри многоугольника: луч вправо пересекает нечётное число сторон.
fn poly(x: f32, y: f32, points: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let mut last = points[points.len() - 1];
    for &(px, py) in points {
        let crosses = (py > y) != (last.1 > y);
        if crosses && x < (last.0 - px) * (y - py) / (last.1 - py) + px {
            inside = !inside;
        }
        last = (px, py);
    }
    inside
}

/// Есть ли рисунок `icon` в точке: x вправо и y вниз от −1 до 1.
fn drawn(icon: u8, x: f32, y: f32) -> bool {
    let angle = y.atan2(x);
    let far = x.hypot(y);
    match icon {
        // башни: знак самой игры
        0 => {
            rect(x, y, -0.62, 0.08, -0.26, 0.62)
                || rect(x, y, -0.18, -0.24, 0.18, 0.62)
                || rect(x, y, 0.26, -0.6, 0.62, 0.62)
        }
        // завод с трубой
        1 => {
            let roof = [
                (-0.66, 0.6),
                (-0.66, -0.02),
                (-0.26, 0.2),
                (-0.26, -0.02),
                (0.14, 0.2),
                (0.14, -0.62),
                (0.4, -0.62),
                (0.46, 0.1),
                (0.66, 0.1),
                (0.66, 0.6),
            ];
            let window = |l: f32| rect(x, y, l, 0.32, l + 0.2, 0.46);
            poly(x, y, &roof) && !window(-0.48) && !window(-0.1) && !window(0.28)
        }
        // монета
        2 => {
            (0.5..0.66).contains(&far)
                || poly(x, y, &[(0.0, -0.34), (0.3, 0.0), (0.0, 0.34), (-0.3, 0.0)])
        }
        // бриллиант с гранями
        3 => {
            let stone = [
                (-0.4, -0.5),
                (0.4, -0.5),
                (0.7, -0.14),
                (0.0, 0.64),
                (-0.7, -0.14),
            ];
            let edge = (y + 0.14).abs() < 0.035
                || (y > -0.14 && (x.abs() - (0.64 - y) * 0.32).abs() < 0.035);
            poly(x, y, &stone) && !edge
        }
        // звезда
        4 => {
            let point = |i: u8| {
                let r = if i.is_multiple_of(2) { 0.72 } else { 0.3 };
                let a = f32::from(i) * std::f32::consts::PI / 5.0;
                (r * a.sin(), 0.05 - r * a.cos())
            };
            poly(x, y, &std::array::from_fn::<_, 10, _>(|i| point(i as u8)))
        }
        // дом
        5 => {
            let roof = poly(x, y, &[(0.0, -0.64), (0.72, 0.02), (-0.72, 0.02)]);
            let walls = rect(x, y, -0.48, 0.0, 0.48, 0.6);
            (roof || walls) && !rect(x, y, -0.13, 0.2, 0.13, 0.6)
        }
        // корона
        6 => {
            let teeth = [
                (-0.6, 0.3),
                (-0.68, -0.36),
                (-0.3, -0.04),
                (0.0, -0.54),
                (0.3, -0.04),
                (0.68, -0.36),
                (0.6, 0.3),
            ];
            poly(x, y, &teeth) || rect(x, y, -0.6, 0.38, 0.6, 0.54)
        }
        // молния
        7 => {
            let bolt = [
                (0.16, -0.72),
                (-0.44, 0.12),
                (-0.06, 0.12),
                (-0.16, 0.72),
                (0.44, -0.16),
                (0.06, -0.16),
            ];
            poly(x, y, &bolt)
        }
        // шестерня
        8 => {
            let tooth = (angle * 8.0).cos() > 0.0;
            (0.22..if tooth { 0.68 } else { 0.52 }).contains(&far)
        }
        // лист
        9 => {
            // две дуги сходятся в верхнем правом и нижнем левом углах
            let (u, v) = ((x - y) * 0.707, (x + y) * 0.707);
            let leaf = disc(u, v, 0.0, 0.5, 0.86) && disc(u, v, 0.0, -0.5, 0.86);
            let vein = v.abs() < 0.035 && u < 0.44;
            let stem = v.abs() < 0.045 && (-0.92..-0.6).contains(&u);
            leaf && !vein || stem
        }
        // якорь
        10 => {
            let ring = (0.09..0.19).contains(&(x.hypot(y + 0.54)));
            let bar = rect(x, y, -0.07, -0.36, 0.07, 0.6) || rect(x, y, -0.32, -0.24, 0.32, -0.12);
            let arc = y > 0.1 && (0.5..0.64).contains(&(x.hypot(y)));
            let hook = |s: f32| poly(x * s, y, &[(0.36, 0.2), (0.57, -0.08), (0.78, 0.2)]);
            ring || bar || arc || hook(1.0) || hook(-1.0)
        }
        // грузовик
        _ => {
            let body = rect(x, y, -0.74, -0.38, 0.14, 0.3);
            let cab = poly(
                x,
                y,
                &[
                    (0.2, -0.18),
                    (0.5, -0.18),
                    (0.74, 0.06),
                    (0.74, 0.3),
                    (0.2, 0.3),
                ],
            );
            let glass = poly(
                x,
                y,
                &[(0.3, -0.08), (0.46, -0.08), (0.6, 0.06), (0.3, 0.06)],
            );
            let wheel = |cx: f32, r: f32| disc(x, y, cx, 0.34, r);
            let gap = wheel(-0.42, 0.24) || wheel(0.42, 0.24);
            (body || cab) && !glass && !gap || wheel(-0.42, 0.17) || wheel(0.42, 0.17)
        }
    }
}

/// Точек сглаживания на сторону.
const FINE: usize = 4;

fn draw(icon: u8, color: u8) -> Vec<u8> {
    let [back, front] = PAIRS[usize::from(color % COLORS)];
    let mut out = Vec::with_capacity(SIDE * SIDE * 3);
    let at = |i: usize| (i as f32 + 0.5) / (SIDE * FINE) as f32 * 2.0 - 1.0;
    for row in 0..SIDE {
        // сверху чуть светлее
        let shade = 1.12 - 0.24 * row as f32 / SIDE as f32;
        for column in 0..SIDE {
            let fine = (0..FINE * FINE).filter(|i| {
                drawn(
                    icon,
                    at(column * FINE + i % FINE),
                    at(row * FINE + i / FINE),
                )
            });
            let share = fine.count() as f32 / (FINE * FINE) as f32;
            out.extend((0..3).map(|c| {
                let back = (f32::from(back[c]) * shade).min(255.0);
                (back + (f32::from(front[c]) - back) * share).round() as u8
            }));
        }
    }
    out
}

// --- текстуры ---

/// Картинка для окна с уменьшенными копиями: логотип бывает и 24 точки шириной.
fn texture(logo: &Logo) -> Image {
    let pixels = match logo {
        Logo::Ready { icon, color } => draw(*icon, *color),
        Logo::Own(pixels) => pixels.to_vec(),
    };
    let mut level: Vec<u8> = pixels
        .as_chunks::<3>()
        .0
        .iter()
        .flat_map(|p| [p[0], p[1], p[2], 255])
        .collect();
    let (mut data, mut side, mut levels) = (level.clone(), SIDE, 1);
    while side > 16 {
        let old = |x: usize, y: usize, c: usize| u16::from(level[(y * side + x) * 4 + c]);
        let half = side / 2;
        let mut next = Vec::with_capacity(half * half * 4);
        for (y, x) in (0..half).flat_map(|y| (0..half).map(move |x| (y * 2, x * 2))) {
            next.extend((0..4).map(|c| {
                let sum = old(x, y, c) + old(x + 1, y, c) + old(x, y + 1, c) + old(x + 1, y + 1, c);
                (sum / 4) as u8
            }));
        }
        data.extend(&next);
        (level, side, levels) = (next, half, levels + 1);
    }
    let size = Extent3d {
        width: SIDE as u32,
        height: SIDE as u32,
        depth_or_array_layers: 1,
    };
    let mut image = Image::new_uninit(
        size,
        TextureDimension::D2,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = levels;
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        mipmap_filter: ImageFilterMode::Linear,
        ..ImageSamplerDescriptor::linear()
    });
    image
}

/// Уже нарисованные логотипы.
#[derive(Resource, Default)]
pub struct LogoImages(HashMap<Logo, Handle<Image>>);

/// Столько держать наготове: все значки одного цвета и логотипы игроков.
const KEEP: usize = 128;

impl LogoImages {
    pub fn get(&mut self, images: &mut Assets<Image>, logo: &Logo) -> Handle<Image> {
        if let Some(image) = self.0.get(logo) {
            return image.clone();
        }
        if self.0.len() >= KEEP {
            // те, что сейчас на экране, держит сам экран
            self.0.clear();
        }
        let image = images.add(texture(logo));
        self.0.insert(logo.clone(), image.clone());
        image
    }
}

/// Квадрат с логотипом.
pub fn picture(image: Handle<Image>, side: f32) -> impl Bundle {
    (
        ImageNode::new(image),
        Node {
            width: px(side),
            height: px(side),
            flex_shrink: 0.,
            border_radius: BorderRadius::all(px(side * 0.17)),
            ..default()
        },
        Pickable::IGNORE,
    )
}

/// Все готовые значки одного цвета.
pub fn icons(color: u8) -> impl Iterator<Item = Logo> {
    (0..ICONS).map(move |icon| Logo::Ready { icon, color })
}

#[cfg(test)]
mod tests {
    use super::*;
    use di_core::logo::PIXELS;
    use image::{ExtendedColorType, ImageEncoder, codecs, metadata::Orientation};

    fn png(w: u32, h: u32, at: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        let picture = RgbaImage::from_fn(w, h, |x, y| image::Rgba(at(x, y)));
        let mut out = Vec::new();
        let coder = codecs::png::PngEncoder::new(&mut out);
        coder
            .write_image(&picture, w, h, ExtendedColorType::Rgba8)
            .unwrap();
        out
    }

    fn point(logo: &Logo, x: usize, y: usize) -> [u8; 3] {
        let Logo::Own(pixels) = logo else {
            panic!("готовый значок")
        };
        let i = (y * SIDE + x) * 3;
        [pixels[i], pixels[i + 1], pixels[i + 2]]
    }

    #[test]
    fn a_picture_is_cropped_to_the_middle_and_shrunk() {
        // середина красная, края синие: от них не остаётся ничего
        let red = |x| (150..450).contains(&x);
        let wide = png(600, 300, |x, _| {
            if red(x) {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 255]
            }
        });
        let logo = from_bytes(&wide).unwrap();
        for (x, y) in [(0, 0), (SIDE - 1, SIDE - 1), (64, 64)] {
            assert_eq!(point(&logo, x, y), [255, 0, 0]);
        }
        // крошечная картинка увеличивается
        from_bytes(&png(1, 1, |_, _| [9, 9, 9, 255])).unwrap();
        // под прозрачным — светлый фон, а под светлым рисунком — тёмный
        let mark = |c: u8| {
            png(
                64,
                64,
                move |x, _| if x < 32 { [c, c, c, 255] } else { [c, c, c, 0] },
            )
        };
        assert_eq!(
            point(&from_bytes(&mark(0)).unwrap(), 120, 5),
            [248, 243, 228]
        );
        assert_eq!(
            point(&from_bytes(&mark(255)).unwrap(), 120, 5),
            [22, 41, 66]
        );
    }

    #[test]
    fn jpeg_is_read_and_turned_like_the_phone_says() {
        let mut out = Vec::new();
        let picture = image::RgbImage::from_fn(200, 200, |_, y| {
            image::Rgb(if y < 100 { [250, 0, 0] } else { [0, 0, 250] })
        });
        let mut coder = codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 95);
        // минимальный EXIF: повернуть на 90° по часовой стрелке
        let mut exif = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0".to_vec();
        exif.extend([Orientation::Rotate90.to_exif(), 0, 0, 0, 0, 0, 0, 0]);
        coder.set_exif_metadata(exif).unwrap();
        coder.encode_image(&picture).unwrap();
        let logo = from_bytes(&out).unwrap();
        // верх снимка оказался справа
        let ([r, _, b], [l, _, d]) = (point(&logo, 120, 64), point(&logo, 8, 64));
        assert!(r > 200 && b < 60 && l < 60 && d > 200, "{r} {b} {l} {d}");
    }

    /// Ни один файл не роняет игру: каждый получает понятный отказ.
    #[test]
    fn bad_pictures_get_a_clear_answer() {
        let good = png(300, 300, |x, y| [x as u8, y as u8, (x * y) as u8, 255]);
        let expect = |bytes: &[u8], words: &str| {
            let reason = from_bytes(bytes).unwrap_err().ru();
            assert!(reason.contains(words), "{reason} / {words}");
        };
        for other in [
            &b""[..],
            b"GIF89a\x01\0\x01\0",
            b"MZ\x90",
            b"RIFF\0\0\0\0WEBP",
            b"<svg/>",
        ] {
            expect(other, "PNG или JPEG");
        }
        // обрыв в любом месте
        for n in [8, 20, 40, good.len() / 2, good.len() - 20] {
            assert!(from_bytes(&good[..n]).is_err(), "{n}");
        }
        let mut spoiled = good.clone();
        for b in &mut spoiled[60..200] {
            *b ^= 0x5a;
        }
        expect(&spoiled, "повреждена");
        expect(b"\xff\xd8\xff\xe0 no picture", "повреждена");
        // заголовок обещает миллиарды точек: память под них не выделяется
        let mut bomb = good.clone();
        bomb[16..24].copy_from_slice(&[0x7f, 0xff, 0xff, 0xff, 0x7f, 0xff, 0xff, 0xff]);
        let crc = crc(&bomb[12..29]);
        bomb[29..33].copy_from_slice(&crc.to_be_bytes());
        expect(&bomb, "8192");

        let dir = std::env::temp_dir().join(format!("di-pictures-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let huge = dir.join("huge.png");
        let file = std::fs::File::create(&huge).unwrap();
        file.set_len((FILE_MB << 20) + 1).unwrap();
        assert!(from_file(&huge).unwrap_err().ru().contains("32 МБ"));
        assert!(from_file(&dir.join("нет.png")).is_err());
        assert!(from_file(&dir).is_err());
        std::fs::write(dir.join("имя врёт.jpg"), &good).unwrap();
        assert!(from_file(&dir.join("имя врёт.jpg")).is_ok());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// CRC-32 куска PNG.
    fn crc(bytes: &[u8]) -> u32 {
        let mut crc = flate2::Crc::new();
        crc.update(bytes);
        crc.sum()
    }

    #[test]
    fn every_ready_logo_is_drawn_and_differs() {
        let mut seen = std::collections::HashSet::new();
        for color in 0..COLORS {
            for logo in icons(color) {
                let Logo::Ready { icon, .. } = logo else {
                    unreachable!()
                };
                let pixels = draw(icon, color);
                assert_eq!(pixels.len(), PIXELS);
                assert!(seen.insert(pixels));
            }
        }
        // рисунок не выходит за край и не пуст
        for icon in 0..ICONS {
            let filled = (0..64 * 64)
                .map(|i| ((i % 64) as f32 / 31.5 - 1.0, (i / 64) as f32 / 31.5 - 1.0))
                .filter(|&(x, y)| drawn(icon, x, y));
            let points: Vec<_> = filled.collect();
            assert!(
                (300..2600).contains(&points.len()),
                "{icon}: {}",
                points.len()
            );
            assert!(
                points.iter().all(|(x, y)| x.abs().max(y.abs()) < 0.85),
                "{icon}"
            );
        }
        let image = texture(&Logo::default());
        let sizes = [128, 64, 32, 16].map(|s: usize| s * s * 4);
        assert_eq!(image.data.unwrap().len(), sizes.iter().sum::<usize>());
    }
}
