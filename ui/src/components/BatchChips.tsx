import type { BatchChip, ChipValue } from "../model/batches";
import { FilterBar } from "./ui/FilterBar";

export type BatchChipsProps = {
  /** The chips (`batchChips`); none: the row is not drawn. */
  chips: readonly BatchChip[];
  /** The chip shown now (`shownChip`). */
  value: ChipValue;
  onValueChange(value: ChipValue): void;
};

/**
 * The batch chips over the hive (board 5.1, D4 P3-A A): "Show", then `All`, each batch with its merged and whole
 * counts, and the loose Items; a done batch's chip is green with its word (D9). A chip filters the hive.
 */
export function BatchChips({ chips, value, onValueChange }: BatchChipsProps) {
  if (chips.length === 0) {
    return null;
  }
  return <FilterBar label="Show" value={value} options={chips} onValueChange={onValueChange} data-part="batch-chips" />;
}
