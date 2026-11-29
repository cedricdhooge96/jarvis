import { describe, expect, test, vi } from "vitest";
import { createQuestionAlert } from "./alert";

describe("the question alert", () => {
  test("it says nothing until Questions are announced", () => {
    expect(createQuestionAlert().getSnapshot()).toBe(0);
  });

  test("announced Questions add up until the viewer dismisses them", () => {
    const alert = createQuestionAlert();
    const listener = vi.fn();
    alert.subscribe(listener);

    alert.note([{ kind: "card-entered", questionId: "q1" }, { kind: "questions-announced", count: 1 }], 1);
    alert.note([{ kind: "questions-announced", count: 2 }], 3);
    expect(alert.getSnapshot()).toBe(3);
    expect(listener).toHaveBeenCalledTimes(2);

    alert.dismiss();
    expect(alert.getSnapshot()).toBe(0);
    expect(listener).toHaveBeenCalledTimes(3);
  });

  test("it never counts more than the Questions still open, so answered ones drop out", () => {
    const alert = createQuestionAlert();
    alert.note([{ kind: "questions-announced", count: 3 }], 3);

    alert.note([{ kind: "card-folded", questionId: "q1" }], 2);
    expect(alert.getSnapshot()).toBe(2);
    alert.note([{ kind: "card-folded", questionId: "q2" }, { kind: "card-folded", questionId: "q3" }], 0);
    expect(alert.getSnapshot()).toBe(0);
  });

  test("Questions announced while others stay open count only the new ones", () => {
    const alert = createQuestionAlert();
    alert.note([{ kind: "questions-announced", count: 1 }], 5);
    expect(alert.getSnapshot()).toBe(1);
  });

  test("a batch with no new Question changes nothing and tells no one", () => {
    const alert = createQuestionAlert();
    const listener = vi.fn();
    alert.subscribe(listener);
    alert.note([{ kind: "cell-flipped", itemId: "i1", word: "WORKING" }, { kind: "went-offline" }], 4);
    alert.dismiss();
    expect(listener).not.toHaveBeenCalled();
  });
});
