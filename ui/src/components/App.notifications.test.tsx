import { act, fireEvent, renderHook, screen, waitFor } from "@testing-library/react";
import { page, userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import "../index.css";
import { useNotificationClicks } from "../hooks/useNotifications";
import { SELECTED_KEY } from "./App";
import { mountApp, nextFrames, openSettings, OTHER_ITEM, SAMPLES, seedWith, unmountAll, wakeAt } from "./test-support";

/*
 * A click on a Question's OS notification (spec item 4, the HUD's half): the shell shows the
 * window; the HUD selects the Question's Item and brings its card into view. A Question gone
 * meanwhile does nothing (Review Focus 2), and an open dialog keeps what it holds (Review Focus 6).
 */

afterEach(unmountAll);

const VIEWPORT = [window.innerWidth, window.innerHeight] as const;

/** Item 101 with its open choice 101-1, and item 102 with its own open confirm 102-1. */
const TWO_ITEMS = seedWith({
  items: { "acme-demo-102": OTHER_ITEM },
  questions: { "acme-demo-102-1": { ...SAMPLES.confirm, item: "acme-demo-102", askedAt: wakeAt(0) } },
});

const isSelected = (item: string) => screen.getByTestId(`hex-${item}`).getAttribute("aria-pressed") === "true";
const card = (question: string) => document.querySelector<HTMLElement>(`[data-part="question"] > [data-testid="question-${question}"]`);

/** Mounted on `fixture` with item 102 selected, its card the column's. */
async function withOtherSelected(fixture = TWO_ITEMS) {
  // Selected on an earlier visit, as the HUD keeps it.
  window.localStorage.setItem(SELECTED_KEY, "acme-demo-102");
  const app = mountApp({ fixture });
  await screen.findByTestId("hex-acme-demo-102");
  await waitFor(() => expect(isSelected("acme-demo-102")).toBe(true));
  expect(card("acme-demo-101-1")).toBeNull();
  return app;
}

describe("a notification's click", () => {
  test("selects the Question's Item and brings its card into view", async () => {
    // A short phone window: the Item's panel fills it, so the card starts below the fold.
    await page.viewport(390, 360);
    try {
      const app = await withOtherSelected();

      act(() => app.shellFake.click("acme-demo-101-1"));

      await waitFor(() => expect(isSelected("acme-demo-101")).toBe(true));
      await waitFor(() => expect(card("acme-demo-101-1")).not.toBeNull());
      await nextFrames();
      await nextFrames();
      const box = card("acme-demo-101-1")!.getBoundingClientRect();
      // Its head is on the screen.
      expect(box.top).toBeGreaterThanOrEqual(0);
      expect(box.top).toBeLessThan(window.innerHeight - 40);
    } finally {
      await page.viewport(...VIEWPORT);
    }
  });

  test("while Settings holds a staged change selects the Item behind it and closes nothing", async () => {
    const app = await withOtherSelected();
    await openSettings("repositories");
    fireEvent.change(screen.getByRole("textbox", { name: "Install" }), { target: { value: "npm ci" } });
    const staged = () => document.querySelector("[data-part=apply-bar]")?.getAttribute("data-mode");
    expect(staged()).toBe("staged");

    act(() => app.shellFake.click("acme-demo-101-1"));
    await nextFrames();

    expect(screen.getByRole("dialog", { name: "Settings" }).hasAttribute("open")).toBe(true);
    expect(staged()).toBe("staged");
    await waitFor(() => expect(isSelected("acme-demo-101")).toBe(true));
  });

  test("on a Question answered meanwhile does nothing: no selection moves, no error", async () => {
    const app = await withOtherSelected(seedWith({ items: { "acme-demo-102": OTHER_ITEM }, inbox: [SAMPLES.answer] }));

    act(() => app.shellFake.click("acme-demo-101-1"));
    await nextFrames();

    expect(isSelected("acme-demo-102")).toBe(true);
    expect(screen.queryByTestId("banner")).toBeNull();
  });

  test("on a Question no longer in the state does nothing", async () => {
    const app = await withOtherSelected();

    act(() => app.shellFake.click("acme-demo-101-77"));
    await nextFrames();

    expect(isSelected("acme-demo-102")).toBe(true);
  });

  test("that launched the app, held by the shell before the HUD listened, opens its Question once the snapshot is there", async () => {
    window.localStorage.setItem(SELECTED_KEY, "acme-demo-102");
    mountApp({ fixture: TWO_ITEMS, heldClick: "acme-demo-101-1" });

    await waitFor(() => expect(isSelected("acme-demo-101")).toBe(true));
    expect(card("acme-demo-101-1")).not.toBeNull();
  });

  test("while the add dialog holds unsent text selects the Item behind it and closes nothing", async () => {
    const app = await withOtherSelected();
    await userEvent.click(screen.getByTestId("hex-add"));
    await userEvent.click(screen.getByRole("tab", { name: "Describe" }));
    const field = screen.getByRole("textbox", { name: "Describe the work" });
    await userEvent.type(field, "#130 half typed");

    act(() => app.shellFake.click("acme-demo-101-1"));
    await nextFrames();

    expect(screen.getByRole("dialog").hasAttribute("open")).toBe(true);
    expect((field as HTMLInputElement).value).toBe("#130 half typed");
    expect(document.activeElement).toBe(field);
    await waitFor(() => expect(isSelected("acme-demo-101")).toBe(true));
  });
});

describe("a notification's click, its card in the Questions' scroller", () => {
  // Final review: `nearest` put the card flush on the window's bottom edge inside the scroller.
  test("on a desktop, a card brought up from below keeps the scroller's inside padding under it", async () => {
    await page.viewport(1440, 900);
    try {
      // 101-1 is the oldest of 101's cards, so the last in the column, below the scroller's fold.
      const later = Object.fromEntries(
        [2, 3, 4, 5].map((n) => [`acme-demo-101-${n}`, { ...SAMPLES.confirm, askedAt: wakeAt(n * 1000) }]),
      );
      const app = await withOtherSelected(seedWith({ items: { "acme-demo-102": OTHER_ITEM }, questions: later }));
      // The window's height, as the page's root gives the HUD one (the test's container has none).
      app.view.container.style.height = "900px";

      act(() => app.shellFake.click("acme-demo-101-1"));
      await waitFor(() => expect(isSelected("acme-demo-101")).toBe(true));
      await nextFrames();
      await nextFrames();

      const scroller = document.querySelector<HTMLElement>("[data-part=right-column]")!;
      expect(scroller.scrollTop).toBeGreaterThan(0);
      const gap = scroller.getBoundingClientRect().bottom - card("acme-demo-101-1")!.getBoundingClientRect().bottom;
      expect(gap).toBeGreaterThanOrEqual(19);
    } finally {
      await page.viewport(...VIEWPORT);
    }
  });
});

describe("useNotificationClicks", () => {
  const open = (id: string, item: string | null) => ({ id, item, status: "open" as const });
  const READ = { items: [{ id: "acme-demo-101" }], questions: [open("acme-demo-101-1", "acme-demo-101")] };

  /** A shell that hands each click to its listener, synchronously, as `tauriShell`. */
  function clickingShell() {
    let listener: ((question: string) => void) | null = null;
    const shell = {
      onNotificationClick(next: (question: string) => void) {
        listener = next;
        return () => {
          listener = null;
        };
      },
    };
    return { shell, click: (question: string) => listener?.(question) };
  }

  test("holds a click that comes before the first snapshot, and opens it once the snapshot is there", () => {
    const { shell, click } = clickingShell();
    const opened: unknown[] = [];
    const { rerender } = renderHook(({ read }) => useNotificationClicks(shell as never, read, (target) => opened.push(target)), {
      initialProps: { read: null as typeof READ | null },
    });

    act(() => click("acme-demo-101-1"));
    expect(opened).toEqual([]);

    rerender({ read: READ });
    expect(opened).toEqual([{ kind: "open", item: "acme-demo-101", question: "acme-demo-101-1" }]);
    rerender({ read: { ...READ } });
    expect(opened).toHaveLength(1);
  });

  test("drops a held click whose Question is gone once the snapshot is there", () => {
    const { shell, click } = clickingShell();
    const opened: unknown[] = [];
    const { rerender } = renderHook(({ read }) => useNotificationClicks(shell as never, read, (target) => opened.push(target)), {
      initialProps: { read: null as typeof READ | null },
    });

    act(() => click("acme-demo-101-9"));
    rerender({ read: READ });
    rerender({ read: { ...READ, questions: [...READ.questions, open("acme-demo-101-9", "acme-demo-101")] } });

    expect(opened).toEqual([]);
  });
});
