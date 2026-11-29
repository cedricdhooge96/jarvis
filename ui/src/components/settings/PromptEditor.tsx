import { useEffect, useEffectEvent, useRef, useState } from "react";
import { promptTextOf, promptWasOf, stagedPrompt, type FlowScope } from "../../model/settings/flows";
import { placeholdersOf, promptSize, splitFrame } from "../../model/fullPrompt";
import { bytesOf, MAX_PROMPT } from "../../model/flowLayers";
import type { ShownSetting } from "../../model/settings/rows";
import type { SettingKey, SettingValue } from "../../model/settings/settings";
import type { BuiltInStep } from "../../protocol/generated/BuiltInStep";
import type { FlowSource } from "../../protocol/generated/FlowSource";
import type { FlowView } from "../../protocol/generated/FlowView";
import type { PromptView } from "../../protocol/generated/PromptView";
import type { PromptWhich } from "../../protocol/generated/PromptWhich";
import type { StepView } from "../../protocol/generated/StepView";
import { Button } from "../ui/Button";
import { Label } from "../ui/Label";
import { Meter } from "../ui/Meter";
import { MonoChip } from "../ui/MonoChip";
import { Pane } from "../ui/Pane";
import { ReadOnlyBlock } from "../ui/ReadOnlyBlock";
import { Cluster, Stack } from "../ui/Stack";
import { Tabs } from "../ui/Tabs";
import { TextArea } from "../ui/TextArea";
import { PanelHeading } from "../ui/PanelHeading";
import { SizeLine } from "../ui/SizeLine";
import { Split } from "../ui/Split";

/** Step 5's two prompts (the pick S2-A's change 2). */
const PLAN_TABS = [
  { value: "main", label: "Planner" },
  { value: "planReviewer", label: "Plan reviewer" },
] as const;

/** One full prompt read with `prompt.get`, or why it could not be. */
export type PromptRead = { ok: true; view: PromptView } | { ok: false; why: string };

/** The request the editor reads a prompt with: the scope (a repository, or My defaults), the flow, the step, which. */
export type PromptRequest = {
  type: "prompt.get";
  repo: string;
  flow: string;
  step: string;
  which: PromptWhich;
  /**
   * The text the layers under the scope give, what its Reset goes back to (a requirement of Task 10: `prompt.get`
   * answers it with this flag; the fake engine does).
   */
  below?: boolean;
};

export type PromptEditorProps = {
  scope: FlowScope;
  flow: FlowView;
  step: StepView & { key: BuiltInStep };
  /** The step's full prompts as their rows show them: its own, and step 5's plan reviewer's. */
  shown: Partial<Record<PromptWhich, ShownSetting>>;
  /** A paired browser (D17): it reads, nothing more. */
  remote: boolean;
  /** The badge of a text set at this layer: `This repo`, or `My default` in My defaults. */
  here: string;
  /** The step's Your instructions as its row shows them (Ruling R6): read only here, edited in the step panel. */
  instructions: string | null;
  read(request: PromptRequest): Promise<PromptRead>;
  onStage(key: SettingKey, value: SettingValue): void;
  /** Back to the step panel. */
  onClose(): void;
};

/** The words of each layer (the plan's layer words, the pick's change 3). */
const LAYERS: readonly {
  source: FlowSource;
  words: string;
  chip: "default" | "my default" | "repo file" | "set here";
}[] = [
  { source: "default", words: "Default", chip: "default" },
  { source: "myDefault", words: "My default", chip: "my default" },
  { source: "repoFile", words: "Repo file", chip: "repo file" },
  { source: "setHere", words: "Set here", chip: "set here" },
];

/** What `prompt.get` answered for a tab. */
type Read = { state: "reading" } | { state: "failed"; why: string } | { state: "read"; view: PromptView };

/** The user's edit of a tab: its text, and the Reset it holds (the text Reset put in, and its words). */
type Edit = { text: string; reset: { text: string; note: string } | null };

/** A layer below, as Reset names it and as its note says whose text it is. */
const BELOW: Readonly<Record<FlowSource, { button: string; text: string }>> = {
  default: { button: "default", text: "the default text" },
  myDefault: { button: "my default", text: "My defaults' text" },
  repoFile: { button: "the repo file", text: "the repository file's text" },
  setHere: { button: "default", text: "the default text" },
};

/** A setting's chip as a layer word. */
const SOURCE_OF_CHIP: Readonly<Record<string, FlowSource>> = { default: "default", "my default": "myDefault", "repo file": "repoFile", "set here": "setHere" };

/** A sentence's first letter in capitals. */
const capital = (words: string) => `${words.charAt(0).toUpperCase()}${words.slice(1)}`;

/**
 * The full-prompt editor (the pick S2-A, D15, D17, Rulings R4 and R6): a page of the Flows tab, never a dialog, under the
 * breadcrumb "Flows › <flow> › <n> <step> › Full prompt". It reads the text with `prompt.get` when it opens (the
 * snapshot has none) and says so while it reads or when it cannot. One column in the order the agent reads it: the
 * engine's frame before the text (read only, six drawn lines and "more"), the editable text in mono (the shared
 * `TextArea`), Your instructions read only (the step panel edits them), the frame after it. The header has the cyan
 * `This repo` badge where the text is set here, the size line ("Too large: …" in the danger tone over 64 KiB, which
 * disables SAVE), one Reset named for the layer it goes back to (it reads that layer's text with `prompt.get`'s `below`
 * and puts it in the editor as an unsaved change; SAVE stages none, so the layer below holds and nothing is copied up),
 * CANCEL and SAVE. SAVE stages each tab the user changed into the one draft, with the text it replaced for Undo; the
 * Apply bar sends it. The rail says where the text comes from, its size and the frame's placeholders. Step 5 has a tab
 * per prompt: the planner's and the plan reviewer's. A paired browser reads the text in a dashed block, the frame
 * folded to its first line, with no SAVE, CANCEL or Reset.
 */
export function PromptEditor({ scope, flow, step, shown, remote, here, instructions, read, onStage, onClose }: PromptEditorProps) {
  const [which, setWhich] = useState<PromptWhich>("main");
  const [reads, setReads] = useState<Partial<Record<PromptWhich, Read>>>({});
  const [edits, setEdits] = useState<Partial<Record<PromptWhich, Edit>>>({});
  const tabs: readonly PromptWhich[] = step.key === "plan" ? ["main", "planReviewer"] : ["main"];

  // A page in place of the list: the focus (and the view) goes to it when it opens.
  const pageRef = useRef<HTMLElement>(null);
  useEffect(() => {
    pageRef.current?.focus({ preventScroll: true });
    pageRef.current?.scrollIntoView({ block: "start" });
  }, []);

  // The text is read when the page opens and when a tab shows first; `read` is the caller's, whatever its identity.
  const readTab = useEffectEvent((tabWhich: PromptWhich) => read({ type: "prompt.get", repo: scope, flow: flow.id, step: step.key, which: tabWhich }));
  useEffect(() => {
    let live = true;
    void readTab(which).then((answer) => {
      if (live) {
        setReads((now) => ({ ...now, [which]: answer.ok ? { state: "read", view: answer.view } : { state: "failed", why: answer.why } }));
      }
    });
    return () => {
      live = false;
    };
  }, [which]);

  /** What a tab holds: the user's edit, else what the draft stages (a text, or a Reset), else the text read. */
  function tabOf(tabWhich: PromptWhich) {
    const got = reads[tabWhich] ?? { state: "reading" as const };
    if (got.state !== "read") {
      return got;
    }
    const row = shown[tabWhich];
    const staged = row?.tone === "staged";
    // A staged Reset shows the layer below's value: it reads as one by `followsDefault` (I1 of Task 14's review).
    const stagedReset = staged && row.followsDefault;
    const stagedText = staged && !stagedReset ? promptTextOf(row.value) : undefined;
    return {
      ...got,
      text: edits[tabWhich]?.text ?? (typeof stagedText === "string" ? stagedText : stagedReset ? "" : got.view.editable),
      reset: edits[tabWhich]?.reset ?? (stagedReset ? { text: "", note: "Staged: the layer below holds." } : null),
    };
  }

  const tab = tabOf(which);
  const setting = shown[which];
  const belowSource = SOURCE_OF_CHIP[setting?.setting.fallbackOrigin?.source ?? "default"] ?? "default";
  const mayReset = !remote && flow.builtIn && setting !== undefined && setting.setting.source === "set" && setting.setting.noReset !== true;
  const crumb = `Flows › ${flow.name} › ${step.number} ${step.name} › Full prompt`;
  const setHere = setting?.setting.source === "set";

  function edit(text: string) {
    setEdits((now) => ({ ...now, [which]: { text, reset: tab.state === "read" ? tab.reset : null } }));
  }

  async function reset() {
    // The text the layers under this one give, read with `below`; where it cannot be read, Reset still goes back.
    const answer = await read({ type: "prompt.get", repo: scope, flow: flow.id, step: step.key, which, below: true });
    const layer = BELOW[answer.ok ? answer.view.source : belowSource];
    const text = answer.ok ? answer.view.editable : "";
    const note = answer.ok ? `This is ${layer.text}. SAVE puts it back.` : `${capital(layer.text)} is not shown here. SAVE puts it back.`;
    setEdits((now) => ({ ...now, [which]: { text, reset: { text, note } } }));
  }

  function save() {
    // Each tab the user changed goes, not only the one shown (M2 of Task 14's review).
    for (const each of tabs) {
      const held = tabOf(each);
      const row = shown[each];
      if (edits[each] === undefined || held.state !== "read" || row === undefined) {
        continue;
      }
      if (held.reset !== null && held.text === held.reset.text) {
        onStage(row.setting.key, null);
      } else if (held.text !== held.view.editable || row.tone === "staged") {
        // The text it replaces goes with it, so Undo can put it back (the snapshot has none).
        const was = row.tone === "staged" ? promptWasOf(row.value) : held.view.editable;
        onStage(row.setting.key, stagedPrompt(held.text, was));
      }
    }
    onClose();
  }

  const text = tab.state === "read" ? tab.text : "";
  const size = promptSize(text);
  const tooLarge = tabs.some((each) => {
    const held = tabOf(each);
    return held.state === "read" && bytesOf(held.text) > MAX_PROMPT;
  });
  const frame = tab.state === "read" ? splitFrame(tab.view.frame) : { before: "", after: "" };
  const fold = remote ? 1 : 6;
  const source = tab.state === "read" ? tab.view.source : null;

  return (
    <section ref={pageRef} tabIndex={-1} aria-label={`Full prompt of step ${step.number} ${step.name}`} data-part="prompt-editor" data-state={tab.state} data-which={which} className="min-w-0 outline-none">
      <Stack gap="loose">
        <Label as="p" tone="accent" data-part="prompt-crumb">
          {crumb}
        </Label>
        <Cluster>
          <PanelHeading lead="Full prompt" name={`Step ${step.number} ${step.name}`} />
          {setHere ? <MonoChip.Here>{here}</MonoChip.Here> : null}
          {tab.state === "read" ? <SizeLine data-part="prompt-size" bytes={bytesOf(text)} limit={MAX_PROMPT} /> : null}
          {remote ? (
            <Button variant="secondary" data-action="close-prompt" onClick={onClose}>
              Close
            </Button>
          ) : (
            <Cluster>
              {mayReset && tab.state === "read" ? (
                <Button variant="link" data-action="reset-prompt" onClick={() => void reset()}>
                  {`Reset to ${BELOW[belowSource].button}`}
                </Button>
              ) : null}
              <Button variant="secondary" data-action="cancel-prompt" onClick={onClose}>
                Cancel
              </Button>
              <Button variant="primary" data-action="save-prompt" disabled={tab.state !== "read" || tooLarge} onClick={save}>
                Save
              </Button>
            </Cluster>
          )}
        </Cluster>
        {tabs.length > 1 ? <Tabs label="Step 5's prompts" value={which} options={PLAN_TABS} onValueChange={(next) => setWhich(next === "planReviewer" ? "planReviewer" : "main")} /> : null}
        {remote ? (
          <Pane.Note tone="muted" data-part="prompt-lock">
            Read only here. Edit the full prompt at the desktop.
          </Pane.Note>
        ) : null}
        {tab.state === "reading" ? (
          <Pane.Note tone="muted" role="status" data-part="prompt-reading">
            Reading the full prompt…
          </Pane.Note>
        ) : tab.state === "failed" ? (
          <Pane.Note tone="danger" role="status" data-part="prompt-failed">
            {`The full prompt could not be read: ${tab.why}`}
          </Pane.Note>
        ) : (
          <Split look="rail">
            <Stack gap="normal">
              <ReadOnlyBlock data-part="frame-before" caption="Engine frame · before your text · read only" text={frame.before === "" ? "(none)" : frame.before} lines={fold} />
              <Cluster>
                <Label tone="accent" data-part="text-caption">
                  {remote ? "Your text · read only here" : "Your text · editable"}
                </Label>
                <Label as="p" data-part="instructions-line">
                  Your instructions come after your text, in the block below; the step panel edits them.
                </Label>
              </Cluster>
              {remote ? (
                <ReadOnlyBlock look="text" data-part="prompt-text" text={tab.text} />
              ) : (
                <TextArea look="page" label="Your text" labelLook="hidden" spellCheck={false} value={tab.text} onChange={(event) => edit(event.target.value)} />
              )}
              {tab.reset === null ? null : (
                <Pane.Note tone="attention" data-part="reset-note">
                  {tab.reset.note}
                </Pane.Note>
              )}
              {which === "main" ? (
                <Stack gap="tight" data-part="instructions-block">
                  <ReadOnlyBlock caption="Your instructions · after your text · edited in the step panel" text={instructions === null || instructions.trim() === "" ? "none" : instructions} />
                  <Cluster>
                    <Button variant="link" data-action="edit-instructions" onClick={onClose}>
                      Edit in the step panel
                    </Button>
                  </Cluster>
                </Stack>
              ) : null}
              {frame.after === "" ? null : <ReadOnlyBlock data-part="frame-after" caption="Engine frame · after your text · read only" text={frame.after} lines={fold} />}
            </Stack>
            <Stack gap="normal">
              <Stack gap="tight">
                <Label>Source</Label>
                <Cluster data-part="prompt-source">
                  {LAYERS.map((layer) =>
                    layer.source === source ? (
                      <MonoChip.Source key={layer.source} source={layer.chip}>
                        {layer.words}
                      </MonoChip.Source>
                    ) : (
                      <MonoChip.Tag key={layer.source}>{layer.words}</MonoChip.Tag>
                    ),
                  )}
                </Cluster>
              </Stack>
              <Meter label="Size" percent={size.percent} />
              <Stack gap="tight" data-part="placeholders">
                <Label>Placeholders · in the frame only</Label>
                <Cluster>
                  {placeholdersOf(tab.view.frame).map((each) => (
                    <MonoChip key={each}>{each}</MonoChip>
                  ))}
                </Cluster>
                <Pane.Note tone="muted">
                  Jarvis sends your text as you write it. A {"{word}"} in it stays a {"{word}"}.
                </Pane.Note>
              </Stack>
            </Stack>
          </Split>
        )}
      </Stack>
    </section>
  );
}
