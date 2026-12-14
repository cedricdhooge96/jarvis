/**
 * Settings' registry of settings (spec §5): every value that waits for Apply, by a key that names its
 * section with no view, so a staged change whose setting went away still reads. A repository's two model bounds (a `repoSettings` doc), the Remote HUD's
 * "pair by itself" (`gateway.set`, D7: turning it on and off are actions, not settings), each repository's Setup rows (a `repoSetup` doc, `setupRows.ts`), and Limits and usage's
 * agents at once per machine (`hosts.set`) and usage rules (a `settings` doc, `limits.ts`). No control lives
 * here (spec S10): a section owns its widgets.
 * Pure: no React, no transport.
 */
import type { ClassLabels } from "../../protocol/generated/ClassLabels";
import { REPO_DEFAULTS, REPO_SETTING_VALUES, REPO_SETTING_KEYS, repoOffer, repoRowsOf, type RepoSettingKey } from "../repoSettings";
import { maySend } from "../role";
import { limitsDescriptorOf, limitsSettingsOf, THRESHOLD_KEYS } from "./limits";
import { tierWords } from "../tiers";
import type { SectionId } from "./sections";
import { flowDescriptorOf, flowScopeOf, flowSettingsOf, isPromptKey, layerKeyOf, MY_DEFAULTS, sameFlowValue, samePromptValue, sameWhole } from "./flows";
import { mineDescriptorOf, mineKeyOf, mineSettingsOf } from "./myDefaults";
import { sameSetupValue, setupDescriptorOf, setupKeyOf, setupSettingsOf, type SetupOrigin } from "./setupRows";
import type { SettingsView } from "./view";
import type { ChangedBy } from "../remoteChanges";

/**
 * A setting's key: `repo:<owner/name>:<rule>`,
 * `setup:<owner/name>:<row>` (a Setup row, `setupRows.ts`), `agents:<machine>` and `usage.<rule>[.on]` (`limits.ts`),
 * `remote.pairByItself`, `remote.devicesChangeWhatRuns`.
 */
export type SettingKey = string;

/** A setting's value; null is the default for a rule. */
export type SettingValue = string | number | boolean | null;

export type Setting = {
  key: SettingKey;
  /** Issue #10: the paired device that changed it last, and when (a Setup row's history); none for one no device changed. */
  changedBy?: ChangedBy;
  section: SectionId;
  /** Where it lives, as a Changed or Search row names it: "REPOSITORIES › acme/demo". */
  crumb: string;
  label: string;
  /** More words Search finds it by. */
  keywords: readonly string[];
  /** What it does, when Jarvis uses it, and an example (issue #6): its row's help, which a press opens; none for a row with none. */
  help?: string;
  /** What is true now: a rule's effective value. */
  live: SettingValue;
  /** Its default: a rule's, the Remote HUD's pair by itself on. */
  fallback: SettingValue;
  /** Whether `live` is the default or set: a rule by its layer, the others by their value. */
  source: "default" | "set";
  /** A value in words. */
  show(value: SettingValue): string;
  /**
   * A value as its row's mark says what a staged value replaced, where `show` says more: `short` ("3 checks") and
   * `whole` (each check), neither naming the source a Setup row's chip says (issue #5); none: `show` for both.
   */
  brief?(value: SettingValue): { short: string; whole: string };
  /**
   * The Apply bar's words for a change from `seen` to `value`, where `show` would read the same on both sides (a list
   * whose one entry changed inside: an own step's who decides, parity M1); none: `show` of each.
   */
  change?(seen: SettingValue, value: SettingValue): { from: string; to: string } | null;
  /**
   * What the HUD's role may stage for it, where that is less than every value: a remote tab's
   * repository setting (`repoOffer`: the bounds at or below what holds now). Absent: all, and Use default.
   */
  offer?: { values: readonly SettingValue[]; useDefault: boolean };
  /** A Setup row's: where its value comes from now, as its chip says (DEFAULT, FOUND, PROPOSED, SET HERE). */
  origin?: SetupOrigin;
  /** A Setup row's: where the value Reset goes back to comes from (the layer below), for a row whose parts each say where they come from (the Review group). */
  fallbackOrigin?: SetupOrigin;
  /** A line under the row that says a rule of its value (where a Review request flow's write may go to Automatic). */
  note?: string;
  /** A remote tab's step 2 rater: it may lower it, never raise it (the engine's `raises_the_rater`). */
  lowerOnly?: boolean;
  /** A value with no layer below it to go back to (a user flow's, D24): no Reset, no Use default. */
  noReset?: boolean;
  /**
   * A flow value the step cannot change (Rulings R7, R8: a fixed "who decides", If it fails on a step with no failure
   * path): its words why; the row shows the engine's value read only, never staged.
   */
  fixed?: string;
  /** A remote tab's own steps (D17): it may change their switches and choices, not what runs, nor add or delete one. */
  choicesOnly?: boolean;
  /**
   * A repository's whole flows layer (History's Restore, Import; user-flow P4 Task 15): no row of its own, so Changed
   * from default and Search list its values on their own rows, never it; the Apply bar shows it staged.
   */
  whole?: true;
};

/** What a key says of its setting with no view. */
export type Descriptor = Pick<Setting, "section" | "crumb" | "label" | "keywords" | "fallback" | "show" | "help">;

export const REMOTE_PAIR_BY_ITSELF_KEY = "remote.pairByItself";

/** Issue #10: "Paired devices can change commands and instructions", the desktop's switch (`gateway.set`'s `devicesChangeWhatRuns`). */
export const REMOTE_DEVICES_CHANGE_KEY = "remote.devicesChangeWhatRuns";

const REPO_PREFIX = "repo:";

/** The key of `repo`'s rule `rule`. */
export function repoKey(repo: string, rule: RepoSettingKey): SettingKey {
  return `${REPO_PREFIX}${repo}:${rule}`;
}

/** The repository and rule a `repo:<owner/name>:<rule>` key names, split at its last colon; null for another key. */
export function repoKeyOf(key: SettingKey): { repo: string; rule: RepoSettingKey } | null {
  const at = key.lastIndexOf(":");
  if (!key.startsWith(REPO_PREFIX) || at <= REPO_PREFIX.length) {
    return null;
  }
  const rule = REPO_SETTING_KEYS.find((each) => each === key.slice(at + 1));
  return rule === undefined ? null : { repo: key.slice(REPO_PREFIX.length, at), rule };
}

/**
 * Whether `key`'s setting is a layer's row, a repository's rule or Setup row: none staged for it is "back to the
 * layer below" (Use default, Reset), never a value of its own.
 */
export function isLayered(key: SettingKey): boolean {
  return repoKeyOf(key) !== null || setupKeyOf(key) !== null || flowScopeOf(key) !== null || mineKeyOf(key) !== null;
}

/** The repository a layer's key names (a rule's or a Setup row's); null for another key. */
export function layeredRepoOf(key: SettingKey): string | null {
  const flowScope = flowScopeOf(key);
  return repoKeyOf(key)?.repo ?? setupKeyOf(key)?.repo ?? (flowScope === null || flowScope === MY_DEFAULTS ? null : flowScope);
}

/** Whether two values of `key`'s setting are one: a Setup row's by its wire form (`sameSetupValue`), any other by `===`. */
export function sameValue(key: SettingKey, left: SettingValue, right: SettingValue): boolean {
  if (isPromptKey(key)) {
    return samePromptValue(left, right);
  }
  if (layerKeyOf(key) !== null) {
    return sameWhole(left, right);
  }
  return flowScopeOf(key) !== null || mineKeyOf(key) !== null ? sameFlowValue(left, right) : sameSetupValue(key, left, right);
}

/** The Workers' bounds' captions (spec §8.5), board 3.12's words, as My defaults names them (parity M4). */
const RULE_LABELS: { readonly [K in RepoSettingKey]: string } = {
  workerFloor: "Lowest model",
  workerCeiling: "Highest model",
};

/**
 * The Workers' bounds' help (issue #6), as `routing` and `dispatch` clamp a Tier: the rating picks a model and an effort,
 * the bounds clamp it at each start. My defaults' bounds read it too.
 */
export const RULE_HELP: { readonly [K in RepoSettingKey]: string } = {
  workerFloor: "The weakest model and effort a Worker of this repository starts on. Jarvis picks each Item's model and effort from its rating and raises it to this floor at each start. Example: haiku, medium.",
  workerCeiling:
    "The strongest model and effort any session of this repository runs on: a Worker, an agent, a reviewer or a one-shot call. Jarvis lowers each to it, and nothing goes past it. Example: opus, high.",
};

/** A setting's caption. */
export function ruleLabel(rule: RepoSettingKey): string {
  return RULE_LABELS[rule];
}

/** A setting's words for `value`: a ladder step in the provider's words (`classes`, the snapshot's; the wire's words without one). */
export function ruleWords(value: SettingValue, classes: ClassLabels | null): string {
  return tierWords(String(value), classes);
}

/** A setting's options as a choice shows them, in the wire order; `values` narrows them (a remote tab's offer). */
export function ruleOptions(rule: RepoSettingKey, classes: ClassLabels | null, values: readonly SettingValue[] = REPO_SETTING_VALUES[rule]): { value: string; label: string }[] {
  return (REPO_SETTING_VALUES[rule] as readonly string[]).filter((value) => values.includes(value)).map((value) => ({ value, label: ruleWords(value, classes) }));
}

/** Words Search finds a setting by beyond its label: its key and its values' words. */
function ruleKeywords(rule: RepoSettingKey, classes: ClassLabels | null): string[] {
  const values = (REPO_SETTING_VALUES[rule] as readonly SettingValue[]).map((value) => ruleWords(value, classes));
  const more: Record<RepoSettingKey, string[]> = {
    workerFloor: ["worker", "floor", "lowest", "tier", "model", "effort"],
    workerCeiling: ["worker", "ceiling", "highest", "tier", "model", "effort", "billing"],
  };
  return [rule, ...more[rule], ...values, RULE_HELP[rule]];
}

const REMOTE = "REMOTE HUD";

/** Pair by itself's help (issue #6), as `domain::tailnet` judges a join (D3). */
const PAIR_BY_ITSELF_HELP =
  "While it is on, a device that joins through Tailscale as your own Tailscale user pairs with no code. Any other device types the one-time code and waits for your PAIR. Example: your phone, signed in to your tailnet as you.";

/** Issue #10: what the switch lets a paired device change, and what it never does (`remote_edit::judge`). */
export const DEVICES_CHANGE_HELP =
  "While it is on, a paired device changes the Setup's commands, permissions and machines, and a flow's instructions, full prompts, review settings and own steps, as this desktop does. Each change names the device and shows a notice here with Revoke. Example: set the checks from your phone.";

// Limits and usage's settings (agents at once per machine, the usage rules) are `limits.ts`'s (P3 Task 17, board 5.16).
const FIXED: Readonly<Record<SettingKey, Descriptor>> = {
  // The engine's `PAIR_BY_ITSELF_DEFAULT` (Ruling P6-R1): on.
  [REMOTE_PAIR_BY_ITSELF_KEY]: {
    section: "remote",
    crumb: REMOTE,
    label: "Pair by itself",
    keywords: ["tailscale", "pair", "by itself", "phone", "devices", "remote", PAIR_BY_ITSELF_HELP],
    help: PAIR_BY_ITSELF_HELP,
    fallback: true,
    show: (value) => (value === true ? "on" : "off"),
  },
  // Issue #10: off by default (the engine's `Gateway::default`).
  [REMOTE_DEVICES_CHANGE_KEY]: {
    section: "remote",
    crumb: REMOTE,
    label: "Paired devices can change commands and instructions",
    keywords: ["remote", "phone", "devices", "commands", "instructions", "checks", "prompt", "allowed commands", DEVICES_CHANGE_HELP],
    help: DEVICES_CHANGE_HELP,
    fallback: false,
    show: (value) => (value === true ? "on" : "off"),
  },
};

/**
 * What `key` says of its setting: its section, crumb, label, keywords, default and words; null for
 * no setting's key. A model class or a ladder step reads in `classes`' words (the snapshot's), and
 * with none (a key whose setting went away) in the wire's.
 */
export function descriptorOf(key: SettingKey, classes: ClassLabels | null = null): Descriptor | null {
  const fixed = Object.hasOwn(FIXED, key) ? FIXED[key] : undefined;
  if (fixed !== undefined) {
    return fixed;
  }
  const setup = setupDescriptorOf(key) ?? limitsDescriptorOf(key) ?? flowDescriptorOf(key) ?? mineDescriptorOf(key);
  if (setup !== null) {
    return setup;
  }
  const named = repoKeyOf(key);
  if (named === null) {
    return null;
  }
  const { repo, rule } = named;
  return {
    section: "repositories",
    crumb: `REPOSITORIES › ${repo}`,
    label: ruleLabel(rule),
    keywords: ruleKeywords(rule, classes),
    help: RULE_HELP[rule],
    fallback: REPO_DEFAULTS[rule],
    show: (value) => (value === null ? `default (${ruleWords(REPO_DEFAULTS[rule], classes)})` : ruleWords(value, classes)),
  };
}

/** The setting of `key` from its live value and source, in `classes`' words. */
function settingOf(key: SettingKey, live: SettingValue, source: Setting["source"], classes: ClassLabels | null = null): Setting[] {
  const descriptor = descriptorOf(key, classes);
  return descriptor === null ? [] : [{ key, ...descriptor, live, source }];
}

/** A setting whose source is its value: the default when it equals it (no request unsets the gateway). */
function valued(key: SettingKey, live: SettingValue): Setting[] {
  return settingOf(key, live, live === descriptorOf(key)?.fallback ? "default" : "set");
}

/**
 * The settings `view` has now, in the rail's order: each repository `repoRowsOf` lists, its Setup rows (`setupSettingsOf`) then its two model bounds (a remote tab's with its `offer`); Limits and usage's
 * (`limitsSettingsOf`: agents at once per machine on a desktop, the usage rules); the Remote HUD's pair by itself only
 * for a role that may send `gateway.set`, with a gateway.
 */
export function settingsOf(view: SettingsView): Setting[] {
  // A view is one snapshot's (App derives it once per snapshot): its settings, every flow value of every repository
  // among them since user-flow P4, are derived once and read by the rail, the draft, Changed and Search alike.
  const cached = SETTINGS.get(view);
  if (cached !== undefined) {
    return cached;
  }
  const settings = derivedSettings(view);
  SETTINGS.set(view, settings);
  return settings;
}

/** Each view's settings, derived once (`settingsOf`). */
const SETTINGS = new WeakMap<SettingsView, Setting[]>();

function derivedSettings(view: SettingsView): Setting[] {
  const { gateway } = view;
  // Each repository's Setup rows, then its rules (the Setup tab's order, then the Models tab's).
  const rules = repoRowsOf(view.batchRepos, view.inbox, view.repos, view.myDefaults).flatMap((row) => [
    ...setupSettingsOf(view, row.repo),
    ...row.settings.flatMap((setting) =>
      settingOf(repoKey(row.repo, setting.key), setting.value, setting.source === "set here" ? "set" : "default", view.classes).map(
        (each): Setting => ({
          ...each,
          // Reset goes back one layer: My defaults' bound where it sets one (D16), else the default.
          fallback: row.below[setting.key],
          show: (value: SettingValue) => (value === null ? `${row.belowSource[setting.key]} (${ruleWords(row.below[setting.key], view.classes)})` : ruleWords(value, view.classes)),
          // Under a bound My defaults sets, the row says where each value comes from (board 3.11's chips), and Reset goes
          // back to My defaults' value; with no such layer it reads as before, default or set here, with Use default.
          ...(row.belowSource[setting.key] === "my default" ? { origin: SOURCE_ORIGINS[setting.source], fallbackOrigin: SOURCE_ORIGINS[row.belowSource[setting.key]] } : {}),
          // The desktop is offered every value; a remote tab what the engine takes from it (`repoOffer`).
          ...(view.role === "desktop" ? {} : { offer: repoOffer(view.role, setting.key, setting.value) as Setting["offer"] }),
        }),
      ),
    ),
    // The flows (the Flows tab, user-flow P4 Task 13).
    ...flowSettingsOf(view, row.repo),
  ]);
  const remote =
    gateway !== null && maySend(view.role, "gateway.set")
      ? [...valued(REMOTE_PAIR_BY_ITSELF_KEY, gateway.pairByItself), ...valued(REMOTE_DEVICES_CHANGE_KEY, gateway.devicesChangeWhatRuns)]
      : [];
  // My defaults (D23): its flows, then its mode, list and bounds.
  const mine = view.myDefaults === null ? [] : [...flowSettingsOf(view, MY_DEFAULTS), ...mineSettingsOf(view)];
  return [...rules, ...mine, ...limitsSettingsOf(view), ...remote];
}

/** A repository bound's chip by its source (board 3.11's "Where a value comes from"). */
const SOURCE_ORIGINS = {
  default: { source: "default", words: "Default" },
  "my default": { source: "my default", words: "My default" },
  "set here": { source: "set here", words: "Set here" },
} as const satisfies Record<string, SetupOrigin>;

/**
 * What a staged value must equal to be no change: a rule at its default is none (its layer leaves it
 * out), so a value set here that equals the default differs from it; any other setting is its live value.
 */
export function currentOf(setting: Setting): SettingValue {
  return isLayered(setting.key) && setting.source === "default" ? null : setting.live;
}

/** The settings whose value is a whole number: a field's text for one is staged as its number. */
export const NUMBER_KEYS: ReadonlySet<SettingKey> = new Set(THRESHOLD_KEYS);

/**
 * `value` as the draft holds it: none (Use default) stays none for a rule, and is the
 * default's value for the Remote HUD, which no request unsets; a
 * field's text of a whole number is that number for a number setting (what `refusal` passed is what
 * Apply sends).
 */
export function stagedOf(setting: Setting, value: SettingValue): SettingValue {
  if (value === null) {
    return isLayered(setting.key) ? null : setting.fallback;
  }
  return typeof value === "string" && NUMBER_KEYS.has(setting.key) && /^\d+$/.test(value.trim()) ? Number(value.trim()) : value;
}
