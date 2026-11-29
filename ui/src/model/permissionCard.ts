/*
 * The permission card's words (user-flow spec §5.5 PERMISSION, board 5.10, Decisions D6 and D12): what the title says of
 * the tool, the rule of the Always field and the pane under the card. The engine owns the card's content
 * (`domain::held_call`); this file reads it for the HUD. The Always field's rule is the engine's `always_entry`: the
 * typed text is the held command (exact) or the command cut at a word boundary (a prefix, which may hold no command
 * runner or interpreter word, Ruling R7), so the HUD refuses at once what the engine would refuse, and nothing wider
 * than the field is ever added (D6). The pane counts only the entries that grant (`grants`).
 */
import type { RepoView } from "../protocol/generated/RepoView";
import { entryChip, entryText, grants, textRefusal } from "./allowList";
import type { SetupChip } from "./setupCard";
import { homeShort } from "./folder";

/** What Allow says on a card whose call has no rule (D12): the agent runs in safe auto until its next step. */
export const SAFE_AUTO_LINE = "Allow lets this agent run in safe auto until its next step.";

/** The Always field's label (board P2-B, option B). */
export const ALWAYS_LABEL = "Always allow commands that start with";

/** The line under the field: what a cut does and does not do. */
export const ALWAYS_NOTE = "Cut words from the end for a wider rule. No wildcards. The agent runs this call now.";

/** Why a text is refused. */
export const ALWAYS_REFUSED = "Keep the start of the command. Stop at the end of a word.";
export const ALWAYS_EMPTY = "Keep at least one word of the command.";
export const ALWAYS_RUNNER = "This cut keeps a command runner or an interpreter (bash, env, sudo, node, npx…): it would allow any command. Keep the whole command.";

/**
 * A path as the title shows it: inside `cwd` (the folder the agent works in), relative to it; else whole, its home as
 * "~". The engine sends the bare target (Ruling R11): an absolute path, a URL, or nothing.
 */
function pathOf(path: string, cwd: string | null): string {
  const root = cwd?.replace(/\/+$/, "") ?? "";
  const inside = root !== "" && path.startsWith(`${root}/`) ? path.slice(root.length + 1) : "";
  return inside !== "" ? inside : homeShort(path);
}

/** The host of a fetch: the URL's host, or the target itself when it is no URL. */
function hostOf(target: string): string {
  try {
    return new URL(target).host || target;
  } catch {
    return target;
  }
}

/**
 * The card's title: "gh-15 asks to run a command", "… to edit <path>", "… to read <path>", "… to fetch <host>", "… to
 * search the web"; any other tool "… to use <tool>". `target` is the card's `command`, the bare target of the call
 * (Ruling R11); a path in `cwd` reads relative to it, any other with its home as "~".
 */
export function permissionTitle(agent: string | null, tool: string, target: string, cwd: string | null): string {
  const who = agent ?? "A worker";
  switch (tool) {
    case "Bash":
      return `${who} asks to run a command`;
    case "Edit":
    case "Write":
    case "MultiEdit":
    case "NotebookEdit":
      return `${who} asks to edit ${pathOf(target.trim(), cwd)}`;
    case "Read":
      return `${who} asks to read ${pathOf(target.trim(), cwd)}`;
    case "WebFetch":
      return `${who} asks to fetch ${hostOf(target.trim())}`;
    case "WebSearch":
      return `${who} asks to search the web`;
    default:
      return `${who} asks to use ${tool === "" ? "a tool" : tool}`;
  }
}

/**
 * Why the Always field's text is refused, or null when it may be added. The text, its ends trimmed, is the start the
 * user saw (`always`, what the field began with) whole (an exact entry) or that start cut where a space follows,
 * keeping at least one word (a prefix entry): `npm run` of `npm run e2e:smoke` is accepted, `npm run e2e` is not, and
 * nothing wider than the field is ever added (D6). A line break, `*` and an end on `&&`, `||`, `;` or `|` are refused as
 * the engine's `valid_entry` does (`textRefusal`, Ruling R42), and a cut that keeps a command runner or an interpreter
 * word (Ruling R7: the whole command is exact and may hold one).
 */
export function alwaysRefusal(typed: string, always: string): string | null {
  const text = typed.trim();
  const start = always.trim();
  const why = textRefusal(text, ALWAYS_EMPTY);
  if (why !== null) {
    return why;
  }
  if (text === start) {
    return null;
  }
  if (!(start.startsWith(text) && /\s/.test(start.charAt(text.length)))) {
    return ALWAYS_REFUSED;
  }
  // A cut is a prefix: one that keeps a runner would grant every command it starts (Ruling R7).
  return textRefusal(text, ALWAYS_EMPTY, "prefix", ALWAYS_RUNNER);
}

/** One entry of the pane: its text and the chip that says where it stands. */
export type AllowedEntryView = { text: string; chip: SetupChip; words: string };

/** The pane under a permission card: "Always allowed in acme/demo · 3 commands" and the entries. */
export type AllowedView = { repo: string; heading: string; entries: AllowedEntryView[] };

/** "1 command", "3 commands". */
function commandsWord(count: number): string {
  return `${count} ${count === 1 ? "command" : "commands"}`;
}

/**
 * The pane of the repository's allow list; null when the repository is not among the connected ones (a card of an
 * engine before protocol 8, or a repository not yet set up). The count is the granted entries, which are what runs.
 */
export function allowedView(repos: readonly RepoView[], repo: string | null | undefined): AllowedView | null {
  const view = repo ? repos.find((each) => each.repo === repo) : undefined;
  if (!view) {
    return null;
  }
  // In Safe auto no baseline entry shows: a stored removal belongs to Ask (Ruling R42).
  const ask = view.setup.permissionMode.value === "ask";
  const value = view.setup.allowList.value.filter((entry) => ask || entry.source !== "baseline");
  // A ticked prefix that names a runner grants nothing since R7: it is not counted.
  const count = value.filter(grants).length;
  return {
    repo: view.repo,
    heading: `Always allowed in ${view.repo} · ${commandsWord(count)}`,
    // A prefix entry grants every command that starts with its words: the pane says so with a dots mark. Each entry
    // wears its own source (Ruling R10).
    entries: value.map((entry) => ({ text: entryText(entry), ...entryChip(entry) })),
  };
}
