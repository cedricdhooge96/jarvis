/**
 * The batch chips over the hive and the batch mark on each cell (board 5.1, D4 P3-A A): `All`, one chip per batch,
 * `<name> · <ended>/<count>` (Ruling R15: the ended count is the engine's `batchViews[id].ended`, merged, skipped or left
 * blocked; a done batch green with `· done`, D9; the Reviews batch's counts are its newest round's), and `loose · <count>`; on a phone each chip's short words (board 5.1's
 * phone: no counts). A chip filters the hive to its Items; an Item of a closed batch is out of the hive (P3 Task 6: the
 * report's Close the batch); the Item panel names the batch an Item is under (`batchNameFor`). Each batch's chip names its
 * batch (`batch`), so its cog opens that batch's menu (issue #35). Pure: no DOM, no I/O.
 */
import type { Batch } from "../protocol/generated/Batch";
import type { BatchId } from "../protocol/generated/BatchId";
import type { BatchView } from "../protocol/generated/BatchView";
import type { Item } from "../protocol/generated/Item";
import type { ItemView } from "../protocol/generated/ItemView";
import type { Workspace } from "../protocol/generated/Workspace";

/** The chip that shows every Item. */
export const ALL = "all";

/** The chip of the loose Items: in no batch, or in a batch that has no chip (a closed one). No batch id has this form. */
export const LOOSE = "loose";

/** Which Items a chip shows: every Item, the loose ones, or one batch's (its id). */
export type ChipValue = string;

/**
 * One chip: what it shows, its words, its short words for a phone, its tone (`done`: the batch is done, green, D9) and,
 * on a batch's chip, the batch's name (its cog opens the batch's menu, issue #35); `All` and the loose chip have none.
 */
export type BatchChip = { value: ChipValue; label: string; short: string; tone: "live" | "done"; batch?: string };

/** A batch's name in a phone's few words (board 5.1's phone: "iter 12"): an iteration's number, else its name. */
function shortName(batch: Pick<Batch, "name" | "source" | "iteration">): string {
  return batch.source.type === "iteration" && batch.iteration !== null ? `iter ${batch.iteration}` : batch.name;
}

/** The batches that have a chip: booting, open or done, in the order they began. A closed batch has none. */
function chippedBatches(workspace: Pick<Workspace, "batches"> | null | undefined): Batch[] {
  return Object.values(workspace?.batches ?? {})
    .filter((batch): batch is Batch => batch !== undefined && batch.state !== "closed")
    .toSorted((left, right) => left.beganAt - right.beganAt);
}

/** Whether an Item counts under the chips: not one a closed batch keeps (its Items all ended; the engine keeps them until their logs are purged). */
function inLiveBatch(workspace: Pick<Workspace, "batches"> | null | undefined): (item: Pick<Item, "batch">) => boolean {
  return (item) => item.batch === undefined || workspace?.batches[item.batch]?.state !== "closed";
}

/**
 * Whether an Item has a hive cell: one a closed batch keeps has none, and neither has a review item that is not taken over
 * (board R.0: its words show on its desk row; a taken-over one runs a Worker, so it has a cell under All).
 */
export function inHive(workspace: Pick<Workspace, "batches"> | null | undefined): (item: Pick<Item, "batch" | "requestedReview">) => boolean {
  const live = inLiveBatch(workspace);
  return (item) => live(item) && (item.requestedReview === undefined || item.requestedReview.takenOver !== undefined);
}

/** The open Reviews batch's id (the Review desk: one at a time); null when there is none or it closed. */
export function reviewsBatch(workspace: Pick<Workspace, "batches"> | null | undefined): BatchId | null {
  return chippedBatches(workspace).find((batch) => batch.source.type === "reviews")?.id ?? null;
}

/** The chip an Item is under: its batch's, or the loose chip when its batch has none. */
function chipOf(item: Pick<Item, "batch">, chipped: ReadonlySet<BatchId>): ChipValue {
  return item.batch !== undefined && chipped.has(item.batch) ? item.batch : LOOSE;
}

/**
 * The chips of the workspace: `All`, each batch with its ended (the engine's view) and whole counts, and `loose · <count>`
 * while a loose Item exists. None while no batch has a chip; one batch alone shows its chip, for its progress (spec §5.5) and its
 * green once done (D9).
 */
export function batchChips(
  workspace: Pick<Workspace, "batches"> | null | undefined,
  items: readonly Pick<Item, "batch">[],
  batchViews: Partial<Record<BatchId, Pick<BatchView, "ended"> & Partial<Pick<BatchView, "items" | "round">>>> | undefined,
): BatchChip[] {
  const batches = chippedBatches(workspace);
  if (batches.length === 0) {
    return [];
  }
  const chipped = new Set(batches.map((batch) => batch.id));
  const hive = items.filter(inLiveBatch(workspace));
  const under = (value: ChipValue) => hive.filter((item) => chipOf(item, chipped) === value);
  const chips = batches.map((batch): BatchChip => {
    const own = under(batch.id);
    const view = batchViews?.[batch.id];
    // The engine's counts (Ruling R15, R41: the epic's own Item is the source, not counted); the HUD's own until a view comes.
    // The Reviews batch never ends, so its life's counts only grow: its chip counts its newest round (design §5.13).
    const round = view?.round;
    const counts = round ? `${batch.name} · ${round.endedCount}/${round.count}` : `${batch.name} · ${view?.ended ?? 0}/${view?.items ?? own.length}`;
    return batch.state === "done"
      ? { value: batch.id, label: `${counts} · done`, short: `${shortName(batch)} · done`, tone: "done", batch: batch.name }
      : { value: batch.id, label: counts, short: shortName(batch), tone: "live", batch: batch.name };
  });
  const loose = under(LOOSE).length;
  return [
    { value: ALL, label: "All", short: "All", tone: "live" },
    ...chips,
    ...(loose > 0 ? [{ value: LOOSE, label: `loose · ${loose}`, short: "loose", tone: "live" } as const] : []),
  ];
}

/** The chip that is shown: `wanted` while a chip has it, else All (its batch closed or went away). */
export function shownChip(chips: readonly Pick<BatchChip, "value">[], wanted: ChipValue): ChipValue {
  return chips.some((chip) => chip.value === wanted) ? wanted : ALL;
}

/** Each Item's chip in `workspace`: its batch's, or the loose chip when its batch has none. */
export function chipFor(workspace: Pick<Workspace, "batches"> | null | undefined): (item: Pick<Item, "batch">) => ChipValue {
  const chipped = new Set(chippedBatches(workspace).map((batch) => batch.id));
  return (item) => chipOf(item, chipped);
}

/**
 * The name of the batch an Item is under, by the chip rule (`chipFor`): its batch's name, or "loose" when it is in no
 * batch or in one with no chip (closed, gone). The Item panel's batch chip (parity M5, boards 5.14, 5.1 and 4.5), so the
 * panel names the batch the cell's chip shows it under.
 */
export function batchNameFor(workspace: Pick<Workspace, "batches"> | null | undefined): (item: Pick<Item, "batch">) => string {
  const chip = chipFor(workspace);
  return (item) => {
    const value = chip(item);
    return value === LOOSE ? LOOSE : (workspace?.batches[value]?.name ?? LOOSE);
  };
}

/** The cells under `shown`, in their order: All shows every cell. */
export function underChip<C extends { chip: ChipValue }>(cells: readonly C[], shown: ChipValue): readonly C[] {
  return shown === ALL ? cells : cells.filter((cell) => cell.chip === shown);
}

/**
 * The batch mark under a cell's number (D4): the engine's `itemViews[id].batchMark` (`E40`, `I12`), `LOOSE` for a loose
 * Item; null (no line) when the snapshot has no view of the Item.
 */
export function batchMark(view: Pick<ItemView, "batchMark"> | undefined): string | null {
  if (view === undefined) {
    return null;
  }
  return view.batchMark ?? "LOOSE";
}
