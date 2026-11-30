/**
 * Settings' draft (spec §5): the staged values, per tab, by setting key. A staged value equal to what
 * holds now is no change. The changes are derived: each "label: old → new", with a consequence where
 * one exists, the live value that moved under it, and whether its setting went away.
 * Pure: no React, no transport.
 */
import { REPO_SETTING_VALUES } from "../repoSettings";
import { REMOTE_DEFAULT_LINE, REMOTE_RAISE_REFUSAL } from "../role";
import type { SectionId } from "./sections";
import {
  currentOf,
  descriptorOf,
  isLayered,
  repoKeyOf,
  settingsOf,
  stagedOf,
  type Setting,
  type SettingKey,
  type SettingValue,
} from "./settings";
import { limitsRefusal } from "./limits";
import { flowRefusal } from "./flows";
import { mineRefusal } from "./myDefaults";
import { setupRefusal } from "./setupRows";
import type { SettingsView } from "./view";

/** The staged values: each with `seen`, what held when it was staged (`currentOf`: none for a rule at its default). */
export type Draft = ReadonlyMap<SettingKey, { value: SettingValue; seen: SettingValue }>;

export const EMPTY_DRAFT: Draft = new Map();

/**
 * `draft` with `value` staged for `setting`; a value that equals what holds now removes the key instead. A Setup row
 * compares its exact text, as typed: "pnpm install " is a change while it is typed, or a space after a word would
 * never stay in its field (its wire form is compared only when a step settles, `settled`).
 */
export function stage(draft: Draft, setting: Setting, value: SettingValue): Draft {
  const next = new Map(draft);
  const staged = stagedOf(setting, value);
  const seen = currentOf(setting);
  if (staged === seen) {
    next.delete(setting.key);
  } else {
    next.set(setting.key, { value: staged, seen });
  }
  return next;
}

/**
 * `draft` with the user's choice of `value` for `setting`, as `stage` stages it, but the default's
 * value chosen on a rule at its default is no change: the rule keeps following the default rather
 * than being set here to the same value. Only a choice reads it so: Undo stages what held
 * (`stage`), which may be a value set here that equals the default.
 */
export function choose(draft: Draft, setting: Setting, value: SettingValue): Draft {
  const keepsTheDefault = isLayered(setting.key) && setting.source === "default" && value !== null && value === setting.live;
  return stage(draft, setting, keepsTheDefault ? null : value);
}

export type Change = {
  key: SettingKey;
  section: SectionId;
  label: string;
  /** What held when it was staged, in words. */
  from: string;
  /** The staged value, in words. */
  to: string;
  /** What Apply does beyond the value, where it does: the gateway's listener and sockets. */
  consequence: string | null;
  /** What holds now, in words, when it moved since the change was staged; Apply still sends the staged value. */
  elsewhere: string | null;
  /** Its setting went away (a repository or a machine left): it no longer applies and is never sent. */
  gone: boolean;
};

/**
 * The draft's changes against `view`: those of a setting it has, in the registry's order, then
 * those whose setting went away.
 */
export function changesOf(view: SettingsView, draft: Draft): Change[] {
  const settings = settingsOf(view);
  const present = settings.flatMap((setting): Change[] => {
    const entry = draft.get(setting.key);
    if (entry === undefined) {
      return [];
    }
    const now = currentOf(setting);
    const words = setting.change?.(entry.seen, entry.value) ?? { from: setting.show(entry.seen), to: setting.show(entry.value) };
    return [
      {
        key: setting.key,
        section: setting.section,
        label: setting.label,
        from: words.from,
        to: words.to,
        // No staged setting has a consequence to name since the Remote HUD's toggle and port went (P6 D7, D10):
        // pair by itself closes no socket.
        consequence: null,
        elsewhere: now === entry.seen ? null : setting.show(now),
        gone: false,
      },
    ];
  });
  const known = new Set(settings.map((setting) => setting.key));
  const gone = [...draft].flatMap(([key, entry]): Change[] => {
    const descriptor = descriptorOf(key);
    if (known.has(key) || descriptor === null) {
      return [];
    }
    const { section, label, show } = descriptor;
    return [{ key, section, label, from: show(entry.seen), to: show(entry.value), consequence: null, elsewhere: null, gone: true }];
  });
  return [...present, ...gone];
}

/**
 * Why `value` cannot be staged for `setting`, or null: a rule only its own values or its default, and on a remote tab only what it was offered
 * (the engine's refusal of a raised bound or of the access, Task 10). A field's raw text is taken too.
 */
export function refusal(setting: Setting, value: SettingValue): string | null {
  // Agents at once on a machine, 1 to 4; a threshold, a whole number from 1 to 100 (Use default: its default).
  const limit = value === null ? null : limitsRefusal(setting.key, stagedOf(setting, value));
  if (limit !== null) {
    return limit;
  }
  // A Setup row: what a remote tab may not change, then its own rule (a command the engine refuses, a blank word).
  const setup = setupRefusal(setting, value) ?? flowRefusal(setting, value) ?? mineRefusal(setting, value);
  if (setup !== null) {
    return setup;
  }
  const rule = repoKeyOf(setting.key)?.rule;
  if (rule !== undefined && value !== null && !(REPO_SETTING_VALUES[rule] as readonly unknown[]).includes(value)) {
    return `Not a value of ${setting.label}.`;
  }
  // A remote tab's offer (`repoOffer`): what it was not offered the engine refuses, in these words.
  const { offer } = setting;
  if (rule !== undefined && offer !== undefined && !(value === null ? offer.useDefault : offer.values.includes(value))) {
    return value === null ? REMOTE_DEFAULT_LINE : REMOTE_RAISE_REFUSAL;
  }
  return null;
}
