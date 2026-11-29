// The session-end sweep's choice and the P5 stubs (`support.mjs`), checked without an app: the root `npm test` runs it.
import assert from "node:assert/strict";
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import { test } from "node:test";
import {
  appEnv,
  displayRefusal,
  e2eWorkers,
  freePort,
  startSessionBus,
  approveSignIn,
  builtInStep,
  clonesOf,
  CODE_FLOWS,
  engineLogLines,
  flowLayer,
  GH_LOGIN_URL,
  GH_STUB_TOKEN,
  ghCalls,
  ghLoginLines,
  ghStub,
  makeClone,
  NETWORK_FENCE,
  onPathOf,
  OPENER_NAMES,
  openedUrls,
  openerStub,
  originEnv,
  rowSignedIn,
  setupGitCalls,
  sweepPlan,
  takenFlowLayer,
  toolFreePath,
  withStep,
} from "./support.mjs";

const PROCESSES = [
  { pid: 1, argv: ["/tmp/x/target/debug/jarvis-shell"] },
  { pid: 2, argv: ["/home/u/.local/share/claude/versions/2.1.0/claude", "daemon", "run", "--origin", "transient"] },
  { pid: 3, argv: ["/home/u/.local/bin/claude", "--bg", "do it"] },
  { pid: 4, argv: ["node", "/opt/claude/cli.js", "bg-pty-host", "abc"] },
  { pid: 5, argv: ["node", "/opt/claude/cli.js", "bg-spare"] },
  { pid: 6, argv: ["/usr/libexec/webkit2gtk-4.1/WebKitWebProcess", "7"] },
  { pid: 7, argv: ["/tmp/x/target/debug/fake-claude", "-p"] },
];

test("a fake session kills every process that carries its data folder", () => {
  assert.deepEqual(sweepPlan(PROCESSES, undefined).kill, [1, 2, 3, 4, 5, 6, 7]);
  assert.deepEqual(sweepPlan(PROCESSES, "merge-fake"), { kill: [1, 2, 3, 4, 5, 6, 7], keep: [] });
  assert.deepEqual(sweepPlan(PROCESSES, "ssh-fake"), { kill: [1, 2, 3, 4, 5, 6, 7], keep: [] });
});

test("a real session never kills the shared claude daemon, a --bg session or their hosts", () => {
  const plan = sweepPlan(PROCESSES, "workers");
  assert.deepEqual(plan.kill, [1, 6, 7]);
  assert.deepEqual(
    plan.keep.map((kept) => kept.pid),
    [2, 3, 4, 5],
  );
  assert.ok(plan.keep.every((kept) => typeof kept.why === "string" && kept.why.length > 0));
  assert.deepEqual(sweepPlan(PROCESSES, "workers").kill, [1, 6, 7]);
  assert.deepEqual(sweepPlan(PROCESSES, "merge").kill, [1, 6, 7]);
  assert.deepEqual(sweepPlan(PROCESSES, "ssh").kill, [1, 6, 7]);
});

test("a real session keeps a claude whose argv0 is a versions path", () => {
  const versioned = [
    { pid: 8, argv: ["/home/u/.local/share/claude/versions/2.1.318", "--bg", "do it"] },
    { pid: 9, argv: ["/home/u/claude-versions/notes", "x"] },
  ];
  const plan = sweepPlan(versioned, "workers");
  assert.deepEqual(plan.keep.map((kept) => kept.pid), [8]);
  assert.deepEqual(plan.kill, [9]);
});

test("the engine's log lines read the rotated files first, oldest first, then the live one", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "jarvis-logs-"));
  const before = process.env.JARVIS_E2E_DATA_DIR;
  process.env.JARVIS_E2E_DATA_DIR = dir;
  t.after(() => {
    process.env.JARVIS_E2E_DATA_DIR = before;
    rmSync(dir, { recursive: true, force: true });
  });
  assert.deepEqual(engineLogLines(), [], "no folder, no lines");

  const logs = join(dir, "logs");
  mkdirSync(logs);
  const line = (word) => `[jarvis_engine] ${word}\n[other] ${word}\n`;
  writeFileSync(join(logs, "Jarvis.log"), line("live"));
  writeFileSync(join(logs, "Jarvis_2026-11-09_00-50-00.log"), line("second"));
  writeFileSync(join(logs, "Jarvis_2026-11-09_00-40-00.log"), line("first"));
  writeFileSync(join(logs, "Jarvis_2026-11-09_00-30-00.log.bak"), line("kept aside"));
  writeFileSync(join(logs, "Other.log"), line("another's"));

  assert.deepEqual(engineLogLines(), ["[jarvis_engine] first", "[jarvis_engine] second", "[jarvis_engine] live"]);
});

test("the planted repository's clones are found as the helper scans them: depth 1 or 2, by origin alone", (t) => {
  const root = realpathSync(mkdtempSync(join(tmpdir(), "jarvis-clones-")));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const clone = (path, url, remote = "origin") => {
    mkdirSync(join(root, path, ".git"), { recursive: true });
    writeFileSync(join(root, path, ".git", "config"), `[remote "${remote}"]\n\turl = ${url}\n`);
  };
  clone("demo", "git@github.com:acme/demo.git");
  clone("group/copy", "https://github.com/Acme/Demo");
  clone("demo-other", "git@github.com:acme/demo-other.git");
  clone("fork", "git@github.com:acme/demo.git", "upstream");
  clone(".hidden", "git@github.com:acme/demo.git");
  clone("node_modules", "git@github.com:acme/demo.git");
  clone("a/b/c", "git@github.com:acme/demo.git");
  mkdirSync(join(root, "tree"));
  writeFileSync(join(root, "tree", ".git"), "gitdir: elsewhere\n");
  symlinkSync(join(root, "demo"), join(root, "link"));

  assert.deepEqual(clonesOf([root, join(root, "no-such-root")], "acme/demo"), [join(root, "demo"), join(root, "group", "copy")]);
  assert.deepEqual(clonesOf([root], "acme/none"), []);
});

test("the app's environment holds no npm_config_prefix, under which nvm loads no node; npm's other variables stay (user-flow P1 Task 15)", () => {
  const env = { PATH: "/usr/bin", npm_config_prefix: "e2e-app", NPM_CONFIG_PREFIX: "e2e-app", npm_config_registry: "https://r.example", npm_lifecycle_event: "test", NVM_DIR: "/home/u/.nvm" };
  assert.deepEqual(appEnv(env), { PATH: "/usr/bin", npm_config_registry: "https://r.example", npm_lifecycle_event: "test", NVM_DIR: "/home/u/.nvm", GDK_BACKEND: "x11" });
});

test("the app draws on xvfb's X display only, never on the user's screen: no WAYLAND_DISPLAY, GDK_BACKEND x11 (P5-R39)", () => {
  // WSLg sets WAYLAND_DISPLAY=wayland-0: GTK draws on Wayland then, and ignores xvfb-run's DISPLAY.
  const env = { PATH: "/usr/bin", DISPLAY: ":99", WAYLAND_DISPLAY: "wayland-0", GDK_BACKEND: "wayland" };
  assert.deepEqual(appEnv(env), { PATH: "/usr/bin", DISPLAY: ":99", GDK_BACKEND: "x11" });
});

test("a run with no X display is refused before any app starts (P5-R39)", () => {
  assert.match(displayRefusal({ PATH: "/usr/bin", WAYLAND_DISPLAY: "wayland-0" }), /xvfb-run/);
  assert.equal(displayRefusal({ DISPLAY: ":99" }), null);
});

test("withStep sets a step's values in every code flow, its options whole over the flow's own, and a reset leaves the layer (user-flow P4)", () => {
  const empty = flowLayer();
  const layer = withStep(empty, "follow", { options: { otherPRs: "showOnly" } });
  assert.deepEqual(empty, { shared: null, flows: {}, labelRules: null, deleted: [] }, "the layer it was given is not changed");
  assert.deepEqual(Object.keys(layer.flows), CODE_FLOWS);
  for (const flow of CODE_FLOWS) {
    const patch = layer.flows[flow].steps.follow;
    assert.deepEqual(patch.options, { ...builtInStep(flow, "follow").options, otherPRs: "showOnly" }, flow);
    assert.deepEqual(Object.keys(patch).sort(), ["decides", "ifFails", "instructions", "model", "on", "options", "prompt", "runWhen"], `${flow}: every StepPatch field`);
    assert.equal(patch.on, null, `${flow}: a field not named is the layer below`);
  }
  const both = withStep(layer, "follow", { options: { conflict: "rebase" } });
  assert.deepEqual(both.flows.feature.steps.follow.options, { kind: "follow", conflict: "rebase", otherPRs: "showOnly" }, "a second change keeps the first");
  assert.deepEqual(withStep(both, "follow", { options: null }).flows, {}, "a reset step leaves the layer");

  const research = withStep(empty, "investigate", { instructions: "Hand it on." }, { flows: ["research"] });
  assert.deepEqual(Object.keys(research.flows), ["research"]);
  const rater = withStep(empty, "rate", { options: { access: "github" } });
  assert.deepEqual(rater.flows, {}, "step 2 is the shared step (D2)");
  assert.deepEqual(rater.shared.options, { kind: "rate", model: { class: "c2", effort: "high" }, access: "github", trusted: false });
  assert.throws(() => withStep(empty, "follow", { otherPRs: "showOnly" }), /a step has no field otherPRs/);
  assert.throws(() => withStep(empty, "investigate", { on: false }), /the built-in flow feature has no step investigate/);
});

test("takenFlowLayer reads a repository's newest taken flows doc that the engine did not refuse, else an empty layer", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "jarvis-flows-"));
  const before = process.env.JARVIS_E2E_DATA_DIR;
  process.env.JARVIS_E2E_DATA_DIR = dir;
  t.after(() => {
    process.env.JARVIS_E2E_DATA_DIR = before;
    rmSync(dir, { recursive: true, force: true });
  });
  // Each doc's layer is marked by a label rule, so the test can tell which one was read.
  const layer = (mark) => ({ ...flowLayer(), labelRules: [{ label: `v${mark}`, flow: "feature" }] });
  const doc = (repo, mark, doneAt, note = null) => ({ kind: "flows", repo, layer: layer(mark), at: "2026-11-22T09:00:00.000Z", doneAt, note });
  const inbox = {
    "1-flows-a": doc("acme/demo", 1, "2026-11-22T09:00:01.000Z"),
    "2-flows-b": doc("acme/demo", 2, "2026-11-22T09:00:03.000Z"),
    "3-flows-c": doc("acme/demo", 3, "2026-11-22T09:00:04.000Z", "invalid: feature: review is required"),
    "4-flows-d": doc("acme/demo", 4, null),
    "5-flows-e": doc("acme/api", 5, "2026-11-22T09:00:05.000Z"),
  };
  writeFileSync(join(dir, "store.json"), JSON.stringify({ inbox }));
  assert.equal(takenFlowLayer("acme/demo").labelRules[0].label, "v2");
  assert.equal(takenFlowLayer("acme/api").labelRules[0].label, "v5");
  assert.deepEqual(takenFlowLayer("acme/web"), flowLayer());
});

// User-flow P5 Task 16: the stub `gh` signs in and out as a real one would, the app's PATH holds no
// real tool, and a clone of a GitHub address reaches a local bare origin and nothing else.

/** Runs the stub `gh` at `gh` with `args`, `input` on stdin and `env` added. */
function runGh(gh, args, { input = "", env = {} } = {}) {
  return spawnSync(gh, args, { input, env: { ...process.env, ...env }, encoding: "utf8" });
}

/** A stub `gh` in a temp folder of `t`: its path, its state folder and the temp folder. */
function stubGh(t, options) {
  const dir = mkdtempSync(join(tmpdir(), "jarvis-gh-stub-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const state = join(dir, "state");
  const gh = join(dir, "gh");
  writeFileSync(gh, ghStub({ state, ...options }), { mode: 0o755 });
  return { dir, gh, state };
}

test("a signed-in stub gh answers the helper's status and token calls with its login", (t) => {
  const { gh } = stubGh(t, { login: "tester", signedIn: true });
  const status = runGh(gh, ["auth", "status", "--hostname", "github.com", "--active"]);
  assert.equal(status.status, 0);
  assert.match(status.stdout, /Logged in to github\.com account tester \(keyring\)/);
  const token = runGh(gh, ["auth", "token", "--hostname", "github.com"]);
  assert.equal(token.status, 0);
  assert.equal(token.stdout.trim(), GH_STUB_TOKEN);
  assert.match(runGh(gh, ["--version"]).stdout, /^gh version /);
});

test("a signed-out stub gh fails its status, token and credential calls", (t) => {
  const { gh } = stubGh(t, { login: "tester", signedIn: false });
  assert.equal(runGh(gh, ["auth", "status", "--hostname", "github.com", "--active"]).status, 1);
  assert.equal(runGh(gh, ["auth", "status", "--hostname", "github.com"]).status, 1);
  const token = runGh(gh, ["auth", "token", "--hostname", "github.com"]);
  assert.equal(token.status, 1);
  assert.equal(token.stdout, "");
  assert.equal(runGh(gh, ["auth", "git-credential", "get"], { input: "protocol=https\nhost=github.com\n\n" }).status, 1);
});

test("the stub's sign-in prints the code and the address, waits for its approval, and writes no .gitconfig", async (t) => {
  const { gh, state, dir } = stubGh(t, { login: "tester", signedIn: false });
  const home = join(dir, "home");
  mkdirSync(home);
  const child = spawn(gh, ["auth", "login", "--hostname", "github.com", "--web", "--git-protocol", "https", "--skip-ssh-key", "--scopes", "project"], {
    env: { ...process.env, HOME: home },
    stdio: ["ignore", "pipe", "pipe"],
  });
  let said = "";
  child.stdout.on("data", (chunk) => (said += chunk));
  child.stderr.on("data", (chunk) => (said += chunk));
  const ended = new Promise((done) => child.on("exit", (code) => done(code)));
  await waitFor(() => said.includes(GH_LOGIN_URL));
  for (const line of ghLoginLines()) {
    assert.ok(said.includes(line), `${line} in ${said}`);
  }
  assert.equal(child.exitCode, null, "it waits for the approval");
  assert.equal(runGh(gh, ["auth", "status", "--hostname", "github.com"]).status, 1, "signed out while it waits");
  approveSignIn(state);
  assert.equal(await ended, 0);
  assert.match(runGh(gh, ["auth", "status", "--hostname", "github.com"]).stdout, /account tester /);
  assert.equal(existsSync(join(home, ".gitconfig")), false);
  assert.deepEqual(ghCalls(state).filter((call) => call.startsWith("auth login")).length, 1);
});

test("the stub's sign-in ends failed when nobody approves it in time", (t) => {
  const { gh } = stubGh(t, { login: "tester", signedIn: false });
  const login = runGh(gh, ["auth", "login", "--hostname", "github.com", "--web"], { env: { GH_STUB_LOGIN_SECONDS: "1" } });
  assert.equal(login.status, 1);
  assert.match(login.stderr, /context deadline exceeded/);
  assert.equal(runGh(gh, ["auth", "status", "--hostname", "github.com"]).status, 1);
});

test("the stub's git credential helper gives the token when signed in, and setup-git always fails and is logged", (t) => {
  const { gh, state } = stubGh(t, { login: "tester", signedIn: true });
  const get = runGh(gh, ["auth", "git-credential", "get"], { input: "protocol=https\nhost=github.com\n\n" });
  assert.equal(get.status, 0);
  assert.match(get.stdout, new RegExp(`^password=${GH_STUB_TOKEN}$`, "m"));
  assert.match(get.stdout, /^username=tester$/m);
  assert.equal(runGh(gh, ["auth", "git-credential", "store"], { input: "protocol=https\nhost=github.com\n\n" }).status, 0);
  assert.equal(runGh(gh, ["auth", "git-credential", "erase"], { input: "protocol=https\nhost=github.com\n\n" }).status, 0);
  const setupGit = runGh(gh, ["auth", "setup-git"]);
  assert.notEqual(setupGit.status, 0);
  assert.deepEqual(setupGitCalls(state), ["auth setup-git"]);
});

test("the tool-free PATH copies each folder with a real claude or gh without them, and leaves out the Windows drives", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "jarvis-path-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const tools = join(dir, "tools");
  const plain = join(dir, "plain");
  for (const [folder, names] of [
    [tools, ["claude", "gh", "git", "sh"]],
    [plain, ["node"]],
  ]) {
    mkdirSync(folder);
    for (const name of names) {
      writeFileSync(join(folder, name), "#!/bin/sh\n", { mode: 0o755 });
    }
  }
  const path = toolFreePath(join(dir, "out"), [tools, "/mnt/c/WINDOWS", plain, join(dir, "gone")].join(delimiter));
  const folders = path.split(delimiter);
  assert.equal(folders.length, 2);
  assert.equal(folders[1], plain);
  assert.equal(onPathOf("claude", path), null);
  assert.equal(onPathOf("gh", path), null);
  assert.equal(realpathSync(onPathOf("git", path)), realpathSync(join(tools, "git")));
  assert.equal(onPathOf("node", path), join(plain, "node"));
});

test("a clone of a GitHub address under the origin rewrite reads the local bare origin, and fails closed without it", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "jarvis-origin-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const origins = join(dir, "origins");
  makeClone(join(dir, "seed", "demo"), "acme/demo", join(origins, "acme", "demo.git"));
  const env = { ...process.env, ...originEnv(origins), GIT_TERMINAL_PROMPT: "0" };
  execFileSync("git", ["clone", "-q", "https://github.com/acme/demo.git", join(dir, "home", "demo")], { env, stdio: "pipe" });
  assert.equal(execFileSync("git", ["rev-parse", "HEAD"], { cwd: join(dir, "home", "demo"), env }).toString().trim().slice(0, 7), "5f06c59");
  const { GIT_CONFIG_COUNT: _count, ...unrewritten } = env;
  const refused = spawnSync("git", ["clone", "-q", "https://github.com/acme/demo.git", join(dir, "home", "other")], { env: unrewritten, encoding: "utf8" });
  assert.notEqual(refused.status, 0);
  assert.match(refused.stderr, /transport 'https' not allowed/);
});

/** Resolves once `check()` is true, polling every 20 ms for at most 5 s. */
async function waitFor(check) {
  const began = Date.now();
  while (!check()) {
    if (Date.now() - began > 5_000) {
      throw new Error("waited 5 s");
    }
    await new Promise((done) => setTimeout(done, 20));
  }
}

// Task 16 fix round 1: the browser opener is a logging stub, the network is fenced, one sign-in login.

test("the opener stub logs each address it is asked to open and opens nothing", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "jarvis-opener-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const log = join(dir, "opened.log");
  const opener = join(dir, "xdg-open");
  writeFileSync(opener, openerStub(log), { mode: 0o755 });
  assert.deepEqual(openedUrls(log), []);
  assert.equal(spawnSync(opener, ["https://github.com/login/device"]).status, 0);
  assert.equal(spawnSync(opener, ["--", "https://example.com/x"]).status, 0);
  assert.equal(spawnSync(opener, ["-NoProfile", "-Command", "Start 'https://example.com/y'"]).status, 0);
  assert.deepEqual(openedUrls(log), ["https://github.com/login/device", "https://example.com/x", "https://example.com/y"]);
  assert.ok(OPENER_NAMES.includes("xdg-open") && OPENER_NAMES.includes("powershell.exe") && OPENER_NAMES.includes("wslview"));
});

test("the opener stub logs the address the open crate hands powershell.exe on WSL in OPEN_RS_TARGET, not on its argv", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "jarvis-opener-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const log = join(dir, "opened.log");
  const opener = join(dir, "powershell.exe");
  writeFileSync(opener, openerStub(log), { mode: 0o755 });
  // As the shell's opener ran it on this WSL2 PC (Task 17): a script on argv, the address in the environment.
  const script = "$ErrorActionPreference = 'Stop'\nStart-Process -FilePath $env:OPEN_RS_TARGET";
  const run = spawnSync(opener, ["-NoProfile", "-NonInteractive", "-Command", script], { env: { ...process.env, OPEN_RS_TARGET: "https://github.com/login/device" } });
  assert.equal(run.status, 0);
  assert.deepEqual(openedUrls(log), ["https://github.com/login/device"]);
});

test("under the network fence an outside address fails at the dead proxy, and 127.0.0.1 still answers", async (t) => {
  const server = createServer((_request, response) => response.end("local"));
  await new Promise((done) => server.listen(0, "127.0.0.1", done));
  t.after(() => server.close());
  const env = { ...process.env, ...NETWORK_FENCE };
  for (const name of ["HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"]) {
    assert.equal(NETWORK_FENCE[name], "http://127.0.0.1:9", name);
  }
  const outside = await run("curl", ["-fsSv", "--max-time", "3", "https://github.com/"], env);
  assert.notEqual(outside.status, 0);
  // Refused at once outside a sandbox; a sandbox that drops loopback packets times it out. Either way at the fence.
  assert.match(outside.stderr, /127\.0\.0\.1(:| port )9\b/);
  assert.doesNotMatch(outside.stderr, /HTTP\/[\d.]+ \d{3}/);
  const local = await run("curl", ["-fsS", "--max-time", "5", `http://127.0.0.1:${server.address().port}/`], env);
  assert.equal(local.status, 0, local.stderr);
  assert.equal(local.stdout, "local");
});

test("a stub gh with no login of its own signs in as GH_STUB_LOGIN: one login for every machine", (t) => {
  const dir = mkdtempSync(join(tmpdir(), "jarvis-gh-login-"));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const gh = join(dir, "gh");
  writeFileSync(gh, ghStub({ signedIn: false, state: join(dir, "state") }), { mode: 0o755 });
  approveSignIn(join(dir, "state"));
  const env = { GH_STUB_LOGIN: "tester" };
  assert.equal(runGh(gh, ["auth", "login", "--web"], { env }).status, 0);
  assert.match(runGh(gh, ["auth", "status", "--hostname", "github.com"], { env }).stdout, /account tester /);
});

/** `program args` under `env`, async (a server in this process must answer it): its status, stdout and stderr. */
function run(program, args, env) {
  return new Promise((done) => {
    const child = spawn(program, args, { env });
    let stdout = "";
    let stderr = "";
    child.stdout.on("data", (chunk) => (stdout += chunk));
    child.stderr.on("data", (chunk) => (stderr += chunk));
    child.on("exit", (status) => done({ status, stdout, stderr }));
  });
}

// The P5 acceptance run of 2026-11-28: a tool row's text is its parts' textContent glued with no space
// ("GitHub 2.106.0not signed inSign in"), so a word-boundary match never saw the signed-in row and B5 waited forever.
test("a tool row reads signed in on its glued text, and never on not signed in, a sign-in that runs or one that failed", () => {
  for (const text of ["✓foundGitHub 2.98.0signed in as @tester", "!needs youGitHub 2.106.0signed in as @tester", "Claude Code 2.1.332signed in as tester@example.com", "GitHubsigned in", "GitHub 2.106.0 signed in as @tester"]) {
    assert.equal(rowSignedIn(text), true, text);
  }
  for (const text of ["!needs youGitHub 2.106.0not signed inSign in", "GitHub 2.106.0signing in…Cancel", "GitHubsign-in failed: context deadline exceededTry again", "", null, undefined]) {
    assert.equal(rowSignedIn(text), false, String(text));
  }
});

test("the app specs run one at a time locally and two at a time in CI, unless JARVIS_E2E_WORKERS says how many", () => {
  assert.equal(e2eWorkers({}), 1);
  assert.equal(e2eWorkers({ CI: "true" }), 2);
  assert.equal(e2eWorkers({ CI: "false" }), 1);
  assert.equal(e2eWorkers({ CI: "0" }), 1);
  assert.equal(e2eWorkers({ CI: "" }), 1);
  assert.equal(e2eWorkers({ CI: "true", JARVIS_E2E_WORKERS: "1" }), 1);
  assert.equal(e2eWorkers({ JARVIS_E2E_WORKERS: "3" }), 3);
  for (const bad of ["0", "-1", "two", "1.5", ""]) {
    assert.throws(() => e2eWorkers({ JARVIS_E2E_WORKERS: bad }), /JARVIS_E2E_WORKERS/);
  }
});

test("freePort gives a port nothing listens on, a different one each call while the first is held", async () => {
  const first = await freePort();
  const held = createServer().listen(first, "127.0.0.1");
  await new Promise((done) => held.once("listening", done));
  const second = await freePort();
  held.close();
  assert.ok(first > 0 && second > 0);
  assert.notEqual(first, second);
});

test("startSessionBus starts a private D-Bus session bus, not the desktop's, which ends with its process", async (t) => {
  if (spawnSync("dbus-daemon", ["--version"]).status !== 0) {
    t.skip("no dbus-daemon on this machine");
    return;
  }
  const runtimeDir = mkdtempSync(join(tmpdir(), "jarvis-bus-test-"));
  t.after(() => rmSync(runtimeDir, { recursive: true, force: true }));
  const bus = await startSessionBus({ runtimeDir });
  try {
    assert.match(bus.address, /^unix:/);
    assert.notEqual(bus.address, process.env.DBUS_SESSION_BUS_ADDRESS);
  } finally {
    bus.child.kill();
  }
  await new Promise((done) => (bus.child.exitCode !== null ? done() : bus.child.once("exit", done)));
});
