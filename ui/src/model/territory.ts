/**
 * An umbrella's territory in the hive (issue #45, design U1 "Territory"): an umbrella Item's children sit together on
 * one ground under a tab that names the epic, and the umbrella's own cell goes (the tab is the epic). Which children:
 * the hive's cells whose umbrellas (`umbrellaPlaceFor`: the epic of their `epic` batch, then their issue's parent,
 * the engine's `Item.parent`) name an umbrella cell of the same view; a child of two sits under the first. The
 * territory ranks at its most urgent child, its children keep their own order inside it, and every other cell keeps
 * the view model's order (`groupHive`). Pure: no DOM, no I/O; the layout is `geometry.ts`'s `hiveLayout`.
 */
import type { Batch } from "../protocol/generated/Batch";
import type { Item } from "../protocol/generated/Item";
import type { ItemId } from "../protocol/generated/ItemId";
import type { Workspace } from "../protocol/generated/Workspace";
import type { EpicKey } from "./geometry";
import type { Hex } from "./hex";
import { groupCounts, itemId } from "./items";
import type { Tone } from "./types";

/** One umbrella's territory: its umbrella's cell (the tab), its children in their order, and where they begin in `cells`. */
export type Territory = {
  key: EpicKey;
  umbrella: Hex;
  children: readonly Hex[];
  /** The index of its first child in `HiveGroups.cells`: its children follow it, together. */
  first: number;
};

/** The hive's cells in their shown order (each territory's children together, no umbrella that leads one), and its territories. */
export type HiveGroups = { cells: readonly Hex[]; territories: readonly Territory[] };

/** A territory's key: its umbrella's id, as a phone fold's (`EpicKey`). */
export function territoryKey(umbrella: ItemId): EpicKey {
  return `epic:${umbrella}`;
}

/** The Item id an `epic` batch's source names (`owner/repo#n`); null for any other source or a ref that names none. */
function epicOf(batch: Pick<Batch, "source"> | undefined): ItemId | null {
  if (batch?.source.type !== "epic") {
    return null;
  }
  const found = /^([\w.-]+\/[\w.-]+)#([0-9]+)$/.exec(batch.source.ref);
  return found?.[1] && found[2] ? itemId({ repo: found[1], n: Number(found[2]) }) : null;
}

/**
 * Where each Item may sit (`Hex.umbrellas`, `Hex.epicName`): its epic batch's epic, then its issue's parent, never
 * itself; a tab names the epic of its own batch by the batch's mark (`E40`), any other umbrella `#<n>`.
 */
export function umbrellaPlaceFor(
  workspace: { batches: Partial<Record<string, Pick<Batch, "source" | "mark">>> } | Pick<Workspace, "batches"> | null | undefined,
): (item: Pick<Item, "repo" | "n" | "batch" | "parent"> & { id?: ItemId }) => Pick<Hex, "umbrellas" | "epicName"> {
  return (item) => {
    const own = itemId(item);
    const batch = item.batch === undefined ? undefined : workspace?.batches[item.batch];
    const epic = epicOf(batch);
    const umbrellas = [...new Set([epic, item.parent ?? null])].filter((id): id is ItemId => id !== null && id !== own);
    return { umbrellas, epicName: epic === own && batch ? batch.mark : `#${item.n}` };
  };
}

/**
 * The hive's cells grouped by umbrella. A cell sits under the first of its umbrellas that is an umbrella cell of
 * `hexes`; an umbrella with a child leads a territory and is no child itself (an umbrella left with no child keeps its
 * cell, and may then be a child). Walking `hexes` in their order, a territory's children all come at its first one,
 * so it ranks at its most urgent child.
 */
export function groupHive(hexes: readonly Hex[]): HiveGroups {
  const umbrellas = new Map(hexes.filter((hex) => hex.itemClass === "umbrella").map((hex) => [hex.id, hex]));
  const chosen = new Map(
    hexes.flatMap((hex) => {
      const umbrella = hex.umbrellas.find((id) => id !== hex.id && umbrellas.has(id));
      return umbrella === undefined ? [] : [[hex.id, umbrella] as const];
    }),
  );
  // The leaders: each umbrella some cell chose, until every one has a child that leads nothing itself.
  let leaders = new Set(chosen.values());
  for (;;) {
    const kept = new Set([...leaders].filter((umbrella) => hexes.some((hex) => !leaders.has(hex.id) && chosen.get(hex.id) === umbrella)));
    if (kept.size === leaders.size) {
      break;
    }
    leaders = kept;
  }
  const childrenOf = (umbrella: ItemId) => hexes.filter((hex) => !leaders.has(hex.id) && chosen.get(hex.id) === umbrella);
  const cells: Hex[] = [];
  const territories: Territory[] = [];
  const placed = new Set<ItemId>();
  for (const hex of hexes) {
    if (leaders.has(hex.id)) {
      continue;
    }
    const umbrella = chosen.get(hex.id);
    const leader = umbrella === undefined || !leaders.has(umbrella) ? undefined : umbrellas.get(umbrella);
    if (leader === undefined) {
      cells.push(hex);
    } else if (!placed.has(leader.id)) {
      placed.add(leader.id);
      const children = childrenOf(leader.id);
      territories.push({ key: territoryKey(leader.id), umbrella: leader, children, first: cells.length });
      cells.push(...children);
    }
  }
  return { cells, territories };
}

/** One count of a territory: a word, and the tone of its dot (none: a muted word with no dot). */
export type TerritoryCount = { key: "merged" | "asks" | "blocked" | "open"; text: string; tone: Extract<Tone, "merged" | "question" | "blocked"> | null };

/** What a territory says: its tab's words, its counts, the tab's accessible name, and whether a child needs the user. */
export type TerritoryWords = {
  /** The epic's short name: `E40`, or `#40`. */
  name: string;
  title: string;
  /** Merged of all: `2/6`. */
  progress: string;
  counts: TerritoryCount[];
  /** `E40 · Checkout redesign · 2 of 6 merged · 1 asks you · 1 blocked · 1 task open`. */
  label: string;
  /** A child needs the user (board 0.2's group): a phone opens the territory's fold by default. */
  needsYou: boolean;
};

/** A territory's words (design U1): every count a word, a coloured one with its dot; none of a count is left out, but merged. */
export function territoryWords(territory: Pick<Territory, "umbrella" | "children">): TerritoryWords {
  const { umbrella, children } = territory;
  const groups = groupCounts(children.map((child) => child.label));
  const total = children.length;
  const counts: TerritoryCount[] = [{ key: "merged", text: `${groups.done} of ${total} merged`, tone: "merged" }];
  if (groups["needs-you"] > 0) {
    counts.push({ key: "asks", text: `${groups["needs-you"]} asks you`, tone: "question" });
  }
  if (groups.problem > 0) {
    counts.push({ key: "blocked", text: `${groups.problem} blocked`, tone: "blocked" });
  }
  if (groups.waits > 0) {
    counts.push({ key: "open", text: `${groups.waits} task${groups.waits === 1 ? "" : "s"} open`, tone: null });
  }
  return {
    name: umbrella.epicName,
    title: umbrella.title,
    progress: `${groups.done}/${total}`,
    counts,
    label: [umbrella.epicName, umbrella.title, ...counts.map((count) => count.text)].join(" · "),
    needsYou: groups["needs-you"] > 0,
  };
}
