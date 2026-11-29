import { waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../index.css";
import sample from "../../../fixtures/samples/question-report.json" with { type: "json" };
import type { InboxDoc } from "../protocol/generated/InboxDoc";
import type { StoredItem, StoredQuestion } from "../model/types";
import { COPIED_FOR_MS } from "./ReportCard";
import { answersOf, renderQuestionCard, storedItem, unmountAll } from "./test-support";

afterEach(() => {
  unmountAll();
});

const ID = "acme-demo-15-report";
/** The sample with no step made yet; `MADE` is the sample as it is (step 0 made as #41). */
const REPORT = { ...sample, id: ID, status: "open", made: [null, null] } as StoredQuestion;
const MADE = { ...sample, id: ID, status: "open" } as StoredQuestion;
/** The ticked steps each Make issues doc sends. */
const tickedOf = (docs: readonly InboxDoc[]) => docs.map((doc) => (doc.kind === "answer" ? doc.ticked : undefined));
const CYAN = "rgb(79, 216, 255)";
const CYAN_TINT = "rgb(13, 42, 58)";
const NOW = Date.parse("2026-11-22T09:20:00.000Z");

/** #15 on the Research flow, with its issue; `n` a request's (`req-3`) has none. */
function researchItem(n: number | string = 15): StoredItem {
  return storedItem("acme-demo-15", { repo: "acme/demo", n, title: "Why are exports slow?", class: "todo", flow: "research" });
}

/** Renders the REPORT card of `question` for `item`. */
const renderCard = (question: StoredQuestion = REPORT, item: StoredItem = researchItem()) => renderQuestionCard(question, item, NOW);
const answers = answersOf;

test("a REPORT card is cyan on the cyan tint, its four parts as board 5.6 draws them", () => {
  const { card } = renderCard();
  const look = getComputedStyle(card);
  expect([look.borderTopColor, look.backgroundColor]).toEqual([CYAN, CYAN_TINT]);
  expect(card.firstElementChild?.firstElementChild?.textContent).toBe("REPORT · #15 · flow Research");
  expect(within(card).getByRole("heading", { name: "Why are exports slow?" })).toBeTruthy();
  const labels = [...card.querySelectorAll<HTMLElement>("[data-part=field-label]")].map((label) => label.textContent);
  expect(labels).toEqual(["Question", "Findings", "Evidence", "Next"]);
  // The evidence in mono, a line each.
  const evidence = card.querySelector<HTMLElement>("[data-part=report-evidence]")!;
  expect([...evidence.children].map((line) => line.textContent)).toEqual(["src/export.ts:88", "npm run probe -- export: 31.2 s"]);
  expect(getComputedStyle(evidence).fontFamily).toMatch(/Share Tech Mono/);
});

test("the_report_card_ticks_next_steps_and_makes_that_many_issues", async () => {
  const { card, docs } = renderCard();
  // Every next step starts ticked, as board 5.6 draws them.
  const boxes = within(card).getAllByRole("checkbox");
  expect(boxes.map((box) => (box as HTMLInputElement).checked)).toEqual([true, true]);
  expect(within(card).getByRole("button", { name: "Make 2 issues" })).toBeTruthy();
  await userEvent.click(within(card).getByRole("checkbox", { name: "Stream the rows" }));
  await userEvent.click(within(card).getByRole("button", { name: "Make 1 issue" }));
  // The answer is exactly `Make issues`; the steps ride in `ticked`, from 0 (R16).
  await waitFor(() => expect(answers(docs)).toEqual(["Make issues"]));
  expect(tickedOf(docs)).toEqual([[1]]);
});

test("a made step shows its issue's link and no box; Make issues sends only the rest (R23)", async () => {
  const { card, docs } = renderCard(MADE);
  expect(within(card).getAllByRole("checkbox").map((box) => box.getAttribute("data-value"))).toEqual(["1"]);
  expect(within(card).getByRole("link", { name: "#41" }).getAttribute("href")).toBe("https://github.com/acme/demo/issues/41");
  await userEvent.click(within(card).getByRole("button", { name: "Make 1 issue" }));
  await waitFor(() => expect(tickedOf(docs)).toEqual([[1]]));
});

test("every step made: Make issues is used up and not shown", () => {
  const { card } = renderCard({ ...MADE, made: [41, 42] } as StoredQuestion);
  expect(within(card).queryAllByRole("checkbox")).toEqual([]);
  expect(within(card).getAllByRole("button").map((button) => button.textContent)).toEqual(["Post as a comment", "Done"]);
});

test("asked again after a write (the same id, a later askedAt), the card starts from its open steps", async () => {
  const { card, askAgain } = renderCard();
  await userEvent.click(within(card).getByRole("checkbox", { name: "Stream the rows" }));
  expect(within(card).getByRole("button", { name: "Make 1 issue" })).toBeTruthy();
  const again = askAgain({ ...REPORT, made: [null, 51], askedAt: "2026-11-22T09:15:00.000Z" } as StoredQuestion);
  expect(within(again).getAllByRole("checkbox").map((box) => (box as HTMLInputElement).checked)).toEqual([true]);
  expect(within(again).getByRole("button", { name: "Make 1 issue" })).toBeTruthy();
  expect(within(again).getByRole("link", { name: "#51" })).toBeTruthy();
});

test("the ticks are kept while the card is out of the column (another Item selected)", async () => {
  const { card, remount } = renderCard();
  await userEvent.click(within(card).getByRole("checkbox", { name: "Stream the rows" }));
  const back = remount();
  expect(within(back).getAllByRole("checkbox").map((box) => (box as HTMLInputElement).checked)).toEqual([false, true]);
  expect(within(back).getByRole("button", { name: "Make 1 issue" })).toBeTruthy();
});

test("no next step ticked: Make issues waits for one", async () => {
  const { card } = renderCard();
  for (const box of within(card).getAllByRole("checkbox")) {
    await userEvent.click(box);
  }
  expect((within(card).getByRole("button", { name: "Make issues" }) as HTMLButtonElement).disabled).toBe(true);
});

test("post_as_a_comment_needs_an_issue_else_copy_as_text: the text shows before the Yes (spec §10 rule 12)", async () => {
  const { card, docs } = renderCard();
  expect(within(card).queryByRole("button", { name: "Copy as text" })).toBeNull();
  await userEvent.click(within(card).getByRole("button", { name: "Post as a comment" }));
  // Nothing is written to the code host yet: the comment's text shows, with the Yes.
  expect(docs).toEqual([]);
  const comment = card.querySelector<HTMLElement>("[data-part=report-comment]")!;
  // The engine's text (R18) with its marker line hidden (R28).
  expect(comment.textContent).toBe(sample.text.replace("\n\n<!-- jarvis: research -->", ""));
  expect(within(card).getByText(/This comment goes on issue #15/)).toBeTruthy();
  await userEvent.click(within(card).getByRole("button", { name: "Yes, post it" }));
  await waitFor(() => expect(answers(docs)).toEqual(["Post as a comment"]));
});

test("posted: Post as a comment is used up, and the card says where the report is (R23)", () => {
  const { card } = renderCard({ ...REPORT, posted: true } as StoredQuestion);
  expect(within(card).queryByRole("button", { name: "Post as a comment" })).toBeNull();
  expect(within(card).getByText("The report is on issue #15.")).toBeTruthy();
  expect(within(card).getAllByRole("button").map((button) => button.textContent)).toEqual(["Make 2 issues", "Done"]);
});

test("a comment begun, then the card asked again posted: the report shows, with no Yes", async () => {
  const { card, askAgain } = renderCard();
  await userEvent.click(within(card).getByRole("button", { name: "Post as a comment" }));
  const again = askAgain({ ...REPORT, posted: true, askedAt: "2026-11-22T09:15:00.000Z" } as StoredQuestion);
  expect(again.querySelector("[data-part=report-comment]")).toBeNull();
  expect(within(again).queryByRole("button", { name: "Yes, post it" })).toBeNull();
});

test("Back leaves the comment unposted", async () => {
  const { card, docs } = renderCard();
  await userEvent.click(within(card).getByRole("button", { name: "Post as a comment" }));
  await userEvent.click(within(card).getByRole("button", { name: "Back" }));
  expect(card.querySelector("[data-part=report-comment]")).toBeNull();
  expect(docs).toEqual([]);
});

test("an Item with no issue copies the report as text and writes nothing", async () => {
  const { card, docs, copied } = renderCard(REPORT, researchItem("req-3"));
  expect(within(card).queryByRole("button", { name: "Post as a comment" })).toBeNull();
  await userEvent.click(within(card).getByRole("button", { name: "Copy as text" }));
  await waitFor(() => expect(copied).toHaveLength(1));
  // The engine's text, exactly (R18): what is posted is what is copied.
  expect(copied).toEqual([sample.text]);
  expect(within(card).getByRole("button", { name: "Copied" })).toBeTruthy();
  expect(docs).toEqual([]);
});

test("\"Copied\" goes back to Copy as text after a moment (review M4)", async () => {
  const { card } = renderCard(REPORT, researchItem("req-3"));
  await userEvent.click(within(card).getByRole("button", { name: "Copy as text" }));
  await waitFor(() => expect(within(card).getByRole("button", { name: "Copied" })).toBeTruthy());
  await waitFor(() => expect(within(card).getByRole("button", { name: "Copy as text" })).toBeTruthy(), { timeout: COPIED_FOR_MS + 1000 });
});

test("done_sends_done", async () => {
  const { card, docs } = renderCard();
  await userEvent.click(within(card).getByRole("button", { name: "Done" }));
  await waitFor(() => expect(answers(docs)).toEqual(["Done"]));
});

test("a report that found nothing says so and names what it checked", () => {
  const { card } = renderCard({ ...REPORT, findings: [] } as StoredQuestion);
  expect(within(card).getByText("The agent found nothing.")).toBeTruthy();
  const labels = [...card.querySelectorAll<HTMLElement>("[data-part=field-label]")].map((label) => label.textContent);
  expect(labels).toEqual(["Question", "Findings", "What it checked", "Next"]);
});

test("the REPORT card takes no free answer and no clarify (its answers are a fixed set)", () => {
  const { card } = renderCard();
  expect(within(card).queryByRole("textbox")).toBeNull();
  expect(within(card).queryByRole("button", { name: /clarify/i })).toBeNull();
});

test("an answered report shows the choice in words", () => {
  const { card } = renderCard({ ...REPORT, status: "answered", answer: "Make issues" } as StoredQuestion);
  expect(within(card).queryAllByRole("button")).toHaveLength(0);
  expect(within(card).getByText("You made issues of the ticked steps")).toBeTruthy();
});
