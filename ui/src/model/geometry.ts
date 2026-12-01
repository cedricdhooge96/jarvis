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

/** A territory's phone fold (issue #45): `epic:<umbrella id>` (`territoryKey`). */
export type EpicKey = `epic:${string}`;

/** No fold open: the hive's default. */
const ALL_SHUT: ReadonlySet<FoldedWord | EpicKey> = new Set();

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

/** A territory as the layout takes it (`territory.ts`'s `groupHive`): its key, and its children, `count` cells from `first`. */
export type HiveTerritory = { key: EpicKey; first: number; count: number };

/** A territory's tab on a desktop: its top-left corner and its width, in the field's px; `TAB_HEIGHT` tall. */
export type TabBox = { x: number; y: number; width: number };

/**
 * Where a territory sits (issue #45): its tab on a desktop, the slots its ground lies under (its children's), and on a
 * phone its epic cell and its ground (the epic cell, and its children while it is open).
 */
export type TerritoryLayout = { key: EpicKey; tab: TabBox; ground: Slot[]; phoneSlot: Slot; phoneGround: Slot[] };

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
   * index in `cells`, each territory by its key and each fold by its word, an open one's cells right
   * after it. A phone's page follows it, so the tab order is the order on the screen.
   */
  phoneOrder: readonly (number | FoldedWord | EpicKey)[];
};

/** A desktop territory tab's height, the room left above and below it, and its inset from its cells' edges (design U1). */
export const TAB_HEIGHT = 30;
const TAB_GAP = 5;
const TAB_INSET = { left: 8, right: 4 } as const;

/** How far a hex at `slot` reaches down (or up) at the point of `[left, right]` nearest its middle; null when it does not span it. */
function hexReach(slot: Slot, grid: HiveGrid, left: number, right: number, side: "bottom" | "top"): number | null {
  if (slot.x >= right || slot.x + grid.width <= left) {
    return null;
  }
  const x = Math.min(Math.max(slot.x + grid.width / 2, left), right);
  const fromEdge = Math.min(x - slot.x, slot.x + grid.width - x);
  const reach = (grid.height / 2) * Math.min(1, fromEdge / (grid.width / 4));
  return side === "bottom" ? slot.y + grid.height / 2 + reach : slot.y + grid.height / 2 - reach;
}

/**
 * The desktop slots: each cell at the next free slot, but a territory never begins in a row an earlier territory
 * holds a cell of (it takes the next row), so a band never cuts a ground; then over the first row of each territory a
 * band for its tab, as tall as the tab needs to clear the cells above it, moving that row and every later one down.
 */
function desktopSlots(cellCount: number, lead: number, territories: readonly HiveTerritory[], columns: number) {
  const grid = DESKTOP_HIVE;
  const startOf = new Map(territories.map((territory) => [territory.first, territory]));
  const memberOf = new Map(territories.flatMap((territory) => Array.from({ length: territory.count }, (_, at) => [territory.first + at, territory] as const)));
  const at: number[] = Array.from({ length: lead }, (_, index) => index);
  let next = lead;
  let lastTerritoryRow = -1;
  for (let index = 0; index < cellCount; index += 1) {
    if (startOf.has(index) && Math.floor(next / columns) <= lastTerritoryRow) {
      next = (lastTerritoryRow + 1) * columns;
    }
    at.push(next);
    if (memberOf.has(index)) {
      lastTerritoryRow = Math.floor(next / columns);
    }
    next += 1;
  }
  const rowOf = (slot: number) => Math.floor(slot / columns);
  const columnOf = (slot: number) => slot % columns;
  const slots: Slot[] = at.map((slot) => ({
    x: columnOf(slot) * grid.columnStep,
    y: rowOf(slot) * grid.height + (columnOf(slot) % 2) * grid.columnDrop,
  }));
  const tabs = new Map<EpicKey, TabBox>();
  for (const territory of territories) {
    const firstAt = at[lead + territory.first] ?? 0;
    const row = rowOf(firstAt);
    const inRow = Array.from({ length: territory.count }, (_, child) => at[lead + territory.first + child] ?? 0).filter((slot) => rowOf(slot) === row);
    const lastColumn = Math.max(...inRow.map(columnOf));
    const left = columnOf(firstAt) * grid.columnStep + TAB_INSET.left;
    const right = lastColumn * grid.columnStep + grid.width - TAB_INSET.right;
    const reaches = (side: "bottom" | "top", inThisRow: boolean) =>
      at.flatMap((slot, entry) => {
        const reach = (inThisRow ? rowOf(slot) === row : rowOf(slot) < row) ? hexReach(slots[entry] ?? { x: 0, y: 0 }, grid, left, right, side) : null;
        return reach === null ? [] : [reach];
      });
    const above = Math.max(0, ...reaches("bottom", false));
    const top = Math.min(...reaches("top", true));
    const band = Math.max(0, Math.ceil(above + 2 * TAB_GAP + TAB_HEIGHT - top));
    at.forEach((slot, entry) => {
      const moved = slots[entry];
      if (moved && rowOf(slot) >= row) {
        moved.y += band;
      }
    });
    tabs.set(territory.key, { x: left, y: top + band - TAB_GAP - TAB_HEIGHT, width: right - left });
  }
  return { slots, tabs };
}

/**
 * The layout of a hive of Item cells with these `words` (in their shown order) and
 * `requestCount` requests, `columns` desktop columns wide (three by default,
 * before it measures its column), with the phone's `open` folds showing their cells, and its `territories` (issue
 * #45): each a run of cells under a tab on a desktop, and on a phone a fold of its own, its epic cell first.
 */
export function hiveLayout(
  words: readonly CellWord[],
  requestCount: number,
  columns?: number,
  open: ReadonlySet<FoldedWord | EpicKey> = ALL_SHUT,
  territories: readonly HiveTerritory[] = [],
): HiveLayout {
  const phoneLead = 1 + requestCount;
  const { slots: desktop, tabs } = desktopSlots(
    words.length,
    phoneLead,
    territories,
    columns ?? hiveColumns(DESKTOP_HIVE.boxWidth, DESKTOP_HIVE.width, DESKTOP_HIVE.columnStep),
  );
  const startOf = new Map(territories.map((territory) => [territory.first, territory]));
  const members = new Set(territories.flatMap((territory) => Array.from({ length: territory.count }, (_, at) => territory.first + at)));
  // The phone's order: the add tile, the requests, the Items outside a fold (a territory's at its first child, its
  // epic cell and, open, its children), then each fold and, open, its cells.
  const phoneOrder: (number | FoldedWord | EpicKey)[] = words.flatMap((word, index): (number | EpicKey)[] => {
    const territory = startOf.get(index);
    if (territory) {
      const children = Array.from({ length: territory.count }, (_, at) => territory.first + at);
      return [territory.key, ...(open.has(territory.key) ? children : [])];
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
  const phone = hiveSlots(phoneLead + phoneOrder.length, PHONE_HIVE);
  const slot = (slots: Slot[], index: number): Slot => slots[index] ?? { x: 0, y: 0 };
  const phoneAt = new Map(phoneOrder.map((entry, at) => [entry, at]));
  const phoneSlotOf = (entry: number | FoldedWord | EpicKey): Slot | null => {
    const at = phoneAt.get(entry);
    return at === undefined ? null : slot(phone, phoneLead + at);
  };
  const cells = words.map((_, index) => ({ position: slot(desktop, phoneLead + index), phoneSlot: phoneSlotOf(index) }));
  return {
    desktop,
    phone,
    add: { position: slot(desktop, 0), phoneSlot: slot(phone, 0) },
    requests: Array.from({ length: requestCount }, (_, index) => ({
      position: slot(desktop, 1 + index),
      phoneSlot: slot(phone, 1 + index),
    })),
    cells,
    folds: folds.map((fold) => ({ ...fold, phoneSlot: phoneSlotOf(fold.word) ?? { x: 0, y: 0 } })),
    territories: territories.map((territory) => {
      const children = cells.slice(territory.first, territory.first + territory.count);
      const phoneSlot = phoneSlotOf(territory.key) ?? { x: 0, y: 0 };
      return {
        key: territory.key,
        tab: tabs.get(territory.key) ?? { x: 0, y: 0, width: 0 },
        ground: children.map(({ position }) => position),
        phoneSlot,
        phoneGround: [phoneSlot, ...children.flatMap(({ phoneSlot: shown }) => (shown ? [shown] : []))],
      };
    }),
    phoneOrder,
  };
}

/** A tile's six corners at `slot` (the hex a cell fills), clockwise from the top left. */
function hexCorners({ x, y }: Slot, grid: HiveGrid): [number, number][] {
  const { width, height } = grid;
  return [
    [x + width / 4, y],
    [x + (3 * width) / 4, y],
    [x + width, y + height / 2],
    [x + (3 * width) / 4, y + height],
    [x + width / 4, y + height],
    [x, y + height / 2],
  ];
}

/** A tile's hex at `slot` as SVG `points`: what a territory's ground fills and clips to. */
export function hexPoints(slot: Slot, grid: HiveGrid): string {
  return hexCorners(slot, grid)
    .map(([x, y]) => `${x},${y}`)
    .join(" ");
}

/**
 * The edge of a territory's ground (design U1: one ground, one edge): each side of its tiles that no other tile of it
 * shares, as SVG path data. Across each side lies the neighbour above, upper right, lower right, below, lower left or
 * upper left.
 */
export function groundEdge(ground: readonly Slot[], grid: HiveGrid): string {
  const near = (a: Slot, b: Slot) => Math.abs(a.x - b.x) < 2 && Math.abs(a.y - b.y) < 2;
  const across: [number, number][] = [
    [0, -grid.height],
    [grid.columnStep, -grid.columnDrop],
    [grid.columnStep, grid.columnDrop],
    [0, grid.height],
    [-grid.columnStep, grid.columnDrop],
    [-grid.columnStep, -grid.columnDrop],
  ];
  return ground
    .flatMap((tile) => {
      const corners = hexCorners(tile, grid);
      return across.flatMap(([dx, dy], side) => {
        const neighbour = { x: tile.x + dx, y: tile.y + dy };
        const [from, to] = [corners[side], corners[(side + 1) % 6]];
        return ground.some((other) => near(other, neighbour)) || !from || !to ? [] : [`M${from[0]} ${from[1]} L${to[0]} ${to[1]}`];
      });
    })
    .join(" ");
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
