import { describe, expect, test } from "vitest";
import type { AllowEntry } from "../protocol/generated/AllowEntry";
import type { AllowSource } from "../protocol/generated/AllowSource";
import { addedEntry, allowEntries, entryChip, entryRefusal, grants, namesARunner, removedEntry, shownList, textRefusal, tickedEntry, ALLOW_EMPTY, ALLOW_DUPLICATE, ALLOW_RUNNER } from "./allowList";

const exact = (text: string, granted = true, source: AllowSource = "setHere"): AllowEntry => ({ text, match: "exact", granted, source });
const prefix = (text: string, granted = true, source: AllowSource = "setHere"): AllowEntry => ({ text, match: "prefix", granted, source });

describe("an entry's chip: its own source (Ruling R10)", () => {
  test("each granted entry wears its own source, whatever the other entries say", () => {
    expect(entryChip(exact("pnpm test"))).toEqual({ chip: "set here", words: "Set here" });
    expect(entryChip(prefix("git status", true, "baseline"))).toEqual({ chip: "default", words: "Default" });
    expect(entryChip(exact("pnpm lint", true, "proposed"))).toEqual({ chip: "proposed", words: "Proposed · ticked" });
  });
  test("a proposed entry that is not ticked grants nothing", () => {
    expect(entryChip(exact("pnpm lint", false, "proposed"))).toEqual({ chip: "proposed", words: "Proposed · not ticked" });
  });
  test("a baseline entry that is not ticked is one the user removed (Ruling R24)", () => {
    expect(entryChip(prefix("git stash", false, "baseline"))).toEqual({ chip: "default", words: "Default · removed" });
  });
});

describe("the entries the tab lists", () => {
  test("a prefix reads with a dots mark; each entry has its own chip and tick", () => {
    const rows = allowEntries([prefix("git status", true, "baseline"), prefix("pnpm run"), exact("pnpm lint", false, "proposed")]);

    expect(rows.map(({ text, chip, words, ticked }) => [text, chip, words, ticked])).toEqual([
      ["git status …", "default", "Default", true],
      ["pnpm run …", "set here", "Set here", true],
      ["pnpm lint", "proposed", "Proposed · not ticked", false],
    ]);
  });
  test("a removed baseline entry may be ticked again, never removed again", () => {
    const [removed, kept] = allowEntries([prefix("git stash", false, "baseline"), exact("pnpm lint", false, "proposed")]);

    expect([removed?.mayTick, removed?.mayRemove]).toEqual([true, false]);
    expect([kept?.mayTick, kept?.mayRemove]).toEqual([true, true]);
  });
});

describe("a typed entry", () => {
  test("is a prefix, ticked, set here: the user typed it, so the user grants it", () => {
    expect(addedEntry([exact("git status")], "  pnpm   build ")).toEqual([exact("git status"), prefix("pnpm build", true, "setHere")]);
  });
  test.each([
    ["nothing", "  ", ALLOW_EMPTY],
    ["a wildcard", "pnpm *", expect.stringMatching(/wildcard/)],
    ["a line break", "pnpm\nbuild", expect.stringMatching(/one line/)],
    ["an end on &&", "make test &&", "An entry does not end on &&."],
    ["an end on ||", "make test || ", "An entry does not end on ||."],
    ["an end on ;", "make test;", "An entry does not end on ;."],
    ["an end on |", "make test |", "An entry does not end on |."],
  ])("refuses %s, in the engine's valid_entry words (Ruling R42)", (_, text, why) => {
    expect(entryRefusal([], text)).toEqual(why);
  });
  test("refuses an entry the list holds already, whichever way it matches", () => {
    expect(entryRefusal([prefix("pnpm build")], "pnpm build")).toBe(ALLOW_DUPLICATE);
    expect(entryRefusal([exact("pnpm build")], "pnpm  build")).toBe(ALLOW_DUPLICATE);
    expect(entryRefusal([exact("pnpm build")], "pnpm build --x")).toBeNull();
  });
});

describe("the list shown for the stored one (Rulings R42, R43)", () => {
  // Ask mode's baseline as the engine derived it in the live view: its commands only.
  const BASELINE = [prefix("git status", true, "baseline"), exact("pnpm test", true, "baseline")];

  test("Safe auto shows the stored list without its baseline entries; it keeps them stored", () => {
    const stored = [prefix("git stash", false, "baseline"), exact("pnpm lint", true, "proposed")];

    expect(shownList(stored, "safeAuto", BASELINE)).toEqual([exact("pnpm lint", true, "proposed")]);
  });
  test("Ask shows the engine's baseline first, then the stored entries; a user's entry equal to a baseline one folds into it", () => {
    const stored = [exact("pnpm test", true, "proposed"), prefix("pnpm build")];

    expect(shownList(stored, "ask", BASELINE)).toEqual([prefix("git status", true, "baseline"), exact("pnpm test", true, "baseline"), prefix("pnpm build")]);
  });
  test("Ask shows a stored removal unticked, and a removal of a command no longer in the baseline not at all", () => {
    const stored = [prefix("git status", false, "baseline"), exact("pnpm run old", false, "baseline")];

    expect(shownList(stored, "ask", BASELINE)).toEqual([prefix("git status", false, "baseline"), exact("pnpm test", true, "baseline")]);
  });
});

describe("tick and remove change the stored list, never the shown one (Ruling R43)", () => {
  test("a tick grants a proposed entry and keeps its source; nothing else changes", () => {
    const stored = [exact("a"), exact("b", false, "proposed"), exact("c", false, "proposed")];
    expect(tickedEntry(stored, exact("b", false, "proposed"))).toEqual([exact("a"), exact("b", true, "proposed"), exact("c", false, "proposed")]);
  });
  test("a tick of a removed DEFAULT entry takes its removal out of the stored list", () => {
    const stored = [prefix("git stash", false, "baseline"), exact("a")];
    expect(tickedEntry(stored, prefix("git stash", false, "baseline"))).toEqual([exact("a")]);
  });
  test("a remove takes a set here or proposed entry out; the others keep their places", () => {
    expect(removedEntry([exact("a"), exact("b", false, "proposed"), exact("c")], exact("b", false, "proposed"))).toEqual([exact("a"), exact("c")]);
  });
  test("a remove of a DEFAULT entry adds its unticked baseline entry to the stored list, and drops the user's equal one (Ruling R24)", () => {
    const stored = [exact("pnpm test", true, "proposed"), exact("a")];

    expect(removedEntry(stored, exact("pnpm test", true, "baseline"))).toEqual([exact("a"), exact("pnpm test", false, "baseline")]);
    expect(removedEntry([], prefix("git status", true, "baseline"))).toEqual([prefix("git status", false, "baseline")]);
  });
});

// Ruling R7 (P3 Task 10, mirrored by Task 17): the engine's `valid_entry` refuses a PREFIX entry that holds a command
// runner or an interpreter, whatever its place, quotes, case or `.exe`; an EXACT entry is one command, so it may hold one.
// The cases are the engine's (`allow_list.rs`, a_prefix_that_names_a_runner_is_refused, an_exact_entry_may_hold_a_runner).
describe("a runner in a prefix (Ruling R7)", () => {
  test.each(["bash", "/bin/bash", "./bash", "bash -c", "env -u X", "env sh", "sudo bash", "time bash", "timeout 5 bash", "busybox sh", '"/bin/bash"', "'sh'", "BASH", "bash.exe", "FOO=1 bash", "npx vitest", "node x.js", "  bash "])(
    "a prefix %j names a runner and is refused",
    (text) => {
      expect(namesARunner(text)).toBe(true);
      expect(textRefusal(text, ALLOW_EMPTY, "prefix")).toBe(ALLOW_RUNNER);
    },
  );
  test.each(["npm run", "cargo test", "git log", "nodemon", "bashful x"])("a prefix %j names none", (text) => {
    expect(namesARunner(text)).toBe(false);
    expect(textRefusal(text, ALLOW_EMPTY, "prefix")).toBeNull();
  });
  test.each(["npx tsc --noEmit", "python3 -m pytest", "node --test", 'node -e "console.log(3)"', "bash", "env sh", "sudo -n ls"])("an exact %j may hold one", (text) => {
    expect(textRefusal(text, ALLOW_EMPTY, "exact")).toBeNull();
  });
  test("a typed entry is a prefix, so one that names a runner is refused", () => {
    expect(entryRefusal([], "npx vitest")).toBe(ALLOW_RUNNER);
    expect(entryRefusal([], "pnpm vitest")).toBeNull();
  });
  test("an old stored prefix that names a runner shows not granted, with Remove and no Tick; it is not counted", () => {
    const old = prefix("npx vitest");
    const [row, exactRow] = allowEntries([old, exact("npx tsc --noEmit")]);
    expect(row).toMatchObject({ text: "npx vitest …", chip: "needs you", words: "Not granted: names a runner", ticked: false, mayTick: false, mayRemove: true });
    expect(exactRow).toMatchObject({ chip: "set here", words: "Set here", ticked: true });
    expect([grants(old), grants(exact("npx tsc --noEmit")), grants(prefix("pnpm test")), grants(prefix("pnpm test", false))]).toEqual([false, true, true, false]);
  });
});
