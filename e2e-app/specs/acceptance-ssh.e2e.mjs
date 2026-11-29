// The ssh try (Remote Part A Task 9, design 2026-11-09 remote §6): one real Worker on a real `ssh`
// host, its link cut and restored, followed again, to an open PR.
//
// The flow, one over the injected actions of `fakeActions` and `realActions`:
//   1. The `workers` entry's refusal (`workersRefusal`), then the host's preflight: the container up
//      (`ci/ssh-host/run.mjs up`), the musl helper built here by cargo (its `--version` the app's
//      engine's), and `claude`, both logins and the clone in the container (looked for with
//      `test -s`, never read).
//   2. Settings › Add SSH host: the alias, Test, which must pass (its steps recorded), Add, the row
//      connected with its clone found. The local host's one clone root is an empty folder, so the
//      alias is the repository's only host (`acceptanceSsh`).
//   3. One batch of the entry's hand-picked `items` (a `list` source), one agent at once, whatever the entry
//      says: each Question before the gate answered as the Worker try answers it, then the gate's Yes.
//   4. Once the one Worker is at work on the alias: the link cut (`run.mjs cut`: every sshd in the
//      container stops, so the helper gets its stdin EOF, §4.1) for `hold` (60 s), the row seen
//      unreachable and not back during the cut; restored; the row connected again, the host
//      reconciled again (the engine's info line), the Item's Worker the same (or adopted), and no
//      new row of its name in the container's `claude agents --json --all` (no second `--bg`).
//   5. On to the Item `in-review` with a PR: a `permission` card pressed by `relayDecision`, a `qa`
//      card passed, a Worker's `text` Question answered with its recommendation.
//   6. On every outcome: a live Worker stopped (a failed Item skipped first), the PR read on GitHub
//      and closed, and the record written.
//
// On demand only, never in the suite or CI (`excludedSpecs`):
//   JARVIS_ACCEPTANCE=ssh       the container of `ci/ssh-host/`, the real GitHub and the user's own
//                               `claude` and `gh`: the controller runs it, never an implementer
//                               (docs/dev-env.md, "Real services"). It writes and it is paid.
//   JARVIS_ACCEPTANCE=ssh-fake  the stub `ssh`, the fake GitHub and the fake `claude` (the relay
//                               set's gh-17), the cut a file the scenario's `ssh` refuses on.
//
// The record, `target/acceptance/ssh.md` (gitignored: it names the repository and the PR), says
// what the try proved and what it did not, and is written on every outcome. The container and its
// volume (the login copy, R21) are `run.mjs down`'s, the controller's last step: never this spec's.
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { CREDENTIALS, CUT_ARGS, docker, GH_HOSTS, harnessFiles, HOME, loginMode, loginWords, ALIAS as REAL_ALIAS, REMOTE_CLAUDE, remoteAgentRows, remoteClaude, remoteClone, remoteFile, remoteGit, remoteHasFile, RESTORE_ARGS } from "../../ci/ssh-host/run.mjs";
import { ACCEPTANCE, MUSL_HELPER, relayDecision, SSH_ALIAS, listSource, sshEntry, sshSite, workersRefusal } from "../scenarios.mjs";
import {
  answer,
  answerText,
  approve,
  argvOf,
  bgStarts,
  closeSettings,
  engineLogLines,
  isAlive,
  openAddSsh,
  openSection,
  openSettings,
  passQa,
  isGateEntry,
  liveBatch,
  readStore,
  settled,
  select,
  sendNewBatch,
  startDocs,
  typeOver,
  waitForGate,
  waitForItem,
  waitInPage,
  waitUntil,
  featureOnStartCard,
  pressStart,
} from "../support.mjs";

/** Add SSH host's verdict on a test that passed, with or without warnings. */
const PASSED_VERDICT = /^Passed(\.| with \d+ warnings?: .+\.)$/i;

const FAKE = ACCEPTANCE === "ssh-fake";
const REPO = fileURLToPath(new URL("../..", import.meta.url));
const OUT = join(REPO, "target", "acceptance");
const REPORT = join(OUT, "ssh.md");

const MINUTE = 60_000;
/**
 * The try's times, in ms: `test` the host's Test and its row; `gate` the Run up to its gate; `start`
 * the gate's Worker at work; `hold` the cut; `back` the row unreachable, then connected again, and
 * the second reconcile (the back-off is 5, 15, 60, then 300 s, `domain::host::next_retry`: a 60 s cut
 * reconnects about 80 s after it began, or one 300 s wait later if that try fails too); `step` the
 * Worker to its PR; `spec` the mocha timeout, of which `after` is kept for the stop, the PR and the record.
 */
const TIMES = FAKE
  ? { test: 2 * MINUTE, gate: 3 * MINUTE, start: 3 * MINUTE, hold: 10_000, back: 3 * MINUTE, step: 10 * MINUTE, spec: 30 * MINUTE, after: 5 * MINUTE }
  : { test: 5 * MINUTE, gate: 20 * MINUTE, start: 15 * MINUTE, hold: MINUTE, back: 8 * MINUTE, step: 90 * MINUTE, spec: 150 * MINUTE, after: 20 * MINUTE };
/** How long an `attach` Question stays open, and an Item sits with no Worker at work and no Question, before the try fails. */
const ATTACH_LIMIT = 10 * MINUTE;
const STUCK_LIMIT = 5 * MINUTE;
/** How long the try waits for the engine to take a pressed card, and how often it reads the store. */
const TAKEN_TIMEOUT = 2 * MINUTE;
const POLL = 5_000;

/** The `next` lines the try reads (`domain::relay`, `domain::rules`, `domain::qa`, `domain::dispatch`, `domain::commands`). */
const WAITS_FOR_QA = "waits for the QA plan";
const WAITS_FOR_YOUR_QA = "waits for your QA";
const COULD_NOT_START = "worker could not start: ";
const QA_AUTHOR_FAILED = "QA author failed: ";
const START_CAP_REACHED = "not started: the Run's start cap is reached";
const OWNER_SKIP = "owner skip from HUD";
const TRUST_LEAD = "Trust ";
const REVIEWER_LEAD = "Who reviews ";

/** What the try cannot prove, on any outcome (spec §6). */
const NOT_PROVED = [
  "Two machines: the container shares this PC's CPU and kernel, and the link is loopback through Docker's published port (the user's choice, spec §6).",
  "The Mac helpers: only CI's `--version` runs them (`helpers-mac`).",
  "The user's own ssh config, agent and ProxyJump: the app's `ssh` is a wrapper that adds `-F` and the run's scratch config, with one key of the run's own.",
  "A silent link: the cut stops every sshd, so the session ends at once; the ServerAlive timeout (45 s) and its exit 255 are the engine's tests' (`host.rs`).",
  "A sleep, a reboot or a clock skew of the host; an `ssh` host on Windows (phase 4).",
];

/** The fakes' run: the scenario's stub machine behind `acme-box` (`sshSite`), the session's `claude` config and the fake's agents list. */
function fakeActions() {
  const site = sshSite(process.env.JARVIS_E2E_SCENARIO_DIR);
  const config = process.env.JARVIS_E2E_CLAUDE_CONFIG;
  const read = (file, fallback) => {
    try {
      return JSON.parse(readFileSync(join(config, file), "utf8"));
    } catch {
      return fallback;
    }
  };
  /** The helper the engine runs behind the alias: the installed build as `host --login-env`. */
  const helpers = () =>
    readdirSync("/proc")
      .filter((name) => /^\d+$/.test(name))
      .map(Number)
      .filter((pid) => isAlive(pid) && argvOf(pid)[0] === site.helper && argvOf(pid)[1] === "host");
  return {
    alias: SSH_ALIAS,
    what: "the stub ssh, the fake GitHub and the fake claude (the relay set's gh-17)",
    cutHow: "a file the scenario's ssh refuses on (exit 255, `Connection refused`), and the helper killed",
    login: () => "the fakes' (no login file)",
    preflight: () => null,
    clone: () => realpathSync(site.clone),
    trusted: (folder) => read(".claude.json", {}).projects?.[folder]?.hasTrustDialogAccepted === true,
    cut: () => {
      writeFileSync(site.cut, "");
      for (const pid of helpers()) {
        process.kill(pid, "SIGKILL");
      }
    },
    restore: () => rmSync(site.cut, { force: true }),
    rows: (name) => read("fake-agents.json", []).filter((row) => row.name === name),
    bgStarts: (name) => bgStarts(name).length,
    branch: () => null,
    defaultBranch: () => null,
    pr: () => null,
    closePr: () => "not closed: the fake's PR",
    stop: () => "the session's end kills the fake Workers",
    worktrees: () => "(the fakes make no worktree)",
  };
}

/** The real run: the container of `ci/ssh-host/` as `me`, by `docker exec`, which a cut link does not stop; the harness's `gh` for the PR. */
function realActions(entry) {
  const repo = entry.scope.repo;
  const clone = remoteClone(repo);
  return {
    alias: REAL_ALIAS,
    what: "the real ssh to the container of ci/ssh-host/ (sshd, the user's claude and gh, a clone of the test repository), and the real GitHub",
    cutHow: "every sshd in the container stopped (`run.mjs cut`), then started again (`run.mjs restore`)",
    login: () => loginWords(loginMode()),
    preflight: () => {
      if (!existsSync(harnessFiles().state)) {
        return "no container is up: run `node ci/ssh-host/run.mjs up` and its hand steps first";
      }
      // The helper the app installs on the container, built here from this checkout: cargo's own
      // freshness is the proof it holds the app's engine's code (an mtime is not: cargo leaves an
      // up-to-date binary alone while stage-engine relinks the debug engine). The engine reads a
      // helper of another version as out of date, so the versions must match too.
      const build = ["build", "-p", "jarvis-engine", "--release", "--locked", "--target", "x86_64-unknown-linux-musl"];
      try {
        // Into this checkout's target/, where the scenario links the helper from (`MUSL_HELPER`).
        execFileSync("cargo", build, { cwd: REPO, env: { ...process.env, CARGO_TARGET_DIR: join(REPO, "target") }, stdio: ["ignore", "inherit", "inherit"] });
      } catch (error) {
        return `\`cargo ${build.join(" ")}\` failed: ${error.message}`;
      }
      const appEngine = join(REPO, "target", "debug", "jarvis-engine");
      const [helper, engine] = [MUSL_HELPER, appEngine].map((binary) => execFileSync(binary, ["--version"], { encoding: "utf8" }).trim());
      if (helper !== engine) {
        return `the helper build says ${JSON.stringify(helper)}, the app's engine ${JSON.stringify(engine)}: rebuild the debug shell from this checkout`;
      }
      const missing = [
        [REMOTE_CLAUDE, "claude (hand step 1)"],
        [CREDENTIALS, "the claude login (hand step 2)"],
        [GH_HOSTS, "the gh login (hand step 2)"],
        [`${clone}/.git/config`, `the clone of ${repo} (hand step 5)`],
      ].filter(([path]) => !remoteHasFile(path));
      return missing.length > 0 ? `the container has no ${missing.map(([, what]) => what).join(", ")}: \`node ci/ssh-host/run.mjs steps\`` : null;
    },
    clone: () => clone,
    trusted: (folder) => {
      try {
        return JSON.parse(remoteFile(`${HOME}/.claude.json`)).projects?.[folder]?.hasTrustDialogAccepted === true;
      } catch {
        return false;
      }
    },
    cut: () => docker(CUT_ARGS),
    restore: () => docker(RESTORE_ARGS),
    rows: (name) => remoteAgentRows().filter((row) => row.name === name),
    bgStarts: null,
    branch: (cwd) => remoteGit(cwd, ["branch", "--show-current"])?.trim() || null,
    defaultBranch: () => remoteGit(clone, ["symbolic-ref", "--short", "refs/remotes/origin/HEAD"])?.trim().replace(/^origin\//, "") || null,
    pr: (number) => JSON.parse(execFileSync("gh", ["pr", "view", String(number), "--repo", repo, "--json", "number,url,headRefName,state"], { encoding: "utf8" })),
    closePr: (number) => {
      execFileSync("gh", ["pr", "close", String(number), "--repo", repo, "--delete-branch"], { encoding: "utf8" });
      return "closed by the try, its branch deleted";
    },
    stop: (id) => remoteClaude(["stop", id]).trim() || "stopped",
    worktrees: () => remoteGit(clone, ["worktree", "list"]) ?? "(unreadable)",
  };
}

/** The engine's "reconciled the host's Workers" lines for `alias` (`work::workers`): one per connection. */
function reconcileLines(alias) {
  return engineLogLines().filter((line) => line.includes("reconciled the host's Workers") && line.includes(`host=${alias}`));
}

/** The ssh host's row state in Settings. */
function hostState(alias) {
  return $(`[data-part='hosts'] [data-host='${alias}'] [data-part='host-state']`);
}

/** Starts recording, in the page, every text the host's state shows (as `ssh-host.e2e.mjs` does): a short state is seen however slow the driver polls. */
function recordHostStates(alias) {
  return browser.execute((name) => {
    const seen = [];
    window.__e2eHostStates = seen;
    const note = () => {
      // The state's words, and the reason the card shows under them when it has one.
      const card = document.querySelector(`[data-host='${name}']`);
      const state = card?.querySelector("[data-part='host-state']")?.textContent ?? "";
      const reason = card?.querySelector("[data-part='host-reason']")?.textContent ?? "";
      const text = reason === "" ? state : `${state}: ${reason}`;
      if (seen.at(-1) !== text) {
        seen.push(text);
      }
    };
    new MutationObserver(note).observe(document.body, { subtree: true, childList: true, characterData: true });
    note();
  }, alias);
}

function hostStates() {
  return browser.execute(() => [...(window.__e2eHostStates ?? [])]);
}

const isDown = (text) => text.startsWith("machine down since ");

/** Adds `alias` through Settings: its Test must pass (each step recorded), then Add, and its row connected with its clone found. */
async function addHost(alias, record) {
  await openSettings("hosts");
  await openAddSsh();
  await typeOver("[data-part='ssh-alias']", alias);
  await $("[data-action='test-ssh']").click();
  const outcome = await waitInPage(
    () => document.querySelector("[data-part='test-verdict']")?.textContent || document.querySelector("[data-part='test-reasons']")?.textContent || false,
    [],
    { timeout: TIMES.test, message: `the test of ${alias}'s verdict` },
  );
  record.test = {
    verdict: outcome,
    steps: await browser.execute(() => [...document.querySelectorAll("[data-part='test-step']")].map((step) => `${step.dataset.step}: ${step.lastElementChild?.textContent}`)),
  };
  // "Passed." with no warning, "Passed with 2 warnings: …." with some (Settings' Add SSH host).
  if (!PASSED_VERDICT.test(outcome)) {
    throw new Error(`the test of ${alias} did not pass: ${outcome}`);
  }
  const add = await $("[data-action='add-ssh']");
  await expect(add).toBeEnabled();
  await add.click();
  await waitUntil(() => readStore().hosts.some((host) => host.kind.type === "ssh" && host.kind.alias === alias), { message: `${alias} in store.json` });
  // The state shows in capitals: WebDriver's text is the rendered one.
  await expect(hostState(alias)).toHaveText(/^connected$/i, { wait: TIMES.test });
  const clones = await $(`[data-part='hosts'] [data-host='${alias}'] [data-part='clones-found']`);
  await expect(clones).toHaveText(/^[1-9]\d* clones? found$/i, { wait: TIMES.test });
  record.test.clones = await clones.getProperty("textContent");
  await closeSettings();
}

/**
 * Starts the batch of the entry's hand-picked `items` (a `list` source), one agent at once, through
 * `sendNewBatch`: the doc the engine stores must hold both, or its batch is closed at once (the cost
 * guard that replaces the caps).
 */
async function startBatch(entry) {
  await sendNewBatch(listSource(entry), { agentsAtOnce: entry.agentsAtOnce });
}

/**
 * The option the try answers a Question before the gate with, as the Worker try does: Yes to a
 * trust `confirm`, a reviewer's first option, a rating's recommended or first. An Item's other
 * `confirm` (the acme board's "Continue #13?") gets No, which acts on nothing; any other `confirm`
 * throws. Never Allow.
 */
function optionFor(id, question) {
  const options = question.options ?? [];
  const isTrust = !question.item && question.question.startsWith(TRUST_LEAD);
  const isReviewer = !question.item && question.question.startsWith(REVIEWER_LEAD);
  if (question.kind === "confirm" && !isTrust && !(question.item && options.includes("No"))) {
    throw new Error(`the Question ${id} is a confirm the try does not know, so it answers nothing: ${JSON.stringify(question)}`);
  }
  const option = question.kind === "confirm" && !isTrust ? "No" : isTrust ? "Yes" : isReviewer ? options[0] : options.includes(question.recommended) ? question.recommended : options[0];
  if (option === undefined || !options.includes(option) || option === "Allow") {
    throw new Error(`the Question ${id} has no option the try answers with: ${JSON.stringify(question)}`);
  }
  return { option, isTrust };
}

/** Answers each Question before the gate (`record.questions`), the trust key seen written on the host; resolves with the gate's id. */
async function answerUpToGate(record, actions) {
  const answered = new Set();
  const deadline = Date.now() + TIMES.gate;
  for (;;) {
    const doc = startDocs().at(-1);
    if (doc?.doneAt && doc.note !== null) {
      throw new Error(`the start step stopped the Run: ${doc.note}`);
    }
    const { hud: state } = readStore();
    const { questions } = state;
    const open = Object.entries(questions ?? {}).filter(([id]) => !answered.has(id));
    const asks = open.filter((entry) => !isGateEntry(entry, state));
    if (asks.length === 0 && settled(state)) {
      return waitForGate();
    }
    for (const [id, question] of asks) {
      const { option, isTrust } = optionFor(id, question);
      if (question.item) {
        await select(question.item);
      }
      const taken = await answer(id, option);
      answered.add(id);
      record.questions.push({ id, kind: question.kind, question: question.question, answer: option, note: taken.note ?? null });
      if (isTrust) {
        const folder = /^Trust (.+) for Workers\?$/.exec(question.question)?.[1];
        record.trust = { folder, written: false };
        await waitUntil(() => folder && actions.trusted(folder), { timeout: MINUTE, message: `the trust key of ${folder} in the host's .claude.json` });
        record.trust.written = true;
      }
    }
    if (Date.now() > deadline) {
      throw new Error(`the Run did not wait at its gate within ${TIMES.gate / MINUTE} min`);
    }
    await browser.pause(1_000);
  }
}

/** The history lines of `item`, oldest first. */
function historyOf(item) {
  return Object.values(item?.history ?? {});
}

/** The name of `item`'s last Worker, from its start lines (`worker gh-17 started[ on :port]`). */
function workerName(item) {
  return historyOf(item)
    .map((line) => /^worker (\S+) started\b/.exec(line)?.[1])
    .filter(Boolean)
    .at(-1);
}

/** Whether an agent `row` is stopped: no process, no status, an ended state (`domain::agents`'s table). */
function isStopped(row) {
  return (row.pid ?? null) === null && (row.status ?? null) === null && ["done", "stopped"].includes(row.state);
}

/** Where `item` stands: `{passed}`, `{failed}` with why, `{stuck}` while nothing moves it, null on its way (`open`: a Question of its own is open). */
function standingOf(item, open) {
  const next = item.next ?? null;
  const state = item.worker?.state ?? null;
  if (item.class === "in-review" && Number.isInteger(item.pr?.number)) {
    return { passed: true };
  }
  if (item.class === "skipped") {
    return { failed: `skipped: ${JSON.stringify(next)}` };
  }
  if (next?.startsWith(COULD_NOT_START) || next?.startsWith(QA_AUTHOR_FAILED) || next === START_CAP_REACHED) {
    return { failed: next };
  }
  if (state === "failed") {
    return { failed: `the Worker failed: ${JSON.stringify(next)}` };
  }
  if (open || state === "working" || [WAITS_FOR_QA, WAITS_FOR_YOUR_QA].includes(next)) {
    return null;
  }
  return { stuck: `${item.class}, Worker ${state ?? "none"}, next ${JSON.stringify(next)}` };
}

/** Skips Item `id` from its panel, and waits until the engine took it. */
async function skip(id) {
  await select(id);
  const button = await $(`[data-action='command'][data-type='skip'][data-item='${id}']`);
  await waitUntil(() => button.isEnabled(), { message: `the Skip command of ${id} enabled` });
  await button.click();
  return waitForItem(id, (item) => item.class === "skipped" && item.next === OWNER_SKIP, { timeout: TAKEN_TIMEOUT, message: `${id} skipped "${OWNER_SKIP}"` });
}

/**
 * Where every Item and every host stands now, for the record of a failed step: each Item's class,
 * `next`, Worker and history from the store, the Run's state, and each host row's state as the HUD
 * shows the engine's snapshot in Settings (opened and closed again when it was shut).
 */
async function whereThingsStand() {
  const store = tryRead(() => readStore().hud);
  const items =
    typeof store === "string"
      ? store
      : Object.entries(store.items ?? {}).map(([id, item]) => ({ id, class: item.class ?? null, next: item.next ?? null, worker: item.worker ?? null, history: historyOf(item) }));
  let hosts;
  try {
    const shut = !(await $("[data-part='settings-dialog']").isDisplayed());
    if (shut) {
      await openSettings("hosts");
    } else {
      await openSection("hosts");
    }
    hosts = await browser.execute(() =>
      [...document.querySelectorAll("[data-part='hosts'] [data-host]")].map((row) => ({ host: row.dataset.host, state: row.querySelector("[data-part='host-state']")?.textContent ?? null })),
    );
    if (shut) {
      await closeSettings();
    }
  } catch (error) {
    hosts = `(unreadable: ${error.message})`;
  }
  return { run: typeof store === "string" ? store : (liveBatch(store)?.state ?? null), items, hosts };
}

/** Runs `what`, and returns its error's message in place of a throw: the record never loses the rest. */
function tryRead(what) {
  try {
    return what();
  } catch (error) {
    return `(unreadable: ${error.message})`;
  }
}

/**
 * The one Worker's cut (flow step 4): the link cut for `TIMES.hold`, the row unreachable and not
 * back during it, then connected again after the restore, the host reconciled again, the Worker
 * kept, and no new row of its name.
 */
async function cutAndRestore(actions, itemId, record) {
  const { alias } = actions;
  const item = readStore().hud.items[itemId];
  const name = workerName(item);
  const cut = (record.cut = { workerId: item.worker.id, name, problems: [] });
  const reconciles = reconcileLines(alias).length;
  cut.rowsBefore = actions.rows(name).map((row) => row.id);
  // No row of the Worker's own id would make the "no second --bg" below hold on no evidence.
  if (!cut.rowsBefore.includes(cut.workerId)) {
    cut.problems.push(`the host's agents list holds no row ${cut.workerId} of ${name} (${JSON.stringify(cut.rowsBefore)}): the second --bg is not checked`);
  }
  await openSettings("hosts");
  await recordHostStates(alias);
  await expect(hostState(alias)).toHaveText(/^connected$/i);

  const cutAt = Date.now();
  cut.at = new Date(cutAt).toISOString();
  // The link comes back on every outcome: a failed wait here must not leave the host cut.
  try {
    actions.cut();
    cut.unreachable = await waitUntil(async () => (await hostStates()).find(isDown), { timeout: TIMES.back, message: `${alias} unreachable after the cut` });
    cut.downAfterMs = Date.now() - cutAt;
    await browser.pause(Math.max(0, cutAt + TIMES.hold - Date.now()));
    const atRestore = await hostStates();
    if (atRestore.slice(atRestore.findIndex(isDown)).includes("connected")) {
      cut.problems.push(`${alias} was connected again while its link was cut: ${JSON.stringify(atRestore)}`);
    }
  } finally {
    cut.heldMs = Date.now() - cutAt;
    actions.restore();
  }
  const restoredAt = Date.now();
  await waitUntil(async () => (await hostStates()).at(-1) === "connected", { timeout: TIMES.back, message: `${alias} connected again after the restore` });
  cut.backAfterMs = Date.now() - restoredAt;
  cut.states = await hostStates();
  await closeSettings();

  await waitUntil(() => reconcileLines(alias).length > reconciles, { timeout: TIMES.back, message: `a second reconcile of ${alias}` });
  cut.reconciles = reconcileLines(alias);
  const after = readStore().hud.items[itemId];
  cut.workerAfter = after.worker ?? null;
  cut.adopted = historyOf(after).filter((line) => line.startsWith("adopted "));
  if (after.worker?.id !== cut.workerId && cut.adopted.length === 0) {
    cut.problems.push(`the Item's Worker is ${JSON.stringify(after.worker ?? null)} after the reconnect, not ${cut.workerId}, and no "adopted" line says why`);
  }
  if (after.worker?.host !== alias) {
    cut.problems.push(`the Item's Worker is on ${JSON.stringify(after.worker?.host ?? null)} after the reconnect, not ${alias}`);
  }
  cut.rowsAfter = actions.rows(name).map((row) => row.id);
  const added = cut.rowsAfter.filter((id) => !cut.rowsBefore.includes(id));
  if (added.length > 0) {
    cut.problems.push(`a new row named ${name} after the reconnect (a second --bg): ${added.join(", ")}`);
  }
  if (actions.bgStarts && actions.bgStarts(name) !== 1) {
    cut.problems.push(`the fake claude logged ${actions.bgStarts(name)} --bg starts of ${name}, not 1`);
  }
  record.problems.push(...cut.problems);
}

/** Drives Item `itemId` to `in-review` with a PR, pressing its cards (flow step 5); resolves with its standing. */
async function toThePr(actions, entry, itemId, record, handled, deadline) {
  const attachSeen = new Map();
  let stuckSince = null;
  const defaultBranch = actions.defaultBranch();
  for (;;) {
    const { questions = {} } = readStore().hud;
    for (const [qid, question] of Object.entries(questions)) {
      if (handled.has(qid) || question.item !== itemId) {
        continue;
      }
      const press = async (what) => {
        handled.add(qid);
        await select(itemId);
        try {
          return await what();
        } catch (error) {
          return { failed: `${qid} (${question.kind}) not taken: ${error.message}` };
        }
      };
      let taken;
      if (question.kind === "permission") {
        const branch = actions.branch(question.cwd);
        const decision = relayDecision(question, { expectedCommand: entry.expectedCommand, repo: entry.scope.repo, branch, defaultBranch });
        taken = await press(() => approve(qid, decision, { timeout: TAKEN_TIMEOUT }));
        record.asked.push(`\`${qid}\` permission ${question.tool} ${JSON.stringify(question.command)} on ${branch ?? "(branch not read)"}: **${decision}**`);
      } else if (question.kind === "qa") {
        taken = await press(() => passQa(qid, { timeout: TAKEN_TIMEOUT }));
        record.asked.push(`\`${qid}\` qa round ${question.round} at ${question.env?.url ?? "(no url)"}: every test passed`);
      } else if (question.kind === "text" && typeof question.recommended === "string" && question.recommended.trim() !== "") {
        const { recommended } = question;
        taken = await press(() => ((question.options ?? []).includes(recommended) ? answer(qid, recommended) : answerText(qid, recommended, { timeout: TAKEN_TIMEOUT })));
        record.asked.push(`\`${qid}\` text ${JSON.stringify(question.question)}: answered ${JSON.stringify(recommended)}`);
      } else if (question.kind === "attach") {
        if (!attachSeen.has(qid)) {
          attachSeen.set(qid, Date.now());
          record.asked.push(`\`${qid}\` attach ${JSON.stringify(question.question)}: left open for the controller`);
        }
        if (Date.now() - attachSeen.get(qid) > ATTACH_LIMIT) {
          return { failed: `the attach Question ${qid} stayed open ${ATTACH_LIMIT / MINUTE} min: ${JSON.stringify(question.question)}` };
        }
        continue;
      } else {
        handled.add(qid);
        record.asked.push(`\`${qid}\` ${question.kind} ${JSON.stringify(question.question)}: not answered`);
        return { failed: `a ${question.kind} Question the try does not answer: ${qid} ${JSON.stringify(question.question)}` };
      }
      if (taken?.failed) {
        return taken;
      }
    }
    const { items = {}, questions: open = {} } = readStore().hud;
    const item = items[itemId];
    if (!item) {
      return { failed: "the Item left the Run" };
    }
    const asks = Object.entries(open).some(([qid, question]) => question.item === itemId && (!handled.has(qid) || question.kind === "attach"));
    const judged = standingOf(item, asks);
    if (judged?.passed || judged?.failed) {
      return judged;
    }
    stuckSince = judged?.stuck ? (stuckSince ?? Date.now()) : null;
    if (stuckSince !== null && Date.now() - stuckSince > STUCK_LIMIT) {
      return { failed: `stuck ${STUCK_LIMIT / MINUTE} min: ${judged.stuck}` };
    }
    if (Date.now() > deadline) {
      return { failed: `not in review with a PR by the deadline: ${JSON.stringify(item.next ?? null)}` };
    }
    await browser.pause(POLL);
  }
}

/**
 * Stops the Item's Worker when it or a row of its name is still live (flow step 6): a failed Item with
 * a live Worker skipped first, then `claude stop` in the container on each row still live, until every
 * row reads stopped. `record.stop` says which of these stopped it, from the rows, never assumed.
 */
async function stopLive(actions, itemId, passed, record) {
  const item = tryRead(() => readStore().hud.items?.[itemId]);
  const state = item?.worker?.state ?? null;
  const live = ["working", "blocked"].includes(state);
  if (live && !passed) {
    await skip(itemId).catch((error) => record.problems.push(`The skip of ${itemId}: ${error.message}`));
  }
  if (FAKE) {
    record.stop = live ? actions.stop(item.worker.id) : `not live (${state ?? "no Worker"})`;
    return;
  }
  const name = workerName(item);
  if (!name) {
    record.stop = "no Worker started";
    return;
  }
  const rows = () => actions.rows(name);
  const stopped = () => {
    const seen = rows();
    return seen.length > 0 && seen.every(isStopped);
  };
  if (!live && stopped()) {
    record.stop = `not live (${state}); every row of ${name} reads stopped`;
    return;
  }
  if (live && !passed && (await waitUntil(stopped, { timeout: 2 * MINUTE, interval: 5_000, message: `${name}'s rows stopped` }).catch(() => false))) {
    record.stop = `stopped by the skip (the Item was ${state})`;
    return;
  }
  const ids = rows()
    .filter((row) => !isStopped(row))
    .map((row) => `${row.id}: ${tryRead(() => actions.stop(row.id))}`);
  const done = await waitUntil(stopped, { timeout: MINUTE, interval: 5_000, message: `${name}'s rows stopped after claude stop` }).catch((error) => {
    record.problems.push(error.message);
    return false;
  });
  record.stop = `${done ? "stopped" : "NOT stopped"} by claude stop in the container (the Item's Worker was ${state ?? "gone"}): ${ids.join("; ") || "no live row"}`;
}

function fenced(lines) {
  return ["```", ...(lines.length > 0 ? lines : ["(none)"]), "```"];
}

/** `target/acceptance/ssh.md` of the try's `record`: what it proved and what it did not. */
function report(record) {
  const cut = record.cut;
  const proved = [
    [PASSED_VERDICT.test(record.test?.verdict ?? ""), `Add SSH host through its Test over ${FAKE ? "the stub" : "a real"} ssh: ${record.test?.verdict ?? "(not reached)"}; ${record.test?.clones ?? "no clone seen"}`],
    [Boolean(record.worker), `One Worker started on the alias: ${record.worker ? `${record.worker.name} (${record.worker.id}) on ${record.worker.host}` : "(none)"}`],
    [
      Boolean(cut?.reconciles) && cut.problems.length === 0,
      cut ? `The link cut ${Math.round((cut.heldMs ?? 0) / 1000)} s, the row ${JSON.stringify(cut.unreachable ?? null)}, connected again ${Math.round((cut.backAfterMs ?? 0) / 1000)} s after the restore, reconciled again, the Worker kept, no second --bg` : "The cut: not reached",
    ],
    [record.pr?.state === "OPEN" || (FAKE && Number.isInteger(record.prNumber)), `An open PR: ${record.pr ? `#${record.pr.number} ${record.pr.url} on ${record.pr.headRefName}, ${record.pr.state}` : record.prNumber ? `#${record.prNumber} on the Item` : "(none)"}`],
  ];
  return [
    `# Acceptance: the ssh try (${FAKE ? "on the fakes" : "the container"})`,
    "",
    `**${record.result}**`,
    "",
    `On ${record.what}, at ${record.at}; at the step "${record.step}" when it ended. The cut: ${record.cutHow}. The host's logins: ${record.login}.`,
    "",
    ...(record.problems.length > 0 ? ["## Problems", "", ...record.problems.map((problem) => `- ${problem}`), ""] : []),
    "## What it proved",
    "",
    ...proved.map(([ok, line]) => `- ${ok ? "[x]" : "[ ] NOT:"} ${line}`),
    ...(FAKE ? ["", "On the fakes, all of it stands for the flow alone: no real ssh, claude or GitHub ran."] : []),
    "",
    "## What it does not prove",
    "",
    ...NOT_PROVED.map((line) => `- ${line}`),
    "",
    "## The test's steps",
    "",
    ...fenced(record.test?.steps ?? []),
    "",
    "## Questions before the gate",
    "",
    ...(record.questions.length > 0 ? record.questions.map((q) => `- \`${q.id}\` (${q.kind}) ${q.question}: **${q.answer}**${q.note ? ` (note: ${q.note})` : ""}`) : ["- none"]),
    "",
    record.trust ? `Trust: asked for \`${record.trust.folder}\`; the key ${record.trust.written ? "was written to" : "is NOT in"} the host's .claude.json.` : "Trust: not asked.",
    "",
    "## The cut",
    "",
    ...fenced(cut ? [JSON.stringify({ ...cut, reconciles: cut.reconciles?.length ?? 0 }, null, 2), "", ...(cut.reconciles ?? [])] : []),
    "",
    "## The Worker's cards after the cut",
    "",
    ...(record.asked.length > 0 ? record.asked.map((line) => `- ${line}`) : ["- none"]),
    "",
    ...(record.stood
      ? [
          "## Where things stood when it failed",
          "",
          `The batch: ${JSON.stringify(record.stood.run)}. The hosts:`,
          "",
          ...fenced([JSON.stringify(record.stood.hosts, null, 2)]),
          "",
          ...(Array.isArray(record.stood.items)
            ? record.stood.items.flatMap((item) => [
                `### ${item.id}: ${item.class}, next ${JSON.stringify(item.next)}`,
                "",
                `Worker: \`${JSON.stringify(item.worker)}\``,
                "",
                ...fenced(item.history),
                "",
              ])
            : [String(record.stood.items), ""]),
        ]
      : []),
    "## The end",
    "",
    `- The Worker: ${record.stop ?? "(not read)"}`,
    `- The PR: ${record.prClosed ?? "(not closed)"}`,
    "",
    "The Item's history:",
    "",
    ...fenced(record.history ?? []),
    "",
    "The rows of its name on the host:",
    "",
    ...fenced([JSON.stringify(record.rows ?? null, null, 2)]),
    "",
    "The clone's worktrees (D12: nothing removes them):",
    "",
    ...fenced(String(record.worktrees ?? "(not read)").trim().split("\n")),
    "",
  ].join("\n");
}

describe("the ssh try: Add SSH host through its Test, one Worker on it, its link cut and restored, to an open PR", () => {
  before(() => {
    mkdirSync(OUT, { recursive: true });
    rmSync(REPORT, { force: true });
  });

  it("runs one Worker on the ssh host to an open PR across a cut link, and records what it proved", async function () {
    this.timeout(TIMES.spec);
    const deadline = Date.now() + TIMES.spec - TIMES.after;
    const entry = sshEntry();
    const refusal = workersRefusal(entry);
    if (refusal) {
      throw new Error(`the ssh try refuses to start: ${refusal}`);
    }
    const actions = FAKE ? fakeActions() : realActions(entry);
    const unready = actions.preflight();
    if (unready) {
      throw new Error(`the ssh try refuses to start: ${unready}`);
    }
    const record = { result: "INCOMPLETE", problems: [], what: actions.what, cutHow: actions.cutHow, login: tryRead(() => actions.login()), at: new Date().toISOString(), step: "Settings", questions: [], trust: null, asked: [] };
    let itemId = null;
    let passed = false;
    try {
      record.step = "the host's test";
      await addHost(actions.alias, record);

      record.step = "the start";
      await startBatch(entry);
      record.step = "the Questions and the gate";
      const gateId = await answerUpToGate(record, actions);
      if (!Object.values(readStore().hud.items ?? {}).some((item) => item.class === "todo")) {
        throw new Error("the gate starts no Item: no Item is todo");
      }
      // Since user-flow P4 (D4) a small and clear rating proposes Quick fix (no QA card, its plan approved by itself):
      // the try's Items go on Feature, whose QA and plan it answers.
      await pressStart(await featureOnStartCard(), "start");

      record.step = "the Worker at work";
      const [id, item] = await waitUntil(
        () => Object.entries(readStore().hud.items ?? {}).find(([, candidate]) => ["working", "blocked"].includes(candidate.worker?.state) && workerName(candidate)) ?? false,
        { timeout: TIMES.start, message: "the gate's Worker at work" },
      );
      itemId = id;
      record.worker = { item: id, id: item.worker.id, name: workerName(item), host: item.worker.host };
      if (item.worker.host !== actions.alias) {
        throw new Error(`the Worker started on ${JSON.stringify(item.worker.host)}, not ${actions.alias}`);
      }

      record.step = "the cut";
      await cutAndRestore(actions, itemId, record);

      record.step = "the Worker to its PR";
      // An answered Question stays in the store: the ones before the gate are handled already.
      const handled = new Set([gateId, ...record.questions.map((q) => q.id)]);
      const standing = await toThePr(actions, entry, itemId, record, handled, Math.min(deadline, Date.now() + TIMES.step));
      if (standing.failed) {
        throw new Error(`${itemId}: ${standing.failed}`);
      }
      passed = true;
      record.prNumber = readStore().hud.items[itemId].pr.number;
      record.step = "the PR on GitHub";
      if (!FAKE) {
        record.pr = actions.pr(record.prNumber);
        if (record.pr.state !== "OPEN") {
          record.problems.push(`PR #${record.prNumber} is ${record.pr.state} on GitHub, not OPEN`);
        }
      }
    } catch (error) {
      // Why a step failed or timed out: where every Item and every host stood at that moment.
      record.stood = await whereThingsStand();
      const items = Array.isArray(record.stood.items) ? record.stood.items : [];
      const nexts = items.map((item) => `${item.id} ${item.class}, next ${JSON.stringify(item.next)}`).join("; ");
      record.problems.push(`At ${record.step}: ${error.message}${nexts ? ` (the Items: ${nexts})` : ""}`);
    } finally {
      // A try that failed before it named its Item still cleans up: the Item of the entry's repository
      // whose Worker this Run started on the alias. Never one only by its PR: an Item may hold an older PR.
      itemId ??= tryRead(() => Object.entries(readStore().hud.items ?? {}).find(([, item]) => item.repo === entry.scope.repo && item.worker?.host === actions.alias && workerName(item))?.[0]) ?? null;
      if (typeof itemId === "string" && !itemId.startsWith("(unreadable")) {
        record.step = "the stop";
        await stopLive(actions, itemId, passed, record).catch((error) => record.problems.push(`At the stop: ${error.message}`));
        const last = tryRead(() => readStore().hud.items?.[itemId]);
        record.history = historyOf(last);
        const name = workerName(last);
        record.rows = name ? tryRead(() => actions.rows(name)) : null;
        record.worktrees = tryRead(() => actions.worktrees());
        const number = last?.pr?.number;
        if (Number.isInteger(number)) {
          record.prClosed = `#${number}: ${tryRead(() => actions.closePr(number))}`;
        }
      }
      record.result = record.problems.length === 0 ? `PASSED: ${record.worker?.name} on ${record.worker?.host} across a ${Math.round((record.cut?.heldMs ?? 0) / 1000)} s cut, to PR #${record.prNumber}` : "FAILED";
      writeFileSync(REPORT, report(record));
    }
    if (record.problems.length > 0) {
      throw new Error(`the ssh try failed (${record.problems.length} problem${record.problems.length === 1 ? "" : "s"}): see ${REPORT}`);
    }
  });
});
