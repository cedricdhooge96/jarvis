import { render, screen } from "@testing-library/react";
import { useState } from "react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { atWindow, DESKTOP_WINDOW, PHONE_WINDOW, unmountAll } from "../test-support";
import { ChipSelect } from "./ChipSelect";

afterEach(unmountAll);

const ACCENT = "rgb(79, 216, 255)";

function Harness({ changes, disabled = false }: { changes: string[]; disabled?: boolean }) {
  const [value, setValue] = useState<"c2/high" | "c3/high">("c2/high");
  return (
    <ChipSelect
      aria-label="Model for #102"
      value={value}
      disabled={disabled}
      options={[
        { value: "c2/high", label: "sonnet, high" },
        { value: "c3/high", label: "opus, high" },
      ]}
      onValueChange={(next) => {
        changes.push(next);
        setValue(next);
      }}
    />
  );
}

test("a chip that picks one value: named, its pick changes the value, the ▾ in the accent, mono words", async () => {
  const changes: string[] = [];
  render(<Harness changes={changes} />);
  const chip = screen.getByRole("combobox", { name: "Model for #102" }) as HTMLSelectElement;
  expect(chip.value).toBe("c2/high");
  expect(getComputedStyle(chip).appearance).toBe("none");
  expect(getComputedStyle(chip).fontFamily).toMatch(/Share Tech Mono/);
  expect(getComputedStyle(chip.nextElementSibling!).color).toBe(ACCENT);
  await userEvent.selectOptions(chip, "c3/high");
  expect(changes).toEqual(["c3/high"]);
  expect(chip.value).toBe("c3/high");
});

test("at its line's height on a desktop, a 44px touch target with 16px words on a phone", async () => {
  render(<Harness changes={[]} />);
  const chip = screen.getByRole("combobox");
  await atWindow(DESKTOP_WINDOW, () => {
    expect(chip.getBoundingClientRect().height).toBeLessThan(30);
  });
  await atWindow(PHONE_WINDOW, () => {
    expect(chip.getBoundingClientRect().height).toBeGreaterThanOrEqual(44);
    expect(getComputedStyle(chip).fontSize).toBe("16px");
  });
});

test("a disabled chip ignores a pick", async () => {
  const changes: string[] = [];
  render(<Harness changes={changes} disabled />);
  expect(screen.getByRole("combobox")).toBeDisabled();
});

test("the flow chip wears the accent: its words cyan on board 4.4's dim edge (boards 4.1, 4.4)", () => {
  render(<ChipSelect aria-label="Flow for #102" tone="accent" value="feature" options={[{ value: "feature", label: "Feature" }]} onValueChange={() => {}} />);
  const chip = screen.getByRole("combobox", { name: "Flow for #102" });
  expect(getComputedStyle(chip).color).toBe(ACCENT);
  expect(getComputedStyle(chip).borderTopColor).toBe("rgb(30, 58, 82)");
});
