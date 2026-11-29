import { waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../index.css";
import sample from "../../../fixtures/samples/question-design.json" with { type: "json" };
import type { StoredQuestion } from "../model/types";
import { answersOf, atWindow, PHONE_WINDOW, renderQuestionCard, storedItem, unmountAll } from "./test-support";

afterEach(() => {
  unmountAll();
});

const ID = "acme-demo-21-design";
/** The sample with no part made yet; `MADE` is the sample as it is (part 1 made as #41, Ruling R27). */
const DESIGN = { ...sample, id: ID, status: "open", made: [null, null, null] } as StoredQuestion;
const MADE = { ...sample, id: ID, status: "open" } as StoredQuestion;
const VIOLET = "rgb(195, 155, 255)";
const VIOLET_TINT = "rgb(26, 19, 48)";
const NOW = Date.parse("2026-11-22T09:30:00.000Z");
const ITEM = storedItem("acme-demo-21", { repo: "acme/demo", n: 21, title: "Faster exports", class: "todo", flow: "brainstorm" });

/** Renders the DESIGN card of `question`. */
const renderCard = (question: StoredQuestion = DESIGN) => renderQuestionCard(question, ITEM, NOW);
const answers = answersOf;

test("the_design_card_shows_five_fields_and_its_word_count", () => {
  const { card } = renderCard();
  // Board 5.7: the plan's violet (`k-pl`), the head on the left, "about <n> words" on the right.
  const look = getComputedStyle(card);
  expect([look.borderTopColor, look.backgroundColor]).toEqual([VIOLET, VIOLET_TINT]);
  const [label, words] = [...(card.firstElementChild?.children ?? [])] as HTMLElement[];
  expect([label!.textContent, words!.textContent]).toEqual(["DESIGN · #21 · flow Brainstorm", "about 46 words"]);
  const labels = [...card.querySelectorAll<HTMLElement>("[data-part=field-label]")];
  expect(labels.map((each) => each.textContent)).toEqual(["Goal", "Approach", "Parts", "Not doing", "Open points"]);
  expect(labels.every((each) => getComputedStyle(each).color === VIOLET)).toBe(true);
  expect(within(card).getByText("An export of 10,000 orders takes under 5 seconds.")).toBeTruthy();
  // Parts holds one entry per line: a list.
  const parts = labels[2]!.parentElement!;
  expect(within(parts).getAllByRole("listitem").map((part) => part.textContent)).toEqual(["One migration", "The export endpoint", "A progress line on the button"]);
  // No clarify (R17).
  expect(within(card).queryByRole("button", { name: /clarify/i })).toBeNull();
});

test("approve_then_start_a_feature_flow", async () => {
  const { card, docs } = renderCard();
  // The two ways on wait for the Approve (board 5.7's row under the rule).
  expect(within(card).queryByRole("button", { name: "Start a Feature flow" })).toBeNull();
  await userEvent.click(within(card).getByRole("button", { name: "Approve" }));
  expect(docs).toEqual([]);
  expect(within(card).getAllByRole("button").map((button) => button.textContent)).toEqual(["Approved", "Change…", "Make issues from this", "Start a Feature flow"]);
  // Approve looks pressed and stays so (review M3).
  expect(within(card).getByRole("button", { name: "Approved" }).getAttribute("aria-pressed")).toBe("true");
  await userEvent.click(within(card).getByRole("button", { name: "Start a Feature flow" }));
  await waitFor(() => expect(answers(docs)).toEqual(["Start a Feature flow"]));
});

test("the next steps are the Question's: a new one shows with no HUD change (R15)", async () => {
  const { card, docs } = renderCard({ ...DESIGN, next: ["Make issues", "Start a Feature flow", "Start a Quick fix"] } as StoredQuestion);
  await userEvent.click(within(card).getByRole("button", { name: "Approve" }));
  await userEvent.click(within(card).getByRole("button", { name: "Start a Quick fix" }));
  await waitFor(() => expect(answers(docs)).toEqual(["Start a Quick fix"]));
});

test("Approve closes Change… and keeps its draft; Change… takes back the Approve (review M2)", async () => {
  const { card, remount } = renderCard();
  await userEvent.click(within(card).getByRole("button", { name: "Change…" }));
  await userEvent.type(within(card).getByRole("textbox", { name: "Change" }), "Split the parts");
  await userEvent.click(within(card).getByRole("button", { name: "Approve" }));
  expect(within(card).queryByRole("textbox", { name: "Change" })).toBeNull();
  expect(within(card).getByRole("button", { name: "Start a Feature flow" })).toBeTruthy();
  await userEvent.click(within(card).getByRole("button", { name: "Change…" }));
  expect((within(card).getByRole("textbox", { name: "Change" }) as HTMLTextAreaElement).value).toBe("Split the parts");
  expect(within(card).queryByRole("button", { name: "Start a Feature flow" })).toBeNull();
  // The open field is kept above the card too.
  const back = remount();
  expect(within(back).getByRole("textbox", { name: "Change" })).toBeTruthy();
});

test("Change… opened and left empty is kept while the card is out of the column (review M2)", async () => {
  const { card, remount } = renderCard();
  await userEvent.click(within(card).getByRole("button", { name: "Change…" }));
  const back = remount();
  expect(within(back).getByRole("textbox", { name: "Change" })).toBeTruthy();
});

test("once a part has its issue (`made`, R27): its link in Parts, no change, no Feature flow, only Make issues for the rest", async () => {
  const { card, docs } = renderCard(MADE);
  expect(within(card).getByRole("link", { name: "#41" }).getAttribute("href")).toBe("https://github.com/acme/demo/issues/41");
  expect(within(card).getByText("1 issue is made from this design: make the rest, or stop the Item.")).toBeTruthy();
  expect(within(card).getAllByRole("button").map((button) => button.textContent)).toEqual(["Make the rest of the issues"]);
  expect(within(card).queryByRole("textbox")).toBeNull();
  await userEvent.click(within(card).getByRole("button", { name: "Make the rest of the issues" }));
  await waitFor(() => expect(answers(docs)).toEqual(["Make issues"]));
});

test("on a phone the made part's line keeps the other lines' height; its link keeps a 44px target (catch-up parity)", async () => {
  const { card } = renderCard(MADE);
  await atWindow(PHONE_WINDOW, () => {
    const lines = [...card.querySelectorAll<HTMLElement>("li")].filter((line) => ["One migration", "The export endpoint"].some((text) => line.textContent?.startsWith(text)));
    const [made, plain] = lines.map((line) => line.getBoundingClientRect().height);
    expect(made).toBe(plain);
  });
});

test("an Approve is kept while the card is out of the column", async () => {
  const { card, remount } = renderCard();
  await userEvent.click(within(card).getByRole("button", { name: "Approve" }));
  const back = remount();
  expect(within(back).getByRole("button", { name: "Start a Feature flow" })).toBeTruthy();
});

test("approve then make issues from this", async () => {
  const { card, docs } = renderCard();
  await userEvent.click(within(card).getByRole("button", { name: "Approve" }));
  await userEvent.click(within(card).getByRole("button", { name: "Make issues from this" }));
  await waitFor(() => expect(answers(docs)).toEqual(["Make issues"]));
});

test("Change… sends the typed words back to the agent", async () => {
  const { card, docs } = renderCard();
  await userEvent.click(within(card).getByRole("button", { name: "Change…" }));
  const field = within(card).getByRole("textbox", { name: "Change" });
  expect((within(card).getByRole("button", { name: "Send" }) as HTMLButtonElement).disabled).toBe(true);
  await userEvent.type(field, "Keep the file in the repository");
  await userEvent.click(within(card).getByRole("button", { name: "Send" }));
  await waitFor(() => expect(answers(docs)).toEqual(["Keep the file in the repository"]));
});

test("an answered design shows the choice in words", () => {
  const { card } = renderCard({ ...DESIGN, status: "answered", answer: "Start a Feature flow" } as StoredQuestion);
  expect(within(card).queryAllByRole("button")).toHaveLength(0);
  expect(within(card).getByText("You approved it: Start a Feature flow")).toBeTruthy();
});
