import { describe, expect, test } from "vitest";
import type { Item } from "../protocol/generated/Item";
import linesJson from "../../../fixtures/hud-lines.json" with { type: "json" };
import type { FixRound } from "../protocol/generated/FixRound";
import { fixRounds, prLines } from "./prLines";

type Pr = NonNullable<Item["pr"]>;

/** An Item's PR with these gates and this wait. */
function withPr(gates: unknown, wait: Partial<NonNullable<Pr["wait"]>> | null = null) {
  const pr = { number: 119, review: "REVIEW_REQUIRED", gates, wait: wait && { owner: "ci", who: null, text: "Checks are running", ...wait } };
  return { pr: pr as unknown as Pr };
}

/** The value and the mark of one line, by its label. */
function line(gates: unknown, label: string, wait: Partial<NonNullable<Pr["wait"]>> | null = null) {
  const row = prLines(withPr(gates, wait)).find((candidate) => candidate.label === label);
  return [row?.mark, row?.value];
}

describe("the PR view's four lines (board 6.4)", () => {
  test("board 6.4's Item", () => {
    expect(prLines(withPr(["ok", "run", "wait", "na"], { who: "reviewer-a" }))).toEqual([
      { mark: "ok", label: "Conflicts", value: "none with the default branch" },
      { mark: "run", label: "Checks", value: "checks run" },
      { mark: "wait", label: "Review", value: "waits for reviewer-a" },
      { mark: "off", label: "Design", value: "off in this flow" },
    ]);
  });

  test("Conflicts: none, or a conflict with the default branch", () => {
    expect(line(["ok", "ok", "ok", "ok"], "Conflicts")).toEqual(["ok", "none with the default branch"]);
    expect(line(["conflict", "ok", "ok", "ok"], "Conflicts")).toEqual(["bad", "conflicts with the default branch"]);
  });

  test("Checks: all green, running or a failed check, never a count", () => {
    expect(line(["ok", "ok", "ok", "ok"], "Checks")).toEqual(["ok", "all green"]);
    expect(line(["ok", "run", "ok", "ok"], "Checks")).toEqual(["run", "checks run"]);
    expect(line(["ok", "red", "ok", "ok"], "Checks")).toEqual(["bad", "a check failed"]);
  });

  test("Review: approved, waiting for whom, changes requested, or an approval of an older head", () => {
    expect(line(["ok", "ok", "ok", "ok"], "Review")).toEqual(["ok", "approved"]);
    expect(line(["ok", "ok", "wait", "ok"], "Review", { owner: "reviewer", who: "reviewer-b" })).toEqual(["wait", "waits for reviewer-b"]);
    expect(line(["ok", "ok", "wait", "ok"], "Review")).toEqual(["wait", "waits for a reviewer"]);
    expect(line(["ok", "ok", "wait", "ok"], "Review", { who: "" })).toEqual(["wait", "waits for a reviewer"]);
    expect(line(["ok", "ok", "changes", "ok"], "Review")).toEqual(["bad", "changes requested"]);
    expect(line(["ok", "ok", "stale", "ok"], "Review")).toEqual(["wait", "the approval is of an older head"]);
  });

  test("Design: matches, differs or runs", () => {
    expect(line(["ok", "ok", "ok", "ok"], "Design")).toEqual(["ok", "matches the design"]);
    expect(line(["ok", "ok", "ok", "differs"], "Design")).toEqual(["bad", "differs from the design"]);
    expect(line(["ok", "ok", "ok", "run"], "Design")).toEqual(["run", "the design check runs"]);
  });

  test("a gate not read yet is off; the design is off in this flow", () => {
    expect(prLines(withPr(["na", "na", "na", "na"]))).toEqual([
      { mark: "off", label: "Conflicts", value: "not read yet" },
      { mark: "off", label: "Checks", value: "not read yet" },
      { mark: "off", label: "Review", value: "not read yet" },
      { mark: "off", label: "Design", value: "off in this flow" },
    ]);
  });

  test("a Review gate that does not apply, beside gates that are read, says no reviewer is asked (issue #141)", () => {
    expect(line(["ok", "ok", "na", "na"], "Review")).toEqual(["off", "no reviewer is asked"]);
    expect(line(["ok", "run", "na", "na"], "Review")).toEqual(["off", "no reviewer is asked"]);
    // Nothing read yet: the whole ring is off, and the Review line says so too.
    expect(line(["na", "na", "na", "na"], "Review")).toEqual(["off", "not read yet"]);
  });

  test("a word the table does not know reads as itself", () => {
    expect(line(["ok", "wait", "ok", "ok"], "Checks")).toEqual(["wait", "wait"]);
    expect(line(["ok", "ok", "queued", "ok"], "Review")).toEqual(["wait", "queued"]);
  });

  test("an older Item's booleans and nulls read as their words", () => {
    expect(prLines(withPr([true, false, false, null])).map(({ mark, value }) => [mark, value])).toEqual([
      ["ok", "none with the default branch"],
      ["bad", "a check failed"],
      ["wait", "waits for a reviewer"],
      ["off", "off in this flow"],
    ]);
    expect(line([true, true, true, "pass"], "Design")).toEqual(["ok", "matches the design"]);
  });

  test("no PR has no lines", () => {
    expect(prLines({ pr: null })).toEqual([]);
  });
});

// User-flow P1 Task 13: while Jarvis runs the checks (step 8) on a PR's fix round, the Checks line says so, whatever
// the gate's last word.
describe("the Checks line while Jarvis runs the checks", () => {
  const atChecks = { step: "checks", next: `${linesJson.runsTheChecks}a1b2c3d4e5f6` } as const;

  test("names Jarvis while the step is checks and they run", () => {
    const rows = prLines({ ...withPr(["ok", "red", "wait", "na"]), ...atChecks });
    expect(rows.find((row) => row.label === "Checks")).toEqual({ mark: "run", label: "Checks", value: "Jarvis runs the checks" });
  });

  test("reads the gate once the checks no longer run", () => {
    expect(prLines({ ...withPr(["ok", "red", "wait", "na"]), step: "fixRound" }).find((row) => row.label === "Checks")?.value).toBe("a check failed");
    expect(prLines({ ...withPr(["ok", "red", "wait", "na"]), step: "checks", next: linesJson.checksHeld }).find((row) => row.label === "Checks")?.value).toBe(
      "a check failed",
    );
  });
});

describe("the PR's fix rounds (board 6.4)", () => {
  const round = (n: number, cause: FixRound["cause"], by: string | null, head: string | null): FixRound => ({ n, cause, by, head, at: "2026-11-18T10:00:00.000Z" });

  test("the_pr_view_lists_its_rounds_as_board_6_4", () => {
    const pr = { ...withPr(["ok", "ok", "wait", "na"]).pr, rounds: [round(1, "review", "reviewer-a", "a1b2c3d4e5f6a7b8"), round(2, "checks", "e2e", "d4e5f6a1b2c3d4e5")] };
    expect(fixRounds({ pr })).toEqual({
      count: "2 fix rounds",
      label: "Fix rounds · 2",
      lines: ["round 1: review comment by reviewer-a → fixed @ a1b2c3d", "round 2: check e2e failed → fixed @ d4e5f6a"],
    });
  });

  test("each cause in plain words; a round not yet pushed has no head; no name, no by", () => {
    const pr = {
      ...withPr(["ok", "ok", "wait", "na"]).pr,
      rounds: [round(1, "review", null, "a1b2c3d4e5f6"), round(2, "checks", null, "b2c3d4e5f6a1"), round(3, "conflict", null, "c3d4e5f6a1b2"), round(4, "design", null, null)],
    };
    expect(fixRounds({ pr })?.lines).toEqual([
      "round 1: review comment → fixed @ a1b2c3d",
      "round 2: a check failed → fixed @ b2c3d4e",
      "round 3: conflict with the default branch → fixed @ c3d4e5f",
      "round 4: differs from the design",
    ]);
  });

  test("a reviewer's round of the Review step names its reviewers", () => {
    const pr = { ...withPr(["ok", "ok", "wait", "na"]).pr, rounds: [round(1, "reviewer", "claude, codex", "a1b2c3d4e5f6"), round(2, "reviewer", null, null)] };
    expect(fixRounds({ pr })?.lines).toEqual(["round 1: review findings of claude, codex → fixed @ a1b2c3d", "round 2: review findings"]);
  });

  test("no rounds, no list", () => {
    expect(fixRounds(withPr(["ok", "ok", "wait", "na"]))).toBeNull();
    expect(fixRounds({ pr: { ...withPr(["ok", "ok", "wait", "na"]).pr, rounds: [] } })).toBeNull();
    expect(fixRounds({ pr: null })).toBeNull();
  });
});
