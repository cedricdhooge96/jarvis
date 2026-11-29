/**
 * The engine's `settings` doc rule (`engine/src/domain/rules.rs`), restated for the fake engine
 * (`FixtureTransport`): the doc is taken at once (user-flow P3 dropped the caps). And the engine's `inbox::take_time` (`takeTime`): a doc stamped after the doc of the same setting taken
 * before it. And a `repoSetup` doc's rules (user-flow P1 Task 14): the engine's validation, R16 for a remote
 * device, the connect and the confirm of Ruling R15; an allow list entry with no source (Ruling R24), and the list as
 * the engine shows it, Ask mode's baseline derived (`shownAllowList`, `allow_list::shown`). Only
 * `transport/fixture.ts` imports this module.
 */
import type { AllowEntry } from "../protocol/generated/AllowEntry";
import { namesARunner } from "../model/allowList";
import type { HudState } from "../protocol/generated/HudState";
import type { PermissionMode } from "../protocol/generated/PermissionMode";
import type { InboxDoc } from "../protocol/generated/InboxDoc";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { DevServer } from "../protocol/generated/DevServer";
import type { RepoSetup } from "../protocol/generated/RepoSetup";
import { CLEARABLE_ROWS, COMMAND_ROWS, COMMANDS_AT_THE_DESKTOP, commandRefusal, EMPTY_SETUP, SETUP_ROWS, TIE_AT_THE_DESKTOP } from "../model/settings/setupRows";
import { byTaking } from "../model/question";

/** The engine's `FloorRefusal`: no `repoSettings` doc sets a floor of `c4/high` (spec §8.5). */
export const FLOOR_REFUSAL = "the floor stops at c3/high";

/**
 * The engine's `InboxDoc::validate` of a `repoSettings` doc's bounds: a floor of `c4/high` is
 * `invalid` with `FLOOR_REFUSAL`. A floor above the ceiling is no refusal: the engine holds the
 * pair and starts at the ceiling. Null for any doc it takes.
 */
export function repoSettingsRefusal(doc: InboxDoc): string | null {
  return doc.kind === "repoSettings" && doc.workerFloor === "c4/high" ? FLOOR_REFUSAL : null;
}

/** Whether `left` and `right` set the same setting: the settings, My defaults, or one repository's layer (`sets_the_same_as`). */
function setsTheSame(left: InboxDoc, right: InboxDoc): boolean {
  const whole = (doc: InboxDoc) => doc.kind === "settings" || doc.kind === "myDefaults";
  if (whole(left) && whole(right) && left.kind === right.kind) {
    return true;
  }
  const layer = (doc: InboxDoc) => (doc.kind === "repoSettings" || doc.kind === "repoSetup" || doc.kind === "flows" ? `${doc.kind}:${doc.repo.toLowerCase()}` : null);
  return layer(left) !== null && layer(left) === layer(right);
}

type RepoSetupDoc = Extract<InboxDoc, { kind: "repoSetup" }>;

/** The rows of a Setup layer that hold commands, each with its text (the engine's `Command` deserialization). */
function commandsOf(rows: RepoSetup): string[] {
  const server = (dev: DevServer | null) => (dev === null ? [] : [dev.command]);
  return [
    ...(rows.install === null ? [] : [rows.install]),
    ...(rows.checks ?? []),
    ...server(rows.devServer),
    ...(rows.parts ?? []).flatMap((part) => [...part.checks, ...server(part.devServer)]),
  ];
}

/**
 * The engine's `InboxDoc::validate` of a `repoSetup` doc: a command `Command::parse` refuses ("<text>: <why>"), then
 * `RepoSetup::refusal` (a cleared row whose value is never none, a row both set and cleared, a blank board word or
 * field, an allow list entry with no source or one `valid_entry` refuses: a prefix that names a runner, Ruling R7);
 * null for a doc it takes. The cherry-pick pattern's dialect is the engine's alone: not checked here.
 */
export function repoSetupRefusal(doc: InboxDoc): string | null {
  if (doc.kind !== "repoSetup") {
    return null;
  }
  const { rows } = doc;
  for (const text of commandsOf(rows)) {
    const why = commandRefusal(text);
    if (why !== null) {
      return `${text}: ${why}`;
    }
  }
  for (const row of rows.cleared ?? []) {
    if (!CLEARABLE_ROWS.has(row)) {
      return `${row} cannot be cleared: set its value`;
    }
    if (rows[row] !== null && rows[row] !== undefined) {
      return `${row} is both set and cleared`;
    }
  }
  const board = rows.board;
  if (board !== null && [...Object.values(board.words), ...board.fields].some((word) => word.trim() === "")) {
    return "board words and fields cannot be blank";
  }
  // Ruling R24: a new doc names each entry's source (`SetupRefusal::AllowEntryWithoutSource`).
  const sourceless = (rows.allowList ?? []).find((entry) => (entry as Partial<AllowEntry>).source === undefined);
  if (sourceless !== undefined) {
    return `allowList entry ${JSON.stringify(sourceless.text)} has no source`;
  }
  // The engine's `valid_entry` of each entry's match (`SetupRefusal::AllowEntry`): a prefix holds no runner (Ruling R7).
  const refused = (rows.allowList ?? []).find((entry) => namesARunner(entry.text) && entry.match === "prefix");
  return refused === undefined ? null : `allowList entry ${JSON.stringify(refused.text)}: a prefix entry may not hold a command runner or an interpreter`;
}

/** The local git commands Ask mode grants by themselves (D11, the engine's `BASELINE_GIT`), each a prefix. */
const BASELINE_GIT = ["git status", "git diff", "git log", "git show", "git add", "git commit", "git restore", "git stash", "git rev-parse"];

const sameCommand = (one: AllowEntry, other: AllowEntry): boolean => one.text === other.text && one.match === other.match;

/**
 * The engine's `allow_list::shown` (D11, Ruling R24): in Safe auto the stored list as it is; in Ask the baseline derived
 * now (the git commands as prefixes, then the install and each check once, exact, each `baseline`), each unticked when
 * the list stores it removed and no entry of the user's equal to it is ticked; then each stored entry that is neither
 * `baseline` nor equal to a baseline one.
 */
export function shownAllowList(mode: PermissionMode, install: string | null, checks: readonly string[], list: readonly AllowEntry[]): AllowEntry[] {
  if (mode !== "ask") {
    return [...list];
  }
  const commands = [...new Set([...(install === null ? [] : [install]), ...checks])];
  const base = [
    ...BASELINE_GIT.map((text): AllowEntry => ({ text, match: "prefix", granted: true, source: "baseline" })),
    ...commands.map((text): AllowEntry => ({ text, match: "exact", granted: true, source: "baseline" })),
  ].map((own) => {
    const removed = list.some((entry) => entry.source === "baseline" && !entry.granted && sameCommand(entry, own));
    const tickedHere = list.some((entry) => entry.source !== "baseline" && entry.granted && sameCommand(entry, own));
    return { ...own, granted: !removed || tickedHere };
  });
  return [...base, ...list.filter((entry) => entry.source !== "baseline" && !base.some((own) => sameCommand(own, entry)))];
}

/** Whether a layer sets or clears any row: such a doc confirms its repository; an empty one connects only (Ruling R15). */
export function setsARow(rows: RepoSetup): boolean {
  return (rows.cleared ?? []).length > 0 || SETUP_ROWS.some((row) => rows[row] !== null && rows[row] !== undefined);
}

/** The newest taken `repoSetup` doc of `repo` in `inbox`, by the engine's taking order. */
export function newestSetupDoc(inbox: Iterable<InboxEntry>, repo: string): RepoSetupDoc | null {
  const wanted = repo.toLowerCase();
  const docs = [...inbox].filter((entry): entry is Extract<InboxEntry, { kind: "repoSetup" }> => entry.kind === "repoSetup" && entry.doneAt !== null && entry.repo.toLowerCase() === wanted);
  return docs.toSorted(byTaking).at(-1) ?? null;
}

/**
 * The engine's R16 for a remote device's `repoSetup` doc (`resets_the_commands`): refused when the Tie (user-flow P5,
 * D10) differs from the newest taken doc's, or any command row (install, checks, parts, dev server, files to copy) or
 * its `cleared` flag does.
 */
export function remoteSetupRefusal(inbox: Iterable<InboxEntry>, doc: InboxDoc): string | null {
  if (doc.kind !== "repoSetup") {
    return null;
  }
  const newest = newestSetupDoc(inbox, doc.repo)?.rows ?? EMPTY_SETUP;
  if (JSON.stringify(doc.rows.machines ?? null) !== JSON.stringify(newest.machines ?? null)) {
    return TIE_AT_THE_DESKTOP;
  }
  const same = [...COMMAND_ROWS].every(
    (row) => JSON.stringify(doc.rows[row] ?? null) === JSON.stringify(newest[row] ?? null) && (doc.rows.cleared ?? []).includes(row) === (newest.cleared ?? []).includes(row),
  );
  return same ? null : COMMANDS_AT_THE_DESKTOP;
}

/**
 * The engine's `setup_card::doc_taken` for the fake engine: a `repoSetup` doc connects its repository (an entry
 * `unset`, as before its read) and, when it sets or clears a row, confirms it (Ruling R15).
 */
export function takeSetup(hud: HudState, doc: RepoSetupDoc, now: string): HudState {
  const repos = { ...hud.repos };
  const known = Object.keys(repos).find((name) => name.toLowerCase() === doc.repo.toLowerCase()) ?? doc.repo;
  const entry = repos[known] ?? { state: "unset" as const, proposal: null, connectedAt: now };
  repos[known] = setsARow(doc.rows) ? { ...entry, state: "confirmed" } : entry;
  return { ...hud, repos };
}

/** The engine's `take_time`: `now`, unless a doc of the same setting was taken at or after it, then 1 ms after the newest. */
export function takeTime(inbox: Iterable<InboxEntry>, doc: InboxDoc, now: string): string {
  const newest = Math.max(...[...inbox].filter((entry) => entry.doneAt !== null && setsTheSame(entry, doc)).map((entry) => Date.parse(entry.doneAt ?? "")));
  return newest >= Date.parse(now) ? new Date(newest + 1).toISOString() : now;
}

export type SettingsDoc = Extract<InboxDoc, { kind: "settings" }>;

/**
 * The engine's `InboxDoc::validate` of a `settings` doc: each usage rule's percent 1 to 100 (`USAGE_PERCENT`), the rate
 * card's threshold 1 to 999 (`RATE_ASK_RANGE`), in its words; null when it holds, or for another kind.
 */
export function settingsRefusal(doc: InboxDoc): string | null {
  if (doc.kind !== "settings") {
    return null;
  }
  const rules = doc.usageRules;
  const percent = rules === undefined ? undefined : [rules.askAbove, rules.holdAbove].find((each) => each !== null && (each < 1 || each > 100));
  if (percent !== undefined && percent !== null) {
    return `a usage rule's percent must be 1 to 100, not ${percent}`;
  }
  const above = doc.rateAskAbove;
  return above !== undefined && (above < 1 || above > 999) ? `rateAskAbove must be 1 to 999, not ${above}` : null;
}

/** The engine's `settings` doc rule at `now` (user-flow P3: the usage rules only, no cap): taken at once, no note. */
export function takeSettings(hud: HudState, doc: SettingsDoc, now: string): { hud: HudState; doc: SettingsDoc } {
  return { hud, doc: { ...doc, doneAt: now, note: null } };
}
