import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { page, userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../index.css";
import { fromStore } from "../model/fromStore";
import type { StoredItem, StoredQuestion } from "../model/types";
import type { InboxDoc } from "../protocol/generated/InboxDoc";
import type { Question } from "../protocol/generated/Question";
import type { Request } from "../protocol/generated/Request";
import { loadFixture } from "../transport/fixture";
import { QuestionCard } from "./QuestionCard";
import { DESKTOP_WINDOW, mountApp, PendingFilesProvider, PHONE_WINDOW, SAMPLES, seeded, settingsDialog, unmountAll } from "./test-support";

const VIEWPORT = [window.innerWidth, window.innerHeight] as const;

afterEach(async () => {
  unmountAll();
  await page.viewport(...VIEWPORT);
});

const ID = "setup-acme--api";
const fixture = loadFixture("parity");
const inputs = fromStore(fixture.hud, fixture.inbox);
const GOLD = "rgb(242, 184, 75)";
const GOLD_TINT = "rgb(23, 19, 10)";

/** The parity fixture's setup card. */
function setupQuestion(): StoredQuestion {
  const question = inputs.questions.find((each) => each.id === ID);
  if (!question) {
    throw new Error(`the parity fixture has no ${ID}`);
  }
  return question;
}

/** Renders the card of `question` with the parity Items; resolves the docs it writes and the Edit presses. */
function renderCard(question: StoredQuestion, { role = "desktop" as "desktop" | "remote", writable = true } = {}) {
  const docs: InboxDoc[] = [];
  const edits: string[] = [];
  const send = (request: Request) => {
    if (request.type === "inbox.add") {
      docs.push(request.doc);
    }
    return Promise.resolve({ req: null, ok: true, rev: 1 });
  };
  const items = new Map<StoredItem["id"], StoredItem>(inputs.items.map((item) => [item.id, item]));
  render(
    <QuestionCard
      question={question}
      item={undefined}
      items={items}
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
      answering={{ has: () => false, start: () => true, finish() {} }}
      writable={writable}
      send={send}
      now={() => Date.parse(fixture.now)}
      onAnswered={() => {}}
      onClarified={() => {}}
      onNotice={() => {}}
      onOpenSetup={(repo) => edits.push(repo)}
    />,
    { wrapper: PendingFilesProvider },
  );
  return { card: screen.getByTestId(`question-${question.id}`), docs, edits };
}

const button = (card: HTMLElement, name: string) => within(card).getByRole("button", { name });

test("a_setup_question_is_a_gold_setup_card", () => {
  const { card } = renderCard(setupQuestion());

  // Decision D1 (board P1-A): a gold card in Needs you, its head SETUP? with the repository and the Items that wait.
  const look = getComputedStyle(card);
  expect([look.borderTopColor, look.backgroundColor]).toEqual([GOLD, GOLD_TINT]);
  expect(card.querySelector("h2")!.textContent).toBe("How Jarvis works in acme/api");
  expect(card.textContent).toContain("SETUP? · acme/api · 2 Items wait");
  // Board 3.5's rows, each its label, value and chip: a description list.
  const terms = [...card.querySelectorAll("dt")].map((term) => term.textContent);
  // P1-A's Merge row went with the step-shaped rows into the flows (user-flow P4).
  expect(terms).toEqual(["Install", "Checks", "Dev server", "PR template", "Reviewers", "Board", "Issue creation", "Permissions", "Flow"]);
  // Looks right is the recommended answer, gold and filled; Edit is dim beside it. Decision D9 U3 B: at the left,
  // Looks right first, as the MERGE? card and the other house cards.
  const looksRight = button(card, "Looks right");
  expect([getComputedStyle(looksRight).backgroundColor, looksRight.dataset["action"], looksRight.dataset["option"]]).toEqual([GOLD, "answer", "0"]);
  expect(button(card, "Edit").dataset["action"]).toBe("edit-setup");
  const actions = card.querySelector<HTMLElement>("[data-part=setup-actions]")!;
  expect([...actions.querySelectorAll("button")].map((each) => each.textContent)).toEqual(["Looks right", "Edit"]);
  expect(Math.round(looksRight.getBoundingClientRect().left - actions.getBoundingClientRect().left)).toBe(0);
});

test("rows_follow_board_3_5_and_carry_their_chips", () => {
  // The parity card with its Files to copy set here: a row board 3.5 does not draw shows once it is not the default.
  const question = setupQuestion();
  const block = question.kind === "choice" ? question.setup : undefined;
  if (block === undefined || question.kind !== "choice") {
    throw new Error("no setup block");
  }
  const rows = block.rows.map((row) => (row.name === "filesToCopy" ? { ...row, value: [".env.local"], source: "setHere" as const } : row));
  const { card } = renderCard({ ...question, setup: { ...block, rows } });

  const chips = [...card.querySelectorAll<HTMLElement>("[data-part=source]")];
  expect(chips.map((chip) => [chip.dataset["source"], chip.textContent])).toEqual([
    ["found", "Found · lockfile"],
    ["needs you", "Needs you"],
    ["proposed", "Proposed"],
    ["found", "Found"],
    ["found", "Found"],
    ["set this or leave it", "set this or leave it"],
    ["set here", "Set here"],
    ["default", "Default"],
    ["default", "Default"],
    ["default", "Default"],
  ]);
  // Found is green; a guess, a gap the user must fill and a value the user set are gold (board 3.11, Decision D9 U2 A);
  // an optional row left empty is muted, as the default (D9 U4 B).
  const colour = (source: string) => getComputedStyle(chips.find((chip) => chip.dataset["source"] === source)!).color;
  expect(["found", "proposed", "needs you", "set this or leave it", "set here"].map(colour)).toEqual([
    "rgb(91, 227, 154)",
    GOLD,
    GOLD,
    "rgb(143, 166, 186)",
    GOLD,
  ]);
});

test("no_tests_shows_the_gold_line_and_the_add_button", async () => {
  const { card, docs } = renderCard(setupQuestion());

  const checks = ([...card.querySelectorAll("dt")].find((term) => term.textContent === "Checks")!.nextElementSibling as HTMLElement).querySelector<HTMLElement>("[data-part=value]")!;
  expect(checks.textContent).toBe("none found");
  expect(getComputedStyle(checks).color).toBe(GOLD);
  // Spec §5.3, board 3.5: what no tests means, in gold, and the offer of a test setup as its own Item.
  const line = within(card).getByText("Agents write the change without tests. The review stays on. Manual QA is the proof.");
  expect(getComputedStyle(line).color).toBe(GOLD);
  await act(async () => fireEvent.click(button(card, "Add a test setup as an Item")));

  await waitFor(() => expect(docs).toHaveLength(1));
  expect(docs[0]).toMatchObject({ kind: "request", type: "text", repo: "acme/api", text: "Add a test setup to acme/api: a test runner, one test, and a check command.", attachments: [] });
  // One press, one request: the card says it went.
  expect(button(card, "Add a test setup as an Item").hasAttribute("disabled")).toBe(true);
  expect(card.textContent).toContain("Asked as an Item.");
});

test("a card with tests shows no gold line and no add button", () => {
  const question = setupQuestion() as Extract<StoredQuestion, { kind: "choice" }>;
  const { card } = renderCard({ ...question, setup: { ...question.setup!, noTests: false } });

  expect(within(card).queryByRole("button", { name: "Add a test setup as an Item" })).toBeNull();
  expect(card.textContent).not.toContain("Manual QA is the proof.");
});

test("edit_opens_the_setup_tab", async () => {
  const { card, docs, edits } = renderCard(setupQuestion());

  await act(async () => fireEvent.click(button(card, "Edit")));

  // Edit opens Settings at the repository's setup and sends nothing: the engine keeps the card open either way.
  expect(edits).toEqual(["acme/api"]);
  expect(docs).toEqual([]);
});

test("edit_opens_the_setup_tab: in the app, Settings opens on Repositories at that repository's tab", async () => {
  for (const size of [DESKTOP_WINDOW, PHONE_WINDOW]) {
    await page.viewport(size[0], size[1]);
    // The card is acme/demo's, the second tab: Repositories alone would open on acme/api.
    const card = { ...(fixture.hud.questions[ID] as Extract<Question, { kind: "choice" }>) };
    card.repo = "acme/demo";
    card.question = "How Jarvis works in acme/demo";
    card.setup = { ...card.setup!, repo: "acme/demo" };
    mountApp({
      fixture: seeded({
        batch: { ...SAMPLES.batch, state: "working", repos: ["acme/api", "acme/demo"] },
        questions: { "setup-acme--demo": card },
        repos: {
          "acme/api": { state: "confirmed", proposal: null, connectedAt: fixture.now },
          "acme/demo": { state: "proposed", proposal: null, connectedAt: fixture.now },
        },
      }),
    });
    const shown = await screen.findByTestId("question-setup-acme--demo");

    await userEvent.click(within(shown).getByRole("button", { name: "Edit" }));

    await waitFor(() => expect(settingsDialog().open).toBe(true));
    const main = settingsDialog().querySelector<HTMLElement>(":scope > main")!;
    expect([...main.querySelectorAll<HTMLElement>("section[aria-labelledby]")].map((section) => section.dataset["part"]), size.join("x")).toEqual(["repositories"]);
    expect(settingsDialog().querySelector<HTMLElement>("[data-repo-tab][aria-selected=true]")?.dataset["repoTab"], size.join("x")).toBe("acme/demo");
    unmountAll();
  }
});

test("a_remote_tab_can_press_looks_right", async () => {
  const { card, docs } = renderCard(setupQuestion(), { role: "remote" });

  // Decision D4: any device may answer the card; Edit and the test setup's request are open to it too.
  expect([button(card, "Looks right"), button(card, "Edit"), button(card, "Add a test setup as an Item")].map((each) => each.hasAttribute("disabled"))).toEqual([false, false, false]);
  await act(async () => fireEvent.click(button(card, "Looks right")));

  await waitFor(() => expect(docs).toHaveLength(1));
  expect(docs[0]).toMatchObject({ kind: "answer", question: ID, questionAskedAt: "2026-10-30T09:58:00.000Z", answer: "Looks right", attachments: [] });
});

test("a HUD that cannot write locks Looks right and the request, not Edit", () => {
  const { card } = renderCard(setupQuestion(), { writable: false });

  expect([button(card, "Looks right"), button(card, "Edit"), button(card, "Add a test setup as an Item")].map((each) => each.hasAttribute("disabled"))).toEqual([true, false, true]);
});

test("closed, the card keeps its rows and says the answer", () => {
  const { card } = renderCard({ ...setupQuestion(), status: "answered", answer: "Looks right", answeredAt: "2026-10-30T09:59:00.000Z" });

  expect([...card.querySelectorAll("dt")]).toHaveLength(9);
  // Closed, only the rows' links into Settings stay (user-flow P4, board 3.5).
  expect(within(card).queryAllByRole("button").map((each) => each.textContent)).toEqual(["Change", "Change", "Open"]);
  expect(card.textContent).toContain("You answered: Looks right");
});

test("each row is one line: the link right after the value, the chip at the right of its first line (Ruling R47, board 3.5)", async () => {
  for (const [width, height] of [
    [1440, 900],
    [390, 844],
  ] as const) {
    await page.viewport(width, height);
    const { card } = renderCard(setupQuestion());
    for (const name of ["Issue creation", "Permissions", "Flow"]) {
      const term = [...card.querySelectorAll("dt")].find((each) => each.textContent === name)!;
      const cell = term.nextElementSibling as HTMLElement;
      const chip = cell.querySelector<HTMLElement>("[data-part=source]")!;
      const link = cell.querySelector<HTMLElement>("[data-action=setup-link]")!;
      const middle = (element: Element) => element.getBoundingClientRect().top + element.getBoundingClientRect().height / 2;
      // The chip stays on the term's line, at its right.
      expect(Math.abs(middle(chip) - middle(term)), `${name} at ${width}: the chip on the first line`).toBeLessThanOrEqual(8);
      if (width === 1440) {
        expect(Math.abs(middle(link) - middle(term)), `${name}: the link on the value's line`).toBeLessThanOrEqual(8);
      }
    }
    unmountAll();
  }
});

test("each setup card link shows one short word, its full words its name (Ruling R49)", () => {
  const { card } = renderCard(setupQuestion());
  const links = [...card.querySelectorAll<HTMLElement>("[data-action=setup-link]")];
  expect(links.map((link) => [link.textContent, link.getAttribute("aria-label")])).toEqual([
    ["Change", "Change in Flows"],
    ["Change", "Change in Permissions"],
    ["Open", "Open the flow builder"],
  ]);
});

// User-flow P5, D12 and P5-R14: a repository its first Item connected writes its trust at the first start, and its
// card carries the sentence; a connect the user made said it beside the press, and its card does not say it again.
test("the_setup_card_shows_the_trust_sentence_when_it_carries_it", () => {
  const SENTENCE = "Agents may run this repository's own hooks and tools.";
  const question = setupQuestion();
  if (question.kind !== "choice" || !question.setup) {
    throw new Error("the parity fixture's setup card has no setup block");
  }
  const setup = question.setup;
  const withTrust = (trust: boolean | undefined) => ({ ...question, setup: { ...setup, ...(trust === undefined ? {} : { trust }) } }) as StoredQuestion;
  const carried = renderCard(withTrust(true)).card;
  expect(carried.textContent).toContain(SENTENCE);
  unmountAll();
  const said = renderCard(withTrust(false)).card;
  expect(said.textContent).not.toContain(SENTENCE);
  unmountAll();
  // An engine from before the field: the card says it, as it did (the safe side of a consent).
  expect(renderCard(withTrust(undefined)).card.textContent).toContain(SENTENCE);
});
