// Google, as far as the phone page goes there: the address it sends the
// person to sign in at, the answer Google sends back, and one file read from
// their Drive. No Google script runs here; the sign-in is a plain redirect.
// `drive.file` lets the page see only files Creator portal itself made.

const SIGN_IN = "https://accounts.google.com/o/oauth2/v2/auth";
const FILES = "https://www.googleapis.com/drive/v3/files";
export const SCOPE = "https://www.googleapis.com/auth/drive.file";
export const FILE = "creator-portal.json.gz";
export const SCHEMA = "creator-portal-phone/v1";

/** The sign-in has ended, or Google no longer takes it. */
export class SignInEnded extends Error {}
/** This account's Drive holds no copy. */
export class NoCopy extends Error {}

/** Where to sign in. quiet: come straight back, signed in or not, showing nothing. */
export function signInUrl({ clientId, redirect, state, hint, quiet = false }) {
  const q = new URLSearchParams({ client_id: clientId, redirect_uri: redirect, response_type: "token", scope: SCOPE, state });
  if (hint) q.set("login_hint", hint);
  if (quiet) q.set("prompt", "none");
  else if (!hint) q.set("prompt", "select_account");
  return `${SIGN_IN}?${q}`;
}

/** Google's answer in the address's fragment, or null when it holds none. */
export function answerIn(hash) {
  const q = new URLSearchParams(hash.replace(/^#/, ""));
  if (!q.has("state") || !(q.has("access_token") || q.has("error"))) return null;
  return {
    state: q.get("state"),
    token: q.get("access_token"),
    seconds: Number(q.get("expires_in")) || 0,
    allowed: (q.get("scope") || "").split(" ").includes(SCOPE),
    error: q.get("error"),
  };
}

async function get(url, token, fetch) {
  let r;
  try {
    r = await fetch(url, { headers: { Authorization: `Bearer ${token}` }, cache: "no-store", credentials: "omit", referrerPolicy: "no-referrer" });
  } catch {
    throw new Error("Google Drive could not be reached.");
  }
  if (r.status === 401) throw new SignInEnded("Your sign-in has ended.");
  if (!r.ok) {
    const why = await r.json().then((v) => v?.error?.message, () => null);
    throw new Error(`Google Drive answered ${r.status}${why ? `: ${why}` : ""}`);
  }
  return r;
}

/** Unpack the file: gzipped JSON. */
export async function unpack(bytes) {
  const b = new Uint8Array(bytes);
  const zipped = b[0] === 0x1f && b[1] === 0x8b;
  const stream = new Blob([b]).stream();
  return new Response(zipped ? stream.pipeThrough(new DecompressionStream("gzip")) : stream).json();
}

/** The newest copy in the account's own Drive: {doc, owner}. */
export async function readCopy(token, fetch = globalThis.fetch.bind(globalThis)) {
  const q = new URLSearchParams({
    q: `name = '${FILE}' and 'me' in owners and trashed = false`,
    orderBy: "modifiedTime desc",
    pageSize: "1",
    fields: "files(id,owners(emailAddress))",
  });
  const found = (await (await get(`${FILES}?${q}`, token, fetch)).json()).files?.[0];
  if (!found) throw new NoCopy("This Google account holds no copy of the portal.");
  const file = await get(`${FILES}/${encodeURIComponent(found.id)}?alt=media`, token, fetch);
  const doc = await unpack(await file.arrayBuffer()).catch(() => null);
  if (doc?.schema !== SCHEMA) throw new Error("The copy in this Drive is not one this page reads. Reload the page; if it stays, upload it again from your Mac.");
  return { doc, owner: found.owners?.[0]?.emailAddress || null };
}
