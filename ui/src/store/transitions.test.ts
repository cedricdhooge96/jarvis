import { describe, expect, test } from "vitest";
import type { EngineStatus } from "../protocol/generated/EngineStatus";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { Question } from "../protocol/generated/Question";
import type { SnapshotFrame } from "../protocol/generated/SnapshotFrame";
import { loadFixture } from "../transport/fixture";
import { transitions, wentOffline } from "./transitions";
import { defaultMyDefaults } from "../transport/fixtureViews";

const NOW = Date.parse("2026-10-30T10:00:00.000Z");

function working(): SnapshotFrame {
  const fixture = structuredClone(loadFixture("working"));
  return { rev: 1, engineVersion: "0.4.0", state: fixture.hud, inbox: fixture.inbox, hosts: [], hostCandidates: [], github: { state: "ok" }, gateway: { enabled: false, port: 18765, listening: false, error: null, pairByItself: true, devicesChangeWhatRuns: false, changes: [], channel: "loopback", tailscale: { state: { kind: "missing" }, dnsName: null, login: null, tagged: false, serve: { kind: "off" } }, asks: [], devices: [] }, classes: { c1: "haiku", c2: "sonnet", c3: "opus", c4: "fable" }, flows: {}, myDefaults: defaultMyDefaults(), repos: [], strips: {}, itemViews: {}, batchViews: {}, reports: {}, holds: [] };
}

function withChange(frame: SnapshotFrame, change: (next: SnapshotFrame) => void): SnapshotFrame {
  const next = structuredClone(frame);
  next.rev = frame.rev + 1;
  change(next);
  return next;
}

function choice(item: string | null, askedAt = "2026-10-30T10:00:00.000Z"): Question {
  return {
    kind: "choice",
    item,
    question: "Which approach?",
    recommended: "A",
    evidence: "",
    options: ["A", "B"],
    draft: null,
    askedAt,
  };
}

function answer(question: string, questionAskedAt: string): InboxEntry {
  return {
    id: `1793354400000-answer-${question}`,
    kind: "answer",
    question,
    questionAskedAt,
    answer: "A",
    attachments: [],
    at: "2026-10-30T10:00:00.000Z",
    doneAt: null,
    note: null,
  };
}

describe("transitions", () => {
  test("a clarify answer leaves the card open: no fold until a later answer closes it", () => {
    const asked = withChange(working(), (next) => {
      next.state.questions = { "acme-demo-101-1": choice("acme-demo-101") };
      next.inbox = [];
    });
    const clarified = withChange(asked, (next) => {
      next.inbox = [
        {
          id: "1793354400000-answer-clarify",
          kind: "answer",
          question: "acme-demo-101-1",
          questionAskedAt: "2026-10-30T10:00:00.000Z",
          answer: "",
          clarify: true,
          attachments: [],
          at: "2026-10-30T10:00:00.000Z",
          doneAt: null,
          note: null,
        },
      ];
    });
    const answered = withChange(clarified, (next) => {
      next.inbox.push({ ...answer("acme-demo-101-1", "2026-10-30T10:00:00.000Z"), at: "2026-10-30T10:05:00.000Z" });
    });

    expect(transitions(asked, clarified, NOW)).toEqual([]);
    expect(transitions(clarified, answered, NOW)).toContainEqual({ kind: "card-folded", questionId: "acme-demo-101-1" });
  });

  test("transitions emits nothing for the first snapshot", () => {
    expect(transitions(null, working(), NOW)).toEqual([]);
  });

  test("transitions emits nothing for an identical snapshot", () => {
    const previous = working();
    expect(transitions(previous, structuredClone(previous), NOW)).toEqual([]);
  });

  test("transitions flips a cell when its class changes", () => {
    const previous = working();
    const next = withChange(previous, (frame) => {
      const item = frame.state.items["acme-demo-102"];
      if (item) {
        item.class = "done";
      }
    });
    expect(transitions(previous, next, NOW)).toEqual([{ kind: "cell-flipped", itemId: "acme-demo-102", word: "MERGED" }]);
  });

  // Ruling 2-R24: a start that lands is a state change, so the cell flips from STARTING to WORKING.
  test("transitions flips a cell from STARTING to WORKING when its Worker's start lands", () => {
    // The engine names the machine when it sends the start, and says the start is in flight until its row shows (R14).
    const previous = withChange(working(), (frame) => {
      const item = frame.state.items["acme-demo-102"];
      if (item) {
        item.worker = { state: "working", port: 3102, host: "This machine" };
      }
      frame.itemViews = { "acme-demo-102": { batchMark: null, startInFlight: true } };
    });
    const next = withChange(previous, (frame) => {
      frame.itemViews = { "acme-demo-102": { batchMark: null, startInFlight: false } };
    });
    expect(transitions(previous, next, NOW)).toEqual([{ kind: "cell-flipped", itemId: "acme-demo-102", word: "WORKING" }]);
  });

  test("transitions keeps a cell when its shown word stays the same", () => {
    // acme-demo-105 has a working worker: the worker's word, not the class, is shown.
    const previous = working();
    const next = withChange(previous, (frame) => {
      const item = frame.state.items["acme-demo-105"];
      if (item) {
        item.class = "resume";
      }
    });
    expect(transitions(previous, next, NOW)).toEqual([]);
  });

  test("transitions enters a new question", () => {
    const previous = working();
    const next = withChange(previous, (frame) => {
      frame.state.questions["run-7"] = choice(null);
    });
    expect(transitions(previous, next, NOW)).toEqual([
      { kind: "card-entered", questionId: "run-7" },
      { kind: "questions-announced", count: 1 },
    ]);
  });

  test("transitions announces once for two new questions in one snapshot", () => {
    const previous = working();
    const next = withChange(previous, (frame) => {
      frame.state.questions["run-7"] = choice(null);
      frame.state.questions["run-8"] = choice(null);
    });
    const events = transitions(previous, next, NOW);
    expect(events.filter((event) => event.kind === "questions-announced")).toEqual([
      { kind: "questions-announced", count: 2 },
    ]);
    expect(events.filter((event) => event.kind === "card-entered")).toHaveLength(2);
  });

  test("transitions flips the cell of an item that gets its first open question", () => {
    const previous = working();
    const next = withChange(previous, (frame) => {
      frame.state.questions["acme-demo-102-1"] = choice("acme-demo-102");
    });
    expect(transitions(previous, next, NOW)).toEqual([
      { kind: "cell-flipped", itemId: "acme-demo-102", word: "QUESTION" },
      { kind: "card-entered", questionId: "acme-demo-102-1" },
      { kind: "questions-announced", count: 1 },
    ]);
  });

  test("transitions folds a question once its answer is in the inbox", () => {
    const previous = withChange(working(), (frame) => {
      frame.state.questions["acme-demo-102-1"] = choice("acme-demo-102");
    });
    const next = withChange(previous, (frame) => {
      frame.inbox.push(answer("acme-demo-102-1", "2026-10-30T10:00:00.000Z"));
    });
    expect(transitions(previous, next, NOW)).toEqual([
      { kind: "cell-flipped", itemId: "acme-demo-102", word: "TODO" },
      { kind: "card-folded", questionId: "acme-demo-102-1" },
    ]);
  });

  // Issue #30: the user sent the QA verdict; the Worker stays `blocked` until the engine relays it. The cell turns to
  // Jarvis's WORKING · RELAYING, never BLOCKED (whose arrival flashes).
  test("transitions flips a QA cell to WORKING, not BLOCKED, once its verdict is sent", () => {
    // The fixture's #105 has its QA card `acme-demo-105-1` open; its Worker's turn ended at the card.
    const previous = withChange(working(), (frame) => {
      const item = frame.state.items["acme-demo-105"];
      if (item?.worker) {
        frame.state.items["acme-demo-105"] = { ...item, worker: { ...item.worker, state: "blocked" }, next: "waits for your QA" };
      }
    });
    const next = withChange(previous, (frame) => {
      frame.inbox.push(answer("acme-demo-105-1", "2026-10-29T10:26:00Z"));
    });
    expect(transitions(previous, next, NOW)).toEqual([
      { kind: "cell-flipped", itemId: "acme-demo-105", word: "WORKING" },
      { kind: "card-folded", questionId: "acme-demo-105-1" },
    ]);
  });

  test("transitions keeps a question open when the answer is for an earlier asking", () => {
    const previous = withChange(working(), (frame) => {
      frame.state.questions["run-7"] = choice(null);
    });
    const next = withChange(previous, (frame) => {
      frame.inbox.push(answer("run-7", "2026-10-29T08:00:00.000Z"));
    });
    expect(transitions(previous, next, NOW)).toEqual([]);
  });

  test("transitions does not fold or enter a question the snapshot removed", () => {
    const previous = withChange(working(), (frame) => {
      frame.state.questions["run-7"] = choice(null);
    });
    const next = withChange(previous, (frame) => {
      delete frame.state.questions["run-7"];
    });
    expect(transitions(previous, next, NOW)).toEqual([]);
  });

  test("transitions does not enter a question that is already answered", () => {
    const previous = working();
    const next = withChange(previous, (frame) => {
      frame.state.questions["run-7"] = choice(null);
      frame.inbox.push(answer("run-7", "2026-10-30T10:00:00.000Z"));
    });
    expect(transitions(previous, next, NOW)).toEqual([]);
  });

  // Board 6.3: a batch that becomes done is told by name, once; a closed one, or one first seen done, is not.
  test("transitions says a batch is done, by name, when it becomes done", () => {
    const previous = working();
    const next = withChange(previous, (frame) => {
      frame.state.workspace.batches.run!.state = "done";
    });
    expect(transitions(previous, next, NOW)).toEqual([{ kind: "batch-done", name: "My iteration in acme/6" }]);
    expect(transitions(next, withChange(next, () => {}), NOW)).toEqual([]);
  });

  test("transitions says nothing of a batch the user closed", () => {
    const previous = working();
    const next = withChange(previous, (frame) => {
      frame.state.workspace.batches.run!.state = "closed";
    });
    expect(transitions(previous, next, NOW)).toEqual([]);
  });

  test("transitions says nothing of a batch first seen done", () => {
    const previous = withChange(working(), (frame) => {
      frame.state.workspace.batches = {};
    });
    const next = withChange(working(), (frame) => {
      frame.state.workspace.batches.run!.state = "done";
    });
    expect(transitions(previous, next, NOW)).toEqual([]);
  });
});

describe("wentOffline", () => {
  const ready: EngineStatus = { state: "ready", message: null, stderrTail: [] };
  const stopped: EngineStatus = { state: "stopped", message: "link lost", stderrTail: [] };
  const going = working();
  const closed = withChange(going, (frame) => {
    frame.state.workspace.batches.run!.state = "closed";
  });

  test("Jarvis went offline when the engine stops under a snapshot", () => {
    expect(wentOffline({ snapshot: going, engine: ready }, { snapshot: going, engine: stopped })).toEqual([{ kind: "went-offline" }]);
  });

  test("an offline HUD stays offline without a second event", () => {
    expect(wentOffline({ snapshot: going, engine: stopped }, { snapshot: going, engine: stopped })).toEqual([]);
    expect(wentOffline({ snapshot: going, engine: stopped }, { snapshot: going, engine: { ...stopped, state: "out-of-date" } })).toEqual([]);
  });

  test("a workspace that is offline when it is first seen is not news", () => {
    expect(wentOffline({ snapshot: null, engine: stopped }, { snapshot: going, engine: stopped })).toEqual([]);
  });

  // The workspace is always on: with no batch, or a closed one, the engine stopping is still news.
  test("a workspace with no live batch goes offline too", () => {
    const empty = withChange(going, (frame) => {
      frame.state.workspace.batches = {};
    });
    expect(wentOffline({ snapshot: empty, engine: ready }, { snapshot: empty, engine: stopped })).toEqual([{ kind: "went-offline" }]);
    expect(wentOffline({ snapshot: closed, engine: ready }, { snapshot: closed, engine: stopped })).toEqual([{ kind: "went-offline" }]);
  });

  test("a restarting engine is not offline", () => {
    expect(wentOffline({ snapshot: going, engine: ready }, { snapshot: going, engine: { ...ready, state: "restarting" } })).toEqual([]);
  });
});
