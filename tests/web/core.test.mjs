// The honesty rules and the pure logic every skin relies on.
import test from "node:test";
import assert from "node:assert/strict";
import { core } from "./load.mjs";

// What the modules touch as they load, for a page with no secret and no writes.
globalThis.document = { querySelector: () => null, addEventListener() {} };
globalThis.window = { addEventListener() {} };
globalThis.addEventListener = () => {};

const f = await core("format.js");
const m = await core("model.js");
const r = await core("router.js");
const c = await core("charts.js");

test("an unreported count is a dash, never 0", () => {
  assert.equal(f.count(null), "—");
  assert.equal(f.count(undefined), "—");
  assert.equal(f.count(0), new Intl.NumberFormat().format(0));
  assert.equal(f.short(null), "—");
  assert.equal(f.isNum(0), true);
  assert.equal(f.isNum(Number.NaN), false);
});

test("a reading over three hours old is stale; times are against the pinned clock", () => {
  f.pinNow(Date.parse("2026-12-10T12:00:00Z"));
  assert.equal(f.isStale("2026-12-10T09:30:00Z"), false);
  assert.equal(f.isStale("2026-12-10T08:59:00Z"), true);
  assert.equal(f.isStale(null), true);
  assert.equal(f.ago("2026-12-10T11:48:00Z"), "12 min ago");
  assert.equal(f.ago("2026-12-10T09:00:00Z"), "3 h ago");
  assert.equal(f.ago(null), "never");
  f.pinNow(null);
});

test("a platform read every few hours is stale two hours past its pace, not three hours", () => {
  f.pinNow(Date.parse("2026-12-10T12:00:00Z"));
  f.setPaces([{ platform: "instagram", read_every: 6 }, { platform: "divoom", read_every: 1 }]);
  assert.equal(f.paceOf("instagram"), 6);
  assert.equal(f.paceOf("tiktok"), 1, "a platform the status does not name is hourly");
  assert.equal(f.paceOfAll([{ platform: "divoom" }, { platform: "instagram" }]), 6);
  assert.equal(f.isStale("2026-12-10T05:30:00Z", 6), false);
  assert.equal(f.isStale("2026-12-10T03:59:00Z", 6), true);
  assert.equal(m.paceNote(["divoom", "instagram"]), "Instagram is read every 6 hours: a line joins one reading to the next.");
  assert.equal(m.paceNote(["divoom"]), "");
  f.setPaces([]);
  f.pinNow(null);
});

test("sums stay null when no post reports the count, and carry the oldest reading", () => {
  const posts = [
    { counts: { views: 10, likes: null, shares: null }, as_of: "2026-12-10T10:00:00Z" },
    { counts: { views: 5, likes: 2, shares: null }, as_of: "2026-12-10T09:00:00Z" },
  ];
  assert.equal(m.sum(posts, "views"), 15);
  assert.equal(m.sum(posts, "likes"), 2);
  assert.equal(m.sum(posts, "shares"), null);
  assert.equal(m.sum([], "views"), null);
  assert.equal(m.oldest(posts), "2026-12-10T09:00:00Z");
  assert.deepEqual(m.latest([1, 2, null]), { value: 2, index: 1 });
  assert.equal(m.latest([null, null]), null);
  assert.equal(m.missingHours([1, null, 3, null]), 2);
});

test("the model joins posts, suggestions and art", () => {
  const doc = {
    status: { writes: true, platforms: [{ platform: "divoom", state: "ok" }] },
    content: {
      designs: [
        { slug: "example-lake", title: "Example Lake", series: "s", series_title: "S", planned: [], posts: [{ platform: "divoom", id: "900001", design: "example-lake", variant: "face", published_at: "2026-12-09T10:00:00Z", counts: {} }] },
        { slug: "example-dune", title: "Example Dune", planned: ["2026-12-20"], posts: [] },
      ],
      unjoined: [
        { platform: "divoom", id: "900002", title: "Example Dune", suggested: "example-dune", counts: {} },
        { platform: "divoom", id: "900003", title: "Example Other", counts: {} },
      ],
    },
    art: { designs: { "example-lake": ["art", "face"], "example-dune": ["art"] } },
  };
  doc.content.starts = { divoom: "2026-11-16", youtube: "2027-02-01" };
  const x = m.model(doc);
  f.pinNow(Date.parse("2026-12-10T12:00:00Z"));
  assert.equal(x.startOf("youtube"), "2027-02-01");
  assert.equal(x.upcoming("youtube"), "2027-02-01", "nothing posted yet, and its start is ahead");
  assert.equal(x.upcoming("divoom"), null, "it has posts");
  assert.equal(x.upcoming("tiktok"), null, "no start in the plan");
  f.pinNow(null);
  assert.equal(x.writes, true);
  assert.equal(x.posts.length, 3);
  assert.equal(x.post("divoom", "900001").designTitle, "Example Lake");
  assert.deepEqual(x.suggested.map((p) => p.id), ["900002"]);
  assert.deepEqual(x.postArt(x.post("divoom", "900001")), { slug: "example-lake", variant: "face", suggested: false });
  assert.deepEqual(x.postArt(x.post("divoom", "900002")), { slug: "example-dune", variant: "art", suggested: true });
  assert.equal(x.postArt(x.post("divoom", "900003")), null);
  assert.equal(x.stateOf("youtube").state, "never");
  assert.deepEqual(x.live.map((d) => d.slug), ["example-lake"]);
  assert.deepEqual(x.active, ["divoom"]);
});

test("every address parses back to itself, and nonsense lands on Content", () => {
  for (const route of [
    { view: "content" },
    { view: "design", slug: "example-lake" },
    { view: "post", platform: "divoom", id: "900001" },
    { view: "calendar", date: "2026-12-21" },
    { view: "calendar", date: null },
    { view: "reception", days: 7 },
    { view: "reception", days: 30 },
    { view: "post", platform: "divoom", id: "900001", comment: "960001" },
    { view: "playlists" },
    { view: "people" },
    { view: "divoom" },
    { view: "inbox" },
  ]) {
    assert.deepEqual(r.parse(r.href(route)), route);
  }
  assert.deepEqual(r.parse("#/reception/12"), { view: "reception", days: 30 });
  assert.deepEqual(r.parse("#/calendar/not-a-day"), { view: "calendar", date: null });
  assert.deepEqual(r.parse("#/nope"), { view: "content" });
  assert.deepEqual(r.parse("#/post/divoom"), { view: "content" });
  assert.equal(r.parse(r.href({ view: "design", slug: "a/b c" })).slug, "a/b c");
  assert.equal(r.tabOf({ view: "post" }), "content");
  const people = { view: "people" };
  assert.equal(r.under(people), people);
  assert.equal(r.under({ view: "post", platform: "divoom", id: "900001" }), people, "a post goes back to what opened it");
  assert.equal(r.under({ view: "design", slug: "example-lake" }), people);
});

test("a line breaks at a missing hour and nothing is drawn across it", () => {
  const x = (i) => i * 10;
  const y = (v) => v;
  const { d, lone } = c.pathFor([1, 2, null, 4, null, 6, 7], x, y);
  assert.equal((d.match(/M/g) || []).length, 3, "three runs");
  assert.deepEqual(lone, [3], "a run of one is drawn as a point");
  assert.deepEqual(c.gaps(5, [{ values: [1, null, null, 4, null] }, { values: [1, null, 3, 4, null] }]), [[1, 2], [4, 5]]);
  assert.equal(c.niceMax(0), 1);
  assert.equal(c.niceMax(87), 100);
  assert.equal(c.niceMax(1234), 2000);
  // Every tick lands on a round number: 25 splits into fives, 10 into twos.
  for (const [max, n] of [[25, 5], [10, 5], [20, 4], [2000, 4], [50, 5], [1, 5]]) assert.equal(c.axisSteps(max), n, `axisSteps(${max})`);
  assert.equal(c.axisSteps(25, true), 1);
  assert.equal(c.axisSteps(50, true), 2);
});

test("the history note says where stored hours begin, or that there are none", () => {
  const line = (values) => ({ key: "divoom", values });
  assert.equal(m.historyNote({ platform_totals: { views: [line([null, null])] }, followers: [] }), "No history stored yet.");
  assert.match(m.historyNote({ since: "2026-12-03T17:00:00Z", platform_totals: { views: [line([1, 2])] }, followers: [] }), /^From /);
  assert.match(m.historyNote({ since: "2026-12-03T17:00:00Z", history_starts: "2026-12-09T23:00:00Z", platform_totals: {}, followers: [line([16])] }), /^History starts .*nothing is stored before it\.$/);
});

test("a headline total is each post's newest reading, with the oldest of their times", () => {
  const posts = [
    { counts: { views: 10 }, as_of: "2026-12-10T10:00:00Z" },
    { counts: { views: 5 }, as_of: "2026-12-10T09:00:00Z" },
    { counts: { views: null }, as_of: "2026-12-09T09:00:00Z" },
  ];
  assert.deepEqual(m.newestTotal(posts, "views"), { total: 15, at: "2026-12-10T09:00:00Z" });
  assert.deepEqual(m.newestTotal(posts, "likes"), { total: null, at: null });
});

test("an hour that read only some posts is said to be that, not a missing snapshot", () => {
  const hours = ["2026-12-10T09:00:00Z", "2026-12-10T10:00:00Z", "2026-12-10T11:00:00Z"];
  const rec = { partial: { divoom: [hours[1]] } };
  const line = { values: [1000, null, null], partial: m.partialHours(rec, "divoom") };
  assert.deepEqual(hours.map((_, i) => c.said(line, hours, i)), [f.fmt.format(1000), "some posts not read", "no snapshot"]);
  assert.equal(c.said({ values: [null] }, hours, 0), "no snapshot");
  assert.match(m.partialNote(rec), /Divoom, 1 hour\./);
  assert.equal(m.partialNote({}), null);
});

test("a series read every few hours joins its readings, and a longer wait is a gap", () => {
  const values = [1, null, null, 4, null, null, null, null, 9];
  assert.deepEqual(c.covered(values, 3), [true, true, true, true, false, false, false, false, true]);
  const x = (i) => i;
  const y = (v) => v;
  const joined = c.pathFor(values, x, y, 3);
  assert.equal(joined.d, "M0.0,1.0L3.0,4.0M8.0,9.0");
  assert.deepEqual(joined.lone, [8]);
  assert.deepEqual(c.pathFor(values, x, y).lone, [0, 3, 8], "hourly, every reading stands alone");
  assert.deepEqual(c.gaps(9, [{ values, every: 3 }]), [[4, 8]]);
  const hours = values.map((_, i) => `2026-12-10T${String(i).padStart(2, "0")}:00:00Z`);
  const sr = { values, every: 3 };
  assert.equal(c.said(sr, hours, 1), "between readings, every 3 hours");
  assert.equal(c.said(sr, hours, 5), "no snapshot");
});

test("a calendar's slot is on its planned day, or the day its post went out there", () => {
  const post = { platform: "divoom", id: "900001", published_at: "2026-12-12T02:30:00Z" };
  const doc = {
    timezone: "America/New_York",
    entries: [
      { date: "2026-12-01", design: "example-lake", slots: [{ planned_local: "2026-12-20T08:00", day: "2026-12-20" }, { planned_local: "posted before 2026-12-12", day: "2026-12-11", post }, { planned_local: "posted before 2026-12-21" }] },
      { date: "2026-12-11", design: null, unplanned: true, slots: [{ day: "2026-12-11", post }] },
    ],
  };
  assert.deepEqual(
    m.calendarSlots(doc).map((x) => [x.day, x.time]),
    [["2026-12-20", "08:00"], ["2026-12-11", "21:30"], [null, null], ["2026-12-11", "21:30"]],
  );
  assert.deepEqual(m.calendarSlots(null), []);
  assert.deepEqual(doc.entries.map(m.entryRoute), [{ view: "design", slug: "example-lake" }, { view: "post", platform: "divoom", id: "900001" }]);
  assert.deepEqual(doc.entries.map(m.entryKey), ["example-lake", "divoom:900001"]);
});

test("a page plays forwards, or forwards and back without repeating its ends", async () => {
  const p = await core("player.js");
  assert.deepEqual(p.sequence(4, false), [0, 1, 2, 3]);
  assert.deepEqual(p.sequence(4, true), [0, 1, 2, 3, 2, 1]);
  assert.deepEqual(p.sequence(2, true), [0, 1]);
  assert.deepEqual(p.sequence(0, true), []);
});

test("opening a post runs its tool only when that cannot raise a sign-in unasked", async () => {
  const { readsByItself } = await core("thread.js");
  const post = (comments) => ({ counts: { comments } });
  assert.equal(readsByItself("ok", post(3)), true);
  assert.equal(readsByItself("stale", post(null)), true, "an unreported count may be comments");
  assert.equal(readsByItself("ok", post(0)), false, "nothing to read");
  assert.equal(readsByItself("ok", post(0), "960001"), true, "unless the address names one");
  for (const state of ["held", "signin", "blocked", "profile", "account", "never", "failed"]) assert.equal(readsByItself(state, post(3), "960001"), false, state);
});

test("a person whose following is not known is in neither list", async () => {
  const { FILTERS } = await core("people.js");
  const who = (p) => FILTERS.filter((f) => f.on(p)).map((f) => f.id);
  assert.deepEqual(who({ comments: null, follows_you: null, you_follow: null }), ["all"]);
  assert.deepEqual(who({ comments: 0, follows_you: true, you_follow: null }), ["all", "followers"]);
  assert.deepEqual(who({ comments: 2, follows_you: true, you_follow: false }), ["all", "commenters", "followers", "unreturned"]);
  assert.deepEqual(who({ comments: 0, follows_you: false, you_follow: true }), ["all", "oneway"]);
});
