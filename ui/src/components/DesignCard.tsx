import { useEffect, useRef } from "react";
import { useReply } from "../hooks/useReply";
import { designAnswered, designCard, partsMadeNote, type DesignQuestion } from "../model/brainstorm";
import { itemFlowName } from "../model/flowChoice";
import { inboxAnswer } from "../model/inboxDocs";
import { itemNumber } from "../model/mergeCard";
import { awaitsAnswer } from "../model/types";
import type { QuestionCardProps } from "./QuestionCard";
import { Button } from "./ui/Button";
import { Card } from "./ui/Card";
import { TextArea } from "./ui/TextArea";
import { TextLink } from "./ui/TextLink";

export type DesignCardProps = QuestionCardProps & { question: DesignQuestion };

/**
 * The DESIGN card (board 5.7, spec §6.3): the end of a Brainstorm flow, in the plan's violet. Its five fields (Goal,
 * Approach, Parts, Not doing, Open points; a field of several lines, Parts, a list) and "about <n> words" in its head.
 * Approve writes nothing (the engine refuses `Approve`, R15): it stays pressed ("Approved") and opens, under a rule, the
 * next steps the Question names (`next`: Make issues from this, Start a Feature flow), each one answer that approves
 * and starts it. Change… opens a field whose words go back to the agent as the answer; Approve closes it, Change…
 * takes back the Approve. No clarify (R17). A part made into an issue (`made`, R27) shows its issue (a link on GitHub).
 * Once a part has its issue the card takes no change and no Start a Feature flow (R26, R27): it says so, and offers only
 * Make issues for the rest (the Item panel's Stop ends the Item). The stage and the change's draft are
 * kept above the card (`memory`, per asking; `drafts`). Once answered, the card says the choice in words.
 */
export function DesignCard({ question, item, flows, isEntering, answering, drafts, memory, writable, send, now, onAnswered, onNotice }: DesignCardProps) {
  const { isSending, reply } = useReply({
    lock: answering,
    id: question.id,
    send,
    onNotice,
    onAnswered() {
      drafts.clear(question.id);
      onAnswered();
    },
  });
  const view = designCard(question, item, item ? itemFlowName(flows ?? {}, item) : "Brainstorm");
  const isOpen = awaitsAnswer(question);
  const isLocked = isSending || !writable;
  const asking = `${question.id}@${question.askedAt}`;
  const draft = drafts.get(question.id) ?? "";
  // A change the user began (a draft kept above the card) shows its field again.
  const stage = memory.designStage(asking) ?? (draft !== "" ? "changing" : null);
  const isApproved = stage === "approved";
  const isChanging = stage === "changing";
  const isPartlyMade = view.partsMade > 0;
  const field = useRef<HTMLTextAreaElement>(null);
  const focusesField = useRef(false);
  useEffect(() => {
    if (isChanging && focusesField.current) {
      focusesField.current = false;
      field.current?.focus();
    }
  }, [isChanging]);
  const answer = (text: string) => void reply("Answer", () => inboxAnswer(question, text, [], now()));
  const answered = designAnswered(question.answer, question.next);
  const nextSteps = (
    <Card.Actions data-part="design-next">
      {view.next.map((step) => (
        <Button key={step.answer} data-action="design-next" data-answer={step.answer} data-question={question.id} disabled={isLocked} onClick={() => answer(step.answer)}>
          {step.words}
        </Button>
      ))}
    </Card.Actions>
  );

  return (
    <Card kind="design" entering={isEntering} waits={isOpen} data-testid={`question-${question.id}`}>
      <Card.Head label={view.head} time={view.words} />
      <Card.Title>{view.title}</Card.Title>
      {view.fields.map((each, index) => (
        // A field is its place: a design may name two alike.
        <Card.Field key={index} label={each.label}>
          {each.lines.length > 1 || each.lines.some((line) => line.made !== null) ? (
            <Card.List>
              {each.lines.map((line, at) => (
                <li key={at}>
                  {line.text}
                  {line.made === null ? null : (
                    <>
                      {" · "}
                      {line.made.url === null ? itemNumber(line.made.number) : <TextLink href={line.made.url} look="inline">{itemNumber(line.made.number)}</TextLink>}
                    </>
                  )}
                </li>
              ))}
            </Card.List>
          ) : (
            each.lines[0]?.text
          )}
        </Card.Field>
      ))}
      {isOpen && isPartlyMade ? (
        <>
          <Card.Note tone="attention">{partsMadeNote(view.partsMade)}</Card.Note>
          {nextSteps}
        </>
      ) : isOpen ? (
        <>
          {isChanging ? (
            <TextArea
              ref={field}
              label="Change"
              look="field"
              typing="prose"
              rows={3}
              placeholder="Tell the agent what to change"
              value={draft}
              disabled={isLocked}
              data-action="design-change-text"
              onChange={(event) => drafts.set(question.id, event.target.value)}
            />
          ) : null}
          <Card.Actions data-part="design-actions">
            <Button variant="primary" data-action="design-approve" data-question={question.id} aria-pressed={isApproved} disabled={isLocked} onClick={() => memory.setDesignStage(asking, "approved")}>
              {isApproved ? "Approved" : "Approve"}
            </Button>
            {isChanging ? (
              <Button variant="plan" data-action="design-change" data-question={question.id} disabled={isLocked || draft.trim() === ""} onClick={() => answer(draft.trim())}>
                Send
              </Button>
            ) : (
              <Button
                variant="plan"
                data-action="design-change-open"
                data-question={question.id}
                disabled={isLocked}
                onClick={() => {
                  focusesField.current = true;
                  memory.setDesignStage(asking, "changing");
                }}
              >
                Change…
              </Button>
            )}
          </Card.Actions>
          {isApproved ? <Card.Ruled>{nextSteps}</Card.Ruled> : null}
        </>
      ) : answered ? (
        <Card.Note>{answered}</Card.Note>
      ) : null}
      {question.relayNote ? <Card.Note>{question.relayNote}</Card.Note> : null}
    </Card>
  );
}
