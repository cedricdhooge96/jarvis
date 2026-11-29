import { workspaceOfBatch } from "../model/liveBatch";
import { describe, expect, test } from "vitest";
import type { HudState } from "../protocol/generated/HudState";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { RepoSetup } from "../protocol/generated/RepoSetup";
import { EMPTY_SETUP } from "../model/settings/setupRows";
import { remoteSetupRefusal, repoSettingsRefusal, repoSetupRefusal, shownAllowList, takeSetup } from "./settingsRules";
import type { AllowEntry } from "../protocol/generated/AllowEntry";

describe("repoSettingsRefusal (the engine's validate of the bounds)", () => {
  const repoDoc = (fields: object) => ({ kind: "repoSettings", repo: "acme/demo", at: NOW, doneAt: null, note: null, ...fields }) as Parameters<typeof repoSettingsRefusal>[0];

  test("a floor of c4/high is refused in the engine's words; a floor above the ceiling is held", () => {
    expect(repoSettingsRefusal(repoDoc({ workerFloor: "c4/high" }))).toBe("the floor stops at c3/high");
    expect(repoSettingsRefusal(repoDoc({ workerFloor: "c3/high", workerCeiling: "c2/high" }))).toBeNull();
    expect(repoSettingsRefusal(repoDoc({ workerCeiling: "c4/high" }))).toBeNull();
  });
});

const NOW = "2026-11-10T09:00:00.000Z";




describe("a repoSetup doc (user-flow P1 Task 14)", () => {
  const setupDoc = (rows: Partial<RepoSetup>, doneAt: string | null = null, id = "1-repoSetup-a") =>
    ({ id, kind: "repoSetup", repo: "acme/site", rows: { ...EMPTY_SETUP, ...rows }, at: NOW, doneAt, note: null }) as Extract<InboxEntry, { kind: "repoSetup" }>;

  test("the engine's validate: a command it refuses, a row it may not clear, one set and cleared, a blank board word", () => {
    expect(repoSetupRefusal(setupDoc({ checks: ["npm test", "npm run 'x'"] }))).toBe("npm run 'x': quotes are not supported");
    expect(repoSetupRefusal(setupDoc({ cleared: ["checks"] }))).toBe("checks cannot be cleared: set its value");
    expect(repoSetupRefusal(setupDoc({ install: "npm ci", cleared: ["install"] }))).toBe("install is both set and cleared");
    expect(repoSetupRefusal(setupDoc({ board: { words: { done: "Done", progress: " ", review: "In Review", hold: "On Hold" }, fields: [] } }))).toBe(
      "board words and fields cannot be blank",
    );
    expect(repoSetupRefusal(setupDoc({ checks: ["npm test"], cleared: ["prTemplate"] }))).toBeNull();
  });

  test("Ruling R24: an allow list entry with no source is refused, in the engine's words", () => {
    const entry = { text: "pnpm lint", match: "exact", granted: true } as AllowEntry;

    expect(repoSetupRefusal(setupDoc({ allowList: [entry] }))).toBe('allowList entry "pnpm lint" has no source');
    expect(repoSetupRefusal(setupDoc({ allowList: [{ ...entry, source: "setHere" }] }))).toBeNull();
  });

  test("R16: a remote doc may not change a command row of the newest taken doc", () => {
    const inbox = [setupDoc({ checks: ["npm test"] }, NOW)];

    expect(remoteSetupRefusal(inbox, setupDoc({ checks: ["npm test"], prTemplate: ".github/pr.md" }))).toBeNull();
    expect(remoteSetupRefusal(inbox, setupDoc({ prTemplate: ".github/pr.md" }))).toBe("changing the commands Jarvis runs is done at the desktop");
    expect(remoteSetupRefusal(inbox, setupDoc({ checks: ["npm test"], cleared: ["install"] }))).toBe("changing the commands Jarvis runs is done at the desktop");
  });

  test("R15: an empty doc connects its repository; one that sets or clears a row confirms it", () => {
    const hud: HudState = { workspace: workspaceOfBatch(null), items: {}, questions: {} };
    const connected = takeSetup(hud, setupDoc({}), NOW);

    expect(connected.repos?.["acme/site"]).toEqual({ state: "unset", proposal: null, connectedAt: NOW });
    expect(takeSetup(connected, setupDoc({ cleared: ["prTemplate"] }), NOW).repos?.["acme/site"]?.state).toBe("confirmed");
  });
});

describe("shownAllowList, the engine's allow_list::shown for the fake engine (D11, Ruling R24)", () => {
  const entry = (text: string, match: AllowEntry["match"], granted: boolean, source: AllowEntry["source"]): AllowEntry => ({ text, match, granted, source });
  const GIT = ["git status", "git diff", "git log", "git show", "git add", "git commit", "git restore", "git stash", "git rev-parse"];

  test("Safe auto shows the stored list as it is", () => {
    const list = [entry("pnpm build", "prefix", true, "setHere")];

    expect(shownAllowList("safeAuto", "pnpm install", ["pnpm test"], list)).toEqual(list);
  });
  test("Ask derives the baseline first (git prefixes, then the install and each check, exact), then the stored entries", () => {
    const shown = shownAllowList("ask", "pnpm install", ["pnpm test", "pnpm install"], [entry("pnpm build", "prefix", true, "setHere")]);

    expect(shown).toEqual([
      ...GIT.map((text) => entry(text, "prefix", true, "baseline")),
      entry("pnpm install", "exact", true, "baseline"),
      entry("pnpm test", "exact", true, "baseline"),
      entry("pnpm build", "prefix", true, "setHere"),
    ]);
  });
  test("a removed baseline entry shows unticked; an entry of the user's equal to a baseline one folds into it", () => {
    const shown = shownAllowList("ask", null, ["pnpm test"], [entry("git stash", "prefix", false, "baseline"), entry("pnpm test", "exact", true, "setHere")]);

    expect(shown.filter((each) => !each.granted).map((each) => each.text)).toEqual(["git stash"]);
    expect(shown.filter((each) => each.text === "pnpm test")).toEqual([entry("pnpm test", "exact", true, "baseline")]);
  });
});
