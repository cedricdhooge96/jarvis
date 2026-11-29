import { describe, expect, test } from "vitest";
import sample from "../../../fixtures/samples/question-design.json" with { type: "json" };
import approaches from "../../../fixtures/samples/question-choice-approaches.json" with { type: "json" };
import { designCard, designAnswered, isBrainstorm, isSessionChoice, ONE_AT_A_TIME, partsMadeNote } from "./brainstorm";
import type { StoredQuestion } from "./types";

/** The sample with no part made yet; `MADE` is the sample as it is (part 1 made as #41, Ruling R27). */
const DESIGN = { ...sample, id: "acme-demo-21-design", status: "open", made: [null, null, null] } as StoredQuestion & { kind: "design" };
const MADE = { ...sample, id: "acme-demo-21-design", status: "open" } as StoredQuestion & { kind: "design" };
const ITEM = { repo: "acme/demo", n: 21, title: "Faster exports" };
const line = (text: string) => ({ text, made: null });

describe("designCard (board 5.7)", () => {
  test("the_design_card_shows_five_fields_and_its_word_count", () => {
    const view = designCard(DESIGN, ITEM, "Brainstorm");
    expect(view.head).toBe("DESIGN · #21 · flow Brainstorm");
    expect(view.words).toBe("about 46 words");
    expect(view.title).toBe("Faster exports");
    expect(view.fields.map((field) => field.label)).toEqual(["Goal", "Approach", "Parts", "Not doing", "Open points"]);
    expect(view.fields[0]).toEqual({ label: "Goal", lines: [line("An export of 10,000 orders takes under 5 seconds.")] });
    // Parts: one entry per line.
    expect(view.fields[2]!.lines).toEqual([line("One migration"), line("The export endpoint"), line("A progress line on the button")]);
  });

  test("with no Item the title says what it asks", () => {
    expect(designCard(DESIGN, undefined, "Brainstorm").title).toBe("Approve this design?");
  });

  test("the next steps are the Question's `next`, each its answer (R15)", () => {
    expect(designCard(DESIGN, ITEM, "Brainstorm").next).toEqual([
      { words: "Make issues from this", answer: "Make issues" },
      { words: "Start a Feature flow", answer: "Start a Feature flow" },
    ]);
    expect(designAnswered("Start a Feature flow", DESIGN.next)).toBe("You approved it: Start a Feature flow");
    expect(designAnswered("Make issues", DESIGN.next)).toBe("You approved it and made issues from it");
    expect(designAnswered("Split the parts", DESIGN.next)).toBe("You asked for a change: Split the parts");
    expect(designAnswered(null, DESIGN.next)).toBeNull();
  });

  test("a made part is its issue (`made`, Ruling R27): only Make issues for the rest remains, no change and no Feature flow", () => {
    const view = designCard(MADE, ITEM, "Brainstorm");
    expect(view.fields[2]!.lines).toEqual([{ text: "One migration", made: { number: 41, url: "https://github.com/acme/demo/issues/41" } }, line("The export endpoint"), line("A progress line on the button")]);
    expect(view.partsMade).toBe(1);
    expect(view.next).toEqual([{ words: "Make the rest of the issues", answer: "Make issues" }]);
    expect(partsMadeNote(2)).toBe("2 issues are made from this design: make the rest, or stop the Item.");
    // A repository that is not on GitHub: the number, no link (as the REPORT card's).
    expect(designCard(MADE, { ...ITEM, repo: "tracker" }, "Brainstorm").fields[2]!.lines[0]!.made).toEqual({ number: 41, url: null });
    expect(designCard(DESIGN, ITEM, "Brainstorm").partsMade).toBe(0);
  });
});

describe("Brainstorm's question cards (board 5.7)", () => {
  test("an Item on a brainstorm flow is a Brainstorm Item", () => {
    expect(isBrainstorm({ kind: "brainstorm" })).toBe(true);
    expect(isBrainstorm({ kind: "research" })).toBe(false);
    expect(isBrainstorm(null)).toBe(false);
    expect(ONE_AT_A_TIME).toBe("One question at a time.");
  });

  test("the session's question and approaches cards are known by their worker, as the engine knows them (no clarify, R17)", () => {
    expect(isSessionChoice(approaches)).toBe(true);
    expect(isSessionChoice({ kind: "choice", evidence: "asked by worker gh-21" })).toBe(false);
    expect(isSessionChoice({ kind: "choice", evidence: "asked by worker gh-21-plan" })).toBe(false);
    expect(isSessionChoice({ kind: "confirm", evidence: "asked by worker gh-21-brainstorm" })).toBe(false);
  });
});
