import type { CloneView } from "../protocol/generated/CloneView";
import { cloneLine } from "../model/ties";
import { Button } from "./ui/Button";
import { CheckRows } from "./ui/CheckRows";
import { Cluster } from "./ui/Stack";

export type RepoClonesProps = {
  /** The engine's clones of the repository, one per tied machine, in the Tie's order (live, D11). */
  clones: readonly CloneView[];
  /** Try again (`repo.clone`) on one machine; null where the role may not (a remote tab: the desktop's action). */
  onCloneAgain: ((host: string) => void) | null;
};

/**
 * A connected repository's clones (D11; board 3.4's FAILS): a row per machine, found (✓ and its folder), cloning,
 * failed (✗ and the engine's reason) or not there yet, and Try again for each failed one. A failed clone on one
 * machine leaves the others as they are. Used by the Repositories screen and Settings' Machines tab, and (P5-R39) by
 * an Item held CLONE FAILED: its panel, its start-card row and "What holds work now".
 */
export function RepoClones({ clones, onCloneAgain }: RepoClonesProps) {
  if (clones.length === 0) {
    return null;
  }
  const failed = clones.filter((clone) => cloneLine(clone.state).again);
  return (
    <div data-part="repo-clones" className="min-w-0">
      <CheckRows ground="panel" rows={clones.map(({ host, state }) => ({ mark: cloneLine(state).mark, label: host, value: cloneLine(state).words }))} />
      {onCloneAgain === null || failed.length === 0 ? null : (
        <Cluster>
          {failed.map((clone) => (
            <Button key={clone.host} data-action="clone-again" data-machine={clone.host} aria-label={`Try again on ${clone.host}`} onClick={() => onCloneAgain(clone.host)}>
              {`Try again on ${clone.host}`}
            </Button>
          ))}
        </Cluster>
      )}
    </div>
  );
}
