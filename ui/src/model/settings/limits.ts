/**
 * Settings' Limits and usage (board 5.16, user-flow P3 Task 17, D10, D16): agents at once per machine (each host's
 * `HostSettings.agentsAtOnce`, sent whole in one `hosts.set`, desktop only: §10 rule 7), builds at once and model calls
 * at once per machine (bounded resources: `HostSettings.buildsAtOnce`, Auto or 1 to 8, and `callsAtOnce`, 1 to 8, in
 * the same `hosts.set`), the two usage meters of the
 * agent tool's plan (`workspace.usage`), the three usage rules (`settings.usageRules`, a `settings` doc: "Ask me before a
 * start when the week is above 80 %", issue #96's "Start no new Item when the five hours are above 80 %" and "Hold all starts above 95 %", each with its own on tick; null turns a rule
 * off), the rate card's threshold (`settings.rateAskAbove`, spec §5.4: "Rate these N Items?" above it, 10 by default),
 * the rating Questions at once (`settings.questionsAtOnce`, issue #13: a batch holds at most this many open rating
 * Questions, its ratings in flight counted with them, before it rates more; 4 by default), keep worktrees after merge
 * (`settings.keepWorktrees`, issue #114: on, a merge keeps every worktree of the Item and asks no clean-up card; off by
 * default), agent tool hooks in Jarvis sessions (`settings.agentHooks`, issue #107: on, the agent tool's own hooks, such as
 * a plugin's review of each commit on a fixed top model, run in the sessions Jarvis starts; off by default, so no hook
 * makes a model call outside the limits), and "What holds work now" (the snapshot's `holds`). Every value waits for Apply (spec S2). Pure: no React, no
 * transport.
 */
import type { HoldLine } from "../../protocol/generated/HoldLine";
import type { HostView } from "../../protocol/generated/HostView";
import type { InboxDoc } from "../../protocol/generated/InboxDoc";
import type { InboxEntry } from "../../protocol/generated/InboxEntry";
import type { Usage } from "../../protocol/generated/Usage";
import type { UsageRules } from "../../protocol/generated/UsageRules";
import type { UsageWindow } from "../../protocol/generated/UsageWindow";
import { heldWord, type HeldReason } from "../held";
import { configsOf } from "../machines";
import { inboxDoc } from "../inboxDocs";
import { byTaking } from "../question";
import { maySend } from "../role";
import { clockTime } from "../time";
import type { ApplyStep } from "./apply";
import type { Descriptor, Setting, SettingKey, SettingValue } from "./settings";
import type { SettingsView } from "./view";

/** Agents at once on a machine: 1 to 4, 2 by default (the engine's `HostSettings::agents_at_once`). */
export const MIN_AGENTS = 1;
export const MAX_AGENTS = 4;
export const DEFAULT_AGENTS = 2;

/** Builds at once and model calls at once on a machine (bounded resources): 1 to 8; builds' Auto is null. */
export const MIN_PLACES = 1;
export const MAX_PLACES = 8;
export const DEFAULT_CALLS = 4;

/** The three usage rules, by their wire names. */
export type UsageRule = keyof UsageRules;

export const USAGE_RULES: readonly UsageRule[] = ["askAbove", "holdNewAbove", "holdAbove"];

/**
 * Each rule's default threshold (D16): the week's 80 % asks first, either window's 95 % holds every start; issue #96: the
 * five hours' 80 % holds the Items that never started.
 */
export const USAGE_RULE_DEFAULTS: Readonly<Record<UsageRule, number>> = { askAbove: 80, holdNewAbove: 80, holdAbove: 95 };

/** Each rule's words, as board 5.16 draws its row ("… [80] %"), and its short name for Changed and Search. */
export const USAGE_RULE_WORDS: Readonly<Record<UsageRule, { lead: string; name: string }>> = {
  askAbove: { lead: "Ask me before a start when the week is above", name: "Ask before a start" },
  holdNewAbove: { lead: "Start no new Item when the five hours are above", name: "Hold new Items" },
  holdAbove: { lead: "Hold all starts above", name: "Hold all starts" },
};

/**
 * The help of Limits and usage's rows (issue #6), as the engine holds a start (`dispatch::Places`, `routing::window`,
 * `rules::usage_hold`, `start_card::ask_rate`).
 */
export const LIMITS_HELP = {
  agents: "How many agents run at the same time on this machine, from 1 to 4. A start waits until both its batch and this machine have a free place. Example: 2 on a laptop you also work on.",
  builds:
    "How many builds run at the same time on this machine: checks, your own commands, automated QA runs and agents that work. Auto is the machine's memory divided by 4 GB, from 1 to 8. A build that finds no free place waits: BUILD PLACE. Example: Auto.",
  calls:
    "How many one-shot model calls run at the same time on this machine: reviews, the QA author, the plan reviewer, the design check, setup reads and issue drafts. From 1 to 8. A call that finds no free place waits: MODEL PLACE. Example: 4.",
  askAbove: "Above this share of the week's usage, every start asks you first with a usage card. Jarvis reads the usage from the agent tool's own calls. Example: 80 %.",
  holdNewAbove:
    "Above this share of the five-hour usage window, an Item that has not started waits with no card, so the usage that is left goes to the work already on its way to a PR. Started Items go on until the hold rule. Example: 80 %.",
  holdAbove:
    "Above this share of either usage window, five hours or seven days, starts wait with no card, and so do the one-shot calls such as ratings and reviews. They go on once the usage drops. Example: 95 %.",
  rateAskAbove:
    "When a batch would rate more Items than this, it asks you first: Rate these Items?, with Rate 10 (the first ones, the next as they start), Rate all or Not now. Each rating is a call of the agent tool. Example: 10.",
  questionsAtOnce:
    "How many rating questions of a batch may wait for you at the same time. A batch rates its next Items only while fewer wait, and a rating on its way counts as one. Example: 4.",
  keepWorktrees:
    "After a PR merges, Jarvis keeps the Item's worktrees and asks no clean-up question. Off: it removes a worktree with nothing left in it and asks Keep or Remove only about work that is not pushed. Example: on while you look at merged work by hand.",
  agentHooks:
    "Lets the agent tool's own hooks run in the sessions Jarvis starts, as they do in yours. A hook, such as a plugin that reviews each commit, can make model calls of its own that the limits and the usage rules do not see. Off: every session Jarvis starts runs with hooks off; one-shot calls such as ratings never run them. Example: on for a formatter hook you rely on.",
} as const;

/** Why a threshold is refused: the meters count 0 to 100. */
export const THRESHOLD_RANGE = "A whole number from 1 to 100.";

/** The rate card's threshold (spec §5.4, "the number is a setting"): above this many Items to rate, a batch asks first. */
export const DEFAULT_RATE_ASK_ABOVE = 10;
export const MIN_RATE_ASK_ABOVE = 1;
export const MAX_RATE_ASK_ABOVE = 999;

/** Why the rate card's threshold is refused: the engine's `settings` doc takes 1 to 999. */
export const RATE_ASK_RANGE = `A whole number from ${MIN_RATE_ASK_ABOVE} to ${MAX_RATE_ASK_ABOVE}.`;

/** The rating Questions at once (issue #13): a batch's open rating Questions, its ratings in flight with them. */
export const DEFAULT_QUESTIONS_AT_ONCE = 4;
export const MIN_QUESTIONS_AT_ONCE = 1;
export const MAX_QUESTIONS_AT_ONCE = 20;

/** Why the rating Questions at once are refused: the engine's `settings` doc takes 1 to 20. */
export const QUESTIONS_RANGE = `A whole number from ${MIN_QUESTIONS_AT_ONCE} to ${MAX_QUESTIONS_AT_ONCE}.`;

/** Why agents at once is refused: the engine's `hosts.set` takes 1 to 4. */
export const AGENTS_RANGE = `From ${MIN_AGENTS} to ${MAX_AGENTS} agents at once.`;

/** Why builds at once is refused: the engine's `hosts.set` takes Auto or 1 to 8. */
export const BUILDS_RANGE = `Auto, or from ${MIN_PLACES} to ${MAX_PLACES} builds at once.`;

/** Why model calls at once is refused: the engine's `hosts.set` takes 1 to 8. */
export const CALLS_RANGE = `From ${MIN_PLACES} to ${MAX_PLACES} model calls at once.`;

const CRUMB = "LIMITS AND USAGE";
const AGENTS_PREFIX = "agents:";
const BUILDS_PREFIX = "builds:";
const CALLS_PREFIX = "calls:";
const RULE_PREFIX = "usage.";

/** The key of agents at once on machine `host`. */
export const agentsKey = (host: string): SettingKey => `${AGENTS_PREFIX}${host}`;

/** The machine an agents key names; null for another key. */
export function agentsHostOf(key: SettingKey): string | null {
  return key.startsWith(AGENTS_PREFIX) && key.length > AGENTS_PREFIX.length ? key.slice(AGENTS_PREFIX.length) : null;
}

/** The key of builds at once on machine `host` (bounded resources): a number, or null for Auto. */
export const buildsKey = (host: string): SettingKey => `${BUILDS_PREFIX}${host}`;

/** The key of model calls at once on machine `host` (bounded resources). */
export const callsKey = (host: string): SettingKey => `${CALLS_PREFIX}${host}`;

/** The machine and limit a machine's key names (agents, builds or model calls at once); null for another key. */
function machineKeyOf(key: SettingKey): { host: string; limit: "agentsAtOnce" | "buildsAtOnce" | "callsAtOnce" } | null {
  for (const [prefix, limit] of [
    [AGENTS_PREFIX, "agentsAtOnce"],
    [BUILDS_PREFIX, "buildsAtOnce"],
    [CALLS_PREFIX, "callsAtOnce"],
  ] as const) {
    if (key.startsWith(prefix) && key.length > prefix.length) {
      return { host: key.slice(prefix.length), limit };
    }
  }
  return null;
}

/** "Auto" for builds at once's Auto (null), else the number. */
export function buildsWords(value: SettingValue): string {
  return value === null ? "Auto" : String(value);
}

/** Builds at once on its stepper: Auto (null) is its first value, 0, before 1 … 8 (boards 3.9, 5.16). */
export function buildsStepOf(value: number | null): number {
  return value ?? 0;
}

/** The stepper's value as builds at once: 0 is Auto (null). */
export function buildsOfStep(step: number): number | null {
  return step === 0 ? null : step;
}

/** The stepper's words for builds at once: Auto shows its number, "Auto (3)", from the machine's memory (`auto`). */
export function buildsWordsWith(auto: number): (step: number) => string {
  return (step) => (step === 0 ? `Auto (${String(auto)})` : String(step));
}

/** Board 3.9's hint beside builds at once: its values, or at 1 what − gives. */
export function buildsHint(value: number | null, auto: number): string {
  return value === MIN_PLACES ? `at 1, − gives Auto (${String(auto)})` : `Auto, ${String(MIN_PLACES)} … ${String(MAX_PLACES)}`;
}

/** Board 5.16's note under builds and model calls at once. */
export const PLACES_NOTE = "Builds at once: Auto, 1 … 8. Auto shows its number (memory ÷ 4 GB). At 1, − goes back to Auto. Model calls at once: 1 to 8.";

/** The key of a rule's on tick. */
export const ruleOnKey = (rule: UsageRule): SettingKey => `${RULE_PREFIX}${rule}.on`;

/** The key of a rule's threshold, in percent. */
export const ruleAtKey = (rule: UsageRule): SettingKey => `${RULE_PREFIX}${rule}`;

/** The key of the rate card's threshold (`settings.rateAskAbove`). */
export const RATE_ASK_KEY: SettingKey = `${RULE_PREFIX}rateAskAbove`;

/** The key of the rating Questions at once (`settings.questionsAtOnce`, issue #13). */
export const QUESTIONS_KEY: SettingKey = `${RULE_PREFIX}questionsAtOnce`;

/** The rule and part a usage key names; null for another key. */
function ruleKeyOf(key: SettingKey): { rule: UsageRule; part: "on" | "at" } | null {
  for (const rule of USAGE_RULES) {
    if (key === ruleOnKey(rule)) {
      return { rule, part: "on" };
    }
    if (key === ruleAtKey(rule)) {
      return { rule, part: "at" };
    }
  }
  return null;
}

/** The key of keep worktrees after merge (`settings.keepWorktrees`, issue #114). */
export const KEEP_WORKTREES_KEY: SettingKey = "workspace.keepWorktrees";

/** The key of agent tool hooks in Jarvis sessions (`settings.agentHooks`, issue #107). */
export const AGENT_HOOKS_KEY: SettingKey = "workspace.agentHooks";

/** Whether `key` is a threshold's: a field's text for it is staged as its number (`NUMBER_KEYS`). */
export const THRESHOLD_KEYS: readonly SettingKey[] = [...USAGE_RULES.map(ruleAtKey), RATE_ASK_KEY, QUESTIONS_KEY];

const percent = (value: SettingValue) => `${String(value)} %`;

/** What a limits key says of its setting with no view: a machine gone from the list still reads. */
export function limitsDescriptorOf(key: SettingKey): Descriptor | null {
  const host = agentsHostOf(key);
  if (host !== null) {
    return {
      section: "limits",
      crumb: CRUMB,
      label: `Agents at once on ${host}`,
      keywords: ["agents", "at once", "machine", "workers", host, LIMITS_HELP.agents],
      help: LIMITS_HELP.agents,
      fallback: DEFAULT_AGENTS,
      show: (value) => String(value),
    };
  }
  const machine = machineKeyOf(key);
  if (machine?.limit === "buildsAtOnce") {
    return {
      section: "limits",
      crumb: CRUMB,
      label: `Builds at once on ${machine.host}`,
      keywords: ["builds", "checks", "at once", "machine", "memory", "auto", machine.host, LIMITS_HELP.builds],
      help: LIMITS_HELP.builds,
      fallback: null,
      show: buildsWords,
    };
  }
  if (machine?.limit === "callsAtOnce") {
    return {
      section: "limits",
      crumb: CRUMB,
      label: `Model calls at once on ${machine.host}`,
      keywords: ["model", "calls", "reviews", "at once", "machine", machine.host, LIMITS_HELP.calls],
      help: LIMITS_HELP.calls,
      fallback: DEFAULT_CALLS,
      show: (value) => String(value),
    };
  }
  if (key === RATE_ASK_KEY) {
    return {
      section: "limits",
      crumb: CRUMB,
      label: "Ask before rating more than",
      keywords: ["rate", "rating", "items", "usage", "ask", "source", LIMITS_HELP.rateAskAbove],
      help: LIMITS_HELP.rateAskAbove,
      fallback: DEFAULT_RATE_ASK_ABOVE,
      show: (value) => `${String(value)} Items`,
    };
  }
  if (key === QUESTIONS_KEY) {
    return {
      section: "limits",
      crumb: CRUMB,
      label: "Rating questions at once",
      keywords: ["rate", "rating", "questions", "wave", "batch", "at once", LIMITS_HELP.questionsAtOnce],
      help: LIMITS_HELP.questionsAtOnce,
      fallback: DEFAULT_QUESTIONS_AT_ONCE,
      show: (value) => String(value),
    };
  }
  if (key === KEEP_WORKTREES_KEY) {
    return {
      section: "limits",
      crumb: CRUMB,
      label: "Keep worktrees after merge",
      keywords: ["worktree", "clean up", "merge", "keep", "remove", LIMITS_HELP.keepWorktrees],
      help: LIMITS_HELP.keepWorktrees,
      fallback: false,
      show: (value) => (value === true ? "on" : "off"),
    };
  }
  if (key === AGENT_HOOKS_KEY) {
    return {
      section: "limits",
      crumb: CRUMB,
      label: "Agent tool hooks in Jarvis sessions",
      keywords: ["hooks", "plugin", "agent tool", "claude", "review", "spending", LIMITS_HELP.agentHooks],
      help: LIMITS_HELP.agentHooks,
      fallback: false,
      show: (value) => (value === true ? "on" : "off"),
    };
  }
  const named = ruleKeyOf(key);
  if (named === null) {
    return null;
  }
  const { lead, name } = USAGE_RULE_WORDS[named.rule];
  const help = LIMITS_HELP[named.rule];
  return named.part === "on"
    ? { section: "limits", crumb: CRUMB, label: name, keywords: ["usage", "rule", "week", lead, help], help, fallback: true, show: (value) => (value === true ? "on" : "off") }
    : { section: "limits", crumb: CRUMB, label: `${name} above`, keywords: ["usage", "rule", "percent", "week", lead, help], help, fallback: USAGE_RULE_DEFAULTS[named.rule], show: percent };
}

/**
 * The usage rules that hold now: the newest `settings` doc's (`byTaking`, the one the engine took last; the inbox slice
 * keeps the newest only), each rule as it names it; no doc, or one with none, is the defaults.
 */
export function usageRulesOf(inbox: readonly InboxEntry[]): UsageRules {
  const newest = inbox.filter((entry) => entry.kind === "settings").toSorted(byTaking).at(-1);
  return newest?.kind === "settings" && newest.usageRules !== undefined
    ? // A doc stored before issue #96 has no `holdNewAbove`: it reads the default, as the engine reads it.
      { ...USAGE_RULE_DEFAULTS, ...newest.usageRules }
    : { ...USAGE_RULE_DEFAULTS };
}

/** The rate card's threshold that holds now: the newest `settings` doc's `rateAskAbove` (a whole layer: absent is the default). */
export function rateAskAboveOf(inbox: readonly InboxEntry[]): number {
  const newest = inbox.filter((entry) => entry.kind === "settings").toSorted(byTaking).at(-1);
  return newest?.kind === "settings" && newest.rateAskAbove !== undefined ? newest.rateAskAbove : DEFAULT_RATE_ASK_ABOVE;
}

/** The rating Questions at once that hold now (issue #13): the newest `settings` doc's `questionsAtOnce`, else 4. */
export function questionsAtOnceOf(inbox: readonly InboxEntry[]): number {
  const newest = inbox.filter((entry) => entry.kind === "settings").toSorted(byTaking).at(-1);
  return newest?.kind === "settings" && newest.questionsAtOnce !== undefined ? newest.questionsAtOnce : DEFAULT_QUESTIONS_AT_ONCE;
}

/** Keep worktrees after merge that holds now (issue #114): the newest `settings` doc's `keepWorktrees`, else off. */
export function keepWorktreesOf(inbox: readonly InboxEntry[]): boolean {
  const newest = inbox.filter((entry) => entry.kind === "settings").toSorted(byTaking).at(-1);
  return newest?.kind === "settings" && newest.keepWorktrees === true;
}

/** Agent tool hooks in Jarvis sessions that hold now (issue #107): the newest `settings` doc's `agentHooks`, else off. */
export function agentHooksOf(inbox: readonly InboxEntry[]): boolean {
  const newest = inbox.filter((entry) => entry.kind === "settings").toSorted(byTaking).at(-1);
  return newest?.kind === "settings" && newest.agentHooks === true;
}

/** A setting whose source is its value: the default when it equals it (a host's number and a rule have no layer). */
function valued(key: SettingKey, live: SettingValue): Setting[] {
  const descriptor = limitsDescriptorOf(key);
  return descriptor === null ? [] : [{ key, ...descriptor, live, source: live === descriptor.fallback ? "default" : "set" }];
}

/**
 * Limits and usage's settings now, on a desktop: agents at once on each machine, then each rule's tick and threshold (a
 * remote tab reads both, §10 rule 7, Ruling R30). A rule that is off shows its default threshold.
 */
export function limitsSettingsOf(view: Pick<SettingsView, "hosts" | "inbox" | "role">): Setting[] {
  const machines = maySend(view.role, "hosts.set") ? view.hosts.flatMap((host) => valued(agentsKey(host.name), host.settings.agentsAtOnce ?? DEFAULT_AGENTS)) : [];
  // Bounded resources: builds at once (null: Auto) and model calls at once, each machine's, in the same `hosts.set`.
  const places = maySend(view.role, "hosts.set")
    ? view.hosts.flatMap((host) => [...valued(buildsKey(host.name), host.settings.buildsAtOnce ?? null), ...valued(callsKey(host.name), host.settings.callsAtOnce ?? DEFAULT_CALLS)])
    : [];
  const rules = usageRulesOf(view.inbox);
  // Ruling R30: the usage rules are limits, which a remote device may not raise (§10 rule 7): set at the desktop.
  const ruleSettings = view.role !== "desktop" ? [] : USAGE_RULES.flatMap((rule) => {
    const at = rules[rule];
    return [...valued(ruleOnKey(rule), at !== null), ...valued(ruleAtKey(rule), at ?? USAGE_RULE_DEFAULTS[rule])];
  });
  // The rate card's threshold is a usage limit too (spec §5.4, §10 rule 7): set at the desktop.
  const rateSetting = view.role !== "desktop" ? [] : valued(RATE_ASK_KEY, rateAskAboveOf(view.inbox));
  // So are the rating Questions at once (issue #13): the same doc's.
  const questionsSetting = view.role !== "desktop" ? [] : valued(QUESTIONS_KEY, questionsAtOnceOf(view.inbox));
  // Keep worktrees after merge (issue #114) rides in the same doc, which only the desktop sends (`protocol::gate`).
  const keepSetting = view.role !== "desktop" ? [] : valued(KEEP_WORKTREES_KEY, keepWorktreesOf(view.inbox));
  // So do agent tool hooks in Jarvis sessions (issue #107): turning them on lets a hook spend outside the limits.
  const hooksSetting = view.role !== "desktop" ? [] : valued(AGENT_HOOKS_KEY, agentHooksOf(view.inbox));
  return [...machines, ...places, ...ruleSettings, ...rateSetting, ...questionsSetting, ...keepSetting, ...hooksSetting];
}

/** Why `value` cannot be staged for a limits setting, or null (null too for any other key). */
export function limitsRefusal(key: SettingKey, value: SettingValue): string | null {
  if (agentsHostOf(key) !== null) {
    return typeof value === "number" && Number.isInteger(value) && value >= MIN_AGENTS && value <= MAX_AGENTS ? null : AGENTS_RANGE;
  }
  const machine = machineKeyOf(key);
  const placesFit = typeof value === "number" && Number.isInteger(value) && value >= MIN_PLACES && value <= MAX_PLACES;
  if (machine?.limit === "buildsAtOnce") {
    return value === null || placesFit ? null : BUILDS_RANGE;
  }
  if (machine?.limit === "callsAtOnce") {
    return placesFit ? null : CALLS_RANGE;
  }
  if (ruleKeyOf(key)?.part === "at") {
    return typeof value === "number" && Number.isInteger(value) && value >= 1 && value <= 100 ? null : THRESHOLD_RANGE;
  }
  if (key === RATE_ASK_KEY) {
    return typeof value === "number" && Number.isInteger(value) && value >= MIN_RATE_ASK_ABOVE && value <= MAX_RATE_ASK_ABOVE ? null : RATE_ASK_RANGE;
  }
  if (key === QUESTIONS_KEY) {
    return typeof value === "number" && Number.isInteger(value) && value >= MIN_QUESTIONS_AT_ONCE && value <= MAX_QUESTIONS_AT_ONCE ? null : QUESTIONS_RANGE;
  }
  return null;
}

/**
 * Apply's limits steps: one `hosts.set` with the whole list, each staged machine's agents at once, builds at once and
 * model calls at once over the snapshot's (`configsOf`), then one `settings` doc with the three rules, the rate card's threshold, the rating Questions at once,
 * keep worktrees after merge and agent tool hooks in Jarvis sessions, the staged parts over what holds (`usageRulesOf`,
 * `rateAskAboveOf`, `questionsAtOnceOf`, `keepWorktreesOf`, `agentHooksOf`). A key whose
 * machine went away is never sent; a remote tab sends no `hosts.set` (it has no such key).
 */
export function limitsApplySteps(view: SettingsView, staged: readonly { setting: Setting; value: SettingValue }[], now: number): ApplyStep[] {
  const machines = staged.flatMap(({ setting, value }) => {
    const machine = machineKeyOf(setting.key);
    // Builds at once's Auto is null; every other machine limit is a number.
    const fits = typeof value === "number" || (value === null && machine?.limit === "buildsAtOnce");
    return machine === null || !fits ? [] : [{ key: setting.key, ...machine, value }];
  });
  const hostsStep: ApplyStep[] =
    machines.length === 0
      ? []
      : [
          {
            keys: machines.map(({ key }) => key),
            send: {
              kind: "request",
              request: {
                type: "hosts.set",
                hosts: configsOf(view.hosts).map((config) => {
                  const changes = Object.fromEntries(machines.filter(({ host }) => host === config.name).map(({ limit, value }) => [limit, value]));
                  return Object.keys(changes).length === 0 ? config : { ...config, settings: { ...config.settings, ...changes } };
                }),
              },
            },
          },
        ];
  const rules = staged.flatMap(({ setting, value }) => {
    const named = ruleKeyOf(setting.key);
    return named === null ? [] : [{ key: setting.key, ...named, value }];
  });
  const rate = staged.find(({ setting }) => setting.key === RATE_ASK_KEY);
  const questions = staged.find(({ setting }) => setting.key === QUESTIONS_KEY);
  const keep = staged.find(({ setting }) => setting.key === KEEP_WORKTREES_KEY);
  const hooks = staged.find(({ setting }) => setting.key === AGENT_HOOKS_KEY);
  if (rules.length === 0 && rate === undefined && questions === undefined && keep === undefined && hooks === undefined) {
    return hostsStep;
  }
  const live = usageRulesOf(view.inbox);
  const usageRules = Object.fromEntries(
    USAGE_RULES.map((rule) => {
      const on = rules.find((each) => each.rule === rule && each.part === "on")?.value ?? live[rule] !== null;
      const at = rules.find((each) => each.rule === rule && each.part === "at")?.value ?? live[rule] ?? USAGE_RULE_DEFAULTS[rule];
      return [rule, on === true && typeof at === "number" ? at : null];
    }),
  ) as UsageRules;
  // The doc is a whole layer (the engine's `protocol::gate`): it carries the rate card's threshold that holds too, left
  // out only at its default, so a rules change never resets it, nor a threshold change the rules.
  const rateAskAbove = typeof rate?.value === "number" ? rate.value : rateAskAboveOf(view.inbox);
  const questionsAtOnce = typeof questions?.value === "number" ? questions.value : questionsAtOnceOf(view.inbox);
  const keepWorktrees = typeof keep?.value === "boolean" ? keep.value : keepWorktreesOf(view.inbox);
  const agentHooks = typeof hooks?.value === "boolean" ? hooks.value : agentHooksOf(view.inbox);
  const doc = inboxDoc<Extract<InboxDoc, { kind: "settings" }>>(
    {
      kind: "settings",
      usageRules,
      ...(rateAskAbove === DEFAULT_RATE_ASK_ABOVE ? {} : { rateAskAbove }),
      ...(questionsAtOnce === DEFAULT_QUESTIONS_AT_ONCE ? {} : { questionsAtOnce }),
      // Off is the default: left out, as the engine reads an absent one.
      ...(keepWorktrees ? { keepWorktrees } : {}),
      ...(agentHooks ? { agentHooks } : {}),
    },
    now,
  );
  const keys = [...rules.map(({ key }) => key), ...(rate === undefined ? [] : [RATE_ASK_KEY]), ...(questions === undefined ? [] : [QUESTIONS_KEY]), ...(keep === undefined ? [] : [KEEP_WORKTREES_KEY]), ...(hooks === undefined ? [] : [AGENT_HOOKS_KEY])];
  return [...hostsStep, { keys, send: { kind: "doc", doc } }];
}

/** One usage meter (board 5.16): its window's name, the percent used (null: unknown) and when it resets (or why not). */
export type UsageMeter = { label: "5 hours" | "7 days"; percent: number | null; resets: string };

/** What a meter's second line says when the usage cannot be read (board 5.16 FAILS; the meter itself says "unknown"). */
export const UNREAD = "The usage cannot be read: the rules hold nothing.";

/** "today 14:00" on `now`'s day, else "Wed 07:36". */
function resetWords(iso: string, now: number): string {
  const day = (time: number) => new Date(time).toDateString();
  const weekday = new Date(iso).toLocaleDateString("en-US", { weekday: "short" });
  return `resets ${day(Date.parse(iso)) === day(now) ? "today" : weekday} ${clockTime(iso)}`;
}

/** A window as its meter: a reset that has passed since the reading reads 0 % ("reset"), as the reactor's line does. */
function meterOf(label: UsageMeter["label"], window: UsageWindow | null | undefined, now: number): UsageMeter {
  if (window === null || window === undefined || !Number.isFinite(window.usedPercentage)) {
    return { label, percent: null, resets: UNREAD };
  }
  if (Date.parse(window.resetsAt) <= now) {
    return { label, percent: 0, resets: "reset" };
  }
  return { label, percent: Math.min(100, Math.max(0, window.usedPercentage)), resets: resetWords(window.resetsAt, now) };
}

/** The two meters of `usage` (`workspace.usage`) at `now`; while one cannot be read its line says the rules hold nothing. */
export function usageMeters(usage: Usage | null, now: number): [UsageMeter, UsageMeter] {
  return [meterOf("5 hours", usage?.fiveHour, now), meterOf("7 days", usage?.sevenDay, now)];
}

/**
 * One row of "What holds work now" (board 5.16): the held Item's number and title, its batch's name, why as the board's
 * short word (`word`, Ruling R43), and the engine's sentence for it (`reason`, Task 17 M1).
 */
export type HoldRow = { item: string; n: string; title: string; batch: string | null; word: HeldReason; reason: string; repo: string | null };

/**
 * The snapshot's `holds` as rows, in its order: each Item's number and title, its batch's name (`loose` for an Item in
 * no batch), the board's word for the engine's reason and the engine's sentence. A line of an Item the HUD does not
 * hold shows its id.
 */
export function holdRows(view: Pick<SettingsView, "holds" | "items" | "batchNames">): HoldRow[] {
  return view.holds.map(({ item, reason, wait }: HoldLine) => {
    const held = view.items.find((each) => each.id === item);
    const batch = held === undefined ? null : held.batch ? (view.batchNames[held.batch] ?? held.batch) : "loose";
    return { item, n: held === undefined ? item : `#${String(held.n)}`, title: held?.title ?? "", batch, word: heldWord(wait), reason, repo: held?.repo ?? null };
  });
}

/** Agents at once over every machine: the rail's line ("3 agents at once"). */
export function agentsOverMachines(hosts: readonly Pick<HostView, "settings">[]): number {
  return hosts.reduce((sum, host) => sum + (host.settings.agentsAtOnce ?? DEFAULT_AGENTS), 0);
}
