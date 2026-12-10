// Dot-matrix figures, the way the panel draws digits: a 5x7 grid of LEDs per
// character, lit and unlit. Display only: the element carries the real text
// for screen readers (role="img" and aria-label). Colours come from the
// skin's CSS (svg.led .on / .off), so a theme change needs no redraw.

import { s } from "../../core/dom.js";

const GLYPHS = {
  0: ["01110", "10001", "10011", "10101", "11001", "10001", "01110"],
  1: ["00100", "01100", "00100", "00100", "00100", "00100", "01110"],
  2: ["01110", "10001", "00001", "00010", "00100", "01000", "11111"],
  3: ["11111", "00010", "00100", "00010", "00001", "10001", "01110"],
  4: ["00010", "00110", "01010", "10010", "11111", "00010", "00010"],
  5: ["11111", "10000", "11110", "00001", "00001", "10001", "01110"],
  6: ["00110", "01000", "10000", "11110", "10001", "10001", "01110"],
  7: ["11111", "00001", "00010", "00100", "01000", "01000", "01000"],
  8: ["01110", "10001", "10001", "01110", "10001", "10001", "01110"],
  9: ["01110", "10001", "10001", "01111", "00001", "00010", "01100"],
  ",": ["00", "00", "00", "00", "11", "01", "10"],
  ".": ["0", "0", "0", "0", "0", "0", "1"],
  ":": ["0", "0", "1", "0", "1", "0", "0"],
  "—": ["00000", "00000", "00000", "11111", "00000", "00000", "00000"],
  "-": ["000", "000", "000", "111", "000", "000", "000"],
  K: ["10001", "10010", "10100", "11000", "10100", "10010", "10001"],
  M: ["10001", "11011", "10101", "10101", "10001", "10001", "10001"],
  " ": ["000", "000", "000", "000", "000", "000", "000"],
};

/**
 * text: what to draw (digits, separators, K, M, a dash); label: what a screen
 * reader hears (empty hides it); dot: LED pitch in px; unlit: draw the dark
 * LEDs too.
 */
export function led(text, { label, dot = 6, unlit = true, cls = "" } = {}) {
  const chars = [...String(text)].map((c) => GLYPHS[c] || GLYPHS[" "]);
  const cols = chars.reduce((n, g) => n + g[0].length + 1, -1);
  const W = Math.max(1, cols) * dot;
  const H = 7 * dot;
  const hidden = label === "";
  const root = s("svg", {
    class: `led ${cls}`.trim(),
    viewBox: `0 0 ${W} ${H}`,
    width: W,
    height: H,
    role: hidden ? undefined : "img",
    "aria-label": hidden ? undefined : label || String(text),
    "aria-hidden": hidden ? "true" : undefined,
  });
  const r = dot * 0.36;
  let x0 = 0;
  for (const g of chars) {
    g.forEach((row, y) => {
      [...row].forEach((bit, x) => {
        if (bit === "1" || unlit) s("circle", { cx: (x0 + x) * dot + dot / 2, cy: y * dot + dot / 2, r, class: bit === "1" ? "on" : "off" }, root);
      });
    });
    x0 += g[0].length + 1;
  }
  return root;
}

/** The brand: a tiny 8x8 panel with a sun, a hill and a sea, drawn in SVG. */
export function logo(size = 22) {
  const rows = ["........", ".yy.....", ".yy..bb.", "....bbbb", "...bbbbb", "..gggggg", ".ggggggg", "gggggggg"];
  const svg = s("svg", { viewBox: "0 0 8 8", width: size, height: size, "aria-hidden": "true" });
  rows.forEach((r, y) =>
    [...r].forEach((c, x) => {
      s("rect", { x: x + 0.08, y: y + 0.08, width: 0.84, height: 0.84, rx: 0.2, class: c === "." ? "px-off" : `px-${c}` }, svg);
    }),
  );
  return svg;
}
