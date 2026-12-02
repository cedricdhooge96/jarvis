import { mkdirSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import type { Batch } from "../src/protocol/generated/Batch";
import type { Item } from "../src/protocol/generated/Item";
import { devHook, expect, readFixture, test, VIEWPORTS } from "./support";
import { checkAndSave } from "./sweep";

/*
 * Issue #45's territory, since issue #63 the "Flower" (the canvas "Umbrella rendering", board P5-Flower): an umbrella's
 * epic is a cell at the heart of its children, all on one ground, on a desktop and a phone alike; no tab, no extra row.
 * The state is issue #45's artboard, put on the empty fixture through `dev.apply`: the epic batch E40 (its epic #40 and
 * six sub-issues: an ask, two at work, one blocked, two merged), iteration 12's three Items and a loose one; a seventh
 * child takes the next ring out. Each viewport saves its pictures under `test-results/parity/<viewport>/territory-*.png`.
 */

const SAMPLE = readFixture("working").hud.items["acme-demo-101"] as Item;
const QUESTION = readFixture("parity").hud.questions;

/** A batch of the state, as the parity fixture's epic batch is written. */
function batchOf(id: string, name: string, mark: string, source: Batch["source"], iteration: number | null): Batch {
  return { id, name, mark, source, iteration, state: "open", newItems: "ask", repos: ["acme/demo"], beganAt: Date.parse("2026-10-30T09:40:00.000Z") } as Batch;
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

/** The epic cell's accessible name. */
const NAME = "Epic #40, 2 of 6 closed, acme-demo-40, Checkout redesign";

/** Opens the empty fixture and puts the artboard's state on it, with `more` on top. */
async function openArtboard(page: Page, hud: { open(name: "empty"): Promise<unknown> }, more: Record<string, unknown> = {}): Promise<void> {
  await hud.open("empty");
  await devHook(page, "apply", { ...ARTBOARD, items: { ...ARTBOARD.items, ...more } });
  await expect(page.getByTestId("hex-acme-demo-44")).toBeAttached();
}

async function calm(page: Page): Promise<void> {
  await page.mouse.move(0, 0);
  await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
}

/** Each shown cell's lattice place by its Item, read from its placement: a desktop's `--x`, `--y`, a phone's `--px`, `--py`. */
function placesOf(page: Page, narrow: boolean): Promise<Record<string, { x: number; y: number }>> {
  return page.locator(".hive-field [data-action=select][data-item]").evaluateAll(
    (all, phone) =>
      Object.fromEntries(
        all
          .filter((each) => (each as HTMLElement).offsetParent !== null)
          .map((each) => {
            const style = (each.parentElement as HTMLElement).style;
            return [each.getAttribute("data-item"), { x: parseFloat(style.getPropertyValue(phone ? "--px" : "--x")), y: parseFloat(style.getPropertyValue(phone ? "--py" : "--y")) }];
          }),
      ),
    narrow,
  );
}

/** Whether two cells touch on the lattice: one row apart in a column, or one column apart and half a row up or down. */
function touch(a: { x: number; y: number }, b: { x: number; y: number }, narrow: boolean): boolean {
  const [step, row] = narrow ? [84, 97] : [113, 130];
  const [dx, dy] = [Math.abs(a.x - b.x), Math.abs(a.y - b.y)];
  return (dx === 0 && dy === row) || (dx === step && Math.abs(dy - row / 2) <= 1);
}

const CHILDREN = ["acme-demo-44", "acme-demo-43", "acme-demo-46", "acme-demo-45", "acme-demo-41", "acme-demo-42"];

for (const viewport of VIEWPORTS) {
  const narrow = viewport.name === "narrow";
  const shots = fileURLToPath(new URL(`../test-results/parity/${viewport.name}/`, import.meta.url));

  test.describe(`an epic in the hive is a flower, board P5-Flower, at ${viewport.name} (${viewport.width}x${viewport.height})`, () => {
    test.use({ viewport: { width: viewport.width, height: viewport.height }, reducedMotion: "reduce", ...(narrow && { hasTouch: true, isMobile: true }) });

    test.beforeAll(() => {
      mkdirSync(shots, { recursive: true });
    });

    test("the epic is a cell at the heart of its six children, all on one ground; no tab; its counts are words", async ({ page, hud }) => {
      await openArtboard(page, hud);
      const epic = page.getByRole("button", { name: NAME, exact: true });
      await expect(epic).toHaveAttribute("data-testid", "hex-acme-demo-40");
      await expect(page.locator("[data-testid^=tab-]")).toHaveCount(0);
      // The asking child ranks first: the cluster takes its place, the epic first, its children in their own order.
      const order = await page.locator(".hive-field [data-action=select][data-item]").evaluateAll((all) => all.filter((each) => (each as HTMLElement).offsetParent !== null).map((each) => each.getAttribute("data-item")));
      expect(order.slice(0, 7)).toEqual(["acme-demo-40", ...CHILDREN]);
      for (const id of ["acme-demo-40", ...CHILDREN]) {
        await expect(page.locator(".cell", { has: page.getByTestId(`hex-${id}`) }), id).toHaveClass(/on-ground/);
      }
      // All six of its neighbours are its children.
      const places = await placesOf(page, narrow);
      for (const id of CHILDREN) {
        expect(touch(places[id]!, places["acme-demo-40"]!, narrow), `${id} round the epic`).toBe(true);
      }
      await expect(page.locator("[data-part=hive-label] p")).toContainText("Hive · 10 items · 1 epic");
      const counts = page.getByTestId("territory-counts-E40");
      await expect(counts).toHaveText("E40 · 2 of 6 merged · 1 asks you · 1 blocked");
      // Board 0.1: colour says who acts, and the word says what; a coloured count has its dot.
      await expect(counts.locator("[data-part=dot]")).toHaveCount(3);
      // The ground and the epic never move (reduced motion or not, the epic acts on nothing); the asking child breathes.
      for (const still of [page.locator("svg[data-part^=ground]").first(), page.locator(".cell-epic")]) {
        expect(await still.evaluate((element) => [element, ...element.querySelectorAll("*")].some((each) => getComputedStyle(each).animationName !== "none"))).toBe(false);
      }
      await calm(page);
      await checkAndSave(page, "the flower", `${shots}territory.png`, { part: page.getByTestId("hive") });
      await checkAndSave(page, "the flower, the page", `${shots}territory-page.png`, narrow ? {} : { view: true });
    });

    test("a seventh child takes the next ring out: six round the epic, the cluster one piece, no row added", async ({ page, hud }) => {
      await openArtboard(page, hud, Object.fromEntries([itemOf(47, "Gift cards", { ...E40, class: "todo" })]));
      await expect(page.getByRole("button", { name: "Epic #40, 2 of 7 closed, acme-demo-40, Checkout redesign", exact: true })).toBeVisible();
      const places = await placesOf(page, narrow);
      // The todo #47 ranks before the blocked and the merged ones: the children in their order, the seventh the last merged one.
      const children = ["acme-demo-44", "acme-demo-43", "acme-demo-46", "acme-demo-47", "acme-demo-45", "acme-demo-41", "acme-demo-42"];
      const order = await page.locator(".hive-field [data-action=select][data-item]").evaluateAll((all) => all.filter((each) => (each as HTMLElement).offsetParent !== null).map((each) => each.getAttribute("data-item")));
      expect(order.slice(0, 8)).toEqual(["acme-demo-40", ...children]);
      const round = children.filter((id) => touch(places[id]!, places["acme-demo-40"]!, narrow));
      expect(round).toEqual(children.slice(0, 6));
      const seventh = places["acme-demo-42"]!;
      expect(children.slice(0, 6).some((id) => touch(places[id]!, seventh, narrow)), "the seventh next to a child").toBe(true);
      // No row added: the add tile, the epic, its seven children and four others in the fewest rows of three.
      const cells = Object.keys(places).length + 1;
      const rows = new Set(Object.values(places).map(({ x, y }) => Math.round((y - (Math.round(x / (narrow ? 84 : 113)) % 2) * (narrow ? 48 : 65)) / (narrow ? 97 : 130))));
      expect(rows.size).toBeLessThanOrEqual(Math.ceil(cells / 3));
      await calm(page);
      await checkAndSave(page, "the flower of seven", `${shots}territory-seven.png`, { part: page.getByTestId("hive") });
    });

    test("a press on the epic cell opens the epic's panel; the batch filter keeps the flower", async ({ page, hud }) => {
      await openArtboard(page, hud);
      const epic = page.getByRole("button", { name: NAME, exact: true });
      await epic.click();
      await expect(page.locator("[data-part=tldr]")).toContainText("Checkout redesign");
      await expect(epic).toHaveAttribute("aria-pressed", "true");
      await calm(page);
      await checkAndSave(page, "the epic selected", `${shots}territory-selected.png`, { part: page.getByTestId("hive") });
      // The E40 chip shows the epic's Items alone: the flower stays whole; the I12 chip shows none of it.
      const chips = page.getByRole("radiogroup", { name: "Show" });
      await chips.getByRole("radio", { name: "epic #40 · 2/6" }).click();
      await expect(page.getByTestId("territory-counts-E40")).toBeVisible();
      await expect(epic).toBeVisible();
      await chips.getByRole("radio", { name: "iteration 12 · 1/3" }).click();
      await expect(page.getByTestId("territory-counts-E40")).toHaveCount(0);
    });
  });
}
