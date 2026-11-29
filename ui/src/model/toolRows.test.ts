import { describe, expect, test } from "vitest";
import type { HostView } from "../protocol/generated/HostView";
import type { ToolAction } from "../protocol/generated/ToolAction";
import claudeWaits from "../../../fixtures/samples/tool-action-claude-waits.json" with { type: "json" };
import { LOCAL_HOST } from "../transport/localHost";
import type { ToolCommand } from "../protocol/generated/ToolCommand";
import { apiKeySet, ON_THE_DESKTOP, toolRows, type ToolRowView } from "./toolRows";

const COMMANDS: ToolCommand[] = [
  { tool: "claude", kind: "install", command: "curl -fsSL https://claude.ai/install.sh | bash" },
  { tool: "gh", kind: "signIn", command: "gh auth login --hostname github.com --web" },
  { tool: "git", kind: "install", command: "sudo apt install git" },
];

const action = (change: Partial<ToolAction>): ToolAction => ({ tool: "claude", kind: "install", state: { kind: "running" }, tail: [], code: null, url: null, startedAt: "2026-11-28T09:00:00Z", ...change });

function rowsOf(change: Partial<HostView>, act = true): ToolRowView[] {
  return toolRows({ ...LOCAL_HOST, ...change, commands: COMMANDS }, act)!;
}

const missingClaude = { probe: { ...LOCAL_HOST.probe!, claude: null } };

describe("a machine's tool rows (boards 3.3, 3.9, 0.1)", () => {
  test("a found and signed-in tool is a green row with no button", () => {
    const [claude, gh, git] = rowsOf({});
    expect(claude).toMatchObject({ name: "Claude Code 2.1.316", state: "signed in", tone: "found", button: null });
    expect(gh).toMatchObject({ name: "GitHub 2.98.0", state: "signed in as @reviewer-a", tone: "found", button: null });
    expect(git).toMatchObject({ name: "git 2.51.0", tone: "found" });
  });

  test("the claude account comes from the wire's account field, as it comes", () => {
    const [claude] = rowsOf({ auth: { ...LOCAL_HOST.auth!, claude: { loggedIn: true, account: "you@example.com" } } });
    expect(claude!.state).toBe("signed in as you@example.com");
  });

  test("a_missing_tool_shows_install_and_copy_the_command", () => {
    const [claude] = rowsOf(missingClaude);
    expect(claude).toMatchObject({ state: "not installed", tone: "needs", button: { kind: "install", label: "Install" }, copy: "curl -fsSL https://claude.ai/install.sh | bash" });
  });

  test("with no command from the engine, a missing tool has no Copy", () => {
    const [claude] = toolRows({ ...LOCAL_HOST, ...missingClaude }, true)!;
    expect(claude!.copy).toBeNull();
  });

  test("a_running_install_shows_its_tail", () => {
    const [claude] = rowsOf({ ...missingClaude, actions: [action({ tail: ["Downloading…", "Installing…"] })] });
    expect(claude).toMatchObject({ state: "installing…", tone: "running", button: null, cancel: true, detail: { kind: "tail", lines: ["Downloading…", "Installing…"], command: null } });
  });

  test("a_failed_install_shows_its_last_lines_and_the_command", () => {
    const [claude] = rowsOf({ ...missingClaude, actions: [action({ state: { kind: "failed", reason: "the installer exited 1" }, tail: ["curl: (6) Could not resolve host"] })] });
    expect(claude).toMatchObject({
      state: "install failed: the installer exited 1",
      tone: "failed",
      button: { kind: "install", label: "Try again" },
      detail: { kind: "tail", lines: ["curl: (6) Could not resolve host"], command: "curl -fsSL https://claude.ai/install.sh | bash" },
    });
  });

  test("a_signed_out_tool_shows_sign_in", () => {
    const [, gh] = rowsOf({ auth: { ...LOCAL_HOST.auth!, gh: { loggedIn: false, login: null } } });
    expect(gh).toMatchObject({ state: "not signed in", tone: "needs", button: { kind: "signIn", label: "Sign in" } });
  });

  test("gh_sign_in_shows_the_one_time_code_with_copy_and_open_github", () => {
    const [, gh] = rowsOf({ actions: [action({ tool: "gh", kind: "signIn", code: "ABCD-1234", url: "https://github.com/login/device" })] });
    expect(gh).toMatchObject({ state: "signing in…", tone: "running", cancel: true, detail: { kind: "code", tool: "gh", code: "ABCD-1234", url: "https://github.com/login/device" } });
  });

  test("the engine's claude sign-in fact shows the sign-in page's link and the code field together", () => {
    // Final review C1: the engine sets `waitsForCode` in the same fact that carries the address
    // (`fixtures/samples/tool-action-claude-waits.json`, pinned by the engine's `login.rs`).
    const [claude] = rowsOf({ actions: [claudeWaits as ToolAction] });
    expect(claude).toMatchObject({ state: "waits for the code", tone: "running", cancel: true, detail: { kind: "codeField", tool: "claude", url: claudeWaits.url } });
  });

  test("a_sign_in_that_waits_for_a_code_shows_the_field", () => {
    const [claude] = rowsOf({ actions: [action({ kind: "signIn", state: { kind: "waitsForCode" } })] });
    expect(claude).toMatchObject({ tone: "running", cancel: true, detail: { kind: "codeField", tool: "claude", url: null } });
  });

  test("a claude sign-in that runs on after the paste offers the page no more", () => {
    // The engine keeps the address once the code is sent (`tool_runs.rs`): the row only signs in.
    const [claude] = rowsOf({ actions: [{ ...(claudeWaits as ToolAction), state: { kind: "running" } }] });
    expect(claude).toMatchObject({ state: "signing in…", tone: "running", cancel: true, detail: { kind: "none" } });
  });

  test("a_timed_out_sign_in_shows_try_again", () => {
    // The engine's reason, shown as it comes: the HUD matches no words in it.
    const [, gh] = rowsOf({ actions: [action({ tool: "gh", kind: "signIn", state: { kind: "failed", reason: "the sign-in timed out after 10 minutes" } })] });
    expect(gh).toMatchObject({ state: "sign-in failed: the sign-in timed out after 10 minutes", tone: "failed", button: { kind: "signIn", label: "Try again" } });
  });

  test("a done action falls through to the probe and the sign-ins", () => {
    const [claude] = rowsOf({ actions: [action({ state: { kind: "done" } })] });
    expect(claude).toMatchObject({ state: "signed in", tone: "found" });
  });

  test("git_missing_shows_its_command_and_no_install", () => {
    const [, , git] = rowsOf({ probe: { ...LOCAL_HOST.probe!, git: null } });
    expect(git).toMatchObject({ state: "not installed", tone: "needs", button: null, detail: { kind: "command", command: "sudo apt install git" } });
  });

  test("a missing git with no command from the engine shows its plain line and asks nothing in gold", () => {
    const [, , git] = toolRows({ ...LOCAL_HOST, probe: { ...LOCAL_HOST.probe!, git: null } }, true)!;
    expect(git).toMatchObject({ state: "not installed: install git with your system's installer", tone: "off", button: null, detail: { kind: "none" } });
  });

  test("an_api_key_shows_the_gold_line", () => {
    expect(apiKeySet({ ...LOCAL_HOST, probe: { ...LOCAL_HOST.probe!, apiKey: true } })).toBe(true);
    expect(apiKeySet(LOCAL_HOST)).toBe(false);
  });

  test("another_account_shows_a_red_row_and_no_tick", () => {
    const [, gh] = rowsOf({ auth: { ...LOCAL_HOST.auth!, gh: { loggedIn: true, login: "other-b" } }, account: { kind: "other", login: "other-b", workspace: "reviewer-a" } });
    expect(gh).toMatchObject({ state: "signed in as @other-b; Jarvis uses @reviewer-a", tone: "other", button: null });
  });

  test("an unticked machine or a remote device offers no button, field or command", () => {
    const rows = rowsOf({ probe: { ...LOCAL_HOST.probe!, claude: null, git: null }, auth: { ...LOCAL_HOST.auth!, gh: { loggedIn: false, login: null } } }, false);
    expect(rows.map((row) => row.button)).toEqual([null, null, null]);
    expect(rows.map((row) => row.copy)).toEqual([null, null, null]);
    expect(rows.map((row) => row.state)).toEqual(["not found", "not signed in", "not found"]);
    expect(rows.map((row) => row.tone)).toEqual(["off", "off", "off"]);
    const waiting = rowsOf({ actions: [action({ kind: "signIn", state: { kind: "waitsForCode" } })] }, false);
    expect(waiting[0]).toMatchObject({ cancel: false, detail: { kind: "desktop" } });
  });

  test("a remote device's sign-in row says it runs on the desktop, with no code and no address (P5-R34)", () => {
    // The remote snapshot carries no code, url or tail: the row says where the sign-in is done.
    const remote = rowsOf({ actions: [action({ tool: "gh", kind: "signIn" })] }, false);
    expect(remote[1]).toMatchObject({ state: "signing in…", cancel: false, detail: { kind: "desktop" } });
    expect(ON_THE_DESKTOP).toBe("Sign-in runs on the desktop.");
  });

  test("before its first probe a machine has no rows", () => {
    expect(toolRows({ ...LOCAL_HOST, probe: null }, true)).toBeNull();
  });
});
