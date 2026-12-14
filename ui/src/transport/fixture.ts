import agentHot from "../../../fixtures/agent-hot.json";
import { beforeTheStart } from "../model/flowChoice";
import agentNone from "../../../fixtures/agent-none.json";
import agentReset from "../../../fixtures/agent-reset.json";
import empty from "../../../fixtures/empty.json";
import parity from "../../../fixtures/parity.json";
import reviews from "../../../fixtures/reviews.json";
import paused from "../../../fixtures/paused.json";
import starting from "../../../fixtures/starting.json";
import stopped from "../../../fixtures/stopped.json";
import working from "../../../fixtures/working.json";
import workingQuiet from "../../../fixtures/working-quiet.json";
import setupDefaults from "../../../fixtures/repo-setup.json";
import linesJson from "../../../fixtures/hud-lines.json" with { type: "json" };
import claudeWaits from "../../../fixtures/samples/tool-action-claude-waits.json" with { type: "json" };
import type { AllowEntry } from "../protocol/generated/AllowEntry";
import type { AssetMeta } from "../protocol/generated/AssetMeta";
import type { Batch } from "../protocol/generated/Batch";
import type { BatchId } from "../protocol/generated/BatchId";
import type { BatchReport } from "../protocol/generated/BatchReport";
import type { BatchView } from "../protocol/generated/BatchView";
import type { Item } from "../protocol/generated/Item";
import type { ItemId } from "../protocol/generated/ItemId";
import type { SessionActivity } from "../protocol/generated/SessionActivity";
import type { ReportOutcome } from "../protocol/generated/ReportOutcome";
import type { ReportRow } from "../protocol/generated/ReportRow";
import type { ClassLabels } from "../protocol/generated/ClassLabels";
import type { EngineStatus } from "../protocol/generated/EngineStatus";
import type { ErrorCode } from "../protocol/generated/ErrorCode";
import type { Fixture } from "../protocol/generated/Fixture";
import type { StepStrip } from "../protocol/generated/StepStrip";
import type { StartWait } from "../protocol/generated/StartWait";
import type { GatewayView } from "../protocol/generated/GatewayView";
import type { GithubState } from "../protocol/generated/GithubState";
import type { CallHold } from "../protocol/generated/CallHold";
import type { HoldLine } from "../protocol/generated/HoldLine";
import type { HostCandidate } from "../protocol/generated/HostCandidate";
import type { HostConfig } from "../protocol/generated/HostConfig";
import type { HostSettings } from "../protocol/generated/HostSettings";
import type { HostState } from "../protocol/generated/HostState";
import type { HostTestResult } from "../protocol/generated/HostTestResult";
import type { HostView } from "../protocol/generated/HostView";
import type { MachineResources } from "../protocol/generated/MachineResources";
import { LOCAL_HOST } from "./localHost";
import type { FirstLaunchView } from "../protocol/generated/FirstLaunchView";
import type { ToolCommand } from "../protocol/generated/ToolCommand";
import type { Tool } from "../protocol/generated/Tool";
import type { ToolAction } from "../protocol/generated/ToolAction";
import type { ToolActionKind } from "../protocol/generated/ToolActionKind";
import type { HudState } from "../protocol/generated/HudState";
import type { InboxDoc } from "../protocol/generated/InboxDoc";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { IssueList } from "../protocol/generated/IssueList";
import type { IssueRow } from "../protocol/generated/IssueRow";
import type { LadderStep } from "../protocol/generated/LadderStep";
import type { ProtocolError } from "../protocol/generated/ProtocolError";
import type { Question } from "../protocol/generated/Question";
import type { QuestionId } from "../protocol/generated/QuestionId";
import type { RelayFrame } from "../protocol/generated/RelayFrame";
import type { RelayPayload } from "../protocol/generated/RelayPayload";
import type { RepoSetup } from "../protocol/generated/RepoSetup";
import type { RepoView } from "../protocol/generated/RepoView";
import type { RepoChoice } from "../protocol/generated/RepoChoice";
import type { RowChoice } from "../protocol/generated/RowChoice";
import type { ResolvedSetup } from "../protocol/generated/ResolvedSetup";
import type { SetupProposal } from "../protocol/generated/SetupProposal";
import type { SetupRow } from "../protocol/generated/SetupRow";
import type { Reply } from "../protocol/generated/Reply";
import type { Request } from "../protocol/generated/Request";
import type { SnapshotFrame } from "../protocol/generated/SnapshotFrame";
import type { Source } from "../protocol/generated/Source";
import type { ReviewItemView } from "../protocol/generated/ReviewItemView";
import type { RoundView } from "../protocol/generated/RoundView";
import type { SourcePreview } from "../protocol/generated/SourcePreview";
import type { TestStep } from "../protocol/generated/TestStep";
import type { TestStepName } from "../protocol/generated/TestStepName";
import { PROTOCOL_VERSION } from "../protocol/version";
import { flowViewsOf, type FixtureFlows } from "./fixtureViews";
import { newestMyDefaultsDoc, scrubPrompts } from "../model/flowLayers";
import { byTaking } from "../model/question";
import { isRepoName } from "../model/addWork";
import { repoSettingsOf } from "../model/repoSettings";
import { STEPS } from "../model/tiers";
import { usageRulesOf } from "../model/settings/limits";
import { isObject } from "../model/json";
import { NOT_A_CODE, pairingCode, pairRefusalText } from "../model/pairing";
import { mergePatch } from "./merge";
import type { Transport } from "./transport";
import type { PairingPort, PairingView } from "./web";

export const FIXTURE_NAMES = ["working", "stopped", "paused", "working-quiet", "empty", "agent-none", "agent-hot", "agent-reset", "starting", "parity", "reviews"] as const;

export type FixtureName = (typeof FIXTURE_NAMES)[number];

// The engine's tests round-trip every fixture through the typed `Fixture`; JSON imports
// only type as plain JSON, so they are asserted to that shape here, once.
const FIXTURES = {
  working,
  stopped,
  paused,
  "working-quiet": workingQuiet,
  empty,
  "agent-none": agentNone,
  "agent-hot": agentHot,
  "agent-reset": agentReset,
  starting,
  parity,
  reviews,
} as unknown as Record<FixtureName, Fixture>;

/**
 * An open issue the fake engine's `issues.list` finds (D13): the row it answers, with the facts its filters and
 * `source.preview` read that the row does not carry: the milestone, whether the issue is assigned to the user, and an
 * epic's sub-issues.
 */
export type FixtureIssue = IssueRow & { milestone?: string; mine?: boolean; subIssues?: string[] };

/** A project board `source.preview` reads (D13): its current iteration's number and Items, and each saved view's Items. */
export type FixtureBoard = { iteration: number; items: number; views?: Record<string, number> };

/**
 * A fixture file, with the step strips a snapshot carries (`strips`, board 5.14), the open issues of each repository
 * (`issues`, for `issues.list` and `source.preview`) and the project boards (`boards`, by `owner/number`, for
 * `source.preview`). The engine builds its strips from its own record of each Item and reads issues and boards from
 * GitHub, so its `Fixture` has none of these fields (it ignores the keys in a seed); only this fake engine reads them.
 */
/** One open PR the review search finds (the Review desk): a draft is counted apart and gets no row. */
export type FixtureReviewRequest = { repo: string; number: number; title: string; author: string; draft?: boolean };

/** How many PRs the engine's Reviews preview lists (`pick::REVIEW_PREVIEW_ROWS`). */
const REVIEW_PREVIEW_ROWS = 5;

export type StripFixture = Fixture & {
  strips?: Record<string, StepStrip>;
  issues?: Record<string, FixtureIssue[]>;
  boards?: Record<string, FixtureBoard>;
  /** The open PRs that request the user's review, in GitHub's order: what the Reviews source's `source.preview` reads. */
  reviewRequests?: FixtureReviewRequest[];
  reports?: Record<string, ReportFacts>;
  /** "What holds work now" (board 5.16): the engine derives it (`holds_now`, P3 Task 7); a fixture says which Items are held, and why. */
  holds?: HoldLine[];
  /**
   * What the sweep found on each machine (the snapshot's `resources`, bounded resources, board 3.13): the engine reads
   * each machine; a fixture says what it found. None: left out, as before the engine's first sweep.
   */
  resources?: MachineResources[];
  /** The model calls of no Item that wait for a model place (the snapshot's `callHolds`): a fixture says which. */
  callHolds?: CallHold[];
  /** The Items whose start is in flight (`itemViews[id].startInFlight`, D7, Ruling R14): the engine knows when its start is sent and its row has not shown; a fixture says which. */
  startsInFlight?: string[];
  /**
   * The Items whose rating the engine sends (`itemViews[id].ratingInFlight`, Ruling R48): a fixture says which, as this
   * fake engine runs no rater. Each still wants one only while unrated, and the pause or the usage hold rule holds it.
   */
  ratingsInFlight?: string[];
  /**
   * Whether each followed Worker's session runs a turn (`itemViews[id].session`, issue #102): the engine's agents poll
   * reads it; a fixture says which. Shown only while the Item has a Worker; an Item left out is not read.
   */
  sessions?: Record<string, SessionActivity>;
  /**
   * The Review desk's view of review items, by Item, over the fake engine's own (Start opened it, its read done): what
   * the engine's lane, quick read and change request rules derive (`fast_lane::lane`, `quick_read::reading`), which this
   * fake engine runs none of.
   */
  reviewViews?: Record<string, Partial<ReviewItemView>>;
  /**
   * The flows and My defaults the snapshot shows, as the engine computed them (`fixtures/flow-views.json`); none: the
   * case of the fixture's `flows` and `myDefaults` docs (`fixtureViews.ts`). A doc sent later changes no view.
   */
  flows?: FixtureFlows;
};

/**
 * The facts of a batch's report this fake engine cannot derive from its Items (P3 Task 6 reads them from the Items'
 * histories, the answer docs and the usage readings): the decisions, the sessions, the escalations, the usage peaks and
 * what was left behind. None given: nothing decided, no session, no usage read, nothing left behind.
 */
export type ReportFacts = Partial<Pick<BatchReport, "decisions" | "sessions" | "escalations" | "usage" | "leftBehind" | "byHand">>;

/** The engine's note on a `batchSettings` doc for a batch that is not booting, open or done (`views::NO_OPEN_BATCH`). */
export const NO_OPEN_BATCH = "no open batch has this id";

/** The fake's install output line, its device code and its sign-in addresses (D7: GitHub's device address exactly). */
const FAKE_INSTALL_LINE = "Downloading the installer…";
const FAKE_DEVICE_CODE = "ABCD-1234";
const GITHUB_DEVICE_URL = "https://github.com/login/device";

/** The copy-the-command texts this fake engine gives, as `tools::copy_command` would on Linux (C4; D7's sign-in recipes). */
const FAKE_COMMANDS: ToolCommand[] = [
  { tool: "claude", kind: "install", command: "curl -fsSL https://claude.ai/install.sh | bash" },
  { tool: "claude", kind: "signIn", command: "claude auth login --claudeai" },
  { tool: "gh", kind: "install", command: "https://github.com/cli/cli#installation" },
  { tool: "gh", kind: "signIn", command: "gh auth login --hostname github.com --web --git-protocol https --skip-ssh-key --scopes project" },
  { tool: "git", kind: "install", command: "sudo apt install git" },
];

/**
 * A host as this fake engine sends it: its proposal (P5-C6: the local machine proposed unticked once its probe found no
 * agent tool, with the engine's reason; the stored tick stays the user's) and its copy-the-command texts (`commands`,
 * `tools::copy_command`'s, Tasks 3 and 4), each kept when the host already carries one.
 */
function fakeHostFacts(view: HostView): HostView {
  const own = structuredClone(view);
  const noAgentTool = view.kind.type === "local" && view.probe !== null && view.probe.claude === null;
  const why = own.proposedWhy ?? (noAgentTool ? `${view.name} has no agent tool: install Claude Code to run agents here.` : undefined);
  return { ...own, proposed: own.proposed ?? !noAgentTool, ...(why !== undefined && { proposedWhy: why }), commands: own.commands ?? FAKE_COMMANDS };
}

/**
 * The engine's `host::clone_root` (D11, P5-R23, P5-R24), as this fake engine stands in for it: the first clone folder
 * the helper accepts (absolute, no `..` or `.`, under the home folder, under no hidden folder of it) that is not the
 * home folder itself, else `<home>/Repositories`; null with no home. Pinned to the engine by the shared golden cases
 * (`fixtures/clone-folder-cases.json`), which the engine's test reads too.
 */
export function fakeCloneFolder(roots: readonly string[], home: string | null): string | null {
  if (home === null) {
    return null;
  }
  const accepts = (root: string) => {
    const parts = root.split("/");
    const below = root.slice(home.length + 1).split("/");
    return root.startsWith(`${home}/`) && !parts.includes("..") && !parts.includes(".") && !below.some((part) => part.startsWith("."));
  };
  return roots.find(accepts) ?? `${home}/Repositories`;
}

/** The engine's note on a `batchSettings` doc for a done batch that asks more than its close (`views::BATCH_IS_DONE`). */
export const BATCH_IS_DONE = "the batch is done: it takes only close";

/**
 * The engine's `machine_setup::may_continue` (spec §5.3, Ruling P5-C6), as this fake engine stands in for it: one ticked
 * machine with Claude Code and the GitHub CLI, both signed in, and no ticked machine signed in to another GitHub account
 * (D5, each such machine's line first), and the machine the Tie All clones on (P5-R33). The HUD reads the snapshot's
 * answer and never computes it.
 */
function fakeFirstLaunch(hosts: readonly HostView[]): FirstLaunchView {
  const ticked = hosts.filter((view) => view.settings.agents);
  const why = ticked.flatMap((view) => (view.account.kind === "other" ? [`${view.name} is signed in to GitHub as @${view.account.login}; Jarvis uses @${view.account.workspace}.`] : []));
  const ready = ticked.some(({ probe, auth }) => probe?.claude != null && probe.gh !== null && auth?.claude.loggedIn === true && auth.gh.loggedIn);
  if (!ready) {
    why.push("One agent tool and one code host are needed.");
  }
  // `repo_setup::all_clones_on` for a repository no machine holds: the first ticked machine that takes a start.
  const clonesOn = ticked.find((view) => view.state.type !== "unreachable" && view.state.type !== "out-of-date")?.name ?? null;
  return { mayContinue: why.length === 0, why, clonesOn };
}

/** The engine's note on a second `setupPassed` (`machine_setup::ALREADY_PASSED`). */
const SETUP_HAD_PASSED = "setup had passed already";

/** The engine's note on a `changeFlow` past the Item's start (`commands::FLOW_IS_FIXED`). */
export const FLOW_IS_FIXED = "the flow is fixed once the Item started";

/** A fresh copy of `fixtures/<name>.json`. */
export function loadFixture(name: FixtureName): StripFixture {
  return structuredClone(FIXTURES[name]);
}

export type FixtureOptions = {
  /** The next request is refused with this code, without a commit. */
  failNext?: ErrorCode;
  /** The engine status a subscriber gets first; `ready` by default. */
  status?: EngineStatus;
  /** The gateway the fake engine starts with (its paired devices too); off with no device by default. */
  gateway?: GatewayView;
  /** A remote tab's paired device: the fake engine marks its approvals with it, as the gateway does. */
  device?: string;
};

/** The request kinds the fake answers only with a driver's reply (`setReply`): their answers are the engine's rules. */
export type CannedKind =
  | "flow.preview"
  | "flows.export"
  | "flows.history"
  | "flows.compare"
  | "flows.import"
  | "flows.restore"
  | "flows.save"
  | "prompt.get"
  | "gateway.pair"
  | "gateway.answer"
  | "remote.on"
  | "remote.off"
  | "remote.check";

/** A request's outcome; `asked` lists the Questions to notify about after the reply. */
type Outcome = { ok: true; result?: unknown; asked?: QuestionId[] } | { ok: false; error: ProtocolError };

type Queued = { req: string; handle: () => Outcome; resolve: (reply: Reply) => void };

const READY: EngineStatus = { state: "ready", message: null, stderrTail: [] };

/** The gateway of a first start, as the engine shows it: off on its default port, no device. */
export const GATEWAY_OFF: GatewayView = { enabled: false, port: 18765, listening: false, error: null, pairByItself: true, devicesChangeWhatRuns: false, changes: [], channel: "loopback", tailscale: { state: { kind: "missing" }, dnsName: null, login: null, tagged: false, serve: { kind: "off" } }, asks: [], devices: [] };

/** The fake engine's version, as the engine's snapshot carries its `Cargo.toml`'s. */
export const FIXTURE_ENGINE_VERSION = "0.0.0-fixture";

/** The engine's words for each model class (its `CliAgent::label`), as its snapshot carries them. */
export const FIXTURE_CLASSES: ClassLabels = { c1: "haiku", c2: "sonnet", c3: "opus", c4: "fable" };

/** The fake engine's first pairing code: the engine draws 8 random letters of its alphabet. */
export const FIXTURE_PAIRING_CODE = "ABCD2345";

/** The name the fake gateway gives a device that asks to pair (the engine's fixed lists, D6). */
export const FIXTURE_DEVICE_NAME = "Safari on iPhone";

/**
 * The pair screen of a remote tab on a fixture page (`?fixture=<name>&pair`), standing in for the
 * gateway's side of `WebTransport` once the join was refused (no join here): it waits for a code,
 * says why a text is no code or not the fake engine's, and links on `FIXTURE_PAIRING_CODE`, which
 * shows the HUD. No socket, no token. `outOfDate` starts it as a page the gateway closed for another
 * protocol (`?pair=out-of-date`), `scanned` with the code of the address (`?pair=scanned`: Pair makes
 * the ask, which waits for PAIR, `FIXTURE_DEVICE_NAME`), `linked` as a paired tab (a remote page
 * without `&pair`), which `forget()` signs out.
 */
export class FixturePairing implements PairingPort {
  #view: PairingView;
  readonly #listeners = new Set<() => void>();

  constructor({ outOfDate = false, linked = false, scanned = false }: { outOfDate?: boolean; linked?: boolean; scanned?: boolean } = {}) {
    this.#view = outOfDate
      ? { kind: "out-of-date" }
      : linked
        ? { kind: "linked" }
        : scanned
          ? { kind: "scanned", sending: false, problem: null }
          : { kind: "pairing", sending: false, problem: null };
  }

  pairScanned(): void {
    if (this.#view.kind === "scanned") {
      this.#set({ kind: "asked", name: FIXTURE_DEVICE_NAME });
    }
  }

  tryAgain(): void {
    if (this.#view.kind === "ended") {
      this.#set({ kind: "pairing", sending: false, problem: null });
    }
  }

  pairingView(): PairingView {
    return this.#view;
  }

  subscribePairing(listener: () => void): () => void {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  }

  pair(typed: string): void {
    const code = pairingCode(typed);
    if (code === null) {
      this.#set({ kind: "pairing", sending: false, problem: NOT_A_CODE });
    } else if (code === FIXTURE_PAIRING_CODE) {
      this.#set({ kind: "linked" });
    } else {
      this.#set({ kind: "pairing", sending: false, problem: pairRefusalText("wrong") });
    }
  }

  /** Signs out as `WebTransport.forget()` does: the code form, with no problem text. */
  forget(): void {
    this.#set({ kind: "pairing", sending: false, problem: null });
  }

  /** Shows `view` as the gateway's side would (a refusal, a code on its way): a fixture page's dev hook. */
  show(view: PairingView): void {
    this.#set(view);
  }

  #set(view: PairingView): void {
    this.#view = view;
    for (const listener of this.#listeners) {
      listener();
    }
  }
}

/**
 * An in-memory engine behind the shell, for development (`?fixture=<name>`) and tests.
 *
 * It keeps the engine's ordering: a request that commits raises `rev` by one, and its
 * snapshot frame goes out before its reply frame; a request that commits nothing replies at
 * the current `rev`. Requests are handled on a microtask, so a `restart()` right after a
 * `send` finds it pending. The inbox is sent whole, not sliced as the engine does.
 *
 * For the flows it is a thin fake (user-flow P6 Task 1, finding S-U1, Ruling P5-R43): a driver injects state
 * (`setFlows` with the engine's views of `fixtures/flow-views.json`, `setRepoFacts`), the inbox records what was sent
 * (a sent doc is listed, an answered Question is done), and a flow request gets the reply a driver set (`setReply`) or
 * `invalid` "the fixture has no reply for <kind>", never `ok`. No rule of `flow::verdicts`, `flow::refusal`,
 * `flow_file` or the settings refusals is restated in `ui/src/transport/`: the engine's tests pin each one.
 */
export class FixtureTransport implements Transport {
  readonly now: string;
  #generation = 1;
  #rev = 1;
  #hud: HudState;
  readonly #inbox: Map<string, InboxEntry>;
  /** The fixtures list no hosts: the fake engine starts with its local host, as the engine does. */
  #hosts: HostView[] = [structuredClone(LOCAL_HOST)];
  /** The WSL distros the engine found that no host names yet: none, as the fixtures run on no Windows. */
  #hostCandidates: HostCandidate[] = [];
  /** The desktop's ssh config aliases no host lists (D15): none, as the fixtures read no ssh config. */
  #sshAliases: string[] = [];
  /** What `github.repos` lists (C10, the engine's Task 6), newest push first: a driver sets it (`setGithubRepos`). */
  #githubRepos: RepoChoice[] = [];
  /** Each connected repository's live facts (D11, D13): its push right and its clones, by repository (`setRepoFacts`). */
  #repoFacts: Record<string, RepoFacts> = {};
  #github: GithubState = { state: "ok" };
  #gateway: GatewayView = structuredClone(GATEWAY_OFF);
  readonly #assets = new Map<string, { meta: AssetMeta; bytes: Uint8Array }>();
  #status: EngineStatus;
  #failNext: ErrorCode | null;
  /** The canned replies a driver set (`setReply`), newest last; a request of these kinds with none is `invalid`. */
  #replies: { kind: CannedKind; match: Record<string, unknown>; outcome: Outcome }[] = [];
  /** The message the next refusal of `failNext` carries; none: "injected failure". */
  #failMessage: string | null = null;
  /** When the fake engine took its newest doc, in ms: each doc it takes is stamped 1 ms after (its clock stands still at `now`). */
  #takenAt: number;
  readonly #device: string | null;
  /** The step strips the snapshot carries: the fixture's, as it gave them, and a driver's (`setStrips`); this fake engine never moves a step. */
  #strips: Record<string, StepStrip>;
  /** The flows and My defaults the snapshot shows: the fixture's case, or a driver's (`setFlows`). */
  #flows: FixtureFlows;
  /** The open issues `issues.list` searches, by repository: the fixture's (this fake engine reads no GitHub). */
  #issues: Record<string, FixtureIssue[]>;
  /** The project boards `source.preview` reads, by `owner/number`: the fixture's. */
  #boards: Record<string, FixtureBoard>;
  /** The open PRs that request the user's review, for the Reviews source's preview: the fixture's, or a driver's. */
  #reviewRequests: FixtureReviewRequest[];
  /** The facts of each batch's report the Items do not give, by batch: the fixture's (`reports`). */
  readonly #reportFacts: Record<string, ReportFacts>;
  /**
   * "What holds work now": the fixture's, or a driver's (`setHolds`); with neither, read from each Item's `next` as the
   * engine's `holds_now` reads its own lines (`fixtureHolds`). Each Item's `itemViews[id].waits` follows it.
   */
  #holds: HoldLine[] | null;
  /** The Items whose start is in flight: the fixture's, or a driver's (`setStartsInFlight`); this fake engine sends no start. */
  #startsInFlight: ReadonlySet<string>;
  /** The Items whose rating is sent: the fixture's, or a driver's (`setRatingsInFlight`); this fake engine runs no rater. */
  #ratingsInFlight: ReadonlySet<string>;
  #sessions: Readonly<Record<string, SessionActivity>>;
  /** The review views a fixture or a driver set (`setReviewViews`), over the fake engine's own. */
  #reviewViews: Readonly<Record<string, Partial<ReviewItemView>>>;
  /** Each Reviews batch's newest round a driver set (`setRounds`): this fake engine keeps no round of its own. */
  #rounds: Readonly<Record<string, RoundView>> = {};
  /** What the sweep found: the fixture's, or a driver's (`setResources`); null leaves the snapshot's `resources` out. */
  #resources: MachineResources[] | null;
  /** The model calls that wait for a model place: the fixture's, or a driver's (`setCallHolds`); left out while none. */
  #callHolds: CallHold[];
  readonly #listeners = new Set<(frame: RelayFrame) => void>();
  #queue: Queued[] = [];

  constructor(fixture: StripFixture, options: FixtureOptions = {}) {
    this.now = fixture.now;
    this.#strips = structuredClone(fixture.strips ?? {});
    this.#flows = structuredClone(fixture.flows ?? flowViewsOf(fixture.inbox));
    this.#issues = structuredClone(fixture.issues ?? {});
    this.#boards = structuredClone(fixture.boards ?? {});
    this.#reviewRequests = structuredClone(fixture.reviewRequests ?? []);
    this.#reportFacts = structuredClone(fixture.reports ?? {});
    this.#holds = fixture.holds === undefined ? null : structuredClone(fixture.holds);
    this.#startsInFlight = new Set(fixture.startsInFlight ?? []);
    this.#ratingsInFlight = new Set(fixture.ratingsInFlight ?? []);
    this.#sessions = { ...fixture.sessions };
    this.#reviewViews = structuredClone(fixture.reviewViews ?? {});
    this.#resources = fixture.resources === undefined ? null : structuredClone(fixture.resources);
    this.#callHolds = structuredClone(fixture.callHolds ?? []);
    this.#hud = structuredClone(fixture.hud);
    this.#inbox = new Map(fixture.inbox.map((entry) => [entry.id, structuredClone(entry)]));
    this.#takenAt = Math.max(0, ...fixture.inbox.map((entry) => Date.parse(entry.doneAt ?? "") || 0));
    this.#status = options.status ?? READY;
    this.#failNext = options.failNext ?? null;
    this.#device = options.device ?? null;
    this.#gateway = structuredClone(options.gateway ?? GATEWAY_OFF);
  }

  /** The number of the current engine child; `restart()` raises it. */
  get generation(): number {
    return this.#generation;
  }

  /** Like the shell's `engine_subscribe`: the current status, then the current snapshot. */
  subscribe(onFrame: (frame: RelayFrame) => void): () => void {
    this.#listeners.add(onFrame);
    onFrame(this.#frame({ kind: "engine", ...this.#status }));
    onFrame(this.#frame({ kind: "event", type: "snapshot", ...this.#snapshot() }));
    return () => {
      this.#listeners.delete(onFrame);
    };
  }

  send(request: Request): Promise<Reply> {
    return this.#enqueue(request.req, () => this.#handle(request));
  }

  putAsset(meta: AssetMeta, bytes: Uint8Array, req: string): Promise<Reply> {
    return this.#enqueue(req, () => this.#putAsset(meta, bytes.slice()));
  }

  getAsset(id: string): Promise<Blob> {
    const asset = this.#assets.get(id);
    if (!asset) {
      return Promise.reject(new Error(`not_found: no asset ${id}`));
    }
    return Promise.resolve(new Blob([asset.bytes.slice()], { type: asset.meta.contentType }));
  }

  /** Relays an engine status frame, as the shell's supervisor does. */
  emitStatus(status: EngineStatus): void {
    this.#status = status;
    this.#emit({ kind: "engine", ...status });
  }

  /** Merges a patch into the HUD state (the engine's `dev.apply`), commits and notifies. */
  apply(patch: unknown): void {
    const asked = this.#merge(patch);
    this.#commit();
    this.#notify(asked);
  }

  /** GitHub's state changes, a live fact: it raises `rev` and publishes, as the engine's `GithubChanged`. */
  setGithub(github: GithubState): void {
    this.#github = structuredClone(github);
    this.#commit();
  }

  /**
   * The gateway as the engine shows it, a live fact as its listener's report (`GatewayLive`): whether
   * it listens or why not, and the devices a browser paired meanwhile. It raises `rev` and publishes.
   */
  setGateway(gateway: GatewayView): void {
    this.#gateway = structuredClone(gateway);
    this.#commit();
  }

  /** What the engine answers each `flows.save` from now on (D19): a PR, the write guard's `held` lines, or a refusal. */
  setFlowsSave(outcome: Outcome): void {
    this.setReply("flows.save", outcome);
  }

  /**
   * What the engine answers each request of `kind` from now on (`flow.preview`, `flows.*`, `prompt.get`): the fake
   * reads no flow rule, so a driver gives the engine's answer. With `match`, only a request whose fields equal it (a
   * `prompt.get` of one step); the newest reply that matches wins.
   */
  setReply(kind: CannedKind, outcome: Outcome, match: Record<string, unknown> = {}): void {
    this.#replies.push({ kind, match: structuredClone(match), outcome: structuredClone(outcome) });
  }

  /** The flows and My defaults the engine shows from now on (`fixtures/flow-views.json`'s case, `flowCase`), at a new rev. */
  setFlows(flows: FixtureFlows): void {
    this.#flows = structuredClone(flows);
    this.#commit();
  }

  /** The engine refuses the next request with `code` and `message` (as the `failNext` option does for the first). */
  failNext(code: ErrorCode, message: string | null = null): void {
    this.#failNext = code;
    this.#failMessage = message;
  }

  /**
   * The hosts as the engine shows them, each with its live facts: a list another device set, or one
   * whose helpers this transport cannot run (a WSL distro, an SSH host that probed). It raises `rev`
   * and publishes.
   */
  setHosts(hosts: readonly HostView[]): void {
    this.#hosts = structuredClone([...hosts]);
    this.#commit();
  }

  /** The WSL distros the engine offers to add (Settings' Add WSL distro), a live fact: it raises `rev` and publishes. */
  setHostCandidates(candidates: readonly HostCandidate[]): void {
    this.#hostCandidates = structuredClone([...candidates]);
    this.#commit();
  }

  /** The desktop's ssh config aliases (D15, the first launch's "From your ssh config"), a live fact: it raises `rev` and publishes. */
  setSshAliases(aliases: readonly string[]): void {
    this.#sshAliases = [...aliases];
    this.#commit();
  }

  /** What the engine's `github.repos` lists (C10), newest push first; a request filters it by its query. */
  setGithubRepos(choices: readonly RepoChoice[]): void {
    this.#githubRepos = structuredClone([...choices]);
  }

  /** Connected repositories' live facts (D11, D13: the push right, each clone), a live fact: it raises `rev` and publishes. */
  setRepoFacts(facts: Record<string, RepoFacts>): void {
    this.#repoFacts = structuredClone(facts);
    this.#commit();
  }

  /** A host's connection changes, a live fact, as the engine's `HostChanged`; an unknown name changes nothing. */
  setHostState(name: string, state: HostState): void {
    const host = this.#hosts.find((listed) => listed.name === name);
    if (host) {
      host.state = structuredClone(state);
      this.#commit();
    }
  }

  /**
   * Whether a batch waits for the named host (`HostView.awaited`: a rating needs its clone, or
   * the start step's login wait is held by it), a live fact as the engine's `Live.awaited`; an
   * unknown name changes nothing.
   */
  setHostAwaited(name: string, awaited: boolean): void {
    const host = this.#hosts.find((listed) => listed.name === name);
    if (host) {
      host.awaited = awaited;
      this.#commit();
    }
  }

  /**
   * Docs the engine took, each with its `doneAt` and `note` (an answer it did not take, asked again), put in the
   * inbox as they are, for a driver to show a state the HUD alone cannot write. It raises `rev` and publishes.
   */
  take(entries: readonly InboxEntry[]): void {
    for (const entry of entries) {
      this.#inbox.set(entry.id, structuredClone(entry));
    }
    this.#commit();
  }

  /** The open issues `issues.list` finds from now on, by repository (GitHub's, a read: nothing commits). */
  setIssues(issues: Record<string, FixtureIssue[]>): void {
    this.#issues = structuredClone(issues);
  }

  /** The project boards `source.preview` reads from now on, by `owner/number` (GitHub's, a read: nothing commits). */
  setBoards(boards: Record<string, FixtureBoard>): void {
    this.#boards = structuredClone(boards);
  }

  /** The open PRs that request the user's review from now on (GitHub's search, a read: nothing commits). */
  setReviewRequests(requests: FixtureReviewRequest[]): void {
    this.#reviewRequests = structuredClone(requests);
  }

  /** Sets the Items whose start is in flight (a start's row showed: it leaves the set), as the engine says it, at a new rev. */
  setStartsInFlight(items: readonly string[]): void {
    this.#startsInFlight = new Set(items);
    this.#commit();
  }

  /** Sets whether each Item's session runs a turn, as the engine's agents poll last read it (issue #102), at a new rev. */
  setSessions(sessions: Readonly<Record<string, SessionActivity>>): void {
    this.#sessions = { ...sessions };
    this.#commit();
  }

  /** Sets review items' views as the engine derives them (the lane, a read that runs, whose move), at a new rev; the others keep the fake engine's own. */
  setReviewViews(views: Readonly<Record<string, Partial<ReviewItemView>>>): void {
    this.#reviewViews = structuredClone({ ...views });
    this.#commit();
  }

  /** Sets each Reviews batch's newest round as the engine's `review_round` derives it, at a new rev: its chip counts it. */
  setRounds(rounds: Readonly<Record<string, RoundView>>): void {
    this.#rounds = structuredClone({ ...rounds });
    this.#commit();
  }

  /** Sets the Items whose rating is sent (an answer that landed leaves the set), as the engine says it, at a new rev. */
  setRatingsInFlight(items: readonly string[]): void {
    this.#ratingsInFlight = new Set(items);
    this.#commit();
  }

  /** Sets "What holds work now", as the engine's `holds_now` would derive it (P3 Task 7), at a new rev. */
  setHolds(holds: readonly HoldLine[]): void {
    this.#holds = structuredClone([...holds]);
    this.#commit();
  }

  /** Sets what the sweep found on each machine (the snapshot's `resources`, board 3.13), at a new rev; null leaves it out. */
  setResources(resources: readonly MachineResources[] | null): void {
    this.#resources = resources === null ? null : structuredClone([...resources]);
    this.#commit();
  }

  /** Sets the model calls of no Item that wait for a model place (the snapshot's `callHolds`), at a new rev. */
  setCallHolds(holds: readonly CallHold[]): void {
    this.#callHolds = structuredClone([...holds]);
    this.#commit();
  }

  /** Items' step strips, as the engine derives them (a driver's: an Item of another flow, own steps); the others stay. */
  setStrips(strips: Readonly<Record<string, StepStrip>>): void {
    this.#strips = { ...this.#strips, ...structuredClone(strips) };
    this.#commit();
  }

  /** The inbox as the fake engine holds it, by id: what the HUD wrote, for a driver to read. */
  inbox(): InboxEntry[] {
    return [...this.#inbox.values()].toSorted((left, right) => compare(left.id, right.id)).map((entry) => structuredClone(entry));
  }

  /**
   * A new engine child: the pending requests fail with `engine_restarted` in the old
   * generation, then the new one starts at `rev` 1 with the state the store kept.
   */
  restart(): void {
    const pending = this.#queue;
    this.#queue = [];
    for (const entry of pending) {
      this.#reply(entry, { ok: false, error: { code: "engine_restarted", message: "the engine restarted" } });
    }
    this.#generation += 1;
    this.#rev = 1;
    this.#emit({ kind: "event", type: "snapshot", ...this.#snapshot() });
  }

  #enqueue(req: string, handle: () => Outcome): Promise<Reply> {
    return new Promise((resolve) => {
      this.#queue.push({ req, handle, resolve });
      queueMicrotask(() => this.#drain());
    });
  }

  #drain(): void {
    for (let entry = this.#queue.shift(); entry; entry = this.#queue.shift()) {
      const failure = this.#failNext;
      const message = this.#failMessage ?? "injected failure";
      this.#failNext = null;
      this.#failMessage = null;
      const before = this.#rev;
      const outcome = failure ? refused(failure, message) : entry.handle();
      this.#reply(entry, outcome, before);
    }
  }

  /** The snapshot when the request committed, then the reply, as the engine writes them. */
  #reply(entry: Queued, outcome: Outcome, before = this.#rev): void {
    if (this.#rev !== before) {
      this.#emit({ kind: "event", type: "snapshot", ...this.#snapshot() });
    }
    const reply: Reply = outcome.ok
      ? { req: entry.req, ok: true, rev: this.#rev, ...(outcome.result === undefined ? {} : { result: outcome.result }) }
      : { req: entry.req, ok: false, rev: this.#rev, error: outcome.error };
    this.#emit({ kind: "event", type: "reply", ...reply });
    if (outcome.ok && outcome.asked) {
      this.#notify(outcome.asked);
    }
    entry.resolve(reply);
  }

  #handle(request: Request): Outcome {
    switch (request.type) {
      case "hello":
        return request.protocol === PROTOCOL_VERSION
          ? { ok: true }
          : refused("protocol", `protocol ${request.protocol} is not ${PROTOCOL_VERSION}`);
      case "inbox.add":
        return this.#add(request.id, request.doc);
      case "inbox.withdraw":
        return this.#withdraw(request.id);
      case "asset.put":
        return this.#putAsset(request.asset, base64ToBytes(request.base64));
      case "asset.get": {
        const asset = this.#assets.get(request.id);
        return asset
          ? { ok: true, result: { contentType: asset.meta.contentType, base64: bytesToBase64(asset.bytes) } }
          : refused("not_found", `no asset ${request.id}`);
      }
      case "asset.delete": {
        const deleted = this.#assets.delete(request.id);
        if (deleted) {
          this.#rev += 1;
        }
        return { ok: true, result: { deleted } };
      }
      // The flow requests and a full prompt's text (user-flow P4): the engine's rules answer them, so the fake gives
      // the reply a driver set (`setReply`), and nothing commits. The engine's tests pin each rule.
      case "flow.preview":
      case "flows.export":
      case "flows.history":
      case "flows.compare":
      case "flows.import":
      case "flows.restore":
      case "flows.save":
      case "prompt.get":
        return this.#canned(request);
      case "hosts.set":
        return this.#setHosts(request.hosts);
      case "host.rescan":
        return this.#hosts.some((host) => host.name === request.name)
          ? { ok: true }
          : refused("not_found", `no host is named ${request.name}`);
      case "host.test":
        return hostTested(request.kind, request.settings);
      case "gateway.set":
        return this.#setGateway(request);
      // The Remote HUD's actions, its code and PAIR or DENY on a PAIR card (user-flow P6, D4, D5, D7): the engine's
      // rules answer them (Tailscale, its serve handler, the pair address, the asks), so the fake gives the reply a
      // driver set and changes no state; a driver shows what the engine would then show with `setGateway`.
      case "gateway.pair":
      case "gateway.answer":
      case "remote.on":
      case "remote.off":
      case "remote.check":
        return this.#canned(request);
      case "gateway.revoke":
        return this.#revoke(request.device);
      case "gateway.keep":
        return this.#keep(request.change);
      case "issues.list":
        return this.#listIssues(request);
      case "source.preview":
        return { ok: true, result: this.#preview(request.source) };
      // User-flow P5's installs and sign-ins (D6, D7), as the engine's Tasks 3 and 4 answer them.
      case "tool.install":
      case "tool.signIn":
        return this.#startTool(request.host, request.tool, request.type === "tool.install" ? "install" : "signIn");
      case "tool.code":
        return this.#toolCode(request.host, request.tool);
      case "tool.cancel":
        return this.#cancelTool(request.host, request.tool);
      // User-flow P5's Try again of a clone (D11) and Pick from GitHub (C10), as the engine's Tasks 5 and 6 answer them.
      case "repo.clone":
        return this.#cloneAgain(request.repo, request.host);
      case "github.repos":
        return this.#githubReposOf(request.query);
      case "dev.apply": {
        const asked = this.#merge(request.patch);
        this.#rev += 1;
        return { ok: true, asked };
      }
    }
  }

  /**
   * `repo.clone` (Try again, D11): desktop only; the repository connected and the machine one of its clones; the clone
   * reads `cloning` at once (a live fact). The fake clones nothing further: a driver sets what it ends as.
   */
  #cloneAgain(repo: string, host: string): Outcome {
    if (this.#device !== null) {
      return refused("invalid", "a clone is done at the desktop");
    }
    const connected = this.#connected(repo);
    const facts = connected === null ? undefined : this.#repoFacts[connected];
    const clone = facts?.clones.find((each) => each.host === host);
    if (connected === null || facts === undefined || clone === undefined) {
      return refused("invalid", `${repo} is not tied to ${host}`);
    }
    clone.state = { kind: "cloning" };
    this.#commit();
    return { ok: true };
  }

  /** `github.repos` (C10, P5-C2): desktop only; the set list, its names holding the query (any case), at most 100. */
  #githubReposOf(query: string | null): Outcome {
    if (this.#device !== null) {
      return refused("invalid", "github.repos is read at the desktop");
    }
    const wanted = query?.toLowerCase() ?? "";
    return { ok: true, result: this.#githubRepos.filter((each) => each.repo.toLowerCase().includes(wanted)).slice(0, 100) };
  }

  /** A connected repository by its name whatever its case; null when it is not connected. */
  #connected(repo: string): string | null {
    return Object.keys(this.#hud.repos ?? {}).find((name) => name.toLowerCase() === repo.toLowerCase()) ?? null;
  }

  /** The reply a driver set for `request` (`setReply`): the newest whose match holds; none is `invalid`, never `ok`. */
  #canned(request: Extract<Request, { type: CannedKind }>): Outcome {
    const fields = request as unknown as Record<string, unknown>;
    const set = this.#replies.findLast(({ kind, match }) => kind === request.type && Object.entries(match).every(([key, value]) => JSON.stringify(fields[key]) === JSON.stringify(value)));
    return set === undefined ? refused("invalid", `the fixture has no reply for ${request.type}`) : structuredClone(set.outcome);
  }

  /**
   * `issues.list` (D13) over the fixture's issues: a connected repository's open issues with the text in the title,
   * the label, the milestone and, with `assignedToMe`, the user's only; at most 50, `more` when more match. It commits
   * nothing. A repository that is not connected is refused, as the engine reads only a connected one.
   */
  #listIssues({ repo, search, assignedToMe, label, milestone }: Extract<Request, { type: "issues.list" }>): Outcome {
    const connected = this.#connected(repo);
    if (connected === null) {
      return refused("invalid", `not a connected repository: ${repo}`);
    }
    const words = search?.trim().toLowerCase() ?? "";
    const found = (this.#issues[connected] ?? []).filter(
      (issue) =>
        (words === "" || issue.title.toLowerCase().includes(words)) &&
        (!assignedToMe || issue.mine === true) &&
        (label === null || label.trim() === "" || issue.labels.includes(label.trim())) &&
        (milestone === null || milestone.trim() === "" || issue.milestone === milestone.trim()),
    );
    const result: IssueList = {
      issues: found.slice(0, MAX_LISTED_ISSUES).map(({ ref, title, labels, assignee }) => ({ ref, title, labels: [...labels], assignee })),
      more: found.length > MAX_LISTED_ISSUES,
    };
    return { ok: true, result };
  }

  /**
   * `source.preview` (D13, P3 Task 8's words) over the fixture's issues and boards: what Jarvis understood of `source`
   * and how many Items it covers, or why it is no source. It commits nothing.
   */
  #preview(source: Source): SourcePreview {
    const read = (understood: string, count: number, repo: string | null = null): SourcePreview => ({ understood, count, repo, error: null });
    const none = (what: string): SourcePreview => ({ understood: "", count: null, repo: null, error: `Not a source: ${what}. Give an issue, an epic, a board link or a label.` });
    switch (source.type) {
      case "epic": {
        const [repo = "", number = ""] = source.ref.split("#");
        const epic = this.#issues[repo]?.find((issue) => issue.ref === source.ref);
        const subIssues = epic?.subIssues?.length ?? 0;
        return epic ? read(`epic #${number} · ${counted(subIssues, "sub-issue")} in ${repo}`, subIssues, repo) : none(source.ref);
      }
      case "label": {
        const issues = this.#issues[source.repo];
        if (issues === undefined) {
          return none(source.repo);
        }
        const named = (text: string | undefined) => (text === undefined || text.trim() === "" ? null : text.trim());
        const what = [
          named(source.label) === null ? null : `label ${named(source.label)}`,
          named(source.milestone) === null ? null : `milestone ${named(source.milestone)}`,
          named(source.search) === null ? null : `"${named(source.search)}"`,
        ]
          .filter((part) => part !== null)
          .join(", ");
        const found = issues.filter(
          (issue) =>
            (source.label === undefined || issue.labels.includes(source.label)) &&
            (source.milestone === undefined || issue.milestone === source.milestone) &&
            (source.search === undefined || issue.title.toLowerCase().includes(source.search.toLowerCase())),
        );
        const open = counted(found.length, "open issue");
        return read(what === "" ? open : `${what} · ${open}`, found.length, source.repo);
      }
      case "iteration": {
        const board = this.#boards[source.project];
        return board ? read(`iteration ${board.iteration} · ${counted(board.items, "Item")}`, board.items) : none(source.project);
      }
      case "view": {
        const items = this.#boards[source.project]?.views?.[String(source.view)];
        return items === undefined ? none(`${source.project} view ${source.view}`) : read(`view ${source.view} of ${source.project} · ${counted(items, "Item")}`, items);
      }
      case "list": {
        if (source.refs.length === 0 || source.refs.some((ref) => !/^[^/#\s]+\/[^/#\s]+#\d+$/.test(ref))) {
          return none(source.refs.join(" "));
        }
        const repos = [...new Set(source.refs.map((ref) => ref.split("#")[0] ?? ""))];
        const [repo = null] = repos.length === 1 ? repos : [];
        const issues = counted(source.refs.length, "issue");
        return read(repo === null ? issues : `${issues} in ${repo}`, source.refs.length, repo);
      }
      case "reviews": {
        // The engine's `pick::reviews_preview`.
        const ready = this.#reviewRequests.filter((request) => request.draft !== true);
        return {
          ...read(ready.length === 1 ? "1 PR requests your review" : `${ready.length} PRs request your review`, ready.length),
          repos: new Set(ready.map((request) => request.repo)).size,
          drafts: this.#reviewRequests.length - ready.length,
          rows: ready.slice(0, REVIEW_PREVIEW_ROWS).map(({ repo, number, title, author }) => ({ repo, number, title, author })),
        };
      }
    }
  }

  /**
   * `gateway.set` stores what the request carries and restates no engine rule (Task 1, Ruling P5-R43): the HUD sends
   * the switch with every `gateway.set`, so one without it is refused by name, as a request with no canned reply is.
   * A field left out stays as stored (the section's Apply sends the switch alone). The fake engine has no listener:
   * nothing reports that it listens (a driver says so with `setGateway`); a set that carries the switch alone keeps
   * what the driver said.
   */
  #setGateway({ enabled, port, pairByItself, devicesChangeWhatRuns }: Extract<Request, { type: "gateway.set" }>): Outcome {
    if (pairByItself === undefined) {
      return refused("invalid", "the fixture has no reply for a gateway.set without pairByItself");
    }
    const listener = enabled === undefined && port === undefined ? {} : { listening: false, error: null };
    this.#gateway = {
      ...this.#gateway,
      enabled: enabled ?? this.#gateway.enabled,
      port: port ?? this.#gateway.port,
      pairByItself,
      devicesChangeWhatRuns: devicesChangeWhatRuns ?? this.#gateway.devicesChangeWhatRuns,
      ...listener,
    };
    this.#rev += 1;
    return { ok: true };
  }

  #revoke(device: string): Outcome {
    const devices = this.#gateway.devices.filter((listed) => listed.id !== device);
    if (devices.length === this.#gateway.devices.length) {
      return refused("not_found", "not found");
    }
    // Issue #10: the device's notices close; its changes stay in the history (the engine's `Gateway::revoke`).
    const changes = this.#gateway.changes.map((change) => (change.device === device ? { ...change, open: false } : change));
    this.#gateway = { ...this.#gateway, devices, changes };
    this.#rev += 1;
    return { ok: true };
  }

  /** Keep on a remote change's notice (issue #10): it closes; `not_found` with no open notice of that doc. */
  #keep(doc: string): Outcome {
    if (!this.#gateway.changes.some((change) => change.doc === doc && change.open)) {
      return refused("not_found", "not found");
    }
    this.#gateway = { ...this.#gateway, changes: this.#gateway.changes.map((change) => (change.doc === doc ? { ...change, open: false } : change)) };
    this.#rev += 1;
    return { ok: true };
  }

  #add(id: string, doc: InboxDoc): Outcome {
    // The engine's `InboxDoc::validate` (issue #35: a batch doc's `agentsAtOnce` is gone; an older HUD's is dropped).
    if (doc.kind === "addWork" && doc.refs.length === 0) {
      return refused("invalid", "Add work adds one issue at least");
    }
    if ((doc.kind === "repoSettings" || doc.kind === "repoSetup" || doc.kind === "flows") && !isRepoName(doc.repo)) {
      return refused("invalid", `not a repository: ${doc.repo}`);
    }
    // The engine's refusals of a `flows`, `myDefaults`, `settings`, `repoSettings` or `repoSetup` doc are its own
    // (`flow::refusal`, `InboxDoc::validate`, D17's remote rules): the fake takes each doc, and a driver that needs a
    // refusal sets it with `failNext(code, message)`.
    const bounds = this.#startRowRefusal(doc);
    if (bounds !== null) {
      return refused("invalid", bounds);
    }
    const existing = this.#inbox.get(id);
    if (existing) {
      return sameSubmission(existing, doc) ? { ok: true } : refused("exists", `${id} holds another doc`);
    }
    // The engine takes a `repoSettings` doc at once, a batch open or not, with no note (Ruling 3B-P1), and a
    // `settings` doc at once as `take_settings` does; the gateway marks a remote device's approval
    // with its name (`via`).
    let taken: InboxDoc = doc;
    if (doc.kind === "repoSettings" || doc.kind === "flows" || doc.kind === "myDefaults" || doc.kind === "repoSetup" || doc.kind === "settings") {
      // Taken at once, with no note; what it changes is the engine's (a driver shows it: `setFlows`, `apply`).
      taken = { ...doc, doneAt: this.#takeTime(), note: null };
    } else if (doc.kind === "approval" && this.#device !== null) {
      taken = { ...doc, via: this.#device };
    } else if (doc.kind === "newBatch") {
      // Taken at once: batch `b<k>` boots on its source (P3 Task 3's rule); a null name is the source's label.
      const batch = this.#bootBatch(doc);
      taken = { ...doc, doneAt: this.#takeTime(), note: null, batch };
    } else if (doc.kind === "batchSettings") {
      // Taken at once (P3 Task 6, Ruling R16): its batch's settings change, and a close closes it. The engine's inbox
      // slice keeps the newest taken `batchSettings` doc of each batch only (P3 Task 6), so its note is what the HUD shows.
      taken = { ...doc, doneAt: this.#takeTime(), note: doc.approveLane === true ? this.#askLaneCard(doc.batch) : this.#takeBatchSettings(doc) };
      for (const [other, entry] of this.#inbox) {
        if (entry.kind === "batchSettings" && entry.batch === doc.batch && entry.doneAt !== null) {
          this.#inbox.delete(other);
        }
      }
    } else if (doc.kind === "addWork") {
      // Taken at once (P3 Task 8's rule, D13): a loose Item for each issue the board does not hold yet.
      taken = { ...doc, doneAt: this.#takeTime(), note: null, items: doc.refs.map((ref) => this.#looseItemOf(ref)) };
      // A ref's picked flow (user-flow P4) is its Item's, as the engine's Add work takes it; none: the proposal's.
      for (const [ref, flow] of Object.entries(doc.flows ?? {})) {
        this.#setFlow(itemIdOf(ref.split("#")[0] ?? "", Number(ref.split("#")[1])), flow);
      }
    } else if (doc.kind === "request" && doc.type === "text" && doc.repo !== null) {
      // Words for a repository (Add work's Describe): Jarvis drafts an issue from them and asks its draft card (D12).
      const question = `${id}-draft`;
      const [title = "", ...rest] = doc.text.split("\n");
      this.#hud = {
        ...this.#hud,
        questions: {
          ...this.#hud.questions,
          [question]: { kind: "draft", item: null, request: id, repo: doc.repo, title: title.trim(), body: rest.join("\n").trim() || doc.text, doneWhen: [], askedAt: this.now },
        },
      };
      this.#inbox.set(id, { id, ...doc, doneAt: this.now, question });
      this.#rev += 1;
      return { ok: true, asked: [question] };
    } else if (doc.kind === "issueDraft") {
      // Taken at once: Create makes the issue and a loose Item of it; Continue a loose Item with no issue (D12).
      taken = { ...doc, doneAt: this.#takeTime(), note: null };
      this.#takeDraft(doc);
    } else if (doc.kind === "answer" && this.#hud.questions[doc.question]?.kind === "start") {
      // A start card's answer, taken at once (P3 Task 4's rule, D14): each changed row's model and machine hold for its
      // Item (`startOn`); Not now starts nothing and changes nothing. The fake starts no agent.
      taken = { ...doc, doneAt: this.#takeTime(), note: null };
      if (doc.answer === "Start") {
        this.#takeStartRows(this.#chosenRows(doc));
      }
    } else if (doc.kind === "command" && doc.type === "setupPassed") {
      // The first launch's end (D1, `machine_setup::take_setup_passed`), taken at once; a second is noted.
      const at = this.#takeTime();
      const passed = this.#hud.workspace.setupPassed !== undefined;
      taken = { ...doc, doneAt: at, note: passed ? SETUP_HAD_PASSED : null };
      if (!passed) {
        this.#hud = { ...this.#hud, workspace: { ...this.#hud.workspace, setupPassed: at } };
      }
    } else if (doc.kind === "command" && (doc.type === "pause" || doc.type === "resume")) {
      // The workspace's Pause and Resume (spec §5.6, D6), taken at once: the pause is set, or cleared.
      const at = this.#takeTime();
      taken = { ...doc, doneAt: at, note: null };
      this.#hud = { ...this.#hud, workspace: { ...this.#hud.workspace, paused: doc.type === "pause" ? { at } : null } };
    } else if (doc.kind === "command" && doc.type === "changeFlow" && doc.item !== null && doc.flow !== undefined) {
      // Change flow (board 5.14), taken at once: before the start the Item's flow changes; after it the engine's note.
      const item = this.#hud.items[doc.item];
      const before = item !== undefined && beforeTheStart(item);
      taken = { ...doc, doneAt: this.#takeTime(), note: before ? null : FLOW_IS_FIXED };
      if (before) {
        this.#setFlow(doc.item, doc.flow);
      }
    } else if (doc.kind === "command" && doc.type === "stopAgent" && doc.item !== null) {
      // Stop the agent (P3 Task 5, board 6.6), taken at once: the Item's Worker stops and the Item is blocked
      // "stopped by you", with Retry, in the engine's words (`fixtures/hud-lines.json`).
      taken = { ...doc, doneAt: this.#takeTime(), note: null };
      this.#stopAgent(doc.item);
    }
    this.#inbox.set(id, { id, ...taken });
    this.#rev += 1;
    return { ok: true };
  }

  /** When the fake engine takes a doc: `now`, or 1 ms after the doc it took before, so the doc sent last is the newest. */
  #takeTime(): string {
    this.#takenAt = Math.max(Date.parse(this.now), this.#takenAt + 1);
    return new Date(this.#takenAt).toISOString();
  }

  /**
   * The engine's `stopAgent` (P3 Task 5, `commands::stop_the_agent`): a live Worker stops (`failed`), and its Item is
   * `blocked` with the next line "stopped by you"; an Item whose agent does not run is left as it is.
   */
  #stopAgent(id: ItemId): void {
    const item = this.#hud.items[id];
    if (item?.worker?.state !== "working" && item?.worker?.state !== "blocked") {
      return;
    }
    this.#hud = { ...this.#hud, items: { ...this.#hud.items, [id]: { ...item, class: "blocked", worker: { ...item.worker, state: "failed" }, next: STOPPED_BY_YOU } } };
  }

  /**
   * The engine's D14 check of a start card's answer (P3 Task 4a, `gate::rows_refusal`): a row the answer keeps
   * (`#chosenRows`) whose Tier is outside its repository's floor and ceiling (or off the ladder), or whose machine holds
   * no clone of it, is `invalid`, one line per fault, a row's Tier line before its machine line:
   * `<item>: <tier> is outside <repo>'s models (<floor> to <ceiling>)`, `<item>: <host> holds no clone of <repo>`. A remote device may send `rows` (spec §10 rule 7: the
   * gateway's `admit` refuses none of them). Null for any other doc.
   */
  #startRowRefusal(doc: InboxDoc): string | null {
    if (doc.kind !== "answer" || this.#hud.questions[doc.question]?.kind !== "start") {
      return null;
    }
    const reasons = this.#chosenRows(doc).flatMap((row) => {
      const repo = this.#hud.items[row.item]?.repo ?? "";
      const { workerFloor, workerCeiling } = repoSettingsOf(repo, [...this.#inbox.values()]);
      const tier = row.tier !== null && (!STEPS.includes(row.tier as LadderStep) || STEPS.indexOf(row.tier as LadderStep) < STEPS.indexOf(workerFloor) || STEPS.indexOf(row.tier as LadderStep) > STEPS.indexOf(workerCeiling))
        ? [`${row.item}: ${row.tier} is outside ${repo}'s models (${workerFloor} to ${workerCeiling})`]
        : [];
      const host = row.host !== null && !this.#hosts.some((each) => each.name === row.host && each.clones.some((clone) => clone.repo === repo)) ? [`${row.item}: ${row.host} holds no clone of ${repo}`] : [];
      return [...tier, ...host];
    });
    return reasons.length > 0 ? reasons.join("\n") : null;
  }

  /**
   * The rows of a start card's answer a Start sets (the engine's `answers::chosen_rows`): those the card lists, counted
   * (in no other batch), and the answer keeps (not in its `leftOut`). Only these are checked and set.
   */
  #chosenRows(doc: Extract<InboxDoc, { kind: "answer" }>): readonly RowChoice[] {
    const question = this.#hud.questions[doc.question];
    const listed = new Set(question?.kind === "start" ? question.rows.filter((row) => row.inBatch === null).map((row) => row.item) : []);
    return (doc.rows ?? []).filter((row) => listed.has(row.item) && !(doc.leftOut ?? []).includes(row.item));
  }

  /** Sets each start row's model and machine on its Item (`startOn`, D14): the dispatch takes them first. */
  #takeStartRows(rows: readonly RowChoice[]): void {
    const items = { ...this.#hud.items };
    for (const row of rows) {
      const item = items[row.item];
      if (item) {
        items[row.item] = { ...item, startOn: { tier: row.tier, host: row.host } };
      }
    }
    this.#hud = { ...this.#hud, items };
  }

  /**
   * The engine's `lane_approval::ask` (board R.7): APPROVE n asks the confirm card `<batch>-approve-<k>` over the lane
   * rows that wait for it (the views say the lane: in it, not sending, not approved by itself), fixed at the ask; its
   * note instead while one is open or no row waits. Its line names no merge: the fake engine reads no flow's Merge step.
   */
  #askLaneCard(batch: BatchId): string | null {
    const cards = Object.entries(this.#hud.questions).filter(([id]) => id.startsWith(`${batch}-approve-`));
    if (cards.some(([id]) => [...this.#inbox.values()].every((entry) => !(entry.kind === "answer" && entry.question === id)))) {
      return "a confirm card of the fast lane is open: answer it first";
    }
    const rows = Object.entries(this.#hud.items).flatMap(([id, item]) => {
      const lane = this.#reviewViews[id]?.lane;
      return item?.batch === batch && item.requestedReview && lane?.inLane === true && !lane.sending && !lane.approvesByItself
        ? [{ item: id, repo: item.repo, n: Number(item.n), title: item.title, head: item.requestedReview.head }]
        : [];
    });
    if (rows.length === 0) {
      return "no row of the fast lane waits for APPROVE n";
    }
    const repos = new Set(rows.map((row) => row.repo)).size;
    const line =
      rows.length === 1
        ? "1 approval with no text goes to GitHub, in 1 repository, for the commit Jarvis read."
        : `${rows.length} approvals with no text go to GitHub, in ${repos} ${repos === 1 ? "repository" : "repositories"}, each for the commit Jarvis read.`;
    const id = `${batch}-approve-${cards.length + 1}`;
    const question: Question = {
      kind: "choice",
      item: null,
      question: `Approve ${rows.length} ${rows.length === 1 ? "PR" : "PRs"} in the fast lane?`,
      recommended: null,
      evidence: rows.map((row) => `${row.repo} #${row.n} ${row.title}`).join("\n"),
      options: ["Back", `Confirm ${rows.length}`],
      draft: null,
      lane: { rows, line },
      askedAt: this.now,
    };
    this.#hud = { ...this.#hud, questions: { ...this.#hud.questions, [id]: question } };
    return null;
  }

  /**
   * The engine's `take_batch_settings` with P3 Task 6's close: a booting or open batch takes the new agents at once and
   * rule for new Items; a close closes it, and every Item of it that has not ended (merged or skipped) leaves it, loose,
   * with the line `left <name>: closed` (Ruling R16: a started one goes on as loose work). A done batch takes a close
   * only (its Items stay in it, out of the hive; `BATCH_IS_DONE` for anything more). Any other batch is the note
   * `NO_OPEN_BATCH`; null: taken with no note.
   */
  #takeBatchSettings(doc: Extract<InboxDoc, { kind: "batchSettings" }>): string | null {
    const batch = this.#hud.workspace.batches[doc.batch];
    const live = batch?.state === "booting" || batch?.state === "open";
    if (batch?.state === "done" && !(doc.close && doc.newItems === null && doc.startAgain !== true)) {
      return BATCH_IS_DONE;
    }
    if (batch === undefined || !(live || batch.state === "done")) {
      return NO_OPEN_BATCH;
    }
    const at = this.now;
    const changed: Batch = {
      ...batch,
      ...(live && doc.newItems !== null ? { newItems: doc.newItems } : {}),
      ...(doc.close ? { state: "closed" as const, doneAt: batch.doneAt ?? at } : {}),
    };
    let items = this.#hud.items;
    if (doc.close) {
      items = Object.fromEntries(
        Object.entries(items).map(([id, item]) => {
          if (item?.batch !== doc.batch || hasEnded(item)) {
            return [id, item];
          }
          const loose = Object.fromEntries(Object.entries(item).filter(([key]) => key !== "batch")) as Item;
          return [id, { ...loose, history: { ...loose.history, [String(Date.parse(at))]: `left ${batch.name}: closed` } }];
        }),
      );
    }
    this.#hud = { ...this.#hud, items, workspace: { ...this.#hud.workspace, batches: { ...this.#hud.workspace.batches, [doc.batch]: changed } } };
    return null;
  }

  /**
   * Each batch's view (`batchViews`, the engine's `batch_report::counts`): its ended Items (merged, skipped, left blocked)
   * and those left blocked, and a growing source's open batch is all done for now when it holds Items and each ended.
   * This fake engine has no end card: a `blocked` Item of a done batch reads as left blocked (only the user's "Leave it
   * blocked" lets a batch end with one).
   */
  #batchViews(): Record<string, BatchView> {
    return Object.fromEntries(
      Object.values(this.#hud.workspace?.batches ?? {}).flatMap((batch) => {
        if (batch === undefined) {
          return [];
        }
        const outcomes = this.#workOf(batch).map(([, item]) => outcomeOf(item, batch));
        const ended = outcomes.filter((outcome) => outcome !== null).length;
        const grows = ["iteration", "label", "view", "reviews"].includes(batch.source.type);
        const round = this.#rounds[batch.id];
        // The Reviews batch is all done for now when its newest round ended (the engine's `review_round`).
        const allDone = batch.state === "open" && (round ? round.ended : grows && outcomes.length > 0 && ended === outcomes.length);
        return [[batch.id, { allDone, items: outcomes.length, ended, leftBlocked: outcomes.filter((outcome) => outcome === "blocked").length, ...(round ? { round } : {}) }]];
      }),
    );
  }

  /** Each Item of `batch` that is work, by its id: an epic's own Item is its source (the engine's `is_the_source`, R41). */
  #workOf(batch: Pick<Batch, "id" | "source">): [string, Item][] {
    const source = batch.source.type === "epic" ? batch.source.ref : null;
    return this.#itemsOf(batch.id).filter(([, item]) => `${item.repo}#${String(item.n)}` !== source);
  }

  /** Each Item of batch `id`, by its id. */
  #itemsOf(id: string): [string, Item][] {
    return Object.entries(this.#hud.items ?? {}).flatMap(([key, item]) => (item?.batch === id ? [[key, item] as [string, Item]] : []));
  }

  /**
   * The report of each done batch and each batch that is all done for now (board 6.3, P3 Task 6's `BatchReport`): its
   * rows and counts from its Items (merged, skipped, blocked), how long it ran, and the facts the fixture or a driver gave.
   */
  #reports(views: Record<string, BatchView>): Record<string, BatchReport> {
    return Object.fromEntries(
      Object.values(this.#hud.workspace?.batches ?? {}).flatMap((batch) => {
        if (batch === undefined || !(batch.state === "done" || views[batch.id]?.allDone)) {
          return [];
        }
        const rows = this.#workOf(batch).flatMap(([item, entry]): ReportRow[] => {
          const outcome = outcomeOf(entry, batch);
          if (outcome === null) {
            return [];
          }
          const pr = entry.pr ? { number: entry.pr.number, url: `https://github.com/${entry.repo}/pull/${entry.pr.number}` } : null;
          const reason = outcome === "blocked" && entry.next ? entry.next : null;
          return [{ item, title: entry.title, pr, outcome, reason, writes: [], ranOn: null, aboveLimit: false, tokens: 0, steps: [] }];
        });
        const count = (outcome: ReportOutcome) => rows.filter((row) => row.outcome === outcome).length;
        const end = batch.doneAt ? Date.parse(batch.doneAt) : Date.parse(this.now);
        const facts = this.#reportFacts[batch.id] ?? {};
        const report: BatchReport = {
          batch: batch.id,
          tookSecs: Math.max(0, Math.round((end - batch.beganAt) / 1000)),
          merged: count("merged"),
          skipped: count("skipped"),
          blocked: count("blocked"),
          closed: count("closed"),
          noPr: count("noPr"),
          decisions: facts.decisions ?? { starts: 0, plans: 0, qa: 0, merges: 0, medianWaitSecs: null },
          sessions: facts.sessions ?? 0,
          escalations: facts.escalations ?? 0,
          aboveLimit: 0,
          usage: facts.usage ?? null,
          tokens: rows.reduce((sum, row) => sum + row.tokens, 0),
          items: rows,
          leftBehind: facts.leftBehind ?? [],
          byHand: facts.byHand ?? [],
        };
        return [[batch.id, report]];
      }),
    );
  }

  /** Boots batch `b<k>` of a `newBatch` doc, `k` one past the highest so far, as the engine's `batch_ids`; its id. */
  #bootBatch(doc: Extract<InboxDoc, { kind: "newBatch" }>): string {
    const ids = Object.keys(this.#hud.workspace.batches).map((id) => Number(/^b(\d+)$/.exec(id)?.[1] ?? 0));
    const id = `b${Math.max(0, ...ids) + 1}`;
    const { source } = doc;
    const repos = source.type === "epic" ? [source.ref.split("#")[0] ?? ""] : source.type === "label" ? [source.repo] : source.type === "list" ? [...new Set(source.refs.map((ref) => ref.split("#")[0] ?? ""))] : [];
    const batch: Batch = {
      id,
      name: doc.name ?? sourceLabel(source),
      mark: sourceMark(source),
      source,
      iteration: null,
      state: "booting",
      newItems: doc.newItems,
      repos,
      beganAt: Date.parse(this.now),
    };
    this.#hud = { ...this.#hud, workspace: { ...this.#hud.workspace, batches: { ...this.#hud.workspace.batches, [id]: batch } } };
    return id;
  }

  /** The loose Item of an issue `<owner>/<repo>#<n>`: the board's own when it holds one, else a new one, unrated. */
  /** `item`'s flow becomes `flow` (a pick on Add work's chip, Change flow). */
  #setFlow(item: string, flow: string): void {
    const found = this.#hud.items[item];
    if (found) {
      this.#hud = { ...this.#hud, items: { ...this.#hud.items, [item]: { ...found, flow } } };
    }
  }

  #looseItemOf(ref: string): string {
    const [repo = "", number = ""] = ref.split("#");
    const n = Number(number);
    const id = itemIdOf(repo, n);
    if (!this.#hud.items[id]) {
      const title = (this.#issues[repo] ?? []).find((issue) => issue.ref === ref)?.title ?? `Issue #${n}`;
      this.#hud = { ...this.#hud, items: { ...this.#hud.items, [id]: { n, repo, title, source: "hud", class: "todo", worker: null, pr: null, next: "waits for its rating", history: {} } } };
    }
    return id;
  }

  /** The Item an `issueDraft` doc makes, set on its request: the new issue's (Create), or a request-born one (Continue). */
  #takeDraft(doc: Extract<InboxDoc, { kind: "issueDraft" }>): void {
    const request = this.#inbox.get(doc.request);
    if (request?.kind !== "request" || request.repo === null) {
      return;
    }
    const repo = request.repo;
    const taken = Object.values(this.#hud.items).filter((item) => item?.repo === repo && typeof item.n === "number").map((item) => Number(item?.n));
    const next = Math.max(0, ...taken, ...(this.#issues[repo] ?? []).map((issue) => Number(issue.ref.split("#")[1]))) + 1;
    const n = doc.create ? next : `req-${next}`;
    const id = doc.create ? itemIdOf(repo, next) : itemIdOf(repo, n);
    // The engine's rule (`issue_draft`, fix round 1, I6): either Item is titled with the draft's title; Continue keeps the
    // What and the Done when lines as the Item's engine-only request text, which the HUD never shows.
    const title = doc.title.trim();
    this.#hud = {
      ...this.#hud,
      items: { ...this.#hud.items, [id]: { n, repo, title, ...(doc.create ? {} : { type: "Request" }), source: "hud", class: "todo", worker: null, pr: null, next: "waits for its rating", history: {} } },
    };
    this.#inbox.set(doc.request, { ...request, item: id });
  }

  #withdraw(id: string): Outcome {
    const existing = this.#inbox.get(id);
    if (!existing) {
      return refused("not_found", `no inbox doc ${id}`);
    }
    if (!engineMayWithdraw(existing)) {
      return refused("taken", `${id} was taken`);
    }
    this.#inbox.delete(id);
    this.#rev += 1;
    return { ok: true };
  }

  #putAsset(meta: AssetMeta, bytes: Uint8Array): Outcome {
    this.#assets.set(meta.id, { meta: { ...meta }, bytes });
    this.#rev += 1;
    return { ok: true, result: { ...meta, sizeBytes: bytes.byteLength } };
  }

  /**
   * `hosts.set`: the list in its new order with its new settings. A host of the same name and kind
   * keeps its facts, as the engine keeps its helper; a new one connects and never gets further, as
   * this transport has no helpers. Nothing scans again, so a new clone folder has no scan result
   * yet. No list rules but agents at once's range: the HUD shows whatever reasons the engine gives.
   */
  #setHosts(hosts: HostConfig[]): Outcome {
    // The engine's `HostList` rule of P3 (Task 1): agents at once on a machine is 1 to 4.
    const out = hosts.filter(({ settings }) => settings.agentsAtOnce < 1 || settings.agentsAtOnce > 4);
    // D4 (P5-R3): only the local machine may be listed with its tick off; an untick removes a WSL or SSH machine.
    const unticked = hosts.filter(({ kind, settings }) => !settings.agents && kind.type !== "local");
    if (out.length > 0 || unticked.length > 0) {
      return refused(
        "invalid",
        [...out.map(({ name, settings }) => `${name}: agentsAtOnce must be 1 to 4, not ${settings.agentsAtOnce}`), ...unticked.map(({ name }) => `untick removes ${name}`)].join("\n"),
      );
    }
    this.#hosts = hosts.map(({ name, kind, settings }) => {
      const kept = this.#hosts.find((host) => host.name === name && sameJson(host.kind, kind));
      const facts = kept ?? { state: { type: "connecting" } as const, probe: null, auth: null, clones: [], cloneRoots: [], cloneFolder: null, awaited: false, actions: [], account: { kind: "none" } as const };
      const cloneFolder = fakeCloneFolder(settings.cloneRoots, facts.probe?.home ?? null);
      return { ...structuredClone(facts), cloneFolder, name, kind: structuredClone(kind), settings: structuredClone(settings) };
    });
    this.#rev += 1;
    return { ok: true };
  }

  /**
   * `tool.install` and `tool.signIn` (D6): desktop only, refused on a machine that is not ticked or while an action of
   * the tool runs there (`tools::may_act`); else the action starts, a live fact on the machine. A GitHub sign-in shows
   * its one-time code and the device address; Claude Code's waits for the code at once, with its sign-in address. Nothing runs: `dev.apply` and
   * `setHosts` move it on.
   */
  #startTool(name: string, tool: Tool, kind: ToolActionKind): Outcome {
    const host = this.#hosts.find((each) => each.name === name);
    if (host === undefined) {
      return refused("not_found", `no host is named ${name}`);
    }
    if (this.#device !== null) {
      return refused("invalid", "installs and sign-ins are done at the desktop");
    }
    if (!host.settings.agents) {
      return refused("invalid", `agents may not run on ${name}`);
    }
    if (host.actions.some((action) => action.tool === tool && (action.state.kind === "running" || action.state.kind === "waitsForCode"))) {
      return refused("invalid", `${tool} is busy on ${name}`);
    }
    const signIn = kind === "signIn";
    // Claude Code's sign-in is the engine's own fact, as data (final review C1): it waits for the code at once, with
    // the page's address in the same fact (`fixtures/samples/tool-action-claude-waits.json`, pinned by the engine).
    const action: ToolAction =
      signIn && tool === "claude"
        ? { ...(claudeWaits as ToolAction), startedAt: this.now }
        : {
            tool,
            kind,
            state: { kind: "running" },
            tail: signIn ? [] : [FAKE_INSTALL_LINE],
            code: signIn ? FAKE_DEVICE_CODE : null,
            url: signIn ? GITHUB_DEVICE_URL : null,
            startedAt: this.now,
          };
    host.actions = [...host.actions.filter((each) => each.tool !== tool), action];
    this.#rev += 1;
    return { ok: true };
  }

  /** `tool.code` (D7): the pasted code goes to the sign-in that waits for one, which runs on; the fake keeps no copy of it. */
  #toolCode(name: string, tool: Tool): Outcome {
    const action = this.#hosts.find((each) => each.name === name)?.actions.find((each) => each.tool === tool && each.state.kind === "waitsForCode");
    if (action === undefined) {
      return refused("not_found", `no sign-in of ${tool} waits for a code on ${name}`);
    }
    action.state = { kind: "running" };
    this.#rev += 1;
    return { ok: true };
  }

  /** `tool.cancel` (D6): the running action ends failed, "cancelled". */
  #cancelTool(name: string, tool: Tool): Outcome {
    const action = this.#hosts.find((each) => each.name === name)?.actions.find((each) => each.tool === tool && (each.state.kind === "running" || each.state.kind === "waitsForCode"));
    if (action === undefined) {
      return refused("not_found", `nothing of ${tool} runs on ${name}`);
    }
    action.state = { kind: "failed", reason: "cancelled" };
    this.#rev += 1;
    return { ok: true };
  }

  /** Merges `patch` into the HUD state; returns the ids of the Questions it added. */
  #merge(patch: unknown): QuestionId[] {
    // `apply` takes any patch, as the merge cases' partial states show; `dev.apply` in the
    // engine checks the merged state, this fake does not.
    const questionIds = (hud: HudState) => Object.keys((hud as Partial<HudState>).questions ?? {});
    const before = new Set(questionIds(this.#hud));
    this.#hud = mergePatch(this.#hud, patch) as HudState;
    return questionIds(this.#hud).filter((id) => !before.has(id));
  }

  #commit(): void {
    this.#rev += 1;
    this.#emit({ kind: "event", type: "snapshot", ...this.#snapshot() });
  }

  #notify(asked: QuestionId[]): void {
    for (const question of asked) {
      this.#emit({ kind: "event", type: "notify", question, title: this.#title(question) });
    }
  }

  #title(id: QuestionId): string {
    const question = this.#hud.questions[id];
    if (!question) {
      return id;
    }
    // As the engine's `Question::text`: a permission reads as its reason, else "<tool>: <command>".
    // A plan reads as its card's title.
    const text =
      question.kind === "permission"
        ? (question.reason ?? `${question.tool}: ${question.command}`)
        : question.kind === "plan"
          ? question.card.title
          : question.kind === "start"
            ? "Start these Items?"
            : question.kind === "draft"
              ? question.title
              : question.kind === "design"
                ? "Approve this design?"
                : question.kind === "flowFile"
                  ? `Use the flow file of ${question.repo}?`
                  : question.kind === "review"
                    ? "Review this PR?"
                    : question.question;
    const item = question.kind === "qa" || question.item === null ? undefined : this.#hud.items[question.item];
    return item ? `${item.title}: ${text}` : text;
  }

  #snapshot(): SnapshotFrame {
    const views = this.#batchViews();
    const repos = repoViews(this.#hud, this.#inbox.values()).map((view): RepoView => {
      const { shownAllowList, ...facts } = structuredClone(this.#repoFacts[view.repo] ?? ({} as Partial<RepoFacts>));
      return { ...view, ...facts, ...(shownAllowList !== undefined && { setup: { ...view.setup, allowList: { ...view.setup.allowList, value: shownAllowList } } }) };
    });
    const holds = this.#holds === null ? fixtureHolds(this.#hud, this.#hosts) : structuredClone(this.#holds);
    const ratings = ratingsOf(this.#hud, this.#ratingsInFlight, usageRulesOf(this.inbox()).holdAbove, Date.parse(this.now));
    return {
      rev: this.#rev,
      engineVersion: FIXTURE_ENGINE_VERSION,
      state: withStartsNow(ratings.hud, this.#hosts),
      // The wire's inbox: a `flows` or `myDefaults` doc travels with no prompt text (the rulings' cut 8, the engine's
      // `to_wire`), so the HUD reads a prompt back with `prompt.get`.
      inbox: this.inbox().map(withoutPromptText),
      // A paired device gets no install's or sign-in's code, address or output (P5-R34, the engine's `for_remote`).
      hosts: this.#hosts.map(fakeHostFacts).map((host) => (this.#device === null ? host : { ...host, actions: host.actions.map((action) => ({ ...action, code: null, url: null, tail: [] })) })),
      // The engine's proposal on each distro (D3, Ruling P5-C6): Jarvis ticks where its look found Claude Code.
      hostCandidates: this.#hostCandidates.map((candidate): HostCandidate => ({ ...structuredClone(candidate), proposed: candidate.proposed ?? candidate.hasClaude })),
      firstLaunch: fakeFirstLaunch(this.#hosts),
      // Desktop only, and left out when there are none (D15, P5-R16).
      ...(this.#device === null && this.#sshAliases.length > 0 && { sshAliases: [...this.#sshAliases] }),
      github: structuredClone(this.#github),
      gateway: structuredClone(this.#gateway),
      classes: { ...FIXTURE_CLASSES },
      // Each connected repository's flows, and each one the views name, as the engine computed them (`fixtureViews.ts`).
      flows: Object.fromEntries(
        [...new Set([...repos.map((view) => view.repo), ...Object.keys(this.#flows.repos)])].map((repo) => [repo, structuredClone(this.#flows.repos[repo] ?? this.#flows.other)]),
      ),
      myDefaults: structuredClone(this.#flows.myDefaults),
      repos,
      // The engine derives each Item's step strip (`domain::step_strip`); a fixture says which Items have one.
      strips: structuredClone(this.#strips),
      // Protocol 9's views: each Item's batch mark, whether its start is in flight (the fixture's, while its Worker works),
      // each batch's word and report (P3 Task 6's rules over the Items); the holds are the fixture's (P3 Task 7 derives them).
      // A merge case's state may hold no workspace: it reads as one with no batch.
      itemViews: Object.fromEntries(
        Object.entries(this.#hud.items ?? {}).map(([id, item]) => {
          const wait = holds.find((hold) => hold.item === id)?.wait;
          return [
            id,
            {
              batchMark: (item?.batch && this.#hud.workspace?.batches[item.batch]?.mark) || null,
              startInFlight: this.#startsInFlight.has(id) && item?.worker?.state === "working",
              // The engine leaves it out while false (`skip_serializing_if`).
              ...(ratings.inFlight.has(id) ? { ratingInFlight: true } : {}),
              ...(wait === undefined ? {} : { waits: wait }),
              ...(item?.worker && this.#sessions[id] !== undefined ? { session: this.#sessions[id] } : {}),
              // The Review desk: the fake engine runs no quick read and no Start, so a review item reads as one Start
              // opened, its read done; a head whose fork state the fixture did not say runs no code, as the engine's.
              ...(item?.requestedReview ? { review: { opened: true, reading: false, draftStale: false, headInFork: item.requestedReview.headInFork ?? true, ...this.#reviewViews[id] } } : {}),
            },
          ];
        }),
      ),
      batchViews: views,
      reports: this.#reports(views),
      holds,
      // The engine leaves both out while it has none (bounded resources).
      ...(this.#callHolds.length > 0 && { callHolds: structuredClone(this.#callHolds) }),
      ...(this.#resources !== null && { resources: structuredClone(this.#resources) }),
    };
  }

  #frame(frame: RelayPayload): RelayFrame {
    return { generation: this.#generation, frame };
  }

  #emit(frame: RelayPayload): void {
    const relayed = this.#frame(frame);
    for (const listener of this.#listeners) {
      listener(relayed);
    }
  }
}

/** `entry` as the snapshot's inbox carries it: a `flows` or `myDefaults` doc's layer with no prompt text. */
function withoutPromptText(entry: InboxEntry): InboxEntry {
  if (entry.kind === "flows") {
    return { ...entry, layer: scrubPrompts(entry.layer) };
  }
  return entry.kind === "myDefaults" && entry.flows !== undefined ? { ...entry, flows: scrubPrompts(entry.flows) } : entry;
}

/** The next line of an Item whose agent the user stopped (P3 Task 5): the engine's words, shared through `fixtures/hud-lines.json`. */
const STOPPED_BY_YOU = linesJson.stoppedByYou;

/**
 * A connected repository's live facts in the fake engine (D11, D13): its push right and its clones; and, as a driver
 * gives it, the allow list the engine shows (`shownAllowList`: Ask mode's baseline is the engine's `allow_list::shown`,
 * which this fake derives none of), else the list as stored.
 */
export type RepoFacts = Pick<RepoView, "access" | "clones"> & { shownAllowList?: AllowEntry[] };

/** The built-in Setup, each row's value (`fixtures/repo-setup.json`, the engine's too). */
const SETUP_DEFAULTS = setupDefaults.defaults as { [Row in SetupRow]: ResolvedSetup[Row]["value"] };

/**
 * The engine's `repo_views` for the fake engine: each connected repository (`hud.repos`) with its Setup, as the
 * engine's `setup_of` reads it: the built-in defaults under the entry's proposal once it is confirmed (a row it sets
 * keeps its source, `proposed` when it names none); a proposal not confirmed sets nothing. The newest taken
 * `repoSetup` doc of the repository lies over both: a row it sets, or clears (none), reads `setHere`. The allow list
 * is the list as stored (`storedAllowList`, Ruling R43): Ask mode's baseline is the engine's (`allow_list::shown`),
 * which a driver shows with a stored list that holds it.
 */
function repoViews(hud: HudState, inbox: Iterable<InboxEntry>): RepoView[] {
  const entries = [...inbox];
  return Object.entries(hud.repos ?? {}).flatMap(([repo, entry]) => {
    if (!entry) {
      return [];
    }
    const mine = newestMyDefaultsDoc(entries);
    const layer = entries.filter((each) => each.kind === "repoSetup" && each.doneAt !== null && each.repo.toLowerCase() === repo.toLowerCase()).toSorted(byTaking).at(-1);
    const setup = setupOver(entry.state === "confirmed" ? entry.proposal : null, layer?.kind === "repoSetup" ? layer.rows : null, mine);
    return [{ repo, state: entry.state, setup, storedAllowList: setup.allowList.value, noTests: entry.proposal?.noTests ?? false, hosts: [], access: null, clones: [] }];
  });
}

/**
 * A repository's Setup: the defaults, then My defaults' permission mode and allow list (D16), then the confirmed
 * proposal, then the newest taken `repoSetup` doc.
 */
function setupOver(proposal: SetupProposal | null, layer: RepoSetup | null, mine: Extract<InboxEntry, { kind: "myDefaults" }> | null = null): ResolvedSetup {
  const rows = (Object.keys(SETUP_DEFAULTS) as SetupRow[]).map((row) => {
    const set = layer?.[row] ?? null;
    if (set !== null || (layer?.cleared ?? []).includes(row)) {
      return [row, { value: set, source: { kind: "setHere" } }];
    }
    const proposed = proposal?.setup[row] ?? null;
    const own = row === "permissionMode" ? mine?.permissionMode : row === "allowList" ? mine?.allowList : undefined;
    return proposed !== null
      ? [row, { value: proposed, source: proposal?.sources[row] ?? { kind: "proposed" } }]
      : own !== undefined
        ? [row, { value: own, source: { kind: "myDefault" } }]
        : [row, { value: SETUP_DEFAULTS[row], source: { kind: "default" } }];
  });
  return Object.fromEntries(rows) as ResolvedSetup;
}

/** Whether an Item ended for its batch: merged or skipped (the engine's `leaves_on_close` says the rest leave on a close). */
/**
 * The engine's `StartRow.startsNow` on each batch's start card (Ruling R22, `dispatch::starts_now`), refreshed on each
 * snapshot as the engine refreshes an open card after each commit: in the Items' order (by id), a counted row that
 * follows no PR and does not resume (Ruling R37) starts now while its Item is `todo` and rated, has no working Worker, has no question first, its
 * batch is open or booting, and its row's machine has a place free (its `agentsAtOnce` less the working Workers on it,
 * every Item counted; issue #35: the one limit) and is not unreachable or out of date; nothing starts now while the
 * workspace is paused (P3 Task 7). A row that does not start says why (`waits`, Ruling R34): `paused`, `machineDown` or
 * `agent`. It counts every row as kept; the fake knows no usage-window
 * hold. A loose Item's card keeps its rows.
 */
/** The step the usage hold's line names for a rating (`pause::the_step_that_waits`: `Work::Rate` "rates"). */
const RATES = "rates";

/**
 * The ratings of `hud` as the engine's `carry::rating_in_flight` and `rules::usage_hold` read them, on a copy: each Item
 * of `sent` that still wants a rating (`todo`, `resume` or `in-review`, no Tier, no live Worker) is in flight, unless
 * the pause holds it, or the hold rule (`holdAbove`, null: off) holds it while a usage window is strictly above it and
 * resets after `now`. Then its `next` is the engine's line, `usage above <t> %: rates when usage drops`, which the
 * snapshot shows and "What holds work now" does not list (a call is no start); once the rule holds no more, the `next`
 * it had comes back (this fake keeps it in its own state).
 */
function ratingsOf(hud: HudState, sent: ReadonlySet<string>, holdAbove: number | null, now: number): { hud: HudState; inFlight: ReadonlySet<string> } {
  const copy = structuredClone(hud);
  const windows = [hud.workspace?.usage?.fiveHour, hud.workspace?.usage?.sevenDay];
  const holds = holdAbove !== null && windows.some((window) => window != null && Date.parse(window.resetsAt) > now && window.usedPercentage > holdAbove);
  const inFlight = new Set<string>();
  for (const id of sent) {
    const item = copy.items?.[id];
    const wants = item !== undefined && ["todo", "resume", "in-review"].includes(item.class) && item.tier == null && item.worker?.state !== "working";
    if (!wants || hud.workspace?.paused != null) {
      continue;
    }
    if (holds) {
      item.next = `${linesJson.usageAbove}${String(holdAbove)} %: ${RATES}${linesJson.whenUsageDrops}`;
    } else {
      inFlight.add(id);
    }
  }
  return { hud: copy, inFlight };
}

/** The engine's `next` leads of `Held::Accounts` (P5-C7) and `Held::Unticked` (`dispatch.rs`, `host.rs`). */
const ACCOUNTS_DISAGREE = "Machines are signed in to GitHub as ";
const AGENTS_MAY_NOT_RUN_ON = "waits: agents may not run on ";
/** The lead of `Held::CloneFailed`'s `next` (P5-R39): the engine holds such an Item until Try again. */
const CLONE_FAILED_ON = "clone failed on ";

/** The engine's lines of a machine's room and places (bounded resources, `fixtures/hud-lines.json`), in that order. */
const MACHINE_WAITS: readonly (readonly [string, "disk" | "memory" | "buildPlace" | "callPlace"])[] = [
  [linesJson.waitsForDisk, "disk"],
  [linesJson.waitsForMemory, "memory"],
  [linesJson.waitsForABuildPlaceOn, "buildPlace"],
  [linesJson.waitsForAModelPlaceOn, "callPlace"],
];

/**
 * The engine's `Held::Room` lines and its place waits (bounded resources): `disk`, `memory`, `buildPlace` or
 * `callPlace`; null for any other line.
 */
function roomWaitOf(line: string | null | undefined): "disk" | "memory" | "buildPlace" | "callPlace" | null {
  return MACHINE_WAITS.find(([lead]) => line?.startsWith(lead) === true)?.[1] ?? null;
}

function withStartsNow(hud: HudState, hosts: readonly HostView[]): HudState {
  // A merge case's state may hold no Questions: it stays as it is.
  if (hud.questions === undefined) {
    return hud;
  }
  const questions = Object.fromEntries(
    Object.entries(hud.questions).map(([id, question]) => {
      if (question?.kind !== "start" || question.batch === null) {
        return [id, question];
      }
      const batch = hud.workspace?.batches[question.batch];
      const live = batch?.state === "open" || batch?.state === "booting";
      const starts = new Set<string>();
      const waits = new Map<string, StartWait>();
      // P5-C7: while a ticked machine is on another GitHub account than the workspace's, every start waits.
      const accounts = hosts.some((host) => host.settings.agents && host.account.kind === "other");
      const unticked = new Set(hosts.filter((host) => !host.settings.agents).map((host) => host.name));
      const items = Object.values(hud.items ?? {});
      const down = new Set(hosts.filter((host) => host.state.type === "unreachable" || host.state.type === "out-of-date").map((host) => host.name));
      const machineFree = new Map(
        hosts.map((host) => [host.name, host.state.type === "unreachable" || host.state.type === "out-of-date" ? 0 : host.settings.agentsAtOnce - items.filter((item) => item?.worker?.state === "working" && item.worker.host === host.name).length]),
      );
      const paused = hud.workspace?.paused !== null && hud.workspace?.paused !== undefined;
      for (const row of question.rows.filter((each) => each.inBatch === null && each.follows === null && !each.resumes).toSorted((left, right) => left.item.localeCompare(right.item))) {
        const item = hud.items?.[row.item];
        const onMachine = row.host === null ? 1 : (machineFree.get(row.host) ?? 1);
        const ready = item?.class === "todo" && item.tier && item.worker?.state !== "working" && !row.questionFirst;
        // P5-R39: as the dispatch's `clone_hold`, an Item whose clone failed waits for Try again.
        const cloneFailed = item?.next?.startsWith(CLONE_FAILED_ON) === true;
        // Bounded resources: as the dispatch's `Held::Room`, its machine's room under a floor holds it (its line says which).
        const room = roomWaitOf(item?.next);
        const held = accounts || cloneFailed || room !== null || (row.host !== null && unticked.has(row.host));
        if (!paused && !held && live && onMachine > 0 && ready) {
          starts.add(row.item);
          if (row.host !== null && machineFree.has(row.host)) {
            machineFree.set(row.host, onMachine - 1);
          }
        } else if (paused) {
          waits.set(row.item, "paused");
        } else if (cloneFailed) {
          waits.set(row.item, "cloneFailed");
        } else if (ready && room !== null && !accounts && !(row.host !== null && unticked.has(row.host))) {
          waits.set(row.item, room);
        } else if (ready) {
          // As the engine's `dispatch::place`: the accounts first, then the machine's tick, then its place (down, or full).
          waits.set(row.item, accounts ? "otherAccount" : row.host !== null && unticked.has(row.host) ? "unticked" : row.host !== null && down.has(row.host) ? "machineDown" : "agent");
        }
      }
      return [
        id,
        {
          ...question,
          rows: question.rows.map((was) => {
            const row = { ...was, startsNow: starts.has(was.item) };
            delete row.waits;
            const wait = waits.get(row.item);
            return wait === undefined ? row : { ...row, waits: wait };
          }),
        },
      ];
    }),
  );
  return { ...hud, questions };
}

function hasEnded(item: Pick<Item, "class">): boolean {
  return item.class === "done" || item.class === "skipped";
}

/**
 * What an Item came to in its batch's report (the engine's `outcome_of`): merged, skipped, or left blocked; null: not
 * ended. This fake engine reads a `blocked` Item of a done batch as left blocked (it has no end card).
 */
function outcomeOf(item: Pick<Item, "class" | "pr">, batch: Pick<Batch, "state">): ReportOutcome | null {
  if (item.class === "done") {
    // Someone else closed its issue with no PR: closed, not merged (Ruling R41).
    return item.pr ? "merged" : "closed";
  }
  if (item.class === "skipped") {
    return "skipped";
  }
  return item.class === "blocked" && batch.state === "done" ? "blocked" : null;
}

/** The engine's `Source::label`: the name a batch of `source` gets when the user names none. */
function sourceLabel(source: Source): string {
  switch (source.type) {
    case "iteration":
      return `My iteration in ${source.project}`;
    case "epic":
      return `Epic ${source.ref}`;
    case "label":
      return `${source.label !== undefined ? `label ${source.label}` : source.milestone !== undefined ? `milestone ${source.milestone}` : source.search !== undefined ? `"${source.search}"` : "issues"} in ${source.repo}`;
    case "view":
      return `${source.project} view ${source.view}`;
    case "list":
      return source.refs.length === 1 ? (source.refs[0] ?? "") : `${source.refs.length} issues`;
    case "reviews":
      return "Reviews";
  }
}

/** The engine's `Source::mark` before its iteration is read: the batch's short mark under each of its cells (D4). */
function sourceMark(source: Source): string {
  switch (source.type) {
    case "iteration":
      return "IT";
    case "epic":
      return `E${source.ref.split("#")[1] ?? ""}`;
    case "label":
      return "L";
    case "view":
      return `V${source.view}`;
    case "list":
      return "LIST";
    case "reviews":
      return "R";
  }
}

/** `n` and the word for one, `s` added for any other number: the engine's `github::pick::counted`. */
function counted(n: number, one: string): string {
  return n === 1 ? `1 ${one}` : `${n} ${one}s`;
}

/** At most this many issues in one `issues.list` reply (the engine's cap, P3 Task 8). */
const MAX_LISTED_ISSUES = 50;

/** The engine's `ItemId` of Item `n` of `repo`: `acme/demo` and 102 give `acme-demo-102`; a request-born `req-3`, `acme-demo-req-3`. */
function itemIdOf(repo: string, n: number | string): string {
  return `${repo.replace("/", "-")}-${n}`;
}

function refused(code: ErrorCode, message: string): Outcome {
  return { ok: false, error: { code, message } };
}

/** The engine's `HostKind::refusal`, which `host.test` answers `invalid`. */
function hostKindRefusal(kind: HostConfig["kind"]): string | null {
  if (kind.type === "local") {
    return null;
  }
  const [what, name] = kind.type === "wsl" ? ["WSL distro", kind.distro] : ["SSH alias", kind.alias];
  if (name.trim() === "") {
    return `the ${what} is empty`;
  }
  if (name.startsWith("-")) {
    return `the ${what} starts with -: ${name}`;
  }
  return kind.type === "ssh" && /\s/.test(name) ? `the ${what} holds whitespace: ${name}` : null;
}

/**
 * `host.test`, with no host behind it: the alias `down` stops at reach with ssh's own line, as the
 * engine's stub `ssh` does, and any other host answers every step, with no clones as a warning
 * when it has no clone folders. It changes nothing, and so raises no `rev`.
 */
function hostTested(kind: HostConfig["kind"], settings: HostSettings): Outcome {
  const refusal = hostKindRefusal(kind);
  if (refusal !== null) {
    return refused("invalid", refusal);
  }
  const passed = (step: TestStepName, detail: string): TestStep => ({ step, ok: true, warn: false, detail });
  const result: HostTestResult =
    kind.type === "ssh" && kind.alias === "down"
      ? { steps: [{ step: "reach", ok: false, warn: false, detail: "ssh: connect to host down port 22: Connection refused" }], passed: false }
      : {
          steps: [
            passed("reach", "ssh connected"),
            passed("platform", "Linux x86_64"),
            passed("helper", "the helper answers"),
            passed("clock", "within 45 s of this machine's"),
            // The engine's words (`host::test_steps`, parity M2).
            passed("claude", "Claude Code 2.1.316"),
            passed("gh", "GitHub CLI 2.98.0"),
            passed("logins", "Claude Code and GitHub are signed in, GitHub as @reviewer-a"),
            settings.cloneRoots.length > 0 ? passed("clones", "1 clone found") : { step: "clones", ok: false, warn: true, detail: "no clones found" },
          ],
          passed: true,
        };
  return { ok: true, result };
}


function compare(left: string, right: string): number {
  return left < right ? -1 : left > right ? 1 : 0;
}

/**
 * The engine's `InboxDoc::may_withdraw`, restated for the fake engine: undone, or a rejected
 * request. Not the HUD's `mayWithdraw` (`model/request.ts`), which reads a request's view row to say
 * whether to offer Withdraw; this one judges the inbox doc itself.
 */
function engineMayWithdraw(entry: InboxEntry): boolean {
  const isRejectedRequest =
    entry.kind === "request" && entry.item === undefined && entry.question === undefined && entry.doneAt !== null;
  // A taken `addWork` doc with a note (board 4.1's FAILS) is dismissed as a rejected request is (P3 Task 8).
  const isNotedAddWork = entry.kind === "addWork" && entry.doneAt !== null && entry.note !== null;
  return entry.doneAt === null || isRejectedRequest || isNotedAddWork;
}

/** The engine's `InboxDoc::same_submission`: equal once the fields Jarvis writes are cleared. */
/**
 * "What holds work now" as the engine's `dispatch::holds_now` reads its own `next` lines (`fixtures/hud-lines.json`, which
 * the engine pins): a step the pause holds, then, with no live Worker, a free agent place (on a machine that is down:
 * `machineDown`), the batch's agents at once, the usage rules and the Setup. This fake engine's stand-in for the engine's
 * rule; the HUD itself reads only the result.
 */
function fixtureHolds(hud: HudState, hosts: readonly HostView[]): HoldLine[] {
  const usage = (line: string) =>
    line === linesJson.readsTheWindow ||
    line === linesJson.waitsForTheWindowCard ||
    line.startsWith(linesJson.waitsForTheWindow) ||
    (line.startsWith(linesJson.usageAbove) && (line.endsWith(linesJson.usageStartsWait) || line.endsWith(linesJson.newWorkWaits)));
  const holdOf = (item: Item, line: string): Pick<HoldLine, "wait" | "reason"> | null => {
    if (line.startsWith(linesJson.paused)) {
      return { wait: "paused", reason: line };
    }
    if (item.worker?.state === "working") {
      return null;
    }
    if (line.startsWith(linesJson.waitsOn)) {
      // Issue #30: another person's open work; the why and what ends the wait.
      return { wait: "person", reason: line.split(" · ").slice(0, 2).join(" · ") };
    }
    if (line.startsWith(ACCOUNTS_DISAGREE)) {
      return { wait: "otherAccount", reason: line };
    }
    if (line.startsWith(AGENTS_MAY_NOT_RUN_ON)) {
      return { wait: "unticked", reason: line };
    }
    if (line.startsWith(CLONE_FAILED_ON)) {
      return { wait: "cloneFailed", reason: line };
    }
    const room = roomWaitOf(line);
    if (room !== null) {
      return { wait: room, reason: line };
    }
    if (line.startsWith(linesJson.waitsForAPlaceOn)) {
      const name = line.slice(linesJson.waitsForAPlaceOn.length);
      const down = hosts.some((host) => host.name === name && host.state.type !== "ok" && host.state.type !== "connecting");
      return down ? { wait: "machineDown", reason: `${name} is down` } : { wait: "agent", reason: line };
    }
    if (usage(line)) {
      return { wait: "usage", reason: line };
    }
    return line === linesJson.waitsForTheSetup ? { wait: "setup", reason: line } : null;
  };
  return Object.entries(hud.items ?? {})
    .toSorted(([left], [right]) => (left < right ? -1 : left > right ? 1 : 0))
    .flatMap(([id, item]) => {
      const hold = item?.next ? holdOf(item, item.next) : null;
      return hold === null ? [] : [{ item: id, ...hold }];
    });
}

function sameSubmission(existing: InboxEntry, doc: InboxDoc): boolean {
  return sameJson(asSubmitted({ ...existing, id: undefined }), asSubmitted(doc));
}

function asSubmitted(doc: object): Record<string, unknown> {
  const submitted: Record<string, unknown> = { ...doc, doneAt: null, note: null };
  delete submitted.id;
  if (submitted.kind === "request") {
    delete submitted.item;
    delete submitted.question;
  }
  if (submitted.kind === "addWork") {
    delete submitted.items;
  }
  // The engine reads an answer without `clarify` as `clarify: false`.
  if (submitted.kind === "answer" && submitted.clarify === false) {
    delete submitted.clarify;
  }
  return submitted;
}

function sameJson(left: unknown, right: unknown): boolean {
  if (Array.isArray(left) || Array.isArray(right)) {
    return (
      Array.isArray(left) &&
      Array.isArray(right) &&
      left.length === right.length &&
      left.every((value, index) => sameJson(value, right[index]))
    );
  }
  if (isObject(left) && isObject(right)) {
    const keys = Object.keys(left).filter((key) => left[key] !== undefined);
    const otherKeys = Object.keys(right).filter((key) => right[key] !== undefined);
    return keys.length === otherKeys.length && keys.every((key) => sameJson(left[key], right[key]));
  }
  return Object.is(left, right);
}

export function base64ToBytes(base64: string): Uint8Array {
  return Uint8Array.from(atob(base64), (char) => char.charCodeAt(0));
}

function bytesToBase64(bytes: Uint8Array): string {
  return btoa(Array.from(bytes, (byte) => String.fromCharCode(byte)).join(""));
}
