import type { ItemId } from "../protocol/generated/ItemId";
import { Button } from "./ui/Button";
import { Label } from "./ui/Label";

/** An Item whose open Questions the selection hides: its short name and how many there are. */
export type ElsewhereItem = { id: ItemId; name: string; count: number };

/**
 * One line above the cards naming the Items whose open Questions the selection hides; each name
 * selects its Item. Nothing when there is none.
 */
export function Elsewhere({ items, onSelect }: { items: readonly ElsewhereItem[]; onSelect(id: ItemId): void }) {
  if (items.length === 0) {
    return null;
  }
  return (
    <p className="flex flex-wrap items-center gap-2">
      <Label>Open questions on</Label>
      {items.map(({ id, name, count }) => (
        <Button key={id} variant="attention" data-action="select" data-item={id} onClick={() => onSelect(id)}>
          {count > 1 ? `${name} (${count})` : name}
        </Button>
      ))}
    </p>
  );
}
