import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, expect, test } from "vitest";
import "../index.css";
import { fromStore } from "../model/fromStore";
import type { StoredItem, StoredQuestion } from "../model/types";
import type { InboxDoc } from "../protocol/generated/InboxDoc";
import type { Request } from "../protocol/generated/Request";
import { loadFixture } from "../transport/fixture";
import { QuestionCard } from "./QuestionCard";
import { PendingFilesProvider, unmountAll } from "./test-support";

afterEach(unmountAll);

const ID = "merge-acme-demo-206-a1b2c3d4e5f6";
const fixture = loadFixture("parity");
const inputs = fromStore(fixture.hud, fixture.inbox);

/** The parity fixture's Question `id` and its Item. */
function parityCard(id: string): { question: StoredQuestion; item: StoredItem | undefined } {
  const question = inputs.questions.find((each) => each.id === id);
  if (!question) {
    throw new Error(`the parity fixture has no ${id}`);
  }
  return { question, item: inputs.items.find((each) => each.id === question.item) };
}

/** Renders the card of `question`; resolves the docs it writes. */
function renderCard({ question, item }: { question: StoredQuestion; item: StoredItem | undefined }, { writable = true, sending = false } = {}) {
  const docs: InboxDoc[] = [];
  const send = (request: Request) => {
    if (request.type === "inbox.add") {
      docs.push(request.doc);
    }
    return Promise.resolve({ req: null, ok: true, rev: 1 });
  };
  render(
    <QuestionCard
      question={question}
      item={item}
      items={new Map(item ? [[item.id, item]] : [])}
      hosts={[]}
      repos={[]}
      role="desktop"
      position={1}
      total={3}
      isEntering={false}
      showsTldr
      drafts={{ get: () => undefined, set() {}, clear() {} }}
      memory={{
        qaMarks: () => new Map(),
        setQaMark() {},
        qaOpenTest: () => null,
        setQaOpenTest() {},
        planPicks: () => null,
        draftEdit: () => null,
        setDraftEdit() {},
        reportTicks: () => null,
        setReportTicks() {},
        designStage: () => null,
        setDesignStage() {},
        setPlanPicks() {},
        isExpanded: () => false,
        toggleExpanded() {},
      }}
      answering={{ has: () => sending, start: () => true, finish() {} }}
      writable={writable}
      send={send}
      now={() => Date.parse(fixture.now)}
      onAnswered={() => {}}
      onClarified={() => {}}
      onNotice={() => {}}
    />,
    { wrapper: PendingFilesProvider },
  );
  return { card: screen.getByTestId(`question-${question.id}`), docs };
}

test("Merge sends Merge now and Wait sends Wait", async () => {
  for (const [name, answer] of [
    ["Merge", "Merge now"],
    ["Wait", "Wait"],
  ] as const) {
    const { card, docs } = renderCard(parityCard(ID));
    await act(async () => fireEvent.click(within(card).getByRole("button", { name })));

    await waitFor(() => expect(docs).toHaveLength(1));
    expect(docs[0]).toMatchObject({ kind: "answer", question: ID, questionAskedAt: "2026-10-30T09:55:00.000Z", answer, attachments: [] });
    unmountAll();
  }
});

test("its two buttons carry the answer hooks the app's specs press: the option's place", () => {
  const { card } = renderCard(parityCard(ID));
  const hooks = within(card)
    .getAllByRole("button")
    .map((button) => [button.textContent, button.dataset["action"], button.dataset["question"], button.dataset["option"]]);

  expect(hooks).toEqual([
    ["Merge", "answer", ID, "0"],
    ["Wait", "answer", ID, "1"],
  ]);
});

test("it shows no free answer and no clarify", () => {
  const { card } = renderCard(parityCard(ID));

  expect(within(card).queryByRole("textbox")).toBeNull();
  expect(within(card).queryByRole("button", { name: "I need to clarify" })).toBeNull();
  expect(within(card).queryByRole("radio")).toBeNull();
  expect(within(card).getAllByRole("button").map((button) => button.textContent)).toEqual(["Merge", "Wait"]);
});

test("the two links go to the PR and to its files", () => {
  const { card } = renderCard(parityCard(ID));
  const links = within(card)
    .getAllByRole("link")
    .map((link) => [link.textContent, link.getAttribute("href")]);

  expect(links).toEqual([
    ["Open the PR", "https://github.com/acme/demo/pull/120"],
    ["See the diff", "https://github.com/acme/demo/pull/120/files"],
  ]);
});

test("the head, the rows, the size and the note read as board 6.1 draws them", () => {
  const first = renderCard(parityCard(ID)).card;
  expect(first.textContent).toContain("MERGE? · #206 · PR #120");
  expect(first.textContent).toContain("acme/demo");
  expect(within(first).getAllByRole("listitem").map((row) => row.textContent)).toEqual([
    "✓passesConflictsnone",
    "✓passesChecks12 green",
    "✓passesReviewapproved by reviewer-a",
    "✓passesManual QApassed in round 2",
  ]);
  expect(within(first).getByText("5 files · +182 −12 · squash")).toBeTruthy();
  expect(within(first).queryByText("You are the only check.")).toBeNull();
  unmountAll();

  const variant = renderCard(parityCard("merge-acme-api-31-b2c3d4e5f6a1")).card;
  const note = within(variant).getByText("You are the only check.");
  expect(getComputedStyle(note).color).toBe("rgb(242, 184, 75)");
});

test("a locked card disables both buttons", () => {
  for (const lock of [{ writable: false }, { sending: true }]) {
    const { card } = renderCard(parityCard(ID), lock);
    expect(
      within(card)
        .getAllByRole("button")
        .map((button) => (button as HTMLButtonElement).disabled),
      JSON.stringify(lock),
    ).toEqual([true, true]);
    unmountAll();
  }
});

test("an answered card shows the answer and no button", () => {
  const { question, item } = parityCard(ID);
  const { card } = renderCard({ question: { ...question, status: "answered", answer: "Merge now", answeredAt: "2026-10-30T10:00:00.000Z" } as StoredQuestion, item });

  expect(within(card).queryAllByRole("button")).toEqual([]);
  expect(within(card).getAllByRole("listitem")).toHaveLength(4);
  expect(within(card).getByText("You answered: Merge now")).toBeTruthy();
});

test("the card is named by the Item's title", () => {
  renderCard(parityCard(ID));

  expect(screen.getByRole("article", { name: "Retry failed exports" })).toBeTruthy();
});

/** Issue #134: the parity MERGE? Question of #206, asked as the engine asks a merge with a missing approval. */
function withoutApproval() {
  const { question, item } = parityCard(ID);
  return {
    question: {
      ...question,
      id: "merge-acme-demo-206-f1f1f1f1f1f1",
      question: "Merge #120 without the approval of reviewer-b?",
      recommended: "Wait for their approval",
      options: ["Wait for their approval", "Merge now without them"],
    } as StoredQuestion,
    item,
  };
}

test("a merge question without an approval shows in the merge card, with its question and its own options", async () => {
  const { question, item } = withoutApproval();
  const { card, docs } = renderCard({ question, item });

  expect(card.textContent).toContain("MERGE? · #206 · PR #120");
  expect(within(card).getByText("Merge #120 without the approval of reviewer-b?")).toBeTruthy();
  expect(within(card).getAllByRole("listitem")).toHaveLength(4);
  const buttons = within(card).getAllByRole("button");
  expect(buttons.map((button) => [button.textContent, button.dataset["option"]])).toEqual([
    ["Wait for their approval", "0"],
    ["Merge now without them", "1"],
  ]);

  await act(async () => fireEvent.click(buttons[1] as HTMLElement));
  await waitFor(() => expect(docs).toHaveLength(1));
  expect(docs[0]).toMatchObject({ kind: "answer", question: question.id, answer: "Merge now without them" });
});

test("the recommended answer wears the primary button, whatever its place", () => {
  const plainButtons = within(renderCard(parityCard(ID)).card).getAllByRole("button");
  const [plainPrimary, plainDim] = [plainButtons[0]?.className, plainButtons[1]?.className];
  unmountAll();

  const [first, second] = within(renderCard(withoutApproval()).card).getAllByRole("button");
  expect([first?.className, second?.className]).toEqual([plainPrimary, plainDim]);
});
