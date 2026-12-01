import { describe, expect, test } from "vitest";
import type { Batch } from "../protocol/generated/Batch";
import type { ItemId } from "../protocol/generated/ItemId";
import type { CellWord } from "./cell";
import { hexFor, type Hex } from "./hex";
import { groupHive, territoryWords, umbrellaPlaceFor } from "./territory";

/** Item `n` of acme/demo as a hex worded `word`, a child of `umbrellas` (an umbrella Item when worded UMBRELLA). */
function hex(n: number, word: CellWord, umbrellas: readonly number[] = [], epicName = `#${n}`): Hex {
  const base = hexFor({ n, repo: "acme/demo", title: `Item ${n}`, class: word === "UMBRELLA" ? "umbrella" : "todo", worker: null, pr: null });
  return {
    ...base,
    label: word,
    state: { word, sub: null, badge: null },
    umbrellas: umbrellas.map((parent) => `acme-demo-${parent}` as ItemId),
    epicName,
  };
}

const ids = (hexes: readonly Hex[]) => hexes.map((each) => each.n);

describe("groupHive", () => {
  test("groups an umbrella's children on its territory, at its most urgent child's place, and drops the umbrella's own cell", () => {
    // In the view model's order (`byActionability`): the ask first, the umbrella with the todo cells, merged last.
    const hexes = [hex(44, "QUESTION", [40]), hex(12, "WORKING"), hex(43, "WORKING", [40]), hex(40, "UMBRELLA"), hex(18, "TODO"), hex(41, "MERGED", [40])];
    const { cells, territories } = groupHive(hexes);
    expect(ids(cells)).toEqual([44, 43, 41, 12, 18]);
    expect(territories).toHaveLength(1);
    const [territory] = territories;
    expect(territory?.umbrella.n).toBe(40);
    expect(ids(territory?.children ?? [])).toEqual([44, 43, 41]);
    expect(territory?.first).toBe(0);
    expect(territory?.key).toBe("epic:acme-demo-40");
  });

  test("a territory with no ask ranks at its best child, after the cells that rank before it", () => {
    const hexes = [hex(12, "WORKING"), hex(18, "TODO"), hex(40, "UMBRELLA"), hex(42, "TODO", [40]), hex(41, "MERGED", [40])];
    const { cells, territories } = groupHive(hexes);
    expect(ids(cells)).toEqual([12, 18, 42, 41]);
    expect(territories[0]?.first).toBe(2);
  });

  test("cells outside any umbrella keep the view model's order", () => {
    const hexes = [hex(1, "QUESTION"), hex(2, "WORKING"), hex(3, "TODO"), hex(4, "MERGED")];
    expect(groupHive(hexes)).toEqual({ cells: hexes, territories: [] });
  });

  test("an umbrella with no child in view keeps its single cell", () => {
    const hexes = [hex(12, "WORKING"), hex(40, "UMBRELLA"), hex(41, "MERGED", [39])];
    const { cells, territories } = groupHive(hexes);
    expect(ids(cells)).toEqual([12, 40, 41]);
    expect(territories).toEqual([]);
  });

  test("a child whose umbrella is no umbrella cell of the view stays a cell of its own", () => {
    // #40 is filtered out by the batch chip, #50 is a plain todo issue.
    const hexes = [hex(41, "QUESTION", [40]), hex(51, "TODO", [50]), hex(50, "TODO")];
    expect(groupHive(hexes).territories).toEqual([]);
  });

  test("a child of two umbrellas sits under the first one", () => {
    const hexes = [hex(44, "QUESTION", [60, 40]), hex(40, "UMBRELLA"), hex(60, "UMBRELLA"), hex(41, "TODO", [40]), hex(61, "TODO", [60])];
    const { cells, territories } = groupHive(hexes);
    expect(territories.map((each) => [each.umbrella.n, ids(each.children)])).toEqual([
      [60, [44, 61]],
      [40, [41]],
    ]);
    expect(ids(cells)).toEqual([44, 61, 41]);
  });

  test("an umbrella that leads its own territory is no child of another: its parent keeps its cell when it has no other child", () => {
    const hexes = [hex(50, "QUESTION", [47]), hex(40, "UMBRELLA"), hex(47, "UMBRELLA", [40])];
    const { cells, territories } = groupHive(hexes);
    expect(territories.map((each) => [each.umbrella.n, ids(each.children)])).toEqual([[47, [50]]]);
    expect(ids(cells)).toEqual([50, 40]);
  });

  test("an umbrella is never its own child", () => {
    const hexes = [hex(40, "UMBRELLA", [40])];
    expect(groupHive(hexes)).toEqual({ cells: hexes, territories: [] });
  });
});

describe("territoryWords", () => {
  const hexes = [
    hex(44, "QUESTION", [40]),
    hex(43, "WORKING", [40]),
    hex(46, "PR · CI", [40]),
    hex(45, "BLOCKED", [40]),
    hex(47, "TODO", [40]),
    hex(41, "MERGED", [40]),
    hex(42, "MERGED", [40]),
    { ...hex(40, "UMBRELLA", [], "E40"), title: "Checkout redesign" },
  ];
  const [territory] = groupHive(hexes).territories;

  test("the tab names the epic, its title and how many of its children merged", () => {
    const words = territoryWords(territory!);
    expect(words.name).toBe("E40");
    expect(words.title).toBe("Checkout redesign");
    expect(words.progress).toBe("2/7");
    expect(words.label).toBe("E40 · Checkout redesign · 2 of 7 merged · 1 asks you · 1 blocked · 1 task open");
  });

  test("each count is a word, the coloured ones with their tone for a dot; a count of none is left out", () => {
    expect(territoryWords(territory!).counts).toEqual([
      { key: "merged", text: "2 of 7 merged", tone: "merged" },
      { key: "asks", text: "1 asks you", tone: "question" },
      { key: "blocked", text: "1 blocked", tone: "blocked" },
      { key: "open", text: "1 task open", tone: null },
    ]);
    const [quiet] = groupHive([hex(40, "UMBRELLA"), hex(41, "TODO", [40]), hex(42, "TODO", [40])]).territories;
    expect(territoryWords(quiet!).counts).toEqual([
      { key: "merged", text: "0 of 2 merged", tone: "merged" },
      { key: "open", text: "2 tasks open", tone: null },
    ]);
  });

  test("a territory is open on a phone by default while a child needs the user", () => {
    expect(territoryWords(territory!).needsYou).toBe(true);
    const [quiet] = groupHive([hex(40, "UMBRELLA"), hex(41, "BLOCKED", [40])]).territories;
    expect(territoryWords(quiet!).needsYou).toBe(false);
  });
});

describe("umbrellaPlaceFor", () => {
  const batch = (id: string, mark: string, source: Batch["source"]) =>
    ({ id, name: id, mark, source, state: "open" }) as unknown as Batch;
  const workspace = {
    batches: {
      b2: batch("b2", "E40", { type: "epic", ref: "acme/demo#40" }),
      run: batch("run", "I12", { type: "iteration", project: "acme/1" }),
    },
  };
  const place = umbrellaPlaceFor(workspace);

  test("a child's umbrellas: its epic batch's epic first, then its parent", () => {
    expect(place({ repo: "acme/demo", n: 47, batch: "b2", parent: "acme-demo-45" as ItemId })).toEqual({
      umbrellas: ["acme-demo-40", "acme-demo-45"],
      epicName: "#47",
    });
    expect(place({ repo: "acme/demo", n: 41, batch: "b2", parent: "acme-demo-40" as ItemId }).umbrellas).toEqual(["acme-demo-40"]);
    expect(place({ repo: "acme/demo", n: 12, batch: "run", parent: "acme-demo-9" as ItemId }).umbrellas).toEqual(["acme-demo-9"]);
    expect(place({ repo: "acme/demo", n: 13 }).umbrellas).toEqual([]);
  });

  test("the epic of its own batch is named by the batch's mark, never its own umbrella", () => {
    expect(place({ repo: "acme/demo", n: 40, batch: "b2" })).toEqual({ umbrellas: [], epicName: "E40" });
  });
});
