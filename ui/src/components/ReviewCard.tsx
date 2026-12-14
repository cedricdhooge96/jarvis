import { useState } from "react";
import { useReply } from "../hooks/useReply";
import { useWide } from "../hooks/useWide";
import { inboxCommand, inboxReviewAnswer } from "../model/inboxDocs";
import { refusalText } from "../model/reasked";
import {
  deepCard,
  draftAnswers,
  factsWords,
  FORK_LINES,
  forkOf,
  keptThreads,
  REVIEW_ANSWER_WORDS,
  reviewCard,
  reviewText,
  sentThreads,
  type DraftThreadView,
  type ReviewAnswerView,
  type ReviewQuestion,
} from "../model/reviewCard";
import { awaitsAnswer, type StoredQuestion } from "../model/types";
import type { ReviewAnswer } from "../protocol/generated/ReviewAnswer";
import type { QuestionCardProps } from "./QuestionCard";
import { Banner } from "./ui/Banner";
import { Button } from "./ui/Button";
import { Card } from "./ui/Card";
import { Ink } from "./ui/Ink";
import { Label } from "./ui/Label";
import { WarningIcon } from "./ui/LineIcon";
import { MonoChip } from "./ui/MonoChip";
import { TextArea } from "./ui/TextArea";
import { TextLink } from "./ui/TextLink";

export type ReviewCardProps = QuestionCardProps & {
  question: StoredQuestion & ReviewQuestion;
};

/** The drafts key of the text an answer's field holds, so a card that leaves the column and comes back keeps it. */
const textKey = (question: ReviewQuestion, answer: ReviewAnswer) =>
  `${question.id}:${answer}`;

/** The drafts keys of a deep review's draft: its summary, each thread's words, and the threads the user dropped. */
const summaryKey = (question: ReviewQuestion) => `${question.id}:deep:summary`;
const threadKey = (question: ReviewQuestion, index: number) =>
  `${question.id}:deep:thread:${index}`;
const droppedKey = (question: ReviewQuestion) => `${question.id}:deep:dropped`;

/** How many threads a phone shows before "+ n more" (board R.6's phone). */
const PHONE_THREADS = 2;

/** Board R.5's line under the skips: the item's Skip is no review. */
const SKIP_WORDS = "Skip ends the item. It writes nothing to GitHub.";

/**
 * The Review card (board R.5): its head ("REVIEW? 2 of 20 · PR #482", the repository at its end), the PR's title, its
 * author, size and checks, the quick read's summary (or why it failed), its risk and proposal, and the engine's answers
 * with the proposed one gold and filled. Approve and Take over send at once; Request changes and Comment open a text
 * field that starts from the read's draft (or the user's words of a send that was not sent), sent by its own button.
 * See the diff and Open the PR open GitHub; Deep review sends the `deepReview` command (board R.6: its draft, once
 * ready at the card's head, takes the read's place: the summary and each thread to edit or drop, its own proposal, the
 * answers that send it as it stands, Run QA where the head may run code; a draft a push made stale proposes Deep review
 * again and refuses Approve). Skip for now is the
 * focus queue's (it shows the next card and sends nothing); Skip ends the item with a `skip` command and writes nothing
 * to GitHub. On a phone the card shows what board R.5's phone card shows: no files count, the proposed answer and More
 * answers, See the diff, Deep review and the skips, no skip line.
 * Closed, it says the answer taken.
 */
export function ReviewCard(props: ReviewCardProps) {
  const {
    question,
    item,
    position,
    total,
    queue,
    isEntering,
    answering,
    writable,
    send,
    now,
    onAnswered,
    onNotice,
    drafts,
  } = props;
  const wide = useWide();
  const [editing, setEditing] = useState<ReviewAnswer | null>(null);
  const [moreOpen, setMoreOpen] = useState(false);
  const { isSending, reply } = useReply({
    lock: answering,
    id: question.id,
    send,
    onNotice,
    onAnswered,
  });
  const isOpen = awaitsAnswer(question);
  const isLocked = isSending || !writable;
  // Its head is in a fork, or the read did not say: it runs none of the PR's code (board R.6).
  const fork = forkOf(item);
  const [editingThread, setEditingThread] = useState<number | null>(null);
  const [threadsOpen, setThreadsOpen] = useState(false);
  const card = reviewCard(question, item, { position, total });
  const deep = deepCard(question, item);
  const draft =
    deep.kind === "draft" || deep.kind === "stale"
      ? item?.requestedReview?.deep?.draft
      : undefined;
  // The draft as the user left it: kept in the drafts, so a card that leaves the column and comes back keeps the edits.
  const dropped = new Set(
    (drafts.get(droppedKey(question)) ?? "")
      .split(",")
      .filter((each) => each !== "")
      .map(Number),
  );
  const kept: DraftThreadView[] =
    draft === undefined
      ? []
      : keptThreads(draft.threads, dropped, (index) =>
          drafts.get(threadKey(question, index)),
        );
  const summary =
    draft === undefined
      ? ""
      : (drafts.get(summaryKey(question)) ?? draft.summary);
  const threadsOf = (answer: ReviewAnswer) =>
    question.unsent?.event === answer ? question.unsent.threads : [];
  const textOf = (answer: ReviewAnswer) =>
    drafts.get(textKey(question, answer)) ?? reviewText(question, answer);

  function sendAnswer(
    answer: ReviewAnswer,
    body = "",
    threads = threadsOf(answer),
  ) {
    void reply(REVIEW_ANSWER_WORDS[answer], () =>
      inboxReviewAnswer(question, { answer, body, threads }, now()),
    ).then((sent) => {
      if (sent) {
        drafts.clear(textKey(question, answer));
        setEditing(null);
        if (sendsDraft(answer)) {
          // The draft went as the user left it: a card asked again starts from the engine's draft, not old edits.
          for (const key of [
            summaryKey(question),
            droppedKey(question),
            ...(draft?.threads ?? []).map((_, index) =>
              threadKey(question, index),
            ),
          ]) {
            drafts.clear(key);
          }
          setEditingThread(null);
        }
      }
    });
  }

  // A take over is no review: only the three review answers send the draft.
  const sendsDraft = (answer: ReviewAnswer) =>
    draft !== undefined && answer !== "takeOver";

  function press(view: ReviewAnswerView) {
    if (sendsDraft(view.answer) && draft !== undefined) {
      // A draft's answer sends the draft as it stands: its summary and the threads kept, with no second text field.
      sendAnswer(view.answer, summary, sentThreads(draft.threads, kept));
      return;
    }
    if (view.opensText) {
      setEditing(view.answer);
      return;
    }
    sendAnswer(
      view.answer,
      question.unsent?.event === view.answer ? question.unsent.body : "",
    );
  }

  const deepReview = () =>
    void reply("Deep review", () =>
      inboxCommand("deepReview", question.item, now()),
    );
  const runQa = () =>
    void reply("Run QA", () =>
      inboxCommand("deepReviewQa", question.item, now()),
    );
  function dropThread(index: number) {
    drafts.set(droppedKey(question), [...dropped, index].join(","));
    if (editingThread === index) {
      setEditingThread(null);
    }
  }

  // A stale draft goes at the commit it reviewed, where GitHub takes no approval; a change request or a comment needs text.
  const refused = (answer: ReviewAnswer) =>
    (deep.kind === "stale" && answer === "approve") ||
    (sendsDraft(answer) && answer !== "approve" && summary.trim() === "");
  const answerButton = (view: ReviewAnswerView) => (
    <Button
      key={view.answer}
      variant={view.primary ? "attention-primary" : "attention-secondary"}
      data-action="answer"
      data-question={question.id}
      data-option={String(question.answers.indexOf(view.answer))}
      disabled={isLocked || refused(view.answer)}
      onClick={() => press(view)}
    >
      {view.label}
    </Button>
  );
  // Board R.6: a draft's answers lead with its proposal; a stale one's with Deep review again, which no answer is.
  const ordered =
    deep.kind === "draft"
      ? draftAnswers(question.answers, deep.proposed)
      : deep.kind === "stale"
        ? draftAnswers(question.answers, null)
        : null;
  const answers = ordered ?? card.answers;
  const byProposal = ordered ?? card.byProposal;
  const again =
    deep.kind === "stale" ? (
      <Button
        key="deep-review-again"
        variant="attention-primary"
        data-action="deep-review"
        disabled={isLocked}
        onClick={deepReview}
      >
        Deep review again
      </Button>
    ) : null;
  const proposedFirst = byProposal[0];
  const phoneAnswers = moreOpen
    ? byProposal
    : proposedFirst?.primary
      ? [proposedFirst]
      : [];
  const facts = factsWords(card, fork, wide);
  // A head that ran no code shows its draft in board R.6's short form, the fork line inside it.
  const forkDraft = deep.kind === "draft" && fork !== null;
  const shownThreads =
    wide || threadsOpen ? kept : kept.slice(0, PHONE_THREADS);
  const hiddenThreads = kept.length - shownThreads.length;

  return (
    <Card
      kind="review"
      entering={isEntering}
      waits={isOpen}
      data-testid={`question-${question.id}`}
    >
      <Card.Head label={card.head} time={card.repo} />
      <Card.Title>{card.title}</Card.Title>
      <Card.Size>
        {facts.lead}
        {facts.checks === null ? null : card.facts.checksFail ? (
          <Ink tone="blocked">{facts.checks}</Ink>
        ) : (
          facts.checks
        )}
      </Card.Size>
      {question.refusedBefore ? (
        <Card.Note>{refusalText(question.refusedBefore)}</Card.Note>
      ) : null}
      {fork !== null && !forkDraft ? (
        <Card.Note tone="attention">{FORK_LINES[fork]}</Card.Note>
      ) : null}
      {deep.kind === "stale" && draft !== undefined ? (
        <>
          <Banner tone="attention" role="status" icon={<WarningIcon />}>
            <Ink tone="review">{deep.banner}</Ink>
          </Banner>
          <Card.Draft>{`${summary} · ${kept.length} inline ${kept.length === 1 ? "comment" : "comments"}`}</Card.Draft>
          <Card.Size look="spaced">
            <Ink tone="review">{deep.proposal}</Ink>
          </Card.Size>
        </>
      ) : deep.kind === "draft" && draft !== undefined ? (
        <>
          {forkDraft && fork !== null ? (
            // Board R.6's fork card in its short form: the fork line leads the draft, in gold, and no field edits it.
            <Card.Draft>
              <Ink tone="review">{FORK_LINES[fork]}</Ink> {summary}
            </Card.Draft>
          ) : (
            <>
              <Card.Evidence>{deep.line}</Card.Evidence>
              <TextArea
                label="Summary"
                look="field"
                typing="prose"
                rows={wide ? 2 : 3}
                value={summary}
                disabled={isLocked || !isOpen}
                data-action="draft-summary"
                onChange={(event) =>
                  drafts.set(summaryKey(question), event.target.value)
                }
              />
              <Label>{`Inline comments · ${kept.length}`}</Label>
            </>
          )}
          {shownThreads.map((thread) => (
            <Card.Thread
              key={thread.index}
              place={thread.place}
              mark={thread.blocks ? <MonoChip.Blocks /> : undefined}
              actions={
                isOpen ? (
                  <>
                    <Button
                      variant="dim"
                      size="compact"
                      aria-label={`Edit ${thread.place}`}
                      aria-pressed={editingThread === thread.index}
                      disabled={isLocked}
                      onClick={() =>
                        setEditingThread(
                          editingThread === thread.index ? null : thread.index,
                        )
                      }
                    >
                      Edit
                    </Button>
                    <Button
                      variant="dim"
                      size="compact"
                      aria-label={`Drop ${thread.place}`}
                      disabled={isLocked}
                      onClick={() => dropThread(thread.index)}
                    >
                      Drop
                    </Button>
                  </>
                ) : null
              }
            >
              {editingThread === thread.index ? (
                <TextArea
                  label={thread.place}
                  look="field"
                  typing="prose"
                  rows={2}
                  value={thread.body}
                  disabled={isLocked}
                  onChange={(event) =>
                    drafts.set(
                      threadKey(question, thread.index),
                      event.target.value,
                    )
                  }
                />
              ) : (
                <span>{thread.body}</span>
              )}
            </Card.Thread>
          ))}
          {hiddenThreads > 0 ? (
            <Button
              variant="quiet"
              aria-expanded={false}
              onClick={() => setThreadsOpen(true)}
            >
              {`+ ${hiddenThreads} more ${hiddenThreads === 1 ? "comment" : "comments"}`}
            </Button>
          ) : null}
          <Card.Size look="spaced">
            <Ink tone="review">{deep.proposal}</Ink>
          </Card.Size>
        </>
      ) : (
        <>
          {card.failure !== null ? (
            <Card.Draft>
              <Ink tone="review">{card.failure}</Ink> No answer is proposed. The
              next start card reads it again.
            </Card.Draft>
          ) : card.summary !== null ? (
            <Card.Draft>{card.summary}</Card.Draft>
          ) : null}
          <Card.Size look="spaced">
            <Ink tone={card.failure === null ? "review" : "idle"}>
              {card.risk}
            </Ink>
            <Ink tone={card.failure === null ? "review" : "idle"}>
              {card.proposal}
            </Ink>
          </Card.Size>
          {deep.kind === "running" ? (
            <Card.Evidence>Deep review runs.</Card.Evidence>
          ) : null}
          {deep.kind === "failed" ? (
            <Card.Evidence>
              The deep review failed. Its reason is in the item&apos;s history.
            </Card.Evidence>
          ) : null}
        </>
      )}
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
            onChange={(event) =>
              drafts.set(textKey(question, editing), event.target.value)
            }
          />
          <Card.Actions>
            <Button
              type="submit"
              variant="attention-primary"
              disabled={isLocked || textOf(editing).trim() === ""}
            >
              {`Send ${REVIEW_ANSWER_WORDS[editing].toLowerCase()}`}
            </Button>
            <Button
              type="button"
              variant="dim"
              onClick={() => setEditing(null)}
            >
              Cancel
            </Button>
          </Card.Actions>
        </Card.AnswerForm>
      ) : null}
      {isOpen && wide ? (
        // Board R.6 sets a draft's three answers in one row; R.5's four answers stay two abreast.
        <Card.Answers
          look={
            ordered !== null && answers.length + (again === null ? 0 : 1) === 3
              ? "row"
              : "pair"
          }
        >
          {again}
          {answers.map(answerButton)}
        </Card.Answers>
      ) : null}
      {isOpen && !wide ? (
        <Card.Answers look={moreOpen ? "stack" : "pair"}>
          {again}
          {phoneAnswers.map(answerButton)}
          {moreOpen ? null : (
            <Button
              variant="attention-secondary"
              aria-expanded={false}
              onClick={() => setMoreOpen(true)}
            >
              More answers
            </Button>
          )}
        </Card.Answers>
      ) : null}
      {isOpen && deep.kind === "stale" ? (
        <Card.Evidence>{deep.note}</Card.Evidence>
      ) : null}
      <Card.Links>
        {isOpen && deep.kind === "draft" && deep.runQa ? (
          <Button
            variant="qa"
            data-action="run-qa"
            disabled={isLocked || deep.qa?.busy === true}
            onClick={runQa}
          >
            Run QA
          </Button>
        ) : null}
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
        {deep.kind === "none" ||
        deep.kind === "running" ||
        deep.kind === "failed" ? (
          <Button
            variant="link"
            data-action="deep-review"
            disabled={
              !isOpen ||
              isLocked ||
              deep.kind === "running" ||
              question.item === null
            }
            onClick={deepReview}
          >
            Deep review
          </Button>
        ) : null}
      </Card.Links>
      {deep.kind === "draft" && deep.qa !== null ? (
        <Card.Evidence>
          {deep.qa.line}
          {deep.qa.url !== null ? (
            <>
              {" "}
              <TextLink look="label" href={deep.qa.url}>
                Open the QA server
              </TextLink>
            </>
          ) : null}
        </Card.Evidence>
      ) : null}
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
              onClick={() =>
                void reply("Skip", () =>
                  inboxCommand("skip", question.item, now()),
                )
              }
            >
              Skip
            </Button>
          </Card.Spread>
          {wide ? (
            <Card.Evidence align="end">{SKIP_WORDS}</Card.Evidence>
          ) : null}
        </>
      ) : question.answer ? (
        <Card.Note>{`You answered: ${question.answer}`}</Card.Note>
      ) : null}
      {question.relayNote ? <Card.Note>{question.relayNote}</Card.Note> : null}
    </Card>
  );
}
