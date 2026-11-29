import { inboxAnswer } from "../model/inboxDocs";
import type { MergeCard as MergeCardModel } from "../model/mergeCard";
import { refusalText } from "../model/reasked";
import { awaitsAnswer } from "../model/types";
import { useReply } from "../hooks/useReply";
import type { QuestionCardProps } from "./QuestionCard";
import { Button } from "./ui/Button";
import { Card } from "./ui/Card";
import { CheckRows } from "./ui/CheckRows";
import { TextLink } from "./ui/TextLink";

export type MergeCardProps = QuestionCardProps & { card: MergeCardModel };

/** Only an https link opens: what `Links` shows of an Item's links. */
const isSafe = (url: string) => /^https:\/\//.test(url);

/**
 * The MERGE? card (board 6.1): its head (`MERGE? · #206 · PR #120`, the repository on the right, R17), the Item's
 * title, the four check rows, the size of the change, the PR's links, the only-check note, and Merge and Wait.
 * Merge sends the first option, `Merge now` (R2); Wait the second. No free answer and no "I need to clarify" (R20).
 * Both buttons lock while a reply is on its way or the HUD cannot write. Closed, the card keeps its rows and says the
 * answer taken. Asked again (the head moved), it says first why the earlier answer was not taken, as any card does.
 */
export function MergeCard({ question, card, isEntering, answering, writable, send, now, onAnswered, onNotice }: MergeCardProps) {
  const { isSending, reply } = useReply({ lock: answering, id: question.id, send, onNotice, onAnswered });
  const isOpen = awaitsAnswer(question);
  const isLocked = isSending || !writable;
  const answer = (text: string) => void reply("Answer", () => inboxAnswer(question, text, [], now()));
  // The option's place is the hook the app's specs press (`e2e-app/support.mjs` `answer`).
  const hooks = (option: number) => ({ "data-action": "answer", "data-question": question.id, "data-option": String(option) });
  return (
    <Card kind="merge" entering={isEntering} waits={isOpen} data-testid={`question-${question.id}`}>
      <Card.Head label={card.head} time={card.repo} />
      <Card.Title>{card.title}</Card.Title>
      {question.refusedBefore ? <Card.Note>{refusalText(question.refusedBefore)}</Card.Note> : null}
      <CheckRows rows={card.rows} ground="merge" />
      <Card.Size>{card.size}</Card.Size>
      {isSafe(card.prUrl) ? (
        <Card.Links>
          <TextLink look="label" href={card.prUrl}>
            Open the PR
          </TextLink>
          <TextLink look="label" href={card.diffUrl}>
            See the diff
          </TextLink>
        </Card.Links>
      ) : null}
      {card.note ? <Card.Note tone="attention">{card.note}</Card.Note> : null}
      {isOpen ? (
        <Card.Actions>
          <Button variant="primary" {...hooks(0)} disabled={isLocked} onClick={() => answer(card.merge)}>
            Merge
          </Button>
          <Button variant="dim" {...hooks(1)} disabled={isLocked} onClick={() => answer(card.wait)}>
            Wait
          </Button>
        </Card.Actions>
      ) : question.answer ? (
        <Card.Note>{`You answered: ${question.answer}`}</Card.Note>
      ) : null}
      {question.relayNote ? <Card.Note>{question.relayNote}</Card.Note> : null}
    </Card>
  );
}
