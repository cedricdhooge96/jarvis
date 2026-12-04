import { describe, expect, test } from "vitest";
import type { BuiltInStep } from "../../protocol/generated/BuiltInStep";
import type { StepOptions } from "../../protocol/generated/StepOptions";
import { search } from "./find";
import { FIELD_HELP, OPTION_HELP, STEP_HELP } from "./flows";
import { quitHead, sectionHelp, SECTION_IDS } from "./sections";
import { settingsOf, type Setting } from "./settings";
import { SETUP_HELP, SETUP_ROWS, setupKey } from "./setupRows";
import { gatewayOf, repoDoc, viewOf } from "./test-support";

/**
 * Issue #6: each section and each row of Settings has help that says what it does, when Jarvis uses it, and an example,
 * in at most three sentences; the texts live in the model, beside each row's caption.
 */

/** A text's sentences: a stop, a question or an exclamation mark that ends it or comes before a space. */
const sentences = (text: string): number => text.match(/[.!?](?=\s|$)/g)?.length ?? 0;

const ALL_STEPS: readonly BuiltInStep[] = [
  "issue",
  "rate",
  "start",
  "claim",
  "design",
  "plan",
  "workspace",
  "implement",
  "checks",
  "review",
  "qa",
  "publish",
  "follow",
  "merge",
  "afterMerge",
  "investigate",
  "report",
  "questions",
  "approaches",
  "shortDesign",
  "cleanUp",
];

const OPTION_KINDS: readonly Exclude<StepOptions["kind"], "none">[] = ["issue", "rate", "design", "plan", "implement", "checks", "review", "openPr", "follow", "merge", "afterMerge"];

/** Every help text of the model, by where it shows. */
function everyHelp(): [string, string | undefined][] {
  return [
    ...SETUP_ROWS.map((row): [string, string | undefined] => [`setup ${row}`, SETUP_HELP[row]]),
    ...ALL_STEPS.map((step): [string, string | undefined] => [`step ${step}`, STEP_HELP[step]]),
    ...Object.entries(FIELD_HELP).map(([field, help]): [string, string | undefined] => [`field ${field}`, help]),
    ...OPTION_KINDS.map((kind): [string, string | undefined] => [`options ${kind}`, OPTION_HELP[kind]]),
    ...SECTION_IDS.map((id): [string, string | undefined] => [`section ${id}`, sectionHelp(id)]),
    ["section quit (desktop)", quitHead("desktop").help],
    ["section quit (remote)", quitHead("remote").help],
  ];
}

describe("the help texts", () => {
  test("every Setup row, step, step field, step option and section has help of one to three sentences", () => {
    const missing = everyHelp().filter(([, help]) => help === undefined || help.trim() === "");
    expect(missing.map(([where]) => where)).toEqual([]);
    const long = everyHelp().filter(([, help]) => help !== undefined && (sentences(help) < 1 || sentences(help) > 3));
    expect(long.map(([where, help]) => `${where}: ${String(help)}`)).toEqual([]);
  });

  test("the Dev server row says how long Jarvis waits for the server and what it shows when it does not come up (issue #9)", () => {
    expect(SETUP_HELP.devServer).toMatch(/30 s unless you set 5 to 600/);
    expect(SETUP_HELP.devServer).toMatch(/its last lines of output/);
  });

  test("the Parts row says what a part is and when Jarvis runs its checks", () => {
    expect(SETUP_HELP.parts).toMatch(/folder of a monorepo/);
    expect(SETUP_HELP.parts).toMatch(/only when a change touches/);
  });
});

describe("a setting carries its help", () => {
  const view = viewOf({ inbox: [repoDoc("acme/demo", {})], gateway: gatewayOf() });
  const of = (key: string): Setting => {
    const setting = settingsOf(view).find((each) => each.key === key);
    if (setting === undefined) {
      throw new Error(`no ${key}`);
    }
    return setting;
  };

  test("a Setup row, a model bound, a usage rule and the Remote HUD's pair by itself", () => {
    expect(of(setupKey("acme/demo", "parts")).help).toBe(SETUP_HELP.parts);
    expect(of(setupKey("acme/demo", "permissionMode")).help).toBe(SETUP_HELP.permissionMode);
    for (const key of ["repo:acme/demo:workerFloor", "repo:acme/demo:workerCeiling", "usage.askAbove", "usage.holdAbove", "usage.rateAskAbove", "usage.questionsAtOnce", "workspace.keepWorktrees", "workspace.agentHooks", "remote.pairByItself"]) {
      expect(of(key).help, key).toMatch(/\S/);
    }
  });

  test("Search finds a Setup row by the words of its help (issue #6)", () => {
    // "monorepo" and "touches" are in the Parts row's help, not in its label or its own keywords.
    expect(search(view, "touches").settings.map((setting) => setting.key)).toContain(setupKey("acme/demo", "parts"));
    expect(search(view, "ignores worktree copy").settings.map((setting) => setting.key)).toContain(setupKey("acme/demo", "filesToCopy"));
  });
});
