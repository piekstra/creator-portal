// The portal's page. Everything from a platform (titles, captions, names,
// comment text) is other people's words or the platform's: it is set with
// textContent only, never parsed as markup.
"use strict";

(() => {
  const meta = (n) => document.querySelector(`meta[name="${n}"]`)?.getAttribute("content") || "";
  const SECRET = meta("portal-secret");
  const WRITES = meta("portal-writes") === "on";
  const PLATFORMS = ["divoom", "instagram", "facebook", "threads", "tiktok", "youtube"];
  const NAMES = { divoom: "Divoom", instagram: "Instagram", facebook: "Facebook", threads: "Threads", tiktok: "TikTok", youtube: "YouTube" };
  const METRICS = ["views", "likes", "comments", "shares", "saves"];
  const STALE_MS = 3 * 3600e3;
  const color = (p) => (PLATFORMS.includes(p) ? `var(--${p})` : "var(--text-2)");
  const pname = (p) => NAMES[p] || p;
  const fmt = new Intl.NumberFormat();

  const STATES = {
    ok: ["current", "good"],
    stale: ["stale", "warning"],
    held: ["held for you", "warning"],
    busy: ["busy", "warning"],
    signin: ["sign-in needs renewing", "serious"],
    missing: ["CLI not installed", "serious"],
    unavailable: ["output missing or not social/v1", "serious"],
    timeout: ["timed out", "serious"],
    failed: ["failed", "critical"],
    never: ["no snapshot yet", ""],
    skipped: ["already stored this hour", "good"],
  };

  function h(tag, attrs, ...kids) {
    const e = document.createElement(tag);
    for (const [k, v] of Object.entries(attrs || {})) {
      if (v === false || v === null || v === undefined) continue;
      if (k.startsWith("on")) e.addEventListener(k.slice(2), v);
      else e.setAttribute(k, v === true ? "" : v);
    }
    for (const k of kids.flat()) {
      if (k === null || k === undefined || k === false) continue;
      e.append(k instanceof Node ? k : document.createTextNode(String(k)));
    }
    return e;
  }

  async function api(path, body) {
    const opts = { headers: { "X-Portal-Secret": SECRET }, cache: "no-store", credentials: "same-origin" };
    if (body !== undefined) {
      opts.method = "POST";
      opts.headers["Content-Type"] = "application/json";
      opts.body = JSON.stringify(body);
    }
    const r = await fetch(path, opts);
    let v;
    try {
      v = await r.json();
    } catch {
      throw new Error(`${path}: HTTP ${r.status}`);
    }
    if (!r.ok) {
      const e = v && v.error ? v.error : { state: "failed", detail: `HTTP ${r.status}` };
      const err = new Error(e.detail || e.state);
      err.state = e.state;
      throw err;
    }
    return v;
  }

  function ago(iso) {
    if (!iso) return "never";
    const ms = Date.now() - new Date(iso).getTime();
    if (!(ms >= 0)) return new Date(iso).toLocaleString();
    const m = Math.round(ms / 60000);
    if (m < 60) return `${m} min ago`;
    const hrs = Math.round(m / 60);
    if (hrs < 48) return `${hrs} h ago`;
    return `${Math.round(hrs / 24)} days ago`;
  }

  function when(iso) {
    if (!iso) return "";
    const d = new Date(iso);
    return isNaN(d) ? iso : d.toLocaleString(undefined, { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
  }

  function stateBadge(state, detail) {
    const [text, cls] = STATES[state] || [state, ""];
    return h("span", { class: `state ${cls}`, title: detail || "" }, text);
  }

  function swatchName(p) {
    const sw = h("span", { class: "swatch" });
    sw.style.background = color(p);
    return h("span", { class: "chip-name" }, sw, " ", pname(p));
  }

  function count(v) {
    return v === null || v === undefined ? h("span", { class: "none", title: "the platform does not report this" }, "—") : fmt.format(v);
  }

  function safeLink(url, text) {
    try {
      const u = new URL(url);
      if (u.protocol === "https:" || u.protocol === "http:") {
        return h("a", { href: u.href, target: "_blank", rel: "noopener noreferrer" }, text || u.href);
      }
    } catch {}
    return text || url;
  }

  function notice(text) {
    const n = document.getElementById("notice");
    n.textContent = text || "";
    n.hidden = !text;
  }

  // ---- status strip ---------------------------------------------------------

  let status = null;
  async function loadStatus() {
    status = await api("/api/status");
    const box = document.getElementById("platforms");
    box.replaceChildren(
      ...status.platforms.map((p) =>
        h(
          "span",
          { class: "chip", title: [p.detail, p.cli_version && `${p.program} ${p.cli_version}`, p.mode].filter(Boolean).join(" · ") },
          swatchName(p.platform),
          stateBadge(p.state, p.detail),
          p.last_ok ? h("span", { class: "muted" }, `counts ${ago(p.last_ok)}`) : null,
        ),
      ),
    );
    document.getElementById("mode").textContent = status.writes ? "writes on" : "read-only";
  }

  // ---- views ----------------------------------------------------------------

  const loaded = {};
  let current = "content";

  async function show(view, force) {
    current = view;
    for (const b of document.querySelectorAll(".tabs button")) b.setAttribute("aria-pressed", String(b.dataset.view === view));
    for (const s of document.querySelectorAll(".view")) s.hidden = s.id !== `view-${view}`;
    if (loaded[view] && !force) return;
    const root = document.getElementById(`view-${view}`);
    root.replaceChildren(h("p", { class: "muted" }, view === "inbox" ? "Reading every platform's comments…" : "Loading…"));
    try {
      await VIEWS[view](root);
      loaded[view] = true;
    } catch (e) {
      root.replaceChildren(h("p", {}, `Could not load: ${e.message}`));
    }
  }

  function warnings(list) {
    return (list || []).map((w) => h("p", { class: "notice" }, w));
  }

  function postsTable(posts, { linkable } = {}) {
    const head = h("tr", {}, h("th", {}, "Platform"), h("th", {}, "Post"), h("th", {}, "Published"),
      ...METRICS.map((m) => h("th", { class: "num" }, m)), h("th", {}, "As of"), h("th", {}, ""));
    const rows = posts.map((p) => {
      const stale = !p.as_of || Date.now() - new Date(p.as_of).getTime() > STALE_MS;
      const label = p.title || (p.caption ? p.caption.slice(0, 60) : p.id);
      return h(
        "tr",
        {},
        h("td", {}, swatchName(p.platform)),
        h("td", {}, p.url ? safeLink(p.url, label) : label, p.visibility && p.visibility !== "public" ? h("span", { class: "muted" }, ` (${p.visibility})`) : null,
          p.variant && p.variant !== "art" ? h("span", { class: "muted" }, ` · ${p.variant}`) : null),
        h("td", {}, when(p.published_at || p.scheduled_at) || h("span", { class: "muted" }, "not published")),
        ...METRICS.map((m) => h("td", { class: "num" }, count(p.counts[m]))),
        h("td", { class: stale ? "muted" : "" , title: p.as_of || "" }, p.as_of ? ago(p.as_of) + (stale ? " (old)" : "") : "never"),
        h("td", {}, h("button", { type: "button", onclick: () => history(p) }, "History"), linkable ? linkForm(p) : null),
      );
    });
    return h("table", {}, h("thead", {}, head), h("tbody", {}, rows));
  }

  function linkForm(p) {
    if (!WRITES) return null;
    const input = h("input", { type: "text", placeholder: "design slug", "aria-label": "Design slug" });
    return h(
      "form",
      {
        class: "link-form",
        onsubmit: async (e) => {
          e.preventDefault();
          if (!input.value.trim()) return;
          try {
            await api("/api/link", { platform: p.platform, post_id: p.id, design: input.value.trim() });
            notice(`${pname(p.platform)} post ${p.id} linked to ${input.value.trim()}.`);
            loaded.content = loaded.calendar = loaded.reception = false;
            show(current, true);
          } catch (err) {
            notice(`Not linked: ${err.message}`);
          }
        },
      },
      input,
      h("button", { type: "submit" }, "Link"),
    );
  }

  async function history(p) {
    const dlg = document.getElementById("post-dialog");
    document.getElementById("post-title").textContent = `${pname(p.platform)}: ${p.title || p.id}`;
    const body = document.getElementById("post-body");
    body.replaceChildren(h("p", { class: "muted" }, "Loading…"));
    dlg.showModal();
    try {
      const v = await api(`/api/history?platform=${encodeURIComponent(p.platform)}&post=${encodeURIComponent(p.id)}`);
      const pts = v.points;
      body.replaceChildren();
      if (!pts.length) {
        body.append(h("p", {}, "No counts stored for this post yet."));
        return;
      }
      const hours = pts.map((x) => x.hour);
      const shown = METRICS.filter((m) => pts.some((x) => x[m] !== null));
      for (const m of shown) {
        Charts.lines(body, {
          hours,
          series: [{ label: m, color: color(p.platform), values: pts.map((x) => x[m]) }],
          title: `${m[0].toUpperCase()}${m.slice(1)} at each hour`,
          note: "Shaded hours have no snapshot: the line breaks there rather than guess.",
          height: 200,
        });
      }
      const missing = METRICS.filter((m) => !shown.includes(m));
      if (missing.length) body.append(h("p", { class: "muted small" }, `${pname(p.platform)} does not report ${missing.join(", ")}.`));
    } catch (e) {
      body.replaceChildren(h("p", {}, `Could not load: ${e.message}`));
    }
  }

  const VIEWS = {
    async content(root) {
      const c = await api("/api/content");
      const filter = h("input", { type: "search", placeholder: "Filter by design or series", "aria-label": "Filter designs" });
      const list = h("div");
      const render = () => {
        const q = filter.value.trim().toLowerCase();
        const designs = c.designs.filter((d) => d.posts.length || q);
        const match = designs.filter((d) => !q || [d.title, d.slug, d.series_title || ""].some((s) => s.toLowerCase().includes(q)));
        list.replaceChildren(
          ...match.map((d) =>
            h(
              "div",
              { class: "design" },
              h("div", { class: "design-head" },
                h("h3", {}, d.title),
                d.series_title ? h("span", { class: "muted" }, d.series_title) : null,
                d.planned && d.planned.length ? h("span", { class: "muted small" }, `planned ${d.planned.join(", ")}`) : null,
                h("span", { class: "muted small" }, d.slug)),
              d.posts.length ? postsTable(d.posts) : h("p", { class: "muted small" }, "No post of it yet."),
            ),
          ),
        );
        if (!match.length) list.append(h("p", { class: "muted" }, q ? "No design matches." : "No posts stored yet: press Refresh."));
      };
      filter.addEventListener("input", render);
      const withPosts = c.designs.filter((d) => d.posts.length).length;
      root.replaceChildren(
        ...warnings(c.warnings),
        h("h2", {}, "Designs"),
        h("p", { class: "muted" }, `${withPosts} designs with posts; ${c.designs.length - withPosts} planned or drawn without one yet (filter to see them).`),
        filter,
        list,
      );
      render();
      if (c.unjoined.length) {
        root.append(
          h("h2", {}, `Posts not joined to a design (${c.unjoined.length})`),
          h("p", { class: "muted" }, WRITES
            ? "Neither a ledger nor the calendar names these. Link one to its design by slug."
            : "Neither a ledger nor the calendar names these. Start the portal with --writes to link them by hand."),
          postsTable(c.unjoined, { linkable: true }),
        );
      }
    },

    async calendar(root) {
      const today = new Date();
      const iso = (d) => d.toISOString().slice(0, 10);
      const from = h("input", { type: "date", value: iso(new Date(today - 14 * 86400e3)), "aria-label": "From" });
      const to = h("input", { type: "date", value: iso(new Date(+today + 30 * 86400e3)), "aria-label": "To" });
      const list = h("div");
      const load = async () => {
        list.replaceChildren(h("p", { class: "muted" }, "Loading…"));
        const v = await api(`/api/calendar?from=${from.value}&to=${to.value}`);
        list.replaceChildren(...warnings(v.warnings));
        if (!v.entries.length) list.append(h("p", { class: "muted" }, "No calendar entries in this range."));
        const STATE = { out: ["went out", "good"], planned: ["planned", ""], due: ["due now", "warning"], missed: ["not out", "serious"] };
        for (const e of v.entries) {
          const slots = e.slots.map((s) => {
            const [label, cls] = STATE[s.state] || [s.state, ""];
            const off = s.off_by_minutes;
            return h(
              "div",
              { class: "slot" },
              swatchName(s.platform),
              h("span", { class: "muted" }, s.planned_local.replace("T", " ")),
              h("span", { class: `state ${cls}` }, label),
              s.post ? (s.post.url ? safeLink(s.post.url, s.post.title || s.post.id) : h("span", {}, s.post.title || s.post.id)) : null,
              off !== undefined && off !== null && Math.abs(off) >= 5
                ? h("span", { class: "muted small" }, `${Math.abs(off)} min ${off > 0 ? "late" : "early"}`)
                : null,
              s.post ? h("span", { class: "muted small" }, `views ${s.post.counts.views ?? "—"} · as of ${ago(s.post.as_of)}`) : null,
              s.perhaps
                ? h("span", { class: "small" }, `perhaps ${s.perhaps.title || s.perhaps.id}, published ${when(s.perhaps.published_at)}`,
                    WRITES
                      ? h("button", { type: "button", onclick: async () => {
                          try {
                            await api("/api/link", { platform: s.platform, post_id: s.perhaps.id, design: e.design });
                            loaded.content = loaded.reception = false;
                            load();
                          } catch (err) {
                            notice(`Not linked: ${err.message}`);
                          }
                        } }, "It is this one")
                      : null)
                : null,
              s.caption ? h("span", { class: "muted small" }, s.caption) : null,
            );
          });
          list.append(
            h("div", { class: "entry" },
              h("div", {}, h("strong", {}, e.date), h("div", { class: "muted small" }, e.status || "")),
              h("div", {}, h("div", {}, h("strong", {}, e.title), e.series_title ? h("span", { class: "muted" }, ` · ${e.series_title}`) : null),
                slots.length ? slots : h("p", { class: "muted small" }, "No post planned."))),
          );
        }
      };
      from.addEventListener("change", load);
      to.addEventListener("change", load);
      root.replaceChildren(h("h2", {}, "Calendar"), h("p", {}, "From ", from, " to ", to), list);
      await load();
    },

    async reception(root) {
      let days = 30;
      let metric = "views";
      const body = h("div");
      const daysSel = h("select", { "aria-label": "Range" }, ...[7, 30, 90, 365].map((d) => h("option", { value: d, selected: d === days }, `${d} days`)));
      const since = h("span", { class: "muted small" });
      root.replaceChildren(h("h2", {}, "Reception"), h("p", {}, "Range ", daysSel, " ", since), body);
      const metricSel = () => {
        const s = h("select", { "aria-label": "Measure" }, ...METRICS.map((m) => h("option", { value: m, selected: m === metric }, m)));
        s.addEventListener("change", () => { metric = s.value; draw(); });
        return s;
      };
      let r = null;
      const draw = () => {
        body.replaceChildren();
        const known = r.platforms_with_data;
        if (!known.length) {
          body.append(h("p", { class: "muted" }, "No snapshot stored in this range yet: press Refresh, or wait for the hourly job."));
          return;
        }
        const others = r.status.filter((s) => !known.includes(s.platform)).map((s) => `${pname(s.platform)}: ${(STATES[s.state] || [s.state])[0]}`);
        if (others.length) body.append(h("p", { class: "muted small" }, `No counts in this range for ${others.join("; ")}.`));

        // Followers: small multiples, one per platform, each on its own axis.
        const fol = r.followers.filter((l) => l.values.some((v) => v !== null));
        if (fol.length) {
          const c = Charts.card(body, { title: "Followers per platform", note: "Shaded hours have no snapshot. Each panel has its own scale." });
          const grid = h("div", { class: "multiples" });
          c.body.append(grid);
          for (const l of fol) {
            const cell = h("div", {}, h("div", { class: "small" }, swatchName(l.key), " ", fmt.format(l.values.filter((v) => v !== null).at(-1))));
            grid.append(cell);
            Charts.lines(cell, { hours: r.hours, series: [{ label: pname(l.key), color: color(l.key), values: l.values }], width: 360, height: 170, compact: true });
          }
          const rows = [];
          r.hours.forEach((hr, i) => {
            if (fol.some((l) => l.values[i] !== null)) rows.push([Charts.hourLabel(hr, true), ...fol.map((l) => (l.values[i] === null ? "no snapshot" : fmt.format(l.values[i])))]);
          });
          c.table.append(Charts.dataTable(["Hour", ...fol.map((l) => pname(l.key))], rows));
        }

        const lines = (r.platform_totals[metric] || []).filter((l) => l.values.some((v) => v !== null));
        Charts.lines(body, {
          hours: r.hours,
          series: lines.map((l) => ({ label: pname(l.key), color: color(l.key), values: l.values })),
          title: `Total ${metric} per platform`,
          note: `The sum over each platform's stored posts at each hour. Shaded hours have no snapshot.${lines.length ? "" : ` No platform reports ${metric}.`}`,
          controls: [metricSel()],
        });

        if (r.series.length) {
          const items = r.series
            .map((s) => ({
              label: s.title,
              value: s.totals[metric],
              tip: [["posts", String(s.posts)], ...Object.entries(s.by_platform).map(([p, t]) => [pname(p), Charts.num(t[metric])])],
              row: [s.title, String(s.posts), Charts.num(s.totals[metric])],
            }))
            .sort((a, b) => (b.value ?? -1) - (a.value ?? -1));
          Charts.hbars(body, {
            items,
            color: "var(--divoom)",
            title: `${metric[0].toUpperCase()}${metric.slice(1)} by series`,
            note: "Newest counts of every post joined to a design in the series, all platforms together.",
            valueLabel: metric,
            head: ["Series", "Posts", metric],
            controls: [metricSel()],
          });
        }

        const tz = r.timezone;
        Charts.bars(body, {
          items: r.posting_hour.map((b) => ({
            label: String(b.hour),
            title: `${String(b.hour).padStart(2, "0")}:00`,
            value: b.median[metric] === null ? null : Math.round(b.median[metric]),
            tip: [["posts", String(b.posts)], [`median ${metric}`, b.median[metric] === null ? "no posts" : fmt.format(b.median[metric])]],
            row: [`${String(b.hour).padStart(2, "0")}:00`, String(b.posts), b.median[metric] === null ? "no posts" : fmt.format(b.median[metric])],
          })),
          color: "var(--divoom)",
          title: `Median ${metric} by posting hour (${tz})`,
          note: "Each post's newest count, grouped by the hour it was published. Older posts have had longer to collect, so compare hours over similar ages.",
          valueLabel: `median ${metric}`,
          head: ["Hour", "Posts", `median ${metric}`],
          controls: [metricSel()],
        });
      };
      const load = async () => {
        body.replaceChildren(h("p", { class: "muted" }, "Loading…"));
        r = await api(`/api/reception?days=${days}`);
        r.series = r.series || [];
        since.textContent = r.history_starts ? `History starts ${when(r.history_starts)}: nothing is stored before it.` : "";
        r.platforms_with_data = r.followers.map((l) => l.key).filter((p) =>
          METRICS.some((m) => (r.platform_totals[m] || []).some((l) => l.key === p && l.values.some((v) => v !== null))) ||
          r.followers.some((l) => l.key === p && l.values.some((v) => v !== null)),
        );
        draw();
      };
      daysSel.addEventListener("change", () => { days = Number(daysSel.value); load(); });
      await load();
    },

    async inbox(root) {
      const v = await api("/api/inbox");
      const i = v.inbox;
      const canReply = Object.fromEntries(i.platforms.map((p) => [p.platform, p.can_reply]));
      root.replaceChildren(h("h2", {}, "Inbox"), h("p", { class: "muted small" }, `Read from each platform ${ago(i.read_at)}. Comments are shown as written, as plain text.`));

      for (const p of i.platforms) p.failed_posts = p.failed_posts || [];
      const states = i.platforms.filter((p) => p.state !== "ok" || p.truncated || p.failed_posts.length);
      for (const p of states) {
        root.append(h("p", { class: "small" }, swatchName(p.platform), " ", stateBadge(p.state, p.detail), " ", p.detail || "",
          p.truncated ? " Only the newest posts were checked." : "",
          p.failed_posts.length ? ` ${p.failed_posts.length} posts could not be read: ${p.failed_posts.map((f) => f.post_id).join(", ")}.` : ""));
      }

      if (!i.unanswered.length) root.append(h("p", {}, "Nothing is waiting for an answer."));
      for (const w of i.unanswered) root.append(comment(w, canReply[w.platform]));

      const watcher = v.watcher;
      if (watcher && watcher.configured) {
        root.append(h("h2", {}, "Community watcher"));
        if (watcher.stopped) root.append(h("p", { class: "notice" }, stateBadge("held", watcher.stopped), ` Stopped: ${watcher.stopped}`));
        else root.append(h("p", { class: "muted small" }, `Running; last good pass ${watcher.last_ok ? ago(watcher.last_ok) : "unknown"}.`));
        for (const p of watcher.problems || []) root.append(h("p", { class: "notice" }, p));
        if (watcher.events.length) {
          root.append(h("table", { class: "events" }, h("tbody", {},
            watcher.events.map((e) => h("tr", {}, h("td", {}, e.at), h("td", {}, e.kind), h("td", {}, e.detail))))));
        }
      }

      if ((v.replies || []).length) {
        root.append(h("h2", {}, "Replies sent from here"), h("table", {},
          h("thead", {}, h("tr", {}, h("th", {}, "When"), h("th", {}, "Platform"), h("th", {}, "Comment"), h("th", {}, "Reply"), h("th", {}, "Outcome"))),
          h("tbody", {}, v.replies.map((r) => h("tr", {},
            h("td", {}, when(r.at)), h("td", {}, swatchName(r.platform)), h("td", {}, r.comment_id),
            h("td", {}, r.text), h("td", { title: r.detail || "" }, r.outcome, r.like ? " · liked" : ""))))));
      }
    },
  };

  function comment(w, canReply) {
    const box = h("div", { class: "comment" });
    box.append(
      h("div", { class: "small" }, swatchName(w.platform), " ",
        h("strong", {}, w.author || "someone"), " on ",
        w.post_url ? safeLink(w.post_url, w.post || w.post_id) : (w.post || w.post_id),
        w.created_at ? h("span", { class: "muted" }, ` · ${when(w.created_at)}`) : null),
      h("div", { class: "text" }, w.text),
      w.replies_cut ? h("p", { class: "muted small" }, "The platform cut this thread short: check it there before answering.") : null,
    );
    if (!WRITES) {
      box.append(h("p", { class: "muted small" }, "Read-only: start the portal with --writes to reply from here."));
      return box;
    }
    if (!canReply) {
      box.append(h("p", { class: "muted small" }, `Reply in ${pname(w.platform)}'s own CLI: it does not offer social/v1 replies yet.`));
      return box;
    }
    const text = h("textarea", { "aria-label": `Reply to ${w.author}`, maxlength: "2000" });
    const like = h("input", { type: "checkbox" });
    const out = h("div");
    const action = () => ({ platform: w.platform, post_id: w.post_id, comment_id: w.comment_id, text: text.value, like: like.checked });
    const preview = h("button", { type: "button", class: "primary" }, "Preview");
    preview.addEventListener("click", async () => {
      if (!text.value.trim()) return;
      preview.disabled = true;
      out.replaceChildren(h("p", { class: "muted small" }, "Reading the thread again and asking for a dry run…"));
      try {
        const r = await api("/api/reply/preview", action());
        const p = r.preview;
        const send = h("button", { type: "button", class: "primary" }, "Send this reply");
        const cancel = h("button", { type: "button" }, "Change it");
        const locked = { text: text.value, like: like.checked };
        text.disabled = like.disabled = true;
        cancel.addEventListener("click", () => { text.disabled = like.disabled = false; preview.disabled = false; out.replaceChildren(); });
        send.addEventListener("click", async () => {
          send.disabled = cancel.disabled = true;
          out.append(h("p", { class: "muted small" }, "Reading the thread once more, then sending once…"));
          try {
            const s = await api("/api/reply/send", { token: r.token });
            const words = { sent: "Sent.", unknown: "Not known whether it was sent:", failed: "Not sent:" };
            out.replaceChildren(h("p", {}, stateBadge(s.outcome === "sent" ? "ok" : s.outcome === "unknown" ? "held" : "failed"), " ",
              words[s.outcome] || s.outcome, " ", s.outcome === "sent" ? "" : s.detail));
            if (s.outcome === "sent") box.classList.add("muted");
          } catch (err) {
            out.replaceChildren(h("p", {}, stateBadge(err.state === "answered" ? "skipped" : "failed"), " Nothing sent: ", err.message));
          }
        });
        out.replaceChildren(
          h("div", { class: "preview" },
            h("div", { class: "small muted" }, `${pname(p.dry_run.platform)}'s dry run:`),
            h("div", { class: "text" }, p.dry_run.text),
            locked.like ? h("div", { class: "small" }, p.dry_run.liked === false ? "The CLI says it would not like the comment." : "and like the comment") : null,
            (p.earlier || []).length ? h("p", { class: "notice" }, `Earlier attempts on this comment: ${p.earlier.map((e) => `${when(e.at)} ${e.outcome}`).join("; ")}. Look at the thread before sending again.`) : null,
            r.writes ? h("div", { class: "reply-row" }, send, cancel) : h("p", { class: "muted small" }, "Read-only: nothing can be sent."),
          ),
        );
      } catch (err) {
        preview.disabled = false;
        const why = { answered: "Already answered: ", ours: "", gone: "", busy: "Busy: ", signin: "Sign-in needs renewing: " };
        out.replaceChildren(h("p", {}, stateBadge(err.state === "answered" ? "skipped" : err.state || "failed"), " ", why[err.state] ?? "", err.message));
      }
    });
    box.append(text, h("div", { class: "reply-row" }, h("label", {}, like, " Like it as well"), preview), out);
    return box;
  }

  // ---- wiring ---------------------------------------------------------------

  for (const b of document.querySelectorAll(".tabs button")) b.addEventListener("click", () => show(b.dataset.view));
  const refresh = document.getElementById("refresh");
  refresh.addEventListener("click", async () => {
    refresh.disabled = true;
    notice("Reading every platform; this takes up to a few minutes…");
    try {
      const r = await api("/api/snapshot", {});
      const bad = r.platforms.filter((p) => !["ok", "skipped"].includes(p.state));
      notice(bad.length ? `Stored hour ${when(r.hour)}. Not read: ${bad.map((p) => `${pname(p.platform)} (${(STATES[p.state] || [p.state])[0]})`).join(", ")}.` : `Stored hour ${when(r.hour)} for every platform.`);
      for (const k of Object.keys(loaded)) loaded[k] = false;
      await loadStatus();
      await show(current, true);
    } catch (e) {
      notice(`Refresh failed: ${e.message}`);
    } finally {
      refresh.disabled = false;
    }
  });

  loadStatus().catch((e) => notice(`Could not read the portal's status: ${e.message}`));
  show("content");
})();
