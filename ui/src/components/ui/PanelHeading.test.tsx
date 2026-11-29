import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { PanelHeading } from "./PanelHeading";

afterEach(unmountAll);

test("a panel's heading names it: its lead in muted capitals, then its name", () => {
  render(<PanelHeading id="h" lead="Step 9" name="Review" />);
  const heading = screen.getByRole("heading", { name: "Step 9 Review" });
  expect(heading.id).toBe("h");
  expect(getComputedStyle(heading.querySelector("span")!).textTransform).toBe("uppercase");
});
