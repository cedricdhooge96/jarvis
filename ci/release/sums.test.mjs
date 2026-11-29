// The release's `SHA256SUMS` (plan P5, D8): what `install.sh` and `install.ps1` read to check
// the bundle they download. `sums.mjs` writes it over the three install bundles of one version.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";
import { sums } from "./sums.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const ROOT = join(HERE, "..", "..");
const BUNDLES = ["Jarvis_0.7.0_aarch64.app.tar.gz", "Jarvis_0.7.0_amd64.AppImage", "Jarvis_0.7.0_x64-setup.exe"];

const dirs = [];
after(() => dirs.forEach((dir) => rmSync(dir, { recursive: true, force: true })));

function files(names = BUNDLES) {
  return names.map((name) => ({ name, bytes: Buffer.from(`the bytes of ${name}`) }));
}

function sha(bytes) {
  return createHash("sha256").update(bytes).digest("hex");
}

test("sums_lists_each_bundle_once", () => {
  const text = sums("0.7.0", files());
  assert.ok(text.endsWith("\n"), "the file ends with a line end");
  assert.ok(!text.includes("\r"), "LF line ends only: a CR line does not match the scripts' patterns");
  const lines = text.slice(0, -1).split("\n");
  assert.equal(lines.length, 3);
  for (const name of BUNDLES) {
    const mine = lines.filter((line) => line.endsWith(`  ${name}`));
    assert.equal(mine.length, 1, `${name} has one line`);
    assert.equal(mine[0], `${sha(Buffer.from(`the bytes of ${name}`))}  ${name}`);
  }
  const names = lines.map((line) => line.slice(66));
  assert.deepEqual(names, [...names].sort(), "sorted by name, so two runs write the same file");
  assert.equal(sums("0.7.0", files().reverse()), text, "the order of the folder does not matter");
});

test("a_missing_bundle_fails_naming_it", () => {
  assert.throws(() => sums("0.7.0", files(BUNDLES.slice(0, 2))), /Jarvis_0\.7\.0_x64-setup\.exe/);
});

test("a_file_that_is_no_bundle_of_this_version_fails", () => {
  assert.throws(() => sums("0.7.0", files([...BUNDLES, "Jarvis_0.6.0_amd64.AppImage"])), /Jarvis_0\.6\.0_amd64\.AppImage/);
  assert.throws(() => sums("0.7.0", files([...BUNDLES, "Jarvis_0.7.0_amd64.AppImage.sig"])), /\.sig/);
});

test("a_version_that_is_not_x_y_z_fails", () => {
  for (const version of ["v0.7.0", "0.7", "0.7.0-beta.1", "", "0.7.0\n"]) {
    assert.throws(() => sums(version, files()), /version/, JSON.stringify(version));
  }
});

// The real consumers: each script's own anchored pattern, read from the script, finds exactly
// one line of the file, and it is the line of its own bundle.
test("each_install_script_finds_its_own_line", () => {
  const text = sums("0.7.0", files());
  const sh = readFileSync(join(ROOT, "site/install.sh"), "utf8");
  const patterns = [...sh.matchAll(/jarvis_file='([^']+)'/g)].map((match) => new RegExp(`^[0-9a-f]{64} [ *]${match[1]}$`));
  const ps1 = readFileSync(join(ROOT, "site/install.ps1"), "utf8");
  const windows = /'\\A\(\[0-9a-f\]\{64\}\) \[ \*\]\((Jarvis_[^)]+)\)\\z'/.exec(ps1);
  assert.ok(windows, "install.ps1's line pattern is where this test reads it");
  patterns.push(new RegExp(`^[0-9a-f]{64} [ *]${windows[1]}$`));
  assert.equal(patterns.length, 3, "one pattern per bundle: Mac, Linux, Windows");
  const lines = text.slice(0, -1).split("\n");
  patterns.forEach((pattern, k) => {
    const hits = lines.filter((line) => pattern.test(line));
    assert.equal(hits.length, 1, String(pattern));
    assert.ok(hits[0].endsWith(BUNDLES[k]), `${pattern} takes ${BUNDLES[k]}`);
  });
});

test("the_command_writes_a_file_sha256sum_checks", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "jarvis-sums-"));
  dirs.push(dir);
  for (const { name, bytes } of files()) writeFileSync(join(dir, name), bytes);
  const out = spawnSync(process.execPath, [join(HERE, "sums.mjs"), "0.7.0", dir], { encoding: "utf8" });
  assert.equal(out.status, 0, out.stderr);
  assert.equal(out.stdout, sums("0.7.0", files()));
  // Through `sh` both times: on Windows `command -v` prints a POSIX path (`/usr/bin/sha256sum`) that only Git's shell resolves.
  const found = spawnSync("sh", ["-c", "command -v sha256sum"], { encoding: "utf8" });
  if (found.status !== 0) return t.skip("no sha256sum here");
  writeFileSync(join(dir, "SHA256SUMS"), out.stdout);
  const check = spawnSync("sh", ["-c", "sha256sum -c SHA256SUMS"], { cwd: dir, encoding: "utf8" });
  assert.equal(check.status, 0, check.stdout + check.stderr);
});

test("the_command_fails_on_a_folder_without_the_bundles", () => {
  const dir = mkdtempSync(join(tmpdir(), "jarvis-sums-"));
  dirs.push(dir);
  const out = spawnSync(process.execPath, [join(HERE, "sums.mjs"), "0.7.0", dir], { encoding: "utf8" });
  assert.notEqual(out.status, 0);
  assert.equal(out.stdout, "", "nothing on stdout, so no part of a file is uploaded");
  assert.match(out.stderr, /aarch64\.app\.tar\.gz/);
});
