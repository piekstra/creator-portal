// Build the phone page: the portal's own page (web/), with this folder's
// files over it, the home-screen icons drawn from icon.svg, and sw.js told
// which files are the page's. No packages and no network.
//
//   GOOGLE_WEB_CLIENT_ID=… node site/build.mjs <empty or missing folder>
//
// The client ID is the page's public name at Google, not a secret. Without
// one the page builds, and says it is not set up.

import { createHash } from "node:crypto";
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename, dirname, join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { ICONS, png, shapes } from "./icons.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const out = process.argv[2];
const id = (process.env.GOOGLE_WEB_CLIENT_ID || "").trim();
const BUILD_ONLY = new Set(["build.mjs", "icons.mjs"]);
const stop = (why) => {
  console.error(`site: ${why}`);
  process.exit(1);
};

if (!out) stop("name the folder to build into");
if (existsSync(out) && readdirSync(out).length) stop(`${out} is not empty`);
if (id && !/^[0-9]+-[a-z0-9]+\.apps\.googleusercontent\.com$/.test(id)) stop("GOOGLE_WEB_CLIENT_ID is not a Google client ID");

mkdirSync(out, { recursive: true });
cpSync(join(here, "..", "web"), out, { recursive: true, filter: (f) => basename(f) !== "index.html" });
cpSync(here, out, { recursive: true, filter: (f) => !BUILD_ONLY.has(basename(f)) });
const index = join(out, "index.html");
writeFileSync(index, readFileSync(index, "utf8").replace("{{GOOGLE_WEB_CLIENT_ID}}", id));

const icon = shapes(readFileSync(join(here, "icon.svg"), "utf8"));
for (const { file, size, ...how } of ICONS) writeFileSync(join(out, file), png(icon, size, how));

// Every file but sw.js itself, and the folder's own address, which serves
// index.html. The version changes whenever any of them does.
const files = readdirSync(out, { recursive: true, withFileTypes: true })
  .filter((f) => f.isFile())
  .map((f) => relative(out, join(f.parentPath ?? f.path, f.name)).split(sep).join("/"))
  .filter((f) => f !== "sw.js")
  .sort();
const hash = createHash("sha256");
for (const f of files) hash.update(`${f}\0`).update(readFileSync(join(out, f))).update("\0");
const sw = join(out, "sw.js");
let worker = readFileSync(sw, "utf8");
for (const [mark, value] of [
  ['"{{VERSION}}"', JSON.stringify(hash.digest("hex").slice(0, 16))],
  ['["{{SHELL}}"]', JSON.stringify(["./", ...files])],
]) {
  // A worker shipped without its list cannot install, and one without its
  // version never drops old files; neither shows until a phone tries it.
  if (!worker.includes(mark)) stop(`sw.js has no ${mark} to fill in`);
  worker = worker.replace(mark, value);
}
if (worker.includes("{{")) stop("sw.js still holds a {{placeholder}} the build does not fill");
writeFileSync(sw, worker);
console.log(out);
