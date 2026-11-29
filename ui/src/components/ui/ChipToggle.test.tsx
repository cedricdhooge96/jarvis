import { render, screen } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test, vi } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { ChipToggle } from "./ChipToggle";

afterEach(unmountAll);

test("ChipToggle is board 6.3's chip as a fold: its words its name, ▾ folded and ▴ open, green once done", async () => {
  const onToggle = vi.fn();
  render(
    <>
      <ChipToggle tone="live" label="iteration 12 · 2/6" expanded={false} controls="menu-run" onToggle={onToggle} />
      <ChipToggle tone="done" label="epic #40 · 9/9 · done" expanded controls="report-b2" onToggle={() => {}} />
    </>,
  );
  const live = screen.getByRole("button", { name: "iteration 12 · 2/6" });
  const done = screen.getByRole("button", { name: "epic #40 · 9/9 · done" });
  expect(live).toHaveAttribute("aria-expanded", "false");
  expect(live).toHaveAttribute("aria-controls", "menu-run");
  expect(live).toHaveTextContent("iteration 12 · 2/6▾");
  expect(done).toHaveTextContent("epic #40 · 9/9 · done▴");
  const look = (element: HTMLElement) => {
    const style = getComputedStyle(element);
    return [style.borderTopColor, style.color, style.backgroundColor, style.textTransform];
  };
  // `.chip.n`: muted words on the line's edge; `.chip.ok` on the success ground (board 6.3).
  expect(look(live)).toEqual(["rgb(30, 58, 82)", "rgb(143, 166, 186)", "rgba(0, 0, 0, 0)", "uppercase"]);
  expect(look(done)).toEqual(["rgb(91, 227, 154)", "rgb(91, 227, 154)", "rgb(12, 31, 22)", "uppercase"]);
  await userEvent.click(live);
  expect(onToggle).toHaveBeenCalledOnce();
});
