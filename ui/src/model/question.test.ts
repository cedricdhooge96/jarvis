import { workspaceOfBatch } from "./liveBatch";
import { describe, expect, test } from "vitest";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { Question } from "../protocol/generated/Question";
import type { SnapshotFrame } from "../protocol/generated/SnapshotFrame";
import questionQaJson from "../../../fixtures/samples/question-qa.json";
import { byTime, openQuestions, relayingInFrame, relayingItems, replyIndex, replyTo, unseenIds } from "./question";
import { defaultMyDefaults } from "../transport/fixtureViews";

const ASKED = "2026-10-30T10:00:00.000Z";

const question: Question = {
  kind: "confirm",
  item: null,
  question: "Merge it?",
  recommended: "yes",
  evidence: "",
  options: ["yes", "no"],
  draft: null,
  askedAt: ASKED,
};

function frame(questions: Record<string, Question>, inbox: InboxEntry[] = []): SnapshotFrame {
  return { rev: 1, engineVersion: "0.4.0", state: { workspace: workspaceOfBatch(null), items: {}, questions }, inbox, hosts: [], hostCandidates: [], github: { state: "ok" }, gateway: { enabled: false, port: 18765, listening: false, error: null, pairByItself: true, devicesChangeWhatRuns: false, changes: [], channel: "loopback", tailscale: { state: { kind: "missing" }, dnsName: null, login: null, tagged: false, serve: { kind: "off" } }, asks: [], devices: [] }, classes: { c1: "haiku", c2: "sonnet", c3: "opus", c4: "fable" }, flows: {}, myDefaults: defaultMyDefaults(), repos: [], strips: {}, itemViews: {}, batchViews: {}, reports: {}, holds: [] };
}

const reply = { at: ASKED, doneAt: null, note: null };

describe("openQuestions", () => {
  test("a question with no reply is open, with its own item", () => {
    const open = openQuestions(frame({ "acme-demo-101-1": { ...question, item: "acme-demo-101" } }));
    expect([...open]).toEqual([["acme-demo-101-1", { kind: "confirm", item: "acme-demo-101" }]]);
  });

  test("an answer, a dismiss or an approval for the same asking closes it", () => {
    for (const closing of [
      { id: "a", kind: "answer", question: "q", questionAskedAt: ASKED, answer: "yes", attachments: [], ...reply },
      { id: "d", kind: "dismiss", question: "q", questionAskedAt: ASKED, ...reply },
      { id: "p", kind: "approval", question: "q", questionAskedAt: ASKED, decision: "allow", ...reply },
    ] satisfies InboxEntry[]) {
      expect(openQuestions(frame({ q: question }, [closing])).size, closing.kind).toBe(0);
    }
  });

  test("a reply to an earlier asking under the same id leaves it open", () => {
    const old: InboxEntry = { id: "d", kind: "dismiss", question: "q", questionAskedAt: "2026-10-01T00:00:00Z", ...reply };
    expect(openQuestions(frame({ q: question }, [old])).size).toBe(1);
  });

  test("a request's question belongs to the item the request became", () => {
    const request: InboxEntry = {
      id: "r",
      kind: "request",
      type: "text",
      repo: null,
      text: "Add a column",
      attachments: [],
      item: "acme-demo-120",
      question: "run-3",
      ...reply,
    };
    expect(openQuestions(frame({ "run-3": question }, [request])).get("run-3")?.item).toBe("acme-demo-120");
  });
});

describe("replyTo", () => {
  const closing = (id: string, at: string, questionAskedAt: string): InboxEntry => ({
    id,
    kind: "dismiss",
    question: "q",
    questionAskedAt,
    ...reply,
    at,
  });

  test("is the newest reply that names the asking, whatever the order of the inbox", () => {
    const inbox = [closing("2", "2026-10-30T10:02:00Z", ASKED), closing("1", "2026-10-30T10:01:00Z", ASKED)];

    expect(replyTo(replyIndex(inbox), "q", ASKED)?.id).toBe("2");
  });

  test("is null for an asking no reply names", () => {
    expect(replyTo(replyIndex([closing("1", ASKED, "2026-10-01T00:00:00Z")]), "q", ASKED)).toBeNull();
  });
});

describe("byTime", () => {
  test("breaks a tie on at by the id's code units, as the engine's byte order does", () => {
    const at = "2026-10-30T10:00:00.000Z";
    const docs = [
      { at, id: "1793354400000-answer-a" },
      { at, id: "1793354400000-answer-B" },
      { at: "2026-10-30T09:00:00.000Z", id: "1793350800000-answer-z" },
    ];

    expect(docs.toSorted(byTime).map(({ id }) => id)).toEqual(["1793350800000-answer-z", "1793354400000-answer-B", "1793354400000-answer-a"]);
  });
});

describe("unseenIds", () => {
  test("gives the ids the seen set does not hold, and none on the first snapshot", () => {
    expect(unseenIds(new Set(["a"]), ["a", "b"])).toEqual(["b"]);
    expect(unseenIds(null, ["a", "b"])).toEqual([]);
  });
});

/*
 * Issue #30: the user sent the QA verdict, and the engine has not yet relayed it to the Worker (the answer doc is not
 * taken: no `doneAt`). Jarvis acts then, so the cell reads WORKING · RELAYING, not BLOCKED (`cellState`).
 */
describe("relayingItems", () => {
  const qa = { kind: "qa" as const, item: "acme-demo-101" as const };

  test("an answered QA card whose answer Jarvis has not relayed yet relays for its Item", () => {
    expect(relayingItems([{ ...qa, status: "answered", relayedAt: null }])).toEqual(new Set(["acme-demo-101"]));
  });

  test("a relayed answer, an open or waiting card, a dismissed card and another kind of card relay nothing", () => {
    expect(relayingItems([{ ...qa, status: "answered", relayedAt: ASKED }])).toEqual(new Set());
    expect(relayingItems([{ ...qa, status: "open", relayedAt: null }])).toEqual(new Set());
    expect(relayingItems([{ ...qa, status: "waiting", relayedAt: null }])).toEqual(new Set());
    expect(relayingItems([{ ...qa, status: "dismissed", relayedAt: null }])).toEqual(new Set());
    expect(relayingItems([{ ...qa, kind: "choice", status: "answered", relayedAt: null }])).toEqual(new Set());
    expect(relayingItems([{ ...qa, item: null, status: "answered", relayedAt: null }])).toEqual(new Set());
  });
});

/*
 * Issue #143: the user answered a Worker's own question (a `text` or `choice` it asked, or its input wait) and the
 * engine has not relayed the answer yet: the same wait as a QA verdict's, WORKING · RELAYING, not a block at some step.
 */
describe("relayingItems of a Worker's question", () => {
  const asked = { item: "acme-demo-101" as const, status: "answered" as const, relayedAt: null, evidence: "asked by worker gh-101" };

  test("an answered Worker question that is not relayed yet relays for its Item", () => {
    expect(relayingItems([{ ...asked, kind: "text" }])).toEqual(new Set(["acme-demo-101"]));
    expect(relayingItems([{ ...asked, kind: "choice", evidence: "asked by worker gh-101. Checked: the footer" }])).toEqual(new Set(["acme-demo-101"]));
    expect(relayingItems([{ ...asked, kind: "text", evidence: "The agent waits for input. It said: Which one?" }])).toEqual(new Set(["acme-demo-101"]));
  });

  test("a relayed answer, an open card, a dismissed card and a question no Worker asked relay nothing", () => {
    expect(relayingItems([{ ...asked, kind: "text", relayedAt: ASKED }])).toEqual(new Set());
    expect(relayingItems([{ ...asked, kind: "text", status: "open" }])).toEqual(new Set());
    expect(relayingItems([{ ...asked, kind: "text", status: "dismissed" }])).toEqual(new Set());
    expect(relayingItems([{ ...asked, kind: "text", evidence: "which repository?" }])).toEqual(new Set());
    expect(relayingItems([{ ...asked, kind: "text", item: null }])).toEqual(new Set());
  });
});

describe("relayingInFrame", () => {
  const qaCard = { ...(questionQaJson as Question), item: "acme-demo-101", askedAt: ASKED } as Question;
  const verdict = (doneAt: string | null, more: object = {}): InboxEntry =>
    ({ id: "1793354400000-answer", kind: "answer", question: "acme-demo-101-qa-1", questionAskedAt: ASKED, answer: "QA1 PASS", attachments: [], ...reply, doneAt, ...more }) as InboxEntry;

  test("reads the same rule off a snapshot: the answer in the inbox, not taken yet", () => {
    expect(relayingInFrame(frame({ "acme-demo-101-qa-1": qaCard }, [verdict(null)]))).toEqual(new Set(["acme-demo-101"]));
  });

  test("no answer, a taken answer, a clarify answer and a dismiss relay nothing", () => {
    expect(relayingInFrame(frame({ "acme-demo-101-qa-1": qaCard }))).toEqual(new Set());
    expect(relayingInFrame(frame({ "acme-demo-101-qa-1": qaCard }, [verdict(ASKED)]))).toEqual(new Set());
    expect(relayingInFrame(frame({ "acme-demo-101-qa-1": qaCard }, [verdict(null, { clarify: true })]))).toEqual(new Set());
    const dismiss = { id: "1793354400000-dismiss", kind: "dismiss", question: "acme-demo-101-qa-1", questionAskedAt: ASKED, ...reply } as InboxEntry;
    expect(relayingInFrame(frame({ "acme-demo-101-qa-1": qaCard }, [dismiss]))).toEqual(new Set());
  });
});

// The Review desk (Task 11's carry): a `reviewAnswer` closes its Review card, so the card shows as answered.
describe("a Review card's answer", () => {
  test("a reviewAnswer for the same asking closes it", () => {
    const answer: InboxEntry = { id: "r", kind: "reviewAnswer", question: "q", questionAskedAt: ASKED, answer: "approve", body: null, threads: [], ...reply };
    expect(openQuestions(frame({ q: question }, [answer])).size).toBe(0);
    expect(replyTo(replyIndex([answer]), "q", ASKED)?.id).toBe("r");
  });
});
