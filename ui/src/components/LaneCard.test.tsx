import { screen, waitFor, within } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import { userEvent } from "vitest/browser";
import "../index.css";
import type { StoredQuestion } from "../model/types";
import type { QuestionId } from "../protocol/generated/QuestionId";
import { answersOf, atWindow, DESKTOP_WINDOW, PHONE_WINDOW, renderQuestionCard, unmountAll } from "./test-support";

afterEach(unmountAll);

const NOW = Date.parse("2026-12-14T10:00:00.000Z");
const HEAD = "a1b2c3d4e5f6a7b8c9d0a1b2c3d4e5f6a7b8c9d0";

const ROWS = [
  { item: "acme-web-app-415", repo: "acme/web-app", n: 415, title: "Bump vite from 7.1 to 7.2", head: HEAD },
  { item: "acme-engine-core-233", repo: "acme/engine-core", n: 233, title: "Bump serde from 1.0.215 to 1.0.217", head: HEAD },
  { item: "acme-docs-site-88", repo: "acme/docs-site", n: 88, title: "Fix two broken links in the setup guide", head: HEAD },
];

/** Board R.7's card, three rows: the engine's `<batch>-approve-<k>` choice. */
const question = (more: Partial<StoredQuestion> = {}): StoredQuestion =>
  ({
    id: "b7-approve-1" as QuestionId,
    kind: "choice",
    item: null,
    question: "Approve 3 PRs in the fast lane?",
    recommended: null,
    evidence: ROWS.map((row) => `${row.repo} #${row.n} ${row.title}`).join("\n"),
    options: ["Back", "Confirm 3"],
    draft: null,
    lane: { rows: ROWS, line: "3 approvals with no text go to GitHub, in 3 repositories, each for the commit Jarvis read." },
    askedAt: "2026-12-14T09:59:00.000Z",
    status: "open",
    ...more,
  }) as StoredQuestion;

test("the card lists every row", async () => {
  await atWindow(PHONE_WINDOW, async () => {
    const { card } = renderQuestionCard(question(), undefined, NOW);
    for (const line of ["acme/web-app #415 Bump vite from 7.1 to 7.2", "acme/engine-core #233 Bump serde from 1.0.215 to 1.0.217", "acme/docs-site #88 Fix two broken links in the setup guide"]) {
      expect(within(card).getByText(line)).toBeTruthy();
    }
    expect(within(card).getByRole("heading", { name: "Approve these 3 PRs?" })).toBeTruthy();
    expect(within(card).getByText("3 approvals with no text go to GitHub, in 3 repositories, each for the commit Jarvis read.")).toBeTruthy();
    expect(within(card).queryByText(/more$/)).toBeNull();
  });
});

/** This HUD's APPROVE n press asked the card: it takes the focus once. */
const pressedHere = { claimFocus: () => true };

// Final review F12: another tab or a paired device asked the card, or the user came back to the Reviews chip. A text
// field the user types in keeps the focus, so a Space or an Enter never answers a card the user did not read.
test("a card this page's press did not ask leaves the focus where it is", async () => {
  await atWindow(DESKTOP_WINDOW, async () => {
    const typing = document.createElement("textarea");
    document.body.append(typing);
    try {
      typing.focus();
      const { card } = renderQuestionCard(question(), undefined, NOW, { claimFocus: () => false });
      await new Promise((resolve) => setTimeout(resolve, 50));
      expect(document.activeElement).toBe(typing);
      expect(within(card).getByRole("button", { name: "Back · Esc" })).toBeTruthy();
    } finally {
      typing.remove();
    }
  });
});

test("the focus opens on back", async () => {
  await atWindow(DESKTOP_WINDOW, async () => {
    const { card } = renderQuestionCard(question(), undefined, NOW, pressedHere);
    await waitFor(() => expect(document.activeElement).toBe(within(card).getByRole("button", { name: "Back · Esc" })));
    expect(within(card).getByRole("button", { name: "Confirm 3 · Enter" })).toBeTruthy();
  });
});

test("enter twice on open does not confirm", async () => {
  await atWindow(DESKTOP_WINDOW, async () => {
    const { card, docs } = renderQuestionCard(question(), undefined, NOW, pressedHere);
    await waitFor(() => expect(document.activeElement).toBe(within(card).getByRole("button", { name: "Back · Esc" })));
    await userEvent.keyboard("{Enter}{Enter}");
    await waitFor(() => expect(docs.length).toBeGreaterThan(0));
    expect(answersOf(docs).every((answer) => answer === "Back")).toBe(true);
  });
});

test("escape presses back", async () => {
  await atWindow(DESKTOP_WINDOW, async () => {
    const { card, docs } = renderQuestionCard(question(), undefined, NOW, pressedHere);
    await waitFor(() => expect(document.activeElement).toBe(within(card).getByRole("button", { name: "Back · Esc" })));
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(answersOf(docs)).toEqual(["Back"]));
    expect(docs[0]).toMatchObject({ kind: "answer", question: "b7-approve-1" });
  });
});

test("confirm sends the engine's own option", async () => {
  await atWindow(DESKTOP_WINDOW, async () => {
    const { card, docs } = renderQuestionCard(question(), undefined, NOW);
    await userEvent.click(within(card).getByRole("button", { name: "Confirm 3 · Enter" }));
    await waitFor(() => expect(answersOf(docs)).toEqual(["Confirm 3"]));
  });
});

test("the phone's confirm has no key word", async () => {
  await atWindow(PHONE_WINDOW, async () => {
    const { card } = renderQuestionCard(question(), undefined, NOW);
    expect(within(card).getByRole("button", { name: "Confirm 3" })).toBeTruthy();
    expect(within(card).getByRole("button", { name: "Back · Esc" })).toBeTruthy();
  });
});

test("the card has no free answer field", async () => {
  await atWindow(DESKTOP_WINDOW, async () => {
    const { card } = renderQuestionCard(question(), undefined, NOW);
    expect(within(card).queryByRole("textbox")).toBeNull();
    expect(within(card).queryByRole("button", { name: /clarify/i })).toBeNull();
  });
});

test("a closed card says its answer and its result, with no buttons", async () => {
  await atWindow(DESKTOP_WINDOW, async () => {
    const settled = question({ status: "answered", answer: "Confirm 3", lane: { rows: ROWS, line: "3 approvals.", result: "2 approved, 1 failed" } } as Partial<StoredQuestion>);
    const { card } = renderQuestionCard(settled, undefined, NOW);
    expect(within(card).getByText("2 approved, 1 failed.")).toBeTruthy();
    expect(within(card).getByText("You answered: Confirm 3")).toBeTruthy();
    expect(within(card).queryByRole("button")).toBeNull();
    expect(screen.queryByText("The focus opens on Back, so Enter twice never approves with no look.")).toBeNull();
  });
});
