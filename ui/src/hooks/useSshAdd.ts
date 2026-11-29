import { useId, useReducer, useRef, useState } from "react";
import { errorText, replyError, type Send } from "../components/send";
import { aliasOf, NO_SETTINGS, NO_SSH_ADD, refusedTest, sshAddAfter, testAnswerOf, type SshAdd } from "../model/machines";
import type { HostTestResult } from "../protocol/generated/HostTestResult";

export type SshAddStep = {
  /** The Hosts section shows its second step, Add SSH machine. */
  open: boolean;
  /** The field's text, the tests in flight and the answer that can open Add (`SshAdd`). */
  add: SshAdd;
  /** Opens the step. */
  show(): void;
  /** Back on the phone: the step shuts and keeps what it holds, a test in flight too, for the next open. */
  hide(): void;
  /** Cancel: the step shuts, and its alias, tests and answer go (a late answer counts for nothing). */
  cancel(): void;
  edit(text: string): void;
  /**
   * Tests the field's alias (`host.test`); nothing while it is empty, already testing, or being added. `alias` is the
   * text an `edit` of the same press put in the field (the first launch's Test and add), which this render does not show yet.
   */
  test(alias?: string): Promise<void>;
  /**
   * Adds the field's alias through `apply`, the section's `hosts.set`, which shows its own refusal.
   * Once the engine takes it the step shuts. Resolves whether it went through.
   */
  addHost(apply: (alias: string) => Promise<boolean>): Promise<boolean>;
};

/**
 * Hosts' second step, Add SSH machine (spec §4.7): the alias, its tests and their answer. Page-level
 * state, held by the HUD beside the pairing, so a typed alias and a test that can take minutes (a
 * first upload) outlive a switch to another section of Settings; `active` is Settings' open, and
 * the step and what it held go when it closes. A refused test goes to the HUD's notice too.
 */
export function useSshAdd({ send, onNotice, active }: { send: Send; onNotice(text: string | null): void; active: boolean }): SshAddStep {
  const reqPrefix = useId();
  // Never reset: a run number is never reused, so an answer from before a Cancel matches no later test.
  const runs = useRef(0);
  const [add, dispatch] = useReducer(sshAddAfter, NO_SSH_ADD);
  const [open, setOpen] = useState(false);
  const [wasActive, setWasActive] = useState(active);
  if (active !== wasActive) {
    setWasActive(active);
    if (!active) {
      setOpen(false);
      dispatch({ kind: "cancelled" });
    }
  }

  async function test(alias = aliasOf(add)): Promise<void> {
    if (alias === "" || add.testing.includes(alias) || add.adding) {
      return;
    }
    runs.current += 1;
    const run = runs.current;
    dispatch({ kind: "test-started", run });
    const refusal = (reasons: string[]) => {
      onNotice(`Test of ${alias} not sent: ${reasons.join("; ")}`);
      return refusedTest(reasons);
    };
    const answer = await send({ type: "host.test", req: `${reqPrefix}-test-${run}`, kind: { type: "ssh", alias }, settings: NO_SETTINGS }).then(
      (reply) => (reply.ok ? testAnswerOf(reply.result as HostTestResult) : refusal(replyError(reply).split("\n"))),
      (error: unknown) => refusal([errorText(error)]),
    );
    dispatch({ kind: "test-answered", run, alias, answer });
  }

  async function addHost(apply: (alias: string) => Promise<boolean>): Promise<boolean> {
    if (add.adding) {
      return false;
    }
    dispatch({ kind: "add-started" });
    const went = await apply(aliasOf(add));
    dispatch({ kind: went ? "added" : "add-refused" });
    if (went) {
      setOpen(false);
    }
    return went;
  }

  return {
    open,
    add,
    show: () => setOpen(true),
    hide: () => setOpen(false),
    cancel: () => {
      setOpen(false);
      dispatch({ kind: "cancelled" });
    },
    edit: (text) => dispatch({ kind: "edited", text }),
    test,
    addHost,
  };
}
