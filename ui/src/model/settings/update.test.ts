import { describe, expect, test } from "vitest";
import { checkFailedLine, INSTALL_DETAIL, installable, installFailedLine, installQuestion, NO_RELEASE, readLine, updateLine } from "./update";

const NOW = new Date(2026, 10, 16, 13, 40);

describe("updateLine", () => {
  test("while the check runs: checking, muted, no action", () => {
    expect(updateLine(null, NOW)).toEqual({ text: "Checking for updates…", tone: "inactive", action: null });
  });

  test("up to date names this app's version, in the success tone, with no action", () => {
    expect(updateLine({ state: "upToDate", current: "0.2.0" }, NOW)).toEqual({ text: "Up to date (v0.2.0)", tone: "success", action: null });
  });

  test("a newer release with a build is ready, and Install is its action", () => {
    expect(updateLine({ state: "available", current: "0.2.0", version: "0.2.1", notes: null }, NOW)).toEqual({
      text: "v0.2.1 is ready",
      tone: "attention",
      action: "install",
    });
  });

  test("a newer release with no build for this machine says so, with nothing to press", () => {
    expect(updateLine({ state: "noBuild", version: "0.2.1" }, NOW)).toEqual({ text: "No build for this machine in v0.2.1", tone: "inactive", action: null });
  });

  test("GitHub unreachable reads its reason in the danger tone, and Retry", () => {
    expect(updateLine({ state: "unreachable", reason: "the connection was refused" }, NOW)).toEqual({
      text: "Cannot reach GitHub: the connection was refused",
      tone: "danger",
      action: "retry",
    });
  });

  test("a rate limit reads when to try again in the viewer's clock (HH:MM), and Retry", () => {
    const until = new Date(2026, 10, 16, 14, 5).toISOString();

    expect(updateLine({ state: "rateLimited", until }, NOW)).toEqual({ text: "GitHub rate limit: try after 14:05", tone: "attention", action: "retry" });
  });

  test("a rate limit that lifts on another day names the day too", () => {
    const until = new Date(2026, 10, 17, 9, 0).toISOString();

    expect(updateLine({ state: "rateLimited", until }, NOW).text).toBe("GitHub rate limit: try after Tue 09:00");
  });

  test("a release repository with no release (GitHub's 404) says so, and Retry: no token is ever asked (board 7.3)", () => {
    expect(updateLine({ state: "unreachable", reason: NO_RELEASE }, NOW)).toEqual({ text: "GitHub found no release", tone: "danger", action: "retry" });
  });
});

describe("the lines of a failure", () => {
  test("a check the shell refused reads its reason in the danger tone, and Retry: never a check that never ends", () => {
    expect(checkFailedLine("the shell did not answer")).toEqual({ text: "Cannot check for updates: the shell did not answer", tone: "danger", action: "retry" });
  });

  test("an install that failed reads its reason, and Retry checks again", () => {
    expect(installFailedLine("the download failed")).toEqual({ text: "Not installed: the download failed", tone: "danger", action: "retry" });
  });
});

describe("readLine and installable", () => {
  const AVAILABLE = { state: "available", current: "0.2.0", version: "0.2.1", notes: null } as const;

  test("a check that runs, answered or refused reads its line", () => {
    expect(readLine({ state: "checking" }, null, NOW).text).toBe("Checking for updates…");
    expect(readLine({ state: "read", status: AVAILABLE }, null, NOW).text).toBe("v0.2.1 is ready");
    expect(readLine({ state: "failed", reason: "no store" }, null, NOW).text).toBe("Cannot check for updates: no store");
  });

  test("an install's refusal reads over the check's line", () => {
    expect(readLine({ state: "read", status: AVAILABLE }, "the download failed", NOW)).toEqual(installFailedLine("the download failed"));
  });

  test("only an available release is installable, by its version", () => {
    expect(installable({ state: "read", status: AVAILABLE })).toBe("0.2.1");
    expect(installable({ state: "read", status: { state: "noBuild", version: "0.2.1" } })).toBeNull();
    expect(installable({ state: "checking" })).toBeNull();
  });
});

test("the question Install asks while a Run is live names the version", () => {
  expect(installQuestion("0.2.1")).toBe("Agents are working. Install v0.2.1 and restart?");
  expect(INSTALL_DETAIL).toBe("The agents keep running.");
});
