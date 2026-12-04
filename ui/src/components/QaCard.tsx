import { useEffect, useRef, useState } from "react";
import { ASK_WORDS } from "../model/ask";
import { clockTime } from "../model/time";
import { inboxAnswer, inboxCommand } from "../model/inboxDocs";
import { QA_DESKTOP_ONLY, qaAddressOf, qaOpen } from "../model/qaLink";
import { lacksReason, QA_SERVE_NOTES, QA_SKIP, qaAnswer, qaByWords, qaCheckDue, qaKeptWords, qaMarksOf, qaNextOpen, qaProgress, qaRunnable, roundWords, type QaCard as Plan, type QaMark, type QaMarkVerdict } from "../model/questionCard";
import { questionSubject } from "../model/questionColumn";
import type { Role } from "../model/role";
import type { StoredItem, StoredQuestion } from "../model/types";
import type { HostView } from "../protocol/generated/HostView";
import type { QaTest as Test } from "../protocol/generated/QaTest";
import { useAssets, useAttach } from "../hooks/useAttach";
import { useReply } from "../hooks/useReply";
import { Attach } from "./Attach";
import { Attachments } from "./Attachments";
import type { QuestionCardProps } from "./QuestionCard";
import { Button } from "./ui/Button";
import { Card } from "./ui/Card";
import { FactList } from "./ui/FactList";
import { Ink } from "./ui/Ink";
import { Pane } from "./ui/Pane";
import { writeDoc } from "./send";
import { QaTest } from "./ui/QaTest";
import { TextArea } from "./ui/TextArea";
import { TextLink } from "./ui/TextLink";

export type QaCardProps = QuestionCardProps & { card: Plan };

/**
 * A QA card: the QA agent's test plan for a worker's change, where
 * to run it, and every test shut to a line but the open one (the first unmarked, or the one the
 * user opened). A Pass folds the test and opens the next; a Fail or a Not testable opens its note, and Next (or Ctrl
 * or Cmd with Enter in the note) folds it so, its row showing the note. Issue #82: the open test always shows its
 * note: optional before a Pass (typed first, it goes with the pass), "What went wrong" on a Fail, and the required
 * reason on a Not testable, without which neither Next nor Send results goes. Send results writes the marks as the answer once every test is marked or one
 * fails, with the files picked through the paperclip before it. The marks, the notes and the open test live above the card (`useQuestionMemory`), so they
 * stay while another Item is selected.
 *
 * Issue #67: Run automated QA, a secondary action beside testing by hand, sends a `runAutomatedQa` command; the run's
 * state line says it runs, came back or failed. Once it came back each test shows its automated result (`QaTest.Automated`:
 * the verdict, the evidence and the screenshot's thumbnail, which opens the image viewer) and its mark is pre-filled
 * (`qaMarkOf`); the user confirms or changes them and sends as by hand.
 *
 * Issue #95: a round after a fix keeps the earlier passes. A kept test is pre-filled Pass and its row says where it passed
 * (`qaKeptWords`); a press opens it, so the tester can run it again and change its mark. A test the round asks again says
 * why, in the open test (`QaTest.Why`).
 *
 * Issue #77: a card whose change Jarvis judged to need full QA names the decision and its reason in its facts, and its
 * Skip QA answers the card with "Skip QA" (no test marked), which the Worker reads as no manual QA.
 *
 * Issue #139: a test the automated run cannot do (`by: "person"`) says "By hand" from the start (`qaByWords`), shut and
 * open; the run skips it, and a card a person runs whole has Run automated QA off (`qaRunnable`).
 */
export function QaCard({ question, card, item, hosts, role, isEntering, memory, answering, writable, send, now, onAnswered, onNotice }: QaCardProps) {
  const { isSending, reply } = useReply({ lock: answering, id: question.id, send, onNotice, onAnswered });
  const attach = useAttach(`question:${card.id}`);
  const assets = useAssets();
  const marks = memory.qaMarks(card.id);
  const openId = memory.qaOpenTest(card.id);
  // A note typed on a test not yet marked: its verdict takes it. Only the open test's field writes it.
  const [drafts, setDrafts] = useState<ReadonlyMap<string, string>>(() => new Map());
  // Where the focus goes once the press re-rendered the card.
  const focusNext = useRef<string | null>(null);
  useEffect(() => {
    const id = focusNext.current;
    if (id !== null) {
      focusNext.current = null;
      const element = document.getElementById(id);
      element?.focus();
      // A reopened note takes the caret after its text, so what the user types adds to it.
      if (element instanceof HTMLTextAreaElement) {
        element.setSelectionRange(element.value.length, element.value.length);
      }
    }
  });

  const progress = qaProgress(card.tests, marks, openId);
  const isLocked = isSending || attach.isUploading || !writable;
  const testKey = (testId: string) => `${card.id}-${testId}`;

  /** The test's mark as the card shows it: the user's, else the one the automated run or an earlier round pre-filled. */
  const shownMark = (testId: string) => progress.rows.find(({ test }) => test.id === testId)?.mark ?? null;

  /** Opens a shut test: at its note when it failed or is not testable, else at its Pass. */
  function open(testId: string) {
    memory.setQaOpenTest(card.id, testId);
    focusNext.current = keepsOpen(shownMark(testId)?.verdict) ? `qa-note-${testKey(testId)}` : `qa-pass-${testKey(testId)}`;
  }

  /** Folds the open test (its Pass, or Next on its Fail) and moves on to the next test's Pass, else to Send results. */
  function fold(next: ReadonlyMap<string, QaMark>) {
    memory.setQaOpenTest(card.id, null);
    const nextOpen = qaNextOpen(card.tests, next);
    focusNext.current = nextOpen === null ? `qa-send-${card.id}` : `qa-pass-${testKey(nextOpen)}`;
  }

  function markTest(testId: string, verdict: QaMarkVerdict) {
    const mark: QaMark = { verdict, note: shownMark(testId)?.note ?? drafts.get(testId) ?? "" };
    memory.setQaMark(card.id, testId, mark);
    if (keepsOpen(verdict)) {
      memory.setQaOpenTest(card.id, testId);
      focusNext.current = `qa-note-${testKey(testId)}`;
      return;
    }
    fold(new Map(marks).set(testId, mark));
  }

  /** Skip QA (issue #77): the user overrides the QA decision; the Worker reads it as no manual QA. */
  function skipQa() {
    void reply(QA_SKIP, () => inboxAnswer(question, QA_SKIP, [], now()));
  }

  /** Send results: the card's files go up first, then the marks with their records. */
  async function sendResults() {
    const attachments = await attach.upload();
    if (attachments !== null && (await reply("Answer", () => inboxAnswer(question, qaAnswer(card.tests, marks), attachments, now())))) {
      attach.clear();
    }
  }

  // Issue #84: opening the card checks its QA server again, once per open, when no check is in flight and the last
  // result is old (`qaCheckDue`). The engine refuses a second check at once, so a race costs a note, not a request.
  // `checkDue` turns true once per open (or once the HUD may write): the check it sends makes the card `checking`.
  const itemId = question.item ?? null;
  const checkDue = writable && itemId !== null && qaCheckDue(card.ready, now());
  // The card this open already checked: a second run of the effect (Strict Mode, a re-render) sends nothing more.
  const checkedFor = useRef<string | null>(null);
  useEffect(() => {
    if (checkDue && itemId !== null && checkedFor.current !== card.id) {
      checkedFor.current = card.id;
      // A failed check request shows nothing: the card keeps its last result, and the next open asks again.
      void writeDoc(send, inboxCommand("checkQaServer", itemId, now()));
    }
    // A new `now` or `send` is no new open.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [card.id, checkDue, itemId]);

  /** Restart the QA server (issue #84): the Worker that waits at the card restarts it; the card stays open. */
  function restartServer() {
    if (question.item) {
      const itemId = question.item;
      void reply("Restart the QA server", () => inboxCommand("restartQaServer", itemId, now()), () => {});
    }
  }

  /** Run automated QA: the command on the card's Item; the card stays open, so nothing is answered. */
  function runAutomated() {
    if (question.item) {
      const itemId = question.item;
      void reply("Run automated QA", () => inboxCommand("runAutomatedQa", itemId, now()), () => {});
    }
  }

  /** A test's automated result under its row, its screenshot as a thumbnail that opens the image viewer. */
  function automatedOf(test: Test) {
    const result = test.automated;
    return result ? (
      <QaTest.Automated verdict={result.verdict} evidence={result.evidence}>
        {result.screenshot ? <Attachments items={[result.screenshot]} getAsset={assets.get} /> : null}
      </QaTest.Automated>
    ) : null;
  }

  function note(testId: string, text: string) {
    const mark = shownMark(testId);
    if (mark) {
      memory.setQaMark(card.id, testId, { ...mark, note: text });
    } else {
      setDrafts((previous) => new Map(previous).set(testId, text));
    }
  }

  return (
    <Card kind={card.ask} entering={isEntering} waits data-testid={`question-${card.id}`}>
      <PlanHead question={question} item={item} hosts={hosts} role={role} card={card} />
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2" data-part="qa-automation">
        <Button
          id={`qa-run-${card.id}`}
          data-action="qa-run"
          data-question={card.id}
          disabled={isLocked || card.run.kind === "running" || !question.item || !qaRunnable(card.tests)}
          onClick={runAutomated}
        >
          Run automated QA
        </Button>
        {card.run.kind === "none" ? null : <QaTest.Run state={card.run.kind} {...(card.run.kind === "failed" ? { reason: card.run.reason } : {})} />}
      </div>
      <ReadyLine card={card} disabled={isLocked || !question.item} onRestart={restartServer} />
      <QaTest>
        {progress.rows.map(({ test, mark }) =>
          test.id === progress.openId ? (
            <QaTest.Open
              key={test.id}
              testId={test.id}
              title={test.title}
              meta={[test.criterion, test.role, qaByWords(test), qaKeptWords(test, marks)].filter(Boolean).join(" · ")}
              steps={test.steps}
              expected={test.expected}
            >
              {test.why ? <QaTest.Why>{test.why}</QaTest.Why> : null}
              {automatedOf(test)}
              <QaTest.Verdicts>
                {(["pass", "fail", "untestable"] as const).map((verdict) => (
                  <QaTest.Verdict
                    key={verdict}
                    verdict={verdict}
                    pressed={mark?.verdict === verdict}
                    id={`qa-${verdict}-${testKey(test.id)}`}
                    data-action="qa-mark"
                    data-question={card.id}
                    data-test={test.id}
                    data-verdict={verdict}
                    disabled={isLocked}
                    onClick={() => markTest(test.id, verdict)}
                  />
                ))}
              </QaTest.Verdicts>
              <TextArea
                label={noteLabel(test.id, mark?.verdict)}
                id={`qa-note-${testKey(test.id)}`}
                data-qa-note=""
                data-question={card.id}
                data-test={test.id}
                rows={mark ? 3 : 2}
                {...attach.pasteProps}
                value={mark?.note ?? drafts.get(test.id) ?? ""}
                disabled={isLocked}
                onChange={(event) => note(test.id, event.target.value)}
                onKeyDown={(event) => {
                  // Enter keeps the note's line break (a phone's keyboard has no other key for one); Ctrl or Cmd with it is Next.
                  if (event.key === "Enter" && (event.ctrlKey || event.metaKey) && !event.nativeEvent.isComposing && keepsOpen(mark?.verdict) && !lacksReason(mark)) {
                    event.preventDefault();
                    fold(marks);
                  }
                }}
              />
              {keepsOpen(mark?.verdict) ? (
                <Button
                  id={`qa-next-${testKey(test.id)}`}
                  data-action="qa-next"
                  data-question={card.id}
                  data-test={test.id}
                  disabled={isLocked || lacksReason(mark)}
                  onClick={() => fold(marks)}
                >
                  {/* Done when no test is left unmarked: the fold goes on to Send results. */}
                  {qaNextOpen(card.tests, marks) === null ? "Done" : "Next"}
                </Button>
              ) : null}
            </QaTest.Open>
          ) : (
            <QaTest.Shut
              key={test.id}
              testId={test.id}
              title={test.title}
              verdict={mark?.verdict ?? null}
              by={qaByWords(test)}
              kept={qaKeptWords(test, marks)}
              // The automated run's own evidence shows once, in its result under the row.
              note={mark?.note.trim() && mark.note.trim() !== test.automated?.evidence ? mark.note.trim() : null}
              id={`qa-${testKey(test.id)}`}
              data-action="qa-open"
              data-question={card.id}
              data-test={test.id}
              disabled={isLocked}
              onClick={() => open(test.id)}
            >
              {automatedOf(test)}
            </QaTest.Shut>
          ),
        )}
      </QaTest>
      <Tally {...progress} total={card.tests.length} />
      <div className="flex flex-wrap items-center gap-3 text-sm/[inherit]">
        <Attach.Clip attach={attach} id={`attach-${card.id}`} inputPart="file-input" disabled={isLocked} />
        <Button
          variant="primary"
          id={`qa-send-${card.id}`}
          data-action="qa-send"
          data-question={card.id}
          disabled={isLocked || !progress.canSend}
          onClick={() => void sendResults()}
        >
          Send results
        </Button>
        {/* Issue #77: Skip QA overrides Jarvis's decision, so it shows only with one. */}
        {card.decision ? (
          <Button id={`qa-skip-${card.id}`} data-action="qa-skip" data-question={card.id} disabled={isLocked} onClick={skipQa}>
            {QA_SKIP}
          </Button>
        ) : null}
        {progress.canSend ? null : (
          <span className="text-fg-muted">
            {progress.rows.some(({ mark }) => lacksReason(mark)) ? "Give each Not testable test its reason to send." : "Mark every test, or fail one, to send."}
          </span>
        )}
      </div>
      <Attach.Files attach={attach} />
      {question.relayNote ? <Card.Note>{question.relayNote}</Card.Note> : null}
    </Card>
  );
}

type PlanPartProps = { question: StoredQuestion; item: StoredItem | undefined; hosts: readonly HostView[]; role: Role; card: Plan };

/**
 * A QA card's head, title, where to run the plan (Open, Build, Log in as) and its evidence: the same open or answered.
 * Open goes by the QA address of the host the Item's Worker runs on (`qaOpen`); on a remote client a local link with
 * no QA address is shown as text, with the note that it opens only on the desktop.
 */
function PlanHead({ question, item, hosts, role, card }: PlanPartProps) {
  const { sha, login } = card.env;
  const open = card.env.url === null || card.env.url === "" ? null : qaOpen(card.env.url, qaAddressOf(item, hosts), role);
  const round = roundWords(card.round);
  return (
    <>
      <Card.Head label={`${ASK_WORDS.qa} · ${questionSubject(question, item)}${round}`} time={`ready ${clockTime(question.askedAt)}`} />
      <Card.Title>{card.title}</Card.Title>
      {open || sha || login || card.serve || card.decision ? (
        <FactList look="boxed">
          {card.decision ? (
            <FactList.Item term="QA" width="row">
              <span data-part="qa-decision">{card.decision}</span>
            </FactList.Item>
          ) : null}
          {open ? <FactList.Item term="Open">{open.kind === "link" ? <TextLink href={open.href}>{open.text}</TextLink> : open.text}</FactList.Item> : null}
          {sha ? (
            <FactList.Item term="Build" kind="code">
              {sha}
            </FactList.Item>
          ) : null}
          {login ? (
            <FactList.Item term="Log in as" kind="code">
              {login}
            </FactList.Item>
          ) : null}
          {card.serve ? (
            <FactList.Item term="Serves" width="row">
              <span data-part="qa-serve">{card.serve.why ? `${card.serve.words}: ${card.serve.why}` : card.serve.words}</span>
            </FactList.Item>
          ) : null}
        </FactList>
      ) : null}
      {card.serve?.state === "serving" || card.serve?.state === "missing" ? (
        <Pane.Note tone="attention" data-part="qa-serve-note">
          {card.serve.state === "missing" ? QA_SERVE_NOTES.missing : QA_SERVE_NOTES.serving(card.serve.words)}
        </Pane.Note>
      ) : null}
      {open?.kind === "desktop-only" ? (
        <Pane.Note tone="attention" data-part="qa-desktop-only">
          {QA_DESKTOP_ONLY}
        </Pane.Note>
      ) : null}
      {card.evidence ? <Card.Evidence>{card.evidence}</Card.Evidence> : null}
    </>
  );
}

/**
 * The QA server's readiness (issue #84): its line, and on a failure the button that has the waiting Worker restart it
 * (on an expired session, make a new one). Nothing while the repository's Setup names no check.
 */
function ReadyLine({ card, disabled, onRestart }: { card: Plan; disabled: boolean; onRestart: () => void }) {
  const ready = card.ready;
  if (ready.kind === "none") {
    return null;
  }
  const detail = ready.kind === "notReady" ? ready.reason : ready.kind === "sessionExpired" ? `${ready.file} · make a new one: ${ready.renew}` : "";
  const failed = ready.kind === "notReady" || ready.kind === "sessionExpired";
  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-2" data-part="qa-readiness">
      <QaTest.Ready state={ready.kind} {...(detail ? { detail } : {})} />
      {failed ? (
        <Button id={`qa-restart-${card.id}`} data-action="qa-restart" data-question={card.id} disabled={disabled} onClick={onRestart}>
          {ready.kind === "sessionExpired" ? "Make a new session" : "Restart the QA server"}
        </Button>
      ) : null}
    </div>
  );
}

/** "2 of 5 tested · 1 pass · 1 fail · 1 not testable": a Not testable test is never counted as tested (issue #82). */
function Tally({ tested, passed, failed, untestable, total }: { tested: number; passed: number; failed: number; untestable: number; total: number }) {
  return (
    <p className="m-0 flex gap-4 font-mono text-xs tracking-widest text-fg-muted uppercase">
      {/* One text run: split text nodes shape the letter-spaced line differently. */}
      <span>{`${tested} of ${total} tested`}</span>
      {passed > 0 ? <Ink tone="success">{passed} pass</Ink> : null}
      {failed > 0 ? <Ink tone="danger">{failed} fail</Ink> : null}
      {untestable > 0 ? <span>{untestable} not testable</span> : null}
    </p>
  );
}

export type AnsweredQaCardProps = Pick<QuestionCardProps, "question" | "item" | "hosts" | "role" | "isEntering"> & { card: Plan };

/**
 * An answered QA card, opened from its row: the plan as the open card shows it, read-only, with every test whole
 * (its steps and expected result) and the verdict the user's answer gave it (`qaMarksOf`), the tally, then the files
 * the answer carried and the relay note, as a closed `ChoiceCard` shows them. Nothing to press, and no QA marks
 * read or written: the answer is the record.
 */
export function AnsweredQaCard({ question, item, hosts, role, isEntering, card }: AnsweredQaCardProps) {
  const assets = useAssets();
  const marks = qaMarksOf(card.tests, question.answer ?? "");
  const rows = card.tests.map((test) => ({ test, mark: marks.get(test.id) ?? null }));
  const count = (verdict: QaMarkVerdict) => rows.filter(({ mark }) => mark?.verdict === verdict).length;
  const [passed, failed, untestable] = [count("pass"), count("fail"), count("untestable")];
  return (
    <Card kind={card.ask} entering={isEntering} waits={false} data-testid={`question-${card.id}`}>
      <PlanHead question={question} item={item} hosts={hosts} role={role} card={card} />
      <QaTest>
        {rows.map(({ test, mark }) => (
          <QaTest.Result
            key={test.id}
            testId={test.id}
            title={test.title}
            meta={[test.criterion, test.role].filter(Boolean).join(" · ")}
            steps={test.steps}
            expected={test.expected}
            verdict={mark?.verdict ?? null}
            note={mark?.note ? mark.note : null}
          />
        ))}
      </QaTest>
      <Tally tested={passed + failed} passed={passed} failed={failed} untestable={untestable} total={card.tests.length} />
      <Attachments items={question.attachments ?? []} getAsset={assets.get} />
      {question.relayNote ? <Card.Note>{question.relayNote}</Card.Note> : null}
    </Card>
  );
}

/** Whether a test marked `verdict` stays open at its note: a Fail and a Not testable do, a Pass folds at once. */
function keepsOpen(verdict: QaMarkVerdict | undefined): boolean {
  return verdict === "fail" || verdict === "untestable";
}

/** The open test's note field's label, by its mark (issue #82). */
function noteLabel(testId: string, verdict: QaMarkVerdict | undefined): string {
  switch (verdict) {
    case "fail":
      return `What went wrong in ${testId}`;
    case "untestable":
      return `Why ${testId} cannot be tested`;
    default:
      return `Note on ${testId} (optional)`;
  }
}
