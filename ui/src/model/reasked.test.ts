import { workspaceOfBatch } from "./liveBatch";
import { describe, expect, test } from "vitest";
import type { HudState } from "../protocol/generated/HudState";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { Question } from "../protocol/generated/Question";
import batchJson from "./liveBatch.sample.json";
import type { LiveBatch } from "./liveBatch";
import { fromStore } from "./fromStore";
import { replyIndex } from "./question";
import { questionRow } from "./questionColumn";
import { refusalText, refusedAnswers } from "./reasked";

// The engine's `asked_again` (answers.rs): the answer taken at `now` with a note, the same
// Question asked again at that `now` under the next id of its prefix, the first one kept.
const REFUSED_AT = "2026-11-12T10:02:03.456Z";
const REVIEWER: Question = {
  kind: "choice",
  item: null,
  repo: "acme/demo",
  question: "Who reviews acme/demo?",
  recommended: null,
  evidence: "No CODEOWNERS entry names a reviewer.",
  options: [],
  draft: null,
  askedAt: "2026-11-12T09:58:00.000Z",
};
const ASKED_AGAIN: Question = { ...REVIEWER, askedAt: REFUSED_AT };

function answerTo(question: string, askedAt: string, answer: string, doneAt: string | null, note: string | null, afterMs = 1000): InboxEntry {
  return {
    id: `${Date.parse(askedAt) + afterMs}-answer-${question}`,
    kind: "answer",
    question,
    questionAskedAt: askedAt,
    answer,
    attachments: [],
    at: new Date(Date.parse(askedAt) + afterMs).toISOString(),
    doneAt,
    note,
  } as InboxEntry;
}

function state(questions: Record<string, Question>): HudState {
  return { workspace: workspaceOfBatch(batchJson as LiveBatch), items: {}, questions };
}

/** The links of `questions` and `inbox` as the page reads them. */
function linksOf(questions: Record<string, Question>, inbox: InboxEntry[]) {
  return refusedAnswers(fromStore(state(questions), inbox).questions, replyIndex(inbox));
}

const REFUSED = answerTo("repo-acme-demo-1", REVIEWER.askedAt, "the front-end team", REFUSED_AT, "not a GitHub login");

describe("refusedAnswers", () => {
  test("links a flow file card asked again under its own id to the Yes the engine took superseded (Ruling R37)", () => {
    const card: Question = { kind: "flowFile", item: null, repo: "acme/demo", blob: "3f9a", changes: [], newCommands: [], leftOut: ["Spikes in the file has the id of your flow Docs only, with another kind"], first: true, askedAt: REFUSED_AT };
    const yes = answerTo("flowfile-acme--demo", "2026-11-12T09:58:00.000Z", "Use it", REFUSED_AT, "superseded");
    expect(linksOf({ "flowfile-acme--demo": card }, [yes])).toEqual(new Map([["flowfile-acme--demo", { question: "flowfile-acme--demo", answer: "Use it", note: "superseded", at: REFUSED_AT }]]));
    // A Yes to the card as it is asked now is no refusal before it.
    expect(linksOf({ "flowfile-acme--demo": card }, [answerTo("flowfile-acme--demo", REFUSED_AT, "Use it", null, null)])).toEqual(new Map());
    // Another kind's earlier answer under the same id is not linked so (it is no asking again).
    expect(linksOf({ "repo-acme-demo-1": ASKED_AGAIN }, [answerTo("repo-acme-demo-1", REVIEWER.askedAt, "x", REFUSED_AT, "superseded")])).toEqual(new Map());
  });

  test("links a Question asked again to the answer the engine did not take", () => {
    expect(linksOf({ "repo-acme-demo-1": REVIEWER, "repo-acme-demo-2": ASKED_AGAIN }, [REFUSED])).toEqual(
      new Map([
        ["repo-acme-demo-2", { question: "repo-acme-demo-1", answer: "the front-end team", note: "not a GitHub login", at: REFUSED_AT }],
      ]),
    );
  });

  test("links each step of a Question refused twice to the answer just before it", () => {
    const again = "2026-11-12T10:05:00.000Z";
    const links = linksOf(
      { "repo-acme-demo-1": REVIEWER, "repo-acme-demo-2": ASKED_AGAIN, "repo-acme-demo-3": { ...REVIEWER, askedAt: again } },
      [REFUSED, answerTo("repo-acme-demo-2", REFUSED_AT, "frontend", again, "not a GitHub login")],
    );

    expect(links.get("repo-acme-demo-2")?.answer).toBe("the front-end team");
    expect(links.get("repo-acme-demo-3")?.answer).toBe("frontend");
  });

  test("works for every kind of ask again: a gate's, a merge ask's under another id base", () => {
    const gate: Question = { kind: "confirm", item: null, question: "Start the plan?", recommended: "Yes", evidence: "The plan is ready.", options: ["Yes", "No"], draft: null, askedAt: "2026-11-12T09:00:00.000Z" };
    const merge: Question = { kind: "choice", item: "acme-demo-21", question: "Merge #32 without the approval of reviewer-b?", recommended: "Wait", evidence: "reviewer-b has not approved.", options: ["Merge now", "Wait"], draft: null, askedAt: "2026-11-12T09:00:00.000Z" };
    const links = linksOf(
      {
        "run-1": gate,
        "run-2": { ...gate, askedAt: REFUSED_AT },
        "merge-acme-demo-21-0123456789ab": merge,
        "merge-acme-demo-21-0123456789ab-2": { ...merge, askedAt: REFUSED_AT },
      },
      [
        answerTo("run-1", gate.askedAt, "maybe", REFUSED_AT, "answer Yes or No"),
        answerTo("merge-acme-demo-21-0123456789ab", merge.askedAt, "later", REFUSED_AT, "answer one of the options"),
      ],
    );

    expect(links.get("run-2")).toEqual({ question: "run-1", answer: "maybe", note: "answer Yes or No", at: REFUSED_AT });
    expect(links.get("merge-acme-demo-21-0123456789ab-2")).toEqual({
      question: "merge-acme-demo-21-0123456789ab",
      answer: "later",
      note: "answer one of the options",
      at: REFUSED_AT,
    });
  });

  test("links nothing to an answer taken with no note, or a note with no Question asked at its take", () => {
    const taken = answerTo("repo-acme-demo-1", REVIEWER.askedAt, "octocat", REFUSED_AT, null);
    expect(linksOf({ "repo-acme-demo-1": REVIEWER, "repo-acme-demo-2": ASKED_AGAIN }, [taken]).size).toBe(0);

    const later = { ...ASKED_AGAIN, askedAt: "2026-11-12T10:30:00.000Z" };
    expect(linksOf({ "repo-acme-demo-1": REVIEWER, "repo-acme-demo-2": later }, [REFUSED]).size).toBe(0);
  });

  test("links nothing to another Question asked in the same commit", () => {
    const other: Question = { ...ASKED_AGAIN, question: "Who reviews acme/other?", repo: "acme/other" };

    expect(linksOf({ "repo-acme-demo-1": REVIEWER, "repo-acme-other-1": other }, [REFUSED]).size).toBe(0);
  });

  test("links nothing to the same words about another Item or repository asked in the same commit", () => {
    const route: Question = { kind: "choice", item: "acme-demo-21", question: "How does the design come?", recommended: null, evidence: "A design is needed.", options: [], draft: null, askedAt: "2026-11-12T09:00:00.000Z" };
    const onAnother: Question = { ...route, item: "acme-demo-22", askedAt: REFUSED_AT };
    const inAnother: Question = { ...ASKED_AGAIN, repo: "acme/other" };

    expect(
      linksOf({ "design-acme-demo-21-1": route, "design-acme-demo-22-1": onAnother }, [
        answerTo("design-acme-demo-21-1", route.askedAt, "later", REFUSED_AT, "answer with the design's URL"),
      ]).size,
    ).toBe(0);
    expect(linksOf({ "repo-acme-demo-1": REVIEWER, "repo-acme-other-1": inAnother }, [REFUSED]).size).toBe(0);
  });

  test("keeps the link when a second device's answer to the refused Question came after it, taken superseded", () => {
    const second = answerTo("repo-acme-demo-1", REVIEWER.askedAt, "frontend", "2026-11-12T10:03:00.000Z", "superseded", 2000);
    const inputs = fromStore(state({ "repo-acme-demo-1": REVIEWER, "repo-acme-demo-2": ASKED_AGAIN }), [REFUSED, second]);

    expect(refusedAnswers(inputs.questions, replyIndex([REFUSED, second])).get("repo-acme-demo-2")).toEqual({
      question: "repo-acme-demo-1",
      answer: "the front-end team",
      note: "not a GitHub login",
      at: REFUSED_AT,
    });
    // The refused row reads the refusal, not the newest reply's note.
    const refused = inputs.questions.find(({ id }) => id === "repo-acme-demo-1");
    expect(refused?.askedAgain).toEqual({ question: "repo-acme-demo-2", note: "not a GitHub login", at: REFUSED_AT });
    expect(refused && questionRow(refused).relay).toMatch(/^Not taken \d\d:\d\d: not a GitHub login$/);
  });

  test("hands the link to the Questions fromStore gives the page, both ways", () => {
    const inputs = fromStore(state({ "repo-acme-demo-1": REVIEWER, "repo-acme-demo-2": ASKED_AGAIN }), [REFUSED]);
    const [first, second] = ["repo-acme-demo-1", "repo-acme-demo-2"].map((id) => inputs.questions.find((question) => question.id === id));

    expect(second?.refusedBefore).toEqual({ question: "repo-acme-demo-1", answer: "the front-end team", note: "not a GitHub login", at: REFUSED_AT });
    expect(first?.askedAgain).toEqual({ question: "repo-acme-demo-2", note: "not a GitHub login", at: REFUSED_AT });
    expect(first?.refusedBefore).toBeUndefined();
    expect(second?.askedAgain).toBeUndefined();
  });
});

describe("refusalText", () => {
  test("names the refused answer and the engine's reason", () => {
    expect(refusalText({ answer: "the front-end team", note: "not a GitHub login" })).toBe(
      'Your answer "the front-end team" was not taken: not a GitHub login',
    );
  });

  test("quotes only the answer's first line, cut at 120 characters", () => {
    const long = "x".repeat(130);
    expect(refusalText({ answer: long, note: "not a GitHub login" })).toBe(`Your answer "${"x".repeat(120)}…" was not taken: not a GitHub login`);
    expect(refusalText({ answer: "  first line  \nsecond line", note: "answer Yes or No" })).toBe('Your answer "first line…" was not taken: answer Yes or No');
    expect(refusalText({ answer: "y".repeat(120), note: "n" })).toBe(`Your answer "${"y".repeat(120)}" was not taken: n`);
  });

  test("cuts by characters, never inside an emoji", () => {
    // 119 letters then emoji: the 120th character is an emoji whose two UTF-16 units straddle unit 120.
    const answer = `${"x".repeat(119)}${"😀".repeat(3)}`;
    expect(refusalText({ answer, note: "n" })).toBe(`Your answer "${"x".repeat(119)}😀…" was not taken: n`);
    expect(refusalText({ answer: "😀".repeat(120), note: "n" })).toBe(`Your answer "${"😀".repeat(120)}" was not taken: n`);
  });
});

describe("questionRow of a refused answer", () => {
  test("says the answer was not taken, and why, where a taken one says it was sent", () => {
    const inputs = fromStore(state({ "repo-acme-demo-1": REVIEWER, "repo-acme-demo-2": ASKED_AGAIN }), [REFUSED]);
    const refused = inputs.questions.find(({ id }) => id === "repo-acme-demo-1");
    if (!refused) {
      throw new Error("no refused Question");
    }

    expect(questionRow(refused).relay).toMatch(/^Not taken \d\d:\d\d: not a GitHub login$/);
  });
});
