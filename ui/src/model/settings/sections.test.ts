import { describe, expect, test } from "vitest";
import { EMPTY_DRAFT, stage } from "./draft";
import { deviceOf, gatewayOf, hostOf, repoDoc, viewOf } from "./test-support";
import { LOCAL_HOST } from "../../transport/localHost";
import { CHANGED_NOTE, firstSection, quitHead, sectionLead, sectionRows, sectionsMatching, stepShows, type SectionRow } from "./sections";
import { queryWords } from "./words";
import { settingsOf } from "./settings";
import type { SettingsView } from "./view";

const rowOf = (rows: readonly SectionRow[], id: SectionRow["id"]): SectionRow => {
  const row = rows.find((each) => each.id === id);
  if (!row) {
    throw new Error(`no row ${id}`);
  }
  return row;
};

const stateOf = (view: SettingsView, id: SectionRow["id"]) => rowOf(sectionRows(view, EMPTY_DRAFT), id).state;

describe("sectionRows", () => {
  test("the_rail_has_the_four_board_groups", () => {
    // Boards 3.11 and 3.12, Decision D2: Workspace (Machines, Repositories, My defaults since P4 (D23); Skills went in
    // P4), Running, Access, App.
    expect(sectionRows(viewOf({ batchRepos: [], gateway: null }), EMPTY_DRAFT).map(({ id, group, label }) => [id, group, label])).toEqual([
      ["hosts", "WORKSPACE", "Machines"],
      ["repositories", "WORKSPACE", "Repositories"],
      ["myDefaults", "WORKSPACE", "My defaults"],
      ["limits", "RUNNING", "Limits and usage"],
      ["remote", "ACCESS", "Remote HUD"],
      ["about", "APP", "About"],
      ["quit", "APP", "Quit"],
    ]);
    expect([...new Set(sectionRows(viewOf(), EMPTY_DRAFT).map(({ group }) => group))]).toEqual(["WORKSPACE", "RUNNING", "ACCESS", "APP"]);
  });

  test("my defaults: flows, permissions, models, and how many values it sets", () => {
    expect(rowOf(sectionRows(viewOf(), EMPTY_DRAFT), "myDefaults")).toMatchObject({ label: "My defaults", state: "flows, permissions, models", tone: "plain", mark: null });
  });

  test("hosts_is_found_as_machines", () => {
    // Labels only (D2): the section keeps its id, and a search for the old word still finds it, in either role.
    const view = viewOf();
    expect(sectionsMatching(view, queryWords("hosts"))).toEqual(["hosts"]);
    expect(sectionsMatching(view, queryWords("machines"))).toEqual(["hosts"]);
    expect(sectionsMatching(viewOf({ role: "remote" }), queryWords("hosts"))).toEqual(["hosts"]);
    expect(sectionsMatching(view, queryWords("limits"))).toEqual(["limits"]);
    expect(sectionsMatching(view, queryWords("usage"))).toEqual(["limits", "about"]);
  });

  test("a remote tab has the same seven rows: About, then Sign out in Quit's place (it cannot quit the desktop)", () => {
    const rows = sectionRows(viewOf({ role: "remote" }), EMPTY_DRAFT);

    expect(rows.map((row) => row.id)).toEqual(["hosts", "repositories", "myDefaults", "limits", "remote", "about", "quit"]);
    expect(rowOf(rows, "about").label).toBe("About");
    expect(rowOf(rows, "quit").label).toBe("Sign out");
  });

  test("Quit: what is true now, plain and never needing you, also while GitHub does", () => {
    const limited = viewOf({ github: { state: "unreachable", since: "2026-11-10T09:00:00Z", reason: "dns" } });

    expect(rowOf(sectionRows(limited, EMPTY_DRAFT), "quit")).toMatchObject({ state: "running · closing does not quit", tone: "plain", mark: null });
    expect(rowOf(sectionRows(viewOf({ role: "remote" }), EMPTY_DRAFT), "quit")).toMatchObject({ state: "signed in on this browser", tone: "plain", mark: null });
  });

  test("Limits: agents at once over every machine, the week's use, and the held Items (board 5.16)", () => {
    const host = (name: string, agentsAtOnce: number) => ({ ...hostOf(name), settings: { ...hostOf(name).settings, agentsAtOnce } });
    expect(stateOf(viewOf({ hosts: [host("local", 2), host("build-box", 1)] }), "limits")).toBe("3 agents at once");
    expect(stateOf(viewOf({ hosts: [host("local", 1)] }), "limits")).toBe("1 agent at once");
    const usage = { model: "Opus", modelId: "opus", effort: null, fiveHour: null, sevenDay: { usedPercentage: 38.2, resetsAt: "2026-11-11T07:36:00Z" }, at: "2026-11-10T09:00:00Z" };
    const holds = [{ item: "acme-demo-31", reason: "waits for a free agent place on local", wait: "agent" as const }];
    expect(stateOf(viewOf({ hosts: [host("local", 2)], usage, holds }), "limits")).toBe("2 agents at once · 7 d 38 % · 1 Item held");
  });

  test("Repositories: how many, and how many values are set here", () => {
    const inbox = [repoDoc("acme/demo", { workerFloor: "c2/medium", workerCeiling: "c4/high" }), repoDoc("acme/tools", {})];

    expect(stateOf(viewOf({ inbox }), "repositories")).toBe("2 repositories · 2 set here");
    expect(stateOf(viewOf(), "repositories")).toBe("1 repository");
    expect(stateOf(viewOf({ batchRepos: [] }), "repositories")).toBe("no repository yet");
  });

  test("the_machines_rail_line_names_the_ticked_machines", () => {
    // Board 3.9's rail: "WSL Ubuntu · build-box", the machines agents may run on; an unticked one is left out.
    const off = { ...hostOf("local"), settings: { ...hostOf("local").settings, agents: false } };
    expect(stateOf(viewOf({ hosts: [off, hostOf("Ubuntu"), hostOf("build-box")] }), "hosts")).toBe("Ubuntu · build-box");
    expect(stateOf(viewOf({ hosts: [off] }), "hosts")).toBe("no machine ticked");
  });

  test("Machines: a ticked machine that is not connected says so in the line; down or out of date is red and needs you", () => {
    const hosts = [
      hostOf("local"),
      hostOf("ubuntu", { type: "unreachable", since: "2026-11-10T09:00:00Z", reason: "gone" }),
      hostOf("debian", { type: "out-of-date", helper: "0.3.0" }),
      hostOf("arch", { type: "connecting" }),
    ];
    const row = rowOf(sectionRows(viewOf({ hosts }), EMPTY_DRAFT), "hosts");

    // P5-R31 (parity U7): a machine that is down says MACHINE DOWN in red; NEEDS YOU is only gold.
    // Parity N1: the rail says the card's word, "down".
    expect(row).toMatchObject({ state: "local · ubuntu down · debian out of date · arch connecting", tone: "danger", mark: "down" });
    // Out of date only: the user acts (a Rescan), so NEEDS YOU in gold, never MACHINE DOWN (one predicate: unreachable).
    expect(rowOf(sectionRows(viewOf({ hosts: [hostOf("local"), hostOf("debian", { type: "out-of-date", helper: "0.3.0" })] }), EMPTY_DRAFT), "hosts")).toMatchObject({ tone: "attention", mark: "needs" });
    expect(rowOf(sectionRows(viewOf({ hosts: [hostOf("local"), hostOf("arch", { type: "connecting" })] }), EMPTY_DRAFT), "hosts")).toMatchObject({
      tone: "plain",
      mark: null,
    });
    expect(rowOf(sectionRows(viewOf(), EMPTY_DRAFT), "hosts")).toMatchObject({ tone: "good" });
  });

  test("a_machine_row_that_needs_you_marks_the_rail", () => {
    // Board 3.9: "Machines · NEEDS YOU" in gold while a ticked machine's tool row asks the user to act (Task 8).
    const box = { ...LOCAL_HOST, name: "build-box", kind: { type: "ssh" as const, alias: "build-box" }, auth: { ...LOCAL_HOST.auth!, gh: { loggedIn: false, login: null } } };
    expect(rowOf(sectionRows(viewOf({ hosts: [LOCAL_HOST, box] }), EMPTY_DRAFT), "hosts")).toMatchObject({ state: "This machine · build-box", tone: "attention", mark: "needs" });
    // An unticked machine asks nothing.
    const off = { ...LOCAL_HOST, settings: { ...LOCAL_HOST.settings, agents: false }, probe: { ...LOCAL_HOST.probe!, claude: null } };
    expect(rowOf(sectionRows(viewOf({ hosts: [off] }), EMPTY_DRAFT), "hosts")).toMatchObject({ tone: "good", mark: null });
  });

  test("Remote HUD: board 7.4's line, on with its paired devices, off, a serve that failed, or the gateway's error, which needs you", () => {
    const on = gatewayOf({ enabled: true, listening: true, devices: [deviceOf("phone")] });

    expect(rowOf(sectionRows(viewOf({ gateway: on }), EMPTY_DRAFT), "remote")).toMatchObject({ state: "on · 1 paired device", tone: "good" });
    expect(rowOf(sectionRows(viewOf({ gateway: { ...on, devices: [deviceOf("phone"), deviceOf("laptop")] } }), EMPTY_DRAFT), "remote")).toMatchObject({ state: "on · 2 paired devices" });
    expect(rowOf(sectionRows(viewOf({ gateway: { ...on, listening: false } }), EMPTY_DRAFT), "remote")).toMatchObject({ state: "on · starting", tone: "plain" });
    expect(rowOf(sectionRows(viewOf(), EMPTY_DRAFT), "remote")).toMatchObject({ state: "off · no paired device", tone: "plain", mark: null });
    const failed = { ...on, tailscale: { ...on.tailscale, serve: { kind: "failed", reason: "Serve is not enabled on your tailnet.", link: null, command: null } } } as const;
    expect(rowOf(sectionRows(viewOf({ gateway: failed }), EMPTY_DRAFT), "remote")).toMatchObject({ state: "Tailscale: Serve is not enabled on your tailnet.", tone: "danger", mark: "needs" });
    expect(rowOf(sectionRows(viewOf({ gateway: gatewayOf({ enabled: true, error: "no web root" }) }), EMPTY_DRAFT), "remote")).toMatchObject({
      state: "no web root",
      tone: "danger",
      mark: "needs",
    });
  });

  test("About: the engine's version and GitHub's state; GitHub limited or unreachable needs you, in GitHub's own tone (githubTone)", () => {
    expect(rowOf(sectionRows(viewOf(), EMPTY_DRAFT), "about")).toMatchObject({ state: "engine v0.4.0 · GitHub ok", mark: null });
    expect(stateOf(viewOf({ engineVersion: null }), "about")).toBe("GitHub ok");
    expect(rowOf(sectionRows(viewOf({ github: { state: "limited", resource: "graphql", until: "2026-11-10T11:00:00Z" } }), EMPTY_DRAFT), "about")).toMatchObject({
      state: "engine v0.4.0 · GitHub limited",
      tone: "attention",
      mark: "needs",
    });
    expect(rowOf(sectionRows(viewOf({ github: { state: "unreachable", since: "2026-11-10T09:00:00Z", reason: "dns" } }), EMPTY_DRAFT), "about")).toMatchObject({
      state: "engine v0.4.0 · GitHub unreachable",
      tone: "danger",
      mark: "needs",
    });
  });

  test("About before the first snapshot: GitHub not read yet, plain, so it neither needs you nor opens first (no green ok)", () => {
    const row = rowOf(sectionRows(viewOf({ github: null, engineVersion: null }), EMPTY_DRAFT), "about");

    expect(row).toMatchObject({ state: "GitHub not read yet", tone: "plain", mark: null });
    expect(firstSection(sectionRows(viewOf({ github: null, engineVersion: null }), EMPTY_DRAFT))).toBe("limits");
  });

  test("a remote tab reads Hosts and Remote HUD only", () => {
    const rows = sectionRows(viewOf({ role: "remote" }), EMPTY_DRAFT);

    expect(rows.map((row) => row.mark)).toEqual(["readOnly", null, null, null, "readOnly", null, null]);
  });

  test("a staged change marks its section with the count, over needs you", () => {
    const view = viewOf({ gateway: gatewayOf({ enabled: true, error: "address in use" }) });
    const [pairByItself] = settingsOf(view).filter((setting) => setting.section === "remote");
    if (!pairByItself) {
      throw new Error("no gateway settings");
    }
    const draft = stage(EMPTY_DRAFT, pairByItself, false);

    expect(rowOf(sectionRows(view, draft), "remote")).toMatchObject({ mark: "staged", staged: 1, tone: "danger" });
    expect(rowOf(sectionRows(view, draft), "limits")).toMatchObject({ mark: null, staged: 0 });
  });

  test("a gone change still counts in its section", () => {
    const live = viewOf();
    const floor = settingsOf(live).find((setting) => setting.key === "repo:acme/demo:workerFloor");
    if (!floor) {
      throw new Error("no rule");
    }
    const gone = viewOf({ batchRepos: [] });

    expect(settingsOf(gone).some((setting) => setting.key === floor.key)).toBe(false);
    expect(rowOf(sectionRows(gone, stage(EMPTY_DRAFT, floor, "c2/medium")), "repositories")).toMatchObject({ mark: "staged", staged: 1 });
  });
});

describe("firstSection", () => {
  test("the section that needs you, else Limits", () => {
    const needs = viewOf({ hosts: [hostOf("ubuntu", { type: "unreachable", since: "2026-11-10T09:00:00Z", reason: "gone" })] });

    expect(firstSection(sectionRows(needs, EMPTY_DRAFT))).toBe("hosts");
    expect(firstSection(sectionRows(viewOf(), EMPTY_DRAFT))).toBe("limits");
  });

  test("a draft a forced close kept opens on the first section that holds a staged change, before one that needs you (Ruling SP-11)", () => {
    // Hosts needs you, and comes before the Remote HUD in the rail.
    const view = viewOf({ hosts: [hostOf("ubuntu", { type: "unreachable", since: "2026-11-10T09:00:00Z", reason: "gone" })], gateway: gatewayOf({ enabled: true }) });
    const pairByItself = settingsOf(view).find((setting) => setting.key === "remote.pairByItself")!;

    expect(firstSection(sectionRows(view, EMPTY_DRAFT))).toBe("hosts");
    expect(firstSection(sectionRows(view, stage(EMPTY_DRAFT, pairByItself, false)))).toBe("remote");
  });
});

describe("stepShows", () => {
  test("a section's second step shows while it is open, on the desktop", () => {
    expect(stepShows("hosts", true, "desktop")).toBe(true);
    expect(stepShows("hosts", false, "desktop")).toBe(false);
  });

  test("a remote tab reads Hosts: no step shows, open or not", () => {
    expect(stepShows("hosts", true, "remote")).toBe(false);
  });
});

describe("the sections' leads", () => {
  test("each section says what it is for, and Changed says what it leaves out", () => {
    // Board 3.9's lead (parity M1): the HUD's word is Machine (D14), and the Tie decides the machine, not the first.
    expect(sectionLead("hosts")).toBe("Where agents may run. The same cards as in setup. Tick a machine to let agents run there.");
    expect(sectionLead("limits")).toBe("How many agents run at once on each machine, how much of the plan is used, and what holds work now. A change waits for Apply.");
    expect(sectionLead("about")).toBe("What is running.");
    expect(quitHead("desktop")).toMatchObject({ title: "Quit", lead: "The two ways to stop what is running. Each acts at once." });
    expect(quitHead("remote")).toMatchObject({ title: "Sign out", lead: "This browser's way out. It acts at once." });
    expect(CHANGED_NOTE).toBe("Machines are a list, not defaults: they are not shown here.");
  });
});
