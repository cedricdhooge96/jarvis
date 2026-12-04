import { describe, expect, test } from "vitest";
import setupCases from "../../../../fixtures/setup-cases.json";
import setupDefaults from "../../../../fixtures/repo-setup.json";
import type { InboxDoc } from "../../protocol/generated/InboxDoc";
import type { InboxEntry } from "../../protocol/generated/InboxEntry";
import type { RepoView } from "../../protocol/generated/RepoView";
import type { ResolvedSetup } from "../../protocol/generated/ResolvedSetup";
import type { SetupRow } from "../../protocol/generated/SetupRow";
import { applySteps, settled } from "./apply";
import { changesOf, EMPTY_DRAFT, choose, refusal, type Draft } from "./draft";
import { shownSettings, unsendable } from "./rows";
import { settingsOf, type Setting, type SettingValue } from "./settings";
import { commandRefusal, commandText, NONE, pageOfSetupRow, REPO_PAGES, reviewWire, SETUP_ROWS, setupKey, setupSettingsOf, setupWire, stagedSetup, storedSetupRefusal } from "./setupRows";
import { gatewayOf, viewOf } from "./test-support";
import type { SettingsView } from "./view";

const NOW = Date.parse("2026-11-18T10:00:00.000Z");
const REPO = "acme/site";

/** The defaults, each row its value with the source `default`. */
const DEFAULTS = Object.fromEntries(
  Object.entries(setupDefaults.defaults).map(([row, value]) => [row, { value, source: { kind: "default" } }]),
) as unknown as ResolvedSetup;

/**
 * acme/site confirmed: the install and the checks found in files, the dev server proposed by the setup call, the
 * files to copy and the PR template (none) set here, the rest at the defaults.
 */
const SITE: RepoView = {
  repo: REPO,
  state: "confirmed",
  storedAllowList: [],
  noTests: false,
  hosts: [],
  access: null,
  clones: [],
  setup: {
    ...DEFAULTS,
    install: { value: "pnpm install", source: { kind: "found", file: "pnpm-lock.yaml" } },
    checks: { value: ["pnpm lint", "pnpm test"], source: { kind: "found", file: ".github/workflows/ci.yml" } },
    devServer: { value: { command: "pnpm dev", port: 3000, workerPorts: 3010, startTimeoutSecs: 30 }, source: { kind: "proposed" } },
    filesToCopy: { value: [".env.local"], source: { kind: "setHere" } },
    prTemplate: { value: null, source: { kind: "setHere" } },
  },
};

/** A Run on acme/site with SITE connected; its entry's proposal found the install. */
const view = (fields: Partial<SettingsView> = {}): SettingsView =>
  viewOf({
    batchRepos: [REPO],
    repos: [SITE],
    repoEntries: {
      [REPO]: {
        state: "confirmed",
        connectedAt: "2026-11-18T09:00:00.000Z",
        proposal: { setup: { ...EMPTY_ROWS, install: "pnpm install" }, sources: { install: { kind: "found", file: "pnpm-lock.yaml" } }, noTests: false },
      },
    },
    ...fields,
  });

/** A layer that sets no row: each row null, but the Tie, which a layer leaves out unless it sets it (`EMPTY_SETUP`). */
const EMPTY_ROWS = Object.fromEntries(SETUP_ROWS.filter((row) => row !== "machines").map((row) => [row, null])) as Record<Exclude<SetupRow, "machines">, null>;

const settingOf = (shown: SettingsView, row: SetupRow): Setting => {
  const setting = settingsOf(shown).find((each) => each.key === setupKey(REPO, row));
  if (!setting) {
    throw new Error(`no setting ${row}`);
  }
  return setting;
};

/** `shown`'s draft with each Setup row of `values` chosen, as its editor stages it. */
const chosen = (shown: SettingsView, values: Partial<Record<SetupRow, SettingValue>>): Draft =>
  Object.entries(values).reduce((draft, [row, value]) => choose(draft, settingOf(shown, row as SetupRow), value ?? null), EMPTY_DRAFT);

const setupDocOf = (shown: SettingsView, draft: Draft): Extract<InboxDoc, { kind: "repoSetup" }> => {
  const step = applySteps(shown, draft, NOW).find((each) => each.send.kind === "doc" && each.send.doc.kind === "repoSetup");
  if (step?.send.kind !== "doc" || step.send.doc.kind !== "repoSetup") {
    throw new Error("no repoSetup step");
  }
  return step.send.doc;
};

describe("the Setup tab's rows", () => {
  test("every_setup_row_shows_its_value_and_source", () => {
    const rows = setupSettingsOf(view(), REPO);

    // One row per Setup row, in board P1-T-B's order: its drawn rows, then the further rows, then the Permissions
    // tab's Mode and list (user-flow P2 Task 13), then the Machines tab's Tie (user-flow P5 Task 9). The step-shaped
    // rows moved into the flows in user-flow P4.
    expect(rows.map((row) => row.label)).toEqual(["Install", "Checks", "Dev server", "Reviewers", "Parts", "Files to copy", "PR template", "PR title pattern", "Checks on PR text", "PR footer", "Branch name pattern", "QA readiness check", "Server environment values", "QA needs a fixed port", "Production preview", "Board words", "Mode", "Allowed commands", "Machines"]);
    const shown = Object.fromEntries(rows.map((row) => [row.label, [row.show(row.live), row.origin?.source, row.origin?.words]]));
    expect(shown["Install"]).toEqual(["pnpm install", "found", "Found · lockfile"]);
    expect(shown["Checks"]).toEqual(["pnpm lint · pnpm test", "found", "Found · CI file"]);
    expect(shown["Dev server"]).toEqual(["pnpm dev · port 3000", "proposed", "Proposed"]);
    expect(shown["Reviewers"]).toEqual(["from CODEOWNERS", "default", "Default"]);
    expect(shown["Files to copy"]).toEqual([".env.local", "set here", "Set here"]);
    // A row cleared here reads none, SET HERE.
    expect(shown["PR template"]).toEqual(["none", "set here", "Set here"]);
    // Issue #30: no Board words warns: Jarvis moves no card (no claim, review, hold or done move).
    expect(shown["Board words"]).toEqual(["none: Jarvis moves no card", "default", "Default"]);
    // Set here is the setting's own source; the others follow a layer below (Reset has nothing to do).
    expect(rows.filter((row) => row.source === "set").map((row) => row.label)).toEqual(["Files to copy", "PR template"]);
    expect([shown["Mode"], shown["Allowed commands"]]).toEqual([
      ["safe auto", "default", "Default"],
      ["none", "default", "Default"],
    ]);
  });

  test("a proposal that waits for the user shows its rows, as its setup card does", () => {
    const proposed = view({
      repos: [{ ...SITE, state: "proposed", setup: DEFAULTS }],
      repoEntries: {
        [REPO]: {
          state: "proposed",
          connectedAt: "2026-11-18T09:00:00.000Z",
          proposal: { setup: { ...EMPTY_ROWS, checks: ["npm test"] }, sources: {}, noTests: false },
        },
      },
    });
    const checks = settingOf(proposed, "checks");

    expect([checks.show(checks.live), checks.origin?.words]).toEqual(["npm test", "Proposed"]);
  });

  test("a staged row's mark says what it was in short, with no source in brackets: its chip says that (issue #5)", () => {
    const shown = view({
      repoEntries: {
        [REPO]: {
          state: "confirmed",
          connectedAt: "2026-11-18T09:00:00.000Z",
          proposal: {
            setup: { ...EMPTY_ROWS, install: "pnpm install", checks: ["pnpm lint", "pnpm test"] },
            sources: { install: { kind: "found", file: "pnpm-lock.yaml" }, checks: { kind: "found", file: ".github/workflows/ci.yml" } },
            noTests: false,
          },
        },
      },
    });
    // The first edit of a FOUND row stages over none (`currentOf`), so `was` is the layer under it, source and all.
    const draft = chosen(shown, { checks: stagedSetup(["pnpm lint", "pnpm test", "pnpm build"]), install: stagedSetup("pnpm i"), filesToCopy: stagedSetup([]) });
    const rows = shownSettings(settingsOf(shown), draft, changesOf(shown, draft));
    const of = (row: SetupRow) => rows.find((each) => each.setting.key === setupKey(REPO, row))!;

    // The whole value stays the Apply bar's (and the mark's tooltip's); the mark reads it short.
    expect([of("checks").was, of("checks").wasMark]).toEqual(["pnpm lint · pnpm test (found · ci file)", { short: "2 checks", whole: "pnpm lint · pnpm test" }]);
    expect([of("install").was, of("install").wasMark]).toEqual(["pnpm install (found · lockfile)", { short: "pnpm install", whole: "pnpm install" }]);
    // A row set here was its own value: one file, counted.
    expect([of("filesToCopy").was, of("filesToCopy").wasMark]).toEqual([".env.local", { short: "1 file", whole: ".env.local" }]);
    // A row with nothing staged was nothing.
    expect(of("devServer").wasMark).toBeNull();
  });

  test("a remote tab sees the command rows read only", () => {
    const remote = view({ role: "remote" });

    // Ruling R2: the permission mode and the allow list are the desktop's too (spec §10 rule 7): they say what runs.
    expect(SETUP_ROWS.filter((row) => settingOf(remote, row).offer?.values.length === 0)).toEqual(["install", "checks", "devServer", "parts", "filesToCopy", "qaReady", "serverEnv", "qaPort", "previewServer", "permissionMode", "allowList", "machines"]);
    expect(refusal(settingOf(remote, "checks"), stagedSetup(["npm test"]))).toBe("changing the commands Jarvis runs is done at the desktop");
    expect(refusal(settingOf(remote, "reviewers"), stagedSetup({ kind: "none" }))).toBeNull();
  });

  test("issue #10: with the desktop's switch on, a remote tab changes the command rows as the desktop does", () => {
    const remote = view({ role: "remote", gateway: gatewayOf({ devicesChangeWhatRuns: true }) });

    expect(SETUP_ROWS.filter((row) => settingOf(remote, row).offer?.values.length === 0)).toEqual([]);
    expect(refusal(settingOf(remote, "checks"), stagedSetup(["npm test"]))).toBeNull();
    expect(refusal(settingOf(remote, "allowList"), stagedSetup([{ text: "npm test", match: "exact", granted: true, source: "setHere" }]))).toBeNull();
  });
});

describe("a command row", () => {
  test("a_command_with_a_quote_is_refused_before_apply", () => {
    const shown = view();
    const draft = chosen(shown, { checks: stagedSetup(["pnpm lint", "npm run 'dev'"]) });

    // It is staged as typed, and the Apply waits with the engine's words.
    expect(shownSettings(settingsOf(shown), draft, changesOf(shown, draft)).find((each) => each.setting.key === setupKey(REPO, "checks"))?.refusal).toBe(
      "Checks: check 2: quotes are not supported",
    );
    expect(unsendable(shown, draft)).toEqual([{ key: setupKey(REPO, "checks"), label: "Checks", why: "Checks: check 2: quotes are not supported" }]);
    expect(applySteps(shown, draft, NOW)).toEqual([]);
  });

  test("the command rule is the engine's: each refused text of the fixture, in its words", () => {
    for (const { text, why } of setupCases.commands.refused) {
      expect(commandRefusal(text), JSON.stringify(text)).toBe(why);
    }
    for (const { text, command } of setupCases.commands.accepted) {
      expect([commandRefusal(text), commandText(text)]).toEqual([null, command]);
    }
  });

  test("a command is staged as typed, a space after its last word too; the doc carries its words joined by one space", () => {
    const shown = view();

    // A space typed after the value stays in the field: it is staged until the next word comes.
    expect(chosen(shown, { install: stagedSetup("pnpm install ") }).size).toBe(1);
    expect(chosen(shown, { install: stagedSetup("pnpm install") }).size).toBe(0);
    const draft = chosen(shown, { install: stagedSetup("pnpm  install  --frozen-lockfile") });
    expect(setupDocOf(shown, draft).rows.install).toBe("pnpm install --frozen-lockfile");
    // Applied, extra spaces settle: the engine keeps the same words.
    const spaced = chosen(shown, { reviewers: stagedSetup({ kind: "none" }), install: stagedSetup("pnpm install ") });
    const [step] = applySteps(shown, spaced, NOW);
    const after = view({
      repos: [{ ...SITE, setup: { ...SITE.setup, install: { value: "pnpm install", source: { kind: "setHere" } }, reviewers: { value: { kind: "none" }, source: { kind: "setHere" } } } }],
    });
    expect(step && settled(after, step, spaced).left.toSorted()).toEqual([setupKey(REPO, "install"), setupKey(REPO, "reviewers")]);
  });
});

describe("a dev server's start timeout (issue #9)", () => {
  const server = { command: "mvn quarkus:dev", port: 8280 };

  test("left out it is 30 s; typed, a whole number of seconds from 5 to 600, with or without its s", () => {
    expect(setupWire("devServer", server)).toEqual({ ok: true, value: { ...server, workerPorts: 8290, startTimeoutSecs: 30 } });
    for (const [typed, secs] of [[120, 120], ["120", 120], ["120 s", 120], [" 5s ", 5], ["600", 600], ["", 30]] as const) {
      expect(setupWire("devServer", { ...server, startTimeoutSecs: typed }), JSON.stringify(typed)).toEqual({ ok: true, value: { ...server, workerPorts: 8290, startTimeoutSecs: secs } });
    }
  });

  test("outside 5 to 600 s, or not a whole number, it is refused before Apply", () => {
    for (const typed of [4, "601", "1.5", "two minutes", -30]) {
      expect(setupWire("devServer", { ...server, startTimeoutSecs: typed }), JSON.stringify(typed)).toEqual({
        ok: false,
        why: "the dev server's start timeout is a whole number of seconds from 5 to 600",
      });
    }
  });

  test("a Part's dev server has one too", () => {
    expect(setupWire("parts", [{ path: "apps/api", checks: [], devServer: { ...server, startTimeoutSecs: "90" } }])).toEqual({
      ok: true,
      value: [{ path: "apps/api", checks: [], devServer: { ...server, workerPorts: 8290, startTimeoutSecs: 90 } }],
    });
  });
});

describe("Apply and Reset", () => {
  test("a staged check is one repoSetup doc: the whole layer set here, with the new row", () => {
    const shown = view();
    const doc = setupDocOf(shown, chosen(shown, { checks: stagedSetup(["pnpm lint", "pnpm test", "pnpm build"]) }));

    expect(doc.repo).toBe(REPO);
    expect(doc.rows).toEqual({
      ...EMPTY_ROWS,
      checks: ["pnpm lint", "pnpm test", "pnpm build"],
      filesToCopy: [".env.local"],
      cleared: ["prTemplate"],
    });
  });

  test("reset_stages_null", () => {
    const shown = view();
    const files = settingOf(shown, "filesToCopy");
    const draft = choose(EMPTY_DRAFT, files, null);

    // Reset is a staged null: back one layer, to what the layer below holds.
    expect(draft.get(files.key)).toEqual({ value: null, seen: stagedSetup([".env.local"]) });
    expect(changesOf(shown, draft)[0]).toMatchObject({ label: "Files to copy", from: ".env.local", to: "none (default)" });
    // The doc leaves the row out (null); the other rows set here stay.
    expect(setupDocOf(shown, draft).rows).toEqual({ ...EMPTY_ROWS, cleared: ["prTemplate"] });
    // A row no doc sets has no Reset: a null staged there is no change.
    expect(choose(EMPTY_DRAFT, settingOf(shown, "install"), null).size).toBe(0);
  });

  test("an emptied optional row is cleared: none, set here", () => {
    const shown = view();
    const doc = setupDocOf(shown, chosen(shown, { install: stagedSetup("") }));

    expect(doc.rows.install).toBeNull();
    expect(doc.rows.cleared).toEqual(["install", "prTemplate"]);
    expect(chosen(shown, { prTemplate: NONE }).size).toBe(0);
  });

  test("choosing the value that holds below is no change; a step settles once the snapshot holds the staged rows", () => {
    const shown = view();
    expect(chosen(shown, { reviewers: stagedSetup({ kind: "codeowners" }), board: stagedSetup(null) }).size).toBe(0);

    const draft = chosen(shown, { reviewers: stagedSetup({ kind: "none" }) });
    const [step] = applySteps(shown, draft, NOW);
    const after = view({ repos: [{ ...SITE, setup: { ...SITE.setup, reviewers: { value: { kind: "none" }, source: { kind: "setHere" } } } }] });

    expect(step && settled(shown, step, draft).left).toEqual([]);
    expect(step && settled(after, step, draft).left).toEqual([setupKey(REPO, "reviewers")]);
  });

  test("a step whose doc the engine took with a note settles on that note, a board's words in the engine's order too", () => {
    const shown = view();
    const board = { words: { progress: "In Progress", review: "In Review", done: "Done", hold: "On Hold" }, fields: "Size" };
    const draft = chosen(shown, { board: stagedSetup(board) });
    const [step] = applySteps(shown, draft, NOW);
    if (step?.send.kind !== "doc" || step.send.doc.kind !== "repoSetup") {
      throw new Error("no repoSetup step");
    }
    const sent = step.send.doc;
    const engineBoard = { words: { done: "Done", progress: "In Progress", review: "In Review", hold: "On Hold" }, fields: ["Size"] };
    const taken = { ...sent, id: "1-repoSetup-a", rows: { ...sent.rows, board: engineBoard }, doneAt: sent.at, note: "held by the engine" } as InboxEntry;

    expect(step && settled(view({ inbox: [taken] }), step, draft)).toEqual({ left: [], reason: "held by the engine" });
  });
});

describe("the PR text rows (issue #32)", () => {
  test("the PR title pattern is a regular expression, blank none; the checks on PR text are names", () => {
    expect(setupWire("prTitlePattern", "^(feat|fix): .+")).toEqual({ ok: true, value: "^(feat|fix): .+" });
    expect(setupWire("prTitlePattern", "  ")).toEqual({ ok: true, value: null });
    expect(setupWire("prTitlePattern", "(feat")).toEqual({ ok: false, why: "not a regular expression" });
    expect(setupWire("prTextChecks", [" pr-title-lint ", "CI / title"])).toEqual({ ok: true, value: ["pr-title-lint", "CI / title"] });
    expect(setupWire("prTextChecks", [""]).ok).toBe(false);
  });
});

describe("the PR footer (issue #130)", () => {
  test("a footer is one line of text; blank is none", () => {
    expect(setupWire("prFooter", " Signed by the team. ")).toEqual({ ok: true, value: "Signed by the team." });
    expect(setupWire("prFooter", "  ")).toEqual({ ok: true, value: null });
    expect(setupWire("prFooter", "one\ntwo")).toEqual({ ok: false, why: "one line only" });
  });
});

describe("the branch name pattern (issue #89)", () => {
  test("a pattern names {issue} and only {type}, {issue} and {slug}; blank is none", () => {
    expect(setupWire("branchPattern", " {type}/{issue}-{slug} ")).toEqual({ ok: true, value: "{type}/{issue}-{slug}" });
    expect(setupWire("branchPattern", "  ")).toEqual({ ok: true, value: null });
    expect(setupWire("branchPattern", "{type}/{slug}")).toEqual({ ok: false, why: "name {issue} in it" });
    expect(setupWire("branchPattern", "{kind}/{issue}")).toEqual({ ok: false, why: "use {type}, {issue} or {slug}" });
    expect(setupWire("branchPattern", "a b/{issue}")).toEqual({ ok: false, why: "not a branch name" });
  });
});

describe("the QA readiness check (issue #84)", () => {
  test("a check is a path, a status and an optional session; every field blank is none", () => {
    expect(setupWire("qaReady", { path: " /api/me ", status: "200", session: { file: "", renew: "" } })).toEqual({ ok: true, value: { path: "/api/me", status: 200 } });
    expect(setupWire("qaReady", { path: "/api/me", status: 200, session: { file: ".auth/admin.json", renew: "npm run auth:save" } })).toEqual({
      ok: true,
      value: { path: "/api/me", status: 200, session: { file: ".auth/admin.json", renew: "npm run auth:save" } },
    });
    expect(setupWire("qaReady", { path: "", status: "", session: { file: "", renew: "" } })).toEqual({ ok: true, value: null });
  });

  test("it refuses what the engine refuses", () => {
    expect(setupWire("qaReady", { path: "api/me", status: "200" })).toEqual({ ok: false, why: "its path must start with one /" });
    expect(setupWire("qaReady", { path: "//evil.test", status: "200" })).toEqual({ ok: false, why: "its path must start with one /" });
    expect(setupWire("qaReady", { path: "/a b", status: "200" })).toEqual({ ok: false, why: "its path must be one word" });
    expect(setupWire("qaReady", { path: "/api/me", status: "99" }).ok).toBe(false);
    expect(setupWire("qaReady", { path: "/api/me", status: "2x0" }).ok).toBe(false);
    expect(setupWire("qaReady", { path: "/api/me", status: "200", session: { file: "", renew: "npm run auth:save" } })).toEqual({ ok: false, why: "name the session file the step makes" });
    for (const file of ["/etc/passwd", "../up.json", "a/../../b", "C:\\x.json", "~/.auth"]) {
      expect(setupWire("qaReady", { path: "/", status: "200", session: { file } }), file).toEqual({ ok: false, why: "its session file must be a path inside the worktree" });
    }
  });
});

describe("the QA server's rows (issue #83)", () => {
  test("environment values are NAME=value lines, blank ones left out, refused as the engine refuses them", () => {
    expect(setupWire("serverEnv", ["BASE_URL=http://localhost:{port}", " ", "NODE_ENV=dev=x"])).toEqual({
      ok: true,
      value: [
        { name: "BASE_URL", value: "http://localhost:{port}" },
        { name: "NODE_ENV", value: "dev=x" },
      ],
    });
    expect(setupWire("serverEnv", [{ name: "A", value: "1" }])).toEqual({ ok: true, value: [{ name: "A", value: "1" }] });
    expect(setupWire("serverEnv", [])).toEqual({ ok: true, value: [] });
    expect(setupWire("serverEnv", ["no value"]).ok).toBe(false);
    expect(setupWire("serverEnv", ["1A=x"]).ok).toBe(false);
    expect(setupWire("serverEnv", ["A=1", "A=2"])).toEqual({ ok: false, why: "A is named twice" });
  });

  test("the fixed QA port is 1024 to 65535; blank is none", () => {
    expect(setupWire("qaPort", "3000")).toEqual({ ok: true, value: 3000 });
    expect(setupWire("qaPort", 3000)).toEqual({ ok: true, value: 3000 });
    expect(setupWire("qaPort", "")).toEqual({ ok: true, value: null });
    for (const bad of ["80", "70000", "30x0"]) {
      expect(setupWire("qaPort", bad).ok, bad).toBe(false);
    }
  });

  test("the production preview is a build and a start command; both blank is none (issue #85)", () => {
    expect(setupWire("previewServer", { build: "npm run build", start: "npm run start" })).toEqual({ ok: true, value: { build: "npm run build", start: "npm run start" } });
    expect(setupWire("previewServer", { build: "", start: " " })).toEqual({ ok: true, value: null });
    expect(setupWire("previewServer", null)).toEqual({ ok: true, value: null });
    expect(setupWire("previewServer", { build: "npm run build", start: "" }).ok).toBe(false);
    expect(setupWire("previewServer", { build: "npm run build && x", start: "npm start" }).ok).toBe(false);
  });
});

describe("the rows of protocol 8", () => {
  test("the Permissions page is live; its two rows are on it, every other Setup row on Setup", () => {
    expect(REPO_PAGES.find((each) => each.page === "permissions")).toEqual({ page: "permissions", label: "Permissions", later: false });
    expect(SETUP_ROWS.filter((row) => pageOfSetupRow(row) === "permissions")).toEqual(["permissionMode", "allowList"]);
  });

  test("the mode is safe auto or ask", () => {
    expect(setupWire("permissionMode", "ask")).toEqual({ ok: true, value: "ask" });
    expect(setupWire("permissionMode", "yolo").ok).toBe(false);
  });

  test("an allow entry is one line with no wildcard; its match, its tick and its source are named (Ruling R24)", () => {
    expect(setupWire("allowList", [{ text: "pnpm test", match: "prefix", granted: true, source: "setHere" }]).ok).toBe(true);
    for (const text of ["pnpm *", "a\nb", "  "]) {
      expect(setupWire("allowList", [{ text, match: "prefix", granted: true, source: "setHere" }]).ok, JSON.stringify(text)).toBe(false);
    }
    expect(setupWire("allowList", [{ text: "pnpm test", match: "glob", granted: true, source: "setHere" }]).ok).toBe(false);
    expect(setupWire("allowList", [{ text: "pnpm test", match: "exact", source: "setHere" }]).ok).toBe(false);
    expect(setupWire("allowList", [{ text: "pnpm test", match: "exact", granted: true }]).ok).toBe(false);
    expect(setupWire("allowList", [{ text: "pnpm test", match: "exact", granted: true, source: "found" }]).ok).toBe(false);
  });

  describe("the allow list a doc writes is the stored one, never the shown one (Ruling R43)", () => {
    // Ask mode: the user's ticked `pnpm test` folds into the baseline in the shown list, and the stored removal of a
    // check since changed (`pnpm run old`) is not shown at all; the stored list keeps both.
    const STORED = [
      { text: "pnpm test", match: "exact" as const, granted: true, source: "proposed" as const },
      { text: "pnpm run old", match: "exact" as const, granted: false, source: "baseline" as const },
    ];
    const SHOWN = [
      { text: "git status", match: "prefix" as const, granted: true, source: "baseline" as const },
      { text: "pnpm test", match: "exact" as const, granted: true, source: "baseline" as const },
    ];
    const asked = (role: "desktop" | "remote" = "desktop") =>
      view({
        role,
        repos: [
          {
            ...SITE,
            setup: { ...SITE.setup, permissionMode: { value: "ask", source: { kind: "setHere" } }, allowList: { value: SHOWN, source: { kind: "setHere" } } },
            storedAllowList: STORED,
          },
        ],
      });
    const earlier = { id: "1-repoSetup-a", kind: "repoSetup", repo: REPO, rows: { ...EMPTY_ROWS, filesToCopy: [".env.local"], permissionMode: "ask", allowList: STORED }, at: "2026-11-18T09:00:00.000Z", doneAt: "2026-11-18T09:00:01.000Z", note: null } as Extract<InboxEntry, { kind: "repoSetup" }>;

    test("an Apply of the reviewers keeps a folded entry and a stored removal", () => {
      const shown = asked();
      expect(setupDocOf(shown, chosen(shown, { reviewers: stagedSetup({ kind: "none" }) })).rows.allowList).toEqual(STORED);
    });

    test("a remote Apply of an unrelated row is taken: its list is the newest doc's", () => {
      const shown = asked("remote");
      // The engine takes it (its remote rule, `tests/gateway.rs`): the list it writes back is the newest doc's.
      expect(setupDocOf(shown, chosen(shown, { reviewers: stagedSetup({ kind: "none" }) })).rows.allowList).toEqual(earlier.rows.allowList);
    });
  });

  // Step 9's option since user-flow P4 (`ReviewRows` edits it; the Flows tab takes it back in Task 13).
  test("the review is its reviewers, the severities that block and the fix rounds", () => {
    const review = {
      reviewers: [
        { kind: "claude", class: "c3", effort: null },
        { kind: "command", preset: "custom", argv: ["my-review", "--strict"] },
        { kind: "prBot", bot: "copilot" },
      ],
      blocksOn: ["critical"],
      fixRounds: 3,
    };
    expect(reviewWire(review)).toEqual({ ok: true, value: review });
    expect(reviewWire({ ...review, fixRounds: 1.5 }).ok).toBe(false);
    expect(reviewWire({ ...review, blocksOn: ["huge"] }).ok).toBe(false);
    expect(reviewWire({ ...review, reviewers: [{ kind: "command", preset: "custom", argv: [] }] }).ok).toBe(false);
    expect(reviewWire({ ...review, reviewers: [{ kind: "command", preset: "custom", argv: ["a;b"] }] }).ok).toBe(false);
    expect(reviewWire({ ...review, reviewers: [{ kind: "prBot", bot: "bard" }] }).ok).toBe(false);
    // No reviewer at all is a value: the step is skipped.
    expect(reviewWire({ ...review, reviewers: [] }).ok).toBe(true);
  });
});

// Review I2 (P3 Task 17): the engine refuses a `repoSetup` doc whose allow list holds a prefix that names a runner
// (Ruling R7), and an Apply writes the stored list back with any Setup row. So an old stored runner prefix holds every
// Setup Apply of its repository back, with a reason that says what to do; it is never dropped silently.
describe("an old stored runner prefix", () => {
  const OLD = { text: "npx vitest", match: "prefix" as const, granted: true, source: "setHere" as const };
  const withOld = view({ repos: [{ ...SITE, storedAllowList: [OLD], setup: { ...SITE.setup, allowList: { value: [OLD], source: { kind: "setHere" } } } }] });

  test("holds back the Apply of another Setup row of its repository, with its reason", () => {
    const draft = chosen(withOld, { install: "pnpm i" });
    expect(unsendable(withOld, draft)).toEqual([{ key: setupKey(REPO, "install"), label: settingOf(withOld, "install").label, why: 'Remove "npx vitest" in Permissions first: it names a runner.' }]);
    // It is not dropped: the doc the Apply would send keeps it.
    expect(setupDocOf(withOld, draft).rows.allowList).toEqual([OLD]);
  });

  test("lets the Apply go once the staged allow list removes it", () => {
    const draft = chosen(withOld, { install: "pnpm i", allowList: stagedSetup([]) });
    expect(unsendable(withOld, draft)).toEqual([]);
  });
});

// Issue #11: a command stored before the engine refused a long dash still reads, as stored; the engine refuses a new
// doc that holds it, and an Apply writes a SET HERE row back. So its row says it needs a fix, and it holds every Setup
// Apply of its repository back with that reason until it is fixed; it is never changed silently.
describe("a stored command with a long dash", () => {
  const DASHED = { command: "pnpm dev —port 3001", port: 3001, workerPorts: 3011, startTimeoutSecs: 30 };
  const withDash = view({ repos: [{ ...SITE, setup: { ...SITE.setup, devServer: { value: DASHED, source: { kind: "setHere" } } } }] });
  const WHY = "the dev server's command: a long dash: use two hyphens (--)";

  test("its row says why it needs a fix, in the engine's words", () => {
    expect(storedSetupRefusal("devServer", DASHED)).toBe(WHY);
    expect(storedSetupRefusal("checks", ["pnpm lint –-fix"])).toBe("check 1: a long dash: use two hyphens (--)");
    expect(storedSetupRefusal("devServer", SITE.setup.devServer.value)).toBeNull();
    // Only a command row: a path or a word is no command.
    expect(storedSetupRefusal("prTemplate", "docs/—.md")).toBeNull();
  });

  test("holds back the Apply of another Setup row of its repository, with its reason", () => {
    const draft = chosen(withDash, { install: stagedSetup("pnpm i") });
    const label = settingOf(withDash, "devServer").label;
    expect(unsendable(withDash, draft)).toEqual([{ key: setupKey(REPO, "install"), label: settingOf(withDash, "install").label, why: `Fix ${label} first: ${WHY}.` }]);
  });

  test("lets the Apply go once the row is fixed", () => {
    const draft = chosen(withDash, { install: stagedSetup("pnpm i"), devServer: stagedSetup({ ...DASHED, command: "pnpm dev --port 3001" }) });
    expect(unsendable(withDash, draft)).toEqual([]);
  });
});

// Task 1's review M1 (P5-R5): an Apply of any Setup row writes the Tie back as it stands, so it never resets it to All.
describe("the Tie is a Setup row of its own page (D10, P5 Task 9)", () => {
  const TIE = { kind: "order" as const, machines: ["Ubuntu", "build-box"] };
  const tied = (role: "desktop" | "remote" = "desktop") => view({ role, repos: [{ ...SITE, setup: { ...SITE.setup, machines: { value: TIE, source: { kind: "setHere" } } } }] });
  test("the_setup_doc_writes_the_tie_back_on_the_desktop", () => {
    const shown = tied();
    expect(setupDocOf(shown, chosen(shown, { reviewers: stagedSetup({ kind: "none" }) })).rows.machines).toEqual(TIE);
  });

  test("the_setup_doc_writes_the_tie_back_from_a_remote_device, so the engine takes it", () => {
    const shown = tied("remote");
    const doc = setupDocOf(shown, chosen(shown, { reviewers: stagedSetup({ kind: "none" }) }));
    // The engine takes a doc whose Tie is the newest doc's (its remote rule, `tests/gateway.rs`).
    expect(doc.rows.machines).toEqual(TIE);
  });

  // A changed Tie the engine refuses in its words (`repo_setup::TIE_AT_THE_DESKTOP`, `tests/gateway.rs`).
  test("a remote tab may not change the Tie: it reads only", () => {
    const shown = tied("remote");
    expect(settingOf(shown, "machines").offer?.values).toEqual([]);
  });

  test("a Tie at its default is not written: the doc leaves the row out", () => {
    const shown = view();
    expect(setupDocOf(shown, chosen(shown, { reviewers: stagedSetup({ kind: "none" }) })).rows.machines ?? null).toBeNull();
  });

  test("the Machines page is live and holds the Tie only", () => {
    expect(REPO_PAGES.find((each) => each.page === "machines")).toEqual({ page: "machines", label: "Machines", later: false });
    expect(SETUP_ROWS.filter((row) => pageOfSetupRow(row) === "machines")).toEqual(["machines"]);
  });
});
