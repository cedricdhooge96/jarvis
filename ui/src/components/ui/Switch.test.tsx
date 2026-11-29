import { render, screen } from "@testing-library/react";
import { useState } from "react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { Switch } from "./Switch";

afterEach(unmountAll);

function Harness({ disabled = false, onChange }: { disabled?: boolean; onChange?: (checked: boolean) => void }) {
  const [checked, setChecked] = useState(false);
  return (
    <Switch
      checked={checked}
      label="Copilot"
      detail="opus tier only"
      disabled={disabled}
      data-testid="toggle-copilot"
      onCheckedChange={(next) => {
        onChange?.(next);
        setChecked(next);
      }}
    />
  );
}

test("Switch toggles aria-checked and calls onCheckedChange", async () => {
  const changes: boolean[] = [];
  render(<Harness onChange={(checked) => changes.push(checked)} />);
  const toggle = screen.getByRole("switch", { name: "Copilot opus tier only" });
  expect([toggle.localName, toggle.getAttribute("type"), toggle.dataset["testid"]]).toEqual(["button", "button", "toggle-copilot"]);
  expect(toggle.getAttribute("aria-checked")).toBe("false");
  // `.switch`: the track (hidden from assistive technology), the label, then the detail.
  expect([...toggle.children].map((child) => [child.getAttribute("aria-hidden"), child.textContent])).toEqual([
    ["true", ""],
    [null, "Copilot"],
    [null, "opus tier only"],
  ]);
  const track = toggle.firstElementChild!;
  const off = getComputedStyle(track, "::after").left;

  await userEvent.click(toggle);
  expect([toggle.getAttribute("aria-checked"), changes]).toEqual(["true", [true]]);
  // On, the knob slides to the right and turns cyan; the track takes the cyan border and tint.
  expect([off, getComputedStyle(track, "::after").left]).toEqual(["2px", "18px"]);
  expect([getComputedStyle(track).borderColor, getComputedStyle(track, "::after").backgroundColor]).toEqual(["rgb(79, 216, 255)", "rgb(79, 216, 255)"]);
  await userEvent.click(toggle);
  expect([toggle.getAttribute("aria-checked"), changes]).toEqual(["false", [true, false]]);
});

test("a disabled Switch says nothing on a click and greys its label", async () => {
  const changes: boolean[] = [];
  render(<Harness disabled onChange={(checked) => changes.push(checked)} />);
  const toggle = screen.getByRole("switch", { name: /Copilot/ }) as HTMLButtonElement;

  await userEvent.click(toggle, { force: true });

  expect([toggle.disabled, changes, getComputedStyle(toggle.children[1]!).color]).toEqual([true, [], "rgb(143, 166, 186)"]);
});

test("a disabled Switch still shows whether it is on: its knob stays to the right, greyed", () => {
  render(
    <>
      <Switch checked disabled label="On" data-testid="on" onCheckedChange={() => undefined} />
      <Switch checked={false} disabled label="Off" data-testid="off" onCheckedChange={() => undefined} />
    </>,
  );
  const knob = (id: string) => getComputedStyle(screen.getByTestId(id).firstElementChild!, "::after").left;

  expect([knob("on"), knob("off")]).toEqual(["18px", "2px"]);
});

test("a Switch with no detail has no detail span and is named by its label alone", () => {
  render(<Switch checked={false} label="Leave out" onCheckedChange={() => {}} />);
  const toggle = screen.getByRole("switch", { name: "Leave out" });

  expect([...toggle.children].map((child) => child.textContent)).toEqual(["", "Leave out"]);
});

test("a staged Switch wears gold: its label and its track's edge, until it is applied", () => {
  render(
    <>
      <Switch checked label="On" tone="staged" data-testid="staged" onCheckedChange={() => undefined} />
      <Switch checked label="On" data-testid="live" onCheckedChange={() => undefined} />
    </>,
  );
  const look = (id: string) => {
    const toggle = screen.getByTestId(id);
    return [getComputedStyle(toggle.children[1]!).color, getComputedStyle(toggle.firstElementChild!).borderTopColor];
  };
  expect(look("staged")).toEqual(["rgb(242, 184, 75)", "rgb(242, 184, 75)"]);
  expect(look("live")).not.toContain("rgb(242, 184, 75)");
});

test("Switch.Bare is the track alone, named by its aria-label, a 44px touch target", async () => {
  const changes: boolean[] = [];
  function Bare() {
    const [checked, setChecked] = useState(false);
    return (
      <Switch.Bare
        checked={checked}
        aria-label="Leave out #102"
        onCheckedChange={(next) => {
          changes.push(next);
          setChecked(next);
        }}
      />
    );
  }
  render(<Bare />);
  const toggle = screen.getByRole("switch", { name: "Leave out #102" });
  expect(toggle).toHaveAttribute("aria-checked", "false");
  expect(toggle.textContent).toBe("");
  const box = toggle.getBoundingClientRect();
  expect(box.height).toBeGreaterThanOrEqual(44);
  expect(box.width).toBeGreaterThanOrEqual(44);
  await userEvent.click(toggle);
  expect(toggle).toHaveAttribute("aria-checked", "true");
  expect(changes).toEqual([true]);
});
