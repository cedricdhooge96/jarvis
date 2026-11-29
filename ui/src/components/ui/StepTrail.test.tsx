import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { StepTrail } from "./StepTrail";

afterEach(unmountAll);

const STEPS = [
  { id: "machines", label: "1 Machines" },
  { id: "repositories", label: "2 Repositories" },
] as const;

test("each step in order, the current one in the accent, underlined, and the list's current step", () => {
  render(<StepTrail label="Set up" steps={STEPS} current="machines" />);
  const list = screen.getByRole("list", { name: "Set up" });
  expect(list.textContent).toBe("1 Machines·2 Repositories");
  const current = screen.getByText("1 Machines");
  const other = screen.getByText("2 Repositories");
  expect(current.getAttribute("aria-current")).toBe("step");
  expect(other.getAttribute("aria-current")).toBeNull();
  expect(getComputedStyle(current).color).toBe("rgb(79, 216, 255)");
  expect(getComputedStyle(current).borderBottomWidth).toBe("2px");
  expect(getComputedStyle(other).borderBottomWidth).toBe("0px");
});
