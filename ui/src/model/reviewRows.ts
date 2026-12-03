/*
 * The Review step's group (user-flow spec §6.2 step 9 and Reviewers, Decision D8; boards 3.6's step 9 panel and P2-D
 * option A): what each reviewer reads as, where its CLI is found, what "+ Add reviewer" offers, the edits of the list,
 * the severities that block, and the source chip of each part. The value is step 9's option (`ReviewSetup`; a Setup
 * row until user-flow P4, the Flows tab's from Task 13); the engine runs them (`domain::review`). Where a command is found comes from the probe's
 * `reviewers` field (helper 6, `Probe.reviewers`: the reviewer CLIs `codex` and `gemini` found on a machine's PATH).
 * An absent field (a host down, an older helper) is unknown, never "not found": no preset is offered and no "found on"
 * is said. Pure: no React, no transport.
 */
import type { ClassLabels } from "../protocol/generated/ClassLabels";
import type { HostView } from "../protocol/generated/HostView";
import type { ModelClass } from "../protocol/generated/ModelClass";
import type { ReviewerSpec } from "../protocol/generated/ReviewerSpec";
import type { ReviewSetup } from "../protocol/generated/ReviewSetup";
import type { Severity } from "../protocol/generated/Severity";
import type { SetupChip } from "./setupCard";
import { canonicalJson, commandRefusal, commandText, reviewWire } from "./settings/setupRows";
import { classWords } from "./tiers";

/** The words of the codex preset the engine runs (`codex exec`, fact F3). */
export const CODEX_ARGV = ["codex", "exec", "-s", "read-only", "--ephemeral", "--skip-git-repo-check", "-"] as const;

/** The words of the gemini preset the engine runs (`gemini -p`, fact F4). */
export const GEMINI_ARGV = ["gemini", "--approval-mode", "plan", "-o", "text", "-p", "Review the change on stdin."] as const;

type Preset = "codex" | "gemini";

const PRESETS: Record<Preset, { words: string; argv: readonly string[] }> = {
  codex: { words: "codex exec", argv: CODEX_ARGV },
  gemini: { words: "gemini -p", argv: GEMINI_ARGV },
};

/** The severities in their order, with the words the chips show. */
export const SEVERITIES: readonly { severity: Severity; label: string }[] = [
  { severity: "critical", label: "Critical" },
  { severity: "important", label: "Important" },
  { severity: "minor", label: "Minor" },
];

/** The model classes a Claude reviewer may name, in their order. */
const CLASSES: readonly ModelClass[] = ["c1", "c2", "c3", "c4"];

/** Where the reviewer CLIs are found: the machines of each, and whether any probe said (`known`). */
export type ReviewerTools = { known: boolean; on: Record<Preset, string[]> };

/** The machines each reviewer CLI is found on, from the hosts' probes; `known` once any probe carries the field. */
export function reviewerTools(hosts: readonly HostView[]): ReviewerTools {
  const on: ReviewerTools["on"] = { codex: [], gemini: [] };
  let known = false;
  for (const host of hosts) {
    // A host down has no probe; an older helper's probe has no `reviewers` (helper 6): it says nothing.
    const found = host.probe?.reviewers;
    if (found === undefined) {
      continue;
    }
    known = true;
    for (const preset of Object.keys(on) as Preset[]) {
      if (preset in found) {
        on[preset].push(host.name);
      }
    }
  }
  return { known, on };
}

/** One reviewer as a line: its words, where it is found (a command preset; null when no one says), and whether it is found nowhere. */
export type ReviewerLine = { words: string; found: string | null; missing: boolean };

/** `spec` as its line reads: "Claude · opus · high · fresh session", "Command · codex exec", "PR bot · Copilot (acts on the PR, step 12)". */
export function reviewerLine(spec: ReviewerSpec, classes: ClassLabels | null, tools: ReviewerTools): ReviewerLine {
  switch (spec.kind) {
    case "claude": {
      const model = spec.class === null ? "the highest model" : classWords(spec.class, classes);
      return { words: ["Claude", model, ...(spec.effort === null ? [] : [spec.effort]), "fresh session"].join(" · "), found: null, missing: false };
    }
    case "command": {
      if (spec.preset === "custom") {
        return { words: `Command · ${spec.argv.join(" ")}`, found: null, missing: false };
      }
      const on = tools.on[spec.preset];
      const found = !tools.known ? null : on.length > 0 ? `found on ${on.join(", ")}` : "not found on any machine";
      return { words: `Command · ${PRESETS[spec.preset].words}`, found, missing: tools.known && on.length === 0 };
    }
    case "prBot":
      return { words: PR_BOT_WORDS, found: null, missing: false };
  }
}

/** What "+ Add reviewer" offers: Claude on a model, the presets of the CLIs a machine has, a typed command. The PR bot has its own row (`prBotIsOff`). */
export type AddOptions = {
  claude: { class: ModelClass | null }[];
  presets: { preset: Preset; words: string; found: string }[];
};

/** Whether the review lists no PR bot: the group then shows its Copilot row OFF, with an On button (boards P2-D A and 3.6, Decision D8). */
export function prBotIsOff(reviewers: readonly ReviewerSpec[]): boolean {
  return !reviewers.some((each) => each.kind === "prBot");
}

/** The words of the PR bot's row. */
export const PR_BOT_WORDS = "PR bot · Copilot (acts on the PR, step 12)";

export function addOptions(tools: ReviewerTools): AddOptions {
  return {
    // The board's order (D2, L3 B): each model from the smallest, then the highest model (issue #107).
    claude: [...CLASSES.map((each) => ({ class: each })), { class: null }],
    presets: (Object.keys(PRESETS) as Preset[]).flatMap((preset) => (tools.on[preset].length === 0 ? [] : [{ preset, words: PRESETS[preset].words, found: `found on ${tools.on[preset].join(", ")}` }])),
  };
}

/** A Claude reviewer on `modelClass` (none: the highest model, issue #107), its usual effort. */
export function claudeReviewer(modelClass: ModelClass | null): ReviewerSpec {
  return { kind: "claude", class: modelClass, effort: null };
}

/** The reviewer of a preset: its argv is the preset's words, which the engine runs. */
export function presetReviewer(preset: Preset): ReviewerSpec {
  return { kind: "command", preset, argv: [...PRESETS[preset].argv] };
}

/**
 * The reviewer of a typed command: its words, one line, no quote and no shell sign (a `Check`'s rule); or why the
 * engine would refuse the text, in the words of a command row.
 */
export function customReviewer(typed: string): { reviewer: ReviewerSpec } | { why: string } {
  const why = commandRefusal(typed);
  return why === null ? { reviewer: { kind: "command", preset: "custom", argv: commandText(typed).split(" ") } } : { why };
}

/** The PR bot reviewer, Copilot. */
export const COPILOT: ReviewerSpec = { kind: "prBot", bot: "copilot" };

/** `review` with `reviewer` added at the end. */
export function withReviewer(review: ReviewSetup, reviewer: ReviewerSpec): ReviewSetup {
  return { ...review, reviewers: [...review.reviewers, reviewer] };
}

/** `review` without the reviewer at `index`. */
export function withoutReviewer(review: ReviewSetup, index: number): ReviewSetup {
  return { ...review, reviewers: review.reviewers.filter((_, at) => at !== index) };
}

/** `review` with `severity` blocking or not; the list keeps the order critical, important, minor. */
export function withBlocks(review: ReviewSetup, severity: Severity, blocks: boolean): ReviewSetup {
  const held = new Set(review.blocksOn);
  if (blocks) {
    held.add(severity);
  } else {
    held.delete(severity);
  }
  return { ...review, blocksOn: SEVERITIES.flatMap((each) => (held.has(each.severity) ? [each.severity] : [])) };
}

/** A source chip: its kind and its words (`SetupOrigin`). */
export type SourceChip = { chip: SetupChip; words: string };

const SET_HERE: SourceChip = { chip: "set here", words: "Set here" };

/** The chip of each reviewer and of the severities and the fix rounds. */
export type ReviewSources = { reviewers: SourceChip[]; blocksOn: SourceChip; fixRounds: SourceChip };

/**
 * Where each part of the review comes from. The wire gives one source for the whole row, so a part reads as the
 * layer below when it equals what that layer holds, else SET HERE. A row no doc sets (`liveChip` is not SET HERE)
 * and nothing staged gives every part its layer's chip. A staged part that differs from below reads SET HERE, as it
 * will once applied. When the engine adds a source per part the merge changes this function's input only.
 */
export function reviewSources(input: { value: ReviewSetup; below: ReviewSetup; belowChip: SourceChip; liveChip: SourceChip; staged: boolean }): ReviewSources {
  const { value, below, belowChip: underneath, liveChip, staged } = input;
  if (!staged && liveChip.chip !== "set here") {
    return { reviewers: value.reviewers.map(() => liveChip), blocksOn: liveChip, fixRounds: liveChip };
  }
  const belowReviewers = new Set(below.reviewers.map(canonicalJson));
  const sameBlocks = [...value.blocksOn].toSorted().join() === [...below.blocksOn].toSorted().join();
  return {
    reviewers: value.reviewers.map((reviewer) => (belowReviewers.has(canonicalJson(reviewer)) ? underneath : SET_HERE)),
    blocksOn: sameBlocks ? underneath : SET_HERE,
    fixRounds: value.fixRounds === below.fixRounds ? underneath : SET_HERE,
  };
}

/** The Setup `review` value an editor holds (parsed JSON) as a `ReviewSetup`, or null for a value the row refuses. */
export function reviewOf(value: unknown): ReviewSetup | null {
  const wire = reviewWire(value);
  return wire.ok ? (wire.value as ReviewSetup) : null;
}
