import type { CloneView } from "../protocol/generated/CloneView";
import { useRef, useState, useSyncExternalStore } from "react";
import { canRetry, canStopAgent } from "../model/commands";
import { beforeTheStart, flowOfItem, type FlowChoice } from "../model/flowChoice";
import { cherryPickLine } from "../model/items";
import { inHistoryWords } from "../model/historyWords";
import { inboxMessage } from "../model/inboxDocs";
import { historyLines, itemTypeLabel, itemTypeName, latestMessage } from "../model/messages";
import { cellTone, isBlockedCell, type Hex } from "../model/hex";
import type { StoredCommand, StoredItem, StoredMessage } from "../model/types";
import { planFirstLine, type PlanFirst } from "../model/planFirst";
import { stripView } from "../model/strip";
import { startTierWords } from "../model/tiers";
import type { ClassLabels } from "../protocol/generated/ClassLabels";
import type { CommandType } from "../protocol/generated/CommandType";
import type { FlowId } from "../protocol/generated/FlowId";
import type { FlowView } from "../protocol/generated/FlowView";
import type { InboxId } from "../protocol/generated/InboxId";
import type { ItemId } from "../protocol/generated/ItemId";
import type { StepStrip as WireStrip } from "../protocol/generated/StepStrip";
import type { Clock } from "../store/clock";
import { useFocusHome } from "../hooks/useFocusHome";
import type { SendLock } from "../hooks/useSendLock";
import { Brief } from "./Brief";
import { History, type ComposerSlot } from "./History";
import { Links } from "./Links";
import { sendChangeFlow, sendCommand, sendDoc, sendPlanCommand, sendWithNotice, type Send } from "./send";
import { Banner } from "./ui/Banner";
import { Button } from "./ui/Button";
import { ChipSelect } from "./ui/ChipSelect";
import { WarningIcon } from "./ui/LineIcon";
import { Ink } from "./ui/Ink";
import { MonoChip } from "./ui/MonoChip";
import { OwnerChip } from "./ui/OwnerChip";
import { PrActions } from "./PrActions";
import { RepoClones } from "./RepoClones";
import { Pane } from "./ui/Pane";
import { StepStrip } from "./ui/StepStrip";
import { Switch } from "./ui/Switch";
import { TypeBadge } from "./ui/TypeBadge";

const RESCUES: readonly { type: CommandType; label: string; queued: string }[] = [
  { type: "retry", label: "Retry", queued: "Retry queued" },
  { type: "skip", label: "Skip", queued: "Skip queued" },
];

/** Board 6.6's Stop the agent: its words, its queued words, and the line under it. */
const STOP = { type: "stopAgent", label: "Stop the agent", queued: "Stopping the agent" } as const;

/**
 * Board R.8: the bot's own command rebuilds its branch and drops the Worker's fix. The user might send it on GitHub, so
 * the panel says it; Jarvis never sends it.
 */
export const RECREATE_COMMAND = "@dependabot recreate";
const RECREATE_REST = " would overwrite the fix. Jarvis never sends it on a taken-over PR.";

/** Board R.8: where a taken-over PR goes, and how it ends. */
export const TAKEN_OVER_NOTE = "The item stays in the Reviews batch. It ends with a MERGE? card, never by the bot merge rule.";
const STOP_NOTE = "To stop one agent now: Stop the agent, here in the Item panel.";

/** No clock ticks: the history reads the snapshot's time while no message waits. */
const NO_TICKS = () => () => {};

export type ItemPanelProps = {
  hex: Hex;
  item: StoredItem;
  /** The user's messages to the agents, oldest first: they join the history. */
  messages: readonly StoredMessage[];
  /** The clock at the snapshot, for the history's times. */
  now: number;
  /** The clock a command is stamped with when pressed; it ticks the history while a message waits (issue #86). */
  clock: Pick<Clock, "now" | "subscribe">;
  /** The commands Jarvis has not taken yet: a pressed Retry or Skip says it is queued. */
  pending: readonly StoredCommand[];
  /**
   * The Retry and Skip sends on their way, keyed `<type>-<item>`: held above the panel, so a panel that
   * leaves (a request selected) and comes back while one is on its way stays locked.
   */
  sending: SendLock;
  /** The note Jarvis took the Item's newest command with, while it speaks for the Item (`commandNote`). */
  commandNote?: string | null;
  /** Whether the HUD can write to Jarvis. */
  writable: boolean;
  send: Send;
  onNotice(text: string | null): void;
  /** The message composer of the Item's agent, when it can be messaged and the HUD can write: its toggle first in the commands, its box under them. */
  composer?: ComposerSlot | null;
  /** The Item's "Plan first" (`planFirstOf`): none where it has no toggle (no rating, a Research Item, done). */
  planFirst?: PlanFirst | null;
  /** The provider's name for each model class (the snapshot's): the Item's Tier reads in it; null before the first snapshot. */
  classes?: ClassLabels | null;
  /** The Item's step strip, as the engine's snapshot carries it (board 5.14): none before the Item has a step. */
  strip?: WireStrip | null;
  /** The workspace is paused (D6): a working agent's panel says how to stop one agent now (board 6.6). */
  paused?: boolean;
  /** The batch the Item is under (`batchNameFor`: its name, or "loose"), its chip after the links (parity M5). */
  batchName: string;
  /**
   * The line after the rating while the Item waits to start (`ratingLine`, board 4.5, Ruling R48): size, risk, the
   * proposed flow, the model and the machine; it stands for the Tier line. None before the rating and once started.
   */
  ratingLine?: string | null;
  /**
   * The failed clones of the Item's repository while its clone failed (P5-R39, `ties.failedClonesOf`), with Try again on
   * each machine (`repo.clone`) as Settings › Repositories › Machines offers it; none otherwise.
   */
  cloneAgain?: { clones: readonly CloneView[]; onCloneAgain(host: string): void } | null;
  /** The flow the Item runs, as its repository's snapshot shows it (`itemFlow`): its own steps' names in the strip. */
  flow?: FlowView | null;
  /** Its flow's name (`itemFlowName`; "deleted flow" for a user flow the repository no longer has): the strip's heading. */
  flowName?: string;
  /** What Jarvis noted on the Item's newest Change flow (a refusal), shown under the chip whatever the cell. */
  changeFlowNote?: string | null;
  /** The repository's flows (`flowChoices`): Change flow's chip, before the start (board 5.14). */
  flowChoices?: readonly FlowChoice[];
};

const NO_CHOICES: readonly FlowChoice[] = [];

type PlanFirstToggleProps = Pick<ItemPanelProps, "clock" | "sending" | "writable" | "send" | "onNotice"> & { itemId: ItemId; planFirst: PlanFirst };

/**
 * "Plan first" (spec §2): a switch that sends the `plan` command at once (an action, not a setting),
 * with why it is on or off beside it and the rating's reason under it. It stays while an Agent (the
 * planner among them) runs; past the Item's start it is off-limits, "the Item has started" (A10).
 */
function PlanFirstToggle({ itemId, planFirst, clock, sending, writable, send, onNotice }: PlanFirstToggleProps) {
  const key = `plan-${itemId}`;
  async function toggle(on: boolean) {
    if (!sending.start(key)) {
      return;
    }
    try {
      await sendPlanCommand(send, itemId, on, clock.now(), onNotice);
    } finally {
      sending.finish(key);
    }
  }
  return (
    <div className="flex flex-col items-start gap-1.5" data-part="plan-first-row">
      <Switch
        checked={planFirst.on}
        label="Plan first"
        detail={<span data-part="plan-first">{planFirstLine(planFirst)}</span>}
        disabled={planFirst.started || planFirst.pending || sending.has(key) || !writable}
        data-action="plan-first"
        data-item={itemId}
        onCheckedChange={(on) => void toggle(on)}
      />
      {planFirst.reason ? (
        <Pane.Note tone="muted" data-part="plan-reason">
          {planFirst.reason}
        </Pane.Note>
      ) : null}
    </div>
  );
}

/**
 * The selected Item's panel: its type badge and title, the
 * brief, its step strip under its flow's name (an own step named by its flow), Change flow before the start (board 5.14), the links with its repository and batch chips, its rating's line while it waits to start (board 4.5), its state and reason when it has no PR, the history, Retry and Skip on a
 * red cell, and Stop the agent while its agent works (board 6.6: an action, at once; a remote tab may use it, §5.7). It is the focus home: a focused control that goes or turns off leaves the focus here.
 */
export function ItemPanel({
  hex,
  item,
  messages,
  now,
  clock,
  pending,
  sending,
  commandNote = null,
  writable,
  send,
  onNotice,
  composer = null,
  planFirst = null,
  classes = null,
  strip = null,
  paused = false,
  batchName,
  ratingLine = null,
  cloneAgain = null,
  flow = null,
  flowName = "Feature",
  changeFlowNote = null,
  flowChoices = NO_CHOICES,
}: ItemPanelProps) {
  const ref = useRef<HTMLElement>(null);
  useFocusHome(ref);
  // Board 5.14's Change flow opens the flow chip with ▾ (D23), for this Item only.
  const [changingFor, setChangingFor] = useState<string | null>(null);
  // A pressed Retry or Skip says it is queued from the press on: while its command is on its way,
  // then while Jarvis has not taken it (a pending command in the snapshot). One press, one doc.

  async function command(type: CommandType) {
    const key = `${type}-${hex.id}`;
    if (!sending.start(key)) {
      return;
    }
    try {
      await sendCommand(send, type, hex.id, clock.now(), onNotice);
    } finally {
      sending.finish(key);
    }
  }
  /** Whether a command of `type` for this Item is on its way or not taken yet: its button says it is queued. */
  const isQueued = (type: CommandType) => sending.has(`${type}-${hex.id}`) || pending.some((command) => command.type === type && command.item === hex.id);
  // Issue #86: while a message to this Item is not taken, the clock ticks its history, so "sending" turns into
  // "not delivered" with Retry at the time limit without a new snapshot.
  const waits = messages.some((message) => message.item === hex.id && !message.doneAt);
  const ticked = useSyncExternalStore(waits ? clock.subscribe : NO_TICKS, clock.now);
  const at = waits ? Math.max(now, ticked) : now;
  /** Issue #86: a message not delivered goes again: the old doc withdrawn, then the same words and files as a new one. */
  async function retryMessage(id: InboxId) {
    const message = messages.find((each) => each.id === id);
    const key = `retry-message-${id}`;
    if (!message || !sending.start(key)) {
      return;
    }
    try {
      const isGone = await sendWithNotice(send, { type: "inbox.withdraw", req: `withdraw-${id}`, id }, "Retry", onNotice);
      if (isGone) {
        await sendDoc(send, inboxMessage({ item: message.item, text: message.text, attachments: message.attachments, now: clock.now() }), "Message", onNotice);
      }
    } finally {
      sending.finish(key);
    }
  }
  // The engine's after-merge lines in the board's words, each with its mark (board 6.2, Ruling 2-R6).
  const lines = inHistoryWords(historyLines(item, messages, at, paused), item);
  const cherryPick = cherryPickLine(item);
  // The engine's cells in the provider's words: `item.tier`, the cell the Item's kept session ran on, else the
  // next start's; and the rated one when they differ.
  const tier = startTierWords(item.tier, item.rating?.tier, classes);
  const steps = strip ? stripView(strip, now, new Map((flow?.own ?? []).map((own) => [own.id, own.name])), flow?.kind) : null;
  const beforeStart = beforeTheStart(item);
  const changesFlow = beforeStart && flowChoices.length > 1;
  async function changeFlow(next: FlowId) {
    const key = `changeFlow-${hex.id}`;
    if (!sending.start(key)) {
      return;
    }
    try {
      await sendChangeFlow(send, hex.id, next, clock.now(), onNotice);
    } finally {
      sending.finish(key);
    }
  }
  // Its agent works now: the panel offers board 5.14's four commands, Stop the agent among them (board 6.6); while its
  // start is in flight there is no agent yet to stop, and Retry is hidden too (Task 17 M10).
  const working = item.worker?.state === "working";
  const stoppable = canStopAgent(item);
  // Board 5.14's Skip before the start, where the commands row does not offer it already (a red cell, a working agent).
  // Board R.4's NO SKIP: a taken-over PR is followed up to its MERGE? card, so it offers no Skip anywhere.
  const takenOver = item.requestedReview?.takenOver !== undefined;
  const skipsBefore = beforeStart && !isBlockedCell(hex) && !working && !takenOver;
  const rescues = RESCUES.filter(({ type }) => (type !== "retry" || canRetry(item)) && (type !== "skip" || !takenOver));

  return (
    <Pane ref={ref} aria-label={itemTypeName(item)} tabIndex={-1} data-focus-home="">
      <h2 className="text-base leading-tight font-semibold text-pretty">
        <TypeBadge>{itemTypeLabel(item)}</TypeBadge>
        {item.title}
      </h2>
      {item.tldr ? <Brief itemId={hex.id} text={item.tldr} /> : null}
      {/* Boards 5.14, 5.1 and 4.5 (parity M5): the issue, its repository and its batch, under the title. */}
      <Links links={item.links} data-part="item-chips">
        <MonoChip.Tag data-part="repo">{item.repo}</MonoChip.Tag>
        <MonoChip.Tag data-part="batch">{batchName}</MonoChip.Tag>
      </Links>
      {ratingLine === null ? null : (
        <Pane.Note tone="muted" data-part="rating-line">
          {ratingLine}
        </Pane.Note>
      )}
      {cherryPick ? (
        <p className="font-mono text-xs">
          <Ink tone="idle">{cherryPick}</Ink>
        </p>
      ) : null}
      {/* Board 5.14: the flow's steps under the Item's chips, then the box of the step it is on. */}
      {steps ? (
        <StepStrip label="Step strip">
          <Pane.Label>Step strip · flow {flowName}</Pane.Label>
          <StepStrip.Marks marks={steps.marks} />
          <StepStrip.Legend marks={steps.legend} />
          {steps.current ? <StepStrip.Box {...steps.current} /> : null}
        </StepStrip>
      ) : null}
      {takenOver ? (
        <Banner tone="attention" data-part="recreate-warning" icon={<WarningIcon />}>
          <Ink tone="review">
            <code>{RECREATE_COMMAND}</code>
            {RECREATE_REST}
          </Ink>
        </Banner>
      ) : null}
      {/* An Item with a PR says where it stands under the reactor, and offers its PR's actions here (issue #128); one
          without says where it stands here. */}
      {item.pr ? (
        <PrActions item={{ ...item, id: hex.id }} now={now} writable={writable} isQueued={isQueued} onCommand={(type) => void command(type)} note={isBlockedCell(hex) ? null : commandNote} />
      ) : (
        <div className="panel-status flex flex-col items-start gap-1.5 border-t border-edge pt-2">
          <OwnerChip tone={cellTone(hex.label)} motion={hex.label === "STARTING" ? "pulse" : "still"}>
            {hex.label}
          </OwnerChip>
          {item.nextLine ? <p className="text-sm leading-snug font-semibold">{item.nextLine}</p> : null}
          {cloneAgain === null || cloneAgain.clones.length === 0 ? null : <RepoClones clones={cloneAgain.clones} onCloneAgain={cloneAgain.onCloneAgain} />}
        </div>
      )}
      {/* The rating line names the model; the Tier line stays only where it says more (the engine clamped the rated Tier). */}
      {tier === null || (ratingLine !== null && (item.rating?.tier ?? item.tier) === item.tier) ? null : (
        <Pane.Note tone="muted" data-part="tier">
          Tier: {tier}
        </Pane.Note>
      )}
      {changesFlow || skipsBefore ? (
        // Board 5.14's "Before the start": Change flow, then the repository's flows on the chip of boards 4.1 and 4.4 (D23),
        // and Skip.
        <Pane.Actions data-part="before-start">
          {!changesFlow ? null : changingFor === hex.id ? (
            <ChipSelect
              aria-label={`Flow for #${item.n}`}
              tone="accent"
              data-action="change-flow"
              data-item={hex.id}
              disabled={!writable || sending.has(`changeFlow-${hex.id}`)}
              value={flowOfItem(item)}
              options={flowChoices}
              onValueChange={(next) => void changeFlow(next)}
            />
          ) : (
            <Button variant="secondary" size="compact" data-action="open-change-flow" data-item={hex.id} disabled={!writable} onClick={() => setChangingFor(hex.id)}>
              Change flow
            </Button>
          )}
          {skipsBefore ? (
            <Button variant="secondary" size="compact" data-action="command" data-type="skip" data-item={hex.id} disabled={isQueued("skip") || !writable} onClick={() => void command("skip")}>
              {isQueued("skip") ? "Skip queued" : "Skip"}
            </Button>
          ) : null}
        </Pane.Actions>
      ) : null}
      {changesFlow && changeFlowNote ? (
        <Pane.Note tone="attention" role="status" data-part="change-flow-note">
          {changeFlowNote}
        </Pane.Note>
      ) : null}
      {planFirst ? <PlanFirstToggle itemId={hex.id} planFirst={planFirst} clock={clock} sending={sending} writable={writable} send={send} onNotice={onNotice} /> : null}
      {lines.length > 0 ? (
        // Keyed by Item: another Item's history opens on its newest line.
        <History key={hex.id} lines={lines} latest={latestMessage(item, messages, at, paused)} merged={hex.label === "MERGED"} onRetry={writable ? (id) => void retryMessage(id) : undefined} />
      ) : null}
      {takenOver ? (
        <Pane.Note tone="muted" data-part="taken-over-note">
          {TAKEN_OVER_NOTE}
        </Pane.Note>
      ) : null}
      {isBlockedCell(hex) && commandNote ? (
        // What came of the last Retry or Skip ("nothing to retry", "still no local clone of …").
        <Pane.Note tone="attention" role="status" data-part="command-note">
          {commandNote}
        </Pane.Note>
      ) : null}
      {isBlockedCell(hex) || working || stoppable || composer ? (
        // Board 5.14 (Ruling R29): the commands in one row, compact so four stay one line at 1280 wide: Message the agent
        // (the composer's toggle, while the agent can be messaged), Retry and Skip (dim while the agent works, else on a red
        // cell), Stop the agent (red, while it works). The engine takes Retry (one step up, a fresh session) and Skip on a
        // working agent. The composer opens under the row.
        <Pane.Actions data-part="item-commands">
          {composer?.toggle}
          {(isBlockedCell(hex) || working ? rescues : []).map(({ type, label, queued }) => {
            const isPending = isQueued(type);
            return (
              <Button
                key={type}
                variant={working ? "dim" : "secondary"}
                size="compact"
                data-action="command"
                data-type={type}
                data-item={hex.id}
                disabled={isPending || !writable}
                onClick={() => void command(type)}
              >
                {isPending ? queued : label}
              </Button>
            );
          })}
          {stoppable ? (
            <Button variant="danger" size="compact" data-action="command" data-type={STOP.type} data-item={hex.id} disabled={isQueued(STOP.type) || !writable} onClick={() => void command(STOP.type)}>
              {isQueued(STOP.type) ? STOP.queued : STOP.label}
            </Button>
          ) : null}
        </Pane.Actions>
      ) : null}
      {composer?.box}
      {stoppable && paused ? (
        // Board 6.6: Pause lets the agents finish their step; the panel says how to stop one now.
        <Pane.Note tone="muted" data-part="stop-note">
          {STOP_NOTE}
        </Pane.Note>
      ) : null}
    </Pane>
  );
}
