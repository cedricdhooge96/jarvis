import { render, screen } from "@testing-library/react";
import { useState } from "react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { atWindow, PHONE_WINDOW, unmountAll } from "../test-support";
import { TickChips } from "./TickChips";

afterEach(unmountAll);

function Harness({ presses }: { presses: [string, boolean][] }) {
  const [on, setOn] = useState<string[]>([]);
  return (
    <TickChips
      label="Machines for acme/api"
      action="tie-machine"
      chips={[
        { value: "Ubuntu", label: "Ubuntu", ticked: on.includes("Ubuntu") },
        { value: "build-box", label: "build-box", ticked: on.includes("build-box"), note: "no clone: Jarvis clones it when you tick" },
      ]}
      onToggle={(value, ticked) => {
        presses.push([value, ticked]);
        setOn((was) => (ticked ? [...was, value] : was.filter((each) => each !== value)));
      }}
    />
  );
}

test("each chip is a named check box with its note; a tick takes the accent's edge and says aria-checked", async () => {
  const presses: [string, boolean][] = [];
  render(<Harness presses={presses} />);
  const list = screen.getByRole("list", { name: "Machines for acme/api" });
  const box = screen.getByRole("checkbox", { name: /build-box/ });
  expect(box.dataset["action"]).toBe("tie-machine");
  expect(box.getAttribute("aria-checked")).toBe("false");
  expect(list.querySelector('[data-machine="build-box"]')?.textContent).toContain("no clone: Jarvis clones it when you tick");
  const chip = box.closest("label")!;
  const edge = getComputedStyle(chip).borderTopColor;
  await userEvent.click(box);
  expect(presses).toEqual([["build-box", true]]);
  expect(box.getAttribute("aria-checked")).toBe("true");
  expect(getComputedStyle(chip).borderTopColor).toBe("rgb(79, 216, 255)");
  expect(edge).not.toBe("rgb(79, 216, 255)");
});

test("on a phone a chip is a 44px touch target", async () => {
  render(<Harness presses={[]} />);
  await atWindow(PHONE_WINDOW, () => {
    expect(screen.getByRole("checkbox", { name: /Ubuntu/ }).closest("label")!.getBoundingClientRect().height).toBeGreaterThanOrEqual(44);
  });
});

test("words at the line's end follow the chips in the same list", () => {
  render(<TickChips label="Machines" chips={[{ value: "a", label: "a", ticked: true }]} onToggle={() => {}} end={<span data-testid="end">order: a</span>} />);
  const end = screen.getByTestId("end");
  expect(end.closest("ul")?.getAttribute("aria-label")).toBe("Machines");
  expect(getComputedStyle(end.parentElement!).marginLeft).not.toBe("0px");
});
