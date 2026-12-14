import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import { expect } from "vitest";
import { page, userEvent } from "vitest/browser";
import itemJson from "../../../fixtures/samples/item.json";
import questionChoiceJson from "../../../fixtures/samples/question-choice.json";
import questionConfirmJson from "../../../fixtures/samples/question-confirm.json";
import questionPermissionJson from "../../../fixtures/samples/question-permission.json";
import questionPermissionAlwaysJson from "../../../fixtures/samples/question-permission-always.json";
import questionQaJson from "../../../fixtures/samples/question-qa.json";
import questionTextJson from "../../../fixtures/samples/question-text.json";
import inboxAnswerJson from "../../../fixtures/samples/inbox-answer.json";
import batchJson from "../model/liveBatch.sample.json";
import { StrictMode, useEffect, useState, type ReactNode } from "react";
import type { AudioPlayer, SpokenLine } from "../audio/player";
import { startHud, type HudRuntime } from "../boot";
import type { AssetMeta } from "../protocol/generated/AssetMeta";
import type { EngineStatus } from "../protocol/generated/EngineStatus";
import type { Paused } from "../protocol/generated/Paused";
import type { StepStrip } from "../protocol/generated/StepStrip";
import type { Gates } from "../protocol/generated/Gates";
import type { HudState } from "../protocol/generated/HudState";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { HoldLine } from "../protocol/generated/HoldLine";
import type { Item } from "../protocol/generated/Item";
import type { Question } from "../protocol/generated/Question";
import { workspaceOfBatch, type LiveBatch } from "../model/liveBatch";
import type { Reply } from "../protocol/generated/Reply";
import type { Request } from "../protocol/generated/Request";
import type { Clock } from "../store/clock";
import type { TransitionEvent } from "../store/transitions";
import { FixtureTransport, loadFixture, type FixtureBoard, type FixtureIssue, type FixtureName, type FixtureReviewRequest, type StripFixture } from "../transport/fixture";
import type { FixtureFlows } from "../transport/fixtureViews";
import type { GatewayView } from "../protocol/generated/GatewayView";
import type { ShellApi } from "../transport/shell";
import type { ErrorCode } from "../protocol/generated/ErrorCode";
import { PendingFilesContext, usePendingFiles } from "../hooks/useAttach";
import type { Assets } from "../model/attachments";
import type { SectionId } from "../model/settings/sections";
import type { UpdateStatus } from "../model/settings/update";
import { AFTER_RATING_KEY } from "../model/addWork";
import { useDrafts } from "../hooks/useDrafts";
import { useQuestionMemory } from "../hooks/useQuestionMemory";
import type { StoredItem, StoredQuestion } from "../model/types";
import type { InboxDoc } from "../protocol/generated/InboxDoc";
import { App, MESSAGE_OPEN_KEY, SELECTED_KEY } from "./App";
import { QuestionCard, type QuestionCardProps } from "./QuestionCard";
import { HIVE_OPEN_KEY } from "./Hive";
import { HISTORY_COLLAPSED_KEY } from "./History";
import { REFUSAL_SEEN_KEY, REPORTS_SHOWN_KEY } from "../model/batchMenu";
import { AWAY_SINCE_KEY, SEEN_AT_KEY } from "../model/nextDay";

/** A clock the test moves by hand; it ticks its listeners as the 1 Hz clock does. */
export function manualClock(iso: string) {
  let now = Date.parse(iso);
  const listeners = new Set<() => void>();
  const clock: Clock & { advance(ms: number): void } = {
    now: () => now,
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    advance(ms) {
      now += ms;
      for (const listener of listeners) {
        listener();
      }
    },
  };
  return clock;
}

/**
 * A shell that records what it was asked; `click` plays a click on a notification of the Question `question`.
 * Notifications start on, as the shell's own default, unless `notifications` says otherwise; `prefs.notifications`
 * is the choice it keeps. As `tauriShell`, a click no listener hears is kept and handed to the next listener at its
 * subscribe, synchronously (a click that launched the app comes before the HUD listens).
 * `clipboard.image` is what `clipboardImage` answers: a file, null (no picture), or an error it rejects with.
 * `update` is the updater as the shell answers it, up to date on v0.2.0 by default: `status` (or the refusal its check
 * rejects with) and the refusal of an install (none: it resolves).
 */
export function fakeShell({ notifications = true }: { notifications?: boolean } = {}) {
  const calls = {
    restart: 0,
    quit: 0,
    about: 0,
    setNotifications: [] as boolean[],
    clipboardImage: 0,
    updateCheck: 0,
    updateInstall: 0,
    openSignIn: [] as string[],
  };
  const update: { status: UpdateStatus | { refusal: string }; installRefusal: string | null } = {
    status: { state: "upToDate", current: "0.2.0" },
    installRefusal: null,
  };
  const prefs = { notifications };
  // The opener's answer to a sign-in address: null opens it, a string is the refusal it rejects with (P5-R13).
  const opener: { refusal: string | null } = { refusal: null };
  const clipboard: { image: File | null | Error } = { image: null };
  const clickListeners = new Set<(question: string) => void>();
  let unheard: string | null = null;
  const click = (question: string) => {
    if (clickListeners.size === 0) {
      unheard = question;
      return;
    }
    for (const listener of [...clickListeners]) {
      listener(question);
    }
  };
  // The shell's word on its window (Ruling R26): `windowView(shown)` says it, as the shell does at a hide or a show.
  const viewListeners = new Set<(shown: boolean) => void>();
  const windowView = (shown: boolean) => {
    for (const listener of [...viewListeners]) {
      listener(shown);
    }
  };
  const shell: ShellApi = {
    onWindowView(listener) {
      viewListeners.add(listener);
      return () => {
        viewListeners.delete(listener);
      };
    },
    notifications() {
      return Promise.resolve(prefs.notifications);
    },
    clipboardImage() {
      calls.clipboardImage += 1;
      return clipboard.image instanceof Error ? Promise.reject(clipboard.image) : Promise.resolve(clipboard.image);
    },
    setNotifications(on) {
      calls.setNotifications.push(on);
      prefs.notifications = on;
      return Promise.resolve();
    },
    onNotificationClick(listener) {
      clickListeners.add(listener);
      if (unheard !== null) {
        const question = unheard;
        unheard = null;
        listener(question);
      }
      return () => {
        clickListeners.delete(listener);
      };
    },
    openSignIn(url) {
      calls.openSignIn.push(url);
      return opener.refusal === null ? Promise.resolve() : Promise.reject(opener.refusal);
    },
    restartEngine() {
      calls.restart += 1;
      return Promise.resolve();
    },
    quit() {
      calls.quit += 1;
      return Promise.resolve();
    },
    about() {
      calls.about += 1;
      return Promise.resolve({ dataDir: "/home/reviewer-a/.local/share/dev.jarvis.hud", logPath: "/home/reviewer-a/.local/share/dev.jarvis.hud/logs/Jarvis.log" });
    },
    updateCheck() {
      calls.updateCheck += 1;
      const status = update.status;
      return "refusal" in status ? Promise.reject(status.refusal) : Promise.resolve(status);
    },
    updateInstall() {
      calls.updateInstall += 1;
      return update.installRefusal === null ? Promise.resolve() : Promise.reject(update.installRefusal);
    },
  };
  return { shell, calls, click, prefs, clipboard, update, windowView, opener };
}

/** A player that records each batch it was handed and each line it was asked to say. */
export function recordingPlayer() {
  const batches: TransitionEvent[][] = [];
  const said: SpokenLine[][] = [];
  const player: AudioPlayer = {
    state: () => "off",
    subscribe: () => () => {},
    setEngaged: () => Promise.resolve(),
    unlock: () => Promise.resolve(),
    play: (...lines) => {
      said.push(lines);
      return Promise.resolve();
    },
    chimeAndPlay: (...lines) => {
      said.push(lines);
      return Promise.resolve();
    },
    consume: (events) => {
      batches.push([...events]);
      return Promise.resolve();
    },
  };
  return { player, batches, said };
}

/** A transport that keeps every request it was sent, and can hold its writes in flight. */
export class RecordingTransport extends FixtureTransport {
  readonly sent: Request[] = [];
  /** The views the engine shows once it takes the next `flows` or `myDefaults` doc (`showOnTake`); none: they stay. */
  #viewsOnTake: FixtureFlows | null = null;

  /**
   * The flows views the engine shows with the next `flows` or `myDefaults` doc taken (a case of
   * `fixtures/flow-views.json`, `flowCase`), set at that doc's commit as the engine's snapshot would carry them. A
   * test that reads the views after its Apply names them; with none, the views stay as they were.
   */
  showOnTake(flows: FixtureFlows): void {
    this.#viewsOnTake = structuredClone(flows);
  }

  #held: (() => void)[] | null = null;
  #early: (() => void)[] | null = null;

  /** Holds every request until the returned `release()`: the write is in flight. */
  hold(): () => void {
    this.#held = [];
    return () => {
      const held = this.#held ?? [];
      this.#held = null;
      for (const go of held) {
        go();
      }
    };
  }

  /**
   * Replies `ok` to each `inbox.add` at once (at `rev` 0, which the store already holds) and
   * commits it only on the returned `land()`: the reply arrives before the snapshot that closes
   * the Question.
   */
  replyFirst(): () => void {
    this.#early = [];
    return () => {
      const early = this.#early ?? [];
      this.#early = null;
      for (const land of early) {
        land();
      }
    };
  }

  /** The transport itself fails the next request with `reason` (not a reply: a broken channel). */
  rejectNext(reason: unknown): void {
    this.#rejectNext = { reason };
  }

  #rejectNext: { reason: unknown } | null = null;

  /** The engine refuses the next request of `type` with `code` (a reply, not a broken channel). */
  refuseNext(type: Request["type"], code: ErrorCode, message = `${type} refused`): void {
    this.#refuseNext = { type, code, message };
  }

  #refuseNext: { type: Request["type"]; code: ErrorCode; message: string } | null = null;

  /** The asset metadata of every upload the HUD made, in order. */
  readonly assetPuts: AssetMeta[] = [];
  #assetFailure: string | null = null;
  #heldAssets: (() => void)[] | null = null;

  /** The engine refuses every upload from now on with `message` (an `io` refusal). */
  failAssetsWith(message: string): void {
    this.#assetFailure = message;
  }

  /** Holds every upload until the returned `release()`: the files are uploading. */
  holdAssets(): () => void {
    this.#heldAssets = [];
    return () => {
      const held = this.#heldAssets ?? [];
      this.#heldAssets = null;
      for (const go of held) {
        go();
      }
    };
  }

  override putAsset(meta: AssetMeta, bytes: Uint8Array, req: string): Promise<Reply> {
    this.assetPuts.push(meta);
    if (this.#assetFailure !== null) {
      return Promise.resolve({ req, ok: false, rev: 0, error: { code: "io", message: this.#assetFailure } });
    }
    const held = this.#heldAssets;
    if (held) {
      return new Promise((resolve) => held.push(() => resolve(super.putAsset(meta, bytes, req))));
    }
    return super.putAsset(meta, bytes, req);
  }

  override send(request: Request): Promise<Reply> {
    this.sent.push(request);
    const refusal = this.#refuseNext;
    if (refusal !== null && refusal.type === request.type) {
      this.#refuseNext = null;
      return Promise.resolve({ req: request.req, ok: false, rev: 0, error: { code: refusal.code, message: refusal.message } });
    }
    const rejection = this.#rejectNext;
    if (rejection) {
      this.#rejectNext = null;
      return Promise.reject(rejection.reason);
    }
    const held = this.#held;
    if (held) {
      return new Promise((resolve) => held.push(() => resolve(this.#forward(request))));
    }
    const early = this.#early;
    if (early && request.type === "inbox.add") {
      early.push(() => void this.#forward(request));
      return Promise.resolve({ req: request.req, ok: true, rev: 0 });
    }
    return this.#forward(request);
  }

  /** Sends `request` on; a `flows` or `myDefaults` doc first shows the views a test named for it (`showOnTake`). */
  #forward(request: Request): Promise<Reply> {
    const views = this.#viewsOnTake;
    if (views !== null && request.type === "inbox.add" && (request.doc.kind === "flows" || request.doc.kind === "myDefaults")) {
      this.#viewsOnTake = null;
      this.setFlows(views);
    }
    return super.send(request);
  }
}

export type Mounted = HudRuntime & {
  transport: RecordingTransport;
  clock: ReturnType<typeof manualClock>;
  shellFake: ReturnType<typeof fakeShell>;
  playerFake: ReturnType<typeof recordingPlayer>;
  view: ReturnType<typeof render>;
};

/** The Question of one kind. */
export type QuestionOf<K extends Question["kind"]> = Extract<Question, { kind: K }>;

/**
 * The item sample as an `Item`. A JSON import widens a tuple to an array, so its four gate words are rebuilt as the
 * `Gates` tuple; the rest of the sample is checked against `Item` by a plain assertion, with no `unknown` hop to hide
 * a field that drifted.
 */
const [gate1, gate2, gate3, gate4] = itemJson.pr.gates;
const itemSample = { ...itemJson, pr: { ...itemJson.pr, gates: [gate1, gate2, gate3, gate4] as Gates } };

/** The sample Item with `fields` over it. */
export function item(fields: Partial<Item> = {}): Item {
  return { ...SAMPLES.item, ...fields };
}

/** The schema samples the tests seed from (`fixtures/samples/`). */
export const SAMPLES = {
  batch: batchJson as LiveBatch,
  item: itemSample as Item,
  choice: questionChoiceJson as QuestionOf<"choice">,
  confirm: questionConfirmJson as QuestionOf<"confirm">,
  text: questionTextJson as QuestionOf<"text">,
  /** A held glob write: no rule, no Always (Allow resumes the agent in safe auto). */
  permission: questionPermissionJson as QuestionOf<"permission">,
  /** A held Bash command with its rule and the whole command for the Always field. */
  permissionAlways: questionPermissionAlwaysJson as QuestionOf<"permission">,
  qa: questionQaJson as unknown as QuestionOf<"qa">,
  /** The answer to `choice` (`inbox-answer.json`), as an inbox entry. */
  answer: { id: "1793352840000-answer-sample", ...inboxAnswerJson } as InboxEntry,
};

/** The tests' clock: a minute after the sample batch's `lastWake` (`FIXED_NOW`), a fixed time. */
export const FIXED_NOW = Date.parse(batchJson.lastWake) + 60_000;

const DAY_MS = 24 * 60 * 60 * 1000;

/** An instant `offsetMs` after `FIXED_NOW`, as an ISO timestamp. */
export function wakeAt(offsetMs: number): string {
  return new Date(FIXED_NOW + offsetMs).toISOString();
}

/**
 * A fixture holding only these docs, at `FIXED_NOW`: the sample
 * batch unless `batch` is given (null: no batch), and no items, questions or inbox docs unless given.
 */
export function seeded({
  batch = SAMPLES.batch,
  items = {},
  questions = {},
  inbox = [],
  repos,
  strips,
  issues,
  boards,
  reviewRequests,
  paused = null,
  holds,
  startsInFlight,
  ratingsInFlight,
  setupPassed = new Date(FIXED_NOW - DAY_MS).toISOString(),
}: {
  batch?: LiveBatch | null;
  items?: Record<string, Item>;
  questions?: Record<string, Question>;
  inbox?: InboxEntry[];
  /** The connected repositories (`hud.repos`): the fake engine shows each with its Setup. */
  repos?: HudState["repos"];
  /** The step strips the snapshot carries, by Item (board 5.14); none by default. */
  strips?: Record<string, StepStrip>;
  /** The open issues the fake engine's `issues.list` finds, by repository; none by default. */
  issues?: Record<string, FixtureIssue[]>;
  /** The project boards the fake engine's `source.preview` reads, by `owner/number`; none by default. */
  boards?: Record<string, FixtureBoard>;
  /** The open PRs that request the user's review: the Reviews source's preview reads them; none by default. */
  reviewRequests?: FixtureReviewRequest[];
  /** The workspace's pause (`workspace.paused`); not paused by default. */
  paused?: Paused | null;
  /** What holds work now (the snapshot's `holds`, board 5.16); none by default. */
  holds?: HoldLine[];
  /** The Items whose start is in flight (`itemViews[id].startInFlight`, Ruling R14); none by default. */
  startsInFlight?: string[];
  /** The Items whose rating is sent (`itemViews[id].ratingInFlight`, Ruling R48); none by default. */
  ratingsInFlight?: string[];
  /** When the first launch ended (`workspace.setupPassed`, user-flow P5 D1): a day before by default; null shows the first launch. */
  setupPassed?: string | null;
} = {}): StripFixture {
  // An Item is in the seeded batch (user-flow P3: a batch's Items carry its id), unless it names its own or there is none.
  const placed = batch === null ? items : Object.fromEntries(Object.entries(items).map(([id, entry]) => [id, entry.batch === undefined ? { ...entry, batch: "run" } : entry]));
  const hud: HudState = { workspace: { ...workspaceOfBatch(batch), paused, ...(setupPassed !== null && { setupPassed }) }, items: placed, questions, ...(repos && { repos }) };
  return { now: new Date(FIXED_NOW).toISOString(), hud, inbox, ...(strips && { strips }), ...(issues && { issues }), ...(boards && { boards }), ...(reviewRequests !== undefined && { reviewRequests }), ...(holds && { holds }), ...(startsInFlight && { startsInFlight }), ...(ratingsInFlight && { ratingsInFlight }) };
}

/** A second Item on the board, todo and idle: selecting it takes item 101's cards out of the column. */
export const OTHER_ITEM: Item = { ...SAMPLES.item, n: 102, class: "todo", worker: null, pr: null };

/**
 * The sample batch, item 101 and its open choice Question 101-1, with
 * these items, Questions and inbox docs added.
 */
export function seedWith({
  batch = SAMPLES.batch,
  items = {},
  questions = {},
  inbox = [],
  repos,
  strips,
}: {
  batch?: LiveBatch | null;
  items?: Record<string, Item>;
  questions?: Record<string, Question>;
  inbox?: InboxEntry[];
  repos?: HudState["repos"];
  strips?: Record<string, StepStrip>;
} = {}): StripFixture {
  return seeded({
    batch,
    items: { "acme-demo-101": SAMPLES.item, ...items },
    questions: { "acme-demo-101-1": SAMPLES.choice, ...questions },
    inbox,
    ...(repos && { repos }),
    ...(strips && { strips }),
  });
}

/** An asset store that holds nothing: a component rendered alone shows no stored file. */
const NO_ASSETS: Assets = {
  put: () => Promise.reject(new Error("no asset store in this test")),
  remove: () => Promise.resolve(),
  get: () => Promise.reject(new Error("no asset store in this test")),
};

/** The page's picked files around a component rendered without the App, as the HUD provides them. */
export function PendingFilesProvider({ children }: { children: ReactNode }) {
  const [, setNotice] = useState<string | null>(null);
  return <PendingFilesContext value={usePendingFiles(NO_ASSETS, setNotice, null)}>{children}</PendingFilesContext>;
}

/** An Item as the page holds it (`fromStore`'s): the sample Item with `fields` over it, under `id`. */
export function storedItem(id: string, fields: Partial<Item> = {}): StoredItem {
  return { ...item(fields), id, links: [], next: "", nextLine: "", history: [] } as StoredItem;
}

/**
 * Renders the card of `question` alone, about `forItem`, at `now`, with the HUD's own hooks for what is kept above the
 * cards (the drafts and the memory). Every write is taken (`ok`). Returns the card and, as they come, the docs it wrote
 * and the texts it put on the clipboard.
 */
export function renderQuestionCard(question: StoredQuestion, forItem: StoredItem | undefined, now: number, more: Pick<QuestionCardProps, "queue" | "claimFocus"> & Partial<Pick<QuestionCardProps, "onAnswered">> = {}) {
  const docs: InboxDoc[] = [];
  const copied: string[] = [];
  const send = (request: Request): Promise<Reply> => {
    if (request.type === "inbox.add") {
      docs.push(request.doc);
    }
    return Promise.resolve({ req: null, ok: true, rev: 1 });
  };
  const items = new Map(forItem ? [[forItem.id, forItem]] : []);
  // The card leaves and comes back (another Item selected, then this one again) while what is kept above it stays.
  let showCard: (shown: boolean) => void = () => {};
  // The engine asks the card again (the same id, a later `askedAt`, new fields) while the card stays.
  let askCard: (asked: StoredQuestion) => void = () => {};
  function Harness() {
    const drafts = useDrafts();
    const memory = useQuestionMemory();
    const [shown, setShown] = useState(true);
    const [asked, setAsked] = useState(question);
    useEffect(() => {
      showCard = setShown;
      askCard = setAsked;
    }, []);
    return shown ? (
      <QuestionCard
        question={asked}
        item={forItem}
        items={items}
        hosts={[]}
        repos={[]}
        role="desktop"
        position={1}
        total={1}
        isEntering={false}
        showsTldr={false}
        drafts={drafts}
        memory={memory}
        answering={{ has: () => false, start: () => true, finish() {} }}
        writable
        send={send}
        now={() => now}
        onAnswered={() => {}}
        onClarified={() => {}}
        onNotice={() => {}}
        copy={(text) => (copied.push(text), Promise.resolve())}
        {...more}
      />
    ) : null;
  }
  render(<Harness />, { wrapper: PendingFilesProvider });
  /** Takes the card out of the column and brings it back; returns the new card. */
  const remount = () => {
    act(() => showCard(false));
    act(() => showCard(true));
    return screen.getByTestId(`question-${question.id}`);
  };
  /** The engine asks the card again as `again` (the same id); returns the card. */
  const askAgain = (again: StoredQuestion) => {
    act(() => askCard(again));
    return screen.getByTestId(`question-${again.id}`);
  };
  return { card: screen.getByTestId(`question-${question.id}`), docs, copied, remount, askAgain };
}

/** The answers' words of `docs` (another kind of doc by its kind). */
export function answersOf(docs: readonly InboxDoc[]): string[] {
  return docs.map((doc) => (doc.kind === "answer" ? doc.answer : doc.kind));
}

/** Mounts the App, under StrictMode, on a fixture (by name, or a `seeded` one), as `main.tsx` does. */
export function mountApp({
  fixture = "working",
  status,
  player,
  failNext,
  role = "desktop",
  gateway,
  onForget,
  notifications,
  heldClick,
  hiveFolded = false,
  inRoot = false,
}: {
  fixture?: FixtureName | StripFixture;
  status?: EngineStatus;
  /** The engine refuses the HUD's first request with this code. */
  failNext?: ErrorCode;
  /** The player the HUD plays through; a recording one by default. */
  player?: AudioPlayer;
  /** `remote` mounts a browser tab of the gateway: no shell (Ruling RB-11). */
  role?: "desktop" | "remote";
  /** The gateway the engine starts with; off with no device by default. */
  gateway?: GatewayView;
  /** A remote tab's sign-out, as `main.tsx` hands `WebTransport.forget`; none by default. */
  onForget?: () => void;
  /** The notifications choice the fake shell starts with; on by default, as the shell's. */
  notifications?: boolean;
  /** A notification click the shell holds before the HUD listens: the click that launched the app. */
  heldClick?: string;
  /**
   * The phone's hive as a fresh page shows it: folded under its head (board 7.6). By default a test's page opened it
   * before (`HIVE_OPEN_KEY`), so a test at the phone's width reaches its cells.
   */
  hiveFolded?: boolean;
  /**
   * Renders into a `<div id="root">` on the body, as `main.tsx` does, so `index.css`'s wide-window rules for `#root`
   * (its height and clipped overflow) hold; by default Testing Library's own container, which no rule names.
   */
  inRoot?: boolean;
} = {}): Mounted {
  if (!hiveFolded) {
    window.localStorage.setItem(HIVE_OPEN_KEY, "true");
  }
  const loaded = typeof fixture === "string" ? loadFixture(fixture) : structuredClone(fixture);
  const transport = new RecordingTransport(loaded, { ...(status ? { status } : {}), ...(failNext ? { failNext } : {}), ...(gateway ? { gateway } : {}) });
  const clock = manualClock(loaded.now);
  const shellFake = fakeShell(notifications === undefined ? {} : { notifications });
  if (heldClick !== undefined) {
    shellFake.click(heldClick);
  }
  const playerFake = recordingPlayer();
  const shell = role === "desktop" ? shellFake.shell : null;
  const runtime = startHud({ transport, clock, shell, player: player ?? playerFake.player, ...(onForget ? { onForget } : {}) });
  const view = render(
    <StrictMode>
      <App
        store={runtime.store}
        clock={runtime.clock}
        motion={runtime.motion}
        player={runtime.player}
        shell={runtime.shell}
        alert={runtime.alert}
        assets={runtime.assets}
        onForget={runtime.onForget}
      />
    </StrictMode>,
    inRoot ? { container: document.body.appendChild(Object.assign(document.createElement("div"), { id: "root" })) } : {},
  );
  return { ...runtime, transport, clock, shellFake, playerFake, view };
}

/**
 * Unmounts everything a test rendered (Vitest globals are off, so Testing Library cannot do it
 * itself), and forgets the selection, the history's folded state, the message composer's open
 * state and the phone hive's fold the HUD keeps in local storage, so the next mount starts as a fresh page does.
 */
export function unmountAll(): void {
  cleanup();
  window.localStorage.removeItem(SELECTED_KEY);
  window.localStorage.removeItem(HISTORY_COLLAPSED_KEY);
  window.localStorage.removeItem(MESSAGE_OPEN_KEY);
  window.localStorage.removeItem(HIVE_OPEN_KEY);
  window.localStorage.removeItem(AFTER_RATING_KEY);
  // The away clock and the batch reports opened once (P3 Task 16): a test that reloads keeps them with `cleanup()`.
  for (const key of [SEEN_AT_KEY, AWAY_SINCE_KEY, REPORTS_SHOWN_KEY, REFUSAL_SEEN_KEY]) {
    window.localStorage.removeItem(key);
  }
}

/** A data transfer holding `files`, or the text "dragged text" when there are none. */
function transferOf(files: readonly File[]): DataTransfer {
  const transfer = new DataTransfer();
  for (const file of files) {
    transfer.items.add(file);
  }
  if (files.length === 0) {
    transfer.setData("text/plain", "dragged text");
  }
  return transfer;
}

/** Dispatches `event` on `target` and lets React render; false when the page prevented its default. */
function dispatch(target: Element, event: Event): boolean {
  let isLetThrough = true;
  act(() => {
    isLetThrough = target.dispatchEvent(event);
  });
  return isLetThrough;
}

/** Pastes `files` (or text, with none) into `target`, as the clipboard hands them over; false when the page took them. */
export function pasteFiles(target: Element, files: readonly File[]): boolean {
  return dispatch(target, new ClipboardEvent("paste", { bubbles: true, cancelable: true, clipboardData: transferOf(files) }));
}

/**
 * A paste whose clipboard data holds nothing, no type and no file: what WebKitGTK hands the page for a picture on
 * the clipboard. False when the page took it.
 */
export function pasteNothing(target: Element): boolean {
  return dispatch(target, new ClipboardEvent("paste", { bubbles: true, cancelable: true, clipboardData: new DataTransfer() }));
}

/** A `dragover` or `drop` of `files` (or text, with none) on `target`; false when the page took them. */
export function dragFiles(type: "dragover" | "drop", target: Element, files: readonly File[]): boolean {
  return dispatch(target, new DragEvent(type, { bubbles: true, cancelable: true, dataTransfer: transferOf(files) }));
}

/** Waits for the next two frames. The event pump drains in a microtask now, so this is more than it needs; kept for the specs that also want a paint. */
export function nextFrames(): Promise<void> {
  return new Promise((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => resolve())));
}

/** A line of sample text in `style`'s face, size and spacing at `lineHeight`: its height, its baseline and its glyphs' top, from its top. */
function sampleLine(style: CSSStyleDeclaration, lineHeight: string): { height: number; baseline: number; glyphTop: number } {
  const line = document.createElement("div");
  line.style.cssText = `position:absolute;left:0;top:0;visibility:hidden;white-space:nowrap;font:${style.font};letter-spacing:${style.letterSpacing};line-height:${lineHeight}`;
  // An empty inline-block sits on its line's baseline.
  const mark = document.createElement("span");
  mark.style.cssText = "display:inline-block;width:0;height:0";
  const text = document.createTextNode("Xg");
  line.append(mark, text);
  document.body.append(line);
  const range = document.createRange();
  range.selectNodeContents(text);
  const box = line.getBoundingClientRect();
  const read = { height: box.height, baseline: mark.getBoundingClientRect().bottom - box.top, glyphTop: range.getBoundingClientRect().top - box.top };
  line.remove();
  return read;
}

/**
 * Where the first line of `element`'s text sits: its baseline's y on the page. An input's typed text (centred in its
 * content box), or the first text inside any other element (its glyphs' box starts the face's ascent over the
 * baseline). Read against a sample line in the same face, so parts in different faces compare (a label, a mono chip, a field).
 */
export function baselineOf(element: Element): number {
  if (element instanceof HTMLInputElement) {
    const style = getComputedStyle(element);
    const box = element.getBoundingClientRect();
    const top = box.top + Number.parseFloat(style.borderTopWidth) + Number.parseFloat(style.paddingTop);
    const height = box.bottom - Number.parseFloat(style.borderBottomWidth) - Number.parseFloat(style.paddingBottom) - top;
    const line = sampleLine(style, style.lineHeight);
    return top + (height - line.height) / 2 + line.baseline;
  }
  const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT, { acceptNode: (node) => (node.textContent?.trim() ? NodeFilter.FILTER_ACCEPT : NodeFilter.FILTER_SKIP) });
  const text = walker.nextNode();
  if (text?.parentElement == null) {
    throw new Error("no text to read a baseline from");
  }
  const range = document.createRange();
  range.selectNodeContents(text);
  const line = sampleLine(getComputedStyle(text.parentElement), "normal");
  return range.getClientRects()[0]!.top + line.baseline - line.glyphTop;
}

/** The two layouts' windows: the three-column desktop and the phone (spec §5.5). */
export const DESKTOP_WINDOW = [1440, 900] as const;
export const PHONE_WINDOW = [390, 844] as const;

/**
 * Resizes the test page's window to `size` and waits for its next frame. `page.viewport` settles
 * once the window has its new size, but a media query's `change` event (what `useWide` follows)
 * fires only at the page's next rendering step, before its animation frame callbacks: a read before
 * that frame sees the old layout's render.
 */
export async function resizeWindow(size: readonly [number, number]): Promise<void> {
  await page.viewport(...size);
  await new Promise((resolve) => requestAnimationFrame(resolve));
}

/** Runs `check` with the test page's window at `size`, then puts the window back. */
export async function atWindow(size: readonly [number, number], check: () => void | Promise<void>): Promise<void> {
  const before = [window.innerWidth, window.innerHeight] as const;
  try {
    await resizeWindow(size);
    await check();
  } finally {
    await resizeWindow(before);
  }
}

/** The Settings dialog, in the page while closed too. */
export const settingsDialog = () => document.querySelector<HTMLDialogElement>("[data-part=settings-dialog]")!;

/**
 * Opens Settings from the header and presses `section`'s row: the rail's beside the section at the
 * wide breakpoint, the phone's list below it. Without a section it stops at what the dialog opens on.
 */
export async function openSettings(section?: SectionId | "changed"): Promise<void> {
  await userEvent.click(await screen.findByTestId("settings"));
  await waitFor(() => expect(settingsDialog().open).toBe(true));
  if (section !== undefined) {
    await openSection(section);
  }
}

/** In an open Settings, presses `section`'s row; on the phone a section shows instead of the list, so Back first. */
export async function openSection(section: SectionId | "changed"): Promise<void> {
  const back = settingsDialog().querySelector<HTMLElement>("[data-action=back-to-sections]");
  if (back !== null) {
    await userEvent.click(back);
  }
  await userEvent.click(settingsDialog().querySelector<HTMLElement>(`[data-action=open-section][data-section=${section}]`)!);
}
