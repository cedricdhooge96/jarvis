// A bare `jarvis-engine` for the gateway e2e (Ruling RB-14): the real engine on the fakes, its
// stdin and stdout held here as the shell holds them, its gateway serving the production build
// of `ui/dist` to a real browser. No Tauri, no Vite.
//
// The machine is `e2e-app`'s (its `buildSite`, `startFakeGithub` and `killFakeWorkers`): the fake
// GitHub on the recorded acme board, a stub `gh`, temp clones, and the fake `claude` with a
// `CLAUDE_CONFIG_DIR` of its own that trusts every clone. The engine's `HOME` is a temp folder.
// Its `tailscale` is `fake-tailscale` (user-flow P6, D16), its state in the site's `tailnet/`
// folder: `remote.on` makes the fake serve the gateway's socket through the fake's proxy, a
// loopback port Chromium reaches by the fake DNS name (`TAILNET_HOST`, mapped to 127.0.0.1 by
// the config's `--host-resolver-rules`).
import { execFileSync, spawn, type ChildProcess } from "node:child_process";
import { createHash } from "node:crypto";
import { cpSync, createWriteStream, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, renameSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { PROTOCOL_VERSION } from "../src/protocol/version.ts";
// @ts-expect-error -- e2e-app's support is plain JavaScript with no types: typed below.
import * as support from "../../e2e-app/support.mjs";

/** What this harness takes of `e2e-app/support.mjs`: one copy of the stub `gh`, the clones and the fakes' handling. */
const { buildSite, killFakeWorkers, startFakeGithub } = support as {
  buildSite(dir: string, repos: string[]): { ghPath: string; cloneRoots: Record<string, string> };
  killFakeWorkers(config: string): number[];
  startFakeGithub(binary: string, fixtures: string): Promise<{ child: ChildProcess; url: string }>;
};

/** The repository's root. */
export const REPO = fileURLToPath(new URL("../..", import.meta.url));
const DEBUG = resolve(REPO, "target", "debug");
/** The engine and the fakes, as `cargo build -p jarvis-engine -p testkit --bins` leaves them. */
export const BINARIES = {
  engine: join(DEBUG, "jarvis-engine"),
  fakeGithub: join(DEBUG, "fake-github"),
  fakeClaude: join(DEBUG, "fake-claude"),
  fakeTailscale: join(DEBUG, "fake-tailscale"),
};

/** The fake tailnet's DNS name for the desktop (`testkit::tailscale::State`'s default, no last dot). */
export const TAILNET_HOST = "desk.tail-example.invalid";
/** The desktop's own Tailscale login on the fake (its default). */
export const TAILNET_LOGIN = "user@example.invalid";
/** The desktop's own Tailscale address on the fake (its default's first). */
export const DESKTOP_IP = "100.64.0.1";
/** Each site's temp folder starts so (`makeSite`); the global setup ends a dead run's proxies by it. */
export const SITE_PREFIX = "jarvis-gateway-";
/** The pid of the process that made a site, in its folder: a sweep leaves a living run's alone. */
const OWNER_FILE = "owner.pid";
/** The production build the gateway serves (`npm --prefix ui run build`). */
export const WEB_ROOT = join(REPO, "ui", "dist");

/** The engine's protocol, which an engine test holds equal to the HUD's. */
export const PROTOCOL = PROTOCOL_VERSION;

/** The repositories of the recorded acme board (`fixtures/github/project-acme-7-*`), each with a clone. */
const CLONED = ["acme/demo", "acme/api"];
/** The local host's name in the store, as `e2e-app/scenarios.mjs` names it. */
const LOCAL_HOST = "This machine";

/** How long a frame or a state may take before a wait fails. */
const WAIT = 30_000;

// What the engine sends on stdout (`docs/hud-contract.md`), as far as the spec reads it.
/** A Question; a start card (`kind: "start"`) names its `batch` (null for a loose Item's) and its `rows`. */
export type Question = {
  kind: string;
  item?: string | null;
  askedAt: string;
  options?: string[];
  question?: string;
  draft?: string;
  batch?: string | null;
  rows?: { item: string }[];
};
export type Item = { history?: Record<string, string>; worker?: { id?: string | null; state?: string } | null };
/** An inbox slice entry (`InboxEntry`): a doc with its `id`; a taken `newBatch` doc names the `batch` it made. */
export type InboxDoc = { id: string; kind: string; question?: string; doneAt: string | null; note: string | null; via?: string; batch?: string | null };
/** A paired device as the snapshot lists it; `connected` while it holds a socket. */
export type Device = { id: string; name: string; pairedBy: "code" | "itself"; connected: boolean };
/** A device that waits for PAIR (`PairingAskView`): no code. */
export type Ask = { id: string; name: string; askedAt: string; expiresAt: string };
export type Snapshot = {
  type: "snapshot";
  rev: number;
  state: { workspace: { batches: Record<string, { state: string }> }; items: Record<string, Item>; questions: Record<string, Question> };
  /** The inbox slice, ordered by id. */
  inbox: InboxDoc[];
  /** The machines, in order: what `hosts.set` sends back whole (the local machine first). */
  hosts: { name: string; kind: unknown; settings: Record<string, unknown> }[];
  gateway: {
    enabled: boolean;
    port: number;
    listening: boolean;
    error: string | null;
    pairByItself: boolean;
    channel: "socket" | "loopback";
    tailscale: { state: string; dnsName: string | null; login: string | null; tagged: boolean; serve: { kind: string; url?: string } };
    asks: Ask[];
    devices: Device[];
  };
};

/** The doc `id` in `snapshot`'s inbox slice, or undefined. */
export function docOf(snapshot: Snapshot, id: string): InboxDoc | undefined {
  return snapshot.inbox.find((doc) => doc.id === id);
}
export type Reply = { type: "reply"; req: string; ok: boolean; rev: number; result?: unknown; error?: { code: string; message: string } };

/** A port the OS has free right now. */
export function freePort(): Promise<number> {
  return new Promise((done, fail) => {
    const server = createServer();
    server.once("error", fail);
    server.listen(0, "127.0.0.1", () => {
      const address = server.address();
      server.close(() => (typeof address === "object" && address ? done(address.port) : fail(new Error("no port"))));
    });
  });
}

/** A new inbox doc's id: its time in milliseconds, its kind and a tag (`ui/src/model/inboxDocs.ts`). */
function inboxId(at: string, kind: string): string {
  return `${Date.parse(at)}-${kind}-${Math.random().toString(36).slice(2, 8)}`;
}

/**
 * The fake `claude`'s fixtures: `fixtures/claude`'s ratings and QA plans, and the Workers of
 * `fixtures/claude-relay` (the Worker spec's chain), but gh-17's first turn ends on its pending
 * Bash call after 1 s rather than 20 s: this spec relays an Allow, not a relaunch mid-turn.
 */
function claudeFixtures(dir: string): string {
  const ratings = join(REPO, "fixtures", "claude");
  mkdirSync(join(dir, "workers"), { recursive: true });
  for (const name of readdirSync(ratings).filter((entry) => entry !== "workers")) {
    symlinkSync(join(ratings, name), join(dir, name));
  }
  const relay = join(REPO, "fixtures", "claude-relay", "workers");
  cpSync(relay, join(dir, "workers"), { recursive: true });
  const gh17 = JSON.parse(readFileSync(join(relay, "gh-17.json"), "utf8"));
  gh17.turns[0].delayMs = 1_000;
  writeFileSync(join(dir, "workers", "gh-17.json"), JSON.stringify(gh17));
  return dir;
}

/**
 * The fakes' repositories, connected with their Setup confirmed (`hud.repos`, as `e2e-app/scenarios.mjs`'
 * `confirmedRepos`): the defaults with a reviewer list, so no reviewer ask and no setup card.
 */
function confirmedRepos() {
  const proposal = { setup: { reviewers: { kind: "logins", logins: ["reviewer-a"] } }, sources: {}, noTests: false };
  return Object.fromEntries(["acme/demo", "acme/api"].map((repo) => [repo, { state: "confirmed", proposal, connectedAt: "2026-11-01T09:00:00.000Z" }]));
}

/** Everything one engine stands on, kept across its restarts. */
export type Site = {
  root: string;
  data: string;
  port: number;
  githubUrl: string;
  env: NodeJS.ProcessEnv;
  claudeConfig: string;
  log: string;
  /** The fake Tailscale's folder: its state file, `argv.log`, `peer.pid`, its proxies' logs. */
  tailnet: string;
  stop: () => void;
};

/** What a site's store holds besides the one local host: a P5 store's gateway (Review Focus 5). */
export type SiteOptions = { p5Devices?: { id: string; name: string; token: string }[] };

/** The SHA-256 of a token's text, as the store keeps it (`TokenHash`). */
function tokenHash(token: string): string {
  return createHash("sha256").update(token).digest("hex");
}

/**
 * A store of schema 10 (user-flow P5) with paired devices, each with the hash of its token, and the
 * gateway on at `port`: no `pairedBy`, no "pair by itself" switch. Its Items and inbox are none, its
 * one host the site's local host.
 */
function p5Store(local: object, port: number, devices: NonNullable<SiteOptions["p5Devices"]>): object {
  const fixture = JSON.parse(readFileSync(join(REPO, "fixtures", "stores", "schema-10-p5.json"), "utf8"));
  return {
    schema: 10,
    rev: 1,
    // No batch: an open one would resume and start work this case does not wait for.
    hud: { items: {}, questions: {}, repos: fixture.hud.repos, sessionLogs: [], workspace: { ...fixture.hud.workspace, batches: {}, questionIds: {} } },
    inbox: {},
    assets: {},
    hosts: [local],
    gateway: {
      settings: { enabled: true, port },
      devices: devices.map(({ id, name, token }) => ({
        id,
        name,
        tokenHash: tokenHash(token),
        pairedAt: "2026-11-28T08:00:00.000Z",
        lastSeenAt: "2026-11-29T08:30:00.000Z",
      })),
    },
  };
}

/**
 * The machine: a temp folder with the data folder (a schema 3 store, which the engine migrates,
 * with the one local host on the fakes and their repositories set up; or, with `p5Devices`, a P5
 * store), the fake GitHub, the clones, the fake `claude`'s config, which trusts every clone so the
 * batch asks no trust, and the fake Tailscale's folder.
 */
export async function makeSite(options: SiteOptions = {}): Promise<Site> {
  for (const [what, path] of Object.entries(BINARIES)) {
    if (!existsSync(path)) {
      throw new Error(`no ${what} at ${path}: run \`cargo build -p jarvis-engine -p testkit --bins --locked\``);
    }
  }
  const root = mkdtempSync(join(tmpdir(), SITE_PREFIX));
  writeFileSync(join(root, OWNER_FILE), String(process.pid));
  const tailnet = join(root, "tailnet");
  mkdirSync(tailnet, { recursive: true });
  const fake = await startFakeGithub(BINARIES.fakeGithub, join(REPO, "fixtures", "github"));
  // Each serves until killed: none may outlive the run, however the run ends (as `wdio.conf.mjs`).
  // The fake Tailscale's proxy runs in a session of its own: its state file gone, it ends.
  process.once("exit", () => {
    fake.child.kill();
    stopTailnet(tailnet);
  });
  const site = buildSite(join(root, "site"), CLONED);
  const claudeConfig = join(root, "claude-config");
  mkdirSync(claudeConfig, { recursive: true });
  // Keyed by each clone's canonical path, as the helper's scan finds it.
  const projects = Object.fromEntries(
    Object.entries(site.cloneRoots).map(([repo, cloneRoot]) => [realpathSync(join(cloneRoot, repo.split("/")[1] ?? "")), { hasTrustDialogAccepted: true }]),
  );
  writeFileSync(join(claudeConfig, ".claude.json"), JSON.stringify({ projects }));
  const data = join(root, "data");
  mkdirSync(data, { recursive: true });
  const local = {
    name: LOCAL_HOST,
    kind: { type: "local" },
    settings: { claudePath: BINARIES.fakeClaude, ghPath: site.ghPath, cloneRoots: Object.values(site.cloneRoots) },
  };
  const port = await freePort();
  const store = options.p5Devices
    ? p5Store(local, port, options.p5Devices)
    : { schema: 3, rev: 0, hud: { run: null, items: {}, questions: {}, repos: confirmedRepos() }, inbox: {}, assets: {}, hosts: [local] };
  writeFileSync(join(data, "store.json"), JSON.stringify(store));
  const home = join(root, "home");
  mkdirSync(home, { recursive: true });
  const env: NodeJS.ProcessEnv = {
    ...process.env,
    HOME: home,
    XDG_STATE_HOME: join(home, "state"),
    CLAUDE_CONFIG_DIR: claudeConfig,
    FAKE_CLAUDE_FIXTURES: claudeFixtures(join(root, "claude-fixtures")),
    FAKE_CLAUDE_LOG: join(root, "claude.log"),
    // Its info lines (the batch's steps, the gateway's), so a failure's log tail says where it was.
    RUST_LOG: "info",
    FAKE_TAILSCALE_STATE: join(tailnet, TAILNET_STATE),
  };
  return {
    root,
    data,
    port,
    githubUrl: fake.url,
    env,
    claudeConfig,
    log: join(root, "engine.log"),
    tailnet,
    stop: () => fake.child.kill(),
  };
}

/** The fake Tailscale's state file in its folder (`testkit::tailscale`). */
const TAILNET_STATE = "tailscale.json";

/** The fake tailnet's state, as `testkit::tailscale::State` writes it (the fields a spec reads). */
export type TailnetState = {
  tagged: boolean;
  handlers: Record<string, Record<string, string>>;
  proxies: Record<string, { port: number; pid: number }>;
};

/** The fake tailnet's state on `site`; the fake's default (`{}` here) before its first write. */
export function tailnetState(site: Site): TailnetState {
  const path = join(site.tailnet, TAILNET_STATE);
  const state = existsSync(path) ? JSON.parse(readFileSync(path, "utf8")) : {};
  return { tagged: false, handlers: {}, proxies: {}, ...state };
}

/**
 * Changes the fake tailnet's state as the user would (tagging the node): read, changed and put back
 * whole by a rename, so the fake never reads a part. Only while no `tailscale` call of the engine runs.
 */
export function changeTailnet(site: Site, change: (state: Record<string, unknown>) => void): void {
  const path = join(site.tailnet, TAILNET_STATE);
  const state = existsSync(path) ? JSON.parse(readFileSync(path, "utf8")) : {};
  change(state);
  writeFileSync(`${path}.spec.tmp`, JSON.stringify(state));
  renameSync(`${path}.spec.tmp`, path);
}

/** Runs the fake's own CLI on `site`'s tailnet, as the user runs `tailscale` (its lock respected). */
export function tailscale(site: Site, args: string[]): string {
  return execFileSync(BINARIES.fakeTailscale, args, { env: { ...process.env, FAKE_TAILSCALE_STATE: join(site.tailnet, TAILNET_STATE) }, encoding: "utf8" });
}

/** Each `tailscale` call the fake logged on `site`, its argv in order. */
export function tailscaleCalls(site: Site): string[][] {
  const log = join(site.tailnet, "argv.log");
  return existsSync(log)
    ? readFileSync(log, "utf8")
        .split("\n")
        .filter(Boolean)
        .map((line) => JSON.parse(line) as string[])
    : [];
}

/** The fake proxy's loopback port for Jarvis's HTTPS port (443), while one runs. */
export function proxyPort(site: Site): number {
  const port = tailnetState(site).proxies["443"]?.port;
  if (!port) {
    throw new Error(`the fake serves no proxy on 443: ${JSON.stringify(tailnetState(site))}`);
  }
  return port;
}

/** The address a browser of the tailnet opens: the fake DNS name at the fake proxy's port. */
export function tailnetBase(site: Site): string {
  return `http://${TAILNET_HOST}:${proxyPort(site)}`;
}

/** Whether `pid` runs the fake's proxy role (`fake-tailscale __proxy`), so no other process is signalled. */
function isFakeProxy(pid: number): boolean {
  try {
    const command = readFileSync(`/proc/${pid}/cmdline`, "utf8");
    return command.includes("fake-tailscale") && command.includes("__proxy");
  } catch {
    return false;
  }
}

/**
 * Ends the fake Tailscale of the folder `tailnet`: its proxies signalled (Linux, where `/proc` names
 * them), and its state file removed, so a proxy this missed ends within a second by itself.
 * Synchronous: it also runs in `process.on("exit")`. A kept site keeps the rest of the folder.
 */
export function stopTailnet(tailnet: string): void {
  const path = join(tailnet, TAILNET_STATE);
  try {
    const state = JSON.parse(readFileSync(path, "utf8")) as Partial<TailnetState>;
    for (const proxy of Object.values(state.proxies ?? {})) {
      if (isFakeProxy(proxy.pid)) process.kill(proxy.pid, "SIGTERM");
    }
  } catch {
    // No state file (no call yet, or ended already): nothing runs.
  }
  rmSync(path, { force: true });
}

/** Whether process `pid` still runs. */
function alive(pid: number): boolean {
  try {
    process.kill(pid, 0);
    return true;
  } catch (error) {
    return (error as NodeJS.ErrnoException).code === "EPERM";
  }
}

/**
 * Ends the fake Tailscale of each site a killed run left in the temp folder (its maker's pid dead), so
 * no proxy of an earlier run lives on. A living run's sites stay as they are.
 */
export function sweepDeadSites(): void {
  for (const name of readdirSync(tmpdir()).filter((entry) => entry.startsWith(SITE_PREFIX))) {
    const root = join(tmpdir(), name);
    try {
      const owner = Number(readFileSync(join(root, OWNER_FILE), "utf8"));
      if (!alive(owner)) stopTailnet(join(root, "tailnet"));
    } catch {
      // A site of an older harness, or one being made: left alone.
    }
  }
}

/**
 * Ends the site: the fake Workers (detached, by the pids the fake recorded), the fake GitHub, and the
 * folder, unless `keep` (a case failed) or `JARVIS_E2E_KEEP` is set, when its path is printed.
 */
export function removeSite(site: Site, { keep = false } = {}): void {
  killFakeWorkers(site.claudeConfig);
  site.stop();
  stopTailnet(site.tailnet);
  if (keep || process.env.JARVIS_E2E_KEEP) {
    console.error(`kept ${site.root} (the engine's stderr: ${site.log})`);
  } else {
    rmSync(site.root, { recursive: true, force: true });
  }
}

/** The last `lines` lines of the engine's stderr on `site` (all its engines, appended). */
export function engineLogTail(site: Site, lines = 60): string {
  try {
    return readFileSync(site.log, "utf8").trimEnd().split("\n").slice(-lines).join("\n");
  } catch (error) {
    return `no engine log: ${(error as Error).message}`;
  }
}

type Waiter = { check: (snapshot: Snapshot) => boolean; done: (snapshot: Snapshot) => void };

/** One engine child on a site: stdin written and stdout read as the shell does. */
export class Engine {
  readonly site: Site;
  readonly #child: ChildProcess;
  readonly #replies = new Map<string, (reply: Reply) => void>();
  #waiters: Waiter[] = [];
  readonly #exited: Promise<number | null>;
  #reqs = 0;
  /** The newest snapshot on stdout. */
  snapshot: Snapshot | null = null;

  private constructor(site: Site) {
    this.site = site;
    // The fake Tailscale (user-flow P6, D16): no run reads this machine's own. The pid its proxy
    // writes is the one counted as Tailscale's on the Tailscale-only channel (D1).
    const args = [
      "serve",
      "--dev",
      "--data-dir",
      site.data,
      "--web-root",
      WEB_ROOT,
      "--github-url",
      site.githubUrl,
      "--tailscale-program",
      BINARIES.fakeTailscale,
      "--tailscale-peer-pid",
      join(site.tailnet, "peer.pid"),
    ];
    const log = createWriteStream(site.log, { flags: "a" });
    this.#child = spawn(BINARIES.engine, args, { env: site.env, stdio: ["pipe", "pipe", "pipe"] });
    this.#child.stderr?.pipe(log);
    this.#exited = new Promise((done) => this.#child.once("exit", (code) => done(code)));
    createInterface({ input: this.#child.stdout! }).on("line", (line) => this.#read(line));
  }

  /** Spawns the engine on `site`, says `hello`, and waits for its first snapshot. */
  static async start(site: Site): Promise<Engine> {
    const engine = new Engine(site);
    const hello = await engine.call({ type: "hello", protocol: PROTOCOL });
    if (!hello.ok) {
      throw new Error(`hello was refused: ${JSON.stringify(hello)}`);
    }
    await engine.waitFor(() => true, "the first snapshot");
    return engine;
  }

  #read(line: string): void {
    const frame = JSON.parse(line) as Snapshot | Reply | { type: "notify" };
    if (frame.type === "snapshot") {
      this.snapshot = frame;
      const met = this.#waiters.filter((waiter) => waiter.check(frame));
      this.#waiters = this.#waiters.filter((waiter) => !met.includes(waiter));
      for (const waiter of met) waiter.done(frame);
    } else if (frame.type === "reply") {
      this.#replies.get(frame.req)?.(frame);
      this.#replies.delete(frame.req);
    }
  }

  /** Writes `frame` under a new `s<n>` id and resolves with its reply. */
  call(frame: Record<string, unknown>): Promise<Reply> {
    this.#reqs += 1;
    const req = `s${this.#reqs}`;
    const reply = new Promise<Reply>((done, fail) => {
      const timer = setTimeout(() => fail(new Error(`no reply to ${JSON.stringify(frame)} in ${WAIT} ms`)), WAIT);
      this.#replies.set(req, (answer) => {
        clearTimeout(timer);
        done(answer);
      });
    });
    this.#child.stdin?.write(`${JSON.stringify({ ...frame, req })}\n`);
    return reply;
  }

  /** Resolves with the first snapshot, the newest included, that passes `check`. */
  waitFor(check: (snapshot: Snapshot) => boolean, what: string, timeout = WAIT): Promise<Snapshot> {
    if (this.snapshot && check(this.snapshot)) {
      return Promise.resolve(this.snapshot);
    }
    return new Promise((done, fail) => {
      const timer = setTimeout(() => {
        this.#waiters = this.#waiters.filter((waiter) => waiter !== entry);
        fail(new Error(`${what} not seen in ${timeout} ms; see ${this.site.log}`));
      }, timeout);
      const entry: Waiter = {
        check,
        done: (snapshot) => {
          clearTimeout(timer);
          done(snapshot);
        },
      };
      this.#waiters.push(entry);
    });
  }

  /** Turns the gateway on at the site's port and waits until it listens. */
  async listen(): Promise<void> {
    const reply = await this.call({ type: "gateway.set", enabled: true, port: this.site.port });
    if (!reply.ok) {
      throw new Error(`gateway.set was refused: ${JSON.stringify(reply)}`);
    }
    await this.listening();
  }

  /** Waits until the gateway listens on the site's port. */
  listening(): Promise<Snapshot> {
    return this.waitFor(({ gateway }) => gateway.listening && gateway.port === this.site.port, "the gateway listening");
  }

  /** Turns the Remote HUD on with Tailscale (`remote.on`, the port set first) and waits until the fake serves it. */
  async remoteOn(): Promise<Snapshot> {
    const set = await this.call({ type: "gateway.set", port: this.site.port });
    if (!set.ok) {
      throw new Error(`gateway.set was refused: ${JSON.stringify(set)}`);
    }
    const on = await this.call({ type: "remote.on" });
    if (!on.ok) {
      throw new Error(`remote.on was refused: ${JSON.stringify(on)}`);
    }
    return this.waitFor(({ gateway }) => gateway.listening && gateway.tailscale.serve.kind === "on", "the Remote HUD served by Tailscale");
  }

  /** A pairing code and its pair address, from `gateway.pair`'s reply (the device names itself, D6). */
  async pair(): Promise<{ code: string; url: string | null }> {
    const reply = await this.call({ type: "gateway.pair" });
    const result = reply.result as { code?: string; url?: string | null } | undefined;
    if (!reply.ok || !result?.code) {
      throw new Error(`gateway.pair was refused: ${JSON.stringify(reply)}`);
    }
    return { code: result.code, url: result.url ?? null };
  }

  /** Waits for one open pairing ask (the device that typed or scanned the code) and answers it at home. */
  async answerAsk(pair: boolean): Promise<Ask> {
    const asked = await this.waitFor(({ gateway }) => gateway.asks.length === 1, "one pairing ask");
    const [ask] = asked.gateway.asks as [Ask];
    const reply = await this.call({ type: "gateway.answer", ask: ask.id, pair });
    if (!reply.ok) {
      throw new Error(`gateway.answer was refused: ${JSON.stringify(reply)}`);
    }
    return ask;
  }

  /** Adds `doc` to the inbox at home (stdin), stamped now. */
  async add(doc: Record<string, unknown>): Promise<string> {
    const at = new Date().toISOString();
    const id = inboxId(at, String(doc.kind));
    const reply = await this.call({ type: "inbox.add", id, doc: { at, doneAt: null, note: null, ...doc } });
    if (!reply.ok) {
      throw new Error(`inbox.add was refused: ${JSON.stringify(reply)}`);
    }
    return id;
  }

  /** Answers the open Question `id` with `answer`, at home. */
  answer(id: string, answer: string): Promise<string> {
    const question = this.snapshot?.state.questions[id];
    if (!question) {
      throw new Error(`no open Question ${id}`);
    }
    return this.add({ kind: "answer", question: id, questionAskedAt: question.askedAt, answer, attachments: [] });
  }

  /** Kills the engine at once, as a crash would (the data folder's lock goes with it). */
  async kill(): Promise<void> {
    this.#child.kill("SIGKILL");
    await this.#exited;
  }

  /** Ends the engine as the shell does at Quit: stdin closed, then a kill after 5 s. */
  async close(): Promise<void> {
    this.#child.stdin?.end();
    const timer = setTimeout(() => this.#child.kill("SIGKILL"), 5_000);
    await this.#exited;
    clearTimeout(timer);
  }

  /** Whether the engine still runs. */
  get running(): boolean {
    return this.#child.exitCode === null && this.#child.signalCode === null;
  }
}

/** The open Questions of the newest snapshot that pass `check`, as `[id, question]`. */
export function openQuestions(snapshot: Snapshot, check: (id: string, question: Question) => boolean): [string, Question][] {
  const answered = new Set(snapshot.inbox.flatMap((doc) => (doc.doneAt && doc.question ? [doc.question] : [])));
  return Object.entries(snapshot.state.questions).filter(([id, question]) => !answered.has(id) && check(id, question));
}

/** Whether `question` is batch `batch`'s start card (`<batch>-<k>`, `kind: "start"`; `docs/hud-contract.md`). */
function isStartCardOf(batch: string, question: Question): boolean {
  return question.kind === "start" && question.batch === batch;
}

/**
 * Drives a batch on the acme board at home (stdin) up to gh-17's permission Question, as
 * `e2e-app/specs/workers.e2e.mjs` does through the window: the `newBatch` doc of acme/7's
 * iteration (one agent at once, so gh-17 takes the one place), acme-demo-17's two rating
 * Questions answered, Start on the batch's start card (a row for acme-demo-17), then gh-17's
 * first turn ends on its Bash call. Resolves with the permission Question's id.
 */
export async function runToPermission(engine: Engine): Promise<string> {
  // Issue #35: a batch has no agents at once of its own; the local machine's is the one limit: one agent, gh-17's.
  const local = engine.snapshot?.hosts[0];
  if (local) {
    const set = await engine.call({ type: "hosts.set", hosts: [{ name: local.name, kind: local.kind, settings: { ...local.settings, agentsAtOnce: 1 } }] });
    if (!set.ok) {
      throw new Error(`hosts.set was refused: ${JSON.stringify(set)}`);
    }
  }
  const docId = await engine.add({
    kind: "newBatch",
    source: { type: "iteration", project: "acme/7" },
    name: null,
    newItems: "ask",
  });
  const taken = await engine.waitFor((snapshot) => Boolean(docOf(snapshot, docId)?.doneAt), "the newBatch doc taken", 60_000);
  const made = docOf(taken, docId);
  const batch = made?.batch;
  if (!batch || made?.note !== null) {
    throw new Error(`the engine made no batch of the newBatch doc: ${JSON.stringify(made)}`);
  }
  for (const [id, option] of [
    ["acme-demo-17-1", "Keep them"],
    ["acme-demo-17-2", "UTC"],
  ] as const) {
    await engine.waitFor((snapshot) => openQuestions(snapshot, (open) => open === id).length === 1, `the rating Question ${id}`, 60_000);
    await engine.answer(id, option);
  }
  // The start card that lists acme-demo-17. A card that lists other rows replaces the open one, so
  // a Start can land on a card gone (`superseded`): then the new card is answered (as
  // `e2e-app/support.mjs`' `answerGate`).
  const isCard = (_: string, question: Question) => isStartCardOf(batch, question) && (question.rows ?? []).some((row) => row.item === "acme-demo-17");
  for (let tries = 1; ; tries += 1) {
    const asked = await engine.waitFor((snapshot) => openQuestions(snapshot, isCard).length === 1, `${batch}'s start card with acme-demo-17's row`, 60_000);
    const [[card]] = openQuestions(asked, isCard) as [[string, Question]];
    const start = await engine.answer(card, "Start");
    const answered = await engine.waitFor((snapshot) => Boolean(docOf(snapshot, start)?.doneAt), `the Start of ${card} taken`, 60_000);
    const startNote = docOf(answered, start)?.note ?? null;
    if (startNote === null) {
      break;
    }
    if (startNote !== "superseded" || tries === 3) {
      throw new Error(`the Start of ${card} was taken with the note ${JSON.stringify(startNote)}`);
    }
  }
  const asked = await engine.waitFor(
    (snapshot) => openQuestions(snapshot, (_, question) => question.kind === "permission" && question.item === "acme-demo-17").length === 1,
    "gh-17's permission Question",
    90_000,
  );
  const [[permission]] = openQuestions(asked, (_, question) => question.kind === "permission" && question.item === "acme-demo-17") as [[string, Question]];
  return permission;
}
