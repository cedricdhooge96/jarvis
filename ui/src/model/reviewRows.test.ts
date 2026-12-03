import { describe, expect, test } from "vitest";
import type { HostView } from "../protocol/generated/HostView";
import type { ReviewerSpec } from "../protocol/generated/ReviewerSpec";
import type { ReviewSetup } from "../protocol/generated/ReviewSetup";
import { addOptions, prBotIsOff, reviewerLine, reviewerTools, reviewSources, type SourceChip, withBlocks, withReviewer, withoutReviewer, CODEX_ARGV, GEMINI_ARGV, customReviewer, type ReviewerTools } from "./reviewRows";

const CLASSES = { c1: "haiku", c2: "sonnet", c3: "opus", c4: "fable" };
const CLAUDE: ReviewerSpec = { kind: "claude", class: null, effort: null };
const CODEX: ReviewerSpec = { kind: "command", preset: "codex", argv: [...CODEX_ARGV] };
const COPILOT: ReviewerSpec = { kind: "prBot", bot: "copilot" };

/** A host whose probe found `found` reviewer CLIs; `reviewers` is the field of protocol 8's probe (helper 6). */
const host = (name: string, found: string[] | undefined): HostView =>
  ({
    name,
    kind: "local",
    settings: {},
    state: { type: "ok" },
    probe: { claude: null, gh: null, git: null, home: null, ...(found === undefined ? {} : { reviewers: Object.fromEntries(found.map((cli) => [cli, { path: `/bin/${cli}`, version: null }])) }) },
    auth: null,
    clones: [],
    cloneRoots: [],
    awaited: false,
  }) as unknown as HostView;

describe("where the reviewer CLIs are found (the probe's `reviewers`, helper 6)", () => {
  test("a machine's probe names the CLIs it found; no field is unknown, not none", () => {
    expect(reviewerTools([host("This machine", ["codex"]), host("WSL Ubuntu", ["codex", "gemini"])])).toEqual({ known: true, on: { codex: ["This machine", "WSL Ubuntu"], gemini: ["WSL Ubuntu"] } });
    expect(reviewerTools([host("This machine", [])])).toEqual({ known: true, on: { codex: [], gemini: [] } });
    expect(reviewerTools([host("This machine", undefined)])).toEqual({ known: false, on: { codex: [], gemini: [] } });
  });
  test("a host that is down has no probe: it says nothing, and the others still count", () => {
    const down = { ...host("Build box", undefined), probe: null } as HostView;
    expect(reviewerTools([down, host("This machine", ["gemini"])]).on).toEqual({ codex: [], gemini: ["This machine"] });
  });
});

describe("a reviewer's line", () => {
  const tools: ReviewerTools = { known: true, on: { codex: ["WSL Ubuntu"], gemini: [] } };
  test("Claude: the highest model (issue #107), or the model and effort it names; always a fresh session", () => {
    expect(reviewerLine(CLAUDE, CLASSES, tools).words).toBe("Claude · the highest model · fresh session");
    expect(reviewerLine({ kind: "claude", class: "c3", effort: "high" }, CLASSES, tools).words).toBe("Claude · opus · high · fresh session");
  });
  test("a command: the preset's words, and where it is found", () => {
    expect(reviewerLine(CODEX, CLASSES, tools)).toEqual({ words: "Command · codex exec", found: "found on WSL Ubuntu", missing: false });
    expect(reviewerLine({ kind: "command", preset: "gemini", argv: [...GEMINI_ARGV] }, CLASSES, tools)).toEqual({ words: "Command · gemini -p", found: "not found on any machine", missing: true });
    expect(reviewerLine({ kind: "command", preset: "custom", argv: ["my-review", "--strict"] }, CLASSES, tools)).toEqual({ words: "Command · my-review --strict", found: null, missing: false });
  });
  test("where it is found is unknown until the probe's field arrives: no claim either way", () => {
    expect(reviewerLine(CODEX, CLASSES, { known: false, on: { codex: [], gemini: [] } })).toEqual({ words: "Command · codex exec", found: null, missing: false });
  });
  test("a PR bot acts on the PR, at step 12", () => {
    expect(reviewerLine(COPILOT, CLASSES, tools).words).toBe("PR bot · Copilot (acts on the PR, step 12)");
  });
});

describe("what + Add reviewer offers", () => {
  test("codex_is_offered_only_where_a_machine_has_it", () => {
    expect(addOptions({ known: true, on: { codex: ["WSL Ubuntu"], gemini: [] } }).presets).toEqual([{ preset: "codex", words: "codex exec", found: "found on WSL Ubuntu" }]);
    expect(addOptions({ known: true, on: { codex: [], gemini: [] } }).presets).toEqual([]);
    // No field yet: nothing says a machine has it, so no preset is offered; a typed command still is.
    expect(addOptions({ known: false, on: { codex: [], gemini: [] } }).presets).toEqual([]);
  });
  test("the PR bot has its own row: OFF while no PR bot is listed, never an add choice", () => {
    expect(prBotIsOff([CLAUDE])).toBe(true);
    expect(prBotIsOff([CLAUDE, COPILOT])).toBe(false);
    expect(Object.keys(addOptions({ known: false, on: { codex: [], gemini: [] } }))).toEqual(["claude", "presets"]);
  });
  test("Claude is offered in the board's order: haiku, sonnet, opus, fable, then the highest model (D2, L3 B)", () => {
    expect(addOptions({ known: false, on: { codex: [], gemini: [] } }).claude.map((each) => each.class)).toEqual(["c1", "c2", "c3", "c4", null]);
  });
});

describe("editing the review", () => {
  const review: ReviewSetup = { reviewers: [CLAUDE], blocksOn: ["critical", "important"], fixRounds: 2 };
  test("a reviewer is added at the end, and removed by its place", () => {
    expect(withReviewer(review, COPILOT).reviewers).toEqual([CLAUDE, COPILOT]);
    expect(withoutReviewer(withReviewer(review, COPILOT), 0).reviewers).toEqual([COPILOT]);
  });
  test("a typed command is a custom reviewer whose argv is its words; a refused text says why, in a command row's words", () => {
    expect(customReviewer("  my-review   --strict ")).toEqual({ reviewer: { kind: "command", preset: "custom", argv: ["my-review", "--strict"] } });
    expect(customReviewer("my-review 'x'")).toEqual({ why: "quotes are not supported" });
    expect(customReviewer("a; b")).toHaveProperty("why");
    expect(customReviewer("  ")).toEqual({ why: "it is empty" });
  });
  test("a severity is toggled; the blocks keep the order critical, important, minor", () => {
    expect(withBlocks(review, "minor", true).blocksOn).toEqual(["critical", "important", "minor"]);
    expect(withBlocks(review, "critical", false).blocksOn).toEqual(["important"]);
    expect(withBlocks({ ...review, blocksOn: ["minor"] }, "critical", true).blocksOn).toEqual(["critical", "minor"]);
  });
});

describe("the source chip of each part of the review", () => {
  const DEFAULT_REVIEW: ReviewSetup = { reviewers: [CLAUDE], blocksOn: ["critical", "important"], fixRounds: 2 };
  const DEFAULT = { chip: "default", words: "Default" } as const;
  const HERE = { chip: "set here", words: "Set here" } as const;
  const sources = (review: ReviewSetup, liveChip: SourceChip, staged = false) => reviewSources({ value: review, below: DEFAULT_REVIEW, belowChip: DEFAULT, liveChip, staged });

  test("the_review_group_lists_the_reviewers_with_sources: the default review is all DEFAULT", () => {
    expect(sources(DEFAULT_REVIEW, DEFAULT)).toEqual({ reviewers: [DEFAULT], blocksOn: DEFAULT, fixRounds: DEFAULT });
  });
  test("a layer set here: what the layer below holds stays DEFAULT, the rest is SET HERE", () => {
    const set = { reviewers: [CLAUDE, CODEX], blocksOn: ["critical"], fixRounds: 2 } as ReviewSetup;
    expect(sources(set, HERE)).toEqual({ reviewers: [DEFAULT, HERE], blocksOn: HERE, fixRounds: DEFAULT });
  });
  test("a staged value reads SET HERE for every part that differs from below, as it will once applied", () => {
    expect(sources({ ...DEFAULT_REVIEW, fixRounds: 3 }, DEFAULT, true).fixRounds).toEqual(HERE);
    expect(sources({ ...DEFAULT_REVIEW, fixRounds: 3 }, DEFAULT, true).blocksOn).toEqual(DEFAULT);
  });
  test("a layer found in a file or proposed gives its words to every part", () => {
    const found = { chip: "found", words: "Found · .jarvis.yml" } as const;
    expect(sources(DEFAULT_REVIEW, found).blocksOn).toEqual(found);
  });
});
