import { useState } from "react";
import { useReply } from "../hooks/useReply";
import { useWide } from "../hooks/useWide";
import { inboxCommand, inboxReviewAnswer } from "../model/inboxDocs";
import { refusalText } from "../model/reasked";
import { REVIEW_ANSWER_WORDS, reviewCard, reviewText, type ReviewAnswerView, type ReviewQuestion } from "../model/reviewCard";
import { awaitsAnswer, type StoredQuestion } from "../model/types";
import type { ReviewAnswer } from "../protocol/generated/ReviewAnswer";
import type { QuestionCardProps } from "./QuestionCard";
import { Button } from "./ui/Button";
import { Card } from "./ui/Card";
import { Ink } from "./ui/Ink";
import { TextArea } from "./ui/TextArea";
import { TextLink } from "./ui/TextLink";

export type ReviewCardProps = QuestionCardProps & { question: StoredQuestion & ReviewQuestion };

/** The drafts key of the text an answer's field holds, so a card that leaves the column and comes back keeps it. */
const textKey = (question: ReviewQuestion, answer: ReviewAnswer) => `${question.id}:${answer}`;

/** Board R.5's line under the skips: the item's Skip is no review. */
const SKIP_WORDS = "Skip ends the item. It writes nothing to GitHub.";

/**
 * The Review card (board R.5): its head ("REVIEW? 2 of 20 · PR #482", the repository at its end), the PR's title, its
 * author, size and checks, the quick read's summary (or why it failed), its risk and proposal, and the engine's answers
 * with the proposed one gold and filled. Approve and Take over send at once; Request changes and Comment open a text
 * field that starts from the read's draft (or the user's words of a send that was not sent), sent by its own button.
 * See the diff and Open the PR open GitHub; Deep review is drawn and waits for its own task (19b). Skip for now is the
 * focus queue's (it shows the next card and sends nothing); Skip ends the item with a `skip` command and writes nothing
 * to GitHub. On a phone the card shows what board R.5's phone card shows: no files count, the proposed answer and More
 * answers, See the diff, Deep review and the skips, no skip line.
 * Closed, it says the answer taken.
 */
export function ReviewCard(props: ReviewCardProps) {
  const { question, item, position, total, queue, isEntering, answering, writable, send, now, onAnswered, onNotice, drafts } = props;
  const wide = useWide();
  const [editing, setEditing] = useState<ReviewAnswer | null>(null);
  const [moreOpen, setMoreOpen] = useState(false);
  const { isSending, reply } = useReply({ lock: answering, id: question.id, send, onNotice, onAnswered });
  const isOpen = awaitsAnswer(question);
  const isLocked = isSending || !writable;
  const card = reviewCard(question, item, { position, total });
  const threadsOf = (answer: ReviewAnswer) => (question.unsent?.event === answer ? question.unsent.threads : []);
  const textOf = (answer: ReviewAnswer) => drafts.get(textKey(question, answer)) ?? reviewText(question, answer);

  function sendAnswer(answer: ReviewAnswer, body = "") {
    void reply(REVIEW_ANSWER_WORDS[answer], () => inboxReviewAnswer(question, { answer, body, threads: threadsOf(answer) }, now())).then((sent) => {
      if (sent) {
        drafts.clear(textKey(question, answer));
        setEditing(null);
      }
    });
  }

  function press(view: ReviewAnswerView) {
    if (view.opensText) {
      setEditing(view.answer);
      return;
    }
    sendAnswer(view.answer, question.unsent?.event === view.answer ? question.unsent.body : "");
  }

  const answerButton = (view: ReviewAnswerView) => (
    <Button
      key={view.answer}
      variant={view.primary ? "attention-primary" : "attention-secondary"}
      data-action="answer"
      data-question={question.id}
      data-option={String(question.answers.indexOf(view.answer))}
      disabled={isLocked}
      onClick={() => press(view)}
    >
      {view.label}
    </Button>
  );
  const proposedFirst = card.byProposal[0];
  const phoneAnswers = moreOpen ? card.byProposal : proposedFirst?.primary ? [proposedFirst] : [];

  return (
    <Card kind="review" entering={isEntering} waits={isOpen} data-testid={`question-${question.id}`}>
      <Card.Head label={card.head} time={card.repo} />
      <Card.Title>{card.title}</Card.Title>
      <Card.Size>
        {wide ? `${card.facts.line} · ${card.facts.files} · ` : `${card.facts.line} · `}
        {card.facts.checksFail ? <Ink tone="blocked">{card.facts.checks}</Ink> : card.facts.checks}
      </Card.Size>
      {question.refusedBefore ? <Card.Note>{refusalText(question.refusedBefore)}</Card.Note> : null}
      {card.failure !== null ? (
        <Card.Draft>
          <Ink tone="review">{card.failure}</Ink> No answer is proposed. The next start card reads it again.
        </Card.Draft>
      ) : card.summary !== null ? (
        <Card.Draft>{card.summary}</Card.Draft>
      ) : null}
      <Card.Size look="spaced">
        <Ink tone={card.failure === null ? "review" : "idle"}>{card.risk}</Ink>
        <Ink tone={card.failure === null ? "review" : "idle"}>{card.proposal}</Ink>
      </Card.Size>
      {isOpen && editing !== null ? (
        <Card.AnswerForm
          onSubmit={(event) => {
            event.preventDefault();
            sendAnswer(editing, textOf(editing));
          }}
        >
          <TextArea
            label={`${REVIEW_ANSWER_WORDS[editing]} · the read's draft, edit it`}
            look="field"
            typing="prose"
            rows={3}
            value={textOf(editing)}
            disabled={isLocked}
            data-action="review-text"
            onChange={(event) => drafts.set(textKey(question, editing), event.target.value)}
          />
          <Card.Actions>
            <Button type="submit" variant="attention-primary" disabled={isLocked || textOf(editing).trim() === ""}>
              {`Send ${REVIEW_ANSWER_WORDS[editing].toLowerCase()}`}
            </Button>
            <Button type="button" variant="dim" onClick={() => setEditing(null)}>
              Cancel
            </Button>
          </Card.Actions>
        </Card.AnswerForm>
      ) : null}
      {isOpen && wide ? <Card.Answers>{card.answers.map(answerButton)}</Card.Answers> : null}
      {isOpen && !wide ? (
        <Card.Answers look={moreOpen ? "stack" : "pair"}>
          {phoneAnswers.map(answerButton)}
          {moreOpen ? null : (
            <Button variant="attention-secondary" aria-expanded={false} onClick={() => setMoreOpen(true)}>
              More answers
            </Button>
          )}
        </Card.Answers>
      ) : null}
      <Card.Links>
        {card.diffUrl !== null ? (
          <TextLink look="label" href={card.diffUrl}>
            See the diff
          </TextLink>
        ) : null}
        {wide && card.prUrl !== null ? (
          <TextLink look="label" href={card.prUrl}>
            Open the PR
          </TextLink>
        ) : null}
        <Button variant="link" disabled>
          Deep review
        </Button>
      </Card.Links>
      {isOpen ? (
        <>
          <Card.Spread>
            {queue?.onSkip ? (
              <Button variant="dim" onClick={queue.onSkip}>
                Skip for now
              </Button>
            ) : null}
            <Button
              variant="dim"
              size="compact"
              aria-label="Skip: ends the item, writes nothing"
              disabled={isLocked || question.item === null}
              onClick={() => void reply("Skip", () => inboxCommand("skip", question.item, now()))}
            >
              Skip
            </Button>
          </Card.Spread>
          {wide ? <Card.Evidence align="end">{SKIP_WORDS}</Card.Evidence> : null}
        </>
      ) : question.answer ? (
        <Card.Note>{`You answered: ${question.answer}`}</Card.Note>
      ) : null}
      {question.relayNote ? <Card.Note>{question.relayNote}</Card.Note> : null}
    </Card>
  );
}
