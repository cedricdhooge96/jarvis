import type { Locator, Page } from "@playwright/test";
import { hiveColumnsWithin, hiveWidth } from "../src/model/geometry";
import type { Fixture } from "../src/protocol/generated/Fixture";
import { devHook, expect, openSettings, test } from "./support";

/** A repository name as long as GitHub lets one be: nothing in it wraps at a space. */
const LONG_REPO = `acme/${"a-very-long-repository-name-".repeat(3)}x`;

/** Whatever under `selector` passes the right edge of its row, or of the window: none fits a phone. */
async function pastTheEdge(page: Page, selector: string): Promise<string[]> {
  return page.locator(selector).evaluateAll((rows) =>
    rows.flatMap((row) => {
      const right = Math.min(row.getBoundingClientRect().right, document.documentElement.clientWidth);
      return [row, ...row.querySelectorAll("*")].filter((each) => each.getBoundingClientRect().right > right + 0.5).map((each) => each.tagName + ":" + (each.textContent ?? "").slice(0, 40));
    }),
  );
}

/** The page's layout once the hive has re-fitted to the current window. */
async function layout(page: Page) {
  return page.evaluate(() => {
    const hive = document.querySelector<HTMLElement>("[data-testid=hive]");
    const column = document.querySelector<HTMLElement>("[data-part=hive-col]");
    const cells = [...document.querySelectorAll<HTMLElement>("[data-testid=hive] .cell")].filter((cell) => cell.checkVisibility());
    const root = document.documentElement;
    return {
      columnWidth: column?.clientWidth ?? 0,
      hiveWidth: hive?.style.getPropertyValue("--hive-width") ?? "",
      // The desktop columns: one `--x` per column the cells fill.
      desktopColumns: new Set(cells.map((cell) => cell.style.getPropertyValue("--x")).filter((x) => x !== "")).size,
      // The columns the cells are drawn in: one left edge per column.
      drawnColumns: new Set(cells.map((cell) => Math.round(cell.getBoundingClientRect().left))).size,
      scrollWidth: root.scrollWidth,
      clientWidth: root.clientWidth,
    };
  });
}

test("resizing across 1200 px re-lays the hive, keeps the selection, and leaves no horizontal scroll at 390", async ({ page, hud }) => {
  await hud.open("working");
  const selected = page.getByTestId("hex-acme-demo-104");
  await selected.click();
  await expect(selected).toHaveAttribute("aria-pressed", "true");

  for (const size of [
    { width: 1440, height: 900 },
    // The tightest wide width, and the last narrow one.
    { width: 1200, height: 900 },
    { width: 1199, height: 900 },
    // The desktop window's minimum.
    { width: 800, height: 600 },
    { width: 390, height: 844 },
    // A big screen, where the field zooms (Hive's BIG_QUERY, 2200 px).
    { width: 2560, height: 1440 },
    { width: 1440, height: 900 },
  ]) {
    await test.step(`${size.width} px`, async () => {
      await page.setViewportSize(size);
      await expect(selected, "the selection survives the resize").toHaveAttribute("aria-pressed", "true");
      if (size.width >= 1200) {
        // A big screen zooms the field by 1.2 (Hive's BIG_SCALE): the fit counts in field pixels.
        const scale = size.width >= 2200 ? 1.2 : 1;
        // The hive re-fits on its ResizeObserver: poll until it has.
        await expect
          .poll(async () => {
            const { columnWidth, hiveWidth: width } = await layout(page);
            return width === `${hiveWidth(hiveColumnsWithin(columnWidth / scale))}px`;
          })
          .toBe(true);
        const { columnWidth, desktopColumns, drawnColumns } = await layout(page);
        expect(desktopColumns).toBe(hiveColumnsWithin(columnWidth / scale));
        expect(drawnColumns).toBe(hiveColumnsWithin(columnWidth / scale));
      } else {
        // Below 1200 px the hive takes the phone layout: no measured width, three phone columns.
        await expect.poll(async () => (await layout(page)).hiveWidth).toBe("");
        expect((await layout(page)).drawnColumns).toBe(3);
      }
      const { scrollWidth, clientWidth } = await layout(page);
      expect(scrollWidth, "no horizontal scroll").toBe(clientWidth);
    });
  }
});

/** Forty more working Items, so the hive scrolls at 1440 × 900 as the Questions already do. */
function manyItems(fixture: Fixture) {
  const [first] = Object.values(fixture.hud.items);
  return Object.fromEntries(
    Array.from({ length: 40 }, (_, k) => {
      const n = 300 + k;
      return [`acme-demo-${n}`, { ...first, id: `acme-demo-${n}`, n, title: `Item ${n}` }];
    }),
  );
}

/**
 * Where a hovered cell's glow would be cut: its box (the cell, its ring scaled up on hover)
 * grown by the blur of its `drop-shadow`, against the padding box of each ancestor that clips
 * (`overflow` not `visible`, the page's root too). A filter's ink is not in any rect, so the blur
 * is read from the computed `filter` once its transition ended.
 */
async function glowCut(page: Page, testId: string): Promise<string[]> {
  const hex = page.getByTestId(testId);
  await hex.hover();
  const cell = hex.locator("xpath=ancestor::*[contains(concat(' ', @class, ' '), ' cell ')][1]");
  await expect.poll(() => cell.evaluate((element) => getComputedStyle(element).filter)).toMatch(/drop-shadow/);
  await page.waitForTimeout(250);
  return cell.evaluate((element) => {
    const rects = [element, ...element.querySelectorAll("*")].map((each) => each.getBoundingClientRect()).filter(({ width }) => width > 0);
    const blur = Number(/(\d+(?:\.\d+)?)px\)?$/.exec(getComputedStyle(element).filter)?.[1] ?? 0);
    const glow = {
      left: Math.min(...rects.map(({ left }) => left)) - blur,
      top: Math.min(...rects.map(({ top }) => top)) - blur,
      right: Math.max(...rects.map(({ right }) => right)) + blur,
      bottom: Math.max(...rects.map(({ bottom }) => bottom)) + blur,
    };
    const cuts: string[] = [];
    for (let box = element.parentElement; box; box = box.parentElement) {
      const style = getComputedStyle(box);
      const isRoot = box === document.documentElement;
      // The window always clips sideways (the page never scrolls sideways); up and down only when the page does not scroll.
      const clipsDown = style.overflowY !== "visible";
      if (!isRoot && style.overflowX === "visible" && !clipsDown) {
        continue;
      }
      const rect = box.getBoundingClientRect();
      const padding = isRoot
        ? { left: 0, top: clipsDown ? 0 : -Infinity, right: box.clientWidth, bottom: clipsDown ? box.clientHeight : Infinity }
        : { left: rect.left + box.clientLeft, top: rect.top + box.clientTop, right: rect.left + box.clientLeft + box.clientWidth, bottom: rect.top + box.clientTop + box.clientHeight };
      const name = box.getAttribute("data-testid") ?? box.getAttribute("data-part") ?? (box.id || box.localName);
      for (const side of ["left", "top"] as const) {
        if (glow[side] < padding[side] - 0.5) {
          cuts.push(`${name} ${side}: glow ${glow[side].toFixed(1)} < ${padding[side].toFixed(1)}`);
        }
      }
      for (const side of ["right", "bottom"] as const) {
        if (glow[side] > padding[side] + 0.5) {
          cuts.push(`${name} ${side}: glow ${glow[side].toFixed(1)} > ${padding[side].toFixed(1)}`);
        }
      }
    }
    return cuts;
  });
}

test("at 1440 the hive and the right column scroll to the window's edges, with the page's padding inside, and an edge cell's glow is whole", async ({ page, hud }) => {
  const fixture = await hud.open("working");
  await devHook(page, "apply", { items: manyItems(fixture) });
  await expect(page.getByTestId("hex-acme-demo-339")).toBeAttached();

  const boxes = () =>
    page.evaluate(() => {
      const rect = (selector: string) => document.querySelector(selector)!.getBoundingClientRect().toJSON() as DOMRect;
      const hud = getComputedStyle(document.querySelector("[data-hud]")!);
      const hive = document.querySelector<HTMLElement>("[data-testid=hive]")!;
      const questions = document.querySelector<HTMLElement>("[data-part=right-column]")!;
      const cells = [...hive.querySelectorAll<HTMLElement>(".cell")].filter((cell) => cell.checkVisibility()).map((cell) => cell.getBoundingClientRect());
      return {
        window: { width: document.documentElement.clientWidth, height: window.innerHeight },
        page: { x: parseFloat(hud.paddingLeft), y: parseFloat(hud.paddingBottom) },
        hive: rect("[data-testid=hive]"),
        hiveScrolls: hive.scrollHeight > hive.clientHeight,
        questions: rect("[data-part=right-column]"),
        questionsScroll: questions.scrollHeight > questions.clientHeight,
        panel: rect("[data-part=tldr]"),
        // The cards in the column's flow: not the PAIR cards' visually hidden live region (`sr-only`, absolute, 1px),
        // nor the phone's Needs you list, which the wide layout hides (P6 Tasks 12 and 13).
        cards: [...document.querySelector("[data-part=question]")!.children]
          .filter((child) => child.checkVisibility() && getComputedStyle(child).position !== "absolute")
          .map((child) => child.getBoundingClientRect().toJSON() as DOMRect),
        cellsLeft: Math.min(...cells.map(({ left }) => left)),
        lastCellBottom: Math.max(...cells.map(({ bottom }) => bottom)),
        hiveColumn: rect("[data-part=hive-col]"),
        bars: [hive, questions].map((scroller) => ({ style: getComputedStyle(scroller).scrollbarWidth, width: scroller.offsetWidth - scroller.clientWidth })),
        // Each column's bottom fade (`ScrollArea`): its painted opacity (Chromium's scroll timeline drives
        // it, so no script flags it), and its box against the scroller's.
        fades: [hive, questions].map((scroller) => {
          const fade = scroller.parentElement!.querySelector<HTMLElement>(":scope > [data-part=scroll-fade]")!;
          const box = fade.getBoundingClientRect();
          const of = scroller.getBoundingClientRect();
          return { flagged: fade.hasAttribute("data-more-below"), opacity: getComputedStyle(fade).opacity, left: box.left - of.left, right: of.right - box.right, bottom: of.bottom - box.bottom, height: box.height };
        }),
      };
    });

  const rest = await boxes();
  expect([rest.hiveScrolls, rest.questionsScroll], "both columns scroll").toEqual([true, true]);
  // The user's look (point 10): no scrollbar on either column, and none takes width.
  expect(rest.bars, "no scrollbar drawn nor taking width").toEqual([
    { style: "none", width: 0 },
    { style: "none", width: 0 },
  ]);
  // At the top more lies below: each column shows its fade, across its bottom edge, and no script flags it.
  await expect.poll(async () => (await boxes()).fades.map(({ opacity }) => opacity)).toEqual(["1", "1"]);
  for (const fade of (await boxes()).fades) {
    expect(fade, "a fade across the scroller's bottom edge").toEqual({ flagged: false, opacity: "1", left: 0, right: 0, bottom: 0, height: 20 });
  }
  // The scroll areas run to the window: the hive to its left edge, the Questions to its right, both to its bottom.
  expect(rest.hive.left, "the hive's left edge").toBe(0);
  expect(rest.hive.bottom, "the hive's bottom edge").toBe(rest.window.height);
  expect(rest.questions.right, "the right column's right edge").toBe(rest.window.width);
  expect(rest.questions.bottom, "the right column's bottom edge").toBe(rest.window.height);
  // At rest the content sits where the page's padding put it: the cells at the page's left padding,
  // the cards as wide as the panel above them and at the page's right padding.
  expect(rest.cellsLeft, "the hive's first column").toBe(rest.page.x);
  expect(rest.hive.top, "the hive's top stays under its label").toBeGreaterThan(rest.hiveColumn.top);
  for (const card of rest.cards) {
    expect([card.left, card.right], "a card under the panel").toEqual([rest.panel.left, rest.panel.right]);
  }
  expect(rest.panel.right, "the panel at the page's right padding").toBe(rest.window.width - rest.page.x);

  // Every attribute change on either fade from here on: the scroll timeline drives them, so a scroll makes none.
  await page.evaluate(() => {
    const changed: string[] = [];
    const watch = new MutationObserver((records) => changed.push(...records.map((record) => record.attributeName ?? "")));
    for (const fade of document.querySelectorAll("[data-part=scroll-fade]")) {
      watch.observe(fade, { attributes: true });
    }
    Object.assign(window, { fadeChanges: () => [...changed, ...watch.takeRecords().map((record) => record.attributeName ?? "")] });
  });
  const fadeChanges = () => page.evaluate(() => (window as unknown as { fadeChanges: () => string[] }).fadeChanges());
  // Scrolled to the end, the last cell and the last card keep the page's bottom padding (and the hive its own 14 px).
  await page.locator("[data-testid=hive]").evaluate((element) => element.scrollTo(0, element.scrollHeight));
  await page.locator("[data-part=right-column]").evaluate((element) => element.scrollTo(0, element.scrollHeight));
  // The fade goes once nothing lies below: the opacity the timeline gives, no flag.
  await expect.poll(async () => (await boxes()).fades.map(({ flagged, opacity }) => [flagged, opacity])).toEqual([
    [false, "0"],
    [false, "0"],
  ]);
  const end = await boxes();
  expect(end.lastCellBottom, "the last cell above the bottom padding").toBeCloseTo(end.window.height - end.page.y - 14, 0);
  expect(end.cards.at(-1)!.bottom, "the last card above the bottom padding").toBeCloseTo(end.window.height - end.page.y, 0);
  // Back up a little from the end (the user's case): the fades come back with the scroll.
  for (const selector of ["[data-testid=hive]", "[data-part=right-column]"]) {
    await page.locator(selector).evaluate((element) => element.scrollBy(0, -200));
  }
  await expect.poll(async () => (await boxes()).fades.map(({ flagged, opacity }) => [flagged, opacity])).toEqual([
    [false, "1"],
    [false, "1"],
  ]);
  // The ramp: with 10 px of content left below the view (past the bottom padding), the fade is half shown.
  for (const selector of ["[data-testid=hive]", "[data-part=right-column]"]) {
    await page.locator(selector).evaluate((element) => {
      element.scrollTop = element.scrollHeight - element.clientHeight - parseFloat(getComputedStyle(element).paddingBottom) - 10;
    });
  }
  await expect.poll(async () => (await boxes()).fades.map(({ opacity }) => opacity)).toEqual(["0.5", "0.5"]);
  expect(await fadeChanges(), "no attribute of a fade changed while scrolling: no script drives them").toEqual([]);

  // An edge cell's glow: the add tile (top left), the top cell of the last column, a left cell scrolled to the bottom.
  await page.locator("[data-testid=hive]").evaluate((element) => element.scrollTo(0, 0));
  const columns = await page.locator("[data-testid=hive] .cell").evaluateAll((cells) => {
    const placed = cells
      .filter((cell) => cell.checkVisibility())
      .map((cell) => ({ id: cell.querySelector("[data-testid]")?.getAttribute("data-testid") ?? "", x: parseFloat((cell as HTMLElement).style.getPropertyValue("--x")), y: parseFloat((cell as HTMLElement).style.getPropertyValue("--y")) }))
      .filter(({ x, y }) => Number.isFinite(x) && Number.isFinite(y));
    const right = Math.max(...placed.map(({ x }) => x));
    const left = placed.filter(({ x }) => x === 0);
    return {
      topRight: placed.filter(({ x }) => x === right).sort((a, b) => a.y - b.y)[0]!.id,
      bottomLeft: left.sort((a, b) => b.y - a.y)[0]!.id,
    };
  });
  // The keyboard brings a cell below the view up clear of the fade, as the Questions' `scroll-pb-5` does a card.
  // The cell before the first one past the view takes the focus (no scroll), then Tab moves it on.
  await page.locator("[data-testid=hive]").evaluate((hive) => {
    const cells = [...hive.querySelectorAll<HTMLElement>("button.hx")].filter((cell) => cell.checkVisibility());
    const below = cells.findIndex((cell) => cell.getBoundingClientRect().bottom > hive.getBoundingClientRect().bottom);
    cells[below - 1]!.focus({ preventScroll: true });
  });
  await page.keyboard.press("Tab");
  const focused = await page.locator("[data-testid=hive]").evaluate((hive) => {
    const fade = hive.parentElement!.querySelector<HTMLElement>(":scope > [data-part=scroll-fade]")!;
    return { scrolled: hive.scrollTop > 0, cellBottom: document.activeElement!.getBoundingClientRect().bottom, fadeTop: fade.getBoundingClientRect().top };
  });
  expect(focused.scrolled, "the focus scrolled the hive").toBe(true);
  expect(focused.cellBottom, "the focused cell above the fade").toBeLessThanOrEqual(focused.fadeTop);
  await page.locator("[data-testid=hive]").evaluate((element) => element.scrollTo(0, 0));
  expect(await glowCut(page, "hex-add"), "the add tile's glow").toEqual([]);
  expect(await glowCut(page, columns.topRight), "the last column's top cell's glow").toEqual([]);
  await page.getByTestId(columns.bottomLeft).scrollIntoViewIfNeeded();
  await page.locator("[data-testid=hive]").evaluate((element) => element.scrollTo(0, element.scrollHeight));
  expect(await glowCut(page, columns.bottomLeft), "the last left cell's glow").toEqual([]);
});

test("at 1440 a column whose content fits shows no fade", async ({ page, hud }) => {
  // The batch chips' row (board 5.1) takes 40px of the height the seeded hive had spare at 900px.
  await page.setViewportSize({ width: 1440, height: 960 });
  await hud.open("working");
  // The seeded hive fits its column; the seeded right column does not.
  const fades = () =>
    page.evaluate(() =>
      ["[data-testid=hive]", "[data-part=right-column]"].map((selector) => {
        const scroller = document.querySelector<HTMLElement>(selector)!;
        const fade = scroller.parentElement!.querySelector<HTMLElement>(":scope > [data-part=scroll-fade]")!;
        // The painted opacity: a fitting column's timeline is inactive, which leaves the fade's own, none.
        return { overflows: scroller.scrollHeight > scroller.clientHeight, opacity: getComputedStyle(fade).opacity };
      }),
    );
  await expect.poll(fades).toEqual([
    { overflows: false, opacity: "0" },
    { overflows: true, opacity: "1" },
  ]);
});

test("at 390 the page scrolls to the window's edges and an edge cell's glow is whole", async ({ page, hud }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await hud.open("working");
  // The page scrolls, not the columns: no column draws a fade.
  // Every fade, however many columns draw one: at least one, and none shown.
  const fades = await page.locator("[data-part=scroll-fade]").evaluateAll((all) => all.map((fade) => getComputedStyle(fade).display));
  expect(fades.length, "the columns' fades are there").toBeGreaterThan(0);
  expect(fades.filter((display) => display !== "none"), "no fade on the phone").toEqual([]);
  // The page is the one scroller: the root's padding is inside it, and nothing between clips.
  const view = await page.evaluate(() => ({
    scrollsPage: document.documentElement.scrollHeight > window.innerHeight,
    hud: document.querySelector("[data-hud]")!.getBoundingClientRect().toJSON() as DOMRect,
    width: document.documentElement.clientWidth,
  }));
  expect(view.scrollsPage, "the page scrolls").toBe(true);
  expect([view.hud.left, view.hud.right], "the root spans the window").toEqual([0, view.width]);
  for (const testId of ["hex-add", "hex-acme-demo-104"]) {
    await page.getByTestId(testId).scrollIntoViewIfNeeded();
    expect(await glowCut(page, testId), `${testId}'s glow`).toEqual([]);
  }
});

test("the Repositories rows and a start card's rows fit a phone width with no sideways scroll", async ({ page, hud }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await hud.open("working");
  await devHook(page, "apply", {
    workspace: { batches: { run: { repos: ["acme/demo", LONG_REPO] } } },
    items: { "acme-demo-102": { title: `A title with ${"an-unbroken-word-".repeat(6)}in it` } },
    questions: {
      "run-1": {
        kind: "confirm",
        item: null,
        question: "Start and follow these?",
        recommended: "Yes",
        evidence: "The first gate.",
        options: ["Yes", "No"],
        items: ["acme-demo-101", "acme-demo-102"],
        askedAt: "2026-10-28T09:30:00Z",
      },
    },
  });

  const rows = page.getByRole("list", { name: "Start rows" });
  await expect(rows.getByRole("listitem")).toHaveCount(2);
  expect(await pastTheEdge(page, "[aria-label=\"Start rows\"] [data-item]"), "a start card's row").toEqual([]);
  const { scrollWidth, clientWidth } = await layout(page);
  expect(scrollWidth, "no horizontal scroll under the start card").toBe(clientWidth);

  await openSettings(page, "repositories");
  const dialog = page.getByRole("dialog", { name: "Settings" });
  // A tab per repository: the long one's tab scrolls inside its tab list, never the page.
  await dialog.locator(`[data-repo-tab="${LONG_REPO}"]`).click();
  await expect(dialog.locator(`[data-repo="${LONG_REPO}"]`)).toBeVisible();
  expect(await pastTheEdge(page, "[data-repo]"), "a Repositories row").toEqual([]);
  // The section's scroller is the page dialog's main; the dialog itself never scrolls.
  const scroll = await dialog.locator(":scope > main").evaluate((element) => ({ scrollWidth: element.scrollWidth, clientWidth: element.clientWidth }));
  expect(scroll.scrollWidth, "no sideways scroll in Settings").toBe(scroll.clientWidth);
});

/*
 * Board 5.1 (user-flow P3 Task 11): the core says how many cells need you, where the countdown and the agent line
 * were. At each wide width the count and NEED YOU lie inside the white triangle's width at their own height, whole;
 * and the header's row (+ Add work, + New batch, Pause, sound, the bell, Settings) stays inside the window.
 */
test("the reactor's core fits inside its white triangle, and the header's row fits, at 1200, 1280 and 1440", async ({ page, hud }) => {
  await hud.open("agent-hot");
  for (const width of [1200, 1280, 1440]) {
    await test.step(`${width} px`, async () => {
      await page.setViewportSize({ width, height: 900 });
      const core = page.getByTestId("core");
      await expect(core).toHaveText(/^\d+NEED YOU$/);
      for (const part of await core.locator(":scope > span").all()) {
        const fit = await part.evaluate((label) => {
          const triangle = document.querySelector(".core .hot")!.getBoundingClientRect();
          const box = label.getBoundingClientRect();
          // The triangle's width at the line's middle: it widens from its apex to its base.
          const middle = (box.top + box.bottom) / 2;
          const across = (triangle.width * (middle - triangle.top)) / triangle.height;
          const centre = triangle.left + triangle.width / 2;
          return { left: box.left - (centre - across / 2), right: centre + across / 2 - box.right, below: triangle.bottom - box.bottom };
        });
        expect(fit.left, "inside the triangle's left side").toBeGreaterThanOrEqual(0);
        expect(fit.right, "inside the triangle's right side").toBeGreaterThanOrEqual(0);
        expect(fit.below, "above the triangle's base").toBeGreaterThanOrEqual(0);
      }
      const gear = await page.getByTestId("settings").boundingBox();
      expect(gear!.x + gear!.width, "Settings inside the window").toBeLessThanOrEqual(width);
      expect(await page.evaluate(() => document.documentElement.scrollWidth), "no sideways scroll").toBeLessThanOrEqual(width);
    });
  }
});

/**
 * How much of `element` shows: its box cut by the window and by every ancestor that clips (an `overflow` other than
 * `visible`), as the user sees it.
 */
async function shownPart(locator: Locator) {
  return locator.evaluate((element) => {
    const box = element.getBoundingClientRect();
    let view = { top: 0, left: 0, bottom: window.innerHeight, right: document.documentElement.clientWidth };
    for (let parent = element.parentElement; parent; parent = parent.parentElement) {
      if (getComputedStyle(parent).overflowY !== "visible") {
        const clip = parent.getBoundingClientRect();
        view = { top: Math.max(view.top, clip.top), left: Math.max(view.left, clip.left), bottom: Math.min(view.bottom, clip.bottom), right: Math.min(view.right, clip.right) };
      }
    }
    return { height: box.height, shown: Math.max(0, Math.min(box.bottom, view.bottom) - Math.max(box.top, view.top)) };
  });
}

for (const size of [
  { width: 1280, height: 720 },
  { width: 1366, height: 768 },
]) {
  test(`at ${size.width}x${size.height} the right column scrolls as one: under a tall Item panel every card comes fully into view`, async ({ page, hud }) => {
    // The user's report: on a smaller screen a tall Item panel left the Questions a sliver, and the cards were cut.
    await page.setViewportSize(size);
    await hud.open("working");
    await page.getByTestId("hex-acme-demo-101").click();
    const panel = page.locator("[data-part=tldr]");
    await expect(panel).toContainText("#101");
    // The history open: the panel at its tallest.
    const toggle = panel.locator("[data-action=toggle-history]");
    await toggle.click();
    await expect(toggle).toHaveAttribute("aria-expanded", "true");
    const cards = page.locator("[data-part=question] > article");
    expect(await cards.count(), "three open cards or more").toBeGreaterThanOrEqual(3);
    for (const card of await cards.all()) {
      await card.evaluate((element) => element.scrollIntoView({ block: "nearest" }));
      const { height, shown } = await shownPart(card);
      expect(shown, "the whole card in view").toBeCloseTo(height, 0);
    }
    // The last card's last button: in view, and nothing over it takes the click.
    const last = cards.last().getByRole("button").last();
    await last.evaluate((element) => element.scrollIntoView({ block: "nearest" }));
    const { height, shown } = await shownPart(last);
    expect(shown, "the last button in view").toBeCloseTo(height, 0);
    await last.click({ trial: true, timeout: 2000 });
  });
}
