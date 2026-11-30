/**
 * The flows and My defaults the fake engine shows (`FixtureTransport`, user-flow P6 Task 1, Ruling P5-R43): the
 * engine's own views, read from `fixtures/flow-views.json`, which the engine's test `domain::flow::tests` holds equal
 * to `flow::flows_of` and `flow::my_defaults_view`. Data only: no rule of the flows is restated in `ui/src/transport/`.
 *
 * A fixture's views are its case's: the case whose docs are the fixture's `flows` and `myDefaults` docs, or the
 * defaults when it has none. A docs set with no case is an error that says so: the case is added to the file and the
 * engine's test writes its views (`JARVIS_BLESS_FLOW_VIEWS=1`).
 */
import golden from "../../../fixtures/flow-views.json" with { type: "json" };
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { MyDefaultsView } from "../protocol/generated/MyDefaultsView";
import type { RepoFlows } from "../protocol/generated/RepoFlows";
import { byTaking } from "../model/question";

/** The flows views a fake engine shows: each repository a doc names, any other repository, and My defaults. */
export type FixtureFlows = { repos: Record<string, RepoFlows>; other: RepoFlows; myDefaults: MyDefaultsView };

/** A case: its docs, the views over them by name, and the flow files it holds accepted (a case with them is found only by name). */
type Case = { inbox: InboxEntry[]; repoFlows: Record<string, string>; otherRepos: string; myDefaults: string; flowFiles?: unknown };

/** A view as the file writes it: a default whole, any other as its changes from its default, each `[path, value]`. */
type Written = { base: string; set: [(string | number)[], unknown][] } | Record<string, unknown>;

type Golden = { defaults: { repoFlows: string; myDefaults: string }; cases: Record<string, Case>; views: Record<string, Written> };

const GOLDEN = golden as unknown as Golden;

/** `value` with `value` at `path` (the last key past a list's end adds an item); the whole value for an empty path. */
function setAt(value: unknown, path: readonly (string | number)[], to: unknown): unknown {
  if (path.length === 0) {
    return to;
  }
  let parent = value as Record<string | number, unknown>;
  for (const key of path.slice(0, -1)) {
    parent = parent[key] as Record<string | number, unknown>;
  }
  parent[path.at(-1)!] = to;
  return value;
}

/** A fresh copy of the view the file names `name`: its default with its changes set. */
function view<T>(name: string): T {
  const found = GOLDEN.views[name];
  if (found === undefined) {
    throw new Error(`fixtures/flow-views.json has no view ${name}`);
  }
  if (typeof found.base !== "string") {
    return structuredClone(found) as T;
  }
  const { base, set } = found as { base: string; set: [(string | number)[], unknown][] };
  return set.reduce<unknown>((shown, [path, to]) => setAt(shown, path, structuredClone(to)), view<unknown>(base)) as T;
}

/** A repository's flows with no `flows` doc: the engine's five built-in flows, no label rule, no flow file. */
export function defaultRepoFlows(): RepoFlows {
  return view<RepoFlows>(GOLDEN.defaults.repoFlows);
}

/** My defaults with no `myDefaults` doc, as the engine shows them. */
export function defaultMyDefaults(): MyDefaultsView {
  return view<MyDefaultsView>(GOLDEN.defaults.myDefaults);
}

/** The views of the case `name`. */
export function flowCase(name: string): FixtureFlows {
  const found = GOLDEN.cases[name];
  if (found === undefined) {
    throw new Error(`fixtures/flow-views.json has no case ${name}`);
  }
  return {
    repos: Object.fromEntries(Object.entries(found.repoFlows).map(([repo, named]) => [repo, view<RepoFlows>(named)])),
    other: view<RepoFlows>(found.otherRepos),
    myDefaults: view<MyDefaultsView>(found.myDefaults),
  };
}

/** `value` as JSON with each object's keys in order, so two docs compare whatever order their fields were written in. */
function canonical(value: unknown): string {
  if (Array.isArray(value)) {
    return `[${value.map(canonical).join(",")}]`;
  }
  if (value !== null && typeof value === "object") {
    return `{${Object.entries(value)
      .filter(([, field]) => field !== undefined)
      .toSorted(([left], [right]) => (left < right ? -1 : left > right ? 1 : 0))
      .map(([key, field]) => `${JSON.stringify(key)}:${canonical(field)}`)
      .join(",")}}`;
  }
  return JSON.stringify(value);
}

/**
 * The `flows` and `myDefaults` docs of `inbox` in the order the engine took them, as one comparable text: what each
 * doc holds, not its id or its times, so a doc the HUD minted (its id random, its time the clock's) finds its case.
 */
function docsKey(inbox: Iterable<InboxEntry>): { key: string; docs: InboxEntry[] } {
  const docs = [...inbox].filter((entry) => entry.kind === "flows" || entry.kind === "myDefaults").toSorted(byTaking);
  const held = docs.map((doc) => Object.fromEntries(Object.entries(doc).filter(([field]) => field !== "id" && field !== "at" && field !== "doneAt")));
  return { key: canonical(held), docs };
}

/** The name of the case whose docs are `inbox`'s `flows` and `myDefaults` docs; null when it has none of them. */
export function caseOf(inbox: Iterable<InboxEntry>): string | null {
  const { key, docs } = docsKey(inbox);
  if (docs.length === 0) {
    return null;
  }
  const found = Object.entries(GOLDEN.cases).find(([, each]) => each.flowFiles === undefined && docsKey(each.inbox).key === key);
  if (found === undefined) {
    const ids = docs.map((doc) => doc.id).join(", ");
    throw new Error(`no case of fixtures/flow-views.json holds the docs ${ids}: add one, then run the engine's flow tests with JARVIS_BLESS_FLOW_VIEWS=1. The docs: ${canonical(docs)}`);
  }
  return found[0];
}

/** The views the engine shows over `inbox`'s `flows` and `myDefaults` docs: its case's, or the defaults. */
export function flowViewsOf(inbox: Iterable<InboxEntry>): FixtureFlows {
  const name = caseOf(inbox);
  return name === null ? { repos: {}, other: defaultRepoFlows(), myDefaults: defaultMyDefaults() } : flowCase(name);
}
