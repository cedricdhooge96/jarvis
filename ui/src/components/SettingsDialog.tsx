import { useEffect, useReducer, useRef, useState, type RefObject } from "react";
import type { EngineRestart } from "../hooks/useEngineRestart";
import type { PairingState } from "../hooks/usePairing";
import type { SshAddStep } from "../hooks/useSshAdd";
import { useWide } from "../hooks/useWide";
import { counted } from "../model/settings/apply";
import { changesOf, type Change } from "../model/settings/draft";
import { changedFromDefault, search } from "../model/settings/find";
import { settingElementId, shownSettings, type ShownSetting } from "../model/settings/rows";
import { firstSection, sectionHelp, sectionLead, sectionRows, stepShows, type SectionId, type SectionRow } from "../model/settings/sections";
import type { SetupTarget } from "../model/setupCard";
import { layeredRepoOf, repoKeyOf, settingsOf, type Setting, type SettingKey, type SettingValue } from "../model/settings/settings";
import { EMPTY_SETUP, inboxRepoSetup, pageOfSetupRow, repoPageOf, setupKeyOf, type RepoPage } from "../model/settings/setupRows";
import { flowKeyOf, flowListKeyOf, inboxFlows, layerWithNewFlow, layerWithoutFlow, namesFlow, promptFills, scopeFlows, SHARED } from "../model/settings/flows";
import type { StepKey } from "../protocol/generated/StepKey";
import type { FlowId } from "../protocol/generated/FlowId";
import type { FlowView } from "../protocol/generated/FlowView";
import { unconnectedClones } from "../model/setups";
import type { SettingsView } from "../model/settings/view";
import { queryWords } from "../model/settings/words";
import type { HostCandidate } from "../protocol/generated/HostCandidate";
import type { Clock } from "../store/clock";
import type { ShellApi } from "../transport/shell";
import { GatewaySection } from "./GatewaySection";
import { MachinesSection } from "./MachinesSection";
import { RepositoriesSection } from "./RepositoriesSection";
import { sendDoc, sendWithNotice, writeDoc, type Send } from "./send";
import { AboutSection } from "./settings/AboutSection";
import { ChangedSection } from "./settings/ChangedSection";
import { LANDED_MS, LandedSetting } from "./settings/landed";
import { LimitsSection } from "./settings/LimitsSection";
import { MyDefaultsSection } from "./settings/MyDefaultsSection";
import { readPrompt, withPromptsRead } from "./settings/prompts";
import { flowReads } from "./settings/flowReads";
import { QuitSection } from "./settings/QuitSection";
import { SearchResults } from "./settings/SearchResults";
import { useSettingsDraft } from "./settings/useSettingsDraft";
import { ApplyBar } from "./ui/ApplyBar";
import { Button } from "./ui/Button";
import { ConfirmDialog } from "./ui/ConfirmDialog";
import { Dialog, type CloseReason } from "./ui/Dialog";
import { SectionNav } from "./ui/SectionNav";

export type SettingsDialogProps = {
  open: boolean;
  /**
   * Where it opens: a setup card's Edit names Repositories, the card's repository and its Setup tab;
   * null opens on the section that needs the user, as the Settings button does.
   */
  at?: SetupTarget | null;
  onClose(): void;
  /** The Settings button, which takes the focus back on close. */
  returnFocus: RefObject<HTMLElement | null>;
  /** What the sections and the rail read, built by `settingsViewOf` from App's snapshot. */
  view: SettingsView;
  /** The view of the store's newest snapshot, for a step that reads it after an await (plan Task 5). */
  readView(): SettingsView;
  send: Send;
  /** The HUD's clock: docs are stamped by it, a pairing code's countdown reads it. */
  clock: Clock;
  /** The desktop's shell; null in a remote tab, whose Quit section is Sign out. */
  shell: ShellApi | null;
  /** Pair's request and code, held by App so a code outlives the Remote HUD section and the dialog. */
  pairing: PairingState;
  /** Hosts' Add SSH machine, held by App so a typed alias and a test in flight outlive a switch of section. */
  sshAdd: SshAddStep;
  /** The WSL distros the Hosts section may add. */
  candidates: readonly HostCandidate[];
  /** Quit's Restart the engine, held by App so its wait outlives a switch of section and the dialog. */
  restart: EngineRestart;
  /** A remote tab's sign-out (its Sign out section); null on the desktop. */
  onForget: (() => void) | null;
  /** Shows a failed write in the banner, or clears it with null. */
  onNotice(text: string | null): void;
  /** An Apply went through: the HUD says so. */
  onSent(): void;
};

const NO_ROWS: readonly SectionRow[] = [];
const NO_CHANGES: readonly Change[] = [];
const NO_SHOWN: readonly ShownSetting[] = [];
const NO_SETTINGS: readonly Setting[] = [];

/** What the dialog shows beside the rail: a section, Changed from default, or on the phone the list (null). */
type Shown = SectionId | "changed" | null;

/**
 * Where the focus goes once the next screen shows: on the phone its heading, or the row Back came
 * from; a setting's row a Changed or Search link opened; the search field once its results go. A
 * press on the Apply bar that took its own button away moves it on, never to the page: Discard and
 * Dismiss to what shows (`section`), Apply to Undo and Undo to Dismiss (`bar`, its `prefer`red
 * button, else the bar's heading, else what shows).
 */
type FocusNext =
  | { to: "heading" }
  | { to: "row"; section: Exclude<Shown, null> }
  | { to: "setting"; key: SettingKey }
  | { to: "search" }
  | { to: "section" }
  | { to: "bar"; prefer: "undo-settings" | "dismiss-settings-bar" };

/**
 * Settings (spec §4): a rail of seven sections and one section at a time. At the wide breakpoint the
 * rail (`SectionNav`) sits beside the section, which opens on the one that needs the user, else
 * Limits; below it the rail is the first screen, as a list, and a row opens its section as a
 * second screen with Back, its heading focused. Escape on that screen goes back to the list, and on
 * the list it closes. A section's settings are staged (`useSettingsDraft`); the Apply bar under the
 * main sends them, and closing with staged changes asks first ("Discard 2 changes?"), Escape too
 * once it would close the dialog. A close the user confirmed lets an Apply that waits go (Ruling
 * SP-10); one the browser forced keeps the draft for the next open (Ruling SP-11).
 *
 * Changed from default and Search (spec §6, S10) list settings as links: a press opens the
 * setting's section (a repository's rule on its tab) with its row focused. Typing in the rail's
 * search shows the results in place of the section, which stays chosen, so clearing the field shows
 * it again; on the phone the results are a screen with Back under the same field, which keeps the
 * focus while the user types. Escape or Back with results clears the search first.
 */
export function SettingsDialog({ open, at = null, onClose, returnFocus, view, readView, send, clock, shell, pairing, sshAdd, candidates, restart, onForget, onNotice, onSent }: SettingsDialogProps) {
  const wide = useWide();
  const drafts = useSettingsDraft({ open, view, readView, send, now: clock.now });
  const { draft } = drafts;
  // What the rail and the sections read, derived only while Settings shows: closed, the draft stays
  // in state (a forced close keeps it) and nothing is derived on each HUD render.
  const rows = open ? sectionRows(view, draft) : NO_ROWS;
  const staged = open ? changesOf(view, draft) : NO_CHANGES;
  const shown = open ? shownSettings(settingsOf(view), draft, staged) : NO_SHOWN;
  const changed = open ? changedFromDefault(view, draft) : NO_SETTINGS;
  const [asking, setAsking] = useState(false);
  // An Apply that waits can empty the draft under the close question: nothing is left to discard,
  // so the question goes and Settings stays open with the applied bar.
  if (asking && draft.size === 0) {
    setAsking(false);
  }
  const closeRef = useRef<HTMLButtonElement>(null);
  const [showing, setShowing] = useState<Shown>(null);
  const [query, setQuery] = useState("");
  // Repositories' tab, held here so it outlives the section while results stand in for it: the one
  // picked, or the one a link to its rule named; the first when null.
  const [repo, setRepo] = useState<string | null>(null);
  // The repository's page (Setup or Models), held here too: a setup card's Edit and a link to a setting open theirs.
  const [repoPage, setRepoPage] = useState<RepoPage>("setup");
  // The Flows tab's flow and step, held here too: a link to a flow value and the Models tab's "Set in Rate and ask" open theirs.
  const [flow, setFlow] = useState<FlowId | null>(null);
  const [flowStep, setFlowStep] = useState<StepKey | null>(null);
  // The setting whose row a link just opened, marked until a press, a key or LANDED_MS.
  const [landed, setLanded] = useState<SettingKey | null>(null);
  // Results replace the section only for a query with a word: blanks alone show the section.
  const searching = queryWords(query).length > 0;
  // A section shows its second step (Hosts' Add SSH machine): its own Back stands in for the section's, and Escape
  // leaves it first, keeping what it holds.
  const step = showing === "hosts" && stepShows("hosts", sshAdd.open, view.role) ? sshAdd : null;
  const [wasOpen, setWasOpen] = useState(false);
  const [wasWide, setWasWide] = useState(wide);
  // What shows is decided at these two moments only, so a section that turns red later moves nothing:
  // each open starts on the section that needs the user, or on the phone's list, with the search empty;
  // a window that grows past the breakpoint from the list shows that section beside the rail.
  if (open !== wasOpen || wide !== wasWide) {
    setWasOpen(open);
    setWasWide(wide);
    if (open && !wasOpen) {
      // A setup card's Edit opens on its repository's tab, on the phone too. A draft a close nobody confirmed kept
      // (Ruling SP-11) opens on its section, on the phone too, not on the list.
      setShowing(at !== null ? at.section : wide || draft.size > 0 ? firstSection(rows) : null);
      setQuery("");
      setRepo(at?.repo ?? null);
      setRepoPage(at?.tab ?? "setup");
      setFlow(null);
      setFlowStep(null);
      setLanded(null);
    } else if (open && wide && showing === null) {
      setShowing(firstSection(rows));
    }
  }
  const { dismiss: dismissPairing } = pairing;
  // Settings closed: a pairing code it showed goes (the engine keeps it until it expires or is
  // replaced).
  useEffect(() => {
    if (!open) {
      dismissPairing();
    }
  }, [open, dismissPairing]);
  const label = searching
    ? "Search"
    : showing === null
      ? null
      : showing === "changed"
        ? "Changed from default"
        : (rows.find((row) => row.id === showing)?.label ?? null);

  const focusNext = useRef<FocusNext | null>(null);
  const headingRef = useRef<HTMLHeadingElement>(null);
  const mainRef = useRef<HTMLElement>(null);
  // An Apply or Undo ended: one more render, so the focus moves once the bar shows its result.
  const [, settled] = useReducer((count: number) => count + 1, 0);
  // The focus moves, once the screen or the bar they go to has rendered.
  useEffect(() => {
    const next = focusNext.current;
    if (next === null) {
      return;
    }
    focusNext.current = null;
    const dialog = mainRef.current?.closest("dialog");
    /** What shows: on the phone the screen's heading in the head bar (the dialog's title on the list); at the wide breakpoint the section's own heading. */
    const shown = () =>
      (wide ? mainRef.current?.querySelector<HTMLElement>("[data-part=section-head] h3") : headingRef.current) ??
      document.getElementById(dialog?.getAttribute("aria-labelledby") ?? "");
    if (next.to === "heading") {
      headingRef.current?.focus();
    } else if (next.to === "row") {
      mainRef.current?.querySelector<HTMLElement>(`[data-action="open-section"][data-section="${next.section}"]`)?.focus();
    } else if (next.to === "setting") {
      document.getElementById(settingElementId(next.key))?.focus();
    } else if (next.to === "search") {
      dialog?.querySelector<HTMLElement>("[data-part=settings-search]")?.focus();
    } else if (!dialog?.open || (document.activeElement !== null && document.activeElement !== document.body)) {
      // The bar's press: only a focus its gone button lost moves on; Settings closed, or the user went on elsewhere, keep theirs.
      return;
    } else if (next.to === "section") {
      shown()?.focus();
    } else {
      const bar = dialog.querySelector<HTMLElement>("[data-part=apply-bar]");
      (bar === null ? shown() : (bar.querySelector<HTMLElement>(`[data-action=${next.prefer}]`) ?? bar.querySelector<HTMLElement>("[data-part=heading]")))?.focus();
    }
  });

  // A landed row's mark goes after LANDED_MS, or at the next press or key, whichever comes first.
  useEffect(() => {
    if (landed === null) {
      return;
    }
    const clear = () => setLanded(null);
    const timer = window.setTimeout(clear, LANDED_MS);
    document.addEventListener("pointerdown", clear);
    document.addEventListener("keydown", clear);
    return () => {
      window.clearTimeout(timer);
      document.removeEventListener("pointerdown", clear);
      document.removeEventListener("keydown", clear);
    };
  }, [landed]);

  function show(next: Exclude<Shown, null>) {
    // The main is the one scroller: a new section shows from its top, not where the last one was.
    mainRef.current?.scrollTo({ top: 0 });
    setQuery("");
    setRepo(null);
    setRepoPage("setup");
    setFlow(null);
    setFlowStep(null);
    setLanded(null);
    setShowing(next);
    if (!wide) {
      focusNext.current = { to: "heading" };
    }
  }

  /** A Changed or Search link: the setting's section, on its repository's tab, with its row focused. */
  function openSetting(key: SettingKey) {
    const setting = shown.find((each) => each.setting.key === key)?.setting;
    if (setting === undefined) {
      return;
    }
    mainRef.current?.scrollTo({ top: 0 });
    setQuery("");
    setRepo(layeredRepoOf(key));
    // A repository's setting opens on its page: a Setup row on Setup (the mode and the allow list on Permissions), the
    // five rules on Setup, a model's on Models.
    const rule = repoKeyOf(key)?.rule;
    const setupRow = setupKeyOf(key)?.row;
    const flowValue = flowKeyOf(key);
    const flowList = flowListKeyOf(key);
    setRepoPage(flowValue !== null || flowList !== null ? "flows" : setupRow !== undefined ? pageOfSetupRow(setupRow) : rule !== undefined ? repoPageOf(rule) : "setup");
    // A flow value opens its flow and its step's panel (step 2's keys name every flow: Feature's shows it); a flow's own
    // steps open that flow.
    setFlow(flowList?.list === "own" ? flowList.flow : flowValue === null ? null : flowValue.flow === SHARED ? "feature" : flowValue.flow);
    setFlowStep(flowValue?.step ?? null);
    setLanded(key);
    setShowing(setting.section);
    focusNext.current = { to: "setting", key };
  }

  /** The results go: what was shown before shows again, and the focus goes back to the field. */
  function clearSearch() {
    setQuery("");
    focusNext.current = { to: "search" };
  }

  function back() {
    if (searching) {
      clearSearch();
      return;
    }
    if (showing !== null) {
      focusNext.current = { to: "row", section: showing };
    }
    setShowing(null);
  }

  /** A close the user confirmed (Discard, or Close with nothing staged): the draft and any bar go with it, and an Apply that waits is let go. */
  function close() {
    drafts.discard();
    onClose();
  }

  /**
   * The dialog closed by itself. Asked (an Escape it let through, so nothing was staged): as Close.
   * Forced, a close the page could not refuse (Android's second system Back): nobody confirmed a
   * Discard, so the draft stays for the next open, its bar too, and an Apply that waits runs to its
   * end; the question and the Undo go (Ruling SP-11).
   */
  function closedBy(reason: CloseReason) {
    if (reason === "asked") {
      close();
      return;
    }
    setAsking(false);
    drafts.keep();
    onClose();
  }

  /** Close: with staged changes it asks first. */
  function requestClose() {
    if (drafts.latest().size > 0) {
      setAsking(true);
    } else {
      close();
    }
  }

  /** Escape: results clear first; on the phone a section goes back to the list; then staged changes ask; else the dialog closes. */
  function cancel(): boolean {
    if (searching) {
      clearSearch();
      return false;
    }
    if (step !== null) {
      step.hide();
      return false;
    }
    if (!wide && showing !== null) {
      back();
      return false;
    }
    if (drafts.latest().size > 0) {
      setAsking(true);
      return false;
    }
    return true;
  }

  /** Stages `value` for the setting of `key`. */
  function onStage(key: SettingKey, value: SettingValue) {
    const setting = shown.find((each) => each.setting.key === key)?.setting;
    if (setting !== undefined) {
      drafts.stage(setting, value);
    }
  }

  async function apply() {
    const sent = await drafts.apply();
    focusNext.current = { to: "bar", prefer: "undo-settings" };
    settled();
    if (sent) {
      onSent();
    }
  }

  async function undo() {
    await drafts.undo();
    focusNext.current = { to: "bar", prefer: "dismiss-settings-bar" };
    settled();
  }

  /** Discard or Dismiss: the bar and the pressed button go; the focus goes to what shows. A press that ended nothing leaves no focus move pending. */
  function endBar(end: () => boolean) {
    if (end()) {
      focusNext.current = { to: "section" };
    }
  }

  // The phone's head bar on a screen past the list: a section's step (its Back keeps what it holds), else the section or the results.
  const backBar: { heading: string; action: string } | null = wide
    ? null
    : step !== null
      ? showing === "hosts"
        ? { heading: "Add SSH machine", action: "back-to-hosts" }
        : { heading: "Pair a device", action: "back-to-remote" }
      : label === null
        ? null
        : // The head bar is narrow: Changed from default reads "Changed", as its entry beside the search does.
          { heading: showing === "changed" && !searching ? "Changed" : label, action: "back-to-sections" };

  // The rail and the phone's list share the search and Changed; on the phone's results screen the list keeps its
  // field and Changed, and its rows give way to the results.
  const searchField = { value: query, onChange: setQuery };
  const openChanged = () => show("changed");
  const railNav = (
    <SectionNav
      look="rail"
      rows={rows}
      current={!searching && showing !== "changed" ? showing : null}
      onOpen={show}
      search={searchField}
      changed={{ count: changed.length, current: !searching && showing === "changed", onOpen: openChanged }}
    />
  );
  const listNav = (
    <SectionNav look="list" rows={searching ? [] : rows} current={null} onOpen={show} search={searchField} changed={{ count: changed.length, current: false, onOpen: openChanged }} />
  );

  const changedKeys = new Set(changed.map((setting) => setting.key));
  const found = searching ? search(view, query) : null;
  const foundKeys = new Set(found?.settings.map((setting) => setting.key));
  const pane =
    found !== null ? (
      <SearchResults
        query={query}
        settings={shown.filter(({ setting }) => foundKeys.has(setting.key))}
        sections={rows.filter((row) => found.sections.includes(row.id))}
        onOpen={openSetting}
        onOpenSection={show}
      />
    ) : showing === "changed" ? (
      <ChangedSection settings={shown.filter(({ setting }) => changedKeys.has(setting.key))} onOpen={openSetting} onUseDefault={(key) => onStage(key, null)} />
    ) : showing === null ? null : (
      <SectionBody
        section={showing}
        view={view}
        staged={staged.length}
        settings={shown.filter(({ setting }) => setting.section === showing)}
        repo={repo}
        onChooseRepo={(next) => {
          setRepo(next);
          setFlow(null);
          setFlowStep(null);
        }}
        flow={flow}
        onFlow={setFlow}
        step={flowStep}
        onStep={setFlowStep}
        repoPage={repoPage}
        onRepoPage={setRepoPage}
        onStage={onStage}
        onFlowGone={(repo, gone) => drafts.drop((key) => namesFlow(key, repo, gone))}
        send={send}
        clock={clock}
        shell={shell}
        pairing={pairing}
        sshAdd={sshAdd}
        candidates={candidates}
        restart={restart}
        onForget={onForget}
        onNotice={onNotice}
      />
    );

  return (
    <Dialog open={open} onClose={closedBy} onCancel={cancel} returnFocus={returnFocus} size="page" data-part="settings-dialog">
      <Dialog.Head>
        {/* On the phone a screen's Back and name take the head bar, fixed over what scrolls; the title stays, unseen, naming the dialog. */}
        <Dialog.Title look={backBar === null ? "shown" : "hidden"}>Settings</Dialog.Title>
        {backBar === null ? null : <Dialog.Back heading={backBar.heading} headingRef={headingRef} data-action={backBar.action} onClick={step === null ? back : step.hide} />}
        <Button ref={closeRef} data-action="close-dialog" data-dialog="settings-dialog" onClick={requestClose}>
          Close
        </Button>
      </Dialog.Head>
      {/* SectionNav is the landmark; the rail's column is layout only. */}
      {open && wide ? <Dialog.Nav role="none">{railNav}</Dialog.Nav> : null}
      <Dialog.Main ref={mainRef}>
        {/* Three places in a fixed order, so the phone's list (its search field) stays the same element under its results' Back. */}
        {open ? (
          <div className="flex flex-col gap-4">
            {!wide && (searching || showing === null) ? listNav : null}
            <LandedSetting value={landed}>{pane}</LandedSetting>
          </div>
        ) : null}
      </Dialog.Main>
      {open && drafts.mode !== null ? (
        <Dialog.Foot>
          <ApplyBar
            mode={drafts.mode}
            heading={drafts.heading}
            changes={drafts.changes}
            notes={drafts.notes}
            busy={drafts.busy}
            undoable={drafts.undoable}
            onApply={() => void apply()}
            onDiscard={() =>
              endBar(() => {
                drafts.discard();
                return true;
              })
            }
            onUndo={() => void undo()}
            onDismiss={drafts.dismissable ? () => endBar(drafts.dismiss) : null}
          />
        </Dialog.Foot>
      ) : null}
      <ConfirmDialog
        open={asking}
        title={`Discard ${counted(staged.length)}?`}
        confirmLabel="Discard"
        tone="danger"
        cancelLabel="Keep editing"
        onConfirm={() => {
          setAsking(false);
          close();
        }}
        onCancel={() => setAsking(false)}
        returnFocus={closeRef}
        data-part="discard-changes-dialog"
      />
    </Dialog>
  );
}

type SectionBodyProps = Pick<SettingsDialogProps, "view" | "send" | "clock" | "shell" | "pairing" | "sshAdd" | "candidates" | "restart" | "onForget" | "onNotice"> & {
  /** The Flows tab's flow and step, the dialog's. */
  flow: FlowId | null;
  onFlow(flow: FlowId): void;
  step: StepKey | null;
  onStep(step: StepKey | null): void;
  section: SectionId;
  /** How many changes wait in the draft, over every section: Quit asks before it loses them. */
  staged: number;
  /** The section's own settings, as their rows show them. */
  settings: readonly ShownSetting[];
  /** Repositories' tab, the dialog's; the first when null. */
  repo: string | null;
  onChooseRepo(repo: string): void;
  /** The repository's page, the dialog's. */
  repoPage: RepoPage;
  onRepoPage(page: RepoPage): void;
  onStage(key: SettingKey, value: SettingValue): void;
  /** A user flow went (Delete flow): its staged values leave the draft (Task 14's carry). */
  onFlowGone(repo: string, flow: FlowId): void;
};

/** One section: a staged section takes its settings and `onStage`, the others the props they have always taken. */
function SectionBody({ section, view, settings, staged, repo, onChooseRepo, flow, onFlow, step, onStep, repoPage, onRepoPage, onStage, onFlowGone, send, clock, shell, pairing, sshAdd, candidates, restart, onForget, onNotice }: SectionBodyProps) {
  switch (section) {
    case "myDefaults":
      return <MyDefaultsSection view={view} settings={settings} onStage={onStage} readPrompt={(request) => readPrompt(send, request)} />;
    case "limits":
      return (
        <LimitsSection
          view={view}
          settings={settings}
          onStage={onStage}
          now={clock.now()}
          onCloneAgain={view.role === "remote" ? null : (name, host) => void sendWithNotice(send, { type: "repo.clone", req: `clone-${name}-${host}-${clock.now()}`, repo: name, host }, "Try again", onNotice)}
        />
      );
    case "repositories":
      return (
        <RepositoriesSection
          settings={settings}
          classes={view.classes}
          repos={view.repos}
          onStage={onStage}
          chosen={repo}
          onChoose={onChooseRepo}
          page={repoPage}
          onPage={onRepoPage}
          proposed={new Set(Object.entries(view.repoEntries).flatMap(([name, entry]) => (entry?.state === "proposed" ? [name] : [])))}
          clones={unconnectedClones(view.hosts, view.repos)}
          // Set up acts at once (spec §5): an empty repoSetup doc connects the repository; Jarvis reads its Setup.
          onConnect={(name) => {
            onChooseRepo(name);
            void sendDoc(send, inboxRepoSetup(name, EMPTY_SETUP, clock.now()), "Set up", onNotice);
          }}
          // Try again acts at once (D11): the engine clones the repository on that machine again.
          onCloneAgain={(name, host) => void sendWithNotice(send, { type: "repo.clone", req: `clone-${name}-${host}-${clock.now()}`, repo: name, host }, "Try again", onNotice)}
          view={view}
          flow={flow}
          onFlow={onFlow}
          step={step}
          onStep={onStep}
          onNewFlow={(name, from, flowName) => void newFlow(send, view, name, from, flowName, clock.now(), onNotice).then((id) => id !== null && onFlow(id))}
          onDeleteFlow={(name, gone) =>
            void deleteFlow(send, view, name, gone, clock.now(), onNotice).then((done) => {
              if (done) {
                onFlowGone(name, gone.id);
                onFlow("feature");
              }
            })
          }
          readPrompt={(request) => readPrompt(send, request)}
          readFlows={(name) => flowReads(send, name)}
        />
      );
    case "hosts":
      return (
        <MachinesSection
          hosts={view.hosts}
          candidates={candidates}
          send={send}
          shell={shell}
          role={view.role}
          onNotice={onNotice}
          sshAdd={sshAdd}
          // Board 3.13's resource panel: what the sweep found, the Items it names, the model calls that wait.
          resources={{ resources: view.resources, items: view.items, callHolds: view.callHolds, now: clock.now() }}
        />
      );
    case "remote":
      return view.gateway === null ? (
        <Dialog.Section look="page" title="Remote HUD" lead={sectionLead("remote")} help={sectionHelp("remote")}>
          <Dialog.Note>The engine has not said yet.</Dialog.Note>
        </Dialog.Section>
      ) : (
        <GatewaySection gateway={view.gateway} settings={settings} onStage={onStage} send={send} clock={clock} role={view.role} pairing={pairing} onNotice={onNotice} />
      );
    case "about":
      return <AboutSection view={view} clock={clock} shell={shell} />;
    case "quit":
      return <QuitSection role={view.role} shell={shell} restart={restart} staged={staged} onForget={onForget} onNotice={onNotice} />;
  }
}

/**
 * Delete flow (Ruling R5): an action, sent at once after its confirm (spec §5): `repo`'s whole layer without the user flow
 * `flow`, in its `deleted`, the full prompts of the other flows read back first (R4). Resolves whether it went (the
 * banner says why not; the engine refuses a flow a label rule names, D3).
 */
async function deleteFlow(send: Send, view: SettingsView, repo: string, flow: FlowView, now: number, onNotice: (text: string | null) => void): Promise<boolean> {
  const layer = layerWithoutFlow(view, repo, flow.id);
  const fills = promptFills(scopeFlows(view, repo), repo, layer).filter((fill) => fill.request.flow !== flow.id);
  const read = await withPromptsRead(send, inboxFlows(repo, layer, now), fills, () => {
    promptReads += 1;
    return `delete-flow-prompt-${promptReads}`;
  });
  if (!read.ok) {
    onNotice(`Delete flow not sent: ${read.why}`);
    return false;
  }
  const outcome = await writeDoc(send, read.doc);
  onNotice(outcome.ok ? null : `Delete flow not sent: ${outcome.why}`);
  return outcome.ok;
}

/** Each `prompt.get` a new flow's doc reads back, numbered. */
let promptReads = 0;

/**
 * + New flow (D24): an action, sent at once (spec §5): `repo`'s whole layer with a copy of `from` named `name`, the full
 * prompts the layer holds read back first. Resolves the new flow's id, or null when it did not go (the banner says why).
 */
async function newFlow(send: Send, view: SettingsView, repo: string, from: FlowView, name: string, now: number, onNotice: (text: string | null) => void): Promise<FlowId | null> {
  const { layer, id, copies } = layerWithNewFlow(view, repo, from, name);
  // The layer's own prompts, then the source flow's into the copy (D24): a copy is whole.
  const read = await withPromptsRead(send, inboxFlows(repo, layer, now), [...promptFills(scopeFlows(view, repo), repo, layer), ...copies], () => {
    promptReads += 1;
    return `new-flow-prompt-${promptReads}`;
  });
  if (!read.ok) {
    onNotice(`New flow not sent: ${read.why}`);
    return null;
  }
  const outcome = await writeDoc(send, read.doc);
  onNotice(outcome.ok ? null : `New flow not sent: ${outcome.why}`);
  return outcome.ok ? id : null;
}
