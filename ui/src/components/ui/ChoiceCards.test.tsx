import { render, screen, within } from "@testing-library/react";
import { useState } from "react";
import { page, userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { ChoiceCards } from "./ChoiceCards";

afterEach(unmountAll);

const OPTIONS = [
  { value: "epic", title: "Epic, start to end", detail: "Every sub-issue; the epic closes last" },
  { value: "label", title: "Label or milestone", detail: "Open issues with a label or milestone" },
  { value: "list", title: "Hand-picked", detail: "A list of issues" },
] as const;

type Value = (typeof OPTIONS)[number]["value"];

function Picker({ initial = "epic" }: { initial?: Value }) {
  const [value, setValue] = useState<Value>(initial);
  return <ChoiceCards<Value> label="Source" value={value} options={OPTIONS} onValueChange={setValue} data-part="cards" />;
}

test("a radio group of cards under its caption, two abreast; a press or an arrow key moves the check", async () => {
  render(<Picker />);
  const group = screen.getByRole("radiogroup", { name: "Source" });
  expect(group.dataset["part"]).toBe("cards");
  const cards = within(group).getAllByRole("radio");
  expect(cards.map((card) => [card.textContent, card.getAttribute("aria-checked"), card.tabIndex])).toEqual([
    ["Epic, start to endEvery sub-issue; the epic closes last", "true", 0],
    ["Label or milestoneOpen issues with a label or milestone", "false", -1],
    ["Hand-pickedA list of issues", "false", -1],
  ]);
  expect(cards[0]!.getBoundingClientRect().top).toBe(cards[1]!.getBoundingClientRect().top);
  expect(cards[2]!.getBoundingClientRect().left).toBe(cards[0]!.getBoundingClientRect().left);
  // Inside a form a card never submits.
  expect(cards[0]!.getAttribute("type")).toBe("button");

  await userEvent.click(cards[2]!);
  expect(cards[2]!.getAttribute("aria-checked")).toBe("true");
  await userEvent.keyboard("{ArrowRight}");
  expect([cards[0]!.getAttribute("aria-checked"), document.activeElement]).toEqual(["true", cards[0]]);
  expect(cards[0]!.matches(":focus-visible")).toBe(true);
  expect(getComputedStyle(cards[0]!).outlineStyle).toBe("solid");
});

test("the checked card keeps its cyan edge under the pointer; its title is the accent's capitals; 44px tall on a phone", async () => {
  render(<Picker />);
  const [picked, other] = screen.getAllByRole("radio");
  await userEvent.hover(picked!);
  expect(getComputedStyle(picked!).borderColor).toBe("rgb(79, 216, 255)");
  await userEvent.hover(other!);
  expect(getComputedStyle(other!).borderColor).toBe("rgb(42, 143, 176)");
  const title = picked!.firstElementChild!;
  expect([getComputedStyle(title).color, getComputedStyle(title).textTransform]).toEqual(["rgb(79, 216, 255)", "uppercase"]);
  const size = [window.innerWidth, window.innerHeight] as const;
  try {
    await page.viewport(390, 844);
    expect(other!.getBoundingClientRect().height).toBeGreaterThanOrEqual(44);
  } finally {
    await page.viewport(...size);
  }
});

test("a caller passes no classes", () => {
  // @ts-expect-error -- a caller passes no classes.
  void (<ChoiceCards label="Source" value="epic" options={OPTIONS} onValueChange={() => {}} className="text-danger" />);
});
