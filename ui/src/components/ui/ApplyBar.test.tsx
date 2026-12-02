import { fireEvent, render, screen, within } from "@testing-library/react";
import { page, userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import { unmountAll } from "../test-support";
import { ApplyBar, type ApplyBarProps } from "./ApplyBar";

afterEach(unmountAll);

const ATTENTION = "rgb(242, 184, 75)";
const ATTENTION_TINT = "rgb(23, 19, 10)";
const DANGER = "rgb(255, 90, 102)";
const DANGER_TINT = "rgb(26, 13, 18)";
const SUCCESS = "rgb(91, 227, 154)";
const PANEL = "rgb(11, 22, 34)";
const ON_FILL = "rgb(5, 9, 15)";
const CLEAR = "rgba(0, 0, 0, 0)";

const CHANGES: ApplyBarProps["changes"] = [
  { label: "Max ratings", from: "8", to: "12", consequence: null, gone: false },
  { label: "Remote HUD", from: "off", to: "on", consequence: "starts a listener on 127.0.0.1:18765", gone: false },
];

async function at<T>(width: number, height: number, check: () => Promise<T> | T): Promise<T> {
  const size = [window.innerWidth, window.innerHeight] as const;
  try {
    await page.viewport(width, height);
    return await check();
  } finally {
    await page.viewport(...size);
  }
}

type Pressed = string[];

function bar(props: Partial<ApplyBarProps> & { pressed?: Pressed }) {
  const { pressed = [], ...rest } = props;
  return (
    <ApplyBar
      mode="staged"
      heading="2 changes not applied"
      changes={CHANGES}
      notes={[]}
      busy={false}
      undoable
      onApply={() => pressed.push("apply")}
      onDiscard={() => pressed.push("discard")}
      onUndo={() => pressed.push("undo")}
      {...rest}
    />
  );
}

const barOf = () => document.querySelector<HTMLElement>("[data-part=apply-bar]")!;
const actionOf = (name: string) => barOf().querySelector<HTMLButtonElement>(`[data-action=${name}]`);
const lookOf = (element: Element) => {
  const style = getComputedStyle(element);
  return { background: style.backgroundColor, border: style.borderTopColor, color: style.color };
};

test("staged: a gold bar with its count, each change from and to with its consequence in gold, Discard and Apply on the right", async () => {
  const pressed: Pressed = [];
  await at(1440, 900, async () => {
    render(bar({ pressed }));
    const region = screen.getByRole("region", { name: "2 changes not applied" });
    expect(region).toBe(barOf());
    const look = getComputedStyle(region);
    expect(region.offsetHeight).toBeGreaterThanOrEqual(76);
    expect([look.borderTopColor, look.borderTopWidth, look.backgroundColor]).toEqual([ATTENTION, "2px", ATTENTION_TINT]);
    const heading = region.querySelector<HTMLElement>("[data-part=heading]")!;
    expect([getComputedStyle(heading).textTransform, getComputedStyle(heading).color]).toEqual(["uppercase", ATTENTION]);
    const summary = region.querySelector<HTMLElement>("[data-part=summary]")!;
    expect(summary.textContent).toBe("Max ratings: 8 → 12 · Remote HUD: off → on (starts a listener on 127.0.0.1:18765)");
    expect(getComputedStyle(summary.querySelector("[data-part=consequence]")!).color).toBe(ATTENTION);

    const discard = actionOf("discard-settings")!;
    const apply = actionOf("apply-settings")!;
    expect([discard.textContent, apply.textContent]).toEqual(["Discard", "Apply 2"]);
    expect(lookOf(discard)).toEqual({ background: CLEAR, border: ATTENTION, color: ATTENTION });
    expect(lookOf(apply)).toEqual({ background: ATTENTION, border: ATTENTION, color: ON_FILL });
    expect(actionOf("undo-settings")).toBeNull();
    // On the right of the words, on their line.
    expect(discard.getBoundingClientRect().left).toBeGreaterThan(summary.getBoundingClientRect().right);
    expect(apply.getBoundingClientRect().left).toBeGreaterThan(discard.getBoundingClientRect().right);

    await userEvent.click(apply);
    await userEvent.click(discard);
    expect(pressed).toEqual(["apply", "discard"]);
  });
});

test("one change is singular, and a change whose setting went away no longer applies", () => {
  render(bar({ heading: "1 change not applied", changes: [{ label: "Max starts", from: "6", to: "8", consequence: null, gone: true }] }));
  expect(screen.getByRole("region", { name: "1 change not applied" })).toBe(barOf());
  expect(barOf().querySelector("[data-part=summary]")!.textContent).toBe("Max starts: no longer applies");
  expect(actionOf("apply-settings")!.textContent).toBe("Apply 1");
});

test("busy: Apply says it is applying and takes no press; Discard stays live", async () => {
  const pressed: Pressed = [];
  render(bar({ busy: true, pressed }));
  const apply = actionOf("apply-settings")!;
  expect([apply.textContent, apply.getAttribute("aria-disabled"), apply.disabled]).toEqual(["Applying…", "true", false]);
  // The browser's own click would wait for an enabled control: an aria-disabled one is pressed as a script would.
  fireEvent.click(apply);
  expect(pressed).toEqual([]);
  const discard = actionOf("discard-settings")!;
  expect(discard.hasAttribute("aria-disabled")).toBe(false);
  await userEvent.click(discard);
  expect(pressed).toEqual(["discard"]);
});

test("applied: a green edge on the panel, the count applied, the summary and Undo in green", async () => {
  const pressed: Pressed = [];
  render(bar({ mode: "applied", heading: "2 changes applied", pressed }));
  const region = screen.getByRole("region", { name: "2 changes applied" });
  expect([getComputedStyle(region).borderTopColor, getComputedStyle(region).backgroundColor]).toEqual([SUCCESS, PANEL]);
  expect(getComputedStyle(region.querySelector("[data-part=heading]")!).color).toBe(SUCCESS);
  expect(region.querySelector("[data-part=summary]")!.textContent).toBe("Max ratings: 8 → 12 · Remote HUD: off → on (starts a listener on 127.0.0.1:18765)");
  const undo = actionOf("undo-settings")!;
  expect([undo.textContent, ...Object.values(lookOf(undo))]).toEqual(["Undo", CLEAR, SUCCESS, SUCCESS]);
  expect([actionOf("apply-settings"), actionOf("discard-settings")]).toEqual([null, null]);
  await userEvent.click(undo);
  expect(pressed).toEqual(["undo"]);
});

test("failed: a red edge and tint, its heading and its lines in red, Discard and Try again", async () => {
  const pressed: Pressed = [];
  const notes = ["Applied: Agents at once.", "Not applied: Max ratings cannot go below the 9 the Run used."];
  render(bar({ mode: "failed", heading: "The engine refused 1 of 2", notes, pressed }));
  const region = screen.getByRole("region", { name: "The engine refused 1 of 2" });
  expect([getComputedStyle(region).borderTopColor, getComputedStyle(region).backgroundColor]).toEqual([DANGER, DANGER_TINT]);
  const reasons = [...region.querySelectorAll<HTMLElement>("[data-part=reason]")];
  expect(reasons.map((reason) => [reason.textContent, getComputedStyle(reason).color])).toEqual(notes.map((note) => [note, DANGER]));
  expect(within(region).getAllByRole("button").map((button) => [button.dataset["action"], button.textContent])).toEqual([
    ["discard-settings", "Discard"],
    ["apply-settings", "Try again"],
  ]);
  await userEvent.click(actionOf("apply-settings")!);
  expect(pressed).toEqual(["apply"]);
});

test("on the phone the buttons are a row of two columns under the words, 48px tall, with no page scroll sideways", async () => {
  await at(390, 844, () => {
    render(bar({}));
    const summary = barOf().querySelector<HTMLElement>("[data-part=summary]")!;
    const [discard, apply] = [actionOf("discard-settings")!, actionOf("apply-settings")!];
    for (const button of [discard, apply]) {
      expect(button.getBoundingClientRect().height).toBe(48);
      expect(button.getBoundingClientRect().top).toBeGreaterThan(summary.getBoundingClientRect().bottom);
    }
    expect(discard.getBoundingClientRect().top).toBe(apply.getBoundingClientRect().top);
    expect(discard.getBoundingClientRect().width).toBe(apply.getBoundingClientRect().width);
    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(390);
  });
});

test("undone: green, what the Undo kept in gold, and no Undo of the Undo", () => {
  const kept = "Max starts stays 6: a cap, once set, cannot be removed";
  render(bar({ mode: "undone", heading: "1 change undone · 1 kept", notes: [kept], undoable: true }));
  const region = screen.getByRole("region", { name: "1 change undone · 1 kept" });
  expect(getComputedStyle(region).borderTopColor).toBe(SUCCESS);
  const reason = region.querySelector<HTMLElement>("[data-part=reason]")!;
  expect([reason.textContent, getComputedStyle(reason).color]).toEqual([kept, ATTENTION]);
  expect(within(region).queryAllByRole("button")).toEqual([]);
  unmountAll();
  render(bar({ mode: "staged" }));
  expect(barOf().querySelector("[data-part=reason]")).toBeNull();
});

test("applied with nothing Undo can send back: no Undo", () => {
  render(bar({ mode: "applied", heading: "1 change applied", undoable: false }));

  expect(actionOf("undo-settings")).toBeNull();
});

test("applied with onDismiss: an icon button named Dismiss, its tip the same words, after Undo at the bar's end; a press dismisses, not Undo", async () => {
  const pressed: Pressed = [];
  await at(1440, 900, async () => {
    render(bar({ mode: "applied", heading: "1 change applied", pressed, onDismiss: () => pressed.push("dismiss") }));
    const dismiss = actionOf("dismiss-settings-bar")!;
    const undo = actionOf("undo-settings")!;

    expect(dismiss.getAttribute("aria-label")).toBe("Dismiss");
    expect(dismiss.textContent).toBe("");
    expect(dismiss.nextElementSibling?.getAttribute("role")).toBe("tooltip");
    expect(dismiss.nextElementSibling?.textContent).toBe("Dismiss");
    expect(dismiss.getBoundingClientRect().left).toBeGreaterThan(undo.getBoundingClientRect().right);
    // The content's end: the bar's padding, as the section's content above it takes the main's whole width (issue #60).
    const box = barOf().getBoundingClientRect();
    expect(dismiss.getBoundingClientRect().right).toBe(box.right - 20);
    await userEvent.click(dismiss);
    expect(pressed).toEqual(["dismiss"]);
  });
});

test("the keys reach Undo, then Dismiss, as they show; the heading takes a focus by script only", () => {
  render(bar({ mode: "applied", heading: "1 change applied", onDismiss: () => undefined }));

  expect([...barOf().querySelectorAll<HTMLElement>("button")].map((button) => button.dataset["action"])).toEqual(["undo-settings", "dismiss-settings-bar"]);
  expect(barOf().querySelector<HTMLElement>("[data-part=heading]")!.tabIndex).toBe(-1);
});

test("on an ultra-wide window the bar's content ends where the section's does: the bar's width less its 20px padding (issue #60)", async () => {
  await at(3440, 1440, () => {
    render(bar({ mode: "applied", heading: "1 change applied", onDismiss: () => undefined }));
    const box = barOf().getBoundingClientRect();
    const dismiss = actionOf("dismiss-settings-bar")!.getBoundingClientRect();

    expect(box.width).toBe(3440);
    expect(dismiss.right).toBe(box.right - 20);
  });
});

test("undone with onDismiss: Dismiss alone, as no Undo follows an Undo", () => {
  render(bar({ mode: "undone", heading: "1 change undone", onDismiss: () => undefined }));

  expect(within(barOf()).getAllByRole("button").map((button) => button.dataset["action"])).toEqual(["dismiss-settings-bar"]);
});

test("on the phone Dismiss sits beside the heading, a 44px target, Undo under the words, with no page scroll sideways", async () => {
  await at(390, 844, () => {
    render(bar({ mode: "applied", heading: "1 change applied", onDismiss: () => undefined }));
    const dismiss = actionOf("dismiss-settings-bar")!.getBoundingClientRect();
    const heading = barOf().querySelector<HTMLElement>("[data-part=heading]")!.getBoundingClientRect();
    const summary = barOf().querySelector<HTMLElement>("[data-part=summary]")!.getBoundingClientRect();
    const undo = actionOf("undo-settings")!.getBoundingClientRect();

    expect([dismiss.width, dismiss.height]).toEqual([44, 44]);
    expect(dismiss.left).toBeGreaterThanOrEqual(heading.right);
    expect(dismiss.top).toBeLessThan(summary.bottom);
    expect(undo.top).toBeGreaterThan(Math.max(summary.bottom, dismiss.bottom));
    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(390);
  });
});
