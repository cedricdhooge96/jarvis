import { describe, expect, test } from "vitest";
import startJson from "../../../fixtures/samples/question-start.json";
import answerJson from "../../../fixtures/samples/inbox-answer-start.json";
import gateJson from "../../../fixtures/samples/question-confirm-gate.json";
import itemJson from "../../../fixtures/samples/item.json";
import batchJson from "../../../fixtures/samples/batch.json";
import type { Batch } from "../protocol/generated/Batch";
import type { HostView } from "../protocol/generated/HostView";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { Item } from "../protocol/generated/Item";
import type { ItemId } from "../protocol/generated/ItemId";
import type { Question } from "../protocol/generated/Question";
import type { StartRow } from "../protocol/generated/StartRow";
import { LOCAL_HOST } from "../transport/localHost";
import {
  answeredStart,
  isRateCard,
  isStartCard,
  rateCardOf,
  startAnswer,
  startCardBatch,
  startCardOf,
  startFooter,
  type StartFacts,
} from "./startCard";
import { clockTime } from "./time";
import type { StoredQuestion } from "./types";

const CLASSES = { c1: "haiku", c2: "sonnet", c3: "opus", c4: "fable" };
const item = itemJson as unknown as Item;
const sample = startJson as Extract<Question, { kind: "start" }>;
const batch: Batch = { ...(batchJson as Batch), id: "b2", name: "epic #40", repos: ["acme/demo"] };

const row = (n: number, extra: Partial<StartRow> = {}): StartRow => ({
  item: `acme-demo-${n}`,
  title: `Item ${n}`,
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
  startsNow: true,
  ...extra,
});

/** A batch's start card `b2-1` over `rows`. */
const card = (rows: StartRow[], extra: Partial<StoredQuestion> = {}): StoredQuestion =>
  ({ ...sample, id: "b2-1", batch: "b2", item: null, rows, note: null, status: "open", ...extra }) as StoredQuestion;

const WSL: HostView = { ...LOCAL_HOST, name: "WSL Ubuntu", kind: { type: "wsl", distro: "Ubuntu" }, settings: { ...LOCAL_HOST.settings, agentsAtOnce: 2 } };
const SITE_ONLY: HostView = { ...LOCAL_HOST, name: "Build box", kind: { type: "ssh", alias: "build-box" }, clones: [{ repo: "acme/site", path: "/code/site" }] };

const items = (...ns: number[]): ReadonlyMap<ItemId, Item> =>
  new Map(ns.map((n) => [`acme-demo-${n}`, { ...item, n, title: `Item ${n}`, worker: null, pr: null, batch: "b2" } as Item]));

const facts = (extra: Partial<StartFacts> = {}): StartFacts => ({
  items: items(102, 103, 104, 106),
  batches: { b2: batch },
  hosts: [LOCAL_HOST, WSL, SITE_ONLY],
  classes: CLASSES,
  inbox: [],
  plansFirst: new Set(),
  ...extra,
});

/** A taken `repoSettings` doc of acme/demo with these bounds. */
const bounds = (workerFloor: string, workerCeiling: string): InboxEntry =>
  ({ id: "1-repoSettings-a", kind: "repoSettings", repo: "acme/demo", workerFloor, workerCeiling, at: "2026-10-28T09:00:00Z", doneAt: "2026-10-28T09:00:01Z", note: null }) as InboxEntry;

describe("which Questions are start cards", () => {
  test("a start Question, and a batch's old gate (a confirm `<batch id>-<k>`), are start cards; the rate card is its own", () => {
    expect(isStartCard({ id: "b2-1", kind: "start" })).toBe(true);
    expect(isStartCard({ id: "acme-demo-24-start-1", kind: "start" })).toBe(true);
    expect(isStartCard({ id: "run-1", kind: "confirm" })).toBe(true);
    expect(isStartCard({ id: "b12-3", kind: "confirm" })).toBe(true);
    // A request's "Which repository?" `run-<k>` is a choice; a usage card a confirm of another id.
    expect(isStartCard({ id: "run-1", kind: "choice" })).toBe(false);
    expect(isStartCard({ id: "usage-acme-demo-38-1", kind: "confirm" })).toBe(false);
    expect(isStartCard({ id: "b2-rate-1", kind: "confirm" })).toBe(false);
    expect(isRateCard({ id: "b2-rate-1", kind: "confirm" })).toBe(true);
    expect(isRateCard({ id: "run-rate-2", kind: "confirm" })).toBe(true);
    expect(isRateCard({ id: "b2-1", kind: "confirm" })).toBe(false);
  });

  test("a card's batch is its own: the start Question's `batch`, else its id's prefix; a loose Item's card has none", () => {
    expect(startCardBatch({ id: "b2-1", kind: "start", batch: "b2" })).toBe("b2");
    expect(startCardBatch({ id: "acme-demo-24-start-1", kind: "start", batch: null })).toBeNull();
    expect(startCardBatch({ id: "run-3", kind: "confirm" })).toBe("run");
    expect(startCardBatch({ id: "b4-rate-1", kind: "confirm" })).toBe("b4");
    expect(startCardBatch({ id: "acme-demo-104-1", kind: "choice" })).toBeNull();
  });
});

describe("startCardOf", () => {
  test("a_batch_card_has_a_row_per_item_with_its_chips", () => {
    const view = startCardOf(card([row(102, { size: "few", risk: "data" }), row(103, { tier: null, host: null, size: null, risk: null })]), facts());

    expect(view).toMatchObject({ shape: "batch", legacy: false, head: "START? · BATCH epic #40 · 2 ITEMS", place: "acme/demo", title: "Start these 2 Items?" });
    expect(view?.rows.map(({ item, number, title, flow, tierWords, host, sizeRisk }) => ({ item, number, title, flow, tierWords, host, sizeRisk }))).toEqual([
      { item: "acme-demo-102", number: "#102", title: "Item 102", flow: "Feature", tierWords: "sonnet, high", host: "This machine", sizeRisk: "medium · data" },
      // Not rated yet: no Tier, no machine, no size.
      { item: "acme-demo-103", number: "#103", title: "Item 103", flow: "Feature", tierWords: null, host: null, sizeRisk: null },
    ]);
  });

  test("the_model_chip_offers_the_bounds_only", () => {
    const view = startCardOf(card([row(102, { tier: "c2/high" }), row(103, { tier: "c4/high" })]), facts({ inbox: [bounds("c2/medium", "c3/high")] }));

    expect(view?.rows[0]?.tiers.map(({ value, label }) => [value, label])).toEqual([
      ["c2/medium", "sonnet, medium"],
      ["c2/high", "sonnet, high"],
      ["c3/medium", "opus, medium"],
      ["c3/high", "opus, high"],
    ]);
    // A row the engine put outside the bounds keeps its Tier as the chip's value, first, and offers the bounds.
    expect(view?.rows[1]?.tiers.map(({ value }) => value)).toEqual(["c4/high", "c2/medium", "c2/high", "c3/medium", "c3/high"]);
  });

  test("the model chip offers the default bounds with no repoSettings doc", () => {
    const view = startCardOf(card([row(102)]), facts());

    expect(view?.rows[0]?.tiers.map(({ value }) => value)).toEqual(["c1/medium", "c2/medium", "c2/high", "c3/medium", "c3/high"]);
  });

  test("the_machine_chip_offers_machines_with_the_clone", () => {
    const view = startCardOf(card([row(102)]), facts());

    expect(view?.rows[0]?.hosts).toEqual(["This machine", "WSL Ubuntu"]);
  });

  test("a_question_first_row_says_so, and a row in another batch is listed, not counted", () => {
    const view = startCardOf(card([row(102, { questionFirst: true }), row(103), row(104, { inBatch: "iteration 12" })]), facts());

    expect(view?.rows.map(({ questionFirst, inBatch }) => [questionFirst, inBatch])).toEqual([
      [true, null],
      [false, null],
      [false, "iteration 12"],
    ]);
    expect(view).toMatchObject({ title: "Start these 2 Items?", head: "START? · BATCH epic #40 · 2 ITEMS", counted: 2 });
  });

  test("a_loose_item_card_has_one_row", () => {
    const loose = { ...card([row(24, { title: "Date format in exports" })]), id: "acme-demo-24-start-1", batch: null, item: "acme-demo-24" } as StoredQuestion;

    const view = startCardOf(loose, facts({ items: items(24) }));

    expect(view).toMatchObject({ shape: "loose", head: "START? · #24 · acme/demo", title: "Start #24 Date format in exports?" });
    expect(view?.rows).toHaveLength(1);
  });

  test("a batch's old gate (the migrated `run-<k>`) reads its rows from the Items it lists", () => {
    const gate = { ...(gateJson as object), id: "run-1", status: "open", items: ["acme-demo-102", "acme-demo-999"] } as unknown as StoredQuestion;
    const run: Batch = { ...batch, id: "run", name: "iteration 12" };
    // The engine clamped #102's start to the ceiling: its rating said opus, high.
    const rated = new Map([["acme-demo-102", { ...item, n: 102, title: "Add a duration column", tier: "c2/high", rating: { tier: "c3/high", signals: { size: "few", risk: "data" } } } as unknown as Item]]);

    const view = startCardOf(gate, facts({ items: rated, batches: { run } }));

    expect(view).toMatchObject({ shape: "batch", legacy: true, head: "START? · BATCH iteration 12 · 1 ITEM", title: "Start this Item?", plan: (gateJson as { draft: string }).draft });
    // An id the state no longer holds is left out; the old gate's chips are the Item's and cannot change; a clamped
    // row keeps its rated Tier beside the one it starts on.
    expect(view?.rows.map(({ item, title, tierWords, sizeRisk, risk, tiers, hosts }) => ({ item, title, tierWords, sizeRisk, risk, tiers, hosts }))).toEqual([
      { item: "acme-demo-102", title: "Add a duration column", tierWords: "sonnet, high (rated opus, high)", sizeRisk: "medium · data", risk: "data", tiers: [], hosts: [] },
    ]);
  });

  test("an old gate that lists no Item the state holds stays a plain Yes and No (R21)", () => {
    const gate = { ...(gateJson as object), id: "run-1", status: "open", items: ["acme-demo-999"] } as unknown as StoredQuestion;
    const older = { ...gate } as StoredQuestion & { items?: unknown };
    delete older.items;

    expect(startCardOf(gate, facts())).toBeNull();
    expect(startCardOf(older, facts())).toBeNull();
  });

  test("any other Question has no start card", () => {
    expect(startCardOf({ id: "acme-demo-104-1", kind: "choice", status: "open" } as StoredQuestion, facts())).toBeNull();
  });
});

// Issue #12: the start card says whose issues its batch takes and how many rows are other people's, before any paid call.
describe("other people's issues", () => {
  test("a row names who has another person's issue; the card counts them under its batch's filter", () => {
    const view = startCardOf(card([row(102, { assignedTo: ["ann", "bob"] }), row(103), row(104, { assignedTo: ["ann"] })]), facts({ batches: { b2: { ...batch, source: { type: "view", project: "acme/6", view: 2 } } } }));

    expect(view?.rows.map((each) => each.assignedTo)).toEqual([["ann", "bob"], [], ["ann"]]);
    expect([view?.assignees, view?.others]).toEqual(["Filter: all assignees · 2 of 3 assigned to other people", 2]);
  });

  test("my iteration's card says so; a source with no board filter says only the count, and nothing with none", () => {
    expect(startCardOf(card([row(102)]), facts())?.assignees).toBe("Filter: assigned to me");
    const epic = { b2: { ...batch, source: { type: "epic", ref: "acme/demo#40" } } as Batch };
    expect(startCardOf(card([row(102, { assignedTo: ["ann"] }), row(103)]), facts({ batches: epic }))?.assignees).toBe("1 of 2 assigned to other people");
    expect(startCardOf(card([row(102)]), facts({ batches: epic }))?.assignees).toBeNull();
  });

  test("a row in another batch is not counted", () => {
    const view = startCardOf(card([row(102, { assignedTo: ["ann"], inBatch: "Sprint 11" }), row(103)]), facts());
    expect([view?.assignees, view?.others]).toEqual(["Filter: assigned to me", 0]);
  });
});

describe("startFooter", () => {
  test("the_footer_counts_start_now_and_wait by the engine's startsNow", () => {
    // The engine's answer per row (Ruling R22); the HUD forecasts nothing: #104 on this machine waits though it is free.
    const view = startCardOf(
      card([
        row(102, { host: "WSL Ubuntu" }),
        row(103, { host: "WSL Ubuntu", startsNow: false, waits: "agent" }),
        row(104, { host: "This machine", startsNow: false, waits: "agent" }),
        row(106, { host: null, startsNow: false, waits: "agent" }),
      ]),
      facts(),
    )!;

    // It describes Start N: every counted row, on the engine's chips (no switch and no pick moves it).
    expect(startFooter(view, facts())).toBe("1 starts now · 3 wait for a free agent · agents at once: 2 on WSL Ubuntu, 2 on This machine");
  });

  // Ruling R34: each row that waits says the engine's reason, never "a free agent" for a usage hold.
  test("the_footer_says_the_true_reason_each_row_waits", () => {
    const rows = [
      row(102),
      row(104, { startsNow: false, waits: "usage", usageAbove: 80 }),
      row(106, { host: "WSL Ubuntu", startsNow: false, waits: "machineDown" }),
      row(107, { startsNow: false, waits: "paused" }),
      row(108, { startsNow: false, waits: "setup" }),
      row(109, { startsNow: false }),
    ];
    const view = startCardOf(card(rows), facts())!;

    expect(startFooter(view, facts())).toBe(
      `1 starts now · 1 waits: usage above 80 % · 1 waits: paused · 1 waits: WSL Ubuntu is down · 1 waits for the repository's setup · 1 waits · agents at once: 2 on This machine`,
    );
    // Task 7b M1: the threshold is the engine's, per row (the hold rule's, or the ask rule's); none while it probes.
    const usage = startCardOf(
      card([row(102, { startsNow: false, waits: "usage", usageAbove: 95 }), row(103, { startsNow: false, waits: "usage", usageAbove: 95 }), row(104, { startsNow: false, waits: "usage" })]),
      facts(),
    )!;
    expect(startFooter(usage, facts())).toBe("0 start now · 2 wait: usage above 95 % · 1 waits: usage");
  });

  test("a row held for its repository's clone says so (final review I2)", () => {
    const view = startCardOf(card([row(102), row(103, { startsNow: false, waits: "cloning" }), row(104, { startsNow: false, waits: "cloning" })]), facts())!;
    expect(startFooter(view, facts())).toBe("1 starts now · 2 wait for their clones · agents at once: 2 on This machine");
  });

  test("a row whose clone failed says so, with its repository's failed clones for Try again (P5-R39)", () => {
    const failed = { host: "This machine", state: { kind: "failed" as const, reason: "Repository not found" } };
    const repos = [{ repo: "acme/demo", clones: [failed, { host: "box", state: { kind: "cloning" as const } }] }] as unknown as StartFacts["repos"];
    const view = startCardOf(card([row(102), row(103, { startsNow: false, waits: "cloneFailed" })]), facts({ repos }))!;
    expect(startFooter(view, facts())).toBe("1 starts now · 1 waits: its clone failed · agents at once: 2 on This machine");
    expect(view.rows.map((each) => each.failedClones)).toEqual([[], [failed]]);
  });

  // Bounded resources: a row on a machine whose room is under a floor waits for free disk or memory there.
  test("a row held for its machine's room says which room and where", () => {
    const view = startCardOf(
      card([row(102), row(103, { startsNow: false, waits: "disk" }), row(104, { startsNow: false, waits: "disk" }), row(105, { startsNow: false, waits: "memory" })]),
      facts(),
    )!;
    expect(startFooter(view, facts())).toBe("1 starts now · 2 wait for free disk on This machine · 1 waits for free memory on This machine · agents at once: 2 on This machine");
  });

  test("a question first asks first, a followed PR starts nothing, a row in another batch is no start", () => {
    const view = startCardOf(
      card([row(102), row(103, { questionFirst: true, startsNow: false }), row(104, { follows: 42, startsNow: false }), row(106, { inBatch: "iteration 12", startsNow: false })]),
      facts(),
    )!;

    expect(startFooter(view, facts())).toBe("1 starts now · 1 asks you first · 1 follows its PR · agents at once: 2 on This machine");
  });

  test("a row that resumes starts no Worker: it resumes when the user messages it (Ruling R37)", () => {
    const only = startCardOf(card([row(102, { resumes: true, startsNow: false })]), facts())!;
    expect(startFooter(only, facts())).toBe("0 start now · 1 resumes when you message it");

    const view = startCardOf(card([row(102), row(103, { resumes: true, startsNow: false }), row(104, { resumes: true, startsNow: false })]), facts())!;
    expect(startFooter(view, facts())).toBe("1 starts now · 2 resume when you message them · agents at once: 2 on This machine");
  });

  test("a loose card and an old gate have no footer", () => {
    const loose = startCardOf({ ...card([row(24)]), id: "acme-demo-24-start-1", batch: null, item: "acme-demo-24" } as StoredQuestion, facts({ items: items(24) }))!;
    expect(startFooter(loose, facts())).toBeNull();

    const gate = { ...(gateJson as object), id: "run-1", status: "open", items: ["acme-demo-102"] } as unknown as StoredQuestion;
    expect(startFooter(startCardOf(gate, facts())!, facts())).toBeNull();
  });
});

describe("a row's marks (4a M5)", () => {
  test("a_followed_pr_row_names_its_pr_and_keeps_its_chips", () => {
    const view = startCardOf(card([row(102, { follows: 42, startsNow: false }), row(103)]), facts())!;

    expect(view.rows.map(({ follows, tiers, hosts }) => ({ follows, tiers: tiers.length, hosts: hosts.length }))).toEqual([
      // Nothing starts now, but the Item's later sessions (a fix round) take the machine and Tier chosen here.
      { follows: 42, tiers: 5, hosts: 2 },
      { follows: null, tiers: 5, hosts: 2 },
    ]);
  });

  test("a_row_planned_first_is_marked from the plan-first Items the facts name", () => {
    const view = startCardOf(card([row(102), row(103), row(104, { follows: 42, startsNow: false }), row(106, { inBatch: "iteration 12", startsNow: false })]), facts({ plansFirst: new Set(["acme-demo-102", "acme-demo-104", "acme-demo-106"]) }))!;

    // A followed PR and a row in another batch start nothing here: no plan-first mark.
    expect(view.rows.map(({ plansFirst }) => plansFirst)).toEqual([true, false, false, false]);
  });
});

describe("startAnswer", () => {
  const view = startCardOf(card([row(102), row(104), row(106, { inBatch: "iteration 12" })]), facts())!;
  const question = card([row(102), row(104), row(106, { inBatch: "iteration 12" })], { askedAt: "2026-10-28T10:30:00Z" });
  const NOW = Date.parse("2026-10-28T10:31:00Z");

  test("leave_out_and_start_selected: Start selected sends the left-out rows and the changed chips, in the sample's shape", () => {
    const doc = startAnswer(question, view, "start-selected", new Set(["acme-demo-104"]), new Map([["acme-demo-102", { tier: "c3/high" }], ["acme-demo-104", { tier: "c1/medium" }]]), NOW);

    expect(doc).toEqual({ ...answerJson, at: new Date(NOW).toISOString(), rows: [{ item: "acme-demo-102", tier: "c3/high", host: null }] });
  });

  test("Start starts every counted row: no leftOut, whatever the switches say; an unchanged chip sends no row", () => {
    const doc = startAnswer(question, view, "start", new Set(["acme-demo-104"]), new Map([["acme-demo-102", { tier: "c2/high", host: "This machine" }]]), NOW);

    expect(doc).toMatchObject({ kind: "answer", question: "b2-1", answer: "Start" });
    expect(doc).not.toHaveProperty("leftOut");
    expect(doc).not.toHaveProperty("rows");
  });

  test("not_now_sends_not_now", () => {
    const doc = startAnswer(question, view, "not-now", new Set(["acme-demo-104"]), new Map([["acme-demo-102", { tier: "c3/high" }]]), NOW);

    expect(doc).toMatchObject({ kind: "answer", question: "b2-1", questionAskedAt: "2026-10-28T10:30:00Z", answer: "Not now", attachments: [] });
    expect(doc).not.toHaveProperty("leftOut");
    expect(doc).not.toHaveProperty("rows");
  });

  test("an old gate answers with its own options, its left-out rows on Yes, never rows", () => {
    const gate = { ...(gateJson as object), id: "run-1", status: "open", items: ["acme-demo-102", "acme-demo-104"] } as unknown as StoredQuestion;
    const old = startCardOf(gate, facts({ batches: { run: { ...batch, id: "run" } } }))!;

    expect(startAnswer(gate, old, "start-selected", new Set(["acme-demo-104"]), new Map(), NOW)).toMatchObject({ answer: "Yes", leftOut: ["acme-demo-104"] });
    expect(startAnswer(gate, old, "start", new Set(["acme-demo-104"]), new Map(), NOW)).not.toHaveProperty("leftOut");
    expect(startAnswer(gate, old, "not-now", new Set(), new Map(), NOW)).toMatchObject({ answer: "No" });
  });
});

describe("answeredStart", () => {
  test("an answered Start marks its left-out rows and shows the chips it chose", () => {
    const answered = card([row(102), row(104)], { status: "answered", answer: "Start", leftOut: ["acme-demo-104"], rowChoices: [{ item: "acme-demo-102", tier: "c3/high", host: null }] });

    const { leftOut, picks } = answeredStart(answered, startCardOf(answered, facts())!);

    expect([...leftOut]).toEqual(["acme-demo-104"]);
    expect(picks.get("acme-demo-102")).toEqual({ tier: "c3/high" });
  });

  test("an old gate's No leaves every row out; a migrated gate's answer with leftOut and no rows still reads", () => {
    const gate = { ...(gateJson as object), id: "run-1", items: ["acme-demo-102", "acme-demo-104"] } as unknown as StoredQuestion;
    const old = startCardOf({ ...gate, status: "open" }, facts({ batches: { run: { ...batch, id: "run" } } }))!;

    expect([...answeredStart({ ...gate, status: "answered", answer: "No" }, old).leftOut]).toEqual(["acme-demo-102", "acme-demo-104"]);
    expect([...answeredStart({ ...gate, status: "answered", answer: "Yes", leftOut: ["acme-demo-104"] }, old).leftOut]).toEqual(["acme-demo-104"]);
  });

  test("Not now leaves no row out: nothing started, the batch's Items wait", () => {
    const answered = card([row(102)], { status: "answered", answer: "Not now" });

    expect([...answeredStart(answered, startCardOf(answered, facts())!).leftOut]).toEqual([]);
  });
});

describe("rateCardOf", () => {
  test("the rate card asks the engine's words with its options, under its batch's name", () => {
    const rate = { id: "b4-rate-1", kind: "confirm", item: null, repo: "", question: "Rate these 24 Items?", recommended: null, evidence: "A source with more than 10 Items asks first.", options: ["Rate", "Not now"], draft: null, askedAt: "2026-10-30T09:59:00Z", status: "open" } as StoredQuestion;

    expect(rateCardOf(rate, { batches: { b4: { ...batch, id: "b4", name: "label ui" } } })).toEqual({
      head: "START? · BATCH label ui",
      place: "acme/demo",
      title: "Rate these 24 Items?",
      evidence: "A source with more than 10 Items asks first.",
      options: ["Rate", "Not now"],
      assignees: "Filter: assigned to me",
    });
    expect(rateCardOf({ ...rate, id: "b4-1" } as StoredQuestion, { batches: {} })).toBeNull();
  });
});

/** A review item's row on the Reviews start card, as the engine's `review_start::row` writes it. */
const reviewRow = (n: number, title: string, read: StartRow["read"] = "new", newRow = true): StartRow => ({
  ...row(n, { title, flows: [], tier: null, host: null, size: null, risk: null, startsNow: false }),
  item: `acme-api-${n}`,
  flow: "review-request",
  review: true,
  read,
  ...(newRow ? { newRow } : {}),
});

const reviewItem = (n: number, author: string): [ItemId, Item] => [
  `acme-api-${n}`,
  { ...item, repo: "acme/api", n, worker: null, pr: null, batch: "b7", requestedReview: { author, authorIsBot: author.endsWith("[bot]"), createdAt: "2026-12-14T08:00:00Z", head: "a".repeat(40), base: "main", draft: false } } as Item,
];

const reviewsFacts = facts({
  items: new Map([reviewItem(482, "dependabot[bot]"), reviewItem(497, "teammate-a")]),
  batches: { b7: { ...batch, id: "b7", name: "Reviews", source: { type: "reviews" }, repos: ["acme/api"] } },
});

const reviewsCard = (note: string | null, automatic?: Extract<Question, { kind: "start" }>["automatic"]) =>
  ({
    ...sample,
    id: "b7-1",
    batch: "b7",
    item: null,
    rows: [reviewRow(482, "Bump spring-boot from 3.4 to 3.5", "byRule"), reviewRow(497, "Validate the import header")],
    note,
    ...(automatic ? { automatic } : {}),
    status: "open",
  }) as StoredQuestion;

describe("the Reviews start card (board R.2)", () => {
  test("a review row counts as a read, not a start", () => {
    const view = startCardOf(reviewsCard("2 new: 2 quick reads"), { ...reviewsFacts, plansFirst: new Set(["acme-api-482"]) })!;

    // Board R.2: the head counts the new rows; with no Start before, no time stands where a batch's repositories would.
    expect(view).toMatchObject({ shape: "batch", reads: true, head: "START? · Reviews · 2 NEW", place: null, title: "Read these 2 PRs?", counted: 2 });
    // Start reads each PR and starts no Worker: no planner either, and the footer counts reads, not starts or waits.
    expect(view.rows.map((each) => each.plansFirst)).toEqual([false, false]);
    expect(startFooter(view, reviewsFacts)).toBe("2 reads · 1 by rule · 1 new");
    // Start selected leaves rows out as on any start card; no row carries a chip pick.
    expect(startAnswer(reviewsCard(null), view, "start-selected", new Set(["acme-api-497"]), new Map(), 0)).toMatchObject({ answer: "Start", leftOut: ["acme-api-497"] });
  });

  test("a review row shows no tier and no machine", () => {
    const [bump, header] = startCardOf(reviewsCard(null), reviewsFacts)!.rows;

    // Board R.2: the PR by its repository's name and number, its author (a bot's without `[bot]`), no chip to change.
    expect(bump).toMatchObject({ number: "api #482", author: "dependabot", review: true, tiers: [], hosts: [], flows: [], tierWords: null, sizeRisk: null });
    expect(header).toMatchObject({ number: "api #497", author: "teammate-a" });
  });

  test("each review row says how Start reads its PR, the board's Read column", () => {
    const view = startCardOf({ ...reviewsCard(null), rows: [reviewRow(1, "A", "new"), reviewRow(2, "B", "byRule", false), reviewRow(3, "C", "kept", false), reviewRow(4, "D", "kept", false)] } as StoredQuestion, reviewsFacts)!;

    expect(view.rows.map((each) => [each.read, each.readWords])).toEqual([
      ["new", "new read"],
      ["byRule", "by rule"],
      ["kept", "kept"],
      ["kept", "kept"],
    ]);
    expect(view.head).toBe("START? · Reviews · 1 NEW");
    expect(startFooter(view, reviewsFacts)).toBe("4 reads · 2 kept · 1 by rule · 1 new");
  });

  test("the Send review Automatic line is the card's own fact, not the note's", () => {
    const api = { approvesIn: ["acme/api"], mergesIn: [] };
    expect(startCardOf(reviewsCard("2 new: 2 quick reads", api), reviewsFacts)?.automatic).toBe("Send review is Automatic in acme/api. Start reads 2 and approves the lane in acme/api.");
    // Board R.2: the Merge step's repositories are named whatever their Send review step says, by their short names.
    const merges = { approvesIn: ["acme/api"], mergesIn: ["acme/web-app", "acme/engine-core"] };
    expect(startCardOf(reviewsCard(null, merges), reviewsFacts)?.automatic).toBe(
      "Send review is Automatic in acme/api. Start reads 2 and approves the lane in acme/api. Then the bot PRs you approve in web-app and engine-core merge by their Merge step.",
    );
    // Merge alone: nothing is approved by itself, only what the user approves merges.
    expect(startCardOf(reviewsCard(null, { approvesIn: [], mergesIn: ["acme/web-app"] }), reviewsFacts)?.automatic).toBe("The bot PRs you approve in web-app merge by their Merge step.");
    expect(startCardOf(reviewsCard(null), reviewsFacts)?.automatic).toBeNull();
  });

  test("one PR reads in the singular", () => {
    const view = startCardOf({ ...reviewsCard(null), rows: [reviewRow(482, "Bump")] } as StoredQuestion, reviewsFacts)!;

    expect(view).toMatchObject({ head: "START? · Reviews · 1 NEW", title: "Read this PR?" });
    expect(startFooter(view, reviewsFacts)).toBe("1 read · 1 new");
  });

  test("the head counts the new rows since the batch's last Start, its time in the place", () => {
    const since = "2026-12-14T08:12:00.000Z";
    const view = startCardOf({ ...reviewsCard(null), rows: [reviewRow(1, "A", "kept", false), reviewRow(2, "B", "new", true)], since } as StoredQuestion, reviewsFacts)!;

    expect(view).toMatchObject({ head: "START? · Reviews · 1 NEW", place: `since ${clockTime(since)}` });
    // The footer counts the new reads, not the new rows.
    expect(startFooter(view, reviewsFacts)).toBe("2 reads · 1 kept · 1 new");
  });

  test("a batch's card of Items reads no PRs", () => {
    expect(startCardOf(card([row(102)]), facts())).toMatchObject({ reads: false });
  });
});
