// The app version, the one a release tags: `shell/tauri.conf.json` `version`, `shell/Cargo.toml`
// `[package] version` and `Cargo.lock`'s `jarvis-shell` entry, bumped together. The engine's own
// version (`engine/Cargo.toml`, the helpers' build id) is never touched here.
//
//   node scripts/version.mjs bump <x.y.z> [--root <dir>]   writes the three, only above the current
//   node scripts/version.mjs check <tag> [--root <dir>]    exit 0 when all three say the tag's version
//   node scripts/version.mjs next <patch|minor|major> [--root <dir>]   prints the next version
//
// `--root` is the repository the files are read in (the tests' temp copies); by default the one this
// script lives in. Exit 1 for a refusal (each differing file named on stderr), 2 for a usage error.
// Text edits, not a JSON or TOML rewrite: only the version's own line changes, line ends kept, so a
// bump needs no cargo and runs on Windows as anywhere.
import { readFileSync, realpathSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const SEMVER = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/;
const TAG = /^v((?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*))$/;

/** Each file's display name, its path parts under the root, and where its version sits. */
const PLACES = [
  {
    name: "shell/tauri.conf.json",
    parts: ["shell", "tauri.conf.json"],
    // The top-level key: the first `"version"` at two spaces of indent, checked against a parse.
    pattern: /^( {2}"version":\s*")([^"\r\n]*)(")/m,
    confirm: (text) => JSON.parse(text).version,
  },
  {
    name: "shell/Cargo.toml",
    parts: ["shell", "Cargo.toml"],
    // `version` inside `[package]`, before the next table header.
    pattern: /^(\[package\][^[]*?^version\s*=\s*")([^"\r\n]*)(")/m,
  },
  {
    name: "Cargo.lock",
    parts: ["Cargo.lock"],
    pattern: /^(\[\[package\]\]\r?\nname = "jarvis-shell"\r?\nversion = ")([^"\r\n]*)(")/m,
  },
];

export const DEFAULT_ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");

function read(root, place) {
  const path = join(root, ...place.parts);
  const text = readFileSync(path, "utf8");
  const found = place.pattern.exec(text);
  if (!found) throw new Error(`${place.name}: no version found`);
  const version = found[2];
  if (place.confirm && place.confirm(text) !== version) throw new Error(`${place.name}: the version line is not the top-level version`);
  return { path, text, found, version };
}

/** The version each of the three files holds, by display name. */
export function versions(root = DEFAULT_ROOT) {
  return PLACES.map((place) => ({ name: place.name, version: read(root, place).version }));
}

function parts(version) {
  return SEMVER.exec(version).slice(1).map(Number);
}

function above(a, b) {
  const [x, y] = [parts(a), parts(b)];
  for (let i = 0; i < 3; i += 1) if (x[i] !== y[i]) return x[i] > y[i];
  return false;
}

/** Whether every file says the tag's version; else one `<file>: <version>` line per file that differs. */
export function check(root, tag) {
  const wanted = TAG.exec(tag);
  if (!wanted) throw new Error(`the tag ${JSON.stringify(tag)} is not v<x.y.z>`);
  const lines = versions(root)
    .filter(({ version }) => version !== wanted[1])
    .map(({ name, version }) => `${name}: ${version}`);
  return { ok: lines.length === 0, lines };
}

const KINDS = ["patch", "minor", "major"];

/**
 * The version after the committed one, one `patch`, `minor` or `major` step up (the release
 * workflow's bump). Refuses another kind, and three files that do not say one version.
 */
export function next(root, kind) {
  if (!KINDS.includes(kind)) throw new Error(`the bump ${JSON.stringify(kind)} is not patch, minor or major`);
  const found = versions(root);
  const current = found[0].version;
  if (found.some(({ version }) => version !== current)) {
    throw new Error(`the three files say different versions: ${found.map(({ name, version }) => `${name}: ${version}`).join(", ")}`);
  }
  if (!SEMVER.test(current)) throw new Error(`${found[0].name}: ${current} is not x.y.z`);
  const [major, minor, patch] = parts(current);
  if (kind === "major") return `${major + 1}.0.0`;
  if (kind === "minor") return `${major}.${minor + 1}.0`;
  return `${major}.${minor}.${patch + 1}`;
}

/** Writes `version` into the three files; refuses a non-x.y.z or one not above every current. */
export function bump(root, version) {
  if (!SEMVER.test(version)) throw new Error(`the version ${JSON.stringify(version)} is not x.y.z`);
  const files = PLACES.map((place) => ({ place, ...read(root, place) }));
  for (const { place, version: current } of files) {
    if (!SEMVER.test(current)) throw new Error(`${place.name}: ${current} is not x.y.z`);
    if (!above(version, current)) throw new Error(`${version} is not above ${current} (${place.name})`);
  }
  for (const { path, text, found } of files) {
    const at = found.index + found[1].length;
    writeFileSync(path, text.slice(0, at) + version + text.slice(at + found[2].length));
  }
}

const USAGE = "usage: node scripts/version.mjs bump <x.y.z> | check <tag> | next <patch|minor|major>  [--root <dir>]";

function main(args) {
  let root = DEFAULT_ROOT;
  const rest = [];
  for (let i = 0; i < args.length; i += 1) {
    if (args[i] === "--root" && i + 1 < args.length) root = args[(i += 1)];
    else rest.push(args[i]);
  }
  const [command, value, ...extra] = rest;
  if (!value || extra.length > 0 || !["bump", "check", "next"].includes(command)) {
    console.error(USAGE);
    return 2;
  }
  if (command === "next") {
    console.log(next(root, value));
    return 0;
  }
  if (command === "bump") {
    bump(root, value);
    console.log(`version ${value}: ${PLACES.map((place) => place.name).join(", ")}`);
    return 0;
  }
  const result = check(root, value);
  if (result.ok) {
    console.log(`${value} matches ${PLACES.map((place) => place.name).join(", ")}`);
    return 0;
  }
  console.error(`the tag ${value} does not match the committed app version:\n${result.lines.map((line) => `  ${line}`).join("\n")}`);
  return 1;
}

/** Whether this file is the one Node runs: by real path, since `import.meta.url` resolves a symlink and `argv[1]` does not. */
function isMain() {
  if (!process.argv[1]) return false;
  try {
    return realpathSync(fileURLToPath(import.meta.url)) === realpathSync(process.argv[1]);
  } catch {
    return false;
  }
}

if (isMain()) {
  try {
    process.exitCode = main(process.argv.slice(2));
  } catch (error) {
    console.error(`version: ${error.message}`);
    process.exitCode = 1;
  }
}
