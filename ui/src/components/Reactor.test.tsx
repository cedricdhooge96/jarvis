import { act, screen } from "@testing-library/react";
import { afterEach, expect, test, vi } from "vitest";
import "../index.css";
import type { Item } from "../protocol/generated/Item";
import { FIXED_NOW, mountApp, SAMPLES, seeded, unmountAll } from "./test-support";

/*
 * The App carries no test seam, so this file counts Hive's renders from outside it: the App
 * gets the real (memoised) Hive inside a Profiler, the place the Profiler had in the App before.
 * A Profiler around the whole App would fire on every tick, for the clock's readers.
 */
const hiveRenders = vi.hoisted(() => ({ count: 0 }));
vi.mock("./Hive", async (importOriginal) => {
  const [original, { Profiler }] = await Promise.all([importOriginal<typeof import("./Hive")>(), import("react")]);
  const { Hive } = original;
  return {
    ...original,
    Hive: (props: import("./Hive").HiveProps) => (
      <Profiler id="hive" onRender={() => (hiveRenders.count += 1)}>
        <Hive {...props} />
      </Profiler>
    ),
  };
});

afterEach(unmountAll);

/** A ring circle's dash, as the custom properties `index.css` reads (`--dash`, `--offset`). */
function dashOf(part: string): { dash: string; offset: string } {
  const circle = screen.getByTestId("reactor").querySelector<SVGElement>(`[data-part="${part}"]`);
  if (!circle) {
    throw new Error(`no ${part} in the reactor`);
  }
  return { dash: circle.style.getPropertyValue("--dash"), offset: circle.style.getPropertyValue("--offset") };
}

function hud(): HTMLElement {
  const root = document.querySelector<HTMLElement>("[data-hud]");
  if (!root) {
    throw new Error("no [data-hud]");
  }
  return root;
}

/** The counts line's counts, without its closing "updated hh:mm" (issue #153). */
function counts(): string {
  return (document.querySelector("[data-part=counts]")?.textContent ?? "").replace(/ · updated \d\d:\d\d$/, "");
}

// The reactor reads no clock since the countdown went (user-flow P3 Task 11); the clock's tick still re-renders no Hive.
test("a clock tick does not re-render Hive", async () => {
  const app = mountApp();
  await screen.findByTestId("core");
  const rendersBefore = hiveRenders.count;
  expect(rendersBefore).toBeGreaterThan(0);

  act(() => app.clock.advance(1000));
  act(() => app.clock.advance(1000));
  expect(hiveRenders.count).toBe(rendersBefore);
});

test("Reactor draws the group arcs and the plan windows", async () => {
  mountApp();
  await screen.findByTestId("core");
  expect(arcsOf().length).toBeGreaterThan(0);
  for (const { part } of arcsOf()) {
    expect([...GROUP_PARTS, "arc-needs-you-glow"]).toContain(part);
  }
  expect(dashOf("usage-5h").dash).toBe("894.7 2000");
});

test("each count keeps its number and word on one line: a narrow line breaks between them", async () => {
  mountApp({ fixture: seeded({ items: GROUPED_ITEMS, questions: { "acme-demo-101-1": SAMPLES.choice } }) });
  await screen.findByTestId("core");
  const pairs = [...document.querySelectorAll<HTMLElement>("[data-part=counts] > span:not([data-part=updated])")];
  expect(pairs.map((pair) => pair.textContent?.replace(/^\d+ /, ""))).toEqual(["need you", "working", "waiting", "blocked", "done today"]);
  expect(pairs.map((pair) => getComputedStyle(pair).whiteSpace)).toEqual(Array(5).fill("nowrap"));
});

test("Reactor's rings read their dash from custom properties only", async () => {
  mountApp({ fixture: seeded({ items: GROUPED_ITEMS, questions: { "acme-demo-101-1": SAMPLES.choice } }) });
  await screen.findByTestId("core");
  const circles = [...screen.getByTestId("reactor").querySelectorAll<SVGElement>("circle[style]")];
  expect(circles.length).toBeGreaterThan(0);
  for (const circle of circles) {
    expect([...circle.style].every((name) => name.startsWith("--")), circle.dataset["part"]).toBe(true);
  }
  const done = screen.getByTestId("reactor").querySelector('[data-part="arc-done"]');
  expect(done && getComputedStyle(done).strokeDasharray).toBe("438.2px, 2000px");
});

/*
 * Board 5.1 (D10): the core says how many cells need you, where the countdown was; under the reactor the counts and
 * the usage line `5h <p>% · 7d <p>%`. No wake, so no countdown and no "TO hh:mm". "done today" counts the Items whose
 * history has a merge line (`merged`, `cherry-pick merged`) since local midnight; "blocked" shows only above 0.
 */
test("the_reactor_shows_counts_and_usage_without_a_countdown", async () => {
  const at = (msAgo: number) => String(FIXED_NOW - msAgo);
  const HOUR = 3_600_000;
  const usage = { model: "Opus 5.5", modelId: "claude-opus-5-5", effort: "high", fiveHour: { usedPercentage: 64, resetsAt: "2099-01-01T12:20:00.000Z" }, sevenDay: { usedPercentage: 38, resetsAt: "2099-01-05T09:00:00.000Z" }, at: "2026-10-28T09:00:00.000Z" };
  const items: Record<string, Item> = {
    "acme-demo-101": { ...SAMPLES.item, n: 101, class: "done", worker: null, history: { [at(60_000)]: "merged" } },
    "acme-demo-102": { ...SAMPLES.item, n: 102, class: "done", worker: null, history: { [at(26 * HOUR)]: "merged" } },
    "acme-demo-105": { ...SAMPLES.item, n: 105, class: "done", worker: null, history: { [at(30 * HOUR)]: "cherry-pick merged" } },
    "acme-demo-103": { ...SAMPLES.item, n: 103, class: "cherry-pick", worker: null, history: { [at(2 * 60_000)]: "cherry-pick merged" } },
    "acme-demo-104": { ...SAMPLES.item, n: 104, class: "in-review", worker: { state: "working", port: null, host: "This machine" }, history: {} },
  };
  mountApp({ fixture: seeded({ batch: { ...SAMPLES.batch, agent: usage }, items, questions: { "acme-demo-104-1": { ...SAMPLES.choice, item: "acme-demo-104" } } }) });
  await screen.findByTestId("core");

  expect(screen.queryByTestId("countdown")).toBeNull();
  expect(document.querySelector("[data-part=countdown-to]")).toBeNull();
  expect(screen.getByTestId("core").textContent).toBe("1NEED YOU");
  // #101 and #103 (a cherry-pick, still working) merged today; #102 and #105, done but merged yesterday, are left
  // out. Nothing is blocked, so no blocked count. Issue #102: "working" counts the agents that run; #103's PR waits for a reviewer or CI, which issue #132 counts as "on others" (neither working nor waiting);
  // and #104's cell asks its question: no WORKING cell, so no agent counts as running.
  expect(counts()).toBe("1 need you · 0 working · 1 on others · 0 waiting · 2 done today");
  expect(screen.getByRole("img", { name: "1 need you, 0 working, 1 on others, 0 waiting, 2 done today" })).toBeTruthy();
  // Issue #102: the agents that run against the ticked machines' agents at once, after the usage.
  expect(document.querySelector("[data-part=usage]")?.textContent).toBe("5h 64% · 7d 38% · agents 0 of 2");
  // No model and effort line: the usage is the account's, not one agent's.
  expect(document.querySelector("[data-part=agent]")).toBeNull();
});

/*
 * Board 0.2 (d): the ring's arcs by who must act, clockwise from the top: needs you (gold, breathing, a wider glow
 * under it), working (cyan), waits (slate), problem (red), done (green). Six Items, one QUESTION, one STARTING, one
 * TODO, one BLOCKED and two MERGED: 224.1 px of the ring each, less the 10 px gap.
 */
const GROUPED_ITEMS = Object.fromEntries(
  (
    [
      [101, { class: "todo", worker: null, pr: null }],
      [102, { class: "in-review", worker: { state: "working", port: null }, pr: null }],
      [103, { class: "todo", worker: null, pr: null }],
      [104, { class: "blocked", worker: null, pr: null }],
      [105, { class: "done", worker: null }],
      [106, { class: "done", worker: null }],
    ] as const satisfies readonly (readonly [number, Partial<Item>])[]
  ).map(([n, fields]) => [`acme-demo-${n}`, { ...SAMPLES.item, n, ...fields }]),
);

const GROUP_PARTS = ["arc-needs-you", "arc-working", "arc-waits", "arc-problem", "arc-done"];

/** The arcs of the ring in drawing order: each one's part, class and dash. */
function arcsOf(): { part: string; className: string; dash: string; offset: string }[] {
  return [...screen.getByTestId("reactor").querySelectorAll<SVGElement>(".arcs circle")].map((circle) => ({
    part: circle.dataset["part"] ?? "",
    className: circle.getAttribute("class") ?? "",
    dash: circle.style.getPropertyValue("--dash"),
    offset: circle.style.getPropertyValue("--offset"),
  }));
}

test("five arcs in the board's order and classes", async () => {
  mountApp({ fixture: seeded({ items: GROUPED_ITEMS, questions: { "acme-demo-101-1": SAMPLES.choice } }) });
  await screen.findByTestId("core");
  expect(arcsOf()).toEqual([
    { part: "arc-needs-you-glow", className: "arc arc-glow", dash: "214.1 2000", offset: "0.0" },
    { part: "arc-needs-you", className: "arc arc-needs-you", dash: "214.1 2000", offset: "0.0" },
    { part: "arc-working", className: "arc arc-working", dash: "214.1 2000", offset: "-224.1" },
    { part: "arc-waits", className: "arc arc-waits", dash: "214.1 2000", offset: "-448.2" },
    { part: "arc-problem", className: "arc arc-problem", dash: "214.1 2000", offset: "-672.3" },
    { part: "arc-done", className: "arc arc-done", dash: "438.2 2000", offset: "-896.4" },
  ]);
  const strokes = Object.fromEntries(
    arcsOf().map(({ part }) => [part, getComputedStyle(document.querySelector(`[data-part="${part}"]`)!).stroke]),
  );
  expect(strokes).toEqual({
    "arc-needs-you-glow": "rgb(242, 184, 75)",
    "arc-needs-you": "rgb(242, 184, 75)",
    "arc-working": "rgb(79, 216, 255)",
    "arc-waits": "rgb(58, 82, 102)",
    "arc-problem": "rgb(255, 90, 102)",
    "arc-done": "rgb(91, 227, 154)",
  });
  // The glow is the wider arc under the warm one.
  const width = (part: string) => Number.parseFloat(getComputedStyle(document.querySelector(`[data-part="${part}"]`)!).strokeWidth);
  expect(width("arc-needs-you-glow")).toBe(2 * width("arc-needs-you"));
});

test("a group of zero draws no arc", async () => {
  const items = { ...GROUPED_ITEMS };
  for (const n of [101, 103, 104]) {
    delete items[`acme-demo-${n}`];
  }
  mountApp({ fixture: seeded({ items }) });
  await screen.findByTestId("core");
  // No open Question: no needs-you arc and no glow; no TODO and no BLOCKED: no waits and no problem arc.
  expect(arcsOf().map(({ part }) => part)).toEqual(["arc-working", "arc-done"]);
  expect(arcsOf()).toMatchObject([
    { dash: "438.2 2000", offset: "0.0" },
    { dash: "886.4 2000", offset: "-448.2" },
  ]);
});

test("only the needs-you arc animates", async () => {
  mountApp({ fixture: seeded({ items: GROUPED_ITEMS, questions: { "acme-demo-101-1": SAMPLES.choice } }) });
  await screen.findByTestId("core");
  const animations = Object.fromEntries(
    arcsOf().map(({ part }) => {
      const style = getComputedStyle(document.querySelector(`[data-part="${part}"]`)!);
      return [part, `${style.animationName} ${style.animationDuration}`];
    }),
  );
  expect(animations).toEqual({
    "arc-needs-you-glow": "state-glow 2.4s",
    "arc-needs-you": "state-ring 2.4s",
    "arc-working": "none 0s",
    "arc-waits": "none 0s",
    "arc-problem": "none 0s",
    "arc-done": "none 0s",
  });
});

test("the name says each count", async () => {
  mountApp({ fixture: seeded({ items: GROUPED_ITEMS, questions: { "acme-demo-101-1": SAMPLES.choice } }) });
  await screen.findByTestId("core");
  // The done arc draws both done cells; the line says how many merged today (the sample's history has no merge).
  expect(screen.getByRole("img", { name: "1 need you, 1 working, 1 waiting, 1 blocked, 0 done today" })).toBe(
    screen.getByTestId("reactor").querySelector("svg"),
  );
  expect(counts()).toBe("1 need you · 1 working · 1 waiting · 1 blocked · 0 done today");
  // Final review 8: the ring's name says the counts once; the line under it is for the eye only.
  expect(document.querySelector("[data-part=counts]")).toHaveAttribute("aria-hidden", "true");
});

test("draws the account's usage windows as rings around the reactor, a hot one in red", async () => {
  const agent = {
    model: "Opus 5.5",
    modelId: "claude-opus-5-5",
    effort: "high",
    fiveHour: { usedPercentage: 64, resetsAt: "2099-01-01T12:20:00.000Z" },
    sevenDay: { usedPercentage: 85, resetsAt: "2099-01-05T09:00:00.000Z" },
    at: "2026-10-29T10:28:00.000Z",
  };
  mountApp({ fixture: seeded({ batch: { ...SAMPLES.batch, agent } }) });
  await screen.findByTestId("core");

  expect(hud().dataset["usage"]).toBe("on");
  expect(dashOf("usage-5h").dash).toMatch(/^894\.\d 2000$/);
  expect(dashOf("usage-7d").dash).toMatch(/^1209\.\d 2000$/);
  const usage = document.querySelector("[data-part=usage]");
  expect(usage?.textContent).toBe("5h 64% · 7d 85% · agents 0 of 2");
  const sevenDay = usage?.querySelector('[data-window="7d"]');
  expect(sevenDay?.textContent).toBe("7d 85%");
  expect(sevenDay && getComputedStyle(sevenDay).color).toBe("rgb(255, 90, 102)");
  // Never the bare `hot` class: the core's hot polygon owns it, and its fill flooded the reactor (2026-10-29).
  expect(screen.getByTestId("reactor").querySelector('[data-part="usage-7d"]')?.getAttribute("class")).toBe("usage-value is-hot");
  expect(screen.getByTestId("reactor").querySelector('[data-part="usage-5h"]')?.getAttribute("class")).toBe("usage-value");
});

test("keeps the tick ring and no usage line while Jarvis has written no snapshot", async () => {
  mountApp({ fixture: seeded() });
  await screen.findByTestId("core");
  expect(hud().dataset["usage"]).toBeUndefined();
  expect(document.querySelector("[data-part=usage]")).toBeNull();
  expect(dashOf("usage-5h").dash).toBe("0 2000");
});

test("the counts line ends with the time of the last snapshot, so a frozen page shows", async () => {
  mountApp({ fixture: seeded({ items: { "acme-demo-101": SAMPLES.item } }) });
  await screen.findByTestId("core");
  expect(document.querySelector("[data-part=counts]")?.textContent).toMatch(/ · updated \d\d:\d\d$/);
});
