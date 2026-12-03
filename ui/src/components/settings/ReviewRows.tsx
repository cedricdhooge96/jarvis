import { useState } from "react";
import {
  addOptions,
  claudeReviewer,
  COPILOT,
  customReviewer,
  PR_BOT_WORDS,
  prBotIsOff,
  presetReviewer,
  reviewerLine,
  reviewOf,
  reviewSources,
  SEVERITIES,
  withBlocks,
  withReviewer,
  withoutReviewer,
  type ReviewerTools,
  type SourceChip,
} from "../../model/reviewRows";
import { READ_ONLY_REPO_NOTE } from "../../model/role";
import type { SettingKey, SettingValue } from "../../model/settings/settings";
import { FIX_ROUNDS, setupValueOf, stagedSetup } from "../../model/settings/setupRows";
import type { ShownSetting } from "../../model/settings/rows";
import type { ClassLabels } from "../../protocol/generated/ClassLabels";
import type { ModelClass } from "../../protocol/generated/ModelClass";
import type { ReviewSetup } from "../../protocol/generated/ReviewSetup";
import type { ReviewerSpec } from "../../protocol/generated/ReviewerSpec";
import type { Severity } from "../../protocol/generated/Severity";
import { classWords } from "../../model/tiers";
import { AddField } from "../ui/AddField";
import { PickList } from "../ui/PickList";
import { Button } from "../ui/Button";
import { EntryList } from "../ui/EntryList";
import { MonoChip } from "../ui/MonoChip";
import { Stepper } from "../ui/Stepper";
import { StateWord } from "../ui/StateWord";
import { ReadOnlyValue } from "../ui/ReadOnlyValue";
import { Cluster, Stack } from "../ui/Stack";
import { ToggleChips } from "../ui/ToggleChips";
import { ShownSettingRow } from "./ShownSettingRow";

export type ReviewRowsProps = {
  /** The Setup's `review` row as its row shows it (`setupSettingsOf`). */
  shown: ShownSetting;
  /** The provider's name for each model class; null before the first snapshot. */
  classes: ClassLabels | null;
  /** Where the reviewer CLIs are found (`reviewerTools` of the hosts' probes). */
  tools: ReviewerTools;
  /** Stages the row's value (JSON), or none for Reset; the Apply bar sends the repository's doc. */
  onStage(key: SettingKey, value: SettingValue): void;
  /** The row's name where it is not the setting's own label (step 9's panel: "Review"). */
  label?: string;
};

/** `value` (a staged or live row's text) as a review, or null for a value the row refuses. */
const parse = (value: SettingValue): ReviewSetup | null => reviewOf(setupValueOf(value));

/**
 * The Review step's group in Settings › Repositories › Setup (user-flow spec §6.2 step 9 and Reviewers, Decision D8;
 * boards 3.6's step 9 panel and P2-D option A): "Review · step 9", the reviewers in order (kind and model or command,
 * where its CLI is found, its source chip, Remove), "+ Add reviewer" (Claude on a model, a command preset where a
 * machine has it, a typed command), "Blocks on" chips and a "Fix rounds" stepper, each part with its
 * source chip. The PR bot Copilot always has its row (D13 U2 B): the OFF chip with "Turn on" while it is not listed, the ON chip with "Turn off" once it is. "+ Add reviewer" opens a list that closes after a pick (D13 U3 B, `PickList`), two 44px buttons to a row in the board's order (P3 D2, L3 B). A change waits
 * for Apply; Reset goes back one layer. A remote tab reads the group (Ruling R14: a Custom command reviewer runs a
 * program on the desktop's machine).
 */
export function ReviewRows({ shown, classes, tools, onStage, label }: ReviewRowsProps) {
  const { setting } = shown;
  const review = parse(shown.value);
  const below = parse(setting.fallback);
  const staged = shown.tone === "staged";
  const readOnly = setting.offer !== undefined && setting.offer.values.length === 0;
  const stage = (next: ReviewSetup) => onStage(setting.key, stagedSetup(next));

  if (review === null || below === null || setting.origin === undefined) {
    // A value the HUD cannot read: its words, and Reset.
    return (
      <div data-part="review-group">
        <ShownSettingRow shown={shown} label={label} place="under" {...(shown.followsDefault ? {} : { onUseDefault: () => onStage(setting.key, null) })}>
          <ReadOnlyValue>{setting.show(shown.value)}</ReadOnlyValue>
        </ShownSettingRow>
      </div>
    );
  }

  const sources = reviewSources({
    value: review,
    below,
    belowChip: chipOf(setting.fallbackOrigin ?? setting.origin),
    liveChip: chipOf(setting.origin),
    staged,
  });

  return (
    <div data-part="review-group">
      {/* Each part says where it comes from, so the row has no chip of its own (`sourceAt="value"`). */}
      <ShownSettingRow
        shown={shown}
        label={label}
        place="under"
        sourceAt="value"
        {...(readOnly ? { note: READ_ONLY_REPO_NOTE } : {})}
        {...(shown.followsDefault || readOnly || setting.noReset === true ? {} : { onUseDefault: () => onStage(setting.key, null) })}
      >
        <ReviewList review={review} sources={sources} readOnly={readOnly} tone={staged ? "staged" : "live"} classes={classes} tools={tools} onChange={stage} />
      </ShownSettingRow>
    </div>
  );
}

export type ReviewListProps = {
  review: ReviewSetup;
  /** Each part's source chip (a layered value's); none where the review is one value of its own (an own review step). */
  sources: ReturnType<typeof reviewSources> | null;
  /** A remote tab reads it (Ruling R2): no Remove, no + Add reviewer, the blocks and the rounds as words. */
  readOnly: boolean;
  tone: "live" | "staged";
  classes: ClassLabels | null;
  tools: ReviewerTools;
  onChange(review: ReviewSetup): void;
};

/**
 * A review's parts, controlled (board 3.6's reviewer list): the reviewers in order (kind and model or command, where its
 * CLI is found, its chip, Remove), the PR bot Copilot's row, "+ Add reviewer", Blocks on and Fix rounds. Step 9's group
 * (`ReviewRows`) and an own review step (`OwnStepEditor`) both show it.
 */
export function ReviewList({ review, sources, readOnly, tone, classes, tools, onChange }: ReviewListProps) {
  const [typing, setTyping] = useState(false);
  const [typed, setTyped] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const offered = addOptions(tools);
  const stage = onChange;

  function add(spec: ReviewerSpec) {
    stage(withReviewer(review, spec));
    setTyping(false);
    setTyped("");
    setProblem(null);
  }

  function addTyped() {
    const made = customReviewer(typed);
    setProblem("why" in made ? made.why : null);
    if ("reviewer" in made) {
      add(made.reviewer);
    }
  }

  return (
    <Stack gap="loose" data-setup-row="review">
      {review.reviewers.length === 0 ? (
        <p className="text-sm text-fg-muted" data-part="review-none">
          No reviewer: the step is skipped.
        </p>
      ) : (
        <EntryList aria-label="Reviewers">
          {review.reviewers.map((spec, index) => {
            const line = reviewerLine(spec, classes, tools);
            const chip = sources?.reviewers[index];
            return (
              // The list's order is the reviewers' identity: a reviewer's place, as the user sees it.
              <EntryList.Framed
                key={index}
                number={String(index + 1)}
                text={line.words}
                face={spec.kind === "command" ? "code" : "text"}
                data-reviewer={String(index + 1)}
                note={
                  line.found === null ? undefined : (
                    <span data-part="found">
                      {line.missing ? <StateWord tone="attention">{line.found}</StateWord> : <span className="font-mono text-xs text-fg-muted">{line.found}</span>}
                    </span>
                  )
                }
              >
                {/* One chip (Ruling R44): the PR bot's state, else the reviewer's source. */}
                {spec.kind === "prBot" ? <MonoChip data-pr-bot-state="on">ON</MonoChip> : chip === undefined ? null : <MonoChip.Source source={chip.chip}>{chip.words}</MonoChip.Source>}
                {readOnly ? null : spec.kind === "prBot" ? (
                  <Button variant="dim" aria-label="Turn off the PR bot Copilot" data-action="pr-bot-off" onClick={() => stage(withoutReviewer(review, index))}>
                    Turn off
                  </Button>
                ) : (
                  <Button variant="dim" aria-label={`Remove reviewer ${index + 1}`} data-action="remove-reviewer" onClick={() => stage(withoutReviewer(review, index))}>
                    Remove
                  </Button>
                )}
              </EntryList.Framed>
            );
          })}
        </EntryList>
      )}
      {prBotIsOff(review.reviewers) ? (
        <EntryList aria-label="PR bot">
          <EntryList.Framed number={String(review.reviewers.length + 1)} text={PR_BOT_WORDS} data-pr-bot="off">
            <MonoChip.Source source="default">OFF</MonoChip.Source>
            {readOnly ? null : (
              <Button variant="dim" aria-label="Turn on the PR bot Copilot" data-action="pr-bot-on" onClick={() => add(COPILOT)}>
                Turn on
              </Button>
            )}
          </EntryList.Framed>
        </EntryList>
      ) : null}
      {readOnly ? null : (
        <Stack gap="normal">
          <PickList look="grid" trigger="+ Add reviewer" action="add-reviewer" part="add-reviewer">
            {offered.claude.map(({ class: modelClass }) => (
              <PickList.Item key={modelClass ?? "claude-other"} data-add={modelClass === null ? "claude-other" : `claude-${modelClass}`} onPick={() => add(claudeReviewer(modelClass))}>
                {claudeWords(modelClass, classes)}
              </PickList.Item>
            ))}
            {offered.presets.map(({ preset, words, found }) => (
              <PickList.Item key={preset} data-add={`command-${preset}`} onPick={() => add(presetReviewer(preset))}>
                {`Command · ${words} · ${found}`}
              </PickList.Item>
            ))}
            <PickList.Item data-add="command-custom" onPick={() => setTyping(true)}>
              Command · typed…
            </PickList.Item>
          </PickList>
          {typing ? (
            <AddField
              label="Command"
              placeholder="A command that reads the change on stdin and prints findings"
              value={typed}
              onValueChange={(text) => {
                setTyped(text);
                setProblem(null);
              }}
              error={problem}
              button="Add command"
              action="add-command"
              onAdd={addTyped}
            />
          ) : null}
        </Stack>
      )}
      <div className="flex flex-wrap items-end gap-x-6 gap-y-3">
        <Cluster>
          <ToggleChips
            label="Blocks on"
            options={SEVERITIES.map(({ severity, label }) => ({
              value: severity,
              label,
            }))}
            values={review.blocksOn}
            tone={tone}
            disabled={readOnly}
            onToggle={(severity, on) => stage(withBlocks(review, severity as Severity, on))}
          />
          {sources === null ? null : <SourceOf chip={sources.blocksOn} />}
        </Cluster>
        <div className="flex flex-wrap items-end gap-2">
          {readOnly ? (
            <ReadOnlyValue data-part="fix-rounds">{`${review.fixRounds} fix rounds`}</ReadOnlyValue>
          ) : (
            <div>
              <Stepper value={review.fixRounds} min={FIX_ROUNDS.min} max={FIX_ROUNDS.max} label="Fix rounds" tone={tone} onChange={(next) => stage({ ...review, fixRounds: next })}>
                <Stepper.Minus data-action="step-fix-rounds" data-step="-1" aria-label="Fewer fix rounds" />
                <Stepper.Value name="fixRounds" data-part="fix-rounds" />
                <Stepper.Plus data-action="step-fix-rounds" data-step="1" aria-label="More fix rounds" />
              </Stepper>
            </div>
          )}
          {sources === null ? null : <SourceOf chip={sources.fixRounds} />}
        </div>
      </div>
    </Stack>
  );
}

/** A setting's origin as a chip. */
function chipOf(origin: NonNullable<ShownSetting["setting"]["origin"]>): SourceChip {
  return { chip: origin.source, words: origin.words };
}

/** A part's source chip. */
function SourceOf({ chip }: { chip: SourceChip }) {
  return <MonoChip.Source source={chip.chip}>{chip.words}</MonoChip.Source>;
}

/** "Claude · opus"; "Claude · the highest model" for none (issue #107: it runs on the ceiling). */
function claudeWords(modelClass: ModelClass | null, classes: ClassLabels | null): string {
  return `Claude · ${modelClass === null ? "the highest model" : classWords(modelClass, classes)}`;
}
