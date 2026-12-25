// Tiny orthographic rasterizer. The same triangles go to the turntable, sheets and GLB.
function drawBody(canvas, nodes, opts = {}) {
  const { hex, cross, norm, sub } = Citizens;
  const { angle = -0.37, pitch = 0.13, meters = 2.26, showJoints = false, wire = false } = opts;
  const w = canvas.width,
    h = canvas.height,
    ctx = canvas.getContext('2d');
  const { sin, cos, max, min, floor, ceil, round } = Math;
  const c = cos(angle),
    s = sin(angle),
    e = cos(pitch),
    f = sin(pitch),
    u = h / meters;
  const top = nodes
    .find((n) => n.name === 'hair')
    .faces.reduce((m, face) => max(m, ...face.slice(1).map((p) => p[1])), 0);
  const mid = opts.mid ?? top * 0.5,
    foot = h * 0.513 + mid * u * e;
  const rotate = ([x, y, z]) => [
    x * c - z * s,
    y * e - (x * s + z * c) * f,
    (x * s + z * c) * e + y * f,
  ];
  const project = (p) => {
    const [x, y, z] = rotate(p);
    return [x * u + w * 0.5, foot - y * u, z];
  };
  const zs = new Float32Array(w * h);
  zs.fill(-100);
  const image = ctx.createImageData(w, h),
    pixels = image.data;
  const table = new Map();
  for (const { faces, name } of nodes) {
    for (const [color, a, b, d] of faces) {
      const [ax, ay, az] = project(a),
        [bx, by, bz] = project(b),
        [cx, cy, cz] = project(d);
      const ex = bx - ax,
        ey = by - ay,
        dx = cx - ax,
        dy = cy - ay,
        det = ex * dy - ey * dx;
      if (det >= -1e-5) continue;
      const [nx, ny, nz] = rotate(norm(cross(sub(b, a), sub(d, a))));
      const key = max(0, -nx * 0.54 + ny * 0.72 + nz * 0.48);
      const fill = max(0, nx * 0.8 + ny * 0.26 - nz * 0.48);
      const diffuse = 0.714 + ny * 0.104 + key * 0.374 + fill * 0.185;
      if (!table.has(color)) table.set(color, hex(color));
      const [red, green, blue] = table.get(color);
      const light = [red * diffuse + key * 4, green * diffuse + 2, blue * diffuse + 5 + fill * 7];
      const x0 = max(0, floor(min(ax, bx, cx))),
        x1 = min(w - 1, ceil(max(ax, bx, cx)));
      const y0 = max(0, floor(min(ay, by, cy))),
        y1 = min(h - 1, ceil(max(ay, by, cy)));
      for (let y = y0; y <= y1; y++) {
        let i = y * w + x0;
        for (let x = x0; x <= x1; x++, i++) {
          const tx = x + 0.5 - ax,
            ty = y + 0.5 - ay,
            v = (tx * dy - ty * dx) / det,
            t = (ex * ty - ey * tx) / det;
          if (t < 0 || v < 0 || t + v > 1) continue;
          const depth = az + v * (bz - az) + t * (cz - az);
          if (depth < zs[i]) continue;
          zs[i] = depth;
          const line = wire && min(v, t, 1 - t - v) < 0.026;
          pixels[i * 4] = line ? 149 : wire ? 39 : light[0];
          pixels[i * 4 + 1] = line ? 221 : wire ? 76 : light[1];
          pixels[i * 4 + 2] = line ? 235 : wire ? 93 : light[2];
          pixels[i * 4 + 3] = 255;
        }
      }
    }
  }
  // Local contact shading at overlapping surfaces.
  const stride = max(1, round(u * 0.006)),
    wide = stride * 3;
  const around = [
    -1,
    1,
    -w,
    w,
    -stride,
    stride,
    -stride * w,
    stride * w,
    -wide,
    wide,
    -wide * w,
    wide * w,
  ];
  if (!wire)
    for (let i = 0; i < zs.length; i++) {
      const z = zs[i];
      if (z < -10) continue;
      let value = 0;
      for (const delta of around) {
        let dz = zs[i + delta] - z;
        if (dz > 0.018 && dz < 0.32) value += min(1, dz * 15);
      }
      if (value) for (let k = 0; k < 3; k++) pixels[i * 4 + k] *= 1 - value * 0.037;
    }
  ctx.putImageData(image, 0, 0);
  if (opts.shadow !== false) {
    ctx.save();
    ctx.globalCompositeOperation = 'destination-over';
    for (const x of [-0.11, 0.11, 0]) {
      ctx.save();
      const p = project([x, 0, 0.03]);
      ctx.translate(p[0], p[1]);
      ctx.scale(u * (x ? 0.21 : 0.53), u * (x ? 0.032 : 0.082));
      const g = ctx.createRadialGradient(0, 0, 0.15, 0, 0, 1);
      g.addColorStop(0, x ? '#1e243850' : '#3940553e');
      g.addColorStop(1, '#40505500');
      ctx.fillStyle = g;
      ctx.fillRect(-1, -1, 2, 2);
      ctx.restore();
    }
    ctx.restore();
  }
  if (showJoints) {
    const byName = Object.fromEntries(nodes.map((n) => [n.name, n.pivot]));
    ctx.fillStyle = '#f1b450';
    ctx.strokeStyle = '#06435b';
    ctx.lineWidth = u * 0.007;
    const parts = nodes.filter(
      (n) =>
        n.parent &&
        n.parent !== 'root' &&
        !['headwear', 'hair', 'backpack'].includes(n.name) &&
        !n.name.startsWith('tool.'),
    );
    for (const n of parts) {
      ctx.beginPath();
      ctx.moveTo(...project(n.pivot));
      ctx.lineTo(...project(byName[n.parent]));
      ctx.stroke();
    }
    for (const n of parts) {
      ctx.beginPath();
      ctx.arc(...project(n.pivot).slice(0, 2), u * 0.016, 0, Math.PI * 2);
      ctx.fill();
      ctx.stroke();
    }
  }
  return { foot, top, scale: u };
}
if (typeof module !== 'undefined') module.exports = drawBody;
