import { useId, useState } from "react";
import type { CleanUpCard as CleanUpCardModel } from "../model/cleanUpCard";
import { inboxAnswer } from "../model/inboxDocs";
import { refusalText } from "../model/reasked";
import { recommendedIndex } from "../model/recommended";
import { mayAnswer, REMOVE_AT_THE_DESKTOP } from "../model/role";
import { awaitsAnswer } from "../model/types";
import { useReply } from "../hooks/useReply";
import type { QuestionCardProps } from "./QuestionCard";
import { Card } from "./ui/Card";
import { FoldToggle } from "./ui/FoldToggle";
import { OptionRow } from "./ui/OptionRow";

export type CleanUpCardProps = QuestionCardProps & { card: CleanUpCardModel };

/**
 * The clean-up card (board 6.2): its head (`QUESTION · #108 · gh-108`, "Clean up" on the right, R17), the Question,
 * the first three files in a mono box, the options as today's option rows (Keep recommended, Remove), sent as
 * written, and "Show the files", which unfolds the worktree's folder and every line in the same box (R4) and then
 * reads "Hide the files". No free answer and no "I need to clarify" (R20). A remote HUD may not Remove (§10 rule
 * 7): that option is disabled and a note says why. Closed, the options are read-only, the answer marked.
 */
export function CleanUpCard({ question, card, role, isEntering, answering, writable, send, now, onAnswered, onNotice }: CleanUpCardProps) {
  const { isSending, reply } = useReply({ lock: answering, id: question.id, send, onNotice, onAnswered });
  const [isUnfolded, setUnfolded] = useState(false);
  // The option on its way: checked while the card is locked for it.
  const [pressed, setPressed] = useState<number | null>(null);
  const filesId = useId();
  const isOpen = awaitsAnswer(question);
  const isLocked = isSending || !writable;
  const options = question.kind === "choice" ? question.options : [];
  const recommended = question.kind === "choice" ? recommendedIndex(options, question.recommended) : -1;
  const isRefused = (option: string) => !mayAnswer(role, question.id, option);
  const lines = isUnfolded ? [card.worktree, ...card.all] : card.shown;
  return (
    <Card kind="question" entering={isEntering} waits={isOpen} data-testid={`question-${question.id}`}>
      <Card.Head label={card.head} time={card.step} />
      <Card.Title>{card.title}</Card.Title>
      {question.refusedBefore ? <Card.Note>{refusalText(question.refusedBefore)}</Card.Note> : null}
      {/* Hidden, never unmounted, while it has no line: the toggle's `aria-controls` always names it. */}
      <Card.Draft face="mono" id={filesId} hidden={lines.length === 0}>
        {lines.join("\n")}
      </Card.Draft>
      {isOpen ? (
        <OptionRow.Group aria-label={card.title} initial={Math.max(recommended, 0)}>
          {options.map((option, index) => (
            <OptionRow.Radio
              // An option is its place: two options may read the same.
              key={index}
              index={index}
              recommended={index === recommended}
              chosen={isSending && pressed === index}
              id={`option-${question.id}-${index}`}
              data-action="answer"
              data-question={question.id}
              data-option={index}
              disabled={isLocked || isRefused(option)}
              onClick={() => {
                setPressed(index);
                void reply("Answer", () => inboxAnswer(question, option, [], now()));
              }}
            >
              {option}
            </OptionRow.Radio>
          ))}
        </OptionRow.Group>
      ) : (
        <Card.Options>
          {options.map((option, index) => (
            <OptionRow.Static key={index} letter={String.fromCharCode(65 + index)} recommended={index === recommended} chosen={option === question.answer}>
              {option}
            </OptionRow.Static>
          ))}
        </Card.Options>
      )}
      {isOpen && options.some(isRefused) ? <Card.Note>{REMOVE_AT_THE_DESKTOP}</Card.Note> : null}
      {/* A closed card whose answer is none of its options (an older engine's free answer) says it, as the MERGE? card does. */}
      {!isOpen && question.answer && !options.includes(question.answer) ? <Card.Note>{`You answered: ${question.answer}`}</Card.Note> : null}
      <FoldToggle.Link
        expanded={isUnfolded}
        onToggle={() => setUnfolded((open) => !open)}
        label={isUnfolded ? "Hide the files" : "Show the files"}
        controls={filesId}
        data-action="toggle-files"
      />
      {question.relayNote ? <Card.Note>{question.relayNote}</Card.Note> : null}
    </Card>
  );
}
