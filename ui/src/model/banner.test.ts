import { describe, expect, test } from "vitest";
import { boardErrorText, pausedText, questionAlertText, shownBanner } from "./banner";

describe("the banner slot (failure, then notice)", () => {
  test("shows nothing while the engine is ready and nothing went wrong", () => {
    expect(shownBanner("ready", null)).toBeNull();
  });

  test("shows the notice while the engine is ready", () => {
    expect(shownBanner("ready", "Answer not sent: io")).toBe("notice");
  });

  test("the engine status takes the failure's place: a notice waits behind it", () => {
    for (const state of ["starting", "restarting", "stopped", "out-of-date"] as const) {
      expect([state, shownBanner(state, "Answer not sent: io")]).toEqual([state, "engine"]);
      expect([state, shownBanner(state, null)]).toEqual([state, "engine"]);
    }
  });

  test("a failure banner wins over a github notice", () => {
    expect(shownBanner("stopped", null, GITHUB_LIMITED)).toBe("engine");
  });

  test("the GitHub or host notice shows below the HUD's own notice (Ruling 14d)", () => {
    expect(shownBanner("ready", "Answer not sent: io", GITHUB_LIMITED)).toBe("notice");
    expect(shownBanner("ready", null, GITHUB_LIMITED)).toBe("live");
  });
});

describe("the workspace's own facts in the slot", () => {
  test("the board error stands below the HUD's own notice and over a live notice", () => {
    expect(shownBanner("stopped", null, null, BOTH)).toBe("engine");
    expect(shownBanner("ready", "Answer not sent: io", null, BOTH)).toBe("notice");
    expect(shownBanner("ready", null, GITHUB_LIMITED, BOTH)).toBe("board");
  });

  // D6: the pause stands until Resume and shows last; the header keeps PAUSED and its Resume meanwhile.
  test("the pause shows last, once nothing else needs saying", () => {
    expect(shownBanner("restarting", null, null, PAUSED)).toBe("engine");
    expect(shownBanner("ready", "Answer not sent: io", null, PAUSED)).toBe("notice");
    expect(shownBanner("ready", null, null, BOTH)).toBe("board");
    expect(shownBanner("ready", null, GITHUB_LIMITED, PAUSED)).toBe("live");
    expect(shownBanner("ready", null, null, PAUSED)).toBe("paused");
  });

  test("the paused banner counts the agents that finish their step", () => {
    expect(pausedText(3)).toBe("No new starts. 3 agents finish their step.");
    expect(pausedText(1)).toBe("No new starts. 1 agent finishes its step.");
    expect(pausedText(0)).toBe("No new starts. No agent is at work.");
  });

  test("neither shows while the workspace has neither", () => {
    expect(shownBanner("ready", null, null, NO_FACTS)).toBeNull();
  });

  test("a remote tab's new Questions show below the HUD's own notice and over the standing facts", () => {
    expect(shownBanner("restarting", null, null, NO_FACTS, 2)).toBe("engine");
    expect(shownBanner("ready", "Answer not sent: io", null, NO_FACTS, 2)).toBe("notice");
    expect(shownBanner("ready", null, GITHUB_LIMITED, BOTH, 2)).toBe("alert");
    expect(shownBanner("ready", null, null, NO_FACTS, 0)).toBeNull();
  });

  test("issue #10: a paired device's change of what runs shows below the HUD's own notice and over everything after it", () => {
    expect(shownBanner("restarting", null, null, NO_FACTS, 0, 1)).toBe("engine");
    expect(shownBanner("ready", "Keep not sent: io", null, NO_FACTS, 0, 1)).toBe("notice");
    expect(shownBanner("ready", null, GITHUB_LIMITED, BOTH, 2, 1)).toBe("remoteChange");
    expect(shownBanner("ready", null, null, NO_FACTS, 0, 0)).toBeNull();
  });

  test("the alert says how many Questions came", () => {
    expect(questionAlertText(1)).toBe("A new Question waits for you.");
    expect(questionAlertText(3)).toBe("3 new Questions wait for you.");
  });

  test("the board error says why and that Jarvis reads it again", () => {
    expect(boardErrorText("no such view")).toBe("The board could not be read: no such view. Jarvis reads it again at each poll.");
  });
});

const GITHUB_LIMITED = { text: "GitHub rate-limited until 09:30", tone: "attention" } as const;
const PAUSED = { boardError: null, paused: true };
const BOTH = { boardError: "no such view", paused: true };
const NO_FACTS = { boardError: null, paused: false };
