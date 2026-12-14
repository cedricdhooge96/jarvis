/**
 * A batch's source as New batch reads it (board 4.3, D13): the five source cards and the Reviews card of board R.1, the line typed in the source's field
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
 *
 * Whose issues a board source takes (issue #12): my iteration keeps `assignee:@me`, over a view or a filter too, unless
 * the filter names an assignee; the Board view card's "Only issues assigned to me" (on by default) adds it to a view's
 * filter the same way. A batch's name says it (`assigneeWords`), "all assignees" when the filter names none.
 */
import type { Batch } from "../protocol/generated/Batch";
import type { BatchId } from "../protocol/generated/BatchId";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { Source } from "../protocol/generated/Source";
import type { SourcePreview } from "../protocol/generated/SourcePreview";

/** The board filter of "My iteration": the current iteration, assigned to me. */
export const MY_ITERATION = "iteration:@current assignee:@me";

/** The filter term that keeps a board's issues to mine. */
export const ASSIGNED_TO_ME = "assignee:@me";

/** The words of a board filter that names no assignee. */
export const ALL_ASSIGNEES = "all assignees";

/** A board filter's terms: its words, a double-quoted value with its spaces one word (`label:"needs review"`). */
function filterTerms(filter: string): string[] {
  return filter.match(/(?:"[^"]*"?|\S)+/g) ?? [];
}

/** Whether a board filter names an assignee: `assignee:`, `-assignee:`, `no:assignee` or `has:assignee` (a quoted value none). */
export function namesAnAssignee(filter: string): boolean {
  return filterTerms(filter).some((term) => /^-?assignee:/i.test(term) || /^(?:no|has):assignee$/i.test(term));
}

/** `filter` keeping my issues: `assignee:@me` added unless it names an assignee. */
function withMine(filter: string): string {
  return namesAnAssignee(filter) ? filter : [filter, ASSIGNED_TO_ME].filter(Boolean).join(" ");
}

/**
 * Whom a board filter takes issues of, as the engine's `board::assignee_words` says it: "assigned to <logins>" (`@me`
 * read "me"), "no assignee", "not assigned to <logins>", else "all assignees".
 */
export function assigneeWords(filter: string | null | undefined): string {
  const terms = filterTerms(filter ?? "");
  const values = (qualifier: string) =>
    terms
      .filter((term) => term.startsWith(qualifier))
      .flatMap((term) => term.slice(qualifier.length).split(","))
      .filter((login) => login !== "")
      .map((login) => (login.toLowerCase() === "@me" ? "me" : login.replace(/^"|"$/g, "")));
  const assigned = values("assignee:");
  if (assigned.length > 0) {
    return `assigned to ${assigned.join(", ")}`;
  }
  if (terms.some((term) => term.toLowerCase() === "no:assignee")) {
    return "no assignee";
  }
  const not = values("-assignee:");
  return not.length > 0 ? `not assigned to ${not.join(", ")}` : ALL_ASSIGNEES;
}

/** Whom a board source (an iteration or a view) takes issues of; null for any other source. */
export function sourceAssignees(source: Source): string | null {
  return source.type === "iteration" || source.type === "view" ? assigneeWords(source.query) : null;
}

/** A source card: one per source kind. */
export type SourceKind = Source["type"];

/** `field` is null for a card whose source needs no line: the Reviews search is the user's own requests. */
export type SourceCard = { kind: SourceKind; title: string; detail: string; field: string | null; placeholder: string };

/** Board 4.3's source cards, then board R.1's sixth, in their order and words: what each asks for in its one field. */
export const SOURCE_CARDS: readonly SourceCard[] = [
  { kind: "iteration", title: "My iteration", detail: "A board iteration, assigned to me", field: "Board", placeholder: "acme/6 or a board link" },
  { kind: "epic", title: "Epic, start to end", detail: "Every sub-issue; the epic closes last", field: "Epic", placeholder: "acme/demo#40 or a link" },
  { kind: "label", title: "Label or milestone", detail: "Open issues with a label or milestone", field: "Label or milestone", placeholder: "label:bug in acme/demo, or a link" },
  { kind: "view", title: "Board view", detail: "A saved view, with a filter", field: "Board view", placeholder: "acme/6 view 3 label:bug, or a view link" },
  { kind: "list", title: "Hand-picked", detail: "A list of issues", field: "Issues", placeholder: "acme/demo#4 #7, or issue links" },
  { kind: "reviews", title: "PRs that request my review", detail: "Open PRs that ask you or your teams for a review", field: null, placeholder: "" },
];

/**
 * Whether a Reviews batch is open, as the engine's `reviews_batch_refusal` counts it: a booting or open batch of the
 * source, or a `newBatch` doc of it not taken yet. The engine refuses a second one, so New batch does not offer it.
 */
export function reviewsBatchOpen(batches: Readonly<Partial<Record<BatchId, Batch>>>, inbox: readonly InboxEntry[]): boolean {
  const live = Object.values(batches).some((batch) => batch?.source.type === "reviews" && (batch.state === "open" || batch.state === "booting"));
  return live || inbox.some((doc) => doc.kind === "newBatch" && doc.source.type === "reviews" && doc.doneAt === null);
}

/** The source cards New batch offers: every card, but the Reviews card while a Reviews batch is open (board R.1). */
export function sourceCards(reviewsOpen: boolean): readonly SourceCard[] {
  return reviewsOpen ? SOURCE_CARDS.filter((card) => card.kind !== "reviews") : SOURCE_CARDS;
}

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

/**
 * A board's iteration, over its view when one is given: the filter given, keeping `assignee:@me` (issue #12), else my
 * current one (the only iteration card is My iteration).
 */
function iteration(project: string, filter: string, view?: number): Source {
  return { type: "iteration", project, ...(view === undefined ? {} : { view }), query: filter ? withMine(filter) : MY_ITERATION };
}

/** A saved view, its filter with `assignee:@me` while only mine is on (issue #12); the My iteration card's is my iteration over it. */
function viewSource(project: string, view: number, filter: string, card: SourceKind, onlyMine: boolean): Source {
  if (card === "iteration") {
    return iteration(project, filter, view);
  }
  const query = onlyMine ? withMine(filter) : filter;
  return { type: "view", project, view, ...(query && { query }) };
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
function linkSource(url: string, card: SourceKind, onlyMine: boolean): Source | "no view" | null {
  const project = PROJECT_URL.exec(url);
  if (project) {
    const [, owner, number, viewText, search] = project;
    const filter = queryParam(search, "filterQuery");
    if (viewText !== undefined) {
      return viewSource(`${owner}/${number}`, Number(viewText), filter, card, onlyMine);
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
 * the view card, where it needs its view; a view on the My iteration card is my iteration over that view. A keyword or a
 * link wins over the card. `onlyMine` is the Board view card's "Only issues assigned to me" (issue #12, on by default):
 * a view's filter gets `assignee:@me` unless it names an assignee.
 */
export function parseSource(line: string | null | undefined, card: SourceKind, onlyMine = true): SourceParse {
  const text = String(line ?? "").trim().replace(/\s+/g, " ");
  if (!text) {
    return { source: null, error: null };
  }
  const words = text.split(" ");
  if (words.length === 1 && /^https?:/.test(text)) {
    const linked = linkSource(text, card, onlyMine);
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
    const linked = !project && linkSource(mine[1] ?? "", "iteration", onlyMine);
    if (linked && linked !== "no view") {
      return done(linked);
    }
    return project ? done(iteration(`${project[1]}/${project[2]}`, "")) : needs(text, "A board is owner/number.");
  }
  const view = /^([\w.-]+\/\d+)\s+view\s+(\d+)(?:\s+(.+))?$/i.exec(text);
  if (view?.[1] && view[2]) {
    return done(viewSource(view[1], Number(view[2]), view[3] ?? "", card, onlyMine));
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

/**
 * The name a batch takes from its source until the user names it: a few words, as board 4.3's "epic #40". A board's
 * says whose issues it takes when it is not my iteration (issue #12): "view 2 · all assignees".
 */
export function sourceName(source: Source): string {
  switch (source.type) {
    case "iteration":
      if (source.query === MY_ITERATION) {
        return source.view === undefined ? "my iteration" : `my iteration · view ${source.view}`;
      }
      return `board ${source.project} · ${assigneeWords(source.query)}`;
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
      return `view ${source.view} · ${assigneeWords(source.query)}`;
    case "list":
      return source.refs.length === 1 ? `issue ${numberOf(source.refs[0] ?? "")}` : `${source.refs.length} issues`;
    case "reviews":
      // Board R.1's name, the engine's `Source::label`: the batch is the one Reviews batch, not a few words of a query.
      return "Reviews";
  }
}

/** One PR of the Reviews preview as board R.1 lists it; `key` is its full `owner/repo#n`, as `pr` drops the owner. */
export type ReviewsPreviewRow = { key: string; pr: string; title: string; author: string };

/** The Reviews source's preview as board R.1 shows it under its Read caption. */
export type ReviewsPreview = {
  /** "27 PRs request your review, in 4 repositories". */
  line: string;
  rows: ReviewsPreviewRow[];
  /** "+ 22 more. 2 draft PRs get no row until they are marked ready."; null with neither. */
  more: string | null;
};

/** `n` and the word for one, else `many`. */
function counted(n: number, one: string, many: string): string {
  return `${n} ${n === 1 ? one : many}`;
}

/**
 * The Reviews preview of `preview` (the engine's `repos`, `drafts` and `rows`), or null for another source's, which
 * has none of them; `shown` cuts its rows (board R.1's phone shows 3), the rest counted. A PR is named by its repository's short name, as on the Reviews start card: the list spans
 * repositories, and the owner is the same on each line.
 */
export function reviewsPreviewOf(preview: SourcePreview, shown = Infinity): ReviewsPreview | null {
  if (preview.repos === undefined || preview.drafts === undefined) {
    return null;
  }
  const rows = (preview.rows ?? []).slice(0, shown).map(({ repo, number, title, author }) => ({
    key: `${repo}#${number}`,
    pr: `${repo.split("/").at(-1) ?? repo} #${number}`,
    title,
    author: author.replace(/\[bot\]$/, ""),
  }));
  const rest = (preview.count ?? 0) - rows.length;
  const drafts = preview.drafts === 0 ? null : preview.drafts === 1 ? "1 draft PR gets no row until it is marked ready." : `${preview.drafts} draft PRs get no row until they are marked ready.`;
  const more = [rest > 0 ? `+ ${rest} more.` : null, drafts].filter((part) => part !== null).join(" ");
  return { line: `${preview.understood}, in ${counted(preview.repos, "repository", "repositories")}`, rows, more: more === "" ? null : more };
}
