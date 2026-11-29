import { describe, expect, test } from "vitest";
import { notificationTarget } from "./notificationClick";

/* What a click on a Question's notification opens (spec item 4, Review Focus 2). */

const ITEM = { id: "acme-demo-101" };
const open = (id: string, item: string | null) => ({ id, item, status: "open" as const });

describe("notificationTarget", () => {
  test("a click before the first snapshot waits for it", () => {
    expect(notificationTarget("acme-demo-101-1", null)).toEqual({ kind: "wait" });
  });

  test("an open Question of an Item on the board selects that Item", () => {
    expect(notificationTarget("acme-demo-101-1", { items: [ITEM], questions: [open("acme-demo-101-1", "acme-demo-101")] })).toEqual({
      kind: "open",
      item: "acme-demo-101",
      question: "acme-demo-101-1",
    });
  });

  test("a Question that waits on a clarify is still open", () => {
    const waiting = { ...open("acme-demo-101-1", "acme-demo-101"), status: "waiting" as const };
    expect(notificationTarget("acme-demo-101-1", { items: [ITEM], questions: [waiting] }).kind).toBe("open");
  });

  test("a Question of no Item on the board (the gate) selects nothing and still opens its card", () => {
    expect(notificationTarget("run-1", { items: [ITEM], questions: [open("run-1", null)] })).toEqual({ kind: "open", item: null, question: "run-1" });
    expect(notificationTarget("acme-demo-9-1", { items: [ITEM], questions: [open("acme-demo-9-1", "acme-demo-9")] })).toEqual({
      kind: "open",
      item: null,
      question: "acme-demo-9-1",
    });
  });

  test("a Question answered meanwhile, dismissed, or no longer in the state is gone", () => {
    const answered = { ...open("acme-demo-101-1", "acme-demo-101"), status: "answered" as const };
    const dismissed = { ...open("acme-demo-101-1", "acme-demo-101"), status: "dismissed" as const };
    expect(notificationTarget("acme-demo-101-1", { items: [ITEM], questions: [answered] })).toEqual({ kind: "gone" });
    expect(notificationTarget("acme-demo-101-1", { items: [ITEM], questions: [dismissed] })).toEqual({ kind: "gone" });
    expect(notificationTarget("acme-demo-101-1", { items: [ITEM], questions: [] })).toEqual({ kind: "gone" });
  });
});
