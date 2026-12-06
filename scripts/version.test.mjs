// The app version's one script, on temp copies of the three files that hold it: `shell/tauri.conf.json`,
// `shell/Cargo.toml` and `Cargo.lock`'s `jarvis-shell` entry. The copies are set to 0.1.0 by the test's
// own exact replacements, so a real bump of the repository changes nothing here.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";
import { bump, check, next } from "./version.mjs";

const repoRoot = join(dirname(fileURLToPath(import.meta.url)), "..");
const script = join(repoRoot, "scripts", "version.mjs");
const FILES = ["shell/tauri.conf.json", "shell/Cargo.toml", "Cargo.lock"];

const folders = [];
after(() => folders.forEach((folder) => rmSync(folder, { recursive: true, force: true })));

function replaceOnce(text, from, to) {
  const at = text.indexOf(from);
  assert.notEqual(at, -1, `the copy holds ${JSON.stringify(from)}`);
  return text.slice(0, at) + to + text.slice(at + from.length);
}

/** A temp repo root with copies of the three files, each saying `0.1.0` (with `eol` line ends). */
function copyAt010(eol = "\n") {
  const root = mkdtempSync(join(tmpdir(), "version-"));
  folders.push(root);
  mkdirSync(join(root, "shell"));
  const current = JSON.parse(readFileSync(join(repoRoot, "shell", "tauri.conf.json"), "utf8")).version;
  // A Windows checkout may hold CRLF (`core.autocrlf`): the copies start from LF, `eol` sets theirs.
  const read = (file) => readFileSync(join(repoRoot, ...file.split("/")), "utf8").replaceAll("\r\n", "\n");
  const texts = {
    "shell/tauri.conf.json": replaceOnce(read("shell/tauri.conf.json"), `"version": "${current}"`, `"version": "0.1.0"`),
    "shell/Cargo.toml": replaceOnce(read("shell/Cargo.toml"), `name = "jarvis-shell"\nversion = "${current}"`, `name = "jarvis-shell"\nversion = "0.1.0"`),
    "Cargo.lock": replaceOnce(read("Cargo.lock"), `name = "jarvis-shell"\nversion = "${current}"`, `name = "jarvis-shell"\nversion = "0.1.0"`),
  };
  for (const file of FILES) writeFileSync(join(root, ...file.split("/")), texts[file].replaceAll("\n", eol));
  return root;
}

function readAll(root) {
  return Object.fromEntries(FILES.map((file) => [file, readFileSync(join(root, ...file.split("/")), "utf8")]));
}

/** The lines that differ between two texts of the same line count. */
function changedLines(before, after) {
  const a = before.split("\n");
  const b = after.split("\n");
  assert.equal(a.length, b.length, "a bump adds or drops no line");
  return a.flatMap((line, i) => (line === b[i] ? [] : [[line, b[i]]]));
}

function cli(...args) {
  return cliOf(script, ...args);
}

function cliOf(path, ...args) {
  try {
    const stdout = execFileSync(process.execPath, [path, ...args], { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });
    return { status: 0, stdout, stderr: "" };
  } catch (error) {
    return { status: error.status, stdout: error.stdout, stderr: error.stderr };
  }
}

test("check accepts a matching tag", () => {
  const root = copyAt010();
  assert.deepEqual(check(root, "v0.1.0"), { ok: true, lines: [] });
  const run = cli("check", "v0.1.0", "--root", root);
  assert.equal(run.status, 0, run.stderr);
});

test("check names every file that differs", () => {
  const root = copyAt010();
  const result = check(root, "v0.2.0");
  assert.equal(result.ok, false);
  assert.deepEqual(result.lines, ["shell/tauri.conf.json: 0.1.0", "shell/Cargo.toml: 0.1.0", "Cargo.lock: 0.1.0"]);
  const run = cli("check", "v0.2.0", "--root", root);
  assert.equal(run.status, 1);
  assert.match(run.stderr, /v0\.2\.0/);
  for (const line of result.lines) assert.ok(run.stderr.includes(line), `stderr names ${line}: ${run.stderr}`);
});

test("check names only the file that differs", () => {
  const root = copyAt010();
  const lock = join(root, "Cargo.lock");
  writeFileSync(lock, replaceOnce(readFileSync(lock, "utf8"), `name = "jarvis-shell"\nversion = "0.1.0"`, `name = "jarvis-shell"\nversion = "0.0.9"`));
  assert.deepEqual(check(root, "v0.1.0"), { ok: false, lines: ["Cargo.lock: 0.0.9"] });
});

test("check refuses a tag without the v", () => {
  const root = copyAt010();
  assert.throws(() => check(root, "0.1.0"), /v<x\.y\.z>/);
  const run = cli("check", "0.1.0", "--root", root);
  assert.equal(run.status, 1);
  assert.match(run.stderr, /v<x\.y\.z>/);
});

test("bump writes the three files", () => {
  const root = copyAt010();
  const before = readAll(root);
  bump(root, "0.2.0");
  const afterBump = readAll(root);
  assert.deepEqual(changedLines(before["shell/tauri.conf.json"], afterBump["shell/tauri.conf.json"]), [['  "version": "0.1.0",', '  "version": "0.2.0",']]);
  assert.deepEqual(changedLines(before["shell/Cargo.toml"], afterBump["shell/Cargo.toml"]), [['version = "0.1.0"', 'version = "0.2.0"']]);
  // Only jarvis-shell's entry: the lock holds other packages at 0.1.0 too.
  assert.deepEqual(changedLines(before["Cargo.lock"], afterBump["Cargo.lock"]), [['version = "0.1.0"', 'version = "0.2.0"']]);
  assert.match(afterBump["Cargo.lock"], /name = "jarvis-shell"\nversion = "0\.2\.0"\n/);
  assert.deepEqual(check(root, "v0.2.0"), { ok: true, lines: [] });
  const run = cli("bump", "0.3.0", "--root", root);
  assert.equal(run.status, 0, run.stderr);
  assert.deepEqual(check(root, "v0.3.0"), { ok: true, lines: [] });
});

test("bump keeps CRLF line ends", () => {
  const root = copyAt010("\r\n");
  bump(root, "0.2.0");
  const texts = readAll(root);
  for (const file of FILES) assert.doesNotMatch(texts[file], /[^\r]\n/, `${file} keeps CRLF`);
  assert.deepEqual(check(root, "v0.2.0"), { ok: true, lines: [] });
});

test("bump refuses 0.1.0 when 0.1.0 is current", () => {
  const root = copyAt010();
  const before = readAll(root);
  assert.throws(() => bump(root, "0.1.0"), /not above 0\.1\.0/);
  assert.throws(() => bump(root, "0.0.9"), /not above 0\.1\.0/);
  assert.deepEqual(readAll(root), before);
  const run = cli("bump", "0.1.0", "--root", root);
  assert.equal(run.status, 1);
  assert.match(run.stderr, /not above 0\.1\.0/);
});

test("bump refuses 1.2", () => {
  const root = copyAt010();
  const before = readAll(root);
  for (const version of ["1.2", "v1.2.0", "1.2.0-rc.1", "01.2.0", "1.2.0.0"]) {
    assert.throws(() => bump(root, version), /x\.y\.z/, version);
  }
  assert.deepEqual(readAll(root), before);
  assert.equal(cli("bump", "1.2", "--root", root).status, 1);
});

test("bump compares versions as numbers", () => {
  const root = copyAt010();
  bump(root, "0.10.0");
  assert.throws(() => bump(root, "0.9.0"), /not above 0\.10\.0/);
});

// The release workflow's bump: the next version from the committed one, never a guess.
test("next counts a patch, a minor and a major from the committed version", () => {
  const root = copyAt010();
  bump(root, "1.2.3");
  assert.equal(next(root, "patch"), "1.2.4");
  assert.equal(next(root, "minor"), "1.3.0");
  assert.equal(next(root, "major"), "2.0.0");
  const run = cli("next", "minor", "--root", root);
  assert.equal(run.status, 0, run.stderr);
  assert.equal(run.stdout, "1.3.0\n", "stdout holds the version alone, for a script to read");
});

test("next refuses a kind it does not know", () => {
  const root = copyAt010();
  for (const kind of ["none", "1.2.3", "Patch", ""]) assert.throws(() => next(root, kind), /patch, minor or major/, kind);
  const run = cli("next", "build", "--root", root);
  assert.equal(run.status, 1);
  assert.match(run.stderr, /patch, minor or major/);
});

test("next refuses when the three files disagree", () => {
  const root = copyAt010();
  const lock = join(root, "Cargo.lock");
  writeFileSync(lock, replaceOnce(readFileSync(lock, "utf8"), `name = "jarvis-shell"\nversion = "0.1.0"`, `name = "jarvis-shell"\nversion = "0.0.9"`));
  assert.throws(() => next(root, "patch"), /Cargo\.lock: 0\.0\.9/);
});

test("a command it does not know is a usage error", () => {
  const run = cli("tag", "v0.1.0");
  assert.equal(run.status, 2);
  assert.match(run.stderr, /bump <x\.y\.z>|check <tag>/);
});

test("--root with no value is a usage error", () => {
  const run = cli("check", "v0.1.0", "--root");
  assert.equal(run.status, 2);
  assert.match(run.stderr, /usage/);
});

test("a file whose version is not x.y.z is refused", () => {
  const root = copyAt010();
  const conf = join(root, "shell", "tauri.conf.json");
  writeFileSync(conf, replaceOnce(readFileSync(conf, "utf8"), `"version": "0.1.0"`, `"version": "0.1"`));
  const checked = cli("check", "v0.1.0", "--root", root);
  assert.equal(checked.status, 1);
  assert.ok(checked.stderr.includes("shell/tauri.conf.json: 0.1"), checked.stderr);
  const bumped = cli("bump", "0.2.0", "--root", root);
  assert.equal(bumped.status, 1);
  assert.match(bumped.stderr, /shell\/tauri\.conf\.json: 0\.1 is not x\.y\.z/);
});

test("the CLI runs when reached through a symlink", () => {
  const holder = mkdtempSync(join(tmpdir(), "version-link-"));
  folders.push(holder);
  const link = join(holder, "repo");
  // A junction on Windows needs no privilege; elsewhere the type is ignored.
  symlinkSync(repoRoot, link, "junction");
  const run = cliOf(join(link, "scripts", "version.mjs"), "check", "v9.9.9");
  assert.equal(run.status, 1, `stdout: ${run.stdout} stderr: ${run.stderr}`);
  assert.match(run.stderr, /v9\.9\.9/);
});
