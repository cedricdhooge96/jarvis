import type { ReactNode } from "react";
import type { ToolActions } from "../hooks/useToolActions";
import { AGENTS_MAY_RUN_HERE, type MachineCard as Card } from "../model/machines";
import { API_KEY_LINE } from "../model/toolRows";
import { Banner } from "./ui/Banner";
import { MonoChip } from "./ui/MonoChip";
import { Pane } from "./ui/Pane";
import { Stepper } from "./ui/Stepper";
import { TickCard } from "./ui/TickCard";
import { ToolLine } from "./ui/ToolLine";
import { ToolRow } from "./ToolRow";

/** A machine's agents at once, 1 to 4 (user-flow P3, `HostList`'s range). */
const MIN_AGENTS = 1;
const MAX_AGENTS = 4;

/** Jarvis's own tick on a candidate (D3): the board's chip beside the tick's words. */
const FOUND_BY_JARVIS = "Found by Jarvis";

/** A machine before its first probe: its tools are not known yet. */
const NOT_PROBED = "Not probed yet.";

export type MachineCardProps = {
  card: Card;
  /** A press of the tick: whether it is ticked now. The screen decides what it does (a `hosts.set`, a staged pick, a question first). */
  onTick(ticked: boolean): void;
  /** A machine's agents at once, sent at once; none for a candidate. */
  onAgentsAtOnce?(value: number): void;
  /** The tool rows' presses (Install, Sign in, the code); null: rows to read only. */
  tools: ToolActions | null;
  /** The tick reads only (a remote device's Settings). */
  readOnly?: boolean;
  /** What follows the card's rows: Settings' Test, clone folder and QA address (board 3.9). */
  children?: ReactNode;
};

/**
 * One machine's card (board 3.1): the tick "agents may run here" over the whole head line, with the machine's name
 * and place and, on Jarvis's own tick of a WSL candidate, "Found by Jarvis"; then its tools (a candidate: only
 * "Claude Code found", P5-R2), agents at once on a ticked machine, and its lines: "Not ticked: nothing is installed
 * here." and, before a candidate's tick, what the tick installs (D3). A machine's tools are its tool rows (boards 3.3,
 * 3.9: Install, Sign in, the code, the account), and the gold line of D16 when its shell sets an API key.
 */
export function MachineCard({ card, onTick, onAgentsAtOnce, tools, readOnly = false, children }: MachineCardProps) {
  // Board 3.1's chip: "FOUND BY JARVIS" in cyan mono capitals (parity M4).
  const chip = card.kind === "candidate" && card.proposed ? <MonoChip.Here data-part="found-by-jarvis">{FOUND_BY_JARVIS}</MonoChip.Here> : undefined;
  return (
    <TickCard ticked={card.ticked} data-machine={card.name} data-kind={card.kind}>
      <TickCard.Head
        label={`Agents may run on ${card.name}`}
        checked={card.ticked}
        onChange={onTick}
        disabled={readOnly}
        name={card.name}
        facts={card.platform}
        tick={AGENTS_MAY_RUN_HERE}
        chip={chip}
        data-part="machine-tick"
        data-action="tick-machine"
      />
      {card.kind === "candidate" ? (
        card.found === null ? null : (
          // Parity M5: the row look of a listed machine's tools, with only what the look found (P5-R2).
          <ToolLine.List data-part="tool-rows">
            <ToolLine tone="found" name="Claude Code" state="found" data-tool="claude" data-state="found" />
          </ToolLine.List>
        )
      ) : (
        card.tools === null ? (
          <Pane.Note tone="muted" data-part="not-probed">
            {NOT_PROBED}
          </Pane.Note>
        ) : (
          <ToolLine.List data-part="tool-rows">
            {card.tools.map((row) => (
              <ToolRow key={row.tool} machine={card.name} row={row} actions={tools} />
            ))}
          </ToolLine.List>
        )
      )}
      {card.kind === "host" && card.apiKey ? (
        <Banner tone="attention" data-part="api-key-line">
          {API_KEY_LINE}
        </Banner>
      ) : null}
      {/* Issue #24: a Dock start whose shell gave no PATH, gold as D16's line: the user acts. */}
      {card.kind === "host" && card.pathLine !== null ? (
        <Banner tone="attention" data-part="path-line">
          {card.pathLine}
        </Banner>
      ) : null}
      {card.kind === "host" && card.ticked && onAgentsAtOnce ? <AgentsStepper name={card.name} value={card.agentsAtOnce} onChange={onAgentsAtOnce} /> : null}
      {card.lines.map((line) => (
        <TickCard.Note key={line} data-part="machine-line">
          {line}
        </TickCard.Note>
      ))}
      {children}
    </TickCard>
  );
}

/** A ticked machine's agents at once (1 to 4), sent at once: on the card, or on Settings' footer line (board 3.9). */
export function AgentsStepper({ name, value, onChange }: { name: string; value: number; onChange(value: number): void }) {
  return (
    // P5-R28: the box beside its caption at the line's start, on the first launch and in Settings alike.
    <Stepper value={value} min={MIN_AGENTS} max={MAX_AGENTS} label="agents at once" labelLook="beside" onChange={onChange}>
      <Stepper.Minus aria-label={`Fewer agents on ${name}`} data-action="step-machine-agents" data-step="-1" />
      <Stepper.Value name={`agentsAtOnce-${name}`} />
      <Stepper.Plus aria-label={`More agents on ${name}`} data-action="step-machine-agents" data-step="1" />
    </Stepper>
  );
}
