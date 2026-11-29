import { render, screen } from "@testing-library/react";
import { useState } from "react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { ToggleChips } from "./ToggleChips";

afterEach(unmountAll);

const OPTIONS = [
  { value: "critical", label: "Critical" },
  { value: "important", label: "Important" },
  { value: "minor", label: "Minor" },
];

function Chips({ tone = "live", disabled = false }: { tone?: "live" | "staged"; disabled?: boolean }) {
  const [on, setOn] = useState<readonly string[]>(["critical", "important"]);
  return (
    <ToggleChips
      label="Blocks on"
      options={OPTIONS}
      values={on}
      tone={tone}
      disabled={disabled}
      onToggle={(value, next) => setOn((now) => (next ? [...now, value] : now.filter((each) => each !== value)))}
    />
  );
}

test("ToggleChips is a group named by its label, a pressed chip for each value that is on, ticked", () => {
  render(<Chips />);

  const group = screen.getByRole("group", { name: "Blocks on" });
  const chips = screen.getAllByRole("button");
  expect(group.contains(chips[0]!)).toBe(true);
  expect(chips.map((chip) => [chip.textContent, chip.getAttribute("aria-pressed")])).toEqual([
    ["Critical ✓", "true"],
    ["Important ✓", "true"],
    ["Minor", "false"],
  ]);
  // The tick is for the eye: the name is the word.
  expect(screen.getByRole("button", { name: "Critical" })).toBe(chips[0]);
});

test("a press turns a chip on or off and says which way", async () => {
  render(<Chips />);

  await userEvent.click(screen.getByRole("button", { name: "Minor" }));
  expect(screen.getByRole("button", { name: "Minor" }).getAttribute("aria-pressed")).toBe("true");
  await userEvent.click(screen.getByRole("button", { name: "Critical" }));
  expect(screen.getByRole("button", { name: "Critical" }).getAttribute("aria-pressed")).toBe("false");
});

test("an on chip is green, an off chip muted; staged, the on chip is gold", () => {
  const { rerender } = render(<Chips />);
  const [critical, , minor] = screen.getAllByRole("button");
  expect([getComputedStyle(critical!).color, getComputedStyle(critical!).borderTopColor]).toEqual(["rgb(91, 227, 154)", "rgb(91, 227, 154)"]);
  expect([getComputedStyle(minor!).color, getComputedStyle(minor!).borderTopColor]).toEqual(["rgb(143, 166, 186)", "rgb(30, 58, 82)"]);

  rerender(<Chips tone="staged" />);
  expect(getComputedStyle(screen.getAllByRole("button")[0]!).color).toBe("rgb(242, 184, 75)");
});

test("a disabled group shows its values, each chip disabled", () => {
  render(<Chips disabled />);

  expect(screen.getAllByRole("button").map((chip) => [chip.getAttribute("aria-pressed"), (chip as HTMLButtonElement).disabled])).toEqual([
    ["true", true],
    ["true", true],
    ["false", true],
  ]);
});
