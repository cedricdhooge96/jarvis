import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { EntryList } from "./EntryList";
import { MonoChip } from "./MonoChip";

afterEach(unmountAll);

test("EntryList is a named list: each entry's words in the mono face, its chip at the row's end, an edge rule between rows", () => {
  render(
    <EntryList aria-label="Allowed commands">
      <EntryList.Item text="pnpm install" data-entry="pnpm install">
        <MonoChip.Source source="default">Default</MonoChip.Source>
      </EntryList.Item>
      <EntryList.Item text={`npm run ${"x".repeat(300)}`}>
        <MonoChip.Source source="set here">Set here</MonoChip.Source>
      </EntryList.Item>
    </EntryList>,
  );
  const list = screen.getByRole("list", { name: "Allowed commands" });
  const [first, second] = screen.getAllByRole("listitem");
  expect(first?.dataset["entry"]).toBe("pnpm install");
  expect(getComputedStyle(first!.firstElementChild!).fontFamily).toMatch(/mono/i);
  expect([getComputedStyle(first!).borderTopWidth, getComputedStyle(second!).borderTopWidth]).toEqual(["0px", "1px"]);
  // A chip sits after the words, and a long command breaks inside its row instead of widening the list.
  expect(first?.lastElementChild?.textContent).toBe("Default");
  expect(second!.getBoundingClientRect().right).toBeLessThanOrEqual(list.getBoundingClientRect().right + 0.5);
});

test("an entry to add leads with the accent's +, a sign the list does not read", () => {
  render(
    <EntryList aria-label="Aliases in your ssh config">
      <EntryList.Item text="build-box" sign="add" />
    </EntryList>,
  );
  const row = screen.getByRole("listitem");
  const sign = row.querySelector<HTMLElement>("[data-part=entry-sign]")!;
  expect(sign.textContent).toBe("+");
  expect(sign.getAttribute("aria-hidden")).toBe("true");
  expect(getComputedStyle(sign).color).toBe("rgb(79, 216, 255)");
  expect(row.querySelector("[data-part=entry-text]")?.textContent).toBe("build-box");
});
