import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, test } from "vitest";
import { inboxAnswer, inboxId } from "../model/inboxDocs";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import "../index.css";
import { FIXED_NOW, mountApp, OTHER_ITEM, SAMPLES, seedWith, unmountAll, wakeAt } from "./test-support";

afterEach(unmountAll);

const ANSWER: InboxEntry = { ...SAMPLES.answer, answer: "In the table footer", at: "2026-10-28T09:31:00Z" } as InboxEntry;
const ANSWERED = seedWith({
  questions: { "acme-demo-101-2": { ...SAMPLES.confirm, askedAt: "2026-10-28T09:20:00Z" } },
  inbox: [ANSWER],
});

function toggleOf(row: HTMLElement): HTMLButtonElement {
  return within(row).getAllByRole("button")[0] as HTMLButtonElement;
}

describe("answered questions", () => {
  test("collapses an answered question to a row after the open cards", async () => {
    mountApp({ fixture: ANSWERED });
    const row = await screen.findByTestId("row-acme-demo-101-1");
    const [heading, answer] = [...toggleOf(row).children] as HTMLElement[];

    expect(heading?.textContent).toMatch(/^Answered · demo-101 · \d\d:\d\d$/);
    expect([answer?.textContent, answer?.title]).toEqual(["In the table footer", "In the table footer"]);
    const open = screen.getByTestId("question-acme-demo-101-2");
    expect(open.compareDocumentPosition(row) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(screen.queryByTestId("question-acme-demo-101-1")).toBeNull();
    expect(open.firstElementChild?.firstElementChild?.textContent).toBe("QUESTION · demo-101");
    expect(document.querySelector("[data-hud]")?.getAttribute("data-question")).toBe("open");
  });

  test("expands the row to a read-only card and folds it again", async () => {
    mountApp({ fixture: ANSWERED });
    const row = await screen.findByTestId("row-acme-demo-101-1");
    const toggle = toggleOf(row);
    expect([toggle.id, toggle.getAttribute("aria-expanded")]).toEqual(["toggle-acme-demo-101-1", "false"]);

    await act(async () => fireEvent.click(toggle));
    expect(toggle.getAttribute("aria-expanded")).toBe("true");
    const detail = document.getElementById(toggle.getAttribute("aria-controls") ?? "");
    expect(detail?.textContent).toContain("Where does the Export button go?");
    expect(detail?.querySelector('[data-action="answer"], input, [data-action="dismiss"], button')).toBeNull();
    // The chosen option is marked; the options are rows, not buttons.
    expect(detail?.textContent).toContain("BIn the table footer");

    await act(async () => fireEvent.click(toggle));
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    expect(row.querySelector('[data-testid="question-acme-demo-101-1"]')).toBeNull();
  });

  test("counts the open questions only", async () => {
    mountApp({
      fixture: seedWith({
        questions: {
          "acme-demo-101-2": { ...SAMPLES.confirm, askedAt: "2026-10-28T09:20:00Z" },
          "acme-demo-101-3": { ...SAMPLES.text, askedAt: "2026-10-28T09:25:00Z" },
        },
        inbox: [ANSWER],
      }),
    });
    await screen.findByTestId("row-acme-demo-101-1");

    const column = screen.getByTestId("row-acme-demo-101-1").parentElement?.textContent ?? "";
    expect(column).toContain("QUESTION 1 of 2 · demo-101");
    expect(column).toContain("QUESTION 2 of 2 · demo-101");
    expect(column).not.toContain("of 3");
  });

  test("folds a card that becomes answered", async () => {
    const app = mountApp({ fixture: seedWith() });
    await screen.findByTestId("question-acme-demo-101-1");
    const question = { ...SAMPLES.choice, id: "acme-demo-101-1" };
    const doc = inboxAnswer(question, "In the table footer", [], FIXED_NOW);

    await act(async () => void app.store.send({ type: "inbox.add", req: "add-1", id: inboxId(doc), doc }));

    const row = await screen.findByTestId("row-acme-demo-101-1");
    await waitFor(() => expect(getComputedStyle(row).animationName).toBe("fold-in"));
  });

  test("mounts the folding row already folding, not at rest for a frame", async () => {
    const app = mountApp({ fixture: seedWith() });
    await screen.findByTestId("question-acme-demo-101-1");
    const question = { ...SAMPLES.choice, id: "acme-demo-101-1" };
    const doc = inboxAnswer(question, "In the table footer", [], FIXED_NOW);
    // The observer's callback is a microtask of the commit that added the row, so it sees the
    // row as that commit left it; a later commit is a later task.
    let classAtMount: string | undefined;
    const observer = new MutationObserver(() => {
      const mounted = document.querySelector('[data-testid="row-acme-demo-101-1"]');
      if (mounted && classAtMount === undefined) {
        classAtMount = mounted.className;
      }
    });
    observer.observe(document.body, { childList: true, subtree: true });

    await act(async () => void app.store.send({ type: "inbox.add", req: "add-1", id: inboxId(doc), doc }));
    await screen.findByTestId("row-acme-demo-101-1");
    observer.disconnect();

    expect(classAtMount).toContain("animate-fold-in");
  });
});

test("keeps a row open while another item is selected", async () => {
  mountApp({ fixture: seedWith({ items: { "acme-demo-102": OTHER_ITEM }, inbox: [ANSWER] }) });
  const row = await screen.findByTestId("row-acme-demo-101-1");
  await act(async () => fireEvent.click(toggleOf(row)));

  await act(async () => fireEvent.click(screen.getByTestId("hex-acme-demo-102")));
  expect(screen.queryByTestId("row-acme-demo-101-1")).toBeNull();
  await act(async () => fireEvent.click(screen.getByTestId("hex-acme-demo-101")));

  expect(toggleOf(screen.getByTestId("row-acme-demo-101-1")).getAttribute("aria-expanded")).toBe("true");
});

describe("final review", () => {
  test("shows a relayed answer and the relay note", async () => {
    const relayed = { ...SAMPLES.answer, answer: "Above the table, right-aligned", at: wakeAt(10_000), doneAt: wakeAt(20_000), note: "Passed to worker gh-101." } as InboxEntry;
    mountApp({ fixture: seedWith({ inbox: [relayed] }) });
    const row = await screen.findByTestId("row-acme-demo-101-1");
    expect(toggleOf(row).textContent).toMatch(/Sent to Jarvis \d\d:\d\d/);

    await act(async () => fireEvent.click(toggleOf(row)));

    const detail = within(row).getByTestId("question-acme-demo-101-1");
    expect([...detail.querySelectorAll("p")].at(-1)?.textContent).toBe("Passed to worker gh-101.");
  });
});

describe("an answered QA plan keeps the QA look (the user's look at 3c)", () => {
  const QA_ANSWER = { ...SAMPLES.answer, id: "1793352900000-answer-qa", question: "acme-demo-101-4", questionAskedAt: SAMPLES.qa.askedAt, answer: "QA1 PASS\nQA2 FAIL: the filter is lost" } as InboxEntry;

  test("its row reads QA in the QA tone and still reads answered; an answered choice's row does not read QA", async () => {
    mountApp({ fixture: seedWith({ questions: { "acme-demo-101-4": SAMPLES.qa }, inbox: [ANSWER, QA_ANSWER] }) });
    const qa = await screen.findByTestId("row-acme-demo-101-4");
    const choice = screen.getByTestId("row-acme-demo-101-1");
    const [qaHeading] = [...toggleOf(qa).children] as HTMLElement[];

    expect(qaHeading?.textContent).toMatch(/^Answered · QA · demo-101 · \d\d:\d\d$/);
    expect(qa.className).toContain("border-state-qa");
    expect(qaHeading?.className).toContain("text-state-qa");
    // Answered, not open: a row (no card, no Send results) on the panel's ground, as the choice's row.
    expect(getComputedStyle(qa).backgroundColor).toBe(getComputedStyle(choice).backgroundColor);
    expect(within(qa).queryByRole("button", { name: "Send results" })).toBeNull();

    expect(toggleOf(choice).firstElementChild?.textContent).toMatch(/^Answered · demo-101 · \d\d:\d\d$/);
    expect(choice.outerHTML).not.toContain("state-qa");
  });

  test("opened, its read-only card keeps the QA frame and its marks their own green and red", async () => {
    mountApp({ fixture: seedWith({ questions: { "acme-demo-101-4": SAMPLES.qa }, inbox: [QA_ANSWER] }) });
    const qa = await screen.findByTestId("row-acme-demo-101-4");
    await act(async () => fireEvent.click(toggleOf(qa)));

    const card = within(qa).getByTestId("question-acme-demo-101-4");
    expect(card.className).toContain("border-state-qa");
    expect(card.outerHTML).not.toContain("state-question");
    const tests = within(card).getByRole("list", { name: "Tests" });
    const [pass, fail] = within(tests).getAllByRole("listitem").filter((row) => row.parentElement === tests);
    expect(pass?.className).toContain("border-success-dim");
    expect(fail?.className).toContain("border-danger");
    expect(within(card).queryByRole("button", { name: "Send results" })).toBeNull();
  });
});

describe("every closed row keeps the tone of the card it opens to (the user, after 3c)", () => {
  /** An answer to `question` asked at `askedAt`. */
  const answer = (question: string, askedAt: string, text: string) => ({ ...SAMPLES.answer, id: `1793352900000-answer-${question}`, question, questionAskedAt: askedAt, answer: text }) as InboxEntry;
  const PERMISSION = { ...SAMPLES.permission, item: "acme-demo-101" };
  const CLOSED = seedWith({
    questions: { "acme-demo-101-2": SAMPLES.confirm, "acme-demo-101-3": SAMPLES.text, "acme-demo-101-5": PERMISSION, "acme-demo-101-6": SAMPLES.qa },
    inbox: [
      ANSWER,
      answer("acme-demo-101-2", SAMPLES.confirm.askedAt, "Yes"),
      answer("acme-demo-101-3", SAMPLES.text.askedAt, "runs.csv"),
      { kind: "approval", id: "1793352900000-approval-5", question: "acme-demo-101-5", questionAskedAt: PERMISSION.askedAt, decision: "allow", at: "2026-10-28T09:35:00Z", doneAt: null, note: null } as InboxEntry,
      answer("acme-demo-101-6", SAMPLES.qa.askedAt, "QA1 PASS"),
    ],
  });

  test.each([
    ["choice", "acme-demo-101-1", "question", /^Answered · demo-101 · /],
    ["confirm", "acme-demo-101-2", "question", /^Answered · demo-101 · /],
    ["text", "acme-demo-101-3", "question", /^Answered · demo-101 · /],
    ["permission, allowed", "acme-demo-101-5", "permission", /^Allowed · demo-101 · /],
    ["qa", "acme-demo-101-6", "qa", /^Answered · QA · demo-101 · /],
  ])("%s: its row wears its card's tone", async (_kind, id, tone, heading) => {
    mountApp({ fixture: CLOSED });
    const row = await screen.findByTestId(`row-${id}`);
    const toggle = toggleOf(row);

    expect(toggle.firstElementChild?.textContent).toMatch(heading);
    expect(row.className).toContain(`border-state-${tone}`);
    expect(toggle.firstElementChild?.className).toContain(`text-state-${tone}`);
    // Its opened card wears the same frame (one rule for both), and the row stays off the card's tint.
    await act(async () => fireEvent.click(toggle));
    const card = within(row).getByTestId(`question-${id}`);
    const [rowStyle, cardStyle] = [getComputedStyle(row), getComputedStyle(card)];
    expect([rowStyle.borderTopColor, rowStyle.borderLeftColor, rowStyle.borderLeftWidth]).toEqual([cardStyle.borderTopColor, cardStyle.borderLeftColor, cardStyle.borderLeftWidth]);
    expect(rowStyle.backgroundColor).not.toBe(cardStyle.backgroundColor);
  });
});

test("the row of an answer Jarvis did not take says so, and why", async () => {
  // The engine's `asked_again`: the answer taken at its `doneAt` with a note, the same Question asked again then.
  const refusedAt = wakeAt(-20_000);
  const refused = { ...SAMPLES.answer, answer: "Next to the search box", at: wakeAt(-30_000), doneAt: refusedAt, note: "answer one of the options" } as InboxEntry;
  mountApp({ fixture: seedWith({ questions: { "acme-demo-101-2": { ...SAMPLES.choice, askedAt: refusedAt } }, inbox: [refused] }) });

  const row = await screen.findByTestId("row-acme-demo-101-1");
  expect(toggleOf(row).textContent).toMatch(/Not taken \d\d:\d\d: answer one of the options/);
  expect(toggleOf(row).textContent).not.toContain("Sent to Jarvis");
});
