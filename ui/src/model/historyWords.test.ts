import { describe, expect, test } from "vitest";
import { historyWords } from "./historyWords";
import type { StoredItem } from "./types";

type Facts = Pick<StoredItem, "pr" | "worker">;

const PR = { number: 120, review: "APPROVED", gates: ["ok", "ok", "ok", "ok"] } as unknown as NonNullable<StoredItem["pr"]>;
const ON_WSL: Facts = { pr: PR, worker: { state: "done", port: null, host: "WSL Ubuntu" } as unknown as StoredItem["worker"] };
const NO_WORKER: Facts = { pr: PR, worker: null };

describe("the history's words (board 6.2, Ruling 2-R6)", () => {
  test("a merge names its PR", () => {
    expect(historyWords("merged", ON_WSL)).toEqual({ mark: "ok", text: "merged PR #120" });
    expect(historyWords("merged", { pr: null, worker: null })).toEqual({ mark: "ok", text: "merged" });
    // Only the whole line: a merge only shown and a cherry-pick's read as written.
    expect(historyWords("merged; shown only", ON_WSL)).toEqual({ mark: null, text: "merged; shown only" });
    expect(historyWords("cherry-pick merged", ON_WSL)).toEqual({ mark: null, text: "cherry-pick merged" });
  });

  test("a card move says it was the card", () => {
    expect(historyWords("moved to Done", ON_WSL)).toEqual({ mark: "ok", text: "card moved to Done" });
  });

  test("a close names the issue first", () => {
    expect(historyWords("closed #206", ON_WSL)).toEqual({ mark: "ok", text: "issue #206 closed" });
  });

  test("a clean up says what it removed, and where while the Worker names its host", () => {
    expect(historyWords("cleaned up gh-206", ON_WSL)).toEqual({ mark: "ok", text: "removed the worktree and the branch gh-206 on WSL Ubuntu" });
    expect(historyWords("cleaned up gh-206", NO_WORKER)).toEqual({ mark: "ok", text: "removed the worktree and the branch gh-206" });
  });

  test("a kept worktree has no mark", () => {
    expect(historyWords("kept the worktree of gh-108", ON_WSL)).toEqual({ mark: null, text: "kept the worktree of gh-108" });
  });

  test("a line that could not is a failure", () => {
    expect(historyWords("could not clean up gh-108: git status did not read", ON_WSL)).toEqual({ mark: "bad", text: "could not clean up gh-108: git status did not read" });
    expect(historyWords("could not close #108: HTTP 502", ON_WSL)).toEqual({ mark: "bad", text: "could not close #108: HTTP 502" });
  });

  test("any other line reads as written", () => {
    expect(historyWords("worker gh-98 started", ON_WSL)).toEqual({ mark: null, text: "worker gh-98 started" });
  });
});
