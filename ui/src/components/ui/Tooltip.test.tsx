import { act, render, screen } from "@testing-library/react";
import { page, userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { Dialog } from "./Dialog";
import { IconButton } from "./IconButton";
import { useTooltip } from "./Tooltip";

/*
 * The tooltip of an icon-only control (spec item 11, Ruling I-6): its words are the control's name,
 * shown on hover and keyboard focus, never on a tap, and whole inside the window.
 */

const VIEWPORT = [window.innerWidth, window.innerHeight] as const;
const ICON = (
  <svg viewBox="0 0 24 24" width="22" height="22" aria-hidden="true">
    <circle cx="12" cy="12" r="4" />
  </svg>
);

afterEach(async () => {
  unmountAll();
  await page.viewport(...VIEWPORT);
});

/** The tip beside its trigger: the next element. */
const tipOf = (button: HTMLElement) => {
  const tip = button.nextElementSibling as HTMLElement;
  expect(tip.getAttribute("role")).toBe("tooltip");
  return tip;
};
const shown = (button: HTMLElement) => tipOf(button).checkVisibility();

test("a hovering mouse shows the control's name, and leaving hides it", async () => {
  render(<IconButton aria-label="Sound on: press to mute" icon={ICON} />);
  const button = screen.getByRole("button", { name: "Sound on: press to mute" });
  expect([tipOf(button).textContent, shown(button)]).toEqual(["Sound on: press to mute", false]);
  // The tip says the name and no more: tied by aria-describedby, a screen reader would say it twice.
  expect(button.hasAttribute("aria-describedby")).toBe(false);

  await userEvent.hover(button);
  expect(shown(button)).toBe(true);
  // In the top layer: nothing it sits in can clip it.
  expect(tipOf(button).matches(":popover-open")).toBe(true);

  await userEvent.unhover(button);
  expect(shown(button)).toBe(false);
});

test("keyboard focus shows it, blur hides it, and Escape hides it with the focus kept", async () => {
  render(
    <>
      <input aria-label="Before" />
      <IconButton aria-label="Settings" icon={ICON} />
      <IconButton aria-label="Back" icon={ICON} />
    </>,
  );
  const settings = screen.getByRole("button", { name: "Settings" });
  // Tab from inside the page: the key is the page's (a Tab into the test frame is not).
  act(() => screen.getByRole("textbox", { name: "Before" }).focus());
  await userEvent.tab();
  expect([document.activeElement, shown(settings)]).toEqual([settings, true]);

  await userEvent.keyboard("{Escape}");
  expect([document.activeElement, shown(settings)]).toEqual([settings, false]);

  await userEvent.tab();
  expect(shown(settings)).toBe(false);
  expect(shown(screen.getByRole("button", { name: "Back" }))).toBe(true);
});

test("a tap opens nothing: no hover from a finger, and a press's focus is no keyboard focus", async () => {
  render(<IconButton aria-label="Settings" icon={ICON} />);
  const button = screen.getByRole("button", { name: "Settings" });

  act(() => {
    button.dispatchEvent(new PointerEvent("pointerover", { bubbles: true, pointerType: "touch" }));
    button.dispatchEvent(new PointerEvent("pointerenter", { pointerType: "touch" }));
  });
  expect(shown(button)).toBe(false);

  await userEvent.click(button);
  expect(document.activeElement).toBe(button);
  expect(shown(button)).toBe(false);
});

test("a mouse press hides it", async () => {
  render(<IconButton aria-label="Settings" icon={ICON} />);
  const button = screen.getByRole("button", { name: "Settings" });
  await userEvent.hover(button);
  expect(shown(button)).toBe(true);

  await userEvent.click(button);
  expect(shown(button)).toBe(false);
});

/** A control pinned to the window's edge `edge`. */
function EdgeTrigger({ edge }: { edge: "left" | "right" }) {
  const { trigger, tooltip } = useTooltip<HTMLButtonElement>("Notifications off: press to turn on");
  return (
    <>
      <button type="button" aria-label="Notifications off: press to turn on" {...trigger} className={`fixed top-0 size-11 ${edge === "left" ? "left-0" : "right-0"}`} />
      {tooltip}
    </>
  );
}

test.each(["left", "right"] as const)("a control at the window's %s edge keeps its tip whole inside the window", async (edge) => {
  await page.viewport(390, 844);
  render(<EdgeTrigger edge={edge} />);
  const button = screen.getByRole("button");

  await userEvent.hover(button);

  const box = tipOf(button).getBoundingClientRect();
  expect(box.left).toBeGreaterThanOrEqual(8);
  expect(box.right).toBeLessThanOrEqual(document.documentElement.clientWidth - 8);
  // Under the control, 4px from its edge (the spacing scale's `1`; the visual judge).
  expect(Math.round(box.top - button.getBoundingClientRect().bottom)).toBe(4);
});

test("inside a scroll area that clips, the tip stays whole", async () => {
  render(
    <div className="h-12 w-12 overflow-hidden">
      <IconButton aria-label="Notifications on: press to turn off" icon={ICON} />
    </div>,
  );
  const button = screen.getByRole("button");
  const area = button.parentElement!.getBoundingClientRect();

  await userEvent.hover(button);

  const box = tipOf(button).getBoundingClientRect();
  expect(box.width).toBeGreaterThan(area.width);
  expect(box.bottom).toBeGreaterThan(area.bottom);
  expect(tipOf(button).matches(":popover-open")).toBe(true);
});

test("without the popover API it shows as a fixed element by `hidden`, still inside the window", async () => {
  const prototype = HTMLElement.prototype as unknown as Record<string, unknown>;
  const showPopover = prototype["showPopover"];
  prototype["showPopover"] = undefined;
  try {
    render(<EdgeTrigger edge="right" />);
    const button = screen.getByRole("button");
    expect(tipOf(button).hidden).toBe(true);

    await userEvent.hover(button);

    expect([tipOf(button).hidden, shown(button), getComputedStyle(tipOf(button)).position]).toEqual([false, true, "fixed"]);
    expect(tipOf(button).getBoundingClientRect().right).toBeLessThanOrEqual(document.documentElement.clientWidth - 8);
  } finally {
    prototype["showPopover"] = showPopover;
  }
});

/*
 * Escape on an icon button inside a Dialog: a tip the user never opened is no layer of its own, so
 * one Escape hides it and closes the dialog, as it did before icon buttons had tips. (A dialog's
 * focus that comes back to an icon button by the keyboard shows its tip: a second Escape to leave
 * the dialog under it would surprise.)
 */
test("inside a dialog, one Escape hides the tip and closes the dialog", async () => {
  const closed: string[] = [];
  render(
    <Dialog open onClose={(reason) => closed.push(reason)} returnFocus={{ current: null }}>
      <Dialog.Title>Viewer</Dialog.Title>
      <IconButton aria-label="Previous" icon={ICON} />
      <IconButton aria-label="Back" icon={ICON} />
    </Dialog>,
  );
  const back = screen.getByRole("button", { name: "Back" });
  // A focus by script is no keyboard focus; Tab puts it there by the keyboard.
  screen.getByRole("button", { name: "Previous" }).focus();
  await userEvent.tab();
  expect([document.activeElement, shown(back)]).toEqual([back, true]);

  await userEvent.keyboard("{Escape}");
  expect([shown(back), closed]).toEqual([false, ["asked"]]);
});

/** A control whose tip says more than its name, beside a caller's own description. */
function Described() {
  const { trigger, tooltip } = useTooltip<HTMLButtonElement>("Settings: hosts, limits and the Remote HUD", { "aria-label": "Settings", "aria-describedby": "help" });
  return (
    <>
      <p id="help">Opens a dialog.</p>
      <button type="button" aria-label="Settings" {...trigger} />
      {tooltip}
    </>
  );
}

test("a tip that says more than the name is tied by aria-describedby, after the caller's own description", () => {
  render(<Described />);
  const button = screen.getByRole("button", { name: "Settings" });
  expect(button.getAttribute("aria-describedby")).toBe(`help ${tipOf(button).id}`);
});

/*
 * Review: a Dialog gives the focus back by script. Where a click does not focus a button (macOS,
 * iOS) and a text field held the focus, the opener can match `:focus-visible` after a mouse close;
 * the tip shows on focus only when the last input was a key.
 */
test("a focus moved by script after a pointer press shows no tip; after a key press it does", async () => {
  render(
    <>
      <input aria-label="Name" />
      <IconButton aria-label="Settings" icon={ICON} />
    </>,
  );
  const field = screen.getByRole("textbox", { name: "Name" });
  const settings = screen.getByRole("button", { name: "Settings" });

  // Typed in the field, then a press that left the focus in it, as a click on a Mac's button does.
  await userEvent.click(field);
  await userEvent.keyboard("a");
  await userEvent.click(field);
  act(() => settings.focus());
  expect(document.activeElement).toBe(settings);
  expect([settings.matches(":focus-visible"), shown(settings)]).toEqual([true, false]);

  act(() => field.focus());
  await userEvent.keyboard("a");
  act(() => settings.focus());
  expect([document.activeElement, shown(settings)]).toEqual([settings, true]);
});

/** A button that turns disabled while its tip shows, as the gear does when the engine goes down. */
function Disabling({ disabled }: { disabled: boolean }) {
  return <IconButton aria-label="Settings" icon={ICON} disabled={disabled} />;
}

test("a tip hides when its control turns disabled under it", async () => {
  const view = render(<Disabling disabled={false} />);
  const button = screen.getByRole("button", { name: "Settings" });
  await userEvent.hover(button);
  expect(shown(button)).toBe(true);

  view.rerender(<Disabling disabled />);

  await expect.poll(() => shown(button)).toBe(false);
});

test("a held Escape's repeats leave a tip shown after the first press alone", async () => {
  render(<IconButton aria-label="Settings" icon={ICON} />);
  const button = screen.getByRole("button", { name: "Settings" });
  await userEvent.hover(button);
  expect(shown(button)).toBe(true);

  act(() => {
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", repeat: true, bubbles: true }));
  });
  expect(shown(button)).toBe(true);

  act(() => {
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  });
  expect(shown(button)).toBe(false);
});
