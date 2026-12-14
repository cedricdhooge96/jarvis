import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../index.css";
import type { StoredQuestion } from "../model/types";
import type { QuestionId } from "../protocol/generated/QuestionId";
import { atWindow, DESKTOP_WINDOW, PHONE_WINDOW, renderQuestionCard, storedItem, unmountAll } from "./test-support";

afterEach(unmountAll);

const NOW = Date.parse("2026-10-30T10:00:00.000Z");
const HEAD = "9b2e4c1d7a3f9b2e4c1d7a3f9b2e4c1d7a3f9b2e";
const ITEM = storedItem("acme-engine-core-324", { repo: "acme/engine-core", n: 324, title: "Add a timeout to the example runner", class: "in-review", worker: null, pr: null });

/** Board R.5's card of engine-core #324: a teammate's PR, the read proposing Approve with a draft for a change request. */
const question = (more: Partial<StoredQuestion> = {}): StoredQuestion =>
  ({
    id: "review-acme-engine-core-324-9b2e4c1d7a3f" as QuestionId,
    kind: "review",
    item: "acme-engine-core-324",
    repo: "acme/engine-core",
    head: HEAD,
    author: "teammate-a",
    size: { files: 4, additions: 64, deletions: 8 },
    checks: { pass: 6, fail: 0, pending: 0, skipping: 0, cancel: 0 },
    read: {
      head: HEAD,
      summary: "Adds a timeout option. The default keeps today's behaviour.",
      risk: "low",
      proposed: "approve",
      draft: "Please stop the child process when the timeout ends, and add a test for the timeout path.",
      at: "2026-10-30T09:50:00.000Z",
    },
    answers: ["approve", "requestChanges", "comment"],
    proposed: "approve",
    askedAt: "2026-10-30T09:55:00.000Z",
    status: "open",
    ...more,
  }) as StoredQuestion;

test("request changes opens the text field with the read's draft", async () => {
  await atWindow(DESKTOP_WINDOW, async () => {
    const { card, docs } = renderQuestionCard(question(), ITEM, NOW);
    expect(within(card).queryByRole("textbox")).toBeNull();
    fireEvent.click(within(card).getByRole("button", { name: "Request changes" }));
    const field = within(card).getByRole("textbox", { name: /Request changes/ });
    expect(field).toHaveProperty("value", "Please stop the child process when the timeout ends, and add a test for the timeout path.");
    // Nothing goes out before the send.
    expect(docs).toEqual([]);
    fireEvent.change(field, { target: { value: "Please add a test." } });
    fireEvent.click(within(card).getByRole("button", { name: "Send request changes" }));
    await waitFor(() => expect(docs).toHaveLength(1));
    expect(docs[0]).toMatchObject({ kind: "reviewAnswer", question: "review-acme-engine-core-324-9b2e4c1d7a3f", answer: "requestChanges", body: "Please add a test.", threads: [] });
  });
});

test("approve sends at once, with no text", async () => {
  await atWindow(DESKTOP_WINDOW, async () => {
    const { card, docs } = renderQuestionCard(question(), ITEM, NOW);
    const approve = within(card).getByRole("button", { name: "Approve" });
    expect(approve.dataset).toMatchObject({ action: "answer", question: "review-acme-engine-core-324-9b2e4c1d7a3f", option: "0" });
    fireEvent.click(approve);
    await waitFor(() => expect(docs).toHaveLength(1));
    expect(docs[0]).toMatchObject({ kind: "reviewAnswer", answer: "approve", body: null, threads: [] });
  });
});

test("cancel closes the text field and sends nothing", async () => {
  await atWindow(DESKTOP_WINDOW, async () => {
    const { card, docs } = renderQuestionCard(question(), ITEM, NOW);
    fireEvent.click(within(card).getByRole("button", { name: "Comment" }));
    fireEvent.click(within(card).getByRole("button", { name: "Cancel" }));
    expect(within(card).queryByRole("textbox")).toBeNull();
    expect(docs).toEqual([]);
  });
});

test("skip for now sends nothing", async () => {
  await atWindow(DESKTOP_WINDOW, async () => {
    let skipped = 0;
    const { card, docs } = renderQuestionCard(question(), ITEM, NOW, { queue: { items: 20, onSkip: () => (skipped += 1) } });
    fireEvent.click(within(card).getByRole("button", { name: "Skip for now" }));
    expect(skipped).toBe(1);
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(docs).toEqual([]);
  });
});

test("skip sends the skip command", async () => {
  await atWindow(DESKTOP_WINDOW, async () => {
    const { card, docs } = renderQuestionCard(question(), ITEM, NOW);
    expect(within(card).getByText("Skip ends the item. It writes nothing to GitHub.")).toBeTruthy();
    fireEvent.click(within(card).getByRole("button", { name: "Skip: ends the item, writes nothing" }));
    await waitFor(() => expect(docs).toHaveLength(1));
    expect(docs[0]).toMatchObject({ kind: "command", type: "skip", item: "acme-engine-core-324" });
  });
});

test("the links: see the diff, open the PR, and the deep review drawn", async () => {
  await atWindow(DESKTOP_WINDOW, () => {
    const { card } = renderQuestionCard(question(), ITEM, NOW);
    expect(within(card).getByRole("link", { name: "See the diff" }).getAttribute("href")).toBe("https://github.com/acme/engine-core/pull/324/files");
    expect(within(card).getByRole("link", { name: "Open the PR" }).getAttribute("href")).toBe("https://github.com/acme/engine-core/pull/324");
    expect(within(card).getByRole("button", { name: "Deep review" })).toBeTruthy();
  });
});

test("the phone shows more answers", async () => {
  await atWindow(PHONE_WINDOW, async () => {
    const { card, docs } = renderQuestionCard(question(), ITEM, NOW);
    const answers = () => within(card).queryAllByRole("button", { name: /^(Approve|Request changes|Comment)$/ }).map((button) => button.textContent);
    expect(answers()).toEqual(["Approve"]);
    expect(within(card).queryByRole("link", { name: "Open the PR" })).toBeNull();
    // Board R.5's phone card: no files count and no skip line.
    expect(within(card).getByText(/teammate-a · \+64 −8 ·/).textContent).not.toContain("files");
    expect(within(card).queryByText("Skip ends the item. It writes nothing to GitHub.")).toBeNull();
    const more = within(card).getByRole("button", { name: "More answers" });
    expect(more.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(more);
    expect(answers()).toEqual(["Approve", "Request changes", "Comment"]);
    fireEvent.click(within(card).getByRole("button", { name: "Comment" }));
    expect(within(card).getByRole("textbox", { name: /Comment/ })).toBeTruthy();
    expect(docs).toEqual([]);
  });
});

test("a closed card says the answer taken", async () => {
  await atWindow(DESKTOP_WINDOW, () => {
    const { card } = renderQuestionCard(question({ status: "answered", answer: "Request changes: Please add a test." }), ITEM, NOW);
    expect(within(card).queryAllByRole("button", { name: /^(Approve|Request changes|Comment)$/ })).toEqual([]);
    expect(within(card).getByText("You answered: Request changes: Please add a test.")).toBeTruthy();
    expect(screen.getByRole("heading", { name: "Add a timeout to the example runner" })).toBeTruthy();
  });
});

test("the risk and the proposal are two words apart with no dot, and the skip line sits at the card's end", async () => {
  await atWindow(DESKTOP_WINDOW, () => {
    const { card } = renderQuestionCard(question(), ITEM, NOW);
    const [risk, proposal] = [within(card).getByText("Risk low"), within(card).getByText("Proposed: approve")];
    expect(risk.parentElement).toBe(proposal.parentElement);
    expect(risk.parentElement?.textContent).toBe("Risk lowProposed: approve");
    expect(proposal.getBoundingClientRect().left - risk.getBoundingClientRect().right).toBeGreaterThanOrEqual(8);
    expect(getComputedStyle(within(card).getByText("Skip ends the item. It writes nothing to GitHub.")).textAlign).toBe("right");
    expect(within(card).getByText(/teammate-a · \+64 −8 · 4 files ·/)).toBeTruthy();
  });
});

test("a card whose Item has not come shows no number and no links", async () => {
  await atWindow(DESKTOP_WINDOW, () => {
    const { card } = renderQuestionCard(question(), undefined, NOW);
    expect(card.textContent).not.toContain("#0");
    expect(within(card).queryByRole("link")).toBeNull();
  });
});
