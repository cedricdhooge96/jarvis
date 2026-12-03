import { useEffect, useId, useRef, useState } from "react";
import { inboxPlanAnswer } from "../model/inboxDocs";
import { flowOfItem, itemFlow } from "../model/flowChoice";
import { picksFor, planCard, planChoice, planFlowName, type PlanDetailSection } from "../model/planCard";
import { refusalText } from "../model/reasked";
import { clockTime } from "../model/time";
import { awaitsAnswer, type StoredQuestion } from "../model/types";
import { useReply } from "../hooks/useReply";
import type { PlanVerdictOfUser } from "../protocol/generated/PlanVerdictOfUser";
import type { Flows } from "../model/planFirst";
import type { QuestionCardProps } from "./QuestionCard";
import { Button } from "./ui/Button";
import { Card } from "./ui/Card";
import { PickChips } from "./ui/PickChips";
import { TextArea } from "./ui/TextArea";

export type PlanCardProps = QuestionCardProps & { question: Extract<StoredQuestion, { kind: "plan" }> };

/** What the card says over the sections while its detail is open: the five fields are folded away (board 5.3). */
const FOLDED = "The fields are folded. The detail follows.";

/** Board 5.3's last line: what the agent does with the plan. */
const FROZEN = "The agent follows this. You approve the card; the card is frozen after your Yes.";

/** What You decide says when the plan has no open point. */
const NOT_GIVEN_DECISIONS = "Nothing to decide.";

/** No repository's flows: the card reads its Item's built-in flow. */
const NO_FLOWS: Flows = {};

/** Issue #94: Approve on a card whose files another plan of the batch changes too. */
const RUN_BESIDE = "Run at the same time";

/** Under the chips (Decision D5). */
const KEPT = "Approve keeps the ticked answers.";

/** Under the note's field (issue #87): what a note is not. */
const NOTE_IS_NO_CHANGE = "A note does not start a new plan round. To change the approach, use Change….";

/** The key the note's draft is kept under, beside the Change draft of the same card. */
const noteKey = (id: string) => `${id}#note`;

function Detail({ sections }: { sections: readonly PlanDetailSection[] }) {
  return (
    <>
      {sections.map((section) => (
        <Card.Section key={section.label} label={section.label}>
          <Card.Pairs lines={section.lines} />
        </Card.Section>
      ))}
      <Card.Evidence>{FROZEN}</Card.Evidence>
    </>
  );
}

/**
 * The Plan card (board 5.2, Decision D5; boards 5.3 and 5.9; per flow boards 5.4 and 5.5): a `plan` Question as a violet
 * card. Its head names the Item and its flow and, at its end, the files and the risk; then the fields its flow's Plan
 * step ticks, in its order (Feature's six: Outcome, Approach, Changes, Not doing, Done when as lists, You decide as a
 * chip for each answer, the default ticked; Quick fix's Done when first); the reviewer's strip (a doubt
 * in gold, or why no review came); the foot with the reviewer's verdict, the word count and "+ Detail", which
 * unfolds board 5.3's sections in the card and folds the five fields away; then Approve, Note…, Change… and Stop. When
 * another plan of the batch changes the same files (issue #94, on no board yet), a gold strip names it and each file,
 * and Approve is two ways: Run after it (an approve with `runAfter`) and Run at the same time (an approve), then Note…,
 * Change the plan… and Stop.
 * Approve sends the ticked answers as a `planAnswer` doc, and so does Stop; Note… (issue #87, not on a board) opens a
 * field whose words go with Approve ("Approve with note") and start no new plan round; Change… opens a field in the card and
 * becomes Send, which goes to the planner once it has words. Any device may answer it (a plan answer is not one the
 * engine refuses a remote client). A closed card keeps its fields, shows the picks that were taken and says the answer.
 */
export function PlanCard({ question, item, flows = NO_FLOWS, isEntering, drafts, memory, answering, writable, send, now, onAnswered, onNotice }: PlanCardProps) {
  const { isSending, reply } = useReply({
    lock: answering,
    id: question.id,
    send,
    onNotice,
    onAnswered() {
      drafts.clear(question.id);
      drafts.clear(noteKey(question.id));
      onAnswered();
    },
  });
  const view = planCard(question, item, planFlowName(item === undefined ? null : itemFlow(flows, item), flowOfItem(item)));
  const { overlap } = view;
  const isOpen = awaitsAnswer(question);
  const isLocked = isSending || !writable;
  const detailId = useId();
  const [isDetailOpen, setDetailOpen] = useState(false);
  const draft = drafts.get(question.id) ?? "";
  // A change the user began (a draft kept above the card) shows its field again.
  const [isChanging, setChanging] = useState(draft !== "");
  const field = useRef<HTMLTextAreaElement>(null);
  const focusesField = useRef(false);
  useEffect(() => {
    if (isChanging && focusesField.current) {
      focusesField.current = false;
      field.current?.focus();
    }
  }, [isChanging]);
  // Issue #87: a note goes with Approve; a note the user began shows its field again.
  const note = drafts.get(noteKey(question.id)) ?? "";
  const [isNoting, setNoting] = useState(note !== "");
  const noteField = useRef<HTMLTextAreaElement>(null);
  const focusesNote = useRef(false);
  useEffect(() => {
    if (isNoting && focusesNote.current) {
      focusesNote.current = false;
      noteField.current?.focus();
    }
  }, [isNoting]);
  const hasNote = isNoting && note.trim() !== "";
  const picks = picksFor(question.card, isOpen ? memory.planPicks(question.id) : (question.picks ?? null));

  const textOf = (verdict: PlanVerdictOfUser) => (verdict === "change" ? { text: draft } : verdict === "approve" && hasNote ? { text: note } : {});
  const answer = (verdict: PlanVerdictOfUser, what: string, runAfter = false) =>
    void reply(what, () => inboxPlanAnswer(question, { verdict, picks, runAfter, ...textOf(verdict) }, now()));
  const hasDetail = view.detail.length > 0;
  const fold = hasDetail ? (
    <Card.Fold expanded={isDetailOpen} controls={detailId} onToggle={() => setDetailOpen((open) => !open)}>
      {isDetailOpen ? "− Detail" : "+ Detail"}
    </Card.Fold>
  ) : null;

  return (
    <Card kind="plan" entering={isEntering} waits={isOpen} data-testid={`question-${question.id}`}>
      <Card.Head label={view.head} time={view.facts ?? `asked ${clockTime(question.askedAt)}`} />
      <Card.Title aside={isDetailOpen ? fold : undefined}>{view.title}</Card.Title>
      {question.refusedBefore ? <Card.Note>{refusalText(question.refusedBefore)}</Card.Note> : null}
      {isDetailOpen ? <Card.Evidence>{FOLDED}</Card.Evidence> : null}
      {view.fields.map((each) =>
        each.body.kind === "decide" ? (
          // You decide stays while the detail is open: its picks are the answer's.
          <Card.Field key={each.label} label={each.label}>
            {view.decide.length > 0 ? (
              <div className="flex flex-col gap-2.5">
                {view.decide.map((point, at) => (
                  <PickChips
                    // A point is its place: two points may ask the same.
                    key={at}
                    label={point.question}
                    options={point.answers.map((answer) => ({ text: answer.text, ...(answer.isDefault ? { tag: "default" } : {}) }))}
                    value={picks[at] ?? 0}
                    disabled={isLocked || !isOpen}
                    onValueChange={(chosen) => memory.setPlanPicks(question.id, planChoice(question.card, picks, at, chosen))}
                  />
                ))}
                {isOpen ? <Card.Evidence>{KEPT}</Card.Evidence> : null}
              </div>
            ) : (
              NOT_GIVEN_DECISIONS
            )}
          </Card.Field>
        ) : isDetailOpen ? null : (
          <Card.Field key={each.label} label={each.label}>
            {each.body.kind === "list" ? (
              <Card.List>
                {each.body.lines.map((line, index) => (
                  // A line is its place: two lines may read the same.
                  <li key={index}>{line}</li>
                ))}
              </Card.List>
            ) : (
              each.body.text
            )}
          </Card.Field>
        ),
      )}
      <div id={detailId} hidden={!isDetailOpen} className="flex flex-col gap-3">
        {isDetailOpen ? <Detail sections={view.detail} /> : null}
      </div>
      {view.strip ? (
        <Card.Strip look={view.strip.look} label={view.strip.label}>
          {view.strip.lines.map((line, index) => (
            <p key={index} className="m-0">
              {line}
            </p>
          ))}
        </Card.Strip>
      ) : null}
      {overlap ? (
        // Issue #94: another plan of the batch changes the same files; the user acts, so gold as a doubt.
        <Card.Strip look="doubt" label={overlap.label}>
          {overlap.lines.map((line, index) => (
            <p key={index} className="m-0">
              {line}
            </p>
          ))}
        </Card.Strip>
      ) : null}
      <Card.Foot>
        <span data-part="plan-footer">
          {view.footer.words}
          {/* Over the flow's limit (Ruling R11): its words wrap as one, so the count stays on its line on a phone. */}
          {view.footer.over === null ? null : (
            <>
              , <span className="inline-block">{view.footer.over}</span>
            </>
          )}
        </span>
        {!isDetailOpen ? fold : null}
      </Card.Foot>
      {isOpen && isNoting ? (
        <>
          <TextArea
            ref={noteField}
            label="Note"
            look="field"
            typing="prose"
            rows={2}
            placeholder="A short addition the agent follows with the plan"
            value={note}
            disabled={isLocked}
            data-action="note-text"
            onChange={(event) => drafts.set(noteKey(question.id), event.target.value)}
          />
          <Card.Evidence>{NOTE_IS_NO_CHANGE}</Card.Evidence>
        </>
      ) : null}
      {isOpen && isChanging ? (
        <TextArea
          ref={field}
          label="Change"
          look="field"
          typing="prose"
          rows={3}
          placeholder="Tell the planner what to change"
          value={draft}
          disabled={isLocked}
          data-action="change-text"
          onChange={(event) => drafts.set(question.id, event.target.value)}
        />
      ) : null}
      {isOpen ? (
        <Card.Actions data-part="plan-actions">
          {overlap ? (
            // Issue #94: both ways approve, and a note the user wrote goes with either.
            <>
              <Button variant="primary" data-action="plan-run-after" data-question={question.id} disabled={isLocked} onClick={() => answer("approve", overlap.runAfter, true)}>
                {overlap.runAfter}
              </Button>
              <Button variant="plan" data-action="plan-approve" data-question={question.id} disabled={isLocked} onClick={() => answer("approve", RUN_BESIDE)}>
                {RUN_BESIDE}
              </Button>
            </>
          ) : (
            <Button
              variant="primary"
              data-action="plan-approve"
              data-question={question.id}
              disabled={isLocked}
              onClick={() => answer("approve", hasNote ? "Approve with note" : "Approve")}
            >
              {hasNote ? "Approve with note" : "Approve"}
            </Button>
          )}
          {isNoting ? null : (
            <Button
              variant="plan"
              data-action="plan-note-open"
              data-question={question.id}
              disabled={isLocked}
              onClick={() => {
                focusesNote.current = true;
                setNoting(true);
              }}
            >
              Note…
            </Button>
          )}
          {isChanging ? (
            <Button variant="plan" data-action="plan-change" data-question={question.id} disabled={isLocked || draft.trim() === ""} onClick={() => answer("change", "Change")}>
              Send
            </Button>
          ) : (
            <Button
              variant="plan"
              data-action="plan-change-open"
              data-question={question.id}
              disabled={isLocked}
              onClick={() => {
                focusesField.current = true;
                setChanging(true);
              }}
            >
              {overlap ? "Change the plan…" : "Change…"}
            </Button>
          )}
          <Button variant="danger" data-action="plan-stop" data-question={question.id} disabled={isLocked} onClick={() => answer("stop", "Stop")}>
            Stop
          </Button>
        </Card.Actions>
      ) : question.answer ? (
        <Card.Note>{`You answered: ${question.answer}`}</Card.Note>
      ) : null}
      {question.relayNote ? <Card.Note>{question.relayNote}</Card.Note> : null}
    </Card>
  );
}
