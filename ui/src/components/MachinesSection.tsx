import { useEffect, useId, useRef, useState, type KeyboardEvent } from "react";
import type { SshAddStep } from "../hooks/useSshAdd";
import { useToolActions, type ToolActions } from "../hooks/useToolActions";
import { useSendLock } from "../hooks/useSendLock";
import { useWide } from "../hooks/useWide";
import {
  addableDistros,
  configsOf,
  hostCardsAfter,
  hostCardsAt,
  hostCard,
  hostRows,
  isCardOpen,
  refusedTest,
  testAnswerOf,
  untickDetail,
  type MachineCard as Card,
  type SshTestAnswer,
  moved,
  overrideOf,
  sameConfigs,
  toggledCard,
  hostsNeedingYou,
  withDistro,
  without,
  withSettings,
  withSsh,
  type HostRow,
} from "../model/machines";
import { clockTime } from "../model/time";
import { isReadOnly, readOnlyNote, type Role } from "../model/role";
import { sectionHelp, sectionLead, STEP_HEADS, stepShows } from "../model/settings/sections";
import type { HostCandidate } from "../protocol/generated/HostCandidate";
import type { HostConfig } from "../protocol/generated/HostConfig";
import type { HostSettings } from "../protocol/generated/HostSettings";
import type { HostView } from "../protocol/generated/HostView";
import type { HostTestResult } from "../protocol/generated/HostTestResult";
import type { Request } from "../protocol/generated/Request";
import type { ShellApi } from "../transport/shell";
import { errorText, replyError, type Send } from "./send";
import { ActionsRow } from "./ui/ActionsRow";
import { Banner } from "./ui/Banner";
import { Button } from "./ui/Button";
import { ConfirmDialog } from "./ui/ConfirmDialog";
import { Dialog } from "./ui/Dialog";
import { FactList } from "./ui/FactList";
import { FoldToggle } from "./ui/FoldToggle";
import { MachineCard } from "./MachineCard";
import { TestSteps } from "./TestSteps";
import { HostCard } from "./ui/HostCard";
import { MonoChip } from "./ui/MonoChip";
import { Pane } from "./ui/Pane";
import { ReasonList } from "./ui/ReasonList";
import { AddSshStep } from "./AddSshStep";
import { ResourcesPanel, type ResourcesPanelProps } from "./settings/ResourcesPanel";
import { Segmented } from "./ui/Segmented";
import { TextField } from "./ui/TextField";

/** Settings' line beside a QA address (spec §4.8), whose link needs a dev server that others can reach. */
const QA_ADDRESS_NOTE = "The dev server must listen beyond localhost, such as with --host.";

/** A host's row with no clone folder set: its helper scans these, and a folder set takes their place. */
const USUAL_FOLDERS_NOTE = "With no clone folder set, the scan looks in the usual folders of this machine's home.";

/** Board 3.13's switch at the section's top: the machine cards, or what Jarvis made on each machine. */
type MachinesView = "cards" | "resources";
const VIEWS = [
  { value: "cards", label: "Machine cards" },
  { value: "resources", label: "Resources" },
] as const;

/** The resource panel's lead (board 3.13), in place of the section's. */
const RESOURCES_LEAD = "What Jarvis made on each machine, and what it finds there. This panel only reports. It removes nothing.";

/** The resource panel's facts beyond the hosts, for a section shown with none (a test of the cards alone). */
const NO_REPORT: Omit<ResourcesPanelProps, "hosts"> = { resources: null, items: [], callHolds: [], now: 0 };

/** Rescan all's one key in its own send lock. */
const RESCAN_ALL = "all";

/** A host's tools before its first probe. */
const NOT_PROBED = "Not probed yet.";

/** A field whose text the engine refused: it does not hold what the field shows. */
const NOT_SAVED = "Not saved.";

/**
 * A clone folder's row: its field (or, read-only, its path, which breaks anywhere), then what it says and does. The
 * field shows the folder once (issue #60): no copy of it as text under the field.
 */
const ROOT_ROW = "flex min-w-0 flex-wrap items-center gap-2 [overflow-wrap:anywhere]";

/** The PATH folders a machine's details show before "Show all" (issue #60): a long PATH never sets the card's height. */
const PATH_SHOWN = 3;

export type MachinesSectionProps = {
  /** The snapshot's hosts, in the user's order, with their saved settings and live facts. */
  hosts: readonly HostView[];
  /** The WSL distros the engine detected (Windows only; empty elsewhere). */
  candidates: readonly HostCandidate[];
  send: Send;
  /** The desktop's shell, which opens a sign-in's address (D7); null in a remote tab. */
  shell: ShellApi | null;
  /** The HUD's role: a remote client sees the hosts but changes them only on the desktop (spec §5.2). */
  role: Role;
  /**
   * The HUD's notice: each refusal shows there too, so one that lands after the section left the
   * page (a field sends on the blur of the press that opens another section) is still seen; a write
   * that goes through clears it.
   */
  onNotice(text: string | null): void;
  /** Add SSH machine, the section's second step, held by the HUD so an alias and its test outlive a section switch. */
  sshAdd: SshAddStep;
  /** The resource panel's facts (board 3.13): the sweep's `resources`, the Items, the model calls that wait, the clock. */
  resources?: Omit<ResourcesPanelProps, "hosts">;
};

/**
 * Settings' Machines section (1b §5, D8; Settings spec §6; board 3.9, user-flow P5 Task 8: the same machine cards
 * as the first launch, `MachineCard`, with the tick "agents may run here", the tool rows and agents at once; each
 * card's own part below them is the host card, inset: board 3.9's footer line with Test, and the eight steps of the
 * machine's test under it). The local machine's tick sends at once; a WSL or SSH machine's untick asks first, as it
 * removes the machine (D4; no Remove button, P5-R27). Every
 * control acts at once (spec §5), so
 * the section opens with its actions, Re-check all, Add WSL distro (on Windows) and Add SSH machine, then
 * a card per host in the user's order (`HostCard`): its place, name, kind, state and, when it needs
 * the user, why; open, its clone folders (and the clones another host holds), its tools and logins
 * with the path overrides, and its QA address. A card is shut but for the only host at the start and
 * a host as it comes to need the user, which open by themselves and stay open (by name) until the
 * user shuts them. The cards sit side by side as the width grows; each card's actions (Rescan, Up, Down, Test) sit
 * together on its footer line, and the fold ("Details") holds its settings (issue #60). Every edit sends one `hosts.set` with the
 * whole list, built from the snapshot's saved settings (Ruling T13a); a refusal lists the engine's
 * reasons, one per line.
 *
 * A switch at its top (board 3.13, bounded resources Task 14) shows the resource panel (`ResourcesPanel`) in place of the
 * actions and the cards: what Jarvis made on each machine and what the sweep finds there; it only reports, so a remote
 * client reads it too. The section opens on the cards.
 *
 * Add SSH machine is the section's second step (`sshAdd`): in place of the actions, above the cards, at
 * the wide breakpoint; a screen of its own with Back below it.
 *
 * A field sends on Enter or when it loses the focus, never per keystroke, and only when its
 * text changed: a host's settings change makes the engine probe and scan it again.
 *
 * A remote client only reads it (`isReadOnly`): each host's settings as text, Rescan and Re-check all
 * (the engine allows them from anywhere) and the lock's line; no field, Up, Down, Add WSL
 * distro or Add SSH machine.
 */
export function MachinesSection({ hosts, candidates, send, shell, role, onNotice, sshAdd, resources = NO_REPORT }: MachinesSectionProps) {
  const reqPrefix = useId();
  // Board 3.13: the machine cards, or the resource panel; the cards when the section opens.
  const [shows, setShows] = useState<MachinesView>("cards");
  const sends = useRef(0);
  const wide = useWide();
  const [reasons, setReasons] = useState<string[]>([]);
  // The host Remove asks about; it keeps its name while the question closes.
  const [removing, setRemoving] = useState<{ name: string; isAsking: boolean }>({ name: "", isAsking: false });
  // Remove's question gives the focus back to its Remove, or to the local host's Rescan once the row is gone.
  const removeFocus = useRef<HTMLElement | null>(null);
  const homeRef = useRef<HTMLButtonElement>(null);
  const listRef = useRef<HTMLUListElement>(null);
  const aliasRef = useRef<HTMLInputElement>(null);
  const openAddRef = useRef<HTMLButtonElement>(null);
  // The lists sent but not yet in a snapshot, oldest first, and the snapshot's list they were
  // built on. A field sends on blur and the click that blurred it sends right after, before the
  // first commit, so the next edit builds on the newest list sent. Not a copy of the settings: it
  // lasts only until the snapshots hold every list sent, or show settings that none of them are
  // (the engine normalised one, or something else changed them). A snapshot of live facts alone
  // (a probe, a scan, a state) has the base's settings and changes nothing.
  const pending = useRef<{ base: HostConfig[]; sent: HostConfig[][] } | null>(null);
  const shown = useRef(hosts);
  // A moved host, whose move button that still works takes the focus once the snapshot shows the
  // row moved (the clicked one may be disabled at an end, and the moved row loses the focus).
  const moving = useRef<{ name: string; from: number; by: -1 | 1 } | null>(null);
  const rows = hostRows(hosts);
  const distros = addableDistros(hosts, candidates);
  const readOnly = isReadOnly(role, "hosts");
  // Which cards are open (`HostCards`, its rule the model's), kept up with each snapshot's rows.
  const [cards, setCards] = useState(() => hostCardsAt(rows));
  const nextCards = hostCardsAfter(cards, rows);
  if (nextCards !== cards) {
    setCards(nextCards);
  }
  const needing = hostsNeedingYou(rows);
  // The card the needs-you line's link asked for: once open, it comes to the main's top with the focus.
  const shownCard = useRef<string | null>(null);
  useEffect(() => {
    const name = shownCard.current;
    if (name === null) {
      return;
    }
    shownCard.current = null;
    const card = [...(listRef.current?.querySelectorAll<HTMLElement>("[data-host]") ?? [])].find((pane) => pane.dataset["host"] === name);
    const main = card?.closest("main");
    if (card && main) {
      main.scrollTop += card.getBoundingClientRect().top - main.getBoundingClientRect().top;
    }
    card?.querySelector<HTMLElement>("[data-action=toggle-host]")?.focus();
  }, [cards]);
  function showCard(name: string) {
    shownCard.current = name;
    setCards((before) => (isCardOpen(before, name) ? { ...before } : toggledCard(before, name)));
  }
  const stepShown = stepShows("hosts", sshAdd.open, role);
  // Whether the step showed at the last render: the focus follows it in and out.
  const stepWas = useRef(stepShown);
  // The hosts whose Rescan is on its way: its button says so, and a second press sends nothing.
  const rescans = useSendLock();
  // Rescan all, from its press to its last host's answer: a second press meanwhile sends nothing.
  const rescanAllLock = useSendLock();
  const rescanningAll = rescanAllLock.has(RESCAN_ALL);
  // Each machine's Test (board 3.9): pressed until its answer, which shows under its card.
  const tests = useSendLock();
  const [answers, setAnswers] = useState<ReadonlyMap<string, SshTestAnswer>>(() => new Map());
  const tools = useToolActions({ send, shell, onNotice });

  useEffect(() => {
    shown.current = hosts;
    const waiting = pending.current;
    const configs = configsOf(hosts);
    if (waiting !== null && !sameConfigs(configs, waiting.base)) {
      const landed = waiting.sent.findIndex((list) => sameConfigs(list, configs));
      const rest = landed === -1 ? [] : waiting.sent.slice(landed + 1);
      pending.current = rest.length === 0 ? null : { base: configs, sent: rest };
    }
    const move = moving.current;
    const at = move === null ? -1 : hosts.findIndex((host) => host.name === move.name);
    if (move === null || at === move.from) {
      return;
    }
    moving.current = null;
    const row = [...(listRef.current?.querySelectorAll<HTMLElement>("[data-host]") ?? [])].find((pane) => pane.dataset["host"] === move.name);
    const button = (way: "up" | "down") => row?.querySelector<HTMLButtonElement>(`[data-move="${way}"]`);
    const ways = move.by === -1 ? (["up", "down"] as const) : (["down", "up"] as const);
    ways.map(button).find((candidate) => candidate && !candidate.disabled)?.focus();
  }, [hosts]);

  // The step's focus moves, whatever shut it (Cancel, Back, an Add that went through, Escape in
  // Settings): in, the alias field; out, the press that opens it again. A section shown with the
  // step already open moves nothing.
  useEffect(() => {
    if (stepWas.current === stepShown) {
      return;
    }
    stepWas.current = stepShown;
    (stepShown ? aliasRef : openAddRef).current?.focus();
  }, [stepShown]);

  /** Sends `build`'s request; resolves the reasons when the engine refused it or it never went, else none. */
  async function sendOne(build: (req: string) => Request): Promise<string[]> {
    sends.current += 1;
    try {
      const reply = await send(build(`${reqPrefix}-${sends.current}`));
      return reply.ok ? [] : replyError(reply).split("\n");
    } catch (error) {
      return [errorText(error)];
    }
  }

  /** Shows `refused` as the section's reasons and in the HUD's notice, as "<what> not sent: …"; none clears both. */
  function report(what: string, refused: string[]): boolean {
    setReasons(refused);
    onNotice(refused.length === 0 ? null : `${what} not sent: ${refused.join("; ")}`);
    return refused.length === 0;
  }

  /** Sends `request` and reports how it went. Resolves whether it went through. */
  async function request(what: string, build: (req: string) => Request): Promise<boolean> {
    return report(what, await sendOne(build));
  }

  /** Sends the whole list `edit` makes of the newest one; nothing when it makes none. Resolves whether one went through. */
  async function apply(edit: (list: HostConfig[]) => HostConfig[] | null): Promise<boolean> {
    const waiting = pending.current ?? { base: configsOf(shown.current), sent: [] };
    const next = edit(waiting.sent.at(-1) ?? waiting.base);
    if (next === null) {
      return false;
    }
    pending.current = { base: waiting.base, sent: [...waiting.sent, next] };
    const went = await request("Hosts", (req) => ({ type: "hosts.set", req, hosts: next }));
    if (!went) {
      // A refusal committed nothing, and every list sent after it was built on it: the next edit
      // builds on the snapshot's list again.
      pending.current = null;
      moving.current = null;
    }
    return went;
  }

  async function rescan(name: string): Promise<void> {
    if (!rescans.start(name)) {
      return;
    }
    try {
      await request("Rescan", (req) => ({ type: "host.rescan", req, name }));
    } finally {
      rescans.finish(name);
    }
  }

  /**
   * Rescan all: one `host.rescan` per host, in order (there is no request for all), each card's
   * Rescan saying so until its own is answered. The refusals are kept together, each led by its
   * host, so one that goes through after a refused one clears nothing.
   */
  async function rescanAll(): Promise<void> {
    if (!rescanAllLock.start(RESCAN_ALL)) {
      return;
    }
    try {
      const names = rows.map((row) => row.name).filter((name) => rescans.start(name));
      const refused: string[] = [];
      for (const name of names) {
        try {
          refused.push(...(await sendOne((req) => ({ type: "host.rescan", req, name }))).map((reason) => `${name}: ${reason}`));
        } finally {
          rescans.finish(name);
        }
      }
      if (names.length > 0) {
        report("Rescan", refused);
      }
    } finally {
      rescanAllLock.finish(RESCAN_ALL);
    }
  }

  /** Resolves whether the engine took the change. */
  function editSettings(name: string, change: (settings: HostSettings) => Partial<HostSettings>): Promise<boolean> {
    return apply((list) => {
      const settings = list.find((config) => config.name === name)?.settings;
      return settings ? withSettings(list, name, change(settings)) : null;
    });
  }

  /** Test: the machine's eight-step test (`host.test`, spec §4.7) with its kind and its saved settings; its answer under the card. */
  async function test(view: HostView): Promise<void> {
    if (!tests.start(view.name)) {
      return;
    }
    sends.current += 1;
    let answer: SshTestAnswer;
    try {
      const reply = await send({ type: "host.test", req: `${reqPrefix}-${sends.current}`, kind: view.kind, settings: view.settings });
      answer = reply.ok ? testAnswerOf(reply.result as HostTestResult) : refusedTest(replyError(reply).split("\n"));
    } catch (error) {
      answer = refusedTest([errorText(error)]);
    } finally {
      tests.finish(view.name);
    }
    const at = new Date().toISOString();
    setAnswers((was) => new Map(was).set(view.name, { ...answer, at }));
  }

  /** The tick (board 3.9, D4): the local machine's sends at once; a WSL or SSH machine's untick asks first, as it removes the machine. */
  function tick({ name, removable }: HostRow, ticked: boolean, box: HTMLElement | null) {
    if (!ticked && removable) {
      removeFocus.current = box;
      setRemoving({ name, isAsking: true });
      return;
    }
    void editSettings(name, () => ({ agents: ticked }));
  }

  function remove() {
    const { name } = removing;
    removeFocus.current = homeRef.current;
    setRemoving({ name, isAsking: false });
    void apply((list) => without(list, name));
  }

  async function addSsh() {
    // A second press while the first is on its way sends nothing.
    if (!sshAdd.add.adding) {
      await sshAdd.addHost((alias) => apply((list) => withSsh(list, alias)));
    }
  }

  const step = stepShown ? <AddSshStep step={sshAdd} aliasRef={aliasRef} onAdd={() => void addSsh()} onCancel={sshAdd.cancel} /> : null;
  const hostReasons = <ReasonList reasons={reasons} data-part="host-reasons" />;

  return (
    <Dialog.Section
      look="page"
      // The step has its own head: where it is, and what to do (S-e).
      title={stepShown ? STEP_HEADS["add-ssh"].title : "Machines"}
      lead={stepShown ? STEP_HEADS["add-ssh"].lead : shows === "resources" ? RESOURCES_LEAD : sectionLead("hosts")}
      help={stepShown ? undefined : sectionHelp("hosts")}
      data-part="hosts"
      readOnly={readOnlyNote(role, "hosts")}
    >
      {stepShown && !wide ? (
        // The phone: the step is a screen of its own; Settings' head bar holds its Back, which keeps what it holds.
        <>
          {step}
          {hostReasons}
        </>
      ) : (
        <>
          {/* Board 3.13: the switch over the section; the panel only reports, so a remote tab shows it too. */}
          {stepShown ? null : <Segmented<MachinesView> label="Machines view" labelLook="hidden" look="joined" value={shows} options={VIEWS} onValueChange={setShows} data-part="machines-view" />}
          {!stepShown && shows === "resources" ? (
            <ResourcesPanel hosts={hosts} {...resources} />
          ) : (
            <>
              {step ?? (
                <ActionsRow>
                  <Button ref={homeRef} aria-disabled={rescanningAll || undefined} data-action="rescan-all" onClick={() => void rescanAll()}>
                    {rescanningAll ? "Re-checking…" : "Re-check all"}
                  </Button>
                  {readOnly
                    ? null
                    : distros.map(({ distro, hasClaude }) => (
                        <Button key={distro} data-part="add-distro" data-action="add-distro" onClick={() => void apply((list) => withDistro(list, distro))}>
                          {`Add WSL distro ${hasClaude ? distro : `${distro} (no Claude Code)`}`}
                        </Button>
                      ))}
                  {readOnly ? null : (
                    <Button ref={openAddRef} variant="primary" data-action="open-add-ssh" onClick={sshAdd.show}>
                      Add SSH machine
                    </Button>
                  )}
                </ActionsRow>
              )}
              {needing === null ? null : (
                <Banner as="div" tone={needing.tone} data-part="hosts-need-you">
                  <Banner.Row>
                    <span>{needing.text}</span>
                    <Button variant="link" data-action="show-host" onClick={() => showCard(needing.first)}>
                      {`Show ${needing.first}`}
                    </Button>
                  </Banner.Row>
                </Banner>
              )}
              {hostReasons}
              {/* The cards side by side as the width grows (issue #60): one on a phone, two at 1440, more on a wider window. */}
              <Pane.List ref={listRef} columns="fit">
                {rows.map((row, index) => (
                  <HostCardView
                    key={row.name}
                    row={row}
                    card={hostCard(hosts[index]!, hosts[index]!.settings.agents, !readOnly, null, "settings")}
                    tools={readOnly ? null : tools}
                    onTick={(ticked) => tick(row, ticked, document.activeElement instanceof HTMLElement ? document.activeElement : null)}
                    onAgentsAtOnce={readOnly ? undefined : (value) => void editSettings(row.name, () => ({ agentsAtOnce: value }))}
                    onBuildsAtOnce={readOnly ? undefined : (value) => void editSettings(row.name, () => ({ buildsAtOnce: value }))}
                    onCallsAtOnce={readOnly ? undefined : (value) => void editSettings(row.name, () => ({ callsAtOnce: value }))}
                    isTesting={tests.has(row.name)}
                    answer={answers.get(row.name) ?? null}
                    onTest={() => void test(hosts[index]!)}
                    place={index + 1}
                    isFirst={index === 0}
                    isLast={index === rows.length - 1}
                    readOnly={readOnly}
                    expanded={isCardOpen(cards, row.name)}
                    onToggle={() => setCards((before) => toggledCard(before, row.name))}
                    isRescanning={rescans.has(row.name)}
                    onSettings={(change) => editSettings(row.name, change)}
                    onMove={(by) => {
                      moving.current = { name: row.name, from: index, by };
                      void apply((list) => moved(list, row.name, by));
                    }}
                    onRescan={() => void rescan(row.name)}
                  />
                ))}
              </Pane.List>
            </>
          )}
        </>
      )}
      <ConfirmDialog
        open={removing.isAsking}
        title={`Remove the machine ${removing.name}?`}
        detail={untickDetail(removing.name)}
        confirmLabel="Remove"
        tone="danger"
        onConfirm={remove}
        onCancel={() => setRemoving({ name: removing.name, isAsking: false })}
        returnFocus={removeFocus}
        data-part="remove-host-dialog"
      />
    </Dialog.Section>
  );
}

type HostCardViewProps = {
  row: HostRow;
  /** Its machine card (board 3.9): the tick, the tool rows, agents, builds and model calls at once. */
  card: Card;
  /** The tool rows' presses; null on a remote device. */
  tools: ToolActions | null;
  onTick(ticked: boolean): void;
  onAgentsAtOnce: ((value: number) => void) | undefined;
  /** Bounded resources: builds at once (null is Auto) and model calls at once, sent at once; none on a remote device. */
  onBuildsAtOnce: ((value: number | null) => void) | undefined;
  onCallsAtOnce: ((value: number) => void) | undefined;
  /** Its Test is on its way. */
  isTesting: boolean;
  /** Its last Test's answer. */
  answer: SshTestAnswer | null;
  onTest(): void;
  /** Its place in the order, from 1. */
  place: number;
  isFirst: boolean;
  isLast: boolean;
  /** A remote client's card: its settings as text, Rescan its one control. */
  readOnly: boolean;
  expanded: boolean;
  onToggle(): void;
  /** Its Rescan is on its way to the engine. */
  isRescanning: boolean;
  /** Changes the host's settings, from the newest ones the section knows. Resolves whether the engine took them. */
  onSettings(change: (settings: HostSettings) => Partial<HostSettings>): Promise<boolean>;
  onMove(by: -1 | 1): void;
  onRescan(): void;
};

/**
 * One machine's card (board 3.9, P5-R27): the machine card with agents at once, its own labelled control (P5-R28),
 * then its footer line under one full rule, the glance (issue #60): "Details", the state and its clones, and while
 * shut the clone folder and the QA address; and at its end the machine's actions together, Rescan, Up, Down and Test.
 * Open, the fold holds the settings to edit, each value once in its own field, and the PATH folded to its first
 * folders. No Remove: an untick removes a WSL or SSH machine (D4, P5-R3).
 */
function HostCardView({ row, card, tools, onTick, onAgentsAtOnce, onBuildsAtOnce, onCallsAtOnce, isTesting, answer, onTest, place, isFirst, isLast, readOnly, expanded, onToggle, isRescanning, onSettings, onMove, onRescan }: HostCardViewProps) {
  const { name, roots } = row;
  const [draft, setDraft] = useState("");
  const newRootRef = useRef<HTMLInputElement>(null);

  function addRoot() {
    const path = draft.trim();
    if (path !== "") {
      setDraft("");
      void onSettings(({ cloneRoots }) => ({ cloneRoots: [...cloneRoots, path] }));
    }
  }

  // The machine's actions, together at the footer line's end (issue #60): Rescan, Up, Down and Test.
  const actions = (
    <>
      {/* `aria-disabled`, not `disabled`, while on its way: it keeps the focus. */}
      <Button aria-label={`Rescan ${name}`} data-action="rescan-host" aria-disabled={isRescanning || undefined} onClick={onRescan}>
        {isRescanning ? "Rescanning…" : "Rescan"}
      </Button>
      {readOnly ? null : (
        <>
          <Button aria-label={`Move ${name} up`} data-action="move-host" data-move="up" disabled={isFirst} onClick={() => onMove(-1)}>
            Up
          </Button>
          <Button aria-label={`Move ${name} down`} data-action="move-host" data-move="down" disabled={isLast} onClick={() => onMove(1)}>
            Down
          </Button>
          <Button aria-label={`Test ${name}`} data-action="test-host" aria-disabled={isTesting || undefined} aria-pressed={isTesting ? true : undefined} onClick={() => !isTesting && onTest()}>
            {isTesting ? "Testing…" : "Test"}
          </Button>
        </>
      )}
    </>
  );

  return (
    <MachineCard
      card={card}
      tools={tools}
      readOnly={readOnly}
      onTick={onTick}
      {...(onAgentsAtOnce === undefined ? {} : { onAgentsAtOnce })}
      {...(onBuildsAtOnce === undefined ? {} : { onBuildsAtOnce })}
      {...(onCallsAtOnce === undefined ? {} : { onCallsAtOnce })}
    >
      <HostCard frame="inset" tone={row.needsYou ? "danger" : "plain"} expanded={expanded} onToggle={onToggle} data-host={name} data-place={place}>
        <HostCard.Head toggle={{ label: `Details of ${name}`, word: "Details", "data-action": "toggle-host" }} actions={{ machine: name, buttons: actions }}>
          <span>
            <HostCard.State tone={row.state.tone} data-part="host-state">
              {row.state.text}
            </HostCard.State>
            {row.clonesFound === null ? null : (
              <>
                {/* The space between is where the line may break: the count goes whole to the next. */}
                {" "}
                <HostCard.Count>
                  {"· "}
                  <span data-part="clones-found">{row.clonesFound}</span>
                </HostCard.Count>
              </>
            )}
          </span>
          {/* Shut, the glance: the clone folder and the QA address (board 3.9). Open, their fields say them, once. */}
          {expanded ? null : (
            <>
              {/* Where a clone goes: the engine's answer (P5-R24), not the first folder as set (final review Minor 2). */}
              <HostCard.Fact label="Clone folder" data-part="clone-folder-fact">
                {row.cloneFolder ?? "its first clone folder"}
              </HostCard.Fact>
              <HostCard.Fact label="QA address" data-part="qa-address-fact">
                {row.qaAddress || "none"}
              </HostCard.Fact>
            </>
          )}
        </HostCard.Head>
        {row.state.reason === null ? null : <HostCard.Reason data-part="host-reason">{row.state.reason}</HostCard.Reason>}
        <HostCard.Body>
          <HostCard.Column label="Clone folders">
            {roots.length === 0 ? (
              <Pane.Note tone="muted" data-part="usual-folders">
                {USUAL_FOLDERS_NOTE}
              </Pane.Note>
            ) : null}
            <Pane.List>
              {roots.map((root, index) => (
                <li key={`${index}-${root.path}`} className={ROOT_ROW} data-part="clone-root">
                  {readOnly ? (
                    // Read-only, the folder is text, whole: a phone can neither hover nor scroll a field it may not edit.
                    <div className="min-w-0 flex-1">
                      <Pane.Note tone="plain" data-part="clone-root-path">
                        {root.path}
                      </Pane.Note>
                    </div>
                  ) : (
                    <CommitField
                      label={`Clone folder ${index + 1} of ${name}`}
                      labelLook="hidden"
                      value={root.path}
                      onCommit={(text) => {
                        const path = text.trim();
                        // A blank folder is no edit: nothing to send, nothing refused.
                        return path === "" ? Promise.resolve(true) : onSettings(({ cloneRoots }) => ({ cloneRoots: cloneRoots.map((kept, at) => (at === index ? path : kept)) }));
                      }}
                    />
                  )}
                  {root.notFound ? <MonoChip tone="attention">not found</MonoChip> : null}
                  {readOnly ? null : (
                    <Button
                      aria-label={`Remove the clone folder ${root.path} of ${name}`}
                      data-action="remove-root"
                      onClick={() => {
                        void onSettings(({ cloneRoots }) => ({ cloneRoots: cloneRoots.filter((_, at) => at !== index) }));
                        // Its own row goes with the snapshot: the host's new folder field takes the focus.
                        newRootRef.current?.focus();
                      }}
                    >
                      Remove
                    </Button>
                  )}
                </li>
              ))}
              {readOnly ? null : (
                <li className={ROOT_ROW}>
                  <TextField
                    ref={newRootRef}
                    label={`New clone folder for ${name}`}
                    typing="verbatim"
                    labelLook="hidden"
                    placeholder="Add a clone folder"
                    value={draft}
                    data-part="new-root"
                    onChange={(event) => setDraft(event.currentTarget.value)}
                    onKeyDown={(event) => {
                      if (event.key === "Enter") {
                        // Enter sends the field at once, a host edit being an action (spec S2); no default with it, so a form put around it would not submit.
                        event.preventDefault();
                        addRoot();
                      }
                    }}
                  />
                  <Button aria-label={`Add a clone folder to ${name}`} data-action="add-root" onClick={addRoot}>
                    Add
                  </Button>
                </li>
              )}
            </Pane.List>
            {row.unused.map((clone) => (
              <Pane.Note key={clone.path} tone="muted" data-part="unused-clone">
                {`${clone.repo} (${clone.path}) ${clone.text}`}
              </Pane.Note>
            ))}
          </HostCard.Column>
          <HostCard.Column label="Tool paths">
            {row.tools.length > 0 ? (
              <FactList look="rows">
                {row.tools.map(({ tool, path }) => (
                  <FactList.Item key={tool} term={tool} kind="code">
                    {path === null ? "not found" : <FactList.Path>{path}</FactList.Path>}
                  </FactList.Item>
                ))}
              </FactList>
            ) : (
              <Pane.Note tone="muted" data-part="not-probed">
                {NOT_PROBED}
              </Pane.Note>
            )}
            {row.path === null ? null : <PathFolders folders={row.path.folders} />}
            {row.path?.note ? (
              // Board 0.1: muted while it only says where the PATH came from, gold when the user acts.
              <Pane.Note tone={row.path.note.tone === "attention" ? "attention" : "muted"} data-part="path-note">
                {row.path.note.text}
              </Pane.Note>
            ) : null}
            {readOnly ? (
              // Each term over its value: a term never wraps beside a long path.
              <FactList look="wrap">
                <FactList.Item term="claude path" kind="code">
                  {row.claudePath || "the one on PATH"}
                </FactList.Item>
                <FactList.Item term="gh path" kind="code">
                  {row.ghPath || "the one on PATH"}
                </FactList.Item>
              </FactList>
            ) : (
              <>
                {/* The field's key is the saved value: a new snapshot value shows as typed text would not. */}
                <CommitField
                  key={`claude-${row.claudePath}`}
                  label={`claude path of ${name}`}
                  value={row.claudePath}
                  placeholder="the one on PATH"
                  data-part="claude-path"
                  onCommit={(text) => onSettings(() => ({ claudePath: overrideOf(text) }))}
                />
                <CommitField
                  key={`gh-${row.ghPath}`}
                  label={`gh path of ${name}`}
                  value={row.ghPath}
                  placeholder="the one on PATH"
                  data-part="gh-path"
                  onCommit={(text) => onSettings(() => ({ ghPath: overrideOf(text) }))}
                />
              </>
            )}
          </HostCard.Column>
          <HostCard.Column label="QA address">
            {readOnly ? (
              // The column's caption names it: the value alone.
              <Pane.Note tone="plain" data-part="qa-address-value">
                {row.qaAddress || "none: the link as the agent wrote it"}
              </Pane.Note>
            ) : (
              <CommitField
                key={`qa-${row.qaAddress}`}
                label={`QA address of ${name}`}
                // The column's caption names it already.
                labelLook="hidden"
                value={row.qaAddress}
                placeholder="none: the link as the agent wrote it"
                data-part="qa-address"
                onCommit={(text) => onSettings(() => ({ qaAddress: overrideOf(text) }))}
              />
            )}
            <Pane.Note tone="muted" data-part="qa-address-note">
              {QA_ADDRESS_NOTE}
            </Pane.Note>
          </HostCard.Column>
        </HostCard.Body>
        {answer === null ? null : (
          // Board 3.9's box (parity N4): the accent's edge, its head "TEST · 8 STEPS" and the time it ran.
          <Pane.Selected data-part="host-test">
            <Pane.Head data-part="test-head" label={`Test · ${answer.steps.length} steps`} aside={clockTime(answer.at)} />
            <TestSteps answer={answer} name={name} />
          </Pane.Selected>
        )}
      </HostCard>
    </MachineCard>
  );
}

/**
 * Issue #24: the PATH the tools were looked for on, which the agents and checks run with, a folder a line. Folded to
 * its first `PATH_SHOWN` folders (issue #60): a PATH of twenty folders never makes the card hundreds of px tall; "Show
 * all <n> PATH folders" opens the rest, and folds them again.
 */
function PathFolders({ folders }: { folders: readonly string[] }) {
  const id = useId();
  const [open, setOpen] = useState(false);
  const folds = folders.length > PATH_SHOWN;
  const shown = folds && !open ? folders.slice(0, PATH_SHOWN) : folders;
  return (
    <>
      <FactList look="rows" data-part="helper-path" id={id}>
        <FactList.Item term="PATH" kind="code">
          {shown.map((folder, index) => (
            <FactList.Path key={`${index}-${folder}`}>{folder}</FactList.Path>
          ))}
        </FactList.Item>
      </FactList>
      {folds ? (
        <FoldToggle.Link
          expanded={open}
          onToggle={() => setOpen((was) => !was)}
          label={open ? `Show the first ${PATH_SHOWN} PATH folders` : `Show all ${folders.length} PATH folders`}
          controls={id}
          data-action="toggle-path"
        />
      ) : null}
    </>
  );
}

type CommitFieldProps = {
  label: string;
  labelLook?: "caption" | "hidden";
  /** The saved value; the field starts from it. */
  value: string;
  placeholder?: string;
  "data-part"?: string;
  /** The text, sent on Enter or blur once it differs from what was last sent. Resolves whether the engine took it. */
  onCommit(text: string): Promise<boolean>;
};

/**
 * A saved setting's field: typed freely, sent on Enter or when it loses the focus, once per change.
 * A text the engine refused stays for the user to fix, and the field says it is not saved until the
 * engine takes a text or the field holds the saved one again, whatever else goes through meanwhile.
 * Enter sends it again; losing the focus does not.
 */
function CommitField({ label, labelLook = "caption", value, placeholder, onCommit, ...rest }: CommitFieldProps) {
  const saved = useRef(value);
  const sent = useRef(value);
  const [refused, setRefused] = useState<string | null>(null);

  async function commit(text: string) {
    if (text === sent.current) {
      setRefused(null);
      return;
    }
    sent.current = text;
    const went = await onCommit(text);
    // A newer text went out meanwhile: its answer decides.
    if (sent.current !== text) {
      return;
    }
    if (went) {
      saved.current = text;
    } else {
      sent.current = saved.current;
    }
    setRefused(went ? null : text);
  }

  function onKeyDown(event: KeyboardEvent<HTMLInputElement>) {
    if (event.key === "Enter") {
      // Enter sends the field at once, a host edit being an action (spec S2); no default with it, so a form put around it would not submit.
      event.preventDefault();
      void commit(event.currentTarget.value);
    }
  }

  return (
    <TextField
      label={label}
      labelLook={labelLook}
      // A folder, a tool's path or a QA address: words a machine reads (issue #11).
      typing="verbatim"
      defaultValue={value}
      placeholder={placeholder}
      data-part={rest["data-part"]}
      error={refused === null ? null : NOT_SAVED}
      onKeyDown={onKeyDown}
      onBlur={({ currentTarget: { value: text } }) => {
        if (text !== refused) {
          void commit(text);
        }
      }}
    />
  );
}
