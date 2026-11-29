import type { AllowEntry } from "../protocol/generated/AllowEntry";
import { describe, expect, test } from "vitest";
import type { RepoView } from "../protocol/generated/RepoView";
import { allowedView, alwaysRefusal, ALWAYS_RUNNER, permissionTitle } from "./permissionCard";
import { ALLOW_NO_WILDCARD, ALLOW_ONE_LINE } from "./allowList";
import { permissionsEditTarget } from "./setupCard";

describe("the Always field's rule (D6, the engine's always_entry)", () => {
  const held = "npm run e2e:smoke -- --x";
  test.each([
    ["the whole command", held],
    ["the whole command, its ends spaced", `  ${held} `],
    ["a cut at a word boundary", "npm run e2e:smoke"],
    ["one word", "npm"],
  ])("accepts %s", (_, text) => {
    expect(alwaysRefusal(text, held)).toBeNull();
  });
  test.each([
    ["a cut inside a word", "npm run e2e"],
    ["nothing", ""],
    ["only spaces", "   "],
    ["more than the command", `${held} --y`],
    ["another command", "yarn run"],
    ["a wildcard", "npm *"],
    ["a wildcard at the end of a cut", "npm run *"],
    ["a line break between words", "npm\nrun"],
  ])("refuses %s", (_, text) => {
    expect(alwaysRefusal(text, held)).not.toBeNull();
  });
  // Ruling R7, as the engine's `always_entry`: the whole command is exact, never refused for a runner; a cut is a
  // prefix, refused when a word of it is a runner.
  test("a cut that names a runner is refused; the whole command is not", () => {
    expect(alwaysRefusal("npx vitest run", "npx vitest run")).toBeNull();
    expect(alwaysRefusal("npx vitest", "npx vitest run")).toBe(ALWAYS_RUNNER);
    expect(alwaysRefusal("sudo", "sudo bash x")).toBe(ALWAYS_RUNNER);
    expect(alwaysRefusal("pnpm vitest", "pnpm vitest run")).toBeNull();
  });
  test("a trailing line break is only an end space, but a line break inside is a second line", () => {
    expect(alwaysRefusal("npm run e2e:smoke\n", held.slice(0, "npm run e2e:smoke".length))).toBeNull();
    expect(alwaysRefusal("npm\nrun", "npm\nrun")).toBe(ALLOW_ONE_LINE);
    expect(alwaysRefusal("npm *", "npm *")).toBe(ALLOW_NO_WILDCARD);
  });
  test("the typed text is checked against the start the user saw (`always`), not against the whole command", () => {
    // The card's field started with `npm run e2e:smoke`: the rest of the held command is not on offer.
    const always = "npm run e2e:smoke";
    expect(alwaysRefusal("npm run", always)).toBeNull();
    expect(alwaysRefusal(always, always)).toBeNull();
    expect(alwaysRefusal(held, always)).not.toBeNull();
    expect(alwaysRefusal("npm run e2e:smoke --", always)).not.toBeNull();
  });
  test("a prefix that ends before a joined command is still only a word prefix", () => {
    expect(alwaysRefusal("make", "make test && rm -rf build")).toBeNull();
    expect(alwaysRefusal("make test &", "make test && rm -rf build")).not.toBeNull();
  });
  test("a cut that ends on a shell operator is refused, in the engine's valid_entry words (Ruling R42)", () => {
    expect(alwaysRefusal("make test &&", "make test && rm -rf build")).toBe("An entry does not end on &&.");
    expect(alwaysRefusal("make test ||", "make test || rm -rf build")).toBe("An entry does not end on ||.");
    expect(alwaysRefusal("make test ;", "make test ; rm -rf build")).toBe("An entry does not end on ;.");
    expect(alwaysRefusal("make test |", "make test | tee log")).toBe("An entry does not end on |.");
  });
});

describe("the title of each tool: the engine sends the bare target (Ruling R11)", () => {
  const WORKTREE = "/home/me/Repositories/demo/.claude/worktrees/gh-1";
  test.each([
    ["Bash", "ls", "gh-1 asks to run a command"],
    ["Edit", "/home/me/a/b.ts", "gh-1 asks to edit ~/a/b.ts"],
    ["Write", `${WORKTREE}/src/export.ts`, "gh-1 asks to edit src/export.ts"],
    ["Read", "/home/me/.ssh/config", "gh-1 asks to read ~/.ssh/config"],
    ["Read", "/etc/hosts", "gh-1 asks to read /etc/hosts"],
    ["WebFetch", "https://x.dev/a?b=1", "gh-1 asks to fetch x.dev"],
    ["WebSearch", "", "gh-1 asks to search the web"],
    ["mcp__db__query", "", "gh-1 asks to use mcp__db__query"],
  ])("%s %s", (tool, target, title) => {
    expect(permissionTitle("gh-1", tool, target, WORKTREE)).toBe(title);
  });
  test("a call with a target but no tool name says a tool", () => {
    expect(permissionTitle("gh-1", "", "do it", null)).toBe("gh-1 asks to use a tool");
  });
  // A regression guard: the engine sends the bare target (Ruling R11), so an old rule form is no longer parsed.
  test("a target is shown as it comes: no Tool(…) form and no // root is read any more", () => {
    expect(permissionTitle("gh-1", "Edit", "Edit(//home/me/a)", null)).toBe("gh-1 asks to edit Edit(//home/me/a)");
    expect(permissionTitle("gh-1", "WebFetch", "WebFetch(domain:x.dev)", null)).toBe("gh-1 asks to fetch WebFetch(domain:x.dev)");
  });
  test("a path outside the folder the agent works in keeps its whole path, the home as ~", () => {
    expect(permissionTitle("gh-1", "Edit", "/home/me/Repositories/demo/src/a.ts", WORKTREE)).toBe("gh-1 asks to edit ~/Repositories/demo/src/a.ts");
    expect(permissionTitle("gh-1", "Edit", `${WORKTREE}-2/a.ts`, WORKTREE)).toBe("gh-1 asks to edit ~/Repositories/demo/.claude/worktrees/gh-1-2/a.ts");
  });
  test("a card with no agent names a worker", () => {
    expect(permissionTitle(null, "Bash", "ls", null)).toBe("A worker asks to run a command");
  });
});

describe("the pane under the card", () => {
  const view = (value: AllowEntry[], source: RepoView["setup"]["allowList"]["source"], mode: "safeAuto" | "ask" = "ask") =>
    ({ repo: "acme/demo", setup: { allowList: { value, source }, permissionMode: { value: mode, source: { kind: "setHere" } } } }) as unknown as RepoView;
  test("in Safe auto the pane shows no baseline entry: a stored removal belongs to Ask (Ruling R42)", () => {
    const pane = allowedView([view([{ text: "git stash", match: "prefix", granted: false, source: "baseline" }, { text: "make", match: "exact", granted: true, source: "setHere" }], { kind: "setHere" }, "safeAuto")], "acme/demo");
    expect(pane?.entries.map((entry) => entry.text)).toEqual(["make"]);
    expect(pane?.heading).toBe("Always allowed in acme/demo · 1 command");
  });
  test("counts the granted entries and gives each its own chip (Ruling R10), whatever the list's source", () => {
    const pane = allowedView(
      [
        view(
          [
            { text: "git status", match: "prefix", granted: true, source: "baseline" },
            { text: "npm run", match: "prefix", granted: true, source: "setHere" },
            { text: "pnpm lint", match: "exact", granted: false, source: "proposed" },
          ],
          { kind: "setHere" },
        ),
      ],
      "acme/demo",
    );
    expect(pane?.heading).toBe("Always allowed in acme/demo · 2 commands");
    expect(pane?.entries).toEqual([
      { text: "git status …", chip: "default", words: "Default" },
      { text: "npm run …", chip: "set here", words: "Set here" },
      { text: "pnpm lint", chip: "proposed", words: "Proposed · not ticked" },
    ]);
  });
  test("an old prefix that names a runner grants nothing: not counted, and marked so (Ruling R7)", () => {
    const pane = allowedView([view([{ text: "npx vitest", match: "prefix", granted: true, source: "setHere" }, { text: "make", match: "exact", granted: true, source: "setHere" }], { kind: "setHere" })], "acme/demo");
    expect(pane?.heading).toBe("Always allowed in acme/demo · 1 command");
    expect(pane?.entries[0]).toEqual({ text: "npx vitest …", chip: "needs you", words: "Not granted: names a runner" });
  });
  test("says one command in the singular", () => {
    const pane = allowedView([view([{ text: "make", match: "exact", granted: true, source: "setHere" }], { kind: "setHere" })], "acme/demo");
    expect([pane?.heading, pane?.entries[0]?.chip]).toEqual(["Always allowed in acme/demo · 1 command", "set here"]);
  });
  test("is none for a repository that is not connected", () => {
    expect(allowedView([], "acme/demo")).toBeNull();
    expect(allowedView([view([], { kind: "default" })], null)).toBeNull();
  });
  test("Edit the list opens the repository's Permissions tab", () => {
    expect(permissionsEditTarget("acme/demo")).toEqual({ section: "repositories", repo: "acme/demo", tab: "permissions" });
  });
});
