import { describe, expect, test } from "vitest";
import { LOCAL_HOST } from "../transport/localHost";
import type { SnapshotFrame } from "../protocol/generated/SnapshotFrame";
import { NO_PICKS } from "./machines";
import { clonesOnOf, continueOpen, firstLaunchOf, machinesFoot, mayContinueOf, SET_UP_ON_DESKTOP, stepShown } from "./firstLaunch";

const passed = { batches: {}, looseBeganAt: null, paused: null, setupPassed: "2026-10-29T10:00:00.000Z" };
const fresh = { batches: {}, looseBeganAt: null, paused: null };
const OK = { ok: true, why: [] };
const NOT_YET = { ok: false, why: ["One agent tool and one code host are needed."] };
const UBUNTU = { distro: "Ubuntu-24.04", hasClaude: true, proposed: true };

describe("the first launch (D1, D2)", () => {
  test("first_launch_shows_while_setup_has_not_passed", () => {
    expect(firstLaunchOf({ workspace: fresh }, "desktop")).toBe("setup");
    expect(firstLaunchOf({ workspace: passed }, "desktop")).toBe("off");
    // No snapshot yet: the HUD shows, with the engine's status.
    expect(firstLaunchOf(null, "desktop")).toBe("off");
  });

  test("a_remote_tab_says_set_up_on_the_desktop", () => {
    expect(firstLaunchOf({ workspace: fresh }, "remote")).toBe("remote");
    expect(firstLaunchOf({ workspace: passed }, "remote")).toBe("off");
    expect(SET_UP_ON_DESKTOP).toBe("Set up Jarvis on the desktop first.");
  });

  test("the_simple_case_reads_jarvis_found_everything", () => {
    expect(machinesFoot(OK, [LOCAL_HOST], [], NO_PICKS, false)).toBe("Jarvis found everything. Nothing was changed.");
    // Once a test or a machine list went out, something may have changed (a helper upload): the line goes.
    expect(machinesFoot(OK, [LOCAL_HOST], [], NO_PICKS, true)).toBe("One machine is enough.");
  });

  test("Jarvis's ticks are named, and one machine is enough", () => {
    expect(machinesFoot(OK, [LOCAL_HOST], [UBUNTU], NO_PICKS, false)).toBe("Jarvis ticked the machines where it found an agent tool. One machine is enough.");
  });

  test("continue_is_off_until_one_machine_is_ready", () => {
    // The engine's answer and its reasons (Ruling P5-C6); the HUD shows them as they come.
    expect(machinesFoot(NOT_YET, [LOCAL_HOST], [], NO_PICKS, false)).toBe("One agent tool and one code host are needed.");
    expect(continueOpen(NOT_YET, [LOCAL_HOST], [], NO_PICKS)).toBe(false);
    expect(continueOpen(OK, [LOCAL_HOST], [], NO_PICKS)).toBe(true);
    // A proposed candidate opens it: Continue adds it, then the screen waits for the engine's yes.
    expect(continueOpen(NOT_YET, [LOCAL_HOST], [UBUNTU], NO_PICKS)).toBe(true);
    expect(machinesFoot({ ok: false, why: ["box is signed in to GitHub as @b; Jarvis uses @a."] }, [LOCAL_HOST], [], NO_PICKS, false)).toBe("box is signed in to GitHub as @b; Jarvis uses @a.");
  });

  test("a snapshot with no firstLaunch keeps Continue off, with board 3.3's line", () => {
    expect(mayContinueOf({ hosts: [] } as unknown as SnapshotFrame).ok).toBe(false);
    expect(machinesFoot(mayContinueOf({ hosts: [] } as unknown as SnapshotFrame), [LOCAL_HOST], [], NO_PICKS, false)).toBe("One agent tool and one code host are needed.");
  });

  test("the machine All clones on is the engine's (P5-R33)", () => {
    expect(clonesOnOf({ firstLaunch: { mayContinue: true, why: [], clonesOn: "Ubuntu" } })).toBe("Ubuntu");
    expect(clonesOnOf({})).toBeNull();
  });

  test("the_engine_sends_its_answer_as_first_launch_may_continue_and_why", () => {
    // The engine's `FirstLaunchView` (P5-C6): `firstLaunch: { mayContinue, why }`.
    expect(mayContinueOf({ hosts: [], firstLaunch: { mayContinue: true, why: [] } } as unknown as SnapshotFrame)).toEqual(OK);
    expect(mayContinueOf({ hosts: [], firstLaunch: { mayContinue: false, why: ["x"] } } as unknown as SnapshotFrame)).toEqual({ ok: false, why: ["x"] });
    // The old shape of Task 7 is not read.
    expect(mayContinueOf({ hosts: [], mayContinue: OK } as unknown as SnapshotFrame).ok).toBe(false);
  });

  test("continue_adds_the_proposed_candidates_and_stays_until_one_is_ready", () => {
    expect(stepShown({ step: "machines", continued: false }, true)).toBe("machines");
    expect(stepShown({ step: "machines", continued: true }, false)).toBe("machines");
    expect(stepShown({ step: "machines", continued: true }, true)).toBe("repositories");
    // Once on, the Repositories screen stays, whatever a machine does later.
    expect(stepShown({ step: "repositories", continued: true }, false)).toBe("repositories");
  });
});
