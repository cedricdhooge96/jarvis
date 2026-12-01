/**
 * Settings' Apply (spec §5): the draft as the requests that exist today, one step per target in a
 * fixed order, and the rule a step settles by. The engine answers `ok` to a doc it takes even when it
 * refuses a value (the doc's `note`), so a step settles on the snapshot, not on the reply.
 * Pure: no React, no transport.
 */
import type { InboxDoc } from "../../protocol/generated/InboxDoc";
import type { InboxEntry } from "../../protocol/generated/InboxEntry";
import type { Request } from "../../protocol/generated/Request";
import { inboxRepoSettings, repoRowsOf, withSetting, type RepoOverrides, type RepoSettingKey } from "../repoSettings";
import { scrubPrompts } from "../flowLayers";
import { flowScopeOf, holdsFlow, inboxFlows, isPromptKey, MY_DEFAULTS, promptIn, promptWasOf, stagedPrompt, promptFills, repoLayerWith, scopeFlows, stagedOf as stagedFlows, stagedWhole, withPrompt, type PromptFill } from "./flows";
import { myDefaultsDoc } from "./myDefaults";
import { canonicalJson, setupDoc, setupKeyOf } from "./setupRows";
import { REMOTE_DEFAULT_LINE } from "../role";
import { stage, type Draft } from "./draft";
import {
  currentOf,
  descriptorOf,
  REMOTE_DEVICES_CHANGE_KEY,
  REMOTE_PAIR_BY_ITSELF_KEY,
  repoKeyOf,
  sameValue,
  settingsOf,
  stagedOf,
  type Setting,
  type SettingKey,
  type SettingValue,
} from "./settings";
import { limitsApplySteps } from "./limits";
import type { SettingsView } from "./view";

/** `R` without its `req`, kept apart per variant of a union (`Omit` over a union keeps only the common keys). */
type WithoutReq<R> = R extends unknown ? Omit<R, "req"> : never;

/** A request as a step names it: the caller adds a fresh `req` when it sends it. */
export type RequestBody = WithoutReq<Request>;

/**
 * One request of an Apply, and the keys it carries. A `flows` or `myDefaults` doc names the full prompts its layer holds
 * (`prompts`): the snapshot carries no prompt text, so each is read back with `prompt.get` and put in the doc
 * (`filledDoc`) before it goes, or the Apply stops.
 */
export type ApplyStep = { keys: readonly SettingKey[]; send: { kind: "doc"; doc: InboxDoc; prompts?: readonly PromptFill[] } | { kind: "request"; request: RequestBody } };

/** `doc` with the prompt `text` read back for `fill`: a `flows` doc's layer, or a `myDefaults` doc's flows. */
export function filledDoc(doc: InboxDoc, fill: PromptFill, text: string): InboxDoc {
  if (doc.kind === "flows") {
    return { ...doc, layer: withPrompt(doc.layer, fill, text) };
  }
  return doc.kind === "myDefaults" && doc.flows !== undefined ? { ...doc, flows: withPrompt(doc.flows, fill, text) } : doc;
}

/** The draft's staged values whose setting `view` still has, each with it. */
function liveStaged(view: SettingsView, draft: Draft): { setting: Setting; value: SettingValue }[] {
  return settingsOf(view).flatMap((setting) => {
    const entry = draft.get(setting.key);
    return entry === undefined ? [] : [{ setting, value: entry.value }];
  });
}

/**
 * The steps that apply `draft` at `now`: a `repoSettings` doc per repository by name (its whole
 * layer: the staged keys over the live ones), then a `repoSetup` doc per repository (its whole Setup layer with
 * the staged rows over it, `setupDoc`), then Limits and usage's `hosts.set` and `settings` doc (`limitsApplySteps`), then
 * `gateway.set` (pair by itself alone: turning it on and off are actions, D7, so the Apply never undoes a turn-on in
 * flight; the engine keeps the stored switch and port).
 * A key whose setting went away is never sent, so a target with only such keys has no step.
 */
export function applySteps(view: SettingsView, draft: Draft, now: number): ApplyStep[] {
  const staged = liveStaged(view, draft);
  const valueOf = (key: SettingKey) => staged.find(({ setting }) => setting.key === key)?.value;

  const repoSteps = repoRowsOf(view.batchRepos, view.inbox, view.repos).flatMap((row): ApplyStep[] => {
    const mine = staged.flatMap(({ setting, value }) => {
      const named = repoKeyOf(setting.key);
      return named?.repo === row.repo ? [{ key: setting.key, rule: named.rule, value }] : [];
    });
    if (mine.length === 0) {
      return [];
    }
    const layer = mine.reduce<RepoOverrides>(
      (overrides, { rule, value }) => withSetting(overrides, rule, value as Parameters<typeof withSetting<RepoSettingKey>>[2]),
      row.overrides,
    );
    return [{ keys: mine.map(({ key }) => key), send: { kind: "doc", doc: inboxRepoSettings(row.repo, layer, now) } }];
  });

  // A `repoSetup` doc per repository: its whole layer with the staged rows over it (`setupDoc`).
  const setupSteps = repoRowsOf(view.batchRepos, view.inbox, view.repos).flatMap((row): ApplyStep[] => {
    const mine = staged.flatMap(({ setting, value }) => {
      const named = setupKeyOf(setting.key);
      return named?.repo === row.repo ? [{ key: setting.key, row: named.row, value }] : [];
    });
    const doc = mine.length === 0 ? null : setupDoc(view, row.repo, mine, now);
    return doc === null ? [] : [{ keys: mine.map(({ key }) => key), send: { kind: "doc", doc } }];
  });

  // A `flows` doc per repository: its whole layer, the newest taken one with the staged values over it, and the full
  // prompts it holds read back first (user-flow P4 Task 13).
  const entries = staged.map(({ setting, value }) => ({ key: setting.key, value }));
  const flowScopes = [...new Set(staged.flatMap(({ setting }) => {
    const scope = flowScopeOf(setting.key);
    return scope === null || scope === MY_DEFAULTS ? [] : [scope];
  }))];
  const flowSteps = flowScopes.map((repo): ApplyStep => {
    const mine = stagedFlows(entries, repo);
    const layer = repoLayerWith(view, repo, mine);
    const keys = entries.filter(({ key }) => flowScopeOf(key) === repo).map(({ key }) => key);
    // A whole layer staged by History's Restore or by Import goes with its mark (D1, Task 11).
    const whole = stagedWhole(mine);
    const doc = { ...inboxFlows(repo, layer, now), ...(whole?.restores === undefined ? {} : { restores: whole.restores }), ...(whole?.imported === true ? { imported: true } : {}) };
    // A prompt the layer holds itself (an imported file's) is not read back over it; a flow it no longer holds reads none.
    // A restore reads none: the engine takes the version's whole layer, prompts included (Ruling R9).
    const prompts =
      whole?.restores === undefined ? promptFills(scopeFlows(view, repo), repo, layer, mine).filter((fill) => holdsFlow(layer, fill.into ?? fill.request.flow) && promptIn(layer, fill) === null) : [];
    return { keys, send: { kind: "doc", doc, prompts } };
  });

  // One `myDefaults` doc: its whole layer with the staged values over it.
  const mine = myDefaultsDoc(view, entries, now);
  const mineKeys = staged.filter(({ setting }) => setting.section === "myDefaults").map(({ setting }) => setting.key);
  const mineSteps: ApplyStep[] =
    mine === null ? [] : [{ keys: mineKeys, send: { kind: "doc", doc: mine, prompts: mine.flows === undefined ? [] : promptFills(scopeFlows(view, MY_DEFAULTS), MY_DEFAULTS, mine.flows, stagedFlows(entries, MY_DEFAULTS)) } }];

  const remote = staged.filter(({ setting }) => setting.section === "remote").map(({ setting }) => setting.key);
  const { gateway } = view;
  const pairByItself = valueOf(REMOTE_PAIR_BY_ITSELF_KEY);
  const devicesChange = valueOf(REMOTE_DEVICES_CHANGE_KEY);
  const gatewayStep: ApplyStep[] =
    remote.length === 0 || gateway === null
      ? []
      : [
          {
            keys: remote,
            send: {
              kind: "request",
              request: {
                type: "gateway.set",
                pairByItself: typeof pairByItself === "boolean" ? pairByItself : gateway.pairByItself,
                devicesChangeWhatRuns: typeof devicesChange === "boolean" ? devicesChange : gateway.devicesChangeWhatRuns,
              },
            },
          },
        ];

  return [...repoSteps, ...setupSteps, ...flowSteps, ...mineSteps, ...limitsApplySteps(view, staged, now), ...gatewayStep];
}

/**
 * A doc's own fields: what the HUD wrote, without the inbox's id and the engine's stamps; a flows layer with no prompt
 * text, as the snapshot carries it.
 */
function contentOf(doc: InboxDoc | InboxEntry): Record<string, unknown> {
  const scrubbed = doc.kind === "flows" ? { ...doc, layer: scrubPrompts(doc.layer) } : doc.kind === "myDefaults" && doc.flows !== undefined ? { ...doc, flows: scrubPrompts(doc.flows) } : doc;
  return Object.fromEntries(Object.entries(scrubbed).filter(([key]) => !STAMPS.has(key)));
}

const STAMPS: ReadonlySet<string> = new Set(["id", "at", "doneAt", "note"]);

function sameContent(entry: InboxEntry, doc: InboxDoc): boolean {
  const left = contentOf(entry);
  const right = contentOf(doc);
  const keys = Object.keys(left);
  // A `repoSetup` doc's rows are an object: compared by their JSON, its keys in one order (the engine writes a board's
  // Status words in its own order).
  return keys.length === Object.keys(right).length && keys.every((key) => left[key] === right[key] || canonicalJson(left[key]) === canonicalJson(right[key]));
}

/**
 * The note the engine took a step's doc with: the newest taken doc of the same content written at or
 * after the step's (the HUD may stamp a doc after its previous write, and gives it its id when it
 * sends it, so neither the id nor the exact time is the step's).
 */
function noteOf(view: SettingsView, doc: InboxDoc): string | null {
  const since = Date.parse(doc.at);
  const taken = view.inbox
    .filter((entry) => entry.doneAt !== null && Date.parse(entry.at) >= since && sameContent(entry, doc))
    .toSorted((a, b) => Date.parse(a.at) - Date.parse(b.at) || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0))
    .at(-1);
  return taken?.note ?? null;
}

/**
 * How a step settled once its `ok` reply's snapshot is in `view`: `left`, the step's keys whose
 * setting now holds the staged value (they leave the draft); `reason`, when a key did not move, the
 * note the engine took the step's doc with, else
 * null. A key whose setting went away meanwhile does not settle.
 */
export function settled(view: SettingsView, step: ApplyStep, draft: Draft): { left: SettingKey[]; reason: string | null } {
  const settings = settingsOf(view);
  const left = step.keys.filter((key) => {
    const setting = settings.find((each) => each.key === key);
    const entry = draft.get(key);
    return setting !== undefined && entry !== undefined && sameValue(key, stagedOf(setting, entry.value), currentOf(setting));
  });
  const stuck = left.length < step.keys.length;
  return { left, reason: stuck && step.send.kind === "doc" ? noteOf(view, step.send.doc) : null };
}

/**
 * Undo of an applied draft: a draft that stages, over `view`, the values its changes replaced, as
 * `before` (the view at the Apply's start) held them, not as they were when staged: a value another
 * device set meanwhile is the one put back, and written over one it set after the Apply. Each such
 * key Undo sends has an `elsewhere` line ("Port went back to 18766, which another device had
 * set."), which is no kept change. A setting gone since cannot be sent back: it is kept, with its line.
 */
export function inverse(
  view: SettingsView,
  draft: Draft,
  before: SettingsView,
): { draft: Draft; cannot: { key: SettingKey; line: string }[]; elsewhere: string[] } {
  const settings = settingsOf(view);
  const replaced = new Map(settingsOf(before).map((setting) => [setting.key, currentOf(setting)]));
  const cannot: { key: SettingKey; line: string }[] = [];
  const elsewhere: string[] = [];
  let undo: Draft = new Map();
  for (const [key, entry] of draft) {
    const setting = settings.find((each) => each.key === key);
    const seen = replaced.get(key);
    if (setting === undefined || seen === undefined) {
      cannot.push({ key, line: `${descriptorOf(key)?.label ?? key} no longer applies` });
    } else if (isPromptKey(key) && seen !== null) {
      // A full prompt's earlier text is in no snapshot: the editor kept the text it read (M7); a Reset kept none.
      const was = promptWasOf(entry.value);
      if (was === null) {
        cannot.push({ key, line: `${setting.label} keeps its new text: its earlier text is not here to put back` });
      } else {
        undo = stage(undo, setting, stagedPrompt(was, null));
      }
    } else if (setting.offer !== undefined && seen === null && !setting.offer.useDefault) {
      // A remote tab changed a value from its default: its doc cannot put the default back, the
      // engine keeping the desktop's value of a key it leaves out (whole-branch review I6, U2).
      cannot.push({ key, line: `${setting.label} stays ${setting.show(setting.live)}: ${REMOTE_DEFAULT_LINE}` });
    } else if (setting.offer !== undefined && seen !== null && !setting.offer.values.includes(seen)) {
      // A remote tab lowered a bound: putting it back is a raise the engine refuses from here (Task 10).
      cannot.push({ key, line: `${setting.label} stays ${setting.show(setting.live)}: a remote tab may lower it, not raise it` });
    } else {
      undo = stage(undo, setting, seen);
      const now = currentOf(setting);
      if (!undo.has(key)) {
        continue;
      }
      if (!sameValue(key, now, stagedOf(setting, entry.value))) {
        elsewhere.push(`${setting.label} went back to ${setting.show(seen)} over ${setting.show(now)}, which another device set after the Apply.`);
      } else if (!sameValue(key, seen, entry.seen)) {
        elsewhere.push(`${setting.label} went back to ${setting.show(seen)}, which another device had set.`);
      }
    }
  }
  return { draft: undo, cannot, elsewhere };
}

/** `count` changes, singular for one. */
export function counted(count: number): string {
  return `${count} ${count === 1 ? "change" : "changes"}`;
}

/** The Apply bar's heading while changes wait for Apply. */
export function stagedHeading(count: number): string {
  return `${counted(count)} not applied`;
}

/** The Apply bar's heading after an Apply went through. */
export function appliedHeading(count: number): string {
  return `${counted(count)} applied`;
}

/** The Apply bar's heading after an Undo: what it sent back, and what it kept. */
export function undoneHeading(count: number, kept: number): string {
  const undone = count === 0 ? "Nothing undone" : `${counted(count)} undone`;
  return kept === 0 ? undone : `${undone} · ${kept} kept`;
}

/** The Apply bar's heading when an Apply stopped: how many of the changes sent the engine refused; "Not applied" when none went out. */
export function refusedHeading(refused: number, sent: number): string {
  return sent === 0 ? "Not applied" : `The engine refused ${refused} of ${sent}`;
}

/** `text` as a sentence's end: one period. */
const sentence = (text: string) => (text.endsWith(".") ? text : `${text}.`);

/**
 * A stopped Apply's lines: what went through ("Applied: Agents at once."), then what did not, with
 * why. A reason that already names every setting it holds back ("Max ratings cannot go below …")
 * is not led by their names again.
 */
export function stopLines(through: readonly string[], failed: readonly string[], why: string): string[] {
  const named = failed.length > 0 && failed.every((label) => why.includes(label));
  const notApplied = named || failed.length === 0 ? `Not applied: ${sentence(why)}` : `Not applied: ${failed.join(", ")}: ${sentence(why)}`;
  return [...(through.length === 0 ? [] : [`Applied: ${through.join(", ")}.`]), notApplied];
}
