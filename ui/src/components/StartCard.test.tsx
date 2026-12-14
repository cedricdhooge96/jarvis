import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import gateJson from "../../../fixtures/samples/question-confirm-gate.json";
import type { HostView } from "../protocol/generated/HostView";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { Item } from "../protocol/generated/Item";
import type { Question } from "../protocol/generated/Question";
import type { Request } from "../protocol/generated/Request";
import type { StartRow } from "../protocol/generated/StartRow";
import { LOCAL_HOST } from "../transport/localHost";
import "../index.css";
import { atWindow, DESKTOP_WINDOW, mountApp, PHONE_WINDOW, resizeWindow, SAMPLES, seeded, unmountAll, wakeAt, type Mounted, type QuestionOf } from "./test-support";

afterEach(unmountAll);

function adds(app: Mounted): Extract<Request, { type: "inbox.add" }>[] {
  return app.transport.sent.filter((request): request is Extract<Request, { type: "inbox.add" }> => request.type === "inbox.add");
}

/** An Item of the seeded batch `run`, todo and idle. */
const todo = (n: number, title: string): [string, Item] => [`acme-demo-${n}`, { ...SAMPLES.item, n, title, class: "todo", worker: null, pr: null }];

const ITEMS = Object.fromEntries([todo(102, "Add CSV export"), todo(103, "Save filter presets"), todo(104, "Date format in exports"), todo(110, "Archive old orders")]);

const row = (n: number, title: string, extra: Partial<StartRow> = {}): StartRow => ({
  item: `acme-demo-${n}`,
  title,
  flow: "feature",
  flows: [["feature", "Feature"]],
  tier: "c2/high",
  host: "This machine",
  size: "one",
  risk: "none",
  questionFirst: false,
  inBatch: null,
  follows: null,
  resumes: false,
  // The fake engine sets each row's own (Ruling R22), as the engine refreshes an open card.
  startsNow: false,
  ...extra,
});

const ASKED = wakeAt(-60_000);

/** Board 4.4's card for the seeded batch `run`: #102 with a question first, #103, #104, and #110 in another batch. */
const BATCH_CARD: Question = {
  kind: "start",
  batch: "run",
  item: null,
  rows: [
    row(102, "Add CSV export", { questionFirst: true }),
    row(103, "Save filter presets", { size: "few" }),
    row(104, "Date format in exports", { tier: "c3/high", size: "many", risk: "data" }),
    row(110, "Archive old orders", { inBatch: "epic #40" }),
  ],
  note: "The week is at 72 %. Starts above 80 % ask first.",
  askedAt: ASKED,
};

/** WSL Ubuntu holds acme/demo's clone too; Build box holds another repository's only. */
const HOSTS: HostView[] = [
  LOCAL_HOST,
  { ...LOCAL_HOST, name: "WSL Ubuntu", kind: { type: "wsl", distro: "Ubuntu" } },
  { ...LOCAL_HOST, name: "Build box", kind: { type: "ssh", alias: "build-box" }, clones: [{ repo: "acme/site", path: "/code/site" }] },
];

async function mountCard(questions: Record<string, Question>, inbox: InboxEntry[] = []): Promise<{ app: Mounted; card: HTMLElement }> {
  const app = mountApp({ fixture: seeded({ items: ITEMS, questions, inbox }) });
  act(() => app.transport.setHosts(HOSTS));
  const [id] = Object.keys(questions);
  return { app, card: await screen.findByTestId(`question-${id}`) };
}

const rowsOf = (card: HTMLElement) => within(within(card).getByRole("list", { name: "Start rows" })).getAllByRole("listitem").filter((item) => item.dataset["item"] !== undefined);

describe("a batch's start card (board 4.4)", () => {
  test("a_batch_card_has_a_row_per_item_with_its_chips", async () => {
    const { card } = await mountCard({ "run-1": BATCH_CARD });

    expect(card.textContent).toMatch(/^START\? · BATCH My iteration · 3 ITEMSacme\/demo/);
    expect(within(card).getByRole("heading").textContent).toBe("Start these 3 Items?");
    const [first, , third] = rowsOf(card);
    // The model and machine chips can change (D14); a flow chip with one flow to offer is a plain chip.
    expect(first?.querySelector("[data-part=flow]")?.textContent).toBe("Feature");
    expect(within(first!).getByRole("combobox", { name: "Model for #102" })).toHaveDisplayValue("sonnet, high");
    expect(within(first!).getByRole("combobox", { name: "Machine for #102" })).toHaveDisplayValue("This machine");
    expect(first?.querySelector("[data-part=size]")?.textContent).toBe("small · low");
    expect(third?.querySelector("[data-part=size]")?.textContent).toBe("large · data");
    expect(within(first!).getByRole("switch", { name: "Leave out #102" })).toHaveAttribute("aria-checked", "false");
    expect(within(card).getByText("The week is at 72 %. Starts above 80 % ask first.")).toBeTruthy();
  });

  test("a row whose clone failed shows git's reason and Try again on that machine (P5-R39)", async () => {
    const failed: Question = { ...BATCH_CARD, rows: [row(102, "Add CSV export"), row(103, "Save filter presets")] };
    const app = mountApp({
      fixture: seeded({ items: { ...ITEMS, "acme-demo-103": { ...ITEMS["acme-demo-103"]!, next: "clone failed on This machine: Repository not found" } }, questions: { "run-1": failed }, repos: { "acme/demo": { state: "confirmed", proposal: null, connectedAt: ASKED } } }),
    });
    act(() => {
      // The facts first: the hosts' snapshot carries them.
      app.transport.setRepoFacts({ "acme/demo": { access: "write", clones: [{ host: "This machine", state: { kind: "failed", reason: "Repository not found" } }] } });
      app.transport.setHosts(HOSTS);
    });
    const card = await screen.findByTestId("question-run-1");

    const second = await waitFor(() => {
      const shown = rowsOf(card)[1]!;
      expect(shown.textContent).toContain("Repository not found");
      return shown;
    });
    expect(rowsOf(card)[0]?.querySelector("[data-part=repo-clones]")).toBeNull();
    await userEvent.click(within(second).getByRole("button", { name: "Try again on This machine" }));
    await waitFor(() => expect(app.transport.sent.some((request) => request.type === "repo.clone" && request.repo === "acme/demo" && request.host === "This machine")).toBe(true));
  });

  test("the_model_chip_offers_the_bounds_only", async () => {
    const bounds = { id: "1-repoSettings-a", kind: "repoSettings", repo: "acme/demo", workerFloor: "c2/medium", workerCeiling: "c3/medium", at: ASKED, doneAt: ASKED, note: null } as InboxEntry;
    const { card } = await mountCard({ "run-1": BATCH_CARD }, [bounds]);

    const model = within(card).getByRole("combobox", { name: "Model for #102" });
    expect([...model.querySelectorAll("option")].map((option) => option.textContent)).toEqual(["sonnet, medium", "sonnet, high", "opus, medium"]);
  });

  test("the_machine_chip_offers_machines_with_the_clone", async () => {
    const { card } = await mountCard({ "run-1": BATCH_CARD });

    const machine = within(card).getByRole("combobox", { name: "Machine for #102" });
    expect([...machine.querySelectorAll("option")].map((option) => option.textContent)).toEqual(["This machine", "WSL Ubuntu"]);
  });

  test("a_question_first_row_says_so, and a row in another batch is listed, not counted, with no switch", async () => {
    const { card } = await mountCard({ "run-1": BATCH_CARD });
    const [first, second, , inBatch] = rowsOf(card);

    expect(first?.querySelector("[data-part=note]")?.textContent).toBe("has a question for you first");
    expect(second?.querySelector("[data-part=note]")).toBeNull();
    expect(inBatch?.querySelector("[data-part=note]")?.textContent).toBe("in batch epic #40: listed, not counted");
    expect(inBatch?.dataset["counted"]).toBe("false");
    expect(within(inBatch!).queryByRole("switch")).toBeNull();
    expect(within(inBatch!).queryByRole("combobox")).toBeNull();
    expect(within(card).getByRole("button", { name: "Start 3" })).toBeTruthy();
  });

  test("leave_out_and_start_selected: the left-out rows and the changed chips go with Start selected", async () => {
    const { app, card } = await mountCard({ "run-1": BATCH_CARD });

    await userEvent.click(within(card).getByRole("switch", { name: "Leave out #103" }));
    await userEvent.selectOptions(within(card).getByRole("combobox", { name: "Model for #102" }), "c3/high");
    await userEvent.selectOptions(within(card).getByRole("combobox", { name: "Machine for #104" }), "WSL Ubuntu");
    expect(rowsOf(card)[1]?.dataset["leftOut"]).toBe("true");
    await act(async () => fireEvent.click(within(card).getByRole("button", { name: "Start selected" })));

    expect(adds(app).map(({ doc }) => doc)).toEqual([
      expect.objectContaining({
        kind: "answer",
        question: "run-1",
        questionAskedAt: ASKED,
        answer: "Start",
        leftOut: ["acme-demo-103"],
        rows: [
          { item: "acme-demo-102", tier: "c3/high", host: null },
          { item: "acme-demo-104", tier: null, host: "WSL Ubuntu" },
        ],
      }),
    ]);
  });

  test("Start N starts every counted row, whatever the switches", async () => {
    const { app, card } = await mountCard({ "run-1": BATCH_CARD });

    await userEvent.click(within(card).getByRole("switch", { name: "Leave out #103" }));
    await act(async () => fireEvent.click(within(card).getByRole("button", { name: "Start 3" })));

    expect(adds(app)[0]?.doc).toMatchObject({ kind: "answer", question: "run-1", answer: "Start" });
    expect(adds(app)[0]?.doc).not.toHaveProperty("leftOut");
  });

  test("the_start_card_row_changes_flow", async () => {
    const flows: [string, string][] = [["feature", "Feature"], ["quick-fix", "Quick fix"], ["quick-task", "Quick task"], ["research", "Research"], ["brainstorm", "Brainstorm"]];
    const card4 = { ...BATCH_CARD, rows: BATCH_CARD.kind === "start" ? BATCH_CARD.rows.map((each) => ({ ...each, flows, ...(each.item === "acme-demo-104" ? { flow: "quick-fix" } : {}) })) : [] } as Question;
    const { app, card } = await mountCard({ "run-1": card4 });

    // Board 4.4: each row's flow chip with ▾ offers the repository's flows, the row's own picked.
    const chip = (n: number) => within(card).getByRole("combobox", { name: `Flow for #${n}` }) as HTMLSelectElement;
    expect([...chip(102).options].map((option) => option.textContent)).toEqual(["Feature", "Quick fix", "Quick task", "Research", "Brainstorm"]);
    expect(chip(104)).toHaveDisplayValue("Quick fix");
    // A row in another batch has no chip to change.
    expect(within(rowsOf(card)[3]!).queryByRole("combobox", { name: "Flow for #110" })).toBeNull();
    await userEvent.selectOptions(chip(103), "research");
    await act(async () => fireEvent.click(within(card).getByRole("button", { name: "Start 3" })));

    // Only the changed row goes, with its flow alone: its model and machine stay the row's.
    expect(adds(app)[0]?.doc).toMatchObject({ kind: "answer", answer: "Start", rows: [{ item: "acme-demo-103", tier: null, host: null, flow: "research" }] });
  });

  test("not_now_sends_not_now", async () => {
    const { app, card } = await mountCard({ "run-1": BATCH_CARD });

    await userEvent.click(within(card).getByRole("switch", { name: "Leave out #103" }));
    await act(async () => fireEvent.click(within(card).getByRole("button", { name: "Not now" })));

    expect(adds(app)).toHaveLength(1);
    expect(adds(app)[0]?.doc).toMatchObject({ kind: "answer", question: "run-1", answer: "Not now" });
    expect(adds(app)[0]?.doc).not.toHaveProperty("leftOut");
    expect(adds(app)[0]?.doc).not.toHaveProperty("rows");
  });

  test("the_footer_counts_start_now_and_wait", async () => {
    const { card } = await mountCard({ "run-1": BATCH_CARD });

    // The engine's startsNow (the fake's, Ruling R22): the batch takes 2 at once, #102 has a question first, so #103 and
    // #104 start now.
    const line = "2 start now · 1 asks you first · agents at once: 2 on This machine";
    expect(within(card).getByText(/start now/).textContent).toBe(line);
    // It describes Start N, which starts every counted row: a switch or a chip does not move it.
    await userEvent.click(within(card).getByRole("switch", { name: "Leave out #103" }));
    await userEvent.selectOptions(within(card).getByRole("combobox", { name: "Machine for #104" }), "WSL Ubuntu");
    expect(within(card).getByText(/start now/).textContent).toBe(line);
  });

  // P3 Task 7: startsNow also checks the machine's free places, whether it is up, and the pause (the fake's, as the
  // engine's `dispatch::starts_now`); the footer counts what the engine says, each row's true reason (Ruling R34).
  test("the_footer_waits_for_a_machine_that_is_down_or_full_and_while_paused", async () => {
    const { app, card } = await mountCard({ "run-1": BATCH_CARD });
    const down = HOSTS.map((host) => (host.name === LOCAL_HOST.name ? { ...host, state: { type: "unreachable" as const, since: wakeAt(0), reason: "gone" } } : host));
    act(() => app.transport.setHosts(down));
    await waitFor(() => expect(within(card).getByText(/start now/).textContent).toBe("0 start now · 1 asks you first · 2 wait: This machine is down"));

    const one = HOSTS.map((host) => (host.name === LOCAL_HOST.name ? { ...host, settings: { ...host.settings, agentsAtOnce: 1 } } : host));
    act(() => app.transport.setHosts(one));
    await waitFor(() => expect(within(card).getByText(/starts? now/).textContent).toBe("1 starts now · 1 asks you first · 1 waits for a free agent · agents at once: 1 on This machine"));

    act(() => app.transport.setHosts(HOSTS));
    act(() => app.transport.apply({ workspace: { paused: { at: wakeAt(0) } } }));
    // While paused every row waits for Resume, the one with a question first too (the engine's `starts_now`).
    await waitFor(() => expect(within(card).getByText(/start now/).textContent).toBe("0 start now · 3 wait: paused"));
  });

  test("a row that resumes says it starts on the user's message, and the footer counts it so (Ruling R37)", async () => {
    const resume = { ...ITEMS["acme-demo-103"], class: "resume", rating: { plan: "needed", planReason: "Two screens change." } } as Item;
    const resuming: Question = { ...BATCH_CARD, rows: BATCH_CARD.kind === "start" ? BATCH_CARD.rows.map((each) => (each.item === "acme-demo-103" ? { ...each, resumes: true } : each)) : [] };
    const app = mountApp({ fixture: seeded({ items: { ...ITEMS, "acme-demo-103": resume }, questions: { "run-1": resuming } }) });
    act(() => app.transport.setHosts(HOSTS));
    const card = await screen.findByTestId("question-run-1");
    const [first, second] = rowsOf(card);

    expect(second?.querySelector("[data-part=resumes]")?.textContent).toBe("resumes on your message");
    expect(first?.querySelector("[data-part=resumes]")).toBeNull();
    // No planner runs on its Start: the plan-first mark is for a row that starts a Worker.
    expect(second?.querySelector("[data-part=plan-first]")).toBeNull();
    expect(within(card).getByText(/starts? now/).textContent).toBe("1 starts now · 1 asks you first · 1 resumes when you message it · agents at once: 2 on This machine");
  });

  test("a followed PR's row names its PR and a row planned first says so (4a M5)", async () => {
    const planned = { ...ITEMS["acme-demo-104"], rating: { plan: "needed", planReason: "Two screens change." } } as Item;
    const followed: Question = { ...BATCH_CARD, rows: BATCH_CARD.kind === "start" ? BATCH_CARD.rows.map((each) => (each.item === "acme-demo-103" ? { ...each, follows: 42 } : each)) : [] };
    const app = mountApp({ fixture: seeded({ items: { ...ITEMS, "acme-demo-104": planned }, questions: { "run-1": followed } }) });
    act(() => app.transport.setHosts(HOSTS));
    const card = await screen.findByTestId("question-run-1");
    const [first, second, third] = rowsOf(card);

    expect(second?.querySelector("[data-part=follows]")?.textContent).toBe("follows PR #42");
    // Nothing starts now, but its later sessions take the chips: they can still change.
    expect(within(second!).getAllByRole("combobox")).toHaveLength(2);
    expect(third?.querySelector("[data-part=plan-first]")?.textContent).toBe("plan first");
    expect(first?.querySelector("[data-part=plan-first]")).toBeNull();
    expect(within(card).getByText(/starts? now/).textContent).toBe("1 starts now · 1 asks you first · 1 follows its PR · agents at once: 2 on This machine");
  });

  test("a data or guard risk wears the board's risk tone; another risk stays muted", async () => {
    const { card } = await mountCard({ "run-1": BATCH_CARD });
    const [first, , third] = rowsOf(card);

    expect(getComputedStyle(third!.querySelector("[data-part=size]")!).color).toBe("rgb(255, 140, 66)");
    expect(getComputedStyle(first!.querySelector("[data-part=size]")!).color).toBe("rgb(143, 166, 186)");
  });

  test("a batch with no repositories ends its head with the time it was asked", async () => {
    const app = mountApp({ fixture: seeded({ batch: { ...SAMPLES.batch, repos: [] }, items: ITEMS, questions: { "run-1": BATCH_CARD } }) });
    act(() => app.transport.setHosts(HOSTS));
    const card = await screen.findByTestId("question-run-1");

    expect(card.firstElementChild?.lastElementChild?.textContent).toMatch(/^asked \d\d:\d\d$/);
  });

  // Issue #12: before Start, the card says whose issues the batch takes and names the rows that are other people's.
  test("the card says its filter and how many rows are other people's; such a row names who has it", async () => {
    const card12: Question = { ...BATCH_CARD, rows: [row(102, "Add CSV export", { assignedTo: ["ann", "bob"] }), row(103, "Save filter presets")] };
    const { card } = await mountCard({ "run-1": card12 });
    const [first, second] = rowsOf(card);

    expect(first?.querySelector("[data-part=assigned]")?.textContent).toBe("assigned to ann, bob");
    expect(second?.querySelector("[data-part=assigned]")).toBeNull();
    const line = card.querySelector<HTMLElement>("[data-part=assignees]");
    expect(line?.textContent).toBe("Filter: assigned to me · 1 of 2 assigned to other people");
    // Gold: the user decides whether other people's issues start.
    expect(line?.closest("p")?.classList.contains("text-attention")).toBe(true);
  });

  test("on a desktop the card in the column opens board 4.4's wide card: one table line per row, answered from there (R23)", async () => {
    await resizeWindow(DESKTOP_WINDOW);
    try {
      const { app, card } = await mountCard({ "run-1": BATCH_CARD });
      // In the column: the head, the title, the footer, Open and Not now (a refusal needs no row); no row.
      expect(within(card).queryByRole("list", { name: "Start rows" })).toBeNull();
      expect(within(card).getByText(/start now/)).toBeTruthy();
      expect(within(card).getAllByRole("button").map((button) => button.textContent)).toEqual(["Open", "Not now"]);
      await userEvent.click(within(card).getByRole("button", { name: "Open" }));
      // The card's own title names the dialog: one heading, not two.
      const wide = screen.getByRole("dialog", { name: "Start these 3 Items?" });
      expect(within(wide).getAllByRole("heading").map((heading) => heading.textContent)).toEqual(["Start these 3 Items?"]);
      expect(wide.matches(":modal")).toBe(true);
      // While the wide card is held, its Not now is the one on the page.
      expect(screen.getAllByRole("button", { name: "Not now" })).toHaveLength(1);
      expect(wide.getBoundingClientRect().width).toBe(1040);
      const rows = within(within(wide).getByRole("list", { name: "Start rows" })).getAllByRole("listitem");
      // One line per row: the title, the chips and the switch level with one another.
      const first = rows[0]!;
      const titleTop = first.querySelector("[data-part=title]")!.getBoundingClientRect().top;
      const switchBox = within(first).getByRole("switch").getBoundingClientRect();
      expect(first.querySelector("[data-part=flow]")!.getBoundingClientRect().top).toBeLessThan(switchBox.bottom);
      expect(titleTop).toBeLessThan(switchBox.bottom);
      // Every row's switch in one column.
      expect(new Set(rows.flatMap((each) => [...each.querySelectorAll("[role=switch]")].map((toggle) => Math.round(toggle.getBoundingClientRect().left)))).size).toBe(1);
      await userEvent.click(within(wide).getByRole("switch", { name: "Leave out #103" }));
      await act(async () => fireEvent.click(within(wide).getByRole("button", { name: "Start selected" })));
      expect(adds(app)[0]?.doc).toMatchObject({ kind: "answer", question: "run-1", answer: "Start", leftOut: ["acme-demo-103"] });
    } finally {
      await resizeWindow(PHONE_WINDOW);
    }
  });

  test("on a desktop Not now answers from the column, with no row opened", async () => {
    await resizeWindow(DESKTOP_WINDOW);
    try {
      const { app, card } = await mountCard({ "run-1": BATCH_CARD });
      await act(async () => fireEvent.click(within(card).getByRole("button", { name: "Not now" })));
      expect(adds(app)[0]?.doc).toMatchObject({ kind: "answer", question: "run-1", answer: "Not now" });
      expect(screen.queryByRole("dialog")).toBeNull();
    } finally {
      await resizeWindow(PHONE_WINDOW);
    }
  });

  test("an answered card shows the chips it started on and marks its left-out rows", async () => {
    const answer = {
      id: "1-answer-start",
      kind: "answer",
      question: "run-1",
      questionAskedAt: ASKED,
      answer: "Start",
      leftOut: ["acme-demo-103"],
      rows: [{ item: "acme-demo-102", tier: "c3/high", host: null }],
      attachments: [],
      at: wakeAt(-30_000),
      doneAt: wakeAt(-30_000),
      note: null,
    } as InboxEntry;
    mountApp({ fixture: seeded({ items: ITEMS, questions: { "run-1": BATCH_CARD }, inbox: [answer] }) });
    const closed = await screen.findByTestId("row-run-1");
    await act(async () => fireEvent.click(within(closed).getByRole("button", { expanded: false })));
    const card = await screen.findByTestId("question-run-1");
    const [first, second] = rowsOf(card);

    expect(within(card).queryAllByRole("switch")).toEqual([]);
    expect(within(card).queryAllByRole("combobox")).toEqual([]);
    expect(first?.querySelector("[data-part=model]")?.textContent).toBe("opus, high");
    expect(second?.textContent).toContain("left out");
    expect(within(card).queryByRole("button", { name: "Not now" })).toBeNull();
  });

  test("on a phone a row's title has its own line, its chips on the line under it, the switches in one column", async () => {
    const { card } = await mountCard({ "run-1": BATCH_CARD });
    const [first] = rowsOf(card);
    await atWindow(PHONE_WINDOW, () => {
      const title = first!.querySelector("[data-part=title]")!.getBoundingClientRect();
      expect(first!.querySelector("[data-part=flow]")!.getBoundingClientRect().top).toBeGreaterThanOrEqual(title.bottom);
    });
    // Every row's switch in one column.
    const lefts = rowsOf(card).flatMap((each) => [...each.querySelectorAll("[role=switch]")].map((toggle) => Math.round(toggle.getBoundingClientRect().left)));
    expect(new Set(lefts).size).toBe(1);
  });
});

describe("a loose Item's start card (P3-B A, D5)", () => {
  test("a_loose_item_card_has_one_row: Start in gold and Not now", async () => {
    const loose: Question = { kind: "start", batch: null, item: "acme-demo-104", rows: [row(104, "Date format in exports")], note: null, askedAt: ASKED };
    const { app, card } = await mountCard({ "acme-demo-104-start-1": loose });

    expect(card.textContent).toMatch(/^START\? · #104 · acme\/demo/);
    expect(within(card).getByRole("heading").textContent).toBe("Start #104 Date format in exports?");
    expect(rowsOf(card)).toHaveLength(1);
    expect(within(card).queryByRole("switch")).toBeNull();
    expect(within(card).queryByText(/start now/)).toBeNull();
    expect(within(card).getAllByRole("button").map((button) => button.textContent)).toEqual(["Start", "Not now"]);

    await act(async () => fireEvent.click(within(card).getByRole("button", { name: "Start" })));
    expect(adds(app)[0]?.doc).toMatchObject({ kind: "answer", question: "acme-demo-104-start-1", answer: "Start" });
  });
});

/** A review item of the batch `run`, whose PR asks the user's review (the Review desk). */
const reviewed = (n: number, title: string, author: string): [string, Item] => [
  `acme-api-${n}`,
  { ...SAMPLES.item, repo: "acme/api", n, title, class: "in-review", worker: null, pr: null, requestedReview: { author, authorIsBot: author.endsWith("[bot]"), createdAt: ASKED, head: "a".repeat(40), base: "main", draft: false } },
];

/** A review item's row, as the engine's `review_start::row` writes it: a read, no Tier, machine or flow chip. */
const reviewRow = (n: number, title: string, read: StartRow["read"] = "new"): StartRow => ({
  ...row(n, title, { flows: [], tier: null, host: null, size: null, risk: null }),
  item: `acme-api-${n}`,
  flow: "review-request",
  review: true,
  read,
  newRow: true,
});

/** Board R.2's card: two PRs that request the user's review, and the engine's note of their reads. */
const REVIEWS_CARD: Question = {
  kind: "start",
  batch: "run",
  item: null,
  rows: [reviewRow(482, "Bump spring-boot from 3.4 to 3.5", "byRule"), reviewRow(497, "Validate the import header")],
  note: "2 new: 1 by rule, 1 quick read",
  askedAt: ASKED,
};

async function mountReviews(card: Question = REVIEWS_CARD): Promise<{ app: Mounted; card: HTMLElement }> {
  const items = Object.fromEntries([
    reviewed(482, "Bump spring-boot from 3.4 to 3.5", "dependabot[bot]"),
    reviewed(497, "Validate the import header", "teammate-a"),
    ...[1, 2, 3, 4, 5, 6, 7].map((n) => reviewed(n, `Change ${n}`, "teammate-b")),
  ]);
  const app = mountApp({ fixture: seeded({ items, questions: { "run-1": card } }) });
  return { app, card: await screen.findByTestId("question-run-1") };
}

describe("the Reviews start card (board R.2)", () => {
  test("a review row counts as a read, not a start", async () => {
    const { app, card } = await mountReviews();

    expect(within(card).getByRole("heading").textContent).toBe("Read these 2 PRs?");
    expect(within(card).getByText("2 reads · 1 by rule · 1 new")).toBeTruthy();
    expect(within(card).queryByText(/start now|wait/)).toBeNull();
    expect(within(card).getAllByRole("button").map((button) => button.textContent)).toEqual(["Start 2", "Start selected", "Not now"]);
    await userEvent.click(within(card).getByRole("switch", { name: "Leave out api #497" }));
    await act(async () => fireEvent.click(within(card).getByRole("button", { name: "Start selected" })));
    expect(adds(app)[0]?.doc).toMatchObject({ kind: "answer", question: "run-1", answer: "Start", leftOut: ["acme-api-497"] });
    expect(adds(app)[0]?.doc).not.toHaveProperty("rows");
  });

  test("a review row shows no tier and no machine", async () => {
    const { card } = await mountReviews();
    const [bump, header] = rowsOf(card);

    expect(bump?.querySelector("[data-part=number]")?.textContent).toBe("api #482");
    expect(header?.querySelector("[data-part=title]")?.textContent).toBe("Validate the import header");
    for (const part of ["flow", "model", "machine", "size"]) {
      expect(card.querySelector(`[data-part=${part}]`)).toBeNull();
    }
    expect(within(card).queryByRole("combobox")).toBeNull();
  });

  test("on a desktop the card opens board R.2's wide card, a row per PR on one line with its author", async () => {
    await resizeWindow(DESKTOP_WINDOW);
    try {
      const { app, card } = await mountReviews();
      // In the column: the head, the title, the footer, Open and Not now, as board 4.4's start cards.
      expect(within(card).queryByRole("list", { name: "Start rows" })).toBeNull();
      expect(within(card).getAllByRole("button").map((button) => button.textContent)).toEqual(["Open", "Not now"]);
      await userEvent.click(within(card).getByRole("button", { name: "Open" }));
      const wide = screen.getByRole("dialog", { name: "Read these 2 PRs?" });
      const rows = within(within(wide).getByRole("list", { name: "Start rows" })).getAllByRole("listitem").filter((each) => each.dataset["item"] !== undefined);
      expect(rows.map((each) => each.querySelector("[data-part=author]")?.textContent)).toEqual(["dependabot", "teammate-a"]);
      const title = rows[0]!.querySelector("[data-part=title]")!.getBoundingClientRect();
      expect(title.height).toBeLessThan(30);
      await act(async () => fireEvent.click(within(wide).getByRole("button", { name: "Start 2" })));
      expect(adds(app)[0]?.doc).toMatchObject({ kind: "answer", question: "run-1", answer: "Start" });
    } finally {
      await resizeWindow(PHONE_WINDOW);
    }
  });

  test("each row says how Start reads its PR, and the head counts the new reads", async () => {
    const { card } = await mountReviews();

    expect(rowsOf(card).map((each) => each.querySelector("[data-part=read]")?.textContent)).toEqual(["by rule", "new read"]);
    // No Start before this card: the head names no time.
    expect(card.textContent).toMatch(/^START\? · My iteration · 2 NEWRead these/);
  });

  test("Send review on Automatic is the card's banner, above the rows", async () => {
    const { card } = await mountReviews({ ...REVIEWS_CARD, automatic: { approvesIn: ["acme/api"], mergesIn: [] } });
    const banner = card.querySelector<HTMLElement>("[data-part=automatic]")!;

    expect(banner.textContent).toBe("Send review is Automatic in acme/api. Start reads 2 and approves the lane in acme/api.");
    expect(banner.compareDocumentPosition(within(card).getByRole("list", { name: "Start rows" })) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  test("a long card shows its first rows and + N more rows; a hidden row stays kept and counted", async () => {
    const many: Question = { ...REVIEWS_CARD, rows: [...REVIEWS_CARD.rows, ...[1, 2, 3, 4, 5, 6, 7].map((n) => reviewRow(n, `Change ${n}`))] };
    const { app, card } = await mountReviews(many);

    // The phone shows four rows.
    expect(rowsOf(card)).toHaveLength(4);
    expect(within(card).getAllByRole("button").map((button) => button.textContent)).toContain("+ 5 more rows");
    expect(within(card).getByRole("button", { name: "Start 9" })).toBeTruthy();
    await userEvent.click(within(card).getByRole("switch", { name: "Leave out api #497" }));
    await act(async () => fireEvent.click(within(card).getByRole("button", { name: "Start selected" })));
    // The rows the card did not show go with Start selected.
    expect(adds(app)[0]?.doc).toMatchObject({ answer: "Start", leftOut: ["acme-api-497"] });
  });

  test("+ N more rows shows the rest", async () => {
    const many: Question = { ...REVIEWS_CARD, rows: [...REVIEWS_CARD.rows, ...[1, 2, 3].map((n) => reviewRow(n, `Change ${n}`))] };
    const { card } = await mountReviews(many);

    await userEvent.click(within(card).getByRole("button", { name: "+ 1 more row" }));
    expect(rowsOf(card)).toHaveLength(5);
    expect(within(card).queryByRole("button", { name: /more row/ })).toBeNull();
  });

  test("the note is shown above the rows", async () => {
    const { card } = await mountReviews();
    const note = within(card).getByText("2 new: 1 by rule, 1 quick read");
    const rows = within(card).getByRole("list", { name: "Start rows" });

    expect(note.compareDocumentPosition(rows) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });
});

describe("the rate card (board 4.5)", () => {
  test("the_rate_card_asks_rate_these_n: its options are buttons, Rate 10 first in gold (issue #13)", async () => {
    const rate: Question = {
      kind: "confirm",
      item: null,
      repo: "",
      question: "Rate these 24 Items?",
      recommended: null,
      evidence: "This can ask up to 96 Questions. Rate 10 rates the first 10 and the next ones as these start.",
      options: ["Rate 10", "Rate all", "Not now"],
      draft: null,
      askedAt: ASKED,
    };
    const { app, card } = await mountCard({ "run-rate-1": rate });

    expect(card.textContent).toMatch(/^START\? · BATCH My iteration/);
    expect(within(card).getByRole("heading").textContent).toBe("Rate these 24 Items?");
    expect(within(card).getByText(/^This can ask up to 96 Questions\./)).toBeTruthy();
    expect(within(card).getAllByRole("button").map((button) => button.textContent)).toEqual(["Rate 10", "Rate all", "Not now"]);
    // Issue #12: whose issues the batch takes, before any rating.
    expect(card.querySelector("[data-part=assignees]")?.textContent).toBe("Filter: assigned to me");
    expect(within(card).queryByLabelText("Free answer")).toBeNull();
    await act(async () => fireEvent.click(within(card).getByRole("button", { name: "Rate 10" })));
    expect(adds(app)[0]?.doc).toMatchObject({ kind: "answer", question: "run-rate-1", answer: "Rate 10" });
  });
});

describe("a batch's old gate (the migrated `run-<k>`)", () => {
  const gate = { ...(gateJson as QuestionOf<"confirm">), items: ["acme-demo-102", "acme-demo-103", "acme-demo-999"] };

  test("its rows are the Items it lists; Start selected is its Yes with the left-out rows, Not now its No", async () => {
    const { app, card } = await mountCard({ "run-1": gate });

    // 999 is gone from the state; the chips are the Items' own and cannot change.
    expect(rowsOf(card).map((each) => each.dataset["item"])).toEqual(["acme-demo-102", "acme-demo-103"]);
    expect(within(card).queryAllByRole("combobox")).toEqual([]);
    await userEvent.click(within(card).getByRole("switch", { name: "Leave out #103" }));
    // The app's specs press its options by place (`e2e-app/support.mjs` `answer`): Start selected is its Yes.
    const yes = card.querySelector<HTMLButtonElement>("[data-action='answer'][data-option='0']")!;
    expect(yes.textContent).toBe("Start selected");
    await act(async () => fireEvent.click(yes));
    expect(adds(app)[0]?.doc).toMatchObject({ kind: "answer", question: "run-1", answer: "Yes", leftOut: ["acme-demo-103"] });
    expect(adds(app)[0]?.doc).not.toHaveProperty("rows");
  });

  test("Not now answers No", async () => {
    const { app, card } = await mountCard({ "run-1": gate });

    const no = card.querySelector<HTMLButtonElement>("[data-action='answer'][data-option='1']")!;
    expect(no.textContent).toBe("Not now");
    await act(async () => fireEvent.click(no));
    expect(adds(app)[0]?.doc).toMatchObject({ kind: "answer", question: "run-1", answer: "No" });
    expect(adds(app)[0]?.doc).not.toHaveProperty("leftOut");
  });

  test("it shows its plan as written, and a clamped row its rated Tier beside the one it starts on", async () => {
    const clamped = { ...ITEMS["acme-demo-102"]!, tier: "c2/high" as const, rating: { ...SAMPLES.item.rating!, tier: "c3/high" as const } };
    const app = mountApp({ fixture: seeded({ items: { ...ITEMS, "acme-demo-102": clamped }, questions: { "run-1": gate } }) });
    act(() => app.transport.setHosts(HOSTS));
    const card = await screen.findByTestId("question-run-1");

    // `e2e-app/specs/run.e2e.mjs` waits for a `p` with the plan, as written.
    expect([...card.querySelectorAll("p")].some((p) => p.textContent === gate.draft)).toBe(true);
    expect(rowsOf(card)[0]?.querySelector("[data-part=model]")?.textContent).toBe("sonnet, high (rated opus, high)");
    // An old gate stays in the column on a desktop too: the app's specs press its rows there.
    await atWindow(DESKTOP_WINDOW, () => {
      expect(within(card).getByRole("list", { name: "Start rows" })).toBeTruthy();
    });
  });

  test("a gate that lists no Item the state holds stays a plain Yes and No (R21)", async () => {
    const { app, card } = await mountCard({ "run-1": { ...gate, items: ["acme-demo-999"] } });

    expect(within(card).queryByRole("list", { name: "Start rows" })).toBeNull();
    const yes = card.querySelector<HTMLButtonElement>("[data-action='answer'][data-option='0']")!;
    expect(yes.disabled).toBe(false);
    await act(async () => fireEvent.click(yes));
    expect(adds(app)[0]?.doc).toMatchObject({ kind: "answer", question: "run-1", answer: "Yes" });
  });

  test("an answered No marks every row left out; a migrated Yes with leftOut and no rows still reads", async () => {
    for (const [answer, out] of [
      [" no ", ["true", "true"]],
      ["Yes", ["false", "true"]],
    ] as const) {
      const doc = { id: "1-answer-gate", kind: "answer", question: "run-1", questionAskedAt: gate.askedAt, answer, leftOut: ["acme-demo-103"], attachments: [], at: wakeAt(-30_000), doneAt: wakeAt(-30_000), note: null } as InboxEntry;
      mountApp({ fixture: seeded({ items: ITEMS, questions: { "run-1": gate }, inbox: [doc] }) });
      const closed = await screen.findByTestId("row-run-1");
      await act(async () => fireEvent.click(within(closed).getByRole("button", { expanded: false })));
      const card = await screen.findByTestId("question-run-1");
      expect(rowsOf(card).map((each) => each.dataset["leftOut"]), answer).toEqual(out);
      unmountAll();
    }
  });
});
