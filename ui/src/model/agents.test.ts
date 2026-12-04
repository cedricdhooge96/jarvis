import { describe, expect, test } from "vitest";
import { lineCounts } from "./agents";
import type { CellWord } from "./cell";

/** A cell as the counts line reads it: its word and whether its agent runs. */
const cell = (label: CellWord, runsAgent = false) => ({ label, runsAgent });

/*
 * Issue #132: "15 working but 0 of 3 agents run". The counts line's "working" is the agents that run (issue #102);
 * an Item whose wait is on others (a reviewer, CI) is neither: it has its own count.
 */
describe("the counts line", () => {
  test("a cell on others counts as on others, not as working and not as waiting", () => {
    const line = lineCounts([cell("ON OTHERS"), cell("ON OTHERS"), cell("WORKING", true), cell("TODO")]);
    expect(line).toEqual({ "needs-you": 0, working: 1, others: 2, waits: 1, problem: 0 });
  });

  test("with 13 cells on others and no agent running, no agent is counted as working", () => {
    const line = lineCounts(Array.from({ length: 13 }, () => cell("ON OTHERS")));
    expect(line.working).toBe(0);
    expect(line.others).toBe(13);
    expect(line.waits).toBe(0);
  });

  test("a cell waiting for a reviewer (issue #128's word) counts as on others", () => {
    const line = lineCounts([cell("WAITING FOR"), cell("ON OTHERS")]);
    expect(line).toEqual({ "needs-you": 0, working: 0, others: 2, waits: 0, problem: 0 });
  });

  test("a PR whose checks Jarvis runs is waiting, not on others", () => {
    expect(lineCounts([cell("PR · CI")])).toMatchObject({ others: 0, waits: 1 });
  });
});
