/**
 * Settings' rows as a section shows them (spec §5, §6): each setting's value in its control, staged
 * or as it holds now, its tone, what a staged value replaced and the live value that moved under it;
 * a row's element id; and the staged values no request can carry. Pure: no React, no transport.
 */
import type { ClassLabels } from "../../protocol/generated/ClassLabels";
import type { LadderStep } from "../../protocol/generated/LadderStep";
import { boundsRefusal } from "../repoSettings";
import { STEPS, tierWords } from "../tiers";
import { refusal, type Change, type Draft } from "./draft";
import { NUMBER_KEYS, repoKey, repoKeyOf, settingsOf, stagedOf, type Setting, type SettingKey, type SettingValue } from "./settings";
import { limitsRefusal } from "./limits";
import { flowLayerRefusals, flowScopeOf, layerWith, MY_DEFAULTS, repoLayerWith, stagedOf as stagedFlows } from "./flows";
import { newestMyDefaultsDoc } from "../flowLayers";
import { mineKey, mineKeyOf } from "./myDefaults";
import { setupKeyOf, setupValueOf, storedCommandRefusal, storedRunnerRefusal } from "./setupRows";
import type { SettingsView } from "./view";

/** A row's element id, from its setting's key: `setting-` and the key with every non-alphanumeric as a dash. */
export function settingElementId(key: SettingKey): string {
  return `setting-${key.replaceAll(/[^A-Za-z0-9]/g, "-")}`;
}

/** One setting as its row shows it. */
export type ShownSetting = {
  setting: Setting;
  /** What its control shows: the staged value, else what holds now; a rule staged as none shows its default's value. */
  value: SettingValue;
  /** `staged` while the draft holds it, else its source: `default` or `set` here. */
  tone: "default" | "set" | "staged";
  /** What the staged value replaced, in words (`Change.from`); null when not staged. */
  was: string | null;
  /**
   * The same as its row's mark says it (`Setting.brief`, else `was` for both): `short` in the mark, `whole` its tooltip
   * where they differ; null when not staged.
   */
  wasMark: { short: string; whole: string } | null;
  /** What holds now when it moved since the value was staged (`Change.elsewhere`); null otherwise. */
  elsewhere: string | null;
  /** It follows its default: what Use default stages is staged, or it is at its default with nothing staged. Use default has nothing to do. */
  followsDefault: boolean;
  /** Its link row (Changed) offers Use default: it does not follow its default and a link may stage none for it. */
  linkUseDefault: boolean;
  /** Why the staged value would not hold (`refusal`), shown before Apply; null when not staged or fine. */
  refusal: string | null;
  /** Its value as a link row (Changed, Search) reads it: "old → staged" while staged, else what holds now, in words. */
  line: string;
};

/**
 * `settings` as their rows show them, with `draft`'s staged values and `changes`' words
 * (`changesOf` of the same view and draft).
 */
export function shownSettings(settings: readonly Setting[], draft: Draft, changes: readonly Change[]): ShownSetting[] {
  return settings.map((setting) => {
    const entry = draft.get(setting.key);
    // A remote tab's offer may hold Use default back (a default above what it may lower to).
    const mayUseDefault = (setting.offer?.useDefault ?? true) && setting.noReset !== true;
    if (entry === undefined) {
      const line = setting.show(setting.live);
      return { setting, value: setting.live, tone: setting.source, was: null, wasMark: null, elsewhere: null, followsDefault: setting.source === "default", linkUseDefault: setting.source !== "default" && mayUseDefault, refusal: null, line };
    }
    const change = changes.find((each) => each.key === setting.key);
    const was = change?.from ?? setting.show(entry.seen);
    return {
      setting,
      value: entry.value === null ? setting.fallback : entry.value,
      tone: "staged",
      was,
      wasMark: setting.brief?.(entry.seen) ?? { short: was, whole: was },
      elsewhere: change?.elsewhere ?? null,
      // What Use default stages: none for a rule, the default's value for agents and the Remote HUD.
      followsDefault: entry.value === stagedOf(setting, null),
      linkUseDefault: entry.value !== stagedOf(setting, null) && mayUseDefault,
      refusal: refusal(setting, entry.value),
      line: `${was} → ${change?.to ?? setting.show(entry.value)}`,
    };
  });
}

/** A row's mark when nothing is staged: "set here" (the accent) or "default". */
export function sourceMark(shown: Pick<ShownSetting, "setting">): { words: string; tone: "default" | "set" } {
  const { setting } = shown;
  return setting.source === "set" ? { words: "set here", tone: "set" } : { words: "default", tone: "default" };
}

/**
 * The staged values of `draft` that no request can carry over `view`, each with its setting's label
 * and why: a number setting staged as text. A key
 * whose setting went away is never sent, so it is none of these. A value a request carries and the
 * engine refuses is not here: the engine says why.
 */
export function unsendable(view: SettingsView, draft: Draft): { key: SettingKey; label: string; why: string }[] {
  const settings = settingsOf(view);
  // A repository's crossed bounds are named once, by the first of its staged bounds.
  const crossed = new Set<string>();
  // A repository whose Setup doc holds a runner prefix is named once, by the first of its staged rows (review I2).
  const runnerNamed = new Set<string>();
  // A flow scope's layer is checked once, by the first of its staged values (user-flow P4 Task 13).
  const scopesNamed = new Set<string>();
  const entries = [...draft].map(([key, entry]) => ({ key, value: entry.value }));
  return settings.flatMap((setting) => {
    const entry = draft.get(setting.key);
    if (entry === undefined) {
      return [];
    }
    const flowScope = flowScopeOf(setting.key) ?? (mineKeyOf(setting.key) === null ? null : MY_DEFAULTS);
    if (flowScope !== null) {
      const why = refusal(setting, entry.value);
      if (why !== null) {
        return [{ key: setting.key, label: setting.label, why }];
      }
      // My defaults' lowest model above its highest is held back as a repository's is (spec §8.5).
      const bound = mineKeyOf(setting.key);
      if ((bound === "workerFloor" || bound === "workerCeiling") && !crossed.has(MY_DEFAULTS)) {
        const valueOf = (field: "workerFloor" | "workerCeiling") => {
          const own = settings.find((each) => each.key === mineKey(field));
          const staged = own === undefined ? undefined : draft.get(own.key);
          return stepOf(setupValueOf(staged === undefined ? (own?.live ?? null) : staged.value === null ? (own?.fallback ?? null) : staged.value));
        };
        const floor = valueOf("workerFloor");
        const ceiling = valueOf("workerCeiling");
        const why = floor === null || ceiling === null ? null : boundsRefusal(floor, ceiling);
        if (why !== null) {
          crossed.add(MY_DEFAULTS);
          return [{ key: setting.key, label: setting.label, why }];
        }
      }
      if (scopesNamed.has(flowScope)) {
        return [];
      }
      scopesNamed.add(flowScope);
      const staged = stagedFlows(entries, flowScope);
      const layer = flowScope === MY_DEFAULTS ? layerWith(newestMyDefaultsDoc(view.inbox)?.flows ?? null, staged) : repoLayerWith(view, flowScope, staged);
      const reasons = flowLayerRefusals(view, flowScope, staged, layer);
      return reasons.length === 0 ? [] : [{ key: setting.key, label: setting.label, why: reasons.join("; ") }];
    }
    const setupKey = setupKeyOf(setting.key);
    if (setupKey !== null) {
      // A Setup row's value the engine would refuse (a command with a quote), in its words.
      const why = refusal(setting, entry.value);
      if (why !== null) {
        return [{ key: setting.key, label: setting.label, why }];
      }
      // The doc writes the stored allow list back: an old prefix that names a runner fails it (Ruling R7).
      if (runnerNamed.has(setupKey.repo)) {
        return [];
      }
      runnerNamed.add(setupKey.repo);
      const mine = [...draft].flatMap(([key, staged]) => {
        const named = setupKeyOf(key);
        return named?.repo === setupKey.repo ? [{ row: named.row, value: staged.value }] : [];
      });
      // And a stored command the engine now refuses (issue #11: a long dash) fails it too, until the user fixes it.
      const stored = storedRunnerRefusal(view, setupKey.repo, mine) ?? storedCommandRefusal(view, setupKey.repo, mine);
      return stored === null ? [] : [{ key: setting.key, label: setting.label, why: stored }];
    }
    const named = repoKeyOf(setting.key);
    if (named !== null) {
      // A remote tab's raise the engine would refuse (Task 10), shown in its words.
      const why = refusal(setting, entry.value);
      if (why !== null) {
        return [{ key: setting.key, label: setting.label, why }];
      }
      // Spec §8.5: Settings refuses to Apply a floor above the ceiling, either of them staged.
      const isBound = named.rule === "workerFloor" || named.rule === "workerCeiling";
      const bounds = isBound && !crossed.has(named.repo) ? boundsOf(settings, draft, named.repo) : null;
      if (bounds === null || boundsRefusal(bounds.floor, bounds.ceiling) === null) {
        return [];
      }
      crossed.add(named.repo);
      return [{ key: setting.key, label: setting.label, why: boundsRefusal(bounds.floor, bounds.ceiling) ?? "" }];
    }
    // Limits and usage: a number out of its range (agents at once 1 to 4, a threshold 1 to 100) is held back too.
    const limit = typeof entry.value === "number" ? limitsRefusal(setting.key, entry.value) : null;
    if (limit !== null) {
      return [{ key: setting.key, label: setting.label, why: limit }];
    }
    if (!NUMBER_KEYS.has(setting.key) || typeof entry.value === "number") {
      return [];
    }
    return [{ key: setting.key, label: setting.label, why: refusal(setting, entry.value) ?? "not a whole number" }];
  });
}

/** A value as a ladder step, or null. */
const stepOf = (value: unknown): LadderStep | null => ((STEPS as readonly unknown[]).includes(value) ? (value as LadderStep) : null);

/** A repository's floor and ceiling, each staged (Use default: its default) or as it holds; null when either is not a step. */
function boundsOf(settings: readonly Setting[], draft: Draft, repo: string): { floor: LadderStep; ceiling: LadderStep } | null {
  const valueOf = (rule: "workerFloor" | "workerCeiling") => {
    const setting = settings.find((each) => each.key === repoKey(repo, rule));
    const entry = setting === undefined ? undefined : draft.get(setting.key);
    return stepOf(entry === undefined ? setting?.live : entry.value === null ? setting?.fallback : entry.value);
  };
  const floor = valueOf("workerFloor");
  const ceiling = valueOf("workerCeiling");
  return floor === null || ceiling === null ? null : { floor, ceiling };
}

/**
 * What a repository's floor and ceiling say together, staged or as they hold, when the floor is
 * above the ceiling (`boundsRefusal`, spec §8.5); null otherwise. With either staged it is the
 * refusal, which holds the Apply back (`unsendable`); a pair already crossed in the store is no
 * refusal (it holds no unrelated Apply): the engine starts at the ceiling, and the line says so.
 */
export function boundsLine(shown: readonly ShownSetting[], repo: string, classes: ClassLabels | null): { text: string; refused: boolean } | null {
  const of = (rule: "workerFloor" | "workerCeiling") => shown.find((each) => each.setting.key === repoKey(repo, rule));
  const floor = stepOf(of("workerFloor")?.value);
  const ceiling = stepOf(of("workerCeiling")?.value);
  if (floor === null || ceiling === null || boundsRefusal(floor, ceiling) === null) {
    return null;
  }
  const refused = of("workerFloor")?.tone === "staged" || of("workerCeiling")?.tone === "staged";
  return refused
    ? { text: "The floor is above the ceiling: Apply waits until the floor is at or below the ceiling.", refused }
    : { text: `The floor is above the ceiling: the ceiling wins, so a Worker starts at ${tierWords(ceiling, classes)}.`, refused };
}
