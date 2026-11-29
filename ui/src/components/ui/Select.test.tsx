import { render, screen } from "@testing-library/react";
import { useState } from "react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { Select } from "./Select";

afterEach(unmountAll);

const ACCENT = "rgb(79, 216, 255)";

function Harness({ changes, labelLook }: { changes: string[]; labelLook?: "caption" | "hidden" }) {
  const [value, setValue] = useState("acme/demo");
  return (
    <Select
      label="Repository"
      {...(labelLook ? { labelLook } : {})}
      value={value}
      options={[
        { value: "acme/demo", label: "acme/demo" },
        { value: "acme/api", label: "acme/api" },
      ]}
      onValueChange={(next) => {
        changes.push(next);
        setValue(next);
      }}
    />
  );
}

test("a labelled drop-down: its caption names it, a pick changes the value, the ▾ in the accent, 44px tall", async () => {
  const changes: string[] = [];
  render(<Harness changes={changes} />);
  const field = screen.getByRole("combobox", { name: "Repository" }) as HTMLSelectElement;
  expect(field.value).toBe("acme/demo");
  expect(field.getBoundingClientRect().height).toBeGreaterThanOrEqual(44);
  expect(getComputedStyle(field).appearance).toBe("none");
  expect(getComputedStyle(field.nextElementSibling!).color).toBe(ACCENT);
  await userEvent.selectOptions(field, "acme/api");
  expect(changes).toEqual(["acme/api"]);
  expect(field.value).toBe("acme/api");
});

test("a hidden label still names the field, with no caption shown", () => {
  render(<Harness changes={[]} labelLook="hidden" />);
  expect(screen.getByRole("combobox", { name: "Repository" })).toBeTruthy();
  expect(screen.queryByText("Repository", { selector: "label" })).toBeNull();
});
