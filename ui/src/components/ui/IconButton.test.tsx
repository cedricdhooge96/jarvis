import { render, screen } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { IconButton } from "./IconButton";

afterEach(unmountAll);

test("IconButton names itself by its label", () => {
  render(
    <IconButton
      aria-label="Settings"
      icon={
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <circle cx="12" cy="12" r="4" />
        </svg>
      }
    />,
  );
  const button = screen.getByRole("button", { name: "Settings" });
  expect(button.getAttribute("type")).toBe("button");
  expect(button.textContent).toBe("");
  // A 44px square hit area.
  const box = button.getBoundingClientRect();
  expect([box.width, box.height]).toEqual([44, 44]);

  // @ts-expect-error -- an icon-only button cannot go unnamed.
  void (<IconButton icon={null} />);
});

// The cell moved from the button to its row (3c Task 8): sound, notifications and Settings share it.
test("IconButton.Group takes the HUD grid's settings cell only when placed there; its buttons take none", () => {
  render(
    <>
      <IconButton.Group place="settings" data-testid="placed">
        <IconButton aria-label="Settings" icon={null} />
      </IconButton.Group>
      <IconButton.Group data-testid="unplaced" />
    </>,
  );
  const cell = (element: HTMLElement) => getComputedStyle(element).gridRowStart;
  expect([cell(screen.getByTestId("placed")), cell(screen.getByTestId("unplaced")), cell(screen.getByRole("button", { name: "Settings" }))]).toEqual(["settings", "auto", "auto"]);
});

test("IconButton's tooltip says its name, so the two never differ", () => {
  render(<IconButton aria-label="Settings" icon={null} />);
  const button = screen.getByRole("button", { name: "Settings" });
  expect(button.nextElementSibling?.getAttribute("role")).toBe("tooltip");
  expect(button.nextElementSibling?.textContent).toBe("Settings");
});
