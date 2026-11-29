import {
  answer,
  answerGate,
  bgStarts,
  claudeLog,
  closeSettings,
  history,
  openRepository,
  openSettings,
  readStore as store,
  resumes,
  select,
  iterationOf,
  newBatch,
  waitForGate,
  waitForItem,
  waitUntil,
} from "../support.mjs";

// The rater plan's Task 13 (spec §8.5 to §8.8) on the fakes: the routing board
// (`fixtures/github-routing/`, Todo #31 to #33 of acme/demo) and the fake `claude`'s routing set
// (`fixtures/claude-routing/`). Every call there reads the week at 85 % (each rating's `windows`,
// `probe.json`'s and the Review step's Claude reviewer's, `review/`, user-flow P2: a call with no
// `windows` reads 17 %), so the reading is the same whichever call landed last: every start asks the
// window card, above the usage rule's 80 % of the week (user-flow P3 Task 7b, D16: no Tier is spared).
// - #31 rates `c2/high` (few files, named, extend, no risk); its first Worker ends `BLOCKED:`, the
//   escalation is a fresh session one class up at high (`c3/high`), whose `READY:` the engine
//   publishes (user-flow P1 Task 10).
// - #32 rates `c3/high` (`risk: guard`), the default ceiling: its `BLOCKED:` asks the ceiling card.
// - #33 rates `c3/medium` (many files): its start asks the window card.

const REPO = "acme/demo";

/** The window card's lead and its evidence (`domain::routing::window_question`): the readings' reset is 2100-01-01. */
const WEEK = "The week is at 85 %.";
const RESETS = "resets 2100-01-01 00:00";

/** The ceiling card's options (`domain::routing::ceiling_question`). */
const LEAVE = "Leave it blocked";
const TRY_ONCE = "Try once on fable/high";

/** The hand-over note's last line (`domain::routing::HANDOVER_RULE`): an escalated prompt ends with it. */
const HANDOVER_RULE = "Review these changes first. Keep what is right, discard what is not. You own the task now.";

/** The On Hold proposal's evidence lead (`domain::hold::PROPOSAL_EVIDENCE`): a Worker's `BLOCKED:` asks it first (2C-U11). */
const PROPOSAL = "On Hold proposal";

/** A Worker's turn ends within a poll of the agents list (`AGENTS_POLL`, 15 s). */
const WORKER_WAIT = 60_000;

/** The answered Question ids of the inbox. */
function answered() {
  return new Set(Object.values(store().inbox).filter((doc) => doc.doneAt && doc.question).map((doc) => doc.question));
}

/** Waits for the one open Question of `item` whose id starts with `lead` (`usage-`, `ceiling-`); resolves with `[id, question]`. */
function waitForCard(lead, item, { timeout = WORKER_WAIT } = {}) {
  const open = () => {
    const taken = answered();
    return Object.entries(store().hud.questions ?? {}).filter(([id]) => id.startsWith(`${lead}${item}-`) && !taken.has(id));
  };
  return waitUntil(() => open().length === 1 && open()[0], { timeout, message: `the ${lead} card of ${item}` }).catch((error) => {
    throw new Error(`${error.message}; ${item} is ${JSON.stringify(store().hud.items?.[item])}`);
  });
}

/**
 * Answers No to the On Hold proposal of `item`: a Worker's `BLOCKED:` is read for blockers first,
 * and only a No goes the failure's path (`rules::blocked_end`: the escalation, or the ceiling card).
 */
async function declineHold(item) {
  const [id] = await waitUntil(
    () => {
      const taken = answered();
      const open = Object.entries(store().hud.questions ?? {}).filter(
        ([key, question]) => question.item === item && question.evidence?.startsWith(PROPOSAL) && !taken.has(key),
      );
      return open.length === 1 && open[0];
    },
    { timeout: WORKER_WAIT, message: `the On Hold proposal of ${item}` },
  );
  await select(item);
  await answer(id, "No");
}

/** `--bg`'s flags of a start the fake `claude` logged, past `claude`. */
function flagsOf(start) {
  return start.argv.slice(1);
}

/** The value after `flag` in `argv`. */
function flag(argv, name) {
  const at = argv.indexOf(name);
  return at < 0 ? undefined : argv[at + 1];
}

/** What Settings' Repositories shows for `setting` in the acme/demo row: its checked option's words and its source. */
function shownSetting(setting) {
  return browser.execute(
    (repo, key) => {
      const row = document.querySelector(`[data-part='repositories'] [data-repo='${repo}'] [data-repo-page]:not([hidden])`);
      return {
        value: row?.querySelector(`[data-setting='${key}'] [aria-checked='true']`)?.textContent?.replace(/^✓ /, ""),
        source: row?.querySelector(`[data-source-of='${key}']`)?.textContent,
      };
    },
    REPO,
    setting,
  );
}

describe("the routing on the fakes: the start cells, an escalation, the ceiling card and the window card (rater plan Task 13)", () => {
  it("starts acme/7 with 4 agents at once: the start card's rows name each Item's cell", async () => {
    await newBatch(iterationOf("acme/7"), { agentsAtOnce: 4 });
    const gate = await waitForGate();

    const tiers = Object.fromEntries(store().hud.questions[gate].rows.map((row) => [row.item, row.tier]));
    expect(tiers).toMatchObject({ "acme-demo-31": "c2/high", "acme-demo-32": "c3/high", "acme-demo-33": "c3/medium" });
    const { items } = store().hud;
    expect(items["acme-demo-31"].rating.signals).toEqual({ size: "few", clarity: "named", novelty: "extend", risk: "none", tests: "present" });
    expect(items["acme-demo-32"].rating.signals.risk).toBe("guard");
    expect([items["acme-demo-31"].tier, items["acme-demo-32"].tier, items["acme-demo-33"].tier]).toEqual(["c2/high", "c3/high", "c3/medium"]);
  });

  it("Settings' Repositories shows the Worker floor haiku, medium and the ceiling opus, high, both default", async () => {
    await openSettings("repositories");
    await openRepository(REPO, "models");

    expect(await shownSetting("workerFloor")).toEqual({ value: "haiku, medium", source: "default" });
    expect(await shownSetting("workerCeiling")).toEqual({ value: "opus, high", source: "default" });
    await closeSettings();
  });

  it("the start card's Start asks each start's window card at 85 % of the week; Yes on #31's starts gh-31 on sonnet/high; #32 and #33, on opus, wait on theirs", async () => {
    await answerGate("start");

    // Above the usage rule's 80 % every start asks first, a c2 one too (P3 Task 7b), with a reading.
    const [id31, card31] = await waitForCard("usage-", "acme-demo-31");
    expect(card31.question).toBe(`${WEEK} Start #31 on sonnet/high anyway?`);
    expect(store().hud.workspace.usage?.sevenDay?.usedPercentage).toBe(85);
    expect(bgStarts("gh-31")).toHaveLength(0);
    await select("acme-demo-31");
    expect((await answer(id31, "Yes")).note).toBeNull();

    await waitUntil(() => bgStarts("gh-31").length === 1, { timeout: WORKER_WAIT, message: "gh-31 started" });
    const first = flagsOf(bgStarts("gh-31")[0]);
    expect([flag(first, "--model"), flag(first, "--effort")]).toEqual(["sonnet", "high"]);
    expect(history("acme-demo-31").some((line) => line.startsWith("started without a usage reading"))).toBe(false);

    const [id33, card33] = await waitForCard("usage-", "acme-demo-33");
    expect(card33.kind).toBe("confirm");
    expect(card33.question).toBe(`${WEEK} Start #33 on opus/medium anyway?`);
    expect(card33.evidence).toBe(RESETS);
    expect(card33.options).toEqual(["Yes", "No, wait for the reset"]);
    expect(card33.window).toEqual({ span: "7 days", percent: 85 });
    const [, card32] = await waitForCard("usage-", "acme-demo-32");
    expect(card32.question).toBe(`${WEEK} Start #32 on opus/high anyway?`);
    expect(bgStarts("gh-32")).toHaveLength(0);
    expect(bgStarts("gh-33")).toHaveLength(0);

    await select("acme-demo-33");
    expect((await answer(id33, "Yes")).note).toBeNull();

    await waitUntil(() => bgStarts("gh-33").length === 1, { timeout: WORKER_WAIT, message: "gh-33 started after the Yes" });
    const flags = flagsOf(bgStarts("gh-33")[0]);
    expect([flag(flags, "--model"), flag(flags, "--effort")]).toEqual(["opus", "medium"]);
    await waitForItem("acme-demo-33", (item) => item.class === "in-review", { timeout: WORKER_WAIT, message: "acme-demo-33 in review" });
  });

  it("#31 blocks (its On Hold proposal answered No): one class up at high, a fresh gh-31 on opus/high (its window card answered Yes), never a --resume; its prompt ends with the hand-over note; its READY: is published", async function () {
    this.timeout(300_000);
    await declineHold("acme-demo-31");
    const [id, card] = await waitForCard("usage-", "acme-demo-31");
    expect(card.question).toBe(`${WEEK} Start #31 on opus/high anyway?`);
    expect(bgStarts("gh-31")).toHaveLength(1);
    await select("acme-demo-31");
    await answer(id, "Yes");

    await waitUntil(() => bgStarts("gh-31").length === 2, { timeout: WORKER_WAIT, message: "the second gh-31" });
    const second = bgStarts("gh-31")[1];
    const flags = flagsOf(second);
    expect([flag(flags, "--model"), flag(flags, "--effort")]).toEqual(["opus", "high"]);
    expect(second.stdin.trimEnd().endsWith(HANDOVER_RULE)).toBe(true);
    expect(second.stdin).toContain('"trigger":"blocked","reason":"the HTTP client hides the status code"');
    expect(resumes("gh-31")).toHaveLength(0);

    const item = await waitForItem("acme-demo-31", (candidate) => candidate.class === "in-review", { timeout: WORKER_WAIT, message: "acme-demo-31 in review" });
    // The engine opened the PR (user-flow P1 Task 10): the fake GitHub's next number.
    const number = item.pr?.number;
    expect(history("acme-demo-31")).toContain(`PR #${number} opened: https://github.com/acme/demo/pull/${number}`);
    expect(history("acme-demo-31")).toContain("retried on opus/high: blocked: the HTTP client hides the status code");
  });

  it("#32 starts on opus/high once its window card is answered, blocks at the ceiling (its On Hold proposal answered No): the ceiling card; Leave it blocked starts nothing", async function () {
    this.timeout(300_000);
    const [window32] = await waitForCard("usage-", "acme-demo-32");
    await select("acme-demo-32");
    await answer(window32, "Yes");
    await waitUntil(() => bgStarts("gh-32").length === 1, { timeout: WORKER_WAIT, message: "gh-32 started" });
    const flags = flagsOf(bgStarts("gh-32")[0]);
    expect([flag(flags, "--model"), flag(flags, "--effort")]).toEqual(["opus", "high"]);

    await declineHold("acme-demo-32");
    const [id, card] = await waitForCard("ceiling-", "acme-demo-32");
    expect(card.kind).toBe("choice");
    expect(card.question).toBe(`#32 stopped on opus/high: the export job runs with no user to check. ${TRY_ONCE}?`);
    expect(card.options).toEqual([LEAVE, TRY_ONCE]);
    expect(card.recommended).toBe(LEAVE);
    // One card when the window rule would ask too (a `c4` step at 85 % of the week): the top class's
    // billing sentence, then the window's line (spec §8.6, Review Focus 8).
    expect(card.evidence).toBe(`A fable call can bill usage credits without asking, on plans where fable usage does. ${WEEK}`);
    expect((await answer(id, LEAVE)).note).toBeNull();

    // Nothing starts within two polls of the agents list.
    await new Promise((resolve) => setTimeout(resolve, 30_000));
    const item = store().hud.items["acme-demo-32"];
    expect(item.class).toBe("blocked");
    expect(bgStarts("gh-32")).toHaveLength(1);
    expect(Object.keys(store().hud.questions ?? {}).filter((key) => key.startsWith("ceiling-acme-demo-32-") && !answered().has(key))).toEqual([]);
  });

  it("every --bg start pins its effort, turns the advisor off and carries the push lock in --settings; every -p call has the advisor off and no effort variable", () => {
    const log = claudeLog();
    const starts = log.filter(({ argv }) => argv.includes("--bg") && !argv.includes("--resume"));
    expect(starts.map((start) => flag(start.argv, "--name"))).toEqual(expect.arrayContaining(["gh-31", "gh-32", "gh-33"]));
    for (const start of starts) {
      const settings = JSON.parse(flag(start.argv, "--settings"));
      expect(settings.env).toMatchObject({
        CLAUDE_CODE_DISABLE_ADVISOR_TOOL: "1",
        CLAUDE_CODE_EFFORT_LEVEL: flag(start.argv, "--effort"),
        GIT_CONFIG_COUNT: "5",
        GIT_CONFIG_KEY_0: "url.jarvis-no-push://blocked/.pushInsteadOf",
        GIT_CONFIG_VALUE_0: "git@github.com:",
        GIT_CONFIG_KEY_1: "url.jarvis-no-push://blocked/.pushInsteadOf",
        GIT_CONFIG_VALUE_1: "https://github.com/",
        GIT_CONFIG_KEY_2: "url.jarvis-no-push://blocked/.pushInsteadOf",
        GIT_CONFIG_VALUE_2: "ssh://git@github.com/",
        GIT_CONFIG_KEY_3: "url.jarvis-no-push://blocked/.pushInsteadOf",
        GIT_CONFIG_VALUE_3: "git://github.com/",
        GIT_CONFIG_KEY_4: "url.jarvis-no-push://blocked/.pushInsteadOf",
        GIT_CONFIG_VALUE_4: "http://github.com/",
        GH_TOKEN: "",
        GITHUB_TOKEN: "",
      });
      expect(settings.env.GH_CONFIG_DIR).toMatch(/\/\.local\/share\/jarvis-app\/no-gh-config$/);
      expect(settings.permissions.deny).toEqual(["Bash(git push:*)", "Bash(gh pr:*)", "Bash(gh issue:*)", "Bash(gh api:*)", "Bash(gh repo:*)", "Bash(git log *--output*)", "Bash(git diff *--output*)", "Bash(git show *--output*)", "Bash(git stash *--output*)"]);
    }
    const prints = log.filter(({ argv }) => argv.includes("-p"));
    // The three ratings, and a usage probe when a start found no fresh reading.
    expect(prints.length).toBeGreaterThanOrEqual(3);
    for (const call of prints) {
      expect(call.env.CLAUDE_CODE_DISABLE_ADVISOR_TOOL).toBe("1");
      expect(call.env.effortLevelSet).toBe(false);
    }
  });
});
