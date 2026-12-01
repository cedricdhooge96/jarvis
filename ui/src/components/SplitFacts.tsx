import type { SplitCard } from "../model/splitCard";
import { Card } from "./ui/Card";
import { FactList } from "./ui/FactList";

/**
 * A split card's sub-issue (issue #37), under its title and over its options: the title its Yes gives the sub-issue and
 * who has it, in the QA card's boxed facts (`FactList` `boxed`), then the text its body copies, kept as written
 * (`Card.Draft`). The card around it is the plain gold card: its options (Yes recommended, its why behind the ?) and
 * the free answer, whose first line is the title.
 */
export function SplitFacts({ card }: { card: SplitCard }) {
  return (
    <>
      <FactList look="boxed" data-part="split">
        <FactList.Item term="Sub-issue">{card.title}</FactList.Item>
        <FactList.Item term="Assigned" tone="muted">
          you
        </FactList.Item>
      </FactList>
      {card.body === "" ? null : <Card.Draft>{card.body}</Card.Draft>}
    </>
  );
}
