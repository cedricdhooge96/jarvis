import type { BatchChip, ChipValue } from "../model/batches";
import type { BatchId } from "../protocol/generated/BatchId";
import { FilterBar, type FilterOption } from "./ui/FilterBar";
import { CogIcon } from "./ui/LineIcon";

export type BatchChipsProps = {
  /** The chips (`batchChips`); none: the row is not drawn. */
  chips: readonly BatchChip[];
  /** The chip shown now (`shownChip`). */
  value: ChipValue;
  onValueChange(value: ChipValue): void;
  /** The batch whose menu is open; null: none. */
  menu: BatchId | null;
  /** The id of a batch's menu (its cog's `aria-controls`). */
  menuId(batch: BatchId): string;
  /** A batch's cog: opens its menu, or shuts it while it is open. */
  onMenu(batch: BatchId): void;
};

/**
 * The batch chips over the hive (board 5.1, D4 P3-A A): "Show", then `All`, each batch with its merged and whole
 * counts, and the loose Items; a done batch's chip is green with its word (D9). A chip filters the hive; the cog joined
 * after a batch's chip ("Settings of <name>", issue #35) opens that batch's menu under the chips, on the desktop, the
 * phone and a remote tab alike.
 */
export function BatchChips({ chips, value, onValueChange, menu, menuId, onMenu }: BatchChipsProps) {
  if (chips.length === 0) {
    return null;
  }
  const options = chips.map(
    ({ batch, ...chip }): FilterOption<ChipValue> =>
      batch === undefined
        ? chip
        : { ...chip, action: { label: `Settings of ${batch}`, icon: <CogIcon />, expanded: menu === chip.value, controls: menuId(chip.value), onPress: () => onMenu(chip.value) } },
  );
  return <FilterBar label="Show" value={value} options={options} onValueChange={onValueChange} data-part="batch-chips" />;
}
