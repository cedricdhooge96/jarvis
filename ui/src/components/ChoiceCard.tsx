import { useEffect, useRef, useState, type ReactNode } from "react";
import { awaitsAnswer } from "../model/types";
import { isSessionChoice } from "../model/brainstorm";
import { canClarify } from "../model/questionColumn";
import { inboxAnswer, inboxClarify } from "../model/inboxDocs";
import { refusalText } from "../model/reasked";
import type { PlainCard, QaCard } from "../model/questionCard";
import type { Attachment } from "../protocol/generated/Attachment";
import { useAssets, useAttach } from "../hooks/useAttach";
import { useReply } from "../hooks/useReply";
import { Attachments } from "./Attachments";
import type { QuestionCardProps } from "./QuestionCard";
import { TextForm } from "./TextForm";
import { Button } from "./ui/Button";
import { Card } from "./ui/Card";
import { Meter } from "./ui/Meter";
import { OptionRow } from "./ui/OptionRow";
import { TextLink } from "./ui/TextLink";

export type ChoiceCardProps = QuestionCardProps & {
  card: PlainCard | QaCard;
};

/**
 * The body of a plain Question card: first, on a Question asked again, the answer before it the
 * engine did not take and why (`refusedAnswers`); a confirm's draft, the options (the recommended
 * one marked, the first stop of a choice's group, and with its `why` a ? beside it that opens why and the evidence,
 * `OptionRow.Why`, issue #25, so no loose evidence line repeats it; a choice's a radio group, `OptionRow.Group`, one press still the answer; a confirm's
 * buttons), the evidence and the free answer, which a text Question starts from its prefill. An
 * answer goes out as the `answer` doc `inboxAnswer` writes; the card stays locked until the reply,
 * and the snapshot closes it. A typed answer uploads the card's files first and carries their
 * records. A choice about an Item also offers "I need to clarify": an answer with `clarify` and
 * the free answer's text (no files), which leaves the card open, waiting for the user. The focus queue's card (issue #13)
 * also offers Skip for now (never the Item's Skip), which sends nothing and puts the card at the queue's end. Read-only
 * (a closed Question, opened from its row) the options are rows, the chosen one marked, and a
 * free answer shows as written, with the files it carried. A start card is no plain card (`StartCard`). A window card (board 5.13) shows the
 * usage window it asks about as a bar (`Meter`) under its options, its reset time the evidence under the bar. Board 5.7's
 * approaches (a choice with `notes`, Ruling R19) show each name over its note (`OptionRow.Approach`). A plan is no plain card:
 * the Plan card (`PlanCard`) has its own body. A design pick shows its one Design artifact as a link once, above the
 * artboards its options name (`link`, issue #26), as the MERGE? card shows its PR's links. A Worker's choice (issue #62:
 * Yes and No, or its own options) adds Other as its last radio: a press checks it and opens the free answer with its
 * paperclip, focused, and sends nothing; a press on an option sends it at once, as on any choice.
 */
export function ChoiceCard({ question, card, drafts, answering, writable, send, now, queue, onAnswered, onClarified, onNotice }: ChoiceCardProps) {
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
  const attach = useAttach(`question:${question.id}`);
  const assets = useAssets();
  const isOpen = awaitsAnswer(question);
  // A card whose files upload is locked too.
  const isLocked = isSending || attach.isUploading || !writable;
  const answerDoc = (text: string, attachments: Attachment[]) => inboxAnswer(question, text, attachments, now());
  // An option answers alone; the chosen files go with a typed answer.
  const answer = (text: string) => void reply("Answer", () => answerDoc(text, []));
  // The option on its way: checked while the card is locked for it, none once the reply settled.
  const [pressed, setPressed] = useState<number | null>(null);
  async function answerText(text: string) {
    const attachments = await attach.upload();
    if (attachments !== null && (await reply("Answer", () => answerDoc(text, attachments)))) {
      attach.clear();
    }
  }
  const draft = drafts.get(question.id) ?? (card.kind === "text" ? (card.draft ?? "") : "");
  // The free answer takes the focus back once the card unlocks: the lock disabled the pressed button.
  const focusesAnswer = useRef(false);
  useEffect(() => {
    if (focusesAnswer.current && !isLocked) {
      focusesAnswer.current = false;
      document.getElementById(`answer-${card.id}`)?.focus();
    }
  });
  // The card stays, waiting for the user: no row to focus, only the draft to clear.
  const clarify = () =>
    void reply("Clarify", () => inboxClarify(question, draft, now()), () => {
      drafts.clear(question.id);
      focusesAnswer.current = true;
      onClarified();
    });
  const options: readonly string[] = card.options;
  // Board 5.7's approaches: a choice with `notes` (R19) shows each name over its note; the answer is the name.
  const notes = question.kind === "choice" ? question.notes : undefined;
  const words = (option: string, index: number) => (notes ? <OptionRow.Approach name={option} note={notes[index] || null} /> : option);
  const freeAnswer = question.answer && !options.includes(question.answer) ? question.answer : null;
  // A choice's options are a radio group: one of them is the answer (a confirm's Yes and No stay buttons).
  const isRadioGroup = card.kind === "choice" && card.options.length > 0;
  // Every plain card keeps its free answer, the window card too (P3 Task 17); a confirm has no clarify (`canClarify`).
  const takesText = card.allowsText;
  // Issue #62: a Worker's choice offers its free answer as the last radio, Other, which opens the field (a draft keeps it
  // open); any other card shows the field under its options.
  const asksOther = takesText && isRadioGroup && "freeAnswer" in card && card.freeAnswer === "other";
  const [otherChosen, setOtherChosen] = useState(() => draft !== "");
  const showsField = takesText && (!asksOther || otherChosen);
  // Issue #25: on an open card the recommended option says why, with its evidence under it, so no loose line repeats it.
  const why = isOpen && card.recommendedIndex >= 0 && "why" in card && card.why !== undefined ? card.why : null;
  const withWhy = (index: number, row: ReactNode) =>
    why !== null && index === card.recommendedIndex ? (
      <OptionRow.Why key={index} why={why} evidence={card.evidence}>
        {row}
      </OptionRow.Why>
    ) : (
      row
    );
  return (
    <>
      {question.refusedBefore ? <Card.Note>{refusalText(question.refusedBefore)}</Card.Note> : null}
      {card.kind === "confirm" && card.draft ? <Card.Draft>{card.draft}</Card.Draft> : null}
      {/* Issue #26: a design pick's one Design artifact, above the artboards its options name. */}
      {"link" in card && card.link ? (
        <Card.Links>
          <TextLink look="label" href={card.link}>
            Open the designs
          </TextLink>
        </Card.Links>
      ) : null}
      {isOpen && isRadioGroup ? (
        <OptionRow.Group aria-label={card.title} initial={Math.max(card.recommendedIndex, 0)}>
          {card.options.map((option, index) =>
            withWhy(
              index,
              <OptionRow.Radio
                // An option is its place: two options may read the same.
                key={index}
              index={index}
              recommended={index === card.recommendedIndex}
              chosen={isSending && pressed === index}
              id={`option-${card.id}-${index}`}
              data-action="answer"
              data-question={card.id}
              data-option={index}
              disabled={isLocked}
              onClick={() => {
                setPressed(index);
                setOtherChosen(false);
                answer(option);
              }}
              >
                {words(option, index)}
              </OptionRow.Radio>,
            ),
          )}
          {asksOther ? (
            <OptionRow.Radio
              index={card.options.length}
              recommended={false}
              chosen={otherChosen}
              id={`option-${card.id}-other`}
              data-action="other"
              data-question={card.id}
              disabled={isLocked}
              onClick={() => {
                // Nothing is sent: the field opens, and takes the focus once it is there.
                focusesAnswer.current = true;
                setOtherChosen(true);
              }}
            >
              Other
            </OptionRow.Radio>
          ) : null}
        </OptionRow.Group>
      ) : card.options.length > 0 ? (
        <Card.Options>
          {card.options.map((option, index) => {
            const letter = String.fromCharCode(65 + index);
            const state = { letter, recommended: index === card.recommendedIndex, chosen: option === question.answer };
            return isOpen ? (
              withWhy(
                index,
                <OptionRow
                  // An option is its place: two options may read the same.
                  key={index}
                  {...state}
                  id={`option-${card.id}-${index}`}
                  data-action="answer"
                  data-question={card.id}
                  data-option={index}
                  disabled={isLocked}
                  onClick={() => answer(option)}
                >
                  {words(option, index)}
                </OptionRow>,
              )
            ) : (
              <OptionRow.Static key={index} {...state}>
                {words(option, index)}
              </OptionRow.Static>
            );
          })}
        </Card.Options>
      ) : null}
      {"window" in card && card.window ? <Meter label={card.window.span} percent={card.window.percent} /> : null}
      {/* A Brainstorm session's card names its flow in its head: its "asked by worker" line says nothing more (board 5.7). */}
      {card.evidence && why === null && !isSessionChoice(question) ? <Card.Evidence>{card.evidence}</Card.Evidence> : null}
      {isOpen && showsField ? (
        <TextForm
          hooks={{ "data-action": "answer-text", "data-question": card.id }}
          id={`answer-${card.id}`}
          label="Free answer"
          clipId={`attach-${card.id}`}
          emptyError="Type an answer to send the attachments"
          value={draft}
          disabled={isLocked}
          attach={attach}
          onChange={(text) => drafts.set(question.id, text)}
          onSend={(text) => void answerText(text)}
        />
      ) : freeAnswer ? (
        <Card.Draft>{freeAnswer}</Card.Draft>
      ) : null}
      {(canClarify(question) && takesText) || (isOpen && queue?.onSkip) ? (
        <Card.Actions data-part="clarify">
          {canClarify(question) && takesText ? (
            <Button data-action="clarify" data-question={card.id} disabled={isLocked} onClick={clarify}>
              I need to clarify
            </Button>
          ) : null}
          {isOpen && queue?.onSkip ? (
            // Issue #13: the focus queue's card goes to the queue's end; nothing is sent.
            <Button data-action="skip" data-question={card.id} onClick={queue.onSkip}>
              Skip for now
            </Button>
          ) : null}
        </Card.Actions>
      ) : null}
      <Attachments items={question.attachments ?? []} getAsset={assets.get} />
      {question.relayNote ? <Card.Note>{question.relayNote}</Card.Note> : null}
    </>
  );
}
