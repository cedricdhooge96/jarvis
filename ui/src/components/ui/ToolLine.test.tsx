import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { atWindow, DESKTOP_WINDOW, PHONE_WINDOW, unmountAll } from "../test-support";
import { Button } from "./Button";
import { ToolLine } from "./ToolLine";

afterEach(unmountAll);

const GOLD = "rgb(242, 184, 75)";
const CYAN = "rgb(79, 216, 255)";
const RED = "rgb(255, 90, 102)";
const MUTED = "rgb(143, 166, 186)";

function rows() {
  return render(
    <ToolLine.List>
      <ToolLine tone="found" name="Claude Code 2.1.316" state="signed in" data-tool="claude" />
      <ToolLine tone="needs" name="GitHub" state="not signed in" data-tool="gh" actions={<Button>Sign in</Button>} />
      <ToolLine tone="running" name="git" state="installing…" data-tool="git">
        <ToolLine.Detail face="mono" data-testid="tail">
          Downloading…
        </ToolLine.Detail>
      </ToolLine>
      <ToolLine tone="failed" name="Claude Code" state="install failed: exit 1" data-tool="x" />
    </ToolLine.List>,
  );
}

const row = (tool: string) => document.querySelector<HTMLElement>(`[data-tool="${tool}"]`)!;
const stateOf = (tool: string) => row(tool).querySelector<HTMLElement>("[data-part=tool-state]")!;

test("colour says who acts: found muted with a ✓, needs gold with !, running cyan, failed red (board 0.1)", () => {
  rows();
  expect(getComputedStyle(stateOf("claude")).color).toBe(MUTED);
  expect(row("claude").querySelector("[data-mark]")!.getAttribute("data-mark")).toBe("ok");
  expect(getComputedStyle(stateOf("gh")).color).toBe(GOLD);
  expect(row("gh").querySelector("[data-mark]")!.getAttribute("data-mark")).toBe("warn");
  expect(getComputedStyle(stateOf("git")).color).toBe(CYAN);
  expect(getComputedStyle(stateOf("x")).color).toBe(RED);
  // A mark is never its colour alone: the word is read in its place.
  expect(row("gh").textContent).toContain("needs you");
});

test("only a running row's mark moves, and the name is bold", () => {
  rows();
  const moving = row("git").querySelector("[data-mark]")!.parentElement!;
  expect(moving.className).toContain("animate-state-fade");
  expect(moving.className).toContain("motion-reduce:animate-none");
  expect(row("claude").querySelector("[data-mark]")!.parentElement!.className).not.toContain("animate-");
  expect(getComputedStyle(screen.getByText("Claude Code 2.1.316")).fontWeight).toBe("600");
});

test("the detail box is indented to the name on a desktop, and a phone puts the words and buttons under the name", async () => {
  rows();
  const tail = screen.getByTestId("tail");
  const name = screen.getByText("git");
  await atWindow(DESKTOP_WINDOW, () => {
    expect(Math.abs(tail.getBoundingClientRect().left - name.getBoundingClientRect().left)).toBeLessThanOrEqual(1);
    expect(stateOf("gh").getBoundingClientRect().top).toBe(screen.getByText("GitHub").getBoundingClientRect().top);
  });
  await atWindow(PHONE_WINDOW, () => {
    expect(stateOf("gh").getBoundingClientRect().top).toBeGreaterThan(screen.getByText("GitHub").getBoundingClientRect().top);
    expect(Math.abs(stateOf("gh").getBoundingClientRect().left - screen.getByText("GitHub").getBoundingClientRect().left)).toBeLessThanOrEqual(1);
  });
});
