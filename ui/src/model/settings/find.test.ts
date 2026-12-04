import { describe, expect, test } from "vitest";
import { EMPTY_DRAFT, stage } from "./draft";
import { gatewayOf, repoDoc, viewOf } from "./test-support";
import { changedFromDefault, search, searchHeading } from "./find";
import { SETUP_HELP } from "./setupRows";
import { settingsOf } from "./settings";

const keys = (settings: readonly { key: string }[]) => settings.map((setting) => setting.key);

describe("changedFromDefault", () => {
  test("lists the rules set here and the Remote HUD's pair by itself off its default (S9)", () => {
    const view = viewOf({
      inbox: [repoDoc("acme/demo", { workerFloor: "c1/medium" })],
      gateway: gatewayOf({ enabled: true, pairByItself: false }),
    });

    expect(keys(changedFromDefault(view, EMPTY_DRAFT))).toEqual(["repo:acme/demo:workerFloor", "remote.pairByItself"]);
  });

  test("a staged setting is listed too, even one at its default", () => {
    const view = viewOf();
    const ceiling = settingsOf(view).find((setting) => setting.key === "repo:acme/demo:workerCeiling");
    if (!ceiling) {
      throw new Error("no workerCeiling");
    }

    expect(keys(changedFromDefault(view, stage(EMPTY_DRAFT, ceiling, "c2/high")))).toEqual(["repo:acme/demo:workerCeiling"]);
  });


  test("a repository's whole flows layer is never listed: its values have rows of their own (P4 Task 15)", () => {
    const at = "2026-11-10T09:00:00.000Z";
    const layer = { shared: null, flows: {}, labelRules: null, deleted: [] };
    const view = viewOf({
      inbox: [{ id: "1-flows-demo", kind: "flows", repo: "acme/demo", layer, at, doneAt: at, note: null }],
      flows: { "acme/demo": { flows: [], labelRules: { value: [], source: "default" }, labelRulesBelow: { value: [], source: "default" }, file: null } },
    });
    // The setting is there (the Apply bar names a staged Restore or Import by it), but neither list shows it.
    expect(keys(settingsOf(view))).toContain("flow:acme/demo:layer");
    expect(keys(changedFromDefault(view, EMPTY_DRAFT))).not.toContain("flow:acme/demo:layer");
    expect(keys(search(view, "history").settings)).not.toContain("flow:acme/demo:layer");
  });

  test("a remote tab's list has no Remote HUD row (Review Focus 5)", () => {
    expect(changedFromDefault(viewOf({ role: "remote", gateway: gatewayOf({ enabled: true, pairByItself: false }) }), EMPTY_DRAFT)).toEqual([]);
  });
});

describe("search", () => {
  test("a word finds the settings whose label, crumb or keywords hold it, in any case", () => {
    const view = viewOf({ inbox: [repoDoc("acme/tools", {})] });

    expect(keys(search(view, "CEILING").settings)).toEqual(["repo:acme/demo:workerCeiling", "repo:acme/tools:workerCeiling"]);
  });

  test("every word must match", () => {
    const view = viewOf({ inbox: [repoDoc("acme/tools", {})] });

    expect(keys(search(view, "tools ceiling").settings)).toEqual(["repo:acme/tools:workerCeiling"]);
  });

  test("sections match by their label or keywords", () => {
    expect(search(viewOf(), "hosts").sections).toEqual(["hosts"]);
    expect(search(viewOf(), "gateway").sections).toEqual(["remote"]);
    expect(search(viewOf(), "quit").sections).toEqual(["quit"]);
    expect(search(viewOf(), "about").sections).toEqual(["about"]);
  });

  test("a word finds what has a word that starts with it, so a word half typed finds and a word inside another does not", () => {
    expect(search(viewOf(), "merg").sections).toEqual(["repositories"]);
    expect(keys(search(viewOf(), "ceil").settings)).toEqual(["repo:acme/demo:workerCeiling"]);
    // "port" is no Import: Profiles is not found by it. It finds the dev server's port of a repository's Setup and,
    // since issue #83, the server environment values and the fixed QA port; the Remote HUD has no port row since P6 (D10).
    expect(search(viewOf(), "port").sections).toEqual([]);
    expect(keys(search(viewOf(), "port").settings)).toEqual(["setup:acme/demo:devServer", "setup:acme/demo:serverEnv", "setup:acme/demo:qaPort", "setup:acme/demo:previewServer"]);
    expect(keys(search(viewOf(), "tails").settings)).toEqual(["remote.pairByItself"]);
  });

  test("a repository's name finds its rules, typed whole or in part", () => {
    const view = viewOf({ inbox: [repoDoc("acme/tools", {})] });

    // Its thirteen Setup rows (the permission mode, the allow list and the Tie too; the PR title pattern and the checks
    // on PR text since issue #32), then its floor and ceiling: the step-shaped rows, the five rules and the rater's
    // settings moved into the flows in user-flow P4.
    expect(keys(search(view, "acme/tools").settings)).toHaveLength(21);
    // "pr" starts "PR", never the "pr" inside "approvals": the PR template, and the rows whose help names the PR
    // (issue #6: Search reads a row's help too), but not the install, whose help says no "PR".
    expect(keys(search(view, "tools pr").settings)).toEqual(["setup:acme/tools:checks", "setup:acme/tools:reviewers", "setup:acme/tools:prTemplate", "setup:acme/tools:prTitlePattern", "setup:acme/tools:prTextChecks", "setup:acme/tools:prFooter", "setup:acme/tools:branchPattern", "setup:acme/tools:previewServer", "setup:acme/tools:board", "setup:acme/tools:allowList"]);
    expect(SETUP_HELP.allowList).toMatch(/\bPERMISSION\b/);
  });

  test.each([
    ["host", "hosts"],
    ["distro", "hosts"],
    ["quit", "quit"],
    ["restart", "quit"],
    ["restart engine", "quit"],
    ["version", "about"],
    ["github", "about"],
    ["log", "about"],
    ["devices", "remote"],
  ] as const)("the plain word %s finds its section, %s, though it has no setting", (word, section) => {
    expect(search(viewOf(), word).sections).toEqual([section]);
  });

  test("Quit's words follow the role: a desktop's Quit is no sign-out, and a remote tab's Sign out quits nothing", () => {
    const remote = viewOf({ role: "remote" });

    expect(["forget", "sign out", "token"].map((word) => search(viewOf(), word).sections)).toEqual([[], [], []]);
    expect(["forget", "sign out", "token"].map((word) => search(remote, word).sections)).toEqual([["quit"], ["quit"], ["quit"]]);
    expect(["quit", "restart"].map((word) => search(remote, word).sections)).toEqual([[], []]);
  });

  test("stop finds no Quit: a user who types it may mean stopping the Run", () => {
    expect(search(viewOf(), "stop").sections).not.toContain("quit");
  });

  test("an empty query finds nothing", () => {
    expect(search(viewOf(), "  ")).toEqual({ settings: [], sections: [] });
  });

  test("a remote tab finds no Remote HUD setting (Review Focus 5)", () => {
    expect(keys(search(viewOf(), "by itself").settings)).toEqual(["remote.pairByItself"]);
    expect(keys(search(viewOf({ role: "remote" }), "by itself").settings)).toEqual([]);
  });
});

describe("Search's heading", () => {
  test("it counts the settings that match, singular for one, and says when nothing does", () => {
    expect([searchHeading("merge", 5, 1), searchHeading("port ", 1, 0), searchHeading("cap", 0, 1), searchHeading("zzz", 0, 0)]).toEqual([
      '5 settings match "merge"',
      '1 setting matches "port"',
      '0 settings match "cap"',
      'Nothing matches "zzz"',
    ]);
  });
});
