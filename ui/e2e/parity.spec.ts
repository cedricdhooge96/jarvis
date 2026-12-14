import { mkdirSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Locator, Page } from "@playwright/test";
import type { GatewayView } from "../src/protocol/generated/GatewayView";
import type { HostView } from "../src/protocol/generated/HostView";
import type { InboxEntry } from "../src/protocol/generated/InboxEntry";
import type { LaneHold } from "../src/protocol/generated/LaneHold";
import type { ReviewItemView } from "../src/protocol/generated/ReviewItemView";
import type { StepStrip } from "../src/protocol/generated/StepStrip";
import { LOCAL_HOST } from "../src/transport/localHost";
import { REPORTS_SHOWN_KEY } from "../src/model/batchMenu";
import { SEEN_AT_KEY } from "../src/model/nextDay";
import { devHook, expect, openSettings, readFixture, test, VIEWPORTS, type Hud } from "./support";
import { checkAndSave, open, openHud, PAIRED, scrollOn, SERVED, SERVED_ADDRESS, setPairReply } from "./sweep";
import {
  PARITY_COMPARE,
  PARITY_EXPORT,
  PARITY_HISTORY_ONE,
  PARITY_HISTORY_TWO,
  PARITY_IMPORT,
  PARITY_PREVIEW_102,
  PARITY_RESTORE_OLDER,
  PARITY_REVIEW_PROMPT,
  PARITY_SAVED,
} from "../src/components/settings/flow-replies";

/** The engine's prompt files (`engine/prompts/`): a canned `prompt.get` reply's built-in text and frame. */
const promptFile = (name: string) => readFileSync(fileURLToPath(new URL(`../../engine/prompts/${name}`, import.meta.url)), "utf8");

/**
 * The engine's answers to the flow requests, as examples (`src/components/settings/flow-replies.ts`), set on the fake
 * engine, which restates no flow rule (user-flow P6 Task 1, Ruling P5-R43): each full prompt a spec opens (step 9's,
 * set here; step 5's, the built-in text), or the tools row's Preview, Compare, History, Restore, Export, Import and Save.
 */
async function setFlowReplies(page: Page, which: "prompts" | "tools"): Promise<void> {
  if (which === "prompts") {
    await devHook(page, "setReply", { kind: "prompt.get", outcome: { ok: true, result: { editable: PARITY_REVIEW_PROMPT, frame: promptFile("review.frame.md"), source: "setHere" } }, match: { step: "review" } });
    await devHook(page, "setReply", { kind: "prompt.get", outcome: { ok: true, result: { editable: promptFile("plan.md"), frame: promptFile("plan.frame.md"), source: "default" } }, match: { step: "plan" } });
    return;
  }
  await devHook(page, "setReply", { kind: "flow.preview", outcome: { ok: true, result: PARITY_PREVIEW_102 } });
  await devHook(page, "setReply", { kind: "flows.compare", outcome: { ok: true, result: PARITY_COMPARE } });
  await devHook(page, "setReply", { kind: "flows.history", outcome: { ok: true, result: PARITY_HISTORY_ONE } });
  await devHook(page, "setReply", { kind: "flows.restore", outcome: { ok: true, result: PARITY_RESTORE_OLDER } });
  await devHook(page, "setReply", { kind: "flows.export", outcome: { ok: true, result: PARITY_EXPORT } });
  await devHook(page, "setReply", { kind: "flows.import", outcome: { ok: true, result: PARITY_IMPORT } });
  await devHook(page, "setFlowsSave", { ok: true, result: PARITY_SAVED });
}

/*
 * The parity screenshots (user-flow MVP plan, Part 2, Task 13): the `parity` fixture holds one Item per
 * state of board 0.1, with the MERGE? and clean-up cards of boards 6.1 and 6.2. At each viewport the spec
 * saves, under `test-results/parity/<viewport>/` (ignored): `hive.png`, `cell-<item>.png` for each Item,
 * `card-<question id>.png` for each open card, and `panel-<item>.png` for #119 (its PR view) and #98 (its
 * history open). The hive is photographed with a TODO Item selected, and no cell is hovered or focused. Every picture first passes the sweep's checks (`sweep.ts`). Motion is reduced, so the
 * pictures are stable. Each UI task of Part 2 compares them with its board and adds its assertions here.
 */

const FIXTURE = "parity";

/**
 * The sizes: the two of every UI spec, and the built app's window, 1280x800 (`mid`), where the reactor column is 320px
 * wide (parity fix 3: the PR view's lines broke inside words there; Ruling 2-R32 lays it out for that width).
 */
const PARITY_VIEWPORTS = [...VIEWPORTS, { name: "mid", width: 1280, height: 800 }] as const;

/** The panels photographed: an Item in review with its PR view, and a merged one with its history open. */
const PANELS = { "acme-demo-119": "pr", "acme-demo-98": "history" } as const;

/**
 * The Items with a step strip in the parity state (user-flow P2 Task 14, board 5.14): the step the strip is on, its box's
 * words, the mark's state word at that step and the box's edge. #12 is the board's Item (at Implement); #102 waits on its plan
 * card (Plan is yours); #111 is blocked at Checks (failed, Retry first); #116 is at Review; #118's PR is in a review round (Follow).
 */
const STRIPS = {
  "acme-demo-12": { heading: "Step 7 · Implement, tests first", facts: "gh-12 · sonnet · This machine · 14 min on this step", mark: "step 7 Implement, tests first current", edge: "rgb(79, 216, 255)" },
  "acme-demo-102": { heading: "Step 5 · Plan", facts: "9 min on this step", mark: "step 5 Plan needs you", edge: "rgb(242, 184, 75)" },
  "acme-demo-111": { heading: "Step 8 · Checks", facts: "gh-111 · sonnet · This machine · 6 min on this step", mark: "step 8 Checks failed", edge: "rgb(255, 90, 102)" },
  "acme-demo-116": { heading: "Step 9 · Review", facts: "gh-116 · sonnet · This machine · 3 min on this step", mark: "step 9 Review current", edge: "rgb(79, 216, 255)" },
  // Issue #30: #128 is blocked only while its review round waits for a place: its step is current, never failed.
  "acme-demo-128": { heading: "Step 9 · Review", facts: "gh-128 · sonnet · This machine · 4 min on this step", mark: "step 9 Review current", edge: "rgb(79, 216, 255)" },
  "acme-demo-118": { heading: "Step 12 · Follow CI and reviews", facts: "gh-118 · sonnet · This machine · 22 min on this step", mark: "step 12 Follow CI and reviews current", edge: "rgb(79, 216, 255)" },
} as const;

/** #119's four lines as text: the mark's sign and its hidden word, the label, the value. */
const PR_LINES_119 = [
  "✓passesConflictsnone with the default branch",
  "◌runsCheckschecks run",
  "…waitsReviewwaits for a reviewer",
  "–offDesignoff in this flow",
];

/** The hosts: this machine up, and `Build box` down, so #112's Worker is on a machine that is down. */
const HOSTS: HostView[] = [
  // A clone of acme/web too, which is not connected: Settings' "+ Connect a repository" lists it (user-flow P1 Task 14).
  {
    ...LOCAL_HOST,
    clones: [...LOCAL_HOST.clones, { repo: "acme/web", path: "/home/reviewer-a/Repositories/web" }],
    // The probe's `reviewers` (helper 6): the reviewer CLIs found on this machine, which the Review group's "found on" reads.
    probe: { ...LOCAL_HOST.probe!, reviewers: { codex: { path: "/usr/bin/codex", version: "codex-cli 0.170.0" } } },
  } as unknown as HostView,
  {
    ...LOCAL_HOST,
    name: "Build box",
    kind: { type: "ssh", alias: "build-box" },
    // Board 5.16: one agent at once on this machine (P3 Task 17's Limits and usage reads it).
    settings: { ...LOCAL_HOST.settings, cloneRoots: ["/home/dev/code"], agentsAtOnce: 1 },
    state: { type: "unreachable", since: "2026-10-30T09:50:00.000Z", reason: "ssh: connect to host build-box port 22: Connection timed out" },
    probe: null,
    auth: null,
    clones: [],
    cloneRoots: [],
  },
];

const { hud: state } = readFixture(FIXTURE);

/** Quick fix's Plan step as the engine sends it on the card (Task 9): Done when first, about 57 words. */
const QUICK_FIX_PLAN = { fields: ["doneWhen", "changes", "notDoing"], wordLimit: 57 };

/** The parity fixture's `plan` Question `id` with the engine's fields and word limit of another flow on its card. */
function planOn(id: string, plan: { fields: string[]; wordLimit: number }): Record<string, unknown> {
  const question = (state.questions as Record<string, { card: Record<string, unknown> }>)[id]!;
  return { [id]: { ...question, card: { ...question.card, ...plan } } };
}
const ITEMS = Object.keys(state.items);
// A Review card shows only under the Reviews chip and has no cell to select: board R.5's own test photographs it.
const CARDS = Object.entries(state.questions).flatMap(([id, question]) => (question && question.kind !== "review" ? [{ id, item: question.item }] : []));

/** The plain Item the hive is photographed with selected: a TODO cell, so no ask cell wears the selected look. */
const PLAIN_ITEM = "acme-demo-109";

/** No cell hovered or focused: the pointer goes to the window's top-left corner and the focus leaves the page. */
async function calm(page: Page): Promise<void> {
  await page.mouse.move(0, 0);
  await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
}

/** A button's words on one line (parity M3: no board draws a two-line button). */
async function expectOneLine(button: Locator): Promise<void> {
  const lines = await button.evaluate((element) => {
    const range = document.createRange();
    range.selectNodeContents(element);
    return new Set([...range.getClientRects()].filter((rect) => rect.width > 0).map((rect) => Math.round(rect.top))).size;
  });
  expect(lines, `${await button.textContent()} on one line`).toBe(1);
}

/** Opens the parity fixture with its hosts set, and on the narrow viewport both folds open. */
async function openParity(page: Page, hud: Hud, narrow: boolean): Promise<void> {
  // The done list `b3`'s report opened before (P3 Task 16: it opens once): the column shows the cards as drawn.
  await page.addInitScript((key) => window.localStorage.setItem(key, JSON.stringify(["b3"])), REPORTS_SHOWN_KEY);
  await hud.open(FIXTURE);
  await devHook(page, "setHosts", HOSTS);
  if (narrow) {
    for (const fold of ["todo", "merged"]) {
      const toggle = page.getByTestId(`hex-fold-${fold}`);
      await toggle.click();
      await expect(toggle).toHaveAttribute("aria-expanded", "true");
    }
  }
  await calm(page);
}

/** A file name's part for an id: `acme-demo-119` stays as it is. */
const fileId = (id: string) => id.replace(/[^a-z0-9-]/gi, "_");

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  test.describe(`parity at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({
      viewport: { width: viewport.width, height: viewport.height },
      reducedMotion: "reduce",
      ...(narrow && { hasTouch: true, isMobile: true }),
    });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("the hive and each Item's cell", async ({ page, hud }) => {
      // It photographs every cell of the fixture, one by one: 16 to 20 s alone, against Playwright's 30 s, so a full run's
      // load pushed it over the limit (Tasks 6b, 14 and 19b). Slow gives it three times the time, not a skipped cell.
      test.slow();
      await openParity(page, hud, narrow);
      expect(await page.evaluate(() => matchMedia("(prefers-reduced-motion: reduce)").matches), "motion is reduced").toBe(true);
      const hive = page.getByTestId("hive");
      await page.getByTestId(`hex-${PLAIN_ITEM}`).click();
      await expect(page.getByTestId(`hex-${PLAIN_ITEM}`)).toHaveAttribute("aria-pressed", "true");
      await calm(page);
      for (const id of ITEMS) {
        await expect(page.getByTestId(`hex-${id}`), `the cell of ${id}`).toHaveCount(1);
      }
      // The wide hive scrolls inside its column: the window grows by what lies below, so the picture holds every
      // cell (the hive's geometry reads its width, never its height), then goes back to the viewport's size.
      const below = await hive.evaluate((element) => element.scrollHeight - element.clientHeight);
      if (below > 0) {
        await page.setViewportSize({ width: viewport.width, height: viewport.height + below });
      }
      await checkAndSave(page, "hive", `${shots}hive.png`, { part: hive });
      await page.setViewportSize({ width: viewport.width, height: viewport.height });
      for (const [index, id] of ITEMS.entries()) {
        const hex = page.getByTestId(`hex-${id}`);
        // A cell is photographed unselected: the selection moves to the next Item.
        if ((await hex.getAttribute("aria-pressed")) === "true") {
          await page.getByTestId(`hex-${ITEMS[(index + 1) % ITEMS.length]}`).click();
          await expect(hex).toHaveAttribute("aria-pressed", "false");
        }
        await calm(page);
        const cell = page.locator(".cell", { has: hex });
        await cell.scrollIntoViewIfNeeded();
        await expect(cell, `the cell of ${id}`).toBeVisible();
        await checkAndSave(page, `cell ${id}`, `${shots}cell-${fileId(id)}.png`, { part: cell });
      }
    });

    // Board 5.1 (user-flow P3 Task 11): JARVIS, the state word, the line of connected repositories (each Setup not
    // confirmed in the tone of who acts: acme/api's proposal waits on the user, gold with its SETUP? chip, D4; acme/demo's
    // setup Jarvis reads, cyan), + Add work, + New batch and Pause, then sound, the bell and Settings, on one row; on a
    // phone the actions are the row under the title, Pause in reach (board 7.6), and the line is hidden.
    test("the header: the workspace line and its actions", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      const line = page.locator("[data-part=repos]");
      const header = page.locator("header", { has: line });
      const actions = page.locator("[data-part=actions]");
      await expect(page.locator("[data-part=state]")).toHaveText("WAITING");
      await expect(actions.getByRole("button")).toHaveText(["+ Add work", "+ New batch", "Pause"]);
      await expect(page.getByTestId("pause")).toHaveCSS("color", MUTED);
      for (const gone of ["report", "stop", "new-run"]) {
        await expect(page.getByTestId(gone), gone).toHaveCount(0);
      }
      if (narrow) {
        await expect(line).toBeHidden();
        // The page as it opens: at its top (the folds' clicks scrolled it).
        await page.evaluate(() => window.scrollTo(0, 0));
        const [head, row] = await Promise.all([header.boundingBox(), actions.boundingBox()]);
        expect(row!.y, "the actions sit under the title").toBeGreaterThanOrEqual(head!.y + head!.height);
        await expect(page.getByTestId("pause")).toBeInViewport();
        await checkAndSave(page, "header", `${shots}main.png`);
        await page.evaluate(() => window.scrollTo(0, 0));
        await page.screenshot({ path: `${shots}header.png`, clip: { x: 0, y: 0, width: viewport.width, height: row!.y + row!.height + 16 } });
      } else {
        // In the order they were connected: acme/site first, then acme/api and acme/demo at the same time, by name.
        await expect(line).toHaveText("acme/site · acme/api SETUP? · acme/demo");
        const colour = (word: string) => line.getByText(word, { exact: true }).evaluate((element) => getComputedStyle(element).color);
        expect([await colour("acme/api"), await colour("acme/demo")]).toEqual(["rgb(242, 184, 75)", "rgb(79, 216, 255)"]);
        const chip = line.locator("[data-part=waits]");
        await expect(chip).toHaveCount(1);
        await expect(chip).toHaveText("SETUP?");
        await expect(chip).toHaveCSS("color", "rgb(242, 184, 75)");
        await expect(chip).toHaveCSS("border-top-color", "rgb(242, 184, 75)");
        // One row: the head, the actions and Settings' row share a line, and the line is one line of text.
        const lines = await line.evaluate((element) => Math.round(element.getBoundingClientRect().height / Number.parseFloat(getComputedStyle(element).lineHeight)));
        expect(lines, "the workspace line on one line").toBe(1);
        const [head, row, gear] = await Promise.all([header.boundingBox(), actions.boundingBox(), page.getByTestId("settings").boundingBox()]);
        expect(Math.abs(row!.y + row!.height / 2 - (head!.y + head!.height / 2))).toBeLessThanOrEqual(1);
        expect(gear!.x).toBeGreaterThanOrEqual(row!.x + row!.width);
        expect(head!.height).toBeLessThanOrEqual(44);
        await checkAndSave(page, "header", `${shots}main.png`);
        await page.screenshot({ path: `${shots}header.png`, clip: { x: 0, y: 0, width: viewport.width, height: head!.y + head!.height + 16 } });
      }
    });

    // Board 5.1's header as drawn (`.st.cy`): agents at work and no card open, so the state word is WORKING in cyan.
    test("the header while Jarvis works: WORKING in cyan", async ({ page, hud }) => {
      await hud.open("working-quiet");
      await calm(page);
      const word = page.locator("[data-part=state]");
      await expect(word).toHaveText("WORKING");
      await expect(word).toHaveCSS("color", CYAN);
      await page.evaluate(() => window.scrollTo(0, 0));
      const below = await (narrow ? page.locator("[data-part=actions]") : page.locator("header")).boundingBox();
      await checkAndSave(page, "header working", `${shots}main-working.png`);
      await page.evaluate(() => window.scrollTo(0, 0));
      await page.screenshot({ path: `${shots}header-working.png`, clip: { x: 0, y: 0, width: viewport.width, height: below!.y + below!.height + 16 } });
    });

    // D6 (P3-C C, board 6.6): Pause turns the state word PAUSED (slate's family), the header's button into a gold
    // Resume, and the slim banner says "Paused · No new starts. <n> agents finish their step." with its own Resume.
    test("paused: the word, the header's Resume and the banner", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await page.getByTestId("pause").click();
      const banner = page.getByTestId("paused");
      await expect(banner).toBeVisible();
      await expect(page.locator("[data-part=state]")).toHaveText("PAUSED");
      await expect(page.locator("[data-part=state]")).toHaveCSS("color", MUTED);
      await expect(page.locator("[data-hud]")).toHaveAttribute("data-state", "paused");
      const resume = page.getByTestId("pause");
      await expect(resume).toHaveText("Resume");
      await expect(resume).toHaveCSS("color", GOLD);
      await expect(resume).toHaveCSS("border-top-color", GOLD);
      const { hud: state } = readFixture(FIXTURE);
      const atWork = Object.values(state.items).filter((item) => item?.worker?.state === "working").length;
      await expect(banner).toHaveText(`PausedNo new starts. ${atWork} agents finish their step.Resume`);
      await expect(banner).toHaveCSS("border-top-color", SLATE);
      await expect(banner.getByRole("button", { name: "Resume" })).toHaveCSS("color", CYAN);
      await calm(page);
      await checkAndSave(page, "banner paused", `${shots}banner-paused.png`, { part: banner });
      // The title, the actions and the banner, from the page's top.
      await page.evaluate(() => window.scrollTo(0, 0));
      const banners = await banner.boundingBox();
      await page.screenshot({ path: `${shots}header-paused.png`, clip: { x: 0, y: 0, width: viewport.width, height: banners!.y + banners!.height + 16 } });
      await banner.getByRole("button", { name: "Resume" }).click();
      await expect(banner).toHaveCount(0);
      await expect(page.getByTestId("pause")).toHaveText("Pause");
    });

    // User-flow P2 Task 14 (board 5.14, D7): the strip under the Item's chips: sixteen marks in one row on every size (no
    // sideways scroll, no mark cut), the legend, the box of the step; the Item's commands under the history.
    for (const [id, strip] of Object.entries(STRIPS)) {
      test(`the step strip of ${id}`, async ({ page, hud }) => {
        await openParity(page, hud, narrow);
        await page.getByTestId(`hex-${id}`).click();
        const panel = page.locator("[data-part=tldr]");
        const group = panel.getByRole("group", { name: "Step strip" });
        await expect(group).toBeVisible();
        const marks = group.getByRole("button");
        await expect(marks).toHaveCount(16);
        await expect(marks.nth(4)).toHaveAttribute("aria-label", "step 4b Design proposals skipped");
        await expect(group.getByRole("button", { name: strip.mark })).toHaveCount(1);
        const box = group.locator("[data-part=step-box]");
        await expect(box.locator("> span")).toHaveText([strip.heading, strip.facts]);
        expect(await box.evaluate((element) => getComputedStyle(element).borderTopColor), "the box's edge").toBe(strip.edge);
        // Every mark in the panel's width, none under 16px.
        const boxes = await marks.evaluateAll((all) => all.map((mark) => mark.getBoundingClientRect()));
        const panelBox = (await panel.boundingBox())!;
        const rows = [...new Set(boxes.map((mark) => Math.round(mark.top)))];
        // A phone: two rows of eight, each mark a 44 by 44 touch target (the sweep counts them: they are buttons); wide: one row (board 5.14).
        expect(rows.length, narrow ? "two rows of eight on a phone" : "one row of sixteen").toBe(narrow ? 2 : 1);
        if (narrow) {
          expect(boxes.filter((mark) => Math.round(mark.top) === rows[0])).toHaveLength(8);
          expect(boxes.every((mark) => mark.width >= 44 && mark.height >= 44), "touch targets of 44 by 44").toBe(true);
        }
        expect(boxes.every((mark) => mark.left >= panelBox.x && mark.right <= panelBox.x + panelBox.width && mark.width >= 16), "marks inside the panel, 16px wide at least").toBe(true);
        if (id === "acme-demo-102") {
          // Its plan card waits on you, so the line under the chip says that, not that it waits for a worker (parity judge M2).
          await expect(panel.getByText("waits for your answer on the plan")).toBeVisible();
          await expect(panel.getByText("waits for a free worker")).toHaveCount(0);
        }
        if (id === "acme-demo-111") {
          const commands = panel.locator("[data-action=command]");
          await expect(commands).toHaveText(["Retry", "Skip"]);
        }
        await calm(page);
        await checkAndSave(page, `step strip ${id}`, `${shots}strip-${fileId(id)}.png`, { part: panel });
        // A tap (a click on a desktop) on a mark pins its number, name and state under the marks (option P2-C A); a press elsewhere takes it away.
        const pressed = marks.nth(2);
        await (narrow ? pressed.tap() : pressed.click());
        await expect(group.getByRole("status")).toHaveText(/^3 · Start · (done|next)$/);
        await page.mouse.click(2, 2);
        await expect(group.getByRole("status")).toHaveCount(0);
      });
    }

    test("each open card", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await eachCard(page, (id) => checkAndSave(page, `card ${id}`, `${shots}card-${fileId(id)}.png`, { part: page.getByTestId(`question-${id}`) }));
    });

    for (const [id, view] of Object.entries(PANELS)) {
      test(`the panel of ${id}, its ${view}`, async ({ page, hud }) => {
        await openParity(page, hud, narrow);
        await page.getByTestId(`hex-${id}`).click();
        const panel = page.locator("[data-part=tldr]");
        await expect(panel).toContainText(`#${state.items[id as keyof typeof state.items]?.n ?? ""}`);
        if (view === "history") {
          const toggle = panel.locator("[data-action=toggle-history]");
          await toggle.click();
          await expect(toggle).toHaveAttribute("aria-expanded", "true");
        }
        if (view === "pr") {
          // Board 6.4 (Task 19): the four lines under the ring, in today's gate words (R19: no check count); the
          // fixture's wait names no reviewer, so the Review line waits for "a reviewer".
          const lines = page.getByTestId(`gates-${id}`).locator("ul li");
          await expect(lines).toHaveText(PR_LINES_119);
          // The box, its owner chip and the sentence on a phone too (parity fix 7).
          await expect(page.getByTestId(`gates-${id}`).locator("[data-part=next-move]")).toHaveText("Next moveCIChecks are running");
          // No word of a line's value is cut across two lines (parity fix 3): each word's range is one box.
          const cut = await lines.locator("span:last-child").evaluateAll((values) =>
            values.flatMap((value) =>
              [...(value.textContent ?? "").matchAll(/\S+/g)].flatMap((match) => {
                const range = document.createRange();
                range.setStart(value.firstChild!, match.index);
                range.setEnd(value.firstChild!, match.index + match[0].length);
                return range.getClientRects().length > 1 ? [match[0]] : [];
              }),
            ),
          );
          expect(cut, "words cut across lines").toEqual([]);
          const gates = page.getByTestId(`gates-${id}`);
          const box = gates.locator("[data-part=next-move]");
          if (viewport.name === "mid") {
            // Ruling 2-R32 (proposal A, board pr1280-a): in the 320px reactor column of the built app's window the PR view
            // keeps a 72px ring beside the four lines, each label above its value, the next move under them: all of
            // it in view, nothing scrolled.
            const view = await gates.evaluate((element: HTMLElement) => {
              const rect = (part: Element) => part.getBoundingClientRect();
              const ring = element.querySelector("svg[data-ring=small]")!;
              const lines = element.querySelector("ul")!;
              const move = element.querySelector("[data-part=next-move]")!;
              const scrolled: string[] = [];
              for (let up: HTMLElement | null = element; up; up = up.parentElement) {
                if (["auto", "scroll"].includes(getComputedStyle(up).overflowY) && up.scrollHeight > up.clientHeight) {
                  scrolled.push(up.dataset["part"] ?? up.tagName);
                }
              }
              return {
                column: Math.round(rect(element.parentElement!).width),
                ring: [rect(ring).width, rect(ring).height],
                beside: rect(lines).left >= rect(ring).right,
                labelsAbove: [...lines.querySelectorAll("li")].every((line) => rect(line.children[2]!).top >= rect(line.children[1]!).bottom),
                rows: [...lines.querySelectorAll("li")].map((line) => rect(line).height),
                moveUnder: rect(move).top >= rect(lines).bottom,
                scrolled,
              };
            });
            expect(view).toEqual({ column: 320, ring: [72, 72], beside: true, labelsAbove: true, rows: [34, 34, 34, 34], moveUnder: true, scrolled: [] });
            await expect(gates.locator("svg[data-ring=big]")).toBeHidden();
          } else if (!narrow) {
            // At 1440x900 the PR view is as before: the 132px ring beside one-line rows.
            await expect(gates.locator("svg[data-ring=big]")).toBeVisible();
            await expect(gates.locator("svg[data-ring=small]")).toBeHidden();
          }
          if (!narrow) {
            await expect(box, "the next move in view, unscrolled").toBeInViewport({ ratio: 1 });
          }
        }
        await calm(page);
        await checkAndSave(page, `panel ${id}`, `${shots}panel-${fileId(id)}.png`);
      });
    }
  });
}

/*
 * Task 15: the state system of board 0.1 in the hive, at the wide viewport. With motion on, each state's frame part
 * runs the table's keyframe for the table's time, and its ring and word wear the table's colours; with reduced
 * motion nothing under the hive runs, and the colours stay (Review Focus 2). The first snapshot is quiet, so no cell
 * arrives here: BLOCKED's flash and MERGED's sweep are pinned in `HexCell.test.tsx`.
 */

const GOLD = "rgb(242, 184, 75)";
const CYAN = "rgb(79, 216, 255)";
const CYAN_DIM = "rgb(42, 143, 176)";
const MUTED = "rgb(143, 166, 186)";
const SLATE = "rgb(58, 82, 102)";
const RED = "rgb(255, 90, 102)";

/**
 * One row of board 0.1: the frame part that moves (null: none moves), its keyframe and time, the glow's keyframe and
 * time (the six asks; null: no glow), the ring's stroke and the word's colour.
 */
type StateRow = { part: string | null; name: string; duration: string; glow: string | null; ring: string | null; ink: string };

const STATE_ROWS: Record<string, StateRow> = {
  "START?": { part: ".cell-ring", name: "state-ring", duration: "2.4s", glow: "state-glow 2.4s", ring: GOLD, ink: GOLD },
  QUESTION: { part: ".cell-ring", name: "state-ring", duration: "2.4s", glow: "state-glow 2.4s", ring: GOLD, ink: GOLD },
  PERMISSION: { part: ".cell-ring", name: "state-ring", duration: "1.2s", glow: "state-glow 1.2s", ring: GOLD, ink: GOLD },
  PLAN: { part: ".cell-ring", name: "state-ring", duration: "2.4s", glow: "state-glow 2.4s", ring: "rgb(195, 155, 255)", ink: "rgb(195, 155, 255)" },
  QA: { part: ".cell-ring", name: "state-ring", duration: "2.4s", glow: "state-glow 2.4s", ring: "rgb(255, 140, 66)", ink: "rgb(255, 140, 66)" },
  "MERGE?": { part: ".cell-ring", name: "state-ring", duration: "2.4s", glow: "state-glow 2.4s", ring: "rgb(91, 227, 154)", ink: "rgb(91, 227, 154)" },
  WORKING: { part: ".cell-orbit", name: "state-orbit", duration: "6s", glow: null, ring: CYAN, ink: CYAN },
  // User-flow P1 Task 13 (board 0.1's sub-words): Jarvis runs the checks, and a Worker's fix round, in WORKING's look.
  "WORKING · CHECKS": { part: ".cell-orbit", name: "state-orbit", duration: "6s", glow: null, ring: CYAN, ink: CYAN },
  "WORKING · FIXING": { part: ".cell-orbit", name: "state-orbit", duration: "6s", glow: null, ring: CYAN, ink: CYAN },
  // User-flow P2 Task 15 (board 0.1): the Review step runs, in WORKING's look too.
  "WORKING · REVIEW": { part: ".cell-orbit", name: "state-orbit", duration: "6s", glow: null, ring: CYAN, ink: CYAN },
  STARTING: { part: ".cell-ring", name: "state-fade", duration: "3s", glow: null, ring: CYAN_DIM, ink: CYAN },
  "PR · CI": { part: ".gate-arc.is-run", name: "state-crawl", duration: "1.5s", glow: null, ring: null, ink: CYAN },
  "ON OTHERS": { part: null, name: "none", duration: "0s", glow: null, ring: CYAN_DIM, ink: CYAN },
  HELD: { part: null, name: "none", duration: "0s", glow: null, ring: "rgb(58, 82, 102)", ink: MUTED },
  // User-flow P1 Task 12 (board P1-A): an Item whose repository's Setup waits is HELD with SETUP, slate and still.
  "HELD · SETUP": { part: null, name: "none", duration: "0s", glow: null, ring: "rgb(58, 82, 102)", ink: MUTED },
  TODO: { part: null, name: "none", duration: "0s", glow: null, ring: null, ink: MUTED },
  "MACHINE DOWN": { part: null, name: "none", duration: "0s", glow: null, ring: "rgb(184, 67, 77)", ink: RED },
  // D7 (P3-D A): a start sent to a machine that went down before its agent's row showed: MACHINE DOWN's look.
  "MACHINE DOWN · STARTING": { part: null, name: "none", duration: "0s", glow: null, ring: "rgb(184, 67, 77)", ink: RED },
  BLOCKED: { part: null, name: "none", duration: "0s", glow: null, ring: RED, ink: RED },
  MERGED: { part: null, name: "none", duration: "0s", glow: null, ring: "color(srgb 0.356863 0.890196 0.603922 / 0.55)", ink: "rgb(127, 211, 165)" },
  SKIPPED: { part: null, name: "none", duration: "0s", glow: null, ring: null, ink: MUTED },
};

/**
 * What a cell of each word shows: the moving part's animation, every frame part's animations, the ring's stroke, the
 * word's colour. A row is a cell's word, or its word and second word ("HELD · SETUP"); a word alone takes its first cell.
 */
async function statesOf(page: Page, movingPart: (word: string) => string | null) {
  const words = Object.keys(STATE_ROWS);
  const parts = Object.fromEntries(words.map((word) => [word, movingPart(word)]));
  return page.evaluate(
    ({ words, parts }) =>
      Object.fromEntries(
        words.flatMap((word) => {
          const cell = [...document.querySelectorAll<HTMLElement>(".hive-field .cell[data-word]")].find(
            (each) => (each.dataset["word"] === word || `${each.dataset["word"]} · ${each.dataset["sub"]}` === word) && each.checkVisibility(),
          );
          if (!cell) {
            return [];
          }
          const part = parts[word] ? cell.querySelector(parts[word]) : null;
          const ring = cell.querySelector(".cell-ring");
          const glow = cell.querySelector(".cell-glow");
          const still = [...cell.querySelectorAll(".cell-frame *, .gate-arc, .cell-check path")]
            .filter((element) => element !== part && element !== glow)
            .map((element) => getComputedStyle(element).animationName);
          return [
            [
              word,
              {
                id: cell.querySelector<HTMLElement>("[data-testid^=hex-]")?.dataset["testid"] ?? "",
                name: part ? getComputedStyle(part).animationName : "none",
                duration: part ? getComputedStyle(part).animationDuration : "0s",
                glow: glow ? `${getComputedStyle(glow).animationName} ${getComputedStyle(glow).animationDuration}` : null,
                others: [...new Set(still)],
                ring: ring ? getComputedStyle(ring).stroke : null,
                ink: getComputedStyle(cell.querySelector(".word")!).color,
              },
            ],
          ];
        }),
      ),
    { words, parts },
  );
}

test.describe("the state system of board 0.1 at wide (1440x900)", () => {
  test.use({ viewport: { width: 1440, height: 900 } });

  test.describe("with motion on", () => {
    test.use({ reducedMotion: "no-preference" });

    test("each state runs its motion and wears its colours", async ({ page, hud }) => {
      await openParity(page, hud, false);
      expect(await page.evaluate(() => matchMedia("(prefers-reduced-motion: reduce)").matches), "motion is on").toBe(false);
      // A TODO cell selected, so every other cell shows its third line (PR · CI its mini ring).
      await page.getByTestId(`hex-${PLAIN_ITEM}`).click();
      await calm(page);
      const states = await statesOf(page, (word) => STATE_ROWS[word]?.part ?? null);
      expect(Object.keys(states).toSorted(), "every state of board 0.1 is in the parity hive").toEqual(Object.keys(STATE_ROWS).toSorted());
      for (const [word, row] of Object.entries(STATE_ROWS)) {
        const shown = states[word];
        expect({ name: shown?.name, duration: shown?.duration, glow: shown?.glow, ring: shown?.ring, ink: shown?.ink }, `${word} (${shown?.id})`).toEqual({
          name: row.name,
          duration: row.duration,
          glow: row.glow,
          ring: row.ring,
          ink: row.ink,
        });
      }
      // ON OTHERS, HELD, TODO, MACHINE DOWN, SKIPPED, BLOCKED and MERGED stand still: none of their parts runs.
      for (const word of ["ON OTHERS", "HELD", "HELD · SETUP", "TODO", "MACHINE DOWN", "MACHINE DOWN · STARTING", "SKIPPED", "BLOCKED", "MERGED"]) {
        expect(states[word]?.others.filter((name) => name !== "none"), word).toEqual([]);
      }
      // The pictures with motion on, for the reviewer: the loops are caught mid-way.
      const shots = fileURLToPath(new URL("../test-results/parity/wide-motion/", import.meta.url));
      mkdirSync(shots, { recursive: true });
      const hive = page.getByTestId("hive");
      const below = await hive.evaluate((element) => element.scrollHeight - element.clientHeight);
      if (below > 0) {
        await page.setViewportSize({ width: 1440, height: 900 + below });
      }
      await checkAndSave(page, "hive with motion", `${shots}hive.png`, { part: hive });
      await page.setViewportSize({ width: 1440, height: 900 });
      for (const { id } of Object.values(states)) {
        const cell = page.locator(".cell", { has: page.getByTestId(id) });
        await cell.scrollIntoViewIfNeeded();
        await checkAndSave(page, `cell ${id} with motion`, `${shots}cell-${fileId(id.replace(/^hex-/, ""))}.png`, { part: cell });
      }
    });
  });

  test.describe("with reduced motion", () => {
    test.use({ reducedMotion: "reduce" });

    test("nothing under the hive runs, and each word and ring keeps its colour", async ({ page, hud }) => {
      await openParity(page, hud, false);
      await page.getByTestId(`hex-${PLAIN_ITEM}`).click();
      await calm(page);
      const running = await page.evaluate(() =>
        document
          .querySelector(".hive-field")!
          .getAnimations({ subtree: true })
          .filter((animation) => animation.playState === "running")
          .map((animation) => (animation as CSSAnimation).animationName ?? "?"),
      );
      expect(running).toEqual([]);
      const states = await statesOf(page, () => null);
      for (const [word, row] of Object.entries(STATE_ROWS)) {
        expect({ ring: states[word]?.ring, ink: states[word]?.ink, others: states[word]?.others, glow: states[word]?.glow }, word).toEqual({
          ring: row.ring,
          ink: row.ink,
          others: ["none"],
          glow: row.glow === null ? null : "none 0s",
        });
      }
    });
  });
});

/*
 * Task 16: each card wears its kind's colour (board 0.2 c, `flow.css` `.card.k-*` and `.st-cb`). Each open card's
 * frame and ground are the board's; with motion on, a card that takes an answer glows in its colour, 2.4 s (a
 * permission 1.2 s); with reduced motion no card animates and the frame stays (Review Focus 2).
 */

const VIOLET = "rgb(195, 155, 255)";
const ORANGE = "rgb(255, 140, 66)";
const GREEN = "rgb(91, 227, 154)";
const GOLD_TINT = "rgb(23, 19, 10)";

/** One kind's card on the board: its border's colour and style, its ground, its glow's time. */
type CardRow = { border: string; style: "solid" | "dashed"; ground: string; glow: string };

const CARD_KINDS = {
  start: { border: GOLD, style: "solid", ground: GOLD_TINT, glow: "2.4s" },
  question: { border: GOLD, style: "solid", ground: GOLD_TINT, glow: "2.4s" },
  permission: { border: GOLD, style: "dashed", ground: GOLD_TINT, glow: "1.2s" },
  plan: { border: VIOLET, style: "solid", ground: "rgb(26, 19, 48)", glow: "2.4s" },
  qa: { border: ORANGE, style: "solid", ground: "rgb(31, 16, 8)", glow: "2.4s" },
  merge: { border: GREEN, style: "solid", ground: "rgb(12, 31, 22)", glow: "2.4s" },
  setup: { border: GOLD, style: "solid", ground: GOLD_TINT, glow: "2.4s" },
} satisfies Record<string, CardRow>;

/** The kind each open card of the parity fixture wears: the clean-up card is a gold question (Task 18 gives it its body). */
const CARD_KIND_OF: Record<string, keyof typeof CARD_KINDS> = {
  "run-1": "start",
  "acme-demo-104-1": "question",
  "acme-demo-15-1": "permission",
  "acme-demo-16-1": "permission",
  "acme-demo-17-1": "permission",
  "acme-demo-18-1": "permission",
  "acme-demo-102-plan-1": "plan",
  "acme-demo-122-plan-1": "plan",
  "acme-demo-105-1": "qa",
  "merge-acme-demo-206-a1b2c3d4e5f6": "merge",
  "merge-acme-api-31-b2c3d4e5f6a1": "merge",
  "merge-acme-api-32-c3d4e5f6a1b2": "merge",
  "merge-acme-demo-207-d4e5f6a1b2c3": "merge",
  "merge-acme-demo-208-e5f6a1b2c3d4": "merge",
  "clean-up-acme-demo-108": "question",
  "setup-acme--api": "setup",
  // P2 Task 15 (board 5.13): the ceiling and window cards are gold questions.
  "ceiling-acme-demo-37-1": "question",
  "usage-acme-demo-38-1": "question",
};

/** What a card shows: its frame, its ground, its animation, and the colour its glow is drawn in. */
async function cardLook(page: Page, id: string) {
  return page.getByTestId(`question-${id}`).evaluate((card) => {
    const look = getComputedStyle(card);
    const probe = document.createElement("span");
    probe.style.color = look.getPropertyValue("--card-glow").trim();
    document.body.append(probe);
    const glowColour = probe.style.color === "" ? null : getComputedStyle(probe).color;
    probe.remove();
    return {
      border: look.borderTopColor,
      style: look.borderTopStyle,
      left: `${look.borderLeftWidth} ${look.borderLeftStyle}`,
      ground: look.backgroundColor,
      animation: `${look.animationName} ${look.animationDuration}`,
      glowColour,
    };
  });
}

/**
 * Brings one card whole into view. On the phone the page scrolls. At wide the Questions column scrolls under the
 * Item panel: its top goes to the scroller's top, clear of the panel, its glow's room above it kept, and a card
 * taller than the column grows the window by what is missing (the column's geometry reads no height). Returns how
 * many px the window grew, for the caller to give back.
 */
async function showCard(page: Page, id: string): Promise<number> {
  const card = page.getByTestId(`question-${id}`);
  await card.scrollIntoViewIfNeeded();
  await expect(card, `the card of ${id}`).toBeVisible();
  const toTop = () =>
    card.evaluate((element) => {
      const scroller = element.closest<HTMLElement>("[data-part=right-column]");
      if (!scroller || getComputedStyle(scroller).overflowY !== "auto") {
        return 0;
      }
      const style = getComputedStyle(scroller);
      const [top, bottom] = [parseFloat(style.paddingTop), parseFloat(style.paddingBottom)];
      scroller.scrollTop += element.getBoundingClientRect().top - scroller.getBoundingClientRect().top - top;
      return Math.max(0, Math.ceil(element.getBoundingClientRect().height - (scroller.clientHeight - top - bottom)));
    });
  const missing = await toTop();
  if (missing > 0) {
    const size = page.viewportSize()!;
    await page.setViewportSize({ width: size.width, height: size.height + missing });
    await toTop();
  }
  await calm(page);
  return missing;
}

/** Brings each open card whole into view, its Item selected, hands it on, then gives the window its size back. */
async function eachCard(page: Page, visit: (id: string) => Promise<void>): Promise<void> {
  for (const { id, item } of CARDS) {
    if (item) {
      await page.getByTestId(`hex-${item}`).click();
    }
    const grew = await showCard(page, id);
    await visit(id);
    if (grew > 0) {
      const size = page.viewportSize()!;
      await page.setViewportSize({ width: size.width, height: size.height - grew });
    }
  }
}

/** Holds every card's glow at its peak (half its loop), so a picture shows it whole and the same each run. */
async function glowAtPeak(page: Page): Promise<void> {
  await page.evaluate(() => {
    for (const animation of document.getAnimations()) {
      if ((animation as CSSAnimation).animationName === "card-glow") {
        const duration = Number(animation.effect?.getTiming().duration ?? 0);
        animation.pause();
        animation.currentTime = duration / 2;
      }
    }
  });
}

test.describe("the cards of board 0.2 (c) at wide (1440x900)", () => {
  test.use({ viewport: { width: 1440, height: 900 } });

  test("every open card of the fixture has its kind", () => {
    expect(CARDS.map(({ id }) => id).toSorted()).toEqual(Object.keys(CARD_KIND_OF).toSorted());
  });

  test.describe("with motion on", () => {
    test.use({ reducedMotion: "no-preference" });

    test("each card wears its kind's frame and ground, and glows in its colour", async ({ page, hud }) => {
      // One look, one glow at its peak and one screenshot per card of the fixture: its time grows with the cards.
      // It took 24 s of the 30 s on GitHub's runner with 4 workers, and 34.5 s once (public run 46283541002).
      test.slow();
      await openParity(page, hud, false);
      const shots = fileURLToPath(new URL("../test-results/parity/wide-motion/", import.meta.url));
      mkdirSync(shots, { recursive: true });
      await eachCard(page, async (id) => {
        const row = CARD_KINDS[CARD_KIND_OF[id]!];
        expect(await cardLook(page, id), id).toEqual({
          border: row.border,
          style: row.style,
          left: `1px ${row.style}`,
          ground: row.ground,
          animation: `card-glow ${row.glow}`,
          glowColour: row.border,
        });
        // The glow's room: the card sits where the Item panel above it sits, edge to edge (no layout shift).
        const [panel, card] = await Promise.all([page.locator("[data-part=tldr]").boundingBox(), page.getByTestId(`question-${id}`).boundingBox()]);
        expect([card?.x, card ? card.x + card.width : null], `${id} lines up with the Item panel`).toEqual([panel?.x, panel ? panel.x + panel.width : null]);
        await glowAtPeak(page);
        await checkAndSave(page, `card ${id} with motion`, `${shots}card-${fileId(id)}.png`, { part: page.getByTestId(`question-${id}`) });
      });
    });

    test("the whole right column while its first card glows: the glow is cut on no edge", async ({ page, hud }) => {
      await openParity(page, hud, false);
      const scroller = page.locator("[data-part=right-column]");
      // The scroller's frame: the column with the glow's room around it, to the window's right and bottom edges.
      const column = scroller.locator("xpath=..");
      await scroller.evaluate((element) => element.scrollTo({ top: 0 }));
      await calm(page);
      await glowAtPeak(page);
      // The first card's glow, 12 px, fits inside the scroller's padding box on the left and the top.
      const room = await scroller.evaluate((element) => {
        const first = element.querySelector<HTMLElement>("[data-testid^=question-]")!;
        const [box, card] = [element.getBoundingClientRect(), first.getBoundingClientRect()];
        return { left: card.left - box.left, top: card.top - box.top, shadow: getComputedStyle(first).boxShadow };
      });
      expect(room.shadow, "the glow is held at its peak").toMatch(/12px/);
      expect(room.left, "room on the left").toBeGreaterThanOrEqual(12);
      expect(room.top, "room on the top").toBeGreaterThanOrEqual(12);
      const shots = fileURLToPath(new URL("../test-results/parity/wide-motion/", import.meta.url));
      mkdirSync(shots, { recursive: true });
      await checkAndSave(page, "the Questions column with motion", `${shots}questions.png`, { part: column });
    });
  });

  test.describe("with reduced motion", () => {
    test.use({ reducedMotion: "reduce" });

    test("no card animates, and each keeps its frame and ground", async ({ page, hud }) => {
      await openParity(page, hud, false);
      await eachCard(page, async (id) => {
        const row = CARD_KINDS[CARD_KIND_OF[id]!];
        const look = await cardLook(page, id);
        expect({ border: look.border, style: look.style, ground: look.ground, animation: look.animation }, id).toEqual({
          border: row.border,
          style: row.style,
          ground: row.ground,
          animation: "none 0s",
        });
        const running = await page.getByTestId(`question-${id}`).evaluate((card) =>
          card.getAnimations({ subtree: true }).filter((animation) => animation.playState === "running").length,
        );
        expect(running, `${id}: nothing runs`).toBe(0);
      });
    });
  });
});

/*
 * Task 17: the MERGE? card of board 6.1. Each of the fixture's five MERGE? cards shows its rows' words (#206 and #31
 * are the board's two cards; #32 has no checks and no QA plan; #207 and #208 a QA plan open and failed, Ruling 2-R22).
 * On the phone Merge and Wait share one row, each a 44 px touch target at least.
 */

const MERGE_ROWS: Record<string, string[]> = {
  "merge-acme-demo-206-a1b2c3d4e5f6": ["Conflicts none", "Checks 12 green", "Review approved by reviewer-a", "Manual QA passed in round 2"],
  "merge-acme-api-31-b2c3d4e5f6a1": ["Conflicts none", "Checks 8 green", "Review none required in this repository", "Manual QA passed"],
  "merge-acme-api-32-c3d4e5f6a1b2": ["Conflicts none", "Checks No checks ran.", "Review none required in this repository"],
  "merge-acme-demo-207-d4e5f6a1b2c3": ["Conflicts none", "Checks 12 green", "Review approved by reviewer-a", "Manual QA waits for your QA (round 1)"],
  "merge-acme-demo-208-e5f6a1b2c3d4": ["Conflicts none", "Checks 12 green", "Review approved by reviewer-a", "Manual QA failed in round 2"],
};

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";

  test.describe(`the MERGE? card of board 6.1 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test("each MERGE? card shows its rows' words, and Merge and Wait", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      for (const [id, rows] of Object.entries(MERGE_ROWS)) {
        const item = CARDS.find((card) => card.id === id)?.item;
        if (item) {
          await page.getByTestId(`hex-${item}`).click();
        }
        const card = page.getByTestId(`question-${id}`);
        await card.scrollIntoViewIfNeeded();
        // A row's words as the eye reads them: the sign's hidden word left out.
        const shown = await card.locator("li").evaluateAll((items) =>
          items.map((row) => [...row.children].slice(1).map((part) => part.textContent).join(" ").replace(/\s+/g, " ").trim()),
        );
        expect(shown, id).toEqual(rows);
        const buttons = card.getByRole("button");
        await expect(buttons).toHaveText(["Merge", "Wait"]);
        const [merge, wait] = await Promise.all([buttons.nth(0).boundingBox(), buttons.nth(1).boundingBox()]);
        expect(merge!.height, `${id}: Merge is 44 px high at least`).toBeGreaterThanOrEqual(44);
        expect(wait!.height, `${id}: Wait is 44 px high at least`).toBeGreaterThanOrEqual(44);
        if (narrow) {
          expect(Math.round(merge!.y), `${id}: Merge and Wait share one row`).toBe(Math.round(wait!.y));
        }
      }
    });
  });
}

/*
 * Task 18: board 6.2. The clean-up card of #108 shows its head, its two files in plain words, Keep (recommended) and
 * Remove, and "Show the files", which unfolds the worktree's folder; no free answer (R20). The history of #98 reads
 * the engine's after-merge lines in the board's words, each with its mark (R6); its Worker is gone, so no machine.
 */

const CLEAN_UP = "clean-up-acme-demo-108";

const HISTORY_98 = [
  "✓ merged PR #117",
  "✓ card moved to Done",
  "✓ issue #98 closed",
  "✓ removed the worktree and the branch gh-98",
];

/*
 * User-flow P1 Task 12 (boards 3.5 and P1-A, Decision D1): acme/api's setup card, a gold SETUP? card in Needs you
 * with board 3.5's rows (less D5's three; P1-A's Merge went into the flows in user-flow P4) and their chips, the gold no-tests line with its Add a
 * test setup as an Item, then Edit and Looks right; and its two Items, HELD · SETUP in the hive. Each viewport saves
 * `setup-card.png` and `cell-held-setup-<item>.png` beside the others.
 */
const SETUP_CARD = "setup-acme--api";

/** The card's rows as the board draws them: label, value, chip. */
const SETUP_ROWS = [
  ["Install", "npm ci", "Found · lockfile"],
  ["Checks", "none found", "Needs you"],
  ["Dev server", "npm run dev · port 3000", "Proposed"],
  ["PR template", ".github/pull_request_template.md", "Found"],
  ["Reviewers", "from CODEOWNERS", "Found"],
  ["Board", "none: Jarvis moves no card", "set this or leave it"],
  // User-flow P4 (board 3.5's last three): each with its link into Settings.
  ["Issue creation", "draft and confirm · Change", "Default"],
  ["Permissions", "safe auto · 0 commands always allowed · Change", "Default"],
  ["Flow", "Feature · Open", "Default"],
];

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  test.describe(`the setup card and HELD · SETUP of board P1-A at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("acme/api's setup card reads as drawn, and its two Items are HELD · SETUP", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      const card = page.getByTestId(`question-${SETUP_CARD}`);
      const grew = await showCard(page, SETUP_CARD);
      await expect(card).toContainText("SETUP? · acme/api · 2 Items wait");
      await expect(card.getByRole("heading")).toHaveText("How Jarvis works in acme/api");
      const rows = card.locator("[data-part=setup-rows]");
      await expect(rows.locator("dt")).toHaveText(SETUP_ROWS.map(([label]) => label!));
      await expect(rows.locator("[data-part=source]")).toHaveText(SETUP_ROWS.map(([, , chip]) => chip!));
      for (const [label, value] of SETUP_ROWS) {
        await expect(rows.locator("dt", { hasText: new RegExp(`^${label}$`) }).locator("xpath=following-sibling::dd[1]").locator("[data-part=value]")).toHaveText(value!);
      }
      // Each chip, and the actions, on its row's line or under it: nothing wider than the card.
      const overflow = await card.evaluate((element) => [...element.querySelectorAll("*")].filter((child) => child.getBoundingClientRect().right > element.getBoundingClientRect().right + 0.5).length);
      expect(overflow, "nothing sticks out of the card").toBe(0);
      await expect(card.getByText("Agents write the change without tests. The review stays on. Manual QA is the proof.")).toHaveCSS("color", GOLD);
      await expect(card.getByRole("button", { name: "Add a test setup as an Item" })).toBeVisible();
      // Decision D9 U3 B: at the left, Looks right first, as the MERGE? card.
      await expect(card.locator("[data-part=setup-actions] button")).toHaveText(["Looks right", "Edit"]);
      // D9 U4 B: the optional Board row's chip is muted, not gold. (U2 A's gold SET HERE rode on the Merge row, which
      // the flows took in user-flow P4: SetupCard.test.tsx's rows_follow_board_3_5_and_carry_their_chips pins it.)
      await expect(rows.locator("[data-source='set this or leave it']")).toHaveCSS("color", MUTED);
      await expect(card.getByRole("button", { name: "Looks right" })).toHaveCSS("background-color", GOLD);
      await checkAndSave(page, "setup card", `${shots}setup-card.png`, { part: card });
      if (grew > 0) {
        await page.setViewportSize({ width: viewport.width, height: viewport.height });
      }
      for (const id of ["acme-api-35", "acme-api-36"]) {
        const cell = page.locator(".cell", { has: page.getByTestId(`hex-${id}`) });
        await expect(cell).toHaveAttribute("data-word", "HELD");
        await expect(cell).toHaveAttribute("data-sub", "SETUP");
        await cell.scrollIntoViewIfNeeded();
        await calm(page);
        await checkAndSave(page, `cell ${id}`, `${shots}cell-held-setup-${id}.png`, { part: cell });
      }
    });
  });
}

/*
 * User-flow P2 Task 12 (board 5.10; Decisions D6 and D12): the permission card with its list pane. #15's is a Bash call
 * with a rule and "Always allow in this repository", #16's a glob write (no rule: Allow runs the agent in safe auto, no
 * Always), #17's an Edit that names its file, #18's a call Jarvis cannot read (Ruling R32). Each viewport saves
 * `permission-bash.png`, `permission-bash-always.png` (the field open, board P2-B option B), `permission-glob.png`,
 * `permission-edit.png` and `permission-unread.png`, each with the pane under it as
 * `<name>-list.png`, and the cells of the PERMISSION state.
 */
const PERMISSION_CARDS = {
  bash: { item: "acme-demo-15", id: "acme-demo-15-1", head: "PERMISSION · gh-15 · acme/demo", title: "gh-15 asks to run a command", buttons: ["Allow", "Deny", "Always allow in this repository"] },
  glob: { item: "acme-demo-16", id: "acme-demo-16-1", head: "PERMISSION · gh-16 · acme/demo", title: "gh-16 asks to run a command", buttons: ["Allow", "Deny"] },
  edit: { item: "acme-demo-17", id: "acme-demo-17-1", head: "PERMISSION · gh-17 · acme/demo", title: "gh-17 asks to edit src/export/csv.ts", buttons: ["Allow", "Deny"] },
  // Ruling R32: the reason is the text; no command box, no Always.
  unread: {
    item: "acme-demo-18",
    id: "acme-demo-18-1",
    head: "PERMISSION · gh-18 · acme/demo",
    title: "gh-18 waits on a call Jarvis cannot read. Allow lets this agent run in safe auto until its next step.",
    buttons: ["Allow", "Deny"],
  },
} as const;

/** The card, checked and saved as `path`, and the pane under it (the card's next sibling) as `<path>-list.png`. */
async function permissionShot(page: Page, name: string, id: string, path: string): Promise<void> {
  const card = page.getByTestId(`question-${id}`);
  const pane = card.locator("xpath=following-sibling::*[1]");
  await expect(pane).toHaveAttribute("data-part", "allowed");
  await checkAndSave(page, name, path, { part: card });
  await pane.screenshot({ path: path.replace(/\.png$/, "-list.png") });
}

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  test.describe(`the permission card of board 5.10 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    for (const [name, permission] of Object.entries(PERMISSION_CARDS)) {
      test(`the ${name} permission card and its list pane`, async ({ page, hud }) => {
        await openParity(page, hud, narrow);
        await page.getByTestId(`hex-${permission.item}`).click();
        const card = page.getByTestId(`question-${permission.id}`);
        const grew = await showCard(page, permission.id);
        await expect(card.locator("> div").first()).toContainText(permission.head, { ignoreCase: true });
        await expect(card.getByRole("heading")).toHaveText(permission.title);
        await expect(card).toHaveCSS("border-top-style", "dashed");
        // Allow, Deny and, only where the call has an `always`, "Always allow in this repository" (D6).
        await expect(card.getByRole("button")).toHaveText(permission.buttons);
        const safeAuto = card.getByText("Allow lets this agent run in safe auto until its next step.");
        // The card on a call Jarvis cannot read says it in its own text, once (Ruling R32).
        await expect(safeAuto).toHaveCount(name === "glob" || name === "unread" ? 1 : 0);
        // The pane under the card (board 5.10): the repository's list, a chip each, and the way to edit it.
        const pane = page.getByRole("region", { name: "Always allowed in acme/demo · 3 commands" });
        await expect(pane.locator("li")).toHaveText([/pnpm install\s*SET HERE/i, /pnpm lint\s*SET HERE/i, /pnpm test …\s*SET HERE/i]);
        await expect(pane.getByRole("button", { name: "Edit the list" })).toBeVisible();
        if (narrow) {
          expect((await pane.getByRole("button", { name: "Edit the list" }).boundingBox())!.height, "'Edit the list' is a touch target").toBeGreaterThanOrEqual(44);
        }
        const overflow = await card.evaluate((element) => [...element.querySelectorAll("*")].filter((child) => child.getBoundingClientRect().right > element.getBoundingClientRect().right + 0.5).length);
        expect(overflow, "nothing sticks out of the card").toBe(0);
        await permissionShot(page, `permission card ${name}`, permission.id, `${shots}permission-${name}.png`);
        if (grew > 0) {
          await page.setViewportSize({ width: viewport.width, height: viewport.height });
        }
      });
    }

    test("Always opens the field with the whole command, and a cut inside a word is refused", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await page.getByTestId("hex-acme-demo-15").click();
      const card = page.getByTestId("question-acme-demo-15-1");
      await showCard(page, "acme-demo-15-1");
      await card.getByRole("button", { name: "Always allow in this repository" }).click();
      const field = card.getByRole("textbox", { name: "Always allow commands that start with" });
      await expect(field).toBeFocused();
      await expect(field).toHaveValue("pnpm exec playwright test e2e/login.spec.ts --project=chromium");
      await expect(card.getByText("Cut words from the end for a wider rule. No wildcards. The agent runs this call now.")).toBeVisible();
      await expect(card.locator("[data-part=always] button")).toHaveText(["Allow and add", "Back"]);
      // Board P2-B option B: the field sits in a gold box, and the Allow and Deny row is gone while it is open.
      await expect(card.getByRole("group", { name: "Always allow in this repository" })).toHaveCSS("border-top-color", GOLD);
      await expect(card.getByRole("button", { name: "Deny" })).toHaveCount(0);
      await showCard(page, "acme-demo-15-1");
      // Parity judge M1 (option P2-B B): the field shows the whole entry: it wraps and grows, nothing scrolled or cut.
      const [fits, rows] = await field.evaluate((area: HTMLTextAreaElement) => [area.scrollHeight <= area.clientHeight && area.scrollWidth <= area.clientWidth, Math.round(area.clientHeight / Number.parseFloat(getComputedStyle(area).lineHeight))]);
      expect(fits, "the whole entry is inside the field").toBe(true);
      if (narrow) {
        expect(rows, "the entry takes more than one line at 358 px").toBeGreaterThan(1);
      }
      // D3 (L4 B, P3 Task 17): on a phone the command box and the field are one size, 16px; 14px on a desktop.
      const size = narrow ? "16px" : "14px";
      await expect(card.getByLabel("Command", { exact: true })).toHaveCSS("font-size", size);
      await expect(field).toHaveCSS("font-size", narrow ? "16px" : "14px");
      await permissionShot(page, "permission card with Always open", "acme-demo-15-1", `${shots}permission-bash-always.png`);
      // A cut at a word is accepted; one that keeps a runner word ("exec", Ruling R7, P3 Task 17) or ends inside a word
      // is refused.
      await field.fill("pnpm");
      await expect(card.getByRole("button", { name: "Allow and add" })).toBeEnabled();
      await field.fill("pnpm exec playwright");
      await expect(card.getByRole("button", { name: "Allow and add" })).toBeDisabled();
      await expect(card.getByText(/keeps a command runner or an interpreter/)).toBeVisible();
      await field.fill("pnpm exec playwri");
      await expect(card.getByRole("button", { name: "Allow and add" })).toBeDisabled();
      await expect(card.getByText("Keep the start of the command. Stop at the end of a word.")).toBeVisible();
      await card.getByRole("button", { name: "Back" }).click();
      await expect(card.getByRole("button", { name: "Deny" })).toBeVisible();
    });

    test("the cells of the PERMISSION state", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      for (const { item } of Object.values(PERMISSION_CARDS)) {
        const cell = page.locator(".cell", { has: page.getByTestId(`hex-${item}`) });
        await expect(cell).toHaveAttribute("data-word", "PERMISSION");
      }
    });
  });
}

/*
 * User-flow P2 Task 11 (boards 5.2, 5.3 and 5.9; Decision D5): the Plan card. #102's carries a reviewer doubt and one
 * "You decide" point (board 5.9), #122's no review and two points. Each viewport saves, folded and with "+ Detail"
 * open, `plan-card-doubt.png`, `plan-card-doubt-detail.png`, `plan-card-no-review.png` and
 * `plan-card-no-review-detail.png`, and the two cells of the PLAN state (#102 and #122).
 */
const PLAN_CARDS = {
  doubt: { item: "acme-demo-102", id: "acme-demo-102-plan-1", head: "PLAN · #102 · flow Feature", facts: "5 files · risk low", footer: "Reviewer: doubts, 1 point · 96 words", chips: ["Yes · default ✓", "No limit"] },
  "no-review": { item: "acme-demo-122", id: "acme-demo-122-plan-1", head: "PLAN · #122 · flow Feature", facts: "2 files · risk low", footer: "Reviewer: none · 41 words", chips: ["After the date · default ✓", "Last", "As a word · default ✓", "As a coloured dot", "Both"] },
} as const;

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  test.describe(`the plan card of boards 5.2, 5.3 and 5.9 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    for (const [name, plan] of Object.entries(PLAN_CARDS)) {
      test(`the ${name} plan card, folded and with its detail`, async ({ page, hud }) => {
        await openParity(page, hud, narrow);
        await page.getByTestId(`hex-${plan.item}`).click();
        const card = page.getByTestId(`question-${plan.id}`);
        let grew = await showCard(page, plan.id);
        // Board 5.2: the head, the size at its end, the six fields in order, the chips, the footer, the buttons (Note…
        // is issue #87's, not on the board).
        await expect(card.locator("> div").first()).toContainText(plan.head, { ignoreCase: true });
        await expect(card.locator("> div").first()).toContainText(plan.facts, { ignoreCase: true });
        await expect(card.getByText(/^(Outcome|Approach|Changes|Not doing|Done when|You decide)$/i)).toHaveCount(6);
        await expect(card.getByRole("radio")).toHaveText(plan.chips);
        await expect(card.getByText("Approve keeps the ticked answers.")).toBeVisible();
        await expect(card.getByText(plan.footer)).toBeVisible();
        await expect(card.locator("[data-part=plan-actions] button")).toHaveText(["Approve", "Note…", "Change…", "Stop"]);
        // Board 5.9 and D13 U1 B: a doubt is gold, and so is "no review", which says why; D1 (L2 B, P3 Task 17): "no
        // review" has a dashed edge on the dark fill, the doubt a solid one on the gold tint.
        const strip = card.locator("[data-part=strip]");
        await expect(strip).toHaveCSS("border-top-color", GOLD);
        await expect(strip).toHaveCSS("border-top-style", name === "doubt" ? "solid" : "dashed");
        await expect(strip.locator("> span").first()).toHaveText(name === "doubt" ? "Reviewer doubts · 1 point" : "No review · no second opinion");
        // Nothing wider than the card, and every control a touch target on the phone.
        const overflow = await card.evaluate((element) => [...element.querySelectorAll("*")].filter((child) => child.getBoundingClientRect().right > element.getBoundingClientRect().right + 0.5).length);
        expect(overflow, "nothing sticks out of the card").toBe(0);
        await checkAndSave(page, `plan card ${name}`, `${shots}plan-card-${name}.png`, { part: card });

        // Board 5.3: "+ Detail" unfolds the seven sections in the card; the five fields fold away, the picks stay.
        const fold = card.getByRole("button", { name: "+ Detail" });
        if (narrow) {
          expect((await fold.boundingBox())!.height, "'+ Detail' is a touch target").toBeGreaterThanOrEqual(44);
        }
        await fold.click();
        const unfold = card.getByRole("button", { name: "− Detail" });
        await expect(unfold).toHaveAttribute("aria-expanded", "true");
        // Parity judge M3: its words stay on one line (a text range of one line box), beside a title that may wrap.
        expect(await unfold.evaluate((button) => {
          const range = document.createRange();
          range.selectNodeContents(button);
          return new Set([...range.getClientRects()].map((rect) => Math.round(rect.top))).size;
        }), "'− Detail' on one line").toBe(1);
        if (narrow) {
          expect((await unfold.boundingBox())!.height, "'− Detail' is a touch target").toBeGreaterThanOrEqual(44);
        }
        await expect(card.getByRole("region")).toHaveCount(name === "doubt" ? 7 : 6);
        await expect(card.getByText("The agent follows this. You approve the card; the card is frozen after your Yes.")).toBeVisible();
        await expect(card.getByRole("radio")).toHaveText(plan.chips);
        grew = Math.max(grew, await showCard(page, plan.id));
        await checkAndSave(page, `plan card ${name} detail`, `${shots}plan-card-${name}-detail.png`, { part: card });
        if (grew > 0) {
          await page.setViewportSize({ width: viewport.width, height: viewport.height });
        }
      });
    }

    test("a press on a chip moves the pick and Change… opens its field", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await page.getByTestId("hex-acme-demo-122").click();
      const card = page.getByTestId("question-acme-demo-122-plan-1");
      await showCard(page, "acme-demo-122-plan-1");
      await card.getByRole("radio", { name: "Both" }).click();
      await expect(card.getByRole("radio", { name: "Both" })).toHaveAttribute("aria-checked", "true");
      await expect(card.getByRole("radio", { name: "As a word · default" })).toHaveAttribute("aria-checked", "false");
      await card.getByRole("button", { name: "Change…" }).click();
      await expect(card.getByRole("textbox", { name: "Change" })).toBeFocused();
      await expect(card.getByRole("button", { name: "Send" })).toBeDisabled();
      // Parity judge M4: the field made the card taller, so bring it whole into view again: the shot ends with Approve, Send, Stop.
      const grew = await showCard(page, "acme-demo-122-plan-1");
      if (!narrow) {
        // The window grew to the card (the phone's page scrolls instead, and the part shot takes the whole card).
        await expect(card.getByRole("button", { name: "Stop" })).toBeInViewport();
      }
      await checkAndSave(page, "plan card with its change field", `${shots}plan-card-change.png`, { part: card });
      if (grew > 0) {
        await page.setViewportSize({ width: viewport.width, height: viewport.height });
      }
    });

    test("the cells of the PLAN state", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      for (const id of ["acme-demo-102", "acme-demo-122"]) {
        const cell = page.locator(".cell", { has: page.getByTestId(`hex-${id}`) });
        await expect(cell).toHaveAttribute("data-word", "PLAN");
      }
    });
  });
}

/*
 * User-flow P1 Task 13 (boards 0.1 and 6.4): #114, whose checks Jarvis runs (its Worker blocked, its turn ended), is
 * WORKING · CHECKS in WORKING's cyan; #115, whose branch Jarvis pushes, WORKING · PUBLISH (Ruling R47); #116, on a failed
 * check's fix round before its PR, is WORKING · FIXING; and #118's
 * PR view lists its two fix rounds under the next move, in board 6.4's words. Each viewport saves
 * `cell-working-checks-acme-demo-114.png`, `cell-working-publish-acme-demo-115.png`,
 * `cell-working-fixing-acme-demo-116.png` and `panel-fix-rounds-acme-demo-118.png`.
 */
const STEP_CELLS = {
  "acme-demo-114": ["CHECKS", "working-checks"],
  // Ruling R47 (final review I1): Jarvis pushes #115's branch, its Worker blocked: WORKING · PUBLISH, never BLOCKED.
  "acme-demo-115": ["PUBLISH", "working-publish"],
  "acme-demo-116": ["FIXING", "working-fixing"],
  // P2 Task 15 (board 0.1): the Review step runs on #123's commit.
  "acme-demo-123": ["REVIEW", "working-review"],
} as const;

/**
 * #118's fix rounds in board 6.4's words, with 7-character heads; a checks round names its failing check, which the
 * engine puts in `by` (Ruling R37).
 */
const ROUNDS_118 = ["round 1: review comment by reviewer-a → fixed @ a1b2c3d", "round 2: check e2e failed → fixed @ d4e5f6a"];

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  test.describe(`WORKING · CHECKS and the fix rounds of boards 0.1 and 6.4 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("#114 is WORKING · CHECKS, #115 WORKING · PUBLISH, #116 WORKING · FIXING and #123 WORKING · REVIEW, in WORKING's cyan", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      for (const [id, [sub, name]] of Object.entries(STEP_CELLS)) {
        const hex = page.getByTestId(`hex-${id}`);
        const cell = page.locator(".cell", { has: hex });
        await expect(cell).toHaveAttribute("data-word", "WORKING");
        await expect(cell).toHaveAttribute("data-sub", sub);
        await expect(cell).toHaveAttribute("data-group", "working");
        await expect(hex).toHaveAttribute("aria-label", new RegExp(`^WORKING · ${sub}, ${id}, `));
        await expect(cell.locator(".word")).toHaveCSS("color", CYAN);
        await expect(cell.locator(".cell-ring")).toHaveCSS("stroke", CYAN);
        // D3: the second word shows on a phone too, muted under the word and one size smaller than it there.
        const subWord = cell.getByText(sub, { exact: true });
        await expect(subWord).toBeVisible();
        await expect(subWord).toHaveCSS("color", MUTED);
        await expect(subWord).toHaveCSS("font-size", "12px");
        if (narrow) {
          await expect(cell.locator(".word")).toHaveCSS("font-size", "14px");
        }
        await cell.scrollIntoViewIfNeeded();
        await calm(page);
        await checkAndSave(page, `cell ${id}`, `${shots}cell-${name}-${id}.png`, { part: cell });
      }
    });

    test("#118's PR view lists its two fix rounds under the next move, as board 6.4", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await page.getByTestId("hex-acme-demo-118").click();
      const gates = page.getByTestId("gates-acme-demo-118");
      // Board 0.1: Jarvis acts on #118 (its cell WORKING · FIXING), so its JARVIS chip and word are WORKING's cyan.
      const move = gates.locator("[data-part=next-move]");
      await expect(move.getByText("JARVIS", { exact: true })).toHaveCSS("color", CYAN);
      await expect(move.getByText("Jarvis", { exact: true })).toHaveCSS("color", CYAN);
      const rounds = gates.locator("[data-part=fix-rounds]");
      // Decision D9 U1 B: a "2 fix rounds" chip at the next move's end; the list is folded, so nothing lies below the
      // fold. On a desktop the chip is in view as the PR view opens; a press opens the list.
      const chip = move.getByRole("button", { name: "2 fix rounds" });
      await expect(rounds).toBeHidden();
      if (narrow) {
        await chip.scrollIntoViewIfNeeded();
      }
      await expect(chip, "the chip in view").toBeInViewport({ ratio: 1 });
      await expect(chip).toHaveCSS("color", CYAN);
      await calm(page);
      await checkAndSave(page, "panel acme-demo-118 fix rounds folded", `${shots}panel-fix-rounds-folded-acme-demo-118.png`, { part: gates });
      await chip.click();
      await expect(chip).toHaveAttribute("aria-expanded", "true");
      await expect(rounds.locator("[data-part=label]")).toHaveText("Fix rounds · 2");
      await expect(rounds.getByRole("list", { name: "Fix rounds · 2" }).locator("li")).toHaveText(ROUNDS_118);
      const place = await gates.evaluate((element) => {
        const box = element.getBoundingClientRect();
        const move = element.querySelector("[data-part=next-move]")!.getBoundingClientRect();
        const list = element.querySelector("[data-part=fix-rounds]")!.getBoundingClientRect();
        return { under: list.top >= move.bottom, inside: list.left >= box.left - 0.5 && list.right <= box.right + 0.5 };
      });
      expect(place).toEqual({ under: true, inside: true });
      if (viewport.name === "wide") {
        // At 1440x900 each round is one line.
        const boxes = await rounds.locator("li").evaluateAll((lines) => lines.map((line) => line.getClientRects().length));
        expect(boxes, "each round on one line box").toEqual([1, 1]);
      }
      // The PR view's slot under the reactor holds the ring, the lines and the next move (Rulings 2-R26, 2-R32); the
      // rounds lie under them, so on a desktop the slot scrolls to them ("a PR too tall for its box scrolls"), and on
      // a phone the page does. The press alone brings them into view whole (the parity judge's N1): no scroll here.
      await expect(rounds, "the rounds in view after the press").toBeInViewport({ ratio: 1 });
      await calm(page);
      await checkAndSave(page, "panel acme-demo-118 fix rounds", `${shots}panel-fix-rounds-acme-demo-118.png`, { part: gates });
    });
  });
}

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";

  test.describe(`the clean-up card and the history of board 6.2 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test("the clean-up card of #108 reads as drawn, and Show the files unfolds its folder", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await page.getByTestId("hex-acme-demo-108").click();
      const card = page.getByTestId(`question-${CLEAN_UP}`);
      await card.scrollIntoViewIfNeeded();
      await expect(card).toContainText("QUESTION · #108 · gh-108");
      await expect(card).toContainText("Clean up");
      const box = card.locator("p", { hasText: "orders/List.tsx" });
      await expect(box).toHaveText("orders/List.tsx · 14 lines scratch/notes.md · new file");
      await expect(card.getByRole("radio")).toHaveText(["AKeepRECOMMENDED", "BRemove"]);
      await expect(card.getByRole("textbox")).toHaveCount(0);
      const toggle = card.getByRole("button", { name: "Show the files" });
      await toggle.click();
      await expect(card.getByRole("button", { name: "Hide the files" })).toHaveAttribute("aria-expanded", "true");
      await expect(box).toContainText("/home/dev/code/demo/.claude/worktrees/gh-108");
    });

    test("the history of #98 reads in the board's words with its marks", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await page.getByTestId("hex-acme-demo-98").click();
      const panel = page.locator("[data-part=tldr]");
      const toggle = panel.locator("[data-action=toggle-history]");
      if ((await toggle.getAttribute("aria-expanded")) !== "true") {
        await toggle.click();
      }
      // A line as the eye reads it: the sign, then the words (the mark's hidden word left out).
      const lines = await panel.locator("ol[aria-label=History] li").evaluateAll((rows) =>
        rows.map((row) => `${row.querySelector("[data-mark] [aria-hidden=true]")?.textContent ?? ""} ${row.querySelector("[data-part=words]")?.textContent ?? ""}`.trim()),
      );
      expect(lines.slice(-4)).toEqual(HISTORY_98);
    });

    // Issue #135: a line of an earlier day reads "Wed 23:42" and one of today "10:19"; the words of both start at one x.
    test("the history of #98 keeps its words in one column when a line of an earlier day is above", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      const dayMs = 24 * 3600 * 1000;
      const now = Date.parse(readFixture(FIXTURE).now);
      await devHook(page, "apply", { items: { "acme-demo-98": { history: { [String(now - 2 * dayMs)]: "QA plan: 7 tests, round 1", [String(now - 20 * dayMs)]: "automated QA asked" } } } });
      await page.getByTestId("hex-acme-demo-98").click();
      const panel = page.locator("[data-part=tldr]");
      const toggle = panel.locator("[data-action=toggle-history]");
      if ((await toggle.getAttribute("aria-expanded")) !== "true") {
        await toggle.click();
      }
      const rows = panel.locator("ol[aria-label=History] li");
      const times = await rows.locator("time").allTextContents();
      expect(times.some((time) => /^[A-Za-z]{3} \d\d:\d\d$/.test(time))).toBe(true);
      expect(times.some((time) => /^\d\d:\d\d$/.test(time))).toBe(true);
      const lefts = await rows.locator("[data-part=words]").evaluateAll((words) => words.map((word) => Math.round(word.getBoundingClientRect().left * 10) / 10));
      expect(new Set(lefts).size, `the words start at ${lefts.join(", ")}`).toBe(1);
      await panel.locator("ol[aria-label=History]").screenshot({ path: fileURLToPath(new URL(`../test-results/parity/${viewport.name}/history-98-mixed-days.png`, import.meta.url)) });
    });
  });
}

/*
 * Task 20: the reactor's ring of board 0.2 (d). Its arcs count the cells by who must act, clockwise from the top:
 * needs you, working, waits, problem, done, each in its state's colour; only the warm arc breathes (with a wider glow
 * under it), and with reduced motion none runs. Board 5.1 (user-flow P3 Task 11, D10): the core says how many cells
 * need you, with no countdown; under the reactor the counts and the usage line `5h <p>% · 7d <p>%`.
 */

// "done today": #108 and #98 merged this morning (their `merged` lines); the done arc draws the done cells. Issue #102:
// "working" counts the cells whose agent runs; issue #132: a PR on others (a reviewer, CI) is "on others"; the other cells of the working arc (Jarvis's own work, a PR on Jarvis's CI,
// a start in flight) are waiting.
const REACTOR_NAME = "17 need you, 3 working, 2 on others, 15 waiting, 3 blocked, 2 done today";

/** The ring's arcs in drawing order: each one's part, stroke and animation. */
async function reactorArcs(page: Page) {
  return page
    .getByTestId("reactor")
    .locator(".arcs circle")
    .evaluateAll((circles) =>
      circles.map((circle) => {
        const style = getComputedStyle(circle);
        return { part: (circle as SVGElement).dataset["part"], stroke: style.stroke, animation: `${style.animationName} ${style.animationDuration}` };
      }),
    );
}

const REACTOR_ARCS = [
  { part: "arc-needs-you-glow", stroke: GOLD, moving: "state-glow 2.4s" },
  { part: "arc-needs-you", stroke: GOLD, moving: "state-ring 2.4s" },
  { part: "arc-working", stroke: CYAN, moving: "none 0s" },
  { part: "arc-waits", stroke: "rgb(58, 82, 102)", moving: "none 0s" },
  { part: "arc-problem", stroke: RED, moving: "none 0s" },
  { part: "arc-done", stroke: "rgb(91, 227, 154)", moving: "none 0s" },
];

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  test.describe(`the reactor's ring of board 0.2 (d) at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test("with reduced motion the reactor has no running animation on its arcs", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      const reactor = page.getByTestId("reactor");
      await expect(reactor.getByRole("img", { name: REACTOR_NAME })).toBeVisible();
      expect(await reactorArcs(page)).toEqual(REACTOR_ARCS.map(({ part, stroke }) => ({ part, stroke, animation: "none 0s" })));
      const running = await reactor
        .locator(".arcs")
        .evaluate((arcs) => arcs.getAnimations({ subtree: true }).filter((animation) => animation.playState === "running").length);
      expect(running).toBe(0);
      await expect(page.getByTestId("core")).toHaveText("17NEED YOU");
      await expect(page.getByTestId("countdown")).toHaveCount(0);
      await expect(page.locator("[data-part=counts]")).toHaveText("17 need you · 3 working · 2 on others · 15 waiting · 3 blocked · 2 done today · updated 10:00");
      // Issue #102: the agents that run against the machines' agents at once (#21's session is idle).
      await expect(page.locator("[data-part=usage]")).toHaveText("5h 64% · 7d 38% · agents 3 of 3");
      await expect(page.locator("[data-part=agent]")).toHaveCount(0);
      mkdirSync(shots, { recursive: true });
      await reactor.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "reactor", `${shots}reactor.png`, { part: reactor });
      // The reactor with its counts and usage lines under it (board 5.1); a phone shows the usage line in the hive's head
      // (board 7.6, Ruling R9), so its picture ends at the counts.
      if (narrow) {
        await expect(page.locator("[data-part=usage]")).toBeHidden();
      }
      const lines = page.locator(narrow ? "[data-part=counts]" : "[data-part=usage]");
      await lines.scrollIntoViewIfNeeded();
      const [top, bottom] = await Promise.all([reactor.boundingBox(), lines.boundingBox()]);
      const left = Math.min(top!.x, bottom!.x);
      const right = Math.max(top!.x + top!.width, bottom!.x + bottom!.width);
      await page.screenshot({ path: `${shots}reactor-lines.png`, clip: { x: left, y: Math.max(0, top!.y), width: right - left, height: bottom!.y + bottom!.height - Math.max(0, top!.y) + 8 } });
    });
  });
}

test.describe("the reactor's ring of board 0.2 (d) at wide (1440x900) with motion on", () => {
  test.use({ viewport: { width: 1440, height: 900 }, reducedMotion: "no-preference" });

  test("only the warm arc breathes, over its glow", async ({ page, hud }) => {
    await openParity(page, hud, false);
    expect(await reactorArcs(page)).toEqual(REACTOR_ARCS.map(({ part, stroke, moving }) => ({ part, stroke, animation: moving })));
    // The picture holds the breath at its peak, so it shows the glow the same each run (the dash's transitions run on).
    await page.evaluate(() => {
      const breaths = document
        .querySelector("[data-testid=reactor] .arcs")!
        .getAnimations({ subtree: true })
        .filter((animation) => ["state-ring", "state-glow"].includes((animation as CSSAnimation).animationName));
      for (const animation of breaths) {
        animation.pause();
        animation.currentTime = Number(animation.effect?.getTiming().duration ?? 0) / 2;
      }
    });
    const shots = fileURLToPath(new URL("../test-results/parity/wide-motion/", import.meta.url));
    mkdirSync(shots, { recursive: true });
    await calm(page);
    await checkAndSave(page, "reactor with motion", `${shots}reactor.png`, { part: page.getByTestId("reactor") });
  });

  // Final review 7: an offline reactor asks nothing of the user now, so its warm arc does not breathe. A paused one
  // still does: the cards that need you still come (board 6.6).
  for (const state of ["offline"]) {
    test(`an ${state} reactor's warm arc is still`, async ({ page, hud }) => {
      await openParity(page, hud, false);
      await page.locator("[data-hud]").evaluate((root, value) => root.setAttribute("data-state", value), state);
      const warm = (await reactorArcs(page)).filter(({ part }) => part?.startsWith("arc-needs-you"));
      expect(warm.map(({ part, animation }) => ({ part, animation }))).toEqual([
        { part: "arc-needs-you-glow", animation: "none 0s" },
        { part: "arc-needs-you", animation: "none 0s" },
      ]);
    });
  }

  test("a paused reactor's warm arc still breathes, and its tick ring stands still", async ({ page, hud }) => {
    await openParity(page, hud, false);
    await page.getByTestId("pause").click();
    await expect(page.locator("[data-hud]")).toHaveAttribute("data-state", "paused");
    expect(await reactorArcs(page)).toEqual(REACTOR_ARCS.map(({ part, stroke, moving }) => ({ part, stroke, animation: moving })));
    await expect(page.getByTestId("reactor").locator(".ticks")).toHaveCSS("animation-name", "none");
  });
});

/*
 * User-flow P1 Task 14 (boards 3.11, 3.12 and P1-T-B, Decision D2): Settings › Repositories at acme/site, the
 * repository the parity state connected and confirmed. Its page has board 3.11's five tabs, Machines and Flows
 * dim with "later" (Permissions is live since P2 Task 13); the Setup tab a row per Setup row with its source chip (FOUND, PROPOSED, DEFAULT,
 * SET HERE); the step-shaped rows and "Follow and merge" moved into the flows in user-flow P4 (the Flows tab, Task 13).
 * "+ Connect a repository" lists acme/web, a clone not connected, with Set up. Each viewport saves `settings-setup-<n>.png`, a screenful at a time, and `settings-connect.png`.
 */
const SETUP_TAB_CHIPS = [
  ["Install", "Found · lockfile"],
  ["Checks", "Found · CI file"],
  ["Dev server", "Proposed"],
  ["Reviewers", "Default"],
  ["Parts", "Default"],
  ["Files to copy", "Set here"],
  ["PR template", "Default"],
  // Issue #32: the PR title rule and the checks on the PR's text.
  ["PR title pattern", "Default"],
  ["Checks on PR text", "Default"],
  // Issue #130: the PR footer line, after the PR text rows (on no board).
  ["PR footer", "Default"],
  // Issue #89: the branch name pattern, after the PR text rows (not on board 3.11, as those are not).
  ["Branch name pattern", "Default"],
  // Issue #84: the QA readiness check, after the branch name pattern (on no board).
  ["QA readiness check", "Default"],
  // Issue #83: the QA server's rows, after the readiness check (on no board).
  ["Server environment values", "Default"],
  ["QA needs a fixed port", "Default"],
  // Issue #85: the production preview, after the QA port (on no board).
  ["Production preview", "Default"],
  ["Board words", "Default"],
];

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  test.describe(`Settings › Repositories › Setup of boards 3.11 and P1-T-B at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("acme/site's Setup tab reads as drawn, and + Connect a repository lists acme/web with Set up", async ({ page, hud }) => {
      await openParity(page, hud, false);
      await openSettings(page, "repositories");
      const dialog = page.locator("[data-part=settings-dialog]");
      const section = dialog.locator("[data-part=repositories]");
      await section.locator('[data-repo-tab="acme/site"]').click();
      await expect(section.locator("[data-part=repo-page-tabs] [role=tab]")).toHaveText(["Setup", "Machines", "Flows", "Permissions", "Models"]);
      // Every tab is live since user-flow P5 Task 9 (the Machines tab, the Tie).
      await expect(section.locator("[data-part=repo-page-tabs] [role=tab][disabled]")).toHaveCount(0);
      const setup = section.locator('[data-repo="acme/site"] [data-repo-page=setup]');
      await expect(setup).toBeVisible();
      const rows = setup.locator("[data-part=setup-rows] > [role=group]:not([data-part])");
      await expect(rows.locator("[data-part=label]")).toHaveText(SETUP_TAB_CHIPS.map(([label]) => label!));
      await expect(rows.locator("[data-part=aside] [data-part=source]")).toHaveText(SETUP_TAB_CHIPS.map(([, chip]) => chip!));
      // Decision D8: Copilot is a PR bot inside the Review group, no row of its own; U2 A: SET HERE is gold.
      await expect(setup.getByText("Copilot review")).toHaveCount(0);
      await expect(rows.locator("[data-source='set here']")).toHaveCSS("color", GOLD);
      // Board P1-T-B's `.srow`: beside a tall control the row's name and chip sit level with the control's first line,
      // on its baseline (parity pass 1, M3; issue #5); on a phone the control wraps under the name, and the chip follows it.
      for (const name of ["Board words"]) {
        const row = rows.filter({ has: page.locator("[data-part=label]", { hasText: new RegExp(`^${name}$`) }) });
        const lines = await row.evaluate((element) => {
          // A part's first text's baseline: its glyphs' top plus its face's ascent, read from a sample line in that face.
          const baseline = (part: string) => {
            const walker = document.createTreeWalker(element.querySelector(`[data-part=${part}]`)!, NodeFilter.SHOW_TEXT, { acceptNode: (node) => (node.textContent?.trim() ? NodeFilter.FILTER_ACCEPT : NodeFilter.FILTER_SKIP) });
            const text = walker.nextNode()!;
            const glyphs = document.createRange();
            glyphs.selectNodeContents(text);
            const style = getComputedStyle(text.parentElement!);
            const sample = document.createElement("div");
            sample.style.cssText = `position:absolute;left:0;top:0;visibility:hidden;white-space:nowrap;font:${style.font}`;
            const mark = document.createElement("span");
            mark.style.cssText = "display:inline-block;width:0;height:0";
            const words = document.createTextNode("Xg");
            sample.append(mark, words);
            document.body.append(sample);
            const own = document.createRange();
            own.selectNodeContents(words);
            const ascent = mark.getBoundingClientRect().bottom - own.getBoundingClientRect().top;
            sample.remove();
            return glyphs.getClientRects()[0]!.top + ascent;
          };
          const top = (part: string) => element.querySelector(`[data-part=${part}]`)!.getBoundingClientRect().top;
          return { baselines: [baseline("label"), baseline("control"), baseline("aside")].map(Math.round), tops: [top("control"), top("aside")] };
        });
        if (narrow) {
          expect(lines.tops[1], `${name}: its chip under the control's top`).toBeGreaterThan(lines.tops[0]!);
        } else {
          expect(lines.baselines, `${name}: its name and chip on the control's first line`).toEqual([lines.baselines[1], lines.baselines[1], lines.baselines[1]]);
        }
      }
      await expect(setup.getByRole("textbox", { name: "Install" })).toHaveValue("pnpm install");
      await expect(setup.getByRole("group", { name: "Follow and merge" })).toHaveCount(0);
      await calm(page);
      // The page a screenful at a time, from its top: the dialog scrolls inside itself.
      await scrollOn(dialog, true);
      for (let screenful = 1; screenful <= 8; screenful += 1) {
        await checkAndSave(page, `Setup tab ${screenful}`, `${shots}settings-setup-${screenful}.png`, { view: true });
        if (!(await scrollOn(dialog, false))) {
          break;
        }
      }
      await scrollOn(dialog, true);
      await section.getByRole("button", { name: "+ Connect a repository" }).click();
      const list = section.locator("[data-part=connect-list]");
      await expect(list.locator("[data-clone]")).toHaveText([/acme\/web/]);
      await expect(list.getByRole("button", { name: "Set up acme/web" })).toBeVisible();
      await calm(page);
      await checkAndSave(page, "connect a repository", `${shots}settings-connect.png`, { view: true });
    });
  });
}

/*
 * User-flow P4 Task 13 (boards 3.6, 3.11, 3.12; D20, D23): acme/site's Flows tab, the flow builder of board 3.6 (the
 * flow tabs and + New flow, "Changed here", the steps in five groups, each a slim card, the panel beside the list on a
 * desktop and in a sheet on the phone); My defaults, board 3.11's page with Flows, Permissions and Models; and the Models
 * tab of board 3.12 with MY DEFAULT and the rater's model read only. Each viewport saves `settings-flows-<n>.png`,
 * `settings-flows-sheet.png` (phone), `settings-my-defaults-<page>.png` and `settings-models.png`.
 */
for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  test.describe(`Settings › Flows, My defaults and Models of boards 3.6, 3.11 and 3.12 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("acme/site's Flows tab reads as board 3.6", async ({ page, hud }) => {
      await openParity(page, hud, false);
      await openSettings(page, "repositories");
      const dialog = page.locator("[data-part=settings-dialog]");
      const section = dialog.locator("[data-part=repositories]");
      await section.locator('[data-repo-tab="acme/site"]').click();
      await section.getByRole("tab", { name: "Flows" }).click();
      const flows = section.locator('[data-repo="acme/site"] [data-repo-page=flows]');
      await expect(flows).toBeVisible();
      await expect(flows.locator("[data-flow-tab]")).toHaveText(["Feature", "Quick fix", "Quick task", "Research", "Brainstorm", "Review request", "Docs only"]);
      await expect(flows.getByRole("button", { name: "+ New flow" })).toBeVisible();
      // Task 13's six values, and Task 14's own step (7a) and step 9's Your instructions set here.
      await expect(flows.locator("[data-part=changed-here]")).toHaveText("Changed here: 8");
      await expect(flows.locator("[data-part=group-label]")).toHaveText(["Intake", "Plan", "Build", "Ship", "Finish"]);
      const card = (step: string) => flows.locator(`[data-step-card="${step}"]`);
      // Board 0.1 and 3.6: the decides chip `You` gold, `Auto` neutral; `This repo` cyan; Required in place of the switch.
      await expect(card("plan").locator("[data-part=decides]")).toHaveText("You");
      await expect(card("plan").locator("[data-part=decides]")).toHaveCSS("color", GOLD);
      await expect(card("checks").locator("[data-part=decides]")).toHaveText("Auto");
      // Board 3.6's phone draws no This repo chip on a card (parity M2): the name keeps the room.
      if (narrow) {
        await expect(card("review").locator("[data-part=this-repo]")).toHaveCount(0);
      } else {
        await expect(card("review").locator("[data-part=this-repo]")).toHaveCSS("color", CYAN);
      }
      await expect(card("implement").locator("[data-part=required]")).toHaveText("Required");
      await expect(flows.locator("[data-part=your-step]")).toHaveCount(5);
      await calm(page);
      if (narrow) {
        // The phone: collapsed cards, then step 9's deep settings in a sheet.
        await expect(card("review").locator("[data-part=step-summary]")).toHaveCount(0);
        await scrollOn(dialog, true);
        for (let screenful = 1; screenful <= 6; screenful += 1) {
          await checkAndSave(page, `Flows tab ${screenful}`, `${shots}settings-flows-${screenful}.png`, { view: true });
          if (!(await scrollOn(dialog, false))) {
            break;
          }
        }
        await card("review").locator("[data-action=open-step]").click();
        const sheet = page.locator("dialog[data-part=step-sheet]");
        await expect(sheet).toBeVisible();
        await expect(sheet.locator("[data-part=review-group]")).toBeVisible();
        await calm(page);
        await checkAndSave(page, "step 9's sheet", `${shots}settings-flows-sheet.png`, { view: true });
      } else {
        // The desktop: step 9's panel beside the list (board 3.6's right column).
        await card("review").locator("[data-action=open-step]").click();
        const panel = flows.locator("[data-part=step-panel]");
        await expect(panel).toHaveAttribute("data-step", "review");
        await expect(panel.locator("[data-part=review-group]")).toBeVisible();
        await calm(page);
        await scrollOn(dialog, true);
        for (let screenful = 1; screenful <= 4; screenful += 1) {
          await checkAndSave(page, `Flows tab ${screenful}`, `${shots}settings-flows-${screenful}.png`, { view: true });
          if (!(await scrollOn(dialog, false))) {
            break;
          }
        }
      }
    });

    test("acme/site's Review request tab reads as board R.9", async ({ page, hud }) => {
      await openParity(page, hud, false);
      await openSettings(page, "repositories");
      const dialog = page.locator("[data-part=settings-dialog]");
      const section = dialog.locator("[data-part=repositories]");
      await section.locator('[data-repo-tab="acme/site"]').click();
      await section.getByRole("tab", { name: "Flows" }).click();
      const flows = section.locator('[data-repo="acme/site"] [data-repo-page=flows]');
      await flows.locator('[data-flow-tab="review-request"]').click();
      // Board R.9: V1 and V2 first, then the take-over steps, Ship and Finish, each group with when its steps run.
      await expect(flows.locator("[data-part=group-label]")).toHaveText(["Read", "Take over", "Ship", "Finish"]);
      await expect(flows.locator("[data-part=group-note]")).toHaveText(["Always", "Runs only on a take-over", "After your approval or a take-over"]);
      await expect(flows.locator("[data-part=step-number]")).toHaveText(["V1", "V2", "1", "6", "7", "8", "11", "12", "13", "15"]);
      await expect(flows.locator("[data-part=step-name]")).toHaveText(["Quick read", "Send review", "Issue", "Workspace", "Implement", "Checks", "Publish", "Follow CI", "Merge", "Clean up"]);
      // Board R.9 draws no Preview on an issue: no issue may take this flow.
      await expect(flows.locator("[data-action=tool-preview]")).toHaveCount(0);
      if (!narrow) {
        await expect(flows.locator("[data-part=run-when]")).toHaveText(["always", "always", ...Array<string>(5).fill("on a take-over"), "after approval or take-over", "after approval or take-over", "always"]);
      }
      const card = (step: string) => flows.locator(`[data-step-card="${step}"]`);
      // Board 0.1: V2, 11, 12 and 13 wait on you (gold `You`); V1 and the take-over work go on by themselves.
      await expect(card("sendReview").locator("[data-part=decides]")).toHaveText("You");
      await expect(card("sendReview").locator("[data-part=decides]")).toHaveCSS("color", GOLD);
      await expect(card("quickRead").locator("[data-part=decides]")).toHaveText("Auto");
      await expect(flows.locator("[data-part=your-step]")).toHaveCount(0);
      await expect(flows.getByRole("button", { name: "+ New flow" })).toHaveCount(0);
      if (narrow) {
        // The phone: the folded cards first, then V2's sheet.
        await calm(page);
        await scrollOn(dialog, true);
        for (let screenful = 1; screenful <= 3; screenful += 1) {
          await checkAndSave(page, `Review request tab ${screenful}`, `${shots}settings-flows-review-${screenful}.png`, { view: true });
          if (!(await scrollOn(dialog, false))) {
            break;
          }
        }
      }
      await card("sendReview").locator("[data-action=open-step]").click();
      const panel = narrow ? page.locator("dialog[data-part=step-sheet] [data-part=step-panel]") : flows.locator("[data-part=step-panel]");
      await expect(panel).toHaveAttribute("data-step", "sendReview");
      await expect(panel.getByRole("radiogroup", { name: "Who decides" }).getByRole("radio", { name: /Automatic/ })).toBeEnabled();
      await expect(panel).toContainText("Automatic is set only here: on the desktop, in this repository's layer.");
      await calm(page);
      if (narrow) {
        await checkAndSave(page, "V2's sheet", `${shots}settings-flows-review-sheet.png`, { view: true });
      } else {
        await scrollOn(dialog, true);
        await checkAndSave(page, "Review request tab", `${shots}settings-flows-review.png`, { view: true });
      }
    });

    if (narrow) {
      test("a paired phone's Review request tab keeps Send review on Ask me (board R.9's phone)", async ({ page }) => {
        await openHud(page, FIXTURE, "remote");
        await openSettings(page, "repositories");
        const dialog = page.locator("[data-part=settings-dialog]");
        const section = dialog.locator("[data-part=repositories]");
        await section.locator('[data-repo-tab="acme/site"]').click();
        await section.getByRole("tab", { name: "Flows" }).click();
        const flows = section.locator('[data-repo="acme/site"] [data-repo-page=flows]');
        await flows.locator('[data-flow-tab="review-request"]').click();
        await flows.locator('[data-step-card="sendReview"] [data-action=open-step]').click();
        const panel = page.locator("dialog[data-part=step-sheet] [data-part=step-panel]");
        const decides = panel.getByRole("radiogroup", { name: "Who decides" });
        await expect(decides.getByRole("radio", { name: /Automatic/ })).toBeDisabled();
        await expect(decides.getByRole("radio", { name: /Ask me/ })).toHaveAttribute("aria-checked", "true");
        await expect(panel.locator("[data-part=decides-note]")).toHaveText("Stays Ask me here: Automatic is set only on the desktop, in a repository's own layer.");
        await calm(page);
        await checkAndSave(page, "V2's sheet on a paired phone", `${shots}settings-flows-review-remote.png`, { view: true });
      });
    }

    test("Quick task's step 11 panel: Linked PR, resume or a new PR (Ruling R21)", async ({ page, hud }) => {
      await openParity(page, hud, false);
      await openSettings(page, "repositories");
      const dialog = page.locator("[data-part=settings-dialog]");
      const section = dialog.locator("[data-part=repositories]");
      await section.locator('[data-repo-tab="acme/site"]').click();
      await section.getByRole("tab", { name: "Flows" }).click();
      const flows = section.locator('[data-repo="acme/site"] [data-repo-page=flows]');
      await flows.locator("[data-flow-tab]", { hasText: "Quick task" }).click();
      await flows.locator('[data-step-card="publish"] [data-action=open-step]').click();
      const panel = narrow ? page.locator("dialog[data-part=step-sheet] [data-part=step-panel]") : flows.locator("[data-part=step-panel]");
      await expect(panel).toHaveAttribute("data-step", "publish");
      const linked = panel.getByRole("group", { name: "Linked PR" });
      await expect(linked.getByRole("radio")).toHaveText([/^(✓ )?Resume it$/, /^(✓ )?Open a new PR$/]);
      // The built-in Quick task always opens a new PR (§10 rule 12), from the default.
      await expect(linked.getByRole("radio", { name: "Open a new PR" })).toHaveAttribute("aria-checked", "true");
      await linked.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "step 11's panel", `${shots}settings-flows-step11.png`, { part: panel });
    });

    test("step 5's panel (board 5.4): the plan card's fields, their order, the word limit, Run when and who approves; a phone's sheet (parity M5)", async ({ page, hud }) => {
      await openParity(page, hud, false);
      await openSettings(page, "repositories");
      const dialog = page.locator("[data-part=settings-dialog]");
      const section = dialog.locator("[data-part=repositories]");
      await section.locator('[data-repo-tab="acme/site"]').click();
      await section.getByRole("tab", { name: "Flows" }).click();
      const flows = section.locator('[data-repo="acme/site"] [data-repo-page=flows]');
      await flows.locator('[data-step-card="plan"] [data-action=open-step]').click();
      const panel = narrow ? page.locator("dialog[data-part=step-sheet] [data-part=step-panel]") : flows.locator("[data-part=step-panel]");
      await expect(panel).toHaveAttribute("data-step", "plan");
      await expect(panel.getByRole("group", { name: "Run when" })).toBeVisible();
      await calm(page);
      await checkAndSave(page, "step 5's panel", `${shots}settings-flows-step5.png`, narrow ? { view: true } : { part: panel });
      // Parity N1: the panel's lower half, Run when and Who decides, in a second shot.
      await expect(panel.locator("[data-part=plan-order]")).toHaveText("The fields show in the order you tick them.");
      const decides = panel.getByRole("group", { name: "Who decides" });
      await decides.scrollIntoViewIfNeeded();
      await expect(decides).toBeInViewport();
      await expect(panel.getByRole("group", { name: "Run when" })).toBeVisible();
      await calm(page);
      await checkAndSave(page, "step 5's panel, its lower half", `${shots}settings-flows-step5-2.png`, narrow ? { view: true } : { part: panel });
    });

    for (const kind of ["Research", "Brainstorm"] as const) {
      test(`the ${kind} step list (D23): its own steps, no + YOUR STEP rows (parity M5)`, async ({ page, hud }) => {
        await openParity(page, hud, false);
        await openSettings(page, "repositories");
        const dialog = page.locator("[data-part=settings-dialog]");
        const section = dialog.locator("[data-part=repositories]");
        await section.locator('[data-repo-tab="acme/site"]').click();
        await section.getByRole("tab", { name: "Flows" }).click();
        const flows = section.locator('[data-repo="acme/site"] [data-repo-page=flows]');
        await flows.locator("[data-flow-tab]", { hasText: kind }).click();
        await expect(flows.locator("[data-part=your-step]")).toHaveCount(0);
        const list = flows.locator("[data-part=step-list]");
        await expect(list).toBeVisible();
        await calm(page);
        await checkAndSave(page, `the ${kind} step list`, `${shots}settings-flows-${kind.toLowerCase()}.png`, { part: list });
      });
    }

    test("own steps and the full prompt read as the picks S1-A and S2-A (Task 14)", async ({ page, hud }) => {
      await openParity(page, hud, false);
      await setFlowReplies(page, "prompts");
      await openSettings(page, "repositories");
      const dialog = page.locator("[data-part=settings-dialog]");
      const section = dialog.locator("[data-part=repositories]");
      await section.locator('[data-repo-tab="acme/site"]').click();
      await section.getByRole("tab", { name: "Flows" }).click();
      const flows = section.locator('[data-repo="acme/site"] [data-repo-page=flows]');
      // Board 3.6: the own step after 7, violet with its Yours chip; the label rule's line.
      const own = flows.locator('[data-step-card="o1"]');
      await expect(own.locator("[data-part=step-number]")).toHaveText("7a");
      await expect(own.locator("[data-part=yours]")).toHaveCSS("color", VIOLET);
      await expect(flows.locator("[data-part=label-rules-line]")).toHaveText("Which flow for an Item? Label 'bug' → Quick fix, Label 'docs' → Docs only. Else Jarvis proposes one and shows it on the start card.");
      // D23: the label rules open as rows (board 3.6's reviewer list): a row per rule, + Add rule.
      await flows.locator("[data-action=change-label-rules]").click();
      await expect(flows.locator("[data-label-rule]")).toHaveCount(2);
      await calm(page);
      await checkAndSave(page, "the label rules, open", `${shots}settings-label-rules.png`, { part: flows.locator("[data-part=label-rules]") });
      await flows.locator("[data-action=change-label-rules]").click();
      await own.locator("[data-action=open-step]").click();
      const panel = narrow ? page.locator("dialog[data-part=step-sheet] [data-part=step-panel]") : flows.locator("[data-part=step-panel]");
      await expect(panel).toHaveAttribute("data-step", "o1");
      // The pick's change 4: a checked Ask me is gold, a checked Automatic neutral; no violet on a control.
      await expect(panel.getByRole("radio", { name: "Automatic" })).not.toHaveCSS("color", CYAN);
      await calm(page);
      if (!narrow) {
        // From the top: the panel's head and its Type row.
        await scrollOn(dialog, true);
        await panel.locator("h4").scrollIntoViewIfNeeded();
      }
      await checkAndSave(page, "an own step's panel", `${shots}settings-own-step.png`, { view: true });
      // The pick's change 4: a checked Ask me is gold (board 0.1: the user acts).
      const askMe = panel.getByRole("radiogroup", { name: "Who decides" }).getByRole("radio", { name: "Ask me" });
      await askMe.click();
      await expect(askMe).toHaveAttribute("aria-checked", "true");
      await askMe.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "an own step, Ask me", `${shots}settings-own-step-ask.png`, { view: true });
      // The pick's change 5: DELETE STEP in the danger tone, with its confirm.
      await panel.locator("[data-action=delete-own-step]").click();
      const confirm = page.locator("dialog[open]").last();
      await expect(confirm).toContainText("Delete step 7a Audit?");
      await calm(page);
      await checkAndSave(page, "Delete step's confirm", `${shots}settings-own-step-delete.png`, { view: true });
      await confirm.getByRole("button", { name: "Cancel" }).click();
      if (narrow) {
        await page.locator("dialog[data-part=step-sheet]").getByRole("button", { name: /Close/ }).first().click();
      }
      // The pick's change 1: after the plan, the types the point refuses are disabled, with their reason in words.
      await flows.locator('[data-part=your-step][data-point="after the plan"] button').click();
      const refused = narrow ? page.locator("dialog[data-part=step-sheet] [data-part=step-panel]") : flows.locator("[data-part=step-panel]");
      await expect(refused.getByRole("radio", { name: "Command" })).toBeDisabled();
      await expect(refused.locator("[data-part=type-reasons]")).toContainText("After the plan there is no worktree yet");
      await refused.locator("[data-part=type-reasons]").scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "a type the point refuses", `${shots}settings-own-step-refused.png`, { view: true });
      await refused.getByRole("button", { name: "Cancel" }).click();
      // A new step at a point: the types it allows, the rest disabled with their reason.
      await flows.locator('[data-part=your-step][data-point="after implement"] button').click();
      const editor = narrow ? page.locator("dialog[data-part=step-sheet] [data-part=step-panel]") : flows.locator("[data-part=step-panel]");
      await expect(editor).toHaveAttribute("data-own", "new");
      await editor.getByRole("radio", { name: "Command" }).click();
      await editor.getByRole("group", { name: "Name" }).getByRole("textbox").fill("Lint");
      await editor.getByRole("group", { name: "Command" }).getByRole("textbox").fill("npm run lint");
      await expect(editor.getByRole("button", { name: "Add step 7b" })).toBeVisible();
      await calm(page);
      await checkAndSave(page, "a new own step", `${shots}settings-own-step-new.png`, { view: true });
      await editor.getByRole("button", { name: "Cancel" }).click();

      // The full prompt of step 9: a page of the Flows tab, the frame read only around the text.
      if (narrow) {
        await flows.locator('[data-step-card="review"] [data-action=open-step]').click();
        await page.locator("dialog[data-part=step-sheet] [data-action=open-prompt]").click();
      } else {
        await flows.locator('[data-step-card="review"] [data-action=open-step]').click();
        await flows.locator("[data-part=step-panel] [data-action=open-prompt]").click();
      }
      const prompt = flows.locator("[data-part=prompt-editor]");
      await expect(prompt).toHaveAttribute("data-state", "read");
      await expect(prompt.locator("[data-part=prompt-crumb]")).toHaveText("Flows › Feature › 9 Review › Full prompt");
      await expect(prompt.locator("[data-part=this-repo]")).toHaveCSS("color", CYAN);
      // Ruling R6: Your instructions read only after the text, never inside it.
      await expect(prompt.getByRole("textbox", { name: "Your text" })).not.toHaveValue(/## Your instructions/);
      await expect(prompt.locator("[data-part=instructions-block]")).toContainText("Use the rules in docs/clean-code.md.");
      await calm(page);
      await checkAndSave(page, "the full prompt", `${shots}settings-prompt.png`, { view: true });
      // The pick's change 6: over 64 KiB the size line says Too large in the danger tone, and SAVE is disabled.
      await prompt.getByRole("textbox", { name: "Your text" }).fill("x".repeat(66 * 1024));
      await expect(prompt.locator("[data-part=prompt-size]")).toHaveAttribute("data-tone", "danger");
      await expect(prompt.getByRole("button", { name: "Save" })).toBeDisabled();
      await calm(page);
      await checkAndSave(page, "a full prompt too large", `${shots}settings-prompt-too-large.png`, { view: true });
      await prompt.getByRole("button", { name: "Cancel" }).click();
      // The pick's change 2: step 5's tabs, the planner's and the plan reviewer's.
      if (narrow) {
        await page.locator("dialog[data-part=step-sheet]").getByRole("button", { name: /Close/ }).first().click();
        await flows.locator('[data-step-card="plan"] [data-action=open-step]').click();
        await page.locator("dialog[data-part=step-sheet] [data-action=open-prompt]").click();
      } else {
        await flows.locator('[data-step-card="plan"] [data-action=open-step]').click();
        await flows.locator("[data-part=step-panel] [data-action=open-prompt]").click();
      }
      await expect(prompt.getByRole("tablist", { name: "Step 5's prompts" }).getByRole("tab")).toHaveText(["Planner", "Plan reviewer"]);
      await expect(prompt).toHaveAttribute("data-state", "read");
      await calm(page);
      await checkAndSave(page, "step 5's full prompts", `${shots}settings-prompt-plan.png`, { view: true });
      await prompt.getByRole("button", { name: "Cancel" }).click();
      if (narrow) {
        await page.locator("dialog[data-part=step-sheet]").getByRole("button", { name: /Close/ }).first().click();
      }
      // Ruling R5: a user flow's menu, Delete flow in the danger tone, refused while a label rule names the flow.
      await flows.locator('[data-flow-tab="f1"]').click();
      await flows.locator("[data-action=flow-menu]").click();
      await expect(flows.getByRole("button", { name: "Delete flow" })).toHaveCSS("color", "rgb(255, 90, 102)");
      await flows.getByRole("button", { name: "Delete flow" }).click();
      await expect(flows.locator("[data-part=delete-flow-refused]")).toHaveText("Docs only cannot be deleted: the label rule 'docs' names it. Change the rule first.");
      await scrollOn(dialog, true);
      await calm(page);
      await checkAndSave(page, "Delete flow refused", `${shots}settings-delete-flow-refused.png`, { view: true });
    });

    if (narrow) {
      test("a paired browser reads an own step and the full prompt (D17, the picks' phone)", async ({ page }) => {
        await openHud(page, FIXTURE, "remote");
        await setFlowReplies(page, "prompts");
        await openSettings(page, "repositories");
        const dialog = page.locator("[data-part=settings-dialog]");
        const section = dialog.locator("[data-part=repositories]");
        await section.locator('[data-repo-tab="acme/site"]').click();
        await section.getByRole("tab", { name: "Flows" }).click();
        const flows = section.locator('[data-repo="acme/site"] [data-repo-page=flows]');
        await expect(flows.locator('[data-part=your-step][data-point="after implement"]')).toHaveText("+ Your step · at the desktop");
        await flows.locator('[data-step-card="o1"] [data-action=open-step]').click();
        const sheet = page.locator("dialog[data-part=step-sheet]");
        await expect(sheet.locator("[data-part=own-lock]")).toHaveText("Type, name, command and point change at the desktop.");
        await expect(sheet.getByRole("button", { name: "Delete step" })).toHaveCount(0);
        await calm(page);
        await checkAndSave(page, "an own step on a paired browser", `${shots}settings-own-step-remote.png`, { view: true });
        await sheet.getByRole("button", { name: /Close/ }).first().click();
        await flows.locator('[data-step-card="review"] [data-action=open-step]').click();
        await sheet.locator("[data-action=open-prompt]").click();
        const prompt = flows.locator("[data-part=prompt-editor]");
        await expect(prompt).toHaveAttribute("data-state", "read");
        await expect(prompt.locator("[data-part=prompt-lock]")).toHaveText("Read only here. Edit the full prompt at the desktop.");
        await expect(prompt.getByRole("button", { name: "Save" })).toHaveCount(0);
        await expect(prompt.locator("[data-part=text-caption]")).toHaveText("Your text · read only here");
        await calm(page);
        await checkAndSave(page, "the full prompt on a paired browser", `${shots}settings-prompt-remote.png`, { view: true });
      });
    }

    test("My defaults reads as board 3.11's page: Flows, Permissions, Models", async ({ page, hud }) => {
      await openParity(page, hud, false);
      await openSettings(page, "myDefaults");
      const dialog = page.locator("[data-part=settings-dialog]");
      const mine = dialog.locator("[data-part=my-defaults]");
      await expect(mine.locator("[data-mine-page-tab]")).toHaveText(["Flows", "Permissions", "Models"]);
      for (const page_ of ["flows", "permissions", "models"] as const) {
        await mine.locator(`[data-mine-page-tab="${page_}"]`).click();
        await expect(mine.locator(`[data-mine-page="${page_}"]`)).toBeVisible();
        await calm(page);
        await scrollOn(dialog, true);
        await checkAndSave(page, `My defaults ${page_}`, `${shots}settings-my-defaults-${page_}.png`, { view: true });
      }
      await expect(mine.locator("[data-mine-page=models]").getByRole("group", { name: "Highest model" }).locator("[data-part=source]")).toHaveText("My default");
    });

    test("acme/site's Models tab: the bounds with their sources and the rater's model, set in Rate and ask (board 3.12)", async ({ page, hud }) => {
      await openParity(page, hud, false);
      await openSettings(page, "repositories");
      const dialog = page.locator("[data-part=settings-dialog]");
      const section = dialog.locator("[data-part=repositories]");
      await section.locator('[data-repo-tab="acme/site"]').click();
      await section.getByRole("tab", { name: "Models" }).click();
      const models = section.locator('[data-repo="acme/site"] [data-repo-page=models]');
      await expect(models.getByRole("group", { name: "Highest model" }).locator("[data-part=source]")).toHaveText("My default");
      await expect(models.locator("[data-part=rater-model]")).toContainText("Model for rating: sonnet, high.");
      await calm(page);
      await scrollOn(dialog, true);
      await checkAndSave(page, "Models tab", `${shots}settings-models.png`, { view: true });
    });
  });
}

/*
 * User-flow P2 Task 13 (boards 3.12, 3.11; options L2 A and P2-D A): Settings' rail in the four groups of board 3.12
 * (Workspace: Machines, Repositories; Running: Limits and usage; Access; App; the Skills section went in user-flow P4),
 * and acme/site's Permissions tab (the Mode, "Always allowed in acme/site" with "3 commands", each entry with its chip, a
 * proposed one with Tick, "+ Add"). The Review group left the Setup tab with the step-shaped rows in user-flow P4 (step
 * 9's panel in the Flows tab, Task 13). Each viewport saves `settings-rail.png` and `settings-permissions-<n>.png`.
 */
for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  test.describe(`Settings rail and Permissions of boards 3.12 and 3.11 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("the rail has the four groups of board 3.12, with Machines in place of Hosts", async ({ page, hud }) => {
      await openParity(page, hud, false);
      await page.getByTestId("settings").click();
      const dialog = page.locator("[data-part=settings-dialog]");
      await expect(dialog).toBeVisible();
      const nav = dialog.locator("[data-part=settings-nav]");
      await expect(nav).toBeVisible();
      await expect(nav.locator("ul")).toHaveCount(4);
      await expect(nav.locator("[data-action=open-section] [data-part=label]")).toHaveText(["Machines", "Repositories", "My defaults", "Limits and usage", "Remote HUD", "About", "Quit"]);
      expect((await nav.locator("ul").evaluateAll((lists) => lists.map((list) => list.getAttribute("aria-label") ?? document.getElementById(list.getAttribute("aria-labelledby") ?? "")?.textContent?.trim()))).map((word) => word?.toLowerCase())).toEqual(["workspace", "running", "access", "app"]);
      await calm(page);
      await checkAndSave(page, "settings rail", `${shots}settings-rail.png`, { view: true });
    });

    test("acme/site's Permissions tab lists the mode and the allowed commands with their chips", async ({ page, hud }) => {
      await openParity(page, hud, false);
      await openSettings(page, "repositories");
      const dialog = page.locator("[data-part=settings-dialog]");
      const section = dialog.locator("[data-part=repositories]");
      await section.locator('[data-repo-tab="acme/site"]').click();
      await section.getByRole("tab", { name: "Permissions" }).click();
      const panel = section.locator('[data-repo="acme/site"] [data-repo-page=permissions]');
      await expect(panel).toBeVisible();
      const mode = panel.getByRole("group", { name: "Mode" });
      await expect(mode.getByRole("radio")).toHaveText([/^(✓ )?Safe auto$/, /^(✓ )?Ask for every command$/]);
      await expect(mode.locator("[data-part=source]")).toHaveText("Default");
      await expect(panel.getByRole("group", { name: "Always allowed in acme/site" })).toBeVisible();
      await expect(panel.locator("[data-part=allow-count]")).toHaveText("4 commands · these run without a card");
      await expect(panel.locator("[data-entry] [data-part=entry-text]")).toHaveText(["pnpm install", "pnpm lint", "pnpm test …", "pnpm exec playwright test", "npx vitest run"]);
      // Ruling R7: a runner in an exact entry grants that one command (an old runner prefix's mark is PermissionsTab.test.tsx's).
      // Board 3.11: the commands My defaults' list holds read MY DEFAULT (D16, computed per entry).
      await expect(panel.locator("[data-entry] [data-part=source]")).toHaveText(["My default", "My default", "Set here", "Proposed · not ticked", "Set here"]);
      await expect(panel.getByRole("button", { name: "Remove npx vitest run" })).toBeVisible();
      await expect(panel.getByRole("button", { name: "Tick pnpm exec playwright test" })).toBeVisible();
      await expect(panel.getByRole("textbox", { name: "Add a command" })).toBeVisible();
      await expect(panel.locator("[data-entry] [data-part=source][data-source='set here']").first()).toHaveCSS("color", GOLD);
      await calm(page);
      await scrollOn(dialog, true);
      for (let screenful = 1; screenful <= 4; screenful += 1) {
        await checkAndSave(page, `Permissions tab ${screenful}`, `${shots}settings-permissions-${screenful}.png`, { view: true });
        if (!(await scrollOn(dialog, false))) {
          break;
        }
      }
    });
  });
}

/*
 * User-flow P2 Task 15 (boards 0.1 and 5.13; Decisions D3, D1 of the plain words): the phone cell's second word, and the
 * ceiling and window cards. A cell's second word shows on every size: whole on a desktop, one size smaller than the
 * word on a phone with a long one in its short form, R21 (#33's NO FREE MACHINE reads "NO MACHINE" there; #34's USAGE,
 * board 0.1's word since Ruling R43, is short already; issue #35: BATCH FULL went with the batch's own agents at once). The
 * ceiling card (#37) is "Stronger model?", the window card (#38) "Usage" with its bar of the week and
 * its reset time under it; both gold questions. Each viewport saves `cell-held-no-free-machine-acme-demo-33.png`,
 * `cell-held-usage-acme-demo-34.png`, `stronger-model.png` and `usage.png`.
 */
const LONG_SUB_WORDS = {
  "acme-demo-33": ["NO FREE MACHINE", "NO MACHINE", "held-no-free-machine"],
  "acme-demo-34": ["USAGE", "USAGE", "held-usage"],
  // Issue #30: a blocked Item that only waits is HELD with the reason, not BLOCKED: #128's review round waits for a
  // place on this machine (its Worker failed into the round), #129's open work is another person's.
  "acme-demo-128": ["NO FREE MACHINE", "NO MACHINE", "held-blocked-no-free-machine"],
  "acme-demo-129": ["OTHER PERSON", "PERSON", "held-other-person"],
} as const;

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  test.describe(`the phone sub-words and the plain-word cards of boards 0.1 and 5.13 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("a long sub-word reads whole on a desktop and in its short form on a phone", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      for (const [id, [whole, first, name]] of Object.entries(LONG_SUB_WORDS)) {
        const hex = page.getByTestId(`hex-${id}`);
        const cell = page.locator(".cell", { has: hex });
        await expect(cell).toHaveAttribute("data-word", "HELD");
        await expect(cell).toHaveAttribute("data-sub", whole);
        // Its accessible name keeps the whole word on both.
        await expect(hex).toHaveAttribute("aria-label", new RegExp(`^HELD · ${whole}, ${id}, `));
        await expect(cell.locator("[data-part=sub]")).toHaveText(narrow ? first : whole, { useInnerText: true });
        await expect(cell.locator("[data-part=sub]")).toHaveCSS("font-size", "12px");
        if (narrow) {
          await expect(cell.locator(".word")).toHaveCSS("font-size", "14px");
          // Three lines in the hex: the word, the second word, the number.
          expect(await hex.evaluate((element) => (element as HTMLElement).innerText.split("\n"))).toEqual(["HELD", first, id.split("-").at(-1)]);
          // The short form stays on one line, inside the hex.
          const [subBox, hexBox] = await Promise.all([cell.locator("[data-part=sub]").boundingBox(), hex.boundingBox()]);
          expect(subBox!.height, "the sub-word on one line").toBeLessThanOrEqual(16);
          expect(subBox!.x).toBeGreaterThanOrEqual(hexBox!.x);
          expect(subBox!.x + subBox!.width).toBeLessThanOrEqual(hexBox!.x + hexBox!.width);
        }
        await cell.scrollIntoViewIfNeeded();
        await calm(page);
        await checkAndSave(page, `cell ${id}`, `${shots}cell-${name}-${id}.png`, { part: cell });
      }
    });

    test("the ceiling card is Stronger model? and the window card Usage with its bar", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      const ceiling = page.getByTestId("question-ceiling-acme-demo-37-1");
      let grew = await showCardOf(page, "acme-demo-37", "ceiling-acme-demo-37-1");
      // The head: "STRONGER MODEL?" in the place of QUESTION, naming its Item as the plan card does, with no count (D13 U4 B).
      await expect(ceiling).toContainText(/^STRONGER MODEL\? · #37 · acme\/demo/);
      await expect(ceiling).not.toContainText("QUESTION");
      await expect(ceiling.getByRole("heading")).toHaveText("#37 stopped on opus: the migration conflicts with #29. Try once on fable?");
      await expect(ceiling.getByRole("radio")).toHaveText(["ALeave it blockedRECOMMENDED", "BTry once on fable"]);
      await expect(ceiling).toContainText('No agent goes above the highest model without your Yes. "Try once" is for this Item only.');
      await expect(ceiling.getByRole("meter")).toHaveCount(0);
      await expect(ceiling).toHaveCSS("border-top-color", GOLD);
      await checkAndSave(page, "stronger model card", `${shots}stronger-model.png`, { part: ceiling });
      if (grew > 0) {
        await page.setViewportSize({ width: viewport.width, height: viewport.height });
      }

      const usage = page.getByTestId("question-usage-acme-demo-38-1");
      grew = await showCardOf(page, "acme-demo-38", "usage-acme-demo-38-1");
      await expect(usage).toContainText(/^USAGE · #38 · acme\/demo/);
      await expect(usage.getByRole("heading")).toHaveText("The week is at 85 %. Start #38 on opus anyway?");
      await expect(usage.locator("[data-action=answer]")).toHaveText(["AYes", "BNo, wait for the reset"]);
      // P2's gap, folded into P3 (Task 17): the Usage card keeps its free answer, as every Question does (spec §5.5).
      await expect(usage.getByLabel("Free answer")).toHaveCount(1);
      const meter = usage.getByRole("meter", { name: "7 days" });
      await expect(meter).toHaveText("7 days85 %");
      await expect(meter).toHaveAttribute("aria-valuenow", "85");
      // The bar: 6px high, its gold fill 85 % of the track; the reset time under it.
      const bar = await meter.locator("[data-part=track]").evaluate((track) => {
        const fill = track.firstElementChild!.getBoundingClientRect();
        return { height: track.getBoundingClientRect().height, share: Math.round((fill.width / track.getBoundingClientRect().width) * 100), fill: getComputedStyle(track.firstElementChild!).backgroundColor };
      });
      expect(bar).toEqual({ height: 6, share: 85, fill: GOLD });
      const [barBox, resets] = await Promise.all([meter.boundingBox(), usage.getByText("resets Wed 07:36").boundingBox()]);
      expect(resets!.y, "the reset time under the bar").toBeGreaterThanOrEqual(barBox!.y + barBox!.height);
      await expect(usage).toHaveCSS("border-top-color", GOLD);
      await checkAndSave(page, "usage card", `${shots}usage.png`, { part: usage });
      if (grew > 0) {
        await page.setViewportSize({ width: viewport.width, height: viewport.height });
      }
    });
  });
}

/** Brings the card of `id` whole into view with its Item `item` selected; returns how many px the window grew. */
async function showCardOf(page: Page, item: string, id: string): Promise<number> {
  await page.getByTestId(`hex-${item}`).click();
  return showCard(page, id);
}

/** The batch chips of the parity state, in the order the batches began (board 5.1, D4; D9: the done list's is green). */
const PARITY_CHIPS = ["All", "fixes list · 2/2 · done", "iteration 12 · 1/28", "epic #40 · 0/9", "loose · 3"];

/** The same chips' words on a phone (board 5.1's phone: no counts, an iteration as "iter <n>"). */
const PARITY_SHORT_CHIPS = ["All", "fixes list · done", "iter 12", "epic #40", "loose"];

/** A rating Question about Item `item` (issue #13), asked at `askedAt`. */
function ratingQuestion(item: string, question: string, askedAt: string): Record<string, unknown> {
  return { kind: "choice", item, question, recommended: "Yes", evidence: "", why: "The issue says so.", options: ["Yes", "No"], draft: null, askedAt };
}

/** Issue #13: four rating Questions of three Items not started, #110 and #122 of the iteration, #102 of the epic. */
const FOCUS_QUESTIONS = {
  "acme-demo-110-1": ratingQuestion("acme-demo-110", "Archive orders older than a year?", "2026-10-28T09:30:00Z"),
  "acme-demo-110-2": ratingQuestion("acme-demo-110", "Keep the archived orders searchable?", "2026-10-28T09:31:00Z"),
  "acme-demo-122-1": ratingQuestion("acme-demo-122", "Show the status as a word?", "2026-10-28T09:32:00Z"),
  "acme-demo-102-1": ratingQuestion("acme-demo-102", "Export the visible rows only?", "2026-10-28T09:33:00Z"),
};

/** The epic's Items (`fixtures/build.mjs`): the chip `epic #40` shows only these. */
const EPIC_ITEMS = ["acme-demo-12", "acme-demo-21", "acme-demo-102", "acme-demo-105", "acme-demo-114", "acme-demo-115", "acme-demo-116", "acme-demo-118", "acme-demo-206"];

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  // User-flow P3 Task 12: boards 5.1, 0.1, 7.6 and the options P3-A (A) and P3-D (A).
  test.describe(`the batch chips, the batch marks and the new cells of boards 5.1, 0.1 and 7.6 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("the chips show each batch and the loose Items, and a chip filters the hive", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      const chips = page.getByRole("radiogroup", { name: "Show" });
      // Each chip's name is its whole words; a phone shows its short words, on one line.
      const radios = chips.getByRole("radio");
      expect(await radios.evaluateAll((all) => all.map((radio) => radio.getAttribute("aria-label") ?? radio.textContent))).toEqual(PARITY_CHIPS);
      const shownWords = await radios.evaluateAll((all) => all.map((radio) => (radio as HTMLElement).innerText.toLowerCase()));
      expect(shownWords).toEqual((narrow ? PARITY_SHORT_CHIPS : PARITY_CHIPS).map((words) => words.toLowerCase()));
      if (narrow) {
        // Board 5.1's phone: no caption; each chip on one line (five chips need two rows at 390px).
        const caption = await page.getByText("Show", { exact: true }).evaluate((label) => Math.round(label.parentElement!.getBoundingClientRect().width));
        expect(caption, "the caption for assistive technology only").toBeLessThanOrEqual(1);
        for (const box of await radios.evaluateAll((all) => all.map((radio) => Math.round(radio.getBoundingClientRect().height)))) {
          expect(box, "a chip on one line").toBeLessThanOrEqual(44);
        }
      }
      await expect(chips.getByRole("radio", { name: "All" })).toHaveAttribute("aria-checked", "true");
      // Checked: the accent fill; the done batch's chip green with its word (D9).
      await expect(chips.getByRole("radio", { name: "All" })).toHaveCSS("background-color", CYAN);
      const done = chips.getByRole("radio", { name: "fixes list · 2/2 · done" });
      await expect(done).toHaveCSS("color", GREEN);
      await expect(done).toHaveCSS("border-top-color", GREEN);
      await calm(page);
      await checkAndSave(page, "batch chips", `${shots}batch-chips.png`, { part: chips });
      if (!narrow) {
        // Board 5.1: the chips' row over the three columns, under the header, on one line.
        const [row, hive, header] = await Promise.all([chips.boundingBox(), page.getByTestId("hive").boundingBox(), page.locator("[data-part=actions]").boundingBox()]);
        expect(row!.y, "under the header").toBeGreaterThanOrEqual(header!.y + header!.height);
        expect(row!.y + row!.height, "over the hive").toBeLessThanOrEqual(hive!.y);
        expect(row!.height, "one line").toBeLessThanOrEqual(40);
        await checkAndSave(page, "main with chips", `${shots}main-chips.png`);
      }

      await chips.getByRole("radio", { name: "epic #40 · 0/9" }).click();
      // The Items' cells: a phone's TODO and MERGED folds are cells too, with no Item.
      const shown = page.locator(".hive-field .cell[data-word]:has([data-action=select])");
      await expect(shown).toHaveCount(EPIC_ITEMS.length);
      for (const id of EPIC_ITEMS) {
        await expect(page.getByTestId(`hex-${id}`), id).toHaveCount(1);
      }
      await expect(page.locator("[data-part=hive-label] p")).toContainText(`Hive · ${EPIC_ITEMS.length} items`);
      if (!narrow) {
        // Each cell carries its batch's mark under the number (D4).
        await expect(shown.locator("[data-part=mark]")).toHaveText(EPIC_ITEMS.map(() => "E40"));
      }
      await calm(page);
      const hive = page.getByTestId("hive");
      await checkAndSave(page, "the epic's hive", `${shots}hive-epic.png`, { part: hive });

      await chips.getByRole("radio", { name: "loose · 3" }).click();
      await expect(shown).toHaveCount(3);
      if (!narrow) {
        await expect(shown.locator("[data-part=mark]")).toHaveText(["LOOSE", "LOOSE", "LOOSE"]);
      }
      await chips.getByRole("radio", { name: "All" }).click();
      await expect(shown).toHaveCount(ITEMS.length);
    });

    // Issue #13: the rating Questions wait in one focus queue, one card at a time, and the chip filters them as the hive.
    test("the focus queue: one rating card, its count and Skip for now; a chip filters the questions and the reactor", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "apply", { questions: FOCUS_QUESTIONS });
      // The plain loose Item selected: the queue's head shows, about another Item.
      await page.getByTestId(`hex-${PLAIN_ITEM}`).click();
      const head = page.getByTestId("question-acme-demo-110-1");
      await expect(head).toBeVisible();
      await expect(head.locator("> div").first()).toContainText("QUESTION 1 of 4 · 3 Items");
      // Board 0.1: a question is the user's to act on, gold.
      await expect(head).toHaveCSS("border-top-color", GOLD);
      for (const queued of ["acme-demo-110-2", "acme-demo-122-1", "acme-demo-102-1"]) {
        await expect(page.getByTestId(`question-${queued}`), queued).toHaveCount(0);
      }
      const skip = head.getByRole("button", { name: "Skip for now" });
      await expect(skip).toBeVisible();
      await showCard(page, "acme-demo-110-1");
      await calm(page);
      await checkAndSave(page, "the focus queue's card", `${shots}focus-queue.png`, { part: head });
      await checkAndSave(page, "the focus queue in the HUD", `${shots}focus-queue-main.png`, { view: true });
      await skip.click();
      await expect(page.getByTestId("question-acme-demo-110-2").locator("> div").first()).toContainText("QUESTION 1 of 4 · 3 Items");

      // The epic's chip: its one rating card alone; no card, row or count of the iteration's Items.
      await page.getByRole("radiogroup", { name: "Show" }).getByRole("radio", { name: "epic #40 · 0/9" }).click();
      await expect(page.getByTestId("question-acme-demo-102-1")).toBeVisible();
      await expect(page.getByTestId("question-acme-demo-110-2")).toHaveCount(0);
      await expect(page.getByTestId("question-acme-demo-110-1")).toHaveCount(0);
      if (narrow) {
        const rows = page.locator("[data-part=needs-you] [data-action=open-ask]");
        await expect(rows.filter({ hasText: "#110" })).toHaveCount(0);
      } else {
        // "Open questions on" names the epic's Items only.
        const named = await page.locator("[data-part=question] [data-action=select]").evaluateAll((all) => all.map((each) => each.getAttribute("data-item")));
        expect(named.length).toBeGreaterThan(0);
        expect(named.filter((item) => !EPIC_ITEMS.includes(item ?? ""))).toEqual([]);
      }
      await calm(page);
      await checkAndSave(page, "the epic's questions", `${shots}focus-queue-epic.png`, { view: true });
    });

    test("MACHINE DOWN · STARTING: a start sent to a machine that went down (D7)", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      const hex = page.getByTestId("hex-acme-demo-125");
      const cell = page.locator(".cell", { has: hex });
      await expect(cell).toHaveAttribute("data-word", "MACHINE DOWN");
      await expect(cell).toHaveAttribute("data-sub", "STARTING");
      await expect(cell).toHaveAttribute("data-group", "problem");
      await expect(cell.locator(".cell-ring")).toHaveCSS("stroke-dasharray", "6px, 4px");
      await expect(cell.locator(".word")).toHaveCSS("color", RED);
      // #112's agent ran: MACHINE DOWN with no second word.
      await expect(page.locator(".cell", { has: page.getByTestId("hex-acme-demo-112") })).not.toHaveAttribute("data-sub");
      if (!narrow) {
        await expect(cell.locator("[data-part=mark]")).toHaveText("LOOSE");
      }
      await cell.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "MACHINE DOWN · STARTING", `${shots}cell-down-starting.png`, { part: cell });
    });

    // Ruling R48 (board 4.5): a TODO cell whose rating the engine sent and has not answered says RATING…
    // (`itemViews[id].ratingInFlight`); once the answer lands it says RATED.
    test("TODO · RATING… while the engine's rating runs (board 4.5)", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "apply", { items: { [PLAIN_ITEM]: { tier: { __delete__: true } } } });
      await devHook(page, "setRatingsInFlight", [PLAIN_ITEM]);
      const cell = page.locator(".cell", { has: page.getByTestId(`hex-${PLAIN_ITEM}`) });
      await expect(cell).toHaveAttribute("data-word", "TODO");
      await expect(cell).toHaveAttribute("data-sub", "RATING…");
      await expect(cell).toHaveAttribute("data-group", "waits");
      await cell.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "TODO · RATING…", `${shots}cell-rating.png`, { part: cell });
      // The rating landed: its Tier, and the engine says no rating runs.
      await devHook(page, "apply", { items: { [PLAIN_ITEM]: { tier: "c2/high" } } });
      await devHook(page, "setRatingsInFlight", []);
      await expect(cell).toHaveAttribute("data-sub", "RATED");
    });

    // Parity M6 (Ruling R48, board 4.5): a TODO cell whose rating came back says RATED, and its panel the one line of
    // size, risk, the proposed flow, the model and the machine.
    test("TODO · RATED and the Item panel's line after the rating (board 4.5)", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "apply", {
        items: {
          [PLAIN_ITEM]: {
            rating: { tier: "c2/high", signals: { size: "one", clarity: "exact", novelty: "extend", risk: "none", tests: "present" } },
            startOn: { tier: null, host: "WSL Ubuntu" },
          },
        },
      });
      const hex = page.getByTestId(`hex-${PLAIN_ITEM}`);
      const cell = page.locator(".cell", { has: hex });
      await expect(cell).toHaveAttribute("data-word", "TODO");
      await expect(cell).toHaveAttribute("data-sub", "RATED");
      await expect(cell).toHaveAttribute("data-group", "waits");
      await cell.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "TODO · RATED", `${shots}cell-rated.png`, { part: cell });
      await hex.click();
      const panel = page.locator("[data-part=tldr]").getByRole("region");
      await expect(panel.locator("[data-part=rating-line]")).toHaveText("size small · risk low · flow Feature (proposed) · model sonnet · machine WSL Ubuntu");
      await expect(panel.locator("[data-part=item-chips] [data-part=batch]")).toHaveText("loose");
      await panel.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "the Item panel after the rating", `${shots}panel-rated.png`, { part: panel });
    });

    test("HELD · PAUSED: while paused a waiting cell is held, hatched (D6)", async ({ page, hud }) => {
      await hud.open("paused");
      const held = page.locator(".hive-field .cell[data-word=HELD][data-sub=PAUSED]");
      await expect(held.first()).toBeVisible();
      // Every TODO cell is held (a phone's TODO fold is gone with them). The cell rules' tests pin that an agent at
      // work, an ask, a PR and the done words keep theirs (`cell.test.ts`).
      await expect(page.locator(".hive-field .cell[data-word=TODO]")).toHaveCount(0);
      const first = held.first();
      await expect(first.locator(".cell-hatch")).toHaveCount(1);
      await expect(first.locator(".cell-ring")).toHaveCSS("stroke", SLATE);
      await expect(first.locator("[data-part=sub]")).toHaveText("PAUSED");
      await first.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "HELD · PAUSED", `${shots}cell-held-paused.png`, { part: first });
      const hive = page.getByTestId("hive");
      await checkAndSave(page, "the paused hive", `${shots}hive-paused.png`, { part: hive });
    });

    if (narrow) {
      // Board 7.6 (Ruling R9): a phone's hive is folded under its head, which carries the usage line (D10).
      test("the phone's folded hive head carries the usage line", async ({ page, hud }) => {
        await hud.open(FIXTURE, { hiveFolded: true });
        await devHook(page, "setHosts", HOSTS);
        const head = page.locator("[data-part=hive-label]");
        await expect(head.locator("p")).toHaveText(`Hive · ${ITEMS.length} items · 5h 64% · 7d 38%`);
        // One line, its toggle beside it in the caption's look (board 7.6: "OPEN ▾").
        const lineHeight = await head.locator("p").evaluate((element) => Math.round(element.getBoundingClientRect().height));
        expect(lineHeight, "the head on one line").toBeLessThanOrEqual(20);
        await expect(head.locator("[data-action=toggle-hive] > span")).toHaveCSS("text-transform", "uppercase");
        // The peek row: the six most urgent cells, their numbers only, in the hive's order.
        const peek = page.locator("[data-part=hive-peek] [data-action=select]");
        await expect(peek).toHaveCount(6);
        await expect(peek).toHaveText(["#15", "#16", "#17", "#18", "#31", "#32"]);
        await checkAndSave(page, "the peek row", `${shots}hive-peek.png`, { part: page.locator("[data-part=hive-peek]") });
        // One home on a phone: the reactor shows no usage line.
        await expect(page.locator("[data-part=usage]")).toBeHidden();
        const toggle = head.locator("[data-action=toggle-hive]");
        await expect(toggle).toHaveText("Open ▾");
        await expect(toggle).toHaveAttribute("aria-expanded", "false");
        await expect(page.getByTestId("hive")).toBeHidden();
        await head.scrollIntoViewIfNeeded();
        await calm(page);
        await checkAndSave(page, "the folded hive head", `${shots}hive-head.png`, { part: head });
        await page.evaluate(() => window.scrollTo(0, 0));
        // D17 U1 A (board 7.6): Needs you and the open card first; no reactor and no Item panel before the queue.
        const firstCard = page.locator("[data-part=question] > article").first();
        const top = async (locator: Locator) => (await locator.boundingBox())!.y;
        expect(await top(firstCard), "the first card before the reactor").toBeLessThan(await top(page.locator(".reactor")));
        expect(await top(firstCard), "the first card before the Item panel").toBeLessThan(await top(page.locator("[data-part=tldr]")));
        // User-flow P6 Task 13 (board 7.6): the Needs you list first, on the first screen, one row per open card, then
        // the open card (with this fixture's many cards, below the first screen).
        const needsYou = page.locator("[data-part=needs-you]");
        expect(await top(needsYou), "Needs you on the first screen").toBeLessThan(viewport.height);
        expect(await top(needsYou), "Needs you before the first card").toBeLessThan(await top(firstCard));
        await expect(needsYou.locator("[data-action=open-ask]")).toHaveCount(CARDS.length);
        await checkAndSave(page, "the Needs you list", `${shots}needs-you.png`, { part: needsYou });
        await checkAndSave(page, "the phone with its hive folded", `${shots}main-hive-folded.png`);
        await toggle.click();
        await expect(toggle).toHaveText("Fold ▴");
        await expect(page.getByTestId("hive")).toBeVisible();
        await calm(page);
        await checkAndSave(page, "the open hive", `${shots}main-hive-open.png`);
      });
    } else {
      // User-flow P6 Task 13: board 7.6's Needs you list and its line on what a phone may do are a phone's; a desktop's
      // column keeps its line of the other Items' open Questions.
      test("the desktop shows no Needs you list", async ({ page, hud }) => {
        await openParity(page, hud, narrow);
        await expect(page.locator("[data-part=needs-you]")).toBeHidden();
        await expect(page.locator("[data-part=may]")).toHaveCount(0);
        await expect(page.getByText("Open questions on")).toBeVisible();
        await checkAndSave(page, "the desktop's question column", `${shots}question-column.png`, { part: page.locator("[data-part=question]") });
      });
    }
  });
}

/** acme/demo's open issues as board 4.1's Pick issues lists them, each assigned to the user. */
const DEMO_ISSUES = [
  { ref: "acme/demo#102", title: "Add CSV export", labels: ["export"], assignee: "me", mine: true },
  { ref: "acme/demo#104", title: "Date format in exports", labels: [], assignee: "me", mine: true },
  { ref: "acme/demo#108", title: "Fix total rounding", labels: ["bug"], assignee: "me", mine: true },
  { ref: "acme/demo#109", title: "Search orders by date", labels: [], assignee: "me", mine: true },
];

/** Board 4.2's draft, of a request Describe sent for acme/demo. */
const DRAFT_ID = "1793353560000-request-a1-draft";
const DRAFT = {
  kind: "draft",
  item: null,
  request: "1793353560000-request-a1",
  repo: "acme/demo",
  title: "Add CSV export to the orders list",
  body: "The orders list has no way to export its rows. Add an Export button that downloads the visible rows as a CSV file.",
  doneWhen: ["The file has the rows that the filter shows.", "A list with 0 rows gives a file with headers only."],
  askedAt: "2026-10-30T09:59:00.000Z",
};

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  // User-flow P3 Task 13: boards 4.1 and 4.2 and D12 (the draft card); P4 Task 16 lifted D11: each row's flow chip with ▾.
  test.describe(`Add work and the issue draft of boards 4.1 and 4.2 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("Add work's three tabs: the understood rows with a connect row, the picked issues, the words", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "setIssues", { "acme/demo": DEMO_ISSUES });
      await page.getByTestId("add-work").click();
      const dialog = page.locator("[data-part=add-dialog]");
      await expect(dialog).toHaveJSProperty("open", true);
      await expect(dialog.getByRole("heading")).toHaveText("Add work");
      const tabs = dialog.getByRole("tab");
      await expect(tabs).toHaveText(["Paste links", "Pick issues", "Describe"]);
      // The tabs' line look: the selected one in the accent over its rule.
      await expect(tabs.first()).toHaveCSS("color", CYAN);
      await expect(tabs.first()).toHaveCSS("border-bottom-color", CYAN);

      // Paste links: board 4.1's two links, and a repository that is not connected (its FAILS).
      await dialog.getByRole("textbox", { name: "Links or references, one per line" }).fill("https://github.com/acme/demo/issues/102\nacme/api#31\nacme/other#4");
      const rows = dialog.getByRole("list", { name: "Jarvis understood" }).getByRole("listitem");
      await expect(rows).toHaveCount(3);
      await expect(rows.nth(2)).toHaveText("?needs youConnect acme/other?Connect");
      // Board 4.1: each issue row's flow chip with ▾, in the accent; #31 picked Quick fix, as the board draws it.
      const chip102 = dialog.getByRole("combobox", { name: "Flow for #102" });
      await expect(chip102).toHaveValue("feature");
      await expect(chip102).toHaveCSS("color", CYAN);
      await dialog.getByRole("combobox", { name: "Flow for #31" }).selectOption("quick-fix");
      await expect(rows.nth(0)).toContainText("proposed");
      await expect(rows.nth(1)).not.toContainText("proposed");
      await expect(dialog.getByRole("list", { name: "Jarvis understood" })).toContainText("▾");
      await expect(rows.nth(0).locator("[aria-hidden=true]").first()).toHaveCSS("color", GREEN);
      await expect(rows.nth(2).locator("[aria-hidden=true]").first()).toHaveCSS("color", GOLD);
      await expect(dialog.getByText("Each Item is rated next. Nothing starts without your Yes.")).toBeVisible();
      // Parity M1 (board 4.1): one joined switch, the chosen segment filled in cyan with its ✓, both on one row.
      const afterRating = dialog.getByRole("radiogroup", { name: "After rating" }).getByRole("radio");
      await expect(afterRating).toHaveText(["Start after rating ✓", "Hold for my Yes"]);
      await expect(afterRating.first()).toHaveCSS("background-color", CYAN);
      expect((await afterRating.nth(1).boundingBox())!.y, "the switch on one row").toBeCloseTo((await afterRating.first().boundingBox())!.y, 0);
      // Parity M4: no resize grip on Paste links; U8: the repository a muted tag in capitals.
      await expect(dialog.getByRole("textbox", { name: "Links or references, one per line" })).toHaveCSS("resize", "none");
      await expect(rows.nth(0).getByText("acme/demo")).toHaveCSS("text-transform", "uppercase");
      await expect(dialog.getByRole("button", { name: "Add 2" })).toBeEnabled();
      await calm(page);
      await checkAndSave(page, "Add work, Paste links", `${shots}add-work-links.png`, { part: dialog });

      // Pick issues: acme/demo's open issues assigned to the user, two ticked.
      await tabs.nth(1).click();
      await expect(dialog.getByRole("combobox", { name: "Repository" })).toHaveValue("acme/api");
      await dialog.getByRole("combobox", { name: "Repository" }).selectOption("acme/demo");
      const issues = dialog.getByRole("list", { name: "Open issues" }).getByRole("listitem");
      await expect(issues).toHaveText(["#102 Add CSV export", "#104 Date format in exports", "#108 Fix total rounding", "#109 Search orders by date"]);
      for (const name of ["#102 Add CSV export", "#104 Date format in exports"]) {
        await dialog.getByRole("checkbox", { name }).check();
      }
      await expect(dialog.getByRole("button", { name: "Add 2" })).toBeEnabled();
      await calm(page);
      await checkAndSave(page, "Add work, Pick issues", `${shots}add-work-pick.png`, { part: dialog });

      // Describe: the words, the repository, and board 4.1's row of flows, Feature first and chosen.
      await tabs.nth(2).click();
      await dialog.getByRole("textbox", { name: "Describe the work" }).fill("The orders list has no export. Add an Export button that downloads the visible rows as a CSV file.");
      const flows = dialog.getByRole("radiogroup", { name: "Flow" }).getByRole("radio");
      await expect(flows).toHaveText(["Feature ✓", "Quick fix", "Quick task", "Research", "Brainstorm"]);
      await expect(flows.first()).toHaveCSS("background-color", CYAN);
      await calm(page);
      await checkAndSave(page, "Add work, Describe", `${shots}add-work-describe.png`, { part: dialog });
    });

    test("the issue draft: a gold question card with Title, What, Done when, Edit, Create and continue", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "apply", { questions: { [DRAFT_ID]: DRAFT } });
      const card = page.getByTestId(`question-${DRAFT_ID}`);
      await expect(card).toBeVisible();
      await expect(card.locator("> div").first()).toHaveText("New issue in acme/demo · draftfrom your words");
      await expect(card.locator("> div").first()).toHaveCSS("color", GOLD);
      await expect(card).toHaveCSS("border-top-color", GOLD);
      await expect(card.getByRole("heading")).toHaveText(DRAFT.title);
      await expect(card.getByRole("listitem")).toHaveText(DRAFT.doneWhen);
      await expect(card.getByRole("button")).toHaveText(["Edit", "Create and continue", "Continue without an issue"]);
      await card.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "the issue draft", `${shots}card-draft.png`, { part: card });
      // Parity M3: on a phone each button's words keep one line.
      await expectOneLine(card.getByRole("button", { name: "Create and continue" }));
      await card.getByRole("button", { name: "Edit" }).click();
      await expect(card.getByRole("textbox", { name: "Title" })).toHaveValue(DRAFT.title);
      // Parity M2 (board 4.2): the Title field alone, no heading over it; no resize grip on What and Done when (M4).
      await expect(card.getByRole("heading")).toHaveCount(0);
      for (const name of ["What", "Done when, one per line"]) {
        await expect(card.getByRole("textbox", { name })).toHaveCSS("resize", "none");
      }
      // Edit brings the card's end into view (its fields push it down): Done, Create and continue and the link all show
      // inside what the right column shows, clear of its bottom fade. The panel and the cards scroll as one column, so the
      // column shows the card's end; the shot is what the column shows of the card.
      await calm(page);
      const shown = narrow ? { y: 0, height: viewport.height } : (await page.locator("[data-part=right-column]").boundingBox())!;
      const fade = page.locator("[data-part=right-column] + [data-part=scroll-fade]");
      const fadeShows = !narrow && (await fade.evaluate((element) => getComputedStyle(element).display !== "none" && Number(getComputedStyle(element).opacity) > 0));
      const clearTo = fadeShows ? (await fade.boundingBox())!.y : shown.y + shown.height;
      for (const name of ["Done", "Create and continue", "Continue without an issue"]) {
        const button = (await card.getByRole("button", { name }).boundingBox())!;
        expect(button.y, `${name} below the column's top`).toBeGreaterThanOrEqual(shown.y - 1);
        // A fraction of a pixel of the page's layout is no cover.
        expect(button.y + button.height, `${name} clear of the fade`).toBeLessThanOrEqual(clearTo + 1);
      }
      const box = (await card.boundingBox())!;
      const top = Math.max(box.y, shown.y);
      const bottom = Math.min(box.y + box.height, shown.y + shown.height);
      // The sweep's checks on the window, then the picture: the part of the card the column shows.
      await checkAndSave(page, "the issue draft, editing", `${shots}card-draft-edit.png`, { view: true });
      await page.screenshot({ path: `${shots}card-draft-edit.png`, clip: { x: box.x, y: top, width: box.width, height: bottom - top } });
    });
  });
}

/** acme/demo's epic #40 with its nine sub-issues, and two open issues with the label `bug` (board 4.3, D13). */
const EPIC_ISSUES = [
  { ref: "acme/demo#40", title: "Orders export", labels: ["epic"], assignee: "me", mine: true, subIssues: [41, 42, 43, 44, 45, 46, 47, 48, 49].map((n) => `acme/demo#${n}`) },
  { ref: "acme/demo#108", title: "Fix total rounding", labels: ["bug"], assignee: "me", mine: true },
  { ref: "acme/demo#110", title: "Fix the date picker", labels: ["bug"], assignee: null },
];

/** The board acme/6 at iteration 12 with 6 Items, and its saved view 3 with 4. */
const BOARDS = { "acme/6": { iteration: 12, items: 6, views: { "3": 4 } } };

/** Each source card of board 4.3, a line for its field, and what Jarvis understood of it (the fake engine's preview). */
/** The Review desk's Reviews batch `b7` (board R.1): the open PRs that request the user's review. */
const REVIEWS_BATCH = {
  ...state.workspace.batches["b2"]!,
  id: "b7",
  name: "Reviews",
  mark: "R",
  source: { type: "reviews" },
  repos: ["acme/api", "acme/web-app", "acme/engine-core", "acme/docs-site"],
  beganAt: Date.parse("2026-10-30T09:58:00.000Z"),
};

/** Board R.1's search: 27 open PRs in four repositories, its first five named, and two drafts. */
const REVIEW_REQUESTS = [
  { repo: "acme/api", number: 482, title: "Bump spring-boot from 3.4 to 3.5", author: "dependabot[bot]" },
  { repo: "acme/web-app", number: 415, title: "Bump vite from 7.1 to 7.2", author: "dependabot[bot]" },
  { repo: "acme/api", number: 9, title: "Try the new parser", author: "teammate-a", draft: true },
  { repo: "acme/engine-core", number: 324, title: "Add a timeout to the example runner", author: "teammate-a" },
  { repo: "acme/docs-site", number: 88, title: "Fix two broken links in the setup guide", author: "teammate-b" },
  { repo: "acme/api", number: 497, title: "Validate the import header", author: "teammate-a" },
  { repo: "acme/web-app", number: 7, title: "Sketch the new page", author: "teammate-b", draft: true },
  ...Array.from({ length: 22 }, (_, k) => ({ repo: ["acme/api", "acme/web-app", "acme/engine-core", "acme/docs-site"][k % 4]!, number: 600 + k, title: `Change ${600 + k}`, author: "teammate-a" })),
];

const SOURCES = [
  { kind: "iteration", card: "My iteration", field: "Board", line: "acme/6", understood: "iteration 12 · 6 Items", name: "my iteration" },
  { kind: "epic", card: "Epic, start to end", field: "Epic", line: "acme/demo#40", understood: "epic #40 · 9 sub-issues in acme/demo", name: "epic #40" },
  { kind: "label", card: "Label or milestone", field: "Label or milestone", line: "label:bug in acme/demo", understood: "label bug · 2 open issues", name: "label bug" },
  { kind: "view", card: "Board view", field: "Board view", line: "acme/6 view 3", understood: "view 3 of acme/6 · 4 Items", name: "view 3 · assigned to me" },
  { kind: "list", card: "Hand-picked", field: "Issues", line: "acme/demo#108 #110", understood: "2 issues in acme/demo", name: "2 issues" },
] as const;

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  // User-flow P3 Task 14: board 4.3, D13 (the Understood line).
  test.describe(`New batch of board 4.3 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("each source card with its line and the Understood line, then a line that is no source", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "setIssues", { "acme/demo": EPIC_ISSUES });
      await devHook(page, "setBoards", BOARDS);
      await page.getByTestId("new-batch").click();
      const dialog = page.locator("[data-part=new-batch-dialog]");
      await expect(dialog).toHaveJSProperty("open", true);
      await expect(dialog.getByRole("heading")).toHaveText("New batch");
      await expect(dialog.getByRole("heading")).toHaveCSS("color", CYAN);
      const cards = dialog.getByRole("radiogroup", { name: "Source" }).getByRole("radio");
      await expect(cards).toHaveText([
        "My iterationA board iteration, assigned to me",
        "Epic, start to endEvery sub-issue; the epic closes last",
        "Label or milestoneOpen issues with a label or milestone",
        "Board viewA saved view, with a filter",
        "Hand-pickedA list of issues",
        "PRs that request my reviewOpen PRs that ask you or your teams for a review",
      ]);
      // Two abreast on every width, the picked one on the accent edge.
      const [first, second] = [await cards.nth(0).boundingBox(), await cards.nth(1).boundingBox()];
      expect(first?.y).toBe(second?.y);
      // Issue #35: no agents at once of the batch's own (the machine's is the one limit).
      await expect(dialog.getByRole("spinbutton")).toHaveCount(0);
      await expect(dialog.getByRole("button")).toHaveText(["Cancel", "Create batch"]);
      const read = dialog.locator("[data-part=source-read]");

      for (const { kind, card, field, line, understood, name } of SOURCES) {
        await cards.filter({ hasText: card }).click();
        await expect(cards.filter({ hasText: card })).toHaveAttribute("aria-checked", "true");
        await expect(cards.filter({ hasText: card })).toHaveCSS("border-top-color", CYAN);
        const input = dialog.getByRole("textbox", { name: field, exact: true });
        await input.fill(line);
        await expect(read).toHaveText(`Understood${understood}`);
        await expect(read.getByText("Understood", { exact: true })).toHaveCSS("color", GREEN);
        await expect(dialog.getByRole("textbox", { name: "Name" })).toHaveValue(name);
        // Issue #12: only the Board view card asks whose issues a view takes; on by default.
        await expect(dialog.getByRole("switch", { name: /Only issues assigned to me/ })).toHaveCount(kind === "view" ? 1 : 0);
        await expect(dialog.getByRole("button", { name: "Create batch" })).toBeEnabled();
        await calm(page);
        await checkAndSave(page, `New batch, ${card}`, `${shots}new-batch-${kind}.png`, { part: dialog });
      }

      // Its FAILS: a line that names no source says what Jarvis read and what it needs; Create stays off.
      await cards.filter({ hasText: "Epic, start to end" }).click();
      await dialog.getByRole("textbox", { name: "Epic", exact: true }).fill("make the export faster");
      await expect(read).toHaveText("Not a source: make the export faster. Give an issue, an epic, a board link or a label.");
      await expect(read).toHaveCSS("color", RED);
      await expect(dialog.getByRole("button", { name: "Create batch" })).toBeDisabled();
      await calm(page);
      await checkAndSave(page, "New batch, not a source", `${shots}new-batch-not-a-source.png`, { part: dialog });
    });

    // The Review desk, board R.1: the sixth card has no line; its preview counts the open requests, no draft.
    test("the Reviews source card: no line, the count of the open requests, the name Reviews", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "setReviewRequests", REVIEW_REQUESTS);
      await page.getByTestId("new-batch").click();
      const dialog = page.locator("[data-part=new-batch-dialog]");
      await expect(dialog).toHaveJSProperty("open", true);
      const card = dialog.getByRole("radiogroup", { name: "Source" }).getByRole("radio", { name: /^PRs that request my review/ });
      await card.click();
      await expect(card).toHaveAttribute("aria-checked", "true");
      await expect(card).toHaveCSS("border-top-color", CYAN);
      await expect(dialog.getByRole("textbox")).toHaveCount(1);
      const read = dialog.locator("[data-part=source-read]");
      await expect(read).toHaveText("Read27 PRs request your review, in 4 repositories");
      await expect(read.getByText("Read", { exact: true })).toHaveCSS("color", GREEN);
      // Board R.1's phone lists 3 PRs, a desktop 5.
      const listed = narrow ? 3 : 5;
      await expect(dialog.locator("[data-part=review-request] > :first-child")).toHaveText(["api #482", "web-app #415", "engine-core #324", "docs-site #88", "api #497"].slice(0, listed));
      await expect(dialog.locator("[data-part=reviews-more]")).toHaveText(`+ ${27 - listed} more. 2 draft PRs get no row until they are marked ready.`);
      await expect(dialog.locator("[data-part=reviews-terms]")).toHaveText("GitHub search review-requested:@me. It costs no tokens. Nothing reads a PR before Start.");
      await expect(dialog.locator("[data-part=reviews-terms]").getByText("review-requested:@me")).toHaveCSS("font-family", /Mono/);
      await expect(dialog.getByRole("textbox", { name: "Name" })).toHaveValue("Reviews");
      await expect(dialog.getByRole("button", { name: "Create batch" })).toBeEnabled();
      await calm(page);
      await checkAndSave(page, "New batch, the Reviews source", `${shots}new-batch-reviews.png`, { part: dialog });
    });

    test("the Reviews source card is gone while a Reviews batch is open", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "apply", { workspace: { batches: { b7: REVIEWS_BATCH } } });
      await page.getByTestId("new-batch").click();
      const dialog = page.locator("[data-part=new-batch-dialog]");
      await expect(dialog).toHaveJSProperty("open", true);
      await expect(dialog.getByRole("radiogroup", { name: "Source" }).getByRole("radio")).toHaveCount(5);
      await expect(dialog.getByRole("radio", { name: /^PRs that request my review/ })).toHaveCount(0);
    });
  });
}

/** The machines of the start cards: this machine, and WSL Ubuntu up with acme/demo's clone (the machine chip's second choice). */
const START_HOSTS: HostView[] = [HOSTS[0]!, { ...LOCAL_HOST, name: "WSL Ubuntu", kind: { type: "wsl", distro: "Ubuntu" } }];

const START_ASKED = "2026-10-30T09:59:00.000Z";

/**
 * The batch card's footer: how its Start 4 starts, from each row's `startsNow` and `waits` (Rulings R22, R34; the fake
 * engine's, as the engine's dispatch: the batch takes 3 at once, #130 has a question first, #133 follows its PR, #131
 * starts on WSL Ubuntu, and #132 waits for a free agent: the parity Workers fill This machine's 2 places, P3 Task 7).
 */
const START_FOOTER = "1 starts now · 1 asks you first · 1 waits for a free agent · 1 follows its PR · agents at once: 2 on WSL Ubuntu, 2 on This machine";

/** #132's rating: a plan needed, so it is planned first (its row's mark, 4a M5). */
const PLANNED_132 = { rating: { tier: "c2/high", plan: "needed", planReason: "Presets touch the filter bar and its store.", signals: { size: "few", clarity: "named", novelty: "edit", risk: "none", tests: "present" } } };

/** An Item of the start cards' batch `b4` (epic #52), todo and idle. */
const startItem = (n: number, title: string, batch: string | null = "b4") => ({
  ...state.items["acme-demo-109"]!,
  n,
  title,
  tldr: `${title}.`,
  class: "todo",
  worker: null,
  pr: null,
  next: "",
  history: {},
  // #109 is loose: a loose Item keeps no batch.
  ...(batch === null ? {} : { batch }),
});

/** A start card's row. */
const startRow = (n: number, title: string, extra: Record<string, unknown> = {}) => ({
  item: `acme-demo-${n}`,
  title,
  // Protocol 10: the row names its flow by id, with the chip's choices (StartRow.flows).
  flow: "feature",
  flows: [
    ["feature", "Feature"],
    ["quick-fix", "Quick fix"],
    ["quick-task", "Quick task"],
    ["research", "Research"],
    ["brainstorm", "Brainstorm"],
  ],
  tier: "c2/high",
  host: "WSL Ubuntu",
  size: "one",
  risk: "none",
  questionFirst: false,
  inBatch: null,
  follows: null,
  resumes: false,
  // The fake engine sets each row's own (Ruling R22), as the engine refreshes an open card.
  startsNow: false,
  ...extra,
});

/**
 * Board 4.4's card for a new batch `b4` (epic #52): #130 with a question first, #131 on opus with data at risk, #132 on
 * this machine and planned first, #133 whose PR #57 the batch follows, and #110, which iteration 12 holds (listed, not
 * counted); P3-B A's card for the loose #24; board 4.5's "Rate these 24 Items?" for a booting batch `b5`, a view of every
 * assignee's issues. Issue #12: #131 is another person's issue (ann's), and its claim asks first (`claim-acme-demo-131-1`).
 */
const START_PATCH = {
  workspace: {
    batches: {
      b4: { ...state.workspace.batches["b2"]!, id: "b4", name: "epic #52", mark: "E52", source: { type: "epic", ref: "acme/demo#52" }, beganAt: Date.parse(START_ASKED) - 60_000 },
      b5: { ...state.workspace.batches["b2"]!, id: "b5", name: "view 2 · all assignees", mark: "V2", source: { type: "view", project: "acme/6", view: 2 }, state: "booting", beganAt: Date.parse(START_ASKED) - 30_000 },
    },
  },
  items: {
    "acme-demo-130": startItem(130, "Add CSV export"),
    "acme-demo-131": startItem(131, "Bulk delete orders"),
    "acme-demo-132": { ...startItem(132, "Save filter presets"), ...PLANNED_132 },
    "acme-demo-133": startItem(133, "Page the order history"),
    "acme-demo-24": startItem(24, "Date format in exports", null),
  },
  questions: {
    "b4-1": {
      kind: "start",
      batch: "b4",
      item: null,
      rows: [
        startRow(130, "Add CSV export", { questionFirst: true }),
        startRow(131, "Bulk delete orders", { tier: "c3/high", size: "many", risk: "data", flow: "quick-fix", assignedTo: ["ann"] }),
        startRow(132, "Save filter presets", { host: "This machine", size: "few" }),
        startRow(133, "Page the order history", { size: "few", follows: 57 }),
        startRow(110, "Archive old orders", { host: "This machine", inBatch: "iteration 12" }),
      ],
      note: "The week is at 72 %. Starts above 80 % ask first.",
      askedAt: START_ASKED,
    },
    "acme-demo-24-start-1": { kind: "start", batch: null, item: "acme-demo-24", rows: [startRow(24, "Date format in exports")], note: null, askedAt: START_ASKED },
    "b5-rate-1": {
      kind: "confirm",
      item: null,
      repo: "",
      question: "Rate these 24 Items?",
      recommended: null,
      evidence:
        "This can ask up to 96 Questions. Rate 10 rates the first 10 and the next ones as these start. 18 of them are assigned to other people. Each rating is one paid call. Not now closes the batch.",
      options: ["Rate 10", "Rate all", "Not now"],
      draft: null,
      askedAt: START_ASKED,
    },
    "claim-acme-demo-131-1": {
      kind: "confirm",
      item: "acme-demo-131",
      repo: null,
      question: "#131 is assigned to ann. Add acme-demo too?",
      recommended: null,
      evidence: "Yes adds acme-demo beside ann and moves its card to In Progress. No leaves the issue and its card as they are. Jarvis never removes an assignee; the work starts either way.",
      options: ["Yes", "No"],
      draft: null,
      askedAt: START_ASKED,
    },
  },
};

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  // User-flow P3 Task 15: boards 4.4 and 4.5, and P3-B (A); D5, D11, D14.
  test.describe(`the start cards of boards 4.4, 4.5 and P3-B at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    /** Opens the parity state with the start cards and their machines. */
    async function openStart(page: Page, hud: Hud): Promise<void> {
      await openParity(page, hud, narrow);
      await devHook(page, "setHosts", START_HOSTS);
      await devHook(page, "apply", START_PATCH);
    }

    test("a batch's start card: a row per Item with its chips, a question first, another batch's row, the footer", async ({ page, hud }) => {
      await openStart(page, hud);
      const column = page.getByTestId("question-b4-1");
      const grew = await showCard(page, "b4-1");
      await expect(column.locator("> div").first()).toHaveText("START? · BATCH epic #52 · 4 ITEMSacme/demo");
      await expect(column.locator("> div").first()).toHaveCSS("color", GOLD);
      await expect(column).toHaveCSS("border-top-color", GOLD);
      let card = column;
      if (!narrow) {
        // Ruling R23: on a desktop the column holds the head, the title, the footer and Open; Open holds board 4.4's
        // card wide over the main area, one table line per row.
        await expect(column.locator("li[data-item]")).toHaveCount(0);
        await expect(column.getByText(/starts? now/)).toHaveText(START_FOOTER);
        // A refusal needs no row: Not now beside Open.
        await expect(column.getByRole("button")).toHaveText(["Open", "Not now"]);
        await calm(page);
        await checkAndSave(page, "a batch's start card in the column", `${shots}start-card-column.png`, { part: column });
        await column.getByRole("button", { name: "Open" }).click();
        const wide = page.locator("[data-part=start-card-wide]");
        await expect(wide).toBeVisible();
        expect((await wide.boundingBox())!.width).toBe(1040);
        card = wide.locator("article");
        // The card's own title names the dialog: one heading; while it is held, the card has one Not now, the wide one's.
        await expect(page.getByRole("dialog", { name: "Start these 4 Items?" }).getByRole("heading")).toHaveCount(1);
        await expect(column.getByRole("button", { name: "Not now" })).toHaveCount(1);
        await expect(wide.getByRole("button", { name: "Not now" })).toHaveCount(1);
        for (const row of await card.locator("li[data-item]").all()) {
          const [title, size] = await Promise.all([row.locator("[data-part=title]").boundingBox(), row.locator("[data-part=size]").boundingBox()]);
          expect(Math.abs(title!.y + title!.height / 2 - (size!.y + size!.height / 2)), "one table line per row").toBeLessThan(6);
        }
      }
      await expect(card.getByRole("heading", { name: "Start these 4 Items?" })).toBeVisible();
      const rows = card.locator("li[data-item]");
      await expect(rows).toHaveCount(5);
      // The flow, model and machine chips can change (D14; the flow chip with ▾ since P4, board 4.4): the repository's
      // flows, #131 on Quick fix; the row in another batch has no chip to change.
      await expect(card.getByRole("combobox", { name: /^Flow for/ })).toHaveCount(4);
      await expect(card.getByRole("combobox", { name: "Flow for #131" })).toHaveValue("quick-fix");
      await expect(card.getByRole("combobox", { name: "Flow for #130" })).toHaveValue("feature");
      await expect(card.getByRole("combobox", { name: "Flow for #130" })).toHaveCSS("color", CYAN);
      // Board 4.4's chip: cyan words on the dim edge.
      await expect(card.getByRole("combobox", { name: "Flow for #130" })).toHaveCSS("border-top-color", "rgb(30, 58, 82)");
      await expect(rows.nth(4).locator("[data-part=flow]")).toHaveText("Feature");
      await expect(card.getByRole("combobox", { name: "Model for #131" })).toHaveValue("c3/high");
      await expect(card.getByRole("combobox", { name: "Machine for #130" })).toHaveValue("WSL Ubuntu");
      await expect(rows.locator("[data-part=size]")).toHaveText(["small · low", "large · data", "medium · low", "medium · low", "small · low"]);
      // A data or guard risk wears the board's orange; another stays muted.
      await expect(rows.nth(1).locator("[data-part=size]")).toHaveCSS("color", ORANGE);
      await expect(rows.nth(0).locator("[data-part=size]")).toHaveCSS("color", MUTED);
      await expect(rows.nth(0).locator("[data-part=note]")).toHaveText("has a question for you first");
      await expect(rows.nth(0).locator("[data-part=note]")).toHaveCSS("color", GOLD);
      await expect(rows.nth(4).locator("[data-part=note]")).toHaveText("in batch iteration 12: listed, not counted");
      // Issue #12: another person's issue names who has it, muted; the card counts such rows in gold, before Start.
      await expect(rows.nth(1).locator("[data-part=assigned]")).toHaveText("assigned to ann");
      await expect(rows.nth(1).locator("[data-part=assigned]")).toHaveCSS("color", MUTED);
      await expect(card.locator("[data-part=assignees]")).toHaveText("1 of 4 assigned to other people");
      await expect(card.locator("[data-part=assignees]")).toHaveCSS("color", GOLD);
      // 4a M5: #132 is planned first; #133's PR is followed: nothing starts now, its later sessions take its chips.
      await expect(rows.nth(2).locator("[data-part=plan-first]")).toHaveText("plan first");
      await expect(rows.nth(3).locator("[data-part=follows]")).toHaveText("follows PR #57");
      await expect(rows.nth(3).getByRole("combobox")).toHaveCount(3);
      await expect(card.getByRole("switch")).toHaveCount(4);
      // The engine's answer per row: #131 starts now, #132 waits for a free agent (the parity Workers fill This machine),
      // #130 asks first, #133 follows its PR.
      await expect(card.getByText(/starts? now/)).toHaveText(START_FOOTER);
      await expect(card.getByText("The week is at 72 %. Starts above 80 % ask first.")).toBeVisible();
      await expect(card.getByRole("button", { name: /^(Start 4|Start selected|Not now)$/ })).toHaveText(["Start 4", "Start selected", "Not now"]);
      // Parity M3: no button's words break into two lines (on a phone the row wraps first).
      for (const name of ["Start 4", "Start selected", "Not now"]) {
        await expectOneLine(card.getByRole("button", { name, exact: true }));
      }
      await calm(page);
      await checkAndSave(page, "a batch's start card", `${shots}start-card-batch.png`, { part: card });
      if (!narrow) {
        await checkAndSave(page, "the wide start card over the HUD", `${shots}start-card-wide-screen.png`);
      }
      if (grew > 0) {
        await page.setViewportSize({ width: viewport.width, height: viewport.height });
      }
    });

    test("a loose Item's start card: one row, Start and Not now", async ({ page, hud }) => {
      await openStart(page, hud);
      const grew = await showCardOf(page, "acme-demo-24", "acme-demo-24-start-1");
      const card = page.getByTestId("question-acme-demo-24-start-1");
      await expect(card.locator("> div").first()).toContainText("START? · #24 · acme/demo");
      await expect(card.getByRole("heading")).toHaveText("Start #24 Date format in exports?");
      await expect(card.locator("li[data-item]")).toHaveCount(1);
      await expect(card.getByRole("switch")).toHaveCount(0);
      await expect(card.getByRole("button")).toHaveText(["Start", "Not now"]);
      await expect(card.getByRole("button", { name: "Start" })).toHaveCSS("background-color", GOLD);
      await calm(page);
      await checkAndSave(page, "a loose Item's start card", `${shots}start-card-loose.png`, { part: card });
      if (grew > 0) {
        await page.setViewportSize({ width: viewport.width, height: viewport.height });
      }
    });

    test("the rate card: Rate these 24 Items?, Rate 10 in gold, Rate all and Not now (issue #13)", async ({ page, hud }) => {
      await openStart(page, hud);
      const card = page.getByTestId("question-b5-rate-1");
      const grew = await showCard(page, "b5-rate-1");
      await expect(card.locator("> div").first()).toHaveText("START? · BATCH view 2 · all assigneesacme/demo");
      await expect(card.getByRole("heading")).toHaveText("Rate these 24 Items?");
      // Issue #12: whose issues the view takes, and how many are other people's, before any paid call.
      await expect(card.locator("[data-part=assignees]")).toHaveText("Filter: all assignees");
      // Issue #13: how many Questions the batch can ask, and what Rate 10 does.
      await expect(card).toContainText(
        "This can ask up to 96 Questions. Rate 10 rates the first 10 and the next ones as these start. 18 of them are assigned to other people. Each rating is one paid call. Not now closes the batch.",
      );
      await expect(card.getByRole("button")).toHaveText(["Rate 10", "Rate all", "Not now"]);
      await expect(card.getByRole("button", { name: "Rate 10" })).toHaveCSS("background-color", GOLD);
      await calm(page);
      await checkAndSave(page, "the rate card", `${shots}start-card-rate.png`, { part: card });
      if (grew > 0) {
        await page.setViewportSize({ width: viewport.width, height: viewport.height });
      }
    });

    // Issue #12: the claim asks before it adds the user to another person's issue: a gold Yes or No.
    test("the claim card: #131 is assigned to ann. Add acme-demo too?", async ({ page, hud }) => {
      await openStart(page, hud);
      const card = page.getByTestId("question-claim-acme-demo-131-1");
      const grew = await showCardOf(page, "acme-demo-131", "claim-acme-demo-131-1");
      await expect(card.getByRole("heading")).toHaveText("#131 is assigned to ann. Add acme-demo too?");
      await expect(card).toHaveCSS("border-top-color", GOLD);
      await expect(card).toContainText("Jarvis never removes an assignee; the work starts either way.");
      await calm(page);
      await checkAndSave(page, "the claim card", `${shots}claim-card.png`, { part: card });
      if (grew > 0) {
        await page.setViewportSize({ width: viewport.width, height: viewport.height });
      }
    });

    test("an answered start card: the chips it started on, its left-out row marked", async ({ page, hud }) => {
      await openStart(page, hud);
      await showCard(page, "b4-1");
      /** The card that holds the rows: the column's on a phone, the wide one on a desktop (R23). */
      const rowsCard = async (button: string) => {
        if (narrow) {
          return page.getByTestId("question-b4-1");
        }
        await page.getByTestId("question-b4-1").getByRole("button", { name: button }).click();
        return page.locator("[data-part=start-card-wide] article");
      };
      const card = await rowsCard("Open");
      await card.getByRole("switch", { name: "Leave out #133" }).click();
      await card.getByRole("combobox", { name: "Model for #130" }).selectOption("c3/high");
      await card.getByRole("button", { name: "Start selected" }).click();
      const row = page.getByTestId("row-b4-1");
      await expect(row).toBeVisible();
      const answer = (await page.evaluate(() => window.__jarvisDev!.inbox())).find((doc) => doc.kind === "answer" && doc.question === "b4-1");
      expect(answer).toMatchObject({ answer: "Start", leftOut: ["acme-demo-133"], rows: [{ item: "acme-demo-130", tier: "c3/high", host: null }] });
      await row.getByRole("button", { expanded: false }).click();
      await page.getByTestId("question-b4-1").scrollIntoViewIfNeeded();
      if (!narrow) {
        // Answered: no Not now, only the rows to show.
        await expect(page.getByTestId("question-b4-1").getByRole("button")).toHaveText(["Show the rows"]);
      }
      const closed = await rowsCard("Show the rows");
      await expect(closed.locator("li[data-item='acme-demo-130'] [data-part=model]")).toHaveText("opus, high");
      await expect(closed.locator("li[data-item='acme-demo-133']")).toContainText("left out");
      await expect(closed.getByRole("switch")).toHaveCount(0);
      await closed.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "an answered start card", `${shots}start-card-answered.png`, { part: closed });
    });
  });
}

/** A review item of the Reviews batch `b7` (the Review desk): the PR `n` of `repo` by `author`, never started. */
const reviewItem = (repo: string, n: number, title: string, author: string) => ({
  ...state.items["acme-demo-109"]!,
  repo,
  n,
  title,
  tldr: `${title}.`,
  class: "in-review",
  worker: null,
  pr: null,
  next: "",
  history: {},
  batch: "b7",
  requestedReview: { author, authorIsBot: author.endsWith("[bot]"), createdAt: START_ASKED, head: "a".repeat(40), base: "main", draft: false },
});

type ReviewRowFacts = readonly [repo: string, n: number, title: string, author: string, read: "new" | "byRule" | "kept"];

/**
 * Board R.2's 27 rows: the PR, its title and author and how Start reads it, as the engine's `review_start::row` writes
 * them. Its six named PRs, then 21 more: 17 new reads, 4 by rule and 6 kept in all.
 */
const REVIEW_ROWS: readonly ReviewRowFacts[] = [
  ["acme/api", 482, "Bump spring-boot from 3.4 to 3.5", "dependabot[bot]", "new"],
  ["acme/web-app", 415, "Bump vite from 7.1 to 7.2", "dependabot[bot]", "byRule"],
  ["acme/engine-core", 233, "Bump serde to 1.0.217", "dependabot[bot]", "byRule"],
  ["acme/docs-site", 88, "Fix two broken links in the setup guide", "teammate-b", "kept"],
  ["acme/engine-core", 324, "Add a timeout to the example runner", "teammate-a", "new"],
  ["acme/api", 497, "Validate the import header", "teammate-a", "kept"],
  ...Array.from({ length: 21 }, (_, k): ReviewRowFacts => [
    ["acme/api", "acme/web-app", "acme/engine-core", "acme/docs-site"][k % 4]!,
    600 + k,
    `Change ${600 + k}`,
    "teammate-a",
    k < 2 ? "byRule" : k < 6 ? "kept" : "new",
  ]),
];

/** The Reviews start card `b7-1` over board R.2's PRs, with the engine's note (`review_start::note`), and `extra` facts. */
const reviewsPatch = (extra: Record<string, unknown> = {}) => ({
  workspace: { batches: { b7: REVIEWS_BATCH } },
  items: Object.fromEntries(REVIEW_ROWS.map(([repo, n, title, author]) => [`${repo.replace("/", "-")}-${n}`, reviewItem(repo, n, title, author)])),
  questions: {
    "b7-1": {
      kind: "start",
      batch: "b7",
      item: null,
      rows: REVIEW_ROWS.map(([repo, n, title, , read]) => ({
        ...startRow(n, title, { flows: [], tier: null, host: null, size: null, risk: null, flow: "review-request", review: true, read, newRow: true }),
        item: `${repo.replace("/", "-")}-${n}`,
      })),
      note: "27 new: 6 reads kept, 4 by rule, 17 quick reads",
      // The batch's last Start, the morning before (board R.2's "since 08:12").
      since: "2026-10-30T08:12:00.000Z",
      askedAt: START_ASKED,
      ...extra,
    },
  },
});

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  // The Review desk Task 6b: board R.2.
  test.describe(`the Reviews start card of board R.2 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    /** The card that holds the rows: the column's on a phone, board R.2's wide card on a desktop (as board 4.4's). */
    async function rowsCard(page: Page): Promise<Locator> {
      const column = page.getByTestId("question-b7-1");
      if (narrow) {
        return column;
      }
      await column.getByRole("button", { name: "Open" }).click();
      const wide = page.locator("[data-part=start-card-wide]");
      await expect(wide).toBeVisible();
      return wide.locator("article");
    }

    test("Read these 27 PRs?: the note above the rows, a row per PR with its read and no tier or machine, the reads counted", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "apply", reviewsPatch());
      const column = page.getByTestId("question-b7-1");
      const grew = await showCard(page, "b7-1");
      // Board R.2's head: the new rows, and the time of the batch's last Start.
      await expect(column.locator("> div").first()).toHaveText("START? · Reviews · 27 NEWsince 08:12");
      await expect(column).toHaveCSS("border-top-color", GOLD);
      if (!narrow) {
        await expect(column.getByRole("button")).toHaveText(["Open", "Not now"]);
        await calm(page);
        await checkAndSave(page, "the Reviews start card in the column", `${shots}start-card-reviews-column.png`, { part: column });
      }
      const card = await rowsCard(page);
      await expect(card.getByRole("heading", { name: "Read these 27 PRs?" })).toBeVisible();
      const rows = card.locator("li[data-item]");
      const shown = narrow ? 4 : 6;
      await expect(rows).toHaveCount(shown);
      await expect(rows.locator("[data-part=number]")).toHaveText(["api #482", "web-app #415", "engine-core #233", "docs-site #88", "engine-core #324", "api #497"].slice(0, shown));
      await expect(rows.locator("[data-part=read]")).toHaveText(["new read", "by rule", "by rule", "kept", "new read", "kept"].slice(0, shown));
      await expect(rows.first().locator("[data-part=read]")).toHaveCSS("color", CYAN);
      await expect(rows.nth(1).locator("[data-part=read]")).toHaveCSS("color", MUTED);
      if (!narrow) {
        await expect(rows.locator("[data-part=author]")).toHaveText(["dependabot", "dependabot", "dependabot", "teammate-b", "teammate-a", "teammate-a"]);
        // Board R.2 holds each title on one line.
        for (const row of await rows.all()) {
          const [title, number] = await Promise.all([row.locator("[data-part=title]").boundingBox(), row.locator("[data-part=number]").boundingBox()]);
          expect(title!.height, "one line per title").toBeLessThan(number!.height * 1.8);
        }
      }
      await expect(card.locator("[data-part=flow], [data-part=model], [data-part=machine], [data-part=size]")).toHaveCount(0);
      await expect(card.getByRole("combobox")).toHaveCount(0);
      await expect(card.getByRole("switch")).toHaveCount(shown);
      await expect(card.getByRole("button", { name: `+ ${27 - shown} more rows` })).toBeVisible();
      const note = card.getByText("27 new: 6 reads kept, 4 by rule, 17 quick reads");
      expect((await note.boundingBox())!.y).toBeLessThan((await rows.first().boundingBox())!.y);
      await expect(card.getByText("27 reads · 6 kept · 4 by rule · 17 new", { exact: true })).toHaveCSS("color", GOLD);
      await expect(card.getByRole("button", { name: /^(Start 27|Start selected|Not now)$/ })).toHaveText(["Start 27", "Start selected", "Not now"]);
      for (const name of ["Start 27", "Start selected", "Not now"]) {
        await expectOneLine(card.getByRole("button", { name, exact: true }));
      }
      await calm(page);
      await checkAndSave(page, "the Reviews start card", `${shots}start-card-reviews.png`, { part: card });
      await checkAndSave(page, "the Reviews start card over the HUD", `${shots}start-card-reviews-screen.png`);
      await card.getByRole("button", { name: `+ ${27 - shown} more rows` }).click();
      await expect(rows).toHaveCount(27);
      if (grew > 0) {
        await page.setViewportSize({ width: viewport.width, height: viewport.height });
      }
    });

    test("Send review on Automatic: the banner names the lane it approves and the bot PRs that then merge", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      // Board R.2's variant: Send review Automatic in acme/api; the Merge step Automatic in web-app and engine-core.
      await devHook(page, "apply", reviewsPatch({ automatic: { approvesIn: ["acme/api"], mergesIn: ["acme/web-app", "acme/engine-core"] } }));
      const grew = await showCard(page, "b7-1");
      const card = await rowsCard(page);
      const banner = card.locator("[data-part=automatic]");
      await expect(banner).toHaveText(
        "Send review is Automatic in acme/api. Start reads 27 and approves the lane in acme/api. Then the bot PRs you approve in web-app and engine-core merge by their Merge step.",
      );
      expect((await banner.boundingBox())!.y).toBeLessThan((await card.locator("li[data-item]").first().boundingBox())!.y);
      await calm(page);
      await checkAndSave(page, "the Reviews start card on Automatic", `${shots}start-card-reviews-automatic.png`, { part: card });
      if (grew > 0) {
        await page.setViewportSize({ width: viewport.width, height: viewport.height });
      }
    });
  });
}

const NOW_MS = Date.parse(readFixture(FIXTURE).now);
const iso = (ago: number) => new Date(NOW_MS - ago).toISOString();
const MINUTE = 60_000;

/** Board 6.3: epic #40 is done, 2 days 3 h after it began; 8 of its Items merged with their PRs, #206 skipped. */
const EPIC_DONE = {
  workspace: { batches: { b2: { state: "done", beganAt: NOW_MS - (2 * 86_400 + 3 * 3_600) * 1000, doneAt: iso(0) } } },
  items: Object.fromEntries(
    [12, 21, 102, 105, 114, 115, 116, 118].map((n, at) => [`acme-demo-${n}`, { class: "done", worker: null, pr: { number: 117 + at, review: null, gates: ["ok", "ok", "ok", "na"] }, next: "" }]),
  ),
};
EPIC_DONE.items["acme-demo-206"] = { class: "skipped", worker: null, pr: null, next: "" } as never;

/** The done list `b3` with #37 left blocked (board 6.3's FAILS), its worktree kept. */
const LIST_BLOCKED = { items: { "acme-demo-37": { batch: "b3", class: "blocked", next: "the migration conflicts with #29" } } };

/** A growing batch `b6` (label ui) whose two Items merged: all done for now (P3 Task 6). */
const LABEL_ALL_DONE = {
  workspace: { batches: { b6: { ...state.workspace.batches["b2"]!, id: "b6", name: "label ui", mark: "UI", source: { type: "label", repo: "acme/demo", label: "ui" }, beganAt: NOW_MS - 90 * MINUTE } } },
  items: {
    "acme-demo-140": { ...state.items["acme-demo-108"]!, n: 140, title: "Tidy the order list", batch: "b6", history: {}, pr: { ...state.items["acme-demo-108"]!.pr!, number: 140 } },
    "acme-demo-141": { ...state.items["acme-demo-108"]!, n: 141, title: "Rename the export button", batch: "b6", history: {}, pr: { ...state.items["acme-demo-108"]!.pr!, number: 141 } },
  },
};

/** #98's twin, merged in the night: a MERGED cell with no card on it (#108 asks its clean-up, so it is a QUESTION cell). */
const MERGED_98 = { ...state.items["acme-demo-98"]!, batch: undefined };

/**
 * Board 7.1's night: the HUD was last seen at 08:59; since then #142 and #98 merged, #111 blocked, and only #206's
 * MERGE? card is new (the other cards were asked before the break). #108 merged before the break (the fixture's 09:35
 * moves to 08:30): its clean-up card makes it a QUESTION cell, so a merge in the night would count a cell that does not
 * say MERGED. After Show the cells say the same as the strip: two MERGED, one that needs you, one BLOCKED.
 */
const NIGHT = {
  items: {
    "acme-demo-108": { history: { [String(NOW_MS - 25 * MINUTE)]: { __delete__: true }, [String(NOW_MS - 90 * MINUTE)]: "merged" } },
    "acme-demo-142": { ...MERGED_98, n: 142, title: "Show the order date in the list", history: { [String(NOW_MS - 40 * MINUTE)]: "merged" }, pr: { ...MERGED_98.pr!, number: 143 } },
    "acme-demo-98": { history: { [String(NOW_MS - 50 * MINUTE)]: "merged" } },
    "acme-demo-111": { history: { [String(NOW_MS - 30 * MINUTE)]: "Worker blocked: the migration conflicts with #29" } },
  },
  questions: Object.fromEntries(Object.keys(state.questions).map((id) => [id, { askedAt: id.startsWith("merge-acme-demo-206") ? iso(48 * MINUTE) : iso(2 * 60 * MINUTE) }])),
};

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  // User-flow P3 Task 16: boards 6.3 and 7.1, D8 (P3-E A), D9 (P3-F A), Ruling R19.
  test.describe(`the batch report, the Batches list and the next-day strip of boards 6.3 and 7.1 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    /** Opens the parity state (its reports' facts are the fixture's) with `patch` applied, no report opened before. */
    async function openBatches(page: Page, hud: Hud, patch: object, seen: string[] = []): Promise<void> {
      await page.addInitScript(([key, value]) => window.localStorage.setItem(key, value), [REPORTS_SHOWN_KEY, JSON.stringify(seen)] as const);
      await hud.open(FIXTURE);
      await devHook(page, "setHosts", HOSTS);
      await devHook(page, "apply", patch);
      await calm(page);
    }

    const batches = (page: Page) => page.getByRole("region", { name: "Batches" });

    test("a done batch: its chip green, its report opened once under the Batches list, as board 6.3", async ({ page, hud }) => {
      await openBatches(page, hud, EPIC_DONE, ["b3"]);
      const chip = batches(page).getByRole("button", { name: /^epic #40 · 9\/9 · done/ });
      await expect(chip).toHaveAttribute("aria-expanded", "true");
      await expect(chip).toHaveCSS("color", GREEN);
      const report = page.getByRole("region", { name: "BATCH epic #40 · DONE" });
      await expect(report).toBeVisible();
      await expect(report).toHaveCSS("border-top-color", GREEN);
      await expect(report.locator("[data-part=took]")).toHaveText("2 days 3 h");
      await expect(report.locator("[data-tally] dd")).toHaveText(["8", "1", "0"]);
      await expect(report.locator("[data-tally] dt")).toHaveText(["merged", "skipped", "blocked"]);
      await expect(report.locator("[data-part=report-facts] dd")).toHaveText([
        "You decided 21 times: 9 starts, 5 plans, 4 QA rounds, 3 merges. Median wait for you: 6 min.",
        "11 sessions, 2 escalations.",
        "5h window peak 71 %, week +18 %.",
      ]);
      await expect(report.locator("li[data-item]")).toHaveCount(9);
      await expect(report.locator("li[data-item='acme-demo-102']")).toContainText("PR #119");
      await expect(report.locator("li[data-item='acme-demo-206'] [data-outcome]")).toHaveText("skipped");
      await expect(report.locator("[data-part=left-behind]")).toHaveText("Left behind: nothing. All worktrees and branches removed.");
      await expect(report.getByRole("button")).toHaveText([/^Items \(9\)/, "Copy as text", "Close the batch"]);
      // P3-F A, "the queue stays in view": the rows fold on a desktop, so Needs you starts on screen; a phone shows them.
      const rows = report.getByRole("button", { name: "Items (9)" });
      await expect(rows).toHaveAttribute("aria-expanded", narrow ? "true" : "false");
      if (!narrow) {
        // Ruling R27 (board 6.3): Needs you comes first, the Batches list and the report under it, so the first card of the
        // queue is in view with the column at its top.
        await page.locator("[data-part=right-column]").evaluate((element) => element.scrollTo({ top: 0 }));
        const column = page.locator("[data-part=question]");
        const firstCard = column.locator("> article").first();
        const fold = page.viewportSize()!.height;
        expect((await firstCard.boundingBox())!.y, "the first Needs-you card starts on screen").toBeLessThan(fold - 120);
        expect(await column.evaluate((element) => [...element.children].findIndex((child) => child.matches("[data-part=batches]")) > [...element.children].findIndex((child) => child.matches("article")))).toBe(true);
        await calm(page);
        await checkAndSave(page, "the right column: Needs you first, the batches under it", `${shots}report-done-column.png`, { view: true });
      }
      await checkAndSave(page, "the done batch's report", `${shots}report-done.png`, { part: batches(page) });
      if (!narrow) {
        await rows.click();
        await checkAndSave(page, "the done batch's report, its rows open", `${shots}report-done-rows.png`, { part: report });
        await rows.click();
      }
    });

    test("a done batch with an Item left blocked: the row says why, with its Retry; a kept worktree is left behind", async ({ page, hud }) => {
      await openBatches(page, hud, LIST_BLOCKED);
      const report = page.getByRole("region", { name: "BATCH fixes list · DONE" });
      await expect(report).toBeVisible();
      if (!narrow) {
        await report.getByRole("button", { name: "Items (3)" }).click();
      }
      await expect(report.locator("[data-tally] dd")).toHaveText(["1", "1", "1"]);
      const row = report.locator("li[data-item='acme-demo-37']");
      await expect(row.locator("[data-outcome]")).toHaveText("blocked");
      await expect(row.locator("[data-outcome]")).toHaveCSS("color", RED);
      await expect(row.locator("[data-part=reason]")).toHaveText("the migration conflicts with #29");
      await expect(row.getByRole("button", { name: "Retry" })).toBeVisible();
      await expect(report.locator("[data-part=left-behind]")).toHaveText("Left behind: ~/worktrees/gh-37.");
      await expect(report.locator("[data-part=left-behind]")).toHaveCSS("color", GOLD);
      await checkAndSave(page, "a report with a blocked Item", `${shots}report-blocked.png`, { part: report });
      await row.getByRole("button", { name: "Retry" }).click();
      await expect.poll(async () => (await page.evaluate(() => window.__jarvisDev!.inbox())).some((doc) => doc.kind === "command" && doc.type === "retry" && doc.item === "acme-demo-37")).toBe(true);
    });

    test("a growing batch all done for now: its menu says so, and Close opens its report first", async ({ page, hud }) => {
      await openBatches(page, hud, LABEL_ALL_DONE, ["b3"]);
      await expect(batches(page).getByRole("button", { name: /^label ui · 2\/2 · all done for now/ })).toBeVisible();
      await expect(page.getByRole("region", { name: /^BATCH label ui/ })).toHaveCount(0);
      // Issue #35: its menu opens from the cog on its chip over the hive; its Close shows the report first.
      await page.getByRole("button", { name: "Settings of label ui" }).click();
      const menu = page.locator("[data-part=batch-menu][data-batch=b6]");
      await expect(menu).toContainText("label ui · all done for now");
      await menu.getByRole("button", { name: "Close the batch" }).click();
      const report = page.getByRole("region", { name: "BATCH label ui · ALL DONE FOR NOW" });
      await expect(report).toBeVisible();
      await calm(page);
      await checkAndSave(page, "all done for now", `${shots}report-all-done.png`, { part: batches(page) });
      await report.getByRole("button", { name: "Close the batch" }).click();
      // Issue #14: closed, it has no chip over the hive and no report, but stays in the list for its Remove.
      await expect(batches(page).getByRole("button", { name: /^label ui/ })).toHaveText([/^label ui · closed/]);
      await expect(report).toHaveCount(0);
    });

    test("a batch's own menu opens from the cog on its chip over the hive: new Items, Close (Ruling R19, issue #35)", async ({ page, hud }) => {
      await openBatches(page, hud, {}, ["b3"]);
      // The right column lists only the batches with a report (and the closed ones): a live batch's menu is its cog's.
      await expect(batches(page).getByRole("button")).toHaveText([/^fixes list · 2\/2 · done/]);
      const chips = page.locator("[data-part=batch-chips]");
      // Each batch chip has its cog, joined after it, in the chip's tone; All and the loose chip have none.
      await expect(chips.getByRole("button", { name: /^Settings of / })).toHaveCount(3);
      const cog = chips.getByRole("button", { name: "Settings of epic #40" });
      await expect(cog).toHaveAttribute("aria-expanded", "false");
      // Its focus ring, from the keyboard: the checked chip, then its neighbours' cogs by Tab.
      await chips.getByRole("radio", { name: /^epic #40/ }).click();
      await page.keyboard.press("Tab");
      await expect(cog).toBeFocused();
      await expect(cog).toHaveCSS("outline-style", "solid");
      await chips.getByRole("radio", { name: "All" }).click();
      if (narrow) {
        const box = (await cog.boundingBox())!;
        expect([box.width, box.height].every((side) => side >= 44), "44px on a phone").toBe(true);
      }
      await cog.click();
      await expect(cog).toHaveAttribute("aria-expanded", "true");
      const menu = page.locator("[data-part=batch-menu][data-batch=b2]");
      await expect(menu).toBeVisible();
      // Under the chips, over the hive: never in the right column.
      await expect(batches(page).locator("[data-part=batch-menu]")).toHaveCount(0);
      // No agents at once of the batch's own (issue #35): the machine's is the one limit.
      await expect(menu.getByRole("spinbutton")).toHaveCount(0);
      await expect(menu.getByRole("radio", { name: "Ask on a start card" })).toHaveAttribute("aria-checked", "true");
      await calm(page);
      await checkAndSave(page, "the batch chips with their cogs", `${shots}batch-chips-cogs.png`, { part: chips });
      await checkAndSave(page, "a batch's menu under the chips, over the hive", `${shots}batches-menu-view.png`, { view: true });
      await menu.getByRole("radio", { name: "Start", exact: true }).click();
      await expect(menu.getByRole("radio", { name: "Start", exact: true })).toHaveAttribute("aria-checked", "true");
      // Parity M1 (board 4.1's switch): the chosen segment filled with its ✓.
      await expect(menu.getByRole("radio")).toHaveText(["Ask on a start card", "Start ✓"]);
      await expect(menu.getByRole("radio", { name: "Start", exact: true })).toHaveCSS("background-color", CYAN);
      await calm(page);
      await checkAndSave(page, "a batch's menu open from its cog", `${shots}batches-menu.png`, { part: menu });
      await menu.getByRole("button", { name: "Close the batch" }).click();
      const dialog = page.getByRole("dialog", { name: "Close epic #40?" });
      await expect(dialog).toBeVisible();
      // Issue #14 (Rulings R16, R12): what stops first, then what goes on: each live Worker runs on as loose work, the
      // Items not started wait for the user's Yes, and their open Questions stay.
      const detail = dialog.locator("[data-part=confirm-detail]");
      await expect(detail).toHaveText("Jarvis stops the start of 2 Items. 7 Workers run on as loose work. 2 Items wait for your Yes. 2 open Questions stay.");
      await checkAndSave(page, "close asks first", `${shots}batches-close-confirm.png`, { part: dialog });
      // The close may drop the open Questions of the Items that did not start: they stay in the closed batch.
      const drop = dialog.getByRole("switch", { name: /Drop their open Questions/ });
      await expect(drop).toHaveAttribute("aria-checked", "false");
      await drop.click();
      await expect(detail).toHaveText("Jarvis stops the rating and the start of 2 Items: they stay in the closed batch. 7 Workers run on as loose work. 2 open Questions go.");
      await checkAndSave(page, "close drops the Questions", `${shots}batches-close-drop.png`, { part: dialog });
      await dialog.getByRole("button", { name: "Cancel" }).click();
    });

    test("a closed batch stays in the Batches list, its one action Remove behind a confirm (issue #14)", async ({ page, hud }) => {
      await openBatches(page, hud, { workspace: { batches: { b2: { state: "closed" } } } }, ["b3"]);
      const chip = batches(page).getByRole("button", { name: /^epic #40 · closed/ });
      await expect(chip).toBeVisible();
      await chip.click();
      const menu = page.locator("[data-part=batch-menu][data-batch=b2]");
      await expect(menu.getByRole("button")).toHaveText(["Remove the batch"]);
      await calm(page);
      await checkAndSave(page, "a closed batch's menu", `${shots}batches-closed-menu.png`, { part: batches(page) });
      await menu.getByRole("button", { name: "Remove the batch" }).click();
      const dialog = page.getByRole("dialog", { name: "Remove epic #40?" });
      await expect(dialog.locator("[data-part=confirm-detail]")).toHaveText(/^Jarvis deletes epic #40, its \d+ Items, their Questions and its report\. GitHub keeps every issue and PR as they are\.$/);
      await checkAndSave(page, "remove asks first", `${shots}batches-remove-confirm.png`, { part: dialog });
      await dialog.getByRole("button", { name: "Cancel" }).click();
    });

    test("a refused new batch and a batch's board error say why in the Batches list", async ({ page, hud }) => {
      await openBatches(page, hud, { workspace: { batches: { b2: { boardError: "the epic acme/demo#40 is gone" } } } }, ["b3"]);
      await devHook(page, "take", [
        {
          id: "1793354300000-newBatch-r1",
          kind: "newBatch",
          source: { type: "epic", ref: "acme/demo#52" },
          name: null,
          newItems: "ask",
          toggles: { copilot: true },
          at: iso(2 * MINUTE),
          doneAt: iso(MINUTE),
          note: "acme/demo#52 is not an epic",
          batch: null,
        } as never,
      ]);
      await expect(batches(page).locator("[data-part=batch-refused]")).toContainText("New batch epic #52 not made: acme/demo#52 is not an epic");
      await expect(batches(page).locator("[data-part=batch-board-error]")).toHaveText("epic #40: The board could not be read: the epic acme/demo#40 is gone. Jarvis reads it again at each poll.");
      // D17 U7 A (board 7.2): each failure a framed row, a red edge on a dark red fill.
      for (const part of ["batch-board-error", "batch-refused"]) {
        const row = batches(page).locator(`[data-part=${part}]`);
        await expect(row, part).toHaveCSS("border-top-color", RED);
        await expect(row, part).toHaveCSS("border-top-width", "1px");
        await expect(row, part).not.toHaveCSS("background-color", "rgba(0, 0, 0, 0)");
      }
      await calm(page);
      await checkAndSave(page, "a refused batch's note", `${shots}batches-refused.png`, { part: batches(page) });
    });

    test("the next-day strip above Needs you after an hour away, as board 7.1; Show filters the hive", async ({ page, hud }) => {
      await page.addInitScript(([key, value]) => window.localStorage.setItem(key, value), [SEEN_AT_KEY, String(NOW_MS - 61 * MINUTE)] as const);
      await openBatches(page, hud, NIGHT, ["b3"]);
      const strip = page.locator("[data-part=next-day]");
      await expect(strip).toBeVisible();
      await expect(strip).toContainText("While you were away");
      await expect(strip).toContainText("(since 08:59): 2 merged · 1 needs you · 1 blocked");
      await expect(strip).toHaveCSS("border-top-color", CYAN);
      // P3-E A: two lines, the caption with Show and ✕ together, then the counts on one line.
      const counts = strip.locator("p");
      const lineHeight = Number.parseFloat(await counts.evaluate((element) => getComputedStyle(element).lineHeight));
      if (!narrow) {
        expect((await counts.boundingBox())!.height, "the counts on one line").toBeLessThan(lineHeight * 1.5);
      }
      const [show, close] = [strip.getByRole("button", { name: "Show" }), strip.getByRole("button", { name: "Close the strip" })];
      expect((await show.boundingBox())!.y, "✕ beside Show").toBeCloseTo((await close.boundingBox())!.y, 0);
      await expect(strip.getByRole("button")).toHaveText(["Show", ""]);
      // D17 U4 B (board 7.1): first in the right column, above the Item panel and Needs you.
      const column = page.getByRole("region", { name: "Question" });
      await expect(column.locator("[data-part=right-column] > :first-child")).toHaveAttribute("data-part", "next-day");
      const panelTop = (await column.locator("[data-part=tldr]").boundingBox())?.y;
      if (panelTop !== undefined) {
        expect((await strip.boundingBox())!.y, "the strip above the Item panel").toBeLessThan(panelTop);
      }
      await checkAndSave(page, "the next-day strip", `${shots}next-day.png`, { part: strip });
      if (!narrow) {
        await checkAndSave(page, "the next-day strip above Needs you", `${shots}next-day-column.png`, { view: true });
      }
      await strip.getByRole("button", { name: "Show" }).click();
      await expect(strip).toHaveCount(0);
      const chips = page.getByRole("radiogroup", { name: "Show" });
      await expect(chips.getByRole("radio", { checked: true })).toHaveAccessibleName("while away · 4");
      await expect(page.getByTestId("hive").locator("[data-action=select]")).toHaveCount(4);
      // The sample agrees with itself: the cells after Show are the strip's counts, 2 merged, 1 needs you, 1 blocked.
      const words = await page
        .getByTestId("hive")
        .locator(".cell", { has: page.locator("[data-action=select]") })
        .evaluateAll((cells) => cells.map((cell) => [cell.getAttribute("data-word"), cell.getAttribute("data-group"), cell.querySelector("[data-action=select]")?.getAttribute("data-item")]));
      expect(words, "the four cells").toHaveLength(4);
      expect(words.filter(([word]) => word === "MERGED"), "2 merged").toHaveLength(2);
      expect(words.filter(([, group]) => group === "needs-you"), "1 needs you").toHaveLength(1);
      expect(words.filter(([word]) => word === "BLOCKED"), "1 blocked").toHaveLength(1);
      await calm(page);
      await checkAndSave(page, "the hive after Show", `${shots}next-day-shown.png`, { part: page.getByTestId("hive") });
    });
  });
}

/*
 * Bounded resources (board 0.1, approved 4 Dec): a machine whose free disk or memory is under the floor holds new work.
 * The cell is HELD with board 0.1's reason word, DISK FULL or LOW MEMORY, in the slate ring with no hatch and no motion;
 * both words fit a phone's cell whole. In "What holds work now" each row is its cell, its title with the Item's own line
 * under it (the maintainer's decision (a)), the batch and the word. Each viewport saves `cell-held-disk-full.png`,
 * `cell-held-low-memory.png` and `holds-room.png`.
 */
const ROOM_HOLDS = [
  { item: "acme-demo-33", reason: "waits for free disk on Build box", wait: "disk" },
  { item: "acme-demo-34", reason: "waits for free memory on This machine", wait: "memory" },
] as const;

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  test.describe(`the room holds of board 0.1 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("DISK FULL and LOW MEMORY: HELD in the slate ring, no hatch, the line under the title", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "setHolds", [...ROOM_HOLDS]);
      for (const [id, word, name] of [
        ["acme-demo-33", "DISK FULL", "disk-full"],
        ["acme-demo-34", "LOW MEMORY", "low-memory"],
      ] as const) {
        const hex = page.getByTestId(`hex-${id}`);
        const cell = page.locator(".cell", { has: hex });
        await expect(cell).toHaveAttribute("data-word", "HELD");
        await expect(cell).toHaveAttribute("data-sub", word);
        await expect(hex).toHaveAttribute("aria-label", new RegExp(`^HELD · ${word}, ${id}, `));
        // Board 0.1: the slate ring, the muted word, no hatch (HELD · PAUSED's alone).
        await expect(cell.locator(".cell-ring")).toHaveCSS("stroke", SLATE);
        await expect(cell.locator(".cell-hatch")).toHaveCount(0);
        await expect(cell.locator("[data-part=sub]")).toHaveCSS("color", MUTED);
        // The word is whole on every size: both are short enough for a phone's cell.
        await expect(cell.locator("[data-part=sub]")).toHaveText(word, { useInnerText: true });
        const [subBox, hexBox] = await Promise.all([cell.locator("[data-part=sub]").boundingBox(), hex.boundingBox()]);
        expect(subBox!.height, "the word on one line").toBeLessThanOrEqual(16);
        expect(subBox!.x).toBeGreaterThanOrEqual(hexBox!.x);
        expect(subBox!.x + subBox!.width).toBeLessThanOrEqual(hexBox!.x + hexBox!.width);
        await cell.scrollIntoViewIfNeeded();
        await calm(page);
        await checkAndSave(page, `cell ${word}`, `${shots}cell-held-${name}.png`, { part: cell });
      }

      await openSettings(page, "limits");
      const holds = page.locator("[data-part=settings-dialog] [data-part=limits] [data-part=holds-now]");
      await expect(holds.locator("[data-hold] [data-part=hold-title]")).toHaveText(["#33 Add a dark theme to the orders list", "#34 Translate the order emails"]);
      await expect(holds.locator("[data-hold] [data-part=hold-line]")).toHaveText(["waits for free disk on Build box", "waits for free memory on This machine"]);
      await expect(holds.locator("[data-hold] [data-part=hold-reason]")).toHaveText(["DISK FULL", "LOW MEMORY"]);
      // Board 0.1's `.ev`: the line muted, smaller than the title on a desktop, under it.
      const line = holds.locator("[data-hold] [data-part=hold-line]").first();
      await expect(line).toHaveCSS("color", MUTED);
      await expect(line).toHaveCSS("font-size", narrow ? "14px" : "12px");
      const [titleBox, lineBox] = await Promise.all([holds.locator("[data-hold] [data-part=hold-title]").first().boundingBox(), line.boundingBox()]);
      expect(lineBox!.y, "the line under the title").toBeGreaterThanOrEqual(titleBox!.y + titleBox!.height - 0.5);
      expect(Math.abs(lineBox!.x - titleBox!.x), "the line starts where the title starts").toBeLessThan(1);
      await holds.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "What holds work now, room", `${shots}holds-room.png`, { part: holds });
    });
  });
}

/*
 * Bounded resources (boards 0.1, 3.9 and 5.16, approved 4 Dec): each machine bounds its builds at once (Auto, 1 … 8)
 * and its model calls at once (1 to 8). A build or a call that finds no free place waits: its cell is HELD with board
 * 0.1's BUILD PLACE or MODEL PLACE in the slate ring, no hatch, and "What holds work now" shows the Item's line under its
 * title. Each machine card (board 3.9) steps both under agents at once, builds' Auto with its number, "Auto (3)", and
 * its hint; Limits and usage (board 5.16) has a row of both per machine and the note under them. Each viewport saves
 * `cell-held-build-place.png`, `cell-held-model-place.png`, `holds-places.png`, `machine-card-places.png`,
 * `limits-places.png` and `limits-places-staged.png`; a setup read that waits for a model place (fix round 1, I1) saves
 * `cell-held-setup-model-place.png` and `holds-setup-model-place.png`.
 */
const PLACE_HOLDS = [
  { item: "acme-demo-33", reason: "waits for a build place on Build box", wait: "buildPlace" },
  { item: "acme-demo-34", reason: "waits for a model place on This machine", wait: "callPlace" },
] as const;

/** Board 3.9 and 5.16's machines: this one on Auto (3 for its memory), and the build box at 1 build at once. */
const PLACE_HOSTS: HostView[] = [
  { ...HOSTS[0]!, buildsAuto: 3 },
  { ...LOCAL_HOST, name: "build-box", kind: { type: "ssh", alias: "build-box" }, buildsAuto: 4, settings: { ...LOCAL_HOST.settings, buildsAtOnce: 1, callsAtOnce: 4 } },
];

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  test.describe(`the build and model places of boards 0.1, 3.9 and 5.16 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("BUILD PLACE and MODEL PLACE: HELD in the slate ring, no hatch, the line under the title", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "setHolds", [...PLACE_HOLDS]);
      for (const [id, word, name] of [
        ["acme-demo-33", "BUILD PLACE", "build-place"],
        ["acme-demo-34", "MODEL PLACE", "model-place"],
      ] as const) {
        const hex = page.getByTestId(`hex-${id}`);
        const cell = page.locator(".cell", { has: hex });
        await expect(cell).toHaveAttribute("data-word", "HELD");
        await expect(cell).toHaveAttribute("data-sub", word);
        await expect(hex).toHaveAttribute("aria-label", new RegExp(`^HELD · ${word}, ${id}, `));
        // Board 0.1: the slate ring, the muted word, no hatch, no motion.
        await expect(cell.locator(".cell-ring")).toHaveCSS("stroke", SLATE);
        await expect(cell.locator(".cell-hatch")).toHaveCount(0);
        await expect(cell.locator("[data-part=sub]")).toHaveCSS("color", MUTED);
        await expect(cell.locator("[data-part=sub]")).toHaveText(word, { useInnerText: true });
        const [subBox, hexBox] = await Promise.all([cell.locator("[data-part=sub]").boundingBox(), hex.boundingBox()]);
        expect(subBox!.height, "the word on one line").toBeLessThanOrEqual(16);
        expect(subBox!.x).toBeGreaterThanOrEqual(hexBox!.x);
        expect(subBox!.x + subBox!.width).toBeLessThanOrEqual(hexBox!.x + hexBox!.width);
        await cell.scrollIntoViewIfNeeded();
        await calm(page);
        await checkAndSave(page, `cell ${word}`, `${shots}cell-held-${name}.png`, { part: cell });
      }

      await openSettings(page, "limits");
      const holds = page.locator("[data-part=settings-dialog] [data-part=limits] [data-part=holds-now]");
      await expect(holds.locator("[data-hold] [data-part=hold-line]")).toHaveText(["waits for a build place on Build box", "waits for a model place on This machine"]);
      await expect(holds.locator("[data-hold] [data-part=hold-reason]")).toHaveText(["BUILD PLACE", "MODEL PLACE"]);
      await expect(holds.locator("[data-hold] [data-part=hold-line]").first()).toHaveCSS("color", MUTED);
      await holds.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "What holds work now, places", `${shots}holds-places.png`, { part: holds });
    });

    // Fix round 1 (I1): acme/api's setup read waits for a model place, so its two Items are HELD · MODEL PLACE, not
    // HELD · SETUP, and their lines in "What holds work now" name the machine.
    test("a setup read that waits for a model place: its Items are HELD · MODEL PLACE", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      const reason = "waits for a model place on This machine";
      await devHook(page, "setHolds", [
        { item: "acme-api-35", reason, wait: "callPlace" },
        { item: "acme-api-36", reason, wait: "callPlace" },
      ]);
      for (const id of ["acme-api-35", "acme-api-36"]) {
        const hex = page.getByTestId(`hex-${id}`);
        const cell = page.locator(".cell", { has: hex });
        await expect(cell).toHaveAttribute("data-word", "HELD");
        await expect(cell).toHaveAttribute("data-sub", "MODEL PLACE");
        await expect(cell.locator(".cell-ring")).toHaveCSS("stroke", SLATE);
        await expect(cell.locator(".cell-hatch")).toHaveCount(0);
        await expect(cell.locator("[data-part=sub]")).toHaveText("MODEL PLACE", { useInnerText: true });
      }
      const cell = page.locator(".cell", { has: page.getByTestId("hex-acme-api-35") });
      await cell.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "cell setup read, model place", `${shots}cell-held-setup-model-place.png`, { part: cell });

      await openSettings(page, "limits");
      const holds = page.locator("[data-part=settings-dialog] [data-part=limits] [data-part=holds-now]");
      await expect(holds.locator("[data-hold] [data-part=hold-line]")).toHaveText([reason, reason]);
      await expect(holds.locator("[data-hold] [data-part=hold-reason]")).toHaveText(["MODEL PLACE", "MODEL PLACE"]);
      await holds.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "What holds work now, a setup read's model place", `${shots}holds-setup-model-place.png`, { part: holds });
    });

    test("board 3.9: a machine card steps builds at once from Auto and model calls at once", async ({ page, hud }) => {
      await hud.open(FIXTURE);
      await devHook(page, "setHosts", PLACE_HOSTS);
      await openSettings(page, "hosts");
      const here = page.locator('[data-machine="This machine"]');
      const box = page.locator('[data-machine="build-box"]');
      await expect(here.getByRole("spinbutton", { name: "builds at once" })).toHaveValue("Auto (3)");
      await expect(here.getByRole("spinbutton", { name: "model calls at once" })).toHaveValue("4");
      await expect(here.locator("[data-part=builds-hint]")).toHaveText("Auto, 1 … 8");
      await expect(box.getByRole("spinbutton", { name: "builds at once" })).toHaveValue("1");
      await expect(box.locator("[data-part=builds-hint]")).toHaveText("at 1, − gives Auto (4)");
      // Under agents at once, in board 3.9's order: agents, builds, model calls.
      const tops = await Promise.all(["agents at once", "builds at once", "model calls at once"].map(async (name) => (await here.getByRole("spinbutton", { name }).boundingBox())!.y));
      expect(tops, "agents, then builds, then model calls").toEqual([...tops].sort((a, b) => a - b));
      // "Auto (3)" is whole in its box.
      const fits = await here.getByRole("spinbutton", { name: "builds at once" }).evaluate((input) => input.scrollWidth <= input.clientWidth);
      expect(fits, "Auto (3) fits its box").toBe(true);
      await here.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "a machine card's places", `${shots}machine-card-places.png`, { part: here });
    });

    test("board 5.16: builds and model calls at once, a row per machine, and the note", async ({ page, hud }) => {
      await hud.open(FIXTURE);
      await devHook(page, "setHosts", PLACE_HOSTS);
      await openSettings(page, "limits");
      const places = page.locator("[data-part=settings-dialog] [data-part=limits] [data-part=places-at-once]");
      await expect(places.locator("[data-places]")).toHaveCount(2);
      await expect(places.locator('[data-places="This machine"]').getByRole("spinbutton", { name: "builds at once" })).toHaveValue("Auto (3)");
      await expect(places.locator('[data-places="build-box"]').getByRole("spinbutton", { name: "builds at once" })).toHaveValue("1");
      await expect(places.locator('[data-places="build-box"]').getByRole("spinbutton", { name: "model calls at once" })).toHaveValue("4");
      await expect(places.locator("[data-part=places-note]")).toHaveText(
        "Builds at once: Auto, 1 … 8. Auto shows its number (memory ÷ 4 GB). At 1, − goes back to Auto. Model calls at once: 1 to 8.",
      );
      await expect(places.locator("[data-part=places-note]")).toHaveCSS("color", MUTED);
      // Board 5.16 as drawn: this machine on Auto (3), the build box at 1.
      await places.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "Limits and usage, places", `${shots}limits-places.png`, { part: places });
      // At 1, − goes back to Auto, and the step waits for Apply: the value turns gold.
      await places.locator('[data-places="build-box"]').getByRole("button", { name: "Fewer builds at once on build-box" }).click();
      await expect(places.locator('[data-places="build-box"]').getByRole("spinbutton", { name: "builds at once" })).toHaveValue("Auto (4)");
      await expect(places.locator('[data-places="build-box"]').getByRole("spinbutton", { name: "builds at once" })).toHaveCSS("color", GOLD);
      await calm(page);
      await checkAndSave(page, "Limits and usage, places staged", `${shots}limits-places-staged.png`, { part: places });
    });
  });
}

/*
 * Bounded resources Task 14 (board 3.13, approved 4 Dec): Settings › Machines › Resources, what Jarvis made on each
 * machine and what the sweep finds there (the parity fixture's `resources`). This machine has a thing in each of the
 * seven groups (a kept worktree, a thing not in the record, a leftover), build-box is read with one kept worktree, no
 * Docker and its free disk under the floor (its room line red, and why), and nas is unknown on a dashed red edge. The
 * panel holds no button: it only reports. A model call of no Item that waits for a model place (`callHolds`, Ruling R11)
 * shows under its machine with board 0.1's MODEL PLACE in the held word. Each viewport saves `resources-<n>.png`, the
 * page a screenful at a time from its top (board 3.13's phone frames), and `resources-model-calls.png`.
 */
const RESOURCE_HOSTS: HostView[] = [
  { ...HOSTS[0]!, room: { diskFreeGb: 120, memoryFreeTenthsGb: 91, low: null, floorTenthsGb: null } },
  { ...LOCAL_HOST, name: "build-box", kind: { type: "ssh", alias: "build-box" }, room: { diskFreeGb: 8, memoryFreeTenthsGb: 52, low: "disk", floorTenthsGb: 100 } },
  {
    ...LOCAL_HOST,
    name: "nas",
    kind: { type: "ssh", alias: "nas" },
    state: { type: "unreachable", since: "2026-10-29T18:02:00.000Z", reason: "ssh: connect to host nas port 22: Connection timed out" },
    probe: null,
    auth: null,
    clones: [],
    cloneRoots: [],
  },
];

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  test.describe(`the resource panel of board 3.13 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("each machine's groups in the board's order, its room line, an unknown machine, and no button", async ({ page, hud }) => {
      await hud.open(FIXTURE);
      await devHook(page, "setHosts", RESOURCE_HOSTS);
      await openSettings(page, "hosts");
      const dialog = page.locator("[data-part=settings-dialog]");
      const section = dialog.locator("[data-part=hosts]");
      await section.getByRole("radio", { name: /Resources/ }).click();
      await expect(section.getByText("What Jarvis made on each machine, and what it finds there. This panel only reports. It removes nothing.")).toBeVisible();
      const panel = section.locator("[data-part=resources]");
      await expect(panel.locator("[data-part=resources-read]")).toHaveText(/^Read \d\d:\d\d · Jarvis reads each machine again every 15 min$/);
      const machine = (name: string) => panel.locator(`[data-part=resource-machine][data-machine="${name}"]`);
      await expect(machine("This machine").locator("[data-part=group-label]")).toHaveText([
        "Sessions · 2",
        "Worktrees · 3 · 4.6 GB",
        "Servers and ports · 2",
        "Processes in worktrees · 2",
        "Containers · 1",
        "Not in Jarvis's record · 2",
        "Leftovers · 1",
      ]);
      await expect(machine("This machine").locator("[data-part=room]")).toHaveText("Room120 GB free · 9.1 GB memory free");
      // Board 3.13's cyan word on a session at work; the kept worktree's chip, size and folder.
      await expect(machine("This machine").locator("[data-group=sessions] [data-part=word]").first()).toHaveCSS("color", "rgb(79, 216, 255)");
      const kept = machine("This machine").locator('[data-group=worktrees] [data-line="/home/user/src/demo/.claude/worktrees/gh-206"]');
      await expect(kept.locator("[data-part=chip]")).toHaveText("kept · 16 days");
      await expect(kept.locator("[data-part=size]")).toHaveText("2.3 GB");
      await expect(kept.locator("[data-part=path]")).toHaveText("/home/user/src/demo/.claude/worktrees/gh-206");
      // Fix round 1 (Ruling R18): each port's server by its kind; a container's image and state from Docker.
      await expect(machine("This machine").locator("[data-group=ports] [data-part=text]")).toHaveText(["dev server", "QA server"]);
      const container = machine("This machine").locator("[data-group=containers] [data-line]");
      await expect(container.locator("[data-part=text], [data-part=aside], [data-part=word]")).toHaveText(["demo-db-1 postgres", "gh-12 · #12", "running"]);
      await expect(container.locator("[data-part=note]")).toHaveCSS("color", MUTED);
      await expect(machine("This machine").locator("[data-group=unnamed] [data-part=group-note]")).toHaveText("Listed only. Jarvis never removes a thing that its record does not name.");
      await expect(machine("This machine").locator("[data-group=leftovers] [data-part=chip]")).toHaveText("ended 2 days ago");
      // build-box: its free disk under the floor in red, and why; each empty group in the board's words.
      await expect(machine("build-box").locator("[data-part=room-disk]")).toHaveCSS("color", RED);
      await expect(machine("build-box").locator("[data-part=room-note]")).toHaveText("Free disk is under the floor (10 GB). New work on build-box waits: DISK FULL. Running work goes on.");
      await expect(machine("build-box").locator("[data-part=group-empty]")).toHaveText(["None", "None", "None", "Docker is not on this machine.", "Nothing", "Nothing left behind"]);
      // nas: unknown, never absent, on board 0.1's MACHINE DOWN red-dim edge, dashed.
      await expect(machine("nas").locator("[data-part=unreachable]")).toHaveText("Jarvis cannot reach this machine");
      await expect(machine("nas").locator("[data-part=unreachable]")).toHaveCSS("color", RED);
      await expect(machine("nas")).toHaveCSS("border-top-style", "dashed");
      await expect(machine("nas")).toHaveCSS("border-top-color", "rgb(184, 67, 77)");
      await expect(machine("nas").locator("[data-part=unknown-detail]")).toHaveText(/^What Jarvis made on nas is unknown until it answers\. Jarvis tries again by itself\. Last read: yesterday \d\d:\d\d\.$/);
      await expect(machine("nas").locator("[data-part=group-label]")).toHaveCount(0);
      // It only reports (Task 16 adds the removal).
      await expect(panel.getByRole("button")).toHaveCount(0);
      // Four groups abreast on a desktop, one under the other on a phone (board 3.13).
      const tops = await machine("This machine").locator("[data-part=group-label]").evaluateAll((labels) => labels.slice(0, 4).map((label) => Math.round(label.getBoundingClientRect().top)));
      if (narrow) {
        expect(tops, "one group under the other").toEqual([...tops].sort((a, b) => a - b));
        expect(new Set(tops).size, "one group under the other").toBe(4);
      } else {
        expect(new Set(tops).size, "four groups abreast").toBe(1);
      }
      await calm(page);
      // The page a screenful at a time, from its top: the dialog scrolls inside itself.
      await scrollOn(dialog, true);
      for (let screenful = 1; screenful <= 6; screenful += 1) {
        await checkAndSave(page, `resources ${screenful}`, `${shots}resources-${screenful}.png`, { view: true });
        if (!(await scrollOn(dialog, false))) {
          break;
        }
      }

      // Ruling R11: a setup read that waits for a model place on build-box, under its sessions with MODEL PLACE.
      await devHook(page, "setCallHolds", [{ what: "setup", repo: "acme/site", host: "build-box", reason: "waits for a model place on build-box", wait: "callPlace" }]);
      const calls = machine("build-box").locator("[data-group=calls]");
      await expect(calls.locator("[data-part=group-label]")).toHaveText("Model calls · 1");
      await expect(calls.locator("[data-part=lead], [data-part=text], [data-part=word]")).toHaveText(["setup", "acme/site", "MODEL PLACE"]);
      await expect(calls.locator("[data-part=word]")).toHaveCSS("color", MUTED);
      await machine("build-box").scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "resources, a model call that waits", `${shots}resources-model-calls.png`, { part: machine("build-box") });
    });
  });
}

/*
 * Bounded resources Task 14, fix round 1 (I2; board 3.9's DECIDED note of 4 Dec): every machine card in Settings
 * shows its room line, ticked or not. This machine, unticked, has it on its own ruled row under "Jarvis runs here";
 * build-box, ticked, has it in the column beside its steppers, its free disk red under the floor and why under it; nas,
 * never read, says "Not read yet". Each viewport saves `machine-cards-<n>.png` (each screenful of the cards) and
 * `machine-card-room.png` (build-box's card).
 */
const ROOM_CARD_HOSTS: HostView[] = [
  { ...RESOURCE_HOSTS[0]!, settings: { ...RESOURCE_HOSTS[0]!.settings, agents: false }, room: { diskFreeGb: 310, memoryFreeTenthsGb: 64, low: null, floorTenthsGb: null } },
  RESOURCE_HOSTS[1]!,
  RESOURCE_HOSTS[2]!,
];

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  test.describe(`the machine cards' room lines of board 3.9 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("every machine shows its room line, ticked or not, red under a floor with why", async ({ page, hud }) => {
      await hud.open(FIXTURE);
      await devHook(page, "setHosts", ROOM_CARD_HOSTS);
      await openSettings(page, "hosts");
      const dialog = page.locator("[data-part=settings-dialog]");
      const card = (name: string) => dialog.locator(`[data-kind=host][data-machine="${name}"]`);
      // Unticked: its own row under a rule, after its line.
      const here = card("This machine");
      await expect(here.locator("[data-part=machine-columns]")).toHaveCount(0);
      await expect(here.locator("[data-part=room]")).toHaveText("Room310 GB free · 6.4 GB memory free");
      await expect(here.locator("[data-part=room]")).toHaveCSS("border-top-width", "1px");
      // Ticked: beside its steppers on a desktop, under them on a phone; the disk red, and why.
      const box = card("build-box");
      const columns = box.locator("[data-part=machine-columns]");
      await expect(columns.locator("[data-part=room]")).toHaveText("Room8 GB free · 5.2 GB memory free");
      await expect(columns.locator("[data-part=room-disk]")).toHaveCSS("color", RED);
      await expect(columns.locator("[data-part=room-memory]")).not.toHaveCSS("color", RED);
      await expect(columns.locator("[data-part=room-note]")).toHaveText("Free disk is under the floor (10 GB). New work on build-box waits: DISK FULL. Running work goes on.");
      await expect(columns.locator("[data-part=room-note]")).toHaveCSS("color", MUTED);
      const [steppers, room] = await columns.locator(":scope > div").evaluateAll((parts) => parts.map((part) => part.getBoundingClientRect().toJSON() as DOMRect));
      if (narrow) {
        expect(room!.top, "the room line under the steppers").toBeGreaterThanOrEqual(steppers!.bottom);
      } else {
        expect(room!.left, "the room line beside the steppers").toBeGreaterThan(steppers!.right);
      }
      // nas: never read.
      await expect(card("nas").locator("[data-part=room]")).toHaveText("RoomNot read yet");
      await calm(page);
      await scrollOn(dialog, true);
      for (let screenful = 1; screenful <= 6; screenful += 1) {
        await checkAndSave(page, `machine cards ${screenful}`, `${shots}machine-cards-${screenful}.png`, { view: true });
        if (!(await scrollOn(dialog, false))) {
          break;
        }
      }
      await box.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "a machine card's room line", `${shots}machine-card-room.png`, { part: box });
    });
  });
}

/*
 * User-flow P3 Task 17 (boards 5.16 and 6.6, D10, D16): Settings › Limits and usage (agents at once on each machine,
 * the two meters, the two rules with one off, the rate card's threshold, What holds work now) and the Item panel's Stop the agent. Each viewport
 * saves `settings-limits-<n>.png` (each screenful of the section) and `panel-stop-agent.png`.
 */
/** What holds work now as the engine says it (Task 17 M1, Ruling R43): its sentence and its reason. */
const HOLDS = [
  { item: "acme-demo-33", reason: "waits for a free agent place on This machine", wait: "agent" },
  { item: "acme-demo-34", reason: "usage above 95 %: starts wait", wait: "usage" },
  { item: "acme-demo-39", reason: "waits for a free agent place on This machine", wait: "agent" },
  { item: "acme-demo-109", reason: "Build box is down", wait: "machineDown" },
] as const;

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  test.describe(`Limits and usage and Stop the agent of boards 5.16 and 6.6 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("Limits and usage: agents at once per machine, the meters, a rule off and what holds work now", async ({ page, hud }) => {
      await openParity(page, hud, false);
      await devHook(page, "setHolds", [...HOLDS]);
      await openSettings(page, "limits");
      const dialog = page.locator("[data-part=settings-dialog]");
      const section = dialog.locator("[data-part=limits]");
      await expect(section).toBeVisible();
      // Agents at once on each machine, as a stepper.
      await expect(section.getByRole("spinbutton", { name: "Agents at once on This machine" })).toHaveValue("2");
      await expect(section.getByRole("spinbutton", { name: "Agents at once on Build box" })).toHaveValue("1");
      // The two meters, each its percent and its reset; the accent fill.
      await expect(section.getByRole("meter", { name: "5 hours" })).toHaveAttribute("aria-valuenow", "64");
      await expect(section.getByRole("meter", { name: "7 days" })).toHaveAttribute("aria-valuenow", "38");
      await expect(section.locator("[data-part=resets]")).toHaveText([/^resets today \d\d:\d\d$/, /^resets \w{3} \d\d:\d\d$/]);
      await expect(section.locator("[data-part=track] > div").first()).toHaveCSS("background-color", CYAN);
      // The rules: the week's ask rule off (SET HERE), the hold rule on at 95 (DEFAULT).
      await expect(section.getByRole("switch", { name: "Ask before a start" })).toHaveAttribute("aria-checked", "false");
      await expect(section.getByRole("switch", { name: "Hold all starts" })).toHaveAttribute("aria-checked", "true");
      await expect(section.getByRole("textbox", { name: "Hold all starts above, in percent" })).toHaveValue("95");
      // Issue #96: the new-work rule, on at 80 (DEFAULT).
      await expect(section.getByRole("switch", { name: "Hold new Items" })).toHaveAttribute("aria-checked", "true");
      await expect(section.getByRole("textbox", { name: "Hold new Items above, in percent" })).toHaveValue("80");
      await expect(section.locator("[data-rule] [data-part=source]")).toHaveText(["Set here", "Default", "Default"]);
      // The rate card's threshold (spec §5.4), the rules' row shape: "Ask before rating more than [10] Items", DEFAULT.
      const rate = section.locator("[data-part=rate-ask]");
      await expect(rate.getByRole("textbox", { name: "Ask before rating more than, in Items" })).toHaveValue("10");
      await expect(rate.locator("[data-part=unit]")).toHaveText("Items");
      await expect(rate.locator("[data-part=source]")).toHaveText("Default");
      // What holds work now: each held Item's cell, title, batch and reason.
      await expect(section.locator("[data-part=holds-count]")).toHaveText("4 Items");
      await expect(section.locator("[data-hold] [data-part=hold-title]")).toHaveText(["#33 Add a dark theme to the orders list", "#34 Translate the order emails", "#39 Paginate the order export", "#109 Remove the old CSV export endpoint"]);
      await expect(section.locator("[data-hold] [data-part=hold-batch]")).toHaveText(["iteration 12", "iteration 12", "iteration 12", "loose"]);
      // D17 U8 A: the batch a neutral tag, muted capitals as the card heads'.
      await expect(section.locator("[data-hold] [data-part=hold-batch]").first()).toHaveCSS("text-transform", "uppercase");
      await expect(section.locator("[data-hold] [data-part=hold-batch]").first()).toHaveCSS("color", MUTED);
      if (narrow) {
        // D17 U6 A: on a phone a rule row is its name with its chip at the right, then the switch and the number on one line.
        for (const rule of await section.locator("[data-rule]").all()) {
          const [name, chip, toggle, field] = await Promise.all(
            ["[data-part=label]", "[data-part=source]", "[role=switch]", "input"].map(async (part) => (await rule.locator(part).first().boundingBox())!),
          );
          const middle = (box: { y: number; height: number }) => box.y + box.height / 2;
          expect(Math.abs(middle(chip!) - middle(name!)), "the chip on the name's line").toBeLessThan(name!.height);
          expect(Math.abs(middle(toggle!) - middle(field!)), "the switch and the number on one line").toBeLessThan(8);
        }
        // The rate card's threshold: its chip on its name's line too, the number under it.
        const [name, chip, field] = await Promise.all(["[data-part=label]", "[data-part=source]", "input"].map(async (part) => (await rate.locator(part).first().boundingBox())!));
        const middle = (box: { y: number; height: number }) => box.y + box.height / 2;
        expect(Math.abs(middle(chip!) - middle(name!)), "the rate row's chip on its name's line").toBeLessThan(name!.height);
        expect(field!.y, "the rate row's number under its name").toBeGreaterThanOrEqual(name!.y + name!.height);
      }
      await expect(section.locator("[data-hold] [data-part=hold-reason]")).toHaveText(["NO FREE MACHINE", "USAGE", "NO FREE MACHINE", "NO FREE MACHINE"]);
      await expect(section.locator("[data-hold] .cell").first()).toHaveAttribute("data-word", "HELD");
      // Nothing wider than the section.
      const overflow = await section.evaluate((element) => [...element.querySelectorAll("*")].filter((child) => child.getBoundingClientRect().right > element.getBoundingClientRect().right + 0.5).length);
      expect(overflow, "nothing sticks out of the section").toBe(0);
      await calm(page);
      // No stale screenful of an earlier, longer run stays beside these (review M6).
      for (const old of readdirSync(shots).filter((name) => name.startsWith("settings-limits-"))) {
        rmSync(`${shots}${old}`);
      }
      await scrollOn(dialog, true);
      for (let screenful = 1; screenful <= 4; screenful += 1) {
        await checkAndSave(page, `Limits and usage ${screenful}`, `${shots}settings-limits-${screenful}.png`, { view: true });
        if (!(await scrollOn(dialog, false))) {
          break;
        }
      }
    });

    test("the Item panel of a working agent: Retry, Skip and Stop the agent (board 5.14), its line while paused (board 6.6)", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      // Board 6.6 is the paused screen: Pause lets the agents finish their step, and the panel says how to stop one now.
      await devHook(page, "apply", { workspace: { paused: { at: "2026-10-30T09:58:00.000Z" } } });
      await page.getByTestId("hex-acme-demo-12").click();
      const panel = page.getByRole("region", { name: "Feature" }).filter({ hasText: "Add a search box to the orders list" });
      // Board 5.14 (Ruling R29): four commands in one row, Message the agent first in the plain look, Retry and Skip dim,
      // Stop the agent red; the history head holds no message toggle.
      const commands = panel.locator("[data-part=item-commands] button");
      await expect(commands).toHaveText(["Message the agent", "Retry", "Skip", "Stop the agent"]);
      await expect(commands.first()).toHaveCSS("border-top-color", CYAN);
      await expect(panel.locator("[data-action=toggle-history]").locator("..").locator("[data-action=toggle-message]")).toHaveCount(0);
      if (!narrow) {
        const tops = await commands.evaluateAll((all) => new Set(all.map((each) => Math.round(each.getBoundingClientRect().top))).size);
        expect(tops, "the four commands on one line").toBe(1);
      }
      const stop = panel.getByRole("button", { name: "Stop the agent" });
      await expect(stop).toHaveCSS("color", RED);
      await expect(panel.locator("[data-part=stop-note]")).toHaveText("To stop one agent now: Stop the agent, here in the Item panel.");
      if (narrow) {
        expect((await stop.boundingBox())!.height, "a touch target").toBeGreaterThanOrEqual(44);
      }
      // Parity M3: each command's words on one line.
      for (const command of await commands.all()) {
        await expectOneLine(command);
      }
      // Parity M5 (boards 5.14, 5.1, 4.5): under the title the issue, its repository and its batch, in muted capitals.
      const chips = panel.locator("[data-part=item-chips]");
      await expect(chips.locator("[data-part=repo]")).toHaveText("acme/demo");
      await expect(chips.locator("[data-part=batch]")).toHaveText("epic #40");
      await expect(chips.locator("[data-part=batch]")).toHaveCSS("text-transform", "uppercase");
      await stop.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "the Item panel with Stop the agent", `${shots}panel-stop-agent.png`, { part: panel });
    });

    // Review M9: the right column with a working agent selected and its card, the first Needs-you card in view (R27).
    test("the right column with a working agent selected and its card", async ({ page, hud }) => {
      test.skip(narrow, "a phone stacks the panel and the cards in one scroll");
      await openParity(page, hud, false);
      await page.getByTestId("hex-acme-demo-15").click();
      const panel = page.getByRole("region", { name: "Feature" }).filter({ hasText: "Fix the login redirect" });
      await expect(panel.locator("[data-part=item-commands] button")).toHaveText(["Message the agent", "Retry", "Skip", "Stop the agent"]);
      await page.locator("[data-part=right-column]").evaluate((element) => element.scrollTo({ top: 0 }));
      const firstCard = page.locator("[data-part=question] > article").first();
      expect((await firstCard.boundingBox())!.y, "the first Needs-you card starts on screen").toBeLessThan(page.viewportSize()!.height - 120);
      await calm(page);
      await checkAndSave(page, "the right column with a working agent selected", `${shots}column-working-agent.png`, { view: true });
    });
  });
}

/**
 * User-flow P4 Task 15 (boards 3.6, 3.7, 3.8; D22, D23): acme/site's Flows tab's tools row, and each tool's page in
 * place of the step list: Preview on an issue (board 3.7's rows: Will run cyan, Will ask you gold, Skipped neutral with
 * its reason, the gold "moments need you" line), Compare with default and History (board 3.7's panel with board 3.8's
 * lines), Export (the file's text with Copy and Save) and Import (board 3.8's lines, each new command in mono, before
 * it is staged); and the flow file's card (board 3.8), the first and a changed one. Each viewport saves
 * `settings-flow-<tool>.png` (with Export's Copy and Save, and Import's new commands, Stage and its staged note) and
 * `card-flow-file.png`, `card-flow-file-changed.png`. Part 2 (Ruling R9): Import and Restore show the engine's answer
 * before the Yes (`settings-flow-import*.png` with a flow left out, `settings-flow-restore.png`), Save to the
 * repository's page and answers (`settings-flow-save-page.png`, `-save.png`, `-save-held.png`, `-save-refused.png`), and the card with a flow left
 * out and a removed file (`card-flow-file-left-out.png`, `card-flow-file-removed.png`).
 */
const FLOW_FILE_ID = "flow-file-acme--site-1";
const FLOW_FILE = {
  kind: "flowFile",
  item: null,
  repo: "acme/site",
  blob: "3f9a2c1d4e5f60718293a4b5c6d7e8f901234567",
  changes: [
    { key: "feature.own", step: "o1", from: null, to: "Command · pnpm audit --prod after Implement" },
    { key: "feature.review.options.fixRounds", step: "review", from: "2", to: "3" },
    { key: "feature.qa.on", step: "qa", from: "off", to: "on" },
  ],
  newCommands: ["pnpm audit --prod"],
  leftOut: [],
  first: true,
  askedAt: "2026-10-30T09:59:00.000Z",
};
const IMPORTED = JSON.stringify(
  {
    jarvis: 1,
    flows: {
      feature: {
        steps: { review: { options: { kind: "review", reviewers: [{ kind: "claude", class: null, effort: null }], blocksOn: ["critical", "important"], fixRounds: 3, focus: null } } },
        own: [{ id: "o9", point: "beforePr", kind: { kind: "command", command: "pnpm db:check" }, name: "Check the schema", settings: { on: true, decides: "automatic", runWhen: { kind: "always" }, ifFails: "stop", options: { kind: "none" } } }],
      },
      // Off in My defaults too: no change over every layer.
      "quick-fix": { steps: { qa: { on: false } } },
      // The id of acme/site's own "Docs only", with another kind: the engine leaves it out and names it (Ruling R36).
      f1: { name: "Spikes", kind: "research" },
    },
  },
  null,
  2,
);

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  test.describe(`The flow tools and the flow file of boards 3.7 and 3.8 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("the tools row opens Preview, Compare, History, Export and Import as pages", async ({ page, hud }) => {
      await openParity(page, hud, false);
      await devHook(page, "setIssues", { "acme/site": [{ ref: "acme/site#102", title: "Add CSV export", labels: [], assignee: null }] });
      await setFlowReplies(page, "tools");
      await openSettings(page, "repositories");
      const dialog = page.locator("[data-part=settings-dialog]");
      const section = dialog.locator("[data-part=repositories]");
      await section.locator('[data-repo-tab="acme/site"]').click();
      await section.getByRole("tab", { name: "Flows" }).click();
      const flows = section.locator('[data-repo="acme/site"] [data-repo-page=flows]');
      const tools = flows.locator("[data-part=flow-tools]");
      // On a phone the tools sit behind one Tools fold, closed at first (Ruling R43).
      if (narrow) {
        await expect(tools).toBeHidden();
        await flows.locator("[data-action=tools-fold]").click();
      }
      // Board 3.6's row: Changed here, the tools in cyan, the repository's file.
      await expect(tools.getByRole("button")).toHaveText(["Preview on an issue", "Compare with default", "History", "Import", "Export", "Save to the repository"]);
      await expect(tools.getByRole("button", { name: "History" })).toHaveCSS("color", CYAN);
      await expect(tools.locator("[data-part=repo-file]")).toHaveText("Repository file: none");
      await calm(page);
      await checkAndSave(page, "the tools row", `${shots}settings-flow-tools.png`, { part: tools });
      const tool = flows.locator("[data-part=flow-tool]");

      // Board 3.7: the preview of Feature on #102.
      await tools.getByRole("button", { name: "Preview on an issue" }).click();
      await tool.getByRole("textbox", { name: "Issue" }).fill("#102");
      await tool.getByRole("button", { name: "Preview" }).click();
      const rows = tool.getByRole("list", { name: "Feature on #102" });
      await expect(rows.locator("[data-verdict]")).toHaveCount(17);
      await expect(tool.getByRole("heading", { level: 3 })).toHaveText("#102 Add CSV export");
      await expect(rows.locator('[data-step="start"] [data-part=verdict]')).toHaveCSS("color", GOLD);
      await expect(rows.locator('[data-step="issue"] [data-part=verdict]')).toHaveCSS("color", CYAN);
      await expect(rows.locator('[data-step="o1"] [data-part=name]')).toHaveCSS("color", VIOLET);
      await expect(rows.locator('[data-step="o1"] [data-part=name]')).toHaveText(/^Yours · /);
      await expect(tool.locator("[data-part=needs-you]")).toHaveCSS("color", GOLD);
      await calm(page);
      await tool.evaluate((element) => element.scrollIntoView({ block: "start" }));
      await checkAndSave(page, "Preview on an issue", `${shots}settings-flow-preview.png`, { view: true });
      // Its end: the last rows and the gold line, in view.
      await tool.locator("[data-part=needs-you]").scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "Preview on an issue, its end", `${shots}settings-flow-preview-end.png`, { view: true });

      await tools.getByRole("button", { name: "Compare with default" }).click();
      await expect(tool.locator("[data-part=compare-lines] li").first()).toBeVisible();
      await calm(page);
      await tool.evaluate((element) => element.scrollIntoView({ block: "start" }));
      await checkAndSave(page, "Compare with default", `${shots}settings-flow-compare.png`, { view: true });

      await tools.getByRole("button", { name: "History" }).click();
      await expect(tool.locator("[data-part=version]").first()).toBeVisible();
      await calm(page);
      await tool.evaluate((element) => element.scrollIntoView({ block: "start" }));
      await checkAndSave(page, "History", `${shots}settings-flow-history.png`, { view: true });

      // Ruling R9: Restore shows the engine's change from now (board 3.8's lines) before the Yes. An older version first.
      await devHook(page, "take", [
        {
          id: "1793340000000-flows-site",
          kind: "flows",
          repo: "acme/site",
          layer: { shared: null, flows: { feature: { name: null, kind: null, steps: { qa: { on: false, decides: null, model: null, instructions: null, prompt: null, runWhen: null, ifFails: null, options: null } }, own: null } }, labelRules: null, deleted: [] },
          at: "2026-10-30T08:00:00.000Z",
          doneAt: "2026-10-30T08:00:00.000Z",
          note: null,
        } as unknown as InboxEntry,
      ]);
      // The engine's History and views with that version (`fixtures/flow-views.json`).
      await devHook(page, "setReply", { kind: "flows.history", outcome: { ok: true, result: PARITY_HISTORY_TWO } });
      await devHook(page, "setFlowCase", "parity-older-version");
      // The page reads History when it opens: Close, then open it again.
      await tool.getByRole("button", { name: "Close" }).click();
      await tools.getByRole("button", { name: "History" }).click();
      await expect(tool.locator("[data-part=version]")).toHaveCount(2);
      const older = tool.locator("[data-part=version]").nth(1);
      await older.getByRole("button", { name: "Restore this version" }).click();
      await expect(older.locator("[data-part=restore-lines] li").first()).toBeVisible();
      await expect(older.locator('[data-part=restore-lines] [data-mark="removed"]').first()).toBeVisible();
      await expect(older.getByRole("button", { name: "Stage the restore" })).toBeVisible();
      await expect(older.locator("[data-part=restore-caption]")).toHaveText(/^Restore · \d+ differences from now$/);
      await older.locator("[data-part=restore-preview]").scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "History, a restore's change from now", `${shots}settings-flow-restore.png`, { view: true });

      await tools.getByRole("button", { name: "Export" }).click();
      await expect(tool.locator("[data-part=export-text]")).toContainText('"jarvis": 1');
      await calm(page);
      await tool.evaluate((element) => element.scrollIntoView({ block: "start" }));
      await checkAndSave(page, "Export", `${shots}settings-flow-export.png`, { view: true });
      // Export's end: Copy and Save (a blob: URL the shell saves), in view.
      const save = tool.getByRole("link", { name: "Save" });
      await expect(save).toHaveAttribute("href", /^blob:/);
      await save.scrollIntoViewIfNeeded();
      await expect(tool.getByRole("button", { name: "Copy" })).toBeInViewport();
      await calm(page);
      await checkAndSave(page, "Export, Copy and Save", `${shots}settings-flow-export-save.png`, { view: true });

      // Minor 1 of the part-2 review: Import compares over every layer. My defaults switch Quick fix's Manual QA off and
      // the file does too: no line for it (the own layer alone would show one).
      await devHook(page, "take", [
        {
          id: "1793330000000-myDefaults-a",
          kind: "myDefaults",
          flows: { shared: null, flows: { "quick-fix": { name: null, kind: null, steps: { qa: { on: false, decides: null, model: null, instructions: null, prompt: null, runWhen: null, ifFails: null, options: null } }, own: null } }, labelRules: null, deleted: [] },
          at: "2026-10-30T07:00:00.000Z",
          doneAt: "2026-10-30T07:00:00.000Z",
          note: null,
        } as unknown as InboxEntry,
      ]);
      await devHook(page, "setFlowCase", "parity-import");
      // Board 3.8's lines before anything is staged: + the command, ~ the fix rounds; the new command in mono.
      await tools.getByRole("button", { name: "Import" }).click();
      await tool.getByRole("textbox", { name: "The flow file" }).fill(IMPORTED);
      await tool.getByRole("button", { name: "Read the file" }).click();
      await expect(tool.locator("[data-part=new-commands] li").filter({ hasText: /^pnpm db:check$/ })).toHaveCount(1);
      await expect(tool.locator("[data-part=left-out] li")).toHaveText(["Spikes in the file has the id of your flow Docs only, with another kind"]);
      await expect(tool.locator("[data-part=import-lines] li").filter({ hasText: "Quick fix · Manual QA" })).toHaveCount(0);
      await expect(tool.locator('[data-part=import-lines] [data-mark="added"] [data-part=mark]').first()).toHaveCSS("color", "rgb(91, 227, 154)");
      await calm(page);
      await tool.evaluate((element) => element.scrollIntoView({ block: "start" }));
      await checkAndSave(page, "Import", `${shots}settings-flow-import.png`, { view: true });
      // Import's end: the new-command box in mono and Stage the import, then the staged note.
      const stage = tool.getByRole("button", { name: "Stage the import" });
      await stage.scrollIntoViewIfNeeded();
      await expect(tool.locator("[data-part=new-commands]")).toBeInViewport();
      await calm(page);
      await checkAndSave(page, "Import, the new commands and Stage", `${shots}settings-flow-import-stage.png`, { view: true });
      await stage.click();
      await expect(tool.locator("[data-part=import-staged]")).toBeVisible();
      await tool.locator("[data-part=import-staged]").scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "Import, staged", `${shots}settings-flow-import-staged.png`, { view: true });

      // D19: Save to the repository, board 3.6's link after the chip, opens its page: what it writes, then its one button.
      // The import is staged: Save writes the flows in use, so the page says Apply first and its button is off.
      const saveLink = tools.getByRole("button", { name: "Save to the repository" });
      await expect(saveLink).toHaveCSS("color", CYAN);
      await saveLink.click();
      const sendSave = tool.getByRole("button", { name: "Save to the repository" });
      await expect(tool.locator("[data-part=export-text]")).toContainText('"jarvis": 1');
      await expect(tool.locator("[data-part=apply-first]")).toHaveCSS("color", GOLD);
      await expect(sendSave).toBeDisabled();
      await sendSave.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "Save to the repository, its page", `${shots}settings-flow-save-page.png`, { view: true });
      // Discarded, the button sends; the answer takes its place.
      await page.locator("[data-part=apply-bar] [data-action=discard-settings]").click();
      await expect(tool.locator("[data-part=apply-first]")).toHaveCount(0);
      const send = async () => {
        await tool.getByRole("button", { name: "Close" }).click();
        await saveLink.click();
        await tool.getByRole("button", { name: "Save to the repository" }).click();
      };
      await sendSave.click();
      await expect(tool.locator("[data-part=save-answer]")).toHaveText(/^Saved: PR #\d+ on jarvis\/flows-[0-9a-f]{12}$/);
      await calm(page);
      await tool.evaluate((element) => element.scrollIntoView({ block: "start" }));
      await checkAndSave(page, "Save to the repository, its PR", `${shots}settings-flow-save.png`, { view: true });
      await devHook(page, "setFlowsSave", { ok: true, result: { branch: "jarvis/flows-<commit>", number: null, url: null, held: ["would push jarvis/flows-<commit>", "would open a PR for jarvis/flows-<commit>"] } });
      await send();
      await expect(tool.locator("[data-part=save-held] li")).toHaveCount(2);
      await calm(page);
      await tool.evaluate((element) => element.scrollIntoView({ block: "start" }));
      await checkAndSave(page, "Save to the repository, under the write guard", `${shots}settings-flow-save-held.png`, { view: true });
      await devHook(page, "setFlowsSave", { ok: false, error: { code: "invalid", message: "Export only on this machine" } });
      await send();
      await expect(tool.locator("[data-part=save-refused]")).toHaveText("Not saved: Export only on this machine");
      await expect(tool.getByRole("button", { name: "Open Export" })).toBeVisible();
      await calm(page);
      await tool.evaluate((element) => element.scrollIntoView({ block: "start" }));
      await checkAndSave(page, "Save to the repository, refused", `${shots}settings-flow-save-refused.png`, { view: true });
    });

    test("the flow file's card: a gold question with board 3.8's lines and each new command in mono", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "apply", { questions: { [FLOW_FILE_ID]: FLOW_FILE } });
      const card = page.getByTestId(`question-${FLOW_FILE_ID}`);
      await expect(card).toBeVisible();
      await expect(card).toHaveCSS("border-top-color", GOLD);
      await expect(card.getByRole("heading")).toHaveText("acme/site has a flow file. Use the repository's flow?");
      await expect(card.locator("[data-part=file-changes] li")).toHaveCount(3);
      await expect(card.locator("[data-part=new-commands] li")).toHaveText(["pnpm audit --prod"]);
      await expect(card.getByRole("button")).toHaveText(["Use it", "Not now"]);
      await card.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "the flow file card", `${shots}card-flow-file.png`, { part: card });

      // Rulings R32, R36: a flow of the file whose id is a local flow's of another kind is left out and named, before the Yes.
      await devHook(page, "apply", { questions: { [FLOW_FILE_ID]: { ...FLOW_FILE, leftOut: ["Spikes in the file has the id of your flow Docs only, with another kind"] } } });
      await expect(card.locator("[data-part=left-out] li")).toHaveText(["Spikes in the file has the id of your flow Docs only, with another kind"]);
      await card.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "the flow file card, a flow left out", `${shots}card-flow-file-left-out.png`, { part: card });

      await devHook(page, "apply", {
        questions: { [FLOW_FILE_ID]: { ...FLOW_FILE, first: false, changes: [{ key: "feature.own", step: "o2", from: null, to: "Command · pnpm db:reset before the PR" }], newCommands: ["pnpm db:reset"] } },
      });
      await expect(card.getByRole("button")).toHaveText(["Accept", "Keep my version"]);
      // Board 3.8: the later card's Accept is outlined gold, not filled.
      await expect(card.getByRole("button", { name: "Accept" })).toHaveCSS("border-top-color", GOLD);
      await expect(card.getByRole("button", { name: "Accept" })).not.toHaveCSS("background-color", GOLD);
      await expect(card.getByRole("heading")).toHaveText("The repository's flow file changed. 1 new command would run:");
      await expect(card.locator("[data-part=new-commands]")).toHaveText("pnpm db:reset");
      await card.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "the changed flow file card", `${shots}card-flow-file-changed.png`, { part: card });

      // Ruling R34: the file removed while one is accepted asks the same card, its lines what would go.
      await devHook(page, "apply", {
        questions: { [FLOW_FILE_ID]: { ...FLOW_FILE, first: false, blob: "none", leftOut: [], changes: [{ key: "feature.qa.on", step: "qa", from: "on", to: null }, { key: "f2", step: null, from: "Spikes", to: null }], newCommands: [] } },
      });
      await expect(card.getByRole("heading")).toHaveText("The repository's flow file was removed. Accept drops its flows:");
      await expect(card.getByRole("button")).toHaveText(["Accept", "Keep my version"]);
      await card.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "the removed flow file card", `${shots}card-flow-file-removed.png`, { part: card });
    });
  });
}

/** The Ask me card of D10 for #109 (`fixtures/samples/question-confirm-ask-me.json` on a parity Item). */
const ASK_ME_ID = "acme-demo-109-ask-8-1";
const ASK_ME = {
  kind: "confirm",
  item: "acme-demo-109",
  question: "Run Checks for #109?",
  recommended: "Run it",
  evidence: "This step is set to Ask me. Run it runs it now; Stop blocks the Item, and RETRY runs it.",
  options: ["Run it", "Skip it", "Stop"],
  draft: null,
  askedAt: "2026-10-30T09:58:00.000Z",
};

/** The failure card of D11 for #109 (`fixtures/samples/question-choice-fail.json` on a parity Item). */
const FAIL_ID = "fail-acme-demo-109-1";
const FAIL = {
  kind: "choice",
  item: "acme-demo-109",
  question: "Checks failed: checks still fail: npm test",
  recommended: null,
  evidence: "Retry runs the step again, on the flow as it is now; Skip this step goes on to the next step; Leave it blocked counts it as ended.",
  options: ["Retry", "Skip this step", "Leave it blocked"],
  draft: null,
  askedAt: "2026-10-30T09:59:00.000Z",
};

/** The dispute card of issue #31 for #109 (`fixtures/samples/question-choice-dispute.json` on a parity Item). */
const DISPUTE_ID = "dispute-acme-demo-109-1";
const DISPUTE = {
  ...(JSON.parse(readFileSync(new URL("../../fixtures/samples/question-choice-dispute.json", import.meta.url), "utf8")) as Record<string, unknown>),
  item: "acme-demo-109",
  askedAt: "2026-10-30T09:59:30.000Z",
};

/** The design pick of issue #26 for #109: round 2's artboards of one Design artifact (`question-choice-pick.json`). */
const PICK_ID = "acme-demo-109-pick-2";
const PICK = {
  ...(JSON.parse(readFileSync(new URL("../../fixtures/samples/question-choice-pick.json", import.meta.url), "utf8")) as Record<string, unknown>),
  item: "acme-demo-109",
  askedAt: "2026-10-30T09:59:40.000Z",
};

/** The split card of issue #37 for #109 (`fixtures/samples/question-choice-split.json` on a parity Item). */
const SPLIT_ID = "split-acme-demo-109-1";
const SPLIT = {
  // The sample asked on #15, its words on #109.
  ...(JSON.parse(readFileSync(new URL("../../fixtures/samples/question-choice-split.json", import.meta.url), "utf8").replaceAll("#15", "#109")) as Record<string, unknown>),
  item: "acme-demo-109",
  askedAt: "2026-10-30T09:59:40.000Z",
};

/** A Worker's yes or no of issue #62 for #109 (`fixtures/samples/question-choice-worker.json` on a parity Item). */
const WORKER_YES_NO_ID = "acme-demo-109-3";
const WORKER_YES_NO = {
  // The sample asked on #15 by gh-15, its words on #109.
  ...(JSON.parse(readFileSync(new URL("../../fixtures/samples/question-choice-worker.json", import.meta.url), "utf8").replaceAll("#15", "#109").replaceAll("gh-15", "gh-109")) as Record<string, unknown>),
  item: "acme-demo-109",
  askedAt: "2026-10-30T09:59:40.000Z",
};

/** Board 5.14's strip of a Research Item at R1 (D6): its seven steps, as the engine numbers them. */
const RESEARCH_STRIP: StepStrip = {
  marks: [
    { key: "issue", number: "1", mark: "done" },
    { key: "rate", number: "2", mark: "done" },
    { key: "start", number: "3", mark: "done" },
    { key: "claim", number: "4", mark: "skipped" },
    { key: "investigate", number: "R1", mark: "current" },
    // R2 Report is fixed Ask me (the REPORT card): the engine marks it `asks` (Ruling R46, parity N3).
    { key: "report", number: "R2", mark: "asks" },
    { key: "cleanUp", number: "15", mark: "next" },
  ],
  current: { step: "investigate", agent: "gh-13", model: "opus", machine: "This machine", since: "2026-10-30T09:49:00.000Z" },
};

/** An own step's settings: on, Automatic, always, Stop. */
const OWN_SETTINGS = { on: true, decides: "automatic", model: null, instructions: null, prompt: null, runWhen: { kind: "always" }, ifFails: "stop", options: { kind: "none" } };

/** acme/demo's Feature with two own steps (D13, D14): Audit after implement (7a), Lint the docs before the PR (10a). */
const OWN_STEPS_FLOWS = {
  id: "1793350000000-flows-own",
  kind: "flows",
  repo: "acme/demo",
  layer: {
    shared: null,
    flows: {
      feature: {
        name: null,
        kind: null,
        steps: {},
        own: [
          { id: "o1", point: "afterImplement", kind: { kind: "command", command: "pnpm audit --prod" }, name: "Audit", settings: OWN_SETTINGS },
          { id: "o2", point: "beforePr", kind: { kind: "command", command: "pnpm lint:docs" }, name: "Lint the docs", settings: OWN_SETTINGS },
        ],
      },
    },
    labelRules: null,
    deleted: [],
  },
  restores: null,
  imported: false,
  at: "2026-10-30T09:00:00.000Z",
  doneAt: "2026-10-30T09:00:00.000Z",
  note: null,
} as unknown as InboxEntry;

/** #12's strip on that Feature: sixteen steps and the two own ones, at Implement; Manual QA and Merge will ask (Ruling R46). */
const OWN_STEPS_STRIP: StepStrip = {
  marks: [
    ...(["issue", "rate", "start", "claim", "design", "plan", "workspace"] as const).map((key, at) => ({ key, number: ["1", "2", "3", "4", "4b", "5", "6"][at]!, mark: key === "design" ? ("skipped" as const) : ("done" as const) })),
    { key: "implement", number: "7", mark: "current" },
    { key: "o1", number: "7a", mark: "next" },
    { key: "checks", number: "8", mark: "next" },
    { key: "review", number: "9", mark: "next" },
    { key: "qa", number: "10", mark: "asks" },
    { key: "o2", number: "10a", mark: "next" },
    { key: "publish", number: "11", mark: "next" },
    { key: "follow", number: "12", mark: "next" },
    { key: "merge", number: "13", mark: "asks" },
    { key: "afterMerge", number: "14", mark: "next" },
    { key: "cleanUp", number: "15", mark: "next" },
  ],
  current: { step: "implement", agent: "gh-12", model: "sonnet", machine: "This machine", since: "2026-10-30T09:46:00.000Z" },
};

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  // User-flow P4 Task 16: boards 4.1, 4.4, 5.14, 5.4, 5.5 and 0.1; D10, D11, D23 and Ruling R3.
  test.describe(`the flow of an Item: Change flow, the strip, the plan card, the Ask me and failure cards, WAITS FOR MERGE at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("the Ask me card is today's gold confirm: Run it, Skip it, Stop (D10, board 0.1)", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "apply", { questions: { [ASK_ME_ID]: ASK_ME } });
      const grew = await showCardOf(page, "acme-demo-109", ASK_ME_ID);
      const card = page.getByTestId(`question-${ASK_ME_ID}`);
      await expect(card).toHaveCSS("border-top-color", GOLD);
      await expect(card.getByRole("heading")).toHaveText("Run Checks for #109?");
      await expect(card.locator("[data-action=answer]")).toHaveText(["ARun itRECOMMENDED", "BSkip it", "CStop"]);
      // Ruling R10: its options are its answers, no free answer and no "I need to clarify".
      await expect(card.getByRole("textbox")).toHaveCount(0);
      await expect(card.getByRole("button", { name: /clarify/i })).toHaveCount(0);
      await calm(page);
      await checkAndSave(page, "the Ask me card", `${shots}card-ask-me.png`, { part: card });
      if (grew > 0) {
        await page.setViewportSize({ width: viewport.width, height: viewport.height });
      }
    });

    test("the failure card is today's gold choice with board 5.14's red reason line (D11)", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "apply", { questions: { [FAIL_ID]: FAIL } });
      const grew = await showCardOf(page, "acme-demo-109", FAIL_ID);
      const card = page.getByTestId(`question-${FAIL_ID}`);
      await expect(card).toHaveCSS("border-top-color", GOLD);
      await expect(card.getByRole("heading")).toHaveText("Checks failed");
      await expect(card.locator("[data-part=fail-reason]")).toHaveText("checks still fail: npm test");
      await expect(card.locator("[data-part=fail-reason]")).toHaveCSS("color", RED);
      await expect(card.getByRole("radio")).toHaveText(["ARetry", "BSkip this step", "CLeave it blocked"]);
      await expect(card.getByRole("textbox")).toHaveCount(0);
      await expect(card.getByRole("button", { name: /clarify/i })).toHaveCount(0);
      await calm(page);
      await checkAndSave(page, "the failure card", `${shots}card-fail.png`, { part: card });
      if (grew > 0) {
        await page.setViewportSize({ width: viewport.width, height: viewport.height });
      }
    });

    test("the dispute card is today's gold choice: the finding and the worker's reason over its options (issue #31)", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "apply", { questions: { [DISPUTE_ID]: DISPUTE } });
      const grew = await showCardOf(page, "acme-demo-109", DISPUTE_ID);
      const card = page.getByTestId(`question-${DISPUTE_ID}`);
      await expect(card).toHaveCSS("border-top-color", GOLD);
      await expect(card.getByRole("heading")).toHaveText("The worker disputes a review finding. Who is right?");
      await expect(card.locator("[data-part=dispute] dt")).toHaveText(["Finding", "Reviewer", "Found by", "Worker"]);
      await expect(card.locator("[data-part=approach-name]")).toHaveText(["Worker is right: drop this finding", "Reviewer is right: apply it"]);
      // The free answer is the user's own ruling; no "I need to clarify".
      await expect(card.getByRole("textbox")).toHaveCount(1);
      await expect(card.getByRole("button", { name: /clarify/i })).toHaveCount(0);
      await card.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "the dispute card", `${shots}card-dispute.png`, { part: card });
      if (grew > 0) {
        await page.setViewportSize({ width: viewport.width, height: viewport.height });
      }
    });

    test("the design pick is today's gold choice: its Design artifact linked once, above the artboards (issue #26)", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "apply", { questions: { [PICK_ID]: PICK } });
      const grew = await showCardOf(page, "acme-demo-109", PICK_ID);
      const card = page.getByTestId(`question-${PICK_ID}`);
      await expect(card).toHaveCSS("border-top-color", GOLD);
      await expect(card.getByRole("heading")).toHaveText("Settings page: which design?");
      // One link, the artifact's, in the MERGE? card's label look; the options are the artboards' names, the revise last.
      const link = card.getByRole("link");
      await expect(link).toHaveCount(1);
      await expect(link).toHaveAttribute("href", "https://claude.ai/artifact/acme-demo-15-designs");
      await expect(link).toHaveText("Open the designs");
      await expect(card.getByRole("radio")).toHaveText([/^ADense table/, /^BDense table with a side index/, /^CNew proposals \(answer Revise: <your feedback>\)/]);
      const [linkBox, firstOption] = await Promise.all([link.boundingBox(), card.getByRole("radio").first().boundingBox()]);
      expect(linkBox!.y + linkBox!.height, "the link above the options").toBeLessThanOrEqual(firstOption!.y);
      await card.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "the design pick", `${shots}card-design-pick.png`, { part: card });
      if (grew > 0) {
        await page.setViewportSize({ width: viewport.width, height: viewport.height });
      }
    });

    test("the split card is today's gold choice: the sub-issue and the text it copies over its options (issue #37)", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "apply", { questions: { [SPLIT_ID]: SPLIT } });
      const grew = await showCardOf(page, "acme-demo-109", SPLIT_ID);
      const card = page.getByTestId(`question-${SPLIT_ID}`);
      await expect(card).toHaveCSS("border-top-color", GOLD);
      await expect(card.getByRole("heading")).toHaveText("Split your part of #109 into a sub-issue?");
      await expect(card.locator("[data-part=split] dt")).toHaveText(["Sub-issue", "Assigned"]);
      await expect(card.locator("[data-part=split] dd").first()).toHaveText("Use a read-only key for the audit frame");
      await expect(card.getByRole("radio")).toHaveText(["AYes, make the sub-issueRECOMMENDED", "BNo, wait for the blocker"]);
      // The free answer is the user's own title.
      await expect(card.getByRole("textbox")).toHaveCount(1);
      await card.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "the split card", `${shots}card-split.png`, { part: card });
      if (grew > 0) {
        await page.setViewportSize({ width: viewport.width, height: viewport.height });
      }
    });

    test("a Worker's yes or no is today's gold choice: Yes, No and Other, which opens the free answer (issue #62)", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "apply", { questions: { [WORKER_YES_NO_ID]: WORKER_YES_NO } });
      const grew = await showCardOf(page, "acme-demo-109", WORKER_YES_NO_ID);
      const card = page.getByTestId(`question-${WORKER_YES_NO_ID}`);
      await expect(card).toHaveCSS("border-top-color", GOLD);
      await expect(card.getByRole("heading")).toHaveText(/^File the backend issue from backend-issue-draft\.md in acme\/api .*#109 as blocked by it\?$/);
      // Yes and No answer on one press, as on every choice; Other is the third radio, and the free answer waits for it.
      await expect(card.getByRole("radio")).toHaveText(["AYesRECOMMENDED", "BNo", "COther"]);
      await expect(card.getByRole("radio").first()).toHaveCSS("border-top-color", GOLD);
      await expect(card.getByRole("textbox")).toHaveCount(0);
      await expect(card.getByRole("button", { name: /clarify/i })).toHaveCount(0);
      await card.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "a Worker's yes or no", `${shots}card-worker-yes-no.png`, { part: card });

      await card.getByRole("radio", { name: "Other" }).click();
      const other = card.getByRole("radio", { name: "Other" });
      await expect(other).toHaveAttribute("aria-checked", "true");
      const field = card.getByRole("textbox", { name: "Free answer" });
      await expect(field).toBeFocused();
      await expect(card.locator(`#attach-${WORKER_YES_NO_ID}`)).toHaveCount(1);
      await expect(card.getByRole("button", { name: "Send" })).toBeVisible();
      await card.scrollIntoViewIfNeeded();
      await calm(page);
      // Checked, it wears the chosen option's cyan.
      await expect(other).toHaveCSS("border-top-color", CYAN);
      await checkAndSave(page, "a Worker's yes or no with Other open", `${shots}card-worker-yes-no-other.png`, { part: card });
      if (grew > 0) {
        await page.setViewportSize({ width: viewport.width, height: viewport.height });
      }
    });

    test("a Quick fix Item's plan card leads with Done when, as board 5.5 (D8)", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "apply", { items: { "acme-demo-122": { flow: "quick-fix" } }, questions: planOn("acme-demo-122-plan-1", QUICK_FIX_PLAN) });
      const grew = await showCardOf(page, "acme-demo-122", "acme-demo-122-plan-1");
      const card = page.getByTestId("question-acme-demo-122-plan-1");
      await expect(card.locator("> div").first()).toContainText("PLAN · #122 · flow Quick fix");
      // The engine's three fields in its order (Task 9); the engine's open points last.
      const labels = await card.locator("[data-part=field-label]").allTextContents();
      expect(labels).toEqual(["Done when", "Changes", "Not doing", "You decide"]);
      // 41 words under the limit of 57: the footer says the words only, on one line (Ruling R11).
      await expect(card.locator("[data-part=plan-footer]")).toHaveText("Reviewer: none · 41 words");
      await expectOneLine(card.locator("[data-part=plan-footer]"));
      await calm(page);
      await checkAndSave(page, "a Quick fix plan card", `${shots}card-plan-quick-fix.png`, { part: card });
      if (grew > 0) {
        await page.setViewportSize({ width: viewport.width, height: viewport.height });
      }
    });

    test("Change flow before the start opens the flow chip with its caret (board 5.14, D23)", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await page.getByTestId("hex-acme-demo-109").click();
      const panel = page.locator("[data-part=tldr]").getByRole("region");
      // Board 5.14's Before the start: Change flow and Skip.
      await expect(panel.locator("[data-part=before-start]").getByRole("button")).toHaveText(["Change flow", "Skip"]);
      await panel.getByRole("button", { name: "Change flow" }).click();
      const chip = panel.getByRole("combobox", { name: "Flow for #109" });
      await expect(chip).toHaveValue("feature");
      await expect(chip).toHaveCSS("color", CYAN);
      await chip.selectOption("research");
      // The user's pick: no longer "(proposed)" (M-4).
      await expect(panel.locator("[data-part=rating-line]")).toContainText("flow Research · ");
      await panel.locator("[data-part=before-start]").scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "Change flow in the Item panel", `${shots}panel-change-flow.png`, { part: panel });
      // An Item at work has none.
      await page.getByTestId("hex-acme-demo-12").click();
      await expect(panel.getByRole("button", { name: "Change flow" })).toHaveCount(0);
    });

    test("a Research Item's strip shows its own steps under its flow's name (board 5.14, D6)", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "apply", { items: { "acme-demo-13": { flow: "research" } } });
      await devHook(page, "setStrips", { "acme-demo-13": RESEARCH_STRIP });
      await page.getByTestId("hex-acme-demo-13").click();
      const strip = page.locator("[data-part=tldr]").getByRole("group", { name: "Step strip" });
      await expect(strip).toContainText("Step strip · flow Research");
      await expect(strip.getByRole("button")).toHaveCount(7);
      await expect(strip.getByRole("button", { name: "step 4 Claim on the board skipped" }).locator("[data-shape=strike]")).toHaveCount(1);
      await expect(strip.locator("[data-part=step-box]")).toContainText("Step R1 · Investigate");
      if (!narrow) {
        // One row of seven at the wide breakpoint: every mark on the first mark's line.
        const tops = await strip.getByRole("button").evaluateAll((marks) => marks.map((mark) => Math.round(mark.getBoundingClientRect().top)));
        expect(new Set(tops).size, "one row").toBe(1);
      }
      await strip.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "a Research Item's strip", `${shots}strip-research.png`, { part: strip });
    });

    test("a flow that lists Risks and Steps shows them as card fields, after its others (board 5.4, Task 9)", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      const plan = { fields: ["outcome", "approach", "changes", "notDoing", "doneWhen", "youDecide", "risks", "steps"], wordLimit: 120 };
      await devHook(page, "apply", { questions: planOn("acme-demo-102-plan-1", plan) });
      const grew = await showCardOf(page, "acme-demo-102", "acme-demo-102-plan-1");
      const card = page.getByTestId("question-acme-demo-102-plan-1");
      await expect(card.locator("[data-part=field-label]")).toHaveText(["Outcome", "Approach", "Changes", "Not doing", "Done when", "You decide", "Risks", "Steps"]);
      await calm(page);
      await checkAndSave(page, "a plan card with Risks and Steps", `${shots}card-plan-risks-steps.png`, { part: card });
      if (grew > 0) {
        await page.setViewportSize({ width: viewport.width, height: viewport.height });
      }
    });

    test("a plan over its flow's limit says so after the words, the count kept on its line (Ruling R11)", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "apply", { items: { "acme-demo-102": { flow: "quick-fix" } }, questions: planOn("acme-demo-102-plan-1", QUICK_FIX_PLAN) });
      const grew = await showCardOf(page, "acme-demo-102", "acme-demo-102-plan-1");
      const footer = page.getByTestId("question-acme-demo-102-plan-1").locator("[data-part=plan-footer]");
      await expect(footer).toHaveText("Reviewer: doubts, 1 point · 96 words, over the limit of about 57");
      // "96 words" never breaks from its line: the limit's words wrap as one part.
      const words = await footer.evaluate((element) => {
        const range = document.createRange();
        range.setStart(element.firstChild!, 0);
        range.setEnd(element.firstChild!, element.firstChild!.textContent!.length);
        return new Set([...range.getClientRects()].filter((rect) => rect.width > 0).map((rect) => Math.round(rect.top))).size;
      });
      expect(words, "the words on one line").toBe(1);
      await footer.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "a plan over its limit", `${shots}card-plan-over-limit.png`, { part: page.getByTestId("question-acme-demo-102-plan-1") });
      if (grew > 0) {
        await page.setViewportSize({ width: viewport.width, height: viewport.height });
      }
    });

    test("a code flow's strip with its own steps: eighteen marks, one row at the wide breakpoints (board 5.14, D14; review M-7, parity M5)", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "take", [OWN_STEPS_FLOWS]);
      await devHook(page, "setFlowCase", "parity-own-steps");
      await devHook(page, "setStrips", { "acme-demo-12": OWN_STEPS_STRIP });
      await page.getByTestId("hex-acme-demo-12").click();
      const strip = page.locator("[data-part=tldr]").getByRole("group", { name: "Step strip" });
      await expect(strip.getByRole("button")).toHaveCount(18);
      await expect(strip.getByRole("button", { name: "step 7a Audit next" })).toBeVisible();
      await expect(strip.getByRole("button", { name: "step 10a Lint the docs next" })).toBeVisible();
      const tops = await strip.getByRole("button").evaluateAll((marks) => marks.map((mark) => Math.round(mark.getBoundingClientRect().top)));
      // One row from the wide breakpoint up (1440 and 1280); a phone's rows of eight.
      expect(new Set(tops).size, "rows").toBe(narrow ? 3 : 1);
      // Each number still reads whole: no mark narrower than its number.
      const cut = await strip.locator("[data-part=number]").evaluateAll((numbers) => numbers.filter((number) => number.scrollWidth > number.clientWidth + 1).length);
      expect(cut, "no number cut").toBe(0);
      await strip.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "a code flow's strip with own steps", `${shots}strip-own-steps.png`, { part: strip });
    });

    test("WAITS FOR MERGE: Merge switched off, the PR waits for the user's merge on GitHub, slate and still (Ruling R3)", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "apply", { items: { "acme-demo-119": { next: "Merge is switched off: merge or close the PR on GitHub" } } });
      const cell = page.locator(".cell", { has: page.getByTestId("hex-acme-demo-119") });
      await expect(cell).toHaveAttribute("data-word", "WAITS FOR MERGE");
      await expect(cell).toHaveAttribute("data-group", "waits");
      await expect(cell).toContainText(narrow ? "MERGE OFF" : "WAITSFOR MERGE");
      // HELD's slate ring, no glow and no orbit: still.
      await expect(cell.locator(".cell-frame .cell-glow, .cell-frame .cell-orbit")).toHaveCount(0);
      await expect(cell.locator(".cell-frame .cell-ring")).toHaveCount(1);
      await cell.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "a cell that waits for the merge", `${shots}cell-waits-for-merge.png`, { part: cell });
    });
  });
}

/** Board 5.6's REPORT card on #13, a Research Item with its issue (`fixtures/samples/question-report.json` on a parity Item). */
const REPORT_ID = "acme-demo-13-report-1";
const REPORT = {
  kind: "report",
  item: "acme-demo-13",
  question: "Why does an export of 10,000 orders take 40 seconds?",
  findings: ["The orders query scans the full table.", "The export loads all rows in memory first.", "The CSV step itself takes under 1 second."],
  evidence: ["orders/query.ts:88 · no index on created_at", "orders/export.ts:21 · rows.toArray() before write"],
  next: ["Issue: add the index", "Issue: stream the export"],
  text: "**Question:** Why does an export of 10,000 orders take 40 seconds?\n\n### Findings\n- The orders query scans the full table.\n- The export loads all rows in memory first.\n- The CSV step itself takes under 1 second.\n\n### Evidence\n- orders/query.ts:88 · no index on created_at\n- orders/export.ts:21 · rows.toArray() before write\n\n### Next steps\n- Issue: add the index\n- Issue: stream the export\n\n<!-- jarvis: research -->",
  made: [null, null],
  posted: false,
  askedAt: "2026-10-30T09:58:00.000Z",
};

/** The same card asked again after its first issue was made (#41, Ruling R23): that step is its link, with no box. */
const REPORT_MADE = { ...REPORT, made: [41, null], askedAt: "2026-10-30T09:59:00.000Z" };

/** Board 5.7's DESIGN card on #21, a Brainstorm Item (`fixtures/samples/question-design.json`'s shape, the board's words). */
const DESIGN_ID = "acme-demo-21-design-1";
const DESIGN = {
  kind: "design",
  item: "acme-demo-21",
  fields: [
    ["Goal", "An export of 10,000 orders takes under 5 seconds."],
    ["Approach", "Add an index on created_at. Stream the rows to the file."],
    ["Parts", "One migration\nThe export endpoint\nA progress line on the button"],
    ["Not doing", "Background exports. New file formats."],
    ["Open points", "The index on the live database: run it at night?"],
  ],
  words: 110,
  next: ["Make issues", "Start a Feature flow"],
  made: [null, null, null],
  askedAt: "2026-10-30T09:58:00.000Z",
};

/** The same design asked again after its first part was made (#51, Ruling R27): only the rest remains. */
const DESIGN_MADE = { ...DESIGN, made: [51, null, null], askedAt: "2026-10-30T09:59:00.000Z" };

/** Board 5.7's question 2 on #21: today's `choice` with a recommended option (Task 8's `QUESTION:` turn). */
const BRAINSTORM_QUESTION_ID = "acme-demo-21-2";
const BRAINSTORM_QUESTION = {
  kind: "choice",
  item: "acme-demo-21",
  question: "Who waits for an export today: a person at the screen, or a nightly job?",
  recommended: "A person at the screen",
  evidence: "asked by worker gh-21-brainstorm",
  options: ["A person at the screen", "A nightly job"],
  draft: null,
  askedAt: "2026-10-30T09:56:00.000Z",
};

/** Board 5.7's approaches on #21: a `choice` whose `notes` hold each name's note (Task 8's `APPROACHES:` turn, Ruling R19). */
const APPROACHES_ID = "acme-demo-21-3";
const APPROACHES = {
  ...BRAINSTORM_QUESTION,
  question: "Which approach?",
  recommended: "Stream the rows",
  options: ["Stream the rows", "Add an index, then stream", "Export in the background"],
  notes: ["Fast to build. The query stays slow for big lists.", "Fastest export. Needs a migration.", "No waiting at the screen. More parts to build."],
  askedAt: "2026-10-30T09:57:00.000Z",
};

/** Board 5.8's Quick task at Implement: the engine's golden strip (`fixtures/strip-quick-task.json`, review I1), with the current step's facts. */
const QUICK_TASK_STRIP: StepStrip = {
  marks: (JSON.parse(readFileSync(new URL("../../fixtures/strip-quick-task.json", import.meta.url), "utf8")) as Pick<StepStrip, "marks">).marks,
  current: { step: "implement", agent: "gh-13", model: "sonnet", machine: "This machine", since: "2026-10-30T09:49:00.000Z" },
};

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  // User-flow P4 Task 17: boards 5.6, 5.7 and 5.8; spec §6.3 and §10 rule 12.
  test.describe(`the REPORT card, the Brainstorm cards and Quick task at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("the REPORT card: cyan, its four parts, the next steps ticked, Make 2 issues (board 5.6)", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "apply", { items: { "acme-demo-13": { flow: "research", title: "Why are exports slow?" } }, questions: { [REPORT_ID]: REPORT } });
      const cell = page.locator(".cell", { has: page.getByTestId("hex-acme-demo-13") });
      await expect(cell).toHaveAttribute("data-word", "REPORT");
      await expect(cell).toHaveAttribute("data-group", "needs-you");
      const grew = await showCardOf(page, "acme-demo-13", REPORT_ID);
      const card = page.getByTestId(`question-${REPORT_ID}`);
      await expect(card).toHaveCSS("border-top-color", CYAN);
      await expect(card.locator("[data-part=field-label]")).toHaveText(["Question", "Findings", "Evidence", "Next"]);
      await expect(card.getByRole("checkbox")).toHaveCount(2);
      await expect(card.locator("[data-part=report-actions]").getByRole("button")).toHaveText(["Make 2 issues", "Post as a comment", "Done"]);
      for (const button of await card.locator("[data-part=report-actions]").getByRole("button").all()) {
        await expectOneLine(button);
      }
      await calm(page);
      await checkAndSave(page, "the REPORT card", `${shots}card-report.png`, { part: card });
      // Spec §10 rule 12: Post as a comment shows the comment's text before its Yes.
      await card.getByRole("button", { name: "Post as a comment" }).click();
      // The engine's text (R18), its marker line hidden in the preview (R28).
      await expect(card.locator("[data-part=report-comment]")).toHaveText(REPORT.text.replace("\n\n<!-- jarvis: research -->", ""));
      await expect(card.locator("[data-part=report-comment-actions]").getByRole("button")).toHaveText(["Yes, post it", "Back"]);
      const grewMore = await showCard(page, REPORT_ID);
      await checkAndSave(page, "the REPORT card's comment before its Yes", `${shots}card-report-comment.png`, { part: card });
      await cell.scrollIntoViewIfNeeded();
      await calm(page);
      // Ruling R20: the cell takes board 0.1's "needs you" gold; the card keeps board 5.6's cyan.
      await expect(cell.locator(".cell-frame .cell-ring")).toHaveCSS("stroke", GOLD);
      await checkAndSave(page, "a REPORT cell", `${shots}cell-report.png`, { part: cell });
      if (grew + grewMore > 0) {
        await page.setViewportSize({ width: viewport.width, height: viewport.height });
      }
    });

    test("the REPORT card asked again after a write: the made step is its issue's link, no box (R23)", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "apply", { items: { "acme-demo-13": { flow: "research", title: "Why are exports slow?" } }, questions: { [REPORT_ID]: REPORT_MADE } });
      const grew = await showCardOf(page, "acme-demo-13", REPORT_ID);
      const card = page.getByTestId(`question-${REPORT_ID}`);
      await expect(card.getByRole("checkbox")).toHaveCount(1);
      await expect(card.getByRole("link", { name: "#41" })).toBeVisible();
      await expect(card.locator("[data-part=report-actions]").getByRole("button")).toHaveText(["Make 1 issue", "Post as a comment", "Done"]);
      await calm(page);
      await checkAndSave(page, "the REPORT card with a made step", `${shots}card-report-made.png`, { part: card });
      if (grew > 0) {
        await page.setViewportSize({ width: viewport.width, height: viewport.height });
      }
    });

    test("the DESIGN card: violet, five fields, about 110 words; Approve opens the two ways on (board 5.7)", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "apply", { items: { "acme-demo-21": { flow: "brainstorm", title: "Faster exports" } }, questions: { [DESIGN_ID]: DESIGN } });
      const cell = page.locator(".cell", { has: page.getByTestId("hex-acme-demo-21") });
      await expect(cell).toHaveAttribute("data-word", "DESIGN");
      const grew = await showCardOf(page, "acme-demo-21", DESIGN_ID);
      const card = page.getByTestId(`question-${DESIGN_ID}`);
      await expect(card).toHaveCSS("border-top-color", VIOLET);
      await expect(card.locator("> div").first()).toContainText("DESIGN · #21 · flow Brainstorm");
      await expect(card.locator("> div").first()).toContainText("about 110 words");
      await expect(card.locator("[data-part=field-label]")).toHaveText(["Goal", "Approach", "Parts", "Not doing", "Open points"]);
      await expect(card.locator("[data-part=field-label]").nth(2).locator("..").getByRole("listitem")).toHaveCount(3);
      await card.getByRole("button", { name: "Approve" }).click();
      // Approve writes nothing and stays pressed (review M3); the next steps are the Question's `next` (R15).
      await expect(card.getByRole("button", { name: "Approved" })).toHaveAttribute("aria-pressed", "true");
      await expect(card.locator("[data-part=design-next]").getByRole("button")).toHaveText(["Make issues from this", "Start a Feature flow"]);
      for (const button of await card.getByRole("button").all()) {
        await expectOneLine(button);
      }
      // The card grew by its row: whole in view again, from its top.
      const grewMore = await showCard(page, DESIGN_ID);
      await checkAndSave(page, "the DESIGN card after Approve", `${shots}card-design.png`, { part: card });
      await cell.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "a DESIGN cell", `${shots}cell-design.png`, { part: cell });
      if (grew + grewMore > 0) {
        await page.setViewportSize({ width: viewport.width, height: viewport.height });
      }
    });

    test("the DESIGN card asked again after a part was made: its issue in Parts, only Make the rest (R27)", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "apply", { items: { "acme-demo-21": { flow: "brainstorm", title: "Faster exports" } }, questions: { [DESIGN_ID]: DESIGN_MADE } });
      const grew = await showCardOf(page, "acme-demo-21", DESIGN_ID);
      const card = page.getByTestId(`question-${DESIGN_ID}`);
      await expect(card.getByRole("link", { name: "#51" })).toBeVisible();
      await expect(card.getByRole("button")).toHaveText(["Make the rest of the issues"]);
      await calm(page);
      await checkAndSave(page, "the DESIGN card with a made part", `${shots}card-design-made.png`, { part: card });
      if (grew > 0) {
        await page.setViewportSize({ width: viewport.width, height: viewport.height });
      }
    });

    test("a Brainstorm question: gold, RECOMMENDED, a free answer, one question at a time (board 5.7)", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "apply", { items: { "acme-demo-21": { flow: "brainstorm", title: "Faster exports" } }, questions: { [BRAINSTORM_QUESTION_ID]: BRAINSTORM_QUESTION } });
      const grew = await showCardOf(page, "acme-demo-21", BRAINSTORM_QUESTION_ID);
      const question = page.getByTestId(`question-${BRAINSTORM_QUESTION_ID}`);
      await expect(question).toHaveCSS("border-top-color", GOLD);
      await expect(question.getByText("One question at a time.")).toBeVisible();
      await expect(question.getByRole("textbox", { name: "Free answer" })).toBeVisible();
      await expect(question.getByRole("radio").first()).toContainText("RECOMMENDED");
      // Board 5.7's head names the Item's title (review M1); the session's card takes no clarify (R17).
      await expect(question.locator("> div").first()).toContainText("Brainstorm · Faster exports");
      await expect(question.getByRole("button", { name: "I need to clarify" })).toHaveCount(0);
      await calm(page);
      await checkAndSave(page, "a Brainstorm question", `${shots}card-brainstorm-question.png`, { part: question });
      if (grew > 0) {
        await page.setViewportSize({ width: viewport.width, height: viewport.height });
      }
    });

    test("Brainstorm's approaches: each a name over its note, the first RECOMMENDED (board 5.7)", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "apply", { items: { "acme-demo-21": { flow: "brainstorm", title: "Faster exports" } }, questions: { [APPROACHES_ID]: APPROACHES } });
      const grew = await showCardOf(page, "acme-demo-21", APPROACHES_ID);
      const approaches = page.getByTestId(`question-${APPROACHES_ID}`);
      await expect(approaches.locator("[data-part=approach-name]")).toHaveText(["Stream the rows", "Add an index, then stream", "Export in the background"]);
      await expect(approaches.locator("[data-part=approach-note]")).toHaveCount(3);
      await expect(approaches.getByRole("radio").first()).toContainText("RECOMMENDED");
      await calm(page);
      await checkAndSave(page, "the Brainstorm approaches", `${shots}card-brainstorm-approaches.png`, { part: approaches });
      if (grew > 0) {
        await page.setViewportSize({ width: viewport.width, height: viewport.height });
      }
    });

    test("a Quick task Item's strip: no issue, no claim, no plan, no QA, no after-the-merge (board 5.8)", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "apply", { items: { "acme-demo-13": { flow: "quick-task" } } });
      await devHook(page, "setStrips", { "acme-demo-13": QUICK_TASK_STRIP });
      await page.getByTestId("hex-acme-demo-13").click();
      const strip = page.locator("[data-part=tldr]").getByRole("group", { name: "Step strip" });
      await expect(strip).toContainText("Step strip · flow Quick task");
      await expect(strip.getByRole("button")).toHaveCount(16);
      await expect(strip.locator("[data-shape=strike]")).toHaveCount(6);
      await expect(strip.getByRole("button", { name: "step 1 Read or create the issue skipped" })).toBeVisible();
      await expect(strip.getByRole("button", { name: "step 14 After the merge skipped" })).toBeVisible();
      await strip.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "a Quick task Item's strip", `${shots}strip-quick-task.png`, { part: strip });
    });
  });
}

/*
 * User-flow P5 Task 7 (boards 3.1, 3.2, 3.10, 0.1, 1.1): the first launch's Machines screen, shown while the
 * workspace has no `setupPassed` (D1). The parity state with its `setupPassed` taken out, on the desktop. Board 3.1:
 * this machine with no agent tool (unticked: "Not ticked: nothing is installed here."), a WSL distro Jarvis ticked
 * (P5-R2: "Claude Code found" and the helper's line only, no tool rows before Continue: the board's drawn tool rows
 * on that card are the one deviation, the ruling's), and two ssh config aliases with Test and add. Board 3.2: one
 * machine, all found. Board 3.10: Add SSH machine opened by Test and add. Each viewport saves
 * `first-launch-machines.png`, `first-launch-simple.png`, `first-launch-after-continue.png`, `first-launch-add-ssh.png`
 * and `first-launch-remote.png`.
 */
// Board 3.1's This PC: no agent tool, and unticked (the engine's tick, D3: Jarvis ticks only where it found one).
const NO_AGENT_TOOL: HostView = { ...LOCAL_HOST, settings: { ...LOCAL_HOST.settings, agents: false }, probe: { ...LOCAL_HOST.probe!, claude: null } };
const UBUNTU = { distro: "Ubuntu-24.04", hasClaude: true };

/** Opens the parity fixture as the first launch: the workspace's `setupPassed` taken out, with `hosts`, the WSL candidates and the ssh aliases. */
async function openFirstLaunch(
  page: Page,
  hud: Hud,
  setup: {
    hosts: HostView[];
    candidates?: { distro: string; hasClaude: boolean }[];
    aliases?: string[];
  },
): Promise<Locator> {
  await hud.open(FIXTURE);
  await devHook(page, "setHosts", setup.hosts);
  await devHook(page, "setHostCandidates", setup.candidates ?? []);
  await devHook(page, "setSshAliases", setup.aliases ?? []);
  await devHook(page, "apply", {
    workspace: { setupPassed: { __delete__: true } },
  });
  const root = page.locator("[data-view=first-launch]");
  await expect(root.getByRole("heading", { level: 1, name: "Where do agents run?" })).toBeVisible();
  return root;
}

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  test.describe(`the first launch of boards 3.1, 3.2 and 3.10 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({
      viewport: { width: viewport.width, height: viewport.height },
      reducedMotion: "reduce",
      ...(narrow && { hasTouch: true, isMobile: true }),
    });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("board 3.1: the header, an unticked machine, a proposed WSL distro, the ssh aliases, Continue", async ({ page, hud }) => {
      const root = await openFirstLaunch(page, hud, {
        hosts: [NO_AGENT_TOOL],
        candidates: [UBUNTU],
        aliases: ["build-box", "nas"],
      });
      const header = root.locator("header");
      await expect(header).toContainText("JARVIS");
      await expect(header).toContainText("· Set up");
      await expect(header.getByText("1 Machines")).toHaveAttribute("aria-current", "step");
      await expect(header.getByText("1 Machines")).toHaveCSS("color", "rgb(79, 216, 255)");
      await expect(header.getByText("2 Repositories")).not.toHaveAttribute("aria-current", "step");
      const local = root.locator('[data-machine="This machine"]');
      await expect(local.getByRole("checkbox")).not.toBeChecked();
      await expect(local).toContainText("Not ticked: nothing is installed here.");
      // Dimmed by its edge and its name, never by opacity: its words keep 4.5:1 (board 0.1).
      await expect(local).toHaveCSS("opacity", "1");
      const wsl = root.locator('[data-machine="Ubuntu-24.04"]');
      await expect(wsl.getByRole("checkbox")).toBeChecked();
      await expect(wsl).toContainText("Found by Jarvis");
      await expect(wsl).toContainText("Jarvis puts its helper in Ubuntu-24.04 (one file in your home folder there). It installs nothing else.");
      await expect(wsl).not.toContainText("GitHub");
      // A ticked card wears the accent's edge (board 0.1: cyan, the user's place to act is Continue).
      await expect(wsl).toHaveCSS("border-top-color", "rgb(79, 216, 255)");
      const aliases = root.locator("[data-part=ssh-aliases]");
      await expect(aliases.getByRole("button", { name: /^Test and add/ })).toHaveCount(3);
      // Board 3.1's cyan + before each alias, and the helper named before the press (P5-R2).
      await expect(aliases.locator("[data-part=entry-sign]")).toHaveText(["+", "+"]);
      await expect(aliases.locator("[data-part=entry-sign]").first()).toHaveCSS("color", "rgb(79, 216, 255)");
      await expect(aliases).toContainText("Test and add puts Jarvis's helper on that machine (one file in your home folder there). It installs nothing else.");
      await expect(root.getByText("Jarvis ticked the machines where it found an agent tool. One machine is enough.")).toBeVisible();
      await expect(root.getByRole("button", { name: "Continue" })).toBeEnabled();
      await expect(root.getByRole("button", { name: /skip/i })).toHaveCount(0);
      await calm(page);
      await checkAndSave(page, "the first launch's Machines screen", `${shots}first-launch-machines.png`);
    });

    test("board 3.2: one machine, all found", async ({ page, hud }) => {
      const root = await openFirstLaunch(page, hud, { hosts: [LOCAL_HOST] });
      await expect(root.getByText("Jarvis found everything. Nothing was changed.")).toBeVisible();
      await expect(root.getByText("No aliases in your ssh config.")).toBeVisible();
      await expect(root.locator('[data-machine="This machine"]').getByRole("checkbox")).toBeChecked();
      await expect(root.getByRole("button", { name: "Continue" })).toBeEnabled();
      await calm(page);
      await checkAndSave(page, "the simple case", `${shots}first-launch-simple.png`);
    });

    test("board 1.1 and 3.3's foot: no agent tool anywhere names the plan; Continue is off", async ({ page, hud }) => {
      const root = await openFirstLaunch(page, hud, { hosts: [NO_AGENT_TOOL] });
      await expect(root.locator("[data-part=needs-a-plan]")).toContainText("Jarvis works with Claude Code. It needs a Claude plan.");
      await expect(root.locator("[data-part=needs-a-plan]").getByRole("link", { name: "claude.ai" })).toBeVisible();
      await expect(root.getByText("One agent tool and one code host are needed.")).toBeVisible();
      await expect(root.getByRole("button", { name: "Continue" })).toBeDisabled();
      await calm(page);
      await checkAndSave(page, "no agent tool", `${shots}first-launch-no-agent-tool.png`);
    });

    test("after Continue with no ready machine: the screen stays, the added distro with its own rows", async ({ page, hud }) => {
      const root = await openFirstLaunch(page, hud, {
        hosts: [NO_AGENT_TOOL],
        candidates: [UBUNTU],
      });
      await root.getByRole("button", { name: "Continue" }).click();
      const wsl = root.locator('[data-machine="Ubuntu-24.04"]');
      await expect(wsl).toHaveAttribute("data-kind", "host");
      // Its distro once: the name is the distro (board 3.1's "WSL · Ubuntu-24.04").
      await expect(wsl).toContainText("Ubuntu-24.04· WSL");
      await expect(wsl).not.toContainText("WSL · Ubuntu-24.04");
      await expect(root.getByRole("heading", { level: 1, name: "Where do agents run?" })).toBeVisible();
      await calm(page);
      await checkAndSave(page, "after Continue", `${shots}first-launch-after-continue.png`);
    });

    test("board 3.10: Test and add opens Add SSH machine with the alias tested", async ({ page, hud }) => {
      const root = await openFirstLaunch(page, hud, {
        hosts: [LOCAL_HOST],
        aliases: ["build-box", "nas"],
      });
      await root.getByRole("button", { name: "Test and add build-box" }).click();
      const step = root.locator("[data-part=add-ssh]");
      await expect(step.getByRole("textbox", { name: "SSH alias" })).toHaveValue("build-box");
      await expect(root.locator("[data-part=add-ssh-lead]")).toHaveText("Type an alias of your ssh config. Add opens only for the alias whose test passed.");
      await expect(step.locator("[data-part=test-step]")).toHaveCount(8);
      await expect(step.locator("[data-part=test-verdict]")).toContainText("Passed with 1 warning");
      await expect(step.getByRole("button", { name: "Add build-box" })).toBeEnabled();
      await calm(page);
      await checkAndSave(page, "Add SSH machine", `${shots}first-launch-add-ssh.png`);
    });

    test("D2: a remote tab says to set up on the desktop, and nothing else", async ({ page }) => {
      await openHud(page, FIXTURE, "remote");
      await devHook(page, "apply", {
        workspace: { setupPassed: { __delete__: true } },
      });
      const root = page.locator("[data-view=set-up-on-the-desktop]");
      await expect(root).toContainText("Set up Jarvis on the desktop first.");
      await expect(root.getByRole("button")).toHaveCount(0);
      await calm(page);
      await checkAndSave(page, "a remote tab", `${shots}first-launch-remote.png`);
    });
  });
}

/*
 * User-flow P5 Task 8 (boards 3.3, 3.9, 0.1): the tool rows of a machine card, one shot per row state, on the first
 * launch's Machines screen at each viewport. Board 0.1: a row that needs the user is gold with its button (board 3.3
 * draws its "!" red: the plan's Global Constraints and board 0.1 win, and red stays for a failed action and another
 * GitHub account); a running install or sign-in is cyan, its mark breathing (still under reduced motion); a failed one
 * red with its last lines and Try again; a found tool a green ✓. Each viewport saves `tool-row-<state>.png`.
 */
const TOOL_ACTION = { tool: "claude" as const, kind: "install" as const, state: { kind: "running" as const }, tail: [] as string[], code: null, url: null, startedAt: "2026-11-28T09:00:00Z" };
/** This machine with no agent tool, as the user ticked it: Jarvis's untick proposal overridden (P5-C6), so its rows take presses. */
const TICKED_NO_CLAUDE = { ...LOCAL_HOST, probe: { ...LOCAL_HOST.probe!, claude: null }, proposed: true } as HostView;
const TOOL_ROW_STATES: { name: string; board: string; host: HostView; check(card: Locator): Promise<void> }[] = [
  {
    name: "install",
    board: "3.3 example 1: not installed, Install and Copy the command; git's command, no Install",
    host: { ...LOCAL_HOST, probe: { ...LOCAL_HOST.probe!, claude: null, git: null }, proposed: true } as HostView,
    async check(card) {
      const claude = card.locator("[data-tool=claude]");
      await expect(claude.locator("[data-action=tool-button]")).toHaveText("Install");
      await expect(claude.getByRole("button", { name: "Copy the command" })).toBeVisible();
      await expect(claude.locator("[data-part=tool-state]")).toHaveCSS("color", GOLD);
      await expect(card.locator("[data-tool=git] [data-action=tool-button]")).toHaveCount(0);
      await expect(card.locator("[data-tool=git] [data-part=tool-command]")).toContainText("$ sudo apt install git");
    },
  },
  {
    name: "installing",
    board: "3.3 example 1's box: a running install and its tail",
    host: { ...TICKED_NO_CLAUDE, actions: [{ ...TOOL_ACTION, tail: ["Downloading the installer…", "Installing Claude Code 2.1.332…"] }] },
    async check(card) {
      const claude = card.locator("[data-tool=claude]");
      await expect(claude.locator("[data-part=tool-state]")).toHaveText("installing…");
      await expect(claude.locator("[data-part=tool-state]")).toHaveCSS("color", CYAN);
      await expect(claude.locator("[data-part=tool-tail]")).toContainText("Installing Claude Code 2.1.332…");
      await expect(claude.getByRole("button", { name: "Cancel" })).toBeVisible();
    },
  },
  {
    name: "install-failed",
    board: "3.3 FAILS: the installer's last lines and the command to copy",
    host: { ...TICKED_NO_CLAUDE, actions: [{ ...TOOL_ACTION, state: { kind: "failed", reason: "the installer exited 1" }, tail: ["curl: (6) Could not resolve host: claude.ai"] }] },
    async check(card) {
      const claude = card.locator("[data-tool=claude]");
      await expect(claude.locator("[data-part=tool-state]")).toHaveCSS("color", RED);
      await expect(claude.locator("[data-part=tool-tail]")).toContainText("$ curl -fsSL https://claude.ai/install.sh | bash");
      await expect(claude.locator("[data-action=tool-button]")).toHaveText("Try again");
    },
  },
  {
    name: "sign-in",
    board: "3.3 examples 2 and 3: not signed in, Sign in",
    host: { ...LOCAL_HOST, auth: { claude: { loggedIn: false, account: null }, gh: { loggedIn: false, login: null } } },
    async check(card) {
      await expect(card.locator("[data-tool=claude] [data-action=tool-button]")).toHaveText("Sign in");
      await expect(card.locator("[data-tool=gh] [data-action=tool-button]")).toHaveText("Sign in");
    },
  },
  {
    name: "gh-code",
    board: "3.3 example 3's box: the one-time code with Copy and Open GitHub",
    host: { ...LOCAL_HOST, auth: { ...LOCAL_HOST.auth!, gh: { loggedIn: false, login: null } }, actions: [{ ...TOOL_ACTION, tool: "gh", kind: "signIn", code: "ABCD-1234", url: "https://github.com/login/device" }] },
    async check(card) {
      const gh = card.locator("[data-tool=gh]");
      await expect(gh.locator("[data-part=tool-code]")).toHaveText("ABCD-1234");
      await expect(gh.locator("[data-part=tool-code]")).toHaveCSS("color", CYAN);
      await expect(gh.getByRole("button", { name: "Open GitHub" })).toBeVisible();
      await expect(gh.getByRole("button", { name: "Copy", exact: true })).toBeVisible();
    },
  },
  {
    name: "code-field",
    board: "3.3 example 2 with D7: the engine's waitsForCode fact, the sign-in page's line and Open, and the code field",
    host: { ...LOCAL_HOST, auth: { ...LOCAL_HOST.auth!, claude: { loggedIn: false, account: null } }, actions: [{ ...TOOL_ACTION, kind: "signIn", state: { kind: "waitsForCode" }, url: "https://claude.ai/oauth/authorize?code=true&state=sample" }] },
    async check(card) {
      // Final review C1: the link and the field show together; P5-C9: the page opens only on the user's press.
      const claude = card.locator("[data-tool=claude]");
      await expect(claude).toContainText("Open the sign-in page and sign in. Then paste the code the page shows.");
      await expect(claude.getByRole("button", { name: "Open the sign-in page" })).toBeVisible();
      await expect(claude.getByRole("textbox", { name: "The code your browser shows" })).toBeVisible();
      await expect(claude.getByRole("button", { name: "Send" })).toBeVisible();
    },
  },
  {
    name: "sign-in-timed-out",
    board: "3.3 FAILS: a sign-in that times out, Try again",
    host: { ...LOCAL_HOST, auth: { ...LOCAL_HOST.auth!, gh: { loggedIn: false, login: null } }, actions: [{ ...TOOL_ACTION, tool: "gh", kind: "signIn", state: { kind: "failed", reason: "the sign-in timed out after 10 minutes" } }] },
    async check(card) {
      const gh = card.locator("[data-tool=gh]");
      await expect(gh).toContainText("sign-in failed: the sign-in timed out after 10 minutes");
      await expect(gh.locator("[data-action=tool-button]")).toHaveText("Try again");
    },
  },
  {
    name: "api-key",
    board: "3.3's gold line: an API key is set in the shell (D16)",
    host: { ...LOCAL_HOST, probe: { ...LOCAL_HOST.probe!, apiKey: true } },
    async check(card) {
      const line = card.locator("[data-part=api-key-line]");
      await expect(line).toHaveText("An API key is set in your shell. Agent use will be billed to that key, not to your plan.");
      await expect(line).toHaveCSS("border-top-color", GOLD);
    },
  },
  {
    name: "other-account",
    board: "D5, Review Focus 2: signed in to another GitHub account, a red row and no ✓",
    host: { ...LOCAL_HOST, auth: { ...LOCAL_HOST.auth!, gh: { loggedIn: true, login: "other-b" } }, account: { kind: "other", login: "other-b", workspace: "reviewer-a" } },
    async check(card) {
      const gh = card.locator("[data-tool=gh]");
      await expect(gh.locator("[data-part=tool-state]")).toHaveText("signed in as @other-b; Jarvis uses @reviewer-a");
      await expect(gh.locator("[data-part=tool-state]")).toHaveCSS("color", RED);
      await expect(gh.locator("[data-mark]")).toHaveAttribute("data-mark", "bad");
    },
  },
];

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  test.describe(`the tool rows of boards 3.3 and 0.1 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({
      viewport: { width: viewport.width, height: viewport.height },
      reducedMotion: "reduce",
      ...(narrow && { hasTouch: true, isMobile: true }),
    });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    for (const state of TOOL_ROW_STATES) {
      test(`board ${state.board}`, async ({ page, hud }) => {
        const root = await openFirstLaunch(page, hud, { hosts: [state.host] });
        const card = root.locator('[data-machine="This machine"]');
        await state.check(card);
        await calm(page);
        await checkAndSave(page, `the tool rows: ${state.name}`, `${shots}tool-row-${state.name}.png`);
      });
    }
  });
}

/*
 * User-flow P5 Task 8, board 3.9: Settings, Machines uses the same machine cards as the first launch, each with its
 * tick, its tool rows and agents at once, then its actions together (Rescan, Up, Down, Test; issue #60), and its details
 * (clone folders, tool paths with the PATH folded, QA address), side by side as the width grows.
 * Three machines: this one (all found), a WSL distro (all found), and an ssh machine whose GitHub is not signed in,
 * with its Test's eight steps open. Each viewport saves `settings-machines.png`.
 */
for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  test.describe(`Settings, Machines of board 3.9 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({
      viewport: { width: viewport.width, height: viewport.height },
      reducedMotion: "reduce",
      ...(narrow && { hasTouch: true, isMobile: true }),
    });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("board 3.9: the same cards, a tool row that needs the user, and a machine's Test", async ({ page, hud }) => {
      await hud.open(FIXTURE);
      const wsl: HostView = { ...LOCAL_HOST, name: "Ubuntu-24.04", kind: { type: "wsl", distro: "Ubuntu-24.04" } };
      const box: HostView = { ...LOCAL_HOST, name: "build-box", kind: { type: "ssh", alias: "build-box" }, settings: { ...LOCAL_HOST.settings, agentsAtOnce: 1 }, auth: { ...LOCAL_HOST.auth!, gh: { loggedIn: false, login: null } } };
      await devHook(page, "setHosts", [LOCAL_HOST, wsl, box]);
      await openSettings(page, "hosts");
      const card = page.locator('[data-machine="build-box"]');
      await expect(card.getByRole("checkbox", { name: "Agents may run on build-box" })).toBeChecked();
      await expect(card.locator("[data-tool=gh] [data-action=tool-button]")).toHaveText("Sign in");
      await expect(card.locator("[data-tool=gh] [data-part=tool-state]")).toHaveCSS("color", GOLD);
      await expect(page.locator('[data-machine="This machine"] [data-tool=claude] [data-mark]')).toHaveAttribute("data-mark", "ok");
      // The rail and the section's head say who needs the user, in gold (board 3.9).
      await expect(page.locator("[data-part=hosts-need-you]")).toContainText("1 machine needs you: build-box");
      await expect(page.locator("[data-part=hosts-need-you]")).toHaveCSS("border-top-color", GOLD);
      if (!narrow) {
        // The phone shows the section alone; its list, with the same mark, is one Back away.
        await expect(page.locator("[data-action=open-section][data-section=hosts]")).toContainText(/needs you/i);
      }
      // One card per machine: a shut card's footer line holds the first clone folder and the QA address; the kind shows
      // once. Issue #60: open, a card shows each value once, in its field, and the machine's actions sit together:
      // Rescan, Up, Down and Test.
      const shut = page.locator('[data-machine="This machine"]');
      await expect(shut.locator("[data-part=clone-folder-fact]")).toBeVisible();
      await expect(shut.locator("[data-part=qa-address-fact]")).toBeVisible();
      await expect(card.locator("[data-part=clone-folder-fact]")).toBeVisible();
      await card.locator("[data-action=toggle-host]").click();
      await expect(card.locator("[data-part=clone-folder-fact]")).toHaveCount(0);
      await expect(card.locator("[data-part=clone-root-path]")).toHaveCount(0);
      await expect(card.getByRole("group", { name: "Actions of build-box" }).getByRole("button")).toHaveText(["Rescan", "Up", "Down", "Test"]);
      await expect(card.locator("[data-part=host-kind]")).toHaveCount(0);
      await card.getByRole("button", { name: "Test build-box" }).click();
      await expect(card.locator("[data-part=test-step]")).toHaveCount(8);
      await calm(page);
      await checkAndSave(page, "Settings, Machines", `${shots}settings-machines.png`);
    });
  });
}

/*
 * User-flow P5 Task 9, board 3.4 (and 0.1): the first launch's Repositories screen. Three machines of the parity
 * fixture's kind: this one and a WSL distro hold acme/web, the distro holds acme/tools, this one acme/old-site
 * (board 3.4's acme/demo, acme/api and acme/old-site: the parity fixture connects acme/demo and acme/api already, so
 * the found ones take other names). Nothing starts ticked (P5-R11: the board draws its rows ticked, the ruling wins);
 * the shot ticks acme/web on both machines in order and acme/tools on the distro, as the board does, so build-box
 * says Jarvis clones it when ticked. The Machines tab's order holds a gone machine (old-box), with Remove. Board 3.11 draws the Permissions tab; the Machines tab follows its frame (the
 * five tabs, a Setup row with its source chip, Reset) and board 0.1's colours. Each viewport saves
 * `first-launch-repositories.png`, `pick-from-github.png` and `settings-repo-machines.png`.
 */
const REPO_HOSTS: HostView[] = [
  { ...LOCAL_HOST, clones: [{ repo: "acme/web", path: "~/Repositories/web" }, { repo: "acme/old-site", path: "~/code/old-site" }] },
  { ...LOCAL_HOST, name: "Ubuntu", kind: { type: "wsl", distro: "Ubuntu" }, clones: [{ repo: "acme/web", path: "~/Repositories/web" }, { repo: "acme/tools", path: "~/Repositories/tools" }], settings: { ...LOCAL_HOST.settings, cloneRoots: [] } },
  { ...LOCAL_HOST, name: "build-box", kind: { type: "ssh", alias: "build-box" }, clones: [], settings: { ...LOCAL_HOST.settings, cloneRoots: [] } },
];

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  test.describe(`the Repositories screen of board 3.4 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({
      viewport: { width: viewport.width, height: viewport.height },
      reducedMotion: "reduce",
      ...(narrow && { hasTouch: true, isMobile: true }),
    });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("board 3.4: found clones, a tie to two machines in order, a machine without the clone, Skip and Continue", async ({ page, hud }) => {
      const root = await openFirstLaunch(page, hud, { hosts: REPO_HOSTS });
      await root.getByRole("button", { name: "Continue" }).click();
      await expect(root.getByRole("heading", { level: 1, name: "Which repositories should Jarvis work in?" })).toBeVisible();
      await expect(root.locator("header").getByText("2 Repositories")).toHaveAttribute("aria-current", "step");
      // P5-R11: Jarvis ticks nothing (the parity fixture's connected repositories show apart, as connected).
      for (const box of await root.locator("[data-part=found-repositories]").getByRole("checkbox").all()) {
        await expect(box).not.toBeChecked();
      }
      const web = root.locator('[data-repo="acme/web"]');
      // Parity M3: an unticked row is one line and "Not connected."; its chips show once it is ticked.
      await expect(web.locator("[data-part=not-connected]")).toHaveText("Not connected.");
      await expect(web.locator("[data-action=tie-machine]")).toHaveCount(0);
      await web.locator("[data-action=tick-repository]").check({ force: true });
      await web.locator('[data-machine="Ubuntu"] [data-action=tie-machine]').click();
      await web.locator('[data-machine="This machine"] [data-action=tie-machine]').click();
      await expect(web.locator("[data-part=tie-order]")).toHaveText("order: Ubuntu, This machine");
      // Board 3.4: the order at the end of the chips' line, its names in cyan.
      await expect(web.locator("[data-part=tie-order]").getByText("Ubuntu, This machine")).toHaveCSS("color", "rgb(79, 216, 255)");
      await expect(web.locator("[data-part=trust-line]")).toHaveText("Agents may run this repository's own hooks and tools.");
      // A ticked machine wears the accent (board 0.1: cyan, Jarvis acts there once the user said so).
      await expect(web.locator('[data-machine="Ubuntu"] label')).toHaveCSS("border-top-color", "rgb(79, 216, 255)");
      const tools = root.locator('[data-repo="acme/tools"]');
      await tools.locator("[data-action=tick-repository]").check({ force: true });
      await tools.locator('[data-machine="Ubuntu"] [data-action=tie-machine]').click();
      // P5-R33: a machine where nothing will be cloned says only that it lacks the clone.
      await expect(tools.locator('[data-machine="build-box"]')).toContainText("not on this machine");
      await expect(root.locator('[data-repo="acme/old-site"] [data-part=not-connected]')).toHaveText("Not connected.");
      await expect(root.locator('[data-repo="acme/old-site"] input[type=checkbox]').first()).not.toBeChecked();
      // P5-R32: acme/web ties to This machine, which holds its clone, and Ubuntu, which holds it too: no line. Pasting a
      // link with no chip gives one line, for the machine the engine clones on.
      await expect(root.locator("[data-part=clone-folder]")).toHaveCount(0);
      await root.locator("[data-field=repo-link]").fill("acme/new");
      await root.locator("[data-action=add-link]").click();
      await expect(root.locator("[data-part=clone-folder]")).toHaveCount(1);
      await expect(root.locator("[data-part=clone-folder]")).toContainText("Not on a machine yet? Jarvis clones it into");
      await expect(root.locator("[data-field=repo-link]")).toBeVisible();
      await expect(root.getByRole("button", { name: "Pick from GitHub" })).toBeVisible();
      await expect(root.getByRole("button", { name: "Skip" })).toBeVisible();
      await calm(page);
      await checkAndSave(page, "the first launch's Repositories screen", `${shots}first-launch-repositories.png`);
    });

    test("Pick from GitHub: the repositories the user can push to, none ticked", async ({ page, hud }) => {
      const root = await openFirstLaunch(page, hud, { hosts: REPO_HOSTS });
      await devHook(page, "setGithubRepos", [
        { repo: "acme/new-app", push: true, private: true },
        { repo: "acme/docs", push: true, private: false },
        { repo: "acme/handbook", push: false, private: false },
      ]);
      await root.getByRole("button", { name: "Continue" }).click();
      await root.getByRole("button", { name: "Pick from GitHub" }).click();
      const dialog = page.getByRole("dialog", { name: "Pick from GitHub" });
      await expect(dialog.getByRole("checkbox")).toHaveCount(3);
      await expect(dialog).toContainText("acme/handbook · read only: Jarvis cannot open a PR here");
      await dialog.getByRole("checkbox").first().click();
      await calm(page);
      await checkAndSave(page, "Pick from GitHub", `${shots}pick-from-github.png`);
      await dialog.getByRole("button", { name: "Add 1" }).click();
      await expect(root.locator('[data-repo="acme/new-app"] input[type=checkbox]').first()).toBeChecked();
    });

    test("Settings, a repository's Machines tab: an order with a gone machine, its clones, a failed one", async ({ page, hud }) => {
      await hud.open(FIXTURE);
      await devHook(page, "setHosts", REPO_HOSTS);
      // acme/api tied to Ubuntu, build-box and old-box, a machine since removed (P5-R5: its name stays, with Remove).
      await devHook(page, "take", [
        {
          id: "1795000000000-repoSetup-api-tie",
          kind: "repoSetup",
          repo: "acme/api",
          rows: { install: null, checks: null, parts: null, devServer: null, filesToCopy: null, prTemplate: null, reviewers: null, board: null, permissionMode: null, allowList: null, machines: { kind: "order", machines: ["Ubuntu", "build-box", "old-box"] } },
          at: "2026-11-18T09:30:00.000Z",
          doneAt: "2026-11-18T09:30:00.000Z",
          note: null,
        },
      ]);
      await devHook(page, "setRepoFacts", {
        "acme/api": {
          access: "read",
          clones: [
            { host: "Ubuntu", state: { kind: "found", path: "~/Repositories/api" } },
            { host: "build-box", state: { kind: "failed", reason: "no space left on device" } },
          ],
        },
      });
      await openSettings(page, "repositories");
      const section = page.locator("[data-part=repositories]");
      await section.locator('[data-repo-tab="acme/api"]').click();
      await section.getByRole("tab", { name: "Machines" }).click();
      const panel = section.locator("[role=tabpanel][data-repo-page=machines]");
      await expect(panel.locator("[data-tie-machine]")).toHaveCount(3);
      // Board 0.1: the gone machine's word is red, with Remove.
      const gone = panel.locator('[data-tie-machine="old-box"]');
      await expect(gone.getByText("gone")).toHaveCSS("color", "rgb(255, 90, 102)");
      await expect(gone.getByRole("button", { name: "Remove old-box" })).toBeVisible();
      // The row's head says its source once: SET HERE, the chip before the control.
      await expect(panel.locator("[data-part=aside]")).toHaveCount(1);
      await expect(panel).toContainText("read only: Jarvis cannot open a PR here");
      await expect(panel).toContainText("clone failed: no space left on device");
      await expect(panel.getByRole("button", { name: "Try again on build-box" })).toBeVisible();
      await calm(page);
      await checkAndSave(page, "Settings, a repository's Machines", `${shots}settings-repo-machines.png`);
    });
  });
}

/*
 * User-flow P5 Task 10, boards 7.3 and 3.12: About's Updates with no token row (the release repository is public), a
 * release ready with Install, and Install's question while agents work ("The agents keep running."); the rail's
 * Machines line names the ticked machines (board 3.9's rail, "WSL Ubuntu · build-box") with NEEDS YOU while a tool row
 * needs the user. This machine is unticked, so the line leaves it out. Each viewport saves `about-updates.png`,
 * `about-install-question.png` and `settings-rail-machines.png`.
 */
for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  test.describe(`About and the rail lines of boards 7.3 and 3.12 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("board 7.3: Updates has its line and Install, no token row; Install asks while agents work", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "setUpdate", { state: "available", current: "0.3.0", version: "0.3.1", notes: null });
      await openSettings(page, "about");
      const about = page.locator("[data-part=settings-dialog] [data-part=about]");
      await expect(about.locator("[data-part=update-line]")).toHaveText("v0.3.1 is ready");
      await expect(about.locator("[data-part=update-line]")).toHaveCSS("color", GOLD);
      await expect(about.locator("input")).toHaveCount(0);
      await expect(about).not.toContainText(/token/i);
      await expect(about.locator("[data-part=about-facts] dt")).toHaveText(["Engine", "Protocol", "GitHub", "Agent windows", "Updates", "Data folder", "Log"]);
      await calm(page);
      await checkAndSave(page, "About, updates", `${shots}about-updates.png`);
      await about.locator("[data-action=update-install]").click();
      const asked = page.locator("[data-part=update-install-dialog]");
      await expect(asked.getByRole("heading")).toHaveText("Agents are working. Install v0.3.1 and restart?");
      await expect(asked.locator("[data-part=confirm-detail]")).toHaveText("The agents keep running.");
      await calm(page);
      await checkAndSave(page, "About, Install's question", `${shots}about-install-question.png`, { view: true });
    });

    test("board 3.12: the rail's Machines line names the ticked machines, NEEDS YOU in gold", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      const here: HostView = { ...LOCAL_HOST, settings: { ...LOCAL_HOST.settings, agents: false } };
      const wsl: HostView = { ...LOCAL_HOST, name: "WSL Ubuntu", kind: { type: "wsl", distro: "Ubuntu" } };
      const box: HostView = { ...LOCAL_HOST, name: "build-box", kind: { type: "ssh", alias: "build-box" }, auth: { ...LOCAL_HOST.auth!, gh: { loggedIn: false, login: null } } };
      await devHook(page, "setHosts", [here, wsl, box]);
      await page.getByTestId("settings").click();
      const nav = page.locator("[data-part=settings-dialog] [data-part=settings-nav]");
      await expect(nav).toBeVisible();
      const machines = nav.locator("[data-action=open-section][data-section=hosts]");
      await expect(machines.locator("[data-part=state]")).toHaveText("WSL Ubuntu · build-box");
      await expect(machines).toContainText(/needs you/i);
      await calm(page);
      await checkAndSave(page, "Settings rail, Machines", `${shots}settings-rail-machines.png`, { view: true });
    });
  });
}

/*
 * User-flow P5 final fix wave, parity judge pass 1 M9: the P5 states that had no shot. The two hold words of P5-C6 and
 * P5-C7 (AGENTS OFF, TWO ACCOUNTS with its phone form 2 ACCOUNTS) and the Tie's CLONING (final review I2), as cells and
 * as lines of What holds work now; the whole eight-step test box of a Settings machine; the top of Settings › Machines;
 * a machine that is down there (its red state, ssh's last line, MACHINE DOWN on the rail, P5-R31); the foot of the
 * Repositories screen (the clone-folder line with Change, Skip and Continue); a read-only connected repository and a
 * failed clone with Try again (board 3.4's FAILS); and a sign-in seen from a remote device (P5-R34). Each viewport saves
 * `cell-held-<word>-<id>.png`, `holds-p5.png`, `settings-machine-test.png`, `settings-machines-top.png`,
 * `settings-machine-down.png`, `first-launch-repositories-foot.png`, `first-launch-repositories-fails.png` and
 * `remote-sign-in.png`.
 */
const P5_HOLDS = [
  { item: "acme-demo-33", reason: "waits: agents may not run on Build box", wait: "unticked" },
  { item: "acme-demo-34", reason: "Machines are signed in to GitHub as @reviewer-a and @other-b: sign them in to one account", wait: "otherAccount" },
  { item: "acme-demo-39", reason: "waits for its clone on This machine", wait: "cloning" },
  { item: "acme-demo-109", reason: "no machine of this repository is up", wait: "machineDown" },
] as const;

/** Each P5 hold's cell: its whole word, its phone form and its shot's name. */
const P5_HOLD_WORDS = {
  "acme-demo-33": ["AGENTS OFF", "AGENTS OFF", "held-agents-off"],
  "acme-demo-34": ["TWO ACCOUNTS", "2 ACCOUNTS", "held-two-accounts"],
  "acme-demo-39": ["CLONING", "CLONING", "held-cloning"],
} as const;

const DOWN_BOX: HostView = {
  ...LOCAL_HOST,
  name: "build-box",
  kind: { type: "ssh", alias: "build-box" },
  state: { type: "unreachable", since: "2026-11-28T09:12:00.000Z", reason: "ssh: connect to host build-box port 22: Connection timed out" },
};

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  test.describe(`the P5 states with no shot of pass 1 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("AGENTS OFF, TWO ACCOUNTS and CLONING: each a cell's HELD word and a line of What holds work now", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "setHolds", [...P5_HOLDS]);
      for (const [id, [whole, phone, name]] of Object.entries(P5_HOLD_WORDS)) {
        const hex = page.getByTestId(`hex-${id}`);
        const cell = page.locator(".cell", { has: hex });
        await expect(cell).toHaveAttribute("data-word", "HELD");
        await expect(cell).toHaveAttribute("data-sub", whole);
        await expect(cell.locator("[data-part=sub]")).toHaveText(narrow ? phone : whole, { useInnerText: true });
        await cell.scrollIntoViewIfNeeded();
        await calm(page);
        await checkAndSave(page, `cell ${id}`, `${shots}cell-${name}-${id}.png`, { part: cell });
      }
      await openSettings(page, "limits");
      const holds = page.locator("[data-part=settings-dialog] [data-part=limits] [data-part=holds-now]");
      await expect(holds.locator("[data-hold] [data-part=hold-reason]")).toHaveText(["AGENTS OFF", "TWO ACCOUNTS", "CLONING", "NO FREE MACHINE"]);
      await holds.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "What holds work now, the P5 words", `${shots}holds-p5.png`, { part: holds });
    });

    test("board 3.9: the top of Settings › Machines, a machine's whole test box, and a machine that is down", async ({ page, hud }) => {
      await hud.open(FIXTURE);
      const wsl: HostView = { ...LOCAL_HOST, name: "Ubuntu-24.04", kind: { type: "wsl", distro: "Ubuntu-24.04" } };
      await devHook(page, "setHosts", [LOCAL_HOST, wsl, DOWN_BOX]);
      await openSettings(page, "hosts");
      const dialog = page.locator("[data-part=settings-dialog]");
      const section = dialog.locator("[data-part=hosts]");
      await expect(section.getByRole("heading", { name: "Machines" })).toBeVisible();
      await expect(section.locator("[data-part=lead]")).toHaveText("Where agents may run. The same cards as in setup. Tick a machine to let agents run there.");
      await expect(section.getByRole("button", { name: "Re-check all" })).toBeVisible();
      await scrollOn(dialog, true);
      await calm(page);
      await checkAndSave(page, "Settings, Machines, its top", `${shots}settings-machines-top.png`, { view: true });

      // The down machine: its state in red, ssh's last line on the card; the rail says MACHINE DOWN in red (P5-R31).
      const down = page.locator('[data-machine="build-box"]');
      await expect(down.locator("[data-part=host-state]")).toHaveText(/^machine down since \d\d:\d\d$/);
      await expect(page.locator("[data-part=hosts-need-you]")).toContainText("1 machine is down: build-box");
      await expect(down.locator("[data-part=host-state]")).toHaveCSS("color", RED);
      await expect(down.locator("[data-part=host-reason]")).toHaveText("ssh: connect to host build-box port 22: Connection timed out");
      if (!narrow) {
        const rail = dialog.locator("[data-action=open-section][data-section=hosts] [data-part=tag]");
        // The current row is filled, its words dark; its left edge says red (the section's own row).
        await expect(rail).toHaveText(" · machine down");
      }
      await down.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "Settings, a machine that is down", `${shots}settings-machine-down.png`, { part: down });

      // A machine's Test: the whole box of eight steps and its verdict, below the fold of the page.
      const card = page.locator('[data-machine="Ubuntu-24.04"]');
      await card.getByRole("button", { name: "Test Ubuntu-24.04" }).click();
      const box = card.locator("[data-part=host-test]");
      await expect(box.locator("[data-part=test-step]")).toHaveCount(8);
      await expect(box.locator("[data-part=test-step][data-step=claude]")).toContainText("agent tool");
      // Parity N4: board 3.9's box head with the time; the clone sentence only with no clones found.
      await expect(box.locator("[data-part=test-head]")).toContainText(/Test · 8 steps/i);
      await expect(box).toHaveCSS("border-top-color", CYAN);
      await expect(box.locator("[data-part=test-verdict-next]")).toHaveCount(0);
      await box.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "Settings, a machine's test box", `${shots}settings-machine-test.png`, { part: box });
    });

    test("board 3.4: the foot of the Repositories screen, a read-only repository and a failed clone with Try again", async ({ page, hud }) => {
      const root = await openFirstLaunch(page, hud, { hosts: REPO_HOSTS });
      await devHook(page, "setRepoFacts", {
        "acme/api": {
          access: "read",
          clones: [
            { host: "This machine", state: { kind: "found", path: "~/Repositories/api" } },
            { host: "build-box", state: { kind: "failed", reason: "no space left on device" } },
          ],
        },
      });
      await root.getByRole("button", { name: "Continue" }).click();
      await root.locator("[data-field=repo-link]").fill("https://github.com/acme/new/issues/4");
      await root.locator("[data-action=add-link]").click();
      const folder = root.locator("[data-part=clone-folder]");
      await expect(folder).toHaveCount(1);
      await expect(folder.getByRole("button", { name: "Change" })).toBeVisible();
      const actions = root.locator("[data-part=repositories-actions]");
      await expect(actions.getByRole("button", { name: "Skip" })).toBeVisible();
      await actions.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "the Repositories screen's foot", `${shots}first-launch-repositories-foot.png`, { view: true });

      const connected = root.locator("[data-part=connected-repositories]");
      const api = connected.locator('[data-repo="acme/api"]');
      await expect(api).toContainText("read only: Jarvis cannot open a PR here");
      await expect(api).toContainText("clone failed: no space left on device");
      await expect(api.getByRole("button", { name: "Try again on build-box" })).toBeVisible();
      // Parity M7: one rule per row, and the name after the ✓ without a second CONNECTED.
      await expect(api.locator("[data-part=connected-name]")).toHaveText(/acme\/api$/);
      await connected.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "the Repositories screen's FAILS", `${shots}first-launch-repositories-fails.png`, { part: connected });
    });

    test("P5-R34: a sign-in seen from a remote device says it runs on the desktop, with no code and no address", async ({ page }) => {
      await openHud(page, FIXTURE, "remote");
      const signingIn: HostView = {
        ...LOCAL_HOST,
        auth: { ...LOCAL_HOST.auth!, gh: { loggedIn: false, login: null } },
        actions: [{ tool: "gh", kind: "signIn", state: { kind: "running" }, tail: ["! First copy your one-time code: ABCD-1234"], code: "ABCD-1234", url: "https://github.com/login/device", startedAt: "2026-11-28T09:00:00Z" }],
      };
      await devHook(page, "setHosts", [signingIn]);
      await openSettings(page, "hosts");
      const gh = page.locator('[data-machine="This machine"] [data-tool=gh]');
      await expect(gh.locator("[data-part=tool-on-the-desktop]")).toHaveText("Sign-in runs on the desktop.");
      await expect(gh).not.toContainText("ABCD-1234");
      await expect(gh.locator("[data-action=open-sign-in]")).toHaveCount(0);
      await gh.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "a remote device's sign-in row", `${shots}remote-sign-in.png`, { part: gh });
    });
  });
}

/*
 * User-flow P6 Task 11: Settings › Remote HUD to board 7.4 (and board 3.12's rail, its Access line; board 0.1's state
 * system: the address cyan, a device paired by itself green, one confirmed by you gold, a failed serve red). The
 * fixture has no gateway: the spec injects the engine's views with the dev hooks, and gives `gateway.pair` its reply
 * (`setPairReply`: the fake engine restates no rule). Each viewport saves `remote-hud-served.png` (the section, view),
 * `remote-hud-pane.png` (Tailscale's pane with the QR code), `remote-hud-devices.png`, `remote-hud-found.png` (off,
 * Tailscale found), `remote-hud-no-tailscale.png` (D12) and `remote-hud-serve-failed.png` (D14).
 */
const REMOTE_DEVICES: GatewayView["devices"] = [
  { id: "a1b2c3d4e5f60718", name: "Safari on iPhone", pairedBy: "itself", pairedAt: "2026-10-30T08:00:00Z", lastSeenAt: "2026-10-30T09:58:00Z", connected: true },
  { id: "0817f6e5d4c3b2a1", name: "Chrome on Windows", pairedBy: "code", pairedAt: "2026-10-29T18:00:00Z", lastSeenAt: "2026-10-30T08:00:00Z", connected: false },
];

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  test.describe(`board 7.4, the Remote HUD at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("served with its address and QR code, pair by itself, the devices; then off with Tailscale found, none, and a failed serve", async ({ page }) => {
      await openHud(page, FIXTURE, "desktop");
      await setPairReply(page, readFixture(FIXTURE).now);
      await devHook(page, "setGateway", { ...SERVED, pairByItself: true, devices: REMOTE_DEVICES });
      await openSettings(page, "remote");
      const dialog = page.locator("[data-part=settings-dialog]");
      const section = dialog.locator("[data-part=gateway]");
      await expect(section.getByRole("heading", { name: "Remote HUD" })).toBeVisible();
      // The section's own `remote.check` on open is answered (`setPairReply`): no refusal line, no "fixture has no reply" box.
      await expect(section.locator("[data-part=remote-reasons]")).toHaveCount(0);
      await expect(dialog).not.toContainText("the fixture has no reply");
      if (!narrow) {
        // Board 3.12's rail: ACCESS · Remote HUD, its line board 7.4's "on · 1 paired device" (here two).
        await expect(dialog.locator("[data-action=open-section][data-section=remote]")).toHaveAccessibleName("Remote HUD on · 2 paired devices");
      }
      await expect(section.getByRole("switch", { name: "Open Jarvis on your phone" })).toHaveAttribute("aria-checked", "true");
      await expect(section.locator("[data-part=tailscale-line]")).toHaveText("Tailscale found on this computer");
      await expect(section.locator("[data-part=tailscale-found]")).toHaveCSS("color", GREEN);
      await expect(section.locator("[data-part=address]")).toHaveText(SERVED_ADDRESS);
      await expect(section.locator("[data-part=address]")).toHaveCSS("color", CYAN);
      const qr = section.getByRole("img", { name: "QR code to pair a phone" });
      await expect(qr).toBeVisible();
      await expect(section.locator("[data-part=qr-line]")).toHaveText("Scan the code with the phone. It works once, for 10 minutes.");
      await expect(section.locator("[data-part=pair-code]")).toHaveText("ABCD 2345");
      await expect(section.locator("[data-part=pair-countdown]")).toHaveText("Good for 10:00 · single use");
      await expect(section.getByRole("group", { name: "Pair by itself" })).toContainText("Devices on your Tailscale, signed in as user@example.invalid: pair by themselves");
      // Board 7.4 has no "This network only" address (ruling 2), and no device name field (D5).
      await expect(section).not.toContainText(/this network only/i);
      await expect(section.getByRole("textbox")).toHaveCount(0);
      await calm(page);
      await checkAndSave(page, "the Remote HUD served", `${shots}remote-hud-served.png`, { view: true });
      const pane = section.locator("[data-part=tailscale]");
      await pane.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "Tailscale's pane with the QR code", `${shots}remote-hud-pane.png`, { part: pane });

      const itself = section.locator('[data-device="Safari on iPhone"] [data-part=paired-by]');
      const confirmed = section.locator('[data-device="Chrome on Windows"] [data-part=paired-by]');
      await expect(itself).toHaveText("paired by itself");
      await expect(itself).toHaveCSS("color", GREEN);
      await expect(confirmed).toHaveText("confirmed by you");
      await expect(confirmed).toHaveCSS("color", GOLD);
      await section.locator("[data-part=device-may]").scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "the paired devices", `${shots}remote-hud-devices.png`, { view: true });

      await devHook(page, "setGateway", { ...PAIRED, enabled: false, listening: false, pairByItself: true, devices: REMOTE_DEVICES });
      await expect(section.getByRole("button", { name: "Turn on with Tailscale" })).toBeVisible();
      await expect(section.locator("[data-part=turn-on-line]")).toHaveText("Jarvis runs the serve command itself.");
      await expect(qr).toHaveCount(0);
      await scrollOn(dialog, true);
      await calm(page);
      await checkAndSave(page, "off, Tailscale found", `${shots}remote-hud-found.png`, { view: true });

      await devHook(page, "setGateway", { ...PAIRED, enabled: false, listening: false, pairByItself: true, tailscale: { ...PAIRED.tailscale, state: { kind: "missing" }, dnsName: null, login: null }, devices: [] });
      await expect(section.getByRole("link", { name: "Get Tailscale" })).toHaveAttribute("href", "https://tailscale.com/download");
      await expect(section.locator("[data-part=address]")).toHaveCount(0);
      await calm(page);
      await checkAndSave(page, "no Tailscale", `${shots}remote-hud-no-tailscale.png`, { view: true });

      const failed: GatewayView = { ...SERVED, tailscale: { ...SERVED.tailscale, serve: { kind: "failed", reason: "Serve is not enabled on your tailnet.", link: "https://login.tail-example.invalid/f/serve?node=n1", command: null } } };
      await devHook(page, "setGateway", failed);
      const banner = section.locator("[data-part=serve-failed]");
      await expect(banner).toContainText("Serve is not enabled on your tailnet.");
      await expect(banner).toHaveCSS("border-top-color", RED);
      await banner.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "a serve that failed", `${shots}remote-hud-serve-failed.png`, { view: true });
    });
  });
}

/**
 * User-flow P6 Task 12: board 7.5, the phone's pair screen and the desktop's PAIR card (board 0.1: the card gold, the
 * user acts; PAIR filled gold, DENY red; a device that paired by itself a green line, no card). The phone opens the
 * fixture page with `&pair=scanned` (the code of the QR code's address; the fake has no join) and Pair makes the ask;
 * the dev hook shows the ended screen. The desktop's card and line come from the gateway the dev hook sets. Each
 * viewport saves `pair-phone-scanned.png`, `pair-phone-asked.png`, `pair-phone-ended.png`, `pair-card.png` (the
 * card), `pair-card-hud.png` (the HUD with the card above Needs you and the "paired by itself" line) and
 * `pair-card-settings.png` (the same card under the QR code in Settings, Remote HUD, Ruling P6-R6).
 */
for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  test.describe(`board 7.5, pair a phone at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("the phone: the scanned code with Pair, then waiting for PAIR with its name, then an ended code with Try again", async ({ page }) => {
      await open(page, FIXTURE, "&pair=scanned");
      const screen = page.locator("[data-view=pair]");
      await expect(screen.getByRole("heading", { name: "Pair this phone with Jarvis?" })).toBeVisible();
      await expect(screen).toContainText("You scanned the code on your computer. It works once, for 10 minutes.");
      await expect(screen).toContainText("Jarvis on");
      // The board's phone bar: "pair" at the line's end, beside the name.
      await expect(screen.getByText("pair", { exact: true })).toBeVisible();
      await expect(screen).toContainText("Your computer asks you to confirm. Then this page opens the HUD.");
      await expect(screen.getByRole("textbox")).toHaveCount(0);
      const pair = screen.getByRole("button", { name: "Pair" });
      await expect(pair).toHaveCSS("background-color", CYAN);
      await calm(page);
      await checkAndSave(page, "the phone's pair screen", `${shots}pair-phone-scanned.png`, { view: true });

      await pair.click();
      const waiting = screen.getByRole("status");
      await expect(waiting).toHaveText("Waiting for PAIR on your desktop or another paired device.");
      await expect(waiting).toHaveCSS("color", GOLD);
      await expect(screen).toContainText("Safari on iPhone");
      await calm(page);
      await checkAndSave(page, "the phone waits for PAIR", `${shots}pair-phone-asked.png`, { view: true });

      await devHook(page, "setPairing", { kind: "ended", problem: "This code ended. Make a new one in Settings, Remote HUD." });
      const ended = screen.getByRole("alert");
      await expect(ended).toHaveText("This code ended. Make a new one in Settings, Remote HUD.");
      await expect(ended).toHaveCSS("color", RED);
      await expect(screen.getByRole("button", { name: "Try again" })).toBeVisible();
      await calm(page);
      await checkAndSave(page, "an ended code", `${shots}pair-phone-ended.png`, { view: true });
    });

    test("the desktop: the gold PAIR card above Needs you, PAIR and DENY, and a device that paired by itself", async ({ page }) => {
      await openHud(page, FIXTURE, "desktop");
      const now = Date.parse(readFixture(FIXTURE).now);
      const at = (offsetMs: number) => new Date(now + offsetMs).toISOString();
      const asked: GatewayView = {
        ...SERVED,
        asks: [{ id: "k1", name: "Safari on iPhone", askedAt: at(-60_000), expiresAt: at(9 * 60_000) }],
        devices: [{ id: "0817f6e5d4c3b2a1", name: "Chrome on Android", pairedBy: "itself", pairedAt: at(-120_000), lastSeenAt: at(-60_000), connected: true }],
      };
      await devHook(page, "setGateway", asked);
      const card = page.locator("[data-part=pair-card]");
      await expect(card.getByRole("heading", { name: "Safari on iPhone asks to pair." })).toBeVisible();
      await expect(card).toContainText("Pair · a new device");
      await expect(card).toContainText("It used the code from Settings, Remote HUD, 1 minute ago.");
      await expect(card).toHaveCSS("border-top-color", GOLD);
      await expect(card.getByRole("button", { name: "Pair" })).toHaveCSS("background-color", GOLD);
      await expect(card.getByRole("button", { name: "Deny" })).toHaveCSS("border-top-color", RED);
      const line = page.locator("[data-part=paired-by-itself]");
      await expect(line).toHaveText("Chrome on Android paired by itself.");
      await expect(line.locator("p")).toHaveCSS("color", GREEN);
      // Above Needs you: the first card of the Questions' column.
      await expect(page.locator("[data-part=question] article").first()).toHaveAttribute("data-part", "pair-card");
      await card.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "the PAIR card", `${shots}pair-card.png`, { part: card });
      await checkAndSave(page, "the HUD with the PAIR card", `${shots}pair-card-hud.png`, { view: true });

      // Ruling P6-R6: Settings is modal, so the same card shows in Remote HUD under the QR code; no live region there.
      await setPairReply(page, readFixture(FIXTURE).now);
      await openSettings(page, "remote");
      const section = page.locator("[data-part=settings-dialog] [data-part=gateway]");
      await expect(section.getByRole("img", { name: "QR code to pair a phone" })).toBeVisible();
      const inSettings = section.locator("[data-part=pair-card]");
      await expect(inSettings.getByRole("heading", { name: "Safari on iPhone asks to pair." })).toBeVisible();
      await expect(inSettings).toHaveCSS("border-top-color", GOLD);
      await expect(section.locator("[data-part=pair-announce]")).toHaveCount(0);
      await inSettings.scrollIntoViewIfNeeded();
      await calm(page);
      await checkAndSave(page, "the PAIR card in Settings, Remote HUD", `${shots}pair-card-settings.png`, { view: true });
    });
  });
}

/*
 * Issue #67: the QA card's Run automated QA, on today's QA card (its board: the QA card, orange QA tone). #105's card in
 * three states: with the new button, while the run runs, and once it came back, each test pre-filled with its verdict,
 * evidence line and screenshot thumbnail. Each viewport saves
 * `qa-automated-button.png`, `qa-automated-running.png` and `qa-automated-done.png`.
 */
const QA_AUTOMATED_CARD = "acme-demo-105-1";

/** The screenshot asset of #105's test `id`, as the engine stores one (`qa_run::shot_asset`). */
const qaShot = (id: string) => ({ id: `qa-${QA_AUTOMATED_CARD}-1793354280000-${id}.jpg`, name: `${id}.jpg`, contentType: "image/jpeg", sizeBytes: 48211 });

/**
 * #105's two tests once the run came back: QA1 passed, with its screenshot; QA2 could not run, with none, so it is the one
 * left open for the user (`fixtures/samples/question-qa-automated.json` holds the same shape on the sample card).
 */
const QA_AUTOMATED_TESTS = ((state.questions?.[QA_AUTOMATED_CARD] as { tests: { id: string }[] }).tests ?? []).map((test, index) =>
  index === 0
    ? { ...test, automated: { verdict: "passed", evidence: "After the login the dashboard showed, with no second login page.", screenshot: qaShot(test.id) } }
    : { ...test, automated: { verdict: "blocked", evidence: "The session could not be made to expire in the browser, so the step could not run." } },
);

/** Draws a page as a headless browser's screenshot would show it, as a JPEG's base64, and stores it as each test's asset. */
async function putQaShots(page: Page): Promise<void> {
  const base64 = await page.evaluate(async () => {
    const canvas = new OffscreenCanvas(1280, 800);
    const draw = canvas.getContext("2d")!;
    draw.fillStyle = "#f4f5f7";
    draw.fillRect(0, 0, 1280, 800);
    draw.fillStyle = "#1f2937";
    draw.fillRect(0, 0, 1280, 72);
    draw.fillStyle = "#ffffff";
    draw.fillRect(64, 140, 1152, 560);
    draw.fillStyle = "#2563eb";
    draw.fillRect(1056, 104, 160, 28);
    draw.fillStyle = "#d1d5db";
    for (let row = 0; row < 8; row++) {
      draw.fillRect(96, 180 + row * 60, 1088, 2);
    }
    const blob = await canvas.convertToBlob({ type: "image/jpeg", quality: 0.7 });
    const bytes = new Uint8Array(await blob.arrayBuffer());
    return btoa(Array.from(bytes, (byte) => String.fromCharCode(byte)).join(""));
  });
  for (const test of QA_AUTOMATED_TESTS) {
    const shot = "screenshot" in test.automated ? test.automated.screenshot : null;
    if (shot) {
      await devHook(page, "putAsset", { meta: { id: shot.id, name: shot.name, contentType: shot.contentType }, base64 });
    }
  }
}

for (const viewport of VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  test.describe(`the QA card's Run automated QA of issue #67 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("the card with Run automated QA, while it runs, and pre-filled once it came back", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await page.getByTestId("hex-acme-demo-105").click();
      const card = page.getByTestId(`question-${QA_AUTOMATED_CARD}`);
      await showCard(page, QA_AUTOMATED_CARD);
      await expect(card).toHaveCSS("border-top-color", ORANGE);
      const run = card.getByRole("button", { name: "Run automated QA" });
      await expect(run).toBeEnabled();
      await expect(card.getByRole("status")).toHaveCount(0);
      if (narrow) {
        expect((await run.boundingBox())!.height, "Run automated QA is a touch target").toBeGreaterThanOrEqual(44);
      }
      await checkAndSave(page, "the QA card with Run automated QA", `${shots}qa-automated-button.png`, { part: card });

      await run.click();
      await expect.poll(async () => (await page.evaluate(() => window.__jarvisDev!.inbox())).filter((doc) => doc.kind === "command" && doc.type === "runAutomatedQa" && doc.item === "acme-demo-105").length).toBe(1);
      await devHook(page, "apply", { questions: { [QA_AUTOMATED_CARD]: { automated: { kind: "running", at: "2026-10-30T09:58:00.000Z" } } } });
      await expect(card.getByRole("status")).toHaveText("Automated QA running");
      await expect(card.getByRole("status")).toHaveCSS("color", ORANGE);
      await expect(run).toBeDisabled();
      await showCard(page, QA_AUTOMATED_CARD);
      await checkAndSave(page, "the QA card while its automated QA runs", `${shots}qa-automated-running.png`, { part: card });

      await putQaShots(page);
      await devHook(page, "apply", { questions: { [QA_AUTOMATED_CARD]: { automated: { kind: "done", at: "2026-10-30T09:58:00.000Z" }, tests: QA_AUTOMATED_TESTS } } });
      await expect(card.getByRole("status")).toHaveText("Automated QA done · check each verdict, then send");
      const results = card.locator("[data-part=qa-automated]");
      await expect(results).toHaveCount(2);
      await expect(results.first()).toContainText("Automated · passed");
      await expect(results.last()).toContainText("Automated · could not run");
      await expect(card.getByRole("button", { name: /^View QA\d\.jpg$/ })).toHaveCount(1);
      await expect(card.getByText("1 of 2 tested")).toBeVisible();
      // The test that could not run is the one left open for the user.
      await expect(card.locator('[aria-current="step"]')).toContainText("QA2");
      const overflow = await card.evaluate((element) => [...element.querySelectorAll("*")].filter((child) => child.getBoundingClientRect().right > element.getBoundingClientRect().right + 0.5).length);
      expect(overflow, "nothing sticks out of the card").toBe(0);
      await showCard(page, QA_AUTOMATED_CARD);
      await checkAndSave(page, "the QA card pre-filled by its automated QA", `${shots}qa-automated-done.png`, { part: card });

      // A thumbnail opens the image viewer.
      await card.getByRole("button", { name: "View QA1.jpg" }).click();
      await expect(page.getByRole("dialog", { name: "QA1.jpg" })).toBeVisible();
    });
  });
}

/*
 * Issue #95: a QA round after a fix, on today's QA card (board 5.12 draws round 1 only). #105's card as round 2: QA1 is
 * a pass kept from round 1, its row naming the round and commit, and QA2 is asked again, open with its reason. Each
 * viewport saves `qa-round-2.png`.
 */
const QA_ROUND_2_TESTS = ((state.questions?.[QA_AUTOMATED_CARD] as { tests: { id: string }[] }).tests ?? []).map((test, index) =>
  index === 0
    ? { ...test, result: "pass", kept: { round: 1, sha: "4f2c1ab9d0e1f2a3" } }
    : { ...test, why: "The fix changed the redirect after the login, which this test follows." },
);

for (const viewport of VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  test.describe(`a QA round after a fix of issue #95 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("the kept pass names its round and commit, and the test asked again says why", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await page.getByTestId("hex-acme-demo-105").click();
      await devHook(page, "apply", { questions: { [QA_AUTOMATED_CARD]: { round: 2, tests: QA_ROUND_2_TESTS } } });
      const card = page.getByTestId(`question-${QA_AUTOMATED_CARD}`);
      await showCard(page, QA_AUTOMATED_CARD);
      await expect(card.locator("[data-part=qa-kept]")).toHaveText("Kept from round 1 · 4f2c1ab");
      await expect(card.locator('[aria-current="step"]')).toContainText("QA2");
      await expect(card.locator("[data-part=qa-why]")).toHaveText("Why this testThe fix changed the redirect after the login, which this test follows.");
      await expect(card.getByText("1 of 2 tested")).toBeVisible();
      const overflow = await card.evaluate((element) => [...element.querySelectorAll("*")].filter((child) => child.getBoundingClientRect().right > element.getBoundingClientRect().right + 0.5).length);
      expect(overflow, "nothing sticks out of the card").toBe(0);
      await checkAndSave(page, "a QA round 2 card with a kept pass", `${shots}qa-round-2.png`, { part: card });

      // The kept test opens on a press, so the tester can run it again.
      await card.getByRole("button", { name: /^QA1/ }).click();
      await expect(card.locator('[aria-current="step"]')).toContainText("Kept from round 1 · 4f2c1ab");
    });
  });
}

/*
 * Issue #84: the QA readiness check on today's QA card (no board draws it). #105's round-2 card of issue #95, its QA
 * server not ready behind the sign-in, then its session expired: the readiness line under Run automated QA with
 * Restart the QA server (Make a new session), beside the kept pass and the reason of the test asked again. Each
 * viewport saves `qa-not-ready.png` and `qa-session-expired.png`.
 */
for (const viewport of VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  test.describe(`the QA readiness check of issue #84 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("a server not ready says why with Restart the QA server, an expired session its step", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await page.getByTestId("hex-acme-demo-105").click();
      const ready = { kind: "notReady", at: "2026-10-30T09:58:00.000Z", reason: "500 on /api/me" };
      await devHook(page, "apply", { questions: { [QA_AUTOMATED_CARD]: { round: 2, tests: QA_ROUND_2_TESTS, ready } } });
      const card = page.getByTestId(`question-${QA_AUTOMATED_CARD}`);
      await showCard(page, QA_AUTOMATED_CARD);
      const line = card.locator("[data-part=qa-ready]");
      await expect(line).toHaveText("QA server not ready · 500 on /api/me");
      await expect(card.locator("[data-part=qa-kept]")).toHaveText("Kept from round 1 · 4f2c1ab");
      const restart = card.getByRole("button", { name: "Restart the QA server" });
      await expect(restart).toBeEnabled();
      if (narrow) {
        expect((await restart.boundingBox())!.height, "Restart the QA server is a touch target").toBeGreaterThanOrEqual(44);
      }
      const overflow = () => card.evaluate((element) => [...element.querySelectorAll("*")].filter((child) => child.getBoundingClientRect().right > element.getBoundingClientRect().right + 0.5).length);
      expect(await overflow(), "nothing sticks out of the card").toBe(0);
      await checkAndSave(page, "a QA card whose server is not ready", `${shots}qa-not-ready.png`, { part: card });

      const expired = { kind: "sessionExpired", at: "2026-10-30T09:58:00.000Z", file: ".auth/admin.json", renew: "npm run auth:save" };
      await devHook(page, "apply", { questions: { [QA_AUTOMATED_CARD]: { ready: expired } } });
      await expect(line).toHaveText("QA session expired · .auth/admin.json · make a new one: npm run auth:save");
      await expect(card.getByRole("button", { name: "Make a new session" })).toBeVisible();
      expect(await overflow(), "nothing sticks out of the card").toBe(0);
      await showCard(page, QA_AUTOMATED_CARD);
      await checkAndSave(page, "a QA card whose session expired", `${shots}qa-session-expired.png`, { part: card });
    });
  });
}

/*
 * Issue #63, the "Flower" (the canvas "Umbrella rendering", board P5-Flower): the epic #5365 is a cell at the heart of
 * its two asking children, on their ground, and every other cell fills the free slots in order: no tab, no extra row.
 * The board's state, put on the empty fixture through `dev.apply`: two asks of prd-chat, the epic's two asking children
 * of frontend, two PRs on others, a blocked one and three skipped, all of iteration I2026.
 */
const FLOWER_SAMPLE = readFixture("working").hud.items["acme-demo-101"]!;
const FLOWER_CHOICE = Object.values(readFixture("parity").hud.questions).find((question) => question.kind === "choice")!;

/** Item `n` of `acme/<repo>` worded by its fields, in the board's batch. */
function flowerItem(repo: string, n: number, title: string, fields: Record<string, unknown>): [string, Record<string, unknown>] {
  const sample = Object.fromEntries(Object.entries(FLOWER_SAMPLE).filter(([key]) => key !== "history"));
  return [`acme-${repo}-${n}`, { ...sample, repo: `acme/${repo}`, n, title, tldr: `${title}.`, batch: "run", worker: null, pr: null, next: "", history: {}, ...fields }];
}

const FLOWER_ON_OTHERS = { class: "in-review", pr: { number: 0, review: "REVIEW_REQUIRED", gates: ["ok", "ok", "wait", "na"] } };
const FLOWER_ITEMS = [
  flowerItem("prd-chat", 703, "Chat history paging", {}),
  flowerItem("prd-chat", 714, "Chat export", {}),
  flowerItem("frontend", 5365, "Sandbox the visualization of the hive", { class: "umbrella" }),
  flowerItem("frontend", 5416, "Sandbox the canvas", { parent: "acme-frontend-5365" }),
  flowerItem("frontend", 5475, "Sandbox the fonts", { parent: "acme-frontend-5365" }),
  flowerItem("reviewer", 740, "Review queue", { ...FLOWER_ON_OTHERS, pr: { ...FLOWER_ON_OTHERS.pr, number: 741 } }),
  flowerItem("reviewer", 1666, "Review reminders", { ...FLOWER_ON_OTHERS, pr: { ...FLOWER_ON_OTHERS.pr, number: 1667 } }),
  flowerItem("routing", 1626, "Route by label", { class: "blocked", next: "blocked by acme/api#88 (reviewer-a)" }),
  flowerItem("prd-chat", 704, "Chat search", { class: "skipped" }),
  flowerItem("frontend", 5397, "Old canvas", { class: "skipped" }),
  flowerItem("prd-chat", 713, "Chat themes", { class: "skipped" }),
];
const FLOWER_ASKS = ["acme-prd-chat-703", "acme-prd-chat-714", "acme-frontend-5416", "acme-frontend-5475"];
const FLOWER_STATE = {
  workspace: {
    batches: {
      run: { id: "run", name: "My iteration", mark: "I2026", source: { type: "iteration", project: "acme/7" }, iteration: 2026, state: "open", newItems: "ask", repos: ["acme/frontend"], beganAt: Date.parse("2026-11-23T09:00:00.000Z") },
    },
  },
  items: Object.fromEntries(FLOWER_ITEMS),
  questions: Object.fromEntries(FLOWER_ASKS.map((item) => [`${item}-1`, { ...FLOWER_CHOICE, id: `${item}-1`, item }])),
};

for (const viewport of VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  test.describe(`the flower of board P5-Flower at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("the epic sits at column 1 row 1, its children at column 0 and 1 of row 2, the other cells round them on the one lattice", async ({ page, hud }) => {
      await hud.open("empty");
      await devHook(page, "apply", FLOWER_STATE);
      const epic = page.getByTestId("hex-acme-frontend-5365");
      await expect(epic).toHaveAccessibleName("Epic #5365, 0 of 2 closed, acme-frontend-5365, Sandbox the visualization of the hive");
      await expect(page.getByTestId("tab-acme-frontend-5365")).toHaveCount(0);
      const place = (id: string) =>
        page.getByTestId(`hex-${id}`).evaluate((hex, phone) => {
          const style = (hex.parentElement as HTMLElement).style;
          return [style.getPropertyValue(phone ? "--px" : "--x"), style.getPropertyValue(phone ? "--py" : "--y")];
        }, narrow);
      // The lattice: 113 px a column and 130 a row on a desktop, 84 and 97 on a phone; every odd column half a row lower.
      const [step, row, drop] = narrow ? [84, 97, 48] : [113, 130, 65];
      const at = (column: number, line: number) => [`${column * step}px`, `${line * row + (column % 2) * drop}px`];
      expect(await place("acme-frontend-5365"), "the epic").toEqual(at(1, 1));
      expect(await place("acme-frontend-5416"), "its first child").toEqual(at(0, 2));
      expect(await place("acme-frontend-5475"), "its second child").toEqual(at(1, 2));
      // Every other cell fills the free slots in order: the asks on row 0, a PR before the epic, the rest after it.
      expect(await place("acme-prd-chat-703")).toEqual(at(1, 0));
      expect(await place("acme-prd-chat-714")).toEqual(at(2, 0));
      expect(await place("acme-reviewer-740")).toEqual(at(0, 1));
      expect(await place("acme-reviewer-1666")).toEqual(at(2, 1));
      expect(await place("acme-routing-1626")).toEqual(at(2, 2));
      // The epic cell: the territory's ground, its edge, its inner ring and its three lines; it never moves.
      const cell = page.locator(".cell-epic");
      await expect(cell.locator(".hx")).toHaveCSS("background-color", "rgb(36, 56, 74)");
      await expect(cell.locator(".cell-frame .cell-ring")).toHaveCSS("stroke", "rgb(143, 166, 186)");
      await expect(cell.locator(".cell-frame .cell-epic-ring")).toHaveCount(1);
      await expect(epic).toContainText(narrow ? "EPIC" : "EPIC · #5365");
      await expect(epic.locator("[data-part=sub]").filter({ visible: true })).toHaveText(narrow ? "0/2" : "0/2 CLOSED");
      expect(await cell.evaluate((element) => element.getAnimations({ subtree: true }).length)).toBe(0);
      // One ground under the epic and its children.
      await expect(page.locator(`svg[data-part=ground-${narrow ? "narrow" : "wide"}] polygon[data-part=tile]`)).toHaveCount(3);
      await expect(page.locator("[data-part=hive-label] p")).toContainText("Hive · 10 items · 1 epic");
      await calm(page);
      await checkAndSave(page, "the flower", `${shots}flower.png`, { part: page.getByTestId("hive") });
      await checkAndSave(page, "the flower, the page", `${shots}flower-page.png`, { view: true });
      // Its press selects the epic, as any cell's does.
      await epic.click();
      await expect(epic).toHaveAttribute("aria-pressed", "true");
      await expect(page.locator("[data-part=tldr]")).toContainText("Sandbox the visualization of the hive");
    });
  });
}

/** A Review card's head: the full oid the card is of, and its first twelve in the card's id. */
const REVIEW_HEAD = "4f1c2a9b7e3d4f1c2a9b7e3d4f1c2a9b7e3d4f1c";

/** Board R.5's three cards: the bump whose checks fail (Take over proposed), a teammate's PR (Approve), and a failed read. */
const REVIEW_CARDS = [
  {
    repo: "acme/api",
    n: 482,
    title: "Bump spring-boot from 3.4 to 3.5",
    author: "dependabot[bot]",
    size: { files: 6, additions: 41, deletions: 12 },
    checks: { pass: 10, fail: 2, pending: 0, skipping: 0, cancel: 0 },
    read: { summary: "A minor bump. Two tests fail because 3.5 removes a deprecated mapper option. The fix is small, but the bot cannot make it.", risk: "medium", proposed: "approve" },
    answers: ["approve", "requestChanges", "comment", "takeOver"],
    proposed: "takeOver",
  },
  {
    repo: "acme/engine-core",
    n: 324,
    title: "Add a timeout to the example runner",
    author: "teammate-a",
    size: { files: 4, additions: 64, deletions: 8 },
    checks: { pass: 6, fail: 0, pending: 0, skipping: 0, cancel: 0 },
    read: { summary: "Adds a timeout option. The default keeps today's behaviour.", risk: "low", proposed: "approve", draft: "Please stop the child process when the timeout ends, and add a test for the timeout path." },
    answers: ["approve", "requestChanges", "comment"],
    proposed: "approve",
  },
  {
    repo: "acme/api",
    n: 497,
    title: "Validate the import header",
    author: "teammate-a",
    size: { files: 7, additions: 120, deletions: 30 },
    checks: { pass: 8, fail: 0, pending: 0, skipping: 0, cancel: 0 },
    read: { summary: "", risk: "medium", error: "the model call timed out" },
    answers: ["approve", "requestChanges", "comment"],
    proposed: null,
  },
] as const;

const reviewCardId = (repo: string, n: number) => `review-${repo.replace("/", "-")}-${n}-${REVIEW_HEAD.slice(0, 12)}`;

/** The Reviews batch `b7` with board R.5's three review items, each with its open Review card. */
const reviewCardsPatch = () => ({
  workspace: { batches: { b7: REVIEWS_BATCH } },
  items: Object.fromEntries(
    REVIEW_CARDS.map(({ repo, n, title, author }) => [`${repo.replace("/", "-")}-${n}`, { ...reviewItem(repo, n, title, author), requestedReview: { ...reviewItem(repo, n, title, author).requestedReview, head: REVIEW_HEAD, headInFork: false } }]),
  ),
  questions: Object.fromEntries(
    REVIEW_CARDS.map(({ repo, n, author, size, checks, read, answers, proposed }) => [
      reviewCardId(repo, n),
      { kind: "review", item: `${repo.replace("/", "-")}-${n}`, repo, head: REVIEW_HEAD, author, size, checks, read: { head: REVIEW_HEAD, at: START_ASKED, ...read }, answers, proposed, askedAt: START_ASKED },
    ]),
  ),
});

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  // The Review desk Task 12: board R.5.
  test.describe(`the Review card of board R.5 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("the Review card under the Reviews chip: the proposed answer gold, the text field, a failed read", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "apply", reviewCardsPatch());
      const [bump, teammate, failed] = REVIEW_CARDS.map(({ repo, n }) => page.getByTestId(`question-${reviewCardId(repo, n)}`));
      // A Review card shows only under the Reviews chip.
      await expect(bump!).toHaveCount(0);
      await page.locator("[data-part=batch-chips]").getByRole("radio", { name: /^Reviews/ }).click();
      await showCard(page, reviewCardId("acme/api", 482));
      // One card at a time: the focus queue holds the other two.
      await expect(teammate!).toHaveCount(0);
      await expect(bump!.locator("> div").first()).toHaveText(`REVIEW? 1 of 3 · PR #482api`);
      await expect(bump!).toHaveCSS("border-top-color", GOLD);
      await expect(bump!.getByRole("heading", { name: "Bump spring-boot from 3.4 to 3.5" })).toBeVisible();
      // Board R.5's phone card leaves out the files count.
      await expect(bump!.getByText(narrow ? "dependabot · +41 −12 ·" : "dependabot · +41 −12 · 6 files ·")).toBeVisible();
      await expect(bump!.getByText("2 checks fail")).toHaveCSS("color", RED);
      for (const words of ["Risk medium", "Proposed: take over"]) {
        await expect(bump!.getByText(words, { exact: true })).toHaveCSS("color", GOLD);
      }
      const takeOver = bump!.getByRole("button", { name: "Take over" });
      await expect(takeOver).toHaveCSS("background-color", GOLD);
      if (narrow) {
        await expect(bump!.locator("[data-action=answer]")).toHaveText(["Take over"]);
        await expect(bump!.getByRole("button", { name: "More answers" })).toBeVisible();
        await expect(bump!.getByRole("link", { name: "Open the PR" })).toHaveCount(0);
      } else {
        await expect(bump!.locator("[data-action=answer]")).toHaveText(["Approve", "Request changes", "Comment", "Take over"]);
        await expect(bump!.getByRole("button", { name: "Approve" })).toHaveCSS("background-color", "rgba(0, 0, 0, 0)");
        await expect(bump!.getByRole("link", { name: "Open the PR" })).toHaveAttribute("href", "https://github.com/acme/api/pull/482");
      }
      await expect(bump!.getByRole("link", { name: "See the diff" })).toHaveAttribute("href", "https://github.com/acme/api/pull/482/files");
      // The skip line sits at the card's end on a desktop; the phone card has none (board R.5).
      const skipLine = bump!.getByText("Skip ends the item. It writes nothing to GitHub.");
      if (narrow) {
        await expect(skipLine).toHaveCount(0);
      } else {
        await expect(skipLine).toHaveCSS("text-align", "right");
      }
      await calm(page);
      await checkAndSave(page, "the Review card", `${shots}review-card.png`, { part: bump! });
      await checkAndSave(page, "the Review card over the HUD", `${shots}review-card-screen.png`);
      if (narrow) {
        await bump!.getByRole("button", { name: "More answers" }).click();
        await expect(bump!.locator("[data-action=answer]")).toHaveText(["Take over", "Approve", "Request changes", "Comment"]);
        await calm(page);
        await checkAndSave(page, "the Review card, More answers open", `${shots}review-card-more-answers.png`, { part: bump! });
      }

      // Skip for now: the next card, and nothing sent.
      await bump!.getByRole("button", { name: "Skip for now" }).click();
      await showCard(page, reviewCardId("acme/engine-core", 324));
      await teammate!.getByRole("button", { name: narrow ? "More answers" : "Request changes" }).click();
      if (narrow) {
        await teammate!.getByRole("button", { name: "Request changes" }).click();
      }
      await expect(teammate!.getByRole("textbox", { name: "Request changes · the read's draft, edit it" })).toHaveValue("Please stop the child process when the timeout ends, and add a test for the timeout path.");
      await expect(teammate!.getByRole("button", { name: "Send request changes" })).toBeVisible();
      await calm(page);
      await checkAndSave(page, "the Review card, Request changes pressed", `${shots}review-card-request-changes.png`, { part: teammate! });

      await teammate!.getByRole("button", { name: "Skip for now" }).click();
      await showCard(page, reviewCardId("acme/api", 497));
      await expect(failed!.getByText("The read failed: the model call timed out.")).toHaveCSS("color", GOLD);
      for (const words of ["Risk unknown", "No proposal"]) {
        await expect(failed!.getByText(words, { exact: true })).toHaveCSS("color", MUTED);
      }
      await expect(failed!.getByRole("button", { name: "Take over" })).toHaveCount(0);
      if (!narrow) {
        for (const name of ["Approve", "Request changes", "Comment"]) {
          await expect(failed!.getByRole("button", { name })).toHaveCSS("background-color", "rgba(0, 0, 0, 0)");
        }
      }
      await calm(page);
      await checkAndSave(page, "the Review card of a failed read", `${shots}review-card-failed-read.png`, { part: failed! });
    });
  });
}

/** One review item of the desk's boards: its PR, title, author, age in minutes, change facts and read. */
type DeskFacts = {
  repo: string;
  n: number;
  title: string;
  author: string;
  age: number;
  changes?: Record<string, unknown>;
  read?: Record<string, unknown>;
  extra?: Record<string, unknown>;
};

const deskId = (repo: string, n: number) => `${repo.replace("/", "-")}-${n}`;

/** A bump's change facts, read whole and every commit the bot's. */
const bumpFacts = (bumpFiles: string, extra: Record<string, unknown> = {}) => ({ head: REVIEW_HEAD, kind: "bump", additions: 6, deletions: 6, files: 2, filesComplete: true, botCommitsOnly: true, major: false, security: false, bumpFiles, devDependencies: false, ...extra });
const byRule = { head: REVIEW_HEAD, summary: "A patch bump.", risk: "low", proposed: "approve", byRule: true, at: START_ASKED };
const readOf = (summary: string, proposed = "approve", risk = "low") => ({ head: REVIEW_HEAD, summary, risk, proposed, at: START_ASKED });

/** The desk's review items as Items of the Reviews batch `b7`, each at `REVIEW_HEAD`, the oldest first by age. */
function deskItems(rows: readonly DeskFacts[]): Record<string, unknown> {
  return Object.fromEntries(
    rows.map(({ repo, n, title, author, age, changes, read, extra }) => {
      const base = reviewItem(repo, n, title, author);
      return [
        deskId(repo, n),
        {
          ...base,
          ...extra,
          requestedReview: {
            ...base.requestedReview,
            head: REVIEW_HEAD,
            createdAt: new Date(Date.parse(START_ASKED) - age * 60_000).toISOString(),
            ...(changes && { changes }),
            ...(read && { read }),
            ...((extra?.["requestedReview"] as object | undefined) ?? {}),
          },
        },
      ];
    }),
  );
}

/** A Review card of `row`, proposing `proposed`. */
const deskCard = ({ repo, n, author }: DeskFacts, proposed: string, summary: string) => [
  reviewCardId(repo, n),
  {
    kind: "review",
    item: deskId(repo, n),
    repo,
    head: REVIEW_HEAD,
    author,
    size: { files: 6, additions: 41, deletions: 12 },
    checks: { pass: 10, fail: proposed === "takeOver" ? 2 : 0, pending: 0, skipping: 0, cancel: 0 },
    read: readOf(summary, proposed === "takeOver" ? "approve" : proposed, "medium"),
    answers: author.endsWith("[bot]") ? ["approve", "requestChanges", "comment", "takeOver"] : ["approve", "requestChanges", "comment"],
    proposed,
    askedAt: START_ASKED,
  },
];

/** Board R.3's seven lane rows, oldest first. */
const LANE_ROWS: DeskFacts[] = [
  { repo: "acme/web-app", n: 415, title: "Bump vite from 7.1 to 7.2", author: "dependabot[bot]", age: 600, changes: bumpFacts("lock"), read: byRule },
  { repo: "acme/engine-core", n: 233, title: "Bump serde from 1.0.215 to 1.0.217", author: "dependabot[bot]", age: 590, changes: bumpFacts("manifestAndLock"), read: byRule },
  { repo: "acme/web-app", n: 502, title: "Bump eslint-plugin-react to 7.37.2", author: "dependabot[bot]", age: 580, changes: bumpFacts("lock"), read: byRule },
  { repo: "acme/api", n: 490, title: "Bump junit from 5.11 to 5.12", author: "dependabot[bot]", age: 570, changes: bumpFacts("lock", { devDependencies: true }), read: byRule },
  { repo: "acme/docs-site", n: 88, title: "Fix two broken links in the setup guide", author: "teammate-b", age: 560, changes: { head: REVIEW_HEAD, kind: "docs", additions: 2, deletions: 2, files: 1, filesComplete: true, botCommitsOnly: false }, read: readOf("Fixes two dead links.") },
  { repo: "acme/docs-site", n: 90, title: "Add the 2.4 notes to the changelog", author: "teammate-c", age: 550, changes: { head: REVIEW_HEAD, kind: "docs", additions: 18, deletions: 0, files: 1, filesComplete: true, botCommitsOnly: false }, read: readOf("Release notes, no code.") },
  { repo: "acme/engine-core", n: 318, title: "Rename a test helper", author: "teammate-a", age: 540, changes: { head: REVIEW_HEAD, kind: "tests", additions: 9, deletions: 9, files: 3, filesComplete: true, botCommitsOnly: false }, read: readOf("A rename.") },
];

/** Board R.3's first held rows, oldest first, with their holds and proposals; then 16 more of a teammate. */
const HELD_ROWS: (DeskFacts & { hold?: LaneHold; proposed?: string; summary?: string })[] = [
  { repo: "acme/web-app", n: 91, title: "Bump actions/checkout from 4 to 5", author: "dependabot[bot]", age: 500, changes: bumpFacts("manifest", { major: true }), hold: "majorBump", proposed: "approve", summary: "A major bump of the checkout action." },
  { repo: "acme/api", n: 482, title: "Bump spring-boot from 3.4 to 3.5", author: "dependabot[bot]", age: 490, changes: bumpFacts("manifestAndLock"), hold: "checksNotGreen", proposed: "takeOver", summary: "A minor bump. Two tests fail because 3.5 removes a deprecated mapper option. The fix is small, but the bot cannot make it." },
  { repo: "acme/engine-core", n: 324, title: "Add a timeout to the example runner", author: "teammate-a", age: 480, hold: "notABumpOrDocsOrTests", proposed: "approve", summary: "Adds a timeout option." },
  { repo: "acme/web-app", n: 507, title: "Bump react-router from 7 to 8", author: "dependabot[bot]", age: 470 },
  ...Array.from({ length: 16 }, (_, k) => ({ repo: "acme/api", n: 700 + k, title: `Change ${700 + k}`, author: "teammate-a", age: 400 - k, hold: "notABumpOrDocsOrTests" as const, proposed: "approve", summary: "A small change." })),
];

/** Board R.3: 7 rows in the lane, 20 one at a time, #507 still read. */
function deskBoardR3() {
  const held = HELD_ROWS.filter((row) => row.hold !== undefined);
  return {
    patch: {
      workspace: { batches: { b7: REVIEWS_BATCH } },
      items: deskItems([...LANE_ROWS, ...HELD_ROWS.map((row) => (row.proposed ? { ...row, read: readOf(row.summary!, row.proposed === "takeOver" ? "approve" : row.proposed, "medium") } : row))]),
      questions: Object.fromEntries(held.map((row) => deskCard(row, row.proposed!, row.summary!))),
    },
    views: <Record<string, Partial<ReviewItemView>>>{
      ...Object.fromEntries(LANE_ROWS.map(({ repo, n }) => [deskId(repo, n), { lane: { inLane: true, approvesByItself: false, sending: false } }])),
      ...Object.fromEntries(held.map(({ repo, n, hold }) => [deskId(repo, n), { lane: { inLane: false, hold, approvesByItself: false, sending: false } }])),
      [deskId("acme/web-app", 507)]: { reading: true, lane: { inLane: false, approvesByItself: false, sending: false } },
    },
  };
}

/** Board R.4: no lane row; a deep review and #507's card one at a time; ten rows after the answers. */
function deskBoardR4() {
  const verdict = (event: string) => ({ verdict: { event, commit: REVIEW_HEAD } });
  const approved = { ...verdict("approve"), approvedHead: REVIEW_HEAD };
  const answered: DeskFacts[] = [
    { repo: "acme/api", n: 482, title: "Bump spring-boot from 3.4 to 3.5", author: "dependabot[bot]", age: 490, extra: { worker: { state: "working", port: 3482, host: LOCAL_HOST.name }, pr: { number: 482, review: null, gates: ["ok", "red", "wait", "na"] }, requestedReview: { takenOver: { at: START_ASKED, head: REVIEW_HEAD } } } },
    { repo: "acme/engine-core", n: 324, title: "Add a timeout to the example runner", author: "teammate-a", age: 480, extra: { requestedReview: verdict("requestChanges") } },
    { repo: "acme/web-app", n: 91, title: "Bump actions/checkout from 4 to 5", author: "dependabot[bot]", age: 500, extra: { pr: { number: 91, review: "APPROVED", gates: ["ok", "run", "ok", "na"], wait: { owner: "ci", who: null, text: "Checks are running" } }, requestedReview: approved } },
    { repo: "acme/docs-site", n: 88, title: "Fix two broken links in the setup guide", author: "teammate-b", age: 560, extra: { pr: { number: 88, review: "APPROVED", gates: ["ok", "ok", "ok", "na"] }, requestedReview: approved } },
    ...LANE_ROWS.filter(({ n }) => [415, 233, 502].includes(n)).map((row) => ({ ...row, extra: { class: "done", pr: { number: row.n, review: "APPROVED", gates: ["ok", "ok", "ok", "na"] }, requestedReview: approved } })),
    { ...LANE_ROWS[3]!, extra: { pr: { number: 490, review: "APPROVED", gates: ["ok", "run", "ok", "na"], wait: { owner: "ci", who: null, text: "Checks are running" } }, requestedReview: approved } },
    { ...LANE_ROWS[5]!, extra: { pr: { number: 90, review: "APPROVED", gates: ["ok", "ok", "ok", "na"] }, requestedReview: approved } },
    { ...LANE_ROWS[6]!, extra: { pr: { number: 318, review: "APPROVED", gates: ["ok", "ok", "ok", "na"] }, requestedReview: approved } },
  ];
  const deep: DeskFacts = { repo: "acme/api", n: 497, title: "Validate the import header", author: "teammate-a", age: 700, read: readOf("Checks the header."), extra: { requestedReview: { deep: { head: REVIEW_HEAD, state: "running", worktree: "/home/dev/code/api/.claude/worktrees/gh-497-deep" } } } };
  const router: DeskFacts = { repo: "acme/web-app", n: 507, title: "Bump react-router from 7 to 8", author: "dependabot[bot]", age: 470, changes: bumpFacts("manifestAndLock", { major: true }) };
  const rest = Array.from({ length: 15 }, (_, k): DeskFacts => ({ repo: "acme/api", n: 700 + k, title: `Change ${700 + k}`, author: "teammate-a", age: 400 - k }));
  const merges = [88, 90, 318].map((n) => {
    const row = answered.find((each) => each.n === n)!;
    return [`merge-${deskId(row.repo, n)}-${REVIEW_HEAD.slice(0, 12)}`, { ...state.questions["merge-acme-demo-206-a1b2c3d4e5f6"]!, item: deskId(row.repo, n), question: `Merge #${n}?` }];
  });
  return {
    patch: {
      workspace: { batches: { b7: REVIEWS_BATCH } },
      items: deskItems([...answered, deep, router, ...rest]),
      questions: Object.fromEntries([
        deskCard(router, "requestChanges", "A major bump. Two routes are renamed in 8, and the PR does not change their callers."),
        ...rest.map((row) => deskCard(row, "approve", "A small change.")),
        ...merges,
      ]),
    },
    views: <Record<string, Partial<ReviewItemView>>>{
      ...Object.fromEntries([deep, router, ...rest].map(({ repo, n }) => [deskId(repo, n), { lane: { inLane: false, approvesByItself: false, sending: false } }])),
      // The engine's `answered`: the user answered each of these rows' rounds.
      ...Object.fromEntries(answered.map(({ repo, n }) => [deskId(repo, n), { answered: true, lane: { inLane: false, approvesByItself: false, sending: false } }])),
      [deskId("acme/web-app", 507)]: { lane: { inLane: false, hold: "majorBump", approvesByItself: false, sending: false } },
      [deskId("acme/engine-core", 324)]: { answered: true, waitsFor: "teammate-a", lane: { inLane: false, approvesByItself: false, sending: false } },
      ...Object.fromEntries(rest.map(({ repo, n }) => [deskId(repo, n), { lane: { inLane: false, hold: "notABumpOrDocsOrTests", approvesByItself: false, sending: false } }])),
    },
  };
}

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  // The Review desk Task 14: boards R.3 and R.4.
  test.describe(`the desk of boards R.3 and R.4 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("the desk under the Reviews chip: the lane, one at a time, a row's card", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      const board = deskBoardR3();
      await devHook(page, "apply", board.patch);
      await devHook(page, "setReviewViews", board.views);
      await page.locator("[data-part=batch-chips]").getByRole("radio", { name: /^Reviews/ }).click();
      const desk = page.getByRole("region", { name: "Review desk" });
      await expect(desk).toBeVisible();
      await expect(page.getByTestId("hive")).toHaveCount(0);
      await expect(page.getByText("Reading 26 of 27").filter({ visible: true })).toHaveCSS("color", CYAN);
      await expect(desk.locator("[data-part=desk-section]").filter({ visible: true }).first()).toContainText("Fast lane · 7");
      const approve = desk.getByRole("button", { name: "Approve 7" });
      await expect(approve).toBeEnabled();
      const vite = desk.locator("[data-item=acme-web-app-415]");
      if (narrow) {
        await expect(vite.getByText("web-app #415 · dependabot · Bump, lock file only")).toBeVisible();
        await expect(desk.getByRole("button", { name: "+ 4 more in the lane" })).toBeVisible();
      } else {
        await expect(vite.getByText("dependabot · Bump, lock file only · checks green · read by rule")).toBeVisible();
        await expect(desk.locator("[data-item=acme-api-490]").getByText("dependabot · Bump, dev dependencies, lock file only · checks green · read by rule")).toBeVisible();
        await expect(desk.locator("[data-item=acme-docs-site-88]").getByText("teammate-b · Docs only, +2 −2 · checks green · read: fixes two dead links")).toBeVisible();
        await expect(desk.locator("[data-item=acme-engine-core-318]").getByText("teammate-a · Tests only, 3 files, +9 −9 · checks green · read: a rename")).toBeVisible();
        await expect(desk.getByRole("button", { name: "+ 16 more, oldest first" })).toBeVisible();
      }
      await expect(vite.getByRole("button", { name: "Not in the lane" })).toBeVisible();
      await expect(desk.locator("[data-item=acme-web-app-91]").getByText("Major-version bump", { exact: false }).filter({ visible: true })).toHaveCSS("color", GOLD);
      await expect(desk.locator("[data-item=acme-web-app-91] [data-part=desk-word]")).toHaveText("REVIEW?");
      await expect(desk.locator("[data-item=acme-web-app-91] [data-part=desk-word]")).toHaveCSS("border-top-color", GOLD);
      if (!narrow) {
        await expect(desk.locator("[data-item=acme-web-app-507] [data-part=desk-word]")).toHaveText("TODO · READING");
        await expect(page.getByRole("button", { name: /^Open cards on:/ }).first()).toBeVisible();
      }
      // A row's press brings its card up in Needs you, and marks the row.
      await desk.getByRole("button", { name: "Show the card of api #482" }).click();
      const card = page.getByTestId(`question-${reviewCardId("acme/api", 482)}`);
      await expect(card).toBeVisible();
      await expect(desk.locator("[data-item=acme-api-482]")).toHaveCSS("background-color", GOLD_TINT);
      if (!narrow) {
        await expect(page.getByText(/^Needs you \(\d+\)$/).filter({ visible: true })).toHaveCSS("color", GOLD);
      }
      await calm(page);
      await checkAndSave(page, "the desk", `${shots}desk.png`, { part: desk });
      await checkAndSave(page, "the desk over the HUD", `${shots}desk-screen.png`);
    });

    test("the desk after answers: after your answer, folded and open", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      const board = deskBoardR4();
      await devHook(page, "apply", board.patch);
      await devHook(page, "setReviewViews", board.views);
      await page.locator("[data-part=batch-chips]").getByRole("radio", { name: /^Reviews/ }).click();
      const desk = page.getByRole("region", { name: "Review desk" });
      await expect(desk.locator("[data-item=acme-api-497] [data-part=desk-word]")).toHaveText("WORKING · DEEP REVIEW");
      await expect(desk.locator("[data-item=acme-web-app-507] [data-part=desk-word]")).toHaveText("REVIEW?");
      const fold = desk.getByRole("button", { name: /After your answer · 10/ });
      await expect(fold).toHaveAttribute("aria-expanded", "false");
      await calm(page);
      await checkAndSave(page, "the desk after answers, folded", `${shots}desk-after-folded.png`, { part: desk });
      await fold.click();
      await expect(desk.locator("[data-item=acme-api-482] [data-part=desk-word]")).toHaveText("WORKING · FIXING");
      await expect(desk.locator("[data-item=acme-api-482]").getByRole("button", { name: "Skip" })).toHaveCount(0);
      await expect(desk.locator("[data-item=acme-web-app-91] [data-part=desk-word]")).toHaveText("WAITING FOR · CI");
      if (!narrow) {
        await expect(desk.locator("[data-item=acme-engine-core-324] [data-part=desk-word]")).toHaveText("WAITING FOR · @teammate-a");
        await expect(desk.locator("[data-item=acme-docs-site-88] [data-part=desk-word]")).toHaveText("MERGE?");
        await expect(desk.locator("[data-item=acme-docs-site-88] [data-part=desk-word]")).toHaveCSS("color", GREEN);
        // Board R.4: with the answered part open, one at a time shows two rows, so the answered rows and the keys line fit.
        await expect(desk.locator("[data-part=desk-row]")).toHaveCount(2 + 7);
        const more = desk.getByRole("button", { name: "+ 3 more: web-app #415 Merged, engine-core #233 Merged, web-app #502 Merged" });
        await expect(more).toBeVisible();
        // R.4 is drawn at 1440×900; a 1280×800 window scrolls the desk.
        if (viewport.name === "wide") {
          await expect(more).toBeInViewport({ ratio: 1 });
          await expect(desk.getByText(/^Arrows move/)).toBeInViewport({ ratio: 1 });
        }
      }
      await calm(page);
      await checkAndSave(page, "the desk after answers, open", `${shots}desk-after-open.png`, { part: desk });
      await checkAndSave(page, "the desk after answers over the HUD", `${shots}desk-after-screen.png`);
    });

    // The Review desk Task 16: board R.7, APPROVE n's confirm card, and the lane's line after a Confirm.
    test("approve n's confirm card of board R.7", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      const board = deskBoardR3();
      await devHook(page, "apply", board.patch);
      await devHook(page, "setReviewViews", board.views);
      await page.locator("[data-part=batch-chips]").getByRole("radio", { name: /^Reviews/ }).click();
      const desk = page.getByRole("region", { name: "Review desk" });
      const approve = desk.getByRole("button", { name: "Approve 7" });
      await approve.click();
      const card = page.getByTestId("question-b7-approve-1");
      await expect(card).toBeVisible();
      await expect(approve).toHaveAttribute("aria-pressed", "true");
      // The fake engine reads no flow's Merge step: the board's merge sentence is the engine's line (`lane_approval::line`).
      await devHook(page, "apply", {
        questions: {
          "b7-approve-1": {
            lane: {
              line: "7 approvals with no text go to GitHub, in 4 repositories, each for the commit Jarvis read. Then the 3 bot PRs in acme/engine-core and acme/web-app merge by their Merge step.",
            },
          },
        },
      });
      await expect(card.getByText("Then the 3 bot PRs", { exact: false })).toBeVisible();
      for (const { repo, n, title } of LANE_ROWS) {
        await expect(card.getByText(`${repo} #${n} ${title}`, { exact: true })).toBeVisible();
      }
      const back = card.getByRole("button", { name: "Back · Esc" });
      await expect(back).toBeFocused();
      // R.7 draws Back with its focus ring, also after a mouse press of APPROVE n.
      expect(await back.evaluate((element) => element.matches(":focus-visible"))).toBe(true);
      await expect(desk.locator("[data-part=desk-section]").filter({ visible: true }).first()).toContainText(narrow ? "Fast lane · 7" : "The set waits on the confirm card.");
      await expect(card.getByRole("button", { name: narrow ? "Confirm 7" : "Confirm 7 · Enter" })).toBeVisible();
      await expect(card).toHaveCSS("border-top-color", GOLD);
      // The card's shot keeps the focus on Back, so its ring shows as R.7 draws it (`calm` would blur it).
      await page.mouse.move(0, 0);
      await expect(back).toBeFocused();
      await expect(back).not.toHaveCSS("outline-style", "none");
      await checkAndSave(page, "the confirm card", `${shots}lane-confirm.png`, { part: card });
      await calm(page);
      await checkAndSave(page, "the confirm card over the HUD", `${shots}lane-confirm-screen.png`);
      // Escape presses Back: the card is answered and closes, and nothing is approved. The shots moved the focus.
      await back.press("Escape");
      await expect(card).toHaveCount(0);
      await expect(approve).toHaveAttribute("aria-pressed", "false");
      // After a Confirm: five approved rows leave the lane, two failed ones stay with their reason (`LaneView.failed`),
      // and the lane's line says the card's result in gold (desktop only). R.7 draws red checks and a moved head, which
      // the engine moves out of the lane; these two are failures the engine keeps there: a refusal and a lost answer.
      const failed = new Map([
        [490, "could not send the review: Something went wrong while executing your query. Please try again later."],
        [90, "GitHub holds no review of the lost send: it was not sent"],
      ]);
      const approved = { verdict: { event: "approve", commit: REVIEW_HEAD }, approvedHead: REVIEW_HEAD };
      await devHook(page, "apply", {
        questions: { "b7-approve-1": { lane: { result: "5 approved, 2 failed" } } },
        items: Object.fromEntries(LANE_ROWS.filter(({ n }) => !failed.has(n)).map(({ repo, n }) => [deskId(repo, n), { requestedReview: approved }])),
      });
      await devHook(page, "setReviewViews", {
        ...board.views,
        ...Object.fromEntries(
          LANE_ROWS.map(({ repo, n }) => [deskId(repo, n), { lane: { inLane: failed.has(n), approvesByItself: false, sending: false, ...(failed.has(n) ? { failed: failed.get(n) } : {}) } }]),
        ),
      });
      await expect(desk.locator("[data-part=desk-section]").filter({ visible: true }).first()).toContainText("Fast lane · 2");
      const refused = desk.locator("[data-item=acme-api-490]").getByText("Could not send the review:", { exact: false }).filter({ visible: true });
      await expect(refused).toHaveCSS("color", GOLD);
      if (!narrow) {
        await expect(desk.getByText("5 approved, 2 failed.")).toHaveCSS("color", GOLD);
      }
      await calm(page);
      await checkAndSave(page, "the lane after a confirm", `${shots}lane-after-confirm.png`, { part: desk });
    });
  });
}

/** Board R.6's draft of engine-core #324 at `REVIEW_HEAD`: three threads, the first one blocking. */
const DEEP_DRAFT = {
  summary: "The timeout works, but the runner does not stop its child process, and the new option has no test.",
  threads: [
    { path: "runner/exec.rs", line: 88, side: "right", body: "On timeout the child keeps running. Stop it before you return.", blocks: true },
    { path: "runner/config.rs", line: 21, side: "right", body: "Name the unit in the option: timeout_secs." },
    { path: "tests/runner.rs", line: 1, side: "right", body: "No test covers the timeout path." },
  ],
  proposed: "requestChanges",
  findings: 3,
  reviewers: 2,
  checks: "passed",
};

/** A commit a push moved #324's PR to, past the draft's. */
const MOVED_HEAD = "e4f5a6b7c8d9e4f5a6b7c8d9e4f5a6b7c8d9e4f5";

/** The Reviews batch with #324 alone and its open Review card, its deep review `deep` at `REVIEW_HEAD` and its PR at `head`. */
function deepPatch(deep: Record<string, unknown>, head = REVIEW_HEAD) {
  const row = REVIEW_CARDS[1];
  const id = deskId(row.repo, row.n);
  const base = reviewItem(row.repo, row.n, row.title, row.author);
  return {
    workspace: { batches: { b7: REVIEWS_BATCH } },
    items: { [id]: { ...base, requestedReview: { ...base.requestedReview, head, headInFork: false, deep: { head: REVIEW_HEAD, worktree: "gh-324-deep", ...deep } } } },
    questions: {
      [reviewCardId(row.repo, row.n)]: { kind: "review", item: id, repo: row.repo, head: REVIEW_HEAD, author: row.author, size: row.size, checks: row.checks, read: { head: REVIEW_HEAD, at: START_ASKED, ...row.read }, answers: row.answers, proposed: row.proposed, askedAt: START_ASKED },
    },
  };
}

/** Board R.8's taken-over api #482: its Worker fixes the checks on the bot's branch. */
function takenOverPatch() {
  const row = REVIEW_CARDS[0];
  const base = reviewItem(row.repo, row.n, row.title, row.author);
  return {
    workspace: { batches: { b7: REVIEWS_BATCH } },
    items: {
      [deskId(row.repo, row.n)]: {
        ...base,
        flow: "review-request",
        type: "Review request",
        worker: { state: "working", port: 3482, host: LOCAL_HOST.name },
        pr: { number: 482, review: null, gates: ["ok", "red", "wait", "na"] },
        history: { "1793349600000": "Took over PR #482, Bump spring-boot from 3.4 to 3.5: it now runs Workspace on the bot's branch." },
        requestedReview: { ...base.requestedReview, head: REVIEW_HEAD, takenOver: { at: START_ASKED, head: REVIEW_HEAD } },
      },
    },
  };
}

for (const viewport of PARITY_VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  // The Review desk Task 19b: boards R.6 (the deep review's draft) and R.8 (the take-over), and the round's chip.
  test.describe(`the deep review and the take-over of boards R.6 and R.8 at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("the deep review's draft on the Review card: ready, stale, and a head in a fork", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      const id = deskId("acme/engine-core", 324);
      const cardId = reviewCardId("acme/engine-core", 324);
      await devHook(page, "apply", deepPatch({ state: "ready", draft: DEEP_DRAFT }));
      await devHook(page, "setReviewViews", { [id]: { opened: true, draftStale: false, headInFork: false } });
      await devHook(page, "setRounds", { b7: { startedAt: START_ASKED, ended: false, count: 27, endedCount: 0 } });
      const chip = page.locator("[data-part=batch-chips]").getByRole("radio", { name: /^Reviews/ });
      if (!narrow) {
        // Boards R.3 and R.6: the chip counts the round, not the batch's life.
        await expect(chip).toHaveAttribute("aria-label", "Reviews · 0/27");
      }
      await chip.click();
      await showCard(page, cardId);
      const card = page.getByTestId(`question-${cardId}`);
      await expect(card.getByText("Deep review of 4f1c2a9: 2 reviewers and the checks ran. 3 findings. The draft waits here.")).toBeVisible();
      await expect(card.getByRole("textbox", { name: "Summary" })).toHaveValue(DEEP_DRAFT.summary);
      await expect(card.getByText("Inline comments · 3")).toBeVisible();
      await expect(card.getByText("Blocks", { exact: true })).toHaveCSS("color", ORANGE);
      await expect(card.getByText("runner/exec.rs:88")).toHaveCSS("color", CYAN);
      await expect(card.getByText("Proposed: request changes (a finding blocks)")).toHaveCSS("color", GOLD);
      await expect(card.getByRole("button", { name: "Request changes" })).toHaveCSS("background-color", GOLD);
      await expect(card.getByRole("button", { name: "Run QA" })).toHaveCSS("border-top-color", ORANGE);
      if (narrow) {
        // Board R.6's phone: two threads, then the rest folded.
        await expect(card.getByRole("button", { name: "+ 1 more comment" })).toBeVisible();
        await expect(card.locator("[data-action=answer]")).toHaveText(["Request changes"]);
      } else {
        await expect(card.locator("[data-action=answer]")).toHaveText(["Request changes", "Comment", "Approve"]);
        // Board R.6: the three answers in one row, each label on one line.
        const boxes = await card.locator("[data-action=answer]").evaluateAll((buttons) => buttons.map((button) => button.getBoundingClientRect()).map(({ top, height }) => ({ top, height })));
        expect(new Set(boxes.map(({ top }) => top)).size).toBe(1);
        expect(boxes.every(({ height }) => height === 44)).toBe(true);
      }
      await calm(page);
      await checkAndSave(page, "the deep review's draft", `${shots}deep-review-draft.png`, { part: card });
      await checkAndSave(page, "the deep review's draft over the HUD", `${shots}deep-review-draft-screen.png`);

      // The draft goes stale: a push moved the head past the commit it reviewed.
      await devHook(page, "apply", deepPatch({ state: "ready", draft: DEEP_DRAFT }, MOVED_HEAD));
      await devHook(page, "setReviewViews", { [id]: { opened: true, draftStale: true, headInFork: false } });
      await expect(card.getByText("Stale: this draft is for 4f1c2a9, an older commit. The head is now e4f5a6b.")).toHaveCSS("color", GOLD);
      await expect(card.getByRole("status").locator("svg")).toHaveCSS("color", GOLD);
      await expect(card.getByRole("button", { name: "Deep review again" })).toHaveCSS("background-color", GOLD);
      await expect(card.getByText("Proposed: deep review again")).toBeVisible();
      await expect(card.getByRole("button", { name: "Run QA" })).toHaveCount(0);
      if (!narrow) {
        await expect(card.getByRole("button", { name: "Approve" })).toBeDisabled();
      }
      await calm(page);
      await checkAndSave(page, "the stale draft", `${shots}deep-review-stale.png`, { part: card });

      // A head in a fork: only the reviewers read the code, so no Run QA.
      // The engine's summary of a head that ran no code carries no fork note: the card draws it from `notRun` and the fork state.
      await devHook(page, "apply", deepPatch({ state: "ready", draft: { ...DEEP_DRAFT, summary: "1 finding.", threads: [DEEP_DRAFT.threads[1]], proposed: "comment", findings: 1, reviewers: 1, checks: "notRun" } }));
      await devHook(page, "apply", { items: { [id]: { requestedReview: { headInFork: true } } } });
      await devHook(page, "setReviewViews", { [id]: { opened: true, draftStale: false, headInFork: true } });
      await expect(card.getByText("Head in a fork: only the reviewers read the code. No install, no checks, no QA.")).toHaveCSS("color", GOLD);
      // Board R.6's fork card in its short form: no checks part, no run line; the summary, editable, under the fork line.
      await expect(card.getByText("teammate-a · head in a fork · +64 −8 · 4 files", { exact: true })).toBeVisible();
      await expect(card.getByText(/^Deep review of/)).toHaveCount(0);
      await expect(card.getByRole("textbox", { name: "Summary" })).toHaveValue("1 finding.");
      await expect(card.getByRole("button", { name: "Run QA" })).toHaveCount(0);
      await expect(card.getByRole("button", { name: "Comment" })).toHaveCSS("background-color", GOLD);
      await calm(page);
      await checkAndSave(page, "the draft of a head in a fork", `${shots}deep-review-fork.png`, { part: card });
    });

    test("a taken-over PR: its cell under All, its panel, and its desk row", async ({ page, hud }) => {
      await openParity(page, hud, narrow);
      await devHook(page, "apply", takenOverPatch());
      await devHook(page, "setRounds", { b7: { startedAt: START_ASKED, ended: false, count: 27, endedCount: 3 } });
      // Board R.8's strip: the Review request flow's steps in board R.9's names, at Implement.
      const steps = ["quickRead", "sendReview", "issue", "workspace", "implement", "checks", "publish", "follow", "merge", "cleanUp"] as const;
      const numbers = ["V1", "V2", "1", "6", "7", "8", "11", "12", "13", "14"];
      const marks = ["done", "done", "skipped", "done", "current", "next", "next", "next", "next", "next"] as const;
      await devHook(page, "setStrips", {
        "acme-api-482": {
          marks: steps.map((key, at) => ({ key, number: numbers[at]!, mark: marks[at]! })),
          current: { step: "implement", agent: "gh-482", model: "sonnet", machine: "This machine", since: START_ASKED },
        },
      });
      const cell = page.getByTestId("hex-acme-api-482");
      await expect(cell).toBeVisible();
      await cell.click();
      const panel = page.locator("[data-part=tldr]");
      const warning = panel.locator("[data-part=recreate-warning]");
      await expect(warning).toHaveText("@dependabot recreate would overwrite the fix. Jarvis never sends it on a taken-over PR.");
      await expect(warning).toHaveCSS("border-top-color", GOLD);
      await expect(warning.locator("svg")).toBeVisible();
      await expect(panel.getByRole("link", { name: /^Issue/ })).toHaveCount(0);
      await expect(panel.getByText("Step 7 · Implement", { exact: true })).toBeVisible();
      await expect(panel.getByLabel("step 12 Follow CI next")).toBeVisible();
      await expect(panel.getByText("The item stays in the Reviews batch. It ends with a MERGE? card, never by the bot merge rule.")).toBeVisible();
      await expect(panel.getByRole("button", { name: /^Skip/ })).toHaveCount(0);
      await calm(page);
      await checkAndSave(page, "the taken-over PR's panel", `${shots}take-over-panel.png`, { part: panel });
      await checkAndSave(page, "the taken-over PR under All", `${shots}take-over-screen.png`);

      const chip = page.locator("[data-part=batch-chips]").getByRole("radio", { name: /^Reviews/ });
      if (!narrow) {
        await expect(chip).toHaveAttribute("aria-label", "Reviews · 3/27");
      }
      await chip.click();
      const desk = page.getByRole("region", { name: "Review desk" });
      await desk.getByRole("button", { name: /After your answer · 1/ }).click();
      const row = desk.locator("[data-item=acme-api-482]");
      await expect(row.locator("[data-part=desk-word]")).toHaveText("WORKING · FIXING");
      await expect(row.getByRole("button", { name: "Skip" })).toHaveCount(0);
      await calm(page);
      await checkAndSave(page, "the taken-over PR's desk row", `${shots}take-over-desk-row.png`, { part: desk });
    });
  });
}
