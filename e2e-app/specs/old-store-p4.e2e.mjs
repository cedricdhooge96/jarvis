import { OLD_STORE_P4_WORKER } from "../scenarios.mjs";
import { batchOf, bgStarts, claudeLog, closeSettings, openRepository, openSettings, readStore as store, waitInPage, waitUntil } from "../support.mjs";

/**
 * User-flow P5 Task 17, the store migration in the app (Review Focus 4): `fixtures/stores/schema-9-p4.json`, a store
 * P4's build left (this machine and a WSL distro, two connected repositories, the open batch `run`), opens at schema 11
 * with no setup screens, each machine ticked ("Agents may run here"), its repository on all machines (no `machines`
 * row: DEFAULT All), and its batch running on: the Feature Item acme-demo-17's Worker gh-17 is the same session.
 */

const REPO = "acme/demo";
const MACHINES = ["This machine", "Ubuntu"];

/** The Settings › Machines card of `name`: its tick, or null when it does not show. */
function settingsTick(name) {
  return browser.execute((machine) => {
    const tick = document.querySelector(`[data-part='settings-dialog'] [data-machine='${machine}'] [data-action='tick-machine']`);
    return tick ? tick.checked : null;
  }, name);
}

describe("An old store in the app: a schema-9 store (P4's) opens with no setup screens, its machines ticked, its repository on all machines, its batch running on", () => {
  it("opens at schema 11, set up, with batch run open and the workspace shown, no first launch", async () => {
    await waitUntil(() => store().schema === 11 && batchOf("run")?.state === "open", { timeout: 30_000, message: "the store at schema 11 with batch run open" });
    expect(typeof store().hud.workspace.setupPassed).toBe("string");
    await expect($("[data-testid='settings']")).toBeDisplayed({ wait: 30_000 });
    expect(await $("[data-part='first-launch']").isExisting()).toBe(false);
  });

  it("keeps both machines, each ticked: in the store and in Settings › Machines", async () => {
    expect(store().hosts.map((host) => [host.name, host.settings.agents])).toEqual(MACHINES.map((name) => [name, true]));
    await openSettings("hosts");
    for (const name of MACHINES) {
      await waitUntil(async () => (await settingsTick(name)) !== null, { timeout: 30_000, message: `${name}'s card in Settings` });
      expect(await settingsTick(name)).toBe(true);
    }
    await closeSettings();
  });

  it("keeps acme/demo on all machines: no machines row, and its Machines tab says All machines", async () => {
    for (const doc of Object.values(store().inbox).filter((each) => each.kind === "repoSetup")) {
      expect(Object.hasOwn(doc.rows ?? {}, "machines")).toBe(false);
    }
    await openSettings("repositories");
    await openRepository(REPO, "machines");
    await waitInPage(
      (repo) => document.querySelector(`[data-part='repositories'] [data-repo='${repo}'] [data-repo-page='machines'] [data-part='tie-line']`)?.textContent?.startsWith("All machines:") === true,
      [REPO],
      { message: `${REPO}'s Tie All machines` },
    );
    await closeSettings();
  });

  it("runs acme-demo-17 on: its Worker gh-17 is the same session, working, with no new start", async () => {
    const seen = claudeLog().filter(({ argv }) => argv[1] === "agents").length;
    await waitUntil(() => claudeLog().filter(({ argv }) => argv[1] === "agents").length > seen + 1, { timeout: 60_000, message: "two reads of the agents list" });
    const item = store().hud.items["acme-demo-17"];
    expect(item).toMatchObject({ batch: "run", step: "implement" });
    expect(item.worker.state).toBe("working");
    expect(bgStarts(OLD_STORE_P4_WORKER)).toHaveLength(1);
    expect(batchOf("run")?.state).toBe("open");
  });
});
