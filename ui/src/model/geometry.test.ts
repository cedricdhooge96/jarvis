import { describe, expect, test } from "vitest";
import type { CellWord } from "./cell";
import {
  customProperties,
  GATE_RINGS,
  gateArcPaths,
  DESKTOP_HIVE,
  groundEdge,
  hexPoints,
  hivePositions,
  hiveLayout,
  hiveWidth,
  reactorArcs,
  ringDash,
  usageDash,
  type HiveLayout,
} from "./geometry";

/*
 * The desktop values below were captured from the page before the app, not computed here (the `last-skill`
 * tag holds it): its seed page with `now=2026-10-30T10:00:00Z` (the data `fixtures/working.json`
 * is built from), served with `python3 -m http.server` from the repo root and read in Playwright
 * Chromium at 1440x900 on 2026-10-30. Each value is the cell's, the field's, the hive's or the
 * circle's `style` as the page wrote it. The phone's are the reflow's (Remote Part B Task 8): a
 * phone is a client of its own now, so every Item outside a fold has a cell, and a fold opens.
 */

/** The working hive in order: 1 add tile, 2 requests, 12 Items by actionability. */
const WORKING_WORDS: CellWord[] = [
  "PERMISSION", // acme-demo-101
  "QA", // acme-demo-105: its one open Question is a QA plan (improvements item 1)
  "BLOCKED", // acme-demo-104
  "PR · CI", // acme-demo-106
  "PR · CI", // acme-demo-107
  "PR · CI", // acme-demo-110
  "TODO", // acme-demo-102
  "BLOCKED", // acme-demo-111
  "SKIPPED", // acme-demo-109
  "MERGED", // acme-demo-103
  "MERGED", // acme-demo-108
  "MERGED", // acme-demo-112
];

/** `[data-testid] -> style` of every `.cell` in the `.hive-field`, in DOM order, both folds shut. */
const CAPTURED_CELLS: Record<string, Record<string, string>> = {
  "hex-add": { "--x": "0px", "--y": "0px", "--px": "0px", "--py": "0px" },
  "request-1": { "--x": "113px", "--y": "65px", "--px": "84px", "--py": "48px" },
  "request-2": { "--x": "226px", "--y": "0px", "--px": "168px", "--py": "0px" },
  "hex-acme-demo-101": { "--x": "0px", "--y": "130px", "--px": "0px", "--py": "97px" },
  "hex-acme-demo-105": { "--x": "113px", "--y": "195px", "--px": "84px", "--py": "145px" },
  "hex-acme-demo-104": { "--x": "226px", "--y": "130px", "--px": "168px", "--py": "97px" },
  "hex-acme-demo-106": { "--x": "0px", "--y": "260px", "--px": "0px", "--py": "194px" },
  "hex-acme-demo-107": { "--x": "113px", "--y": "325px", "--px": "84px", "--py": "242px" },
  "hex-acme-demo-110": { "--x": "226px", "--y": "260px", "--px": "168px", "--py": "194px" },
  "hex-acme-demo-102": { "--x": "0px", "--y": "390px" },
  "hex-acme-demo-111": { "--x": "113px", "--y": "455px", "--px": "0px", "--py": "291px" },
  "hex-acme-demo-109": { "--x": "226px", "--y": "390px", "--px": "84px", "--py": "339px" },
  "hex-acme-demo-103": { "--x": "0px", "--y": "520px" },
  "hex-acme-demo-108": { "--x": "113px", "--y": "585px" },
  "hex-acme-demo-112": { "--x": "226px", "--y": "520px" },
  "hex-fold-todo": { "--px": "168px", "--py": "291px" },
  "hex-fold-merged": { "--px": "0px", "--py": "388px" },
};

function cellProperties(layout: HiveLayout): Record<string, string>[] {
  return [
    customProperties({ kind: "cell", ...layout.add }),
    ...layout.requests.map((slots) => customProperties({ kind: "cell", ...slots })),
    ...layout.cells.map((slots) => customProperties({ kind: "cell", ...slots })),
    ...layout.folds.map(({ phoneSlot }) => customProperties({ kind: "cell", position: null, phoneSlot })),
  ];
}

/** The phone slot of each cell in DOM order, `-` for a cell the phone leaves in a fold. */
function phoneSlots(layout: HiveLayout): string[] {
  return cellProperties(layout).map((properties) => (properties["--px"] === undefined ? "-" : `${properties["--px"]} ${properties["--py"]}`));
}

describe("hive geometry of the working fixture, at the captured values", () => {
  const layout = hiveLayout(WORKING_WORDS, 2, 3);

  test("every cell, request, add tile and phone fold has its slot properties", () => {
    expect(cellProperties(layout)).toEqual(Object.values(CAPTURED_CELLS));
  });

  test("the phone folds count the TODO and MERGED cells", () => {
    expect(layout.folds.map(({ word, count }) => [word, count])).toEqual([
      ["TODO", 1],
      ["MERGED", 3],
    ]);
  });

  test("the field has its height and phone size", () => {
    expect(customProperties({ kind: "field", layout })).toEqual({
      "--field-height": "715px",
      "--phone-width": "280px",
      "--phone-height": "485px",
    });
  });

  test("at 1440 the hive is 376px wide: three columns, the field's own width", () => {
    expect(customProperties({ kind: "hive", columns: 3 })).toEqual({ "--hive-width": "376px" });
  });

  test("at 390 (narrow) the hive sets no width", () => {
    expect(customProperties({ kind: "hive", columns: null })).toEqual({});
  });

  test("the default column count is three, with every fold shut", () => {
    expect(hiveLayout(WORKING_WORDS, 2)).toEqual(layout);
    expect(hiveLayout(WORKING_WORDS, 2, 3, new Set())).toEqual(layout);
  });

  test("hivePositions and hiveWidth", () => {
    expect(hivePositions(4, 3)).toEqual([
      { column: 0, row: 0 },
      { column: 1, row: 0 },
      { column: 2, row: 0 },
      { column: 0, row: 1 },
    ]);
    expect(hiveWidth(4)).toBe(489);
  });

  test("an empty hive is the add tile alone", () => {
    const empty = hiveLayout([], 0);
    expect(customProperties({ kind: "field", layout: empty })).toEqual({
      "--field-height": "130px",
      "--phone-width": "112px",
      "--phone-height": "97px",
    });
    expect(empty.folds).toEqual([]);
  });
});

describe("the board's reflow on a 390 px phone", () => {
  /** What a 390 px phone leaves the hive between its two 16 px gutters. */
  const PHONE_COLUMN = 390 - 2 * 16;

  test("every request and every Item outside a fold has a cell: no Item is out of a finger's reach", () => {
    const many: CellWord[] = [...WORKING_WORDS, ...Array<CellWord>(20).fill("PR · CI")];
    const layout = hiveLayout(many, 5, 3);
    expect(layout.requests.every(({ phoneSlot }) => phoneSlot !== null)).toBe(true);
    many.forEach((word, index) => {
      const shown = layout.cells[index]?.phoneSlot !== null;
      expect(shown, `${word} #${index}`).toBe(word !== "TODO" && word !== "MERGED");
    });
  });

  test("the phone's three columns fit inside its gutters, however many cells", () => {
    const layout = hiveLayout([...WORKING_WORDS, ...Array<CellWord>(30).fill("BLOCKED")], 4, 3);
    const width = Number.parseInt(customProperties({ kind: "field", layout })["--phone-width"] ?? "", 10);
    expect(width).toBe(280);
    expect(width).toBeLessThanOrEqual(PHONE_COLUMN);
  });

  test("an open fold puts its cells right after it, and the folds after it move on", () => {
    const layout = hiveLayout(WORKING_WORDS, 2, 3, new Set(["TODO"]));
    expect(layout.folds.map(({ word, phoneSlot }) => [word, phoneSlot])).toEqual([
      ["TODO", { x: 168, y: 291 }],
      ["MERGED", { x: 84, y: 436 }],
    ]);
    expect(layout.cells[WORKING_WORDS.indexOf("TODO")]?.phoneSlot).toEqual({ x: 0, y: 388 });
    expect(phoneSlots(layout).filter((slot) => slot === "-")).toHaveLength(3);
    // The page's order on a phone: the Items outside a fold, then each fold, the open one's cells after it.
    expect(layout.phoneOrder).toEqual([0, 1, 2, 3, 4, 5, 7, 8, "TODO", 6, "MERGED"]);
    expect(customProperties({ kind: "field", layout })["--phone-height"]).toBe("533px");
  });

  test("an open MERGED fold shows its three cells after it, in their order", () => {
    const layout = hiveLayout(WORKING_WORDS, 2, 3, new Set(["MERGED"]));
    const merged = WORKING_WORDS.flatMap((word, index) => (word === "MERGED" ? [layout.cells[index]?.phoneSlot] : []));
    expect(layout.folds.map(({ word, phoneSlot }) => [word, phoneSlot])).toEqual([
      ["TODO", { x: 168, y: 291 }],
      ["MERGED", { x: 0, y: 388 }],
    ]);
    expect(merged).toEqual([
      { x: 84, y: 436 },
      { x: 168, y: 388 },
      { x: 0, y: 485 },
    ]);
    expect(layout.cells[WORKING_WORDS.indexOf("TODO")]?.phoneSlot).toBeNull();
  });
});

describe("an umbrella's territory (issue #45, design U1)", () => {
  /** The canvas's Main artboard: the E40 territory's six children first, then I12's three cells and a loose one. */
  const CANVAS: CellWord[] = ["QUESTION", "WORKING", "PR · CI", "BLOCKED", "MERGED", "MERGED", "WORKING", "TODO", "TODO", "MERGED"];
  const E40 = { key: "epic:acme-web-40", first: 0, count: 6 } as const;

  test("the tab takes a band over the territory's first row, as the artboard draws it: every cell of that row moves down", () => {
    const layout = hiveLayout(CANVAS, 0, 3, new Set(), [E40]);
    expect(layout.add.position).toEqual({ x: 0, y: 40 });
    expect(layout.cells.slice(0, 6).map(({ position }) => position)).toEqual([
      { x: 113, y: 105 },
      { x: 226, y: 40 },
      { x: 0, y: 170 },
      { x: 113, y: 235 },
      { x: 226, y: 170 },
      { x: 0, y: 300 },
    ]);
    const [territory] = layout.territories;
    // Over the first row's cells of the territory, from its first cell's left to its row's last one's right.
    expect(territory?.tab).toEqual({ x: 121, y: 5, width: 251 });
    expect(territory?.ground).toEqual(layout.cells.slice(0, 6).map(({ position }) => position));
    expect(customProperties({ kind: "field", layout })["--field-height"]).toBe(`${4 * 130 + 40 + 65}px`);
  });

  test("a territory that begins lower clears the cells above its tab, and every later row moves down with it", () => {
    const words: CellWord[] = ["WORKING", "WORKING", "TODO", "TODO", "QUESTION", "TODO", "MERGED"];
    const plain = hiveLayout(words, 0, 3);
    const layout = hiveLayout(words, 0, 3, new Set(), [{ key: "epic:acme-demo-40", first: 4, count: 3 }]);
    const [territory] = layout.territories;
    const tab = territory!.tab;
    // The rows above the band stay; the hex above the tab (column 1, row 0) hangs to y 195 at its middle, 180 under the tab.
    expect(layout.cells.slice(0, 2).map(({ position }) => position)).toEqual(plain.cells.slice(0, 2).map(({ position }) => position));
    expect(tab.x).toBe(234);
    expect(tab.y).toBeGreaterThanOrEqual(181 + 5);
    const shift = layout.cells[4]!.position.y - plain.cells[4]!.position.y;
    expect(tab.y + 30 + 5).toBeLessThanOrEqual(layout.cells[4]!.position.y);
    // The band's row moves whole (the cells before the territory in it too), and every row after it.
    for (const index of [2, 3, 4, 5, 6]) {
      expect(layout.cells[index]!.position.y - plain.cells[index]!.position.y, `cell ${index}`).toBe(shift);
    }
  });

  test("a territory never begins in a row another territory holds a cell of: its ground stays one piece", () => {
    const words: CellWord[] = ["QUESTION", "TODO", "BLOCKED", "TODO"];
    const layout = hiveLayout(words, 0, 3, new Set(), [
      { key: "epic:acme-demo-40", first: 0, count: 2 },
      { key: "epic:acme-demo-50", first: 2, count: 2 },
    ]);
    // The first holds slots 1 and 2 (row 0); the second starts row 1 at column 0, its slot 3 left empty.
    expect(layout.cells.map(({ position }) => position.x)).toEqual([113, 226, 0, 113]);
    expect(layout.territories[1]!.ground[0]!.y).toBeGreaterThan(layout.territories[0]!.ground[1]!.y);
  });

  test("on a phone the territory is a fold, open: its epic cell, then its children on the same ground, never in TODO or MERGED folds", () => {
    const open = hiveLayout(CANVAS, 0, 3, new Set(["epic:acme-web-40"]), [E40]);
    expect(open.phoneOrder).toEqual(["epic:acme-web-40", 0, 1, 2, 3, 4, 5, 6, "TODO", "MERGED"]);
    expect(open.folds.map(({ word, count }) => [word, count])).toEqual([
      ["TODO", 2],
      ["MERGED", 1],
    ]);
    const [territory] = open.territories;
    expect(territory?.phoneSlot).toEqual({ x: 84, y: 48 });
    expect(territory?.phoneGround).toEqual([territory?.phoneSlot, ...open.cells.slice(0, 6).map(({ phoneSlot }) => phoneSlot)]);
  });

  test("shut, the phone shows the epic cell alone, its children hidden", () => {
    const shut = hiveLayout(CANVAS, 0, 3, new Set(), [E40]);
    expect(shut.phoneOrder).toEqual(["epic:acme-web-40", 6, "TODO", "MERGED"]);
    expect(shut.cells.slice(0, 6).every(({ phoneSlot }) => phoneSlot === null)).toBe(true);
    expect(shut.territories[0]?.phoneGround).toEqual([{ x: 84, y: 48 }]);
  });

  test("the ground's edge runs only where the territory meets the outside: no line between two of its cells", () => {
    const one = groundEdge([{ x: 0, y: 0 }], DESKTOP_HIVE);
    expect(one.split("M")).toHaveLength(7);
    // Two cells one above the other share their middle edge, which draws no line.
    const two = groundEdge([{ x: 0, y: 0 }, { x: 0, y: 130 }], DESKTOP_HIVE);
    expect(two.split("M")).toHaveLength(11);
    expect(two).not.toContain("M37.5 130 L112.5 130");
    expect(hexPoints({ x: 0, y: 0 }, DESKTOP_HIVE)).toBe("37.5,0 112.5,0 150,65 112.5,130 37.5,130 0,65");
  });
});

describe("ring geometry of the working fixture, at the captured values", () => {
  // 3 need you · 3 working · 2 waiting · 1 blocked · 2 done
  const groups = { "needs-you": 3, working: 3, waits: 2, problem: 1, done: 2 };

  test("the five group arcs have their dash and offset, needs you first, clockwise from the top", () => {
    expect(reactorArcs(groups)).toEqual([
      { group: "needs-you", dash: { dasharray: "356.7 2000", dashoffset: "0.0" } },
      { group: "working", dash: { dasharray: "356.7 2000", dashoffset: "-366.7" } },
      { group: "waits", dash: { dasharray: "234.5 2000", dashoffset: "-733.4" } },
      { group: "problem", dash: { dasharray: "112.2 2000", dashoffset: "-977.9" } },
      { group: "done", dash: { dasharray: "234.5 2000", dashoffset: "-1100.1" } },
    ]);
  });

  test("a group of zero draws no arc", () => {
    expect(reactorArcs({ ...groups, waits: 0, problem: 0 }).map(({ group }) => group)).toEqual(["needs-you", "working", "done"]);
    expect(reactorArcs({ "needs-you": 0, working: 0, waits: 0, problem: 0, done: 0 })).toEqual([]);
  });

  test("the two usage rings have their dash (5h at 64%, 7d at 38%)", () => {
    expect(usageDash("5h", 64).dasharray).toBe("894.7 2000");
    expect(usageDash("7d", 38).dasharray).toBe("540.8 2000");
  });

  test("an empty ring draws nothing", () => {
    expect(reactorArcs({ "needs-you": 0, working: 0, waits: 0, problem: 0, done: 0 })).toEqual([]);
    expect(usageDash("5h", 0)).toEqual({ dasharray: "0 2000", dashoffset: "0.0" });
  });

  test("ringDash draws a fraction of the circle of that radius", () => {
    expect(ringDash(0.5, 100)).toEqual({ dasharray: "314.2 2000", dashoffset: "0.0" });
    expect(ringDash(0, 100)).toEqual({ dasharray: "0 2000", dashoffset: "0.0" });
  });
});

describe("gate ring geometry", () => {
  test("the mini ring draws four 82° arcs clockwise from the top, 8° apart", () => {
    expect(GATE_RINGS.mini).toEqual({ size: 30, radius: 11, stroke: 3 });
    expect(gateArcPaths(GATE_RINGS.mini)).toEqual([
      "M15.77 4.03 A11 11 0 0 1 25.97 14.23",
      "M25.97 15.77 A11 11 0 0 1 15.77 25.97",
      "M14.23 25.97 A11 11 0 0 1 4.03 15.77",
      "M4.03 14.23 A11 11 0 0 1 14.23 4.03",
    ]);
  });

  test("the small ring of a narrow Run column draws the same arcs on a 72 box, 7 wide (Ruling 2-R32, board pr1280-a)", () => {
    expect(GATE_RINGS.small).toEqual({ size: 72, radius: 31.5, stroke: 7 });
    expect(gateArcPaths(GATE_RINGS.small)).toEqual([
      "M38.20 4.58 A31.5 31.5 0 0 1 67.42 33.80",
      "M67.42 38.20 A31.5 31.5 0 0 1 38.20 67.42",
      "M33.80 67.42 A31.5 31.5 0 0 1 4.58 38.20",
      "M4.58 33.80 A31.5 31.5 0 0 1 33.80 4.58",
    ]);
  });

  test("the big ring under the reactor draws the same arcs on a 132 box, with no halo (R19)", () => {
    expect(GATE_RINGS.big).toEqual({ size: 132, radius: 46, stroke: 9 });
    expect(gateArcPaths(GATE_RINGS.big)).toEqual([
      "M69.21 20.11 A46 46 0 0 1 111.89 62.79",
      "M111.89 69.21 A46 46 0 0 1 69.21 111.89",
      "M62.79 111.89 A46 46 0 0 1 20.11 69.21",
      "M20.11 62.79 A46 46 0 0 1 62.79 20.11",
    ]);
  });
});
