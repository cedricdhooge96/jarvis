import type { OpenCards } from "../model/desk";
import { Button } from "./ui/Button";

/**
 * "Open cards on: Sprint · 2" (board R.3): the batches whose open cards the shown chip does not show, each a link that
 * selects its chip. Nothing with none.
 */
export function OpenCardsOn({ entries, onSelect }: { entries: readonly OpenCards[]; onSelect: (chip: string) => void }) {
  if (entries.length === 0) {
    return null;
  }
  return (
    <span className="flex flex-wrap items-center gap-x-4" data-part="open-cards-on">
      {entries.map((entry) => (
        <Button key={entry.value} variant="link" onClick={() => onSelect(entry.value)}>
          {`Open cards on: ${entry.batch} · ${entry.count}`}
        </Button>
      ))}
    </span>
  );
}
