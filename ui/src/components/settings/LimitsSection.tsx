import { RepoClones } from "../RepoClones";
import { failedClonesOf } from "../../model/ties";
import type { ShownSetting } from "../../model/settings/rows";
import {
  AGENT_HOOKS_KEY,
  agentHooksOf,
  agentsKey,
  buildsKey,
  buildsWordsWith,
  buildsStepOf,
  callsKey,
  DEFAULT_AGENTS,
  DEFAULT_CALLS,
  PLACES_NOTE,
  holdRows,
  KEEP_WORKTREES_KEY,
  keepWorktreesOf,
  MAX_AGENTS,
  MIN_AGENTS,
  QUESTIONS_KEY,
  questionsAtOnceOf,
  RATE_ASK_KEY,
  rateAskAboveOf,
  ruleAtKey,
  ruleOnKey,
  USAGE_RULE_WORDS,
  USAGE_RULES,
  usageMeters,
  usageRulesOf,
  LIMITS_HELP,
  type UsageRule,
} from "../../model/settings/limits";
import { sectionHelp, sectionLead } from "../../model/settings/sections";
import type { SettingKey, SettingValue } from "../../model/settings/settings";
import type { SettingsView } from "../../model/settings/view";
import { READ_ONLY_REPO_NOTE } from "../../model/role";
import { Columns } from "../ui/Columns";
import { Dialog } from "../ui/Dialog";
import { HexCell } from "../ui/HexCell";
import { Label } from "../ui/Label";
import { Meter } from "../ui/Meter";
import { MonoChip } from "../ui/MonoChip";
import { Pane } from "../ui/Pane";
import { ReadOnlyValue } from "../ui/ReadOnlyValue";
import { SettingRow } from "../ui/SettingRow";
import { Cluster, Stack } from "../ui/Stack";
import { Stepper } from "../ui/Stepper";
import { Switch } from "../ui/Switch";
import { TextField } from "../ui/TextField";
import { ShownSettingRow } from "./ShownSettingRow";
import { BuildsStepper, CallsStepper } from "../MachineCard";

export type LimitsSectionProps = {
  view: Pick<SettingsView, "hosts" | "usage" | "holds" | "items" | "batchNames" | "role" | "inbox" | "repos">;
  /** The section's settings, as their rows show them (`limitsSettingsOf`, staged or as they hold). */
  settings: readonly ShownSetting[];
  onStage(key: SettingKey, value: SettingValue): void;
  /** The clock the meters' reset times read. */
  now: number;
  /** Try again of a held Item's failed clone (`repo.clone`, P5-R39); none on a remote tab (the desktop's action). */
  onCloneAgain?: ((repo: string, host: string) => void) | null;
};

/** Auto's number of builds at once before the engine read the machine's memory (the engine's `AUTO_BUILDS_UNREAD`). */
const AUTO_BUILDS_UNREAD = 2;

/** "1 agent at once", "2 agents at once". */
const agentsWords = (count: number) => `${count} ${count === 1 ? "agent" : "agents"} at once`;

/**
 * Settings' Limits and usage (board 5.16, user-flow P3 Task 17): agents at once on each machine (a stepper per machine
 * on a desktop; a remote tab reads them, §10 rule 7), builds and model calls at once on each machine under them (bounded
 * resources: builds' first value is Auto, shown with its number, "Auto (3)"; a remote tab reads them too), the two usage meters with their reset times ("unknown" while the
 * usage cannot be read, and the rules hold nothing), the two usage rules (each its on switch, its threshold and its
 * DEFAULT or SET HERE chip; a remote tab reads them, Ruling R30), the rate card's threshold in the same row shape ("Ask
 * before rating more than [10] Items", spec §5.4; a remote tab reads it too), keep worktrees after merge (issue #114, a
 * switch in the same row shape; on no design board), agent tool hooks in Jarvis sessions (issue #107, a switch in the
 * same row shape, off by default; on no design board), and "What holds work now", each held Item with its cell, title, batch and reason. Every change waits for Apply (spec S2).
 */
export function LimitsSection({ view, settings, onStage, now, onCloneAgain = null }: LimitsSectionProps) {
  const shownOf = (key: SettingKey) => settings.find(({ setting }) => setting.key === key);
  const holds = holdRows(view);
  return (
    <Dialog.Section look="page" title="Limits and usage" lead={sectionLead("limits")} help={sectionHelp("limits")} data-part="limits">
      {/* Its four parts side by side as the width grows (issue #60): two at 1440, all four on an ultra-wide window. */}
      <Columns>
        {/* The machines' limits in one part: agents at once, then builds and model calls at once (board 5.16). */}
        <Stack gap="loose">
          <Stack gap="tight" data-part="agents-at-once">
            <Label>Agents at once · per machine</Label>
            {view.hosts.map((host) => {
              const shown = shownOf(agentsKey(host.name));
              const live = host.settings.agentsAtOnce ?? DEFAULT_AGENTS;
              return (
                <div key={host.name} data-machine={host.name}>
                  {shown === undefined ? (
                    <SettingRow label={host.name} mark={READ_ONLY_REPO_NOTE} tone="default" help={LIMITS_HELP.agents}>
                      <ReadOnlyValue>{agentsWords(live)}</ReadOnlyValue>
                    </SettingRow>
                  ) : (
                    <ShownSettingRow shown={shown} label={host.name}>
                      <Stepper
                        value={typeof shown.value === "number" ? shown.value : live}
                        min={MIN_AGENTS}
                        max={MAX_AGENTS}
                        label={`Agents at once on ${host.name}`}
                        labelLook="hidden"
                        tone={shown.tone === "staged" ? "staged" : "live"}
                        onChange={(next) => onStage(shown.setting.key, next)}
                      >
                        <Stepper.Minus aria-label={`Fewer agents on ${host.name}`} data-action="step-machine-agents" data-step="-1" />
                        <Stepper.Value name={`agentsAtOnce-${host.name}`} />
                        <Stepper.Plus aria-label={`More agents on ${host.name}`} data-action="step-machine-agents" data-step="1" />
                      </Stepper>
                    </ShownSettingRow>
                  )}
                </div>
              );
            })}
          </Stack>
          <Stack gap="tight" data-part="places-at-once">
            <Label>Builds and model calls · at once, per machine</Label>
            {view.hosts.map((host) => {
              const builds = shownOf(buildsKey(host.name));
              const calls = shownOf(callsKey(host.name));
              const auto = host.buildsAuto ?? AUTO_BUILDS_UNREAD;
              const liveCalls = host.settings.callsAtOnce ?? DEFAULT_CALLS;
              return (
                <Cluster key={host.name} look="ruled" data-places={host.name}>
                  <span className="w-30 text-sm">{host.name}</span>
                  {builds === undefined || calls === undefined ? (
                    // A remote tab reads them: they are limits, set at the desktop (§10 rule 7).
                    <ReadOnlyValue>{`${buildsWordsWith(auto)(buildsStepOf(host.settings.buildsAtOnce ?? null))} builds at once · ${String(liveCalls)} model calls at once`}</ReadOnlyValue>
                  ) : (
                    <>
                      <BuildsStepper
                        name={host.name}
                        value={typeof builds.value === "number" ? builds.value : null}
                        auto={auto}
                        tone={builds.tone === "staged" ? "staged" : "live"}
                        onChange={(next) => onStage(builds.setting.key, next)}
                      />
                      <CallsStepper
                        name={host.name}
                        value={typeof calls.value === "number" ? calls.value : liveCalls}
                        tone={calls.tone === "staged" ? "staged" : "live"}
                        onChange={(next) => onStage(calls.setting.key, next)}
                      />
                    </>
                  )}
                </Cluster>
              );
            })}
            <Pane.Note tone="muted" size="small" data-part="places-note">
              {PLACES_NOTE}
            </Pane.Note>
          </Stack>
        </Stack>
        <Stack gap="tight" data-part="usage">
          <Label>Usage · of the agent tool&apos;s plan</Label>
          <div className="grid grid-cols-2 gap-6 max-wide:grid-cols-1 max-wide:gap-3">
            {usageMeters(view.usage, now).map((meter) => (
              <Stack key={meter.label} gap="tight">
                <Meter look="stacked" label={meter.label} percent={meter.percent} />
                <Pane.Note tone="muted" data-part="resets">
                  {meter.resets}
                </Pane.Note>
              </Stack>
            ))}
          </div>
        </Stack>
        <Stack gap="tight" data-part="usage-rules">
          <Label>Rules</Label>
          {USAGE_RULES.map((rule) => {
            const on = shownOf(ruleOnKey(rule));
            const at = shownOf(ruleAtKey(rule));
            if (on === undefined || at === undefined) {
              // A remote tab reads the rules: they are limits, set at the desktop (§10 rule 7, Ruling R30).
              const now = usageRulesOf(view.inbox)[rule];
              return (
                <div key={rule} data-rule={rule}>
                  <SettingRow label={USAGE_RULE_WORDS[rule].lead} mark={READ_ONLY_REPO_NOTE} tone="default" help={LIMITS_HELP[rule]}>
                    <ReadOnlyValue>{now === null ? "off" : `on · ${now} %`}</ReadOnlyValue>
                  </SettingRow>
                </div>
              );
            }
            return <RuleRow key={rule} rule={rule} on={on} at={at} onStage={onStage} />;
          })}
          <CountRow part="rate-ask" lead={RATE_ASK_LEAD} unit="Items" help={LIMITS_HELP.rateAskAbove} shown={shownOf(RATE_ASK_KEY)} live={rateAskAboveOf(view.inbox)} onStage={onStage} />
          <CountRow
            part="questions-at-once"
            lead={QUESTIONS_LEAD}
            unit="per batch"
            help={LIMITS_HELP.questionsAtOnce}
            shown={shownOf(QUESTIONS_KEY)}
            live={questionsAtOnceOf(view.inbox)}
            onStage={onStage}
          />
          <SwitchSettingRow
            part="keep-worktrees"
            lead={KEEP_WORKTREES_LEAD}
            help={LIMITS_HELP.keepWorktrees}
            shown={shownOf(KEEP_WORKTREES_KEY)}
            live={keepWorktreesOf(view.inbox)}
            onStage={onStage}
          />
          <SwitchSettingRow
            part="agent-hooks"
            lead={AGENT_HOOKS_LEAD}
            help={LIMITS_HELP.agentHooks}
            shown={shownOf(AGENT_HOOKS_KEY)}
            live={agentHooksOf(view.inbox)}
            onStage={onStage}
          />
        </Stack>
        <Stack gap="tight" data-part="holds-now">
          <Label>
            What holds work now · <span data-part="holds-count">{`${holds.length} ${holds.length === 1 ? "Item" : "Items"}`}</span>
          </Label>
          {holds.length === 0 ? (
            <Pane.Note tone="muted">Nothing holds work now.</Pane.Note>
          ) : (
            holds.map((hold) => (
              <div key={hold.item} data-hold={hold.item} className="flex flex-wrap items-center gap-3 border-t border-edge py-1">
                <HexCell state={{ word: "HELD", sub: null, badge: null }} size="peek">
                  <HexCell.Face aria-label={`HELD cell ${hold.n}`}>
                    <HexCell.Word>HELD</HexCell.Word>
                    <span>{hold.n}</span>
                  </HexCell.Face>
                </HexCell>
                {/* Board 0.1's rows of "What holds work now" (bounded resources, the maintainer's decision (a)): the Item's
                    title, and under it the engine's own line for what holds it, for every HELD word. */}
                <div className="flex min-w-0 grow flex-col">
                  <span data-part="hold-title" className="text-sm">
                    {hold.title === "" ? hold.n : `${hold.n} ${hold.title}`}
                  </span>
                  <Pane.Note tone="muted" size="small" data-part="hold-line">
                    {hold.reason}
                  </Pane.Note>
                </div>
                {hold.batch === null ? null : <MonoChip.Tag data-part="hold-batch">{hold.batch}</MonoChip.Tag>}
                {/* The board's word for the engine's reason (Task 17 M1, Ruling R43); its sentence rides as data. */}
                <Label data-part="hold-reason" data-reason={hold.reason}>
                  {hold.word}
                </Label>
                {/* P5-R39: a failed clone's reason and Try again, as Settings › Repositories › Machines shows them. */}
                {hold.word === "CLONE FAILED" && hold.repo !== null ? (
                  <RepoClones clones={failedClonesOf(view.repos, hold.repo)} onCloneAgain={onCloneAgain === null ? null : (host) => onCloneAgain(hold.repo!, host)} />
                ) : null}
              </div>
            ))
          )}
        </Stack>
      </Columns>
    </Dialog.Section>
  );
}

type RuleRowProps = {
  rule: UsageRule;
  on: ShownSetting;
  at: ShownSetting;
  onStage(key: SettingKey, value: SettingValue): void;
};

/** One usage rule (board 5.16): its on switch, its words, its threshold in percent, and its source chip at the line's end. */
function RuleRow({ rule, on, at, onStage }: RuleRowProps) {
  const { lead, name } = USAGE_RULE_WORDS[rule];
  const isOn = on.value === true;
  // The row is the threshold's; the switch's leads while it alone is staged, or while it alone is set here (a rule off).
  const shown = at.tone === "staged" ? at : on.tone === "staged" || on.setting.source === "set" ? on : at;
  return (
    <div data-rule={rule}>
      <ShownSettingRow shown={shown} label={lead} sourceLook="chip">
        <Cluster>
          <Switch
            checked={isOn}
            tone={on.tone === "staged" ? "staged" : "live"}
            width="fit"
            label={isOn ? "On" : "Off"}
            aria-label={name}
            data-action="usage-rule-on"
            onCheckedChange={(next) => {
              onStage(on.setting.key, next);
              // A rule turned off sends no threshold (`null`): a typed one would never hold, so it goes back.
              if (!next) {
                onStage(at.setting.key, at.setting.live);
              }
            }}
          />
          <TextField
            look="number"
            label={`${name} above, in percent`}
            labelLook="hidden"
            inputMode="numeric"
            value={at.value === null ? "" : String(at.value)}
            // A rule that is off has no threshold: its field rests at the default until the rule is on again.
            disabled={!isOn}
            error={at.refusal}
            data-part="usage-rule-at"
            onChange={(event) => onStage(at.setting.key, event.currentTarget.value)}
          />
          <TextField.Unit>%</TextField.Unit>
        </Cluster>
      </ShownSettingRow>
    </div>
  );
}

/** The rate card's threshold's words (spec §5.4): "Ask before rating more than [10] Items". */
const RATE_ASK_LEAD = "Ask before rating more than";

/** The rating Questions at once's words (issue #13): "Rating questions at once [4] per batch". */
const QUESTIONS_LEAD = "Rating questions at once";

type CountRowProps = {
  /** Its `data-part`, and its field's (`<part>-at`). */
  part: string;
  /** Its words before the number. */
  lead: string;
  /** The word after the number: "Items", "per batch". */
  unit: string;
  help: string;
  /** The setting as its row shows it; none on a remote tab, which reads `live` (Ruling R30). */
  shown: ShownSetting | undefined;
  /** The number that holds now. */
  live: number;
  onStage(key: SettingKey, value: SettingValue): void;
};

/**
 * A number of the `settings` doc in the usage rules' row shape: its words, its number and its unit, and its DEFAULT or
 * SET HERE chip; a remote tab reads it, as the usage rules (§10 rule 7, Ruling R30). The rate card's threshold
 * (`settings.rateAskAbove`, spec §5.4: above it a source asks "Rate these N Items?" first) and the rating Questions at
 * once (`settings.questionsAtOnce`, issue #13) are its two.
 */
function CountRow({ part, lead, unit, help, shown, live, onStage }: CountRowProps) {
  if (shown === undefined) {
    return (
      <div data-part={part}>
        <SettingRow label={lead} mark={READ_ONLY_REPO_NOTE} tone="default" help={help}>
          <ReadOnlyValue>{`${live} ${unit}`}</ReadOnlyValue>
        </SettingRow>
      </div>
    );
  }
  return (
    <div data-part={part}>
      <ShownSettingRow shown={shown} label={lead} sourceLook="chip">
        <Cluster>
          <TextField
            look="number"
            label={unit === "Items" ? `${lead}, in Items` : `${lead}, ${unit}`}
            labelLook="hidden"
            inputMode="numeric"
            value={shown.value === null ? "" : String(shown.value)}
            error={shown.refusal}
            data-part={`${part}-at`}
            onChange={(event) => onStage(shown.setting.key, event.currentTarget.value)}
          />
          <TextField.Unit>{unit}</TextField.Unit>
        </Cluster>
      </ShownSettingRow>
    </div>
  );
}

/** Keep worktrees after merge's words and switch name (issue #114). */
const KEEP_WORKTREES_LEAD = "Keep worktrees after merge";

/** Agent tool hooks in Jarvis sessions' words and switch name (issue #107). */
const AGENT_HOOKS_LEAD = "Agent tool hooks in Jarvis sessions";

type SwitchSettingRowProps = {
  /** The row's `data-part` and its switch's `data-action`. */
  part: "keep-worktrees" | "agent-hooks";
  /** The row's words, also the switch's name. */
  lead: string;
  /** The `?` help a remote tab's read-only row shows. */
  help: string;
  /** The setting as its row shows it; none on a remote tab, which reads `live` (the `settings` doc is the desktop's). */
  shown: ShownSetting | undefined;
  /** Whether it is on now. */
  live: boolean;
  onStage(key: SettingKey, value: SettingValue): void;
};

/**
 * One on or off setting of the `settings` doc in the usage rules' row shape, with its DEFAULT or SET HERE chip; a remote
 * tab reads it. Keep worktrees after merge (`settings.keepWorktrees`, issue #114: on, a merge keeps the Item's worktrees
 * and asks no clean-up card) and agent tool hooks in Jarvis sessions (`settings.agentHooks`, issue #107: on, the agent
 * tool's own hooks run in the sessions Jarvis starts). Both off by default; on no design board.
 */
function SwitchSettingRow({ part, lead, help, shown, live, onStage }: SwitchSettingRowProps) {
  if (shown === undefined) {
    return (
      <div data-part={part}>
        <SettingRow label={lead} mark={READ_ONLY_REPO_NOTE} tone="default" help={help}>
          <ReadOnlyValue>{live ? "on" : "off"}</ReadOnlyValue>
        </SettingRow>
      </div>
    );
  }
  const isOn = shown.value === true;
  return (
    <div data-part={part}>
      <ShownSettingRow shown={shown} label={lead} sourceLook="chip">
        <Switch
          checked={isOn}
          tone={shown.tone === "staged" ? "staged" : "live"}
          label={isOn ? "On" : "Off"}
          aria-label={lead}
          data-action={part}
          onCheckedChange={(next) => onStage(shown.setting.key, next)}
        />
      </ShownSettingRow>
    </div>
  );
}
