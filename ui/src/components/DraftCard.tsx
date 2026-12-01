import { useRef } from "react";
import { flushSync } from "react-dom";
import type { DraftEdit } from "../hooks/useQuestionMemory";
import { useReply } from "../hooks/useReply";
import { inboxIssueDraft } from "../model/inboxDocs";
import { awaitsAnswer, type StoredQuestion } from "../model/types";
import type { QuestionCardProps } from "./QuestionCard";
import { Button } from "./ui/Button";
import { Card } from "./ui/Card";
import { TextArea } from "./ui/TextArea";
import { TextField } from "./ui/TextField";

export type DraftQuestion = Extract<StoredQuestion, { kind: "draft" }>;

export type DraftCardProps = QuestionCardProps & { question: DraftQuestion };

/** The draft as Jarvis wrote it, untouched: its fields' text, "Done when" one line each, not editing. */
function drafted(question: DraftQuestion): DraftEdit {
  return { title: question.title, body: question.body, doneWhen: question.doneWhen.join("\n"), editing: false };
}

/** The "Done when" field's text: one line each, blank lines left out (`inboxIssueDraft` trims them). */
function linesOf(text: string): string[] {
  return text
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => line !== "");
}

/**
 * The issue draft (board 4.2, D12): Jarvis wrote an issue from the user's words (Add work's Describe), a gold question
 * card. Title, What and Done when, read as drafted; Edit turns them into fields. Create and continue writes the
 * `issueDraft` doc with `create` (Jarvis creates the issue, then works on it); "Continue without an issue" with it off
 * (the work goes on as a request, with no issue). An issue needs a title: Create waits for one. The edit is kept above
 * the cards (`memory`), so it outlives a new snapshot, an engine restart and the card leaving the column; a sent
 * answer forgets it. A draft Jarvis asks again after a failed create says why (`createRefused`, board 4.2's FAILS).
 * Once answered, the card is its closed row's: the draft as Jarvis wrote it, and the choice.
 */
export function DraftCard({ question, isEntering, answering, memory, writable, send, now, onAnswered, onNotice }: DraftCardProps) {
  const { isSending, reply } = useReply({ lock: answering, id: question.id, send, onNotice, onAnswered });
  const isOpen = awaitsAnswer(question);
  const draft = (isOpen ? memory.draftEdit(question.id) : null) ?? drafted(question);
  const isEditing = draft.editing;
  const isLocked = isSending || !writable;
  const setDraft = (edit: DraftEdit) => memory.setDraftEdit(question.id, edit);
  // Parity M2: Edit's fields push the card's end down past the column's fold; the press brings the card's last line
  // (Continue without an issue) into view by its nearest edge, the fields shown first (`flushSync`).
  const endRef = useRef<HTMLButtonElement>(null);
  const setEditing = (editing: boolean) => {
    flushSync(() => setDraft({ ...draft, editing }));
    if (editing) {
      endRef.current?.scrollIntoView({ block: "nearest" });
    }
  };

  function answer(create: boolean) {
    void reply(
      create ? "Issue" : "Answer",
      () => inboxIssueDraft(question, { title: draft.title, body: draft.body, doneWhen: linesOf(draft.doneWhen), create }, now()),
      () => {
        memory.setDraftEdit(question.id, null);
        onAnswered();
      },
    );
  }

  return (
    <Card kind="question" entering={isEntering} waits={isOpen} data-testid={`question-${question.id}`}>
      <Card.Head label={`New issue in ${question.repo} · draft`} time="from your words" />
      {isOpen && isEditing ? (
        <>
          {/* The Title field alone: a heading over it would say the same words twice (board 4.2, parity M2). */}
          <TextField label="Title" name="title" data-part="draft-title" value={draft.title} onChange={(event) => setDraft({ ...draft, title: event.target.value })} />
          <TextArea label="What" look="field" typing="prose" name="body" data-part="draft-body" rows={4} value={draft.body} onChange={(event) => setDraft({ ...draft, body: event.target.value })} />
          <TextArea
            label="Done when, one per line"
            look="field"
            typing="prose"
            name="doneWhen"
            data-part="draft-done-when"
            rows={3}
            value={draft.doneWhen}
            onChange={(event) => setDraft({ ...draft, doneWhen: event.target.value })}
          />
        </>
      ) : (
        <>
          <Card.Field label="Title">
            <Card.Title>{draft.title}</Card.Title>
          </Card.Field>
          <Card.Field label="What">
            <Card.Draft>{draft.body}</Card.Draft>
          </Card.Field>
          {linesOf(draft.doneWhen).length > 0 ? (
            <Card.Field label="Done when">
              <Card.DraftList lines={linesOf(draft.doneWhen)} />
            </Card.Field>
          ) : null}
        </>
      )}
      {isOpen && question.createRefused ? <Card.Note tone="attention">Not created: {question.createRefused}</Card.Note> : null}
      {isOpen ? (
        <>
          <Card.Actions data-part="draft-actions">
            <Button variant="attention-secondary" data-action="edit-draft" aria-pressed={isEditing} disabled={isLocked} onClick={() => setEditing(!isEditing)}>
              {isEditing ? "Done" : "Edit"}
            </Button>
            <Button variant="primary" data-action="create-issue" data-question={question.id} disabled={isLocked || draft.title.trim() === ""} onClick={() => answer(true)}>
              Create and continue
            </Button>
          </Card.Actions>
          <Button ref={endRef} variant="quiet" data-action="continue-without-issue" data-question={question.id} disabled={isLocked} onClick={() => answer(false)}>
            Continue without an issue
          </Button>
        </>
      ) : (
        <Card.Note>{question.answer}</Card.Note>
      )}
      {!isOpen && question.relayNote ? <Card.Note>{question.relayNote}</Card.Note> : null}
    </Card>
  );
}
