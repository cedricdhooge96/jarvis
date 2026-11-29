import { describe, expect, test } from "vitest";
import type { HostView } from "../protocol/generated/HostView";
import type { RepoView } from "../protocol/generated/RepoView";
import { LOCAL_HOST } from "../transport/localHost";
import { chipsOf, cloneFolderOf, cloneFolderWords, cloneMachines, fromHomePath, homePath, connectRows, foundRepos, NO_REPO_PICKS, picked, repoOfLink, tiedOn, withRow } from "./connectRepos";

const host = (name: string, clones: { repo: string; path: string }[] = [], cloneRoots: string[] = [], agents = true): HostView => ({
  ...LOCAL_HOST,
  name,
  kind: { type: "ssh", alias: name },
  clones,
  settings: { ...LOCAL_HOST.settings, cloneRoots, agents },
});
const connected = (repo: string): RepoView => ({ repo, access: null, clones: [] }) as unknown as RepoView;

describe("the Repositories screen's model (board 3.4, P5-R11)", () => {
  test("found_clones_list_each_machine_that_holds_them, but the connected ones", () => {
    const hosts = [host("Ubuntu", [{ repo: "acme/demo", path: "~/Repositories/demo" }]), host("build-box", [{ repo: "acme/demo", path: "~/Repositories/demo" }, { repo: "acme/api", path: "~/src/api" }])];
    expect(foundRepos(hosts, [connected("acme/api")])).toEqual([
      {
        repo: "acme/demo",
        holders: [
          { machine: "Ubuntu", path: "~/Repositories/demo" },
          { machine: "build-box", path: "~/Repositories/demo" },
        ],
      },
    ]);
  });

  test("an unticked machine is no chip: nothing goes to it (spec §5.3)", () => {
    const hosts = [host("Ubuntu", [{ repo: "acme/demo", path: "~/d" }]), host("nas", [], [], false)];
    expect(chipsOf([{ machine: "Ubuntu", path: "~/d" }], hosts, [], null).map((chip) => chip.machine)).toEqual(["Ubuntu"]);
  });

  test("a chip says Jarvis clones it only where the engine will clone (P5-R32, P5-R33)", () => {
    const hosts = [host("Ubuntu", [{ repo: "acme/api", path: "~/api" }]), { ...host("build-box", [], ["~/src"]), cloneFolder: "~/src" }];
    // Ubuntu holds the clone: under All nothing is cloned elsewhere.
    expect(chipsOf([{ machine: "Ubuntu", path: "~/api" }], hosts, [], "Ubuntu").map(({ machine, note, ticked }) => [machine, note, ticked])).toEqual([
      ["Ubuntu", null, false],
      ["build-box", "not on this machine", false],
    ]);
    // A tied machine without the clone gets one.
    expect(chipsOf([], hosts, ["build-box"], "Ubuntu")[1]?.note).toBe("no clone: Jarvis clones it into ~/src");
    expect(chipsOf([], hosts, ["build-box"], "Ubuntu")[0]?.note).toBe("not on this machine");
    expect(chipsOf([], [{ ...hosts[1]!, cloneFolder: null }], ["build-box"], null)[0]?.note).toBe("no clone: Jarvis clones it into its first clone folder");
    // No chip and no clone anywhere: the engine's one machine (`firstLaunch.clonesOn`) clones it.
    expect(chipsOf([], hosts, [], "build-box").map((chip) => chip.note)).toEqual(["not on this machine", "no clone: Jarvis clones it into ~/src"]);
  });

  test("a path inside the machine's home reads ~/…; any other in full (P5-R36)", () => {
    expect(homePath("/home/dev/Repositories", "/home/dev")).toBe("~/Repositories");
    expect(homePath("/home/dev", "/home/dev")).toBe("~");
    expect(homePath("/home/dev/", "/home/dev")).toBe("~/");
    expect(homePath("/home/developer/code", "/home/dev")).toBe("/home/developer/code");
    expect(homePath("/srv/code", "/home/dev")).toBe("/srv/code");
    expect(homePath("/home/dev/code", null)).toBe("/home/dev/code");
    expect([fromHomePath("~/src", "/home/dev"), fromHomePath("~", "/home/dev/"), fromHomePath("/srv/x", "/home/dev"), fromHomePath("~/src", null)]).toEqual(["/home/dev/src", "/home/dev", "/srv/x", "~/src"]);
    expect(cloneFolderWords({ cloneFolder: "/home/dev/code", probe: { ...LOCAL_HOST.probe!, home: "/home/dev" } })).toBe("~/code");
  });

  test("the_clone_line_names_the_machine_the_engine_will_use (P5-R32, P5-R33)", () => {
    const rows = (picks: [string, { ticked: boolean; machines: string[] }][], found = [{ repo: "acme/demo", holders: [] as { machine: string; path: string }[] }]) => connectRows(found, new Map(picks), []);
    // Nothing ticked: no machine will clone, no line.
    expect(cloneMachines(rows([]), "Ubuntu")).toEqual([]);
    // A ticked row with no chip and no clone: the engine's machine.
    expect(cloneMachines(rows([["acme/demo", { ticked: true, machines: [] }]]), "Ubuntu")).toEqual(["Ubuntu"]);
    expect(cloneMachines(rows([["acme/demo", { ticked: true, machines: [] }]]), null)).toEqual([]);
    // A clone on any machine under All: nothing is cloned.
    expect(cloneMachines(rows([["acme/demo", { ticked: true, machines: [] }]], [{ repo: "acme/demo", holders: [{ machine: "box", path: "~/d" }] }]), "Ubuntu")).toEqual([]);
    // Chips: each tied machine without the clone, once.
    const tied = rows(
      [
        ["acme/demo", { ticked: true, machines: ["box", "Ubuntu"] }],
        ["acme/api", { ticked: true, machines: ["Ubuntu"] }],
      ],
      [
        { repo: "acme/demo", holders: [{ machine: "box", path: "~/d" }] },
        { repo: "acme/api", holders: [] },
      ],
    );
    expect(cloneMachines(tied, "box")).toEqual(["Ubuntu"]);
  });

  test("the_repositories_screen_ticks_nothing_by_itself: a row starts unticked; a machine's tick ticks its row", () => {
    const rows = connectRows([{ repo: "acme/demo", holders: [] }], NO_REPO_PICKS, []);
    expect(rows.map((row) => [row.repo, row.ticked])).toEqual([["acme/demo", false]]);
    const after = tiedOn(NO_REPO_PICKS, "acme/demo", "Ubuntu", true);
    expect(after.get("acme/demo")).toEqual({ ticked: true, machines: ["Ubuntu"] });
    // An untick of the row keeps its machines: a tick again brings them back.
    expect(picked(after, "acme/demo", false).get("acme/demo")).toEqual({ ticked: false, machines: ["Ubuntu"] });
  });

  test("a pasted or picked row is the user's own: it shows ticked, after the found ones", () => {
    const picks = withRow(NO_REPO_PICKS, "acme/new");
    const rows = connectRows([{ repo: "acme/demo", holders: [] }], picks, []);
    expect(rows.map((row) => [row.repo, row.ticked])).toEqual([
      ["acme/demo", false],
      ["acme/new", true],
    ]);
  });

  test("the clone folder is the engine's answer (P5-R24), never the first clone folder: a home-only machine clones into ~/Repositories", () => {
    // P5-R23: the machine's only clone folder is its home; the engine clones into <home>/Repositories.
    const fresh = { ...host("a", [], ["/home/u"]), cloneFolder: "/home/u/Repositories" };
    expect(cloneFolderOf(fresh)).toBe("/home/u/Repositories");
    expect(cloneFolderWords(fresh)).toBe("/home/u/Repositories");
    // Not known before the machine's probe named its home: the line says what it is.
    const unknown = { ...host("a", [], ["/home/u"]), cloneFolder: null };
    expect(cloneFolderOf(unknown)).toBeNull();
    expect(cloneFolderWords(unknown)).toBe("its first clone folder");
  });

  test("a repository connected meanwhile is no row of the found list, even one the user added (review I1)", () => {
    const picks = withRow(tiedOn(NO_REPO_PICKS, "acme/demo", "Ubuntu", true), "acme/new");
    const rows = connectRows([{ repo: "acme/demo", holders: [] }], picks, [connected("acme/new"), connected("ACME/demo")]);
    expect(rows).toEqual([]);
  });

  test("a pasted link names its repository: a repository page, an issue, a reference", () => {
    expect(repoOfLink("https://github.com/acme/demo")).toEqual({ repo: "acme/demo" });
    expect(repoOfLink("https://github.com/acme/demo.git")).toEqual({ repo: "acme/demo" });
    expect(repoOfLink("github.com/acme/demo/tree/main")).toEqual({ repo: "acme/demo" });
    expect(repoOfLink("https://github.com/acme/demo/issues/12")).toEqual({ repo: "acme/demo" });
    expect(repoOfLink("acme/demo#12")).toEqual({ repo: "acme/demo" });
    expect(repoOfLink(" acme/demo ")).toEqual({ repo: "acme/demo" });
    expect(repoOfLink("https://github.com/orgs/acme/projects/3")).toEqual({ why: "A board link names no repository. Paste a repository or issue link." });
    expect(repoOfLink("hello")).toEqual({ why: "Not a repository or issue link: hello" });
  });
});
