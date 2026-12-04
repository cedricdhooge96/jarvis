/**
 * Settings' Setup tab (user-flow spec §5.3, §7, §10 rule 1; boards 3.11, 3.12 and P1-T-B, Decision D2): a
 * repository's Setup as Settings' settings, one per Setup row, keyed `setup:<owner/name>:<row>`. Each shows the
 * value that holds and where it comes from (DEFAULT, FOUND, PROPOSED or SET HERE); a change waits for Apply, which
 * sends one `repoSetup` doc per repository: its whole layer, the rows set here now with the staged ones over them.
 * Reset (a staged null) takes a row out of the layer, back one layer; an emptied optional row is cleared (none,
 * SET HERE, Ruling R6). A command row refuses what the engine's `Command::parse` refuses, in its words, before
 * Apply. A remote tab sees the command rows read only (Rulings R5, R16), and since user-flow P2 Task 13 the permission
 * mode and the allow list too (Rulings R2, spec §10 rule 7). The mode and the list are edited on the Permissions page
 * (`pageOfSetupRow`, `PermissionsTab`); their wire rules are here (`allowListWire`). The step-shaped rows (merge, merge
 * ask, plan, your instructions, cherry-pick, design, hand-off and the Review step) moved into the flows in user-flow
 * P4: the Flows tab (Task 13) edits them. The Review step's value keeps its wire rule here (`reviewWire`) for
 * `ReviewRows`, which the Flows tab takes back.
 *
 * A staged Setup value is the JSON text of what the row's editor holds, as typed: the draft stages and drops it by
 * that exact text, so a space or a comma typed after a value stays in its field; a step settles, and Undo compares,
 * by the wire form (`sameSetupValue`: a command's words joined by one space). Pure: no React, no transport.
 */
import linesJson from "../../../../fixtures/hud-lines.json" with { type: "json" };
import setupDefaults from "../../../../fixtures/repo-setup.json";
import type { AllowEntry } from "../../protocol/generated/AllowEntry";
import type { AllowMatch } from "../../protocol/generated/AllowMatch";
import type { AllowSource } from "../../protocol/generated/AllowSource";
import type { InboxDoc } from "../../protocol/generated/InboxDoc";
import type { RepoSetup } from "../../protocol/generated/RepoSetup";
import type { ResolvedSetup } from "../../protocol/generated/ResolvedSetup";
import type { SetupRow } from "../../protocol/generated/SetupRow";
import type { SetupSource } from "../../protocol/generated/SetupSource";
import { inboxDoc } from "../inboxDocs";
import { ALLOW_EMPTY, namesARunner, textRefusal } from "../allowList";
import { chipWords, setupRowWords, START_TIMEOUT, type SetupChip } from "../setupCard";
import { repoView } from "../setups";
import { mayChangeWhatRuns } from "../role";
import { setupChangesOf } from "../remoteChanges";
import type { Setting, SettingKey, SettingValue } from "./settings";
import type { SettingsView } from "./view";

/**
 * The Setup rows in the tab's order: board P1-T-B's drawn rows, then its further rows, then the permission mode and
 * the allow list (the Permissions tab), shown since user-flow P2 Task 13, then the Tie (the Machines tab, user-flow P5
 * Task 9): every row an Apply writes back, so the Tie is never reset to All by the Apply of another row (P5-R5).
 */
export const SETUP_ROWS = ["install", "checks", "devServer", "reviewers", "parts", "filesToCopy", "prTemplate", "prTitlePattern", "prTextChecks", "prFooter", "branchPattern", "qaReady", "serverEnv", "qaPort", "previewServer", "board", "permissionMode", "allowList", "machines"] as const satisfies readonly SetupRow[];

/** Each row's caption, in the board's words. */
export const SETUP_LABELS: Readonly<Record<SetupRow, string>> = {
  install: "Install",
  checks: "Checks",
  devServer: "Dev server",
  reviewers: "Reviewers",
  parts: "Parts",
  filesToCopy: "Files to copy",
  prTemplate: "PR template",
  prTitlePattern: "PR title pattern",
  prTextChecks: "Checks on PR text",
  prFooter: "PR footer",
  branchPattern: "Branch name pattern",
  qaReady: "QA readiness check",
  serverEnv: "Server environment values",
  qaPort: "QA needs a fixed port",
  previewServer: "Production preview",
  board: "Board words",
  permissionMode: "Mode",
  allowList: "Allowed commands",
  machines: "Machines",
};

/**
 * Each row's help (issue #6): what it does, when Jarvis uses it, and an example, in at most three sentences, as the
 * engine does it (`repo_setup`, `checks`, `worker`, `allow_list`, `dispatch`). Its row opens it (`SettingRow`'s
 * `help`), and Search finds the row by its words.
 */
export const SETUP_HELP: Readonly<Record<SetupRow, string>> = {
  install: "The command that installs the dependencies in the Worker's worktree. The Checks step runs it first, before the checks, and only when a check is set. Example: pnpm install --frozen-lockfile.",
  checks:
    "The commands that must pass on the Worker's change before Jarvis opens its PR; a failing one goes back to the same session as a fix round. Each is one line run in the Worker's worktree with no shell, so no &&, | or quotes. Example: pnpm lint.",
  devServer:
    "The command that starts the repository's dev server for manual QA, the port it listens on, and how long Jarvis waits for that port: 30 s unless you set 5 to 600, then it stops the server and holds the work with its last lines of output. Once the checks pass, the Worker serves its change on a port of its own, one of the 16 from 10 above this one. Example: pnpm dev on port 3000, or mvn quarkus:dev on port 8080 with 120 s.",
  reviewers: "Who Jarvis asks to review each PR it opens: the owners in the repository's CODEOWNERS file, a list of logins, or nobody. Jarvis never asks you. Example: a list with alice, bob.",
  parts:
    "A folder of a monorepo with checks of its own. The Checks step runs a part's checks only when a change touches a file in that folder; the whole repository's checks always run. Example: packages/web with pnpm --filter web test.",
  filesToCopy:
    "Files your clone has that git ignores, which a new worktree lacks: the Worker copies them from your clone into its worktree first. Jarvis does not count them as changes. Example: .env.local.",
  prTemplate: "The file in the worktree whose shape the Worker's PR text follows. With none, the PR says what changed, why, and how it was tested. Example: .github/PULL_REQUEST_TEMPLATE.md.",
  prTitlePattern:
    "A regular expression the PR title must match before Jarvis opens the PR. A title that does not match goes back to the Worker once for a new one. Example: ^(feat|fix|chore)(\\(.+\\))?: .+$.",
  prTextChecks:
    "The CI checks about the PR's title or body, by name. When one fails, the Worker writes its PR text again and Jarvis edits the PR: no code change and no fix round. Example: pr-title-lint.",
  prFooter:
    "The last line of every PR body Jarvis opens, in place of the PR template's footer (with none, the template's footer stays). A PR text without it goes back to the Worker once, and the line goes last either way. Example: Signed by the team.",
  branchPattern:
    "The name of each Item's branch, which the Worker commits on and the PR opens from: {type} is feat, fix or chore by the flow, {issue} the issue's number, {slug} a short form of its title. With none the branch is worktree-gh-<issue>. Example: {type}/{issue}-{slug}.",
  qaReady:
    "A request that must work before the QA card says the server is ready: a path of the QA address, the status it answers and, optionally, a saved session file (a Playwright storage state in the worktree) and the step that makes a new one. Jarvis sends it when the card opens and each time you open the card. Example: /api/me answers 200 with .auth/admin.json.",
  serverEnv:
    "Environment values each Worker's dev server runs with, one NAME=value per line; {port} is that server's port. They win over a copied .env file, so an auth base URL names the Worker's own address, and the QA author reads them too. Example: BASE_URL=http://localhost:{port}.",
  qaPort:
    "A port the QA always serves on, for a sign-in whose identity service allows one local address only. Jarvis then serves one Item at a time on it: the others wait at QA until the Item before them ends its QA. Example: 3000, with the dev server on another port.",
  previewServer:
    "The commands that build and serve a production build, for a QA plan that needs behaviour only a production build has, such as a rate limit or a cache. The QA author chooses it per plan; the Worker then builds its commit and serves it on the QA port. Example: build pnpm build, start pnpm start.",
  board:
    "The Status words Jarvis moves an Item's project card to (in progress at the claim, in review once its PR is open, on hold, done) and the project fields the rating reads, such as Size. With no board Jarvis moves no card. Example: In Progress, In Review, On Hold, Done.",
  permissionMode:
    "How an agent's commands get through, at every start and resume. Safe auto lets the agent tool's own safety check pass safe commands; Ask for every command lets file edits through and sends any command not on the list to you as a PERMISSION card. Example: Ask for a repository that deploys from scripts.",
  allowList:
    "Commands an agent of this repository runs without a PERMISSION card: an exact command, or a prefix that lets every command starting with its words run. A proposed command grants nothing until you tick it. Example: pnpm test.",
  machines:
    "The machines this repository's agents run on: all ticked machines in the Machines list's order, or an order of your own. A start goes to the first of them that is up, holds the clone and has a free place; one in your order without the clone gets one. Example: this machine first, then an SSH machine.",
};

/** More words Search finds a row by. */
const KEYWORDS: Readonly<Record<SetupRow, readonly string[]>> = {
  install: ["setup", "install", "command", "lockfile"],
  checks: ["setup", "checks", "tests", "lint", "command"],
  devServer: ["setup", "dev server", "port", "qa", "command"],
  reviewers: ["setup", "reviewers", "codeowners", "logins"],
  parts: ["setup", "parts", "monorepo", "workspace", "packages"],
  filesToCopy: ["setup", "files", "copy", "env", "worktree"],
  prTemplate: ["setup", "pr", "template"],
  prTitlePattern: ["setup", "pr", "title", "pattern", "conventional", "regex"],
  prTextChecks: ["setup", "pr", "title", "body", "checks", "lint"],
  prFooter: ["setup", "pr", "footer", "attribution", "last line"],
  branchPattern: ["setup", "branch", "name", "pattern", "head"],
  qaReady: ["setup", "qa", "ready", "readiness", "session", "sign in", "health"],
  serverEnv: ["setup", "environment", "env", "variables", "port", "base url", "sign in", "auth"],
  qaPort: ["setup", "qa", "port", "fixed", "sign in", "auth", "callback"],
  previewServer: ["setup", "qa", "production", "preview", "build", "start", "rate limit"],
  board: ["setup", "board", "status", "words", "fields"],
  permissionMode: ["permissions", "mode", "safe auto", "ask"],
  allowList: ["permissions", "allow", "always", "commands"],
  machines: ["machines", "tie", "order"],
};

/**
 * The rows that name what Jarvis runs on the machine (Rulings R5, R16) or lets run without a card (Ruling R2: the
 * permission mode and the allow list, spec §10 rule 7): only the desktop changes them. The engine's `MACHINE_ROWS`.
 */
export const COMMAND_ROWS: ReadonlySet<SetupRow> = new Set(["install", "checks", "parts", "devServer", "qaReady", "serverEnv", "qaPort", "previewServer", "filesToCopy", "permissionMode", "allowList"]);

/**
 * The rows only the desktop changes (the engine's `MACHINE_ROWS`): the command rows, and the Tie (user-flow P5, D10:
 * a machine's name means something only on the desktop). A remote tab reads them only.
 */
export const DESKTOP_ROWS: ReadonlySet<SetupRow> = new Set([...COMMAND_ROWS, "machines"]);

/**
 * Why an order with no machine is no Tie (P5-C12): the engine's words, shared through `fixtures/hud-lines.json`, which
 * the engine's test pins (final review Minor 7). Apply waits until one is picked, or All.
 */
export const EMPTY_ORDER = linesJson.emptyOrder;

/** The engine's words for a remote doc that changes the Tie (`TIE_AT_THE_DESKTOP`), shared the same way. */
export const TIE_AT_THE_DESKTOP = linesJson.tieAtTheDesktop;

/** The rows whose value may be none (`SetupRow::may_be_cleared`): an emptied one is cleared. */
export const CLEARABLE_ROWS: ReadonlySet<SetupRow> = new Set(["install", "devServer", "prTemplate", "prTitlePattern", "prFooter", "branchPattern", "qaReady", "qaPort", "previewServer", "board"]);

/** None, staged: the row cleared at this layer (in the doc's `cleared`). */
export const NONE = "null";

/** The engine's words for a remote doc that changes a command row (`COMMANDS_AT_THE_DESKTOP`). */
export const COMMANDS_AT_THE_DESKTOP = "changing the commands Jarvis runs is done at the desktop";

/** The built-in Setup, each row's value (`fixtures/repo-setup.json`, the engine's too). */
const DEFAULTS = setupDefaults.defaults as { [Row in SetupRow]: ResolvedSetup[Row]["value"] };

const SETUP_PREFIX = "setup:";

/** The key of `repo`'s Setup row `row`. */
export function setupKey(repo: string, row: SetupRow): SettingKey {
  return `${SETUP_PREFIX}${repo}:${row}`;
}

/** The repository and row a `setup:<owner/name>:<row>` key names, split at its last colon; null for another key. */
export function setupKeyOf(key: SettingKey): { repo: string; row: SetupRow } | null {
  const at = key.lastIndexOf(":");
  if (!key.startsWith(SETUP_PREFIX) || at <= SETUP_PREFIX.length) {
    return null;
  }
  const row = SETUP_ROWS.find((each) => each === key.slice(at + 1));
  return row === undefined ? null : { repo: key.slice(SETUP_PREFIX.length, at), row };
}

/** The signs a command refuses: each means something only to a shell (`SHELL_SIGNS`). */
const SHELL_SIGNS = [";", "&", "|", "<", ">", "`", "$", "(", ")", "\n"];

/** Why `text` is no command, in the engine's words (`CommandError`), or null: the engine's `Command::parse`. */
export function commandRefusal(text: string): string | null {
  if (/[\n\r]/.test(text)) {
    return "a command is one line";
  }
  if (/["']/.test(text)) {
    return "quotes are not supported";
  }
  // Issue #11: a Mac's smart dashes and quotes (`LONG_DASHES`, `CURLY_QUOTES`), which the program would get as they are.
  if (/[—–]/.test(text)) {
    return "a long dash: use two hyphens (--)";
  }
  if (/[‘’“”]/.test(text)) {
    return "a curly quote: use a straight one";
  }
  const sign = [...text].find((each) => SHELL_SIGNS.includes(each));
  if (sign !== undefined) {
    return `\`${sign}\` is a shell sign, and the command runs with no shell`;
  }
  return text.trim() === "" ? "it is empty" : null;
}

/** A command's text as the engine keeps it: its words joined by one space. */
export function commandText(text: string): string {
  return text.split(/\s+/).filter((word) => word !== "").join(" ");
}

/** A row's wire value, or why the editor's value is none. */
type Wire = { ok: true; value: unknown } | { ok: false; why: string };

const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === "object" && value !== null && !Array.isArray(value);
const isText = (value: unknown): value is string => typeof value === "string";
const ok = (value: unknown): Wire => ({ ok: true, value });

/**
 * Whether an editor's value is none: null, a blank text, or a record whose texts are all blank and whose lists are
 * all empty (a dev server, a board, a cherry-pick rule with nothing typed). An emptied optional row is cleared.
 */
function blank(value: unknown): boolean {
  if (value === null || value === undefined) {
    return true;
  }
  if (isText(value)) {
    return value.trim() === "";
  }
  if (Array.isArray(value)) {
    return value.every(blank);
  }
  return isRecord(value) && Object.values(value).every((each) => typeof each !== "boolean" && typeof each !== "number" && blank(each));
}
const no = (why: string): Wire => ({ ok: false, why });

/** One command, numbered when it is one of a list ("check 2: …"). */
function commandWire(text: unknown, what: string): Wire {
  if (!isText(text)) {
    return no(`${what} is not a command`);
  }
  const why = commandRefusal(text);
  return why === null ? ok(commandText(text)) : no(`${what}: ${why}`);
}

/** A text an editor holds a list in, one item a line or between commas: its items, none blank. */
export function listOf(text: string, by: "lines" | "commas"): string[] {
  return text
    .split(by === "lines" ? /\n/ : /[,\n]/)
    .map((each) => each.trim())
    .filter((each) => each !== "");
}

/** A list of commands, each by its place; a text holds one a line (a part's checks). */
function commandsWire(given: unknown, one: string): Wire {
  const list = isText(given) ? listOf(given, "lines") : given;
  if (!Array.isArray(list)) {
    return no(`the ${one}s are not a list`);
  }
  const value: string[] = [];
  for (const [at, text] of list.entries()) {
    const wire = commandWire(text, `${one} ${at + 1}`);
    if (!wire.ok) {
      return wire;
    }
    value.push(wire.value as string);
  }
  return ok(value);
}

/** A port: a whole number from 1 to 65535, typed or a number. */
function portOf(value: unknown): number | null {
  const text = typeof value === "number" ? String(value) : isText(value) ? value.trim() : "";
  const port = /^\d+$/.test(text) ? Number(text) : Number.NaN;
  return port >= 1 && port <= 65_535 ? port : null;
}

/** The ports a dev server's Workers take above its first (`WORKER_PORTS`, 16 in all). */
const WORKER_PORTS = 16;

/** A start timeout typed in ("120", "120 s") or sent (120): its seconds; none (blank) is the default; null: refused. */
function startTimeoutOf(value: unknown): number | null {
  if (blank(value)) {
    return START_TIMEOUT.default;
  }
  const text = typeof value === "number" ? String(value) : isText(value) ? value.trim() : "";
  const secs = /^(\d+)\s*s?$/.exec(text)?.[1];
  const timeout = secs === undefined ? Number.NaN : Number(secs);
  return timeout >= START_TIMEOUT.min && timeout <= START_TIMEOUT.max ? timeout : null;
}

/**
 * A dev server: its command and port; its first Worker port kept, else the port plus 10 (Ruling R10), and all 16
 * Worker ports below 65536; its start timeout, 30 s when none is typed (issue #9).
 */
function devServerWire(value: unknown, what = "the dev server"): Wire {
  if (blank(value)) {
    return ok(null);
  }
  if (!isRecord(value)) {
    return no(`${what} is not a dev server`);
  }
  const command = commandWire(value["command"], `${what}'s command`);
  if (!command.ok) {
    return command;
  }
  const port = portOf(value["port"]);
  if (port === null) {
    return no(`${what}'s port is a whole number from 1 to 65535`);
  }
  const workerPorts = portOf(value["workerPorts"]) ?? port + 10;
  if (workerPorts + WORKER_PORTS - 1 > 65_535) {
    return no(`${what}'s Worker ports go past 65535: choose a lower port`);
  }
  const startTimeoutSecs = startTimeoutOf(value["startTimeoutSecs"]);
  if (startTimeoutSecs === null) {
    return no(`${what}'s start timeout is a whole number of seconds from ${START_TIMEOUT.min} to ${START_TIMEOUT.max}`);
  }
  return ok({ command: command.value, port, workerPorts, startTimeoutSecs });
}

/** A text that must not be blank, trimmed. */
function wordOf(value: unknown, what: string): Wire {
  return isText(value) && value.trim() !== "" ? ok(value.trim()) : no(`${what} is empty`);
}

/** A list of texts, none blank, each trimmed. */
function wordsOf(value: unknown, what: string): Wire {
  if (!Array.isArray(value)) {
    return no(`the ${what}s are not a list`);
  }
  const words: string[] = [];
  for (const [at, each] of value.entries()) {
    const wire = wordOf(each, `${what} ${at + 1}`);
    if (!wire.ok) {
      return wire;
    }
    words.push(wire.value as string);
  }
  return ok(words);
}

/** One of a closed set of words. */
const oneOf = (value: unknown, words: readonly string[], what: string): Wire => (isText(value) && words.includes(value) ? ok(value) : no(`not a value of ${what}`));

/** A text row (a path): none when blank. */
const textWire = (value: unknown): Wire => (blank(value) ? ok(null) : isText(value) ? ok(value) : no("not a text"));

function partsWire(value: unknown): Wire {
  if (!Array.isArray(value)) {
    return no("the parts are not a list");
  }
  const parts: unknown[] = [];
  for (const [at, part] of value.entries()) {
    const what = `part ${at + 1}`;
    if (!isRecord(part)) {
      return no(`${what} is not a part`);
    }
    const path = wordOf(part["path"], `${what}'s folder`);
    if (!path.ok) {
      return path;
    }
    if (/\s/.test(path.value as string)) {
      return no(`${what}'s folder holds a space`);
    }
    const checks = commandsWire(part["checks"] ?? [], `${what}'s check`);
    if (!checks.ok) {
      return checks;
    }
    const server = devServerWire(part["devServer"] ?? null, what);
    if (!server.ok) {
      return server;
    }
    parts.push({ path: path.value, checks: checks.value, devServer: server.value });
  }
  return ok(parts);
}

function reviewersWire(value: unknown): Wire {
  if (!isRecord(value)) {
    return no("not reviewers");
  }
  switch (value["kind"]) {
    case "codeowners":
    case "none":
      return ok({ kind: value["kind"] });
    case "logins": {
      const given = value["logins"] ?? [];
      const logins = wordsOf(isText(given) ? listOf(given, "commas") : given, "login");
      if (!logins.ok) {
        return logins;
      }
      return (logins.value as string[]).length === 0 ? no("name at least one login") : ok({ kind: "logins", logins: logins.value });
    }
    default:
      return no("not reviewers");
  }
}

/** The four Status words, in the editor's order, with the engine's names. */
export const STATUS_WORDS = [
  { key: "progress", label: "In progress" },
  { key: "review", label: "In review" },
  { key: "done", label: "Done" },
  { key: "hold", label: "On hold" },
] as const;

/** The board: all four Status words (the editor sends all four, Ruling R20) and the fields, none blank. */
function boardWire(value: unknown): Wire {
  if (blank(value)) {
    return ok(null);
  }
  const words = isRecord(value) && isRecord(value["words"]) ? value["words"] : null;
  if (words === null || !isRecord(value)) {
    return no("not a board");
  }
  const status: Record<string, string> = {};
  for (const { key } of STATUS_WORDS) {
    const word = words[key];
    if (!isText(word) || word.trim() === "") {
      return no("board words and fields cannot be blank");
    }
    status[key] = word.trim();
  }
  const given = value["fields"] ?? [];
  const fields = wordsOf(isText(given) ? listOf(given, "commas") : given, "field");
  return fields.ok ? ok({ words: status, fields: fields.value }) : no("board words and fields cannot be blank");
}

/**
 * The allow list as stored (Ruling R43): each entry one line with no wildcard and no end on a shell operator, its match
 * exact or prefix, its tick a boolean (the engine's `valid_entry`), its source proposed, baseline or set here (required
 * in a `repoSetup` doc, Rulings R10, R24).
 */
function allowListWire(value: unknown): Wire {
  if (!Array.isArray(value)) {
    return no(`not a value of ${SETUP_LABELS.allowList}`);
  }
  const entries: AllowEntry[] = [];
  for (const [at, entry] of value.entries()) {
    const what = `entry ${at + 1}`;
    if (!isRecord(entry) || typeof entry["granted"] !== "boolean") {
      return no(`${what} is not an allow entry`);
    }
    const match = oneOf(entry["match"], ["exact", "prefix"], `${what}'s match`);
    if (!match.ok) {
      return match;
    }
    const source = oneOf(entry["source"], ["proposed", "baseline", "setHere"], `${what}'s source`);
    if (!source.ok) {
      return source;
    }
    const text = isText(entry["text"]) ? entry["text"] : "";
    // The engine's `valid_entry` of its match: a prefix may hold no runner word, an exact entry may (Ruling R7).
    const why = textRefusal(text, ALLOW_EMPTY, match.value as AllowMatch);
    if (why !== null) {
      return no(`${what}: ${why}`);
    }
    entries.push({ text: commandText(text), match: match.value as AllowMatch, granted: entry["granted"], source: source.value as AllowSource });
  }
  return ok(entries);
}

const MODEL_CLASSES = ["c1", "c2", "c3", "c4"];
const EFFORTS = ["low", "medium", "high", "xhigh", "max"];
const SEVERITIES = ["critical", "important", "minor"];
const COMMAND_PRESETS = ["codex", "gemini", "custom"];

/** The fix rounds a Review step may send, as its stepper offers them. */
export const FIX_ROUNDS = { min: 0, max: 5 } as const;

/** One reviewer: a Claude session (class and effort or none), a command (a preset and its argv), a PR bot. */
function reviewerWire(value: unknown, what: string): Wire {
  if (!isRecord(value)) {
    return no(`${what} is not a reviewer`);
  }
  switch (value["kind"]) {
    case "claude": {
      const model = value["class"] === null || value["class"] === undefined ? ok(null) : oneOf(value["class"], MODEL_CLASSES, `${what}'s model`);
      const effort = value["effort"] === null || value["effort"] === undefined ? ok(null) : oneOf(value["effort"], EFFORTS, `${what}'s effort`);
      return !model.ok ? model : !effort.ok ? effort : ok({ kind: "claude", class: model.value, effort: effort.value });
    }
    case "command": {
      const preset = oneOf(value["preset"], COMMAND_PRESETS, `${what}'s command`);
      if (!preset.ok) {
        return preset;
      }
      const argv = Array.isArray(value["argv"]) ? value["argv"] : [];
      if (argv.length === 0) {
        return no(`${what} has no command`);
      }
      for (const word of argv) {
        const why = isText(word) ? commandRefusal(word) : "it is not a word";
        if (why !== null) {
          return no(`${what}: ${why}`);
        }
      }
      return ok({ kind: "command", preset: preset.value, argv });
    }
    case "prBot": {
      const bot = oneOf(value["bot"], ["copilot"], `${what}'s bot`);
      return bot.ok ? ok({ kind: "prBot", bot: bot.value }) : bot;
    }
    default:
      return no(`${what} is not a reviewer`);
  }
}

/**
 * The Review step's value (`ReviewSetup`): its reviewers (none: the step is skipped), the severities that block and the
 * fix rounds. Step 9's option since user-flow P4; `ReviewRows` edits it.
 */
export function reviewWire(value: unknown): Wire {
  if (!isRecord(value) || !Array.isArray(value["reviewers"]) || !Array.isArray(value["blocksOn"])) {
    return no("not a value of Review · step 9");
  }
  const reviewers: unknown[] = [];
  for (const [at, reviewer] of value["reviewers"].entries()) {
    const wire = reviewerWire(reviewer, `reviewer ${at + 1}`);
    if (!wire.ok) {
      return wire;
    }
    reviewers.push(wire.value);
  }
  const blocksOn: unknown[] = [];
  for (const severity of value["blocksOn"]) {
    const wire = oneOf(severity, SEVERITIES, "a severity");
    if (!wire.ok) {
      return wire;
    }
    if (!blocksOn.includes(wire.value)) {
      blocksOn.push(wire.value);
    }
  }
  const rounds = value["fixRounds"];
  if (typeof rounds !== "number" || !Number.isInteger(rounds) || rounds < FIX_ROUNDS.min || rounds > FIX_ROUNDS.max) {
    return no(`the fix rounds are a whole number from ${FIX_ROUNDS.min} to ${FIX_ROUNDS.max}`);
  }
  return ok({ reviewers, blocksOn, fixRounds: rounds });
}

/** What the editor's `value` of `row` is on the wire, or why it is none: each row's own rule. */
export function setupWire(row: SetupRow, value: unknown): Wire {
  switch (row) {
    case "install":
      return blank(value) ? ok(null) : commandWire(value, "the install");
    case "checks":
      return commandsWire(value, "check");
    case "parts":
      return partsWire(value);
    case "devServer":
      return devServerWire(value);
    case "filesToCopy":
      return wordsOf(value, "file");
    case "prTemplate":
      return textWire(value);
    case "prTitlePattern":
      return patternWire(value);
    case "prTextChecks":
      return wordsOf(value, "check");
    case "prFooter":
      return footerWire(value);
    case "branchPattern":
      return branchPatternWire(value);
    case "qaReady":
      return qaReadyWire(value);
    case "serverEnv":
      return serverEnvWire(value);
    case "qaPort":
      return qaPortWire(value);
    case "previewServer":
      return previewServerWire(value);
    case "reviewers":
      return reviewersWire(value);
    case "board":
      return boardWire(value);
    case "permissionMode":
      return oneOf(value, ["safeAuto", "ask"], SETUP_LABELS.permissionMode);
    case "allowList":
      return allowListWire(value);
    // The Tie (user-flow P5, D10): the Machines tab edits it; All or an order of machine names.
    case "machines":
      return tieWire(value);
  }
}

/** The PR footer's wire value (issue #130): one line of text, or none when blank (the engine's `SetupRefusal::PrFooter`). */
function footerWire(value: unknown): Wire {
  const text = textWire(value);
  if (!text.ok || text.value === null) {
    return text;
  }
  const line = String(text.value).trim();
  return /[\r\n]/u.test(line) ? { ok: false, why: "one line only" } : ok(line);
}

/** The PR title pattern's wire value (issue #32): a regular expression, or none when blank. */
function patternWire(value: unknown): Wire {
  const text = textWire(value);
  if (!text.ok || text.value === null) {
    return text;
  }
  try {
    new RegExp(String(text.value), "u");
  } catch {
    return { ok: false, why: "not a regular expression" };
  }
  return text;
}

/**
 * A QA readiness check (issue #84), or none when blank: a path that starts with one `/` and holds no space, a status
 * from 100 to 599, and an optional session file inside the worktree with its optional step for a new session (the
 * engine's `QaReadyCheck::refusal`).
 */
function qaReadyWire(value: unknown): Wire {
  const textOf = (field: unknown): string => (isText(field) ? field : typeof field === "number" ? String(field) : "");
  if (blank(value)) {
    return ok(null);
  }
  if (!isRecord(value)) {
    return no("not a readiness check");
  }
  const path = textOf(value["path"]).trim();
  if (!path.startsWith("/") || path.startsWith("//")) {
    return no("its path must start with one /");
  }
  if (/\s/u.test(path)) {
    return no("its path must be one word");
  }
  const statusText = textOf(value["status"]).trim();
  const status = /^\d+$/u.test(statusText) ? Number(statusText) : Number.NaN;
  if (!(status >= 100 && status <= 599)) {
    return no("its status is a whole number from 100 to 599");
  }
  const session = isRecord(value["session"]) ? value["session"] : {};
  const file = textOf(session["file"]).trim();
  const renew = textOf(session["renew"]).trim();
  if (file === "") {
    return renew === "" ? ok({ path, status }) : no("name the session file the step makes");
  }
  if (/^[/\\~]|^[A-Za-z]:/u.test(file) || file.split(/[/\\]/u).includes("..")) {
    return no("its session file must be a path inside the worktree");
  }
  return ok({ path, status, session: renew === "" ? { file } : { file, renew } });
}

/** An environment value's name (the engine's `qa_port::ServerEnvValue`): a letter or `_`, then letters, digits and `_`. */
const ENV_NAME = /^[A-Za-z_][A-Za-z0-9_]*$/u;

/** An environment value as its editor line shows it: `NAME=value`. */
export const envLine = (value: unknown): string => (isRecord(value) && isText(value["name"]) && isText(value["value"]) ? `${value["name"]}=${value["value"]}` : isText(value) ? value : "");

/**
 * The server environment values (issue #83): one `NAME=value` line each (or the wire's `{name, value}`), a blank line
 * left out; refused as the engine's `qa_port::env_refusal` refuses them.
 */
function serverEnvWire(value: unknown): Wire {
  if (!Array.isArray(value)) {
    return no("the environment values are not a list");
  }
  const values: { name: string; value: string }[] = [];
  for (const line of value.map(envLine)) {
    if (line.trim() === "") {
      continue;
    }
    const at = line.indexOf("=");
    const name = (at < 0 ? line : line.slice(0, at)).trim();
    if (at < 0 || !ENV_NAME.test(name) || name.length > 128) {
      return no(`${JSON.stringify(line)} is no NAME=value: a letter or _ first, then letters, digits and _`);
    }
    if (values.some((each) => each.name === name)) {
      return no(`${name} is named twice`);
    }
    values.push({ name, value: line.slice(at + 1) });
  }
  return values.length > 32 ? no("at most 32 environment values") : ok(values);
}

/** The fixed QA port (issue #83), or none when blank: a whole number from 1024 to 65535 (the engine's `qa_port::port_refusal`). */
function qaPortWire(value: unknown): Wire {
  if (blank(value)) {
    return ok(null);
  }
  const text = typeof value === "number" ? String(value) : isText(value) ? value.trim() : "";
  const port = /^\d+$/u.test(text) ? Number(text) : Number.NaN;
  return port >= 1024 && port <= 65535 ? ok(port) : no("the QA port is a whole number from 1024 to 65535");
}

/**
 * The production preview (issue #85), or none when both commands are blank: its build command and its start command,
 * each a command (the engine's `RepoSetup::command_refusal`).
 */
function previewServerWire(value: unknown): Wire {
  const preview = isRecord(value) ? value : {};
  const build = isText(preview["build"]) ? preview["build"] : "";
  const start = isText(preview["start"]) ? preview["start"] : "";
  if (blank(value) || (build.trim() === "" && start.trim() === "")) {
    return ok(null);
  }
  const built = commandWire(build, "the production preview's build");
  if (!built.ok) {
    return built;
  }
  const started = commandWire(start, "the production preview's start");
  return started.ok ? ok({ build: built.value, start: started.value }) : started;
}

/** The placeholders a branch name pattern may hold (the engine's `branch_name`). */
const BRANCH_PLACEHOLDERS = ["{type}", "{issue}", "{slug}"] as const;

/**
 * A branch name pattern (issue #89), or none when blank: it names `{issue}`, holds no other placeholder than
 * `{type}`, `{issue}` and `{slug}`, and fills to a branch name (the engine's `branch_name::pattern_refusal`).
 */
function branchPatternWire(value: unknown): Wire {
  const text = textWire(value);
  if (!text.ok || text.value === null) {
    return text;
  }
  const pattern = String(text.value).trim();
  const unknown = (pattern.match(/\{[^}]*\}?/gu) ?? []).some((found) => !(BRANCH_PLACEHOLDERS as readonly string[]).includes(found));
  if (unknown) {
    return { ok: false, why: "use {type}, {issue} or {slug}" };
  }
  if (!pattern.includes("{issue}")) {
    return { ok: false, why: "name {issue} in it" };
  }
  const sample = pattern.replaceAll("{type}", "feat").replaceAll("{issue}", "1").replaceAll("{slug}", "a-title");
  return isBranchName(sample) ? ok(pattern) : { ok: false, why: "not a branch name" };
}

/** Whether `name` keeps git's branch name rules (the engine's `rating::is_branch_name`). */
function isBranchName(name: string): boolean {
  return (
    name !== "" &&
    !name.startsWith("-") &&
    name !== "HEAD" &&
    name !== "@" &&
    !name.endsWith(".") &&
    !name.includes("..") &&
    !name.includes("@{") &&
    !/[\s~^:?*[\\]|\p{Cc}/u.test(name) &&
    name.split("/").every((part) => part !== "" && !part.startsWith(".") && !part.endsWith(".lock"))
  );
}

/** The Tie's wire value: `{kind: "all"}`, or `{kind: "order", machines}` with each a name. */
function tieWire(value: unknown): Wire {
  if (isRecord(value) && value["kind"] === "all") {
    return ok({ kind: "all" });
  }
  const machines = isRecord(value) && value["kind"] === "order" ? value["machines"] : undefined;
  if (!Array.isArray(machines) || !machines.every(isText)) {
    return { ok: false, why: "all machines, or an order of machines" };
  }
  // P5-C12: an order with no machine is refused; it never means All (P5-R5) and holds nothing silently.
  return machines.length === 0 ? { ok: false, why: EMPTY_ORDER } : ok({ kind: "order", machines });
}

/** JSON with every object's keys in one order: two wire values are equal when their texts are. */
export function canonicalJson(value: unknown): string {
  const sorted = (each: unknown): unknown =>
    Array.isArray(each) ? each.map(sorted) : isRecord(each) ? Object.fromEntries(Object.keys(each).toSorted().map((key) => [key, sorted(each[key])])) : each;
  return JSON.stringify(sorted(value)) ?? NONE;
}

/** A staged value's editor value: its JSON read; undefined for text that is no JSON. */
export function setupValueOf(value: SettingValue): unknown {
  if (typeof value !== "string") {
    return undefined;
  }
  try {
    return JSON.parse(value) as unknown;
  } catch {
    return undefined;
  }
}

/** An editor's value as a staged value: its JSON. */
export function stagedSetup(value: unknown): string {
  return JSON.stringify(value) ?? NONE;
}

/** A staged value of `row` as the wire holds it, to compare: none (Reset) stays none, a value the row refuses its text. */
function wireText(row: SetupRow, value: SettingValue): SettingValue {
  if (value === null) {
    return null;
  }
  const wire = setupWire(row, setupValueOf(value));
  return wire.ok ? canonicalJson(wire.value) : value;
}

/** Whether two staged values of the Setup row `key` are one value on the wire (a command's spaces aside). */
export function sameSetupValue(key: SettingKey, left: SettingValue, right: SettingValue): boolean {
  const named = setupKeyOf(key);
  return named === null ? left === right : wireText(named.row, left) === wireText(named.row, right);
}

/** Where a row's value comes from, as its chip says. */
export type SetupOrigin = { source: SetupChip; words: string };

const CHIP_OF: Readonly<Record<SetupSource["kind"], SetupChip>> = { default: "default", found: "found", proposed: "proposed", setHere: "set here", myDefault: "my default" };

/** A value's words, "none" for none, the text itself for one the HUD cannot read. */
function wordsOfValue(row: SetupRow, value: unknown): string {
  const words = setupRowWords(row, value);
  return words === "" ? String(JSON.stringify(value)) : words;
}

/** A row's chip from its source and value: "Found · lockfile", "Proposed", "Default", "Set here". */
function originOf(row: SetupRow, shown: { value: unknown; source: SetupSource }): SetupOrigin {
  const source = CHIP_OF[shown.source.kind];
  const file = shown.source.kind === "found" ? shown.source.file : undefined;
  return { source, words: chipWords({ chip: source, value: wordsOfValue(row, shown.value), ...(file === undefined ? {} : { file }) }) };
}

type Shown = { value: unknown; source: SetupSource };

const DEFAULT_SOURCE: SetupSource = { kind: "default" };

/**
 * `repo`'s rows as the tab shows them, each with the layer under it: the engine's Setup (`RepoView.setup`, the allow
 * list as stored, `RepoView.storedAllowList`); for a
 * repository whose proposal waits for the user, the proposal's rows over the defaults, as its setup card shows them
 * (an Apply confirms it, Ruling R15). The layer under a row is the proposal's value, else the default.
 */
function rowsOf(view: SettingsView, repo: string): { row: SetupRow; shown: Shown; below: Shown }[] {
  const resolved = repoView(view.repos, repo)?.setup;
  const wanted = repo.toLowerCase();
  const entry = Object.entries(view.repoEntries).find(([name]) => name.toLowerCase() === wanted)?.[1];
  const proposal = entry?.proposal ?? null;
  const stored = repoView(view.repos, repo)?.storedAllowList;
  return SETUP_ROWS.map((row) => {
    const resolvedRow: Shown | undefined = resolved?.[row];
    // The allow list's value is the stored one (Ruling R43): the shown list folds and derives in Ask mode, and a doc
    // built from it would drop what the user decided. The Permissions tab shows it through `shownList`.
    const top: Shown =
      resolvedRow === undefined ? { value: DEFAULTS[row], source: DEFAULT_SOURCE } : row === "allowList" && stored !== undefined ? { ...resolvedRow, value: stored } : resolvedRow;
    const set = proposal?.setup[row];
    const proposed: Shown | null = set === null || set === undefined ? null : { value: set, source: proposal?.sources[row] ?? { kind: "proposed" } };
    const below = proposed ?? { value: DEFAULTS[row], source: DEFAULT_SOURCE };
    const shown = top.source.kind !== "setHere" && entry?.state !== "confirmed" && proposed !== null ? proposed : top;
    return { row, shown, below };
  });
}

/** A setting of a Setup row with no view (a staged key whose repository went): its caption and words. */
export function setupDescriptorOf(key: SettingKey): Pick<Setting, "section" | "crumb" | "label" | "keywords" | "fallback" | "show" | "help"> | null {
  const named = setupKeyOf(key);
  if (named === null) {
    return null;
  }
  const { repo, row } = named;
  return {
    section: "repositories",
    crumb: `REPOSITORIES › ${repo}`,
    label: SETUP_LABELS[row],
    // Its help's words too (issue #6): "monorepo" finds Parts.
    keywords: [row, ...KEYWORDS[row], SETUP_HELP[row]],
    help: SETUP_HELP[row],
    fallback: null,
    show: (value) => (value === null ? "back one layer" : shownWords(row, value)),
  };
}

/** A staged value as the wire holds it, else as it was typed. */
function wireOrTyped(row: SetupRow, value: SettingValue): unknown {
  const raw = setupValueOf(value);
  const wire = setupWire(row, raw);
  return wire.ok ? wire.value : raw;
}

/** A staged value in words: the wire's, else what was typed. */
function shownWords(row: SetupRow, value: SettingValue): string {
  return wordsOfValue(row, wireOrTyped(row, value));
}

/** The rows whose value is a list, and the word for one of its entries: their short words count them. */
const LIST_NOUNS: Partial<Readonly<Record<SetupRow, readonly [one: string, many: string]>>> = {
  checks: ["check", "checks"],
  parts: ["part", "parts"],
  filesToCopy: ["file", "files"],
  prTextChecks: ["check", "checks"],
  allowList: ["command", "commands"],
};

/** A value in short words (issue #5): a list by its count ("3 checks"), any other value in its words. */
function briefWords(row: SetupRow, value: unknown): string {
  const noun = LIST_NOUNS[row];
  if (noun === undefined || !Array.isArray(value)) {
    return wordsOfValue(row, value);
  }
  return value.length === 0 ? "none" : `${value.length} ${value.length === 1 ? noun[0] : noun[1]}`;
}

/**
 * `repo`'s Setup rows as settings in the tab's order: each its value now (`live`,
 * as JSON), set here or not, its chip, and under it the layer Reset goes back to (`fallback`, shown in words as
 * "<value> (found)"). A remote tab may stage no command row: it is offered nothing (read only).
 */
export function setupSettingsOf(view: SettingsView, repo: string): Setting[] {
  const changes = setupChangesOf(view.gateway, repo);
  return rowsOf(view, repo).flatMap(({ row, shown, below }) => {
    const changedBy = changes[row];
    const origin = originOf(row, below);
    const descriptor = setupDescriptorOf(setupKey(repo, row));
    return {
      ...(descriptor as NonNullable<typeof descriptor>),
      key: setupKey(repo, row),
      live: canonicalJson(shown.value),
      fallback: canonicalJson(below.value),
      source: shown.source.kind === "setHere" ? "set" : "default",
      show: (value: SettingValue) => (value === null ? `${wordsOfValue(row, below.value)} (${origin.words.toLowerCase()})` : shownWords(row, value)),
      // The row's chip says where a value comes from: its staged mark says only what it was, a list by its count.
      brief: (value: SettingValue) => {
        const was = value === null ? below.value : wireOrTyped(row, value);
        return { short: briefWords(row, was), whole: wordsOfValue(row, was) };
      },
      origin: originOf(row, shown),
      fallbackOrigin: origin,
      ...(!mayChangeWhatRuns(view.role, view.gateway) && DESKTOP_ROWS.has(row) ? { offer: { values: [], useDefault: false } } : {}),
      ...(changedBy === undefined ? {} : { changedBy }),
    };
  });
}

/** Why a staged value of a Setup row cannot be sent, or null: what a remote tab may not change, then the row's own rule. */
export function setupRefusal(setting: Setting, value: SettingValue): string | null {
  const named = setupKeyOf(setting.key);
  if (named === null || value === null) {
    return null;
  }
  if (setting.offer !== undefined && setting.offer.values.length === 0) {
    return named.row === "machines" ? TIE_AT_THE_DESKTOP : COMMANDS_AT_THE_DESKTOP;
  }
  if (value === NONE && !CLEARABLE_ROWS.has(named.row)) {
    return `${setting.label} cannot be none: set its value`;
  }
  const wire = setupWire(named.row, setupValueOf(value));
  // The empty order's words are the engine's own sentence, shown as they are.
  return wire.ok ? null : wire.why === EMPTY_ORDER ? EMPTY_ORDER : `${setting.label}: ${wire.why}`;
}

type RepoSetupDoc = Extract<InboxDoc, { kind: "repoSetup" }>;

/** A layer that sets no row: an empty `repoSetup` doc's ("Set up" connects only, Ruling R15). */
export const EMPTY_SETUP: RepoSetup = {
  install: null,
  checks: null,
  parts: null,
  devServer: null,
  filesToCopy: null,
  prTemplate: null,
  prTitlePattern: null,
  prTextChecks: null,
  prFooter: null,
  branchPattern: null,
  qaReady: null,
  serverEnv: null,
  qaPort: null,
  previewServer: null,
  reviewers: null,
  board: null,
  permissionMode: null,
  allowList: null,
};

/** The `repoSetup` doc of `rows` for `repo` at `now`. */
export function inboxRepoSetup(repo: string, rows: RepoSetup, now: number): RepoSetupDoc {
  return inboxDoc<RepoSetupDoc>({ kind: "repoSetup", repo, rows }, now);
}

/**
 * Why the `repoSetup` doc that applies `staged` to `repo` is held back, or null: its allow list (the stored one written
 * back, or the staged one) holds a prefix that names a runner, which the engine refuses (Ruling R7; review I2 of P3 Task
 * 17). Such an entry is never dropped silently: the user removes it in Permissions.
 */
export function storedRunnerRefusal(view: SettingsView, repo: string, staged: readonly { row: SetupRow; value: SettingValue }[]): string | null {
  const list = setupDoc(view, repo, staged, 0)?.rows.allowList ?? [];
  const runner = list.find((entry) => entry.match === "prefix" && namesARunner(entry.text));
  return runner === undefined ? null : `Remove "${runner.text}" in Permissions first: it names a runner.`;
}

/** The rows that hold a command (`RepoSetup::command_refusal`'s): the install, the checks, the parts, the dev server. */
const COMMAND_HOLDING_ROWS: ReadonlySet<SetupRow> = new Set(["install", "checks", "parts", "devServer", "previewServer"]);

/**
 * Why a command row's value as it holds now needs a fix, in the engine's words, or null (issue #11): a command stored
 * before the engine refused a long dash or a curly quote still reads as it was stored, and the engine refuses a new
 * doc that holds it.
 */
export function storedSetupRefusal(row: SetupRow, value: unknown): string | null {
  if (!COMMAND_HOLDING_ROWS.has(row)) {
    return null;
  }
  const wire = setupWire(row, value);
  return wire.ok ? null : wire.why;
}

/**
 * Why the `repoSetup` doc that applies `staged` to `repo` is held back, or null: it writes back a SET HERE command row
 * not staged whose stored command the engine now refuses (issue #11, `storedSetupRefusal`). It is never changed
 * silently: the user fixes the row.
 */
export function storedCommandRefusal(view: SettingsView, repo: string, staged: readonly { row: SetupRow; value: SettingValue }[]): string | null {
  for (const { row, shown } of rowsOf(view, repo)) {
    if (shown.source.kind !== "setHere" || staged.some((each) => each.row === row)) {
      continue;
    }
    const why = storedSetupRefusal(row, shown.value);
    if (why !== null) {
      return `Fix ${SETUP_LABELS[row]} first: ${why}.`;
    }
  }
  return null;
}

/**
 * The `repoSetup` doc that applies `staged` (each a Setup row's key and value) to `repo` at `now`: the layer set
 * here now (each SET HERE row of `repo`'s Setup, a none one cleared), with each staged row over it: Reset takes it
 * out, none clears it, a value sets it as the wire holds it. Null when a staged value is no value (Apply waits).
 */
export function setupDoc(view: SettingsView, repo: string, staged: readonly { row: SetupRow; value: SettingValue }[], now: number): RepoSetupDoc | null {
  const rows: Record<string, unknown> = { ...EMPTY_SETUP };
  const cleared = new Set<SetupRow>();
  for (const { row, shown } of rowsOf(view, repo)) {
    if (shown.source.kind !== "setHere") {
      continue;
    }
    if (shown.value === null && CLEARABLE_ROWS.has(row)) {
      cleared.add(row);
    } else {
      // The allow list's value here is the stored one (Ruling R43), the Tie the one set here (P5-R5, Task 1's review
      // M1): each written back as it is.
      rows[row] = shown.value;
    }
  }
  for (const { row, value } of staged) {
    rows[row] = null;
    cleared.delete(row);
    if (value === NONE && CLEARABLE_ROWS.has(row)) {
      cleared.add(row);
    } else if (value !== null) {
      const wire = setupWire(row, setupValueOf(value));
      if (!wire.ok) {
        return null;
      }
      if (wire.value === null && CLEARABLE_ROWS.has(row)) {
        cleared.add(row);
      } else {
        rows[row] = wire.value;
      }
    }
  }
  const layer = { ...rows, ...(cleared.size === 0 ? {} : { cleared: SETUP_ROWS.filter((row) => cleared.has(row)) }) } as RepoSetup;
  return inboxRepoSetup(repo, layer, now);
}

/** A repository's page in Settings › Repositories (board 3.11): its five tabs; P1 builds Setup and Models, P2 Permissions. */
export type RepoPage = "setup" | "machines" | "flows" | "permissions" | "models";

/** The five tabs in the board's order, each with its words; `later` for a phase that builds it (none since user-flow P5's Machines). */
export const REPO_PAGES: readonly { page: RepoPage; label: string; later: boolean }[] = [
  { page: "setup", label: "Setup", later: false },
  { page: "machines", label: "Machines", later: false },
  { page: "flows", label: "Flows", later: false },
  { page: "permissions", label: "Permissions", later: false },
  { page: "models", label: "Models", later: false },
];

/** The rules that sit on the Models tab (board 3.12: the Workers' models); the rater's moved into step 2 in user-flow P4. */
const MODEL_RULES: ReadonlySet<string> = new Set(["workerFloor", "workerCeiling"]);

/** The Setup rows of the Permissions page (board 3.11): the mode and the list. */
const PERMISSION_ROWS: ReadonlySet<SetupRow> = new Set(["permissionMode", "allowList"]);

/** The page a Setup row shows on: the mode and the allow list on Permissions, the Tie on Machines, every other row on Setup. */
export function pageOfSetupRow(row: SetupRow): Extract<RepoPage, "setup" | "permissions" | "machines"> {
  return row === "machines" ? "machines" : PERMISSION_ROWS.has(row) ? "permissions" : "setup";
}

/** The page a repository's setting shows on: a Worker's model on Models, any other on Setup. */
export function repoPageOf(rule: string): Extract<RepoPage, "setup" | "models"> {
  return MODEL_RULES.has(rule) ? "models" : "setup";
}

/** The Setup tab's link to the Flows tab, where the moved rows' steps edit them (user-flow P4, board 3.12). */
export const MOVED_ROWS_LINK = "Merge, plan, review and the other steps: open Flows";

/** The line over a Setup that waits for the user's word: what Apply does to it (Ruling R15). */
export const PROPOSED_LINE = "Jarvis proposed this setup. Apply, or Looks right on its card, confirms it.";
