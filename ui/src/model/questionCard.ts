/* A Question as its card, and a QA card's marks. */
import type { QaKept } from "../protocol/generated/QaKept";
import type { QaRunResult } from "../protocol/generated/QaRunResult";
import type { QaTest } from "../protocol/generated/QaTest";
import type { QaVerdict } from "../protocol/generated/QaVerdict";
import type { QuestionId } from "../protocol/generated/QuestionId";
import { askKind, isUsableTest, type AskKind } from "./ask";
import { homeShort } from "./folder";
import type { WindowFacts } from "../protocol/generated/WindowFacts";
import { plainHead, USAGE_HEAD } from "./windowCard";
import { permissionTitle } from "./permissionCard";
import { recommendedIndex } from "./recommended";
import type { QuestionKind } from "./question";
import type { QuestionDoc } from "./types";
import { isWorkersChoice } from "./workerChoice";

const MAX_OPTIONS = 5;

const MAX_QA_TESTS = 12;

const QA_RESULTS = new Set<unknown>(["pass", "fail"]);

const RUN_VERDICTS = new Set<unknown>(["passed", "failed", "blocked"]);

/**
 * Where a QA card's automated QA run stands (issue #67, the Question's `automated`): none pressed yet, running, done
 * (each test holds its result), or failed with why.
 */
export type QaRunState = { kind: "none" } | { kind: "running" } | { kind: "done" } | { kind: "failed"; reason: string };

/** The run state of a `qa` doc's `automated`; an unknown shape reads as none. */
function qaRunOf(automated: unknown): QaRunState {
  if (!automated || typeof automated !== "object") {
    return { kind: "none" };
  }
  const run = automated as Partial<Record<string, unknown>>;
  if (run["kind"] === "running" || run["kind"] === "done") {
    return { kind: run["kind"] };
  }
  if (run["kind"] === "failed") {
    return { kind: "failed", reason: typeof run["reason"] === "string" ? run["reason"] : "" };
  }
  return { kind: "none" };
}

/**
 * Where a QA card's readiness check stands (issue #84, the Question's `ready`): none (the Setup names no check, or the
 * card has no address), checking, ready, not ready with why, the session expired with its file and the step that
 * makes a new one, or restarting the QA server. `at` is when the check or the restart was asked, in ms.
 */
export type QaReadyState =
  | { kind: "none" }
  | { kind: "checking"; at: number }
  | { kind: "ready"; at: number }
  | { kind: "notReady"; at: number; reason: string }
  | { kind: "sessionExpired"; at: number; file: string; renew: string }
  | { kind: "restarting"; at: number };

/** The readiness state of a `qa` doc's `ready`; an unknown shape reads as none. */
function qaReadyOf(ready: unknown): QaReadyState {
  if (!ready || typeof ready !== "object") {
    return { kind: "none" };
  }
  const doc = ready as Partial<Record<string, unknown>>;
  const at = typeof doc["at"] === "string" ? Date.parse(doc["at"]) : Number.NaN;
  const text = (value: unknown) => (typeof value === "string" ? value : "");
  if (Number.isNaN(at)) {
    return { kind: "none" };
  }
  switch (doc["kind"]) {
    case "checking":
    case "ready":
    case "restarting":
      return { kind: doc["kind"], at };
    case "notReady":
      return { kind: "notReady", at, reason: text(doc["reason"]) };
    case "sessionExpired":
      return { kind: "sessionExpired", at, file: text(doc["file"]), renew: text(doc["renew"]) };
    default:
      return { kind: "none" };
  }
}

/**
 * How a QA plan is served (issue #85, the Question's `serve`): the mode in words ("production preview, 2 instances"),
 * the QA author's reason, and where its serve stands: none (the dev server serves it as it is), serving, served, or
 * missing (the plan needs a production preview and the Setup has none).
 */
export type QaServeView = { words: string; why: string; state: "none" | "serving" | "served" | "missing" };

/** The note a QA card shows before its first test while its mode is served, or when the Setup lacks it. */
export const QA_SERVE_NOTES = {
  serving: (words: string) => `Jarvis is serving the ${words}: wait for it before the first test.`,
  missing: "This plan needs a production preview, and the Setup has no production preview command. Serve a production build by hand before the first test, or add Production preview in Settings › Repositories › Setup.",
} as const;

/** The serve of a `qa` doc's `serve`, or null when it names none (or an unknown shape). */
function qaServeOf(serve: unknown): QaServeView | null {
  if (!serve || typeof serve !== "object") {
    return null;
  }
  const doc = serve as Partial<Record<string, unknown>>;
  const mode = doc["mode"] === "preview" ? "production preview" : doc["mode"] === "dev" ? "dev server" : null;
  if (mode === null) {
    return null;
  }
  const instances = typeof doc["instances"] === "number" && doc["instances"] > 1 ? doc["instances"] : 1;
  const state = doc["state"] && typeof doc["state"] === "object" ? (doc["state"] as Partial<Record<string, unknown>>)["kind"] : undefined;
  return {
    words: instances > 1 ? `${mode}, ${instances} instances` : mode,
    why: typeof doc["why"] === "string" ? doc["why"] : "",
    state: state === "serving" || state === "served" || state === "missing" ? state : "none",
  };
}

/** How long a readiness result holds before opening the card checks again. */
export const QA_RECHECK_AFTER_MS = 30_000;

/**
 * Whether opening the card at `now` sends a new check (issue #84): only a card with a check, none in flight (checking,
 * restarting), and the last result older than `QA_RECHECK_AFTER_MS`, so a re-render or a quick reopen sends nothing.
 */
export function qaCheckDue(ready: QaReadyState, now: number): boolean {
  return (ready.kind === "ready" || ready.kind === "notReady" || ready.kind === "sessionExpired") && now - ready.at >= QA_RECHECK_AFTER_MS;
}

/** A test's automated result when it is whole; else none. */
function runResultOf(value: unknown): QaRunResult | undefined {
  if (!value || typeof value !== "object") {
    return undefined;
  }
  const result = value as Partial<QaRunResult>;
  if (!RUN_VERDICTS.has(result.verdict) || typeof result.evidence !== "string") {
    return undefined;
  }
  return { verdict: result.verdict!, evidence: result.evidence, ...(result.screenshot ? { screenshot: result.screenshot } : {}) };
}

/** The card of a question every kind but `permission`, `plan` and a usable `qa` plan shares: options, one free answer. */
export type PlainCard = {
  id: QuestionId;
  kind: Exclude<QuestionKind, "permission" | "plan">;
  /** What the card asks (`askKind`): the kind it wears, open or closed. */
  ask: Exclude<AskKind, "permission" | "plan" | "qa">;
  title: string;
  /** The head's word where it is not its kind's: STRONGER MODEL? (the ceiling card) or USAGE (the window card), board 5.13. */
  head: string | null;
  /** The usage window a window card asks about (its bar, the Question's `window`); null on every other card. */
  window: WindowFacts | null;
  evidence: string | null;
  options: string[];
  recommendedIndex: number;
  allowsText: boolean;
  draft: string | null;
  /**
   * A failure card's reason (`fail-<item>-<k>`, D11: "<step> failed: <reason>"), shown under its title "<step> failed"
   * on board 5.14's blocked line; absent on every other card.
   */
  reason?: string;
  /** A design pick's round (the `choice`'s `round`, issue #3), from 1; absent on every other card. */
  round?: number;
  /**
   * The one link a choice's options share (the `choice`'s `link`, issue #26): a design pick's Design artifact, whose
   * artboards the options name, shown once above them. Only an `https` link; absent on every other card.
   */
  link?: string;
  /**
   * Why Jarvis recommends the option at `recommendedIndex`, in one sentence (a `choice`'s or a `confirm`'s `why`, issue
   * #25); absent on a card with none (an older engine's, or one whose evidence says it all).
   */
  why?: string;
  /**
   * How the free answer shows when it is not a field under the options: `other`, the last option "Other", which opens
   * the field (a Worker's choice, issue #62, `workerChoice`); absent on every other card.
   */
  freeAnswer?: "other";
};

/**
 * What a card's head adds for its `round` (a QA plan's, a design pick's): ` · round <r>` from round 2 on, nothing for
 * the first round or none.
 */
export function roundWords(round: number | undefined): string {
  return round !== undefined && round > 1 ? ` · round ${round}` : "";
}

/** A failure card's id (D11, the engine's `rules::if_fails`): `fail-<item id>-<k>`. */
const FAILURE_CARD = /^fail-.+-\d+$/;

/** An Ask me card's id (D10, the engine's `rules::ask_me`): `<item id>-ask-<step number>-<k>`, e.g. `acme-demo-15-ask-8-1`. */
const ASK_ME_CARD = /-ask-[0-9A-Za-z]+-\d+$/;

/**
 * Whether a Question takes only its own options (Ruling R10): the Ask me confirm and the failure choice, as MERGE? and
 * clean up; no free answer and no "I need to clarify" (the engine asks such an answer's card again).
 */
function onlyItsOptions(doc: { id: string; kind: string }): boolean {
  return (doc.kind === "confirm" && ASK_ME_CARD.test(doc.id)) || (doc.kind === "choice" && FAILURE_CARD.test(doc.id));
}

/** What splits a failure card's question: "<step> failed: <reason>". */
const FAILED = " failed: ";

/** A failure card's title and reason; null for any other Question, or one whose words the HUD cannot split. */
function failureWords(doc: { id: string; kind: string; question?: string }): { title: string; reason: string } | null {
  const at = doc.question?.indexOf(FAILED) ?? -1;
  if (doc.kind !== "choice" || !FAILURE_CARD.test(doc.id) || doc.question === undefined || at < 0) {
    return null;
  }
  return { title: doc.question.slice(0, at + FAILED.length - 2), reason: doc.question.slice(at + FAILED.length) };
}

/**
 * The card of a `permission` question: a worker waits on a permission prompt for one tool call, which the user
 * allows or denies. `tool` names the call's kind and `command` is its bare target (Ruling R11): the exact command
 * (Bash), the absolute path, the URL, or empty (a web search, an MCP tool); it is shown whole. A call Jarvis cannot read
 * (Ruling R32) has neither: the card is `unread`, its title the engine's reason, and it has no command and no Always.
 */
export type PermissionCard = {
  id: QuestionId;
  kind: "permission";
  ask: "permission";
  title: string;
  agent: string | null;
  /** The call's kind; empty on an `unread` card. */
  tool: string;
  /** The call's bare target; empty for a web search, an MCP tool and an `unread` card. */
  command: string;
  /** Whether the agent waits on a call Jarvis cannot read (Ruling R32): no tool, no command, its reason the text. */
  unread: boolean;
  cwd: string | null;
  reason: string | null;
  addDir: string | null;
  /** The allow rule Allow passes; null is the glob kind, whose Allow resumes the agent in safe auto (D12). */
  rule: string | null;
  /** The text the "Always allow in this repository" field starts with; null: this call has no Always (D6). */
  always: string | null;
  evidence: null;
  options: [];
  recommendedIndex: -1;
  allowsText: false;
  draft: null;
};

/**
 * The card of a `qa` question: the QA agent's test plan for a worker's change, which the user runs by hand before
 * the PR opens. `env` says where (`url`, `sha`, `login`); each test is marked Pass or Fail on the card.
 */
/** The QA card's Skip QA (issue #77): the answer the engine reads as no manual QA. */
export const QA_SKIP = "Skip QA";

export type QaCard = {
  id: QuestionId;
  kind: "qa";
  ask: "qa";
  title: string;
  env: { url: string | null; sha: string | null; login: string | null };
  round: number;
  tests: QaTest[];
  /** The automated QA run (issue #67): its tests' results are on `tests`. */
  run: QaRunState;
  /** The QA server's readiness check (issue #84). */
  ready: QaReadyState;
  /** How the plan is served (issue #85); null when the QA author named no mode. */
  serve: QaServeView | null;
  /** Whether the change needs manual QA and why (issue #77), such as "Full QA: a UI file changed: <path>"; null when the QA author decided. */
  decision: string | null;
  evidence: string | null;
  options: [];
  recommendedIndex: -1;
  allowsText: false;
  draft: null;
};

/** The card of a `plan` Question: only what places it (its kind and title); the Plan card reads the rest (`planCard`). */
export type PlanKindCard = {
  id: QuestionId;
  kind: "plan";
  ask: "plan";
  title: string;
  evidence: null;
  options: [];
  recommendedIndex: -1;
  allowsText: false;
  draft: null;
};

export type QuestionCard = PlainCard | PermissionCard | QaCard | PlanKindCard;

/** Whether `card` is a QA plan with tests; a `qa` question without a usable test is a plain card. */
export function isQaCard(card: QuestionCard): card is QaCard {
  return card.kind === "qa" && "tests" in card;
}

function permissionCard(doc: Extract<QuestionDoc, { kind: "permission" }>): PermissionCard {
  const agent = typeof doc.agent === "string" && doc.agent ? doc.agent : null;
  const tool = typeof doc.tool === "string" ? doc.tool : "";
  const command = typeof doc.command === "string" ? doc.command : "";
  const unread = tool === "" && command === "";
  const reason = doc.reason ?? null;
  return {
    id: doc.id,
    kind: "permission",
    ask: "permission",
    // A call Jarvis cannot read has no tool to name: the engine's reason is the card's text (Ruling R32).
    title: unread ? (reason ?? `${agent ?? "A worker"} waits on a call Jarvis cannot read`) : permissionTitle(agent, tool, command, doc.cwd ?? null),
    agent,
    tool,
    command,
    unread,
    // Board 5.10 words a folder with its home as "~"; no card sends the user to a terminal, so no attach line.
    cwd: doc.cwd ? homeShort(doc.cwd) : null,
    reason: unread ? null : reason,
    addDir: doc.addDir ? homeShort(doc.addDir) : null,
    rule: doc.rule,
    always: unread ? null : doc.always,
    evidence: null,
    options: [],
    recommendedIndex: -1,
    allowsText: false,
    draft: null,
  };
}

/** A test's `kept` field (issue #95) when its value is a kept pass's round and commit, else no field. */
function keptField(value: unknown): { kept?: QaKept } {
  const kept = value && typeof value === "object" ? (value as Partial<QaKept>) : null;
  return kept && typeof kept.round === "number" && typeof kept.sha === "string" && kept.sha ? { kept: { round: kept.round, sha: kept.sha } } : {};
}

/** The tests of a `qa` question that carry an id and a title, at most 12; null when none does. */
function qaTests(doc: Extract<QuestionDoc, { kind: "qa" }>): QaTest[] | null {
  const tests = (Array.isArray(doc.tests) ? doc.tests : [])
    .filter(isUsableTest)
    .slice(0, MAX_QA_TESTS)
    .map(
      (test): QaTest => ({
        id: test.id,
        criterion: typeof test.criterion === "string" ? test.criterion : "",
        role: typeof test.role === "string" ? test.role : "",
        title: test.title,
        steps: Array.isArray(test.steps) ? test.steps.filter((step) => typeof step === "string") : [],
        expected: typeof test.expected === "string" ? test.expected : "",
        result: QA_RESULTS.has(test.result) ? test.result : null,
        ...keptField(test.kept),
        ...(typeof test.why === "string" && test.why.trim() ? { why: test.why.trim() } : {}),
        ...(runResultOf(test.automated) ? { automated: runResultOf(test.automated) } : {}),
        ...(test.by === "person" ? { by: "person" as const } : {}),
      }),
    );
  return tests.length > 0 ? tests : null;
}

function qaCard(doc: Extract<QuestionDoc, { kind: "qa" }>, tests: QaTest[]): QaCard {
  const env: Partial<Record<string, unknown>> = doc.env && typeof doc.env === "object" ? doc.env : {};
  const text = (value: unknown) => (typeof value === "string" && value ? value : null);
  return {
    id: doc.id,
    kind: "qa",
    ask: "qa",
    title: doc.question,
    env: { url: text(env["url"]), sha: text(env["sha"]), login: text(env["login"]) },
    round: Number.isInteger(doc.round) ? doc.round : 1,
    tests,
    run: qaRunOf(doc.automated),
    ready: qaReadyOf(doc.ready),
    serve: qaServeOf(doc.serve),
    decision: text(doc.qaDecision),
    evidence: doc.evidence ?? null,
    options: [],
    recommendedIndex: -1,
    allowsText: false,
    draft: null,
  };
}

/** The card of one question doc; a doc with bad options still gives a card with a free answer. */
export function questionCard(doc: QuestionDoc): QuestionCard {
  if (doc.kind === "permission") {
    return permissionCard(doc);
  }
  const tests = doc.kind === "qa" ? qaTests(doc) : null;
  if (doc.kind === "qa" && tests) {
    return qaCard(doc, tests);
  }
  if (doc.kind === "plan") {
    return { id: doc.id, kind: "plan", ask: "plan", title: doc.card.title, evidence: null, options: [], recommendedIndex: -1, allowsText: false, draft: null };
  }
  // A start card is `StartCard`'s (boards 4.4, P3-B), an issue draft `DraftCard`'s (board 4.2); here only their closed rows read them.
  // The REPORT, DESIGN and flow file cards (P4) have their own cards (`ReportCard`, `DesignCard`, `FlowFileCard`); here
  // only their closed rows read them, a REPORT in its cyan and a DESIGN in its violet (boards 5.6, 5.7).
  if (doc.kind === "report" || doc.kind === "design" || doc.kind === "flowFile") {
    const title = doc.kind === "report" ? doc.question : doc.kind === "design" ? "Approve this design?" : `Use the flow file of ${doc.repo}?`;
    const ask = doc.kind === "flowFile" ? "question" : doc.kind;
    return { id: doc.id, kind: doc.kind, ask, title, head: null, window: null, evidence: null, options: [], recommendedIndex: -1, allowsText: false, draft: null };
  }
  // The Review card (the Review desk, board R.5) is `ReviewCard`; here only its closed row reads it, in its gold.
  if (doc.kind === "review") {
    return { id: doc.id, kind: doc.kind, ask: "review", title: "Review this PR?", head: null, window: null, evidence: null, options: [], recommendedIndex: -1, allowsText: false, draft: null };
  }
  if (doc.kind === "start" || doc.kind === "draft") {
    const counted = doc.kind === "start" ? doc.rows.filter((row) => row.inBatch === null).length : 0;
    const title =
      doc.kind === "draft" ? doc.title : doc.item !== null && doc.batch === null ? `Start ${doc.rows[0]?.title ?? "this Item"}?` : counted === 1 ? "Start this Item?" : `Start these ${counted} Items?`;
    return { id: doc.id, kind: doc.kind, ask: doc.kind === "start" ? "start" : "question", title, head: null, window: null, evidence: null, options: [], recommendedIndex: -1, allowsText: false, draft: null };
  }
  const options = Array.isArray(doc.options) ? doc.options.slice(0, MAX_OPTIONS) : [];
  const ask = askKind(doc);
  const head = plainHead({ id: doc.id, item: doc.item ?? null });
  const failed = failureWords(doc);
  return {
    id: doc.id,
    kind: doc.kind,
    // A `qa` Question with no usable test is a plain card, and its kind a question's.
    ask: ask === "permission" || ask === "plan" || ask === "qa" ? "question" : ask,
    title: failed?.title ?? doc.question,
    ...(failed === null ? {} : { reason: failed.reason }),
    ...(doc.kind === "choice" && Number.isInteger(doc.round) ? { round: doc.round } : {}),
    ...(doc.kind === "choice" && typeof doc.link === "string" && isHttpsLink(doc.link) ? { link: doc.link } : {}),
    head,
    window: head === USAGE_HEAD && doc.kind === "confirm" ? (doc.window ?? null) : null,
    evidence: doc.evidence ?? null,
    options,
    recommendedIndex: recommendedIndex(options, doc.recommended),
    ...((doc.kind === "choice" || doc.kind === "confirm") && typeof doc.why === "string" && doc.why !== "" ? { why: doc.why } : {}),
    // Every plain card keeps its free answer, the window card too (P2's gap, folded into P3 Tasks 7 and 17); the Ask me
    // and failure cards take only their options (Ruling R10).
    allowsText: !onlyItsOptions(doc),
    ...(isWorkersChoice(doc) ? { freeAnswer: "other" as const } : {}),
    draft: (doc.kind === "text" ? doc.recommended : doc.draft) ?? null,
  };
}

/** Whether `url` is an `https` link a card may open (a choice's `link`, issue #26). */
function isHttpsLink(url: string): boolean {
  return /^https:\/\/\S+$/.test(url);
}

/**
 * A user's verdict on one test of a QA card: a pass or a fail as a plan keeps them (`QaVerdict`), or "untestable"
 * (issue #82): the tester could not run the test. A plan never keeps that one from an earlier round, so it is the
 * card's own, and the wire's `QaVerdict` stays as it is.
 */
export type QaMarkVerdict = QaVerdict | "untestable";

/** A user's mark on one test of a QA card: the verdict and the note (optional on a pass, the reason on "untestable"). */
export type QaMark = { verdict: QaMarkVerdict; note: string };

/** Whether `mark` is a Not testable with no reason yet: it may not be sent (issue #82). */
export function lacksReason(mark: QaMark | null): boolean {
  return mark?.verdict === "untestable" && mark.note.trim() === "";
}

/**
 * A test's mark: the user's on this card, else the automated QA run's (issue #67: passed is a Pass, failed a Fail
 * whose note is the run's evidence; a test that could not run is not marked by it), else the result the plan kept
 * from an earlier round, else null. The run's marks are pre-filled: the user confirms or changes them.
 */
export function qaMarkOf(test: QaTest, marks: ReadonlyMap<string, QaMark>): QaMark | null {
  return marks.get(test.id) ?? automatedMarkOf(test) ?? (test.result ? { verdict: test.result, note: "" } : null);
}

/**
 * Where a kept test's pass was given, "Kept from round 1 · 4f2c1ab" (issue #95), while that pass is still its mark: not
 * once the user marked it on this card (they ran it again) or the automated run pre-filled it. Null for another test.
 */
export function qaKeptWords(test: QaTest, marks: ReadonlyMap<string, QaMark>): string | null {
  if (!test.kept || test.result !== "pass" || marks.has(test.id) || automatedMarkOf(test)) {
    return null;
  }
  return `Kept from round ${test.kept.round} · ${test.kept.sha.slice(0, 7)}`;
}

/** The word on a test a person runs (issue #139, `by: "person"`): the automated run skips it. Null for another test. */
export function qaByWords(test: QaTest): string | null {
  return test.by === "person" ? "By hand" : null;
}

/** Whether the automated QA run has a test to drive (issue #139): any test a person does not run. */
export function qaRunnable(tests: readonly QaTest[]): boolean {
  return tests.some((test) => test.by !== "person");
}

/** The mark the automated QA run pre-fills for `test`; none for a test it did not run or could not run. */
export function automatedMarkOf(test: QaTest): QaMark | null {
  switch (test.automated?.verdict) {
    case "passed":
      return { verdict: "pass", note: "" };
    case "failed":
      return { verdict: "fail", note: test.automated.evidence };
    default:
      return null;
  }
}

/**
 * Where a QA card stands for the user's `marks` (test id to `{verdict, note}`): each test's mark, the test shown
 * open (`openId` when it names one, else the first unmarked one), the tallies (`tested` the passes and the fails: a
 * Not testable test is marked but not tested, issue #82), and whether Send may go: once every test is marked, or as
 * soon as one fails, since a FAIL goes back to the worker at once; never while a Not testable test has no reason.
 */
export function qaProgress(tests: readonly QaTest[], marks: ReadonlyMap<string, QaMark>, openId: string | null = null) {
  const rows = tests.map((test) => ({ test, mark: qaMarkOf(test, marks) }));
  const count = (verdict: QaMarkVerdict) => rows.filter(({ mark }) => mark?.verdict === verdict).length;
  const [passed, failed, untestable] = [count("pass"), count("fail"), count("untestable")];
  const open = rows.find(({ test }) => test.id === openId) ?? rows.find(({ mark }) => !mark) ?? null;
  const reasonsGiven = !rows.some(({ mark }) => lacksReason(mark));
  return {
    rows,
    openId: open?.test.id ?? null,
    passed,
    failed,
    untestable,
    tested: passed + failed,
    canSend: reasonsGiven && (failed > 0 || passed + untestable === tests.length),
  };
}

/**
 * The test a QA card opens once the user folds the open one, by its Pass or by Next on its Fail: the first test still
 * unmarked, else none, and Send results is next. A FAIL folds with or without a note: Send takes a bare one too, which
 * `qaAnswer` writes `FAIL: no note`, a note `qa_lines` in engine/src/domain/relay.rs reads.
 */
export function qaNextOpen(tests: readonly QaTest[], marks: ReadonlyMap<string, QaMark>): string | null {
  return qaProgress(tests, marks).openId;
}

/**
 * The answer a QA card sends: one line per marked test, in the plan's order: `QA1 PASS` (`QA1 PASS: <note>` with a
 * note), `QA2 FAIL: <note>` or `QA3 NOT TESTABLE: <reason>` (issue #82), the lines `qa_lines` in
 * engine/src/domain/relay.rs reads.
 */
export function qaAnswer(tests: readonly QaTest[], marks: ReadonlyMap<string, QaMark>): string {
  return qaProgress(tests, marks)
    .rows.flatMap(({ test, mark }) => (mark === null ? [] : [qaLine(test.id, mark)]))
    .join("\n");
}

/** One test's line of a QA answer. */
function qaLine(id: string, { verdict, note }: QaMark): string {
  const text = note.trim();
  switch (verdict) {
    case "pass":
      return text ? `${id} PASS: ${text}` : `${id} PASS`;
    case "fail":
      return `${id} FAIL: ${text || "no note"}`;
    case "untestable":
      return `${id} NOT TESTABLE: ${text}`;
  }
}

/**
 * The marks an answered QA card's `answer` holds: `qaAnswer`'s inverse. A `<id> PASS` (or `<id> PASS: <note>`),
 * `<id> FAIL: <note>` or `<id> NOT TESTABLE: <reason>` line marks the plan's test of that id; a line of no such form
 * right after a line with a note is the rest of its note (a note's line break, as `qa_lines` in
 * engine/src/domain/relay.rs reads it). A line naming a test the plan does not have, and any other line, is ignored;
 * a test the answer names no line for has no mark (no earlier round's result).
 */
export function qaMarksOf(tests: readonly QaTest[], answer: string): Map<string, QaMark> {
  const ids = new Set(tests.map(({ id }) => id));
  const marks = new Map<string, QaMark>();
  // The test whose note the next unread line goes on, as `qa_lines` reads it.
  let noted: string | null = null;
  for (const line of answer.split("\n").map((text) => text.trim())) {
    if (!line) {
      continue;
    }
    const result = /^(QA\d+) (?:PASS(?::(.*))?|FAIL:(.*)|NOT TESTABLE:(.*))$/.exec(line);
    if (result) {
      const [, id = "", passNote, failNote, reason] = result;
      const verdict: QaMarkVerdict = failNote !== undefined ? "fail" : reason !== undefined ? "untestable" : "pass";
      const note = (passNote ?? failNote ?? reason ?? "").trim();
      noted = ids.has(id) && (verdict !== "pass" || note) ? id : null;
      if (ids.has(id)) {
        marks.set(id, { verdict, note });
      }
    } else if (noted !== null) {
      const mark = marks.get(noted);
      if (mark) {
        marks.set(noted, { ...mark, note: mark.note ? `${mark.note}\n${line}` : line });
      }
    }
  }
  return marks;
}
