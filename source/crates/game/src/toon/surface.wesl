// Множители цвета сняты со снимков исходной игры: текстуры Roblox темнее и теплее заданного цвета.
// Материал мира: цвет вершины — sRGB и прозрачность, uv.x — номер поверхности (порядок Surface в surface.rs).
// Узоры считаются по месту в мире, а вдали плавно гаснут до среднего тона, чтобы не рябило.
import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    mesh_view_bindings::globals,
};

@if(PREPASS_PIPELINE)
import bevy_pbr::{
    prepass::io::{VertexOutput, FragmentOutput},
    deferred::functions::deferred_output,
};
@else
import bevy_pbr::render::{
    forward_io::{VertexOutput, FragmentOutput},
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
};

@if(VISIBILITY_RANGE_DITHER)
import bevy_pbr::render::pbr_functions::visibility_range_dither;

// То, что отдаёт motion.wesl; менять вместе.
@if(!PREPASS_PIPELINE)
struct CityVertex {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec4<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(5) color: vec4<f32>,
    @if(VERTEX_OUTPUT_INSTANCE_INDEX)
    @location(6) @interpolate(flat) instance_index: u32,
    @if(VISIBILITY_RANGE_DITHER)
    @location(7) @interpolate(flat) visibility_range_dither: i32,
    @location(8) rest: vec3<f32>,
    @location(9) glow: vec4<f32>,
}

@group(3) @binding(100) var<uniform> surfaces: array<vec4<f32>, 32>;

@group(3) @binding(101) var<uniform> simple: u32;

const CONCRETE = 1;
const BRICK = 2;
const PLASTER = 3;
const PLANKS = 4;
const WOOD = 5;
const METAL = 6;
const GLASS = 7;
const WATER = 8;
const SLATE = 9;
const SHINGLES = 10;
const TILES = 11;
const LIMESTONE = 12;
const MARBLE = 13;
const GRANITE = 14;
const CORRODED = 15;
const DIAMOND = 16;
const FOIL = 17;
const NEON = 18;
const GRASS = 19;
const GROUND = 20;
const SAND = 21;
const ASPHALT = 24;
const PAVEMENT = 25;
const LEAFY = 26;
const ROCK = 27;
const SNOW = 28;
const SEA = 29;
const SKY = 30;
const SCREEN = 31;

@group(3) @binding(104) var screens: texture_2d<f32>;
@group(3) @binding(105) var screens_sampler: sampler;

// Раскладка картинки — в city/screens.rs; менять вместе.
const SCREEN_SIZE = vec2(2048.0, 1024.0);
const NEON_SIZE = vec2(1024.0, 351.0);
const BOARD_AT = vec2(1024.0, 0.0);
const BOARD_SIZE = vec2(1024.0, 455.0);
const TICKER_TOP = 512.0;
const TICKER_ROW = 48.0;
const TICKER_ROWS = 10.0;

// spot — место на надписи слева направо и сверху вниз, id — какая она; pixel — стадов в пикселе.
fn screen(spot: vec2<f32>, id: i32, pixel: f32) -> vec3<f32> {
    var at: vec2<f32>;
    var tall = 1.0;
    if id == 0 {
        at = spot * NEON_SIZE;
        tall = NEON_SIZE.y / 4.48;
    } else if id == 1 {
        at = BOARD_AT + spot * BOARD_SIZE;
        tall = BOARD_SIZE.y / 6.4;
    } else {
        // четыре грани пояса: строка бежит справа налево, на каждой грани своё место
        tall = TICKER_ROW / 2.2;
        let along = fract((globals.time * 4.5 + spot.x * 31.0 + f32(id) * 31.0) * tall / (SCREEN_SIZE.x * TICKER_ROWS));
        let row = along * TICKER_ROWS;
        // полточки от краёв ряда: соседний ряд не подмешивается
        at = vec2(fract(row) * SCREEN_SIZE.x, TICKER_TOP + floor(row) * TICKER_ROW + clamp(spot.y * TICKER_ROW, 0.5, TICKER_ROW - 0.5));
    }
    // издалека буквы мельче пикселя: несколько проб вместо одной, чтобы не рябило
    let blur = clamp(pixel * tall * 0.5, 0.0, 12.0);
    var sum = vec3(0.0);
    for (var i = 0; i < 4; i++) {
        let shift = vec2(f32(i & 1) - 0.5, f32(i >> 1u) - 0.5) * vec2(blur, min(blur, 6.0));
        sum += textureSampleLevel(screens, screens_sampler, (at + shift) / SCREEN_SIZE, 0.0).rgb;
    }
    return sum * 0.25;
}

fn hash2(p: vec2<f32>) -> f32 {
    let q = vec2<u32>(vec2<i32>(p));
    var h = (q.x * 1597334677u) ^ (q.y * 3812015801u);
    h = (h ^ (h >> 16u)) * 2246822519u;
    h = h ^ (h >> 13u);
    return f32(h & 0xffffffu) / 16777215.0;
}

fn noise2(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = p - i;
    let u = f * f * (3.0 - 2.0 * f);
    return mix(
        mix(hash2(i), hash2(i + vec2(1.0, 0.0)), u.x),
        mix(hash2(i + vec2(0.0, 1.0)), hash2(i + vec2(1.0, 1.0)), u.x),
        u.y,
    );
}

// Среднее 0: 0.5 вычтено.
fn cloudy(p: vec2<f32>) -> f32 {
    return noise2(p) * 0.6 + noise2(p * 2.7 + 17.0) * 0.4 - 0.5;
}

// Шов шириной w у границ клеток размера 1; footprint — сколько клеток в пикселе.
fn seam(x: f32, w: f32, footprint: f32) -> f32 {
    let d = abs(fract(x) - 0.5);
    return smoothstep(0.5 - w - footprint, 0.5 - w + footprint, d);
}

// Ряды со сдвигом через один: кирпич, черепица. Возвращает (шов, случайный оттенок).
fn courses(p: vec2<f32>, size: vec2<f32>, w: f32, pixel: f32) -> vec2<f32> {
    let row = floor(p.y / size.y);
    let x = p.x / size.x + 0.5 * fract(row * 0.5) * 2.0;
    let v = seam(x, w / size.x, pixel / size.x);
    let h = seam(p.y / size.y, w / size.y, pixel / size.y);
    return vec2(max(v, h), hash2(vec2(floor(x), row)) - 0.5);
}

fn sky_color(dir: vec3<f32>) -> vec3<f32> {
    let up = max(dir.y, 0.0);
    let horizon = vec3(0.46, 0.76, 0.88);
    let zenith = vec3(0.06, 0.40, 0.80);
    return mix(horizon, zenith, pow(up, 0.55));
}

fn sky(dir: vec3<f32>) -> vec3<f32> {
    var color = sky_color(dir);
    if simple == 0u && dir.y > 0.02 {
        let p = dir.xz / (dir.y + 0.12) * 1.6 + globals.time * 0.003;
        var n = noise2(p) * 0.5 + noise2(p * 2.1 + 5.0) * 0.28;
        n += noise2(p * 4.3 + 9.0) * 0.14 + noise2(p * 9.1 + 3.0) * 0.08;
        let cover = smoothstep(0.52, 0.80, n) * smoothstep(0.02, 0.22, dir.y);
        color = mix(color, vec3(0.97, 0.98, 1.0), cover * 0.75);
    }
    return color;
}

@if(PREPASS_PIPELINE)
@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    return shade(in, is_front, in.world_position.xyz, vec4(0.0));
}

@if(!PREPASS_PIPELINE)
@fragment
fn fragment(vertex: CityVertex, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var in: VertexOutput;
    in.position = vertex.position;
    in.world_position = vertex.world_position;
    in.world_normal = vertex.world_normal;
@if(VERTEX_UVS_A)
    in.uv = vertex.uv;
@if(VERTEX_COLORS)
    in.color = vertex.color;
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    in.instance_index = vertex.instance_index;
@if(VISIBILITY_RANGE_DITHER)
    in.visibility_range_dither = vertex.visibility_range_dither;
    return shade(in, is_front, vertex.rest, vertex.glow);
}

// at — место вершины без движения: узоры не ползут по модели.
fn shade(in: VertexOutput, is_front: bool, at: vec3<f32>, glow: vec4<f32>) -> FragmentOutput {
@if(VISIBILITY_RANGE_DITHER)
    visibility_range_dither(in.position, in.visibility_range_dither);

    var pbr = pbr_input_from_standard_material(in, is_front);
    var base = vec4(0.5, 0.5, 0.5, 1.0);
@if(VERTEX_COLORS)
    base = in.color;
    var kind = 0;
@if(VERTEX_UVS_A)
    kind = i32(in.uv.x + 0.5);

    var color = pow(base.rgb, vec3(2.2));
    let view = normalize(pbr.V);
    var normal = normalize(pbr.N);
    var roughness = surfaces[kind].x;
    var metallic = surfaces[kind].y;
    var emissive = vec3(0.0);

    // плоскость узора: стена или горизонталь
    let a = abs(normal);
    var p = at.xz;
    if a.y < 0.8 {
        p = select(vec2(at.x, at.y), vec2(at.z, at.y), a.x > a.z);
    }
    let pixel = max(length(fwidth(p)), 1e-4);
    // доля подробностей: 1 рядом, 0 когда узор мельче пикселя
    let fine = 1.0 - smoothstep(0.25, 1.2, pixel);
    let broad = 1.0 - smoothstep(3.0, 14.0, pixel);

    // На слабых видеокартах сохраняем средние тона материалов без расчёта
    // процедурных узоров, волн и отражений на каждом пикселе.
    var pattern = kind;
    if simple != 0u {
        pattern = 0;
        switch kind {
            case BRICK: { color *= 0.75; }
            case GRANITE, SLATE, ROCK: { color *= select(0.7, 0.36, kind == GRANITE); }
            case GRASS, LEAFY: { color *= vec3(0.74, 0.60, 0.76); }
            case ASPHALT: { color *= 0.85; }
            case PAVEMENT: { color *= 0.42; }
            case GLASS: { color *= vec3(0.85, 1.18, 1.32); }
            default: {}
        }
    }
    switch pattern {
        case BRICK: {
            let c = courses(p, vec2(1.25, 0.45), 0.035, pixel);
            color *= 0.75 * (1.0 + c.y * 0.35 * fine);
            color = mix(color, vec3(0.40, 0.37, 0.33), c.x * 0.55 * fine);
        }
        case CONCRETE, PLASTER, LIMESTONE: {
            color *= 1.0 + cloudy(p * 0.35) * 0.16 * broad + cloudy(p * 3.0) * 0.10 * fine;
        }
        case MARBLE: {
            let vein = abs(cloudy(p * 0.5 + cloudy(p * 0.3) * 3.0));
            color *= 1.0 - smoothstep(0.06, 0.0, vein) * 0.22 * fine;
        }
        case GRANITE, SLATE, ROCK: {
            color *= select(0.7, 0.36, kind == GRANITE);
            color *= 1.0 + cloudy(p * 0.12) * 0.35 + cloudy(p * 0.9) * 0.40 * broad + cloudy(p * 4.0) * 0.25 * fine;
        }
        case PLANKS: {
            let board = floor(p.y / 1.6);
            let s = seam(p.y / 1.6, 0.04, pixel / 1.6);
            color *= 1.0 + (hash2(vec2(board, 3.0)) - 0.5) * 0.28 * broad;
            color *= 1.0 + cloudy(vec2(p.x * 0.4, p.y * 5.0)) * 0.25 * fine;
            color *= 1.0 - s * 0.45 * fine;
        }
        case WOOD: {
            color *= 1.0 + cloudy(vec2(p.x * 3.0, p.y * 0.5)) * 0.35 * fine;
        }
        case SHINGLES, TILES: {
            // по скату: вдоль наклона и поперёк
            let c = courses(select(vec2(at.z, at.y * 1.4 + at.x), vec2(at.x, at.y * 1.4 + at.z), a.z > a.x),
                vec2(1.6, 1.2), 0.06, pixel);
            color *= 1.0 + c.y * 0.30 * fine;
            color *= 1.0 - c.x * 0.40 * fine;
        }
        case CORRODED: {
            let rust = smoothstep(-0.05, 0.25, cloudy(p * 0.25) + cloudy(p * 1.1) * 0.5);
            color *= mix(vec3(0.95, 0.54, 0.36), vec3(0.66, 0.30, 0.18), rust);
        }
        case DIAMOND: {
            let q = p * 1.2;
            let d = abs(fract(q.x + q.y) - 0.5) + abs(fract(q.x - q.y) - 0.5);
            color *= 1.0 + (smoothstep(0.35, 0.2, d) - 0.2) * 0.25 * fine;
        }
        case GRASS, LEAFY: {
            color *= vec3(0.74, 0.60, 0.76);
            let blades = cloudy(at.xz * 2.3 + at.y) * 0.45 * fine;
            color *= 1.0 + cloudy(at.xz * 0.02) * 0.30 + cloudy(at.xz * 0.16 + at.y * 0.3) * 0.35 * broad + blades;
        }
        case GROUND: {
            color *= 1.0 + cloudy(at.xz * 0.03) * 0.25 + cloudy(at.xz * 0.4) * 0.30 * broad + cloudy(at.xz * 2.5) * 0.30 * fine;
        }
        case SAND: {
            color *= 1.0 + cloudy(at.xz * 0.05) * 0.12 + cloudy(at.xz * vec2(0.5, 1.4)) * 0.12 * broad + cloudy(at.xz * 4.0) * 0.12 * fine;
        }
        case SNOW: {
            color *= 1.0 + cloudy(at.xz * 0.05) * 0.06;
        }
        case ASPHALT: {
            color *= 0.85;
            color *= 1.0 + cloudy(at.xz * 0.06) * 0.18 + cloudy(at.xz * 5.0) * 0.35 * fine;
        }
        case PAVEMENT: {
            let c = courses(at.xz, vec2(1.7, 0.85), 0.04, pixel);
            color *= 0.42;
            color *= 1.0 + cloudy(at.xz * 0.1) * 0.12 * broad + c.y * 0.22 * fine;
            color *= 1.0 - c.x * 0.40 * fine;
        }
        case GLASS: {
            color *= vec3(0.85, 1.18, 1.32);
        }
        case WATER, SEA: {
            let t = globals.time;
            let calm = 1.0 - smoothstep(0.6, 8.0, pixel);
            let q = at.xz * 0.11;
            let dx = cloudy(q + vec2(t * 0.22, t * 0.05)) + cloudy(q * 2.3 - vec2(t * 0.3, 0.0)) + cloudy(q * 9.0 + t * 0.9) * fine;
            let dz = cloudy(q + vec2(31.0, t * 0.2)) + cloudy(q * 2.3 + vec2(7.0, t * 0.27)) + cloudy(q * 9.0 + vec2(50.0, t * 1.1)) * fine;
            normal = normalize(normal + vec3(dx, 0.0, dz) * 0.22 * calm);
        }
        default: {}
    }

    if kind == SKY {
        emissive = sky(normalize(-view));
        color = vec3(0.0);
    } else if kind == NEON {
        emissive = color;
        color = vec3(0.0);
    } else if kind == SCREEN {
        emissive = screen(base.rg, i32(base.b * 255.0 + 0.5), pixel);
        color = vec3(0.0);
    }

    // огни и окна, которые зажигает движение
    color = mix(color, vec3(0.0), glow.a);
    emissive = mix(emissive, glow.rgb, glow.a);

    // отражение неба: карты окружения нет, а стёкла, металл и вода без неё слепые
    if simple == 0u && (kind == GLASS || kind == WATER || kind == SEA || metallic > 0.0) {
        let mirror = reflect(-view, normal);
        let facing = max(dot(view, normal), 0.0);
        let fresnel = pow(1.0 - facing, 5.0);
        let f0 = select(select(0.10, 0.06, kind == SEA), 0.25, metallic > 0.0);
        let amount = (f0 + (1.0 - f0) * fresnel) * (1.0 - roughness * 0.6);
        let tint = select(vec3(1.0), color * 1.6, metallic > 0.0);
        emissive += sky_color(vec3(mirror.x, abs(mirror.y), mirror.z)) * tint * amount * 0.4;
        color *= 1.0 - amount * 0.6;
    }

    pbr.N = normal;
    pbr.world_normal = normal;
    pbr.material.base_color = vec4(color, base.a);
    pbr.material.perceptual_roughness = roughness;
    pbr.material.metallic = metallic * 0.35;

@if(PREPASS_PIPELINE)
    return deferred_output(in, pbr);
@if(!PREPASS_PIPELINE)
    var out: FragmentOutput;
@if(!PREPASS_PIPELINE)
    out.color = vec4(emissive, base.a);
@if(!PREPASS_PIPELINE)
    if kind != SKY {
        let lit = apply_pbr_lighting(pbr);
        out.color = main_pass_post_lighting_processing(pbr, vec4(lit.rgb + emissive, lit.a));
    }
@if(!PREPASS_PIPELINE)
    return out;
}
