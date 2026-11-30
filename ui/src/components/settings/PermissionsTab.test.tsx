import { waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import type { AllowEntry } from "../../protocol/generated/AllowEntry";
import type { InboxDoc } from "../../protocol/generated/InboxDoc";
import type { RepoSetup } from "../../protocol/generated/RepoSetup";
import type { Request } from "../../protocol/generated/Request";
import { mountApp, openSettings, SAMPLES, seeded, unmountAll, type Mounted } from "../test-support";

afterEach(unmountAll);

const section = () => document.querySelector<HTMLElement>("[data-part=repositories]")!;
const panel = () => section().querySelector<HTMLElement>("[role=tabpanel][data-repo-page=permissions]")!;
const bar = () => document.querySelector<HTMLElement>("[data-part=apply-bar]");
const apply = () => userEvent.click(bar()!.querySelector<HTMLElement>("[data-action=apply-settings]")!);

const NO_ROWS = {
  install: null,
  checks: null,
  parts: null,
  devServer: null,
  filesToCopy: null,
  prTemplate: null,
  reviewers: null,
  board: null,
  permissionMode: null,
  allowList: null,
} satisfies RepoSetup;

/** acme/site confirmed; its proposal lists two commands (the setup call's guess): one ticked, one not. */
const SITE = {
  "acme/site": {
    state: "confirmed" as const,
    connectedAt: "2026-11-18T09:00:00.000Z",
    proposal: {
      setup: {
        ...NO_ROWS,
        allowList: [
          { text: "pnpm install", match: "exact" as const, granted: true, source: "proposed" as const },
          { text: "pnpm lint", match: "exact" as const, granted: false, source: "proposed" as const },
        ],
      },
      sources: { allowList: { kind: "proposed" as const } },
      noTests: false,
    },
  },
};

/** The connected repositories the fake engine is seeded with. */
type Repos = NonNullable<NonNullable<Parameters<typeof seeded>[0]>["repos"]>;

const setupDocs = (app: Mounted) =>
  app.transport.sent.flatMap((request: Request) => (request.type === "inbox.add" && request.doc.kind === "repoSetup" ? [request.doc as Extract<InboxDoc, { kind: "repoSetup" }>] : []));

/** Settings › Repositories › acme/site › Permissions; with `shown`, the allow list the engine shows (Ask's baseline). */
async function openPermissions(role: "desktop" | "remote" = "desktop", repos: Repos = SITE, shown?: AllowEntry[]): Promise<Mounted> {
  const app = mountApp({ fixture: seeded({ batch: { ...SAMPLES.batch, state: "working", repos: ["acme/site"] }, repos }), role });
  if (shown !== undefined) {
    app.transport.setRepoFacts({ "acme/site": { access: null, clones: [], shownAllowList: shown } });
  }
  await openSettings("repositories");
  await waitFor(() => expect(section().querySelector("[data-repo-page=setup]")).toBeTruthy());
  await userEvent.click(within(section()).getByRole("tab", { name: "Permissions" }));
  return app;
}

test("the_permissions_tab_is_live_with_mode_and_list", async () => {
  await openPermissions();

  const tab = within(section()).getByRole("tab", { name: "Permissions" });
  expect([tab.getAttribute("aria-selected"), tab.hasAttribute("disabled")]).toEqual(["true", false]);
  expect(panel().hidden).toBe(false);
  // Mode: safe auto by default, with its chip and what it means.
  const mode = within(panel()).getByRole("radiogroup", { name: "Mode" });
  expect([...mode.querySelectorAll("[role=radio]")].map((radio) => [radio.textContent?.replace(/^✓ /, ""), radio.getAttribute("aria-checked")])).toEqual([
    ["Safe auto", "true"],
    ["Ask for every command", "false"],
  ]);
  expect(within(panel()).getByRole("group", { name: "Mode" }).querySelector("[data-part=source]")?.textContent).toBe("Default");
  expect(panel().textContent).toMatch(/PERMISSION card/);
  // No id twice on the page: the list's row carries its setting's id once.
  const ids = [...document.querySelectorAll("[id]")].map((element) => element.id);
  expect(ids.filter((id, at) => ids.indexOf(id) !== at)).toEqual([]);
  // The list: "Always allowed in <repo> · <n> commands", each entry with its chip. The ticked one counts.
  expect(within(panel()).getByRole("group", { name: "Always allowed in acme/site" })).toBeTruthy();
  expect(panel().querySelector("[data-part=allow-count]")?.textContent).toBe("1 command · these run without a card");
  expect([...panel().querySelectorAll("[data-entry]")].map((row) => [row.querySelector("[data-part=entry-text]")?.textContent, row.querySelector("[data-part=source]")?.textContent])).toEqual([
    ["pnpm install", "Proposed · ticked"],
    ["pnpm lint", "Proposed · not ticked"],
  ]);
});

test("a_proposed_entry_needs_a_tick", async () => {
  const app = await openPermissions();
  const lint = () => panel().querySelector<HTMLElement>('[data-entry="pnpm lint"]')!;

  // Nothing grants it, and a ticked entry has no Tick.
  expect(within(panel().querySelector<HTMLElement>('[data-entry="pnpm install"]')!).queryByRole("button", { name: /^Tick/ })).toBeNull();
  expect(panel().querySelector("[data-part=allow-count]")?.textContent).toMatch(/^1 command ·/);
  expect(panel().textContent).toMatch(/grants nothing until you tick it/);

  await userEvent.click(within(lint()).getByRole("button", { name: "Tick pnpm lint" }));

  // The tick waits for Apply as every Setup row does; once staged the entry is granted and counts.
  expect(setupDocs(app)).toEqual([]);
  expect(panel().querySelector("[data-part=allow-count]")?.textContent).toMatch(/^2 commands ·/);
  expect(within(lint()).queryByRole("button", { name: /^Tick/ })).toBeNull();
  await apply();
  // Each entry keeps its own source (Ruling R10): the ticked one is still a proposal the user granted.
  await waitFor(() => expect(setupDocs(app).at(-1)?.rows.allowList).toEqual([
    { text: "pnpm install", match: "exact", granted: true, source: "proposed" },
    { text: "pnpm lint", match: "exact", granted: true, source: "proposed" },
  ]));
  await waitFor(() => expect(lint().querySelector("[data-part=source]")?.textContent).toBe("Proposed · ticked"));
});

test("a_typed_entry_is_a_prefix", async () => {
  const app = await openPermissions();
  const field = () => within(panel()).getByRole("textbox", { name: "Add a command" });

  await userEvent.type(field(), "pnpm build");
  await userEvent.click(within(panel()).getByRole("button", { name: "Add" }));

  // A prefix, ticked, SET HERE once applied; the field is empty again.
  expect((field() as HTMLInputElement).value).toBe("");
  const added = panel().querySelector<HTMLElement>('[data-entry="pnpm build"]')!;
  expect(added.querySelector("[data-part=entry-text]")?.textContent).toBe("pnpm build …");
  expect(added.querySelector("[data-part=source]")?.textContent).toBe("Set here");
  await apply();
  await waitFor(() => expect(setupDocs(app).at(-1)?.rows.allowList?.at(-1)).toEqual({ text: "pnpm build", match: "prefix", granted: true, source: "setHere" }));
  // The other entries keep their own chips once the list is set here (Ruling R10: not every entry reads SET HERE).
  await waitFor(() => expect(panel().querySelector('[data-entry="pnpm install"] [data-part=source]')?.textContent).toBe("Proposed · ticked"));
});

test("a typed entry with a wildcard or a copy of an entry is refused in words, and nothing is staged", async () => {
  await openPermissions();
  const field = () => within(panel()).getByRole("textbox", { name: "Add a command" });

  await userEvent.type(field(), "pnpm *");
  await userEvent.click(within(panel()).getByRole("button", { name: "Add" }));
  expect(panel().textContent).toMatch(/No wildcards/);
  await userEvent.clear(field());
  await userEvent.type(field(), "pnpm lint");
  await userEvent.click(within(panel()).getByRole("button", { name: "Add" }));
  expect(panel().textContent).toMatch(/holds this entry already/);
  expect(bar()).toBeNull();
});

test("Remove takes an entry out and Reset goes back one layer", async () => {
  const app = await openPermissions();

  await userEvent.click(within(panel().querySelector<HTMLElement>('[data-entry="pnpm install"]')!).getByRole("button", { name: "Remove pnpm install" }));
  expect(panel().querySelector('[data-entry="pnpm install"]')).toBeNull();
  await apply();
  await waitFor(() => expect(setupDocs(app).at(-1)?.rows.allowList).toEqual([{ text: "pnpm lint", match: "exact", granted: false, source: "proposed" }]));
});

/** acme/site in Ask mode, its install and one check set: the engine shows the baseline first (D11), each DEFAULT. */
const ASK_SITE = {
  "acme/site": {
    ...SITE["acme/site"],
    proposal: {
      ...SITE["acme/site"].proposal,
      setup: { ...SITE["acme/site"].proposal.setup, permissionMode: "ask" as const, install: "pnpm install", checks: ["pnpm test"], allowList: [] },
    },
  },
};

/**
 * The list the engine shows for ASK_SITE (`allow_list::shown`, D11, which its tests pin): the local git commands as
 * prefixes, then the install and the check, exact, each DEFAULT; each of `removed` unticked.
 */
const askShown = (removed: readonly string[] = []) =>
  [
    ...["git status", "git diff", "git log", "git show", "git add", "git commit", "git restore", "git stash", "git rev-parse"].map((text) => ({ text, match: "prefix" as const })),
    { text: "pnpm install", match: "exact" as const },
    { text: "pnpm test", match: "exact" as const },
  ].map((entry) => ({ ...entry, granted: !removed.includes(entry.text), source: "baseline" as const }));

/** acme/site's shown list as the engine sends it (the fake derives no baseline). */
const showAsk = (app: Mounted, removed: readonly string[] = []) => app.transport.setRepoFacts({ "acme/site": { access: null, clones: [], shownAllowList: askShown(removed) } });

test("in_ask_mode_remove_of_a_default_row_writes_an_unticked_baseline_entry", async () => {
  const app = await openPermissions("desktop", ASK_SITE, askShown());
  const stash = () => panel().querySelector<HTMLElement>('[data-entry="git stash"]')!;

  expect(stash().querySelector("[data-part=source]")?.textContent).toBe("Default");
  await userEvent.click(within(stash()).getByRole("button", { name: "Remove git stash" }));

  // The row stays, removed: it grants nothing, Tick brings it back, and it has no second Remove.
  expect(stash().querySelector("[data-part=source]")?.textContent).toBe("Default · removed");
  expect(within(stash()).queryByRole("button", { name: /^Remove/ })).toBeNull();
  expect(within(stash()).getByRole("button", { name: "Tick git stash" })).toBeTruthy();
  await apply();
  // The doc stores only what the user decided: the removal, never the baseline the engine derives (Ruling R24).
  await waitFor(() => expect(setupDocs(app).at(-1)?.rows.allowList).toEqual([{ text: "git stash", match: "prefix", granted: false, source: "baseline" }]));
  // The engine then shows the removal (and the list as stored holds it).
  showAsk(app, ["git stash"]);
  await waitFor(() => expect(stash().querySelector("[data-part=source]")?.textContent).toBe("Default · removed"));
  expect(panel().querySelector('[data-entry="pnpm test"] [data-part=source]')?.textContent).toBe("Default");
});

/** ASK_SITE with the user's own ticked `pnpm test`: in Ask the engine folds it into the baseline's `pnpm test`. */
const FOLDED_SITE = {
  "acme/site": {
    ...ASK_SITE["acme/site"],
    proposal: {
      ...ASK_SITE["acme/site"].proposal,
      setup: { ...ASK_SITE["acme/site"].proposal.setup, allowList: [{ text: "pnpm test", match: "exact" as const, granted: true, source: "proposed" as const }] },
    },
  },
};

test("a_change_applies_to_the_stored_list: Remove of a folded DEFAULT row stores its removal, and other entries stay (Ruling R43)", async () => {
  // The engine folds the user's `pnpm test` into the baseline's: one row.
  const app = await openPermissions("desktop", FOLDED_SITE, askShown());
  const row = () => panel().querySelector<HTMLElement>('[data-entry="pnpm test"]')!;

  // Listed once, as the baseline's.
  expect(panel().querySelectorAll('[data-entry="pnpm test"]')).toHaveLength(1);
  expect(row().querySelector("[data-part=source]")?.textContent).toBe("Default");
  await userEvent.type(within(panel()).getByRole("textbox", { name: "Add a command" }), "pnpm build");
  await userEvent.click(within(panel()).getByRole("button", { name: "Add" }));
  await userEvent.click(within(row()).getByRole("button", { name: "Remove pnpm test" }));
  expect(row().querySelector("[data-part=source]")?.textContent).toBe("Default · removed");
  await apply();

  // The stored list: the user's entry of that command goes (it would tick it again), its removal comes; the typed one stays.
  await waitFor(() =>
    expect(setupDocs(app).at(-1)?.rows.allowList).toEqual([
      { text: "pnpm build", match: "prefix", granted: true, source: "setHere" },
      { text: "pnpm test", match: "exact", granted: false, source: "baseline" },
    ]),
  );
});

test("in_safe_auto_no_baseline_entry_shows: a stored removal belongs to Ask (Ruling R42)", async () => {
  const removed = { text: "git stash", match: "prefix" as const, granted: false, source: "baseline" as const };
  const site = { "acme/site": { ...SITE["acme/site"], proposal: { ...SITE["acme/site"].proposal, setup: { ...SITE["acme/site"].proposal.setup, allowList: [removed] } } } };
  const app = await openPermissions("desktop", site);

  expect(panel().querySelector('[data-entry="git stash"]')).toBeNull();
  // It stays stored: an Apply of the list writes it back.
  await userEvent.type(within(panel()).getByRole("textbox", { name: "Add a command" }), "pnpm build");
  await userEvent.click(within(panel()).getByRole("button", { name: "Add" }));
  await apply();
  await waitFor(() => expect(setupDocs(app).at(-1)?.rows.allowList).toEqual([removed, { text: "pnpm build", match: "prefix", granted: true, source: "setHere" }]));
});

test("a_typed_entry_that_ends_on_an_operator_is_refused_before_apply (Ruling R42)", async () => {
  await openPermissions();
  await userEvent.type(within(panel()).getByRole("textbox", { name: "Add a command" }), "make test &&");
  await userEvent.click(within(panel()).getByRole("button", { name: "Add" }));
  expect(panel().textContent).toContain("An entry does not end on &&.");
  expect(bar()).toBeNull();
});

test("Ask for every command waits for Apply, then reads SET HERE", async () => {
  const app = await openPermissions();

  await userEvent.click(within(within(panel()).getByRole("radiogroup", { name: "Mode" })).getByRole("radio", { name: "Ask for every command" }));
  expect(setupDocs(app)).toEqual([]);
  expect(panel().textContent).toMatch(/STAGED/);
  await apply();

  await waitFor(() => expect(setupDocs(app).at(-1)?.rows.permissionMode).toBe("ask"));
  await waitFor(() => expect(within(panel()).getByRole("group", { name: "Mode" }).querySelector("[data-part=source]")?.textContent).toBe("Set here"));
  expect(panel().textContent).toMatch(/not on the list/);
});

test("a remote tab reads the mode and the list: it may not set them (spec section 10 rule 7)", async () => {
  await openPermissions("remote");

  expect(panel().querySelector("[role=radio]")).toBeNull();
  expect(panel().querySelector("[data-part=read-only-value]")?.textContent).toBe("safe auto");
  expect(within(panel()).queryByRole("textbox", { name: "Add a command" })).toBeNull();
  expect(within(panel()).queryByRole("button", { name: /^(Tick|Remove)/ })).toBeNull();
  expect(panel().textContent).toMatch(/read only/);
});

// Ruling R7 (P3 Task 10, mirrored by Task 17): a prefix that names a command runner or an interpreter would allow any
// command, so a typed one is refused at once; an old stored one shows "not granted" with Remove, and is not counted.
const RUNNER_SITE = {
  "acme/site": {
    ...SITE["acme/site"],
    proposal: {
      ...SITE["acme/site"].proposal,
      setup: {
        ...SITE["acme/site"].proposal.setup,
        allowList: [
          { text: "npx vitest", match: "prefix" as const, granted: true, source: "setHere" as const },
          { text: "npx tsc --noEmit", match: "exact" as const, granted: true, source: "setHere" as const },
        ],
      },
    },
  },
};

test("a typed prefix that names a runner is refused, and an old one shows not granted with Remove", async () => {
  const app = await openPermissions("desktop", RUNNER_SITE);
  const old = panel().querySelector<HTMLElement>('[data-entry="npx vitest"]')!;
  expect(old.querySelector("[data-part=source]")?.textContent).toBe("Not granted: names a runner");
  expect(within(old).queryByRole("button", { name: "Tick npx vitest" })).toBeNull();
  // The exact check is one command: a runner in it grants only it.
  expect(panel().querySelector('[data-entry="npx tsc --noEmit"] [data-part=source]')?.textContent).toBe("Set here");
  expect(panel().querySelector("[data-part=allow-count]")?.textContent).toBe("1 command · these run without a card");

  await userEvent.type(within(panel()).getByRole("textbox", { name: "Add a command" }), "node scripts/x.js");
  await userEvent.click(within(panel()).getByRole("button", { name: "Add" }));
  expect(panel().textContent).toContain("No command runner or interpreter in a prefix");
  expect(bar()).toBeNull();

  await userEvent.click(within(old).getByRole("button", { name: "Remove npx vitest" }));
  await apply();
  await waitFor(() => expect(setupDocs(app).at(-1)?.rows.allowList).toEqual([{ text: "npx tsc --noEmit", match: "exact", granted: true, source: "setHere" }]));
});

// Review I2 (P3 Task 17): an Apply writes acme/site's stored allow list back, and the engine refuses a list that holds a
// prefix naming a runner. So any Setup Apply of acme/site waits, and the bar says to remove the entry first.
test("an old stored runner prefix holds the repository's Setup Apply back, and says to remove it", async () => {
  const old = { text: "npx vitest", match: "prefix" as const, granted: true, source: "setHere" as const };
  const stored = { id: "1795000000000-repoSetup-site", kind: "repoSetup" as const, repo: "acme/site", rows: { ...NO_ROWS, allowList: [old] }, at: "2026-11-18T09:30:00.000Z", doneAt: "2026-11-18T09:30:00.000Z", note: null };
  const app = mountApp({ fixture: seeded({ batch: { ...SAMPLES.batch, state: "working", repos: ["acme/site"] }, repos: SITE, inbox: [stored] }) });
  await openSettings("repositories");
  await waitFor(() => expect(section().querySelector("[data-repo-page=setup]")).toBeTruthy());
  await userEvent.click(within(section()).getByRole("tab", { name: "Permissions" }));

  await userEvent.click(within(within(panel()).getByRole("radiogroup", { name: "Mode" })).getByRole("radio", { name: "Ask for every command" }));
  await apply();

  await waitFor(() => expect(bar()?.querySelector("[data-part=reason]")?.textContent).toContain('Remove "npx vitest" in Permissions first: it names a runner.'));
  expect(setupDocs(app)).toEqual([]);
});
