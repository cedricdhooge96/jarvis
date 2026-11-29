import { useEffect, useState } from "react";
import type { ToolActions } from "../hooks/useToolActions";
import { IN_THE_BROWSER, ON_THE_DESKTOP, type ToolRowView } from "../model/toolRows";
import type { Tool } from "../protocol/generated/Tool";
import { copyText } from "./clipboard";
import { errorText } from "./send";
import { Button } from "./ui/Button";
import { Label } from "./ui/Label";
import { OneTimeCode } from "./ui/OneTimeCode";
import { Pane } from "./ui/Pane";
import { TextField } from "./ui/TextField";
import { ToolLine, type ToolLineTone } from "./ui/ToolLine";

/** How long "Copied" shows before the button reads Copy again. */
const COPIED_FOR_MS = 2000;

/** The model's tone as the row draws it: another GitHub account is red, as a failure (board 0.1: red means stuck). */
const LINE_TONES: Readonly<Record<ToolRowView["tone"], ToolLineTone>> = { found: "found", needs: "needs", running: "running", failed: "failed", other: "failed", off: "off" };

/** "Copy" that says "Copied" a moment, or why it could not. */
function useCopy(): { copied: string | null; failed: string | null; copy(what: string, text: string): void } {
  const [copied, setCopied] = useState<string | null>(null);
  const [failed, setFailed] = useState<string | null>(null);
  useEffect(() => {
    if (copied === null) {
      return;
    }
    const timer = setTimeout(() => setCopied(null), COPIED_FOR_MS);
    return () => clearTimeout(timer);
  }, [copied]);
  return {
    copied,
    failed,
    copy(what, text) {
      copyText(text).then(
        () => {
          setFailed(null);
          setCopied(what);
        },
        (error: unknown) => setFailed(`Not copied: ${errorText(error)}`),
      );
    },
  };
}

export type ToolRowProps = {
  /** The machine's name: every press names it. */
  machine: string;
  row: ToolRowView;
  /** The presses; null: a row to read only (no machine of the desktop's, or a test of the look). */
  actions: ToolActions | null;
};

/**
 * One tool row of a machine card (boards 3.3, 3.9): the mark, the name, what it is now and its one button (Install,
 * Sign in, Try again: `data-action=tool-button`), Cancel while it runs, Copy the command beside Install; then its
 * detail: the install's tail, a failed one's last lines and its command, GitHub's one-time code with Copy and Open
 * GitHub, Claude Code's sign-in page line with its Open button and the field for the code that page shows, or git's
 * command. A code the user typed
 * is sent once and the field is cleared: it is never shown back.
 */
export function ToolRow({ machine, row, actions }: ToolRowProps) {
  const { tool, detail } = row;
  const copying = useCopy();
  const [typed, setTyped] = useState("");
  const busy = actions !== null && row.tool !== "git" && actions.busy(machine, row.tool);
  const problem = actions !== null && row.tool !== "git" ? actions.problem(machine, row.tool) : null;
  const own = (run: (actions: ToolActions, tool: Tool) => void) => () => {
    if (actions !== null && tool !== "git" && !busy) {
      run(actions, tool);
    }
  };
  const copyButton = (what: string, text: string, label: string) => (
    <Button data-action={`copy-${what}`} onClick={() => copying.copy(what, text)}>
      {copying.copied === what ? "Copied" : label}
    </Button>
  );

  async function sendCode() {
    const code = typed.trim();
    if (code === "" || actions === null || tool === "git") {
      return;
    }
    // Cleared before the answer: the code is sent once and never shown again.
    setTyped("");
    await actions.code(machine, tool, code);
  }

  const buttons = (
    <>
      {row.button === null ? null : (
        <Button variant="attention-primary" data-action="tool-button" aria-disabled={busy || undefined} onClick={own((acts, which) => acts.act(machine, which, row.button!.kind))}>
          {row.button.label}
        </Button>
      )}
      {row.copy === null ? null : copyButton("command", row.copy, "Copy the command")}
      {row.cancel ? (
        <Button variant="dim" data-action="tool-cancel" aria-disabled={busy || undefined} onClick={own((acts, which) => acts.cancel(machine, which))}>
          Cancel
        </Button>
      ) : null}
    </>
  );
  const hasButtons = row.button !== null || row.copy !== null || row.cancel;

  return (
    <ToolLine tone={LINE_TONES[row.tone]} name={row.name} state={row.state} actions={hasButtons ? buttons : undefined} data-tool={tool} data-state={row.tone}>
      {detail.kind === "tail" && (detail.lines.length > 0 || detail.command !== null) ? (
        <ToolLine.Detail face="mono" data-part="tool-tail">
          {detail.lines.join("\n")}
          {detail.command === null ? null : `${detail.lines.length > 0 ? "\n" : ""}$ ${detail.command}`}
        </ToolLine.Detail>
      ) : null}
      {detail.kind === "tail" && detail.command !== null ? <ToolLine.End>{copyButton("command", detail.command, "Copy the command")}</ToolLine.End> : null}
      {detail.kind === "command" ? (
        <ToolLine.Detail face="row" data-part="tool-command">
          <ToolLine.Command>{`$ ${detail.command}`}</ToolLine.Command>
          <ToolLine.End>{copyButton("command", detail.command, "Copy the command")}</ToolLine.End>
        </ToolLine.Detail>
      ) : null}
      {detail.kind === "code" ? (
        <ToolLine.Detail face="row" data-part="tool-sign-in">
          <Label>One-time code</Label>
          <OneTimeCode size="row" data-part="tool-code">
            {detail.code}
          </OneTimeCode>
          <ToolLine.End>
            {copyButton("code", detail.code, "Copy")}
            {detail.url === null ? null : (
              <Button data-action="open-sign-in" onClick={() => actions?.open(machine, detail.tool, detail.url!)}>
                {tool === "gh" ? "Open GitHub" : "Open the sign-in page"}
              </Button>
            )}
          </ToolLine.End>
        </ToolLine.Detail>
      ) : null}
      {detail.kind === "codeField" && detail.url !== null ? (
        <ToolLine.Detail face="row" data-part="tool-sign-in">
          <span>{IN_THE_BROWSER}</span>
          <ToolLine.End>
            <Button data-action="open-sign-in" onClick={() => actions?.open(machine, detail.tool, detail.url!)}>
              Open the sign-in page
            </Button>
          </ToolLine.End>
        </ToolLine.Detail>
      ) : null}
      {detail.kind === "codeField" ? (
        <ToolLine.Detail face="field" data-part="tool-code-field">
          <ToolLine.Grow>
            <TextField
              look="code"
              label="The code your browser shows"
              autoComplete="off"
              spellCheck={false}
              value={typed}
              data-field="sign-in-code"
              onChange={(event) => setTyped(event.currentTarget.value)}
              onKeyDown={(event) => {
                if (event.key === "Enter") {
                  event.preventDefault();
                  void sendCode();
                }
              }}
            />
          </ToolLine.Grow>
          <Button variant="primary" data-action="send-code" aria-disabled={busy || undefined} onClick={() => void sendCode()}>
            Send
          </Button>
        </ToolLine.Detail>
      ) : null}
      {detail.kind === "desktop" ? (
        <Pane.Note tone="muted" data-part="tool-on-the-desktop">
          {ON_THE_DESKTOP}
        </Pane.Note>
      ) : null}
      {problem === null && copying.failed === null ? null : (
        <Pane.Note tone="danger" data-part="tool-problem">
          {problem ?? copying.failed}
        </Pane.Note>
      )}
    </ToolLine>
  );
}
