import { existsSync, readFileSync, realpathSync } from "node:fs";
import { join } from "node:path";
import { FIRST_LAUNCH_LOGIN, firstLaunchSite } from "../scenarios.mjs";
import {
  answer,
  approveSignIn,
  clonesOf,
  connectRepo,
  continueFirstLaunch,
  engineLogLines,
  firstLaunch,
  GH_DEVICE_CODE,
  GH_LOGIN_URL,
  installerRequests,
  installsIn,
  machineTicked,
  openedUrls,
  pressToolButton,
  readStore,
  rowSignedIn,
  setupGitCalls,
  tickMachine,
  toolRowText,
  waitInPage,
  waitUntil,
} from "../support.mjs";

/**
 * User-flow P5 Task 17: the first launch on the fakes, through the HUD only (`first-launch` in `scenarios.mjs`). An
 * empty data folder on a machine with no `claude` and a signed-out stub `gh`: the Machines screen, Install from the fake
 * installer, Sign in on GitHub with its one-time code, Sign in on Claude Code with its link and pasted code, the ssh alias `acme-box` left unticked (Review Focus 1), the
 * Repositories screen with a pasted issue link tied to this machine, the clone from the bare origin, the trust at that
 * connect (D12), the setup card, no `~/.gitconfig` (P5-R12), and no setup screens after a relaunch.
 */

const REPO = "acme/demo";
/** The link the user pastes: an issue of the test repository. */
const ISSUE_LINK = "https://github.com/acme/demo/issues/41";
const SETUP_CARD = "setup-acme--demo";
/** The ssh config's alias, the machine nobody ticks. */
const UNTICKED = "acme-box";
/** Where Jarvis installs its helper in a machine's home (WSL and SSH machines): never on one nobody ticked. */
const HELPER_FILE = ".local/share/jarvis-app/bin/jarvis-engine";

const site = () => firstLaunchSite(process.env.JARVIS_E2E_SCENARIO_DIR);

/** The store, or null before the engine wrote its first one. */
function storeOrNull() {
  try {
    return readStore();
  } catch {
    return null;
  }
}

/** The first launch's local machine card's name (`data-kind='host'`: a listed machine, not a WSL candidate). */
function localMachine() {
  return browser.execute(() => document.querySelector("[data-part='first-launch'] [data-kind='host']")?.getAttribute("data-machine") ?? null);
}

/** Tool `tool`'s row state on machine `name` (`data-state`: the row's tone, `found` for a green ✓), or null. */
function toolState(name, tool) {
  return browser.execute((selector) => document.querySelector(selector)?.getAttribute("data-state") ?? null, `[data-machine='${name}'] [data-tool='${tool}']`);
}

/** The `.claude.json` of the app's `claude` config folder, where the helper writes a clone's trust (D12). */
function claudeJson() {
  return JSON.parse(readFileSync(join(process.env.JARVIS_E2E_CLAUDE_CONFIG, ".claude.json"), "utf8"));
}

describe("The first launch on the fakes: Machines, Install, Sign in, an unticked ssh machine, a repository tied and cloned, the setup card, a relaunch (user-flow P5)", () => {
  let machine;

  it("shows the Machines screen: this machine, ticked by the user, with Claude Code not installed and GitHub not signed in; the ssh alias only a choice", async () => {
    expect(await firstLaunch()).toBe("machines");
    machine = await waitUntil(localMachine, { timeout: 30_000, message: "this machine's card" });
    // Nothing is ticked by itself on an empty store: the tick is the user's act (P5-R2), and it makes the rows act.
    expect(await machineTicked(machine)).toBe(false);
    await tickMachine(machine);
    await waitUntil(async () => /not installed/.test((await toolRowText(machine, "claude")) ?? ""), { timeout: 30_000, message: "Claude Code not installed" });
    await waitUntil(async () => /not signed in/.test((await toolRowText(machine, "gh")) ?? ""), { timeout: 30_000, message: "GitHub not signed in" });
    // The alias is a line to Test and add, never a machine card, and nothing is ticked for it.
    await waitInPage((alias) => document.querySelector(`[data-part='ssh-aliases'] [data-alias='${alias}']`) !== null, [UNTICKED], { message: `${UNTICKED} in the ssh config's list` });
    expect(await machineTicked(UNTICKED)).toBeNull();
  });

  it("Install runs the fake installer: Claude Code is found, and asks for its sign-in", async () => {
    expect(await pressToolButton(machine, "claude")).toMatch(/^install$/i);
    // The installed fake `claude` starts signed out (final review C1): the row is found, with Sign in.
    await waitUntil(async () => /not signed in/.test((await toolRowText(machine, "claude")) ?? ""), { timeout: 60_000, message: "the Claude Code row found, not signed in" });
    expect(installsIn(site().home)).toEqual(["claude"]);
    expect(installerRequests()).toContain("GET /install.sh");
  });

  it("Sign in on GitHub shows the one-time code; Open GitHub opens only https://github.com/login/device; the stub finishes: signed in as @tester", async () => {
    expect(await pressToolButton(machine, "gh")).toMatch(/^sign in$/i);
    const row = `[data-machine='${machine}'] [data-tool='gh']`;
    await waitInPage((selector) => /^[A-Z0-9]{4}-[A-Z0-9]{4}$/.test(document.querySelector(`${selector} [data-part='tool-code']`)?.textContent?.trim() ?? ""), [row], {
      timeout: 30_000,
      message: "the one-time code",
    });
    expect((await $(`${row} [data-part='tool-code']`).getText()).trim()).toBe(GH_DEVICE_CODE);
    // The address is behind Open GitHub (board 3.3): its press opens it, and only it.
    const open = $(`${row} [data-action='open-sign-in']`);
    expect((await open.getText()).trim()).toMatch(/^open github$/i);
    await open.click();
    // P5-R13: a sign-in opens only the printed sign-in link.
    await waitUntil(() => openedUrls(site().opened).length > 0, { message: "the sign-in address opened" });
    approveSignIn(site().ghState);
    await waitUntil(async () => rowSignedIn(await toolRowText(machine, "gh")) && (await toolRowText(machine, "gh")).includes(`signed in as @${FIRST_LAUNCH_LOGIN}`), { timeout: 60_000, message: `signed in as @${FIRST_LAUNCH_LOGIN}` });
    expect(openedUrls(site().opened)).toEqual([GH_LOGIN_URL]);
    expect(setupGitCalls(site().ghState)).toEqual([]);
  });

  it("Sign in on Claude Code shows the sign-in page's link and the code field together; Open opens only the printed claude.ai link; the pasted code signs it in", async () => {
    // Final review C1: `claude` opens no tab itself (BROWSER=true, C1 part 3), so the row shows the link and the field.
    await waitUntil(async () => /not signed in/.test((await toolRowText(machine, "claude")) ?? ""), { timeout: 30_000, message: "Claude Code not signed in" });
    expect(await pressToolButton(machine, "claude")).toMatch(/^sign in$/i);
    const row = `[data-machine='${machine}'] [data-tool='claude']`;
    await waitInPage((selector) => document.querySelector(`${selector} [data-action='open-sign-in']`) !== null && document.querySelector(`${selector} [data-field='sign-in-code']`) !== null, [row], {
      timeout: 30_000,
      message: "the sign-in page's Open button and the code field",
    });
    const before = openedUrls(site().opened).length;
    await $(`${row} [data-action='open-sign-in']`).click();
    await waitUntil(() => openedUrls(site().opened).length > before, { message: "the Claude sign-in address opened" });
    const opened = openedUrls(site().opened).slice(before);
    expect(opened).toHaveLength(1);
    const url = new URL(opened[0]);
    expect([url.protocol, url.host, url.pathname]).toEqual(["https:", "claude.ai", "/oauth/authorize"]);
    // The page shows `<code>#<state>` (C1 part 2): the fake `claude` takes any code with its own state.
    await $(`${row} [data-field='sign-in-code']`).setValue(`fake-code#${url.searchParams.get("state")}`);
    await $(`${row} [data-action='send-code']`).click();
    await waitUntil(async () => rowSignedIn(await toolRowText(machine, "claude")) && (await toolRowText(machine, "claude")).includes("signed in as tester@example.com"), { timeout: 60_000, message: "Claude Code signed in" });
    expect(await toolState(machine, "claude")).toBe("found");
  });

  it("leaves the ssh machine unticked: no machine of that name, nothing installed in its home", async () => {
    expect(await machineTicked(UNTICKED)).toBeNull();
    expect((storeOrNull()?.hosts ?? []).map((host) => host.name)).not.toContain(UNTICKED);
    expect(installsIn(join(site().sshHomes, UNTICKED))).toEqual([]);
    expect(existsSync(join(site().sshHomes, UNTICKED, HELPER_FILE))).toBe(false);
  });

  it("Continue goes to the Repositories screen; nothing installed on the ssh machine", async () => {
    await continueFirstLaunch();
    expect(await firstLaunch()).toBe("repositories");
    expect(installsIn(join(site().sshHomes, UNTICKED))).toEqual([]);
  });

  it("a pasted issue link with no machine chip (the Tie All), which no machine holds: Continue connects it, the engine clones it on this machine and writes its trust, the setup card asks", async () => {
    // Final review I1, P5-R33: no chip is ticked; the engine clones on the first ticked machine that is up.
    await connectRepo(REPO, { machines: [], link: ISSUE_LINK });
    expect(await browser.execute((repo) => document.querySelectorAll(`[data-part='first-launch'] [data-repo='${repo}'] [data-action='tie-machine'][aria-checked='true']`).length, REPO)).toBe(0);
    // D12: the sentence beside the user's tick.
    await expect($(`[data-part='first-launch'] [data-repo='${REPO}'] [data-part='trust-line']`)).toBeDisplayed();
    // P5-R24: the screen says the engine's clone folder, ~/Repositories, not the home folder it scans.
    const folderLine = await $(`[data-part='first-launch'] [data-part='clone-folder'][data-machine='${machine}']`).getText();
    // P5-R36: inside the home folder it reads ~/Repositories.
    expect(folderLine).toContain("Jarvis clones it into ~/Repositories.");
    // This machine lacks the clone: none in its home (the clone folder is under it).
    expect(clonesOf([site().home], REPO)).toEqual([]);
    await continueFirstLaunch();
    await waitUntil(() => typeof storeOrNull()?.hud.workspace.setupPassed === "string", { message: "the first launch passed" });
    const roots = readStore().hosts.find((host) => host.name === machine).settings.cloneRoots;
    // A fresh machine's only clone folder is its home: the clone goes to ~/Repositories, never loose in it (P5-R23).
    expect(roots).toEqual([site().home]);
    const doc = Object.values(readStore().inbox).find((each) => each.kind === "repoSetup" && each.repo === REPO);
    // No chip: the doc names no Tie, so it is All (P5-R33 clones on the first ticked machine that is up).
    expect(doc).toBeDefined();
    expect(doc.rows?.machines ?? null).toBeNull();

    // Review I1: no read before the clone lands, so no failed card (and no notification) ever asks; sampled throughout.
    const early = [];
    const sample = () => {
      const { hud } = readStore();
      const entry = hud.repos?.[REPO];
      if (entry?.failed || (hud.questions?.[SETUP_CARD] && entry?.state !== "proposed")) {
        early.push(JSON.stringify({ entry, card: hud.questions?.[SETUP_CARD]?.evidence }));
      }
    };
    const [clone] = await waitUntil(
      () => {
        sample();
        return clonesOf(roots, REPO).length === 1 && clonesOf(roots, REPO);
      },
      { timeout: 60_000, message: `${REPO} cloned under ${roots[0]}` },
    );
    expect(clone).toBe(join(realpathSync(site().home), "Repositories", "demo"));
    await waitUntil(() => claudeJson().projects?.[clone]?.hasTrustDialogAccepted === true, { timeout: 30_000, message: `the trust entry of ${clone}` });

    await waitUntil(
      () => {
        sample();
        return readStore().hud.repos?.[REPO]?.state === "proposed" && readStore().hud.questions?.[SETUP_CARD];
      },
      { timeout: 60_000, message: "the setup card asked on the read of the clone" },
    );
    expect(early).toEqual([]);
    expect(readStore().hud.questions[SETUP_CARD].evidence ?? "").not.toMatch(/could not read/);
    expect(engineLogLines().filter((line) => line.includes("the setup read failed"))).toEqual([]);
    await expect($(`[data-testid='question-${SETUP_CARD}']`)).toBeDisplayed({ wait: 30_000 });
    // The trust was the user's connect (D12): the card carries no trust line.
    expect(await $(`[data-testid='question-${SETUP_CARD}'] [data-part='trust-line']`).isExisting()).toBe(false);
    // P5-R12: neither the sign-in nor the clone wrote a ~/.gitconfig, and no setup-git ran.
    expect(existsSync(join(site().home, ".gitconfig"))).toBe(false);
    expect(setupGitCalls(site().ghState)).toEqual([]);
  });

  it("Looks right confirms the repository; after a relaunch the workspace shows no setup screens", async () => {
    await answer(SETUP_CARD, "Looks right");
    await waitUntil(() => readStore().hud.repos?.[REPO]?.state === "confirmed", { timeout: 30_000, message: `${REPO} confirmed` });
    await browser.reloadSession();
    await expect($("[data-testid='settings']")).toBeDisplayed({ wait: 60_000 });
    expect(await $("[data-part='first-launch']").isExisting()).toBe(false);
    expect(await $(`[data-testid='question-${SETUP_CARD}']`).isExisting()).toBe(false);
    expect(existsSync(join(site().home, ".gitconfig"))).toBe(false);
    expect(installsIn(join(site().sshHomes, UNTICKED))).toEqual([]);
    expect(existsSync(join(site().sshHomes, UNTICKED, HELPER_FILE))).toBe(false);
  });
});
