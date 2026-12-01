import type { AllowEntry } from "../protocol/generated/AllowEntry";
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, test } from "vitest";
import inboxApprovalRemoteJson from "../../../fixtures/samples/inbox-approval-remote.json";
import type { HudState } from "../protocol/generated/HudState";
import type { InboxEntry } from "../protocol/generated/InboxEntry";
import type { Question } from "../protocol/generated/Question";
import type { RepoSetup } from "../protocol/generated/RepoSetup";
import "../index.css";
import { atWindow, mountApp, PHONE_WINDOW, SAMPLES, seedWith, unmountAll, type Mounted } from "./test-support";
import { GATEWAY_OFF } from "../transport/fixture";

afterEach(unmountAll);

/** The sample, moved onto Item 101 whole: its Worker, its worktree and the time it asked. */
const PERMISSION = {
  ...SAMPLES.permission,
  item: "acme-demo-101",
  agent: "gh-101",
  cwd: "/home/me/Repositories/demo/.claude/worktrees/gh-101",
  askedAt: "2026-10-28T09:32:00Z",
} as Question;
const WITH_PERMISSION = seedWith({ questions: { "acme-demo-101-5": PERMISSION } });

/** The Bash card with a rule and the Always text: the sample, moved onto Item 101. */
const BASH = {
  ...SAMPLES.permissionAlways,
  item: "acme-demo-101",
  agent: "gh-101",
  cwd: "/home/me/Repositories/demo/.claude/worktrees/gh-101",
  askedAt: "2026-10-28T09:32:00Z",
} as Question;
const WITH_BASH = seedWith({ questions: { "acme-demo-101-5": BASH } });

/** acme/demo confirmed with the allow list `entries` proposed for it (a proposal not ticked grants nothing). */
function withList(question: Question, entries: AllowEntry[]) {
  const repos: HudState["repos"] = {
    "acme/demo": {
      state: "confirmed",
      proposal: { setup: { allowList: entries } as RepoSetup, sources: { allowList: { kind: "proposed" } }, noTests: false },
      connectedAt: "2026-10-28T09:00:00Z",
    },
  };
  return seedWith({ questions: { "acme-demo-101-5": question }, repos });
}

const ALWAYS_OPEN = "Always allow in this repository";

function card(): HTMLElement {
  return screen.getByTestId("question-acme-demo-101-5");
}

function decision(name: "Allow" | "Deny"): HTMLButtonElement {
  return within(card()).getByRole("button", { name });
}

function written(app: Mounted) {
  return app.transport.sent.flatMap((request) => (request.type === "inbox.add" ? [request.doc] : []));
}

describe("permission card", () => {
  test("a_permission_card_shows_command_reason_and_folder: its own card before the questions, the exact command whole, Allow and Deny", async () => {
    mountApp({ fixture: WITH_PERMISSION });
    await screen.findByTestId("question-acme-demo-101-5");
    const cards = [...card().parentElement!.querySelectorAll("[data-testid^='question-']")].map((each) => each.getAttribute("data-testid"));
    expect(cards).toEqual(["question-acme-demo-101-5", "question-acme-demo-101-1"]);

    const permission = card();
    // Board 5.10: dashed gold all round on the gold tint, no left rule, no lock; it pulses at 1.2 s.
    const look = getComputedStyle(permission);
    expect([look.borderTopStyle, look.borderLeftWidth, look.borderTopColor, look.backgroundColor]).toEqual(["dashed", "1px", "rgb(242, 184, 75)", "rgb(23, 19, 10)"]);
    expect([look.animationName, look.animationDuration]).toEqual(["card-glow", "1.2s"]);
    const [label, time] = [...(permission.firstElementChild?.children ?? [])] as HTMLElement[];
    expect(permission.firstElementChild?.querySelector("svg")).toBeNull();
    expect(label?.textContent).toBe("PERMISSION · gh-101 · acme/demo");
    expect(label?.innerText).toMatch(/^PERMISSION /);
    expect(time?.textContent).toMatch(/^asked \d\d:\d\d$/);
    expect([getComputedStyle(label!).color, getComputedStyle(time!).color]).toEqual(["rgb(242, 184, 75)", "rgb(242, 184, 75)"]);
    expect(within(permission).getByRole("heading").textContent).toBe("gh-101 asks to run a command");
    expect(screen.getByRole("article", { name: "gh-101 asks to run a command" })).toBe(permission);
    const command = within(permission).getByLabelText("Command");
    expect([command.tagName, command.tabIndex, command.textContent]).toEqual(["PRE", 0, PERMISSION.kind === "permission" ? PERMISSION.command : ""]);
    const facts = [...permission.querySelectorAll("dl > div")].map((row) => [row.querySelector("dt")?.textContent, row.querySelector("dd")?.textContent]);
    expect(facts).toEqual([
      ["Reason", "Install the Playwright browsers and run the new e2e test"],
      // Board 5.10: the home folder as "~".
      ["In", "~/Repositories/demo/.claude/worktrees/gh-101"],
    ]);
    expect([decision("Allow").id, decision("Allow").dataset["decision"], decision("Deny").id]).toEqual(["allow-acme-demo-101-5", "allow", "deny-acme-demo-101-5"]);
    // The question after it still counts itself alone: the permission card is no "Question 1 of 2".
    expect(screen.getByTestId("question-acme-demo-101-1").firstElementChild?.firstElementChild?.textContent).toBe("QUESTION · demo-101");
    expect(permission.textContent).not.toContain("RECOMMENDED");
    expect(within(permission).queryByRole("textbox")).toBeNull();
    expect(permission.querySelector('[data-action="answer"]')).toBeNull();
  });

  test("shows a directory the approval opens outside the worktree", async () => {
    mountApp({ fixture: seedWith({ questions: { "acme-demo-101-5": { ...PERMISSION, addDir: "/home/me/.cache/ms-playwright" } as Question } }) });
    await screen.findByTestId("question-acme-demo-101-5");

    const row = within(card()).getByText("Also opens").parentElement;
    expect(row?.querySelector("dd")?.textContent).toBe("~/.cache/ms-playwright (outside the worktree)");
  });

  test("Allow writes an approval that wakes Jarvis at once, though another question is open", async () => {
    // The wake is the engine's now (no comment wake): the page writes the approval.
    const app = mountApp({ fixture: WITH_PERMISSION });
    await screen.findByTestId("question-acme-demo-101-5");

    await act(async () => fireEvent.click(decision("Allow")));

    expect(written(app)).toEqual([expect.objectContaining({ kind: "approval", question: "acme-demo-101-5", decision: "allow", doneAt: null })]);
    const row = await screen.findByTestId("row-acme-demo-101-5");
    expect(screen.queryByTestId("question-acme-demo-101-5")).toBeNull();
    const heading = row.querySelector("button span")?.textContent ?? "";
    expect(heading).toMatch(/^Allowed · demo-101 · \d\d:\d\d$/);
  });

  test("Deny closes the card to a Denied row with Jarvis's note once Jarvis took it", async () => {
    const app = mountApp({ fixture: WITH_PERMISSION });
    await screen.findByTestId("question-acme-demo-101-5");
    await act(async () => fireEvent.click(decision("Deny")));
    const [approval] = written(app);
    expect(approval).toMatchObject({ kind: "approval", decision: "deny" });
    unmountAll();

    // Jarvis took it: the same doc, done with its note.
    const taken = { id: "1-approval", ...approval, doneAt: "2026-10-28T09:40:00Z", note: "denied, gh-101 resumed" } as InboxEntry;
    mountApp({ fixture: seedWith({ questions: { "acme-demo-101-5": PERMISSION }, inbox: [taken] }) });
    const row = await screen.findByTestId("row-acme-demo-101-5");
    const toggle = within(row).getByRole("button");
    const [heading, relay] = [...toggle.children].map((part) => part.textContent ?? "");
    expect(heading).toMatch(/^Denied · demo-101 · \d\d:\d\d$/);
    expect(relay).toMatch(/^Sent to Jarvis \d\d:\d\d$/);

    await act(async () => fireEvent.click(toggle));
    const detail = within(row).getByTestId("question-acme-demo-101-5");
    const paragraphs = [...detail.querySelectorAll("p")].map((paragraph) => paragraph.textContent ?? "");
    expect(paragraphs.at(-2)).toMatch(/^You denied it \d\d:\d\d$/);
    expect(paragraphs.at(-1)).toBe("denied, gh-101 resumed");
    expect(detail.querySelector('[data-action="approve"]')).toBeNull();
  });

  test("a decision sent from a paired device names it on the closed card", async () => {
    // Remote Part B, Task 5: the gateway stamps the device's name on the approval as `via`.
    const remote: InboxEntry = {
      id: "1-approval",
      ...inboxApprovalRemoteJson,
      kind: "approval",
      decision: "deny",
      question: "acme-demo-101-5",
      questionAskedAt: PERMISSION.askedAt,
      note: "denied, gh-101 resumed",
    };
    mountApp({ fixture: seedWith({ questions: { "acme-demo-101-5": PERMISSION }, inbox: [remote] }) });
    const row = await screen.findByTestId("row-acme-demo-101-5");

    await act(async () => fireEvent.click(within(row).getByRole("button")));
    const detail = within(row).getByTestId("question-acme-demo-101-5");
    const paragraphs = [...detail.querySelectorAll("p")].map((paragraph) => paragraph.textContent ?? "");
    expect(paragraphs.at(-2)).toMatch(/^You denied it \d\d:\d\d \(remote: Pixel 9\)$/);
    expect(paragraphs.at(-1)).toBe("denied, gh-101 resumed");
  });

  test("Allow and Deny lock while the decision is written, and one press writes one doc", async () => {
    const app = mountApp({ fixture: WITH_PERMISSION });
    await screen.findByTestId("question-acme-demo-101-5");
    const release = app.transport.hold();

    await act(async () => {
      fireEvent.click(decision("Allow"));
      fireEvent.click(decision("Deny"));
    });
    expect([decision("Allow").disabled, decision("Deny").disabled]).toEqual([true, true]);
    await act(async () => release());

    await waitFor(() => expect(screen.queryByTestId("question-acme-demo-101-5")).toBeNull());
    expect(written(app)).toHaveLength(1);
  });

  // Parity fixes 4 and 5 (board 5.10): Deny is the red outline button, and under the buttons the board's line says why
  // the card is there. No card sends the user to a terminal: no "Answer in a terminal", no claude attach, no Copy.
  test("Deny is red, and the card says the safety check held the command, with no way to a terminal", async () => {
    mountApp({ fixture: WITH_PERMISSION });
    await screen.findByTestId("question-acme-demo-101-5");
    const deny = getComputedStyle(decision("Deny"));
    expect([deny.borderTopColor, deny.color]).toEqual(["rgb(255, 90, 102)", "rgb(255, 90, 102)"]);
    const line = within(card()).getByText("The agent tool's safety check held this command. Nothing runs until you answer.");
    expect(getComputedStyle(line).color).toBe("rgb(143, 166, 186)");
    expect(decision("Deny").compareDocumentPosition(line) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(within(card()).queryByRole("button", { name: /terminal|Copy|Answered there/i })).toBeNull();
    expect(card().textContent).not.toMatch(/claude attach|terminal/i);
  });

  // Parity fix 6: a folder breaks at its "/" (and a name at its hyphens, as words do), never inside a word ("workt/rees").
  test("the folder breaks at its slashes on a phone, never inside a word", async () => {
    await atWindow(PHONE_WINDOW, async () => {
      const cwd = "/home/me/Repositories/demonstration/.claude/worktrees/exportorders/gh-101";
      mountApp({ fixture: seedWith({ questions: { "acme-demo-101-5": { ...PERMISSION, cwd } as Question } }) });
      await screen.findByTestId("question-acme-demo-101-5");
      const path = within(card()).getByText("In").parentElement!.querySelector("dd")!;
      const names = path.textContent!.split(/[/-]/).filter(Boolean);
      const cut = names.filter((name) => {
        const range = document.createRange();
        const walker = document.createTreeWalker(path, NodeFilter.SHOW_TEXT);
        for (let node = walker.nextNode(); node; node = walker.nextNode()) {
          const at = (node.textContent ?? "").indexOf(name);
          if (at >= 0) {
            range.setStart(node, at);
            range.setEnd(node, at + name.length);
            return range.getClientRects().length > 1;
          }
        }
        return true;
      });
      expect(cut).toEqual([]);
      // It does break: the path is longer than the card is wide.
      expect(path.getClientRects().length > 1 || path.getBoundingClientRect().height > 30).toBe(true);
    });
  });

  test("escapes the command and keeps it whole", async () => {
    const command = `rm -rf "<b>$HOME</b>" && ${"x".repeat(400)}`;
    mountApp({ fixture: seedWith({ questions: { "acme-demo-101-5": { ...PERMISSION, command } as Question } }) });
    await screen.findByTestId("question-acme-demo-101-5");

    const box = within(card()).getByLabelText("Command");
    expect(box.textContent).toBe(command);
    expect(box.querySelector("b")).toBeNull();
  });

  test("always_opens_the_field_with_the_whole_command: Always shows the field, its note, Allow and add and Back; Deny goes while it is open", async () => {
    mountApp({ fixture: WITH_BASH });
    await screen.findByTestId("question-acme-demo-101-5");
    expect(within(card()).queryByRole("textbox")).toBeNull();

    await act(async () => fireEvent.click(within(card()).getByRole("button", { name: ALWAYS_OPEN })));

    const field = within(card()).getByRole("textbox", { name: "Always allow commands that start with" }) as HTMLTextAreaElement;
    expect(field.value).toBe("npm run e2e:smoke");
    expect(document.activeElement).toBe(field);
    expect(within(card()).getByText("Cut words from the end for a wider rule. No wildcards. The agent runs this call now.")).toBeTruthy();
    expect(within(card()).getByRole("button", { name: "Allow and add" }).hasAttribute("disabled")).toBe(false);
    expect(within(card()).queryByRole("button", { name: "Deny" })).toBeNull();

    await act(async () => fireEvent.click(within(card()).getByRole("button", { name: "Back" })));
    expect(within(card()).queryByRole("textbox")).toBeNull();
    expect(decision("Deny")).toBeTruthy();
  });

  test("a_cut_at_a_word_boundary_is_sent_as_always: the whole command, and a shorter start, are one approval each with the text", async () => {
    const app = mountApp({ fixture: WITH_BASH });
    await screen.findByTestId("question-acme-demo-101-5");
    await act(async () => fireEvent.click(within(card()).getByRole("button", { name: ALWAYS_OPEN })));
    const field = within(card()).getByRole("textbox") as HTMLTextAreaElement;
    await act(async () => fireEvent.change(field, { target: { value: "npm run" } }));
    expect(field.hasAttribute("aria-invalid")).toBe(false);

    await act(async () => fireEvent.click(within(card()).getByRole("button", { name: "Allow and add" })));

    expect(written(app)).toEqual([expect.objectContaining({ kind: "approval", question: "acme-demo-101-5", decision: "allow", always: "npm run", doneAt: null })]);
    await waitFor(() => expect(screen.queryByTestId("question-acme-demo-101-5")).toBeNull());
  });

  test("the whole command is the first text: Allow and add sends it as it stands", async () => {
    const app = mountApp({ fixture: WITH_BASH });
    await screen.findByTestId("question-acme-demo-101-5");
    await act(async () => fireEvent.click(within(card()).getByRole("button", { name: ALWAYS_OPEN })));

    await act(async () => fireEvent.click(within(card()).getByRole("button", { name: "Allow and add" })));

    expect(written(app)).toEqual([expect.objectContaining({ kind: "approval", decision: "allow", always: "npm run e2e:smoke" })]);
  });

  test("a_cut_inside_a_word_is_refused: nothing is sent, the field says why, and the button waits", async () => {
    const app = mountApp({ fixture: WITH_BASH });
    await screen.findByTestId("question-acme-demo-101-5");
    await act(async () => fireEvent.click(within(card()).getByRole("button", { name: ALWAYS_OPEN })));
    const field = within(card()).getByRole("textbox") as HTMLTextAreaElement;

    for (const text of ["npm run e2e", "npm run e2e:smoke --x", "yarn", "  "]) {
      await act(async () => fireEvent.change(field, { target: { value: text } }));
      expect(field.getAttribute("aria-invalid")).toBe("true");
      expect(document.getElementById(field.getAttribute("aria-describedby") ?? "")?.textContent).toMatch(/^(Keep the start of the command|Keep at least one word)/);
      expect(within(card()).getByRole("button", { name: "Allow and add" }).hasAttribute("disabled")).toBe(true);
    }
    await act(async () => fireEvent.keyDown(field, { key: "Enter" }));
    expect(written(app)).toEqual([]);
  });

  test("a_glob_card_says_safe_auto_and_has_no_always: Allow and Deny only", async () => {
    mountApp({ fixture: WITH_PERMISSION });
    await screen.findByTestId("question-acme-demo-101-5");

    expect(within(card()).getByText("Allow lets this agent run in safe auto until its next step.")).toBeTruthy();
    expect(within(card()).queryByRole("button", { name: ALWAYS_OPEN })).toBeNull();
    // A call with a rule says nothing of safe auto.
    unmountAll();
    mountApp({ fixture: WITH_BASH });
    await screen.findByTestId("question-acme-demo-101-5");
    expect(card().textContent).not.toContain("safe auto");
  });

  test("a_remote_tab_has_no_always: it may Allow and Deny, never add (spec section 10, rule 7)", async () => {
    mountApp({ fixture: WITH_BASH, role: "remote" });
    await screen.findByTestId("question-acme-demo-101-5");

    expect(within(card()).queryByRole("button", { name: ALWAYS_OPEN })).toBeNull();
    expect([decision("Allow").disabled, decision("Deny").disabled]).toEqual([false, false]);
  });

  test("issue #10 follow-up: with the desktop's switch on, a remote tab offers Always and sends it", async () => {
    const app = mountApp({ fixture: WITH_BASH, role: "remote", gateway: { ...GATEWAY_OFF, devicesChangeWhatRuns: true } });
    await screen.findByTestId("question-acme-demo-101-5");
    await act(async () => fireEvent.click(within(card()).getByRole("button", { name: ALWAYS_OPEN })));

    await act(async () => fireEvent.click(within(card()).getByRole("button", { name: "Allow and add" })));

    expect(written(app)).toEqual([expect.objectContaining({ kind: "approval", decision: "allow", always: "npm run e2e:smoke" })]);
  });

  test("the_list_pane_shows_the_entries_and_links_to_the_tab:a chip each, the count of what runs, Edit the list opens Permissions", async () => {
    mountApp({
      fixture: withList(BASH, [
        { text: "pnpm install", match: "exact", granted: true, source: "proposed" },
        { text: "npm run", match: "prefix", granted: true, source: "setHere" },
        { text: "pnpm lint", match: "exact", granted: false, source: "proposed" },
      ]),
    });
    await screen.findByTestId("question-acme-demo-101-5");

    const pane = screen.getByRole("region", { name: "Always allowed in acme/demo · 2 commands" });
    const rows = [...pane.querySelectorAll("li")].map((row) => [row.querySelector("[data-part=entry-text]")?.textContent, row.querySelector("[data-part=source]")?.textContent]);
    expect(rows).toEqual([
      ["pnpm install", "Proposed · ticked"],
      // Each entry its own source (Ruling R10), not its list's.
      ["npm run …", "Set here"],
      ["pnpm lint", "Proposed · not ticked"],
    ]);
    // Under the card, not in it.
    expect(card().contains(pane)).toBe(false);
    expect(card().nextElementSibling).toBe(pane);

    await act(async () => fireEvent.click(within(pane).getByRole("button", { name: "Edit the list" })));
    const settings = await screen.findByRole("dialog", { name: /settings/i });
    // Its repository's tab; the Permissions page itself is Task 13's (it still says "later"), so the page is the model's: `permissionsEditTarget`.
    expect(settings.querySelector('[data-repo-tab="acme/demo"]')?.getAttribute("aria-selected")).toBe("true");
  });

  test("the pane of an empty list says so, and a closed card has none", async () => {
    mountApp({ fixture: withList(BASH, []) });
    const pane = await screen.findByRole("region", { name: "Always allowed in acme/demo · 0 commands" });
    expect(within(pane).getByText("No command is allowed here yet.")).toBeTruthy();
    unmountAll();

    const taken = { id: "1-approval", kind: "approval", question: "acme-demo-101-5", questionAskedAt: BASH.askedAt, decision: "allow", at: "2026-10-28T09:40:00Z", doneAt: "2026-10-28T09:40:00Z", note: "allowed, gh-101 resumed" } as InboxEntry;
    mountApp({ fixture: { ...withList(BASH, [{ text: "pnpm install", match: "exact", granted: true, source: "proposed" }]), inbox: [taken] } });
    await screen.findByTestId("row-acme-demo-101-5");
    expect(screen.queryByRole("region", { name: /Always allowed/ })).toBeNull();
  });

  test("an_edit_card_names_the_file: the title says what the tool does from the bare target (Ruling R11)", async () => {
    const worktree = "/home/me/Repositories/demo/.claude/worktrees/gh-101";
    const titles: [Partial<Extract<Question, { kind: "permission" }>>, string][] = [
      [{ tool: "Edit", command: "/home/me/Repositories/demo/src/orders.ts", rule: "Edit(//home/me/Repositories/demo/src/orders.ts)", always: null }, "gh-101 asks to edit ~/Repositories/demo/src/orders.ts"],
      [{ tool: "Write", command: `${worktree}/src/export.ts`, rule: "Edit(src/export.ts)", always: null }, "gh-101 asks to edit src/export.ts"],
      [{ tool: "Read", command: "/home/me/.ssh/config", rule: "Read(//home/me/.ssh/config)", always: null }, "gh-101 asks to read ~/.ssh/config"],
      [{ tool: "WebFetch", command: "https://docs.example.com/guide?page=2", rule: "WebFetch(domain:docs.example.com)", always: null }, "gh-101 asks to fetch docs.example.com"],
    ];
    for (const [fields, title] of titles) {
      mountApp({ fixture: seedWith({ questions: { "acme-demo-101-5": { ...BASH, ...fields } as Question } }) });
      await screen.findByTestId("question-acme-demo-101-5");
      expect(within(card()).getByRole("heading").textContent).toBe(title);
      // Not a command: no Always, and the box is named for its tool and shows the target whole.
      expect(within(card()).queryByRole("button", { name: ALWAYS_OPEN })).toBeNull();
      expect(within(card()).getByLabelText(`${fields.tool} input`).textContent).toBe(fields.command);
      unmountAll();
    }
  });

  test("a_call_with_no_target_has_no_command_box: a web search, an MCP tool (Ruling R11)", async () => {
    for (const [tool, title] of [
      ["WebSearch", "gh-101 asks to search the web"],
      ["mcp__db__query", "gh-101 asks to use mcp__db__query"],
    ]) {
      mountApp({ fixture: seedWith({ questions: { "acme-demo-101-5": { ...BASH, tool, command: "", rule: tool, always: null } as Question } }) });
      await screen.findByTestId("question-acme-demo-101-5");
      expect(within(card()).getByRole("heading").textContent).toBe(title);
      expect(within(card()).queryByLabelText(`${tool} input`)).toBeNull();
      unmountAll();
    }
  });

  test("the_cannot_read_card_shows_its_reason: no command box, Allow and Deny, no Always (Ruling R32)", async () => {
    const reason = "gh-101 waits on a call Jarvis cannot read. Allow lets this agent run in safe auto until its next step.";
    const app = mountApp({ fixture: seedWith({ questions: { "acme-demo-101-5": { ...BASH, tool: "", command: "", reason, rule: null, always: null } as Question } }) });
    await screen.findByTestId("question-acme-demo-101-5");

    expect(within(card()).getByRole("heading").textContent).toBe(reason);
    // The reason is the text once: no Reason row, no second safe-auto line, no command box.
    expect(card().textContent?.split("safe auto")).toHaveLength(2);
    expect(within(card()).queryByText("Reason")).toBeNull();
    expect(card().querySelector("[aria-label='Command'], [aria-label$=' input']")).toBeNull();
    expect(within(card()).queryByRole("button", { name: ALWAYS_OPEN })).toBeNull();
    // Its foot line names a call, not a command (Ruling R42).
    expect(card().textContent).toContain("Jarvis cannot read the call this agent waits on.");
    expect(card().textContent).not.toContain("held this command");
    await act(async () => fireEvent.click(decision("Allow")));
    expect(written(app)).toMatchObject([{ kind: "approval", question: "acme-demo-101-5", decision: "allow" }]);
  });
});

// D3 (L4 B, user-flow P3 Task 17): on a phone the command box and the Always field are one size, 16px, so the
// phone browser does not zoom on the field and the two read as one command.
test("the_command_box_is_16px_on_a_phone", async () => {
  await atWindow(PHONE_WINDOW, async () => {
    mountApp({ fixture: WITH_BASH });
    await screen.findByTestId("question-acme-demo-101-5");
    fireEvent.click(within(card()).getByRole("button", { name: ALWAYS_OPEN }));
    const box = within(card()).getByLabelText("Command");
    const field = await within(card()).findByRole("textbox");
    expect([getComputedStyle(box).fontSize, getComputedStyle(field).fontSize]).toEqual(["16px", "16px"]);
  });
});
