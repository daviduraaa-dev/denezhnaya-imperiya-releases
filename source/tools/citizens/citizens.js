// Portable city prototype catalogue. Run it directly in the atlas or require it in Node.
const Citizens = (() => {
  const roles = [
    ['citizen', 'Горожане', 'На улице', ['street'], 'Повседневная одежда'],
    ['lumberjack', 'Лесоруб', 'Лесозаготовка', ['logging'], 'Вязаная шапка и рубашка в клетку'],
    ['farmer', 'Фермер', 'Сельское хозяйство', ['crop', 'livestock'], 'Соломенная шляпа и нагрудник'],
    ['miner', 'Шахтёр', 'Добыча', ['mining', 'quarrying'], 'Каска с фонарём и защитные полосы'],
    ['factory', 'Рабочий завода', 'Производство', ['manufacture'], 'Каска и сигнальный жилет'],
    ['loader', 'Грузчик', 'Склад', ['purchase', 'sales'], 'Кепка и светоотражающие полосы'],
    ['cashier', 'Кассир', 'Торговля', ['retail'], 'Фартук с карманом и бейдж'],
    [
      'office',
      'Офисный сотрудник',
      'Офис и банк',
      ['advertise', 'bankdep', 'banklend', 'bankmort'],
      'Рубашка с галстуком и пояс',
    ],
    ['scientist', 'Учёный', 'Лаборатория', ['research'], 'Белый халат и защитные очки'],
    ['driver', 'Водитель', 'Транспорт', ['fleet'], 'Кепка и куртка на молнии'],
  ].map(([id, label, sector, jobs, gear], n) => ({
    id,
    label,
    sector,
    jobs,
    gear,
    n,
    count: n ? 20 : 200,
  }));
  const jobs = {
    street: ['Город', 'Прогулка', 'Без инструмента'],
    logging: ['Лесозаготовка', 'Рубка леса', 'Топор'],
    crop: ['Посевы', 'Работа в поле', 'Мотыга'],
    livestock: ['Скотный двор', 'Уход за скотом', 'Ведро с кормом'],
    mining: ['Добыча', 'Работа в забое', 'Кирка'],
    quarrying: ['Карьер', 'Работа в карьере', 'Лопата'],
    manufacture: ['Производство', 'Ручная сборка', 'Гаечный ключ'],
    purchase: ['Закупка', 'Разгрузка фуры', 'Коробка с маркировкой'],
    sales: ['Оптовый сбыт', 'Погрузка опта', 'Реечный ящик'],
    retail: ['Торговый зал', 'Работа за кассой', 'Сканер'],
    advertise: ['Реклама', 'Раздача листовок', 'Пачка листовок'],
    bankdep: ['Вклады', 'Обслуживание вкладчиков', 'Сберкнижка'],
    banklend: ['Кредиты бизнесу', 'Проверка заёмщиков', 'Папка с договором'],
    bankmort: ['Ипотека', 'Оценка квартир', 'План квартиры'],
    research: ['Исследования', 'Опыты в лаборатории', 'Колба'],
    fleet: ['Автопарк', 'Погрузка машин', 'Ключ для колёс'],
  };
  const skin = ['#f4c29a', '#c17f54', '#8e5642', '#f0b18a', '#d1976d', '#6f4132', '#e4a170', '#a66846'];
  const hairs = [
    '#342630',
    '#6d3923',
    '#251f26',
    '#c07738',
    '#462c26',
    '#daa858',
    '#242a32',
    '#9f4727',
  ];
  const cuts = ['Пробор', 'Каре', 'Завитки', 'Пучок', 'Чёлка', 'Короткая', 'Хвост', 'Волны'];
  const coats = [
    'Ветровка',
    'Джемпер',
    'Куртка',
    'Поло',
    'Худи',
    'Пальто',
    'Свитер в полоску',
    'Жилет',
    'Кардиган',
    'Джинсовка',
  ];
  const colors = [
    '#276c87',
    '#c8573c',
    '#d59c30',
    '#347e68',
    '#464583',
    '#af5553',
    '#3b5370',
    '#4c8b97',
    '#995e80',
    '#45694d',
    '#a56743',
    '#4267a3',
  ];
  const pants = ['#29364c', '#344854', '#444358', '#615044', '#395275', '#324741', '#4b3942'];
  const uniforms = [
    null,
    ['#bd443a', '#246e60', '#426498', '#96383d'],
    ['#367893', '#347969', '#536798', '#365a6a'],
    ['#364851', '#364563', '#574a42', '#325654'],
    ['#ee7935', '#e7a629', '#eb6336', '#dfb336'],
    ['#df9e2c', '#ce653c', '#e49b32', '#69a27b'],
    ['#298069', '#ac4040', '#387695', '#754362'],
    ['#e7eff2', '#accfdf', '#f7ece1', '#c6cbdf'],
    ['#eff5f5', '#eff7fb', '#eeeef5', '#f7f4ed'],
    ['#2e537f', '#883e3f', '#3b5953', '#424453'],
  ];
  const shapes = ['Стройный', 'Средний', 'Крепкий', 'Высокий', 'Коренастый'];
  const bodies = [
    [0.89, 174],
    [1, 169],
    [1.11, 180],
    [0.97, 191],
    [1.16, 162],
  ];

  function look(role, index) {
    if (!Number.isInteger(index) || index < 0 || index >= role.count)
      throw Error('Индекс за пределами каталога');
    const r = role.n,
      i = index,
      n = r * 211 + i,
      s = (i + (r ? 0 : Math.floor(i / 5))) % 5,
      band = Math.floor(i / 5) % 4;
    let seed = (n + 1) * 14393;
    const choose = (l) => {
      seed = (Math.imul(1664525, seed) + 1013904223) >>> 0;
      return l[seed % l.length];
    };
    const kid = r === 0 && i % 5 === 4,
      elder = r === 0 && i % 10 === 3;
    const cut = (3 * i + Math.floor(i / 10) + r) % 8;
    const style = ((i % 10) + Math.floor(i / 10) * 3) % 10;
    const hair = elder
      ? choose(['#9c948c', '#e7ded2', '#b5b0ac'])
      : hairs[(n * 5 + Math.floor(i / 8)) % 8];
    const hat =
      ['', 'beanie', 'straw', 'helmet', 'helmet', 'cap', '', '', '', 'cap'][r] ||
      (!r && [2, 7].includes(style) && cut !== 3 ? 'cap' : '');
    const shirt = r ? uniforms[r][band] : colors[(n * 7 + Math.floor(i / 10)) % colors.length];
    const accent = r
      ? ['#ce5549', '#276598', '#da9331', '#268173'][band]
      : colors[(n * 7 + 5 + Math.floor(i / 10)) % colors.length];
    const carry = !r && (kid || style === 4 || style === 9 || i % 7 === 1);
    const cm = kid
      ? 116 + ((Math.floor(i / 5) * 7) % 28)
      : bodies[s][1] + ((Math.floor(n / 5) * 3 + n) % 7) - 3;
    const beard = (!kid && [0, 5].includes(cut) && n % 4 < 2) || (r === 1 && i % 3 === 0);
    const glasses = r === 8 || elder || (![3, 4].includes(r) && n % 6 === 2);
    const features = [
      carry ? 'Рюкзак' : '',
      glasses ? (r === 8 ? 'Защитные очки' : 'Очки') : '',
      beard ? 'Борода' : '',
      !r && hat ? 'Кепка' : '',
    ].filter(Boolean);
    return {
      id: (r ? role.id : 'city') + '-' + String(i + 1).padStart(3, '0'),
      role: role.id,
      number: i + 1,
      age: kid ? 'Ребёнок' : elder ? 'Старший возраст' : 'Взрослый',
      cm,
      build: kid ? 'Детский' : shapes[s],
      width: kid ? 0.92 : bodies[s][0],
      cut: hat ? [0, 5, 1, 4][(i + band) % 4] : cut,
      hair,
      skin: skin[(n + Math.floor(i / 5) * 2 + r * 2) % 8],
      shirt,
      accent,
      trousers: pants[(3 * n + band) % pants.length],
      hat,
      beard,
      glasses,
      carry,
      style,
      outfit: r ? role.gear : coats[style],
      features,
      jobs: role.jobs,
    };
  }
  function catalogue() {
    return roles.flatMap((r) => Array.from({ length: r.count }, (_, i) => look(r, i)));
  }
  const add = (a, b) => a.map((v, i) => v + b[i]),
    sub = (a, b) => a.map((v, i) => v - b[i]);
  const mul = (a, s) => a.map((v) => v * s),
    cross = ([x, y, z], [u, v, w]) => [y * w - z * v, z * u - x * w, x * v - y * u];
  const norm = (a) => mul(a, 1 / (Math.hypot(...a) || 1));
  const hex = (c) => [1, 3, 5].map((k) => parseInt(c.slice(k, k + 2), 16));
  const shade = (c, s) =>
    '#' +
    hex(c)
      .map((v) =>
        Math.min(255, Math.round(v * s))
          .toString(16)
          .padStart(2, '0'),
      )
      .join('');
  const ID = [
    [1, 0, 0],
    [0, 1, 0],
    [0, 0, 1],
  ];
  function model(p, job = p.jobs[0]) {
    if (!p.jobs.includes(job)) throw Error('Неверный вид работы');
    const nodes = [];
    let part;
    function group(name, parent, pivot) {
      if (nodes.some((x) => x.name === name)) throw Error('Повтор узла ' + name);
      part = { name, parent, pivot, faces: [] };
      nodes.push(part);
    }
    const tri = (c, a, b, d) => {
      if (Math.hypot(...cross(sub(b, a), sub(d, a))) > 1e-7) part.faces.push([c, a, b, d]);
    };
    // Rings in the XZ plane, listed from the feet up. All coordinates are in model space.
    function solid(c, rows, n = 8, axes = ID, center = [0, 0, 0]) {
      const points = rows.map(([x, y, z, w, d, bevel]) => {
        const v = w / 2,
          u = d / 2,
          b = Math.max(0, Math.min(v, u, bevel || 0));
        const path =
          bevel !== undefined
            ? b
              ? [
                  [v, u - b],
                  [v - b, u],
                  [b - v, u],
                  [-v, u - b],
                  [-v, b - u],
                  [b - v, -u],
                  [v - b, -u],
                  [v, b - u],
                ]
              : [
                  [v, u],
                  [-v, u],
                  [-v, -u],
                  [v, -u],
                ]
            : Array.from({ length: n }, (_, i) => [
                v * Math.cos(((i + 0.5) * Math.PI * 2) / n),
                u * Math.sin(((i + 0.5) * Math.PI * 2) / n),
              ]);
        return path.map(([dx, dz]) =>
          axes === ID
            ? [x + dx, y, z + dz]
            : add(center, add(mul(axes[0], x + dx), add(mul(axes[1], y), mul(axes[2], z + dz)))),
        );
      });
      n = points[0].length;
      for (let row = 1; row < points.length; row++) {
        const a = points[row - 1],
          b = points[row];
        for (let i = 0; i < n; i++) {
          const j = (i + 1) % n;
          tri(c, a[i], b[i], b[j]);
          tri(c, a[i], b[j], a[j]);
        }
      }
      const a = points[0],
        b = points.at(-1);
      for (let i = 2; i < n; i++) {
        tri(c, a[0], a[i - 1], a[i]);
        tri(c, b[0], b[i], b[i - 1]);
      }
    }
    function box(c, x, y, z, w, h, d, b = 0) {
      solid(c, [
        [x, y - h / 2, z, w, d, b],
        [x, y + h / 2, z, w, d, b],
      ]);
    }
    function oval(c, x, y, z, w, h, d, n = 8) {
      solid(
        c,
        [
          [x, y - h / 2, z, w * 0.52, d * 0.52],
          [x, y - h * 0.22, z, w, d],
          [x, y + h * 0.21, z, w, d],
          [x, y + h / 2, z, w * 0.54, d * 0.54],
        ],
        n,
      );
    }
    function bar(c, a, b, w, d = w, end = w, bevel = 0) {
      const y = norm(sub(b, a)),
        x = norm(cross(y, Math.abs(y[2]) > 0.975 ? [0, -1, 0] : [0, 0, 1])),
        z = cross(x, y);
      solid(
        c,
        [
          [0, 0, 0, w, d, bevel],
          [0, Math.hypot(...sub(b, a)), 0, end, (d * end) / w, bevel],
        ],
        8,
        [x, y, z],
        a,
      );
    }
    const { skin: S, hair: H, cut, hat, shirt: C, accent: A, trousers: P, style: t } = p;
    const r = roles.find((a) => a.id === p.role).n,
      k = p.age === 'Ребёнок',
      w = p.width;
    const dark = '#243144',
      base = '#16344a',
      ink = '#281e25',
      cream = '#faf4de',
      silver = '#bbc7c6',
      gold = '#f5b638',
      wood = '#925633';
    const boots = [1, 2, 3, 4, 5, 9].includes(r),
      apron = r === 2 || r === 6,
      vest = r === 4 || r === 5;
    const shoes = boots ? '#53392d' : t % 3 === 0 ? dark : shade(P, 0.7);
    const T = vest
      ? ['#2c4669', '#324750', '#3a5266', '#374955'][Math.floor((p.number - 1) / 5)]
      : r === 2
        ? '#f0dfbd'
        : r === 6 || r === 8
          ? '#f2f3e9'
          : C;
    const plain = r === 0,
      long = r === 8 || (plain && t === 5);
    const jacket = (plain && [0, 2, 4, 5, 7, 8, 9].includes(t)) || [8, 9].includes(r);
    const satchel = p.carry;
    const X = 25 * w,
      handColor = boots ? shade(shoes, 1.28) : S;
    const adultHead = k ? 1.14 : 1;
    group('root', null, [0, 0, 0]);
    group('pelvis', 'root', [0, 83, 0]);
    box(P, 0, 82, 0, 41 * w, 15, 24, 5);
    for (const side of [-1, 1]) {
      const f = side > 0 ? 'L' : 'R',
        x = 11.6 * w * side,
        foot = side * 13 * w;
      group('thigh.' + f, 'pelvis', [x, 82, 0]);
      solid(P, [
        [foot, 43, 0, 17 * w, 19, 4],
        [x, 74, 0, 20.5 * w, 23, 4],
        [x, 83, 0, 20 * w, 22, 4],
      ]);
      group('shin.' + f, 'thigh.' + f, [foot, 45, 0]);
      solid(shade(P, 0.96), [
        [foot, 10, 0, 15.7 * w, 17, 3.6],
        [foot, 39, 0, 17 * w, 19, 3.5],
        [foot, 45, 0, 17 * w, 19, 4],
      ]);
      box(
        boots ? shoes : shade(P, 1.22),
        foot,
        boots ? 17 : 14,
        0,
        17.2 * w,
        boots ? 12 : 5,
        18.5,
        3.5,
      );
      if (boots) box(shade(shoes, 1.45), foot, 22, 0, 17.7 * w, 2.8, 19, 3);
      group('foot.' + f, 'shin.' + f, [foot, 10, 0]);
      box(boots ? ink : cream, foot, 2.1, 4, 19.8 * w, 4.2, 29, 4);
      solid(shoes, [
        [foot, 3.8, 4, 19.3 * w, 28.8, 4],
        [foot, 8.1, 4, 19 * w, 28, 4],
        [foot, 13, 0, 16 * w, 19.4, 4],
      ]);
      for (const dy of [0, 2])
        box(boots ? '#d7ad71' : silver, foot, 9.8 + dy, 13.4 - dy * 1.75, 10 * w, 0.95, 2.7);
    }
    group('chest', 'pelvis', [0, 86, 0]);
    solid(r === 8 ? C : T, [
      [0, 84, 0, w * 42, 25, 5],
      [0, 99, 0, w * 42, 26, 5],
      [0, 129, 0, w * 48, 28, 6],
      [0, 135, 0, w * 45, 26, 5],
      [0, 140, 0, w * 26, 19, 4],
    ]);
    box(shade(T, 0.8), 0, 87, 0, 43 * w, 6, 26, 5);
    if (long)
      solid(C, [
        [0, 66, 0, 49 * w, 30, 6],
        [0, 108, 0, 44 * w, 28, 5],
      ]);
    const panel = (col, x, y, z, dx, h) => box(col, x * w, y, z, dx * w, h, 1.35);
    if (plain && [1, 6].includes(t)) {
      for (const y of t === 6 ? [100, 111, 122] : [116, 120])
        box(t === 6 && y === 111 ? A : cream, 0, y, 0, 47 * w, t === 6 ? 4 : 2, 28.5, 5);
    }
    if (jacket || vest || apron) {
      if (!apron)
        solid(C, [
          [0, 86, 0, 45 * w, 28, 4],
          [0, 125, 0, w * 49, 30, 5],
          [0, 134, 0, w * 46, 28, 6],
        ]);
      if (jacket) {
        panel(r === 8 ? A : cream, 0, 122, 15.15, 13, 24);
        panel(shade(C, 0.68), 0, long ? 99 : 108, 15.42, 1.5, long ? 65 : 44);
        for (let s of [-1, 1]) {
          bar(shade(C, 0.82), [s * 11 * w, 135, 15], [s * 4 * w, 116, 15], 5, 1.7);
          panel(shade(C, 0.83), s * 13, 96, 14.7, 10, 7);
          panel(shade(C, 1.24), s * 13, 99, 15, 11, 1.9);
        }
        if (t === 4 && plain) box(shade(C, 0.84), 0, 135, -10, 39, 13, 23, 6);
      }
      if (vest) {
        for (const s of [-1, 1]) {
          panel(cream, 14 * s, 118, 15.2, 4.4, 32);
          panel(cream, 14 * s, 118, -15.2, 4.4, 32);
        }
        box(cream, 0, 101, 0, 48 * w, 4.6, 30.4, 5);
        panel(dark, 0, 110, 16, 2, 48);
      }
      if (apron) {
        panel(C, 0, 102, 14.5, r === 6 ? 37 : 34, 54);
        if (r === 6) panel(C, 0, 76, 14.5, 39, 21);
        panel(shade(C, 0.78), 0, r === 6 ? 94 : 112, 15.3, 21, 12);
        panel(shade(C, 1.22), 0, r === 6 ? 100 : 118, 16, 22, 1.8);
        for (const s of [-1, 1]) {
          bar(C, [s * w * 14, 139, 9], [s * w * 11, 121, 15], 5, 2);
          bar(C, [s * w * 14, 139, -8], [-s * w * 14, 92, -15], 4.4, 2.5);
          box(gold, 11 * s * w, 125, 15.8, 2.9, 3, 1.5);
        }
      }
    }
    if (r === 1) {
      for (const y of [96, 110, 124]) box(shade(C, 0.6), 0, y, 0, 46 * w, 4, 28.5, 6);
      for (const s of [-1, 1]) {
        panel(shade(C, 0.56), 12 * s, 110, 14.5, 4, 46);
        panel(shade(C, 0.55), 12 * s, 110, -14.5, 4, 46);
      }
    }
    if (r === 3) {
      for (const s of [-1, 1]) panel('#ed9334', 13 * s, 117, 14, 4, 36);
      box(cream, 0, 102, 0, 46 * w, 3.8, 28.8, 5);
    }
    if (r === 7 || r === 1 || r === 3 || r === 9 || (plain && t === 3)) {
      box(shoes, 0, 87, 0, 45 * w, 5.5, 28.5, 5);
      box(silver, 0, 87, 14.8, 7, 4.5, 1.5);
      if (r === 7) {
        bar(A, [0, 133, 15], [0, 102, 15], 3, 2, 7);
        oval(shade(A, 0.85), 0, 131, 15, 8, 7, 5);
      }
      for (const s of [-1, 1]) bar(shade(T, 0.89), [s * w * 12, 138, 9], [s * 3, 130, 15], 6, 3);
    }
    if ([4, 6, 7, 8, 9].includes(r) || (plain && t === 7)) {
      panel(cream, 12, 119, 16, 11, 7);
      panel(A, 10, 119, 16.88, 3.2, 4.7);
      panel(dark, 14, 120, 16.92, 4, 1.1);
    }
    box(shade(S, 0.91), 0, 142, 0, 17, 17, 17, 4);
    box(shade(T, 0.8), 0, 138, 0, 24, 4.2, 21, 5);
    if (satchel) {
      group('backpack', 'chest', [0, 128, -12]);
      box(A, 0, 111, -20, 35 * w, 43, 17, 5);
      box(shade(A, 0.76), 0, 105, -30, 27 * w, 15, 5, 2);
      box(cream, 0, 111, -32.5, 23 * w, 1.9, 1.4);
      for (const s of [-1, 1]) {
        bar(shade(A, 0.83), [s * 17 * w, 134, 14], [s * 18 * w, 94, 14], 4, 3);
        bar(shade(A, 0.83), [s * 17 * w, 134, 14], [s * 15 * w, 135, -17], 4, 4);
      }
    }
    const carrying = r === 5;
    const holding = [1, 2, 3, 4, 6, 7, 8, 9].includes(r);
    let grip;
    for (const s of [-1, 1]) {
      const f = s > 0 ? 'L' : 'R',
        x = s * (X + 3),
        bend = holding && s === -1;
      const sh = [x, 129, 0],
        el = [x * 1.18, 105, 1.4];
      const wrist = carrying ? [s * 23, 98, 28] : bend ? [x * 1.25, 91, 22] : [x * 1.23, 79, 5];
      const hand = carrying ? [s * 19, 96, 31] : bend ? [x * 1.26, 89, 25] : [x * 1.24, 74, 6];
      const cloth = plain && t === 7 ? '#ede0c7' : r === 8 ? C : T;
      const short = r === 6 || r === 2 || (plain && t === 3);
      group('upper_arm.' + f, 'chest', sh);
      oval(cloth, ...sh, 17 * w, 15.5, 21);
      bar(cloth, sh, el, 17 * w, 20, 14.9 * w, 3.8);
      if (r === 1 || vest || r === 3)
        bar(
          r === 1 ? shade(C, 0.67) : cream,
          add(el, [-s * 2, 9, 0]),
          add(el, [-s * 1, 5, 0]),
          16.3 * w,
          19,
          16 * w,
          3,
        );
      group('forearm.' + f, 'upper_arm.' + f, el);
      oval(short ? S : cloth, ...el, 14.5 * w, 13, 16);
      bar(short ? S : cloth, el, wrist, 14.7 * w, 16, 11.3 * w, 3);
      if (!short)
        bar(
          shade(cloth, 0.75),
          add(wrist, mul(sub(el, wrist), 0.18)),
          wrist,
          12.8 * w,
          14,
          12.5 * w,
          3,
        );
      group('hand.' + f, 'forearm.' + f, wrist);
      oval(handColor, ...hand, 12.9 * w, 15, 14);
      oval(handColor, hand[0] - s * 4.3, hand[1] + 2, hand[2] + 4, 6, 8, 6);
      if (s === -1) grip = hand;
    }
    group('head', 'chest', [0, 145, 0]);
    const q = adultHead;
    const faceWidth = (cut % 3 === 0 ? 45 : 43) * q;
    const nose = 165;
    solid(S, [
      [0, 145, 2, 27 * q, 28, 6],
      [0, 151, 1, faceWidth - 3, 37, 8],
      [0, 172, 0, faceWidth, 41, 9],
      [0, 183, 0, faceWidth - 2, 38, 9],
      [0, 188, 0, 30, 26, 8],
    ]);
    for (const s of [-1, 1]) {
      oval(S, s * (faceWidth / 2 - 0.75), 162, -0.2, 8, 12, 9);
      oval(shade(S, 0.82), s * (faceWidth / 2 + 0.9), 162, 3.6, 4, 7, 2.8);
      const a = s * 9.5 * q,
        eyeHeight = k ? 165 : 164;
      oval(ink, a, eyeHeight, 20.55, 3.95, k ? 7 : 5.9, 2.8);
      box(cream, a - 0.46, eyeHeight + 1, 22, 0.96, 1.38, 0.36);
      bar(
        shade(H, 0.82),
        [s * 6.1 * q, 171, 20.9],
        [s * 13.3 * q, 171.4 + ((t % 3) - 1) * 1.4, 20.2],
        1.85,
        1.65,
      );
      if (p.glasses) {
        for (const y of [158, 170]) box(base, a, y, 22.4, 16.6 * q, 1.45, 1.5);
        for (const dx of [-7.6, 7.6]) box(base, a + dx * q, 164, 22.4, 1.5, 12, 1.4);
        bar(base, [s * 16.7 * q, 166, 22.3], [s * faceWidth * 0.5, 164, 2], 1.6, 1.7);
      }
    }
    if (p.glasses) box(base, 0, 166, 22.5, 5 * q, 1.45, 1.5);
    oval(shade(S, 0.91), 0, nose - 5, 21.15, 5, 5.2, 4.9);
    if (p.beard) {
      solid(H, [
        [0, 143, 2, 25 * q, 30, 6],
        [0, 149, 1, 38 * q, 39, 7],
        [0, 154, 1, 41 * q, 40, 8],
      ]);
      for (const s of [-1, 1]) bar(H, [s * (faceWidth / 2 - 3), 164, 8], [s * 17 * q, 151, 12], 5, 10);
    }
    const smile = p.beard ? '#e7a883' : '#8c4441';
    for (const s of [-1, 1])
      bar(smile, [0, 153.6, p.beard ? 20.4 : 19.8], [s * (4.6 + (t % 3)), 155.7, 19.8], 1.45, 2.2);
    group('hair', 'head', [0, 176, 0]);
    const hw = faceWidth + 3;
    solid(H, [
      [0, 175, -1, hw, 44, 8],
      [0, 185, -1, hw, 44, 10],
      [0, hat ? 189 : 192, -2, hw - 8, 36, 9],
      [0, hat ? 190 : 194, -2, 23, 27, 5],
    ]);
    box(H, 0, 171, -15, hw - 1, 25, 17, 6);
    for (const s of [-1, 1]) box(H, s * (hw / 2 - 3), 174, 1, 6, 18, 24, 2);
    if (cut === 0 || cut === 7) {
      bar(H, [-hw * 0.32, 176, 19], [hw * 0.24, 184, 18], 9, 8, 11, 2);
      if (cut === 7) for (const s of [-1, 1]) oval(H, s * 19, 178, -4, 15, 27, 39);
    }
    if (cut === 4)
      for (let i = -1; i <= 1; i++) bar(H, [i * 10, 183, 19], [i * 10 + 4, 175, 21], 15, 9, 6, 2);
    if (cut === 1 || cut === 6) {
      box(H, 0, 158, -16, hw, cut === 1 ? 31 : 23, 18, 6);
      if (cut === 1) for (const s of [-1, 1]) box(H, s * (hw / 2 - 2.5), 160, 0, 8, 30, 28, 3.8);
      else {
        oval(H, 0, 151, -26, 20, 41, 17);
        box(A, 0, 169, -23, 17, 5, 15, 4);
      }
    }
    if (cut === 2) {
      for (let i = 0; i < 9; i++)
        oval(
          H,
          18 * Math.sin((i * 6.283) / 9),
          184 + 3 * (i % 2),
          16 * Math.cos((i * 6.283) / 9),
          17,
          17,
          15,
          7,
        );
      oval(H, 0, 190, 0, 37, 20, 37);
    }
    if (cut === 3) oval(H, 0, 191, -14, 24, 22, 24, 9);
    if (hat) {
      // Tuck volume under the cap, leaving sideburns visible below the rim.
      for (const face of part.faces)
        for (let j = 1; j < 4; j++) {
          const [x, y, z] = face[j];
          const amount = Math.min(1, Math.max(0, (y - 173) / 5));
          face[j] = [
            x * (1 - 0.17 * amount),
            y > 177 ? 177 + (y - 177) * 0.58 : y,
            z * (1 - 0.21 * amount),
          ];
        }
      group('headwear', 'head', [0, 181, 0]);
      const hc =
        hat === 'straw'
          ? '#dea548'
          : hat === 'helmet'
            ? r === 3
              ? '#efb837'
              : '#ffcc54'
            : hat === 'beanie'
              ? shade(C, 0.58)
              : r === 5
                ? T
                : shade(C, 0.82);
      const aw = hw + 8;
      solid(
        hc,
        [
          [0, 178, 0, aw, 51],
          [0, 188, 0, aw, 50],
          [0, 196, -1, aw - 11, 41],
          [0, 198, -1, aw - 24, 24],
        ],
        12,
      );
      if (hat === 'straw') {
        solid(
          hc,
          [
            [0, 178, 0, 78, 76],
            [0, 181, 0, 78, 76],
            [0, 185, 0, 51, 48],
          ],
          14,
        );
        solid(
          wood,
          [
            [0, 185, 0, aw + 1, 51],
            [0, 189, 0, aw + 1, 51],
          ],
          12,
        );
      } else if (hat === 'beanie') {
        solid(
          shade(hc, 1.25),
          [
            [0, 176, 0, aw + 3, 53],
            [0, 184, 0, aw + 3, 53],
          ],
          12,
        );
        box(cream, 8, 180, 26, 7, 6, 1.8);
      } else {
        box(hc, 0, 179, 18, 47, 3.6, hat === 'cap' ? 31 : 24, 9);
        if (hat === 'helmet') {
          solid(
            hc,
            [
              [0, 177, 0, 54, 54],
              [0, 181, 0, 55, 55],
            ],
            12,
          );
          box(hc, 0, 196, 0, 7, 6, 34, 2);
        }
        if (r === 3) {
          box(dark, 0, 186, 26, 15, 13, 9, 2);
          box('#fff0ad', 0, 186, 31, 11, 9, 2);
        } else if (hat === 'cap') box(cream, 0, 187, 24, 10, 6, 2);
      }
    }
    if (r) tool(job, grip, group, bar, box, oval, solid, A);
    // cm is standing height up to the crown, without the hat.
    const scale = p.cm / 189 / 100;
    function size([x, y, z]) {
      if (k && y >= 141) y = 141 + (y - 141) * 1.18;
      const m = scale * (k ? 189 / (141 + 48 * 1.18) : 1);
      return [x * m, y * m, z * m];
    }
    for (const node of nodes) {
      node.pivot = size(node.pivot);
      node.faces = node.faces.map(([c, ...pts]) => [c, ...pts.map((x) => size(x))]);
    }
    return nodes;
  }

  function tool(job, grip, group, bar, box, oval, solid, A) {
    const [x, y, z] = grip;
    const steel = '#647688',
      light = '#c6d4d7',
      walnut = '#965633',
      wood = '#d19455',
      stripe = '#efbe7c',
      dark = '#24384a',
      paper = '#ffefce',
      rim = '#299691';
    group('tool.' + job, 'hand.R', grip);
    if (['logging', 'crop', 'mining', 'quarrying'].includes(job)) {
      const shaft = (dy) => [x + dy * 0.29, y + dy, z];
      const upper = job === 'logging' ? 30 : job === 'mining' ? 36 : 30;
      const bottom = job === 'quarrying' ? -55 : -43;
      bar(walnut, shaft(bottom), shaft(upper), 4.2, 4.8, 4.2, 1);
      bar(wood, shaft(-16), shaft(-8), 4.8, 5.3, 4.8, 1);
      if (job === 'logging') {
        const [u, v] = shaft(25);
        box(steel, u, v, z, 10, 12, 8, 2);
        bar(steel, [u - 3, v + 1, z], [u - 21, v + 6, z], 10, 6, 19);
        bar(light, [u - 19, v + 5.5, z], [u - 22, v + 6.5, z], 19, 2.5, 19);
      } else if (job === 'mining') {
        const [u, v] = shaft(32);
        box(dark, u, v, z, 11, 10, 8, 2);
        for (const s of [-1, 1]) {
          bar(steel, [u, v, z], [u + 15 * s, v - 1 - s * 4, z], 8, 7, 5);
          bar(light, [u + 15 * s, v - 1 - s * 4, z], [u + 24 * s, v - 7 - s * 7, z], 5, 4, 1.1);
        }
      } else if (job === 'crop') {
        const [u, v] = shaft(bottom + 4);
        box(steel, u, v, z, 9, 7, 8, 1);
        bar(light, [u, v, z], [u - 17, v + 3, z + 5], 6, 13, 4.4);
      } else {
        const [u, v] = shaft(bottom);
        solid(steel, [
          [u - 5, v - 17, z, 6, 2],
          [u - 3, v - 11, z, 22, 4],
          [u, v + 5, z, 21, 5],
          [u + 3, v + 7, z, 8, 5],
        ]);
        bar(light, [u, v + 4, z], [u + 4, v + 16, z], 6, 6, 6, 1);
      }
    } else if (job === 'livestock') {
      solid(
        steel,
        [
          [x, y - 42, z, 25, 25],
          [x, y - 16, z, 32, 32],
        ],
        12,
      );
      solid(
        light,
        [
          [x, y - 19, z, 34, 34],
          [x, y - 16, z, 34, 34],
        ],
        12,
      );
      oval(wood, x, y - 16, z, 31, 5, 31);
      for (const s of [-1, 1]) bar(dark, [x, y, z], [x + s * 16, y - 19, z], 2);
    } else if (job === 'purchase' || job === 'sales') {
      const slats = job === 'sales';
      box(slats ? walnut : wood, 0, 103, 35, 40, 31, 30, 1.2);
      if (slats) {
        for (let y = 92; y < 120; y += 11) box(wood, 0, y, 35, 42, 8.5, 32);
        for (const s of [-1, 1]) box(stripe, s * 17, 103, 51, 4, 32, 2);
        bar(stripe, [-17, 90, 52], [17, 116, 52], 4, 2);
      } else {
        box(stripe, 0, 103, 35, 7, 31.6, 31);
        box(paper, -10.8, 107, 50.6, 12, 9, 1);
        for (let j = 0; j < 4; j++) box(dark, -14 + j * 2, 107, 51.45, 1, 5, 0.7);
        box(walnut, 0, 119, 35, 1, 0.6, 28);
      }
    } else if (job === 'research') {
      const glass = '#92dedb';
      solid(
        glass,
        [
          [x, y - 20, z, 18, 18],
          [x, y - 17, z, 22, 22],
          [x, y - 5, z, 7, 7],
          [x, y + 13, z, 7, 7],
        ],
        10,
      );
      solid(
        rim,
        [
          [x, y - 19.8, z, 19, 19],
          [x, y - 17, z, 22.6, 22.6],
          [x, y - 12, z, 17, 17],
        ],
        10,
      );
      box(paper, x, y + 13, z, 10, 3.7, 10, 2);
      box(walnut, x, y + 16, z, 7.5, 4, 7.5, 2);
    } else if (job === 'retail') {
      bar(dark, [x, y - 10, z - 4], [x, y + 11, z + 4], 6, 7, 8, 1.4);
      box(dark, x, y + 11, z + 6, 13, 10, 19, 2);
      box('#dc5441', x, y + 10, z + 16, 10, 5, 1);
      box(light, x, y + 14, z + 6, 11, 5, 15, 2);
    } else if (['manufacture', 'fleet'].includes(job)) {
      if (job === 'fleet') {
        for (const v of [
          [1, 1],
          [1, -1],
        ]) {
          const [a, b] = v;
          bar(steel, [x - 17 * a, y - 17 * b, z], [x + 17 * a, y + 17 * b, z], 3, 4);
          for (const s of [-1, 1])
            bar(
              light,
              [x + 14 * s * a, y + 14 * s * b, z],
              [x + 18 * s * a, y + 18 * s * b, z],
              6,
              7,
              6,
              1,
            );
        }
      } else {
        bar(steel, [x + 6, y - 20, z], [x - 8, y + 24, z], 6.6, 5, 7, 1.2);
        oval(light, x + 6, y - 20, z, 12, 12, 7);
        box(dark, x + 6, y - 20, z + 3.5, 5, 5, 1);
        bar(light, [x - 8, y + 20, z], [x - 9, y + 25, z], 8, 6, 17);
        for (const s of [-1, 1])
          bar(light, [x - 9 + s * 6, y + 24, z], [x - 12 + s * 7, y + 33, z], 6, 5, 4, 1);
      }
    } else if (job === 'bankdep') {
      box('#287767', x - 3, y, z + 6, 19, 24, 4);
      box('#e8b651', x - 3, y + 2, z + 8.5, 13, 2, 1);
      box(walnut, x - 11, y, z + 8.5, 2, 24, 1);
    } else if (job === 'banklend') {
      box(walnut, x - 1, y + 1, z + 7, 26, 35, 4, 1);
      box(paper, x - 1, y + 1, z + 9, 22, 31, 1);
      for (let j = 0; j < 5; j++) box(steel, x - 1, y + 10 - j * 4, z + 10, 15, 1, 0.7);
      box(light, x - 1, y + 17, z + 10, 13, 6, 2);
    } else if (job === 'bankmort') {
      box('#355c80', x - 4, y + 1, z + 7, 30, 24, 3);
      for (const a of [-15, -6, 7]) box(paper, x + a, y + 1, z + 9, 1, 16, 1);
      for (const b of [-7, 9]) box(paper, x - 4, y + b, z + 9, 23, 1, 1);
      box(paper, x + 1, y + 2, z + 9, 13, 1, 1);
    } else if (job === 'advertise') {
      for (let j = 0; j < 3; j++) {
        box(paper, x - 7 + j * 5, y + 3 - j * 2, z + 6 + j * 2, 16, 24, 1.7);
        box([rim, wood, A][j], x - 7 + j * 5, y + 9 - j * 2, z + 7 + j * 2, 14, 8, 0.8);
      }
    } else throw Error(job);
  }
  return { roles, jobs, look, cuts, catalogue, model, hex, norm, sub, cross };
})();
if (typeof module !== 'undefined') module.exports = Citizens;
