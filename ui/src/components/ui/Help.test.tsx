import { render, screen } from "@testing-library/react";
import { page, userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { useHelp } from "./Help";

afterEach(unmountAll);

const WORDS = "A folder of a monorepo with checks of its own.";

function Helped({ words }: { words: string | undefined }) {
  const help = useHelp("Parts", words);
  return (
    <div>
      <span>Parts</span>
      {help.toggle}
      {help.text}
    </div>
  );
}

// Issue #6: help that works on a computer and a phone opens on a press (a click, a tap, Enter or Space), never on a hover
// alone, and its words then sit in the page under what it explains, so a tooltip is never their only home.
test("useHelp gives a ? toggle named About <what> that opens and folds its words in the page", async () => {
  render(<Helped words={WORDS} />);
  const toggle = screen.getByRole("button", { name: "About Parts" });
  const text = document.querySelector<HTMLElement>("[data-part=help]")!;

  expect(toggle.getAttribute("aria-expanded")).toBe("false");
  expect(toggle.getAttribute("aria-controls")).toBe(text.id);
  expect(text.textContent).toBe(WORDS);
  expect(text.checkVisibility()).toBe(false);

  await userEvent.click(toggle);
  expect([toggle.getAttribute("aria-expanded"), text.checkVisibility()]).toEqual(["true", true]);
  await userEvent.click(toggle);
  expect([toggle.getAttribute("aria-expanded"), text.checkVisibility()]).toEqual(["false", false]);

  // The keyboard opens it too.
  toggle.focus();
  await userEvent.keyboard("{Enter}");
  expect(text.checkVisibility()).toBe(true);
  await userEvent.keyboard(" ");
  expect(text.checkVisibility()).toBe(false);
});

test("on a phone a tap opens the help, and its toggle is a 44px target", async () => {
  const size = [window.innerWidth, window.innerHeight] as const;
  try {
    await page.viewport(390, 844);
    render(<Helped words={WORDS} />);
    const toggle = screen.getByRole("button", { name: "About Parts" });
    const box = toggle.getBoundingClientRect();
    expect([box.width, box.height]).toEqual([44, 44]);
    await userEvent.click(toggle);
    expect(document.querySelector<HTMLElement>("[data-part=help]")!.checkVisibility()).toBe(true);
  } finally {
    await page.viewport(...size);
  }
});

test("with no words there is no toggle and no text", () => {
  render(<Helped words={undefined} />);
  expect(screen.queryByRole("button")).toBeNull();
  expect(document.querySelector("[data-part=help]")).toBeNull();
});
