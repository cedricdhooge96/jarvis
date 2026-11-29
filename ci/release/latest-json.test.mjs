// The updater's manifest a release publishes: `latest-json.mjs` reads the draft release as
// `gh api repos/{repo}/releases/<id>` returns it, and the `.sig` files the job downloaded beside it.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { after, test } from "node:test";
import { fileURLToPath } from "node:url";
import { latestJson } from "./latest-json.mjs";

const API = "https://api.example.test/repos/owner/app/releases/assets";

/** A release asset as the REST API lists it; `id` makes its API url. */
function asset(id, name, state = "uploaded") {
  return { id, name, state, url: `${API}/${id}`, browser_download_url: `https://example.test/download/${name}` };
}

const UPDATERS = ["Jarvis_0.2.0_aarch64.app.tar.gz", "Jarvis_0.2.0_amd64.AppImage", "Jarvis_0.2.0_x64-setup.exe"];

function release(assets) {
  return { tag_name: "v0.2.0", body: "What changed.", created_at: "2026-11-16T10:00:00Z", draft: true, assets };
}

/** The three updater bundles, each with its `.sig` asset, and the signature texts by `.sig` name. */
function everyPlatform() {
  const assets = UPDATERS.flatMap((name, k) => [asset(10 + k, name), asset(20 + k, `${name}.sig`)]);
  const signatures = Object.fromEntries(UPDATERS.map((name) => [`${name}.sig`, `signature of ${name}`]));
  return { assets, signatures };
}

// The publish's own time, not the draft's `created_at`: a draft an earlier run made is older.
const NOW = new Date("2026-11-17T08:30:00.000Z");

test("builds three platforms with api urls and signatures", () => {
  const { assets, signatures } = everyPlatform();
  assert.deepEqual(latestJson(release(assets), (name) => signatures[name], NOW), {
    version: "0.2.0",
    notes: "What changed.",
    pub_date: "2026-11-17T08:30:00.000Z",
    platforms: {
      "darwin-aarch64": { url: `${API}/10`, signature: "signature of Jarvis_0.2.0_aarch64.app.tar.gz" },
      "linux-x86_64": { url: `${API}/11`, signature: "signature of Jarvis_0.2.0_amd64.AppImage" },
      "windows-x86_64": { url: `${API}/12`, signature: "signature of Jarvis_0.2.0_x64-setup.exe" },
    },
  });
});

test("fails naming a missing platform", () => {
  const { assets, signatures } = everyPlatform();
  const withoutWindows = assets.filter((a) => !a.name.includes("setup.exe"));
  assert.throws(() => latestJson(release(withoutWindows), (name) => signatures[name]), (error) => {
    assert.match(error.message, /windows-x86_64/);
    assert.doesNotMatch(error.message, /darwin-aarch64|linux-x86_64/);
    return true;
  });
});

test("ignores the helpers and the .deb", () => {
  const { assets, signatures } = everyPlatform();
  const others = [
    asset(1, "jarvis-engine-x86_64-unknown-linux-musl"),
    asset(2, "jarvis-engine-aarch64-apple-darwin"),
    asset(3, "Jarvis_0.2.0_amd64.deb"),
    asset(4, "Jarvis_0.2.0_aarch64.dmg"),
    asset(5, "Jarvis_0.2.0_x64_en-US.msi"),
    asset(6, "Jarvis_0.2.0_x64_en-US.msi.sig"),
    // A `.tar.gz` that is no `.app` archive and an `.exe` that is no NSIS installer.
    asset(7, "Jarvis_0.2.0_source.tar.gz"),
    asset(8, "jarvis-engine-x86_64-pc-windows-msvc.exe"),
  ];
  const manifest = latestJson(release([...others, ...assets]), (name) => signatures[name]);
  assert.deepEqual(Object.keys(manifest.platforms).toSorted(), ["darwin-aarch64", "linux-x86_64", "windows-x86_64"]);
  assert.equal(manifest.platforms["linux-x86_64"].url, `${API}/11`);
});

test("an upload that did not finish is no bundle", () => {
  const { assets, signatures } = everyPlatform();
  const cut = assets.map((a) => (a.name === UPDATERS[1] ? { ...a, state: "starter" } : a));
  assert.throws(() => latestJson(release(cut), (name) => signatures[name]), /linux-x86_64/);
});

test("two bundles for one platform fail naming both", () => {
  const { assets, signatures } = everyPlatform();
  const twice = [...assets, asset(30, "Other_0.2.0_amd64.AppImage")];
  assert.throws(() => latestJson(release(twice), (name) => signatures[name]), /Jarvis_0\.2\.0_amd64\.AppImage.*Other_0\.2\.0_amd64\.AppImage/);
});

test("a bundle without its signature fails naming the .sig", () => {
  const { assets, signatures } = everyPlatform();
  delete signatures["Jarvis_0.2.0_x64-setup.exe.sig"];
  assert.throws(() => latestJson(release(assets), (name) => signatures[name]), /Jarvis_0\.2\.0_x64-setup\.exe\.sig/);
});

test("a tag that is not v<x.y.z> is refused", () => {
  const { assets, signatures } = everyPlatform();
  assert.throws(() => latestJson({ ...release(assets), tag_name: "helpers-v0.4.0" }, (name) => signatures[name]), /v<x\.y\.z>/);
});

const scratch = mkdtempSync(join(tmpdir(), "latest-json-"));
after(() => rmSync(scratch, { recursive: true, force: true }));

test("the command reads the release file and the .sig folder and prints the manifest", () => {
  const { assets, signatures } = everyPlatform();
  const releaseFile = join(scratch, "release.json");
  writeFileSync(releaseFile, JSON.stringify(release(assets)));
  // A .sig file as the bundler writes it may end with a newline; the manifest holds the text alone.
  for (const [name, text] of Object.entries(signatures)) writeFileSync(join(scratch, name), `${text}\n`);
  const script = join(dirname(fileURLToPath(import.meta.url)), "latest-json.mjs");
  const run = spawnSync(process.execPath, [script, releaseFile, scratch], { encoding: "utf8" });
  assert.equal(run.status, 0, run.stderr);
  const manifest = JSON.parse(run.stdout);
  assert.equal(manifest.platforms["windows-x86_64"].signature, "signature of Jarvis_0.2.0_x64-setup.exe");

  const missing = spawnSync(process.execPath, [script, releaseFile, join(scratch, "nowhere")], { encoding: "utf8" });
  assert.equal(missing.status, 1);
  assert.match(missing.stderr, /\.sig/);
  assert.equal(missing.stdout, "");
});

// Reached through a link, a main check by URL alone reads "not main": the command would print
// nothing and exit 0, and the job would publish an empty latest.json.
test("the command runs when reached through a symlink", () => {
  const { assets, signatures } = everyPlatform();
  const releaseFile = join(scratch, "linked-release.json");
  writeFileSync(releaseFile, JSON.stringify(release(assets)));
  for (const [name, text] of Object.entries(signatures)) writeFileSync(join(scratch, name), text);
  const link = join(scratch, "release-link");
  // A junction on Windows needs no privilege; elsewhere the type is ignored.
  symlinkSync(dirname(fileURLToPath(import.meta.url)), link, "junction");
  const run = spawnSync(process.execPath, [join(link, "latest-json.mjs"), releaseFile, scratch], { encoding: "utf8" });
  assert.equal(run.status, 0, run.stderr);
  assert.equal(Object.keys(JSON.parse(run.stdout).platforms).length, 3);
});
