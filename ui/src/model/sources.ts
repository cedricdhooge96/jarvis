/**
 * A batch's source as New batch reads it (board 4.3, D13): the five source cards, the line typed in the source's field
 * read as the wire's `Source` (`parseSource`), and the name a batch gets from its source (`sourceName`). It replaced
 * the start screen's scope (`scope.ts`, user-flow P3 Task 14). What Jarvis understood of a source is the engine's
 * `source.preview`. Pure: no DOM, no I/O.
 *
 * The shapes a line reads as:
 *
 *   iteration  owner/number, a board link                       my current iteration of the board
 *   epic       owner/repo#n, an issue link                       the issue and its sub-issues
 *   label      label:L in owner/repo, milestone "M" in owner/repo, an issues link with a search
 *   view       owner/number view n [filter], a view link
 *   list       owner/repo#4 #7 other/repo#12, issue links
 */
import type { Source } from "../protocol/generated/Source";

/** The board filter of "My iteration": the current iteration, assigned to me. */
export const MY_ITERATION = "iteration:@current assignee:@me";

/** A source card: one per source kind. */
export type SourceKind = Source["type"];

export type SourceCard = { kind: SourceKind; title: string; detail: string; field: string; placeholder: string };

/** Board 4.3's source cards, in its order and words: what each asks for in its one field. */
export const SOURCE_CARDS: readonly SourceCard[] = [
  { kind: "iteration", title: "My iteration", detail: "A board iteration, assigned to me", field: "Board", placeholder: "acme/6 or a board link" },
  { kind: "epic", title: "Epic, start to end", detail: "Every sub-issue; the epic closes last", field: "Epic", placeholder: "acme/demo#40 or a link" },
  { kind: "label", title: "Label or milestone", detail: "Open issues with a label or milestone", field: "Label or milestone", placeholder: "label:bug in acme/demo, or a link" },
  { kind: "view", title: "Board view", detail: "A saved view, with a filter", field: "Board view", placeholder: "acme/6 view 3 label:bug, or a view link" },
  { kind: "list", title: "Hand-picked", detail: "A list of issues", field: "Issues", placeholder: "acme/demo#4 #7, or issue links" },
];

/** What a typed line reads as: the source it names, or why it names none (both null for an empty line). */
export type SourceParse = { source: Source | null; error: string | null };

/** The engine's words for a line that is no source (`source.preview`, P3 Task 8): what it read, then what it needs. */
const GIVE = "Give an issue, an epic, a board link or a label.";

const REF = /^([\w.-]+\/[\w.-]+)#(\d+)$/;
const SHORT_REF = /^#(\d+)$/;
const REPO = /^[\w.-]+\/[\w.-]+$/;
const PROJECT = /^([\w.-]+)\/(\d+)$/;
const ISSUE_URL = /^https?:\/\/github\.com\/([\w.-]+\/[\w.-]+)\/(?:issues|pull)\/(\d+)\/?(?:[#?].*)?$/;
const PROJECT_URL = /^https?:\/\/github\.com\/(?:orgs|users)\/([\w.-]+)\/projects\/(\d+)(?:\/views\/(\d+))?\/?(?:\?(.*))?$/;
const ISSUES_URL = /^https?:\/\/github\.com\/([\w.-]+\/[\w.-]+)\/issues\/?(?:\?(.*))?$/;

function done(source: Source): SourceParse {
  return { source, error: null };
}

function queryParam(search: string | undefined, name: string): string {
  return new URLSearchParams(search ?? "").get(name) ?? "";
}

/** A board's iteration: the filter given, else my current one (the only iteration card is My iteration). */
function iteration(project: string, filter: string): Source {
  return { type: "iteration", project, query: filter || MY_ITERATION };
}

/** Issue refs from words (owner/repo#n, #n after a ref, issue links); null when a word is none of them. */
function refsOf(words: readonly string[]): string[] | null {
  const refs: string[] = [];
  let repo: string | null = null;
  for (const word of words) {
    const ref = REF.exec(word) ?? ISSUE_URL.exec(word);
    const short = SHORT_REF.exec(word);
    if (ref) {
      repo = ref[1] ?? null;
      refs.push(`${ref[1]}#${Number(ref[2])}`);
    } else if (short && repo) {
      refs.push(`${repo}#${Number(short[1])}`);
    } else {
      return null;
    }
  }
  return [...new Set(refs)];
}

/** A board or issues link; null for another link. A board link with no view on the view card needs its view. */
function linkSource(url: string, card: SourceKind): Source | "no view" | null {
  const project = PROJECT_URL.exec(url);
  if (project) {
    const [, owner, number, viewText, search] = project;
    const filter = queryParam(search, "filterQuery");
    if (viewText !== undefined) {
      return { type: "view", project: `${owner}/${number}`, view: Number(viewText), ...(filter && { query: filter }) };
    }
    return card === "view" ? "no view" : iteration(`${owner}/${number}`, filter);
  }
  const issues = ISSUES_URL.exec(url);
  if (issues?.[1]) {
    const search = queryParam(issues[2], "q");
    return { type: "label", repo: issues[1], ...(search && { search }) };
  }
  return null;
}

/** `label:L in owner/repo`, `milestone "M" in owner/repo`, `owner/repo label:L`, quotes around a value with spaces. */
function labelSource(text: string): Source | "no repo" | null {
  const repo = /(?:^|\s)in\s+([\w.-]+\/[\w.-]+)\s*$/.exec(text)?.[1] ?? /^([\w.-]+\/[\w.-]+)\s+/.exec(text)?.[1];
  const label = /\blabel:(?:"([^"]+)"|(\S+))/.exec(text);
  const milestone = /\bmilestone(?::|\s+)(?:"([^"]+)"|(\S+))/.exec(text);
  if (!label && !milestone) {
    return null;
  }
  if (!repo || !REPO.test(repo)) {
    return "no repo";
  }
  const labelName = label && (label[1] ?? label[2]);
  const milestoneName = milestone && (milestone[1] ?? milestone[2]);
  return { type: "label", repo, ...(labelName && { label: labelName }), ...(milestoneName && { milestone: milestoneName }) };
}

/** What the line needs, after "Not a source: <the line>." */
function needs(text: string, need: string): SourceParse {
  return { source: null, error: `Not a source: ${text}. ${need}` };
}

/**
 * The source a typed line or a pasted link names, read as New batch's field reads it. `card` is the picked card: it
 * decides what a bare ref means (an epic on the epic card, a list elsewhere); a bare board is my iteration, except on
 * the view card, where it needs its view. A keyword or a link wins over the card.
 */
export function parseSource(line: string | null | undefined, card: SourceKind): SourceParse {
  const text = String(line ?? "").trim().replace(/\s+/g, " ");
  if (!text) {
    return { source: null, error: null };
  }
  const words = text.split(" ");
  if (words.length === 1 && /^https?:/.test(text)) {
    const linked = linkSource(text, card);
    if (linked === "no view") {
      return needs(text, "Add the view: owner/number view n.");
    }
    if (linked) {
      return done(linked);
    }
  }
  const keyword = (words[0] ?? "").toLowerCase();
  if (keyword === "epic") {
    const refs = refsOf(words.slice(1));
    const [ref] = refs ?? [];
    return refs?.length === 1 && ref ? done({ type: "epic", ref }) : needs(text, "An epic is one issue: owner/repo#n.");
  }
  const mine = /^(?:my\s+)?iteration\s+(\S+)$/i.exec(text);
  if (mine) {
    const project = PROJECT.exec(mine[1] ?? "");
    const linked = !project && linkSource(mine[1] ?? "", "iteration");
    if (linked && linked !== "no view") {
      return done(linked);
    }
    return project ? done(iteration(`${project[1]}/${project[2]}`, "")) : needs(text, "A board is owner/number.");
  }
  const view = /^([\w.-]+\/\d+)\s+view\s+(\d+)(?:\s+(.+))?$/i.exec(text);
  if (view?.[1] && view[2]) {
    return done({ type: "view", project: view[1], view: Number(view[2]), ...(view[3] && { query: view[3] }) });
  }
  const labelled = labelSource(text);
  if (labelled === "no repo") {
    return needs(text, "Name the repository: … in owner/repo.");
  }
  if (labelled) {
    return done(labelled);
  }
  const refs = refsOf(words);
  if (refs?.length) {
    const [ref] = refs;
    return card === "epic" && refs.length === 1 && ref ? done({ type: "epic", ref }) : done({ type: "list", refs });
  }
  const first = words[0] ?? "";
  if (PROJECT.test(first)) {
    if (card === "view") {
      return needs(text, "Add the view: owner/number view n.");
    }
    return done(iteration(first, words.slice(1).join(" ")));
  }
  if (REPO.test(text)) {
    return needs(text, card === "epic" ? "Add the issue number: owner/repo#n." : 'Add label:… or milestone "…" to the repository.');
  }
  return needs(text, GIVE);
}

/** The issue number of `owner/repo#n`: "#n". */
function numberOf(ref: string): string {
  return `#${ref.split("#")[1] ?? ""}`;
}

/** The name a batch takes from its source until the user names it: a few words, as board 4.3's "epic #40". */
export function sourceName(source: Source): string {
  switch (source.type) {
    case "iteration":
      return source.query === MY_ITERATION ? "my iteration" : `board ${source.project}`;
    case "epic":
      return `epic ${numberOf(source.ref)}`;
    case "label":
      return source.label !== undefined
        ? `label ${source.label}`
        : source.milestone !== undefined
          ? `milestone ${source.milestone}`
          : source.search !== undefined
            ? `"${source.search}"`
            : "open issues";
    case "view":
      return `view ${source.view}`;
    case "list":
      return source.refs.length === 1 ? `issue ${numberOf(source.refs[0] ?? "")}` : `${source.refs.length} issues`;
  }
}
