import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, test } from "vitest";
import { cdp, userEvent } from "vitest/browser";
import "../../index.css";
import type { CellState, CellSub, CellWord } from "../../model/cell";
import { atWindow, DESKTOP_WINDOW, PHONE_WINDOW } from "../test-support";
import { HexCell } from "./HexCell";
import { Pressable } from "./Pressable";

afterEach(cleanup);

const state = (word: CellWord, sub: CellSub | null = null, badge: "CP" | null = null): CellState => ({ word, sub, badge });

/** A cell of `cellState` with its hex, by test id `cell`. */
function cell(cellState: CellState, props: { selected?: boolean; arriving?: boolean } = {}, mark: string | null = null) {
  render(
    <HexCell state={cellState} {...props} data-testid="cell" style={{ "--x": "0px", "--y": "0px" }}>
      <Pressable variant="hex">
        <HexCell.Word>{cellState.word}</HexCell.Word>
        {mark === null ? null : <HexCell.Mark>{mark}</HexCell.Mark>}
      </Pressable>
    </HexCell>,
  );
  return screen.getByTestId("cell");
}

/** Which frame parts a cell draws. */
function partsOf(root: HTMLElement): string[] {
  return ["glow", "ring", "orbit", "hatch", "flash"].filter((part) => root.querySelector(`.cell-frame .cell-${part}`) !== null);
}

const GOLD = "rgb(242, 184, 75)";
const GOLD_TINT = "rgb(23, 19, 10)";
const CELL = "rgb(12, 28, 42)";
const CYAN = "rgb(79, 216, 255)";
const CYAN_DIM = "rgb(42, 143, 176)";
const MUTED = "rgb(143, 166, 186)";
const SLATE = "rgb(58, 82, 102)";
const RED = "rgb(255, 90, 102)";
const RED_TINT = "rgb(26, 13, 18)";
const SLATE_DEEP = "rgb(36, 56, 74)";
const FG = "rgb(220, 234, 245)";
const NONE = "rgba(0, 0, 0, 0)";
const FOCUS = "rgb(155, 232, 255)";
const FIELD = "rgb(5, 9, 15)";

// Board 0.1, one row per state: its class, its root's words, the frame parts it draws, then the hex's fill, the
// word's ink and the ring's stroke and width (Review Focus 1: a word and a shape for each, never a colour alone).
describe("each state of board 0.1", () => {
  test.each<[CellState, string, string[], string, string, string, string]>([
    [state("START?"), "cell-start", ["glow", "ring"], GOLD_TINT, GOLD, GOLD, "2.4px"],
    [state("QUESTION"), "cell-question", ["glow", "ring"], GOLD_TINT, GOLD, GOLD, "2.4px"],
    [state("PERMISSION"), "cell-permission", ["glow", "ring"], GOLD_TINT, GOLD, GOLD, "2.4px"],
    [state("PLAN"), "cell-plan", ["glow", "ring"], "rgb(26, 19, 48)", "rgb(195, 155, 255)", "rgb(195, 155, 255)", "2.4px"],
    // Ruling R20: a REPORT waits on the user, so its cell is "needs you" gold (its card stays board 5.6's cyan).
    [state("REPORT"), "cell-report", ["glow", "ring"], GOLD_TINT, GOLD, GOLD, "2.4px"],
    [state("DESIGN"), "cell-design", ["glow", "ring"], "rgb(26, 19, 48)", "rgb(195, 155, 255)", "rgb(195, 155, 255)", "2.4px"],
    [state("QA"), "cell-qa", ["glow", "ring"], "rgb(31, 16, 8)", "rgb(255, 140, 66)", "rgb(255, 140, 66)", "2.4px"],
    [state("MERGE?", "?"), "cell-merge", ["glow", "ring"], "rgb(12, 31, 22)", "rgb(91, 227, 154)", "rgb(91, 227, 154)", "2.4px"],
    [state("MACHINE DOWN"), "cell-down", ["ring"], RED_TINT, RED, "rgb(184, 67, 77)", "1.4px"],
    [state("BLOCKED"), "cell-blocked", ["ring", "flash"], RED_TINT, RED, RED, "2.4px"],
    [state("STARTING"), "cell-starting", ["ring"], CELL, CYAN, CYAN_DIM, "1.4px"],
    [state("WORKING", "BUILDING"), "cell-working", ["ring", "orbit"], CELL, CYAN, CYAN, "1.4px"],
    [state("PR · CI", null, "CP"), "cell-pr", [], CELL, CYAN, NONE, "0"],
    [state("ON OTHERS", "REVIEWER"), "cell-others", ["ring"], CELL, CYAN, CYAN_DIM, "1.4px"],
    [state("HELD", "NO FREE MACHINE"), "cell-held", ["ring"], CELL, MUTED, SLATE, "1.4px"],
    [state("TODO"), "cell-todo", [], CELL, MUTED, NONE, "0"],
    [state("MERGED"), "cell-merged", ["ring"], CELL, "rgb(127, 211, 165)", "color(srgb 0.356863 0.890196 0.603922 / 0.55)", "1.4px"],
    [state("SKIPPED"), "cell-skipped", [], CELL, MUTED, NONE, "0"],
  ])("%o", (cellState, name, parts, fill, ink, ring, width) => {
    const root = cell(cellState);
    expect(root.classList.contains(name)).toBe(true);
    expect([root.dataset["word"], root.dataset["sub"]]).toEqual([cellState.word, cellState.sub ?? undefined]);
    expect(partsOf(root)).toEqual(parts);
    expect(getComputedStyle(screen.getByRole("button")).backgroundColor).toBe(fill);
    expect(getComputedStyle(root.querySelector(".word")!).color).toBe(ink);
    const style = getComputedStyle(root);
    expect([style.getPropertyValue("--cell-ring-width").trim()]).toEqual([width]);
    const ringPart = root.querySelector(".cell-ring");
    if (ringPart) {
      expect(getComputedStyle(ringPart).stroke).toBe(ring);
    }
  });

  test("CHAINED, UMBRELLA, RESUME and UNKNOWN wear TODO's look (R9), each with its own word", () => {
    for (const word of ["CHAINED", "UMBRELLA", "RESUME", "UNKNOWN"] as const) {
      const root = cell(state(word));
      expect([root.className, root.dataset["word"], partsOf(root)], word).toEqual(["cell cell-todo", word, []]);
      cleanup();
    }
  });

  // Issue #102: a session alive that runs no turn only holds its place: IDLE in HELD's waiting look, no orbit.
  test("IDLE wears HELD's look, in the waiting group, with no orbit", () => {
    const root = cell(state("IDLE"));
    expect([root.className, root.dataset["word"], root.dataset["group"], partsOf(root)]).toEqual(["cell cell-held", "IDLE", "waits", ["ring"]]);
  });

  test("the root names the state's group of board 0.2", () => {
    expect(cell(state("START?")).dataset["group"]).toBe("needs-you");
    cleanup();
    expect(cell(state("ON OTHERS", "CI")).dataset["group"]).toBe("working");
    cleanup();
    expect(cell(state("SKIPPED")).dataset["group"]).toBe("none");
  });

  test("a PERMISSION ring and a MACHINE DOWN ring are dashed 6 4; the others are solid", () => {
    for (const [word, dash] of [
      ["PERMISSION", "6px, 4px"],
      ["MACHINE DOWN", "6px, 4px"],
      ["QUESTION", "none"],
    ] as const) {
      const root = cell(state(word));
      expect(getComputedStyle(root.querySelector(".cell-ring")!).strokeDasharray, word).toBe(dash);
      cleanup();
    }
  });

  test("the orbit is one round glint of a path 300 long", () => {
    const orbit = cell(state("WORKING", "BUILDING")).querySelector(".cell-orbit")!;
    expect(orbit.getAttribute("pathLength")).toBe("300");
    const style = getComputedStyle(orbit);
    expect([style.stroke, style.strokeWidth, style.strokeLinecap, style.strokeDasharray]).toEqual(["rgb(201, 243, 255)", "3px", "round", "38px, 262px"]);
  });

  // D6 (board 6.6): HELD · PAUSED wears the hatch; its state says so.
  test("a paused HELD cell adds the hatch; no other state does", () => {
    const held = cell(state("HELD", "PAUSED"));
    expect(partsOf(held)).toEqual(["ring", "hatch"]);
    expect(getComputedStyle(held.querySelector(".cell-hatch")!).opacity).toBe("0.55");
    expect(held.querySelector(".cell-hatch")?.getAttribute("fill")).toMatch(/^url\(#.+-hatch\)$/);
    cleanup();
    expect(partsOf(cell(state("HELD", "NO FREE MACHINE")))).toEqual(["ring"]);
    cleanup();
    expect(partsOf(cell(state("TODO")))).toEqual([]);
  });

  // Board 7.6 (Ruling I4): the folded hive's peek row: a small cell, 52 by 46, its number only in the state's ink, its
  // ring in the state's colour; it sits in a row, not at a slot.
  test("a_peek_cell_is_small_and_shows_its_number_in_its_states_ink", async () => {
    render(
      <HexCell state={state("PLAN")} size="peek" data-testid="peek">
        <Pressable variant="hex">
          <HexCell.Word>#102</HexCell.Word>
        </Pressable>
      </HexCell>,
    );
    const peek = screen.getByTestId("peek");
    await atWindow(PHONE_WINDOW, () => {
      const box = peek.getBoundingClientRect();
      expect([box.width, box.height, getComputedStyle(peek).position]).toEqual([52, 46, "relative"]);
      const hex = screen.getByRole("button").getBoundingClientRect();
      expect([hex.width, hex.height]).toEqual([52, 46]);
      expect(getComputedStyle(peek.querySelector(".word")!).color).toBe("rgb(195, 155, 255)");
      expect(partsOf(peek)).toEqual(["glow", "ring"]);
    });
  });

  // D4 (board 5.1): the batch mark is a small muted line under the number.
  test("each_cell_carries_its_batch_mark", () => {
    const marked = cell(state("WORKING", "BUILDING"), {}, "E40");
    const mark = marked.querySelector<HTMLElement>("[data-part=mark]")!;
    expect(mark.textContent).toBe("E40");
    const style = getComputedStyle(mark);
    expect([style.color, style.fontSize]).toEqual([MUTED, "12px"]);
    cleanup();
    expect(cell(state("TODO")).querySelector("[data-part=mark]")).toBeNull();
  });

  test("the frame lies over the hex, hidden from assistive tech, and takes no pointer", () => {
    const frame = cell(state("QUESTION")).querySelector(".cell-frame")!;
    expect([frame.getAttribute("viewBox"), frame.getAttribute("aria-hidden"), getComputedStyle(frame).pointerEvents]).toEqual(["0 0 150 130", "true", "none"]);
    expect(frame.querySelector(".cell-ring")?.getAttribute("points")).toBe("38.1,1 111.9,1 148.8,65 111.9,129 38.1,129 1.2,65");
    expect(frame.previousElementSibling).toBe(screen.getByRole("button"));
  });
});

describe("motion (board 0.1)", () => {
  test.each<[CellWord, string, string, string]>([
    ["START?", ".cell-ring", "state-ring", "2.4s"],
    ["QUESTION", ".cell-glow", "state-glow", "2.4s"],
    ["PLAN", ".cell-ring", "state-ring", "2.4s"],
    ["QA", ".cell-ring", "state-ring", "2.4s"],
    ["MERGE?", ".cell-ring", "state-ring", "2.4s"],
    ["PERMISSION", ".cell-ring", "state-ring", "1.2s"],
    ["PERMISSION", ".cell-glow", "state-glow", "1.2s"],
    ["WORKING", ".cell-orbit", "state-orbit", "6s"],
    ["STARTING", ".cell-ring", "state-fade", "3s"],
    ["ON OTHERS", ".cell-ring", "none", "0s"],
    ["HELD", ".cell-ring", "none", "0s"],
    ["MACHINE DOWN", ".cell-ring", "none", "0s"],
    ["BLOCKED", ".cell-flash", "none", "0s"],
  ])("%s's %s runs %s %s", (word, part, name, duration) => {
    const style = getComputedStyle(cell(state(word)).querySelector(part)!);
    expect([style.animationName, style.animationDuration]).toEqual([name, duration]);
  });

  test("arriving adds is-arriving only for BLOCKED and MERGED, which flash and sweep once", () => {
    const blocked = cell(state("BLOCKED"), { arriving: true });
    expect(blocked.classList.contains("is-arriving")).toBe(true);
    const flash = getComputedStyle(blocked.querySelector(".cell-flash")!);
    expect([flash.animationName, flash.animationDuration, flash.animationIterationCount]).toEqual(["state-flash", "0.6s", "1"]);
    cleanup();
    render(
      <HexCell state={state("MERGED")} arriving data-testid="cell">
        <Pressable variant="hex">
          <HexCell.Word>MERGED</HexCell.Word>
          <HexCell.Check />
        </Pressable>
      </HexCell>,
    );
    const sweep = getComputedStyle(screen.getByTestId("cell").querySelector(".cell-check path")!);
    expect([sweep.animationName, sweep.animationDuration, sweep.animationIterationCount]).toEqual(["state-sweep", "0.8s", "1"]);
    cleanup();
    expect(cell(state("WORKING", "BUILDING"), { arriving: true }).classList.contains("is-arriving")).toBe(false);
  });

  // Board 0.1's rule 4 and Review Focus 2: with reduced motion every loop and arrival stops, and the fill, the ring
  // and the word still say the state.
  test("with reduced motion nothing in a cell runs, the glow is gone and the check is drawn; the colours stay", async () => {
    render(
      <>
        {(["QUESTION", "PERMISSION", "WORKING", "STARTING", "BLOCKED", "MERGED"] as const).map((word) => (
          <HexCell key={word} state={state(word)} arriving data-testid={word}>
            <Pressable variant="hex">
              <HexCell.Word>{word}</HexCell.Word>
              {word === "MERGED" ? <HexCell.Check /> : null}
            </Pressable>
          </HexCell>
        ))}
      </>,
    );
    const session = cdp();
    await session.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: "reduce" }] });
    try {
      expect(matchMedia("(prefers-reduced-motion: reduce)").matches).toBe(true);
      for (const word of ["QUESTION", "PERMISSION", "WORKING", "STARTING", "BLOCKED", "MERGED"]) {
        const root = screen.getByTestId(word);
        for (const part of root.querySelectorAll(".cell-frame *, .cell-check path")) {
          expect(getComputedStyle(part).animationName, `${word} ${part.getAttribute("class") ?? part.tagName}`).toBe("none");
        }
      }
      expect(getComputedStyle(screen.getByTestId("QUESTION").querySelector(".cell-glow")!).opacity).toBe("0");
      expect(getComputedStyle(screen.getByTestId("QUESTION").querySelector(".cell-ring")!).stroke).toBe(GOLD);
      expect(getComputedStyle(screen.getByTestId("STARTING").querySelector(".cell-ring")!).opacity).toBe("1");
      expect(getComputedStyle(screen.getByTestId("MERGED").querySelector(".cell-check path")!).strokeDashoffset).toBe("0px");
      expect(getComputedStyle(screen.getByTestId("BLOCKED").querySelector(".word")!).color).toBe(RED);
    } finally {
      await session.send("Emulation.setEmulatedMedia", { features: [{ name: "prefers-reduced-motion", value: "no-preference" }] });
    }
  });
});

describe("selection, focus and the parts", () => {
  test("the selection draws its line and keeps the state's ring; an unselected cell draws none", () => {
    const root = cell(state("QUESTION"), { selected: true });
    expect(root.classList.contains("is-selected")).toBe(true);
    expect(getComputedStyle(root.querySelector(".cell-selection")!).stroke).toBe(FOCUS);
    expect(getComputedStyle(root.querySelector(".cell-ring")!).stroke).toBe(GOLD);
    // The outline outside the ring is focus's and a press's, not the selection's.
    expect(getComputedStyle(root.querySelector(".cell-outline")!).stroke).toBe(NONE);
    // It rises over its neighbours, a hovered or pressed one (2) too, whose hex would cover its line on their edge.
    expect(getComputedStyle(root).zIndex).toBe("3");
    cleanup();
    const plain = cell(state("QUESTION"));
    expect([plain.querySelector(".cell-selection"), getComputedStyle(plain).zIndex]).toEqual([null, "auto"]);
  });

  test("a focused cell wears the focus outline, also under a resting mouse", async () => {
    const root = cell(state("TODO"));
    const button = screen.getByRole("button");
    await userEvent.hover(button);
    await userEvent.tab();
    expect(document.activeElement).toBe(button);
    await expect.poll(() => getComputedStyle(root.querySelector(".cell-outline")!).stroke).toBe("rgb(155, 232, 255)");
    expect(getComputedStyle(root.querySelector(".cell-outline")!).strokeWidth).toBe("2px");
    expect(getComputedStyle(root).zIndex).not.toBe("auto");
  });

  test("the badge renders CP; the sub-word is muted, a lone ? in the state's ink; SKIPPED's word is struck", () => {
    render(
      <HexCell state={state("MERGE?", "?")} data-testid="cell">
        <Pressable variant="hex">
          <HexCell.Word>MERGE?</HexCell.Word>
          <HexCell.Sub tone="ink">?</HexCell.Sub>
          <HexCell.Sub tone="muted">BUILDING</HexCell.Sub>
          <HexCell.Badge>CP</HexCell.Badge>
        </Pressable>
      </HexCell>,
    );
    expect(screen.getByText("CP").textContent).toBe("CP");
    expect(getComputedStyle(screen.getByText("CP")).borderTopColor).toBe(MUTED);
    expect(getComputedStyle(screen.getByText("?")).color).toBe("rgb(91, 227, 154)");
    expect(getComputedStyle(screen.getByText("BUILDING")).color).toBe(MUTED);
    cleanup();
    render(
      <HexCell state={state("SKIPPED")}>
        <Pressable variant="hex">
          <HexCell.Word struck>SKIPPED</HexCell.Word>
        </Pressable>
      </HexCell>,
    );
    const struck = getComputedStyle(screen.getByText("SKIPPED"));
    expect([struck.textDecorationLine, struck.textDecorationColor]).toEqual(["line-through", MUTED]);
  });
});

/*
 * Issue #34: a selected cell shows as clearly as a hovered one. It takes the hover's lift (the glow around the cell and
 * the accent in its fill), on a phone too, and a 3px line outside its ring on a keyline of the hive's colour, wider than
 * any ring (2.4px at most) and than focus's and a press's 2px outline, so the selection, the state and the focus all
 * show at once.
 */
describe("the selected look (issue #34)", () => {
  /** Two cells side by side: `rest` and `chosen` (selected), each of `word`, by test id. */
  function pair(word: CellWord = "QUESTION") {
    render(
      <>
        <HexCell state={state(word)} data-testid="rest" style={{ "--x": "0px", "--y": "0px" }}>
          <Pressable variant="hex">REST</Pressable>
        </HexCell>
        <HexCell state={state(word)} selected data-testid="chosen" style={{ "--x": "300px", "--y": "0px" }}>
          <Pressable variant="hex">CHOSEN</Pressable>
        </HexCell>
      </>,
    );
    return { rest: screen.getByTestId("rest"), chosen: screen.getByTestId("chosen") };
  }

  /** What the lift changes: the cell's filter and its hex's fill. */
  const liftOf = (root: HTMLElement) => ({ filter: getComputedStyle(root).filter, fill: getComputedStyle(root.querySelector(".hx")!).backgroundColor });

  test("a selected cell wears the hover's lift, glow and fill, with nothing under the pointer (desktop)", async () => {
    await atWindow(DESKTOP_WINDOW, async () => {
      const { rest, chosen } = pair();
      const selected = liftOf(chosen);
      expect(selected.filter).toMatch(/^drop-shadow\(.* 10px\)$/);
      expect(selected.fill).not.toBe(liftOf(rest).fill);
      // The other cell, hovered, comes to the same look once its fade (160ms) ends.
      await userEvent.hover(rest.querySelector(".hx")!);
      await expect.poll(() => liftOf(rest)).toEqual(selected);
      await userEvent.unhover(rest.querySelector(".hx")!);
    });
  });

  // A phone's touch screen has no hover; `e2e/phone.spec.ts` selects a cell there (`(hover: none)`), as CDP's touch
  // emulation cannot be undone within this page. Here: the phone's layout keeps the desktop's lift and line.
  test("at a phone's size a selected cell keeps the same lift and line", async () => {
    let desktop: ReturnType<typeof liftOf> | null = null;
    await atWindow(DESKTOP_WINDOW, () => {
      desktop = liftOf(pair().chosen);
      cleanup();
    });
    await atWindow(PHONE_WINDOW, async () => {
      const { rest, chosen } = pair();
      await expect.poll(() => liftOf(chosen)).toEqual(desktop);
      expect(liftOf(chosen)).not.toEqual(liftOf(rest));
      const line = getComputedStyle(chosen.querySelector(".cell-selection")!);
      expect([line.stroke, line.strokeWidth]).toEqual([FOCUS, "3px"]);
    });
  });

  test("no rule of the selected look waits for (hover: hover), so a touch screen shows it", () => {
    /** Each style rule of `rules` that names `.is-selected`, with the media conditions it sits in. */
    function selectedRules(rules: CSSRuleList, media: string[] = []): { selector: string; media: string[] }[] {
      return [...rules].flatMap((rule) => {
        if (rule instanceof CSSMediaRule) return selectedRules(rule.cssRules, [...media, rule.conditionText]);
        if (rule instanceof CSSGroupingRule) return selectedRules(rule.cssRules, media);
        if (rule instanceof CSSStyleRule) {
          const own = rule.selectorText.includes("is-selected") ? [{ selector: rule.selectorText, media }] : [];
          return [...own, ...selectedRules(rule.cssRules, media)];
        }
        return [];
      });
    }
    const rules = [...document.styleSheets].flatMap((sheet) => selectedRules(sheet.cssRules));
    expect(rules.map(({ selector }) => selector)).toEqual(expect.arrayContaining([".cell.is-selected", ".cell.is-selected:not(.add-tile) .hx"]));
    expect(rules.filter(({ media }) => media.some((condition) => condition.includes("hover")))).toEqual([]);
  });

  test("the line is 3px, wider than the widest ring, on a keyline that clears the cell's own ring (desktop and phone)", async () => {
    for (const size of [DESKTOP_WINDOW, PHONE_WINDOW]) {
      await atWindow(size, async () => {
        for (const word of ["BLOCKED", "QUESTION", "MERGE?", "WORKING"] as const) {
          const root = cell(state(word), { selected: true });
          const line = root.querySelector<SVGPolygonElement>(".cell-selection")!;
          const keyline = root.querySelector<SVGPolygonElement>(".cell-selection-keyline")!;
          const ring = root.querySelector<SVGPolygonElement>(".cell-ring")!;
          const [lineWidth, keyWidth, ringWidth] = [line, keyline, ring].map((part) => parseFloat(getComputedStyle(part).strokeWidth));
          expect([lineWidth, getComputedStyle(keyline).stroke], word).toEqual([3, FIELD]);
          expect(lineWidth, word).toBeGreaterThan(ringWidth!);
          // The keyline lies under the line with at least 1px on each side.
          expect(keyWidth! - lineWidth!, word).toBeGreaterThanOrEqual(2);
          expect(getComputedStyle(keyline).transform, word).toBe(getComputedStyle(line).transform);
          // Every polygon takes the frame's points (the edges 64 units from the centre); the pair is scaled out, so the
          // keyline's inner edge lies `64·(scale − 1)` units, less both half widths, outside the ring's outer edge.
          const scale = new DOMMatrixReadOnly(getComputedStyle(line).transform).a;
          const unit = root.querySelector(".cell-frame")!.getBoundingClientRect().height / 130;
          const clear = 64 * (scale - 1) * unit - keyWidth! / 2 - ringWidth! / 2;
          expect(clear, `${word} at ${size.join("x")}: from the ring's outer edge to the keyline, in px`).toBeGreaterThanOrEqual(0);
          cleanup();
        }
      });
    }
  });

  test("hover on another cell lifts it but draws no line: the selection stays told apart", async () => {
    await atWindow(DESKTOP_WINDOW, async () => {
      const { rest, chosen } = pair("TODO");
      await userEvent.hover(rest.querySelector(".hx")!);
      await expect.poll(() => getComputedStyle(rest).filter).toContain("drop-shadow");
      expect(rest.querySelector(".cell-selection")).toBeNull();
      expect(getComputedStyle(rest.querySelector(".cell-outline")!).stroke).toBe(NONE);
      expect(getComputedStyle(chosen.querySelector(".cell-selection")!).strokeWidth).toBe("3px");
      await userEvent.unhover(rest.querySelector(".hx")!);
    });
  });

  test("focus keeps its 2px outline, inside the selection's 3px line, and the ring stays", async () => {
    const root = cell(state("BLOCKED"), { selected: true });
    await userEvent.tab();
    expect(document.activeElement).toBe(screen.getByRole("button"));
    await expect.poll(() => getComputedStyle(root.querySelector(".cell-outline")!).strokeWidth).toBe("2px");
    const line = getComputedStyle(root.querySelector(".cell-selection")!);
    expect([line.stroke, line.strokeWidth, getComputedStyle(root.querySelector(".cell-ring")!).stroke]).toEqual([FOCUS, "3px", RED]);
    const scaleOf = (part: string) => new DOMMatrixReadOnly(getComputedStyle(root.querySelector(part)!).transform).a;
    expect(scaleOf(".cell-outline")).toBeLessThan(scaleOf(".cell-selection"));
  });

  test("a selected request cell wears the same look, pending or rejected", async () => {
    render(
      <>
        <HexCell kind="request" rejected={false} selected data-testid="pending" style={{ "--x": "0px", "--y": "0px" }}>
          <Pressable variant="hex">PENDING</Pressable>
        </HexCell>
        <HexCell kind="request" rejected selected data-testid="rejected" style={{ "--x": "300px", "--y": "0px" }}>
          <Pressable variant="hex">REJECTED</Pressable>
        </HexCell>
      </>,
    );
    for (const id of ["pending", "rejected"]) {
      const root = screen.getByTestId(id);
      const line = getComputedStyle(root.querySelector(".cell-selection")!);
      expect([line.stroke, line.strokeWidth], id).toEqual([FOCUS, "3px"]);
      await expect.poll(() => getComputedStyle(root).filter, { message: id }).toContain("drop-shadow");
    }
  });
});

describe("the other kinds", () => {
  test("each axis puts its one class on the cell", () => {
    render(
      <HexCell state={state("TODO")} shown="wide" flipping fold="merged-fold" selected data-testid="cell">
        <Pressable variant="hex">TODO</Pressable>
      </HexCell>,
    );
    expect([...screen.getByTestId("cell").classList]).toEqual(["cell", "cell-todo", "is-selected", "max-wide:hidden", "flip", "in-fold-merged"]);
  });

  // Issue #45: a cell on a territory's ground is drawn smaller in its tile, so the ground shows round it.
  test("a cell on a territory's ground sits smaller in its tile", async () => {
    await atWindow(PHONE_WINDOW, () => {
      render(
        <HexCell state={state("QUESTION")} ground="territory" data-testid="child" style={{ "--px": "0px", "--py": "0px" }}>
          <Pressable variant="hex">ASK</Pressable>
        </HexCell>,
      );
      expect(getComputedStyle(screen.getByTestId("child")).scale).toBe("0.92");
    });
  });

  // Issue #63, board P5-Flower: the epic is a cell at the heart of its children, on their ground.
  test("an epic cell: the territory's ground for its fill, its edge as its ring and an inner ring, on the ground; selectable; it never moves", async () => {
    await atWindow(DESKTOP_WINDOW, () => {
      render(
        <HexCell kind="epic" selected data-testid="epic" style={{ "--x": "113px", "--y": "195px" }}>
          <Pressable variant="hex" selected>
            <HexCell.Word>EPIC · #40</HexCell.Word>
            <HexCell.Title>Sandbox the visualization of the whole hive at once</HexCell.Title>
            <HexCell.Sub tone="muted">0/2 CLOSED</HexCell.Sub>
          </Pressable>
        </HexCell>,
      );
      const epic = screen.getByTestId("epic");
      expect([...epic.classList]).toEqual(["cell", "cell-epic", "is-selected", "on-ground"]);
      expect(epic.dataset.word).toBeUndefined();
      expect(getComputedStyle(epic).scale).toBe("0.92");
      const ring = getComputedStyle(epic.querySelector(".cell-frame .cell-ring")!);
      expect([ring.stroke, ring.strokeWidth]).toEqual([MUTED, "2px"]);
      const inner = epic.querySelector(".cell-frame .cell-epic-ring")!;
      expect(inner.getAttribute("points")).toBe("45,13 105,13 135,65 105,117 45,117 15,65");
      expect([getComputedStyle(inner).stroke, getComputedStyle(inner).strokeWidth]).toEqual([MUTED, "1.2px"]);
      expect(epic.querySelector(".cell-frame .cell-selection")).not.toBeNull();
      // The word in the body's ink, the title cut to two lines, the count muted.
      expect(getComputedStyle(screen.getByText("EPIC · #40")).color).toBe(FG);
      const title = screen.getByText(/^Sandbox/);
      expect(getComputedStyle(title).webkitLineClamp).toBe("2");
      expect(title.getBoundingClientRect().height).toBeLessThanOrEqual(2 * 16 + 1);
      expect(getComputedStyle(screen.getByText("0/2 CLOSED")).color).toBe(MUTED);
      expect(epic.querySelectorAll(".cell-glow, .cell-orbit, .cell-flash")).toHaveLength(0);
      expect(epic.getAnimations({ subtree: true })).toHaveLength(0);
    });
  });

  test("an epic cell's fill is the territory's ground", async () => {
    await atWindow(DESKTOP_WINDOW, () => {
      render(
        <HexCell kind="epic" data-testid="epic" style={{ "--x": "0px", "--y": "0px" }}>
          <Pressable variant="hex">EPIC</Pressable>
        </HexCell>,
      );
      expect(getComputedStyle(screen.getByTestId("epic").querySelector(".hx")!).backgroundColor).toBe(SLATE_DEEP);
      expect(screen.getByTestId("epic").classList.contains("is-selected")).toBe(false);
    });
  });

  test("a rejected request wears BLOCKED's look, a pending one TODO's; neither names a word", () => {
    render(
      <>
        <HexCell kind="request" rejected data-testid="rejected">
          <Pressable variant="hex">REJECTED</Pressable>
        </HexCell>
        <HexCell kind="request" rejected={false} data-testid="pending">
          <Pressable variant="hex">PENDING</Pressable>
        </HexCell>
      </>,
    );
    expect([screen.getByTestId("rejected").className, partsOf(screen.getByTestId("rejected"))]).toEqual(["cell is-request cell-blocked", ["ring"]]);
    expect([screen.getByTestId("pending").className, partsOf(screen.getByTestId("pending"))]).toEqual(["cell is-request cell-todo", []]);
    expect(screen.getByTestId("rejected").dataset["word"]).toBeUndefined();
  });

  test("the add tile has no state, no frame and no word on its root", () => {
    render(
      <HexCell kind="add" data-testid="cell">
        <span />
      </HexCell>,
    );
    const root = screen.getByTestId("cell");
    expect([...root.classList]).toEqual(["cell", "add-tile"]);
    expect([root.dataset["word"], root.querySelector(".cell-frame")]).toEqual([undefined, null]);
  });
});

// D3 (P2 Task 15, page "P2 look decisions" L3 B): a phone cell shows word, sub-word, number; the sub-word one size
// smaller than the phone's word; a long sub-word its short form (R21). A desktop cell keeps the whole sub-word.
describe("the sub-word on a phone (D3)", () => {
  function withSub(sub: CellSub) {
    render(
      <HexCell state={state("HELD", sub)} data-testid="cell" style={{ "--x": "0px", "--y": "0px" }}>
        <Pressable variant="hex">
          <HexCell.Word>HELD</HexCell.Word>
          <HexCell.Sub tone="muted">{sub}</HexCell.Sub>
        </Pressable>
      </HexCell>,
    );
    return screen.getByRole("button");
  }

  test("a_phone_cell_shows_its_sub_word_smaller", async () => {
    const hex = withSub("CHECKS");
    await atWindow(PHONE_WINDOW, () => {
      const [word, sub] = [hex.querySelector<HTMLElement>(".word")!, hex.querySelector<HTMLElement>("[data-part=sub]")!];
      expect(hex.innerText.split("\n")).toEqual(["HELD", "CHECKS"]);
      expect(getComputedStyle(sub).fontSize).toBe("12px");
      expect(parseFloat(getComputedStyle(word).fontSize)).toBeGreaterThan(parseFloat(getComputedStyle(sub).fontSize));
      expect(getComputedStyle(sub).color).toBe(MUTED);
    });
  });

  test("a_long_sub_word_shows_its_short_form_on_a_phone", async () => {
    const hex = withSub("NO FREE MACHINE");
    await atWindow(PHONE_WINDOW, () => {
      expect(hex.innerText).toBe("HELD\nNO MACHINE");
    });
    await atWindow(DESKTOP_WINDOW, () => {
      expect(hex.innerText).toBe("HELD\nNO FREE MACHINE");
    });
  });
});

// P3 Task 17 (board 5.16): a held Item's small cell in Limits and usage, a picture with its state and number, no control.
test("a cell's face is a named picture, not a control", () => {
  render(
    <HexCell state={{ word: "HELD", sub: null, badge: null }} size="peek">
      <HexCell.Face aria-label="HELD cell #31">
        <HexCell.Word>HELD</HexCell.Word>
        <span>#31</span>
      </HexCell.Face>
    </HexCell>,
  );
  const face = screen.getByRole("img", { name: "HELD cell #31" });
  expect(face.className).toContain("hx");
  expect(screen.queryByRole("button")).toBeNull();
  expect(face.closest(".cell")?.getAttribute("data-word")).toBe("HELD");
});
