import { readFileSync } from "node:fs";
import {
  answerGate,
  answerPlan,
  bgStarts,
  claudeLog,
  history,
  gateQuestions,
  readStore as store,
  resumes,
  select,
  iterationOf,
  newBatch,
  waitForGate,
  waitForItem,
  waitInPage,
  waitUntil,
  shownStartRows,
} from "../support.mjs";

// The rater plan's Task 13 (spec §2, §4) on the fakes, in user-flow P2's plan card flow (Task 3:
// the user approves every plan, ruling R16): the planner board (`fixtures/github-planner/`, Todo
// #21 to #25 of acme/demo) and the fake `claude`'s planner set (`fixtures/claude-planner/`). Every
// rating says `plan: needed`, so each Item's planner Agent (`gh-<n>-plan`, on opus/high) writes its
// plan in the plan-item skill's shape before the Item's own Worker, and the plan reviewer
// (`plan-review/acme-demo-<n>.json`, a `-p` whose k-th call answers `answers[k]`) checks it. Its
// verdict rides on the plan card (`<item>-plan-<k>`); only the user's Approve starts a Worker:
// - #21: approve, the card; Approve keeps the default answer, and gh-21 starts with the staged plan;
// - #22: revise (relayed to gh-22-plan), then approve, the card; Approve starts gh-22;
// - #23: doubt, the card shows the reviewer's points; Approve starts gh-23;
// - #24: doubt, Stop: "plan refused", no gh-24;
// - #25: "Plan first" turned off before the gate's Yes: gh-25 starts with no planner.

/** The plan a planner ends its turn with, above `PLAN: done` (`fixtures/claude-planner/workers/gh-<n>-plan.json`; `onResume`: its revised plan). */
function planOf(n, { revised = false } = {}) {
  const fixture = JSON.parse(readFileSync(new URL(`../../fixtures/claude-planner/workers/gh-${n}-plan.json`, import.meta.url), "utf8"));
  const turns = revised ? fixture.onResume : fixture.turns;
  return turns.at(-1).text.replace(/\nPLAN: done$/, "");
}

/** A start's last prompt line when the Item has an approved plan (`worker::PLAN_LINE`), its path captured. */
const PLAN_LINE = /A work plan for this Item, approved by the user, is at (\S+): follow it/;

/** The staged plan's tail: the user's decisions (`planner::WorkPlan::staged_text`); `NO_DECISIONS` for a plan with no point. */
function decisions(...lines) {
  return `\n\n## Your decisions\n\n${lines.length > 0 ? lines.join("\n") : "None: the plan had no open point."}\n`;
}

/** Agent and Worker turns end within a poll of the agents list (`AGENTS_POLL`, 15 s); a revise adds a relay and a second review. */
const WORKER_WAIT = 90_000;

/** The answered Question ids of the inbox. */
function answered() {
  return new Set(Object.values(store().inbox).filter((doc) => doc.doneAt && doc.question).map((doc) => doc.question));
}

/** Waits for the one open plan card of `item` (`<item>-plan-<k>`, `domain::plan_card`); resolves with `[id, question]`. */
function waitForPlanCard(item) {
  const open = () => {
    const taken = answered();
    return Object.entries(store().hud.questions ?? {}).filter(([id, question]) => question.kind === "plan" && new RegExp(`^${item}-plan-\\d+$`).test(id) && !taken.has(id));
  };
  return waitUntil(() => open().length === 1 && open()[0], { timeout: WORKER_WAIT, message: `the plan card of ${item}` }).catch((error) => {
    throw new Error(`${error.message}; ${item} is ${JSON.stringify(store().hud.items?.[item])}`);
  });
}

/** Waits until the plan card `id` shows `text` in one of its fields' lines. */
function expectCardLine(id, text) {
  return waitInPage((question, wanted) => (document.querySelector(`[data-testid='question-${question}']`)?.textContent ?? "").includes(wanted), [id, text], {
    message: `the card of ${id} showing ${JSON.stringify(text)}`,
  });
}

/** The plan reviewer's calls the fake `claude` logged for `#<n>` (their prompt's task line). */
function reviews(n) {
  return claudeLog().filter(({ argv, stdin }) => argv.includes("-p") && stdin?.includes(`Review the work plan for GitHub issue #${n} in acme/demo.`));
}

/** The open start card's row of `#<n>` as the HUD shows it, once it passes `check`. */
async function waitForShownRow(n, check, message) {
  let last = null;
  return waitUntil(
    async () => {
      const [gate] = gateQuestions();
      last = gate ? (await shownStartRows(gate[0])).find((row) => row.item === `acme-demo-${n}`) : null;
      return last && check(last) && last;
    },
    { message, timeout: 30_000, interval: 1_000 },
  ).catch((error) => {
    throw new Error(`${error.message}; the row shows ${JSON.stringify(last)}`);
  });
}

describe("the planner on the fakes: the plan card after an approve, a revise and two doubts, Approve and Stop, and Plan first off (rater plan Task 13, user-flow P2)", () => {
  it("starts acme/7 with 4 agents at once: the start card marks each of its rows plan first", async () => {
    await newBatch(iterationOf("acme/7"), { agentsAtOnce: 4 });
    const gate = await waitForGate();

    const rows = await shownStartRows(gate);
    for (const n of [21, 22, 23, 24, 25]) {
      expect(rows.find((row) => row.item === `acme-demo-${n}`)).toMatchObject({ planFirst: true });
      expect(store().hud.items[`acme-demo-${n}`].rating.plan).toBe("needed");
    }
    expect(store().hud.questions[gate].rows.find((row) => row.item === "acme-demo-21")).toMatchObject({ tier: "c2/high" });
    expect(bgStarts("gh-21-plan")).toHaveLength(0);
  });

  it("Plan first turned off on #25 before the Start: its row loses the plan-first mark", async () => {
    await select("acme-demo-25");
    const toggle = await $("[data-action='plan-first'][data-item='acme-demo-25']");
    await expect(toggle).toHaveAttribute("aria-checked", "true");
    await toggle.click();

    await waitUntil(() => Object.values(store().inbox).some((doc) => doc.kind === "command" && doc.item === "acme-demo-25" && doc.doneAt && doc.note === null), {
      message: "the plan command of acme-demo-25 taken",
    });
    await waitForShownRow(25, (row) => !row.planFirst, "the start card's #25 row without plan first");
  });

  it("the gate's Yes starts the planners, never the Items' own Workers first; gh-25 starts with no planner and no plan line", async () => {
    await answerGate("start");

    await waitUntil(() => [21, 22, 23, 24].every((n) => bgStarts(`gh-${n}-plan`).length === 1) && bgStarts("gh-25").length === 1, {
      timeout: WORKER_WAIT,
      message: "the four planners and gh-25 started",
    });
    const flags = bgStarts("gh-21-plan")[0].argv.slice(1);
    expect(flags.slice(flags.indexOf("--model"), flags.indexOf("--model") + 4)).toEqual(["--model", "opus", "--effort", "high"]);
    expect(bgStarts("gh-25-plan")).toHaveLength(0);
    expect(bgStarts("gh-25")[0].stdin).not.toMatch(PLAN_LINE);
  });

  it("#21's plan, approved by the reviewer, comes as a plan card and starts nothing; Approve keeps the default answer and starts gh-21 with the staged plan", async () => {
    const [id, card] = await waitForPlanCard("acme-demo-21");
    expect(card.card.review).toEqual({ kind: "approve", minor: 0 });
    expect(card.card.outcome).toBe("Each change of a setting writes one audit entry.");
    expect(card.card.decide).toEqual([{ question: "Which clock does an entry use?", answers: ["UTC", "local time"], default: 0 }]);
    expect(card.card.words).toBeLessThanOrEqual(120);
    expect(history("acme-demo-21")).toContain("the reviewer approves the plan");
    expect(reviews(21)).toHaveLength(1);
    // The reviewer's approve starts no Worker (Review Focus 5): only the user's Approve does.
    expect(bgStarts("gh-21")).toHaveLength(0);
    await select("acme-demo-21");
    await expectCardLine(id, "src/audit/writer.ts: the writer");

    expect((await answerPlan(id, "approve")).note).toBeNull();

    await waitUntil(() => bgStarts("gh-21").length === 1, { timeout: WORKER_WAIT, message: "gh-21 started after the Approve" });
    expect(history("acme-demo-21")).toContain("plan approved by you");
    const stdin = bgStarts("gh-21")[0].stdin;
    const staged = stdin.match(PLAN_LINE)?.[1];
    expect(staged).toMatch(/plan-acme-demo-21/);
    expect(readFileSync(staged, "utf8")).toBe(`${planOf(21)}${decisions("Which clock does an entry use?: UTC")}`);
    expect(stdin).not.toContain(planOf(21));
    await waitForItem("acme-demo-21", (item) => item.class === "in-review", { timeout: WORKER_WAIT, message: "acme-demo-21 in review" });
  });

  it("#22's plan sent back once: one relay to gh-22-plan, a second review approves, its card; Approve starts gh-22 with the revised plan", async () => {
    const [id, card] = await waitForPlanCard("acme-demo-22");

    expect(resumes("gh-22-plan")).toHaveLength(1);
    expect(bgStarts("gh-22-plan")).toHaveLength(1);
    expect(reviews(22)).toHaveLength(2);
    expect(history("acme-demo-22")).toEqual(expect.arrayContaining(["plan revised: round 1", "the reviewer approves the plan"]));
    expect(resumes("gh-22-plan")[0].stdin).toContain("The plan lets any user download the export: only an admin may.");
    // The card shows the revised plan (gh-22-plan's `onResume`).
    expect(card.card.outcome).toBe("Only an admin downloads the audit log as CSV.");
    expect(bgStarts("gh-22")).toHaveLength(0);
    await select("acme-demo-22");

    await answerPlan(id, "approve");

    await waitUntil(() => bgStarts("gh-22").length === 1, { timeout: WORKER_WAIT, message: "gh-22 started" });
    const staged = bgStarts("gh-22")[0].stdin.match(PLAN_LINE)?.[1];
    expect(readFileSync(staged, "utf8")).toBe(`${planOf(22, { revised: true })}${decisions()}`);
  });

  it("#23's doubt rides on its plan card with the reviewer's question and finding; Approve starts gh-23 with the plan", async () => {
    const [id, card] = await waitForPlanCard("acme-demo-23");
    expect(card.card.review).toEqual({
      kind: "doubt",
      points: ["May a user be signed out once during the move?", "Step 3 can sign users out if a session was written only to the file store."],
    });
    expect(card.card.outcome).toBe("The login sessions live in the database.");
    expect(bgStarts("gh-23")).toHaveLength(0);
    await select("acme-demo-23");
    // The card shows the plan (its fields) beside the reviewer's doubt.
    await expectCardLine(id, "The login sessions live in the database.");
    await expectCardLine(id, "Write sessions to both stores, read the database first, then stop the file store.");
    await expectCardLine(id, "src/session/read.ts: the database first");
    await expectCardLine(id, "May a user be signed out once during the move?");

    await answerPlan(id, "approve");

    await waitUntil(() => bgStarts("gh-23").length === 1, { timeout: WORKER_WAIT, message: "gh-23 started after the Approve" });
    expect(history("acme-demo-23")).toContain("plan approved by you");
    expect(bgStarts("gh-23")[0].stdin).toMatch(PLAN_LINE);
  });

  it("#24's plan card answered Stop: the Item blocks plan refused, and no gh-24 starts", async () => {
    const [id, card] = await waitForPlanCard("acme-demo-24");
    expect(card.card.review.kind).toBe("doubt");
    await select("acme-demo-24");

    await answerPlan(id, "stop");

    const item = await waitForItem("acme-demo-24", (candidate) => candidate.next === "plan refused", { message: "acme-demo-24 plan refused" });
    expect(item.class).toBe("blocked");
    expect(history("acme-demo-24")).toContain("plan refused by you");
    // Nothing starts within two polls of the agents list.
    await new Promise((resolve) => setTimeout(resolve, 30_000));
    expect(bgStarts("gh-24")).toHaveLength(0);
    expect(bgStarts("gh-24-plan")).toHaveLength(1);
  });
});
