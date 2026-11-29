import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { PathText } from "./PathText";

afterEach(unmountAll);

/** The names of the path that lie on more than one line. */
function namesCut(element: Element): string[] {
  const text = element.textContent ?? "";
  return text
    .split("/")
    .filter(Boolean)
    .filter((name) => {
      const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
      for (let node = walker.nextNode(); node; node = walker.nextNode()) {
        const at = (node.textContent ?? "").indexOf(name);
        if (at >= 0) {
          const range = document.createRange();
          range.setStart(node, at);
          range.setEnd(node, at + name.length);
          return range.getClientRects().length > 1;
        }
      }
      return true;
    });
}

test("PathText is a folder in mono that breaks after a slash, never inside a name, and reads whole", () => {
  render(
    <div style={{ width: "180px", overflowWrap: "anywhere" }}>
      <PathText data-testid="path">~/Repositories/demonstration/.claude/worktrees/gh-15</PathText>
    </div>,
  );
  const path = screen.getByTestId("path");
  expect(path.textContent).toBe("~/Repositories/demonstration/.claude/worktrees/gh-15");
  expect(getComputedStyle(path).fontFamily).toContain("Share Tech Mono");
  expect(path.getClientRects().length).toBeGreaterThan(1);
  expect(namesCut(path)).toEqual([]);
});

test("PathText breaks a name only when it alone is wider than the line", () => {
  render(
    <div style={{ width: "60px" }}>
      <PathText data-testid="path">/averyveryverylongfoldername</PathText>
    </div>,
  );
  const path = screen.getByTestId("path");
  expect(path.getBoundingClientRect().width).toBeLessThanOrEqual(60);
});
