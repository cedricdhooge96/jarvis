import { describe, expect, test } from "vitest";
import type { HostView } from "../protocol/generated/HostView";
import { LOCAL_HOST } from "../transport/localHost";
import type { RepoView } from "../protocol/generated/RepoView";
import { added, cloneLine, failedClonesOf, type Order, machinesToAdd, moved, removed, tieOf, tieOfTicks, tieRows, ticked } from "./ties";

const host = (name: string, agents = true): HostView => ({
  ...LOCAL_HOST,
  name,
  kind: name === "This machine" ? { type: "local" } : { type: "ssh", alias: name },
  settings: { ...LOCAL_HOST.settings, agents },
});

describe("the Tie (D10, P5-R5)", () => {
  test("a value that is no Tie reads as All, the row's default", () => {
    expect(tieOf({ kind: "order", machines: ["a", "b"] })).toEqual({ kind: "order", machines: ["a", "b"] });
    expect(tieOf({ kind: "all" })).toEqual({ kind: "all" });
    expect(tieOf(null)).toEqual({ kind: "all" });
    expect(tieOf({ kind: "order", machines: [3] })).toEqual({ kind: "all" });
  });

  test("ticks keep the order the user ticked them in; no tick leaves the row out (All)", () => {
    expect(ticked(["a"], "b", true)).toEqual(["a", "b"]);
    expect(ticked(["a", "b"], "a", false)).toEqual(["b"]);
    expect(ticked(["a"], "a", true)).toEqual(["a"]);
    expect(tieOfTicks(["b", "a"])).toEqual({ kind: "order", machines: ["b", "a"] });
    expect(tieOfTicks([])).toBeNull();
  });

  test("up, down, add and remove change an order; removing its last name never makes it All", () => {
    const order: Order = { kind: "order", machines: ["a", "b", "c"] };
    expect(moved(order, "b", -1)).toEqual({ kind: "order", machines: ["b", "a", "c"] });
    expect(moved(order, "c", 1)).toEqual(order);
    expect(added(order, "d")).toEqual({ kind: "order", machines: ["a", "b", "c", "d"] });
    expect(removed({ kind: "order", machines: ["a"] }, "a")).toEqual({ kind: "order", machines: [] });
  });

  test("an order's rows say which machine is gone or unticked, from the snapshot's machines", () => {
    const rows = tieRows({ kind: "order", machines: ["old-box", "nas", "This machine"] }, [host("This machine"), host("nas", false)]);
    expect(rows.map(({ name, state }) => [name, state])).toEqual([
      ["old-box", "gone"],
      ["nas", "unticked"],
      ["This machine", "here"],
    ]);
    expect(machinesToAdd({ kind: "order", machines: ["nas"] }, [host("This machine"), host("nas"), host("off", false)])).toEqual(["This machine"]);
  });

  test("a clone's line: found, cloning, failed with its reason, missing", () => {
    expect(cloneLine({ kind: "found", path: "~/r/demo" })).toEqual({ mark: "ok", words: "cloned: ~/r/demo", again: false });
    expect(cloneLine({ kind: "cloning" })).toEqual({ mark: "run", words: "cloning…", again: false });
    expect(cloneLine({ kind: "failed", reason: "disk full" })).toEqual({ mark: "bad", words: "clone failed: disk full", again: true });
    // P5-R33: a machine the engine does not clone on says only that it lacks the clone (a clone it makes reads cloning…).
    expect(cloneLine({ kind: "missing" })).toEqual({ mark: "off", words: "not on this machine", again: false });
  });
});

describe("the failed clones of a repository (P5-R39)", () => {
  test("each failed clone of the repository, the machines in order; none for another repository", () => {
    const repos = [
      { repo: "acme/api", clones: [{ host: "This machine", state: { kind: "failed", reason: "Repository not found" } }, { host: "box", state: { kind: "cloning" } }] },
      { repo: "acme/demo", clones: [{ host: "This machine", state: { kind: "failed", reason: "x" } }] },
    ] as unknown as RepoView[];
    expect(failedClonesOf(repos, "acme/api")).toEqual([{ host: "This machine", state: { kind: "failed", reason: "Repository not found" } }]);
    expect(failedClonesOf(repos, "acme/web")).toEqual([]);
  });
});
