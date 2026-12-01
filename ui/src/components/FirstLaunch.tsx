import { useId, useRef, useState, type ReactNode } from "react";
import { useSshAdd } from "../hooks/useSshAdd";
import { useToolActions } from "../hooks/useToolActions";
import {
  CLAUDE_PLAN_LINK,
  continueOpen,
  FIRST_LAUNCH_START,
  FIRST_LAUNCH_STEPS,
  machinesFoot,
  type MayContinue,
  NEEDS_A_PLAN,
  SET_UP_ON_DESKTOP,
  stepShown,
  type FirstLaunchState,
} from "../model/firstLaunch";
import {
  configsOf,
  continueList,
  machineCards,
  NO_PICKS,
  machinesLead,
  noAgentToolAnywhere,
  SSH_HELPER_LINE,
  untickDetail,
  withDistro,
  without,
  withSettings,
  withSsh,
  shownTick,
  type MachineCard as Card,
  type Picks,
} from "../model/machines";
import type { HostCandidate } from "../protocol/generated/HostCandidate";
import type { HostConfig } from "../protocol/generated/HostConfig";
import type { HostView } from "../protocol/generated/HostView";
import type { RepoView } from "../protocol/generated/RepoView";
import type { Request } from "../protocol/generated/Request";
import type { ShellApi } from "../transport/shell";
import { STEP_HEADS } from "../model/settings/sections";
import { AddSshStep } from "./AddSshStep";
import { MachineCard } from "./MachineCard";
import { RepositoriesScreen } from "./RepositoriesScreen";
import { errorText, replyError, type Send } from "./send";
import { Button } from "./ui/Button";
import { ConfirmDialog } from "./ui/ConfirmDialog";
import { EntryList } from "./ui/EntryList";
import { Label } from "./ui/Label";
import { Pane } from "./ui/Pane";
import { ReasonList } from "./ui/ReasonList";
import { ScreenHeading } from "./ui/ScreenHeading";
import { ScrollPage } from "./ui/ScrollPage";
import { StepTrail } from "./ui/StepTrail";
import { TextField } from "./ui/TextField";
import { TextLink } from "./ui/TextLink";
import { Wordmark } from "./ui/Wordmark";

/** Why a press while a machine list is on its way sends nothing. */
const STILL_SENDING = "The last change is still on its way. Press again once it lands.";

/**
 * The frame of both screens: the header, then the screen, at most as wide as board 3.1's column. It sits in a
 * `ScrollPage`, the window's width, so the screen scrolls at the wide breakpoint too, its scrollbar at the window's edge
 * (issue #4).
 */
const FRAME = "mx-auto flex w-full max-w-5xl flex-col gap-4 px-8 py-5 max-wide:px-4 max-wide:py-4";
const HEADER = "flex flex-wrap items-center gap-x-3.5 gap-y-2";
/** Another alias: its field, then Test and add beside it, under it on a phone; an edge rule above, as the aliases' rows. */
const OTHER_ALIAS = "grid gap-2 border-t border-edge pt-2 wide:grid-cols-[minmax(0,1fr)_auto] wide:items-end";
/** The field's caption over its input. */
const OTHER_FIELD = "grid min-w-0 gap-1";

/** The header of board 3.1: `JARVIS · SET UP`, and the two steps at the line's end. */
function SetupHeader({ step }: { step: FirstLaunchState["step"] }) {
  return (
    <header className={HEADER}>
      <Wordmark />
      <Label>· Set up</Label>
      <span className="ml-auto">
        <StepTrail label="Set up steps" steps={FIRST_LAUNCH_STEPS} current={step} />
      </span>
    </header>
  );
}

export type FirstLaunchProps = {
  /** The snapshot's machines, each with the engine's tick proposal (P5-C6). */
  hosts: readonly (HostView)[];
  /** The WSL distros no machine runs in, each with the engine's proposal (D3). */
  candidates: readonly HostCandidate[];
  /** The engine's `mayContinue` (Ruling P5-C6). */
  may: MayContinue;
  /** The desktop's ssh config aliases no machine lists (D15). */
  sshAliases: readonly string[];
  /** The connected repositories as the engine shows them (the Repositories screen, board 3.4). */
  repos: readonly RepoView[];
  /** The machine the Tie All clones a repository on that no machine holds (the engine's `firstLaunch.clonesOn`, P5-R33). */
  clonesOn: string | null;
  send: Send;
  /** The desktop's shell: it opens a sign-in's address (D7). */
  shell: ShellApi | null;
  /** The command's time. */
  now(): number;
  onNotice(text: string | null): void;
  /** The HUD's one banner slot (the engine's state, a notice), over the screen. */
  banner: ReactNode;
};

/**
 * The first launch (user-flow P5, D1; boards 3.1, 3.2, 1.1): the header `JARVIS · SET UP` with its steps
 * `1 Machines · 2 Repositories`, then the Machines screen until Continue finds a ready machine, then the
 * Repositories screen (board 3.4, `RepositoriesScreen`), whose Skip or Continue ends the first launch. The Machines screen has no Skip (P5-R1). Each tick the user presses acts at once (a
 * `hosts.set`, spec S2), but for Jarvis's own ticks: a proposed candidate's untick is a staged pick, and Continue
 * sends the proposals (P5-R2). The untick of a WSL or SSH machine asks first, as it removes the machine and its
 * helper (D3, D4).
 */
export function FirstLaunch({ hosts, candidates, may, sshAliases, repos, clonesOn, send, shell, now, onNotice, banner }: FirstLaunchProps) {
  const [state, setState] = useState<FirstLaunchState>(FIRST_LAUNCH_START);
  const [picks, setPicks] = useState<Picks>(NO_PICKS);
  const ready = may.ok;
  const step = stepShown(state, ready);
  if (step !== state.step) {
    setState({ step, continued: true });
  }
  return (
    <ScrollPage>
      <div className={FRAME} data-hud="" data-view="first-launch" data-part="first-launch" data-step={step}>
        <SetupHeader step={step} />
        {banner}
        {step === "machines" ? (
          <MachinesScreen
            hosts={hosts}
            candidates={candidates}
            may={may}
            sshAliases={sshAliases}
            send={send}
            shell={shell}
            onNotice={onNotice}
            picks={picks}
            onPicks={setPicks}
            onContinued={() => setState({ step: "machines", continued: true })}
          />
        ) : (
          <RepositoriesScreen hosts={hosts} repos={repos} clonesOn={clonesOn} send={send} now={now} onNotice={onNotice} />
        )}
      </div>
    </ScrollPage>
  );
}

type MachinesScreenProps = Omit<FirstLaunchProps, "now" | "banner" | "repos" | "clonesOn"> & {
  picks: Picks;
  onPicks(change: (picks: Picks) => Picks): void;
  /** Continue's list went through (or there was none to send). */
  onContinued(): void;
};

/** Board 3.1: where agents run. */
function MachinesScreen({ hosts, candidates, may, sshAliases, send, shell, onNotice, picks, onPicks, onContinued }: MachinesScreenProps) {
  const reqPrefix = useId();
  const sends = useRef(0);
  const [reasons, setReasons] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  // The same fact for a press in the same tick as the one that sent (a state is read a render late).
  const sending = useRef(false);
  // A test or a machine list went out from this screen: board 3.2's "Nothing was changed." is no longer true.
  const [sent, setSent] = useState(false);
  const [rechecking, setRechecking] = useState(false);
  const [untick, setUntick] = useState<{ name: string; isAsking: boolean }>({
    name: "",
    isAsking: false,
  });
  const untickFocus = useRef<HTMLElement | null>(null);
  const continueRef = useRef<HTMLButtonElement>(null);
  const aliasRef = useRef<HTMLInputElement>(null);
  const [other, setOther] = useState("");
  const sshAdd = useSshAdd({ send, onNotice, active: true });
  const tools = useToolActions({ send, shell, onNotice });
  const cards = machineCards(hosts, candidates, picks);
  const foot = machinesFoot(may, hosts, candidates, picks, sent);
  const open = continueOpen(may, hosts, candidates, picks);

  async function request(build: (req: string) => Request): Promise<boolean> {
    sends.current += 1;
    let refused: string[];
    try {
      const reply = await send(build(`${reqPrefix}-${sends.current}`));
      refused = reply.ok ? [] : replyError(reply).split("\n");
    } catch (error) {
      refused = [errorText(error)];
    }
    setReasons(refused);
    onNotice(refused.length === 0 ? null : `Machines not sent: ${refused.join("; ")}`);
    return refused.length === 0;
  }

  /**
   * One `hosts.set` at a time, with the whole list built on the newest snapshot (Ruling T13a). A press while one is on
   * its way is refused aloud, never dropped in silence: its list would be built on a snapshot the first one changes.
   * Resolves whether the engine took it.
   */
  async function sendList(list: HostConfig[]): Promise<boolean> {
    if (sending.current) {
      setReasons([STILL_SENDING]);
      return false;
    }
    sending.current = true;
    setBusy(true);
    setSent(true);
    try {
      return await request((req) => ({ type: "hosts.set", req, hosts: list }));
    } finally {
      sending.current = false;
      setBusy(false);
    }
  }

  function tick(card: Card, ticked: boolean, box: HTMLElement | null) {
    if (card.kind === "candidate") {
      if (card.proposed) {
        // Jarvis's own tick: its untick is the user's pick, staged (P5-R2).
        onPicks((was) => ({
          ...was,
          declined: new Set([...was.declined, card.name]),
        }));
      } else {
        // The user's own tick: the distro is added at once, its helper installed.
        onPicks((was) => ({
          ...was,
          declined: new Set([...was.declined].filter((distro) => distro !== card.name)),
        }));
        void sendList(withDistro(configsOf(hosts), card.name));
      }
      return;
    }
    if (card.removable) {
      untickFocus.current = box;
      setUntick({ name: card.name, isAsking: true });
      return;
    }
    // The local machine stays listed: its tick is its setting (D4). The user's tick overrides Jarvis's untick proposal (P5-C6).
    const view = hosts.find((host) => host.name === card.name);
    onPicks((was) => ({ ...was, taken: ticked ? new Set([...was.taken, card.name]) : new Set([...was.taken].filter((name) => name !== card.name)) }));
    if (view && view.settings.agents !== ticked && (ticked || shownTick(view, picks))) {
      void sendList(withSettings(configsOf(hosts), card.name, { agents: ticked }));
    }
  }

  async function goOn() {
    const list = continueList(hosts, candidates, picks);
    if (list !== null && !(await sendList(list))) {
      return;
    }
    onContinued();
  }

  /** Re-check: a rescan of each machine in order; pressed until the last is answered, and a second press sends nothing. */
  async function recheck() {
    if (rechecking) {
      return;
    }
    setRechecking(true);
    try {
      for (const { name } of hosts) {
        await request((req) => ({ type: "host.rescan", req, name }));
      }
    } finally {
      setRechecking(false);
    }
  }

  function testAndAdd(alias: string) {
    const trimmed = alias.trim();
    if (trimmed === "") {
      return;
    }
    sshAdd.edit(trimmed);
    sshAdd.show();
    setSent(true);
    void sshAdd.test(trimmed);
  }

  return (
    <>
      <ScreenHeading>Where do agents run?</ScreenHeading>
      <Pane.Note tone="muted">{machinesLead(hosts)}</Pane.Note>
      {noAgentToolAnywhere(hosts, candidates) ? (
        <Pane.Note tone="attention" data-part="needs-a-plan">
          {`${NEEDS_A_PLAN} `}
          <TextLink href={CLAUDE_PLAN_LINK}>claude.ai</TextLink>
        </Pane.Note>
      ) : null}
      <Pane.List>
        {cards.map((card) => (
          <MachineCard
            key={`${card.kind}-${card.name}`}
            card={card}
            tools={tools}
            onTick={(ticked) => tick(card, ticked, document.activeElement instanceof HTMLElement ? document.activeElement : null)}
            onAgentsAtOnce={
              card.kind === "host"
                ? (value) =>
                    void sendList(
                      withSettings(configsOf(hosts), card.name, {
                        agentsAtOnce: value,
                      }),
                    )
                : undefined
            }
          />
        ))}
      </Pane.List>
      {sshAdd.open ? (
        <>
          {/* Board 3.10's lead: the rule for Add (Settings shows it as its step's lead). */}
          <Pane.Note tone="muted" data-part="add-ssh-lead">
            {STEP_HEADS["add-ssh"].lead}
          </Pane.Note>
          <AddSshStep step={sshAdd} aliasRef={aliasRef} onAdd={() => void sshAdd.addHost((alias) => sendList(withSsh(configsOf(hosts), alias)))} onCancel={sshAdd.cancel} />
        </>
      ) : (
        <Pane as="div" data-part="ssh-aliases">
          <Pane.Label>From your ssh config</Pane.Label>
          <Pane.Note tone="muted" data-part="ssh-helper-line">
            {SSH_HELPER_LINE}
          </Pane.Note>
          {sshAliases.length === 0 ? (
            <Pane.Note tone="muted">No aliases in your ssh config.</Pane.Note>
          ) : (
            <EntryList aria-label="Aliases in your ssh config">
              {sshAliases.map((alias) => (
                <EntryList.Item key={alias} text={alias} sign="add" data-alias={alias}>
                  <Button aria-label={`Test and add ${alias}`} data-action="test-and-add" onClick={() => testAndAdd(alias)}>
                    Test and add
                  </Button>
                </EntryList.Item>
              ))}
            </EntryList>
          )}
          <div className={OTHER_ALIAS}>
            <div className={OTHER_FIELD}>
              <TextField
                label="Another SSH alias"
                typing="verbatim"
                placeholder="alias from ~/.ssh/config"
                value={other}
                data-part="other-alias"
                onChange={(event) => setOther(event.currentTarget.value)}
                onKeyDown={(event) => {
                  if (event.key === "Enter") {
                    event.preventDefault();
                    testAndAdd(other);
                  }
                }}
              />
            </div>
            <Button aria-label="Test and add the alias" data-action="test-and-add-other" disabled={other.trim() === ""} onClick={() => testAndAdd(other)}>
              Test and add
            </Button>
          </div>
        </Pane>
      )}
      <ReasonList reasons={reasons} data-part="machines-reasons" />
      <Pane.Note tone="muted" data-part="machines-foot">
        {foot}
      </Pane.Note>
      <Pane.Actions look="step">
        <Button data-action="recheck" aria-disabled={rechecking || undefined} onClick={() => void recheck()}>
          {rechecking ? "Re-checking…" : "Re-check"}
        </Button>
        <Button ref={continueRef} variant="primary" data-action="continue" disabled={!open} aria-disabled={busy || undefined} onClick={() => void goOn()}>
          Continue
        </Button>
      </Pane.Actions>
      <ConfirmDialog
        open={untick.isAsking}
        title={`Untick ${untick.name}?`}
        detail={untickDetail(untick.name)}
        confirmLabel="Untick"
        tone="danger"
        onConfirm={() => {
          setUntick({ name: untick.name, isAsking: false });
          untickFocus.current = continueRef.current;
          void sendList(without(configsOf(hosts), untick.name));
        }}
        onCancel={() => setUntick({ name: untick.name, isAsking: false })}
        returnFocus={untickFocus}
        data-part="untick-dialog"
      />
    </>
  );
}

/** A remote tab of a store that is not set up yet (D2): this line, and nothing else. */
export function SetUpOnTheDesktop() {
  return (
    <ScrollPage>
      <div className={FRAME} data-hud="" data-view="set-up-on-the-desktop">
        <header className={HEADER}>
          <Wordmark />
        </header>
        <Pane.Note tone="plain">{SET_UP_ON_DESKTOP}</Pane.Note>
      </div>
    </ScrollPage>
  );
}
