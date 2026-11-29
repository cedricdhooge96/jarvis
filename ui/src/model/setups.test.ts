import { describe, expect, test } from "vitest";
import type { HudState } from "../protocol/generated/HudState";
import type { RepoEntry } from "../protocol/generated/RepoEntry";
import type { SetupState } from "../protocol/generated/SetupState";
import { lineRepos, setupTone } from "./setups";

/** `hud.repos`' entry of a repository in `state`, its read failed with `failed` when given. */
function entry(state: SetupState, failed?: string): RepoEntry {
  return { state, proposal: null, connectedAt: "2026-11-18T09:00:00Z", ...(failed === undefined ? {} : { failed }) };
}

describe("the connected repositories' Setups", () => {
  // Board 0.1: colour says who acts. Gold (attention) only where the user must answer the setup
  // card: a proposal, or a read that failed (the card asks on the defaults). While Jarvis reads,
  // or before it reads, the name is Jarvis's (progress) or waiting (idle), never gold.
  test("a setup's tone is gold only where the user acts", () => {
    expect(setupTone(entry("proposed"))).toBe("attention");
    expect(setupTone(entry("unset", "no clone"))).toBe("attention");
    expect(setupTone(entry("reading"))).toBe("progress");
    expect(setupTone(entry("unset"))).toBe("idle");
    expect(setupTone(entry("confirmed"))).toBeNull();
    expect(setupTone(null)).toBeNull();
  });

  // Decision D9 U5 A (boards 5.1, P1-A): the header's line names the repositories only, each in its Setup's tone; the
  // setup card and the HELD · SETUP cells say what waits, so the line keeps one line.
  test("the line names up to three repositories, each in its Setup's tone, with no words", () => {
    const repos: HudState["repos"] = { "acme/demo": entry("confirmed"), "acme/api": entry("reading") };

    expect(lineRepos(["acme/demo", "acme/api"], repos)).toEqual([
      { repo: "acme/demo", tone: null, chip: null },
      { repo: "acme/api", tone: "progress", chip: null },
    ]);
    // A repository not connected yet has no tone: the engine connects it at the Board commit.
    expect(lineRepos(["acme/web"], repos)).toEqual([{ repo: "acme/web", tone: null, chip: null }]);
  });

  // D4 (P2 Task 15, page "P2 look decisions" L4 B): never colour alone (board 0.1), so a Setup the user must answer
  // also wears the word SETUP? (the setup card's own word), and no other tone does.
  test("a_waiting_setup_has_a_setup_chip", () => {
    const repos: HudState["repos"] = { "acme/a": entry("proposed"), "acme/b": entry("unset", "no clone"), "acme/c": entry("reading"), "acme/d": entry("unset") };

    expect(lineRepos(["acme/a", "acme/b"], repos)).toEqual([
      { repo: "acme/a", tone: "attention", chip: "SETUP?" },
      { repo: "acme/b", tone: "attention", chip: "SETUP?" },
    ]);
    expect(lineRepos(["acme/c", "acme/d"], repos).map(({ chip }) => chip)).toEqual([null, null]);
  });

  test("past three repositories the line counts them, gold while a Setup waits for the user", () => {
    const repos: HudState["repos"] = { "acme/a": entry("proposed"), "acme/b": entry("reading"), "acme/c": entry("unset", "no clone"), "acme/d": entry("unset") };

    expect(lineRepos(["acme/a", "acme/b", "acme/c", "acme/d"], repos)).toEqual([{ repo: "4 repositories", tone: "attention", chip: "SETUP?" }]);
    expect(lineRepos(["acme/b", "acme/d", "acme/e", "acme/f"], repos)).toEqual([{ repo: "4 repositories", tone: null, chip: null }]);
    expect(lineRepos(["acme/b", "acme/d", "acme/e"], repos)).toHaveLength(3);
  });
});
