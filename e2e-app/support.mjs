// What the specs read of the app outside the window: its data folder and its processes (Linux),
// and the machine a scenario builds for it: the fake GitHub, a stub `gh` and temp clones.
import { execFileSync, spawn } from "node:child_process";
import { existsSync, lstatSync, mkdirSync, readdirSync, readFileSync, realpathSync, symlinkSync, writeFileSync } from "node:fs";
import { connect, createServer } from "node:net";
import { basename, delimiter, dirname, join, resolve } from "node:path";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";

/** Who the stub `gh` is logged in as: "me" of the recorded acme board. */
export const ME = "acme-demo";

/** The token the stub `gh` hands out once signed in. */
export const GH_STUB_TOKEN = "gho_acme_fake_token";

/** The one-time code the stub `gh`'s sign-in shows. */
export const GH_DEVICE_CODE = "1A2B-3C4D";

/** Where the stub `gh`'s sign-in sends the browser: the one GitHub address the shell's opener takes (P5-R13). */
export const GH_LOGIN_URL = "https://github.com/login/device";

/**
 * The lines `gh auth login --web` prints with no terminal, as the stub prints them, on stderr: the real `gh`'s, as check
 * C2 found them (2026-11-28, stdin `/dev/null`; it needs no Enter and polls). The engine's patterns (`helper/login.rs`,
 * Task 4) read these; when a newer `gh` prints others, change them here and there together.
 */
export function ghLoginLines(code = GH_DEVICE_CODE) {
  return [`! First copy your one-time code: ${code}`, `Open this URL to continue in your web browser: ${GH_LOGIN_URL}`];
}

/** How long the stub's sign-in waits for {@link approveSignIn} by default, in seconds (the engine's own timeout is 10 minutes, D6). */
const GH_LOGIN_SECONDS = 600;

/** `value` as one single-quoted shell word. */
function shellWord(value) {
  return `'${String(value).replaceAll("'", "'\\''")}'`;
}

/**
 * The stub `gh` (a `/bin/sh` script) of one machine, never the real one, as `engine/tests/run_start.rs` stubs it, signed in
 * or out as `login` (user-flow P5 Task 16; `$GH_STUB_LOGIN`, when set, in its place). Its state is the folder `state` (made at its first call): `signed-in` while
 * signed in, `approved` once {@link approveSignIn} finished a waiting sign-in, `calls.log` one line per call, its argv;
 * with no `state` it keeps it where the real `gh` keeps its own, `${GH_CONFIG_DIR:-$HOME/.config/gh}/stub` (an installed
 * copy: each machine its own). It answers:
 * - `--version`; `auth status` (exit 0 with "Logged in to github.com account <login> (keyring)", else exit 1),
 *   `auth token` ({@link GH_STUB_TOKEN}, else exit 1), whatever flags follow;
 * - `auth login`: {@link ghLoginLines} on stderr, then waits for the approval for `$GH_STUB_LOGIN_SECONDS` (default 600):
 *   signed in, "✓ Logged in as <login>", exit 0; else C2's expired-code line, exit 1. It reads no stdin and writes
 *   nothing outside `state` (no `.gitconfig`);
 * - `auth git-credential get` (the credential helper of D11): `username=<login>` and `password=<token>` when signed in,
 *   else exit 1; `store` and `erase` read their input and do nothing;
 * - `auth setup-git`: exit 1, never set up (P5-R12): its line in `calls.log` is the proof a spec reads ({@link setupGitCalls});
 * - anything else: exit 1.
 */
export function ghStub({ login = ME, signedIn = true, state = null } = {}) {
  // `GH_STUB_LOGIN` in the app's environment wins: one login for every machine's stub, the installed ones too (D5).
  const folder = state === null ? '"${GH_CONFIG_DIR:-$HOME/.config/gh}/stub"' : shellWord(state);
  const lines = ghLoginLines().map((line) => `  echo ${shellWord(line)} >&2`).join("\n");
  return `#!/bin/sh
# The stub gh of e2e-app (support.mjs, ghStub): never the real one.
state=${folder}
login=\${GH_STUB_LOGIN:-${shellWord(login)}}
mkdir -p "$state"
${signedIn ? '[ -e "$state/made" ] || { : > "$state/signed-in"; : > "$state/made"; }' : ': > "$state/made"'}
printf '%s\\n' "$*" >> "$state/calls.log"
case "$1 $2" in
  "--version "*) echo "gh version 2.98.0 (2026-08-20)" ;;
  "auth status")
    if [ -e "$state/signed-in" ]; then
      echo "github.com"
      echo "  ✓ Logged in to github.com account $login (keyring)"
    else
      echo "You are not logged into any GitHub hosts. To log in, run: gh auth login" >&2
      exit 1
    fi ;;
  "auth token")
    if [ -e "$state/signed-in" ]; then echo ${shellWord(GH_STUB_TOKEN)}; else echo "no oauth token found for github.com" >&2; exit 1; fi ;;
  "auth login")
${lines}
    left=$(( \${GH_STUB_LOGIN_SECONDS:-${GH_LOGIN_SECONDS}} * 5 ))
    while [ ! -e "$state/approved" ]; do
      [ "$left" -gt 0 ] || { echo "failed to authenticate via web browser: context deadline exceeded" >&2; exit 1; }
      left=$((left - 1))
      sleep 0.2
    done
    rm -f "$state/approved"
    : > "$state/signed-in"
    echo "✓ Configured git protocol" >&2
    echo "✓ Logged in as $login" >&2 ;;
  "auth git-credential")
    cat >/dev/null
    case "$3" in
      get)
        [ -e "$state/signed-in" ] || exit 1
        printf 'protocol=https\\nhost=github.com\\nusername=%s\\npassword=%s\\n' "$login" ${shellWord(GH_STUB_TOKEN)} ;;
      store|erase) ;;
      *) exit 1 ;;
    esac ;;
  "auth setup-git") echo "the stub gh never sets up git (P5-R12)" >&2; exit 1 ;;
  *) exit 1 ;;
esac
`;
}

/** Finishes the waiting sign-in of the stub `gh` whose state is `state`, as the user's browser would. */
export function approveSignIn(state) {
  mkdirSync(state, { recursive: true });
  writeFileSync(join(state, "approved"), "");
}

/** Each call the stub `gh` of `state` took, its argv joined by spaces, oldest first. */
export function ghCalls(state) {
  try {
    return readFileSync(join(state, "calls.log"), "utf8").split("\n").filter(Boolean);
  } catch {
    return [];
  }
}

/** The `auth setup-git` calls of the stub `gh` of `state`: none, ever (P5-R12). */
export function setupGitCalls(state) {
  return ghCalls(state).filter((call) => call.startsWith("auth setup-git"));
}

/**
 * The names a browser opener goes by (the `open` crate behind `tauri-plugin-opener`: `wslview` and `powershell.exe` on
 * WSL, then `xdg-open`, `gio`, `gnome-open`, `kde-open`), each a {@link openerStub} on a fake session's `PATH`, so a
 * Sign in opens no real browser on the real GitHub (P5-R13). `BROWSER` names the stub too.
 */
export const OPENER_NAMES = ["xdg-open", "gio", "gnome-open", "kde-open", "kde-open5", "kde-open6", "wslview", "powershell.exe", "x-www-browser", "sensible-browser"];

/**
 * A browser opener that opens nothing: it appends its argv, one argument a line, to `log` ({@link openedUrls}), and the
 * `OPEN_RS_TARGET` the `open` crate hands `powershell.exe` on WSL (the address is not on its argv there).
 */
export function openerStub(log) {
  return `#!/bin/sh\n# A browser opener of e2e-app (support.mjs, openerStub): it opens nothing.\nfor arg in "$@"; do printf '%s\\n' "$arg" >> ${shellWord(log)}; done\n[ -z "\${OPEN_RS_TARGET:-}" ] || printf '%s\\n' "$OPEN_RS_TARGET" >> ${shellWord(log)}\n`;
}

/** Each address an {@link openerStub} writing to `log` was asked to open, oldest first: only `https://github.com/login/device` after a GitHub Sign in (P5-R13). */
export function openedUrls(log) {
  try {
    return readFileSync(log, "utf8").split("\n").flatMap((line) => line.match(/[a-z][a-z0-9+.-]*:\/\/[^\s'"]+/g) ?? []);
  } catch {
    return [];
  }
}

/**
 * The network fence of every fake session (`sessionEnv` in `scenarios.mjs`): each proxy variable names a port where
 * nothing listens, and `NO_PROXY` lets `127.0.0.1` and `localhost` through. A download or an API call that misses its
 * fake (a missing install base, a missing `--github-url`) fails with "connection refused" and never reaches the real
 * service; the fakes still answer.
 */
export const NETWORK_FENCE = Object.fromEntries([
  ...["HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"].map((name) => [name, "http://127.0.0.1:9"]),
  ["NO_PROXY", "127.0.0.1,localhost"],
  ["no_proxy", "127.0.0.1,localhost"],
]);

/** The first `name` on `path` (a `PATH` value) that exists, or null. */
export function onPathOf(name, path) {
  for (const folder of path.split(delimiter).filter(Boolean)) {
    if (existsSync(join(folder, name))) {
      return join(folder, name);
    }
  }
  return null;
}

/** `path`'s own entry (a link not followed: a dangling link exists), or null. */
function lstatOrNull(path) {
  try {
    return lstatSync(path);
  } catch {
    return null;
  }
}

/** The real tools a first-launch machine must not find: they would act on the user's own accounts. */
const REAL_TOOLS = ["claude", "gh"];

/**
 * `path` (a `PATH` value) with no real `claude` or `gh` on it (user-flow P5 Task 16): a folder that holds one becomes a
 * folder under `dir` of links to each of its other entries (so `/usr/bin`'s `git` and `sh` stay), the Windows drives
 * (`/mnt/…`, WSL's interop: `gh.exe`, `wsl.exe`) and missing folders are left out. A first-launch app puts its own stub
 * folder before it. A second call on the same `dir` reuses the copies.
 */
export function toolFreePath(dir, path) {
  const folders = [];
  for (const [index, folder] of path.split(delimiter).filter(Boolean).entries()) {
    if (folder.startsWith("/mnt/") || !existsSync(folder)) {
      continue;
    }
    if (!REAL_TOOLS.some((name) => existsSync(join(folder, name)))) {
      folders.push(folder);
      continue;
    }
    const copy = join(dir, String(index));
    mkdirSync(copy, { recursive: true });
    for (const name of readdirSync(folder)) {
      if (!REAL_TOOLS.includes(name) && !lstatOrNull(join(copy, name))) {
        symlinkSync(join(folder, name), join(copy, name));
      }
    }
    folders.push(copy);
  }
  return folders.join(delimiter);
}

/**
 * The git environment that sends every \`https://github.com/\` address to the bare origins under \`origins\`
 * (\`<origins>/<owner>/<name>.git\`) and allows no transport but a local file, so a clone the engine builds (D11) reads the
 * local origin and can never reach GitHub: a missing rewrite fails closed ("transport 'https' not allowed"). It is all
 * environment, no file: nothing is written to a \`.gitconfig\` (P5-R12), and a sign-in that wrote one would still show.
 */
export function originEnv(origins) {
  return {
    GIT_CONFIG_COUNT: "1",
    GIT_CONFIG_KEY_0: `url.file://${origins}/.insteadOf`,
    GIT_CONFIG_VALUE_0: "https://github.com/",
    GIT_ALLOW_PROTOCOL: "file",
    GIT_CONFIG_NOSYSTEM: "1",
  };
}

/** The app data folder of this spec's app (a debug build): `$XDG_DATA_HOME/dev.jarvis.hud.debug`. */
export function dataDir() {
  const dir = process.env.JARVIS_E2E_DATA_DIR;
  if (!dir) {
    throw new Error("JARVIS_E2E_DATA_DIR is not set: run the specs through wdio.conf.mjs");
  }
  return dir;
}

/** The shell's log files (`<data folder>/logs`), oldest first: the plugin's dated `Jarvis_<time>.log`s, then the live `Jarvis.log`. */
function engineLogFiles() {
  const dir = join(dataDir(), "logs");
  let names;
  try {
    names = readdirSync(dir);
  } catch {
    return [];
  }
  const rotated = names.filter((name) => /^Jarvis_.*\.log$/.test(name)).toSorted();
  return [...rotated, ...names.filter((name) => name === "Jarvis.log")].map((name) => join(dir, name));
}

/**
 * The lines the shell logged from the engine's stderr, across its rotations: a debug shell logs at
 * Debug and a file rotates at 1 MB (`shell/src/lib.rs`, which keeps five old files).
 */
export function engineLogLines() {
  return engineLogFiles().flatMap((file) => {
    try {
      return readFileSync(file, "utf8")
        .split("\n")
        .filter((line) => line.includes("[jarvis_engine]"));
    } catch {
      return []; // Rotated away while being read.
    }
  });
}

/** The engine's `store.json` in this spec's data folder. */
export function storePath() {
  return join(dataDir(), "store.json");
}

/** The engine's `store.json`, parsed. */
export function readStore() {
  return JSON.parse(readFileSync(storePath(), "utf8"));
}

/** A new inbox doc of `kind` with `fields`, not taken, under an id as the HUD makes one (the time, the kind, a random tag): `{id, doc}`. */
function inboxDoc(kind, fields) {
  const at = new Date().toISOString();
  return { id: `${Date.parse(at)}-${kind}-${Math.random().toString(36).slice(2, 8)}`, doc: { kind, ...fields, at, doneAt: null, note: null } };
}

/**
 * Sends the inbox doc `doc` (its `kind` as the engine names it) the way the desktop's Apply does:
 * `inbox.add` through the debug shell's `engine_send`, under an id as the HUD makes one
 * (`inboxId`: the time, the kind, a random tag). Waits until the engine took it and resolves with
 * `{id, doc}`, the doc as taken (its `note` says why a refusal came). The caller decides whether a
 * note is an error.
 */
async function sendInboxDoc(kind, fields, { timeout = 60_000 } = {}) {
  const { id, doc } = inboxDoc(kind, fields);
  const error = await browser.execute(
    (request) => window.__TAURI_INTERNALS__.invoke("engine_send", { request }).then(
      () => null,
      (reason) => String(reason),
    ),
    { type: "inbox.add", req: `add-${id}`, id, doc },
  );
  if (error !== null) {
    throw new Error(`the ${kind} doc was not sent: ${error}`);
  }
  const taken = await waitUntil(() => readStore().inbox?.[id]?.doneAt && readStore().inbox[id], { timeout, message: `the ${kind} doc ${id} taken` });
  return { id, doc: taken };
}

/**
 * Writes the `repoSetup` doc of `repo` with `rows` (only the rows it names; the others stay the
 * layer below) as the desktop's Settings › Repositories Apply does. Waits until the engine took
 * it, and throws when it was refused (its `note`). Resolves with `{id, doc}`, the doc as taken.
 */
export async function writeRepoSetup(repo, rows, { timeout = 60_000 } = {}) {
  const sent = await sendInboxDoc("repoSetup", { repo, rows }, { timeout });
  if (sent.doc.note !== null) {
    throw new Error(`the engine refused the repoSetup doc of ${repo}: ${sent.doc.note}`);
  }
  return sent;
}

/** The built-in flows (`fixtures/flows.json`, which the engine and the HUD read too): the layer every `flows` doc changes. */
export const BUILT_IN_FLOWS = JSON.parse(readFileSync(fileURLToPath(new URL("../fixtures/flows.json", import.meta.url)), "utf8")).flows;

/** The built-in code flows: a value of a step every code flow has goes into each, as the store's migration puts a moved value (D2). */
export const CODE_FLOWS = ["feature", "quick-fix", "quick-task"];

/** The fields of a `StepPatch` (`engine/src/domain/flow.rs`), each null (the layer below) unless set. */
const STEP_FIELDS = ["on", "decides", "model", "instructions", "prompt", "runWhen", "ifFails", "options"];

/** A `FlowLayer` that changes nothing (`engine/src/domain/flow.rs`). */
export function flowLayer() {
  return { shared: null, flows: {}, labelRules: null, deleted: [] };
}

/** The built-in settings of `step` (a `BuiltInStep` word) in the built-in flow `flow`; throws when the flow has no such step. */
export function builtInStep(flow, step) {
  const settings = BUILT_IN_FLOWS.find((each) => each.id === flow)?.steps?.[step];
  if (settings === undefined) {
    throw new Error(`the built-in flow ${flow} has no step ${step}`);
  }
  return settings;
}

/**
 * `layer` with `fields` set on `step` (a `BuiltInStep` word) in each flow of `flows`, by default every built-in code
 * flow; step `rate` is the repository's shared step 2 (D2), whatever `flows` says. Each field is a `StepPatch` field,
 * null to reset it to the layer below. `options` names only the options that change: a step's options travel whole,
 * so the others are the flow's (this layer's, else the built-in flow's); `options: null` resets them. A step whose
 * fields are all null leaves the layer. Throws when a flow has no such step. Pure: `layer` is not changed.
 */
export function withStep(layer, step, fields, { flows = CODE_FLOWS } = {}) {
  const unknown = Object.keys(fields).filter((field) => !STEP_FIELDS.includes(field));
  if (unknown.length > 0) {
    throw new Error(`a step has no field ${unknown.join(", ")}; its fields are ${STEP_FIELDS.join(", ")}`);
  }
  for (const flow of step === "rate" ? ["feature"] : flows) {
    builtInStep(flow, step);
  }
  const next = structuredClone(layer);
  const patched = (flow, before) => {
    const patch = { ...Object.fromEntries(STEP_FIELDS.map((field) => [field, null])), ...before };
    for (const [field, value] of Object.entries(fields)) {
      patch[field] = field === "options" && value !== null ? { ...(patch.options ?? builtInStep(flow, step).options), ...value } : value;
    }
    return STEP_FIELDS.every((field) => patch[field] === null) ? null : patch;
  };
  if (step === "rate") {
    next.shared = patched("feature", next.shared ?? {});
    return next;
  }
  for (const flow of flows) {
    const entry = next.flows[flow] ?? { name: null, kind: null, steps: {}, own: null };
    const patch = patched(flow, entry.steps[step] ?? {});
    if (patch === null) {
      delete entry.steps[step];
    } else {
      entry.steps[step] = patch;
    }
    if (Object.keys(entry.steps).length === 0 && entry.name === null && entry.kind === null && entry.own === null) {
      delete next.flows[flow];
    } else {
      next.flows[flow] = entry;
    }
  }
  return next;
}

/**
 * The layer of `repo`'s newest taken `flows` doc in this spec's store (the engine's order: `doneAt`, then `at`, then
 * the id), or {@link flowLayer} when it has none: the layer a change builds on, as a `flows` doc is the whole layer.
 */
export function takenFlowLayer(repo) {
  const [newest] = Object.entries(readStore().inbox ?? {})
    .filter(([, doc]) => doc.kind === "flows" && doc.repo === repo && doc.doneAt && doc.note === null)
    .sort(([a, x], [b, y]) => y.doneAt.localeCompare(x.doneAt) || y.at.localeCompare(x.at) || b.localeCompare(a));
  return newest === undefined ? flowLayer() : structuredClone(newest[1].layer);
}

/**
 * Writes the `flows` doc of `repo` with `layer` (the repository's whole SET HERE layer: a value it leaves null is the
 * layer below; build it on {@link takenFlowLayer} to keep what is set) as the Flows tab's Apply does, through
 * `engine_send`. Waits until the engine took it, and throws when it was refused. Resolves with `{id, doc}`, the doc as
 * taken. {@link sendFlows} sends one that may be refused.
 */
export async function applyFlows(repo, layer, { timeout = 60_000 } = {}) {
  const sent = await sendFlows(repo, layer, { timeout });
  if (!sent.reply.ok) {
    throw new Error(`the engine refused the flows doc of ${repo}: ${sent.reply.error?.code}: ${sent.reply.error?.message}`);
  }
  return sent;
}

/**
 * Sends the `flows` doc of `repo` with `layer` as {@link applyFlows} does, and resolves with `{id, reply, doc}`. The
 * engine checks a flows doc before it stores it (`flow::refusal`, at `inbox.add`): a refused doc is the reply's
 * `error` (`invalid`, every reason, one a line) and is never stored (`doc` null); else `doc` is the doc as taken.
 */
export async function sendFlows(repo, layer, { timeout = 60_000 } = {}) {
  const { id, doc } = inboxDoc("flows", { repo, layer });
  const reply = await engineRequest("inbox.add", { id, doc }, { timeout });
  if (!reply.ok) {
    return { id, reply, doc: null };
  }
  const taken = await waitUntil(() => readStore().inbox?.[id]?.doneAt && readStore().inbox[id], { timeout, message: `the flows doc ${id} taken` });
  return { id, reply, doc: taken };
}

/**
 * Sends the request `type` (a request frame's `type`, with `fields`) through `engine_send`, as the HUD's transport
 * does, and resolves with its reply frame: `{req, ok, rev, result}`, or `{…, ok: false, error: {code, message}}`.
 * The reply comes on the HUD's one channel: the shell's `engine_subscribe` replaces the channel it holds, so the
 * harness never opens one of its own. It taps the page's channel callbacks instead (Tauri's
 * `__TAURI_INTERNALS__.callbacks`, the map its `Channel` registers in), each one once, and keeps every reply frame it
 * sees; the HUD still gets each frame.
 */
export async function engineRequest(type, fields, { timeout = 30_000 } = {}) {
  const req = `e2e-${type}-${Math.random().toString(36).slice(2, 8)}`;
  const error = await browser.execute(
    (request) => {
      window.__e2eReplies ??= {};
      for (const [id, callback] of window.__TAURI_INTERNALS__.callbacks) {
        if (!callback.__e2eTap) {
          const tapped = (data) => {
            const frame = data?.message?.frame;
            if (frame?.kind === "event" && frame.type === "reply" && typeof frame.req === "string") {
              window.__e2eReplies[frame.req] = frame;
            }
            return callback(data);
          };
          tapped.__e2eTap = true;
          window.__TAURI_INTERNALS__.callbacks.set(id, tapped);
        }
      }
      return window.__TAURI_INTERNALS__.invoke("engine_send", { request }).then(
        () => null,
        (reason) => String(reason),
      );
    },
    { ...fields, type, req },
  );
  if (error !== null) {
    throw new Error(`the ${type} request was not sent: ${error}`);
  }
  // As text: a reply's `result` is the engine's JSON, which WebDriver hands back whole that way.
  const text = await waitUntil(() => browser.execute((id) => (window.__e2eReplies?.[id] ? JSON.stringify(window.__e2eReplies[id]) : null), req), {
    timeout,
    message: `the reply to ${type} ${req}`,
  });
  return JSON.parse(text);
}

/**
 * The Preview of the flow `flow` of `repo` on the issue `ref` (`owner/repo#n` or its link; board 3.7, D22: it never
 * rates), as the Flows tab's Preview asks it (`flow.preview`): resolves with the reply frame, its `result` a
 * `FlowPreview` (`{title, rows: [{key, number, name, verdict}], needsYou}`).
 */
export function previewFlow(repo, flow, ref, options) {
  return engineRequest("flow.preview", { repo, flow, ref }, options);
}

/**
 * Changes the flow of `item` to `flow` (a `FlowId`) before its first start, as the Item panel's Change flow does
 * (user-flow P4, the `changeFlow` command): sends the command through `engine_send`, throws when the engine refused it
 * (its `note`), and waits until the Item and its row on the open start card name the flow. Resolves with the Item.
 */
export async function changeFlow(item, flow, { timeout = 60_000 } = {}) {
  const { doc } = await sendInboxDoc("command", { type: "changeFlow", item, flow }, { timeout });
  if (doc.note !== null) {
    throw new Error(`the engine refused to change ${item}'s flow to ${flow}: ${doc.note}`);
  }
  return waitForItem(item, (shown) => shown.flow === flow && gateQuestions().some(([, question]) => question.rows?.some((row) => row.item === item && row.flow === flow)), {
    timeout,
    message: `${item} on the flow ${flow}, its start card row too`,
  });
}

/** The built-in code flows {@link featureOnStartCard} moves to Feature: Quick fix and Quick task. */
const TO_FEATURE = CODE_FLOWS.filter((flow) => flow !== "feature");

/**
 * Puts each row of the live batch's open start card that is on Quick fix or Quick task on Feature before the Start (the
 * start card's chip, as {@link changeFlow} sends it), and resolves with the start card's id then: since user-flow P4
 * (D4) a small, clear and safe rating proposes Quick fix, which asks no QA card and approves its plan by itself, so a
 * spec that answers a QA or a plan card picks Feature first. A row on Feature, on Research or Brainstorm (a try's own
 * pick) or on a user flow is left as it is.
 */
export async function featureOnStartCard({ timeout = 60_000 } = {}) {
  const [[, card]] = gateQuestions();
  const moved = (card.rows ?? []).filter((row) => TO_FEATURE.includes(row.flow)).map((row) => row.item);
  for (const item of moved) {
    await changeFlow(item, "feature", { timeout });
  }
  const done = (rows) => rows.every((row) => !moved.includes(row.item) || row.flow === "feature");
  return waitUntil(() => gateQuestions().length === 1 && done(gateQuestions()[0][1].rows) && gateQuestions()[0][0], {
    timeout,
    message: "the start card with its Quick fix and Quick task rows on Feature",
  });
}

/**
 * Sends a `request` doc of `text` as the add dialog does, through `engine_send` (never through a screen
 * of the HUD): `type` is `"text"`, or `"issue"` for an issue URL or reference, whose `repo` is the
 * `owner/name` the text names; `hold` is "Hold for my Yes" (its loose Item asks its own start card).
 * Waits until the engine took it; resolves with the doc as taken.
 */
export async function sendRequest(text, { type = "text", repo = null, hold = false } = {}) {
  const { doc } = await sendInboxDoc("request", { type, repo, text, attachments: [], hold });
  return doc;
}

/**
 * Sends an `addWork` doc of the links `refs` (`owner/repo#n`) as the Add work dialog does (board 4.1), through
 * `engine_send`, never through a screen of the HUD: each ref becomes a loose Item, rated; `hold` is "Hold for my Yes"
 * (its Item asks its own start card, `<item>-start-<k>`; without it a loose Item starts once rated). Waits until the
 * engine took it; resolves with the doc as taken (its `items` the Items it made, its `note` why none was).
 */
export async function addWork(refs, { hold = false, timeout = 60_000 } = {}) {
  const { doc } = await sendInboxDoc("addWork", { refs, hold }, { timeout });
  return doc;
}

/**
 * Answers the issue draft card (board 4.2, `<request id>-draft`) of the taken text request `text` with "Continue
 * without an issue" (a request Item of the words, no issue made), on its card, and waits until the engine took the
 * `issueDraft` doc; resolves with the request doc as it is then (its `item` named).
 */
export async function continueWithoutIssue(text, { timeout = 60_000 } = {}) {
  const [id] = await waitUntil(() => Object.entries(readStore().inbox).find(([, doc]) => doc.kind === "request" && doc.text === text && doc.doneAt), {
    timeout,
    message: `the request ${JSON.stringify(text)} taken`,
  });
  const draft = `${id}-draft`;
  await waitUntil(() => readStore().hud.questions?.[draft], { timeout, message: `the issue draft card ${draft}` });
  const button = `[data-testid='question-${draft}'] [data-action='continue-without-issue'][data-question='${draft}']`;
  await waitInPage((selector) => document.querySelector(selector) !== null, [button], { timeout, message: `${draft}'s Continue without an issue` });
  await waitAtRest(`[data-testid='question-${draft}']`);
  await $(button).click();
  await waitForTaken((doc) => doc.kind === "issueDraft" && doc.request === id && doc.create === false, `the issueDraft of ${id} taken`, timeout);
  return waitUntil(() => readStore().inbox[id]?.item && readStore().inbox[id], { timeout, message: `the request ${id}'s Item` });
}

/** The start docs in `store.json` (protocol 9: `newBatch` docs), oldest first (their ids begin with the time). */
export function startDocs() {
  return Object.entries(readStore().inbox)
    .filter(([, doc]) => doc.kind === "newBatch")
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([, doc]) => doc);
}

/** The newest batch of the stored `hud`'s workspace, or null: the batch a spec of one batch drives. */
export function liveBatch(hud = readStore().hud) {
  return Object.values(hud?.workspace?.batches ?? {}).reduce((newest, batch) => (newest === null || batch.beganAt >= newest.beganAt ? batch : newest), null);
}

/** The batch `id` of the stored `hud`'s workspace, or null. */
export function batchOf(id, hud = readStore().hud) {
  return hud?.workspace?.batches?.[id] ?? null;
}

/**
 * Whether the Question `[id, question]` is batch `batch`'s start card (board 4.4, user-flow P3 Task 4): a `start`
 * Question of that batch, or the old gate a store of schema 7 held, a `confirm` `<batch id>-<k>`. The one place that
 * says what a start card is, so a spec never filters by a prefix or a kind of its own.
 */
export function isStartCardOf(batch, [id, question]) {
  if (question.kind === "start") {
    return question.batch === batch;
  }
  return question.kind === "confirm" && new RegExp(`^${batch}-\\d+$`).test(id);
}

/** Whether the Question `[id, question]` has a taken answer (the engine keeps an answered card in `questions`). */
function isAnswered([id, question], inbox) {
  return Object.values(inbox ?? {}).some(
    (doc) => doc.kind === "answer" && doc.question === id && doc.doneAt && (doc.questionAskedAt === undefined || doc.questionAskedAt === question.askedAt),
  );
}

/** The open start cards of batch `batch` (by default the live one), as `[id, question]`. */
export function startCards(batch = liveBatch()?.id, store = readStore()) {
  return Object.entries(store.hud?.questions ?? {}).filter((entry) => isStartCardOf(batch, entry) && !isAnswered(entry, store.inbox));
}

/** The open start cards of the live batch, as `[id, question]`: what a spec of one batch calls its gate. */
export function gateQuestions() {
  return startCards();
}

/** Whether the Question `[id, question]` is a start card of the live batch of `hud` ({@link isStartCardOf}). */
export function isGateEntry(entry, hud = readStore().hud) {
  return isStartCardOf(liveBatch(hud)?.id, entry);
}

/** The open start card of a loose Item `item` (`<item>-start-<k>`), as `[id, question]`, or undefined. */
export function looseStartCard(item, store = readStore()) {
  return Object.entries(store.hud?.questions ?? {}).find((entry) => entry[1].kind === "start" && entry[1].batch === null && entry[1].item === item && !isAnswered(entry, store.inbox));
}

/** The Items a start card lists, in its order: a `start` Question's rows, an old gate's `items`. */
export function cardItems(question) {
  return question.kind === "start" ? question.rows.map((row) => row.item) : (question.items ?? []);
}

/**
 * Whether batch `batch` (by default the live one) waits at its start card: past its Board commit (it holds the
 * source's repositories, which a booting batch does not), its ratings settled, and a start card asked.
 */
export function settled(state = readStore(), batch = undefined) {
  // A spec may pass the stored `hud` alone: the answers are read from the store's inbox then.
  const store = state.hud === undefined ? { hud: state, inbox: readStore().inbox } : state;
  batch ??= liveBatch(store.hud)?.id;
  const found = batchOf(batch, store.hud);
  return found?.state === "open" && (found.repos ?? []).length > 0 && startCards(batch, store).length > 0;
}

/**
 * Waits until batch `batch` (by default the live one) waits at its start card, with `items` its rows' Items in order
 * when given, and resolves with the card's id: the one open start card of the batch.
 */
export function waitForGate({ items, batch, timeout = 60_000 } = {}) {
  const which = () => batch ?? liveBatch()?.id;
  return waitUntil(
    () => {
      const store = readStore();
      const open = startCards(which(), store);
      return settled(store, which()) && open.length === 1 && (items === undefined || JSON.stringify(cardItems(open[0][1])) === JSON.stringify(items)) && open[0][0];
    },
    { timeout, message: items === undefined ? `the batch ${which()} at its start card` : `the start card of ${which()} with the rows ${JSON.stringify(items)}` },
  ).catch((error) => {
    throw new Error(`${error.message}; the start cards are ${startCards(which()).map(([id, question]) => `${id}: ${JSON.stringify(cardItems(question))}`).join("; ") || "none"}`);
  });
}

/** A machine's agents at once as the engine stores it: 2, the default, when the store names none. */
const agentsOf = (host) => host.settings?.agentsAtOnce ?? 2;

/**
 * Caps every machine's agents at once at `agents` (`hosts.set`, as Settings › Limits and usage's Apply does; issue #35:
 * the machine's is the one limit, a batch has none of its own): a machine that runs more runs `agents`, one that runs
 * fewer keeps its number, as a batch's own limit bound below the machine's before. Waits until the engine stored it.
 */
export async function capMachinesAgents(agents) {
  const hosts = readStore().hosts ?? [];
  if (hosts.every((host) => agentsOf(host) <= agents)) {
    return;
  }
  const capped = hosts.map(({ name, kind, settings }) => ({ name, kind, settings: { ...settings, agentsAtOnce: Math.min(agentsOf({ settings }), agents) } }));
  // Sent as sendInboxDoc sends, and read back from the store: at a spec's first step the HUD may hold no channel
  // yet, so engineRequest's tap would never see the reply (a refused list never reaches the store, and times out).
  const error = await browser.execute(
    (request) => window.__TAURI_INTERNALS__.invoke("engine_send", { request }).then(
      () => null,
      (reason) => String(reason),
    ),
    { type: "hosts.set", req: `cap-${agents}-${Math.random().toString(36).slice(2, 8)}`, hosts: capped },
  );
  if (error !== null) {
    throw new Error(`hosts.set with at most ${agents} agents at once was not sent: ${error}`);
  }
  await waitUntil(() => (readStore().hosts ?? []).every((host) => agentsOf(host) <= agents), { message: `every machine at most ${agents} agents at once` });
}

/**
 * Sends the `newBatch` doc of `source` (the engine's `Source`: `{type: "iteration", project: "acme/7"}`,
 * or a hand-picked `{type: "list", refs: ["owner/repo#n"]}`), first capping every machine's agents at once at
 * `agentsAtOnce` when given ({@link capMachinesAgents}; issue #35: the machine's is the one limit), as the
 * HUD does: through `engine_send`, as Apply does, never through a screen of the HUD, so the harness
 * does not depend on one. Resolves with the doc as the engine took it (`batch` is the batch's id, `note`
 * says why none was made). It checks the taken doc holds what was sent before any rating can run (the
 * cost guard of the acceptance tries: the machines' agents at once, set first, and the source): a doc that does not
 * closes the batch it made ({@link closeBatch}) and throws.
 */
export async function sendNewBatch(source, { agentsAtOnce, name = null, newItems = "ask", timeout = 60_000 } = {}) {
  if (agentsAtOnce !== undefined) {
    await capMachinesAgents(agentsAtOnce);
  }
  const { doc } = await sendInboxDoc("newBatch", { source, name, newItems }, { timeout });
  if (!sameValue(doc.source, source)) {
    if (doc.batch) {
      await closeBatch(doc.batch).catch(() => {});
    }
    throw new Error(`the taken newBatch doc reads ${JSON.stringify(doc.source ?? null)}, not ${JSON.stringify(source)}: its batch was closed`);
  }
  return doc;
}

/** Whether two JSON values are equal, whatever the order of an object's keys. */
export function sameValue(a, b) {
  if (Array.isArray(a) || Array.isArray(b)) {
    return Array.isArray(a) && Array.isArray(b) && a.length === b.length && a.every((value, at) => sameValue(value, b[at]));
  }
  if (a !== null && b !== null && typeof a === "object" && typeof b === "object") {
    const keys = Object.keys(a);
    return keys.length === Object.keys(b).length && keys.every((key) => Object.hasOwn(b, key) && sameValue(a[key], b[key]));
  }
  return a === b;
}

/**
 * Starts a batch (see {@link sendNewBatch}) and waits for its start card: the doc is taken without a
 * note, the board is committed, its Items rated (the fake `claude`), and the start card
 * (`<batch id>-<k>`) is asked. Resolves with the `newBatch` doc as taken.
 */
export async function newBatch(source, options = {}) {
  const done = await sendNewBatch(source, options);
  if (done.note !== null) {
    throw new Error(`the engine made no batch of the newBatch doc: ${done.note}`);
  }
  await waitUntil(() => settled(readStore(), done.batch) && done, { timeout: options.timeout ?? 60_000, message: `the batch ${done.batch} at its start card` });
  return done;
}

/** The `Source` of a project's current iteration: what the old start line `acme/7` meant. */
export function iterationOf(project) {
  return { type: "iteration", project };
}

/**
 * Types `text` over whatever the field at `selector` holds, as a viewer does: the field's text
 * selected and deleted by key, then `text` typed, and the field read back. Never `setValue` on
 * a start screen field: the HUD keeps the viewer's line and caps across New run (`useStartChoice`),
 * and `setValue`'s WebDriver Element Clear empties the DOM behind React's back (the input's value
 * tracker records the programmatic write, so no `onChange` fires and the state keeps the old
 * text); the screen's next commit (a snapshot, a tick) then writes the old text back under the
 * keys, which append to it: `acme/7acme/7`, "Not a scope". Key events edit the value in a way
 * React sees, so the state is empty before the first typed key lands.
 *
 * `webdriverio` is imported here, not at the top: `scenarios.test.mjs` loads this module under
 * the root `npm test`, where `e2e-app/node_modules` need not exist (CI's `ubuntu` job).
 */
export async function typeOver(selector, text) {
  const { Key } = await import("webdriverio");
  const field = await $(selector);
  await field.click();
  await browser.keys([Key.Ctrl, "a"]);
  await browser.keys(Key.Backspace);
  await field.addValue(text);
  await expect(field).toHaveValue(text);
}

/**
 * Closes the live batch ({@link closeBatch}) and starts another of `source` (see {@link newBatch}). Resolves with the
 * new `newBatch` doc as taken.
 */
export async function closeAndNewBatch(source, options = {}) {
  await closeBatch();
  return newBatch(source, options);
}

/**
 * Closes batch `batch` (by default the live one) as its menu's Close does: a `batchSettings` doc with `close`, sent
 * through `engine_send`. Waits until the batch is closed and resolves with the doc as taken.
 */
export async function closeBatch(batch = liveBatch()?.id) {
  const { doc } = await sendInboxDoc("batchSettings", { batch, newItems: null, close: true });
  if (doc.note !== null) {
    throw new Error(`the engine did not close ${batch}: ${doc.note}`);
  }
  await waitUntil(() => batchOf(batch)?.state === "closed", { message: `the batch ${batch} closed` });
  return doc;
}

function cmdline(pid) {
  try {
    return readFileSync(`/proc/${pid}/cmdline`, "utf8").split("\0").filter(Boolean);
  } catch {
    return null; // It ended while being read.
  }
}

/** The pids of the live `jarvis-engine` processes serving this spec's data folder. */
export function engines() {
  const dir = dataDir();
  return readdirSync("/proc")
    .filter((name) => /^\d+$/.test(name))
    .map(Number)
    .filter((pid) => {
      const args = cmdline(pid);
      if (!args || !args[0]?.endsWith("jarvis-engine") || isZombie(pid)) {
        return false;
      }
      const at = args.indexOf("--data-dir");
      return at >= 0 && args[at + 1] === dir;
    });
}

function isZombie(pid) {
  try {
    // The state follows the parenthesised command name: `pid (comm) S ppid …`.
    const stat = readFileSync(`/proc/${pid}/stat`, "utf8");
    return stat.slice(stat.lastIndexOf(")") + 2).startsWith("Z");
  } catch {
    return true;
  }
}

/** A process's argv from `/proc/<pid>/cmdline`, or `[]` when it is gone. */
export function argvOf(pid) {
  try {
    return readFileSync(`/proc/${pid}/cmdline`, "utf8").split("\0").filter(Boolean);
  } catch {
    return [];
  }
}

/**
 * Whether `argv0` is a `claude`: named so, or a file under a `claude/versions/` folder (the
 * installer's `~/.local/share/claude/versions/<v>`, which a process may show as its argv0).
 */
function isClaude(argv0) {
  return basename(argv0) === "claude" || /(^|\/)claude\/versions\/[^/]+$/.test(argv0);
}

/** The `claude --bg` processes a session must leave alone: the shared daemon and its hosts. */
const SHARED_CLAUDE = ["daemon run", "bg-pty-host", "bg-spare"];

/**
 * Which of `processes` (`{ pid, argv }`) the session-end sweep kills. Under a real acceptance
 * (`acceptance` set and none of `merge-fake` and `ssh-fake`) the first `claude --bg` may have started the shared
 * transient daemon with this session's env: it, any `--bg` session the user started meanwhile
 * and every `claude` are kept, each with why. A fake session kills them all.
 */
export function sweepPlan(processes, acceptance) {
  const real = Boolean(acceptance) && !["merge-fake", "ssh-fake"].includes(acceptance);
  const kill = [];
  const keep = [];
  for (const { pid, argv } of processes) {
    const line = argv.join(" ");
    const why = !real
      ? null
      : isClaude(argv[0] ?? "")
        ? "a claude process"
        : SHARED_CLAUDE.find((marker) => line.includes(marker));
    if (why) {
      keep.push({ pid, why });
    } else {
      kill.push(pid);
    }
  }
  return { kill, keep };
}

/**
 * The live processes whose environment holds `entry` (`NAME=value`): the app a spec started,
 * its engine and WebKit's helpers all inherit the spec's `XDG_DATA_HOME`.
 */
export function processesWithEnv(entry) {
  return readdirSync("/proc")
    .filter((name) => /^\d+$/.test(name))
    .map(Number)
    .filter((pid) => {
      try {
        return readFileSync(`/proc/${pid}/environ`, "utf8").split("\0").includes(entry) && !isZombie(pid);
      } catch {
        return false;
      }
    });
}

/** The parent of `pid`. */
export function parentOf(pid) {
  const stat = readFileSync(`/proc/${pid}/stat`, "utf8");
  return Number(stat.slice(stat.lastIndexOf(")") + 2).split(" ")[1]);
}

/** Whether `pid` is a live (not zombie) process. */
export function isAlive(pid) {
  return cmdline(pid) !== null && !isZombie(pid);
}

/**
 * Polls `check` in the page (`browser.execute(check, ...args)`) until it returns a truthy value,
 * which it returns. The check reads the DOM where it is, so it holds no element handle: a node
 * the HUD re-renders between two polls (as a new engine generation's first snapshot does) can
 * never go stale under it, as an `expect($(…))` wait can.
 */
export function waitInPage(check, args = [], options = {}) {
  return waitUntil(() => browser.execute(check, ...args), options);
}

/**
 * Waits until the element at `selector` is in the page and at rest: no animation that ends runs
 * on it, under it or on a node it sits in. A press on an element that still moves (a Question's row
 * folding in, 250 ms; a cell's flip, 300 ms, which runs on the hex's `.cell` around the button) can
 * land beside it: the press and its release hit different elements, and no click reaches it.
 * The HUD renders such motion with the view that calls for it (`ui/src/store/pump.ts`), so an
 * element at rest here stays at rest until the next snapshot; a snapshot can still move it with no
 * motion at all (the hive re-ranks at once), which {@link select} answers by pressing again. An
 * endless animation does not count: an open card's glow and a cell's breath (board 0.1) loop in
 * place, never move what a press lands on, and never end.
 */
export function waitAtRest(selector, options = {}) {
  const atRest = (sel) => {
    const element = document.querySelector(sel);
    if (!element) {
      return false;
    }
    const animations = element.getAnimations({ subtree: true });
    for (let node = element.parentElement; node; node = node.parentElement) {
      animations.push(...node.getAnimations());
    }
    return animations.every((animation) => animation.effect?.getComputedTiming().iterations === Infinity);
  };
  return waitInPage(atRest, [selector], {
    message: `${selector} at rest`,
    ...options,
  });
}

/**
 * Saves a screenshot of the window as `<name>.png` in `JARVIS_E2E_SHOTS`, else in
 * `target/e2e-app/<spec>/`, prints its path and returns it: the look a judge reads.
 */
export async function shot(spec, name) {
  const dir = resolve(process.env.JARVIS_E2E_SHOTS ?? fileURLToPath(new URL(`../target/e2e-app/${spec}`, import.meta.url)));
  mkdirSync(dir, { recursive: true });
  const path = join(dir, `${name}.png`);
  await browser.saveScreenshot(path);
  console.log(`[${spec}] screenshot ${path}`);
  return path;
}

/**
 * Selects an Item's hex (a press once it is {@link waitAtRest at rest}), and waits until it is the
 * selected one, so its panel and cards show. It presses a hex that already shows pressed too: with
 * no selection the HUD shows the hive's first cell as selected, and that one changes when the hive
 * re-ranks (CI run 44113581851: #21 merged, the panel moved to #22). Only a press keeps the
 * selection on `id`, so "selected" is the hex pressed and the HUD's stored choice
 * (`SELECTED_KEY` in `ui/src/components/App.tsx`) on `id`.
 *
 * It presses again until that holds: a snapshot that lands between the rest check and the press
 * re-ranks the hive at once, with no motion to wait for, and the press lands on the cell that took
 * the place (CI run 44965285061: agents-guard's press on #6 selected #5 as #6's proposal moved it).
 *
 * `territory`: `id` is an umbrella that leads a territory (issue #45, design U1), which has no hex of its own: its
 * tab (`Territory.Tab`, `tab-<id>`, a desktop's) is pressed instead, and opens the umbrella's panel as a hex does.
 */
export async function select(id, { territory = false } = {}) {
  const hex = `[data-testid='${territory ? "tab" : "hex"}-${id}']`;
  const selected = () =>
    browser.execute(
      (sel, item) => document.querySelector(sel)?.getAttribute("aria-pressed") === "true" && localStorage.getItem("jarvisHud.selected") === item,
      hex,
      id,
    );
  await waitUntil(
    async () => {
      await waitAtRest(hex);
      await $(hex).click();
      return waitUntil(selected, { timeout: 2_000, message: `${id} selected` }).catch(() => false);
    },
    { message: `${id} selected` },
  );
}

/**
 * Waits until the HUD is back on a running engine: no engine banner (`restarting`, `stopped`)
 * is in the page.
 */
export function waitForEngineBack({ timeout = 30_000 } = {}) {
  return waitInPage(() => document.querySelector("[data-testid='engine-status']") === null, [], {
    timeout,
    message: "the HUD back on a running engine (no engine banner)",
  });
}

/** Polls `check` until it returns a truthy value, which it returns; throws `message` after `timeout` ms. */
export async function waitUntil(check, { timeout = 20_000, interval = 100, message = "condition" } = {}) {
  const deadline = Date.now() + timeout;
  for (;;) {
    const value = await check();
    if (value) {
      return value;
    }
    if (Date.now() > deadline) {
      throw new Error(`timed out after ${timeout} ms waiting for ${message}`);
    }
    await new Promise((resolve) => setTimeout(resolve, interval));
  }
}

/** Every distinct engine pid seen while polling for `duration` ms. */
export async function enginesSeenFor(duration) {
  const seen = new Set();
  const deadline = Date.now() + duration;
  while (Date.now() < deadline) {
    for (const pid of engines()) {
      seen.add(pid);
    }
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  return seen;
}

/** The HUD's root once the page has rendered it. */
export async function hud() {
  const root = await $("[data-hud]");
  await root.waitForExist({ timeout: 30_000 });
  return root;
}

/**
 * Starts recording, in the page, every engine banner state the HUD shows ("ready" while there
 * is none). A MutationObserver sees each React commit, so a state that lasts only a moment (the
 * 1 s `restarting` before the first restart) is recorded too, however slow the driver polls. A
 * reload drops the recorder.
 */
export async function recordBannerStates() {
  await browser.execute(() => {
    const seen = [];
    window.__e2eBannerStates = seen;
    const note = () => {
      const state = document.querySelector("[data-testid='engine-status']")?.getAttribute("data-state") ?? "ready";
      if (seen.at(-1) !== state) {
        seen.push(state);
      }
    };
    new MutationObserver(note).observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ["data-state"] });
    note();
  });
}

/** The banner states recorded since the last call (or since recording began), in order. */
export async function takeBannerStates() {
  return browser.execute(() => window.__e2eBannerStates.splice(0));
}

/**
 * Starts recording, in the page, every text the GitHub and host notice shows ("" while there is
 * none), as `recordBannerStates` records the engine banner: a MutationObserver sees a notice
 * that lasts less than a driver poll. A reload drops the recorder.
 */
export async function recordLiveNotices() {
  await browser.execute(() => {
    const seen = [];
    window.__e2eLiveNotices = seen;
    const note = () => {
      const text = document.querySelector("[data-testid='live-notice']")?.textContent ?? "";
      if (seen.at(-1) !== text) {
        seen.push(text);
      }
    };
    new MutationObserver(note).observe(document.body, { subtree: true, childList: true, characterData: true });
    note();
  });
}

/** The notice texts recorded since the last call (or since recording began), in order. */
export function takeLiveNotices() {
  return browser.execute(() => window.__e2eLiveNotices.splice(0));
}

/**
 * Starts recording, in the page, each `<data-word>` or `<data-word>/<data-sub>` the cell of `item` shows (its
 * `HexCell` root, the parent of the Item's own hex: a fold's cell carries a `data-word` too), as
 * `recordBannerStates` records the banner: a MutationObserver sees a step shorter than a driver
 * poll. The cell may not exist yet: nothing is recorded until it does. A reload drops the recorder.
 */
export async function recordCellLooks(item) {
  await browser.execute((id) => {
    const seen = [];
    window.__e2eCellLooks = seen;
    // The last look, apart from `seen`, which `takeCellLooks` empties.
    let last = null;
    const note = () => {
      const cell = document.querySelector(`[data-testid='hex-${id}']`)?.parentElement;
      const sub = cell?.getAttribute("data-sub");
      const look = cell ? `${cell.getAttribute("data-word")}${sub ? `/${sub}` : ""}` : null;
      if (look !== null && look !== last) {
        last = look;
        seen.push(look);
      }
    };
    new MutationObserver(note).observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ["data-word", "data-sub"] });
    note();
  }, item);
}

/** The cell looks recorded since the last call (or since recording began), in order. */
export function takeCellLooks() {
  return browser.execute(() => window.__e2eCellLooks.splice(0));
}

/**
 * Plays the debug shell's sequence through its debug-only command `dev_play_sequence` (the tray's
 * "Play a sequence"; WebDriver cannot click a tray). Resolves once the seed landed, with `null`,
 * or with the shell's refusal as a sentence.
 */
export function playSequence() {
  return browser.execute(() =>
    window.__TAURI_INTERNALS__.invoke("dev_play_sequence").then(
      () => null,
      (error) => String(error),
    ),
  );
}

/**
 * Starts `fake-github --fixtures <fixtures>`; resolves with the process and its URL once it
 * printed `listening <url>`.
 */
export function startFakeGithub(binary, fixtures) {
  return listening("fake-github", spawn(binary, ["--fixtures", fixtures], { stdio: [null, "pipe", "inherit"] }));
}

/**
 * Starts `fake-installer --root <root> --claude <claude> --gh <gh>` (`testkit::installer`, user-flow P5); resolves with
 * the process and its base URL once it printed `listening <url>`.
 */
export function startFakeInstaller(binary, { root, claude, gh }) {
  return listening("fake-installer", spawn(binary, ["--root", root, "--claude", claude, "--gh", gh], { stdio: [null, "pipe", "inherit"] }));
}

/** The file in a machine's home the fake installer's `claude` script appends `claude` to (`testkit::installer::HOME_LOG`). */
export const INSTALLER_HOME_LOG = ".jarvis-fake-installer.log";

/** Each install the fake installer's script ran in the home `home`, oldest first: none on a machine nobody ticked (Review Focus 1). */
export function installsIn(home) {
  try {
    return readFileSync(join(home, INSTALLER_HOME_LOG), "utf8").split("\n").filter(Boolean);
  } catch {
    return [];
  }
}

/** Each request the session's fake installer took, `GET <path>`, oldest first (`<JARVIS_E2E_INSTALLER_ROOT>/requests.log`). */
export function installerRequests() {
  const root = process.env.JARVIS_E2E_INSTALLER_ROOT;
  if (!root) {
    throw new Error("JARVIS_E2E_INSTALLER_ROOT is not set: the scenario is not marked installer, or wdio.conf.mjs did not run");
  }
  return readFileSync(join(root, "requests.log"), "utf8").split("\n").filter(Boolean);
}

/**
 * Starts `reviewer-proxy.mjs --upstream <upstream>` (Ruling 3C-P1); resolves with the process and its
 * URL once it printed `listening <url>`.
 */
export function startReviewerProxy(upstream) {
  const proxy = fileURLToPath(new URL("./reviewer-proxy.mjs", import.meta.url));
  return listening("reviewer-proxy", spawn(process.execPath, [proxy, "--upstream", upstream], { stdio: [null, "pipe", "inherit"] }));
}

/** Resolves with `{child, url}` once the server `child` printed `listening <url>`. */
function listening(what, child) {
  return new Promise((done, fail) => {
    // A server that did not listen is killed: nothing else holds it, and it serves until killed.
    const refuse = (error) => {
      child.kill();
      fail(error);
    };
    child.once("error", refuse);
    child.once("exit", (code) => fail(new Error(`${what} exited (${code}) before it listened`)));
    createInterface({ input: child.stdout }).once("line", (line) => {
      const url = /^listening (\S+)$/.exec(line)?.[1];
      if (url) {
        child.removeAllListeners("exit");
        done({ child, url });
      } else {
        refuse(new Error(`${what} said ${JSON.stringify(line)}, not \`listening <url>\``));
      }
    });
  });
}

/** `url`'s `owner/name` when it is a GitHub remote, in lower case: GitHub's names ignore case. */
function repoOfRemote(url) {
  return /github\.com[:/]([A-Za-z0-9_.-]+)\/([A-Za-z0-9_.-]+?)(?:\.git)?\/?$/i.exec(url)?.slice(1).join("/").toLowerCase();
}

/** The `origin` URL in `config`, the text of a `.git/config`. */
function originOf(config) {
  const section = /^\s*\[remote\s+"origin"\]\s*$([\s\S]*?)(?=^\s*\[|(?![\s\S]))/m.exec(config)?.[1] ?? "";
  return /^\s*url\s*=\s*(.+?)\s*$/m.exec(section)?.[1];
}

/**
 * The canonical folders under `roots` that hold a clone of `repo`, as the helper scans them
 * (`engine/src/helper/clones.rs`): a `.git` folder whose `origin` is the repository, at depth 1 or
 * 2, skipping hidden folders, `node_modules`, symlinks and the inside of a clone.
 */
export function clonesOf(roots, repo) {
  const found = [];
  const visit = (dir, depth) => {
    let entries;
    try {
      entries = readdirSync(dir, { withFileTypes: true });
    } catch {
      return;
    }
    for (const entry of entries.toSorted((a, b) => (a.name < b.name ? -1 : 1))) {
      if (!entry.isDirectory() || entry.name.startsWith(".") || entry.name === "node_modules") {
        continue;
      }
      const child = join(dir, entry.name);
      const git = join(child, ".git");
      if (existsSync(git)) {
        try {
          if (repoOfRemote(originOf(readFileSync(join(git, "config"), "utf8")) ?? "") === repo.toLowerCase()) {
            found.push(realpathSync(child));
          }
        } catch {
          // A `.git` file: a worktree, a leaf.
        }
      } else if (depth < 2) {
        visit(child, depth + 1);
      }
    }
  };
  for (const root of roots) {
    visit(root, 1);
  }
  return found;
}

/** The reviewer proxy's URL for this spec's app. */
function proxyUrl() {
  const url = process.env.JARVIS_E2E_PROXY_URL;
  if (!url) {
    throw new Error("JARVIS_E2E_PROXY_URL is not set: the scenario names no proxyUpstream, or wdio.conf.mjs did not run");
  }
  return url;
}

/** Tells the reviewer proxy `reviewer-a` approved `head` of PR `pr` of `repo` (`POST /_proxy/approve`). */
export async function proxyApprove(repo, pr, head) {
  const response = await fetch(`${proxyUrl()}/_proxy/approve`, { method: "POST", body: JSON.stringify({ repo, pr, head }) });
  if (response.status !== 204) {
    throw new Error(`the reviewer proxy refused the approval: ${response.status} ${await response.text()}`);
  }
}

/** What the reviewer proxy answered itself and the merges it forwarded (`GET /_proxy/recorded`): `{requestReviews: [variables, …], merges: [variables, …]}`. */
export async function proxyRecorded() {
  const response = await fetch(`${proxyUrl()}/_proxy/recorded`);
  if (response.status !== 200) {
    throw new Error(`the reviewer proxy's readout answered ${response.status} ${await response.text()}`);
  }
  return response.json();
}

/**
 * The machine the app's local host stands for, under `dir`: a stub `gh` logged in as
 * {@link ME}, and one clone root per repository (`<dir>/clones/<name>/<name>`), so dropping a
 * root drops exactly that clone. Each clone is a git repository with one empty commit
 * ({@link makeClone}): the fake `claude` makes a git worktree in it, and the engine pushes a
 * Worker's branch from it (user-flow P1 Task 10) to a local bare repository, never to GitHub.
 */
export function buildSite(dir, repos) {
  const ghPath = join(dir, "bin", "gh");
  mkdirSync(join(dir, "bin"), { recursive: true });
  writeFileSync(ghPath, ghStub({ login: ME, signedIn: true, state: join(dir, "gh-state") }), { mode: 0o755 });
  const cloneRoots = {};
  for (const repo of repos) {
    const name = repo.split("/")[1];
    const root = join(dir, "clones", name);
    makeClone(join(root, name), repo, join(dir, "origins", `${name}.git`));
    cloneRoots[repo] = root;
  }
  return { ghPath, cloneRoots };
}

/**
 * The clone `clone` of `repo`: a git repository with one empty commit on `main` (always
 * `5f06c59ef44e3b62185c4edd8b18e7ae16f6492f`), its `origin`
 * `git@github.com:<repo>.git` (what the scan reads) and its push URL the bare repository `bare`
 * (made here), so every push of the engine's lands there and none reaches GitHub; a fetch of `origin` is rewritten to
 * the bare repository too, whose `main` is that first commit.
 */
export function makeClone(clone, repo, bare) {
  // A fixed author, date and message: the first commit is always `5f06c59…`, the commit the fake
  // Workers' `READY:` lines name (the engine pushes only the commit the checks passed on, R35).
  mkdirSync(clone, { recursive: true });
  mkdirSync(bare, { recursive: true });
  git(bare, "init", "-q", "--bare", "-b", "main");
  git(clone, "init", "-q", "-b", "main");
  git(clone, "remote", "add", "origin", `git@github.com:${repo}.git`);
  git(clone, "config", "remote.origin.pushurl", bare);
  // A fetch of `origin` (the base before a conflict round, P1 Task 11) reads the bare repository too.
  git(clone, "config", `url.${bare}.insteadOf`, `git@github.com:${repo}.git`);
  git(clone, "commit", "-q", "--allow-empty", "-m", "first");
  git(clone, "push", "-q", bare, "main");
}

/**
 * `git <args>` in `cwd` as {@link makeClone} commits: no system or global config, a fixed author
 * and date, so a commit's SHA depends on its tree, its parent and its message only.
 */
function git(cwd, ...args) {
  const date = "2026-11-01T12:00:00Z";
  const env = { ...process.env, GIT_CONFIG_NOSYSTEM: "1", GIT_CONFIG_GLOBAL: "/dev/null", GIT_AUTHOR_DATE: date, GIT_COMMITTER_DATE: date };
  return execFileSync("git", ["-c", "user.name=acme-demo", "-c", "user.email=acme-demo@example.com", "-c", "commit.gpgsign=false", ...args], { cwd, env, stdio: "pipe" });
}

/**
 * Writes `files` (path to text) into the clone `clone` and commits them on its branch with the
 * message `message`, as {@link makeClone} commits; resolves with the new commit's SHA, the same on
 * every machine for the same files on the same parent.
 */
export function commitFiles(clone, files, message) {
  for (const [path, text] of Object.entries(files)) {
    mkdirSync(dirname(join(clone, path)), { recursive: true });
    writeFileSync(join(clone, path), text);
  }
  git(clone, "add", "--", ...Object.keys(files));
  git(clone, "commit", "-q", "-m", message);
  return git(clone, "rev-parse", "HEAD").toString().trim();
}

/**
 * `env` without `npm_config_prefix` (any case), which `npm --prefix e2e-app test` sets for the
 * scripts it runs: nvm refuses to load under it, so the user's interactive shell, whose `PATH`
 * the helper runs a repository's commands on, would find no `node` and no `npm`. npm's other
 * variables (a proxy, a registry, a cache) stay. Also without `WAYLAND_DISPLAY` and with
 * `GDK_BACKEND=x11` (P5-R39): WSLg sets `WAYLAND_DISPLAY=wayland-0`, and GTK then draws the app on
 * the user's screen, whatever `DISPLAY` xvfb-run set.
 */
export function appEnv(env) {
  const kept = Object.entries(env).filter(([name]) => name.toLowerCase() !== "npm_config_prefix" && name !== "WAYLAND_DISPLAY" && name !== "GDK_BACKEND");
  return { ...Object.fromEntries(kept), GDK_BACKEND: "x11" };
}

/** Why a run under `env` may not start (no X display: the app would need the user's screen); null when it may (P5-R39). */
export function displayRefusal(env) {
  return env.DISPLAY ? null : "no DISPLAY: run the specs under `xvfb-run --auto-servernum npm --prefix e2e-app test -- --spec specs/<name>.e2e.mjs`";
}

/**
 * How many app specs run at once (`wdio.conf.mjs`'s `maxInstances`): `JARVIS_E2E_WORKERS` when set (a whole number
 * from 1), else 2 in CI (GitHub's runners set `CI=true`; `false`, `0` or empty is not CI) and 1 locally, so a local run keeps the machine for the user.
 */
export function e2eWorkers(env) {
  const set = env.JARVIS_E2E_WORKERS;
  if (set === undefined) {
    return env.CI && env.CI !== "false" && env.CI !== "0" ? 2 : 1;
  }
  if (!/^[1-9][0-9]*$/.test(set)) {
    throw new Error(`JARVIS_E2E_WORKERS is ${JSON.stringify(set)}: it must be a whole number from 1`);
  }
  return Number(set);
}

/** A TCP port on `127.0.0.1` that the OS has free now: a session's tauri-driver and WebKitWebDriver ports. */
export function freePort() {
  return new Promise((done, fail) => {
    const server = createServer();
    server.once("error", fail);
    server.listen(0, "127.0.0.1", () => {
      const { port } = server.address();
      server.close(() => done(port));
    });
  });
}

/**
 * Starts a private D-Bus session bus (`dbus-daemon --session`, its socket a fresh one under `/tmp`); resolves with the
 * process and its `address` once it printed it. A session's app gets it as `DBUS_SESSION_BUS_ADDRESS`: the Tauri
 * single-instance plugin finds a running app by its name on the session bus and hands a second launch to it, so two
 * apps at once (two wdio workers), or an app beside the user's own Jarvis, each need a bus of their own. The services
 * the bus starts (the accessibility bus, the desktop portal) get `runtimeDir` as their `XDG_RUNTIME_DIR` and no
 * `DISPLAY`: the accessibility bus's launcher would otherwise put its socket at `$XDG_RUNTIME_DIR/at-spi/bus_<display>`
 * and its address on the X display's root window, both shared by every worker under one `xvfb-run`, so one session's
 * app would reach the other's accessibility bus, and lose it when that session ends.
 */
export function startSessionBus({ runtimeDir, binary = "dbus-daemon", timeout = 10_000 }) {
  // The app's own env rules (no WAYLAND_DISPLAY, GDK_BACKEND=x11), and no X display at all: a portal it starts can
  // never draw on the user's screen.
  const env = { ...appEnv(process.env), XDG_RUNTIME_DIR: runtimeDir };
  delete env.DISPLAY;
  delete env.DBUS_SESSION_BUS_ADDRESS;
  // Its log (each service it starts) is noise in the spec's output; a failed start shows as its exit.
  const child = spawn(binary, ["--session", "--nofork", "--print-address=1"], { env, stdio: [null, "pipe", "ignore"] });
  // It serves until killed: it must not outlive the worker, whatever fails after this line.
  process.once("exit", () => child.kill());
  return new Promise((done, fail) => {
    const refuse = (error) => {
      clearTimeout(timer);
      child.kill();
      fail(error);
    };
    const timer = setTimeout(() => refuse(new Error(`dbus-daemon printed no address within ${timeout} ms`)), timeout);
    child.once("error", refuse);
    child.once("exit", (code) => refuse(new Error(`dbus-daemon exited (${code}) before it printed its address`)));
    createInterface({ input: child.stdout }).once("line", (address) => {
      child.removeAllListeners("exit");
      if (address.startsWith("unix:")) {
        clearTimeout(timer);
        done({ child, address });
      } else {
        refuse(new Error(`dbus-daemon said ${JSON.stringify(address)}, not a unix: address`));
      }
    });
  });
}

/** Whether something accepts a TCP connection on `127.0.0.1:<port>`. */
function portTaken(port) {
  return new Promise((done) => {
    const socket = connect(port, "127.0.0.1");
    socket.once("connect", () => {
      socket.destroy();
      done(true);
    });
    socket.once("error", () => done(false));
  });
}

/**
 * The live WebKitWebDrivers on `nativePort` that carry `marker` (the session's `XDG_DATA_HOME=…`): this session's
 * only, never the other worker's, whatever their parent (a driver that died leaves its child to init).
 */
function ownNativeDrivers(marker, nativePort) {
  return processesWithEnv(marker).filter((pid) => {
    const argv = argvOf(pid);
    return (argv[0] ?? "").endsWith("WebKitWebDriver") && argv.includes(`--port=${nativePort}`);
  });
}

/** What `GET <url>` answers as JSON, or null when nothing answers JSON there within a second. */
async function jsonAt(url) {
  try {
    const response = await fetch(url, { signal: AbortSignal.timeout(1_000) });
    return await response.json();
  } catch {
    return null;
  }
}

/**
 * Starts `tauri-driver` on two ports the OS has free (its own and its WebKitWebDriver's) with the app's `env`; resolves
 * with the process and its `port` once WebKitWebDriver answers through it. A port is free when picked but is only bound
 * when the driver starts, and the other worker's servers (its fake GitHub, its drivers) take free ports too: when
 * either bind is lost (tauri-driver exits while one of its ports is taken, or its WebKitWebDriver is gone) it kills
 * what that try started and tries two new ports, up to 5 times. Any other failure (no binary, an exit with both ports
 * free: no WebKitWebDriver, say) throws at once.
 */
export async function startTauriDriver(binary, { env, nativeDriver }) {
  if (!env.XDG_DATA_HOME) {
    throw new Error("startTauriDriver needs the session's XDG_DATA_HOME in env: it finds its own WebKitWebDriver by it");
  }
  const marker = `XDG_DATA_HOME=${env.XDG_DATA_HOME}`;
  let lost = "";
  for (let attempt = 0; attempt < 5; attempt += 1) {
    const [port, nativePort] = [await freePort(), await freePort()];
    const args = ["--port", String(port), "--native-port", String(nativePort), ...(nativeDriver ? ["--native-driver", nativeDriver] : [])];
    const child = spawn(binary, args, { env, stdio: [null, process.stdout, process.stderr] });
    const ended = new Promise((done) => {
      child.once("error", (error) => done({ error }));
      child.once("exit", (code) => done({ code }));
    });
    const ready = waitUntil(async () => (await jsonAt(`http://127.0.0.1:${port}/status`))?.value?.ready === true, {
      timeout: 10_000,
      message: "tauri-driver to answer",
    }).then(
      () => ({ ready: true }),
      (error) => ({ timedOut: error.message }),
    );
    const outcome = await Promise.race([ended, ready]);
    const natives = ownNativeDrivers(marker, nativePort);
    // Its WebKitWebDriver, not the other worker's, must hold the native port.
    if (outcome.ready && natives.length > 0) {
      child.removeAllListeners("exit");
      return { child, port };
    }
    for (const pid of natives) {
      try {
        process.kill(pid, "SIGKILL");
      } catch {}
    }
    child.kill();
    if (outcome.error) {
      throw new Error(`tauri-driver did not start (${binary}): ${outcome.error.message}`);
    }
    if (outcome.code !== undefined) {
      const taken = (await portTaken(port)) || (await portTaken(nativePort));
      if (!taken) {
        throw new Error(`tauri-driver exited (${outcome.code}) with both its ports free: see its output above (is WebKitWebDriver installed?)`);
      }
      lost = `it exited (${outcome.code}): port ${port} or ${nativePort} was taken`;
    } else {
      lost = outcome.timedOut ?? `its WebKitWebDriver lost port ${nativePort}`;
    }
  }
  throw new Error(`tauri-driver did not start on free ports after 5 tries: ${lost}`);
}

/** The fake GitHub's URL for this spec's app. */
export function githubUrl() {
  const url = process.env.JARVIS_E2E_GITHUB_URL;
  if (!url) {
    throw new Error("JARVIS_E2E_GITHUB_URL is not set: run the specs through wdio.conf.mjs");
  }
  return url;
}

/** Sends a scenario control to the fake GitHub (`testkit::github::Scenario`), such as `{control: "nextSecondaryLimit", retryAfter: 3}`. */
export async function fakeScenario(control) {
  const response = await fetch(`${githubUrl()}/_fake/scenario`, { method: "POST", body: JSON.stringify(control) });
  if (response.status !== 204) {
    throw new Error(`the fake GitHub refused ${JSON.stringify(control)}: ${response.status} ${await response.text()}`);
  }
}

/** One GraphQL operation at the fake GitHub, as the engine sends it (it routes on `operationName`); resolves with the answer's `data`. */
export async function fakeGraphql(operationName, variables) {
  const response = await fetch(`${githubUrl()}/graphql`, { method: "POST", body: JSON.stringify({ query: "", operationName, variables }) });
  const answer = await response.json();
  if (response.status !== 200 || answer.errors) {
    throw new Error(`the fake GitHub answered ${operationName} with ${response.status} ${JSON.stringify(answer)}`);
  }
  return answer.data;
}

/**
 * What the fake GitHub was sent and applied (`GET /_fake/recorded`): `{operations, mutations}`,
 * each request's `operationName` in order (`null` for a REST one) and the bodies of the
 * mutations it applied (`{operationName, variables, …}`), as the engine's tests read them.
 */
export async function fakeRecorded() {
  const response = await fetch(`${githubUrl()}/_fake/recorded`);
  if (response.status !== 200) {
    throw new Error(`the fake GitHub's readout answered ${response.status} ${await response.text()}`);
  }
  return response.json();
}

/** Settings' section rows (`ui/src/model/settings/sections.ts`) and Changed from default. */
const SETTINGS_SECTIONS = ["limits", "repositories", "hosts", "remote", "about", "quit", "changed"];

/**
 * Opens the Settings dialog from the header and presses `section`'s row. The section is required:
 * Settings shows one section at a time.
 */
export async function openSettings(section) {
  if (!SETTINGS_SECTIONS.includes(section)) {
    throw new Error(`openSettings takes the section to open, one of ${SETTINGS_SECTIONS.join(", ")}; got ${section}`);
  }
  const settings = await $("[data-testid='settings']");
  await expect(settings).toBeEnabled({ wait: 30_000 });
  await settings.click();
  await expect($("[data-part='settings-dialog']")).toBeDisplayed();
  await openSection(section);
}

/**
 * In an open Settings, shows `section`: nothing to do when its rail row is the current one; below
 * the wide breakpoint a section stands in for the list, so Back first.
 */
export async function openSection(section) {
  const row = `[data-part='settings-dialog'] [data-action='open-section'][data-section='${section}']`;
  const current = await browser.execute((selector) => document.querySelector(selector)?.getAttribute("aria-current") === "true", row);
  if (current) {
    return;
  }
  const back = await $("[data-part='settings-dialog'] [data-action='back-to-sections']");
  if (await back.isExisting()) {
    await back.click();
  }
  await $(row).click();
  await waitInPage((selector) => document.querySelector(selector)?.getAttribute("aria-current") === "true" || document.querySelector("[data-part='settings-dialog'] [data-action='back-to-sections']") !== null, [row], {
    message: `Settings shows its section ${section}`,
  });
}

/**
 * In Settings' Hosts section, opens the card of the host `name` (its clone folders, tools and logins,
 * QA address, and below the wide breakpoint Up, Down and Remove): presses its toggle unless it is
 * open already. Waits for the card first: after an engine restart the hosts come back with the
 * next snapshot.
 */
export async function openHost(name, { timeout = 30_000 } = {}) {
  const toggle = `[data-part='settings-dialog'] [data-part='hosts'] [data-host='${name}'] [data-action='toggle-host']`;
  const expanded = () => browser.execute((selector) => document.querySelector(selector)?.getAttribute("aria-expanded") ?? null, toggle);
  await waitUntil(async () => (await expanded()) !== null, { timeout, message: `${name}'s card in Settings' Hosts` });
  if ((await expanded()) !== "true") {
    await $(toggle).click();
    await waitUntil(async () => (await expanded()) === "true", { message: `${name}'s card open` });
  }
}

/** In Settings' Hosts section, opens its second step, Add SSH host (the alias, Test, the steps, Add), unless it shows already. */
export async function openAddSsh() {
  const step = "[data-part='settings-dialog'] [data-part='hosts'] [data-part='add-ssh']";
  if (await $(step).isExisting()) {
    return;
  }
  await $("[data-part='settings-dialog'] [data-part='hosts'] [data-action='open-add-ssh']").click();
  await waitInPage((selector) => document.querySelector(selector) !== null, [step], { message: "Add SSH host's step in Settings" });
}

/**
 * In Settings' Repositories section, shows `repo`'s `page` (user-flow P1 Task 14, board 3.11): presses its tab (a tab
 * per repository of an open batch, connected or named by a doc; the first in name order shows first), then the page's tab,
 * `setup` (its Setup rows), `permissions` (the mode and the allow list) or `models` (the Workers' lowest and highest
 * model), and waits until that page shows. The step-shaped rows, the follow and merge rules and the rater's model moved
 * into the flows in user-flow P4: a spec sets them with {@link applyFlows}.
 */
export async function openRepository(repo, page = "setup") {
  await waitInPage((name) => document.querySelector(`[data-part='repositories'] [data-repo-tab='${name}']`) !== null, [repo], { message: `the ${repo} tab` });
  await $(`[data-part='repositories'] [data-repo-tab='${repo}']`).click();
  await waitInPage((name) => document.querySelector(`[data-part='repositories'] [data-repo='${name}']`) !== null, [repo], { message: `the ${repo} row` });
  await $(`[data-part='repositories'] [data-repo='${repo}'] [data-repo-page-tab='${page}']`).click();
  await waitInPage((name, shown) => document.querySelector(`[data-part='repositories'] [data-repo='${name}'] [data-repo-page='${shown}']`)?.hidden === false, [repo, page], {
    message: `the ${repo} ${page} page`,
  });
}

/**
 * The first launch's DOM (user-flow P5, boards 3.1 and 3.4), as these helpers read it: the marks of the HUD's Tasks 7
 * to 9 (`FirstLaunch.tsx`, `MachineCard.tsx`, `ToolRow.tsx`, `RepositoriesScreen.tsx`), and a change of one is a change here. Each follows the HUD's `data-part` / `data-action`
 * convention:
 * - the frame `[data-part='first-launch']`, its current screen `data-step` `machines` or `repositories`;
 * - a machine card `[data-machine='<name>']` (the host's name), its tick `[data-action='tick-machine']` with
 *   its `checked` (a native check box); a card's tool row `[data-tool='claude'|'gh'|'git']`, the row's one button
 *   `[data-action='tool-button']` (Install, Sign in, Try again), its one-time code `[data-part='tool-code']`;
 * - on the Repositories screen, the link field `[data-field='repo-link']` and its `[data-action='add-link']`; a
 *   repository's row `[data-repo='<owner/name>']`, its tick per machine `[data-machine='<name>'] [data-action='tie-machine']`
 *   with `aria-checked`;
 * - both screens' `[data-action='continue']` (and the Repositories screen's `[data-action='skip']`).
 */
const FIRST_LAUNCH = "[data-part='first-launch']";

/** Waits for the first launch to show, and resolves with its screen: `machines` or `repositories`. */
export async function firstLaunch({ timeout = 30_000 } = {}) {
  let step = null;
  await waitUntil(
    async () => {
      step = await browser.execute((selector) => document.querySelector(selector)?.getAttribute("data-step") ?? null, FIRST_LAUNCH);
      return step !== null;
    },
    { timeout, message: "the first launch's screens" },
  );
  return step;
}

/** Whether the first launch's machine card `name` is ticked ("Agents may run here"), or null when it does not show. */
export function machineTicked(name) {
  return browser.execute(
    (frame, machine) => {
      // A native check box (`TickCard.Head`): its `checked`, as a screen reader says it; it carries no `aria-checked`.
      const tick = document.querySelector(`${frame} [data-machine='${machine}'] [data-action='tick-machine']`);
      return tick ? tick.checked : null;
    },
    FIRST_LAUNCH,
    name,
  );
}

/** Clicks the first launch's tick of machine `name` so it reads `ticked`, unless it reads so already; waits for it. */
export async function tickMachine(name, ticked = true, { timeout = 20_000 } = {}) {
  await waitUntil(async () => (await machineTicked(name)) !== null, { timeout, message: `${name}'s machine card` });
  if ((await machineTicked(name)) !== ticked) {
    await $(`${FIRST_LAUNCH} [data-machine='${name}'] [data-action='tick-machine']`).click();
  }
  await waitUntil(async () => (await machineTicked(name)) === ticked, { timeout, message: `${name} ${ticked ? "ticked" : "unticked"}` });
}

/**
 * Presses the one button of tool `tool`'s row (`claude`, `gh`) on machine `name`'s card, the first launch's or Settings'
 * Machines section's (board 3.9, the same cards), once it shows; resolves with the button's words (Install, Sign in, Try
 * again).
 */
export async function pressToolButton(name, tool, { timeout = 30_000 } = {}) {
  const button = `[data-machine='${name}'] [data-tool='${tool}'] [data-action='tool-button']`;
  await waitInPage((selector) => document.querySelector(selector) !== null, [button], { timeout, message: `${tool}'s button on ${name}` });
  const words = (await $(button).getText()).trim();
  await $(button).click();
  return words;
}

/**
 * Whether a tool row's text ({@link toolRowText}) says signed in: "signed in" not led by "not ". The text is the row's
 * parts glued with no space ("GitHub 2.106.0signed in as @tester"), so no word boundary leads the state: a `\b` match
 * never sees it (the P5 acceptance run of 2026-11-28 waited on B5 for good).
 */
export function rowSignedIn(text) {
  return /(?<!not )signed in/.test(text ?? "");
}

/** The text of tool `tool`'s row on machine `name`'s card (its state and account, "signed in as @tester"), or null. */
export function toolRowText(name, tool) {
  return browser.execute((selector) => document.querySelector(selector)?.textContent ?? null, `[data-machine='${name}'] [data-tool='${tool}']`);
}

/** Presses the first launch's Continue once it is enabled, and waits until the screen moved on from `step`. */
export async function continueFirstLaunch({ timeout = 30_000 } = {}) {
  const from = await firstLaunch();
  const button = $(`${FIRST_LAUNCH} [data-action='continue']`);
  await expect(button).toBeEnabled({ wait: timeout });
  await button.click();
  await waitUntil(async () => (await browser.execute((selector) => document.querySelector(selector)?.getAttribute("data-step") ?? "passed", FIRST_LAUNCH)) !== from, {
    timeout,
    message: `the first launch past ${from}`,
  });
}

/**
 * On the first launch's Repositories screen, connects `repo` (`owner/name`): pastes `link` (required: the spec says
 * what the user pastes, an issue link or the repository's page) unless its row shows already, then ticks it on exactly the machines `machines`, in that order (the Tie,
 * D10; `[]` ticks no chip: the Tie All, P5-R33). A tick waits for nothing: the clone and the trust follow the press of Continue (P5-R11, D12).
 */
export async function connectRepo(repo, { machines, link, timeout = 30_000 } = {}) {
  if (!Array.isArray(machines)) {
    throw new Error("connectRepo names the machines it ties the repository to: { machines: [name, …] }, or [] for no chip (the Tie All)");
  }
  if (typeof link !== "string" || link === "") {
    throw new Error("connectRepo pastes the link the spec gives (an issue link, Task 17): { link }");
  }
  const row = `${FIRST_LAUNCH} [data-repo='${repo}']`;
  if (!(await $(row).isExisting())) {
    await typeOver(`${FIRST_LAUNCH} [data-field='repo-link']`, link);
    await $(`${FIRST_LAUNCH} [data-action='add-link']`).click();
    await waitInPage((selector) => document.querySelector(selector) !== null, [row], { timeout, message: `${repo}'s row` });
  }
  // A row's machine chips show once the row is ticked (board 3.4: an unticked row reads "Not connected."); a pasted
  // link's row comes ticked.
  const box = `${row} [data-action='tick-repository']`;
  if (!(await browser.execute((selector) => document.querySelector(selector)?.checked === true, box))) {
    await $(box).click();
  }
  for (const machine of machines) {
    const tick = `${row} [data-machine='${machine}'] [data-action='tie-machine']`;
    await waitInPage((selector) => document.querySelector(selector) !== null, [tick], { timeout, message: `${repo}'s tick on ${machine}` });
    if ((await $(tick).getAttribute("aria-checked")) !== "true") {
      await $(tick).click();
    }
    await waitInPage((selector) => document.querySelector(selector)?.getAttribute("aria-checked") === "true", [tick], { message: `${repo} tied to ${machine}` });
  }
}

/** Closes the Settings dialog with its Close button, and waits until the `<dialog>` is closed. */
export async function closeSettings() {
  await $("[data-part='settings-dialog'] [data-action='close-dialog']").click();
  await waitInPage(() => document.querySelector("[data-part='settings-dialog']")?.open === false, [], { message: "the Settings dialog closed" });
}

/**
 * The open Questions whose id starts with `prefix`, as `[id, question]`: a Question no taken doc answered at its
 * `askedAt` (a card asked again under the same id is open again).
 */
export function openQuestionsLed(prefix) {
  const { inbox, hud: state } = readStore();
  const answered = new Set(Object.values(inbox).filter((doc) => doc.doneAt && doc.question).map((doc) => `${doc.question}|${doc.questionAskedAt ?? ""}`));
  return Object.entries(state.questions ?? {}).filter(([id, question]) => id.startsWith(prefix) && !answered.has(`${id}|${question.askedAt}`) && !answered.has(`${id}|`));
}

/** The newest taken `flows` doc of `repo`, as `[id, doc]`, or undefined. */
export function newestFlowsDoc(repo) {
  return Object.entries(readStore().inbox)
    .filter(([, doc]) => doc.kind === "flows" && doc.repo === repo && doc.doneAt)
    .sort(([, a], [, b]) => b.doneAt.localeCompare(a.doneAt))[0];
}

/**
 * Presses the Apply bar's Apply in Settings and waits until it says applied and a new `flows` doc of `repo` is taken;
 * resolves with that doc. Throws when the engine noted a refusal on it.
 */
export async function applyFlowsInHud(repo, { timeout = 20_000 } = {}) {
  const before = newestFlowsDoc(repo)?.[0] ?? null;
  await $("[data-part='apply-bar'] [data-action='apply-settings']").click();
  await waitInPage(() => /^\d+ changes? applied$/.test(document.querySelector("[data-part='apply-bar'] [data-part='heading']")?.textContent ?? ""), [], {
    timeout,
    message: "the Apply bar says applied",
  });
  const [, doc] = await waitUntil(() => {
    const newest = newestFlowsDoc(repo);
    return newest && newest[0] !== before && newest;
  }, { timeout, message: `a new flows doc of ${repo} taken` });
  if (doc.note !== null) {
    throw new Error(`the engine noted the flows doc of ${repo}: ${doc.note}`);
  }
  return doc;
}

/** Opens Settings › Repositories › `repo` › Flows on the flow `flow`, its step list showing (a tool's page closed). */
export async function openFlow(repo, flow) {
  await openSettings("repositories");
  await openRepository(repo, "flows");
  await $(`[data-flow-tab='${flow}']`).click();
  await waitInPage((id) => document.querySelector(`[data-flow-tab='${id}']`)?.getAttribute("aria-selected") === "true", [flow], { message: `the ${flow} tab` });
  // A tool's page (the Preview) left open stands in for the step list: closed first.
  const close = await $("[data-part='flows-tab'] [data-action='close-tool']");
  if (await close.isExisting()) {
    await close.click();
  }
}

/**
 * In the open Flows tab, adds an own command step after Implement (`+ Your step after implement`, its first type a
 * command) named `name` that runs `command`; it waits for Apply.
 */
export async function addOwnCommandAfterImplement(name, command) {
  await $("[aria-label='+ Your step after implement']").click();
  await typeOver("input[placeholder='Lint']", name);
  await typeOver("input[placeholder='npm run lint']", command);
  await $("[data-action='add-own-step-confirm']").click();
}

/**
 * Describes `text` in Add work (board 4.1's Describe tab) on the flow its picker names `flowWords` (the button's text,
 * "Quick task"), in `repo` when the dialog asks for one, and sends it; resolves with the `request` doc once taken.
 */
export async function describeOnFlow(text, repo, flowWords, { timeout = 20_000 } = {}) {
  await $("[data-testid='add-work']").click();
  await waitInPage(() => document.querySelector("[data-part='add-dialog']")?.open === true, [], { message: "Add work open" });
  await $("[data-part='add-tabs']").$("button=Describe").click();
  await typeOver("[data-part='add-text']", text);
  const pick = await $("[data-part='describe-repo']");
  if (await pick.isExisting()) {
    await pick.selectByAttribute("value", repo);
  }
  const flow = await $("[data-part='describe-flow']").$(`button=${flowWords}`);
  await flow.click();
  await waitUntil(async () => (await flow.getAttribute("aria-checked")) === "true", { message: `${flowWords} picked` });
  await $("[data-part='add-submit']").click();
  return waitUntil(() => Object.values(readStore().inbox).find((doc) => doc.kind === "request" && doc.text === text && doc.doneAt), { timeout, message: "the request taken" });
}

/**
 * Answers batch `batch`'s open start card (by default the live batch's), whichever it is by then, with `action`
 * ({@link pressStart}): a card that lists other Items replaces the open one, so a card read a moment ago can be gone
 * before the press, or its answer `superseded`.
 */
export async function answerGate(action = "start", { batch, leaveOut = [], timeout = 60_000 } = {}) {
  const deadline = Date.now() + timeout;
  for (;;) {
    const id = await waitForGate({ batch, timeout: Math.max(deadline - Date.now(), 1) });
    let doc = null;
    try {
      doc = await pressStart(id, action, { leaveOut });
    } catch (error) {
      if (readStore().hud.questions?.[id] || Date.now() > deadline) {
        throw error;
      }
      continue;
    }
    if (doc.note !== "superseded" || Date.now() > deadline) {
      return doc;
    }
  }
}

/**
 * Presses Open on the start card `id` and waits until its wide card is open. A card landing or leaving above it (a new
 * start card, an answered one) reflows the right column, which scrolls as one, so a click can land beside Open (CI
 * runs 46259925988 and 46274750992). Opening is idempotent: with the wide card still shut after a few seconds, Open is
 * pressed again, once, at rest, as answer() presses its option again.
 */
async function openWide(id, { timeout = 20_000 } = {}) {
  const card = `[data-testid='question-${id}']`;
  const wide = `[data-part='start-card-wide'][data-question='${id}']`;
  const open = await $(`${card} [data-action='open-start-card']`);
  await open.click();
  const pressedAt = Date.now();
  let pressedAgain = false;
  await waitUntil(
    async () => {
      if (await browser.execute((selector) => document.querySelector(selector)?.open === true, wide)) {
        return true;
      }
      if (!pressedAgain && Date.now() - pressedAt > 3_000) {
        pressedAgain = true;
        await waitAtRest(card);
        await open.scrollIntoView();
        await open.click();
      }
      return false;
    },
    { timeout, message: `${id} held wide` },
  );
}

/**
 * The rows the start card `id` shows (opened wide on a desktop window, then closed again): each row's Item, whether
 * it carries the plan-first mark, whether it is left out, and its text.
 */
export async function shownStartRows(id) {
  const card = `[data-testid='question-${id}']`;
  const wide = `[data-part='start-card-wide'][data-question='${id}']`;
  await waitAtRest(card);
  const opens = await $(`${card} [data-action='open-start-card']`).isExisting();
  if (opens) {
    await openWide(id);
  }
  const rows = await browser.execute(
    (selector) =>
      [...document.querySelectorAll(`${selector} li[data-item]`)].map((row) => ({
        item: row.dataset.item,
        planFirst: row.querySelector("[data-part='plan-first']") !== null,
        leftOut: row.dataset.leftOut === "true",
        text: row.textContent,
      })),
    opens ? wide : card,
  );
  if (opens) {
    await browser.keys("Escape");
    await waitInPage((selector) => document.querySelector(selector)?.open !== true, [wide], { message: `${id}'s wide card closed` });
  }
  return rows;
}

/** The start card's presses (`StartCard.tsx`): Start N, Start selected (the rows not left out) and Not now. */
const START_PRESSES = ["start", "start-selected", "not-now"];

/**
 * Presses `action` (`start`, `start-selected` or `not-now`) on the open start card `id`, first switching Out on each
 * row of `leaveOut`, and waits until the engine took the answer; resolves with it. On a desktop window (the wide
 * breakpoint) a batch's card holds only Open and Not now in the column: Open shows it wide (`start-card-wide`), where
 * its rows and Start N are, and the wide card is closed after the answer. An old gate (a store of schema 7's
 * `confirm` `run-<k>`) answers with its own options: Start selected is its Yes (`data-option` 0), Not now its No (1).
 */
export async function pressStart(id, action = "start", { leaveOut = [], timeout = 20_000 } = {}) {
  if (!START_PRESSES.includes(action)) {
    throw new Error(`a start card's press is one of ${START_PRESSES.join(", ")}; got ${action}`);
  }
  const question = readStore().hud.questions?.[id];
  if (question?.kind === "confirm") {
    if (leaveOut.length > 0) {
      throw new Error(`the old gate ${id} is answered by its options here, with no row left out`);
    }
    return answer(id, question.options[action === "not-now" ? 1 : 0], { timeout });
  }
  if (question?.kind !== "start") {
    throw new Error(`${id} is no open start card: ${JSON.stringify(question)}`);
  }
  const card = `[data-testid='question-${id}']`;
  const wide = `[data-part='start-card-wide'][data-question='${id}']`;
  await waitAtRest(card);
  let scope = card;
  if ((action !== "not-now" || leaveOut.length > 0) && (await $(`${card} [data-action='open-start-card']`).isExisting())) {
    await openWide(id, { timeout });
    scope = wide;
  }
  for (const item of leaveOut) {
    const out = await $(`${scope} [data-item='${item}'] [data-action='leave-out']`);
    await out.click();
    await waitUntil(async () => (await out.getAttribute("aria-checked")) === "true", { message: `${item} left out on ${id}` });
  }
  const button = await $(`${scope} [data-action='${action}'][data-question='${id}']`);
  await waitUntil(() => button.isEnabled(), { message: `${action} on ${id} enabled` });
  await button.click();
  const taken = await waitForTaken((doc) => doc.kind === "answer" && doc.question === id && doc.questionAskedAt === question.askedAt, `the ${action} of ${id} taken`, timeout);
  if (scope === wide && (await browser.execute((selector) => document.querySelector(selector)?.open === true, wide))) {
    // Escape closes the wide card (the Dialog primitive's own close), whatever the card shows once answered.
    await browser.keys("Escape");
    await waitInPage((selector) => document.querySelector(selector)?.open !== true, [wide], { message: `${id}'s wide card closed` });
  }
  return taken;
}

/**
 * Answers the open Question `id` with `option` (one of its options, as written): clicks that
 * option's button on its card, waits until the engine took the answer, then until the HUD shows it
 * ({@link waitForCardClosed}), all within `timeout`.
 */
export async function answer(id, option, { timeout = 20_000 } = {}) {
  const question = readStore().hud.questions?.[id];
  const index = question?.options?.indexOf(option) ?? -1;
  if (index < 0) {
    throw new Error(`${id} is no open Question with the option ${JSON.stringify(option)}: ${JSON.stringify(question)}`);
  }
  // The card's buttons are disabled while an earlier answer is still being sent (`useSendLock`); a
  // click on a disabled button is lost without an error, so click only once the button is enabled.
  const button = await $(`[data-testid='question-${id}'] [data-action='answer'][data-option='${index}']`);
  await waitUntil(() => button.isEnabled(), { message: `the option ${JSON.stringify(option)} of ${id} enabled` });
  await button.click();
  // A click while new cards land can reflow the list and miss (the real Agents' try, 2026-11-06):
  // with no answer doc for `id` written after a few seconds, the option is pressed again.
  const docOf = () => Object.values(readStore().inbox).find((doc) => doc.kind === "answer" && doc.question === id);
  const pressedAt = Date.now();
  let pressedAgain = false;
  const taken = await waitUntil(
    async () => {
      const doc = docOf();
      if (!doc && !pressedAgain && Date.now() - pressedAt > 5_000 && readStore().hud.questions?.[id]) {
        pressedAgain = true;
        await button.scrollIntoView();
        await button.click();
      }
      return doc?.doneAt ? doc : false;
    },
    { timeout, message: `the answer ${JSON.stringify(option)} to ${id} taken` },
  );
  // A refused answer (its note says why) leaves the card open.
  if (taken.note == null) {
    await waitForCardClosed(id, taken, { timeout: Math.max(pressedAt + timeout - Date.now(), 1) });
  }
  return taken;
}

/**
 * Waits until the HUD shows the answer `taken` to Question `id`: its card is out of the Questions column, and its
 * closed row, if the column shows one, has folded in. The spec reads the store's file, which the engine writes before
 * the HUD has the snapshot: until the HUD shows it, the open card still stands in the column, and its going (and the
 * row's fold-in, 250 ms) moves what lies under it. The right column scrolls as one, and a press scrolls it to reach
 * its button: when the card goes, the column is shorter and its scroll is clamped, so the next press lands beside
 * its button (CI run 46259925988: the start card's Open, pressed under the rating cards workers.e2e.mjs had just
 * answered, missed, and its wide card never opened). A Question asked again since the answer (a new `askedAt`)
 * has its open card again: that card is the HUD's, so nothing waits.
 */
function waitForCardClosed(id, taken, { timeout = 20_000 } = {}) {
  const shown = (question) => {
    const column = document.querySelector("[data-part='question']");
    if (!column || [...column.children].some((child) => child.getAttribute("data-testid") === `question-${question}`)) {
      return false;
    }
    const row = document.querySelector(`[data-testid='row-${question}']`);
    return !row || row.getAnimations({ subtree: true }).every((animation) => animation.effect?.getComputedTiming().iterations === Infinity);
  };
  return waitUntil(
    async () => readStore().hud.questions?.[id]?.askedAt !== taken.questionAskedAt || (await browser.execute(shown, id)),
    { timeout, message: `the HUD to show the answer to ${id}: its card out of the column, its row folded in` },
  );
}

/**
 * Waits until the inbox holds a taken doc that passes `check`, and resolves with it; `timeout`
 * 30 s on the fakes (the real try gives a real host's row read and delivery longer).
 */
function waitForTaken(check, message, timeout = 30_000) {
  return waitUntil(() => Object.values(readStore().inbox).find((doc) => doc.doneAt && check(doc)), { timeout, message });
}

/**
 * Presses Allow or Deny (`decision`, "allow" or "deny") on the open `permission` card `id`
 * (`PermissionCard`), once the card is at rest and the button enabled, and waits until the engine
 * took the `approval` doc (within `timeout`); resolves with it.
 */
export async function approve(id, decision, { timeout } = {}) {
  const card = `[data-testid='question-${id}']`;
  await waitAtRest(card);
  const button = await $(`${card} [data-action='approve'][data-decision='${decision}']`);
  await waitUntil(() => button.isEnabled(), { message: `${decision} on ${id} enabled` });
  await button.click();
  return waitForTaken((doc) => doc.kind === "approval" && doc.question === id, `the ${decision} of ${id} taken`, timeout);
}

/**
 * Answers the open Plan card `id` (`PlanCard`, board 5.2) with `verdict`, `approve` or `stop`: first,
 * for each "You decide" point of `picks` (its index to the answer's text), presses that answer's chip;
 * then presses Approve or Stop once the card is at rest and the button enabled, and waits until the
 * engine took the `planAnswer` doc (within `timeout`); resolves with it.
 */
export async function answerPlan(id, verdict, { picks = {}, timeout } = {}) {
  const card = `[data-testid='question-${id}']`;
  await waitAtRest(card);
  const groups = await $$(`${card} [role='radiogroup']`);
  for (const [at, wanted] of Object.entries(picks)) {
    // A WebdriverIO element list's `map` is async: read each chip in turn.
    const chips = [];
    const texts = [];
    for (const chip of await groups[Number(at)].$$("[role='radio']")) {
      chips.push(chip);
      texts.push(await chip.getText());
    }
    const index = texts.findIndex((text) => text.trim().startsWith(wanted));
    if (index < 0) {
      throw new Error(`${id}'s point ${at} has no answer ${JSON.stringify(wanted)}: ${JSON.stringify(texts)}`);
    }
    await chips[index].click();
    await waitUntil(async () => (await chips[index].getAttribute("aria-checked")) === "true", { message: `${JSON.stringify(wanted)} picked on ${id}` });
  }
  const button = await $(`${card} [data-action='plan-${verdict}'][data-question='${id}']`);
  await waitUntil(() => button.isEnabled(), { message: `${verdict} on ${id} enabled` });
  await button.click();
  return waitForTaken((doc) => doc.kind === "planAnswer" && doc.question === id, `the ${verdict} of ${id} taken`, timeout);
}

/**
 * Marks every test of the open `qa` card `id` (`QaCard`) Pass, one at a time as the card opens
 * the next, then presses Send results, and waits until the engine took the answer (within
 * `timeout`); resolves with it.
 */
export async function passQa(id, { timeout } = {}) {
  const card = `[data-testid='question-${id}']`;
  for (const test of readStore().hud.questions[id].tests) {
    const pass = `${card} [data-action='qa-mark'][data-test='${test.id}'][data-verdict='pass']`;
    await $(pass).waitForExist({ timeout: 10_000 });
    await waitAtRest(card);
    const button = await $(pass);
    await waitUntil(() => button.isEnabled(), { message: `Pass on ${id}'s ${test.id} enabled` });
    await button.click();
    // A passed test shuts to its line, and the card opens the next unmarked one.
    await waitInPage((sel) => document.querySelector(sel) === null, [pass], { message: `${id}'s ${test.id} marked Pass` });
  }
  await waitAtRest(card);
  const send = await $(`${card} [data-action='qa-send']`);
  await waitUntil(() => send.isEnabled(), { message: `Send results on ${id} enabled` });
  await send.click();
  return waitForTaken((doc) => doc.kind === "answer" && doc.question === id, `the QA results of ${id} taken`, timeout);
}

/**
 * Types `text` as the free answer of the open Question `id` (`TextForm`, `#answer-<id>`), sends
 * it, and waits until the engine took the answer (within `timeout`); resolves with it. A
 * Worker's `text` Question has no options: its `recommended` is free text.
 */
export async function answerText(id, text, { timeout } = {}) {
  const form = `form[data-action='answer-text'][data-question='${id}']`;
  await waitAtRest(`[data-testid='question-${id}']`);
  await typeOver(`#answer-${id}`, text);
  const send = await $(`${form} button[type='submit']`);
  await waitUntil(() => send.isEnabled(), { message: `Send on ${id} enabled` });
  await send.click();
  return waitForTaken((doc) => doc.kind === "answer" && doc.question === id, `the answer to ${id} taken`, timeout);
}

/**
 * Sends `text` to Item `item`'s Worker through the message composer (`MessageComposer`; the Item
 * selected), and waits until the engine took the `message` doc; resolves with it.
 */
export async function message(item, text) {
  const toggle = await $("[data-action='toggle-message']");
  await waitAtRest("[data-action='toggle-message']");
  if ((await toggle.getAttribute("aria-expanded")) !== "true") {
    await toggle.click();
    await waitUntil(async () => (await toggle.getAttribute("aria-expanded")) === "true", { message: "the message composer open" });
  }
  await typeOver("#message-text", text);
  await $(`form[data-action='send-message'][data-item='${item}'] button[type='submit']`).click();
  return waitForTaken((doc) => doc.kind === "message" && doc.item === item && doc.text === text, `the message to ${item} taken`);
}

/** Waits until the store's Item `id` passes `check`, and resolves with it. */
export function waitForItem(id, check, { timeout = 30_000, message = `${id} to change` } = {}) {
  return waitUntil(
    () => {
      const item = readStore().hud.items?.[id];
      return item && check(item) && item;
    },
    { timeout, message },
  ).catch((error) => {
    throw new Error(`${error.message}; ${id} is ${JSON.stringify(readStore().hud.items?.[id])}`);
  });
}

/** The history lines of Item `id` in the store, oldest first. */
export function history(id) {
  return Object.values(readStore().hud.items[id]?.history ?? {});
}

/**
 * Kills the running engine (SIGKILL), as a crash would, and waits until the shell's supervisor
 * started a new one and the HUD is back on it (`restarts.e2e.mjs`'s kill and wait, once).
 * Resolves with the new engine's pid.
 */
export async function relaunchEngine() {
  await waitForEngineBack();
  const [engine] = await waitUntil(() => engines().length === 1 && engines(), { message: "one running engine" });
  process.kill(engine, "SIGKILL");
  await waitUntil(() => !isAlive(engine), { message: "the killed engine to end" });
  const [next] = await waitUntil(() => engines().length === 1 && engines()[0] !== engine && engines(), {
    timeout: 30_000,
    message: "the shell to start a new engine",
  });
  await waitForEngineBack();
  return next;
}

/** The calls the fake `claude` logged (`FAKE_CLAUDE_LOG`, `wdio.conf.mjs`), in order. */
export function claudeLog() {
  try {
    return readFileSync(process.env.JARVIS_E2E_CLAUDE_LOG, "utf8")
      .split("\n")
      .filter(Boolean)
      .map((line) => JSON.parse(line))
      .filter((entry) => entry.argv);
  } catch {
    return [];
  }
}

/** The `--bg` calls the fake `claude` logged for the Worker `name` (`--name <name>`), starts and resumes alike. */
function bgCalls(name) {
  return claudeLog().filter(
    ({ argv }) => argv.includes("--bg") && argv.some((arg, at) => arg === "--name" && argv[at + 1] === name),
  );
}

/** The `--bg` starts the fake `claude` logged for the Worker `name`: its {@link bgCalls} with no `--resume`. */
export function bgStarts(name) {
  return bgCalls(name).filter(({ argv }) => !argv.includes("--resume"));
}

/**
 * The sessionIds the fake `claude`'s agents list (`testkit::workers::AGENTS`, in the session's
 * `CLAUDE_CONFIG_DIR`) holds for rows named `name`: the Worker's start and every copy of it.
 */
function sessionIdsOf(name) {
  try {
    const rows = JSON.parse(readFileSync(join(process.env.JARVIS_E2E_CLAUDE_CONFIG, "fake-agents.json"), "utf8"));
    return new Set(rows.filter((row) => row.name === name).map((row) => row.sessionId));
  } catch {
    return new Set();
  }
}

/**
 * The `--bg --resume` calls (relays, deliveries, resumes) the fake `claude` logged for the Worker
 * `name`: each a named copy (`--name <name>`, `worker::resume_argv`, P1 Task 8), or matched by the
 * sessionIds the agents list holds for `name` (an older store's in-place resume).
 */
export function resumes(name) {
  const sessions = sessionIdsOf(name);
  return claudeLog().filter(({ argv }) => {
    const at = argv.indexOf("--resume");
    return (
      argv.includes("--bg") &&
      at >= 0 &&
      (sessions.has(argv[at + 1]) || argv.some((arg, i) => arg === "--name" && argv[i + 1] === name))
    );
  });
}

/** Whether `pid` runs a fake Worker: `fake-claude __play` (`testkit::workers::is_fake_worker`). */
function isFakeWorker(pid) {
  const args = cmdline(pid);
  return args !== null && !isZombie(pid) && args.some((arg) => arg.includes("fake-claude")) && args.includes("__play");
}

/**
 * Kills (SIGKILL) every fake Worker the fake `claude` started under the `claude` config folder
 * `config`: the pids of its `fake-pids` file (`testkit::workers::PIDS`) that still run a fake
 * Worker, so a reused pid is never hit. Resolves with the pids it killed.
 */
export function killFakeWorkers(config) {
  let text;
  try {
    text = readFileSync(join(config, "fake-pids"), "utf8");
  } catch {
    return [];
  }
  const pids = [...new Set(text.split("\n").filter(Boolean).map(Number))].filter(isFakeWorker);
  for (const pid of pids) {
    try {
      process.kill(pid, "SIGKILL");
    } catch {
      // It ended on its own between the check and the kill.
    }
  }
  return pids;
}

/** The six field labels of a plan card (`ui/src/model/planCard.ts`), the five above "You decide". */
const PLAN_FIELDS = ["Outcome", "Approach", "Changes", "Not doing", "Done when"];

/**
 * The words of plan card `id`'s six fields as the HUD shows them (the detail folded): each field's text or list
 * lines, then each "You decide" point's question and its answers' chips (without the chip's `· default` tag).
 */
export function shownWords(id) {
  return browser.execute(
    (question, fields) => {
      const card = document.querySelector(`[data-testid='question-${question}']`);
      const words = (text) => (text ?? "").split(/\s+/).filter(Boolean).length;
      let count = 0;
      for (const label of card?.querySelectorAll("span") ?? []) {
        const body = label.nextElementSibling;
        if (fields.includes(label.textContent.trim()) && body) {
          const lines = Array.from(body.querySelectorAll("li"));
          count += lines.length > 0 ? lines.reduce((sum, line) => sum + words(line.textContent), 0) : words(body.textContent);
        }
      }
      for (const group of card?.querySelectorAll("[role='radiogroup']") ?? []) {
        count += words(document.getElementById(group.getAttribute("aria-labelledby"))?.textContent);
        for (const chip of group.querySelectorAll("[role='radio']")) {
          count += words(chip.firstChild?.textContent?.replace(/ · default$/, ""));
        }
      }
      return count;
    },
    id,
    PLAN_FIELDS,
  );
}

/** The selected Item's step strip as the panel shows it: each mark's number to its `data-mark`. */
export function stripMarks() {
  return browser.execute(() =>
    Object.fromEntries(Array.from(document.querySelectorAll("button[data-mark]"), (mark) => [mark.querySelector("[data-part='number']")?.textContent, mark.getAttribute("data-mark")])),
  );
}

/** The rows of `claude agents --json --all`, with the user's `claude` and config (a real try's): a read. */
export function agentRows() {
  const parsed = JSON.parse(execFileSync("claude", ["agents", "--json", "--all"], { encoding: "utf8" }));
  return Array.isArray(parsed) ? parsed : (parsed.agents ?? []);
}
