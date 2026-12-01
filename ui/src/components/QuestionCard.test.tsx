import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, describe, expect, test } from "vitest";
import ceilingJson from "../../../fixtures/samples/question-choice-ceiling.json";
import gateJson from "../../../fixtures/samples/question-confirm-gate.json";
import askMeJson from "../../../fixtures/samples/question-confirm-ask-me.json";
import failJson from "../../../fixtures/samples/question-choice-fail.json";
import cleanUpJson from "../../../fixtures/samples/question-choice-clean-up.json";
import disputeJson from "../../../fixtures/samples/question-choice-dispute.json";
import splitJson from "../../../fixtures/samples/question-choice-split.json";
import mergeJson from "../../../fixtures/samples/question-choice-merge.json";
import usageJson from "../../../fixtures/samples/question-confirm-usage.json";
import pickJson from "../../../fixtures/samples/question-choice-pick.json";
import planJson from "../../../fixtures/samples/question-plan.json";
import type { ItemId } from "../protocol/generated/ItemId";
import type { Question } from "../protocol/generated/Question";
import type { Request } from "../protocol/generated/Request";
import "../index.css";
import { mountApp, SAMPLES, seeded, seedWith, unmountAll, wakeAt, type Mounted, type QuestionOf } from "./test-support";

afterEach(unmountAll);

/** The sample run, item 101 and its open choice Question 101-1. */
const SEED = seedWith();

function adds(app: Mounted): Extract<Request, { type: "inbox.add" }>[] {
  return app.transport.sent.filter((request): request is Extract<Request, { type: "inbox.add" }> => request.type === "inbox.add");
}

function option(id: string, index: number): HTMLButtonElement {
  const button = screen.getByTestId(`question-${id}`).querySelector<HTMLButtonElement>(`[data-action="answer"][data-option="${index}"]`);
  if (!button) {
    throw new Error(`no option ${index} on ${id}`);
  }
  return button;
}

test("writes the chosen option as the answer", async () => {
  const app = mountApp({ fixture: SEED });
  await screen.findByTestId("question-acme-demo-101-1");

  await act(async () => fireEvent.click(option("acme-demo-101-1", 1)));

  expect(adds(app).map(({ doc }) => doc)).toEqual([
    expect.objectContaining({ kind: "answer", question: "acme-demo-101-1", answer: "In the table footer", doneAt: null }),
  ]);
});

test("writes the free text as the answer", async () => {
  const app = mountApp({ fixture: SEED });
  const card = await screen.findByTestId("question-acme-demo-101-1");
  const field = within(card).getByRole("textbox", { name: "Free answer" });

  await userEvent.type(field, "  Next to the filter  ");
  await userEvent.click(within(card).getByRole("button", { name: "Send" }));

  await waitFor(() => expect(adds(app)).toHaveLength(1));
  expect(adds(app)[0]?.doc).toMatchObject({ kind: "answer", question: "acme-demo-101-1", answer: "Next to the filter" });
});

test("an answer to an earlier question with the same id leaves the new one open", async () => {
  const earlier = { ...SAMPLES.answer, questionAskedAt: "2026-10-27T09:30:00Z", at: wakeAt(600_000) };
  mountApp({ fixture: seedWith({ inbox: [earlier] }) });

  expect(await screen.findByTestId("question-acme-demo-101-1")).toBeTruthy();
  expect(screen.queryByTestId("row-acme-demo-101-1")).toBeNull();
});

test("takes a card out of the column once a snapshot closes its Question, so none of its options can answer", async () => {
  // A card shows only while its Question is open, which is what this pins.
  const app = mountApp({ fixture: SEED });
  await screen.findByTestId("question-acme-demo-101-1");

  act(() => app.transport.apply({ questions: { "acme-demo-101-1": { __delete__: true } } }));

  await waitFor(() => expect(screen.queryByTestId("question-acme-demo-101-1")).toBeNull());
  expect(document.querySelector('[data-action="answer"][data-question="acme-demo-101-1"]')).toBeNull();
  expect(adds(app)).toEqual([]);
});

test("shows a refused write in the banner and keeps the card open", async () => {
  const app = mountApp({ fixture: SEED, failNext: "io" });
  await screen.findByTestId("question-acme-demo-101-1");

  await act(async () => fireEvent.click(option("acme-demo-101-1", 0)));

  expect((await screen.findByTestId("banner")).textContent).toBe("Answer not sent: injected failure");
  expect(adds(app)).toHaveLength(1);
  expect(screen.getByTestId("question-acme-demo-101-1")).toBeTruthy();
  expect(option("acme-demo-101-1", 0).disabled).toBe(false);
  expect(app.playerFake.said).toEqual([]);
});

test("stacks every open question card, newest first", async () => {
  mountApp({
    fixture: seedWith({
      questions: { "acme-demo-101-2": { ...SAMPLES.choice, question: "Which label does the button get?", askedAt: "2026-10-28T09:35:00Z" } },
    }),
  });
  await screen.findByTestId("question-acme-demo-101-2");

  const cards = [...screen.getByTestId("question-acme-demo-101-2").parentElement!.querySelectorAll("[data-testid^='question-']")];
  expect(cards.map((card) => card.getAttribute("data-testid"))).toEqual(["question-acme-demo-101-2", "question-acme-demo-101-1"]);
  expect(cards[0]?.textContent).toContain("QUESTION 1 of 2");
  expect(cards[1]?.textContent).toContain("QUESTION 2 of 2");
});

test("sends one answer per question while the write is in flight", async () => {
  const app = mountApp({ fixture: SEED, failNext: "io" });
  await screen.findByTestId("question-acme-demo-101-1");
  const release = app.transport.hold();

  await act(async () => {
    fireEvent.click(option("acme-demo-101-1", 0));
    fireEvent.click(option("acme-demo-101-1", 0));
  });
  const locked = option("acme-demo-101-1", 0).disabled;
  await act(async () => release());

  expect(adds(app)).toHaveLength(1);
  expect(locked).toBe(true);
  await waitFor(() => expect(option("acme-demo-101-1", 0).disabled).toBe(false));
});

test("leaves out an empty evidence paragraph", async () => {
  // The protocol's `evidence` is a string: empty is none.
  mountApp({ fixture: seeded({ questions: { "acme-demo-101-1": { ...SAMPLES.choice, evidence: "" } } }) });
  const card = await screen.findByTestId("question-acme-demo-101-1");

  // The recommended option's help (issue #25) is its why alone.
  expect([...card.querySelectorAll("p:not([data-part=help])")].map((paragraph) => paragraph.textContent)).toEqual([]);
  expect(card.querySelector("[data-part=help]")?.textContent).toBe(SAMPLES.choice.why);
});

test("labels the question card with repo-n", async () => {
  mountApp({ fixture: SEED });
  const card = await screen.findByTestId("question-acme-demo-101-1");

  expect(card.firstElementChild?.firstElementChild?.textContent).toBe("QUESTION · demo-101");
});

test("escapes the text of a db document", async () => {
  mountApp({ fixture: seeded({ questions: { "acme-demo-101-1": { ...SAMPLES.choice, question: "<img src=x onerror=alert(1)>" } } }) });
  const card = await screen.findByTestId("question-acme-demo-101-1");

  expect(card.querySelector("img")).toBeNull();
  expect(within(card).getByRole("heading").textContent).toBe("<img src=x onerror=alert(1)>");
});

describe("final review", () => {
  test("renders a run question without an item or a repo", async () => {
    mountApp({ fixture: seeded({ questions: { "run-1": { ...SAMPLES.choice, item: null, repo: "" } } }) });
    const card = await screen.findByTestId("question-run-1");

    expect(card.firstElementChild?.firstElementChild?.textContent).toBe("QUESTION · run");
  });
});

describe("fix wave 2", () => {
  test("moves the focus to the row of the answered question", async () => {
    mountApp({ fixture: SEED });
    await screen.findByTestId("question-acme-demo-101-1");

    await act(async () => fireEvent.click(option("acme-demo-101-1", 0)));

    const row = await screen.findByTestId("row-acme-demo-101-1");
    await waitFor(() => expect(document.activeElement).toBe(within(row).getByRole("button")));
    expect(document.activeElement?.id).toBe("toggle-acme-demo-101-1");
  });

  test("moves the focus to the row also when the write resolves before the snapshot", async () => {
    const app = mountApp({ fixture: SEED });
    await screen.findByTestId("question-acme-demo-101-1");
    const land = app.transport.replyFirst();

    await act(async () => fireEvent.click(option("acme-demo-101-1", 0)));
    await waitFor(() => expect(app.playerFake.said).toHaveLength(1));
    // The reply is in; the snapshot that closes the card is not.
    expect(screen.getByTestId("question-acme-demo-101-1")).toBeTruthy();
    await act(async () => land());

    const row = await screen.findByTestId("row-acme-demo-101-1");
    await waitFor(() => expect(document.activeElement).toBe(within(row).getByRole("button")));
    expect(adds(app)).toHaveLength(1);
  });
});

// The start cards and the old gate are `StartCard.test.tsx`'s (P3 Task 15); a plain confirm stays a plain card.
test("a_confirm_without_items_shows_no_rows", async () => {
  const app = mountApp({ fixture: seedWith({ questions: { "acme-demo-101-2": SAMPLES.confirm } }) });
  const card = await screen.findByTestId("question-acme-demo-101-2");

  expect(within(card).queryByRole("list", { name: "Start rows" })).toBeNull();
  await act(async () => fireEvent.click(option("acme-demo-101-2", 0)));
  expect(adds(app)[0]?.doc).toMatchObject({ kind: "answer", answer: "Yes" });
  expect(adds(app)[0]?.doc).not.toHaveProperty("leftOut");
});

// Rater plan Task 11: the routing's cards are the Question kinds the HUD has (spec §8.6, §8.7, §4).
describe("the ceiling, window and doubt cards", () => {
  test("the_ceiling_and_window_cards_render_as_choice_and_confirm", async () => {
    const questions = { "ceiling-acme-demo-101-1": ceilingJson as Question, "usage-acme-demo-101-1": usageJson as Question };
    mountApp({ fixture: seeded({ items: { "acme-demo-101": SAMPLES.item }, questions }) });
    const ceiling = await screen.findByTestId("question-ceiling-acme-demo-101-1");
    const usage = await screen.findByTestId("question-usage-acme-demo-101-1");

    expect(within(ceiling).getByRole("radiogroup", { name: ceilingJson.question }).textContent).toContain("Try once on fable/high");
    // The billing sentence the engine sends rides in the evidence.
    expect(ceiling.textContent).toContain("A fable call can bill usage credits without asking, on plans where fable usage does.");
    expect(within(usage).getByRole("button", { name: /Yes$/ })).toBeTruthy();
    expect(within(usage).getByRole("button", { name: /No, wait for the reset$/ })).toBeTruthy();
    expect(usage.textContent).toContain("resets 2026-11-15 09:00");
  });

  test("the_usage_card_draws_the_engines_options_and_typed_window (Task 8, Ruling R26)", async () => {
    const app = mountApp({ fixture: seeded({ items: { "acme-demo-101": SAMPLES.item }, questions: { "usage-acme-demo-101-1": usageJson as Question } }) });
    const usage = await screen.findByTestId("question-usage-acme-demo-101-1");

    // The bar is the Question's typed `window`, not read from its words.
    const meter = within(usage).getByRole("meter", { name: usageJson.window.span });
    expect(meter.getAttribute("aria-valuenow")).toBe(String(usageJson.window.percent));
    // A confirm with custom options: each is drawn, in the engine's words, and is the answer.
    expect([...usage.querySelectorAll("[data-action=answer]")].map((button) => button.textContent)).toEqual(["AYes", "BNo, wait for the reset"]);
    await act(async () => fireEvent.click(option("usage-acme-demo-101-1", 1)));
    expect(adds(app)[0]?.doc).toMatchObject({ kind: "answer", question: "usage-acme-demo-101-1", answer: "No, wait for the reset" });
  });

  test("the_ceiling_cards_options_are_leave_it_blocked_and_try_once", async () => {
    const app = mountApp({ fixture: seeded({ items: { "acme-demo-101": SAMPLES.item }, questions: { "ceiling-acme-demo-101-1": ceilingJson as Question } }) });
    const ceiling = await screen.findByTestId("question-ceiling-acme-demo-101-1");

    expect(within(ceiling).getAllByRole("radio").map((radio) => radio.textContent)).toEqual(["ALeave it blockedRECOMMENDED", "BTry once on fable/high"]);
    await act(async () => fireEvent.click(option("ceiling-acme-demo-101-1", 1)));
    expect(adds(app)[0]?.doc).toMatchObject({ kind: "answer", question: "ceiling-acme-demo-101-1", answer: "Try once on fable/high" });
  });
});

// User-flow P4 Task 16 (D10, D11, D23): the Ask me card is today's gold confirm, the failure card today's gold choice with
// board 5.14's blocked reason line, each with the options the engine sent.
describe("the Ask me and failure cards", () => {
  const GOLD = "rgb(242, 184, 75)";
  const RED = "rgb(255, 90, 102)";
  const ITEM = { ...SAMPLES.item, n: 15, title: "Fix total rounding" };

  test("the_ask_me_card_offers_run_skip_stop", async () => {
    const app = mountApp({ fixture: seeded({ items: { "acme-demo-15": ITEM }, questions: { "acme-demo-15-ask-8-1": askMeJson as Question } }) });
    const card = await screen.findByTestId("question-acme-demo-15-ask-8-1");

    expect(getComputedStyle(card).borderTopColor).toBe(GOLD);
    expect(card.firstElementChild?.firstElementChild?.textContent).toMatch(/^QUESTION/);
    expect(within(card).getByRole("heading").textContent).toBe("Run Checks for #15?");
    expect([...card.querySelectorAll("[data-action=answer]")].map((button) => button.textContent)).toEqual(["ARun itRECOMMENDED", "BSkip it", "CStop"]);
    expect(card.textContent).toContain("This step is set to Ask me.");
    // Ruling R10: its options are its answers: no free answer, no "I need to clarify".
    expect(within(card).queryByRole("textbox")).toBeNull();
    expect(within(card).queryByRole("button", { name: /clarify/i })).toBeNull();
    await act(async () => fireEvent.click(option("acme-demo-15-ask-8-1", 1)));
    expect(adds(app)[0]?.doc).toMatchObject({ kind: "answer", question: "acme-demo-15-ask-8-1", answer: "Skip it" });
  });

  test("an Ask me card draws only the options the engine sent: step 14 has no Stop", async () => {
    const afterMerge = { ...askMeJson, question: "Run After the merge for #15?", options: ["Run it", "Skip it"] } as Question;
    mountApp({ fixture: seeded({ items: { "acme-demo-15": ITEM }, questions: { "acme-demo-15-ask-14-1": afterMerge } }) });
    const card = await screen.findByTestId("question-acme-demo-15-ask-14-1");
    expect([...card.querySelectorAll("[data-action=answer]")].map((button) => button.textContent)).toEqual(["ARun itRECOMMENDED", "BSkip it"]);
  });

  test("the_failure_card_offers_retry_skip_leave_blocked", async () => {
    const app = mountApp({ fixture: seeded({ items: { "acme-demo-15": ITEM }, questions: { "fail-acme-demo-15-1": failJson as Question } }) });
    const card = await screen.findByTestId("question-fail-acme-demo-15-1");

    expect(getComputedStyle(card).borderTopColor).toBe(GOLD);
    // The step in the title, the reason on board 5.14's blocked line under it, in red.
    expect(within(card).getByRole("heading").textContent).toBe("Checks failed");
    const reason = card.querySelector<HTMLElement>("[data-part=fail-reason]")!;
    expect(reason.textContent).toBe("checks still fail: npm test");
    expect(getComputedStyle(reason).color).toBe(RED);
    expect(within(card).getAllByRole("radio").map((radio) => radio.textContent)).toEqual(["ARetry", "BSkip this step", "CLeave it blocked"]);
    // Ruling R10: no free answer and no "I need to clarify", as MERGE? and clean-up.
    expect(within(card).queryByRole("textbox")).toBeNull();
    expect(within(card).queryByRole("button", { name: /clarify/i })).toBeNull();
    await act(async () => fireEvent.click(option("fail-acme-demo-15-1", 2)));
    expect(adds(app)[0]?.doc).toMatchObject({ kind: "answer", question: "fail-acme-demo-15-1", answer: "Leave it blocked" });
  });

  test("the dispute card shows the finding and the worker's reason, each option over its example, and takes the user's own words (issue #31)", async () => {
    const app = mountApp({ fixture: seeded({ items: { "acme-demo-15": ITEM }, questions: { "dispute-acme-demo-15-1": disputeJson as Question } }) });
    const card = await screen.findByTestId("question-dispute-acme-demo-15-1");

    // Gold: the user acts.
    expect(getComputedStyle(card).borderTopColor).toBe(GOLD);
    expect(within(card).getByRole("heading").textContent).toBe("The worker disputes a review finding. Who is right?");
    const facts = card.querySelector<HTMLElement>("[data-part=dispute]")!;
    expect([...facts.querySelectorAll("dt")].map((term) => term.textContent)).toEqual(["Finding", "Reviewer", "Found by", "Worker"]);
    expect([...facts.querySelectorAll("dd")].map((value) => value.textContent)).toEqual([
      "Important · CHANGELOG.md:12",
      "The entry belongs under 1.4.0, the version this change ships in.",
      "claude",
      "v1.4.0 is tagged: `git tag --list v1.4.0` prints it, so the entry goes under 1.5.0 (CHANGELOG.md:3).",
    ]);
    const radios = within(card).getAllByRole("radio");
    expect(radios.map((radio) => radio.querySelector("[data-part=approach-name]")?.textContent)).toEqual([
      "Worker is right: drop this finding",
      "Reviewer is right: apply it",
    ]);
    expect(radios.map((radio) => radio.querySelector("[data-part=approach-note]")?.textContent)).toEqual(disputeJson.notes);
    expect(card.textContent).toContain("Or answer in your own words: the worker and the next review read your answer.");
    // Its free answer is the user's own ruling; the engine refuses a clarify.
    expect(within(card).queryByRole("button", { name: /clarify/i })).toBeNull();
    await userEvent.type(within(card).getByRole("textbox", { name: "Free answer" }), "Put it under 1.5.0.");
    await userEvent.click(within(card).getByRole("button", { name: "Send" }));
    await waitFor(() => expect(adds(app)).toHaveLength(1));
    expect(adds(app)[0]?.doc).toMatchObject({ kind: "answer", question: "dispute-acme-demo-15-1", answer: "Put it under 1.5.0." });
  });

  test("the split card shows the sub-issue its Yes makes and the text it copies, Yes recommended (issue #37)", async () => {
    const app = mountApp({ fixture: seeded({ items: { "acme-demo-15": ITEM }, questions: { "split-acme-demo-15-1": splitJson as Question } }) });
    const card = await screen.findByTestId("question-split-acme-demo-15-1");

    // Gold: the user acts.
    expect(getComputedStyle(card).borderTopColor).toBe(GOLD);
    expect(within(card).getByRole("heading").textContent).toBe("Split your part of #15 into a sub-issue?");
    const facts = card.querySelector<HTMLElement>("[data-part=split]")!;
    expect([...facts.querySelectorAll("dt")].map((term) => term.textContent)).toEqual(["Sub-issue", "Assigned"]);
    expect([...facts.querySelectorAll("dd")].map((value) => value.textContent)).toEqual(["Use a read-only key for the audit frame", "you"]);
    expect(card.textContent).toContain("Your part of #15, from a comment by @bob:");
    expect(card.textContent).toContain("#15 waits for acme/demo#31; this part is yours to start now.");
    await act(async () => fireEvent.click(option("split-acme-demo-15-1", 0)));
    expect(adds(app)[0]?.doc).toMatchObject({ kind: "answer", question: "split-acme-demo-15-1", answer: "Yes, make the sub-issue" });
  });

  test("a dispute card's option is the answer, sent as written", async () => {
    const app = mountApp({ fixture: seeded({ items: { "acme-demo-15": ITEM }, questions: { "dispute-acme-demo-15-1": disputeJson as Question } }) });
    await screen.findByTestId("question-dispute-acme-demo-15-1");
    await act(async () => fireEvent.click(option("dispute-acme-demo-15-1", 0)));
    expect(adds(app)[0]?.doc).toMatchObject({ kind: "answer", question: "dispute-acme-demo-15-1", answer: "Worker is right: drop this finding" });
  });

  test("a failure card on a Required step draws no Skip this step", async () => {
    const implement = { ...failJson, question: "Implement, tests first failed: the agent is blocked", options: ["Retry", "Leave it blocked"] } as Question;
    mountApp({ fixture: seeded({ items: { "acme-demo-15": ITEM }, questions: { "fail-acme-demo-15-2": implement } }) });
    const card = await screen.findByTestId("question-fail-acme-demo-15-2");
    expect(within(card).getByRole("heading").textContent).toBe("Implement, tests first failed");
    expect(within(card).getAllByRole("radio").map((radio) => radio.textContent)).toEqual(["ARetry", "BLeave it blocked"]);
  });
});

/*
 * Task 16: each card wears its kind's colour (board 0.2 c, `flow.css` `.card.k-*`), and its head's first word is
 * the kind's (R17). The head is the card's first child: its label, then its time.
 */
describe("the card's kind", () => {
  const GOLD = "rgb(242, 184, 75)";
  const VIOLET = "rgb(195, 155, 255)";
  const GREEN = "rgb(91, 227, 154)";

  function headOf(card: HTMLElement): { label: HTMLElement; time: HTMLElement } {
    const [label, time] = [...(card.firstElementChild?.children ?? [])] as HTMLElement[];
    return { label: label!, time: time! };
  }

  test("a plan question is a plan card and its head starts with PLAN", async () => {
    const plan: Question = { ...(planJson as Question), item: "acme-demo-101" as ItemId };
    mountApp({ fixture: seeded({ items: { "acme-demo-101": SAMPLES.item }, questions: { "acme-demo-101-plan-1": plan } }) });
    const card = await screen.findByTestId("question-acme-demo-101-plan-1");
    const { label, time } = headOf(card);

    expect(label.textContent).toBe("PLAN · #101 · flow Feature");
    expect(label.innerText).toMatch(/^PLAN /);
    expect([getComputedStyle(card).borderTopColor, getComputedStyle(card).backgroundColor]).toEqual([VIOLET, "rgb(26, 19, 48)"]);
    expect([getComputedStyle(label).color, getComputedStyle(time).color]).toEqual([VIOLET, VIOLET]);
    expect(getComputedStyle(card).animationName).toBe("card-glow");
  });

  test("a batch's old gate is a start card and its head starts with START?", async () => {
    mountApp({ fixture: seeded({ items: { "acme-demo-101": SAMPLES.item }, questions: { "run-1": gateJson as QuestionOf<"confirm"> } }) });
    const card = await screen.findByTestId("question-run-1");
    const { label } = headOf(card);

    // The gate lists no Item the state holds: it stays the plain Yes and No card (R21), gold START? all the same.
    expect(label.textContent).toBe("START? · run");
    expect(label.innerText).toMatch(/^START\? /);
    expect([getComputedStyle(card).borderTopColor, getComputedStyle(card).borderTopStyle, getComputedStyle(label).color]).toEqual([GOLD, "solid", GOLD]);
  });

  test("a merge choice with its facts is a green merge card, its head starting with MERGE?", async () => {
    mountApp({ fixture: seeded({ items: { "acme-demo-101": SAMPLES.item }, questions: { "merge-acme-demo-101-a1b2c3d4e5f6": { ...(mergeJson as Question), item: "acme-demo-101" as ItemId } } }) });
    const card = await screen.findByTestId("question-merge-acme-demo-101-a1b2c3d4e5f6");
    const { label } = headOf(card);

    expect(label.textContent).toBe("MERGE? · #101 · PR #120");
    expect([getComputedStyle(card).borderTopColor, getComputedStyle(card).backgroundColor, getComputedStyle(label).color]).toEqual([GREEN, "rgb(12, 31, 22)", GREEN]);
  });

  test("a merge choice without facts is a gold question card", async () => {
    // An engine before protocol 6 sends the merge ask with no fact block.
    const plain = structuredClone(mergeJson) as QuestionOf<"choice">;
    delete plain.merge;
    mountApp({ fixture: seeded({ items: { "acme-demo-101": SAMPLES.item }, questions: { "merge-acme-demo-21-a1b2c3d4e5f6": { ...plain, item: "acme-demo-101" as ItemId } } }) });
    const card = await screen.findByTestId("question-merge-acme-demo-21-a1b2c3d4e5f6");
    const { label, time } = headOf(card);

    expect(label.textContent).toBe("QUESTION · demo-101");
    expect([getComputedStyle(card).borderTopColor, getComputedStyle(card).backgroundColor]).toEqual([GOLD, "rgb(23, 19, 10)"]);
    expect([getComputedStyle(label).color, getComputedStyle(time).color]).toEqual([GOLD, GOLD]);
  });

  test("a clean-up choice with its facts is the clean-up card, Clean up on its head's right", async () => {
    mountApp({ fixture: seeded({ items: { "acme-demo-101": SAMPLES.item }, questions: { "clean-up-acme-demo-101": { ...(cleanUpJson as Question), item: "acme-demo-101" as ItemId } } }) });
    const card = await screen.findByTestId("question-clean-up-acme-demo-101");
    const { label, time } = headOf(card);

    expect([label.textContent, time.textContent]).toEqual(["QUESTION · #101 · gh-108", "Clean up"]);
    expect(within(card).getByRole("button", { name: "Show the files" })).toBeTruthy();
    expect(within(card).queryByRole("textbox")).toBeNull();
  });

  test("a clean-up choice without facts is today's plain card", async () => {
    // An engine before protocol 6 sends the clean-up card with no fact block.
    const plain = structuredClone(cleanUpJson) as QuestionOf<"choice">;
    delete plain.cleanUp;
    mountApp({ fixture: seeded({ items: { "acme-demo-101": SAMPLES.item }, questions: { "clean-up-acme-demo-101": { ...plain, item: "acme-demo-101" as ItemId } } }) });
    const card = await screen.findByTestId("question-clean-up-acme-demo-101");
    const { label } = headOf(card);

    expect(label.textContent).toBe("QUESTION · demo-101");
    expect(within(card).queryByRole("button", { name: "Show the files" })).toBeNull();
    expect(within(card).getByRole("textbox")).toBeTruthy();
    expect(within(card).getByText(/\?\? scratch\/notes\.md/)).toBeTruthy();
  });

  // Issue #3: a design pick names its round on its head from round 2 on, as the QA card does; still a gold question
  // card with its options, the revise last, and its free answer for `Revise: <feedback>`.
  test("a design pick of round 2 is a gold question card whose head names its round", async () => {
    const pick = { ...(pickJson as QuestionOf<"choice">), item: "acme-demo-101" as ItemId };
    mountApp({ fixture: seeded({ items: { "acme-demo-101": SAMPLES.item }, questions: { "acme-demo-101-3": pick } }) });
    const card = await screen.findByTestId("question-acme-demo-101-3");
    const { label, time } = headOf(card);

    expect(label.textContent).toBe("QUESTION · demo-101 · round 2");
    expect([getComputedStyle(card).borderTopColor, getComputedStyle(label).color, getComputedStyle(time).color]).toEqual([GOLD, GOLD, GOLD]);
    expect(within(card).getAllByRole("radio").map((row) => row.textContent)).toEqual(pick.options.map((option) => expect.stringContaining(option)));
    expect(within(card).getByRole("textbox")).toBeTruthy();
  });

  // Issue #26: the proposals are the artboards of one Design artifact. The card links the artifact once, above the
  // options, which are the artboards' names; the link is no option, and pressing a name answers with it.
  test("a design pick links its Design artifact once, above the artboards it offers by name", async () => {
    const pick = { ...(pickJson as QuestionOf<"choice">), item: "acme-demo-101" as ItemId };
    const app = mountApp({ fixture: seeded({ items: { "acme-demo-101": SAMPLES.item }, questions: { "acme-demo-101-3": pick } }) });
    const card = await screen.findByTestId("question-acme-demo-101-3");

    const links = within(card).getAllByRole("link");
    expect(links.map((link) => [link.textContent, link.getAttribute("href")])).toEqual([["Open the designs", pick.link]]);
    const radios = within(card).getAllByRole("radio");
    expect(radios.map((row) => row.textContent)).toEqual(pick.options.map((option) => expect.stringContaining(option)));
    expect(links[0]!.compareDocumentPosition(radios[0]!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();

    await act(async () => fireEvent.click(option("acme-demo-101-3", 1)));
    expect(adds(app).map((request) => (request.doc.kind === "answer" ? request.doc.answer : null))).toEqual(["Dense table with a side index"]);
  });

  test("a design pick an older engine asked, one link per option, shows no link of its own", async () => {
    const older = { ...(pickJson as QuestionOf<"choice">), item: "acme-demo-101" as ItemId, options: ["Dense table https://example.test/r1", "New proposals (answer Revise: <your feedback>)"] };
    delete older.link;
    mountApp({ fixture: seeded({ items: { "acme-demo-101": SAMPLES.item }, questions: { "acme-demo-101-3": older } }) });
    const card = await screen.findByTestId("question-acme-demo-101-3");

    expect(within(card).queryAllByRole("link")).toEqual([]);
    expect(within(card).getAllByRole("radio").map((row) => row.textContent)).toEqual(older.options.map((option) => expect.stringContaining(option)));
  });

  test("a design pick of round 1 names no round, as a first QA plan names none", async () => {
    const first = { ...(pickJson as QuestionOf<"choice">), item: "acme-demo-101" as ItemId, round: 1 };
    mountApp({ fixture: seeded({ items: { "acme-demo-101": SAMPLES.item }, questions: { "acme-demo-101-2": first } }) });

    expect(headOf(await screen.findByTestId("question-acme-demo-101-2")).label.textContent).toBe("QUESTION · demo-101");
  });
});
