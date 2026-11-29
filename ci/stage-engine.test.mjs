// The helper builds `stage-engine.mjs` stages for the bundle: what `JARVIS_HELPERS_DIR` holds, and
// a placeholder for the rest, so the bundle config stays valid and the engine reads the target as
// having no build. With `JARVIS_HELPERS_FROM_RELEASE=1` the folder is the release's download, here
// through a stub `gh` on `PATH`.
import assert from "node:assert/strict";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import { after, test } from "node:test";
import { engineVersionOf, ensureWebRoot, helpersFromRelease, helpersSource, pruneStagedWeb, releaseStage, stageFromSource, stageHelpers } from "../shell/scripts/stage-engine.mjs";

const TARGETS = ["x86_64-unknown-linux-musl", "aarch64-unknown-linux-musl", "x86_64-apple-darwin", "aarch64-apple-darwin"];

const folders = [];
after(() => folders.forEach((folder) => rmSync(folder, { recursive: true, force: true })));

function folder() {
  const made = mkdtempSync(join(tmpdir(), "stage-engine-"));
  folders.push(made);
  return made;
}

function staged(resources, target) {
  return readFileSync(join(resources, "helpers", target, "jarvis-engine"), "utf8");
}

test("no JARVIS_HELPERS_DIR stages a placeholder per target and says which", () => {
  const resources = folder();
  const warnings = [];
  stageHelpers({}, resources, (message) => warnings.push(message));
  for (const target of TARGETS) assert.equal(staged(resources, target), "missing");
  assert.equal(warnings.length, 1);
  for (const target of TARGETS) assert.ok(warnings[0].includes(target), warnings[0]);
});

test("a build in JARVIS_HELPERS_DIR is staged and the rest are placeholders", () => {
  const resources = folder();
  const helpers = folder();
  mkdirSync(join(helpers, TARGETS[0]));
  const build = join(helpers, TARGETS[0], "jarvis-engine");
  writeFileSync(build, "a build");
  chmodSync(build, 0o755);
  const warnings = [];
  stageHelpers({ JARVIS_HELPERS_DIR: helpers }, resources, (message) => warnings.push(message));
  assert.equal(staged(resources, TARGETS[0]), "a build");
  for (const target of TARGETS.slice(1)) assert.equal(staged(resources, target), "missing");
  assert.equal(warnings.length, 1);
  assert.ok(!warnings[0].includes(TARGETS[0]), warnings[0]);
  assert.ok(warnings[0].includes(TARGETS[1]), warnings[0]);
});

test("every build present warns of nothing", () => {
  const resources = folder();
  const helpers = folder();
  for (const target of TARGETS) {
    mkdirSync(join(helpers, target));
    writeFileSync(join(helpers, target, "jarvis-engine"), target);
  }
  const warnings = [];
  stageHelpers({ JARVIS_HELPERS_DIR: helpers }, resources, (message) => warnings.push(message));
  for (const target of TARGETS) assert.equal(staged(resources, target), target);
  assert.deepEqual(warnings, []);
});

test("a build staged earlier does not outlive JARVIS_HELPERS_DIR", () => {
  const resources = folder();
  const helpers = folder();
  mkdirSync(join(helpers, TARGETS[0]));
  writeFileSync(join(helpers, TARGETS[0], "jarvis-engine"), "a build");
  stageHelpers({ JARVIS_HELPERS_DIR: helpers }, resources, () => {});
  stageHelpers({}, resources, () => {});
  assert.equal(staged(resources, TARGETS[0]), "missing");
});

test("a staged build keeps its executable bit", { skip: process.platform === "win32" }, () => {
  const resources = folder();
  const helpers = folder();
  mkdirSync(join(helpers, TARGETS[0]));
  const build = join(helpers, TARGETS[0], "jarvis-engine");
  writeFileSync(build, "a build");
  chmodSync(build, 0o755);
  stageHelpers({ JARVIS_HELPERS_DIR: helpers }, resources, () => {});
  assert.equal(statSync(join(resources, "helpers", TARGETS[0], "jarvis-engine")).mode & 0o111, 0o111);
});

// A stub `gh`: logs its argv as one JSON line to $GH_STUB_LOG, then fails with $GH_STUB_FAIL as its
// last line, or copies each file of the folder $GH_STUB_FROM (the release's assets) into `--dir`.
const STUB_GH = `#!/usr/bin/env node
const fs = require("node:fs");
const path = require("node:path");
const argv = process.argv.slice(2);
fs.appendFileSync(process.env.GH_STUB_LOG, JSON.stringify(argv) + "\\n");
if (process.env.GH_STUB_FAIL) {
  process.stderr.write("some detail\\n" + process.env.GH_STUB_FAIL + "\\n");
  process.exit(1);
}
const dir = argv[argv.indexOf("--dir") + 1];
fs.mkdirSync(dir, { recursive: true });
for (const name of process.env.GH_STUB_FROM ? fs.readdirSync(process.env.GH_STUB_FROM) : []) {
  fs.copyFileSync(path.join(process.env.GH_STUB_FROM, name), path.join(dir, name));
}
`;

// The first bytes of a build for each target, as the release's assets carry them: an ELF header
// (little-endian, `e_machine` at 18) or a 64-bit Mach-O one (`cputype` at 4), then the CPU's name.
const ELF_MACHINE = { "x86_64-unknown-linux-musl": 0x3e, "aarch64-unknown-linux-musl": 0xb7 };
const MACHO_CPU = { "x86_64-apple-darwin": 0x01000007, "aarch64-apple-darwin": 0x0100000c };

function build(cpu) {
  const header = Buffer.alloc(64);
  if (cpu in ELF_MACHINE) {
    header.set([0x7f, 0x45, 0x4c, 0x46, 2, 1, 1], 0);
    header.writeUInt16LE(ELF_MACHINE[cpu], 18);
  } else {
    header.writeUInt32LE(0xfeedfacf, 0);
    header.writeUInt32LE(MACHO_CPU[cpu], 4);
  }
  return Buffer.concat([header, Buffer.from(cpu)]);
}

/** A release's assets: `jarvis-engine-<target>` for each key, the build of its value's CPU. */
function release(assets) {
  const from = folder();
  for (const [target, contents] of Object.entries(assets)) {
    writeFileSync(join(from, `jarvis-engine-${target}`), typeof contents === "string" ? build(contents) : contents);
  }
  return from;
}

const everyBuild = () => release(Object.fromEntries(TARGETS.map((target) => [target, target])));

/** An environment whose `PATH` finds the stub `gh` first; its log's path. */
function stubGh(extra = {}) {
  const bin = folder();
  const gh = join(bin, "gh");
  writeFileSync(gh, STUB_GH);
  chmodSync(gh, 0o755);
  const log = join(folder(), "gh.log");
  return { env: { ...process.env, PATH: `${bin}${delimiter}${process.env.PATH}`, GH_STUB_LOG: log, ...extra }, log };
}

function calls(log) {
  return existsSync(log) ? readFileSync(log, "utf8").trim().split("\n").map((line) => JSON.parse(line)) : [];
}

const unix = { skip: process.platform === "win32" };

test("the release download asks gh for the release's helpers and lays them out per target", unix, () => {
  const { env, log } = stubGh({ GH_STUB_FROM: everyBuild() });
  const dir = join(folder(), "helpers-release");
  const warnings = [];
  assert.equal(helpersFromRelease("helpers-v0.4.0", dir, env, (message) => warnings.push(message)), dir);
  assert.deepEqual(calls(log), [["release", "download", "helpers-v0.4.0", "--pattern", "jarvis-engine-*", "--dir", join(dir, "download")]]);
  for (const target of TARGETS) {
    const file = join(dir, target, "jarvis-engine");
    assert.deepEqual(readFileSync(file), build(target));
    assert.equal(statSync(file).mode & 0o111, 0o111);
  }
  assert.deepEqual(warnings, []);
});

test("a downloaded build of another CPU, or no build, is left out with a warning", unix, () => {
  const { env } = stubGh({
    GH_STUB_FROM: release({
      "x86_64-unknown-linux-musl": "aarch64-unknown-linux-musl",
      "aarch64-unknown-linux-musl": "aarch64-unknown-linux-musl",
      "x86_64-apple-darwin": "aarch64-apple-darwin",
      "aarch64-apple-darwin": Buffer.from("Not Found"),
    }),
  });
  const warnings = [];
  const dir = helpersFromRelease("helpers-v0.4.0", join(folder(), "helpers-release"), env, (message) => warnings.push(message));
  assert.ok(existsSync(join(dir, "aarch64-unknown-linux-musl", "jarvis-engine")));
  for (const target of ["x86_64-unknown-linux-musl", "x86_64-apple-darwin", "aarch64-apple-darwin"]) {
    assert.ok(!existsSync(join(dir, target)), target);
  }
  assert.equal(warnings.length, 3);
  assert.match(warnings[0], /jarvis-engine-x86_64-unknown-linux-musl is a build for aarch64-unknown-linux-musl/);
  assert.match(warnings[1], /jarvis-engine-x86_64-apple-darwin is a build for aarch64-apple-darwin/);
  assert.match(warnings[2], /jarvis-engine-aarch64-apple-darwin is no build this script knows/);
  const resources = folder();
  stageHelpers({ JARVIS_HELPERS_DIR: dir }, resources, () => {});
  assert.equal(staged(resources, "x86_64-unknown-linux-musl"), "missing");
});

test("a target the release lacks is staged as a placeholder, with the warning", unix, () => {
  const { env } = stubGh({ GH_STUB_FROM: release({ [TARGETS[0]]: TARGETS[0] }) });
  const dir = helpersFromRelease("helpers-v0.4.0", join(folder(), "helpers-release"), env, () => {});
  const resources = folder();
  const warnings = [];
  stageHelpers({ JARVIS_HELPERS_DIR: dir }, resources, (message) => warnings.push(message));
  assert.deepEqual(readFileSync(join(resources, "helpers", TARGETS[0], "jarvis-engine")), build(TARGETS[0]));
  for (const target of TARGETS.slice(1)) assert.equal(staged(resources, target), "missing");
  assert.equal(warnings.length, 1);
});

test("a second download keeps nothing of the first", unix, () => {
  const dir = join(folder(), "helpers-release");
  helpersFromRelease("helpers-v0.4.0", dir, stubGh({ GH_STUB_FROM: everyBuild() }).env, () => {});
  helpersFromRelease("helpers-v0.4.1", dir, stubGh({ GH_STUB_FROM: release({ [TARGETS[0]]: TARGETS[0] }) }).env, () => {});
  assert.ok(existsSync(join(dir, TARGETS[0], "jarvis-engine")));
  for (const target of TARGETS.slice(1)) assert.ok(!existsSync(join(dir, target)), target);
});

test("a gh that fails stops the download with its last line", unix, () => {
  const { env } = stubGh({ GH_STUB_FAIL: "release not found" });
  assert.throws(() => helpersFromRelease("helpers-v0.4.0", join(folder(), "helpers-release"), env, () => {}), /gh release download helpers-v0\.4\.0.*release not found/);
});

test("without JARVIS_HELPERS_FROM_RELEASE=1 nothing is downloaded", unix, () => {
  for (const flag of [undefined, "", "0"]) {
    const { env, log } = stubGh(flag === undefined ? {} : { JARVIS_HELPERS_FROM_RELEASE: flag });
    let asked = false;
    const version = () => {
      asked = true;
      return "0.4.0";
    };
    const helpers = folder();
    const source = helpersSource({ ...env, JARVIS_HELPERS_DIR: helpers }, version, join(folder(), "helpers-release"), () => {});
    assert.equal(source, helpers);
    assert.equal(asked, false);
    assert.deepEqual(calls(log), []);
  }
});

test("JARVIS_HELPERS_FROM_RELEASE=1 stages the download of the engine's version", unix, () => {
  const { env, log } = stubGh({ JARVIS_HELPERS_FROM_RELEASE: "1", GH_STUB_FROM: everyBuild() });
  const dir = join(folder(), "helpers-release");
  assert.equal(helpersSource(env, () => "0.4.0", dir, () => {}), dir);
  assert.equal(calls(log)[0][2], "helpers-v0.4.0");
});

// The release workflow builds its helpers into the draft `v<app version>` itself (design call 1),
// so its bundles name that release, never `helpers-v<engine version>`.
test("a tag in JARVIS_HELPERS_FROM_RELEASE downloads from that release", unix, () => {
  const { env, log } = stubGh({ JARVIS_HELPERS_FROM_RELEASE: "v0.2.0", GH_STUB_FROM: everyBuild() });
  const dir = join(folder(), "helpers-release");
  let asked = false;
  const version = () => {
    asked = true;
    return "0.4.0";
  };
  assert.equal(helpersSource(env, version, dir, () => {}), dir);
  assert.deepEqual(calls(log), [["release", "download", "v0.2.0", "--pattern", "jarvis-engine-*", "--dir", join(dir, "download")]]);
  assert.equal(asked, false);
});

test("a tag in JARVIS_HELPERS_FROM_RELEASE stages every target, else fails naming what it lacks", unix, () => {
  const lacking = stubGh({ JARVIS_HELPERS_FROM_RELEASE: "v0.2.0", GH_STUB_FROM: release({ [TARGETS[0]]: TARGETS[0] }) });
  assert.throws(() => stageFromSource(lacking.env, () => "0.4.0", join(folder(), "helpers-release"), folder(), () => {}), /a release ships no placeholder/);
});

// Any other value is a mistake, never "off": off would stage placeholders into a release bundle.
test("a value that is neither 0, 1 nor v<x.y.z> is refused before any download", unix, () => {
  for (const flag of ["true", "v0.2", "0.2.0", "helpers-v0.4.0", "v0.2.0 "]) {
    const { env, log } = stubGh({ JARVIS_HELPERS_FROM_RELEASE: flag });
    assert.throws(() => helpersSource(env, () => "0.4.0", join(folder(), "helpers-release"), () => {}), /JARVIS_HELPERS_FROM_RELEASE/, flag);
    assert.deepEqual(calls(log), [], flag);
  }
});

test("JARVIS_HELPERS_FROM_RELEASE beside JARVIS_HELPERS_DIR is refused, 1 or a tag", unix, () => {
  for (const flag of ["1", "v0.2.0"]) {
    const { env, log } = stubGh({ JARVIS_HELPERS_FROM_RELEASE: flag, JARVIS_HELPERS_DIR: folder() });
    assert.throws(() => helpersSource(env, () => "0.4.0", join(folder(), "helpers-release"), () => {}), /JARVIS_HELPERS_DIR/, flag);
    assert.deepEqual(calls(log), [], flag);
  }
});

// A bundle job stages from the release: a release ships no placeholder, so a target the release
// lacks fails the stage, and with it `tauri build` and the job.
test("JARVIS_HELPERS_FROM_RELEASE=1 stages every target, else fails naming what it lacks", unix, () => {
  const lacking = stubGh({ JARVIS_HELPERS_FROM_RELEASE: "1", GH_STUB_FROM: release({ [TARGETS[0]]: TARGETS[0], [TARGETS[1]]: "x86_64-apple-darwin" }) });
  assert.throws(
    () => stageFromSource(lacking.env, () => "0.4.0", join(folder(), "helpers-release"), folder(), () => {}),
    (error) => TARGETS.slice(1).every((target) => error.message.includes(target)) && !error.message.includes(TARGETS[0]),
  );

  const whole = stubGh({ JARVIS_HELPERS_FROM_RELEASE: "1", GH_STUB_FROM: everyBuild() });
  const resources = folder();
  const warnings = [];
  stageFromSource(whole.env, () => "0.4.0", join(folder(), "helpers-release"), resources, (message) => warnings.push(message));
  for (const target of TARGETS) assert.deepEqual(readFileSync(join(resources, "helpers", target, "jarvis-engine")), build(target));
  assert.deepEqual(warnings, []);
});

test("JARVIS_HELPERS_DIR alone still stages a placeholder for what it lacks", () => {
  const resources = folder();
  const warnings = [];
  stageFromSource({ JARVIS_HELPERS_DIR: folder() }, () => "0.4.0", join(folder(), "helpers-release"), resources, (message) => warnings.push(message));
  for (const target of TARGETS) assert.equal(staged(resources, target), "missing");
  assert.equal(warnings.length, 1);
});

test("the bundle's stage builds the release engine, and a debug Tauri build the debug one, whose helper takes the fakes' install base", () => {
  assert.equal(releaseStage(["--release"], {}), true);
  assert.equal(releaseStage(["--release"], { TAURI_ENV_DEBUG: "false" }), true);
  // `cargo tauri build --debug` runs the same beforeBuildCommand with TAURI_ENV_DEBUG=true (user-flow P5 Task 17).
  assert.equal(releaseStage(["--release"], { TAURI_ENV_DEBUG: "true" }), false);
  assert.equal(releaseStage([], {}), false);
  assert.equal(releaseStage([], { TAURI_ENV_DEBUG: "false" }), false);
});

test("the engine's version is read from cargo metadata", () => {
  const metadata = JSON.stringify({ packages: [{ name: "testkit", version: "0.1.0" }, { name: "jarvis-engine", version: "0.4.0" }] });
  assert.equal(engineVersionOf(metadata), "0.4.0");
  assert.throws(() => engineVersionOf(JSON.stringify({ packages: [] })), /jarvis-engine/);
});

test("a checkout with no UI build gets an empty web root, so tauri-build finds the resource", () => {
  const dist = join(folder(), "ui", "dist");
  assert.equal(ensureWebRoot(dist), true);
  assert.deepEqual(readdirSync(dist), []);
});

test("a UI build is left as it is", () => {
  const dist = folder();
  writeFileSync(join(dist, "index.html"), "<!doctype html>");
  assert.equal(ensureWebRoot(dist), false);
  assert.deepEqual(readdirSync(dist), ["index.html"]);
});

test("a release stage refuses a missing UI build: a release ships no empty web root", () => {
  const dist = join(folder(), "ui", "dist");
  assert.throws(() => ensureWebRoot(dist, { release: true }), /no UI build/);
  assert.equal(existsSync(dist), false);
});

test("a release stage refuses the empty placeholder too", () => {
  const dist = folder();
  assert.throws(() => ensureWebRoot(dist, { release: true }), /no UI build/);
});

test("a release stage takes a UI build as it is", () => {
  const dist = folder();
  writeFileSync(join(dist, "index.html"), "<!doctype html>");
  assert.equal(ensureWebRoot(dist, { release: true }), false);
});

// tauri-build copies `ui/dist` into `target/<profile>/web` and deletes nothing, so `web/assets` kept
// each old `index-*.js`; and it copies only when cargo runs it again, so deleting `web/` itself
// would leave a shell with no web root. The stage drops what `ui/dist` no longer holds.
test("the staged web root loses what ui/dist no longer holds and keeps the rest", () => {
  const dist = folder();
  mkdirSync(join(dist, "assets"));
  writeFileSync(join(dist, "index.html"), "new");
  writeFileSync(join(dist, "assets", "index-new.js"), "new");
  const staged = folder();
  mkdirSync(join(staged, "assets"));
  mkdirSync(join(staged, "gone"));
  writeFileSync(join(staged, "index.html"), "old");
  writeFileSync(join(staged, "assets", "index-new.js"), "new");
  writeFileSync(join(staged, "assets", "index-old.js"), "old");
  writeFileSync(join(staged, "gone", "a.txt"), "old");

  pruneStagedWeb(dist, staged);

  assert.deepEqual(readdirSync(staged).toSorted(), ["assets", "index.html"]);
  assert.deepEqual(readdirSync(join(staged, "assets")), ["index-new.js"]);
});

test("no staged web root yet is nothing to prune", () => {
  const dist = folder();
  const staged = join(folder(), "web");
  pruneStagedWeb(dist, staged);
  assert.equal(existsSync(staged), false);
});
