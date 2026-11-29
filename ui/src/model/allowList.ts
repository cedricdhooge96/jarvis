/*
 * A repository's allow list as Settings and the permission card's pane show it (user-flow spec §5.5 PERMISSION,
 * §10 rule 7; boards 3.11 and 5.10, Decisions D6, D9, D11): each entry its text, its chip and its tick, and the edits
 * the Permissions tab stages (add, tick, remove). A typed entry is a prefix, set here, granted by the typing; a proposed
 * entry grants nothing until it is ticked. The refusals are the engine's `valid_entry` (one line, not empty, no `*`, no
 * end on `&&`, `||`, `;` or `|`, and for a prefix no command runner or interpreter word, Ruling R7: `textRefusal`); an
 * old stored prefix that R7 refuses grants nothing, and its row says so (`grants`). The chip of an entry is its own `source` (Ruling R10: proposed,
 * baseline, set here), decided here and nowhere else.
 *
 * Two lists (Ruling R43): the list as the newest layer stores it (`RepoView.storedAllowList`), which a doc writes back
 * and every edit changes, and the list shown (`shownList`). Ask mode's baseline (D11, Ruling R24) is the engine's,
 * derived on each read; the HUD takes its commands from the live view and folds the stored list into it as the
 * engine's `allow_list::shown` does, so a staged edit shows before Apply. In Safe auto no baseline entry shows (Ruling
 * R42), though a stored removal stays stored. A Remove of a DEFAULT entry adds it unticked as `baseline` to the stored
 * list, never deletes it. Pure: no React, no transport.
 */
import type { AllowEntry } from "../protocol/generated/AllowEntry";
import type { PermissionMode } from "../protocol/generated/PermissionMode";
import type { RepoView } from "../protocol/generated/RepoView";
import type { SetupChip } from "./setupCard";

/** Why a typed entry is refused. */
export const ALLOW_EMPTY = "Type at least one word.";
export const ALLOW_NO_WILDCARD = "No wildcards. An entry matches the commands that start with its words.";
export const ALLOW_ONE_LINE = "An entry is one line.";
export const ALLOW_DUPLICATE = "The list holds this entry already.";
export const ALLOW_RUNNER = "No command runner or interpreter in a prefix (bash, env, sudo, node, npx…): it would allow any command.";

/**
 * The command runners and interpreters (the engine's `allow_list::RUNNERS`, P3 Task 10, Ruling R7): each starts any
 * command, so a prefix entry that holds one grants every command the runner starts.
 */
const RUNNERS: ReadonlySet<string> = new Set([
  "bash", "sh", "zsh", "dash", "ksh", "fish", "env", "time", "nice", "nohup", "xargs", "sudo",
  "su", "doas", "setsid", "busybox", "ssh", "watch", "timeout", "stdbuf", "command", "builtin",
  "exec", "eval", "node", "python", "python3", "perl", "ruby", "npx",
]);

/**
 * Whether a word of `text` is a runner (the engine's `names_a_runner`): each word as the shell reads a program, its
 * surrounding quotes stripped, its basename, lower-cased, a trailing `.exe` stripped. Every word counts, not only the
 * first (`env sh`, `sudo bash`).
 */
export function namesARunner(text: string): boolean {
  return text
    .split(/\s+/)
    .filter((word) => word !== "")
    .some((word) => {
      const bare = word.replace(/^["']+|["']+$/g, "");
      const base = (bare.split("/").at(-1) ?? bare).toLowerCase();
      return RUNNERS.has(base.endsWith(".exe") ? base.slice(0, -".exe".length) : base);
    });
}

/** The shell operators an entry may not end on (the engine's `TRAILING_OPERATORS`, Ruling R13). */
const TRAILING_OPERATORS = ["&&", "||", ";", "|"] as const;

/** Why an entry may not end on `operator`: the engine's `AllowError::EndsOnOperator`, as HUD text. */
export const allowOperatorEnd = (operator: string): string => `An entry does not end on ${operator}.`;

/** A chip and its words: where an entry comes from. */
export type EntryChip = { chip: SetupChip; words: string };

/**
 * The chip of an entry, by its own source and tick: DEFAULT (Ask mode's baseline; "Default · removed" once the user
 * removed it), PROPOSED (ticked or not: a proposed entry grants nothing until it is ticked), SET HERE; a ticked prefix
 * that names a runner, NEEDS YOU "Not granted: names a runner" (R7: it grants nothing; Remove takes it out).
 */
export function entryChip(entry: AllowEntry): EntryChip {
  if (entry.granted && !grants(entry)) {
    return NAMES_A_RUNNER;
  }
  switch (entry.source) {
    case "baseline":
      return { chip: "default", words: entry.granted ? "Default" : "Default · removed" };
    case "proposed":
      return { chip: "proposed", words: entry.granted ? "Proposed · ticked" : "Proposed · not ticked" };
    case "setHere":
      return { chip: "set here", words: entry.granted ? "Set here" : "Set here · not ticked" };
  }
}

/** The text of an entry as a row shows it: a prefix ends in a dots mark (it grants every command that starts so). */
export const entryText = (entry: AllowEntry): string => (entry.match === "prefix" ? `${entry.text} …` : entry.text);

/**
 * One row of the list: the entry's words, its chip, its tick, and what the user may do to it: Tick while it grants
 * nothing and a tick would grant it (never a prefix that names a runner, R7); Remove, except a DEFAULT entry already
 * removed (removing it again changes nothing).
 */
export type AllowRow = EntryChip & { text: string; ticked: boolean; mayTick: boolean; mayRemove: boolean };

/** The rows of `list` (the value shown: staged, else live), in order. */
export function allowEntries(list: readonly AllowEntry[]): AllowRow[] {
  return list.map((entry) => ({
    ...entryChip(entry),
    text: entryText(entry),
    ticked: grants(entry),
    mayTick: !entry.granted && grants({ ...entry, granted: true }),
    mayRemove: entry.granted || entry.source !== "baseline",
  }));
}

const sameCommand = (one: AllowEntry, other: AllowEntry): boolean => one.text === other.text && one.match === other.match;

/** Ask mode's baseline as the engine derived it for `view` (its shown list's `baseline` entries); none in Safe auto or with no view. */
export function engineBaseline(view: RepoView | null | undefined): AllowEntry[] {
  return view?.setup.permissionMode.value === "ask" ? view.setup.allowList.value.filter((entry) => entry.source === "baseline") : [];
}

/**
 * The list shown for `stored` (Rulings R42, R43). In Safe auto, `stored` without its baseline entries: a stored removal
 * belongs to Ask. In Ask, the engine's `allow_list::shown`: each entry of `baseline` (the engine's derived baseline,
 * read off the live view) first, unticked when `stored` holds its removal and no entry of the user's equal to it is
 * ticked; then each stored entry that is neither `baseline` nor equal to a baseline entry.
 */
export function shownList(stored: readonly AllowEntry[], mode: PermissionMode, baseline: readonly AllowEntry[]): AllowEntry[] {
  if (mode !== "ask") {
    return stored.filter((entry) => entry.source !== "baseline");
  }
  const base = baseline.map((own): AllowEntry => {
    const removed = stored.some((entry) => entry.source === "baseline" && !entry.granted && sameCommand(entry, own));
    const tickedHere = stored.some((entry) => entry.source !== "baseline" && entry.granted && sameCommand(entry, own));
    return { ...own, granted: !removed || tickedHere, source: "baseline" };
  });
  return [...base, ...stored.filter((entry) => entry.source !== "baseline" && !base.some((own) => sameCommand(own, entry)))];
}

/** An entry's text as the engine keeps it: its words joined by one space. */
const wordsOf = (text: string): string => text.split(/\s+/).filter((word) => word !== "").join(" ");

/**
 * Why `text` can be no allow list entry of kind `match`, or null: the engine's `valid_entry` (its ends trimmed: one
 * line, not empty, no `*`, no end on `&&`, `||`, `;` or `|`, and for a prefix no runner word, R7), in the HUD's words.
 * `empty` is the words for an empty text; `runner` the words for a runner in a prefix.
 */
export function textRefusal(text: string, empty: string = ALLOW_EMPTY, match: AllowEntry["match"] = "exact", runner: string = ALLOW_RUNNER): string | null {
  const trimmed = text.trim();
  if (/[\n\r]/.test(trimmed)) {
    return ALLOW_ONE_LINE;
  }
  if (trimmed === "") {
    return empty;
  }
  if (trimmed.includes("*")) {
    return ALLOW_NO_WILDCARD;
  }
  const operator = TRAILING_OPERATORS.find((each) => trimmed.endsWith(each));
  if (operator !== undefined) {
    return allowOperatorEnd(operator);
  }
  return match === "prefix" && namesARunner(trimmed) ? runner : null;
}

/** Whether `entry` grants: ticked, and not a prefix that names a runner (R7: the engine's `rules_of` drops one). */
export function grants(entry: AllowEntry): boolean {
  return entry.granted && !(entry.match === "prefix" && namesARunner(entry.text));
}

/** The chip of a stored prefix the engine refuses since R7: it shows, ticked or not, and grants nothing. */
const NAMES_A_RUNNER: EntryChip = { chip: "needs you", words: "Not granted: names a runner" };

/** Why `typed` cannot be added to the `shown` list, or null: `textRefusal` of a prefix, and a text the list holds already. */
export function entryRefusal(shown: readonly AllowEntry[], typed: string): string | null {
  const why = textRefusal(typed, ALLOW_EMPTY, "prefix");
  if (why !== null) {
    return why;
  }
  const text = wordsOf(typed);
  return shown.some((entry) => entry.text === text) ? ALLOW_DUPLICATE : null;
}

/** `stored` with the typed entry added: a prefix, ticked, set here (the user typed it). The caller checks `entryRefusal` first. */
export function addedEntry(stored: readonly AllowEntry[], typed: string): AllowEntry[] {
  return [...stored, { text: wordsOf(typed), match: "prefix", granted: true, source: "setHere" }];
}

/**
 * `stored` with the shown entry `row` ticked: a removed DEFAULT entry's removal taken out (the engine's baseline grants
 * it again); any other entry of that command granted, its source kept.
 */
export function tickedEntry(stored: readonly AllowEntry[], row: AllowEntry): AllowEntry[] {
  if (row.source === "baseline") {
    return stored.filter((entry) => !(entry.source === "baseline" && !entry.granted && sameCommand(entry, row)));
  }
  return stored.map((entry) => (entry.source !== "baseline" && sameCommand(entry, row) ? { ...entry, granted: true } : entry));
}

/**
 * `stored` without the shown entry `row`. A DEFAULT (baseline) entry is never deleted: its unticked `baseline` entry is
 * added (Ruling R24), and an entry of the user's equal to it goes, which would tick it again; any other entry of that
 * command goes.
 */
export function removedEntry(stored: readonly AllowEntry[], row: AllowEntry): AllowEntry[] {
  if (row.source === "baseline") {
    return [...stored.filter((entry) => !sameCommand(entry, row)), { text: row.text, match: row.match, granted: false, source: "baseline" }];
  }
  return stored.filter((entry) => entry.source === "baseline" || !sameCommand(entry, row));
}
