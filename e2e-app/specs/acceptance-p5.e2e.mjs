// The real P5 try (user-flow P5, plan Task 18 Step 4 (b)): the first launch on a throwaway machine, with the real
// official installers, the real sign-ins of the test account and the test repository's real clone, through the HUD
// only. `first-launch.e2e.mjs` covers the same screens on the fakes.
//
// The throwaway machine (`acceptanceP5`, `p5Env` in `scenarios.mjs`) is a new folder `target/acceptance/p5/run-<time>`
// (on disk: Claude Code alone is 200 MB, and /tmp is a small RAM tmpfs) that holds the app's `HOME`, `GH_CONFIG_DIR`
// and `CLAUDE_CONFIG_DIR`, all empty at the start. Its `PATH` is this machine's with every folder that holds a
// `claude` or a `gh` replaced by a copy without them, so Install must find neither; `git` stays (the clone needs it).
// Each browser opener is a stub that logs the address it was asked to open and opens nothing. The user's own
// `~/.claude.json`, `~/.claude/.credentials.json`, `~/.claude/settings.json`, `~/.config/gh/` and `~/.gitconfig` are never read: the try compares only their size
// and time before and after. No batch starts and no Item is made, so no Worker runs and nothing is written to GitHub.
//
// The checks, each recorded PASS, FAIL or NOT PROVEN with its evidence in `target/acceptance/p5.md` (gitignored), and
// each printed as one `JARVIS-P5 RESULT` line:
//   B1  the throwaway machine: the engine's own HOME, GH_CONFIG_DIR and CLAUDE_CONFIG_DIR are the root's; no claude or gh on PATH
//   B2  the Machines screen: this machine, ticked by the user; Claude Code and the GitHub CLI not installed
//   B3  Install of Claude Code by its official installer: the row found, `<home>/.local/bin/claude` there
//   B4  Install of the GitHub CLI by its official release: the row found, `<home>/.local/bin/gh` there
//   B5  Sign in to GitHub: the one-time code and the device address relayed, "signed in as @<login>"
//   B6  Sign in to Claude Code: the sign-in address relayed, the code typed into the HUD's field, signed in
//   B6b Minor 11 (final review): a code Claude refuses leaves the field to paste again (NOT PROVEN unless a code was refused)
//   B7  Continue, the test repository's link pasted on the Repositories screen, Continue
//   B8  the clone: the engine clones it into `<home>/Repositories/<name>` and writes its trust entry (D12)
//   B9  its setup card asked, answered Looks right, the repository confirmed
//   B10 nothing else ran: no Item, no batch; no `~/.gitconfig` in the throwaway home and no `auth setup-git` (P5-R12)
//   B11 the user's own files did not change; no terminal was used after the start (the try types only into the HUD)
//
// The controller relays two marked lines to the user, who finishes each sign-in in a browser with the test account:
//   JARVIS-P5 ROOT root=<the throwaway machine's folder>
//   JARVIS-P5 GITHUB-SIGN-IN code=<XXXX-XXXX> url=<https://github.com/login/device>
//   JARVIS-P5 CLAUDE-SIGN-IN url=<https://claude.ai/oauth/authorize?…> code-file=<root>/claude-code.txt
// After the Claude sign-in page shows its code, the controller writes it as the first line of `code-file`; the try
// types it into the HUD's code field, deletes the file and never logs the code. Each sign-in waits SIGN_IN_WAIT.
//
// The `p5` entry of the untracked `e2e-app/acceptance.local.json` (`p5Config`; `p5Refusal` refuses it unless the mode
// is p5 and `repo` is one `owner/name`):
//
//   "p5": { "repo": "acme/demo" }
//
// The test repository must be one the test account can read; it should hold a file the setup read takes a row from
// (a `package.json` with a lock file), or the card shows no FOUND row. Before a try: no session of the test account
// that must stay signed in elsewhere (the sign-in adds one), and enough room under target/ (about 400 MB a run).
//
// On demand only (`wdio.conf.mjs` excludes it unless JARVIS_ACCEPTANCE=p5), by the controller with the user, never an
// implementer, never CI. Rebuild the debug shell first. After the try: `claude` and `gh` sessions of the test account
// stay signed in on the throwaway folder; delete the folder (the record's Cleanup says which), and revoke the
// GitHub CLI's token of the test account at https://github.com/settings/applications if it should not stay.
//
//   DISABLE_AUTOUPDATER=1 JARVIS_ACCEPTANCE=p5 xvfb-run --auto-servernum npm --prefix e2e-app test -- --spec specs/acceptance-p5.e2e.mjs
import { existsSync, mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { claudeCodeOf, LOOKS_RIGHT, P5_MARK, p5Config, p5Marker, p5Record, p5Refusal, p5Site, setupCardId } from "../scenarios.mjs";
import {
  answer,
  argvOf,
  clonesOf,
  connectRepo,
  continueFirstLaunch,
  engineLogLines,
  firstLaunch,
  machineTicked,
  openedUrls,
  pressToolButton,
  processesWithEnv,
  readStore,
  rowSignedIn,
  tickMachine,
  toolRowText,
  waitInPage,
  waitUntil,
} from "../support.mjs";

const REPO_ROOT = fileURLToPath(new URL("../..", import.meta.url));
const REPORT = join(REPO_ROOT, "target", "acceptance", "p5.md");
/** How long the user has for each sign-in in the browser. */
const SIGN_IN_WAIT = 15 * 60_000;
/** How long each official installer may take. */
const INSTALL_WAIT = 10 * 60_000;
/** How long the clone and the setup read (one `claude -p` call) may take. */
const CLONE_WAIT = 10 * 60_000;

/** Why the try must not run, or null: read once, before anything starts. */
const REFUSAL = (() => {
  try {
    return p5Refusal(p5Config());
  } catch (error) {
    return error.message;
  }
})();
const ROOT = process.env.JARVIS_P5_ROOT;
const site = ROOT ? p5Site(ROOT) : null;

/** The user's own files: only their size and time are read, never their contents. */
// Not the `~/.claude` folder itself: the controller's own Claude Code session writes its history there during the try.
const USER_FILES = [".claude.json", ".claude/.credentials.json", ".claude/settings.json", ".config/gh", ".config/gh/hosts.yml", ".gitconfig"].map((path) => join(homedir(), path));
function userFileStamps() {
  return Object.fromEntries(
    USER_FILES.map((path) => {
      try {
        const stat = statSync(path);
        return [path, `${stat.size} ${stat.mtimeMs}`];
      } catch {
        return [path, "absent"];
      }
    }),
  );
}

const rows = [];
/** Records one check and writes the record at once, so a cut run keeps what it proved. */
function record(check, result, evidence) {
  rows.push({ check, result, evidence: String(evidence) });
  console.log(`${P5_MARK} RESULT ${result} ${check}: ${evidence}`);
  mkdirSync(join(REPO_ROOT, "target", "acceptance"), { recursive: true });
  const cleanup = site ? `\n## Cleanup\n\n- Delete the throwaway machine \`${site.root}\` (it holds the test account's claude and gh sign-ins).\n- Revoke the GitHub CLI's token of the test account at https://github.com/settings/applications if it should not stay.\n` : "";
  writeFileSync(REPORT, p5Record(rows) + cleanup);
}

/** Runs `body` as check `name`: PASS with the evidence it returns, FAIL with the error (then the test fails too). */
async function check(name, body) {
  try {
    const evidence = await body();
    record(name, "PASS", evidence);
  } catch (error) {
    record(name, "FAIL", error.message);
    throw error;
  }
}

/** This machine's card on the first launch (`data-kind='host'`), or null. */
function localMachine() {
  return browser.execute(() => document.querySelector("[data-part='first-launch'] [data-kind='host']")?.getAttribute("data-machine") ?? null);
}

/** The addresses the opener stubs were asked to open, after the first `from`. */
const openedSince = (from) => openedUrls(site.opened).slice(from);

describe("The real P5 try: the first launch on a throwaway machine, the real installers and sign-ins, the test repository cloned (user-flow P5)", () => {
  let machine;
  let stampsBefore;
  let repo;

  before(() => {
    if (REFUSAL !== null) {
      throw new Error(REFUSAL);
    }
    if (!site) {
      throw new Error("JARVIS_P5_ROOT is not set: the acceptance-p5 scenario did not run");
    }
    ({ repo } = p5Config());
    stampsBefore = userFileStamps();
    console.log(p5Marker("ROOT", { root: site.root }));
  });

  after(() => {
    if (!site) return;
    const now = userFileStamps();
    const changed = USER_FILES.filter((path) => now[path] !== stampsBefore?.[path]);
    record(
      "B11 the user's own files did not change; no terminal after the start",
      changed.length === 0 ? "PASS" : "FAIL",
      changed.length === 0 ? `size and time unchanged: ${USER_FILES.join(", ")}; the try typed only into the HUD and read the code from the controller's file` : `changed: ${changed.join(", ")}`,
    );
    rmSync(site.codeFile, { force: true });
  });

  it("B1 the throwaway machine: the engine runs with the root's HOME, GH_CONFIG_DIR and CLAUDE_CONFIG_DIR", async () => {
    await check("B1 throwaway machine", async () => {
      const pids = await waitUntil(() => processesWithEnv(`HOME=${site.home}`).filter((pid) => argvOf(pid).some((arg) => /jarvis-engine$/.test(arg))), {
        timeout: 60_000,
        message: "the engine with the throwaway HOME",
      }).then((list) => (list.length > 0 ? list : Promise.reject(new Error("no engine runs with the throwaway HOME"))));
      const env = readFileSync(`/proc/${pids[0]}/environ`, "utf8").split("\0");
      const value = (key) => env.find((entry) => entry.startsWith(`${key}=`))?.slice(key.length + 1);
      const wanted = { HOME: site.home, GH_CONFIG_DIR: site.ghConfig, CLAUDE_CONFIG_DIR: site.claudeConfig };
      for (const [key, path] of Object.entries(wanted)) {
        if (value(key) !== path) throw new Error(`the engine's ${key} is ${value(key)}, not ${path}`);
      }
      const path = value("PATH") ?? "";
      for (const tool of ["claude", "gh"]) {
        if (path.split(":").some((folder) => existsSync(join(folder, tool)))) throw new Error(`the engine's PATH reaches a ${tool}`);
      }
      return `engine ${pids[0]}: HOME, GH_CONFIG_DIR, CLAUDE_CONFIG_DIR under ${site.root}; no claude or gh on its PATH`;
    });
  });

  it("B2 the Machines screen: this machine, ticked by the user; Claude Code and the GitHub CLI not installed", async () => {
    await check("B2 Machines screen", async () => {
      const step = await firstLaunch({ timeout: 60_000 });
      if (step !== "machines") throw new Error(`the first launch shows ${step}, not machines`);
      machine = await waitUntil(localMachine, { timeout: 60_000, message: "this machine's card" });
      const tickedBefore = await machineTicked(machine);
      await tickMachine(machine);
      const claude = await waitUntil(async () => ((await toolRowText(machine, "claude")) ?? "").match(/not installed/) && (await toolRowText(machine, "claude")), { timeout: 60_000, message: "Claude Code not installed" });
      const gh = await waitUntil(async () => ((await toolRowText(machine, "gh")) ?? "").match(/not installed/) && (await toolRowText(machine, "gh")), { timeout: 60_000, message: "GitHub CLI not installed" });
      return `${machine}: ticked by itself ${tickedBefore}, then by the try; claude row "${claude.trim()}"; gh row "${gh.trim()}"`;
    });
  });

  it("B3 Install of Claude Code by its official installer", async function () {
    this.timeout(INSTALL_WAIT + 60_000);
    await check("B3 Install Claude Code", async () => {
      const words = await pressToolButton(machine, "claude");
      if (!/^install$/i.test(words)) throw new Error(`the claude row's button says ${words}, not Install`);
      const text = await waitUntil(async () => {
        const row = (await toolRowText(machine, "claude")) ?? "";
        if (/install failed/.test(row)) throw new Error(`Claude Code's install failed: ${row}`);
        return /not signed in|signed in/.test(row) && row;
      }, { timeout: INSTALL_WAIT, interval: 2_000, message: "Claude Code installed" });
      const binary = join(site.home, ".local", "bin", "claude");
      if (!existsSync(binary)) throw new Error(`no ${binary}`);
      return `row "${text.trim()}"; ${binary} there`;
    });
  });

  it("B4 Install of the GitHub CLI by its official release", async function () {
    this.timeout(INSTALL_WAIT + 60_000);
    await check("B4 Install GitHub CLI", async () => {
      const words = await pressToolButton(machine, "gh");
      if (!/^install$/i.test(words)) throw new Error(`the gh row's button says ${words}, not Install`);
      const text = await waitUntil(async () => {
        const row = (await toolRowText(machine, "gh")) ?? "";
        if (/install failed/.test(row)) throw new Error(`the GitHub CLI's install failed: ${row}`);
        return /not signed in|signed in/.test(row) && row;
      }, { timeout: INSTALL_WAIT, interval: 2_000, message: "the GitHub CLI installed" });
      const binary = join(site.home, ".local", "bin", "gh");
      if (!existsSync(binary)) throw new Error(`no ${binary}`);
      return `row "${text.trim()}"; ${binary} there`;
    });
  });

  it("B5 Sign in to GitHub: the code and the address relayed, then signed in as the test account", async function () {
    this.timeout(SIGN_IN_WAIT + 2 * 60_000);
    await check("B5 Sign in to GitHub", async () => {
      const words = await pressToolButton(machine, "gh");
      if (!/^sign in$/i.test(words)) throw new Error(`the gh row's button says ${words}, not Sign in`);
      const row = `[data-machine='${machine}'] [data-tool='gh']`;
      await waitInPage((selector) => /^[A-Z0-9]{4}-[A-Z0-9]{4}$/.test(document.querySelector(`${selector} [data-part='tool-code']`)?.textContent?.trim() ?? ""), [row], {
        timeout: 2 * 60_000,
        message: "GitHub's one-time code",
      });
      const code = (await $(`${row} [data-part='tool-code']`).getText()).trim();
      const from = openedUrls(site.opened).length;
      await $(`${row} [data-action='open-sign-in']`).click();
      const [url] = await waitUntil(() => openedSince(from).length > 0 && openedSince(from), { timeout: 30_000, message: "the GitHub sign-in address" });
      // The one-time code is no secret by itself: it only works in the browser of the account that types it.
      console.log(p5Marker("GITHUB-SIGN-IN", { code, url }));
      const text = await waitUntil(async () => rowSignedIn(await toolRowText(machine, "gh")) && (await toolRowText(machine, "gh")), {
        timeout: SIGN_IN_WAIT,
        interval: 2_000,
        message: "GitHub signed in",
      });
      if (url !== "https://github.com/login/device") throw new Error(`the address opened is ${url}`);
      if (!existsSync(join(site.ghConfig, "hosts.yml"))) throw new Error(`no hosts.yml in ${site.ghConfig}`);
      return `code ${code} at ${url} relayed; row "${text.trim()}"; the login in ${site.ghConfig}`;
    });
  });

  it("B6 Sign in to Claude Code: the address relayed, the code typed into the HUD, signed in", async function () {
    this.timeout(2 * SIGN_IN_WAIT + 2 * 60_000);
    let refused = null;
    await check("B6 Sign in to Claude Code", async () => {
      const words = await pressToolButton(machine, "claude");
      if (!/^sign in$/i.test(words)) throw new Error(`the claude row's button says ${words}, not Sign in`);
      const row = `[data-machine='${machine}'] [data-tool='claude']`;
      await waitInPage((selector) => document.querySelector(`${selector} [data-action='open-sign-in']`) !== null && document.querySelector(`${selector} [data-field='sign-in-code']`) !== null, [row], {
        timeout: 2 * 60_000,
        message: "the sign-in page's Open button and the code field",
      });
      const from = openedUrls(site.opened).length;
      await $(`${row} [data-action='open-sign-in']`).click();
      const [url] = await waitUntil(() => openedSince(from).length > 0 && openedSince(from), { timeout: 30_000, message: "the Claude sign-in address" });
      const parsed = new URL(url);
      if (parsed.protocol !== "https:" || parsed.host !== "claude.ai" || parsed.pathname !== "/oauth/authorize") throw new Error(`the address opened is ${parsed.origin}${parsed.pathname}`);
      rmSync(site.codeFile, { force: true });
      console.log(p5Marker("CLAUDE-SIGN-IN", { url, "code-file": site.codeFile }));
      const code = await waitUntil(() => existsSync(site.codeFile) && claudeCodeOf(readFileSync(site.codeFile, "utf8")), { timeout: SIGN_IN_WAIT, interval: 1_000, message: `the code in ${site.codeFile}` });
      rmSync(site.codeFile, { force: true });
      await $(`${row} [data-field='sign-in-code']`).setValue(code);
      await $(`${row} [data-action='send-code']`).click();
      const text = await waitUntil(
        async () => {
          const now = (await toolRowText(machine, "claude")) ?? "";
          if (rowSignedIn(now)) return now;
          const problem = await browser.execute((selector) => document.querySelector(`${selector} [data-part='tool-problem']`)?.textContent ?? null, row);
          if (problem !== null || /failed/.test(now)) {
            refused = { row: now, problem, fieldAgain: await browser.execute((selector) => document.querySelector(`${selector} [data-field='sign-in-code']`) !== null, row) };
            throw new Error(`Claude Code refused the code: ${problem ?? now}`);
          }
          return false;
        },
        { timeout: 5 * 60_000, interval: 2_000, message: "Claude Code signed in" },
      );
      return `the address ${parsed.origin}${parsed.pathname}?… relayed; the code typed into the HUD (not logged); row "${text.trim()}"`;
    }).finally(() => {
      record(
        "B6b Minor 11: a refused code can be pasted again",
        refused === null ? "NOT PROVEN" : refused.fieldAgain ? "PASS" : "FAIL",
        refused === null ? "no code was refused in this run" : `row "${refused.row.trim()}", problem "${refused.problem ?? ""}", code field shown again: ${refused.fieldAgain}`,
      );
    });
  });

  it("B7 Continue, the test repository's link pasted on the Repositories screen, Continue", async () => {
    await check("B7 Repositories screen", async () => {
      await continueFirstLaunch();
      const step = await firstLaunch();
      if (step !== "repositories") throw new Error(`the first launch shows ${step}, not repositories`);
      await connectRepo(repo, { machines: [], link: `https://github.com/${repo}` });
      await continueFirstLaunch();
      await waitUntil(() => typeof readStore().hud.workspace.setupPassed === "string", { timeout: 60_000, message: "the first launch passed" });
      const doc = Object.values(readStore().inbox).find((each) => each.kind === "repoSetup" && each.repo === repo);
      if (!doc) throw new Error(`no repoSetup doc for ${repo}`);
      return `the link pasted, Continue; one repoSetup doc for the repository (Tie ${doc.rows?.machines ? "set" : "All"}); setupPassed ${readStore().hud.workspace.setupPassed}`;
    });
  });

  it("B8 the engine clones the test repository into the throwaway home and writes its trust entry", async function () {
    this.timeout(CLONE_WAIT + 60_000);
    await check("B8 clone and trust", async () => {
      const roots = readStore().hosts.find((host) => host.name === machine)?.settings.cloneRoots ?? [site.home];
      const [clone] = await waitUntil(() => clonesOf(roots, repo).length === 1 && clonesOf(roots, repo), { timeout: CLONE_WAIT, interval: 2_000, message: `the clone of the test repository under ${roots.join(", ")}` });
      const expected = join(site.home, "Repositories", repo.split("/")[1]);
      if (!clone.endsWith(join("Repositories", repo.split("/")[1]))) throw new Error(`the clone is at ${clone}, not ${expected}`);
      const trust = await waitUntil(
        () => {
          try {
            return JSON.parse(readFileSync(join(site.claudeConfig, ".claude.json"), "utf8")).projects?.[clone]?.hasTrustDialogAccepted === true;
          } catch {
            return false;
          }
        },
        { timeout: 60_000, message: "the clone's trust entry" },
      );
      return `cloned at ~/Repositories/${repo.split("/")[1]} of the throwaway home; trust entry ${trust}`;
    });
  });

  it("B9 its setup card is asked, answered Looks right, and the repository is confirmed", async function () {
    this.timeout(CLONE_WAIT + 60_000);
    await check("B9 setup card Looks right", async () => {
      const card = setupCardId(repo);
      await waitUntil(() => readStore().hud.repos?.[repo]?.state === "proposed" && readStore().hud.questions?.[card], { timeout: CLONE_WAIT, interval: 2_000, message: "the setup card" });
      const shown = readStore().hud.questions[card];
      const rowsShown = (shown.setup?.rows ?? []).map((each) => `${each.name ?? "?"}:${each.source ?? "?"}`).join(", ");
      await expect($(`[data-testid='question-${card}']`)).toBeDisplayed({ wait: 30_000 });
      await answer(card, LOOKS_RIGHT);
      await waitUntil(() => readStore().hud.repos?.[repo]?.state === "confirmed", { timeout: 60_000, message: "the repository confirmed" });
      const failed = engineLogLines().filter((line) => line.includes("the setup read failed"));
      if (failed.length > 0) throw new Error(failed.join("; "));
      return `${card} asked (${rowsShown || "its rows"}), Looks right; the repository confirmed`;
    });
  });

  it("B10 nothing else ran: no Item, no batch, no ~/.gitconfig in the throwaway home, no auth setup-git", async () => {
    await check("B10 nothing else ran", async () => {
      const { hud } = readStore();
      const items = Object.keys(hud.items ?? {});
      const batches = Object.keys(hud.workspace?.batches ?? {});
      if (items.length > 0 || batches.length > 0) throw new Error(`items ${items.join(", ")}; batches ${batches.join(", ")}`);
      if (existsSync(join(site.home, ".gitconfig"))) throw new Error(`a .gitconfig in ${site.home}`);
      const setupGit = engineLogLines().filter((line) => /setup-git/.test(line));
      if (setupGit.length > 0) throw new Error(setupGit.join("; "));
      return "no Item, no batch; no .gitconfig in the throwaway home; no setup-git in the engine log";
    });
  });
});
