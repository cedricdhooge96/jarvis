/**
 * An epic in the hive is a flower (issue #63, the "Flower" design, board P5-Flower): the epic sits in a hive slot at the
 * heart of its cluster, its children in its neighbour slots in their own order (a seventh and more on the next ring
 * out, so the cluster stays one piece), and every other cell fills the free slots in order. All on the one lattice:
 * flat-top hexes, every odd column half a cell lower; no extra row, no offset, no gap between cells beyond what a
 * cluster's shape forces at the hive's end. A slot is `row * columns + column`, so reading order is slot order.
 *
 * Where a cluster goes: its rank is the first free slot when its turn comes (today's: where its most urgent child would
 * sit). Its epic takes the slot, from there to two rows on, that leaves (in this order of weight) no hole the later cells
 * cannot fill, its children nearest it (the fewest rings), its neighbours inside the column count, and the earliest
 * place. Its children take the epic's free neighbours below it first, then those above it, each ring in reading order;
 * where that would leave a hole no later cell fills, the nearest free slots in reading order. On a hive of one or two
 * columns, which has no room round a cell, the epic takes its rank and its children the next free slots. Pure: the
 * pixels are `geometry.ts`'s.
 */

/** One entry of the hive in its shown order: a cell alone, or a cluster, an epic and its `children` children. */
export type HiveGroup = { kind: "cell" } | { kind: "cluster"; children: number };

/** The hive's slot lattice: its column count, and the fewest rows that hold every cell. */
export type Lattice = { columns: number; rows: number };

function sizeOf(group: HiveGroup): number {
  return group.kind === "cell" ? 1 : 1 + group.children;
}

/** The lattice of `groups` on `columns` columns: an epic and each of its children count one cell each. */
export function hiveLattice(groups: readonly HiveGroup[], columns: number): Lattice {
  const width = Math.max(1, Math.floor(columns));
  const total = groups.reduce((sum, group) => sum + sizeOf(group), 0);
  return { columns: width, rows: Math.max(1, Math.ceil(total / width)) };
}

function columnOf(slot: number, columns: number): number {
  return slot % columns;
}

function rowOf(slot: number, columns: number): number {
  return Math.floor(slot / columns);
}

/** The six places round a slot, as [column, row]: above, below, and each side's two (an odd column's sides sit higher). */
function around(slot: number, columns: number): [number, number][] {
  const column = columnOf(slot, columns);
  const row = rowOf(slot, columns);
  const sides = column % 2 === 1 ? [row, row + 1] : [row - 1, row];
  return [[column, row - 1], [column, row + 1], ...sides.flatMap((side): [number, number][] => [[column - 1, side], [column + 1, side]])];
}

/** A slot's neighbours on the lattice; a place outside it (a column or row it has not) is none. */
export function neighbours(slot: number, lattice: Lattice): number[] {
  return around(slot, lattice.columns)
    .filter(([column, row]) => column >= 0 && column < lattice.columns && row >= 0 && row < lattice.rows)
    .map(([column, row]) => row * lattice.columns + column);
}

/** How many of a slot's six places lie outside the column count (rows do not count: the top and the end are the hive's). */
function outsideColumns(slot: number, columns: number): number {
  return around(slot, columns).filter(([column]) => column < 0 || column >= columns).length;
}

/** How far down a slot's middle lies, in half rows: a row is two, an odd column one more. */
function depth(slot: number, columns: number): number {
  return 2 * rowOf(slot, columns) + (columnOf(slot, columns) % 2);
}

/** The order a ring's slots are taken in: below the epic first (the board's), or reading order. */
type RingOrder = "below" | "reading";

/** A cluster's children's slots from its `epic`, ring by ring through free slots, and how far out they lie (the sum of rings). */
function petals(epic: number, children: number, free: ReadonlySet<number>, lattice: Lattice, order: RingOrder): { slots: number[]; spread: number } {
  const { columns } = lattice;
  const side = (slot: number) => Math.sign(depth(epic, columns) - depth(slot, columns)) + 1;
  const slots: number[] = [];
  let spread = 0;
  const seen = new Set([epic]);
  let ring = [epic];
  for (let distance = 1; slots.length < children && ring.length > 0; distance += 1) {
    const next = [...new Set(ring.flatMap((slot) => neighbours(slot, lattice)))].filter((slot) => free.has(slot) && !seen.has(slot));
    next.forEach((slot) => seen.add(slot));
    next.sort((a, b) => (order === "below" ? side(a) - side(b) : 0) || a - b);
    for (const slot of next.slice(0, children - slots.length)) {
      slots.push(slot);
      spread += distance;
    }
    ring = next;
  }
  // No room round it (a narrow hive, the lattice's end): the nearest free slots in order.
  const far = lattice.columns * lattice.rows;
  for (const slot of [...free].sort((a, b) => a - b)) {
    if (slots.length >= children) {
      break;
    }
    if (slot !== epic && !slots.includes(slot)) {
      slots.push(slot);
      spread += far;
    }
  }
  return { slots, spread };
}

/** Compares two scores, the first number weighing most. */
function lower(a: readonly number[], b: readonly number[]): boolean {
  for (let at = 0; at < a.length; at += 1) {
    const [left = 0, right = 0] = [a[at], b[at]];
    if (left !== right) {
      return left < right;
    }
  }
  return false;
}

/** Where a cluster of `children` goes, `later` cells after it: its epic's slot, then its children's in their order. */
function placeCluster(children: number, later: number, free: Set<number>, lattice: Lattice): number[] {
  const open = [...free].sort((a, b) => a - b);
  const rank = open[0] ?? 0;
  if (lattice.columns <= 2) {
    return open.slice(0, 1 + children);
  }
  let best: { cluster: number[]; score: number[] } | null = null;
  for (const epic of open.filter((slot) => slot < rank + 2 * lattice.columns)) {
    for (const [tried, order] of (["below", "reading"] as const).entries()) {
      const { slots, spread } = petals(epic, children, free, lattice, order);
      const cluster = [epic, ...slots];
      const last = Math.max(...cluster);
      const holes = open.filter((slot) => slot < last && !cluster.includes(slot)).length;
      const score = [Math.max(0, holes - later), spread, outsideColumns(epic, lattice.columns), epic, tried];
      if (best === null || lower(score, best.score)) {
        best = { cluster, score };
      }
    }
  }
  return best?.cluster ?? open.slice(0, 1 + children);
}

/**
 * The slots of each group of the hive on `columns` columns, in the groups' order: a cell's one slot, a cluster's epic's
 * slot and then its children's, in their order.
 */
export function flowerSlots(groups: readonly HiveGroup[], columns: number): number[][] {
  const lattice = hiveLattice(groups, columns);
  const free = new Set(Array.from({ length: lattice.columns * lattice.rows }, (_, slot) => slot));
  let later = groups.reduce((sum, group) => sum + sizeOf(group), 0);
  return groups.map((group) => {
    later -= sizeOf(group);
    const taken = group.kind === "cell" ? [Math.min(...free)] : placeCluster(group.children, later, free, lattice);
    taken.forEach((slot) => free.delete(slot));
    return taken;
  });
}
