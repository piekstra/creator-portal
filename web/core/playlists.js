// The Playlists view's body, the same in every skin (each wraps it in its
// own frame and styles the cp-pl-* classes). Reads /api/playlists, which
// runs no tool; the two refresh buttons are the only things that do.

import { h, icon, ICONS } from "./dom.js";
import { api } from "./api.js";
import { artImg } from "./art.js";
import { href } from "./router.js";
import { chartCard, columns, dataTable } from "./charts.js";
import { player, HOLD_S } from "./player.js";
import { num, readAt, toast, dialog } from "./ui.js";
import { fmt, count, plural } from "./format.js";

const itemsFor = (list) =>
  list.items.map((it) => ({
    slug: it.design || it.suggested || null,
    variant: it.variant || "art",
    title: it.title || (it.post_id ? `Post ${it.post_id}` : null),
  }));

/** The flow tool names items by gallery id and slug; show the portal's titles. */
const titler = (list) => {
  const by = new Map(list.items.map((it) => [String(it.post_id), it.title]));
  return (id, fallback) => by.get(String(id)) || fallback || String(id);
};

function totalsRow(t) {
  return h(
    "div",
    { class: "cp-pl-totals" },
    h("span", {}, num(t.totals?.views), " views"),
    h("span", {}, num(t.totals?.likes), " likes"),
    h("span", {}, num(t.totals?.comments), " comments"),
    t.as_of ? h("span", { class: "cp-read", title: "The oldest reading among these items" }, "oldest ", readAt(t.as_of)) : h("span", { class: "cp-muted" }, "no item stored yet"),
  );
}

function strip(m, list) {
  return h(
    "ol",
    { class: "cp-pl-strip" },
    list.items.map((it, i) => {
      const slug = it.design || it.suggested;
      const name = it.title || (it.post_id ? `Post ${it.post_id}` : "An item with no id");
      const tip = `${i + 1}. ${name}: ${it.counts ? `${count(it.counts.views)} views` : "not stored"}`;
      const art = artImg(m, slug, { variant: it.variant || "art", cls: "cp-pl-thumb", label: String(i + 1) });
      const inner = it.post_id && it.counts ? h("a", { href: href({ view: "post", platform: "divoom", id: it.post_id }), title: tip, "aria-label": tip }, art) : h("span", { title: tip, "aria-label": tip, role: "img" }, art);
      return h("li", { class: ["cp-pl-item", it.counts ? "" : "cp-pl-unstored", !it.design && it.suggested ? "cp-pl-suggested" : ""] }, inner);
    }),
  );
}

function liveNote(list, readAtIso) {
  if (!readAtIso) return h("p", { class: "cp-muted cp-small" }, "The account's own list has not been read: use \u201cRead the account's playlists\u201d.");
  if (!list.live) return h("p", { class: "cp-warn cp-small" }, "No list of this name among the account's when they were last read.");
  const l = list.live;
  const said = l.count !== null && l.count !== undefined && l.count !== l.items ? ` (Divoom counts ${fmt.format(l.count)})` : "";
  const out = h("p", { class: "cp-small" }, `On the account: ${plural(l.items, "item")}${said}, `, readAt(readAtIso, { ages: false }));
  const names = (xs) => xs.map((x) => (x.title ? `${x.title} (${x.id})` : x.id)).join(", ");
  const diff = [];
  if (l.missing.length) diff.push(h("li", {}, `${plural(l.missing.length, "planned item")} not ${l.truncated ? "in the part of it read" : "on it"}: ${names(l.missing)}`));
  if (l.extra.length) diff.push(h("li", {}, `${plural(l.extra.length, "item")} on it but not planned: ${names(l.extra)}`));
  return h("div", { class: "cp-pl-live" }, out, diff.length ? h("ul", { class: "cp-warn cp-small" }, diff) : h("p", { class: "cp-small cp-muted" }, l.truncated ? "Only part of it was read; that part matches the plan." : "The same items as the plan (the panel shuffles their order)."));
}

function cutsCard(parent, title, steps, name, thresholds) {
  const over = thresholds?.overall ?? 35;
  const { body, table } = chartCard(parent, {
    title,
    note: `The size of each cut between neighbours, from 0 (none) to 100. Above ${over} reads as jarring.`,
    cls: "cp-pl-cuts",
  });
  const label = (st) => `${name(st.from, st.from_title)} to ${name(st.to, st.to_title)}`;
  columns(body, {
    items: steps.map((st, i) => ({
      label: String(i + 1),
      title: `Cut ${i + 1}: ${label(st)}`,
      value: st.overall,
      tip: [
        { label: "overall", value: fmt.format(st.overall) },
        { label: "brightness", value: fmt.format(st.brightness) },
        { label: st.jarring ? "jarring" : "smooth", value: st.jarring ? "!" : "\u2713" },
      ],
    })),
    ariaLabel: `${title}: the size of each cut, 1 to ${steps.length}; above ${over} reads as jarring`,
    rule: { value: over, label: `jarring above ${over}` },
    height: 160,
    every: steps.length > 16 ? 2 : 1,
  });
  table.append(dataTable(["Cut", "Between", "Overall", "Brightness", "Jarring"], steps.map((st, i) => [String(i + 1), label(st), fmt.format(st.overall), fmt.format(st.brightness), st.jarring ? "yes" : "no"]), { text: [1, 4] }));
}

function flowNote(list) {
  const f = list.flow;
  if (!f) return h("p", { class: "cp-muted cp-small" }, "Cuts not measured yet.");
  const name = titler(list);
  const kids = [h("span", {}, `Median cut ${fmt.format(f.median)}, largest ${fmt.format(f.largest)} (0 to 100)`)];
  const top = [...(f.stands_out || [])].sort((a, b) => b.mean - a.mean).slice(0, 3);
  if (top.length) kids.push(h("span", {}, `. Hardest to cut to: ${top.map((x) => `${name(x.item, x.title)} (${fmt.format(x.mean)})`).join(", ")}`));
  return h("p", { class: "cp-small" }, kids);
}

/**
 * Render the Playlists view into root. Returns a cleanup function: call it
 * when the view goes away. It stops every preview, and nothing is drawn
 * after it, however late an answer comes.
 */
export function playlistsView(root, m) {
  const players = [];
  let gone = false;
  let busy = false;
  const stopPlayers = () => players.splice(0).forEach((p) => p.stop());

  // The head outlives each redraw of the lists below it, so a button keeps
  // the keyboard's focus while it works and after.
  const times = h("p", { class: "cp-small cp-muted" });
  const working = h("p", { class: "cp-small cp-pl-working", role: "status" });
  const measure = h("button", { type: "button", class: "cp-refresh", title: "Run the plan tool over every list and keep what it measures" }, icon(ICONS.chart), h("span", {}, "Measure the cuts"));
  const live = h("button", { type: "button", class: "cp-refresh", title: "Sign in with the Pixoo tool and read the account's own lists" }, icon(ICONS.refresh), h("span", {}, "Read the account's playlists"));
  const box = h("div", { class: "cp-pl" }, h("p", { class: "cp-muted" }, "Reading the playlists…"));
  root.append(h("div", { class: "cp-pl" }, h("div", { class: "cp-pl-head" }, h("div", {}, times, working), h("div", { class: "cp-row" }, measure, live)), box));

  /** One refresh at a time. The buttons say they are off without losing focus, as `disabled` would. */
  async function refresh(signIn, doing, done) {
    if (busy) return;
    busy = true;
    working.textContent = doing;
    for (const b of [measure, live]) b.setAttribute("aria-disabled", "true");
    try {
      const r = await api.refreshPlaylists(signIn);
      const bad = r.problems.length > 0;
      toast(bad ? `Not all done: ${r.problems.join("; ")}` : done(r), bad ? "warning" : "good", 9000);
    } catch (e) {
      toast(`Not done: ${e.message}`, "critical", 12000);
    }
    busy = false;
    working.textContent = "";
    for (const b of [measure, live]) b.removeAttribute("aria-disabled");
    if (!gone) await load();
  }

  measure.addEventListener("click", () => refresh(false, "Measuring every cut; this can take a few minutes…", () => "Measured every cut."));
  live.addEventListener("click", () => {
    if (busy) return;
    dialog({
      title: "Read the account's playlists?",
      body: h("div", {}, h("p", {}, "This runs the Pixoo tool's playlist list and show, which sign in with the Keychain."), h("p", { class: "cp-muted" }, "macOS may ask you to allow it. The result is kept, so the page reads nothing from the account until you ask again.")),
      actions: [
        { label: "Cancel", onclick: (close) => close() },
        {
          label: "Read now",
          primary: true,
          onclick: (close) => {
            close();
            refresh(true, "Reading the account's playlists, then measuring every cut…", (r) => `Read ${plural(r.live ?? 0, "playlist")} from the account.`);
          },
        },
      ],
    });
  });

  const draw = (doc) => {
    stopPlayers();
    box.replaceChildren();
    times.replaceChildren(
      doc.flow ? readAt(doc.flow.read_at, { prefix: "Cuts ", verb: "measured", ages: false }) : "Cuts not measured yet",
      ". ",
      doc.live_read_at ? readAt(doc.live_read_at, { prefix: "Account's lists ", ages: false }) : "Account's lists not read yet",
      ".",
    );
    if (doc.problems?.length) box.append(h("ul", { class: "cp-warn cp-small cp-pl-problems" }, doc.problems.map((p) => h("li", {}, p))));
    if (!doc.playlists.length && !doc.custom_pages.length) {
      box.append(h("p", { class: "cp-muted" }, "No playlists to show."));
      return;
    }

    for (const pg of doc.custom_pages) {
      const sec = h("section", { class: "cp-card cp-pl-list cp-pl-page" });
      const p = player(m, itemsFor(pg), { seconds: pg.seconds || HOLD_S, pingpong: pg.pingpong, label: `Preview of ${pg.name || `page ${pg.page}`}` });
      players.push(p);
      sec.append(
        h(
          "div",
          { class: "cp-pl-grid" },
          h("div", { class: "cp-pl-stage" }, p.el),
          h(
            "div",
            { class: "cp-pl-info" },
            h("p", { class: "cp-pl-kind" }, `Custom page ${pg.page}`),
            h("h2", {}, pg.name || `Page ${pg.page}`),
            pg.about ? h("p", { class: "cp-muted" }, pg.about) : null,
            h("p", { class: "cp-small" }, `${plural(pg.items.length, "design")}, ${pg.seconds ? `${pg.seconds} s each` : "the panel's own timing"}, ${pg.pingpong ? "back and forth" : "in order"}, ${pg.sound ? "with sound" : "no sound"}.`),
            totalsRow(pg),
            strip(m, pg),
            pg.flow?.suggested_order?.length ? h("p", { class: "cp-small cp-muted" }, `A smoother order: ${[...new Set(pg.flow.suggested_order.map(String))].map((id) => titler(pg)(id)).join(", ")}.`) : null,
          ),
        ),
      );
      box.append(sec); // on the page first: the chart is drawn to the width it has
      if (pg.flow?.steps?.length) cutsCard(sec, "Cuts on this page", pg.flow.steps, titler(pg), doc.flow?.thresholds);
    }

    for (const list of doc.playlists) {
      const sec = h("section", { class: "cp-card cp-pl-list" });
      const p = player(m, itemsFor(list), { soundtrack: list.soundtrack, label: `Preview of ${list.name}` });
      players.push(p);
      sec.append(
        h(
          "div",
          { class: "cp-pl-grid" },
          h("div", { class: "cp-pl-stage" }, p.el),
          h(
            "div",
            { class: "cp-pl-info" },
            h("p", { class: "cp-pl-kind" }, list.hidden ? "Playlist · hidden from others" : "Playlist"),
            h("h2", {}, list.name),
            list.description ? h("p", { class: "cp-muted" }, list.description) : null,
            h("p", { class: "cp-small" }, `${plural(list.items.length, "design")}, ${fmt.format(list.stored)} with counts stored${list.soundtrack ? ", with a soundtrack" : ""}.`),
            totalsRow(list),
            strip(m, list),
            flowNote(list),
            liveNote(list, doc.live_read_at),
          ),
        ),
      );
      box.append(sec);
    }
  };

  async function load() {
    let doc = null;
    let problem = null;
    try {
      doc = await api.playlists();
    } catch (e) {
      problem = e;
    }
    if (gone) return; // a preview drawn now would play on with no page under it
    if (doc) draw(doc);
    else box.replaceChildren(h("p", { class: "cp-warn" }, `Playlists not read: ${problem.message}`));
  }
  load();
  return () => {
    gone = true;
    stopPlayers();
  };
}
