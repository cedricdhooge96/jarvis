import { describe, expect, test } from "vitest";
import type { Question } from "../protocol/generated/Question";
import type { QuestionId } from "../protocol/generated/QuestionId";
import workerJson from "../../../fixtures/samples/question-choice-worker.json";
import choiceJson from "../../../fixtures/samples/question-choice.json";
import approachesJson from "../../../fixtures/samples/question-choice-approaches.json";
import textJson from "../../../fixtures/samples/question-text.json";
import { questionCard } from "./questionCard";
import { canClarify } from "./questionColumn";
import type { StoredQuestion } from "./types";
import { isWorkersChoice } from "./workerChoice";

function stored(question: unknown, id = "acme-demo-15-1"): StoredQuestion {
  return { ...(question as Question), id: id as QuestionId, status: "open" } as StoredQuestion;
}

// Issue #62: a Worker's yes or no (or its own options) is a `choice` asked by the Worker, whose card offers Other.
describe("a Worker's choice", () => {
  const worker = stored(workerJson);

  test.each([
    ["a Worker's yes or no", worker, true],
    ["a rating's choice", stored(choiceJson), false],
    ["a Brainstorm session's approaches", stored(approachesJson), false],
    ["a Worker's free-text question", stored({ ...textJson, evidence: "asked by worker gh-101" }), false],
    ["a choice whose evidence only names a worker", stored({ ...workerJson, evidence: "asked by worker gh-15 twice" }), false],
    // Issue #79: what the Worker checked before it asked rides after its name.
    ["a Worker's yes or no with what it checked", stored({ ...workerJson, evidence: "asked by worker gh-15. Checked: git log origin/main" }), true],
  ])("%s: %s", (_, question, expected) => {
    expect(isWorkersChoice(question)).toBe(expected);
  });

  test("its card offers the free answer as the Other option, and no clarify", () => {
    const card = questionCard(worker);
    expect(card).toMatchObject({ kind: "choice", options: ["Yes", "No"], recommendedIndex: 0, allowsText: true, freeAnswer: "other" });
    expect("freeAnswer" in questionCard(stored(choiceJson))).toBe(false);
    expect(canClarify(worker)).toBe(false);
  });
});
