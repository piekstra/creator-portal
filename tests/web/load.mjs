// Load web/core's modules under Node: they are browser ES modules in a folder
// with no package.json, so they are copied beside one that says so.
import { cpSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const web = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "web");
const dir = mkdtempSync(join(tmpdir(), "cp-web-"));
cpSync(join(web, "core"), join(dir, "core"), { recursive: true });
writeFileSync(join(dir, "package.json"), '{"type":"module"}');

export const core = (name) => import(pathToFileURL(join(dir, "core", name)).href);
