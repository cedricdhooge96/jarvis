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

const ID = "clean-up-acme-demo-108";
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
function renderCard({ question, item }: { question: StoredQuestion; item: StoredItem | undefined }, { writable = true, sending = false, role = "desktop" as "desktop" | "remote" } = {}) {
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
      role={role}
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

test("Keep and Remove send their answers", async () => {
  for (const [index, answer] of ["Keep", "Remove"].entries()) {
    const { card, docs } = renderCard(parityCard(ID));
    await act(async () => fireEvent.click(within(card).getAllByRole("radio")[index]!));

    await waitFor(() => expect(docs).toHaveLength(1));
    expect(docs[0]).toMatchObject({ kind: "answer", question: ID, questionAskedAt: "2026-10-30T09:57:00.000Z", answer, attachments: [] });
    unmountAll();
  }
});

test("its options carry the answer hooks the app's specs press, Keep recommended", () => {
  const { card } = renderCard(parityCard(ID));
  const options = within(card)
    .getAllByRole("radio")
    .map((option) => [option.textContent, option.dataset["action"], option.dataset["question"], option.dataset["option"], option.id]);

  expect(options).toEqual([
    ["AKeepRECOMMENDED", "answer", ID, "0", `option-${ID}-0`],
    ["BRemove", "answer", ID, "1", `option-${ID}-1`],
  ]);
});

test("the head, the title and the file box read as board 6.2 draws them", () => {
  const { card } = renderCard(parityCard(ID));
  const [label, step] = [...card.firstElementChild!.children].map((part) => part.textContent);
  const box = within(card).getByText(/orders\/List\.tsx/);

  expect([label, step]).toEqual(["QUESTION · #108 · gh-108", "Clean up"]);
  expect(screen.getByRole("article", { name: "gh-108's worktree holds changes that are not in the PR. Keep or remove?" })).toBe(card);
  expect(box.innerText).toBe("orders/List.tsx · 14 lines\nscratch/notes.md · new file");
  expect(getComputedStyle(box).fontFamily.includes("Share Tech Mono")).toBe(true);
  // The engine's raw `git status` lines are not shown: the box says it in plain words.
  expect(card.textContent).not.toContain("?? scratch/notes.md");
});

test("Show the files unfolds the folder and every file", async () => {
  const { question, item } = parityCard(ID);
  const facts = (question as Extract<StoredQuestion, { kind: "choice" }>).cleanUp!;
  const files = ["a", "b", "c", "d"].map((name) => ({ path: `${name}.ts`, change: "changed" as const, lines: 3 }));
  const { card } = renderCard({ question: { ...question, cleanUp: { ...facts, files, commits: 2 } } as StoredQuestion, item });
  const toggle = within(card).getByRole("button", { name: "Show the files" });
  const box = document.getElementById(toggle.getAttribute("aria-controls")!)!;

  expect([toggle.getAttribute("aria-expanded"), box.innerText]).toEqual(["false", "a.ts · 3 lines\nb.ts · 3 lines\nc.ts · 3 lines"]);

  await act(async () => fireEvent.click(toggle));

  expect([toggle.getAttribute("aria-expanded"), toggle.textContent]).toEqual(["true", "Hide the files"]);
  expect(box.innerText).toBe("/home/dev/code/demo/.claude/worktrees/gh-108\na.ts · 3 lines\nb.ts · 3 lines\nc.ts · 3 lines\nd.ts · 3 lines\n2 commits not in the PR");

  await act(async () => fireEvent.click(toggle));

  expect(box.innerText).toBe("a.ts · 3 lines\nb.ts · 3 lines\nc.ts · 3 lines");
});

test("it shows no free answer", () => {
  const { card } = renderCard(parityCard(ID));

  expect(within(card).queryByRole("textbox")).toBeNull();
  expect(within(card).queryByRole("button", { name: "I need to clarify" })).toBeNull();
  expect(within(card).queryByRole("button", { name: /attach/i })).toBeNull();
  expect(within(card).getAllByRole("button").map((button) => button.textContent)).toEqual(["Show the files"]);
});

test("on a remote HUD Remove is disabled and says why", () => {
  const { card } = renderCard(parityCard(ID), { role: "remote" });
  const [keep, remove] = within(card).getAllByRole("radio") as HTMLButtonElement[];

  expect([keep!.disabled, remove!.disabled]).toEqual([false, true]);
  expect(within(card).getByText("Removing work that is not pushed is done at the desktop.")).toBeTruthy();
  unmountAll();

  const desktop = renderCard(parityCard(ID)).card;
  expect((within(desktop).getAllByRole("radio") as HTMLButtonElement[]).map((option) => option.disabled)).toEqual([false, false]);
  expect(within(desktop).queryByText("Removing work that is not pushed is done at the desktop.")).toBeNull();
});

test("a locked card disables both options", () => {
  for (const lock of [{ writable: false }, { sending: true }]) {
    const { card } = renderCard(parityCard(ID), lock);
    expect((within(card).getAllByRole("radio") as HTMLButtonElement[]).map((option) => option.disabled), JSON.stringify(lock)).toEqual([true, true]);
    unmountAll();
  }
});

test("an answered card shows its options read-only, the answer marked, and still its files", () => {
  const { question, item } = parityCard(ID);
  const { card } = renderCard({ question: { ...question, status: "answered", answer: "Keep", answeredAt: "2026-10-30T10:00:00.000Z" } as StoredQuestion, item });

  expect(within(card).queryAllByRole("radio")).toEqual([]);
  expect(within(card).getByText("ANSWER").parentElement!.textContent).toBe("AKeepANSWER");
  expect(within(card).getByText(/orders\/List\.tsx/)).toBeTruthy();
});

test("an answered card whose answer is none of its options says the answer taken", () => {
  const { question, item } = parityCard(ID);
  const { card } = renderCard({ question: { ...question, status: "answered", answer: "keep it for now", answeredAt: "2026-10-30T10:00:00.000Z" } as StoredQuestion, item });

  expect(within(card).queryByText("ANSWER")).toBeNull();
  expect(within(card).getByText("You answered: keep it for now")).toBeTruthy();
});
