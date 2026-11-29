import { useEffect, useState } from "react";
import { useReply } from "../hooks/useReply";
import { itemFlowName } from "../model/flowChoice";
import { inboxAnswer, inboxMakeIssues } from "../model/inboxDocs";
import { itemNumber } from "../model/mergeCard";
import { makeIssuesWords, reportAnswered, reportCard, tickedSteps, REPORT_ANSWERS, type ReportQuestion } from "../model/reportCard";
import { awaitsAnswer } from "../model/types";
import { copyText } from "./clipboard";
import type { QuestionCardProps } from "./QuestionCard";
import { errorText } from "./send";
import { Button } from "./ui/Button";
import { Card } from "./ui/Card";
import { TickList } from "./ui/TickList";

export type ReportCardProps = QuestionCardProps & { question: ReportQuestion };

/** How long "Copied" shows before the button reads Copy as text again (review M4). */
export const COPIED_FOR_MS = 2000;

/**
 * The REPORT card (board 5.6, spec §6.3): the end of a Research flow, in cyan. Its question, findings, evidence (mono, a
 * line each) and next steps as tick boxes, every open one ticked to start; a step made into an issue shows its issue's
 * link and no box. With no findings it says so and its evidence is what the agent checked. Make <n> issues answers
 * `Make issues` with the ticked steps (`inboxMakeIssues`); Post as a comment, only when the Item has an issue and the
 * report is not posted yet, first shows the engine's `text` (its marker lines hidden, R28) and where it goes, and only its Yes answers (it writes to
 * the code host, spec §10 rule 12); with no issue Copy as text puts that same text on the clipboard and answers nothing;
 * Done closes it. An action that is used up (every step made, the report posted) is not shown. Its answers are a fixed
 * set (the adviser's R16): no free answer, no clarify. The engine asks the card again under the same id after each
 * write, so the ticks are kept per asking (`memory`, keyed by id and `askedAt`); the comment's stage is the card's own
 * and ends with its asking.
 */
export function ReportCard({ question, item, flows, isEntering, answering, memory, writable, send, now, onAnswered, onNotice, copy = copyText }: ReportCardProps) {
  const { isSending, reply } = useReply({ lock: answering, id: question.id, send, onNotice, onAnswered });
  const view = reportCard(question, item, item ? itemFlowName(flows ?? {}, item) : "Research");
  const isOpen = awaitsAnswer(question);
  const isLocked = isSending || !writable;
  // Kept above the card per asking: a card asked again after a write starts from its open steps.
  const asking = `${question.id}@${question.askedAt}`;
  const ticked = tickedSteps(memory.reportTicks(asking), view.open);
  const tickedSet: ReadonlySet<string> = new Set(ticked.map(String));
  // The comment's stage belongs to one asking: the card asked again shows the report first.
  const [commentOf, setCommentOf] = useState<string | null>(null);
  const canPost = view.share === "comment" && !view.posted;
  const isCommenting = commentOf === question.askedAt && canPost;
  const [copied, setCopied] = useState<"copied" | { failed: string } | null>(null);
  useEffect(() => {
    if (copied !== "copied") {
      return undefined;
    }
    const timer = setTimeout(() => setCopied(null), COPIED_FOR_MS);
    return () => clearTimeout(timer);
  }, [copied]);
  const answer = (text: string) => void reply("Answer", () => inboxAnswer(question, text, [], now()));
  const makeIssues = () => void reply("Answer", () => inboxMakeIssues(question, ticked, now()));
  const answered = reportAnswered(question.answer);

  function copyReport() {
    copy(view.text).then(
      () => setCopied("copied"),
      (error: unknown) => setCopied({ failed: errorText(error) }),
    );
  }

  return (
    <Card kind="report" entering={isEntering} waits={isOpen} data-testid={`question-${question.id}`}>
      <Card.Head label={view.head} time={item?.repo ?? ""} />
      <Card.Title>{view.title}</Card.Title>
      <Card.Field label="Question">{view.question}</Card.Field>
      <Card.Field label="Findings">
        {view.nothingFound ?? (
          <Card.List>
            {view.findings.map((finding, index) => (
              // A finding is its place: two may read the same.
              <li key={index}>{finding}</li>
            ))}
          </Card.List>
        )}
      </Card.Field>
      {view.evidence.lines.length > 0 ? (
        <Card.Field label={view.evidence.label}>
          <Card.MonoLines data-part="report-evidence" lines={view.evidence.lines} />
        </Card.Field>
      ) : null}
      {view.next.length > 0 ? (
        <Card.Field label="Next">
          {isOpen ? (
            <TickList
              label="Next steps to make issues of"
              data-part="report-next"
              items={view.next.map((each) => ({
                value: String(each.at),
                label: each.step,
                ...(each.made ? { done: { link: itemNumber(each.made.number), href: each.made.url } } : {}),
              }))}
              values={tickedSet}
              onToggle={(value, on) => {
                const after = new Set(ticked);
                if (on) {
                  after.add(Number(value));
                } else {
                  after.delete(Number(value));
                }
                memory.setReportTicks(asking, [...after]);
              }}
            />
          ) : (
            <Card.List>
              {view.next.map((each) => (
                <li key={each.at}>{each.step}</li>
              ))}
            </Card.List>
          )}
        </Card.Field>
      ) : null}
      {isOpen && view.posted ? <Card.Note>{`The report is on issue ${item ? itemNumber(item.n) : ""}.`}</Card.Note> : null}
      {isOpen && isCommenting ? (
        <>
          <div data-part="report-comment">
            <Card.Command aria-label="The comment Jarvis posts">{view.preview}</Card.Command>
          </div>
          <Card.Note tone="attention">{`This comment goes on issue ${item ? itemNumber(item.n) : ""} in ${item?.repo ?? ""}.`}</Card.Note>
          <Card.Actions data-part="report-comment-actions">
            <Button variant="primary" data-action="report-post" data-question={question.id} disabled={isLocked} onClick={() => answer(REPORT_ANSWERS.post)}>
              Yes, post it
            </Button>
            <Button variant="dim" data-action="report-back" disabled={isLocked} onClick={() => setCommentOf(null)}>
              Back
            </Button>
          </Card.Actions>
        </>
      ) : isOpen ? (
        <Card.Actions data-part="report-actions">
          {view.open.length > 0 ? (
            <Button variant="primary" data-action="report-make-issues" data-question={question.id} disabled={isLocked || ticked.length === 0} onClick={makeIssues}>
              {makeIssuesWords(ticked.length)}
            </Button>
          ) : null}
          {canPost ? (
            <Button data-action="report-comment" data-question={question.id} disabled={isLocked} onClick={() => setCommentOf(question.askedAt)}>
              Post as a comment
            </Button>
          ) : view.share === "copy" ? (
            <Button data-action="report-copy" onClick={copyReport}>
              {copied === "copied" ? "Copied" : "Copy as text"}
            </Button>
          ) : null}
          <Button variant="dim" data-action="report-done" data-question={question.id} disabled={isLocked} onClick={() => answer(REPORT_ANSWERS.done)}>
            Done
          </Button>
        </Card.Actions>
      ) : answered ? (
        <Card.Note>{answered}</Card.Note>
      ) : null}
      {isOpen && copied !== null && copied !== "copied" ? <Card.Note tone="attention">{`Not copied: ${copied.failed}`}</Card.Note> : null}
      {question.relayNote ? <Card.Note>{question.relayNote}</Card.Note> : null}
    </Card>
  );
}
