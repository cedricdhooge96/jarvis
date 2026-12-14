import { render, screen } from "@testing-library/react";
import { afterEach, describe, expect, test, vi } from "vitest";
import { userEvent } from "vitest/browser";
import "../index.css";
import type { BatchId } from "../protocol/generated/BatchId";
import type { ItemId } from "../protocol/generated/ItemId";
import type { QuestionId } from "../protocol/generated/QuestionId";
import { openCardsOn } from "../model/desk";
import { unmountAll } from "./test-support";
import { OpenCardsOn } from "./OpenCardsOn";

afterEach(unmountAll);

const REVIEWS = "b7" as BatchId;
const BATCHES = {
  b2: { name: "Sprint", beganAt: 1, state: "open" as const },
  b3: { name: "epic #40", beganAt: 2, state: "open" as const },
  b7: { name: "Reviews", beganAt: 3, state: "open" as const },
};
const ITEMS = new Map<ItemId, { batch?: BatchId }>([
  ["acme-demo-1" as ItemId, { batch: "b2" as BatchId }],
  ["acme-demo-2" as ItemId, { batch: "b2" as BatchId }],
  ["acme-demo-3" as ItemId, { batch: "b3" as BatchId }],
  ["acme-demo-4" as ItemId, {}],
  ["acme-api-482" as ItemId, { batch: REVIEWS }],
]);
const ask = (id: string, item: string | null, kind = "choice", status = "open") => ({ id: id as QuestionId, kind, item: item as ItemId | null, status });
const QUESTIONS = [
  ask("acme-demo-1-1", "acme-demo-1"),
  ask("acme-demo-2-1", "acme-demo-2"),
  ask("acme-demo-2-2", "acme-demo-2", "choice", "answered"),
  ask("acme-demo-3-1", "acme-demo-3"),
  ask("acme-demo-4-1", "acme-demo-4"),
  ask("review-acme-api-482-4f1c2a9b7e3d", "acme-api-482", "review"),
  ask("acme-api-482-merge-1", "acme-api-482"),
];

describe("openCardsOn", () => {
  test("names the other batches with open cards", () => {
    expect(openCardsOn(QUESTIONS, { items: ITEMS, batches: BATCHES, shown: REVIEWS, reviews: REVIEWS })).toEqual([
      { batch: "Sprint", value: "b2", count: 2 },
      { batch: "epic #40", value: "b3", count: 1 },
    ]);
  });

  test("under the Sprint chip it counts the Review cards", () => {
    expect(openCardsOn(QUESTIONS, { items: ITEMS, batches: BATCHES, shown: "b2", reviews: REVIEWS })).toEqual([{ batch: "Reviews", value: "b7", count: 1 }]);
    expect(openCardsOn(QUESTIONS.slice(0, 5), { items: ITEMS, batches: BATCHES, shown: "b2", reviews: REVIEWS })).toEqual([]);
  });
});

test("names the other batches with open cards, and a press selects the chip", async () => {
  const onSelect = vi.fn();
  render(<OpenCardsOn entries={openCardsOn(QUESTIONS, { items: ITEMS, batches: BATCHES, shown: REVIEWS, reviews: REVIEWS })} onSelect={onSelect} />);
  await userEvent.click(screen.getByRole("button", { name: "Open cards on: Sprint · 2" }));
  expect(onSelect).toHaveBeenCalledExactlyOnceWith("b2");
  expect(screen.getByRole("button", { name: "Open cards on: epic #40 · 1" })).toBeTruthy();
});

test("under the Sprint chip it counts the Review cards", () => {
  render(<OpenCardsOn entries={openCardsOn(QUESTIONS, { items: ITEMS, batches: BATCHES, shown: "b2", reviews: REVIEWS })} onSelect={() => {}} />);
  expect(screen.getByRole("button", { name: "Open cards on: Reviews · 1" })).toBeTruthy();
});

test("nothing shows with no open card elsewhere", () => {
  const { container } = render(<OpenCardsOn entries={[]} onSelect={() => {}} />);
  expect(container.textContent).toBe("");
});
