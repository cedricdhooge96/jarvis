import type { CellWord } from "./cell";
import type { GroupCounts } from "./items";

/* The hive and ring geometry, as pure functions. */

/** How many hive columns fit a box `boxWidth` wide, for cells `cellWidth` wide spaced `columnStep` apart; at least one. */
export function hiveColumns(boxWidth: number, cellWidth: number, columnStep: number): number {
  return Math.max(1, Math.floor((boxWidth - cellWidth) / columnStep) + 1);
}

/** A desktop hive cell's width, and the step from one column to the next (the cells interlock). */
export const HIVE_CELL_WIDTH = 150;

export const HIVE_COLUMN_STEP = 113;

/** How many desktop hive columns fit `width` pixels; at least 3. */
export function hiveColumnsWithin(width: number): number {
  return Math.max(3, hiveColumns(width, HIVE_CELL_WIDTH, HIVE_COLUMN_STEP));
}

/** The width of a desktop hive of `columns` columns: its field's. No scrollbar edge is kept: the hive draws none. */
export function hiveWidth(columns: number): number {
  return (columns - 1) * HIVE_COLUMN_STEP + HIVE_CELL_WIDTH;
}

/** The column and row of each of `count` cells, row by row from the top left. */
export function hivePositions(count: number, columns: number): { column: number; row: number }[] {
  return Array.from({ length: count }, (_, index) => ({
    column: index % columns,
    row: Math.floor(index / columns),
  }));
}

/** A cell's top-left corner in the hive field, in px. */
export type Slot = { x: number; y: number };

/** The size and spacing of one hive's cells; a column drops by half a cell every other column. */
export type HiveGrid = { boxWidth: number; width: number; height: number; columnStep: number; columnDrop: number };

/** The desktop hive: the model's cell width and column step, 130px tall, three columns until measured. */
export const DESKTOP_HIVE: HiveGrid = {
  boxWidth: 380,
  width: HIVE_CELL_WIDTH,
  height: 130,
  columnStep: HIVE_COLUMN_STEP,
  columnDrop: 65,
};
export const PHONE_HIVE: HiveGrid = { boxWidth: 280, width: 112, height: 97, columnStep: 84, columnDrop: 48 };

/**
 * On a phone the TODO and MERGED cells fold into one counted cell each, which a tap opens and shuts
 * (Remote Part B Task 8: a phone is a client of its own, so every other Item keeps its cell).
 */
const FOLDED_WORDS = ["TODO", "MERGED"] as const;
export type FoldedWord = (typeof FOLDED_WORDS)[number];

/** No fold open: the hive's default. */
const ALL_SHUT: ReadonlySet<FoldedWord> = new Set();

function foldOf(word: CellWord): FoldedWord | null {
  return FOLDED_WORDS.find((folded) => folded === word) ?? null;
}

/** The slots of `count` cells, row by row, every odd column dropped. */
function hiveSlots(
  count: number,
  grid: HiveGrid,
  columns: number = hiveColumns(grid.boxWidth, grid.width, grid.columnStep),
): Slot[] {
  return hivePositions(count, columns).map(({ column, row }) => ({
    x: column * grid.columnStep,
    y: row * grid.height + (column % 2) * grid.columnDrop,
  }));
}

/** Where one cell sits: its desktop slot, and its phone slot or null when the phone keeps it in a shut fold. */
export type CellSlots = { position: Slot; phoneSlot: Slot | null };

/**
 * Where everything in the hive sits, in order: the add tile first, then the
 * requests, then the Item cells; on a phone, the counted folds of TODO and MERGED cells last, each
 * open one followed by its cells.
 */
export type HiveLayout = {
  desktop: Slot[];
  phone: Slot[];
  add: { position: Slot; phoneSlot: Slot };
  requests: CellSlots[];
  cells: CellSlots[];
  folds: { word: FoldedWord; count: number; phoneSlot: Slot }[];
  /**
   * What a phone shows after the add tile and the requests, in its order: each Item cell by its
   * index in `cells`, each fold by its word, an open fold's cells right after it. A phone's page
   * follows it, so the tab order is the order on the screen.
   */
  phoneOrder: readonly (number | FoldedWord)[];
};

/**
 * The layout of a hive of Item cells with these `words` (in their shown order) and
 * `requestCount` requests, `columns` desktop columns wide (three by default,
 * before it measures its column), with the phone's `open` folds showing their cells.
 */
export function hiveLayout(
  words: readonly CellWord[],
  requestCount: number,
  columns?: number,
  open: ReadonlySet<FoldedWord> = ALL_SHUT,
): HiveLayout {
  const desktop = hiveSlots(1 + requestCount + words.length, DESKTOP_HIVE, columns);
  // The phone's order: the add tile, the requests, the Items outside a fold, then each fold and, open, its cells.
  const phoneOrder: (number | FoldedWord)[] = words.flatMap((word, index) => (foldOf(word) === null ? [index] : []));
  const folds = FOLDED_WORDS.map((word) => ({ word, count: words.filter((shown) => shown === word).length })).filter(
    ({ count }) => count > 0,
  );
  for (const { word } of folds) {
    phoneOrder.push(word);
    if (open.has(word)) {
      words.forEach((shown, index) => {
        if (shown === word) {
          phoneOrder.push(index);
        }
      });
    }
  }
  const phoneLead = 1 + requestCount;
  const phone = hiveSlots(phoneLead + phoneOrder.length, PHONE_HIVE);
  const slot = (slots: Slot[], index: number): Slot => slots[index] ?? { x: 0, y: 0 };
  const phoneAt = new Map(phoneOrder.map((entry, at) => [entry, at]));
  const phoneSlotOf = (entry: number | FoldedWord): Slot | null => {
    const at = phoneAt.get(entry);
    return at === undefined ? null : slot(phone, phoneLead + at);
  };
  return {
    desktop,
    phone,
    add: { position: slot(desktop, 0), phoneSlot: slot(phone, 0) },
    requests: Array.from({ length: requestCount }, (_, index) => ({
      position: slot(desktop, 1 + index),
      phoneSlot: slot(phone, 1 + index),
    })),
    cells: words.map((_, index) => ({ position: slot(desktop, phoneLead + index), phoneSlot: phoneSlotOf(index) })),
    folds: folds.map((fold) => ({ ...fold, phoneSlot: phoneSlotOf(fold.word) ?? { x: 0, y: 0 } })),
    phoneOrder,
  };
}

function fieldHeight(slots: readonly Slot[], grid: HiveGrid): number {
  return Math.max(0, ...slots.map(({ y }) => y + grid.height));
}

function fieldWidth(slots: readonly Slot[], grid: HiveGrid): number {
  return Math.max(0, ...slots.map(({ x }) => x + grid.width));
}

/** A set of CSS custom properties, for React's `style` prop (which writes the CSSOM, CSP-safe). */
export type CustomProperties = Record<`--${string}`, string>;

/** The parts of the hive that carry custom properties. */
export type GeometryView =
  /** The hive box: its measured column count on a desktop, null on a narrow screen. */
  | { kind: "hive"; columns: number | null }
  /** The field the cells sit in. */
  | { kind: "field"; layout: HiveLayout }
  /** One cell: an Item, a request, the add tile, or (with no desktop position) a phone fold. */
  | { kind: "cell"; position: Slot | null; phoneSlot: Slot | null };

/**
 * The eight custom properties: `--hive-width`, `--field-height`, `--phone-width` and
 * `--phone-height`, and `--x`, `--y`, `--px` and `--py`.
 */
export function customProperties(view: GeometryView): CustomProperties {
  switch (view.kind) {
    case "hive":
      return view.columns === null ? {} : { "--hive-width": `${hiveWidth(view.columns)}px` };
    case "field":
      return {
        "--field-height": `${fieldHeight(view.layout.desktop, DESKTOP_HIVE)}px`,
        "--phone-width": `${fieldWidth(view.layout.phone, PHONE_HIVE)}px`,
        "--phone-height": `${fieldHeight(view.layout.phone, PHONE_HIVE)}px`,
      };
    case "cell": {
      const properties: CustomProperties = {};
      if (view.position) {
        properties["--x"] = `${view.position.x}px`;
        properties["--y"] = `${view.position.y}px`;
      }
      if (view.phoneSlot) {
        properties["--px"] = `${view.phoneSlot.x}px`;
        properties["--py"] = `${view.phoneSlot.y}px`;
      }
      return properties;
    }
  }
}

// ---------------------------------------------------------------------------------------------------------------
// The reactor's rings

/** A circle's `stroke-dasharray` and `stroke-dashoffset`. */
export type RingDash = { dasharray: string; dashoffset: string };

/** The count ring's circumference, 2π·214 rounded, and the gap left after each arc. */
const ARC_CIRCUMFERENCE = 1344.6;
const ARC_GAP = 10;
/** The plan windows' rings: 5 hours inside 7 days. */
const USAGE_RADII = { "5h": 222.5, "7d": 226.5 } as const;
/** Longer than any ring, so one dash and one gap draw an arc. */
const DASH_GAP = 2000;

/** A dash `length` px long starting `offset` px along its circle, to 0.1px; a zero length is `0`. */
function dashOf(length: number, offset: number): RingDash {
  return { dasharray: `${length === 0 ? 0 : length.toFixed(1)} ${DASH_GAP}`, dashoffset: (-offset).toFixed(1) };
}

/**
 * The dash that draws `fraction` of a circle of `radius`, starting `from` (a fraction) along
 * it, shortened by `gap` px so arcs next to each other stay apart.
 */
export function ringDash(fraction: number, radius: number, from = 0, gap = 0): RingDash {
  const circumference = 2 * Math.PI * radius;
  return dashOf(Math.max(fraction * circumference - gap, 0), from * circumference);
}

/** The reactor's groups in their drawing order, clockwise from the top (board 0.2 d). */
export const ARC_GROUPS = ["needs-you", "working", "waits", "problem", "done"] as const satisfies readonly (keyof GroupCounts)[];

export type ArcGroup = (typeof ARC_GROUPS)[number];

/** One arc of the reactor's ring: its group and its dash. */
export type GroupArc = { group: ArcGroup; dash: RingDash };

/**
 * The group arcs around the ring, needs you first, clockwise from the top; a group of zero draws no arc.
 * Summed per cell, to 0.1px.
 */
export function reactorArcs(groups: GroupCounts): GroupArc[] {
  const total = ARC_GROUPS.reduce((sum, group) => sum + groups[group], 0);
  const perCell = total === 0 ? 0 : ARC_CIRCUMFERENCE / total;
  let offset = 0;
  return ARC_GROUPS.flatMap((group): GroupArc[] => {
    const fullLength = groups[group] * perCell;
    const from = offset;
    offset += fullLength;
    return groups[group] === 0 ? [] : [{ group, dash: dashOf(Math.max(fullLength - ARC_GAP, 0), from) }];
  });
}

/** A plan window's ring, `used` percent of the way round. */
export function usageDash(key: keyof typeof USAGE_RADII, used: number): RingDash {
  return ringDash(used / 100, USAGE_RADII[key]);
}

// ---------------------------------------------------------------------------------------------------------------
// The gate ring

/** A gate ring's size: its square viewBox, its arcs' radius and their stroke width (board 0.1's mini ring: 3). */
export type GateRingSize = { size: number; radius: number; stroke: number };

/**
 * The rings the HUD draws: the big one of the next move under the reactor, the small one there in a narrow Run column
 * (Ruling 2-R32, board pr1280-a), and the mini one on a review cell or the phone's gates line.
 */
export const GATE_RINGS = {
  big: { size: 132, radius: 46, stroke: 9 },
  small: { size: 72, radius: 31.5, stroke: 7 },
  mini: { size: 30, radius: 11, stroke: 3 },
} as const satisfies Record<string, GateRingSize>;

/** One arc per gate, clockwise from the top (no conflict, checks, review, design): 82° each, 8° apart. */
const GATE_ARCS = [
  [4, 86],
  [94, 176],
  [184, 266],
  [274, 356],
] as const;

/** A point `degrees` clockwise from the top of a circle, to 0.01. */
function ringPoint(centre: number, radius: number, degrees: number): string {
  const angle = (degrees * Math.PI) / 180;
  return `${(centre + radius * Math.sin(angle)).toFixed(2)} ${(centre - radius * Math.cos(angle)).toFixed(2)}`;
}

/** The four gate arcs of a ring, as SVG path data, gate 1 first. */
export function gateArcPaths({ size, radius }: GateRingSize): string[] {
  const centre = size / 2;
  return GATE_ARCS.map(
    ([from, to]) => `M${ringPoint(centre, radius, from)} A${radius} ${radius} 0 0 1 ${ringPoint(centre, radius, to)}`,
  );
}
