import { useId, useRef, useState } from "react";
import { errorText, replyError, type Send } from "../components/send";
import type { Request } from "../protocol/generated/Request";
import type { Tool } from "../protocol/generated/Tool";
import type { ToolActionKind } from "../protocol/generated/ToolActionKind";
import { refusalText, type ShellApi } from "../transport/shell";
import { useSendLock } from "./useSendLock";

/** What the tool rows of the machine cards do (user-flow P5, D6, D7): every press acts at once (spec S2), from the desktop only. */
export type ToolActions = {
  /** Install or Sign in (or Try again of either) of `tool` on `machine`. */
  act(machine: string, tool: Tool, kind: ToolActionKind): void;
  cancel(machine: string, tool: Tool): void;
  /**
   * Sends the code the user pasted (`tool.code`, `SignInCode` on the wire). Resolves whether the engine took it. The code
   * is never kept, logged or put in a notice here.
   */
  code(machine: string, tool: Tool, code: string): Promise<boolean>;
  /** Opens a sign-in's address in the desktop's browser (the shell's opener, P5-R13). */
  open(machine: string, tool: Tool, url: string): void;
  /** Whether a press of the row is on its way: its buttons are pressed and a second press sends nothing. */
  busy(machine: string, tool: Tool): boolean;
  /** Why the row's last press did nothing (the engine's refusal, or the opener's): shown on the row. */
  problem(machine: string, tool: Tool): string | null;
};

const keyOf = (machine: string, tool: Tool) => `${machine}\u0000${tool}`;

/**
 * The tool rows' presses. A sign-in's address opens only on the user's own press (Open GitHub, Open the sign-in page:
 * P5-C9), through the shell's sign-in seam (`ShellApi.openSignIn`), never by itself and never through the general
 * link opener. `shell` null (a remote tab): nothing opens, and the rows offer no press.
 */
export function useToolActions({ send, shell, onNotice }: { send: Send; shell: ShellApi | null; onNotice(text: string | null): void }): ToolActions {
  const reqPrefix = useId();
  const sends = useRef(0);
  const lock = useSendLock();
  const [problems, setProblems] = useState<ReadonlyMap<string, string>>(() => new Map());

  function said(key: string, problem: string | null) {
    setProblems((was) => {
      const next = new Map(was);
      if (problem === null) {
        next.delete(key);
      } else {
        next.set(key, problem);
      }
      return next;
    });
  }

  /** Sends `build`'s request for the row `key`; resolves whether the engine took it, the refusal said on the row and in the notice. */
  async function request(key: string, what: string, build: (req: string) => Request): Promise<boolean> {
    if (!lock.start(key)) {
      return false;
    }
    sends.current += 1;
    let refused: string | null;
    try {
      const reply = await send(build(`${reqPrefix}-${sends.current}`));
      refused = reply.ok ? null : replyError(reply);
    } catch (error) {
      refused = errorText(error);
    } finally {
      lock.finish(key);
    }
    said(key, refused);
    onNotice(refused === null ? null : `${what} not sent: ${refused}`);
    return refused === null;
  }

  function open(machine: string, tool: Tool, url: string) {
    const key = keyOf(machine, tool);
    if (shell === null) {
      return;
    }
    shell.openSignIn(url).then(
      () => said(key, null),
      (error: unknown) => said(key, `The sign-in page did not open: ${refusalText(error)}`),
    );
  }

  return {
    act(machine, tool, kind) {
      const type = kind === "install" ? "tool.install" : "tool.signIn";
      void request(keyOf(machine, tool), kind === "install" ? "Install" : "Sign in", (req) => ({ type, req, host: machine, tool }));
    },
    cancel(machine, tool) {
      void request(keyOf(machine, tool), "Cancel", (req) => ({ type: "tool.cancel", req, host: machine, tool }));
    },
    code(machine, tool, code) {
      return request(keyOf(machine, tool), "The code", (req) => ({ type: "tool.code", req, host: machine, tool, code }));
    },
    open,
    busy: (machine, tool) => lock.has(keyOf(machine, tool)),
    problem: (machine, tool) => problems.get(keyOf(machine, tool)) ?? null,
  };
}
