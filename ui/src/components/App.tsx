import { useCallback, useEffect, useId, useMemo, useRef, useState, useSyncExternalStore } from "react";
import type { AudioPlayer } from "../audio/player";
import { PendingFilesContext, useClosedQuestionsLetGo, usePendingFiles, useStrayFileGuard } from "../hooks/useAttach";
import type { Assets } from "../model/attachments";
import { useDrafts } from "../hooks/useDrafts";
import { useEngineRestart } from "../hooks/useEngineRestart";
import { useNotificationClicks } from "../hooks/useNotifications";
import { usePairing } from "../hooks/usePairing";
import { useSshAdd } from "../hooks/useSshAdd";
import { useQuestionMemory } from "../hooks/useQuestionMemory";
import { useSendLock } from "../hooks/useSendLock";
import { usePause } from "../hooks/usePause";
import { useAway } from "../hooks/useAway";
import { useBatchChange } from "../hooks/useBatchChange";
import { flowChoices, flowPickedByUser, itemFlow, itemFlowName } from "../model/flowChoice";
import { batchEntries, refusedBatch, type BatchOpened } from "../model/batchMenu";
import { reportView, type ReportView } from "../model/batchReport";
import { AWAY, awayChips, awayItems, awaySummary, hasNews, underAway } from "../model/nextDay";
import { sendCommand, sendWithNotice } from "./send";
import { agentNameOf, canMessage } from "../model/messages";
import { ALL, batchNameFor, reviewsBatch, shownChip, type ChipValue } from "../model/batches";
import { ratingLine, startRowHost } from "../model/ratingLine";
import { fromStore } from "../model/fromStore";
import { commandNote } from "../model/commands";
import { flowPlanOf, planFirstOf, type Flows } from "../model/planFirst";
import { plannedFirst } from "../model/startCard";
import type { Repos } from "../model/setups";
import { permissionsEditTarget, setupEditTarget, type SetupTarget } from "../model/setupCard";
import { needsYouRows, openAsks, questionLists, questionsFor } from "../model/questionColumn";
import { focusOf, focusQueue, queueItems, onlyOnTheDesk, questionsUnderChip } from "../model/questionQueue";
import { repoAndNumber } from "../model/items";
import { requestCellId, shownRequests } from "../model/request";
import { groupsUnderChip, isWritable, lineUnderChip, toViewModel } from "../model/hud";
import { spokenLine } from "../model/spoken";
import { boardErrorText, pausedText, questionAlertText, shownBanner } from "../model/banner";
import { liveNotice } from "../model/machines";
import { failedClonesOf } from "../model/ties";
import { openChanges } from "../model/remoteChanges";
import { hudStateOf, phoneMayLine, roleOf, type Role } from "../model/role";
import { clonesOnOf, firstLaunchOf, mayContinueOf } from "../model/firstLaunch";
import { settingsViewOf, type SettingsView } from "../model/settings/view";
import { agentsAtWork, boardErrorOf, isPaused } from "../model/workspace";
import { reviewsBatchOpen } from "../model/sources";
import { desk, openCardsOn, type DeskRow } from "../model/desk";
import type { BatchId } from "../protocol/generated/BatchId";
import { laneCardBatch, lanePressRefused } from "../model/laneCard";
import type { StoredQuestion } from "../model/types";
import type { HostCandidate } from "../protocol/generated/HostCandidate";
import type { ItemId } from "../protocol/generated/ItemId";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { Workspace } from "../protocol/generated/Workspace";
import type { HostView } from "../protocol/generated/HostView";
import type { QuestionId } from "../protocol/generated/QuestionId";
import type { SnapshotFrame } from "../protocol/generated/SnapshotFrame";
import type { QuestionAlert } from "../store/alert";
import type { Clock } from "../store/clock";
import type { MotionStore } from "../store/motion";
import { readStored, writeStored } from "../store/stored";
import type { HudStore, StoreView } from "../store/store";
import type { ShellApi } from "../transport/shell";
import { AddWork } from "./AddWork";
import { BatchMenu } from "./BatchMenu";
import { Batches, batchPartId } from "./Batches";
import { NextDayStrip } from "./NextDayStrip";
import { BatchChips } from "./BatchChips";
import { Attach, ATTACH_HELP_ID } from "./Attach";
import { Elsewhere } from "./Elsewhere";
import { EngineStatus } from "./EngineStatus";
import { FirstLaunch, SetUpOnTheDesktop } from "./FirstLaunch";
import { Header } from "./Header";
import { Desk } from "./Desk";
import { Hive } from "./Hive";
import { ItemPanel } from "./ItemPanel";
import { MessageComposer } from "./MessageComposer";
import { NextMove } from "./NextMove";
import { OpenCardsOn } from "./OpenCardsOn";
import { PairCards } from "./PairCard";
import { RemoteChangeBanner } from "./RemoteChangeBanner";
import { QuestionCard } from "./QuestionCard";
import { copyText } from "./clipboard";
import { QuestionRow } from "./QuestionRow";
import { Reactor } from "./Reactor";
import { RequestPanel } from "./RequestPanel";
import { NewBatch } from "./NewBatch";
import { SettingsDialog } from "./SettingsDialog";
import { Banner } from "./ui/Banner";
import { Button } from "./ui/Button";
import { Label } from "./ui/Label";
import { ScrollArea } from "./ui/ScrollArea";
import { Stack } from "./ui/Stack";
import { NARROW_ONLY, WIDE_ONLY, WIDE_QUERY } from "./ui/shown";
import { NeedsYouList } from "./ui/NeedsYouList";

export type AppProps = {
  store: HudStore;
  clock: Clock;
  motion: MotionStore;
  player: AudioPlayer;
  /** The desktop's shell; null in a remote tab (Ruling RB-11). */
  shell: ShellApi | null;
  /** A remote tab's count of new Questions (`startHud`); null on the desktop, which notifies. */
  alert: QuestionAlert | null;
  /** The asset store: uploads, deletes and reads back the attachments. */
  assets: Assets;
  /** A remote tab's sign-out: forgets its token and shows the pair screen; null on the desktop. */
  onForget: (() => void) | null;
};

/** The desktop has no alert: nothing to subscribe to, and no new Question to count. */
const NO_ALERT_SUBSCRIBE = () => () => {};
const NO_NEW_QUESTIONS = () => 0;

/** The App: the HUD over the store's current view, in every engine state. */
export function App(props: AppProps) {
  const view = useSyncExternalStore(props.store.subscribe, props.store.getSnapshot);
  return <Hud view={view} {...props} />;
}

/** The hosts and their candidates before the first snapshot: one array each, so props keep their identity. */
const NO_HOSTS: readonly HostView[] = [];
const NO_CANDIDATES: readonly HostCandidate[] = [];
/** A snapshot with no ssh config alias to offer (or a remote device's, which leaves them out). */
const NO_ALIASES: readonly string[] = [];
/** A snapshot with no connected repository yet. */
const NO_REPOS: Repos = [];
const NO_FLOWS: Flows = {};
const NO_BATCHES: Workspace["batches"] = {};
const NO_INBOX: readonly InboxEntry[] = [];

/** What the HUD reads of one snapshot for its view model and for Settings: `fromStore`'s read, computed once per snapshot. */
function readSnapshot(snapshot: SnapshotFrame | null) {
  return fromStore(snapshot?.state, snapshot?.inbox ?? [], snapshot?.itemViews);
}

/** Settings' view of one snapshot, from the HUD's read of it (`readSnapshot`). */
function settingsOf(snapshot: SnapshotFrame | null, read: ReturnType<typeof readSnapshot>, role: Role): SettingsView {
  return settingsViewOf({ snapshot, stored: read, role });
}

/** Where the message composer's open state is kept across reloads. */
export const MESSAGE_OPEN_KEY = "jarvisHud.messageOpen";

/** Where the selected Item's id is kept across reloads. */
export const SELECTED_KEY = "jarvisHud.selected";

/**
 * The open card of Question `id` in the column, if it shows: a card the column holds itself (not a
 * closed row's copy) with a control that names the Question (`data-question`, as every card's answer
 * controls do).
 */
function openCard(id: QuestionId): HTMLElement | null {
  return document.querySelector(`[data-part="question"] > article [data-question="${CSS.escape(id)}"]`)?.closest("article") ?? null;
}

/** Brings `card` into view after the frame's other scrolls (a selection's own). */
function showLast(card: HTMLElement): void {
  requestAnimationFrame(() => card.scrollIntoView({ block: "nearest" }));
}

/** The HUD over one store view: header, banners, and the hive, reactor and question columns. */
function Hud({ view, store, clock, motion, player, shell, alert, assets, onForget }: AppProps & { view: StoreView }) {
  const { snapshot, engine } = view;
  const role = roleOf(shell !== null);
  const [selectedId, setSelectedId] = useState(() => readStored(SELECTED_KEY));
  const [wantedBatch, setWantedBatch] = useState<ChipValue>(ALL);
  // The Items the next-day strip's Show filtered the hive to (the away chip, D8); null: no away chip.
  const [awayIds, setAwayIds] = useState<ItemId[] | null>(null);
  // The focus queue's cards the user put at its end (issue #13), in the order skipped; this page's only.
  const [skipped, setSkipped] = useState<QuestionId[]>([]);
  const chooseChip = useCallback((value: ChipValue) => {
    setWantedBatch(value);
    if (value !== AWAY) {
      setAwayIds(null);
    }
  }, []);
  // The away clock (D8, board 7.1): the start of a break of an hour or more, until Show or ✕.
  const away = useAway(clock, view.snapshotAt, shell);
  const [notice, setNotice] = useState<string | null>(null);
  // Issue #35: a batch's menu, opened from the cog on its chip over the hive, or its report in the right column.
  const [batchOpened, setBatchOpened] = useState<BatchOpened>(null);
  const batchParts = useId();
  const toggleBatchMenu = useCallback((batch: BatchId) => setBatchOpened((was) => (was?.batch === batch && was.part === "menu" ? null : { batch, part: "menu" })), []);
  const moving = useSyncExternalStore(motion.subscribe, motion.getSnapshot);
  const newQuestions = useSyncExternalStore(alert?.subscribe ?? NO_ALERT_SUBSCRIBE, alert?.getSnapshot ?? NO_NEW_QUESTIONS);
  // The hive's add tile and the header's + Add work: each opens the add dialog, which gives the focus back to its opener.
  const addRef = useRef<HTMLButtonElement>(null);
  const addWorkRef = useRef<HTMLButtonElement>(null);
  const addOpener = useRef<HTMLElement | null>(null);
  const newBatchRef = useRef<HTMLButtonElement>(null);
  const settingsRef = useRef<HTMLButtonElement>(null);
  // Which dialog shows; at most one, as each is modal.
  const [dialog, setDialog] = useState<"add" | "settings" | "new-batch" | null>(null);
  const closeDialog = useCallback(() => setDialog(null), []);
  // Where Settings opens: a setup card's Edit names its repository's Setup; the Settings button, nothing (its own first section).
  const [settingsAt, setSettingsAt] = useState<SetupTarget | null>(null);
  const openSettings = useCallback(() => {
    setSettingsAt(null);
    setDialog("settings");
  }, []);
  const openSetup = useCallback((repo: string, tab: SetupTarget["tab"] = "setup") => {
    setSettingsAt({ ...setupEditTarget(repo), tab });
    setDialog("settings");
  }, []);
  const openPermissions = useCallback((repo: string) => {
    setSettingsAt(permissionsEditTarget(repo));
    setDialog("settings");
  }, []);
  // The picked files of every scope, above the cards and the dialog.
  const pendingFiles = usePendingFiles(assets, setNotice, shell);
  useStrayFileGuard();
  const { dropError } = pendingFiles;
  const openAdd = useCallback(
    (opener: HTMLElement | null) => {
      // Each open starts without the last error; the banner keeps it.
      dropError("add");
      addOpener.current = opener;
      setDialog("add");
    },
    [dropError],
  );
  const openAddFromHive = useCallback(() => openAdd(addRef.current), [openAdd]);
  const openAddWork = useCallback(() => openAdd(addWorkRef.current), [openAdd]);
  const openNewBatch = useCallback(() => setDialog("new-batch"), []);
  // The request text, held above the dialog like the answers' drafts: it outlives a close, a
  // re-mount and an engine restart, and goes once the request is sent.
  const [requestDraft, setRequestDraft] = useState("");
  const drafts = useDrafts();
  const memory = useQuestionMemory();
  // The message composer: open or shut for every Item, a draft and a send lock per Item, all held
  // here, so they outlive the panel (another Item, an engine restart).
  // Shut unless the viewer left it open.
  const [messageOpen, setMessageOpen] = useState(() => readStored(MESSAGE_OPEN_KEY) === "true");
  const changeMessageOpen = useCallback((open: boolean) => {
    setMessageOpen(open);
    writeStored(MESSAGE_OPEN_KEY, String(open));
  }, []);
  const messageDrafts = useDrafts();
  const messaging = useSendLock();
  // The Questions whose reply is on its way: a card that leaves the
  // column for another Item and comes back stays locked, so it cannot write its reply twice.
  const answering = useSendLock();
  // The Items' Retry and Skip on their way: an Item panel that leaves for a request and comes back stays locked.
  const commanding = useSendLock();
  // Pause ⇄ Resume: one send lock for the header's button and the paused banner's Resume (D6).
  const pause = usePause({ send: store.send, now: clock.now, onNotice: setNotice });
  // The answered Question whose row takes the focus once it shows.
  const focusRow = useRef<QuestionId | null>(null);
  // The batch whose APPROVE n this page pressed, and when, until its confirm card claims the focus (`claimLaneFocus`) or
  // the engine refuses the press with a note.
  const lanePressed = useRef<{ batch: BatchId; at: number } | null>(null);
  useEffect(() => {
    const press = lanePressed.current;
    if (press !== null && lanePressRefused(snapshot?.inbox ?? NO_INBOX, press.batch, press.at)) {
      lanePressed.current = null;
    }
  });
  useEffect(() => {
    const id = focusRow.current;
    const toggle = id === null ? null : document.getElementById(`toggle-${id}`);
    if (toggle) {
      focusRow.current = null;
      toggle.focus();
    }
  });
  // The Question a notification's click opened (spec item 4), whose card comes into view once it
  // shows, and the selection the click made: the next selection change drops it, so a card that
  // never showed for that click does not pull the page to it much later.
  const showCard = useRef<{ question: QuestionId; selected: string | null } | null>(null);
  useEffect(() => {
    const wanted = showCard.current;
    if (wanted === null) {
      return;
    }
    if (wanted.selected !== selectedId) {
      showCard.current = null;
      return;
    }
    const card = openCard(wanted.question);
    if (card) {
      showCard.current = null;
      showLast(card);
    }
  });

  // The view model is built per snapshot, not per tick.
  const { inputs, model, requests, now, repos, flows, addWorkFacts, batchList, reports, refusal, reviewsOpen } = useMemo(() => {
    const read = readSnapshot(snapshot);
    const at = clock.now();
    const connected = snapshot?.repos ?? NO_REPOS;
    const storedItems = new Map(read.items.map((each) => [each.id, each]));
    const allBatches = read.workspace?.batches ?? NO_BATCHES;
    return {
      // The Batches list and each batch's report in the board's words (Ruling R19, board 6.3).
      batchList: batchEntries({ workspace: read.workspace, items: read.items, questions: Object.values(snapshot?.state?.questions ?? {}), batchViews: snapshot?.batchViews ?? {}, reports: snapshot?.reports ?? {}, inbox: snapshot?.inbox ?? NO_INBOX }),
      reports: Object.fromEntries(
        Object.entries(snapshot?.reports ?? {}).flatMap(([id, report]) => {
          const batch = allBatches[id];
          return report && batch ? [[id, reportView(report, batch, storedItems, snapshot?.classes ?? null)]] : [];
        }),
      ) as Partial<Record<BatchId, ReportView>>,
      refusal: refusedBatch(snapshot?.inbox ?? NO_INBOX),
      reviewsOpen: reviewsBatchOpen(allBatches, snapshot?.inbox ?? NO_INBOX),
      // What Add work reads the pasted links against: the connected repositories, the board's Items and their flows.
      addWorkFacts: { repos: connected.map(({ repo }) => repo), items: read.items, flows: snapshot?.flows ?? NO_FLOWS },
      inputs: read,
      model: toViewModel({ ...read, hosts: snapshot?.hosts ?? NO_HOSTS, itemViews: snapshot?.itemViews, batchViews: snapshot?.batchViews, engine, now: at }),
      requests: shownRequests(read.requests),
      now: at,
      repos: snapshot?.repos ?? NO_REPOS,
      flows: snapshot?.flows ?? NO_FLOWS,
    };
  }, [snapshot, engine, clock]);
  // Settings' view is built for an open dialog only: a shut one reads none of it, and a busy batch sends many snapshots a
  // minute. A shut dialog gets the view of no snapshot (built again only when the role changes); an open one follows each snapshot.
  const settingsSnapshot = dialog === "settings" ? snapshot : null;
  const settings = useMemo(() => settingsOf(settingsSnapshot, readSnapshot(settingsSnapshot), role), [settingsSnapshot, role]);
  useClosedQuestionsLetGo(pendingFiles, snapshot ? inputs.questions : null);
  // Settings' view of the store's newest snapshot, which may be newer than this render's.
  const readSettings = useCallback(() => {
    const newest = store.getSnapshot().snapshot;
    return settingsOf(newest, readSnapshot(newest), role);
  }, [store, role]);

  const select = useCallback((id: string) => {
    setSelectedId(id);
    writeStored(SELECTED_KEY, id);
  }, []);

  // On a phone the panel sits above the board and its cards: a tap on a cell or an Item name
  // brings the panel it opened into view, once it shows, and the focus with it (its focus home).
  const panelRef = useRef<HTMLDivElement>(null);
  const selectAndShow = useCallback(
    (id: string) => {
      select(id);
      if (!window.matchMedia(WIDE_QUERY).matches) {
        requestAnimationFrame(() => {
          const panel = panelRef.current;
          panel?.scrollIntoView({ block: "start" });
          panel?.querySelector<HTMLElement>("[data-focus-home]")?.focus({ preventScroll: true });
        });
      }
    },
    [select],
  );

  // A click on a Question's notification (spec item 4): its Item selected, then its card brought into view: at once
  // when it shows already, else once a render shows it (`showCard`). It does not bring the Item's panel up first: on a
  // phone the panel follows the queue (board 7.6, D17 U1 A), and the card is what the click asked for. A dialog that is
  // open stays open with what it holds (Review Focus 6): nothing here touches it, and the page behind a modal dialog
  // takes no focus.
  const openFromNotification = useCallback(
    ({ item, question }: { item: string | null; question: QuestionId }) => {
      const asked = inputs.questions.find((each) => each.id === question);
      const reviewsChip = reviewsBatch(inputs.workspace);
      if (asked !== undefined && reviewsChip !== null && onlyOnTheDesk(asked)) {
        chooseChip(reviewsChip);
      }
      if (item !== null) {
        select(item);
      }
      const card = openCard(question);
      if (card) {
        showLast(card);
      } else {
        showCard.current = { question, selected: item ?? selectedId };
      }
    },
    [select, selectedId, inputs, chooseChip],
  );
  useNotificationClicks(shell, snapshot ? inputs : null, openFromNotification);

  // Pair's code, held here for the same reason: it outlives the Remote HUD section and the dialog.
  const readGeneration = useCallback(() => store.getSnapshot().generation, [store]);
  const pairing = usePairing({ send: store.send, onNotice: setNotice, gateway: snapshot?.gateway ?? null, clock, readGeneration });
  // About's Restart the engine: its wait for the new engine outlives a switch of section and the dialog.
  const engineRestart = useEngineRestart({ shell, engine: engine.state, generation: view.generation, clock, onNotice: setNotice });
  // Hosts' Add SSH machine: its alias and a test in flight outlive a switch of section, not Settings' close.
  const sshAdd = useSshAdd({ send: store.send, onNotice: setNotice, active: dialog === "settings" });

  // The batch chip the hive shows (board 5.1): All again once its batch has no chip. After the strip's Show, the away
  // chip shows its Items until another chip is checked.
  const chips = useMemo(() => awayChips(model.chips, awayIds), [model.chips, awayIds]);
  const shownBatch = shownChip(chips, wantedBatch);
  // Memoised: a new array on each render would defeat `Hive`'s memo.
  const hiveHexes = useMemo(() => underAway(model.hexes, shownBatch, awayIds), [model.hexes, shownBatch, awayIds]);
  // What happened while the user was away (board 7.1): read once a snapshot is in; nothing new, no strip.
  const awayNews = away.since !== null && snapshot ? awaySummary(away.since, { items: inputs.items, cells: model.hexes, questions: inputs.questions }) : null;
  const { dismiss: dismissAway } = away;
  const noNews = awayNews !== null && !hasNews(awayNews);
  useEffect(() => {
    if (noNews) {
      dismissAway();
    }
  }, [noNews, dismissAway]);
  /** The strip's Show: the hive shows those Items under the away chip, and the strip goes. */
  function showAway() {
    if (awayNews !== null) {
      setAwayIds(awayItems(awayNews));
      setWantedBatch(AWAY);
    }
    dismissAway();
  }
  // A report's Retry: the Item panel's lock, so a Retry from either is one doc.
  const retrying = (item: ItemId) => commanding.has(`retry-${item}`) || model.pendingCommands.some((command) => command.type === "retry" && command.item === item);
  async function retry(item: ItemId) {
    const key = `retry-${item}`;
    if (!commanding.start(key)) {
      return;
    }
    try {
      await sendCommand(store.send, "retry", item, clock.now(), setNotice);
    } finally {
      commanding.finish(key);
    }
  }
  // The Review desk (boards R.3, R.4): under the Reviews chip the desk takes the hive's and the reactor's place, and
  // selects no cell: a row's press brings its card up.
  const reviews = reviewsBatch(inputs.workspace);
  const onDesk = reviews !== null && shownBatch === reviews;
  const selectedRequest = onDesk ? null : (requests.find((request) => requestCellId(request.id) === selectedId) ?? null);
  // Issue #13: the shown chip's cells only; with none, nothing from another batch is selected.
  const selected = selectedRequest || onDesk ? null : (hiveHexes.find((hex) => hex.id === selectedId) ?? hiveHexes[0] ?? null);
  const itemsById = new Map(inputs.items.map((item) => [item.id, item]));
  // A start card's batch, the model chip's words and bounds, the rows planned first (`startCardOf`).
  const batches = inputs.workspace?.batches ?? NO_BATCHES;
  const startFacts = {
    batches,
    classes: snapshot?.classes ?? null,
    inbox: snapshot?.inbox ?? NO_INBOX,
    plansFirst: plannedFirst(inputs.questions, itemsById, inputs.commands, flows),
  };
  const selectedItem = selected ? itemsById.get(selected.id) : undefined;
  // Issue #13: the chip filters the Questions as it filters the hive; the rating Questions wait in one focus queue,
  // dispatch order, and the column shows one of them (the selected Item's first, else the queue's head).
  const board = new Set(model.hexes.map((hex) => hex.id));
  const reviewItems = new Set(model.reviewCells.keys());
  const chipQuestions = questionsUnderChip(inputs.questions, { shown: shownBatch, cells: onDesk ? new Set() : new Set(hiveHexes.map((hex) => hex.id)), board, reviews, reviewItems });
  const queue = focusQueue(chipQuestions, inputs.items, skipped);
  const focus = focusOf(queue, onDesk ? (selectedId as ItemId | null) : (selected?.id ?? null));
  const queued = new Set(queue.filter((question) => question !== focus).map((question) => question.id));
  const columnQuestions = chipQuestions.filter((question) => !queued.has(question.id));
  // On the desk every card under the chip is a review item's, or of no Item: a taken-over review item keeps a hive cell, but
  // the desk selects none, so its cards show as every review item's do, and Needs you counts what the column shows.
  const columnItems = onDesk ? new Set([...board].filter((id) => !reviewItems.has(id))) : board;
  const { shown, elsewhere } = questionsFor(columnQuestions, {
    itemIds: columnItems,
    selectedItemId: selected?.id ?? null,
    batches,
    focusId: focus?.id ?? null,
  });
  const { open, closed } = questionLists(shown);
  // Board 7.6: a phone lists every open card first, whatever is selected; a row opens its card. The queue is its one row.
  const needsYou = needsYouRows(columnQuestions, itemsById);
  const asks = openAsks(open);
  const deskView = onDesk ? desk(inputs.items, inputs.questions, reviews, model.reviewCells) : null;
  const otherCards = openCardsOn(inputs.questions, { items: itemsById, batches, shown: shownBatch, reviews });
  const otherCardsLink = otherCards.length > 0 ? <OpenCardsOn entries={otherCards} onSelect={chooseChip} /> : null;
  /** A desk row's press: its Item's card is the one Needs you shows, brought into view. */
  function pressDeskRow(row: DeskRow) {
    if (row.question !== null) {
      openFromNotification({ item: row.id, question: row.question });
    }
  }
  /** A desk row's command (`skip`, `outOfLane`), one at a time per row and type, as the Item panel's. */
  async function deskCommand(type: "skip" | "outOfLane", item: ItemId) {
    const key = `${type}-${item}`;
    if (!commanding.start(key)) {
      return;
    }
    try {
      await sendCommand(store.send, type, item, clock.now(), setNotice);
    } finally {
      commanding.finish(key);
    }
  }
  /** The focus queue's Skip for now: the card goes to the queue's end, and the next card's Item is selected. */
  function skip(id: QuestionId) {
    const after = [...skipped.filter((each) => each !== id), id];
    setSkipped(after);
    const next = focusQueue(chipQuestions, inputs.items, after)[0];
    if (next?.item && next.id !== id) {
      select(next.item);
    }
  }
  const hasOpenQuestion = model.questionCards.length > 0;
  const writable = isWritable(engine);
  // A batch's changes, from its menu over the hive or its report in the right column: one at a time per batch.
  const batchChanges = useBatchChange({ writable, send: store.send, now: clock.now, onNotice: setNotice, onSent: noted });
  /** APPROVE n (board R.7): it asks its confirm card; while that card is open, the press brings it up and asks no other. */
  function approveLane() {
    if (deskView?.laneCard) {
      openFromNotification({ item: null, question: deskView.laneCard });
    } else if (reviews !== null && deskView !== null) {
      const press = { batch: reviews, at: clock.now() };
      lanePressed.current = press;
      void batchChanges.change(press.batch, { approveLane: true }, `Approve ${deskView.approve}`).then((sent) => {
        // A press that asked no card must not hand the focus to a card another device asks later.
        if (!sent && lanePressed.current === press) {
          lanePressed.current = null;
        }
      });
    }
  }
  /** Whether this page's APPROVE n asked the lane card `question`: true once, so the card takes the focus only then. */
  function claimLaneFocus(question: StoredQuestion): boolean {
    const asked = lanePressed.current !== null && laneCardBatch(question) === lanePressed.current.batch;
    if (asked) {
      lanePressed.current = null;
    }
    return asked;
  }
  // The batch whose menu shows under the chips: a live or done batch's (a closed batch's shows in the right column).
  const batchMenu = batchOpened?.part === "menu" ? (batchList.find((entry) => entry.id === batchOpened.batch && entry.word !== "closed") ?? null) : null;
  // P5-R39: Try again of a failed clone an Item waits for (its panel, its start-card row), the desktop's action.
  const cloneAgain =
    writable && role === "desktop"
      ? (repo: string, host: string) => void sendWithNotice(store.send, { type: "repo.clone", req: `clone-${repo}-${host}-${clock.now()}`, repo, host }, "Try again", setNotice)
      : null;
  // GitHub's and the hosts' live facts: their notice waits behind a failure and the HUD's own notice (Ruling 14d).
  const live = snapshot ? liveNotice(snapshot.github, snapshot.hosts) : null;
  const boardError = boardErrorOf(inputs.workspace);
  const paused = isPaused(inputs.workspace);
  // Issue #10: a paired device's change of what runs, a notice on the desktop only (Revoke and Keep are its requests).
  const remoteChanges = role === "desktop" ? openChanges(snapshot?.gateway ?? null) : [];
  const banner = shownBanner(engine.state, notice, live, { boardError, paused }, newQuestions, writable ? remoteChanges.length : 0);
  const elsewhereItems = elsewhere.map(({ itemId, count }) => {
    const item = itemsById.get(itemId);
    return { id: itemId, name: item ? repoAndNumber(item) : itemId, count };
  });

  /** The withdrawn request leaves the panel: nothing is selected, and the hive's add tile takes the focus. */
  function requestWithdrawn() {
    select("");
    addRef.current?.focus();
  }

  /** A doc the user wrote went through: Jarvis says "Noted" (`answer-sent`, after each doc but a command and a withdraw). */
  function noted() {
    void player.play(spokenLine("answer-sent"));
  }

  /** A reply went through: Jarvis says so, and the focus goes to the row once the card closed (`focusClosedRow`). */
  function answered(id: QuestionId) {
    noted();
    const toggle = document.getElementById(`toggle-${id}`);
    if (toggle) {
      toggle.focus();
    } else {
      focusRow.current = id;
    }
  }

  /**
   * Sound that is on waits, in a browser, for the page's first gesture to unlock it (`waiting`).
   * Not a gesture on the sound button: its press is its own start, and an unlock here could settle
   * before its click and turn that press into a mute.
   */
  function unlockOnFirstGesture(event: { target: EventTarget }) {
    if (player.state() === "waiting" && !(event.target instanceof Element && event.target.closest("[data-action=sound]"))) {
      void player.unlock();
    }
  }

  // The first launch (user-flow P5, D1, D2): the two setup screens on the desktop, one line on a remote tab, while the
  // workspace has no `setupPassed`; before the first snapshot the HUD shows, with the engine's state.
  const firstLaunch = firstLaunchOf(snapshot?.state, role);
  if (firstLaunch === "remote") {
    return <SetUpOnTheDesktop />;
  }
  if (firstLaunch === "setup" && snapshot) {
    return (
      <FirstLaunch
        hosts={snapshot.hosts}
        candidates={snapshot.hostCandidates}
        may={mayContinueOf(snapshot)}
        sshAliases={snapshot.sshAliases ?? NO_ALIASES}
        repos={snapshot.repos}
        clonesOn={clonesOnOf(snapshot)}
        send={store.send}
        shell={shell}
        now={() => clock.now()}
        onNotice={setNotice}
        banner={
          banner === "engine" ? (
            <EngineStatus engine={engine} shell={shell} lastData={view.snapshotAt} />
          ) : banner === "notice" ? (
            <Banner tone="danger" data-testid="banner">
              {notice}
            </Banner>
          ) : null
        }
      />
    );
  }

  return (
    <PendingFilesContext value={pendingFiles}>
      <div
        className="grid grid-cols-[minmax(0,1fr)_auto_auto] items-center gap-y-4 px-8 py-5 [grid-template-areas:'head_actions_settings'_'banner_banner_banner'_'main_main_main'] wide:h-full wide:grid-rows-[auto_auto_minmax(0,1fr)] max-wide:max-w-180 max-wide:grid-cols-[minmax(0,1fr)_auto] max-wide:gap-y-3 max-wide:px-4 max-wide:py-4 max-wide:[grid-template-areas:'head_settings'_'actions_actions'_'banner_banner'_'main_main']"
        data-hud=""
        data-view="main"
        data-state={model.reactorState}
        data-hud-state={hudStateOf(engine.state)}
        data-question={hasOpenQuestion ? "open" : undefined}
        data-usage={model.usage ? "on" : undefined}
        onClickCapture={unlockOnFirstGesture}
        onKeyDownCapture={unlockOnFirstGesture}
      >
        <Header
          view={view}
          model={model}
          player={player}
          shell={shell}
          onNotice={setNotice}
          onOpenSettings={openSettings}
          settingsRef={settingsRef}
          onAddWork={openAddWork}
          addWorkRef={addWorkRef}
          onNewBatch={openNewBatch}
          newBatchRef={newBatchRef}
          pause={pause}
        />
        {/* One banner slot: the engine status, else the notice, else a paired device's change, a remote tab's new Questions, a batch's board error, GitHub's or a host's, the pause. */}
        {banner === "engine" ? (
          <EngineStatus engine={engine} shell={shell} lastData={view.snapshotAt} />
        ) : banner === "notice" ? (
          <Banner tone="danger" place="hud" data-testid="banner">
            {notice}
          </Banner>
        ) : banner === "remoteChange" ? (
          <RemoteChangeBanner changes={remoteChanges} send={store.send} onNotice={setNotice} />
        ) : banner === "alert" && alert ? (
          <Banner as="div" tone="attention" place="hud" role="alert" data-testid="question-alert">
            <Banner.Row>
              <p className="min-w-0 flex-1">{questionAlertText(newQuestions)}</p>
              <Button data-action="alert-dismiss" onClick={alert.dismiss}>
                Dismiss
              </Button>
            </Banner.Row>
          </Banner>
        ) : banner === "board" && boardError ? (
          <Banner tone="danger" place="hud" data-testid="board-error">
            {boardErrorText(boardError)}
          </Banner>
        ) : banner === "live" && live ? (
          <Banner tone={live.tone} place="hud" data-testid="live-notice">
            {live.text}
          </Banner>
        ) : banner === "paused" ? (
          // D6 (P3-C C, board 6.6): the slim banner says why, with its own Resume.
          <Banner as="div" tone="held" place="hud" data-testid="paused">
            <Banner.Row>
              <Label>Paused</Label>
              <p className="min-w-0 flex-1">{pausedText(agentsAtWork(inputs.items))}</p>
              <Button data-action="resume" disabled={!writable || pause.sending} onClick={() => pause.send("resume")}>
                Resume
              </Button>
            </Banner.Row>
          </Banner>
        ) : null}
          <main
            className="flex flex-col items-stretch gap-3 [grid-area:main] wide:grid wide:h-full wide:min-h-0 wide:self-stretch wide:grid-cols-[minmax(380px,1fr)_minmax(0,760px)_minmax(460px,1fr)] wide:items-stretch wide:gap-7 wide:data-chips:grid-rows-[auto_minmax(0,1fr)] wide:data-chips:gap-y-3"
            data-part="main"
            data-chips={chips.length > 0 ? "" : undefined}
          >
            {/* Board 5.1: the batch chips over the three columns; on a phone, first under the header's actions. */}
            {chips.length > 0 ? (
              <div className="wide:col-span-3 max-wide:order-first">
                <Stack gap="tight">
                  <BatchChips
                    chips={chips}
                    value={shownBatch}
                    onValueChange={chooseChip}
                    menu={batchMenu?.id ?? null}
                    menuId={(batch) => batchPartId(batchParts, batch)}
                    onMenu={toggleBatchMenu}
                  />
                  {/* Issue #35: the cog's menu under the chips, as wide as a column on a desktop; a phone's whole width. */}
                  {batchMenu === null ? null : (
                    <div className="wide:max-w-xl">
                      <BatchMenu
                        entry={batchMenu}
                        id={batchPartId(batchParts, batchMenu.id)}
                        writable={writable}
                        changes={batchChanges}
                        onReport={(batch) => setBatchOpened({ batch, part: "report", reveal: true })}
                      />
                    </div>
                  )}
                </Stack>
              </div>
            ) : null}
            {deskView !== null ? (
              // Boards R.3 and R.4: the desk over the hive's and the reactor's columns.
              <div className="min-w-0 wide:col-span-2 wide:min-h-0 wide:overflow-y-auto wide:scrollbar-none">
                <Desk
                  view={deskView}
                  focused={focus?.id ?? null}
                  writable={writable}
                  sending={commanding.has}
                  onPressRow={pressDeskRow}
                  onOutOfLane={(item) => void deskCommand("outOfLane", item)}
                  onSkip={(item) => void deskCommand("skip", item)}
                  onApprove={reviews !== null && !batchChanges.busy(reviews) ? approveLane : null}
                  elsewhere={otherCardsLink}
                />
              </div>
            ) : (
              <>
                <Hive
                  hexes={hiveHexes}
                  usage={model.usage}
                  requests={requests}
                  selectedId={selectedRequest ? selectedId : (selected?.id ?? null)}
                  flipping={moving.flipping}
                  arriving={moving.arriving}
                  onSelect={selectAndShow}
                  onAdd={openAddFromHive}
                  addRef={addRef}
                />
                {/* Board 7.6: under the hive, what a phone may do; a remote tab's only, on a phone's screen. */}
                {role === "remote" ? (
                  <p className="text-sm/[inherit] text-fg-muted wide:hidden max-wide:order-5" data-part="may">
                    {phoneMayLine(snapshot?.gateway ?? null)}
                  </p>
                ) : null}
                <section
                  className="flex min-w-0 flex-col items-center gap-3 wide:min-h-0 wide:[container-type:size] max-wide:contents"
                  aria-label="Reactor"
                >
                  <Reactor reactorState={model.reactorState} groups={groupsUnderChip(model.groups, hiveHexes, shownBatch)} line={lineUnderChip(model.line, hiveHexes, shownBatch)} agents={model.agents} doneToday={model.doneToday} usage={model.usage} lastData={view.snapshotAt} />
                  {/* The slot stays when empty; a new Item's ring draws in afresh. */}
                  {/*
                    A width container: the PR view lays out by the reactor column's width (Ruling 2-R32) and fits unscrolled.
                    A rare PR taller than what the reactor leaves (long values and a long move, or a 1200 px window)
                    scrolls, so nothing is cut out of reach: plain overflow, no fade, nothing changed while it fits. No
                    scrollbar takes width (`scrollbar-none`, as the hive's and the Questions'), so a classic bar in a paired
                    browser cannot narrow the container under `--container-pr-view` and flip the layout.
                  */}
                  <div className="@container w-full max-w-pr-view scrollbar-none wide:min-h-0 wide:overflow-y-auto max-wide:order-7" data-part="gates">
                    {selectedItem ? <NextMove key={selectedItem.id} item={selectedItem} /> : null}
                  </div>
                </section>
              </>
            )}
            <section
              className="flex min-w-0 flex-col gap-3 [overflow-wrap:anywhere] wide:min-h-0 max-wide:order-3"
              aria-label="Question"
            >
              {/*
                The whole right column scrolls as one (the user's report: on a short window a tall Item panel left the
                Questions a sliver, and their cards were cut out of reach): the next-day strip, the panel and the
                Questions, to the window's right and bottom edges, the root's `px-8` and `py-5` carried inside (as the
                hive does), with no scrollbar and a fade at the bottom while more lies below.
              */}
              <ScrollArea place="right" data-part="right-column">
                {/* Board 7.1, D17 U4 B: the next-day strip first in the right column, above the Item panel and Needs you, until Show or ✕ (D8). */}
                {awayNews !== null && !noNews ? <NextDayStrip summary={awayNews} now={now} onShow={showAway} onClose={dismissAway} /> : null}
                {/*
                  The panel slot: the selected request's, or the selected Item's; it takes no room when empty. On a phone it
                  follows the queue (board 7.6, D17 U1 A): Needs you and the open card come first.
                */}
                <div ref={panelRef} className="empty:hidden wide:flex-none max-wide:order-last" data-part="tldr">
                  {selectedRequest ? (
                    <RequestPanel
                      key={selectedRequest.id}
                      request={selectedRequest}
                      writable={writable}
                      send={store.send}
                      onNotice={setNotice}
                      onWithdrawn={requestWithdrawn}
                    />
                  ) : selected && selectedItem ? (
                    <ItemPanel
                      hex={selected}
                      item={selectedItem}
                      messages={inputs.messages}
                      now={now}
                      clock={clock}
                      pending={model.pendingCommands}
                      sending={commanding}
                      commandNote={commandNote(selected.id, selectedItem.history, inputs.commands)}
                      planFirst={planFirstOf(selectedItem, inputs.commands, flowPlanOf(flows, selectedItem))}
                      classes={snapshot?.classes ?? null}
                      strip={snapshot?.strips[selected.id] ?? null}
                      flow={itemFlow(flows, selectedItem)}
                      flowName={itemFlowName(flows, selectedItem)}
                      changeFlowNote={commandNote(selected.id, selectedItem.history, inputs.commands.filter((each) => each.type === "changeFlow"))}
                      flowChoices={flowChoices(flows, selectedItem.repo)}
                      batchName={batchNameFor(inputs.workspace)(selectedItem)}
                      cloneAgain={
                        // P5-R39: an Item held CLONE FAILED offers Try again on its failed clones, on the desktop.
                        cloneAgain !== null && selectedItem.waits === "cloneFailed"
                          ? { clones: failedClonesOf(snapshot?.repos ?? [], selectedItem.repo), onCloneAgain: (host) => cloneAgain(selectedItem.repo, host) }
                          : null
                      }
                      ratingLine={ratingLine(selectedItem, { classes: snapshot?.classes ?? null, rowHost: startRowHost(inputs.questions, selected.id), flowName: itemFlowName(flows, selectedItem), picked: flowPickedByUser(selectedItem, snapshot?.inbox ?? NO_INBOX) })}
                      writable={writable}
                      send={store.send}
                      onNotice={setNotice}
                      paused={paused}
                      composer={
                        // Only an Item whose agent can be messaged, on a HUD that can write.
                        writable && canMessage(selectedItem)
                          ? {
                              toggle: <MessageComposer.Toggle agent={agentNameOf(selectedItem)} open={messageOpen} onOpenChange={changeMessageOpen} />,
                              box: (
                                <MessageComposer
                                  itemId={selected.id}
                                  agent={agentNameOf(selectedItem)}
                                  open={messageOpen}
                                  onOpenChange={changeMessageOpen}
                                  send={store.send}
                                  drafts={messageDrafts}
                                  sending={messaging}
                                  now={clock.now}
                                  onNotice={setNotice}
                                  onSent={noted}
                                />
                              ),
                            }
                          : null
                      }
                    />
                  ) : null}
                </div>
                {/* The Questions: the open cards, then the Batches and the closed rows; they scroll with the column. */}
                <Stack gap="loose" data-part="question">
                  {/* Board 7.5, D4, D15: the PAIR cards above Needs you, on the desktop and on a paired device; never modal. */}
                  <PairCards gateway={snapshot?.gateway ?? null} clock={clock} send={store.send} writable={writable} role={role} />
                  {/* The Review desk: under another chip, the Review cards it holds back ("Open cards on: Reviews · 3"). */}
                  {onDesk ? null : otherCardsLink}
                  {/* Board R.3: on the desk, the desktop's Needs you caption over its cards. */}
                  {onDesk && open.length > 0 ? (
                    <div className={WIDE_ONLY}>
                      <Label tone="attention">{`Needs you (${needsYou.length + queued.size})`}</Label>
                    </div>
                  ) : null}
                  {open.length === 0 ? (
                    <p className="text-fg-muted">{elsewhere.length > 0 ? "No open question on this item." : "No open question."}</p>
                  ) : null}
                  {/*
                    Board 7.6 (user-flow P6 Task 13): on a phone, Needs you first, one row per open card of the workspace,
                    then the open cards; a row selects its card's Item and brings the card into view, as a notification's
                    click does. The desktop names the other Items in one line above the cards instead (`Elsewhere`).
                  */}
                  {needsYou.length > 0 ? (
                    <div className={NARROW_ONLY}>
                      <NeedsYouList count={needsYou.length + queued.size}>
                        {needsYou.map((row) => (
                          <NeedsYouList.Row key={row.id} kind={row.kind} title={row.title} data-question={row.id} onClick={() => openFromNotification({ item: row.item, question: row.id })} />
                        ))}
                      </NeedsYouList>
                    </div>
                  ) : null}
                  <Elsewhere items={elsewhereItems} onSelect={selectAndShow} />
                  {open.map((question) => (
                    <QuestionCard
                      key={question.id}
                      question={question}
                      item={question.item ? itemsById.get(question.item) : undefined}
                      items={itemsById}
                      startFacts={startFacts}
                      flows={flows}
                      hosts={snapshot?.hosts ?? NO_HOSTS}
                      repos={repos}
                      onCloneAgain={cloneAgain}
                      role={role}
                      gateway={snapshot?.gateway ?? null}
                      position={question.id === focus?.id ? queue.indexOf(focus) + 1 : asks.findIndex(({ id }) => id === question.id) + 1}
                      total={question.id === focus?.id ? queue.length : asks.length}
                      queue={question.id === focus?.id ? { items: queueItems(queue), onSkip: queue.length > 1 ? () => skip(question.id) : null } : null}
                      isEntering={moving.entering.has(question.id)}
                      showsTldr={selectedRequest !== null || question.item !== selected?.id}
                      drafts={drafts}
                      memory={memory}
                      answering={answering}
                      writable={writable}
                      send={store.send}
                      now={clock.now}
                      onAnswered={() => answered(question.id)}
                      claimFocus={() => claimLaneFocus(question)}
                      onClarified={noted}
                      onNotice={setNotice}
                      onOpenSetup={openSetup}
                      onOpenPermissions={openPermissions}
                    />
                  ))}
                  {/* D9 (P3-F A), Ruling R27: under Needs you, as board 6.3 draws it, the Batches list, each batch's menu and a done batch's report. */}
                  <Batches
                    entries={batchList}
                    reports={reports}
                    refusal={refusal}
                    opened={batchOpened}
                    onOpen={setBatchOpened}
                    partIds={batchParts}
                    writable={writable}
                    changes={batchChanges}
                    retrying={retrying}
                    onRetry={(item) => void retry(item)}
                    copy={copyText}
                  />
                  {closed.map((question) => {
                    const item = question.item ? itemsById.get(question.item) : undefined;
                    return (
                      <QuestionRow
                        key={question.id}
                        question={question}
                        item={item}
                        isFolding={moving.folding.has(question.id)}
                        expanded={memory.isExpanded(question.id)}
                        onToggle={() => memory.toggleExpanded(question.id)}
                      >
                        <QuestionCard
                          question={question}
                          item={item}
                          items={itemsById}
                          startFacts={startFacts}
                      flows={flows}
                          hosts={snapshot?.hosts ?? NO_HOSTS}
                          repos={repos}
                          onCloneAgain={cloneAgain}
                          role={role}
                          gateway={snapshot?.gateway ?? null}
                          position={0}
                          total={0}
                          isEntering={false}
                          showsTldr={selectedRequest !== null || question.item !== selected?.id}
                          drafts={drafts}
                          memory={memory}
                          answering={answering}
                          writable={false}
                          send={store.send}
                          now={clock.now}
                          onAnswered={() => {}}
                          onClarified={() => {}}
                          onNotice={setNotice}
                        />
                      </QuestionRow>
                    );
                  })}
                </Stack>
              </ScrollArea>
            </section>
            <Attach.Help id={ATTACH_HELP_ID} />
          </main>
        {/* The dialogs follow the main grid: always in the page, shown only while open. */}
        <SettingsDialog
          open={dialog === "settings"}
          at={settingsAt}
          onClose={closeDialog}
          returnFocus={settingsRef}
          view={settings}
          readView={readSettings}
          send={store.send}
          clock={clock}
          shell={shell}
          pairing={pairing}
          sshAdd={sshAdd}
          candidates={snapshot?.hostCandidates ?? NO_CANDIDATES}
          restart={engineRestart}
          onForget={onForget}
          onNotice={setNotice}
          onSent={noted}
        />
        <NewBatch
          open={dialog === "new-batch"}
          onClose={closeDialog}
          returnFocus={newBatchRef}
          send={store.send}
          now={clock.now}
          onNotice={setNotice}
          onSent={noted}
          reviewsOpen={reviewsOpen}
        />
        <AddWork
          open={dialog === "add"}
          onClose={closeDialog}
          returnFocus={addOpener}
          send={store.send}
          now={clock.now}
          draft={requestDraft}
          onDraft={setRequestDraft}
          facts={addWorkFacts}
          onNotice={setNotice}
          onSent={noted}
        />
      </div>
    </PendingFilesContext>
  );
}
