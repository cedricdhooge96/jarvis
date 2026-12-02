// The merge try (Plan 3C Task 3, U15 step 3, Ruling 3C-P1): one PR through the whole app, from a
// user's comment over a paid Worker's fix round to the merge at the approved head, at the reviewer
// proxy (`reviewer-proxy.mjs`, `--github-url`), as the test repository has one account and GitHub
// refuses an approval of one's own PR.
//
// Since user-flow P1 the Worker only commits: its session cannot push and `gh` is signed out. It ends
// its fix round with `FIXED:` and a `Reply T<k>:` block per thread; the engine runs the repository's
// checks, pushes onto the PR's branch and posts each reply on its thread (`AddPullRequestReviewThreadReply`,
// which the proxy records: only the app's calls pass it, the harness's `gh` goes to GitHub direct).
//
// The flow, one over the injected actions of `fakeActions` and `realActions`:
//   1. `mergeRefusal` before anything paid. On the real project no repository is connected: the
//      planted PR's repository asks its setup card, which the try answers Looks right (and, with the
//      entry's `boardWords`, sets the Setup's Board row, so the card moves). At the gate its plan must
//      name `follow PR #<pr>`, the Item be rated (a fix Worker's prompt needs its rating) and no Item
//      hold a live Worker. Yes with every other row left out: a plain Yes would start the project's
//      Todo cards as paid Workers.
//   2. A success status on the head H0, and the review comment as the user (on the real project a
//      file comment of the PR's first file: a review thread, which the Worker answers by a `Reply`
//      block; a plain PR comment gets none), up to the Item's `fix sent:` line.
//   3. Every `permission` card Denied (the Worker has nothing to ask for: no push, no `gh`), its
//      `text` Question answered with its recommendation, a `qa` card passed. A new head (the
//      engine's push), with its status at once, and only then H0 approved at the proxy: H0 approved
//      and green is held by the live Worker alone, so a round that ends with no push, or a failed
//      start, would merge the unfixed H0. A round that ends with no push fails.
//   4. The head at the round's end is H1. Its status, if a later push moved it.
//   5. `re-requested reviewer-a @ <H1 12>`, a read at H1 with G2 `ok`, a poll more, the PR still open
//      and no merge at the proxy: an approval of H0 alone merges nothing, with G3 the only gate left.
//   6. On the real project the user's own thread, which the engine's marked reply answered and
//      which therefore waits on the user, resolved by the harness as the user (the fake's thread is
//      the reviewer's: their approval of H1 agrees, and the engine resolves it).
//      H1 approved; MERGE? ("Merge #<pr>?", spec §5.6) asked on H1 and answered "Merge now"; the
//      Item `done` with `merged`.
//   7. The reads: the PR `MERGED` at H1, the proxy's one merge at H1, the engine's `pushed <branch>
//      at <H1 12>` and `replied on <place>` lines with at least one reply at the proxy, the issue
//      closed, the card at the done word (on the real project only with `boardWords`), one Worker
//      started in the Run. On every outcome: Stop, then this Run's Workers and
//      every `gh-*` background row under the planted clone stopped by `claude stop <id>`, until a list
//      20 s later still shows none (`stopWorkers`); one that does not stop is a problem of the try.
//      Every wait shares one deadline (`mergeTimes`), so this `finally` always has room. Every merge
//      ask is recorded; only MERGE? on H1 after its approval is answered (every merge waits for the
//      user's "Merge now", user-flow spec §5.6), any other stays open. A Worker on any other Item
//      (one started without the try's Start) ends the try at once, with that same stop.
//
// The relay is not the safety bound (`MERGE_BOUNDS`): the record says so.
//
// On demand only, never in the suite or CI (`excludedSpecs`):
//   JARVIS_ACCEPTANCE=merge       the test project: the `merge` entry of `acceptance.local.json`,
//                                 the real GitHub and the user's own `claude` and `gh`. The
//                                 controller runs it, never an implementer: it writes and it is paid.
//   JARVIS_ACCEPTANCE=merge-fake  `prsBoard`'s fake GitHub and fake `claude`, PR #31.
//
//   DISABLE_AUTOUPDATER=1 JARVIS_ACCEPTANCE=merge xvfb-run --auto-servernum npm --prefix e2e-app test -- --spec specs/acceptance-merge.e2e.mjs
//
// The record, `target/acceptance/merge.md`, is written on every outcome and names the repository:
// `target/` is gitignored, and every failure names only the record.
import { execFileSync } from "node:child_process";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { ACCEPTANCE, foundRows, ghConfigDir, listSource, LOCAL_HOST, LOOKS_RIGHT, MERGE_BOUNDS, MERGE_FORGED, MERGE_UNCHECKED, mergeEntry, mergeRefusal, mergeRepoAsk, mergeTimeLeft, mergeTimes, otherLiveWorkers, rowsToStop } from "../scenarios.mjs";
import {
  answer,
  answerText,
  approve,
  bgStarts,
  clonesOf,
  engineLogLines,
  fakeGraphql,
  fakeRecorded,
  fakeScenario,
  closeBatch,
  gateQuestions,
  isGateEntry,
  liveBatch,
  passQa,
  proxyApprove,
  proxyRecorded,
  readStore,
  sendNewBatch,
  settled,
  startDocs,
  waitAtRest,
  waitForGate,
  waitUntil,
  writeRepoSetup,
  featureOnStartCard,
  pressStart,
} from "../support.mjs";

const FAKE = ACCEPTANCE === "merge-fake";
const REPO = fileURLToPath(new URL("../..", import.meta.url));
const OUT = join(REPO, "target", "acceptance");
const REPORT = join(OUT, "merge.md");

/**
 * The Run up to its gate (a real view's ratings take minutes each; the fakes answer at once); each wait
 * past the Yes (a real Worker's fix round, or a probe on the fakes, `MIN_POLL`, a minute, and its
 * reads); the spec's mocha timeout, of which every wait shares what `STOP_ROOM` leaves.
 */
const { gate: GATE_TIMEOUT, step: STEP_TIMEOUT, spec: SPEC_TIMEOUT, stopRoom: STOP_ROOM } = mergeTimes(FAKE);
/** How long the engine may take to take a pressed card, as a real try gives it. */
const TAKEN_TIMEOUT = 2 * 60_000;
/** How long the Workers' rows may take to read stopped, in all, as the Worker try gives one. */
const ROW_STOP_TIMEOUT = 5 * 60_000;
/** How long no row may want stopping before the try believes it: Stop aborts a `--bg` in flight, whose row can land later. */
const SETTLE = 20_000;
/** How often the flow reads the store. */
const TICK = FAKE ? 1_000 : 5_000;

/** The lead of a merge-ask's id (`domain::pr_merge::ask_prefix`). */
const MERGE_ASK = "merge-";

/** MERGE?'s option that merges at the asked head (`domain::pr_merge`). */
const MERGE_NOW = "Merge now";

/** The fake GitHub's PR #31: the fixture's Copilot thread, the thread the fake comment opens, the head the fake's push makes. */
const COPILOT_THREAD = "PRRT_acme_demo_31_1";
/** The head the engine pushes for the fake Worker's `FIXED: 5f06c59`: the fake names its own empty commit on top of the clones' first commit instead (issue #90, `fake-claude`'s `worker_commit`), which the fake then serves as PR #31's head, as GitHub would. */
const FAKE_H1 = "b6621c6b2e8664a18efcee1adf65dce38d326de4";
const REVIEWER = "reviewer-a";

/** A green check rollup on a PR's head commit, as the fake serves PR #31's. */
const GREEN = {
  state: "SUCCESS",
  contexts: { pageInfo: { hasNextPage: false }, nodes: [{ __typename: "CheckRun", name: "build", status: "COMPLETED", conclusion: "SUCCESS" }] },
};

/**
 * The flow's actions on the fakes. PR #31 is a recorded PR, no planted one: `prepare` makes it read
 * as the plant does. Its fixture's approval would merge it at the Yes's own read, and its answered
 * Copilot thread would have the resolve ask that bot again, a real `RequestReviews`. The fake has no
 * PR comment: a thread by the reviewer stands for it, and the Worker's push answers it, so a new head
 * sends no second fix.
 */
function fakeActions({ repo, pr, scope }) {
  const [owner, name] = repo.split("/");
  const facts = async () => (await fakeGraphql("PrFacts", { owner, name, number: pr })).repository.pullRequest;
  return {
    async prepare() {
      await fakeScenario({ control: "addReview", repo, number: pr, login: REVIEWER, state: "DISMISSED" });
      await fakeGraphql("ResolveReviewThread", { threadId: COPILOT_THREAD });
    },
    comment: () => fakeScenario({ control: "addThread", repo, number: pr, login: REVIEWER }),
    status: () => fakeScenario({ control: "setChecks", repo, number: pr, rollup: GREEN }),
    headOf: async () => (await facts()).headRefOid,
    mergedAt: async () => (await facts()).mergedAt ?? null,
    /** The engine pushes the fake Worker's commit to a local bare repository and posts its reply on the thread (P1 Task 11): the fake GitHub's head moves as GitHub's would. */
    async workerPush() {
      await fakeScenario({ control: "pushHead", repo, number: pr, oid: FAKE_H1 });
    },
    /** The fake's thread is the reviewer's: their approval of H1 makes it agreed, and the engine resolves it. */
    async resolveOwnThreads() {
      return [];
    },
    async reads(issue) {
      const pull = await facts();
      const issues = await fakeGraphql("ReadIssues", { owner, name, [`i${issue}`]: issue });
      const [boardOwner, number] = scope.project.split("/");
      const board = await fakeGraphql("ProjectItems", { owner: boardOwner, number: Number(number), query: "", after: null });
      const card = board.repositoryOwner.projectV2.items.nodes.find((node) => node.content?.number === issue && node.content?.repository?.nameWithOwner === repo);
      const status = card?.fieldValues.nodes.find((value) => value.field?.name === "Status")?.name ?? null;
      return { state: pull.state, head: pull.headRefOid, issueState: issues.repository[`i${issue}`].state, cardStatuses: status === null ? [] : [status] };
    },
  };
}

/** The flow's actions on the test project: the harness's `gh`, the user's login. The engine pushes the Worker's commit. */
function realActions({ repo, pr, comment }) {
  const gh = (args, input) => execFileSync("gh", args, { encoding: "utf8", input, env: { ...process.env, GH_CONFIG_DIR: ghConfigDir() }, stdio: ["pipe", "pipe", "pipe"], timeout: 60_000 });
  const view = (fields) => JSON.parse(gh(["pr", "view", String(pr), "--repo", repo, "--json", fields]));
  return {
    async prepare() {},
    // A review thread, so the Worker's fix answers it with a `Reply` block the engine posts: a file
    // comment on the PR's first file at `head` (no line to pick). Read from stdin: the entry's text is
    // never a command line's.
    comment: async (head) => {
      const [file] = view("files").files ?? [];
      if (!file?.path) {
        throw new Error(`PR #${pr} changes no file: a review comment needs one`);
      }
      return gh(["api", "--method", "POST", `repos/${repo}/pulls/${pr}/comments`, "-f", `commit_id=${head}`, "-f", `path=${file.path}`, "-f", "subject_type=file", "-F", "body=@-"], comment);
    },
    status: async (head) => gh(["api", `repos/${repo}/statuses/${head}`, "-f", "state=success", "-f", "context=acceptance"]),
    headOf: async () => view("headRefOid").headRefOid,
    mergedAt: async () => view("mergedAt").mergedAt ?? null,
    async workerPush() {},
    /**
     * The user resolves its own threads among those the engine answered (`threads`, GitHub's ids from
     * the proxy's record of the app's replies; each one's first comment author read, each resolve read
     * back resolved). On the test project the thread is the user's own: once the
     * engine's marked reply answers it, it waits on the user (`answered`), and G3 holds the merge
     * until the user resolves it. No reviewer can agree for the user, so the engine never resolves it.
     */
    async resolveOwnThreads(threads) {
      const resolved = [];
      for (const thread of threads) {
        const read = JSON.parse(gh(["api", "graphql", "-f", "query=query($id: ID!) { viewer { login } node(id: $id) { ... on PullRequestReviewThread { isResolved comments(first: 1) { nodes { author { login } } } } } }", "-f", `id=${thread}`]));
        const { viewer, node } = read.data;
        // Only the user's own open thread: another's waits on its opener, whose approval the engine resolves.
        if (node?.comments?.nodes?.[0]?.author?.login !== viewer.login || node.isResolved) {
          continue;
        }
        const done = JSON.parse(gh(["api", "graphql", "-f", "query=mutation($id: ID!) { resolveReviewThread(input: {threadId: $id}) { thread { isResolved } } }", "-f", `id=${thread}`]));
        if (done.data?.resolveReviewThread?.thread?.isResolved !== true) {
          throw new Error(`the user's own thread ${thread} did not resolve`);
        }
        resolved.push(thread);
      }
      return resolved;
    },
    async reads(issue) {
      const pull = view("state,headRefOid");
      const { state, projectItems } = JSON.parse(gh(["issue", "view", String(issue), "--repo", repo, "--json", "state,projectItems"]));
      return { state: pull.state, head: pull.headRefOid, issueState: state, cardStatuses: (projectItems ?? []).map((card) => card.status?.name ?? null) };
    },
  };
}

/**
 * Starts the batch of the entry's hand-picked `items` (a `list` source) with the entry's agents at
 * once, through `sendNewBatch`: the doc the engine stores must hold both, or its batch is closed at
 * once (the cost guard that replaces the caps).
 */
async function startBatch(config) {
  await sendNewBatch(listSource(config), { agentsAtOnce: config.agentsAtOnce });
}

/**
 * Ends the batch's work: the start card's No closes a batch that waits at its start card (the only
 * close until P3 Task 3's), and answers nothing after the Yes; the sweep of the Workers
 * ({@link stopWorkers}) stops what the Yes started.
 */
async function stopRun() {
  const batch = liveBatch();
  if (batch?.state === "open" && gateQuestions().length > 0) {
    await closeBatch();
  }
}

function historyOf(item) {
  return Object.values(item?.history ?? {});
}

/** One call of the local host's `claude`: the fake under the session's config, else the user's. */
function claudeCall(args) {
  const host = readStore().hosts.find((candidate) => candidate.name === LOCAL_HOST);
  const env = FAKE ? { ...process.env, CLAUDE_CONFIG_DIR: process.env.JARVIS_E2E_CLAUDE_CONFIG } : { ...process.env, DISABLE_AUTOUPDATER: "1" };
  return execFileSync(host.settings.claudePath ?? "claude", args, { cwd: REPO, env, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], timeout: 60_000 });
}

/** The rows of `claude agents --json --all`, or null when the list did not read. */
function agentRows() {
  try {
    const parsed = JSON.parse(claudeCall(["agents", "--json", "--all"]));
    return Array.isArray(parsed) ? parsed : (parsed.agents ?? []);
  } catch {
    return null;
  }
}

/**
 * Stops every Worker the stopped Run left, and waits until no row wants stopping for {@link SETTLE}, as
 * Stop aborts a `--bg` in flight, whose row can land later: the sweep keeps a real `claude`, so one left
 * here runs on with the real token. By `claude stop <id>`, after Stop: the HUD offers Skip only on a red
 * cell, and a Worker stopped under a live Run would be resumed once as a turn with no result. Which rows:
 * {@link rowsToStop}. A row that does not stop, or a list that does not read, is a problem of the try.
 */
async function stopWorkers(record, context) {
  const items = Object.values(readStore().hud.items ?? {});
  const planted = items.find((item) => item.repo === context.config.repo && item.pr?.number === context.config.pr);
  const wanted = { ids: items.map((item) => item.worker?.id).filter(Boolean), clones: context.clones, names: planted ? [`gh-${planted.n}`] : [] };
  const asked = new Set();
  const end = Date.now() + ROW_STOP_TIMEOUT;
  let emptySince = null;
  for (;;) {
    const rows = agentRows();
    const live = rows === null ? [] : rowsToStop(rows, wanted);
    for (const row of live.filter((candidate) => !asked.has(candidate.id))) {
      asked.add(row.id);
      try {
        claudeCall(["stop", row.id]);
      } catch (error) {
        record.notes.push(`claude stop ${row.id}: ${error.message}`);
      }
    }
    emptySince = rows !== null && live.length === 0 ? (emptySince ?? Date.now()) : null;
    if (emptySince !== null && Date.now() - emptySince >= SETTLE) {
      record.notes.push(`No Worker's row lives after ${SETTLE / 1_000} s (${asked.size} stopped here: ${[...asked].join(", ") || "none"})`);
      return;
    }
    if (Date.now() > end) {
      const why = rows === null ? "the agents list does not read" : `these rows live: ${live.map((row) => row.id).join(", ")}`;
      record.problems.push(`A Worker may still run, ${ROW_STOP_TIMEOUT / 60_000} min after Stop: ${why}`);
      return;
    }
    await new Promise((done) => setTimeout(done, Math.min(TICK, 5_000)));
  }
}

/** The `[id, item]` of the planted PR's Item in the store, or undefined. */
function plantedOf({ repo, pr }) {
  return Object.entries(readStore().hud.items ?? {}).find(([, item]) => item.repo === repo && item.pr?.number === pr);
}

/** Selects an Item's hex (a press only when it is not the selected one), so its cards show. */
async function select(id) {
  const hex = `[data-testid='hex-${id}']`;
  const pressed = () => browser.execute((sel) => document.querySelector(sel)?.getAttribute("aria-pressed") === "true", hex);
  await waitUntil(
    async () => {
      if (!(await pressed())) {
        await $(hex).click();
      }
      return pressed();
    },
    { message: `${id} selected` },
  );
}

/** The branch the worktree `cwd` is on, or undefined when it does not read. */
function currentBranch(cwd) {
  try {
    return execFileSync("git", ["-C", cwd, "branch", "--show-current"], { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }).trim() || undefined;
  } catch {
    return undefined;
  }
}

/**
 * One look at the Questions no earlier look took: past the gate a Worker's; before it the ask of the
 * planted repository alone (its trust, its reviewer) and the planted Item's rating `choice`s. Each is
 * recorded. MERGE? of the planted Item on `context.mergeHead` (H1's 12, set at its approval) is
 * answered "Merge now"; any other merge ask and every other Question stays open, never answered.
 */
async function pump(context) {
  const { config, record, handled } = context;
  const plantedNow = plantedOf(config)?.[0];
  const strays = plantedNow ? otherLiveWorkers(readStore().hud.items ?? {}, plantedNow) : [];
  if (strays.length > 0) {
    throw new Error(`a Worker started on ${strays.join(", ")}, not the planted PR's Item (started without the try's Start): the try ends here, and its stop stops them`);
  }
  for (const [id, question] of Object.entries(readStore().hud.questions ?? {})) {
    if (handled.has(id) || isGateEntry([id, question])) {
      continue;
    }
    // A press can take minutes: past the deadline the rest goes to the stop.
    if (Date.now() > context.deadline) {
      throw new Error(`the try's deadline passed, with ${id} still to answer`);
    }
    handled.add(id);
    const entry = { id, kind: question.kind, question: question.question, what: "left open" };
    record.questions.push(entry);
    const [plantedId] = plantedOf(config) ?? [];
    const planted = question.item !== undefined && question.item === plantedId;
    if (question.kind === "permission") {
      // Since user-flow P1 the engine makes every GitHub write: nothing a Worker asks for is Allowed.
      await select(question.item);
      const taken = await approve(id, "deny", { timeout: TAKEN_TIMEOUT });
      Object.assign(entry, { what: `pressed deny: ${question.command} on branch ${currentBranch(question.cwd) ?? "(not read)"} (note: ${taken.note ?? "none"})` });
    } else if (question.kind === "qa") {
      await select(question.item);
      await passQa(id, { timeout: TAKEN_TIMEOUT });
      entry.what = "every test passed";
    } else if (question.kind === "text" && planted && typeof question.recommended === "string" && question.recommended.trim() !== "") {
      await select(question.item);
      await answerText(id, question.recommended, { timeout: TAKEN_TIMEOUT });
      entry.what = `answered its recommendation: ${question.recommended}`;
    } else if (mergeRepoAsk(question, config.repo) === "setup") {
      record.setup = { id, found: foundRows(question), confirmed: false };
      await answer(id, LOOKS_RIGHT, { timeout: TAKEN_TIMEOUT });
      await waitUntil(() => readStore().hud.repos?.[config.repo]?.state === "confirmed", { timeout: TAKEN_TIMEOUT, message: `${config.repo} confirmed` });
      record.setup.confirmed = true;
      entry.what = `answered ${LOOKS_RIGHT}: ${config.repo} confirmed, found ${JSON.stringify(record.setup.found.map((row) => row.name))}`;
    } else if (mergeRepoAsk(question, config.repo) === "trust") {
      await answer(id, "Yes", { timeout: TAKEN_TIMEOUT });
      entry.what = "answered Yes";
    } else if (mergeRepoAsk(question, config.repo) === "reviewer") {
      await answer(id, question.options[0], { timeout: TAKEN_TIMEOUT });
      entry.what = `answered ${question.options[0]}`;
    } else if (question.kind === "choice" && planted && !id.startsWith(MERGE_ASK)) {
      const option = question.options.includes(question.recommended) ? question.recommended : question.options[0];
      await select(question.item);
      await answer(id, option, { timeout: TAKEN_TIMEOUT });
      entry.what = `answered ${option}`;
    } else if (id.startsWith(MERGE_ASK) && planted && context.mergeHead !== null && id.startsWith(`${MERGE_ASK}${plantedId}-${context.mergeHead}`) && question.options?.includes(MERGE_NOW)) {
      await select(question.item);
      await answer(id, MERGE_NOW, { timeout: TAKEN_TIMEOUT });
      entry.what = `answered ${MERGE_NOW} on H1`;
    } else if (id.startsWith(MERGE_ASK)) {
      entry.what = "a merge ask: left open, never answered";
    }
  }
}

/** The Run at its gate, every Question of the planted repository answered on the way; a start step that stopped the Run throws. */
async function gateOfRun(context) {
  const deadline = Date.now() + mergeTimeLeft(context.deadline, GATE_TIMEOUT);
  for (;;) {
    const doc = startDocs().at(-1);
    if (doc?.doneAt && doc.note !== null) {
      throw new Error(`the start step stopped the Run: ${doc.note}`);
    }
    await pump(context);
    if (settled(readStore().hud)) {
      return waitForGate();
    }
    if (Date.now() > deadline) {
      throw new Error(`the Run did not wait at its gate within ${GATE_TIMEOUT / 60_000} min`);
    }
    await browser.pause(TICK);
  }
}

/**
 * Why the Run must not go past its gate `gate`, or null, before anything is paid (Review Focus 4): its
 * plan names the PR, the PR's Item is on the board and rated (a fix Worker's prompt reads the rating),
 * and no Item has a live Worker.
 */
function gateRefusal(gate, { pr, repo }) {
  const { items } = readStore().hud;
  if (!(gate.rows ?? []).some((row) => row.follows === pr)) {
    return `the start card has no row that follows PR #${pr}`;
  }
  const planted = Object.values(items).find((item) => item.repo === repo && item.pr?.number === pr);
  if (!planted) {
    return `no Item of ${repo} is on PR #${pr}`;
  }
  if (!planted.rating) {
    return `PR #${pr}'s Item is not rated: Max ratings ran out on other cards, so its fix Worker could not start`;
  }
  const live = Object.entries(items).filter(([, item]) => ["working", "blocked"].includes(item.worker?.state));
  return live.length > 0 ? `Items have a live Worker before the Yes: ${live.map(([id]) => id).join(", ")}` : null;
}

/** Answers the gate Yes with every row but `keep` left out, as the card's Leave out switches do; throws when the answer does not say so. */
async function yesToOne(gate, keep) {
  const items = readStore().hud.questions[gate].items ?? [];
  if (!items.includes(keep)) {
    throw new Error(`the gate does not list ${keep}: its Yes would admit nothing of the try`);
  }
  const rows = items.filter((id) => id !== keep);
  // Since user-flow P4 (D4) a small and clear rating proposes Quick fix, which asks no QA card: Feature first.
  gate = await featureOnStartCard();
  const card = `[data-testid='question-${gate}']`;
  await waitAtRest(card);
  for (const id of rows) {
    const row = `${card} li[data-item='${id}'] [data-action='leave-out']`;
    await $(row).click();
    await waitUntil(() => browser.execute((sel) => document.querySelector(sel)?.getAttribute("aria-checked") === "true", row), { message: `${id}'s Leave out on` });
  }
  const taken = await pressStart(gate, "start", { timeout: TAKEN_TIMEOUT });
  const out = (taken.leftOut ?? []).toSorted();
  if (JSON.stringify(out) !== JSON.stringify(rows.toSorted())) {
    throw new Error(`the gate's Yes left out ${JSON.stringify(out)}, not every other row ${JSON.stringify(rows)}`);
  }
  return out;
}

/** The names of every Worker the Run started, from their start lines (`worker gh-17 started[ on :port]`). */
function workerNames() {
  const items = Object.values(readStore().hud.items ?? {});
  return [...new Set(items.flatMap((item) => historyOf(item).map((line) => /^worker (\S+) started\b/.exec(line)?.[1]).filter(Boolean)))];
}

function fenced(lines) {
  return lines.length > 0 ? ["```", ...lines, "```"] : ["- none"];
}

function bullets(lines) {
  return lines.length > 0 ? lines.map((line) => `- ${line}`) : ["- none"];
}

/** `target/acceptance/merge.md` of the try's `record`. */
function report(record) {
  return [
    "# The merge try",
    "",
    `**${record.problems.length === 0 ? "PASS" : `FAIL: ${record.problems.length} problem${record.problems.length === 1 ? "" : "s"}`}.**`,
    "",
    ...bullets(record.problems),
    "",
    `Mode: ${record.mode}. Scope: \`${JSON.stringify(record.scope)}\`. PR: ${record.repo}#${record.pr}. Item: ${record.item}. Run at ${record.startedAt}. Reached: ${record.step}.`,
    "",
    "## What the proxy forged (Ruling 3C-P1)",
    "",
    ...bullets(MERGE_FORGED),
    "",
    "## What stayed unchecked (Ruling 3C-P1)",
    "",
    ...bullets(MERGE_UNCHECKED),
    "",
    "## What bounds the Worker",
    "",
    MERGE_BOUNDS,
    "",
    "## The merge",
    "",
    `Setup card: ${record.setup ? `\`${record.setup.id}\` answered ${LOOKS_RIGHT}, ${record.setup.confirmed ? "confirmed" : "NOT confirmed"}; found rows ${JSON.stringify(record.setup.found)}` : "not asked (the fakes seed the repository confirmed)"}. Board row: ${record.board ?? "not set"}.`,
    "",
    `The engine's thread replies at the proxy (the app's own calls): \`${JSON.stringify(record.replies)}\`.`,
    "",
    `H0: \`${record.h0}\`. H1: \`${record.h1}\`. Left out at the gate: ${JSON.stringify(record.leftOut)}. Workers started: ${JSON.stringify(record.workers)} (ids ${JSON.stringify(record.workerIds)}).`,
    "",
    `GitHub read after the merge: \`${JSON.stringify(record.reads)}\`. The proxy answered itself: \`${JSON.stringify(record.proxy)}\`.`,
    "",
    ...(record.mutations ? ["The fake's applied mutations:", "", ...fenced(record.mutations.map((mutation) => JSON.stringify(mutation))), ""] : []),
    "## The Questions",
    "",
    ...bullets(record.questions.map(({ id, kind, question, what }) => `\`${id}\` (${kind}) ${question}: ${what}`)),
    "",
    "## The Item's history",
    "",
    ...fenced(record.history),
    "",
    "## The gate",
    "",
    ...fenced((record.gate ?? "").split("\n").filter(Boolean)),
    "",
    "## Paid calls",
    "",
    ...fenced(record.calls),
    "",
    ...(record.notes.length > 0 ? ["## Notes", "", ...bullets(record.notes), ""] : []),
  ].join("\n");
}

describe("the merge try: one PR from a comment over a Worker's fix round to the merge at the approved head", () => {
  before(() => {
    mkdirSync(OUT, { recursive: true });
    rmSync(REPORT, { force: true });
  });

  it("merges at the approved head only, moves the card and closes the issue, with one Worker", async function () {
    this.timeout(SPEC_TIMEOUT);
    const config = mergeEntry(ACCEPTANCE);
    const refusal = mergeRefusal(config);
    if (refusal) {
      throw new Error(`the merge try refuses to start: ${refusal}`);
    }
    const { repo, pr } = config;
    const actions = FAKE ? fakeActions(config) : realActions(config);
    const record = {
      mode: FAKE ? "the fake GitHub and the fake claude, at the reviewer proxy" : "the real GitHub and the user's claude, at the reviewer proxy",
      scope: config.scope,
      repo,
      pr,
      item: null,
      setup: null,
      board: null,
      replies: null,
      startedAt: new Date().toISOString(),
      step: "Settings",
      gate: null,
      h0: null,
      h1: null,
      leftOut: null,
      workers: [],
      workerIds: [],
      reads: null,
      proxy: null,
      questions: [],
      history: [],
      calls: [],
      notes: [],
      problems: [],
    };
    let itemId = null;
    let prepared = 0;
    const deadline = Date.now() + SPEC_TIMEOUT - STOP_ROOM;
    const context = { config, record, handled: new Set(), deadline, clones: [], mergeHead: null };
    /** Pumps the Questions until `check` holds, and fails at once on an Item the Run blocked, skipped or ended early (a merge before its step). */
    const until = async (check, message) => {
      const end = Date.now() + mergeTimeLeft(deadline, STEP_TIMEOUT);
      for (;;) {
        await pump(context);
        const item = readStore().hud.items[itemId];
        const value = await check(item);
        if (value) {
          return value;
        }
        if (["blocked", "skipped", "done"].includes(item?.class) || liveBatch()?.state === "closed") {
          throw new Error(`waiting for ${message}: the Item is ${item?.class}, next ${JSON.stringify(item?.next ?? null)}; the batch ${liveBatch()?.state}`);
        }
        if (Date.now() > end) {
          throw new Error(`timed out waiting for ${message}; the Item is ${item?.class}, next ${JSON.stringify(item?.next ?? null)}`);
        }
        await browser.pause(TICK);
      }
    };
    try {
      if (engineLogLines().some((line) => line.includes("github dev seams") && line.includes("write_guard=true"))) {
        throw new Error("the write guard is on: the entry was refused, and the scenario keeps the guard");
      }
      // Before anything is paid: the sweep at the end needs to know the planted clone.
      const { cloneRoots } = readStore().hosts.find((host) => host.name === LOCAL_HOST).settings;
      context.clones = clonesOf(cloneRoots, repo);
      if (context.clones.length === 0) {
        throw new Error(`no clone of ${repo} under the clone roots ${cloneRoots.join(", ")}: clone it or add its folder to cloneRoots`);
      }
      await actions.prepare();
      // `prepare`'s own writes at the fake are not the app's: the record and the checks read what came after.
      prepared = FAKE ? (await fakeRecorded()).mutations.length : 0;

      record.step = "the start";
      await startBatch(config);
      record.step = "the wait for the gate";
      const gate = await gateOfRun(context);
      const { draft } = readStore().hud.questions[gate];
      record.gate = draft;
      const refused = gateRefusal({ draft }, config);
      if (refused) {
        await stopRun();
        throw new Error(`the merge try stopped at its gate, before anything paid but the ratings: ${refused}`);
      }
      [itemId] = plantedOf(config);
      record.item = itemId;
      // A card moves only with the Setup's Board row (user-flow P1), which no setup read finds.
      if (!FAKE && config.boardWords) {
        record.step = "the Board row";
        const { id } = await writeRepoSetup(repo, { board: { words: config.boardWords, fields: [] } });
        record.board = `set by the repoSetup doc ${id}: ${JSON.stringify(config.boardWords)}`;
      }

      record.step = "the gate's Yes";
      record.h0 = await actions.headOf();
      const open = await waitForGate();
      record.leftOut = await yesToOne(open, itemId);

      record.step = "the status on H0 and the comment";
      await actions.status(record.h0);
      await actions.comment(record.h0);

      record.step = "the fix sent";
      await until((item) => historyOf(item).some((line) => line.startsWith("fix sent:")), "the Item's `fix sent:` line");
      await actions.workerPush();

      record.step = "the Worker's push";
      const ended = `fix round ended: PR #${pr}`;
      const pushed = await until(async (item) => {
        const head = await actions.headOf();
        if (head === record.h0 && historyOf(item).includes(ended)) {
          throw new Error("the fix round ended with no push: H0 stays unapproved, and nothing merges");
        }
        return head !== record.h0 && head;
      }, "the engine's push of the Worker's commit: a new head");
      // Only now: H0 approved and green is held by the live Worker alone.
      await actions.status(pushed);
      await proxyApprove(repo, pr, record.h0);

      record.step = "the fix round's end";
      await until((item) => historyOf(item).includes(ended), `"${ended}"`);
      record.h1 = await actions.headOf();
      if (record.h1 !== pushed) {
        await actions.status(record.h1);
      }

      record.step = "the re-request";
      const asked = `re-requested ${REVIEWER} @ ${record.h1.slice(0, 12)}`;
      await until(
        async (item) => {
          const lines = historyOf(item).filter((line) => line.startsWith(`re-requested ${REVIEWER} @ `));
          return lines.includes(asked) && item.pr?.head === record.h1 && item.pr?.gates?.[1] === "ok" && (await proxyRecorded()).requestReviews.length === lines.length;
        },
        `"${asked}", one proxy record per line, and a read at H1 with G2 ok`,
      );
      // G3 is now the one gate that holds the merge, and the merge step follows that read: a poll more, then the PR must be open.
      // The proxy counts each PrFacts read when its request arrives, before the engine has acted on the answer.
      // A second read starts only after the first pass ends: a rise of 2 means the pass of the read at H1 is over.
      const { facts } = await proxyRecorded();
      await until(async () => (await proxyRecorded()).facts >= facts + 2, "a poll after the read at H1, its pass over");
      if ((await actions.mergedAt()) !== null || (await proxyRecorded()).merges.length > 0) {
        throw new Error("the PR merged on an approval of H0 alone");
      }

      record.step = "the user resolves their own thread";
      const answered = [...new Set((await proxyRecorded()).replies.map((reply) => reply.threadId))];
      const resolved = await actions.resolveOwnThreads(answered);
      if (resolved.length > 0) {
        record.notes.push(`The user's own thread${resolved.length === 1 ? "" : "s"} ${resolved.join(", ")} resolved by the harness as the user: the engine's reply answers it, and only the user agrees to it`);
      }

      record.step = "the approval of H1";
      context.mergeHead = record.h1.slice(0, 12);
      await proxyApprove(repo, pr, record.h1);
      await until((item) => item.class === "done" && historyOf(item).includes("merged"), "the Item done with its `merged` line");

      record.step = "the reads";
      const movesCards = FAKE || Boolean(config.boardWords);
      const movedLine = (line) => line.startsWith("moved to ") || line.startsWith("could not move to ");
      if (movesCards) {
        await waitUntil(() => historyOf(readStore().hud.items[itemId]).some(movedLine), { timeout: mergeTimeLeft(deadline, STEP_TIMEOUT), interval: TICK, message: "the card's move line" });
      } else {
        record.notes.push("No boardWords in the entry: the Setup has no Board row, so no card move is checked (user-flow P1)");
      }
      const item = readStore().hud.items[itemId];
      const lines = historyOf(item);
      const doneWord = historyOf(item).find((line) => line.startsWith("moved to "))?.slice("moved to ".length);
      record.reads = await actions.reads(item.n);
      const wrong = [
        record.reads.state !== "MERGED" && `the PR reads ${record.reads.state}, not MERGED`,
        record.reads.head !== record.h1 && `the PR's head is ${record.reads.head}, not H1 ${record.h1}`,
        record.reads.issueState !== "CLOSED" && `the issue reads ${record.reads.issueState}, not CLOSED`,
        movesCards && doneWord === undefined && "the card did not move: see the Item's history",
        doneWord !== undefined && !record.reads.cardStatuses.includes(doneWord) && `the card reads ${JSON.stringify(record.reads.cardStatuses)}, not ${doneWord}`,
        !lines.some((line) => line.startsWith("pushed ") && line.endsWith(` at ${record.h1.slice(0, 12)}`)) && `no "pushed <branch> at ${record.h1.slice(0, 12)}" line: the engine did not push H1`,
        !lines.some((line) => line.startsWith("replied on ")) && `no "replied on <place>" line: the engine posted no reply on the thread`,
        !FAKE && record.setup === null && `${repo}'s setup card was not asked`,
        workerNames().length !== 1 && `the Run started ${JSON.stringify(workerNames())}, not one Worker`,
        !record.questions.some((question) => question.what === `answered ${MERGE_NOW} on H1`) && "MERGE? was not asked on H1, or not answered",
      ].filter(Boolean);
      const { merges, replies } = await proxyRecorded();
      if (merges.length !== 1 || merges[0].expectedHeadOid !== record.h1) {
        wrong.push(`the app asked to merge ${JSON.stringify(merges)}, not once at H1`);
      }
      record.replies = replies;
      if (replies.length === 0) {
        wrong.push("the app posted no AddPullRequestReviewThreadReply through the proxy: the thread got no reply of the engine's");
      }
      if (FAKE) {
        const mutations = (await fakeRecorded()).mutations.slice(prepared);
        record.mutations = mutations.map(({ operationName, variables }) => ({ operationName, variables }));
        const applied = mutations.filter((mutation) => mutation.operationName === "MergePullRequest");
        wrong.push(
          ...[
            (applied.length !== 1 || applied[0].variables.expectedHeadOid !== record.h1) && `the fake applied ${JSON.stringify(applied.map((merge) => merge.variables))}, not one merge at H1`,
            mutations.filter((mutation) => mutation.operationName === "AddPullRequestReviewThreadReply").length !== replies.length && "the fake applied another number of thread replies than the proxy forwarded",
            (await proxyRecorded()).requestReviews.length !== 1 && "the proxy did not answer exactly one RequestReviews",
            mutations.some((mutation) => mutation.operationName === "RequestReviews") && "the fake applied a RequestReviews: the proxy did not answer it",
            bgStarts(`gh-${item.n}`).length !== 1 && "the fake claude did not log exactly one --bg start",
          ].filter(Boolean),
        );
      }
      record.problems.push(...wrong);
      record.step = "the end";
    } catch (error) {
      record.problems.push(`At ${record.step}: ${error.message}`);
    } finally {
      await stopRun().catch((error) => record.problems.push(`Stop was not pressed: ${error.message}`));
      await stopWorkers(record, context);
      record.workers = workerNames();
      const items = Object.values(readStore().hud.items ?? {});
      record.workerIds = items.map((item) => item.worker?.id).filter(Boolean);
      record.history = historyOf(readStore().hud.items?.[itemId]);
      record.proxy = await proxyRecorded().catch((error) => `(not read: ${error.message})`);
      record.calls = engineLogLines().filter((line) => line.includes("a rating call ended") || line.includes("a QA author call ended"));
      writeFileSync(REPORT, report(record));
    }
    if (record.problems.length > 0) {
      throw new Error(`the merge try failed (${record.problems.length} problem${record.problems.length === 1 ? "" : "s"}): see ${REPORT}`);
    }
  });
});
