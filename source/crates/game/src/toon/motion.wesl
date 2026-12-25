// Мультяшные движения моделей. Вершинный шейдер материала города: один и тот же для картинки и для теней,
// поэтому тень и контур двигаются вместе с моделью.
//
// uv.x вершины — номер поверхности + 32 × номер сустава, uv.y — номер актёра (0 — неподвижное).
// Актёр — одна модель на карте, сустав — её подвижная часть. Их числа собирают `motion.rs` и `rig.rs`.
// Порядок: сустав → его родители → тело целиком → здание, на крыше которого стоит украшение → событие.
import bevy_pbr::render::{
    mesh_functions,
    view_transformations::position_world_to_clip,
};

@if(PREPASS_PIPELINE)
import bevy_pbr::prepass::io::{Vertex, VertexOutput, decompress_vertex};
@else
import bevy_pbr::render::forward_io::{Vertex, decompress_vertex};

// Первые 16 строк — часы и камера, дальше по 5 строк на актёра.
@group(3) @binding(102) var<storage, read> actors: array<vec4<f32>>;
// По 4 строки на сустав.
@group(3) @binding(103) var<storage, read> joints: array<vec4<f32>>;

const TAU = 6.2831853;
const LIVE = 16u;
const ACTOR = 5u;
const JOINT = 4u;
// Звеньев в цепочке «часть → на чём она держится»; то же число проверяет тест в `rig_tests.rs`.
const DEPTH = 5;

const NO_BODY = 1u;
const TOP = 2u;
const WORK = 4u;
const MID = 8u;

const BODY_HOUSE = 1;
const BODY_SHOP = 2;
const BODY_TOWER = 3;
const BODY_WORKS = 4;
const BODY_TOY = 5;
const BODY_JELLY = 6;
const BODY_CAR = 7;
const BODY_PROP = 8;
const BODY_DECO = 9;

const SPIN = 1;
const SWING = 2;
const BEND = 3;
const FLAG = 4;
const PUFF = 5;
const BLINK = 6;
const BOB = 7;
const JIGGLE = 8;
const FLAME = 9;
const LID = 10;
const PUPIL = 11;
const LASH = 12;
const TRAVEL = 13;
const CRITTER = 14;
const COIN = 15;
const DOOR = 16;
const WHEEL = 17;
const FIELD = 18;
const CAR = 19;

const EVENT_HIDDEN = 1;
const EVENT_APPEAR = 2;
const EVENT_GROW = 3;
const EVENT_HOVER = 4;
const EVENT_CLICK = 5;
const EVENT_GREET = 6;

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
    // место без движения: по нему считаются узоры, чтобы кирпич не плыл по стене
    @location(8) rest: vec3<f32>,
    // свечение поверх поверхности и его доля
    @location(9) glow: vec4<f32>,
}

struct Actor {
    at: vec3<f32>,
    yaw: f32,
    scale: f32,
    phase: f32,
    height: f32,
    base: f32,
    body: i32,
    joints: u32,
    carrier: u32,
    top: vec2<f32>,
    mid: vec2<f32>,
    event: i32,
    start: f32,
}

struct Point {
    p: vec3<f32>,
    n: vec3<f32>,
    glow: vec4<f32>,
    // 1 — место вершины вдали не возвращается к исходному: дым и веки
    keep: bool,
}

fn actor(index: u32) -> Actor {
    let i = LIVE + index * ACTOR;
    let a = actors[i];
    let b = actors[i + 1u];
    let c = actors[i + 2u];
    let d = actors[i + 3u];
    let e = actors[i + 4u];
    return Actor(a.xyz, a.w, b.x, b.y, b.z, b.w, i32(c.x), u32(c.y), u32(c.z), d.xy, d.zw, i32(e.x), e.y);
}

fn hash(x: f32) -> f32 {
    return fract(sin(x * 12.9898 + 4.137) * 43758.547);
}

fn turn(p: vec3<f32>, a: f32) -> vec3<f32> {
    let s = sin(a);
    let c = cos(a);
    return vec3(p.x * c + p.z * s, p.y, p.z * c - p.x * s);
}

fn around(p: vec3<f32>, axis: vec3<f32>, a: f32) -> vec3<f32> {
    let s = sin(a);
    let c = cos(a);
    return p * c + cross(axis, p) * s + axis * dot(axis, p) * (1.0 - c);
}

// Приседание перед рывком, рывок и затухающее дрожание: −1 — сжато, +1 — вытянуто.
fn boing(t: f32) -> f32 {
    if t <= 0.0 || t > 2.0 {
        return 0.0;
    }
    if t < 0.22 {
        return -sin(t / 0.22 * TAU * 0.25);
    }
    let q = t - 0.22;
    return -cos(q * 12.0) * exp(-2.8 * q) * (1.0 - smoothstep(1.3, 1.78, q));
}

// 0 → 1 с перелётом.
fn over(u: f32) -> f32 {
    let q = clamp(u, 0.0, 1.0) - 1.0;
    return 1.0 + 2.6 * q * q * q + 1.6 * q * q;
}

fn ease(u: f32) -> f32 {
    return smoothstep(0.0, 1.0, u);
}

// Плавный отрезок: 0 до from, 1 между, 0 после to; края длиной edge.
fn span(t: f32, begin: f32, to: f32, edge: f32) -> f32 {
    return smoothstep(begin, begin + edge, t) * (1.0 - smoothstep(to - edge, to, t));
}

// Номер промежутка длиной period и время от его начала.
fn slot(t: f32, period: f32, phase: f32) -> vec2<f32> {
    let u = t / period + phase;
    return vec2(floor(u) % (1024.0 / period), fract(u) * period);
}

struct Pose {
    // растяжение по сторонам и вверх
    wide: f32,
    tall: f32,
    lift: f32,
    // сдвиг и наклон на этой высоте
    lean: vec2<f32>,
    slope: vec2<f32>,
    yaw: f32,
    // наклон вперёд вокруг основания
    pitch: f32,
}

fn stretch(pose: ptr<function, Pose>, amount: f32) {
    (*pose).tall += amount;
    (*pose).wide -= amount * 0.5;
}

// Изгиб: сдвиг to у верха высоты h, у земли — ноль.
fn lean(pose: ptr<function, Pose>, to: vec2<f32>, y: f32, h: f32) {
    let q = max(y, 0.0) / h;
    (*pose).lean += to * q * q;
    (*pose).slope += to * 2.0 * q / h;
}

// Прыжок: присел, подлетел, приземлился. t — от начала; высота — в долях роста.
fn hop(pose: ptr<function, Pose>, t: f32, high: f32) {
    if t <= 0.0 || t > 2.4 {
        return;
    }
    let u = (t - 0.35) / 0.6;
    if t < 0.35 {
        stretch(pose, -0.13 * ease(t / 0.35));
    } else if u < 1.0 {
        (*pose).lift += high * 4.0 * u * (1.0 - u);
        stretch(pose, mix(-0.13, 0.10, min(u * 6.0, 1.0)) * (1.0 - u * 0.9));
    } else {
        let q = t - 0.95;
        stretch(pose, -0.14 * sin(q * 13.0 + 0.4) * exp(-3.4 * q));
    }
}

fn body(a: Actor, y: f32) -> Pose {
    var pose = Pose(1.0, 1.0, 0.0, vec2(0.0), vec2(0.0), 0.0, 0.0);
    let life = actors[0].x;
    let ph = a.phase;
    let h = max(a.height, 1.0);
    let q = clamp(y / h, 0.0, 1.5);
    let breath = sin(TAU * (life * 0.349609375 + ph));
    let sway = vec2(sin(TAU * (life * 0.126953125 + ph)), cos(TAU * (life * 0.095703125 + ph * 3.0)));
    switch a.body {
        case BODY_HOUSE: {
            stretch(&pose, 0.011 * breath);
            let s = slot(life, 16.0, ph);
            let r = hash(s.x + ph * 97.0);
            let t = s.y - 2.0;
            if r < 0.45 {
                // потянулся
                stretch(&pose, 0.045 * boing(t));
            } else if r < 0.75 {
                // потоптался: вправо-влево
                let w = span(t, 0.0, 2.6, 0.5);
                lean(&pose, vec2(h * 0.05 * w * sin(t * 7.0), 0.0), y, h);
                stretch(&pose, 0.022 * w * cos(t * 14.0));
            } else if r < 0.88 {
                // оглянулся
                pose.yaw += 0.07 * q * (over(t / 0.5) * step(0.0, t) - 2.0 * over((t - 1.2) / 0.6) * step(1.2, t)
                    + over((t - 2.4) / 0.5) * step(2.4, t));
            }
        }
        case BODY_SHOP: {
            // пританцовывает под музыку: такт — секунда
            let dance = span(slot(life, 16.0, ph).y, 1.0, 11.0, 1.5);
            let beat = life + ph * 4.0;
            let bounce = abs(sin(TAU * beat * 0.5));
            stretch(&pose, 0.012 * breath * (1.0 - dance) + (0.045 * bounce - 0.022) * dance);
            lean(&pose, vec2(h * 0.055 * sin(TAU * beat * 0.5), 0.0) * dance, y, h);
            pose.yaw += 0.03 * q * dance * sin(TAU * beat * 0.25);
        }
        case BODY_TOWER: {
            lean(&pose, sway * h * 0.007, y, h);
            stretch(&pose, 0.004 * breath);
            let s = slot(life, 32.0, ph);
            let r = hash(s.x + ph * 53.0);
            let t = s.y - 3.0;
            if r < 0.3 {
                stretch(&pose, 0.028 * boing(t));
            } else if r < 0.55 {
                // волна снизу вверх
                let w = span(t, 0.0, 4.0, 1.0);
                let k = 5.0 * q - t * 4.5;
                pose.lean.x += h * 0.012 * w * q * sin(k);
                pose.slope.x += 0.06 * w * q * cos(k);
            } else if r < 0.75 {
                pose.yaw += 0.09 * q * boing(t * 0.8);
            }
        }
        case BODY_WORKS: {
            // пыхтит в такт работе
            let beat = TAU * (actors[0].y * 0.75 + ph);
            let level = actors[0].z;
            stretch(&pose, (0.010 * sin(beat) + 0.005 * sin(beat * 2.0 + 1.0)) * level);
            let s = slot(life, 16.0, ph);
            if hash(s.x + ph * 71.0) < 0.5 {
                // натужился и чихнул трубой
                stretch(&pose, 0.03 * boing(s.y - 4.0) * level);
            }
        }
        case BODY_TOY: {
            toy(&pose, a, y, h, q);
        }
        case BODY_JELLY: {
            jelly(&pose, a, y, h, q, breath, sway);
        }
        case BODY_CAR: {
            let s = slot(life, 8.0, ph);
            let r = hash(s.x + ph * 31.0);
            stretch(&pose, 0.012 * sin(TAU * life * 7.0) * step(0.5, r) + 0.012 * breath);
            if r < 0.22 {
                hop(&pose, s.y - 1.0, h * 0.35);
                pose.pitch += 0.12 * sin((s.y - 1.35) * 5.2) * span(s.y, 1.35, 2.0, 0.1);
            } else if r < 0.4 {
                // подмигнул подвеской
                pose.pitch += 0.05 * boing(s.y - 1.5);
                stretch(&pose, 0.05 * boing(s.y - 1.5));
            }
        }
        case BODY_PROP: {
            stretch(&pose, 0.015 * breath);
            let s = slot(life, 16.0, ph);
            if hash(s.x + ph * 41.0) < 0.35 {
                stretch(&pose, 0.10 * boing(s.y - 2.0));
            }
        }
        case BODY_DECO: {
            stretch(&pose, 0.028 * sin(TAU * (life * 0.5 + ph)));
            lean(&pose, sway * h * 0.03, y, h);
            let s = slot(life, 8.0, ph);
            let r = hash(s.x + ph * 61.0);
            if r < 0.35 {
                hop(&pose, s.y - 1.0, h * 0.14);
            } else if r < 0.6 {
                stretch(&pose, 0.12 * boing(s.y - 1.0));
            } else if r < 0.8 {
                let w = span(s.y, 1.0, 4.0, 0.6);
                lean(&pose, vec2(h * 0.10 * w * sin(s.y * 6.0), 0.0), y, h);
            }
        }
        default: {}
    }
    return pose;
}

// Живая игрушка: дышит, покачивается и раз в 8 секунд может что-нибудь выкинуть.
fn toy(pose: ptr<function, Pose>, a: Actor, y: f32, h: f32, q: f32) {
    let life = actors[0].x;
    let ph = a.phase;
    let w = TAU * (life * 0.3515625 + ph);
    stretch(pose, 0.030 * sin(w));
    lean(pose, vec2(sin(TAU * (life * 0.126953125 + ph)) * 0.045, sin(TAU * (life * 0.095703125 + ph)) * 0.03) * h, y, h);
    // верх отстаёт от низа
    (*pose).yaw += 0.03 * q * sin(w * 0.5 - q * 1.5);
    let s = slot(life, 8.0, ph);
    let r = hash(s.x + ph * 89.0);
    let t = s.y - 0.6;
    if r < 0.18 {
        hop(pose, t, h * 0.20);
        hop(pose, t - 1.5, h * 0.12);
    } else if r < 0.34 {
        // прыжок с оборотом
        hop(pose, t, h * 0.30);
        (*pose).yaw += -0.25 * ease(t / 0.35) * step(t, 0.95) + (TAU + 0.25) * ease((t - 0.35) / 0.6) * step(t, 0.95) * step(0.35, t);
        (*pose).yaw += 0.18 * q * sin((t - 0.95) * 12.0) * exp(-3.0 * (t - 0.95)) * step(0.95, t);
    } else if r < 0.54 {
        // танец желе: волна бежит вверх
        let d = span(t, 0.0, 5.0, 0.7);
        let k = 4.2 * q - t * TAU;
        (*pose).lean.x += h * 0.055 * d * q * sin(k);
        (*pose).slope.x += 0.20 * d * q * cos(k);
        stretch(pose, 0.05 * d * sin(t * TAU * 2.0));
        (*pose).yaw += 0.10 * d * q * sin(t * TAU * 0.5);
    } else if r < 0.70 {
        // надулся, задрожал и чихнул
        let fill = ease(t / 1.4) * (1.0 - step(1.9, t));
        let shake = sin(t * 60.0) * 0.012 * smoothstep(0.9, 1.6, t) * (1.0 - step(1.9, t));
        (*pose).wide += 0.10 * fill + shake;
        (*pose).tall += 0.05 * fill - shake;
        lean(pose, vec2(0.0, -0.07 * h * fill), y, h);
        let out = t - 1.9;
        if out > 0.0 {
            let k = exp(-3.0 * out);
            stretch(pose, -0.16 * cos(out * 13.0) * k);
            lean(pose, vec2(0.0, 0.16 * h * cos(out * 9.0) * k), y, h);
        }
    } else if r < 0.84 {
        // вытянулся посмотреть: влево, вправо
        let up = span(t, 0.0, 4.4, 0.5);
        stretch(pose, 0.10 * up + 0.03 * boing(t - 4.2));
        let side = over(t / 0.6) * step(0.0, t) - 2.0 * over((t - 1.8) / 0.7) * step(1.8, t) + over((t - 3.6) / 0.6) * step(3.6, t);
        (*pose).yaw += 0.32 * q * side;
        lean(pose, vec2(0.06 * h * side, 0.03 * h * up), y, h);
    }
}

// Премиальные дома без лица: стекло и золото как желе, изредка здание выжимает себя.
fn jelly(pose: ptr<function, Pose>, a: Actor, y: f32, h: f32, q: f32, breath: f32, sway: vec2<f32>) {
    let life = actors[0].x;
    let ph = a.phase;
    stretch(pose, 0.016 * breath);
    lean(pose, sway * h * 0.022, y, h);
    (*pose).yaw += 0.05 * q * sin(TAU * (life * 0.1875 + ph));
    let s = slot(life, 16.0, ph);
    let r = hash(s.x + ph * 67.0);
    let t = s.y - 1.5;
    if r < 0.35 {
        // выжался и раскрутился с перелётом
        let wring = ease(t / 1.2) * step(t, 1.2) + cos((t - 1.2) * 8.0) * exp(-1.8 * (t - 1.2)) * step(1.2, t);
        (*pose).yaw += 0.75 * q * wring;
        stretch(pose, -0.05 * wring);
    } else if r < 0.65 {
        let w = span(t, 0.0, 6.0, 1.2);
        let k = 4.5 * q - t * 5.0;
        (*pose).lean += h * 0.030 * w * q * vec2(sin(k), cos(k));
        (*pose).slope += 0.13 * w * q * vec2(cos(k), -sin(k));
        stretch(pose, 0.025 * w * sin(t * 10.0));
    } else if r < 0.85 {
        hop(pose, t, h * 0.05);
    }
}

fn place(pose: Pose, a: Actor, point: ptr<function, Point>) {
    var p = (*point).p;
    var n = (*point).n;
    p = vec3(p.x * pose.wide, a.base + (p.y - a.base) * select(1.0, pose.tall, p.y > a.base), p.z * pose.wide);
    n = vec3(n.x / pose.wide, n.y / pose.tall, n.z / pose.wide);
    p = turn(p, pose.yaw);
    n = turn(n, pose.yaw);
    n.y -= dot(n.xz, pose.slope);
    p.x += pose.lean.x;
    p.z += pose.lean.y;
    if pose.pitch != 0.0 {
        p = around(p, vec3(0.0, 0.0, 1.0), pose.pitch);
        n = around(n, vec3(0.0, 0.0, 1.0), pose.pitch);
        p.y += abs(pose.pitch) * a.height;
    }
    p.y += pose.lift;
    (*point).p = p;
    (*point).n = normalize(n);
}

// Насколько закрыт глаз: 0 — открыт, 1 — закрыт. side: −1 правый, 1 левый.
fn blink(life: f32, phase: f32, side: f32) -> f32 {
    let s = slot(life, 4.0, phase);
    let r = hash(s.x + phase * 19.0);
    let at = 0.4 + r * 1.8;
    var shut = span(s.y, at, at + 0.26, 0.10);
    if fract(r * 7.0) > 0.6 {
        // моргнул дважды
        shut = max(shut, span(s.y, at + 0.36, at + 0.62, 0.10));
    } else if fract(r * 13.0) < 0.22 {
        // подмигнул одним глазом
        let one = select(0.0, 1.0, side * (fract(r * 29.0) - 0.5) > 0.0);
        shut = one * span(s.y, at, at + 0.7, 0.12);
    }
    // изредка дремлет
    let doze = slot(life, 32.0, phase * 5.0);
    shut = max(shut, step(hash(doze.x + phase), 0.35) * 0.55 * span(doze.y, 6.0, 12.0, 1.5));
    return shut;
}

fn light(point: ptr<function, Point>, color: vec3<f32>, amount: f32) {
    (*point).glow = vec4(color, clamp(amount, 0.0, 1.0));
}

fn joint(a: Actor, id: u32, rest: vec3<f32>, color: vec3<f32>, near: f32, point: ptr<function, Point>) -> vec2<u32> {
    let i = (a.joints + id) * JOINT;
    let head = joints[i];
    let kind = i32(head.x);
    let flags = u32(head.z);
    let next = vec2(u32(head.y), flags);
    if near <= 0.0 && kind != PUFF && kind != LID && kind != LASH {
        return next;
    }
    var j = joints[i + 1u];
    var k = joints[i + 2u];
    let c = joints[i + 3u];
    var pivot = j.xyz;
    var axis = k.xyz;
    var floor_number = 0.0;
    if (flags & TOP) != 0u {
        pivot = turn(pivot, a.top.y) + vec3(0.0, a.top.x, 0.0);
        axis = turn(axis, a.top.y);
    } else if (flags & MID) != 0u {
        floor_number = floor((rest.y - a.mid.x) / max(a.mid.y, 1.0) + 0.001);
        pivot.y += a.mid.x + floor_number * a.mid.y;
    }
    let life = actors[0].x;
    let working = (flags & WORK) != 0u;
    let t = select(life, actors[0].y, working);
    let level = select(1.0, actors[0].z, working);
    let phase = fract(head.w + a.phase + floor_number * 0.37);
    var p = (*point).p - pivot;
    var n = (*point).n;
    switch kind {
        case SPIN: {
            var angle = TAU * fract(j.w * t + phase);
            if k.w == 1.0 {
                // рывками: оборот, перелёт, отдых
                let s = slot(t, 4.0, phase);
                angle = TAU * j.w * over(s.y / 1.3) + c.y * sin(TAU * life * 0.75);
            } else if k.w == 2.0 {
                angle = c.y * sin(TAU * (j.w * t + phase)) + c.y * 0.35 * sin(TAU * (j.w * 3.0 * t + phase));
            }
            p = around(p, axis, angle);
            n = around(n, axis, angle);
        }
        case SWING: {
            var angle = j.w * (sin(TAU * (k.w * t + phase)) + c.y * sin(TAU * (k.w * 2.0 * t + phase)));
            if c.x != 0.0 {
                let s = slot(t, 4.0, phase);
                if hash(s.x + phase * 11.0) < 0.6 {
                    angle += c.x * sin(s.y * 24.0) * exp(-3.0 * s.y);
                }
            }
            p = around(p, axis, angle);
            n = around(n, axis, angle);
        }
        case BEND: {
            let q = clamp(p.y / k.w, 0.0, 1.4);
            let spot = (a.at.x + a.at.z) * 0.011;
            let gust = 0.65 + 0.35 * sin(TAU * life * 0.0625 - spot * 0.6);
            let wave = TAU * (axis.x * life + head.w * 0.2) - spot;
            let push = vec2(0.35 + sin(wave) * 0.8, 0.45 * cos(wave * 0.75)) * j.w * gust;
            let blow = turn(vec3(push.x * 0.8 - push.y * 0.6, 0.0, push.x * 0.6 + push.y * 0.8), -a.yaw);
            p.x += blow.x * q * q;
            p.z += blow.z * q * q;
            p.y -= dot(push, push) * q * q * q / (k.w * 1.6);
            n.y -= dot(n.xz, blow.xz) * 2.0 * q / k.w;
            if axis.y > 0.0 {
                // листва шелестит
                let f = sin(TAU * life * 0.75 + dot(rest, vec3(1.7, 2.3, 1.9))) * axis.y * q;
                p += n * f;
            }
        }
        case FLAG: {
            let s = clamp(dot(p, axis) / k.w, 0.0, 1.2);
            let w = TAU * (1.05 * s - c.w * life - phase);
            p += c.xyz * j.w * s * sin(w);
            p.y -= j.w * 0.35 * s * s * (1.0 + 0.4 * sin(w * 0.5));
            n = normalize(n - axis * dot(n, c.xyz) * j.w * TAU * s * cos(w) / k.w);
        }
        case PUFF: {
            // клуб родится в трубе, поднимается, растёт и тает; у капель и монет размер постоянный
            let u = fract(t / k.w + phase);
            var size = smoothstep(0.0, 0.12, u) * (1.0 - smoothstep(0.75, 1.0, u));
            if c.w < 0.5 {
                size *= (0.45 + 0.9 * u) * (1.0 + 0.12 * sin(TAU * (u * 3.0 + phase)));
            }
            size *= level * near;
            p = p * size + axis * u + c.xyz * u * u;
            if c.w < 0.5 {
                p.x += sin(TAU * (u * 1.3 + phase)) * j.w * 0.5 * u;
            }
            (*point).keep = true;
        }
        case BLINK: {
            var on = 0.0;
            var size = 0.0;
            var tint = color;
            switch i32(k.w) {
                case 0: {
                    let u = fract(t * j.w + phase);
                    on = span(u, 0.0, 0.5, 0.08);
                    size = on * 0.25;
                }
                case 1: {
                    // бегущие огни
                    on = smoothstep(c.x + 0.05, c.x - 0.05, fract(j.w * t - head.w));
                    size = on * 0.22;
                }
                case 2: {
                    // неон: дышит, иногда барахлит
                    let s = slot(t, 8.0, phase);
                    on = 0.86 + 0.14 * sin(TAU * (t * j.w + phase));
                    if hash(s.x + phase * 5.0) < 0.4 && s.y > 1.0 && s.y < 1.9 {
                        on *= step(0.45, hash(floor(s.y * 18.0) + phase));
                    }
                    size = on * 0.02;
                }
                case 3: {
                    // окно: кто-то включил свет
                    let s = slot(t, 8.0, phase * 7.0);
                    let r = hash(s.x + phase * 143.0);
                    on = step(r, c.x) * span(s.y, 0.3, 7.7, 0.15) * 0.75;
                    tint = vec3(1.0, 0.72, 0.30);
                }
                case 4: {
                    // светофор: включён от c.x до c.y доли круга
                    let u = fract(t * j.w + a.phase);
                    on = step(c.x, u) * step(u, c.y);
                    if c.z > 0.0 && u > c.y - 0.1 {
                        on *= step(0.5, fract(u * 40.0));
                    }
                    size = on * 0.18;
                }
                default: {
                    let s = sin(TAU * (t * j.w + phase));
                    on = s * s * s * s;
                    size = on * 0.5 - 0.25;
                }
            }
            p *= 1.0 + size;
            if i32(k.w) == 3 {
                light(point, tint, on);
            } else {
                // погасшее остаётся цветным; только стёкла светофора почти чёрные
                light(point, tint * mix(select(0.42, 0.12, i32(k.w) == 4), 1.35, on), 1.0);
            }
        }
        case BOB: {
            var beat = sin(TAU * (k.w * t + phase));
            if c.y > 0.0 {
                // сердцебиение: два толчка
                let u = fract(k.w * t + phase);
                beat = exp(-90.0 * (u - 0.12) * (u - 0.12)) + 0.65 * exp(-90.0 * (u - 0.36) * (u - 0.36));
            }
            p *= 1.0 + c.x * beat;
            p += axis * j.w * beat;
            if c.z != 0.0 {
                let angle = c.z * sin(TAU * (k.w * 0.5 * t + phase));
                p = turn(p, angle);
                n = turn(n, angle);
            }
        }
        case JIGGLE: {
            var s = j.w * sin(TAU * (k.w * t + phase)) * level;
            if c.y > 0.0 {
                let burst = slot(t, 8.0, phase);
                if hash(burst.x + phase * 23.0) < 0.6 {
                    s += c.y * boing(burst.y - 0.5) * level;
                }
            }
            let q = p.y / max(c.z, 0.5);
            // то, что стоит выше самой части, едет на ней целиком и не растягивается
            let h = max(c.z, 0.5);
            p.y += min(p.y, h * 1.15) * s;
            let wide = 1.0 - s * 0.6 * (1.0 - smoothstep(1.15, 1.6, q));
            p.x *= wide;
            p.z *= wide;
            let tilt = c.x * sin(TAU * (k.w * 0.5 * t + phase * 3.0)) * level;
            p.x += tilt * select(q * q, 2.0 * q - 1.0, q > 1.0);
            n = normalize(vec3(n.x, n.y - n.x * tilt * 2.0 * min(q, 1.0) / h, n.z));
        }
        case FLAME: {
            let q = clamp(p.y / k.w, 0.0, 1.2);
            let f = sin(life * 17.0 + phase * 40.0) * 0.5 + sin(life * 29.0 + 1.3) * 0.3;
            p.y *= 1.0 + 0.28 * f + 0.15 * sin(life * 5.0);
            p.x = p.x * (1.0 - 0.2 * f) + k.w * 0.35 * q * q * sin(life * 7.0 - q * 3.0 + phase * 9.0);
            p.z = p.z * (1.0 - 0.2 * f) + k.w * 0.25 * q * q * cos(life * 9.0 - q * 2.0);
            light(point, mix(vec3(1.0, 0.62, 0.12), vec3(1.0, 0.22, 0.03), clamp(q + 0.2 * f, 0.0, 1.0)) * 1.4, 1.0);
        }
        case LID: {
            // веко — оболочка глаза, срезанная снизу: самый верх закрыт всегда
            let shut = mix(0.12, 1.0, blink(life, a.phase, j.w) * near);
            var u = p / axis;
            let cut = 1.0 - 2.0 * shut;
            if u.y < cut {
                let edge = sqrt(max(1.0 - cut * cut, 0.0));
                u = vec3(u.xz / max(length(u.xz), 1e-3) * edge, cut).xzy;
                p = u * axis;
            }
            (*point).keep = true;
        }
        case LASH: {
            p *= smoothstep(0.85, 1.0, blink(life, a.phase, j.w) * near);
            (*point).keep = true;
        }
        case PUPIL: {
            // взгляд прыгает с места на место и находит того, кто рядом
            let s = slot(life, 2.0, a.phase);
            let old = vec2(hash(s.x - 1.0 + a.phase * 7.0), hash(s.x + 40.0 + a.phase * 7.0)) - 0.5;
            let new_ = vec2(hash(s.x + a.phase * 7.0), hash(s.x + 41.0 + a.phase * 7.0)) - 0.5;
            var look = mix(old, new_, ease(s.y / 0.09)) * vec2(0.55, 0.30);
            let eye = turn(actors[1].xyz - a.at, -a.yaw);
            let far = length(eye.xz);
            let seen = (1.0 - smoothstep(140.0, 260.0, far)) * step(0.0, eye.z);
            let aim = vec2(atan2(eye.x, eye.z), atan2(eye.y - pivot.y, far));
            look = mix(look, clamp(aim, vec2(-0.42, -0.22), vec2(0.42, 0.24)), seen * step(0.3, hash(s.x + 7.0 + a.phase)));
            p = around(turn(p, look.x), vec3(1.0, 0.0, 0.0), -look.y);
            let wide = 1.0 + 0.10 * sin(TAU * (life * 0.21875 + a.phase));
            let mid = turn(axis, look.x);
            p = mid + (p - mid) * vec3(wide, wide, 1.0);
        }
        case TRAVEL: {
            if k.w == 0.0 {
                // туда и обратно с остановками
                let u = fract(t / j.w + phase) * 2.0;
                let go = select(over((u - 1.1) / 0.8) * -1.0 + 1.0, over((u - 0.1) / 0.8), u < 1.0);
                p += axis * clamp(go, -0.03, 1.03);
                p.y += abs(sin(t * 14.0)) * 0.08 * step(0.12, fract(u)) * step(fract(u), 0.85);
            } else {
                // по ленте: появился в начале, исчез в конце
                let u = fract(t / j.w + phase);
                p *= smoothstep(0.0, 0.08, u) * (1.0 - smoothstep(0.92, 1.0, u)) * near;
                p += axis * u;
                p.y += abs(sin(TAU * u * c.x)) * c.y;
                (*point).keep = true;
            }
        }
        case CRITTER: {
            // зверята по очереди: прыжок, поворот, наклон головы
            let s = slot(t, 8.0, a.phase);
            let mine = s.y - j.w * 8.0 / k.w;
            var pose = Pose(1.0, 1.0, 0.0, vec2(0.0), vec2(0.0), 0.0, 0.0);
            stretch(&pose, 0.035 * sin(TAU * (t * 0.5 + phase)));
            lean(&pose, vec2(axis.y * 0.07 * sin(TAU * (t * 0.25 + phase)), 0.0), p.y, axis.y);
            hop(&pose, mine, axis.y * 0.35);
            pose.yaw += TAU * over((mine - 0.35) / 0.6) * step(0.35, mine) * step(0.5, hash(s.x + phase));
            p = turn(vec3(p.x * pose.wide, p.y * pose.tall, p.z * pose.wide), pose.yaw);
            n = turn(n, pose.yaw);
            p.x += pose.lean.x;
            p.y += pose.lift;
        }
        case COIN: {
            // монета выглядывает, крутится в воздухе и ныряет в щель
            let u = fract(t / 4.0 + a.phase) * 4.0;
            let up = over(u / 0.5);
            let air = clamp((u - 1.3) / 0.8, 0.0, 1.0);
            var y = -j.w * (1.0 - up) + j.w * 0.9 * 4.0 * air * (1.0 - air) - j.w * smoothstep(2.1, 2.35, u);
            let wiggle = 0.12 * sin(u * 24.0) * span(u, 0.7, 1.3, 0.15);
            let angle = TAU * 2.0 * ease(air);
            p = turn(around(p, vec3(0.0, 0.0, 1.0), wiggle), angle);
            n = turn(n, angle);
            p.y += y;
            if u > 2.5 {
                p *= 0.0;
                p.y -= j.w;
            }
        }
        case DOOR: {
            let s = slot(t, 16.0, a.phase).y;
            let open = over((s - 1.6) / 1.1) * step(1.6, s) - over((s - 6.0) / 0.9) * step(6.0, s);
            let angle = j.w * open + 0.02 * sin(s * 40.0) * span(s, 0.0, 1.6, 0.3);
            p = turn(p, angle);
            n = turn(n, angle);
        }
        case WHEEL: {
            let s = slot(t, 16.0, a.phase).y;
            let angle = TAU * (2.0 * over(s / 1.6) - 2.0 * over((s - 7.0) / 1.4) * step(7.0, s));
            p = around(p, axis, angle);
            n = around(n, axis, angle);
        }
        case FIELD: {
            let q = clamp(p.y / k.w, 0.0, 1.0);
            let wave = TAU * life * 0.3125 - (rest.x * 0.23 + rest.z * 0.31) - a.phase * TAU;
            p.x += j.w * q * sin(wave);
            p.z += j.w * 0.6 * q * cos(wave * 1.3);
            p.y += j.w * 0.45 * q * sin(wave * 2.0);
        }
        case CAR: {
            // двигатель дрожит, а иногда машинка подпрыгивает
            let s = slot(t, 8.0, phase);
            let r = hash(s.x + phase * 37.0);
            let up = smoothstep(0.2, 0.6, p.y / k.w);
            p.y += 0.05 * j.w * sin(life * 43.0 + phase * 9.0) * up * step(0.35, r);
            var pose = Pose(1.0, 1.0, 0.0, vec2(0.0), vec2(0.0), 0.0, 0.0);
            if r < 0.3 {
                hop(&pose, s.y - 1.0, k.w * 0.45);
            } else if r < 0.6 {
                stretch(&pose, 0.08 * boing(s.y - 1.0));
            }
            stretch(&pose, 0.012 * sin(TAU * (t * 0.5 + phase)));
            p = vec3(p.x * pose.wide, p.y * pose.tall + pose.lift, p.z * pose.wide);
        }
        default: {}
    }
    (*point).p = p + pivot;
    (*point).n = normalize(n);
    return next;
}

// Событие с актёром целиком: вырос, подпрыгнул от щелчка, поздоровался.
fn react(a: Actor, point: ptr<function, Point>) {
    if a.event == 0 {
        return;
    }
    if a.event == EVENT_HIDDEN {
        (*point).p = vec3(0.0);
        return;
    }
    var t = actors[0].x - a.start;
    if t < -512.0 {
        // часы пошли по новому кругу
        t += 1024.0;
    }
    if t < 0.0 {
        if a.event == EVENT_APPEAR {
            (*point).p = vec3(0.0);
        }
        return;
    }
    if t > 2.5 {
        return;
    }
    var pose = Pose(1.0, 1.0, 0.0, vec2(0.0), vec2(0.0), 0.0, 0.0);
    let y = (*point).p.y;
    let h = max(a.height, 1.0);
    switch a.event {
        case EVENT_APPEAR: {
            // вырастает из земли: сначала в ширину, потом вверх, и долго дрожит
            pose.wide = max(1.0 - exp(-7.0 * t) * cos(9.0 * t), 0.0);
            pose.tall = max(1.0 - exp(-4.2 * max(t - 0.08, 0.0)) * cos(10.0 * max(t - 0.08, 0.0)), 0.001);
            pose.yaw = 0.5 * exp(-5.0 * t) * y / h;
        }
        case EVENT_GROW: {
            stretch(&pose, 0.20 * boing(t));
        }
        case EVENT_HOVER: {
            stretch(&pose, 0.055 * boing(t));
        }
        case EVENT_CLICK: {
            hop(&pose, t, min(h * 0.16, 9.0));
            pose.yaw = 0.10 * sin(t * 13.0) * exp(-2.5 * t) * y / h;
        }
        case EVENT_GREET: {
            stretch(&pose, 0.09 * boing(t));
            lean(&pose, vec2(0.0, 0.10 * h * span(t, 0.3, 1.6, 0.35)), y, h);
        }
        default: {}
    }
    pose.wide = max(pose.wide, 0.001);
    place(pose, a, point);
}

struct Moved {
    world: vec3<f32>,
    normal: vec3<f32>,
    glow: vec4<f32>,
}

fn animate(world: vec3<f32>, normal: vec3<f32>, color: vec3<f32>, index: u32, first: u32) -> Moved {
    let a = actor(index);
    let far = distance(actors[1].xyz, a.at);
    let near = 1.0 - smoothstep(actors[1].w, actors[2].w, far);
    if near <= 0.0 && first == 0u && a.event == 0 && a.carrier == 0u {
        return Moved(world, normal, vec4(0.0));
    }
    let rest = turn(world - a.at, -a.yaw) / a.scale;
    let flat_normal = turn(normal, -a.yaw);
    var point = Point(rest, flat_normal, vec4(0.0), false);
    var id = first;
    var free = false;
    for (var depth = 0; depth < DEPTH && id != 0u; depth++) {
        let next = joint(a, id, rest, color, near, &point);
        id = next.x;
        free = free || (next.y & NO_BODY) != 0u;
    }
    if near > 0.0 {
        if !free {
            place(body(a, point.p.y), a, &point);
        }
        if !point.keep {
            point.p = mix(rest, point.p, near);
            point.n = normalize(mix(flat_normal, point.n, near));
        }
        point.glow.w *= near;
    }
    react(a, &point);
    var moved = turn(point.p * a.scale, a.yaw) + a.at;
    var n = turn(point.n, a.yaw);
    if a.carrier != 0u {
        // украшение стоит на крыше: повторить движение дома под ним
        let b = actor(a.carrier);
        var on = Point(turn(moved - b.at, -b.yaw) / b.scale, turn(n, -b.yaw), vec4(0.0), false);
        if near > 0.0 {
            let before = on.p;
            place(body(b, on.p.y), b, &on);
            on.p = mix(before, on.p, near);
        }
        react(b, &on);
        moved = turn(on.p * b.scale, b.yaw) + b.at;
        n = turn(on.n, b.yaw);
    }
    return Moved(moved, n, point.glow);
}

fn mark(uv: vec2<f32>) -> vec3<u32> {
    let packed = u32(uv.x + 0.5);
    return vec3(packed % 32u, packed / 32u, u32(uv.y + 0.5));
}

@if(!PREPASS_PIPELINE)
@vertex
fn vertex(compressed: Vertex) -> CityVertex {
    let instance = compressed.instance_index;
    let in = decompress_vertex(compressed, instance);
    let world_from_local = mesh_functions::get_world_from_local(instance);
    var out: CityVertex;
    out.world_position = mesh_functions::mesh_position_local_to_world(world_from_local, vec4(in.position, 1.0));
    out.world_normal = mesh_functions::mesh_normal_local_to_world(in.normal, instance);
    out.rest = out.world_position.xyz;
    out.color = in.color;
    let who = mark(in.uv);
    out.uv = vec2(f32(who.x), 0.0);
    if who.z != 0u {
        let color = pow(in.color.rgb, vec3(2.2));
        let moved = animate(out.world_position.xyz, out.world_normal, color, who.z, who.y);
        out.world_position = vec4(moved.world, 1.0);
        out.world_normal = moved.normal;
        out.glow = moved.glow;
    }
    out.position = position_world_to_clip(out.world_position.xyz);
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = instance;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(instance, world_from_local[3]);
    return out;
}

@if(PREPASS_PIPELINE)
@vertex
fn vertex(compressed: Vertex) -> VertexOutput {
    let instance = compressed.instance_index;
    let in = decompress_vertex(compressed, instance);
    let world_from_local = mesh_functions::get_world_from_local(instance);
    var out: VertexOutput;
    out.world_position = mesh_functions::mesh_position_local_to_world(world_from_local, vec4(in.position, 1.0));
@if(VERTEX_UVS_A) {
    let who = mark(in.uv);
    out.uv = vec2(f32(who.x), 0.0);
    if who.z != 0u {
        // нормали тени не нужны
        let moved = animate(out.world_position.xyz, vec3(0.0, 1.0, 0.0), vec3(0.0), who.z, who.y);
        out.world_position = vec4(moved.world, 1.0);
    }
}
@if(VERTEX_COLORS)
    out.color = in.color;
@if(NORMAL_PREPASS_OR_DEFERRED_PREPASS && VERTEX_NORMALS)
    out.world_normal = mesh_functions::mesh_normal_local_to_world(in.normal, instance);
@if(MOTION_VECTOR_PREPASS)
    out.previous_world_position = out.world_position;
    out.position = position_world_to_clip(out.world_position.xyz);
@if(UNCLIPPED_DEPTH_ORTHO_EMULATION) {
    out.unclipped_depth = out.position.z;
    out.position.z = min(out.position.z, 1.0);
}
@if(VERTEX_OUTPUT_INSTANCE_INDEX)
    out.instance_index = instance;
@if(VISIBILITY_RANGE_DITHER)
    out.visibility_range_dither = mesh_functions::get_visibility_range_dither_level(instance, world_from_local[3]);
    return out;
}
