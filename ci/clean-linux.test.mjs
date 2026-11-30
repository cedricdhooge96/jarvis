// The clean Linux machine's harness (`ci/clean-linux/`, plan P5 Task 18 Step 4 (a)), checked with no docker: the
// release folder it serves, the two containers' arguments (no way out but the local server), the evidence the
// container prints, and the checks made of it.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import {
  appImageName,
  BASE,
  BUILD_SCRIPT,
  buildArgs,
  BUILDER_DOCKERFILE,
  BUILDER_IMAGE,
  BUILD_VOLUME,
  CLIENT,
  clientArgs,
  DESKTOP_EXEC,
  IMAGE,
  judge,
  parseEvidence,
  resultLine,
  SERVER,
  SERVER_IMAGE,
  serverArgs,
  siteSlug,
  sumsText,
} from "./clean-linux/run.mjs";
import { sums } from "./release/sums.mjs";

const DOCKERFILE = readFileSync(new URL("./clean-linux/Dockerfile", import.meta.url), "utf8");
const BUILDER = readFileSync(new URL(`./clean-linux/${BUILDER_DOCKERFILE}`, import.meta.url), "utf8");

test("the AppImage is the one bundle of the version under the name install.sh looks for", () => {
  assert.equal(appImageName("0.2.1", ["Jarvis_0.2.1_amd64.AppImage"]), "Jarvis_0.2.1_amd64.AppImage");
  assert.throws(() => appImageName("0.2.1", []), /no Jarvis_0\.2\.1_amd64\.AppImage/);
  assert.throws(() => appImageName("0.2.1", ["Jarvis_0.2.0_amd64.AppImage"]), /no Jarvis_0\.2\.1_amd64\.AppImage/);
});

test("the bundle is built as release.yml builds it, in its own Ubuntu 24.04 builder image, never on this machine's newer glibc", () => {
  const release = readFileSync(new URL("../.github/workflows/release.yml", import.meta.url), "utf8");
  // release.yml's own bundle command, without the updater artifacts (they need the signing key).
  assert.match(release, /\.\.\/ui\/node_modules\/\.bin\/tauri build --bundles appimage,deb --config "\$UPDATER_CONFIG" -- --locked/);
  assert.match(BUILD_SCRIPT, /^cd shell && \.\.\/ui\/node_modules\/\.bin\/tauri build --bundles appimage -- --locked$/m);
  assert.match(BUILD_SCRIPT, /^rustup toolchain install$/m);
  assert.match(BUILD_SCRIPT, /^npm --prefix ui ci$/m);
  // linuxdeploy is an AppImage, and the builder has no FUSE.
  assert.match(BUILD_SCRIPT, /^export APPIMAGE_EXTRACT_AND_RUN=1$/m);
  assert.equal(BUILDER_IMAGE, "jarvis-clean-linux-builder:local");
  const args = buildArgs({ out: "/repo/target/clean-linux/bundle", uid: 1000, updateRepo: "acme/jarvis" });
  assert.deepEqual(args.slice(0, 3), ["run", "--rm", "--interactive"]);
  assert.ok(args.includes(`${BUILD_VOLUME}:/build`), "cargo's target and the toolchain in a docker volume on disk, never /tmp");
  assert.ok(args.includes("/repo/target/clean-linux/bundle:/out"));
  assert.ok(args.includes("JARVIS_UPDATE_REPO=acme/jarvis"));
  assert.ok(args.includes("HOST_UID=1000"));
  assert.ok(args.includes(BUILDER_IMAGE));
});

test("the builder image is Ubuntu 24.04 pinned, with release.yml's apt list, Node and rustup, and nothing of the private runner's", () => {
  const release = readFileSync(new URL("../.github/workflows/release.yml", import.meta.url), "utf8");
  assert.match(BUILDER, /^FROM ubuntu:24\.04@sha256:[0-9a-f]{64}$/m);
  // release.yml's bundle-linux apt packages, each one in the builder.
  const listed = /bundle-linux:[\s\S]*?apt-get install --yes --no-install-recommends \\\n([\s\S]*?)\n\n/.exec(release)?.[1];
  assert.ok(listed, "release.yml's bundle-linux apt step");
  for (const pkg of listed.replace(/\\\n/g, " ").split(/\s+/).filter(Boolean)) {
    assert.match(BUILDER.replace(/^#.*$/gm, ""), new RegExp(`\\b${pkg}\\b`), `${pkg} is installed in the builder`);
  }
  assert.match(BUILDER, /node:24\.\d+\.\d+-[\w.-]+@sha256:[0-9a-f]{64}/, "Node 24, the .nvmrc line, pinned by digest");
  assert.equal(readFileSync(new URL("../.nvmrc", import.meta.url), "utf8").trim(), "24");
  assert.match(BUILDER, /rustup-init/);
  assert.doesNotMatch(readFileSync(new URL("./clean-linux/run.mjs", import.meta.url), "utf8") + BUILDER + DOCKERFILE, /ci\/runners|jarvis-linux-runner/, "the public tree has no ci/runners");
});

test("SHA256SUMS holds the AppImage's line exactly as the release's sums.mjs writes it", () => {
  const bytes = Buffer.from("an AppImage");
  const name = "Jarvis_0.2.1_amd64.AppImage";
  const release = sums("0.2.1", [
    { name: "Jarvis_0.2.1_aarch64.app.tar.gz", bytes: Buffer.from("mac") },
    { name, bytes },
    { name: "Jarvis_0.2.1_x64-setup.exe", bytes: Buffer.from("win") },
  ]);
  const line = release.split("\n").find((each) => each.endsWith(`  ${name}`));
  assert.equal(sumsText([{ name, bytes }]), `${line}\n`);
});

test("the server has no network at all and serves the release folder read-only on its loopback", () => {
  const args = serverArgs("/srv/release");
  assert.deepEqual(args.slice(0, 9), ["run", "--detach", "--rm", "--name", SERVER, "--network", "none", "--volume", "/srv/release:/srv:ro"]);
  assert.ok(args.includes(SERVER_IMAGE));
  assert.ok(!args.includes("--publish") && !args.some((arg) => /^--network=?host/.test(arg)), "nothing published, no host network");
});

test("the clean machine shares only the server's network: its one way out is the local release server", () => {
  const args = clientArgs();
  assert.equal(args[args.indexOf("--network") + 1], `container:${SERVER}`);
  assert.equal(args.filter((arg) => arg === "--network").length, 1);
  assert.ok(!args.includes("--publish") && !args.includes("--privileged") && !args.includes("--device"), "no port, no device: no /dev/fuse");
  assert.ok(args.includes("--name") && args.includes(CLIENT));
  assert.ok(args.includes(IMAGE));
  assert.ok(args.includes(`JARVIS_INSTALL_BASE=${BASE}`));
  assert.ok(args.includes(`INSTALL_URL=${BASE}/install.sh`));
  assert.match(BASE, /^http:\/\/127\.0\.0\.1:\d+$/, "install.sh takes plain http only on 127.0.0.1");
});

test("against the public site the clean machine has the network and runs the command a user types, with no override", () => {
  const args = clientArgs("https://owner.github.io/name");
  assert.ok(!args.includes("--network"), "the default network: GitHub is reachable");
  assert.ok(args.includes("INSTALL_URL=https://owner.github.io/name/install.sh"));
  assert.ok(!args.some((arg) => arg.startsWith("JARVIS_INSTALL_BASE")), "install.sh reads the public release as a user's does");
  assert.ok(!args.includes("--publish") && !args.includes("--privileged") && !args.includes("--device"));
});

test("the public site's address names the repository its release comes from", () => {
  assert.equal(siteSlug("https://owner.github.io/name"), "owner/name");
  assert.equal(siteSlug("https://owner.github.io/name/"), "owner/name");
  assert.throws(() => siteSlug("https://example.com/name"), /github\.io/);
});

test("the image is a clean desktop user: ubuntu 24.04 pinned, xvfb, dbus-x11, curl, a user, and no git, gh, claude or FUSE", () => {
  assert.match(DOCKERFILE, /^FROM ubuntu:24\.04@sha256:[0-9a-f]{64}$/m);
  for (const pkg of ["xvfb", "dbus-x11", "curl"]) {
    assert.match(DOCKERFILE, new RegExp(`\\b${pkg}\\b`), pkg);
  }
  assert.match(DOCKERFILE, /^USER me$/m);
  for (const absent of ["git", "gh", "fuse", "libfuse2", "libfuse2t64"]) {
    assert.doesNotMatch(DOCKERFILE.replace(/^#.*$/gm, "").replace(/command -v [^;\n]*/g, ""), new RegExp(`(install[^\\n]*\\s|\\s)${absent}(\\s|$)`), `${absent} is not installed`);
  }
  // The build itself fails when one of them came in with another package.
  assert.match(DOCKERFILE, /! command -v git/);
  assert.match(DOCKERFILE, /! command -v gh/);
  assert.match(DOCKERFILE, /! command -v claude/);
  assert.match(DOCKERFILE, /libfuse\.so\.2/);
});

const EVIDENCE = [
  "noise before",
  "=== tools ===",
  "no git",
  "no gh",
  "no claude",
  "no libfuse.so.2",
  "no /dev/fuse",
  "=== network ===",
  "unreachable",
  "=== install ===",
  "Installing from http://127.0.0.1:8080",
  "Jarvis v0.2.1 for Linux (x86_64)",
  "Downloading… done",
  "Checking the download… ok",
  "Installing to /home/me/.local/bin/Jarvis.AppImage",
  "Starting Jarvis…",
  "Done. Jarvis updates itself from now on.",
  "exit 0",
  "=== sum ===",
  `${"a".repeat(64)}  /home/me/.local/bin/Jarvis.AppImage`,
  "=== desktop ===",
  "[Desktop Entry]",
  `Exec=${DESKTOP_EXEC}`,
  "=== processes ===",
  "12 /tmp/appimage_extracted_x/usr/bin/jarvis-shell",
  "40 /tmp/appimage_extracted_x/usr/bin/jarvis-engine serve",
  "=== log ===",
  "[2026-11-28][10:00:00][jarvis_shell][INFO] starting the engine",
  "=== data ===",
  "store.json",
  "=== end ===",
].join("\n");

test("the container's evidence is read section by section", () => {
  const evidence = parseEvidence(EVIDENCE);
  assert.deepEqual(evidence.tools, ["no git", "no gh", "no claude", "no libfuse.so.2", "no /dev/fuse"]);
  assert.deepEqual(evidence.network, ["unreachable"]);
  assert.equal(evidence.install.at(-1), "exit 0");
  assert.deepEqual(evidence.data, ["store.json"]);
  assert.equal(evidence.end, undefined);
});

test("a clean run passes every check, each with its evidence", () => {
  const rows = judge(parseEvidence(EVIDENCE), { sum: "a".repeat(64) });
  assert.deepEqual(
    rows.map((row) => [row.check, row.result]),
    [
      ["clean machine", "PASS"],
      ["no way out", "PASS"],
      ["install.sh ran", "PASS"],
      ["AppImage in place, checksum verified", "PASS"],
      ["launcher", "PASS"],
      ["app starts", "PASS"],
      ["engine up", "PASS"],
    ],
  );
  assert.ok(rows.every((row) => row.evidence.length > 0));
  assert.equal(resultLine(rows[3]), `PASS AppImage in place, checksum verified: ${rows[3].evidence}`);
});

test("each check fails on its own fault", () => {
  const swap = (from, to) => judge(parseEvidence(EVIDENCE.replace(from, to)), { sum: "a".repeat(64) });
  const result = (rows, check) => rows.find((row) => row.check === check).result;
  assert.equal(result(swap("no git", "/usr/bin/git"), "clean machine"), "FAIL");
  assert.equal(result(swap("no /dev/fuse", "/dev/fuse"), "clean machine"), "FAIL");
  assert.equal(result(swap("unreachable", "reached"), "no way out"), "FAIL");
  assert.equal(result(swap("exit 0", "exit 1"), "install.sh ran"), "FAIL");
  assert.equal(result(swap("Checking the download… ok", "Checking the download… failed"), "install.sh ran"), "FAIL");
  assert.equal(result(judge(parseEvidence(EVIDENCE), { sum: "b".repeat(64) }), "AppImage in place, checksum verified"), "FAIL");
  assert.equal(result(swap(`Exec=${DESKTOP_EXEC}`, 'Exec="/home/me/.local/bin/Jarvis.AppImage"'), "launcher"), "FAIL");
  assert.equal(result(swap("usr/bin/jarvis-shell", "usr/bin/other"), "app starts"), "FAIL");
  assert.equal(result(swap("jarvis-engine serve", "other"), "engine up"), "FAIL");
  assert.equal(result(swap("starting the engine", "the shell could not start"), "engine up"), "FAIL");
  // Against the public site the network is the way in, so it must be reached.
  const online = (text) => judge(parseEvidence(text), { sum: "a".repeat(64), online: true });
  assert.equal(result(online(EVIDENCE), "network reached"), "FAIL");
  assert.equal(result(online(EVIDENCE.replace("unreachable", "reached")), "network reached"), "PASS");
  assert.ok(!online(EVIDENCE).some((row) => row.check === "no way out"));
  // No evidence at all (the container never got there) fails, never passes.
  assert.ok(judge({}, { sum: "a".repeat(64) }).every((row) => row.result === "FAIL"));
});
