import { useId, useRef, useState } from "react";
import { useWide } from "../../hooks/useWide";
import { repoFileWords } from "../../model/flowFile";
import { emptyLayer, newestFlowsDoc, ownNumbers } from "../../model/flowLayers";
import {
  builtInSteps,
  changedHere,
  decidesChip,
  deleteFlowRefusal,
  flowKey,
  labelRulesKey,
  layerKey,
  maySkip,
  modelWords,
  MY_DEFAULTS,
  neededBy,
  newOwnStepId,
  ownKey,
  OWN_POINTS,
  STEP_FIELDS,
  stepGroups,
  stepSummary,
  runWhenLabel,
  takesCopies,
  takesIssues,
  takesOwnSteps,
  takesPrompt,
  wholeOf,
  wholeValue,
  type FlowScope,
  type StepField,
  type WholeLayer,
} from "../../model/settings/flows";
import type { ShownSetting } from "../../model/settings/rows";
import type { SettingKey, SettingValue } from "../../model/settings/settings";
import { canonicalJson, setupValueOf, stagedSetup } from "../../model/settings/setupRows";
import type { ReviewerTools } from "../../model/reviewRows";
import type { BuiltInStep } from "../../protocol/generated/BuiltInStep";
import type { ClassLabels } from "../../protocol/generated/ClassLabels";
import type { FlowId } from "../../protocol/generated/FlowId";
import type { FlowView } from "../../protocol/generated/FlowView";
import type { InboxEntry } from "../../protocol/generated/InboxEntry";
import type { RepoFileView } from "../../protocol/generated/RepoFileView";
import type { LabelRule } from "../../protocol/generated/LabelRule";
import type { OwnPoint } from "../../protocol/generated/OwnPoint";
import type { OwnStep } from "../../protocol/generated/OwnStep";
import type { StepKey } from "../../protocol/generated/StepKey";
import type { StepView } from "../../protocol/generated/StepView";
import { Button } from "../ui/Button";
import { ConfirmDialog } from "../ui/ConfirmDialog";
import { PickList } from "../ui/PickList";
import { Split } from "../ui/Split";
import { Dialog } from "../ui/Dialog";
import { MonoChip } from "../ui/MonoChip";
import { Pane } from "../ui/Pane";
import { StepCard } from "../ui/StepCard";
import { Cluster, Stack } from "../ui/Stack";
import { Switch } from "../ui/Switch";
import { Tabs } from "../ui/Tabs";
import { FoldToggle } from "../ui/FoldToggle";
import { Label } from "../ui/Label";
import { TextField } from "../ui/TextField";
import { FlowCompare } from "./FlowCompare";
import { FlowExport, FlowImport, FlowSave } from "./FlowExchange";
import { FlowHistory } from "./FlowHistory";
import { FlowPreview } from "./FlowPreview";
import type { FlowReads } from "./flowReads";
import { LabelRules } from "./LabelRules";
import { newOwnStep, OwnStepEditor } from "./OwnStepEditor";
import { PromptEditor, type PromptRead, type PromptRequest } from "./PromptEditor";
import { StepPanel } from "./StepPanel";

export type FlowsTabProps = {
  /** A repository (`owner/name`), or My defaults (`MY_DEFAULTS`). */
  scope: FlowScope;
  /** The scope's flows as the snapshot shows them (`scopeFlows`). */
  flows: readonly FlowView[];
  /** The scope's flow settings as their rows show them (`flowSettingsOf`, with the draft). */
  settings: readonly ShownSetting[];
  /** The flow shown: the caller's, so a link (the Models tab's "Set in Rate and ask") opens one; Feature when null. */
  flow: FlowId | null;
  onFlow(flow: FlowId): void;
  /** The step whose panel shows beside the list, a built-in step or an own step's id (the phone: none until a card opens its sheet). */
  step: StepKey | null;
  onStep(step: StepKey | null): void;
  classes: ClassLabels | null;
  tools: ReviewerTools;
  /** Step 6's facts (the Setup's install and files to copy); none in My defaults. */
  workspace: { install: string | null; filesToCopy: readonly string[] } | null;
  onOpenSetup: (() => void) | null;
  onStage(key: SettingKey, value: SettingValue): void;
  /** + New flow (D24): a copy of the flow shown under a typed name, sent at once; none where flows cannot be added. */
  onNewFlow: ((from: FlowView, name: string) => void) | null;
  /** Delete flow (Ruling R5): a user flow out of the scope, sent at once after a confirm; none where flows cannot be deleted (a remote tab, My defaults). */
  onDeleteFlow: ((flow: FlowView) => void) | null;
  /** A paired browser (D17): no flow deleted, restored, imported or saved. */
  remote: boolean;
  /**
   * Whether what runs is read only here (D17, `whatRunsLocked`): a remote tab's switches and choices only, no own step
   * added or deleted, no full prompt or Your instructions changed; issue #10's switch lifts it for a repository's flows.
   */
  whatRunsLocked: boolean;
  /** Reads a full prompt for its editor (`prompt.get`). */
  readPrompt(request: PromptRequest): Promise<PromptRead>;
  /** A repository's tools row (board 3.6): its reads, its inbox (the versions' layers) and its flow file; none in My defaults. */
  flowTools: FlowToolsFacts | null;
};

/** What the tools row reads beside the flows: the repository's reads, the inbox slice and the flow file as read. */
export type FlowToolsFacts = { reads: FlowReads; inbox: readonly InboxEntry[]; file: RepoFileView | null };

/** The tools of board 3.6's row, each a page in place of the step list; `save` is Save to the repository's page. */
type Tool = "preview" | "compare" | "history" | "import" | "export" | "save";

/** Each tool's button, in board 3.6's order; Import is the desktop's (D17). */
const TOOLS: readonly { tool: Tool; words: string; desktop: boolean }[] = [
  { tool: "preview", words: "Preview on an issue", desktop: false },
  { tool: "compare", words: "Compare with default", desktop: false },
  { tool: "history", words: "History", desktop: false },
  { tool: "import", words: "Import", desktop: true },
  { tool: "export", words: "Export", desktop: false },
];

/** The step's settings, by field, as their rows show them. */
function shownOf(byKey: ReadonlyMap<SettingKey, ShownSetting>, scope: FlowScope, flow: FlowId, step: BuiltInStep): Map<StepField, ShownSetting> {
  return new Map(
    STEP_FIELDS.flatMap((field) => {
      const shown = byKey.get(flowKey(scope, flow, step, field));
      return shown === undefined ? [] : [[field, shown] as const];
    }),
  );
}

/** A field's value as the row shows it (staged, else live), or the step's own when it has no setting (a Required step's on). */
function valueOf(step: StepView, shown: ReadonlyMap<StepField, ShownSetting>, field: StepField): unknown {
  const row = shown.get(field);
  return row === undefined ? step.settings[field] : setupValueOf(row.value);
}

/** An own step's one line on its card: its command, its text or question, its reviewers. */
function ownSummary(step: OwnStep): string {
  const { kind } = step;
  switch (kind.kind) {
    case "command":
      return kind.command;
    case "sessionAgent":
    case "freshAgent":
      return kind.text;
    case "gate":
      return kind.question;
    case "review":
      return `${kind.review.reviewers.length} ${kind.review.reviewers.length === 1 ? "reviewer" : "reviewers"}; ${kind.review.fixRounds} fix rounds.`;
  }
}

/**
 * Settings › Repositories › Flows, and My defaults' Flows (board 3.6, option A; D6, D13, D14, D21, D23, D24): the flow
 * tabs (the built-in six, then the user's) with "+ New flow" in the tab row, which takes a name and copies the flow
 * shown (sent at once: an action, spec §5), the header chip "Changed here: <n>", a repository's label rules (board 3.6's
 * line and Change, `LabelRules`), then the step list in its groups (Intake, Plan, Build, Ship, Finish; Research and
 * Brainstorm by their own steps), each step a slim card: its number, name and one line, its model, the cyan `This repo`
 * badge, the decides chip (`Auto` or `You`) and its switch, or `Required`. Code flows show their own steps after their
 * points (a violet card with the `Yours` chip, numbered from its place, D14) and the dashed `+ YOUR STEP` rows at D13's
 * five points, which open the own-step editor (`OwnStepEditor`, the pick S1-A); where what runs is locked (a remote tab,
 * unless the desktop lets paired devices change it, issue #10) they read "at the desktop" and do not open (D17). A card opens its step's panel beside the list (`StepPanel`, or an own step's editor);
 * a step an agent reads opens its full prompt (`PromptEditor`, the pick S2-A), a page in place of the list. On the phone
 * the cards fold to their names, the switch and the decides chip change in place, and the panel opens in a sheet.
 * Every value waits for Apply. A repository's tools row (board 3.6, user-flow P4 Task 15) opens a page in place of the
 * list: Preview on an issue (`FlowPreview`, board 3.7), Compare with default (`FlowCompare`), History (`FlowHistory`,
 * whose Restore shows the engine's change from now, then stages the version's mark), Import (`FlowImport`, desktop
 * only, D17: the engine reads the file) and Export (`FlowExport`), names where the repository's flow file stands, and
 * offers Save to the repository on the desktop (D19, `FlowSave`: a page that shows what it writes, then sends); My defaults
 * has none (each tool reads one repository). A new own step's id is minted, `o` and 12 random characters (Ruling R33).
 */
export function FlowsTab({ scope, flows, settings, flow: chosen, onFlow, step: chosenStep, onStep, classes, tools, workspace, onOpenSetup, onStage, onNewFlow, onDeleteFlow, remote, whatRunsLocked, readPrompt, flowTools }: FlowsTabProps) {
  const wide = useWide();
  const flow = flows.find((each) => each.id === chosen) ?? flows[0];
  const [naming, setNaming] = useState(false);
  // The phone's Tools fold (Ruling R43): closed at first.
  const [toolsOpen, setToolsOpen] = useState(false);
  const toolsId = useId();
  const [name, setName] = useState("");
  const [nameError, setNameError] = useState<string | null>(null);
  const [adding, setAdding] = useState<OwnStep | null>(null);
  const [prompt, setPrompt] = useState<BuiltInStep | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [deleteRefused, setDeleteRefused] = useState<string | null>(null);
  const [tool, setTool] = useState<Tool | null>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const promptStep = prompt === null || flow === undefined ? undefined : builtInSteps(flow).find((each) => each.key === prompt);
  if (flow === undefined) {
    return <Dialog.Note>The engine has not said yet.</Dialog.Note>;
  }
  const byKey = new Map(settings.map((shown) => [shown.setting.key, shown]));
  const here = scope === MY_DEFAULTS ? "My default" : "This repo";
  const showsOwn = takesOwnSteps(flow.kind);
  const steps = builtInSteps(flow);
  const stepShown = new Map(steps.map((step) => [step.key, shownOf(byKey, scope, flow.id, step.key)]));
  const on = (key: BuiltInStep) => {
    const step = steps.find((each) => each.key === key);
    return step !== undefined && valueOf(step, stepShown.get(key) ?? new Map(), "on") === true;
  };

  // The flow's own steps as their row shows them (staged, else live), one list (D16).
  const ownRow = byKey.get(ownKey(scope, flow.id));
  const ownValue = ownRow === undefined ? undefined : setupValueOf(ownRow.value);
  const own = Array.isArray(ownValue) ? (ownValue as OwnStep[]) : flow.own;
  const numbers = ownNumbers(own);
  const stageOwn = (next: OwnStep[]) => {
    if (ownRow !== undefined) {
      onStage(ownRow.setting.key, canonicalJson(next));
    }
  };

  const selectedOwn = adding === null ? own.find((each) => each.id === chosenStep) : undefined;
  const selected = adding !== null || selectedOwn !== undefined ? undefined : (steps.find((each) => each.key === chosenStep) ?? (wide ? steps[0] : undefined));
  const showsPanel = adding !== null || selectedOwn !== undefined || selected !== undefined;

  function addFlow() {
    const typed = name.trim();
    if (typed === "") {
      setNameError("Type the new flow's name.");
      return;
    }
    if (flows.some((each) => each.name.toLowerCase() === typed.toLowerCase())) {
      setNameError(`${typed} is a flow already.`);
      return;
    }
    onNewFlow?.(flow as FlowView, typed);
    setNaming(false);
    setName("");
    setNameError(null);
  }

  function addAt(point: OwnPoint) {
    onStep(null);
    setPrompt(null);
    setAdding(newOwnStep(newOwnStepId(), point));
  }

  const panelOf = (head: "shown" | "dialog") => {
    if (adding !== null || selectedOwn !== undefined) {
      const step = adding ?? (selectedOwn as OwnStep);
      return (
        <OwnStepEditor
          key={`${flow.id}:${step.id}:${adding === null ? "step" : `new-${adding.point}`}`}
          own={own}
          step={step}
          mode={adding === null ? "step" : "new"}
          numbers={steps.map((each) => each.number)}
          tone={ownRow?.tone ?? "default"}
          live={flow.own.find((each) => each.id === step.id)}
          remote={whatRunsLocked}
          classes={classes}
          tools={tools}
          onStage={stageOwn}
          onDone={(added) => {
            setAdding(null);
            onStep(added);
          }}
          head={head}
        />
      );
    }
    if (selected === undefined) {
      return null;
    }
    const key = selected.key;
    const shown = stepShown.get(key) ?? new Map<StepField, ShownSetting>();
    const set = [...shown.values()].some((row) => row.setting.source === "set");
    return (
      <StepPanel
        step={selected}
        shown={shown}
        here={set ? here : null}
        neededBy={neededBy(flow, key, on)}
        maySkip={maySkip(flow, key, on)}
        workspace={workspace}
        onOpenSetup={onOpenSetup}
        classes={classes}
        tools={tools}
        onStage={onStage}
        head={head}
        prompt={takesPrompt(key) ? { shown: byKey.get(flowKey(scope, flow.id, key, "prompt")), onOpen: () => setPrompt(key), remote: whatRunsLocked } : null}
      />
    );
  };

  const cardOf = (step: StepView & { key: BuiltInStep }) => {
    const key = step.key;
    const shown = stepShown.get(key) ?? new Map<StepField, ShownSetting>();
    const set = [...shown.values()].some((row) => row.setting.source === "set");
    const decides = valueOf(step, shown, "decides") === "askMe" ? "askMe" : "automatic";
    const decidesRow = shown.get("decides");
    const onRow = shown.get("on");
    const model = modelWords(valueOf(step, shown, "model") as StepView["settings"]["model"], classes);
    const runWhen = runWhenLabel(flow.kind, key);
    return (
      <StepCard key={key} data-step-card={key} selected={wide && selected?.key === key}>
        <StepCard.Open
          number={step.number}
          name={step.name}
          {...(wide ? { summary: stepSummary(key, { ...step.settings, runWhen: valueOf(step, shown, "runWhen") as StepView["settings"]["runWhen"], options: valueOf(step, shown, "options") as StepView["settings"]["options"] }, flow.kind) } : {})}
          aria-pressed={wide ? selected?.key === key : undefined}
          onClick={() => {
            setAdding(null);
            onStep(key);
          }}
        />
        <StepCard.Aside>
          {wide && model !== null ? <MonoChip.Tag>{model}</MonoChip.Tag> : null}
          {wide && runWhen !== null ? (
            <Label size="small" data-part="run-when">
              {runWhen}
            </Label>
          ) : null}
          {/* Board 3.6's phone draws no This repo chip: the name keeps the room (parity M2). */}
          {set && wide ? <MonoChip.Here>{here}</MonoChip.Here> : null}
          {/* The decides chip changes in place on the phone (board 3.6's phone); beside the list it reads, the panel edits. */}
          {!wide && decidesRow !== undefined && decidesRow.setting.offer === undefined ? (
            <StepCard.Decides
              decides={decides}
              tone={decidesRow.tone === "staged" ? "staged" : "live"}
              aria-label={`Who decides step ${step.number} ${step.name}: ${decidesChip(decides)}`}
              onToggle={() => onStage(decidesRow.setting.key, stagedSetup(decides === "askMe" ? "automatic" : "askMe"))}
            />
          ) : (
            <StepCard.Decides decides={decides} tone={decidesRow?.tone === "staged" ? "staged" : "live"} />
          )}
          {step.required ? (
            <StepCard.Required />
          ) : onRow === undefined ? null : (
            <Switch.Bare aria-label={`Step ${step.number} ${step.name}`} checked={valueOf(step, shown, "on") === true} onCheckedChange={(next) => onStage(onRow.setting.key, stagedSetup(next))} />
          )}
        </StepCard.Aside>
      </StepCard>
    );
  };

  /** An own step's card (board 3.6): violet, its number from its place, the `Yours` chip, its command or text. */
  const ownCardOf = (step: OwnStep) => {
    const number = numbers.get(step.id) ?? "";
    const tone = ownRow?.tone === "staged" ? "staged" : "live";
    const change = (next: Partial<OwnStep["settings"]>) => stageOwn(own.map((each) => (each.id === step.id ? { ...each, settings: { ...each.settings, ...next } } : each)));
    const isSelected = wide && selectedOwn?.id === step.id;
    return (
      <StepCard key={step.id} look="own" data-step-card={step.id} selected={isSelected}>
        <StepCard.Open
          number={number}
          name={step.name}
          tag={<MonoChip.Own>Yours</MonoChip.Own>}
          {...(wide ? { summary: ownSummary(step) } : {})}
          aria-pressed={wide ? isSelected : undefined}
          onClick={() => {
            setAdding(null);
            onStep(step.id);
          }}
        />
        <StepCard.Aside>
          {step.kind.kind === "gate" ? null : wide ? (
            <StepCard.Decides decides={step.settings.decides} tone={tone} />
          ) : (
            <StepCard.Decides
              decides={step.settings.decides}
              tone={tone}
              aria-label={`Who decides step ${number} ${step.name}: ${decidesChip(step.settings.decides)}`}
              onToggle={() => change({ decides: step.settings.decides === "askMe" ? "automatic" : "askMe" })}
            />
          )}
          <Switch.Bare aria-label={`Step ${number} ${step.name}`} checked={step.settings.on} onCheckedChange={(next) => change({ on: next })} />
        </StepCard.Aside>
      </StepCard>
    );
  };

  /** The own steps at `point` and its dashed row: it opens the editor, or on a remote tab says where to add one. */
  const pointOf = ({ point, label }: (typeof OWN_POINTS)[number]) => [
    ...own.filter((step) => step.point === point).map(ownCardOf),
    whatRunsLocked ? (
      <StepCard.Slot key={`own-${point}`} data-point={label}>
        + Your step · at the desktop
      </StepCard.Slot>
    ) : (
      <StepCard.AddSlot key={`own-${point}`} data-point={label} aria-label={`+ Your step ${label}`} onClick={() => addAt(point)}>
        + Your step
      </StepCard.AddSlot>
    ),
  ];

  const rulesRow = byKey.get(labelRulesKey(scope));
  const rules = rulesRow === undefined ? null : setupValueOf(rulesRow.value);
  const groups = stepGroups(flow);
  /** A step's Your instructions as their row shows them (staged, else live): the full prompt shows them read only (R6). */
  const instructionsOf = (step: StepView & { key: BuiltInStep }): string | null => {
    const row = stepShown.get(step.key)?.get("instructions");
    const value = row === undefined ? step.settings.instructions : setupValueOf(row.value);
    return typeof value === "string" ? value : null;
  };
  function openTool(next: Tool) {
    setTool(next);
    setPrompt(null);
    setAdding(null);
    onStep(null);
  }

  /** The version a staged Restore holds, read from the draft (a discard or an Undo drops it); none otherwise. */
  const wholeRow = byKey.get(layerKey(scope));
  const restoredStaged = wholeRow?.tone === "staged" ? (wholeOf(wholeRow.value)?.restores ?? null) : null;

  /** Whether any flow value of this scope is staged; and any beside the whole layer (a restore goes alone). */
  const flowsStaged = settings.some((shown) => shown.tone === "staged");
  const othersStaged = settings.some((shown) => shown.tone === "staged" && shown.setting.key !== layerKey(scope));

  /** A whole layer staged for Apply (History's Restore, Import): one change in the bar. */
  const stageWhole = (whole: WholeLayer) => onStage(layerKey(scope), wholeValue(whole));
  const names = (id: FlowId) => flows.find((each) => each.id === id)?.name ?? id;

  /** A tool's page, in place of the step list. */
  const toolPage = (shown: Tool, facts: FlowToolsFacts) => {
    const close = () => setTool(null);
    const now = newestFlowsDoc(facts.inbox, scope)?.layer ?? null;
    switch (shown) {
      case "preview":
        return <FlowPreview key={flow.id} flow={flow} reads={facts.reads} onClose={close} />;
      case "compare":
        return <FlowCompare key={flow.id} flow={flow} reads={facts.reads} names={names} onClose={close} />;
      case "history":
        return (
          <FlowHistory
            reads={facts.reads}
            names={names}
            staged={restoredStaged}
            othersStaged={othersStaged}
            onRestore={
              remote
                ? null
                : // Ruling R9: the mark is what counts; the engine takes the version's whole layer, prompts included.
                  (version) => stageWhole({ layer: now ?? emptyLayer(), restores: version.doc })
            }
            onClose={close}
          />
        );
      case "export":
        return <FlowExport reads={facts.reads} onClose={close} />;
      case "import":
        return <FlowImport reads={facts.reads} names={names} onStage={(layer) => stageWhole({ layer, imported: true })} onClose={close} />;
      case "save":
        return <FlowSave reads={facts.reads} staged={flowsStaged} flowsNow={`${newestFlowsDoc(facts.inbox, scope)?.id ?? "none"}|${facts.file?.blob ?? "none"}`} onExport={() => openTool("export")} onClose={close} />;
    }
  };

  const closeSheet = () => {
    setAdding(null);
    onStep(null);
  };
  return (
    <Stack gap="loose" data-part="flows-tab" data-scope={scope}>
      {/* The full prompt is a page of its own (the pick S2-A): the flow tabs, the chip and the label rules give it the room. */}
      <Cluster hidden={promptStep !== undefined}>
        <Tabs
          label="Flows"
          flow="phoneScroll"
          value={flow.id}
          options={flows.map((each) => ({ value: each.id, label: each.name, "data-flow-tab": each.id }))}
          onValueChange={(next) => {
            onFlow(next);
            onStep(null);
            setAdding(null);
            setPrompt(null);
            setDeleteRefused(null);
          }}
        />
        {/* A user flow's menu (Ruling R5): Delete flow, the desktop's only; a built-in flow is only reset (D3). */}
        {onDeleteFlow === null || flow.builtIn ? null : (
          <div ref={menuRef}>
            <PickList trigger={`${flow.name} ▾`} action="flow-menu" part="flow-menu">
              <PickList.Item
                tone="danger"
                data-action="delete-flow"
                onPick={() => {
                  const why = deleteFlowRefusal(flow, Array.isArray(rules) ? (rules as LabelRule[]) : []);
                  setDeleteRefused(why);
                  setDeleting(why === null);
                }}
              >
                Delete flow
              </PickList.Item>
            </PickList>
          </div>
        )}
        {onNewFlow === null || !takesCopies(flow.kind) ? null : naming ? (
          <Cluster data-part="new-flow">
            <TextField
              look="line"
              label="New flow's name"
              labelLook="hidden"
              placeholder={`A copy of ${flow.name}`}
              value={name}
              error={nameError}
              onChange={(event) => {
                setName(event.target.value);
                setNameError(null);
              }}
              onKeyDown={(event) => {
                if (event.key === "Enter") {
                  addFlow();
                }
              }}
            />
            <Button variant="primary" data-action="add-flow" onClick={addFlow}>
              Add flow
            </Button>
            <Button variant="ghost" data-action="cancel-new-flow" onClick={() => setNaming(false)}>
              Cancel
            </Button>
          </Cluster>
        ) : (
          <Button data-action="new-flow" onClick={() => setNaming(true)}>
            + New flow
          </Button>
        )}
      </Cluster>
      {deleteRefused === null ? null : (
        <Pane.Note tone="danger" role="status" data-part="delete-flow-refused">
          {deleteRefused}
        </Pane.Note>
      )}
      <ConfirmDialog
        open={deleting}
        title={`Delete the flow ${flow.name}?`}
        detail="It goes at once. An Item not started on it goes back to its proposal."
        confirmLabel="Delete flow"
        tone="danger"
        onConfirm={() => {
          setDeleting(false);
          onDeleteFlow?.(flow as FlowView);
        }}
        onCancel={() => setDeleting(false)}
        returnFocus={menuRef}
      />
      {/* Board 3.6's tools row: "Changed here" (a user flow's values are all its own, D24: only a built-in flow counts
          them), the tools, and the repository's flow file. */}
      {/* On a phone the tools sit behind one "Tools" fold, closed at first, so the step list shows on the first screen
          (Ruling R43); from the wide breakpoint up they always show and the fold is gone. */}
      {promptStep === undefined && (flow.builtIn || flowTools !== null) ? (
        <div className="wide:hidden">
          {/* Parity N2: a control's look, and words that say what a press does. */}
          <FoldToggle.Chip expanded={toolsOpen} onToggle={() => setToolsOpen((open) => !open)} label={toolsOpen ? "Hide the tools" : "Show the tools"} controls={toolsId} data-action="tools-fold" />
        </div>
      ) : null}
      {promptStep === undefined && (flow.builtIn || flowTools !== null) ? (
        <div id={toolsId} data-folded={toolsOpen ? undefined : ""} className="max-wide:data-folded:hidden">
          <Cluster look="spaced" data-part="flow-tools">
          {flow.builtIn ? <MonoChip.Here data-part="changed-here">{`Changed here: ${changedHere(flow, scope)}`}</MonoChip.Here> : null}
          {flowTools === null
            ? null
            : TOOLS.filter((each) => !(remote && each.desktop) && (each.tool !== "preview" || takesIssues(flow.kind))).map((each) => (
                <Button key={each.tool} variant="link" data-action={`tool-${each.tool}`} aria-pressed={tool === each.tool} onClick={() => openTool(each.tool)}>
                  {each.words}
                </Button>
              ))}
          {flowTools === null ? null : <MonoChip.Tag data-part="repo-file">{repoFileWords(flowTools.file)}</MonoChip.Tag>}
          {/* Board 3.6: "· Save to the repository" after the chip; the desktop's (D19: it pushes with the desktop's credentials). */}
          {flowTools === null || remote ? null : (
            <Button variant="link" data-action="save-to-repository" aria-pressed={tool === "save"} onClick={() => openTool("save")}>
              Save to the repository
            </Button>
          )}
          </Cluster>
        </div>
      ) : null}
      {rulesRow === undefined || !Array.isArray(rules) || promptStep !== undefined ? null : (
        <LabelRules
          rules={rules as LabelRule[]}
          flows={flows}
          tone={rulesRow.tone}
          mayReset={!rulesRow.followsDefault}
          onStage={(next) => onStage(rulesRow.setting.key, next === null ? null : canonicalJson(next))}
        />
      )}
      {promptStep === undefined && tool !== null && flowTools !== null ? (
        toolPage(tool, flowTools)
      ) : promptStep !== undefined ? (
        <PromptEditor
          key={`${flow.id}:${promptStep.key}`}
          scope={scope}
          flow={flow}
          step={promptStep}
          shown={{
            main: byKey.get(flowKey(scope, flow.id, promptStep.key, "prompt")),
            ...(promptStep.key === "plan" ? { planReviewer: byKey.get(flowKey(scope, flow.id, promptStep.key, "reviewerPrompt")) } : {}),
          }}
          remote={whatRunsLocked}
          here={here}
          instructions={instructionsOf(promptStep)}
          read={readPrompt}
          onStage={onStage}
          onClose={() => setPrompt(null)}
        />
      ) : (
        <Split look="list">
          <div ref={listRef} className="flex min-w-0 flex-col gap-3 wide:pr-1" data-part="step-list">
            {groups.map((group) => (
              <StepCard.Group key={group.label} label={group.label} {...(group.note === undefined ? {} : { note: group.note })}>
                {group.steps.flatMap((step) => [
                  cardOf(step as StepView & { key: BuiltInStep }),
                  ...(showsOwn ? OWN_POINTS.filter((point) => point.after === step.key).flatMap(pointOf) : []),
                ])}
              </StepCard.Group>
            ))}
          </div>
          {wide && showsPanel ? <Pane.Selected>{panelOf("shown")}</Pane.Selected> : null}
        </Split>
      )}
      {wide ? null : (
        <Dialog open={showsPanel && promptStep === undefined} size="sheet" onClose={closeSheet} returnFocus={listRef} data-part="step-sheet">
          <Dialog.Title onClose={closeSheet}>
            {adding !== null ? "Your step · new" : selectedOwn !== undefined ? `Step ${numbers.get(selectedOwn.id) ?? ""} ${selectedOwn.name}` : selected === undefined ? "Step" : `Step ${selected.number} ${selected.name}`}
          </Dialog.Title>
          {panelOf("dialog")}
        </Dialog>
      )}
    </Stack>
  );
}
