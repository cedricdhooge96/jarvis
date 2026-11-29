/**
 * A machine's tool rows (user-flow P5, boards 3.3, 3.9, 0.1), pure: one row per tool, Claude Code, GitHub and git,
 * from the snapshot's facts of that machine: its probe, its sign-ins (`auth`), its live installs and sign-ins
 * (`actions`, D6), its GitHub account fit (`account`, D5) and the engine's copy-the-command text (`commands`).
 *
 * Board 0.1's state system: colour says who acts. A row that needs the user is gold with its button (Install, Sign
 * in); a running install or sign-in is cyan with motion; a failed one red, with its last lines and Try again; a found
 * tool a green ✓; a machine signed in to another GitHub account red, with no ✓ (Review Focus 2).
 *
 * The HUD decides no rule here (Ruling P5-C6): the engine refuses an action it may not take, says why a failed one
 * failed (`reason`), and judges the account (`account`). A row only offers a button where the user may press it:
 * on a ticked machine, on the desktop (a remote device may not change a machine, §10 rule 7). The pasted sign-in
 * code (`SignInCode`) is never part of a row. No DOM.
 */
import type { HostView } from "../protocol/generated/HostView";
import type { Tool } from "../protocol/generated/Tool";
import type { ToolAction } from "../protocol/generated/ToolAction";
import type { ToolActionKind } from "../protocol/generated/ToolActionKind";
import type { ToolCommand } from "../protocol/generated/ToolCommand";
import type { ToolInfo } from "../protocol/generated/ToolInfo";

/** A row's tool: the two Jarvis installs and signs in, and git, which the system's own command installs. */
export type RowTool = Tool | "git";


/** Who acts, as board 0.1 says it: found (green ✓), needs the user (gold !), Jarvis works (cyan), failed or the wrong account (red), nothing to do (muted –). */
export type ToolRowTone = "found" | "needs" | "running" | "failed" | "other" | "off";

/** What shows under a row: the output's tail, a one-time code, the sign-in page's line with the code field, or a command to copy. */
export type ToolDetail =
  | { kind: "none" }
  /** An install's or a sign-in's last lines (secrets dropped by the engine), then the command to copy, when there is one. */
  | { kind: "tail"; lines: readonly string[]; command: string | null }
  /** A sign-in's one-time code (GitHub's device code), with Copy and Open. */
  | { kind: "code"; tool: Tool; code: string; url: string | null }
  /**
   * A sign-in that waits for the code its page shows (`waitsForCode`, Claude Code's): the line, the Open button of
   * the page when the engine named it (`url`; the page opens only on the user's press, P5-C9, and `claude` opens no
   * tab itself, C1 part 3), and the field with its Send. The engine sends the address in the same fact (final review C1).
   */
  | { kind: "codeField"; tool: Tool; url: string | null }
  /** The system's command for a tool Jarvis does not install (git). */
  | { kind: "command"; command: string }
  /** A sign-in seen from a remote device, whose snapshot holds no code, address or output (P5-R34): it runs on the desktop. */
  | { kind: "desktop" };

/** The row's one button (the e2e harness's `tool-button`): Install, Sign in, or Try again of the failed action. */
export type ToolButton = { kind: ToolActionKind; label: "Install" | "Sign in" | "Try again" };

export type ToolRowView = {
  tool: RowTool;
  /** The tool's name, with its short version once found: "Claude Code 2.1.316", "GitHub 2.98.0", "git 2.47.1". */
  name: string;
  /** What it is now, in a few words: "signed in as @you", "not installed", "installing…", "install failed: …". */
  state: string;
  tone: ToolRowTone;
  button: ToolButton | null;
  /** A running action takes Cancel. */
  cancel: boolean;
  /** Copy the command beside Install, on a row whose tool is missing (board 3.3, example 1). */
  copy: string | null;
  detail: ToolDetail;
};

/**
 * Board 3.3's line under a sign-in that waits for the code its page shows. The page opens only on the user's press
 * (P5-C9), so the board's "Your browser is open" waits for that press.
 */
export const IN_THE_BROWSER = "Open the sign-in page and sign in. Then paste the code the page shows.";

/** A sign-in's line where it cannot be answered (P5-R34): a remote device gets no code and no address. */
export const ON_THE_DESKTOP = "Sign-in runs on the desktop.";

/** A missing git's line when the engine gives no command to copy. */
const GIT_BY_HAND = "not installed: install git with your system's installer";

const NAMES: Readonly<Record<RowTool, string>> = { claude: "Claude Code", gh: "GitHub", git: "git" };

/** The first dotted number of a version line ("2.1.316 (Claude Code)" → "2.1.316"), else the line. */
function shortVersion(version: string | null): string {
  return version?.match(/\d+(\.\d+)+/)?.[0] ?? version ?? "";
}

function nameOf(tool: RowTool, info: ToolInfo | null): string {
  const version = info === null ? "" : shortVersion(info.version);
  return version === "" ? NAMES[tool] : `${NAMES[tool]} ${version}`;
}

/** The newest action of `tool` the snapshot lists; a `done` one says nothing more than the probe after it. */
function liveAction(actions: readonly ToolAction[], tool: Tool): ToolAction | null {
  const last = actions.findLast((action) => action.tool === tool);
  return last === undefined || last.state.kind === "done" ? null : last;
}

function commandOf(commands: readonly ToolCommand[], tool: RowTool, kind: ToolActionKind): string | null {
  return commands.find((each) => each.tool === tool && each.kind === kind)?.command ?? null;
}

const RUNNING_WORDS: Readonly<Record<ToolActionKind, string>> = { install: "installing…", signIn: "signing in…" };
const FAILED_WORDS: Readonly<Record<ToolActionKind, string>> = { install: "install failed", signIn: "sign-in failed" };

/** The row of a running, waiting or failed action. */
function actionRow(tool: Tool, info: ToolInfo | null, action: ToolAction, act: boolean, commands: readonly ToolCommand[]): ToolRowView {
  const base = { tool, name: nameOf(tool, info), copy: null };
  switch (action.state.kind) {
    case "failed":
      return {
        ...base,
        state: `${FAILED_WORDS[action.kind]}: ${action.state.reason}`,
        tone: "failed",
        button: act ? { kind: action.kind, label: "Try again" } : null,
        cancel: false,
        detail: { kind: "tail", lines: action.tail, command: commandOf(commands, tool, action.kind) },
      };
    case "waitsForCode":
      return { ...base, state: "waits for the code", tone: "running", button: null, cancel: act, detail: act ? { kind: "codeField", tool, url: action.url } : { kind: "desktop" } };
    default: {
      // A machine nobody may act on holds no live action but on a remote device (an untick stops it): its sign-in is the desktop's.
      if (!act && action.kind === "signIn") {
        return { ...base, state: RUNNING_WORDS.signIn, tone: "running", button: null, cancel: false, detail: { kind: "desktop" } };
      }
      // Running: GitHub's sign-in shows its one-time code; else the output's tail. A Claude Code sign-in that runs on
      // after the paste keeps its address on the wire, but its page has nothing more to give: no Open button.
      const detail: ToolDetail =
        action.kind === "signIn" && act && action.code !== null
          ? { kind: "code", tool, code: action.code, url: action.url }
          : action.tail.length > 0
            ? { kind: "tail", lines: action.tail, command: null }
            : { kind: "none" };
      return { ...base, state: RUNNING_WORDS[action.kind], tone: "running", button: null, cancel: act, detail };
    }
  }
}

/** A tool's row from the probe and the sign-ins, when no action says more. */
function factRow(view: HostView, tool: Tool, info: ToolInfo | null, act: boolean, commands: readonly ToolCommand[]): ToolRowView {
  const base = { tool, name: nameOf(tool, info), cancel: false, detail: { kind: "none" } as const };
  if (info === null) {
    // Board 3.1 draws an unticked machine's missing tool muted, "not found": nothing is installed there.
    return act
      ? { ...base, state: "not installed", tone: "needs", button: { kind: "install", label: "Install" }, copy: commandOf(commands, tool, "install") }
      : { ...base, state: "not found", tone: "off", button: null, copy: null };
  }
  if (view.auth === null) {
    // Found; its sign-in not read yet.
    return { ...base, state: "", tone: "found", button: null, copy: null };
  }
  if (tool === "gh" && view.account.kind === "other") {
    // D5: the workspace has one GitHub account; the engine says this machine's is another.
    return { ...base, state: `signed in as @${view.account.login}; Jarvis uses @${view.account.workspace}`, tone: "other", button: null, copy: null };
  }
  const signedIn = tool === "claude" ? view.auth.claude.loggedIn : view.auth.gh.loggedIn;
  if (!signedIn) {
    return { ...base, state: "not signed in", tone: act ? "needs" : "off", button: act ? { kind: "signIn", label: "Sign in" } : null, copy: null };
  }
  // The claude account is read from the wire's field only, as it comes (C1 names it); GitHub's is a login.
  const as = tool === "claude" ? view.auth.claude.account : view.auth.gh.login === null ? null : `@${view.auth.gh.login}`;
  return { ...base, state: as === null ? "signed in" : `signed in as ${as}`, tone: "found", button: null, copy: null };
}

function gitRow(info: ToolInfo | null, act: boolean, commands: readonly ToolCommand[]): ToolRowView {
  const base = { tool: "git" as const, name: nameOf("git", info), button: null, cancel: false, copy: null };
  if (info !== null) {
    return { ...base, state: "", tone: "found", detail: { kind: "none" } };
  }
  // Jarvis does not install git (it needs the system's installer): its command to copy, and no Install. With no
  // command from the engine the row says what to do in plain words, and nothing is gold with nothing to press.
  const command = act ? commandOf(commands, "git", "install") : null;
  if (command === null) {
    return { ...base, state: act ? GIT_BY_HAND : "not found", tone: "off", detail: { kind: "none" } };
  }
  return { ...base, state: "not installed", tone: "needs", detail: { kind: "command", command } };
}

/**
 * The machine's three rows, null before its first probe. `act`: the user may act on it here (the machine's card is
 * ticked, and this is the desktop); else no row has a button, a code field or a command to copy.
 */
export function toolRows(view: HostView, act: boolean): ToolRowView[] | null {
  const { probe } = view;
  if (probe === null) {
    return null;
  }
  const commands = view.commands ?? [];
  const row = (tool: Tool, info: ToolInfo | null) => {
    const action = liveAction(view.actions, tool);
    return action === null ? factRow(view, tool, info, act, commands) : actionRow(tool, info, action, act, commands);
  };
  return [row("claude", probe.claude), row("gh", probe.gh), gitRow(probe.git, act, commands)];
}

/** D16 (board 3.3): the gold line of a machine whose interactive shell sets an API key. The probe says whether, never the value. */
export const API_KEY_LINE = "An API key is set in your shell. Agent use will be billed to that key, not to your plan.";

/** Whether a ticked machine's tool rows ask the user to act (a gold row) or show another GitHub account (a red one): board 3.9's NEEDS YOU. */
export function toolsNeedYou(view: HostView): boolean {
  return view.settings.agents && (toolRows(view, true) ?? []).some((row) => row.tone === "needs" || row.tone === "other");
}

/** Whether the machine's card shows the API key line. */
export function apiKeySet(view: HostView): boolean {
  return view.probe?.apiKey === true;
}
