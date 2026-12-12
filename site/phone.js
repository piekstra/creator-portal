// The phone page: sign in, read the copy, and hand it to the portal's own
// page. The sign-in lasts an hour and stays in this tab; signing out only
// forgets it here, since ending it at Google would also end the Mac's.

import { use } from "./core/api.js";
import { h } from "./core/dom.js";
import { ago, isStale, when } from "./core/format.js";
import { applyTheme } from "./core/skin.js";
import { SignInEnded, NoCopy, answerIn, readCopy, signInUrl } from "./google.js";

const TOKEN = "phone.token";
const ASKED = "phone.asked"; // the sign-in under way: its state and the address to come back to
const QUIET = "phone.quiet"; // when a sign-in that shows nothing was last tried
const HINT = "phone.account"; // the account last used, so Google need not ask which
const QUIET_AGAIN_MS = 5 * 60e3;

const clientId = document.querySelector('meta[name="google-client"]').content;
const gate = document.getElementById("gate");
const said = document.getElementById("said");
const button = document.getElementById("signin");

const read = (store, k) => {
  try {
    return JSON.parse(store.getItem(k));
  } catch {
    return null;
  }
};
const keep = (store, k, v) => {
  try {
    if (v === null) store.removeItem(k);
    else store.setItem(k, JSON.stringify(v));
  } catch {
    /* storage is off: the sign-in lasts this page only */
  }
};

function goSignIn({ quiet = false, hint = read(localStorage, HINT) } = {}) {
  // Leaving for Google with no connection ends on the browser's error page,
  // and an app on the home screen has no way back from it.
  if (navigator.onLine === false) {
    ask("There is no connection. The copy is in your Google Drive, so this page needs one.", "Try again", () => location.reload());
    return;
  }
  const state = [...crypto.getRandomValues(new Uint8Array(16))].map((b) => b.toString(16).padStart(2, "0")).join("");
  keep(sessionStorage, ASKED, { state, hash: location.hash, quiet });
  if (quiet) keep(sessionStorage, QUIET, Date.now());
  const to = signInUrl({ clientId, redirect: new URL("./", location.href).href, state, hint, quiet });
  if (quiet) location.replace(to);
  else location.assign(to);
}

/** Say something on the sign-in page, and what its button does about it. */
function ask(words, label, act) {
  said.textContent = clientId ? words : "This page is not set up: it was built without its Google client ID.";
  button.hidden = !clientId;
  button.disabled = false;
  button.textContent = label;
  button.onclick = act;
}
const askToSignIn = (words = "") => ask(words, "Sign in with Google", () => goSignIn());

/** Take Google's answer out of the address, at once. Returns {token} or {words}, or null when there is none. */
function takeAnswer() {
  const a = answerIn(location.hash);
  if (!a) return null;
  const asked = read(sessionStorage, ASKED);
  keep(sessionStorage, ASKED, null);
  const back = asked && asked.state === a.state ? asked.hash : "";
  history.replaceState(null, "", back || "#/content");
  if (!asked || asked.state !== a.state) return { words: "That sign-in was not started here. Sign in again." };
  if (a.error) return { words: asked.quiet ? "" : a.error === "access_denied" ? "You did not allow it, so there is nothing to show." : `Google did not sign you in (${a.error}).` };
  if (!a.token || !a.allowed) return { words: "Google did not give this page the copy's permission. Sign in again and allow it." };
  keep(sessionStorage, TOKEN, { token: a.token, until: Date.now() + (a.seconds - 60) * 1000 });
  return { token: a.token };
}

/** The line above the portal: when the copy was made, and what can be done about it. */
function bar(doc) {
  const told = h("span", { class: "ph-when" });
  const draw = () => {
    const old = isStale(doc.made_at);
    told.className = `ph-when${old ? " ph-old" : ""}`;
    told.title = when(doc.made_at, { dateStyle: "medium", timeStyle: "short" });
    told.textContent = `Copied ${ago(doc.made_at)}${old ? ": your Mac has sent none since" : ""}`;
  };
  draw();
  setInterval(draw, 60e3);
  const again = h("button", { type: "button", onclick: () => location.reload() }, "Get the newest");
  const out = h(
    "button",
    {
      type: "button",
      onclick: () => {
        keep(sessionStorage, TOKEN, null);
        keep(localStorage, HINT, null);
        location.reload();
      },
    },
    "Sign out",
  );
  document.body.prepend(h("div", { id: "phone-bar" }, told, again, out));
}

/** Keep the page's own files for when there is no connection (sw.js). */
function keepFiles() {
  navigator.serviceWorker?.register("sw.js").catch(() => {
    /* not kept: the page still opens with a connection */
  });
}

/** The phone's status bar takes the colour of the line at the top, in each look. */
function tint() {
  const bar = document.getElementById("phone-bar");
  if (!bar) return;
  const colour = getComputedStyle(bar).backgroundColor;
  for (const m of document.querySelectorAll('meta[name="theme-color"]')) m.content = colour;
}

async function start() {
  if (window.top !== window.self) {
    said.textContent = "Open this page on its own, not inside another.";
    return;
  }
  keepFiles();
  applyTheme();
  const back = takeAnswer();
  const kept = read(sessionStorage, TOKEN);
  const token = back ? back.token : kept && kept.until > Date.now() ? kept.token : null;
  if (!token) {
    const lately = Date.now() - (read(sessionStorage, QUIET) || 0) < QUIET_AGAIN_MS;
    if (!back && clientId && read(localStorage, HINT) && !lately) goSignIn({ quiet: true });
    else askToSignIn(back?.words);
    return;
  }
  said.textContent = "Reading your copy…";
  let copy;
  try {
    copy = await readCopy(token);
  } catch (e) {
    if (e instanceof SignInEnded || e instanceof NoCopy) keep(sessionStorage, TOKEN, null);
    if (e instanceof SignInEnded) askToSignIn(e.message);
    else if (e instanceof NoCopy) ask(e.message, "Use another Google account", () => goSignIn({ hint: null }));
    else ask(e.message, "Try again", () => location.reload());
    return;
  }
  keep(sessionStorage, QUIET, null);
  keep(localStorage, HINT, copy.owner);
  use(copy.doc);
  gate.remove();
  bar(copy.doc);
  tint();
  new MutationObserver(tint).observe(document.documentElement, { attributes: true, attributeFilter: ["data-skin", "data-theme"] });
  await import("./app.js");
}

start();
