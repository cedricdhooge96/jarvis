import { cleanup, render, screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, describe, expect, test, vi } from "vitest";
import "../index.css";
import { REPORTS_SHOWN_KEY } from "../model/batchMenu";
import { reportView } from "../model/batchReport";
import { BatchReport } from "./BatchReport";
import type { Batch } from "../protocol/generated/Batch";
import type { InboxDoc } from "../protocol/generated/InboxDoc";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { Item } from "../protocol/generated/Item";
import type { StripFixture } from "../transport/fixture";
import { atWindow, DESKTOP_WINDOW, item, mountApp, PHONE_WINDOW, seeded, unmountAll, type Mounted } from "./test-support";

afterEach(() => {
  unmountAll();
  vi.restoreAllMocks();
});

/** The inbox docs the HUD wrote. */
function written(app: Mounted): InboxDoc[] {
  return app.transport.sent.flatMap((request) => (request.type === "inbox.add" ? [request.doc] : []));
}

/**
 * Board 6.3's batches: epic #40 (`b2`) done with #102 merged, #110 skipped and #33 left blocked; iteration 12 (`run`)
 * open with #105 merged and all done for now; and `b4` (label ui) open with #120 at work.
 */
function boardBatches({ inbox = [] }: { inbox?: InboxEntry[] } = {}): StripFixture {
  const items: Record<string, Item> = {
    "acme-demo-102": item({ n: 102, title: "Add CSV export", class: "done", batch: "b2", worker: null }),
    "acme-demo-110": item({ n: 110, title: "Archive old orders", class: "skipped", batch: "b2", worker: null, pr: null }),
    "acme-demo-33": item({ n: 33, title: "Log slow queries", class: "blocked", batch: "b2", worker: null, pr: null, next: "the migration conflicts with #29" }),
    "acme-demo-105": item({ n: 105, title: "Retry failed exports", class: "done", batch: "run", worker: null }),
    "acme-demo-120": item({ n: 120, title: "Empty state text", class: "in-review", batch: "b4" }),
  };
  const fixture = seeded({ items, inbox });
  const run = fixture.hud.workspace.batches["run"]!;
  const batch = (fields: Partial<Batch> & Pick<Batch, "id" | "name">): Batch => ({ ...run, ...fields });
  fixture.hud.workspace.batches = {
    b2: batch({ id: "b2", name: "epic #40", mark: "E40", source: { type: "epic", ref: "acme/demo#40" }, state: "done", beganAt: Date.parse(fixture.now) - 2 * 86_400_000 - 3 * 3_600_000, doneAt: fixture.now }),
    run: batch({ id: "run", name: "iteration 12", mark: "I12", source: { type: "iteration", project: "acme/6", query: "iteration:@current" }, iteration: 12, beganAt: Date.parse(fixture.now) - 3_600_000 }),
    b4: batch({ id: "b4", name: "label ui", mark: "UI", source: { type: "label", repo: "acme/demo", label: "ui" }, beganAt: Date.parse(fixture.now) - 60_000 }),
  };
  fixture.reports = { b2: { decisions: { starts: 9, plans: 5, qa: 4, merges: 3, medianWaitSecs: 360 }, sessions: 11, escalations: 2, usage: { fiveHour: 71, weekRise: 18 } } };
  return fixture;
}

/** The fixture's clock moved by `ms`, as an ISO time. */
const fixtureTime = (ms: number) => new Date(Date.parse(boardBatches().now) + ms).toISOString();

const report = () => screen.findByRole("region", { name: "BATCH epic #40 · DONE" });
const batches = () => screen.getByRole("region", { name: "Batches" });

describe("the batch report (board 6.3, D9 P3-F A)", () => {
  // D17 U2 C: the report keeps its place under Needs you (R27) and scrolls into view once, when it opens by itself.
  test("a_report_that_opens_by_itself_scrolls_into_view_once on a desktop", async () => {
    const scrolled: Element[] = [];
    // The Batches list's scrolls, counted when they happen (a folded report's node leaves the page).
    let inBatches = 0;
    vi.spyOn(Element.prototype, "scrollIntoView").mockImplementation(function (this: Element) {
      scrolled.push(this);
      inBatches += this.closest("[data-part=batches]") === null ? 0 : 1;
    });
    await atWindow(DESKTOP_WINDOW, async () => {
      mountApp({ fixture: boardBatches() });
      const shown = await report();
      await waitFor(() => expect(scrolled.filter((element) => element === shown || element.contains(shown))).toHaveLength(1));
      // Folded and opened again by its chip: the viewer chose it, so nothing scrolls.
      const chip = within(batches()).getByRole("button", { name: /^epic #40/ });
      await userEvent.click(chip);
      await userEvent.click(chip);
      await report();
      expect(inBatches).toBe(1);
    });
  });

  // Ruling R49: on a phone U1's "queue first" wins: a report that opens by itself stays where it is, out of sight.
  test("on a phone a report that opens by itself does not scroll into view", async () => {
    const scrolled: Element[] = [];
    vi.spyOn(Element.prototype, "scrollIntoView").mockImplementation(function (this: Element) {
      scrolled.push(this);
    });
    await atWindow(PHONE_WINDOW, async () => {
      mountApp({ fixture: boardBatches() });
      const shown = await report();
      // The report opened (its chip says so) and nothing brought it into view.
      expect(shown).toBeInTheDocument();
      await new Promise((resolve) => setTimeout(resolve, 50));
      expect(scrolled.filter((element) => element === shown || element.contains(shown))).toEqual([]);
    });
  });

  test("a_done_batch_opens_its_report_once", async () => {
    mountApp({ fixture: boardBatches() });
    await report();
    // Its chip is green and open (3/3: #33, blocked in the done batch, was left blocked: the engine counts it ended, R15);
    // the report is kept as opened in the viewer's storage.
    const chip = within(batches()).getByRole("button", { name: /^epic #40 · 3\/3 · done/ });
    expect(chip).toHaveAttribute("aria-expanded", "true");
    expect(chip.dataset["tone"]).toBe("done");
    expect(JSON.parse(window.localStorage.getItem(REPORTS_SHOWN_KEY) ?? "[]")).toEqual(["b2"]);
    // A new page does not open it again; its chip does.
    // A new page: the viewer's storage stays.
    cleanup();
    mountApp({ fixture: boardBatches() });
    const again = await within(await screen.findByRole("region", { name: "Batches" })).findByRole("button", { name: /^epic #40/ });
    expect(again).toHaveAttribute("aria-expanded", "false");
    expect(screen.queryByRole("region", { name: "BATCH epic #40 · DONE" })).toBeNull();
    await userEvent.click(again);
    await report();
  });

  test("two done batches: one report opens at a time, the next once the first is folded; each kept as opened only when it opened (I1)", async () => {
    const fixture = boardBatches();
    fixture.hud.workspace.batches["run"] = { ...fixture.hud.workspace.batches["run"]!, state: "done", doneAt: fixture.now };
    mountApp({ fixture });
    await report();
    expect(screen.queryByRole("region", { name: /^BATCH iteration 12/ })).toBeNull();
    expect(JSON.parse(window.localStorage.getItem(REPORTS_SHOWN_KEY) ?? "[]")).toEqual(["b2"]);
    await userEvent.click(within(batches()).getByRole("button", { name: /^epic #40/ }));
    expect(await screen.findByRole("region", { name: "BATCH iteration 12 · DONE" })).toBeVisible();
    expect(JSON.parse(window.localStorage.getItem(REPORTS_SHOWN_KEY) ?? "[]")).toEqual(["b2", "run"]);
  });

  test("after Close the batch in the first report, the next done report opens by itself (N1)", async () => {
    const fixture = boardBatches();
    fixture.hud.workspace.batches["run"] = { ...fixture.hud.workspace.batches["run"]!, state: "done", doneAt: fixture.now };
    mountApp({ fixture });
    const first = await report();
    await userEvent.click(within(first).getByRole("button", { name: "Close the batch" }));
    expect(await screen.findByRole("region", { name: "BATCH iteration 12 · DONE" })).toBeVisible();
    // b2 is closed and gone from the list, so only run is kept as opened.
    expect(JSON.parse(window.localStorage.getItem(REPORTS_SHOWN_KEY) ?? "[]")).toEqual(["run"]);
  });

  test("the_report_shows_counts_decisions_and_left_behind", async () => {
    const app = mountApp({ fixture: boardBatches() });
    const card = await report();
    expect(within(card).getByText("2 days 3 h")).toBeVisible();
    const tallies = [...card.querySelectorAll("[data-tally]")].map((tally) => [tally.querySelector("dd")?.textContent, tally.querySelector("dt")?.textContent]);
    expect(tallies).toEqual([
      ["1", "merged"],
      ["1", "skipped"],
      ["1", "blocked"],
    ]);
    expect(within(card).getByText("You decided 21 times: 9 starts, 5 plans, 4 QA rounds, 3 merges. Median wait for you: 6 min.")).toBeVisible();
    expect(within(card).getByText("11 sessions, 2 escalations.")).toBeVisible();
    expect(within(card).getByText("5h window peak 71 %, week +18 %.")).toBeVisible();
    const toggle = within(card).getByRole("button", { name: "Items (3)" });
    if (toggle.getAttribute("aria-expanded") === "false") {
      await userEvent.click(toggle);
    }
    const rows = within(card).getAllByRole("listitem").filter((row) => row.dataset["item"]);
    expect(rows.map((row) => row.dataset["item"])).toEqual(["acme-demo-102", "acme-demo-110", "acme-demo-33"]);
    expect(within(rows[0]!).getByRole("link", { name: "PR #120" })).toHaveAttribute("href", "https://github.com/acme/demo/pull/120");
    expect(rows.map((row) => row.querySelector("[data-outcome]")?.textContent)).toEqual(["merged", "skipped", "blocked"]);
    // Board 6.3's FAILS: a blocked Item says why, with its Retry.
    expect(within(rows[2]!).getByText("the migration conflicts with #29")).toBeVisible();
    await userEvent.click(within(rows[2]!).getByRole("button", { name: "Retry" }));
    await waitFor(() => expect(written(app)).toEqual([expect.objectContaining({ kind: "command", type: "retry", item: "acme-demo-33" })]));
    expect(within(card).getByText("Left behind: nothing. All worktrees and branches removed.")).toBeVisible();
  });

  test("copy_as_text_copies_the_report", async () => {
    const copied = vi.spyOn(navigator.clipboard, "writeText").mockResolvedValue(undefined);
    mountApp({ fixture: boardBatches() });
    const card = await report();
    await userEvent.click(within(card).getByRole("button", { name: "Copy as text" }));
    await waitFor(() => expect(copied).toHaveBeenCalledOnce());
    expect(copied.mock.calls[0]![0].split("\n").slice(0, 3)).toEqual([
      "BATCH epic #40 · DONE · 2 days 3 h",
      "1 merged · 1 skipped · 1 blocked",
      "You decided 21 times: 9 starts, 5 plans, 4 QA rounds, 3 merges. Median wait for you: 6 min.",
    ]);
    expect(await within(card).findByRole("status")).toHaveTextContent("Copied.");
  });

  test("close_sends_close", async () => {
    const app = mountApp({ fixture: boardBatches() });
    const card = await report();
    await userEvent.click(within(card).getByRole("button", { name: "Close the batch" }));
    await waitFor(() => expect(written(app)).toEqual([expect.objectContaining({ kind: "batchSettings", batch: "b2", close: true, newItems: null })]));
    // Closed, the batch has no report; it stays in the list, closed, for its Remove (issue #14).
    await waitFor(() => expect(screen.queryByRole("region", { name: "BATCH epic #40 · DONE" })).toBeNull());
    expect(within(batches()).getByRole("button", { name: /^epic #40 · closed/ })).toBeVisible();
  });

  test("all_done_for_now_opens_the_report_on_close", async () => {
    window.localStorage.setItem(REPORTS_SHOWN_KEY, JSON.stringify(["b2"]));
    const app = mountApp({ fixture: boardBatches() });
    // Its chip in the right column says so; a growing source's batch does not open its report by itself.
    expect(await within(await screen.findByRole("region", { name: "Batches" })).findByRole("button", { name: /^iteration 12 · 1\/1 · all done for now/ })).toBeVisible();
    expect(screen.queryByRole("region", { name: /^BATCH iteration 12/ })).toBeNull();
    // Issue #35: its menu opens from the cog on its chip over the hive; its Close shows the report first.
    await userEvent.click(await screen.findByRole("button", { name: "Settings of iteration 12" }));
    const menu = await waitFor(() => document.querySelector<HTMLElement>("[data-part=batch-menu][data-batch=run]")!);
    await userEvent.click(within(menu).getByRole("button", { name: "Close the batch" }));
    const card = await screen.findByRole("region", { name: "BATCH iteration 12 · ALL DONE FOR NOW" });
    expect(written(app)).toEqual([]);
    await userEvent.click(within(card).getByRole("button", { name: "Close the batch" }));
    await waitFor(() => expect(written(app)).toEqual([expect.objectContaining({ kind: "batchSettings", batch: "run", close: true })]));
  });
});

// Final review M5: a list or an epic with no Item of its own is done at once; its report says there was nothing to do,
// with no Items toggle, and Close the batch.
test("a done batch whose report has no Item reads nothing to do", async () => {
  const fixture = boardBatches();
  for (const id of ["acme-demo-102", "acme-demo-110", "acme-demo-33"]) {
    delete fixture.hud.items[id];
  }
  mountApp({ fixture });
  const card = await report();
  expect(within(card).getByText("Nothing to do: the source has no Item of its own.")).toHaveAttribute("data-part", "nothing-to-do");
  expect(within(card).queryByRole("button", { name: /^Items/ })).toBeNull();
  expect(within(card).getByRole("button", { name: "Close the batch" })).toBeVisible();
});

test("the Item rows fold behind Items (n) on a desktop, so the queue stays in view (P3-F A); a phone shows them", async () => {
  await atWindow(DESKTOP_WINDOW, async () => {
    mountApp({ fixture: boardBatches() });
    const card = await report();
    const toggle = within(card).getByRole("button", { name: "Items (3)" });
    expect(toggle).toHaveAttribute("aria-expanded", "false");
    expect(within(card).queryByRole("list", { name: "Each Item" })).toBeNull();
    expect(within(card).getByRole("button", { name: "Close the batch" })).toBeVisible();
    await userEvent.click(toggle);
    expect(within(card).getByRole("list", { name: "Each Item" })).toBeVisible();
  });
  unmountAll();
  await atWindow(PHONE_WINDOW, async () => {
    mountApp({ fixture: boardBatches() });
    const card = await report();
    expect(within(card).getByRole("button", { name: "Items (3)" })).toHaveAttribute("aria-expanded", "true");
    expect(within(card).getByRole("list", { name: "Each Item" })).toBeVisible();
  });
});

// Issue #90: an Item done without a PR (a result that is not code) reads NO PR, with why and each write as a link, and
// no Retry. The fixture engine cannot end an Item so (the report is the engine's), so the view is built here.
test("an Item done without a PR shows NO PR, why it needed no code and each write it reported", async () => {
  const writes = ["https://github.com/acme/demo/issues/41", "https://github.com/acme/demo/issues/42"];
  const view = reportView(
    {
      batch: "b2",
      tookSecs: 600,
      merged: 0,
      skipped: 0,
      blocked: 0,
      closed: 0,
      noPr: 1,
      decisions: { starts: 1, plans: 0, qa: 0, merges: 0, medianWaitSecs: null },
      sessions: 1,
      escalations: 0,
      aboveLimit: 0,
      usage: null,
      tokens: 0,
      items: [{ item: "acme-demo-40", title: "File the sub-issues", pr: null, outcome: "noPr", reason: "only issues.", writes, ranOn: null, aboveLimit: false, tokens: 0, steps: [] }],
      leftBehind: [],
      byHand: [],
    },
    { name: "epic #40", state: "done" },
    new Map([["acme-demo-40", { n: 40 }]]),
  );
  // A phone shows the rows unfolded.
  await atWindow(PHONE_WINDOW, () => {
    render(<BatchReport view={view} id="report-b2" writable closing={false} retrying={() => false} onRetry={() => {}} onClose={() => {}} copy={() => Promise.resolve()} />);
    const row = screen.getByRole("list", { name: "Each Item" }).querySelector<HTMLElement>("[data-item=\"acme-demo-40\"]")!;
    expect(within(row).getByText("no PR")).toHaveAttribute("data-outcome", "noPr");
    expect(within(row).getByText("only issues.")).toBeVisible();
    expect(within(row).getAllByRole("link").map((link) => link.getAttribute("href"))).toEqual(writes);
    expect(within(row).queryByRole("button", { name: "Retry" })).toBeNull();
  });
});

// Issue #96: the report shows the tokens of the batch (a fact) and of each Item and step (a line under its row).
test("the report shows the batch's tokens and each Item's tokens per step", async () => {
  const view = reportView(
    {
      batch: "b2",
      tookSecs: 600,
      merged: 1,
      skipped: 0,
      blocked: 0,
      closed: 0,
      noPr: 0,
      decisions: { starts: 1, plans: 0, qa: 0, merges: 0, medianWaitSecs: null },
      sessions: 1,
      escalations: 0,
      aboveLimit: 0,
      usage: null,
      tokens: 12_000,
      items: [
        {
          item: "acme-demo-41",
          title: "Add CSV export",
          pr: null,
          outcome: "merged",
          reason: null,
          writes: [],
          ranOn: null,
          aboveLimit: false,
          tokens: 12_000,
          steps: [{ step: "implement", tokens: 12_000 }],
        },
      ],
      leftBehind: [],
      byHand: [],
    },
    { name: "epic #40", state: "done" },
    new Map([["acme-demo-41", { n: 41 }]]),
  );
  await atWindow(PHONE_WINDOW, () => {
    render(<BatchReport view={view} id="report-b2" writable closing={false} retrying={() => false} onRetry={() => {}} onClose={() => {}} copy={() => Promise.resolve()} />);
    expect(screen.getByText("12k tokens in the agent sessions.")).toBeVisible();
    const row = screen.getByRole("list", { name: "Each Item" }).querySelector<HTMLElement>("[data-item=\"acme-demo-41\"]")!;
    expect(within(row).getByText("12k tokens: 7 Implement, tests first 12k")).toHaveAttribute("data-part", "tokens");
  });
});

// Issue #154: the steps a person did outside the flow are a section of the report, one row each, with Copy as RCA row.
test("the report lists each step done by hand with a Copy as RCA row; with none it says so", async () => {
  const base = {
    batch: "b2",
    tookSecs: 600,
    merged: 1,
    skipped: 0,
    blocked: 0,
    closed: 0,
    noPr: 0,
    decisions: { starts: 1, plans: 0, qa: 0, merges: 0, medianWaitSecs: null },
    sessions: 1,
    escalations: 0,
    aboveLimit: 0,
    usage: null,
    tokens: 0,
    items: [{ item: "acme-demo-41", title: "Add CSV export", pr: null, outcome: "merged" as const, reason: null, writes: [], ranOn: null, aboveLimit: false, tokens: 0, steps: [] }],
    leftBehind: [],
  };
  const items = new Map([["acme-demo-41", { n: 41 }]]);
  const at = "2026-10-28T10:05:00.000Z";
  const view = reportView({ ...base, byHand: [{ item: "acme-demo-41", step: "retry", what: "Pressed Retry", at }] }, { name: "epic #40", state: "done" }, items, null, Date.parse(at));
  const copy = vi.fn(() => Promise.resolve());
  await atWindow(PHONE_WINDOW, async () => {
    render(<BatchReport view={view} id="report-b2" writable closing={false} retrying={() => false} onRetry={() => {}} onClose={() => {}} copy={copy} />);
    expect(screen.getByRole("button", { name: "Done by hand (1)" })).toHaveAttribute("aria-expanded", "true");
    const row = screen.getByRole("list", { name: "Done by hand" }).querySelector<HTMLElement>("[data-item=\"acme-demo-41\"]")!;
    expect(within(row).getByText("#41")).toBeVisible();
    expect(within(row).getByText("Pressed Retry")).toBeVisible();
    expect(screen.queryByText("Done by hand: nothing. Every step ran in the flow.")).toBeNull();
    await userEvent.click(within(row).getByRole("button", { name: "Copy as RCA row of #41" }));
    expect(copy).toHaveBeenCalledWith(view.byHand[0]!.rca);
    expect(view.byHand[0]!.rca).toMatch(/^\| \? \| Pressed Retry \(.+\) \| 41 \| \? \| \? \|$/);
    await screen.findByText("Copied.");
  });
  cleanup();
  const none = reportView({ ...base, byHand: [] }, { name: "epic #40", state: "done" }, items);
  await atWindow(PHONE_WINDOW, () => {
    render(<BatchReport view={none} id="report-b2" writable closing={false} retrying={() => false} onRetry={() => {}} onClose={() => {}} copy={copy} />);
    expect(screen.getByText("Done by hand: nothing. Every step ran in the flow.")).toBeVisible();
    expect(screen.queryByRole("list", { name: "Done by hand" })).toBeNull();
  });
});

// D17 U7 A (board 7.2): a batch's board error and a refused new batch are framed rows, a red edge on a dark red fill.
test("a_board_error_and_a_refused_batch_are_framed_rows", async () => {
  window.localStorage.setItem(REPORTS_SHOWN_KEY, JSON.stringify(["b2"]));
  const fixture = boardBatches({
    inbox: [
      {
        id: "1793354300000-newBatch-r1",
        kind: "newBatch",
        source: { type: "epic", ref: "acme/demo#52" },
        name: null,
        newItems: "ask",
        toggles: { copilot: true },
        at: fixtureTime(-120_000),
        doneAt: fixtureTime(-60_000),
        note: "acme/demo#52 is not an epic",
        batch: null,
      } as unknown as InboxEntry,
    ],
  });
  fixture.hud.workspace.batches["run"] = { ...fixture.hud.workspace.batches["run"]!, boardError: "the iteration acme/6 is gone" } as Batch;
  mountApp({ fixture });
  const list = await screen.findByRole("region", { name: "Batches" });
  const [error, refused] = await waitFor(() => {
    const found = [list.querySelector<HTMLElement>("[data-part=batch-board-error]"), list.querySelector<HTMLElement>("[data-part=batch-refused]")];
    expect(found.every((element) => element !== null)).toBe(true);
    return found as HTMLElement[];
  });
  for (const row of [error!, refused!]) {
    const look = getComputedStyle(row);
    expect([look.borderTopWidth, look.borderTopColor], row.dataset["part"]).toEqual(["1px", "rgb(255, 90, 102)"]);
    expect(look.backgroundColor, row.dataset["part"]).not.toBe("rgba(0, 0, 0, 0)");
  }
  // The refusal keeps its ✕ inside its frame.
  expect(refused!.contains(within(refused!).getByRole("button", { name: "Close the note" }))).toBe(true);
});

describe("each batch's own menu, from the cog on its chip over the hive (Ruling R19, issue #35)", () => {
  /** The cog on batch `name`'s chip over the hive. */
  const cog = (name: string) => screen.findByRole("button", { name: `Settings of ${name}` });
  const menuOf = (batch: string) => document.querySelector<HTMLElement>(`[data-part=batch-menu][data-batch=${batch}]`);

  test("the cog opens the menu under the chips and a press on the chip still filters; the rule for new Items acts at once", async () => {
    window.localStorage.setItem(REPORTS_SHOWN_KEY, JSON.stringify(["b2"]));
    const app = mountApp({ fixture: boardBatches() });
    const settings = await cog("label ui");
    expect(settings).toHaveAttribute("aria-expanded", "false");
    await userEvent.click(settings);
    const menu = await waitFor(() => menuOf("b4")!);
    expect(settings).toHaveAttribute("aria-expanded", "true");
    expect(settings.getAttribute("aria-controls")).toBe(menu.id);
    // Over the hive, not in the right column; with no agents at once of its own (the machine's is the one limit).
    expect(menu.closest("[data-part=batches]")).toBeNull();
    expect(within(menu).queryByRole("spinbutton")).toBeNull();
    expect(within(menu).queryByText(/agents at once/i)).toBeNull();
    // A press on the chip filters the hive, as before; the menu stays open.
    const chip = screen.getByRole("radio", { name: /^label ui/ });
    await userEvent.click(chip);
    expect(chip).toHaveAttribute("aria-checked", "true");
    expect(menuOf("b4")).not.toBeNull();
    await userEvent.click(within(menu).getByRole("radio", { name: "Start" }));
    await waitFor(() => expect(written(app)).toEqual([expect.objectContaining({ kind: "batchSettings", batch: "b4", newItems: "start", close: false })]));
    expect(written(app)[0]).not.toHaveProperty("agentsAtOnce");
    // The engine keeps the newest taken change of a batch only (P3 Task 6), as the fake does.
    await waitFor(() => expect(app.transport.inbox().map((entry) => entry.kind === "batchSettings" && entry.newItems)).toEqual(["start"]));
    // The cog shuts it again; a live batch has no chip in the right column (its menu is the cog's).
    await userEvent.click(settings);
    expect(menuOf("b4")).toBeNull();
    expect(within(batches()).queryByRole("button", { name: /^label ui/ })).toBeNull();
  });

  test("close asks first while Items are not done: they go on as loose work (Ruling R16)", async () => {
    window.localStorage.setItem(REPORTS_SHOWN_KEY, JSON.stringify(["b2"]));
    const app = mountApp({ fixture: boardBatches() });
    await userEvent.click(await cog("label ui"));
    const menu = await waitFor(() => menuOf("b4")!);
    await userEvent.click(within(menu).getByRole("button", { name: "Close the batch" }));
    const dialog = await screen.findByRole("dialog", { name: "Close label ui?" });
    // Issue #14: what stops, then what goes on: #120's Worker runs on as loose work.
    expect(within(dialog).getByText("1 Worker runs on as loose work.")).toBeVisible();
    expect(written(app)).toEqual([]);
    await userEvent.click(within(dialog).getByRole("button", { name: "Close the batch" }));
    await waitFor(() => expect(written(app)).toEqual([expect.objectContaining({ kind: "batchSettings", batch: "b4", close: true })]));
    await waitFor(() => expect(within(batches()).getByRole("button", { name: /^label ui · closed/ })).toBeVisible());
  });

  test("close offers to drop the open Questions of the Items that did not start, and says what stops (issue #14)", async () => {
    window.localStorage.setItem(REPORTS_SHOWN_KEY, JSON.stringify(["b2"]));
    const fixture = boardBatches();
    fixture.hud.items["acme-demo-121"] = { ...fixture.hud.items["acme-demo-120"]!, n: 121, title: "Fix the footer", class: "todo", batch: "b4", worker: null, pr: null };
    fixture.hud.questions["acme-demo-121-1"] = { kind: "choice", item: "acme-demo-121", question: "Which footer?", evidence: "", options: ["Top", "Bottom"], draft: null, askedAt: fixture.now } as never;
    const app = mountApp({ fixture });
    await userEvent.click(await cog("label ui"));
    const menu = await waitFor(() => menuOf("b4")!);
    await userEvent.click(within(menu).getByRole("button", { name: "Close the batch" }));
    const dialog = await screen.findByRole("dialog", { name: "Close label ui?" });
    const detail = dialog.querySelector<HTMLElement>("[data-part=confirm-detail]")!;
    expect(detail).toHaveTextContent("Jarvis stops the start of 1 Item. 1 Worker runs on as loose work. 1 Item waits for your Yes. 1 open Question stays.");
    await userEvent.click(within(dialog).getByRole("switch", { name: /Drop their open Questions/ }));
    expect(detail).toHaveTextContent("Jarvis stops the rating and the start of 1 Item: it stays in the closed batch. 1 Worker runs on as loose work. 1 open Question goes.");
    await userEvent.click(within(dialog).getByRole("button", { name: "Close the batch" }));
    await waitFor(() => expect(written(app)).toEqual([expect.objectContaining({ kind: "batchSettings", batch: "b4", close: true, dropQuestions: true })]));
  });

  test("a done batch's cog opens its menu: its report, and Close; no rule for new Items (the engine takes only its close)", async () => {
    window.localStorage.setItem(REPORTS_SHOWN_KEY, JSON.stringify(["b2"]));
    mountApp({ fixture: boardBatches() });
    await userEvent.click(await cog("epic #40"));
    const menu = await waitFor(() => menuOf("b2")!);
    expect(within(menu).queryByRole("radiogroup", { name: "New Items" })).toBeNull();
    expect(within(menu).getByRole("button", { name: "Close the batch" })).toBeVisible();
    await userEvent.click(within(menu).getByRole("button", { name: "Open the report" }));
    expect(await report()).toBeVisible();
    expect(menuOf("b2")).toBeNull();
  });

  test("a closed batch's chip opens its Remove, which asks first and writes one remove doc (issue #14)", async () => {
    window.localStorage.setItem(REPORTS_SHOWN_KEY, JSON.stringify(["b2"]));
    const fixture = boardBatches();
    fixture.hud.workspace.batches["b2"] = { ...fixture.hud.workspace.batches["b2"]!, state: "closed" };
    const app = mountApp({ fixture });
    // A closed batch has no chip, so no cog, over the hive: its Remove is in the right column.
    expect(screen.queryByRole("button", { name: "Settings of epic #40" })).toBeNull();
    await userEvent.click(await within(await screen.findByRole("region", { name: "Batches" })).findByRole("button", { name: /^epic #40 · closed/ }));
    const menu = menuOf("b2")!;
    expect(within(menu).queryByRole("button", { name: "Close the batch" })).toBeNull();
    await userEvent.click(within(menu).getByRole("button", { name: "Remove the batch" }));
    const dialog = await screen.findByRole("dialog", { name: "Remove epic #40?" });
    expect(dialog.querySelector("[data-part=confirm-detail]")).toHaveTextContent(
      "Jarvis deletes epic #40, its 3 Items, their Questions and its report. GitHub keeps every issue and PR as they are.",
    );
    expect(written(app)).toEqual([]);
    await userEvent.click(within(dialog).getByRole("button", { name: "Remove" }));
    await waitFor(() => expect(written(app)).toEqual([expect.objectContaining({ kind: "batchSettings", batch: "b2", close: false, remove: true })]));
  });

  test("a batch's board error, a refused change and a refused new batch each say why", async () => {
    window.localStorage.setItem(REPORTS_SHOWN_KEY, JSON.stringify(["b2"]));
    const refusedChange = { id: "1793352000000-batchSettings-r1", kind: "batchSettings", batch: "b4", newItems: "start", close: false, at: "2026-10-30T09:20:00Z", doneAt: "2026-10-30T09:20:01Z", note: "no open batch has this id" } as InboxEntry;
    const refusedBatch = { id: "1793352000001-newBatch-r2", kind: "newBatch", source: { type: "epic", ref: "acme/demo#52" }, name: null, newItems: "ask", at: "2026-10-30T09:20:00Z", doneAt: "2026-10-30T09:20:01Z", note: "acme/demo#52 is not an epic" } as InboxEntry;
    const fixture = boardBatches({ inbox: [refusedChange, refusedBatch] });
    fixture.hud.workspace.batches["run"]!.boardError = "project acme/6 is gone";
    mountApp({ fixture });
    const list = await screen.findByRole("region", { name: "Batches" });
    expect(await within(list).findByText("iteration 12: The board could not be read: project acme/6 is gone. Jarvis reads it again at each poll.")).toBeVisible();
    expect(within(list).getByText("label ui: Jarvis did not take the change: no open batch has this id")).toBeVisible();
    expect(within(list).getByText("New batch epic #52 not made: acme/demo#52 is not an epic")).toBeVisible();
    await userEvent.click(within(list.querySelector<HTMLElement>("[data-part=batch-refused]")!).getByRole("button", { name: "Close the note" }));
    await waitFor(() => expect(within(list).queryByText(/^New batch epic #52/)).toBeNull());
    // A refused change's note closes the same way, for this viewer (M6).
    await userEvent.click(within(list.querySelector<HTMLElement>("[data-part=batch-note]")!).getByRole("button", { name: "Close the note" }));
    await waitFor(() => expect(within(list).queryByText(/^label ui: Jarvis did not take the change/)).toBeNull());
  });

  test("a remote tab has the cog and the menu: the engine's gate takes a batchSettings doc from a paired browser", async () => {
    window.localStorage.setItem(REPORTS_SHOWN_KEY, JSON.stringify(["b2"]));
    const app = mountApp({ fixture: boardBatches(), role: "remote" });
    await userEvent.click(await cog("label ui"));
    const menu = await waitFor(() => menuOf("b4")!);
    await userEvent.click(within(menu).getByRole("radio", { name: "Start" }));
    await waitFor(() => expect(written(app)).toEqual([expect.objectContaining({ kind: "batchSettings", batch: "b4", newItems: "start" })]));
  });
});
