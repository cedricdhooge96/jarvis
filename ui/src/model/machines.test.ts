import { describe, expect, test } from "vitest";
import type { HostView } from "../protocol/generated/HostView";
import { clockTime } from "./time";
import {
  addableDistros,
  aliasOf,
  configsOf,
  hostCardsAfter,
  hostCardsAt,
  hostsNeedingYou,
  hostNeedsYou,
  hostRows,
  isCardOpen,
  isTesting,
  githubTone,
  liveNotice,
  mayAdd,
  moved,
  NO_SSH_ADD,
  overrideOf,
  refusedTest,
  sameConfigs,
  sshAddAfter,
  testAnswerOf,
  saysItClones,
  TEST_PASSED_NEXT,
  testVerdict,
  toggledCard,
  withDistro,
  without,
  withSettings,
  withSsh,
  type SshAdd,
  type SshAddEvent,
  continueList,
  hostCard,
  JARVIS_RUNS_HERE,
  machineCards,
  machinesLead,
  noAgentToolAnywhere,
  NO_PICKS,
  NOTHING_INSTALLED,
  NO_SHELL_PATH_LINE,
  PATH_FROM_SHELL,
  PATH_OWN,
  proposedDistros,
  STARTED_WITHOUT_SHELL_PATH,
  untickDetail,
} from "./machines";
import { LOCAL_HOST } from "../transport/localHost";

const SINCE = "2026-11-02T09:05:00.000Z";

function host(name: string, overrides: Partial<HostView> = {}): HostView {
  return {
    name,
    kind: { type: "local" },
    settings: { claudePath: null, ghPath: null, cloneRoots: [], qaAddress: null, agentsAtOnce: 2, agents: true, buildsAtOnce: null, callsAtOnce: 4 },
    state: { type: "ok" },
    probe: null,
    auth: null,
    clones: [],
    cloneRoots: [],
    cloneFolder: null,
    awaited: false,
    actions: [],
    account: { kind: "none" },
    ...overrides,
  };
}

const LOCAL = host("This PC", {
  settings: { claudePath: "/opt/acme/claude", ghPath: null, cloneRoots: ["/home/reviewer-a/Repositories", "/home/reviewer-a/gone"], qaAddress: null, agentsAtOnce: 2, agents: true, buildsAtOnce: null, callsAtOnce: 4 },
  probe: {
    claude: { path: "/opt/acme/claude", version: "2.1.316 (Claude Code)" },
    gh: { path: "/usr/bin/gh", version: null },
    git: null,
    home: "/home/reviewer-a",
    apiKey: false,
  },
  auth: { claude: { loggedIn: true, account: null }, gh: { loggedIn: true, login: "reviewer-a" } },
  clones: [{ repo: "acme/demo", path: "/home/reviewer-a/Repositories/demo" }],
  cloneRoots: [
    { path: "/home/reviewer-a/Repositories", found: true },
    { path: "/home/reviewer-a/gone", found: false },
  ],
});

const DISTRO = host("globex", {
  kind: { type: "wsl", distro: "globex" },
  settings: { claudePath: null, ghPath: null, cloneRoots: ["/home/reviewer-a/src"], qaAddress: null, agentsAtOnce: 2, agents: true, buildsAtOnce: null, callsAtOnce: 4 },
  state: { type: "unreachable", since: SINCE, reason: "wsl.exe exited 1" },
  clones: [
    { repo: "Acme/Demo", path: "/home/reviewer-a/src/demo" },
    { repo: "globex/portal", path: "/home/reviewer-a/src/portal" },
  ],
});

describe("a host's row", () => {
  test("names its kind and says where its connection is", () => {
    const rows = hostRows([
      LOCAL,
      DISTRO,
      host("acme-box", { kind: { type: "ssh", alias: "acme-box" }, state: { type: "connecting" } }),
      host("acme-old", { kind: { type: "wsl", distro: "acme-old" }, state: { type: "out-of-date", helper: "0.1.0" } }),
    ]);
    expect(rows.map(({ kind, state }) => [kind, state])).toEqual([
      ["local", { text: "connected", tone: "success", reason: null }],
      // Parity N1: one word for a machine that is down, the board's MACHINE DOWN.
      ["wsl", { text: `machine down since ${clockTime(SINCE)}`, tone: "danger", reason: "wsl.exe exited 1" }],
      ["ssh", { text: "connecting", tone: "progress", reason: null }],
      ["wsl", { text: "helper out of date", tone: "attention", reason: "the host's helper is version 0.1.0, not this engine's" }],
    ]);
  });

  test("the one rule of a host that needs the user: unreachable or out of date, never connecting or connected", () => {
    expect(
      [{ type: "ok" }, { type: "connecting" }, { type: "unreachable", since: SINCE, reason: "x" }, { type: "out-of-date", helper: "0.1.0" }].map((state) =>
        hostNeedsYou(host("h", { state: state as HostView["state"] })),
      ),
    ).toEqual([false, false, true, true]);
  });

  test("an out-of-date helper's reason is a sentence, whether the engine names a version or says why", () => {
    const reasonOf = (helper: string) => hostRows([host("h", { state: { type: "out-of-date", helper } })])[0]?.state.reason;
    expect(reasonOf("0.3.1")).toBe("the host's helper is version 0.3.1, not this engine's");
    expect(reasonOf("0.3.1 (protocol 3)")).toBe("the host's helper is version 0.3.1 (protocol 3), not this engine's");
    expect(reasonOf("not installed")).toBe("the host's helper is not installed");
    expect(reasonOf("this build did not run on this host; Rescan tries it again")).toBe("this build did not run on this host; Rescan tries it again");
  });

  test("needs the user while it is unreachable or its helper is out of date", () => {
    const rows = hostRows([
      LOCAL,
      DISTRO,
      host("acme-box", { kind: { type: "ssh", alias: "acme-box" }, state: { type: "connecting" } }),
      host("acme-old", { kind: { type: "wsl", distro: "acme-old" }, state: { type: "out-of-date", helper: "0.1.0" } }),
    ]);
    expect(rows.map((row) => row.needsYou)).toEqual([false, true, false, true]);
  });

  test("only a host that is not the local one can be removed", () => {
    expect(hostRows([LOCAL, DISTRO]).map((row) => row.removable)).toEqual([false, true]);
  });

  test("lists each tool's path, or null when not found (S-b; its state is the card's tool row)", () => {
    expect(hostRows([LOCAL])[0]?.tools).toEqual([
      { tool: "claude", path: "/opt/acme/claude" },
      { tool: "gh", path: "/usr/bin/gh" },
      { tool: "git", path: null },
    ]);
  });

  test("lists no tools before the first probe", () => {
    expect(hostRows([DISTRO])[0]?.tools).toEqual([]);
  });

  describe("the PATH the helper searched (issue #24)", () => {
    const LAUNCHD = ["/usr/bin", "/bin", "/usr/sbin", "/sbin", "/Users/reviewer-a/.local/bin"];
    const SHELLS = ["/Users/reviewer-a/.nvm/versions/node/v26.13.0/bin", "/opt/homebrew/bin", ...LAUNCHD];
    const probed = (probe: Partial<NonNullable<HostView["probe"]>>) => hostRows([host("This Mac", { probe: { ...LOCAL.probe!, ...probe } })])[0]?.path;

    test("lists its folders in order, read from the shell, in an inactive line", () => {
      expect(probed({ path: SHELLS, pathFrom: "shell" })).toEqual({ folders: SHELLS, note: { text: PATH_FROM_SHELL, tone: "inactive" } });
    });

    test("a start from the Dock says so, inactive while the shell gave its PATH", () => {
      expect(probed({ path: SHELLS, pathFrom: "shell", startedWithoutShellPath: true })).toEqual({
        folders: SHELLS,
        note: { text: `${STARTED_WITHOUT_SHELL_PATH}: it uses the one your shell gives.`, tone: "inactive" },
      });
    });

    test("a start from the Dock whose shell gave none needs the user (attention)", () => {
      expect(probed({ path: LAUNCHD, pathFrom: "own", startedWithoutShellPath: true })).toEqual({
        folders: LAUNCHD,
        note: { text: NO_SHELL_PATH_LINE, tone: "attention" },
      });
    });

    test("the helper's own PATH otherwise says whose it is", () => {
      expect(probed({ path: LAUNCHD, pathFrom: "own" })).toEqual({ folders: LAUNCHD, note: { text: PATH_OWN, tone: "inactive" } });
    });

    test("none before the first probe, or from a helper that sends no PATH", () => {
      expect(hostRows([DISTRO])[0]?.path).toBeNull();
      expect(probed({})).toBeNull();
    });

    test("the card carries the attention line only when the shell gave none on a Dock start", () => {
      const card = (probe: Partial<NonNullable<HostView["probe"]>>) => hostCard(host("This Mac", { probe: { ...LOCAL.probe!, ...probe } }), true, true);
      expect(card({ path: LAUNCHD, pathFrom: "own", startedWithoutShellPath: true })).toMatchObject({ pathLine: NO_SHELL_PATH_LINE });
      expect(card({ path: SHELLS, pathFrom: "shell", startedWithoutShellPath: true })).toMatchObject({ pathLine: null });
      expect(card({ path: LAUNCHD, pathFrom: "own" })).toMatchObject({ pathLine: null });
    });
  });

  test("a missing root is not found, a root the scan has not seen has no mark", () => {
    const rows = hostRows([LOCAL, DISTRO]);
    expect(rows[0]?.roots).toEqual([
      { path: "/home/reviewer-a/Repositories", notFound: false },
      { path: "/home/reviewer-a/gone", notFound: true },
    ]);
    expect(rows[1]?.roots).toEqual([{ path: "/home/reviewer-a/src", notFound: false }]);
  });

  test("counts the clones found, and nothing before a scan", () => {
    const rows = hostRows([LOCAL, DISTRO, host("acme-new", { kind: { type: "wsl", distro: "acme-new" }, state: { type: "connecting" } })]);
    expect(rows.map((row) => row.clonesFound)).toEqual(["1 clone found", "2 clones found", null]);
    // Connected, but its first scan has not reported yet.
    expect(hostRows([host("This PC")])[0]?.clonesFound).toBeNull();
  });

  test("a clone of a repository an earlier host holds is unused, the name compared without ASCII case", () => {
    expect(hostRows([LOCAL, DISTRO]).map((row) => row.unused)).toEqual([
      [],
      [{ repo: "Acme/Demo", path: "/home/reviewer-a/src/demo", text: "unused: This PC has it" }],
    ]);
  });

  test("shows the saved path overrides, blank when the PATH one is used", () => {
    expect(hostRows([LOCAL]).map(({ claudePath, ghPath }) => [claudePath, ghPath])).toEqual([["/opt/acme/claude", ""]]);
  });
});

describe("a hosts.set list", () => {
  test("is every host's name, kind and saved settings, in order", () => {
    expect(configsOf([LOCAL, DISTRO])).toEqual([
      { name: "This PC", kind: { type: "local" }, settings: LOCAL.settings },
      { name: "globex", kind: { type: "wsl", distro: "globex" }, settings: DISTRO.settings },
    ]);
  });

  test("changes one host's settings and keeps the others'", () => {
    const list = withSettings(configsOf([LOCAL, DISTRO]), "globex", { cloneRoots: ["/home/reviewer-a/code"] });
    expect(list[0]?.settings).toEqual(LOCAL.settings);
    expect(list[1]?.settings).toEqual({ claudePath: null, ghPath: null, cloneRoots: ["/home/reviewer-a/code"], qaAddress: null, agentsAtOnce: 2, agents: true, buildsAtOnce: null, callsAtOnce: 4 });
  });

  test("moves a host up or down, and not past either end", () => {
    const list = configsOf([LOCAL, DISTRO]);
    expect(moved(list, "globex", -1).map((config) => config.name)).toEqual(["globex", "This PC"]);
    expect(moved(list, "This PC", -1).map((config) => config.name)).toEqual(["This PC", "globex"]);
    expect(moved(list, "globex", 1).map((config) => config.name)).toEqual(["This PC", "globex"]);
  });

  test("removes a host, or adds a distro by its name with no settings", () => {
    const list = configsOf([LOCAL, DISTRO]);
    expect(without(list, "globex").map((config) => config.name)).toEqual(["This PC"]);
    expect(withDistro(list, "acme").at(-1)).toEqual({
      name: "acme",
      kind: { type: "wsl", distro: "acme" },
      settings: { claudePath: null, ghPath: null, cloneRoots: [], qaAddress: null, agentsAtOnce: 2, agents: true, buildsAtOnce: null, callsAtOnce: 4 },
    });
  });

  test("offers only the distros that are not hosts yet", () => {
    const candidates = [
      { distro: "globex", hasClaude: true },
      { distro: "acme", hasClaude: false },
    ];
    expect(addableDistros([LOCAL, DISTRO], candidates)).toEqual([{ distro: "acme", hasClaude: false }]);
  });

  test("two lists are the same when every host's name, kind and settings are, whatever the key order", () => {
    const list = configsOf([LOCAL, DISTRO]);
    const reordered = list.map(({ settings, kind, name }) => ({ settings: { cloneRoots: [...settings.cloneRoots], ghPath: settings.ghPath, claudePath: settings.claudePath, qaAddress: settings.qaAddress, agentsAtOnce: 2, agents: true, buildsAtOnce: null, callsAtOnce: 4 }, kind: { ...kind }, name }));
    expect(sameConfigs(list, reordered)).toBe(true);
    expect(sameConfigs(list, moved(list, "globex", -1))).toBe(false);
    expect(sameConfigs(list, withSettings(list, "globex", { cloneRoots: ["/home/reviewer-a/code"] }))).toBe(false);
    expect(sameConfigs(list, withSettings(list, "This PC", { ghPath: "/usr/bin/gh" }))).toBe(false);
    expect(sameConfigs(list, without(list, "globex"))).toBe(false);
    expect(sameConfigs(withDistro(list, "acme"), withDistro(list, "acme-old"))).toBe(false);
  });

  test("a blank override means the tool on PATH", () => {
    expect([overrideOf("  "), overrideOf(" /opt/gh ")]).toEqual([null, "/opt/gh"]);
  });
});

describe("the GitHub and host notice", () => {
  test("GitHub's tone per state, one rule for the banner and About: ok success, limited attention, unreachable danger", () => {
    expect([githubTone("ok"), githubTone("limited"), githubTone("unreachable")]).toEqual(["success", "attention", "danger"]);
  });

  test("the notice for limited github says until hh:mm", () => {
    const until = "2026-11-02T09:30:00.000Z";
    expect(liveNotice({ state: "limited", resource: "graphql", until }, [])).toEqual({
      text: `GitHub rate-limited until ${clockTime(until)}`,
      tone: "attention",
    });
  });

  test("an unreachable GitHub says since when and why", () => {
    expect(liveNotice({ state: "unreachable", since: SINCE, reason: "connection refused" }, [])).toEqual({
      text: `GitHub unreachable since ${clockTime(SINCE)}: connection refused`,
      tone: "danger",
    });
  });

  test("an unreachable host says its name and since when, after GitHub's", () => {
    const awaited = { ...DISTRO, awaited: true };

    expect(liveNotice({ state: "ok" }, [LOCAL, awaited])).toEqual({
      text: `Machine globex is down since ${clockTime(SINCE)}`,
      tone: "danger",
    });
    expect(liveNotice({ state: "unreachable", since: SINCE, reason: "timeout" }, [awaited])?.text).toMatch(/^GitHub/);
  });

  test("the host notice names only an awaited unreachable host", () => {
    const down = (name: string, awaited: boolean) =>
      host(name, { kind: { type: "wsl", distro: name }, state: { type: "unreachable", since: SINCE, reason: "wsl.exe exited 1" }, awaited });
    // `awaited` is one fact: a rating waits for the host's clone, or the start step's login wait is held by it.
    const byRating = down("acme-rating", true);
    const byLogin = down("acme-login", true);
    const idle = down("globex", false);

    expect(liveNotice({ state: "ok" }, [LOCAL, idle])).toBeNull();
    expect(liveNotice({ state: "ok" }, [LOCAL, idle, byRating])?.text).toBe(`Machine acme-rating is down since ${clockTime(SINCE)}`);
    expect(liveNotice({ state: "ok" }, [LOCAL, idle, byLogin])?.text).toBe(`Machine acme-login is down since ${clockTime(SINCE)}`);
    expect(liveNotice({ state: "ok" }, [LOCAL, byLogin, byRating])?.text).toMatch(/^Machine acme-login /);
    // Awaited but connected (it came back): nothing to say.
    expect(liveNotice({ state: "ok" }, [LOCAL, { ...byRating, state: { type: "ok" } }])).toBeNull();
  });

  test("says nothing while GitHub and every host go through", () => {
    expect(liveNotice({ state: "ok" }, [LOCAL])).toBeNull();
  });
});

describe("the QA address", () => {
  test("a row shows the saved address, blank without one", () => {
    const withAddress = host("acme-box", { settings: { claudePath: null, ghPath: null, cloneRoots: [], qaAddress: "acme-box.ts.net", agentsAtOnce: 2, agents: true, buildsAtOnce: null, callsAtOnce: 4 } });
    expect(hostRows([withAddress, host("globex")]).map((row) => row.qaAddress)).toEqual(["acme-box.ts.net", ""]);
  });

  test("two lists that differ only in a host's address are not the same", () => {
    const list = configsOf([host("acme-box")]);
    expect(sameConfigs(list, withSettings(list, "acme-box", { qaAddress: "acme-box.ts.net", agentsAtOnce: 2, agents: true, buildsAtOnce: null, callsAtOnce: 4 }))).toBe(false);
  });

  test("a new distro has none", () => {
    expect(withDistro([], "globex")[0]?.settings.qaAddress).toBeNull();
  });
});

describe("Add SSH host", () => {
  const PASSED = testAnswerOf({
    steps: [
      { step: "reach", ok: true, warn: false, detail: "ssh connected" },
      { step: "gh", ok: false, warn: true, detail: "not found on the host's PATH" },
    ],
    passed: true,
  });
  const after = (...events: SshAddEvent[]): SshAdd => events.reduce(sshAddAfter, NO_SSH_ADD);
  const edited = (text: string): SshAddEvent => ({ kind: "edited", text });
  const started = (run: number): SshAddEvent => ({ kind: "test-started", run });
  const answered = (run: number, alias: string, answer = PASSED): SshAddEvent => ({ kind: "test-answered", run, alias, answer });

  test("a host is added named after its alias, with no settings", () => {
    const list = configsOf([host("This PC")]);
    expect(withSsh(list, "acme-box")).toEqual([
      ...list,
      { name: "acme-box", kind: { type: "ssh", alias: "acme-box" }, settings: { claudePath: null, ghPath: null, cloneRoots: [], qaAddress: null, agentsAtOnce: 2, agents: true, buildsAtOnce: null, callsAtOnce: 4 } },
    ]);
  });

  test("a step's row says how it went in its tone, and a warning passes", () => {
    expect(PASSED.passed).toBe(true);
    // Parity M2: each step named in boards 3.9's and 3.10's words, on the engine's typed step.
    expect(PASSED.steps).toEqual([
      { step: "reach", name: "reach", status: "ok", detail: "ssh connected", tone: "success" },
      { step: "gh", name: "code host", status: "warning", detail: "not found on the host's PATH", tone: "attention" },
    ]);
    const failed = testAnswerOf({ steps: [{ step: "reach", ok: false, warn: false, detail: "Connection refused" }], passed: false });
    expect(failed.steps).toEqual([{ step: "reach", name: "reach", status: "failed", detail: "Connection refused", tone: "danger" }]);
    const names = testAnswerOf({ steps: (["reach", "platform", "helper", "clock", "claude", "gh", "logins", "clones"] as const).map((step) => ({ step, ok: true, warn: false, detail: "" })), passed: true }).steps.map((row) => row.name);
    expect(names).toEqual(["reach", "system", "helper", "clock", "agent tool", "code host", "sign-ins", "clones"]);
    expect(TEST_PASSED_NEXT).toBe("Jarvis clones a repository when you tie it to this machine.");
    // Parity N4: board 3.10 gives that sentence only with the clones step's warning (no clones found).
    const withClones = testAnswerOf({ steps: [{ step: "clones", ok: true, warn: false, detail: "1 clone found" }], passed: true });
    const noClones = testAnswerOf({ steps: [{ step: "clones", ok: false, warn: true, detail: "no clones found" }], passed: true });
    expect([saysItClones(withClones), saysItClones(noClones), saysItClones({ ...noClones, passed: false })]).toEqual([false, true, false]);
  });

  test("the verdict: green Passed with no warning, gold with its warnings named, red when it did not pass", () => {
    const clean = testAnswerOf({ steps: [{ step: "reach", ok: true, warn: false, detail: "ssh connected" }], passed: true });
    const two = testAnswerOf({
      steps: [
        { step: "gh", ok: false, warn: true, detail: "not found on the host's PATH" },
        { step: "clones", ok: false, warn: true, detail: "no clones found" },
      ],
      passed: true,
    });
    const failed = testAnswerOf({ steps: [], passed: false });
    expect([testVerdict(clean, "acme-box"), testVerdict(PASSED, "acme-box"), testVerdict(two, "acme-box"), testVerdict(failed, "down")]).toEqual([
      { text: "Passed.", tone: "success" },
      { text: "Passed with 1 warning: not found on the host's PATH.", tone: "attention" },
      { text: "Passed with 2 warnings: not found on the host's PATH; no clones found.", tone: "attention" },
      { text: "The test of down did not pass.", tone: "danger" },
    ]);
  });

  test("Add opens only once the alias's test passed", () => {
    expect(mayAdd(after(edited("acme-box")))).toBe(false);
    expect(mayAdd(after(edited("acme-box"), started(1)))).toBe(false);
    expect(mayAdd(after(edited("acme-box"), started(1), answered(1, "acme-box")))).toBe(true);
    const failed = testAnswerOf({ steps: [], passed: false });
    expect(mayAdd(after(edited("acme-box"), started(1), answered(1, "acme-box", failed)))).toBe(false);
    expect(mayAdd(after(edited("acme-box"), started(1), answered(1, "acme-box", refusedTest(["no"]))))).toBe(false);
  });

  test("an edit closes Add, even one that comes back to the tested alias", () => {
    const passed = after(edited("acme-box"), started(1), answered(1, "acme-box"));
    expect(mayAdd(sshAddAfter(passed, edited("acme-box2")))).toBe(false);
    expect(sshAddAfter(passed, edited("acme-box2")).answer).toBeNull();
    expect(mayAdd(after(edited("acme-box"), started(1), answered(1, "acme-box"), edited("x"), edited("acme-box")))).toBe(false);
  });

  test("the alias is the field's text trimmed", () => {
    expect(aliasOf(after(edited("  acme-box ")))).toBe("acme-box");
  });

  test("a test in flight marks only its own alias, and a second alias may test beside it", () => {
    const first = after(edited("acme-box"), started(1));
    expect(isTesting(first)).toBe(true);
    const other = sshAddAfter(first, edited("globex-box"));
    expect(isTesting(other)).toBe(false);
    const both = sshAddAfter(other, started(2));
    expect(both.testing).toEqual(["acme-box", "globex-box"]);
    expect(isTesting(sshAddAfter(both, edited("acme-box")))).toBe(true);
  });

  test("an answer after an edit counts for nothing, but ends that alias's working state", () => {
    const moved = after(edited("acme-box"), started(1), edited("globex-box"));
    const late = sshAddAfter(moved, answered(1, "acme-box"));
    expect([late.answer, mayAdd(late), late.testing]).toEqual([null, false, []]);

    // Away and back while it runs: the edit still discarded it.
    const back = after(edited("acme-box"), started(1), edited("x"), edited("acme-box"));
    expect(isTesting(back)).toBe(true);
    const ended = sshAddAfter(back, answered(1, "acme-box"));
    expect([isTesting(ended), mayAdd(ended)]).toEqual([false, false]);
  });

  test("the first test's answer does not touch the second's", () => {
    const both = after(edited("acme-box"), started(1), edited("globex-box"), started(2));
    const first = sshAddAfter(both, answered(1, "acme-box"));
    expect([mayAdd(first), isTesting(first)]).toEqual([false, true]);
    const second = sshAddAfter(first, answered(2, "globex-box"));
    expect([mayAdd(second), isTesting(second)]).toEqual([true, false]);
  });

  test("the field holds still while the host is being added, and a refusal gives it back", () => {
    const passed = after(edited("acme-box"), started(1), answered(1, "acme-box"));
    expect(passed.adding).toBe(false);
    const adding = sshAddAfter(passed, { kind: "add-started" });
    expect(adding.adding).toBe(true);
    expect(sshAddAfter(adding, edited("typed-meanwhile"))).toEqual(adding);
    const refused = sshAddAfter(adding, { kind: "add-refused" });
    expect([refused.adding, refused.text, mayAdd(refused)]).toEqual([false, "acme-box", true]);
    expect(sshAddAfter(adding, { kind: "added" }).adding).toBe(false);
  });

  test("Cancel drops the alias, the tests in flight and their answer: a late one opens no Add", () => {
    const passed = after(edited("acme-box"), started(1), answered(1, "acme-box"), edited("globex-box"), started(2));
    const cancelled = sshAddAfter(passed, { kind: "cancelled" });
    expect(cancelled).toEqual(NO_SSH_ADD);
    const late = sshAddAfter(after({ kind: "cancelled" }, edited("initech-box"), started(3)), answered(2, "globex-box"));
    expect([mayAdd(late), late.answer, isTesting(late)]).toEqual([false, null, true]);
  });

  test("an added host empties the field and closes Add; another test goes on", () => {
    const both = after(edited("acme-box"), started(1), edited("globex-box"), started(2), answered(2, "globex-box"));
    const added = sshAddAfter(both, { kind: "added" });
    expect([added.text, added.answer, mayAdd(added), added.testing]).toEqual(["", null, false, ["acme-box"]]);
  });
});

describe("which host cards are open", () => {
  const ok = (name: string) => host(name, { kind: { type: "ssh", alias: name } });
  const down = (name: string) => host(name, { kind: { type: "ssh", alias: name }, state: { type: "unreachable", since: SINCE, reason: "timed out" } });
  const openOf = (cards: ReturnType<typeof hostCardsAt>, names: string[]) => names.map((name) => isCardOpen(cards, name));

  test("at the start the only host opens, and a host that needs the user; no other", () => {
    expect(openOf(hostCardsAt(hostRows([ok("a")])), ["a"])).toEqual([true]);
    expect(openOf(hostCardsAt(hostRows([ok("a"), down("b"), ok("c")])), ["a", "b", "c"])).toEqual([false, true, false]);
  });

  test("the section names the hosts that need the user, the first to show: none while all are well (S-a)", () => {
    expect(hostsNeedingYou(hostRows([ok("a"), ok("b")]))).toBeNull();
    // Parity N1, P5-R31: a machine that is down is down, in red; "needs you" is only gold.
    expect(hostsNeedingYou(hostRows([ok("a"), down("b"), ok("c")]))).toEqual({ text: "1 machine is down: b", first: "b", tone: "danger" });
    expect(hostsNeedingYou(hostRows([down("a"), down("b")]))).toEqual({ text: "2 machines are down: a, b", first: "a", tone: "danger" });
    const old = host("old", { kind: { type: "ssh", alias: "old" }, state: { type: "out-of-date", helper: "0.1.0" } });
    expect(hostsNeedingYou(hostRows([ok("a"), old]))).toEqual({ text: "1 machine needs you: old", first: "old", tone: "attention" });
    // Re-review 2 M5: a machine down does not hide one that needs the user.
    expect(hostsNeedingYou(hostRows([down("a"), old]))).toEqual({ text: "1 machine is down: a; 1 needs you: old", first: "a", tone: "danger" });
  });

  test("a second host coming keeps the first open", () => {
    const start = hostCardsAt(hostRows([ok("a")]));
    expect(openOf(hostCardsAfter(start, hostRows([ok("a"), ok("b")])), ["a", "b"])).toEqual([true, false]);
  });

  test("a host opens each time it comes to need the user; back well, it stays as it was", () => {
    let cards = hostCardsAt(hostRows([ok("a"), ok("b")]));
    cards = hostCardsAfter(cards, hostRows([ok("a"), down("b")]));
    expect(isCardOpen(cards, "b")).toBe(true);
    cards = hostCardsAfter(cards, hostRows([ok("a"), ok("b")]));
    expect(isCardOpen(cards, "b")).toBe(true);
    cards = toggledCard(cards, "b");
    expect(isCardOpen(cards, "b")).toBe(false);
    cards = hostCardsAfter(cards, hostRows([ok("a"), down("b")]));
    expect(isCardOpen(cards, "b")).toBe(true);
  });

  test("a card shut while its host still needs the user stays shut, and nothing changed is the same cards", () => {
    let cards = hostCardsAt(hostRows([ok("a"), down("b")]));
    cards = toggledCard(cards, "b");
    const again = hostCardsAfter(cards, hostRows([ok("a"), down("b")]));
    expect(again).toBe(cards);
    expect(isCardOpen(again, "b")).toBe(false);
  });
});

describe("the first launch's machine cards (board 3.1, D3, P5-R2)", () => {
  const ready = (name: string, overrides: Partial<HostView> = {}): HostView => ({ ...LOCAL_HOST, name, ...overrides });
  // The engine proposes (Ruling P5-C6): the HUD reads `proposed`, never `hasClaude`.
  const ubuntu = { distro: "Ubuntu-24.04", hasClaude: true, proposed: true };
  const debian = { distro: "Debian", hasClaude: false, proposed: false };

  test("a machine's tick is its stored setting, which the engine keeps (D3, D4)", () => {
    expect(machineCards([ready("This machine")], [], NO_PICKS)[0]).toMatchObject({ kind: "host", ticked: true, lines: [] });
  });

  test("an_unticked_card_says_nothing_is_installed_here", () => {
    const off = ready("This machine", { settings: { ...LOCAL_HOST.settings, agents: false } });
    const [local, candidate] = machineCards([off], [debian], NO_PICKS);
    expect(local?.lines).toEqual([NOTHING_INSTALLED]);
    expect(candidate).toMatchObject({ kind: "candidate", ticked: false });
    expect(candidate?.lines[0]).toBe("Not ticked: nothing is installed here.");
  });

  test("a_proposed_wsl_card_is_ticked_and_says_claude_code_found_only", () => {
    const [, card] = machineCards([ready("This machine")], [ubuntu], NO_PICKS);
    expect(card).toMatchObject({ kind: "candidate", name: "Ubuntu-24.04", ticked: true, proposed: true, found: "Claude Code found" });
    // No tool rows before Continue (P5-R2): a candidate is no host, and nothing has run in it.
    expect(card && "tools" in card).toBe(false);
    // The user's untick of the proposal is staged, never sent.
    expect(machineCards([ready("This machine")], [ubuntu], { taken: new Set(), declined: new Set(["Ubuntu-24.04"]) })[1]).toMatchObject({ ticked: false, proposed: false });
    // A distro the engine did not propose is not ticked, whatever its look found.
    expect(machineCards([ready("This machine")], [{ ...ubuntu, proposed: false }], NO_PICKS)[1]).toMatchObject({ ticked: false });
  });

  test("the_card_names_the_helper_before_the_tick", () => {
    const [, proposed, unticked] = machineCards([ready("This machine")], [ubuntu, debian], NO_PICKS);
    const line = "Jarvis puts its helper in Ubuntu-24.04 (one file in your home folder there). It installs nothing else.";
    expect(proposed?.lines).toEqual([line]);
    expect(unticked?.lines).toEqual([NOTHING_INSTALLED, "Jarvis puts its helper in Debian (one file in your home folder there). It installs nothing else."]);
  });

  test("an_untick_says_the_helper_is_removed", () => {
    expect(untickDetail("Ubuntu-24.04")).toBe("Jarvis stops its helper in Ubuntu-24.04 and removes the helper file there. Agents no longer run there.");
  });

  test("continue adds the proposed candidates", () => {
    expect(continueList([ready("This machine")], [], NO_PICKS)).toBeNull();
    const list = continueList([ready("This machine")], [ubuntu, debian], NO_PICKS);
    expect(list?.map(({ name, kind, settings }) => [name, kind.type, settings.agents])).toEqual([
      ["This machine", "local", true],
      ["Ubuntu-24.04", "wsl", true],
    ]);
    expect(proposedDistros([ready("This machine")], [ubuntu, debian], NO_PICKS)).toEqual(["Ubuntu-24.04"]);
  });

  test("no agent tool anywhere", () => {
    const noClaude = ready("This machine", { probe: { ...LOCAL_HOST.probe!, claude: null } });
    expect(noAgentToolAnywhere([noClaude], [debian])).toBe(true);
    expect(noAgentToolAnywhere([noClaude], [ubuntu])).toBe(false);
    // Before the first probe nothing is known: no plan line yet.
    expect(noAgentToolAnywhere([ready("This machine", { probe: null })], [])).toBe(false);
  });

  test("an added machine names its distro or alias once", () => {
    const wsl = ready("Ubuntu-24.04", { kind: { type: "wsl", distro: "Ubuntu-24.04" } });
    const box = ready("box", { kind: { type: "ssh", alias: "box" } });
    const named = ready("Build box", { kind: { type: "ssh", alias: "build-box" } });
    expect(machineCards([ready("This machine"), wsl, box, named], [], NO_PICKS).map((card) => card.platform)).toEqual(["Linux", "WSL", "SSH", "SSH · build-box"]);
  });

  test("a down machine's tool rows are its last facts, dimmed as an unticked card's: no green ✓ (P5-R37)", () => {
    const down = ready("box", { kind: { type: "ssh", alias: "box" }, state: { type: "unreachable", since: "2026-11-28T09:12:00Z", reason: "timed out" } });
    const card = hostCard(down, true, true, null, "settings");
    expect(card.kind === "host" && card.tools?.map((row) => row.tone)).toEqual(["off", "off", "off"]);
    expect(hostCard(ready("box"), true, true, null, "settings")).toMatchObject({ tools: [{ tone: "found" }, { tone: "found" }, { tone: "found" }] });
  });

  test("Settings' unticked local machine says Jarvis runs here, its rows kept (P5-R29, board 3.9)", () => {
    const local = ready("This machine", { settings: { ...LOCAL_HOST.settings, agents: false } });
    expect(hostCard(local, false, true, null, "settings")).toMatchObject({ lines: [JARVIS_RUNS_HERE] });
    expect(hostCard(local, false, true, null, "settings")).toMatchObject({ kind: "host", tools: expect.any(Array) });
    expect(JARVIS_RUNS_HERE).toBe("Jarvis runs here. No agents run here, so Jarvis installs nothing here.");
    // The first launch keeps board 3.1's line.
    expect(hostCard(local, false, true).lines).toEqual([NOTHING_INSTALLED]);
    // Board 3.9 (bounded resources): every Settings card has its room line; the first launch's none.
    expect(hostCard(local, false, true, null, "settings")).toMatchObject({ room: { disk: "Not read yet", memory: null, low: null, note: null } });
    expect(hostCard(local, false, true)).toMatchObject({ room: null });
  });

  test("this machine is named by its system, the engine's word (P5-R25, boards 3.1 and 3.2)", () => {
    const platforms = (["Windows", "macOS", "Linux"] as const).map((system) => machineCards([ready("This machine", { system })], [], NO_PICKS)[0]!.platform);
    expect(platforms).toEqual(["Windows", "macOS", "Linux"]);
    expect(machinesLead([ready("This PC", { system: "Windows" })])).toBe("Jarvis runs on this PC. Agents run only on the machines you tick.");
    expect(machinesLead([ready("This Mac", { system: "macOS" })])).toBe("Jarvis runs on this Mac. Agents run only on the machines you tick.");
    expect(machinesLead([ready("This machine", { system: "Linux" })])).toBe("Jarvis runs on this machine. Agents run only on the machines you tick.");
    expect(machinesLead([])).toBe("Jarvis runs on this machine. Agents run only on the machines you tick.");
  });

  test("this_pc_with_no_agent_tool_shows_jarvis_s_untick_proposal_and_its_reason (P5-C6)", () => {
    const why = "This machine has no agent tool: install Claude Code to run agents here.";
    const local = { ...ready("This machine", { probe: { ...LOCAL_HOST.probe!, claude: null } }), proposed: false, proposedWhy: why };
    const [card] = machineCards([local], [], NO_PICKS);
    // The stored tick is on; Jarvis proposes it off, and the card shows the proposal with no Install.
    expect(card).toMatchObject({ kind: "host", ticked: false, lines: [why, NOTHING_INSTALLED] });
    expect(card?.kind === "host" ? card.tools?.map((row) => row.button) : null).toEqual([null, null, null]);
    // Continue takes the proposal: the machine is stored unticked.
    expect(continueList([local], [], NO_PICKS)?.map(({ settings }) => settings.agents)).toEqual([false]);
    // The user's own tick overrides it: Install shows, and Continue changes nothing.
    const taken = { ...NO_PICKS, taken: new Set(["This machine"]) };
    const [mine] = machineCards([local], [], taken);
    expect(mine).toMatchObject({ ticked: true, lines: [] });
    expect(mine?.kind === "host" ? mine.tools?.[0]?.button : null).toEqual({ kind: "install", label: "Install" });
    expect(continueList([local], [], taken)).toBeNull();
  });

  test("a declined proposal stays out of what Continue sends", () => {
    expect(continueList([ready("This machine")], [ubuntu], { taken: new Set(), declined: new Set(["Ubuntu-24.04"]) })).toBeNull();
  });

  test("sameConfigs sees the tick and agents at once", () => {
    const base = configsOf([ready("This machine")]);
    expect(sameConfigs(base, withSettings(base, "This machine", { agents: false }))).toBe(false);
    expect(sameConfigs(base, withSettings(base, "This machine", { agentsAtOnce: 3 }))).toBe(false);
  });
});
