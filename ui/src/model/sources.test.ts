import { describe, expect, test } from "vitest";
import type { Source } from "../protocol/generated/Source";
import type { Batch } from "../protocol/generated/Batch";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import { MY_ITERATION, SOURCE_CARDS, assigneeWords, namesAnAssignee, parseSource, reviewsBatchOpen, reviewsPreviewOf, sourceAssignees, sourceCards, sourceName } from "./sources";

describe("parseSource", () => {
  test("reads each card's own field", () => {
    expect(parseSource("acme/6", "iteration").source).toEqual({ type: "iteration", project: "acme/6", query: MY_ITERATION });
    expect(parseSource("acme/demo#40", "epic").source).toEqual({ type: "epic", ref: "acme/demo#40" });
    expect(parseSource("label:bug in acme/demo", "label").source).toEqual({ type: "label", repo: "acme/demo", label: "bug" });
    expect(parseSource('milestone "v2.0" in acme/demo', "label").source).toEqual({ type: "label", repo: "acme/demo", milestone: "v2.0" });
    expect(parseSource("acme/demo#4 #7 other/sdk#12", "list").source).toEqual({ type: "list", refs: ["acme/demo#4", "acme/demo#7", "other/sdk#12"] });
    expect(parseSource("acme/6 view 3 label:bug", "view").source).toEqual({ type: "view", project: "acme/6", view: 3, query: "label:bug assignee:@me" });
  });

  test("takes a keyword on any card, and it wins over the card", () => {
    expect(parseSource("epic acme/demo#40", "list").source).toEqual({ type: "epic", ref: "acme/demo#40" });
    expect(parseSource("my iteration acme/6", "epic").source).toEqual({ type: "iteration", project: "acme/6", query: MY_ITERATION });
    // A bare board is my iteration on any card but the view card; words after it are its filter.
    expect(parseSource("acme/6", "epic").source).toEqual({ type: "iteration", project: "acme/6", query: MY_ITERATION });
    expect(parseSource("https://github.com/orgs/acme/projects/6", "list").source).toEqual({ type: "iteration", project: "acme/6", query: MY_ITERATION });
    expect(parseSource("acme/6 assignee:@me", "iteration").source).toEqual({ type: "iteration", project: "acme/6", query: "assignee:@me" });
    expect(parseSource("label:bug in acme/demo", "epic").source?.type).toBe("label");
    expect(parseSource('acme/demo label:"good first issue"', "list").source).toEqual({ type: "label", repo: "acme/demo", label: "good first issue" });
  });

  test("reads a pasted GitHub link", () => {
    expect(parseSource("https://github.com/acme/demo/issues/40", "epic").source).toEqual({ type: "epic", ref: "acme/demo#40" });
    expect(parseSource("https://github.com/acme/demo/issues/40", "list").source).toEqual({ type: "list", refs: ["acme/demo#40"] });
    expect(parseSource("https://github.com/orgs/acme/projects/6/views/3?filterQuery=label%3Abug", "view").source).toEqual({
      type: "view",
      project: "acme/6",
      view: 3,
      query: "label:bug assignee:@me",
    });
    expect(parseSource("https://github.com/orgs/acme/projects/6", "iteration").source).toEqual({ type: "iteration", project: "acme/6", query: MY_ITERATION });
    expect(parseSource("https://github.com/acme/demo/issues?q=is%3Aopen+label%3Abug", "label").source).toEqual({
      type: "label",
      repo: "acme/demo",
      search: "is:open label:bug",
    });
    expect(parseSource("https://github.com/acme/demo/issues/4 https://github.com/acme/demo/issues/7", "epic").source).toEqual({
      type: "list",
      refs: ["acme/demo#4", "acme/demo#7"],
    });
  });

  test("a line that names no source says what Jarvis read and what it needs", () => {
    expect(parseSource("", "epic")).toEqual({ source: null, error: null });
    expect(parseSource("acme/demo", "label").error).toBe('Not a source: acme/demo. Add label:… or milestone "…" to the repository.');
    expect(parseSource("acme/demo", "epic").error).toBe("Not a source: acme/demo. Add the issue number: owner/repo#n.");
    expect(parseSource("label:bug", "label").error).toBe("Not a source: label:bug. Name the repository: … in owner/repo.");
    expect(parseSource("epic acme/demo#1 #2", "epic").error).toBe("Not a source: epic acme/demo#1 #2. An epic is one issue: owner/repo#n.");
    expect(parseSource("acme/6", "view").error).toBe("Not a source: acme/6. Add the view: owner/number view n.");
    expect(parseSource("make it faster", "list").error).toBe("Not a source: make it faster. Give an issue, an epic, a board link or a label.");
  });

  // Issue #12: a view takes every assignee's issues unless Jarvis adds `assignee:@me` to its filter.
  test("the Board view card adds assignee:@me unless only mine is off or the filter names an assignee", () => {
    expect(parseSource("acme/6 view 2", "view").source).toEqual({ type: "view", project: "acme/6", view: 2, query: "assignee:@me" });
    expect(parseSource("acme/6 view 2", "view", false).source).toEqual({ type: "view", project: "acme/6", view: 2 });
    expect(parseSource("acme/6 view 2 label:bug", "view", false).source).toEqual({ type: "view", project: "acme/6", view: 2, query: "label:bug" });
    expect(parseSource("acme/6 view 2 assignee:ann", "view").source).toEqual({ type: "view", project: "acme/6", view: 2, query: "assignee:ann" });
    expect(parseSource("https://github.com/orgs/acme/projects/6/views/2", "view").source).toEqual({ type: "view", project: "acme/6", view: 2, query: "assignee:@me" });
    expect(parseSource("https://github.com/orgs/acme/projects/6/views/2?filterQuery=no%3Aassignee", "view").source).toEqual({ type: "view", project: "acme/6", view: 2, query: "no:assignee" });
    // A view typed on another card is the Board view card's: its choice applies.
    expect(parseSource("acme/6 view 2", "epic").source).toEqual({ type: "view", project: "acme/6", view: 2, query: "assignee:@me" });
  });

  // Issue #12: my iteration keeps assignee:@me, over a view too, unless its filter names an assignee.
  test("the My iteration card keeps assignee:@me over a view and a filter", () => {
    expect(parseSource("acme/6 view 2", "iteration").source).toEqual({ type: "iteration", project: "acme/6", view: 2, query: MY_ITERATION });
    expect(parseSource("https://github.com/orgs/acme/projects/6/views/2", "iteration").source).toEqual({ type: "iteration", project: "acme/6", view: 2, query: MY_ITERATION });
    expect(parseSource("https://github.com/orgs/acme/projects/6/views/3?filterQuery=label%3Abug", "iteration").source).toEqual({
      type: "iteration",
      project: "acme/6",
      view: 3,
      query: "label:bug assignee:@me",
    });
    expect(parseSource("https://github.com/orgs/acme/projects/6?filterQuery=label%3Abug", "iteration").source).toEqual({ type: "iteration", project: "acme/6", query: "label:bug assignee:@me" });
    expect(parseSource("https://github.com/orgs/acme/projects/6?filterQuery=assignee%3Abob", "iteration").source).toEqual({ type: "iteration", project: "acme/6", query: "assignee:bob" });
    expect(parseSource("acme/6 status:Todo", "iteration").source).toEqual({ type: "iteration", project: "acme/6", query: "status:Todo assignee:@me" });
    expect(parseSource("acme/6 view 2", "iteration", false).source).toEqual({ type: "iteration", project: "acme/6", view: 2, query: MY_ITERATION });
  });

  test("a number loses its leading zeros", () => {
    expect(parseSource("acme/6 view 03 label:bug", "view").source).toEqual({ type: "view", project: "acme/6", view: 3, query: "label:bug assignee:@me" });
    expect(parseSource("https://github.com/orgs/acme/projects/6/views/03", "view").source).toEqual({ type: "view", project: "acme/6", view: 3, query: "assignee:@me" });
    expect(parseSource("acme/demo#007", "list").source).toEqual({ type: "list", refs: ["acme/demo#7"] });
  });
});

describe("sourceName", () => {
  test("names a batch after its source in a few words, as board 4.3's epic #40", () => {
    const cases: [Source, string][] = [
      [{ type: "iteration", project: "acme/6", query: MY_ITERATION }, "my iteration"],
      [{ type: "iteration", project: "acme/6", query: "label:bug" }, "board acme/6 · all assignees"],
      [{ type: "iteration", project: "acme/6", query: "label:bug assignee:@me" }, "board acme/6 · assigned to me"],
      [{ type: "iteration", project: "acme/6", view: 2, query: MY_ITERATION }, "my iteration · view 2"],
      [{ type: "epic", ref: "acme/demo#40" }, "epic #40"],
      [{ type: "label", repo: "acme/demo", label: "bug" }, "label bug"],
      [{ type: "label", repo: "acme/demo", milestone: "v2" }, "milestone v2"],
      [{ type: "label", repo: "acme/demo", search: "export" }, '"export"'],
      [{ type: "view", project: "acme/6", view: 3 }, "view 3 · all assignees"],
      [{ type: "view", project: "acme/6", view: 3, query: "assignee:@me" }, "view 3 · assigned to me"],
      [{ type: "list", refs: ["acme/demo#4"] }, "issue #4"],
      [{ type: "list", refs: ["acme/demo#4", "acme/demo#7"] }, "2 issues"],
      // Board R.1: the Reviews batch's name, as the engine's `Source::label` names it.
      [{ type: "reviews" }, "Reviews"],
    ];
    for (const [source, name] of cases) {
      expect(sourceName(source)).toBe(name);
    }
  });
});

// Issue #12: the words of whom a board filter takes Items of, as the engine's `board::assignee_words` says them.
describe("assigneeWords", () => {
  test("reads the filter's assignee qualifiers, a quoted value none", () => {
    const cases: [string | undefined, string][] = [
      [undefined, "all assignees"],
      ["", "all assignees"],
      ["iteration:@current", "all assignees"],
      [MY_ITERATION, "assigned to me"],
      ["assignee:ann,@me label:bug", "assigned to ann, me"],
      ["assignee:ann assignee:bob", "assigned to ann, bob"],
      ["no:assignee", "no assignee"],
      ["-assignee:ann,bob", "not assigned to ann, bob"],
      ['label:"assignee:ann"', "all assignees"],
    ];
    for (const [filter, words] of cases) {
      expect(assigneeWords(filter)).toBe(words);
    }
  });

  test("a filter names an assignee by any assignee qualifier", () => {
    expect(["assignee:@me", "label:bug -assignee:ann", "no:assignee", "has:assignee"].map(namesAnAssignee)).toEqual([true, true, true, true]);
    expect(["label:bug", 'label:"assignee:ann"', ""].map(namesAnAssignee)).toEqual([false, false, false]);
  });

  test("a board source says whose Items it takes; another source says nothing", () => {
    expect(sourceAssignees({ type: "view", project: "acme/6", view: 2 })).toBe("all assignees");
    expect(sourceAssignees({ type: "iteration", project: "acme/6", query: MY_ITERATION })).toBe("assigned to me");
    expect(sourceAssignees({ type: "epic", ref: "acme/demo#40" })).toBeNull();
  });
});

describe("SOURCE_CARDS", () => {
  test("are board 4.3's five and board R.1's sixth, in their order and words, one per source kind", () => {
    expect(SOURCE_CARDS.map(({ kind, title, detail }) => [kind, title, detail])).toEqual([
      ["iteration", "My iteration", "A board iteration, assigned to me"],
      ["epic", "Epic, start to end", "Every sub-issue; the epic closes last"],
      ["label", "Label or milestone", "Open issues with a label or milestone"],
      ["view", "Board view", "A saved view, with a filter"],
      ["list", "Hand-picked", "A list of issues"],
      ["reviews", "PRs that request my review", "Open PRs that ask you or your teams for a review"],
    ]);
    expect(SOURCE_CARDS.find((card) => card.kind === "epic")).toMatchObject({ field: "Epic", placeholder: "acme/demo#40 or a link" });
  });
});

const reviewsBatch = (state: Batch["state"]): Batch =>
  ({ id: "b7", name: "Reviews", mark: "R", source: { type: "reviews" }, iteration: null, state, newItems: "ask", repos: [], beganAt: 0 }) as Batch;

const newReviewsDoc = (doneAt: string | null): InboxEntry =>
  ({ id: "1-newBatch-a", kind: "newBatch", source: { type: "reviews" }, name: "Reviews", newItems: "ask", at: "2026-12-14T09:00:00Z", doneAt, note: null }) as InboxEntry;

describe("the Reviews source card (board R.1)", () => {
  test("the New batch lists PRs that request my review", () => {
    const cards = sourceCards(false);

    expect(cards.map(({ kind }) => kind)).toEqual(["iteration", "epic", "label", "view", "list", "reviews"]);
    // The search is the user's own review requests: the card asks for no line.
    expect(cards.at(-1)).toMatchObject({ kind: "reviews", field: null });
  });

  test("the source card is gone while a Reviews batch is open", () => {
    expect(sourceCards(true).map(({ kind }) => kind)).toEqual(["iteration", "epic", "label", "view", "list"]);
    // One open Reviews batch at a time, as the engine's `reviews_batch_refusal` counts it: a booting or open batch,
    // or a `newBatch` doc of the source the engine has not taken yet.
    expect(reviewsBatchOpen({ b7: reviewsBatch("open") }, [])).toBe(true);
    expect(reviewsBatchOpen({ b7: reviewsBatch("booting") }, [])).toBe(true);
    expect(reviewsBatchOpen({}, [newReviewsDoc(null)])).toBe(true);
    expect(reviewsBatchOpen({ b7: reviewsBatch("closed") }, [newReviewsDoc("2026-12-14T09:00:01Z")])).toBe(false);
    expect(reviewsBatchOpen({ b7: reviewsBatch("done") }, [])).toBe(false);
  });
});

describe("the Reviews preview (board R.1)", () => {
  const row = (repo: string, number: number, author: string) => ({ repo, number, title: `Change ${number}`, author });

  test("lists the first PRs by repository and number, counts the rest, the repositories and the drafts", () => {
    const preview = reviewsPreviewOf({
      understood: "27 PRs request your review",
      count: 27,
      repo: null,
      error: null,
      repos: 4,
      drafts: 2,
      rows: [row("acme/api", 482, "dependabot[bot]"), row("acme/web-app", 415, "teammate-a")],
    });

    expect(preview).toEqual({
      line: "27 PRs request your review, in 4 repositories",
      rows: [
        { key: "acme/api#482", pr: "api #482", title: "Change 482", author: "dependabot" },
        { key: "acme/web-app#415", pr: "web-app #415", title: "Change 415", author: "teammate-a" },
      ],
      more: "+ 25 more. 2 draft PRs get no row until they are marked ready.",
    });
  });

  test("a phone lists fewer PRs, as board R.1's phone does, and counts the rest", () => {
    const preview = { understood: "27 PRs request your review", count: 27, repo: null, error: null, repos: 4, drafts: 2, rows: [1, 2, 3, 4, 5].map((n) => row("acme/api", n, "teammate-a")) };

    const shown = reviewsPreviewOf(preview, 3);

    expect(shown?.rows.map((each) => each.pr)).toEqual(["api #1", "api #2", "api #3"]);
    expect(shown?.more).toBe("+ 24 more. 2 draft PRs get no row until they are marked ready.");
  });

  test("one repository, no more and one draft read in the singular; none says nothing more", () => {
    const one = { understood: "1 PR requests your review", count: 1, repo: null, error: null, repos: 1, drafts: 1, rows: [row("acme/api", 1, "teammate-a")] };
    expect(reviewsPreviewOf(one)).toMatchObject({ line: "1 PR requests your review, in 1 repository", more: "1 draft PR gets no row until it is marked ready." });
    expect(reviewsPreviewOf({ ...one, drafts: 0 })?.more).toBeNull();
    // Another source's preview has no rows: no Reviews preview.
    expect(reviewsPreviewOf({ understood: "epic #40", count: 9, repo: "acme/demo", error: null })).toBeNull();
  });
});
