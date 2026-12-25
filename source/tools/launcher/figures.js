// Node 22+. Generate the angled views once, without a 3D pipeline in the launcher.
// The traveller is adapted from daviduraaa-dev/iskromir, ccd15d3, src/ui/launcher.rs.
const fs = require('node:fs');
const path = require('node:path');
const { crc32, deflateSync } = require('node:zlib');
const Citizens = (global.Citizens = require('../citizens/citizens.js'));
const render = require('../citizens/render.js');
const output = path.resolve(__dirname, '../../assets/ui');
const width = 400,
  height = 480,
  columns = 8,
  rows = 4;

function cuboids(faces) {
  return (x, y, z, w, h, d, c) => {
    const color = '#' + c.toString(16).padStart(6, '0');
    const center = [x, y, z],
      half = [w / 2, h / 2, d / 2];
    for (let i = 0; i < 3; i++)
      for (const s of [-1, 1]) {
        const u = (i + 1) % 3,
          v = (i + 2) % 3;
        const [a, b, e, f] = [
          [-1, -1],
          [1, -1],
          [1, 1],
          [-1, 1],
        ].map(([p, q]) => {
          const at = [...center];
          at[i] += half[i] * s;
          at[u] += half[u] * p;
          at[v] += half[v] * s * q;
          return at;
        });
        faces.push([color, a, b, e], [color, a, e, f]);
      }
  };
}

function traveller() {
  const faces = [],
    cube = cuboids(faces);
  const ink = 0x101c2a,
    coat = 0x1e3951,
    edge = 0x346271,
    silver = 0x9bc8c4,
    scarf = 0xb44827;
  cube(0, 292, -55, 214, 236, 24, coat);
  cube(0, 304, 0, 163, 232, 92, ink);
  cube(0, 323, 49, 22, 195, 7, edge);
  for (const s of [-1, 1]) {
    cube(49 * s, 109, 0, 72, 181, 76, coat);
    cube(49 * s, 52, 0, 78, 74, 89, ink);
    cube(49 * s, 15, 14, 83, 30, 116, 0x152535);
    cube(49 * s, 85, 0, 81, 14, 93, edge);
    cube(49 * s, 84, 49, 22, 21, 7, silver);
    cube(65 * s, 279, 0, 79, 222, 112, coat);
    cube(65 * s, 187, 0, 83, 20, 116, edge);
    cube(32 * s, 280, 61, 9, 220, 6, silver);
    cube(118 * s, 348, 0, 66, 119, 91, coat);
    cube(118 * s, 393, 0, 74, 33, 98, edge);
    cube(118 * s, 271, 6, 61, 76, 78, ink);
    cube(118 * s, 304, 5, 73, 17, 94, silver);
    cube(118 * s, 279, 5, 70, 15, 92, edge);
    cube(118 * s, 241, 9, 56, 45, 70, 0x592e51);
  }
  cube(0, 313, 0, 211, 34, 127, 0x503050);
  cube(0, 313, 69, 45, 38, 10, silver);
  cube(0, 313, 76, 29, 23, 5, ink);
  cube(0, 503, -8, 212, 178, 166, coat);
  cube(0, 585, -7, 198, 25, 176, edge);
  cube(0, 497, 79, 164, 132, 26, ink);
  cube(0, 487, 96, 136, 93, 11, 0xffbb98);
  for (const s of [-1, 1]) {
    cube(s * 94, 510, 77, 28, 144, 58, edge);
    cube(s * 39, 495, 104, 25, 36, 6, ink);
    cube(s * 39, 491, 110, 14, 23, 6, 0x5cbfff);
    cube(s * 36, 499, 115, 9, 10, 5, 0xffffff);
    cube(s * 57, 535, 106, 34, 38, 12, ink);
  }
  cube(-9, 547, 106, 60, 37, 14, ink);
  cube(0, 574, 95, 209, 16, 43, silver);
  cube(0, 428, 8, 218, 58, 188, scarf);
  cube(0, 413, 16, 225, 17, 188, 0x72291e);
  cube(0, 404, 115, 42, 45, 13, 0xd78b3e);
  cube(0, 404, 126, 25, 28, 9, 0x83faff);
  for (let i = 0; i < 4; i++) cube(108 + i * 40, 429 + i * 9, -84, 51, 43, 17, scarf);
  return { nodes: [{ name: 'hair', faces }], meters: 683, mid: 288 };
}

function entrepreneur() {
  const person = {
    ...Citizens.look(Citizens.roles[0], 0),
    shirt: '#24466c',
    trousers: '#23344d',
    skin: '#ffc493',
    hair: '#452c25',
    accent: '#e0ae4b',
    beard: false,
    glasses: true,
    cm: 183,
    width: 1.06,
  };
  const nodes = Citizens.model(person);
  const chest = nodes.find((n) => n.name === 'chest');
  // Taper the white shirt panel to meet the tie between the jacket lapels.
  for (const [color, ...vertices] of chest.faces) {
    if (color !== '#faf4de') continue;
    for (const vertex of vertices) {
      if (vertex[1] < 1.12) {
        vertex[0] = Math.sign(vertex[0]) * 0.003;
        vertex[1] = 1.128;
      }
    }
  }
  const cube = cuboids(chest.faces);
  // Measurements of this character are in metres.
  cube(0, 1.212, 0.162, 0.041, 0.173, 0.015, 0xbd422f);
  cube(0, 1.289, 0.167, 0.062, 0.043, 0.017, 0xe75a3c);
  cube(0.132, 1.145, 0.156, 0.083, 0.027, 0.015, 0xf4d184);
  for (const y of [0.91, 0.986, 1.063]) cube(0.002, y, 0.16, 0.018, 0.018, 0.013, 0xf8c865);
  const x = -0.355;
  cube(x, 0.515, 0.075, 0.161, 0.271, 0.431, 0x67351d);
  cube(x, 0.621, 0.075, 0.176, 0.096, 0.45, 0xa65b2f);
  cube(x, 0.678, 0.075, 0.11, 0.076, 0.179, 0x5c311f);
  cube(x, 0.71, 0.075, 0.079, 0.068, 0.082, 0x34231d);
  for (const z of [-0.065, 0.214]) {
    cube(x, 0.519, z, 0.172, 0.277, 0.035, 0x432716);
    cube(x, 0.58, z, 0.182, 0.05, 0.046, 0xf7bb4c);
  }
  cube(x, 0.523, 0.294, 0.11, 0.18, 0.016, 0x7e462c);
  return { nodes, meters: 2.14, mid: 0.899 };
}

function chunk(tag, buf) {
  const content = Buffer.concat([Buffer.from(tag), buf]);
  const result = Buffer.alloc(8 + content.length);
  result.writeUInt32BE(buf.length);
  content.copy(result, 4);
  result.writeUInt32BE(crc32(content), result.length - 4);
  return result;
}
function save(file, w, h, rgba) {
  const header = Buffer.alloc(13);
  header.writeUInt32BE(w);
  header.writeUInt32BE(h, 4);
  header[8] = 8;
  header[9] = 6;
  const scan = Buffer.alloc((w * 4 + 1) * h);
  for (let y = 0; y < h; y++) scan.set(rgba.subarray(y * w * 4, (y + 1) * w * 4), y * (w * 4 + 1) + 1);
  fs.writeFileSync(
    path.join(output, file),
    Buffer.concat([
      Buffer.from('89504e470d0a1a0a', 'hex'),
      chunk('IHDR', header),
      chunk('IDAT', deflateSync(scan, { level: 9 })),
      chunk('IEND', Buffer.alloc(0)),
    ]),
  );
}

for (const [name, { nodes, meters, mid }] of [
  ['entrepreneur', entrepreneur()],
  ['traveller', traveller()],
]) {
  const pixels = Buffer.alloc(width * height * columns * rows * 4);
  for (let frame = 0; frame < columns * rows; frame++) {
    const ctx = {
      createImageData: (w, h) => ({ data: new Uint8ClampedArray(w * h * 4) }),
      putImageData: ({ data }) => {
        // 2x supersampling with coverage-aware colour at silhouettes.
        for (let y = 0; y < height; y++)
          for (let x = 0; x < width; x++) {
            const target =
              ((Math.floor(frame / columns) * height + y) * columns * width +
                (frame % columns) * width +
                x) *
              4;
            const a = (y * width * 4 + x * 2) * 4,
              b = a + width * 8;
            let alpha = 0;
            for (const i of [a, a + 4, b, b + 4]) alpha += data[i + 3];
            if (!alpha) continue;
            if (x === 0 || y === 0 || x === width - 1 || y === height - 1)
              throw Error('Clipped ' + name + ' ' + frame);
            pixels[target + 3] = Math.round(alpha / 4);
            for (let c = 0; c < 3; c++)
              pixels[target + c] = Math.round(
                ((data[a + c] + data[a + 4 + c] + data[b + c] + data[b + 4 + c]) * 255) / alpha,
              );
          }
      },
    };
    render({ width: width * 2, height: height * 2, getContext: () => ctx }, nodes, {
      meters,
      mid,
      angle: 0.32 + (frame * 2 * Math.PI) / (columns * rows),
      pitch: 0.1,
      shadow: false,
    });
  }
  save(name + '.png', width * columns, height * rows, pixels);
}

// A faceted play mark that stays visible even if the font lacks triangle glyphs.
const side = 108, h = 120;
const play = Buffer.alloc(side * h * 4);
for (let y = 0; y < h; y++) {
  for (let x = 0; x < side; x++) {
    const v = (y + 0.5) / h - 0.5;
    const u = (x + 0.5) / side;
    if (2 * Math.abs(v) > 1 - u) continue;
    const rgb = 3 * u + 2 * Math.abs(v) < 1 ? 0xffd883 : v < 0 ? 0xfff7d1 : 0xffa327;
    play.writeUInt32BE(rgb * 256 + 255, (y * side + x) * 4);
  }
}
save('play.png', side, h, play);
