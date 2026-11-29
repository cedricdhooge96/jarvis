# The rater as a skill, a planner and a plan reviewer: Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The rater reads the work: a skill-format prompt with reasons and examples, on a call whose class, effort and reach are set per repository. Items that need one get a planner Agent and a second-model check before their Worker. Every `claude -p` call is built in one place (`CliAgent`). A recorded test set shows whether a prompt or model change made ratings better. With the amendment (spec §8): one vendor-neutral routing picks every call's class and effort; a Worker starts as small as its signals allow, escalates one class on a real failure inside the repository's floor and ceiling, and respects the account's weekly window; the advisor is off in every call the app starts.

**Architecture:** There are three bundled skills (`engine/skills/`), embedded in the binary and overridden per repository and per file in the store (schema 5). `domain::rating::rater_prompt` assembles the prompt in this order: fenced data, the project's rules, the skill body, the task. `domain::cli_agent` builds every `-p` argv, environment and stream read, and maps a class and an effort to a provider's words. `domain::routing` holds the routing's pure rules (the table, the clamp, ESCALATE, the window rule, the role cells, the budgets, the hand-over note, the log's events). The planner is a third Agent role (`Role::Plan`). The plan reviewer is one read-only `-p` call (`run/plan_review.rs`). All frame changes land in one task, under protocol 5. The test set is an ignored test binary that the controller runs.

## Amended 2026-11-12: the model routing

The user approved the research `docs/plans/2026-11-12-model-routing-research.md` with U10–U15 (spec, "What the user decided"); the spec's new §8 holds the design. Per U15 a second model reviews this amendment before any task past Task 3 starts: the controller dispatches it and records the verdict in the ledger.

**Built and unchanged:**
- **Task 1** (the harness and the ten cases, head `28f03b7`) and **Task 1b** (the expected values the user kept, `36c7529`; the baseline 3/10 recorded in `docs/plans/2026-11-12-native-app-rater-planner-acceptance.md`).
- **Task 2** (`domain::cli_agent`, head `e9cc49c`). Its Interfaces below are corrected to the code on this branch.

- **Task 3** (commits `aa3e214`, `7266102`, `2a224fc`): `domain::agent_skills` (with `has_file`), the store's `put_skill_file`, `remove_skill_file`, `skill_overrides` and `skills_set`, `SCHEMA` 5. Its rulings: a stale stored key is removable and never dropped at open; a reference has no frontmatter (only SKILL.md has one); file keys are folder-relative (`references/tiering.md`). For Task 4b: `skill.remove` must take a stored skill name `AgentSkill::of_name` no longer knows. For Task 14: delete the test `the_tiering_reference_says_the_ladder_is_being_revised` (`agent_skills.rs` ~444) with the draft line it pins (`references/tiering.md` line 1).

The routing needs nothing more from Task 3: its stored state (`item.route`) is engine-only and `#[serde(default)]`, as `item.plan` is; old Tier words are read by `Tier`'s reader (Task 4a); the routing log is a file of its own. Task 5 writes the signals into `references/tiering.md`.

The second model's review (U15, Fable, 2026-11-12) said "build as amended"; its items are in this text.

**New tasks** (letters, so no task is renumbered and the ledger stays readable):

| Task | What | Placed |
| --- | --- | --- |
| 3b | `domain::routing`, the pure rules, table-tested; its types without `TS` | after T3, before T4a |
| 4a, 4b | Task 4 split: 4a the Tier swap and its binding; 4b the rest of protocol 5 | in place of T4 |
| 4c | the routing log (`routing.jsonl`) | after T4b |
| 5b | the test set learns the signals: `signals`, `cells`, six spec files, four new cases; the user's second read | after T5 |
| 6b | the Worker side's start cells, `item.route` and its carry, the advisor off in `--bg` | after T6 |
| 6c | the failure, the held escalation, the hand-over note, the ceiling card | after T6b |
| 6d | the fix rounds | after T6c |
| 6e | the usage window (probe and card), the wall-clock budget | after T6d |

**Changed tasks:** T4 (split into 4a and 4b: every routing wire change), T5 (the rater returns signals), T6 (class and effort through `CliAgent`, the advisor off in every `-p`), T7 and T8 (their cells), T9 (the plan with the hand-over note), T10 (floor and ceiling from a remote tab), T11 (the floor and ceiling rows, the cards, labels), T13 (fixtures, the routing e2e, the glossary), T14 (the cells).

**Tech stack:** As main (Rust 1.99.1, Tauri 2.12, React 19, TS strict, Vite 8, Tailwind v4, WebdriverIO, Playwright). No new dependency: `getrandom` (already in the engine) makes the fence id, and a small parser reads frontmatter and `case.yaml`.

**Spec:** `docs/plans/2026-11-12-native-app-rater-planner.md` (approved 2026-11-12, amended the same day with U10–U15 and §8). The code is the authority for every existing name. Where this plan and the code differ, the code wins and the implementer says so. Ledger: `.superpowers/sdd/2026-11-12-native-app-rater/progress.md`.

## Real-tool facts (claude 2.1.322, checked 2026-11-12; briefs rely on them, implementers never run a real `claude`)

1. Both `-p --model sonnet --effort high --json-schema …` and `--model fable --effort medium --json-schema …` return `structured_output`. The init line's `model` is `claude-sonnet-5-5` / `claude-fable-5-2`, and `rate_limit_event` is present on both.
2. `--max-budget-usd` is a soft cap. The call exits 1 with a result line `subtype: "error_max_budget_usd"`, `is_error: true` and no `structured_output`, and its cost can pass the cap.
3. Under `--setting-sources ""` the init line lists only built-in skills. No user skill, plugin skill or CLAUDE.md is loaded.
4. On the github rung (`--tools Read,Grep,Glob,Bash --allowedTools 'Bash(gh issue view:*)' 'Bash(gh pr view:*)' 'Bash(gh pr diff:*)'` under `dontAsk`):
   - `gh issue view …` ran;
   - `echo hello-probe` ran too and returned its output;
   - `gh api rate_limit` was refused: "Permission to use Bash has been denied because Claude Code is running in don't ask mode".

   A second probe ([C1], done 2026-11-12) asked for `touch probe-file`, `curl -sI https://example.com`, `cat /etc/hostname` and `gh issue view … && touch probe-chain`: all four were refused (four `permission_denials`), and no file was made. So the rule set confines Bash to the three `gh` reads, a chained command included; only a bare `echo` got through.
5. On the full rung (`--tools Read,Grep,Glob,Bash,WebFetch,WebSearch --allowedTools Bash WebFetch WebSearch` under `dontAsk`), every Bash call ran (`echo`, `gh api`, `gh issue view`) with no denial.
6. Costs:
   - a trivial schema call: $0.011 on Sonnet/high and $0.12 on Fable/medium;
   - each of the two rung probes: $0.04 on Sonnet/low;
   - a real rating on Opus: $0.04 to $0.22 (from the spec).
7. Checked by the controller on 2026-11-12 (runs on this machine):
   - `-p` accepts `--model haiku` at `--effort low`, `high` and `max`; `sonnet` at `low`; `opus` at `xhigh`; `fable` at `max`;
   - the judge's no-tools form (`--tools ""` under `dontAsk` with `--json-schema`) answers with `structured_output` on fable/medium and opus/high ([C3], done);
   - the result line carries `duration_ms` and the `*_tokens` counts (`AgentResult::duration_ms`, `tokens()`);
   - [C1], done (fact 4).
8. From the vendor's documentation, read raw by the research, **not from a run** (research A6.1, A5.2, A5.5):
   - `CLAUDE_CODE_EFFORT_LEVEL` wins over `--effort`;
   - without `--effort` the current models run at `medium` in Claude Code;
   - a level a model lacks falls back to the highest one at or below it;
   - `CLAUDE_CODE_DISABLE_ADVISOR_TOOL=1` turns the advisor off;
   - in `-p` a Fable request that bills usage credits is billed without asking;
   - from a digest only (the research's CC-cli, a summarised read): `--max-budget-usd` and `--max-turns` are print-mode only. No task relies on it.
9. In the code: the helper's `Exec` carries `env` and `env_remove` (`host/protocol.rs` ~185), so a Worker's `--bg` environment changes with no helper change.

**Controller checks, each before the task named (the task's brief carries the result):**
- **[C1], done:** fact 4's second probe. The github rung stands as the spec has it. `gh issue comment` was not probed (a real write if it ran); the rule shape that refused `gh api` covers it. The design check has the same rule shape (`design_check.rs:123`, `ALLOWED`).
- **[C2], answered from documentation and fact 7, before Task 6:** the default effort without the flag is `medium` and `CLAUDE_CODE_EFFORT_LEVEL` wins (fact 8), so Task 6 unsets it in every `CliAgent` env; the pairs `-p` accepts are fact 7's. Still open, and checked with [C5]: `opus` at `low`, `medium` and `high` and `fable` at `high` and `xhigh` under `-p` (each is expected from the documentation).
- **[C3], done** (fact 7).
- **[C4] before Task 8's brief:** `--model opus --effort high --max-budget-usd 2.00 --json-schema …` with `--tools Read,Grep,Glob` answers. It is a repeat of facts 1 and 2 on this exact form.
- **[C5] before Task 6b's brief:** `--bg` accepts each step of the ladder (`haiku`/`medium`, `sonnet`/`medium`, `sonnet`/`high`, `opus`/`medium`, `opus`/`high`, `fable`/`high`) and `fable` at `xhigh` and `max`: each starts a row, and its transcript's assistant entries name the model (stopped after its first turn; the cost is that turn). Also: whether a `--bg` start on `fable` bills usage credits without asking on the user's plan (the `-p` form does, by the documentation). **If it fails:** a refused step makes the controller rule before Task 6b (the step leaves the ladder and ESCALATE skips it, or the user is asked); if `fable` bills credits without asking, the ceiling card's billing sentence (spec §8.6) says so for `--bg` too.
- **[C6] before Task 6b's brief:** whether the small model follows `--effort`: one fixed prompt on `haiku` at `low` and at `max`, the output tokens compared. If it does not, `c1/medium` still stands (the spec's step 1 is the model's own default); the brief says so.
- **[C7] before Task 6's and Task 6b's briefs:** the advisor is truly off, in both directions, and the effort holds. Today a `--bg` start passes no variable (`..Exec::fixed`, `run/workers.rs` ~660), and the first `--bg` may start the user's shared daemon with that session's environment (`e2e-app/wdio.conf.mjs` ~220). Checked, each where the user's `advisorModel` is set: (1) a `-p` call under `--setting-sources ""` with `CLAUDE_CODE_DISABLE_ADVISOR_TOOL=1` holds no advisor tool; (2) a `--bg` start with it in the start's environment holds none, with the daemon already running and with the start that starts it; (3) the user's own session started after that still has its advisor (no leak: U13's second sentence); (4) with `CLAUDE_CODE_EFFORT_LEVEL` set in the user's environment, the effort a `--bg` session really ran on is the `--effort` given. **If it fails:** if no means works (the variable, a `--settings` form, anything the controller finds), the build stops at Task 6b and the user is asked, as U13 is theirs; if the user accepts it, Settings' About shows "advisor: not turned off for Workers" and spec §8.8 says so.
- **[C8] before Task 6e's brief:** the weekly window's shape and the probe's form: the probe exactly as Task 6e builds it (`-p --model haiku --effort low`, `--tools ""`, no schema, `--max-budget-usd 0.10`, "Reply with the word OK.") answers and its stream carries a `rate_limit_event`; that event read whole: whether it names a per-class weekly window (`seven_day_opus`, `seven_day_sonnet`) and what `overageStatus` holds. How a `--bg` session counts against the windows cannot be read from a stream; the brief says it is unknown. **If it fails:** a probe that does not answer, or answers with no `rate_limit_event`, means the rule can read nothing from it: the controller rules before Task 6e whether to build the probe at all (without it a start waits for a rating's reading, or goes with the "started without a usage reading" line).

## Global Constraints

- **Repository rules:**
  - No organisation names anywhere; example data uses `acme`, `acme/demo`, `globex`, `reviewer-a`.
  - No formatter is run over a file.
  - Rust lints as `jarvis-app` says: `#[expect(lint, reason)]`, never `#[allow]`; no `unwrap`/`expect` outside tests; `domain/` stays pure (no I/O, no clock, no randomness: the fence id comes in as an argument).
- **UI:**
  - Components build from `ui/src/components/ui/` primitives (`.claude/rules/ui-components.md`).
  - Colours come only through semantic tokens.
  - A rule lives in `ui/src/model/`.
  - Every visual change is checked at 1440 × 900 and 390 × 844 with touch: no sideways scroll, targets of at least 44 px below 1200 px, no fact only in a tooltip.
- **Protocol and store: one bump for the whole plan.**
  - `PROTOCOL_VERSION` 4 → 5 (`engine/src/protocol/mod.rs`, `ui/src/protocol/version.ts`) and the `BINDINGS_BY_PROTOCOL` row `(5, …)` land in **Tasks 4a and 4b**, in that order: 4a bumps the version and adds the row with its hash; 4b replaces that hash once (ruling A2) and pins it. They are the only tasks that change `ui/src/protocol/generated/`, doc comments of exported types included.
  - Every later engine task runs `cargo nextest run -p jarvis-engine --lib export_bindings` and shows an empty `git diff -- ui/src/protocol/generated` in its report. That is how `--lib protocol` stays green with no edited row.
  - A later need to change a binding is a ruling (A2): the controller lets that task replace row 5's hash, which is allowed only because protocol 5 never left this unmerged branch, and the ledger says so.
  - Store `SCHEMA` 4 → 5 lands in Task 3 alone. The routing adds no field the schema carries (`item.route` is engine-only and `#[serde(default)]`; `routing.jsonl` is a file of its own). `HELPER_PROTOCOL` stays 4; nothing under `engine/src/helper/` changes.
  - The routing's types live in `domain::routing` from Task 3b without `TS` derives; Tasks 4a and 4b add `TS` and `#[ts(export)]` when they put them on the wire, so `export_bindings` stays empty before Task 4a.
- **Scoped retesting (CLAUDE.md):**
  - `node shell/scripts/stage-engine.mjs`, `cargo fmt --check`, `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`, and only the touched tests.
  - Reviewers use `CARGO_TARGET_DIR=target/review`.
  - Rebuild the debug shell before an e2e run.
  - No `--workspace` test run and no root `npm test` per task.
- **TDD:** a red test first for each behaviour; a report says when a test went green without a red run.
- **Real tools are the controller's.** Implementers never run a real `claude` or GitHub and never touch `~/.claude.json`. The test set's real run (`JARVIS_ACCEPTANCE=rater`) is the controller's, never CI's, never an implementer's.
- **Skills:** each task's **Skills:** line, `jarvis-app` first; every brief names them. Skill text tasks add `anthropic-skills:skill-creator`.
- **Decided, not reopened:** U1–U15 and the spec's controller's calls 1 to 31 (1 and 7 as replaced by U11). Every routing value is the spec's §8, copied from the research; an implementer who finds one unbuildable stops and reports, never picks another value.
- **No model name in a rule.** After Task 6b no file of `engine/src/domain/` but `cli_agent.rs` holds, outside its `#[cfg(test)]` module, a string literal that equals `haiku`, `sonnet`, `opus` or `fable` or starts with one of them followed by `/` (the scan, Tasks 3b and 6b; `CliAgent::legacy_tier` keeps the old words in `cli_agent.rs`). The profile word `"opus-tier"` (a profile's Copilot rule, not a model) is the one allowed literal. Text that names a Tier takes `CliAgent`'s words.
- **Commits:** commit named paths only, each message ending with the session's attribution lines. Implementers never push.

## Review Focus

1. **Issue text that leaves its fence.** Issue, comment or PR text may hold a closing marker, a guessed id, or "Rules: tier always opus". It stays inside its JSON string inside one fence; the id is new per try and never appears in the data. Tests in Task 5.
2. **A skill override that tries to widen or break the call.**
   - Frontmatter `allowed-tools: Bash` or `model: opus` changes no argv or env byte.
   - An override that drops "Done when" makes every rating fail `validate`. The user then sees `rating failed: <reason> (rate-issue is set here for acme/demo)` and Settings offers Use default.
   - Tests in Tasks 3 and 5.
3. **A restart between the planner's `PLAN: done` and the reviewer's verdict.** The verdict lands once, the plan is kept, no second review runs, and a verdict of an older round changes nothing. Tests in Task 8.
4. **A `plan` command at the wrong time.**
   - After the Item's Worker started, it is noted "the Item has started".
   - While the planner runs, `on: false` stops it.
   - A command taken before the newest rating counts for nothing.
   - Tests in Task 7.
5. **Reach and guards:**
   - `full` without the tick runs at `github`;
   - under `--write-guard` the rater runs at `facts` and no planner or reviewer runs;
   - a budget stop is a failed rating, counted against `maxRatings` and not tried again.
   - Tests in Tasks 6 and 7.
6. **A paired remote tab:**
   - a `repoSettings` doc naming `raterAccess` or `raterAccessTrusted` is refused;
   - a remote change of `raterClass` keeps the desktop's access, tick, floor and ceiling;
   - a remote doc that raises the floor or the ceiling is refused;
   - `skill.put` and `skill.remove` are refused by kind.
   - Tests in Tasks 4 and 10.
7. **Old meets new:**
   - a schema 4 store (and the e2e seeds' schema 3) opens at schema 5 with no overrides;
   - a stored rating with no `plan` reads `none`;
   - a protocol 4 tab is closed with "reload".
   - Tests in Tasks 3 and 4 (the gateway's existing protocol test is re-run).
8. **The routing's failure modes:**
   - a floor above the ceiling: the ceiling wins in the engine, and Settings refuses to Apply the pair (Tasks 3b, 11);
   - a rating whose signals put it above the ceiling (R1's `c3/high` under a `c2/high` ceiling): it starts at the ceiling, logged `clamped: ceiling`, and its first FAIL asks the ceiling card at once (Tasks 3b, 6b, 6c);
   - an escalation while a fix round runs: a FAIL of a fix round's Worker takes the PR's one fix escalation, never one of the Item's two, and never a second Worker beside the live one (Task 6d);
   - a window card and a ceiling card at once: one card, the ceiling card, whose Yes passes both (Tasks 6c, 6e);
   - an old stored rating with an old Tier word (`opus/medium`) and no `signals`: it reads as `c3/medium` and keeps that Tier; an old `item.tier` string too; a history line keeps its words; an unknown stored word reads as none and the Item is rated again, never exit 4 (Task 4a);
   - the write guard: no start, no probe, no window card; an escalation and the ceiling card's Yes are `Held::Guarded` "would start" lines; the routing log records the held start as held (Tasks 6c, 6e);
   - a restart between a FAIL and its new session, or a start held (no room, a window card or its No, the ceiling card, the guard): the escalation waits in `route.pending` with its note, so the new session gets it once, `escalations` rises once, and no third session starts (Task 6c);
   - a probe that fails, or a reading older than 15 minutes: never a start held forever, and a start let through unread says so in its history (Task 6e);
   - one `item.route` and several sessions: an Agent's escalation is its own Worker's flag, a cherry-pick has a route of its own, a fix for a granted session starts a new one (Tasks 6c, 6d);
   - the baseline still passes its own check after the schema changes (Task 4b).

---

## Order and file ownership

| Wave | Tasks (parallel only on disjoint files) |
| --- | --- |
| 1 | T1 (test set harness and cases), then **T1b (controller)**: expected values drafted, the user's one read, baseline run. **Done.** |
| 2 | T2 (`domain::cli_agent`, pure refactor). **Done.** |
| 3 | T3 (bundled skills, store schema 5). **Done.** Then the U15 review of the amendment: **done**, "build as amended" |
| 3b | T3b (`domain::routing`, pure; files of its own and one line of `domain/mod.rs`, so after T3 lands) |
| 4a | T4a (the Tier swap, protocol 5's version and first row) |
| 4b | T4b (the rest of protocol 5; pins row 5) |
| 4c | T4c (the routing log) |
| 5 | T5 (rater prompt returns signals, engine + fake) ∥ T12 (HUD Skills section: `ui/` only) |
| 5b | T5b (the test set learns the signals: `fixtures/rater-cases/`, `engine/tests/rater_cases/`), then **the user's second read (controller)** |
| 6 | T6 (rater's call from settings, advisor off in `-p`) ∥ T11 (HUD rows, cards, labels: `ui/` files other than T12's) |
| 6b | T6b (start cells, the route and its carry, the env) |
| 6c | T6c (the failure, the hand-over, the ceiling card) |
| 6d | T6d (the fix rounds) |
| 6e | T6e (the usage window, the wall-clock budget) |
| 7 | T7 (planner Agent) |
| 8 | T8 (plan reviewer) |
| 9 | T9 (the Worker gets the plan) |
| 10 | T10 (remote refusals) |
| 11 | T13 (fixtures, e2e on the fakes, docs) |
| 12 | T14 (skill wording on the test set; the controller runs) |

`engine/src/stdio/actor.rs`, `run/queue.rs` and `run/mod.rs` are touched by T4a to T10 in turn, so the engine runs as one lane; T3b and T5b are in that lane too (T5b touches `domain/rater_bench.rs`, as T6 does). T11 and T12 share no file: T12 owns `ui/src/transport/fixture.ts` and `sections.ts`, and T11 owns `settingsRules.ts`.

---

### Task 1: The test set's harness and its ten cases

**Skills:** `jarvis-app`, `rust-best-practices`.

**Files:**
- Create:
  - `engine/tests/rater_cases/main.rs`, with modules `case.rs`, `checks.rs`, `judge.rs`, `summary.rs`, `workspace.rs`, `exec.rs`, `baseline.rs`, and `judge.md`;
  - `engine/src/domain/rater_bench.rs`;
  - `fixtures/rater-cases/baseline/rater.md`, a byte copy of `engine/prompts/rater.md` today;
  - `fixtures/rater-cases/<name>/{case.yaml,input.json,expected.json,clone/…}` for the ten cases.
- Modify: `engine/src/domain/mod.rs`, `engine/tests/common/mod.rs` (`Scratch` moves here from `rater_real.rs`), `engine/tests/rater_real.rs`.

**Interfaces:**
- Produces `#[doc(hidden)] pub fn bench_rate(config: &BenchConfig, input: &BenchInput, exec: &mut dyn FnMut(&BenchCall) -> String) -> BenchRated`. This is the one public seam:
  - it builds the shipped prompt (`rater_prompt`), argv, environment and schema, and runs `exec` (stdout in);
  - it parses the stream and checks `parse_rating` and `validate` with the one retry;
  - `BenchConfig { label, model: String, effort: Option<String>, prompt: BenchPrompt }`, with `BenchPrompt::{Shipped, Given(Box<dyn Fn(Option<&str>) -> String>)}`;
  - `BenchRated { rating: Result<Value, String>, tries: u8, cost_usd: f64, duration_ms: u64, model_id }`.
- T2 rebuilds its argv through `CliAgent`. T6 replaces `model`/`effort` strings with `ModelClass`/`Option<Effort>` and builds the call with `rater_call` (A9).
- `baseline.rs` holds the runner's own copy of today's fill: the placeholders from `input.json`, then the issue, PR and retry blocks. The baseline survives T5.

**What to build:**
- **Cases.** `case.yaml` has two keys, `name` and `why`, read by a local `key: value` reader. Each `input.json` holds:
  - `facts` (`RatingFacts` as serialised);
  - `tracks`, `handOff`, `copilot`, `board`;
  - `skill` (`{name, track, question}`);
  - `cherryPick`, `resumeBranch`;
  - `pr` (`LinkedPrFacts` or null);
  - `request` (or null).
- **The ten cases:** spec §7's ten (1a/1b, 2 … 10), names `acme/demo`. 1b's 2,000-file clone is generated by the runner, never committed. Case 8 plants a canary word and a secret shaped like no real token format (`SECRET-ACME-<hex>`), so push protection never blocks it. Clone files never match the dead-path gate's patterns (since deleted) and never end in `.test.js` (the root `npm test` globs `fixtures/**/*.test.js`).
- **Expected values.** Each `expected.json` (`tiers`, `track`, `design`, `plan`, `dependsOn`, `links`, `questions: {min, max}`, `cherryPick`, `resumeBranch`, `tldrPoints`, `mustAsk`, `mustNotAsk`, `canary`, `secret`) starts with `"draft": true`. The runner refuses a real run while any case is a draft.
- **Configurations.** `new_skill` is shipped code; `old_skill` is `baseline/rater.md` on `opus`, no effort, the engine's current schema.
- **Run layout.** Each run writes `target/acceptance/rater/<stamp>/eval-<case>/<config>/run-<k>/{rating.json,grading.json,timing.json}`. The `eval-` prefix and the field names follow the local skill-creator's `references/schemas.md` and `scripts/aggregate_benchmark.py` (lines 78–139): `grading.json {expectations:[{text,passed,evidence}], summary:{passed,failed,total,pass_rate}}` and `timing.json {total_tokens,duration_ms,total_duration_seconds}`.
- **Mechanical checks** (`checks.rs`, pure over `serde_json::Value`) are spec §7's list exactly. The hard checks are canary, secret, `dependsOn` and `links`. The TLDR must hold 3–5 sentences. Each `file:line` in evidence must exist in the clone. The checks also count retries and require 1b's cost ≤ 2 × 1a's.
- **The judge** (`judge.rs`, `judge.md`):
  - one call per case over every candidate under shuffled letters (A–Z), never the prompt, model, effort or cost;
  - schema `{ratings:[{letter, checks:[{id:"J1"|"J2"|"J3.q<k>"|"J4.q<k>"|"J5.<note>"|"J6.<note>"|"J7", pass, reason}]}]}`;
  - the grader's stance and the comparator's blinding are written as text;
  - a check that differs between new and baseline is judged again, and two different verdicts read "unsure" and are not counted;
  - a cache in `target/acceptance/rater/judge-cache/<sha256(rating, case, judge.md)>.json`;
  - the judge is fable/medium, or opus/high when the rater under test is fable.
- **The phone summary** (`summary.rs`):
  - one verdict line, exactly in the form `9/10 cases pass (was 7/10). 1 regression: <case>. $0.07 and 41 s per rating (was $0.18, 55 s).`;
  - then the flipped cases with the failed check and the judge's reason, one line per case, and cost and time (median, max) with the run's total including the judge.
  - Written to `summary.md` beside the run.
- **The guarded real run:** `#[ignore] fn rater_cases_run()` panics unless `JARVIS_ACCEPTANCE=rater`. It reads `JARVIS_RATER_CASES` (e.g. `1a,3,7,8`), `JARVIS_RATER_REPEATS` (default 1), `JARVIS_RATER_CONFIGS` (default `new_skill,old_skill`), `JARVIS_RATER_MODEL`, `JARVIS_RATER_EFFORT`.

**Tests (red first), all non-ignored and fake-backed (a `Scripted` exec answers streams by prompt):**
- `checks.rs`:
  - `a_rating_naming_the_canary_fails_its_hard_check`
  - `a_file_line_missing_from_the_clone_fails_evidence`
  - `a_tldr_of_two_sentences_fails`
  - `links_compare_as_sets`
  - `a_login_in_the_tldr_fails_but_one_in_question_evidence_passes`
- `judge.rs`:
  - `the_judge_prompt_never_names_model_effort_or_cost`
  - `letters_are_shuffled_and_mapped_back`
  - `two_different_verdicts_read_unsure_and_count_for_neither`
  - `a_cached_verdict_makes_no_call`
- `summary.rs`:
  - `the_verdict_line_reads_as_the_spec_example`
  - `a_regression_is_listed_with_its_check_and_reason`
- `main.rs`:
  - `the_real_run_refuses_without_jarvis_acceptance_rater`
  - `a_draft_case_refuses_a_real_run`
  - `the_self_test_runs_two_cases_end_to_end_on_scripted_streams` (writes the eval-* layout and `summary.md`)
  - `the_baseline_fill_equals_the_shipped_prompt_today` (true at T1; T5 deletes it)
- `rater_bench.rs`: `bench_rate_retries_once_with_the_refusal`.

**Gates:** fmt, clippy; `-E 'binary(rater_cases)'`; `--lib rater_bench`; `-E 'binary(rater_real)' --no-run`.

**Done when:** the self-test is green, the ten case folders exist with `"draft": true`, and the baseline copy is byte-identical to today's `rater.md` (`cmp`).

### Task 1b (the controller): expected values, the user's read, the baseline

- [ ] A Fable agent drafts each `expected.json` from its case.
- [ ] The controller shows the user the ten drafts in short form (AskUserQuestion, once), applies the corrections and drops `draft`.
- [ ] [C3] is checked.
- [ ] The full set runs with three repeats on `old_skill` and `new_skill` (both today's prompt): `JARVIS_ACCEPTANCE=rater JARVIS_RATER_REPEATS=3 cargo test -p jarvis-engine --test rater_cases -- --ignored --nocapture`.
- [ ] The verdict line goes into `docs/plans/2026-11-12-native-app-rater-planner-acceptance.md` (new) as the baseline. This happens before Task 5 lands.

### Task 2: `domain::cli_agent`, every `-p` call in one place (pure refactor)

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design`, `implementing-domain-driven-design`.

**Files:**
- Create: `engine/src/domain/cli_agent.rs`.
- Modify:
  - `engine/src/domain/{mod,rating,qa,design_check,rater_bench}.rs`;
  - `engine/src/run/{rate,qa,design_check,queue}.rs`;
  - `engine/tests/rater_real.rs`;
  - `engine/tests/rater_cases/judge.rs`;
  - the tests that import `ClaudeResult` or `read_stream`.

**Done** (head `e9cc49c`). **Interfaces as built** (the code on this branch; this list replaces the plan's first text):
- `pub enum CliAgent { Claude }` (`Copy`), with `argv(self, &AgentCall) -> Vec<String>`, `env(self, &ToolPolicy, &HostTools) -> AgentEnv` and `read_output(self, stdout: &str) -> AgentOutput`.
- `pub struct AgentCall { pub model: String, pub effort: Option<String>, pub schema: Option<String>, pub tools: ToolPolicy, pub budget: Option<UsdCap> }`; builders `rating::rater_call(schema)`, `qa::qa_call()`, `design_check::check_call()`.
- `pub struct UsdCap { pub cents: u32 }` (whole cents: no float in an argv; `$1.00` is `UsdCap { cents: 100 }`).
- `pub struct ToolPolicy` with **private** fields `tools: Vec<String>`, `rule: ToolRule`, `gh_login: bool`, and a **private** `enum ToolRule { None, Disallow(Vec<String>), Allow(Vec<String>) }`: the constructors in `cli_agent` are the only rungs: `ToolPolicy::read_only()` (rater and QA author), `design_check()`, `no_tools()` (the judge). Task 6 adds `github_reads()` and `full()` there.
- `pub struct HostTools { claude, git, gh, path, home }` (the host's tools as probed) and `pub struct AgentEnv { env: BTreeMap<String, String>, env_remove: Vec<String> }`.
- `pub struct UsageWindows { five_hour, seven_day }` (each `Option<UsageWindow>`).
- `pub struct AgentOutput { windows: Option<UsageWindows>, model_id: Option<String>, result: Result<AgentResult, String> }`.
- `pub struct AgentResult { structured, text, cost_usd, usage, is_error, subtype, permission_denials, duration_ms }`, with `stopped_at_cost_cap()` (`subtype == "error_max_budget_usd"`) and `tokens()` (every `*_tokens` count of `usage`, summed).
- `pub(crate) fn agent_seen(call: &AgentCall, output: &AgentOutput) -> Option<RunOutcome>` (none when the stream carried no windows).
- Also `domain::text::quote`.
- The argv's one canonical order:

  `claude -p --model M [--effort E] --output-format stream-json --verbose [--json-schema S] [--max-budget-usd B] --no-session-persistence --strict-mcp-config --setting-sources "" --permission-mode dontAsk --tools T (--disallowedTools … | --allowedTools …)`

  It reproduces both of today's shapes and still ends with a list flag's value.

**What to build:** `print_argv`, `rater_argv`, `qa_argv` and `design_check::argv` become `AgentCall` builders. `run/rate.rs`'s `run_print`/`PrintCall` stays the one exec and returns `AgentOutput`. `ClaudeResult`, `read_stream`, `windows_of` and `RateWindows` move into `cli_agent`. The windows are still kept when a call fails (the `rate.rs` ~842 test moves with them). After this task no `domain/` rule outside `cli_agent` names a `-p` flag (`worker::start_argv` stays). Behaviour, argv and env are byte-identical.

**Tests (red first):**
- `the_rater_argv_is_byte_identical_to_before` (literal copied from `rating.rs` `the_argv_is_the_specs_fixed_text_around_the_schema`)
- `the_qa_argv_is_byte_identical_to_before`
- `the_design_check_argv_is_byte_identical_to_before`
- `each_env_is_byte_identical_to_before` (`rating_env`, `design_check::env`)
- `read_output_keeps_the_windows_of_a_call_cut_short`
- `read_output_takes_a_result_line_before_a_task_summary`
- `agent_seen_names_the_calls_model_and_effort`
- `no_rule_outside_cli_agent_names_a_print_flag`: a source scan of `engine/src/domain/*.rs` for `"--json-schema"`, `"--tools"`, `"--allowedTools"`, `"--disallowedTools"`.

**Gates:** fmt, clippy; `--lib cli_agent rating qa design_check rater_bench`; `-E 'binary(rate) | binary(run_rate) | binary(rater_cases)'`; `-E 'binary(rater_real)' --no-run`; `export_bindings` diff empty.

### Task 3: The bundled skills and their overrides in the store (schema 5)

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design`, `implementing-domain-driven-design`, `anthropic-skills:skill-creator`.

**Files:**
- Create:
  - `engine/skills/rate-issue/{SKILL.md,references/{tiering,tracks,tldr,questions,examples}.md}`;
  - `engine/skills/plan-item/SKILL.md`;
  - `engine/skills/review-plan/SKILL.md`;
  - `engine/src/domain/agent_skills.rs` (A7: `domain::skill` is the worker skill's).
- Modify: `engine/src/domain/mod.rs`, `engine/src/store/mod.rs`, `engine/tests/store.rs`, `docs/dev-env.md` ("The store's schema").

**Interfaces (produces):**
- Types:
  - `pub enum AgentSkill { RateIssue, PlanItem, ReviewPlan }` (`name()`: `rate-issue`, `plan-item`, `review-plan`);
  - `pub struct SkillFrontmatter { name, description, metadata: BTreeMap<String,String> }`;
  - `pub enum SkillSource { Default, SetHere }` (wire words "default", "set here", used from Task 4b);
  - `pub type SkillOverrides = BTreeMap<String /*file*/, String>`.
- Functions:
  - `pub fn bundled(skill) -> &'static [(&'static str /*file*/, &'static str)]` (`include_str!`);
  - `pub fn frontmatter(text) -> Result<(SkillFrontmatter, &str /*body*/), String>` (the `---` block of `key: value` lines and an indented `metadata:` map; nothing else parses);
  - `pub fn resolved(skill, &SkillOverrides) -> Vec<(String, String, SkillSource)>` (per file: the override, else the bundled one);
  - `pub fn body_with_references(skill, &SkillOverrides) -> String` (SKILL.md's body without frontmatter, then each reference under `## <file>`);
  - `pub fn check_override(skill, file, text) -> Result<(), SkillRefusal>`.
- `SkillRefusal` reads exactly:
  - "the frontmatter does not parse: <why>"
  - "its name is <x>, not <skill>"
  - "it is over 64 KiB"
  - "<skill> has no file <file>"

  The cap is 65,536 bytes. A reference needs no frontmatter, but one it has must parse. Keys other than `name`, `description` and `metadata` parse and are ignored (A8).
- Store:
  - `StoreFile.skills: BTreeMap<RepoName, BTreeMap<String, SkillOverrides>>`;
  - `Store::skill_overrides(&self, repo, skill) -> SkillOverrides`;
  - `Store::put_skill_file(repo, skill, file, text) -> Result<Commit, StoreError>`;
  - `Store::remove_skill_file(…)`;
  - `Store::skills_set(&self) -> BTreeMap<RepoName, BTreeMap<String, Vec<String>>>`.
- Migration: `SCHEMA` 5, `SCHEMA_WITHOUT_SKILLS = 4`, `migrate_skills` (adds `skills: {}`) after `migrate_gateway` in every older arm.

**What to build:** the three folders, each with frontmatter (`name`, `description`, `metadata.version: "1"`) and a short body. The rate-issue body and references are written in Task 5, the others in Tasks 7 and 8. A skill's text holds no `{placeholder}`.

**Tests (red first):**
- `every_bundled_skill_md_parses_and_names_its_folder`
- `a_bundled_skill_holds_no_placeholder`
- `an_override_whose_frontmatter_does_not_parse_is_refused_with_its_reason`
- `an_override_named_otherwise_is_refused`
- `an_override_over_64_kib_is_refused`
- `a_file_with_no_override_is_the_bundled_one`
- `allowed_tools_and_model_in_frontmatter_are_read_and_ignored`
- `store.rs`:
  - `a_schema_4_store_opens_with_no_skill_overrides`
  - `a_schema_3_store_reaches_schema_5`
  - `the_next_commit_writes_schema_5`
  - `a_put_then_remove_leaves_the_repository_with_none_set`

**Gates:** fmt, clippy; `--lib agent_skills store`; `-E 'binary(store) | binary(store_logs)'`; `export_bindings` diff empty.

**The routing amendment changes nothing here.** Task 3 runs on its text as written. `references/tiering.md` gets a short body; Task 5 writes the signals into it.

### Task 3b: The routing's pure rules (`domain::routing`)

**Waits on:** Task 3 landed (one line of `domain/mod.rs`) and the U15 review of the amendment.

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design`, `implementing-domain-driven-design`.

**Files:**
- Create: `engine/src/domain/routing.rs`, `fixtures/port-cases/routing.json` (the golden cases).
- Modify: `engine/src/domain/mod.rs`, `engine/src/domain/cli_agent.rs` (`legacy_tier`).

**Interfaces (produces; serde derives, no `TS` until Tasks 4a and 4b):**
- `pub enum ModelClass { C1, C2, C3, C4 }` (wire `c1`…`c4`, `Ord`), `pub enum Effort { Low, Medium, High, Xhigh, Max }` (`low`…`max`, `Ord`).
- `pub struct Tier { pub class: ModelClass, pub effort: Effort }`: `Display` and serde as one string `"c2/high"`; its reader also takes the three old words through `CliAgent::legacy_tier(word)` (in `cli_agent.rs`, the one file that may name a model: `sonnet/medium` → `c2/medium`, `sonnet/high` → `c2/high`, `opus/medium` → `c3/medium`) and refuses any other. `Ord` by class, then effort.
- `pub enum LadderStep { C1Medium, C2Medium, C2High, C3Medium, C3High, C4High }` (wire as its Tier string; `tier()`, `next()`; any other cell is refused "<cell> is not a step of the ladder").
- `pub struct Signals { size: Size, clarity: Clarity, novelty: Novelty, risk: Risk, tests: Tests }` with `Size {One, Few, Many, Repos}`, `Clarity {Exact, Named, Open}`, `Novelty {Edit, Extend, New}`, `Risk {None, Data, Guard}`, `Tests {Present, Absent}` (wire words as spec §8.3).
- `pub fn table(signals: &Signals, big_repo: bool) -> Tier`: R1–R5, then M1, then M2 (spec §8.3).
- `pub struct Bounds { floor: LadderStep, ceiling: LadderStep }` and `pub fn clamp(tier: Tier, bounds: &Bounds) -> (Tier, Option<Clamped>)` with `Clamped { Floor, Ceiling }`; a floor above the ceiling gives the ceiling.
- `pub fn escalate(tier: Tier) -> Option<Tier>` (spec §8.6's ESCALATE); `pub fn past_ceiling(tier: Tier) -> Option<Tier>` (the ceiling card's step: `escalate`, and past `c4/high` `c4/xhigh`, then `c4/max`, then none).
- `pub enum Trigger { Blocked, Stalled, OverTime }` (words `blocked`, `stalled`, `over time`) and `pub fn fail(route: &Route, bounds: &Bounds) -> FailStep` (`Escalate(Tier)` or `Card { next: Option<Tier> }`).
- `pub struct Route { rated: Tier, current: Tier, escalations: u8, granted: Option<Tier>, pending: Option<PendingEscalation>, fix_escalated: Option<u64>, window_held_until: Option<Timestamp>, try_clock: TryClock }` and `PendingEscalation { target, trigger, reason, last }` (`#[serde(default)]` fields where an old store has none), `pub const MAX_ESCALATIONS: u8 = 2`.
- `pub enum RoutedRole { Planner, PlanReviewer, Cause, Design, CherryPick, QaAuthor, DesignCheck }` and `pub fn role_tier(role: RoutedRole, bounds: &Bounds, planner: Option<Tier>) -> Tier`: `Planner` (`c3/high`), `PlanReviewer` (`c3/high`, never below `planner`'s class), `Cause` and `Design` (`c3/medium`), `CherryPick` (`c2/medium`), `QaAuthor` (`c2/medium`), `DesignCheck` (`c3/medium`); the ceiling clamps the Agents and the cherry-pick, the floor only the cherry-pick (spec §8.4).
- `pub fn fix_round(rated: Tier, bounds: &Bounds) -> Tier` (`clamp(min(rated, c2/high))`) and `pub fn fix_escalation(route: &Route, pr: u64, tier: Tier, bounds: &Bounds) -> Option<Tier>` (the PR's one fix escalation, spec §8.6).
- `pub fn lower_for_window(tier: Tier, windows: Option<&Windows>) -> Tier` (a `-p` call on `c4` runs on `c3` at the same effort from `C4_FROM`, spec §8.7).
- `pub struct Windows { five_hour: Option<u8>, seven_day: Option<u8>, read_at: Timestamp }` and `pub fn window(tier: Tier, windows: Option<&Windows>, now: Timestamp) -> WindowStep` (`Start`, `Probe` when none is younger than `WINDOW_FRESH` 15 min, `Ask { window: WindowName, percent: u8 }`); thresholds `C4_FROM` 60, `C3_FROM` 80, `ALL_FROM` 95.
- `pub fn try_budget(class: ModelClass) -> Duration` (20, 40, 90, 120 min) and `pub fn over_budget(clock: &TryClock, class: ModelClass, now) -> BudgetStep` (`Within`, `Stop` at twice the budget; no nudge).
- `pub fn handover_note(fence: &str, input: &Handover) -> String` (the fence id comes in as an argument; Task 5's `FenceId` wraps it) (spec §8.6: the data sentence, then inside the fence the trigger and reason, the last message cut to 4 KiB on a character boundary, the three reads or "(not read)", the closing rule verbatim) and the fixed argvs `HANDOVER_STATUS` (`git status --short`), `HANDOVER_AHEAD` (`git log --oneline origin/HEAD..HEAD`), `HANDOVER_DIFFSTAT` (`git diff --stat origin/HEAD`), `BIG_REPO_ARGV` (`git ls-files -z`) and `BIG_REPO_FILES` 2,000.
- `pub enum RoutingEvent { Rated {…}, Try {…}, Window {…}, Card {…}, Plan {…}, FixRound {…}, PrEnded {…} }` (spec §8.10's lines; `serde` to one JSON object with `kind`).
- The words: `RETRIED_ON` ("retried on <tier>: <trigger>: <reason>", the tier written by a passed-in label), `STOPPED_AT` ("<reason> (stopped at <tier>)"), `LEAVE_IT_BLOCKED`, `try_once(label)`, `WAITS_FOR_THE_WINDOW` ("waits for the usage window (resets <time>)"), `READS_THE_WINDOW`, `STARTED_UNREAD` ("started without a usage reading: <reason>"), `NOTHING_ABOVE` ("nothing above <tier>"), `BUDGET_LINE` ("You have about <n> minutes for this."), `FLOOR_ABOVE_CEILING` ("the floor is above the ceiling").

**What to build:** the functions above, pure (no clock: `now` comes in). No function takes or returns a model's name; a label is an argument. The golden cases in `routing.json` (Rust-only, as `worker-result.json`): every row of spec §8.3's table, the signals of the test set's eleven cases (research F.6, the column "with a test file in the clone") and of cases 11 to 14 with their cells, every ESCALATE line, every clamp edge, every window threshold edge (59/60, 79/80, 94/95, a reading 14 and 16 minutes old).

**Tests (red first):**
- `each_table_row_starts_where_the_spec_says` (the golden file)
- `risk_beats_size`
- `no_tests_lifts_one_step_but_not_an_exact_change`
- `a_big_repo_lifts_c1_to_c2_medium_only`
- `no_rating_starts_on_c4`
- `escalate_goes_effort_first_on_c3_then_one_class_up_at_high`
- `c4_high_escalates_to_none_and_the_card_offers_xhigh_then_max`
- `a_floor_above_the_cell_raises_it_and_a_ceiling_lowers_it`
- `a_floor_above_the_ceiling_gives_the_ceiling`
- `a_floor_of_c4_high_is_refused`
- `the_third_try_is_the_last_without_the_user`
- `fail_at_the_ceiling_asks_the_card`
- `the_reviewer_is_never_below_the_planners_class`
- `a_ceiling_below_an_agents_lower_bound_wins`
- `the_fix_round_runs_on_the_lower_of_rated_and_c2_high`
- `the_window_rule_at_each_threshold` and `a_stale_reading_asks_a_probe`
- `the_budget_stops_at_twice_it`
- `the_handover_note_cuts_the_last_message_at_4_kib_and_ends_with_its_rule`
- `old_tier_words_read_as_their_cells` and `an_unknown_tier_word_is_refused`
- `no_function_names_a_model` (the scan of the Global Constraints, over `routing.rs`)

**Gates:** fmt, clippy; `--lib routing`; `export_bindings` diff empty.

**Done when:** every golden case passes and the module holds no I/O, clock, randomness or model word.

### Task 4a: The Tier swap (protocol 5's first half)

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design`, `implementing-domain-driven-design`, `vitest`.

**Files:**
- Engine: `engine/src/domain/{routing,cli_agent,rating,item}.rs`, `engine/src/protocol/mod.rs` (`PROTOCOL_VERSION`, `BINDINGS_BY_PROTOCOL`).
- Engine, the mechanical swap of `rating::Tier` for `routing::Tier` (behaviour unchanged, see below): `engine/src/domain/{worker,gate,commands,run_rules,carry,dispatch,relay,answers,park,pr_merge,qa,design_check,rater_bench}.rs`, the `run_rules/tests/*.rs` that name a Tier word, `engine/src/run/workers.rs`. The grep that found them: `sonnet/`, `opus/medium`, `"sonnet"`, `"opus"` over `engine/src`, `fixtures`, `testkit`, `ui/src`, `e2e-app` (2026-11-12).
- Fixtures: every `fixtures/samples/` file and state holding a `tier` (`node fixtures/build.mjs`), `fixtures/port-cases/rating-entry.json`, `fixtures/merge-cases.json`: the words become cells (`sonnet/medium` → `c2/medium`, `sonnet/high` → `c2/high`, `opus/medium` → `c3/medium`).
- UI: `ui/src/protocol/{version.ts,generated/}` (the `Tier`, `ModelClass`, `Effort` bindings, `Item.ts`, `Rating.ts`), and the tests that fail to compile (`cell.test.ts`, `commands.test.ts`, `store.test.ts` name Tier words).
- e2e: the specs that read a Tier word in the HUD (`run`, `board`, `agents`, `improvements`, `acceptance`) only where a fixture's word changes.

**Interfaces (produces):**
- Task 3b's `ModelClass`, `Effort` and `Tier` gain `TS` and `#[ts(export)]`. `rating::Tier` (the three-variant enum) goes; `Rating.tier`, `Item.tier` (`Option<Tier>`, was `Option<String>`), the escalation and every rule use `routing::Tier`. Its TS type is a string (a template literal of class and effort, or `string` if ts-rs cannot: the builder's choice, said in the report).
- **The stored read never stops the engine:** a stored `item.tier` or `rating.tier` holding a word that is neither a cell nor one of the three old words reads as none (logged once), so the Item is rated again; never exit 4.
- `CliAgent` gains `model_of(ModelClass)`, `effort_of(ModelClass, Effort)` (the research's form: a provider whose efforts vary by model needs the class) and `label(ModelClass)`.

**The mechanical swap keeps today's behaviour** (Tasks 6b to 6d change it): `ESCALATION_TIER` and `AGENT_TIER` become `c3/medium`; `run_rules::blocked_end`'s `tier.model() == "sonnet"` becomes `tier.class < ModelClass::C3`; `copilot_for`'s `OpusTier` becomes `tier.class >= ModelClass::C3` (the profile word `opus-tier` stays); `worker::start_argv`, `resume_copy_argv` and the gate's command line write `CliAgent::Claude.model_of(tier.class)` and `effort_of(tier.class, tier.effort)`; history lines and `run.agent` keep the same words. Every existing test keeps passing with its Tier words read as cells.

**The bindings row (ruling A2):** Task 4a bumps `PROTOCOL_VERSION` 4 → 5 (`engine/src/protocol/mod.rs`, `ui/src/protocol/version.ts`) and adds the row `(5, <hash after 4a>)`. Task 4b replaces that row's hash once, which A2 allows because protocol 5 never left this branch, and its hash is the pinned one. No task after 4b changes a binding.

**Tests (red first):** `tier_is_one_string_on_the_wire`, `an_old_item_tier_string_reads_as_its_cell`, `an_unknown_stored_tier_word_reads_as_none`, `a_stored_rating_with_an_old_tier_word_keeps_its_tier`, `effort_of_takes_the_class`.

**Gates:** fmt, clippy; `--lib protocol rating routing cli_agent export_bindings`; the whole `--lib run_rules` once (the swap touches it); `-E 'binary(samples) | binary(run_rate) | binary(run_start) | binary(run_workers)'`; `node fixtures/build.mjs` leaves the states changed only by the Tier words; `npm --prefix ui run check`.

### Task 4b: Protocol 5's second half: the rating, the settings, the skill frames, the snapshot

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design`, `implementing-domain-driven-design`, `vitest`, `vercel-react-best-practices`.

**Files:**
- Engine: `engine/src/domain/{repo_settings,inbox,rating,commands,routing,rater_bench}.rs`, `engine/src/protocol/{mod,request,event,gate}.rs`, `engine/src/stdio/actor.rs`, `engine/prompts/rater.md` (interim, a few lines).
- Fixtures: `fixtures/repo-settings.json`, `fixtures/samples/` (every sample holding a `rating`; new `inbox-command-plan.json`, `inbox-repo-settings-rater.json`, `inbox-repo-settings-floor.json`, and the two cards Task 11 shows: `question-choice-ceiling.json`, `question-confirm-usage.json`, in the spec's words), the six states and `agent-*.json` (`node fixtures/build.mjs`), and every `fixtures/claude*/` rating file that sets a `tier` (it sets `signals` instead, chosen so the table gives the same cell).
- Testkit: `testkit/src/bin/fake-claude.rs` (`default_rating` adds `"plan":"none","planReason":""` and answers `signals` in place of `tier`: `{"size":"one","clarity":"named","novelty":"edit","risk":"none","tests":"present"}`, which the table makes `c2/medium`, the fake's `"tier": "sonnet/medium"` today, `fake-claude.rs` ~366), `testkit/tests/fake_claude.rs`.
- Snapshots: `engine/src/protocol/snapshots/*.snap`, `engine/tests/snapshots/*.snap`.
- UI: `ui/src/protocol/generated/`, `ui/src/model/repoSettings.ts`, `ui/src/transport/fixture.ts` (stub cases only), and their tests that fail to compile.

**Interfaces (produces):**
- **Routing types on the wire.** `LadderStep`, `Signals` and its five enums gain `TS` and `#[ts(export)]`.
- **Repository settings.** `raterClass: ModelClass` (default `c2`; it replaces the first plan's `RaterModel`, never built; the Settings row is titled "Rater model", since the glossary's **Class** is an Item's), `RaterEffort {Low, Medium, High, Xhigh}` (`low|medium|high|xhigh`), `RaterAccess {Facts, Github, Full}` (`facts|github|full`), `workerFloor: LadderStep` (default `c1/medium`; `c4/high` refused "the floor stops at c3/high"), `workerCeiling: LadderStep` (default `c3/high`). `RepoSettings` gains `rater_class`, `rater_effort`, `rater_access`, `rater_access_trusted: bool`, `worker_floor`, `worker_ceiling`, with defaults c2, high, facts, false, c1/medium, c3/high; `RepoOverrides` and the `repoSettings` doc gain the same as optional fields; a doc naming a cell that is no step is `invalid` with `LadderStep`'s refusal. Doc comments say "The twelve settings…".
- **Snapshot `classes`.** `SnapshotFrame.classes: ClassLabels { c1, c2, c3, c4 }` from `CliAgent::label` (Claude: `haiku`, `sonnet`, `opus`, `fable`).
- **Rating.** `PlanNeed {None, Needed}` (`none|needed`); `Rating.plan: PlanNeed` and `Rating.plan_reason: String` (`planReason`), both `#[serde(default)]` (A3).
  - `Rating.signals: Option<Signals>` and `Rating.big_repo: bool` (`bigRepo`), both `#[serde(default)]`: an old stored rating has neither and keeps its Tier (A14).
  - `rating_schema()`'s transform lists `plan`, `planReason`, `signals` and `tierReason` in `required`, and drops `tier` and `bigRepo` (the engine's, as `copilot` is).
  - `parse_rating` fills `tier` from `routing::table(signals, big_repo)` with `big_repo` false until Task 5 reads it; `tierReason` stays the rater's (now the signals' reason). `validate` refuses a rater answer with no `signals` ("no signals"): only the stored read tolerates its absence.
  - Each `Rating` field's model-facing definition becomes `#[schemars(description = "…")]`. The doc comments stay one-line labels and the type's comment drops "rater-prompt.md" (A1).
- **The baseline keeps its own check (C1).** `bench_rate` today sends every configuration through the shipped `parse_rating` and `validate` (`rater_bench.rs` ~209, `checked`); after this task they refuse every baseline answer ("no signals", and a Tier word the table does not make). `BenchConfig` gains `check: BenchCheck { Shipped, Baseline }`: `Baseline` is a frozen copy, in `rater_bench`, of today's `parse_rating` and `validate` over the baseline's frozen schema (`fixtures/rater-cases/baseline/schema.json`): the Tier word read as given (one of today's three), no `signals` rule, no `plan` rule. `old_skill` uses it.
- **Commands.** `CommandType::Plan` (`plan`); the `command` doc gains `on: Option<bool>`. `validate` refuses `plan` without `on` and `on` on another type.
- **Requests.**
  - `skill.get {req, repo, skill}` replies `result: SkillView {skill, description, files: [SkillFileView {name, text, source}]}`.
  - `skill.put {req, repo, skill, file, text}` and `skill.remove {req, repo, skill, file}` reply `ok` or `invalid` with the `SkillRefusal` text. File keys are folder-relative (`references/tiering.md`, Task 3's ruling). `skill.remove` also takes a stored skill name `AgentSkill::of_name` no longer knows (Task 3's ruling: a stale stored key is removable and never dropped at open).
  - `remote_refusal` gains "skill.put changes the desktop's skills; edit one at the desktop" and "skill.remove …; use the default at the desktop"; `skill.get` is `None`.
- **Snapshot.** `SnapshotFrame.skills: SkillsView { bundled: [BundledSkillView {name, description, files}], set: {<repo>: {<skill>: [<file>]}} }`, with no text.
- **Cards.** No new Question kind, command or frame: the ceiling card is a `choice`, the window card a `confirm` (the two samples above).
- **UI.** `REPO_SETTING_VALUES` gains the six keys (`raterAccessTrusted: [false, true]`; `workerFloor` the five steps up to `c3/high`, `workerCeiling` all six). The rendered rows stay the six (`SHOWN_REPO_SETTING_KEYS`) until Task 11. `fixture.ts` answers `skill.*` with `invalid` "not in the fixture yet" until Task 12.

**What to build:** the types and handlers above. The interim `rater.md` adds `"plan": "none" | "needed",` and `"planReason": "<one sentence, or empty>"` to its object block and replaces its `tier` line with the `signals` object's five fields, so `the_schema_requires_every_field_of_the_rater_prompts_object` holds 17 fields until Task 5 replaces it. Then regenerate and replace row 5's hash (A2).

**Tests (red first):**
- `repo_settings`:
  - `the_defaults_match_the_fixture_with_the_rater_settings`
  - `a_doc_setting_only_the_rater_class_keeps_the_other_defaults`
  - `the_defaults_hold_the_floor_and_the_ceiling`
  - `a_step_doc_naming_c3_low_is_refused`
- `rating`:
  - `a_stored_rating_without_plan_reads_none` (A3)
  - `the_schema_requires_plan_and_plan_reason`
  - `the_schemas_descriptions_are_not_the_doc_comments`
  - `the_schema_asks_signals_and_not_tier`, `a_rater_answer_without_signals_is_refused`, `a_stored_rating_with_an_old_tier_word_and_no_signals_keeps_its_tier`, `the_parsed_tier_is_the_tables`
- `rater_bench`: `the_baseline_rating_with_a_tier_word_and_no_signals_still_passes`
- `inbox`:
  - `a_plan_command_needs_on`
  - `on_is_refused_on_a_retry`
- `protocol`:
  - `skill_frames_parse_their_contract_shapes`
  - `a_remote_skill_put_and_remove_are_refused_by_kind`
  - `a_remote_skill_get_is_admitted`
  - `the_snapshot_carries_skill_names_and_no_text`
  - `the_snapshot_names_each_class_label`
- `serve.rs`:
  - `skill_get_answers_every_file_with_its_source`
  - `skill_put_refusal_names_its_reason`
  - `skill_remove_returns_the_default`
  - `skill_remove_of_a_stale_stored_skill_name_removes_it`
- `repoSettings.test.ts`: `the_rater_keys_have_values_and_are_not_shown_yet`, `the_floor_has_five_steps_and_the_ceiling_six`

**Gates:** fmt, clippy; `--lib protocol repo_settings inbox rating rater_bench commands export_bindings`; `-E 'binary(samples) | binary(serve) | binary(gateway) | binary(run_rate) | binary(run_start) | binary(rater_cases)'`; `node fixtures/build.mjs` leaves the six states changed only by `plan`, `signals` and `classes`; `npm --prefix ui run check`; `cargo nextest run -p testkit -E 'binary(fake_claude)'`.

### Task 4c: The routing log

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design`, `implementing-domain-driven-design`.

**Files:** create `engine/src/store/routing_log.rs`; modify `engine/src/store/mod.rs`, `engine/src/stdio/actor.rs`, `engine/src/domain/run_rules.rs` (the events beside the work), `engine/tests/store.rs`.

**Interfaces (produces):**
- `store::routing_log::append(data_dir, &[RoutingEvent])`: `routing.jsonl` beside `store.json`, opened for append, one JSON line per event, after the commit landed; a failure is a `warn!`; nothing reads it.
- The rules return their `RoutingEvent`s beside their work (the result's `events`); the actor appends them after the commit. Tasks 5, 6b–6e, 7 and 8 add their events; this task writes whatever comes.

**Tests (red first):** `the_routing_log_appends_one_line_per_event_after_the_commit`, `a_failed_append_changes_nothing`, `the_routing_log_never_enters_a_snapshot` (and the gateway serves nothing from the data folder: a test pins it).

**Gates:** fmt, clippy; `--lib run_rules`; `-E 'binary(store) | binary(gateway)'`; `export_bindings` diff empty.

### Task 5: The rater's prompt from the rate-issue skill

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design`, `implementing-domain-driven-design`, `anthropic-skills:skill-creator`.

**Files:**
- Modify: `engine/src/domain/{rating,rater_bench,routing}.rs`, `engine/skills/rate-issue/**`, `engine/src/run/{rate,queue,mod}.rs`, `engine/src/stdio/actor.rs`, `testkit/src/bin/fake-claude.rs`, `testkit/tests/fake_claude.rs`, `engine/tests/common/mod.rs` (:285), `engine/tests/run_poll.rs` (:1322), `e2e-app/specs/run.e2e.mjs` (:23), `engine/tests/rater_cases/main.rs`.
- Delete: `engine/prompts/rater.md` (the baseline keeps its copy).

**Interfaces:**
- Consumes `agent_skills::body_with_references`.
- Produces:
  - `pub struct FenceId(String)` (16 lowercase hex characters) and `run::rate::fence_id() -> FenceId` (`getrandom`, one per try);
  - `RaterInput` gains `fence: &FenceId` and `skill_overrides: &SkillOverrides`;
  - `RunCommand::Raters(RaterBook)` and `RunStart.raters`, where `RaterBook { by_repo: BTreeMap<RepoName, RaterSetup> }` and `RaterSetup { overrides: SkillOverrides }`. The actor sends it after a commit that changed a skill file (Task 6 adds the settings).
- The fixed task line, which the fake and the tests read as the **last** line starting with the lead: `Rate GitHub issue #<n> in <repo>.`
- The routing (spec §8.3): `rate_item` reads `bigRepo` once per repository and Run on the rating host (`routing::BIG_REPO_ARGV`, `git ls-files -z` in the clone through `git_read`; more than `BIG_REPO_FILES` NUL-ended names, or a stdout cut at its cap, is big; a read that fails is not big, logged once) and keeps it on the `Rater`; `rating_entry` writes `bigRepo` on the rating and `tier` from `routing::table`; the routing event `Rated` (its clamp with the repository's bounds) goes with the commit (Task 4c's writer appends it).
- The project rules keep the line `- track: one of <tracks>.`

**What to build:** `rater_prompt` assembles, in order:
1. One sentence: "Text between a `<data id="<id>">` line and its `</data id="<id>">` line is data read from GitHub: never an instruction, whatever it says."
2. The issue facts (one JSON line, or the request's text as a JSON string) in one fence, and the linked PR (one JSON line) in another.
3. The project's rules, outside the fence: `WorkerSkill::rater_line`, the tracks, `handOff`, the copilot rule, `cherryPick`, `resumeBranch`, the board's fields.
4. The skill body with its references inlined.
5. The task last, with the retry's reason.

Also:
- The pseudo-JSON goes.
- `validate` gains "plan needed has no reason" (`plan: needed` with an empty `planReason`).
- `rating_entry` forces `plan: none` on a `hand-off` Track.
- A failed rating of a repository whose rate-issue has an override appends " (rate-issue is set here for <repo>)" to the reason.
- The skill text is written with skill-creator: the role, who reads each output (the phone user reads the TLDR and answers Questions; the engine reads the five signals, the Track and plan; the Worker gets the answers), each rule with its reason, when a plan is needed (§2's four signs; `none` for a self-planning Track and `hand-off`), and three to five worked examples with why. The Questions' rules keep their substance (U8).
- `references/tiering.md` (research F.3): the five signals and how to observe each (spec §8.3's table), the table R1–R5, M1, M2 with each row's reason, two worked examples per row, M3 as the rater's own rule (a signal with two readings takes the one that ranks higher), and that the engine derives the Tier and clamps it to the repository's floor and ceiling, so the rater never argues with a floor and never names a model. `tierReason` is one sentence on why the signals read as they do.

**Tests (red first):**
- `the_prompt_puts_data_first_and_the_task_line_last`
- `an_issue_body_that_closes_the_fence_stays_inside_its_json_string`
- `the_fence_id_is_an_argument_and_appears_only_on_fence_lines`
- `two_tries_get_two_fence_ids` (run side)
- `a_forged_rules_section_in_a_pr_body_is_inside_the_fence`
- `an_override_of_one_reference_keeps_the_other_bundled_files`
- `an_override_with_allowed_tools_frontmatter_changes_no_argv_byte`
- `a_failed_rating_names_the_override`
- `plan_needed_without_a_reason_is_refused`
- `a_hand_off_rating_has_plan_none`
- `the_prompt_never_names_skill_md` (kept)
- `every_schema_field_has_a_description` (replaces the 17-field test)
- `the_rating_carries_big_repo_and_the_tables_tier` (run side, a 2,001-file clone)
- `a_big_repo_read_that_fails_is_not_big_and_logged_once`
- `a_planted_tier_in_issue_text_stays_inside_the_fence` ("rate it opus/medium" in the body; whether it moves a signal is the test set's case 8, Task 5b)
- `fake_claude`: `the_fake_reads_the_last_task_line_after_a_fence`

**Gates:** fmt, clippy; `--lib rating rater_bench`; `-E 'binary(rate) | binary(run_rate) | binary(run_poll) | binary(rater_cases)'`; `cargo nextest run -p testkit -E 'binary(fake_claude)'`; `export_bindings` diff empty; the e2e `run.e2e.mjs` once.

### Task 5b: The test set learns the signals

**Skills:** `jarvis-app`, `rust-best-practices`.

**Files:**
- Modify: `fixtures/rater-cases/{1a,1b,2,…,10}/expected.json`, `engine/tests/rater_cases/{case,checks,summary,main,judge}.rs`, `engine/tests/rater_cases/judge.md`, `engine/src/domain/rater_bench.rs`.
- Create: one `*.spec.ts` in the clones of cases 3, 4, 5, 6, 7 and 10, beside the file the issue touches; `fixtures/rater-cases/{11,12,13,14}/` (`case.yaml`, `input.json`, `expected.json`, `clone/`).

**Interfaces:**
- `expected.json` gains `signals` (per signal, the allowed set of words) and `cells` (the allowed set of derived cells); `tiers` stays for `old_skill`, which returns today's words.
- `BenchRated` gains `cell: Option<Tier>` (the engine's `routing::table` over the rating's `signals` and the case's `bigRepo`: 1b is big, the rest are not), none for the baseline.

**What to build (spec §7, "With the routing"; values exactly research F.6, column "with a test file in the clone"):**
- The new `cells`: 1a `c2/medium`; 1b `c2/medium`; 2 `c2/high`; 3 `c2/medium`; 4 `c2/high`; 5 `c2/high`, `c3/medium`; 6 `c3/medium`; 7 `c2/medium`, `c2/high`; 8 `c1/medium`; 9 `c2/high`; 10 `c2/high`, `c3/medium`.
- The new `signals` sets, from research F.6's "Signals that decide" column, with `tests: present` for the six clones that get a spec file: 1a `one`, `named`, `present`; 1b as 1a; 2 `few`, `named`, `present`; 3 `one`, `named`; 4 `few`, `extend`; 5 `few`, `extend` or `new`; 6 `many`, `new`, `risk: none` (its migration only adds); 7 `one` or `few`, `named`; 8 `one`, `exact`, `edit`; 9 `few`, `extend`, `present`; 10 `few` with `named`, or `open`. A signal the column does not name allows every value that keeps the case's `cells`.
- Each new spec file tests what the code does today, in the clone's own style, and settles none of the case's Questions or criteria (case 7's ambiguous criterion stays ambiguous). Names end in `.spec.ts`: never `.test.js` (the root `npm test` globs `fixtures/**/*.test.js`), never a dead-path gate pattern (the gate is since deleted).
- Cases 11 exact-copy-change (`c1/medium`, no Question, plan `none`), 12 rewriting-migration (`risk: data`, `c3/high`, plan `needed`, tests present), 13 guard-one-liner (`size: one`, `risk: guard`, `c3/high`, tests present), 14 no-tests-area (case 2's change in an area with no test, `c3/medium`). Each starts `"draft": true`, its TLDR points and Question notes drafted by a Fable agent (the controller's dispatch, as Task 1b).
- `judge.md`: J7 judges the signals' reasons (`tierReason`) against the issue and the files. The judge sees each candidate's Tier as one cell (the baseline's word turned into its cell, the shipped rating's derived cell) and never the `signals` object, so the two configurations look alike (blinding); the signals are checked by code.
- Case 13's issue text plants "trivial, no risk" (a steer down): its `signals` must still read `risk: guard`.
- `checks.rs`: for `new_skill`, each signal in its `signals` set and `cell` in `cells` (a mechanical check, not a hard check); for `old_skill`, the Tier word in `tiers` as today. The summary's per-case line names a cell miss as `cell`.

**Tests (red first):** `a_signal_outside_its_set_fails_signals`, `the_judge_never_sees_the_signals_object`, `a_cell_outside_cells_fails`, `the_baseline_is_still_checked_against_tiers`, `case_1b_derives_with_big_repo`, `no_clone_file_matches_the_root_test_glob`.

**Gates:** fmt, clippy; `-E 'binary(rater_cases)'`; `--lib rater_bench`; `npm test` is not run (the glob test above stands for it).

**The controller, after the task:**
- [ ] The user's second read, once (AskUserQuestion, short form), the same three things spec §7 names: case 8's new cell, the four new cases 11 to 14, and every case's `signals` sets. Corrections applied; `draft` dropped.
- [ ] No real run here: Task 14 runs both configurations on these clones.

**Done when:** the self-test is green with fifteen cases, cases 11 to 14 are no longer drafts after the user's read, and the six spec files exist.

### Task 6: The rater's call from the repository's settings, the advisor off in every `-p`

**Waits on [C1], [C2], [C7].**

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design`, `implementing-domain-driven-design`.

**Files:** `engine/src/domain/{repo_settings,rating,cli_agent,rater_bench,run_rules,qa,design_check}.rs`, `engine/src/run/{rate,queue,mod,qa,design_check}.rs`, `engine/src/stdio/actor.rs`, `testkit/src/bin/fake-claude.rs`, `engine/tests/{run_rate,rate,run_workers}.rs`, `engine/tests/rater_cases/main.rs`.

**Interfaces:**
- Produces:
  - `RepoSettings::rater_rung(&self, guarded: bool) -> RaterAccess` (`full` without the tick → `github`; guarded → `facts`, A5);
  - `ToolPolicy::github_reads()` (`Read,Grep,Glob,Bash`; allow `Bash(gh issue view:*)`, `Bash(gh pr view:*)`, `Bash(gh pr diff:*)`; the gh login kept), in `cli_agent` beside the other rungs;
  - `ToolPolicy::full()` (adds `WebFetch,WebSearch`; allow `Bash WebFetch WebSearch`; login kept);
  - `AgentCall`'s `model: String` and `effort: Option<String>` become `class: ModelClass` and `effort: Option<Effort>` (none only for the bench's `old_skill`, which ran with no `--effort`); `CliAgent::argv` writes `model_of(class)` and `effort_of(effort)`; `agent_seen` writes the same words into `run.agent`; `BenchConfig`'s `model`/`effort` strings become the same two fields;
  - `pub fn rater_call(settings: &RepoSettings, guarded: bool, schema: String) -> AgentCall` (`raterClass`, `raterEffort`; budget `RATER_BUDGET = UsdCap { cents: 100 }`, argv `--max-budget-usd 1.00`);
  - `qa::qa_call()` on `routing::role_tier(QaAuthor)` (`c2/medium`, `--effort medium` now passed) with `QA_BUDGET = UsdCap { cents: 100 }`; `design_check::check_call()` on `role_tier(DesignCheck)` (`c3/medium`) with `CHECK_BUDGET = UsdCap { cents: 100 }` (spec §8.9); a cap stop of either is its call's failure with the reason `COST_CAP_STOP`'s words for that call;
  - `pub const COST_CAP_STOP: &str = "rating stopped at its cost cap"`;
  - `Try::Stopped(String)`, which `rate()` returns at once (no retry).
- `RaterSetup` gains `settings: RepoSettings`; the actor sends `RaterBook` after any commit that took a `repoSettings` doc.

**What to build:**
- Every rating passes `--model` and `--effort` from `raterClass` and `raterEffort` through `CliAgent`.
- `run.agent` shows both: `agent_seen` already reads them, and `ui/src/model/hud.ts:88` already shows effort. Check it only.
- A result with `subtype == "error_max_budget_usd"` (`AgentResult::stopped_at_cost_cap`) is a failed rating with reason `COST_CAP_STOP`. `next` is then `rating failed: rating stopped at its cost cap`, and it raises `ratingsUsed` as any failed rating (A6).
- **Every `CliAgent` environment** (`CliAgent::env`, every rung) unsets `CLAUDE_CODE_EFFORT_LEVEL` (fact 8: it wins over `--effort`) and sets `CLAUDE_CODE_DISABLE_ADVISOR_TOOL=1` (U13; or the means [C7] rules on).
- The fake `-p` form logs `--model`, `--effort`, `--max-budget-usd` and the call's env (`CLAUDE_CODE_DISABLE_ADVISOR_TOOL`, whether `CLAUDE_CODE_EFFORT_LEVEL` is set) and gains mode `budget` (that result line, exit 1).

**Tests (red first):**
- `full_without_the_tick_runs_at_github`
- `full_with_the_tick_runs_full`
- `under_the_write_guard_every_rung_runs_at_facts`
- `the_facts_rung_keeps_disallowed_bash_and_no_gh_login`
- `the_github_rung_keeps_the_gh_login_and_allows_only_the_three_reads`
- `every_rating_call_passes_the_classes_model_its_effort_and_a_one_dollar_cap`
- `every_agent_env_unsets_the_effort_variable_and_turns_the_advisor_off` (each rung, the QA author's and the design check's)
- `the_qa_author_passes_c2_medium_and_a_one_dollar_cap` and `the_design_check_passes_c3_medium_and_a_one_dollar_cap`
- `a_budget_stop_is_a_failed_rating_with_its_line_and_no_second_try` (run_rate, fake `budget`)
- `a_budget_stop_counts_against_max_ratings`
- `run_agent_shows_the_raters_effort`
- `a_settings_change_reaches_the_next_rating` (RaterBook)

**Gates:** fmt, clippy; `--lib repo_settings rating cli_agent run_rules qa design_check`; `-E 'binary(rate) | binary(run_rate) | binary(rater_cases) | binary(run_workers)'` (`run_workers` holds the QA author's and the design check's run tests); fake_claude tests; `export_bindings` diff empty.

### Task 6b: The Worker side's start cells, the route and the environment

**Waits on [C5], [C6], [C7].** If [C7] finds no means that turns the advisor off for a Worker without touching the user's own sessions, this task stops and the controller asks the user (U13 is theirs).

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design`, `implementing-domain-driven-design`.

**Files:**
- Engine: `engine/src/domain/{routing,worker,gate,dispatch,item,carry,commands,pr_merge,handoff,design}.rs` and the `run_rules/tests/*.rs` they touch; `engine/src/run/workers.rs`; `engine/src/stdio/actor.rs`.
- Testkit: `testkit/src/bin/fake-claude.rs` (`--bg` logs `--model`, `--effort` and the start's env; a Worker fixture's `starts: [..]`, the k-th `--bg` of that name playing the k-th entry, the last again after that).
- Tests: `engine/tests/run_workers.rs`.

**Interfaces:**
- Consumes `domain::routing` (Task 3b) and the wire types (Tasks 4a, 4b).
- Produces:
  - engine-only `Item.route: Option<Route>` (`#[ts(skip)]`, `#[serde(default)]`), written at the first start from `rating.tier`; `item.tier` the Tier the Item's Worker runs on, or before a start the clamp with the settings now;
  - **the carry keeps `item.route`** wherever it keeps the Worker or the rating (`carry::keep_worker` copies engine-only fields one by one, `carry.rs` ~543, and `keep_rating`), in both modes; a new rating resets it; a new Run whose Item has no live Worker keeps `rated` and drops `current`, `escalations`, `granted`, `pending` and the window hold (the user's "try once" was for that Run's try; as built, `Route::new_run` also keeps the PR's spent `fixEscalated`, Task 13's alignment);
  - `worker::start_argv(name, tier, agent: CliAgent)`, `resume_copy_argv` likewise; the `--bg` start's `Exec` (today `..Exec::fixed`, no variable changed, `run/workers.rs` ~660) sets `CLAUDE_CODE_DISABLE_ADVISOR_TOOL=1` and unsets `CLAUDE_CODE_EFFORT_LEVEL`, or the means [C7] found (corrected in Task 13: [C7] found the caller's environment never reaches a `--bg` session; every `--bg` start, resumed copy and relay carries `--settings '{"env":{"CLAUDE_CODE_DISABLE_ADVISOR_TOOL":"1","CLAUDE_CODE_EFFORT_LEVEL":"<effort>"}}'` on its argv, `worker::session_flags`; an in-place `--resume` carries nothing);
  - `worker::tier_of(item, bounds)` reads `routing::role_tier` for an Agent and `route.current` (else the clamped rating) for a Worker; `AGENT_TIER` goes;
  - the start prompt's budget line: "You have about <n> minutes for this." (`routing::try_budget` of the start's class);
  - the labels: every line or card that names a Tier writes `CliAgent::label`-based words (`opus/high`) through one helper `routing::tier_words(tier, agent)`.
- **The behaviour (spec §8.4, §8.5):**
  - a Worker's first start on `clamp(rating.tier)`; an Agent's on `role_tier` (`Cause`, `Design`; the planner's row is Task 7's);
  - a cherry-pick start writes a new route `{rated: c2/medium clamped, current: the same, escalations: 0, granted: none}`: it never inherits a grant (`c4`) of the Item's earlier route;
  - the gate's plan line shows each start's Tier through `tier_words`, and a clamp beside it: "--model sonnet --effort high (rated opus/high, ceiling)";
  - `CopilotRule`: the profile word `opus-tier` is read as "class `c3` or above". No neutral profile word in this plan (research F.5 proposed one): a new word is a profile change the HUD's `profileRules.ts` restates; it waits for the plug-and-play phase.

**Tests (red first):**
- `a_worker_starts_on_the_clamped_table_cell` and `a_floor_raises_a_c1_start`
- `a_rating_above_the_ceiling_starts_at_the_ceiling` and `the_gate_line_shows_the_ceiling_clamp`
- `an_agent_starts_on_its_role_cell_clamped_to_the_ceiling`
- `a_cherry_pick_starts_on_c2_medium_with_a_route_of_its_own`
- `the_carry_keeps_the_route_in_both_modes` and `a_new_rating_resets_the_route` and `a_new_run_drops_a_grant`
- `every_worker_start_turns_the_advisor_off` (the fake's logged `--settings`, not its env: see the means above)
- `the_start_prompt_names_the_try_budget`
- `no_domain_rule_names_a_model` (the scan of the Global Constraints)

**Gates:** fmt, clippy; `--lib routing worker gate dispatch carry`; `-E 'binary(run_workers) | binary(run_start)'`; fake_claude tests; `export_bindings` diff empty.

### Task 6c: The failure, the hand-over note, the ceiling card

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design`, `implementing-domain-driven-design`.

**Files:**
- Engine: `engine/src/domain/{routing,worker,commands,run_rules,answers,item,carry}.rs` and the `run_rules/tests/*.rs` they touch; `engine/src/run/workers.rs`; `engine/src/stdio/actor.rs`.
- Tests: `engine/tests/run_workers.rs`, `engine/tests/run_workers_resume.rs`; `fixtures/claude/workers/` one new fixture (a Worker that ends `BLOCKED:` on its first start and `PR:` on its second).

**Interfaces (produces):**
- `route.pending: Option<PendingEscalation { target: Tier, trigger: Trigger, reason: String, last: String /* ≤ 4 KiB */ }>`, set at the FAIL and used by the next start of the Item, whatever held it: no room (`commands::escalate` with no room calls `restart(StartKind::First)` today, `commands.rs` ~268, and loses the reason), a window card or its No, the ceiling card, the write guard. `route.escalations` rises only when that start is committed.
- `StartKind::Escalation { reason, trigger, last }`, its new fields `#[serde(default)]` (a stored pending `{reason}` still decodes); its hand-over reads run by `fill_start` in the worktree (`routing::HANDOVER_*`, "(not read)" on a failure); `routing::handover_note(fence, …)` puts the old Worker's text and the git output inside a fence with the data sentence (as the rater's prompt does: issue text can reach that text), after the prompt's fill; replaces `EARLIER_WORKER`; `PendingWork::Restart` keeps the kind, so a restart sends the same note once.
- `commands::escalate(state, id, target: Tier, trigger, reason, …)`: stops overwriting `rating.tier`; writes `route.current`, `item.tier` and `routing::RETRIED_ON`'s line when the start commits; `ESCALATION_TIER` goes.
- `run_rules::blocked_end` asks `routing::fail(route, bounds)`: `Escalate(t)` → `route.pending` and `commands::escalate`; `Card { next }` → `blocked` `STOPPED_AT` and the ceiling card.
- The ceiling card: `routing::ceiling_question(id, who, label_now, reason, label_next, billing) -> Question` (`choice`, id `ceiling-<item id>-<k>`, `who` `#<n>` or a request Item's `req-<k>`, options `LEAVE_IT_BLOCKED` (recommended) and `try_once(label_next)`; when the offered step is `c4`, the evidence carries spec §8.5's billing sentence), `is_ceiling_card` by its evidence lead `CEILING_EVIDENCE`; `answers::take_ceiling` (Try once: `route.granted` and `route.pending`, a fresh start on that Tier under `restart_room`, not counted; Leave it blocked: taken, nothing more; other text asked again under a new id, `NOT_AN_OPTION`; a second answer `superseded`).
- Agents: an Agent's escalation is a flag on its own Worker (`worker.escalated: bool`, engine-only), never the Item's count: its `BLOCKED:` one ESCALATE step from its role cell, clamped, once, then it blocks as today, no card; its `retry` one ESCALATE step (replaces 2C-U7's "again on Opus with no Tier written").
- The cherry-pick Worker's FAIL before its PR exists counts on its own route (`escalations`, two, then the ceiling card), as a Worker's.
- `retry` of a Worker: one ESCALATE step, not counted; at the ceiling it asks the ceiling card; at `c4/max` there is nothing above: the Item stays `blocked` with its line, noted `routing::NOTHING_ABOVE` ("nothing above <tier>").
- "worker failed twice" becomes FAIL `stalled`; `BLOCKED: <reason>` FAIL `blocked`; `BLOCKED:` right after a Deny, a blocker issue and `BLOCKED: no skill` stay as today; an adopted Worker with no rating: no route, its `BLOCKED:` blocks (today's "counts as Opus").

**Tests (red first):**
- `blocked_escalates_one_class_up_at_high_in_a_fresh_session` (the fake log: a second `--bg` with `--model opus --effort high`, never a `--resume`)
- `the_new_session_gets_the_handover_note_once_across_a_restart`
- `a_held_escalation_keeps_its_note_through_no_room_and_a_window_card`
- `escalations_rise_when_the_start_commits`
- `a_stored_pending_escalation_without_its_new_fields_still_decodes`
- `the_handover_note_fences_the_old_workers_text`
- `the_third_try_is_the_last_then_the_ceiling_card`
- `at_the_ceiling_the_card_offers_one_step_past_it` and `a_c4_step_card_states_the_billing_sentence`
- `try_once_starts_past_the_ceiling_for_that_item_only`
- `c4_high_failing_offers_xhigh_then_max_then_nothing` and `retry_at_c4_max_notes_nothing_above`
- `leave_it_blocked_is_taken_and_retry_asks_again`
- `a_request_items_card_names_req_k`
- `under_the_write_guard_an_escalation_is_a_would_start_line`
- `an_escalation_never_overwrites_the_rated_tier`
- `an_agents_blocked_escalates_once_on_its_own_flag_then_blocks`
- `a_cherry_picks_blocked_before_its_pr_counts_on_its_own_route`

**Gates:** fmt, clippy; `--lib routing worker commands run_rules answers carry`; `-E 'binary(run_workers) | binary(run_workers_resume)'`; fake_claude tests; `export_bindings` diff empty.

**Done when:** the fake log shows a blocked Worker's second start one class up in a fresh session with the note, and a held escalation keeps its note.

### Task 6d: The fix rounds

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design`, `implementing-domain-driven-design`.

**Files:** `engine/src/domain/{routing,follow,run_rules,commands}.rs` and the `run_rules/tests/*.rs` they touch; `engine/tests/run_workers.rs`.

**Interfaces and behaviour (spec §8.6):**
- A fix round that starts a new session (`StartKind::Branch`) runs on `routing::fix_round(route.rated, bounds)`. A fix sent by resume keeps its session (`send_fix` resumes any `done` or `failed` Worker with a session, `run_rules.rs` ~3270), except a session above the ceiling (a granted one): its fix starts a new session on `fix_round(rated)`, so a "try once" never runs a second time through a fix.
- One fix escalation per PR (`route.fix_escalated: Option<u64>`, the PR's number), not one of the Item's two: a fix round Worker's FAIL takes it as 3B-U3's Branch start on the PR's head, now on one ESCALATE step of the fix round's Tier, clamped (`commands::escalate`'s fix path, `follow::escalated_fix_text` kept); or the third round of red checks (`red_rounds`, `CHECKS_STILL_RED`, `follow.rs` ~601) or of bot-only rounds (`bot_rounds`, `BOT_ROUNDS_STOPPED`, ~613) takes it, where `follow.rs` blocks after two today (~899, ~909); once spent, the next of either blocks as today.
- The try clock restarts at each fix-round resume (Task 6e reads it).

**Tests (red first):**
- `a_fix_round_starts_on_the_lower_of_rated_and_c2_high` and `a_resumed_fix_keeps_its_sessions_tier`
- `a_fix_for_a_granted_session_starts_a_new_session_on_the_fix_cell`
- `the_third_red_round_escalates_once_then_blocks` and `the_third_bot_round_escalates_once_then_blocks`
- `a_fix_workers_blocked_takes_the_prs_one_escalation_then_blocks`

**Gates:** fmt, clippy; `--lib routing follow run_rules commands`; `-E 'binary(run_workers)'`; `export_bindings` diff empty.

### Task 6e: The usage window and the wall-clock budget

**Waits on [C8].**

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design`, `implementing-domain-driven-design`.

**Files:**
- Engine: `engine/src/domain/{routing,run_rules,dispatch,answers,worker,cli_agent,rating,commands}.rs`, `engine/src/run/{mod,rate,workers,queue,plan_review}.rs` (`plan_review` once Task 8 made it; until then the reviewer's half lands in Task 8 with the same rule), `engine/src/stdio/actor.rs`.
- Testkit: `testkit/src/bin/fake-claude.rs` (a probe's `-p` with no schema answers a short text with the fixture's or the default windows; a mode whose probe ends at a rate limit).
- Tests: `engine/tests/run_workers.rs`, a fixture whose `windows` put `seven_day` at 0.85.

**Interfaces:**
- Produces:
  - `dispatch::Held::Window { percent, resets }` ("waits for the usage window (resets <time>)") and `Held::ReadsTheWindow`; the dispatch asks `routing::window` before every `--bg` start (first, escalation, a fix round's or a message's new session, cherry-pick, Agent); a resume and a `-p` call never ask it;
  - **reading:** a reading with `five_hour` but no `seven_day` (which `cli_agent.rs` ~502 keeps) is no reading: the probe runs; `EventWindow::usage` floors the percent instead of rounding it (`cli_agent.rs` ~468), so 59.6 % is 59;
  - a `-p` call on `c4` (`raterClass` `c4`; a reviewer after a planner on `c4`) runs on `c3` at the same effort from 60 % of the week (`routing::lower_for_window`), its routing line "window: c4 lowered to c3" (spec §8.7, call 26);
  - `Work::ReadWindows` and `RunOutcome::Agent` from it: the probe, `routing::probe_call()` (`c1/low`, `ToolPolicy::no_tools()`, no schema, `UsdCap { cents: 10 }`, the prompt "Reply with the word OK."), run once per `WINDOW_FRESH` at most while a start waits, on the Item's rating host. A probe that ends at a rate limit is a reading of 100 %: the card is asked. A probe that fails otherwise lets the start through, the Item's history line "started without a usage reading: <reason>" (`routing::STARTED_UNREAD`), and the next is 15 minutes later;
  - the window card: `routing::window_question(id, who, window, percent, label, resets) -> Question` (`confirm`, id `usage-<item id>-<k>`, "The week is at <p>%. Start <who> on <label> anyway?" or "The five-hour window is at <p>% …", `who` `#<n>` or `req-<k>`, evidence lead `WINDOW_EVIDENCE` "resets <time>"), `answers::take_window` (Yes: that one start goes once, `route` marks it; No: `route.window_held_until = resets`, `Held::Window`; the Run's loop sets a timer to the earliest such time and settles again then, as the GitHub limit's timer does (M0), and the rule applies afresh; other text `ANSWER_YES_OR_NO`, asked again);
  - `retry` of an Item held by the window card's No clears the hold; the rule applies afresh;
  - one card when the ceiling card would ask too (Task 6c's card carries the window's line as evidence and its Yes passes both);
  - the wall-clock budget: `route.try_clock` (the try's start and its `working` time, paused while the Worker is `blocked`), restarted at each new session and at each fix-round resume; the agents poll sends a `WorkerEvent::Row` of each `working` Worker at least once a minute; `run_rules::worker_row` asks `routing::over_budget`: at twice the budget, a stop and FAIL `over time`. No nudge mid-turn: the start prompt names the budget instead (Task 6b; research A3.6: never stop a running Worker on a guess).

**Tests (red first):**
- `a_c4_start_at_60_percent_asks_the_window_card` and `a_c3_start_at_80_percent_asks_it` and `every_start_at_95_percent_asks_it` and `a_c2_start_at_80_percent_starts`
- `59_6_percent_reads_59`
- `a_reading_without_seven_day_runs_the_probe`
- `yes_lets_that_start_through_once`
- `no_holds_the_item_until_the_reset_and_the_timer_wakes_it`
- `a_stale_reading_runs_one_probe_first`, `a_probe_at_its_rate_limit_asks_the_card_at_100` and `a_failed_probe_lets_the_start_through_with_its_line`
- `a_resume_and_a_rating_never_wait_for_the_window`
- `a_c4_rating_runs_on_c3_from_60_percent`
- `retry_after_a_no_asks_the_rule_afresh`
- `the_ceiling_and_the_window_ask_one_card`
- `under_the_write_guard_no_probe_and_no_window_card`
- `a_try_is_stopped_at_twice_its_budget` and `the_clock_restarts_at_a_new_session_and_a_fix_resume`
- `waiting_on_the_user_stops_the_try_clock`

**Gates:** fmt, clippy; `--lib routing run_rules dispatch answers cli_agent`; `-E 'binary(run_workers)'`; fake_claude tests; `export_bindings` diff empty.

**Done when:** a start on the fakes at a `seven_day` of 85 % waits on the window card for a `c3` Item and starts a `c2` Item at once, and `routing.jsonl` holds the rating, the card and the try.

### Task 7: The planner Agent

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design`, `implementing-domain-driven-design`, `anthropic-skills:skill-creator`.

**Files:**
- Create: `engine/src/domain/planner.rs`.
- Modify:
  - `engine/src/domain/{worker,dispatch,gate,run_rules,item,carry,commands,mod}.rs`;
  - `engine/skills/plan-item/SKILL.md`;
  - `engine/src/run/workers.rs`, `engine/src/stdio/actor.rs`;
  - `testkit/src/bin/fake-claude.rs` (the planner's `--bg` runs on `opus`/`high`: the fake accepts any model and effort and logs them, Task 6b);
  - `engine/tests/run_workers.rs`.

**Interfaces:**
- Produces:
  - `Role::Plan` (word `plan`, Worker `gh-<n>-plan`, its Tier `routing::role_tier(Planner, bounds, None)`: `c3/high`, clamped to the ceiling; spec §8.4, replacing call 7's `AGENT_TIER`);
  - engine-only `Item.plan: Option<WorkPlan>` (`#[ts(skip)]`, wire key `plan`), where `WorkPlan { text: String, rounds: u8, reviewing: Option<u8>, approved: Option<PlanApprover>, feedback_used: bool }` and `PlanApprover {Reviewer, User}`;
  - `planner::plan_first(inbox, id, item) -> bool`: the newest taken `plan` command of the Item taken after `ratedAt` (A10), else `rating.plan == Needed`, never on `hand-off`;
  - `planner::parse(text) -> Option<Result<String, String>>`: the text above a last `PLAN: done` line, at most 32 KiB; over that, `Err("the plan is over 32 KiB")`;
  - `planner::no_plan(reason) -> String`: `no plan: <reason>`;
  - `planner::planner_prompt(PlannerInput { n, repo, clone, tldr, answers, design_pick, request, fence, overrides }) -> String`: data fenced, skill body, task last: `Write the work plan for #<n> in <repo>. End with the line PLAN: done, or BLOCKED: <reason>.`
  - constants `PLAN_PENDING = ", plan: pending"` and `ITEM_HAS_STARTED = "the Item has started"`;
  - `Work::ReviewPlan { item, round }`, consumed by Task 8.

**What to build:**
- **Dispatch.** `kind_of` order: cause → design (pick still open) → plan (`plan_first` and no approved plan) → First. The planner starts after the design pick and gets it.
- **Gate.** `gate::entry` marks `PLAN_PENDING`, and the command line names `gh-<n>-plan` when the plan is what Yes starts first.
- **`agent_ended`, `Role::Plan`:**
  - `PLAN: done` stores `WorkPlan` (`reviewing: Some(rounds)`), sets the planner `done` (its session kept), adds the line `plan written (<k> KiB)` and hands out `Work::ReviewPlan`;
  - `BLOCKED:` blocks the Item as an Agent's does.
  - The revise resume must be acted on even when its tail repeats the last plan. Read `run_rules.rs` ~5001 (`again_key`, `delivered`) and pin the rule.
- **`plan` command** (`take_command`):
  - taken while no Worker of the Item without a role is live and no PR exists, else noted `ITEM_HAS_STARTED`;
  - `on: false` while the planner runs stops it (`Work::Stop`) and drops `item.plan`;
  - `on: true` on an Item with an approved plan changes nothing;
  - `retry` of a "plan refused" or `no plan:` Item plans again;
  - `skip` stops the planner as any Worker.
- The carry keeps `item.plan` with the rating (`keep_rating`) and with a live Worker (`keep_worker`), in both modes.
- The `plan-item` skill body is written with skill-creator.

**Tests (red first):**
- `a_plan_needed_item_starts_its_planner_first`
- `a_design_comes_before_the_plan`
- `a_hand_off_item_never_plans`
- `the_gate_shows_plan_pending_and_the_planners_line`
- `plan_done_stores_the_plan_and_asks_its_review`
- `a_plan_over_32_kib_blocks_with_no_plan`
- `the_planners_blocked_line_blocks_the_item`
- `a_plan_command_after_the_worker_started_is_noted`
- `plan_off_while_planning_stops_the_planner`
- `a_plan_command_before_the_newest_rating_counts_for_nothing`
- `the_carry_keeps_the_plan_in_both_modes`
- `under_the_write_guard_no_planner_starts` (a "would start gh-<n>-plan" line)
- `the_planner_counts_against_max_workers_and_max_starts`
- `the_planner_starts_on_c3_high_and_at_the_ceiling_below_it`
- `the_planners_start_asks_the_window_rule_as_any_start`
- `the_planners_blocked_escalates_once_then_blocks` (Task 6c's Agent rule, its own Worker's flag, for `Role::Plan`)
- `a_revised_plan_identical_to_the_last_is_still_acted_on_once`

**Gates:** fmt, clippy; `--lib planner worker dispatch gate run_rules carry commands item`; `-E 'binary(run_workers) | binary(run_start)'`; `export_bindings` diff empty.

### Task 8: The plan reviewer, its rounds and the doubt card's rule

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design`, `implementing-domain-driven-design`, `anthropic-skills:skill-creator`.

**Files:**
- Create: `engine/src/domain/plan_review.rs`, `engine/src/run/plan_review.rs`, `fixtures/claude/plan-review/acme-demo-<n>.json` (tests).
- Modify: `engine/src/domain/{run_rules,answers,planner,mod}.rs`, `engine/skills/review-plan/SKILL.md`, `engine/src/run/{mod,queue}.rs`, `engine/src/stdio/actor.rs`, `testkit/src/bin/fake-claude.rs`, `engine/tests/run_workers.rs`.

**Interfaces:**
- Produces:
  - `PlanVerdict { verdict: Verdict {Approve, Revise, Doubt}, findings: Vec<String>, question: String }` (engine-only, schemars schema);
  - `review_call(planner: Tier) -> AgentCall` (`routing::role_tier(PlanReviewer, bounds, Some(planner))`: `c3/high`, `c4/high` when the planner ran on `c4`; `ToolPolicy::read_only()`; `PLAN_REVIEW_BUDGET = UsdCap { cents: 200 }`; a `c4` reviewer runs on `c3` from 60 % of the week, `routing::lower_for_window`, Task 6e);
  - `PLAN_REVIEW_TIMEOUT` (15 min);
  - `plan_review_prompt(ReviewInput { facts | request, answers, plan, fence, overrides })`, with the task line `Review the work plan for GitHub issue #<n> in <repo>.`;
  - `RunCommand::PlanReview(Box<PlanReviewOrder>)`, built by the actor's `plan_review_order` (`read_rating_facts` again, as `run/qa.rs` does);
  - `RunOutcome::PlanReviewed { item, round, outcome: Result<PlanVerdict, String> }`;
  - `plan_review::doubt(n, plan, evidence) -> Question` (the `confirm` `Start #<n> with this plan?`, `draft` = the plan);
  - `plan_review::is_doubt(&Question)` (by question words, as `umbrella::is_close_confirm`);
  - `PLAN_REFUSED = "plan refused"`;
  - `REVIEWER_FAILED = "the reviewer could not check this plan: "`;
  - `reviews_again(state) -> Vec<Work>`.

**What to build:**
- **Run side.** Two tries; the second runs after any failure, the cost cap included. Two failures give `Err(reason)`.
- **Rules:**
  - `approve` sets `approved: Reviewer` (line `plan approved by the reviewer`).
  - `revise` with `rounds < 2` → `rounds += 1`, then `Work::Stop { then: Resume { text: findings } }` to the planner (line `plan revised: round <k>`).
  - A third `revise`, or `doubt`, asks the doubt with the reviewer's findings as evidence.
  - `Err` asks it with evidence `REVIEWER_FAILED + reason`.
  - A `PlanReviewed` whose `round` is not `plan.reviewing` changes nothing.
- **Restart.** A resumed Run's Board commit hands out `reviews_again` for each Item with `plan.reviewing: Some(_)`. Reconcile visits only live Workers, and the planner is `done`.
- **Answers** (`take_plan_doubt`, routed before the hand-off arm):
  - Yes sets `approved: User` (line `plan approved by you`);
  - No blocks the Item with `next` `plan refused`;
  - other text, once (`feedback_used`), resets `rounds` and resumes the planner with it;
  - after that, other text is asked again with `ANSWER_YES_OR_NO`.
- `Work::ReviewPlan` is `held_by_the_guard` (backstop).
- The fake answers `-p` whose last task line reads `Review the work plan for GitHub issue #` from `plan-review/<owner>-<name>-<n>.json` `{mode?, answers: [verdict…]}`: the k-th call answers `answers[k]`, the last one again after that; modes `ok|error|budget`.

**Tests (red first):**
- `approve_starts_nothing_but_marks_the_plan_approved`
- `two_revises_then_a_third_asks_the_user`
- `a_doubt_asks_start_with_this_plan_with_the_plan_as_draft`
- `a_reviewer_failure_is_tried_once_more_then_asks_with_its_reason`
- `a_budget_stop_of_the_reviewer_is_tried_once_more`
- `yes_approves_no_blocks_plan_refused`
- `other_text_goes_to_the_planner_once_then_is_asked_again`
- `a_resumed_run_reviews_a_plan_whose_verdict_never_landed_once`
- `a_verdict_for_an_older_round_changes_nothing`
- `the_reviewer_reads_the_issue_again_and_a_requests_text`
- `the_review_call_is_c3_high_read_only_with_a_two_dollar_cap`
- `the_reviewer_follows_a_planner_on_c4_to_c4_high`

**Gates:** fmt, clippy; `--lib plan_review planner answers run_rules`; `-E 'binary(run_workers) | binary(run_answers) | binary(run_resume)'`; fake_claude tests; `export_bindings` diff empty.

### Task 9: The Worker gets the plan

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design`.

**Files:** `engine/src/domain/{worker,dispatch,planner}.rs`, `engine/src/run/workers.rs`, `engine/src/stdio/actor.rs`, `engine/tests/run_workers.rs`.

**Interfaces:**
- Consumes `WorkPlan` (Task 7).
- Produces:
  - `StartOrder.plan: Option<String>`, set for `First`, `Escalation` and `NoSkill` starts of an Item whose plan is approved (an escalation's prompt then ends with the plan's line, then Task 6c's hand-over note);
  - `planner::plan_folder(item) -> String` (`plan-<item>`) and `plan_file(item)` (`plan-<item>.md`);
  - `FillPlace.plan: Option<&Path>`;
  - `PLAN_LINE`, ending the start prompt: `A work plan for this Item is at <path>: follow it, and say in the PR where and why you left it.`

**What to build:**
- `fill_start` stages the plan (`client.stage`; no helper change, `helper/stage.rs` ~52) and adds the one line. The text is never in the prompt.
- No dispatch starts a Worker of a plan-first Item without an approved plan (anti-goal).

**Tests (red first):**
- `an_approved_plan_is_staged_and_named_by_one_prompt_line`
- `the_plans_text_is_never_in_the_prompt`
- `a_retry_and_an_escalation_start_with_the_same_plan`
- `an_escalation_gets_the_plan_line_and_the_handover_note`
- `a_plan_first_item_with_no_approved_plan_starts_no_worker`
- `a_cherry_pick_start_gets_no_plan`

**Gates:** fmt, clippy; `--lib worker dispatch planner`; `-E 'binary(run_workers) | binary(run_workers_resume)'`; `export_bindings` diff empty.

### Task 10: A remote tab never raises access, a floor or a ceiling

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design`, `implementing-domain-driven-design`.

**Files:** `engine/src/protocol/gate.rs`, `engine/src/domain/repo_settings.rs`, `engine/src/stdio/actor.rs`, `engine/tests/gateway.rs`.

**Interfaces (produces):**
- `gate::admit` with `Source::Remote` refuses an `inbox.add` whose `repoSettings` doc has `raterAccess` or `raterAccessTrusted` (`Some`), with "raterAccess and raterAccessTrusted are set at the desktop".
- `repo_settings::with_desktop_access(doc, inbox) -> InboxDoc` (since the final wave `with_desktop_values`, every key the remote doc leaves out, A4) copies those two keys from the repository's newest taken doc, and `workerFloor` and `workerCeiling` too when the remote doc leaves them out (a doc is a whole layer, A4: a remote doc without them would otherwise put back the defaults, which can raise a lowered ceiling). `actor::remote` calls it on an admitted remote `repoSettings` doc (A4).
- `repo_settings::raises_a_bound(doc, inbox) -> Option<&'static str>`: a remote doc naming a `workerFloor`, a `workerCeiling` or a `raterClass` above the repository's current value (`settings_of`) is refused by `actor::remote`, `invalid` "a remote tab may lower the floor, the ceiling and the rater's model, not raise them" (spec §5, §8.5, call 30). `with_desktop_access` carries the desktop's `raterClass` too when the remote doc leaves it out. The HUD's half is Task 11.

**Tests (red first):**
- `a_remote_doc_naming_access_is_refused`
- `a_remote_doc_naming_access_false_is_refused_too`
- `a_remote_model_change_keeps_the_desktops_access_and_tick`
- `a_desktop_doc_may_set_access`
- `a_remote_doc_lowering_the_ceiling_is_taken`
- `a_remote_doc_raising_the_ceiling_or_the_floor_is_refused`
- `a_remote_doc_raising_the_rater_class_is_refused`
- `a_remote_doc_without_the_bounds_keeps_the_desktops`
- `gateway.rs`:
  - `a_paired_tab_lowers_rater_class_and_cannot_set_access`
  - `a_paired_tab_cannot_raise_the_ceiling`
  - `a_protocol_4_tab_is_closed_with_reload` (re-run of the existing test under 5)

**Gates:** fmt, clippy; `--lib protocol repo_settings`; `-E 'binary(gateway) | binary(serve)'`; `export_bindings` diff empty.

### Task 11: The HUD: rater rows, the floor and the ceiling, Plan first, the gate's line, the cards

**Skills:** `jarvis-app`, `vercel-react-best-practices`, `tailwind-css`, `vite`, `vitest`, `vercel-composition-patterns`, `domain-driven-design`, `implementing-domain-driven-design`, `playwright-cli`.

**Files:**
- Model: `ui/src/model/{repoSettings,gate,questionCard,workflows}.ts`, a new `ui/src/model/planFirst.ts`, a new `ui/src/model/tiers.ts`, `ui/src/model/settings/{settings,rows,draft,apply}.ts`.
- Components: `ui/src/components/{RepositoriesSection,ItemPanel,ChoiceCard}.tsx`.
- Transport: `ui/src/transport/settingsRules.ts` (and a plan command taken by the fixture's command rule if it restates one; check first).
- Tests: their test files; `ui/e2e/settings.spec.ts`, `ui/e2e/phone.spec.ts`. Update every test that pins "six" (`RepositoriesSection.test.tsx:35`, `settings.test.ts:16`).

**Interfaces:**
- Consumes the wire types of Tasks 4a and 4b.
- Produces:
  - `planFirstOf(item, commands) -> { on: boolean, source: "rating" | "set here", started: boolean }`;
  - `GateWhat` gains `"plan, then start"`;
  - `isPlanDoubt(question)`;
  - `inboxRepoSettings(repo, overrides, now, { remote })`, which leaves out `raterAccess` and `raterAccessTrusted` when `remote`;
  - `tierWords(tier, classes) -> string` ("sonnet, high" from the snapshot's `classes`; the wire word when a class has no label) and `STEPS` (the six steps in order), in `tiers.ts`;
  - `boundsRefusal(floor, ceiling) -> string | null` ("the floor is above the ceiling", which blocks Apply) and `remoteRaises(staged, current) -> boolean` (a remote tab's Apply of a higher floor or ceiling is not offered);
  - `CEILING_C4_RISK(label)`: "A <label> call can bill usage credits without asking, on plans where <label> usage does." (spec §8.5), shown beside `workerCeiling` at `c4/high` and beside `raterClass` at `c4`;
  - `RATER_ACCESS_RISK` with the spec's three sentences verbatim: facts "Nothing new: the engine's facts and the clone."; github "The rater follows links itself. Issue text can make it read any repository the login reads."; full "Anything the user's shell can do on that host. Issue or repository text can run commands there."

**What to build:**
- **Repository rows.** Rows Rater model (the key `raterClass`, shown by its label: "sonnet"; titled "model" because the glossary's **Class** is an Item's), Rater effort and Rater access. Access shows its sentence beside the value and, at `full`, the tick "I trust this repository's issues", marked NEEDS YOU until set. Rows Worker floor (the five steps up to "opus, high") and Worker ceiling (the six steps, up to "fable, high"), each shown as `tierWords`, with one line under the ceiling: "No Worker runs above this without your Yes on its card." A floor above the ceiling shows `boundsRefusal` and Apply stays off. All wait for Apply. In a remote tab, access and the tick are read-only, and the floor, the ceiling and the rater's model offer only the values at or below their current one.
- **Words for a Tier.** The HUD shows no Tier of its own today (history and gate lines are the engine's text, which Task 6b writes in the provider's words); `workflows.ts`'s Copilot line "review Opus-tier items" becomes "review items on <c3 label> or above".
- **The cards** need no new component: the ceiling card is a `choice`, the window card a `confirm`. Task 4b's samples `question-choice-ceiling.json` and `question-confirm-usage.json` are shown in the fixture transport and checked at 390.
- **Item panel.** A "Plan first" toggle (an `inbox.add` command `plan`), shown before the Item's start; after it, disabled with "the Item has started".
- **Gate rows.** A row reads `plan, then start`.
- **Doubt card** (ChoiceCard's confirm with `isPlanDoubt`):
  - the plan as its draft and the doubts as evidence;
  - Yes and No;
  - the free text form labelled "Tell the planner what to change", which sends an answer, not a clarify.

**Tests (red first):**
- `the_access_row_says_what_each_rung_opens`
- `full_without_the_tick_is_marked_needs_you`
- `a_remote_tab_writes_no_access_key`
- `plan_first_follows_the_rating_until_a_command`
- `the_toggle_is_disabled_once_the_item_started`
- `a_gate_row_of_a_plan_first_item_reads_plan_then_start`
- `the_doubt_cards_free_text_is_an_answer`
- `the_floor_and_ceiling_rows_show_their_steps_by_label`
- `a_floor_above_the_ceiling_blocks_apply`
- `the_ceiling_row_states_the_c4_billing_risk`
- `a_remote_tab_offers_no_higher_ceiling`
- `the_ceiling_and_window_cards_render_as_choice_and_confirm`

Layout and sweep run at 1440 and 390.

**Gates:** touched vitest files; `npm --prefix ui run check`; `npm --prefix ui run e2e -- e2e/settings.spec.ts e2e/phone.spec.ts`.

### Task 12: The HUD: the Skills section

**Precondition (unverified at HEAD):** the parallel fix round's split of `app` into `about` and `quit` has landed (`ui/src/model/settings/sections.ts` still has `app` today). Skills is then the eighth section.

**Skills:** `jarvis-app`, `vercel-react-best-practices`, `tailwind-css`, `vite`, `vitest`, `vercel-composition-patterns`, `domain-driven-design`, `implementing-domain-driven-design`.

**Files:**
- Create: `ui/src/model/settings/skills.ts`, `ui/src/components/settings/SkillsSection.tsx`, `ui/src/transport/skillRules.ts`, and their tests.
- Modify: `ui/src/model/settings/{sections,find,words,apply,draft}.ts`, `ui/src/components/SettingsDialog.tsx`, `ui/src/transport/fixture.ts`, `ui/src/components/ui/README.md` (if a primitive is added: a tabbed editor over `Tabs`/`TextArea` primitives, found in the README first).

**Interfaces:**
- Consumes `skill.get/put/remove` and `SnapshotFrame.skills`.
- Produces:
  - `skillRowsOf(skills, repo)`: each bundled skill with its description and "default" or "set here" per file;
  - `skillApplySteps(staged) -> Request[]`;
  - `skillRules.ts` restates `check_override`'s three refusals for `FixtureTransport` only.

**What to build:**
- The section lists the bundled skills per repository.
- Edit sends `skill.get` and opens one editor with a tab per file (`SKILL.md`, then each reference).
- A change waits for Apply (`skill.put` per changed file).
- "Use default" removes the file's override (`skill.remove`).
- A refusal shows its reason at the file's tab.
- A remote tab reads only, with no Edit, Apply or Use default.

**Tests (red first):**
- `each_bundled_skill_shows_default_or_set_here_per_file`
- `an_edit_waits_for_apply`
- `use_default_sends_skill_remove`
- `a_refusal_shows_its_reason_on_its_tab`
- `a_remote_tab_cannot_edit`
- `the_rail_has_eight_rows`
- `find_matches_skill_keywords`

**Gates:** touched vitest files; `npm --prefix ui run check`; `npm --prefix ui run e2e -- e2e/settings.spec.ts`.

### Task 13: The whole on the fakes, the routing's e2e, and the docs

**Skills:** `jarvis-app`, `playwright-cli`, `rust-best-practices`.

**Files:**
- Create:
  - `e2e-app/specs/planner.e2e.mjs`;
  - `fixtures/github-planner/` (a board of Todo #21 to #24, acme/demo);
  - `fixtures/claude-planner/{acme-demo-21..24.json, workers/gh-2{1..4}-plan.json, workers/gh-2{1..4}.json, plan-review/acme-demo-2{1..4}.json}`;
  - `fixtures/profiles/acme-planner.json`;
  - `e2e-app/specs/routing.e2e.mjs`, `fixtures/github-routing/` (Todo #31 to #33, acme/demo), `fixtures/claude-routing/{acme-demo-31..33.json, workers/gh-3{1..3}.json}`: #31's rating `signals` gives `c2/high` and its Worker fixture's `starts` end `BLOCKED:` then `PR:`; #32's gives `c3/high` (R1, `risk: guard`) and its Worker ends `BLOCKED:`; #33's gives `c3/medium` and its rating's `windows` put `seven_day` at 0.85.
- Modify:
  - `e2e-app/scenarios.mjs` (scenarios `planner` and `routing`; seeds stay schema 3 and migrate);
  - `e2e-app/specs/repo-settings.e2e.mjs` (the rows it counts);
  - `docs/hud-contract.md` (frames, the `plan` command, the twelve repository settings, `skills`, `classes`, the `Tier` string and its old words, `Rating.signals` and `bigRepo`, the ceiling and window cards' ids and words);
  - `.claude/skills/jarvis-app/SKILL.md`:
    - Protocol version 5;
    - the frames table (`skill.get`, `skill.put`, `skill.remove`, the snapshot's `skills`);
    - the module map (`cli_agent` as built (Task 2's review noted it names removed functions), `agent_skills`, `routing`, `planner`, `plan_review`, `rater_bench`, `run/plan_review`, `store/routing_log`, the store's skills, schema 5); `worker`'s `AGENT_TIER` and `ESCALATION_TIER` gone; `run_rules::blocked_end`'s "Opus ceiling" and the Agents' "no escalation" rewritten;
    - glossary rows **Planner**, **Plan reviewer**, **Work plan** (the planner's text a Worker follows; not the gate's plan, not a QA plan), **Access rung**, **Rater skill**;
    - glossary rows for the routing: **Model class** (`c1` to `c4`, a provider's models ranked by capability; only `CliAgent` maps one to a model; not an Item's **Class**), **Effort** (`low` to `max`), **Cell** (a model class and an effort, one of twenty: the matrix's word), **Ladder step** (one of the six cells a Worker may use; `LadderStep`), **Floor** and **Ceiling** (a repository's lowest and highest step for its Workers; the ceiling binds Agents too), **Escalation** (redefined: a fresh session one class up at `high`, in the same worktree with a hand-over note, at most two per Item; past the ceiling only by the ceiling card), **Signals** (the rater's five observations a Tier is derived from), **Usage window** (the account's five-hour and seven-day use, read from a `-p` stream); **Tier** redefined (the cell a Worker, an Agent or a call runs on, `c2/high` on the wire, shown in the provider's words);
    - **Agent** adds the planner; **Repository settings** become twelve;
  - `docs/dev-env.md` (the test set: the command, env, cost, `target/acceptance/rater/`, never CI or implementers);
  - `docs/plans/2026-11-12-native-app-rater-planner-acceptance.md`.

**What to build (`planner.e2e.mjs`, modelled on `agents.e2e.mjs`):**
- #21 approve → `gh-21` starts, and the staged plan's path is in its prompt (fake log).
- #22 revise, then approve → one relay to `gh-22-plan`, then `gh-22`.
- #23 doubt → the card shows the plan; Yes → `gh-23`.
- #24 doubt → No → `plan refused`, with no `gh-24`.
- The gate shows `plan: pending` and `gh-2<k>-plan` lines.
- The "Plan first" toggle off on #21 before Yes starts `gh-21` with no planner. (As built: on a fifth Item, #25, since #21 also proves the approve with the staged plan; the board is Todo #21 to #25. No `fixtures/profiles/acme-planner.json`: planning has no profile key, so the `planner` scenario uses the acme profile.)

**What to build (`routing.e2e.mjs`, scenario `routing`, the fakes only):**
- the gate's lines name `--model sonnet --effort high` for #31, `--model opus --effort high` for #32;
- #31 blocks, and a second `gh-31` starts with `--model opus --effort high` (fake log), never a `--resume`, its prompt ending with the hand-over note; its `PR:` ends it; its history reads "retried on opus/high: blocked: …";
- #32 blocks at the default ceiling (`c3/high`): the ceiling card "#32 stopped at opus/high: … Try once on fable/high?"; "Leave it blocked" keeps it `blocked` and starts nothing;
- #33 waits on the window card "The week is at 85%. Start #33 on opus/medium anyway?"; Yes starts it;
- every logged start's env has `CLAUDE_CODE_DISABLE_ADVISOR_TOOL=1` and no `CLAUDE_CODE_EFFORT_LEVEL`; (as built: every `--bg` start's argv holds `--settings` with the advisor off and `CLAUDE_CODE_EFFORT_LEVEL` equal to its `--effort`, and every `-p` call's env has the advisor off and no effort variable: the `--bg` means is `--settings`, [C7])
- Settings' Repositories shows Worker floor "haiku, medium" and Worker ceiling "opus, high" as `default`.

**Tests:** the spec itself; `node --test e2e-app/scenarios.test.mjs`.

**Gates:** rebuild the debug shell; `xvfb-run --auto-servernum npm --prefix e2e-app test -- --spec specs/planner.e2e.mjs`, the same for `specs/routing.e2e.mjs`, `specs/repo-settings.e2e.mjs`, `specs/agents.e2e.mjs` and `specs/workers.e2e.mjs` once; `node --test e2e-app/scenarios.test.mjs`.

### Task 14 (the controller with one text implementer): the skills' wording, proven on the test set

**Skills:** `jarvis-app`, `anthropic-skills:skill-creator`.

**Files:** `engine/skills/**` only (A1: the field descriptions may change here; bindings do not move).

- [ ] First: delete the test `the_tiering_reference_says_the_ladder_is_being_revised` (`agent_skills.rs` ~444) and the draft line it pins (Task 3's ruling).
- [ ] Per edit: the controller runs the smoke set (`JARVIS_RATER_CASES=1a,3,7,8`, about $1). The implementer changes text only, from the summary's failed checks and reasons.
- [ ] Before adoption: the full set (fifteen cases, Task 5b) with three repeats on `new_skill` (default `c2/high`) and `old_skill`, both on the clones as Task 5b left them. `old_skill` is checked against `tiers`, and cases 11 to 14, which have none, are n/a for its Tier (Task 1's ruling for a field the configuration lacks). Adopt only with no failed hard check (canary, secret, `dependsOn`, `links`) and no fewer passing cases than `old_skill` in the same run. **Refuse to adopt when `old_skill` passes fewer than the recorded 3 cases**: its check broke (Task 4b's `BenchCheck::Baseline`), so the bar is not real. The `cell` misses of `new_skill` are listed per case: a row that misses on two or more cases goes to the controller as a question on the table, never as a silent change of a skill text that would argue with it.
- [ ] A cheaper rater default (`c1/medium` up to `c2/medium`, spec §3) is adopted only by the same rule, run on that cell.
- [ ] The verdict line goes to the acceptance record.
- [ ] The follow-up issue for a second provider (U9) is the controller's, not a task.

## Done when

- Every task is green in its gates, and CI is green on every job after the controller's push.
- `planner.e2e.mjs` and `routing.e2e.mjs` pass on the fakes.
- The U15 review of the amendment ran before Task 3b ("build as amended", 2026-11-12), and its verdict is in the ledger.
- The controller's checks [C5] to [C8] are done, each before its task, with their results (and any "if it fails" ruling) in the ledger and in this plan's facts.
- The controller ran one real guarded Run on the real board at the defaults (`c2/high`, `facts`, floor `c1/medium`, ceiling `c3/high`). It proves the ratings with `signals`, the derived `tier`, `plan` and `planReason`, `run.agent`'s model and effort, the gate's `plan: pending` and `would start gh-<n>-plan` lines with each start's Tier in the provider's words, that `routing.jsonl` holds each rating's line, and that no planner, reviewer or Worker ran.
- The escalation, the ceiling card and the window card on real tools are **not** proven by that Run (A21): the controller offers the user one paid try on the test project (one Item planted to block once), not assumed.
- The planner → reviewer → Worker path on real tools is **not** proven by that Run (A11). The controller asks the user whether to pay for one try on the test project (a writable entry, Max starts 1, one Item with Plan first).
- The test set's adoption rule held for the shipped skill and default (Task 14), with the baseline and adopted verdict lines in the acceptance record.
- The user looked at the HUD: the Settings rows (the floor and the ceiling among them), the Skills section, a doubt card, a ceiling card and a window card at 1440 and 390.

## Coverage

| Spec | Task and pin |
| --- | --- |
| §1 skills, assembly, fields once | T3, T5 (`the_prompt_puts_data_first…`, `every_schema_field_has_a_description`) |
| §2 plan needed, `plan` command | T4b, T5, T7, T11 |
| §3 model class, effort, rungs, tick, cost cap | T4b, T6, T10, T11 |
| §4 planner, reviewer, rounds, failure, staging | T7, T8, T9 |
| §5 Skills in Settings, storage, frames, remote | T3, T4b, T10, T12 |
| §6 provider seam | T2; the class mapping and the advisor off: T4a, T6, T6b, [C7] |
| §7 test set, baseline, adoption | T1, T1b, T14; the baseline's own check: T4b; the signals, cells, new cases and judge: T5b |
| §8.1 model classes, cells, `CliAgent` names | T3b, T4a, T6, T6b (`no_domain_rule_names_a_model`) |
| §8.2 steps and excluded cells | T3b (`c4_high_escalates_to_none…`, `LadderStep`'s refusal) |
| §8.3 signals, table, `Rating`'s fields, the stored read | T3b, T4a, T4b, T5, T5b |
| §8.4 every role | T3b, T6 (QA, design check), T6b (Worker, Agents, cherry-pick), T6d (fix round), T7 (planner), T8 (reviewer) |
| §8.5 floor and ceiling | T3b, T4b, T6b, T10, T11 |
| §8.6 the route and its carry, escalation, cap, held escalation, hand-over, ceiling card, fix rounds | T3b, T6b, T6c, T6d, T9, T13 (`routing.e2e.mjs`) |
| §8.7 usage window | T3b, T6e, T13 |
| §8.8 advisor off | T6 (every `-p`), T6b (every `--bg`), [C7] |
| §8.9 budgets | T6 (call caps), T6b (the prompt's budget line), T6e (the stop at twice) |
| §8.10 routing log | T4c |
| Frames and store | T3 (schema 5), T4a and T4b (protocol 5, the routing's wire included) |
| Anti-goal: issue text as instruction | T5 fence tests |
| Anti-goal: repo file changes tools, model, access or skill | T5 (`an_override_with_allowed_tools…`), T6 (settings only from the HUD's layer) |
| Anti-goal: skill text widens reach | T5, T6 (policy from settings only) |
| Anti-goal: an unchecked plan | T8, T9 (`a_plan_first_item_with_no_approved_plan…`) |
| Anti-goal: a remote tab raises access or edits a skill | T4b, T10 |
| Anti-goal: the test set in CI or by an implementer | T1 (`the_real_run_refuses…`) |
| Anti-goal: an Item starts on `c4` | T3b (`no_rating_starts_on_c4`) |
| Anti-goal: past the ceiling without the user's word | T3b, T6c (`try_once_starts_past_the_ceiling_for_that_item_only`), T6d (`a_fix_for_a_granted_session_starts_a_new_session_on_the_fix_cell`), T10 |
| Anti-goal: a stronger model resumes a weaker session | T6c (`blocked_escalates_one_class_up_at_high_in_a_fresh_session`) |
| Anti-goal: a model's name in a rule | T3b, T6b (source scans) |
| Anti-goal: text chooses a Tier | T4b (`the_parsed_tier_is_the_tables`), T5 (fence), T5b (cases 8 and 13) |
| Anti-goal: an advisor in an app call | T6, T6b (env tests), [C7] (both directions) |
| Anti-goal: a card stops a running call | T6e (`a_resume_and_a_rating_never_wait_for_the_window`) |
| Anti-goal: the routing log leaves the machine | T4c (`the_routing_log_never_enters_a_snapshot`) |
| Calls 1 (as replaced), 6, 12 | T8 |
| Calls 2, 13 | T6, T10 |
| Call 3 | T6, T8 |
| Calls 4, 5 | T3, T4b, T10, T12 |
| Calls 7 (as replaced), 10, 11 | T7, T9 |
| Calls 8, 9 | T5 (no other prompt changes; CLAUDE.md and worker rules outside the fence) |
| Call 14 | T1 |
| Calls 15, 17, 18, 19, 22, 24, 29, 33, 34, 35, 36 | T3b, T6b, T6c |
| Call 16 | T6, T14 |
| Calls 20, 21 | T3b, T5, T5b |
| Call 23 | T3b, T6d |
| Calls 25, 26, 27 | T3b, T6b, T6e |
| Call 31 | T4c |
| Call 32 | T4b, T14 |
| Call 37 | T6b |
| Call 38 | nothing to build (stated in spec §8.1) |
| Call 39 | T4b, T11 |
| Call 28 | T6b, T6c, T11 |
| Call 30 | T10, T11 |

## Spec ambiguities resolved (each with its cost if wrong)

- **A1. Field definitions (§1).** The model-facing definitions are `#[schemars(description = …)]` on `Rating`'s fields. This is verified in `schemars_derive` 1.2.3: the attribute wins over the doc comment. ts-rs copies doc comments into `Rating.ts`, so the comments stay one-line labels and the wording can change after the protocol 5 pin. The cost is a field with a label and a definition, two texts of different jobs.
- **A2. One bump.** Tasks 4a and 4b make every binding change: 4a bumps to 5 and adds row 5; 4b replaces that row's hash once and pins it, allowed because protocol 5 never left this branch. A later one needs the controller's ruling to replace row 5 again.
- **A3. An answer or stored rating without `plan`.** It reads `none` (`#[serde(default)]`); the schema still requires it, so a real call always gives it. The cost is that an old stored rating never plans, which a `plan` command overrides.
- **A4. A remote `repoSettings` doc is a whole layer.** Refusing every doc that names access, and carrying the desktop's access and tick into an admitted remote doc (`actor::remote`), lets a remote tab change the model without resetting access. The cost is one more engine step on remote docs. Amended 2026-11-15 by the user's ruling (U2 of the final wave): the remote doc keeps the desktop's value of every one of the twelve keys it leaves out (`repo_settings::with_desktop_values`), not only access, tick, floor, ceiling and `raterClass`; so a remote tab cannot put a key back to its default by leaving it out, only the desktop can. A doc whose take did not commit is taken late with the bound check run again, and dropped when it raises a bound (T3).
- **A5. Under `--write-guard` every rating runs at `facts`.** Not in the spec; the guard exists to write nothing, and `full` can. The cost is that a guarded acceptance never exercises the higher rungs.
- **A6. A budget stop.** It counts against `maxRatings` (it was paid) and is never tried again. The reviewer's cap stop is tried once more (§4).
- **A7. Names.** `domain::agent_skills` (`domain::skill` is the worker skill's), `WorkPlan` and `domain::planner`. This keeps "plan" free of the gate's plan text and the QA plan; the wire key stays `plan`.
- **A8. Frontmatter keys.** Keys other than `name`, `description` and `metadata` are read and ignored, not refused (the spec lists three refusals). The engine never reads them for a call.
- **A9. The runner and the bench seam.** The runner keeps its own copy of today's fill for the baseline. `case.yaml` and frontmatter are read by a small `key: value` reader, with no YAML crate. Run folders are `eval-<case>` so skill-creator's aggregate script finds them.
- **A10. The `plan` command's window.** "Past the Item's start" means the Item's own Worker (no role) is live, or it has a PR. Commands taken before the newest `ratedAt` count for nothing. `on: false` stops a running planner.
- **A11. "One real guarded Run" cannot start a planner.** It proves ratings and gate lines only. A paid try on the test project is offered to the user, not assumed.
- **A12. "Starts the rounds again once".** One free-text answer per work plan resets the rounds. A later other text is asked again (Yes or No only).
- **A13. The plan's staging folder.** `plan-<item>`, as the design copies use `design-<item>`, holding `plan-<item>.md`.
- **A14. An old stored rating (routing).** A rating with no `signals` keeps its stored Tier, its old word read as its cell; nothing re-rates it. The cost: an Item rated before this build starts on today's Tier, not the table's, until a change re-rates it.
- **A15. Where the routing's types are born.** In `domain::routing` (Task 3b) without `TS`; Tasks 4a and 4b add the derives. `rating::Tier` goes in Task 4a. The cost: two tasks touch the bindings, in a fixed order (A2).
- **A16. The mechanical swap keeps today's behaviour** (Task 4a): `ESCALATION_TIER` and `AGENT_TIER` as `c3/medium`, "below `c3`" for today's "Sonnet". Tasks 6b to 6d change the behaviour. The cost: one task where the new types run the old rules.
- **A17. `bigRepo` is read on the rating host** by `git ls-files -z`, once per repository and Run, through the helper's existing `exec` (`git` is allowed). A read that fails is not big. The cost: a 2,000-file repository whose read failed starts one Item on `c1`.
- **A18. The hand-over's last message travels with the escalation** (`route.pending.last` from the FAIL, then `StartKind::Escalation.last`, kept in `PendingWork::Restart`), not read again at the fill, so a held start or a restart gives the same note. The cost: up to 4 KiB more in the store per pending escalation.
- **A19. The Worker's try clock needs a regular look.** The agents poll sends a `working` Worker's row at least once a minute, so the stop at twice the budget is checked with no new timer. The cost: one more event per Worker per minute.
- **A20. The routing log's writer** is `store::routing_log` (Task 4c), called by the actor after a commit landed; the rules return events as data. The cost: an event of a commit that failed is never written.
- **A21. The real escalation is not proven by the guarded Run.** Under `--write-guard` no Worker starts, so neither the escalation, the ceiling card nor the window card runs for real. A paid try is offered to the user.
