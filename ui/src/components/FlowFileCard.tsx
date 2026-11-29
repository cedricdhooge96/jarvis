import { useState } from "react";
import { useReply } from "../hooks/useReply";
import { changeLines, differencesWords, FILE_PATH, fileCardTitle, FOLDED_LINES, isRemovedFile, leftOutWords, runsNewWords, SUPERSEDED_WORDS } from "../model/flowFile";
import { inboxAnswer } from "../model/inboxDocs";
import { clockTime } from "../model/time";
import { awaitsAnswer, type StoredQuestion } from "../model/types";
import { ASK_WORDS } from "../model/ask";
import type { QuestionCardProps } from "./QuestionCard";
import { Button } from "./ui/Button";
import { Card } from "./ui/Card";
import { DiffLines } from "./ui/DiffLines";
import { LineList } from "./ui/LineList";

export type FlowFileQuestion = Extract<StoredQuestion, { kind: "flowFile" }>;

export type FlowFileCardProps = QuestionCardProps & { question: FlowFileQuestion };

/** What a remote tab's card says in place of the Yes (D17: a flow file changes what Jarvis runs). */
export const ACCEPT_AT_THE_DESKTOP = "Accept the flow file at the desktop: it changes what Jarvis runs.";

/**
 * The repository's flow file (board 3.8, D18, spec §9.5): a gold QUESTION card, the repository's, never applied
 * without the user's Yes. The first file: its differences from the user's flow (`+` added, `~` changed, `−` removed;
 * three shown, Show all opens the rest, a fold that answers nothing), then Use it, Not now. A file that changed later:
 * Accept or Keep my version. On both, every command and text the file would run new is named in mono before the Yes
 * (Review Focus 3), and each flow of the file the engine left out, with why (Rulings R32, R36). A file removed while one
 * is accepted (Ruling R34) is a later card whose lines are what would go. A Yes the engine took `superseded` (Ruling
 * R37: the flows changed under the offer) brings the card back open, under its id, with the new offer and why. A
 * remote tab may say Not now or Keep my version, never the Yes (D17). Answered, the card is its closed row's: the
 * lines and the answer.
 */
export function FlowFileCard({ question, isEntering, answering, writable, send, now, role, onAnswered, onNotice }: FlowFileCardProps) {
  const { isSending, reply } = useReply({ lock: answering, id: question.id, send, onNotice, onAnswered });
  const [all, setAll] = useState(false);
  const isOpen = awaitsAnswer(question);
  const isLocked = isSending || !writable;
  const lines = changeLines(question.changes);
  const shown = all ? lines : lines.slice(0, FOLDED_LINES);
  const remote = role === "remote";
  const answer = (text: string) => void reply("Answer", () => inboxAnswer(question, text, [], now()));
  const [yes, no] = question.first ? ["Use it", "Not now"] : ["Accept", "Keep my version"];
  const listLabel = differencesWords(lines.length);
  const removed = isRemovedFile(question);
  const what = question.first ? "flow file" : removed ? "flow file removed" : "flow file changed";
  return (
    <Card kind="question" entering={isEntering} waits={isOpen} data-testid={`question-${question.id}`}>
      <Card.Head label={`${ASK_WORDS.question} · ${question.repo} · ${what}`} time={`asked ${clockTime(question.askedAt)}`} />
      <Card.Title>{fileCardTitle(question)}</Card.Title>
      {isOpen && question.refusedBefore?.note === "superseded" ? (
        <Card.Note tone="attention">
          <span data-part="superseded">{SUPERSEDED_WORDS}</span>
        </Card.Note>
      ) : null}
      {/* A changed file (board 3.8's later card): its title counts the new commands, which its box names first. */}
      {!question.first && question.newCommands.length > 0 ? (
        <div data-part="new-commands">
          <Card.Draft face="mono">{question.newCommands.join("\n")}</Card.Draft>
        </div>
      ) : null}
      <Card.Evidence>{`${FILE_PATH} · ${removed ? "What would go" : listLabel}`}</Card.Evidence>
      <DiffLines label={listLabel} lines={shown} data-part="file-changes" />
      {question.first && question.newCommands.length > 0 ? <LineList label={runsNewWords(question.newCommands)} lines={question.newCommands} data-part="new-commands" /> : null}
      {question.leftOut.length === 0 ? null : <LineList label={leftOutWords(question.leftOut.length)} lines={question.leftOut} data-part="left-out" />}
      {isOpen ? (
        <>
          {remote ? <Card.Note tone="attention">{<span data-part="at-the-desktop">{ACCEPT_AT_THE_DESKTOP}</span>}</Card.Note> : null}
          <Card.Actions data-part="file-actions">
            {remote ? null : (
              // Board 3.8: the first card's Use it is filled gold (`btn gold pri`), a later card's Accept outlined (`btn gold`).
              <Button variant={question.first ? "attention-primary" : "attention-secondary"} data-action="accept-file" disabled={isLocked} onClick={() => answer(yes)}>
                {yes}
              </Button>
            )}
            <Button variant="dim" data-action="keep-mine" disabled={isLocked} onClick={() => answer(no)}>
              {no}
            </Button>
            {lines.length > FOLDED_LINES ? (
              <Button aria-expanded={all} data-action="show-all" onClick={() => setAll(!all)}>
                {all ? "Show fewer" : "Show all"}
              </Button>
            ) : null}
          </Card.Actions>
        </>
      ) : (
        <Card.Note>{question.answer}</Card.Note>
      )}
    </Card>
  );
}
