import type { ReactNode } from "react";
import type { ToolActions } from "../hooks/useToolActions";
import { AGENTS_MAY_RUN_HERE, type MachineCard as Card } from "../model/machines";
import type { RoomLineView } from "../model/room";
import { buildsHint, buildsOfStep, buildsStepOf, buildsWordsWith, MAX_PLACES, MIN_PLACES } from "../model/settings/limits";
import { API_KEY_LINE } from "../model/toolRows";
import { Banner } from "./ui/Banner";
import { MonoChip } from "./ui/MonoChip";
import { Pane } from "./ui/Pane";
import { RoomLine } from "./ui/RoomLine";
import { Cluster, Stack } from "./ui/Stack";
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
  /** Bounded resources (board 3.9): a machine's builds at once (null is Auto) and model calls at once, sent at once; none on the first launch. */
  onBuildsAtOnce?(value: number | null): void;
  onCallsAtOnce?(value: number): void;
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
 * 3.9: Install, Sign in, the code, the account), and the gold line of D16 when its shell sets an API key. In Settings
 * (board 3.9, bounded resources), builds at once and model calls at once follow agents at once, and every machine shows
 * its room line (`card.room`): beside the steppers of a ticked machine, on its own ruled row under the lines of any
 * other.
 */
export function MachineCard({ card, onTick, onAgentsAtOnce, onBuildsAtOnce, onCallsAtOnce, tools, readOnly = false, children }: MachineCardProps) {
  // Board 3.1's chip: "FOUND BY JARVIS" in cyan mono capitals (parity M4).
  const chip = card.kind === "candidate" && card.proposed ? <MonoChip.Here data-part="found-by-jarvis">{FOUND_BY_JARVIS}</MonoChip.Here> : undefined;
  const ticked = card.kind === "host" && card.ticked;
  // A ticked machine's steppers (board 3.9): agents at once, then in Settings builds and model calls at once.
  const steppers =
    card.kind === "host" && ticked && (onAgentsAtOnce || onBuildsAtOnce || onCallsAtOnce) ? (
      <>
        {onAgentsAtOnce ? <AgentsStepper name={card.name} value={card.agentsAtOnce} onChange={onAgentsAtOnce} /> : null}
        {onBuildsAtOnce ? (
          <Cluster look="spaced">
            <BuildsStepper name={card.name} value={card.buildsAtOnce} auto={card.buildsAuto} onChange={onBuildsAtOnce} />
            <Pane.Note tone="muted" size="small" data-part="builds-hint">
              {buildsHint(card.buildsAtOnce, card.buildsAuto)}
            </Pane.Note>
          </Cluster>
        ) : null}
        {onCallsAtOnce ? <CallsStepper name={card.name} value={card.callsAtOnce} onChange={onCallsAtOnce} /> : null}
      </>
    ) : null;
  const room = card.kind === "host" && card.room !== null ? <MachineRoom room={card.room} look="inline" /> : null;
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
      {steppers === null ? null : room === null ? (
        steppers
      ) : (
        <TickCard.Columns data-part="machine-columns">
          <TickCard.Column>{steppers}</TickCard.Column>
          <TickCard.Column>{room}</TickCard.Column>
        </TickCard.Columns>
      )}
      {card.lines.map((line) => (
        <TickCard.Note key={line} data-part="machine-line">
          {line}
        </TickCard.Note>
      ))}
      {steppers === null && card.kind === "host" && card.room !== null ? <MachineRoom room={card.room} look="ruled" /> : null}
      {children}
    </TickCard>
  );
}

/** A machine's room line on its card (board 3.9), with why new work waits there under it. */
function MachineRoom({ room, look }: { room: RoomLineView; look: "inline" | "ruled" }) {
  return (
    <Stack gap="tight" data-part="machine-room">
      <RoomLine disk={room.disk} memory={room.memory} low={room.low} look={look} />
      {room.note === null ? null : <RoomLine.Note>{room.note}</RoomLine.Note>}
    </Stack>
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

/** Where a builds or model calls stepper is: live on a machine card (board 3.9), or staged in Limits and usage (board 5.16). */
type PlacesStepperLook = { tone?: "live" | "staged" };

/**
 * A machine's builds at once (bounded resources, boards 3.9 and 5.16): Auto, then 1 to 8. Auto shows its number,
 * "Auto (3)"; − at 1 goes back to Auto (null).
 */
export function BuildsStepper({ name, value, auto, onChange, tone = "live" }: { name: string; value: number | null; auto: number; onChange(value: number | null): void } & PlacesStepperLook) {
  return (
    <Stepper
      value={buildsStepOf(value)}
      min={MIN_PLACES - 1}
      max={MAX_PLACES}
      words={buildsWordsWith(auto)}
      width="wide"
      label="builds at once"
      labelLook="beside"
      tone={tone}
      onChange={(step) => onChange(buildsOfStep(step))}
    >
      <Stepper.Minus aria-label={`Fewer builds at once on ${name}`} data-action="step-machine-builds" data-step="-1" />
      <Stepper.Value name={`buildsAtOnce-${name}`} />
      <Stepper.Plus aria-label={`More builds at once on ${name}`} data-action="step-machine-builds" data-step="1" />
    </Stepper>
  );
}

/** A machine's model calls at once (bounded resources, boards 3.9 and 5.16), 1 to 8. */
export function CallsStepper({ name, value, onChange, tone = "live" }: { name: string; value: number; onChange(value: number): void } & PlacesStepperLook) {
  return (
    <Stepper value={value} min={MIN_PLACES} max={MAX_PLACES} label="model calls at once" labelLook="beside" tone={tone} onChange={onChange}>
      <Stepper.Minus aria-label={`Fewer model calls at once on ${name}`} data-action="step-machine-calls" data-step="-1" />
      <Stepper.Value name={`callsAtOnce-${name}`} />
      <Stepper.Plus aria-label={`More model calls at once on ${name}`} data-action="step-machine-calls" data-step="1" />
    </Stepper>
  );
}
