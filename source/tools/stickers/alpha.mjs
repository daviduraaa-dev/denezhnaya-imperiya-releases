// Прозрачность из двух снимков одной страницы — на чёрном и на белом фоне:
// node tools/stickers/alpha.mjs black.png white.png assets/ui/stickers.png
import { readFileSync, writeFileSync } from 'node:fs';
import { crc32, deflateSync, inflateSync } from 'node:zlib';

function read(file) {
  const b = readFileSync(file);
  const [w, h, kind] = [b.readUInt32BE(16), b.readUInt32BE(20), b[25]];
  const n = { 2: 3, 6: 4 }[kind];
  if (b[24] !== 8 || !n || b[28]) throw new Error(`${file}: нужен обычный PNG RGB(A), 8 бит`);
  const parts = [];
  for (let i = 8; i < b.length; i += b.readUInt32BE(i) + 12)
    if (b.toString('latin1', i + 4, i + 8) === 'IDAT') parts.push(b.subarray(i + 8, i + 8 + b.readUInt32BE(i)));
  const raw = inflateSync(Buffer.concat(parts));
  const row = w * n;
  const px = Buffer.alloc(row * h);
  for (let y = 0; y < h; y++) {
    const f = raw[y * (row + 1)];
    for (let x = 0; x < row; x++) {
      const a = x < n ? 0 : px[y * row + x - n];
      const u = y ? px[(y - 1) * row + x] : 0;
      const c = x < n || !y ? 0 : px[(y - 1) * row + x - n];
      const [da, du, dc] = [Math.abs(u - c), Math.abs(a - c), Math.abs(a + u - 2 * c)];
      const paeth = da <= du && da <= dc ? a : du <= dc ? u : c;
      px[y * row + x] = raw[y * (row + 1) + 1 + x] + [0, a, u, (a + u) >> 1, paeth][f];
    }
  }
  return { w, h, n, px };
}

const [black, white, out] = process.argv.slice(2);
const [b, w] = [read(black), read(white)];
if (b.w !== w.w || b.h !== w.h) throw new Error('снимки разного размера');
const rows = Buffer.alloc((b.w * 4 + 1) * b.h);
for (let i = 0; i < b.w * b.h; i++) {
  const at = Math.floor(i / b.w) * (b.w * 4 + 1) + 1 + (i % b.w) * 4;
  const [k, l] = [i * b.n, i * w.n];
  const alpha = 255 - Math.max(0, Math.max(...[0, 1, 2].map(j => w.px[l + j] - b.px[k + j])));
  for (let j = 0; j < 3; j++) rows[at + j] = alpha ? Math.min(255, Math.round((b.px[k + j] * 255) / alpha)) : 255;
  rows[at + 3] = alpha;
}
const chunk = (name, data) => {
  const body = Buffer.concat([Buffer.from(name, 'latin1'), data]);
  const [size, sum] = [Buffer.alloc(4), Buffer.alloc(4)];
  size.writeUInt32BE(data.length);
  sum.writeUInt32BE(crc32(body));
  return Buffer.concat([size, body, sum]);
};
const head = Buffer.alloc(13);
head.writeUInt32BE(b.w, 0);
head.writeUInt32BE(b.h, 4);
head.set([8, 6, 0, 0, 0], 8);
writeFileSync(out, Buffer.concat([Buffer.from('89504e470d0a1a0a', 'hex'), chunk('IHDR', head), chunk('IDAT', deflateSync(rows, { level: 9 })), chunk('IEND', Buffer.alloc(0))]));
