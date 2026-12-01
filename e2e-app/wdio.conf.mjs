// The real app end to end: the debug build of the shell, its engine, and the HUD in the Tauri
// webview, driven over WebDriver through `tauri-driver` (https://v2.tauri.app/develop/tests/webdriver/).
// Linux only: WebKitWebDriver drives WebKitGTK.
//
// Build the app first: `cargo tauri build --debug --no-bundle` in `shell/`.
//
// Each spec file gets its own `tauri-driver`, so its own app with its own environment. Up to
// `JARVIS_E2E_WORKERS` spec files run at once (`e2eWorkers`: 2 in CI, 1 locally), so nothing of a
// session is fixed or shared: its tauri-driver and WebKitWebDriver take free ports as the driver
// starts (`startTauriDriver`, which tries new ones when the other worker took one first), its fake
// servers listen on free ports, and its app gets
// - a private D-Bus session bus (`startSessionBus`): the single-instance plugin finds a running app
//   by its name on the session bus and would hand a second app to the first (or to the user's own
//   Jarvis); `XDG_RUNTIME_DIR` and `XDG_CACHE_HOME` under the temporary folder too. The one shared
//   thing is xvfb-run's X display, which nothing of the app's reads state from but the
//   accessibility bus, kept off it (`startSessionBus`);
// - `XDG_DATA_HOME` and `XDG_CONFIG_HOME` under a fresh temporary folder. Tauri's app data and
//   config folders follow them on Linux, so the store, `settings.json` and the logs start empty,
//   with no seam in the shell; its `user-dirs.dirs` names a download folder under it (the specs
//   read it from `JARVIS_E2E_DOWNLOAD_DIR`), so a download never reaches the user's own;
// - `JARVIS_ENGINE_ARGS`, which a debug shell passes to the engine (`scenarios.mjs`);
// - no `npm_config_prefix`, which `npm test` sets (`appEnv`): under it nvm loads no `node` in
//   the user's interactive shell, whose `PATH` the helper runs a repository's checks on;
// - its own fake GitHub (`target/debug/fake-github`, serving `fixtures/github/` or a scenario's
//   `githubFolder`, `scenarios.mjs`) and, under the
//   temporary folder, a stub `gh` and the clones a scenario's store points the local host at;
// - the fake `claude` (`target/debug/fake-claude`), as a scenario's `claudePath`, answering each
//   rating from `fixtures/claude/` and playing its Workers from `fixtures/claude/workers/` or a
//   scenario's `workerFixtures`, or both from a scenario's `claudeFolder` (`FAKE_CLAUDE_FIXTURES`
//   in the app's env, which the engine's
//   helper and its calls inherit), each call logged to `<temporary folder>/claude.log`
//   (`FAKE_CLAUDE_LOG`; the specs read its path from `JARVIS_E2E_CLAUDE_LOG`);
// - its own `claude` config folder (`CLAUDE_CONFIG_DIR`, `<temporary folder>/claude-config`,
//   whose `.claude.json` trusts the session's clones but a scenario's `untrusted`, and where the
//   fake keeps its Workers' rows and pids; the specs read it from `JARVIS_E2E_CLAUDE_CONFIG`).
//   Build both with `cargo build -p testkit --bins --locked`;
// - the stub `ssh` (`target/debug/stub-ssh`, built with them), which a scenario puts on the app's
//   PATH as `ssh` (`scenarios.mjs`'s `ssh-host`);
// - for a scenario marked `installer` (`first-launch`), the fake installer (`target/debug/fake-installer`,
//   `testkit::installer`): the official installers' downloads on `127.0.0.1`, its site in
//   `<temporary folder>/installer` (`JARVIS_E2E_INSTALLER_ROOT`, its `requests.log`), its base in the
//   scenario's `ctx.installerUrl`;
// - for every session but one on the real tools (`realTools: true`, logged), `sessionEnv` (`scenarios.mjs`): every proxy variable at a
//   dead port with `NO_PROXY` for 127.0.0.1 (no real service is reached), `BROWSER` and each browser opener name a stub
//   that logs (`openedUrls`), and a PATH whose `claude` and `gh` are the fakes; the session refuses to start when a
//   real `claude`, `gh` or opener still resolves.
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { downOnce as sshHostDown } from "../ci/ssh-host/run.mjs";
import { ACCEPTANCE, claudeFixtures, definedEnv, excludedSpecs, githubFixtures, SCENARIOS, sessionEnv, tearsDownSshHost, trustedRepos, withShortPoll } from "./scenarios.mjs";
import { appEnv, argvOf, displayRefusal, buildSite, e2eWorkers, startSessionBus, startTauriDriver, ghStub, killFakeWorkers, processesWithEnv, startFakeGithub, startFakeInstaller, startReviewerProxy, sweepPlan, waitUntil } from "./support.mjs";

const REPO = fileURLToPath(new URL("..", import.meta.url));
const APP = process.env.JARVIS_APP ?? resolve(REPO, "target/debug/jarvis-shell");
const FAKE_GITHUB = process.env.JARVIS_FAKE_GITHUB ?? resolve(REPO, "target/debug/fake-github");
const FAKE_CLAUDE = process.env.JARVIS_FAKE_CLAUDE ?? resolve(REPO, "target/debug/fake-claude");
const STUB_SSH = process.env.JARVIS_STUB_SSH ?? resolve(REPO, "target/debug/stub-ssh");
const FAKE_INSTALLER = process.env.JARVIS_FAKE_INSTALLER ?? resolve(REPO, "target/debug/fake-installer");
/** The engine the app runs, beside it: the build an `ssh` host's helper is installed from (`scenarios.mjs`'s `ssh-host`). */
const ENGINE = join(dirname(APP), "jarvis-engine");
/** The repositories of the recorded acme board (`fixtures/github/project-acme-7-*`). */
const CLONED = ["acme/demo", "acme/api"];
const TAURI_DRIVER = process.env.TAURI_DRIVER ?? join(homedir(), ".cargo", "bin", "tauri-driver");
/** `WebKitWebDriver` when it is not on PATH (a local run from an unpacked package). */
const NATIVE_DRIVER = process.env.JARVIS_NATIVE_DRIVER;
/** The debug shell's identifier (`shell/src/identity.rs`, issue #15): its data folder is `$XDG_DATA_HOME/<it>`. */
const IDENTIFIER = "dev.jarvis.hud.debug";

let driver;
let bus;
let fake;
let proxy;
let installer;
let root;
let claudeConfig;

/** The scenario name of the spec file `spec`: its name without `.e2e.mjs`. */
function scenarioName(spec) {
  return basename(fileURLToPath(spec)).replace(/\.e2e\.mjs$/, "");
}

/** The spec's scenario: `{ engineArgs, store, env }`, or a function of the session's `ctx` (`scenarios.mjs`). */
function scenarioOf(spec) {
  const name = scenarioName(spec);
  const scenario = SCENARIOS[name];
  if (!scenario) {
    throw new Error(`no scenario for spec ${name}; add it to scenarios.mjs`);
  }
  return scenario;
}

// P5-R39: the app draws only on xvfb's X display, never on the user's screen. Checked as the
// config loads: wdio logs an `onPrepare` error and goes on.
const NO_DISPLAY = displayRefusal(process.env);
if (NO_DISPLAY !== null) {
  throw new Error(NO_DISPLAY);
}

export const config = {
  runner: "local",
  hostname: "127.0.0.1",
  // Each session's own tauri-driver port, set in beforeSession before wdio connects.
  port: 4444,
  specs: ["./specs/*.e2e.mjs"],
  // On demand only (`JARVIS_ACCEPTANCE`, `scenarios.mjs`): the suite and CI never start them;
  // each acceptance spec runs only under its own `JARVIS_ACCEPTANCE` word (`excludedSpecs`).
  exclude: excludedSpecs(ACCEPTANCE),
  // A spec file per worker process; each worker's app has its own ports, folders and session bus.
  maxInstances: e2eWorkers(process.env),
  capabilities: [{ "tauri:options": { application: APP } }],
  logLevel: "warn",
  bail: 0,
  waitforTimeout: 20_000,
  connectionRetryTimeout: 60_000,
  connectionRetryCount: 1,
  framework: "mocha",
  reporters: ["spec"],
  // Four engine kills wait 1 + 5 + 15 s between them.
  mochaOpts: { ui: "bdd", timeout: 120_000 },

  onPrepare() {
    // The ssh try's container holds a copy of the user's logins (R21): it goes at the run's end,
    // however the run ends. wdio's own SIGINT and SIGTERM handler ends the launcher with an exit,
    // which runs this too; onComplete runs it first on a normal end.
    if (tearsDownSshHost(ACCEPTANCE)) {
      process.once("exit", sshHostDown);
    }
    if (spawnSync("dbus-daemon", ["--version"]).status !== 0) {
      throw new Error("no dbus-daemon: each app gets a private D-Bus session bus (install the `dbus` package)");
    }
    if (!existsSync(APP)) {
      throw new Error(`no app at ${APP}: run \`cargo tauri build --debug --no-bundle\` in shell/`);
    }
    for (const [what, path] of [
      ["fake GitHub", FAKE_GITHUB],
      ["fake claude", FAKE_CLAUDE],
      ["stub ssh", STUB_SSH],
      ["fake installer", FAKE_INSTALLER],
      // The plan, review and permission scenario's command reviewer, beside the fake `claude` (`scenarios.mjs`).
      ["fake reviewer", join(dirname(FAKE_CLAUDE), "fake-reviewer")],
    ]) {
      if (!existsSync(path)) {
        throw new Error(`no ${what} at ${path}: run \`cargo build -p testkit --bins --locked\``);
      }
    }
  },

  onComplete() {
    if (tearsDownSshHost(ACCEPTANCE)) {
      sshHostDown();
    }
  },

  async beforeSession(config, _capabilities, specs) {
    const chosen = scenarioOf(specs[0]);
    root = mkdtempSync(join(tmpdir(), "jarvis-e2e-"));
    const runtime = join(root, "runtime");
    mkdirSync(runtime, { mode: 0o700 });
    // It kills its bus on the worker's exit itself, from the moment it starts it.
    bus = await startSessionBus({ runtimeDir: runtime });
    // Started before the app's environment exists: it carries no XDG_DATA_HOME of the spec's.
    fake = await startFakeGithub(FAKE_GITHUB, githubFixtures(chosen));
    // It serves until killed: it must not outlive a worker that ends without afterSession.
    process.once("exit", () => fake?.child.kill());
    // A scenario that names one stands the reviewer proxy between the app and its GitHub, as the fake.
    if (chosen.proxyUpstream) {
      proxy = await startReviewerProxy(chosen.proxyUpstream(fake.url));
      process.once("exit", () => proxy?.child.kill());
      process.env.JARVIS_E2E_PROXY_URL = proxy.url;
    }
    // A scenario that installs tools: the official installers' downloads, the archive's `gh` a stub that keeps its state
    // in the installing machine's own home (`ghStub` with no state), signed out.
    if (chosen.installer) {
      const gh = join(root, "installer-gh");
      writeFileSync(gh, ghStub({ signedIn: false }), { mode: 0o755 });
      const installerRoot = join(root, "installer");
      installer = await startFakeInstaller(FAKE_INSTALLER, { root: installerRoot, claude: FAKE_CLAUDE, gh });
      process.once("exit", () => installer?.child.kill());
      process.env.JARVIS_E2E_INSTALLER_ROOT = installerRoot;
    }
    const site = buildSite(join(root, "site"), CLONED);
    // The app's `claude` config folder, made before the scenario: a scenario may seed the fake's
    // state there (the old-store scenario's Worker, started as an older engine started it).
    claudeConfig = join(root, "claude-config");
    mkdirSync(claudeConfig, { recursive: true });
    process.env.JARVIS_E2E_CLAUDE_LOG = join(root, "claude.log");
    // `dir` is the scenario's own folder for the machine it builds (the ssh-host scenario's), which
    // the spec reads from JARVIS_E2E_SCENARIO_DIR; `repoRoots` the clone root of each repository.
    const ctx = {
      githubUrl: fake.url,
      proxyUrl: proxy?.url,
      claudePath: FAKE_CLAUDE,
      ghPath: site.ghPath,
      cloneRoots: Object.values(site.cloneRoots),
      repoRoots: site.cloneRoots,
      dir: join(root, "scenario"),
      stubSsh: STUB_SSH,
      engine: ENGINE,
      claudeConfig,
      claudeLog: process.env.JARVIS_E2E_CLAUDE_LOG,
      installerUrl: installer?.url,
    };
    process.env.JARVIS_E2E_SCENARIO_DIR = ctx.dir;
    const scenario = typeof chosen === "function" ? chosen(ctx) : chosen;
    // A download folder of the session's own, named as a desktop's `xdg-user-dirs` names one
    // (`$XDG_CONFIG_HOME/user-dirs.dirs`): the shell saves the HUD's downloads (an image's Save, an
    // attachment) there, never in the user's real folder. With no such file the shell falls back
    // to `~/Downloads` (checked once by hand with a scratch HOME, plan Ruling SP-23).
    const downloads = join(root, "downloads");
    mkdirSync(downloads);
    mkdirSync(join(root, "config"));
    writeFileSync(join(root, "config", "user-dirs.dirs"), `XDG_DOWNLOAD_DIR="${downloads}"\n`);
    process.env.JARVIS_E2E_DOWNLOAD_DIR = downloads;
    const dataDir = join(root, "data", IDENTIFIER);
    mkdirSync(dataDir, { recursive: true });
    if (scenario.store !== undefined) {
      writeFileSync(join(dataDir, "store.json"), scenario.store);
    }
    // The specs run in this worker process and read it from here.
    process.env.JARVIS_E2E_DATA_DIR = dataDir;
    process.env.JARVIS_E2E_GITHUB_URL = fake.url;
    process.env.JARVIS_E2E_CLONE_ROOTS = JSON.stringify(site.cloneRoots);
    // The app's `claude` config folder, never the user's: the helper reads and writes the trust
    // keys in its `.claude.json` (D4), which trusts the session's clones, so a batch asks no trust
    // `confirm` unless the scenario un-trusts one (`untrusted`); the fake's Workers keep their
    // state there (Ruling 2A-P16). The key is the clone's canonical path, as the helper's scan
    // finds it. The real acceptance's scenario env puts the user's own back (`realEnv`).
    const projects = Object.fromEntries(
      trustedRepos(scenario, CLONED).map((repo) => [realpathSync(join(site.cloneRoots[repo], repo.split("/")[1])), { hasTrustDialogAccepted: true }]),
    );
    writeFileSync(join(claudeConfig, ".claude.json"), JSON.stringify({ projects }));
    process.env.JARVIS_E2E_CLAUDE_CONFIG = claudeConfig;
    const env = definedEnv({
      ...appEnv(process.env),
      XDG_DATA_HOME: join(root, "data"),
      XDG_CONFIG_HOME: join(root, "config"),
      XDG_CACHE_HOME: join(root, "cache"),
      XDG_RUNTIME_DIR: runtime,
      DBUS_SESSION_BUS_ADDRESS: bus.address,
      // The fake GitHub's poll waits a few seconds, not a minute (every spec but `prs`, `withShortPoll`); never behind the reviewer proxy, which fronts the real GitHub.
      // and a `tailscale` that is not there (user-flow P6, Task 9): no spec runs this machine's own, which the engine's
      // search list finds by its absolute path (the debug shell adds the `--dev` the flag needs).
      JARVIS_ENGINE_ARGS: `${withShortPoll(scenarioName(specs[0]), scenario.engineArgs, fake.url, { behindProxy: Boolean(chosen.proxyUpstream) }) ?? ""} --tailscale-program ${join(root, "no-tailscale")}`.trim(),
      FAKE_CLAUDE_FIXTURES: claudeFixtures(scenario, join(root, "claude-fixtures")),
      FAKE_CLAUDE_LOG: process.env.JARVIS_E2E_CLAUDE_LOG,
      CLAUDE_CONFIG_DIR: claudeConfig,
      // The scenario's env; for a fake session also the network fence, an opener stub and a PATH with no real tool.
      ...sessionEnv(scenarioName(specs[0]), scenario, ctx),
    });
    // Last, so its ports are bound the moment they are picked (`startTauriDriver`).
    const started = await startTauriDriver(TAURI_DRIVER, { env, nativeDriver: NATIVE_DRIVER });
    driver = started.child;
    // It serves until killed, and wdio runs no afterSession for a session it could not create.
    process.once("exit", () => driver?.kill());
    // wdio connects to `config.port` after this hook (the worker's runner reads this same object).
    config.port = started.port;
  },

  async afterSession() {
    // The fake Workers are detached (their own session): killed by the pids the fake recorded,
    // before the wait below, whose `XDG_DATA_HOME` marker kill is only the backstop.
    if (claudeConfig) {
      killFakeWorkers(claudeConfig);
    }
    driver?.kill();
    // The driver, the app, its engine and WebKit's helpers all carry this spec's XDG_DATA_HOME;
    // none may outlive the session. The data folder is removed only once they are gone.
    const marker = `XDG_DATA_HOME=${join(root, "data")}`;
    let kept = [];
    await waitUntil(() => processesWithEnv(marker).length === 0, { timeout: 10_000, message: "the app's processes to end" }).catch(
      (error) => {
        // A real try's first `claude --bg` may have started the user's shared daemon with this
        // env: it and its `--bg` sessions are never killed (`sweepPlan`).
        const { kill, keep } = sweepPlan(
          processesWithEnv(marker).map((pid) => ({ pid, argv: argvOf(pid) })),
          ACCEPTANCE,
        );
        kept = keep;
        for (const { pid, why } of keep) {
          console.error(`not killing ${pid} (${why}): it may be the user's claude daemon or session`);
        }
        console.error(`${error.message}; killing ${kill.join(", ")}`);
        for (const pid of kill) {
          try {
            process.kill(pid, "SIGKILL");
          } catch {}
        }
      },
    );
    fake?.child.kill();
    proxy?.child.kill();
    installer?.child.kill();
    bus?.child.kill();
    if (kept.length > 0) {
      // The data folder is still in use by a kept `claude`: removed with the temp folder later.
      console.error(`keeping ${root}: ${kept.map(({ pid }) => pid).join(", ")} still use it`);
    } else if (!process.env.JARVIS_E2E_KEEP) {
      rmSync(root, { recursive: true, force: true });
    }
  },
};
