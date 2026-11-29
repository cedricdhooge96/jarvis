/**
 * The repository's flow file in the HUD's words (user-flow P4 Tasks 11 and 15; D18, D23, boards 3.7 and 3.8). The
 * engine reads, parses and compares every flow file (Ruling R9): the flow file card's `changes`, `newCommands` and
 * `leftOut`, and the answers of `flows.import`, `flows.restore`, `flows.history`, `flows.compare` and `flows.save`.
 * This module only words them: `changeLines` as board 3.8 draws each change (`+` added, `~` changed, `−` removed),
 * the counts and titles of the card and the tool pages, and the tools row's chip.
 *
 * A `FlowChange`'s key is the engine's: `<flow>` (a flow added or removed), `<flow>.name`, `<flow>.kind`,
 * `<flow>.<step>.<value>` (`on`, `decides`, `model`, `instructions`, `prompt`, `runWhen`, `ifFails`, `options`,
 * `options.<option>`), `<flow>.own` (an own step added or removed, board 3.8's words), `<flow>.<own id>.<value>`,
 * `shared.rate.<value>` (step 2, D2) and `labelRules.<label>`; a full prompt reads `set` or `changed`, never its text.
 * Pure: no React, no transport.
 */
import type { FlowChange } from "../protocol/generated/FlowChange";
import type { FlowId } from "../protocol/generated/FlowId";
import type { FlowsSaved } from "../protocol/generated/FlowsSaved";
import type { RepoFileView } from "../protocol/generated/RepoFileView";
import type { StepKey } from "../protocol/generated/StepKey";
import { isBuiltInFlow, isBuiltInKey, resolveFlow } from "./flowLayers";
import { STEPS } from "./strip";

/** The file's place in a repository. */
export const FILE_PATH = ".jarvis/flows.json";

/** The blob of a flow file card whose file was removed while one is accepted (the engine's `NO_FILE`, Ruling R34). */
export const NO_FILE = "none";

/** Whether a flow file card offers a removed file: its lines are what would go. */
export function isRemovedFile(question: { blob: string; first: boolean }): boolean {
  return !question.first && question.blob === NO_FILE;
}

/** One difference as board 3.8 draws it: its mark (`+` added, `~` changed, `−` removed) and its words. */
export type ChangeLine = { mark: "added" | "changed" | "removed"; text: string };

/** The words of a value a change names (`fixRounds` "fix rounds"). */
const VALUE_WORDS: Readonly<Record<string, string>> = {
  decides: "who decides",
  model: "model",
  instructions: "Your instructions",
  runWhen: "run when",
  ifFails: "if it fails",
  options: "options",
  point: "point",
  name: "name",
  kind: "type",
  command: "command",
  text: "text",
  question: "question",
  review: "review",
  "options.creation": "issue creation",
  "options.model": "rater model",
  "options.access": "access",
  "options.trusted": "trusted",
  "options.system": "design system",
  "options.fields": "plan fields",
  "options.wordLimit": "word limit",
  "options.testsFirst": "tests first",
  "options.fixRounds": "fix rounds",
  "options.reviewers": "reviewers",
  "options.blocksOn": "blocks on",
  "options.focus": "focus",
  "options.conflict": "conflicts",
  "options.otherPRs": "other PRs",
  "options.method": "merge method",
  "options.missingApprovals": "missing approvals",
  "options.cherryPick": "cherry-pick",
  "options.cherryPickMerge": "cherry-pick merge",
};

/** The flow of a change's key, or null for step 2 and the label rules. */
function flowOfKey(key: string): FlowId | null {
  if (key.startsWith("labelRules.") || key.startsWith("shared.")) {
    return null;
  }
  const at = key.indexOf(".");
  return at < 0 ? key : key.slice(0, at);
}

/** A built-in flow's name, else the id. */
function builtInName(id: FlowId): string {
  return isBuiltInFlow(id) ? (resolveFlow(id, [])?.name ?? id) : id;
}

/**
 * Each change as board 3.8 words it: an own step added `Command · pnpm audit --prod after Implement`, a value
 * `Review: fix rounds 2 → 3`, a value the flows no longer set `Plan: model back to the default (was c3/high)` (the
 * engine's `to: null`), a switch `Manual QA: on`, a full prompt `Plan: full prompt changed`, a flow `Flow Docs
 * only`, a label rule `Label 'docs' → Docs only`. Changes in more than one flow name the flow first (`Quick fix ·`).
 * `names` gives a flow's name by its id (a user flow's from the snapshot); a built-in flow's name by default.
 */
export function changeLines(changes: readonly FlowChange[], names: (flow: FlowId) => string = builtInName, ownNames: (flow: FlowId, step: StepKey) => string | null = () => null): ChangeLine[] {
  const flows = new Set(changes.flatMap((change) => {
    const flow = flowOfKey(change.key);
    return flow === null || change.key === flow ? [] : [flow];
  }));
  const named = flows.size > 1;
  return changes.map((change): ChangeLine => {
    const { key, step, from, to } = change;
    const mark = from === null ? "added" : to === null ? "removed" : "changed";
    if (key.startsWith("labelRules.")) {
      const label = key.slice("labelRules.".length);
      return to === null || from === null ? { mark, text: `Label '${label}' → ${names((to ?? from)!)}` } : { mark, text: `Label '${label}': ${names(from)} → ${names(to)}` };
    }
    const flow = flowOfKey(key);
    if (flow !== null && key === flow) {
      return { mark, text: `Flow ${to ?? from}` };
    }
    const lead = named && flow !== null ? `${names(flow)} · ` : "";
    const rest = key.slice((flow === null ? "shared" : flow).length + 1);
    if (rest === "own") {
      return { mark, text: `${lead}${to ?? from}` };
    }
    if (rest === "name" || rest === "kind") {
      return { mark: "changed", text: `${lead}${rest === "name" ? "name" : "kind"} ${from ?? "none"} → ${to ?? "none"}` };
    }
    const stepName = step === null ? "" : isBuiltInKey(step) ? STEPS[step].name : (ownNames(flow ?? "", step) ?? step);
    const value = step === null ? rest : rest.slice(step.length + 1);
    const where = `${lead}${stepName}`;
    if (value === "on") {
      return { mark: "changed", text: `${where}: ${to ?? "none"}` };
    }
    if (value === "prompt" || value === "reviewerPrompt") {
      const what = value === "prompt" ? "full prompt" : "plan reviewer's prompt";
      return { mark: "changed", text: `${where}: ${what} ${to === null ? "back to the default" : to}` };
    }
    // The engine compares the resolved flows: none is the value the built-in flow gives, so it reads as the default.
    const words = VALUE_WORDS[value] ?? value;
    if (to === null) {
      return { mark: "changed", text: `${where}: ${words} back to the default (was ${from ?? "none"})` };
    }
    return { mark: "changed", text: `${where}: ${words} ${from ?? "the default"} → ${to}` };
  });
}

/** Board 3.7's last line: "4 moments need you: Start, Plan, Manual QA, Merge."; "Nothing needs you." with none. */
export function needsYouLine(names: readonly string[]): string {
  if (names.length === 0) {
    return "Nothing needs you.";
  }
  return names.length === 1 ? `1 moment needs you: ${names[0]}.` : `${names.length} moments need you: ${names.join(", ")}.`;
}

/** Whether an entry of `newCommands` names a changed text (`prompt of <step>`, `<step>: instructions`, `: focus`, `: question`), not a command. */
export function isChangedText(entry: string): boolean {
  return entry.startsWith("prompt of ") || /: (instructions|focus|question)$/.test(entry);
}

/**
 * What a file would run new, counted (board 3.8's later card; review M2): its new commands and its changed texts apart,
 * "1 new command would run", "2 new commands and 1 changed text would run", "1 changed text would run".
 */
export function runsNewWords(entries: readonly string[]): string {
  const texts = entries.filter(isChangedText).length;
  const commands = entries.length - texts;
  const counted = (count: number, one: string, many: string) => `${count} ${count === 1 ? one : many}`;
  const parts = [...(commands > 0 ? [counted(commands, "new command", "new commands")] : []), ...(texts > 0 ? [counted(texts, "changed text", "changed texts")] : [])];
  return `${parts.join(" and ")} would run`;
}

/** "3 differences from your flow", "1 difference from your flow" (board 3.8's evidence line). */
export function differencesWords(count: number): string {
  return `${count} ${count === 1 ? "difference" : "differences"} from your flow`;
}

/**
 * The flow file card's words (board 3.8): the first file asks "<repo> has a flow file. Use the repository's flow?"; a
 * changed one "The repository's flow file changed.", then how many new commands would run where any would; a removed
 * one (Ruling R34) says Accept drops its flows, and its lines are what would go.
 */
export function fileCardTitle(question: { repo: string; blob: string; first: boolean; newCommands: readonly string[] }): string {
  if (question.first) {
    return `${question.repo} has a flow file. Use the repository's flow?`;
  }
  if (isRemovedFile(question)) {
    return "The repository's flow file was removed. Accept drops its flows:";
  }
  return question.newCommands.length === 0 ? "The repository's flow file changed." : `The repository's flow file changed. ${runsNewWords(question.newCommands)}:`;
}

/** The lines the folded card shows (board 3.8 draws three); Show all opens the rest. */
export const FOLDED_LINES = 3;

/** The tools row's chip of the repository's flow file (board 3.6's "Repository file: none"), by where it stands. */
export function repoFileWords(file: RepoFileView | null): string {
  if (file === null) {
    return "Repository file: none";
  }
  switch (file.state.kind) {
    case "offered":
      return "Repository file: offered, waits for you";
    case "accepted":
      return "Repository file: in use";
    case "keptMine":
      return "Repository file: your version kept";
    case "invalid":
      return `Repository file: not valid at line ${file.state.line}`;
  }
}

/** "2 differences from the default", "1 difference from the default" (Compare with default). */
export function fromDefaultWords(count: number): string {
  return `${count} ${count === 1 ? "difference" : "differences"} from the default`;
}

/** "1 flow left out", "2 flows left out": the flows of a file the engine leaves out (Rulings R32, R36). */
export function leftOutWords(count: number): string {
  return `${count} ${count === 1 ? "flow" : "flows"} left out`;
}

/** "2 differences from now", "1 difference from now" (History's Restore, `flows.restore`). */
export function fromNowWords(count: number): string {
  return `${count} ${count === 1 ? "difference" : "differences"} from now`;
}

/** What a flow file card says after a Yes the engine took `superseded` (Ruling R37): it asked again with its offer now. */
export const SUPERSEDED_WORDS = "Your Yes was not taken: the flows changed since this card was asked. Here is what it offers now.";

/**
 * Save to the repository's answer (D19, `flows.save`): "Saved: PR #57 on jarvis/flows-1a2b3c4d5e6f"; under the write
 * guard, nothing was pushed or opened, and its "would …" lines say what would have been.
 */
export function savedWords(saved: FlowsSaved): string {
  return saved.number === null ? "Nothing was written: the write guard holds it." : `Saved: PR #${saved.number} on ${saved.branch}`;
}

/** The engine's refusal of a Save on a clone where git's plumbing fails (Ruling R35): Export is the way. */
export const EXPORT_ONLY = "Export only on this machine";

/** What Stage the restore says while other flow values are staged (the engine takes a restored version whole). */
export const RESTORE_ALONE = "A restore goes alone: discard the other flow changes of this repository first, or Apply stops.";

/** What Save to the repository writes, said before its button (D19, Ruling R35). */
export const SAVE_WHAT = `Save writes this file as .jarvis/flows.json on a new branch jarvis/flows-<its commit> and opens a PR onto the repository's default branch, pushed with your git credentials.`;

/** The gold line of the Save page while flow changes are staged: Save exports the flows in use. */
export const APPLY_FIRST = "Apply first: Save writes the flows in use, not the staged changes.";
