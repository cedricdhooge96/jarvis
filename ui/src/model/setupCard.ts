/*
 * The setup card (user-flow spec §5.3; boards 3.5 and P1-A, Decisions D1, D4, D5): what it shows of the `setup`
 * block a `setup-<owner>--<name>` `choice` carries since protocol 7 (`SetupCard` on the wire, the engine's
 * `setup_card::card`). Its rows are board 3.5's, in its order, Parts only for a monorepo; since user-flow P4 its last
 * three, Issue creation, Permissions and Flow, each with a link into Settings (`flowRows`). P1-A's Merge row went with the step-shaped rows into the flows (user-flow P4:
 * step 13 owns the merge method and who decides). A row the
 * board does not draw shows after them only when its source is not the default: a guess, a find or a value the user
 * set is never confirmed unseen (Rulings R11, R18). Each row's chip says where its value comes from: FOUND (with the
 * file, unless the value is that file), PROPOSED, DEFAULT, SET HERE, "set this or leave it" for a gap or a read that
 * failed, and NEEDS YOU on Checks when no tests were found (board 3.5's no-tests card). Pure: no DOM, no I/O.
 */
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { RowSource } from "../protocol/generated/RowSource";
import { layersOf, resolveFlow } from "./flowLayers";
import type { SetupCardRow as WireRow } from "../protocol/generated/SetupCardRow";
import type { SetupRow } from "../protocol/generated/SetupRow";
import { ASK_WORDS } from "./ask";
import { waitsForTheSetup } from "./held";
import type { StoredItem, StoredQuestion } from "./types";

/** Where a row's value comes from, in the chip's words. */
export type SetupChip = "found" | "proposed" | "default" | "my default" | "repo file" | "set here" | "set this or leave it" | "needs you";

/** One row of the card: its label, its value in words, how the value reads, its chip and the file it was found in. */
export type SetupCardRow = {
  label: string;
  value: string;
  /**
   * How the value reads: `code`, a value; `path`, a file's path (it breaks at its separators); `none`, no value or one
   * the HUD cannot read; `attention`, no tests found, or no Board words (issue #30).
   */
  tone: "code" | "path" | "none" | "attention";
  chip: SetupChip;
  /** The file a `found` row was found in, as the engine names it. */
  file?: string;
  /** Where a row's link opens Settings (user-flow P4, board 3.5): the Flows tab (Issue creation, Flow), or Permissions. */
  /** Where the row is changed: the link's one short word (Ruling R49: "Change", "Open") and its full words, its name. */
  link?: { tab: "flows" | "permissions"; words: string; name: string };
};

/**
 * D12's trust sentence (P1-A, P5-R14): what a connect lets agents do. The setup card, a ticked row of the first
 * launch's Repositories screen and Settings' Set up say it, from here.
 */
export const TRUST_SENTENCE = "Agents may run this repository's own hooks and tools.";

export type SetupCard = {
  repo: string;
  /** "SETUP? · acme/api · 2 Items wait": the kind's word, the repository, the Items its Setup holds. */
  head: string;
  /** The Question's text, "How Jarvis works in acme/api". */
  title: string;
  /** What the engine read ("found in package-lock.json; no tests found"), or why the read failed. */
  evidence: string;
  rows: SetupCardRow[];
  /** No tests were found: the card says what that means and offers a test setup as its own Item. */
  noTests: boolean;
  /** How many Items wait for this Setup (HELD · SETUP). */
  waiting: number;
  /**
   * The card says "Agents may run this repository's own hooks and tools." (D12, P5-R14): the engine's `trust`, true
   * for a repository its first Item connected, whose trust waits for the first start; false for a connect the user
   * made, which said it beside the press. An engine that does not send it: the card says it, as before.
   */
  trust: boolean;
};

/**
 * Where Settings opens: Repositories, a repository, its Setup tab (a setup card's Edit), its Permissions tab (a
 * permission card's "Edit the list", the setup card's Permissions row) or its Flows tab (the setup card's Issue creation
 * and Flow rows, user-flow P4).
 */
export type SetupTarget = { section: "repositories"; repo: string; tab: "setup" | "permissions" | "flows" };

/** Edit's place for `repo`. */
export function setupEditTarget(repo: string): SetupTarget {
  return { section: "repositories", repo, tab: "setup" };
}

/** The place of a permission card's "Edit the list": `repo`'s Permissions tab (board 5.10). */
export function permissionsEditTarget(repo: string): SetupTarget {
  return { section: "repositories", repo, tab: "permissions" };
}

/** The request "Add a test setup as an Item" writes: fixed words that name the repository, so the engine matches it. */
export function testSetupRequest(repo: string): string {
  return `Add a test setup to ${repo}: a test runner, one test, and a check command.`;
}

/** What no tests means, in gold under the rows (spec §5.3, board 3.5). */
export const NO_TESTS_LINE = "Agents write the change without tests. The review stays on. Manual QA is the proof.";

/** Board 3.5's Setup rows, in its order; its Issue creation, Permissions and Flow rows follow (user-flow P4, `flowRows`). */
const BOARD_ROWS = ["install", "checks", "parts", "devServer", "prTemplate", "reviewers", "board"] as const;

/** The rows the board does not draw, in the wire's order: shown only when their source is not the default. */
const OTHER_ROWS = ["filesToCopy", "prTitlePattern", "prTextChecks", "prFooter", "branchPattern", "qaReady", "serverEnv", "qaPort", "previewServer"] as const;

type Shown = (typeof BOARD_ROWS)[number] | (typeof OTHER_ROWS)[number] | "permissionMode" | "allowList" | "machines";

const LABELS: Record<Shown, string> = {
  install: "Install",
  checks: "Checks",
  parts: "Parts",
  devServer: "Dev server",
  prTemplate: "PR template",
  reviewers: "Reviewers",
  board: "Board",
  filesToCopy: "Files to copy",
  prTitlePattern: "PR title pattern",
  prTextChecks: "Checks on PR text",
  prFooter: "PR footer",
  branchPattern: "Branch name pattern",
  qaReady: "QA readiness check",
  serverEnv: "Server environment values",
  qaPort: "QA needs a fixed port",
  previewServer: "Production preview",
  permissionMode: "Mode",
  allowList: "Allowed commands",
  machines: "Machines",
};

/** The chip of each wire source. */
const CHIPS: Record<RowSource, SetupChip> = {
  found: "found",
  proposed: "proposed",
  default: "default",
  setHere: "set here",
  myDefault: "my default",
  empty: "set this or leave it",
};

/** A value the HUD could not read: no words. */
const UNKNOWN = Symbol("unknown");

type Words = string | null | typeof UNKNOWN;

const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === "object" && value !== null && !Array.isArray(value);
const isText = (value: unknown): value is string => typeof value === "string";
const texts = (value: unknown): string[] | null => (Array.isArray(value) && value.every(isText) ? value : null);

/** A command list in words, `null` when it is empty. */
function commandWords(value: unknown): Words {
  const list = texts(value);
  return list === null ? UNKNOWN : list.length === 0 ? null : list.join(" · ");
}

/**
 * A dev server's start timeout (issue #9), in seconds: the engine's `START_TIMEOUT_SECS` (5 to 600) and
 * `START_TIMEOUT_DEFAULT_SECS` (30, what a server that names none waits for its port).
 */
export const START_TIMEOUT = { min: 5, max: 600, default: 30 } as const;

/** A dev server's command and port, and its start timeout when it is not the default (issue #9), or none. */
function devServerWords(value: unknown): Words {
  if (value === null) {
    return null;
  }
  if (!(isRecord(value) && isText(value["command"]) && typeof value["port"] === "number")) {
    return UNKNOWN;
  }
  const secs = value["startTimeoutSecs"];
  const waits = typeof secs === "number" && secs !== START_TIMEOUT.default ? ` · waits ${secs} s` : "";
  return `${value["command"]} · port ${value["port"]}${waits}`;
}

/** A monorepo's parts: each folder, and its dev server's port when it has one. */
function partsWords(value: unknown): Words {
  if (!Array.isArray(value)) {
    return UNKNOWN;
  }
  if (value.length === 0) {
    return null;
  }
  const parts = value.map((part) => {
    if (!isRecord(part) || !isText(part["path"])) {
      return null;
    }
    const server = part["devServer"];
    return isRecord(server) && typeof server["port"] === "number" ? `${part["path"]} (dev :${server["port"]})` : part["path"];
  });
  return parts.every(isText) ? parts.join(", ") : UNKNOWN;
}

function reviewersWords(value: unknown): Words {
  if (!isRecord(value)) {
    return UNKNOWN;
  }
  switch (value["kind"]) {
    case "codeowners":
      return "from CODEOWNERS";
    case "none":
      return null;
    case "logins": {
      const logins = texts(value["logins"]);
      return logins === null ? UNKNOWN : logins.length === 0 ? null : logins.join(", ");
    }
    default:
      return UNKNOWN;
  }
}

/** The board's Status words in the order an Item meets them, then the project fields a rating reads. */
function boardWords(value: unknown): Words {
  if (value === null) {
    return null;
  }
  const words = isRecord(value) && isRecord(value["words"]) ? value["words"] : null;
  const fields = isRecord(value) ? texts(value["fields"] ?? []) : null;
  const status = words === null ? null : [words["progress"], words["review"], words["done"], words["hold"]];
  if (status === null || !status.every(isText) || fields === null) {
    return UNKNOWN;
  }
  return [...status, ...(fields.length === 0 ? [] : [`fields ${fields.join(", ")}`])].join(" · ");
}

/** The allow list's entries, a prefix with " …"; none when empty. */
function allowListWords(value: unknown): Words {
  if (!Array.isArray(value)) {
    return UNKNOWN;
  }
  const entries = value.map((entry) => (isRecord(entry) && isText(entry["text"]) ? `${entry["text"]}${entry["match"] === "prefix" ? " …" : ""}` : null));
  return entries.some((entry) => entry === null) ? UNKNOWN : entries.length === 0 ? null : entries.join(", ");
}

const PERMISSION_MODE: Record<string, string> = { safeAuto: "safe auto", ask: "ask for every command" };

/** One word of a closed set, read through `words`; `UNKNOWN` for a word the HUD does not know. */
const wordOf = (words: Record<string, string>, value: unknown): Words => (isText(value) && value in words ? (words[value] ?? UNKNOWN) : UNKNOWN);

/** A text row (a path), or none. */
const textWords = (value: unknown): Words => (value === null ? null : isText(value) ? value : UNKNOWN);

/**
 * A QA readiness check (issue #84) in words: "GET /api/me answers 200", with "with the session .auth/admin.json" when it
 * sends one; none for none.
 */
function qaReadyWords(value: unknown): Words {
  if (value === null) {
    return null;
  }
  if (typeof value !== "object" || !("path" in value) || !("status" in value) || !isText(value.path)) {
    return UNKNOWN;
  }
  const session = "session" in value && typeof value.session === "object" && value.session !== null && "file" in value.session && isText(value.session.file) ? value.session.file : null;
  const check = `GET ${value.path} answers ${String(value.status)}`;
  return session === null ? check : `${check} with the session ${session}`;
}

/** The words of a one-wire-row value. */
const WORDS: Record<Shown, (value: unknown) => Words> = {
  install: textWords,
  checks: commandWords,
  parts: partsWords,
  devServer: devServerWords,
  prTemplate: textWords,
  reviewers: reviewersWords,
  board: boardWords,
  filesToCopy: (value) => {
    const list = texts(value);
    return list === null ? UNKNOWN : list.length === 0 ? null : list.join(", ");
  },
  prTitlePattern: textWords,
  prFooter: textWords,
  branchPattern: textWords,
  qaReady: qaReadyWords,
  // Issue #83: each value as NAME=value, and the fixed QA port.
  serverEnv: (value) => {
    if (!Array.isArray(value)) {
      return UNKNOWN;
    }
    const lines = value.map((each: unknown) => (typeof each === "object" && each !== null && "name" in each && "value" in each && isText(each.name) && isText(each.value) ? `${each.name}=${each.value}` : null));
    return lines.includes(null) ? UNKNOWN : lines.length === 0 ? null : lines.join(", ");
  },
  qaPort: (value) => (value === null ? null : typeof value === "number" ? `:${value}` : UNKNOWN),
  // Issue #85: the production preview's build, then its start.
  previewServer: (value) => {
    if (value === null) {
      return null;
    }
    return typeof value === "object" && "build" in value && "start" in value && isText(value.build) && isText(value.start) ? `${value.build}, then ${value.start}` : UNKNOWN;
  },
  prTextChecks: (value) => {
    const list = texts(value);
    return list === null ? UNKNOWN : list.length === 0 ? null : list.join(", ");
  },
  permissionMode: (value) => wordOf(PERMISSION_MODE, value),
  allowList: allowListWords,
  // The Tie (user-flow P5, D10): its words until the Machines tab draws it (P5 Task 9).
  machines: (value) => {
    if (typeof value !== "object" || value === null || !("kind" in value)) {
      return UNKNOWN;
    }
    if (value.kind === "all") {
      return "all machines";
    }
    const machines = "machines" in value ? texts(value.machines) : null;
    return machines === null ? UNKNOWN : machines.length === 0 ? null : machines.join(", ");
  },
};

/**
 * The Board row with no words warns (issue #30): Jarvis then moves no card (no In Progress at the claim, no In Review,
 * On Hold or Done), so the board shows nothing of what it does.
 */
export const NO_BOARD_WORDS = "none: Jarvis moves no card";

/**
 * One Setup row's value in the card's words (Settings' Setup tab and its Changed lines read them too): "none" for a
 * row with no value, "" for one the HUD cannot read.
 */
export function setupRowWords(row: SetupRow, value: unknown): string {
  const words = WORDS[row](value);
  return words === UNKNOWN ? "" : (words ?? (row === "board" ? NO_BOARD_WORDS : "none"));
}

/** The rows whose value is a file's path. */
const PATH_ROWS: ReadonlySet<string> = new Set([LABELS.prTemplate, LABELS.filesToCopy]);

/** A row: its words read, none as "none" (Checks with no tests "none found", in gold; no Board words warns in gold). */
function rowOf(label: string, words: Words, chip: SetupChip, file: string | undefined, noTests: boolean): SetupCardRow {
  const row = (value: string, tone: SetupCardRow["tone"]): SetupCardRow => ({ label, value, tone, chip, ...(file === undefined ? {} : { file }) });
  if (words === UNKNOWN) {
    return row("", "none");
  }
  if (words === null) {
    if (label === LABELS.board) {
      return row(NO_BOARD_WORDS, "attention");
    }
    return noTests ? { ...row("none found", "attention"), chip: "needs you" } : row("none", "none");
  }
  return row(words, PATH_ROWS.has(label) ? "path" : "code");
}

/** A lock file's name: `package-lock.json`, `pnpm-lock.yaml`, `yarn.lock`, `bun.lockb`, `Cargo.lock`. */
const LOCK_FILE = /(^|[-.])lockb?([-.]|$)/;

/** A CI file's path: a GitHub workflow, a GitLab pipeline. */
const CI_FILE = /^\.github\/workflows\/|^\.gitlab-ci\./;

/** What a found file is, in board 3.5's words: "lockfile", "CI file", else its name. */
function fileWords(file: string, name: string): string {
  return LOCK_FILE.test(name) ? "lockfile" : CI_FILE.test(file) ? "CI file" : name;
}

/**
 * The chip's words (board 3.5): "Found · lockfile", "Found · CI file", "Found · package.json"; "Found" alone when the
 * value already names the file (the PR template, reviewers from CODEOWNERS); else the source.
 */
export function chipWords(row: Pick<SetupCardRow, "chip" | "file" | "value">): string {
  switch (row.chip) {
    case "found": {
      const name = row.file?.split("/").at(-1);
      return row.file === undefined || name === undefined || row.value.includes(name) ? "Found" : `Found · ${fileWords(row.file, name)}`;
    }
    case "proposed":
      return "Proposed";
    case "default":
      return "Default";
    case "my default":
      return "My default";
    case "repo file":
      return "Repo file";
    case "set here":
      return "Set here";
    case "needs you":
      return "Needs you";
    case "set this or leave it":
      return "set this or leave it";
  }
}

const CREATION_WORDS = { draftAndConfirm: "draft and confirm", createAtOnce: "create at once", noIssue: "no issue" } as const;
const FLOW_CHIPS = { default: "default", myDefault: "my default", repoFile: "repo file", setHere: "set here" } as const satisfies Record<string, SetupChip>;

/**
 * Board 3.5's last three rows (user-flow P4): Issue creation (Feature's step 1, as the layers give it), Permissions (the
 * mode and how many commands are always allowed; its chip the list's when Jarvis or the user set it, else the mode's)
 * and Flow (Feature, with "open the flow builder"). Issue creation and Flow link to the Flows tab, Permissions to its tab.
 */
function flowRows(repo: string, wire: ReadonlyMap<SetupRow, WireRow>, inbox: readonly InboxEntry[]): SetupCardRow[] {
  const feature = resolveFlow("feature", layersOf(inbox, repo));
  const issue = feature?.steps.find((step) => step.key === "issue");
  const creation = issue?.settings.options.kind === "issue" ? issue.settings.options.creation : "draftAndConfirm";
  const mode = wire.get("permissionMode");
  const list = wire.get("allowList");
  const granted = Array.isArray(list?.value) ? list.value.filter((entry) => isRecord(entry) && entry["granted"] === true).length : 0;
  const modeWords = WORDS.permissionMode(mode?.value ?? "safeAuto");
  const listSet = list !== undefined && list.source !== "default" && list.source !== "empty";
  return [
    { label: "Issue creation", value: CREATION_WORDS[creation], tone: "code", chip: FLOW_CHIPS[issue?.sources.options ?? "default"], link: { tab: "flows", words: "Change", name: "Change in Flows" } },
    {
      label: "Permissions",
      value: `${modeWords === UNKNOWN || modeWords === null ? "safe auto" : modeWords} · ${granted} ${granted === 1 ? "command" : "commands"} always allowed`,
      tone: "code",
      chip: listSet ? CHIPS[list.source] : mode === undefined ? "default" : CHIPS[mode.source],
      link: { tab: "permissions", words: "Change", name: "Change in Permissions" },
    },
    { label: "Flow", value: feature?.name ?? "Feature", tone: "code", chip: "default", link: { tab: "flows", words: "Open", name: "Open the flow builder" } },
  ];
}

/** "SETUP? · acme/api · 2 Items wait"; with none waiting, no count. */
function headOf(repo: string, waiting: number): string {
  const wait = waiting === 0 ? [] : [waiting === 1 ? "1 Item waits" : `${waiting} Items wait`];
  return [ASK_WORDS.setup, repo, ...wait].join(" · ");
}

/** The card of a setup Question; null for any other Question, and for a setup card from before protocol 7 (no block). */
export function setupCard(question: StoredQuestion, items: Iterable<Pick<StoredItem, "repo" | "next">>, inbox: readonly InboxEntry[] = []): SetupCard | null {
  if (question.kind !== "choice" || !question.setup) {
    return null;
  }
  const { repo, noTests } = question.setup;
  const wire = new Map<SetupRow, WireRow>(question.setup.rows.map((row) => [row.name, row]));
  const chipOf = (row: WireRow | undefined): SetupChip => (row === undefined ? "default" : CHIPS[row.source]);
  const single = (name: Shown): SetupCardRow | null => {
    const row = wire.get(name);
    return row === undefined ? null : rowOf(LABELS[name], WORDS[name](row.value), chipOf(row), row.file, name === "checks" && noTests);
  };
  const rows: SetupCardRow[] = [];
  for (const name of BOARD_ROWS) {
    const row = single(name);
    // Parts only for a monorepo: an empty list is no row.
    if (row !== null && !(name === "parts" && row.tone === "none" && row.value === "none")) {
      rows.push(row);
    }
  }
  for (const name of OTHER_ROWS) {
    const source = wire.get(name)?.source;
    const row = source === "found" || source === "proposed" || source === "setHere" ? single(name) : null;
    if (row !== null) {
      rows.push(row);
    }
  }
  rows.push(...flowRows(repo, wire, inbox));
  const wanted = repo.toLowerCase();
  let waiting = 0;
  for (const item of items) {
    if (item.repo.toLowerCase() === wanted && waitsForTheSetup(item.next)) {
      waiting += 1;
    }
  }
  const { trust } = question.setup;
  return { repo, head: headOf(repo, waiting), title: question.question, evidence: question.evidence, rows, noTests, waiting, trust: trust !== false };
}
