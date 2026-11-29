import { render, screen } from "@testing-library/react";
import { useState } from "react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { atWindow, PHONE_WINDOW, unmountAll } from "../test-support";
import { PickChips } from "./PickChips";

afterEach(unmountAll);

const OPTIONS = [{ text: "Yes", tag: "default" }, { text: "No limit" }, { text: "Ask me" }];

function Pick({ initial = 0, disabled = false }: { initial?: number; disabled?: boolean }) {
  const [value, setValue] = useState(initial);
  return <PickChips label="A limit of 50,000 rows?" options={OPTIONS} value={value} onValueChange={setValue} disabled={disabled} />;
}

test("PickChips is a radio group named by its question, one chip per answer, the default tagged and the picked one ticked", () => {
  render(<Pick />);

  const group = screen.getByRole("radiogroup", { name: "A limit of 50,000 rows?" });
  const chips = screen.getAllByRole("radio");
  expect(chips.map((chip) => chip.textContent)).toEqual(["Yes · default ✓", "No limit", "Ask me"]);
  // The tick is for the eye: the name says the answer and whether it is the default.
  expect(chips.map((chip) => [chip.getAttribute("aria-checked"), chip.tabIndex])).toEqual([["true", 0], ["false", -1], ["false", -1]]);
  expect(screen.getByRole("radio", { name: "Yes · default" })).toBe(chips[0]);
  expect(group.contains(chips[2]!)).toBe(true);
});

test("the picked chip is violet on its fill, the others muted; a press picks and the arrows move the pick", async () => {
  render(<Pick />);

  const [yes, no, ask] = screen.getAllByRole("radio");
  expect([getComputedStyle(yes!).color, getComputedStyle(yes!).backgroundColor, getComputedStyle(yes!).borderTopColor]).toEqual(["rgb(195, 155, 255)", "rgb(42, 31, 74)", "rgb(195, 155, 255)"]);
  expect([getComputedStyle(no!).color, getComputedStyle(no!).borderTopColor]).toEqual(["rgb(143, 166, 186)", "rgb(30, 58, 82)"]);

  await userEvent.click(no!);
  expect(no!.getAttribute("aria-checked")).toBe("true");
  expect(yes!.getAttribute("aria-checked")).toBe("false");
  no!.focus();
  await userEvent.keyboard("{ArrowRight}");
  expect([document.activeElement, ask!.getAttribute("aria-checked")]).toEqual([ask, "true"]);
  await userEvent.keyboard("{ArrowRight}");
  expect(yes!.getAttribute("aria-checked")).toBe("true");
});

test("a disabled group keeps its pick and takes no press", async () => {
  render(<Pick initial={1} disabled />);

  const chips = screen.getAllByRole("radio");
  expect(chips.every((chip) => (chip as HTMLButtonElement).disabled)).toBe(true);
  await userEvent.click(chips[0]!, { force: true });
  expect(chips[1]!.getAttribute("aria-checked")).toBe("true");
});

test("on a phone a chip is 44px tall at least", async () => {
  render(<Pick />);

  await atWindow(PHONE_WINDOW, () => {
    for (const chip of screen.getAllByRole("radio")) {
      expect(chip.getBoundingClientRect().height).toBeGreaterThanOrEqual(44);
    }
  });
});
