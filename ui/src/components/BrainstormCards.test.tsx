import { waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../index.css";
import approachesSample from "../../../fixtures/samples/question-choice-approaches.json" with { type: "json" };
import type { StoredQuestion } from "../model/types";
import { answersOf, renderQuestionCard, storedItem, unmountAll } from "./test-support";

afterEach(() => {
  unmountAll();
});

const NOW = Date.parse("2026-11-22T09:30:00.000Z");
const GOLD = "rgb(242, 184, 75)";
const BRAINSTORM = storedItem("acme-demo-21", { repo: "acme/demo", n: 21, title: "Faster exports", class: "todo", flow: "brainstorm" });

/** Board 5.7's question 2: today's `choice`, with a recommended option (Task 8's `QUESTION:` turn). */
const QUESTION = {
  id: "acme-demo-21-2",
  kind: "choice",
  item: "acme-demo-21",
  question: "Who waits for an export today: a person at the screen, or a nightly job?",
  recommended: "A person at the screen",
  evidence: "asked by worker gh-21-brainstorm",
  options: ["A person at the screen", "A nightly job"],
  draft: null,
  askedAt: "2026-11-22T09:25:00.000Z",
  status: "open",
} as StoredQuestion;

/** Board 5.7's approaches: a `choice` whose `notes` hold each name's note (Ruling R19, `question-choice-approaches.json`). */
const APPROACHES = { ...approachesSample, id: "acme-demo-21-3", status: "open" } as StoredQuestion;

test("a Brainstorm question is today's gold QUESTION with a free answer and says one question at a time (board 5.7)", async () => {
  const { card, docs } = renderQuestionCard(QUESTION, BRAINSTORM, NOW);
  expect(getComputedStyle(card).borderTopColor).toBe(GOLD);
  expect(card.firstElementChild?.firstElementChild?.textContent).toBe("QUESTION · Brainstorm · Faster exports");
  expect(within(card).getByText("One question at a time.")).toBeTruthy();
  // The engine refuses a clarify on the session's cards (R17).
  expect(within(card).queryByRole("button", { name: /clarify/i })).toBeNull();
  await userEvent.type(within(card).getByRole("textbox", { name: "Free answer" }), "Both, at times");
  await userEvent.click(within(card).getByRole("button", { name: "Send" }));
  await waitFor(() => expect(answersOf(docs)).toEqual(["Both, at times"]));
});

test("brainstorm_approaches_show_recommended", async () => {
  const { card, docs } = renderQuestionCard(APPROACHES, BRAINSTORM, NOW);
  const radios = within(card).getAllByRole("radio");
  // Each approach its name and its note; the first RECOMMENDED.
  expect(radios.map((radio) => radio.querySelector("[data-part=approach-name]")?.textContent)).toEqual(["Stream the rows", "Add an index, then stream", "Export in the background"]);
  expect(radios.map((radio) => radio.querySelector("[data-part=approach-note]")?.textContent)).toEqual([
    "Fast to build. The query stays slow for big lists.",
    "Fastest export. Needs a migration.",
    "No waiting at the screen. More parts to build.",
  ]);
  expect(radios[0]!.textContent).toContain("RECOMMENDED");
  expect(radios[1]!.textContent).not.toContain("RECOMMENDED");
  expect(within(card).queryByRole("button", { name: /clarify/i })).toBeNull();
  // Board 5.7 draws no "asked by worker" line: the head names the flow.
  expect(within(card).queryByText("asked by worker gh-21-brainstorm")).toBeNull();
  // A press answers the name, as the engine asked it.
  await userEvent.click(radios[1]!);
  await waitFor(() => expect(answersOf(docs)).toEqual(["Add an index, then stream"]));
});

test("an option with a line break on a choice with no notes is one option, not an approach (R19)", () => {
  const { card } = renderQuestionCard({ ...QUESTION, options: ["One\nline two", "Other"], recommended: "Other" } as StoredQuestion, BRAINSTORM, NOW);
  expect(card.querySelector("[data-part=approach-name]")).toBeNull();
  expect(within(card).getAllByRole("radio")).toHaveLength(2);
});

test("a question of an Item on another flow does not say one question at a time", () => {
  const { card } = renderQuestionCard(QUESTION, storedItem("acme-demo-21", { repo: "acme/demo", n: 21, title: "Faster exports", class: "todo", flow: "feature" }), NOW);
  expect(within(card).queryByText("One question at a time.")).toBeNull();
  expect(card.firstElementChild?.firstElementChild?.textContent).toBe("QUESTION · demo-21");
  // Another worker's choice (issue #62) has no "I need to clarify" either: its Other takes the user's own words.
  const { card: other } = renderQuestionCard({ ...QUESTION, id: "acme-demo-21-9", evidence: "asked by worker gh-21" } as StoredQuestion, storedItem("acme-demo-21", { repo: "acme/demo", n: 21, title: "Faster exports", class: "todo", flow: "feature" }), NOW);
  expect(within(other).queryByRole("button", { name: "I need to clarify" })).toBeNull();
  expect(within(other).getAllByRole("radio").at(-1)?.textContent).toMatch(/Other$/);
});
