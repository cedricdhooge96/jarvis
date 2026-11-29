import { render, screen } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test, vi } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { PickList } from "./PickList";

afterEach(unmountAll);

function Menu({ onPick = () => {} }: { onPick?: () => void }) {
  return (
    <PickList trigger="+ Add reviewer" action="add-reviewer" part="add-reviewer">
      <PickList.Item onPick={onPick}>Claude · opus</PickList.Item>
      <PickList.Item onPick={() => {}}>Command · typed…</PickList.Item>
    </PickList>
  );
}

test("PickList opens one list under its button; a pick runs its action and closes it", async () => {
  const picked = vi.fn();
  render(<Menu onPick={picked} />);
  const trigger = screen.getByRole("button", { name: "+ Add reviewer" });
  expect([trigger.getAttribute("aria-expanded"), screen.queryByRole("list")]).toEqual(["false", null]);

  await userEvent.click(trigger);
  const list = screen.getByRole("list", { name: "+ Add reviewer" });
  expect([trigger.getAttribute("aria-expanded"), trigger.getAttribute("aria-controls")]).toEqual(["true", list.id]);
  expect(document.activeElement?.textContent).toBe("Claude · opus");
  // One list in one box: its rows are as wide as it is, each at least 36px.
  const rows = [...list.querySelectorAll("button")].map((row) => row.getBoundingClientRect());
  expect(rows.map((row) => Math.round(row.width))).toEqual([list.clientWidth, list.clientWidth]);
  expect(rows.every((row) => row.height >= 36)).toBe(true);

  await userEvent.click(screen.getByRole("button", { name: "Claude · opus" }));
  expect(picked).toHaveBeenCalledTimes(1);
  expect(screen.queryByRole("list")).toBeNull();
});

test("PickList closes on Escape, giving the focus back to its button, and on a press outside", async () => {
  render(
    <>
      <Menu />
      <p>elsewhere</p>
    </>,
  );
  const trigger = screen.getByRole("button", { name: "+ Add reviewer" });

  await userEvent.click(trigger);
  await userEvent.keyboard("{Escape}");
  expect([screen.queryByRole("list"), document.activeElement]).toEqual([null, trigger]);

  await userEvent.click(trigger);
  await userEvent.click(screen.getByText("elsewhere"));
  expect(screen.queryByRole("list")).toBeNull();
});

test("a PickList.Item outside a PickList throws", () => {
  const error = vi.spyOn(console, "error").mockImplementation(() => {});
  expect(() => render(<PickList.Item onPick={() => {}}>x</PickList.Item>)).toThrow("PickList.Item is used outside a PickList");
  error.mockRestore();
});

// D2 (L3 B, user-flow P3 Task 17): a grid of entries, two to a row, each a 44px button.
test("a grid PickList shows its entries two to a row, each 44px tall", async () => {
  render(
    <PickList look="grid" trigger="+ Add reviewer" action="add-reviewer" part="add-reviewer">
      <PickList.Item onPick={() => {}}>Claude · haiku</PickList.Item>
      <PickList.Item onPick={() => {}}>Claude · sonnet</PickList.Item>
      <PickList.Item onPick={() => {}}>Claude · opus</PickList.Item>
    </PickList>,
  );
  await userEvent.click(screen.getByRole("button", { name: "+ Add reviewer" }));
  const rows = [...screen.getByRole("list", { name: "+ Add reviewer" }).querySelectorAll("button")].map((row) => row.getBoundingClientRect());
  expect(rows.map((row) => Math.round(row.top))).toEqual([Math.round(rows[0]!.top), Math.round(rows[0]!.top), Math.round(rows[2]!.top)]);
  expect(rows[2]!.top).toBeGreaterThan(rows[0]!.top);
  expect(rows.every((row) => row.height >= 44)).toBe(true);
});

test("an entry that removes something is in the danger tone", async () => {
  render(
    <PickList trigger="Docs only ▾" action="flow-menu" part="flow-menu-list">
      <PickList.Item tone="danger" onPick={() => undefined}>
        Delete flow
      </PickList.Item>
      <PickList.Item onPick={() => undefined}>Rename</PickList.Item>
    </PickList>,
  );
  await userEvent.click(screen.getByRole("button", { name: "Docs only ▾" }));
  const color = (name: string) => getComputedStyle(screen.getByRole("button", { name })).color;
  expect(color("Delete flow")).toBe("rgb(255, 90, 102)");
  expect(color("Rename")).not.toBe(color("Delete flow"));
});
