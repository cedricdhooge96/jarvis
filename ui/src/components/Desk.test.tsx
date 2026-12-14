import { render, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import { userEvent } from "vitest/browser";
import "../index.css";
import type { ItemId } from "../protocol/generated/ItemId";
import type { QuestionId } from "../protocol/generated/QuestionId";
import type { DeskRow, DeskView } from "../model/desk";
import { unmountAll } from "./test-support";
import { Desk } from "./Desk";

afterEach(unmountAll);

const laneRow = (n: number): DeskRow => ({
  id: `acme-web-app-${n}` as ItemId,
  title: `Bump ${n}`,
  place: `web-app #${n}`,
  line: "dependabot · Bump, lock file only · checks green · read by rule",
  hold: null,
  proposed: null,
  phoneLine: `web-app #${n} · dependabot · Bump, lock file only`,
  phoneHold: false,
  word: null,
  question: null,
  skip: true,
  outOfLane: true,
});

const heldRow = (n: number): DeskRow => ({
  ...laneRow(n),
  title: `Held ${n}`,
  line: "dependabot · ",
  hold: "Major-version bump.",
  proposed: "Proposed: approve",
  phoneLine: `web-app #${n} · Major-version bump`,
  phoneHold: true,
  word: { word: "REVIEW?", sub: null, look: "review" },
  question: `review-acme-web-app-${n}-4f1c2a9b7e3d` as QuestionId,
  outOfLane: false,
});

const VIEW: DeskView = { head: null, lane: [laneRow(1), laneRow(2)], approve: 2, laneCard: null, result: null, oneAtATime: [heldRow(3)], answered: [] };

function renderDesk(overrides: Partial<Parameters<typeof Desk>[0]> = {}) {
  const props = {
    view: VIEW,
    focused: null,
    writable: true,
    sending: () => false,
    onPressRow: vi.fn(),
    onOutOfLane: vi.fn(),
    onSkip: vi.fn(),
    onApprove: null,
    elsewhere: null,
    ...overrides,
  };
  render(<Desk {...props} />);
  return props;
}

test("space takes a row out of the lane", async () => {
  const props = renderDesk();
  const outs = screen.getAllByRole("button", { name: "Not in the lane" });
  outs[1]!.focus();
  await userEvent.keyboard(" ");
  expect(props.onOutOfLane).toHaveBeenCalledExactlyOnceWith("acme-web-app-2");
  expect(props.onSkip).not.toHaveBeenCalled();
});

test("not in the lane takes a row out", async () => {
  const props = renderDesk();
  await userEvent.click(screen.getAllByRole("button", { name: "Not in the lane" })[0]!);
  expect(props.onOutOfLane).toHaveBeenCalledExactlyOnceWith("acme-web-app-1");
});

test("arrows move between the rows", async () => {
  renderDesk();
  screen.getAllByRole("button", { name: "Not in the lane" })[0]!.focus();
  await userEvent.keyboard("{ArrowDown}");
  expect(document.activeElement).toBe(screen.getAllByRole("button", { name: "Not in the lane" })[1]);
  await userEvent.keyboard("{ArrowDown}");
  expect(document.activeElement).toBe(screen.getByRole("button", { name: "Show the card of web-app #3" }));
  await userEvent.keyboard("{ArrowUp}");
  expect(document.activeElement).toBe(screen.getAllByRole("button", { name: "Not in the lane" })[1]);
});

test("no letter key sends anything", async () => {
  const props = renderDesk();
  screen.getAllByRole("button", { name: "Not in the lane" })[0]!.focus();
  await userEvent.keyboard("asdfnqy");
  expect(props.onOutOfLane).not.toHaveBeenCalled();
  expect(props.onSkip).not.toHaveBeenCalled();
  expect(props.onPressRow).not.toHaveBeenCalled();
});

test("a row press focuses its card", async () => {
  const props = renderDesk();
  await userEvent.click(screen.getByRole("button", { name: "Show the card of web-app #3" }));
  expect(props.onPressRow).toHaveBeenCalledExactlyOnceWith(heldRow(3));
});

test("the row whose card shows is marked", () => {
  renderDesk({ focused: heldRow(3).question });
  expect(document.querySelector("[data-item=acme-web-app-3]")!.hasAttribute("data-focused")).toBe(true);
});

test("skip on a row sends the skip command", async () => {
  const props = renderDesk();
  await userEvent.click(screen.getAllByRole("button", { name: "Skip" })[2]!);
  expect(props.onSkip).toHaveBeenCalledExactlyOnceWith("acme-web-app-3");
});

test("approve n shows only with rows that ask you", () => {
  renderDesk({ onApprove: vi.fn() });
  expect((screen.getByRole("button", { name: "Approve 2" }) as HTMLButtonElement).disabled).toBe(false);
  unmountAll();
  renderDesk({ view: { ...VIEW, approve: 0 } });
  expect(screen.queryByRole("button", { name: /^Approve/ })).toBeNull();
});

test("approve n sends approveLane", async () => {
  const props = renderDesk({ onApprove: vi.fn() });
  await userEvent.click(screen.getByRole("button", { name: "Approve 2" }));
  expect(props.onApprove).toHaveBeenCalledOnce();
});

test("approve n is pressed while its confirm card is open", () => {
  renderDesk({ onApprove: vi.fn(), view: { ...VIEW, laneCard: "b7-approve-1" as QuestionId } });
  expect(screen.getByRole("button", { name: "Approve 2" }).getAttribute("aria-pressed")).toBe("true");
});

test("the lane's line says the set waits while its card is open", () => {
  renderDesk({ view: { ...VIEW, laneCard: "b7-approve-1" as QuestionId, result: "5 approved, 2 failed." } });
  expect(screen.getByText("The set waits on the confirm card.")).toBeTruthy();
  expect(screen.queryByText("5 approved, 2 failed.")).toBeNull();
});

test("the lane's line says the last confirm's result", () => {
  renderDesk({ view: { ...VIEW, result: "5 approved, 2 failed." } });
  expect(screen.getByText("5 approved, 2 failed.")).toBeTruthy();
});

test("the head shows while reads run", () => {
  renderDesk({ view: { ...VIEW, head: "Reading 2 of 3" } });
  expect(screen.getAllByText("Reading 2 of 3").length).toBeGreaterThan(0);
});

test("after your answer is folded until its line is pressed", async () => {
  const answered = { ...heldRow(4), title: "Answered 4", hold: null, proposed: null, word: { word: "MERGE?" as const, sub: null, look: "merge" as const }, question: null };
  renderDesk({ view: { ...VIEW, answered: [answered] } });
  const fold = screen.getByRole("button", { name: /After your answer · 1/ });
  expect(fold.getAttribute("aria-expanded")).toBe("false");
  expect(screen.queryByText("Answered 4")).toBeNull();
  await userEvent.click(fold);
  expect(screen.getByText("Answered 4")).toBeTruthy();
});

test("space on a lane row's Skip sends skip, not out of the lane", async () => {
  const props = renderDesk();
  const skip = document.querySelector<HTMLElement>("[data-item=acme-web-app-1] [data-action=desk-skip]")!;
  skip.focus();
  await userEvent.keyboard(" ");
  expect(props.onSkip).toHaveBeenCalledExactlyOnceWith("acme-web-app-1");
  expect(props.onOutOfLane).not.toHaveBeenCalled();
});

test("the arrows pass a row with no control", async () => {
  const merged = { ...heldRow(4), title: "Merged 4", hold: null, proposed: null, word: { word: "MERGED" as const, sub: null, look: "merged" as const }, question: null, skip: false };
  const after = { ...heldRow(5), title: "Waiting 5", hold: null, proposed: null, word: { word: "WAITING FOR" as const, sub: "CI", look: "others" as const }, question: null };
  renderDesk({ view: { ...VIEW, oneAtATime: [merged, after] } });
  const lastLane = screen.getAllByRole("button", { name: "Not in the lane" })[1]!;
  lastLane.focus();
  await userEvent.keyboard("{ArrowDown}");
  expect(document.activeElement).toBe(document.querySelector("[data-item=acme-web-app-5] button"));
  await userEvent.keyboard("{ArrowUp}");
  expect(document.activeElement).toBe(lastLane);
});
