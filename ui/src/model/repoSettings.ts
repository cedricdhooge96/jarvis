import defaultsJson from "../../../fixtures/repo-settings.json";
import type { ClassLabels } from "../protocol/generated/ClassLabels";
import type { InboxDoc } from "../protocol/generated/InboxDoc";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { LadderStep } from "../protocol/generated/LadderStep";
import type { MyDefaultsView } from "../protocol/generated/MyDefaultsView";
import type { RepoSettings } from "../protocol/generated/RepoSettings";
import { newestMyDefaultsDoc } from "./flowLayers";
import { inboxDoc } from "./inboxDocs";
import type { Repos } from "./setups";
import { byTaking } from "./question";
import { LOWER_ONLY_REPO_SETTINGS, type Role } from "./role";
import { classWords, stepAbove } from "./tiers";

/** One of a repository's two settings, by its wire name (U14; spec §8.5). */
export type RepoSettingKey = keyof RepoSettings;

/** The HUD's layer of one repository: the values set here; a key left out is the default. */
export type RepoOverrides = { [K in RepoSettingKey]?: RepoSettings[K] | undefined };

/** Where a setting's value comes from: never a profile (3A-U2); My defaults' layer since user-flow P4 (D16). */
export type RepoSettingSource = "default" | "my default" | "set here";

/** The setting of key `K`; left generic, its `key` and `value` stay correlated with no cast. */
export type RepoSettingOf<K extends RepoSettingKey> = { [P in K]: { key: P; value: RepoSettings[P]; source: RepoSettingSource } }[K];

/**
 * The two keys in the wire order, each a row of Settings' Models tab: the Workers' floor and ceiling (§8.5). The five
 * rules and the rater's model, effort and access moved into the flows' steps in user-flow P4 (12, 13, 14 and the
 * shared step 2); `prGate` went (the batch's rule for new Items covers a PR found later).
 */
export const REPO_SETTING_KEYS = ["workerFloor", "workerCeiling"] as const satisfies readonly RepoSettingKey[];

export type RepoSetting = RepoSettingOf<RepoSettingKey>;

/**
 * One repository's row in Settings: its shown settings in the wire order, the whole layer they come from, and under each
 * the layer below (what Reset puts back: My defaults' value where it sets one, else the default) and its source.
 */
export type RepoRow = {
  repo: string;
  settings: RepoSetting[];
  overrides: RepoOverrides;
  below: RepoSettings;
  belowSource: { [K in RepoSettingKey]: Exclude<RepoSettingSource, "set here"> };
};

/** My defaults' two bounds where it sets them (`MyDefaultsView`'s `myDefault` values). */
export type MyBounds = { [K in RepoSettingKey]?: RepoSettings[K] | undefined };

/** My defaults' bounds as the snapshot shows them: each one My defaults sets. */
export function myBoundsOf(mine: MyDefaultsView | null): MyBounds {
  if (mine === null) {
    return {};
  }
  return Object.fromEntries(REPO_SETTING_KEYS.flatMap((key) => (mine[key].source.kind === "myDefault" ? [[key, mine[key].value]] : []))) as MyBounds;
}

type RepoSettingsDoc = Extract<InboxDoc, { kind: "repoSettings" }>;

/** Each setting's values, in the wire order. */
export const REPO_SETTING_VALUES: { readonly [K in RepoSettingKey]: readonly RepoSettings[K][] } = {
  // The floor stops at `c3/high` (spec §8.5): a `c4/high` floor would start every Item on `c4`.
  workerFloor: ["c1/medium", "c2/medium", "c2/high", "c3/medium", "c3/high"],
  workerCeiling: ["c1/medium", "c2/medium", "c2/high", "c3/medium", "c3/high", "c4/high"],
};

function isValueOf<K extends RepoSettingKey>(key: K, value: unknown): value is RepoSettings[K] {
  return (REPO_SETTING_VALUES[key] as readonly unknown[]).includes(value);
}

/** The defaults, read from `fixtures/repo-settings.json` (the engine's too), each checked against its values. */
function defaultsOf(json: Record<string, unknown>): RepoSettings {
  const entries = REPO_SETTING_KEYS.map((key) => {
    const value = json[key];
    if (!isValueOf(key, value)) {
      throw new Error(`fixtures/repo-settings.json: ${key} is not a value: ${String(value)}`);
    }
    return [key, value] as const;
  });
  return Object.fromEntries(entries) as RepoSettings;
}

export const REPO_DEFAULTS: RepoSettings = defaultsOf(defaultsJson.defaults);

/** The values a doc sets, the keys it leaves out absent. */
function overridesOf(doc: RepoSettingsDoc): RepoOverrides {
  return Object.fromEntries(REPO_SETTING_KEYS.flatMap((key) => (doc[key] === undefined ? [] : [[key, doc[key]]]))) as RepoOverrides;
}

/** A repository's row from its HUD layer, over My defaults' bounds (`mine`) and the defaults. */
export function repoRowOf(repo: string, overrides: RepoOverrides, mine: MyBounds = {}): RepoRow {
  const below = { ...REPO_DEFAULTS, ...Object.fromEntries(REPO_SETTING_KEYS.flatMap((key) => (mine[key] === undefined ? [] : [[key, mine[key]]]))) } as RepoSettings;
  const belowSource = Object.fromEntries(REPO_SETTING_KEYS.map((key) => [key, mine[key] === undefined ? "default" : "my default"])) as RepoRow["belowSource"];
  const settings = REPO_SETTING_KEYS.map((key) => {
    const set = overrides[key];
    return set === undefined ? { key, value: below[key], source: belowSource[key] } : { key, value: set, source: "set here" };
  }) as RepoSetting[];
  const layer = Object.fromEntries(REPO_SETTING_KEYS.flatMap((key) => (overrides[key] === undefined ? [] : [[key, overrides[key]]])));
  return { repo, settings, overrides: layer as RepoOverrides, below, belowSource };
}

/**
 * Settings' Repositories rows (U14): one per repository of an open batch (`batchRepos`), connected (`repos`, the
 * snapshot's) or named by a `repoSettings` doc, sorted. Each repository's newest doc (`byTaking`: the one the
 * engine took last, whatever its writer's clock) is its whole HUD layer, as the engine reads it.
 */
export function repoRowsOf(batchRepos: readonly string[], inbox: readonly InboxEntry[], repos: Repos, mine: MyDefaultsView | null = null): RepoRow[] {
  const newest = newestRepoSettingsDocs(inbox);
  const named = new Set([...batchRepos, ...repos.map((view) => view.repo), ...newest.keys()]);
  const bounds = myBoundsOf(mine);
  return [...named].toSorted().map((repo) => {
    const doc = newest.get(repo);
    return repoRowOf(repo, doc === undefined ? {} : overridesOf(doc), bounds);
  });
}

/** Each repository's newest `repoSettings` doc (`byTaking`: the one the engine took last), its whole HUD layer. */
function newestRepoSettingsDocs(inbox: readonly InboxEntry[]): Map<string, Extract<InboxEntry, { kind: "repoSettings" }>> {
  const newest = new Map<string, Extract<InboxEntry, { kind: "repoSettings" }>>();
  for (const entry of inbox) {
    if (entry.kind !== "repoSettings") {
      continue;
    }
    const kept = newest.get(entry.repo);
    if (kept === undefined || byTaking(entry, kept) > 0) {
      newest.set(entry.repo, entry);
    }
  }
  return newest;
}

/**
 * `repo`'s two settings as the engine reads them (`bounds_of`): its newest `repoSettings` doc over My defaults' bounds
 * (the newest taken `myDefaults` doc, D16) over the defaults: a start card's model bounds.
 */
export function repoSettingsOf(repo: string, inbox: readonly InboxEntry[]): RepoSettings {
  const doc = newestRepoSettingsDocs(inbox).get(repo);
  const mine = newestMyDefaultsDoc(inbox);
  const bounds = Object.fromEntries(REPO_SETTING_KEYS.flatMap((key) => (mine?.[key] === undefined ? [] : [[key, mine[key]]])));
  return { ...REPO_DEFAULTS, ...bounds, ...(doc === undefined ? {} : overridesOf(doc)) };
}

/** The layer with `key` set to `value`, or dropped (Use default) for null. */
export function withSetting<K extends RepoSettingKey>(overrides: RepoOverrides, key: K, value: RepoSettings[K] | null): RepoOverrides {
  return repoRowOf("", { ...overrides, [key]: value ?? undefined }).overrides;
}

/** The `repoSettings` doc of `repo`'s whole HUD layer at `now`: a key not set is left out (the default). */
export function inboxRepoSettings(repo: string, overrides: RepoOverrides, now: number = Date.now()): RepoSettingsDoc {
  return inboxDoc<RepoSettingsDoc>({ kind: "repoSettings", repo, ...repoRowOf(repo, overrides).overrides }, now);
}

/** The billing risk of the strongest class (spec §8.5), by its provider's `label`: beside a ceiling of `c4/high`. */
export function c4Risk(label: string): string {
  return `A ${label} call can bill usage credits without asking, on plans where ${label} usage does.`;
}

/** The line under the ceiling (spec §8.5): only the user's word passes it. */
export const CEILING_LINE = "No Worker runs above this without your Yes on its card.";

/**
 * The lines a model setting's row shows under its choice for `value` (spec §8.5): the ceiling's line, and the
 * strongest class's billing risk where the ceiling reaches it, by its provider's label (`classes`).
 */
export function routingNotes(key: RepoSettingKey, value: unknown, classes: ClassLabels | null): string[] {
  return key === "workerCeiling" ? [CEILING_LINE, ...(value === "c4/high" ? [c4Risk(classWords("c4", classes))] : [])] : [];
}

/**
 * Why a floor and a ceiling do not go together, or null: the floor above the ceiling (spec §8.5),
 * by their places on the ladder. The engine holds such a pair and starts at the ceiling.
 */
export function boundsRefusal(floor: LadderStep, ceiling: LadderStep): string | null {
  return stepAbove(floor, ceiling) ? "the floor is above the ceiling" : null;
}

type LowerOnlyKey = (typeof LOWER_ONLY_REPO_SETTINGS)[number];

function isLowerOnly(key: RepoSettingKey): key is LowerOnlyKey {
  return (LOWER_ONLY_REPO_SETTINGS as readonly string[]).includes(key);
}

/** The place of `value` among `key`'s values, lowest first: the ladder's order. */
function rank(key: LowerOnlyKey, value: unknown): number {
  return (REPO_SETTING_VALUES[key] as readonly unknown[]).indexOf(value);
}

/** Whether `staged` raises a setting a remote tab may only lower above `current` (spec §5, §8.5). */
export function remoteRaises<K extends RepoSettingKey>(key: K, staged: RepoSettings[K], current: RepoSettings[K]): boolean {
  return isLowerOnly(key) && rank(key, staged) > rank(key, current);
}

/** What a role may stage for a setting: its values, and whether Use default. */
export type RepoOffer<K extends RepoSettingKey = RepoSettingKey> = { values: readonly RepoSettings[K][]; useDefault: boolean };

/**
 * What `role` may stage for `key`, whose value is `current` now (`role.ts`'s rule): the desktop
 * every value and Use default; a remote tab the floor and the ceiling only at or below `current`,
 * and never Use default: the engine keeps
 * the desktop's value of every key a remote doc leaves out (the user's ruling of 2026-11-15, U2),
 * so only the desktop puts a value back to its default (whole-branch review I6).
 */
export function repoOffer<K extends RepoSettingKey>(role: Role, key: K, current: RepoSettings[K]): RepoOffer<K> {
  const values = REPO_SETTING_VALUES[key];
  if (role === "desktop") {
    return { values, useDefault: true };
  }
  if (!isLowerOnly(key)) {
    return { values, useDefault: false };
  }
  return { values: values.filter((value) => !remoteRaises(key, value, current)), useDefault: false };
}
