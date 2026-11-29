import { render, screen, waitFor, within } from "@testing-library/react";
import { useDrafts } from "../hooks/useDrafts";
import { useQuestionMemory } from "../hooks/useQuestionMemory";
import { useSendLock } from "../hooks/useSendLock";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test, vi } from "vitest";
import "../index.css";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { Question } from "../protocol/generated/Question";
import type { Request } from "../protocol/generated/Request";
import type { RepoEntry } from "../protocol/generated/RepoEntry";
import { DraftCard, type DraftQuestion } from "./DraftCard";
import { FIXED_NOW, mountApp, seeded, unmountAll } from "./test-support";

afterEach(unmountAll);

const CONNECTED: RepoEntry = { state: "confirmed", proposal: null, connectedAt: new Date(FIXED_NOW - 3_600_000).toISOString() };
const ASKED = new Date(FIXED_NOW - 60_000).toISOString();

/** A request Describe sent, which Jarvis took and drafted an issue from. */
function requestOf(id: string, text: string): InboxEntry {
  return { id, kind: "request", type: "text", repo: "acme/demo", text, attachments: [], hold: false, at: ASKED, doneAt: ASKED, note: null, question: `${id}-draft` };
}

function draftOf(request: string, title: string): Question {
  return {
    kind: "draft",
    item: null,
    request,
    repo: "acme/demo",
    title,
    body: "The orders list has no way to export its rows. Add an Export button that downloads the visible rows as a CSV file.",
    doneWhen: ["The file has the rows that the filter shows.", "A list with 0 rows gives a file with headers only."],
    askedAt: ASKED,
  };
}

const EXPORT = `${FIXED_NOW - 120_000}-request-ex1`;
const TOTALS = `${FIXED_NOW - 110_000}-request-to2`;

/** Board 4.2: two drafts waiting, each of a request Describe sent. */
const SEED = seeded({
  repos: { "acme/demo": CONNECTED },
  questions: { [`${EXPORT}-draft`]: draftOf(EXPORT, "Add CSV export to the orders list"), [`${TOTALS}-draft`]: draftOf(TOTALS, "Show the order totals") },
  inbox: [requestOf(EXPORT, "Add a CSV export"), requestOf(TOTALS, "Show the totals")],
});

function issueDrafts(sent: readonly Request[]) {
  return sent.flatMap((request) => (request.type === "inbox.add" && request.doc.kind === "issueDraft" ? [request.doc] : []));
}

const card = (request: string) => screen.getByTestId(`question-${request}-draft`);

test("the_draft_card_creates_or_continues", async () => {
  const app = mountApp({ fixture: SEED });
  const exportCard = await screen.findByTestId(`question-${EXPORT}-draft`);
  // Board 4.2: a gold question card, its head the repository and where the draft comes from.
  expect(exportCard.firstElementChild!.textContent).toBe("New issue in acme/demo · draftfrom your words");
  expect(getComputedStyle(exportCard.firstElementChild!).color).toBe("rgb(242, 184, 75)");
  expect(within(exportCard).getByRole("heading").textContent).toBe("Add CSV export to the orders list");
  expect(within(exportCard).getByText("The orders list has no way to export its rows. Add an Export button that downloads the visible rows as a CSV file.")).toBeTruthy();
  expect(within(exportCard).getAllByRole("listitem").map((line) => line.textContent)).toEqual(["The file has the rows that the filter shows.", "A list with 0 rows gives a file with headers only."]);
  expect(within(exportCard).getAllByRole("button").map((button) => button.textContent)).toEqual(["Edit", "Create and continue", "Continue without an issue"]);

  await userEvent.click(within(exportCard).getByRole("button", { name: "Create and continue" }));

  await waitFor(() => expect(issueDrafts(app.transport.sent)).toHaveLength(1));
  expect(issueDrafts(app.transport.sent)[0]).toEqual({
    kind: "issueDraft",
    request: EXPORT,
    title: "Add CSV export to the orders list",
    body: "The orders list has no way to export its rows. Add an Export button that downloads the visible rows as a CSV file.",
    doneWhen: ["The file has the rows that the filter shows.", "A list with 0 rows gives a file with headers only."],
    create: true,
    at: new Date(FIXED_NOW).toISOString(),
    doneAt: null,
    note: null,
  });
  // The card closes: its row says what the user chose; the new issue's Item joins the board.
  await waitFor(() => expect(screen.getByTestId(`row-${EXPORT}-draft`).textContent).toContain("Create the issue"));
  expect(screen.queryByRole("button", { name: "Create and continue", hidden: false })?.getAttribute("data-question")).toBe(`${TOTALS}-draft`);
  await waitFor(() => expect(app.transport.inbox().find((entry) => entry.id === EXPORT)).toMatchObject({ item: expect.stringMatching(/^acme-demo-\d+$/) }));

  await userEvent.click(within(card(TOTALS)).getByRole("button", { name: "Continue without an issue" }));
  await waitFor(() => expect(issueDrafts(app.transport.sent)).toHaveLength(2));
  expect(issueDrafts(app.transport.sent)[1]).toMatchObject({ request: TOTALS, create: false });
});

test("edit_changes_the_draft_before_create", async () => {
  const app = mountApp({ fixture: SEED });
  const exportCard = await screen.findByTestId(`question-${EXPORT}-draft`);
  const scrolled: string[] = [];
  const spy = vi.spyOn(Element.prototype, "scrollIntoView").mockImplementation(function (this: Element) {
    scrolled.push(this.textContent ?? "");
  });
  await userEvent.click(within(exportCard).getByRole("button", { name: "Edit" }));
  // Board 4.2 (parity M2): editing shows the Title field alone, no heading that repeats it.
  expect(within(exportCard).queryByRole("heading")).toBeNull();
  // The fields push the card's end down: its last line, "Continue without an issue", comes into view.
  expect(scrolled).toEqual(["Continue without an issue"]);
  spy.mockRestore();

  const title = within(exportCard).getByRole("textbox", { name: "Title" }) as HTMLInputElement;
  const what = within(exportCard).getByRole("textbox", { name: "What" }) as HTMLTextAreaElement;
  const doneWhen = within(exportCard).getByRole("textbox", { name: "Done when, one per line" }) as HTMLTextAreaElement;
  expect([title.value, doneWhen.value]).toEqual(["Add CSV export to the orders list", "The file has the rows that the filter shows.\nA list with 0 rows gives a file with headers only."]);
  await userEvent.fill(title, "Export the orders list as CSV");
  await userEvent.fill(what, "Add an Export button.");
  await userEvent.fill(doneWhen, "The file has the filtered rows.\n\n  A comma in a field is quoted.  ");
  // An issue needs a title: Create waits for one.
  await userEvent.clear(title);
  expect((within(exportCard).getByRole("button", { name: "Create and continue" }) as HTMLButtonElement).disabled).toBe(true);
  await userEvent.fill(title, "Export the orders list as CSV");

  await userEvent.click(within(exportCard).getByRole("button", { name: "Create and continue" }));

  await waitFor(() => expect(issueDrafts(app.transport.sent)).toHaveLength(1));
  expect(issueDrafts(app.transport.sent)[0]).toMatchObject({
    request: EXPORT,
    title: "Export the orders list as CSV",
    body: "Add an Export button.",
    doneWhen: ["The file has the filtered rows.", "A comma in a field is quoted."],
    create: true,
  });
});

test("a draft asked again after a refused create is open; an answer not taken yet closes it", async () => {
  // Jarvis took the Create at 09:58, the code host refused it, and Jarvis asked the draft again at 09:59.
  const taken = new Date(FIXED_NOW - 120_000).toISOString();
  const refused: InboxEntry = {
    id: `${FIXED_NOW - 130_000}-issueDraft-r1`,
    kind: "issueDraft",
    request: EXPORT,
    title: "Add CSV export to the orders list",
    body: "",
    doneWhen: [],
    create: true,
    at: new Date(FIXED_NOW - 130_000).toISOString(),
    doneAt: taken,
    note: "GitHub refused the create: no access",
  };
  const app = mountApp({
    fixture: seeded({ repos: { "acme/demo": CONNECTED }, questions: { [`${EXPORT}-draft`]: draftOf(EXPORT, "Add CSV export to the orders list") }, inbox: [requestOf(EXPORT, "Add a CSV export"), refused] }),
  });
  const exportCard = await screen.findByTestId(`question-${EXPORT}-draft`);
  expect(within(exportCard).getByRole("button", { name: "Continue without an issue" })).toBeTruthy();
  // Board 4.2's FAILS: the card says why the create failed, in gold, above its buttons.
  const why = within(exportCard).getByText("Not created: GitHub refused the create: no access");
  expect(getComputedStyle(why).color).toBe("rgb(242, 184, 75)");

  const release = app.transport.replyFirst();
  await userEvent.click(within(exportCard).getByRole("button", { name: "Continue without an issue" }));
  release();
  await waitFor(() => expect(screen.getByTestId(`row-${EXPORT}-draft`).textContent).toContain("Continue without an issue"));
});

test("the edit is kept above the card: a card that leaves and comes back finds its fields and its Edit as it left them", async () => {
  // The card mounted, unmounted and mounted again, the memory above it as the App holds it.
  const question = { ...draftOf(EXPORT, "Add CSV export to the orders list"), id: `${EXPORT}-draft`, status: "open" } as DraftQuestion;
  function Column({ shown }: { shown: boolean }) {
    const memory = useQuestionMemory();
    const drafts = useDrafts();
    const answering = useSendLock();
    return shown ? (
      <DraftCard
        question={question}
        item={undefined}
        items={new Map()}
        hosts={[]}
        repos={[]}
        role="desktop"
        position={1}
        total={1}
        isEntering={false}
        showsTldr={false}
        drafts={drafts}
        memory={memory}
        answering={answering}
        writable
        send={() => Promise.reject(new Error("not sent in this test"))}
        now={() => FIXED_NOW}
        onAnswered={() => {}}
        onClarified={() => {}}
        onNotice={() => {}}
      />
    ) : null;
  }
  const { rerender } = render(<Column shown />);
  await userEvent.click(screen.getByRole("button", { name: "Edit" }));
  await userEvent.fill(screen.getByRole("textbox", { name: "Title" }), "Export the orders as CSV");

  rerender(<Column shown={false} />);
  expect(screen.queryByRole("textbox", { name: "Title" })).toBeNull();
  rerender(<Column shown />);

  expect((screen.getByRole("textbox", { name: "Title" }) as HTMLInputElement).value).toBe("Export the orders as CSV");
  expect(screen.getByRole("button", { name: "Done" }).getAttribute("aria-pressed")).toBe("true");
});
