// Node 22 + Playwright. The game ships with rasterized exports, no browser required.
const fs = require('node:fs'),
  path = require('node:path');
const { chromium } = require('playwright');
process.chdir(path.join(__dirname, '../..'));
const colors = {
  ice: '#9ddfec',
  white: '#fff0d6',
  gold: '#ffcf62',
  sun: '#ff9344',
  red: '#e55a41',
  navy: '#163955',
  teal: '#319b99',
  blue: '#418ac6',
  green: '#79b856',
  wood: '#b3683b',
  brown: '#78402a',
  ink: '#162539',
  silver: '#97abbc',
  dark: '#374752',
};
const color = (c) => (c.startsWith('@') ? 'url(#' + c.slice(1) + ')' : colors[c] || c);
const P = (d, c) => '<path d="' + d + '" fill="' + color(c) + '"/>';
const L = (d, c, w = 5) =>
  '<path d="' +
  d +
  '" fill="none" stroke="' +
  color(c) +
  '" stroke-width="' +
  w +
  '" stroke-linecap="round" stroke-linejoin="round"/>';
const R = (x, y, w, h, c, r = 5) =>
  '<rect x="' +
  x +
  '" y="' +
  y +
  '" width="' +
  w +
  '" height="' +
  h +
  '" rx="' +
  r +
  '" fill="' +
  color(c) +
  '"/>';
const E = (x, y, w, h, c) =>
  '<ellipse cx="' + x + '" cy="' + y + '" rx="' + w + '" ry="' + h + '" fill="' + color(c) + '"/>';
const G = (shape, x = 0, y = 0, a = 0, s = 1) =>
  '<g transform="translate(' + x + ' ' + y + ') rotate(' + a + ') scale(' + s + ')">' + shape + '</g>';
const repeat = (n, f) => Array.from({ length: n }, (_, i) => f(i)).join('');
const gradient = (id, a, b) =>
  '<linearGradient id="' +
  id +
  '" x1="0" x2="0.6" y2="1"><stop stop-color="' +
  color(a) +
  '"/><stop offset="1" stop-color="' +
  color(b) +
  '"/></linearGradient>';
const palette =
  gradient('metal', 'white', 'silver') +
  gradient('honey', '#fff1a1', 'sun') +
  gradient('aqua', 'ice', 'blue') +
  gradient('night', 'teal', 'navy') +
  gradient('copper', 'sun', 'brown') +
  gradient('coal', '#616678', 'ink');
const sprig = G(
  L('M0 104Q-6-20 3-108', 'gold', 4) +
    repeat(6, (i) =>
      G(P('M0 1Q-33-3-32-40Q-3-31 0 1', '@honey') + P('M0 12Q4-19 32-29Q32 5 0 12', 'gold'), 0, 10 - i * 20),
    ) +
    E(2, -123, 8, 27, '@honey'),
);
const sack = (c, symbol) =>
  P('M-97 81Q-113 49-61-25L-42-72L-60-110Q-27-101-17-116Q13-99 50-113L37-74Q115 45 98 88Q70 125-66 109Z', c) +
  P('M-50-70L45-70L52-55H-53Z', 'wood') +
  L('M26-62q67-32 32 6l22 35', 'brown', 5) +
  E(0, 26, 59, 57, 'navy') +
  G(symbol, 0, 34, 0, 0.38);
const pile = (a, b, c) =>
  repeat(5, (i) =>
    G(
      P('M-53 30L-61-4L-24-40L22-43L54-21L66 10L42 38Z', a) +
        P('M-61-4L-24-40L22-43L-7 6Z', b) +
        P('M22-43L54-21L66 10L-7 6Z', c) +
        P('M-7 6L66 10L42 38Z', '@coal'),
      [-113, -56, 68, 121, 8][i],
      [51, -13, -20, 53, 45][i],
      i * 17 - 31,
      [0.82, 1.3, 1.2, 0.8, 1.52][i],
    ),
  );
const bar = (c, d) =>
  P('M-103 21L-92-13L34-55L101-42L110-9L-20 37Z', d) +
  P('M-92-13L34-55L101-42L-22 1Z', c) +
  P('M-103 21L-92-13L-22 1L-20 37Z', c) +
  L('M-90-13L-22 1L99-42', 'white', 2);
const bars = (a, b) => G(bar(a, b), -76, 46) + G(bar(a, b), 74, 74) + G(bar(a, b), 0, -18);
const twigs =
  G(sprig, -42, 0, -34, 0.98) +
  G(sprig, 28, -4, 12, 1.1) +
  G(sprig, 7, 20, -9, 1.13) +
  L('M-30 54l70 5M-26 65l65 4', 'wood', 7);
const bottle = (fill, mark) =>
  P(
    'M-29-98H29V-52Q29-40 52-23Q61-15 61 3V98Q58 111 45 111H-48Q-61 111-61 98V3Q-61-13-50-24Q-29-40-29-52Z',
    fill,
  ) +
  R(-35, -111, 70, 22, 'red') +
  R(-61, 1, 122, 79, 'white') +
  G(mark, 0, 41, 0, 0.65) +
  L('M-19-79V-52Q-17-42-36-25', 'white', 6);
const drop = P('M0-47Q-66 34-3 40Q65 40 0-47', '@aqua');
const bag = (c, mark) =>
  P('M-85-116L78-116L68-87L82 89L91 112H-90L-75 87L-72-90Z', c) +
  L('M-72-104H69M-70 102H74', 'navy', 4) +
  E(0, 0, 63, 68, 'white') +
  G(mark, 0, 2, 0, 0.85);
const bean = E(0, 0, 45, 63, '@copper') + L('M8-57C-40-5 33 15-7 58', 'brown', 8);
const beans = repeat(6, (i) =>
  G(bean, [-110, -61, 40, 98, -24, 50][i], [39, -34, -55, 16, 50, 70][i], 30 + i * 37, 0.86),
);
const fruit = (c) =>
  E(-20, 4, 51, 61, c) +
  E(22, 4, 49, 61, c) +
  P('M0-51Q8-103 67-79Q53-46 0-51', 'green') +
  L('M0-39Q-1-61-13-79', 'wood', 7) +
  P('M-49-5Q-47-39-26-35Q-44-17-49-5', 'white');
const group = (obj) => G(obj, -91, 22, -18, 0.94) + G(obj, 65, -21, 16, 1.14) + G(obj, 5, 44, -4, 1.1);
const grain = (a, b) => E(0, 0, 53, 47, a) + E(-15, -20, 21, 8, b);
const medical = R(-13, -44, 26, 88, 'red') + R(-44, -13, 88, 26, 'red');
const tire =
  E(0, 0, 80, 86, 'ink') +
  E(-10, -3, 73, 81, '@coal') +
  E(-10, -3, 51, 56, 'ink') +
  E(-10, -3, 35, 40, 'silver') +
  E(-10, -3, 21, 26, 'navy') +
  repeat(16, (i) => G(R(-13, -80, 21, 6, 'dark'), -10, -3, i * 22.5));
const screen = (w, h, c) =>
  R(-w / 2, -h / 2, w, h, 'ink', 12) +
  R(-w / 2 + 9, -h / 2 + 9, w - 18, h - 18, c, 6) +
  P(
    'M' +
      -w * 0.44 +
      ' ' +
      h * 0.37 +
      'l' +
      w * 0.31 +
      ' ' +
      -h * 0.8 +
      'h' +
      w * 0.14 +
      'l' +
      -w * 0.31 +
      ' ' +
      h * 0.8 +
      'Z',
    '#ffffff55',
  );
const car = (type, c) =>
  R(-166, 7, 330, 61, c, 15) +
  (type == 0
    ? P('M-132 11L-67-55H41L127 11Z', c) + P('M-113 6L-63-43H-22V6ZM-10 6V-43H40L97 6Z', '@aqua')
    : R(-164, -83, 209, 130, type == 2 ? '@metal' : c, 12) +
      P('M51 5V-63H106L150 11Z', c) +
      P('M60 1V-54H100L129 1Z', '@aqua')) +
  R(123, 24, 37, 13, 'gold') +
  R(-167, 22, 24, 19, 'red') +
  G(tire, 97, 67, 0, 0.46) +
  G(tire, -98, 67, 0, 0.46);
const cloth = (c) =>
  G(R(-120, -46, 244, 102, c, 25) + L('M-104 27H94Q119 23 101 0', 'white', 4), 0, 56) +
  G(R(-129, -50, 255, 107, c, 30) + L('M-100 34H94Q119 30 108 7', 'ice', 4), 11, -35, -5);
const leaf =
  L('M-41 100L35-103', 'green', 6) +
  repeat(4, (i) =>
    G(
      P('M0 0Q-50 16-71-44Q-11-40 0 0', 'green') + P('M4-6Q25-65 78-43Q50 7 4-6', '#bada66'),
      i * 16 - 28,
      49 - i * 42,
    ),
  );
const wood =
  R(-117, -31, 224, 62, '@copper') +
  E(-113, 0, 30, 32, '@honey') +
  E(-113, 0, 17, 20, 'wood') +
  L('M-57-16H80M-12 1H97', 'wood', 4);
const stockLogo =
  R(-99, 25, 43, 73, '@night') +
  R(-32, -18, 43, 116, '@aqua') +
  R(35, -60, 43, 158, '@honey') +
  L('M-120-19L-63-64L-11-52L97-112M60-109L97-112L94-78', 'gold', 10);
const tower = (v, c) =>
  R(-38, -v, 76, v, c, 3) +
  repeat(
    Math.floor(v / 28) - 1,
    (i) =>
      R(-28, -v + 14 + i * 28, 13, 15, 'gold') +
      R(-5, -v + 14 + i * 28, 13, 15, 'ice') +
      R(17, -v + 14 + i * 28, 13, 15, 'gold'),
  );
const city =
  G(tower(163, 'blue'), -116, 98) +
  G(tower(222, '@night'), -37, 98) +
  G(tower(133, 'teal'), 42, 98) +
  G(tower(189, '@aqua'), 121, 98);
const docs =
  R(-85, -103, 170, 217, 'white', 11) +
  R(-68, -80, 133, 18, 'navy') +
  repeat(5, (i) => R(-67, -37 + i * 27, i % 2 ? 77 : 134, 9, 'silver'));
const book = G(docs, 28, -8, 9) + G(docs, -22, 5, -11);
const cog =
  repeat(10, (i) => G(R(-17, -108, 34, 52, 'silver'), 0, 0, i * 36)) +
  E(0, 0, 88, 88, '@metal') +
  E(0, 0, 53, 53, 'dark') +
  E(0, 0, 35, 35, '@metal');
const bank =
  P('M-162-48L0-132L162-48Z', '@honey') +
  R(-143, -42, 286, 15, 'white') +
  repeat(5, (i) => R(-129 + 58 * i, -20, 28, 93, '@metal')) +
  R(-143, 79, 286, 16, 'gold') +
  R(-161, 101, 322, 14, 'white');
const shop =
  R(-124, -67, 248, 161, 'teal') +
  R(-111, -19, 134, 103, '@honey') +
  R(36, -19, 68, 109, '@night') +
  repeat(7, (i) => R(-141 + 40 * i, -98, 41, 87, i % 2 ? 'white' : 'red', 7)) +
  R(-137, 89, 274, 14, 'navy');
const keys = {
  business: shop,
  property: city,
  city: G(city, -20, 0, 0, 0.85) + G(leaf, 124, 38, 14, 0.7),
  bank,
  stocks: stockLogo,
  company:
    R(-137, -65, 275, 171, '@copper', 15) +
    L('M-44-64V-100H44V-64M-135 6H135', 'gold', 11) +
    R(-19, -12, 38, 43, '@honey'),
  news: book,
  report: G(docs, -72, -5, -7) + G(stockLogo, 56, 30, 0, 0.86),
  wheat: twigs,
  cotton: G(leaf, 0, 24) + group(grain('white', 'ice')),
  timber: G(wood, 0, 53, -12) + G(wood, -20, -9, -12) + G(wood, 3, -75, -12),
  gold: bars('@honey', 'sun'),
  iron: pile('wood', 'silver', 'dark'),
  coal: pile('ink', 'dark', '@coal'),
  milk: bottle('@metal', drop),
  flour: G(sack('white', sprig), -23, -8) + G(sprig, 77, 35, 38, 0.8),
  fabric: cloth('teal'),
  planks: bars('sun', 'wood'),
  steel: bars('@metal', 'dark'),
  tshirt:
    P('M-44-103Q0-58 44-103L129-53L92 3L65-15V114H-65V-15L-92 3L-129-53Z', '@aqua') +
    L('M-42-96Q0-48 42-96', 'white', 6),
  ring: G(
    E(0, 11, 82, 88, '@honey') +
      E(0, 11, 62, 66, 'brown') +
      P('M-59-82L-27-119H29L59-82L0-17Z', '@aqua') +
      L('M-56-82H56M-26-117L-12-82L0-24L17-82L31-117', 'white', 4),
    0,
    0,
    14,
  ),
  furniture:
    R(-103, -106, 206, 177, '@night', 45) +
    R(-132, -34, 57, 132, 'teal', 23) +
    R(75, -34, 57, 132, 'teal', 23) +
    R(-78, 19, 156, 63, '@aqua', 19) +
    R(-114, 90, 27, 27, 'wood') +
    R(87, 90, 27, 27, 'wood'),
  tools:
    G(R(-16, -76, 32, 197, 'wood') + R(-77, -94, 154, 51, '@metal'), 0, 0, 36) +
    G(
      L('M0 106V-87', 'silver', 24) + P('M-17-124V-79H17V-124Q72-64 0-35Q-70-64-17-124', '@metal'),
      0,
      0,
      -38,
    ),
  sand: pile('sun', 'white', 'gold'),
  clay: pile('wood', 'red', 'brown'),
  limestone: pile('silver', 'white', '@metal'),
  brick: bars('red', 'brown'),
  tiles: repeat(5, (i) => G(R(-41, -69, 82, 138, i % 2 ? 'red' : '@copper', 23), i * 55 - 112, 10, -19)),
  cement: sack('silver', tower(96, 'gold')),
  concrete: bars('silver', 'dark') + G(cog, 81, 68, 0, 0.49),
  glass: repeat(3, (i) => G(screen(170, 156, '@aqua'), -65 + i * 66, 30 - i * 30, 8)),
  copperOre: pile('teal', 'sun', 'wood'),
  copper: bars('@copper', 'brown'),
  silicon: pile('silver', 'ice', 'navy'),
  wafer:
    E(0, 0, 120, 120, '@night') +
    repeat(9, (i) => R(-74, -78 + i * 18, 149, 3, 'ice') + R(-74 + i * 18, -78, 3, 152, 'ice')),
  chip:
    repeat(7, (i) => R(-56 + i * 18, -97, 7, 194, 'gold') + R(-97, -56 + i * 18, 194, 7, 'gold')) +
    R(-79, -79, 158, 158, '@night') +
    R(-48, -48, 96, 96, '@metal'),
  phone: G(screen(123, 232, '@night') + R(-23, -104, 46, 9, 'ink'), 0, 0, 16),
  computer:
    G(screen(229, 154, '@aqua') + R(-11, 77, 22, 29, 'silver') + R(-67, 102, 134, 11, 'silver'), -52, 0) +
    R(77, -99, 91, 210, 'ink') +
    R(90, -72, 67, 8, 'teal') +
    E(122, -22, 15, 15, 'gold'),
  herbs: G(leaf, 0, 0, 25) + G(leaf, -64, 24, -42),
  chemicals: group(G(bottle('teal', drop), 0, 0, 0, 0.7)),
  drugs:
    G(R(-69, -74, 138, 178, 'white', 21) + R(-58, -112, 116, 46, 'blue') + medical, -12, 7) +
    G(R(-64, -23, 128, 46, 'white', 22) + R(-66, -23, 69, 46, 'red', 21), 84, 84, -35),
  medequip: R(-80, -118, 160, 47, '@metal') + R(-144, -83, 288, 181, 'white', 24) + medical,
  sugarbeet: G(leaf, 0, -52, 0, 0.82) + P('M-71-12Q0-46 71-12Q67 54 0 117Q-67 54-71-12', 'red'),
  sunflower:
    repeat(15, (i) => G(E(0, -75, 19, 49, '@honey'), 0, 0, i * 24)) +
    E(0, 0, 61, 61, 'brown') +
    E(0, 0, 42, 42, 'wood'),
  potato: group(grain('wood', 'gold')),
  fruit: group(fruit('red')),
  coffee: beans,
  cattle:
    P('M-60-21Q-142 8-122-92Q-94-50-57-58L57-58Q94-50 122-92Q142 8 60-21', 'gold') +
    R(-81, -77, 162, 168, 'white', 59) +
    E(-44, -26, 36, 48, 'brown') +
    E(-36, -16, 8, 11, 'ink') +
    E(36, -16, 8, 11, 'ink') +
    E(0, 63, 79, 51, '#ec9c83') +
    E(-24, 63, 8, 10, 'brown') +
    E(24, 63, 8, 10, 'brown'),
  eggs: group(E(0, 0, 45, 71, '@metal')),
  sugar: sack('ice', R(-38, -38, 76, 76, 'white')),
  sunoil: bottle('gold', E(0, 0, 43, 43, 'sun')),
  pasta:
    repeat(18, (i) => G(R(-6, -108, 12, 216, i % 2 ? 'gold' : 'sun'), -74 + 9 * i, 3, i - 9)) +
    R(-78, -21, 156, 81, 'red') +
    G(sprig, 0, 24, 0, 0.38),
  crisps: bag('red', G(grain('gold', 'sun'), 0, 0, 31)),
  coffeepack: bag('wood', bean),
  cheese:
    P('M-134 17L-74-85Q48-106 131-32V76L-134 100Z', '@honey') +
    P('M-134 17L131-32V76L-134 100Z', 'gold') +
    E(-67, 53, 20, 17, 'sun') +
    E(57, 21, 27, 23, 'sun') +
    E(-6, -39, 22, 11, 'sun'),
  butter: G(bar('white', 'gold'), 0, 0, 0, 1.35),
  meat: G(
    E(0, 0, 138, 76, 'white') +
      E(0, 0, 123, 65, 'red') +
      E(-59, -7, 26, 28, 'white') +
      L('M4-36Q11 19 85 36', 'white', 11),
    0,
    0,
    -22,
  ),
  sausage: G(
    R(-139, -56, 270, 112, '@copper', 54) +
      E(-94, 0, 50, 55, 'red') +
      E(-95, -20, 8, 7, 'white') +
      E(-71, 7, 7, 9, 'white') +
      E(-110, 22, 9, 7, 'white'),
    0,
    0,
    -19,
  ),
  leather: cloth('brown'),
  candy: G(
    P('M-147-65L0 0L147-65V65L0 0L-147 65Z', 'gold') +
      R(-70, -69, 140, 138, 'red', 45) +
      L('M-37-58L8 58M6-58L51 58', 'white', 15),
    0,
    0,
    -19,
  ),
  juice: bottle('sun', G(fruit('red'), 0, 0, 0, 0.73)),
  soda:
    R(-69, -110, 138, 220, 'red', 23) +
    L('M-49-101h98M-49 102h98', 'silver', 12) +
    L('M-53 26Q6-61 56-31', 'white', 21),
  jeans: P('M-80-105H80L116 104H26L0-13L-26 104H-116Z', '@aqua') + L('M-76-80H76M0-80V-38', 'navy', 6),
  shoes: group(G(P('M-60-43H-15Q-6 6 70 13V45H-62Z', 'red') + R(-66, 31, 143, 17, 'white'), 0, 0, -7, 0.88)),
  crude:
    R(-79, -102, 158, 205, '@coal', 12) +
    repeat(3, (i) => R(-86, -90 + 86 * i, 172, 11, 'silver')) +
    E(0, 2, 54, 54, 'gold') +
    drop,
  plastic: group(R(-41, -59, 82, 118, '@aqua', 18)),
  toys:
    G(cog, 0, 24, 0, 0.67) +
    E(0, -15, 77, 74, 'wood') +
    E(-66, -72, 28, 28, 'wood') +
    E(66, -72, 28, 28, 'wood') +
    E(-25, -26, 8, 10, 'ink') +
    E(25, -26, 8, 10, 'ink') +
    E(0, 10, 22, 18, 'gold'),
  battery:
    R(-125, -78, 250, 176, 'dark') +
    R(-98, -103, 53, 29, 'red') +
    R(45, -103, 53, 29, 'blue') +
    P('M26-66L-45 22H-8L-32 89L50-10H7Z', 'gold'),
  tv: screen(345, 194, '@night') + L('M-92 96l-32 23M92 96l32 23', 'ink', 12),
  laptop: screen(246, 157, '@aqua') + P('M-122 76H122L161 110H-161Z', '@metal'),
  console:
    P(
      'M-118 98Q-156 94-111-46Q-95-102-38-66H38Q95-102 111-46Q156 94 118 98Q84 117 50 43H-50Q-84 117-118 98',
      'white',
    ) +
    G(medical, -65, -8, 0, 0.62) +
    E(67, 2, 12, 12, 'teal') +
    E(91, -20, 12, 12, 'red'),
  appliance:
    R(-99, -115, 198, 230, '@metal') +
    E(0, 18, 72, 72, 'ink') +
    E(0, 18, 55, 55, '@night') +
    R(-82, -94, 79, 19, 'navy') +
    E(71, -86, 14, 14, 'white'),
  fuel:
    R(-87, -96, 144, 181, 'red') +
    R(-64, -76, 96, 57, 'white') +
    R(-104, 84, 183, 22, 'dark') +
    L('M53-43Q102-52 95 29Q96 84 130 60V-68H111', 'ink', 13),
  rubber: pile('dark', 'ink', '@coal'),
  tires: G(tire, -61, 21, -12) + G(tire, 55, -11, 16, 1.14),
  engine: cog + G(cog, 107, 48, 0, 0.58),
  car: car(0, 'red'),
  van: car(1, 'teal'),
  truck: car(2, 'sun'),
};

const base = fs.readFileSync('docs/design/bread.svg', 'utf8');
const bread = base
  .split('<g transform="translate(0 80)">')[1]
  .split('<path d="M0 80h1200')[0]
  .trim()
  .slice(0, -4);
const defs = bread.split('<g clip-path="url(#picture)">')[0];
const finish = bread.slice(bread.indexOf('<rect id="grey-tint"'));
if (!finish.includes('opacity=".75"')) throw Error('Check grey tint');
function card(name) {
  const scene =
    defs +
    '<defs>' +
    palette +
    '</defs><g><rect width="1200" height="390" fill="url(#wall)"/>' +
    E(875, 182, 503, 330, '@halo') +
    P('M0 275L1200 223V390H0Z', 'wood') +
    E(875, 310, 280, 56, '@soft') +
    G(keys[name], 880, 185, 0, 1.22) +
    finish;
  return (
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1200 390"><defs><clipPath id="picture"><rect width="1200" height="390"/></clipPath></defs>' +
    (name === 'bread' ? bread : scene) +
    '</svg>'
  );
}
const icons = {
  business: 'M3 29V12h26v17ZM2 12l4-9h20l4 9M9 12V8m7 4V8m7 4V8M7 17h8v7H7zm13 12V17h5v12',
  property: 'M2 29h28M5 28V10h8v18m1-22h12v22M18 11h3m-3 6h3m-3 6h3M9 16v2',
  city: 'M2 8l9-4 10 4 9-4v21l-9 4-10-4-9 4ZM11 4v21m10-17v21',
  news: 'M5 4h24v22q0 4-4 4H6q-4 0-4-4V10h4v16M11 9h13M11 14h13M11 19h5v6h-5zm10 0h3m-3 5h3',
  report: 'M4 4v24h25M10 22v-6m7 6V9m7 13V4',
  bank: 'M2 11L16 3l14 8ZM6 15v9m7-9v9m6-9v9m7-9v9M3 28h26',
  stocks: 'M3 27h26M3 21l10-11 6 5 10-11M19 4h10v9',
  company: 'M3 10h26v18H3zM11 9V4h10v5M3 17q13 6 26 0M16 17v5',
};
(async () => {
  const browser = await chromium.launch({ executablePath: process.env.CHROMIUM, args: ['--no-sandbox'] });
  try {
    const page = await browser.newPage();
    const names = [
      ...fs
        .readFileSync('crates/core/src/products.rs', 'utf8')
        .split('pub enum Product: ProductDef')[1]
        .split('\n    }')[0]
        .matchAll(/= "(\w+)" =>/g),
    ].map((m) => m[1]);
    if (!names.includes('bread') || names.some((key) => key !== 'bread' && !keys[key]))
      throw Error('Product list incomplete');
    for (const [folder, content] of [
      ['icons', icons],
      ['cards', { bread: 1, ...keys }],
    ]) {
      fs.mkdirSync('assets/ui/' + folder, { recursive: true });
      const icon = folder === 'icons';
      await page.setViewportSize(icon ? { width: 72, height: 72 } : { width: 1200, height: 390 });
      for (const [name, mark] of Object.entries(content)) {
        const svg = icon
          ? '<svg viewBox="0 0 32 32" fill="none" stroke="#ffcf71" stroke-width="2.25" stroke-linejoin="round" stroke-linecap="round"><path d="' +
            mark +
            '"/></svg>'
          : card(name);
        await page.setContent('<style>body{margin:0}svg{display:block}</style>' + svg);
        await page.screenshot({ path: 'assets/ui/' + folder + '/' + name + '.png', omitBackground: icon });
      }
      console.log(folder, Object.keys(content).length);
    }
  } finally {
    await browser.close();
  }
})();
