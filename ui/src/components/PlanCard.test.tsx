import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { useEffect, useState } from "react";
import { page, userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../index.css";
import { useDrafts } from "../hooks/useDrafts";
import { useQuestionMemory } from "../hooks/useQuestionMemory";
import { fromStore } from "../model/fromStore";
import type { StoredItem, StoredQuestion } from "../model/types";
import type { InboxDoc } from "../protocol/generated/InboxDoc";
import type { Request } from "../protocol/generated/Request";
import { loadFixture } from "../transport/fixture";
import { QuestionCard } from "./QuestionCard";
import { PendingFilesProvider, unmountAll } from "./test-support";

afterEach(async () => {
  unmountAll();
  await page.viewport(1280, 720);
});

const DOUBT_ID = "acme-demo-102-plan-1";
const NO_REVIEW_ID = "acme-demo-122-plan-1";
const fixture = loadFixture("parity");
const inputs = fromStore(fixture.hud, fixture.inbox);
const VIOLET = "rgb(195, 155, 255)";
const VIOLET_TINT = "rgb(26, 19, 48)";
const GOLD = "rgb(242, 184, 75)";

function planQuestion(id: string): StoredQuestion {
  const question = inputs.questions.find((each) => each.id === id);
  if (!question) {
    throw new Error(`the parity fixture has no ${id}`);
  }
  return question;
}

/**
 * Renders the card of `question` with the parity Items and the HUD's own hooks for what is kept above the cards (the
 * drafts and the memory), so a pick or a typed word shows; `picks` are kept before the card shows. Resolves the docs
 * it writes and the picks it kept.
 */
function renderCard(question: StoredQuestion, { role = "desktop" as "desktop" | "remote", writable = true, picks = null as number[] | null, flow = null as string | null } = {}) {
  const docs: InboxDoc[] = [];
  const kept: number[][] = [];
  const send = (request: Request) => {
    if (request.type === "inbox.add") {
      docs.push(request.doc);
    }
    return Promise.resolve({ req: null, ok: true, rev: 1 });
  };
  // `flow`: the Item runs that flow (a built-in one: the card reads its Plan step with no snapshot's flows).
  const items = new Map<StoredItem["id"], StoredItem>(inputs.items.map((item) => [item.id, item.id === question.item && flow !== null ? { ...item, flow } : item]));
  function Harness() {
    const drafts = useDrafts();
    const memory = useQuestionMemory();
    const [begun, setBegun] = useState(picks === null);
    useEffect(() => {
      if (picks !== null) {
        memory.setPlanPicks(question.id, picks);
        setBegun(true);
      }
      // Once, before the card shows.
      // eslint-disable-next-line react-hooks/exhaustive-deps
    }, []);
    return begun ? (
      <QuestionCard
        question={question}
        item={question.item ? items.get(question.item) : undefined}
        items={items}
        hosts={[]}
        repos={[]}
        role={role}
        position={1}
        total={3}
        isEntering={false}
        showsTldr={false}
        drafts={drafts}
        memory={{ ...memory, setPlanPicks: (id, chosen) => (kept.push([...chosen]), memory.setPlanPicks(id, chosen)) }}
        answering={{ has: () => false, start: () => true, finish() {} }}
        writable={writable}
        send={send}
        now={() => Date.parse(fixture.now)}
        onAnswered={() => {}}
        onClarified={() => {}}
        onNotice={() => {}}
      />
    ) : null;
  }
  render(<Harness />, { wrapper: PendingFilesProvider });
  return { card: screen.getByTestId(`question-${question.id}`), docs, kept };
}

const button = (card: HTMLElement, name: string | RegExp) => within(card).getByRole("button", { name });

test("a_plan_question_is_a_violet_plan_card", () => {
  const { card } = renderCard(planQuestion(DOUBT_ID));

  // Board 0.1: PLAN is violet, on the violet tint; the head says the Item and the repository, its right side the size.
  const look = getComputedStyle(card);
  expect([look.borderTopColor, look.backgroundColor, look.animationName]).toEqual([VIOLET, VIOLET_TINT, "card-glow"]);
  const [label, facts] = [...(card.firstElementChild?.children ?? [])] as HTMLElement[];
  expect([label!.textContent, facts!.textContent]).toEqual(["PLAN · #102 · flow Feature", "5 files · risk low"]);
  expect([label!.innerText, facts!.innerText]).toEqual(["PLAN · #102 · FLOW FEATURE", "5 FILES · RISK LOW"]);
  expect([getComputedStyle(label!).color, getComputedStyle(facts!).color]).toEqual([VIOLET, VIOLET]);
  expect(within(card).getByRole("heading", { name: "Add CSV export to the orders list" })).toBeTruthy();
  // It is a plan card, not the doubt confirm of before: no Yes or No, no free answer.
  expect(within(card).queryByRole("button", { name: /^(Yes|No)$/ })).toBeNull();
  expect(within(card).queryByRole("textbox")).toBeNull();
});

/** `question` as the engine asks it on Quick fix's Plan step: Done when first, about 57 words (Task 9). */
const quickFix = (question: StoredQuestion): StoredQuestion => (question.kind === "plan" ? { ...question, card: { ...question.card, fields: ["doneWhen", "changes", "notDoing"], wordLimit: 57 } } : question);

test("a Quick fix Item's card leads with Done when, as board 5.5 (D8)", () => {
  // Task 9: the engine sends the Item's flow's fields and limit on the card; the HUD names the flow.
  const { card } = renderCard(quickFix(planQuestion(NO_REVIEW_ID)), { flow: "quick-fix" });

  expect(card.firstElementChild?.firstElementChild?.textContent).toBe("PLAN · #122 · flow Quick fix");
  // Its Plan step's three fields in its order; the open points the engine asked still show, last.
  const labels = [...card.querySelectorAll<HTMLElement>("[data-part=field-label]")].map((label) => label.textContent);
  expect(labels.slice(0, 3)).toEqual(["Done when", "Changes", "Not doing"]);
  expect(labels.at(-1)).toBe("You decide");
  // 41 words, under the limit of 57: no limit said (Ruling R11).
  expect(card.textContent).not.toContain("limit");
});

test("a plan over its flow's limit says so in the footer (Ruling R11)", () => {
  const { card } = renderCard(quickFix(planQuestion(DOUBT_ID)), { flow: "quick-fix" });
  expect(card.querySelector("[data-part=plan-footer]")?.textContent).toBe("Reviewer: doubts, 1 point · 96 words, over the limit of about 57");
});

test("the_six_fields_show_as_board_5_2", () => {
  const { card } = renderCard(planQuestion(DOUBT_ID));

  const labels = [...card.querySelectorAll<HTMLElement>("span")].filter((span) => ["Outcome", "Approach", "Changes", "Not doing", "Done when", "You decide"].includes(span.textContent ?? ""));
  expect(labels.map((label) => label.textContent)).toEqual(["Outcome", "Approach", "Changes", "Not doing", "Done when", "You decide"]);
  expect(labels.every((label) => getComputedStyle(label).color === VIOLET)).toBe(true);
  // Outcome and Approach are sentences; the three lists are lists.
  expect(within(card).getByText("The user downloads the filtered orders as a CSV file.").localName).toBe("div");
  const lists = within(card).getAllByRole("list");
  expect(lists.map((list) => [...list.children].map((each) => each.textContent))).toEqual([
    ["An export endpoint.", "A button on the orders page.", "A CSV formatter."],
    ["Excel format.", "Scheduled exports."],
    ["The file has the rows that the filter shows.", "A comma in a field is quoted.", "A list with 0 rows gives a file with headers only."],
  ]);
  // The footer's words and its fold; the buttons: Approve, Note… (issue #87), Change…, Stop.
  expect(within(card).getByText("Reviewer: doubts, 1 point · 96 words")).toBeTruthy();
  expect(button(card, "+ Detail").getAttribute("aria-expanded")).toBe("false");
  const actions = [...card.querySelectorAll("button")].filter((each) => ["Approve", "Note…", "Change…", "Stop"].includes(each.textContent ?? ""));
  expect(actions.map((each) => each.textContent)).toEqual(["Approve", "Note…", "Change…", "Stop"]);
  expect(actions.map((each, at) => (at === 0 ? getComputedStyle(each).backgroundColor : getComputedStyle(each).color))).toEqual(["rgb(79, 216, 255)", VIOLET, VIOLET, "rgb(255, 90, 102)"]);
});

test("a_decide_chip_press_changes_the_pick_and_approve_sends_it", async () => {
  const { card, docs, kept } = renderCard(planQuestion(NO_REVIEW_ID));

  // Each point has its chips, the default ticked (D5); Approve keeps the ticked answers.
  const groups = within(card).getAllByRole("radiogroup");
  expect(groups.map((group) => group.getAttribute("aria-labelledby") && document.getElementById(group.getAttribute("aria-labelledby")!)?.textContent)).toEqual(["Where does the column go?", "How does a status read?"]);
  expect(within(groups[0]!).getAllByRole("radio").map((chip) => chip.textContent)).toEqual(["After the date · default ✓", "Last"]);
  expect(within(card).getByText("Approve keeps the ticked answers.")).toBeTruthy();

  await userEvent.click(within(groups[1]!).getByRole("radio", { name: "Both" }));

  expect(within(groups[1]!).getAllByRole("radio").map((chip) => chip.getAttribute("aria-checked"))).toEqual(["false", "false", "true"]);
  // The pick is kept above the card, so it survives the card leaving the column.
  expect(kept).toEqual([[0, 2]]);
  await act(async () => fireEvent.click(button(card, "Approve")));

  await waitFor(() => expect(docs).toHaveLength(1));
  expect(docs[0]).toMatchObject({ kind: "planAnswer", question: NO_REVIEW_ID, questionAskedAt: planQuestion(NO_REVIEW_ID).askedAt, verdict: "approve", text: null, picks: [0, 2] });
});

test("the picks kept above the card come back, and a pick that does not fit the card is dropped", async () => {
  const { card, docs } = renderCard(planQuestion(NO_REVIEW_ID), { picks: [1, 2] });

  expect(within(card).getAllByRole("radio").filter((chip) => chip.getAttribute("aria-checked") === "true").map((chip) => chip.textContent)).toEqual(["Last ✓", "Both ✓"]);
  await act(async () => fireEvent.click(button(card, "Approve")));
  await waitFor(() => expect(docs).toHaveLength(1));
  expect(docs[0]).toMatchObject({ verdict: "approve", picks: [1, 2] });
  unmountAll();

  // Picks of another asking (a point fewer, an answer fewer) are no picks: the defaults show.
  const again = renderCard(planQuestion(NO_REVIEW_ID), { picks: [5] });
  expect(within(again.card).getAllByRole("radio").filter((chip) => chip.getAttribute("aria-checked") === "true").map((chip) => chip.textContent)).toEqual(["After the date · default ✓", "As a word · default ✓"]);
});

test("change_needs_text: Change… opens the field, Send waits for words, then goes to the planner", async () => {
  const { card, docs } = renderCard(planQuestion(DOUBT_ID));
  expect(within(card).queryByRole("textbox")).toBeNull();

  await userEvent.click(button(card, "Change…"));

  const field = within(card).getByRole("textbox", { name: "Change" });
  expect(document.activeElement).toBe(field);
  // Change… became Send; with no words it sends nothing.
  expect(within(card).queryByRole("button", { name: "Change…" })).toBeNull();
  const send = button(card, "Send");
  expect(send.hasAttribute("disabled")).toBe(true);
  await userEvent.type(field, "   ");
  expect(send.hasAttribute("disabled")).toBe(true);
  expect(docs).toEqual([]);
  await userEvent.type(field, "Put it beside the filter");
  expect(send.hasAttribute("disabled")).toBe(false);
  await userEvent.click(send);

  await waitFor(() => expect(docs).toHaveLength(1));
  expect(docs[0]).toMatchObject({ kind: "planAnswer", question: DOUBT_ID, verdict: "change", text: "Put it beside the filter", picks: [0] });
});

test("a note: Note… opens the field, says it starts no new plan round, and Approve sends it with the picks (issue #87)", async () => {
  const { card, docs } = renderCard(planQuestion(DOUBT_ID));

  await userEvent.click(button(card, "Note…"));

  const field = within(card).getByRole("textbox", { name: "Note" });
  expect(document.activeElement).toBe(field);
  expect(within(card).queryByRole("button", { name: "Note…" })).toBeNull();
  expect(card.textContent).toContain("A note does not start a new plan round. To change the approach, use Change….");
  // Spaces are no note: Approve stays a plain Approve.
  await userEvent.type(field, "   ");
  expect(button(card, "Approve")).toBeTruthy();
  await userEvent.type(field, "Cap the reports at ten a minute");
  await userEvent.click(button(card, "Approve with note"));

  await waitFor(() => expect(docs).toHaveLength(1));
  expect(docs[0]).toMatchObject({ kind: "planAnswer", question: DOUBT_ID, verdict: "approve", text: "Cap the reports at ten a minute", picks: [0] });
});

test("a note typed and then a Stop sends no note", async () => {
  const { card, docs } = renderCard(planQuestion(DOUBT_ID));
  await userEvent.click(button(card, "Note…"));
  await userEvent.type(within(card).getByRole("textbox", { name: "Note" }), "Cap the reports");

  await act(async () => fireEvent.click(button(card, "Stop")));

  await waitFor(() => expect(docs).toHaveLength(1));
  expect(docs[0]).toMatchObject({ verdict: "stop", text: null });
});

test("Stop sends a stop", async () => {
  const { card, docs } = renderCard(planQuestion(DOUBT_ID));

  await act(async () => fireEvent.click(button(card, "Stop")));

  await waitFor(() => expect(docs).toHaveLength(1));
  expect(docs[0]).toMatchObject({ kind: "planAnswer", question: DOUBT_ID, verdict: "stop", text: null });
});

test("detail_unfolds_board_5_3: the sections in the card, the five fields folded away, the picks and the buttons kept", async () => {
  const { card } = renderCard(planQuestion(DOUBT_ID));
  expect(within(card).queryByRole("region")).toBeNull();

  await userEvent.click(button(card, "+ Detail"));

  const regions = within(card).getAllByRole("region");
  expect(regions.map((region) => region.querySelector("span")?.textContent)).toEqual(["Code map", "Steps", "Tests", "Always / never", "Risks", "Rejected", "Reviewer findings"]);
  expect(within(regions[0]!).getAllByRole("term").map((term) => term.textContent)).toEqual(["orders/routes.ts", "lib/csv.ts", "orders/List.tsx"]);
  expect(within(regions[1]!).getAllByRole("definition")).toHaveLength(5);
  // The fold's words change, and it moves to the title's row (board 5.3); the card's own fields are folded away.
  expect(within(card).queryByRole("button", { name: "+ Detail" })).toBeNull();
  const fold = button(card, "− Detail");
  expect(fold.getAttribute("aria-expanded")).toBe("true");
  expect(fold.parentElement).toBe(within(card).getByRole("heading").parentElement);
  expect(within(card).queryByText("The user downloads the filtered orders as a CSV file.")).toBeNull();
  expect(within(card).getByText("The agent follows this. You approve the card; the card is frozen after your Yes.")).toBeTruthy();
  // The user can still decide and answer with the detail open.
  expect(within(card).getByRole("radiogroup")).toBeTruthy();
  expect(button(card, "Approve")).toBeTruthy();

  await userEvent.click(fold);
  expect(within(card).queryByRole("region")).toBeNull();
  expect(within(card).getByText("The user downloads the filtered orders as a CSV file.")).toBeTruthy();
});

test("a_doubt_shows_the_gold_strip", () => {
  const { card } = renderCard(planQuestion(DOUBT_ID));

  // Board 5.9: the reviewer's doubts in a gold strip, under the fields, beside the buttons that decide.
  const strip = card.querySelector<HTMLElement>("[data-part=strip]")!;
  expect([getComputedStyle(strip).borderTopColor, getComputedStyle(strip).backgroundColor]).toEqual([GOLD, "rgb(23, 19, 10)"]);
  expect(strip.textContent).toBe("Reviewer doubts · 1 pointThe plan never says which columns the CSV keeps. It also does not say what a list with 0 rows gives.");
  expect(getComputedStyle(strip).borderTopStyle).toBe("solid");
  // A doubt does not stop the card: Approve is there.
  expect(button(card, "Approve").hasAttribute("disabled")).toBe(false);
});

test("no_review_shows_its_reason", () => {
  const { card } = renderCard(planQuestion(NO_REVIEW_ID));

  const strip = card.querySelector<HTMLElement>("[data-part=strip]")!;
  // Decision D13 U1 B: gold like the doubt strip, the text in its light gold: with no second opinion you carry more.
  // D1 (L2 B, no_review_has_a_dashed_edge): a dashed edge and the dark fill say something is missing.
  expect([getComputedStyle(strip).borderTopColor, getComputedStyle(strip).borderTopStyle, getComputedStyle(strip).backgroundColor]).toEqual([GOLD, "dashed", "rgb(5, 9, 15)"]);
  expect(getComputedStyle(within(strip).getByText("The reviewer failed twice. You decide alone.")).color).toBe("rgb(247, 220, 164)");
  expect(strip.textContent).toBe("No review · no second opinionThe reviewer failed twice. You decide alone.");
  expect(within(card).getByText("Reviewer: none · 41 words")).toBeTruthy();
});

test("an approve with no doubt has no strip", () => {
  const question = planQuestion(DOUBT_ID) as Extract<StoredQuestion, { kind: "plan" }>;
  const { card } = renderCard({ ...question, card: { ...question.card, review: { kind: "approve", minor: 1 } } });

  expect(card.querySelector("[data-part=strip]")).toBeNull();
  expect(within(card).getByText("Reviewer: approve, 1 minor point · 96 words")).toBeTruthy();
});

test("a_remote_tab_can_approve", async () => {
  const { card, docs } = renderCard(planQuestion(DOUBT_ID), { role: "remote" });

  // The engine refuses a remote client only what could break the host (§10 rule 7); a plan answer is not that.
  expect([button(card, "Approve"), button(card, "Change…"), button(card, "Stop")].map((each) => each.hasAttribute("disabled"))).toEqual([false, false, false]);
  await act(async () => fireEvent.click(button(card, "Approve")));

  await waitFor(() => expect(docs).toHaveLength(1));
  expect(docs[0]).toMatchObject({ kind: "planAnswer", verdict: "approve", picks: [0] });
});

test("a HUD that cannot write locks the buttons and the chips, not the detail", () => {
  const { card } = renderCard(planQuestion(DOUBT_ID), { writable: false });

  expect([button(card, "Approve"), button(card, "Change…"), button(card, "Stop")].map((each) => each.hasAttribute("disabled"))).toEqual([true, true, true]);
  expect(within(card).getAllByRole("radio").every((chip) => (chip as HTMLButtonElement).disabled)).toBe(true);
  expect(button(card, "+ Detail").hasAttribute("disabled")).toBe(false);
});

test("closed, the card keeps its fields and its picks and says the answer", () => {
  const question = planQuestion(NO_REVIEW_ID);
  const { card } = renderCard({ ...question, status: "answered", answer: "Approved", picks: [1, 2], answeredAt: "2026-10-30T09:59:00.000Z" });

  expect(within(card).queryByRole("button", { name: /^(Approve|Change…|Stop)$/ })).toBeNull();
  expect(within(card).getAllByRole("radio").filter((chip) => chip.getAttribute("aria-checked") === "true").map((chip) => chip.textContent)).toEqual(["Last ✓", "Both ✓"]);
  expect(within(card).getAllByRole("radio").every((chip) => (chip as HTMLButtonElement).disabled)).toBe(true);
  expect(card.textContent).toContain("You answered: Approved");
  expect(getComputedStyle(card).animationName).toBe("none");
});

/** `question` whose plan changes a file the plan of #16 changes too (issue #94). */
const overlapping = (question: StoredQuestion): StoredQuestion =>
  question.kind === "plan"
    ? { ...question, card: { ...question.card, overlaps: [{ item: "acme-demo-16" as StoredItem["id"], name: "#16", title: "Sort the orders", files: ["orders/List.tsx"] }] } }
    : question;

test("two plans that change the same file: the card names the other Item and offers its three ways (issue #94)", async () => {
  const { card, docs } = renderCard(overlapping(planQuestion(DOUBT_ID)));

  expect(card.textContent).toContain("Also changed by #16: orders/List.tsx");
  const actions = [...card.querySelectorAll("[data-part=plan-actions] button")].map((each) => each.textContent);
  expect(actions).toEqual(["Run after #16", "Run at the same time", "Note…", "Change the plan…", "Stop"]);

  await act(async () => fireEvent.click(button(card, "Run after #16")));

  await waitFor(() => expect(docs).toHaveLength(1));
  expect(docs[0]).toMatchObject({ kind: "planAnswer", verdict: "approve", runAfter: true });
});

test("a note goes with Run after (issues #87 and #94)", async () => {
  const { card, docs } = renderCard(overlapping(planQuestion(DOUBT_ID)));

  await userEvent.click(button(card, "Note…"));
  await userEvent.type(within(card).getByRole("textbox", { name: "Note" }), "Keep the old column order.");
  await act(async () => fireEvent.click(button(card, "Run after #16")));

  await waitFor(() => expect(docs).toHaveLength(1));
  expect(docs[0]).toMatchObject({ kind: "planAnswer", verdict: "approve", runAfter: true, text: "Keep the old column order." });
});

test("Run at the same time is a plain Approve (issue #94)", async () => {
  const { card, docs } = renderCard(overlapping(planQuestion(DOUBT_ID)));

  await act(async () => fireEvent.click(button(card, "Run at the same time")));

  await waitFor(() => expect(docs).toHaveLength(1));
  expect(docs[0]).toMatchObject({ kind: "planAnswer", verdict: "approve" });
  expect(docs[0]).not.toHaveProperty("runAfter");
});

test("on a phone the card with an overlap fits its width and each control is 44px tall (issue #94)", async () => {
  await page.viewport(390, 844);
  const { card } = renderCard(overlapping(planQuestion(DOUBT_ID)));
  // Five actions in a row, then with the note's field open (issue #87).
  const fits = () => {
    const box = card.getBoundingClientRect();
    const sticksOut = [...card.querySelectorAll("*")].filter((each) => each.getBoundingClientRect().right > box.right + 0.5);
    expect(sticksOut.map((each) => each.outerHTML.slice(0, 80))).toEqual([]);
  };
  fits();
  await userEvent.click(button(card, "Note…"));
  fits();

  const box = card.getBoundingClientRect();
  const sticksOut = [...card.querySelectorAll("*")].filter((each) => each.getBoundingClientRect().right > box.right + 0.5);
  expect(sticksOut.map((each) => each.outerHTML.slice(0, 80))).toEqual([]);
  for (const control of [...card.querySelectorAll("button")]) {
    expect(control.getBoundingClientRect().height, control.textContent ?? "").toBeGreaterThanOrEqual(44);
  }
});

test("on a phone the card fits its width and each control is 44px tall", async () => {
  await page.viewport(390, 844);
  const { card } = renderCard(planQuestion(DOUBT_ID));
  await userEvent.click(button(card, "+ Detail"));
  await new Promise((resolve) => requestAnimationFrame(resolve));

  const box = card.getBoundingClientRect();
  const sticksOut = [...card.querySelectorAll("*")].filter((each) => each.getBoundingClientRect().right > box.right + 0.5);
  expect(sticksOut.map((each) => each.outerHTML.slice(0, 80))).toEqual([]);
  for (const control of [...card.querySelectorAll("button")]) {
    expect(control.getBoundingClientRect().height, control.textContent ?? "").toBeGreaterThanOrEqual(44);
  }
});
