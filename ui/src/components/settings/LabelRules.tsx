import { useState } from "react";
import { labelRulesWords } from "../../model/settings/flows";
import type { FlowId } from "../../protocol/generated/FlowId";
import type { FlowView } from "../../protocol/generated/FlowView";
import type { LabelRule } from "../../protocol/generated/LabelRule";
import { Button } from "../ui/Button";
import { EntryList } from "../ui/EntryList";
import { Pane } from "../ui/Pane";
import { Select } from "../ui/Select";
import { Cluster, Stack } from "../ui/Stack";
import { TextField } from "../ui/TextField";

export type LabelRulesProps = {
  /** The repository's label rules as their row shows them (staged, else live). */
  rules: readonly LabelRule[];
  /** The repository's flows: the ones a rule may name (D3). */
  flows: readonly FlowView[];
  /** `staged`: the rules wait for Apply (the line in gold); `set`: set here. */
  tone: "default" | "set" | "staged";
  /** Stages the whole list (D16); none is Reset, back one layer. */
  onStage(rules: LabelRule[] | null): void;
  /** Reset is offered: the rules are set here and staged none. */
  mayReset: boolean;
};

/** "Which flow for an Item?" and the rules in words, board 3.6's line. */
export function labelRulesLine(rules: readonly LabelRule[], name: (flow: FlowId) => string): string {
  return rules.length === 0
    ? "Which flow for an Item? No label rule. Jarvis proposes one and shows it on the start card."
    : `Which flow for an Item? ${labelRulesWords(rules, name)}. Else Jarvis proposes one and shows it on the start card.`;
}

/**
 * A repository's label rules (D3, D23: board 3.6's line and Change, the rows as board 3.6's reviewer list): the line
 * says which flow a label picks and that Jarvis proposes one otherwise; Change opens a row per rule (its label, the flow
 * it picks, Remove) and "+ Add rule". The list is one value, taken whole (D16): a change waits for Apply. A rule is a
 * choice, not what runs, so a remote tab changes it too (D17).
 */
export function LabelRules({ rules, flows, tone, onStage, mayReset }: LabelRulesProps) {
  const [open, setOpen] = useState(false);
  const name = (flow: FlowId) => flows.find((each) => each.id === flow)?.name ?? flow;
  // The engine refuses a label rule to the Review request flow: only a review item takes it.
  const options = flows.filter((flow) => flow.kind !== "reviewRequest").map((flow) => ({ value: flow.id, label: flow.name }));
  const set = (index: number, rule: LabelRule) => onStage(rules.map((each, at) => (at === index ? rule : each)));
  return (
    <Pane as="div" data-part="label-rules" data-tone={tone}>
      <Cluster>
        {/* Staged, the line is gold (it waits for Apply), as a staged value's words everywhere in Settings. */}
        <Pane.Note tone={tone === "staged" ? "attention" : "plain"} data-part="label-rules-line">
          {labelRulesLine(rules, name)}
        </Pane.Note>
        <Button variant="link" data-action="change-label-rules" aria-expanded={open} onClick={() => setOpen(!open)}>
          Change
        </Button>
        {mayReset ? (
          <Button variant="link" data-action="reset" aria-label="Reset Label rules" onClick={() => onStage(null)}>
            Reset
          </Button>
        ) : null}
      </Cluster>
      {open ? (
        <Stack gap="normal">
          {rules.length === 0 ? null : (
            <EntryList aria-label="Label rules">
              {rules.map((rule, index) => (
                // A rule's place is its identity, as the user sees it.
                <EntryList.Item key={index} text={`Rule ${index + 1}`} data-label-rule={String(index + 1)}>
                  <Cluster>
                    <TextField look="line" label={`Label of rule ${index + 1}`} labelLook="hidden" placeholder="bug" value={rule.label} onChange={(event) => set(index, { ...rule, label: event.target.value })} />
                    <Select label={`Flow of rule ${index + 1}`} labelLook="hidden" width="wide" value={rule.flow} options={options} onValueChange={(flow) => set(index, { ...rule, flow })} />
                    <Button variant="dim" aria-label={`Remove rule ${index + 1}`} data-action="remove-label-rule" onClick={() => onStage(rules.filter((_, at) => at !== index))}>
                      Remove
                    </Button>
                  </Cluster>
                </EntryList.Item>
              ))}
            </EntryList>
          )}
          <Cluster>
            <Button data-action="add-label-rule" onClick={() => onStage([...rules, { label: "", flow: flows[0]?.id ?? "feature" }])}>
              + Add rule
            </Button>
          </Cluster>
        </Stack>
      ) : null}
    </Pane>
  );
}
