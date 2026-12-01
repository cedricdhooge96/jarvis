import { readFileSync } from "node:fs";
import {
  cardItems,
  claudeLog,
  continueWithoutIssue,
  fakeScenario,
  gateQuestions,
  liveBatch,
  readStore as store,
  recordLiveNotices,
  select,
  sendRequest,
  iterationOf,
  looseStartCard,
  newBatch,
  pressStart,
  takeLiveNotices,
  waitForGate,
  waitInPage,
  waitUntil,
} from "../support.mjs";

/**
 * The Items the fake `claude` was called to rate, in call order (`FAKE_CLAUDE_LOG`, `wdio.conf.mjs`):
 * each prompt's task line, its last line led by "Rate GitHub issue #" (the data comes first, fenced).
 */
function claudeCalls() {
  return readFileSync(process.env.JARVIS_E2E_CLAUDE_LOG, "utf8")
    .split("\n")
    .filter(Boolean)
    .map((line) => JSON.parse(line))
    .filter((entry) => entry.argv)
    .map((entry) => [...(entry.stdin ?? "").matchAll(/^Rate GitHub issue #(\S+) in (\S+?)\.?$/gm)].at(-1)?.slice(1).reverse().join("#"));
}

/**
 * What the batch rates on the recorded acme board (`fixtures/github/project-acme-7-*`; no rating cap
 * since user-flow P3, so every Item): their Tier, and the TLDR the fake `claude` gives
 * (`fixtures/claude/acme-demo-17.json`, else its default).
 */
const RATED = {
  "acme-demo-19": { tier: "c2/medium", tldr: "The fake rater rated acme/demo#19. Done when the fake's check passes." },
  "acme-demo-22": { tier: "c2/medium", tldr: "The fake rater rated acme/demo#22. Done when the fake's check passes." },
  "acme-demo-20": { tier: "c2/medium", tldr: "The fake rater rated acme/demo#20. Done when the fake's check passes." },
  "acme-demo-17": {
    tier: "c2/high",
    tldr: "Store each audit entry in its own table, indexed on the user and the time. Entries are written once and never updated or deleted. Done when the table, its index and the writer exist with tests.",
  },
  "acme-api-5": { tier: "c2/medium", tldr: "The fake rater rated acme/api#5. Done when the fake's check passes." },
};

/**
 * The Items the batch's start card lists (`domain::gate`, board 4.4), in its order: the `resume` Items (the In
 * Progress cards, Ruling R37: they resume on the user's message), the `todo` Items, then the Item whose PR its Start
 * lets the app follow (acme-demo-19 on PR #42, Plan 3A).
 */
const ROWS = ["acme-demo-22", "acme-demo-20", "acme-demo-17", "acme-api-5", "acme-demo-19"];

/** The text request: it names the clone folder `api` as a whole word, so it is for acme/api. */
const TEXT_REQUEST = "the api times out on large exports";

/** The issue request: acme/demo#101 is no Item of the board, so the Run reads it from GitHub. */
const ISSUE_REQUEST = "https://github.com/acme/demo/issues/101";

/** The rating Question the clarify answers: acme-demo-17's first (`fixtures/claude/acme-demo-17.json`). */
const RATING_QUESTION = "acme-demo-17-1";

/** The start card `id` shows in the Questions column (its column card on a desktop window: head, title, Open, Not now). */
function expectStartCard(id) {
  return waitInPage((card) => document.querySelector(`[data-testid='question-${card}']`) !== null, [id], { message: `the start card ${id} showing` });
}

/** The row of `item` on the open start card `card`, as the store holds it. */
function rowOf(card, item) {
  return store().hud.questions[card].rows.find((row) => row.item === item);
}

/** Whether `id`'s hex is the selected one (its `aria-pressed`), read in the page. */
function isSelected(id) {
  return browser.execute((item) => document.querySelector(`[data-testid='hex-${item}']`)?.getAttribute("aria-pressed") === "true", id);
}

/** The selected Item's panel text (`[data-part='tldr']`). */
function panelText() {
  return browser.execute(() => document.querySelector("[data-part='tldr']")?.textContent ?? "");
}

/** The request doc of `text` in the store, once the engine took it. */
function takenRequest(text) {
  return waitUntil(
    () => {
      const doc = Object.values(store().inbox).find((candidate) => candidate.kind === "request" && candidate.text === text);
      return doc?.doneAt && doc;
    },
    { message: `the request ${JSON.stringify(text)} taken` },
  );
}

describe("a whole batch in the app: project acme/7, the fake GitHub and the fake claude", () => {
  let gate;

  it("starts the batch: the five rated Items show their TLDR, and its start card lists the Items it would start", async () => {
    const started = await newBatch(iterationOf("acme/7"), { agentsAtOnce: 2 });
    expect(started).not.toHaveProperty("agentsAtOnce");
    await waitForGate();

    const { items } = store().hud;
    const rated = Object.fromEntries(
      Object.entries(items)
        .filter(([, item]) => item.tier)
        .map(([id, item]) => [id, { tier: item.tier, tldr: item.tldr }]),
    );
    expect(rated).toEqual(RATED);
    const todo = Object.entries(items).filter(([, item]) => item.class === "todo");
    expect(todo.map(([id, item]) => [id, item.next ?? null])).toEqual([
      ["acme-demo-17", null],
      ["acme-api-5", null],
    ]);
    for (const [id, { tldr }] of Object.entries(RATED)) {
      await select(id);
      await waitUntil(async () => (await panelText()).includes(tldr), { message: `${id}'s panel showing its TLDR` });
    }

    gate = await waitForGate({ items: ROWS });
    // Each row's Tier is its rating's; acme-demo-19 follows its PR #42; the In Progress cards resume.
    expect(rowOf(gate, "acme-demo-17")).toMatchObject({ tier: "c2/high", follows: null, resumes: false });
    expect(rowOf(gate, "acme-api-5")).toMatchObject({ tier: "c2/medium", follows: null, resumes: false });
    expect(rowOf(gate, "acme-demo-19").follows).toBe(42);
    expect([rowOf(gate, "acme-demo-22").resumes, rowOf(gate, "acme-demo-20").resumes]).toEqual([true, true]);
    await expectStartCard(gate);
  });

  it("shows acme-demo-17's rating Question; I need to clarify leaves it waiting for you, and its row says a question comes first", async () => {
    await select("acme-demo-17");
    const card = `[data-testid='question-${RATING_QUESTION}']`;
    await expect($(card)).toBeDisplayed();
    await $(`#answer-${RATING_QUESTION}`).setValue("Which users count as deleted: closed accounts too?");

    await $(`${card} [data-action='clarify']`).click();

    await waitInPage((selector) => document.querySelector(`${selector} [data-status='waiting']`)?.textContent === "waiting for you", [card], {
      message: `${RATING_QUESTION} waiting for you`,
    });
    const answer = Object.values(store().inbox).find((doc) => doc.kind === "answer" && doc.question === RATING_QUESTION);
    expect(answer).toMatchObject({ clarify: true, answer: "Which users count as deleted: closed accounts too?" });
    gate = await waitForGate({ items: ROWS });
    await waitUntil(() => rowOf(gate, "acme-demo-17")?.questionFirst === true, { message: "acme-demo-17's row: a question first" });
    await expectStartCard(gate);
  });

  it("a held text request naming the api clone asks its issue draft first; Continue without an issue makes acme-api-req-1, loose and rated, with a start card of its own", async () => {
    // Held for the user's Yes ("Hold for my Yes", D5): a loose request Item starts once rated otherwise.
    await sendRequest(TEXT_REQUEST, { hold: true });

    // Board 4.2 (P3 Task 8): the draft card comes before any Item; the spec makes no issue.
    const doc = await continueWithoutIssue(TEXT_REQUEST);
    expect(doc).toMatchObject({ type: "text", item: "acme-api-req-1", note: null });
    await waitUntil(() => store().hud.items["acme-api-req-1"]?.tier, { message: "acme-api-req-1 rated" });
    const item = store().hud.items["acme-api-req-1"];
    expect(item).toMatchObject({ n: "req-1", source: "hud", class: "todo", tier: "c2/medium" });
    // Loose work (P3): in no batch, so not on the batch's card; its own one-row card asks its Yes.
    expect(item.batch ?? null).toBeNull();
    const [loose, card] = await waitUntil(() => looseStartCard("acme-api-req-1"), { message: "acme-api-req-1's own start card" });
    expect(cardItems(card)).toEqual(["acme-api-req-1"]);
    // An Item's card shows with its Item selected.
    await select("acme-api-req-1");
    await expectStartCard(loose);
    expect(await waitForGate({ items: ROWS })).toBe(gate);
    expect(claudeCalls().filter(Boolean).toSorted()).toEqual(["acme/api#5", "acme/api#req-1", "acme/demo#17", "acme/demo#19", "acme/demo#20", "acme/demo#22"]);
  });

  it("an issue request read at the start card meets a secondary limit: GitHub rate-limited shows once and goes after the reset, the card still open", async () => {
    await recordLiveNotices();
    await takeLiveNotices();
    // Ruling B-T14d: the limit lands on the call the user starts at the start card, the request's read
    // of its issue (`ReadIssues`), not on the poll (`ProbeProject`, `ProbeIssues`).
    await fakeScenario({ control: "nextSecondaryLimitOn", operation: "ReadIssues", retryAfter: 5 });

    await sendRequest(ISSUE_REQUEST, { type: "issue", repo: "acme/demo" });

    const doc = await takenRequest(ISSUE_REQUEST);
    expect(doc).toMatchObject({ type: "issue", item: "acme-demo-101", note: null });
    expect(store().hud.items["acme-demo-101"]).toMatchObject({ n: 101, source: "hud" });
    await waitInPage(() => document.querySelector("[data-testid='live-notice']") === null, [], { message: "the GitHub notice gone" });
    const notices = (await takeLiveNotices()).filter((text) => text !== "");
    expect(notices).toHaveLength(1);
    expect(notices[0]).toMatch(/^GitHub rate-limited until \d\d:\d\d$/);
    // acme-demo-101 is a resume Item: the card's rows are the same, so the card stays.
    expect(await waitForGate({ items: ROWS })).toBe(gate);
    expect(liveBatch().state).toBe("open");
    await expectStartCard(gate);
  });

  it("Not now starts nothing: the batch stays open, its Items wait, and the card leaves the open Questions", async () => {
    const taken = await pressStart(gate, "not-now");

    expect(taken).toMatchObject({ answer: "Not now", note: null });
    expect(liveBatch().state).toBe("open");
    expect(store().hud.items["acme-api-5"].class).toBe("todo");
    // Nor does the held request Item's card: no Worker anywhere.
    expect(claudeLog().filter(({ argv }) => argv.includes("--bg"))).toEqual([]);
    expect(gateQuestions()).toEqual([]);
  });
});
