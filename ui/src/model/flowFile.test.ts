import { describe, expect, test } from "vitest";
import casesJson from "../../../fixtures/flow-file-cases.json";
import type { FlowChange } from "../protocol/generated/FlowChange";
import { changeLines, fileCardTitle, fromNowWords, isRemovedFile, leftOutWords, needsYouLine, runsNewWords, savedWords } from "./flowFile";

/*
 * The flow file in the HUD's words (user-flow P4 Tasks 11 and 15, D18, D23, board 3.8; Ruling R9): the engine reads and
 * compares every flow file, and the HUD words its answers. The golden diff cases of `fixtures/flow-file-cases.json`
 * are the engine's own (Task 12); here they are worded as board 3.8 draws them.
 */

type DiffCase = { name: string; changes: FlowChange[] };
const cases = casesJson as unknown as { diff: DiffCase[] };

describe("board 3.8's lines", () => {
  test("the_file_card_names_each_new_command: board 3.8's three lines", () => {
    const board = cases.diff.find((each) => each.name === "three_differences_as_board_3_8")!;
    expect(changeLines(board.changes)).toEqual([
      { mark: "added", text: "Command · pnpm audit --prod after Implement" },
      { mark: "changed", text: "Review: fix rounds 2 → 3" },
      { mark: "changed", text: "Manual QA: on" },
    ]);
  });

  test("a new flow and a label rule read by the flow's name", () => {
    const changes = cases.diff.find((each) => each.name === "a_label_rule_and_a_new_flow")!.changes;
    expect(changeLines(changes, (id) => (id === "f1" ? "Docs only" : id))).toEqual([
      { mark: "added", text: "Flow Docs only" },
      { mark: "added", text: "Label 'docs' → Docs only" },
    ]);
  });

  test("changes in two flows name each flow", () => {
    const changes: FlowChange[] = [
      { key: "feature.qa.on", step: "qa", from: "on", to: "off" },
      { key: "quick-fix.checks.options.fixRounds", step: "checks", from: "3", to: "1" },
      { key: "shared.rate.options.access", step: "rate", from: "facts", to: "github" },
    ];
    expect(changeLines(changes).map((line) => line.text)).toEqual(["Feature · Manual QA: off", "Quick fix · Checks: fix rounds 3 → 1", "Rate and ask: access facts → github"]);
  });

  test("a full prompt reads set or changed, never its text", () => {
    expect(changeLines([{ key: "feature.plan.prompt", step: "plan", from: "set", to: "changed" }]).map((line) => line.text)).toEqual(["Plan: full prompt changed"]);
    expect(changeLines([{ key: "feature.plan.prompt", step: "plan", from: "set", to: null }]).map((line) => line.text)).toEqual(["Plan: full prompt back to the default"]);
  });
});

describe("what a file would run new, counted (M2)", () => {
  test("new commands and changed texts are counted apart", () => {
    expect(runsNewWords(["pnpm audit --prod"])).toBe("1 new command would run");
    expect(runsNewWords(["pnpm audit --prod", "pnpm db:reset"])).toBe("2 new commands would run");
    expect(runsNewWords(["prompt of Plan"])).toBe("1 changed text would run");
    expect(runsNewWords(["pnpm db:reset", "prompt of Plan", "Implement, tests first: instructions", "Review: focus", "Gate: question", "prompt of the plan reviewer"])).toBe("1 new command and 5 changed texts would run");
  });
});

describe("the preview's last line (board 3.7)", () => {
  test("the_preview_counts_the_moments_that_need_you", () => {
    expect(needsYouLine(["Start", "Plan", "Manual QA", "Merge"])).toBe("4 moments need you: Start, Plan, Manual QA, Merge.");
    expect(needsYouLine(["Merge"])).toBe("1 moment needs you: Merge.");
    expect(needsYouLine([])).toBe("Nothing needs you.");
  });
});

describe("a value back to its default (the engine's `to: null` over the resolved flows)", () => {
  test("is worded back to the default, as a full prompt is, never → none", () => {
    expect(changeLines([{ key: "feature.plan.model", step: "plan", from: "c3/high", to: null }]).map((line) => line.text)).toEqual(["Plan: model back to the default (was c3/high)"]);
    expect(changeLines([{ key: "feature.implement.instructions", step: "implement", from: null, to: "Keep each change small." }]).map((line) => line.text)).toEqual(["Implement, tests first: Your instructions the default → Keep each change small."]);
  });
});

describe("the card's and the tools' words (Rulings R34, R36, R37, D19)", () => {
  test("a removed file's card says Accept drops its flows, and only a later card can be one", () => {
    expect(isRemovedFile({ blob: "none", first: false })).toBe(true);
    expect(isRemovedFile({ blob: "none", first: true })).toBe(false);
    expect(fileCardTitle({ repo: "acme/demo", blob: "none", first: false, newCommands: [] })).toBe("The repository's flow file was removed. Accept drops its flows:");
  });

  test("the counts of what is left out and of a restore's differences", () => {
    expect([leftOutWords(1), leftOutWords(2)]).toEqual(["1 flow left out", "2 flows left out"]);
    expect([fromNowWords(1), fromNowWords(3)]).toEqual(["1 difference from now", "3 differences from now"]);
  });

  test("Save's answer: the PR, or nothing written under the write guard", () => {
    expect(savedWords({ branch: "jarvis/flows-1a2b3c4d5e6f", number: 57, url: "https://github.com/acme/demo/pull/57", held: [] })).toBe("Saved: PR #57 on jarvis/flows-1a2b3c4d5e6f");
    expect(savedWords({ branch: "jarvis/flows-<commit>", number: null, url: null, held: ["would push jarvis/flows-<commit>"] })).toBe("Nothing was written: the write guard holds it.");
  });
});
