import { render, screen, within } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { atWindow, PHONE_WINDOW, unmountAll } from "../test-support";
import { VerdictRows } from "./VerdictRows";

afterEach(unmountAll);

/** A colour of one of the tokens' text classes. */
function tone(name: string): string {
  const probe = document.body.appendChild(document.createElement("span"));
  probe.className = `text-${name}`;
  const color = getComputedStyle(probe).color;
  probe.remove();
  return color;
}

const ROWS = (
  <VerdictRows label="Preview of Feature">
    <VerdictRows.Row number="1" name="Read or create the issue" verdict="runs" why="" />
    <VerdictRows.Row number="3" name="Start" verdict="asksYou" why="you start it" />
    <VerdictRows.Row number="7a" name="Audit" own verdict="runs" why="" />
    <VerdictRows.Row number="10" name="Manual QA" verdict="skipped" why="no dev server" />
    <VerdictRows.Row number="5" name="Plan" verdict="dependsOn" why="depends on the rating: runs when the rating asks for a plan" />
  </VerdictRows>
);

test("VerdictRows is board 3.7's rows: number, name, a 96px chip in the verdict's colour, the reason muted", () => {
  render(ROWS);
  const list = screen.getByRole("list", { name: "Preview of Feature" });
  const rows = within(list).getAllByRole("listitem");

  expect(rows.map((row) => [row.querySelector("[data-part=number]")?.textContent, row.querySelector("[data-part=name]")?.textContent, row.querySelector("[data-part=verdict]")?.textContent])).toEqual([
    ["1", "Read or create the issue", "Will run"],
    ["3", "Start", "Will ask you"],
    ["7a", "Yours · Audit", "Will run"],
    ["10", "Manual QA", "Skipped"],
    ["5", "Plan", "Depends"],
  ]);
  const chip = (index: number) => rows[index]!.querySelector<HTMLElement>("[data-part=verdict]")!;
  // Board 0.1: colour says who acts. Jarvis runs it (cyan), the user (gold), nobody (neutral).
  expect([0, 1, 3, 4].map((index) => getComputedStyle(chip(index)).color)).toEqual([tone("accent"), tone("attention"), tone("fg-muted"), tone("fg-muted")]);
  // One width for every chip, its words on one line.
  expect([0, 1].map((index) => getComputedStyle(chip(index)).width)).toEqual(["112px", "112px"]);
  expect(chip(1).getBoundingClientRect().height).toBe(chip(0).getBoundingClientRect().height);
  // An own step's name is violet (board 3.7's `Yours · …` row).
  expect(getComputedStyle(rows[2]!.querySelector<HTMLElement>("[data-part=name]")!).color).toBe(tone("state-plan"));
  expect(rows[2]!.dataset["own"]).toBe("true");
  expect(rows[3]!.querySelector("[data-part=why]")?.textContent).toBe("no dev server");
  expect(getComputedStyle(rows[3]!.querySelector<HTMLElement>("[data-part=why]")!).color).toBe(tone("fg-muted"));
  // Each row under a 1px rule.
  expect(getComputedStyle(rows[1]!).borderTopWidth).toBe("1px");
});

test("on a phone a long reason goes under the name, nothing sticks out", async () => {
  await atWindow(PHONE_WINDOW, async () => {
    render(<div style={{ width: "358px" }}>{ROWS}</div>);
    const rows = screen.getAllByRole("listitem");
    for (const row of rows) {
      const box = row.getBoundingClientRect();
      for (const part of row.querySelectorAll<HTMLElement>("[data-part]")) {
        expect(part.getBoundingClientRect().right, part.textContent ?? "").toBeLessThanOrEqual(box.right + 0.5);
      }
    }
  });
});
