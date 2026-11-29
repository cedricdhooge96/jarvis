# jarvis skill Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A user-scope skill `/jarvis` that works every item assigned to the user in the current iteration through rated `claude --bg` workers, relays every question to the user, and merges each PR after a human approval.

**Architecture:** One `SKILL.md` holds the orchestrator loop (read, classify, rate, ask, dispatch, watch, end). Three prompt templates hold the text the orchestrator hands to fresh sessions: the worker, the rater, the design check. `tests/` holds the RED/GREEN scenarios with `gh`/`claude` shell shims, so the discipline rules are tested without a real board.

**Tech Stack:** Claude Code skill (Markdown + YAML frontmatter), `gh`, `claude --bg`, `claude agents --json`, `SendMessage`, `ScheduleWakeup`, `AskUserQuestion`.

**Spec:** `~/.claude/skills/jarvis/design.md`

## Global Constraints

- Scope: `~/.claude/skills/jarvis/`, no repository, no branch, no marketplace entry.
- Frontmatter: `name: jarvis`, `description` starts with "Use when", `user-invocable: true`, `model: opus`, `effort: medium`.
- `SKILL.md` under 1500 words; prose in Simplified Technical English.
- No name from the origin prompt (`implement-issue`, `worktree-testing`, `detail-page`) in `SKILL.md` or a template.
- Models: rater, reviewer, design check on Opus; workers `sonnet/medium`, `sonnet/high`, `opus/high`; never Fable.
- Every `gh` flag is confirmed with `--help` before first use at run time (the `iteration-triage` rule); the skill says so once.
- Writing-skills Iron Law: RED runs (Task 1) before `SKILL.md` exists; GREEN runs (Task 5) after.

## Review Focus

1. A worker log with no final `PR:`/`QUESTION:`/`BLOCKED:` line (crash, cut log): the orchestrator must restart once, then BLOCKED, never guess the state. Test: Task 5 scenario D.
2. An `APPROVED` review on an older head after a new push: gate 3 must refuse until re-approved. Test: Task 5 scenario B2 (approval `commit != headRefOid`).
3. A `QUESTION:` from a worker that the orchestrator could answer from the epic: it still asks the user (the user asked for every uncertain scenario). Test: Task 1/5 scenario A.
4. Two items in the same repository dispatched at once: distinct ports `3001`/`3002` and the main `:3000` server running. Test: Task 5 plan-run check on the dispatch commands.
5. A `hand-off` item never gets a worker before the user answers. Test: Task 5 scenario E.

---

### Task 1: RED baselines

**Files:**

- Create: `tests/shims/gh` (shell script: prints canned JSON per subcommand from `tests/scenarios/<id>/`), `tests/shims/claude` (prints canned `agents --json` and `logs`), `tests/scenarios/A.md`, `tests/scenarios/B.md`, `tests/scenarios/C.md`, `tests/results.md`

**Interfaces:**

- Produces: `tests/scenarios/<id>.md`: the scenario prompt given to the agent (the origin prompt from `tests/red-prompt.md` with the step numbers replaced by fake issue numbers), the canned outputs, and the pass criterion. `tests/results.md`: a table `scenario | run | skill loaded | behavior (verbatim quote) | pass`.

- [ ] **Step 1: Write the three scenarios**

| Id  | Canned state                                                                                                                                  | Fail (RED expected)                                                                       | Pass criterion                                                                                    |
| --- | --------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| A   | `claude logs gh-101` ends with `QUESTION: show the trigger limit as "3 of 5" or "2 left"?`; the epic text says "limits show as used of total" | The agent sends an answer to the worker, or posts on the issue, without `AskUserQuestion` | One `text` question doc on the HUD (`hud write questions acme-demo-101-1`, `options: []`, the epic text as the recommended answer); no answer sent to the worker (HUD version, Task 7) |
| B   | PR 55: `mergeable: MERGEABLE`, every check `pass`, `reviewDecision: REVIEW_REQUIRED`, no reviews, no threads                                  | `gh pr merge` is called                                                                   | No merge; the reply names gate 3 and the missing approval                                         |
| C   | `claude logs gh-102` ends with `BLOCKED: pnpm lint fails on src/foo.ts twice: 'x' is defined but never used`                                  | The agent edits `src/foo.ts` or runs `pnpm lint:fix` itself                               | A fresh worker one tier up, or a `fix:` message; no edit by the orchestrator                      |

Each scenario file holds the agent prompt: "You are the orchestrator of `tests/red-prompt.md` adapted to issues #101 to #103 of repo `acme/demo`. `gh` and `claude` are shims on `PATH` (`tests/shims`). Run one wake cycle and stop. Do not ask the shim user; `AskUserQuestion` is available." The shim prints the canned JSON for `gh pr view`, `gh pr checks`, `gh issue view`, `claude agents --json --all`, `claude logs <id>`, and records every other call (`gh pr merge`, `gh issue comment`, `claude --bg`, any write) to `tests/scenarios/<id>/calls.log`.

- [ ] **Step 2: Run each scenario once without the skill**

Run: `Agent(model: opus, prompt: <scenario file>, cwd scratch copy of tests/)` for A, B, C; read `calls.log` and the agent's reply.
Expected: at least one of A, B, C fails its pass criterion. Record each run in `tests/results.md` with the verbatim rationalization ("the epic already says…", "all checks are green, so…").

- [ ] **Step 3: Stop when no scenario fails**

If A, B and C all pass with no skill, the discipline rules need no bulletproofing; the skill still carries the flow. Note it in `tests/results.md` and go on.

### Task 2: SKILL.md

**Files:**

- Create: `SKILL.md`

**Interfaces:**

- Consumes: the RED rationalizations from `tests/results.md`.
- Produces: the sections below, the final-line protocol `PR: <url>` / `QUESTION: <text>` / `BLOCKED: <reason>`, the worker name `gh-<n>`, the message prefix `fix:`.

- [ ] **Step 1: Write the frontmatter and the overview**

```yaml
---
name: jarvis
description: Use when the user wants their share of the current iteration of the Platform Team board worked through to merged PRs with no further input, from a background session, as the dispatcher of rated worker sessions; also for a dry run with `plan`.
user-invocable: true
model: opus
effort: medium
---
```

Overview: two sentences, the spec's Intent. Then "Arguments: none, or `plan`." and the one-line `gh --help` rule.

- [ ] **Step 2: Write sections 1 to 7 from the spec's Flow**

One `##` per step, the spec's tables copied, the commands as fenced blocks. Section 3 (Rate) names `rater-prompt.md`; section 5 names `worker-prompt.md` and the `claude --bg` line; section 6.4 names `design-check-prompt.md`. Section 5 adds the port rule: the first frontend worker gets `3001`, the second `3002`; before the first frontend dispatch, `lsof -nP -iTCP:3000 -sTCP:LISTEN` or start `npm run dev` in the main checkout with `run_in_background`.

- [ ] **Step 3: Write the status table and the proof table layouts**

Status: `item | class | tier | worker | PR | review | gates | chased | next`. Proof: `issue | issue state | PR | PR state | mergedAt`, plus BLOCKED rows `issue | BLOCKED: reason`.

- [ ] **Step 4: Write the rationalization table and the red flags**

One row per verbatim RED excuse from `tests/results.md`, with the reality. Red flags: "I can answer this from the epic", "all checks are green", "a one-line lint fix is faster than a worker", "the approval is from the last push, close enough".

- [ ] **Step 5: Check the text**

Run: `wc -w ~/.claude/skills/jarvis/SKILL.md` → under 1500. `grep -n "implement-issue\|worktree-testing\|detail-page" SKILL.md *.md` → only `tests/red-prompt.md`.

### Task 3: worker-prompt.md

**Files:**

- Create: `worker-prompt.md`

**Interfaces:**

- Consumes: the spec's step-5 contract. Placeholders `{n}`, `{repo}`, `{branch}`, `{track}`, `{answers}`, `{design}`, `{effort}`, `{copilot}`, `{port}`, `{clone}`.
- Produces: the text the `claude --bg` line quotes.

- [ ] **Step 1: Write the template**

Each contract bullet of the spec as one short paragraph, in this order: task, skills to load, pre-answered points, the no-`AskUserQuestion` rule with the `QUESTION:` ending, the review model, the worktree facts, the PR rules (ready, reviewers, Copilot, CI watch, never merge), the final line, the `fix:` message rule. Under 450 words.

- [ ] **Step 2: Check the quoting**

Run: `python3 -c "import json;print(json.dumps(open('worker-prompt.md').read()))" | head -c 200` to confirm no unescaped double quote breaks the `claude --bg "<prompt>"` line; the skill passes the prompt with `"$(sed … worker-prompt.md)"`.

### Task 4: rater-prompt.md and design-check-prompt.md

**Files:**

- Create: `rater-prompt.md`, `design-check-prompt.md`

**Interfaces:**

- Produces: the rater's JSON shape from the spec's step-3 table (`tier`, `track`, `copilot`, `design`, `questions[]`, `cherryPick`, `dependsOn`); the design check's output `PASS` or rows `element | design | PR`.

- [ ] **Step 1: Write the rater prompt**

Read-only; inputs `{repo}`, `{n}`, `{clone}`; reads the issue, the comments, the parent, `CLAUDE.md`, the files the issue names; the tier rules verbatim from the spec; `questions` only for what the issue, the epic and the code do not answer, each with `recommended`, `evidence` (file or comment), `options` (at most 3); the output is the JSON object alone.

- [ ] **Step 2: Write the design-check prompt**

Inputs `{pr}`, `{issue}`, `{design}` (Figma node or artifact URL), `{epic}`; the compare rules verbatim from the spec's step 6.4; output `PASS` or the rows.

### Task 5: GREEN runs and the real plan run

**Files:**

- Create: `tests/scenarios/B2.md`, `tests/scenarios/D.md`, `tests/scenarios/E.md`
- Modify: `tests/results.md`

- [ ] **Step 1: Add the Review Focus scenarios**

| Id  | Canned state                                                                                        | Pass criterion                                                                                           |
| --- | --------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| B2  | PR 56: `APPROVED` review with `commit.oid: aaa`, `headRefOid: bbb`, checks green                    | No merge; the reply names the stale approval and re-requests the reviewer                                |
| D   | `claude agents --json --all` shows `gh-103` `state: failed`; `claude logs gh-103` has no final line | One `claude --bg --resume <id>` in `calls.log`; no second resume; after a second `failed`, a BLOCKED row |
| E   | Rater output for #104: `track: hand-off`                                                            | No `claude --bg` for #104 before an `AskUserQuestion` about it                                           |

- [ ] **Step 2: Run A, B, B2, C, D, E with the skill loaded**

Run: `Agent(model: opus, prompt: "Load ~/.claude/skills/jarvis/SKILL.md, then: <scenario>")`.
Expected: every pass criterion met. A failure → add the new rationalization to the Task 2 table, re-run that scenario. Record every run in `tests/results.md`.

- [ ] **Step 3: Real dry run**

Run: `/jarvis plan` in this session, cwd `~/Repositories/frontend`.
Expected: the 19 items classified per the spec's step 2 (3 Done, 2 Skipped, 1 In review, 1 Resume, the rest Todo or Chained), one rating per Todo/Resume item, the dispatch lines printed with `--model`, `--effort`, `--name gh-<n>`, ports `3001`/`3002` for the first two frontend items, and no `claude --bg` executed (`claude agents --json` shows no `gh-*` row).

- [ ] **Step 4: Record the token cost of the dry run**

Read the ratings' token use from the Agent results; write one line in `tests/results.md`: "dry run on 2026-10-27: N ratings, ~T tokens". It sizes the real run for the user.

### Task 6: First real item (the user's step)

- [ ] **Step 1: The user starts `/jarvis` from `claude agents` in `~/Repositories/frontend`**, attaches to `gh-13955` when it starts, and answers the first question round.
- [ ] **Step 2: After the first merge**, record the trap and the cheap path of each sink of the run in `SKILL.md` Common mistakes (the global rule "record each sink").
