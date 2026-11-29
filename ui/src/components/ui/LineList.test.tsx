import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { LineList } from "./LineList";

afterEach(unmountAll);

const LINES = ["round 1: review comment by reviewer-a → fixed @ a1b2c3d", "round 2: check e2e failed → fixed @ d4e5f6a"];

test("LineList is board 6.4's fix rounds: a label over a mono box of lines, the list named by the label", () => {
  render(<LineList label="Fix rounds · 2" lines={LINES} data-part="fix-rounds" data-testid="rounds" />);
  const root = screen.getByTestId("rounds");
  const list = screen.getByRole("list", { name: "Fix rounds · 2" });

  expect(root.dataset["part"]).toBe("fix-rounds");
  expect(root.firstElementChild?.textContent).toBe("Fix rounds · 2");
  expect(list.tagName).toBe("OL");
  expect(screen.getAllByRole("listitem").map((line) => line.textContent)).toEqual(LINES);
  const box = getComputedStyle(list);
  // `.draft.mono`: a 1px edge, 12px in, the mono face at 12px, no list marks.
  expect([box.borderTopWidth, box.borderTopStyle, box.padding, box.fontSize, box.listStyleType]).toEqual(["1px", "solid", "12px", "12px", "none"]);
  expect(box.fontFamily).toMatch(/Mono/);
  expect(getComputedStyle(root).rowGap).toBe("4px");
});

test("LineList in the PR view spans every column of its grid", () => {
  render(
    <div style={{ display: "grid", gridTemplateColumns: "100px 100px" }}>
      <LineList label="Fix rounds · 1" lines={[LINES[0]!]} place="pr-view" data-testid="rounds" />
    </div>,
  );
  expect(getComputedStyle(screen.getByTestId("rounds")).gridColumn).toBe("1 / -1");
});
