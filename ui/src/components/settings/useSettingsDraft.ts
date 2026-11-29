import { useId, useRef, useState } from "react";
import { appliedHeading, applySteps, inverse, refusedHeading, settled, stagedHeading, stopLines, undoneHeading, type ApplyStep } from "../../model/settings/apply";
import { changesOf, choose, EMPTY_DRAFT, type Change, type Draft } from "../../model/settings/draft";
import { unsendable } from "../../model/settings/rows";
import { descriptorOf, type Setting, type SettingKey, type SettingValue } from "../../model/settings/settings";
import type { SettingsView } from "../../model/settings/view";
import type { Request } from "../../protocol/generated/Request";
import { trySend, writeDoc, type Send, type SendOutcome } from "../send";
import { withPromptsRead } from "./prompts";
import type { PromptFill } from "../../model/settings/flows";
import type { InboxDoc } from "../../protocol/generated/InboxDoc";

/** The reason of a key that did not move when the snapshot keeps no note for it. */
export const NOT_TAKEN = "the engine did not take this change";

/** What the bar shows: staged changes, the last Apply's (with Undo), an Undo's result, a stopped Apply; null with nothing to show. */
export type DraftMode = "staged" | "applied" | "undone" | "failed" | null;

export type SettingsDraft = {
  draft: Draft;
  /** The newest draft, written at once: what a flush staged just now, before React renders it (an Apply or the close ask right after). */
  latest(): Draft;
  /** Stages the user's choice of `value` for `setting` (`choose`); the live value back removes the change. Ends an applied bar. */
  stage(setting: Setting, value: SettingValue): void;
  /** Drops each staged key `gone` names (a deleted flow's values), which no longer apply. */
  drop(gone: (key: SettingKey) => boolean): void;
  /** The bar's changes: the staged ones, or the last Apply's or Undo's while `applied` or `undone`. */
  changes: readonly Change[];
  mode: DraftMode;
  /** The bar's heading in its mode ("2 changes not applied", "The engine refused 1 of 2"). */
  heading: string;
  /** Why the Apply stopped (`failed`: what went through, then what did not), or what the Undo kept and what it put back of another device's (`undone`); else none. */
  notes: readonly string[];
  /** An Apply or an Undo waits for the engine. */
  busy: boolean;
  /** Sends the draft, step by step; resolves whether every change went through. */
  apply(): Promise<boolean>;
  /** Drops the draft and any bar; an Apply that waits is let go, its late reply ignored. */
  discard(): void;
  /**
   * Settings closed with nobody's yes (Ruling SP-11): the draft and a stopped Apply's bar stay for
   * the next open; the last Apply's bar and its Undo go. An Apply that waits runs to its end (its
   * settle still drops what landed), and shows no applied bar: Undo lasts until the dialog closes.
   */
  keep(): void;
  /** Applies what the last Apply replaced, through the same run. */
  undo(): Promise<void>;
  /** The last Apply has something Undo can send back. */
  undoable: boolean;
  /** The bar only reports (`applied`, `undone`) and no run waits: Dismiss may hide it. A staged or failed bar holds changes, which only Apply or Discard end. */
  dismissable: boolean;
  /** Hides the applied or undone bar, and its Undo with it; the applied change stays as it is (it is no Undo), and nothing is sent. Nothing while not `dismissable`. Whether it hid the bar. */
  dismiss(): boolean;
};

/**
 * The last Apply that went through: its changes, the entries the engine took and the view before
 * it; an Undo's (`undone`) also what it kept, each with its line, and the values it put back over
 * or from another device (`inverse`'s `elsewhere`), which are no kept change. An Undo is not undone in turn.
 */
type Applied = {
  changes: readonly Change[];
  taken: Draft;
  before: SettingsView;
  undone: { kept: readonly string[]; elsewhere: readonly string[] } | null;
};

/** A stopped Apply's bar: its heading and its lines. */
type Failure = { heading: string; lines: readonly string[] };

/** `draft` without each of `keys` whose entry is still the one `from` held: a value staged again since stays. */
function without(draft: Draft, keys: Iterable<SettingKey>, from: Draft): Draft {
  const next = new Map(draft);
  for (const key of keys) {
    if (next.get(key) === from.get(key)) {
      next.delete(key);
    }
  }
  return next;
}

/** The bar's changes while it shows none. */
const NO_CHANGES: readonly Change[] = [];

/** A key's setting's label, for a reason that names it. */
const labelOf = (key: SettingKey) => descriptorOf(key)?.label ?? key;

/**
 * Settings' staged changes and their Apply (spec §5): the draft, the bar's mode, and the run that
 * sends `applySteps`' requests one by one. After each `ok` reply the step settles on the newest
 * snapshot (`readView`, Ruling SP-1): the keys whose live value now holds the staged one leave the
 * draft; one that did not move stops the run with the taken doc's note. A reply that is not ok, or a
 * send that throws, stops it with its message. The store resends a request once after an engine
 * restart; this hook never does. Discard, and every close the user confirmed, let a waiting run
 * go: its late reply changes nothing (Ruling SP-10); a close nobody confirmed keeps the draft and
 * lets the run end (`keep`, Ruling SP-11). After an Apply the bar offers Undo until the next staged edit,
 * the dialog's close or a Dismiss (the user's look), which hides it and leaves the change applied; a
 * staged change always wins the bar, one staged while an Apply waited too.
 */
export function useSettingsDraft({
  open,
  view,
  readView,
  send,
  now,
}: {
  /** Settings shows: the bar's changes are derived only then (a closed dialog keeps its draft, unread). */
  open: boolean;
  view: SettingsView;
  readView(): SettingsView;
  send: Send;
  now(): number;
}): SettingsDraft {
  const [draft, setDraftState] = useState<Draft>(EMPTY_DRAFT);
  // The newest draft, written at once, so an Apply right after a flush of typed text sends that text.
  const newest = useRef<Draft>(EMPTY_DRAFT);
  function setDraft(next: Draft | ((current: Draft) => Draft)) {
    newest.current = typeof next === "function" ? next(newest.current) : next;
    setDraftState(newest.current);
  }
  const [applied, setApplied] = useState<Applied | null>(null);
  const [failure, setFailure] = useState<Failure | null>(null);
  const [busy, setBusy] = useState(false);
  // The run that may still touch the state: a newer run, Discard and a close move it on.
  const run = useRef(0);
  // A run is under way: a second Apply or Undo in the same tick, before `busy` renders, starts none.
  const inFlight = useRef(false);
  // The keys the user staged since the run's press: a failed run puts none of them back.
  const touched = useRef(new Set<SettingKey>());
  // Settings closed under the run that waits (`keep`): its result shows no applied bar.
  const barDropped = useRef(false);
  const reqPrefix = useId();
  const requests = useRef(0);

  /**
   * Sends one step. A doc whose layer holds full prompts reads them back first (the snapshot has no prompt text): one
   * that cannot be read stops the Apply, never a reset prompt (user-flow P4 Task 13). Any other step is sent at once.
   */
  function sendStep(step: ApplyStep): Promise<SendOutcome> {
    if (step.send.kind === "request") {
      requests.current += 1;
      return trySend(send, { ...step.send.request, req: `${reqPrefix}-apply-${requests.current}` } as Request);
    }
    const fills = step.send.prompts ?? [];
    return fills.length === 0 ? writeDoc(send, step.send.doc) : sendFilled(step.send.doc, fills);
  }

  async function sendFilled(doc: InboxDoc, fills: readonly PromptFill[]): Promise<SendOutcome> {
    const read = await withPromptsRead(send, doc, fills, () => {
      requests.current += 1;
      return `${reqPrefix}-prompt-${requests.current}`;
    });
    return read.ok ? writeDoc(send, read.doc) : { ok: false, by: "send", why: read.why };
  }

  /**
   * Sends `start` over `before`, the view at the press. Resolves the Apply that went through, or
   * null when it stopped (the remaining keys back in the draft, the bar failed) or was let go.
   */
  async function runDraft(start: Draft, before: SettingsView): Promise<Applied | null> {
    run.current += 1;
    const token = run.current;
    inFlight.current = true;
    touched.current = new Set();
    setBusy(true);
    setFailure(null);
    const changes = changesOf(before, start).filter((change) => !change.gone);
    const taken = new Map<SettingKey, { value: SettingValue; seen: SettingValue }>();
    const steps = applySteps(before, start, now());
    /**
     * Stops at step `at` (all of them when none was sent): its keys that did not move and those of
     * the steps after it stay staged (an Undo's come back into the draft), but not one the user
     * staged or put back since the press. The reason names what went through before it.
     */
    const stop = (at: number, why: string, { refused, held }: { refused: boolean; held?: readonly SettingKey[] } = { refused: true }) => {
      const left = steps.slice(at).flatMap((step) => step.keys.filter((key) => !taken.has(key) && !touched.current.has(key)));
      setDraft((current) => {
        const next = new Map(current);
        for (const key of left) {
          const entry = start.get(key);
          if (entry !== undefined && !next.has(key)) {
            next.set(key, entry);
          }
        }
        return next;
      });
      // What did not go through: the settings a draft that cannot be sent holds back, else the step's that did not move.
      const failed = (held ?? steps[at]?.keys.filter((key) => !taken.has(key)) ?? []).map(labelOf);
      const through = [...taken.keys()].map(labelOf);
      // "The engine refused" only what the engine answered: not a draft that cannot be sent, nor a send that threw.
      const sent = refused ? through.length + failed.length : 0;
      setApplied(null);
      setFailure({ heading: refusedHeading(failed.length, sent), lines: stopLines(through, failed, why) });
      setBusy(false);
      inFlight.current = false;
      return null;
    };

    const blocked = unsendable(before, start);
    if (blocked.length > 0) {
      return stop(0, blocked.map(({ label, why }) => `${label}: ${why}`).join("; "), { refused: false, held: blocked.map(({ key }) => key) });
    }
    for (const [at, step] of steps.entries()) {
      const outcome = await sendStep(step);
      if (run.current !== token) {
        return null;
      }
      if (!outcome.ok) {
        return stop(at, outcome.why, { refused: outcome.by === "engine" });
      }
      const { left, reason } = settled(readView(), step, start);
      for (const key of left) {
        taken.set(key, start.get(key)!);
      }
      setDraft((current) => without(current, left, start));
      if (left.length < step.keys.length) {
        return stop(at, reason ?? NOT_TAKEN);
      }
    }
    // Every step went through; a key whose setting went away was never sent, and goes too.
    setDraft((current) => without(current, start.keys(), start));
    setBusy(false);
    inFlight.current = false;
    return taken.size === 0 ? null : { changes, taken, before, undone: null };
  }

  function stage(setting: Setting, value: SettingValue) {
    touched.current.add(setting.key);
    setDraft((current) => choose(current, setting, value));
    setApplied(null);
    setFailure(null);
  }

  /** Drops each staged key `gone` names (a deleted flow's values): they no longer apply, and are never sent. */
  function drop(gone: (key: SettingKey) => boolean) {
    setDraft((current) => {
      const next = new Map([...current].filter(([key]) => !gone(key)));
      return next.size === current.size ? current : next;
    });
  }

  async function apply(): Promise<boolean> {
    if (inFlight.current || newest.current.size === 0) {
      return false;
    }
    barDropped.current = false;
    const done = await runDraft(newest.current, readView());
    if (done !== null && !barDropped.current) {
      setApplied(done);
    }
    return done !== null;
  }

  async function undo(): Promise<void> {
    if (inFlight.current || applied === null || applied.undone !== null || applied.taken.size === 0) {
      return;
    }
    const before = readView();
    const back = inverse(before, applied.taken, applied.before);
    const undone = { kept: back.cannot.map(({ line }) => line), elsewhere: back.elsewhere };
    if (back.draft.size === 0) {
      setApplied({ changes: [], taken: EMPTY_DRAFT, before, undone });
      return;
    }
    // A stopped Undo is a stopped Apply: its bar fails, with what it did not send back staged.
    barDropped.current = false;
    const done = await runDraft(back.draft, before);
    if (done !== null && !barDropped.current) {
      setApplied({ ...done, undone });
    }
  }

  function discard() {
    run.current += 1;
    inFlight.current = false;
    setDraft(EMPTY_DRAFT);
    setApplied(null);
    setFailure(null);
    setBusy(false);
  }

  function keep() {
    barDropped.current = true;
    setApplied(null);
  }

  // A staged change wins over the last Apply's bar: a value staged while an Apply waited keeps its Apply.
  const mode: DraftMode = draft.size > 0 ? (failure !== null ? "failed" : "staged") : applied === null ? null : applied.undone === null ? "applied" : "undone";
  const dismissable = (mode === "applied" || mode === "undone") && !busy;

  function dismiss(): boolean {
    if (dismissable) {
      setApplied(null);
    }
    return dismissable;
  }
  const changes = !open || mode === null ? NO_CHANGES : (mode === "applied" || mode === "undone") && applied !== null ? applied.changes : changesOf(view, draft);
  const kept = applied?.undone?.kept ?? [];
  const heading =
    mode === "failed" && failure !== null
      ? failure.heading
      : mode === "undone"
        ? undoneHeading(changes.length, kept.length)
        : mode === "applied"
          ? appliedHeading(changes.length)
          : stagedHeading(changes.length);
  return {
    draft,
    latest: () => newest.current,
    stage,
    drop,
    changes,
    mode,
    heading,
    notes: mode === "failed" && failure !== null ? failure.lines : mode === "undone" ? [...kept, ...(applied?.undone?.elsewhere ?? [])] : [],
    busy,
    apply,
    discard,
    keep,
    undo,
    undoable: mode === "applied" && applied !== null && applied.taken.size > 0,
    dismissable,
    dismiss,
  };
}
