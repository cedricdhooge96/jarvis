import { describe, expect, test } from "vitest";
import type { LaneFacts } from "../protocol/generated/LaneFacts";
import type { QuestionId } from "../protocol/generated/QuestionId";
import { askKind } from "./ask";
import { laneCard, laneCardBatch, laneResult, type LaneQuestion } from "./laneCard";

const HEAD = "a1b2c3d4e5f6a7b8c9d0a1b2c3d4e5f6a7b8c9d0";

const FACTS: LaneFacts = {
  rows: [
    { item: "acme-web-app-415", repo: "acme/web-app", n: 415, title: "Bump vite from 7.1 to 7.2", head: HEAD },
    { item: "acme-engine-core-233", repo: "acme/engine-core", n: 233, title: "Bump serde from 1.0.215 to 1.0.217", head: HEAD },
  ],
  line: "2 approvals with no text go to GitHub, in 2 repositories, each for the commit Jarvis read.",
};

/** The engine's `fixtures/samples/question-choice-lane.json`, as the store holds it. */
const question = (more: Partial<LaneQuestion> = {}): LaneQuestion => ({
  id: "b7-approve-1" as QuestionId,
  kind: "choice",
  item: null,
  question: "Approve 2 PRs in the fast lane?",
  recommended: null,
  evidence: "acme/web-app #415 Bump vite from 7.1 to 7.2\nacme/engine-core #233 Bump serde from 1.0.215 to 1.0.217",
  options: ["Back", "Confirm 2"],
  draft: null,
  lane: FACTS,
  askedAt: "2026-12-14T09:00:00.000Z",
  status: "open",
  ...more,
});

describe("the confirm card of APPROVE n (board R.7)", () => {
  test("the card lists every row with its full repository", () => {
    const card = laneCard(question(), "Reviews");
    expect(card.rows).toEqual(["acme/web-app #415 Bump vite from 7.1 to 7.2", "acme/engine-core #233 Bump serde from 1.0.215 to 1.0.217"]);
    expect(card.head).toBe("Approve 2? · Reviews");
    expect(card.title).toBe("Approve these 2 PRs?");
    expect(card.line).toBe(FACTS.line);
  });

  test("its confirm is the engine's own option", () => {
    expect(laneCard(question(), "Reviews").confirm).toBe("Confirm 2");
    expect(laneCard(question(), "Reviews").back).toBe("Back");
  });

  test("one row is one PR", () => {
    const one = question({ lane: { ...FACTS, rows: FACTS.rows.slice(0, 1) }, options: ["Back", "Confirm 1"] });
    expect(laneCard(one, "Reviews").title).toBe("Approve this PR?");
  });

  test("a card is a lane card by its id, a choice of no Item", () => {
    expect(laneCardBatch(question())).toBe("b7");
    expect(laneCardBatch({ ...question(), id: "run-approve-3" as QuestionId })).toBe("run");
    expect(laneCardBatch({ ...question(), id: "b7-1" as QuestionId })).toBeNull();
    expect(laneCardBatch({ ...question(), item: "acme-web-app-415" })).toBeNull();
    expect(laneCardBatch({ id: "b7-approve-1" as QuestionId, kind: "confirm", item: null })).toBeNull();
  });

  test("the card is gold, as a review", () => {
    expect(askKind(question())).toBe("review");
  });

  test("the result is the newest lane card's of the batch", () => {
    const settled = question({ status: "answered", lane: { ...FACTS, result: "1 approved, 1 failed" } });
    const older = question({ id: "b7-approve-0" as QuestionId, askedAt: "2026-12-14T08:00:00.000Z", status: "answered", lane: { ...FACTS, result: "2 approved" } });
    expect(laneResult([older, settled], "b7")).toBe("1 approved, 1 failed.");
    expect(laneResult([older, settled], "b2")).toBeNull();
    // A newer card with no result yet: its round has not ended.
    expect(laneResult([settled, question({ id: "b7-approve-2" as QuestionId, askedAt: "2026-12-14T10:00:00.000Z" })], "b7")).toBeNull();
  });
});
