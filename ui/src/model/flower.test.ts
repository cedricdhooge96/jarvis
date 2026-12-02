import { describe, expect, test } from "vitest";
import { flowerSlots, hiveLattice, neighbours, type HiveGroup, type Lattice } from "./flower";

/*
 * Issue #63, the "Flower" design (proposal 5, board P5-Flower): an epic sits in a hive slot at the heart of its cluster,
 * its children in its neighbour slots, and every other cell fills the free slots in order, on the one lattice.
 */

const cell: HiveGroup = { kind: "cell" };
const cells = (count: number): HiveGroup[] => Array.from({ length: count }, () => cell);
const cluster = (children: number): HiveGroup => ({ kind: "cluster", children });

/** The slots every group takes, sorted: no slot twice. */
function taken(slots: readonly (readonly number[])[]): number[] {
  return slots.flat().toSorted((a, b) => a - b);
}

/** Whether `members` are one piece on the lattice: each reached from the first through neighbours among them. */
function isContiguous(members: readonly number[], lattice: Lattice): boolean {
  const reached = new Set(members.slice(0, 1));
  for (let grew = true; grew; ) {
    grew = false;
    for (const member of members) {
      if (!reached.has(member) && neighbours(member, lattice).some((near) => reached.has(near))) {
        reached.add(member);
        grew = true;
      }
    }
  }
  return reached.size === members.length;
}

/** The hive's rule: every slot from the first to the last cell's is taken (no gap), and no row past the lattice's. */
function expectNoGapNoRow(groups: readonly HiveGroup[], columns: number, slots: readonly (readonly number[])[]) {
  const lattice = hiveLattice(groups, columns);
  const all = taken(slots);
  expect(all, "every cell a slot of its own, no gap between them").toEqual(Array.from({ length: all.length }, (_, at) => at));
  expect(Math.max(...all), "no row added").toBeLessThan(lattice.rows * lattice.columns);
}

describe("the lattice", () => {
  test("its rows are the fewest that hold every cell: an epic and its children count one each", () => {
    expect(hiveLattice([...cells(3), cluster(2), ...cells(6)], 3)).toEqual({ columns: 3, rows: 4 });
    expect(hiveLattice(cells(7), 3)).toEqual({ columns: 3, rows: 3 });
    expect(hiveLattice([], 3)).toEqual({ columns: 3, rows: 1 });
  });

  test("a slot's neighbours: flat-top hexes, every odd column half a cell lower; none outside the lattice", () => {
    const lattice = { columns: 3, rows: 4 };
    // Column 1 row 1 (slot 4): above and below it, and its two sides' rows 1 and 2.
    expect(neighbours(4, lattice).toSorted((a, b) => a - b)).toEqual([1, 3, 5, 6, 7, 8]);
    // Column 0 row 1 (slot 3): above and below it, and column 1's rows 0 and 1; nothing left of column 0.
    expect(neighbours(3, lattice).toSorted((a, b) => a - b)).toEqual([0, 1, 4, 6]);
    // Column 1 row 0: nothing above row 0.
    expect(neighbours(1, lattice).toSorted((a, b) => a - b)).toEqual([0, 2, 3, 4, 5]);
  });
});

describe("flowerSlots", () => {
  test("cells alone fill the slots in order, as an epic whose children are not in view does: a plain cell", () => {
    expect(flowerSlots(cells(5), 3)).toEqual([[0], [1], [2], [3], [4]]);
  });

  test("the board's case (P5-Flower): 3 columns, the epic at column 1 row 1, its two children below it, the other cells round them", () => {
    // The add tile and two asks, then the epic's cluster (its children rank third), then six cells that rank after it.
    const groups = [...cells(3), cluster(2), ...cells(6)];
    const slots = flowerSlots(groups, 3);
    // The epic at column 1 row 1 (slot 4), its children at column 0 row 2 (6) and column 1 row 2 (7), in their order.
    expect(slots[3]).toEqual([4, 6, 7]);
    // The next cell takes the free slot before the epic (column 0 row 1), then each free slot in order.
    expect(slots.filter((_, at) => at !== 3)).toEqual([[0], [1], [2], [3], [5], [8], [9], [10], [11]]);
    expectNoGapNoRow(groups, 3, slots);
  });

  test("six children take all six of the epic's neighbours, the epic in a column with both sides", () => {
    const groups = [cell, cluster(6), ...cells(5)];
    const slots = flowerSlots(groups, 3);
    const [epic, ...children] = slots[1] ?? [];
    expect(epic).toBe(4);
    // The children below the epic first, then those above it, each in reading order.
    expect(children).toEqual([6, 7, 8, 1, 3, 5]);
    expect(children.toSorted((a, b) => a - b)).toEqual(neighbours(4, hiveLattice(groups, 3)).toSorted((a, b) => a - b));
    expectNoGapNoRow(groups, 3, slots);
  });

  test("an epic of eight children: six round it, the seventh and eighth on the next ring out, the cluster one piece", () => {
    const groups = [cell, cluster(8), ...cells(4)];
    const lattice = hiveLattice(groups, 3);
    const slots = flowerSlots(groups, 3);
    const [epic = -1, ...children] = slots[1] ?? [];
    expect(epic).toBe(4);
    const ring = new Set(neighbours(epic, lattice));
    expect(children.slice(0, 6).every((child) => ring.has(child)), "the first six round the epic").toBe(true);
    expect(children.slice(6).some((child) => ring.has(child)), "the rest further out").toBe(false);
    expect(children.slice(6)).toEqual([9, 10]);
    expect(isContiguous([epic, ...children], lattice)).toBe(true);
    expectNoGapNoRow(groups, 3, slots);
  });

  test("two clusters: each epic with its children round it, each cluster one piece, no gap between the cells", () => {
    const groups = [cell, cluster(2), cell, cluster(3), ...cells(3)];
    const lattice = hiveLattice(groups, 3);
    const slots = flowerSlots(groups, 3);
    for (const at of [1, 3]) {
      const [epic = -1, ...children] = slots[at] ?? [];
      const ring = new Set(neighbours(epic, lattice));
      expect(children.every((child) => ring.has(child)), `cluster ${at}: its children round its epic`).toBe(true);
    }
    // The first cluster keeps its rank: it takes the first free slot's neighbourhood, before the second.
    expect(Math.min(...(slots[1] ?? []))).toBeLessThan(Math.min(...(slots[3] ?? [])));
    expectNoGapNoRow(groups, 3, slots);
  });

  test("a wide hive: the epic's six neighbours inside the columns, the cluster at its rank", () => {
    const groups = [...cells(2), cluster(6), ...cells(10)];
    const lattice = hiveLattice(groups, 5);
    const slots = flowerSlots(groups, 5);
    const [epic = -1, ...children] = slots[2] ?? [];
    expect(neighbours(epic, lattice)).toHaveLength(6);
    expect(children.toSorted((a, b) => a - b)).toEqual(neighbours(epic, lattice).toSorted((a, b) => a - b));
    expect(epic, "within its first two rows from its rank").toBeLessThan(2 + 2 * 5);
    expectNoGapNoRow(groups, 5, slots);
  });

  test("one column (a phone's narrowest): the epic at its rank, its children the next slots in order", () => {
    const groups = [cell, cluster(3), cell];
    const slots = flowerSlots(groups, 1);
    expect(slots).toEqual([[0], [1, 2, 3, 4], [5]]);
    expectNoGapNoRow(groups, 1, slots);
  });

  test("two columns: the nearest free slots in order, the cluster one piece", () => {
    const groups = [cell, cluster(4), ...cells(2)];
    const slots = flowerSlots(groups, 2);
    expect(slots).toEqual([[0], [1, 2, 3, 4, 5], [6], [7]]);
    expect(isContiguous(slots[1] ?? [], hiveLattice(groups, 2))).toBe(true);
    expectNoGapNoRow(groups, 2, slots);
  });

  test("a cluster last in the hive leaves no slot empty between its cells: its children take the nearest slots", () => {
    const groups = [cell, cluster(2)];
    const slots = flowerSlots(groups, 3);
    expectNoGapNoRow(groups, 3, slots);
    const [epic = -1, ...children] = slots[1] ?? [];
    expect(children.every((child) => neighbours(epic, hiveLattice(groups, 3)).includes(child))).toBe(true);
  });

  test("a cluster that ranks first keeps the first row: the epic stays at its rank", () => {
    const groups = [cell, cluster(2), ...cells(6)];
    const slots = flowerSlots(groups, 3);
    expect(slots[1]?.[0]).toBe(1);
    expectNoGapNoRow(groups, 3, slots);
  });
});
