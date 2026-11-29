import { describe, expect, test } from "vitest";
import sample from "../../../fixtures/samples/question-report.json" with { type: "json" };
import ticked from "../../../fixtures/samples/inbox-answer-ticked.json" with { type: "json" };
import type { Item } from "../protocol/generated/Item";
import { inboxMakeIssues } from "./inboxDocs";
import { commentPreview, hasIssue, makeIssuesWords, reportAnswered, reportCard, tickedSteps, REPORT_ANSWERS } from "./reportCard";
import type { StoredQuestion } from "./types";

/** The sample: next step 0 is made (#41), step 1 is not; the report is not posted. */
const SAMPLE = { ...sample, id: "acme-demo-15-report", status: "open" } as StoredQuestion & { kind: "report" };
const FRESH = { ...SAMPLE, made: [null, null] };
const ISSUE: Pick<Item, "repo" | "n" | "title" | "url"> = { repo: "acme/demo", n: 15, title: "Why are exports slow?" };
const REQUEST: Pick<Item, "repo" | "n" | "title" | "url"> = { repo: "acme/demo", n: "req-3", title: "Why are exports slow?" };

describe("reportCard (board 5.6)", () => {
  test("the head names the Item and its flow; the title is the Item's", () => {
    const view = reportCard(FRESH, ISSUE, "Research");
    expect(view.head).toBe("REPORT · #15 · flow Research");
    expect(view.title).toBe("Why are exports slow?");
    expect(view.question).toBe("Why does the export time out?");
    expect(view.findings).toEqual(["The export reads every row before it writes one.", "The timeout is 30 s."]);
    expect(view.evidence).toEqual({ label: "Evidence", lines: ["src/export.ts:88", "npm run probe -- export: 31.2 s"] });
    expect(view.next.map((each) => each.step)).toEqual(["Stream the rows", "Raise the timeout to 60 s"]);
    expect(view.open).toEqual([0, 1]);
  });

  test("a report with no findings says so, and its evidence is what the agent checked (board 5.6's FAILS)", () => {
    const view = reportCard({ ...FRESH, findings: [] }, ISSUE, "Research");
    expect(view.findings).toEqual([]);
    expect(view.nothingFound).toBe("The agent found nothing.");
    expect(view.evidence.label).toBe("What it checked");
  });

  test("with no Item the title is the question", () => {
    expect(reportCard(FRESH, undefined, "Research").title).toBe("Why does the export time out?");
  });

  test("the text is the engine's, exactly: shown before the Yes, posted and copied (R18)", () => {
    expect(reportCard(SAMPLE, ISSUE, "Research").text).toBe(sample.text);
  });

  test("the comment's preview hides the engine's marker lines; the text itself keeps them (Ruling R28)", () => {
    const view = reportCard(SAMPLE, ISSUE, "Research");
    expect(view.preview).toBe(sample.text.replace("\n\n<!-- jarvis: research -->", ""));
    expect(view.text).toContain("<!-- jarvis: research -->");
    expect(commentPreview("A\n<!-- jarvis: research -->\nB\n  <!-- jarvis: x 1 -->  \n")).toBe("A\nB");
    expect(commentPreview("keep <!-- jarvis: inline --> words")).toBe("keep <!-- jarvis: inline --> words");
  });

  test("a made next step is its issue with its link, and no longer open (R23)", () => {
    const view = reportCard(SAMPLE, ISSUE, "Research");
    expect(view.next[0]!.made).toEqual({ number: 41, url: "https://github.com/acme/demo/issues/41" });
    expect(view.next[1]!.made).toBeNull();
    expect(view.open).toEqual([1]);
    // Only a GitHub repository's issue gets a link (as the Item's own links, review m3).
    expect(reportCard(SAMPLE, { ...ISSUE, repo: "tracker" }, "Research").next[0]!.made).toEqual({ number: 41, url: null });
    expect(reportCard({ ...SAMPLE, posted: true }, ISSUE, "Research").posted).toBe(true);
  });
});

describe("the report's answers", () => {
  test("the_report_card_ticks_next_steps_and_makes_that_many_issues", () => {
    expect([makeIssuesWords(2), makeIssuesWords(1), makeIssuesWords(0)]).toEqual(["Make 2 issues", "Make 1 issue", "Make issues"]);
    // Untouched: every open step; a kept tick of a step made since is dropped.
    expect(tickedSteps(null, [0, 1])).toEqual([0, 1]);
    expect(tickedSteps([1, 0], [1])).toEqual([1]);
    expect(tickedSteps([], [0, 1])).toEqual([]);
    // The answer is exactly `Make issues`, the steps in `ticked` from 0 (the sample `inbox-answer-ticked.json`).
    const doc = inboxMakeIssues({ id: ticked.question, kind: "report", askedAt: ticked.questionAskedAt }, [1, 0], Date.parse(ticked.at));
    expect({ answer: doc.answer, ticked: doc.ticked, question: doc.question, questionAskedAt: doc.questionAskedAt }).toEqual({
      answer: ticked.answer,
      ticked: ticked.ticked,
      question: ticked.question,
      questionAskedAt: ticked.questionAskedAt,
    });
    expect(() => inboxMakeIssues({ id: "q", kind: "report", askedAt: ticked.questionAskedAt }, [])).toThrow(RangeError);
  });

  test("post_as_a_comment_needs_an_issue_else_copy_as_text (spec §10 rule 12)", () => {
    expect(hasIssue(ISSUE)).toBe(true);
    expect(hasIssue(REQUEST)).toBe(false);
    expect(hasIssue({ ...REQUEST, url: "https://tracker.example/T-3" })).toBe(true);
    expect(reportCard(FRESH, ISSUE, "Research").share).toBe("comment");
    expect(reportCard(FRESH, REQUEST, "Research").share).toBe("copy");
    expect(reportCard(FRESH, undefined, "Research").share).toBe("copy");
    expect(Object.values(REPORT_ANSWERS)).toEqual(["Make issues", "Post as a comment", "Done"]);
  });

  test("a closed report says what the user chose in words", () => {
    expect(reportAnswered("Make issues")).toBe("You made issues of the ticked steps");
    expect(reportAnswered("Post as a comment")).toBe("You posted it as a comment");
    expect(reportAnswered("Done")).toBe("You closed it");
    expect(reportAnswered(null)).toBeNull();
  });
});
