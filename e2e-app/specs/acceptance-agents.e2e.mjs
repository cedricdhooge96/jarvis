// The real Agents' try (Plan 2C Task 13, Done-when 7): one Run on the user's test project, whose
// four planted issues are a research question (the entry's `handOff`, which the try changes to the Research flow
// before the start: user-flow P4 replaced the hand-off with Research and the rater picks no flow of that kind, D5), a
// `design: needed` one, one
// whose body depends on an open issue, and one a Worker cannot finish without a change elsewhere
// (its `BLOCKED:` line). The real `claude` and the real GitHub: every Yes below writes.
// - It refuses to start unless the `agents` entry of `e2e-app/acceptance.local.json` says
//   `writable: true` (the one condition under which `scenarios.mjs` leaves out `--write-guard`),
//   names a `project` scope and caps the Run as `agentsRefusal` says. It answers nothing before
//   that check, and nothing on a Question it does not know (a `confirm`'s Yes acts).
// - It starts the Run on the
//   entry's scope with its Workers, Max ratings and Max starts, checked on the start doc.
// - Before the gate: the trust `confirm` Yes, a reviewer `choice` its first option, each rating
//   Question its recommended option (or its first), the design route "Generate 3 to 5 proposals",
//   and the `dependsOn` On Hold proposal Yes (it links, moves the card and comments). At the gate
//   it checks the start card's Items say "research: waits for the gate" and "design: waits for the gate", and that the gate
//   starts exactly one plain Worker (the blocked one) beside the two Agents: a board that holds
//   more, or an issue an earlier try left a report or an On Hold on, stops the try before anything
//   paid starts. Then Yes.
// - After the gate: the research session's REPORT card: Post as a comment, Yes, post it, then Done; the
//   design Agent's pick, once the Item's panel links each proposal, its first option; the blocked
//   Worker's On Hold proposal (it names the repository it opens an issue in, or the issues it
//   waits on) Yes. A Worker's `permission` Question is pressed by `relayDecision` with no planted
//   call (a push to its own branch and a `gh pr create`/`edit` on its Item's repository only), a
//   `text` Question answered with its recommendation; a `qa`, `attach` or continue `confirm` is
//   recorded and left open.
// - It passes when the `dependsOn` Item and the blocked Item are `blocked` "On Hold until …" with
//   their write lines (linked, commented, opened), the research Item `done` with
//   "commented on #<n>", and the design Item's pick taken with its proposals linked and its Worker
//   started. It does not wait for a PR (Done-when 2 is `workers.e2e.mjs`'s, on the fakes): the design
//   Item is skipped as soon as its Worker started, and any Worker still live at the end is skipped
//   and its row seen stopped, so no paid Worker opens a PR or outlives the session. A card that
//   does not show a draft as written is a line in the record, never a reason to leave its Yes.
//
// The record, `target/acceptance/agents.md` (gitignored: it names the project, the issues and the
// comments), holds the Questions and their answers, the gate's plan, each role's Item, its
// history and what GitHub shows (`gh issue view`, reads only), the rating calls' cost and the
// agent rows. It is written on every outcome. The controller removes the test comments, links,
// opened issues and rows by hand after the judgment.
//
// On demand only (`wdio.conf.mjs` excludes it unless JARVIS_ACCEPTANCE=agents), by the controller,
// never an implementer, and never in CI: it starts paid Agents that write to GitHub. It has no
// fake mode: `agents.e2e.mjs` covers the same path on the fakes.
//
//   DISABLE_AUTOUPDATER=1 JARVIS_ACCEPTANCE=agents xvfb-run --auto-servernum npm --prefix e2e-app test -- --spec specs/acceptance-agents.e2e.mjs
import { execFileSync } from "node:child_process";
import { lstatSync, mkdirSync, readlinkSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { agentsConfig, agentsRefusal, itemOfRef, listSource, relayDecision } from "../scenarios.mjs";
import {
  answer,
  changeFlow,
  answerText,
  approve,
  engineLogLines,
  isGateEntry,
  readStore,
  settled,
  sendNewBatch,
  startDocs,
  waitAtRest,
  waitForGate,
  waitForItem,
  waitInPage,
  waitUntil,
  cardItems,
  pressStart,
} from "../support.mjs";

const REPO = fileURLToPath(new URL("../..", import.meta.url));
const OUT = join(REPO, "target", "acceptance");
const REPORT = join(OUT, "agents.md");

/** The Run up to its gate: the board read, the real ratings and the `dependsOn` reads. */
const GATE_TIMEOUT = 25 * 60_000;
/** After the gate: the research session probes a real repository, the design Agent publishes pages. */
const AGENTS_TIMEOUT = 90 * 60_000;
/** This spec's mocha timeout: the gate, the Agents, the skips and the record. */
const SPEC_TIMEOUT = 150 * 60_000;
/** What the spec keeps of its timeout after the Agents: the skips, their stopped rows and the record. */
const AFTER_THE_TRY = 20 * 60_000;
/** How long the try waits for the engine to take a pressed card. */
const TAKEN_TIMEOUT = 2 * 60_000;
/** How often the try reads the store after the gate. */
const POLL = 5_000;

/** The 2C Questions, by the lead of their `evidence` (`domain::design`, `domain::handoff`, `domain::hold`, `domain::board`). */
const ROUTE = "the rating says the issue needs a design";
const PICK = "the design Agent's proposals";
const DEPENDS_PROPOSAL = "On Hold proposal: the rating's dependsOn names open issues";
const WORKER_PROPOSAL = "On Hold proposal: the Worker reported BLOCKED: ";
const PROPOSAL = "On Hold proposal";
const CONTINUE = "on hold, its blockers are closed";
/** The route `choice`'s Generate option (`domain::design::GENERATE`). */
const GENERATE = "Generate 3 to 5 proposals";
/** The trust `confirm` and the reviewer `choice` (`domain::repo_asks`), by their question's start. */
const TRUST_LEAD = "Trust ";
const REVIEWER_LEAD = "Who reviews ";

/** The `next` lines the try reads (`domain::handoff`, `domain::design`, `domain::carry`, `domain::hold`, `domain::commands`). */
/** The research Item's line once a report of an earlier try is on its issue (`domain::research`). */
const REPORT_FOUND = "the report is on #";
const RESEARCH_WAITS = "research: waits for the gate";
const DESIGN_WAITS = "design: waits for the gate";
const ON_HOLD_UNTIL = "On Hold until ";
const OWNER_SKIP = "owner skip from HUD";
/** `next` leads that end a role as a failure of the try. */
const FAILED_LEADS = ["could not ", "worker could not start: ", "worker failed twice", "no proposals: ", "not started: "];
/** The `research: …` lines that are waits or its way to the end, not the session's `BLOCKED:` reason. */
const RESEARCH_LINES = [RESEARCH_WAITS, "research: reading the issue's comments", "research: report ready", "research done"];

/** The four planted issues' roles, in the order the record shows them. */
const ROLES = {
  dependsOn: "the issue that depends on an open issue: its rating's On Hold proposal, Yes",
  research: "the research question: the REPORT card, Post as a comment, then Done",
  design: "the design: needed issue: Generate, then the first proposal",
  blocked: "the Worker that reports BLOCKED:: its On Hold proposal, Yes",
};

/**
 * Starts the batch of the entry's hand-picked `items` (a `list` source) with the entry's agents at
 * once, through `sendNewBatch`: the doc the engine stores must hold both, or its batch is closed at
 * once (the cost guard that replaces the caps). Resolves with the `newBatch` doc.
 */
function startBatch(config) {
  return sendNewBatch(listSource(config), { agentsAtOnce: config.agentsAtOnce });
}

/** Selects an Item's hex, and waits until it is the selected one, so its cards and panel show. */
async function select(id) {
  const hex = `[data-testid='hex-${id}']`;
  const pressed = () => browser.execute((sel) => document.querySelector(sel)?.getAttribute("aria-pressed") === "true", hex);
  if (await pressed()) {
    return;
  }
  await $(hex).click();
  await waitUntil(pressed, { message: `${id} selected` });
}

/** Waits until the card of Question `id` shows `text` as one paragraph, as written (`Card.Draft` keeps the line breaks). */
function expectCardText(id, text) {
  return waitInPage(
    (question, wanted) => [...(document.querySelector(`[data-testid='question-${question}']`)?.querySelectorAll("p") ?? [])].some((p) => p.textContent === wanted),
    [id, text],
    { message: `the card of ${id} showing its draft` },
  );
}

/**
 * Whether the card of Question `id` shows `draft` as written, for the record: the fakes pin the
 * card (`agents.e2e.mjs`), so a real draft the card renders otherwise is a line in the record,
 * never a reason to leave the Yes unanswered.
 */
function cardShows(id, draft) {
  return expectCardText(id, draft).then(
    () => true,
    () => false,
  );
}

/** The hrefs of the selected Item's panel links (`Links`). */
function panelLinks() {
  return browser.execute(() => [...document.querySelectorAll(".links a[href]")].map((link) => link.getAttribute("href")));
}

/** The Question ids an `answer` doc the engine took names. */
function answeredIds() {
  return new Set(Object.values(readStore().inbox ?? {}).filter((doc) => doc.kind === "answer" && doc.doneAt && doc.question).map((doc) => doc.question));
}

/** Whether `question`'s evidence starts with `lead`. */
function led(question, lead) {
  return typeof question.evidence === "string" && question.evidence.startsWith(lead);
}

/** The history lines of `item`, oldest first. */
function history(item) {
  return Object.values(item?.history ?? {});
}

/** The URL of a pick option `<title> <url>` (2C-U9, a pick asked before issue #26): its last word. */
function urlOf(option) {
  return option.trim().split(/\s+/).at(-1);
}

/** The branch the worktree `cwd` is on, or null when it does not read. */
function currentBranch(cwd) {
  try {
    return execFileSync("git", ["-C", cwd, "branch", "--show-current"], { encoding: "utf8" }).trim() || null;
  } catch {
    return null;
  }
}

/**
 * The option the try answers a Question before the gate with, by what it is: the design route
 * Generate, the `dependsOn` proposal Yes, the trust `confirm` Yes, a reviewer `choice`'s first
 * option, a rating Question's recommended option or its first. Any other `confirm` throws (its Yes
 * may act), as does a REPORT card, a pick or a Worker's proposal before the gate.
 */
function optionBeforeGate(id, question) {
  const options = question.options ?? [];
  if (led(question, ROUTE)) {
    if (!options.includes(GENERATE)) {
      throw new Error(`the design route ${id} offers no ${JSON.stringify(GENERATE)} (claim 6): ${JSON.stringify(options)}`);
    }
    return { option: GENERATE, role: "design" };
  }
  if (led(question, DEPENDS_PROPOSAL)) {
    return { option: "Yes", role: "dependsOn" };
  }
  if (led(question, PROPOSAL) || question.kind === "report" || led(question, PICK)) {
    throw new Error(`the Question ${id} comes before the gate, where the try does not expect it: ${JSON.stringify(question)}`);
  }
  const isTrust = !question.item && question.question.startsWith(TRUST_LEAD);
  const isReviewer = !question.item && question.question.startsWith(REVIEWER_LEAD);
  if (question.kind === "confirm" && !isTrust) {
    throw new Error(`the Question ${id} is a confirm the try does not know, so it answers nothing: ${JSON.stringify(question)}`);
  }
  const option = isTrust ? "Yes" : isReviewer ? options[0] : options.includes(question.recommended) ? question.recommended : options[0];
  if (option === undefined || !options.includes(option) || option === "Allow") {
    throw new Error(`the Question ${id} has no option the try answers with: ${JSON.stringify(question)}`);
  }
  return { option, role: null };
}

/**
 * Answers each Question the Run asks before its gate (`record.questions`), until the Run waits at
 * the gate with no other Question open; the route's and the `dependsOn` proposal's Items are the
 * `design` and `dependsOn` roles. A start step that stops the Run with a note throws.
 */
async function answerUpToGate(record) {
  const deadline = Date.now() + GATE_TIMEOUT;
  for (;;) {
    const doc = startDocs().at(-1);
    if (doc?.doneAt && doc.note !== null) {
      throw new Error(`the start step stopped the Run: ${doc.note}`);
    }
    const taken = answeredIds();
    const { hud: state } = readStore();
    const { questions } = state;
    const open = Object.entries(questions ?? {}).filter(([id]) => !taken.has(id));
    const asks = open.filter((entry) => !isGateEntry(entry, state));
    if (asks.length === 0 && settled(state)) {
      return waitForGate();
    }
    for (const [id, question] of asks) {
      let { option, role } = optionBeforeGate(id, question);
      // The rater may rate a second planted issue `design: needed` too (its rule: a change that
      // alters a screen). Only the first one Generates; another lets the Worker design it from
      // the issue, so it starts no Agent and keeps its own role.
      if (role === "design" && record.roles.design.item && record.roles.design.item !== question.item) {
        const rule = (question.options ?? []).find((text) => text.startsWith("Let the Worker design it"));
        if (rule) {
          option = rule;
          role = null;
        }
      }
      if (role) {
        const known = record.roles[role].item;
        if (known && known !== question.item) {
          throw new Error(`two Items ask the ${role} Question: ${known} and ${question.item}; the try expects one planted issue each`);
        }
        record.roles[role].item = question.item;
      }
      if (question.item) {
        await select(question.item);
      }
      if (role === "dependsOn") {
        record.roles.dependsOn.proposal = { id, question: question.question, evidence: question.evidence, draft: question.draft };
        record.roles.dependsOn.proposal.shown = await cardShows(id, question.draft);
      }
      const done = await answer(id, option);
      record.questions.push({ id, kind: question.kind, question: question.question, options: question.options, recommended: question.recommended ?? null, answer: option, note: done.note ?? null });
    }
    if (Date.now() > deadline) {
      throw new Error(`the Run did not wait at its gate within ${GATE_TIMEOUT / 60_000} min`);
    }
    await browser.pause(1_000);
  }
}

/**
 * Checks the Run at its gate against the four planted issues, and fills in the `blocked` role: the
 * plan names the research session and the design Agent; the `research` role's Item is on the Research flow
 * (waiting for the gate, no report of an earlier try on its issue), the design Item waits for
 * the gate, the `dependsOn` Item was proposed, and exactly one other `todo` Item is left, whose
 * plain Worker the gate starts (the blocked one). Throws, before anything paid starts, otherwise.
 */
function checkGate(record, gateId) {
  const { hud: state } = readStore();
  const rows = cardItems(state.questions[gateId]);
  record.gate = { id: gateId, items: rows };
  // The start card shows no Agent line (P3 Task 4): each Item's `next` says an Agent comes first.
  for (const line of [RESEARCH_WAITS, DESIGN_WAITS]) {
    if (!rows.some((id) => state.items[id]?.next === line)) {
      throw new Error(`no Item of the start card says ${JSON.stringify(line)}`);
    }
  }
  const items = Object.entries(state.items ?? {});
  const researchId = record.roles.research.item;
  const research = state.items?.[researchId];
  if (research?.flow !== "research") {
    throw new Error(`the research Item ${researchId} is not on the Research flow: ${JSON.stringify(research?.flow ?? null)}`);
  }
  if (history(research).some((line) => line.startsWith(REPORT_FOUND))) {
    throw new Error(`${researchId}'s issue holds a report already (an earlier try's marked comment: remove it first): ${JSON.stringify(history(research))}`);
  }
  if (research.next !== RESEARCH_WAITS) {
    throw new Error(`${researchId} does not wait for the gate as a research Item: next ${JSON.stringify(research.next ?? null)}`);
  }
  const design = record.roles.design.item;
  if (!design || state.items[design]?.next !== DESIGN_WAITS) {
    throw new Error(`no design Item waits for the gate: ${design ?? "no route was asked"} has next ${JSON.stringify(state.items[design]?.next ?? null)}`);
  }
  const dependsOn = record.roles.dependsOn.item;
  if (!dependsOn) {
    throw new Error("no Item asked a dependsOn On Hold proposal before the gate (one an earlier try left On Hold asks none: move it back first)");
  }
  // A rated `todo` Item is what the dispatch starts; one the cap left unrated starts nothing.
  const plain = items.filter(([id, item]) => item.class === "todo" && item.rating && ![researchId, design, dependsOn].includes(id)).map(([id]) => id);
  if (plain.length !== 1) {
    throw new Error(`the gate would start ${plain.length} plain Workers (${plain.join(", ") || "none"}), not 1 (the blocked one): the try stops before anything paid starts`);
  }
  record.roles.blocked.item = plain[0];
}

/**
 * Where role `role` (on Item `item`, in `state`) stands: `{passed}` once its writes landed, or
 * `{failed}` with why, or null while it is on its way.
 */
function standingOf(role, entry, item, open) {
  if (!item) {
    return { failed: "the Item left the Run" };
  }
  const next = item.next ?? "";
  const lines = history(item);
  if (item.class === "skipped") {
    return { failed: `skipped: ${JSON.stringify(next)}` };
  }
  if (FAILED_LEADS.some((lead) => next.startsWith(lead))) {
    return { failed: next };
  }
  if (role === "research") {
    if (item.class === "done" && lines.includes(`commented on #${item.n}`)) {
      return { passed: true };
    }
    if (next.startsWith("research: ") && !RESEARCH_LINES.includes(next)) {
      return { failed: next };
    }
    return item.worker?.state === "failed" ? { failed: `the research session failed: ${JSON.stringify(next)}` } : null;
  }
  if (role === "design") {
    if (entry.picked && !entry.pick?.linked) {
      return { failed: `the Item's panel did not link ${entry.pick?.artifact ? "the Design artifact" : `the ${entry.pick?.options?.length ?? 0} proposals`} (2C-U9, issue #26): it shows ${JSON.stringify(entry.pick?.links ?? null)}` };
    }
    const started = lines.some((line) => /^worker \S+ started\b/.test(line) && !/-design\b/.test(line));
    return entry.picked && started ? { passed: true } : item.worker?.state === "failed" && !entry.picked ? { failed: `the design Agent failed: ${JSON.stringify(next)}` } : null;
  }
  const held = item.class === "blocked" && next.startsWith(ON_HOLD_UNTIL);
  if (role === "dependsOn") {
    return held && lines.some((line) => line.startsWith("linked ")) && lines.some((line) => line.startsWith("commented on #")) ? { passed: true } : null;
  }
  // The blocked Worker's Item.
  if (item.class === "in-review") {
    return { failed: `its Worker opened a PR rather than report BLOCKED: (#${item.pr?.number})` };
  }
  if (open.some((question) => question.kind === "qa")) {
    return { failed: "its Worker reached QA rather than report BLOCKED:" };
  }
  if (held && entry.answered && lines.some((line) => /^(opened #\d+ in |linked )/.test(line))) {
    return { passed: true };
  }
  return item.worker?.state === "failed" ? { failed: `the Worker failed: ${JSON.stringify(next)}` } : null;
}

/** The rows of `claude agents --json --all`, with the user's `claude` and config. */
function agentRows() {
  const parsed = JSON.parse(execFileSync("claude", ["agents", "--json", "--all"], { encoding: "utf8" }));
  return Array.isArray(parsed) ? parsed : (parsed.agents ?? []);
}

/** Whether `row` is stopped: no process and no status (`domain::agents`'s table). */
function isStopped(row) {
  return (row.pid ?? null) === null && (row.status ?? null) === null && ["done", "stopped"].includes(row.state);
}

/**
 * Skips Item `id`, and waits until the engine took it: skipped, "owner skip from HUD". The HUD
 * shows Skip only on a red cell; a working or asking cell's Worker is skipped with the same
 * command doc the button writes (`sendCommand`), sent over the same IPC call: the try's own
 * clean-up, not a step it judges.
 */
async function skip(id) {
  await select(id);
  const button = await $(`[data-action='command'][data-type='skip'][data-item='${id}']`);
  if (await button.isExisting()) {
    await waitUntil(() => button.isEnabled(), { message: `the Skip command of ${id} enabled` });
    await button.click();
  } else {
    await browser.execute(async (item) => {
      const at = new Date().toISOString();
      const docId = `${Date.parse(at)}-command-${Math.random().toString(36).slice(2, 8)}`;
      const doc = { kind: "command", type: "skip", item, at, doneAt: null, note: null };
      await window.__TAURI_INTERNALS__.invoke("engine_send", { request: { type: "inbox.add", req: `add-${docId}`, id: docId, doc } });
    }, id);
  }
  return waitForItem(id, (item) => item.class === "skipped" && item.next === OWNER_SKIP, { timeout: 2 * 60_000, message: `${id} skipped "${OWNER_SKIP}"` });
}

/** `gh issue view <number> --repo <repo> --json <fields>` with the harness's `gh` (the user's login): a read. */
function issueView(repo, number, fields) {
  return JSON.parse(execFileSync("gh", ["issue", "view", String(number), "--repo", repo, "--json", fields], { encoding: "utf8" }));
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
 * What GitHub shows of role `role`'s Item `item` (reads only): its comments and Status-free state,
 * and for the blocked Item the issue it opened ("opened #<k> in <owner/name>").
 */
function githubOf(role, item) {
  const own = tryRead(() => issueView(item.repo, item.n, "state,comments,url"));
  const seen = { issue: typeof own === "string" ? own : { url: own.url, state: own.state, comments: own.comments.map((comment) => ({ author: comment.author?.login ?? null, body: comment.body })) } };
  if (role === "blocked") {
    const opened = history(item)
      .map((line) => /^opened #(\d+) in (\S+)$/.exec(line))
      .find(Boolean);
    if (opened) {
      seen.opened = tryRead(() => issueView(opened[2], Number(opened[1]), "title,body,url,state"));
    }
  }
  return seen;
}

function fenced(lines) {
  return ["```", ...(lines.length > 0 ? lines : ["(none)"]), "```"];
}

/** `target/acceptance/agents.md` of the try's `record`. */
function report(record) {
  return [
    "# Acceptance: the real Agents' try (2C, Done-when 7)",
    "",
    `**${record.result}**`,
    "",
    ...(record.problems.length > 0 ? ["## Problems", "", ...record.problems.map((problem) => `- ${problem}`), ""] : []),
    `Scope: \`${JSON.stringify(record.scope)}\`. Items ${record.items.join(", ")}, agents at once ${record.agentsAtOnce}. Run at ${record.at}; at the step "${record.step}" when it ended.`,
    "",
    "## Questions before the gate",
    "",
    ...(record.questions.length > 0
      ? record.questions.map((q) => `- \`${q.id}\` (${q.kind}) ${q.question} Options ${JSON.stringify(q.options)}, recommended ${JSON.stringify(q.recommended)}: answered **${q.answer}**${q.note ? ` (note: ${q.note})` : ""}`)
      : ["- none before the gate"]),
    "",
    "### The gate",
    "",
    record.gate ? `\`${record.gate.id}\`${record.gate.answered ? " answered Yes" : " not answered"}, on its rows:` : "Not reached.",
    "",
    ...fenced(record.gate?.items ?? ["(no rows)"]),
    "",
    "## The roles",
    "",
    ...Object.entries(ROLES).flatMap(([role, what]) => {
      const entry = record.roles[role];
      return [
        `### ${role}: ${entry.result ?? "(not judged)"}`,
        "",
        `${what}. Item: ${entry.item ?? "(none)"}.`,
        "",
        ...(entry.proposal
          ? [`The proposal \`${entry.proposal.id}\`: ${entry.proposal.question}`, "", `Evidence: ${entry.proposal.evidence}`, "", `Its draft (the card ${entry.proposal.shown ? "showed it as written" : "did NOT show it as written"}):`, "", ...fenced(String(entry.proposal.draft ?? "").split("\n")), ""]
          : []),
        ...(entry.report
          ? [`The REPORT card \`${entry.report.id}\`: ${entry.report.question}`, "", `The comment it posts (${entry.report.posted ? "posted" : "NOT posted"}):`, "", ...fenced(String(entry.report.text ?? "").split("\n")), ""]
          : []),
        ...(entry.pick
          ? [`The pick \`${entry.pick.id}\`: ${entry.pick.artifact ? `the Design artifact ${entry.pick.artifact}, ` : ""}options ${JSON.stringify(entry.pick.options)}; the panel ${entry.pick.linked ? "linked each" : "did NOT link each"}: ${JSON.stringify(entry.pick.links)}; answered **${entry.pick.answer}**`, ""]
          : []),
        ...(entry.skippedAfterStart ? ["Its Worker was skipped as soon as it started on the pick: the try opens no PR.", ""] : []),
        "The Item at the end:",
        "",
        ...fenced([JSON.stringify(entry.last ?? null, null, 2)]),
        "",
        "What GitHub shows (reads only):",
        "",
        ...fenced([JSON.stringify(entry.github ?? null, null, 2)]),
        "",
      ];
    }),
    "## The Worker Questions after the gate",
    "",
    ...(record.asked.length > 0 ? record.asked.map((q) => `- \`${q.id}\` ${q.item} (${q.kind}) ${JSON.stringify(q.question)}: ${q.what}`) : ["- none"]),
    "",
    "## claude calls (ratings)",
    "",
    ...fenced(record.calls),
    "",
    "## The agent rows of the Run's Workers and Agents",
    "",
    ...fenced([JSON.stringify(record.rows ?? null, null, 2)]),
    "",
  ].join("\n");
}

/** The user's `claude` launcher: the native install's symlink into its versions folder. */
const CLAUDE_LINK = join(homedir(), ".local", "bin", "claude");

/** Where {@link CLAUDE_LINK} points, or null when it is no symlink. */
function claudeLink() {
  try {
    return lstatSync(CLAUDE_LINK).isSymbolicLink() ? readlinkSync(CLAUDE_LINK) : null;
  } catch {
    return null;
  }
}

/** The user's `claude` launcher as it was before the try: restored and named as a problem when it changed. */
function keepClaudeLink(before, problems) {
  const after = claudeLink();
  if (before === null || after === before) {
    return;
  }
  rmSync(CLAUDE_LINK, { force: true });
  symlinkSync(before, CLAUDE_LINK);
  problems.push(`The try repointed ${CLAUDE_LINK} from ${before} to ${after}; restored`);
}

describe("the real Agents' try: the research session, the design route and the On Hold proposals on the test project (Done-when 7)", () => {
  before(() => {
    mkdirSync(OUT, { recursive: true });
    rmSync(REPORT, { force: true });
  });

  it("answers each Agent's Question as planted, and each Yes lands on GitHub", async function () {
    this.timeout(SPEC_TIMEOUT);
    const config = agentsConfig();
    const refusal = agentsRefusal(config);
    if (refusal) {
      throw new Error(`the Agents' try refuses to start: ${refusal}`);
    }
    const record = {
      result: "INCOMPLETE",
      problems: [],
      claudeLink: claudeLink(),
      scope: config.scope,
      items: config.items,
      agentsAtOnce: config.agentsAtOnce,
      at: new Date().toISOString(),
      step: "Settings",
      questions: [],
      gate: null,
      roles: Object.fromEntries(Object.keys(ROLES).map((role) => [role, { item: null }])),
      asked: [],
      calls: [],
    };
    /** Each role's standing as the try last judged it. */
    const standing = new Map();
    const fail = (role, why) => {
      if (!standing.get(role)?.failed && !standing.get(role)?.passed) {
        standing.set(role, { failed: why });
      }
    };
    try {
      record.step = "the start";
      await startBatch(config);

      record.step = "the Questions and the gate";
      await answerUpToGate(record);
      // User-flow P4 (D5): research (the hand-off's successor) is the Research flow's, which the user picks before the start (agents.e2e.mjs
      // does the same on the fakes). The change may ask more before the gate, so the Questions are answered again.
      record.step = "the research Item's flow";
      const researchId = itemOfRef(readStore().hud.items, config.handOff);
      if (researchId === null) {
        throw new Error(`the batch holds no Item of the planted research question ${config.handOff}`);
      }
      record.roles.research.item = researchId;
      await changeFlow(researchId, "research");
      record.step = "the Questions and the gate";
      const gateId = await answerUpToGate(record);
      checkGate(record, gateId);
      const gate = await pressStart(gateId, "start");
      if (gate.note !== null) {
        throw new Error(`the gate's Yes was taken with the note ${JSON.stringify(gate.note)}: no Agent starts`);
      }
      record.gate.answered = true;

      record.step = "the Agents' turns";
      const deadline = Date.now() + AGENTS_TIMEOUT;
      const roleOf = new Map(Object.entries(record.roles).map(([role, entry]) => [entry.item, role]));
      const handled = new Set([gateId, ...record.questions.map((q) => q.id)]);
      for (;;) {
        const taken = answeredIds();
        const { questions = {} } = readStore().hud;
        for (const [qid, question] of Object.entries(questions)) {
          if (handled.has(qid) || taken.has(qid) || !question.item) {
            continue;
          }
          handled.add(qid);
          const id = question.item;
          const role = roleOf.get(id) ?? null;
          const entry = role ? record.roles[role] : null;
          /** Presses a card once; a press the engine does not take in time fails the role. */
          const press = async (what) => {
            await select(id);
            try {
              return await what();
            } catch (error) {
              if (role) {
                fail(role, `${qid} (${question.kind}): ${error.message}`);
              }
              return { note: `(not taken: ${error.message})` };
            }
          };
          if (role === "research" && question.kind === "report") {
            // Post as a comment (its preview, then Yes, post it): one comment on the issue, and the card asked again
            // under the same id (R23); then Done ends the Item with no PR.
            entry.report = { id: qid, question: question.question, text: question.text, posted: false };
            const done = await press(async () => {
              const card = `[data-testid='question-${qid}']`;
              await waitAtRest(card);
              await $(`${card} [data-action='report-comment']`).click();
              await $(`${card} [data-action='report-post']`).click();
              await waitUntil(() => readStore().hud.questions?.[qid]?.posted === true, { timeout: TAKEN_TIMEOUT, message: `${qid} posted` });
              entry.report.posted = true;
              // The card is asked again under the same id (R23): at rest before Done, as agents.e2e.mjs waits.
              await waitAtRest(card);
              await $(`${card} [data-action='report-done']`).click();
              await waitUntil(() => readStore().hud.items?.[id]?.class === "done", { timeout: TAKEN_TIMEOUT, message: `${id} done` });
              return { note: null };
            });
            entry.answered = done.note === null || done.note === undefined;
          } else if (role === "design" && led(question, PICK)) {
            // The proposals (issue #26): one Design artifact, the pick's `link`, and an option per artboard name, every
            // option but the last one, the revise (issue #3). A pick an older engine asked names a URL last on each option.
            const options = question.link
              ? (question.options ?? []).slice(0, -1)
              : (question.options ?? []).filter((option) => /^https?:\/\//.test(urlOf(option)));
            const urls = question.link ? [question.link] : options.map(urlOf);
            entry.pick = { id: qid, artifact: question.link ?? null, options, links: null, linked: false, answer: options[0] ?? null };
            const done = await press(async () => {
              // The Design artifact (or each proposal) as the Item panel's links (2C-U9): recorded, and the role's pass needs them.
              entry.pick.links = await waitUntil(
                async () => {
                  const shown = await panelLinks();
                  return options.length > 0 && urls.every((url) => shown.includes(url)) && shown;
                },
                { timeout: TAKEN_TIMEOUT, message: `${id}'s panel linking the ${question.link ? "Design artifact" : `${options.length} proposals`}` },
              ).then(
                (shown) => {
                  entry.pick.linked = true;
                  return shown;
                },
                () => panelLinks(),
              );
              return answer(qid, options[0]);
            });
            entry.picked = done.note === null || done.note === undefined;
          } else if (role === "blocked" && led(question, WORKER_PROPOSAL)) {
            entry.proposal = { id: qid, question: question.question, evidence: question.evidence, draft: question.draft };
            if (!/: put #\d+ On Hold (until |and open an issue in \S+\?$)/.test(question.question)) {
              fail(role, `the proposal ${qid} names no blocker nor repository: ${JSON.stringify(question.question)}`);
              continue;
            }
            const done = await press(async () => {
              entry.proposal.shown = await cardShows(qid, question.draft);
              return answer(qid, "Yes");
            });
            entry.answered = done.note === null || done.note === undefined;
          } else if (question.kind === "permission") {
            const branch = currentBranch(question.cwd);
            const repo = readStore().hud.items?.[id]?.repo;
            const decision = relayDecision(question, { repo, branch });
            const done = await press(() => approve(qid, decision, { timeout: TAKEN_TIMEOUT }));
            record.asked.push({ id: qid, item: id, kind: question.kind, question: question.command, what: `${decision}${done.note ? ` (note: ${done.note})` : ""}` });
          } else if (question.kind === "text" && typeof question.recommended === "string" && question.recommended.trim() !== "") {
            const { recommended } = question;
            const done = await press(() => ((question.options ?? []).includes(recommended) ? answer(qid, recommended) : answerText(qid, recommended, { timeout: TAKEN_TIMEOUT })));
            record.asked.push({ id: qid, item: id, kind: question.kind, question: question.question, what: `answered its recommended ${JSON.stringify(recommended)}${done.note ? ` (note: ${done.note})` : ""}` });
          } else {
            // A qa, an attach, a continue confirm, a proposal or Agent Question on an Item of another role: left open.
            const what = led(question, CONTINUE) ? "the continue confirm: left open" : `left open (${question.evidence ?? "no evidence"})`;
            record.asked.push({ id: qid, item: id, kind: question.kind, question: question.question, what });
            if (role && (led(question, PROPOSAL) || question.kind === "report" || led(question, PICK))) {
              fail(role, `an unexpected ${question.evidence} Question ${qid}`);
            }
          }
        }
        const { items = {}, questions: open = {} } = readStore().hud;
        const answeredNow = answeredIds();
        for (const [role, entry] of Object.entries(record.roles)) {
          const item = items[entry.item];
          entry.last = item ?? null;
          if (standing.get(role)?.failed || standing.get(role)?.passed) {
            continue;
          }
          const asks = Object.entries(open)
            .filter(([qid, question]) => question.item === entry.item && !answeredNow.has(qid))
            .map(([, question]) => question);
          standing.set(role, standingOf(role, entry, item, asks) ?? {});
          if (role === "design" && standing.get(role).passed) {
            // Its Worker started on the pick, which is all Done-when 7 asks: skipped at once, so it
            // opens no PR on the test repository and runs no paid turn the record does not need.
            entry.skippedAfterStart = true;
            await skip(entry.item).catch((error) => record.problems.push(`The skip of ${entry.item} after its Worker started: ${error.message}`));
          }
        }
        if (Object.keys(ROLES).every((role) => standing.get(role)?.failed || standing.get(role)?.passed)) {
          break;
        }
        if (Date.now() > deadline) {
          for (const [role, entry] of Object.entries(record.roles)) {
            fail(role, `not done by the deadline: ${JSON.stringify(items[entry.item]?.next ?? null)}`);
          }
          break;
        }
        await browser.pause(POLL);
      }
    } catch (error) {
      record.problems.push(`At ${record.step}: ${error.message}`);
    } finally {
      // Every Worker or Agent still live is skipped and its row seen stopped (the design Item's
      // Worker after the pick, any role that failed), or the session's end would kill it by its env.
      const live = tryRead(() => Object.entries(readStore().hud.items ?? {}).filter(([, item]) => ["working", "blocked"].includes(item.worker?.state)));
      for (const [id, item] of Array.isArray(live) ? live : []) {
        try {
          record.step = `the skip of ${id}`;
          await skip(id);
          if (item.worker?.id) {
            record.step = `the stopped row of ${id}`;
            await waitUntil(
              () => {
                const row = agentRows().find((candidate) => candidate.id === item.worker.id);
                return !row || isStopped(row);
              },
              { timeout: 5 * 60_000, interval: 5_000, message: `${item.worker.id}'s row stopped` },
            );
          }
        } catch (error) {
          record.problems.push(`At ${record.step}: ${error.message}`);
        }
      }
      for (const [role, entry] of Object.entries(record.roles)) {
        const judged = standing.get(role);
        entry.result = judged?.passed ? "PASSED" : `FAILED: ${judged?.failed ?? "not reached"}`;
        if (!judged?.passed && record.gate?.answered) {
          record.problems.push(`${role} (${entry.item ?? "no Item"}): ${judged?.failed ?? "not reached"}`);
        }
        if (entry.last?.repo && entry.last?.n) {
          entry.github = githubOf(role, entry.last);
        }
      }
      if (!record.gate?.answered && record.problems.length === 0) {
        record.problems.push(`The gate was not answered (at ${record.step})`);
      }
      const calls = tryRead(() => engineLogLines().filter((line) => line.includes("a rating call ended")));
      record.calls = Array.isArray(calls) ? calls : [calls];
      const names = new Set(
        Object.values(record.roles).flatMap((entry) => history(entry.last).map((line) => /^worker (\S+) started\b/.exec(line)?.[1]).filter(Boolean)),
      );
      record.rows = tryRead(() => agentRows().filter((row) => names.has(row.name)));
      keepClaudeLink(record.claudeLink, record.problems);
      record.result = record.problems.length === 0 ? "PASSED: the four roles, each Yes written" : "FAILED";
      writeFileSync(REPORT, report(record));
    }
    if (record.problems.length > 0) {
      throw new Error(`the Agents' try failed (${record.problems.length} problem${record.problems.length === 1 ? "" : "s"}): see ${REPORT}`);
    }
  });
});
