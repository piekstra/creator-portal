// The phone page: what is published, how it signs in, and what it makes of
// the copy it reads.
import test from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, extname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { gzipSync } from "node:zlib";
import { core } from "./load.mjs";

globalThis.document ??= { querySelector: () => null, addEventListener() {} };
globalThis.window ??= { addEventListener() {} };

const repo = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const CLIENT = "000000000000-exampleexample.apps.googleusercontent.com";
const tmp = mkdtempSync(join(tmpdir(), "cp-site-"));
const site = join(tmp, "site");
const build = (out, id) => execFileSync(process.execPath, [join(repo, "site", "build.mjs"), out], { env: { ...process.env, GOOGLE_WEB_CLIENT_ID: id }, stdio: "pipe" });
build(site, CLIENT);
writeFileSync(join(tmp, "package.json"), '{"type":"module"}');

const files = readdirSync(site, { recursive: true, withFileTypes: true })
  .filter((f) => f.isFile())
  .map((f) => join(f.parentPath ?? f.path, f.name));
const text = (f) => readFileSync(f, "utf8");
const g = await import(pathToFileURL(join(site, "google.js")));
const phone = await import(pathToFileURL(join(site, "core", "api.js")));
const mac = await core("api.js");

test("only fixed files are published, and every page runs under a policy", () => {
  assert.deepEqual([...new Set(files.map(extname))].sort(), [".css", ".html", ".js", ".svg"]);
  for (const f of files.filter((x) => x.endsWith(".html"))) {
    const page = text(f);
    const policy = page.match(/http-equiv="Content-Security-Policy" content="([^"]+)"/)?.[1];
    assert.match(policy || "", /^default-src 'none'; /, f);
    assert.doesNotMatch(policy, /unsafe|\*|accounts\.google|gstatic/, f);
    for (const script of page.split(/<script/i).slice(1)) {
      assert.ok(/^ type="module" src="[a-z]+\.js"><\/script>/.test(script), "a script of the site's own, and none in the page");
    }
    assert.doesNotMatch(page, /<style|\sstyle=|\son[a-z]+=/, f);
    assert.doesNotMatch(page, /(?:src|href)="\//, `${f}: the site is not at the root of its host`);
    assert.doesNotMatch(page, /\{\{/, f);
  }
  const index = text(join(site, "index.html"));
  assert.match(index, /script-src 'self'; /);
  assert.match(index, /connect-src https:\/\/www\.googleapis\.com;/);
  assert.equal(index.match(/<meta name="google-client" content="([^"]*)">/)?.[1], CLIENT);
});

test("no address in the phone's code is the portal's own", () => {
  // The portal's routes start at the root of its host; the phone has none.
  for (const f of files.filter((x) => /\.(js|css)$/.test(x))) assert.doesNotMatch(text(f), /["'`(]\/(api|art|tune|core|skins|app)\b/, f);
});

test("a wrong client ID, or a folder in use, builds nothing", () => {
  assert.throws(() => build(join(tmp, "bad"), "not-a-client"));
  assert.throws(() => build(site, CLIENT));
  build(join(tmp, "unset"), "");
  assert.match(text(join(tmp, "unset", "index.html")), /name="google-client" content=""/);
});

test("the phone answers for everything the portal's page asks", () => {
  for (const k of Object.keys(mac)) assert.ok(k in phone, `site/core/api.js exports ${k}`);
  for (const k of Object.keys(mac.api)) assert.equal(typeof phone.api[k], "function", `api.${k}`);
  assert.equal(mac.PHONE, false);
  assert.equal(phone.PHONE, true);
  assert.equal(phone.WRITES, false);
});

test("the copy answers as the portal would, and what it lacks is said", async () => {
  phone.use({
    status: { writes: false, platforms: [] },
    art: { "example-lake": { art: "data:image/gif;base64,R0lGODlh" } },
    sparks: { 7: { hours: ["seven"] }, 30: { hours: ["thirty"] } },
    calendar: { entries: [{ date: "2026-12-01", slots: [{ day: "2026-12-03" }] }, { date: "2026-12-20", slots: [] }] },
    history: { "divoom:900001": { points: [], cut: true } },
    history_days: 7,
    inbox: null,
  });
  assert.equal(phone.artUrl("example-lake"), "data:image/gif;base64,R0lGODlh");
  assert.equal(phone.artUrl("example-none"), "");
  assert.deepEqual(await phone.api.art(), { designs: { "example-lake": ["art"] } });
  assert.deepEqual((await phone.api.sparks(90)).hours, ["thirty"]);
  assert.deepEqual((await phone.api.calendar("2026-12-02", "2026-12-05")).entries.map((e) => e.date), ["2026-12-01"], "a slot's day counts");
  assert.equal((await phone.api.calendar()).entries.length, 2);
  assert.deepEqual(await phone.api.history("divoom", "900001"), { platform: "divoom", post: "900001", days: 7, points: [], cut: true });
  assert.equal(phone.api.waiting(), null, "never counted is not 0");
  await assert.rejects(phone.api.reception(30), /not in this copy/);
  for (const k of ["inbox", "thread", "people", "snapshot", "link", "replySend"]) await assert.rejects(phone.api[k](), /on your Mac/);
});

test("the sign-in asks for the one permission and comes back to this page", () => {
  const at = (o) => new URL(g.signInUrl({ clientId: CLIENT, redirect: "https://example.invalid/creator-portal/", state: "s1", ...o }));
  const u = at({});
  assert.equal(u.origin + u.pathname, "https://accounts.google.com/o/oauth2/v2/auth");
  const want = { client_id: CLIENT, redirect_uri: "https://example.invalid/creator-portal/", response_type: "token", scope: "https://www.googleapis.com/auth/drive.file", state: "s1", prompt: "select_account" };
  assert.deepEqual(Object.fromEntries(u.searchParams), want);
  const quiet = at({ hint: "someone@example.com", quiet: true }).searchParams;
  assert.equal(quiet.get("prompt"), "none");
  assert.equal(quiet.get("login_hint"), "someone@example.com");
  assert.equal(at({ hint: "someone@example.com" }).searchParams.get("prompt"), null);
});

test("an answer from Google is told from an address of the page", () => {
  for (const hash of ["", "#/content", "#/post/divoom/900001", "#state=s1"]) assert.equal(g.answerIn(hash), null);
  const ok = g.answerIn(`#state=s1&access_token=example-token&token_type=Bearer&expires_in=3599&scope=${encodeURIComponent(g.SCOPE)}`);
  assert.deepEqual(ok, { state: "s1", token: "example-token", seconds: 3599, allowed: true, error: null });
  assert.equal(g.answerIn("#state=s1&access_token=example-token&scope=email").allowed, false);
  assert.equal(g.answerIn("#error=interaction_required&state=s1").error, "interaction_required");
});

test("the newest copy of the account's own is read, and each failure is told apart", async () => {
  const doc = { schema: g.SCHEMA, made_at: "2026-12-10T12:00:00Z" };
  const asked = [];
  const drive = (answers) => async (url, opts) => {
    asked.push([new URL(url), opts.headers.Authorization]);
    const [status, body] = answers.shift();
    return new Response(body instanceof Uint8Array ? body : JSON.stringify(body), { status });
  };
  const found = { files: [{ id: "example-file", owners: [{ emailAddress: "someone@example.com" }] }] };
  const got = await g.readCopy("example-token", drive([[200, found], [200, new Uint8Array(gzipSync(JSON.stringify(doc)))]]));
  assert.deepEqual(got, { doc, owner: "someone@example.com" });
  assert.match(asked[0][0].searchParams.get("q"), /^name = 'creator-portal\.json\.gz' and 'me' in owners and trashed = false$/);
  assert.equal(asked[1][0].pathname + asked[1][0].search, "/drive/v3/files/example-file?alt=media");
  assert.ok(asked.every(([u, auth]) => u.origin === "https://www.googleapis.com" && auth === "Bearer example-token"));

  const fails = (answers, kind) => assert.rejects(g.readCopy("example-token", drive(answers)), kind);
  await fails([[401, {}]], g.SignInEnded);
  await fails([[200, { files: [] }]], g.NoCopy);
  await fails([[403, { error: { message: "Drive API is off" } }]], /403: Drive API is off/);
  await fails([[200, found], [200, { schema: "something-else/v1" }]], /not one this page reads/);
  await assert.rejects(g.readCopy("example-token", () => Promise.reject(new TypeError("offline"))), /could not be reached/);
  await fails([[200, found], [200, new Uint8Array([0x1f, 0x8b, 1, 2])]], /not one this page reads/);
});
