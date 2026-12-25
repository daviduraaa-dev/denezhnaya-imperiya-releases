// Стикеры интерфейса: свои рисунки в SVG. Собрать лист (цвет фона — black и white):
//   node tools/stickers/sheet.mjs black > black.html
//   firefox --headless --no-remote --profile временная-папка --window-size 768,512 --screenshot black.png file:///…/black.html
// то же для white, затем alpha.mjs рядом.
// Порядок клеток (6 в ряду) — как в перечислении `Sticker` (crates/game/src/stickers.rs).
const r = (x, y, w, h, c, q = 3) => `<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${q}" fill="${c}"/>`;
const o = (x, y, q, c) => `<circle cx="${x}" cy="${y}" r="${q}" fill="${c}"/>`;
const p = (d, c) => `<path d="${d}" fill="${c}"/>`;
const l = (d, c, w = 6) => `<path d="${d}" fill="none" stroke="${c}" stroke-width="${w}" stroke-linecap="round" stroke-linejoin="round"/>`;
const grid = (x, y, cols, rows, dx, dy, w, h, c) =>
  Array.from({ length: cols * rows }, (_, i) => r(x + (i % cols) * dx, y + Math.floor(i / cols) * dy, w, h, c, 1)).join('');
const text = (t, x, y, s, c) => `<text x="${x}" y="${y}" font-size="${s}" font-family="Arial" font-weight="900" text-anchor="middle" fill="${c}">${t}</text>`;
const grain = (x, y, a) => `<ellipse cx="${x}" cy="${y}" rx="6" ry="11" transform="rotate(${a} ${x} ${y})" fill="#f2b63c"/>`;
const wheel = (x, y) => o(x, y, 10, '#26313f') + o(x, y, 4, '#c9d3de');

const art = [
  // профили городов
  l('M50 92V34', '#b9812a') + grain(50, 16, 0) + [30, 48, 66].map(y => grain(37, y, -35) + grain(63, y, 35)).join(''),
  p('M8 90V48l22-14v14l22-14v14l22-14V90z', '#d5683f') + r(76, 14, 14, 76, '#8f4a35') + r(76, 22, 14, 7, '#f3e3c8', 0) +
    grid(17, 60, 3, 1, 19, 0, 11, 12, '#ffe08a') + o(70, 12, 7, '#cfd8e2') + o(58, 9, 5, '#cfd8e2'),
  l('M26 88L70 34', '#a9713d', 10) + p('M34 14C62 12 88 34 90 66 78 48 60 32 34 26z', '#8e9bab') + p('M10 90l12-18 14 6 6 12z', '#4a5563') + o(24, 82, 4, '#ffd257'),
  r(44, 70, 12, 24, '#8a5a34') + p('M50 6L74 40H26z', '#46a35f') + p('M50 24L82 60H18z', '#36894f') + p('M50 42L90 80H10z', '#286f40'),
  l('M50 28V86M30 40H70M14 60C16 78 32 88 50 88S84 78 86 60', '#2f7fc1', 9) + `<circle cx="50" cy="18" r="9" fill="none" stroke="#2f7fc1" stroke-width="7"/>` +
    p('M4 66L14 46 26 64z', '#2f7fc1') + p('M96 66L86 46 74 64z', '#2f7fc1'),
  o(76, 22, 15, '#ffd257') + p('M6 92C28 76 72 76 94 92z', '#f0cf8e') + l('M46 36L54 84', '#8a5a34', 5) +
    p('M8 50C14 20 46 8 80 34z', '#ef5b5b') + p('M26 45C28 28 38 21 44 20 48 24 52 30 54 39z', '#fff3e0'),
  r(12, 40, 30, 52, '#7e6bc9') + r(38, 10, 34, 82, '#a084ea') + r(68, 50, 22, 42, '#6a58b4') +
    grid(45, 19, 2, 5, 13, 13, 8, 7, '#ffe9a3') + grid(18, 49, 2, 3, 11, 13, 6, 7, '#ffe9a3') + grid(74, 58, 1, 2, 0, 14, 10, 6, '#ffe9a3'),
  // корпорации
  l('M50 10L26 90M50 10L74 90M41 40H59L31 68H69L41 40M31 68L74 90M69 68L26 90', '#556273', 5) + r(40, 4, 20, 12, '#e2574c') +
    p('M84 46C94 60 98 66 98 73a14 14 0 0 1-28 0C70 66 74 60 84 46z', '#1f2630') + o(80, 74, 3, '#8494a8'),
  p('M8 60L20 38H48L56 60z', '#aebccb') + p('M46 60L56 38H84L94 60z', '#93a4b6') + p('M26 88L38 64H66L78 88z', '#c4d0dc') +
    l('M28 45H42M64 45H78M46 71H60', '#eef4fa', 4),
  p('M10 48C10 24 34 18 50 18S90 24 90 48C90 58 84 60 82 60V88H18V60C16 60 10 58 10 48z', '#d99442') +
    p('M20 48C20 32 36 27 50 27S80 32 80 48C80 53 74 54 73 55V79H27V55C26 54 20 53 20 48z', '#f8dcA2') + l('M38 40L44 50M54 38L60 48', '#d99442', 4),
  p('M8 72V54L24 48 34 30H68L82 48 94 54V72z', '#e2574c') + p('M31 47L38 36H49V47z', '#cdeafa') + p('M54 36H65L74 47H54z', '#cdeafa') +
    wheel(28, 74) + wheel(74, 74) + o(90, 58, 4, '#ffe08a'),
  l('M30 30L66 8', '#556273', 5) + r(8, 30, 84, 56, '#2f9e8f', 9) + o(34, 58, 18, '#1d5c55') + o(34, 58, 11, '#7fd6c9') + o(34, 58, 4, '#1d5c55') +
    r(60, 42, 24, 12, '#fff3c9') + l('M74 42V54', '#e2574c', 3) + o(65, 70, 6, '#ffd257') + o(80, 70, 6, '#ffd257'),
  `<g transform="rotate(-40 50 50)">` + r(8, 32, 84, 36, '#f4f7fa', 18) + p('M26 32H50V68H26a18 18 0 0 1 0-36z', '#e2574c') + r(22, 38, 54, 6, '#ffffff99') + `</g>`,
  [[8, 64], [38, 64], [68, 64], [23, 44], [53, 44], [38, 24]].map(([x, y], i) => r(x, y, 27, 17, i % 2 ? '#c95a3b' : '#dd7450', 2)).join('') +
    r(8, 84, 87, 6, '#aab4c0', 1),
  l('M6 18H20L34 64H80', '#556273', 6) + p('M22 26H94L82 56H31z', '#3f8fd6') + l('M42 28L46 54M58 28V54M76 28L70 54', '#cfe6fa', 3) + wheel(40, 80) + wheel(74, 80),
  r(6, 26, 56, 48, '#f3f6f9', 4) + r(6, 44, 56, 8, '#f08c2e', 0) + p('M64 38H80L94 56V74H64z', '#f08c2e') + p('M69 43H78L87 55H69z', '#cdeafa') + wheel(26, 77) + wheel(76, 77),
  p('M50 8L94 34H6z', '#e8c069') + o(50, 25, 5, '#9b742c') + r(8, 36, 84, 7, '#caa04a', 1) +
    grid(15, 46, 4, 1, 19, 0, 12, 32, '#f3e6c4') + r(6, 80, 88, 11, '#caa04a', 2),
  // окна
  p('M50 6C28 6 16 22 16 38 16 62 50 94 50 94S84 62 84 38C84 22 72 6 50 6z', '#e2574c') + o(50, 38, 21, '#fff') + r(38, 34, 11, 18, '#3f8fd6', 1) + r(51, 25, 11, 27, '#2b6ca8', 1),
  r(8, 8, 84, 84, '#1c3450', 10) + r(20, 58, 11, 22, '#e2574c', 2) + r(38, 46, 11, 34, '#5fc27e', 2) + r(56, 52, 11, 28, '#e2574c', 2) + r(74, 32, 11, 48, '#5fc27e', 2) +
    l('M18 46L40 30 58 38 82 18', '#ffd257', 5),
  l('M36 28V18H64V28', '#6b4423', 7) + r(8, 28, 84, 58, '#a56a35', 8) + r(8, 50, 84, 7, '#6b4423', 0) + r(42, 45, 16, 17, '#ffd257'),
  r(16, 8, 66, 80, '#fbf1d3', 5) + l('M28 26H70M28 40H70M28 54H52', '#b59a5a', 5) + p('M58 70L52 96 66 88 80 96 74 70z', '#3f8fd6') + o(66, 66, 15, '#e2574c') + text('%', 66, 73, 19, '#fff'),
  o(50, 50, 42, '#e0a52f') + o(50, 50, 33, '#ffd257') + l('M50 28V72M34 44L50 28 66 44', '#2f8f55', 0) + p('M30 46L46 26V46z', '#2f8f55') + p('M70 54L54 74V54z', '#d3473e') + l('M39 44V64M61 56V36', '#8a6414', 6),
  r(20, 14, 60, 78, '#4f7fb5', 4) + r(20, 14, 60, 12, '#e8c069', 4) + grid(29, 34, 3, 3, 16, 14, 10, 8, '#e6f3ff') + r(42, 76, 16, 16, '#26313f', 1),
  p('M34 10H66L58 26H42z', '#a56a35') + p('M42 26H58C84 42 92 62 88 78 85 90 74 92 50 92S15 90 12 78C8 62 16 42 42 26z', '#c58443') + r(38, 24, 24, 6, '#ffd257') + text('$', 50, 77, 42, '#fff1c4'),
];
const cells = art.map((a, i) => `<g transform="translate(${(i % 6) * 128 + 16} ${Math.floor(i / 6) * 128 + 14}) scale(.96)" filter="url(#s)">${a}</g>`);
console.log(`<!doctype html><meta charset="utf-8"><style>body{margin:0;background:${process.argv[2] ?? "white"}}svg{display:block}</style>
<svg width="768" height="512" xmlns="http://www.w3.org/2000/svg"><filter id="s" x="-20%" y="-20%" width="140%" height="140%">
<feMorphology in="SourceAlpha" operator="dilate" radius="4.5" result="d"/><feGaussianBlur in="d" stdDeviation="1.2" result="b"/>
<feComponentTransfer in="b" result="e"><feFuncA type="linear" slope="4" intercept="-1.5"/></feComponentTransfer>
<feFlood flood-color="#fff"/><feComposite in2="e" operator="in" result="w"/>
<feDropShadow in="w" dx="0" dy="3" stdDeviation="2" flood-color="#000" flood-opacity=".45" result="ws"/>
<feMerge><feMergeNode in="ws"/><feMergeNode in="SourceGraphic"/></feMerge></filter>${cells.join('\n')}</svg>`);
