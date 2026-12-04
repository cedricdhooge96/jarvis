import type { ComponentProps, ReactNode } from "react";
import type { QaRunVerdict } from "../../protocol/generated/QaRunVerdict";
import type { QaMarkVerdict } from "../../model/questionCard";
import { recipe } from "./recipe";
import { FOCUS_RING } from "./focusRing";
import { PRESSED } from "./pressed";

/*
 * The tests of a QA card: every test shut to
 * one line (`.qa-test.qa-row`, a button that opens it) but the open one (`.qa-test.qa-current`),
 * which shows its steps, the expected result and Pass, Fail and Not testable (`.qa-v`). An answered plan shows
 * each test whole and read-only (`QaTest.Result`), with the verdict the answer gave it.
 *
 * Issue #82: Not testable is the third verdict (the tester could not run the test), in the muted tone, as nobody acts
 * on it; a note shows under the title for any verdict, red on a fail, muted on the others.
 *
 * Every row is one grid (improvements item 2): the status ring, the id, the title and the state word are its columns,
 * on one baseline, and what an opened test holds sits under the title, from the title's left edge (`TestBody`).
 *
 * Issue #67: a test the automated QA run came back on shows its result (`QaTest.Automated`: the verdict, the evidence
 * line and the screenshot's thumbnail) under its row, shut or open, and the card's run says where it stands
 * (`QaTest.Run`).
 *
 * Issue #95: a round after a fix keeps the earlier passes. A kept test's shut row says where it passed (`kept`, under its
 * title, as a test's meta line); a press opens it, so the tester can run it again. An opened test the round asks again says
 * why (`QaTest.Why`).
 */
const qaTest = recipe({
  base: "grid grid-cols-[auto_auto_minmax(0,1fr)_auto] items-baseline gap-x-2.5 border px-3 py-2.5 text-fg",
  variants: {
    // `.qa-row` sets `font: inherit`, so it takes the body's 1.5 leading (Ruling 5d).
    shape: {
      shut: `min-h-11 w-full cursor-pointer text-left font-body text-sm leading-normal bg-surface-field hover:enabled:border-accent focus-visible:border-accent ${PRESSED.tint} ${FOCUS_RING} disabled:cursor-default`,
      open: "gap-y-2.5",
    },
    // `.qa-test.is-pass` and `.is-fail`; the open test's QA colour outranks them (`.qa-current`).
    verdict: {
      none: "border-edge",
      pass: "border-success-dim",
      fail: "border-danger",
      untestable: "border-fg-muted",
      current: "border-state-qa bg-state-qa-tint",
    },
  },
  defaults: { shape: "shut", verdict: "none" },
});

/**
 * `.qa-dot`: a ring, filled green or red once marked, a thicker ring in the QA colour on the open test. It has no
 * text, so the row's baseline meets its bottom edge; `top-0.5` lowers it onto the middle of the title's small letters.
 */
const dot = recipe({
  base: "relative top-0.5 size-3 flex-none rounded-full border",
  variants: {
    mark: {
      none: "border-fg-muted",
      pass: "border-success bg-success",
      fail: "border-danger bg-danger",
      untestable: "border-fg-muted bg-fg-muted",
      now: "border-2 border-state-qa",
    },
  },
  defaults: { mark: "none" },
});

/** `.qa-word`: the shut test's state word. */
const word = recipe({
  base: "flex-none font-mono text-xs tracking-widest uppercase",
  variants: { verdict: { none: "text-fg-muted", pass: "text-success", fail: "text-danger", untestable: "text-fg-muted" } },
  defaults: { verdict: "none" },
});

/** `.qa-v`: Pass, Fail or Not testable, filled once pressed (`.on`). */
const verdictButton = recipe({
  base: `min-h-13 cursor-pointer border font-display text-sm/[normal] tracking-widest uppercase disabled:cursor-not-allowed ${FOCUS_RING}`,
  variants: {
    look: {
      pass: `border-success bg-surface-field text-success ${PRESSED.success}`,
      "pass-on": `border-success bg-success text-fg-on-fill ${PRESSED.filled}`,
      fail: `border-danger bg-surface-field text-danger ${PRESSED.danger}`,
      "fail-on": `border-danger bg-danger text-fg-on-fill ${PRESSED.filled}`,
      untestable: `col-span-2 border-fg-muted bg-surface-field text-fg-muted ${PRESSED.muted}`,
      "untestable-on": `col-span-2 border-fg-muted bg-fg-muted text-fg-on-fill ${PRESSED.filled}`,
    },
  },
  defaults: { look: "pass" },
});

/** A test's title, which takes the room its line leaves. */
const TITLE = "min-w-0 flex-auto";

/** A test's meta line under its title: the criterion and the role, or where a kept pass was given. */
const META = "block font-mono text-xs text-fg-muted";

const WORDS: Record<QaMarkVerdict, string> = { pass: "Pass", fail: "Fail", untestable: "Not testable" };

/** A test's note under its title: red on a fail, muted on a pass or a Not testable; its line breaks kept. */
const noteLook = recipe({
  base: "whitespace-pre-line [overflow-wrap:anywhere]",
  variants: { verdict: { pass: "text-fg-muted", fail: "text-danger", untestable: "text-fg-muted" } },
  defaults: { verdict: "fail" },
});

/**
 * `.qa-id`: in the QA colour on every test, shut, open or answered, so the colour carries through
 * the QA rows as through the cell and the card frame (item 1); a marked test's ring and word keep
 * its verdict's green or red.
 */
const idLook = recipe({
  base: "min-w-10 flex-none font-mono text-xs text-state-qa",
  variants: {},
  defaults: {},
});

/** `.qa-list`: the tests, one per item. */
function QaTestList({ children }: { children: ReactNode }) {
  return (
    <ol className="m-0 flex list-none flex-col gap-2 p-0" aria-label="Tests">
      {children}
    </ol>
  );
}

export type QaTestShutProps = Omit<ComponentProps<"button">, "className" | "style" | "type" | "children" | "aria-expanded"> & {
  testId: string;
  title: string;
  verdict: QaMarkVerdict | null;
  /** The test's note, under its title (issue #82: any verdict's). */
  note: string | null;
  /** Who runs it when not the automated run, "By hand" (issue #139), under its title; none for another test. */
  by?: string | null;
  /** Where a kept pass was given, "Kept from round 1 · 4f2c1ab" (issue #95), under its title; none for another test. */
  kept?: string | null;
  /** What sits under the row, outside its button: the automated run's result (`QaTest.Automated`). */
  children?: ReactNode;
};

/** One muted mono line under a shut test's title, named by its part; nothing without text. */
function MetaLine({ part, text }: { part: "qa-by" | "qa-kept"; text: string | null }) {
  return text ? (
    <span className={META} data-part={part}>
      {text}
    </span>
  ) : null;
}

/** A test shut to its line: its dot, id, title and state word; a press opens it. The automated run's result under it. */
function QaTestShut({ testId, title, verdict, note, by = null, kept = null, children, ...button }: QaTestShutProps) {
  return (
    <li className="flex flex-col">
      <button type="button" {...button} aria-expanded={false} className={qaTest({ shape: "shut", verdict: verdict ?? "none" })}>
        <span className={dot({ mark: verdict ?? "none" })} aria-hidden="true" />
        <span className={idLook()}>{testId}</span>
        <span className={TITLE}>
          {title}
          <MetaLine part="qa-by" text={by} />
          <MetaLine part="qa-kept" text={kept} />
          {note && verdict ? <span className={`block text-xs ${noteLook({ verdict })}`}>{note}</span> : null}
        </span>
        <span className={word({ verdict: verdict ?? "none" })}>{verdict ? WORDS[verdict] : "Open"}</span>
      </button>
      {children}
    </li>
  );
}

/** `.qa-auto`: the automated run's result of one test, edged in the QA colour, its thumbnail at the end. */
const automated = recipe({
  base: "flex min-w-0 items-start gap-3 border-l-3 border-state-qa bg-surface-field px-3 py-2",
  variants: {},
  defaults: {},
});

/** The run's verdict word in its tone: passed green, failed red, could not run muted. */
const RUN_WORD: Record<QaRunVerdict, { verdict: "pass" | "fail" | "none"; text: string }> = {
  passed: { verdict: "pass", text: "Automated · passed" },
  failed: { verdict: "fail", text: "Automated · failed" },
  blocked: { verdict: "none", text: "Automated · could not run" },
};

export type QaTestAutomatedProps = {
  verdict: QaRunVerdict;
  /** One line of what the browser showed. */
  evidence: string;
  /** The screenshot's thumbnail (an `Attachments` of its one asset), when the run saved one. */
  children?: ReactNode;
};

/** What the automated QA run found for one test: its verdict, the evidence line and the screenshot's thumbnail. */
function QaTestAutomated({ verdict, evidence, children }: QaTestAutomatedProps) {
  const shown = RUN_WORD[verdict];
  return (
    <div className={automated()} data-part="qa-automated" data-verdict={verdict}>
      <div className="min-w-0 flex-auto">
        <span className={word({ verdict: shown.verdict })}>{shown.text}</span>
        <p className="m-0 text-sm/[inherit] [overflow-wrap:anywhere]">{evidence}</p>
      </div>
      {children}
    </div>
  );
}

/** `.qa-run`: the card's automated run state line, mono and uppercase as the tally, in its tone. */
const runLine = recipe({
  base: "m-0 font-mono text-xs tracking-widest uppercase [overflow-wrap:anywhere]",
  variants: {
    state: {
      running: "text-state-qa",
      done: "text-fg-muted",
      failed: "text-danger",
    },
  },
  defaults: { state: "running" },
});

export type QaTestRunProps = {
  /** Running (the call is out or held), done (each test holds its result), failed (`reason` says why). */
  state: "running" | "done" | "failed";
  /** A failed run's reason. */
  reason?: string;
};

const RUN_WORDS = {
  running: "Automated QA running",
  done: "Automated QA done · check each verdict, then send",
  failed: "Automated QA failed",
} as const;

/** Where the card's automated QA run stands, one line; a status for assistive technology. */
function QaTestRun({ state, reason }: QaTestRunProps) {
  return (
    <p className={runLine({ state })} role="status" data-part="qa-run" data-state={state}>
      {state === "failed" && reason ? `${RUN_WORDS.failed} · ${reason}` : RUN_WORDS[state]}
    </p>
  );
}

const readyLine = recipe({
  base: "m-0 font-mono text-xs tracking-widest uppercase [overflow-wrap:anywhere]",
  variants: {
    state: {
      checking: "text-state-qa",
      restarting: "text-state-qa",
      ready: "text-success",
      notReady: "text-danger",
      sessionExpired: "text-attention",
    },
  },
  defaults: { state: "checking" },
});

export type QaTestReadyProps = {
  /** Checking or restarting (in flight), ready, not ready (`detail` says why), the session expired (`detail` says what to do). */
  state: "checking" | "restarting" | "ready" | "notReady" | "sessionExpired";
  /** Why it is not ready, or the session file and its step for a new one. */
  detail?: string;
};

const READY_WORDS = {
  checking: "Checking the QA server",
  restarting: "Restarting the QA server",
  ready: "QA server ready",
  notReady: "QA server not ready",
  sessionExpired: "QA session expired",
} as const;

/** Whether the card's QA server answers its readiness check (issue #84), one line; a status for assistive technology. */
function QaTestReady({ state, detail }: QaTestReadyProps) {
  return (
    <p className={readyLine({ state })} role="status" data-part="qa-ready" data-state={state}>
      {detail ? `${READY_WORDS[state]} · ${detail}` : READY_WORDS[state]}
    </p>
  );
}

export type QaTestOpenProps = {
  testId: string;
  title: string;
  /** "A2 · admin": the criterion and the role, when the plan names them. */
  meta: string;
  steps: readonly string[];
  expected: string;
  /** `QaTest.Verdicts`, then the note of a failed test. */
  children: ReactNode;
};

/** An opened test's head line, as the row's first grid line: its dot, id, title and meta, and a word after them when it has one. */
function TestHead({ testId, title, meta, mark, children }: Pick<QaTestOpenProps, "testId" | "title" | "meta"> & { mark: "now" | QaMarkVerdict | "none"; children?: ReactNode }) {
  return (
    <>
      <span className={dot({ mark })} aria-hidden="true" />
      <span className={idLook()}>{testId}</span>
      <span className={TITLE}>
        <span className="block text-base/[inherit] font-semibold">{title}</span>
        {meta ? <span className={META}>{meta}</span> : null}
      </span>
      {children}
    </>
  );
}

/**
 * What an opened test holds, under its title from the title's left edge to the row's end: its steps (their numbers
 * hang in the gutter before that edge), its expected result, then what the caller adds.
 */
function TestBody({ steps, expected, children }: Pick<QaTestOpenProps, "steps" | "expected"> & { children?: ReactNode }) {
  return (
    <div className="col-[3/-1] flex min-w-0 flex-col gap-2.5">
      {steps.length > 0 ? (
        <ol className="m-0 flex list-decimal flex-col gap-0.5 p-0 text-sm/[inherit]">
          {steps.map((step, index) => (
            <li key={index}>{step}</li>
          ))}
        </ol>
      ) : null}
      {expected ? (
        <p className="m-0 border-l-3 border-accent bg-accent-tint px-3 py-2 text-sm/[inherit]">
          <span className="block font-mono text-xs tracking-widest text-accent uppercase">Expected</span>
          {expected}
        </p>
      ) : null}
      {children}
    </div>
  );
}

/** The open test: its steps, the expected result, then Pass and Fail (and the automated run's result first, when the caller gives it). */
function QaTestOpen({ testId, title, meta, steps, expected, children }: QaTestOpenProps) {
  return (
    <li className={qaTest({ shape: "open", verdict: "current" })} aria-current="step">
      <TestHead testId={testId} title={title} meta={meta} mark="now" />
      <TestBody steps={steps} expected={expected}>
        {children}
      </TestBody>
    </li>
  );
}

export type QaTestResultProps = Omit<QaTestOpenProps, "children"> & {
  /** The verdict the answer gave the test; null when it gave none. */
  verdict: QaMarkVerdict | null;
  /** The test's note (any verdict's, issue #82), its line breaks kept. */
  note: string | null;
};

/** A test of an answered plan, read-only: its verdict on its head line, then its steps, the expected result and its note. */
function QaTestResult({ testId, title, meta, steps, expected, verdict, note }: QaTestResultProps) {
  return (
    <li className={qaTest({ shape: "open", verdict: verdict ?? "none" })}>
      <TestHead testId={testId} title={title} meta={meta} mark={verdict ?? "none"}>
        <span className={word({ verdict: verdict ?? "none" })}>{verdict ? WORDS[verdict] : "Not tested"}</span>
      </TestHead>
      <TestBody steps={steps} expected={expected}>
        {note && verdict ? <p className={`m-0 text-sm/[inherit] ${noteLook({ verdict })}`}>{note}</p> : null}
      </TestBody>
    </li>
  );
}

/** Why the round asks this test (again), the QA author's one sentence (issue #95): in the open test, above its verdicts. */
function QaTestWhy({ children }: { children: ReactNode }) {
  return (
    <p className="m-0 text-sm/[inherit] [overflow-wrap:anywhere]" data-part="qa-why">
      <span className="block font-mono text-xs tracking-widest text-fg-muted uppercase">Why this test</span>
      {children}
    </p>
  );
}

/** `.qa-big`: Pass and Fail side by side, as board 5.12 draws them; Not testable (issue #82) on the whole row under them, so its two words never break on a phone. */
function QaTestVerdicts({ children }: { children: ReactNode }) {
  return <div className="grid grid-cols-2 gap-2.5">{children}</div>;
}

export type QaTestVerdictProps = Omit<ComponentProps<"button">, "className" | "style" | "type" | "children" | "aria-pressed"> & {
  verdict: QaMarkVerdict;
  /** This verdict is the test's mark. */
  pressed: boolean;
};

/** Pass, Fail or Not testable: a toggle whose pressed state is the test's mark. */
function QaTestVerdict({ verdict, pressed, ...button }: QaTestVerdictProps) {
  return (
    <button type="button" {...button} aria-pressed={pressed} className={verdictButton({ look: pressed ? `${verdict}-on` : verdict })}>
      {WORDS[verdict]}
    </button>
  );
}

/**
 * A QA card's tests: `QaTest.List` of `QaTest.Shut` and one `QaTest.Open` with its `QaTest.Verdicts`;
 * an answered card's, `QaTest.Result` each. `QaTest.Automated` is one test's automated result, `QaTest.Run` the
 * card's run state line (issue #67), `QaTest.Ready` its QA server's readiness line (issue #84).
 */
export const QaTest = Object.assign(QaTestList, {
  Shut: QaTestShut,
  Open: QaTestOpen,
  Result: QaTestResult,
  Why: QaTestWhy,
  Verdicts: QaTestVerdicts,
  Verdict: QaTestVerdict,
  Automated: QaTestAutomated,
  Run: QaTestRun,
  Ready: QaTestReady,
});
