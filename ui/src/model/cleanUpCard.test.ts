import { describe, expect, test } from "vitest";
import linesJson from "../../../fixtures/hud-lines.json" with { type: "json" };
import parity from "../../../fixtures/parity.json";
import type { CleanUpFacts } from "../protocol/generated/CleanUpFacts";
import type { CleanUpFile } from "../protocol/generated/CleanUpFile";
import { cleanUpCard } from "./cleanUpCard";
import type { StoredItem, StoredQuestion } from "./types";

const { questions, items } = parity.hud as unknown as { questions: Record<string, StoredQuestion>; items: Record<string, StoredItem> };

const ID = "clean-up-acme-demo-108";
const QUESTION = { ...questions[ID], id: ID } as StoredQuestion;
const ITEM = items["acme-demo-108"];

/** The #108 card with other facts. */
function withFacts(facts: Partial<CleanUpFacts>) {
  const cleanUp = (QUESTION as Extract<StoredQuestion, { kind: "choice" }>).cleanUp!;
  return cleanUpCard({ ...QUESTION, cleanUp: { ...cleanUp, ...facts } } as StoredQuestion, ITEM)!;
}

const file = (path: string, change: CleanUpFile["change"], lines: number | null = null): CleanUpFile => ({ path, change, lines });

describe("the clean-up card (board 6.2)", () => {
  test("board 6.2's card", () => {
    const card = cleanUpCard(QUESTION, ITEM)!;

    expect(card).toEqual({
      head: "QUESTION · #108 · gh-108",
      step: "Clean up",
      title: "gh-108's worktree holds changes that are not in the PR. Keep or remove?",
      shown: ["orders/List.tsx · 14 lines", "scratch/notes.md · new file"],
      all: ["orders/List.tsx · 14 lines", "scratch/notes.md · new file"],
      worktree: "/home/dev/code/demo/.claude/worktrees/gh-108",
    });
  });

  test("a deleted, a renamed and an uncounted file read in plain words", () => {
    const card = withFacts({ files: [file("old/Gone.tsx", "deleted", 30), file("src/Moved.tsx", "renamed", 2), file("logo.png", "changed"), file("one.txt", "changed", 1)] });

    expect(card.all).toEqual(["old/Gone.tsx · deleted", "src/Moved.tsx · renamed", "logo.png · changed", "one.txt · 1 line"]);
  });

  test("four files show three and unfold four", () => {
    const card = withFacts({ files: ["a", "b", "c", "d"].map((name) => file(`${name}.ts`, "changed", 3)) });

    expect(card.shown).toEqual(["a.ts · 3 lines", "b.ts · 3 lines", "c.ts · 3 lines"]);
    expect(card.all).toHaveLength(4);
  });

  test("commits and more files end the list", () => {
    expect(withFacts({ commits: 2, more: 7 }).all.slice(-2)).toEqual(["2 commits not in the PR", "and 7 more"]);
    expect(withFacts({ commits: 1 }).all.at(-1)).toBe("1 commit not in the PR");
    // With no file, the commits line is what the box shows: never an empty box.
    expect(withFacts({ files: [], commits: 3 }).shown).toEqual(["3 commits not in the PR"]);
  });

  test("a PR head that is not known is said in the box (final review 2)", () => {
    const card = cleanUpCard({ ...QUESTION, evidence: `orders/List.tsx\n${linesJson.headNotKnown}`, cleanUp: { ...(QUESTION as Extract<StoredQuestion, { kind: "choice" }>).cleanUp!, more: 4 } } as StoredQuestion, ITEM)!;

    expect(card.all.slice(-2)).toEqual(["the PR's head is not known", "and 4 more"]);
    expect(card.shown).toContain("the PR's head is not known");
  });

  test("with no Item, the head names the Worker alone", () => {
    expect(cleanUpCard({ ...QUESTION, item: null } as StoredQuestion, undefined)!.head).toBe("QUESTION · gh-108");
  });

  test("a question without the block gives null", () => {
    const plain = structuredClone(QUESTION) as Extract<StoredQuestion, { kind: "choice" }>;
    delete plain.cleanUp;

    expect(cleanUpCard(plain, ITEM)).toBeNull();
    expect(cleanUpCard(questions["acme-demo-104-1"] as StoredQuestion, items["acme-demo-104"])).toBeNull();
  });
});
