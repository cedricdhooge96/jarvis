import { mkdirSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import type { Batch } from "../src/protocol/generated/Batch";
import type { Item } from "../src/protocol/generated/Item";
import { devHook, expect, readFixture, test, VIEWPORTS } from "./support";
import { checkAndSave } from "./sweep";

/*
 * Issue #45, design U1 "Territory" (the canvas "Umbrella rendering", artboard Main): an umbrella's children share one
 * ground with one edge under a tab that names the epic, and on a phone the territory is a fold, `E40 ×6`. The state is
 * the artboard's, put on the empty fixture through `dev.apply`: the epic batch E40 (its epic #40 and six sub-issues:
 * an ask, two at work, one blocked, two merged), iteration 12's three Items and a loose one. Each viewport saves its
 * pictures under `test-results/parity/<viewport>/territory-*.png`.
 */

const SAMPLE = readFixture("working").hud.items["acme-demo-101"] as Item;
const QUESTION = readFixture("parity").hud.questions;

/** A batch of the state, as the parity fixture's epic batch is written. */
function batchOf(id: string, name: string, mark: string, source: Batch["source"], iteration: number | null): Batch {
  return { id, name, mark, source, iteration, state: "open", agentsAtOnce: 2, newItems: "ask", repos: ["acme/demo"], beganAt: Date.parse("2026-10-30T09:40:00.000Z") } as Batch;
}

/** Item `n` of `repo` worded by its fields; E40's sub-issues name the epic as their parent. */
function itemOf(n: number, title: string, fields: Partial<Item>, repo = "acme/demo"): [string, Record<string, unknown>] {
  // The sample's own history and batch left out: each Item here says its batch, and a loose one has none.
  const sample = Object.fromEntries(Object.entries(SAMPLE).filter(([key]) => key !== "history" && key !== "batch"));
  return [`${repo.replace("/", "-")}-${n}`, { ...sample, n, repo, title, tldr: `${title}.`, worker: null, pr: null, next: "", history: {}, ...fields }];
}

const E40 = { batch: "b2", parent: "acme-demo-40" } as const;
/** A PR of the state with its four gate words. */
const pr = (number: number, gates: [string, string, string, string]) => ({ number, review: "REVIEW_REQUIRED", gates }) as unknown as Item["pr"];

/** The artboard's state (Main, desktop 1440 × 860 and phone 390 × 844). */
const ARTBOARD = {
  workspace: {
    batches: {
      run: batchOf("run", "iteration 12", "I12", { type: "iteration", project: "acme/6" }, 12),
      b2: batchOf("b2", "epic #40", "E40", { type: "epic", ref: "acme/demo#40" }, null),
    },
  },
  items: Object.fromEntries([
    itemOf(40, "Checkout redesign", { class: "umbrella", batch: "b2", next: "2/6 children closed" }),
    itemOf(41, "Card form layout", { ...E40, class: "done", pr: pr(215, ["ok", "ok", "ok", "ok"]) }),
    itemOf(42, "Address autocomplete", { ...E40, class: "done", pr: pr(212, ["ok", "ok", "ok", "ok"]) }),
    itemOf(43, "Order summary sidebar", { ...E40, class: "todo", worker: { state: "working", port: 5173, host: "This machine" } }),
    itemOf(44, "Saved cards", { ...E40, class: "todo" }),
    itemOf(45, "Tax service hook", { ...E40, class: "blocked", next: "blocked by acme/api#88 (reviewer-a)" }),
    itemOf(46, "Payment retry", { ...E40, class: "in-review", pr: pr(219, ["ok", "run", "wait", "na"]) }),
    itemOf(12, "Settings translations", { batch: "run", class: "todo", worker: { state: "working", port: 5180, host: "This machine" } }),
    itemOf(18, "Retry failed uploads", { batch: "run", class: "todo" }),
    itemOf(205, "Export the run list", { batch: "run", class: "done", pr: pr(205, ["ok", "ok", "ok", "ok"]) }),
    itemOf(7, "Rate-limit the public endpoint", { class: "todo" }, "acme/api"),
  ]),
  questions: {
    "acme-demo-44-1": {
      ...Object.values(QUESTION).find((question) => question.kind === "choice"),
      item: "acme-demo-44",
      question: "Saved cards: may checkout keep a card without a consent box?",
      options: ["Add a consent box, unticked", "Keep it by default, with a link to settings"],
      recommended: "Add a consent box, unticked",
    },
  },
};

/** The territory's words, as its tab is named. */
const LABEL = "E40 · Checkout redesign · 2 of 6 merged · 1 asks you · 1 blocked";

/** Opens the empty fixture and puts the artboard's state on it. */
async function openArtboard(page: Page, hud: { open(name: "empty"): Promise<unknown> }): Promise<void> {
  await hud.open("empty");
  await devHook(page, "apply", ARTBOARD);
  await expect(page.getByTestId("hex-acme-demo-44")).toBeAttached();
}

async function calm(page: Page): Promise<void> {
  await page.mouse.move(0, 0);
  await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
}

for (const viewport of VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  test.describe(`an umbrella's territory, design U1, at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("the epic's children share one ground, the umbrella's cell goes, and its counts are words", async ({ page, hud }) => {
      await openArtboard(page, hud);
      await expect(page.getByTestId("hex-acme-demo-40")).toHaveCount(0);
      // The asking child ranks first: the territory takes its place, its children in their own order.
      const order = await page.locator(".hive-field [data-action=select][data-item]").evaluateAll((all) => all.filter((each) => (each as HTMLElement).offsetParent !== null).map((each) => each.getAttribute("data-item")));
      const children = ["acme-demo-44", "acme-demo-43", "acme-demo-46", "acme-demo-45", "acme-demo-41", "acme-demo-42"];
      expect(order.filter((id) => children.includes(id ?? ""))).toEqual(narrow ? children : children);
      for (const id of children) {
        await expect(page.locator(".cell", { has: page.getByTestId(`hex-${id}`) }), id).toHaveClass(/on-ground/);
      }
      await expect(page.locator("[data-part=hive-label] p")).toContainText("Hive · 10 items · 1 epic");
      const counts = page.getByTestId("territory-counts-E40");
      await expect(counts).toHaveText("E40 · 2 of 6 merged · 1 asks you · 1 blocked");
      // Board 0.1: colour says who acts, and the word says what; a coloured count has its dot.
      await expect(counts.locator("[data-part=dot]")).toHaveCount(3);
      // The ground and the tab never move (reduced motion or not, the epic acts on nothing); the asking child breathes.
      for (const still of [page.locator("svg[data-part^=ground]").first(), page.getByTestId("tab-acme-demo-40")]) {
        expect(await still.evaluate((element) => [element, ...element.querySelectorAll("*")].some((each) => getComputedStyle(each).animationName !== "none"))).toBe(false);
      }
      await calm(page);
      if (narrow) {
        // Open by default while a child needs the user: the epic cell, then its children on the same ground.
        const epic = page.getByRole("button", { name: `${LABEL}, 6 items` });
        await expect(epic).toHaveAttribute("aria-expanded", "true");
        await expect(epic).toContainText("EPIC");
        await expect(epic).toContainText("E40 ×6");
        await expect(epic).toContainText("hide");
        await checkAndSave(page, "the territory, open", `${shots}territory-open.png`, { part: page.getByTestId("hive") });
        await checkAndSave(page, "the territory, open, the page", `${shots}territory-page.png`);
        await epic.click();
        await expect(epic).toHaveAttribute("aria-expanded", "false");
        await expect(page.getByTestId("hex-acme-demo-44")).toBeHidden();
        await calm(page);
        await checkAndSave(page, "the territory, shut", `${shots}territory-shut.png`, { part: page.getByTestId("hive") });
      } else {
        const tab = page.getByRole("button", { name: LABEL, exact: true });
        await expect(tab).toHaveText("E40·Checkout redesign·2/6");
        await checkAndSave(page, "the territory", `${shots}territory.png`, { part: page.getByTestId("hive") });
        await checkAndSave(page, "the territory, the page", `${shots}territory-page.png`, { view: true });
      }
    });

    test("a press on the tab, or on a phone the counts line, opens the epic's panel; the batch filter keeps the territory", async ({ page, hud }) => {
      await openArtboard(page, hud);
      const opener = page.getByRole("button", { name: narrow ? `Open ${LABEL}` : LABEL, exact: true });
      await opener.click();
      await expect(page.locator("[data-part=tldr]")).toContainText("Checkout redesign");
      if (!narrow) {
        await expect(opener).toHaveAttribute("aria-pressed", "true");
        await calm(page);
        await checkAndSave(page, "the tab selected", `${shots}territory-selected.png`, { part: page.getByTestId("hive") });
        await checkAndSave(page, "the tab selected, the page", `${shots}territory-selected-page.png`, { view: true });
      }
      // The E40 chip shows the epic's Items alone: the territory stays whole; the I12 chip shows none of it.
      const chips = page.getByRole("radiogroup", { name: "Show" });
      await chips.getByRole("radio", { name: "epic #40 · 2/6" }).click();
      await expect(page.getByTestId("territory-counts-E40")).toBeVisible();
      await chips.getByRole("radio", { name: "iteration 12 · 1/3" }).click();
      await expect(page.getByTestId("territory-counts-E40")).toHaveCount(0);
    });
  });
}
