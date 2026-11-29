import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { DiffLines } from "./DiffLines";

afterEach(unmountAll);

const LINES = [
  { mark: "added", text: "Command · pnpm audit --prod after Implement" },
  { mark: "changed", text: "Review: fix rounds 2 → 3" },
  { mark: "removed", text: "Label 'docs' → Docs only" },
] as const;

test("DiffLines is board 3.8's difference box: each line its mark, + green, ~ gold, − red, in the .draft.mono box", () => {
  render(<DiffLines label="3 differences" lines={LINES} data-testid="diff" />);
  const list = screen.getByRole("list", { name: "3 differences" });
  const items = screen.getAllByRole("listitem");

  expect(list.tagName).toBe("UL");
  expect(screen.getByTestId("diff")).toBe(list);
  // The sign, then (for a screen reader only) its word, then the line's words.
  expect(items.map((item) => item.textContent)).toEqual(["+added: Command · pnpm audit --prod after Implement", "~changed: Review: fix rounds 2 → 3", "−removed: Label 'docs' → Docs only"]);
  expect(items.map((item) => item.dataset["mark"])).toEqual(["added", "changed", "removed"]);
  const marks = items.map((item) => item.querySelector<HTMLElement>("[data-part=mark]")!);
  const tone = (name: string) => {
    const probe = document.body.appendChild(document.createElement("span"));
    probe.className = `text-${name}`;
    const color = getComputedStyle(probe).color;
    probe.remove();
    return color;
  };
  expect(marks.map((mark) => getComputedStyle(mark).color)).toEqual([tone("success"), tone("attention"), tone("danger")]);
  // A screen reader hears the mark's word, not the sign.
  expect(marks.map((mark) => mark.getAttribute("aria-hidden"))).toEqual(["true", "true", "true"]);
  expect(items[0]!.querySelector(".sr-only")?.textContent).toBe("added: ");
  const box = getComputedStyle(list);
  expect([box.borderTopWidth, box.padding, box.fontSize, box.listStyleType]).toEqual(["1px", "12px", "12px", "none"]);
  expect(box.fontFamily).toMatch(/Mono/);
});

test("DiffLines with no lines says so in its box", () => {
  render(<DiffLines label="Changes" lines={[]} empty="No change from the default." />);
  expect(screen.getByRole("list", { name: "Changes" }).textContent).toBe("No change from the default.");
});
