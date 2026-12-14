import { useId, type ReactNode } from "react";
import { bytesOf, MAX_INSTRUCTIONS } from "../../model/flowLayers";
import {
  FIELD_HELP,
  fieldLabel,
  SEND_REVIEW_LINE,
  SHARED_LINE,
  STEP_HELP,
  START_LINE,
  WORKSPACE_LINE,
  type StepField,
} from "../../model/settings/flows";
import type { ShownSetting } from "../../model/settings/rows";
import type { SettingKey, SettingValue } from "../../model/settings/settings";
import { setupValueOf, stagedSetup } from "../../model/settings/setupRows";
import { READ_ONLY_REPO_NOTE } from "../../model/role";
import type { ReviewerTools } from "../../model/reviewRows";
import { STEPS as LADDER, tierWords } from "../../model/tiers";
import type { BuiltInStep } from "../../protocol/generated/BuiltInStep";
import type { ClassLabels } from "../../protocol/generated/ClassLabels";
import type { RunWhen } from "../../protocol/generated/RunWhen";
import type { StepOptions } from "../../protocol/generated/StepOptions";
import type { StepView } from "../../protocol/generated/StepView";
import { Button } from "../ui/Button";
import { Help } from "../ui/Help";
import { MonoChip } from "../ui/MonoChip";
import { Pane } from "../ui/Pane";
import { ReadOnlyValue } from "../ui/ReadOnlyValue";
import { PanelHeading } from "../ui/PanelHeading";
import { SettingRow } from "../ui/SettingRow";
import { SizeLine } from "../ui/SizeLine";
import { Segmented } from "../ui/Segmented";
import { Select } from "../ui/Select";
import { Cluster, Stack } from "../ui/Stack";
import { Stepper } from "../ui/Stepper";
import { Switch } from "../ui/Switch";
import { TextArea } from "../ui/TextArea";
import { TextField } from "../ui/TextField";
import { TickList } from "../ui/TickList";
import { ReviewRows } from "./ReviewRows";
import { ShownSettingRow } from "./ShownSettingRow";

export type StepPanelProps = {
  step: StepView;
  /** The step's settings as their rows show them, by field (`flowSettingsOf`); a field it has no setting for shows no row. */
  shown: ReadonlyMap<StepField, ShownSetting>;
  /** The badge of a step that holds a value set at this layer: `This repo`, or `My default` in My defaults. */
  here: string | null;
  /** The on steps that need this one while it is staged or set off ("After the merge needs Merge"). */
  neededBy: readonly string[];
  /** Whether "If it fails: Skip" is offered (D11: never on a Required step or one an on step needs). */
  maySkip: boolean;
  /** Step 6's facts, the Setup's install and files to copy (D2); none outside a repository. */
  workspace: { install: string | null; filesToCopy: readonly string[] } | null;
  /** Step 6's link to the Setup tab; none outside a repository. */
  onOpenSetup: (() => void) | null;
  classes: ClassLabels | null;
  tools: ReviewerTools;
  onStage(key: SettingKey, value: SettingValue): void;
  /** `shown` (default): its own heading, beside the list; `dialog`: the phone's sheet, whose title names the step. */
  head?: "shown" | "dialog";
  /** The step's full prompt (D15): its setting as its row shows it, and the editor it opens; none for a step no agent reads. */
  prompt?: { shown: ShownSetting | undefined; onOpen(): void; remote: boolean } | null;
};

/** The steps a "Run when: paths" rule may take: step 8 and later (D12). */
const PATH_STEPS: ReadonlySet<BuiltInStep> = new Set(["checks", "review", "qa", "publish", "follow", "merge", "afterMerge", "cleanUp"]);

/** Who decides: Automatic neutral, Ask me gold when checked (board 3.6's chips, the pick S1-A's change 4). */
export const DECIDES = [
  { value: "automatic", label: "Automatic", who: "auto" },
  { value: "askMe", label: "Ask me", who: "you" },
] as const;

export const IF_FAILS = [
  { value: "stop", label: "Stop" },
  { value: "retry", label: "Retry" },
  { value: "askMe", label: "Ask me" },
  { value: "skip", label: "Skip" },
] as const;

const SIZES = [
  { value: "one", label: "One file" },
  { value: "few", label: "A few files" },
  { value: "many", label: "Many files" },
  { value: "repos", label: "Several repositories" },
] as const;


/**
 * One step's panel (board 3.6's right column, the phone's sheet; spec §6.2; D9, D12, D20, D21): its number and name, the
 * `This repo` badge, then a row per value it has: On (none on a Required step), Who decides (Automatic or Ask me), the
 * model, Your instructions (4 KiB at most: a longer text stays and says so, D15), Run when, If it fails, and the step's
 * own options (step 9's review group, Ruling R2). A fixed "who decides" and a fixed If it fails read their value, "Fixed
 * for this step" (Rulings R7, R8). Each row shows its source chip and, where it is set at this layer
 * or staged, Reset (back one layer). Step 2 says it is the same in every flow (D2); step 3 says the start is the start
 * card's (D21); step 6 shows the Setup's install and files to copy, with a link to Setup. A step an agent reads ends with
 * its Full prompt row, which opens the full-prompt editor (`PromptEditor`, Task 14). A change waits for Apply. A
 * remote tab reads Your instructions and step 9's review settings (D17). The frame (`StepPanelFrame`) is an own step's
 * panel's too (`OwnStepEditor`).
 */
export function StepPanel({ step, shown, here, neededBy, maySkip, workspace, onOpenSetup, classes, tools, onStage, head = "shown", prompt = null }: StepPanelProps) {
  const key = step.key as BuiltInStep;
  const options = step.settings.options.kind;
  const rows = [...shown.entries()];
  return (
    <StepPanelFrame step={key} number={`Step ${step.number}`} name={step.name} head={head} help={STEP_HELP[key]} chips={here === null ? null : <MonoChip.Here>{here}</MonoChip.Here>}>
      {key === "rate" ? <StepLine>{SHARED_LINE}</StepLine> : null}
      {key === "start" ? <StepLine>{START_LINE}</StepLine> : null}
      {key === "sendReview" ? <StepLine>{SEND_REVIEW_LINE}</StepLine> : null}
      {key === "workspace" && workspace !== null ? (
        <Pane.Note tone="plain" data-part="workspace-facts">
          {`${WORKSPACE_LINE} Install: ${workspace.install ?? "none"}. Files to copy: ${workspace.filesToCopy.length === 0 ? "none" : workspace.filesToCopy.join(", ")}.`}
          {onOpenSetup === null ? null : (
            <>
              {" "}
              <Button variant="link" data-action="open-setup" onClick={onOpenSetup}>
                Open Setup
              </Button>
            </>
          )}
        </Pane.Note>
      ) : null}
      {rows.map(([field, row]) => (
        <FieldRow key={field} field={field} label={fieldLabel(field, options)} shown={row} step={key} neededBy={neededBy} maySkip={maySkip} classes={classes} tools={tools} onStage={onStage} />
      ))}
      {prompt === null ? null : <FullPromptRow {...prompt} />}
    </StepPanelFrame>
  );
}

export type StepPanelFrameProps = {
  /** The step's key (`plan`, `o3`), or `new` for an own step not added yet. */
  step: string;
  /** "Step 9", "Your step · new 7a". */
  number: string;
  name: string;
  head: "shown" | "dialog";
  /** The chips beside the heading: `This repo`, `Yours`. */
  chips: ReactNode;
  /** `data-own` of an own step's panel: `new` before it is added, `step` after. */
  own?: "new" | "step";
  /** What the step does, when it runs, an example (issue #6): a ? beside the heading ("Help: step 9 Review") shows it in a popover (issue #61); none for an own step. */
  help?: string;
  children: ReactNode;
};

/**
 * The step panel's frame (board 3.6's right column, the phone's sheet): a group named by its heading, the step's number
 * and name, its chips, then its rows. A built-in step's panel and an own step's (`OwnStepEditor`, the pick S1-A) share it.
 */
export function StepPanelFrame({ step, number, name, head, chips, own, help: helpWords, children }: StepPanelFrameProps) {
  const headingId = useId();
  return (
    <div
      role="group"
      data-part="step-panel"
      data-step={step}
      data-own={own}
      {...(head === "shown" ? { "aria-labelledby": headingId } : { "aria-label": `${number} ${name}` })}
      className="flex min-w-0 flex-col gap-3 wide:gap-2"
    >
      <Cluster>
        {head === "shown" ? <PanelHeading id={headingId} lead={number} name={name} /> : null}
        {chips}
        <Help about={`${number.toLowerCase()} ${name}`} words={helpWords} />
      </Cluster>
      {children}
    </div>
  );
}

/** The step's full prompt (D15): where it comes from, and the link to its editor (a page of the Flows tab). */
function FullPromptRow({ shown, onOpen, remote }: { shown: ShownSetting | undefined; onOpen(): void; remote: boolean }) {
  const tone = shown?.tone ?? "default";
  // A staged Reset shows its layer below's value, so it reads as one by `followsDefault` (I1 of Task 14's review).
  const words = tone === "staged" ? (shown?.followsDefault === true ? "STAGED · back one layer" : "STAGED · a new text") : tone === "set" ? "set here" : "the built-in text, or a lower layer's";
  return (
    <SettingRow label="Full prompt" mark={words} tone={tone} data-part="full-prompt" help={FIELD_HELP.prompt}>
      <Button variant="link" data-action="open-prompt" onClick={onOpen}>
        {remote ? "Read the full prompt" : "Edit the full prompt"}
      </Button>
    </SettingRow>
  );
}

/** A line under the heading that says where a step's value lives (steps 2 and 3), or what a step never does (V2). */
function StepLine({ children }: { children: ReactNode }) {
  return (
    <p data-part="step-line" className="text-sm text-fg-muted">
      {children}
    </p>
  );
}

type FieldRowProps = {
  field: StepField;
  label: string;
  shown: ShownSetting;
  step: BuiltInStep;
  neededBy: readonly string[];
  maySkip: boolean;
  classes: ClassLabels | null;
  tools: ReviewerTools;
  onStage(key: SettingKey, value: SettingValue): void;
};

/** One value's row: its control (or its words, read only), its chip, Reset where it applies. */
function FieldRow({ field, label, shown, step, neededBy, maySkip, classes, tools, onStage }: FieldRowProps) {
  const { setting } = shown;
  // A fixed value (Rulings R7, R8) is read only everywhere; a remote tab's desktop-only value too (D17).
  const readOnly = setting.fixed !== undefined || (setting.offer !== undefined && setting.offer.values.length === 0);
  const value = setupValueOf(shown.value);
  const stage = (next: unknown) => onStage(setting.key, stagedSetup(next));
  const tone = shown.tone === "staged" ? "staged" : "live";
  const reset = shown.followsDefault || readOnly || setting.noReset === true ? {} : { onUseDefault: () => onStage(setting.key, null) };

  if (field === "options" && step === "review") {
    // Step 9's review group (`ReviewRows`): it stages the reviewers, what blocks and the fix rounds; the focus is kept.
    const options = value as Extract<StepOptions, { kind: "review" }>;
    return (
      <Stack gap="normal">
        <ReviewRows
          shown={shown}
          label={label}
          classes={classes}
          tools={tools}
          onStage={(key, next) => onStage(key, next === null ? null : stagedSetup({ kind: "review", focus: options.focus, ...(setupValueOf(next) as object) }))}
        />
        <FocusField options={options} readOnly={readOnly} stage={stage} />
      </Stack>
    );
  }

  const control = (() => {
    if (setting.fixed !== undefined) {
      return <ReadOnlyValue data-part="fixed">{setting.show(shown.value)}</ReadOnlyValue>;
    }
    switch (field) {
      case "on":
        return (
          <Stack gap="tight">
            <Switch checked={value === true} tone={tone} label={value === true ? "On" : "Off"} width="fit" onCheckedChange={stage} />
            {value !== true && neededBy.length > 0 ? (
              <p data-part="needed-by" className="text-sm text-danger" role="status">
                {`${neededBy.join(". ")}.`}
              </p>
            ) : null}
          </Stack>
        );
      case "decides": {
        // The engine refuses Automatic of a Review request flow's write outside the desktop's repository layer
        // (`flow::sets_a_review_write_to_automatic`): offered, it would only fail at Apply.
        const { offer, note } = setting;
        const options = offer === undefined ? DECIDES : DECIDES.map((each) => ({ ...each, disabled: !offer.values.includes(stagedSetup(each.value)) }));
        const choice = <Segmented label={label} labelLook="hidden" tone={tone} value={value === "askMe" ? "askMe" : "automatic"} options={options} onValueChange={stage} />;
        return note === undefined ? (
          choice
        ) : (
          <Stack gap="tight">
            {choice}
            <Pane.Note tone="muted" size="small" data-part="decides-note">
              {note}
            </Pane.Note>
          </Stack>
        );
      }
      case "model":
        return <ModelField label={label} value={value} classes={classes} stage={stage} onReset={() => onStage(setting.key, null)} />;
      case "instructions":
        return readOnly ? (
          <ReadOnlyValue>{typeof value === "string" && value !== "" ? value : "none"}</ReadOnlyValue>
        ) : (
          <InstructionsField label={label} value={value} below={setupValueOf(setting.fallback)} stage={stage} />
        );
      case "runWhen":
        return <RunWhenField label={label} value={value as RunWhen} ratingAsks={step === "plan"} paths={PATH_STEPS.has(step)} stage={stage} />;
      case "ifFails":
        return <Segmented label={label} labelLook="hidden" tone={tone} value={String(value)} options={IF_FAILS.filter((each) => maySkip || each.value !== "skip")} onValueChange={stage} />;
      case "options":
        return <OptionsField label={label} options={value as StepOptions} tone={tone} classes={classes} stage={stage} />;
    }
  })();

  return (
    <ShownSettingRow shown={shown} label={label} place={field === "instructions" || field === "options" ? "under" : "end"} {...(readOnly ? { note: setting.fixed ?? READ_ONLY_REPO_NOTE } : {})} {...reset}>
      {control}
    </ShownSettingRow>
  );
}

/** The model: the engine's choice while none is set, From the rating, or a ladder step. */
export function ModelField({ label, value, classes, stage, onReset }: { label: string; value: unknown; classes: ClassLabels | null; stage(next: unknown): void; onReset(): void }) {
  const choice = value as { kind: "fromRating" } | { kind: "cell"; step: string } | null;
  const current = choice === null ? "none" : choice.kind === "fromRating" ? "fromRating" : choice.step;
  const options = [
    ...(choice === null ? [{ value: "none", label: "The engine's choice" }] : []),
    { value: "fromRating", label: "From the rating" },
    ...LADDER.map((step) => ({ value: step, label: tierWords(step, classes) })),
  ];
  return (
    <Select
      label={label}
      labelLook="hidden"
      value={current}
      options={options}
      onValueChange={(next) => (next === "none" ? onReset() : stage(next === "fromRating" ? { kind: "fromRating" } : { kind: "cell", step: next }))}
    />
  );
}

/** Your instructions: the text, its size, and over 4 KiB the words that say why Apply waits (D15). */
function InstructionsField({ label, value, below, stage }: { label: string; value: unknown; below: unknown; stage(next: unknown): void }) {
  const text = typeof value === "string" ? value : "";
  // An emptied box is Reset: the layer below's instructions come back, so it says so (Minor 2 of Task 13's review).
  const comesBack = text === "" && typeof below === "string" && below.trim() !== "";
  return (
    <Stack gap="tight">
      <TextArea look="field" label={label} labelLook="hidden" value={text} placeholder="none" onChange={(event) => stage(event.target.value === "" ? null : event.target.value)} />
      <SizeLine data-part="size" bytes={bytesOf(text)} limit={MAX_INSTRUCTIONS} />
      {comesBack ? <Pane.Note tone="muted" data-part="instructions-below">Empty: the layer below's instructions apply.</Pane.Note> : null}
    </Stack>
  );
}

/**
 * Run when: one condition (D12): always, the rating asks (step 5: `ratingAsks`), a label, paths (step 8 on, an own step
 * after implement: `paths`), a size, a part.
 */
export function RunWhenField({ label, value, ratingAsks, paths, stage }: { label: string; value: RunWhen; ratingAsks: boolean; paths: boolean; stage(next: unknown): void }) {
  const kinds = [
    { value: "always", label: "Always" },
    ...(ratingAsks ? [{ value: "ratingAsks", label: "When the rating asks" }] : []),
    { value: "label", label: "A label" },
    ...(paths ? [{ value: "paths", label: "Paths match" }] : []),
    { value: "sizeAtLeast", label: "A size at least" },
    // A part is read from the change too (D12): where paths may be.
    ...(paths ? [{ value: "part", label: "A part" }] : []),
  ];
  const pick = (kind: string) => {
    switch (kind) {
      case "label":
        return stage({ kind, label: "" });
      case "paths":
        return stage({ kind, paths: [] });
      case "sizeAtLeast":
        return stage({ kind, size: "few" });
      case "part":
        return stage({ kind, part: "" });
      default:
        return stage({ kind });
    }
  };
  return (
    <Cluster>
      <Select label={label} labelLook="hidden" width="wide" value={value.kind} options={kinds} onValueChange={pick} />
      {value.kind === "label" ? <TextField look="line" label="The label" labelLook="hidden" placeholder="label" value={value.label} onChange={(event) => stage({ kind: "label", label: event.target.value })} /> : null}
      {value.kind === "paths" ? (
        <TextField look="line" label="The paths, between commas" labelLook="hidden" placeholder="src/**, docs/*.md" value={value.paths.join(", ")} onChange={(event) => stage({ kind: "paths", paths: event.target.value.split(",").map((path) => path.trim()) })} />
      ) : null}
      {value.kind === "sizeAtLeast" ? (
        <Select label="The size" labelLook="hidden" width="wide" value={value.size} options={SIZES} onValueChange={(size) => stage({ kind: "sizeAtLeast", size })} />
      ) : null}
      {value.kind === "part" ? <TextField look="line" label="The part's folder" labelLook="hidden" placeholder="apps/web" value={value.part} onChange={(event) => stage({ kind: "part", part: event.target.value })} /> : null}
    </Cluster>
  );
}

/** Step 9's focus: what the reviewers look at first; none is everything (desktop-only, Ruling R2). */
function FocusField({ options, readOnly, stage }: { options: Extract<StepOptions, { kind: "review" }>; readOnly: boolean; stage(next: unknown): void }) {
  return readOnly ? (
    <ReadOnlyValue data-part="focus">{options.focus ?? "everything"}</ReadOnlyValue>
  ) : (
    <TextField look="line" label="Focus" placeholder="everything" value={options.focus ?? ""} onChange={(event) => stage({ ...options, focus: event.target.value === "" ? null : event.target.value })} />
  );
}

const PLAN_FIELDS = [
  { value: "outcome", label: "Outcome" },
  { value: "approach", label: "Approach" },
  { value: "changes", label: "Changes" },
  { value: "notDoing", label: "Not doing" },
  { value: "doneWhen", label: "Done when" },
  { value: "youDecide", label: "You decide" },
  { value: "risks", label: "Risks" },
  { value: "steps", label: "Steps" },
] as const;

/** A step's own options (D9), by their kind; step 9's are `ReviewRows`. */
function OptionsField({ label, options, tone, classes, stage }: { label: string; options: StepOptions; tone: "live" | "staged"; classes: ClassLabels | null; stage(next: unknown): void }) {
  switch (options.kind) {
    case "issue":
      return (
        <Segmented
          label={label}
          labelLook="hidden"
          tone={tone}
          value={options.creation}
          options={[
            { value: "draftAndConfirm", label: "Draft and confirm" },
            { value: "createAtOnce", label: "Create at once" },
            { value: "noIssue", label: "No issue" },
          ]}
          onValueChange={(creation) => stage({ ...options, creation })}
        />
      );
    case "rate":
      return (
        <Stack gap="normal">
          <Cluster>
            <Select width="wide" label="Model for rating" value={options.model.class} options={(["c1", "c2", "c3", "c4"] as const).map((each) => ({ value: each, label: classes?.[each] ?? each }))} onValueChange={(cls) => stage({ ...options, model: { ...options.model, class: cls } })} />
            <Select width="short" label="Effort" value={options.model.effort} options={(["low", "medium", "high", "xhigh"] as const).map((each) => ({ value: each, label: each }))} onValueChange={(effort) => stage({ ...options, model: { ...options.model, effort } })} />
          </Cluster>
          <Segmented
            label="What a rating may read"
            tone={tone}
            value={options.access}
            options={[
              { value: "facts", label: "What Jarvis read" },
              { value: "github", label: "Also GitHub" },
              { value: "full", label: "Bash and the web" },
            ]}
            onValueChange={(access) => stage({ ...options, access })}
          />
          <Switch checked={options.trusted} tone={tone} label="I trust this repository's issues" width="fit" onCheckedChange={(trusted) => stage({ ...options, trusted })} />
        </Stack>
      );
    case "design":
      return <TextField look="line" label={label} labelLook="hidden" placeholder="none" value={options.system ?? ""} onChange={(event) => stage({ ...options, system: event.target.value === "" ? null : event.target.value })} />;
    case "plan":
      return (
        <Stack gap="normal">
          <TickList
            label="The plan card's fields"
            items={PLAN_FIELDS}
            values={new Set(options.fields)}
            onToggle={(field, ticked) => stage({ ...options, fields: ticked ? [...options.fields, field] : options.fields.filter((each) => each !== field) })}
          />
          {/* Ruling R52: the order is the ticking order; a control to move a field is a carry. */}
          <Pane.Note tone="muted" data-part="plan-order">
            The fields show in the order you tick them.
          </Pane.Note>
          <Stepper value={options.wordLimit} min={20} max={400} label="About how many words" tone={tone} onChange={(wordLimit) => stage({ ...options, wordLimit })}>
            <Stepper.Minus aria-label="Fewer words" />
            <Stepper.Value name="wordLimit" />
            <Stepper.Plus aria-label="More words" />
          </Stepper>
        </Stack>
      );
    case "implement":
      return <Switch checked={options.testsFirst} tone={tone} label="Tests first" width="fit" onCheckedChange={(testsFirst) => stage({ ...options, testsFirst })} />;
    case "checks":
      return (
        <Stepper value={options.fixRounds} min={0} max={5} label={label} labelLook="hidden" tone={tone} onChange={(fixRounds) => stage({ ...options, fixRounds })}>
          <Stepper.Minus aria-label="Fewer fix rounds" />
          <Stepper.Value name="checkRounds" />
          <Stepper.Plus aria-label="More fix rounds" />
        </Stepper>
      );
    case "openPr":
      // Ruling R21: step 11 resumes the issue's linked PR (Feature, Quick fix) or always opens a new one (Quick task).
      return (
        <Segmented
          label={label}
          labelLook="hidden"
          tone={tone}
          value={options.linkedPr}
          options={[
            { value: "resume", label: "Resume it" },
            { value: "new", label: "Open a new PR" },
          ]}
          onValueChange={(linkedPr) => stage({ ...options, linkedPr })}
        />
      );
    case "follow":
      return (
        <Stack gap="normal">
          <Segmented label="A conflict" tone={tone} value={options.conflict} options={[{ value: "merge", label: "Merge" }, { value: "rebase", label: "Rebase" }]} onValueChange={(conflict) => stage({ ...options, conflict })} />
          <Segmented
            label="PRs Jarvis did not open"
            tone={tone}
            value={options.otherPRs}
            options={[
              { value: "follow", label: "Follow" },
              { value: "mergeOnly", label: "Merge only" },
              { value: "showOnly", label: "Show only" },
            ]}
            onValueChange={(otherPRs) => stage({ ...options, otherPRs })}
          />
        </Stack>
      );
    case "merge":
      return (
        <Stack gap="normal">
          <Segmented
            label="Method"
            labelLook="hidden"
            tone={tone}
            value={options.method}
            options={[
              { value: "squash", label: "Squash" },
              { value: "merge", label: "Merge commit" },
              { value: "rebase", label: "Rebase" },
            ]}
            onValueChange={(method) => stage({ ...options, method })}
          />
          <Segmented
            label="Missing approvals"
            tone={tone}
            value={options.missingApprovals}
            options={[
              { value: "ask", label: "Ask" },
              { value: "wait", label: "Wait" },
              { value: "githubRules", label: "Code host rules" },
            ]}
            onValueChange={(missingApprovals) => stage({ ...options, missingApprovals })}
          />
        </Stack>
      );
    case "afterMerge": {
      const rule = options.cherryPick ?? { field: "", pattern: "", branch: "" };
      const set = (part: "field" | "pattern" | "branch", text: string) => {
        const next = { ...rule, [part]: text };
        stage({ ...options, cherryPick: next.field === "" && next.pattern === "" && next.branch === "" ? null : next });
      };
      return (
        <Stack gap="normal">
          <Cluster>
            <TextField look="line" label="Cherry-pick by the field" placeholder="Release" value={rule.field} onChange={(event) => set("field", event.target.value)} />
            <TextField look="line" label="Its pattern" placeholder="^v(\d+)$" value={rule.pattern} onChange={(event) => set("pattern", event.target.value)} />
            <TextField look="line" label="Onto the branch" placeholder="release/$1" value={rule.branch} onChange={(event) => set("branch", event.target.value)} />
          </Cluster>
          <Segmented
            label="A cherry-pick PR's merge"
            tone={tone}
            value={options.cherryPickMerge}
            options={[
              { value: "merge", label: "Merge" },
              { value: "ask", label: "Ask" },
              { value: "never", label: "Never" },
            ]}
            onValueChange={(cherryPickMerge) => stage({ ...options, cherryPickMerge })}
          />
        </Stack>
      );
    }
    case "review":
    case "none":
      return null;
  }
}
