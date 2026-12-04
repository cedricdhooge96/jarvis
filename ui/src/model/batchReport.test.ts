import { describe, expect, test } from "vitest";
import type { BatchReport } from "../protocol/generated/BatchReport";
import { BY_HAND_NOTHING, durationWords, rcaRow, reportText, reportView, tokenWords } from "./batchReport";
import { historyTime } from "./time";

/** Board 6.3's report of epic #40: 8 merged, 1 skipped, 0 blocked. */
const EPIC: BatchReport = {
  batch: "b2",
  tookSecs: 2 * 86_400 + 3 * 3_600 + 120,
  merged: 8,
  skipped: 1,
  blocked: 0,
  closed: 0,
  noPr: 0,
  decisions: { starts: 9, plans: 5, qa: 4, merges: 3, medianWaitSecs: 360 },
  sessions: 11,
  escalations: 2,
  aboveLimit: 0,
  usage: { fiveHour: 71, weekRise: 18 },
  tokens: 0,
  items: [
    { item: "acme-demo-102", title: "Add CSV export", pr: { number: 118, url: "https://github.com/acme/demo/pull/118" }, outcome: "merged", reason: null, writes: [], ranOn: null, aboveLimit: false, tokens: 0, steps: [] },
    { item: "acme-demo-110", title: "Archive old orders", pr: null, outcome: "skipped", reason: null, writes: [], ranOn: null, aboveLimit: false, tokens: 0, steps: [] },
  ],
  leftBehind: [],
  byHand: [],
};

const ITEMS = new Map([
  ["acme-demo-102", { n: 102 }],
  ["acme-demo-110", { n: 110 }],
  ["acme-demo-33", { n: 33 }],
]);

describe("the batch report (board 6.3, D9)", () => {
  test("the_report_shows_counts_decisions_and_left_behind", () => {
    const view = reportView(EPIC, { name: "epic #40", state: "done" }, ITEMS);
    expect(view.title).toBe("BATCH epic #40 · DONE");
    expect(view.took).toBe("2 days 3 h");
    expect(view.tallies).toEqual([
      { count: 8, word: "merged", tone: "success" },
      { count: 1, word: "skipped", tone: "idle" },
      { count: 0, word: "blocked", tone: "danger" },
    ]);
    expect(view.you).toBe("You decided 21 times: 9 starts, 5 plans, 4 QA rounds, 3 merges. Median wait for you: 6 min.");
    expect(view.agents).toBe("11 sessions, 2 escalations.");
    expect(view.usage).toBe("5h window peak 71 %, week +18 %.");
    expect(view.rows).toEqual([
      { item: "acme-demo-102", name: "#102", title: "Add CSV export", pr: { label: "PR #118", url: "https://github.com/acme/demo/pull/118" }, outcome: "merged", reason: null, writes: [], ranOn: null, aboveLimit: false, tokens: null },
      { item: "acme-demo-110", name: "#110", title: "Archive old orders", pr: null, outcome: "skipped", reason: null, writes: [], ranOn: null, aboveLimit: false, tokens: null },
    ]);
    expect(view.leftBehind).toEqual({ tone: "success", text: "Left behind: nothing. All worktrees and branches removed." });
  });

  test("a blocked Item says why (the engine's reason); a kept worktree is left behind; no usage read, no usage line", () => {
    const blocked: BatchReport = {
      ...EPIC,
      blocked: 1,
      usage: null,
      decisions: { starts: 1, plans: 0, qa: 0, merges: 0, medianWaitSecs: null },
      sessions: 1,
      escalations: 0,
      items: [{ item: "acme-demo-33", title: "Log slow queries", pr: null, outcome: "blocked", reason: "the migration conflicts with #29", writes: [], ranOn: null, aboveLimit: false, tokens: 0, steps: [] }],
      leftBehind: ["~/worktrees/gh-33"],
    };
    const view = reportView(blocked, { name: "fixes list", state: "done" }, ITEMS);
    expect(view.rows[0]).toMatchObject({ name: "#33", outcome: "blocked", reason: "the migration conflicts with #29" });
    expect(view.you).toBe("You decided 1 time: 1 start.");
    expect(view.agents).toBe("1 session, 0 escalations.");
    expect(view.usage).toBeNull();
    expect(view.leftBehind).toEqual({ tone: "attention", text: "Left behind: ~/worktrees/gh-33." });
  });

  // Ruling R41: an Item someone else closed, with no PR, is "closed"; its count shows only when there is one.
  test("a closed Item has its own tally and no PR link", () => {
    const view = reportView({ ...EPIC, closed: 1, items: [{ item: "acme-demo-7", title: "Closed elsewhere", pr: null, outcome: "closed", reason: null, writes: [], ranOn: null, aboveLimit: false, tokens: 0, steps: [] }] }, { name: "epic #40", state: "done" }, ITEMS);
    expect(view.tallies.at(-1)).toEqual({ count: 1, word: "closed", tone: "idle" });
    expect(view.rows[0]).toMatchObject({ outcome: "closed", pr: null });
    expect(reportView(EPIC, { name: "epic #40", state: "done" }, ITEMS).tallies.map((tally) => tally.word)).toEqual(["merged", "skipped", "blocked"]);
  });

  // Issue #90: an Item done without a PR (a result that is not code) has its own tally, its why and each write.
  test("an Item done without a PR has its own tally, its why and each write, in the view and in its text", () => {
    const writes = ["https://github.com/acme/demo/issues/41", "https://github.com/acme/demo/issues/42"];
    const row = { item: "acme-demo-7", title: "File the sub-issues", pr: null, outcome: "noPr" as const, reason: "only issues.", writes, ranOn: null, aboveLimit: false, tokens: 0, steps: [] };
    const view = reportView({ ...EPIC, noPr: 1, items: [row] }, { name: "epic #40", state: "done" }, ITEMS);
    expect(view.tallies.at(-1)).toEqual({ count: 1, word: "no PR", tone: "success" });
    expect(view.rows[0]).toMatchObject({ outcome: "noPr", pr: null, reason: "only issues.", writes });
    expect(reportText(view).split("\n")).toContain(`#7 File the sub-issues · no PR · only issues. · ${writes.join(" · ")}`);
  });

  // Final review M5: a list or an epic with no Item of its own ends at once, its report empty: it says so.
  test("a report with no Item reads nothing to do, in the view and in its text", () => {
    const empty = { ...EPIC, merged: 0, skipped: 0, items: [], decisions: { starts: 0, plans: 0, qa: 0, merges: 0, medianWaitSecs: null }, sessions: 0, escalations: 0, usage: null };
    const view = reportView(empty, { name: "epic #41", state: "done" }, ITEMS);
    expect(view.nothing).toBe("Nothing to do: the source has no Item of its own.");
    expect(view.rows).toEqual([]);
    expect(reportText(view).split("\n")).toContain("Nothing to do: the source has no Item of its own.");
    expect(reportView(EPIC, { name: "epic #40", state: "done" }, ITEMS).nothing).toBeNull();
  });

  test("a growing source's batch is all done for now", () => {
    expect(reportView(EPIC, { name: "iteration 12", state: "open" }, ITEMS).title).toBe("BATCH iteration 12 · ALL DONE FOR NOW");
  });

  test("issue #107: a row names the cell its Worker ran on in the provider's words, marks one above the limit, and the Agents line counts them", () => {
    const classes = { c1: "haiku", c2: "sonnet", c3: "opus", c4: "fable" };
    const view = reportView(
      {
        ...EPIC,
        aboveLimit: 1,
        items: [
          { ...EPIC.items[0]!, ranOn: "c3/high", aboveLimit: true },
          { ...EPIC.items[1]!, ranOn: "c2/medium", aboveLimit: false },
        ],
      },
      { name: "epic #40", state: "done" },
      ITEMS,
      classes,
    );

    expect(view.rows.map(({ ranOn, aboveLimit }) => [ranOn, aboveLimit])).toEqual([
      ["opus, high", true],
      ["sonnet, medium", false],
    ]);
    expect(view.agents).toBe("11 sessions, 2 escalations, 1 above the limit.");
    expect(reportText(view).split("\n").slice(5, 7)).toEqual([
      "#102 Add CSV export · PR #118 · merged · ran on opus, high · above the limit",
      "#110 Archive old orders · skipped · ran on sonnet, medium",
    ]);
  });

  test("copy_as_text: the report as plain lines", () => {
    expect(reportText(reportView(EPIC, { name: "epic #40", state: "done" }, ITEMS))).toBe(
      [
        "BATCH epic #40 · DONE · 2 days 3 h",
        "8 merged · 1 skipped · 0 blocked",
        "You decided 21 times: 9 starts, 5 plans, 4 QA rounds, 3 merges. Median wait for you: 6 min.",
        "Agents: 11 sessions, 2 escalations.",
        "Usage: 5h window peak 71 %, week +18 %.",
        "#102 Add CSV export · PR #118 · merged",
        "#110 Archive old orders · skipped",
        "Done by hand: nothing. Every step ran in the flow.",
        "Left behind: nothing. All worktrees and branches removed.",
      ].join("\n"),
    );
  });

  // Issue #154: each step a person did by hand is a row, with its row of the RCA table (root cause and fix left as ?).
  test("a step done by hand is a row with its RCA row; a pipe is escaped and the words stay on one line", () => {
    const at = "2026-10-28T10:05:00.000Z";
    const now = Date.parse("2026-10-28T10:30:00.000Z");
    const what = 'Sent the agent a message: "continue | now"';
    const view = reportView({ ...EPIC, byHand: [{ item: "acme-demo-102", step: "message", what, at }] }, { name: "epic #40", state: "done" }, ITEMS, null, now);
    const when = historyTime(at, now);
    expect(view.byHand).toEqual([{ item: "acme-demo-102", name: "#102", what, when, rca: `| ? | Sent the agent a message: "continue \\| now" (${when}) | 102 | ? | ? |` }]);
    expect(rcaRow({ what: "two\nlines  here", when: "10:05", number: "7" })).toBe("| ? | two lines here (10:05) | 7 | ? | ? |");
    expect(rcaRow({ what: "Pressed Retry", when: "10:05", number: "5528" })).toBe("| ? | Pressed Retry (10:05) | 5528 | ? | ? |");
    const text = reportText(view).split("\n");
    expect(text).toContain("Done by hand (1):");
    expect(text).toContain(`#102 ${what} · ${when}`);
    expect(text).not.toContain(BY_HAND_NOTHING);
  });

  test("a report with no step done by hand says so, in its text too", () => {
    const view = reportView(EPIC, { name: "epic #40", state: "done" }, ITEMS);
    expect(view.byHand).toEqual([]);
    expect(reportText(view).split("\n")).toContain("Done by hand: nothing. Every step ran in the flow.");
  });

  test("the report shows the tokens of the batch, of each Item and of each step (issue #96)", () => {
    const steps = [
      { step: "plan" as const, tokens: 140_000 },
      { step: "implement" as const, tokens: 1_100_000 },
    ];
    const view = reportView({ ...EPIC, tokens: 1_240_000, items: [{ ...EPIC.items[0]!, tokens: 1_240_000, steps }, EPIC.items[1]!] }, { name: "epic #40", state: "done" }, ITEMS);
    expect(view.tokens).toBe("1.2M tokens in the agent sessions.");
    expect(view.rows.map((row) => row.tokens)).toEqual(["1.2M tokens: 5 Plan 140k · 7 Implement, tests first 1.1M", null]);
    const text = reportText(view).split("\n");
    expect(text).toContain("Tokens: 1.2M tokens in the agent sessions.");
    expect(text).toContain("#102 Add CSV export · PR #118 · merged · 1.2M tokens: 5 Plan 140k · 7 Implement, tests first 1.1M");
    expect(reportView(EPIC, { name: "epic #40", state: "done" }, ITEMS).tokens).toBeNull();
  });

  test("a token count in short words", () => {
    expect([950, 1000, 12_345, 999_949, 1_250_000].map(tokenWords)).toEqual(["950", "1k", "12.3k", "999.9k", "1.3M"]);
  });

  test("a row whose Item the HUD does not hold keeps its PR's link (the engine's) and names it by its id", () => {
    const view = reportView({ ...EPIC, items: [{ item: "acme-demo-7", title: "Gone", pr: { number: 70, url: "https://github.com/acme/demo/pull/70" }, outcome: "merged", reason: null, writes: [], ranOn: null, aboveLimit: false, tokens: 0, steps: [] }] }, { name: "epic #40", state: "done" }, ITEMS);
    expect(view.rows[0]).toMatchObject({ name: "#7", pr: { label: "PR #70", url: "https://github.com/acme/demo/pull/70" } });
  });

  test("a duration in the board's words", () => {
    expect(durationWords(30)).toBe("under 1 min");
    expect(durationWords(6 * 60)).toBe("6 min");
    expect(durationWords(3_600)).toBe("1 h");
    expect(durationWords(5 * 3_600 + 12 * 60)).toBe("5 h 12 min");
    expect(durationWords(86_400 + 60)).toBe("1 day");
    expect(durationWords(2 * 86_400 + 3 * 3_600)).toBe("2 days 3 h");
  });
});
