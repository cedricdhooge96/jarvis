// `site/install.sh` (plan P5, Task 11; D8 and its conditions 1 to 6, D9; board 2.2), run as
// `curl … | sh` runs it: the script on stdin of `/bin/sh`, in a temp HOME and TMPDIR, against a
// fake release served on 127.0.0.1. The PATH is the test's own: every tool the script may call
// is a wrapper that writes one line to a log and runs the real tool (the real curl, so its
// `--proto` flags are tested), and `uname`, `open`, `osascript`, `pgrep` and `pkill` are fakes.
// Nothing here downloads a real release or touches the user's own install.
import { after, before, describe, test } from "node:test";
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { createServer } from "node:http";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const SCRIPT = readFileSync(join(ROOT, "site/install.sh"), "utf8");
const PLACEHOLDER = "__JARVIS_SLUG__";
const SLUG = "owner-x/jarvis";
const MAC = "Jarvis_0.7.0_aarch64.app.tar.gz";
const LINUX = "Jarvis_0.7.0_amd64.AppImage";
const UID = String(process.getuid?.() ?? "");

// The real tools the script calls, run through a logging wrapper.
const REAL = ["curl", "tar", "gzip", "mktemp", "mkdir", "mv", "cp", "rm", "chmod", "cat", "grep", "cut", "sleep", "nohup", "env", "sysctl", "sed", "id"];

function which(name) {
  const found = spawnSync("sh", ["-c", `command -v ${name}`], { encoding: "utf8" }).stdout.trim();
  return found || undefined;
}

const sh = (text) => `#!/bin/sh\n${text}\n`;

/** A wrapper that logs `<name> <args>` and runs `real`. */
function wrapper(name, real, extra = "") {
  return sh(`printf '%s\\n' "${name} $*" >> "$FAKE_LOG"\n${extra}exec ${real} "$@"`);
}

/**
 * The test's PATH. `checksum`: "sha256sum" (Linux), "shasum" (a Mac's `shasum -a 256`, here
 * the real sha256sum behind it) or "none".
 */
function makeBin(dir, { checksum }) {
  mkdirSync(dir, { recursive: true });
  const put = (name, text) => {
    writeFileSync(join(dir, name), text);
    chmodSync(join(dir, name), 0o755);
  };
  for (const name of REAL) {
    const real = which(name);
    if (real) put(name, wrapper(name, real));
  }
  const realSum = which("sha256sum");
  // The checksum tool also logs the mode of the folder its file is in and of the file (umask 077).
  const logDir = `printf 'mode %s %s\\n' "$(${which("stat")} -c %a "$(dirname "$last")")" "$(${which("stat")} -c %a "$last")" >> "$FAKE_LOG"\n`;
  const lastArg = 'for last in "$@"; do :; done\n';
  if (checksum === "sha256sum") put("sha256sum", wrapper("sha256sum", realSum, lastArg + logDir));
  if (checksum === "shasum") {
    put("shasum", sh(`printf '%s\\n' "shasum $*" >> "$FAKE_LOG"\n[ "$1" = -a ] && [ "$2" = 256 ] || exit 2\nshift 2\nexec ${realSum} "$@"`));
  }
  put("dirname", wrapper("dirname", which("dirname")));
  put("uname", sh(`printf '%s\\n' "uname $*" >> "$FAKE_LOG"\ncase $1 in -s) echo "$FAKE_S";; -m) echo "$FAKE_M";; -r) echo "$FAKE_R";; *) exit 2;; esac`));
  put("open", sh(`printf '%s\\n' "open $*" >> "$FAKE_LOG"`));
  put("osascript", sh(`printf '%s\\n' "osascript $*" >> "$FAKE_LOG"\nrm -f "$FAKE_STATE/running"`));
  put("pkill", sh(`printf '%s\\n' "pkill $*" >> "$FAKE_LOG"\nrm -f "$FAKE_STATE/running"`));
  put("pgrep", sh(`printf '%s\\n' "pgrep $*" >> "$FAKE_LOG"\n[ -e "$FAKE_STATE/running" ]`));
  return dir;
}

/** The fake release of `version`: a Mac archive, an AppImage stand-in and SHA256SUMS. */
function makeRelease(dir, { version = "0.7.0", sums } = {}) {
  rmSync(dir, { recursive: true, force: true });
  const app = join(dir, "build/Jarvis.app/Contents/MacOS");
  mkdirSync(app, { recursive: true });
  writeFileSync(join(app, "Jarvis"), `jarvis ${version}\n`);
  const mac = `Jarvis_${version}_aarch64.app.tar.gz`;
  const linux = `Jarvis_${version}_amd64.AppImage`;
  assert.equal(spawnSync("tar", ["-czf", join(dir, mac), "-C", join(dir, "build"), "Jarvis.app"]).status, 0);
  // The stand-in logs its start, and unpacks an icon like an AppImage's `--appimage-extract`.
  const appimage = sh(
    `# jarvis ${version}\nif [ "\${1:-}" = --appimage-extract ]; then mkdir -p squashfs-root && printf 'png' > squashfs-root/jarvis.png; exit 0; fi\nprintf 'jarvis-started extract=%s %s\\n' "\${APPIMAGE_EXTRACT_AND_RUN:-}" "$*" >> "$FAKE_LOG"`,
  );
  writeFileSync(join(dir, linux), appimage);
  const sha = (name) => createHash("sha256").update(readFileSync(join(dir, name))).digest("hex");
  const lines = sums === undefined ? [`${sha(mac)}  ${mac}`, `${sha(linux)}  ${linux}`] : sums;
  if (lines !== null) writeFileSync(join(dir, "SHA256SUMS"), lines.map((line) => `${line}\n`).join(""));
  return { mac, linux, sha };
}

/** Every path under `dir`, with each file's content, to tell whether anything changed. */
function snapshot(dir) {
  const out = {};
  const walk = (path, rel) => {
    for (const entry of readdirSync(path, { withFileTypes: true })) {
      const full = join(path, entry.name);
      const key = join(rel, entry.name);
      if (entry.isDirectory()) {
        out[`${key}/`] = "";
        walk(full, key);
      } else out[key] = readFileSync(full, "utf8");
    }
  };
  if (existsSync(dir)) walk(dir, "");
  return out;
}

let server;
let port;
let releaseDir;
/** Names whose body the server cuts half way (the network drops mid-download). */
const cut = new Set();

before(async () => {
  releaseDir = mkdtempSync(join(tmpdir(), "jarvis-release-"));
  server = createServer((request, response) => {
    const name = decodeURIComponent(new URL(request.url, "http://x").pathname).split("/").pop();
    const file = join(releaseDir, name);
    if (!name || !existsSync(file) || statSync(file).isDirectory()) {
      response.writeHead(404).end();
      return;
    }
    const body = readFileSync(file);
    response.writeHead(200, { "content-length": body.length });
    if (cut.has(name)) {
      response.write(body.subarray(0, body.length >> 1));
      setTimeout(() => response.socket.destroy(), 20);
    } else response.end(body);
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  port = server.address().port;
});

after(() => {
  server.close();
  rmSync(releaseDir, { recursive: true, force: true });
});

const MACHINES = {
  mac: { FAKE_S: "Darwin", FAKE_M: "arm64", FAKE_R: "23.6.0" },
  intelMac: { FAKE_S: "Darwin", FAKE_M: "x86_64", FAKE_R: "23.6.0" },
  linux: { FAKE_S: "Linux", FAKE_M: "x86_64", FAKE_R: "6.8.0-45-generic" },
  wsl: { FAKE_S: "Linux", FAKE_M: "x86_64", FAKE_R: "6.6.87.2-microsoft-standard-WSL2" },
  armLinux: { FAKE_S: "Linux", FAKE_M: "aarch64", FAKE_R: "6.8.0-45-generic" },
};

/** A fresh HOME, TMPDIR and PATH. */
function world({ checksum = "sha256sum" } = {}) {
  const top = mkdtempSync(join(tmpdir(), "jarvis-install-"));
  const w = { top, home: join(top, "home"), tmp: join(top, "tmp"), state: join(top, "state"), log: join(top, "log") };
  for (const dir of [w.home, w.tmp, w.state]) mkdirSync(dir);
  writeFileSync(w.log, "");
  w.bin = makeBin(join(top, "bin"), { checksum });
  w.calls = () => readFileSync(w.log, "utf8").split("\n").filter(Boolean);
  w.done = () => rmSync(top, { recursive: true, force: true });
  return w;
}

/** Runs `script` as `curl … | sh` does: on stdin of `/bin/sh`. */
function run(w, { machine = "linux", env = {}, script = SCRIPT } = {}) {
  return new Promise((resolve) => {
    const child = spawn("/bin/sh", ["-s"], {
      cwd: w.home,
      env: {
        HOME: w.home,
        TMPDIR: w.tmp,
        PATH: w.bin,
        LANG: "C.UTF-8",
        FAKE_LOG: w.log,
        FAKE_STATE: w.state,
        JARVIS_INSTALL_BASE: `http://127.0.0.1:${port}/download`,
        ...MACHINES[machine],
        ...env,
      },
    });
    let stdout = "";
    let stderr = "";
    child.stdout.on("data", (chunk) => (stdout += chunk));
    child.stderr.on("data", (chunk) => (stderr += chunk));
    child.on("close", (status) => resolve({ status, stdout, stderr }));
    child.stdin.end(script);
  });
}

/** Waits up to two seconds for the backgrounded start to log. */
async function started(w) {
  for (let i = 0; i < 40; i++) {
    const line = w.calls().find((call) => call.startsWith("jarvis-started"));
    if (line) return line;
    await new Promise((resolve) => setTimeout(resolve, 50));
  }
  return undefined;
}

/** The script with its slug filled in, as the release and the install page publish it. */
const published = (text = SCRIPT) => text.replaceAll(PLACEHOLDER, SLUG);

/** The code lines of the script: no comment lines and no trailing comments. */
const codeLines = SCRIPT.split("\n")
  .map((line, index) => ({ n: index + 1, text: line.replace(/(^|\s)#.*$/, "").trimEnd() }))
  .filter((line) => line.text.trim() !== "");

/** Asserts that the run stopped, said why, and left HOME and TMPDIR as they were. */
function assertNothingChanged(w, homeBefore, result, reason) {
  assert.notEqual(result.status, 0, result.stdout);
  assert.match(result.stderr, reason);
  assert.match(result.stderr, /Nothing was changed\./);
  assert.deepEqual(snapshot(w.home), homeBefore);
  assert.deepEqual(snapshot(w.tmp), {}, "the temp folder is removed");
}

// Linux only: the harness uses GNU (or uutils) `stat -c` and a POSIX `/bin/sh`, and the Windows
// job runs `npm test` too. The Mac's own run of the script is Task 20's checklist.
describe("install.sh", { skip: process.platform !== "linux" && "the harness runs on Linux only" }, () => {
  test("mac_arm64_installs_the_app_and_starts_it", async () => {
    makeRelease(releaseDir);
    const w = world({ checksum: "shasum" });
    const apps = join(w.top, "Applications");
    mkdirSync(apps);
    const script = SCRIPT.replace("system_apps=/Applications", `system_apps='${apps}'`);
    const result = await run(w, { machine: "mac", script });
    assert.equal(result.status, 0, result.stderr);
    assert.equal(readFileSync(join(apps, "Jarvis.app/Contents/MacOS/Jarvis"), "utf8"), "jarvis 0.7.0\n");
    assert.deepEqual(readdirSync(apps), ["Jarvis.app"], "no staging folder is left");
    assert.ok(w.calls().includes(`open ${apps}/Jarvis.app`));
    assert.ok(w.calls().some((call) => call.startsWith("shasum -a 256 ")));
    // Board 2.2's lines, with "Checking the download" for the signature (D8).
    const lines = result.stdout.split("\n");
    for (const line of [
      "Jarvis v0.7.0 for macOS (Apple silicon)",
      "Downloading… done",
      "Checking the download… ok",
      `Installing to ${apps}/Jarvis.app`,
      "Starting Jarvis…",
      "Done. Jarvis updates itself from now on.",
    ]) {
      assert.ok(lines.includes(line), `${line}\n---\n${result.stdout}`);
    }
    w.done();
  });

  test("an_apple_silicon_mac_in_a_rosetta_shell_installs", async () => {
    makeRelease(releaseDir);
    const w = world({ checksum: "shasum" });
    writeFileSync(join(w.bin, "sysctl"), sh('[ "$*" = "-n hw.optional.arm64" ] && echo 1'));
    chmodSync(join(w.bin, "sysctl"), 0o755);
    const result = await run(w, { machine: "intelMac" });
    assert.equal(result.status, 0, result.stderr);
    assert.ok(existsSync(join(w.home, "Applications/Jarvis.app")));
    w.done();
  });

  test("mac_without_write_to_applications_uses_home_applications", async () => {
    makeRelease(releaseDir);
    for (const kind of ["missing", "read-only"]) {
      const w = world({ checksum: "shasum" });
      const apps = join(w.top, "Applications");
      if (kind === "read-only") {
        mkdirSync(apps);
        chmodSync(apps, 0o555);
      }
      const script = SCRIPT.replace("system_apps=/Applications", `system_apps='${apps}'`);
      const result = await run(w, { machine: "mac", script });
      assert.equal(result.status, 0, result.stderr);
      assert.ok(existsSync(join(w.home, "Applications/Jarvis.app/Contents/MacOS/Jarvis")), kind);
      assert.match(result.stdout, new RegExp(`Installing to ${w.home}/Applications/Jarvis.app`));
      if (kind === "read-only") {
        assert.deepEqual(readdirSync(apps), []);
        chmodSync(apps, 0o755);
      }
      w.done();
    }
  });

  test("linux_x86_64_installs_the_appimage_and_a_launcher", async () => {
    makeRelease(releaseDir);
    const w = world();
    const result = await run(w, { env: { DISPLAY: ":99" } });
    assert.equal(result.status, 0, result.stderr);
    const app = join(w.home, ".local/bin/Jarvis.AppImage");
    assert.match(readFileSync(app, "utf8"), /# jarvis 0\.7\.0/);
    assert.equal(statSync(app).mode & 0o777, 0o755);
    const desktop = readFileSync(join(w.home, ".local/share/applications/jarvis.desktop"), "utf8");
    assert.match(desktop, /^\[Desktop Entry\]$/m);
    assert.match(desktop, /^Name=Jarvis$/m);
    assert.match(desktop, new RegExp(`^Exec=(env APPIMAGE_EXTRACT_AND_RUN=1 )?"${app}"$`, "m"));
    assert.match(desktop, new RegExp(`^Icon=${w.home}/.local/share/icons/jarvis.png$`, "m"));
    assert.equal(readFileSync(join(w.home, ".local/share/icons/jarvis.png"), "utf8"), "png");
    assert.deepEqual(readdirSync(join(w.home, ".local/bin")), ["Jarvis.AppImage"], "no staging folder is left");
    assert.match(result.stdout, /^Jarvis v0\.7\.0 for Linux \(x86_64\)$/m);
    assert.match(result.stdout, /^Checking the download… ok$/m);
    assert.match(result.stdout, new RegExp(`^Installing to ${app}$`, "m"));
    assert.match(result.stdout, /^Done\. Jarvis updates itself from now on\.$/m);
    assert.ok(await started(w), "Jarvis is started");
    w.done();
  });

  test("linux_without_a_display_says_to_start_from_the_app_menu", async () => {
    makeRelease(releaseDir);
    const w = world();
    const result = await run(w);
    assert.equal(result.status, 0, result.stderr);
    assert.match(result.stdout, /No display found\. Start Jarvis from your app menu\./);
    assert.equal(await started(w), undefined);
    w.done();
  });

  test("wsl_installs_like_linux", async () => {
    makeRelease(releaseDir);
    const w = world();
    const result = await run(w, { machine: "wsl", env: { DISPLAY: ":0", WAYLAND_DISPLAY: "wayland-0" } });
    assert.equal(result.status, 0, result.stderr);
    assert.match(result.stdout, /^Jarvis v0\.7\.0 for WSL \(x86_64\)$/m);
    assert.ok(existsSync(join(w.home, ".local/bin/Jarvis.AppImage")));
    assert.ok(existsSync(join(w.home, ".local/share/applications/jarvis.desktop")));
    assert.ok(await started(w));
    w.done();
  });

  test("intel_mac_arm_linux_say_not_supported_and_change_nothing", async () => {
    makeRelease(releaseDir);
    for (const machine of ["intelMac", "armLinux"]) {
      const w = world();
      const before = snapshot(w.home);
      const result = await run(w, { machine });
      assertNothingChanged(w, before, result, /Jarvis does not run on this machine[\s\S]*Apple silicon, or Linux or WSL on x86_64/);
      assert.ok(!w.calls().some((call) => call.startsWith("curl")), "no download");
      w.done();
    }
  });

  test("a_checksum_that_differs_changes_nothing", async () => {
    const { mac, linux } = makeRelease(releaseDir);
    writeFileSync(join(releaseDir, "SHA256SUMS"), `${"0".repeat(64)}  ${mac}\n${"0".repeat(64)}  ${linux}\n`);
    for (const machine of ["linux", "mac"]) {
      const w = world({ checksum: machine === "mac" ? "shasum" : "sha256sum" });
      const before = snapshot(w.home);
      const result = await run(w, { machine, env: { DISPLAY: ":99" } });
      assert.match(result.stdout, /Checking the download… failed/);
      assertNothingChanged(w, before, result, /does not match the release's checksum/);
      assert.equal(await started(w), undefined);
      w.done();
    }
  });

  test("no_checksum_tool_stops_and_changes_nothing", async () => {
    makeRelease(releaseDir);
    for (const machine of ["linux", "mac"]) {
      const w = world({ checksum: "none" });
      const before = snapshot(w.home);
      const result = await run(w, { machine });
      assertNothingChanged(w, before, result, /no sha256sum or shasum/);
      assert.ok(!w.calls().some((call) => call.startsWith("curl")), "no download");
      w.done();
    }
  });

  test("no_sha256sums_stops_and_changes_nothing", async () => {
    makeRelease(releaseDir, { sums: null });
    const w = world();
    const before = snapshot(w.home);
    const result = await run(w);
    assertNothingChanged(w, before, result, /checksums could not be read/);
    w.done();
  });

  test("no_line_for_the_file_stops_and_changes_nothing", async () => {
    const { sha, mac } = makeRelease(releaseDir);
    makeRelease(releaseDir, { sums: [`${sha(mac)}  ${mac}`] });
    const w = world();
    const before = snapshot(w.home);
    const result = await run(w);
    assertNothingChanged(w, before, result, /0 lines for this machine's file/);
    assert.ok(!w.calls().some((call) => call.includes(LINUX)), "the file is not downloaded");
    w.done();
  });

  test("two_lines_for_the_file_stop_and_change_nothing", async () => {
    const { sha, linux } = makeRelease(releaseDir);
    makeRelease(releaseDir, { sums: [`${sha(linux)}  ${linux}`, `${sha(linux)}  Jarvis_0.6.0_amd64.AppImage`] });
    const w = world();
    const before = snapshot(w.home);
    assertNothingChanged(w, before, await run(w), /2 lines for this machine's file/);
    w.done();
  });

  test("a_line_that_only_contains_the_file_name_does_not_match", async () => {
    const { sha, linux } = makeRelease(releaseDir);
    const hash = sha(linux);
    const near = [
      `${hash}  old/${linux}`,
      `${hash}  x${linux}`,
      `${hash}  ${linux}.sig`,
      `${hash}  ${linux} `,
      `${hash}   ${linux}`,
      `${hash.slice(1)}  ${linux}`,
      `${hash.toUpperCase()}  ${linux}`,
      `# ${hash}  ${linux}`,
      `${hash}  ${linux}\r`,
      `${hash}  Jarvis_0.7_amd64.AppImage`,
    ];
    makeRelease(releaseDir, { sums: near });
    const w = world();
    const before = snapshot(w.home);
    const result = await run(w);
    assertNothingChanged(w, before, result, /0 lines for this machine's file/);
    w.done();
  });

  test("a_binary_mode_line_matches", async () => {
    const { sha, linux } = makeRelease(releaseDir);
    makeRelease(releaseDir, { sums: [`${sha(linux)} *${linux}`] });
    const w = world();
    const result = await run(w);
    assert.equal(result.status, 0, result.stderr);
    w.done();
  });

  test("the_script_uses_https_only_and_never_k", () => {
    const curls = codeLines.filter((line) => /\bcurl\b/.test(line.text) && !/command -v curl/.test(line.text) && !/no curl/.test(line.text));
    assert.equal(curls.length, 2, curls.map((line) => line.text).join("\n"));
    for (const { n, text } of curls) {
      assert.match(text, /^\s*curl -q --proto '=(https|http,https)' --proto-redir '=https' --tlsv1\.2 -fsSL /, `line ${n}`);
      assert.doesNotMatch(text, /\s(-k|--insecure|-[A-Za-z]*k[A-Za-z]*)(\s|$)/, `line ${n}`);
    }
    assert.equal(curls.filter((line) => line.text.includes("'=http,https'")).length, 1);
    // The http branch is the one for an `http://` address only.
    const httpLine = curls.find((line) => line.text.includes("'=http,https'")).n;
    assert.match(SCRIPT.split("\n")[httpLine - 2], /^\s*http:\/\/\*\)$/);
    assert.ok(!/\bwget\b/.test(codeLines.map((line) => line.text).join("\n")));
  });

  test("a_download_url_outside_github_releases_is_refused", async () => {
    makeRelease(releaseDir);
    const script = published();
    const refused = [
      "https://example.com/releases/latest/download",
      "https://github.com/someone/else/releases/latest/download",
      `https://github.com.evil.example/${SLUG}/releases/latest/download`,
      `https://github.com/${SLUG}/releases/../../../someone/else/releases/download`,
      `https://github.com/${SLUG}/releases/latest/download?x=1`,
      `https://github.com/${SLUG}/releases/latest/download#x`,
      `https://user@github.com/${SLUG}/releases/latest/download`,
      `https://github.com/${SLUG}/archive`,
      `http://github.com/${SLUG}/releases/latest/download`,
      `ftp://github.com/${SLUG}/releases/latest/download`,
      `https://github.com/${SLUG}/releases/latest/download\nhttp://127.0.0.1:1/`,
    ];
    for (const base of refused) {
      const w = world();
      const before = snapshot(w.home);
      const result = await run(w, { script, env: { JARVIS_INSTALL_BASE: "", JARVIS_RELEASES: base } });
      assertNothingChanged(w, before, result, /is not a Jarvis release on GitHub/);
      assert.ok(!w.calls().some((call) => call.startsWith("curl")), base);
      w.done();
    }
    // The release folder of this script's own repository is accepted (curl fails: no network).
    const w = world();
    writeFileSync(join(w.bin, "curl"), sh(`printf '%s\\n' "curl $*" >> "$FAKE_LOG"\nexit 7`));
    const result = await run(w, { script, env: { JARVIS_INSTALL_BASE: "", JARVIS_RELEASES: `https://github.com/${SLUG}/releases/latest/download` } });
    assert.notEqual(result.status, 0);
    const curl = w.calls().find((call) => call.startsWith("curl"));
    assert.equal(curl, `curl -q --proto =https --proto-redir =https --tlsv1.2 -fsSL -o ${w.tmp}/${curl.split(`${w.tmp}/`)[1].split("/")[0]}/SHA256SUMS https://github.com/${SLUG}/releases/latest/download/SHA256SUMS`);
    w.done();
    // Without the slug filled in, no GitHub address is accepted, the default included.
    const raw = world();
    const before = snapshot(raw.home);
    const unfilled = await run(raw, { env: { JARVIS_INSTALL_BASE: "" } });
    assertNothingChanged(raw, before, unfilled, /is not a Jarvis release on GitHub/);
    assert.ok(!raw.calls().some((call) => call.startsWith("curl")));
    raw.done();
  });

  test("plain_http_is_refused_except_on_localhost", async () => {
    makeRelease(releaseDir);
    for (const base of [`http://127.0.0.1:${port}/download`, `http://localhost:${port}/download`]) {
      const w = world();
      const result = await run(w, { env: { JARVIS_INSTALL_BASE: base } });
      assert.equal(result.status, 0, `${base}\n${result.stderr}`);
      for (const call of w.calls().filter((line) => line.startsWith("curl"))) assert.match(call, /^curl -q --proto =http,https --proto-redir =https --tlsv1\.2 -fsSL /);
      w.done();
    }
    for (const base of ["http://127.0.0.2:8080/download", "http://localhost.example/download", `http://127.0.0.1:${port}@example.com/download`, "http://example.com/download", "http://[::1]:8080/download", "https://127.0.0.1/download"]) {
      const w = world();
      const before = snapshot(w.home);
      const result = await run(w, { env: { JARVIS_INSTALL_BASE: base } });
      assertNothingChanged(w, before, result, /is not a Jarvis release on GitHub/);
      assert.ok(!w.calls().some((call) => call.startsWith("curl")), base);
      w.done();
    }
  });

  test("an_override_prints_the_address_it_installs_from", async () => {
    makeRelease(releaseDir);
    const base = `http://127.0.0.1:${port}/download`;
    for (const name of ["JARVIS_INSTALL_BASE", "JARVIS_RELEASES"]) {
      const w = world();
      const result = await run(w, { env: { JARVIS_INSTALL_BASE: "", [name]: `${base}/` } });
      assert.equal(result.status, 0, result.stderr);
      assert.equal(result.stdout.split("\n")[0], `Installing from ${base}`, name);
      w.done();
    }
    // No override: no such line (the published script, curl with no network).
    const w = world();
    writeFileSync(join(w.bin, "curl"), sh(`printf '%s\\n' "curl $*" >> "$FAKE_LOG"\nexit 7`));
    const result = await run(w, { script: published(), env: { JARVIS_INSTALL_BASE: "" } });
    assert.doesNotMatch(result.stdout, /Installing from/);
    assert.ok(w.calls().some((call) => call.endsWith(`https://github.com/${SLUG}/releases/latest/download/SHA256SUMS`)));
    w.done();
  });

  test("a_cut_script_runs_nothing", async () => {
    makeRelease(releaseDir);
    const lines = SCRIPT.split("\n");
    assert.equal(lines.filter(Boolean).at(-1), 'main "$@"', "the last line calls the body");
    const w = world();
    for (let keep = 1; keep < lines.length - 1; keep++) {
      const part = lines.slice(0, keep).join("\n");
      if (part.endsWith('main "$@"')) continue;
      await run(w, { script: `${part}\n`, env: { DISPLAY: ":99" } });
      assert.deepEqual(w.calls(), [], `cut after line ${keep}`);
      assert.deepEqual(snapshot(w.home), {}, `cut after line ${keep}`);
      assert.deepEqual(snapshot(w.tmp), {}, `cut after line ${keep}`);
    }
    // The cut inside the last line too.
    await run(w, { script: SCRIPT.replace(/main "\$@"\n$/, "mai") });
    assert.deepEqual(w.calls(), []);
    w.done();
  });

  test("the_download_goes_to_a_private_temp_folder_and_moves_once", async () => {
    makeRelease(releaseDir);
    const w = world();
    const result = await run(w);
    assert.equal(result.status, 0, result.stderr);
    const calls = w.calls();
    const app = join(w.home, ".local/bin/Jarvis.AppImage");
    const downloads = calls.filter((call) => call.startsWith("curl"));
    assert.equal(downloads.length, 2);
    for (const call of downloads) assert.match(call, new RegExp(` -o ${w.tmp}/[^/ ]+/(SHA256SUMS|${LINUX.replaceAll(".", "\\.")}) `));
    assert.ok(calls.includes("mode 700 600"), calls.join("\n"));
    assert.ok(calls.includes("mktemp -d"), "a new temp folder for the download");
    const check = calls.findIndex((call) => call.startsWith("sha256sum "));
    const firstWrite = calls.findIndex((call) => /^(mkdir|mv|cp) /.test(call) && call.includes(w.home));
    assert.ok(check >= 0 && check < firstWrite, "the check comes before any write in HOME");
    const moves = calls.filter((call) => call.startsWith("mv ") && call.endsWith(` ${app}`));
    assert.equal(moves.length, 1, calls.join("\n"));
    assert.match(moves[0], new RegExp(`^mv ${w.home}/\\.local/bin/\\.jarvis-install\\.[^/]+/Jarvis\\.AppImage `));
    w.done();
  });

  test("the_script_reads_no_api_and_parses_no_json", () => {
    assert.ok(!SCRIPT.includes("api.github.com"));
    const code = codeLines.map((line) => line.text).join("\n");
    for (const word of [/json/i, /\bjq\b/, /\bpython/, /\bnode\b/, /\bperl\b/, /tag_name/, /browser_download_url/]) assert.doesNotMatch(code, word);
    assert.match(code, /\/releases\/latest\/download\}/);
  });

  test("no_network_mid_download_changes_nothing", async () => {
    makeRelease(releaseDir);
    cut.add(LINUX);
    try {
      const w = world();
      const before = snapshot(w.home);
      const result = await run(w, { env: { DISPLAY: ":99" } });
      assert.match(result.stdout, /Downloading… failed/);
      assertNothingChanged(w, before, result, /did not finish/);
      w.done();
    } finally {
      cut.delete(LINUX);
    }
  });

  test("a_second_run_upgrades_in_place_and_keeps_the_data_folder", async () => {
    for (const machine of ["linux", "mac"]) {
      const w = world({ checksum: machine === "mac" ? "shasum" : "sha256sum" });
      const data = machine === "mac" ? join(w.home, "Library/Application Support/dev.jarvis.hud") : join(w.home, ".local/share/dev.jarvis.hud");
      makeRelease(releaseDir, { version: "0.7.0" });
      assert.equal((await run(w, { machine })).status, 0);
      mkdirSync(data, { recursive: true });
      writeFileSync(join(data, "store.db"), "the user's data");
      makeRelease(releaseDir, { version: "0.7.1" });
      const result = await run(w, { machine });
      assert.equal(result.status, 0, result.stderr);
      assert.match(result.stdout, /Jarvis v0\.7\.1/);
      if (machine === "mac") {
        assert.equal(readFileSync(join(w.home, "Applications/Jarvis.app/Contents/MacOS/Jarvis"), "utf8"), "jarvis 0.7.1\n");
        assert.deepEqual(readdirSync(join(w.home, "Applications")), ["Jarvis.app"]);
      } else {
        assert.match(readFileSync(join(w.home, ".local/bin/Jarvis.AppImage"), "utf8"), /# jarvis 0\.7\.1/);
        assert.deepEqual(readdirSync(join(w.home, ".local/bin")), ["Jarvis.AppImage"]);
      }
      assert.equal(readFileSync(join(data, "store.db"), "utf8"), "the user's data");
      w.done();
    }
  });

  test("a_running_jarvis_is_quit_before_the_upgrade", async () => {
    for (const machine of ["linux", "mac"]) {
      const w = world({ checksum: machine === "mac" ? "shasum" : "sha256sum" });
      makeRelease(releaseDir);
      assert.equal((await run(w, { machine })).status, 0);
      writeFileSync(join(w.state, "running"), "");
      const from = w.calls().length;
      const result = await run(w, { machine });
      assert.equal(result.status, 0, result.stderr);
      assert.match(result.stdout, /Quitting the running Jarvis…/);
      const calls = w.calls().slice(from);
      const quit = calls.findIndex((call) => (machine === "mac" ? call === `osascript -e quit app "Jarvis"` : call === `pkill -u ${UID} -f ^${w.home.replaceAll(".", "\\.")}/\\.local/bin/Jarvis\\.AppImage( |$)`));
      const place = machine === "mac" ? `${w.home}/Applications/Jarvis.app` : `${w.home}/.local/bin/Jarvis.AppImage`;
      const move = calls.findIndex((call) => call.startsWith("mv ") && call.endsWith(` ${place}`));
      assert.ok(quit >= 0 && quit < move, calls.join("\n"));
      w.done();
    }
  });

  test("a_full_disk_during_an_upgrade_keeps_the_old_one", async () => {
    for (const machine of ["linux", "mac"]) {
      const w = world({ checksum: machine === "mac" ? "shasum" : "sha256sum" });
      makeRelease(releaseDir, { version: "0.7.0" });
      assert.equal((await run(w, { machine })).status, 0);
      // The copy (Linux) or the unpack (Mac) beside the installed app fails, as on a full disk.
      for (const tool of ["cp", "tar"]) {
        writeFileSync(join(w.bin, tool), sh(`printf '%s\\n' "${tool} $*" >> "$FAKE_LOG"\ncase "$*" in *.jarvis-install.*) echo "${tool}: No space left on device" >&2; exit 1;; esac\nexec ${which(tool)} "$@"`));
      }
      makeRelease(releaseDir, { version: "0.7.1" });
      const before = snapshot(w.home);
      const result = await run(w, { machine });
      assertNothingChanged(w, before, result, machine === "mac" ? /could not be unpacked/ : /could not be copied/);
      w.done();
    }
  });

  test("a_jarvis_that_does_not_quit_stops_the_upgrade_and_keeps_the_old_one", async () => {
    makeRelease(releaseDir, { version: "0.7.0" });
    const w = world();
    assert.equal((await run(w)).status, 0);
    writeFileSync(join(w.bin, "pkill"), sh(`printf '%s\\n' "pkill $*" >> "$FAKE_LOG"`));
    writeFileSync(join(w.bin, "sleep"), sh(":"));
    writeFileSync(join(w.state, "running"), "");
    makeRelease(releaseDir, { version: "0.7.1" });
    const before = snapshot(w.home);
    const result = await run(w);
    assert.notEqual(result.status, 0);
    assert.match(result.stderr, /Jarvis did not quit[\s\S]*The installed Jarvis was not changed\./);
    assert.doesNotMatch(result.stderr, /Nothing was changed/, "Jarvis was asked to quit: something changed");
    assert.deepEqual(snapshot(w.home), before);
    assert.deepEqual(snapshot(w.tmp), {});
    w.done();
  });

  test("only_jarvis_itself_is_quit_never_a_process_that_names_its_path", async () => {
    makeRelease(releaseDir);
    const w = world();
    assert.equal((await run(w)).status, 0);
    const app = join(w.home, ".local/bin/Jarvis.AppImage");
    // The real pgrep and pkill for this run.
    for (const tool of ["pgrep", "pkill"]) writeFileSync(join(w.bin, tool), wrapper(tool, which(tool)));
    const jarvis = spawn("sleep", ["60"], { argv0: app, stdio: "ignore" });
    const tail = spawn("tail", ["-f", app], { stdio: "ignore" });
    const shell = spawn("sh", ["-c", `sleep 60; : ${app}`], { stdio: "ignore" });
    const look = spawn("sh", ["-c", "sleep 60", "look", app], { stdio: "ignore" });
    const gone = new Promise((resolve) => jarvis.on("exit", resolve));
    await new Promise((resolve) => setTimeout(resolve, 200));
    try {
      const result = await run(w);
      assert.equal(result.status, 0, result.stderr);
      assert.match(result.stdout, /Quitting the running Jarvis…/);
      await gone;
      for (const child of [tail, shell, look]) assert.equal(child.exitCode ?? child.signalCode, null, `${child.spawnargs.join(" ")} was killed`);
    } finally {
      for (const child of [jarvis, tail, shell, look]) child.kill("SIGKILL");
    }
    w.done();
  });

  test("a_process_that_names_the_mac_app_is_not_taken_for_jarvis", async () => {
    makeRelease(releaseDir);
    const w = world({ checksum: "shasum" });
    assert.equal((await run(w, { machine: "mac" })).status, 0);
    const binary = join(w.home, "Applications/Jarvis.app/Contents/MacOS/Jarvis");
    writeFileSync(join(w.bin, "pgrep"), wrapper("pgrep", which("pgrep")));
    const tail = spawn("tail", ["-f", binary], { stdio: "ignore" });
    const engine = spawn("sleep", ["60"], { argv0: join(w.home, "Applications/Jarvis.app/Contents/MacOS/jarvis-engine"), stdio: "ignore" });
    await new Promise((resolve) => setTimeout(resolve, 200));
    try {
      writeFileSync(join(w.bin, "sleep"), sh(":"));
      const result = await run(w, { machine: "mac" });
      // The engine is Jarvis (the fake osascript quits nothing, so the wait runs out); the tail is not.
      assert.match(result.stdout, /Quitting the running Jarvis…/);
      engine.kill("SIGKILL");
      await new Promise((resolve) => setTimeout(resolve, 100));
      const again = await run(w, { machine: "mac" });
      assert.equal(again.status, 0, again.stderr);
      assert.doesNotMatch(again.stdout, /Quitting/, "a tail -f of the app is not Jarvis");
    } finally {
      tail.kill("SIGKILL");
      engine.kill("SIGKILL");
    }
    w.done();
  });

  test("root_is_refused_and_nothing_changes", async () => {
    makeRelease(releaseDir);
    for (const machine of ["linux", "mac"]) {
      const w = world();
      writeFileSync(join(w.bin, "id"), sh(`printf '%s\\n' "id $*" >> "$FAKE_LOG"\n[ "$1" = -u ] && echo 0`));
      const before = snapshot(w.home);
      const result = await run(w, { machine });
      assertNothingChanged(w, before, result, /do not run this with sudo or as root/);
      assert.ok(!w.calls().some((call) => /^(curl|uname|mkdir|mktemp) /.test(call)), w.calls().join("\n"));
      w.done();
    }
  });

  test("the_install_folders_are_755_and_the_temp_folder_stays_private", async () => {
    makeRelease(releaseDir);
    const w = world();
    assert.equal((await run(w)).status, 0);
    for (const dir of [".local", ".local/bin", ".local/share", ".local/share/applications", ".local/share/icons"]) {
      assert.equal((statSync(join(w.home, dir)).mode & 0o777).toString(8), "755", dir);
    }
    assert.ok(w.calls().includes("mode 700 600"));
    const m = world({ checksum: "shasum" });
    assert.equal((await run(m, { machine: "mac" })).status, 0);
    for (const path of ["Applications", "Applications/Jarvis.app", "Applications/Jarvis.app/Contents/MacOS"]) {
      assert.equal((statSync(join(m.home, path)).mode & 0o777).toString(8), "755", path);
    }
    assert.equal((statSync(join(m.home, "Applications/Jarvis.app/Contents/MacOS/Jarvis")).mode & 0o777).toString(8), "644");
    w.done();
    m.done();
  });

  test("a_ctrl_c_between_the_two_mac_renames_keeps_the_old_app", async () => {
    makeRelease(releaseDir, { version: "0.7.0" });
    const w = world({ checksum: "shasum" });
    assert.equal((await run(w, { machine: "mac" })).status, 0);
    const dest = join(w.home, "Applications/Jarvis.app");
    // The second rename (stage → place) is cut by an interrupt before it runs.
    writeFileSync(join(w.bin, "mv"), sh(`printf '%s\\n' "mv $*" >> "$FAKE_LOG"\ncase "$*" in *.jarvis-install.*/Jarvis.app\\ ${dest}) kill -INT $PPID; exit 1;; esac\nexec ${which("mv")} "$@"`));
    makeRelease(releaseDir, { version: "0.7.1" });
    const result = await run(w, { machine: "mac" });
    assert.notEqual(result.status, 0);
    assert.ok(w.calls().some((call) => call.endsWith(`/old.app`)), "the old app was moved aside");
    assert.equal(readFileSync(join(dest, "Contents/MacOS/Jarvis"), "utf8"), "jarvis 0.7.0\n");
    assert.deepEqual(readdirSync(join(w.home, "Applications")), ["Jarvis.app"]);
    w.done();
  });

  test("a_late_failure_after_the_quit_says_what_is_in_place", async () => {
    makeRelease(releaseDir, { version: "0.7.0" });
    const w = world();
    assert.equal((await run(w)).status, 0);
    const app = join(w.home, ".local/bin/Jarvis.AppImage");
    writeFileSync(join(w.bin, "mv"), sh(`printf '%s\\n' "mv $*" >> "$FAKE_LOG"\ncase "$*" in *\\ ${app}) exit 1;; esac\nexec ${which("mv")} "$@"`));
    writeFileSync(join(w.state, "running"), "");
    makeRelease(releaseDir, { version: "0.7.1" });
    const result = await run(w);
    assert.notEqual(result.status, 0);
    assert.match(result.stdout, /Quitting the running Jarvis…/);
    assert.match(result.stderr, /could not be moved into .* was not changed\./);
    assert.doesNotMatch(result.stderr, /Nothing was changed/);
    assert.match(readFileSync(app, "utf8"), /# jarvis 0\.7\.0/);
    w.done();
  });

  test("a_folder_in_the_place_of_the_appimage_or_the_launcher_stops", async () => {
    makeRelease(releaseDir);
    for (const place of [".local/bin/Jarvis.AppImage", ".local/share/applications/jarvis.desktop"]) {
      const w = world();
      mkdirSync(join(w.home, place), { recursive: true });
      const before = snapshot(w.home);
      const result = await run(w);
      assertNothingChanged(w, before, result, /is a folder/);
      w.done();
    }
  });

  test("the_launcher_escapes_its_paths_per_the_desktop_entry_spec", async () => {
    makeRelease(releaseDir);
    const w = world();
    const odd = join(w.top, "h%o$m`e\\x");
    mkdirSync(odd);
    const result = await run(w, { env: { HOME: odd } });
    assert.equal(result.status, 0, result.stderr);
    assert.ok(existsSync(join(odd, ".local/bin/Jarvis.AppImage")));
    const desktop = readFileSync(join(odd, ".local/share/applications/jarvis.desktop"), "utf8");
    const top = w.top;
    // In the quotes: \$ \` \\ ; then each \ doubled for the string; % as %%.
    const exec = `"${top}/h%%o\\\\$m\\\\\`e\\\\\\\\x/.local/bin/Jarvis.AppImage"`;
    assert.ok(desktop.split("\n").some((line) => line === `Exec=${exec}` || line === `Exec=env APPIMAGE_EXTRACT_AND_RUN=1 ${exec}`), desktop);
    assert.ok(desktop.split("\n").includes(`Icon=${top}/h%o$m\`e\\\\x/.local/share/icons/jarvis.png`), desktop);
    w.done();
  });

  test("the_script_never_runs_sudo", () => {
    // Commands, not words in a message: the quoted strings are left out.
    const code = codeLines.map((line) => line.text.replace(/"(?:[^"\\]|\\.)*"|'[^']*'/g, '""')).join("\n");
    assert.match(SCRIPT, /sudo or as root/, "the root refusal is there to be left out");
    assert.doesNotMatch(code, /\b(sudo|doas|pkexec)\b/);
    assert.doesNotMatch(code, /(^|[\s;|&(])su(\s|$)/m);
  });

  test("the_script_names_no_slug", () => {
    assert.equal(SCRIPT.split(PLACEHOLDER).length - 1, 1, "the placeholder is there once, to fill at publish");
    for (const match of SCRIPT.matchAll(/github\.com\/([^\s'"]*)/g)) {
      assert.match(match[1], /^(\$jarvis_slug|<slug>)\//, match[0]);
    }
  });

  test("the_script_is_posix_sh", () => {
    assert.ok(SCRIPT.startsWith("#!/bin/sh\n"));
    for (const shell of ["dash", "bash", "busybox"]) {
      const path = which(shell);
      if (!path) continue;
      const args = shell === "busybox" ? ["sh", "-n", join(ROOT, "site/install.sh")] : ["-n", join(ROOT, "site/install.sh")];
      const checked = spawnSync(path, args, { encoding: "utf8" });
      assert.equal(checked.status, 0, `${shell}: ${checked.stderr}`);
    }
    const shellcheck = which("shellcheck");
    if (shellcheck) {
      const checked = spawnSync(shellcheck, ["-s", "sh", join(ROOT, "site/install.sh")], { encoding: "utf8" });
      assert.equal(checked.status, 0, checked.stdout);
    }
  });
});
