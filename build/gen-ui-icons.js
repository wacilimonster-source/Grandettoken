// 原生底栏与顶栏的线性图标：与 app/src/index.html 的 <symbol> 是同一份路径数据，
// 离线渲染成「白色 + 透明度」的 PNG 蒙版；原生端运行时按主题色着色并按屏幕像素重采样。
// 只依赖 Node 内置模块。运行：node build/gen-ui-icons.js
"use strict";
const fs = require("fs");
const path = require("path");
const zlib = require("zlib");

const outDir = path.join(__dirname, "..", "app", "desktop", "assets", "icons");
const SIZE = 64; // 蒙版边长：显示尺寸最大约 48px（15u × 250%），留足余量供 Lanczos 缩小
const SS = 4;    // 每个像素再分 4×4 采样，叠在解析抗锯齿上
const TAU = Math.PI * 2;

// viewBox 0 0 24 24；stroke-linecap / line-linejoin 均为 round。
const ICONS = {
  "svc-power": { width: 1.8, d: ["M12 3v9", "M6.2 6.2a8 8 0 1 0 11.6 0"] },
  "svc-power-off": { width: 1.8, d: ["M12 3v9", "M6.2 6.2a8 8 0 1 0 11.6 0", "m4 4 16 16"] },
  "svc-refresh": { width: 1.7, d: ["M20 11a8 8 0 1 0-2.35 5.65", "M20 4.5V11h-6.5"] },
  "svc-alert": { width: 1.7, d: ["M12 3.5 21 20H3L12 3.5Z", "M12 9v5M12 17.3v.2"] },
  "svc-info": { width: 1.6, d: ["M3 12a9 9 0 1 0 18 0a9 9 0 1 0-18 0", "M12 11v5M12 7.6v.2"] },
};

// SVG 椭圆弧 → 圆心与起止角（SVG 1.1 F.6.5），这里半径相等且不旋转。
function arcTo(x1, y1, rx, large, sweep, x2, y2) {
  const dx = (x1 - x2) / 2, dy = (y1 - y2) / 2;
  const lambda = (dx * dx + dy * dy) / (rx * rx);
  if (lambda > 1) rx *= Math.sqrt(lambda);
  let num = rx * rx - dx * dx - dy * dy;
  if (num < 0) num = 0;
  const factor = Math.sqrt(num / (dx * dx + dy * dy || 1));
  const sign = large !== sweep ? 1 : -1;
  // 圆心相对中点：cx' = sign·f·(rx·y1'/ry)，cy' = sign·f·(−ry·x1'/rx)；这里 ry = rx。
  const fx = sign * factor * dy;
  const fy = -sign * factor * dx;
  const cxp = fx, cyp = fy;
  const cxp2 = cxp + (x1 + x2) / 2, cyp2 = cyp + (y1 + y2) / 2;
  const theta1 = Math.atan2((y1 - cyp2) / rx, (x1 - cxp2) / rx);
  let delta = Math.atan2((y2 - cyp2) / rx, (x2 - cxp2) / rx) - theta1;
  if (!sweep && delta > 0) delta -= TAU;
  if (sweep && delta < 0) delta += TAU;
  return { cx: cxp2, cy: cyp2, r: rx, theta1, delta };
}

// 只认这几个线性图标用到的命令：M m L l H h V v A a Z。
function parsePath(d) {
  const tokens = d.match(/[MmLlHhVvAaZz]|-?\d*\.?\d+/g);
  const subpaths = [];
  let pts = null, closed = false, i = 0, x = 0, y = 0, sx = 0, sy = 0, cmd = "";
  const number = () => parseFloat(tokens[i++]);
  const finish = () => { if (pts && pts.length > 1) subpaths.push({ pts, closed }); pts = null; };
  while (i < tokens.length) {
    if (/[A-Za-z]/.test(tokens[i])) cmd = tokens[i++];
    const rel = cmd === cmd.toLowerCase();
    switch (cmd.toUpperCase()) {
      case "M": {
        finish();
        x = (rel ? x : 0) + number(); y = (rel ? y : 0) + number();
        pts = [[x, y]]; closed = false; sx = x; sy = y;
        cmd = rel ? "l" : "L"; // 后续隐式坐标按直线处理
        break;
      }
      case "L":
        x = (rel ? x : 0) + number(); y = (rel ? y : 0) + number(); pts.push([x, y]); break;
      case "H": x = (rel ? x : 0) + number(); pts.push([x, y]); break;
      case "V": y = (rel ? y : 0) + number(); pts.push([x, y]); break;
      case "A": {
        const rx = number(), ry = number(), rot = number(), large = number(), sweep = number();
        let nx, ny;
        if (rel) { nx = x + number(); ny = y + number(); } else { nx = number(); ny = number(); }
        const { cx, cy, r, theta1, delta } = arcTo(x, y, rx, large, sweep, nx, ny);
        const steps = Math.max(8, Math.ceil(Math.abs(delta) / (TAU / 64)));
        for (let s = 1; s <= steps; s++) {
          const a = theta1 + (delta * s) / steps;
          pts.push([cx + r * Math.cos(a), cy + r * Math.sin(a)]);
        }
        x = nx; y = ny;
        break;
      }
      case "Z":
        finish();
        subpaths[subpaths.length - 1].closed = true;
        x = sx; y = sy;
        break;
      default:
        throw new Error("unsupported path command " + cmd);
    }
  }
  finish();
  return subpaths;
}

function segDist(px, py, a, b) {
  const vx = b[0] - a[0], vy = b[1] - a[1];
  const wx = px - a[0], wy = py - a[1];
  const len = vx * vx + vy * vy;
  const t = len === 0 ? 0 : Math.min(1, Math.max(0, (wx * vx + wy * vy) / len));
  return Math.hypot(px - (a[0] + vx * t), py - (a[1] + vy * t));
}

function render(icon) {
  const subpaths = icon.d.flatMap(parsePath);
  const scale = SIZE / 24;
  const half = (icon.width / 2) * scale;
  const px = Buffer.alloc(SIZE * SIZE * 4);
  for (let y = 0; y < SIZE; y++) {
    for (let x = 0; x < SIZE; x++) {
      let cover = 0;
      for (let sy = 0; sy < SS; sy++) {
        for (let sx = 0; sx < SS; sx++) {
          const pxp = x + (sx + 0.5) / SS, pyp = y + (sy + 0.5) / SS;
          let dist = Infinity;
          for (const { pts, closed } of subpaths) {
            const n = pts.length;
            for (let k = 0; k < n - (closed ? 0 : 1); k++) {
              dist = Math.min(dist, segDist(pxp, pyp, [pts[k][0] * scale, pts[k][1] * scale],
                [pts[(k + 1) % n][0] * scale, pts[(k + 1) % n][1] * scale]));
            }
          }
          cover += Math.min(1, Math.max(0, half + 0.5 - dist));
        }
      }
      const i = (y * SIZE + x) * 4;
      px[i] = px[i + 1] = px[i + 2] = 255;
      px[i + 3] = Math.round((255 * cover) / (SS * SS));
    }
  }
  return px;
}

function crc32(buf) {
  let crc = 0xffffffff;
  for (const byte of buf) {
    let c = (crc ^ byte) & 0xff;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    crc = (crc >>> 8) ^ c;
  }
  return (crc ^ 0xffffffff) >>> 0;
}

function chunk(type, data) {
  const length = Buffer.alloc(4), crc = Buffer.alloc(4);
  length.writeUInt32BE(data.length);
  const body = Buffer.concat([Buffer.from(type, "ascii"), data]);
  crc.writeUInt32BE(crc32(body));
  return Buffer.concat([length, body, crc]);
}

function png(size, pixels) {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(size, 0);
  ihdr.writeUInt32BE(size, 4);
  ihdr[8] = 8;
  ihdr[9] = 6;
  const raw = Buffer.alloc(size * (size * 4 + 1));
  for (let y = 0; y < size; y++) {
    pixels.copy(raw, y * (size * 4 + 1) + 1, y * size * 4, (y + 1) * size * 4);
  }
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", ihdr),
    chunk("IDAT", zlib.deflateSync(raw, { level: 9 })),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

fs.mkdirSync(outDir, { recursive: true });
for (const [name, icon] of Object.entries(ICONS)) {
  fs.writeFileSync(path.join(outDir, `${name}.png`), png(SIZE, render(icon)));
  console.log(`  ${name}.png`);
}
