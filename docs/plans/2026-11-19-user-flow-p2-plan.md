# User flow P2: review, plan and the cards — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Every Item shows where it is (a step strip); each plan that is made is approved by the user on a short plan card before any edit; Jarvis runs the reviewers on the diff and sends blocking findings back as a fix round; a held command is answered on a card (Allow, Deny, Always allow in this repository) and never in a terminal.

**Architecture:** The engine keeps one record of the steps an Item went through (`Item.step`, set through one function) and derives the step strip from it and the repository's setup. The planner writes a plan in a fixed shape that the engine parses into a plan card; the plan reviewer's verdict rides on the card and the user's answer starts the Worker. A new Review step runs after the Checks: one-shot reviewer calls (Claude on another model, a command reviewer through the helper) whose findings are merged by severity. The permission relay reads the held call from the transcript or the session's job state, builds the narrow allow rule per tool kind (facts F1, F8), and passes the repository's allow list and permission mode on every argv.

**Tech Stack:** Rust (engine `domain/`, `run/`, `helper/`, `host/`, `github/`, `store/`, `protocol/`; `testkit`), React 19 + vitest + Playwright (`ui/`), WebdriverIO (`e2e-app/`).

**Spec:** `docs/design/2026-11-16-user-flow-design.md` §9.3 (this phase), with §4 (words), §5.5 (the cards, the Item panel), §6.2 (steps 5, 9, 11, 12, reviewers), §9.8 ruling 1, §10 rules 6, 7, 9. Read it with this plan. The picture: <https://claude.ai/artifact/HtbWVw2mDJQ2YcLZ8csKpV>, boards 0.1, 3.6 (step 9's panel), 3.11 (Permissions tab), 5.2, 5.3, 5.9 (plan card), 5.10 (permission card), 5.13 (Stronger model? and Usage), 5.14 (step strip), and the page "P2 look decisions" (the chosen options). Previous record: `docs/plans/2026-11-18-user-flow-p1-acceptance.md` ("Open for P2", "Not proven").

## Global Constraints

- **Protocol 8, once.** Task 1 bumps `PROTOCOL_VERSION` to 8 (`engine/src/protocol/mod.rs`, `ui/src/protocol/version.ts`) and adds row 8 to `BINDINGS_BY_PROTOCOL`. Later tasks that change an exported type update row 8's hash; the merged branch adds exactly one row.
- **Store schema 7, once.** Task 1 bumps `SCHEMA` to 7; its migration drops stored `attach` Questions (their Items keep their Worker; the next poll asks again in the new way) and the doubt `confirm` Questions of an open plan (the plan is asked again as a plan card). A store of schema 1 to 6 with a live Run opens.
- **Helper 6 and engine 0.6.0, once.** Task 4 bumps `HELPER_PROTOCOL` to 6 and the engine's version to `0.6.0` (with the pin in `host/wsl.rs`'s test). Later helper changes in this branch keep those numbers.
- **Words** (spec §4, glossary in `.claude/skills/jarvis-app/SKILL.md`, each added by the task that adds it): **Review step**, **Reviewer** (kinds: Claude, Command, PR bot), **Finding** (with a **Severity**: Critical, Important, Minor), **Plan card**, **Permission mode** (Safe auto, Ask for every command), **Allow list** (entries: exact or prefix), **Step strip**. Existing types keep their names (Run, Worker, Tier). HUD text is Simplified Technical English.
- **Design parity (CLAUDE.md, binding).** A task that changes the HUD names its board and adds desktop 1440×900, 1280×800 and phone 390×844 screenshots to `ui/e2e/parity.spec.ts` (fixture `fixtures/parity.json` via `fixtures/build.mjs`). Colour says who acts, the word says what, motion says how urgent (board 0.1). The chosen options are the boards of page "P2 look decisions".
- **The write guard.** Every new write (a deleted branch, a replaced branch, a reviewer bot ask) is a "would …" line through `guard::holds`. No reviewer call, planner or shorten round runs under the guard (as the planner and the plan reviewer today): each is a "would review" or "would plan" line.
- **Facts.** F1 to F11 are in `.superpowers/sdd/2026-11-19-user-flow-p2-plan/progress.md`; each brief quotes the ones its task names.
- **TDD; scoped retesting** (CLAUDE.md): fmt, clippy, and only the tests a task names; rebuild the debug shell before an e2e run. **Implementers** never push, never run a real `claude`, `gh`, `codex`, `gemini` or `git push`, never touch `~/.claude.json`. No organisation names.
- **The loop:** superpowers:subagent-driven-development's own. Two tracks in parallel worktrees after Task 1: the engine track (Tasks 2 to 10) and the HUD track (Tasks 11 to 15); they merge back before Task 16. Briefs name the skills `jarvis-app`, `rust-best-practices` (engine), `domain-driven-design` and `implementing-domain-driven-design` (`domain/`, `protocol/`, `ui/src/model/`, `ui/src/store/`), `vercel-react-best-practices`, `vercel-composition-patterns`, `tailwind-css`, `design-system-patterns`, `vitest`, `playwright-cli` (ui).
- **Scope cuts of this phase** (each a line in the acceptance record): the flow builder and "Your own steps" (P4: the Review rows live in the Setup tab until then, decision D8); the Item panel's "Stop the agent" and "Change flow" commands (P3, the main screen); My defaults (P4); the Machines and Flows tabs stay "later"; a real codex or gemini review (D10).

## Decisions (the user's answers, 2026-11-19, page "P2 look decisions")

- **D1 PUBLISH (L1 A):** the sub-word stays PUBLISH.
- **D2 The Settings rail (L2 A):** Workspace (Machines, Repositories, Skills), Running (Limits and usage), Access (Remote HUD), App (About, Quit). Labels only: Hosts → Machines, Limits → Limits and usage.
- **D3 Phone cells (L3 B):** word, sub-word one size smaller (a long one shows its first word), number.
- **D4 The run line (L4 B):** a repository whose setup waits shows its name and a gold `SETUP?` chip.
- **D5 The plan card (P2-A A):** board 5.2: lists under each label; each "You decide" point has a chip per answer, its default ticked; Approve keeps the ticked answers.
- **D6 Always allow (P2-B B):** the press opens a field that starts with the whole command; the user may cut words from the end (a prefix); "Allow and add". Nothing wider than the field is added; a remote device may not add (§10 rule 7; the engine refuses it).
- **D7 The step strip (P2-C A):** board 5.14: numbered marks, a legend, a box with the current step, its agent, model, machine and time.
- **D8 The reviewers in Settings (P2-D A):** a "Review · step 9" group in the Setup tab with source chips and Reset; the Copilot row (hidden by P1 D9 U6) returns inside it as the PR bot.
- **D9 The permission mode (user):** the Permissions tab has the Mode row: Safe auto (default, `--permission-mode auto`) or Ask for every command (`--permission-mode acceptEdits`, F7). The acceptance run uses Ask.
- **D11 Ask mode's baseline (user, F9):** Ask grants by itself the local git commands (status, diff, log, show, add, commit, restore, stash, rev-parse) and the Setup's exact install and check commands; shown DEFAULT in the list, removable. Push stays denied. The Agents (planner, design, cause) run under the same mode and list.
- **D12 The glob kind (user, F10):** Allow of a held write with a glob resumes the agent in Safe auto; the card says so; Jarvis passes the repository's mode on every later resume, so Ask comes back at the next step. No Always for this kind.
- **D10 Command reviewers (user):** presets for codex and gemini from the `--help` facts (F3, F4), proven on a fake CLI; the real second reviewer of the acceptance is Claude on another model.

## Review Focus

1. **A held call read as an input wait.** F1: the transcript often has no pending call while the row waits on a permission prompt. A held Edit or WebFetch must become a PERMISSION card (from the job state's held call, Task 6), never a text question. Task 6 pins it with a fixture of each kind.
2. **"Always" grants more than the user saw.** A prefix entry must match on a word boundary and never grant a second command joined by `&&`, `;` or `|` (F9); an entry from a remote device is refused by the engine; an entry is validated as a word prefix of the held command. Tasks 5 and 6 pin them.
3. **An argv without the mode or the list.** Every argv that starts or resumes a session (`start_argv`, `resume_argv`, the resume copy, `relay_argv`, the cherry-pick start, the Agents' starts) carries the repository's permission mode and allow list; a relay runs from the worktree (F1). Task 5 pins each argv as P1's Task 8 did.
4. **A review that never ends or never runs.** A reviewer that is not found, exits non-zero or prints no finding block twice; a fix round that ends at the same commit (the P1 deferred minor: an end identical to the last end is ignored and the Item waits forever); findings that repeat after every round. Each ends in a card or a block with a reason, never a silent wait. Task 7 pins them.
5. **A plan card that cannot be shown.** The planner's text misses a field, is over 120 words after its one shorten round, or the reviewer fails twice. The card still comes (missing fields say "not given", the word count shows, "no review" strip), and nothing edits before Approve. Task 3 pins them.

---

## Part A: the wire

### Task 0: Briefs (controller)

**Files:** Create `.superpowers/sdd/2026-11-19-user-flow-p2-plan/implementer-common.md`, `reviewer-common.md` from P1's, with this plan's Global Constraints and the facts list.

- [ ] **Step 1:** Write the two briefs. **Step 2:** Record in `progress.md`.

### Task 1: Protocol 8, store schema 7: the types of P2

**Files:**
- Create: `engine/src/domain/plan_card.rs` (types only here), `engine/src/domain/review.rs` (types only here), `engine/src/domain/step_strip.rs` (types only here), `fixtures/samples/question-plan.json`, `fixtures/samples/inbox-plan-answer.json`, `fixtures/samples/question-permission-always.json`
- Modify: `engine/src/domain/flow_step.rs`, `engine/src/domain/question.rs`, `engine/src/domain/inbox.rs`, `engine/src/domain/item.rs`, `engine/src/domain/repo_setup.rs`, `fixtures/repo-setup.json`, `engine/src/store/` (schema 7 and its migration), `engine/src/protocol/` (version 8, row 8), `ui/src/protocol/generated/`, `ui/src/protocol/version.ts`, `docs/hud-contract.md`, the skill's glossary
- Test: the module tests; `engine/src/store/` migration tests; `fixtures/fixtures.test.js`

**Interfaces:** Produces (all exported with `ts-rs`, camelCase on the wire):
- `FlowStep` gains `Review`; new `pub enum BuiltInStep { Issue, Rate, Start, Claim, Design, Plan, Workspace, Implement, Checks, Review, Qa, Publish, Follow, Merge, AfterMerge, CleanUp }` with `number(self) -> &'static str` (`"1"` … `"4b"` … `"15"`) and `name(self) -> &'static str` (spec §6.2's names: "Read or create the issue", …, "Clean up").
- `pub enum Mark { Done, Current, Yours, Skipped, Next, Failed }`; `pub struct StepStrip { marks: Vec<(BuiltInStep, Mark)>, current: Option<CurrentStep> }`; `pub struct CurrentStep { step: BuiltInStep, agent: Option<String>, model: Option<String>, machine: Option<String>, since: Timestamp }`. The snapshot's item view gains `strip: StepStrip` (derived in `to_wire`, Task 2 fills it; until then all `Next`).
- `Item.step_at: Option<Timestamp>` (exported).
- `Question::Plan { id, item, asked_at, card: PlanCard }` with `PlanCard { title, outcome: String, approach: String, changes: Vec<String>, not_doing: Vec<String>, done_when: Vec<String>, decide: Vec<DecidePoint>, size: Option<String>, risk: Option<String>, files: Option<u32>, words: u32, review: PlanReview, detail: PlanDetail }`; `DecidePoint { question: String, answers: Vec<String>, default: usize }` (at most three points, §5.5); `PlanReview = Approve { minor: u32 } | Doubt { points: Vec<String> } | NoReview { reason: String }`; `PlanDetail { code_map: Vec<(String, String)>, steps: Vec<(String, String)>, tests: Vec<(String, String)>, always_never: Vec<(String, String)>, risks: Vec<(String, String)>, rejected: Vec<(String, String)>, findings: Vec<(String, String)> }`.
- `InboxDoc::PlanAnswer { question: QuestionId, question_asked_at: Timestamp, verdict: PlanVerdictOfUser, text: Option<String>, picks: Vec<usize>, via, at, done_at, note }`, `PlanVerdictOfUser = Approve | Change | Stop` (`Change` requires `text`; `picks` one per `decide` point). Its withdraw and slice rules as `answer`'s.
- `Question::Attach` is deleted. `Question::Permission` gains `rule: Option<String>` (the allow rule Allow will pass; null is the fallback kind, F1) and `always: Option<String>` (the text the Always field starts with; null: no Always for this kind).
- `InboxDoc::Approval` gains `always: Option<String>` (the entry the user approved).
- Setup rows (`RepoSetup`, `SetupRow`, `fixtures/repo-setup.json` defaults): `permission_mode: Option<PermissionMode>` (`SafeAuto` default | `Ask`), `allow_list: Option<Vec<AllowEntry>>` (`AllowEntry { text: String, match_: AllowMatch (Exact | Prefix), granted: bool }`; default empty), `review: Option<ReviewSetup>` (`ReviewSetup { reviewers: Vec<ReviewerSpec>, blocks_on: Vec<Severity>, fix_rounds: u8 }`, default one `Claude { class: None, effort: None }` (None: "another model", Task 7), blocks on Critical and Important, 2 rounds). `ReviewerSpec = Claude { class: Option<ModelClass>, effort: Option<Effort> } | Command { preset: CommandPreset (Codex | Gemini | Custom), argv: Vec<String> } | PrBot { bot: AiReviewer }`; `Severity = Critical | Important | Minor`. The `copilot` row folds into `review.reviewers` (`PrBot`): a stored `copilot` value reads as a `PrBot` entry.
- Store schema 7: the migration of the Global Constraints.

- [ ] **Step 1:** Red tests: `a_plan_question_reads_and_writes_back` (port case, sample); `a_plan_answer_change_needs_text`; `a_plan_answer_may_be_withdrawn_until_taken`; `a_permission_question_carries_its_rule_and_always`; `an_old_copilot_row_reads_as_a_pr_bot`; `review_defaults_are_one_claude_two_rounds_critical_and_important`; `a_schema_6_store_drops_attach_questions_and_keeps_the_worker`; `built_in_steps_are_numbered_as_the_spec`.
- [ ] **Step 2:** `cargo nextest run -p jarvis-engine --lib question --lib inbox --lib repo_setup --lib store --lib flow_step` fails on them.
- [ ] **Step 3:** Implement; regenerate the bindings; bump to 8; add row 8; bump the schema.
- [ ] **Step 4:** Those pass; `--lib protocol` passes with row 8; `node --test fixtures/fixtures.test.js` passes; `npm --prefix ui run check` passes (the UI compiles against the new types; the attach card's code is removed with the type, its tests with it).
- [ ] **Step 5:** Commit `feat(engine): the types of P2, protocol 8, store schema 7`.

## Part B: the engine track

### Task 2: One step record and the step strip

**Files:** Modify `engine/src/domain/step_strip.rs`, `engine/src/domain/run_rules.rs`, `engine/src/domain/dispatch.rs`, `engine/src/domain/commands.rs`, `engine/src/domain/answers.rs`, `engine/src/domain/carry.rs`, `engine/src/protocol/` (`to_wire` fills `strip`). Test: `step_strip.rs` tests, `engine/src/domain/run_rules/tests/strip.rs`.

**Interfaces:**
- Consumes: Task 1's types; `setup_in_run`.
- Produces: `pub(crate) fn enter_step(item: &mut Item, step: Option<FlowStep>, now: Timestamp)`: the one setter of `Item.step` and `Item.step_at` (every `item.step =` in the files above goes through it; a grep test pins that no other assignment exists). P1 never set `Plan`, `Merge` and `AfterMerge`: they are set now (the planner's start; the MERGE? card asked; the merge landed).
- `pub fn strip(item: &Item, setup: &ResolvedSetup, worker_tier: Option<&str>, host: Option<&str>) -> StepStrip`. Rules: the steps before `item.step` are `Done` unless skipped; `Design` is `Skipped` when the setup has no design check or the Item has no design; `Plan` is `Skipped` when no plan was made (`item.plan` none and the Item is past the plan); `Review` is `Skipped` when `review.reviewers` is empty; `Qa` is `Skipped` when there is no dev server; the current step is `Current`, or `Yours` when an open Question of the Item waits on the user (plan card, permission, QA, MERGE?, a question), or `Failed` when the Item is blocked on it; `FlowStep::FixRound` maps to the step whose round it is (`Checks`, `Review` or `Follow`, by the open round's cause); the steps after are `Next`. `current` names the Worker (`worker.name`), its tier's provider word, the host and `step_at`.

- [ ] **Step 1:** Red tests: `a_new_item_is_all_next_but_the_issue`; `an_item_in_checks_has_the_steps_before_done`; `no_design_and_no_plan_are_skipped`; `a_plan_card_waiting_makes_plan_yours`; `a_blocked_check_is_failed`; `a_review_fix_round_is_review_current`; `merge_asked_is_yours`; `only_enter_step_sets_the_step` (source scan); `the_snapshot_carries_the_strip`.
- [ ] **Step 2:** `cargo nextest run -p jarvis-engine --lib step_strip --lib run_rules --lib protocol` fails on them.
- [ ] **Step 3:** Implement. **Step 4:** Pass. **Step 5:** Commit `feat(engine): one step record and the step strip`.

### Task 3: The plan card: every plan is approved by the user

**Files:** Modify `engine/src/domain/plan_card.rs`, `engine/src/domain/planner.rs` (`planner_prompt`, `parse`), `engine/src/domain/plan_review.rs` (the doubt card goes; `doubt`, `is_doubt`, `open_doubts` deleted), `engine/src/domain/run_rules.rs` (`planned`, `plan_reviewed`), `engine/src/domain/answers.rs` (`take_plan_doubt` → `take_plan_answer`), `engine/src/domain/worker.rs` (`PLAN_LINE` gains the decisions), `engine/skills/plan-item/SKILL.md`, `engine/skills/review-plan/SKILL.md`, `fixtures/port-cases/plan.json` (new: planner texts in, cards out). Test: `plan_card.rs` tests, `run_rules/tests/plan.rs`, `answers.rs` tests, `engine/tests/run_workers.rs` (the plan file staged with the decisions).

**Interfaces:**
- Consumes: Task 1's `PlanCard`, `PlanAnswer`; today's `WorkPlan`, `PlanApprover`, `Verdict`.
- Produces:
  - The planner writes its plan file in this shape (the skill and `planner_prompt` say so; Simplified Technical English; the six card fields at most 120 words together): `## Outcome`, `## Approach`, `## Changes` (bullets), `## Not doing` (bullets), `## Done when` (bullets), `## You decide` (at most three bullets `<question> — <answer> (default) / <answer>`), `## Size` (`small|medium|large, <n> files, risk low|medium|high`), then `## Detail` with `### Code map`, `### Steps`, `### Tests`, `### Always and never`, `### Risks`, `### Rejected` (bullets `<key>: <text>`).
  - `pub fn card_of(text: &str, title: &str, review: PlanReview) -> PlanCard`: a missing field is `"not given"`; `words` counts the six fields; a `You decide` bullet with no `(default)` takes its first answer as default.
  - Over 120 words: one shorten round (the planner resumed with `PLAN_SHORTEN` = "Your plan's card fields have <n> words. The limit is 120. Shorten the six fields; keep the detail.") before the reviewer; still over → the card shows with its count.
  - The reviewer's `Approve` → the card asked (`review: Approve { minor }`); `Revise` → back to the planner as today (two rounds); `Doubt` → the card asked with `Doubt { points }`; the reviewer failing twice → `NoReview { reason }`. The plan card is `Question::Plan`, id `<item>-plan-<k>`, in NEEDS YOU. `PlanWhen::Never` makes no plan and no card; "Plan first" still forces one (ruling 1).
  - `take_plan_answer`: `Approve` → `approved = Some(PlanApprover::User)`, the Worker starts; the staged plan file gains `## Your decisions` with one line per point (`<question>: <picked answer>`); `Change` → the planner gets `feedback_text(text)` and makes a new plan (no limit: each is the user's act), a new card follows; `Stop` → the Item blocks with `PLAN_REFUSED` and RETRY makes a new plan. A remote device may answer (§10 rule 7). The reviewer's Approve alone never starts a Worker.
  - The Worker starts only after `approved` is `User` (Review Focus 5): the dispatch test pins that no `--bg` start of the Item's Worker happens before.

- [ ] **Step 1:** Red tests: `a_full_plan_text_gives_the_six_fields_and_the_detail`; `a_missing_field_says_not_given`; `a_decide_point_without_default_takes_the_first`; `over_120_words_asks_one_shorten_round`; `still_over_shows_the_count`; `the_reviewers_approve_asks_the_card_and_starts_nothing`; `a_doubt_puts_its_points_on_the_card`; `a_reviewer_failing_twice_is_no_review`; `approve_starts_the_worker_with_the_decisions`; `change_sends_the_text_to_the_planner_and_asks_a_new_card`; `stop_blocks_with_plan_refused`; `plan_when_never_asks_no_card`; `no_worker_starts_before_the_users_approve`.
- [ ] **Step 2:** `cargo nextest run -p jarvis-engine --lib plan_card --lib planner --lib plan_review --lib run_rules --lib answers -E 'binary(run_workers)'` fails on them.
- [ ] **Step 3:** Implement. **Step 4:** Pass; `node --test fixtures/fixtures.test.js`. **Step 5:** Commit `feat(engine): the plan card; the user approves every plan`.

### Task 4: Helper 6 and engine 0.6.0: command reviewers and the held call

**Files:** Modify `engine/src/host/protocol.rs` (`HELPER_PROTOCOL` 6; `CommandCall` gains `stdin: Option<String>` and `output: OutputKeep` (`Tail` (16 KiB, today) | `Whole { max_bytes: u32 }` ≤ 1 MiB, stdout only, stderr kept as a tail)), `engine/src/helper/command.rs`, `engine/src/helper/probe.rs` (`Probe.reviewers: BTreeMap<String, ToolInfo>`: `codex` and `gemini` when found on the command `PATH`), `engine/src/helper/read.rs` (admits `<config>/jobs/<id>/state.json`, `<id>` as `is_claude_id`), `engine/Cargo.toml` (0.6.0), `engine/src/host/wsl.rs` (the pin), `testkit` (`fake-reviewer`: a binary that reads stdin and prints the findings block a test file names, or exits 1, or prints nothing). Test: the helper's tests, `engine/tests/helper.rs`.

**Interfaces:**
- Produces: `command` with `stdin` writes it and closes the pipe; `Whole` returns all of stdout up to `max_bytes` (then `truncated: true`) and the stderr tail; the probe's `reviewers` map; the `read` of a job's state file (the rest of `<config>/jobs` stays refused).
- Under the Session lock (P1): the reviewer runs with the lock's `env` and `env_remove` (the P1 deferred minor: one-shot calls get the push lock).

- [ ] **Step 1:** Red tests: `a_command_reads_its_stdin`; `whole_output_keeps_all_stdout_up_to_the_cap`; `the_probe_finds_codex_and_gemini_on_the_path`; `a_jobs_state_file_is_readable_and_other_jobs_files_are_not`; `a_bad_job_id_is_refused`; `the_version_is_0_6_0_and_helper_6`.
- [ ] **Step 2:** `cargo nextest run -p jarvis-engine --lib helper --lib host -E 'binary(helper)'` fails. **Step 3:** Implement. **Step 4:** Pass; `cargo build -p testkit --bins`.
- [ ] **Step 5:** Commit `feat(helper): command reviewers and the held call's state; helper 6, engine 0.6.0`.

### Task 5: The permission mode and the allow list on every argv

**Files:** Create `engine/src/domain/allow_list.rs`. Modify `engine/src/domain/cli_agent.rs` (`session_settings`), `engine/src/domain/worker.rs` (`start_argv`, `resume_argv`, the resume copy, the Agents' starts), `engine/src/domain/relay.rs` (`relay_argv`), `engine/src/domain/pr_merge.rs` (the cherry-pick start), `engine/src/run/workers.rs` (every resume passes flags), `engine/src/domain/setup_detect.rs` (proposed entries), `engine/src/domain/repo_setup.rs`. Test: `allow_list.rs` tests, the argv tests of each module, `engine/tests/run_workers.rs`.

**Interfaces:**
- Consumes: F2, F7, F9, F10; Task 1's `PermissionMode`, `AllowEntry`.
- Produces:
  - `pub fn rules_of(setup: &ResolvedSetup) -> Vec<String>`: each granted entry as `Bash(<text>)` (exact) or `Bash(<text>:*)` (prefix); a proposed entry that is not `granted` gives nothing. In `Ask` mode the **baseline** (D11) is added and shown DEFAULT in the list (the user may remove one, which writes the list without it): `Bash(git status:*)`, `Bash(git diff:*)`, `Bash(git log:*)`, `Bash(git show:*)`, `Bash(git add:*)`, `Bash(git commit:*)`, `Bash(git restore:*)`, `Bash(git stash:*)`, `Bash(git rev-parse:*)`, and the Setup's install and each check command, exact.
  - `pub fn valid_entry(text: &str) -> Result<(), AllowError>`: one line, not empty, no `*`, no `
`; the deny list (P1's `SESSION_DENY`) still wins over any entry (F2).
  - `session_settings(tier, lock, rules: &[String]) -> String` writes `permissions.allow` = `rules` beside today's `deny`.
  - `pub fn mode_flag(mode: PermissionMode) -> &'static str`: `SafeAuto` → `auto`, `Ask` → `acceptEdits`.
  - Every argv that starts or resumes a session carries `--settings` with the rules and `--permission-mode <mode_flag>`: `start_argv`, `resume_argv`, the resume copy, `relay_argv`, the cherry-pick start, the planner, design and cause Agents' starts. **Every resume passes flags** (also a text answer's and a `continue`): a no-flag resume keeps a copy's saved mode (F10), and a glob Allow left it in auto (D12).
  - The relay runs from the worktree folder (F1).
  - Setup detection proposes entries: the install and each check (`granted: false`, source PROPOSED).

- [ ] **Step 1:** Red tests: `every_session_argv_carries_the_mode_and_the_rules` (start, resume, copy, relay, cherry-pick, planner, design, cause); `a_text_answer_resume_passes_flags`; `ask_mode_is_accept_edits_and_adds_the_baseline`; `safe_auto_adds_no_baseline`; `an_exact_entry_is_its_command_and_a_prefix_ends_in_colon_star`; `a_proposed_entry_grants_nothing_until_granted`; `an_entry_with_a_star_or_newline_is_refused`; `the_relay_runs_in_the_worktree`; `detection_proposes_install_and_checks_ungranted`.
- [ ] **Step 2:** `cargo nextest run -p jarvis-engine --lib allow_list --lib cli_agent --lib worker --lib relay --lib pr_merge --lib setup_detect -E 'binary(run_workers)'` fails on them.
- [ ] **Step 3:** Implement. **Step 4:** Pass. **Step 5:** Commit `feat(engine): the permission mode and the allow list on every argv`.

### Task 6: The permission relay without a terminal

**Files:** Create `engine/src/domain/held_call.rs`. Modify `engine/src/domain/transcript.rs` (`rule_for` moves to `held_call.rs`), `engine/src/domain/relay.rs` (`permission_question`, `on_approval`, `no_rule` and `same_rule_again` deleted), `engine/src/domain/worker.rs` (`permission_attach`, `input_attach` deleted), `engine/src/domain/run_rules.rs` (`waits()`, `relay_landed`), `engine/src/run/poll.rs` or `engine/src/run/workers.rs` (read `<config>/jobs/<id>/state.json` through Task 4's `read` when the tail has no pending call), `engine/src/protocol/gate.rs` (a remote `always` is refused), `engine/src/domain/answers.rs`, `fixtures/port-cases/held-call.json` (create: `needs` texts and transcript calls in, held calls and rules out). Test: `held_call.rs` tests, `relay.rs` tests, `run_rules/tests/permission.rs`, `engine/src/protocol/gate.rs` tests.

**Interfaces:**
- Consumes: F1, F8, F10; Task 1's `Question::Permission { rule, always }`, `Approval.always`; Task 5's `valid_entry`, `mode_flag`; Task 4's job state read.
- Produces:
  - `pub enum HeldCall { Bash { command }, Edit { path }, Write { path }, Read { path }, WebSearch, WebFetch { url }, Mcp { tool }, Other { tool, summary } }`; `pub fn from_transcript(call: &PendingCall) -> HeldCall`; `pub fn from_needs(needs: &str) -> Option<HeldCall>` (labels `Bash`, `Update` and `Edit` → Edit, `Write`, `Read`, `Web Search`, `Fetch`; anything else → `Other`). The transcript's call wins when present; else the job state's `needs` (F8). A wait with neither is an input wait.
  - `pub fn rule_for(call: &HeldCall, worktree: &Path) -> Option<Vec<String>>` (F1, F10): Bash → `Bash(<command>)` with a backslash kept literally; a Bash command with a redirect `>`/`>>` to a file adds `Edit(<target>)`; a pipe gives one `Bash(<part>)` per part (`|` split outside quotes); a command holding `*` (a glob) → `None` (the fallback kind); Edit and Write → `Edit(<path relative to the worktree>)`, or `Edit(//<abs>)` outside it; Read → `Read(//<abs>)`; WebSearch → `WebSearch`; WebFetch → `WebFetch(domain:<host>)`; Mcp → the tool name; Other → `None`.
  - `pub fn always_for(call: &HeldCall) -> Option<String>`: the Bash command (the field's start, D6); `None` for the fallback kind and every non-Bash kind (D6: entries are commands).
  - The permission Question carries `rule` (joined for display) and `always`. Allow → the relay with the rules (`--allowedTools <r1> <r2> --`, mode and settings as Task 5); Allow of a `rule: None` call → the relay with `--permission-mode auto` and no rule, the line `allowed in safe auto until the next step: <command>` (D12), and the card's note says so; Deny → as today.
  - `Approval.always` → `pub fn always_entry(held: &str, typed: &str) -> Result<AllowEntry, AllowError>`: `typed` must be `held` or `held` cut at a word boundary (whitespace), at least one word; equal → `Exact`, shorter → `Prefix`; `granted: true`, source SET HERE; the engine adds it to the repository's list at once (an action, written as the newest setup layer, a history line `always allowed in <repo>: <entry>`), then relays the Allow. From a remote device: `remote_refusal` (`gate.rs`), nothing added, nothing relayed (§10 rule 7).
  - The same call held again after an Allow → a new permission card (no attach), its `rule` the next fallback (auto) when the rule did not clear it (F10's pipe case).
  - An input wait (no held call, or `AskUserQuestion`) → a `Question::Text` "<agent> asks: <the agent's last text>" whose answer resumes the session (with flags, Task 5).

- [ ] **Step 1:** Red tests from `held-call.json`: `needs_labels_give_their_calls`; `the_transcript_call_wins_over_needs`; `a_held_edit_with_no_transcript_call_is_a_permission_card` (Review Focus 1); `bash_rule_keeps_a_backslash`; `a_redirect_adds_an_edit_rule`; `a_pipe_gives_a_rule_per_part`; `a_glob_write_has_no_rule_and_allow_resumes_in_auto`; `edit_inside_is_relative_outside_is_absolute`; `always_starts_with_the_whole_command`; `an_always_entry_must_be_a_word_prefix` (`npm run e2e` of `npm run e2e:smoke` refused; `npm run` accepted); `always_adds_set_here_then_allows`; `a_remote_always_is_refused_and_nothing_runs`; `held_again_asks_a_new_card_not_a_terminal`; `an_input_wait_is_a_text_question`; `no_question_says_claude_attach` (source scan of `domain/`).
- [ ] **Step 2:** `cargo nextest run -p jarvis-engine --lib held_call --lib relay --lib run_rules --lib answers --lib protocol` fails on them.
- [ ] **Step 3:** Implement. **Step 4:** Pass; `node --test fixtures/fixtures.test.js`. **Step 5:** Commit `feat(engine): the permission relay without a terminal`.

### Task 7: The Review step (step 9)

**Files:**
- Modify: `engine/src/domain/review.rs`, `engine/src/run/review.rs` (create), `engine/src/run/mod.rs`, `engine/src/domain/run_rules.rs` (`Work::RunReview { item, sha, round }`, `RunOutcome::Reviewed { item, sha, result: ReviewResult }`), `engine/src/domain/fix_round.rs` (`RoundCause::Review` from a reviewer: `by` the reviewer's name), `engine/src/domain/publish.rs` (PR body `## Review notes` with the Minor findings), `engine/src/domain/follow.rs` (a PR bot's `COMMENTED` review with no thread and no finding: one line `<bot> did not review: <first sentence of its body>`, never an approval, F5), `engine/prompts/worker.md` (the agent's own review is deleted; a `fix:` text of review findings), `engine/prompts/review.md` (create)
- Test: `review.rs` tests, `engine/src/domain/run_rules/tests/review.rs`, `engine/tests/run_review.rs` (fake-claude and fake-reviewer)

**Interfaces:**
- Consumes: Task 1's `ReviewSetup`, `ReviewerSpec`, `Severity`; Task 4's `command` with `stdin` and `Whole`; P1's checks (`ChecksResult::Passed`) and fix-round loop (`checks.rs`'s pattern).
- Produces:
  - Order: Checks pass → `enter_step(Review)` → `Work::RunReview` → each reviewer of `setup.review.reviewers` that is not a `PrBot`, one after another, on the clone's host in the worktree, under the Session lock. No reviewers: the step is skipped (line `no reviewers set`), then QA or publish as today.
  - The prompt (`engine/prompts/review.md`, stdin): the issue's title and "Done when", the approved plan's card fields if any, the diff (`git diff <merge-base>...<sha>`, cut to 200 KiB with a note), the repository's `instructions`; "read only; report findings only"; the answer is one block: lines `FINDING <Critical|Important|Minor> <path>:<line> — <text>` and a last line `END FINDINGS` (no finding: only `END FINDINGS`).
  - Claude reviewer: a one-shot `-p` call (the plan reviewer's read-only argv shape, `--tools Read,Grep,Glob`, `--json-schema` `{findings: [{severity, path, line, text}]}`), on `class`/`effort` when set, else "another model": one class above the Worker's tier class at `high`, or `c3/high` when the Worker is on `c4` (`pub fn other_model(worker: Tier) -> Tier`). Budget and timeout as the plan reviewer's (`PLAN_REVIEW_BUDGET`, 15 min).
  - Command reviewer: `Codex` preset argv `codex exec -s read-only --ephemeral --skip-git-repo-check -` (F3); `Gemini` preset `gemini --approval-mode plan -o text -p "Review the change on stdin."` (F4); `Custom` its `argv`; prompt on stdin, `OutputKeep::Whole { max_bytes: 1 MiB }`, timeout 15 min. The findings are the `FINDING` lines of stdout before `END FINDINGS` (anything else is ignored, F3: codex prints a header).
  - `pub fn merge(findings: Vec<(String, Finding)>) -> Vec<Finding>`: the same path, line and text from two reviewers is one finding with both names; ordered Critical, Important, Minor.
  - Blocking = a finding whose severity is in `blocks_on`. Blocking → a fix round to the same session: `fix: review at <sha12>. Findings:` then `[R<k>] <severity> <path>:<line> (<reviewers>) <text>` per blocking finding, fenced as data (R42's fence); the agent ends `FIXED: <sha>`; then Checks, then Review again. At most `fix_rounds` review rounds per Item per head chain; then one escalation when the Item has one left and the highest model allows it (§10 rule 6), whose session gets `fix_rounds` more; then BLOCKED `review still finds: <first blocking finding>` with RETRY.
  - A reviewer that cannot run (not found, exit ≠ 0, no `END FINDINGS` twice, a timeout) → one retry, then the step's "if it fails" (board 3.6 default: Ask me): a `confirm` `review-<item>-<k>` "The reviewer <name> did not run: <reason>. Go on without it?" Yes → the other reviewers' result counts; No → BLOCKED `review did not run: <reason>` with RETRY.
  - An end at the same commit as the round's start (a `FIXED` or `READY` whose sha is the reviewed sha): the round counts as answered with no change, the same findings come back, the next round or the block follows (the P1 minor: never a silent wait).
  - Minor findings (non-blocking) go into the PR body under `## Review notes`.
  - Under the guard: `would review <sha12> with <names>`, then the next step.
  - History lines: `review passed at <sha12> (<names>)`, `review found <n> (<k> blocking) at <sha12>`, `review round <n> sent`.

- [ ] **Step 1:** Red tests (`review.rs`): `finding_lines_parse_with_their_severity`; `text_outside_the_block_is_ignored`; `no_end_line_is_no_result`; `two_reviewers_same_finding_merge`; `other_model_is_one_class_up_or_c3_from_c4`; (`run_rules/tests/review.rs`): `checks_pass_runs_the_review`; `no_reviewers_skips_the_step`; `a_critical_finding_is_a_fix_round_then_checks_then_review`; `a_minor_finding_goes_to_the_pr_body_only`; `rounds_end_in_one_escalation_then_a_block`; `a_reviewer_that_fails_twice_asks_go_on_without_it`; `a_fixed_at_the_same_sha_counts_the_round`; `under_the_guard_it_is_a_would_line`; `a_bots_not_started_review_is_a_line_not_an_approval`; (`run_review.rs`): `the_codex_preset_argv_and_stdin`; `a_fake_reviewer_finding_comes_back`; `the_claude_reviewer_runs_read_only_with_the_lock`.
- [ ] **Step 2:** `cargo nextest run -p jarvis-engine --lib review --lib run_rules --lib follow --lib publish -E 'binary(run_review)'` fails.
- [ ] **Step 3:** Implement. **Step 4:** Pass. **Step 5:** Commit `feat(engine): the Review step; findings come back as a fix round`.

### Task 8: Stronger model? and Usage in plain words (board 5.13)

**Files:** Modify `engine/src/domain/routing.rs` (`ceiling_question`, `window_question`), `fixtures/hud-lines.json`. Test: `routing.rs` tests.

**Interfaces:** Produces: the ceiling card text `"<who> stopped on <model>: <reason>. Try once on <next>?"`, options `["Leave it blocked", "Try once on <next>"]` (recommended the first), evidence `No agent goes above the highest model without your Yes. "Try once" is for this Item only.`; the window card text `"The week is at <p> %. Start <who> on <model> anyway?"` (or `"The five-hour window is at <p> %. …"`), options `["Yes", "No, wait for the reset"]`, evidence `resets <time>`, and a `window: { span: "7 days" | "5 hours", percent }` field on the Question for the HUD's bar (exported; row 8). Answers keep their meaning.

- [ ] **Step 1:** Red tests: `the_ceiling_card_says_try_once_on_the_next_model`; `the_window_card_names_the_week_and_carries_the_percent`; `old_answers_still_count`. **Step 2:** Fail. **Step 3:** Implement. **Step 4:** Pass. **Step 5:** Commit `feat(engine): Stronger model? and Usage cards in plain words`.

### Task 9: The remote branch: a stale one asks, a merged one goes

**Files:** Modify `engine/src/domain/publish.rs`, `engine/src/run/publish.rs`, `engine/src/domain/pr_merge.rs` (after the merge), `engine/src/github/pr.rs` (`delete_branch`, `branch_head`), `engine/src/github/queries/` (`delete_ref.graphql`, `ref_of.graphql`), `engine/src/domain/answers.rs`, `testkit/src/github/state/pulls.rs` (`DeleteRef`, refs). Test: `publish.rs` tests, `run_rules/tests/publish.rs`, `engine/tests/run_publish.rs`, `testkit/tests/fake_github.rs`.

**Interfaces:**
- A first push of an Item with no PR refused `non-fast-forward` → the engine reads the remote branch (`ref_of`) and the open PRs of that head; no open PR → a `confirm` `branch-<item>` "The branch <b> is on GitHub from an earlier try, with no open PR. Replace it?" with evidence `<b> at <sha12>, last commit <date>`; Yes → `push --force-with-lease=<b>:<that sha>` (a moved branch refuses again and asks again); No → BLOCKED `push refused: an old branch <b> is on GitHub` with RETRY. An open PR on that head is taken as today (no card).
- After a merge of a PR the engine opened, from a branch in the same repository, when the repository's `deleteBranchOnMerge` is false: `deleteRef` of the head branch; line `deleted the branch <b>`; a refusal is a line, never a block; under the guard `would delete the branch <b>`.

- [ ] **Step 1:** Red tests: `a_stale_branch_with_no_pr_asks_to_replace`; `yes_pushes_with_a_lease_on_the_old_sha`; `no_blocks_with_the_reason`; `a_branch_with_an_open_pr_is_taken`; `after_the_merge_the_head_branch_is_deleted`; `the_repositorys_own_delete_on_merge_skips_it`; `a_forks_head_is_not_deleted`; `under_the_guard_both_are_would_lines`.
- [ ] **Step 2:** Fail. **Step 3:** Implement. **Step 4:** Pass; `cargo nextest run -p testkit`. **Step 5:** Commit `feat(engine): a stale remote branch asks; a merged head branch goes`.

### Task 10: The clean up removes every session row

**Files:** Modify `engine/src/domain/clean_up.rs`, `engine/src/domain/log_purge.rs` (`SessionLogs` gains `ids: Vec<String>`: every job id each start, resume copy and relay copy got), `engine/src/domain/run_rules.rs`, `engine/src/run/workers.rs` (`clean_up_worktree`), `engine/src/domain/item.rs` (`checked_ignored` cleared on a new worktree), `testkit` (fake `claude rm` refusals). Test: `clean_up.rs` tests, `run_rules/tests/clean_up.rs`, `engine/tests/run_workers.rs`.

**Interfaces:** (F11: the refusal texts)
- Every id in `SessionLogs.ids` of the Item's Workers and Agents (the hand-off `-cause` Agent included; it also gets its log clock) is stopped first (`claude stop`; an `rm` during start-up leaves the worktree behind, F11 c), then `claude rm <id>`. When the clean up removes the worktree (merged, skipped, or the user's Remove), a refusal (F11) is handled: "unpushed commit … --discard-unpushed <sha>@<id>" → `claude rm <id> --discard-unpushed <that value>`; "uncommitted changes" (no value) → `git reset --hard` and `git clean -fdx` in that worktree, then `claude rm <id>` again; any other refusal (the shared worktree of a relay copy, "may be restarting") → one retry after 5 s; then a line `claude rm <id> refused: <first line>`, and the clean up still removes the worktree with git as today. Keep never discards and never resets.
- R46 parked: `checked_ignored` is cleared when the Item's worktree is made again (a new start that makes it).

- [ ] **Step 1:** Red tests: `every_copy_of_every_worker_is_stopped_then_removed`; `the_cause_agent_is_removed_and_its_log_gets_a_clock`; `an_unpushed_refusal_is_discarded_with_its_value_on_remove`; `an_uncommitted_refusal_resets_then_removes`; `keep_never_discards_or_resets`; `another_refusal_is_tried_once_more_then_a_line`; `a_new_worktree_clears_the_ignored_list`.
- [ ] **Step 2:** Fail. **Step 3:** Implement. **Step 4:** Pass. **Step 5:** Commit `feat(engine): the clean up removes every session row`.

## Part C: the HUD track

### Task 11: The plan card (boards 5.2, 5.3, 5.9; D5)

**Files:** Create `ui/src/model/planCard.ts` (+ test), `ui/src/components/PlanCard.tsx` (+ test). Modify `ui/src/model/ask.ts` (`AskKind` `plan`, violet, PLAN in NEEDS YOU), `ui/src/model/questionCard.ts` (the doubt texts go), `ui/src/model/inboxDocs.ts` (`inboxPlanAnswer`), `ui/src/components/QuestionCard.tsx`, `fixtures/build.mjs` (a plan card with a doubt and one decide point; one with `NoReview`), `ui/e2e/parity.spec.ts`.

**Interfaces:** Consumes Task 1's `Question::Plan`, `PlanAnswer`. Produces the card of board 5.2: head `PLAN · #<n> · <repo>` and `<files> FILES · RISK <risk>`; the six labelled fields (lists as lists); "You decide" chips (the default ticked; a press picks); the gold doubt strip (5.9) or a "no review: <reason>" strip; the footer `Reviewer: <verdict> · <words> words` and `+ Detail` (folds board 5.3's sections in the card); Approve (sends `approve` with the picks), Change… (a text field in the card, Send), Stop. Violet state colours from board 0.1; the cell is PLAN violet.

- [ ] **Step 1:** Red tests: `a_plan_question_is_a_violet_plan_card`; `the_six_fields_show_as_board_5_2`; `a_decide_chip_press_changes_the_pick_and_approve_sends_it`; `change_needs_text`; `detail_unfolds_board_5_3`; `a_doubt_shows_the_gold_strip`; `no_review_shows_its_reason`; `a_remote_tab_can_approve`.
- [ ] **Step 2:** Fail. **Step 3:** Implement from shared primitives (`.claude/rules/ui-components.md`). **Step 4:** Pass; `npm --prefix ui run check`.
- [ ] **Step 5:** Parity screenshots (three sizes) of the card folded and unfolded, compared with boards 5.2, 5.3, 5.9. **Step 6:** Commit `feat(ui): the plan card`.

### Task 12: The permission card and its list (board 5.10; D6, D12)

**Files:** Modify `ui/src/components/PermissionCard.tsx` (+ test), `ui/src/model/inboxDocs.ts` (`inboxApproval` gains `always`), `ui/src/model/ask.ts` (PERMISSION gold, dashed ring, fast pulse, board 0.1), `fixtures/build.mjs` (a Bash card, a glob card with no rule, an Edit card), `ui/e2e/parity.spec.ts`; delete what is left of the attach card.

**Interfaces:** Consumes Task 1's `Question::Permission { rule, always }` and the snapshot's setup (the repository's list). Produces board 5.10: head `PERMISSION · <agent> · <repo>` and `Asked <time>`; `<agent> asks to run a command` (or `… to edit <path>`, `… to read <path>`, `… to fetch <host>`, `… to search the web`); the command in a mono box; Reason and In rows; Allow, Deny and, when `always` is set and the tab is local, "Always allow in this repository", which opens the field (D6) starting with `always`, a note "Cut words from the end for a wider rule. No wildcards.", "Allow and add" (refused in the HUD unless the text is a word prefix of the command, the same rule as the engine) and Back. A `rule: null` card says "Allow lets this agent run in safe auto until its next step." Under the card, the pane "Always allowed in <repo> · <n> commands" with each entry's chip and "Edit the list" (opens the Permissions tab). A remote tab shows no Always.

- [ ] **Step 1:** Red tests: `a_permission_card_shows_command_reason_and_folder`; `always_opens_the_field_with_the_whole_command`; `a_cut_at_a_word_boundary_is_sent_as_always`; `a_cut_inside_a_word_is_refused`; `a_glob_card_says_safe_auto_and_has_no_always`; `a_remote_tab_has_no_always`; `the_list_pane_shows_the_entries_and_links_to_the_tab`; `an_edit_card_names_the_file`.
- [ ] **Step 2:** Fail. **Step 3:** Implement. **Step 4:** Pass; `npm --prefix ui run check`.
- [ ] **Step 5:** Parity screenshots (three sizes) of the card, the open field and the list pane, compared with board 5.10 and page "P2 look decisions". **Step 6:** Commit `feat(ui): the permission card with Always allow`.

### Task 13: Settings: the rail, the Permissions tab, the Review rows (boards 3.11, 3.12, 3.6; D2, D8, D9)

**Files:** Modify `ui/src/model/settings/sections.ts` (groups `WORKSPACE`, `RUNNING`, `ACCESS`, `APP`; labels Machines, Limits and usage), `ui/src/model/settings/setupRows.ts` (`REPO_PAGES`: Permissions live; the Review group in `SETUP_ROWS`), `ui/src/components/RepositoriesSection.tsx`, `ui/src/components/settings/SetupTab.tsx`, create `ui/src/components/settings/PermissionsTab.tsx` (+ test), `ui/src/components/settings/ReviewRows.tsx` (+ test), `fixtures/build.mjs`, `ui/e2e/parity.spec.ts`, `e2e-app/specs/repo-settings.e2e.mjs`.

**Interfaces:** Consumes Task 1's setup rows and Task 4's `Probe.reviewers` (through the hosts view). Produces:
- The rail of D2. A search for "hosts" still finds Machines (keyword).
- Permissions tab (board 3.11): Mode (Safe auto | Ask for every command, DEFAULT/SET HERE chip, waits for Apply); "Always allowed in <repo> · <n> commands": each entry with its chip (PROPOSED unticked with a Tick box, SET HERE, DEFAULT), Remove; "+ Add" (a typed entry is a prefix); a proposed entry grants nothing until ticked. Changes wait for Apply (spec S2), as every Setup row.
- Review group in the Setup tab (board 3.6's step 9 content, D8): the reviewers list (kind, model or command, where found: "found on <machine>" from the probe), "+ Add reviewer" (Claude with a model, Command: codex or gemini when a machine has it, or a typed command, PR bot: Copilot), Blocks on chips, Fix rounds stepper; each with its source chip and Reset.

- [ ] **Step 1:** Red tests: `the_rail_has_the_four_board_groups`; `hosts_is_found_as_machines`; `the_permissions_tab_is_live_with_mode_and_list`; `a_proposed_entry_needs_a_tick`; `a_typed_entry_is_a_prefix`; `the_review_group_lists_the_reviewers_with_sources`; `codex_is_offered_only_where_a_machine_has_it`; `copilot_is_a_pr_bot_in_the_review_group`.
- [ ] **Step 2:** Fail. **Step 3:** Implement. **Step 4:** Pass; `npm --prefix ui run check`.
- [ ] **Step 5:** Parity screenshots (three sizes) of the rail, the Permissions tab and the Review group, compared with boards 3.11, 3.12, 3.6; e2e `repo-settings.e2e.mjs` sets Ask and an entry, Apply, sees SET HERE. Rebuild; run it.
- [ ] **Step 6:** Commit `feat(ui): the Settings rail, the Permissions tab and the Review rows`.

### Task 14: The step strip in the Item panel (board 5.14; D7)

**Files:** Create `ui/src/components/ui/StepStrip.tsx` (+ test; a shared primitive), `ui/src/model/strip.ts` (+ test). Modify `ui/src/components/ItemPanel.tsx`, `fixtures/build.mjs` (Items at Implement, at a plan card, blocked at Checks, at Review with a round), `ui/e2e/parity.spec.ts`.

**Interfaces:** Consumes the item view's `strip`. Produces board 5.14's strip under the Item's chips: numbered marks (done green fill, current cyan with the orbit, yours gold, skipped struck, next slate, failed red), the legend, and a box `Step <n> · <name>` with `<agent> · <model> · <machine> · <m> min on this step`; each mark has an accessible name `step <n> <name> <state>` and its name on hover or focus. Reduced motion stops the orbit. History stays folded below; the commands keep today's set (Retry and Skip on a blocked Item, Message the agent).

- [ ] **Step 1:** Red tests: `the_strip_shows_fifteen_marks_and_4b`; `each_mark_has_its_state_word_not_colour_alone`; `the_current_box_names_agent_model_machine_and_minutes`; `a_failed_step_is_red_and_retry_is_first`; `reduced_motion_stops_the_orbit`.
- [ ] **Step 2:** Fail. **Step 3:** Implement. **Step 4:** Pass; `npm --prefix ui run check`.
- [ ] **Step 5:** Parity screenshots (three sizes) compared with board 5.14. **Step 6:** Commit `feat(ui): the step strip`.

### Task 15: Cells, the run line and the plain-word cards (boards 0.1, 5.13; D3, D4)

**Files:** Modify `ui/src/model/cell.ts` (`CellSub` gains `REVIEW` while `item.step` is `review` or a review round; MACHINE DOWN wins over WORKING · CHECKS at once, the P1 minor), `ui/src/components/ui/HexCell.tsx` (the sub-word on a phone: one size smaller, its first word, D3), `ui/src/components/Header.tsx` and `ui/src/model/setups.ts` (`RunLine`: a waiting setup's name gets a gold `SETUP?` chip, D4), `ui/src/components/ChoiceCard.tsx` or the card head (`STRONGER MODEL?` and `USAGE` heads; the usage bar from the Question's `window`), `ui/src/components/QuestionCard.tsx` (P1 minors: the unread `URGENCY` entry, the copy per render, the two bare `<div>`s), `fixtures/build.mjs`, `ui/e2e/parity.spec.ts`.

- [ ] **Step 1:** Red tests: `review_shows_working_review`; `machine_down_wins_over_checks`; `a_phone_cell_shows_its_sub_word_smaller`; `a_long_sub_word_shows_its_first_word_on_a_phone`; `a_waiting_setup_has_a_setup_chip_on_the_run_line`; `the_ceiling_card_is_stronger_model`; `the_usage_card_has_its_bar_and_reset`.
- [ ] **Step 2:** Fail. **Step 3:** Implement. **Step 4:** Pass; `npm --prefix ui run check`.
- [ ] **Step 5:** Parity screenshots (three sizes) of the cells, the run line and both cards, compared with boards 0.1, 5.13 and page "P2 look decisions". **Step 6:** Commit `feat(ui): working · review, phone sub-words, the setup chip, plain-word cards`.

## Part D: together

### Task 16: P2 end to end on the fakes

**Files:** Create `e2e-app/specs/plan-review-permission.e2e.mjs`; modify `e2e-app/scenarios.mjs`, `e2e-app/specs/workers.e2e.mjs` (no attach card; the self-review line gone), `testkit` (fake-claude: a planner that writes a plan file in the shape, a Worker held on a call, a reviewer `-p` with a Critical finding once; fake-reviewer), `docs/dev-env.md` (the spec's line).

- [ ] **Step 1:** The spec: a Run on the fake board, the repository's setup Ask mode and a Command reviewer (fake-reviewer); the Item gets a plan; the plan card shows at most 120 words, and no Worker started (`fakeRecorded()` has no `--bg` of `gh-<n>`); Approve with a pick; the Worker starts and is held on `npm run e2e:smoke`; Allow; the relay carries `--allowedTools Bash(npm run e2e:smoke)`; held again on `npm run e2e:smoke -- --x`; Always, the field cut to `npm run e2e:smoke`, Allow and add; the Permissions tab lists it SET HERE; a later start's `--settings` holds `Bash(npm run e2e:smoke:*)`; READY; checks pass; the fake reviewer's Critical finding comes back as a fix round; FIXED; checks; review passes; PR opened; the strip shows 1–3 done, 4b skipped, 5–9 done, 10 skipped, 11 current at each moment the spec reads it.
- [ ] **Step 2:** Rebuild the debug shell; run the spec and the touched specs (`workers`, `prs`, `repo-settings`) until they pass. **Step 3:** Commit `test(e2e): plan, review and permission on the fakes`.

## Part E: closing (controller)

### Task 17: Parity, review, CI, acceptance, PR

**Files:** Create `docs/plans/2026-11-19-user-flow-p2-acceptance.md`.

- [ ] **Step 1:** A Fable judge (effort medium) compares the parity screenshots (1440×900, 1280×800, 390×844) with boards 0.1, 3.6, 3.11, 3.12, 5.2, 5.3, 5.9, 5.10, 5.13, 5.14 and the page "P2 look decisions"; one fix wave; a second pass.
- [ ] **Step 2:** The whole-branch review on the most capable model; its single fix wave; a scoped re-review.
- [ ] **Step 3:** Push; CI green (every e2e spec, the `windows` job); fix at the root.
- [ ] **Step 4:** Real acceptance on the private test repository (its entries in the untracked `e2e-app/acceptance.local.json`; never in committed files), setup Ask mode, reviewers Claude on another model: (a) a plan card of at most 120 words approved before any edit (the Worker's transcript starts after the answer); (b) a held command allowed once, then held again and Always allowed, with no terminal (the second session's argv holds the entry); (c) the second reviewer's Critical finding (a planted rule in the repository's instructions makes one likely; else a planted defect) comes back as a fix round and the review passes after; (d) the step strip read at each step matches the engine's history. Clean up after each try: close the try PRs, delete their remote branches, `claude rm` the sessions (`--discard-unpushed` where it asks). Record each check with its evidence.
- [ ] **Step 5:** Open the PR with before and after screenshots of every screen P2 changes (the same sample data on both sides, desktop and phone); stop before the merge to `main`.

---

## Left for later, and why

- **The Item panel's "Stop the agent" and "Change flow"** (board 5.14's commands): P3 rewrites the main screen and the Item panel's commands; Change flow needs flows (P4).
- **A real codex or gemini review** (D10): not installed and not signed in here.
- **The P1 minors outside P2's code:** the double reply across a restart or a host reconcile, the concurrent `FetchBase`, `WAIT_FOR_A_READ` written twice, a reconnect asking reviewers twice, a guard-held publish needing `retry`, parallel removals in one clone, cherry-pick worktrees left, the 1 MiB status read, an Agent's scratch files asking the card, the setup card's `asked` flag and focus after Edit, the cherry-pick pattern check in the HUD, the On Hold words with no board, the old-store items, the test and naming debt, a gone Part still checked, a session log under another slug, the `purge` frame's `cwd`, engine-only state on every snapshot. Each leaves a visible effect and deletes nothing wrongly (P1's final review); none is on a path P2 changes.
- **R46's second parked item** (an ignored file written after the last checks run): the rule is safe (it asks more).

## Self-review

- §9.3 → Tasks: Review step with three kinds (7, 4, 13; the PR bot in 7 and 13); plan card and the user's approval (3, 11); permission card with Always and the list (5, 6, 12, 13); attach card deleted (1, 6, 12); step strip (2, 14); plain-word cards (8, 15); impact: protocol (1), helper and engine version (4). Done-when: Task 16 on the fakes, Task 17 for real.
- Open for P2 → stale branch (9), head branch after merge (9), resume copies and `claude rm` refusals (10, F11), R46 (10), the same-sha end (7), one-shot calls and the lock (4, 7), the HUD minors in touched files (15).
- Facts F8–F11 changed the permission tasks: the held call from `needs` (6), Ask's baseline (5, D11), the pipe and redirect rules (6), the glob fallback and flags on every resume (5, 6, D12), the `claude rm` refusal forms (10).
