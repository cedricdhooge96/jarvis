import { act, cleanup, screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import "../index.css";
import { AWAY_SINCE_KEY, SEEN_AT_KEY } from "../model/nextDay";
import type { StripFixture } from "../transport/fixture";
import { FIXED_NOW, item, mountApp, SAMPLES, seeded, unmountAll } from "./test-support";

const HOUR = 3_600_000;

afterEach(() => {
  unmountAll();
  setVisibility("visible");
});

/** The page's visibility as the browser reports it, and its `visibilitychange`. */
function setVisibility(state: "visible" | "hidden"): void {
  Object.defineProperty(document, "visibilityState", { configurable: true, get: () => state });
  act(() => {
    document.dispatchEvent(new Event("visibilitychange"));
  });
}

/**
 * Board 7.1's night: since 2 hours before `FIXED_NOW`, #101 merged, #102 asks the user (its choice Question), #103
 * blocked; #104 merged the day before and stays out.
 */
function night(): StripFixture {
  const at = (ago: number) => String(FIXED_NOW - ago);
  return seeded({
    items: {
      "acme-demo-101": item({ n: 101, class: "done", worker: null, history: { [at(HOUR)]: "merged" } }),
      "acme-demo-102": item({ n: 102, class: "todo", worker: null, pr: null, history: {} }),
      "acme-demo-103": item({ n: 103, class: "todo", pr: null, worker: { ...SAMPLES.item.worker!, state: "blocked" }, history: { [at(HOUR / 2)]: "Worker blocked: tests fail" } }),
      "acme-demo-104": item({ n: 104, class: "done", worker: null, history: { [at(30 * HOUR)]: "merged" } }),
    },
    questions: { "acme-demo-102-1": { ...SAMPLES.choice, item: "acme-demo-102", askedAt: new Date(FIXED_NOW - HOUR / 4).toISOString() } },
  });
}

const strip = () => screen.queryByText("While you were away")?.closest<HTMLElement>("[data-part=next-day]") ?? null;
const cells = () => [...screen.getByTestId("hive").querySelectorAll<HTMLElement>("[data-action=select]")].map((cell) => cell.dataset["item"]).toSorted();

describe("the next-day strip (board 7.1, D8 P3-E A)", () => {
  test("the_strip_shows_after_an_hour_away: the app was closed", async () => {
    window.localStorage.setItem(SEEN_AT_KEY, String(FIXED_NOW - 2 * HOUR));
    mountApp({ fixture: night() });
    await waitFor(() => expect(strip()).not.toBeNull());
    // Each count keeps its words on one line (no-break spaces).
    expect(strip()!.textContent).toMatch(/^While you were awayShowClose the strip\(since\s\d\d:\d\d\): 1\u00a0merged · 1\u00a0needs\u00a0you · 1\u00a0blocked$/);
    // D17 U4 B (board 7.1): first in the right column, above the Item panel and Needs you.
    const column = screen.getByRole("region", { name: "Question" });
    expect(column.querySelector("[data-part=right-column]")!.firstElementChild).toBe(strip());
    const panel = column.querySelector("[data-part=tldr]")!;
    expect(strip()!.compareDocumentPosition(panel) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(strip()!.getBoundingClientRect().bottom).toBeLessThanOrEqual(panel.getBoundingClientRect().top);
  });

  test("under an hour away, no strip; a page that never saw the HUD has none either", async () => {
    window.localStorage.setItem(SEEN_AT_KEY, String(FIXED_NOW - HOUR + 60_000));
    mountApp({ fixture: night() });
    await screen.findByTestId("hive");
    expect(strip()).toBeNull();
    // A new page: the viewer's storage stays.
    cleanup();
    window.localStorage.removeItem(SEEN_AT_KEY);
    mountApp({ fixture: night() });
    await screen.findByTestId("hive");
    expect(strip()).toBeNull();
    expect(window.localStorage.getItem(SEEN_AT_KEY)).toBe(String(FIXED_NOW));
  });

  test("the window was hidden an hour, or the machine slept an hour: the strip shows when the HUD is seen again", async () => {
    const app = mountApp({ fixture: night() });
    await screen.findByTestId("hive");
    setVisibility("hidden");
    act(() => app.clock.advance(2 * HOUR));
    // While the window is hidden, #102 merges.
    act(() => app.transport.apply({ items: { "acme-demo-102": { class: "done", history: { [String(FIXED_NOW + HOUR)]: "merged" } } } }));
    expect(strip()).toBeNull();
    setVisibility("visible");
    await waitFor(() => expect(strip()).not.toBeNull());
    await userEvent.click(within(strip()!).getByRole("button", { name: "Close the strip" }));
    // A machine that slept: its next tick comes two hours after the last, and #104 merged in the night.
    act(() => app.transport.apply({ items: { "acme-demo-104": { history: { [String(FIXED_NOW + 3 * HOUR)]: "merged" } } } }));
    act(() => app.clock.advance(2 * HOUR));
    await waitFor(() => expect(strip()).not.toBeNull());
  });

  test("the shell hid its window an hour while the page still said visible: the strip shows when it is shown again (Ruling R26)", async () => {
    const app = mountApp({ fixture: night() });
    await screen.findByTestId("hive");
    act(() => app.shellFake.windowView(false));
    act(() => app.clock.advance(2 * HOUR));
    act(() => app.transport.apply({ items: { "acme-demo-102": { class: "done", history: { [String(FIXED_NOW + HOUR)]: "merged" } } } }));
    // Hidden, no tick or snapshot counts the HUD as seen.
    expect(strip()).toBeNull();
    expect(window.localStorage.getItem(SEEN_AT_KEY)).toBe(String(FIXED_NOW));
    act(() => app.shellFake.windowView(true));
    await waitFor(() => expect(strip()).not.toBeNull());
  });

  test("the_strip_stays_until_show_or_close", async () => {
    window.localStorage.setItem(SEEN_AT_KEY, String(FIXED_NOW - 2 * HOUR));
    mountApp({ fixture: night() });
    await waitFor(() => expect(strip()).not.toBeNull());
    // A reload keeps it: the break is kept until Show or ✕.
    // A new page: the viewer's storage stays.
    cleanup();
    mountApp({ fixture: night() });
    await waitFor(() => expect(strip()).not.toBeNull());
    await userEvent.click(within(strip()!).getByRole("button", { name: "Close the strip" }));
    await waitFor(() => expect(strip()).toBeNull());
    // A new page: the viewer's storage stays.
    cleanup();
    mountApp({ fixture: night() });
    await screen.findByTestId("hive");
    expect(strip()).toBeNull();
  });

  test("show_filters_the_hive: to the strip's Items under the away chip, until another chip", async () => {
    window.localStorage.setItem(SEEN_AT_KEY, String(FIXED_NOW - 2 * HOUR));
    mountApp({ fixture: night() });
    await waitFor(() => expect(strip()).not.toBeNull());
    expect(cells()).toEqual(["acme-demo-101", "acme-demo-102", "acme-demo-103", "acme-demo-104"]);
    await userEvent.click(within(strip()!).getByRole("button", { name: "Show" }));
    await waitFor(() => expect(strip()).toBeNull());
    expect(cells()).toEqual(["acme-demo-101", "acme-demo-102", "acme-demo-103"]);
    const chips = screen.getByRole("radiogroup", { name: "Show" });
    expect(within(chips).getByRole("radio", { name: "while away · 3" })).toHaveAttribute("aria-checked", "true");
    await userEvent.click(within(chips).getByRole("radio", { name: "All" }));
    await waitFor(() => expect(cells()).toHaveLength(4));
    expect(within(chips).queryByRole("radio", { name: /^while away/ })).toBeNull();
  });

  test("a break with nothing new shows no strip and is forgotten", async () => {
    window.localStorage.setItem(SEEN_AT_KEY, String(FIXED_NOW - 2 * HOUR));
    mountApp({ fixture: seeded({ items: { "acme-demo-104": item({ n: 104, class: "done", worker: null, history: {} }) } }) });
    await screen.findByTestId("hive");
    await waitFor(() => expect(window.localStorage.getItem(AWAY_SINCE_KEY)).toBe(""));
    expect(strip()).toBeNull();
  });
});
