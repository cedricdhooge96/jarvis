import type { CellWord } from "./cell";
import { flowerSlots, type HiveGroup } from "./flower";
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

/** A territory's key (issue #45): `epic:<umbrella id>` (`territoryKey`). */
export type EpicKey = `epic:${string}`;

/** No fold open: the hive's default. */
const ALL_SHUT: ReadonlySet<FoldedWord> = new Set();

function foldOf(word: CellWord): FoldedWord | null {
  return FOLDED_WORDS.find((folded) => folded === word) ?? null;
}

/** A slot of the lattice (`flower.ts`, `row * columns + column`) in a grid's px: every odd column half a cell lower. */
function slotOf(slot: number, columns: number, grid: HiveGrid): Slot {
  const column = slot % columns;
  const row = Math.floor(slot / columns);
  return { x: column * grid.columnStep, y: row * grid.height + (column % 2) * grid.columnDrop };
}

/** Where one cell sits: its desktop slot, and its phone slot or null when the phone keeps it in a shut fold. */
export type CellSlots = { position: Slot; phoneSlot: Slot | null };

/** A territory as the layout takes it (`territory.ts`'s `groupHive`): its key, and its children, `count` cells from `first`. */
export type HiveTerritory = { key: EpicKey; first: number; count: number };

/**
 * Where a territory sits (issue #63, the flower): its epic cell, at the heart of its children's cells, and its ground
 * under the epic and its children, on a desktop and on a phone.
 */
export type TerritoryLayout = { key: EpicKey; epic: CellSlots; ground: Slot[]; phoneGround: Slot[] };

/**
 * Where everything in the hive sits, in order: the add tile first, then the
 * requests, then the Item cells; on a phone, the counted folds of TODO and MERGED cells last, each
 * open one followed by its cells.
 */
export type HiveLayout = {
  /** Every slot a desktop fills, the add tile's first. */
  desktop: Slot[];
  phone: Slot[];
  add: { position: Slot; phoneSlot: Slot };
  requests: CellSlots[];
  cells: CellSlots[];
  folds: { word: FoldedWord; count: number; phoneSlot: Slot }[];
  territories: TerritoryLayout[];
  /**
   * What a phone shows after the add tile and the requests, in its order: each Item cell by its
   * index in `cells`, each territory's epic by its key, its children right after it, and each fold by its word, an
   * open one's cells right after it. A phone's page follows it, so the tab order is the order on the screen.
   */
  phoneOrder: readonly (number | FoldedWord | EpicKey)[];
};

/**
 * The slots of `entries` on `columns` columns (`flower.ts`'s `flowerSlots`), the `lead` cells first (the add tile and
 * the requests): an Item cell or a fold one slot, a territory's key its epic's slot and its `count` children's, the
 * entries right after it.
 */
function flowerOf<Entry>(lead: number, entries: readonly Entry[], clusterOf: (entry: Entry) => number | null, columns: number, grid: HiveGrid) {
  const groups: HiveGroup[] = Array.from({ length: lead }, () => ({ kind: "cell" }));
  const heads: number[] = [];
  for (let at = 0; at < entries.length; at += 1) {
    const entry = entries[at] as Entry;
    const children = clusterOf(entry);
    heads.push(at);
    groups.push(children === null ? { kind: "cell" } : { kind: "cluster", children });
    at += children ?? 0;
  }
  const placed = flowerSlots(groups, columns).map((slots) => slots.map((slot) => slotOf(slot, columns, grid)));
  const leadSlots = placed.slice(0, lead).map(([slot]) => slot ?? { x: 0, y: 0 });
  const at = new Map<Entry, Slot>();
  heads.forEach((head, group) => {
    (placed[lead + group] ?? []).forEach((slot, member) => at.set(entries[head + member] as Entry, slot));
  });
  return { lead: leadSlots, at, all: placed.flat() };
}

/**
 * The layout of a hive of Item cells with these `words` (in their shown order) and
 * `requestCount` requests, `columns` desktop columns wide (three by default,
 * before it measures its column), with the phone's `open` folds showing their cells, and its `territories` (issue
 * #63, the flower): each epic a cell at the heart of its children's run of cells, on a desktop and on a phone alike.
 */
export function hiveLayout(
  words: readonly CellWord[],
  requestCount: number,
  columns?: number,
  open: ReadonlySet<FoldedWord> = ALL_SHUT,
  territories: readonly HiveTerritory[] = [],
): HiveLayout {
  const phoneLead = 1 + requestCount;
  const startOf = new Map(territories.map((territory) => [territory.first, territory]));
  const countOf = new Map(territories.map((territory) => [territory.key, territory.count]));
  const members = new Set(territories.flatMap((territory) => Array.from({ length: territory.count }, (_, at) => territory.first + at)));
  // The desktop's entries: each Item cell, a territory's key before its children.
  const wide: (number | EpicKey)[] = words.flatMap((_, index): (number | EpicKey)[] => {
    const territory = startOf.get(index);
    return territory ? [territory.key, index] : [index];
  });
  const desktop = flowerOf(phoneLead, wide, (entry) => (typeof entry === "number" ? null : (countOf.get(entry) ?? 0)), columns ?? hiveColumns(DESKTOP_HIVE.boxWidth, DESKTOP_HIVE.width, DESKTOP_HIVE.columnStep), DESKTOP_HIVE);
  // The phone's order: the Items outside a fold (a territory's at its first child: its epic, then its children, which
  // never fold), then each fold and, open, its cells.
  const phoneOrder: (number | FoldedWord | EpicKey)[] = words.flatMap((word, index): (number | EpicKey)[] => {
    const territory = startOf.get(index);
    if (territory) {
      return [territory.key, ...Array.from({ length: territory.count }, (_, at) => territory.first + at)];
    }
    return members.has(index) || foldOf(word) !== null ? [] : [index];
  });
  const folds = FOLDED_WORDS.map((word) => ({ word, count: words.filter((shown, index) => shown === word && !members.has(index)).length })).filter(
    ({ count }) => count > 0,
  );
  for (const { word } of folds) {
    phoneOrder.push(word);
    if (open.has(word)) {
      words.forEach((shown, index) => {
        if (shown === word && !members.has(index)) {
          phoneOrder.push(index);
        }
      });
    }
  }
  const phone = flowerOf(
    phoneLead,
    phoneOrder,
    (entry) => (typeof entry === "string" && entry.startsWith("epic:") ? (countOf.get(entry as EpicKey) ?? 0) : null),
    hiveColumns(PHONE_HIVE.boxWidth, PHONE_HIVE.width, PHONE_HIVE.columnStep),
    PHONE_HIVE,
  );
  const lead = (slots: readonly Slot[], index: number): Slot => slots[index] ?? { x: 0, y: 0 };
  const cells = words.map((_, index) => ({ position: desktop.at.get(index) ?? { x: 0, y: 0 }, phoneSlot: phone.at.get(index) ?? null }));
  return {
    desktop: desktop.all,
    phone: phone.all,
    add: { position: lead(desktop.lead, 0), phoneSlot: lead(phone.lead, 0) },
    requests: Array.from({ length: requestCount }, (_, index) => ({
      position: lead(desktop.lead, 1 + index),
      phoneSlot: lead(phone.lead, 1 + index),
    })),
    cells,
    folds: folds.map((fold) => ({ ...fold, phoneSlot: phone.at.get(fold.word) ?? { x: 0, y: 0 } })),
    territories: territories.map((territory) => {
      const children = cells.slice(territory.first, territory.first + territory.count);
      const epic = { position: desktop.at.get(territory.key) ?? { x: 0, y: 0 }, phoneSlot: phone.at.get(territory.key) ?? null };
      return {
        key: territory.key,
        epic,
        ground: [epic.position, ...children.map(({ position }) => position)],
        phoneGround: [epic.phoneSlot, ...children.map(({ phoneSlot }) => phoneSlot)].flatMap((shown) => (shown ? [shown] : [])),
      };
    }),
    phoneOrder,
  };
}

/** A tile's six corners at `slot` (the hex a cell fills), clockwise from the top left, `scale` times its size round its middle. */
function hexCorners({ x, y }: Slot, grid: HiveGrid, scale = 1): [number, number][] {
  const { width, height } = grid;
  const [middleX, middleY] = [x + width / 2, y + height / 2];
  const corner = (dx: number, dy: number): [number, number] => [middleX + dx * scale, middleY + dy * scale];
  return [corner(-width / 4, -height / 2), corner(width / 4, -height / 2), corner(width / 2, 0), corner(width / 4, height / 2), corner(-width / 4, height / 2), corner(-width / 2, 0)];
}

/**
 * A tile's hex at `slot` as SVG `points`, `scale` times its size round its middle: a territory's ground draws each of
 * its tiles at `GROUND_SCALE`, so neighbours merge into one ground (the flower's).
 */
export function hexPoints(slot: Slot, grid: HiveGrid, scale = 1): string {
  return hexCorners(slot, grid, scale)
    .map(([x, y]) => `${Number(x.toFixed(2))},${Number(y.toFixed(2))}`)
    .join(" ");
}

/** How much larger than its tile a ground hex is drawn (board P5-Flower: 1.04), so the tiles of one ground merge. */
export const GROUND_SCALE = 1.04;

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
