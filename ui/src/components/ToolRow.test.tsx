import { render, screen, waitFor, within } from "@testing-library/react";
import { userEvent } from "vitest/browser";
import { afterEach, expect, test, vi } from "vitest";
import "../index.css";
import { useToolActions } from "../hooks/useToolActions";
import { hostCard } from "../model/machines";
import type { ToolCommand } from "../protocol/generated/ToolCommand";
import type { HostView } from "../protocol/generated/HostView";
import type { Reply } from "../protocol/generated/Reply";
import type { Request } from "../protocol/generated/Request";
import type { ToolAction } from "../protocol/generated/ToolAction";
import { LOCAL_HOST } from "../transport/localHost";
import { MachineCard } from "./MachineCard";
import { fakeShell, unmountAll } from "./test-support";

afterEach(() => {
  unmountAll();
  vi.restoreAllMocks();
});

const COMMANDS: ToolCommand[] = [
  { tool: "claude", kind: "install", command: "curl -fsSL https://claude.ai/install.sh | bash" },
  { tool: "git", kind: "install", command: "sudo apt install git" },
];

const action = (change: Partial<ToolAction>): ToolAction => ({ tool: "claude", kind: "install", state: { kind: "running" }, tail: [], code: null, url: null, startedAt: "2026-11-28T09:00:00Z", ...change });

type Host = HostView;

function Card({ view, send, shell, ticked }: { view: Host; send: (request: Request) => Promise<Reply>; shell: ReturnType<typeof fakeShell>["shell"]; ticked: boolean }) {
  const tools = useToolActions({ send, shell, onNotice: () => {} });
  return (
    <ul>
      <MachineCard card={hostCard(view, ticked, true)} tools={tools} onTick={() => {}} />
    </ul>
  );
}

function show(change: Partial<HostView> = {}, { ticked = true, answer }: { ticked?: boolean; answer?: (request: Request) => Reply } = {}) {
  const sent: Request[] = [];
  const send = (request: Request) => {
    sent.push(request);
    return Promise.resolve(answer?.(request) ?? ({ req: request.req, ok: true, rev: 2 } as Reply));
  };
  const shell = fakeShell();
  const view: Host = { ...LOCAL_HOST, ...change, commands: COMMANDS };
  const rendered = render(<Card view={view} send={send} shell={shell.shell} ticked={ticked} />);
  const rerender = (next: Partial<HostView>) => rendered.rerender(<Card view={{ ...view, ...next }} send={send} shell={shell.shell} ticked={ticked} />);
  return { sent, shell, rerender };
}

const row = (tool: string) => document.querySelector<HTMLElement>(`[data-machine="This machine"] [data-tool="${tool}"]`)!;
const toolButton = (tool: string) => row(tool).querySelector<HTMLElement>("[data-action=tool-button]");
const noClaude = { probe: { ...LOCAL_HOST.probe!, claude: null } };

test("a_missing_tool_shows_install_and_copy_the_command", async () => {
  const { sent } = show(noClaude);
  expect(row("claude").textContent).toContain("not installed");
  expect(toolButton("claude")!.textContent).toBe("Install");
  const write = vi.spyOn(navigator.clipboard, "writeText").mockResolvedValue();
  await userEvent.click(within(row("claude")).getByRole("button", { name: "Copy the command" }));
  expect(write).toHaveBeenCalledWith("curl -fsSL https://claude.ai/install.sh | bash");
  await userEvent.click(toolButton("claude")!);
  expect(sent).toEqual([expect.objectContaining({ type: "tool.install", host: "This machine", tool: "claude" })]);
});

test("a_running_install_shows_its_tail", async () => {
  const { sent } = show({ ...noClaude, actions: [action({ tail: ["Downloading…", "Installing Claude Code…"] })] });
  expect(row("claude").getAttribute("data-state")).toBe("running");
  expect(row("claude").querySelector("[data-part=tool-tail]")!.textContent).toBe("Downloading…\nInstalling Claude Code…");
  expect(toolButton("claude")).toBeNull();
  await userEvent.click(within(row("claude")).getByRole("button", { name: "Cancel" }));
  expect(sent).toEqual([expect.objectContaining({ type: "tool.cancel", tool: "claude" })]);
});

test("a_failed_install_shows_its_last_lines_and_the_command", () => {
  show({ ...noClaude, actions: [action({ state: { kind: "failed", reason: "the installer exited 1" }, tail: ["curl: (6) Could not resolve host"] })] });
  expect(row("claude").getAttribute("data-state")).toBe("failed");
  expect(row("claude").textContent).toContain("install failed: the installer exited 1");
  expect(row("claude").querySelector("[data-part=tool-tail]")!.textContent).toBe("curl: (6) Could not resolve host\n$ curl -fsSL https://claude.ai/install.sh | bash");
  expect(toolButton("claude")!.textContent).toBe("Try again");
  expect(within(row("claude")).getByRole("button", { name: "Copy the command" })).toBeTruthy();
});

test("a_signed_out_tool_shows_sign_in", async () => {
  const { sent } = show({ auth: { ...LOCAL_HOST.auth!, gh: { loggedIn: false, login: null } } });
  expect(row("gh").getAttribute("data-state")).toBe("needs");
  expect(toolButton("gh")!.textContent).toBe("Sign in");
  await userEvent.click(toolButton("gh")!);
  expect(sent).toEqual([expect.objectContaining({ type: "tool.signIn", tool: "gh" })]);
});

test("gh_sign_in_shows_the_one_time_code_with_copy_and_open_github", async () => {
  const { shell } = show({ actions: [action({ tool: "gh", kind: "signIn", code: "ABCD-1234", url: "https://github.com/login/device" })] });
  expect(row("gh").querySelector("[data-part=tool-code]")!.textContent).toBe("ABCD-1234");
  const write = vi.spyOn(navigator.clipboard, "writeText").mockResolvedValue();
  await userEvent.click(within(row("gh")).getByRole("button", { name: "Copy" }));
  expect(write).toHaveBeenCalledWith("ABCD-1234");
  // GitHub's page opens only on the user's press, so the code is copied first.
  expect(shell.calls.openSignIn).toEqual([]);
  await userEvent.click(within(row("gh")).getByRole("button", { name: "Open GitHub" }));
  expect(shell.calls.openSignIn).toEqual(["https://github.com/login/device"]);
});

test("a sign-in address the shell refuses says so on the row (P5-R13)", async () => {
  const { shell } = show({ actions: [action({ tool: "gh", kind: "signIn", code: "ABCD-1234", url: "https://github.com/someone/page" })] });
  shell.opener.refusal = "not allowed by the scope";
  await userEvent.click(within(row("gh")).getByRole("button", { name: "Open GitHub" }));
  await waitFor(() => expect(row("gh").querySelector("[data-part=tool-problem]")?.textContent).toBe("The sign-in page did not open: not allowed by the scope"));
});

test("a Claude Code sign-in that waits for its code shows the page's line, its Open button and the field, and opens only on the user's press (C1, P5-C9)", async () => {
  const signIn = action({ kind: "signIn", state: { kind: "waitsForCode" }, url: "https://claude.ai/oauth/authorize", startedAt: "2026-11-28T09:30:00Z" });
  const { shell, rerender } = show({ actions: [signIn] });
  expect(row("claude").textContent).toContain("Open the sign-in page and sign in. Then paste the code the page shows.");
  expect(within(row("claude")).getByRole("textbox", { name: "The code your browser shows" })).toBeTruthy();
  rerender({ actions: [{ ...signIn, tail: ["a line"] }] });
  expect(shell.calls.openSignIn).toEqual([]);
  await userEvent.click(within(row("claude")).getByRole("button", { name: "Open the sign-in page" }));
  expect(shell.calls.openSignIn).toEqual(["https://claude.ai/oauth/authorize"]);
});

test("a_sign_in_that_waits_for_a_code_shows_the_field", async () => {
  const { sent } = show({ actions: [action({ kind: "signIn", state: { kind: "waitsForCode" } })] });
  const field = within(row("claude")).getByRole("textbox", { name: "The code your browser shows" });
  await userEvent.type(field, "SECRET-CODE-9{Enter}");
  expect(sent).toEqual([expect.objectContaining({ type: "tool.code", tool: "claude", code: "SECRET-CODE-9" })]);
  // Sent once and cleared: the HUD never shows the pasted code back.
  expect((field as HTMLInputElement).value).toBe("");
  expect(document.body.textContent).not.toContain("SECRET-CODE-9");
});

test("Send lines up with the code field, not with its caption (parity N5)", () => {
  show({ actions: [action({ kind: "signIn", state: { kind: "waitsForCode" } })] });
  const field = within(row("claude")).getByRole("textbox", { name: "The code your browser shows" });
  const send = within(row("claude")).getByRole("button", { name: "Send" });
  expect(Math.abs(send.getBoundingClientRect().bottom - field.getBoundingClientRect().bottom)).toBeLessThanOrEqual(2);
});

test("a refused code says why, and never the code", async () => {
  show({ actions: [action({ kind: "signIn", state: { kind: "waitsForCode" } })] }, { answer: (request) => ({ req: request.req, ok: false, rev: 2, error: { code: "not_found", message: "no sign-in waits for a code" } }) });
  await userEvent.type(within(row("claude")).getByRole("textbox"), "SECRET-CODE-9");
  await userEvent.click(within(row("claude")).getByRole("button", { name: "Send" }));
  await waitFor(() => expect(row("claude").querySelector("[data-part=tool-problem]")?.textContent).toBe("no sign-in waits for a code"));
  expect(document.body.textContent).not.toContain("SECRET-CODE-9");
});

test("a_timed_out_sign_in_shows_try_again", async () => {
  const { sent } = show({ actions: [action({ tool: "gh", kind: "signIn", state: { kind: "failed", reason: "the sign-in timed out after 10 minutes" } })] });
  expect(row("gh").textContent).toContain("sign-in failed: the sign-in timed out after 10 minutes");
  await userEvent.click(toolButton("gh")!);
  expect(sent).toEqual([expect.objectContaining({ type: "tool.signIn", tool: "gh" })]);
});

test("git_missing_shows_its_command_and_no_install", () => {
  show({ probe: { ...LOCAL_HOST.probe!, git: null } });
  expect(toolButton("git")).toBeNull();
  expect(row("git").querySelector("[data-part=tool-command]")!.textContent).toContain("$ sudo apt install git");
});

test("an_api_key_shows_the_gold_line", () => {
  show({ probe: { ...LOCAL_HOST.probe!, apiKey: true } });
  const line = document.querySelector<HTMLElement>("[data-part=api-key-line]")!;
  expect(line.textContent).toBe("An API key is set in your shell. Agent use will be billed to that key, not to your plan.");
  // Gold: the user acts (board 0.1), on the attention edge.
  expect(getComputedStyle(line).borderTopColor).toBe("rgb(242, 184, 75)");
});

test("another_account_shows_a_red_row_and_no_tick", () => {
  show({ auth: { ...LOCAL_HOST.auth!, gh: { loggedIn: true, login: "other-b" } }, account: { kind: "other", login: "other-b", workspace: "reviewer-a" } });
  expect(row("gh").getAttribute("data-state")).toBe("other");
  expect(row("gh").querySelector("[data-mark]")!.getAttribute("data-mark")).toBe("bad");
  expect(getComputedStyle(row("gh").querySelector("[data-part=tool-state]")!).color).toBe("rgb(255, 90, 102)");
  expect(row("gh").textContent).toContain("signed in as @other-b; Jarvis uses @reviewer-a");
});

test("an unticked machine's rows offer no Install or Sign in (Review Focus 1)", () => {
  show({ ...noClaude, auth: { ...LOCAL_HOST.auth!, gh: { loggedIn: false, login: null } } }, { ticked: false });
  expect(document.querySelectorAll("[data-action=tool-button]")).toHaveLength(0);
  expect(screen.queryByRole("button", { name: "Copy the command" })).toBeNull();
});
