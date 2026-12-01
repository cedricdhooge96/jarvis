import { render, screen } from "@testing-library/react";
import { useState } from "react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { FoldToggle } from "./FoldToggle";

afterEach(unmountAll);

function Folding() {
  const [expanded, setExpanded] = useState(false);
  return (
    <>
      <FoldToggle
        expanded={expanded}
        onToggle={() => setExpanded((open) => !open)}
        label={expanded ? "Hide history" : "Show history"}
        controls="lines"
        data-action="toggle-history"
      />
      <ol id="lines" hidden={!expanded}>
        <li>09:28 PR #120 opened</li>
      </ol>
    </>
  );
}

test("FoldToggle is a named +/− box that says whether its part is open", async () => {
  render(<Folding />);
  const toggle = screen.getByRole("button", { name: "Show history" });
  const box = toggle.firstElementChild as HTMLElement;

  expect(toggle.getAttribute("type")).toBe("button");
  expect(toggle.getAttribute("aria-expanded")).toBe("false");
  expect(toggle.getAttribute("aria-controls")).toBe("lines");
  expect(toggle.dataset["action"]).toBe("toggle-history");
  expect(box.getAttribute("aria-hidden")).toBe("true");
  expect(box.textContent).toBe("+");
  // `.history-toggle`: a 44px hit area whose negative margins keep its row 24px tall, around the
  // 24px bordered mono box.
  const hit = getComputedStyle(toggle);
  expect([hit.width, hit.height, hit.marginTop, hit.marginRight]).toEqual(["44px", "44px", "-10px", "-10px"]);
  const look = getComputedStyle(box);
  expect([look.width, look.height, look.borderTopColor, look.fontSize]).toEqual(["24px", "24px", "rgb(30, 58, 82)", "16px"]);
  expect(look.fontFamily).toContain("Share Tech Mono");

  await userEvent.click(toggle);

  expect(toggle.getAttribute("aria-expanded")).toBe("true");
  expect(toggle.getAttribute("aria-label")).toBe("Hide history");
  expect(box.textContent).toBe("−");
  expect(document.activeElement).toBe(toggle);
});

test("the icon toggle shows its name as a tooltip under a hovering mouse (spec item 11)", async () => {
  render(<Folding />);
  const toggle = screen.getByRole("button", { name: "Show history" });
  // Beside it, untied: it says only the name.
  expect(toggle.hasAttribute("aria-describedby")).toBe(false);
  const tip = toggle.nextElementSibling as HTMLElement | null;
  expect(tip?.textContent).toBe("Show history");

  await userEvent.hover(toggle);
  expect(tip?.checkVisibility()).toBe(true);
});

function FoldingLink() {
  const [expanded, setExpanded] = useState(false);
  return (
    <>
      <FoldToggle.Link expanded={expanded} onToggle={() => setExpanded((open) => !open)} label={expanded ? "Hide the files" : "Show the files"} controls="files" />
      <p id="files" hidden={!expanded}>
        a.ts · 3 lines
      </p>
    </>
  );
}

test("FoldToggle.Link is a link's words that open and fold a part, in cyan mono capitals with no box", async () => {
  render(<FoldingLink />);
  const toggle = screen.getByRole("button", { name: "Show the files" });

  expect([toggle.getAttribute("aria-expanded"), toggle.getAttribute("aria-controls"), toggle.textContent]).toEqual(["false", "files", "Show the files"]);
  const look = getComputedStyle(toggle);
  expect([look.color, look.textTransform, look.fontFamily.includes("Share Tech Mono"), look.borderTopWidth, look.textDecorationLine]).toEqual([
    "rgb(79, 216, 255)",
    "uppercase",
    true,
    "0px",
    "none",
  ]);

  await userEvent.click(toggle);

  expect(toggle.getAttribute("aria-expanded")).toBe("true");
  expect(toggle.textContent).toBe("Hide the files");
  expect(screen.getByText("a.ts · 3 lines").checkVisibility()).toBe(true);
});

function FoldingChip() {
  const [expanded, setExpanded] = useState(false);
  return (
    <div style={{ display: "flex", width: "600px" }}>
      <p>Jarvis works on the PR</p>
      <FoldToggle.Chip expanded={expanded} onToggle={() => setExpanded((open) => !open)} label="2 fix rounds" controls="rounds" />
      <ol id="rounds" hidden={!expanded}>
        <li>round 1</li>
      </ol>
    </div>
  );
}

// Decision D9 U1 B (board U1-B): a chip at its line's end, "2 fix rounds ▾", that opens the list; open, it is tinted
// and its mark turns ▴. Its name is its words; the mark is hidden from a screen reader.
test("FoldToggle.Chip is a cyan chip at its line's end that opens and folds a part", async () => {
  render(<FoldingChip />);
  const toggle = screen.getByRole("button", { name: "2 fix rounds" });

  expect([toggle.getAttribute("aria-expanded"), toggle.getAttribute("aria-controls"), toggle.textContent]).toEqual(["false", "rounds", "2 fix rounds▾"]);
  const look = getComputedStyle(toggle);
  expect([look.color, look.borderTopColor, look.borderTopWidth, look.textTransform, look.fontFamily.includes("Share Tech Mono"), look.backgroundColor]).toEqual([
    "rgb(79, 216, 255)",
    "rgb(79, 216, 255)",
    "1px",
    "uppercase",
    true,
    "rgba(0, 0, 0, 0)",
  ]);
  expect(toggle.querySelector("[aria-hidden=true]")?.textContent).toBe("▾");
  // At its line's end: the space between the words and the chip is the line's, not the chip's.
  expect(Math.round(toggle.parentElement!.getBoundingClientRect().right - toggle.getBoundingClientRect().right)).toBe(0);

  await userEvent.click(toggle);

  expect(toggle.getAttribute("aria-expanded")).toBe("true");
  expect(toggle.querySelector("[aria-hidden=true]")?.textContent).toBe("▴");
  expect(getComputedStyle(toggle).backgroundColor).toBe("rgb(13, 42, 58)");
  expect(screen.getByText("round 1").checkVisibility()).toBe(true);
});

test("FoldToggle with a word shows it after its box, and keeps its label as its name (board 3.9's Details)", () => {
  render(<FoldToggle expanded={false} onToggle={() => undefined} label="Details of box" word="Details" controls="box-body" />);
  const toggle = screen.getByRole("button", { name: "Details of box" });
  expect(toggle.textContent).toBe("+Details");
  expect(getComputedStyle(toggle.lastElementChild!).textTransform).toBe("uppercase");
});

function Helping() {
  const [expanded, setExpanded] = useState(false);
  return (
    <>
      <FoldToggle.Help expanded={expanded} onToggle={() => setExpanded((open) => !open)} label="About Parts" controls="parts-help" />
      <p id="parts-help" hidden={!expanded}>
        A folder of a monorepo.
      </p>
    </>
  );
}

// Issue #6: help's toggle is the fold's box with a ? in it, named About <what>; cyan and tinted while its help is open.
test("FoldToggle.Help is a named ? box, in the accent and tinted while its help is open", async () => {
  render(<Helping />);
  const toggle = screen.getByRole("button", { name: "About Parts" });
  const box = toggle.firstElementChild as HTMLElement;

  expect([box.textContent, box.getAttribute("aria-hidden"), toggle.getAttribute("aria-expanded"), toggle.getAttribute("aria-controls")]).toEqual(["?", "true", "false", "parts-help"]);
  expect([toggle.getBoundingClientRect().width, box.getBoundingClientRect().width]).toEqual([44, 24]);
  const shut = getComputedStyle(box).backgroundColor;

  await userEvent.click(toggle);
  expect(toggle.getAttribute("aria-expanded")).toBe("true");
  expect(getComputedStyle(box).borderColor).toBe("rgb(79, 216, 255)");
  expect(getComputedStyle(box).backgroundColor).not.toBe(shut);
  // Icon-only, so its name is its tooltip too (spec item 11).
  expect((toggle.nextElementSibling as HTMLElement | null)?.textContent).toBe("About Parts");
});
