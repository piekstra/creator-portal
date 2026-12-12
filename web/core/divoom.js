// The Divoom view's body, the same in every skin (each wraps it in its own
// frame and styles the cp-dv-* classes): the account's level, points and
// today's missions, and the gallery's running contest with Divoom's
// announcements, as the hourly snapshot last read them. Reads
// /api/account (on the phone, the copy), which runs no tool.

import { h } from "./dom.js";
import { api } from "./api.js";
import { num, readAt } from "./ui.js";
import { day, isNum } from "./format.js";

const PLATFORM = "divoom";

function card(title, read, ...body) {
  return h(
    "section",
    { class: "cp-card cp-dv-card" },
    h("div", { class: "cp-card-head" }, h("h3", {}, title), read),
    h("div", { class: "cp-card-body" }, ...body),
  );
}

const notRead = (what) => h("p", { class: "cp-muted" }, `${what} has not been read yet. The hourly snapshot reads it with the Divoom tool.`);

function stat(label, value, note) {
  return h("div", { class: "cp-dv-stat" }, h("span", { class: "cp-dv-label" }, label), h("span", { class: "cp-dv-value" }, value), note ? h("span", { class: "cp-dv-note cp-muted" }, note) : null);
}

function level(r) {
  if (!r) return card("Level", null, notRead("Your level"));
  const next = isNum(r.level) ? `to level ${r.level + 1}` : "to the next level";
  return card(
    "Level",
    readAt(r.read_at),
    h(
      "div",
      { class: "cp-dv-stats" },
      stat("Level", num(r.level), r.tier || null),
      stat("Points", num(r.points)),
      stat("Experience", num(r.experience_to_next_level), next),
    ),
  );
}

function missions(r) {
  if (!r) return null;
  const list = r.missions || [];
  return card(
    "Today's missions",
    readAt(r.read_at),
    list.length
      ? h(
          "ul",
          { class: "cp-dv-missions" },
          list.map((m) =>
            h(
              "li",
              { class: ["cp-dv-mission", m.done ? "cp-dv-done" : ""] },
              h("span", { class: "cp-dv-tick", "aria-label": m.done ? "done" : "not done" }, m.done ? "✓" : "○"),
              h("span", { class: "cp-dv-mission-name" }, m.name || "A mission"),
              h("span", { class: "cp-dv-note cp-muted" }, isNum(m.experience) ? `+${m.experience} exp` : "", isNum(m.per_day) && m.per_day > 1 ? `, up to ${m.per_day} a day` : ""),
            ),
          ),
        )
      : h("p", { class: "cp-muted" }, "Divoom listed no missions."),
  );
}

function contest(c) {
  if (!c) return card("Contest", null, notRead("The contest"));
  const head = c.running
    ? [
        h("div", { class: "cp-dv-stats" }, stat("Contest", c.key || "—"), stat("Entries", num(c.entries)), stat("Artists", num(c.artists))),
        c.entry_title_prefix ? h("p", { class: "cp-small" }, "An entry is drawn in the Divoom app and titled ", h("code", {}, `${c.entry_title_prefix}<name>`), ".") : null,
      ]
    : [h("p", {}, "No contest is running.")];
  const news = c.announcements || [];
  return card(
    "Contest",
    readAt(c.read_at),
    ...head,
    news.length
      ? h(
          "div",
          { class: "cp-dv-news" },
          h("h4", {}, "Divoom's announcements"),
          h(
            "ul",
            {},
            news.map((a) =>
              h(
                "li",
                {},
                h("span", { class: "cp-read" }, /^\d{4}-\d{2}-\d{2}/.test(a.date || "") ? day(`${a.date.slice(0, 10)}T12:00:00`) : "—"),
                " ",
                a.url ? h("a", { href: a.url, target: "_blank", rel: "noopener noreferrer" }, a.title || "An announcement") : h("span", {}, a.title || "An announcement"),
                a.pinned ? h("span", { class: "cp-dv-note cp-muted" }, " pinned") : null,
              ),
            ),
          ),
        )
      : null,
  );
}

// Divoom dates an announcement by its day; read at noon local time, so a
// time zone west of UTC does not show the day before.

/** Fill `root` with the view; returns what to call when it goes away. */
export function divoomView(root) {
  let gone = false;
  root.replaceChildren(h("p", { class: "cp-muted" }, "Reading…"));
  api
    .account()
    .then((doc) => {
      if (gone) return;
      const a = doc?.platforms?.[PLATFORM] || {};
      root.replaceChildren(h("div", { class: "cp-dv" }, level(a.rewards), missions(a.rewards), contest(a.contest)));
    })
    .catch((e) => {
      if (!gone) root.replaceChildren(h("p", { class: "cp-warn" }, String(e.message || e)));
    });
  return () => {
    gone = true;
  };
}
