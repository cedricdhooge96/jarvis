import { describe, expect, test } from "vitest";
import splitJson from "../../../fixtures/samples/question-choice-split.json";
import disputeJson from "../../../fixtures/samples/question-choice-dispute.json";
import type { Question } from "../protocol/generated/Question";
import type { QuestionId } from "../protocol/generated/QuestionId";
import { splitCard } from "./splitCard";
import type { StoredQuestion } from "./types";

function stored(question: unknown, id: string): StoredQuestion {
  return { ...(question as Question), id: id as QuestionId, status: "open" } as StoredQuestion;
}

describe("the split card (issue #37)", () => {
  test("reads the sub-issue's title and the text it copies from the draft", () => {
    expect(splitCard(stored(splitJson, "split-acme-demo-15-1"))).toEqual({
      title: "Use a read-only key for the audit frame",
      body:
        "Part of #15\n\nYour part of #15, from a comment by @bob:\n\n- use a read-only key for the audit frame\n\n" +
        "#15 waits for acme/demo#31; this part is yours to start now.",
    });
  });

  test("any other choice is none, and so is one with no draft", () => {
    expect(splitCard(stored(splitJson, "acme-demo-15-1"))).toBeNull();
    expect(splitCard(stored(disputeJson, "dispute-acme-demo-15-1"))).toBeNull();
    expect(splitCard(stored({ ...splitJson, draft: null }, "split-acme-demo-15-1"))).toBeNull();
  });
});
