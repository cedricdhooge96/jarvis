import { describe, expect, test } from "vitest";
import { changesOf, EMPTY_DRAFT, stage } from "./draft";
import { boundsLine, settingElementId, shownSettings, unsendable } from "./rows";
import { settingsOf, type Setting } from "./settings";
import { gatewayOf, repoDoc, viewOf } from "./test-support";
import type { SettingsView } from "./view";

const settingOf = (view: SettingsView, key: string): Setting => settingsOf(view).find((each) => each.key === key)!;
const FLOOR = "repo:acme/demo:workerFloor";
const CEILING = "repo:acme/demo:workerCeiling";

describe("settingElementId", () => {
  test("a row's element id is its key with every non-alphanumeric as a dash", () => {
    expect(settingElementId("remote.pairByItself")).toBe("setting-remote-pairByItself");
    expect(settingElementId("repo:acme/my.repo:workerCeiling")).toBe("setting-repo-acme-my-repo-workerCeiling");
  });
});

describe("shownSettings", () => {
  test("a row at its default and one set here show what holds now, in their source's tone", () => {
    const view = viewOf({ inbox: [repoDoc("acme/demo", { workerCeiling: "c2/high" })] });
    const rows = shownSettings(settingsOf(view), EMPTY_DRAFT, []);
    const of = (key: string) => rows.find((row) => row.setting.key === key)!;

    expect([of(FLOOR).value, of(FLOOR).tone, of(FLOOR).was, of(FLOOR).followsDefault]).toEqual(["c1/medium", "default", null, true]);
    expect([of(CEILING).value, of(CEILING).tone, of(CEILING).followsDefault]).toEqual(["c2/high", "set", false]);
  });

  test("a staged row shows the staged value, gold, with what it was", () => {
    const view = viewOf();
    const draft = stage(EMPTY_DRAFT, settingOf(view, FLOOR), "c2/medium");
    const row = shownSettings(settingsOf(view), draft, changesOf(view, draft)).find((each) => each.setting.key === FLOOR)!;

    expect([row.value, row.tone, row.was, row.elsewhere]).toEqual(["c2/medium", "staged", "default (haiku, medium)", null]);
  });

  test("Use default staged on a rule shows the default's value", () => {
    const view = viewOf({ inbox: [repoDoc("acme/demo", { workerFloor: "c2/medium" })] });
    const draft = stage(EMPTY_DRAFT, settingOf(view, FLOOR), null);
    const row = shownSettings(settingsOf(view), draft, changesOf(view, draft)).find((each) => each.setting.key === FLOOR)!;

    expect([row.value, row.tone, row.was, row.followsDefault]).toEqual(["c1/medium", "staged", "sonnet, medium", true]);
  });

  test("Use default staged on the Remote HUD follows the default: the draft holds its default's value, not none", () => {
    const view = viewOf({ gateway: gatewayOf({ enabled: true, pairByItself: false }) });
    const draft = stage(EMPTY_DRAFT, settingOf(view, "remote.pairByItself"), null);
    const rows = shownSettings(settingsOf(view), draft, changesOf(view, draft));

    expect(rows.filter((row) => row.tone === "staged").map((row) => [row.setting.key, row.value, row.followsDefault])).toEqual([["remote.pairByItself", true, true]]);
  });

  test("a live value that moved under a staged one is named, and the staged value stays (Review Focus 2)", () => {
    const view = viewOf();
    const draft = stage(EMPTY_DRAFT, settingOf(view, FLOOR), "c3/medium");
    const moved = viewOf({ inbox: [repoDoc("acme/demo", { workerFloor: "c2/medium" })] });
    const row = shownSettings(settingsOf(moved), draft, changesOf(moved, draft)).find((each) => each.setting.key === FLOOR)!;

    expect([row.value, row.elsewhere]).toEqual(["c3/medium", "sonnet, medium"]);
  });
});


describe("a link row's value (Changed and Search, S10)", () => {
  test("a setting not staged reads what holds now, in words", () => {
    const view = viewOf({ inbox: [repoDoc("acme/demo", { workerCeiling: "c2/high" })] });
    const rows = shownSettings(settingsOf(view), EMPTY_DRAFT, []);
    const of = (key: string) => rows.find((row) => row.setting.key === key)!.line;

    expect([of(CEILING), of(FLOOR), of("remote.pairByItself")]).toEqual(["sonnet, high", "haiku, medium", "on"]);
  });

  test("a staged one reads old → staged, Use default as the default's words", () => {
    const view = viewOf({ inbox: [repoDoc("acme/demo", { workerFloor: "c2/medium" })] });
    const draft = stage(stage(EMPTY_DRAFT, settingOf(view, FLOOR), null), settingOf(view, "remote.pairByItself"), false);
    const rows = shownSettings(settingsOf(view), draft, changesOf(view, draft));
    const of = (key: string) => rows.find((row) => row.setting.key === key)!.line;

    expect([of(FLOOR), of("remote.pairByItself")]).toEqual(["sonnet, medium → default (haiku, medium)", "on → off"]);
  });
});

describe("unsendable", () => {


  test("a remote tab's staged raise holds the Apply back with the engine's sentence", () => {
    const before = viewOf({ role: "remote", inbox: [repoDoc("acme/demo", { workerCeiling: "c3/high" })] });
    const draft = stage(EMPTY_DRAFT, settingOf(before, "repo:acme/demo:workerCeiling"), "c3/medium");
    // Another device lowered the ceiling to c2/high since: the staged c3/medium is a raise now.
    const after = viewOf({ role: "remote", inbox: [repoDoc("acme/demo", { workerCeiling: "c2/high" }, "2026-11-10T09:05:00.000Z")] });

    expect(unsendable(before, draft)).toEqual([]);
    expect(unsendable(after, draft)).toEqual([
      { key: "repo:acme/demo:workerCeiling", label: "Highest model", why: "a remote tab may lower the floor, the ceiling and the rater's model, not raise them" },
    ]);
  });

  test("a_floor_above_the_ceiling_blocks_apply", () => {
    // Spec §8.5: Settings refuses to Apply such a pair; the floor staged, or the ceiling, the other live.
    const view = viewOf({ inbox: [repoDoc("acme/demo", { workerCeiling: "c2/high" })] });
    const floorUp = stage(EMPTY_DRAFT, settingOf(view, "repo:acme/demo:workerFloor"), "c3/medium");
    const refused = { label: "Lowest model", why: "the floor is above the ceiling" };

    expect(unsendable(view, floorUp)).toEqual([{ key: "repo:acme/demo:workerFloor", ...refused }]);
    const ceilingDown = stage(EMPTY_DRAFT, settingOf(viewOf(), "repo:acme/demo:workerCeiling"), "c1/medium");
    const floorSet = viewOf({ inbox: [repoDoc("acme/demo", { workerFloor: "c2/medium" })] });
    expect(unsendable(floorSet, stage(EMPTY_DRAFT, settingOf(floorSet, "repo:acme/demo:workerCeiling"), "c1/medium"))).toEqual([
      { key: "repo:acme/demo:workerCeiling", label: "Highest model", why: "the floor is above the ceiling" },
    ]);
    expect(unsendable(viewOf(), ceilingDown)).toEqual([]);
    // Both staged: named once for the repository.
    const both = stage(floorUp, settingOf(view, "repo:acme/demo:workerCeiling"), "c1/medium");
    expect(unsendable(view, both)).toEqual([{ key: "repo:acme/demo:workerFloor", ...refused }]);
    // Use default of the ceiling puts c3/high back, over the floor: nothing refused.
    expect(unsendable(view, stage(floorUp, settingOf(view, "repo:acme/demo:workerCeiling"), null))).toEqual([]);
  });

  test("a pair already crossed in the store holds no unrelated Apply, and says the ceiling wins", () => {
    const crossed = viewOf({ inbox: [repoDoc("acme/demo", { workerFloor: "c3/high", workerCeiling: "c2/high" })] });
    const other = stage(EMPTY_DRAFT, settingOf(crossed, "remote.pairByItself"), false);
    const line = (of: typeof other) => boundsLine(shownSettings(settingsOf(crossed), of, changesOf(crossed, of)), "acme/demo", crossed.classes);

    expect(unsendable(crossed, other)).toEqual([]);
    expect(line(other)).toEqual({ text: "The floor is above the ceiling: the ceiling wins, so a Worker starts at sonnet, high.", refused: false });
    // Staged, the line is the refusal.
    const staged = stage(EMPTY_DRAFT, settingOf(crossed, "repo:acme/demo:workerCeiling"), "c2/medium");
    expect(line(staged)).toEqual({ text: "The floor is above the ceiling: Apply waits until the floor is at or below the ceiling.", refused: true });
    expect(line(EMPTY_DRAFT)).toMatchObject({ refused: false });
    expect(boundsLine(shownSettings(settingsOf(viewOf()), EMPTY_DRAFT, []), "acme/demo", null)).toBeNull();
  });

});

