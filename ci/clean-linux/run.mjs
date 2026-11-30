#!/usr/bin/env node
// `install.sh` on a clean Linux desktop (plan P5 Task 18 Step 4 (a), check C8): this branch's own release AppImage,
// served with its SHA256SUMS by a local release server, installed in a clean container (`Dockerfile`: no git, gh,
// claude or FUSE) with `curl -fsSL <base>/install.sh | sh` and `JARVIS_INSTALL_BASE=<base>`, then the AppImage, the
// launcher and the start checked, each line PASS or FAIL with its evidence. The controller alone runs it.
//
//   node ci/clean-linux/run.mjs [--rebuild]
//   node ci/clean-linux/run.mjs --site https://<owner>.github.io/<name>   (Task 19 Step 5: the public release, online)
//
// - The bundle: `target/clean-linux/bundle/Jarvis_<version>_amd64.AppImage`, built from this checkout's HEAD (a
//   `git archive`: committed files only) when it is missing, when it was built from another commit, or with
//   `--rebuild`. It is built as release.yml builds it, in a builder image of this folder (`Builder.Dockerfile`: Ubuntu
//   24.04 like GitHub's ubuntu-24.04 runner, with what the bundle job installs), with release.yml's bundle command less
//   the updater artifacts (they need the signing key). Never on this
//   machine: an AppImage carries the build machine's libraries, and this PC's glibc (2.43) is newer than Ubuntu
//   24.04's (2.39), so a local bundle stops at once on a clean 24.04 ("GLIBC_2.43 not found", 2026-11-28). cargo's
//   target, the toolchain and the caches live in the docker volume `jarvis-clean-linux-build` (on disk; never a folder
//   under /tmp). A first build takes about 25 minutes. Its helpers are stage-engine's placeholders: the clean
//   machine starts the app, never a WSL or ssh helper.
// - The release folder `target/clean-linux/release/`: the AppImage, `SHA256SUMS` (its line as ci/release/sums.mjs
//   writes it) and `site/install.sh` as it is (the slug placeholder: the override names the base).
// - Two containers, and no way out: the server (Node's image, `--network none`) serves the release folder on its own
//   loopback, and the clean machine joins only that network namespace (`--network container:<server>`), so
//   `http://127.0.0.1:<port>` is the server, the one plain-http address install.sh accepts, and GitHub is unreachable
//   (the container checks it). No port is published on this machine.
// - The clean machine's script comes on stdin, so no process's argv names Jarvis but Jarvis itself.
import { execFileSync, spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { sumLine } from "../release/sums.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const REPO = join(HERE, "..", "..");

/** The clean machine's image, built from this folder. */
export const IMAGE = "jarvis-clean-linux:local";
/** The release server's container and image (a Node image this machine has: the `.nvmrc` line). */
export const SERVER = "jarvis-clean-linux-release";
export const SERVER_IMAGE = "node:24.22.1-bookworm-slim";
/** The clean machine's container. */
export const CLIENT = "jarvis-clean-linux";
/** The release server's port on the shared loopback, and the base install.sh is given. */
export const PORT = 8080;
export const BASE = `http://127.0.0.1:${PORT}`;
/** The clean machine's user and home (the Dockerfile's). */
export const HOME = "/home/me";
/** The launcher's `Exec=` on a machine with no FUSE (C8, install.sh's `has_fuse2`). */
export const DESKTOP_EXEC = `env APPIMAGE_EXTRACT_AND_RUN=1 "${HOME}/.local/bin/Jarvis.AppImage"`;
/** The builder's image, built from `Builder.Dockerfile`: Ubuntu 24.04, Tauri's build packages, Node and rustup. */
export const BUILDER_IMAGE = "jarvis-clean-linux-builder:local";
/** The builder's Dockerfile, in this folder. */
export const BUILDER_DOCKERFILE = "Builder.Dockerfile";
/** The builder's docker volume: cargo's target, the toolchain, cargo's and npm's caches, and the copied checkout. */
export const BUILD_VOLUME = "jarvis-clean-linux-build";
/**
 * What the builder runs, the checkout's tar on its stdin: release.yml's steps (the toolchain, the UI's packages, its
 * bundle command less `--config "$UPDATER_CONFIG"` and the `.deb`), then the AppImage copied to `/out`, owned by the
 * host's user. Node 24 (the `.nvmrc` line) and `file` (release.yml's apt step) are in the image.
 */
export const BUILD_SCRIPT = `set -eu
# rustup lives where the image put it (its CARGO_HOME); its crate cache goes to the volume.
export RUSTUP_HOME=/build/rustup CARGO_HOME=/opt/rustup CARGO_TARGET_DIR=/build/target npm_config_cache=/build/npm
export PATH=/opt/rustup/bin:$PATH
mkdir -p /build/registry
ln -sfn /build/registry /opt/rustup/registry
# linuxdeploy is itself an AppImage and a container has no FUSE, so it runs unpacked.
export APPIMAGE_EXTRACT_AND_RUN=1
rm -rf /build/src
mkdir -p /build/src
tar -x -C /build/src
cd /build/src
rustup toolchain install
npm --prefix ui ci
rm -rf /build/target/release/bundle
cd shell && ../ui/node_modules/.bin/tauri build --bundles appimage -- --locked
cp /build/target/release/bundle/appimage/Jarvis_*_amd64.AppImage /out/
chown "$HOST_UID" /out/Jarvis_*_amd64.AppImage
`;
/** How long the clean machine waits for the engine after install.sh, in seconds. */
const ENGINE_WAIT = 120;

/** The AppImage of `version` among the bundle folder's `names`: the one name install.sh looks for. */
export function appImageName(version, names) {
  const name = `Jarvis_${version}_amd64.AppImage`;
  if (!names.includes(name)) throw new Error(`no ${name} in the bundle folder`);
  return name;
}

/** `SHA256SUMS` of `files` (`{name, bytes}`), each line as the release writes it. */
export function sumsText(files) {
  return files.map(({ name, bytes }) => sumLine(name, bytes)).join("");
}

/** A file server on 127.0.0.1:{@link PORT} of `/srv`'s files by their base name, each request logged. */
const SERVE_JS = `const http = require("http"), fs = require("fs"), path = require("path");
http.createServer((req, res) => {
  const name = path.basename(decodeURIComponent(req.url.split("?")[0]));
  const file = path.join("/srv", name);
  fs.stat(file, (error, stat) => {
    console.log(req.method, req.url, error || !stat.isFile() ? 404 : 200);
    if (error || !stat.isFile()) { res.writeHead(404); res.end(); return; }
    res.writeHead(200, { "content-length": stat.size });
    fs.createReadStream(file).pipe(res);
  });
}).listen(${PORT}, "127.0.0.1", () => console.log("listening"));`;

/** `docker` arguments of the builder: the volume at `/build`, the bundle folder `out` at `/out`, the update repository build.rs needs (the archive has no `.git`). */
export function buildArgs({ out, uid, updateRepo }) {
  return [
    "run",
    "--rm",
    "--interactive",
    "--user",
    "root",
    "--entrypoint",
    "bash",
    "--volume",
    `${BUILD_VOLUME}:/build`,
    "--volume",
    `${out}:/out`,
    "--env",
    `JARVIS_UPDATE_REPO=${updateRepo}`,
    "--env",
    `HOST_UID=${uid}`,
    BUILDER_IMAGE,
    "-c",
    BUILD_SCRIPT,
  ];
}

/** `docker` arguments of the release server: no network but its loopback, the release folder `dir` read-only. */
export function serverArgs(dir) {
  return ["run", "--detach", "--rm", "--name", SERVER, "--network", "none", "--volume", `${dir}:/srv:ro`, SERVER_IMAGE, "node", "-e", SERVE_JS];
}

/**
 * `docker` arguments of the clean machine, its script on stdin. With no `site`: the server's network namespace only,
 * install.sh pointed at the local release. With a `site` (Task 19 Step 5): the default network and the public page's
 * `install.sh` as a user types it, with no override, so it downloads the public release from GitHub.
 */
export function clientArgs(site) {
  const reach = site
    ? ["--env", `INSTALL_URL=${site.replace(/\/$/, "")}/install.sh`]
    : ["--network", `container:${SERVER}`, "--env", `JARVIS_INSTALL_BASE=${BASE}`, "--env", `INSTALL_URL=${BASE}/install.sh`];
  return ["run", "--rm", "--interactive", "--name", CLIENT, ...reach, "--shm-size", "256m", IMAGE, "bash", "-s"];
}

/** The `owner/name` a public page `https://<owner>.github.io/<name>` serves the release of. */
export function siteSlug(site) {
  const found = /^https:\/\/([^./]+)\.github\.io\/([^/]+)\/?$/.exec(site);
  if (!found) throw new Error(`${site} is no https://<owner>.github.io/<name> page`);
  return `${found[1]}/${found[2]}`;
}

/** What the clean machine runs, as `me`: the facts before, the install as a user types it, then the facts after. */
export const CLIENT_SCRIPT = `set -u
set -o pipefail
section() { printf '=== %s ===\\n' "$1"; }
section tools
for tool in git gh claude; do command -v "$tool" || echo "no $tool"; done
ls /lib/x86_64-linux-gnu/libfuse.so.2 /usr/lib/x86_64-linux-gnu/libfuse.so.2 2>/dev/null || echo "no libfuse.so.2"
if [ -e /dev/fuse ]; then echo /dev/fuse; else echo "no /dev/fuse"; fi
section network
if curl -sS -m 5 -o /dev/null https://github.com 2>/dev/null; then echo reached; else echo unreachable; fi
# The desktop: a display and a session bus, as a logged-in user has them.
Xvfb :99 -screen 0 1280x800x24 -nolisten tcp >/tmp/xvfb.log 2>&1 &
export DISPLAY=:99
eval "$(dbus-launch --sh-syntax)"
sleep 2
section install
curl -fsSL "$INSTALL_URL" | sh 2>&1
echo "exit $?"
waited=0
while [ "$waited" -lt ${ENGINE_WAIT} ] && ! pgrep -f '/jarvis-engine( |$)' >/dev/null; do sleep 1; waited=$((waited + 1)); done
# The engine's first lines and its data folder, a moment after it started.
sleep 10
section sum
sha256sum "$HOME/.local/bin/Jarvis.AppImage" 2>&1
stat -c 'mode %a' "$HOME/.local/bin/Jarvis.AppImage" 2>&1
section desktop
cat "$HOME/.local/share/applications/jarvis.desktop" 2>&1
section processes
ps -eo pid=,args= | grep -i jarvis | grep -v -e grep -e 'bash -s'
section log
cat "$HOME"/.local/share/dev.jarvis.hud/logs/*.log 2>&1 | tail -n 40
section data
ls -a "$HOME/.local/share/dev.jarvis.hud" 2>&1
section end
`;

/** The clean machine's output as its sections: `{tools: [lines], network: [...], …}`; lines before the first are dropped. */
export function parseEvidence(text) {
  const evidence = {};
  let section = null;
  for (const line of text.split("\n")) {
    const head = /^=== (\w+) ===$/.exec(line);
    if (head) {
      section = head[1] === "end" ? null : head[1];
      if (section) evidence[section] = [];
    } else if (section && line !== "") {
      evidence[section].push(line);
    }
  }
  return evidence;
}

/**
 * The checks of (a), each `{check, result: PASS|FAIL, evidence}`, from the clean machine's `evidence` and the served
 * AppImage's `sum`. `online` (against the public site): the network must be reached, not refused.
 */
export function judge(evidence, { sum, online = false }) {
  const lines = (key) => evidence[key] ?? [];
  const row = (check, pass, words) => ({ check, result: pass ? "PASS" : "FAIL", evidence: words || "no evidence: the container printed nothing here" });
  const tools = lines("tools");
  const install = lines("install");
  const installed = lines("sum").find((line) => line.endsWith(`  ${HOME}/.local/bin/Jarvis.AppImage`));
  const exec = lines("desktop").find((line) => line.startsWith("Exec="));
  const processes = lines("processes");
  const shell = processes.find((line) => /\/jarvis-shell( |$)|Jarvis\.AppImage( |$)/.test(line));
  const engine = processes.find((line) => /\/jarvis-engine( |$)/.test(line));
  const started = lines("log").find((line) => line.includes("starting the engine"));
  const broken = lines("log").find((line) => line.includes("could not start"));
  const clean = ["no git", "no gh", "no claude", "no libfuse.so.2", "no /dev/fuse"];
  return [
    row("clean machine", clean.every((line) => tools.includes(line)) && tools.length === clean.length, tools.join("; ")),
    online
      ? row("network reached", lines("network").join("") === "reached", lines("network").length > 0 ? `https://github.com from the container: ${lines("network").join(" ")}` : "")
      : row("no way out", lines("network").join("") === "unreachable", lines("network").length > 0 ? `https://github.com from the container: ${lines("network").join(" ")}` : ""),
    row(
      "install.sh ran",
      install.at(-1) === "exit 0" && install.includes("Checking the download… ok") && install.some((line) => line.startsWith("Done.")),
      install.filter((line) => /^(Installing from|Jarvis v|Checking the download|Stopped|Done\.|exit )/.test(line)).join("; "),
    ),
    row("AppImage in place, checksum verified", installed?.slice(0, 64) === sum, installed ? `installed ${installed.slice(0, 64)}, served ${sum}; ${lines("sum").slice(1).join(" ")}` : lines("sum").join(" ")),
    row("launcher", exec === `Exec=${DESKTOP_EXEC}`, exec ?? lines("desktop").join(" ")),
    row("app starts", shell !== undefined, shell ?? processes.join("; ")),
    row("engine up", engine !== undefined && started !== undefined && broken === undefined, [engine, started, broken].filter(Boolean).join("; ")),
  ];
}

/** One printed result: `PASS <check>: <evidence>`. */
export function resultLine({ check, result, evidence }) {
  return `${result} ${check}: ${evidence}`;
}

function docker(args, options = {}) {
  return execFileSync("docker", args, { encoding: "utf8", stdio: ["ignore", "pipe", "inherit"], ...options });
}

/** The `owner/name` of this checkout's `origin` on GitHub, which build.rs bakes in as the update repository (never written to a file). */
function originSlug() {
  const url = execFileSync("git", ["remote", "get-url", "origin"], { cwd: REPO, encoding: "utf8" }).trim();
  const slug = /github\.com[:/]([^/]+\/[^/]+?)(?:\.git)?$/.exec(url)?.[1];
  if (!slug) throw new Error("origin is no GitHub repository: build.rs needs one for the update repository");
  return slug;
}

/** The bundle's AppImage path, built in the builder image from `head` when it is missing, of another commit, or `rebuild` is asked. */
function bundle(version, head, rebuild) {
  const out = join(REPO, "target", "clean-linux", "bundle");
  const name = `Jarvis_${version}_amd64.AppImage`;
  const stamp = join(out, "commit.txt");
  const builtFrom = existsSync(stamp) ? readFileSync(stamp, "utf8").trim() : null;
  if (rebuild || !existsSync(join(out, name)) || builtFrom !== head) {
    rmSync(out, { recursive: true, force: true });
    mkdirSync(out, { recursive: true });
    console.log(`building the release AppImage of ${head} in ${BUILDER_IMAGE} (release.yml's bundle command, the volume ${BUILD_VOLUME})`);
    const began = Date.now();
    docker(["build", "--tag", BUILDER_IMAGE, "--file", join(HERE, BUILDER_DOCKERFILE), HERE], { stdio: ["ignore", "inherit", "inherit"] });
    const tar = execFileSync("git", ["archive", "--format=tar", head], { cwd: REPO, maxBuffer: 1024 * 1024 * 1024 });
    execFileSync("docker", buildArgs({ out, uid: process.getuid(), updateRepo: originSlug() }), { input: tar, stdio: ["pipe", "inherit", "inherit"] });
    writeFileSync(stamp, `${head}\n`);
    console.log(`built in ${Math.round((Date.now() - began) / 1000)} s`);
  }
  return join(out, appImageName(version, readdirSync(out)));
}

/** The clean machine's run: its output printed, then each check, written to `target/clean-linux/results.txt`; exits 1 on a FAIL. */
function runClient(args, { sum, online }, after = () => {}) {
  docker(["build", "--tag", IMAGE, HERE], { stdio: ["ignore", "inherit", "inherit"] });
  spawnSync("docker", ["rm", "--force", CLIENT], { stdio: "ignore" });
  let output = "";
  try {
    const run = spawnSync("docker", args, { input: CLIENT_SCRIPT, encoding: "utf8", timeout: 600_000, maxBuffer: 64 * 1024 * 1024 });
    output = `${run.stdout ?? ""}`;
    if (run.stderr) process.stderr.write(run.stderr);
    console.log("--- the clean machine's output ---");
    console.log(output.trimEnd());
    after();
  } finally {
    spawnSync("docker", ["rm", "--force", CLIENT, SERVER], { stdio: "ignore" });
  }
  const rows = judge(parseEvidence(output), { sum, online });
  console.log("--- results ---");
  for (const each of rows) console.log(resultLine(each));
  mkdirSync(join(REPO, "target", "clean-linux"), { recursive: true });
  writeFileSync(join(REPO, "target", "clean-linux", "results.txt"), `${rows.map(resultLine).join("\n")}\n`);
  process.exit(rows.every((each) => each.result === "PASS") ? 0 : 1);
}

/**
 * Task 19 Step 5: `curl -fsSL <site>/install.sh | sh` as a user types it, against the public release of the committed
 * version. The AppImage's sum to compare is the release's own `SHA256SUMS` line, read from GitHub.
 */
async function publicRun(site, version) {
  const name = `Jarvis_${version}_amd64.AppImage`;
  const url = `https://github.com/${siteSlug(site)}/releases/download/v${version}/SHA256SUMS`;
  const answer = await fetch(url);
  if (!answer.ok) throw new Error(`${url}: HTTP ${answer.status}`);
  const line = (await answer.text()).split("\n").find((each) => each.endsWith(`  ${name}`));
  if (!line) throw new Error(`${url} has no line for ${name}`);
  console.log(`public release v${version}: ${line}`);
  runClient(clientArgs(site), { sum: line.slice(0, 64), online: true });
}

async function main(argv) {
  const version = JSON.parse(readFileSync(join(REPO, "shell", "tauri.conf.json"), "utf8")).version;
  const siteAt = argv.indexOf("--site");
  if (siteAt !== -1) return publicRun(argv[siteAt + 1] ?? "", version);
  const rebuild = argv.includes("--rebuild");
  const head = execFileSync("git", ["rev-parse", "HEAD"], { cwd: REPO, encoding: "utf8" }).trim();
  const appImage = bundle(version, head, rebuild);
  console.log(`bundle ${appImage} (${statSync(appImage).mtime.toISOString()}), built from ${head.slice(0, 8)}`);

  const release = join(REPO, "target", "clean-linux", "release");
  rmSync(release, { recursive: true, force: true });
  mkdirSync(release, { recursive: true });
  const name = appImageName(version, [appImage.split("/").at(-1)]);
  copyFileSync(appImage, join(release, name));
  copyFileSync(join(REPO, "site", "install.sh"), join(release, "install.sh"));
  const bytes = readFileSync(join(release, name));
  const sums = sumsText([{ name, bytes }]);
  writeFileSync(join(release, "SHA256SUMS"), sums);
  const sum = sums.slice(0, 64);

  spawnSync("docker", ["rm", "--force", CLIENT, SERVER], { stdio: "ignore" });
  docker(serverArgs(release));
  for (let tries = 0; !docker(["logs", SERVER]).includes("listening"); tries += 1) {
    if (tries > 50) {
      spawnSync("docker", ["rm", "--force", SERVER], { stdio: "ignore" });
      throw new Error("the release server did not listen");
    }
    execFileSync("sleep", ["0.2"]);
  }
  runClient(clientArgs(), { sum, online: false }, () => {
    console.log("--- what the release server served ---");
    console.log(docker(["logs", SERVER]).trimEnd());
  });
}

if (process.argv[1] && pathToFileURL(process.argv[1]).href === import.meta.url) {
  await main(process.argv.slice(2));
}
