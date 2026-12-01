/**
 * Settings › My defaults (user-flow P4 Task 13; spec §7; boards 3.11 and 3.12, D16, D17, D23): the layer under every
 * repository, its page board 3.11's repository page with three tabs, Flows (board 3.6, the flows' keys in the scope
 * `@mine`, `flows.ts`), Permissions (the mode and the allow list) and Models (the Workers' lowest and highest model).
 * Each value shows MY DEFAULT when this layer sets it, else DEFAULT. A change waits for Apply, which sends one
 * `myDefaults` doc: the whole layer, the newest taken doc's values with the staged ones over it. A remote tab sees the
 * mode and the list read only and may lower the highest model, never raise it (D17), unless the desktop's switch "Paired
 * devices can change commands and instructions" is on (issue #10), when it changes them as the desktop does; each value
 * a paired device changed names it (`changedBy`). Pure: no React, no transport.
 */
import type { InboxDoc } from "../../protocol/generated/InboxDoc";
import type { PermissionMode } from "../../protocol/generated/PermissionMode";
import { newestMyDefaultsDoc } from "../flowLayers";
import { myDefaultsChangesOf } from "../remoteChanges";
import { mayChangeWhatRuns } from "../role";
import { inboxMyDefaults } from "../inboxDocs";
import { REPO_DEFAULTS, REPO_SETTING_VALUES } from "../repoSettings";
import { tierWords } from "../tiers";
import { layerWith, MY_DEFAULTS, stagedOf as stagedFlows } from "./flows";
import { RULE_HELP, type Descriptor, type Setting, type SettingKey, type SettingValue } from "./settings";
import { canonicalJson, SETUP_HELP, setupValueOf } from "./setupRows";
import type { SettingsView } from "./view";

/** My defaults' own values, beside its flows. */
export const MINE_FIELDS = ["permissionMode", "allowList", "workerFloor", "workerCeiling"] as const;
export type MineField = (typeof MINE_FIELDS)[number];

const PREFIX = "mine:";

/** The key of My defaults' `field`. */
export function mineKey(field: MineField): SettingKey {
  return `${PREFIX}${field}`;
}

/** The field a `mine:` key names; null for another key. */
export function mineKeyOf(key: SettingKey): MineField | null {
  return key.startsWith(PREFIX) ? (MINE_FIELDS.find((field) => field === key.slice(PREFIX.length)) ?? null) : null;
}

const LABELS: Readonly<Record<MineField, string>> = {
  permissionMode: "Mode",
  allowList: "Allowed commands",
  workerFloor: "Lowest model",
  workerCeiling: "Highest model",
};

const KEYWORDS: Readonly<Record<MineField, readonly string[]>> = {
  permissionMode: ["my defaults", "permissions", "mode", "safe auto", "ask"],
  allowList: ["my defaults", "permissions", "allow", "always", "commands"],
  workerFloor: ["my defaults", "models", "worker", "floor", "lowest"],
  workerCeiling: ["my defaults", "models", "worker", "ceiling", "highest"],
};

/** Each field's help: a repository's row's (issue #6), read when asked (the maps sit in modules that import this one). */
const HELP: Readonly<Record<MineField, () => string>> = {
  permissionMode: () => SETUP_HELP.permissionMode,
  allowList: () => SETUP_HELP.allowList,
  workerFloor: () => RULE_HELP.workerFloor,
  workerCeiling: () => RULE_HELP.workerCeiling,
};

const MODE_WORDS: Readonly<Record<PermissionMode, string>> = { safeAuto: "Safe auto", ask: "Ask for every command" };

/** The built-in value of each field: Safe auto, no list, the repositories' default bounds. */
const BUILT_IN: { [F in MineField]: unknown } = {
  permissionMode: "safeAuto",
  allowList: [],
  workerFloor: REPO_DEFAULTS.workerFloor,
  workerCeiling: REPO_DEFAULTS.workerCeiling,
};

/** A field's value in words. */
function wordsOf(field: MineField, value: unknown, classes: SettingsView["classes"]): string {
  switch (field) {
    case "permissionMode":
      return MODE_WORDS[value as PermissionMode] ?? String(value);
    case "allowList": {
      const count = Array.isArray(value) ? value.length : 0;
      return `${count} ${count === 1 ? "command" : "commands"}`;
    }
    case "workerFloor":
    case "workerCeiling":
      return tierWords(String(value), classes);
  }
}

/** What a `mine:` key says of its setting with no view. */
export function mineDescriptorOf(key: SettingKey): Descriptor | null {
  const field = mineKeyOf(key);
  if (field === null) {
    return null;
  }
  return {
    section: "myDefaults",
    crumb: field === "permissionMode" || field === "allowList" ? "MY DEFAULTS › PERMISSIONS" : "MY DEFAULTS › MODELS",
    label: LABELS[field],
    // The same help as a repository's row (issue #6), and its words for Search.
    keywords: [...KEYWORDS[field], HELP[field]()],
    help: HELP[field](),
    fallback: canonicalJson(BUILT_IN[field]),
    show: (value) => (value === null ? `default (${wordsOf(field, BUILT_IN[field], null)})` : wordsOf(field, setupValueOf(value), null)),
  };
}

/** The highest models a remote tab may stage: at or below what holds (D17). */
function lowerOnly(current: unknown): SettingValue[] {
  const values = REPO_SETTING_VALUES.workerCeiling as readonly string[];
  return values.slice(0, values.indexOf(String(current)) + 1).map((value) => canonicalJson(value));
}

/**
 * My defaults' own settings: each its value now (as JSON), MY DEFAULT or DEFAULT, Reset back to the built-in value, and
 * the paired device that changed it last. A remote tab may stage none of the mode and the list, and a highest model only
 * at or below what holds, unless the desktop lets paired devices change what runs.
 */
export function mineSettingsOf(view: SettingsView): Setting[] {
  const mine = view.myDefaults;
  if (mine === null) {
    return [];
  }
  const changes = myDefaultsChangesOf(view.gateway);
  return MINE_FIELDS.map((field) => {
    const shown = mine[field];
    const descriptor = mineDescriptorOf(mineKey(field)) as Descriptor;
    const set = shown.source.kind === "myDefault";
    const changedBy = field === "workerFloor" ? undefined : changes[field];
    const remote =
      mayChangeWhatRuns(view.role, view.gateway)
        ? {}
        : field === "permissionMode" || field === "allowList"
          ? { offer: { values: [], useDefault: false } }
          : field === "workerCeiling"
            ? { offer: { values: lowerOnly(shown.value), useDefault: false } }
            : {};
    return {
      ...descriptor,
      key: mineKey(field),
      live: canonicalJson(shown.value),
      source: set ? ("set" as const) : ("default" as const),
      show: (value: SettingValue) => (value === null ? `${wordsOf(field, BUILT_IN[field], view.classes)} (default)` : wordsOf(field, setupValueOf(value), view.classes)),
      origin: set ? { source: "my default" as const, words: "My default" } : { source: "default" as const, words: "Default" },
      fallbackOrigin: { source: "default" as const, words: "Default" },
      ...remote,
      ...(changedBy === undefined ? {} : { changedBy }),
    };
  });
}

/** Why a staged value of My defaults cannot be sent, or null: what a remote tab may not change (D17), a floor of `c4/high`. */
export function mineRefusal(setting: Setting, value: SettingValue): string | null {
  const field = mineKeyOf(setting.key);
  if (field === null || value === null) {
    return null;
  }
  const { offer } = setting;
  if (offer !== undefined && offer.values.length === 0) {
    return "My defaults' permissions change at the desktop";
  }
  if (offer !== undefined && !offer.values.includes(value)) {
    return "a remote tab may lower the highest model, not raise it";
  }
  if (field === "workerFloor" && setupValueOf(value) === "c4/high") {
    return "the floor stops at c3/high";
  }
  return null;
}

type MyDefaultsDoc = Extract<InboxDoc, { kind: "myDefaults" }>;

/**
 * The `myDefaults` doc that applies `staged` (each a `mine:` or a My defaults `flow:` key with its value) at `now`: the
 * newest taken doc's whole layer with each staged value over it (Reset leaves a value out, the default). Null when
 * nothing of My defaults is staged.
 */
export function myDefaultsDoc(view: SettingsView, staged: readonly { key: SettingKey; value: SettingValue }[], now: number): MyDefaultsDoc | null {
  const flows = stagedFlows(staged, MY_DEFAULTS);
  const own = staged.flatMap(({ key, value }) => {
    const field = mineKeyOf(key);
    return field === null ? [] : [{ field, value }];
  });
  if (flows.length === 0 && own.length === 0) {
    return null;
  }
  const newest = newestMyDefaultsDoc(view.inbox);
  const fields: Record<string, unknown> = {};
  for (const field of MINE_FIELDS) {
    if (newest?.[field] !== undefined) {
      fields[field] = structuredClone(newest[field]);
    }
  }
  for (const { field, value } of own) {
    if (value === null) {
      delete fields[field];
    } else {
      fields[field] = setupValueOf(value);
    }
  }
  const layer = flows.length === 0 ? newest?.flows : layerWith(newest?.flows ?? null, flows);
  return inboxMyDefaults({ ...fields, ...(layer === undefined ? {} : { flows: layer }) }, now);
}
