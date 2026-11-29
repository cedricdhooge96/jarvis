import { describe, expect, test } from "vitest";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { RepoView } from "../protocol/generated/RepoView";
import {
  boundsRefusal,
  c4Risk,
  inboxRepoSettings,
  remoteRaises,
  REPO_DEFAULTS,
  REPO_SETTING_VALUES,
  repoOffer,
  REPO_SETTING_KEYS,
  repoRowsOf,
} from "./repoSettings";

/** The repositories of the open batches. */
const run = ["globex/api", "acme/demo"];

function doc(id: string, repo: string, at: string, values: object): InboxEntry {
  return { id, kind: "repoSettings", repo, ...values, at, doneAt: at, note: null } as InboxEntry;
}

describe("repoSettings", () => {
  test("rows_are_the_batches_repositories_and_those_set_here", () => {
    const inbox = [doc("1-repoSettings-a", "acme/web", "2026-11-07T09:00:00Z", { workerFloor: "c2/medium" })];
    expect(repoRowsOf(run, inbox, []).map((row) => row.repo)).toEqual(["acme/demo", "acme/web", "globex/api"]);
    expect(repoRowsOf([], inbox, []).map((row) => row.repo)).toEqual(["acme/web"]);
    expect(repoRowsOf([], [], [])).toEqual([]);
    // A connected repository has its row too, with no Run (user-flow P1: `repos`, the snapshot's).
    const connected = [{ repo: "acme/api" }] as unknown as RepoView[];
    expect(repoRowsOf([], inbox, connected).map((row) => row.repo)).toEqual(["acme/api", "acme/web"]);
  });

  test("a_value_not_set_here_is_the_default_with_its_source", () => {
    const inbox = [
      // The newest doc of a repository is its whole layer: the older one's ceiling is gone.
      doc("2-repoSettings-b", "acme/demo", "2026-11-07T09:10:00Z", { workerFloor: "c2/medium" }),
      doc("1-repoSettings-a", "acme/demo", "2026-11-07T09:00:00Z", { workerFloor: "c2/medium", workerCeiling: "c2/high" }),
    ];
    const [demo] = repoRowsOf(run, inbox, []);
    expect(demo!.settings).toEqual([
      { key: "workerFloor", value: "c2/medium", source: "set here" },
      { key: "workerCeiling", value: "c3/high", source: "default" },
    ]);
    expect(demo!.overrides).toEqual({ workerFloor: "c2/medium" });
    // Of one time, the later id wins.
    const tie = [doc("3-repoSettings-c", "acme/demo", "2026-11-07T09:10:00Z", { workerCeiling: "c4/high" }), ...inbox];
    expect(repoRowsOf(run, tie, [])[0]!.overrides).toEqual({ workerCeiling: "c4/high" });
  });

  test("the_doc_the_engine_took_last_is_the_layer_whatever_its_writers_clock", () => {
    // W3: device A's clock runs a minute ahead; device B writes after A's doc was taken.
    const ahead = { ...doc("1793955660000-repoSettings-a", "acme/demo", "2026-11-07T09:01:00Z", { workerCeiling: "c4/high" }), doneAt: "2026-11-07T09:00:00.100Z" } as InboxEntry;
    const behind = { ...doc("1793955600000-repoSettings-b", "acme/demo", "2026-11-07T09:00:00Z", { workerCeiling: "c2/high" }), doneAt: "2026-11-07T09:00:05Z" } as InboxEntry;
    expect(repoRowsOf(run, [ahead, behind], [])[0]!.overrides).toEqual({ workerCeiling: "c2/high" });
    // A doc not taken yet is the newest: the HUD shows what it wrote last.
    const sent = { ...doc("1793955500000-repoSettings-c", "acme/demo", "2026-11-07T08:58:00Z", { workerFloor: "c2/high" }), doneAt: null } as InboxEntry;
    expect(repoRowsOf(run, [ahead, behind, sent], [])[0]!.overrides).toEqual({ workerFloor: "c2/high" });
  });

  test("use_default_drops_the_key_from_the_doc", () => {
    const now = Date.parse("2026-11-07T10:00:00Z");
    const sent = inboxRepoSettings("acme/demo", { workerFloor: "c2/medium", workerCeiling: undefined }, now);
    expect(Object.keys(sent).toSorted()).toEqual(["at", "doneAt", "kind", "note", "repo", "workerFloor"]);
    expect(sent).not.toHaveProperty("workerCeiling");
    expect(sent).toEqual({ kind: "repoSettings", repo: "acme/demo", workerFloor: "c2/medium", at: "2026-11-07T10:00:00.000Z", doneAt: null, note: null });
  });

  test("the_floor_and_the_ceiling_are_the_only_keys_and_each_is_shown", () => {
    // User-flow P4: the five rules and the rater's model, effort and access moved into the flows' steps (12, 13, 14
    // and the shared step 2); prGate went. The Workers' floor and ceiling stay.
    expect(REPO_SETTING_KEYS).toEqual(["workerFloor", "workerCeiling"]);
    // One list: every setting with values is a key of it, in the same order.
    expect(Object.keys(REPO_SETTING_VALUES)).toEqual(REPO_SETTING_KEYS);
    const inbox = [doc("1-repoSettings-a", "acme/demo", "2026-11-07T09:00:00Z", { workerCeiling: "c2/high" })];
    const [demo] = repoRowsOf(run, inbox, []);
    expect(demo!.settings.map((setting) => setting.key)).toEqual(REPO_SETTING_KEYS);
    expect(demo!.settings.find((setting) => setting.key === "workerCeiling")).toEqual({ key: "workerCeiling", value: "c2/high", source: "set here" });
    expect(demo!.overrides).toEqual({ workerCeiling: "c2/high" });
    const sent = inboxRepoSettings("acme/demo", demo!.overrides, Date.parse("2026-11-07T10:00:00Z"));
    expect(sent).toMatchObject({ workerCeiling: "c2/high" });
  });

  test("the_strongest_class_states_its_billing_risk_by_its_label", () => {
    expect(c4Risk("fable")).toBe("A fable call can bill usage credits without asking, on plans where fable usage does.");
  });

  test("a_floor_above_the_ceiling_is_named", () => {
    expect(boundsRefusal("c3/medium", "c2/high")).toBe("the floor is above the ceiling");
    expect(boundsRefusal("c2/high", "c2/high")).toBeNull();
    // By the ladder's order, not the words': c2/high is above c2/medium.
    expect(boundsRefusal("c2/medium", "c2/high")).toBeNull();
    expect(boundsRefusal("c2/high", "c2/medium")).toBe("the floor is above the ceiling");
  });

  test("a_remote_tab_offers_no_higher_ceiling", () => {
    // Spec §5, §8.5, call 30: a remote tab lowers the floor and the ceiling, raises neither; and no Use default on a
    // remote tab: a doc that leaves a key out keeps the desktop's value (the user's ruling of 2026-11-15, U2), so only
    // the desktop puts a value back to its default (whole-branch review I6).
    expect(repoOffer("remote", "workerCeiling", "c2/high")).toEqual({ values: ["c1/medium", "c2/medium", "c2/high"], useDefault: false });
    expect(repoOffer("remote", "workerFloor", "c1/medium")).toEqual({ values: ["c1/medium"], useDefault: false });
    // Every setting on the desktop offers all its values and Use default.
    expect(repoOffer("desktop", "workerCeiling", "c1/medium")).toEqual({ values: REPO_SETTING_VALUES.workerCeiling, useDefault: true });
  });

  test("a_staged_raise_from_a_remote_tab_is_named", () => {
    expect(remoteRaises("workerCeiling", "c4/high", "c3/high")).toBe(true);
    expect(remoteRaises("workerFloor", "c2/high", "c2/medium")).toBe(true);
    expect(remoteRaises("workerCeiling", "c2/high", "c3/high")).toBe(false);
  });

  test("the_floor_has_five_steps_and_the_ceiling_six", () => {
    const steps = ["c1/medium", "c2/medium", "c2/high", "c3/medium", "c3/high"];
    expect(REPO_SETTING_VALUES.workerFloor).toEqual(steps);
    expect(REPO_SETTING_VALUES.workerCeiling).toEqual([...steps, "c4/high"]);
    expect([REPO_DEFAULTS.workerFloor, REPO_DEFAULTS.workerCeiling]).toEqual(["c1/medium", "c3/high"]);
  });
});
