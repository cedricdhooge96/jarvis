import { mkdirSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Locator, Page } from "@playwright/test";
import { pairRefusalText } from "../src/model/pairing";
import type { InboxEntry } from "../src/protocol/generated/InboxEntry";
import { devHook, expect, FIXTURES, readFixture, test } from "./support";
import { answeredQa, checkAndSave, closedRows, open, openHud, relayedQaRound2, type Shot } from "./sweep";

/*
 * The phone sweep (Remote Part B Task 8, spec §5.5): every screen a phone shows, at 390 × 844 with
 * touch, as a remote tab of the gateway (`&role=remote`). Each state passes the sweep's checks
 * (`sweep.ts`) and is saved as `test-results/phone/<state>.png` (ignored), which a Fable agent
 * judges. Settings has its own sweep, at a desktop's size too: `settings.spec.ts`.
 */

const PHONE = { width: 390, height: 844 };
const SHOTS = fileURLToPath(new URL("../test-results/phone/", import.meta.url));

test.use({ viewport: PHONE, hasTouch: true, isMobile: true });

test.beforeAll(() => {
  mkdirSync(SHOTS, { recursive: true });
});

/** Checks the state on the screen and saves it as `test-results/phone/<state>.png`. */
function sweep(page: Page, state: string, shot: Shot = {}): Promise<void> {
  return checkAndSave(page, state, `${SHOTS}${state}.png`, shot);
}

/** A real 640 × 400 PNG, drawn on a canvas in the page: a picked picture's bytes. */
async function picture(page: Page): Promise<Buffer> {
  const base64 = await page.evaluate(async () => {
    const canvas = new OffscreenCanvas(640, 400);
    const context = canvas.getContext("2d")!;
    context.fillStyle = "teal";
    context.fillRect(0, 0, 640, 400);
    context.fillStyle = "gold";
    context.fillRect(80, 80, 240, 120);
    const bytes = new Uint8Array(await (await canvas.convertToBlob({ type: "image/png" })).arrayBuffer());
    return btoa(Array.from(bytes, (byte) => String.fromCharCode(byte)).join(""));
  });
  return Buffer.from(base64, "base64");
}

for (const fixture of FIXTURES) {
  test(`${fixture}: the HUD as a remote tab`, async ({ page }) => {
    await openHud(page, fixture);
    await sweep(page, `fixture-${fixture}`);
  });
}

test("the board: every Item in reach, a fold opens, and a tap brings its panel into view", async ({ page }) => {
  await openHud(page, "working");
  const { hud } = readFixture("working");
  const folded = new Set(["done"]);
  for (const [id, item] of Object.entries(hud.items)) {
    if (item && item.class !== "todo" && !folded.has(item.class)) {
      await expect(page.getByTestId(`hex-${id}`), `the hex of ${id}`).toBeVisible();
    }
  }
  for (const fold of ["todo", "merged"]) {
    await page.getByTestId(`hex-fold-${fold}`).click();
    await expect(page.getByTestId(`hex-fold-${fold}`)).toHaveAttribute("aria-expanded", "true");
  }
  for (const id of Object.keys(hud.items)) {
    await expect(page.getByTestId(`hex-${id}`), `the hex of ${id}, its fold open`).toBeVisible();
  }
  await sweep(page, "board-folds-open", { part: page.getByTestId("hive") });

  await page.getByTestId("hex-acme-demo-112").click();
  const panel = page.locator("[data-part=tldr]");
  await expect(panel).toBeInViewport();
  await expect(panel).toContainText("#112");
  await sweep(page, "board-fold-item-selected");
});

// Improvements item 15 (Ruling I-4), board 0.1: a Worker whose start is in flight (the engine's `startInFlight`, Ruling
// R14) is STARTING, its cell says it starts (`data-word`, its `cell-starting` look), and its card says "starting a
// worker"; once its start lands (no longer in flight) it is WORKING.
test("a starting Worker: its cell and its card, until the start lands", async ({ page }) => {
  await openHud(page, "starting");
  const cell = page.locator(".cell", { has: page.getByTestId("hex-acme-demo-102") });
  await expect(cell).toHaveAttribute("data-word", "STARTING");
  await expect(cell).toHaveClass(/\bcell-starting\b/);
  await page.getByTestId("hex-acme-demo-102").click();
  const status = page.locator(".panel-status");
  await expect(status).toBeInViewport();
  await expect(status).toContainText("starting a worker");
  await sweep(page, "starting-worker-selected");
  await sweep(page, "starting-worker-card", { part: status });

  await devHook(page, "setStartsInFlight", []);
  await expect(cell).toHaveAttribute("data-word", "WORKING");
  await expect(cell).toHaveClass(/\bcell-working\b/);
  await expect(status).toContainText("a worker is on it");
});

test("each Question card, open", async ({ page }) => {
  await openHud(page, "working");
  const { hud } = readFixture("working");
  for (const [id, question] of Object.entries(hud.questions)) {
    if (question?.item) {
      await page.getByTestId(`hex-${question.item}`).click();
    }
    const card = page.getByTestId(`question-${id}`);
    await card.scrollIntoViewIfNeeded();
    await expect(card).toBeVisible();
    await sweep(page, `card-${question?.kind ?? id}`, { part: card });
  }
  // The QA card's first test, opened. (The permission card has no terminal to open since parity fix 5: board 5.10
  // sends no one to a terminal.)
  const permission = page.getByTestId("question-acme-demo-101-5");
  await page.getByTestId("hex-acme-demo-105").click();
  const qa = page.getByTestId("question-acme-demo-105-1");
  await qa.locator("button[aria-expanded=false]").first().click();
  await sweep(page, "card-qa-open-test", { part: qa });
  // A FAIL with its note, which turns Send results on.
  await qa.locator("[data-action=qa-mark][data-verdict=fail]").first().click();
  await qa.locator("[data-qa-note]").first().fill("The button sits under the table on a phone, not above it.");
  await expect(qa.locator("[data-action=qa-send]")).toBeEnabled();
  await sweep(page, "card-qa-fail-send", { part: qa });
  // Next folds the failed test to its row, its note under its title (its line break kept, a long URL wrapped inside
  // the row), and opens the next test.
  await qa.locator("[data-qa-note]").first().fill("The button sits under the table.\nhttps://example.test/runs/export?filter=failed&columns=id,name,started,finished,duration");
  await qa.locator("[data-action=qa-next]").click();
  await expect(qa.locator("[data-action=qa-next]")).toHaveCount(0);
  await sweep(page, "card-qa-fail-folded", { part: qa });

  // The choice card's clarify composer.
  await page.getByTestId("hex-acme-demo-101").click();
  const choice = page.getByTestId("question-acme-demo-101-1");
  await choice.locator("[data-action=clarify]").click();
  await choice.scrollIntoViewIfNeeded();
  await sweep(page, "card-choice-clarify", { part: choice });

  // A permission decided from this phone: its row says so ("remote: Phone").
  await permission.getByRole("button", { name: "Allow" }).click();
  const decided = page.locator("[id='toggle-acme-demo-101-5']");
  await expect(decided).toBeVisible();
  await decided.click();
  await expect(page.getByText("remote: Phone")).toBeVisible();
  await decided.scrollIntoViewIfNeeded();
  await sweep(page, "card-permission-decided-remote");
});

/**
 * A control's background and border colour while it is held down (pointer down, not up) and at
 * rest. The pointer leaves before it lets go, so the press clicks nothing. Headless Chromium sets
 * no `:active` for a CDP touch (a held touchStart, a tap gesture, an 800ms hold: none did), so the
 * press is the mouse's, in this touch context, where `(hover: hover)` does not match.
 */
async function heldAndRest(page: Page, control: Locator, shot: string): Promise<{ rest: string[]; held: string[] }> {
  await control.scrollIntoViewIfNeeded();
  const read = () => control.evaluate((element) => [getComputedStyle(element).backgroundColor, getComputedStyle(element).borderTopColor]);
  const rest = await read();
  const box = (await control.boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  try {
    const held = await read();
    // The held look beside its neighbours, for the by-eye judgement of "visible at a glance".
    await page.screenshot({ path: `${SHOTS}pressed-${shot}.png`, clip: { x: 0, y: Math.max(0, box.y - 60), width: PHONE.width, height: box.height + 120 } });
    return { rest, held };
  } finally {
    await page.mouse.move(1, 1);
    await page.mouse.up();
  }
}

test("a press shows on each button variant and on a hex, with no hover on a touch screen", async ({ page }) => {
  await openHud(page, "working", "desktop");
  expect(await page.evaluate(() => matchMedia("(hover: none)").matches), "the touch project has no hover").toBe(true);
  await page.getByTestId("hex-acme-demo-101").click();
  // `ghost` is the one variant no screen shows today, and `attention` none on a phone since its Needs you list took the
  // line of the other Items' names (board 7.6): `pressed.test.tsx` presses both. The list's row is pressed here.
  const controls: Record<string, Locator> = {
    primary: page.locator("[data-action=approve]").first(),
    secondary: page.getByTestId("add-work"),
    link: page.locator("[data-action=toggle-brief]"),
    "needs-you row": page.locator("[data-action=open-ask]").first(),
    // Stop went with the `stop` command (user-flow P3 Task 1): a permission card's Deny is the danger variant here.
    danger: page.locator("[data-action=approve][data-decision=deny]").first(),
    hex: page.getByTestId("hex-acme-demo-106"),
  };
  for (const [name, control] of Object.entries(controls)) {
    const { rest, held } = await heldAndRest(page, control, name);
    expect(held, `${name}: held down, its colours change`).not.toEqual(rest);
  }
  // Nothing was clicked: no dialog opened and the permission card still waits.
  await expect(page.locator("dialog:modal")).toHaveCount(0);
  await expect(page.locator("[data-action=approve][data-decision=deny]").first()).toBeVisible();
});

test("no hover look sticks on a touch screen: a link, a button and Settings' gear stay as they rest under the pointer", async ({ page }) => {
  await openHud(page, "working", "desktop");
  await page.getByTestId("hex-request-1793353680000-request-other").click();
  // The request panel's repository: a `TextLink`, which wears the base `a` colours (a badge has its own name).
  const link = page.locator("a[href]:not([aria-label])").first();
  await expect(link).toBeVisible();
  const gear = page.getByTestId("settings").locator("svg");
  const looks = {
    link: [link, () => link.evaluate((element) => getComputedStyle(element).color)],
    button: [page.getByTestId("add-work"), () => page.getByTestId("add-work").evaluate((element) => getComputedStyle(element).borderTopColor)],
    gear: [page.getByTestId("settings"), () => gear.evaluate((element) => getComputedStyle(element).rotate)],
  } as const;
  for (const [name, [control, read]] of Object.entries(looks)) {
    await control.scrollIntoViewIfNeeded();
    const rest = await read();
    await control.hover();
    expect(await read(), `${name} under the pointer`).toBe(rest);
    await page.mouse.move(1, 1);
  }
});

// Issue #34: the selected look is no hover look, so a touch screen shows it whole: the glow, the accent in the fill and
// the 3px line on its keyline outside the ring.
test("a selected cell shows its lift and its line on a touch screen, with no hover", async ({ page }) => {
  await openHud(page, "working", "desktop");
  expect(await page.evaluate(() => matchMedia("(hover: none)").matches), "the touch project has no hover").toBe(true);
  const hex = page.getByTestId("hex-acme-demo-106");
  const cell = page.locator(".cell", { has: hex });
  await hex.scrollIntoViewIfNeeded();
  const look = () =>
    cell.evaluate((root) => {
      const line = root.querySelector(".cell-selection");
      return {
        filter: getComputedStyle(root).filter,
        fill: getComputedStyle(root.querySelector(".hx")!).backgroundColor,
        line: line ? [getComputedStyle(line).stroke, getComputedStyle(line).strokeWidth] : null,
        keyline: root.querySelector(".cell-selection-keyline") !== null,
      };
    });
  const rest = await look();
  expect(rest, "at rest").toMatchObject({ filter: "none", line: null, keyline: false });
  await hex.click();
  await page.mouse.move(1, 1);
  await expect(hex).toHaveAttribute("aria-pressed", "true");
  await expect.poll(look).toMatchObject({ line: ["rgb(155, 232, 255)", "3px"], keyline: true });
  // The glow fades in over 160ms.
  await expect.poll(async () => (await look()).filter).toMatch(/^drop-shadow\(.* 10px\)$/);
  const selected = await look();
  expect(selected.fill, "the accent lifts the fill").not.toBe(rest.fill);
  await sweep(page, "selected-cell", { part: cell });
});

test("an answered Question's row, shut and open, and a picked file", async ({ page }) => {
  await openHud(page, "working");
  await page.getByTestId("hex-acme-demo-101").click();
  const confirm = page.getByTestId("question-acme-demo-101-2");
  await confirm.getByRole("button", { name: /^B/ }).click();
  const row = page.locator("[id='toggle-acme-demo-101-2']");
  await expect(row).toBeVisible();
  await row.scrollIntoViewIfNeeded();
  await sweep(page, "answered-row");
  await row.click();
  await sweep(page, "answered-row-open");

  const text = page.getByTestId("question-acme-demo-101-3");
  await text.locator("input[type=file]").setInputFiles({
    name: `a-screenshot-of-the-export-button-with-a-very-long-name-${"x".repeat(30)}.png`,
    mimeType: "image/png",
    buffer: Buffer.from("89504e470d0a1a0a", "hex"),
  });
  await expect(text.locator("[data-action=remove-file]").first()).toBeVisible();
  await text.scrollIntoViewIfNeeded();
  await sweep(page, "card-text-file", { part: text });

  // A long free answer: its row's tooltip on a desktop, whole on the phone's row.
  const which = page.getByTestId("question-acme-demo-101-3");
  await which.getByRole("textbox").fill(`runs-${"export-of-the-visible-rows-".repeat(4)}final.csv, named after the filter in use`);
  await which.locator("[data-action=answer-text]").evaluate((form) => (form as HTMLFormElement).requestSubmit());
  const longRow = page.locator("[id='toggle-acme-demo-101-3']");
  await expect(longRow).toBeVisible();
  await longRow.scrollIntoViewIfNeeded();
  await sweep(page, "answered-row-long-answer", { part: longRow });
});

/**
 * An answered QA plan keeps the QA look (the user's look at 3c): its shut row reads "Answered · QA" in the QA
 * tone with the QA rule down its left edge, and opens to the read-only plan in its QA frame, a FAIL red and the
 * passes green. At the phone's size here and at a desktop's in the describe below.
 */
async function answeredQaSweep(page: Page, shot: (state: string, part: Locator) => Promise<void>): Promise<void> {
  await openHud(page, "working");
  const row = await answeredQa(page);
  const toggle = row.locator("[data-action=expand]");
  await expect(toggle).toHaveText(/^Answered · QA · demo-105 · \d\d:\d\d/);
  await row.scrollIntoViewIfNeeded();
  await shot("answered-qa-row", row);
  await toggle.click();
  const card = row.getByTestId("question-acme-demo-105-1");
  await expect(card).toBeVisible();
  await expect(card.locator("[data-action=qa-send]")).toHaveCount(0);
  await shot("answered-qa-row-open", row);
  // Relayed to the Worker, then round 2: the round-1 row says "Sent to Jarvis" beside its QA heading, under the open round-2 card.
  await openHud(page, "working");
  const relayed = await relayedQaRound2(page);
  await expect(relayed.locator("[data-action=expand]")).toHaveText(/^Answered · QA · demo-105 · \d\d:\d\dSent to Jarvis \d\d:\d\d/);
  await expect(page.getByTestId("question-acme-demo-105-2")).toContainText("QA · demo-105 · round 2");
  await shot("answered-qa-relayed-round-2", page.getByTestId("question-acme-demo-105-2").locator(".."));
  await relayed.scrollIntoViewIfNeeded();
  await shot("answered-qa-relayed-row", relayed);
  // Round 2 answered and relayed too: its row is the longest heading a row has ("· round 2") beside its relay.
  await page.evaluate((entries) => window.__jarvisDev?.take(entries), [
    { id: "1793354000000-answer-qa-2", kind: "answer", question: "acme-demo-105-2", questionAskedAt: "2026-10-30T09:58:00.000Z", answer: "QA1 PASS\nQA2 PASS\nQA3 PASS\nQA4 PASS\nQA5 PASS", attachments: [], at: "2026-10-30T09:59:00.000Z", doneAt: "2026-10-30T09:59:30.000Z", note: "Sent to gh-105 with the QA results." },
  ] as InboxEntry[]);
  const round2 = page.getByTestId("row-acme-demo-105-2");
  await expect(round2.locator("[data-action=expand]")).toHaveText(/^Answered · QA · demo-105 · round 2 · \d\d:\d\dSent to Jarvis \d\d:\d\d/);
  await round2.scrollIntoViewIfNeeded();
  await shot("answered-qa-relayed-round-2-row", round2);

  // Every other kind's closed row keeps its card's tone (the user, after 3c): a Question's solid gold frame, a permission prompt's dashed gold one (board 0.1).
  await openHud(page, "working");
  const rows = await closedRows(page);
  await expect(rows.choice.locator("[data-action=expand]")).toContainText(/Not taken \d\d:\d\d: answer one of the options/);
  for (const [kind, row] of Object.entries(rows)) {
    await expect(row, kind).toHaveClass(kind === "permission" ? /border-state-permission/ : /border-state-question/);
    await row.scrollIntoViewIfNeeded();
    await shot(`closed-${kind}`, row);
  }
}

test("an answered QA plan's row and its read-only card keep the QA look", async ({ page }) => {
  await answeredQaSweep(page, (state, part) => sweep(page, state, { part }));
});

test.describe("at a desktop's size", () => {
  test.use({ viewport: { width: 1440, height: 900 }, hasTouch: false, isMobile: false });

  test("an answered QA plan's row and its read-only card keep the QA look", async ({ page }) => {
    await answeredQaSweep(page, (state, part) => sweep(page, `desktop-${state}`, { part }));
  });

  test("Plan first in each state, the routing's three cards and an old gate's start card", async ({ page }) => {
    await routingSweep(page, (state, part) => sweep(page, `desktop-${state}`, part ? { part } : {}));
  });
});

test("Plan first in each state, the routing's three cards and an old gate's start card", async ({ page }) => {
  await routingSweep(page, (state, part) => sweep(page, state, part ? { part } : {}));
});

/** The rating of item 111 the routing sweep gives it: a plan needed, rated `c3/high` (the engine clamped its start to `c2/high`). */
const RATED_111 = {
  tier: "c2/high",
  ratedAt: "2026-10-30T08:00:00.000Z",
  rating: { tier: "c3/high", plan: "needed", planReason: "A new flow across the picker and its locale.", signals: { size: "few", clarity: "named", novelty: "edit", risk: "data", tests: "present" } },
};

/** A Question of item 111 (`acme-demo-111`) asked at the fixture's morning. */
const of111 = (fields: Record<string, unknown>) => ({ item: "acme-demo-111", recommended: null, draft: null, askedAt: "2026-10-30T09:40:00Z", ...fields });

/**
 * Rater plan Task 11's HUD states on the `working` board (desktop role, so the switch can send):
 * item 111 rated with a plan needed and a start the engine clamped; its panel's Tier and "Plan
 * first" from the rating, sent, set here, while its planner runs and once it started; an old gate's
 * start card (the Tier the engine clamped); the ceiling `choice`, the usage-window `confirm` and the
 * plan's doubt `confirm` with its planner answer.
 */
async function routingSweep(page: Page, check: (state: string, part?: Locator) => Promise<void>): Promise<void> {
  await openHud(page, "working", "desktop");
  await devHook(page, "apply", { items: { "acme-demo-111": RATED_111 } });
  await page.getByTestId("hex-acme-demo-111").click();
  const panel = page.locator("[data-part=tldr]");
  const toggle = panel.getByRole("switch", { name: /Plan first/ });
  await expect(panel.locator("[data-part=tier]")).toHaveText("Tier: sonnet, high (rated opus, high)");
  await expect(toggle).toHaveAttribute("aria-checked", "true");
  await expect(panel.locator("[data-part=plan-first]")).toHaveText("the rating asks for a plan");
  await check("item-plan-first-rating", panel);

  await toggle.click();
  await expect(panel.locator("[data-part=plan-first]")).toHaveText("off · sent, waits for Jarvis");
  await expect(toggle).toBeDisabled();
  await check("item-plan-first-sent", panel);
  // Jarvis takes it (the engine takes a plan command with no note): set here, off.
  const sent = (await page.evaluate(() => window.__jarvisDev!.inbox())).filter((doc) => doc.kind === "command" && doc.type === "plan");
  await devHook(page, "take", sent.map((doc) => ({ ...doc, doneAt: doc.at, note: null })) as InboxEntry[]);
  await expect(panel.locator("[data-part=plan-first]")).toHaveText("set here");
  await expect(toggle).toHaveAttribute("aria-checked", "false");
  await check("item-plan-first-set-here", panel);

  // An old gate (the migrated `run-<k>`) lists 111 (planned first again by a newer command) and 102: a start card.
  await toggle.click();
  const again = (await page.evaluate(() => window.__jarvisDev!.inbox())).filter((doc) => doc.kind === "command" && doc.type === "plan" && doc.doneAt === null);
  await devHook(page, "take", again.map((doc) => ({ ...doc, doneAt: doc.at, note: null })) as InboxEntry[]);
  await devHook(page, "apply", {
    questions: {
      "run-1": {
        kind: "confirm",
        item: null,
        question: "Start and follow these?",
        recommended: "Yes",
        evidence: "The first gate.",
        options: ["Yes", "No"],
        draft: "1. acme/demo#111 Fix the date picker in Safari: sonnet/high, standard, plan: pending\n   claude --bg --name gh-111-plan --model opus --effort high (rated opus/high, ceiling)",
        items: ["acme-demo-111", "acme-demo-102"],
        askedAt: "2026-10-30T09:30:00Z",
      },
    },
  });
  const gate = page.getByTestId("question-run-1");
  // Its row starts on the Tier the engine clamped, the rated one beside it, with the rating's size and risk.
  await expect(gate.locator("li[data-item='acme-demo-111'] [data-part=model]")).toHaveText("sonnet, high (rated opus, high)");
  await expect(gate.locator("li[data-item='acme-demo-111'] [data-part=size]")).toHaveText("medium · data");
  await gate.scrollIntoViewIfNeeded();
  await check("card-start-old-gate", gate);
  await devHook(page, "apply", { questions: { "run-1": { __delete__: true } } });

  // The three cards of the routing, on item 111.
  await devHook(page, "apply", {
    questions: {
      "ceiling-acme-demo-111-1": of111({
        kind: "choice",
        question: "#111 stopped at opus/high: the migration conflicts with #4. Try once on fable/high?",
        recommended: "Leave it blocked",
        evidence: "A fable call can bill usage credits without asking, on plans where fable usage does.",
        options: ["Leave it blocked", "Try once on fable/high"],
      }),
      "usage-acme-demo-111-1": of111({ kind: "confirm", question: "The week is at 85%. Start #111 on opus/medium anyway?", evidence: "resets 2026-11-01 09:00", options: ["Yes", "No"] }),
      // The Plan card of board 5.2 with a reviewer doubt (board 5.9): the parity fixture's, asked about #111.
      "acme-demo-111-plan-1": { ...readFixture("parity").hud.questions["acme-demo-102-plan-1"]!, item: "acme-demo-111", askedAt: "2026-10-30T09:40:00Z" },
    },
  });
  for (const [id, state] of [
    ["ceiling-acme-demo-111-1", "card-ceiling"],
    ["usage-acme-demo-111-1", "card-usage-window"],
    ["acme-demo-111-plan-1", "card-plan-doubt"],
  ] as const) {
    const card = page.getByTestId(`question-${id}`);
    await card.scrollIntoViewIfNeeded();
    await expect(card).toBeVisible();
    await check(state, card);
  }
  // Its fields, the gold doubt and the three answers; Change… opens the field.
  const plan = page.getByTestId("question-acme-demo-111-plan-1");
  await expect(plan.locator("[data-part=strip]")).toContainText("Reviewer doubts");
  await expect(plan.getByRole("button", { name: /^(Approve|Change…|Stop)$/ })).toHaveCount(3);
  await devHook(page, "apply", { questions: { "ceiling-acme-demo-111-1": { __delete__: true }, "usage-acme-demo-111-1": { __delete__: true }, "acme-demo-111-plan-1": { __delete__: true } } });

  // While its planner runs the switch stays; once its own Worker runs it is off-limits.
  await devHook(page, "apply", { items: { "acme-demo-111": { worker: { state: "working", port: null, host: "This machine", role: "plan" } } } });
  await expect(toggle).toBeEnabled();
  await check("item-plan-first-planner", panel);
  await devHook(page, "apply", { items: { "acme-demo-111": { worker: { role: { __delete__: true }, port: 3111 } } } });
  await expect(panel.locator("[data-part=plan-first]")).toHaveText("on · the Item has started");
  await expect(toggle).toBeDisabled();
  await check("item-plan-first-started", panel);
}

test("a start card with its rows: a question first, a followed PR, another batch's row, the chips and the footer", async ({ page }) => {
  await openHud(page, "working");
  const row = (n: number, title: string, extra: Record<string, unknown> = {}) => ({
    item: `acme-demo-${n}`,
    title,
    // Protocol 10's row: its flow's id and the chip's choices (user-flow P4).
    flow: "feature",
    flows: [["feature", "Feature"]],
    tier: "c2/high",
    host: "This machine",
    size: "few",
    risk: "none",
    questionFirst: false,
    inBatch: null,
    follows: null,
    startsNow: false,
    ...extra,
  });
  await devHook(page, "apply", {
    questions: {
      "run-2": {
        kind: "start",
        batch: "run",
        item: null,
        rows: [
          row(102, "Add CSV export", { questionFirst: true }),
          row(104, "Date format in exports", { tier: "c3/high", size: "many", risk: "data" }),
          // A followed PR's row (4a M5): its mark beside its chips.
          row(103, "Fix the date picker", { follows: 42 }),
          row(106, "Bulk delete orders", { inBatch: "epic #40" }),
        ],
        note: "The week is at 72 %. Starts above 80 % ask first.",
        askedAt: "2026-10-28T09:30:00Z",
      },
    },
  });
  const card = page.getByTestId("question-run-2");
  await expect(card).toBeVisible();
  await sweep(page, "card-start", { part: card });
});

test("the Item panel, its history and the message composer, and a request's panel", async ({ page }) => {
  await openHud(page, "working");
  await page.getByTestId("hex-acme-demo-101").click();
  const history = page.locator("[data-action=toggle-history]");
  await expect(history).toHaveAttribute("aria-expanded", "false");
  await history.click();
  await page.locator("[data-action=toggle-message]").click();
  await sweep(page, "item-history-message");
  await page.getByTestId("hex-acme-demo-106").click();
  await sweep(page, "item-review");
  await page.getByTestId("hex-request-1793353680000-request-other").click();
  await sweep(page, "request-panel");
});

// Board 5.1's phone column and 7.6 (user-flow P3 Task 11): the header's actions under the title, Pause in reach; D6's
// paused banner with its Resume; + New batch's dialog; the add dialog from the hive's add tile.
test("the header's actions, the paused banner, New batch and the add dialog", async ({ page }) => {
  await openHud(page, "working");
  await expect(page.getByTestId("pause")).toBeInViewport();
  await sweep(page, "header-actions", { part: page.locator("[data-part=actions]") });
  await page.getByTestId("pause").click();
  await expect(page.getByTestId("paused")).toBeVisible();
  await expect(page.locator("[data-part=state]")).toHaveText("PAUSED");
  await sweep(page, "paused");
  await page.getByTestId("paused").getByRole("button", { name: "Resume" }).click();
  await expect(page.getByTestId("paused")).toHaveCount(0);
  await page.getByTestId("new-batch").click();
  await expect(page.getByRole("dialog")).toBeVisible();
  await sweep(page, "new-batch-dialog", { view: true });
  await page.keyboard.press("Escape");
  await page.getByTestId("hex-add").click();
  const add = page.getByRole("dialog");
  await expect(add).toBeVisible();
  await sweep(page, "add-dialog", { view: true });
  // Board 4.1: the paperclip is Describe's.
  await add.getByRole("tab", { name: "Describe" }).click();
  await sweep(page, "add-dialog-describe", { view: true });
  // A real picture (the card's file above is a PNG's signature alone, which no browser decodes): its chip shows its thumbnail.
  await add.locator("input[type=file]").setInputFiles({ name: "the-export-button-on-a-phone.png", mimeType: "image/png", buffer: await picture(page) });
  await expect(add.locator("[data-action=remove-file]")).toBeVisible();
  await expect(add.getByRole("button", { name: "View the-export-button-on-a-phone.png" }).getByRole("img")).toHaveJSProperty("complete", true);
  await sweep(page, "add-dialog-file", { view: true });
  // The viewer over the add dialog: the image fitted to the screen; Escape closes only the viewer.
  await add.getByRole("button", { name: "View the-export-button-on-a-phone.png" }).click();
  const viewer = page.getByRole("dialog", { name: "the-export-button-on-a-phone.png" });
  await expect(viewer.getByRole("img")).toHaveJSProperty("complete", true);
  await sweep(page, "image-viewer", { view: true });
  await page.keyboard.press("Escape");
  await expect(viewer).toBeHidden();
  await expect(add).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(add).toBeHidden();
});

test("a workspace with no open Question, and the board-error banner", async ({ page }) => {
  await openHud(page, "working");
  const { hud } = readFixture("working");
  await devHook(page, "apply", { questions: Object.fromEntries(Object.keys(hud.questions).map((id) => [id, { __delete__: true }])) });
  await expect(page.locator("[data-testid^='question-']")).toHaveCount(0);
  await sweep(page, "no-question");
  await devHook(page, "apply", { workspace: { batches: { run: { boardError: "GitHub answered 502 Bad Gateway on the project's items; the next poll tries again" } } } });
  await expect(page.getByTestId("board-error")).toBeVisible();
  await sweep(page, "banner-board-error", { view: true });
});

test("the engine banner and the new-Question alert", async ({ page }) => {
  await openHud(page, "working");
  await devHook(page, "emitStatus", { state: "restarting", message: "connection lost", stderrTail: [] });
  await expect(page.getByTestId("engine-status")).toBeVisible();
  await sweep(page, "engine-reconnecting", { view: true });
  await devHook(page, "emitStatus", { state: "out-of-date", message: "this page is older than the engine", stderrTail: [] });
  await sweep(page, "engine-out-of-date", { view: true });
  await devHook(page, "emitStatus", {
    state: "stopped",
    message: "the engine exited with code 4",
    stderrTail: [
      "error: the store at /home/reviewer-a/.local/share/jarvis-app/store.json is unreadable: expected value at line 1 column 1",
      `caused by: ${"a-very-long-unbroken-token-".repeat(5)}end`,
    ],
  });
  await expect(page.getByTestId("engine-stderr")).toBeVisible();
  await sweep(page, "engine-stopped", { view: true });
  await devHook(page, "emitStatus", { state: "ready", message: null, stderrTail: [] });
  await devHook(page, "apply", {
    questions: {
      "acme-demo-104-9": {
        kind: "text",
        item: "acme-demo-104",
        question: "Which branch should the fix land on?",
        recommended: null,
        evidence: "",
        askedAt: "2026-10-28T09:45:00Z",
      },
    },
  });
  await expect(page.getByTestId("question-alert")).toBeVisible();
  await sweep(page, "question-alert", { view: true });
});

test("the pair screen: empty, refused, too many tries, expired, a code on its way, out of date", async ({ page }) => {
  await open(page, "working", "&pair");
  const screen = page.locator("[data-view=pair]");
  await expect(screen).toBeVisible();
  await sweep(page, "pair-empty");
  const code = screen.getByLabel("Pairing code");
  await code.fill("ZZZZ9999");
  await screen.getByRole("button", { name: "Pair" }).click();
  await expect(code).toHaveAttribute("aria-invalid", "true");
  await sweep(page, "pair-refused");
  for (const reason of ["too many tries", "expired"] as const) {
    await devHook(page, "setPairing", { kind: "pairing", sending: false, problem: pairRefusalText(reason) });
    await expect(screen.getByText(pairRefusalText(reason))).toBeVisible();
    await sweep(page, `pair-${reason.replaceAll(" ", "-")}`);
  }
  await devHook(page, "setPairing", { kind: "pairing", sending: true, problem: null });
  await expect(screen.getByRole("button", { name: "Pairing…" })).toBeVisible();
  await sweep(page, "pair-sending");
  await open(page, "working", "&pair=out-of-date");
  await expect(page.locator("[data-view=pair]").getByRole("alert")).toBeVisible();
  await sweep(page, "pair-out-of-date");
});

/*
 * Board 7.6 "Phone: the HUD" (user-flow P6 Task 13): what the board draws and the phone lacked. Its DECIDED line: on a
 * phone the NEEDS YOU list first, then the open card, the hive folded below; then the line on what a phone may do; and
 * when the desktop is not reached, "Jarvis is not reached. Last data 10:00." What today's phone has that the board does
 * not draw (+ New batch, the batch chips, the Batches list, the reactor) comes from other boards and stays.
 */

/** The page's top of `locator`, in CSS px from the page's top. */
const pageTop = (locator: Locator) => locator.evaluate((element) => element.getBoundingClientRect().top + window.scrollY);

/** Opens `working` as a remote tab with its hive folded under its head, as a fresh phone does. */
async function openFolded(page: Page): Promise<void> {
  await openHud(page, "working");
  const toggle = page.locator("[data-action=toggle-hive]");
  await toggle.click();
  await expect(toggle).toHaveAttribute("aria-expanded", "false");
  await page.evaluate(() => window.scrollTo(0, 0));
}

test("on a phone, Needs you comes first, then the open card, then the folded hive", async ({ page }) => {
  await openFolded(page);
  // `working` asks five cards: #105's QA plan, and #101's permission prompt and three Questions.
  const needsYou = page.locator("[data-part=needs-you]");
  await expect(needsYou).toBeVisible();
  await expect(needsYou.getByText("Needs you (5)", { exact: true })).toBeVisible();
  const rows = needsYou.locator("[data-action=open-ask]");
  await expect(rows).toHaveCount(5);
  // One compact row per card: the kind's chip, then the title on one line.
  const qa = rows.and(page.locator("[data-question='acme-demo-105-1']"));
  await expect(qa.locator("[data-part=ask-kind]")).toHaveText("QA");
  await expect(qa.locator("[data-part=ask-title]")).toHaveText("#105 Add keyboard shortcuts to the run list");
  for (const row of await rows.all()) {
    const { height } = (await row.boundingBox())!;
    expect(height, "a row is one line").toBeLessThanOrEqual(48);
  }
  // The board's one list: no second line of Item names above the cards.
  await expect(page.getByText("Open questions on")).toBeHidden();
  // The list, then the open card, then the hive's head.
  const firstCard = page.locator("[data-part=question] > article").first();
  expect(await pageTop(needsYou), "the list before the open card").toBeLessThan(await pageTop(firstCard));
  expect(await pageTop(firstCard), "the open card before the hive").toBeLessThan(await pageTop(page.locator("[data-part=hive-label]")));
  expect(await pageTop(needsYou), "the list on the first screen").toBeLessThan(PHONE.height);
  await sweep(page, "needs-you", { part: needsYou });
  await sweep(page, "phone-hud");
  // A row opens its card: #105's QA plan, another Item's, comes into view.
  await qa.click();
  await expect(page.getByTestId("question-acme-demo-105-1")).toBeInViewport();
});

test("the folded hive's head never runs under its Open ▾, a request's count with it", async ({ page }) => {
  await openFolded(page);
  const head = page.locator("[data-part=hive-label]");
  await expect(head.locator("p")).toHaveText(/^Hive · \d+ items · 1 request · 5h 64% · 7d 38%$/);
  const overlap = await head.evaluate((element) => {
    const toggle = element.querySelector("[data-action=toggle-hive]")!.getBoundingClientRect();
    const range = document.createRange();
    range.selectNodeContents(element.querySelector("p")!);
    return [...range.getClientRects()].some((rect) => rect.width > 0 && rect.right > toggle.left + 0.5 && rect.bottom > toggle.top && rect.top < toggle.bottom);
  });
  expect(overlap, "no word of the head under the toggle").toBe(false);
  await sweep(page, "hive-head-request", { part: head });
});

test("a remote phone says what it may do, under the folded hive", async ({ page }) => {
  await openFolded(page);
  const line = page.getByText("This phone may answer cards, allow or deny, message and pause. Machines, permission lists and model limits stay on the desktop.", { exact: true });
  await expect(line).toBeVisible();
  expect(await pageTop(line), "the line under the hive's head").toBeGreaterThan(await pageTop(page.locator("[data-part=hive-label]")));
  await line.scrollIntoViewIfNeeded();
  await sweep(page, "may-line");
  // The desktop's own window, as narrow, is no phone: no such line.
  await openHud(page, "working", "desktop");
  await expect(page.getByText(/^This phone may/)).toHaveCount(0);
});

test("a remote phone that loses the desktop says Jarvis is not reached, with the time of its last data", async ({ page }) => {
  await openHud(page, "working");
  await devHook(page, "emitStatus", { state: "restarting", message: "connection lost", stderrTail: [] });
  const banner = page.getByTestId("engine-status");
  await expect(banner).toContainText("Jarvis is not reached");
  // The fixture's clock is 10:00 (UTC, the project's time zone): its snapshot is the last data.
  await expect(banner).toContainText("Last data 10:00.");
  await sweep(page, "not-reached", { view: true });
});
