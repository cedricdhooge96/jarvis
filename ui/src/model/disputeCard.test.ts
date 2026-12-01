import { describe, expect, test } from "vitest";
import disputeJson from "../../../fixtures/samples/question-choice-dispute.json";
import failJson from "../../../fixtures/samples/question-choice-fail.json";
import type { Question } from "../protocol/generated/Question";
import type { QuestionId } from "../protocol/generated/QuestionId";
import { disputeCard, isDisputeCard } from "./disputeCard";
import { canClarify } from "./questionColumn";
import type { StoredQuestion } from "./types";

function stored(question: unknown, id: string): StoredQuestion {
  return { ...(question as Question), id: id as QuestionId, status: "open" } as StoredQuestion;
}

describe("the dispute card (issue #31)", () => {
  const dispute = stored(disputeJson, "dispute-acme-demo-15-1");

  test("reads the finding, the reviewer's words, who found it and the worker's reason", () => {
    expect(disputeCard(dispute)).toEqual({
      finding: "Important · CHANGELOG.md:12",
      says: "The entry belongs under 1.4.0, the version this change ships in.",
      foundBy: "claude",
      reason: "v1.4.0 is tagged: `git tag --list v1.4.0` prints it, so the entry goes under 1.5.0 (CHANGELOG.md:3).",
    });
    expect(isDisputeCard(dispute)).toBe(true);
  });

  test("a finding no reviewer is named for says none", () => {
    const none = stored({ ...disputeJson, dispute: { ...disputeJson.dispute, reviewers: [] } }, "dispute-acme-demo-15-2");
    expect(disputeCard(none)?.foundBy).toBeNull();
  });

  test("any other choice is none, and keeps its clarify", () => {
    const fail = stored({ ...failJson, item: "acme-demo-15" }, "fail-acme-demo-15-1");
    const plain = stored({ ...disputeJson, dispute: undefined }, "acme-demo-15-1");
    expect(disputeCard(fail)).toBeNull();
    expect(isDisputeCard(plain)).toBe(false);
    expect(canClarify(plain)).toBe(true);
    // The engine refuses a clarify on a dispute card: its free answer is the user's ruling.
    expect(canClarify(dispute)).toBe(false);
  });
});
