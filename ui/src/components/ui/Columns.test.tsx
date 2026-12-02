import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { Columns } from "./Columns";

afterEach(unmountAll);

/** The distinct left edges of the blocks: one per column. */
function columnsOf(grid: HTMLElement): number {
  return new Set([...grid.children].map((block) => Math.round(block.getBoundingClientRect().left))).size;
}

/** Columns in a box `width` px wide: a section's content on a phone, at 1440, 2560 and 3440 beside the rail. */
function at(width: number, look?: "blocks" | "rows"): HTMLElement {
  render(
    <div style={{ width }}>
      <Columns data-testid="columns" {...(look === undefined ? {} : { look })}>
        {Array.from({ length: 6 }, (_, index) => (
          <section key={index} aria-label={`Block ${index + 1}`}>
            {`Block ${index + 1}`}
          </section>
        ))}
      </Columns>
    </div>,
  );
  return screen.getByTestId("columns");
}

// Issue #60: a Settings section adds columns as the width grows, up to ultra-wide: one on a phone, two at 1440, three
// or more at 2560 and 3440; a block never gets wider than its box.
test("Columns adds a column as the width grows: one on a phone, two at 1440, three or more at 2560 and 3440", () => {
  const counts = [358, 1100, 2220, 3100].map((width) => {
    const grid = at(width);
    const count = columnsOf(grid);
    expect([...grid.children].every((block) => block.getBoundingClientRect().width <= width)).toBe(true);
    unmountAll();
    return count;
  });

  expect(counts[0]).toBe(1);
  expect(counts[1]).toBe(2);
  expect(counts[2]).toBeGreaterThanOrEqual(3);
  expect(counts[3]).toBeGreaterThan(counts[2]!);
});

test("each block keeps its own height: a long list does not stretch the blocks beside it", () => {
  render(
    <div style={{ width: 1100 }}>
      <Columns>
        <div data-testid="short">Short</div>
        <div data-testid="long" style={{ height: 600 }}>
          Long
        </div>
      </Columns>
    </div>,
  );
  expect(screen.getByTestId("short").getBoundingClientRect().height).toBeLessThan(100);
});

test("the rows look lays out rows (Changed's links) with no gap between the lines, columns side by side", () => {
  const grid = at(1100, "rows");
  expect(columnsOf(grid)).toBe(2);
  expect(getComputedStyle(grid).rowGap).toBe("0px");
});
