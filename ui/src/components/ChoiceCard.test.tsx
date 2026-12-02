import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, describe, expect, test, vi } from "vitest";
import { fromStore } from "../model/fromStore";
import { repoAndNumber } from "../model/items";
import { loadFixture } from "../transport/fixture";
import { QuestionCard } from "./QuestionCard";
import inboxAnswerClarifyJson from "../../../fixtures/samples/inbox-answer-clarify.json";
import questionChoiceWorkerJson from "../../../fixtures/samples/question-choice-worker.json";
import type { InboxDoc } from "../protocol/generated/InboxDoc";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { Question } from "../protocol/generated/Question";
import { item, mountApp, PendingFilesProvider, SAMPLES, seeded, seedWith, unmountAll, wakeAt, type Mounted } from "./test-support";

afterEach(unmountAll);

test("ChoiceCard sends inbox.add answer with questionAskedAt", async () => {
  const app = mountApp();
  const card = await screen.findByTestId("question-acme-demo-101-1");
  const question = loadFixture("working").hud.questions["acme-demo-101-1"];
  if (question?.kind !== "choice") {
    throw new Error("the working fixture's acme-demo-101-1 is a choice");
  }
  const option = card.querySelector<HTMLButtonElement>('[data-action="answer"][data-option="1"]');
  if (!option) {
    throw new Error("no option B");
  }
  await act(async () => fireEvent.click(option));

  const adds = app.transport.sent.filter((request) => request.type === "inbox.add");
  expect(adds).toHaveLength(1);
  const add = adds[0];
  if (add?.type !== "inbox.add") {
    throw new Error("not an inbox.add");
  }
  expect(add.doc).toMatchObject({
    kind: "answer",
    question: "acme-demo-101-1",
    questionAskedAt: question.askedAt,
    answer: question.options[1],
    attachments: [],
    doneAt: null,
  });
  expect(add.id).toMatch(/^\d{13}-answer-[a-z0-9]+$/);

  const row = await screen.findByTestId("row-acme-demo-101-1");
  expect(row.textContent).toContain("Answered");
  expect(row.textContent).toContain(question.options[1]);
  expect(screen.queryByTestId("question-acme-demo-101-1")).toBeNull();
  expect(app.playerFake.said).toContainEqual([{ key: "answer-sent", text: "Noted, sir." }]);
});

test("an answer on its way keeps its card locked across an item switch, so it is written once", async () => {
  const app = mountApp();
  const optionOf = () =>
    screen.getByTestId("question-acme-demo-101-1").querySelector<HTMLButtonElement>('[data-action="answer"][data-option="1"]')!;
  await screen.findByTestId("question-acme-demo-101-1");
  const release = app.transport.hold();
  fireEvent.click(optionOf());
  await waitFor(() => expect(optionOf().disabled).toBe(true));

  // Another Item selected: the card leaves for the elsewhere line, and comes back with its Item.
  fireEvent.click(screen.getByTestId("hex-acme-demo-102"));
  await waitFor(() => expect(screen.queryByTestId("question-acme-demo-101-1")).toBeNull());
  fireEvent.click(screen.getByTestId("hex-acme-demo-101"));
  await screen.findByTestId("question-acme-demo-101-1");
  expect(optionOf().disabled).toBe(true);
  fireEvent.click(optionOf());
  release();

  await screen.findByTestId("row-acme-demo-101-1");
  expect(app.transport.sent.filter((request) => request.type === "inbox.add")).toHaveLength(1);
});

test("ChoiceCard shows the item's tldr and links", () => {
  const fixture = loadFixture("working");
  const inputs = fromStore(fixture.hud, fixture.inbox);
  const question = inputs.questions.find(({ id }) => id === "acme-demo-101-1");
  const item = inputs.items.find(({ id }) => id === "acme-demo-101");
  if (!question || !item) {
    throw new Error("the working fixture has acme-demo-101 and its choice");
  }
  render(
    <QuestionCard
      question={question}
      item={item}
      items={new Map([[item.id, item]])}
      hosts={[]}
      repos={[]}
      role="desktop"
      position={1}
      total={4}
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
      answering={{ has: () => false, start: () => true, finish() {} }}
      writable
      send={() => Promise.reject(new Error("not sent"))}
      now={() => Date.parse(fixture.now)}
      onAnswered={() => {}}
      onClarified={() => {}}
      onNotice={() => {}}
    />,
    { wrapper: PendingFilesProvider },
  );
  const card = screen.getByTestId("question-acme-demo-101-1");
  expect(card.textContent).toContain(`QUESTION 1 of 4 · ${repoAndNumber(item)}`);
  expect(card.textContent).toContain(item.tldr);
  const links = within(card)
    .getAllByRole("link")
    .map((link) => (link as HTMLAnchorElement).href);
  expect(links).toEqual(item.links.filter(({ url }) => url.startsWith("https://")).map(({ url }) => url));
  expect(links.length).toBeGreaterThan(0);
});

test("ChoiceCard leaves the tldr to the item panel when its item is selected", async () => {
  mountApp();
  const card = await screen.findByTestId("question-acme-demo-101-1");
  const fixture = loadFixture("working");
  const item = fromStore(fixture.hud, fixture.inbox).items.find(({ id }) => id === "acme-demo-101");
  expect(item?.tldr).toBeTruthy();
  // The tldr box holds the Item's tldr and its links.
  expect(card.textContent).not.toContain(item?.tldr);
  expect(within(card).queryAllByRole("link")).toEqual([]);
});

/** The docs the HUD wrote to the inbox, in order. */
function docsWritten(app: Mounted): InboxDoc[] {
  return app.transport.sent.flatMap((request) => (request.type === "inbox.add" ? [request.doc] : []));
}

describe("I need to clarify", () => {
  const clarifyOf = (card: HTMLElement) => within(card).queryByRole("button", { name: "I need to clarify" });

  test("clarify sends an answer with clarify and the typed text", async () => {
    const app = mountApp();
    const card = await screen.findByTestId("question-acme-demo-101-1");
    const field = within(card).getByRole<HTMLInputElement>("textbox", { name: "Free answer" });
    fireEvent.change(field, { target: { value: "  Which table do you mean?  " } });

    const clarify = clarifyOf(card)!;
    expect(clarify.dataset["action"]).toBe("clarify");
    await act(async () => fireEvent.click(clarify));

    const asked = loadFixture("working").hud.questions["acme-demo-101-1"]!;
    expect(docsWritten(app)).toEqual([
      {
        kind: "answer",
        question: "acme-demo-101-1",
        questionAskedAt: asked.askedAt,
        answer: "Which table do you mean?",
        clarify: true,
        attachments: [],
        at: new Date(app.clock.now()).toISOString(),
        doneAt: null,
        note: null,
      },
    ]);
    // The card stays, waiting for the user, with no row: the Question is not answered.
    const status = await within(card).findByText("waiting for you");
    expect(status.dataset["status"]).toBe("waiting");
    expect(screen.queryByTestId("row-acme-demo-101-1")).toBeNull();
    await waitFor(() => expect(field.value).toBe(""));
    expect(app.playerFake.said).toContainEqual([{ key: "answer-sent", text: "Noted, sir." }]);

    // With nothing typed, the clarify carries no text.
    await act(async () => fireEvent.click(clarifyOf(card)!));
    expect(docsWritten(app).map((doc) => doc.kind === "answer" && [doc.answer, doc.clarify])).toEqual([
      ["Which table do you mean?", true],
      ["", true],
    ]);
  });

  test("after a clarify the focus is in the card's free answer, ready for the user's words", async () => {
    mountApp();
    const card = await screen.findByTestId("question-acme-demo-101-1");
    const clarify = clarifyOf(card)!;
    clarify.focus();

    await act(async () => fireEvent.click(clarify));

    await within(card).findByText("waiting for you");
    const field = within(card).getByRole("textbox", { name: "Free answer" });
    await waitFor(() => expect(document.activeElement).toBe(field));
  });

  test("a clarify on one Question then an answer on a sibling in the same clock tick lets the Item go", async () => {
    // The ids' random tags put the later doc first on a tie of `at`: only a later `at` makes it the newer reply.
    const tags = [0.9, 0.1];
    vi.spyOn(Math, "random").mockImplementation(() => tags.shift() ?? 0.5);
    const app = mountApp();
    const choice = await screen.findByTestId("question-acme-demo-101-1");
    await act(async () => fireEvent.click(clarifyOf(choice)!));
    await within(choice).findByText("waiting for you");

    const text = screen.getByTestId("question-acme-demo-101-3");
    fireEvent.change(within(text).getByRole("textbox", { name: "Free answer" }), { target: { value: "Yes" } });
    await act(async () => fireEvent.submit(text.querySelector("form")!));
    await screen.findByTestId("row-acme-demo-101-3");

    const [clarified, answered] = docsWritten(app);
    expect(Date.parse(answered!.at)).toBeGreaterThan(Date.parse(clarified!.at));
    // The Item is no longer parked: its clarified Question is open again, not waiting.
    await waitFor(() => expect(within(choice).queryByText("waiting for you")).toBeNull());
  });

  test("only a choice Question with an Item offers clarify", async () => {
    mountApp({ fixture: seedWith({ questions: { "acme-demo-101-2": SAMPLES.confirm, "repo-x-1": { ...SAMPLES.choice, item: null, repo: "acme/demo" } } }) });

    expect(clarifyOf(await screen.findByTestId("question-acme-demo-101-1"))).not.toBeNull();
    expect(clarifyOf(screen.getByTestId("question-acme-demo-101-2"))).toBeNull();
    expect(clarifyOf(screen.getByTestId("question-repo-x-1"))).toBeNull();
  });

  test("a waiting question still takes an answer", async () => {
    // Clarified before the HUD's clock, so the answer below is the newer reply.
    const clarified = { id: "1793352840000-answer-clarify", ...inboxAnswerClarifyJson, at: wakeAt(-30_000), doneAt: wakeAt(-20_000) } as InboxEntry;
    const app = mountApp({ fixture: seedWith({ inbox: [clarified] }) });
    const card = await screen.findByTestId("question-acme-demo-101-1");

    expect(within(card).getByText("waiting for you").dataset["status"]).toBe("waiting");
    const option = card.querySelector<HTMLButtonElement>('[data-action="answer"][data-option="1"]')!;
    expect(option.disabled).toBe(false);
    expect(within(card).getByRole<HTMLInputElement>("textbox", { name: "Free answer" }).disabled).toBe(false);
    await act(async () => fireEvent.click(option));

    expect(docsWritten(app)).toMatchObject([{ kind: "answer", question: "acme-demo-101-1", answer: SAMPLES.choice.options[1] }]);
    expect(Object.hasOwn(docsWritten(app)[0]!, "clarify")).toBe(false);
    const row = await screen.findByTestId("row-acme-demo-101-1");
    expect(row.textContent).toContain("Answered");
    expect(screen.queryByTestId("question-acme-demo-101-1")).toBeNull();
  });
});

describe("motion", () => {
  const SEED = seeded({ items: { "acme-demo-101": SAMPLES.item }, questions: { "acme-demo-101-1": SAMPLES.choice } });
  const isEntering = (id: string) => screen.getByTestId(`question-${id}`).classList.contains("animate-card-enter");

  test("lets a new question card enter, but not on the first snapshot", async () => {
    const app = mountApp({ fixture: SEED });
    await screen.findByTestId("question-acme-demo-101-1");
    expect(isEntering("acme-demo-101-1")).toBe(false);

    act(() => app.transport.apply({ questions: { "acme-demo-101-2": { ...SAMPLES.confirm, askedAt: wakeAt(0) } } }));
    await screen.findByTestId("question-acme-demo-101-2");
    await waitFor(() => expect(isEntering("acme-demo-101-2")).toBe(true));
    expect(isEntering("acme-demo-101-1")).toBe(false);
  });

  test("drops the enter class once the card is in", async () => {
    const app = mountApp({ fixture: SEED });
    await screen.findByTestId("question-acme-demo-101-1");

    act(() => app.transport.apply({ questions: { "acme-demo-101-2": { ...SAMPLES.confirm, askedAt: wakeAt(0) } } }));
    await screen.findByTestId("question-acme-demo-101-2");
    act(() => app.transport.apply({ run: { iteration: 4 } }));
    await waitFor(() => expect(isEntering("acme-demo-101-2")).toBe(true));
    await expect.poll(() => isEntering("acme-demo-101-2")).toBe(false);
    act(() => app.transport.apply({ run: { iteration: 5 } }));
    await waitFor(() => expect(isEntering("acme-demo-101-2")).toBe(false));
  });
});

describe("a Question asked again", () => {
  // The engine's `asked_again`: the answer taken at its `doneAt` with a note, the same Question asked again then.
  const refusedAt = wakeAt(-20_000);
  const refused = {
    ...SAMPLES.answer,
    answer: "Next to the search box",
    at: wakeAt(-30_000),
    doneAt: refusedAt,
    note: "answer one of the options",
  } as InboxEntry;
  const askedAgain = seedWith({ questions: { "acme-demo-101-2": { ...SAMPLES.choice, askedAt: refusedAt } }, inbox: [refused] });

  test("says why the answer before it was not taken, with that answer's words", async () => {
    mountApp({ fixture: askedAgain });
    const card = await screen.findByTestId("question-acme-demo-101-2");

    const note = within(card).getByText('Your answer "Next to the search box" was not taken: answer one of the options');
    expect(note.tagName).toBe("P");
    // Under the title, before the options, so it is read first.
    const options = within(card).getByRole("radiogroup");
    expect(note.compareDocumentPosition(options) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  test("a Question asked for the first time says nothing of a refusal", async () => {
    mountApp({ fixture: seedWith() });
    const card = await screen.findByTestId("question-acme-demo-101-1");

    expect(within(card).queryByText(/was not taken/)).toBeNull();
  });
});

describe("a choice's options are a radio group", () => {
  test("named by the Question, each option a radio, the recommended one the tab stop", async () => {
    mountApp({ fixture: seedWith() });
    const card = await screen.findByTestId("question-acme-demo-101-1");

    const group = within(card).getByRole("radiogroup", { name: SAMPLES.choice.question });
    const radios = within(group).getAllByRole("radio");
    expect(radios.map((radio) => radio.textContent)).toEqual([
      "AAbove the table, right-alignedRECOMMENDED",
      "BIn the table footer",
      "CIn the row actions menu",
    ]);
    expect(radios.map((radio) => radio.getAttribute("aria-checked"))).toEqual(["false", "false", "false"]);
    expect(radios.map((radio) => radio.tabIndex)).toEqual([0, -1, -1]);
    // The hooks the app's end-to-end specs press stay on each option.
    expect(radios.map((radio) => [radio.dataset["action"], radio.dataset["option"]])).toEqual([
      ["answer", "0"],
      ["answer", "1"],
      ["answer", "2"],
    ]);
    // The free answer promises nothing: a merge ask, a pick or a reviewer refuse other words.
    expect(within(card).getByRole<HTMLInputElement>("textbox", { name: "Free answer" }).placeholder).toBe("");
  });

  test("the arrow keys move the focus and the tab stop and send nothing; a press sends the option", async () => {
    const app = mountApp({ fixture: seedWith() });
    const card = await screen.findByTestId("question-acme-demo-101-1");
    const radios = within(card).getAllByRole("radio");
    radios[0]!.focus();

    fireEvent.keyDown(radios[0]!, { key: "ArrowDown" });
    expect(document.activeElement).toBe(radios[1]);
    await waitFor(() => expect(radios.map((radio) => radio.tabIndex)).toEqual([-1, 0, -1]));
    fireEvent.keyDown(radios[1]!, { key: "ArrowUp" });
    fireEvent.keyDown(radios[0]!, { key: "ArrowUp" });
    expect(document.activeElement).toBe(radios[2]);
    fireEvent.keyDown(radios[2]!, { key: "Home" });
    expect(document.activeElement).toBe(radios[0]);
    fireEvent.keyDown(radios[0]!, { key: "End" });
    expect(document.activeElement).toBe(radios[2]);
    expect(docsWritten(app)).toEqual([]);

    // A press is the answer, as it was: one press, one answer doc.
    await act(async () => fireEvent.click(radios[2]!));
    expect(docsWritten(app)).toMatchObject([{ kind: "answer", question: "acme-demo-101-1", answer: SAMPLES.choice.options[2] }]);
  });

  test("the option on its way is checked while the card is locked", async () => {
    const app = mountApp({ fixture: seedWith() });
    const card = await screen.findByTestId("question-acme-demo-101-1");
    const checked = () => within(card).getAllByRole("radio").map((radio) => radio.getAttribute("aria-checked"));
    const release = app.transport.hold();

    fireEvent.click(within(card).getAllByRole("radio")[1]!);

    await waitFor(() => expect(checked()).toEqual(["false", "true", "false"]));
    expect(within(card).getAllByRole<HTMLButtonElement>("radio").every((radio) => radio.disabled)).toBe(true);
    release();
    await screen.findByTestId("row-acme-demo-101-1");
  });

  test("a send that fails leaves no option checked", async () => {
    mountApp({ fixture: seedWith(), failNext: "io" });
    const card = await screen.findByTestId("question-acme-demo-101-1");

    await act(async () => fireEvent.click(within(card).getAllByRole("radio")[1]!));

    await waitFor(() => expect(within(card).getAllByRole<HTMLButtonElement>("radio")[1]!.disabled).toBe(false));
    expect(within(card).getAllByRole("radio").map((radio) => radio.getAttribute("aria-checked"))).toEqual(["false", "false", "false"]);
  });

  test("a confirm's options stay buttons, and a choice with no options has no group", async () => {
    mountApp({
      fixture: seedWith({ questions: { "acme-demo-101-2": SAMPLES.confirm, "acme-demo-101-3": { ...SAMPLES.choice, options: [], recommended: null } } }),
    });
    const confirm = await screen.findByTestId("question-acme-demo-101-2");
    const open = screen.getByTestId("question-acme-demo-101-3");

    expect(within(confirm).queryByRole("radiogroup")).toBeNull();
    expect(confirm.querySelectorAll('button[data-action="answer"]')).toHaveLength(SAMPLES.confirm.options.length);
    expect(within(open).queryByRole("radiogroup")).toBeNull();
    expect(within(open).getByRole<HTMLInputElement>("textbox", { name: "Free answer" }).placeholder).toBe("");
  });
});

// Issue #62: a Worker's yes or no is a choice of Yes and No, one press the answer, then Other, a radio that opens the free
// answer with its paperclip; nothing is sent until the user's own words.
describe("a Worker's yes or no offers Yes, No and Other", () => {
  const worker: Question = { ...(questionChoiceWorkerJson as Question), item: "acme-demo-101" } as Question;
  const mountWorker = () => mountApp({ fixture: seedWith({ questions: { "acme-demo-101-2": worker } }) });
  const radiosOf = (card: HTMLElement) => within(card).getAllByRole<HTMLButtonElement>("radio");

  test("Yes and No are the radios before Other, Yes recommended, no field and no clarify until Other", async () => {
    mountWorker();
    const card = await screen.findByTestId("question-acme-demo-101-2");

    expect(radiosOf(card).map((radio) => radio.textContent)).toEqual(["AYesRECOMMENDED", "BNo", "COther"]);
    expect(radiosOf(card).map((radio) => radio.getAttribute("aria-checked"))).toEqual(["false", "false", "false"]);
    expect(radiosOf(card).map((radio) => radio.tabIndex)).toEqual([0, -1, -1]);
    expect(within(card).queryByRole("textbox")).toBeNull();
    expect(within(card).queryByRole("button", { name: "I need to clarify" })).toBeNull();
  });

  test("one press on Yes sends Yes", async () => {
    const app = mountWorker();
    const card = await screen.findByTestId("question-acme-demo-101-2");

    await act(async () => fireEvent.click(radiosOf(card)[0]!));

    expect(docsWritten(app)).toMatchObject([{ kind: "answer", question: "acme-demo-101-2", answer: "Yes", attachments: [] }]);
  });

  test("Other is checked and opens the free answer with its paperclip, focused; Send sends the user's words", async () => {
    const app = mountWorker();
    const card = await screen.findByTestId("question-acme-demo-101-2");

    await act(async () => fireEvent.click(radiosOf(card)[2]!));

    expect(docsWritten(app)).toEqual([]);
    expect(radiosOf(card).map((radio) => radio.getAttribute("aria-checked"))).toEqual(["false", "false", "true"]);
    const field = within(card).getByRole<HTMLInputElement>("textbox", { name: "Free answer" });
    await waitFor(() => expect(document.activeElement).toBe(field));
    expect(card.querySelector("#attach-acme-demo-101-2")).not.toBeNull();
    fireEvent.change(field, { target: { value: "File it, but leave #101 unblocked" } });
    await act(async () => fireEvent.click(within(card).getByRole("button", { name: "Send" })));

    expect(docsWritten(app)).toMatchObject([{ kind: "answer", question: "acme-demo-101-2", answer: "File it, but leave #101 unblocked" }]);
  });

  test("a press on No after Other unchecks Other and sends No", async () => {
    const app = mountWorker();
    const card = await screen.findByTestId("question-acme-demo-101-2");
    await act(async () => fireEvent.click(radiosOf(card)[2]!));
    const release = app.transport.hold();

    fireEvent.click(radiosOf(card)[1]!);

    await waitFor(() => expect(radiosOf(card).map((radio) => radio.getAttribute("aria-checked"))).toEqual(["false", "true", "false"]));
    release();
    await screen.findByTestId("row-acme-demo-101-2");
    expect(docsWritten(app)).toMatchObject([{ answer: "No" }]);
  });
});

// Issue #25: the card marks the option Jarvis recommends (its RECOMMENDED tag, and the radio group's first stop on the
// phone and the desktop alike), and a ? beside it opens why and its evidence in the card, on a click, a tap or the
// keyboard: a phone has no hover. The evidence then sits under its option, not loose under the options.
describe("the recommended option says why", () => {
  const rated: Question = {
    ...SAMPLES.choice,
    options: ["In the table footer", "In the row actions menu", "Above the table, right-aligned"],
    recommended: "Above the table, right-aligned",
  };
  const helpOf = (card: HTMLElement) => card.querySelector<HTMLElement>("[data-part=help]");

  test("the recommended option is tagged, is the first stop, and its ? opens why and the evidence", async () => {
    mountApp({ fixture: seedWith({ questions: { "acme-demo-101-2": rated } }) });
    const card = await screen.findByTestId("question-acme-demo-101-2");
    const radios = within(card).getAllByRole("radio");
    expect(radios.map((radio) => radio.textContent?.endsWith("RECOMMENDED"))).toEqual([false, false, true]);
    expect(radios.map((radio) => radio.tabIndex)).toEqual([-1, -1, 0]);

    const toggle = within(card).getByRole("button", { name: "Help: the recommendation" });
    const help = helpOf(card)!;
    expect(toggle.getAttribute("aria-describedby")).toBe(help.id);
    expect(help.matches(":popover-open")).toBe(false);
    // The evidence is the recommendation's: it is in its help, and no loose line repeats it under the options.
    expect(within(card).getAllByText(SAMPLES.choice.evidence).map((line) => help.contains(line))).toEqual([true]);

    await userEvent.click(toggle);
    expect(help.matches(":popover-open")).toBe(true);
    expect(help.textContent).toBe(`${SAMPLES.choice.why}${SAMPLES.choice.evidence}`);
    // The ? and its words sit with the recommended option.
    const holder = toggle.closest("[data-part=recommendation]")!;
    expect([holder.contains(radios[2]!), holder.contains(help), holder.contains(radios[0]!)]).toEqual([true, true, false]);

    // The keyboard closes and opens it too.
    toggle.focus();
    await userEvent.keyboard("{Enter}");
    expect(help.matches(":popover-open")).toBe(false);
    await userEvent.keyboard(" ");
    expect(help.matches(":popover-open")).toBe(true);
  });

  test("a yes/no confirm marks its recommended Yes, with why", async () => {
    mountApp({ fixture: seedWith({ questions: { "acme-demo-101-2": SAMPLES.confirm } }) });
    const card = await screen.findByTestId("question-acme-demo-101-2");
    const options = [...card.querySelectorAll<HTMLButtonElement>('button[data-action="answer"]')];
    expect(options.map((option) => option.textContent)).toEqual(["AYesRECOMMENDED", "BNo"]);

    await userEvent.click(within(card).getByRole("button", { name: "Help: the recommendation" }));
    expect(helpOf(card)?.textContent).toBe(`${SAMPLES.confirm.why}${SAMPLES.confirm.evidence}`);
  });

  test("a card asked before the why marks the option its recommendation starts with and keeps its evidence line", async () => {
    const stored: Question = { ...rated, recommended: "above the table, right-aligned, beside Filter.", why: undefined };
    mountApp({ fixture: seedWith({ questions: { "acme-demo-101-2": stored } }) });
    const card = await screen.findByTestId("question-acme-demo-101-2");

    expect(within(card).getAllByRole("radio").map((radio) => radio.tabIndex)).toEqual([-1, -1, 0]);
    expect(within(card).getAllByRole("radio")[2]!.textContent).toBe("CAbove the table, right-alignedRECOMMENDED");
    expect(within(card).queryByRole("button", { name: "Help: the recommendation" })).toBeNull();
    expect(within(card).getByText(SAMPLES.choice.evidence).tagName).toBe("P");
  });
});

// P2 Task 15 (board 5.13, D1 of the plain words): the ceiling card is "Stronger model?", the window card "Usage". The
// ids are the engine's (`ceiling-<item>-<k>`, `usage-<item>-<k>`); the window card's `window` is Task 8's field.
describe("the plain-word cards (board 5.13)", () => {
  const ceiling = {
    ...SAMPLES.choice,
    question: "#101 stopped on opus: the migration conflicts with #29. Try once on fable?",
    recommended: "Leave it blocked",
    evidence: 'No agent goes above the highest model without your Yes. "Try once" is for this Item only.',
    options: ["Leave it blocked", "Try once on fable"],
  };
  // `window` is the engine's Task 8 field (`WindowFacts`).
  const usage: Question = {
    ...SAMPLES.confirm,
    question: "The week is at 85 %. Start #101 on opus anyway?",
    recommended: null,
    evidence: "resets Wed 07:36",
    options: ["Yes", "No, wait for the reset"],
    draft: null,
    window: { span: "7 days", percent: 85 },
  };
  const mount = (id: string, question: Question) =>
    mountApp({ fixture: seeded({ items: { "acme-demo-101": item() }, questions: { [id]: question } }) });

  test("the_ceiling_card_is_stronger_model", async () => {
    mount("ceiling-acme-demo-101-1", ceiling);
    const card = await screen.findByTestId("question-ceiling-acme-demo-101-1");
    const head = card.firstElementChild as HTMLElement;
    expect(head.textContent).toContain("STRONGER MODEL? · #101 · acme/demo");
    expect(card.textContent).not.toContain("QUESTION");
    // It stays a gold question: colour says who acts, the head word says what.
    expect(card.className).toContain("border-state-question");
    expect(within(card).getAllByRole("radio").map((radio) => radio.textContent)).toEqual(["ALeave it blockedRECOMMENDED", "BTry once on fable"]);
    expect(card.textContent).toContain('No agent goes above the highest model without your Yes. "Try once" is for this Item only.');
    expect(within(card).queryByRole("meter")).toBeNull();
    // The ceiling card keeps its free answer, as board 5.13 draws it.
    expect(within(card).getByLabelText("Free answer")).toBeTruthy();
  });

  test("the_plain_word_cards_head_has_no_open_question_count (D13 U4 B)", async () => {
    mountApp({
      fixture: seeded({
        items: { "acme-demo-101": item() },
        questions: { "ceiling-acme-demo-101-1": ceiling, "usage-acme-demo-101-1": usage, "acme-demo-101-7": { ...SAMPLES.confirm, item: "acme-demo-101" } as Question },
      }),
    });
    for (const id of ["ceiling-acme-demo-101-1", "usage-acme-demo-101-1"]) {
      const head = (await screen.findByTestId(`question-${id}`)).firstElementChild!.textContent!;
      expect(head).not.toMatch(/\d+ of \d+/i);
    }
  });

  test("the_usage_card_has_its_bar_and_reset", async () => {
    mount("usage-acme-demo-101-1", usage);
    const card = await screen.findByTestId("question-usage-acme-demo-101-1");
    expect(card.firstElementChild?.textContent).toContain("USAGE · #101 · acme/demo");
    expect(within(card).getByText("The week is at 85 %. Start #101 on opus anyway?")).toBeTruthy();
    expect([...card.querySelectorAll("[data-action=answer]")].map((option) => option.textContent)).toEqual(["AYes", "BNo, wait for the reset"]);
    const meter = within(card).getByRole("meter", { name: "7 days" });
    expect(meter.getAttribute("aria-valuenow")).toBe("85");
    expect(meter.textContent).toContain("85 %");
    // The reset time is the card's evidence, under the bar.
    const evidence = within(card).getByText("resets Wed 07:36");
    expect(meter.compareDocumentPosition(evidence) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    // It is a confirm: no clarify. Its free answer is the next test's (P3 Task 17).
    expect(within(card).queryByRole("button", { name: "I need to clarify" })).toBeNull();
  });

  // P2's gap, folded into P3 (Tasks 7 and 17): the Usage card keeps its free answer, as every Question does (spec §5.5),
  // so the user can say more than Yes or No; the engine reads Yes and No, and asks again on other words.
  test("the_usage_card_shows_its_free_answer", async () => {
    const app = mount("usage-acme-demo-101-1", usage);
    const card = await screen.findByTestId("question-usage-acme-demo-101-1");
    const field = within(card).getByLabelText("Free answer");
    fireEvent.change(field, { target: { value: "Start it on sonnet instead" } });
    await act(async () => fireEvent.click(within(card).getByRole("button", { name: "Send" })));
    await waitFor(() =>
      expect(app.transport.sent.flatMap((request) => (request.type === "inbox.add" && request.doc.kind === "answer" ? [request.doc.answer] : []))).toEqual(["Start it on sonnet instead"]),
    );
  });

  test("a usage card of an older engine has no bar, and a five-hour window says 5 hours", async () => {
    mount("usage-acme-demo-101-1", { ...usage, window: undefined } as Question);
    const card = await screen.findByTestId("question-usage-acme-demo-101-1");
    expect(card.firstElementChild?.textContent).toContain("USAGE");
    expect(within(card).queryByRole("meter")).toBeNull();
    unmountAll();
    mount("usage-acme-demo-101-1", { ...usage, window: { span: "5 hours", percent: 62 } } as Question);
    expect(within(await screen.findByTestId("question-usage-acme-demo-101-1")).getByRole("meter", { name: "5 hours" })).toBeTruthy();
  });
});
