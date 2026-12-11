// Charts for every skin: SVG drawn from the data with code. One axis per
// chart, from zero. A line breaks at an hour with no snapshot and the hour is
// shaded: nothing is interpolated. A series read every few hours (`every`)
// draws a line from one reading to the next; the hours between have no
// value of their own, and a longer wait is a gap. Every chart has a hover layer that also
// answers the keyboard, and a table twin (chartCard). Colours come from CSS
// variables each skin defines for light and dark; text never wears them.

import { h, s } from "./dom.js";
import { fmt, compact, hourLabel, isNum } from "./format.js";

// ---- tooltip -----------------------------------------------------------------

let tipEl = null;
function tip() {
  if (!tipEl) {
    tipEl = h("div", { class: "cp-tooltip", role: "tooltip", hidden: true });
    document.body.append(tipEl);
  }
  return tipEl;
}

/** rows: [{label, value, color?}]; values lead, labels follow. */
export function showTip(at, title, rows) {
  const t = tip();
  t.replaceChildren();
  if (title) t.append(h("div", { class: "cp-tt-title" }, title));
  for (const r of rows || []) {
    const key = h("span", { class: "cp-tt-key" });
    if (r.color) key.style.background = r.color;
    t.append(h("div", { class: "cp-tt-row" }, r.color ? key : null, h("strong", {}, r.value), h("span", {}, r.label)));
  }
  t.hidden = false;
  let cx, cy;
  if (at instanceof Element) {
    const b = at.getBoundingClientRect();
    cx = b.left + b.width / 2;
    cy = b.top;
  } else {
    cx = at.clientX;
    cy = at.clientY;
  }
  const x = Math.min(cx + 14, window.innerWidth - t.offsetWidth - 8);
  const y = Math.min(cy + 14, window.innerHeight - t.offsetHeight - 8);
  t.style.left = `${Math.max(8, x)}px`;
  t.style.top = `${Math.max(8, y)}px`;
}
export const hideTip = () => {
  if (tipEl) tipEl.hidden = true;
};

// ---- helpers -----------------------------------------------------------------

export function niceMax(max) {
  if (!(max > 0)) return 1;
  const pow = Math.pow(10, Math.floor(Math.log10(max)));
  for (const m of [1, 2, 2.5, 5, 10]) if (m * pow >= max) return m * pow;
  return 10 * pow;
}
/**
 * How many equal steps split 0..max so every tick is a round number
 * (25 in 5 steps of 5, never 4 of 6.25). Compact axes take 2 or 1.
 */
export function axisSteps(max, compact = false) {
  const round = (st) => {
    const p = Math.pow(10, Math.floor(Math.log10(st)));
    return (compact ? [1, 2, 2.5, 5, 10] : [1, 2, 5, 10]).some((x) => Math.abs(st / p - x) < 1e-9);
  };
  const options = compact ? [2, 1] : [4, 5];
  return options.find((n) => max > 0 && round(max / n)) ?? options[0];
}
const tick = (v, max) => (max >= 10000 ? compact.format(v) : fmt.format(v));
const widthOf = (parent, fallback = 760) => Math.max(240, Math.round(parent.getBoundingClientRect().width) || fallback);

/** For each hour, whether it has a reading or lies between two readings at most `every` hours apart. */
export function covered(values, every = 1) {
  const out = values.map(isNum);
  let last = -1;
  values.forEach((v, i) => {
    if (!isNum(v)) return;
    if (last >= 0 && i - last <= every) out.fill(true, last + 1, i);
    last = i;
  });
  return out;
}
const coveredOf = (sr) => (sr._covered ??= covered(sr.values, sr.every || 1));

/** The path of one series, broken where readings are more than `every` hours apart, and the lone points. */
export function pathFor(values, x, y, every = 1) {
  let d = "";
  let run = 0;
  let last = -1;
  const lone = [];
  values.forEach((v, i) => {
    if (!isNum(v)) return;
    if (last >= 0 && i - last > every) {
      if (run === 1) lone.push(last);
      run = 0;
    }
    d += `${run ? "L" : "M"}${x(i).toFixed(1)},${y(v).toFixed(1)}`;
    run++;
    last = i;
  });
  if (run === 1) lone.push(last);
  return { d, lone };
}

/** A series' value at an hour in words. `partial` holds the hours whose snapshot read only some posts. */
export const said = (sr, hours, i) =>
  isNum(sr.values[i]) ? fmt.format(sr.values[i]) : sr.partial?.has(hours[i]) ? "some posts not read" : coveredOf(sr)[i] ? `between readings, every ${sr.every} hours` : "no snapshot";

/** [start, end) index ranges where no series has a reading or lies between two: the shaded gaps. */
export function gaps(n, series) {
  const out = [];
  let start = -1;
  for (let i = 0; i <= n; i++) {
    const empty = i < n && series.every((sr) => !coveredOf(sr)[i]);
    if (empty && start < 0) start = i;
    if (!empty && start >= 0) {
      out.push([start, i]);
      start = -1;
    }
  }
  return out;
}

/** Arrow keys step through `count` positions; Escape or blur hides. */
function keyboard(root, count, show, hide) {
  root.setAttribute("tabindex", "0");
  let at = -1;
  root.addEventListener("keydown", (e) => {
    if (!count) return;
    if (e.key === "ArrowRight" || e.key === "ArrowDown") at = Math.min(count - 1, at + 1);
    else if (e.key === "ArrowLeft" || e.key === "ArrowUp") at = at < 0 ? count - 1 : Math.max(0, at - 1);
    else if (e.key === "Home") at = 0;
    else if (e.key === "End") at = count - 1;
    else if (e.key === "Escape") {
      at = -1;
      hide();
      return;
    } else return;
    e.preventDefault();
    show(at);
  });
  root.addEventListener("focus", () => {
    if (at < 0) at = count - 1;
    if (count) show(at);
  });
  root.addEventListener("blur", hide);
}

// ---- sparkline ---------------------------------------------------------------

/** One series on its own scale, gaps broken, no axes: the number it belongs to is printed beside it. */
export function sparkline(values, { color = "var(--accent)", width = 88, height = 24, cls = "cp-spark", wash = false, zero = false, every = 1 } = {}) {
  const root = s("svg", { class: cls, viewBox: `0 0 ${width} ${height}`, preserveAspectRatio: "none", "aria-hidden": "true" });
  const vals = (values || []).filter(isNum);
  if (!vals.length) return root;
  const lo = zero ? 0 : Math.min(...vals);
  const hi = Math.max(...vals);
  const pad = 2;
  const n = values.length;
  const x = (i) => (n <= 1 ? width / 2 : (i * (width - 2 * pad)) / (n - 1) + pad);
  const y = (v) => (hi === lo ? height / 2 : height - pad - ((v - lo) / (hi - lo)) * (height - 2 * pad));
  if (wash) {
    let run = [];
    const flush = () => {
      if (run.length > 1) {
        const a = run.map((i) => `${x(i).toFixed(1)},${y(values[i]).toFixed(1)}`).join("L");
        const p = s("path", { d: `M${x(run[0])},${height}L${a}L${x(run.at(-1))},${height}Z`, class: "cp-wash" }, root);
        p.style.fill = color;
      }
      run = [];
    };
    const joined = covered(values, every);
    values.forEach((v, i) => (isNum(v) ? run.push(i) : joined[i] ? null : flush()));
    flush();
  }
  const { d, lone } = pathFor(values, x, y, every);
  const p = s("path", { d, fill: "none", "stroke-width": 1.5, "stroke-linejoin": "round", "stroke-linecap": "round", "vector-effect": "non-scaling-stroke" }, root);
  p.style.stroke = color;
  for (const i of lone) s("circle", { cx: x(i), cy: y(values[i]), r: 1.6 }, root).style.fill = color;
  return root;
}

// ---- card with a table twin ---------------------------------------------------

/**
 * A chart card: title, note, optional controls, and a Chart/Table switch.
 * Returns {card, body, table}; draw the chart into body and the table into table.
 */
export function chartCard(parent, { title, note, controls = [], cls = "" }) {
  const c = h("section", { class: `cp-card ${cls}`.trim() });
  const bChart = h("button", { type: "button", "aria-pressed": "true" }, "Chart");
  const bTable = h("button", { type: "button", "aria-pressed": "false" }, "Table");
  const sw = h("div", { class: "cp-seg", role: "group", "aria-label": `${title}: chart or table` }, bChart, bTable);
  const body = h("div", { class: "cp-card-body" });
  const table = h("div", { class: "cp-card-body cp-table-scroll", hidden: true });
  const set = (t) => {
    bChart.setAttribute("aria-pressed", String(!t));
    bTable.setAttribute("aria-pressed", String(t));
    body.hidden = t;
    table.hidden = !t;
  };
  bChart.addEventListener("click", () => set(false));
  bTable.addEventListener("click", () => set(true));
  c.append(h("div", { class: "cp-card-head" }, h("h3", {}, title), h("div", { class: "cp-card-tools" }, ...controls, sw)));
  if (note) c.append(h("p", { class: "cp-card-note" }, note));
  c.append(body, table);
  parent.append(c);
  return { card: c, body, table };
}

/** A table twin for a chart. The first column heads each row; the others
 * align right as numbers, except the columns named in `text`. */
export function dataTable(head, rows, { cls = "cp-data", text = [] } = {}) {
  const num = head.map((_, i) => i > 0 && !text.includes(i));
  return h(
    "table",
    { class: cls },
    h("thead", {}, h("tr", {}, head.map((x, i) => h("th", { class: num[i] ? "num" : "", scope: "col" }, x)))),
    h("tbody", {}, rows.map((r) => h("tr", {}, r.map((v, i) => h(i ? "td" : "th", { class: num[i] ? "num" : "", scope: i ? undefined : "row" }, v))))),
  );
}

/** A legend: a key that mirrors the mark (line or rect) beside each name. */
export function legend(series, { mark = "line" } = {}) {
  return h(
    "div",
    { class: "cp-legend" },
    series.map((sr) => {
      const key = h("span", { class: mark === "line" ? "cp-key-line" : "cp-key-rect" });
      key.style.background = sr.color;
      return h("span", { class: "cp-legend-item" }, key, sr.label);
    }),
  );
}

// ---- lines over hours ---------------------------------------------------------

/**
 * series: [{label, color, values, every}] with values aligned to hours, null
 * for "no snapshot"; `every`, the hours between the series' readings. One y axis from zero. End labels name each series at its last
 * value when there are at most four; a legend is added for two or more.
 */
export function lines(parent, { hours, series, width, height = 240, compactAxis = false, endLabels = series.length <= 4, ariaLabel = "chart", legendFor = series.length > 1 && !endLabels }) {
  width = width || widthOf(parent);
  if (legendFor) parent.append(legend(series));
  const m = { t: 14, r: endLabels ? 96 : 14, b: 26, l: compactAxis ? 34 : 48 };
  const W = width;
  const H = height;
  const iw = W - m.l - m.r;
  const ih = H - m.t - m.b;
  const n = hours.length;
  let max = 0;
  for (const sr of series) for (const v of sr.values) if (isNum(v) && v > max) max = v;
  const ymax = niceMax(max);
  const x = (i) => m.l + (n <= 1 ? iw / 2 : (i * iw) / (n - 1));
  const y = (v) => m.t + ih - (v / ymax) * ih;
  const root = s("svg", { class: "cp-chart", viewBox: `0 0 ${W} ${H}`, role: "img", "aria-label": ariaLabel });

  for (const [a, b] of gaps(n, series)) {
    const x0 = a === 0 ? m.l : (x(a - 1) + x(a)) / 2;
    const x1 = b === n ? m.l + iw : (x(b - 1) + x(b)) / 2;
    s("rect", { class: "cp-gap", x: x0, y: m.t, width: Math.max(1, x1 - x0), height: ih }, root);
  }
  const steps = axisSteps(ymax, compactAxis);
  for (let k = 0; k <= steps; k++) {
    const v = (ymax * k) / steps;
    s("line", { class: k ? "cp-grid" : "cp-axis", x1: m.l, x2: m.l + iw, y1: y(v), y2: y(v) }, root);
    s("text", { x: m.l - 6, y: y(v) + 4, "text-anchor": "end" }, root).textContent = tick(v, ymax);
  }
  const ticks = Math.min(n, compactAxis ? 2 : 5);
  const span = n ? new Date(hours[n - 1]) - new Date(hours[0]) : 0;
  for (let k = 0; k < ticks; k++) {
    const i = ticks === 1 ? 0 : Math.round((k * (n - 1)) / (ticks - 1));
    const anchor = k === 0 ? "start" : k === ticks - 1 ? "end" : "middle";
    const withDay = span > 20 * 3600e3 || k === 0;
    s("text", { x: x(i), y: H - 7, "text-anchor": anchor }, root).textContent = hourLabel(hours[i], withDay);
  }
  for (const sr of series) {
    const { d, lone } = pathFor(sr.values, x, y, sr.every || 1);
    const p = s("path", { d, fill: "none", class: "cp-line", "stroke-width": 2, "stroke-linejoin": "round", "stroke-linecap": "round" }, root);
    p.style.stroke = sr.color;
    for (const i of lone) {
      const c = s("circle", { cx: x(i), cy: y(sr.values[i]), r: 4, "stroke-width": 2, class: "cp-dot" }, root);
      c.style.fill = sr.color;
    }
    if (endLabels) {
      const last = sr.values.reduce((a, v, i) => (isNum(v) ? i : a), -1);
      if (last >= 0) {
        const c = s("circle", { cx: x(last), cy: y(sr.values[last]), r: 4, "stroke-width": 2, class: "cp-dot" }, root);
        c.style.fill = sr.color;
        s("text", { class: "cp-label", x: x(last) + 9, y: y(sr.values[last]) - 2 }, root).textContent = fmt.format(sr.values[last]);
        s("text", { x: x(last) + 9, y: y(sr.values[last]) + 11 }, root).textContent = sr.label;
      }
    }
  }
  const cross = s("line", { class: "cp-cross", y1: m.t, y2: m.t + ih }, root);
  cross.style.display = "none";
  const dots = series.map((sr) => {
    const c = s("circle", { r: 4, "stroke-width": 2, class: "cp-dot" }, root);
    c.style.fill = sr.color;
    c.style.display = "none";
    return c;
  });
  const showAt = (i, at) => {
    cross.setAttribute("x1", x(i));
    cross.setAttribute("x2", x(i));
    cross.style.display = "";
    series.forEach((sr, k) => {
      const v = sr.values[i];
      dots[k].style.display = isNum(v) ? "" : "none";
      if (isNum(v)) {
        dots[k].setAttribute("cx", x(i));
        dots[k].setAttribute("cy", y(v));
      }
    });
    showTip(
      at,
      hourLabel(hours[i]),
      series
        .map((sr) => ({ color: sr.color, label: sr.label, v: sr.values[i], said: said(sr, hours, i) }))
        .sort((a, b) => (b.v ?? -1) - (a.v ?? -1))
        .map((r) => ({ color: r.color, label: r.label, value: r.said })),
    );
  };
  const hide = () => {
    cross.style.display = "none";
    dots.forEach((d) => (d.style.display = "none"));
    hideTip();
  };
  const hit = s("rect", { class: "cp-hit", x: m.l, y: m.t, width: Math.max(0, iw), height: Math.max(0, ih) }, root);
  hit.addEventListener("pointermove", (evt) => {
    if (!n) return;
    const box = root.getBoundingClientRect();
    const px = ((evt.clientX - box.left) / box.width) * W;
    showAt(Math.max(0, Math.min(n - 1, Math.round(((px - m.l) / iw) * (n - 1)))), evt);
  });
  hit.addEventListener("pointerleave", hide);
  keyboard(root, n, (i) => showAt(i, cross), hide);
  parent.append(root);
  return root;
}

/** The table twin of `lines`: every hour, and why where there is no number. */
export function linesTable(hours, series) {
  return dataTable(
    ["Hour", ...series.map((sr) => sr.label)],
    hours.map((hr, i) => [hourLabel(hr), ...series.map((sr) => said(sr, hours, i))]),
  );
}

// ---- bars ---------------------------------------------------------------------

/** Horizontal bars, value at each bar's end. items: [{label, value, tip:[{label,value}]}]; null reads "not reported". */
export function hbars(parent, { items, color = "var(--accent)", ariaLabel = "bars", labelWidth = 150 }) {
  const rowH = 30;
  const W = widthOf(parent);
  const m = { t: 4, r: 96, b: 4, l: labelWidth };
  const H = m.t + m.b + rowH * Math.max(1, items.length);
  const iw = W - m.l - m.r;
  const max = Math.max(1, ...items.map((i) => i.value ?? 0));
  const root = s("svg", { class: "cp-chart", viewBox: `0 0 ${W} ${H}`, role: "img", "aria-label": ariaLabel });
  s("line", { class: "cp-axis", x1: m.l, x2: m.l, y1: m.t, y2: H - m.b }, root);
  const bars = [];
  items.forEach((it, i) => {
    const cy = m.t + rowH * i + rowH / 2;
    const name = it.label.length > 24 ? `${it.label.slice(0, 23)}…` : it.label;
    s("text", { class: "cp-label", x: m.l - 10, y: cy + 4, "text-anchor": "end" }, root).textContent = name;
    const w = it.value ? (it.value / max) * iw : 0;
    let bar = null;
    if (w > 0) {
      const bh = 16;
      const r = Math.min(4, w / 2);
      const y0 = cy - bh / 2;
      const x1 = m.l + w;
      bar = s("path", { class: "cp-bar", d: `M${m.l},${y0}H${x1 - r}Q${x1},${y0} ${x1},${y0 + r}V${y0 + bh - r}Q${x1},${y0 + bh} ${x1 - r},${y0 + bh}H${m.l}Z` }, root);
      bar.style.fill = color;
    }
    s("text", { class: "cp-label", x: m.l + w + 7, y: cy + 4 }, root).textContent = isNum(it.value) ? fmt.format(it.value) : "not reported";
    const hit = s("rect", { class: "cp-hit", x: 0, y: cy - rowH / 2, width: W, height: rowH }, root);
    hit.addEventListener("pointermove", (evt) => {
      bar?.classList.add("on");
      showTip(evt, it.label, it.tip);
    });
    hit.addEventListener("pointerleave", () => {
      bar?.classList.remove("on");
      hideTip();
    });
    bars.push({ hit, bar, it });
  });
  keyboard(
    root,
    items.length,
    (i) => {
      bars.forEach((b, k) => b.bar?.classList.toggle("on", k === i));
      showTip(bars[i].hit, bars[i].it.label, bars[i].it.tip);
    },
    () => {
      bars.forEach((b) => b.bar?.classList.remove("on"));
      hideTip();
    },
  );
  parent.append(root);
  return root;
}

/** Columns over categories (posting hour). items: [{label, title, value, tip}]; null draws no column. */
export function columns(parent, { items, color = "var(--accent)", ariaLabel = "columns", height = 200, every = 3, rule = null }) {
  const W = widthOf(parent);
  const ruled = rule && isNum(rule.value);
  const key = ruled ? 16 : 0; // a line above the plot for what the threshold is
  const H = height + key;
  const m = { t: 12 + key, r: 8, b: 24, l: 40 };
  const iw = W - m.l - m.r;
  const ih = H - m.t - m.b;
  const max = niceMax(Math.max(0, rule?.value ?? 0, ...items.map((i) => i.value ?? 0)));
  const y = (v) => m.t + ih - (v / max) * ih;
  const root = s("svg", { class: "cp-chart", viewBox: `0 0 ${W} ${H}`, role: "img", "aria-label": ariaLabel });
  const steps = axisSteps(max);
  for (let k = 0; k <= steps; k++) {
    const v = (max * k) / steps;
    s("line", { class: k ? "cp-grid" : "cp-axis", x1: m.l, x2: m.l + iw, y1: y(v), y2: y(v) }, root);
    s("text", { x: m.l - 6, y: y(v) + 4, "text-anchor": "end" }, root).textContent = fmt.format(v);
  }
  if (ruled) {
    s("line", { class: "cp-rule", x1: m.l, x2: m.l + iw, y1: y(rule.value), y2: y(rule.value) }, root);
    s("line", { class: "cp-rule", x1: m.l, x2: m.l + 18, y1: 9, y2: 9 }, root);
    s("text", { x: m.l + 24, y: 13 }, root).textContent = rule.label;
  }
  const slot = iw / Math.max(1, items.length);
  const bw = Math.min(20, slot - 2);
  const cols = [];
  items.forEach((it, i) => {
    const cx = m.l + slot * i + slot / 2;
    if (i % every === 0) s("text", { x: cx, y: H - 7, "text-anchor": "middle" }, root).textContent = it.label;
    let bar = null;
    if (isNum(it.value) && it.value > 0) {
      const top = y(it.value);
      const base = y(0);
      const r = Math.min(4, (base - top) / 2, bw / 2);
      const x0 = cx - bw / 2;
      const x1 = cx + bw / 2;
      bar = s("path", { class: "cp-bar", d: `M${x0},${base}V${top + r}Q${x0},${top} ${x0 + r},${top}H${x1 - r}Q${x1},${top} ${x1},${top + r}V${base}Z` }, root);
      bar.style.fill = color;
    }
    const hit = s("rect", { class: "cp-hit", x: m.l + slot * i, y: m.t, width: slot, height: ih }, root);
    hit.addEventListener("pointermove", (evt) => {
      bar?.classList.add("on");
      showTip(evt, it.title || it.label, it.tip);
    });
    hit.addEventListener("pointerleave", () => {
      bar?.classList.remove("on");
      hideTip();
    });
    cols.push({ hit, bar, it });
  });
  keyboard(
    root,
    items.length,
    (i) => {
      cols.forEach((c, k) => c.bar?.classList.toggle("on", k === i));
      showTip(cols[i].hit, cols[i].it.title || cols[i].it.label, cols[i].it.tip);
    },
    () => {
      cols.forEach((c) => c.bar?.classList.remove("on"));
      hideTip();
    },
  );
  parent.append(root);
  return root;
}
