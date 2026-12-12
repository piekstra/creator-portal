// The People view: who comments and who follows on each platform, one row
// a person, joined across every post read. It shows copies kept from the
// last time each was read, with that time; reading again runs the
// platform's tool, so it waits for a button. Names are other people's words.

import { h, icon, ICONS } from "./dom.js";
import { api, PHONE } from "./api.js";
import { href } from "./router.js";
import { PLATFORMS, DASH, pname, count, when, ago, plural } from "./format.js";
import { dialog, num, readAt, platformTag, toast } from "./ui.js";

/** Rows shown before "Show all". */
const FIRST = 50;
/** Posts named in a row before "and n more". */
const POSTS = 2;

/** The ways to narrow the table; `on` says who is in. A null is never counted as a no. */
export const FILTERS = [
  { id: "all", label: "Everyone", on: () => true },
  { id: "commenters", label: "Commented", on: (p) => (p.comments || 0) > 0 },
  { id: "followers", label: "Follow you", on: (p) => p.follows_you === true },
  { id: "unreturned", label: "You don't follow back", on: (p) => p.follows_you === true && p.you_follow === false },
  { id: "oneway", label: "Don't follow you", on: (p) => p.you_follow === true && p.follows_you === false },
];

const yesNo = (v) => (v === true ? "yes" : v === false ? "no" : DASH);
const known = (v, why) => h("span", { class: v === true ? "cp-yes" : "cp-no", title: v === true || v === false ? undefined : why }, yesNo(v));

function postsCell(p, platform) {
  const links = (p.posts || []).slice(0, POSTS).map((x, i) => [i ? ", " : "", h("a", { href: href({ view: "post", platform, id: x.post_id }) }, x.title || x.post_id), x.comments > 1 ? ` (${count(x.comments)})` : ""]);
  const more = (p.posts || []).length - POSTS;
  return h("td", { class: "cp-people-posts" }, links, more > 0 ? ` and ${count(more)} more` : "");
}

function row(p, pl) {
  return h(
    "tr",
    {},
    h("th", { scope: "row" }, h("bdi", { class: "cp-people-name" }, p.name || p.id || "someone")),
    h("td", { class: "num" }, p.comments == null ? h("span", { class: "cp-no", title: "None in the comments read, but there may be one on a post not read whole, or counted some time before" }, DASH) : num(p.comments)),
    h("td", {}, p.last_comment_at ? h("time", { datetime: p.last_comment_at, title: ago(p.last_comment_at) }, when(p.last_comment_at)) : DASH),
    postsCell(p, pl.platform),
    h("td", {}, known(p.follows_you, pl.no_lists || "The follower list was not read, or was cut short")),
    h("td", {}, known(p.you_follow, pl.no_lists || "The list of who you follow was not read, or was cut short")),
  );
}

/** The table of one platform's people, its filters and its search. */
function peopleTable(pl, state) {
  const st = (state[pl.platform] ||= { filter: "all", q: "", all: false });
  const body = h("tbody");
  const more = h("button", { type: "button", class: "cp-link-btn" });
  const none = h("p", { class: "cp-muted cp-small" });
  const buttons = FILTERS.map((f) => {
    const n = pl.people.filter(f.on).length;
    const b = h("button", { type: "button" }, f.label, h("span", { class: "cp-filter-n" }, count(n)));
    b.addEventListener("click", () => {
      st.filter = f.id;
      st.all = false;
      draw();
    });
    return [f.id, b, n];
  }).filter(([id, , n]) => id === "all" || n || id === st.filter);
  const find = h("input", { type: "search", placeholder: "Find a name", "aria-label": `Find someone on ${pname(pl.platform)}`, value: st.q, spellcheck: "false", autocomplete: "off" });
  find.addEventListener("input", () => {
    st.q = find.value;
    draw();
  });
  more.addEventListener("click", () => {
    st.all = true;
    draw();
  });
  function draw() {
    for (const [id, b] of buttons) b.setAttribute("aria-pressed", String(id === st.filter));
    const q = st.q.trim().toLowerCase();
    const on = (FILTERS.find((f) => f.id === st.filter) || FILTERS[0]).on;
    const rows = pl.people.filter((p) => on(p) && (!q || (p.name || "").toLowerCase().includes(q)));
    const show = st.all ? rows : rows.slice(0, FIRST);
    body.replaceChildren(...show.map((p) => row(p, pl)));
    more.hidden = show.length === rows.length;
    more.textContent = `Show all ${count(rows.length)}`;
    none.textContent = rows.length ? "" : "Nobody here matches.";
  }
  draw();
  return h(
    "div",
    { class: "cp-people-list" },
    h("div", { class: "cp-people-bar" }, h("div", { class: "cp-seg", role: "group", "aria-label": "Show" }, buttons.map(([, b]) => b)), find),
    h(
      "div",
      { class: "cp-table-scroll cp-people-scroll", tabindex: "0", role: "region", "aria-label": `People on ${pname(pl.platform)}` },
      h(
        "table",
        { class: "cp-data cp-people-table" },
        h("thead", {}, h("tr", {}, ["Name", "Comments", "Last comment", "On", "Follows you", "You follow"].map((x, i) => h("th", { scope: "col", class: i === 1 ? "num" : "" }, x)))),
        body,
      ),
    ),
    none,
    more,
  );
}

function fact(label, value, note) {
  return h("div", { class: "cp-people-fact" }, h("dt", {}, label), h("dd", {}, value, note ? h("span", { class: "cp-small cp-muted" }, note) : null));
}

function facts(pl) {
  const list = (l, what) =>
    l
      ? fact(what, h("span", { class: "cp-num" }, count(l.count), l.truncated ? "+" : ""), [readAt(l.read_at, { ages: false }), l.truncated ? ", and the list is cut short" : ""])
      : fact(what, h("span", { class: "cp-num cp-unreported", title: pl.no_lists || undefined }, DASH), pl.no_lists ? "its tool cannot list them" : "not read yet");
  const c = pl.comments;
  const commenters = pl.people.filter((p) => (p.comments || 0) > 0).length;
  return h(
    "dl",
    { class: "cp-people-facts" },
    list(pl.followers, "Followers"),
    list(pl.following, "You follow"),
    c.posts ? fact("Commenters", h("span", { class: "cp-num" }, count(commenters)), [`wrote ${plural(c.comments, "comment")} on ${plural(c.posts, "post")}, the oldest `, readAt(c.oldest, { ages: false })]) : fact("Commenters", h("span", { class: "cp-num cp-unreported" }, DASH), "no post's comments read yet"),
  );
}

/** The watcher's follow-backs: when, who, and its note when it was not sure. */
function followBacks(doc) {
  const list = doc.follow_backs || [];
  return h(
    "section",
    { class: "cp-card cp-people-watch" },
    h("div", { class: "cp-card-head" }, h("h2", {}, "Followed back by the watcher")),
    list.length
      ? h(
          "ol",
          { class: "cp-people-events" },
          list.map((e) => {
            const note = e.detail.includes("; ") && e.user_id ? e.detail.slice(e.detail.lastIndexOf(")") + 1).replace(/^; /, "") : "";
            return h("li", {}, h("span", { class: "cp-comment-when" }, e.at), h("bdi", {}, e.who || e.detail), note ? h("span", { class: "cp-small cp-muted" }, note) : null);
          }),
        )
      : h("p", { class: "cp-muted cp-small" }, "None in its recent log."),
  );
}

/** Why a platform has nothing to show yet. */
function waiting(m, platform) {
  const start = m.upcoming(platform);
  if (start) return `posts start ${when(`${start}T12:00:00`, { month: "short", day: "numeric", year: "numeric" })}`;
  return m.active.includes(platform) ? "nobody read yet" : "no posts stored";
}

const tables = {}; // each platform's filter and search, kept while the page is open

/**
 * Render the People view into root. Returns a cleanup function: call it
 * when the view goes away, and nothing is drawn after it.
 */
export function peopleView(root, m) {
  let gone = false;
  let busy = false;
  const working = h("p", { class: "cp-small cp-pl-working", role: "status" });
  const box = h("div", { class: "cp-people" }, h("p", { class: "cp-muted" }, "Reading what was kept…"));
  root.append(h("div", { class: "cp-people" }, working, box));
  let refocus = null; // the button that was pressed, by name, to focus again after a redraw

  async function refresh(platform, what, doing) {
    if (busy) return;
    busy = true;
    refocus = `${platform}:${what}`;
    working.textContent = doing;
    for (const b of box.querySelectorAll("[data-refresh]")) b.setAttribute("aria-disabled", "true");
    try {
      const r = await api.refreshPeople(platform, what);
      const bad = r.problems || [];
      const done = what === "comments" ? `Read the comments on ${count(r.posts?.[0] ?? 0)} of ${plural(r.posts?.[1] ?? 0, "post")}.` : `Read ${plural(r.followers ?? 0, "follower")} and ${count(r.following ?? 0)} you follow.`;
      toast(bad.length ? `Not all read: ${bad.slice(0, 3).join("; ")}${bad.length > 3 ? `; and ${bad.length - 3} more` : ""}` : done, bad.length ? "warning" : "good", 9000);
    } catch (e) {
      toast(`Not read: ${e.message}`, "critical", 12000);
    }
    busy = false;
    working.textContent = "";
    if (!gone) await load();
  }

  const ask = (platform, what, title, says, doing) => {
    const b = h("button", { type: "button", class: "cp-refresh", "data-refresh": `${platform}:${what}` }, icon(ICONS.refresh), h("span", {}, title));
    b.addEventListener("click", () => {
      if (busy) return;
      dialog({
        title: `${title}?`,
        body: h("div", {}, h("p", {}, says), h("p", { class: "cp-muted" }, "Its sign-in may ask for your password. What it reads is kept on this Mac, so this view asks nothing again until you do.")),
        actions: [
          { label: "Cancel", onclick: (close) => close() },
          {
            label: "Read now",
            primary: true,
            onclick: (close) => {
              close();
              refresh(platform, what, doing);
            },
          },
        ],
      });
    });
    return b;
  };

  function section(pl) {
    const name = pname(pl.platform);
    const c = pl.comments;
    const toRead = c.posts + c.unread;
    return h(
      "section",
      { class: "cp-card cp-people-platform", "aria-label": name },
      h(
        "div",
        { class: "cp-people-top" },
        h("h2", {}, platformTag(pl.platform)),
        h(
          "div",
          { class: "cp-row" },
          PHONE ? null : ask(pl.platform, "comments", "Read every post's comments", `This runs ${name}'s tool once for each post that has comments, newest first: about ${plural(toRead, "post")}, a few seconds each.`, `Reading the comments on ${name}'s posts…`),
          pl.no_lists || PHONE ? null : ask(pl.platform, "followers", "Read the followers", `This runs ${name}'s tool to list who follows you and who you follow.`, `Reading ${name}'s followers…`),
        ),
      ),
      facts(pl),
      c.posts && c.unread ? h("p", { class: "cp-small cp-muted" }, `${plural(c.unread, "post")} with comments not read yet, so some commenters may be missing.`) : null,
      c.posts && c.none ? h("p", { class: "cp-small cp-muted" }, `${plural(c.none, "post")} had no comments, `, readAt(c.none_as_of, { verb: "counted", ages: false }), ".") : null,
      c.cut ? h("p", { class: "cp-small cp-muted" }, `${plural(c.cut, "post")} gave only some of ${c.cut === 1 ? "its" : "their"} comments.`) : null,
      pl.people.length ? peopleTable(pl, tables) : h("p", { class: "cp-muted" }, PHONE ? "Nobody to show: the Mac has not read anyone on this platform yet." : "Nobody to show until one of these is read. Opening a post reads that post's comments too."),
    );
  }

  function draw(doc) {
    const order = (p) => {
      const i = PLATFORMS.indexOf(p.platform);
      return i < 0 ? PLATFORMS.length : i;
    };
    const all = [...doc.platforms].sort((a, b) => order(a) - order(b));
    const live = all.filter((p) => p.people.length || m.active.includes(p.platform));
    const rest = all.filter((p) => !live.includes(p));
    box.replaceChildren();
    if (doc.problems?.length) box.append(h("ul", { class: "cp-warn cp-small cp-pl-problems" }, doc.problems.map((x) => h("li", {}, x))));
    for (const p of live) box.append(section(p));
    if (doc.watcher) box.append(followBacks(doc));
    else if (PHONE) box.append(h("p", { class: "cp-small cp-muted" }, "The community watcher's follow-backs stay on your Mac."));
    if (rest.length) {
      box.append(
        h(
          "section",
          { class: "cp-card cp-people-rest" },
          h("h2", {}, "Nobody yet"),
          h("ul", {}, rest.map((p) => h("li", {}, platformTag(p.platform, { hollow: true }), h("span", { class: "cp-small cp-muted" }, waiting(m, p.platform))))),
        ),
      );
    }
    if (refocus) box.querySelector(`[data-refresh="${CSS.escape(refocus)}"]`)?.focus({ preventScroll: true });
    refocus = null;
  }

  async function load() {
    let doc = null;
    let problem = null;
    try {
      doc = await api.people();
    } catch (e) {
      problem = e;
    }
    if (gone) return;
    if (doc) draw(doc);
    else box.replaceChildren(h("p", { class: "cp-warn" }, `People not read: ${problem.message}`));
  }
  load();
  return () => {
    gone = true;
  };
}
