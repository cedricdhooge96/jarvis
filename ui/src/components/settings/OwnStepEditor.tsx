import { useRef, useState, type ReactNode } from "react";
import { useWide } from "../../hooks/useWide";
import { bytesOf, MAX_INSTRUCTIONS, OWN_ANCHOR, OWN_POINT_ORDER, ownAllowed, ownNumbers } from "../../model/flowLayers";
import { OWN_AT_THE_DESKTOP, ownStepRefusal, ownText } from "../../model/settings/flows";
import { commandRefusal } from "../../model/settings/setupRows";
import type { ReviewerTools } from "../../model/reviewRows";
import { STEPS } from "../../model/strip";
import type { ClassLabels } from "../../protocol/generated/ClassLabels";
import type { OwnPoint } from "../../protocol/generated/OwnPoint";
import type { OwnStep } from "../../protocol/generated/OwnStep";
import type { OwnStepKind } from "../../protocol/generated/OwnStepKind";
import type { ReviewSetup } from "../../protocol/generated/ReviewSetup";
import type { RunWhen } from "../../protocol/generated/RunWhen";
import { Button } from "../ui/Button";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import { MonoChip } from "../ui/MonoChip";
import { canonicalJson } from "../../model/settings/setupRows";
import { Pane } from "../ui/Pane";
import { ReadOnlyBlock } from "../ui/ReadOnlyBlock";
import { ReadOnlyValue } from "../ui/ReadOnlyValue";
import { Segmented } from "../ui/Segmented";
import { SettingRow } from "../ui/SettingRow";
import { Cluster } from "../ui/Stack";
import { Stepper } from "../ui/Stepper";
import { Switch } from "../ui/Switch";
import { TextArea } from "../ui/TextArea";
import { TextField } from "../ui/TextField";
import { ReviewList } from "./ReviewRows";
import { DECIDES, IF_FAILS, ModelField, RunWhenField, StepPanelFrame } from "./StepPanel";
import { SizeLine } from "../ui/SizeLine";

/** D13's types, in the drawing's order. */
const TYPES: readonly { value: OwnStepKind["kind"]; label: string; does: string }[] = [
  { value: "command", label: "Command", does: "A command must pass." },
  { value: "sessionAgent", label: "Agent · the session", does: "The session agent ends with READY:." },
  { value: "freshAgent", label: "Agent · fresh, read only", does: "The fresh agent ends with PASS or FAIL." },
  { value: "review", label: "Review", does: "Reviewers read the change, as step 9." },
  { value: "gate", label: "Gate", does: "A gate asks you." },
];

/** D13's points in words, and why a type cannot run at one. */
const POINTS: Readonly<Record<OwnPoint, { label: string; why: string }>> = {
  afterPlan: { label: "After the plan", why: "After the plan there is no worktree yet: only a fresh agent on the plan or a gate." },
  afterImplement: { label: "After implement", why: "" },
  beforePr: { label: "Before the PR", why: "" },
  afterCiGreen: { label: "After CI is green", why: "" },
  afterMerge: { label: "After the merge", why: "After the merge the PR is merged: only a fresh agent or a gate." },
};

/** The default reviewers of a review step (as step 9's: one Claude reviewer on the highest model, two rounds). */
const REVIEW: ReviewSetup = { reviewers: [{ kind: "claude", class: null, effort: null }], blocksOn: ["critical", "important"], fixRounds: 2 };

/** A new step's what-runs for `kind`, empty for the user to fill. */
function kindOf(kind: OwnStepKind["kind"]): OwnStepKind {
  switch (kind) {
    case "command":
      return { kind, command: "" };
    case "sessionAgent":
    case "freshAgent":
      return { kind, text: "" };
    case "review":
      return { kind, review: structuredClone(REVIEW) };
    case "gate":
      return { kind, question: "" };
  }
}

/** Whether a step of `kind` takes fix rounds of its own: a command and an agent step (a review's are its reviewers'; a gate has none). */
const takesFixRounds = (kind: OwnStepKind["kind"]) => kind === "command" || kind === "sessionAgent" || kind === "freshAgent";

/** A new own step at `point`: the first type the point allows, on, automatic, Stop when it fails, three fix rounds. */
export function newOwnStep(id: string, point: OwnPoint): OwnStep {
  const kind = TYPES.find((each) => ownAllowed(point, each.value))?.value ?? "gate";
  return {
    id,
    point,
    kind: kindOf(kind),
    name: "",
    settings: { on: true, decides: "automatic", model: null, instructions: null, prompt: null, runWhen: { kind: "always" }, ifFails: "stop", options: takesFixRounds(kind) ? { kind: "checks", fixRounds: 3 } : { kind: "none" } },
  };
}

export type OwnStepEditorProps = {
  /** The flow's own steps as their row shows them (staged, else live), in their order. */
  own: readonly OwnStep[];
  /** The step edited: one of `own`, or a new one not added yet. */
  step: OwnStep;
  /** `new`: CANCEL and ADD STEP; `step`: each change stages the list, and DELETE STEP. */
  mode: "new" | "step";
  /** The built-in steps' numbers of the flow, in order, for the strip row. */
  numbers: readonly string[];
  /** The list waits for Apply (gold). */
  tone: "default" | "set" | "staged";
  /** The step as the applied flow holds it; none for a step not applied yet. While the list waits for Apply, only a value
   * that differs from it is gold (parity M1). */
  live: OwnStep | undefined;
  /** A remote tab (D17): its switches and choices only. */
  remote: boolean;
  classes: ClassLabels | null;
  tools: ReviewerTools;
  /** Stages the flow's whole own-step list (D16). */
  onStage(own: OwnStep[]): void;
  /** The new step was added (its id), Cancel was pressed, or the step was deleted: the editor closes. */
  onDone(added: string | null): void;
  head: "shown" | "dialog";
};

/** A row of the own-step panel: a `SettingRow` with no mark of its own (the step's list carries the staged mark). */
function Row({ label, tone, place, hint, children }: { label: string; tone: OwnStepEditorProps["tone"]; place?: "end" | "under"; hint?: ReactNode; children: ReactNode }) {
  return (
    <SettingRow label={label} mark="" tone={tone} place={place} hint={hint}>
      {children}
    </SettingRow>
  );
}

/**
 * An own step's panel (the pick S1-A, D13, D14, D17): board 3.6's step panel with an own step's rows, in its frame
 * (`StepPanelFrame`) and the violet `Yours` chip. Type (editable on a new step only, each type a point does not allow
 * disabled with its reason in words; a chip after), Name, the type's own field (the command in mono, refused inline with
 * the engine's words; the agent's text; the reviewers; the gate's question), Where it runs (a point the type does not
 * allow disabled, with its reason), On and Who decides (Ask me gold, Automatic neutral), Fix rounds (not on a gate or a
 * review), Run when, If it fails, and In the strip (its number from its place, D14). A new step has CANCEL and ADD STEP;
 * an existing one stages each change in its flow's list and has DELETE STEP, which asks first. A remote tab changes the
 * switch and the choices only: the rest reads, one lock line says so, and there is no DELETE STEP.
 */
export function OwnStepEditor({ own, step: given, mode, numbers, tone, live, remote, classes, tools, onStage, onDone, head }: OwnStepEditorProps) {
  const wide = useWide();
  const [draft, setDraft] = useState(given);
  const [deleting, setDeleting] = useState(false);
  const deleteRef = useRef<HTMLButtonElement>(null);
  const step = mode === "new" ? draft : given;
  const list = mode === "new" ? [...own, step] : own;
  const number = ownNumbers(list).get(step.id) ?? "";
  const shownTone = mode === "new" ? "default" : tone;
  // Parity M1: while the list waits for Apply, only a value that differs from the applied step is gold, so gold keeps one
  // meaning in the panel; a step not applied yet is gold whole.
  const changed = (pick: (each: OwnStep) => unknown) => live === undefined || canonicalJson(pick(live) ?? null) !== canonicalJson(pick(step) ?? null);
  const toneOf = (pick: (each: OwnStep) => unknown): OwnStepEditorProps["tone"] => (shownTone === "staged" ? (changed(pick) ? "staged" : "default") : shownTone);
  const liveOf = (pick: (each: OwnStep) => unknown): "staged" | "live" => (toneOf(pick) === "staged" ? "staged" : "live");

  function change(next: OwnStep) {
    if (mode === "new") {
      setDraft(next);
    } else {
      onStage(own.map((each) => (each.id === next.id ? next : each)));
    }
  }
  const set = (settings: Partial<OwnStep["settings"]>) => change({ ...step, settings: { ...step.settings, ...settings } });
  const kind = step.kind.kind;
  const refusal = ownStepRefusal(step);
  const commandWhy = step.kind.kind === "command" && step.kind.command !== "" ? commandRefusal(step.kind.command) : null;

  const typeRow =
    mode === "new" && !remote ? (
      <Row
        label="Type"
        tone={shownTone}
        place="under"
        hint={
          <>
            <span>{TYPES.map((each) => each.does).join(" ")}</span>
            {TYPES.some((each) => !ownAllowed(step.point, each.value)) ? <span data-part="type-reasons">{POINTS[step.point].why}</span> : null}
          </>
        }
      >
        <Segmented
          label="Type"
          labelLook="hidden"
          value={kind}
          options={TYPES.map((each) => ({ value: each.value, label: each.label, disabled: !ownAllowed(step.point, each.value) }))}
          onValueChange={(next) => change({ ...step, kind: kindOf(next), settings: { ...step.settings, options: takesFixRounds(next) ? { kind: "checks", fixRounds: 3 } : { kind: "none" } } })}
        />
      </Row>
    ) : (
      <Row label="Type" tone={toneOf((each) => each.kind.kind)}>
        <MonoChip.Tag data-part="own-type">{TYPES.find((each) => each.value === kind)?.label}</MonoChip.Tag>
      </Row>
    );

  const whatRuns = (() => {
    const kindNow = step.kind;
    switch (kindNow.kind) {
      case "command":
        return (
          <Row label="Command" tone={toneOf((each) => each.kind)} place="under" hint={remote ? null : "Runs in the Item's worktree under the session lock. A fail goes to the session as a fix round."}>
            {remote ? (
              <ReadOnlyBlock look="text" data-part="read-only-value" text={kindNow.command} />
            ) : (
              <TextField look="command" label="Command" labelLook="hidden" placeholder="npm run lint" value={kindNow.command} error={commandWhy} onChange={(event) => change({ ...step, kind: { kind: "command", command: event.target.value } })} />
            )}
          </Row>
        );
      case "sessionAgent":
      case "freshAgent":
      case "gate": {
        const text = ownText(step) ?? "";
        const label = kindNow.kind === "gate" ? "Question" : "Agent's text";
        return (
          <Row
            label={label}
            tone={toneOf((each) => each.kind)}
            place="under"
            hint={remote ? null : <SizeLine data-part="size" bytes={bytesOf(text)} limit={MAX_INSTRUCTIONS} />}
          >
            {remote ? (
              <ReadOnlyValue>{text === "" ? "none" : text}</ReadOnlyValue>
            ) : (
              <TextArea
                look="field"
                label={label}
                labelLook="hidden"
                value={text}
                placeholder={kindNow.kind === "gate" ? "Is the change ready for the PR?" : "What the agent does in this step."}
                onChange={(event) => change({ ...step, kind: kindNow.kind === "gate" ? { kind: "gate", question: event.target.value } : { kind: kindNow.kind, text: event.target.value } })}
              />
            )}
          </Row>
        );
      }
      case "review":
        // The review is one value of the step: its parts have no layer chips and no Reset (`sources` none).
        return (
          <Row label="Reviewers" tone={toneOf((each) => each.kind)} place="under">
            <ReviewList review={kindNow.review} sources={null} readOnly={remote} tone={liveOf((each) => each.kind)} classes={classes} tools={tools} onChange={(review) => change({ ...step, kind: { kind: "review", review } })} />
          </Row>
        );
    }
  })();

  const pointRow = remote ? (
    <Row label="Where it runs" tone={toneOf((each) => each.point)}>
      <ReadOnlyValue>{POINTS[step.point].label}</ReadOnlyValue>
    </Row>
  ) : (
    <Row
      label="Where it runs"
      tone={toneOf((each) => each.point)}
      place="under"
      hint={
        <>
          <span>Each point offers only the types that can work there.</span>
          {OWN_POINT_ORDER.some((point) => !ownAllowed(point, kind)) ? <span data-part="point-reasons">{OWN_POINT_ORDER.filter((point) => !ownAllowed(point, kind)).map((point) => POINTS[point].why).join(" ")}</span> : null}
        </>
      }
    >
      <Segmented
        label="Where it runs"
        labelLook="hidden"
        value={step.point}
        options={OWN_POINT_ORDER.map((point) => ({ value: point, label: POINTS[point].label, disabled: !ownAllowed(point, kind) }))}
        onValueChange={(point) => change({ ...step, point, settings: { ...step.settings, runWhen: point === "afterPlan" && (step.settings.runWhen.kind === "paths" || step.settings.runWhen.kind === "part") ? { kind: "always" } : step.settings.runWhen } })}
      />
    </Row>
  );

  const fixRounds = step.settings.options.kind === "checks" ? step.settings.options.fixRounds : null;
  // The phone shows the step's neighbours only (the pick's phone).
  const whole = stripOf(numbers, list);
  const at = whole.indexOf(number);
  const strip = wide || at < 0 ? whole : whole.slice(Math.max(0, at - 1), at + 2);

  return (
    <StepPanelFrame
      step={mode === "new" ? "new" : step.id}
      own={mode}
      number={mode === "new" ? `Your step · new ${number}` : `Your step ${number}`}
      name={step.name === "" ? "Unnamed" : step.name}
      head={head}
      chips={<MonoChip.Own>Yours</MonoChip.Own>}
    >
      {remote ? (
        <Pane.Note tone="muted" data-part="own-lock">
          {OWN_AT_THE_DESKTOP}
        </Pane.Note>
      ) : null}
      {typeRow}
      <Row label="Name" tone={toneOf((each) => each.name)}>
        {remote ? <ReadOnlyValue>{step.name}</ReadOnlyValue> : <TextField look="line" label="Name" labelLook="hidden" placeholder="Lint" value={step.name} onChange={(event) => change({ ...step, name: event.target.value })} />}
      </Row>
      {whatRuns}
      {pointRow}
      {kind === "sessionAgent" || kind === "freshAgent" ? (
        // D13: an agent step runs on the step's model (none: the engine's choice), as a built-in agent step.
        <Row label="Model" tone={toneOf((each) => each.settings.model)}>
          <ModelField label="Model" value={step.settings.model} classes={classes} stage={(next) => set({ model: next as OwnStep["settings"]["model"] })} onReset={() => set({ model: null })} />
        </Row>
      ) : null}
      <Row label="On" tone={toneOf((each) => each.settings.on)}>
        <Switch checked={step.settings.on} tone={liveOf((each) => each.settings.on)} label={step.settings.on ? "On" : "Off"} width="fit" onCheckedChange={(on) => set({ on })} />
      </Row>
      {kind === "gate" ? null : (
        <Row label="Who decides" tone={toneOf((each) => each.settings.decides)}>
          <Segmented label="Who decides" labelLook="hidden" tone={liveOf((each) => each.settings.decides)} value={step.settings.decides} options={DECIDES} onValueChange={(decides) => set({ decides })} />
        </Row>
      )}
      {fixRounds === null ? null : (
        <Row label="Fix rounds" tone={toneOf((each) => each.settings.options)}>
          <Stepper value={fixRounds} min={0} max={5} label="Fix rounds" labelLook="hidden" tone={liveOf((each) => each.settings.options)} onChange={(next) => set({ options: { kind: "checks", fixRounds: next } })}>
            <Stepper.Minus aria-label="Fewer fix rounds" />
            <Stepper.Value name="ownFixRounds" />
            <Stepper.Plus aria-label="More fix rounds" />
          </Stepper>
        </Row>
      )}
      <Row label="Run when" tone={toneOf((each) => each.settings.runWhen)} place="under">
        <RunWhenField label="Run when" value={step.settings.runWhen} ratingAsks={false} paths={step.point !== "afterPlan"} stage={(next) => set({ runWhen: next as RunWhen })} />
      </Row>
      <Row label="If it fails" tone={toneOf((each) => each.settings.ifFails)}>
        <Segmented label="If it fails" labelLook="hidden" tone={liveOf((each) => each.settings.ifFails)} value={step.settings.ifFails} options={IF_FAILS} onValueChange={(ifFails) => set({ ifFails })} />
      </Row>
      <Row label="In the strip" tone={toneOf((each) => each.point)} place="under" hint={`Shown as ${number}. Its id ${step.id} stays when steps move; only the number follows the place.`}>
        <Cluster data-part="own-strip">
          {strip.map((each) =>
            each === number ? (
              <MonoChip.Own key={each} data-part="own-mark">
                {each}
              </MonoChip.Own>
            ) : (
              <MonoChip.Tag key={each}>{each}</MonoChip.Tag>
            ),
          )}
        </Cluster>
      </Row>
      {mode === "new" ? (
        <Pane.Actions>
          <Button variant="ghost" data-action="cancel-own-step" onClick={() => onDone(null)}>
            Cancel
          </Button>
          <Button
            variant="primary"
            data-action="add-own-step-confirm"
            aria-disabled={refusal === null ? undefined : "true"}
            onClick={() => {
              if (refusal === null) {
                onStage([...own, step]);
                onDone(step.id);
              }
            }}
          >
            {`Add step ${number}`}
          </Button>
        </Pane.Actions>
      ) : remote ? null : (
        <Pane.Actions>
          <Button ref={deleteRef} variant="danger" data-action="delete-own-step" onClick={() => setDeleting(true)}>
            Delete step
          </Button>
          <ConfirmDialog
            open={deleting}
            title={`Delete step ${number} ${step.name}?`}
            detail="It waits for Apply, as every change here."
            confirmLabel="Delete step"
            tone="danger"
            onConfirm={() => {
              setDeleting(false);
              onStage(own.filter((each) => each.id !== step.id));
              onDone(null);
            }}
            onCancel={() => setDeleting(false)}
            returnFocus={deleteRef}
          />
        </Pane.Actions>
      )}
      {mode === "new" && refusal !== null ? (
        <Pane.Note tone="muted" data-part="own-refusal">
          {`Add step waits: ${refusal}.`}
        </Pane.Note>
      ) : null}
    </StepPanelFrame>
  );
}

/** The flow's strip with the own steps in place: every number, in order (D14). */
function stripOf(numbers: readonly string[], own: readonly OwnStep[]): string[] {
  const owned = ownNumbers(own);
  return numbers.flatMap((each) => [
    each,
    ...OWN_POINT_ORDER.filter((point) => STEPS[OWN_ANCHOR[point]].number === each).flatMap((point) => own.filter((step) => step.point === point).map((step) => owned.get(step.id) ?? "")),
  ]);
}
