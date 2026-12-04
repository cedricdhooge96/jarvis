import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, test } from "vitest";
import "../index.css";
import type { CommandType } from "../protocol/generated/CommandType";
import type { ItemId } from "../protocol/generated/ItemId";
import type { Pr } from "../protocol/generated/Pr";
import { canMerge, prReadLine } from "../model/prActions";
import { PrActions, type PrActionsProps } from "./PrActions";
import { unmountAll } from "./test-support";

afterEach(unmountAll);

const NOW = Date.parse("2026-12-03T09:30:00Z");
const APPROVED: Pr = { number: 31, review: "APPROVED", gates: ["ok", "ok", "ok", "na"] };
const WAITING: Pr = { number: 31, review: "REVIEW_REQUIRED", gates: ["ok", "ok", "wait", "na"] };

function item(pr: Pr | null, prRead?: PrActionsProps["item"]["prRead"]): PrActionsProps["item"] {
  return { id: "acme-demo-15" as ItemId, class: "in-review", pr, ...(prRead ? { prRead } : {}) };
}

function mount(props: Partial<PrActionsProps> & Pick<PrActionsProps, "item">) {
  const sent: CommandType[] = [];
  render(<PrActions now={NOW} writable isQueued={() => false} onCommand={(type) => sent.push(type)} {...props} />);
  return sent;
}

// Issue #128: a PR Item's panel reads its PR again, merges it when GitHub reads it ready, and says when it last read it.
describe("PrActions", () => {
  test("Read the PR again sends readPr", () => {
    const sent = mount({ item: item(WAITING) });
    fireEvent.click(screen.getByRole("button", { name: "Read the PR again" }));
    expect(sent).toEqual(["readPr"]);
  });

  test("Merge shows only on an approved PR with no conflict and its checks passed, and sends mergePr", () => {
    mount({ item: item(WAITING) });
    expect(screen.queryByRole("button", { name: /^Merge/ })).toBeNull();
    unmountAll();
    const sent = mount({ item: item(APPROVED) });
    fireEvent.click(screen.getByRole("button", { name: "Merge #31" }));
    expect(sent).toEqual(["mergePr"]);
  });

  test("the last read's time and error show on the Item", () => {
    mount({ item: item(WAITING, { at: "2026-12-03T09:20:00.000Z", error: "HTTP 502" }) });
    const line = document.querySelector("[data-part=pr-read]");
    expect(line?.textContent).toMatch(/^PR read failed at \d\d:\d\d: HTTP 502$/);
  });

  test("an Item with no PR shows no PR actions", () => {
    mount({ item: item(null) });
    expect(document.querySelector("[data-part=pr-actions]")).toBeNull();
  });
});

describe("prActions model", () => {
  test("canMerge needs an approval, no conflict and green checks", () => {
    expect(canMerge(item(APPROVED))).toBe(true);
    expect(canMerge(item({ ...APPROVED, gates: ["conflict", "ok", "ok", "na"] }))).toBe(false);
    expect(canMerge(item({ ...APPROVED, gates: ["ok", "run", "ok", "na"] }))).toBe(false);
    expect(canMerge(item(WAITING))).toBe(false);
  });

  test("prReadLine says when, or that no read came yet", () => {
    expect(prReadLine(undefined, NOW)).toEqual({ text: "PR not read yet", failed: false });
    expect(prReadLine({ at: "2026-12-03T09:20:00.000Z" }, NOW).failed).toBe(false);
  });
});
