import { screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test } from "vitest";
import "../../index.css";
import type { HostView } from "../../protocol/generated/HostView";
import type { InboxDoc } from "../../protocol/generated/InboxDoc";
import type { InboxEntry } from "../../protocol/generated/InboxEntry";
import type { Request } from "../../protocol/generated/Request";
import type { RemoteChange } from "../../protocol/generated/RemoteChange";
import { READ_ONLY_REPO_NOTE } from "../../model/role";
import { GATEWAY_OFF } from "../../transport/fixture";
import { LOCAL_HOST } from "../../transport/localHost";
import { SETUP_HELP } from "../../model/settings/setupRows";
import { atWindow, baselineOf, DESKTOP_WINDOW, mountApp, openSettings, SAMPLES, seeded, settingsDialog, unmountAll, type Mounted } from "../test-support";

afterEach(unmountAll);

const section = () => document.querySelector<HTMLElement>("[data-part=repositories]")!;
const pageOf = (page: string) => section().querySelector<HTMLElement>(`[role=tabpanel][data-repo-page=${page}]`)!;
const rowOf = (label: string) => within(pageOf("setup")).getByRole("group", { name: label });
const bar = () => document.querySelector<HTMLElement>("[data-part=apply-bar]");

/** acme/site confirmed with a proposal: the install and the checks found, the dev server proposed. */
const SITE = {
  "acme/site": {
    state: "confirmed" as const,
    connectedAt: "2026-11-18T09:00:00.000Z",
    proposal: {
      setup: {
        install: "pnpm install",
        checks: ["pnpm lint", "pnpm test"],
        parts: null,
        devServer: { command: "pnpm dev", port: 3000, workerPorts: 3010, startTimeoutSecs: 120 },
        filesToCopy: null,
        prTemplate: null,
        reviewers: null,
        board: null,
        permissionMode: null,
        allowList: null,
      },
      sources: {
        install: { kind: "found" as const, file: "pnpm-lock.yaml" },
        checks: { kind: "found" as const, file: ".github/workflows/ci.yml" },
        devServer: { kind: "proposed" as const },
      },
      noTests: false,
    },
  },
};

/** The repoSetup docs the HUD sent. */
const setupDocs = (app: Mounted) =>
  app.transport.sent.flatMap((request: Request) =>
    request.type === "inbox.add" && request.doc.kind === "repoSetup" ? [request.doc as Extract<InboxDoc, { kind: "repoSetup" }>] : [],
  );

/** Mounts a Run on acme/site and opens Settings' Repositories on it. */
async function openSite(): Promise<Mounted> {
  const app = mountApp({ fixture: seeded({ batch: { ...SAMPLES.batch, state: "working", repos: ["acme/site"] }, repos: SITE }) });
  await openSettings("repositories");
  await waitFor(() => expect(pageOf("setup")).toBeTruthy());
  return app;
}

test("every tab is live: Flows since user-flow P4, Machines since P5 Task 9", async () => {
  await openSite();
  const tabs = within(section().querySelector<HTMLElement>("[data-part=repo-page-tabs]")!).getAllByRole("tab");

  // Board 3.11's five tabs: Permissions since P2, Flows since P4, Machines since P5 (Decision D2).
  expect(tabs.map((tab) => [tab.textContent, tab.getAttribute("aria-selected"), tab.hasAttribute("disabled")])).toEqual([
    ["Setup", "true", false],
    ["Machines", "false", false],
    ["Flows", "false", false],
    ["Permissions", "false", false],
    ["Models", "false", false],
  ]);
});

test("the_setup_tab_has_no_moved_rows", async () => {
  await openSite();

  // Board 3.12's Setup: install, checks, dev server, PR template, reviewers, board words (and parts, files to copy).
  const labels = [...pageOf("setup").querySelectorAll<HTMLElement>("[data-part=setup-rows] > [role=group] [data-part=label]")].map((label) => label.textContent);
  expect(labels).toEqual(["Install", "Checks", "Dev server", "Reviewers", "Parts", "Files to copy", "PR template", "PR title pattern", "Checks on PR text", "PR footer", "Branch name pattern", "QA readiness check", "Server environment values", "QA needs a fixed port", "Production preview", "Board words"]);
  for (const moved of ["Merge", "Plan", "Your instructions", "Cherry-pick", "Design check", "Hand-off", "Review · step 9", "Follow and merge"]) {
    expect(within(pageOf("setup")).queryByRole("group", { name: moved }), moved).toBeNull();
  }
  // The moved rows link to the Flows tab, where their steps edit them.
  await userEvent.click(within(pageOf("setup")).getByRole("button", { name: "Merge, plan, review and the other steps: open Flows" }));
  await waitFor(() => expect(pageOf("flows").hidden).toBe(false));
});

test("every Setup row shows its value and its source chip; a check typed in reads SET HERE after Apply", async () => {
  const app = await openSite();
  const chipOf = (label: string) => rowOf(label).querySelector<HTMLElement>("[data-part=source]")!.textContent;

  expect(chipOf("Install")).toBe("Found · lockfile");
  expect(chipOf("Checks")).toBe("Found · CI file");
  expect(chipOf("Dev server")).toBe("Proposed");
  expect(chipOf("Reviewers")).toBe("Default");
  expect(within(rowOf("Install")).getByRole("textbox", { name: "Install" })).toHaveProperty("value", "pnpm install");
  expect(within(rowOf("Checks")).getAllByRole("textbox").map((field) => (field as HTMLInputElement).value)).toEqual(["pnpm lint", "pnpm test"]);
  // User-flow P4: the step-shaped rows and the five rules moved into the flows (the Flows tab, Task 13).
  expect(within(pageOf("setup")).queryByRole("group", { name: "Follow and merge" })).toBeNull();
  for (const moved of ["Merge", "Plan", "Your instructions", "Cherry-pick", "Design check", "Hand-off", "Review · step 9"]) {
    expect(within(pageOf("setup")).queryByRole("group", { name: moved }), moved).toBeNull();
  }

  await userEvent.click(within(rowOf("Checks")).getByRole("button", { name: "+ Add a check" }));
  await userEvent.type(within(rowOf("Checks")).getAllByRole("textbox")[2]!, "pnpm build");
  // Issue #5: the mark says what the row was in short, never the source its chip says; the whole list is its tooltip.
  const mark = rowOf("Checks").querySelector<HTMLElement>("[data-part=staged-mark]")!;
  expect(mark.textContent).toBe("STAGED · was 2 checks");
  expect(mark.querySelector("[title]")?.getAttribute("title")).toBe("pnpm lint · pnpm test");
  expect(setupDocs(app)).toEqual([]);

  await userEvent.click(bar()!.querySelector<HTMLElement>("[data-action=apply-settings]")!);

  await waitFor(() => expect(chipOf("Checks")).toBe("Set here"));
  expect(setupDocs(app).map((doc) => [doc.repo, doc.rows.checks])).toEqual([["acme/site", ["pnpm lint", "pnpm test", "pnpm build"]]]);
  // Reset goes back one layer: to the checks found in the CI file.
  await userEvent.click(within(rowOf("Checks")).getByRole("button", { name: "Reset Checks" }));
  await userEvent.click(bar()!.querySelector<HTMLElement>("[data-action=apply-settings]")!);
  await waitFor(() => expect(chipOf("Checks")).toBe("Found · CI file"));
  expect(setupDocs(app).at(-1)?.rows.checks).toBeNull();
});

// Issue #5: on the desktop the name, each field's text, the chip, Reset and Remove of a row share one baseline, and every
// field of the tab ends on one edge, however wide its row's chip and whether or not it has Reset or Remove.
test("the Setup rows line up: one baseline per row, one right edge for every field", async () => {
  await atWindow(DESKTOP_WINDOW, async () => {
    await openSite();
    await userEvent.type(within(rowOf("Checks")).getByRole("textbox", { name: "Check 1" }), " --quiet");
    const checks = rowOf("Checks");
    const field = baselineOf(within(checks).getByRole("textbox", { name: "Check 1" }));
    const offBy = (element: Element) => Math.abs(baselineOf(element) - field) <= 1;
    expect({
      label: offBy(checks.querySelector("[data-part=label]")!),
      chip: offBy(checks.querySelector("[data-part=source]")!),
      reset: offBy(within(checks).getByRole("button", { name: "Reset Checks" })),
      remove: offBy(within(checks).getByRole("button", { name: "Remove check 1" })),
    }).toEqual({ label: true, chip: true, reset: true, remove: true });
    const right = (row: string, name: string) => Math.round(within(rowOf(row)).getByRole("textbox", { name }).getBoundingClientRect().right);
    expect([right("Checks", "Check 1"), right("Checks", "Check 2"), right("Dev server", "Dev server start timeout, in seconds"), right("PR template", "PR template")]).toEqual(
      Array.from({ length: 4 }, () => right("Install", "Install")),
    );
  });
});

// Issue #9: the dev server's start timeout is a field of its own, after the port; a port typed in keeps it (the port's
// edit used to stage the command and the port alone, which dropped every other field of the server).
test("the dev server's start timeout is its own field, and a port typed in keeps it", async () => {
  const app = await openSite();
  const field = (name: string) => within(rowOf("Dev server")).getByRole("textbox", { name });

  expect(field("Dev server start timeout, in seconds")).toHaveProperty("value", "120 s");
  await userEvent.clear(field("Dev server start timeout, in seconds"));
  await userEvent.type(field("Dev server start timeout, in seconds"), "300");
  await userEvent.clear(field("Dev server port"));
  await userEvent.type(field("Dev server port"), "8280");
  expect(field("Dev server start timeout, in seconds")).toHaveProperty("value", "300");
  await userEvent.click(bar()!.querySelector<HTMLElement>("[data-action=apply-settings]")!);

  await waitFor(() => expect(setupDocs(app)).toHaveLength(1));
  expect(setupDocs(app)[0]!.rows.devServer).toEqual({ command: "pnpm dev", port: 8280, workerPorts: 8290, startTimeoutSecs: 300 });
});

test("the QA readiness check (issue #84) takes a path, a status and a saved session, and Apply sends them", async () => {
  const app = await openSite();
  const field = (name: string) => within(rowOf("QA readiness check")).getByRole("textbox", { name: `QA readiness check ${name}` });

  await userEvent.type(field("path"), "/api/me");
  await userEvent.type(field("status"), "200");
  await userEvent.type(field("session file"), ".auth/admin.json");
  await userEvent.type(field("step for a new session"), "npm run auth:save");
  await userEvent.click(bar()!.querySelector<HTMLElement>("[data-action=apply-settings]")!);

  await waitFor(() => expect(setupDocs(app)).toHaveLength(1));
  expect(setupDocs(app)[0]!.rows.qaReady).toEqual({ path: "/api/me", status: 200, session: { file: ".auth/admin.json", renew: "npm run auth:save" } });
});

test("the server environment values and the fixed QA port (issue #83) are staged, and Apply sends them", async () => {
  const app = await openSite();

  await userEvent.click(within(rowOf("Server environment values")).getByRole("button", { name: "+ Add a value" }));
  await userEvent.type(within(rowOf("Server environment values")).getByRole("textbox", { name: "Value 1" }), "BASE_URL=http://localhost:{{port}");
  await userEvent.type(within(rowOf("QA needs a fixed port")).getByRole("textbox", { name: "QA needs a fixed port" }), "3000");
  await userEvent.click(bar()!.querySelector<HTMLElement>("[data-action=apply-settings]")!);

  await waitFor(() => expect(setupDocs(app)).toHaveLength(1));
  expect(setupDocs(app)[0]!.rows.serverEnv).toEqual([{ name: "BASE_URL", value: "http://localhost:{port}" }]);
  expect(setupDocs(app)[0]!.rows.qaPort).toBe(3000);
});

test("a check with a quote is refused before Apply, in the engine's words", async () => {
  const app = await openSite();

  await userEvent.type(within(rowOf("Install")).getByRole("textbox", { name: "Install" }), " 'x'");

  expect(section().querySelector("[data-part=repo-reasons]")?.textContent).toContain("Install: the install: quotes are not supported");
  await userEvent.click(bar()!.querySelector<HTMLElement>("[data-action=apply-settings]")!);
  expect(setupDocs(app)).toEqual([]);
});

// Issue #11: a Mac's text field turned `--port` into `—port` and a Part's folder `visualization` into `Visualisation`.
test("a Setup row's fields get no spelling help, and a long dash typed is refused before Apply", async () => {
  const app = await openSite();
  const fields = within(pageOf("setup")).getAllByRole("textbox");
  expect(fields.length).toBeGreaterThan(3);
  for (const field of fields) {
    expect([field.getAttribute("spellcheck"), field.getAttribute("autocorrect"), field.getAttribute("autocapitalize")], field.getAttribute("aria-label") ?? field.id).toEqual(["false", "off", "off"]);
  }

  await userEvent.type(within(rowOf("Install")).getByRole("textbox", { name: "Install" }), " —frozen-lockfile");

  expect(section().querySelector("[data-part=repo-reasons]")?.textContent).toContain("Install: the install: a long dash: use two hyphens (--)");
  await userEvent.click(bar()!.querySelector<HTMLElement>("[data-action=apply-settings]")!);
  expect(setupDocs(app)).toEqual([]);
});

test("a command stored with a long dash says on its row that it needs a fix", async () => {
  const dashed = { "acme/site": { ...SITE["acme/site"], proposal: { ...SITE["acme/site"].proposal, setup: { ...SITE["acme/site"].proposal.setup, devServer: { command: "pnpm dev —port 3001", port: 3001, workerPorts: 3011, startTimeoutSecs: 30 } } } } };
  mountApp({ fixture: seeded({ batch: { ...SAMPLES.batch, state: "working", repos: ["acme/site"] }, repos: dashed }) });
  await openSettings("repositories");
  await waitFor(() => expect(pageOf("setup")).toBeTruthy());

  // Never changed by itself: the field shows it as stored, and the row says why it needs a fix.
  expect(within(rowOf("Dev server")).getByRole("textbox", { name: "Dev server command" })).toHaveProperty("value", "pnpm dev —port 3001");
  expect(rowOf("Dev server").querySelector("[data-part=stored-refusal]")?.textContent).toBe("Needs a fix: the dev server's command: a long dash: use two hyphens (--)");
  expect(rowOf("Install").querySelector("[data-part=stored-refusal]")).toBeNull();
});

test("the_models_tab_holds_the_floor_and_the_ceiling", async () => {
  await openSite();

  await userEvent.click(within(section()).getByRole("tab", { name: "Models" }));

  expect(pageOf("models").hidden).toBe(false);
  expect(pageOf("setup").hidden).toBe(true);
  // The rater's model, effort and access moved into step 2 in user-flow P4 (the Flows tab, Task 13).
  expect([...pageOf("models").querySelectorAll<HTMLElement>("[role=radiogroup][data-setting]")].map((group) => group.dataset["setting"])).toEqual(["workerFloor", "workerCeiling"]);
  expect([...pageOf("setup").querySelectorAll<HTMLElement>("[role=radiogroup][data-setting]")]).toEqual([]);
});

test("connect_lists_found_clones_with_set_up", async () => {
  const app = await openSite();
  const hosts: HostView[] = [
    {
      ...LOCAL_HOST,
      clones: [
        { repo: "acme/site", path: "/home/dev/site" },
        { repo: "acme/web", path: "/home/dev/web" },
      ],
    },
  ];
  app.transport.setHosts(hosts);

  await userEvent.click(within(section()).getByRole("button", { name: "+ Connect a repository" }));
  const list = section().querySelector<HTMLElement>("[data-part=connect-list]")!;

  // Only the clones that are not connected, each with Set up, which acts at once.
  expect([...list.querySelectorAll<HTMLElement>("[data-clone]")].map((row) => row.dataset["clone"])).toEqual(["acme/web"]);
  expect(list.textContent).toContain("act at once");
  // The local host is "this machine".
  expect(list.textContent).toContain("On this machine: /home/dev/web.");
  await userEvent.click(within(list).getByRole("button", { name: "Set up acme/web" }));

  await waitFor(() => expect(setupDocs(app).map((doc) => doc.repo)).toEqual(["acme/web"]));
  expect(Object.values(setupDocs(app)[0]!.rows).every((row) => row === null)).toBe(true);
  expect(bar()).toBeNull();
  // The engine connects it (`setup_card::doc_taken`, which its tests pin): its entry, unset until its read.
  app.transport.apply({ repos: { "acme/web": { state: "unset", proposal: null, connectedAt: app.transport.now } } });
  await waitFor(() => expect(section().querySelector("[data-repo-tab='acme/web']")).toBeTruthy());
});

test("profiles_are_not_in_the_rail", async () => {
  mountApp({ fixture: seeded({ batch: { ...SAMPLES.batch, state: "working", repos: ["acme/site"] }, repos: SITE }) });
  await openSettings();
  await waitFor(() => expect(settingsDialog().querySelector("[data-action=open-section]")).toBeTruthy());
  const rail = [...settingsDialog().querySelectorAll<HTMLElement>("[data-action=open-section]")].map((row) => row.dataset["section"]);

  expect(rail).not.toContain("profiles");
  expect(rail).toContain("repositories");
  expect(settingsDialog().textContent).not.toMatch(/Profiles?\b/);
});

test("the setup card's Edit opens the Setup tab at its repository", async () => {
  mountApp({ fixture: "parity" });
  const card = await screen.findByTestId("question-setup-acme--api");

  await userEvent.click(within(card).getByRole("button", { name: "Edit" }));

  await waitFor(() => expect(settingsDialog().open).toBe(true));
  expect(section().querySelector("[data-repo-tab='acme/api']")?.getAttribute("aria-selected")).toBe("true");
  expect(within(section()).getByRole("tab", { name: "Setup" }).getAttribute("aria-selected")).toBe("true");
  expect(pageOf("setup").hidden).toBe(false);
});

test("a space or a comma typed after a live value stays: a FOUND install, a check set here, a login set here", async () => {
  const at = "2026-11-18T09:30:00.000Z";
  const doc = {
    id: `${Date.parse(at)}-repoSetup-site`,
    kind: "repoSetup",
    repo: "acme/site",
    rows: { ...SITE["acme/site"].proposal.setup, install: null, devServer: null, checks: ["pnpm test"], reviewers: { kind: "logins", logins: ["alice"] } },
    at,
    doneAt: at,
    note: null,
  } as InboxEntry;
  const app = mountApp({ fixture: seeded({ batch: { ...SAMPLES.batch, state: "working", repos: ["acme/site"] }, repos: SITE, inbox: [doc] }) });
  await openSettings("repositories");
  await waitFor(() => expect(rowOf("Checks").querySelector("[data-part=source]")?.textContent).toBe("Set here"));

  const install = within(rowOf("Install")).getByRole("textbox", { name: "Install" });
  await userEvent.type(install, " --x");
  expect(install).toHaveProperty("value", "pnpm install --x");
  const check = within(rowOf("Checks")).getByRole("textbox", { name: "Check 1" });
  await userEvent.type(check, " --x");
  expect(check).toHaveProperty("value", "pnpm test --x");
  const logins = within(rowOf("Reviewers")).getByRole("textbox", { name: "Logins, between commas" });
  await userEvent.type(logins, ", bob");
  expect(logins).toHaveProperty("value", "alice, bob");

  await userEvent.click(bar()!.querySelector<HTMLElement>("[data-action=apply-settings]")!);
  await waitFor(() => expect(setupDocs(app).at(-1)?.rows).toMatchObject({ install: "pnpm install --x", checks: ["pnpm test --x"], reviewers: { kind: "logins", logins: ["alice", "bob"] } }));
});

test("the mode and the list are the Permissions tab's: no row of theirs in the Setup tab", async () => {
  const app = await openSite();
  expect(within(pageOf("setup")).queryByRole("group", { name: "Mode" })).toBeNull();
  expect(within(pageOf("setup")).queryByRole("group", { name: "Allowed commands" })).toBeNull();

  await userEvent.type(within(rowOf("Install")).getByRole("textbox", { name: "Install" }), " --x");
  await userEvent.click(bar()!.querySelector<HTMLElement>("[data-action=apply-settings]")!);
  await waitFor(() => expect(setupDocs(app).at(-1)?.rows.install).toBe("pnpm install --x"));
});

// Issue #6: every Setup row says what it does from its ?, and the section says what it holds (issue #61: in a popover).
test("each Setup row and the section show their help: Help: Parts says what a part is", async () => {
  await openSite();
  for (const label of ["Install", "Checks", "Dev server", "Reviewers", "Parts", "Files to copy", "PR template", "Board words"]) {
    expect(within(rowOf(label)).getByRole("button", { name: `Help: ${label}` }), label).toBeTruthy();
  }
  const text = rowOf("Parts").querySelector<HTMLElement>("[data-part=help]")!;
  expect(text.checkVisibility()).toBe(false);

  await userEvent.click(within(rowOf("Parts")).getByRole("button", { name: "Help: Parts" }));

  expect(text.checkVisibility()).toBe(true);
  expect(text.textContent).toBe(SETUP_HELP.parts);
  // The section's own ?, at its lead's end.
  await userEvent.click(within(section().querySelector<HTMLElement>("[data-part=section-head]")!).getByRole("button", { name: "Help: Repositories" }));
  expect(section().querySelector<HTMLElement>("[data-part=section-head] [data-part=help]")?.checkVisibility()).toBe(true);
  // The Permissions and Machines tabs' rows have theirs.
  for (const name of ["Help: Mode", "Help: Always allowed in acme/site", "Help: Machines"]) {
    expect(section().querySelector(`[aria-label="${name}"]`), name).not.toBeNull();
  }
});

/** A paired device's change of the checks of acme/site (issue #10), as the snapshot's gateway keeps it. */
const CHECKS_CHANGE: RemoteChange = {
  doc: "1796000000000-repoSetup-r",
  device: "00000000000000c3",
  name: "Chrome on Android",
  repo: "acme/site",
  at: "2026-11-18T09:05:00.000Z",
  rows: ["checks"],
  flows: [],
  highestModel: false,
  always: null,
  what: "Checks",
  open: true,
  undo: null,
};

test("issue #10: a remote tab with the desktop's switch on edits the checks, and the row names the device that changed it last", async () => {
  const gateway = { ...GATEWAY_OFF, enabled: true, listening: true, devicesChangeWhatRuns: true, changes: [CHECKS_CHANGE] };
  const app = mountApp({ fixture: seeded({ batch: { ...SAMPLES.batch, state: "working", repos: ["acme/site"] }, repos: SITE }), gateway, role: "remote" });
  await openSettings("repositories");
  await waitFor(() => expect(pageOf("setup")).toBeTruthy());

  expect(rowOf("Checks").querySelector("[data-part=changed-from]")?.textContent).toMatch(/^changed from Chrome on Android /);
  expect(rowOf("Install").querySelector("[data-part=changed-from]")).toBeNull();
  // Not read only: a check is added, and Apply sends it.
  await userEvent.click(within(rowOf("Checks")).getByRole("button", { name: "+ Add a check" }));
  await userEvent.type(within(rowOf("Checks")).getAllByRole("textbox")[2]!, "pnpm build");
  await userEvent.click(bar()!.querySelector<HTMLElement>("[data-action=apply-settings]")!);
  await waitFor(() => expect(setupDocs(app).at(-1)?.rows.checks).toEqual(["pnpm lint", "pnpm test", "pnpm build"]));
});

test("issue #10: with the switch off a remote tab reads the checks only, as before", async () => {
  mountApp({ fixture: seeded({ batch: { ...SAMPLES.batch, state: "working", repos: ["acme/site"] }, repos: SITE }), gateway: { ...GATEWAY_OFF, enabled: true, listening: true }, role: "remote" });
  await openSettings("repositories");
  await waitFor(() => expect(pageOf("setup")).toBeTruthy());

  expect(within(rowOf("Checks")).queryByRole("button", { name: "+ Add a check" })).toBeNull();
  expect(rowOf("Checks").textContent).toContain(READ_ONLY_REPO_NOTE);
});
