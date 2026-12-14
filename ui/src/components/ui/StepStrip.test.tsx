import { cleanup, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, test } from "vitest";
import { cdp, page, userEvent } from "vitest/browser";
import "../../index.css";
import type { Mark } from "../../protocol/generated/Mark";
import type { BuiltInStep } from "../../protocol/generated/BuiltInStep";
import { STEPS, stripView } from "../../model/strip";
import { StepStrip } from "./StepStrip";

/*
 * The step strip (board 5.14, user-flow P2 Task 14, D7): one numbered mark per step, a legend and a box for the
 * current step. A mark is never its colour alone: its name says its state word, its shape differs, its number shows.
 */

const VIEWPORT = [window.innerWidth, window.innerHeight] as const;

afterEach(cleanup);

const GREEN = "rgb(91, 227, 154)";
const CYAN = "rgb(79, 216, 255)";
const GOLD = "rgb(242, 184, 75)";
const SLATE = "rgb(58, 82, 102)";
const RED = "rgb(255, 90, 102)";
const MUTED = "rgb(143, 166, 186)";
const VIOLET = "rgb(195, 155, 255)";

/** The board's strip: Implement current, Design proposals skipped. */
const NUM = (key: BuiltInStep): string => STEPS[key].number;
const BOARD = stripView(
  {
    marks: [
      { key: "issue", number: NUM("issue"), mark: "done" }, { key: "rate", number: NUM("rate"), mark: "done" }, { key: "start", number: NUM("start"), mark: "done" }, { key: "claim", number: NUM("claim"), mark: "done" }, { key: "design", number: NUM("design"), mark: "skipped" }, { key: "plan", number: NUM("plan"), mark: "done" }, { key: "workspace", number: NUM("workspace"), mark: "done" },
      { key: "implement", number: NUM("implement"), mark: "current" }, { key: "checks", number: NUM("checks"), mark: "next" }, { key: "review", number: NUM("review"), mark: "next" }, { key: "qa", number: NUM("qa"), mark: "yours" }, { key: "publish", number: NUM("publish"), mark: "next" }, { key: "follow", number: NUM("follow"), mark: "failed" },
      { key: "merge", number: NUM("merge"), mark: "next" }, { key: "afterMerge", number: NUM("afterMerge"), mark: "next" }, { key: "cleanUp", number: NUM("cleanUp"), mark: "next" },
    ],
    current: { step: "implement", agent: "gh-12", model: "sonnet", machine: "WSL Ubuntu", since: "2026-10-30T09:46:00.000Z" },
  },
  Date.parse("2026-10-30T10:00:00.000Z"),
);

function strip() {
  render(
    <StepStrip label="Step strip">
      <StepStrip.Marks marks={BOARD.marks} />
      <StepStrip.Legend marks={BOARD.legend} />
      {BOARD.current ? <StepStrip.Box {...BOARD.current} /> : null}
    </StepStrip>,
  );
  return screen.getByRole("group", { name: "Step strip" });
}

describe("the marks", () => {
  test("the_strip_shows_fifteen_marks_and_4b", () => {
    const shown = strip();
    const marks = within(shown).getAllByRole("button");

    expect(marks).toHaveLength(16);
    // The code flow's sixteen; the five Research and Brainstorm steps (P4 D6) and the Review request flow's V1 and V2
    // are named too.
    expect(Object.keys(STEPS)).toHaveLength(23);
    expect(marks.map((mark) => mark.textContent)).toEqual(["1", "2", "3", "4", "4b", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15"]);
    expect(marks[4]?.getAttribute("aria-label")).toBe("step 4b Design proposals skipped");
  });

  test("each_mark_has_its_state_word_not_colour_alone", () => {
    const shown = strip();
    const states: Mark[] = ["done", "current", "yours", "skipped", "next", "failed"];

    for (const state of states) {
      const mark = shown.querySelector(`[data-mark=${state}]`)!;
      // The state word is the end of its name, so a screen reader says it.
      // Ruling R51: the step that waits on the user now says "needs you".
      expect(mark.getAttribute("aria-label"), state).toMatch(new RegExp(`^step \\S+ .+ ${state === "yours" ? "needs you" : state}$`));
    }
    // And a shape of its own for the four a sighted reader must tell apart without colour: a small solid dot (done),
    // the orbit (current), a struck ring (skipped), a crossed ring (failed).
    const shape = (state: Mark) => [...shown.querySelector(`[data-mark=${state}] svg`)!.children].map((part) => part.getAttribute("data-shape") ?? part.localName);
    expect(shape("done")).toEqual(["dot"]);
    expect(shape("current")).toEqual(["ring", "orbit"]);
    expect(shape("skipped")).toEqual(["ring", "strike"]);
    expect(shape("failed")).toEqual(["ring", "cross"]);
    expect(shape("yours")).toEqual(["ring"]);
    expect(shape("next")).toEqual(["ring"]);
    // The legend repeats each word beside its sign.
    expect([...shown.querySelectorAll("li")].map((li) => li.textContent)).toContain("● done");
  });

  test("a mark wears the colour of its state: done green, current cyan, yours gold, next slate, failed red", () => {
    const shown = strip();
    const ring = (state: Mark) => getComputedStyle(shown.querySelector(`[data-mark=${state}] [data-shape=ring]`)!).stroke;
    const number = (state: Mark) => getComputedStyle(shown.querySelector(`[data-mark=${state}] [data-part=number]`)!).color;

    expect([ring("current"), ring("yours"), ring("next"), ring("failed"), ring("skipped")]).toEqual([CYAN, GOLD, SLATE, RED, MUTED]);
    expect(getComputedStyle(shown.querySelector("[data-mark=done] [data-shape=dot]")!).fill).toBe(GREEN);
    expect([number("done"), number("current"), number("yours"), number("next"), number("failed"), number("skipped")]).toEqual([GREEN, CYAN, GOLD, MUTED, RED, MUTED]);
  });

  test("a coming step that will ask is gold and still (Ruling R46); an own step that waits is violet (Ruling R45)", () => {
    const view = stripView(
      { marks: [{ key: "implement", number: "7", mark: "current" }, { key: "o1", number: "7a", mark: "next" }, { key: "merge", number: "13", mark: "asks" }], current: null },
      Date.parse("2026-10-30T10:00:00.000Z"),
      new Map([["o1", "Audit"]]),
    );
    render(
      <StepStrip label="Own strip">
        <StepStrip.Marks marks={view.marks} />
        <StepStrip.Legend marks={view.legend} />
      </StepStrip>,
    );
    const shown = screen.getByRole("group", { name: "Own strip" });
    const asks = shown.querySelector("[data-mark=asks]")!;
    expect(getComputedStyle(asks.querySelector("[data-shape=ring]")!).stroke).toBe(GOLD);
    expect(asks.querySelector("[data-shape=orbit]")).toBeNull();
    expect(getComputedStyle(asks.querySelector("[data-shape=ring]")!).animationName).toBe("none");
    expect(asks.getAttribute("aria-label")).toBe("step 13 Merge will ask");
    const own = within(shown).getByRole("button", { name: "step 7a Audit next" });
    expect(getComputedStyle(own.querySelector("[data-shape=ring]")!).stroke).toBe(VIOLET);
    expect(getComputedStyle(own.querySelector("[data-part=number]")!).color).toBe(VIOLET);
    const words = [...shown.querySelectorAll("li")].map((li) => li.textContent);
    expect(words).toContain("○ will ask");
    expect(words).toContain("○ your step");
  });

  test("a mark is focusable and shows its name on a keyboard focus and a mouse hover", async () => {
    const shown = strip();
    const mark = within(shown).getByRole("button", { name: "step 7 Implement, tests first current" });

    expect(mark.tabIndex).toBe(0);
    expect(mark.localName).toBe("button");
    await userEvent.hover(mark);
    expect(within(shown).getByRole("tooltip").textContent).toBe("Implement, tests first · current");
    await userEvent.unhover(mark);
    await userEvent.tab();
    await userEvent.tab();
    expect(within(shown).getAllByRole("button").some((candidate) => candidate === document.activeElement)).toBe(true);
  });
});

describe("a press on a mark (option P2-C A: hover or tap a mark, its name)", () => {
  const pinned = () => screen.queryByRole("status")?.textContent ?? null;

  test("a_tap_on_a_phone_shows_the_name_until_another_press_or_a_press_elsewhere", async () => {
    await page.viewport(390, 844);
    try {
      const shown = strip();
      const mark = (name: string) => within(shown).getByRole("button", { name });
      expect(pinned()).toBeNull();
      // A tap: no hover and no key, so the tip stays shut; the name shows in the line under the marks.
      await userEvent.click(mark("step 3 Start done"));
      expect(pinned()).toBe("3 · Start · done");
      expect(mark("step 3 Start done").hasAttribute("data-pinned")).toBe(true);
      // Another press moves it; the same mark again takes it away.
      await userEvent.click(mark("step 4b Design proposals skipped"));
      expect(pinned()).toBe("4b · Design proposals · skipped");
      expect(mark("step 3 Start done").hasAttribute("data-pinned")).toBe(false);
      await userEvent.click(mark("step 4b Design proposals skipped"));
      expect(pinned()).toBeNull();
      // A press elsewhere takes it away.
      await userEvent.click(mark("step 12 Follow CI and reviews failed"));
      expect(pinned()).toBe("12 · Follow CI and reviews · failed");
      await userEvent.click(document.body);
      expect(pinned()).toBeNull();
    } finally {
      await page.viewport(...VIEWPORT);
    }
  });

  test("Enter and Space on a focused mark pin it, and Escape takes it away", async () => {
    const shown = strip();
    const mark = within(shown).getByRole("button", { name: "step 8 Checks next" });
    mark.focus();
    await userEvent.keyboard("{Enter}");
    expect(pinned()).toBe("8 · Checks · next");
    await userEvent.keyboard("{Escape}");
    expect(pinned()).toBeNull();
    await userEvent.keyboard(" ");
    expect(pinned()).toBe("8 · Checks · next");
  });

  test("a mark is a button with aria-pressed: pressed while pinned", async () => {
    const shown = strip();
    const mark = within(shown).getByRole("button", { name: "step 3 Start done" });
    expect(mark.getAttribute("aria-pressed")).toBe("false");
    await userEvent.click(mark);
    expect(mark.getAttribute("aria-pressed")).toBe("true");
    await userEvent.click(mark);
    expect(mark.getAttribute("aria-pressed")).toBe("false");
  });

  // The rule: the name stays while the focus is among the marks and goes when it leaves them (a Tab away) as well as on a press elsewhere.
  test("moving the focus out of the marks takes the pinned name away, moving between marks keeps it", async () => {
    const shown = strip();
    const mark = (name: string) => within(shown).getByRole("button", { name });
    await userEvent.click(mark("step 3 Start done"));
    expect(pinned()).toBe("3 · Start · done");
    await userEvent.tab();
    expect(document.activeElement).toBe(mark("step 4 Claim on the board done"));
    expect(pinned()).toBe("3 · Start · done");
    mark("step 15 Clean up next").focus();
    await userEvent.tab();
    expect(shown.contains(document.activeElement)).toBe(false);
    expect(pinned()).toBeNull();
  });

  test("on a phone every mark is a touch target of 44 by 44 px, in two rows of eight; on a desktop one row of sixteen", async () => {
    await page.viewport(390, 844);
    try {
      // The Item panel on a 390px phone: 356px wide, 12px of padding each side.
      render(
        <div style={{ width: "356px", padding: "0 12px" }}>
          <StepStrip label="Step strip">
            <StepStrip.Marks marks={BOARD.marks} />
          </StepStrip>
        </div>,
      );
      const marks = screen.getAllByRole("button").map((button) => button.getBoundingClientRect());
      expect(marks.every(({ width, height }) => width >= 44 && height >= 44), "44 by 44").toBe(true);
      expect([...new Set(marks.map(({ top }) => Math.round(top)))]).toHaveLength(2);
      expect(marks.filter(({ top }) => Math.round(top) === Math.round(marks[0]!.top))).toHaveLength(8);
    } finally {
      cleanup();
      await page.viewport(1440, 900);
    }
    strip();
    const wide = screen.getAllByRole("button").map((button) => Math.round(button.getBoundingClientRect().top));
    expect(new Set(wide).size).toBe(1);
    await page.viewport(...VIEWPORT);
  });
});

describe("the orbit", () => {
  const orbit = () => screen.getByRole("group", { name: "Step strip" }).querySelector("[data-shape=orbit]")!;

  test("only the current step has one: a glint of a path 300 long", () => {
    const shown = strip();

    expect(shown.querySelectorAll("[data-shape=orbit]")).toHaveLength(1);
    expect(orbit().closest("[data-mark]")?.getAttribute("data-mark")).toBe("current");
    expect(orbit().getAttribute("pathLength")).toBe("300");
    expect(getComputedStyle(orbit()).stroke).toBe("rgb(201, 243, 255)");
  });

  test("reduced_motion_stops_the_orbit", async () => {
    strip();
    const session = cdp();
    await session.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: "no-preference" }] });
    try {
      const moving = getComputedStyle(orbit());
      expect([moving.animationName, moving.animationDuration]).toEqual(["state-orbit", "6s"]);
      await session.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: "reduce" }] });
      expect(matchMedia("(prefers-reduced-motion: reduce)").matches).toBe(true);
      expect(getComputedStyle(orbit()).animationName).toBe("none");
      // The ring still says the state.
      expect(getComputedStyle(orbit().previousElementSibling!).stroke).toBe(CYAN);
    } finally {
      await session.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: "no-preference" }] });
    }
  });
});

describe("the box", () => {
  test("says the step and its facts, edged in the colour of its mark", () => {
    const shown = strip();
    const box = shown.querySelector<HTMLElement>("[data-part=step-box]")!;

    expect([...box.children].map((part) => part.textContent)).toEqual(["Step 7 · Implement, tests first", "gh-12 · sonnet · WSL Ubuntu · 14 min on this step"]);
    expect(getComputedStyle(box).borderTopColor).toBe(CYAN);
  });

  test.each<["current" | "yours" | "failed", string]>([
    ["current", CYAN],
    ["yours", GOLD],
    ["failed", RED],
  ])("a %s step's box is edged in its colour", (mark, colour) => {
    render(<StepStrip.Box mark={mark} heading="Step 8 · Checks" facts="3 min on this step" />);

    expect(getComputedStyle(document.querySelector("[data-part=step-box]")!).borderTopColor).toBe(colour);
  });

  test("issue #107: a session above the limit says so on a red line of its own; within it, no line", () => {
    const { unmount } = render(<StepStrip.Box mark="current" heading="Step 7 · Implement, tests first" facts="gh-12 · opus/high · 3 min on this step" limit="above" />);
    const line = document.querySelector<HTMLElement>("[data-part=above-limit]")!;

    expect(line.textContent).toBe("above the limit");
    expect(getComputedStyle(line).color).toBe(RED);
    unmount();

    render(<StepStrip.Box mark="current" heading="Step 7 · Implement, tests first" facts="gh-12 · sonnet/high · 3 min on this step" limit="within" />);
    expect(document.querySelector("[data-part=above-limit]")).toBeNull();
  });
});
