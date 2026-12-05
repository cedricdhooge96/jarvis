import { fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { atWindow, DESKTOP_WINDOW, PHONE_WINDOW, unmountAll } from "../test-support";
import { Stepper } from "./Stepper";

afterEach(unmountAll);

function Harness() {
  const [value, setValue] = useState(2);
  return (
    <Stepper value={value} min={1} max={4} onChange={setValue} label="Agents working at once">
      <Stepper.Minus data-part="workers-minus" aria-label="Fewer agents" />
      <Stepper.Value data-part="max-workers" name="maxWorkers" />
      <Stepper.Plus data-part="workers-plus" aria-label="More agents" />
    </Stepper>
  );
}

const part = <E extends HTMLElement>(name: string) => document.querySelector<E>(`[data-part=${name}]`)!;

test("Stepper stops at min and max, steps with the arrow keys, and moves focus to the value when the pressed button turns disabled", async () => {
  render(<Harness />);
  const value = screen.getByRole("spinbutton", { name: "Agents working at once" }) as HTMLInputElement;
  expect(value).toBe(part("max-workers"));
  expect([value.localName, value.readOnly, value.name, value.value]).toEqual(["input", true, "maxWorkers", "2"]);
  expect([value.getAttribute("aria-valuemin"), value.getAttribute("aria-valuemax"), value.getAttribute("aria-valuenow")]).toEqual(["1", "4", "2"]);
  const plus = screen.getByRole("button", { name: "More agents" }) as HTMLButtonElement;
  const minus = screen.getByRole("button", { name: "Fewer agents" }) as HTMLButtonElement;
  expect([minus.textContent, plus.textContent]).toEqual(["−", "+"]);
  // `.stepper`: 160 by 44, the value between two 44px buttons; on the phone 46 tall, so the
  // buttons and the value are 44 tall inside its border (touch targets).
  const sizes = () => [value.parentElement!.getBoundingClientRect(), minus.getBoundingClientRect(), value.getBoundingClientRect()];
  await atWindow(DESKTOP_WINDOW, () => {
    const [box, button] = sizes();
    expect([box?.width, box?.height, button?.width]).toEqual([160, 44, 44]);
  });
  await atWindow(PHONE_WINDOW, () => {
    const [box, button, shown] = sizes();
    expect([box?.width, box?.height, button?.width, button?.height, shown?.height]).toEqual([160, 46, 44, 44, 44]);
  });

  // The plus holds the focus; at 3 it stays, at 4 it turns disabled and the focus moves to the value.
  await userEvent.click(plus);
  expect([value.value, document.activeElement]).toEqual(["3", plus]);
  await userEvent.click(plus);
  expect([value.value, value.getAttribute("aria-valuenow"), plus.disabled]).toEqual(["4", "4", true]);
  expect(document.activeElement).toBe(value);
  await userEvent.click(plus, { force: true });
  expect(value.value).toBe("4");

  // The arrow keys step it, within the bounds, and keep the page from scrolling.
  expect(fireEvent.keyDown(value, { key: "ArrowDown" })).toBe(false);
  expect(fireEvent.keyDown(value, { key: "ArrowDown" })).toBe(false);
  expect(fireEvent.keyDown(value, { key: "ArrowDown" })).toBe(false);
  expect(fireEvent.keyDown(value, { key: "ArrowDown" })).toBe(false);
  expect([value.value, minus.disabled, plus.disabled]).toEqual(["1", true, false]);
  expect(fireEvent.keyDown(value, { key: "ArrowUp" })).toBe(false);
  expect(value.value).toBe("2");
  // Other keys are the field's own.
  expect(fireEvent.keyDown(value, { key: "Tab" })).toBe(true);

  // The minus at 2: one press to 1 turns it disabled, and the focus moves to the value.
  await userEvent.click(minus);
  expect([value.value, minus.disabled, document.activeElement]).toEqual(["1", true, value]);
});

test("Stepper.Value takes a caller's onKeyDown as well as its own arrow keys, and hands the caller a ref that stays put", () => {
  const keys: string[] = [];
  const refs: (HTMLInputElement | null)[] = [];
  // The caller's ref is stable, so the value's own merged ref must be too.
  const record = (node: HTMLInputElement | null) => void refs.push(node);
  function Keyed() {
    const [value, setValue] = useState(2);
    return (
      <Stepper value={value} min={1} max={4} onChange={setValue} label="Agents working at once">
        <Stepper.Minus aria-label="Fewer agents" />
        <Stepper.Value ref={record} onKeyDown={(event) => keys.push(event.key)} />
        <Stepper.Plus aria-label="More agents" />
      </Stepper>
    );
  }
  render(<Keyed />);
  const value = screen.getByRole("spinbutton", { name: "Agents working at once" }) as HTMLInputElement;

  expect(fireEvent.keyDown(value, { key: "ArrowUp" })).toBe(false);
  fireEvent.keyDown(value, { key: "ArrowUp" });

  expect(keys).toEqual(["ArrowUp", "ArrowUp"]);
  expect(value.value).toBe("4");
  // Two re-renders, yet the ref was attached once: no detach and re-attach per render.
  expect(refs).toEqual([value]);
});

function Readout() {
  const [value, setValue] = useState(2);
  return (
    <Stepper kind="readout" value={value} min={1} max={4} onChange={setValue} label="Workers">
      <Stepper.Minus data-part="start-workers-minus" aria-label="Fewer workers" />
      <Stepper.Output data-part="start-workers" />
      <Stepper.Plus data-part="start-workers-plus" aria-label="More workers" />
    </Stepper>
  );
}

test("a readout Stepper names an output by its caption, a span, and steps it with its buttons", async () => {
  render(<Readout />);
  const output = part("start-workers");
  const caption = document.getElementById(output.getAttribute("aria-labelledby")!)!;
  // The start screen's `.start-workers`: `span.label` and an `<output>`, no spin button.
  expect([caption.localName, caption.textContent, output.localName, output.textContent]).toEqual(["span", "Workers", "output", "2"]);
  expect(screen.queryByRole("spinbutton")).toBeNull();
  // `.start .stepper-value`: the value centred between its rules.
  expect([getComputedStyle(output).display, getComputedStyle(output).placeItems]).toEqual(["grid", "center"]);
  const plus = screen.getByRole("button", { name: "More workers" }) as HTMLButtonElement;

  await userEvent.click(plus);
  await userEvent.click(plus);

  expect([output.textContent, plus.disabled]).toEqual(["4", true]);
});

test("a Stepper with labelLook hidden shows no caption, and the label still names its value", () => {
  render(
    <Stepper value={2} min={1} max={4} onChange={() => undefined} label="Agents working at once" labelLook="hidden">
      <Stepper.Minus aria-label="Fewer agents" />
      <Stepper.Value name="maxWorkers" />
      <Stepper.Plus aria-label="More agents" />
    </Stepper>,
  );

  const value = screen.getByRole("spinbutton", { name: "Agents working at once" });
  const caption = document.querySelector<HTMLElement>(`label[for="${value.id}"]`)!;
  // Hidden as `sr-only` is: in the page for a screen reader, one pixel wide on the screen.
  expect(caption.getBoundingClientRect().width).toBeLessThanOrEqual(1);
});

test("a Stepper with labelLook row puts its caption at the line's start and its box at the end, over a rule (board 4.3)", () => {
  render(
    <div style={{ width: "560px" }}>
      <Stepper value={2} min={1} max={4} onChange={() => undefined} label="Limits for this batch: agents at once" labelLook="row">
        <Stepper.Minus aria-label="Fewer agents" />
        <Stepper.Value name="agentsAtOnce" />
        <Stepper.Plus aria-label="More agents" />
      </Stepper>
    </div>,
  );
  const value = screen.getByRole("spinbutton", { name: "Limits for this batch: agents at once" });
  const caption = document.querySelector<HTMLElement>(`label[for="${value.id}"]`)!;
  const row = caption.parentElement!;
  const box = value.parentElement!;
  expect(box.parentElement).toBe(row);
  expect(Math.abs(caption.getBoundingClientRect().top + caption.getBoundingClientRect().height / 2 - (box.getBoundingClientRect().top + box.getBoundingClientRect().height / 2))).toBeLessThanOrEqual(1);
  expect(box.getBoundingClientRect().right).toBe(row.getBoundingClientRect().right);
  expect([getComputedStyle(row).borderTopWidth, getComputedStyle(row).borderTopStyle]).toEqual(["1px", "solid"]);
});

test("a staged Stepper shows its value in gold", () => {
  render(
    <Stepper value={3} min={1} max={4} onChange={() => undefined} label="Agents working at once" tone="staged">
      <Stepper.Minus aria-label="Fewer agents" />
      <Stepper.Value name="maxWorkers" />
      <Stepper.Plus aria-label="More agents" />
    </Stepper>,
  );
  expect(getComputedStyle(screen.getByRole("spinbutton")).color).toBe("rgb(242, 184, 75)");
});

test("each sign button shows its name as a tooltip under a hovering mouse (spec item 11)", async () => {
  render(<Harness />);
  for (const name of ["Fewer agents", "More agents"]) {
    const sign = screen.getByRole("button", { name });
    const tip = sign.nextElementSibling as HTMLElement | null;
    expect([tip?.getAttribute("role"), tip?.textContent, sign.hasAttribute("aria-describedby")]).toEqual(["tooltip", name, false]);

    await userEvent.hover(sign);

    expect(tip?.checkVisibility()).toBe(true);
  }
});

test("a Stepper with labelLook beside puts its box at the line's start and its caption after it, with no rule (P5-R28)", () => {
  render(
    <div style={{ width: "560px" }}>
      <Stepper value={2} min={1} max={4} onChange={() => undefined} label="agents at once" labelLook="beside">
        <Stepper.Minus aria-label="Fewer agents" />
        <Stepper.Value name="agentsAtOnce" />
        <Stepper.Plus aria-label="More agents" />
      </Stepper>
    </div>,
  );
  const value = screen.getByRole("spinbutton", { name: "agents at once" });
  const caption = document.querySelector<HTMLElement>(`label[for="${value.id}"]`)!;
  const box = value.parentElement!;
  const row = box.parentElement!;
  expect(caption.parentElement).toBe(row);
  expect(box.getBoundingClientRect().left).toBe(row.getBoundingClientRect().left);
  expect(caption.getBoundingClientRect().left).toBeGreaterThan(box.getBoundingClientRect().right);
  expect(caption.getBoundingClientRect().left - box.getBoundingClientRect().right).toBeLessThan(16);
  expect(getComputedStyle(row).borderTopWidth).toBe("0px");
});

// Bounded resources (boards 3.9, 5.16): builds at once's first value is Auto, which shows its number, "Auto (3)".
test("a Stepper with words shows each value in them, names it to a screen reader, and a wide box fits Auto (3)", async () => {
  function Builds() {
    const [value, setValue] = useState(1);
    return (
      <Stepper value={value} min={0} max={8} width="wide" words={(each) => (each === 0 ? "Auto (3)" : String(each))} onChange={setValue} label="builds at once" labelLook="beside">
        <Stepper.Minus aria-label="Fewer builds at once" />
        <Stepper.Value name="buildsAtOnce" />
        <Stepper.Plus aria-label="More builds at once" />
      </Stepper>
    );
  }
  render(<Builds />);
  const value = screen.getByRole("spinbutton", { name: "builds at once" }) as HTMLInputElement;
  expect([value.value, value.getAttribute("aria-valuetext")]).toEqual(["1", "1"]);
  await userEvent.click(screen.getByRole("button", { name: "Fewer builds at once" }));
  expect([value.value, value.getAttribute("aria-valuenow"), value.getAttribute("aria-valuetext")]).toEqual(["Auto (3)", "0", "Auto (3)"]);
  for (const size of [DESKTOP_WINDOW, PHONE_WINDOW]) {
    await atWindow(size, () => expect(value.scrollWidth).toBeLessThanOrEqual(value.clientWidth));
  }
});
