import {
  applyFlows,
  bgStarts,
  builtInStep,
  CODE_FLOWS,
  gateQuestions,
  closeSettings,
  fakeRecorded,
  fakeScenario,
  liveBatch,
  openRepository,
  openSettings,
  readStore as store,
  iterationOf,
  newBatch,
  takenFlowLayer,
  waitForItem,
  waitInPage,
  waitUntil,
  withStep,
  pressStart,
} from "../support.mjs";

// User-flow P1 Task 14 (boards 3.11 and P1-T-B): the section's Setup tab holds the Setup rows and its Models tab the
// Workers' lowest and highest model; `shownSettings` reads the page that shows. The check-command case sets a check
// command and sees it SET HERE after Apply: one `repoSetup` doc the engine takes (it is last, as a check command
// changes what a later Worker runs).
//
// User-flow P2 Task 13 (boards 3.11, 3.12 and 3.6): the Permissions tab is live. The last case sets Ask for every
// command and types an allowed command (a prefix), sees both SET HERE after Apply, and finds the one `repoSetup` doc
// the engine takes with `permissionMode` `ask` and the entry (`match` `prefix`, `granted` true). The rail's groups
// (Workspace, Running, Access, App) and the Review group are pinned in `ui/e2e/parity.spec.ts`.
//
// Plan 3B Task 13 (U14, U9, Ruling 3B-P4): `prs.e2e.mjs`'s board with the Repositories section of Settings. A
// change, once applied from the Apply bar, is one `repoSettings` doc the engine takes; a row left out on the start
// card stays out, whatever its PR does. acme-demo-22 is on PR #32, a person's branch, so step 12's "other PRs"
// decides how the app takes it; as `prs.e2e.mjs` pins, under the default `follow` a green #32 approved by reviewer-a
// and waiting on reviewer-b asks MISSING, unless the start card left its row out.
//
// User-flow P4 (D2, Task 18): the follow and merge rules and the rater's model left the Repositories section for the
// flows' steps (the Flows tab comes in Task 13 of the P4 plan). Show only is set and reset through the flow, as the
// Flows tab's Apply sends it: a `flows` doc whose step 12 options say `showOnly` in every code flow, then one that
// resets them; the rater's model and access go the same way, in the shared step 2. "Set here, then Use default"
// stays a HUD case, on the Models tab's lowest model.
//
// Show only's effect is not read here (the start card shows no setting): the engine's unit tests cover it (follow,
// delivery, pr_reads, clean_up, poll_and_caps). These cases prove only that the value is stored.

const REPO = "acme/demo";

/**
 * The Models tab's choices, as the section's `data-setting` names them, with their defaults' words (a class in the
 * engine's own labels, `snapshot.classes`), and the lowest model this spec sets.
 */
const DEFAULTS = {
  workerFloor: "haiku, medium",
  workerCeiling: "opus, high",
};
const FLOOR_SET = "sonnet, medium";

/** The missing-approvals `choice` (`domain::pr_merge::missing_approvals_choice`). */
const MISSING = "Merge #32 without the approval of reviewer-b?";

/** The line a gate's Yes holds a left-out row with (`domain::gate::LEFT_OUT`). */
const LEFT_OUT = "left out at the gate";

/** The check command the last case sets: a harmless one that runs anywhere git does. */
const CHECK = "git status";

/** Ask mode's baseline local git commands, each a prefix (`allow_list`, decision D11), in the list's order. */
const BASELINE_GIT = ["status", "diff", "log", "show", "add", "commit", "restore", "stash", "rev-parse"].map((verb) => `git ${verb}`);

/** The Setup row `row` of the acme/demo tab (`data-setup-row`), and its source chip's words. */
function setupRow(row) {
  return browser.execute(
    (repo, name) => {
      const group = document.querySelector(`[data-part='repositories'] [data-repo='${repo}'] [data-repo-page='setup'] [data-setup-row='${name}']`)?.closest("[role='group']");
      return { source: group?.querySelector("[data-part='source']")?.textContent ?? null, values: [...(group?.querySelectorAll("input") ?? [])].map((input) => input.value) };
    },
    REPO,
    row,
  );
}

/** The Permissions tab's rows (`data-repo-page='permissions'`): the mode's chip and checked option, each listed command with its chip. */
function permissionRows() {
  return browser.execute((repo) => {
    const page = document.querySelector(`[data-part='repositories'] [data-repo='${repo}'] [data-repo-page='permissions']`);
    const mode = page?.querySelector("[data-setup-row='permissionMode']")?.closest("[role='group']");
    return {
      mode: { value: mode?.querySelector("[aria-checked='true']")?.textContent?.replace(/^✓ /, "") ?? null, source: mode?.querySelector("[data-part='source']")?.textContent ?? null },
      entries: [...(page?.querySelectorAll("[data-entry]") ?? [])].map((entry) => [entry.querySelector("[data-part='entry-text']")?.textContent, entry.querySelector("[data-part='source']")?.textContent]),
    };
  }, REPO);
}

/** The taken `repoSetup` docs of the repository, oldest first. */
function setupDocs() {
  return Object.entries(store().inbox)
    .filter(([, doc]) => doc.kind === "repoSetup" && doc.repo === REPO && doc.doneAt)
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([, doc]) => doc);
}

/** A green check rollup on a PR's head commit, as the fake serves PR #31's. */
const GREEN = {
  state: "SUCCESS",
  contexts: { pageInfo: { hasNextPage: false }, nodes: [{ __typename: "CheckRun", name: "build", status: "COMPLETED", conclusion: "SUCCESS" }] },
};

/** A fake change past the Yes is seen at the next probe (`MIN_POLL`, a minute; the e2e app polls every 3 s), and its read lands right after. */
const PROBE_WAIT = 100_000;

/** What the section's `acme/demo` page that shows (Setup or Models) holds: per setting, its checked option's words and its source. */
function shownSettings() {
  return browser.execute((repo) => {
    const row = document.querySelector(`[data-part='repositories'] [data-repo='${repo}'] [data-repo-page]:not([hidden])`);
    return Object.fromEntries(
      [...(row?.querySelectorAll("[data-setting]") ?? [])].map((group) => [
        group.dataset.setting,
        { value: group.querySelector("[aria-checked='true']")?.textContent?.replace(/^✓ /, ""), source: row.querySelector(`[data-source-of='${group.dataset.setting}']`)?.textContent },
      ]),
    );
  }, REPO);
}

/** Presses the Apply bar's Apply: a choice and Use default are staged until then (Settings Task 5). */
async function applySettings() {
  await $("[data-part='apply-bar'] [data-action='apply-settings']").click();
  await waitInPage(() => /^\d+ changes? applied$/.test(document.querySelector("[data-part='apply-bar'] [data-part='heading']")?.textContent ?? ""), [], {
    message: "the Apply bar says applied",
  });
}

/** Presses the option `words` of `setting` in the `acme/demo` row. */
async function setOption(setting, words) {
  const options = await $$(`[data-part='repositories'] [data-repo='${REPO}'] [data-setting='${setting}'] [role='radio']`);
  for (const option of options) {
    if ((await option.getText()) === words) {
      await option.click();
      return;
    }
  }
  throw new Error(`${setting} has no option ${JSON.stringify(words)}`);
}

/** The taken `repoSettings` docs of the repository, oldest first. */
function settingsDocs() {
  return Object.entries(store().inbox)
    .filter(([, doc]) => doc.kind === "repoSettings" && doc.repo === REPO && doc.doneAt)
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([, doc]) => doc);
}

/** The open start card whose row of #22 follows PR #32 (`StartRow.follows`), as its id. */
function waitForCardFollowing32(message) {
  const gate = () => gateQuestions();
  return waitUntil(
    () => {
      const open = gate();
      return open.length === 1 && open[0][1].rows?.find((row) => row.item === "acme-demo-22")?.follows === 32 && open[0][0];
    },
    { message },
  ).catch((error) => {
    throw new Error(`${error.message}; the start cards are ${JSON.stringify(gate())}`);
  });
}

/** The taken `flows` docs of the repository, oldest first. */
function flowsDocs() {
  return Object.entries(store().inbox)
    .filter(([, doc]) => doc.kind === "flows" && doc.repo === REPO && doc.doneAt)
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([, doc]) => doc);
}

describe("a repository's settings: set here and back to the default, a row left out stays out (Plan 3B Task 13, user-flow P4)", () => {
  it("Settings shows acme/demo: the Models tab's lowest and highest model at their defaults, no follow or merge rule on the Setup tab", async () => {
    await newBatch(iterationOf("acme/7"), { agentsAtOnce: 2 });
    await openSettings("repositories");

    // A tab per repository, the batch's and the connected ones (user-flow P1 Task 6: acme/api is
    // connected too): pressing acme/demo's shows its rows.
    await openRepository(REPO, "models");
    expect(await shownSettings()).toEqual(Object.fromEntries(Object.entries(DEFAULTS).map(([key, value]) => [key, { value, source: "default" }])));
    await openRepository(REPO);
    expect(await shownSettings()).toEqual({});
  });

  it("the lowest model set on the Models tab reads set here after Apply: one repoSettings doc; Use default puts it back", async () => {
    await openRepository(REPO, "models");
    await setOption("workerFloor", FLOOR_SET);
    await applySettings();

    await waitUntil(async () => (await shownSettings()).workerFloor?.source === "set here", { message: "workerFloor set here" });
    expect((await shownSettings()).workerFloor.value).toBe(FLOOR_SET);
    await waitUntil(() => settingsDocs().length === 1, { message: "one repoSettings doc taken" });
    expect(settingsDocs()[0]).toMatchObject({ workerFloor: "c2/medium", note: null });
    expect((await shownSettings()).workerCeiling.source).toBe("default");

    await $(`[data-part='repositories'] [data-repo='${REPO}'] [data-action='use-default']`).click();
    await applySettings();
    await waitUntil(async () => (await shownSettings()).workerFloor?.source === "default", { message: "workerFloor back to its default" });
    expect((await shownSettings()).workerFloor.value).toBe(DEFAULTS.workerFloor);
    await closeSettings();
  });

  it("Show only, set through the flow: step 12's other PRs in every code flow, one flows doc taken; the start card still lists #22 on its PR #32", async () => {
    const layer = withStep(takenFlowLayer(REPO), "follow", { options: { otherPRs: "showOnly" } });
    await applyFlows(REPO, layer);

    const [doc] = flowsDocs();
    expect(flowsDocs()).toHaveLength(1);
    for (const flow of CODE_FLOWS) {
      // Step 12's options travel whole: the conflict rule stays the built-in one.
      expect(doc.layer.flows[flow].steps.follow.options).toEqual({ ...builtInStep(flow, "follow").options, otherPRs: "showOnly" });
    }
    await waitForCardFollowing32("the start card's #22 row on PR #32");
  });

  it("back to the default through the flow: a second flows doc resets step 12's options", async () => {
    await applyFlows(REPO, withStep(takenFlowLayer(REPO), "follow", { options: null }));

    expect(flowsDocs()).toHaveLength(2);
    expect(flowsDocs()[1].layer.flows).toEqual({});
    await waitForCardFollowing32("the start card's #22 row on PR #32");
  });

  it("the rater's model and access, set through the shared step 2 (D2, D20): one flows doc whose shared step holds them, no flow's step; then reset", async () => {
    const layer = withStep(takenFlowLayer(REPO), "rate", { options: { model: { class: "c3", effort: "medium" }, access: "github" } });
    await applyFlows(REPO, layer);

    const doc = flowsDocs().at(-1);
    expect(flowsDocs()).toHaveLength(3);
    // Step 2's options travel whole: the trust tick stays the built-in one.
    expect(doc.layer.shared.options).toEqual({ ...builtInStep("feature", "rate").options, model: { class: "c3", effort: "medium" }, access: "github" });
    expect(doc.layer.flows).toEqual({});

    await applyFlows(REPO, withStep(takenFlowLayer(REPO), "rate", { options: null }));
    expect(flowsDocs()).toHaveLength(4);
    expect(flowsDocs().at(-1).layer.shared).toBeNull();
    await waitForCardFollowing32("the start card's #22 row on PR #32");
  });

  it("leaving out #22's row and pressing Start selected shows left out at the gate on #22", async function () {
    this.timeout(90_000);
    const gate = await waitForCardFollowing32("the start card");

    const taken = await pressStart(gate, "start-selected", { leaveOut: ["acme-demo-22"] });

    expect(taken.leftOut).toEqual(["acme-demo-22"]);
    expect(taken.note).toBeNull();
    await waitForItem("acme-demo-22", (item) => item.next === LEFT_OUT, { message: LEFT_OUT });
    // A ring whose checks run crawls for good, and a drawn ring's arcs stay listed as finished: only a motion that is under way and ends can make a press miss.
    const hex = "[data-testid='hex-acme-demo-22']";
    await waitInPage(
      (sel) => document.querySelector(sel)?.getAnimations({ subtree: true }).every((motion) => motion.playState !== "running" || motion.effect.getTiming().iterations === Infinity),
      [hex],
      { message: "#22's hex with no motion that ends" },
    );
    // A press can still land beside a hex the grid moved: press until it reads selected.
    const pressed = () => browser.execute((sel) => document.querySelector(sel)?.getAttribute("aria-pressed") === "true", hex);
    await waitUntil(
      async () => {
        if (!(await pressed())) {
          await $(hex).click();
        }
        return pressed();
      },
      { message: "#22 selected" },
    );
    // An Item with a PR says where it stands under the reactor (`NextMove`).
    await waitInPage((wanted) => document.querySelector("[data-testid='gates-acme-demo-22']")?.textContent.includes(wanted), [LEFT_OUT], {
      message: "the HUD showing the line on #22",
    });
  });

  it("#32's approval asks nothing on the left-out row: no Merge card, no merge, no Worker", async function () {
    this.timeout(PROBE_WAIT + 30_000);
    await fakeScenario({ control: "setChecks", repo: REPO, number: 32, rollup: GREEN });
    await fakeScenario({ control: "addReview", repo: REPO, number: 32, login: "reviewer-a", state: "APPROVED" });
    await fakeScenario({ control: "addReview", repo: REPO, number: 32, login: "reviewer-b", state: "COMMENTED" });

    // The read that would ask is the commit that writes this wait (a run with no Leave out asks MISSING in it): no wait after it.
    const read = await waitForItem("acme-demo-22", (item) => item.pr?.wait?.who === "reviewer-b" && item.pr?.gates?.[1] === "ok", {
      timeout: PROBE_WAIT,
      message: "#32's approval read",
    });

    expect(read.next).toBe(LEFT_OUT);
    expect(Object.values(store().hud.questions ?? {}).filter((question) => question.question === MISSING || question.item === "acme-demo-22")).toEqual([]);
    const merges = (await fakeRecorded()).mutations.filter((mutation) => mutation.operationName === "MergePullRequest");
    expect(merges.filter((merge) => merge.variables.pullRequestId === "PR_acme_demo_32")).toEqual([]);
    expect(bgStarts("gh-22")).toEqual([]);
    expect(liveBatch().state).toBe("open");
  });

  it("a check command typed in the Setup tab reads SET HERE after Apply: one repoSetup doc, taken", async () => {
    await openSettings("repositories");
    await openRepository(REPO);
    expect(await setupRow("checks")).toEqual({ source: "Default", values: [] });

    await $(`[data-part='repositories'] [data-repo='${REPO}'] [data-setup-row='checks'] [data-action='add-check']`).click();
    await $(`[data-part='repositories'] [data-repo='${REPO}'] [data-setup-row='checks'] input`).setValue(CHECK);
    await waitInPage(() => /^1 change not applied$/i.test(document.querySelector("[data-part='apply-bar'] [data-part='heading']")?.textContent ?? ""), [], {
      message: "the check staged",
    });
    await applySettings();

    await waitUntil(async () => (await setupRow("checks")).source === "Set here", { message: "Checks set here" });
    expect((await setupRow("checks")).values).toEqual([CHECK]);
    await waitUntil(() => setupDocs().length === 1, { message: "one repoSetup doc taken" });
    expect(setupDocs()[0].rows.checks).toEqual([CHECK]);
    expect(setupDocs()[0].note).toBeNull();
    await closeSettings();
  });

  it("the Permissions tab sets Ask for every command and a typed allowed command; both read SET HERE after Apply (Task 13)", async function () {
    this.timeout(60_000);
    const before = setupDocs().length;
    await openSettings("repositories");
    await openRepository(REPO, "permissions");
    expect(await permissionRows()).toEqual({ mode: { value: "Safe auto", source: "Default" }, entries: [] });

    const page = `[data-part='repositories'] [data-repo='${REPO}'] [data-repo-page='permissions']`;
    await $(`${page} [data-setup-row='permissionMode'] [role='radio']:last-child`).click();
    await $(`${page} [data-part='add-field'] input`).setValue("pnpm build");
    await $(`${page} [data-action='add-allowed']`).click();
    await waitInPage(() => /^2 changes not applied$/i.test(document.querySelector("[data-part='apply-bar'] [data-part='heading']")?.textContent ?? ""), [], {
      message: "the mode and the entry staged",
    });
    await applySettings();

    await waitUntil(async () => (await permissionRows()).mode.source === "Set here", { message: "the mode set here" });
    // Ask shows its baseline first, DEFAULT (decision D11): the local git commands as prefixes and the Setup's check, exact.
    const baseline = [...BASELINE_GIT.map((command) => [`${command} …`, "Default"]), [CHECK, "Default"]];
    expect(await permissionRows()).toEqual({ mode: { value: "Ask for every command", source: "Set here" }, entries: [...baseline, ["pnpm build …", "Set here"]] });
    await waitUntil(() => setupDocs().length === before + 1, { message: "one more repoSetup doc taken" });
    expect(setupDocs().at(-1).rows).toMatchObject({ permissionMode: "ask", allowList: [{ text: "pnpm build", match: "prefix", granted: true }] });
    await closeSettings();
  });
});
