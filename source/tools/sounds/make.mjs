// Все звуки и музыка игры: считаются формулами, чужих записей нет.
//   node tools/sounds/make.mjs [имя…]      без имён — все файлы assets/sounds
// Нужен ffmpeg с libvorbis: из PATH или из переменной FFMPEG.
// Случайность посеяна, поэтому повторный запуск даёт тот же звук.
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const RATE = 44100;
const TAU = Math.PI * 2;
const OUT = fileURLToPath(new URL('../../assets/sounds/', import.meta.url));
const FFMPEG = process.env.FFMPEG ?? 'ffmpeg';

let seed = 1;
const rand = () => {
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 2 ** 32;
};
const noise = () => rand() * 2 - 1;
const buffer = (seconds) => new Float32Array(Math.round(seconds * RATE));
const pick = (list) => list[Math.floor(rand() * list.length)];

/** Затухающие призвуки: удар, колокольчик, монета. */
function ring(out, at, partials, attack = 0.001) {
  for (const [freq, gain, decay] of partials) {
    const start = Math.round(at * RATE);
    const count = Math.min(out.length - start, Math.round(decay * 7 * RATE));
    for (let i = 0; i < count; i++) {
      const t = i / RATE;
      out[start + i] += gain * Math.min(1, t / attack) * Math.exp(-t / decay) * Math.sin(TAU * freq * t);
    }
  }
}

/** Короткий шум: `low` и `high` — срезы, Гц. */
function burst(out, at, gain, decay, low, high) {
  const start = Math.round(at * RATE);
  const a = 1 - Math.exp((-TAU * high) / RATE);
  const b = 1 - Math.exp((-TAU * low) / RATE);
  let [x, y] = [0, 0];
  for (let i = 0; i < decay * 7 * RATE && start + i < out.length; i++) {
    const t = i / RATE;
    x += a * (noise() - x);
    y += b * (x - y);
    out[start + i] += gain * Math.min(1, t / 0.001) * Math.exp(-t / decay) * (x - y);
  }
}

// ---------------------------------------------------------------- эффекты

function click() {
  const out = buffer(0.09);
  ring(out, 0, [[1250, 0.6, 0.009], [2500, 0.25, 0.005], [420, 0.4, 0.012]]);
  burst(out, 0, 0.5, 0.003, 1500, 9000);
  return [out];
}

function cash() {
  const out = buffer(1.0);
  burst(out, 0, 0.9, 0.012, 200, 2500);
  ring(out, 0, [[170, 0.5, 0.03]]);
  for (const [at, base, gain] of [[0.06, 2093, 0.5], [0.15, 2794, 0.65]]) {
    ring(out, at, [[base, gain, 0.16], [base * 1.503, gain * 0.5, 0.12], [base * 2.76, gain * 0.25, 0.06]]);
  }
  for (let i = 0; i < 7; i++) {
    ring(out, 0.2 + i * 0.045 + rand() * 0.02, [[4200 + rand() * 2600, 0.12, 0.03]]);
  }
  return [out];
}

function build() {
  const out = buffer(1.4);
  for (const [at, k] of [[0, 0.75], [0.24, 0.85], [0.48, 1]]) {
    ring(out, at, [[190, 0.7 * k, 0.045], [410, 0.35 * k, 0.03], [1730, 0.14 * k, 0.05], [2890, 0.08 * k, 0.035]]);
    burst(out, at, 0.7 * k, 0.012, 400, 6000);
  }
  ring(out, 0.8, [[82, 1, 0.12], [131, 0.5, 0.08]], 0.004);
  burst(out, 0.8, 1.1, 0.075, 90, 900);
  return [out];
}

function error() {
  const out = buffer(0.42);
  for (const [at, base] of [[0, 311], [0.14, 233]]) {
    const partials = [1, 2, 3, 5].map((n) => [base * n, 0.5 / n ** 1.4, 0.055 + 0.02 / n]);
    ring(out, at, partials, 0.006);
  }
  return [out];
}

// ---------------------------------------------------------------- моторы

const LOOP = 4;
/** Шум без шва: фильтр проходит кольцо дважды, берётся второй круг. */
function loopNoise(low, high) {
  const raw = buffer(LOOP).map(noise);
  const out = buffer(LOOP);
  const a = 1 - Math.exp((-TAU * high) / RATE);
  const b = 1 - Math.exp((-TAU * low) / RATE);
  let [x, y] = [0, 0];
  for (let i = 0; i < raw.length * 2; i++) {
    x += a * (raw[i % raw.length] - x);
    y += b * (x - y);
    out[i % raw.length] = x - y;
  }
  return out;
}

/** Мотор: гармоники вспышек, шум в такт вспышкам и ровный шум. Частоты кратны кругу: шва нет. */
function engine({ fire, tone, harmonics, clatter, hiss, wobble }) {
  const base = Math.round(fire * LOOP) / LOOP;
  const parts = Array.from({ length: harmonics }, (_, i) => ({
    freq: (base * (i + 1)) / 2,
    gain: ((i % 2 ? 1 : 0.45) * (0.7 + rand() * 0.6)) / (i + 1) ** tone,
    phase: rand() * TAU,
    slow: (1 + Math.floor(rand() * 6)) / LOOP,
  }));
  const rough = loopNoise(250, 2600);
  const air = loopNoise(60, 900);
  return [
    buffer(LOOP).map((_, i) => {
      const t = i / RATE;
      let s = 0;
      for (const p of parts) {
        s += p.gain * (1 + wobble * Math.sin(TAU * p.slow * t + p.phase)) * Math.sin(TAU * p.freq * t + p.phase);
      }
      const pulse = Math.max(0, Math.sin(TAU * base * t)) ** 4;
      return s + clatter * pulse * rough[i] + hiss * air[i];
    }),
  ];
}

const car = () => engine({ fire: 58, tone: 1.15, harmonics: 26, clatter: 0.8, hiss: 1.4, wobble: 0.15 });
const truck = () => engine({ fire: 34, tone: 0.95, harmonics: 34, clatter: 3.2, hiss: 1.6, wobble: 0.2 });
const plane = () => engine({ fire: 92, tone: 1.0, harmonics: 22, clatter: 1.2, hiss: 5, wobble: 0.4 });

function train() {
  const [out] = engine({ fire: 45, tone: 1.2, harmonics: 20, clatter: 0.8, hiss: 4, wobble: 0.25 });
  // стук двух осей на стыках: последний затихает до конца круга
  const knocks = buffer(LOOP);
  for (let beat = 0; beat < LOOP; beat++) {
    for (const at of [0.1, 0.28]) {
      ring(knocks, beat + at, [[105, 1.6, 0.05], [260, 0.7, 0.03], [1150, 0.25, 0.02]], 0.003);
      burst(knocks, beat + at, 1.8, 0.02, 300, 3000);
    }
  }
  return [out.map((s, i) => s + knocks[i])];
}

// ---------------------------------------------------------------- музыка

const hz = (note) => 440 * 2 ** ((note - 69) / 12);

class Song {
  constructor(bpm, bars) {
    this.beat = 60 / bpm;
    this.length = bars * 4 * this.beat + 5;
    this.dry = [buffer(this.length), buffer(this.length)];
    this.wet = [buffer(this.length), buffer(this.length)];
  }

  /** Нота: `voice(t, f)` — волна, `shape(t, len)` — огибающая; `pan` −1…1, `room` — доля в зал. */
  note(at, len, tail, note, gain, pan, room, voice, shape) {
    const start = Math.round(at * this.beat * RATE);
    const seconds = len * this.beat;
    const count = Math.round((seconds + tail) * RATE);
    const [l, r] = [Math.cos(((pan + 1) * Math.PI) / 4), Math.sin(((pan + 1) * Math.PI) / 4)];
    const f = hz(note);
    const [dl, dr] = this.dry;
    const [wl, wr] = this.wet;
    for (let i = 0; i < count && start + i < dl.length; i++) {
      const t = i / RATE;
      const s = gain * shape(t, seconds, tail) * voice(t, f);
      dl[start + i] += s * l;
      dr[start + i] += s * r;
      wl[start + i] += s * l * room;
      wr[start + i] += s * r * room;
    }
  }

  pad(at, len, note, gain) {
    const drift = 0.6 + rand() * 0.5;
    const voice = (t, f) => {
      let s = 0;
      for (let n = 1; n <= 5; n++) {
        const k = (0.8 + 0.2 * Math.sin(TAU * 0.11 * t + n)) / n ** 1.9;
        s += k * (Math.sin(TAU * f * n * t) + Math.sin(TAU * (f * n + drift) * t + n));
      }
      return s / 2;
    };
    const shape = (t, len, tail) => {
      const up = Math.min(1, t / 0.9);
      const down = t > len ? Math.max(0, 1 - (t - len) / tail) : 1;
      return up * up * (3 - 2 * up) * down * down;
    };
    for (const pan of [-0.6, 0.6]) {
      this.note(at, len, 1.6, note + pan * 0.05, gain, pan, 0.5, voice, shape);
    }
  }

  /** Электропианино: синус с затухающей модуляцией. */
  keys(at, len, note, gain, pan = 0) {
    const voice = (t, f) =>
      Math.sin(TAU * f * t + 1.3 * Math.exp(-t * 5) * Math.sin(TAU * f * t) + 0.35 * Math.exp(-t * 14) * Math.sin(TAU * f * 7 * t));
    this.note(at, len, 0.5, note, gain, pan, 0.35, voice, pluck(1.1, 0.004));
  }

  bell(at, note, gain, pan) {
    const voice = (t, f) => Math.sin(TAU * f * t) + 0.35 * Math.exp(-t * 4) * Math.sin(TAU * f * 2.756 * t);
    this.note(at, 2, 1.5, note, gain, pan, 0.8, voice, pluck(0.7, 0.003));
  }

  bass(at, len, note, gain) {
    const voice = (t, f) => Math.sin(TAU * f * t) + 0.35 * Math.sin(TAU * f * 2 * t) + 0.12 * Math.sin(TAU * f * 3 * t);
    this.note(at, len, 0.12, note, gain, 0, 0.04, voice, pluck(1.6, 0.012));
  }

  kick(at, gain) {
    const voice = (t) => Math.sin(TAU * (48 * t + 3.2 * (1 - Math.exp(-t * 28))));
    this.note(at, 0, 0.4, 60, gain, 0, 0.03, voice, (t) => Math.min(1, t / 0.002) * Math.exp(-t / 0.09));
  }

  hiss(at, gain, decay, pan, low) {
    let [x, y] = [0, 0];
    const k = 1 - Math.exp((-TAU * low) / RATE);
    const voice = () => {
      const n = noise();
      x += k * (n - x);
      y += 0.55 * (n - x - y);
      return y;
    };
    this.note(at, 0, decay * 7, 60, gain, pan, 0.15, voice, (t) => Math.min(1, t / 0.002) * Math.exp(-t / decay));
  }

  /** Сведение: сухой звук и небольшой зал. */
  mix() {
    return this.dry.map((dry, side) => {
      const wet = hall(this.wet[side], side * 23);
      const out = dry.map((s, i) => s + wet[i] * 0.55);
      // конец всегда уходит в тишину
      const fade = 4 * RATE;
      for (let i = 0; i < fade; i++) out[out.length - 1 - i] *= (i / fade) ** 1.5;
      return out;
    });
  }
}

const pluck = (decay, attack) => (t, len, tail) =>
  Math.min(1, t / attack) * Math.exp(-t / decay) * (t > len ? Math.max(0, 1 - (t - len) / tail) ** 2 : 1);

/** Реверберация Шрёдера: гребёнки и фазовые звенья. */
function hall(input, spread) {
  const out = new Float32Array(input.length);
  for (const size of [1557, 1617, 1491, 1422, 1277, 1356]) {
    const line = new Float32Array(size + spread);
    let [at, soft] = [0, 0];
    for (let i = 0; i < input.length; i++) {
      const s = line[at];
      soft += 0.55 * (s - soft);
      line[at] = input[i] + soft * 0.86;
      at = (at + 1) % line.length;
      out[i] += s / 6;
    }
  }
  for (const size of [225, 556, 441]) {
    const line = new Float32Array(size + spread);
    let at = 0;
    for (let i = 0; i < out.length; i++) {
      const s = line[at];
      line[at] = out[i] + s * 0.5;
      out[i] = s - line[at] * 0.5;
      at = (at + 1) % line.length;
    }
  }
  return out;
}

/** Мотив из двух тактов: удары и ход по ступеням; повторяется, поэтому запоминается. */
function motif(steps) {
  const beats = [];
  for (let b = 0; b < 7; b += pick(steps)) beats.push([b, pick([-2, -1, -1, 1, 1, 2]), 0.7 + rand() * 0.3]);
  return beats;
}

/** Ближайшая к `want` нота аккорда. */
const near = (chord, want) => {
  const all = chord.flatMap((n) => [n - 12, n, n + 12, n + 24]);
  return all.reduce((a, b) => (Math.abs(b - want) < Math.abs(a - want) ? b : a));
};

/**
 * Пьеса: `chords` по такту, `parts` — [тактов, состав]. Состав: p — подклад, a — перебор,
 * k — аккорды, b — бас, d — ударные, m — мелодия.
 */
function song({ from, bpm, chords, parts, steps, swing = 0, lead = 'bell', high = 76 }) {
  seed = from;
  const s = new Song(bpm, parts.reduce((n, [bars]) => n + bars, 0));
  const tunes = [motif(steps), motif(steps)];
  let bar = 0;
  for (const [bars, cast] of parts) {
    for (let i = 0; i < bars; i++, bar++) {
      const at = bar * 4;
      const chord = chords[bar % chords.length];
      const root = chord[0];
      const late = (step) => step / 2 + (step % 2) * swing;
      if (cast.includes('p')) for (const n of chord) s.pad(at, 4, n, 0.055);
      if (cast.includes('a')) {
        const order = [0, 2, 1, 3, 2, 3, 1, 2];
        order.forEach((n, step) => {
          s.keys(at + late(step), 0.5, chord[n % chord.length] + 12, 0.075 * (step % 4 ? 0.8 : 1), step % 2 ? 0.35 : -0.35);
        });
      }
      if (cast.includes('k')) {
        for (const [beat, len, gain] of [[0, 1.4, 0.075], [1.5 + swing, 0.6, 0.05], [2.5 + swing, 1.2, 0.06]]) {
          for (const n of chord) s.keys(at + beat, len, n, gain, (n % 5) / 5 - 0.4);
        }
      }
      if (cast.includes('b')) {
        s.bass(at, 1.4, root - 12, 0.2);
        s.bass(at + 2, 0.9, root - 12, 0.15);
        s.bass(at + 3 + swing, 0.7, near(chord, root + 7) - 12, 0.12);
      }
      if (cast.includes('d')) {
        s.kick(at, 0.3);
        s.kick(at + 2.5 + swing, 0.2);
        for (const beat of [1, 3]) s.hiss(at + beat, 0.09, 0.05, 0.1, 1200);
        for (let step = 0; step < 8; step++) s.hiss(at + late(step), step % 2 ? 0.05 : 0.03, 0.018, -0.3, 6000);
      }
      if (cast.includes('m') && bar % 2 === 0) {
        let want = high;
        for (const [beat, move, gain] of tunes[(bar >> 2) % 2]) {
          want += move * 2;
          const n = near(beat < 4 ? chord : chords[(bar + 1) % chords.length], want);
          if (lead === 'bell') s.bell(at + beat, n, 0.075 * gain, 0.2);
          else s.keys(at + beat, 1, n, 0.12 * gain, 0.15);
        }
      }
    }
  }
  return s.mix();
}

const music = {
  menu: () =>
    song({
      from: 11, bpm: 72, steps: [1, 1.5, 2],
      chords: [[53, 57, 60, 64], [55, 59, 62, 64], [52, 55, 59, 62], [57, 60, 64, 67]],
      parts: [[4, 'p'], [8, 'pab'], [8, 'pabm'], [4, 'pb'], [4, 'pam']],
    }),
  'game-1': () =>
    song({
      from: 23, bpm: 84, steps: [0.5, 1, 1.5], lead: 'keys', high: 72,
      chords: [[48, 55, 59, 64], [57, 60, 64, 67], [53, 57, 60, 64], [55, 59, 62, 65]],
      parts: [[4, 'pa'], [8, 'pabd'], [8, 'pabdm'], [4, 'pk'], [8, 'pkbdm'], [2, 'p']],
    }),
  'game-2': () =>
    song({
      from: 37, bpm: 92, steps: [0.5, 1, 2], swing: 0.12, high: 74,
      chords: [[50, 57, 60, 65], [55, 59, 62, 65], [48, 55, 59, 64], [57, 60, 64, 67]],
      parts: [[4, 'k'], [8, 'kbd'], [8, 'pkbdm'], [4, 'pa'], [8, 'pkbdm'], [4, 'pk']],
    }),
  'game-3': () =>
    song({
      from: 59, bpm: 78, steps: [1, 1.5, 2], high: 79,
      chords: [[51, 58, 62, 67], [48, 55, 58, 63], [56, 60, 63, 67], [58, 62, 65, 68]],
      parts: [[4, 'p'], [8, 'pab'], [8, 'pabdm'], [4, 'pm'], [6, 'pabd'], [2, 'p']],
    }),
};

// ---------------------------------------------------------------- запись

/** Имя → [звук, наибольший пик, громкость (СКЗ), качество Vorbis]. Берётся более тихое из двух. */
const SOUNDS = {
  click: [click, 0.7, 1, 5],
  cash: [cash, 0.7, 1, 5],
  build: [build, 0.7, 1, 5],
  error: [error, 0.7, 1, 5],
  car: [car, 0.6, 0.14, 4],
  truck: [truck, 0.6, 0.14, 4],
  train: [train, 0.7, 0.14, 4],
  plane: [plane, 0.6, 0.14, 4],
  ...Object.fromEntries(Object.entries(music).map(([name, f]) => [name, [f, 0.75, 0.11, 3]])),
};

function wav(channels) {
  const [count, width] = [channels[0].length, channels.length];
  const data = Buffer.alloc(44 + count * width * 4);
  data.write('RIFF', 0);
  data.writeUInt32LE(data.length - 8, 4);
  data.write('WAVEfmt ', 8);
  data.writeUInt32LE(16, 16);
  data.writeUInt16LE(3, 20); // числа с плавающей точкой
  data.writeUInt16LE(width, 22);
  data.writeUInt32LE(RATE, 24);
  data.writeUInt32LE(RATE * width * 4, 28);
  data.writeUInt16LE(width * 4, 32);
  data.writeUInt16LE(32, 34);
  data.write('data', 36);
  data.writeUInt32LE(count * width * 4, 40);
  for (let i = 0; i < count; i++) {
    channels.forEach((c, k) => data.writeFloatLE(c[i], 44 + (i * width + k) * 4));
  }
  return data;
}

const wanted = process.argv.slice(2);
for (const name of wanted) if (!SOUNDS[name]) throw new Error(`Нет такого звука: ${name}`);
const temp = mkdtempSync(join(tmpdir(), 'di-sounds-'));
mkdirSync(OUT, { recursive: true });
try {
  for (const [name, [make, peak, loud, quality]] of Object.entries(SOUNDS)) {
    if (wanted.length && !wanted.includes(name)) continue;
    seed = 7;
    const channels = make();
    // одиночный звук кончается тишиной, а не обрывом
    if (loud === 1) {
      const fade = 0.01 * RATE;
      for (const c of channels) for (let i = 0; i < fade; i++) c[c.length - 1 - i] *= i / fade;
    }
    let [top, sum, count] = [0, 0, 0];
    for (const c of channels) for (const s of c) [top, sum, count] = [Math.max(top, Math.abs(s)), sum + s * s, count + 1];
    const gain = Math.min(peak / top, loud / Math.sqrt(sum / count));
    for (const c of channels) for (let i = 0; i < c.length; i++) c[i] *= gain;
    const source = join(temp, `${name}.wav`);
    writeFileSync(source, wav(channels));
    const target = join(OUT, `${name}.ogg`);
    execFileSync(FFMPEG, ['-v', 'error', '-y', '-i', source, '-map_metadata', '-1', '-fflags', '+bitexact', '-flags:a', '+bitexact', '-c:a', 'libvorbis', '-q:a', String(quality), target]);
    const seconds = (channels[0].length / RATE).toFixed(2);
    console.log(`${name}: ${seconds} с, пик ${(top * gain).toFixed(2)}, СКЗ ${(Math.sqrt(sum / count) * gain).toFixed(3)}`);
  }
} finally {
  rmSync(temp, { recursive: true, force: true });
}
