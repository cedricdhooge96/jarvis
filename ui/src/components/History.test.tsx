import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import "../index.css";
import inboxRequestJson from "../../../fixtures/samples/inbox-request.json";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import { HISTORY_COLLAPSED_KEY } from "./History";
import { mountApp, SAMPLES, seeded, unmountAll } from "./test-support";

afterEach(unmountAll);

const SEED = seeded({ items: { "acme-demo-101": SAMPLES.item }, questions: { "acme-demo-101-1": SAMPLES.choice } });

/** The history box of the shown panel: its head row, then its lines. */
function historyOf(panel: HTMLElement) {
  const list = panel.querySelector<HTMLOListElement>("ol[aria-label=History]")!;
  const box = list.parentElement!;
  const head = box.firstElementChild as HTMLElement;
  return { box, head, list, label: head.firstElementChild as HTMLElement };
}

describe("collapsible history", () => {
  test("starts collapsed to its head row; expanding it is remembered", async () => {
    mountApp({ fixture: SEED });
    const panel = await screen.findByRole("region", { name: "Feature" });
    const { box, head, list, label } = historyOf(panel);

    expect(label.textContent).toMatch(/^History · last \d\d:\d\d$/);
    expect(box.hasAttribute("data-collapsed")).toBe(true);
    expect(list.checkVisibility()).toBe(false);
    const toggle = within(head).getByRole("button", { name: "Show history" });
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    expect(toggle.getAttribute("aria-controls")).toBe(list.id);
    expect(toggle.dataset["action"]).toBe("toggle-history");
    expect(toggle.textContent).toBe("+");

    await userEvent.click(toggle);

    expect(toggle.getAttribute("aria-expanded")).toBe("true");
    expect(toggle.getAttribute("aria-label")).toBe("Hide history");
    expect(toggle.textContent).toBe("−");
    expect(box.hasAttribute("data-collapsed")).toBe(false);
    expect(label.textContent).toBe("History");
    expect(list.checkVisibility()).toBe(true);
    expect(window.localStorage.getItem(HISTORY_COLLAPSED_KEY)).toBe("false");
  });

  test("opens expanded when the viewer expanded it before", async () => {
    window.localStorage.setItem(HISTORY_COLLAPSED_KEY, "false");
    mountApp({ fixture: SEED });
    const panel = await screen.findByRole("region", { name: "Feature" });

    expect(within(panel).getByRole("button", { name: "Hide history" }).getAttribute("aria-expanded")).toBe("true");
  });

  test("the request panel's history starts collapsed too", async () => {
    const request = { id: "1-request", ...inboxRequestJson } as InboxEntry;
    mountApp({ fixture: seeded({ items: { "acme-demo-101": SAMPLES.item }, inbox: [request] }) });
    fireEvent.click(await screen.findByTestId("hex-request-1-request"));
    const panel = await screen.findByRole("region", { name: "Request" });

    await waitFor(() => expect(historyOf(panel).box.hasAttribute("data-collapsed")).toBe(true));
    expect(historyOf(panel).label.textContent).toMatch(/^History · last \d\d:\d\d$/);
  });
});

// Parity fix 10 (board 6.2, `.chip.ok`): a merged Item's history head ends with the green "Merged" chip.
describe("the history head's state chip", () => {
  test("a merged Item's head ends with a square green Merged chip; an Item still open has none", async () => {
    const merged = { ...SAMPLES.item, class: "done" as const, worker: null, history: { "1793352900000": "merged" } };
    mountApp({ fixture: seeded({ items: { "acme-demo-101": merged }, questions: {} }) });
    const panel = await screen.findByRole("region", { name: "Feature" });
    const { head } = historyOf(panel);
    const chip = within(head).getByText("Merged");
    const look = getComputedStyle(chip);
    expect([look.color, look.borderTopColor, look.borderTopWidth, look.clipPath]).toEqual(["rgb(91, 227, 154)", "rgb(91, 227, 154)", "1px", "none"]);
    expect(look.fontFamily).toContain("Share Tech Mono");
    // On the head's right, at its line's height: no touch target in a 24px row.
    expect(chip.getBoundingClientRect().right).toBeGreaterThan(historyOf(panel).label.getBoundingClientRect().right);
    expect(chip.getBoundingClientRect().height).toBeLessThan(30);
    unmountAll();

    mountApp({ fixture: SEED });
    const open = await screen.findByRole("region", { name: "Feature" });
    expect(within(historyOf(open).head).queryByText("Merged")).toBeNull();
  });
});

describe("the history's words (board 6.2, Ruling 2-R6)", () => {
  /** The lines of the shown panel's history, opened: each line's time, mark, hidden word and words. */
  async function linesOf(history: Record<string, string>, worker: typeof SAMPLES.item.worker) {
    window.localStorage.setItem(HISTORY_COLLAPSED_KEY, "false");
    const item = { ...SAMPLES.item, class: "done" as const, worker, history };
    mountApp({ fixture: seeded({ items: { "acme-demo-101": item }, questions: {} }) });
    const panel = await screen.findByRole("region", { name: "Feature" });
    return [...historyOf(panel).list.children].map((line) => {
      const mark = line.querySelector<HTMLElement>("[data-mark]");
      return {
        mark: mark?.dataset["mark"] ?? "",
        sign: mark?.querySelector("[aria-hidden=true]")?.textContent ?? "",
        word: mark?.querySelector(".sr-only")?.textContent ?? "",
        colour: mark ? getComputedStyle(mark).color : "",
        words: line.querySelector("[data-part=words]")?.textContent,
      };
    });
  }

  test("a line the engine wrote reads in the board's words with its mark", async () => {
    const lines = await linesOf(
      { "1793352900000": "merged", "1793352960000": "moved to Done", "1793353020000": "closed #101", "1793353080000": "cleaned up gh-101", "1793353140000": "could not close #101: HTTP 502" },
      { ...SAMPLES.item.worker!, state: "done", host: "WSL Ubuntu" },
    );

    expect(lines).toEqual([
      { mark: "ok", sign: "✓", word: "done", colour: "rgb(91, 227, 154)", words: "merged PR #120" },
      { mark: "ok", sign: "✓", word: "done", colour: "rgb(91, 227, 154)", words: "card moved to Done" },
      { mark: "ok", sign: "✓", word: "done", colour: "rgb(91, 227, 154)", words: "issue #101 closed" },
      { mark: "ok", sign: "✓", word: "done", colour: "rgb(91, 227, 154)", words: "removed the worktree and the branch gh-101 on WSL Ubuntu" },
      { mark: "bad", sign: "✗", word: "failed", colour: "rgb(255, 90, 102)", words: "could not close #101: HTTP 502" },
    ]);
  });

  test("an unknown line reads as written", async () => {
    const lines = await linesOf({ "1793352900000": "worker gh-101 started on :3101", "1793352960000": "kept the worktree of gh-101" }, null);

    expect(lines.map(({ sign, words }) => [sign, words])).toEqual([
      ["", "worker gh-101 started on :3101"],
      ["", "kept the worktree of gh-101"],
    ]);
  });
});
