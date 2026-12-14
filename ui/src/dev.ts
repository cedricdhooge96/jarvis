import type { HudParts } from "./boot";
import type { StepStrip } from "./protocol/generated/StepStrip";
import type { EngineStatus } from "./protocol/generated/EngineStatus";
import type { GithubState } from "./protocol/generated/GithubState";
import type { CallHold } from "./protocol/generated/CallHold";
import type { HoldLine } from "./protocol/generated/HoldLine";
import type { HostCandidate } from "./protocol/generated/HostCandidate";
import type { HostState } from "./protocol/generated/HostState";
import type { HostView } from "./protocol/generated/HostView";
import type { AssetMeta } from "./protocol/generated/AssetMeta";
import type { ReviewItemView } from "./protocol/generated/ReviewItemView";
import type { RoundView } from "./protocol/generated/RoundView";
import type { InboxEntry } from "./protocol/generated/InboxEntry";
import type { MachineResources } from "./protocol/generated/MachineResources";
import { fixedClock } from "./store/clock";
import type { GatewayView } from "./protocol/generated/GatewayView";
import { base64ToBytes, FIXTURE_NAMES, FixturePairing, FixtureTransport, loadFixture, type CannedKind, type FixtureBoard, type FixtureIssue, type FixtureReviewRequest, type RepoFacts } from "./transport/fixture";
import { flowCase } from "./transport/fixtureViews";
import type { RepoChoice } from "./protocol/generated/RepoChoice";
import type { ShellApi } from "./transport/shell";
import type { UpdateStatus } from "./model/settings/update";
import type { PairingPort, PairingView } from "./transport/web";

/**
 * What a browser driver drives on a `?fixture=` page (the e2e specs in `ui/e2e/`): the shell's
 * engine statuses, the engine's `dev.apply`, the live facts of GitHub, the hosts and the gateway,
 * and a read of the fake engine's inbox.
 */
export type DevHook = {
  /** Relays an engine status, as the shell's supervisor does. */
  emitStatus(status: EngineStatus): void;
  /** Merges a patch into the HUD state and commits it, as `dev.apply` does. */
  apply(patch: unknown): void;
  /** Sets GitHub's state, as the engine's GitHub client reports it. */
  setGithub(github: GithubState): void;
  /** Sets the hosts as the engine shows them, each with its live facts (`FixtureTransport.setHosts`). */
  setHosts(hosts: HostView[]): void;
  /** Sets the WSL distros the engine offers to add (`FixtureTransport.setHostCandidates`). */
  setHostCandidates(candidates: HostCandidate[]): void;
  /** Sets the desktop's ssh config aliases no host lists (`FixtureTransport.setSshAliases`, D15). */
  setSshAliases(aliases: string[]): void;
  /** What `github.repos` lists (`FixtureTransport.setGithubRepos`, C10): Pick from GitHub reads it. */
  setGithubRepos(choices: RepoChoice[]): void;
  /** Connected repositories' push right and clones (`FixtureTransport.setRepoFacts`, D11, D13). */
  setRepoFacts(facts: Record<string, RepoFacts>): void;
  /** The sign-in addresses the HUD asked the shell to open, oldest first (D7). */
  openedSignIns(): string[];
  /** Sets the named host's connection state, as its supervisor reports it. */
  setHostState(name: string, state: HostState): void;
  /** Sets whether a batch waits for the named host, as the engine's `Live.awaited` reports it. */
  setHostAwaited(name: string, awaited: boolean): void;
  /** Sets the gateway as the engine shows it: its listener's report and the paired devices. */
  setGateway(gateway: GatewayView): void;
  /** The fake engine's inbox: the docs the HUD wrote, as the engine stores them. */
  inbox(): InboxEntry[];
  /** Puts docs in the fake engine's inbox as it took them, `doneAt` and `note` kept (`FixtureTransport.take`). */
  take(entries: InboxEntry[]): void;
  /** Shows the pair screen in `view` (`&pair` pages only), as the gateway's answers would. */
  setPairing(view: PairingView): void;
  /** The open issues `issues.list` finds, by repository (`FixtureTransport.setIssues`): Add work's Pick issues reads them. */
  setIssues(issues: Record<string, FixtureIssue[]>): void;
  /** The project boards `source.preview` reads, by `owner/number` (`FixtureTransport.setBoards`): New batch's preview reads them. */
  setBoards(boards: Record<string, FixtureBoard>): void;
  /** The open PRs that request the user's review (`FixtureTransport.setReviewRequests`): the Reviews source's preview reads them. */
  setReviewRequests(requests: FixtureReviewRequest[]): void;
  /** What holds work now, as the engine's `holds_now` derives it (`FixtureTransport.setHolds`): board 5.16's list reads it. */
  setHolds(holds: HoldLine[]): void;
  /** What the sweep found on each machine (`FixtureTransport.setResources`, bounded resources): board 3.13's panel reads it; null leaves it out. */
  setResources(resources: MachineResources[] | null): void;
  /** The model calls of no Item that wait for a model place (`FixtureTransport.setCallHolds`): the resource panel lists them. */
  setCallHolds(holds: CallHold[]): void;
  /** The Items whose start is in flight (`FixtureTransport.setStartsInFlight`, Ruling R14): a start that landed leaves it. */
  setStartsInFlight(items: string[]): void;
  /** Review items' views as the engine derives them (`FixtureTransport.setReviewViews`, the Review desk): the desk's parts read them. */
  setReviewViews(views: Record<string, Partial<ReviewItemView>>): void;
  /** The Items whose rating is sent (`FixtureTransport.setRatingsInFlight`, Ruling R48): an answer that landed leaves it. */
  setRatingsInFlight(items: string[]): void;
  /** Each Reviews batch's newest round (`FixtureTransport.setRounds`, the Review desk): its chip counts it. */
  setRounds(rounds: Record<string, RoundView>): void;
  /** Sets Items' step strips as the engine derives them (`FixtureTransport.setStrips`): board 5.14's strip of a flow reads them. */
  setStrips(strips: Record<string, StepStrip>): void;
  /** What each `flows.save` answers from now on (`FixtureTransport.setFlowsSave`): a PR, the write guard's lines, or the engine's refusal. */
  setFlowsSave(outcome: Parameters<FixtureTransport["setFlowsSave"]>[0]): void;
  /** What each request of a flow kind answers from now on (`FixtureTransport.setReply`): the engine's answer, as a spec gives it. */
  setReply(reply: { kind: CannedKind; outcome: Parameters<FixtureTransport["setReply"]>[1]; match?: Record<string, unknown> }): void;
  /** Shows the flows and My defaults of the case `name` of `fixtures/flow-views.json` (`FixtureTransport.setFlows`). */
  setFlowCase(name: string): void;
  /** What the shell's next `update_check` answers (About checks once when it opens): board 7.3's lines read it. */
  setUpdate(status: UpdateStatus): void;
  /** Stores an asset in the fake engine, as the engine stores one (issue #67: an automated QA run's screenshot). */
  putAsset(asset: { meta: AssetMeta; base64: string }): void;
};

declare global {
  interface Window {
    __jarvisDev?: DevHook;
  }
}

/** Where a fixture page's desktop says its data lives (About), as Tauri's app data folder on Linux. */
const FIXTURE_DATA_DIR = "/home/reviewer-a/.local/share/dev.jarvis.hud";

/** A fixture page's HUD, and in the remote role its pair screen. */
export type FixtureStartup = { parts: HudParts; pairing: PairingPort | null };

/**
 * The HUD on an in-memory engine seeded from `fixtures/<name>.json`, its clock pinned to the
 * fixture's `now`, with a stand-in shell (Restart restarts the fake engine),
 * and `window.__jarvisDev` to drive both. `main.tsx` imports this module only behind
 * `import.meta.env.DEV`, so a release build carries none of it (`npm run check:dist`).
 *
 * `?role=remote` mounts it as a remote tab of the gateway (no shell, Ruling RB-11), paired: its
 * `FixturePairing` starts linked, and the tab's sign-out shows the pair screen. `?pair` (remote too)
 * shows the pair screen first, which links on the fake engine's code (`FixturePairing`);
 * `?pair=out-of-date` shows it as a page the gateway closed for another protocol, `?pair=scanned` with the code of
 * the address (board 7.5).
 * A bare `?fixture=<name>` is the desktop.
 */
export function fixtureStartup(fixtureName: string, params: URLSearchParams = new URLSearchParams()): FixtureStartup {
  const name = FIXTURE_NAMES.find((known) => known === fixtureName);
  if (name === undefined) {
    throw new Error(`no fixture "${fixtureName}"; known: ${FIXTURE_NAMES.join(", ")}`);
  }
  const fixture = loadFixture(name);
  const pairs = params.has("pair");
  const remote = pairs || params.get("role") === "remote";
  // A remote tab is a paired device's: the fake engine marks its approvals with the device, as the gateway does.
  const transport = new FixtureTransport(fixture, remote ? { device: "Phone" } : {});
  // A remote tab always has a pairing, so its sign-out has one to forget: linked unless `&pair`.
  const pairing = remote ? new FixturePairing({ outOfDate: params.get("pair") === "out-of-date", scanned: params.get("pair") === "scanned", linked: !pairs }) : null;
  let fixtureNotifications = true;
  const openedSignIns: string[] = [];
  let update: UpdateStatus = { state: "upToDate", current: "0.2.0" };
  const shell: ShellApi = {
    // As the shell's `engine_restart`: a new engine child, which reports starting, then ready.
    restartEngine: () => {
      transport.emitStatus({ state: "starting", message: null, stderrTail: [] });
      transport.restart();
      transport.emitStatus({ state: "ready", message: null, stderrTail: [] });
      return Promise.resolve();
    },
    // As the shell's `app_quit`: the engine stops; a page cannot close its own tab, so it stays stopped.
    quit: () => {
      transport.emitStatus({ state: "stopped", message: "Jarvis quit.", stderrTail: [] });
      return Promise.resolve();
    },
    // As the shell's `app_about` on Linux: Tauri's app data folder and the log plugin's file in it.
    about: () => Promise.resolve({ dataDir: FIXTURE_DATA_DIR, logPath: `${FIXTURE_DATA_DIR}/logs/Jarvis.log` }),
    // A fixture has no OS notification, so no click.
    onNotificationClick: () => () => {},
    // A fixture page has no window of the shell's: the page's own visibility counts alone.
    onWindowView: () => () => {},
    // As the shell's `prefs.json` choice: on, kept for the page's life.
    notifications: () => Promise.resolve(fixtureNotifications),
    setNotifications: (on) => {
      fixtureNotifications = on;
      return Promise.resolve();
    },
    // A browser's paste carries its picture in the event: the fixture's clipboard holds none for the shell to read.
    clipboardImage: () => Promise.resolve(null),
    // A fixture reads no GitHub: its app is up to date (unless `setUpdate` says otherwise), with nothing to install.
    updateCheck: () => Promise.resolve(update),
    updateInstall: () => Promise.reject("a fixture installs nothing"),
    // A fixture page opens no browser: the address is kept for a test to read (`window.__jarvisDev.openedSignIns`).
    openSignIn: (url) => {
      openedSignIns.push(url);
      return Promise.resolve();
    },
  };
  window.__jarvisDev = {
    emitStatus: (status) => transport.emitStatus(status),
    apply: (patch) => transport.apply(patch),
    setGithub: (github) => transport.setGithub(github),
    setHosts: (hosts) => transport.setHosts(hosts),
    setHostCandidates: (candidates) => transport.setHostCandidates(candidates),
    setGithubRepos: (choices) => transport.setGithubRepos(choices),
    setRepoFacts: (facts) => transport.setRepoFacts(facts),
    setSshAliases: (aliases) => transport.setSshAliases(aliases),
    openedSignIns: () => [...openedSignIns],
    setHostState: (name, state) => transport.setHostState(name, state),
    setHostAwaited: (name, awaited) => transport.setHostAwaited(name, awaited),
    setGateway: (gateway) => transport.setGateway(gateway),
    inbox: () => transport.inbox(),
    take: (entries) => transport.take(entries),
    setIssues: (issues) => transport.setIssues(issues),
    setBoards: (boards) => transport.setBoards(boards),
    setReviewRequests: (requests) => transport.setReviewRequests(requests),
    setHolds: (holds) => transport.setHolds(holds),
    setResources: (resources) => transport.setResources(resources),
    setCallHolds: (holds) => transport.setCallHolds(holds),
    setStrips: (strips) => transport.setStrips(strips),
    setFlowsSave: (outcome) => transport.setFlowsSave(outcome),
    setReply: ({ kind, outcome, match }) => transport.setReply(kind, outcome, match),
    setFlowCase: (name) => transport.setFlows(flowCase(name)),
    setStartsInFlight: (items) => transport.setStartsInFlight(items),
    setReviewViews: (views) => transport.setReviewViews(views),
    setRatingsInFlight: (items) => transport.setRatingsInFlight(items),
    setRounds: (rounds) => transport.setRounds(rounds),
    putAsset: ({ meta, base64 }) => {
      void transport.putAsset(meta, base64ToBytes(base64), `dev-asset-${meta.id}`);
    },
    setUpdate: (status) => {
      update = status;
    },
    setPairing: (view) => {
      if (!pairing) {
        throw new Error("no pair screen: open the page with &role=remote or &pair");
      }
      pairing.show(view);
    },
  };
  return {
    parts: {
      transport,
      clock: fixedClock(fixture.now),
      shell: remote ? null : shell,
      onForget: pairing ? () => pairing.forget() : null,
    },
    pairing,
  };
}
