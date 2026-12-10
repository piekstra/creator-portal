// Small SVG charts for the portal: lines over hours (gaps where no snapshot
// was stored, never drawn across) and bars. Every chart has a table view, a
// hover layer, and labels in text colours; series colours come from CSS
// variables so light and dark each use their own validated steps.
"use strict";

const Charts = (() => {
  const NS = "http://www.w3.org/2000/svg";
  const tooltip = () => document.getElementById("tooltip");

  function svg(tag, attrs, parent) {
    const el = document.createElementNS(NS, tag);
    for (const [k, v] of Object.entries(attrs || {})) el.setAttribute(k, v);
    if (parent) parent.appendChild(el);
    return el;
  }

  function el(tag, attrs, text) {
    const e = document.createElement(tag);
    for (const [k, v] of Object.entries(attrs || {})) e.setAttribute(k, v);
    if (text !== undefined && text !== null) e.textContent = String(text);
    return e;
  }

  const fmt = new Intl.NumberFormat();
  function num(v) {
    return v === null || v === undefined ? "not reported" : fmt.format(v);
  }

  function hourLabel(iso, withDay) {
    const d = new Date(iso);
    const day = d.toLocaleDateString(undefined, { month: "short", day: "numeric" });
    const time = d.toLocaleTimeString(undefined, { hour: "numeric" });
    return withDay ? `${day} ${time}` : day;
  }

  function niceMax(max) {
    if (!(max > 0)) return 1;
    const pow = Math.pow(10, Math.floor(Math.log10(max)));
    for (const m of [1, 2, 2.5, 5, 10]) if (m * pow >= max) return m * pow;
    return 10 * pow;
  }

  function showTip(evt, rows, title) {
    const t = tooltip();
    t.replaceChildren();
    if (title) t.appendChild(el("div", { class: "small muted" }, title));
    for (const r of rows) {
      const row = el("div", { class: "row" });
      if (r.color) {
        const sw = el("span", { class: "swatch" });
        sw.style.background = r.color;
        row.appendChild(sw);
      }
      row.appendChild(el("span", {}, r.label));
      row.appendChild(el("strong", {}, r.value));
      t.appendChild(row);
    }
    t.hidden = false;
    const x = Math.min(evt.clientX + 14, window.innerWidth - t.offsetWidth - 8);
    const y = Math.min(evt.clientY + 14, window.innerHeight - t.offsetHeight - 8);
    t.style.left = `${Math.max(8, x)}px`;
    t.style.top = `${Math.max(8, y)}px`;
  }

  function hideTip() {
    tooltip().hidden = true;
  }

  function legend(series) {
    const box = el("div", { class: "legend" });
    for (const s of series) {
      const item = el("span");
      const sw = el("span", { class: "swatch" });
      sw.style.background = s.color;
      item.append(sw, el("span", {}, s.label));
      box.appendChild(item);
    }
    return box;
  }

  // A card with a title, an optional note, a Chart/Table toggle and controls.
  function card(parent, { title, note, controls }) {
    const c = el("div", { class: "chart-card" });
    const head = el("div", { class: "chart-head" });
    head.appendChild(el("h3", {}, title));
    const ctl = el("div", { class: "controls" });
    for (const x of controls || []) ctl.appendChild(x);
    const toggle = el("button", { type: "button", "aria-pressed": "false" }, "Table");
    ctl.appendChild(toggle);
    head.appendChild(ctl);
    c.appendChild(head);
    if (note) c.appendChild(el("p", { class: "chart-note" }, note));
    const body = el("div");
    const table = el("div");
    table.hidden = true;
    c.append(body, table);
    toggle.addEventListener("click", () => {
      const on = toggle.getAttribute("aria-pressed") !== "true";
      toggle.setAttribute("aria-pressed", String(on));
      toggle.textContent = on ? "Chart" : "Table";
      body.hidden = on;
      table.hidden = !on;
    });
    parent.appendChild(c);
    return { card: c, body, table };
  }

  function dataTable(head, rows) {
    const t = el("table");
    const tr = el("tr");
    head.forEach((h, i) => tr.appendChild(el("th", i ? { class: "num" } : {}, h)));
    t.appendChild(el("thead")).appendChild(tr);
    const tb = el("tbody");
    for (const r of rows) {
      const row = el("tr");
      r.forEach((v, i) => row.appendChild(el("td", i ? { class: "num" } : {}, v)));
      tb.appendChild(row);
    }
    t.appendChild(tb);
    return t;
  }

  // Lines over `hours`. series: [{label, color, values}], values aligned to
  // hours with null for "no snapshot". One y axis, from zero.
  function lines(parent, { hours, series, height = 240, width = 800, title, note, controls, compact }) {
    const W = width, H = height, m = { t: 12, r: 16, b: 26, l: compact ? 40 : 56 };
    const iw = W - m.l - m.r, ih = H - m.t - m.b;
    const target = title ? card(parent, { title, note, controls }) : { body: parent, table: null };
    const n = hours.length;
    let max = 0;
    for (const s of series) for (const v of s.values) if (v !== null && v > max) max = v;
    const ymax = niceMax(max);
    const x = (i) => m.l + (n <= 1 ? iw / 2 : (i * iw) / (n - 1));
    const y = (v) => m.t + ih - (v / ymax) * ih;

    if (series.length > 1) target.body.appendChild(legend(series));
    const root = svg("svg", { class: "chart", viewBox: `0 0 ${W} ${H}`, role: "img", "aria-label": title || "chart" }, target.body);

    // Hours where no series has a stored value: shaded, so a gap reads as missing data.
    let start = -1;
    for (let i = 0; i <= n; i++) {
      const empty = i < n && series.every((s) => s.values[i] === null);
      if (empty && start < 0) start = i;
      if (!empty && start >= 0) {
        const x0 = start === 0 ? m.l : (x(start - 1) + x(start)) / 2;
        const x1 = i === n ? m.l + iw : (x(i - 1) + x(i)) / 2;
        svg("rect", { class: "gap", x: x0, y: m.t, width: Math.max(1, x1 - x0), height: ih }, root);
        start = -1;
      }
    }

    for (let k = 0; k <= 4; k++) {
      const v = (ymax * k) / 4;
      svg("line", { class: k ? "grid" : "axis", x1: m.l, x2: m.l + iw, y1: y(v), y2: y(v) }, root);
      svg("text", { x: m.l - 6, y: y(v) + 4, "text-anchor": "end" }, root).textContent = fmt.format(v);
    }
    const span = n ? new Date(hours[n - 1]) - new Date(hours[0]) : 0;
    const withDay = span <= 2 * 86400e3;
    const ticks = Math.min(n, compact ? 3 : 6);
    for (let k = 0; k < ticks; k++) {
      const i = ticks === 1 ? 0 : Math.round((k * (n - 1)) / (ticks - 1));
      const anchor = k === 0 ? "start" : k === ticks - 1 ? "end" : "middle";
      svg("text", { x: x(i), y: H - 6, "text-anchor": anchor }, root).textContent = hourLabel(hours[i], withDay);
    }

    for (const s of series) {
      let d = "";
      let run = 0;
      const lone = [];
      s.values.forEach((v, i) => {
        if (v === null) {
          if (run === 1) lone.push(i - 1);
          run = 0;
          return;
        }
        d += `${run ? "L" : "M"}${x(i).toFixed(1)},${y(v).toFixed(1)}`;
        run++;
      });
      if (run === 1) lone.push(n - 1);
      const path = svg("path", { d, fill: "none", "stroke-width": 2, "stroke-linejoin": "round", "stroke-linecap": "round" }, root);
      path.style.stroke = s.color;
      for (const i of lone) {
        const c = svg("circle", { cx: x(i), cy: y(s.values[i]), r: 4, "stroke-width": 2 }, root);
        c.style.fill = s.color;
        c.style.stroke = "var(--surface)";
      }
    }

    const cross = svg("line", { class: "crosshair", y1: m.t, y2: m.t + ih }, root);
    cross.style.display = "none";
    const dots = series.map((s) => {
      const c = svg("circle", { r: 4, "stroke-width": 2 }, root);
      c.style.fill = s.color;
      c.style.stroke = "var(--surface)";
      c.style.display = "none";
      return c;
    });
    const hit = svg("rect", { class: "hit", x: m.l, y: m.t, width: iw, height: ih }, root);
    hit.addEventListener("mousemove", (evt) => {
      if (!n) return;
      const box = root.getBoundingClientRect();
      const px = ((evt.clientX - box.left) / box.width) * W;
      const i = Math.max(0, Math.min(n - 1, Math.round(((px - m.l) / iw) * (n - 1))));
      cross.setAttribute("x1", x(i));
      cross.setAttribute("x2", x(i));
      cross.style.display = "";
      series.forEach((s, k) => {
        const v = s.values[i];
        dots[k].style.display = v === null ? "none" : "";
        if (v !== null) {
          dots[k].setAttribute("cx", x(i));
          dots[k].setAttribute("cy", y(v));
        }
      });
      const rows = series
        .map((s) => ({ label: s.label, color: s.color, v: s.values[i] }))
        .sort((a, b) => (b.v ?? -1) - (a.v ?? -1))
        .map((r) => ({ label: r.label, color: r.color, value: r.v === null ? "no snapshot" : fmt.format(r.v) }));
      showTip(evt, rows, hourLabel(hours[i], true));
    });
    hit.addEventListener("mouseleave", () => {
      cross.style.display = "none";
      dots.forEach((d) => (d.style.display = "none"));
      hideTip();
    });

    if (target.table) {
      const rows = [];
      hours.forEach((h, i) => {
        if (series.some((s) => s.values[i] !== null)) {
          rows.push([hourLabel(h, true), ...series.map((s) => (s.values[i] === null ? "no snapshot" : fmt.format(s.values[i])))]);
        }
      });
      target.table.appendChild(rows.length ? dataTable(["Hour", ...series.map((s) => s.label)], rows) : el("p", { class: "muted" }, "No snapshot stored in this range."));
    }
    return root;
  }

  // Vertical bars. items: [{label, value, tip: [[k, v]...]}]; value null = no bar.
  function bars(parent, { items, color, title, note, controls, valueLabel, height = 220, head }) {
    const W = 800, H = height, m = { t: 16, r: 12, b: 26, l: 56 };
    const iw = W - m.l - m.r, ih = H - m.t - m.b;
    const target = card(parent, { title, note, controls });
    const max = niceMax(Math.max(0, ...items.map((i) => i.value ?? 0)));
    const root = svg("svg", { class: "chart", viewBox: `0 0 ${W} ${H}`, role: "img", "aria-label": title }, target.body);
    const y = (v) => m.t + ih - (v / max) * ih;
    for (let k = 0; k <= 4; k++) {
      const v = (max * k) / 4;
      svg("line", { class: k ? "grid" : "axis", x1: m.l, x2: m.l + iw, y1: y(v), y2: y(v) }, root);
      svg("text", { x: m.l - 6, y: y(v) + 4, "text-anchor": "end" }, root).textContent = fmt.format(v);
    }
    const slot = iw / Math.max(1, items.length);
    const bw = Math.min(24, slot - 2);
    items.forEach((it, i) => {
      const cx = m.l + slot * i + slot / 2;
      const every = Math.ceil(items.length / 12);
      if (i % every === 0) svg("text", { x: cx, y: H - 6, "text-anchor": "middle" }, root).textContent = it.label;
      if (it.value !== null && it.value > 0) {
        const top = y(it.value), base = y(0), r = Math.min(4, (base - top) / 2, bw / 2);
        const x0 = cx - bw / 2, x1 = cx + bw / 2;
        const d = `M${x0},${base}V${top + r}Q${x0},${top} ${x0 + r},${top}H${x1 - r}Q${x1},${top} ${x1},${top + r}V${base}Z`;
        const bar = svg("path", { d }, root);
        bar.style.fill = color;
      }
      const hit = svg("rect", { class: "hit", x: m.l + slot * i, y: m.t, width: slot, height: ih }, root);
      hit.addEventListener("mousemove", (evt) =>
        showTip(evt, (it.tip || [[valueLabel, num(it.value)]]).map(([k, v]) => ({ label: k, value: v })), it.title || it.label),
      );
      hit.addEventListener("mouseleave", hideTip);
    });
    const cols = head || ["", valueLabel];
    target.table.appendChild(dataTable(cols, items.map((it) => it.row || [it.title || it.label, num(it.value)])));
    return root;
  }

  // Horizontal bars with the value written at each bar's end.
  function hbars(parent, { items, color, title, note, controls, valueLabel, head }) {
    const rowH = 30, W = 800, m = { t: 6, r: 90, b: 6, l: 200 };
    const H = m.t + m.b + rowH * Math.max(1, items.length);
    const iw = W - m.l - m.r;
    const target = card(parent, { title, note, controls });
    const max = Math.max(1, ...items.map((i) => i.value ?? 0));
    const root = svg("svg", { class: "chart", viewBox: `0 0 ${W} ${H}`, role: "img", "aria-label": title }, target.body);
    svg("line", { class: "axis", x1: m.l, x2: m.l, y1: m.t, y2: H - m.b }, root);
    items.forEach((it, i) => {
      const cy = m.t + rowH * i + rowH / 2;
      const name = svg("text", { class: "label", x: m.l - 8, y: cy + 4, "text-anchor": "end" }, root);
      name.textContent = it.label.length > 28 ? it.label.slice(0, 27) + "…" : it.label;
      const w = it.value ? (it.value / max) * iw : 0;
      if (w > 0) {
        const bh = 18, r = Math.min(4, w / 2), y0 = cy - bh / 2, x1 = m.l + w;
        const d = `M${m.l},${y0}H${x1 - r}Q${x1},${y0} ${x1},${y0 + r}V${y0 + bh - r}Q${x1},${y0 + bh} ${x1 - r},${y0 + bh}H${m.l}Z`;
        svg("path", { d }, root).style.fill = color;
      }
      svg("text", { class: "label", x: m.l + w + 6, y: cy + 4 }, root).textContent = num(it.value);
      const hit = svg("rect", { class: "hit", x: 0, y: cy - rowH / 2, width: W, height: rowH }, root);
      hit.addEventListener("mousemove", (evt) =>
        showTip(evt, (it.tip || [[valueLabel, num(it.value)]]).map(([k, v]) => ({ label: k, value: v })), it.label),
      );
      hit.addEventListener("mouseleave", hideTip);
    });
    target.table.appendChild(dataTable(head || ["", valueLabel], items.map((it) => it.row || [it.label, num(it.value)])));
    return root;
  }

  return { lines, bars, hbars, card, dataTable, legend, num, hourLabel, el };
})();
