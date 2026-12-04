import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { page } from "vitest/browser";
import { afterEach, describe, expect, test, vi } from "vitest";
import "../index.css";
import css from "../index.css?raw";
import type { Item } from "../protocol/generated/Item";
import { item, mountApp, SAMPLES, seeded, unmountAll } from "./test-support";

afterEach(unmountAll);

const CYAN = "rgb(79, 216, 255)";
const RED = "rgb(255, 90, 102)";
const CYAN_DIM = "rgb(42, 143, 176)";

type Pr = NonNullable<Item["pr"]>;

/** Item 101 in review, no worker, with this PR over PR #120. */
function reviewItem(pr: Partial<Pr> & { gates?: unknown }, overrides: Partial<Item> = {}): Item {
  return item({
    worker: null,
    next: "",
    pr: { number: 120, review: "REVIEW_REQUIRED", ...pr } as Pr,
    ...overrides,
  });
}

const WAITS_ON_REVIEW = {
  gates: ["ok", "ok", "wait", "ok"],
  wait: { owner: "reviewer", who: "reviewer-a", text: "reviewer-a approves the head" },
} satisfies Partial<Pr>;
const RED_AND_CONFLICT = {
  gates: ["conflict", "red", "stale", "na"],
  wait: { owner: "jarvis", who: null, text: "Jarvis fixes the conflict and e2e-chromium" },
} satisfies Partial<Pr>;
const CHECKS_RUNNING = {
  review: "APPROVED",
  gates: ["ok", "run", "ok", "ok"],
  wait: { owner: "ci", who: null, text: "Checks are running" },
} satisfies Partial<Pr>;

/**
 * Item 102 holds a question, so it is selected first, and the review cell's third line shows;
 * `select()` then selects the review cell to read its gates under the reactor.
 */
async function mountGates(pr: Partial<Pr> & { gates?: unknown }, overrides: Partial<Item> = {}) {
  const asking = item({ n: 102, class: "todo", worker: null, pr: null });
  mountApp({
    fixture: seeded({
      items: { "acme-demo-101": reviewItem(pr, overrides), "acme-demo-102": asking },
      // A confirm, not a rating's choice: the focus queue (issue #13) shows a rating card whatever is selected.
      questions: { "acme-demo-102-1": { ...SAMPLES.confirm, item: "acme-demo-102" } },
    }),
  });
  const cell = await screen.findByTestId("hex-acme-demo-101");
  await waitFor(() => expect(screen.getByTestId("hex-acme-demo-102").getAttribute("aria-pressed")).toBe("true"));
  return {
    cell,
    async select() {
      fireEvent.click(cell);
      return screen.findByTestId("gates-acme-demo-101");
    },
  };
}

/**
 * The big ring and its centre (a wide reactor column), the small ring's column (a narrow one, Ruling 2-R32: the ring, its
 * centre and the Item's number under it), the phone's line, the four lines, and the next-move box.
 */
function partsOf(gates: HTMLElement) {
  const [strip, column, line, rows, move] = [...gates.children] as HTMLElement[];
  const [ring, centre] = [...(strip?.children ?? [])] as HTMLElement[];
  const [small, caption] = [...(column?.children ?? [])] as HTMLElement[];
  const [smallRing, smallCentre] = [...(small?.children ?? [])] as HTMLElement[];
  return { strip, column, line, rows, ring, centre, smallRing, smallCentre, caption, move };
}

function arcsOf(root: Element | undefined) {
  return [...(root?.querySelectorAll<SVGPathElement>("path.gate-arc") ?? [])].map((arc) => ({
    classes: (arc.getAttribute("class") ?? "").replace(/^gate-arc /, ""),
    gate: arc.dataset["gate"],
    word: arc.dataset["word"],
  }));
}

/** The next-move box's parts: its label and owner chip when there is an owner, then the sentence. */
function moveOf(move: HTMLElement | undefined) {
  const children = [...(move?.children ?? [])] as HTMLElement[];
  const [label, chip] = children.length > 1 ? children : [undefined, undefined];
  const sentence = children.find((child) => child.tagName === "P");
  return { label, chip, head: chip, sentence, count: move?.children.length };
}

/** The four lines as the eye reads them: the sign, the label, the value. */
function linesOf(rows: HTMLElement | undefined) {
  return [...(rows?.querySelectorAll("li") ?? [])].map((row) => {
    const [mark, label, value] = [...row.children] as HTMLElement[];
    return [mark?.querySelector("[aria-hidden=true]")?.textContent, label?.textContent, value?.textContent];
  });
}

/** The words of `element` that lie on more than one line: each word's range drawn as more than one box. */
function wordsCut(element: Element): string[] {
  const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
  const cut: string[] = [];
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    for (const match of (node.textContent ?? "").matchAll(/\S+/g)) {
      const range = document.createRange();
      range.setStart(node, match.index);
      range.setEnd(node, match.index + match[0].length);
      if (range.getClientRects().length > 1) {
        cut.push(match[0]);
      }
    }
  }
  return cut;
}

/** The owner chips under `root`: the hexagon-ended elements, found by their clip path. */
function chipsOf(root: Element) {
  return [...root.querySelectorAll("*")].filter((element) => getComputedStyle(element).clipPath.startsWith("polygon("));
}

describe("gate ring", () => {
  test("shows no gate ring while the selected item has no PR, though another item has one", async () => {
    const asking = item({ n: 102, class: "umbrella", worker: null, pr: null });
    mountApp({
      fixture: seeded({
        items: { "acme-demo-101": reviewItem(WAITS_ON_REVIEW), "acme-demo-102": asking },
        questions: { "acme-demo-102-1": { ...SAMPLES.choice, item: "acme-demo-102" } },
      }),
    });
    await waitFor(() => expect(screen.getByTestId("hex-acme-demo-102").getAttribute("aria-pressed")).toBe("true"));

    const slot = document.querySelector("[data-part=gates]");
    expect(slot).not.toBeNull();
    expect(slot?.innerHTML).toBe("");
  });

  test("replaces the four pips with one ring of four arcs, \"PR #<n>\" and the Item's number in its centre (board 6.4)", async () => {
    const gates = await (await mountGates(WAITS_ON_REVIEW)).select();
    const { strip, ring, centre } = partsOf(gates);

    expect(gates.textContent).not.toMatch(/pip|G1|G2|G3|G4/);
    expect(gates.querySelector(".pip")).toBeNull();
    expect([ring?.getAttribute("class"), ring?.getAttribute("data-ring")]).toEqual(["gate-ring", "big"]);
    expect(ring?.getAttribute("viewBox")).toBe("0 0 132 132");
    expect(ring?.getAttribute("stroke-width")).toBe("9");
    expect(ring?.getAttribute("role")).toBe("img");
    expect(ring?.getAttribute("aria-label")).toBe("PR #120: no conflict, checks green, review waiting, design pass");
    // R19: no halo and no track, only the four arcs.
    expect(ring?.querySelectorAll("circle")).toHaveLength(0);
    expect(arcsOf(strip)).toEqual([
      { classes: "stroke-success", gate: "1", word: "ok" },
      { classes: "stroke-success", gate: "2", word: "ok" },
      { classes: "stroke-state-held", gate: "3", word: "wait" },
      { classes: "stroke-success", gate: "4", word: "ok" },
    ]);
    expect(centre?.getAttribute("aria-hidden")).toBe("true");
    // Board 6.4: "PR #119" over the Item's "#104"; no score of gates passed.
    expect([...(centre?.children ?? [])].map((part) => part.textContent)).toEqual(["PR #120", "#101"]);
  });

  test("draws each arc clockwise from the top, 82 degrees each", async () => {
    const gates = await (await mountGates(WAITS_ON_REVIEW)).select();
    const arcs = partsOf(gates).ring?.querySelectorAll("path");

    expect(arcs?.[0]?.getAttribute("d")).toBe("M69.21 20.11 A46 46 0 0 1 111.89 62.79");
    expect(arcs?.[3]?.getAttribute("d")).toBe("M20.11 62.79 A46 46 0 0 1 62.79 20.11");
  });

  test("shows a red check as solid red, a conflict red, a stale review slate and a gate that does not apply slate-deep", async () => {
    const gates = await (await mountGates(RED_AND_CONFLICT)).select();
    const { strip, ring, centre } = partsOf(gates);

    expect(arcsOf(strip)).toEqual([
      { classes: "stroke-danger", gate: "1", word: "conflict" },
      { classes: "stroke-danger", gate: "2", word: "red" },
      { classes: "stroke-state-held", gate: "3", word: "stale" },
      { classes: "stroke-gate-off", gate: "4", word: "na" },
    ]);
    expect(ring?.getAttribute("aria-label")).toBe(
      "PR #120: merge conflict, checks red, review needs a fresh approval, no design",
    );
    expect(centre?.lastElementChild?.textContent).toBe("#101");
  });

  test("shows running checks as a cyan dashed arc, never as a count", async () => {
    const gates = await (await mountGates(CHECKS_RUNNING)).select();

    expect(arcsOf(partsOf(gates).strip)[1]).toEqual({ classes: "is-run stroke-progress", gate: "2", word: "run" });
    expect(gates.textContent).not.toMatch(/\d+ of \d+|\d+\/\d+ checks/);
  });

  // Board 0.1 and R19: a running arc of either ring crawls, dashed 3 2, in 1.5 s; the solid arcs no longer draw in.
  test("crawls the running arc on every ring, and stills it under reduced motion", async () => {
    const view = await mountGates(CHECKS_RUNNING);
    const cellRun = view.cell.querySelector<SVGPathElement>('path[data-word="run"]');
    // The PR · CI cell's ring, read before the selection replaces its third line.
    expect(cellRun && [getComputedStyle(cellRun).animationName, getComputedStyle(cellRun).animationDuration]).toEqual(["state-crawl", "1.5s"]);
    expect(cellRun && getComputedStyle(cellRun).strokeDasharray).toBe("3px, 2px");
    const gates = await view.select();
    const ring = partsOf(gates).ring;
    const run = ring?.querySelector<SVGPathElement>('path[data-word="run"]');
    const solid = ring?.querySelector<SVGPathElement>('path[data-word="ok"]');

    expect(run && [getComputedStyle(run).animationName, getComputedStyle(run).strokeDasharray]).toEqual(["state-crawl", "3px, 2px"]);
    expect(solid && [getComputedStyle(solid).animationName, getComputedStyle(solid).strokeDasharray]).toEqual(["none", "none"]);
    expect(solid?.hasAttribute("pathLength")).toBe(false);
    // The crawl runs only where motion is allowed.
    const allowed = css.slice(css.indexOf("@media (prefers-reduced-motion: no-preference) {\n    .gate-arc.is-run"));
    expect(allowed.slice(0, allowed.indexOf("}"))).toContain("animation: var(--animate-state-crawl)");
  });

  test("on a desktop the four lines stand beside the ring, the box under both; on a phone the box under the lines too (2-R26)", async () => {
    const gates = await (await mountGates({ ...WAITS_ON_REVIEW, gates: ["ok", "run", "wait", "na"] })).select();
    const { strip, column, line, rows, move } = partsOf(gates);

    expect(gates.children).toHaveLength(5);
    // The big ring in a wide reactor column, the small ring's column in a narrow one (2-R32), the phone's line on a
    // phone; the four lines and the box on all three (parity fix 7).
    const shown = () => [strip, column, line, rows, move].map((part) => getComputedStyle(part as Element).display !== "none");
    const size = [window.innerWidth, window.innerHeight] as const;
    try {
      await page.viewport(1440, 900);
      await expect.poll(shown).toEqual([true, false, false, true, true]);
      await page.viewport(1280, 800);
      await expect.poll(shown).toEqual([false, true, false, true, true]);
      await page.viewport(390, 844);
      await expect.poll(shown).toEqual([false, false, true, true, true]);
    } finally {
      await page.viewport(...size);
    }
    expect(rows?.tagName).toBe("UL");
    expect(linesOf(rows)).toEqual([
      ["✓", "Conflicts", "none with the default branch"],
      ["◌", "Checks", "checks run"],
      ["…", "Review", "waits for reviewer-a"],
      ["–", "Design", "off in this flow"],
    ]);
    // Each mark says its word to assistive technology, so no line is its colour alone.
    expect([...(rows?.querySelectorAll(".sr-only") ?? [])].map((word) => word.textContent)).toEqual(["passes", "runs", "waits", "off"]);
    // Board 6.4: the rules in the panel's edge colour, as the MERGE? card's are in its green.
    expect(getComputedStyle(rows?.firstElementChild as Element).borderTopColor).toBe("rgb(30, 58, 82)");
    expect(gates.textContent).not.toMatch(/\d+ of \d+/);
  });

  // Ruling 2-R32 (proposal A, board pr1280-a): in the reactor column of a 1280x800 window (320px) the PR view keeps the
  // ring beside the four lines: a 72px ring holding "PR" and the PR's number, the Item's number under it, each line's
  // label above its value, then the next move; all of it in view, nothing scrolls, no word breaks.
  test("in a narrow reactor column a small ring stands beside the four lines, each label above its value, the next move under them, all in 220px", async () => {
    const gates = await (await mountGates({ ...WAITS_ON_REVIEW, gates: ["ok", "run", "wait", "na"] })).select();
    const { column, rows, smallRing, smallCentre, caption, move } = partsOf(gates);
    const box = (part: Element | null | undefined) => part!.getBoundingClientRect();
    const size = [window.innerWidth, window.innerHeight] as const;
    try {
      await page.viewport(1280, 800);
      await expect.poll(() => getComputedStyle(column!).display).not.toBe("none");
      // The ring: 72px, arcs 7px wide, "PR" over "#120"; its accessible name as the big ring's.
      expect([smallRing?.getAttribute("data-ring"), smallRing?.getAttribute("viewBox"), smallRing?.getAttribute("stroke-width")]).toEqual(["small", "0 0 72 72", "7"]);
      expect([box(smallRing).width, box(smallRing).height]).toEqual([72, 72]);
      expect(smallRing?.getAttribute("aria-label")).toBe("PR #120: no conflict, checks running, review waiting, no design");
      expect([...(smallCentre?.children ?? [])].map((part) => part.textContent)).toEqual(["PR", "#120"]);
      expect(smallCentre?.getAttribute("aria-hidden")).toBe("true");
      // The Item's number under the ring.
      expect(caption?.textContent).toBe("of #101");
      expect(box(caption).top).toBeGreaterThanOrEqual(box(smallRing).bottom);
      // The lines beside the ring, the next move under both.
      expect(box(rows).left).toBeGreaterThanOrEqual(box(column).right);
      expect(box(move).top).toBeGreaterThanOrEqual(Math.max(box(rows).bottom, box(column).bottom));
      const lines = [...rows!.querySelectorAll("li")];
      expect(lines).toHaveLength(4);
      for (const line of lines) {
        const [, label, value] = [...line.children] as HTMLElement[];
        // The label above its value, both right of the mark, one 34px row (board: 11px over 13px text).
        expect(box(value).top, line.textContent ?? "").toBeGreaterThanOrEqual(box(label).bottom);
        expect(box(value).left).toBe(box(label).left);
        expect(box(line).height, line.textContent ?? "").toBe(34);
        // Each value on one line, whole: no word cut, nothing clipped.
        expect(wordsCut(value!), value!.textContent ?? "").toEqual([]);
        expect(value!.getClientRects()).toHaveLength(1);
        expect(value!.scrollWidth).toBeLessThanOrEqual(value!.clientWidth);
      }
      // All of it fits the 220px the reactor leaves in the built app's 1280x800 window, so nothing scrolls there. This
      // test's page is shorter than that window, so `parity.spec.ts` (mid) pins the unscrolled view in the real one.
      expect(box(gates).height).toBeLessThanOrEqual(220);
    } finally {
      await page.viewport(...size);
    }
  });

  // The controller's fallback to 2-R32: a PR whose lines and move wrap can be taller than what the reactor leaves; the
  // slot then scrolls (plain overflow, no fade), so its last line and the next move are never cut out of reach. The
  // move's text is long enough to overflow the box with any platform's fonts: with one sentence the PR was 290px in a
  // 240px box on Linux and fitted its 236px box on Windows, so nothing scrolled there.
  test("in a narrow reactor column a PR too tall for its box scrolls, and its last line and the next move scroll into view", async () => {
    const long = {
      gates: ["conflict", "red", "stale", "differs"],
      wait: {
        owner: "jarvis",
        who: null,
        text:
          "Jarvis fixes the conflict with the default branch, the failing e2e-chromium checks and the design, " +
          "then runs the repository's checks again on the new head, pushes the fix onto the PR's branch, answers each " +
          "open review thread once and asks the reviewers who asked for changes to look again",
      },
    } satisfies Partial<Pr>;
    const gates = await (await mountGates(long)).select();
    const { column, rows, move } = partsOf(gates);
    const slot = gates.parentElement!;
    const size = [window.innerWidth, window.innerHeight] as const;
    try {
      await page.viewport(1280, 800);
      await expect.poll(() => getComputedStyle(column!).display).not.toBe("none");
      expect(getComputedStyle(slot).overflowY).toBe("auto");
      // No scrollbar takes width: a classic bar would narrow the container under 440px and flip the layout.
      expect(getComputedStyle(slot).scrollbarWidth).toBe("none");
      expect(slot.offsetWidth - slot.clientWidth).toBe(0);
      // No fade: the slot draws nothing over its content.
      expect(slot.parentElement?.querySelector("[data-part=scroll-fade]")).toBeNull();
      await expect.poll(() => slot.scrollHeight).toBeGreaterThan(slot.clientHeight);
      const last = rows!.lastElementChild!;
      for (const part of [last, move!]) {
        part.scrollIntoView({ block: "nearest" });
        const [box, frame] = [part.getBoundingClientRect(), slot.getBoundingClientRect()];
        expect(box.top, part.textContent ?? "").toBeGreaterThanOrEqual(frame.top);
        expect(box.bottom, part.textContent ?? "").toBeLessThanOrEqual(frame.bottom);
      }
      expect(slot.scrollTop).toBeGreaterThan(0);
    } finally {
      await page.viewport(...size);
    }
  });

  test("in a wide reactor column the big ring keeps the four lines beside it, each label and value on one line", async () => {
    const gates = await (await mountGates({ ...WAITS_ON_REVIEW, gates: ["ok", "run", "wait", "na"] })).select();
    const { strip, rows } = partsOf(gates);
    const size = [window.innerWidth, window.innerHeight] as const;
    try {
      await page.viewport(1440, 900);
      await expect.poll(() => getComputedStyle(strip!).display).not.toBe("none");
      expect(rows!.getBoundingClientRect().left).toBeGreaterThanOrEqual(strip!.getBoundingClientRect().right);
      for (const line of rows!.querySelectorAll("li")) {
        const [, label, value] = [...line.children] as HTMLElement[];
        expect(value!.getBoundingClientRect().left, line.textContent ?? "").toBeGreaterThanOrEqual(label!.getBoundingClientRect().right);
      }
    } finally {
      await page.viewport(...size);
    }
  });

  test("the next move is a box with a square chip", async () => {
    const gates = await (await mountGates(CHECKS_RUNNING)).select();
    const { move } = partsOf(gates);
    const { label, chip, sentence, count } = moveOf(move);

    expect(count).toBe(3);
    const box = getComputedStyle(move as Element);
    expect([box.borderTopWidth, box.borderTopStyle, box.borderTopColor]).toEqual(["1px", "solid", "rgb(42, 143, 176)"]);
    expect(label?.textContent).toBe("Next move");
    expect(chip?.textContent).toBe("CI");
    // A square chip: a 1px edge in the owner's colour, no hexagon, no touch target's height.
    const look = getComputedStyle(chip as Element);
    // 2-R28: the owner's word colour on the board's cyan-dim edge.
    expect([look.clipPath, look.borderTopWidth, look.borderTopColor, look.color]).toEqual(["none", "1px", CYAN_DIM, CYAN]);
    expect(look.minHeight).not.toBe("44px");
    expect(chipsOf(gates)).toEqual([]);
    expect(sentence?.textContent).toBe("Checks are running");
    expect(sentence?.firstElementChild?.textContent).toBe("Checks");
  });

  test("an Item with no PR shows nothing", async () => {
    const asking = item({ n: 102, class: "todo", worker: null, pr: null });
    mountApp({
      fixture: seeded({ items: { "acme-demo-102": asking }, questions: { "acme-demo-102-1": { ...SAMPLES.choice, item: "acme-demo-102" } } }),
    });
    await waitFor(() => expect(screen.getByTestId("hex-acme-demo-102").getAttribute("aria-pressed")).toBe("true"));

    expect(screen.queryByTestId("gates-acme-demo-102")).toBeNull();
    expect(document.querySelector("[data-part=gates]")?.innerHTML).toBe("");
    expect(screen.queryByText("Next move")).toBeNull();
  });

  test("names whose move it is in the box: the owner's chip, the sentence with its subject in the owner's colour", async () => {
    const waiting = moveOf(partsOf(await (await mountGates(WAITS_ON_REVIEW)).select()).move);
    expect(waiting.count).toBe(3);
    expect([waiting.label?.textContent, waiting.chip?.textContent]).toEqual(["Next move", "REVIEWER"]);
    expect(getComputedStyle(waiting.chip as Element).color).toBe(CYAN);
    expect(waiting.sentence?.textContent).toBe("reviewer-a approves the head");
    expect(waiting.sentence?.firstElementChild?.textContent).toBe("reviewer-a");
    expect(getComputedStyle(waiting.sentence?.firstElementChild as Element).color).toBe(CYAN);
    unmountAll();

    // Board 0.1: cyan means Jarvis acts, so Jarvis fixing a red gate is cyan, as its cell; the red is the gates'.
    const jarvis = moveOf(partsOf(await (await mountGates(RED_AND_CONFLICT)).select()).move);
    expect(jarvis.chip?.textContent).toBe("JARVIS");
    expect(getComputedStyle(jarvis.chip as Element).color).toBe(CYAN);
    expect(getComputedStyle(jarvis.chip as Element).borderTopColor).toBe(CYAN_DIM);
    expect(jarvis.sentence?.firstElementChild?.textContent).toBe("Jarvis");
    expect(getComputedStyle(jarvis.sentence?.firstElementChild as Element).color).toBe(CYAN);
    expect(jarvis.sentence?.textContent).toBe("Jarvis fixes the conflict and e2e-chromium");
    unmountAll();

    // Red means stuck: a blocked Worker's cell is BLOCKED, and its JARVIS chip and word are red with it.
    const stuck = await mountGates(RED_AND_CONFLICT, { worker: { ...SAMPLES.item.worker!, state: "blocked" } });
    expect(stuck.cell.parentElement?.dataset["word"]).toBe("BLOCKED");
    const blocked = moveOf(partsOf(await stuck.select()).move);
    expect(blocked.chip?.textContent).toBe("JARVIS");
    expect(getComputedStyle(blocked.chip as Element).color).toBe(RED);
    expect(getComputedStyle(blocked.sentence?.firstElementChild as Element).color).toBe(RED);
  });

  // R8 and board 0.1: the mini ring shows on a PR · CI cell (a check runs here), under its word; whose move it is
  // stays in the cell's name, not on the cell.
  test("puts a mini ring on line 3 of a PR · CI cell", async () => {
    const { cell } = await mountGates({ ...WAITS_ON_REVIEW, gates: ["ok", "run", "wait", "ok"] });
    const ring = cell.querySelector("svg");

    expect([ring?.getAttribute("class"), ring?.getAttribute("data-ring")]).toEqual(["gate-ring", "mini"]);
    expect(ring?.getAttribute("viewBox")).toBe("0 0 30 30");
    expect(ring?.getAttribute("stroke-width")).toBe("3");
    expect(ring?.getAttribute("aria-hidden")).toBe("true");
    expect(ring?.querySelectorAll("circle")).toHaveLength(0);
    const wait = ring?.querySelector('path[data-gate="3"]');
    expect([wait?.getAttribute("class"), wait?.getAttribute("data-word")]).toEqual(["gate-arc stroke-state-held", "wait"]);
    expect(getComputedStyle(wait as Element).stroke).toBe("rgb(58, 82, 102)");
    expect(ring?.nextElementSibling).toBeNull();
    expect(cell.getAttribute("aria-label")).toBe(
      "PR · CI, acme-demo-101, Add the export button to the run list, no conflict, checks running, review waiting, design pass, on reviewer-a",
    );
  });

  test("a WAITING FOR cell names its reviewer and the move, and draws no mini ring", async () => {
    const { cell } = await mountGates(WAITS_ON_REVIEW);

    expect(cell.querySelector("svg")).toBeNull();
    expect(cell.parentElement?.dataset["word"]).toBe("WAITING FOR");
    expect(cell.parentElement?.dataset["sub"]).toBe("@reviewer-a");
    expect(cell.getAttribute("aria-label")).toBe(
      "WAITING FOR · @reviewer-a, acme-demo-101, Add the export button to the run list, no conflict, checks green, review waiting, design pass, on reviewer-a",
    );
  });

  test("names on Jarvis or on CI in the cell's name, and draws the mini running arc dashed", async () => {
    const jarvis = (await mountGates(RED_AND_CONFLICT)).cell;
    expect(jarvis.getAttribute("aria-label")).toMatch(/, on Jarvis$/);
    unmountAll();

    const { cell } = await mountGates(CHECKS_RUNNING);
    expect(cell.getAttribute("aria-label")).toMatch(/, on CI$/);
    expect(cell.querySelector('path[data-gate="2"]')?.getAttribute("class")).toBe("gate-arc is-run stroke-progress");
    expect(cell.querySelector('path[data-gate="2"]')?.getAttribute("data-word")).toBe("run");
  });

  test("gives the phone one line: a mini ring and the PR number (the sentence is in the box)", async () => {
    const { line } = partsOf(await (await mountGates(WAITS_ON_REVIEW)).select());
    const [ring, text] = [...(line?.children ?? [])] as HTMLElement[];

    expect(line?.children).toHaveLength(2);
    expect([ring?.getAttribute("class"), ring?.getAttribute("data-ring")]).toEqual(["gate-ring", "mini"]);
    expect(ring?.getAttribute("viewBox")).toBe("0 0 30 30");
    expect(ring?.getAttribute("role")).toBe("img");
    expect(ring?.getAttribute("aria-label")).toBe("no conflict, checks green, review waiting, design pass");
    expect(text?.tagName).toBe("P");
    expect(text?.textContent).toBe("PR #120");
  });

  test("renders an older item's boolean gates, with whose move derived from them", async () => {
    const view = await mountGates({ gates: [true, false, false, null] });
    expect(view.cell.getAttribute("aria-label")).toMatch(/, on Jarvis$/);
    const { strip, move } = partsOf(await view.select());

    expect(arcsOf(strip).map(({ word }) => word)).toEqual(["ok", "red", "wait", "na"]);
    const parts = moveOf(move);
    expect(parts.chip?.textContent).toBe("JARVIS");
    expect(getComputedStyle(parts.chip as Element).color).toBe(CYAN);
    expect(parts.sentence?.firstElementChild?.textContent).toBe("Jarvis");
    expect(parts.sentence?.textContent).toBe("Jarvis fixes the failing checks");
  });

  test("shows an unread PR's ring empty, with no chip and no score", async () => {
    const view = await mountGates({ gates: [null, null, null, null] });
    expect(view.cell.getAttribute("aria-label")).toMatch(/, on Jarvis$/);
    const { centre, move } = partsOf(await view.select());

    expect([...(centre?.children ?? [])].map((part) => part.textContent)).toEqual(["PR #120", "#101"]);
    const parts = moveOf(move);
    expect(parts.count).toBe(1);
    expect(parts.sentence?.tagName).toBe("P");
    expect(parts.sentence?.innerHTML).toBe("Gates not read yet");
  });

  test("says merged, with no chip, for a selected merged PR", async () => {
    mountApp({
      fixture: seeded({ items: { "acme-demo-101": reviewItem({ gates: [true, true, true, true] }, { class: "done" }) } }),
    });
    const gates = await screen.findByTestId("gates-acme-demo-101");
    const parts = moveOf(partsOf(gates).move);

    expect(parts.count).toBe(1);
    expect(parts.sentence?.innerHTML).toBe("Merged");
    // No owner, no box: "Merged" alone in the box's place, with no edge.
    expect(getComputedStyle(partsOf(gates).move as Element).borderTopWidth).toBe("0px");
    expect(screen.queryByText("Next move")).toBeNull();
    expect(chipsOf(gates)).toEqual([]);
  });

  test("escapes the sentence and the reviewer's login", async () => {
    const gates = await (
      await mountGates({ gates: ["ok", "ok", "wait", "ok"], wait: { owner: "reviewer", who: "<b>x", text: "<b>x approves the head" } })
    ).select();
    const { sentence } = moveOf(partsOf(gates).move);

    expect(sentence?.firstElementChild?.textContent).toBe("<b>x");
    expect(sentence?.textContent).toBe("<b>x approves the head");
    expect(gates.querySelector("b")).toBeNull();
  });

  test("shows QA pending under the ring while the user tests a fix", async () => {
    const stored = { owner: "jarvis", who: null, text: "Jarvis fixes the requested changes" } as const;
    const gates = await (
      await mountGates({ gates: ["ok", "ok", "changes", "na"], wait: stored }, { next: "waits for your QA", worker: { ...SAMPLES.item.worker!, state: "blocked" } })
    ).select();
    const { label, chip, sentence } = moveOf(partsOf(gates).move);

    expect([label?.textContent, chip?.textContent]).toEqual(["Next move", "YOU"]);
    expect(sentence?.textContent).toBe("You test the fix: QA pending");
    expect(partsOf(gates).line?.textContent).toBe("PR #120");
  });

  // User-flow P1 Task 13 (board 6.4) and Decision D9 U1 B: a "<n> fix rounds" chip at the next move's end, in view at
  // every size; a press opens "Fix rounds · n" over a mono box under the move, one round a line, and a second folds it.
  test("the_pr_view_lists_its_rounds_as_board_6_4", async () => {
    const rounds: Pr["rounds"] = [
      { n: 1, cause: "review", by: "reviewer-a", head: "a1b2c3d4e5f6", at: "2026-11-18T10:00:00.000Z" },
      { n: 2, cause: "checks", by: null, head: "d4e5f6a1b2c3", at: "2026-11-18T11:00:00.000Z" },
    ];
    const gates = await (await mountGates({ ...WAITS_ON_REVIEW, rounds })).select();
    const list = gates.querySelector<HTMLElement>("[data-part=fix-rounds]");
    const toggle = within(partsOf(gates).move!).getByRole("button", { name: "2 fix rounds" });

    // Folded at first: no list under the next move, so nothing lies below the fold.
    expect([toggle.getAttribute("aria-expanded"), toggle.getAttribute("aria-controls")]).toEqual(["false", list?.id]);
    expect(list?.hidden).toBe(true);
    expect(toggle.previousElementSibling?.tagName).toBe("P");
    expect(getComputedStyle(toggle).color).toBe(CYAN);
    fireEvent.click(toggle);
    expect([toggle.getAttribute("aria-expanded"), list?.hidden]).toEqual(["true", false]);
    expect(list?.previousElementSibling).toBe(partsOf(gates).move);
    const heading = list?.querySelector("h3, [data-part=label]");
    expect(heading?.textContent).toBe("Fix rounds · 2");
    const box = list?.querySelector("ol");
    expect([...(box?.querySelectorAll("li") ?? [])].map((line) => line.textContent)).toEqual([
      "round 1: review comment by reviewer-a → fixed @ a1b2c3d",
      "round 2: a check failed → fixed @ d4e5f6a",
    ]);
    // Board 6.4's `.draft.mono`: a 1px edge over the field's ground, the mono face, the list named by its label.
    const look = getComputedStyle(box as Element);
    expect([look.borderTopWidth, look.borderTopStyle, look.fontFamily.includes("Mono")]).toEqual(["1px", "solid", true]);
    expect(box?.getAttribute("aria-labelledby")).toBe(heading?.id);
    fireEvent.click(toggle);
    expect([toggle.getAttribute("aria-expanded"), list?.hidden]).toEqual(["false", true]);
  });

  // Parity judge N1: at 1440x900 the list opens below the fold, so a press scrolls it into view (the nearest edge, so a
  // list already in view does not move); folding it scrolls nothing.
  test("a press scrolls the opened rounds into view", async () => {
    const rounds: Pr["rounds"] = [{ n: 1, cause: "review", by: "reviewer-a", head: "a1b2c3d4e5f6", at: "2026-11-18T10:00:00.000Z" }];
    const gates = await (await mountGates({ ...WAITS_ON_REVIEW, rounds })).select();
    const list = gates.querySelector("[data-part=fix-rounds]");
    const scrolled = vi.spyOn(Element.prototype, "scrollIntoView");
    // The rounds' own scrolls (the App scrolls a selected card too).
    const listScrolls = () =>
      scrolled.mock.calls.filter((_, index) => scrolled.mock.contexts[index] === list).map(([options]) => options);
    const toggle = within(partsOf(gates).move!).getByRole("button", { name: "1 fix round" });

    fireEvent.click(toggle);

    expect(listScrolls()).toEqual([{ block: "nearest" }]);
    fireEvent.click(toggle);
    expect(listScrolls()).toHaveLength(1);
  });

  test("one fix round is named in the singular", async () => {
    const rounds: Pr["rounds"] = [{ n: 1, cause: "conflict", by: null, head: null, at: "2026-11-18T10:00:00.000Z" }];
    const gates = await (await mountGates({ ...WAITS_ON_REVIEW, rounds })).select();
    expect(within(gates).getByRole("button", { name: "1 fix round" })).toBeTruthy();
  });

  test("a PR with no fix round lists none", async () => {
    const gates = await (await mountGates(WAITS_ON_REVIEW)).select();
    expect(gates.querySelector("[data-part=fix-rounds]")).toBeNull();
    expect(gates.textContent).not.toContain("Fix rounds");
    expect(gates.textContent).not.toContain("fix round");
  });

  // User-flow P1 Task 13: while Jarvis runs the checks on the PR, the Checks line and the next move name Jarvis.
  test("names Jarvis on the Checks line and in the next move while it runs the checks", async () => {
    const gates = await (
      await mountGates(
        { gates: ["ok", "red", "wait", "na"], wait: { owner: "jarvis", who: null, text: "Jarvis fixes e2e" } },
        { step: "checks", next: "runs the checks at a1b2c3d4e5f6", worker: { ...SAMPLES.item.worker!, state: "blocked" } },
      )
    ).select();
    expect(linesOf(partsOf(gates).rows)[1]).toEqual(["◌", "Checks", "Jarvis runs the checks"]);
    const { chip, sentence } = moveOf(partsOf(gates).move);
    expect([chip?.textContent, sentence?.textContent]).toEqual(["JARVIS", "Jarvis runs the checks"]);
  });

  test("marks a fork's PR in the ring's centre, its label and the phone's line", async () => {
    const gates = await (await mountGates({ ...WAITS_ON_REVIEW, fork: true })).select();
    const { ring, centre, caption, line } = partsOf(gates);

    expect([...(centre?.children ?? [])].map((part) => part.textContent)).toEqual(["PR #120", "#101", "fork"]);
    // The narrow column's ring holds only "PR #120": the fork goes with the Item's number under it.
    expect(caption?.textContent).toBe("of #101 · fork");
    expect(ring?.getAttribute("aria-label")).toBe("PR #120, a fork: no conflict, checks green, review waiting, design pass");
    expect(line?.textContent).toBe("PR #120 · fork");
  });
});

describe("type and status", () => {
  /** The base store: item 101 with its open choice question. */
  const SEED = seeded({ items: { "acme-demo-101": item() }, questions: { "acme-demo-101-1": SAMPLES.choice } });

  test("shows only the gates under the reactor for an item with a PR, so the next move sits right under the counts", async () => {
    mountApp({ fixture: SEED });
    const gates = await screen.findByTestId("gates-acme-demo-101");
    const slot = gates.parentElement;

    expect(slot?.dataset["part"]).toBe("gates");
    expect(slot?.firstElementChild).toBe(gates);
    expect(slot?.children).toHaveLength(1);
    expect(partsOf(gates).strip?.querySelector("svg.gate-ring[data-ring=big]")).not.toBeNull();
    expect(gates.children).toHaveLength(5);
    // No state word and reason under the reactor: an item with a PR says its state through its gates.
    expect(slot?.previousElementSibling?.getAttribute("data-part")).toBe("counts");
    expect(gates.textContent).not.toMatch(/IN REVIEW|REVIEW ·/);
    // Nor in the Item panel: no state chip and reason there, as its gates say it.
    const panel = screen.getByRole("region", { name: "Feature" });
    expect(panel.parentElement?.dataset["part"]).toBe("tldr");
    expect(panel.querySelector(".panel-status")).toBeNull();
    expect(panel.textContent).not.toMatch(/IN REVIEW/);
  });

  test("draws no selected box under the reactor", async () => {
    mountApp({ fixture: SEED });
    const gates = await screen.findByTestId("gates-acme-demo-101");
    const column = screen.getByRole("region", { name: "Reactor" });

    expect(document.querySelector("[data-part=panel]")).toBeNull();
    // The PR view's slot is a plain box under the counts: it fits, so nothing scrolls (Ruling 2-R32).
    expect([...column.children].map((child) => (child as HTMLElement).dataset["testid"] ?? (child as HTMLElement).dataset["part"])).toEqual([
      "reactor",
      "counts",
      "gates",
    ]);
    expect(gates.parentElement?.parentElement).toBe(column);
    // The Item's panel sits in the Question column's panel slot, not under the reactor (Ruling 7c).
    const panel = screen.getByRole("region", { name: "Feature" });
    expect(panel.parentElement?.dataset["part"]).toBe("tldr");
    expect(screen.getByRole("region", { name: "Question" }).contains(panel)).toBe(true);
    expect(column.contains(panel)).toBe(false);
  });
});
