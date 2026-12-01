import type { DisputeCard } from "../model/disputeCard";
import { FactList } from "./ui/FactList";

/**
 * A dispute card's facts (issue #31), under its title and over its options: the finding the worker disputes (its
 * severity, file and line in the mono face), what the reviewer says, who found it, and the worker's reason with its
 * evidence, in the QA card's boxed facts (`FactList` `boxed`). The card around it is the plain gold card: its options,
 * each over its example, and the free answer, which goes to the worker and to the next review.
 */
export function DisputeFacts({ card }: { card: DisputeCard }) {
  return (
    <FactList look="boxed" data-part="dispute">
      <FactList.Item term="Finding" kind="code">
        {card.finding}
      </FactList.Item>
      <FactList.Item term="Reviewer">{card.says}</FactList.Item>
      {card.foundBy === null ? null : (
        <FactList.Item term="Found by" tone="muted">
          {card.foundBy}
        </FactList.Item>
      )}
      <FactList.Item term="Worker">{card.reason}</FactList.Item>
    </FactList>
  );
}
