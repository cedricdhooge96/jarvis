import { render, screen } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test, vi } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { DeskList } from "./DeskList";

afterEach(unmountAll);

function Desk({ onPress, focused = false }: { onPress?: () => void; focused?: boolean }) {
  return (
    <DeskList aria-label="Review desk">
      <DeskList.Section label="One at a time · 1" note="Oldest first." />
      <DeskList.Rows>
        <DeskList.Row title="Bump vite" place="web-app #415" line="dependabot · checks green" phoneLine="web-app #415 · dependabot" focused={focused} {...(onPress ? { onPress, pressLabel: "Show the card of web-app #415" } : {})} />
      </DeskList.Rows>
      <DeskList.Keys>Arrows move</DeskList.Keys>
    </DeskList>
  );
}

test("DeskList is a named, bordered column of sections and rows", () => {
  render(<Desk />);
  const desk = screen.getByRole("region", { name: "Review desk" });
  expect(getComputedStyle(desk).borderTopColor).toBe("rgb(30, 58, 82)");
  expect(screen.getByText("One at a time · 1")).toBeTruthy();
  expect(screen.getByText("Bump vite")).toBeTruthy();
  // A row with no press holds no control.
  expect(screen.queryByRole("button")).toBeNull();
});

test("DeskList.Row's press is a named button over its title and line", async () => {
  const onPress = vi.fn();
  render(<Desk onPress={onPress} />);
  await userEvent.click(screen.getByRole("button", { name: "Show the card of web-app #415" }));
  expect(onPress).toHaveBeenCalledOnce();
});

test("DeskList.Row's focused row is tinted gold", () => {
  render(<Desk focused />);
  const row = document.querySelector("[data-part=desk-row]")!;
  expect(row.hasAttribute("data-focused")).toBe(true);
  expect(getComputedStyle(row).backgroundColor).toBe("rgb(23, 19, 10)");
});

test("DeskList.Fold is the part's line as a toggle", async () => {
  const onToggle = vi.fn();
  render(<DeskList.Fold label="After your answer · 10" expanded={false} onToggle={onToggle} controls="after" />);
  const fold = screen.getByRole("button", { name: /After your answer · 10/ });
  expect(fold.getAttribute("aria-expanded")).toBe("false");
  await userEvent.click(fold);
  expect(onToggle).toHaveBeenCalledOnce();
});

// Board R.7: after a Confirm, the lane's line says how it ended, in gold.
test("DeskList.Section's attention note is gold", () => {
  render(
    <DeskList aria-label="Review desk">
      <DeskList.Section label="Fast lane · 2" note="5 approved, 2 failed." noteTone="attention" />
    </DeskList>,
  );
  expect(getComputedStyle(screen.getByText("5 approved, 2 failed.")).color).toBe("rgb(242, 184, 75)");
});
