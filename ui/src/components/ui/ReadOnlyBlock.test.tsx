import { render, screen } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { ReadOnlyBlock } from "./ReadOnlyBlock";

afterEach(unmountAll);

test("a frame block shows its caption under a lock and its first lines, more opens the rest", async () => {
  render(<ReadOnlyBlock caption="Engine frame · read only" text={["1", "2", "3", "4", "5", "6", "7", "8"].join("\n")} lines={6} data-part="frame" />);
  const block = document.querySelector<HTMLElement>("[data-part=frame]")!;
  expect(block.querySelector("[data-part=block-caption]")?.textContent).toBe("Engine frame · read only");
  expect(block.querySelector("[data-part=block-caption] svg")).not.toBeNull();
  const words = block.querySelector<HTMLElement>("[data-part=block-text]")!;
  // Six lines show; the words are all there, the rest hidden by the fold.
  expect(Math.round(words.clientHeight / parseFloat(getComputedStyle(words).lineHeight))).toBe(6);
  await userEvent.click(await screen.findByRole("button", { name: "more" }));
  expect(Math.round(words.clientHeight / parseFloat(getComputedStyle(words).lineHeight))).toBe(8);
  expect(screen.getByRole("button", { name: "less" }).getAttribute("aria-expanded")).toBe("true");
});

test("one long paragraph folds by its visual lines, not its newlines (I6)", async () => {
  const long = Array.from({ length: 80 }, (_, at) => `word${at}`).join(" ");
  render(
    <div style={{ width: "200px" }}>
      <ReadOnlyBlock caption="Engine frame" text={long} lines={6} data-part="frame" />
    </div>,
  );
  const words = document.querySelector<HTMLElement>("[data-part=frame] [data-part=block-text]")!;
  const more = await screen.findByRole("button", { name: "more" });
  expect(words.scrollHeight).toBeGreaterThan(words.clientHeight);
  await userEvent.click(more);
  expect(words.scrollHeight).toBeLessThanOrEqual(words.clientHeight + 1);
  expect(screen.getByRole("button", { name: "less" })).toBeTruthy();
});

test("a text block is dashed, its words whole, with no toggle when they fit", () => {
  render(<ReadOnlyBlock look="text" text="Implement it." data-part="text" />);
  const block = document.querySelector<HTMLElement>("[data-part=text]")!;
  expect(getComputedStyle(block).borderStyle).toBe("dashed");
  expect(screen.queryByRole("button")).toBeNull();
});
