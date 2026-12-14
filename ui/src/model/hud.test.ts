import { workspaceOfBatch } from "./liveBatch";
import { describe, expect, test } from "vitest";
import type { Decision } from "../protocol/generated/Decision";
import type { EngineStatus } from "../protocol/generated/EngineStatus";
import type { GateWord } from "../protocol/generated/GateWord";
import type { Workspace } from "../protocol/generated/Workspace";
import type { HudState } from "../protocol/generated/HudState";
import type { InboxDoc } from "../protocol/generated/InboxDoc";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { Item } from "../protocol/generated/Item";
import type { Pr } from "../protocol/generated/Pr";
import type { Question } from "../protocol/generated/Question";
import type { LiveBatch } from "./liveBatch";
import inboxAnswerJson from "../../../fixtures/samples/inbox-answer.json";
import inboxAnswerClarifyJson from "../../../fixtures/samples/inbox-answer-clarify.json";
import inboxApprovalJson from "../../../fixtures/samples/inbox-approval.json";
import inboxCommandJson from "../../../fixtures/samples/inbox-command.json";
import inboxDismissJson from "../../../fixtures/samples/inbox-dismiss.json";
import inboxMessageJson from "../../../fixtures/samples/inbox-message.json";
import inboxRequestJson from "../../../fixtures/samples/inbox-request.json";
import inboxStartJson from "../../../fixtures/samples/inbox-new-batch.json";
import itemJson from "../../../fixtures/samples/item.json";
import itemUnratedJson from "../../../fixtures/samples/item-unrated.json";
import questionPlanJson from "../../../fixtures/samples/question-plan.json";
import questionChoiceJson from "../../../fixtures/samples/question-choice.json";
import questionConfirmJson from "../../../fixtures/samples/question-confirm.json";
import questionConfirmUsageJson from "../../../fixtures/samples/question-confirm-usage.json";
import questionPermissionJson from "../../../fixtures/samples/question-permission.json";
import questionQaJson from "../../../fixtures/samples/question-qa.json";
import questionTextJson from "../../../fixtures/samples/question-text.json";
import batchJson from "./liveBatch.sample.json";
import parity from "../../../fixtures/parity.json";
import linesJson from "../../../fixtures/hud-lines.json";
import type { HostView } from "../protocol/generated/HostView";
import type { ItemId } from "../protocol/generated/ItemId";
import { LOCAL_HOST } from "../transport/localHost";

import { actionabilityRank, cellName, cellTone, hexFor, isBlockedCell } from "./hex";
import { MESSAGE_LIMIT_MS, agentNameOf, canMessage, historyLines, itemTypeLabel, itemTypeName, latestMessage, messageState } from "./messages";
import { isOffline, isWritable, toViewModel, usageReadout } from "./hud";
import { announcementKey, questionAnnouncement, spokenLine, type SpokenKey } from "./spoken";
import { clockTime } from "./time";
import { cherryPickLine, countsOf, groupCounts, itemLinks, repoAndNumber } from "./items";
import { fromStore } from "./fromStore";
import { gateLabel, gateWordsOf, nextText, prMoveOf } from "./prMove";
import { cellGroup, type CellSub, type CellWord } from "./cell";
import { hiveColumns, hiveColumnsWithin, hivePositions, hiveWidth } from "./geometry";
import { inboxAnswer, inboxApproval, inboxCommand, inboxId, inboxMessage, inboxRequest, inboxClarify } from "./inboxDocs";
import { isQaCard, qaAnswer, qaMarksOf, qaNextOpen, qaProgress, questionCard, type PermissionCard, type QaCard, type QaMark, type QaMarkVerdict } from "./questionCard";
import { mayWithdraw, requestRepoLink, requestCell, requestKind, shownRequests } from "./request";
import { needsYouRows, questionLists, questionRow, questionsFor, canClarify } from "./questionColumn";
import type { GateWords, QuestionDoc, QuestionReply, QuestionStatus, RequestStatus, StoredMessage, StoredQuestion } from "./types";

type Of<K extends InboxDoc["kind"]> = Extract<InboxDoc, { kind: K }>;
type QuestionOf<K extends Question["kind"]> = Extract<Question, { kind: K }>;

// The samples are the engine's round-trip fixtures: the shapes the protocol carries.
const inboxAnswerSample = inboxAnswerJson as Of<"answer">;
const inboxAnswerClarifySample = inboxAnswerClarifyJson as Of<"answer">;
const inboxApprovalSample = inboxApprovalJson as Of<"approval">;
const inboxCommandSample = inboxCommandJson as Of<"command">;
const inboxDismissSample = inboxDismissJson as Of<"dismiss">;
const inboxMessageSample = inboxMessageJson as Of<"message">;
const inboxRequestSample = inboxRequestJson as Of<"request">;
const inboxStartSample = inboxStartJson as Of<"newBatch">;
// JSON widens the gate words to string, so the item goes through unknown.
const item = itemJson as unknown as Item;
const questionPlan = questionPlanJson as unknown as QuestionOf<"plan">;
const questionChoice = questionChoiceJson as QuestionOf<"choice">;
const questionConfirm = questionConfirmJson as QuestionOf<"confirm">;
const questionPermission = questionPermissionJson as QuestionOf<"permission">;
const questionQa = questionQaJson as QuestionOf<"qa">;
const questionText = questionTextJson as QuestionOf<"text">;
const run = batchJson as LiveBatch;
/** A workspace with no pause and no usage read: what the view model reads of a snapshot. */
const workspace: Workspace = { batches: {}, looseBeganAt: null, paused: null };

/** A host as the snapshot shows it; a test names it and sets its state. */
const SAMPLE_HOST: HostView = LOCAL_HOST;

const READY: EngineStatus = { state: "ready", message: null, stderrTail: [] };
const engineIn = (state: EngineStatus["state"]): EngineStatus => ({ ...READY, state });

const LAST_WAKE_MS = Date.parse(run.lastWake ?? "");
const NEXT_WAKE_MS = Date.parse(run.nextWake ?? "");
const WAKE_MS = NEXT_WAKE_MS - LAST_WAKE_MS;

const itemDoc = { id: "acme-demo-101", ...item };
const choiceDoc = { id: "acme-demo-101-1", ...questionChoice, status: "open" } as ChoiceDoc;

type ChoiceDoc = Extract<QuestionDoc, { kind: "choice" }> & QuestionReply;

/** `fromStore` takes the protocol's types; a test's partial or malformed docs cross this boundary. */
const stored = (stateDoc: unknown, inbox: unknown[] = [], itemViews?: Parameters<typeof fromStore>[2]) =>
  fromStore(stateDoc as HudState | null, inbox as InboxEntry[], itemViews);

function qaCardOf(doc: QuestionDoc): QaCard {
  const card = questionCard(doc);
  if (!isQaCard(card)) {
    throw new Error("expected a QA card with tests");
  }
  return card;
}

/** Fields a test sets on a doc, well-formed or not: several tests check what the model does with bad data. */
type Loose = Record<string, unknown>;

function itemWith(overrides: Loose): Item & { id: string } {
  const next = { ...item, ...overrides } as Item;
  return { ...next, id: (overrides["id"] as string | undefined) ?? `${next.repo.replaceAll("/", "-")}-${next.n}` };
}

function isRecent(isoTimestamp: string) {
  return Math.abs(Date.now() - Date.parse(isoTimestamp)) < 5000;
}

describe("toViewModel", () => {
  // The Review desk (boards R.0, R.3): a review item has no cell; its desk row draws the same words.
  test("a review item has no hex and its cell state for the desk", () => {
    const review: Item = {
      n: 482,
      repo: "acme/api",
      title: "Bump spring-boot",
      source: "board",
      class: "in-review",
      worker: null,
      pr: null,
      next: "",
      history: {},
      requestedReview: { author: "dependabot[bot]", authorIsBot: true, createdAt: "2026-12-01T08:00:00Z", head: "a".repeat(40), base: "main", draft: false },
    } as unknown as Item;
    const viewModel = toViewModel({ hosts: [], parked: new Set(), engine: READY, workspace: { paused: null, usage: null, batches: {} } as unknown as Workspace, items: [{ ...review, id: "acme-api-482" } as never], questions: [], commands: [], now: NEXT_WAKE_MS });
    expect(viewModel.hexes).toEqual([]);
    expect(viewModel.reviewCells.get("acme-api-482" as never)).toEqual({ word: "TODO", sub: null, badge: null });
  });

  test("renders the empty state when every collection is empty", () => {
    const viewModel = toViewModel({ hosts: [], parked: new Set(),
      engine: READY,
      workspace: null,
      items: [],
      questions: [],
      commands: [],
      now: NEXT_WAKE_MS,
    });

    expect(viewModel).toEqual({
      reactorState: "booting",
      groups: { "needs-you": 0, working: 0, waits: 0, problem: 0, done: 0 },
      line: { "needs-you": 0, working: 0, others: 0, waits: 0, problem: 0 },
      agents: { running: 0, limit: 0 },
      doneToday: 0,
      hexes: [],
      reviewCells: new Map(),
      chips: [],
      questionCards: [],
      pendingCommands: [],
      offline: false,
      usage: null,
      usageLimit: null,
    });
  });

  // Offline comes from the engine status.
  test("marks the workspace offline while the engine is stopped or out of date", () => {
    for (const state of ["stopped", "out-of-date"] as const) {
      const viewModel = toViewModel({ hosts: [], parked: new Set(),
        engine: engineIn(state),
        workspace,
        items: [],
        questions: [],
        commands: [],
        now: NEXT_WAKE_MS,
      });

      expect(viewModel.offline, state).toBe(true);
      expect(viewModel.reactorState, state).toBe("offline");
    }
  });

  test("keeps the workspace's state while the engine starts, restarts or is ready", () => {
    for (const state of ["ready", "starting", "restarting"] as const) {
      const viewModel = toViewModel({ hosts: [], parked: new Set(),
        engine: engineIn(state),
        workspace,
        items: [itemDoc],
        questions: [],
        commands: [],
        now: NEXT_WAKE_MS + 100 * WAKE_MS,
      });

      expect(viewModel.offline, state).toBe(false);
      expect(viewModel.reactorState, state).toBe("working");
    }
  });

  // D6: OFFLINE, then PAUSED, then the rest (an open card makes the header's word WAITING, not the reactor's state).
  test("reads paused while the user paused, over working, and offline over paused", () => {
    const paused = { ...workspace, paused: { at: "2026-10-29T10:00:00Z" } };
    const at = (engine: EngineStatus) =>
      toViewModel({ hosts: [], parked: new Set(), engine, workspace: paused, items: [itemDoc], questions: [choiceDoc], commands: [], now: NEXT_WAKE_MS }).reactorState;

    expect(at(READY)).toBe("paused");
    expect(at(engineIn("stopped"))).toBe("offline");
    expect(toViewModel({ hosts: [], parked: new Set(), engine: READY, workspace, items: [itemDoc], questions: [], commands: [], now: NEXT_WAKE_MS }).reactorState).toBe("working");
    expect(toViewModel({ hosts: [], parked: new Set(), engine: READY, workspace, items: [itemWith({ worker: null })], questions: [], commands: [], now: NEXT_WAKE_MS }).reactorState).toBe("waiting");
  });

  test("counts the cells by who must act", () => {
    const viewModel = toViewModel({ hosts: [], parked: new Set(),
      engine: READY,
      workspace,
      items: [itemDoc, itemWith({ n: 102, class: "done", worker: null })],
      questions: [],
      commands: [],
      now: NEXT_WAKE_MS - 90_000,
    });

    expect(viewModel.groups).toEqual({ "needs-you": 0, working: 1, waits: 0, problem: 0, done: 1 });
  });


  // Issue #102: "agents <running> of <limit>" beside the usage, the limit the ticked machines' agents at once; the counts
  // line's "working" the agents that run, an idle session's Item waiting.
  test("counts the running agents against the limit", () => {
    const hosts: HostView[] = [
      { ...SAMPLE_HOST, settings: { ...SAMPLE_HOST.settings, agentsAtOnce: 2, agents: true, buildsAtOnce: null, callsAtOnce: 4 } },
      { ...SAMPLE_HOST, name: "Build box", settings: { ...SAMPLE_HOST.settings, agentsAtOnce: 3, agents: false } },
    ];
    const working = (n: number) => itemWith({ id: `acme-demo-${n}`, n, pr: null, step: "implement", next: "", worker: { state: "working", port: null, host: "This machine" } });
    const viewModel = toViewModel({ hosts, parked: new Set(),
      engine: READY,
      workspace,
      items: [working(1), working(2), working(3)],
      questions: [],
      commands: [],
      itemViews: { ["acme-demo-1" as ItemId]: { batchMark: null, startInFlight: false, session: "busy" }, ["acme-demo-2" as ItemId]: { batchMark: null, startInFlight: false, session: "idle" } },
      now: NEXT_WAKE_MS,
    });

    // The session not read goes by the stored state: two WORKING cells, two agents, the limit the ticked machine's.
    expect(viewModel.agents).toEqual({ running: 2, limit: 2 });
    expect(viewModel.hexes.map((hex) => hex.label).toSorted()).toEqual(["IDLE", "WORKING", "WORKING"]);
    expect(viewModel.line).toEqual({ "needs-you": 0, working: 2, others: 0, waits: 1, problem: 0 });
    expect(viewModel.groups).toEqual({ "needs-you": 0, working: 2, waits: 1, problem: 0, done: 0 });
  });

  test("marks the hex of an item with an open question as a question", () => {
    const viewModel = toViewModel({ hosts: [], parked: new Set(),
      engine: READY,
      workspace,
      items: [itemDoc, itemWith({ id: "acme-demo-102", n: 102 })],
      questions: [choiceDoc],
      commands: [],
      now: NEXT_WAKE_MS,
    });

    const [asked, other] = viewModel.hexes;
    expect(asked?.state).toEqual({ word: "QUESTION", sub: null, badge: null });
    expect(asked?.line2).toBe("demo-101");
    expect(other?.state).toEqual({ word: "WORKING", sub: "FIXING", badge: null });
  });

  test("marks the hex of an item whose only open Question is a QA plan as QA, in its own tone", () => {
    // Item 1 of the improvements: a QA plan is its own type, distinct from QUESTION. The engine holds the Worker
    // `blocked` while the plan waits, and the ask still takes the cell over.
    const waiting = itemWith({ id: "acme-demo-101", n: 101, worker: { state: "blocked", port: 3101 } });
    const qaDoc = { id: "acme-demo-101-1", ...questionQa, item: "acme-demo-101", status: "open" } as StoredQuestion;
    const viewModel = toViewModel({ hosts: [], parked: new Set(), engine: READY, workspace, items: [waiting], questions: [qaDoc], commands: [], now: NEXT_WAKE_MS });

    const [asked] = viewModel.hexes;
    expect(asked?.label).toBe("QA");
    expect(asked?.phoneLabel).toBe("QA");
    expect(asked?.line2).toBe("demo-101");

    const withChoice = toViewModel({ hosts: [], parked: new Set(), engine: READY, workspace, items: [waiting], questions: [qaDoc, choiceDoc], commands: [], now: NEXT_WAKE_MS });
    expect(withChoice.hexes[0]?.label).toBe("QUESTION");
  });

  test("leaves the hex alone when its question is answered", () => {
    const viewModel = toViewModel({ hosts: [], parked: new Set(),
      engine: READY,
      workspace,
      items: [itemDoc],
      questions: [{ ...choiceDoc, status: "answered" as const }],
      commands: [],
      now: NEXT_WAKE_MS,
    });

    expect(viewModel.hexes[0]?.label).toBe("WORKING");
  });
});

describe("hexFor", () => {
  test("derives the id from the repo and the number", () => {
    expect(hexFor(item).id).toBe("acme-demo-101");
  });

  test("gives each item class its state word and tone", () => {
    const expected = {
      done: ["MERGED", "merged"],
      skipped: ["SKIPPED", "idle"],
      blocked: ["BLOCKED", "blocked"],
      chained: ["CHAINED", "idle"],
      umbrella: ["UMBRELLA", "idle"],
      "in-review": ["WAITING FOR", "working"],
      resume: ["RESUME", "idle"],
      todo: ["TODO", "idle"],
      "cherry-pick": ["WAITING FOR", "working"],
    };
    for (const [itemClass, [label, tone]] of Object.entries(expected)) {
      const hex = hexFor(itemWith({ class: itemClass, worker: null }));
      expect([hex.label, cellTone(hex.label)], itemClass).toEqual([label, tone]);
    }
  });

  // Plan 3A Task 13 (3A-U1); R9: a cherry-pick keeps no word of its own, only the CP badge; counted under in review.
  test("a cherry-pick item wears its PR's state and the CP badge", () => {
    const picking = itemWith({ class: "cherry-pick", worker: null, pr: null });
    const hex = hexFor(picking);

    expect(hex.state).toEqual({ word: "PR · CI", sub: null, badge: "CP" });
    expect(countsOf([picking])).toEqual({ todo: 0, working: 0, inReview: 1, merged: 0, blocked: 0 });
    const started = { at: "2026-11-07T10:00:00.000Z", line: "cherry-pick of PR #37 onto release/12" };
    const opened = { at: "2026-11-07T10:05:00.000Z", line: "PR #38 opened: https://github.com/acme/demo/pull/38" };
    expect(cherryPickLine({ class: "cherry-pick", pr: null, history: [started] })).toBe("cherry-pick of PR #37 onto release/12");
    expect(
      cherryPickLine({
        class: "cherry-pick",
        pr: { number: 38, review: null, gates: ["ok", "ok", "wait", "na"] },
        history: [opened, started],
      }),
    ).toBe("cherry-pick PR #38 onto release/12");
    expect(cherryPickLine({ class: "in-review", pr: null, history: [started] })).toBe(null);
    // Its PR is followed as an in-review one's: a Worker at work on it is Jarvis's move.
    const pr = { number: 38, review: null, gates: ["ok", "run", "wait", "na"] } as Item["pr"];
    const working = itemWith({ class: "cherry-pick", pr, worker: { state: "working", port: null, host: "This machine" } });
    expect(prMoveOf(working).text).toBe("Jarvis works on the PR");
    expect(hexFor(working).state).toEqual({ word: "WORKING", sub: "FIXING", badge: "CP" });
    expect(nextText(itemWith({ class: "cherry-pick", pr: null, worker: null, next: "" }))).toBe("merged; its cherry-pick follows");
  });

  test("lets a live worker override the class word; a failed one is BLOCKED", () => {
    const expected = {
      working: ["WORKING", "working"],
      blocked: ["BLOCKED", "blocked"],
      failed: ["BLOCKED", "blocked"],
    };
    for (const [state, [label, tone]] of Object.entries(expected)) {
      const hex = hexFor(itemWith({ worker: { ...item.worker, state } }));
      expect([hex.label, cellTone(hex.label)], state).toEqual([label, tone]);
    }
  });

  // Item 15 of the improvements, Ruling I-4: a Worker whose start has not landed (no host yet) is STARTING, in the
  // working tone; Review Focus 1: a start that failed or a Worker not new never is.
  test("a start in flight is STARTING, in the working tone", () => {
    const inFlight = { asks: [], hostDown: false, held: null, paused: false, startInFlight: true, ratingInFlight: false, sessionIdle: false, relaying: false };
    const starting = hexFor(itemWith({ class: "todo", pr: null, worker: { state: "working", port: 3105, host: "local" } }), inFlight);
    expect([starting.label, starting.phoneLabel, cellTone(starting.label)]).toEqual(["STARTING", "STARTS", "working"]);
    expect(starting.line2).toBe("101 · :3105");
    const landed = hexFor(itemWith({ class: "todo", pr: null, worker: { state: "working", port: 3105, host: "local" } }));
    expect(landed.label).toBe("WORKING");
    const failed = hexFor(itemWith({ class: "blocked", pr: null, worker: null, next: "worker could not start: no clone" }));
    expect(failed.label).toBe("BLOCKED");
    for (const state of ["blocked", "failed", "done"] as const) {
      expect(hexFor(itemWith({ worker: { state, port: null } })).label, state).not.toBe("STARTING");
    }
  });

  test("falls back to the class word when the worker is done", () => {
    const hex = hexFor(itemWith({ worker: { ...item.worker, state: "done" } }));

    expect(hex.state).toEqual({ word: "WAITING FOR", sub: "@reviewer-a", badge: null });
  });

  test("shows an unknown item class as unknown with its raw token", () => {
    const hex = hexFor(itemWith({ class: "parked", worker: null }));

    expect([hex.label, cellTone(hex.label)]).toEqual(["UNKNOWN", "idle"]);
    expect(hex.line2).toBe("parked");
  });

  test("shows an unknown worker state as unknown with its raw token", () => {
    const hex = hexFor(itemWith({ worker: { ...item.worker, state: "idle" } }));

    expect(hex.label).toBe("UNKNOWN");
    expect(hex.line2).toBe("idle");
  });

  test("marks a known item as not unknown", () => {
    expect(hexFor(item).label).not.toBe("UNKNOWN");
  });

  test("shows an unknown item class as unknown under a live worker", () => {
    const hex = hexFor(itemWith({ class: "parked" }));

    expect(hex.label).toBe("UNKNOWN");
    expect(hex.line2).toBe("parked");
  });

  test("renders every item when one has an unknown class", () => {
    const viewModel = toViewModel({ hosts: [], parked: new Set(),
      engine: READY,
      workspace,
      items: [itemWith({ class: "parked" }), itemWith({ n: 102 })],
      questions: [],
      commands: [],
      now: NEXT_WAKE_MS,
    });

    expect(viewModel.hexes.map((hex) => [hex.id, hex.label])).toEqual([
        ["acme-demo-101", "UNKNOWN"],
        ["acme-demo-102", "WORKING"],
      ]);
  });

  test("names the cell by the item title", () => {
    expect(hexFor(item).title).toBe(item.title);
  });

  test("shows the number and the port on line 2 of a working cell", () => {
    expect(hexFor(item).line2).toBe("101 · :3101");
  });

  test("shows the repo and number on line 2 of a blocked or failed worker", () => {
    for (const state of ["blocked", "failed"]) {
      const hex = hexFor(itemWith({ worker: { ...item.worker, state } }));
      expect(hex.line2, state).toBe("demo-101");
    }
  });

  test("shows the PR number on line 2 of a review or merged cell", () => {
    for (const itemClass of ["in-review", "done"]) {
      const hex = hexFor(itemWith({ class: itemClass, worker: null }));
      expect(hex.line2, itemClass).toBe("#120");
    }
  });

  test("shows the repo and number on line 2 of the other classes", () => {
    for (const itemClass of ["todo", "resume", "blocked", "skipped"]) {
      const hex = hexFor(itemWith({ class: itemClass, worker: null }));
      expect(hex.line2, itemClass).toBe("demo-101");
    }
  });

  test("falls back to the repo and number on line 2 of a review cell without a PR", () => {
    const hex = hexFor(itemWith({ worker: null, pr: null }));

    expect(hex.line2).toBe("demo-101");
  });

  test("takes the four gate words and whose move from the PR", () => {
    const hex = hexFor(itemWith({ worker: { ...item.worker, state: "done" } }));

    expect(hex.gates).toEqual(["ok", "ok", "wait", "ok"]);
    expect(hex.move?.text).toBe("reviewer-a approves the head");
    expect(hex.move?.on).toBe("reviewer-a");
    // The sample's Worker works on the PR: that is Jarvis's move over the stored wait.
    expect(hexFor(item).move?.text).toBe("Jarvis works on the PR");
  });

  test("gives four not-applicable gates and no move to an item without a PR", () => {
    const hex = hexFor(itemWith({ pr: null }));

    expect(hex.gates).toEqual(["na", "na", "na", "na"]);
    expect(hex.move).toBe(null);
  });

  test("carries the next step", () => {
    const hex = hexFor(itemWith({}));

    expect(hex.next).toBe(item.next);
  });
});

describe("repoAndNumber", () => {
  test("joins the last repository segment and the issue number", () => {
    expect(repoAndNumber(item)).toBe("demo-101");
  });
});

describe("questionCard", () => {
  test("maps a choice question with its recommended option", () => {
    expect(questionCard(choiceDoc)).toEqual({
      id: "acme-demo-101-1",
      kind: "choice",
      ask: "question",
      title: questionChoice.question,
      head: null,
      window: null,
      evidence: questionChoice.evidence,
      why: questionChoice.why,
      options: questionChoice.options,
      recommendedIndex: 0,
      allowsText: true,
      draft: null,
    });
  });

  // Issue #25: a rating Question asked before the rater named its option by index holds a sentence that starts with
  // its option; the card still marks that option. A card with no `why` carries none.
  test("marks the option a stored recommendation starts with, and carries no why it does not have", () => {
    const stored = {
      ...choiceDoc,
      options: ["List A only", "List B only", "Both"],
      recommended: "List A only, joining each row to its record by id.",
      why: undefined,
    } as QuestionDoc;
    const card = questionCard(stored);
    expect(card.recommendedIndex).toBe(0);
    expect(card).not.toHaveProperty("why");
  });

  test("a yes/no confirm marks its recommended Yes and carries its why", () => {
    const card = questionCard({ id: "acme-demo-101-2", ...questionConfirm });
    expect(card).toMatchObject({ recommendedIndex: 0, why: questionConfirm.why });
  });

  // Board 5.13: the ceiling and window cards are gold questions with a head word of their own, each with its free answer
  // (P3 Task 17); only the window card reads the window the engine sends, its typed `window` (Task 8, `WindowFacts`), and its own options (Ruling R26).
  test("the ceiling and window cards carry their head word and the window's bar", () => {
    const ceiling = questionCard({ ...choiceDoc, id: "ceiling-acme-demo-101-1" } as QuestionDoc);
    expect(ceiling).toMatchObject({ ask: "question", head: "STRONGER MODEL?", window: null, allowsText: true });
    const usageDoc = { ...(questionConfirmUsageJson as QuestionOf<"confirm">), id: "usage-acme-demo-101-1" } as QuestionDoc;
    const usage = questionCard(usageDoc);
    expect(usage).toMatchObject({ kind: "confirm", ask: "question", head: "USAGE", window: { span: "7 days", percent: 85 }, allowsText: true });
    expect(usage.options).toEqual(["Yes", "No, wait for the reset"]);
    // A window on any other card is none, and a usage card of an older engine has no bar.
    expect(questionCard({ ...usageDoc, id: "acme-demo-101-3" } as QuestionDoc)).toMatchObject({ head: null, window: null });
    expect(questionCard({ ...usageDoc, window: undefined } as QuestionDoc)).toMatchObject({ head: "USAGE", window: null });
  });

  test("keeps the draft of a confirm question in full", () => {
    const card = questionCard({
      id: "acme-demo-101-2",
      ...questionConfirm,
    });

    expect(card.draft).toBe(questionConfirm.draft);
    expect(card.options).toEqual(["Yes", "No"]);
    expect(card.recommendedIndex).toBe(0);
  });

  test("prefills a text question with the recommended answer", () => {
    const card = questionCard({ id: "acme-demo-101-3", ...questionText });

    expect(card.options).toEqual([]);
    expect(card.recommendedIndex).toBe(-1);
    expect(card.allowsText).toBe(true);
    expect(card.draft).toBe("runs.csv");
  });

  test("gives a plan question its kind and title only, no options and no free answer: the Plan card reads the rest", () => {
    const card = questionCard({ id: "acme-demo-101-plan-1", ...questionPlan });

    expect(card).toMatchObject({ kind: "plan", ask: "plan", title: questionPlan.card.title, evidence: null });
    expect(card.options).toEqual([]);
    expect(card.allowsText).toBe(false);
    expect(card.recommendedIndex).toBe(-1);
  });

  test("tolerates a malformed question doc", () => {
    const sixOptions = ["A", "B", "C", "D", "E", "F"];
    const malformed = [
      { ...choiceDoc, options: [], recommended: "A" },
      { ...choiceDoc, options: sixOptions, recommended: "F" },
      { ...choiceDoc, recommended: undefined },
      { ...choiceDoc, recommended: null },
      { ...choiceDoc, options: undefined },
      { ...choiceDoc, options: {} },
      { ...choiceDoc, options: "abc" },
    ] as unknown as QuestionDoc[];
    for (const doc of malformed) {
      const card = questionCard(doc);
      expect(card.allowsText).toBe(true);
      expect(card.recommendedIndex).toBe(-1);
      expect(Array.isArray(card.options)).toBeTruthy();
      expect(card.options.length <= 5).toBeTruthy();
    }
    expect(questionCard({ ...choiceDoc, options: sixOptions }).options).toEqual(["A", "B", "C", "D", "E"]);
  });
});

describe("inbox docs", () => {
  const AT_MS = Date.parse(inboxCommandSample.at);

  test("an answer names its question, carries its attachments and is open until Jarvis sets doneAt", () => {
    const doc = inboxAnswer(choiceDoc, "In the table footer");

    expect({ ...doc, at: undefined }).toEqual({
        kind: "answer",
        question: "acme-demo-101-1",
        questionAskedAt: questionChoice.askedAt,
        answer: "In the table footer",
        attachments: [],
        at: undefined,
        doneAt: null,
        note: null,
      });
    expect(isRecent(doc.at)).toBeTruthy();
  });

  test("an answer has the sample shape at the given time", () => {
    const doc = inboxAnswer(choiceDoc, inboxAnswerSample.answer, [], Date.parse(inboxAnswerSample.at));

    expect({ ...doc, at: inboxAnswerSample.at }).toEqual(inboxAnswerSample);
    expect(Date.parse(doc.at)).toBe(Date.parse(inboxAnswerSample.at));
  });

  test("a clarify answer has the sample shape: the typed text, or none, and no option", () => {
    const doc = inboxClarify(choiceDoc, "", Date.parse(inboxAnswerClarifySample.at));

    expect({ ...doc, at: inboxAnswerClarifySample.at }).toEqual(inboxAnswerClarifySample);
    expect(inboxClarify(choiceDoc, "  Which table?  ").answer).toBe("Which table?");
    expect(() => inboxClarify({ id: "acme-demo-101-2", ...questionConfirm }, "")).toThrow(/only a choice question takes a clarify/);
  });

  test("rejects an answer to a plan question", () => {
    expect(() => inboxAnswer({ id: "acme-demo-101-plan-1", ...questionPlan }, "done")).toThrow(/a plan question takes no answer/);
  });

  test("a command has the sample shape", () => {
    const command = inboxCommand("retry", "acme-demo-101", AT_MS);

    expect({ ...command, at: inboxCommandSample.at }).toEqual(inboxCommandSample);
    expect(command.at).toBe(new Date(AT_MS).toISOString());
  });

  test("a request has the sample shape: the trimmed text, its type and the repository a link names", () => {
    const doc = inboxRequest({ text: `  ${inboxRequestSample.text} `, now: Date.parse(inboxRequestSample.at) });

    expect({ ...doc, at: inboxRequestSample.at }).toEqual(inboxRequestSample);
  });

  test("a request takes the repository only when the text names one", () => {
    const fromShort = inboxRequest({ text: "acme/other#5", now: AT_MS });
    const fromNumber = inboxRequest({ text: "#130", now: AT_MS });
    const freeText = inboxRequest({ text: "Add a duration column to the export in the planner app", now: AT_MS });

    expect([fromShort.type, fromShort.repo]).toEqual(["issue", "acme/other"]);
    expect([fromNumber.type, fromNumber.repo]).toEqual(["issue", null]);
    expect([freeText.type, freeText.repo]).toEqual(["text", null]);
  });

  test("a request keeps the asset records of its attachments", () => {
    const attachments = [{ id: "a".repeat(32), name: "shot.png", contentType: "image/png", sizeBytes: 10 }];

    expect(inboxRequest({ text: "Fix it", attachments, now: AT_MS }).attachments).toEqual(attachments);
  });



  test("the id sorts by time and keeps the kind", () => {
    expect(inboxId(inboxCommandSample, () => 0.5)).toBe(`${AT_MS}-command-i`);
  });
});

describe("fromStore", () => {
  const stateDoc = {
    run,
    items: { "acme-demo-101": item },
    questions: {
      "acme-demo-101-1": questionChoice,
      "acme-demo-101-2": questionConfirm,
      // A permission prompt the user handled in a terminal (the dismiss sample's).
      "acme-demo-101-4": { ...questionPermission, item: "acme-demo-101", askedAt: inboxDismissSample.questionAskedAt },
    },
  };

  test("gives a request's question the item the request became, and none while it waits", () => {
    const asked = { kind: "text", item: null, repo: "", question: "Which repository?", askedAt: "2026-10-28T09:30:00Z" };
    const request = { id: "1-request-a", kind: "request", type: "text", text: "Clean up", at: "2026-10-28T09:20:00Z", doneAt: "2026-10-28T09:30:00Z", note: null, question: "repo-x-1" };
    const docs = (inbox: unknown[]) => stored({ run, items: {}, questions: { "repo-x-1": asked } }, inbox).questions;

    expect(docs([request])[0]?.item).toBe(null);
    expect(docs([{ ...request, item: "acme-demo-req-6" }])[0]?.item).toBe("acme-demo-req-6");
  });

  test("gives the empty inputs before Jarvis writes the state", () => {
    expect(stored(null, [])).toEqual({
      workspace: null,
      items: [],
      questions: [],
      commands: [],
      requests: [],
      startDoc: null,
      parked: new Set(),
      messages: [],
    });
  });

  test("keeps the newest newBatch doc as the start doc, with its source", () => {
    const start = { id: "2-newBatch-a", ...inboxStartSample, at: "2026-10-28T09:20:00Z" };
    expect(stored(null, [start]).startDoc).toEqual({
      id: "2-newBatch-a",
      source: { type: "epic", ref: "acme/demo#100" },
      createdAt: "2026-10-28T09:20:00Z",
      doneAt: null,
      note: null,
    });
  });

  test("keeps the start doc the engine took last, whatever its writer's clock, as the engine's slice does", () => {
    const start = { id: "2-newBatch-a", ...inboxStartSample };
    // Written later by a device whose clock runs ahead, but taken first.
    const ahead = { ...start, id: "5-start-c", at: "2026-10-28T10:00:00Z", doneAt: "2026-10-28T09:21:00Z" };
    const takenLast = { ...start, id: "6-start-d", at: "2026-10-28T09:30:00Z", doneAt: "2026-10-28T09:31:00Z" };
    const waiting = { ...start, id: "7-start-e", at: "2026-10-28T09:00:00Z", doneAt: null };

    expect(stored(null, [takenLast, ahead]).startDoc?.id).toBe("6-start-d");
    expect(stored(null, [takenLast, ahead, waiting]).startDoc?.id).toBe("7-start-e");
  });





  test("a clarify reply makes the question waiting and a later answer answers it", () => {
    const state = { run, items: { "acme-demo-101": item }, questions: { "acme-demo-101-1": questionChoice } };
    const clarify = { id: "1-answer-a", ...inboxAnswerClarifySample, doneAt: "2026-10-28T09:34:30Z" };
    const answer = { id: "2-answer-b", ...inboxAnswerSample, at: "2026-10-28T09:40:00Z" };
    const message = { id: "2-message-c", ...inboxMessageSample, at: "2026-10-28T09:40:00Z" };
    const question = (inbox: unknown[]) => stored(state, inbox).questions[0]!;

    expect(question([clarify])).toMatchObject({ status: "waiting" });
    expect(questionLists([question([clarify])]).open.map(({ id }) => id)).toEqual(["acme-demo-101-1"]);
    expect(question([clarify, answer])).toMatchObject({ status: "answered", answer: inboxAnswerSample.answer });
    expect(question([answer, { ...clarify, at: "2026-10-28T09:41:00Z" }]).status).toBe("waiting");
    // As the engine's `park`: a later message for the Item lets it go, so the Question is open again.
    expect(question([clarify, message]).status).toBe("open");
    // A clarify to the Question as asked before (another askedAt) is no reply to it.
    expect(question([{ ...clarify, questionAskedAt: "2026-10-27T09:30:00Z" }]).status).toBe("open");
  });

  test("a request naming a Question the state no longer holds stays pending and gives no Question an item", () => {
    const asked = { kind: "choice", item: null, question: "Which repository is this request for?", options: ["acme/demo"], recommended: null, evidence: null, draft: null, askedAt: "2026-10-28T09:40:00Z" };
    const pending = { id: "1-request-a", kind: "request", type: "text", repo: null, text: "Clean up", attachments: [], at: "2026-10-28T09:20:00Z", doneAt: "2026-10-28T09:30:00Z", note: null, question: "run-1" };
    const inputs = (inbox: unknown[]) => stored({ run, items: {}, questions: { "run-2": asked } }, inbox);

    expect(inputs([pending]).requests.map(({ status }) => status)).toEqual(["pending"]);
    expect(inputs([pending]).questions.map(({ id, item: of, status }) => [id, of, status])).toEqual([["run-2", null, "open"]]);
    const accepted = inputs([{ ...pending, item: "acme-demo-req-1" }]);
    expect(accepted.requests.map(({ status }) => status)).toEqual(["accepted"]);
    expect(accepted.questions.map(({ id, item: of }) => [id, of])).toEqual([["run-2", null]]);
  });

  test("keys items and questions by their map keys", () => {
    const inputs = stored(stateDoc, []);

    expect(inputs.items.map(({ id, title }) => [id, title])).toEqual([["acme-demo-101", item.title]]);
    expect(inputs.questions.map(({ id, status }) => [id, status])).toEqual([["acme-demo-101-1", "open"], ["acme-demo-101-2", "open"], ["acme-demo-101-4", "open"]]);
  });

  test("leaves out a map entry that is not an object", () => {
    const inputs = stored({ ...stateDoc, items: { "acme-demo-101": item, "acme-demo-102": null } }, []);

    expect(inputs.items.map(({ id }) => id)).toEqual(["acme-demo-101"]);
  });

  test("gives each item its derived links and next line", () => {
    const [derived] = stored({ ...stateDoc, items: { "acme-demo-101": { ...item, next: "" } } }, []).items;

    expect(derived?.links).toEqual(itemLinks(item));
    expect(derived?.nextLine).toBe("a worker is on it");
    expect(derived?.next).toBe("");
  });

  test("says a Worker whose start is in flight is starting, and the engine's own line over it", () => {
    const starting = { state: "working", port: 3101, host: "local" } as const;
    const inFlight = { "acme-demo-101": { startInFlight: true } };
    const [derived] = stored({ ...stateDoc, items: { "acme-demo-101": { ...item, next: "", worker: starting } } }, [], inFlight).items;
    expect([derived?.nextLine, derived?.startInFlight]).toEqual(["starting a worker", true]);
    expect(nextText({ ...item, next: "", worker: starting })).toBe("a worker is on it");
    expect(nextText({ ...item, next: "dev server did not start: exit 1", worker: starting, startInFlight: true })).toBe("dev server did not start: exit 1");
  });

  test("turns the history map into lines oldest first, and leaves out a key that is no 13-digit time", () => {
    const history = {
      [Date.parse("2026-10-28T09:28:00Z")]: "PR #120 opened",
      [Date.parse("2026-10-28T08:12:00Z")]: "rated",
      soon: "not a time",
      [`${Date.parse("2026-10-28T08:30:00Z")}1`]: "a second line with a digit added as text",
    };

    const lines = stored({ ...stateDoc, items: { "acme-demo-101": { ...item, history } } }, []).items[0]?.history;

    expect(lines).toEqual([
      { at: "2026-10-28T08:12:00.000Z", line: "rated" },
      { at: "2026-10-28T09:28:00.000Z", line: "PR #120 opened" },
    ]);
  });

  test("gives an item without a history map no lines", () => {
    const [noHistory] = stored({ ...stateDoc, items: { "acme-demo-101": { ...item, history: undefined } } }, []).items;

    expect(noHistory?.history).toEqual([]);
  });

  test("closes a question from its answer or dismiss doc and relays at doneAt", () => {
    const attachments = [{ id: "a".repeat(32), name: "shot.png", contentType: "image/png", sizeBytes: 10 }];
    const inbox = [
      { id: "1-answer-a", ...inboxAnswerSample, attachments, doneAt: "2026-10-28T09:36:00Z", note: "item skipped" },
      { id: "2-dismiss-b", ...inboxDismissSample },
    ];

    const [answered, open, dismissed] = stored(stateDoc, inbox).questions;

    expect({
        status: answered?.status,
        answer: answered?.answer,
        answeredAt: answered?.answeredAt,
        attachments: answered?.attachments,
        relayedAt: answered?.relayedAt,
        relayNote: answered?.relayNote,
      }).toEqual({
        status: "answered" as const,
        answer: inboxAnswerSample.answer,
        answeredAt: inboxAnswerSample.at,
        attachments,
        relayedAt: "2026-10-28T09:36:00Z",
        relayNote: "item skipped",
      });
    expect(open?.status).toBe("open");
    expect({ status: dismissed?.status, dismissedAt: dismissed?.dismissedAt, relayedAt: dismissed?.relayedAt }).toEqual({ status: "dismissed" as const, dismissedAt: inboxDismissSample.at, relayedAt: null });
  });


  test("does not close a question with an answer written before it was asked (an earlier question with the same id)", () => {
    const asked = { ...stateDoc, questions: { "acme-demo-101-1": { ...questionChoice, askedAt: "2026-10-28T10:00:00Z" } } };
    const old = { id: "1-answer-a", kind: "answer", question: "acme-demo-101-1", questionAskedAt: "2026-10-28T09:00:00Z", answer: "old", at: "2026-10-28T09:05:00Z", doneAt: "2026-10-28T09:06:00Z", note: null };
    const fresh = { ...old, id: "2-answer-b", questionAskedAt: "2026-10-28T10:00:00Z", answer: "new", at: "2026-10-28T10:01:00Z", doneAt: null };

    expect(stored(asked, [old]).questions[0]?.status).toBe("open");
    expect(stored(asked, [fresh, old]).questions.map(({ status, answer }) => [status, answer])).toEqual([["answered", "new"]]);
  });

  test("rejects a request Jarvis turned down after asking which repository", () => {
    const doc = { id: "3-request-c", kind: "request", type: "text", repo: null, text: "x", at: "2026-10-28T09:00:00Z", attachments: [] };

    const statuses = stored(stateDoc, [
      { ...doc, doneAt: "2026-10-28T09:01:00Z", note: null, question: "repo--1" },
      { ...doc, id: "4-request-d", doneAt: "2026-10-28T09:01:00Z", note: "no clone of acme/other", question: "repo--1" },
    ]).requests.map(({ status }) => status);

    expect(statuses).toEqual(["pending", "rejected"]);
  });

  test("turns request docs into requests: pending, asked, accepted or rejected", () => {
    const doneAt = "2026-10-28T09:47:00Z";
    const inbox = [
      { id: "1-request-a", ...inboxRequestSample },
      { id: "2-request-b", ...inboxRequestSample, doneAt, question: "repo-demo-1" },
      { id: "3-request-c", ...inboxRequestSample, doneAt, question: "repo-demo-1", item: "acme-demo-req-1" },
      { id: "4-request-d", ...inboxRequestSample, doneAt, note: "No clone of acme/demo on this machine." },
    ];

    const requests = stored(stateDoc, inbox).requests;

    expect(requests[0]).toEqual({
      id: "1-request-a",
      kind: "issue",
      repo: "acme/demo",
      text: inboxRequestSample.text,
      attachments: [],
      createdAt: inboxRequestSample.at,
      note: null,
      acceptedAt: null,
      doneAt: null,
      status: "pending",
    });
    expect(requests.map(({ status, acceptedAt, note }) => [status, acceptedAt, note])).toEqual([
        ["pending", null, null],
        ["pending", null, null],
        ["accepted", doneAt, null],
        ["rejected", null, "No clone of acme/demo on this machine."],
      ]);
  });
});

describe("gateWordsOf", () => {
  test("keeps the words of the PR facts and the design check", () => {
    expect(gateWordsOf({ gates: ["conflict", "red", "stale", "na"] })).toEqual(["conflict", "red", "stale", "na"]);
    expect(gateWordsOf({ gates: ["ok", "run", "changes", "differs"] })).toEqual(["ok", "run", "changes", "differs"]);
    expect(gateWordsOf({ gates: ["ok", "na", "ok", "run"] })).toEqual(["ok", "na", "ok", "run"]);
  });

  test("reads the booleans of an item written before the words: true passes, false is the gate's failing word", () => {
    expect(gateWordsOf({ gates: [true, true, true, true] })).toEqual(["ok", "ok", "ok", "ok"]);
    expect(gateWordsOf({ gates: [false, false, false, false] })).toEqual(["conflict", "red", "wait", "differs"]);
    expect(gateWordsOf({ gates: [true, null, false, "pass"] })).toEqual(["ok", "na", "wait", "ok"]);
  });

  test("shows a missing PR, a short list or a word in the wrong place as not applicable", () => {
    expect(gateWordsOf(null)).toEqual(["na", "na", "na", "na"]);
    expect(gateWordsOf({ gates: ["ok"] })).toEqual(["ok", "na", "na", "na"]);
    expect(gateWordsOf({ gates: ["wait", "conflict", "red", "nonsense"] })).toEqual(["na", "na", "na", "na"]);
  });
});

describe("gate label and score", () => {
  test("names every gate in the ring's label, G1 as no conflict", () => {
    expect(gateLabel(["ok", "ok", "wait", "ok"])).toBe("no conflict, checks green, review waiting, design pass");
    expect(gateLabel(["conflict", "red", "stale", "na"])).toBe("merge conflict, checks red, review needs a fresh approval, no design");
    expect(gateLabel(["ok", "run", "ok", "ok"])).toBe("no conflict, checks running, review approved, design pass");
  });

  test("reads cleanly before the PR facts ran: every gate has a word for na", () => {
    expect(gateLabel(["na", "na", "na", "na"])).toBe("gates not read yet");
    expect(gateLabel(["na", "ok", "na", "na"])).toBe("conflict not read yet, checks green, review not read yet, no design");
    // Issue #141: the gates are read and Review does not apply (the Setup's Reviewers is None).
    expect(gateLabel(["ok", "ok", "na", "na"])).toBe("no conflict, checks green, review not asked, no design");
    for (const index of [0, 1, 2, 3]) {
      const words = (["ok", "ok", "ok", "ok"] as GateWord[]).with(index, "na");
      expect(gateLabel(words)).not.toMatch(/(^|, )(,|$)|undefined/);
    }
  });
});

describe("prMoveOf", () => {
  const prItem = (pr: Loose, overrides: Loose = {}) => itemWith({ worker: null, class: "in-review", pr: { number: 120, review: null, ...pr }, ...overrides });

  test("names the reviewer it waits on, in a cyan REVIEWER chip, with the rest of the gates as a sub line", () => {
    const move = prMoveOf(prItem({ gates: ["ok", "ok", "wait", "ok"], wait: { owner: "reviewer", who: "reviewer-a", text: "reviewer-a approves the head" } }));

    expect(move).toEqual({
      owner: "reviewer",
      who: "reviewer-a",
      text: "reviewer-a approves the head",
      subject: "reviewer-a",
      chip: "REVIEWER",
      on: "reviewer-a",
      tone: "progress",
    });
  });

  // Board 0.1: cyan means Jarvis acts, red means stuck. The PR view's JARVIS chip says what the Item's cell says: cyan
  // while Jarvis fixes a red gate, works or runs the checks; red only once its Worker is blocked or failed (BLOCKED).
  test("colours Jarvis's move as its cell: cyan while Jarvis acts, red once its Worker is stuck", () => {
    const fixes = { gates: ["conflict", "red", "stale", "na"], wait: { owner: "jarvis", who: null, text: "Jarvis fixes the conflict and e2e-chromium" } };
    const worker = (state: string) => ({ ...item.worker, state });
    const move = prMoveOf(prItem(fixes));

    expect([move.chip, move.on, move.subject, move.tone]).toEqual(["JARVIS", "Jarvis", "Jarvis", "progress"]);
    expect(prMoveOf(prItem(fixes, { worker: worker("working"), step: "fixRound" })).tone).toBe("progress");
    expect(prMoveOf(prItem({ gates: ["ok", "ok", "ok", "run"] })).tone).toBe("progress");
    expect(prMoveOf(prItem(fixes, { worker: worker("blocked"), step: "checks", next: `${linesJson.runsTheChecks} 0123456789ab` })).tone).toBe("progress");
    expect(prMoveOf(prItem(fixes, { worker: worker("blocked"), step: "publish", next: linesJson.answersTheThreads })).tone).toBe("progress");
    expect(prMoveOf(prItem(fixes, { worker: worker("blocked") })).tone).toBe("danger");
    expect(prMoveOf(prItem(fixes, { worker: worker("failed") })).tone).toBe("danger");
  });

  test("puts running checks on CI", () => {
    const move = prMoveOf(prItem({ gates: ["ok", "run", "ok", "ok"], wait: { owner: "ci", who: null, text: "Checks are running" } }));

    expect([move.chip, move.on, move.subject, move.tone]).toEqual(["CI", "CI", "Checks", "progress"]);
  });

  test("gives the user's move a gold YOU chip, the merge decision too (2-R27)", () => {
    const you = prMoveOf(prItem({ gates: ["ok", "ok", "wait", "na"], wait: { owner: "you", who: null, text: "You name a reviewer" } }));
    const merge = prMoveOf(prItem({ gates: ["ok", "ok", "ok", "ok"], wait: { owner: "you", who: null, text: "You decide the merge" } }));

    expect([you.chip, you.on, you.subject, you.tone]).toEqual(["YOU", "you", "You", "attention"]);
    expect([merge.chip, merge.subject, merge.tone]).toEqual(["YOU", "You", "attention"]);
  });

  test("gives the user's own replied thread a gold YOU chip, the review waiting or stale (P1)", () => {
    const wait = { owner: "you", who: null, text: "You resolve the replied thread" } as const;

    for (const review of ["wait", "stale"] as const) {
      const move = prMoveOf(prItem({ gates: ["ok", "ok", review, "ok"], wait }));

      expect([move.chip, move.text, move.tone]).toEqual(["YOU", "You resolve the replied thread", "attention"]);
    }
  });

  test("lets the design check decide once G1 to G3 pass", () => {
    const wait = { owner: "you", who: null, text: "You decide the merge" };

    expect(prMoveOf(prItem({ gates: ["ok", "ok", "ok", "differs"], wait })).text).toBe("Jarvis fixes the design");
    expect(prMoveOf(prItem({ gates: ["ok", "ok", "ok", "run"], wait })).text).toBe("Jarvis checks the design");
  });

  test("derives whose move from the words of an item without pr.wait, booleans included", () => {
    const derived = (gates: unknown[]) => prMoveOf(prItem({ gates })).text;

    expect(derived([true, true, false, true])).toBe("A reviewer approves the head");
    expect(derived([false, false, true, null])).toBe("Jarvis fixes the conflict and the failing checks");
    expect(derived(["ok", "run", "ok", "ok"])).toBe("Checks are running");
    expect(derived(["ok", "na", "ok", "ok"])).toBe("Checks have not started");
    expect(derived([true, true, true, "pass"])).toBe("You decide the merge");
    expect(prMoveOf(prItem({ gates: ["ok", "ok", "ok", "na"] })).owner).toBe("you");
    expect(prMoveOf(prItem({ gates: ["ok", "ok", "wait", "ok"], wait: { owner: "someone", text: "x" } })).text).toBe("A reviewer approves the head");
  });

  test("claims nothing for a PR whose gates Jarvis has not read yet, as the board read writes it", () => {
    const move = prMoveOf(prItem({ gates: [null, null, null, null] }));

    expect([move.owner, move.chip, move.text, move.on]).toEqual([null, "", "Gates not read yet", "Jarvis"]);
  });

  test("says merged, with no owner, once the item is done", () => {
    const move = prMoveOf(prItem({ gates: [true, true, true, true] }, { class: "done" }));

    expect([move.owner, move.text, move.on, move.tone]).toEqual([null, "Merged", "merged", "merged"]);
  });

  test("a QA round on a PR is your move, whatever the stored wait says", () => {
    const stored = { owner: "jarvis", who: null, text: "Jarvis fixes the requested changes" };
    const move = prMoveOf(prItem({ gates: ["ok", "ok", "changes", "na"], wait: stored }, { next: "waits for your QA", worker: { state: "blocked" } }));

    expect([move.owner, move.text, move.subject, move.chip, move.on, move.tone]).toEqual(["you", "You test the fix: QA pending", "You", "YOU", "you", "attention"]);
  });

  test("a working Worker on a PR is Jarvis's move, and so is a QA plan it waits for", () => {
    const stored = { owner: "jarvis", who: null, text: "Jarvis fixes the failing checks" };
    const working = prMoveOf(prItem({ gates: ["ok", "red", "ok", "na"], wait: stored }, { worker: { state: "working" } }));
    const plan = prMoveOf(prItem({ gates: [null, null, null, null] }, { next: "waits for the QA plan", worker: { state: "blocked" } }));

    expect([working.owner, working.text, working.subject, working.chip]).toEqual(["jarvis", "Jarvis works on the PR", "Jarvis", "JARVIS"]);
    // Issue #30: the move names what Jarvis does, as the cell's WORKING · QA PLAN does.
    expect([plan.owner, plan.text, plan.chip]).toEqual(["jarvis", "Jarvis writes the QA plan", "JARVIS"]);
  });

  test.each(["left out at the gate", "waits for the gate's Yes"])("a PR a gate holds says so, over its gates: %s", (next) => {
    const move = prMoveOf(prItem({ gates: ["ok", "ok", "ok", "na"] }, { next }));

    expect([move.owner, move.text, move.chip]).toEqual(["you", next, "YOU"]);
  });

  test.each(["in-review", "cherry-pick"])("any line the engine wrote on a %s Item is your move, over the stored wait", (itemClass) => {
    const stored = { owner: "reviewer", who: "reviewer-a", text: "reviewer-a approves the head" };
    const held = prItem({ gates: ["ok", "ok", "wait", "na"], wait: stored }, { class: itemClass, worker: { state: "done" }, next: "fix waits for a free slot" });
    const move = prMoveOf(held);

    expect([move.owner, move.text, move.chip, move.tone]).toEqual(["you", "fix waits for a free slot", "YOU", "attention"]);
  });

  test("a line on a PR whose Worker works is Jarvis's move: the user has nothing to do", () => {
    const move = prMoveOf(prItem({ gates: ["ok", "ok", "wait", "na"] }, { next: "waits for gh-17's turn to end", worker: { state: "working" } }));

    expect([move.owner, move.text, move.chip]).toEqual(["jarvis", "waits for gh-17's turn to end", "JARVIS"]);
  });

  test("the store's next line for the page is not read as the engine's line", () => {
    const stored = { owner: "reviewer", who: "reviewer-a", text: "reviewer-a approves the head" };
    const inReview = (next: string) => ({ ...item, class: "in-review", worker: null, next, pr: { number: 120, review: null, gates: ["ok", "ok", "wait", "na"], wait: stored } });
    const [waits] = fromStore({ run, items: { "acme-demo-101": inReview("") }, questions: {} } as unknown as HudState, []).items;
    const [held] = fromStore({ run, items: { "acme-demo-101": inReview("fix waits for a free slot") }, questions: {} } as unknown as HudState, []).items;

    // Its next line is the stored wait's text, and that wait keeps its owner.
    expect(waits?.nextLine).toBe("reviewer-a approves the head");
    expect([prMoveOf(waits!).owner, hexFor(waits!).move?.owner]).toEqual(["reviewer", "reviewer"]);
    expect([prMoveOf(held!).owner, prMoveOf(held!).text]).toEqual(["you", "fix waits for a free slot"]);
  });

  test("a blocked PR with no line of its own still says it is your move", () => {
    const move = prMoveOf(prItem({ gates: ["ok", "ok", "wait", "na"] }, { class: "blocked", worker: { state: "failed" }, next: "" }));

    expect([move.owner, move.text]).toEqual(["you", "the worker failed"]);
  });

  test("a draft PR is your move, before its gates are read too", () => {
    const move = prMoveOf(prItem({ gates: [null, null, null, null] }, { next: "PR is a draft" }));

    expect([move.owner, move.text, move.subject, move.chip, move.tone]).toEqual(["you", "The PR is a draft", "", "YOU", "attention"]);
  });

  test("a PR closed without a merge keeps the blocked cell", () => {
    const blocked = itemWith({ class: "blocked", worker: { state: "done" }, next: "PR closed without a merge", pr: { number: 120, review: null, gates: ["ok", "ok", "wait", "na"] } });

    expect(hexFor(blocked).label).toBe("BLOCKED");
    expect(isBlockedCell(hexFor(blocked))).toBe(true);
  });

  test("a PR closed without a merge shows its reason as your move", () => {
    const stored = { owner: "reviewer", who: "reviewer-a", text: "reviewer-a approves the head" };
    const blocked = prItem({ gates: ["ok", "ok", "wait", "na"], wait: stored }, { class: "blocked", worker: { state: "done" }, next: "PR closed without a merge" });
    const move = prMoveOf(blocked);

    expect([move.owner, move.text, move.chip, move.on, move.tone]).toEqual(["you", "PR closed without a merge", "YOU", "you", "attention"]);
    expect(gateWordsOf(blocked.pr)).toEqual(["ok", "ok", "wait", "na"]);
  });
});

describe("nextText", () => {
  test("keeps the item's own next", () => {
    expect(nextText(itemWith({ next: "waits for your answer" }))).toBe("waits for your answer");
  });

  test("derives the line from the worker first, then whose move the PR waits on, then the review, then the class", () => {
    const derived = (overrides: Loose) => nextText(itemWith({ next: "", ...overrides }));
    const { wait, ...withoutWait } = item.pr as Pr;

    expect(derived({ worker: { state: "failed", port: null } })).toBe("the worker failed");
    expect(derived({ worker: null })).toBe(wait?.text);
    expect(derived({ worker: null, pr: { ...withoutWait, review: "CHANGES_REQUESTED" } })).toBe("changes requested");
    expect(derived({ worker: null, pr: { ...withoutWait, review: "APPROVED" } })).toBe("approved; waits for the merge gates");
    expect(derived({ worker: null, pr: withoutWait })).toBe("waits for a review");
    expect(derived({ worker: null, class: "todo", pr: null })).toBe("waits for a free worker");
    expect(derived({ worker: null, class: "unheard-of" })).toBe("");
  });

  // The Review desk (board R.5): an Item whose Review card is open waits on the user's review, not on a reviewer.
  test("an open Review card's line is your review", () => {
    expect(nextText(itemWith({ next: "", worker: null }), "review")).toBe("waits for your review");
  });
});

describe("countsOf", () => {
  test("counts by worker first, then by class; a skipped item counts nowhere", () => {
    const items = [
      itemWith({ worker: { state: "working", port: 1 } }),
      itemWith({ worker: { state: "failed", port: null }, class: "todo" }),
      itemWith({ worker: null, class: "in-review" }),
      itemWith({ worker: null, class: "resume" }),
      itemWith({ worker: null, class: "done" }),
      itemWith({ worker: null, class: "blocked" }),
      itemWith({ worker: null, class: "skipped" }),
    ];

    expect(countsOf(items)).toEqual({ todo: 1, working: 1, inReview: 1, merged: 1, blocked: 2 });
  });

  // User-flow P1 Task 13: the engine keeps the Worker blocked while Jarvis runs the checks; the ring counts it working.
  test("an Item whose checks run counts as working, not blocked", () => {
    const atChecks = itemWith({ worker: { state: "blocked", port: 3101 }, class: "todo", step: "checks", next: "runs the checks at a1b2c3d4e5f6" });
    expect(countsOf([atChecks])).toEqual({ todo: 0, working: 1, inReview: 0, merged: 0, blocked: 0 });
  });

  // Ruling R47: the same while Jarvis publishes (its Worker blocked, step publish).
  test("an Item that Jarvis publishes counts as working, not blocked", () => {
    const publishing = itemWith({ worker: { state: "blocked", port: 3101 }, class: "todo", step: "publish", next: linesJson.pushesTheBranch });
    expect(countsOf([publishing])).toEqual({ todo: 0, working: 1, inReview: 0, merged: 0, blocked: 0 });
  });
});

describe("itemLinks", () => {
  const issue = { label: "Issue #101", url: "https://github.com/acme/demo/issues/101" };
  const pr = { label: "PR #120", url: "https://github.com/acme/demo/pull/120" };

  test("derives the GitHub issue and PR links from repo, n and the PR number", () => {
    expect(itemLinks(item)).toEqual([issue, pr]);
  });

  test("puts the item's own links after the derived ones", () => {
    const parent = { label: "Parent #100", url: "https://github.com/acme/demo/issues/100" };
    const figma = { label: "Figma", url: "https://figma.com/file/x" };

    expect(itemLinks(itemWith({ links: [parent, figma] }))).toEqual([issue, pr, parent, figma]);
  });

  test("shows a url once, under its derived label", () => {
    const stored = [{ ...issue, label: "Issue" }, { label: "Spec", url: "https://example.com/spec" }, { ...pr, label: "The PR" }];

    expect(itemLinks(itemWith({ links: stored }))).toEqual([issue, pr, { label: "Spec", url: "https://example.com/spec" }]);
  });

  test("takes the issue link from url for a tracker that is not GitHub", () => {
    const jira = itemWith({ repo: "PROJ", n: 7, url: "https://jira.example.com/browse/PROJ-7", pr: null });

    expect(itemLinks(jira)).toEqual([{ label: "Issue #7", url: "https://jira.example.com/browse/PROJ-7" }]);
  });

  test("gives a request-born item no issue link, only its PR", () => {
    const requested = itemWith({ n: "req-1", pr: { ...item.pr, number: 130 } });

    expect(itemLinks(requested)).toEqual([{ label: "PR #130", url: "https://github.com/acme/demo/pull/130" }]);
  });
});

describe("questionsFor", () => {
  const q = (id: string, item: string | null, status: QuestionStatus = "open") => ({ id, item, status, kind: "choice" as const, askedAt: "2026-11-02T10:00:00.000Z" });

  test("keeps the selected item's questions and those of no item on the board; counts the hidden open ones per item", () => {
    const questions = [q("a-1", "a"), q("b-1", "b"), q("b-2", "b"), q("b-3", "b", "answered"), q("run-1", null), q("gone-1", "gone")];

    const { shown, elsewhere } = questionsFor(questions, { itemIds: new Set(["a", "b"]), selectedItemId: "a", batches: {} });

    expect(shown.map(({ id }) => id)).toEqual(["a-1", "run-1", "gone-1"]);
    expect(elsewhere).toEqual([{ itemId: "b", count: 2 }]);
  });

  test("leaves out the answered questions of no item while an item is selected", () => {
    const questions = [q("a-1", "a", "answered"), q("run-1", null, "answered"), q("run-2", null), q("gone-1", "gone", "dismissed")];

    const { shown } = questionsFor(questions, { itemIds: new Set(["a"]), selectedItemId: "a", batches: {} });

    expect(shown.map(({ id }) => id)).toEqual(["a-1", "run-2"]);
  });

  test("keeps the answered questions of no item while a request is selected", () => {
    const { shown } = questionsFor([q("run-1", null, "answered")], { itemIds: new Set(["a"]), selectedItemId: null, batches: {} });

    expect(shown.map(({ id }) => id)).toEqual(["run-1"]);
  });

  test("shows only the questions of no item while a request is selected", () => {
    const { shown } = questionsFor([q("a-1", "a"), q("run-1", null)], { itemIds: new Set(["a"]), selectedItemId: null, batches: {} });

    expect(shown.map(({ id }) => id)).toEqual(["run-1"]);
  });

  describe("the answered start card (Ruling B-T14e)", () => {
    const began = Date.parse("2026-11-02T10:00:00.000Z");
    const asked = (id: string, kind: "confirm" | "choice" | "start", askedAt: string) => ({ ...q(id, null, "answered"), kind, askedAt });
    const gate = asked("run-3", "confirm", "2026-11-02T10:05:00.000Z");

    test("shows with an Item selected, so its relay note can be read", () => {
      const { shown } = questionsFor([gate], { itemIds: new Set(["a"]), selectedItemId: "a", batches: { run: { beganAt: began } } });

      expect(shown.map(({ id }) => id)).toEqual(["run-3"]);
    });

    test("an answered Which repository? choice of no Item still does not show with an Item selected", () => {
      const which = asked("run-2", "choice", "2026-11-02T10:04:00.000Z");

      const { shown } = questionsFor([which, gate], { itemIds: new Set(["a"]), selectedItemId: "a", batches: { run: { beganAt: began } } });

      expect(shown.map(({ id }) => id)).toEqual(["run-3"]);
    });

    test("its batch begun again hides the card of before; a batch that is gone shows none", () => {
      const later = { run: { beganAt: Date.parse("2026-11-02T11:00:00.000Z") } };
      expect(questionsFor([gate], { itemIds: new Set(["a"]), selectedItemId: "a", batches: later }).shown).toEqual([]);
      expect(questionsFor([gate], { itemIds: new Set(["a"]), selectedItemId: "a", batches: {} }).shown).toEqual([]);
    });

    test("each card is dated by its own batch: an older batch's answered card stays beside a newer batch", () => {
      const older = { ...asked("b2-1", "start", "2026-11-02T10:05:00.000Z"), batch: "b2" };
      const newer = { ...asked("b3-1", "start", "2026-11-02T12:05:00.000Z"), batch: "b3" };
      const rate = asked("b3-rate-1", "confirm", "2026-11-02T12:01:00.000Z");
      const batches = { b2: { beganAt: began }, b3: { beganAt: Date.parse("2026-11-02T12:00:00.000Z") } };

      const { shown } = questionsFor([older, newer, rate], { itemIds: new Set(["a"]), selectedItemId: "a", batches });

      expect(shown.map(({ id }) => id)).toEqual(["b2-1", "b3-1", "b3-rate-1"]);
    });
  });
});

describe("usageReadout", () => {
  const NOW = Date.parse("2026-10-29T10:30:00Z");
  const agent = {
    model: "Opus 5.5",
    modelId: "claude-opus-5-5",
    effort: "high",
    fiveHour: { usedPercentage: 64, resetsAt: "2026-10-29T12:20:00.000Z" },
    sevenDay: { usedPercentage: 38, resetsAt: "2026-11-02T09:00:00.000Z" },
    at: "2026-10-29T10:28:00.000Z",
  };

  test("reads each window with its reset", () => {
    const readout = usageReadout(agent, NOW);

    expect(readout?.windows.map(({ key, used, isHot }) => [key, used, isHot])).toEqual([["5h", 64, false], ["7d", 38, false]]);
    expect(readout?.windows[0]?.resets).toBe(clockTime("2026-10-29T12:20:00.000Z"));
    expect(readout?.windows[1]?.resets).toMatch(new RegExp(`^[A-Z][a-z]{2} ${clockTime("2026-11-02T09:00:00.000Z")}$`));
  });

  test("a window past its reset reads empty, and one at 80% or more runs hot", () => {
    const readout = usageReadout({ ...agent, fiveHour: { usedPercentage: 97, resetsAt: "2026-10-29T10:00:00.000Z" }, sevenDay: { ...agent.sevenDay, usedPercentage: 80 } }, NOW);

    expect(readout?.windows[0]).toEqual({ key: "5h", used: 0, resets: "reset", isHot: false });
    expect(readout?.windows[1]?.isHot).toBe(true);
  });

  test("leaves out what the call did not report, and is null without a reading or a window", () => {
    const readout = usageReadout({ ...agent, effort: null, sevenDay: null }, NOW);

    expect(readout?.windows.map(({ key }) => key)).toEqual(["5h"]);
    expect(usageReadout(undefined, NOW)).toBe(null);
    expect(usageReadout({ model: "Opus 5.5", effort: "high", fiveHour: null, sevenDay: null }, NOW)).toBe(null);
  });

  test("the view model carries the workspace's usage", () => {
    const viewModel = toViewModel({ hosts: [], parked: new Set(), workspace: { ...workspace, usage: agent }, items: [], questions: [], commands: [], engine: READY, now: NOW });

    expect(viewModel.usage?.windows.map(({ key, used }) => `${key} ${used}%`)).toEqual(["5h 64%", "7d 38%"]);
    expect(viewModel.usageLimit).toBeNull();
  });

  // Issue #132: derived on the snapshot, no stored paused state.
  test("the view model says the usage limit holds work until the window's reset", () => {
    const spent = { ...agent, fiveHour: { usedPercentage: 100, resetsAt: "2026-10-29T12:20:00.000Z" } };
    const viewModel = toViewModel({ hosts: [], parked: new Set(), workspace: { ...workspace, usage: spent }, items: [], questions: [], commands: [], engine: READY, now: NOW });

    expect(viewModel.usageLimit).toMatchObject({ window: "5h", until: "2026-10-29T12:20:00.000Z" });
    expect(viewModel.usageLimit?.word).toMatch(/^PAUSED · USAGE LIMIT until \d\d:\d\d$/);
    // Not the user's pause: the Pause button and the reactor's state stay as they were.
    expect(viewModel.reactorState).not.toBe("paused");
  });
});

describe("questionAnnouncement", () => {
  test("names one question", () => {
    expect(questionAnnouncement(1)).toBe("Sir, one question awaits your decision.");
  });

  test("says that no decision waits", () => {
    expect(questionAnnouncement(0)).toBe("Sir, no decisions await.");
  });

  test("counts more questions", () => {
    expect(questionAnnouncement(3)).toBe("Sir, 3 questions await your decision.");
  });
});

describe("actionabilityRank", () => {
  const idle = { worker: null, pr: null };
  const reviewPr = (overrides: Loose) => ({ ...item.pr, gates: [true, true, true, true], review: "REVIEW_REQUIRED", ...overrides });
  const rankOf = (overrides: Loose, openQuestions: StoredQuestion[] = []) =>
    actionabilityRank(hexFor(itemWith(overrides)), { openQuestions });

  test("ranks an open question for the user first", () => {
    expect(rankOf({ class: "done" }, [choiceDoc])).toBe(1);
    expect(rankOf({}, [choiceDoc, { id: "acme-demo-101-plan-1", ...questionPlan, status: "open" } as StoredQuestion])).toBe(1);
  });

  // Ruling 2-R23: a gate's Question names no one Item, so a START? cell ranks by its state, with the other asks.
  test("ranks a START? cell first, with the open questions, not with the TODO work", () => {
    const start = hexFor(itemWith({ ...idle, class: "todo" }), { asks: ["start"], hostDown: false, held: null, paused: false, startInFlight: false, ratingInFlight: false, sessionIdle: false, relaying: false });
    expect(start.label).toBe("START?");
    expect(actionabilityRank(start, { openQuestions: [] })).toBe(1);
  });

  test("ranks a worker on a permission prompt first, with the questions: the HUD answers it", () => {
    expect(rankOf({}, [{ id: "acme-demo-101-5", ...questionPermission, item: "acme-demo-101", status: "open" } as StoredQuestion])).toBe(1);
  });

  test("ignores a question that is no longer open", () => {
    expect(rankOf({ ...idle, class: "done" }, [{ ...choiceDoc, status: "answered" as const }])).toBe(9);
  });

  test("ranks a blocked or failed worker and changes requested without a worker third", () => {
    expect(rankOf({ worker: { name: "gh-101", state: "blocked", port: 3101 } })).toBe(3);
    expect(rankOf({ worker: { name: "gh-101", state: "failed", port: 3101 } })).toBe(3);
    expect(rankOf({ ...idle, class: "in-review", pr: reviewPr({ review: "CHANGES_REQUESTED" }) })).toBe(3);
  });

  // User-flow P1 Task 13: a WORKING · CHECKS cell's Worker is blocked (its turn ended), yet Jarvis acts: it ranks as work.
  test("ranks an Item whose checks run with the working ones, not with the blocked", () => {
    expect(rankOf({ worker: { name: "gh-101", state: "blocked", port: 3101 }, step: "checks", next: "runs the checks at a1b2c3d4e5f6" })).toBe(4);
  });

  // Ruling R47: an Item that Jarvis publishes or answers ranks as work too.
  test("ranks an Item that Jarvis publishes with the working ones", () => {
    expect(rankOf({ worker: { name: "gh-101", state: "blocked", port: 3101 }, step: "publish", next: linesJson.pushesTheBranch })).toBe(4);
  });

  test("ranks a review with no change requested as Jarvis's, whatever the clock says", () => {
    const review = { ...idle, class: "in-review", pr: reviewPr({}) };

    expect(rankOf(review)).toBe(5);
    expect(rankOf({ ...review, worker: item.worker })).toBe(4);
  });

  test("leaves a failed gate to Jarvis", () => {
    expect(rankOf({ ...idle, class: "in-review", pr: reviewPr({ gates: [true, true, true, false] }) })).toBe(5);
  });

  test("ranks changes requested lower while a worker answers them", () => {
    expect(rankOf({ class: "in-review", pr: reviewPr({ review: "CHANGES_REQUESTED" }) })).toBe(4);
  });

  test("ranks a working worker fourth", () => {
    expect(rankOf({ class: "todo", pr: null })).toBe(4);
  });

  test("ranks a review that waits on others fifth", () => {
    expect(rankOf({ ...idle, class: "in-review", pr: reviewPr({ gates: [true, true, false, true] }) })).toBe(5);
    expect(rankOf({ ...idle, class: "in-review", pr: reviewPr({ checks: "pending", gates: [true, null, true, true] }) })).toBe(5);
  });

  test("ranks the work that waits on Jarvis sixth", () => {
    for (const itemClass of ["todo", "chained", "resume", "umbrella"]) {
      expect(rankOf({ ...idle, class: itemClass }), itemClass).toBe(6);
    }
  });

  test("ranks blocked, then skipped, then done last", () => {
    expect(rankOf({ ...idle, class: "blocked" })).toBe(7);
    expect(rankOf({ ...idle, class: "skipped" })).toBe(8);
    expect(rankOf({ ...idle, class: "done" })).toBe(9);
  });

  test("ranks an unknown class with blocked", () => {
    expect(rankOf({ ...idle, class: "parked" })).toBe(7);
  });

  // Issue #133: the merge or the skip stops a live Worker, which the engine marks failed (issue #114). The cell says
  // MERGED or SKIPPED, so it ranks at the end, never with the BLOCKED cells in the middle of the hive or an epic.
  test("ranks a merged or skipped Item last, whatever its stopped Worker", () => {
    for (const state of ["blocked", "failed"]) {
      expect(rankOf({ class: "done", worker: { name: "gh-101", state, port: 3101 } }), state).toBe(9);
      expect(rankOf({ class: "skipped", worker: { name: "gh-101", state, port: 3101 } }), state).toBe(8);
    }
    expect(rankOf({ ...idle, class: "done", pr: reviewPr({ review: "CHANGES_REQUESTED" }) })).toBe(9);
  });

  // Issue #133 (issue #30's HELD): a blocked Worker the engine holds waits without the user, so it ranks after the work
  // that runs, by its class, not with the BLOCKED cells.
  test("ranks a held Item after the working ones, by its class", () => {
    const held = hexFor(itemWith({ class: "todo", worker: { name: "gh-101", state: "blocked", port: 3101 } }), {
      asks: [],
      hostDown: false,
      held: "NO FREE MACHINE",
      paused: false,
      startInFlight: false,
      ratingInFlight: false,
      sessionIdle: false,
      relaying: false,
    });
    expect(held.label).toBe("HELD");
    expect(actionabilityRank(held, { openQuestions: [] })).toBe(6);
  });
});

describe("toViewModel order", () => {
  test("orders the hexes by actionability, then by issue number", () => {
    const viewModel = toViewModel({ hosts: [], parked: new Set(),
      engine: READY,
      workspace,
      items: [
        itemWith({ n: 105, class: "done", worker: null }),
        itemWith({ n: 104, class: "todo", worker: null, pr: null }),
        itemWith({ n: 103, class: "todo", worker: null, pr: null }),
        itemWith({ n: 102 }),
        itemWith({ n: 101, class: "done", worker: null }),
      ],
      questions: [{ ...choiceDoc, item: "acme-demo-101" }],
      commands: [],
      now: NEXT_WAKE_MS,
    });

    expect(viewModel.hexes.map((hex) => hex.id)).toEqual(["acme-demo-101", "acme-demo-102", "acme-demo-103", "acme-demo-104", "acme-demo-105"]);
  });
});

describe("offline", () => {
  test("the HUD is offline while the engine is stopped or out of date", () => {
    for (const state of ["stopped", "out-of-date"] as const) {
      expect(isOffline(engineIn(state)), state).toBe(true);
    }
  });

  test("the HUD is not offline while the engine starts, restarts or is ready", () => {
    for (const state of ["starting", "restarting", "ready"] as const) {
      expect(isOffline(engineIn(state)), state).toBe(false);
    }
  });

  test("the HUD writes to Jarvis unless the engine is stopped or out of date", () => {
    for (const state of ["stopped", "out-of-date"] as const) {
      expect(isWritable(engineIn(state)), state).toBe(false);
    }
    for (const state of ["starting", "restarting", "ready"] as const) {
      expect(isWritable(engineIn(state)), state).toBe(true);
    }
  });
});

describe("robust fields", () => {
  test("leaves the port out of line 2 when the worker has none", () => {
    expect(hexFor(itemWith({ worker: { name: "gh-101", state: "working", port: null } })).line2).toBe("101");
  });
});

describe("questionLists", () => {
  const asked = (id: string, askedAt: string, extra: Partial<QuestionReply> = {}): StoredQuestion => ({
    ...choiceDoc,
    id,
    askedAt,
    ...extra,
  });

  test("puts the open questions first, newest first", () => {
    const { open } = questionLists([
      asked("a-1", "2026-10-28T09:00:00Z"),
      asked("a-2", "2026-10-28T09:10:00Z"),
    ]);

    expect(open.map((doc) => doc.id)).toEqual(["a-2", "a-1"]);
  });

  test("a waiting question counts as open: a card, a cell that asks, and one the selection leaves elsewhere", () => {
    const waiting = asked("acme-demo-101-1", "2026-10-28T09:00:00Z", { status: "waiting" as const });
    const items = stored({ items: { "acme-demo-101": item } }).items;

    expect(questionLists([waiting])).toEqual({ open: [waiting], closed: [] });
    expect(toViewModel({ hosts: [], parked: new Set(), workspace, items, questions: [waiting], commands: [], engine: READY, now: LAST_WAKE_MS }).questionCards.map(({ id }) => id)).toEqual([
      "acme-demo-101-1",
    ]);
    expect(questionsFor([waiting], { itemIds: new Set(["acme-demo-101", "acme-demo-102"]), selectedItemId: "acme-demo-102", batches: {} }).elsewhere).toEqual([
      { itemId: "acme-demo-101", count: 1 },
    ]);
  });

  test("collapses answered and dismissed questions, newest first", () => {
    const { open, closed } = questionLists([
      asked("a-1", "2026-10-28T09:00:00Z", { status: "answered" as const, answeredAt: "2026-10-28T09:20:00Z" }),
      asked("a-2", "2026-10-28T09:10:00Z", { status: "dismissed" as const, answeredAt: null }),
      asked("a-3", "2026-10-28T09:05:00Z", { status: "answered" as const, answeredAt: "2026-10-28T09:30:00Z" }),
      asked("a-4", "2026-10-28T09:15:00Z"),
    ]);

    expect(open.map((doc) => doc.id)).toEqual(["a-4"]);
    expect(closed.map((doc) => doc.id)).toEqual(["a-3", "a-1", "a-2"]);
  });
});

describe("QA cards", () => {
  const card = qaCardOf({ ...questionQa, id: "acme-demo-101-1" });
  const marks = (entries: [string, QaMarkVerdict, string?][]) =>
    new Map<string, QaMark>(entries.map(([id, verdict, note = ""]) => [id, { verdict, note }] as const));

  test("reads the plan's tests and environment, and takes no free answer", () => {
    expect(card.kind).toBe("qa");
    expect(card.tests.map(({ id }) => id)).toEqual(["QA1", "QA2", "QA3", "QA4", "QA5"]);
    expect(card.env).toEqual({ url: "http://localhost:3101/runs", sha: "4f2c1ab", login: "admin, admin@acme.test" });
    expect(card.allowsText).toBe(false);
  });

  test("falls back to a free answer when the plan has no usable test", () => {
    const fallback = questionCard({ ...questionQa, id: "x", tests: [{ id: "QA1" }] } as unknown as QuestionDoc);

    expect((fallback as { tests?: unknown }).tests).toBe(undefined);
    expect(fallback.allowsText).toBe(true);
  });

  test("opens the first unmarked test, or the one the user opened", () => {
    expect(qaProgress(card.tests, marks([["QA1", "pass"]])).openId).toBe("QA2");
    expect(qaProgress(card.tests, marks([["QA1", "pass"]]), "QA1").openId).toBe("QA1");
  });

  test("a folded test opens the first unmarked one next, a FAIL with or without a note too, else none", () => {
    expect(qaNextOpen(card.tests, marks([["QA1", "pass"], ["QA2", "fail", "wrong rows"]]))).toBe("QA3");
    expect(qaNextOpen(card.tests, marks([["QA1", "fail"]]))).toBe("QA2");
    // A test the user went back to folds onto the first test still unmarked, not the one after it.
    expect(qaNextOpen(card.tests, marks([["QA1", "pass"], ["QA3", "fail"]]))).toBe("QA2");
    expect(qaNextOpen(card.tests, marks(card.tests.map(({ id }) => [id, "fail"])))).toBe(null);
  });

  test("may send once every test is marked, or as soon as one fails", () => {
    expect(qaProgress(card.tests, marks([["QA1", "pass"]])).canSend).toBe(false);
    expect(qaProgress(card.tests, marks([["QA3", "fail"]])).canSend).toBe(true);
    const all = marks(card.tests.map(({ id }) => [id, "pass"]));
    expect(qaProgress(card.tests, all).canSend).toBe(true);
  });

  test("counts a PASS kept from an earlier round as marked", () => {
    const tests = card.tests.map((test, index) => (index === 0 ? { ...test, result: "pass" as const } : test));

    expect(qaProgress(tests, marks([])).passed).toBe(1);
    expect(qaAnswer(tests, marks([["QA2", "fail", "  wrong rows "]]))).toBe("QA1 PASS\nQA2 FAIL: wrong rows");
  });

  test("keeps a line break inside a FAIL note", () => {
    // The engine reads this exact string: `HUD_FAIL_OVER_TWO_LINES` in engine/src/domain/relay.rs.
    const note = '  the "Export" button\nsays qa: none ';

    expect(qaAnswer(card.tests.slice(0, 2), marks([["QA1", "pass"], ["QA2", "fail", note]]))).toBe(
      'QA1 PASS\nQA2 FAIL: the "Export" button\nsays qa: none',
    );
  });

  test("writes a PASS's note and a Not testable's reason (issue #82)", () => {
    expect(qaAnswer(card.tests.slice(0, 3), marks([["QA1", "pass", " only on a phone "], ["QA2", "untestable", "unit tests only"], ["QA3", "pass", "  "]]))).toBe(
      "QA1 PASS: only on a phone\nQA2 NOT TESTABLE: unit tests only\nQA3 PASS",
    );
  });

  test("a Not testable test counts as marked but not as tested, and needs its reason to send (issue #82)", () => {
    const all = marks(card.tests.map(({ id }) => [id, id === "QA2" ? "untestable" : "pass", id === "QA2" ? "needs two accounts" : ""]));
    const progress = qaProgress(card.tests, all);

    expect({ passed: progress.passed, untestable: progress.untestable, tested: progress.tested, canSend: progress.canSend }).toEqual({
      passed: 4,
      untestable: 1,
      tested: 4,
      canSend: true,
    });
    expect(qaProgress(card.tests, new Map(all).set("QA2", { verdict: "untestable", note: "  " })).canSend).toBe(false);
  });

  test("reads a PASS note and a Not testable reason back, over several lines (issue #82)", () => {
    const written = marks([["QA1", "pass", "only on Chrome\nnot on Safari"], ["QA2", "untestable", "unit tests only"], ["QA3", "pass"]]);

    expect(qaMarksOf(card.tests, qaAnswer(card.tests, written))).toEqual(written);
  });

  test("writes a FAIL without a note as such", () => {
    expect(qaAnswer(card.tests, marks([["QA4", "fail"]]))).toBe("QA4 FAIL: no note");
  });

  test("shows its answer on one row line", () => {
    const row = questionRow({ ...questionQa, id: "q", status: "answered" as const, answer: "QA1 PASS\nQA2 FAIL: x", answeredAt: "2026-10-29T10:30:00Z" }, null);

    expect(row.answer).toBe("QA1 PASS · QA2 FAIL: x");
  });

  test("reads the marks back from the answer qaAnswer wrote", () => {
    const written = marks([["QA1", "pass"], ["QA2", "fail", "the \"Export\" button\nsays qa: none"], ["QA4", "fail"]]);

    expect(qaMarksOf(card.tests, qaAnswer(card.tests, written))).toEqual(
      marks([["QA1", "pass"], ["QA2", "fail", "the \"Export\" button\nsays qa: none"], ["QA4", "fail", "no note"]]),
    );
  });

  test("ignores a line it cannot read and a test the plan does not have", () => {
    const answer = "looks good\n\n  QA1 PASS  \nQA9 PASS\nQA3 FAIL:   wrong order \nQA7 FAIL: gone\nnot QA3's";

    expect(qaMarksOf(card.tests, answer)).toEqual(marks([["QA1", "pass"], ["QA3", "fail", "wrong order"]]));
  });

  test("keeps a FAIL note's line that only looks like a mark, as the engine's qa_lines does", () => {
    expect(qaMarksOf(card.tests, "QA2 FAIL: broken\nSafari PASS\nQA3 PASS")).toEqual(
      marks([["QA2", "fail", "broken\nSafari PASS"], ["QA3", "pass"]]),
    );
  });

  test("leaves a test the answer names no line for unmarked, whatever an earlier round kept", () => {
    const tests = card.tests.map((test, index) => (index === 1 ? { ...test, result: "pass" as const } : test));

    expect(qaMarksOf(tests, "QA1 PASS").has("QA2")).toBe(false);
    expect(qaMarksOf(tests, "").size).toBe(0);
  });
});

describe("questionRow", () => {
  const answered = {
    ...choiceDoc,
    status: "answered" as const,
    answer: "In the table footer",
    answeredAt: "2026-10-28T09:31:00Z",
    relayedAt: null,
  };

  test("names the state, the item and the time of the answer", () => {
    const row = questionRow(answered, itemDoc);

    expect(row.heading).toMatch(/^Answered · demo-101 · \d\d:\d\d$/);
    expect(row.answer).toBe("In the table footer");
    expect(row.relay).toBe(null);
  });

  test("says when the answer went to Jarvis", () => {
    const row = questionRow({ ...answered, relayedAt: "2026-10-28T09:40:00Z" }, itemDoc);

    expect(row.relay).toMatch(/^Sent to Jarvis \d\d:\d\d$/);
  });

  test("names a dismissed question and the time of the dismissal", () => {
    const row = questionRow(
      { ...answered, status: "dismissed" as const, answer: null, answeredAt: null, dismissedAt: "2026-10-28T09:35:00Z" },
      itemDoc,
    );

    expect(row.heading).toMatch(/^Dismissed · demo-101 · \d\d:\d\d$/);
    expect(row.answer).toBe("");
  });

  test("names a dismissed question without a time when none was written", () => {
    const row = questionRow({ ...answered, status: "dismissed" as const, answer: null, answeredAt: null }, itemDoc);

    expect(row.heading).toBe("Dismissed · demo-101");
  });

  test("names a run question by its id", () => {
    const row = questionRow({ ...answered, id: "run-2", item: null, repo: "" }, undefined);

    expect(row.heading).toMatch(/^Answered · run · /);
  });

  // An answered QA plan keeps the QA look its open card had (the user's look at 3c): its row reads QA, in the QA tone.
  const answeredQa = { ...questionQa, id: "acme-demo-101-4", status: "answered", answer: "QA1 PASS\nQA2 FAIL: x", answeredAt: "2026-10-29T10:30:00Z", relayedAt: null } as Extract<StoredQuestion, { kind: "qa" }>;

  test("an answered QA plan's row reads QA, in the QA tone", () => {
    const row = questionRow(answeredQa, itemDoc);

    expect(row.heading).toMatch(/^Answered · QA · demo-101 · \d\d:\d\d$/);
    expect(row.kind).toBe("qa");
  });

  test("a later round's row names its round", () => {
    const row = questionRow({ ...answeredQa, round: 2 }, itemDoc);

    expect(row.heading).toMatch(/^Answered · QA · demo-101 · round 2 · \d\d:\d\d$/);
    expect(row.kind).toBe("qa");
  });

  test("a QA plan relayed to its Worker, or asked again, keeps the QA tone", () => {
    expect(questionRow({ ...answeredQa, relayedAt: "2026-10-29T10:31:00Z" }, itemDoc)).toMatchObject({ kind: "qa", relay: expect.stringMatching(/^Sent to Jarvis /) });
    expect(
      questionRow({ ...answeredQa, relayedAt: "2026-10-29T10:31:00Z", askedAgain: { question: "acme-demo-101-5", at: "2026-10-29T10:31:00Z", note: "not a QA result" } }, itemDoc),
    ).toMatchObject({ kind: "qa", relay: expect.stringMatching(/^Not taken /) });
  });

  test("a qa Question with no test it can show opens as a Question's card, so its row takes the Question's tone and no QA word", () => {
    const row = questionRow({ ...answeredQa, tests: [] }, itemDoc);

    expect(row.heading).toMatch(/^Answered · demo-101 · /);
    expect(row.kind).toBe("question");
  });

  // Every closed row keeps the tone of the card it opens to (the user, after 3c: "adapt this for the other types").
  const decided = { id: "acme-demo-101-5", ...questionPermission, status: "answered", decision: "allow", answeredAt: "2026-10-28T09:31:00Z" } as StoredQuestion;
  const rowTone = (question: object) => questionRow(question as StoredQuestion, itemDoc).kind;

  test("an answered choice's row is in the Question's tone", () => {
    expect(rowTone(answered)).toBe("question");
  });

  test("an answered confirm's row is in the Question's tone", () => {
    expect(rowTone({ ...answered, ...questionConfirm })).toBe("question");
  });

  test("an answered text Question's row is in the Question's tone", () => {
    expect(rowTone({ ...answered, ...questionText })).toBe("question");
  });

  test("a decided permission prompt's row is in the permission tone, its heading as before", () => {
    expect(rowTone(decided)).toBe("permission");
    expect(questionRow(decided, itemDoc).heading).toMatch(/^Allowed · demo-101 · /);
  });

  test("a refused answer's row keeps its kind's tone", () => {
    const refused = { ...answered, relayedAt: "2026-10-28T09:40:00Z", askedAgain: { question: "acme-demo-101-2", at: "2026-10-28T09:40:00Z", note: "answer one of the options" } };
    expect(questionRow(refused as StoredQuestion, itemDoc)).toMatchObject({ kind: "question", relay: expect.stringMatching(/^Not taken /) });
  });

  test("only a QA plan's row names its kind: the other rows' headings are as before", () => {
    for (const question of [answered, { ...answered, ...questionConfirm }, { ...answered, ...questionText }]) {
      expect(questionRow(question as StoredQuestion, itemDoc).heading, question.kind).toMatch(/^Answered · demo-101 · \d\d:\d\d$/);
    }
  });
});

describe("announcementKey", () => {
  test("names the clip for no, one and up to twenty questions", () => {
    expect(announcementKey(0)).toBe("no-decisions");
    expect(announcementKey(1)).toBe("questions-1");
    expect(announcementKey(20)).toBe("questions-20");
  });

  test("has no clip above twenty questions", () => {
    expect(announcementKey(21)).toBe(null);
  });
});

describe("spokenLine", () => {
  test("pairs a clip key with its fallback sentence", () => {
    expect(spokenLine("engaged")).toEqual({ key: "engaged", text: "Audio engaged, sir." });
    expect(spokenLine("answer-sent")).toEqual({ key: "answer-sent", text: "Noted, sir." });
    expect(spokenLine("offline")).toEqual({ key: "offline", text: "Sir, Jarvis is offline." });
  });

  test("refuses a key without a sentence", () => {
    expect(() => spokenLine("nonsense" as SpokenKey)).toThrow(/no spoken line for "nonsense"/);
  });
});

describe("hivePositions", () => {
  test("puts one cell at the top left", () => {
    expect(hivePositions(1, 3)).toEqual([{ column: 0, row: 0 }]);
  });

  test("fills the first row left to right before the next row", () => {
    expect(hivePositions(7, 3)).toEqual([
      { column: 0, row: 0 },
      { column: 1, row: 0 },
      { column: 2, row: 0 },
      { column: 0, row: 1 },
      { column: 1, row: 1 },
      { column: 2, row: 1 },
      { column: 0, row: 2 },
    ]);
  });

  test("puts the thirtieth cell at the end of the tenth row", () => {
    const positions = hivePositions(30, 3);

    expect(positions.length).toBe(30);
    expect(positions[29]).toEqual({ column: 2, row: 9 });
    expect(positions[3]).toEqual({ column: 0, row: 1 });
  });

  test("follows the column count", () => {
    expect(hivePositions(3, 2).map(({ column, row }) => [column, row])).toEqual([[0, 0], [1, 0], [0, 1]]);
  });
});

describe("hiveColumns", () => {
  test("fits as many columns as the box width holds", () => {
    expect(hiveColumns(380, 150, 113)).toBe(3);
    expect(hiveColumns(280, 112, 84)).toBe(3);
    expect(hiveColumns(600, 150, 113)).toBe(4);
  });

  test("keeps one column in a box narrower than a cell", () => {
    expect(hiveColumns(100, 150, 113)).toBe(1);
  });
});

describe("requestKind", () => {
  test("reads an issue URL or an issue number as an issue", () => {
    expect(requestKind("https://github.com/acme/demo/issues/130")).toBe("issue");
    expect(requestKind("#130")).toBe("issue");
    expect(requestKind(" 130 ")).toBe("issue");
    expect(requestKind("acme/demo#5")).toBe("issue");
  });

  test("reads anything else as free text", () => {
    expect(requestKind("Fix the header on the run page")).toBe("text");
    expect(requestKind("https://example.com/130")).toBe("text");
    expect(requestKind("#12a")).toBe("text");
  });
});

describe("shownRequests", () => {
  const at = (id: string, status: RequestStatus, createdAt: string) => ({ id, status, createdAt, text: id, note: null });

  test("shows pending and rejected requests, oldest first, and hides accepted ones", () => {
    const shown = shownRequests([
      at("b", "pending", "2026-10-28T09:50:00Z"),
      at("a", "rejected", "2026-10-28T09:40:00Z"),
      at("c", "accepted", "2026-10-28T09:30:00Z"),
    ]);

    expect(shown.map(({ id }) => id)).toEqual(["a", "b"]);
  });
});

describe("requestCell", () => {
  test("shows a pending request as a muted add cell with the start of its text", () => {
    const cell = requestCell({
      id: "1-request",
      status: "pending",
      text: "Fix the header on the run page please",
      createdAt: "2026-10-28T09:45:00Z",
    });

    expect(cell).toEqual({
      id: "request-1-request",
      requestId: "1-request",
      label: "ADD · pending",
      phoneLabel: "PENDING",
      line2: cell.line2,
      tone: "idle",
      rejected: false,
    });
  });

  test("says when the request was made", () => {
    const cell = requestCell({ id: "1-request", status: "pending", text: "x", createdAt: "2026-10-28T09:45:00Z" });

    expect(cell.line2).toMatch(/^Requested \d\d:\d\d$/);
  });

  test("shows a rejected request in red", () => {
    const cell = requestCell({ id: "2-request", status: "rejected", text: "#999", note: "no clone" });

    expect(cell.label).toBe("REJECTED");
    expect([cell.tone, cell.rejected]).toEqual(["blocked", true]);
  });
});

describe("historyLines", () => {
  const entry = (index: number) => ({ at: `2026-10-28T09:${String(index).padStart(2, "0")}:00Z`, line: `step ${index}` });

  test("shows the last eight lines, the newest last", () => {
    const lines = historyLines({ history: Array.from({ length: 12 }, (_, index) => entry(index)) }, [], Date.parse("2026-10-28T12:00:00Z"));

    expect(lines.length).toBe(8);
    expect(lines[0]?.line).toBe("step 4");
    expect(lines[7]?.line).toBe("step 11");
    expect(lines[7]?.time).toMatch(/^\d\d:\d\d$/);
  });

  test("puts the day before a line from another day, so lines across days read in order", () => {
    const now = Date.parse("2026-10-29T12:00:00");
    const lines = historyLines(
      { history: [
        { at: "2026-10-21T15:10:00", line: "rated" },
        { at: "2026-10-28T15:10:00", line: "done" },
        { at: "2026-10-29T07:29:00", line: "dispatched" },
      ] },
      [],
      now,
    );

    expect(lines.map(({ time }) => time)).toEqual(["Oct 21 15:10", "Wed 15:10", "07:29"]);
  });

  test("gives no lines without a history list", () => {
    expect(historyLines({})).toEqual([]);
    expect(historyLines({ history: "rated" })).toEqual([]);
  });
});

describe("an unrated Item", () => {
  // The start step's first state (`stateOf`, the engine's `first_state`): no type, Tier or flow, the brief as its
  // TLDR, the issue facts as its next line. It has no tier chip.
  const unrated = itemUnratedJson as Item;
  const [first] = fromStore({ workspace: workspaceOfBatch(null), items: { "acme-demo-12": unrated }, questions: {} }, []).items;
  if (!first) {
    throw new Error("expected the unrated item");
  }
  const stored = first;

  test("has no type, Tier or flow", () => {
    expect([unrated.type, unrated.tier, unrated.flow]).toEqual([undefined, undefined, undefined]);
  });

  test("renders a board row", () => {
    expect({
      label: itemTypeLabel(stored),
      name: itemTypeName(stored),
      tldr: stored.tldr,
      next: stored.nextLine,
      links: stored.links,
      cell: hexFor(stored).label,
    }).toEqual({
      label: "ISSUE",
      name: "Issue",
      tldr: "Translate into German. And French.",
      next: "On Hold on the board · assigned to acme-demo · updated 2026-10-28",
      links: [
        { label: "Issue #12", url: "https://github.com/acme/demo/issues/12" },
        { label: "Parent #18", url: "https://github.com/acme/demo/issues/18" },
      ],
      cell: "SKIPPED",
    });
  });

  test("shows no tier anywhere in its cell", () => {
    expect(JSON.stringify(hexFor(stored))).not.toMatch(/tier|sonnet|opus|haiku/i);
  });
});

describe("itemTypeLabel", () => {
  test("names the type in upper case", () => {
    expect(itemTypeLabel({ type: "Bug" })).toBe("BUG");
    expect(itemTypeLabel({ type: "Request" })).toBe("REQUEST");
  });

  test("says ISSUE without a type", () => {
    expect(itemTypeLabel({})).toBe("ISSUE");
    expect(itemTypeLabel({ type: "  " })).toBe("ISSUE");
  });
});

describe("itemTypeName", () => {
  test("names the type as a screen reader reads it, or Issue without one", () => {
    expect(itemTypeName({ type: " Bug " })).toBe("Bug");
    expect(itemTypeName({})).toBe("Issue");
    expect(itemTypeName({ type: "" })).toBe("Issue");
  });
});

describe("requestRepoLink", () => {
  test("links a request's owner/name repository to GitHub, and nothing else", () => {
    expect(requestRepoLink({ repo: "acme/demo" })).toEqual({ label: "acme/demo", url: "https://github.com/acme/demo" });
    expect(requestRepoLink({ repo: null })).toBeNull();
    expect(requestRepoLink({ repo: "acme" })).toBeNull();
    expect(requestRepoLink({ repo: "acme/demo/issues" })).toBeNull();
    expect(requestRepoLink({ repo: "acme/<b>" })).toBeNull();
  });
});

describe("mayWithdraw", () => {
  test("the user may delete a rejected request, or a pending one Jarvis has not taken", () => {
    const at = "2026-10-28T09:45:00Z";
    expect(mayWithdraw({ status: "rejected", doneAt: at })).toBe(true);
    expect(mayWithdraw({ status: "pending", doneAt: null })).toBe(true);
    // Taken and asked about: pending while its question is open, yet Jarvis holds it.
    expect(mayWithdraw({ status: "pending", doneAt: at })).toBe(false);
    expect(mayWithdraw({ status: "accepted", doneAt: at })).toBe(false);
  });
});

describe("isBlockedCell", () => {
  test("a blocked or failed cell is blocked, unless a question took it over", () => {
    const blocked = hexFor(itemWith({ class: "blocked", worker: null, pr: null }));
    const failed = hexFor(itemWith({ class: "in-review", worker: { state: "failed", port: null } }));
    const working = hexFor(itemWith({ class: "blocked", worker: { state: "working", port: 3101 } }));
    const asking = hexFor(itemWith({ class: "blocked", worker: null, pr: null }), { asks: ["question"], hostDown: false, held: null, paused: false, startInFlight: false, ratingInFlight: false, sessionIdle: false, relaying: false });

    expect([blocked, failed, working, asking].map(isBlockedCell)).toEqual([true, true, false, false]);
  });
});

describe("request-born items", () => {
  const requested = (n: number | string, overrides: Loose = {}) =>
    itemWith({ n, type: "Request", source: "hud", class: "todo", worker: null, pr: null, ...overrides });

  test("names an item with a string number by its repository and that number", () => {
    const hex = hexFor(requested("req-1"));

    expect(hex.id).toBe("acme-demo-req-1");
    expect(repoAndNumber(requested("req-1"))).toBe("demo-req-1");
    expect(hex.line2).toBe("demo-req-1");
  });

  test("sorts string numbers after numeric ones within a rank, in natural order", () => {
    const viewModel = toViewModel({ hosts: [], parked: new Set(),
      engine: READY,
      workspace,
      items: [requested("req-10"), requested("req-2"), requested(105), requested("req-1")],
      questions: [],
      commands: [],
      now: NEXT_WAKE_MS,
    });

    expect(viewModel.hexes.map((hex) => hex.id)).toEqual(["acme-demo-105", "acme-demo-req-1", "acme-demo-req-2", "acme-demo-req-10"]);
  });
});

describe("hiveColumnsWithin and hiveWidth", () => {
  test("a 3-column hive is its 376px field (no scrollbar edge kept), and the two round-trip", () => {
    expect(hiveWidth(3)).toBe(376);
    expect(hiveColumnsWithin(380)).toBe(3);
    expect(hiveColumnsWithin(hiveWidth(5))).toBe(5);
    expect(hiveColumnsWithin(100)).toBe(3);
  });
});

describe("messages to an item's agent", () => {
  const AT_MS = Date.parse(inboxMessageSample.at);
  const withId = { ...item, id: "acme-demo-101" };
  const message = (fields: Loose = {}): StoredMessage => ({ id: "1-message-a", item: "acme-demo-101", text: "Gate it", at: inboxMessageSample.at, doneAt: null, note: null, attachments: [], ...fields });

  test("a message doc has the sample shape: the item, the trimmed text and the attachments", () => {
    const doc = inboxMessage({ item: "acme-demo-101", text: `  ${inboxMessageSample.text}\n`, now: AT_MS });

    expect({ ...doc, at: inboxMessageSample.at }).toEqual(inboxMessageSample);
    expect(Date.parse(doc.at)).toBe(AT_MS);
  });

  test("names the agent gh-<n>, and gh-<repo name>-req-<k> for a request-born item", () => {
    expect(agentNameOf(item)).toBe("gh-101");
    expect(agentNameOf({ n: "req-1", repo: "acme/demo" })).toBe("gh-demo-req-1");
  });

  test("an item can be messaged with a worker or a PR, unless it waits to start or is finished", () => {
    expect(canMessage(item)).toBe(true);
    expect(canMessage({ ...item, worker: null })).toBe(true);
    expect(canMessage({ ...item, class: "blocked", pr: null })).toBe(true);
    expect(canMessage({ ...item, worker: null, pr: null })).toBe(false);
    const ended = { ...item, worker: { ...item.worker!, state: "done" as const } };
    for (const itemClass of ["todo", "chained", "done", "skipped"]) {
      expect(canMessage({ ...ended, class: itemClass as Item["class"] }), itemClass).toBe(false);
    }
  });

  // Board 5.14 (P3 Task 17): a working agent's "Message the agent". The engine hands a message to a live Worker
  // (working or blocked) whatever the Item's class, and refuses one only for a skipped Item (`answers.rs`).
  test("an Item whose agent lives can be messaged whatever its class, but a skipped one", () => {
    for (const state of ["working", "blocked"] as const) {
      const live = { ...item, class: "todo" as const, pr: null, worker: { ...item.worker!, state } };
      expect(canMessage(live), state).toBe(true);
      expect(canMessage({ ...live, class: "skipped" }), `${state}, skipped`).toBe(false);
    }
  });

  test("reads the state from Jarvis's note: sending, sent, resumed, new agent, a reason in red, no note as sent", () => {
    const state = (fields: Loose) => messageState(message(fields), "gh-101");
    const doneAt = "2026-10-28T09:53:00Z";

    expect(state({})).toEqual({ word: "sending", chip: "sending", tone: "idle" });
    expect(state({ doneAt, note: "sent to gh-101" })).toEqual({ word: "sent", chip: "sent", tone: "success" });
    expect(state({ doneAt, note: "resumed gh-101" })).toEqual({ word: "resumed", chip: "resumed gh-101", tone: "progress" });
    expect(state({ doneAt, note: "new agent gh-101 on fix/101-export" })).toEqual({ word: "new agent", chip: "new agent", tone: "progress" });
    expect(state({ doneAt, note: "the item was skipped" })).toEqual({ word: "not sent", chip: "the item was skipped", tone: "danger" });
    expect(state({ doneAt })).toEqual({ word: "sent", chip: "sent", tone: "success" });
    expect(state({ doneAt, note: null })).toEqual({ word: "sent", chip: "sent", tone: "success" });
    expect(state({ doneAt, note: "  " })).toEqual({ word: "sent", chip: "sent", tone: "success" });
  });

  // Issue #86: a message Jarvis has not taken says what it waits for, or, past the time limit, that it was not delivered.
  test("a message Jarvis holds for the agent says when the agent reads it", () => {
    const state = (next: string) => messageState(message(), "gh-101", { next, now: AT_MS + 5 * 60_000 });

    expect(state("waits for gh-101's turn to end")).toEqual({ word: "queued", chip: "queued: gh-101 reads it when its turn ends", tone: "idle" });
    expect(state("waits for the QA plan")).toEqual({ word: "queued", chip: "queued: gh-101 reads it once the QA plan is ready", tone: "idle" });
    expect(state("a message waits for the gate")).toEqual({ word: "queued", chip: "queued: gh-101 reads it after your Yes on the start card", tone: "idle" });
    expect(state("a message waits for a read of PR #120's branch")).toEqual({ word: "queued", chip: "queued: gh-101 reads it once Jarvis reads the PR's branch", tone: "idle" });
  });

  test("a message while the workspace is paused is queued until Resume, never not delivered", () => {
    const late = AT_MS + 5 * 60_000;
    const resume = { word: "queued", chip: "queued: gh-101 reads it after Resume", tone: "idle" };

    expect(messageState(message(), "gh-101", { next: "", paused: true, now: late })).toEqual(resume);
    expect(messageState(message(), "gh-101", { next: `${linesJson.paused}checks`, now: late })).toEqual(resume);
  });

  test("a message while Jarvis runs the checks or publishes is queued until they end, never not delivered", () => {
    const state = (next: string) => messageState(message(), "gh-101", { next, now: AT_MS + 5 * 60_000 });
    const checks = { word: "queued", chip: "queued: gh-101 reads it after the checks", tone: "idle" };
    const publish = { word: "queued", chip: "queued: gh-101 reads it once the PR step ends", tone: "idle" };

    expect(state(`${linesJson.runsTheChecks}4f2c1ab`)).toEqual(checks);
    expect(state(linesJson.pushesTheBranch)).toEqual(publish);
    expect(state(`${linesJson.opensAPrFor}fix/101`)).toEqual(publish);
  });

  test("a message not taken within the time limit is not delivered and offers Retry; before it, sending", () => {
    const at = (now: number) => messageState(message(), "gh-101", { next: "", now });

    expect(at(AT_MS + MESSAGE_LIMIT_MS - 1)).toEqual({ word: "sending", chip: "sending", tone: "idle" });
    expect(at(AT_MS + MESSAGE_LIMIT_MS)).toEqual({ word: "not delivered", chip: "not delivered in 60 s", tone: "danger", retry: true });
    expect(messageState(message({ doneAt: "2026-10-28T09:53:00Z", note: "sent to gh-101" }), "gh-101", { next: "", now: AT_MS + 10 * MESSAGE_LIMIT_MS }).word).toBe("sent");
  });

  test("a history line of a message carries its id, and reads the Item's wait", () => {
    const [line] = historyLines({ ...withId, next: "waits for the QA plan", history: [] }, [message()], AT_MS);

    expect(line?.message?.id).toBe("1-message-a");
    expect(line?.message?.state.word).toBe("queued");
  });

  test("the engine's wait lines are the shared ones", () => {
    expect(linesJson.waitsForTurnLead).toBe("waits for ");
    expect(linesJson.turnToEnd).toBe("'s turn to end");
    expect(linesJson.messageWaitsForTheGate).toBe("a message waits for the gate");
    expect(linesJson.messageWaitsForABranch).toBe("a message waits for a read of PR #");
  });

  test("puts the item's messages among its history lines by time and keeps the last eight", () => {
    const history = [
      { at: "2026-10-28T09:00:00Z", line: "rated" },
      { at: "2026-10-28T10:00:00Z", line: "PR #120 opened" },
    ];
    const messages = [message({ at: "2026-10-28T09:30:00Z" }), message({ id: "2", item: "acme-demo-102", text: "Other" })];

    const lines = historyLines({ ...withId, history }, messages, Date.parse("2026-10-28T09:30:30Z"));

    expect(lines.map(({ line, message: sent }) => [line, sent?.agent ?? null, sent?.state.word ?? null])).toEqual([["rated", null, null], ["“Gate it”", "gh-101", "sending"], ["PR #120 opened", null, null]]);
    const many = Array.from({ length: 9 }, (_, index) => message({ id: String(index), at: new Date(AT_MS + index).toISOString() }));
    expect(historyLines({ ...withId, history }, many).length).toBe(8);
  });

  test("gives the latest message's agent and state, or null", () => {
    const messages = [message({ doneAt: "x", note: "sent to gh-101" }), message({ id: "2" })];

    expect(latestMessage(withId, messages)).toEqual({ agent: "gh-101", state: { word: "sending", chip: "sending", tone: "idle" } });
    expect(latestMessage({ ...withId, id: "acme-demo-102" }, messages)).toBe(null);
  });

  test("fromStore lists the message docs oldest first", () => {
    const docs = [
      { id: "2-message-b", ...inboxMessageSample, at: "2026-10-28T09:55:00Z", doneAt: "2026-10-28T09:56:00Z", note: "sent to gh-101" },
      { id: "1-message-a", ...inboxMessageSample },
    ];

    expect(stored(null, docs).messages.map(({ id, doneAt, note }) => [id, doneAt, note])).toEqual([["1-message-a", null, null], ["2-message-b", "2026-10-28T09:56:00Z", "sent to gh-101"]]);
  });
});

describe("permission prompts", () => {
  const permissionDoc = { id: "acme-demo-102-1", ...questionPermission };
  const permissionCardOf = (doc: unknown): PermissionCard => {
    const card = questionCard(doc as QuestionDoc);
    if (card.kind !== "permission") {
      throw new Error("expected a permission card");
    }
    return card;
  };

  test("a permission card shows the exact command, the cwd with its home as ~, and the reason, and takes no options or text", () => {
    const card = permissionCardOf({ ...permissionDoc, options: ["Allow"], addDir: "/home/me/.cache/ms-playwright" });

    expect(card.kind).toBe("permission");
    expect(card.title).toBe("gh-102 asks to run a command");
    expect(card.command).toBe(questionPermission.command);
    // Board 5.10: "~/Repositories/…".
    expect(card.cwd).toBe("~/Repositories/demo/.claude/worktrees/gh-102");
    expect(card.addDir).toBe("~/.cache/ms-playwright");
    expect(card.reason).toBe(questionPermission.reason);
    // No card sends the user to a terminal (board 5.10): no attach line.
    expect(card).not.toHaveProperty("attachCommand");
    expect(card.options).toEqual([]);
    expect(card.allowsText).toBe(false);
  });

  test("a permission card says what its tool does, from the bare target (Ruling R11), and any other tool is named", () => {
    expect(permissionCardOf({ ...permissionDoc, agent: null, tool: "WebFetch", command: "https://playwright.dev/docs/intro" }).title).toBe("A worker asks to fetch playwright.dev");
    const edit = permissionCardOf({ ...permissionDoc, tool: "Edit", command: `${questionPermission.cwd}/src/export/csv.ts` });
    expect([edit.title, edit.command]).toEqual(["gh-102 asks to edit src/export/csv.ts", `${questionPermission.cwd}/src/export/csv.ts`]);
    expect(permissionCardOf({ ...permissionDoc, tool: "mcp__db__query", command: "" }).title).toBe("gh-102 asks to use mcp__db__query");
    expect(permissionCardOf({ ...permissionDoc, tool: "WebSearch", command: "" }).unread).toBe(false);
  });

  test("a card on a call Jarvis cannot read (Ruling R32) says its reason as its text, with no tool and no command", () => {
    const reason = "gh-102 waits on a call Jarvis cannot read. Allow lets this agent run in safe auto until its next step.";
    const card = permissionCardOf({ ...permissionDoc, tool: "", command: "", reason, rule: null, always: null });

    expect([card.unread, card.title, card.reason, card.tool, card.command, card.always]).toEqual([true, reason, null, "", "", null]);
  });

  test("a permission card carries its rule and the text of its Always field", () => {
    const glob = permissionCardOf(permissionDoc);
    expect([glob.rule, glob.always]).toEqual([null, null]);
    const bash = permissionCardOf({ ...permissionDoc, rule: "Bash(npm run e2e:smoke)", always: "npm run e2e:smoke" });
    expect([bash.rule, bash.always]).toEqual(["Bash(npm run e2e:smoke)", "npm run e2e:smoke"]);
  });

  test("an approval from the Always field carries the entry, only with an allow", () => {
    expect(inboxApproval(permissionDoc, "allow", 1, " npm run ").always).toBe("npm run");
    expect(inboxApproval(permissionDoc, "allow", 1)).not.toHaveProperty("always");
    expect(() => inboxApproval(permissionDoc, "deny", 1, "npm run")).toThrow(RangeError);
  });

  test("an approval has the sample shape and only a permission question takes one", () => {
    const doc = inboxApproval(permissionDoc, "allow", Date.parse(inboxApprovalSample.at));

    expect({ ...doc, at: Date.parse(doc.at) }).toEqual({ ...inboxApprovalSample, at: Date.parse(inboxApprovalSample.at) });
    expect(inboxApproval(permissionDoc, "deny").decision).toBe("deny");
    expect(() => inboxApproval(choiceDoc, "allow")).toThrow(/only a permission question/);
    expect(() => inboxApproval(permissionDoc, "yes" as Decision)).toThrow(/allow or deny/);
    expect(() => inboxAnswer(permissionDoc, "Allow")).toThrow(/a permission question takes no answer/);
  });

  test("an approval closes the question as answered with its decision, relayed at Jarvis's doneAt", () => {
    const state = { run, items: { "acme-demo-102": item }, questions: { "acme-demo-102-1": questionPermission } };
    const approval = {
      id: "1-approval-a",
      ...inboxApprovalSample,
      decision: "deny",
      doneAt: "2026-10-28T09:36:00Z",
      note: "denied, gh-102 resumed",
    };

    const [question] = stored(state, [approval]).questions;

    expect(question?.status).toBe("answered");
    expect(question?.answer).toBe("Denied");
    expect(question?.decision).toBe("deny");
    expect(question?.relayedAt).toBe("2026-10-28T09:36:00Z");
    expect(question?.relayNote).toBe("denied, gh-102 resumed");
  });

  test("an open permission card comes before every open question, whatever its age", () => {
    const { open } = questionLists([
      { ...choiceDoc, askedAt: "2026-10-28T09:40:00Z" },
      { ...permissionDoc, status: "open" as const, askedAt: "2026-10-28T09:00:00Z" },
    ]);

    expect(open.map((doc) => doc.id)).toEqual(["acme-demo-102-1", "acme-demo-101-1"]);
  });

  test("a decided permission prompt's row says the decision and shows the command", () => {
    const decided = { ...permissionDoc, status: "answered" as const, answer: "Allowed", decision: "allow" as const, answeredAt: "2026-10-28T09:35:00Z" };

    const row = questionRow(decided, { ...item, n: 102 });

    expect(row.heading).toMatch(/^Allowed · demo-102 · \d\d:\d\d$/);
    expect(row.answer).toBe(questionPermission.command);
    expect(questionRow({ ...decided, decision: "deny" }, { ...item, n: 102 }).heading).toMatch(/^Denied · /);
  });

  test("speaks its own line", () => {
    expect(spokenLine("permission")).toEqual({ key: "permission", text: "Sir, a worker asks your permission." });
  });
});

describe("the cell and card rules the page reads", () => {
  const choice = { status: "open", kind: "choice", item: "acme-demo-101" } as const;

  test.each<[string, unknown, unknown]>([
    ["a QA cell is not a blocked cell: it offers no Retry", isBlockedCell({ label: "QA" }), false],
    ["a machine down cell is not a blocked cell: Retry would not reach the host", isBlockedCell({ label: "MACHINE DOWN" }), false],
    ["an open choice about an Item offers clarify", canClarify(choice), true],
    ["a waiting choice still offers it", canClarify({ ...choice, status: "waiting" }), true],
    ["an answered choice does not", canClarify({ ...choice, status: "answered" }), false],
    ["a request's choice, with no Item, does not", canClarify({ ...choice, item: null }), false],
    ["a confirm does not", canClarify({ ...choice, kind: "confirm" }), false],
  ])("%s", (_case, actual, expected) => {
    expect(actual).toBe(expected);
  });
});

// Task 14: the cell's state reads the Item's facts, which `toViewModel` builds from the open Questions, the hosts
// and the parked Items.
describe("the cell's facts", () => {
  const todo = (n: number) => itemWith({ id: `acme-demo-${n}`, n, class: "todo", worker: null, pr: null, next: "" });
  const gate = (items?: string[]) =>
    ({ id: "run-1", kind: "confirm", question: "Start the batch?", askedAt: run.lastWake, status: "open", ...(items ? { items } : {}) }) as StoredQuestion;
  const viewOf = (items: ReturnType<typeof todo>[], questions: StoredQuestion[]) =>
    toViewModel({ engine: READY, workspace, items, questions, commands: [], hosts: [], parked: new Set(), now: NEXT_WAKE_MS });
  const wordOf = (model: ReturnType<typeof viewOf>, id: string) => model.hexes.find((hex) => hex.id === id)?.label;

  test("an open gate marks the Items it lists START?", () => {
    const model = viewOf([todo(110), todo(109)], [gate(["acme-demo-110"])]);
    expect(wordOf(model, "acme-demo-110")).toBe("START?");
    expect(wordOf(model, "acme-demo-109")).toBe("TODO");
  });

  test("a gate with no items marks none", () => {
    const model = viewOf([todo(110), todo(109)], [gate()]);
    expect(model.hexes.map((hex) => hex.label)).toEqual(["TODO", "TODO"]);
  });

  test("an answered gate marks none", () => {
    const model = viewOf([todo(110)], [{ ...gate(["acme-demo-110"]), status: "answered" } as StoredQuestion]);
    expect(wordOf(model, "acme-demo-110")).toBe("TODO");
  });

  test("a parked Item's hold holds nothing", () => {
    // Ruling R43: the engine's hold, `itemViews[id].waits`.
    const held = { ...todo(33), next: "waits for a free agent place on Build box" };
    const itemViews = { "acme-demo-33": { batchMark: null, startInFlight: false, waits: "agent" as const } };
    const free = toViewModel({ engine: READY, workspace, items: [held], questions: [], commands: [], hosts: [], parked: new Set(), itemViews, now: NEXT_WAKE_MS });
    const parked = toViewModel({ engine: READY, workspace, items: [held], questions: [], commands: [], hosts: [], parked: new Set(["acme-demo-33"]), itemViews, now: NEXT_WAKE_MS });
    expect(free.hexes[0]?.state).toEqual({ word: "HELD", sub: "NO FREE MACHINE", badge: null });
    expect(parked.hexes[0]?.label).toBe("TODO");
  });

  test("the engine's rating in flight makes a TODO cell TODO · RATING… (board 4.5, Ruling R48)", () => {
    const itemViews = { "acme-demo-110": { batchMark: null, startInFlight: false, ratingInFlight: true } };
    const rating = toViewModel({ engine: READY, workspace, items: [todo(110)], questions: [], commands: [], hosts: [], parked: new Set(), itemViews, now: NEXT_WAKE_MS });
    expect(rating.hexes[0]?.state).toEqual({ word: "TODO", sub: "RATING…", badge: null });
  });

  test("a Worker's host that is unreachable makes it MACHINE DOWN; one out of date does not", () => {
    const working = itemWith({ id: "acme-demo-112", n: 112, class: "todo", pr: null, worker: { state: "working", port: null, host: "Build box" } });
    const host = (state: HostView["state"]) => ({ ...SAMPLE_HOST, name: "Build box", state });
    const down = toViewModel({ engine: READY, workspace, items: [working], questions: [], commands: [], hosts: [host({ type: "unreachable", since: run.lastWake ?? "", reason: "ssh: timeout" })], parked: new Set(), now: NEXT_WAKE_MS });
    const old = toViewModel({ engine: READY, workspace, items: [working], questions: [], commands: [], hosts: [host({ type: "out-of-date", helper: "0.1.0" })], parked: new Set(), now: NEXT_WAKE_MS });
    expect(down.hexes[0]?.label).toBe("MACHINE DOWN");
    expect(old.hexes[0]?.label).toBe("WORKING");
  });

  test("groupCounts of the parity fixture", () => {
    // Issue #30: the engine holds the blocked #128 (its review round waits for a place) and #129 (another person's
    // work): its `itemViews` say so, and both cells are HELD, not BLOCKED.
    const views = {
      "acme-demo-128": { batchMark: null, startInFlight: false, waits: "agent" },
      "acme-demo-129": { batchMark: null, startInFlight: false, waits: "person" },
    } as const;
    const read = fromStore(parity.hud as unknown as HudState, parity.inbox as InboxEntry[]);
    const hosts = [
      { ...SAMPLE_HOST, name: "This machine", state: { type: "ok" } },
      { ...SAMPLE_HOST, name: "Build box", state: { type: "unreachable", since: parity.now, reason: "ssh: timeout" } },
    ] satisfies HostView[];
    const model = toViewModel({ ...read, itemViews: views, engine: READY, hosts, now: Date.parse(parity.now) });
    const idsIn = (group: string) =>
      model.hexes
        .filter((hex) => cellGroup(hex.label) === group)
        .map((hex) => hex.id)
        .toSorted();

    // The brief's 9 Asks predate #207 and #208 (Task 13's minors round): two more MERGE? cards; #122 is user-flow P2's second PLAN.
    expect(idsIn("needs-you")).toEqual(
      [
        "acme-demo-110", // START?
        "acme-demo-104", // QUESTION
        "acme-demo-15", // PERMISSION
        "acme-demo-16", // PERMISSION (a glob write: no rule, no Always)
        "acme-demo-17", // PERMISSION (an Edit)
        "acme-demo-18", // PERMISSION (a call Jarvis cannot read, Ruling R32)
        "acme-demo-102", // PLAN
        "acme-demo-122", // PLAN (no review)
        "acme-demo-105", // QA
        "acme-demo-206", // MERGE?
        "acme-api-31", // MERGE?
        "acme-api-32", // MERGE?
        "acme-demo-207", // MERGE?
        "acme-demo-208", // MERGE?
        "acme-demo-108", // QUESTION: its clean-up card
        "acme-demo-37", // QUESTION: its ceiling card, "Stronger model?" (P2 Task 15)
        "acme-demo-38", // QUESTION: its window card, "Usage"
      ].toSorted(),
    );
    expect(idsIn("working")).toEqual(
      [
        "acme-demo-12", // WORKING · BUILDING
        "acme-demo-21", // WORKING · PLANNING
        "acme-demo-114", // WORKING · CHECKS (user-flow P1 Task 13: its Worker is blocked while Jarvis runs the checks)
        "acme-demo-115", // WORKING · PUBLISH (Ruling R47: its Worker is blocked while Jarvis pushes the branch)
        "acme-demo-116", // WORKING · FIXING, a failed check's fix round before its PR
        "acme-demo-118", // WORKING · FIXING
        "acme-demo-123", // WORKING · REVIEW (P2 Task 15)
        "acme-demo-13", // STARTING
        "acme-demo-119", // PR · CI
        "acme-demo-127", // PR · CI, CP
        "acme-demo-120", // ON OTHERS · REVIEWER
        "acme-demo-121", // ON OTHERS · CI
      ].toSorted(),
    );
    // HELD · SETUP (user-flow P1 Task 12): acme/api's Items wait for its setup card, which marks no cell itself.
    // HELD · NO FREE MACHINE: #39 waits for a place on This machine (issue #35: BATCH FULL went with the batch's own limit).
    expect(idsIn("waits")).toEqual(["acme-demo-109", "acme-demo-33", "acme-demo-34", "acme-api-35", "acme-api-36", "acme-demo-39", "acme-demo-128", "acme-demo-129"].toSorted());
    // MACHINE DOWN, and MACHINE DOWN · STARTING (D7).
    expect(idsIn("problem")).toEqual(["acme-demo-111", "acme-demo-112", "acme-demo-125"].toSorted());
    expect(idsIn("done")).toEqual(["acme-demo-98"]);
    expect(idsIn("none")).toEqual(["acme-demo-99"]);
    expect(groupCounts(model.hexes.map((hex) => hex.label))).toEqual({ "needs-you": 17, working: 12, waits: 8, problem: 3, done: 1 });
    // The reactor's arcs read the same counts (board 0.2 d).
    expect(model.groups).toEqual({ "needs-you": 17, working: 12, waits: 8, problem: 3, done: 1 });
  });
});

// Review Focus 1: a state is never told by colour alone. Each word names itself in the accessible name, with its
// second word and the CP badge (the ring each word wears is HexCell's, Task 15).
describe("each cell word's accessible name", () => {
  const ringed = (word: CellWord, sub: CellSub | null = null, badge: "CP" | null = null) =>
    ({ label: word, state: { word, sub, badge }, id: "acme-demo-1", title: "A title", gates: ["ok", "ok", "ok", "ok"] as GateWords, move: null });

  test.each<[CellWord, CellSub | null, "CP" | null, string]>([
    ["START?", null, null, "START?, acme-demo-1, A title"],
    ["QUESTION", null, null, "QUESTION, acme-demo-1, A title"],
    ["PERMISSION", null, null, "PERMISSION, acme-demo-1, A title"],
    ["PLAN", null, null, "PLAN, acme-demo-1, A title"],
    ["QA", null, null, "QA, acme-demo-1, A title"],
    ["MERGE?", null, null, "MERGE?, acme-demo-1, A title"],
    ["MACHINE DOWN", null, null, "MACHINE DOWN, acme-demo-1, A title"],
    ["BLOCKED", null, null, "BLOCKED, acme-demo-1, A title"],
    ["STARTING", null, null, "STARTING, acme-demo-1, A title"],
    ["WORKING", "BUILDING", null, "WORKING · BUILDING, acme-demo-1, A title"],
    ["WORKING", "PUBLISH", null, "WORKING · PUBLISH, acme-demo-1, A title"],
    ["WORKING", "FIXING", "CP", "WORKING · FIXING, cherry-pick, acme-demo-1, A title"],
    ["PR · CI", null, null, "PR · CI, acme-demo-1, A title"],
    ["ON OTHERS", "REVIEWER", null, "ON OTHERS · REVIEWER, acme-demo-1, A title"],
    ["HELD", "USAGE", null, "HELD · USAGE, acme-demo-1, A title"],
    ["TODO", null, null, "TODO, acme-demo-1, A title"],
    ["MERGED", null, null, "MERGED, acme-demo-1, A title"],
    ["SKIPPED", null, null, "SKIPPED, acme-demo-1, A title"],
    ["CHAINED", null, null, "CHAINED, acme-demo-1, A title"],
    ["UMBRELLA", null, null, "UMBRELLA, acme-demo-1, A title"],
    ["RESUME", null, null, "RESUME, acme-demo-1, A title"],
    ["UNKNOWN", null, null, "UNKNOWN, acme-demo-1, A title"],
  ])("%s %s", (word, sub, badge, name) => {
    expect(cellName(ringed(word, sub, badge))).toBe(name);
  });

  test("a PR's cell adds its gates and whose move it is", () => {
    const hex = hexFor(item);
    expect(cellName(hex)).toBe(`WORKING · FIXING, acme-demo-101, ${item.title}`);
    const waiting = hexFor(itemWith({ worker: null }));
    expect(cellName(waiting)).toMatch(/^WAITING FOR · @reviewer-a, acme-demo-101, .+, review waiting, design pass, on reviewer-a$/);
  });
});

describe("needsYouRows (board 7.6)", () => {
  type Fields = { kind?: Question["kind"]; status?: QuestionStatus; question?: string; askedAt?: string };
  const asked = (id: string, item: string | null, fields: Fields = {}) => ({
    id,
    item,
    status: "open" as QuestionStatus,
    kind: "choice" as Question["kind"],
    question: `Which way for ${id}?` as string | undefined,
    askedAt: "2026-11-02T10:00:00.000Z",
    answeredAt: null,
    dismissedAt: null,
    ...fields,
  });
  const items = new Map([
    ["acme-demo-102", { repo: "acme/demo", n: 102, title: "Add CSV export" }],
    ["acme-demo-105", { repo: "acme/demo", n: 105, title: "Fix the login loop" }],
  ]);

  test("one row per open card, in the cards' order: its ask's kind, and its Item's number and title", () => {
    const questions = [
      asked("acme-demo-102-plan-1", "acme-demo-102", { kind: "plan", askedAt: "2026-11-02T09:00:00.000Z" }),
      asked("acme-demo-105-1", "acme-demo-105", { kind: "permission", question: undefined }),
      asked("acme-demo-102-2", "acme-demo-102", { status: "answered" }),
    ];

    expect(needsYouRows(questions, items)).toEqual([
      { id: "acme-demo-105-1", item: "acme-demo-105", kind: "permission", title: "#105 Fix the login loop" },
      { id: "acme-demo-102-plan-1", item: "acme-demo-102", kind: "plan", title: "#102 Add CSV export" },
    ]);
  });

  test("a card of no Item, or of an Item not on the board, is titled by its question", () => {
    const rows = needsYouRows([asked("setup-acme--api", null), asked("gone-1", "acme-gone-1")], items);

    expect(rows.map(({ title }) => title)).toEqual(["Which way for setup-acme--api?", "Which way for gone-1?"]);
  });
});
