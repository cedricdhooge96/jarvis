import { render, screen } from "@testing-library/react";
import { useState } from "react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { HeadToggle } from "./HeadToggle";

afterEach(unmountAll);

function Composing() {
  const [expanded, setExpanded] = useState(false);
  return (
    <div className="flex min-h-6 items-center">
      <HeadToggle expanded={expanded} onToggle={() => setExpanded((open) => !open)} controls="composer" aria-label="Message gh-101" id="message-toggle">
        Message<span>&nbsp;gh-101</span>
      </HeadToggle>
      <div id="composer" hidden={!expanded} />
    </div>
  );
}

test("HeadToggle is a worded disclosure in a head row, named by its label", async () => {
  render(<Composing />);
  const toggle = screen.getByRole("button", { name: "Message gh-101" });
  const box = toggle.firstElementChild as HTMLElement;

  expect([toggle.getAttribute("type"), toggle.id, toggle.getAttribute("aria-controls")]).toEqual(["button", "message-toggle", "composer"]);
  expect(toggle.getAttribute("aria-expanded")).toBe("false");
  // The words are the box's (`.message-toggle-box`), not hidden from assistive technology.
  expect(box.textContent).toBe("Message gh-101");
  expect(box.hasAttribute("aria-hidden")).toBe(false);
  // `.message-toggle`: a 44px tall hit area whose negative margins keep its row 24px, around the
  // 24px bordered mono box.
  const hit = getComputedStyle(toggle);
  expect([hit.height, hit.marginTop, hit.marginRight, hit.marginBottom, hit.paddingLeft, hit.paddingRight]).toEqual([
    "44px",
    "-10px",
    "-4px",
    "-10px",
    "4px",
    "4px",
  ]);
  expect([hit.fontSize, hit.color, hit.whiteSpace]).toEqual(["12px", "rgb(79, 216, 255)", "nowrap"]);
  expect(hit.fontFamily).toContain("Share Tech Mono");
  expect(toggle.parentElement!.getBoundingClientRect().height).toBe(24);
  const look = getComputedStyle(box);
  expect([look.height, look.paddingLeft, look.borderTopColor, look.backgroundColor]).toEqual(["24px", "8px", "rgb(30, 58, 82)", "rgba(0, 0, 0, 0)"]);

  await userEvent.click(toggle);

  expect(toggle.getAttribute("aria-expanded")).toBe("true");
  // Open, the box takes the cyan border and tint.
  expect([getComputedStyle(box).borderTopColor, getComputedStyle(box).backgroundColor]).toEqual(["rgb(79, 216, 255)", "rgb(13, 42, 58)"]);
});

test("HeadToggle's focus ring is the box's", async () => {
  render(<Composing />);
  const toggle = screen.getByRole("button", { name: "Message gh-101" });

  await userEvent.tab();

  expect(document.activeElement).toBe(toggle);
  expect(getComputedStyle(toggle).outlineStyle).toBe("none");
  expect(getComputedStyle(toggle.firstElementChild!).outlineStyle).toBe("solid");
});

// Board 7.6's folded hive head: "OPEN ▾" in the caption's look, cyan, with no box.
test("a_caption_head_toggle_reads_in_the_captions_look", () => {
  render(
    <HeadToggle look="caption" expanded={false} onToggle={() => undefined} controls="hive" aria-label="Open the hive">
      Open ▾
    </HeadToggle>,
  );
  const toggle = screen.getByRole("button", { name: "Open the hive" });
  const words = getComputedStyle(toggle.firstElementChild!);
  expect([words.textTransform, words.borderTopWidth, words.color, words.fontSize]).toEqual(["uppercase", "0px", "rgb(79, 216, 255)", "12px"]);
  expect(getComputedStyle(toggle).height).toBe("44px");
});
