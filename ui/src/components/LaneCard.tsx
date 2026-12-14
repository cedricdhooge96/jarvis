import { useEffect, useRef, type KeyboardEvent } from "react";
import { useReply } from "../hooks/useReply";
import { inboxAnswer } from "../model/inboxDocs";
import { LANE_FIXED_WORDS, LANE_FOCUS_WORDS, laneCard, laneCardBatch, type LaneQuestion } from "../model/laneCard";
import { awaitsAnswer, type StoredQuestion } from "../model/types";
import type { QuestionCardProps } from "./QuestionCard";
import { Button } from "./ui/Button";
import { Card } from "./ui/Card";
import { NARROW_ONLY, WIDE_ONLY } from "./ui/shown";

export type LaneCardProps = QuestionCardProps & { question: StoredQuestion & LaneQuestion };

/**
 * APPROVE n's confirm card (board R.7): every PR it approves with its full repository, what a Confirm sends, Back · Esc
 * and Confirm n. The focus opens on Back, and Escape presses it, so an Enter that opened the card and a second Enter
 * never approve a set the user did not read. Each press answers with the engine's own option word for word; the card
 * takes no free answer and no clarify (the engine refuses both). Closed, it says the answer and how the confirm ended.
 */
export function LaneCard({ question, startFacts, isEntering, answering, writable, send, now, onAnswered, onNotice, claimFocus }: LaneCardProps) {
  const { isSending, reply } = useReply({ lock: answering, id: question.id, send, onNotice, onAnswered });
  const batch = laneCardBatch(question);
  const card = laneCard(question, (batch === null ? undefined : startFacts?.batches?.[batch]?.name) ?? "Reviews");
  const isOpen = awaitsAnswer(question);
  const isLocked = isSending || !writable;
  const back = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    // Only after this page's APPROVE n press: a card another device asked, or one shown again, would take the focus from
    // a field the user types in, and their next Space or Enter would answer a card they never read.
    if (isOpen && claimFocus?.() === true) {
      // The card mostly opens from a mouse press of APPROVE n, after which a browser shows no ring on a focus by script:
      // the ring is what tells the user that Enter presses Back (board R.7).
      back.current?.focus({ focusVisible: true });
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps -- the press is claimed once, when the card opens
  }, [isOpen]);

  const answer = (words: string) => void reply(words, () => inboxAnswer(question, words, [], now()));

  function onKeyDown(event: KeyboardEvent<HTMLElement>) {
    if (event.key === "Escape" && isOpen && !isLocked) {
      event.preventDefault();
      answer(card.back);
    }
  }

  return (
    <Card kind="review" entering={isEntering} waits={isOpen} data-testid={`question-${question.id}`} onKeyDown={onKeyDown}>
      <Card.Head label={card.head} time="fast lane" />
      <Card.Title>{card.title}</Card.Title>
      <Card.Note>{card.line}</Card.Note>
      <Card.Ruled look="around">
        <Card.MonoLines lines={card.rows} size="small" data-part="lane-rows" />
      </Card.Ruled>
      {isOpen ? (
        <>
          <Card.Evidence>{LANE_FIXED_WORDS}</Card.Evidence>
          <Card.Answers>
            <Button ref={back} variant="dim" data-action="answer" data-question={question.id} disabled={isLocked} onClick={() => answer(card.back)}>
              Back · Esc
            </Button>
            <Button variant="attention-primary" data-action="answer" data-question={question.id} disabled={isLocked} onClick={() => answer(card.confirm)}>
              <span className={WIDE_ONLY}>{`${card.confirm} · Enter`}</span>
              <span className={NARROW_ONLY}>{card.confirm}</span>
            </Button>
          </Card.Answers>
          <Card.Evidence>{LANE_FOCUS_WORDS}</Card.Evidence>
        </>
      ) : (
        <>
          {card.result === null ? null : <Card.Note tone="attention">{card.result}</Card.Note>}
          {question.answer ? <Card.Note>{`You answered: ${question.answer}`}</Card.Note> : null}
        </>
      )}
    </Card>
  );
}
