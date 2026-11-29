// Builds `jarvis-engine` for the host and stages it where Tauri looks for it.
//
//   node shell/scripts/stage-engine.mjs [--release]
//
// `--release` builds the release engine, except under `cargo tauri build --debug` (the CLI sets
// `TAURI_ENV_DEBUG=true` for the hook): a debug shell carries the debug engine (`releaseStage`).
//
// - `shell/binaries/jarvis-engine-<host triple>[.exe]` is the `externalBin`
//   sidecar. tauri-build fails when it is missing, so every Rust gate runs
//   this first.
// - `shell/resources/helpers/<target>/jarvis-engine` are the helper builds every
//   bundle carries (`tauri.conf.json`): the shell passes the folder as
//   `serve --helpers-dir`, and the engine installs from it onto each `wsl` and
//   `ssh` host. They are built elsewhere (CI); `JARVIS_HELPERS_DIR` names a folder
//   of the same shape. A target it does not hold gets a placeholder, which keeps
//   the bundle config valid and which the engine does not take for a build: a
//   host of that target whose helper is not this build stays out of date.
// - `ui/dist` is the `web` resource (the built HUD the engine's gateway serves, Ruling RB-7),
//   which `npm --prefix ui run build` (the bundle's beforeBuildCommand) fills. tauri-build fails
//   on a resource path that does not exist and skips an empty folder, so a checkout with no UI
//   build gets an empty `ui/dist`: the Rust gates need no UI build. Such a shell has no `web`
//   folder beside it, and its gateway, once turned on, shows the error "the web root …: No such
//   file". With `--release` (the bundle's stage) a missing `ui/dist/index.html` fails the stage:
//   a release ships no empty web root. tauri-build copies `ui/dist` into `<target dir>/<profile>/web`
//   and deletes nothing there, so the stage drops from that folder what `ui/dist` no longer holds
//   (old `index-*.js` generations): the shell's web root is then `ui/dist` once its build ran. Not
//   the whole folder: tauri-build copies only when cargo runs it again, which an unchanged
//   `ui/dist` does not, and the shell would be left with no web root. Build the UI first.
// - `JARVIS_HELPERS_FROM_RELEASE=1` downloads the four builds CI uploads on each
//   push to `main` (the draft prerelease `helpers-v<engine version>`, assets
//   `jarvis-engine-<target>`) with an authenticated `gh`, into
//   `target/helpers-release`, and stages them. `JARVIS_HELPERS_FROM_RELEASE=v<x.y.z>`
//   downloads them from that release instead: release.yml builds the helpers into
//   its own draft `v<app version>` from the tag's commit (design call 1). Off by
//   default (unset, empty or `0`): no gate needs it, and the default stages with no
//   network; any other value is refused. The bundle jobs set it, and from a
//   release a target with no build fails the stage: a release ships no placeholder.
import { spawnSync } from "node:child_process";
import { chmodSync, closeSync, copyFileSync, existsSync, mkdirSync, openSync, readdirSync, readSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const shellDir = join(dirname(fileURLToPath(import.meta.url)), "..");
const repoRoot = join(shellDir, "..");

// Non-login shells lack cargo on PATH in WSL; prefer rustup's own location.
const cargoBin = join(homedir(), ".cargo", "bin", process.platform === "win32" ? "cargo.exe" : "cargo");
const cargo = spawnSync(cargoBin, ["--version"]).error ? "cargo" : cargoBin;

function run(command, args, options = {}) {
  const result = spawnSync(command, args, { cwd: repoRoot, encoding: "utf8", ...options });
  if (result.error) throw result.error;
  if (result.status !== 0) {
    throw new Error(`${command} ${args.join(" ")} exited with ${result.status}`);
  }
  return result.stdout;
}

/** The `host:` line of `cargo -vV`: the triple Tauri names the sidecar by. */
export function hostTriple(verbose) {
  const line = verbose.split("\n").find((l) => l.startsWith("host:"));
  if (!line) throw new Error("cargo -vV printed no `host:` line");
  return line.slice("host:".length).trim();
}

/** Builds the engine and returns the path of its executable. */
function buildEngine(release) {
  const args = ["build", "-p", "jarvis-engine", "--bin", "jarvis-engine", "--message-format=json-render-diagnostics"];
  if (release) args.push("--release");
  // Cargo reports the artifact path itself, so a CARGO_TARGET_DIR is honoured.
  const stdout = run(cargo, args, { stdio: ["ignore", "pipe", "inherit"], maxBuffer: 64 * 1024 * 1024 });
  const artifacts = stdout
    .split("\n")
    .filter((l) => l.startsWith("{"))
    .map((l) => JSON.parse(l))
    .filter((m) => m.reason === "compiler-artifact" && m.executable && m.target.name === "jarvis-engine");
  if (artifacts.length === 0) throw new Error("cargo built no jarvis-engine executable");
  return artifacts.at(-1).executable;
}

/** The targets a helper is built for; the engine's `Target` names the same four. */
const HELPER_TARGETS = ["x86_64-unknown-linux-musl", "aarch64-unknown-linux-musl", "x86_64-apple-darwin", "aarch64-apple-darwin"];

/**
 * Stages each helper build `JARVIS_HELPERS_DIR` holds and a placeholder for the rest; returns the
 * folder. With `placeholders: false` a target it lacks is an error, before anything is staged.
 */
export function stageHelpers(env, resourcesDir, warn, { placeholders = true } = {}) {
  const helpers = join(resourcesDir, "helpers");
  const sourceOf = (target) => env.JARVIS_HELPERS_DIR && join(env.JARVIS_HELPERS_DIR, target, "jarvis-engine");
  const missing = HELPER_TARGETS.filter((target) => {
    const source = sourceOf(target);
    return !(source && existsSync(source));
  });
  if (missing.length > 0 && !placeholders) {
    throw new Error(`no helper build for ${missing.join(", ")}: a release ships no placeholder`);
  }
  for (const target of HELPER_TARGETS) {
    const dest = join(helpers, target, "jarvis-engine");
    mkdirSync(dirname(dest), { recursive: true });
    if (missing.includes(target)) {
      writeFileSync(dest, "missing");
    } else {
      copyFileSync(sourceOf(target), dest);
    }
  }
  if (missing.length > 0) {
    warn(`JARVIS_HELPERS_DIR holds no helper build for ${missing.join(", ")}: a host of such a target without this build's helper stays out of date.`);
  }
  return helpers;
}

/** The `jarvis-engine` package's version in `cargo metadata --no-deps --format-version 1`'s JSON. */
export function engineVersionOf(metadata) {
  const engine = JSON.parse(metadata).packages.find((p) => p.name === "jarvis-engine");
  if (!engine) throw new Error("cargo metadata names no jarvis-engine package");
  return engine.version;
}

/** The CPU a build is for, by its header: ELF `e_machine` or 64-bit Mach-O `cputype`, little-endian. */
const CPU_OF = {
  "x86_64-unknown-linux-musl": { elf: 0x3e },
  "aarch64-unknown-linux-musl": { elf: 0xb7 },
  "x86_64-apple-darwin": { macho: 0x01000007 },
  "aarch64-apple-darwin": { macho: 0x0100000c },
};

/** The helper target `file`'s header names, else none. */
export function targetOfBuild(file) {
  const header = Buffer.alloc(20);
  const fd = openSync(file, "r");
  let read;
  try {
    read = readSync(fd, header, 0, header.length, 0);
  } finally {
    closeSync(fd);
  }
  if (read < header.length) return undefined;
  const elf = header.readUInt32BE(0) === 0x7f454c46 && header[5] === 1 ? header.readUInt16LE(18) : undefined;
  const macho = header.readUInt32LE(0) === 0xfeedfacf ? header.readUInt32LE(4) : undefined;
  return HELPER_TARGETS.find((target) => (elf !== undefined && CPU_OF[target].elf === elf) || (macho !== undefined && CPU_OF[target].macho === macho));
}

/**
 * Downloads the helper builds of the release `tag` with `gh` (on `env.PATH`) into a fresh `dir`,
 * laid out as `<target>/jarvis-engine`; returns `dir`. A target the release lacks, or whose asset
 * is not a build for that target's CPU (`warn` says which), is left out, so `stageHelpers` stages a
 * placeholder and warns.
 */
export function helpersFromRelease(tag, dir, env, warn) {
  rmSync(dir, { recursive: true, force: true });
  const download = join(dir, "download");
  mkdirSync(download, { recursive: true });
  const args = ["release", "download", tag, "--pattern", "jarvis-engine-*", "--dir", download];
  const result = spawnSync("gh", args, { cwd: repoRoot, env, encoding: "utf8", stdio: ["ignore", "inherit", "pipe"] });
  if (result.error) throw new Error(`gh ${args.slice(0, 3).join(" ")}: ${result.error.message}`);
  if (result.status !== 0) {
    const last = result.stderr.trim().split("\n").at(-1) ?? "";
    throw new Error(`gh ${args.slice(0, 3).join(" ")} exited with ${result.status}: ${last}`);
  }
  for (const target of HELPER_TARGETS) {
    const asset = join(download, `jarvis-engine-${target}`);
    if (!existsSync(asset)) continue;
    const found = targetOfBuild(asset);
    if (found !== target) {
      warn(
        found
          ? `release asset jarvis-engine-${target} is a build for ${found}: not staged`
          : `release asset jarvis-engine-${target} is no build this script knows: not staged`,
      );
      continue;
    }
    const dest = join(dir, target, "jarvis-engine");
    mkdirSync(dirname(dest), { recursive: true });
    renameSync(asset, dest);
    chmodSync(dest, 0o755);
  }
  rmSync(download, { recursive: true, force: true });
  return dir;
}

/** The values of `JARVIS_HELPERS_FROM_RELEASE` that leave the release download off. */
const OFF = [undefined, "", "0"];

/**
 * The release `JARVIS_HELPERS_FROM_RELEASE` names: `1` is `helpers-v<version()>` (the engine's
 * version, read only then), `v<x.y.z>` that tag; none when it is unset, empty or `0`. Any other
 * value is refused: read as off, a typo would stage placeholders into a release bundle.
 */
export function helpersRelease(env, version) {
  const flag = env.JARVIS_HELPERS_FROM_RELEASE;
  if (OFF.includes(flag)) return undefined;
  if (flag === "1") return `helpers-v${version()}`;
  if (/^v(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(flag)) return flag;
  throw new Error(`JARVIS_HELPERS_FROM_RELEASE is ${JSON.stringify(flag)}: set it to 1 (helpers-v<engine version>), v<x.y.z> (that release) or 0`);
}

/**
 * The folder `stageHelpers` stages from: `JARVIS_HELPERS_DIR`, or with `JARVIS_HELPERS_FROM_RELEASE`
 * on the download of `helpersRelease`'s release into `releaseDir`.
 */
export function helpersSource(env, version, releaseDir, warn) {
  const tag = helpersRelease(env, version);
  if (tag === undefined) return env.JARVIS_HELPERS_DIR;
  if (env.JARVIS_HELPERS_DIR) {
    throw new Error("set JARVIS_HELPERS_FROM_RELEASE or JARVIS_HELPERS_DIR, not both");
  }
  return helpersFromRelease(tag, releaseDir, env, warn);
}

/**
 * Stages the helper builds into `resourcesDir` from `helpersSource`'s folder. From the release (the
 * bundle jobs) every target must have its build: a release ships no placeholder. From
 * `JARVIS_HELPERS_DIR` alone (a dev build) a target it lacks gets the placeholder.
 */
export function stageFromSource(env, version, releaseDir, resourcesDir, warn) {
  const helpersDir = helpersSource(env, version, releaseDir, warn);
  // helpersSource refused every value helpersRelease does not read, so what is not off is on (no
  // second `helpersRelease`: its `1` would run `cargo metadata` again).
  const fromRelease = !OFF.includes(env.JARVIS_HELPERS_FROM_RELEASE);
  return stageHelpers({ ...env, JARVIS_HELPERS_DIR: helpersDir }, resourcesDir, warn, { placeholders: !fromRelease });
}

/**
 * Makes `dist` an empty folder when it does not exist (see the head); true when it made it. With
 * `release`, a `dist` with no `index.html` is an error instead: a release ships no empty web root.
 */
export function ensureWebRoot(dist, { release = false } = {}) {
  if (release) {
    if (!existsSync(join(dist, "index.html"))) {
      throw new Error(`no UI build at ${dist}: run \`npm --prefix ui run build\` first (a release ships no empty web root)`);
    }
    return false;
  }
  if (existsSync(dist)) return false;
  mkdirSync(dist, { recursive: true });
  return true;
}

/**
 * Removes from `staged` (tauri-build's copy of `dist`) every file or folder `dist` does not hold
 * as the same kind, depth first; what `dist` holds is left for tauri-build. No `staged` is nothing.
 */
export function pruneStagedWeb(dist, staged) {
  if (!existsSync(staged)) return;
  for (const entry of readdirSync(staged, { withFileTypes: true })) {
    const there = join(staged, entry.name);
    const source = join(dist, entry.name);
    const kept = existsSync(source) && statSync(source).isDirectory() === entry.isDirectory();
    if (!kept) {
      rmSync(there, { recursive: true, force: true });
    } else if (entry.isDirectory()) {
      pruneStagedWeb(source, there);
    }
  }
}

/**
 * Whether this stage builds the release engine: `--release` (the bundle's beforeBuildCommand), unless the Tauri CLI
 * runs that hook for `cargo tauri build --debug` (`TAURI_ENV_DEBUG=true`). A debug shell then carries the debug engine,
 * whose local helper takes the debug seams a release helper refuses (`--install-base`, user-flow P5 Task 17); before
 * this, the debug shell of every e2e run carried a release engine.
 */
export function releaseStage(argv, env) {
  return argv.includes("--release") && env.TAURI_ENV_DEBUG !== "true";
}

function main(argv) {
  const release = releaseStage(argv, process.env);
  const warn = (m) => console.warn(`warning: ${m}`);
  // First, so a release stage with no UI build fails before the engine's build.
  const dist = join(repoRoot, "ui", "dist");
  if (ensureWebRoot(dist, { release })) {
    warn(`no UI build at ${dist}: made it empty for tauri-build; \`npm --prefix ui run build\` fills it`);
  }
  const exe = process.platform === "win32" ? ".exe" : "";
  // `cargo -vV` prints the same `host:` line as `rustc -vV`, and cargo is the tool resolved above.
  const triple = hostTriple(run(cargo, ["-vV"]));
  const built = buildEngine(release);
  // The engine's profile folder is the shell's too (one target dir), where tauri-build puts `web`.
  pruneStagedWeb(dist, join(dirname(built), "web"));

  const binaries = join(shellDir, "binaries");
  mkdirSync(binaries, { recursive: true });
  const staged = join(binaries, `jarvis-engine-${triple}${exe}`);
  copyFileSync(built, staged);
  console.log(`staged ${staged}`);

  const version = () => engineVersionOf(run(cargo, ["metadata", "--no-deps", "--format-version", "1"], { maxBuffer: 64 * 1024 * 1024 }));
  const helpers = stageFromSource(process.env, version, join(repoRoot, "target", "helpers-release"), join(shellDir, "resources"), warn);
  console.log(`staged ${helpers}`);
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    main(process.argv.slice(2));
  } catch (error) {
    console.error(`stage-engine: ${error.message}`);
    process.exitCode = 1;
  }
}
