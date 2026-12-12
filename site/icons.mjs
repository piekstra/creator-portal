// The home-screen icons, drawn from icon.svg when the site is built. They are
// PNG because iOS takes no SVG there. icon.svg holds rectangles only, the first
// one its background; anything else stops the build rather than being drawn
// wrong. No packages.

import { deflateSync } from "node:zlib";

/** What the build writes, beside icon.svg. full: the background fills the square,
 * since the phone rounds it itself. inset: the shapes on it scaled about the
 * centre (a maskable icon keeps them inside its middle 80%). */
export const ICONS = [
  { file: "icon-192.png", size: 192 },
  { file: "icon-512.png", size: 512 },
  { file: "icon-maskable-512.png", size: 512, full: true, inset: 0.8 },
  { file: "apple-touch-icon.png", size: 180, full: true },
];

/** icon.svg's rectangles in drawing order, and its side. */
export function shapes(svg) {
  const box = svg.match(/viewBox="0 0 ([\d.]+) ([\d.]+)"/);
  if (!box || box[1] !== box[2]) throw new Error("icon.svg: a square viewBox from 0 0 is needed");
  const side = Number(box[1]);
  const fills = [];
  const rects = [];
  for (const [, close, name, attrs] of svg.matchAll(/<(\/?)([a-z]+)([^>]*)>/g)) {
    const a = Object.fromEntries([...attrs.matchAll(/([a-z-]+)="([^"]*)"/g)].map((m) => [m[1], m[2]]));
    if (name === "svg") continue;
    if (name === "g") {
      if (close) fills.pop();
      else fills.push(a.fill ?? fills.at(-1));
      continue;
    }
    if (name !== "rect" || close) throw new Error(`icon.svg: <${close}${name}> is not drawn here; use rectangles`);
    const fill = a.fill ?? fills.at(-1);
    if (!/^#[0-9a-f]{6}$/i.test(fill || "")) throw new Error(`icon.svg: a rectangle's fill must be #rrggbb, not ${fill}`);
    rects.push({ x: Number(a.x || 0), y: Number(a.y || 0), w: Number(a.width), h: Number(a.height), rx: Number(a.rx || 0), fill });
  }
  const bg = rects[0];
  if (!bg || bg.x || bg.y || bg.w !== side || bg.h !== side) throw new Error("icon.svg: the first rectangle must cover it");
  return { side, rects };
}

/** The icon as a PNG, size pixels square, each pixel the average of 4 by 4 samples. */
export function png(icon, size, { full = false, inset = 1 } = {}) {
  const k = size / icon.side;
  const mid = icon.side / 2;
  const N = 4;
  const px = new Float64Array(size * size * 4); // premultiplied, 0 to 1
  icon.rects.forEach((r, i) => {
    const s = i === 0 ? 1 : inset;
    const x0 = (mid + (r.x - mid) * s) * k;
    const y0 = (mid + (r.y - mid) * s) * k;
    const x1 = x0 + r.w * s * k;
    const y1 = y0 + r.h * s * k;
    const rx = i === 0 && full ? 0 : r.rx * s * k;
    const rgb = [1, 3, 5].map((j) => parseInt(r.fill.slice(j, j + 2), 16) / 255);
    const inside = (X, Y) => {
      if (X < x0 || X > x1 || Y < y0 || Y > y1) return false;
      const dx = Math.max(x0 + rx - X, X - (x1 - rx), 0);
      const dy = Math.max(y0 + rx - Y, Y - (y1 - rx), 0);
      return dx * dx + dy * dy <= rx * rx;
    };
    for (let y = Math.max(0, Math.floor(y0)); y < Math.min(size, Math.ceil(y1)); y++) {
      for (let x = Math.max(0, Math.floor(x0)); x < Math.min(size, Math.ceil(x1)); x++) {
        let hits = 0;
        for (let sy = 0; sy < N; sy++) for (let sx = 0; sx < N; sx++) if (inside(x + (sx + 0.5) / N, y + (sy + 0.5) / N)) hits++;
        const a = hits / (N * N);
        if (!a) continue;
        const o = (y * size + x) * 4;
        for (let c = 0; c < 3; c++) px[o + c] = rgb[c] * a + px[o + c] * (1 - a);
        px[o + 3] = a + px[o + 3] * (1 - a);
      }
    }
  });
  const rgba = Buffer.alloc(size * size * 4);
  for (let o = 0; o < rgba.length; o += 4) {
    const a = px[o + 3];
    for (let c = 0; c < 3; c++) rgba[o + c] = a ? Math.round((px[o + c] / a) * 255) : 0;
    rgba[o + 3] = Math.round(a * 255);
  }
  return encode(size, rgba);
}

const CRC = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let j = 0; j < 8; j++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
function crc32(bytes) {
  let c = 0xffffffff;
  for (const b of bytes) c = CRC[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

function chunk(type, data) {
  const body = Buffer.concat([Buffer.from(type, "ascii"), data]);
  const head = Buffer.alloc(4);
  head.writeUInt32BE(data.length);
  const tail = Buffer.alloc(4);
  tail.writeUInt32BE(crc32(body));
  return Buffer.concat([head, body, tail]);
}

/** A square RGBA image, 8 bits a channel, as PNG. */
function encode(size, rgba) {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(size, 0);
  ihdr.writeUInt32BE(size, 4);
  ihdr[8] = 8; // bits per channel
  ihdr[9] = 6; // RGBA
  const row = size * 4;
  const raw = Buffer.alloc((row + 1) * size);
  for (let y = 0; y < size; y++) rgba.copy(raw, y * (row + 1) + 1, y * row, (y + 1) * row);
  const signature = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  return Buffer.concat([signature, chunk("IHDR", ihdr), chunk("IDAT", deflateSync(raw, { level: 9 })), chunk("IEND", Buffer.alloc(0))]);
}
