# User flow P1: repository setup, and the engine owns checks and every code host write — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A repository shows "How Jarvis works in …" and is confirmed before its first start; Jarvis runs the repository's checks and sends a failure back to the agent as a fix round; the engine pushes, opens the PR, requests reviewers, moves the card, and makes every later write; the agent's session cannot push and is signed out of the code host. Profiles are gone.

**Architecture:** A repository's setup is a domain value (`domain/repo_setup.rs`) with three layers: built-in defaults, the confirmed proposal (detection plus one agent call), and the user's `repoSetup` inbox docs. Every engine rule that read a profile key reads the setup. A new helper frame runs one repository command in a worktree with a timeout and returns the exit code and an output tail. New pure rules own the checks loop and the publish of a branch (push, PR, reviewers, card, replies); `run/` performs them through the helper's `git` and the GitHub client. The agent's session gets a git setting that blocks every push and an empty `gh` config, on every argv that starts or resumes it.

**Tech Stack:** Rust (engine `domain/`, `run/`, `github/`, `helper/`, `host/`, `store/`, `protocol/`; `testkit`), GraphQL and one REST read, React 19 + vitest + Playwright (`ui/`), WebdriverIO (`e2e-app/`).

**Spec:** `docs/design/2026-11-16-user-flow-design.md` §9.2 (this phase), with §5.3 (repository setup), §5.5 (cards), §5.6 (PR view, clean up), §6.1 and §6.2 (steps 6, 8, 11, 12, 14, 15), §7 (settings layers), §10 rules 1, 2, 5, 6, 7, 9, 10. Read it with this plan. The picture: <https://claude.ai/artifact/HtbWVw2mDJQ2YcLZ8csKpV>, boards 0.1, 0.2, 3.5, 3.11, 3.12, 6.4, 7.2, and the page "P1 look decisions" (the options the user picks in Task 0). MVP record: `docs/plans/2026-11-16-user-flow-mvp-acceptance.md` ("Open for P1").

## Global Constraints

- **Protocol 7, once.** Task 1 bumps `PROTOCOL_VERSION` to 7 (`engine/src/protocol/mod.rs`, `ui/src/protocol/version.ts`) and adds row 7 to `BINDINGS_BY_PROTOCOL`. Later tasks of this branch that change an exported type update row 7's hash (nothing is released between them); the merged branch adds exactly one row.
- **Helper 5 and engine 0.5.0, once.** Task 7 bumps `HELPER_PROTOCOL` to 5 and the engine's version to `0.5.0` (with the pin in `host/wsl.rs`'s test). Later helper changes in this branch keep those numbers.
- **Store schema 6, once.** Task 6 bumps `SCHEMA` to 6; its migration drops `profiles`. A store of schema 1 to 5 opens; a live Run opens.
- **Words.** New code and new HUD text use the spec's §4 words where they are new: Setup, Check, Agent, Step. Existing types keep their names (Run, Worker, Tier); the glossary in `.claude/skills/jarvis-app/SKILL.md` gains each new word in the task that adds it. HUD text is Simplified Technical English.
- **Design parity (CLAUDE.md, binding).** A task that changes the HUD names its board and adds desktop 1440×900, 1280×800 and phone 390×844 screenshots to `ui/e2e/parity.spec.ts` (fixture `fixtures/parity.json`). Colour says who acts, the word says what, motion says how urgent (board 0.1).
- **The write guard.** Every new write (push, PR, reviewers, card move, thread reply, body update) is a "would …" history line under `--write-guard`, read through `guard::holds`; check commands still run (they write nothing outside the worktree).
- **Facts.** The checked facts F1 to F12 are in `.superpowers/sdd/2026-11-18-user-flow-p1/progress.md`; each brief quotes the ones its task names.
- **TDD; scoped retesting** (CLAUDE.md): fmt, clippy, and only the tests a task names. Rebuild the debug shell before an e2e run. **Implementers** never push, never run a real `claude` or GitHub, never touch `~/.claude.json`. No organisation names.
- **The loop:** superpowers:subagent-driven-development's own (model per task, task review for spec and quality, fix rounds with a scoped re-review, final review on the most capable model). Briefs name the skills `jarvis-app`, `rust-best-practices` (engine), `domain-driven-design` (`domain/`, `protocol/`, `ui/src/model/`), `tauri-v2` (shell), `vercel-composition-patterns`, `tailwind-css`, `design-system-patterns`, `vitest`, `playwright-cli` (ui).
- **Scope cuts of this phase** (each is a line in the acceptance record): the Machines, Flows and Permissions tabs (P5, P4, P2); My defaults and the repository's file (P4); the Review step's reviewers (P2: the agent's own review stays in the implement step); "Issue creation", "Permissions" and "Flow" rows of board 3.5 (Decision D5); the permission card (P2).

## Decisions (the user's answers, 2026-11-18)

- **D1 The setup card (user: A)** (page "P1 look decisions"): a gold SETUP? card in Needs you, the repository's Items HELD with the reason word SETUP. (B: the cyan card of 3.5 above Needs you; C: a gold row that opens the Setup tab.)
- **D2 The Setup tab (user: B):** all five tabs of board 3.11; Machines, Flows and Permissions are dim and say "later". A confirmed proposal keeps its FOUND or PROPOSED chip; a value the user set reads SET HERE; Reset goes back one layer. Found clones are connected by "+ Connect a repository" (it lists the found clones that are not connected, each with Set up).
- **D3 The agent and `gh` (user):** signed out for reads too (§10 rule 5: the engine puts the issue, its parent and the fix-round facts into the text). Rejected: keep the `gh` login for reads and deny writes with prefix rules (F1: `git -C`, `sh -c` and `gh api -X POST` pass them).
- **D4 A remote device and the setup card (user):** any device may press Looks right (§10 rule 7: every card).
- **D5 Board 3.5's rows that P1 cannot back (user)** (Issue creation P3, Permissions P2, Flow P4): hidden until their phase.
- **D6 Install and files to copy (user):** the Checks step runs the install command before the checks; files to copy are a line of the implement prompt. (The engine cannot run either before the agent starts: `claude --bg --worktree` makes the worktree.)
- **D7 The MVP's open items in P1 (user):** clean up of ignored files, of Agent and cherry-pick worktrees, a wait for a down machine and a retry of a failed clean up; the MERGE? switch (a Setup row); `Item.step` for every step this phase runs; the real merge try; and the purge of session logs after 14 days (user; F13: `claude rm` keeps the transcript).
- **D8 Facts this machine cannot check (user: accepted):** a push from an ssh machine (`stub-ssh` covers the frames) and Rust's Windows spawn (a `#[cfg(windows)]` test the `windows` CI job runs).

## Review Focus

1. **The agent pushes after all.** A resume that makes a copy drops the first start's env (F9). Every argv that starts or resumes a session (`start_argv`, `resume_argv`, `resume_copy_argv`, `relay_argv`, the cherry-pick start) must carry the full settings. Task 8 pins each argv.
2. **A restart in the middle of a publish.** The push landed but the PR did not; the PR exists already (F4, `UNPROCESSABLE`); a fix round's push landed but the replies did not. The publish must find the existing PR and never open a second one, and never post a reply twice. Task 10 pins each.
3. **A check that cannot run.** The tool is not on the helper's `PATH` (nvm, F10), the command hangs, or prints megabytes. The outcome must be a clear block reason after one try ("`pnpm` not found on WSL Ubuntu"), not three fix rounds the agent cannot fix; a timeout kills the process group; only the tail travels. Tasks 7 and 9 pin them.
4. **An old store.** A schema 5 store with profiles and a live Run: it opens, its repositories show the setup card, an Item with a live Worker keeps its Worker, and no Item starts before its repository's setup is confirmed. Task 6 pins it.
5. **A monorepo diff.** A changed path in no part, a path in two nested parts, a deleted part, a rename across parts: the checks are the whole repository's plus each touched part's, each command once. Task 9 pins them.

---

## Part A: the repository's setup

### Task 0: Decisions and briefs (controller)

**Files:** Create `.superpowers/sdd/2026-11-18-user-flow-p1/implementer-common.md`, `reviewer-common.md`.

- [ ] **Step 1:** Ask D1 to D8 with AskUserQuestion; record each answer in `progress.md`; change this plan where an answer differs from the recommendation; move the chosen boards of the page "P1 look decisions" into section 3 of the canvas and the others to "not chosen".
- [ ] **Step 2:** Write the two common briefs from the 2026-11-15 ones with this plan's Global Constraints.

### Task 1: The setup's domain and protocol 7

**Files:**
- Create: `engine/src/domain/repo_setup.rs`, `fixtures/samples/inbox-repo-setup.json`, `fixtures/samples/repo-view.json`, `fixtures/repo-setup.json` (the defaults, shared with the UI as `repo-settings.json` is)
- Modify: `engine/src/domain/mod.rs`, `engine/src/domain/inbox.rs` (the `RepoSetup` variant; its slice and withdraw rules), `engine/src/domain/flow_step.rs` (exported now), `engine/src/domain/item.rs` (`step` exported; `Pr.rounds`), `engine/src/domain/run.rs`, `engine/src/protocol/` (snapshot `repos`, version 7, row 7), `ui/src/protocol/generated/`, `ui/src/protocol/version.ts`
- Modify: `docs/hud-contract.md`, `.claude/skills/jarvis-app/SKILL.md` (glossary: Setup, Check, Part, Fix round; module row)

**Interfaces:** Produces:
- `pub struct Command(Vec<String>)` with `Command::parse(&str) -> Result<Command, CommandError>`: whitespace-split words; refuses an empty text, quotes, and any of `` ; & | < > ` $ ( ) `` and a newline (the rule `dispatch::dev_server` has today; that parser then calls this one).
- `pub struct Part { path: String, checks: Vec<Command>, dev_server: Option<DevServer> }`; `pub struct DevServer { command: Command, port: u16, worker_ports: u16 }` (moved from `dispatch.rs`).
- `pub struct RepoSetup` with one `Option` field per row: `install: Option<Command>`, `checks: Option<Vec<Command>>`, `parts: Option<Vec<Part>>`, `dev_server: Option<DevServer>`, `files_to_copy: Option<Vec<String>>`, `pr_template: Option<String>`, `reviewers: Option<Reviewers>` (`Codeowners | Logins(Vec<String>) | None`) and `copilot: Option<CopilotRule>`, `board_words: Option<StatusWords>` (progress, review, hold, done), `merge_method: Option<MergeMethod>`, `merge_ask: Option<bool>` (default true), `plan_when: Option<PlanWhen>` (`Rating | Always | Never`, default `Rating`), `cherry_pick: Option<CherryPickRule>`, `design: Option<DesignCheck>`, `hand_off: Option<String>`, `instructions: Option<String>`.
- `pub enum SetupSource { Default, Found { file: String }, Proposed, SetHere }` and `pub struct Shown<T> { value: T, source: SetupSource }`.
- `pub enum SetupState { Unset, Reading, Proposed, Confirmed }` held per repository in `HudState.repos: BTreeMap<String, RepoEntry>` (`RepoEntry { state, proposal: Option<SetupProposal>, connected_at }`); `SetupProposal` is a `RepoSetup` plus each row's `SetupSource` and `no_tests: bool`.
- `pub fn setup_of(state: &HudState, inbox: &[InboxEntry], repo: &str) -> ResolvedSetup`: built-in defaults, then the confirmed proposal (each row keeps its `Found { file }` or `Proposed` source, D2), then the newest taken `repoSetup` doc's non-null rows (`SetHere`). `ResolvedSetup` has the same rows, each a `Shown<T>`. `pub fn is_confirmed(state, repo) -> bool`.
- `InboxDoc::RepoSetup { repo, rows: RepoSetup, at, done_at, note }`; a null row means "back to the layer below" (Reset).
- Snapshot field `repos: Vec<RepoView>` (`RepoView { repo, state, setup: ResolvedSetup, noTests, hosts: Vec<String> }`); `profiles` stays until Task 6.
- `FlowStep` gains `Checks`, `Publish`, `FixRound`; `Item.step` is exported. `Pr.rounds: Vec<FixRound>` (`FixRound { n, cause: RoundCause (Review | Checks | Conflict | Design), by: Option<String>, head: Option<String>, at }`), exported, empty until Task 11.

- [ ] **Step 1:** Red tests in `repo_setup.rs`: `a_command_with_a_quote_or_a_shell_sign_is_refused`; `a_command_splits_on_spaces`; `defaults_hold_with_no_proposal_and_no_doc`; `a_confirmed_proposal_keeps_found_and_proposed`; `a_doc_row_wins_over_the_proposal_and_a_null_row_resets`; `an_unconfirmed_proposal_sets_nothing`; in `inbox.rs`: `a_repo_setup_doc_may_be_withdrawn_until_taken`; `the_sample_reads_and_writes_back` (port case).
- [ ] **Step 2:** `cargo nextest run -p jarvis-engine --lib repo_setup --lib inbox` fails on them.
- [ ] **Step 3:** Implement; regenerate the bindings; bump to 7; add row 7.
- [ ] **Step 4:** Those pass; `--lib protocol` passes with row 7; `node --test fixtures/fixtures.test.js` passes; `npm --prefix ui run check` passes (the UI ignores `repos` for now).
- [ ] **Step 5:** Commit `feat(engine): a repository's setup, protocol 7`.

### Task 2: Detection of the setup (pure)

**Files:** Create `engine/src/domain/setup_detect.rs`, `fixtures/setup-cases.json` (golden cases: file sets in, proposals out). Modify `engine/src/domain/mod.rs`.

**Interfaces:**
- Consumes: Task 1's `RepoSetup`, `Part`, `SetupSource`, `SetupProposal`.
- Produces: `pub struct FileFacts { paths: Vec<String>, texts: BTreeMap<String, String> }`; `pub const READ_FILES: &[&str]` (the files whose text the detection reads: `package.json`, `pnpm-workspace.yaml`, `Cargo.toml`, `Makefile`, `pyproject.toml`, `.github/CODEOWNERS`, `CODEOWNERS`, `docs/CODEOWNERS`, and each `<part>/package.json` and `<part>/Cargo.toml` that `paths` lists); `pub fn detect(facts: &FileFacts) -> SetupProposal`; `pub fn gaps(proposal: &SetupProposal) -> Vec<Gap>` (`Gap::DevServer`, `Gap::Checks`, `Gap::PartDevServer(path)`): what the agent call fills.

Rules (each row `Found { file }`):
- Install from the lock file: `pnpm-lock.yaml` → `pnpm install --frozen-lockfile`; `package-lock.json` → `npm ci`; `yarn.lock` → `yarn install --immutable`; `bun.lockb`/`bun.lock` → `bun install --frozen-lockfile`; `Cargo.lock` alone → none; `uv.lock` → `uv sync`; `poetry.lock` → `poetry install`.
- Checks: `package.json` scripts named `lint`, `typecheck`, `check`, `test` (in that order) → `<pm> run <name>` (`<pm>` from the lock file, else `npm`); `Cargo.toml` → `cargo test`, plus `cargo clippy -- -D warnings` when `clippy.toml` or `.clippy.toml` exists; a `Makefile` target `test`, `lint` or `check` → `make <target>`; `pyproject.toml` with `[tool.pytest` → `pytest`. None found: `checks: []`, `no_tests: true`.
- Parts: `pnpm-workspace.yaml` globs, `package.json` `workspaces`, `Cargo.toml` `[workspace] members`, expanded over `paths`; each part's checks from its own manifest (`pnpm --filter <name> run <script>`, `npm run <script> -w <path>`, `cargo test -p <name>`). The whole repository's checks are then only its root scripts.
- PR template: the first of `.github/pull_request_template.md`, `.github/PULL_REQUEST_TEMPLATE.md`, `docs/pull_request_template.md`, `pull_request_template.md`.
- Reviewers: `Codeowners` when a CODEOWNERS file exists, else `None`.

- [ ] **Step 1:** Red tests from `setup-cases.json` (one test that walks every case, plus named ones): `a_pnpm_repository`; `an_npm_repository_with_no_lock_file`; `a_cargo_workspace_has_parts`; `a_pnpm_monorepo_has_parts_with_filtered_checks`; `a_repository_with_no_tests_says_so`; `a_makefile_gives_its_targets`; `the_gaps_name_the_dev_server_and_missing_checks`.
- [ ] **Step 2:** `cargo nextest run -p jarvis-engine --lib setup_detect` fails.
- [ ] **Step 3:** Implement (TOML and YAML: the crates the engine already has; else a minimal reader of the named keys, documented as such).
- [ ] **Step 4:** Pass. **Step 5:** Commit `feat(engine): detect a repository's setup from its files`.

### Task 3: Reading the clone and the setup call

**Files:**
- Create: `engine/src/run/setup.rs`, `engine/prompts/setup.md`
- Modify: `engine/src/run/mod.rs` (the order), `engine/src/domain/run_rules.rs` (`Work::ReadSetup { repo }`, `RunOutcome::SetupRead { repo, outcome: Result<SetupProposal, String> }`, their exhaustive matches)
- Test: `engine/tests/run_setup.rs` (a new test binary), `engine/src/run/setup.rs` tests

**Interfaces:**
- Consumes: Task 2's `READ_FILES`, `detect`, `gaps`; the helper's `Read` and `Clones` frames; the rater's call path (`run/rate.rs`: `collect`, the `AgentCall` of `cli_agent.rs`).
- Produces: the job of `Work::ReadSetup`: on the first host that holds the clone, list its tracked paths (`git ls-files`, through `exec`), read `READ_FILES` (≤ 256 KiB each), `detect`, then, when `gaps` is not empty, one `-p` call (F6's argv: `--tools Read,Glob,Grep`, `--permission-mode dontAsk`, `--setting-sources ""`, the model and effort of the repository's rater, prompt on stdin, `--json-schema` of the gaps) whose `structured_output` fills those rows as `Proposed`. A call that fails or returns a value `Command::parse` refuses leaves the row empty ("set this or leave it"); the proposal still lands. It is a one-shot call (§10 rule 9: not counted in "agents at once"); it waits for the usage window as a rating does; under the write guard it runs.
- `engine/prompts/setup.md`: one paragraph: the repository, the facts found, the gaps, "read only, change nothing", and the schema's meaning.

- [ ] **Step 1:** Red tests (`run_setup.rs`, on a temporary git repository and `fake-claude`): `a_clone_with_a_lock_file_and_scripts_is_read`; `the_call_runs_only_for_gaps`; `a_refused_command_from_the_call_leaves_the_row_empty`; `a_failed_call_still_gives_the_proposal`; `a_host_down_waits`.
- [ ] **Step 2:** `cargo nextest run -p jarvis-engine -E 'binary(run_setup)' --lib setup` fails.
- [ ] **Step 3:** Implement. **Step 4:** Pass. **Step 5:** Commit `feat(engine): read a clone's setup, one call for the gaps`.

### Task 4: Connected repositories, the setup card and the hold

**Files:**
- Create: `engine/src/domain/setup_card.rs`
- Modify: `engine/src/domain/run_rules.rs` (connect on a first Item; the outcome of `SetupRead`), `engine/src/domain/dispatch.rs` (the hold), `engine/src/domain/answers.rs` (the answer), `fixtures/hud-lines.json` (`waitsForTheSetup`: `waits for the repository's setup`), `fixtures/samples/question-choice-setup.json`
- Test: `engine/src/domain/run_rules/tests/setup.rs`, `engine/src/protocol/gate.rs` tests
- Modify: `docs/hud-contract.md`, the skill's glossary

**Interfaces:**
- Consumes: Task 1's `RepoEntry`, `SetupState`, `is_confirmed`; Task 3's `Work::ReadSetup`.
- Produces:
  - Connect: an Item of a repository with no `RepoEntry` adds one (`Unset`) and sends `Work::ReadSetup` in the same patch (state `Reading`). A `repoSetup` doc for a repository with no entry connects it the same way (the "Set up" button of Task 14 sends an empty doc).
  - `SetupRead` → `Proposed` and a `choice` Question, id `setup-<repo with / as ->`, text `How Jarvis works in <repo>`, options exactly `["Looks right", "Edit"]`, recommended `Looks right`, with a `setup` block (`{ repo, rows: [{ name, value, source, file }], noTests }`, exported, in Task 1's row 7). A failed read → the entry stays `Unset`, one line `could not read the setup of <repo>: <reason>`, and the card shows the defaults with every row "set this or leave it".
  - "Looks right" → `Confirmed`, the proposal becomes a layer (Task 1). "Edit" → no change; the card stays open (the HUD opens Settings). A taken `repoSetup` doc of a `Proposed` repository confirms it too and supersedes the card (note `confirmed in Settings`).
  - The hold: `dispatch` gives an Item of a repository that is not `Confirmed` the `next` line `waits for the repository's setup` and starts nothing (no rating hold: the rating may run).
  - D4: a remote device may answer the card (no `admit` rule).
- A store of schema 5 with a live Run (Task 6's migration) gives each repository of its Items an entry `Unset` and a read on the first Board commit; an Item with a live Worker keeps it.

- [ ] **Step 1:** Red tests in `run_rules/tests/setup.rs`: `a_first_item_connects_its_repository_and_reads_it`; `a_read_setup_asks_the_card_once`; `looks_right_confirms_and_the_item_starts`; `a_start_waits_for_the_setup`; `edit_changes_nothing`; `a_settings_doc_confirms_and_supersedes_the_card`; `a_failed_read_is_one_line_and_the_card_shows_defaults`; `an_item_with_a_live_worker_keeps_it_while_its_repository_waits`; in `gate.rs`: `a_remote_looks_right_is_let_through`.
- [ ] **Step 2:** `cargo nextest run -p jarvis-engine --lib run_rules --lib dispatch --lib answers --lib protocol` fails on them.
- [ ] **Step 3:** Implement. **Step 4:** Pass. **Step 5:** Commit `feat(engine): a repository is confirmed before its first start`.

### Task 5: The setup drives the engine (readers switch)

**Files:**
- Modify (each reader the 2026-11-18 code map names; the brief carries the map): `engine/src/domain/dispatch.rs` (`dev_server`, `dev_server_ports`, `start_port`, `runs_a_dev_server`, `checks_design`, `takes_the_design_route`, `workflow_of`), `engine/src/domain/repo_asks.rs` (`ReviewersFrom`), `engine/src/domain/rating.rs` (`RatingRules`, `CopilotRule`, `CherryPickRule`, `rating_fields`, `project_rules`), `engine/src/domain/worker.rs` (`extras_text` → the setup's `instructions` and `files_to_copy` line; `reviewers_text`), `engine/src/domain/handoff.rs`, `engine/src/domain/board.rs` (`StatusWords::of_workflow` → the setup's `board_words`, with `review` settable), `engine/src/domain/hold.rs` (`moves_cards`), `engine/src/domain/pr_merge.rs` (`method_word`; `merge_ask` false: today's "merge when ready" without the card), `engine/src/domain/planner.rs` (`plan_when`), `engine/src/domain/commands.rs`, `engine/src/run/{start,poll,queue,workers,mod,plan_review,qa}.rs` (`RunFacts.workflow`, `FillPlace.workflow`, `Rater.workflows`)
- Test: the module tests of each file; `engine/tests/{run_workers,run_rate,run_poll}.rs`

**Interfaces:**
- Consumes: Task 1's `setup_of` / `ResolvedSetup`.
- Produces: every function above takes `&ResolvedSetup` (or the one row it needs) where it took the Workflow `Map`. `tracks` becomes `["standard"]` plus `"hand-off"` when `hand_off` is set (§10 rule 1). Nothing reads `ProfileBook` any more except the store (Task 6 deletes it).

- [ ] **Step 1:** Red tests, one per row, in the reader's own module (names in the glossary's words): `the_dev_server_comes_from_the_setup`; `reviewers_come_from_the_setup`; `the_board_words_come_from_the_setup_and_in_review_is_settable`; `the_merge_method_comes_from_the_setup`; `merge_ask_off_merges_when_ready`; `plan_always_plans_every_item`; `plan_never_plans_unless_plan_first`; `the_hand_off_text_adds_the_hand_off_track`; `your_instructions_follow_the_implement_prompt`; `the_cherry_pick_rule_comes_from_the_setup`; `the_design_check_comes_from_the_setup`.
- [ ] **Step 2:** The named `--lib` modules fail on them.
- [ ] **Step 3:** Implement; rewrite the old tests that built a profile to build a setup.
- [ ] **Step 4:** Those pass; `-E 'binary(run_workers) or binary(run_rate) or binary(run_poll)'` pass.
- [ ] **Step 5:** Commit `refactor(engine): the repository's setup replaces the Workflow`.

### Task 6: Profiles go; store schema 6

**Files:**
- Delete: `engine/src/domain/profile.rs`, `engine/src/domain/workflow.rs`, `profiles/default.json` (and the `profiles/` folder), `fixtures/profiles/`, `fixtures/example-profiles/`, `fixtures/profile-cases.json`, `fixtures/port-cases/workflow.json`, `ui/src/components/ProfilesSection.tsx` (+ test), `ui/src/hooks/useProfileImport.ts`, `ui/src/transport/profileRules.ts`, `e2e-app/specs/profiles.e2e.mjs`
- Modify: `engine/src/store/mod.rs` (`SCHEMA` 6, `migrate_profiles_out`, `StoreFile.profiles` gone, `put_profile`/`remove_profile` gone), `engine/src/protocol/{request,event,mod,gate}.rs` (`profile.put`, `profile.remove`, snapshot `profiles` gone; row 7 hash), `engine/src/stdio/actor.rs`, `engine/src/run/mod.rs` (`RunStart.profiles`), `engine/src/domain/run.rs` (`Run.workflows` → `Run.repos: BTreeSet<String>`, serde alias for the old key that keeps the keys), `fixtures/build.mjs` and the fixture states (`profiles` key gone), `ui/src/model/workflows.ts` (deleted or cut to what `StartScreen` still needs), `ui/src/model/repoSettings.ts` (`repoRowsOf` from `repos`), `ui/src/components/{SettingsDialog,StartScreen,Header}.tsx`, `ui/src/App.tsx`, `ui/src/model/settings/{sections,view}.ts`, `ui/src/model/role.ts`, `ui/src/transport/fixture.ts`, `docs/hud-contract.md` ("Workflow profiles" section gone), `docs/dev-env.md`, the skill (Profile and Workflow rows gone)

**Interfaces:**
- Consumes: Task 5 (nothing reads a profile).
- Produces: `migrate_profiles_out(value) -> value`: drops `profiles`, renames `run.workflows` to `run.repos` (its keys), sets `schema` 6, logs one `tracing::info!`. The header's run line lists repositories, each with its setup state.

- [ ] **Step 1:** Red tests: in `store/mod.rs`, `a_schema_5_store_with_profiles_opens_without_them`, `a_live_run_keeps_its_repositories`, `a_schema_1_store_still_opens` (the chain); in `protocol`, `profile_frames_are_unknown_requests`; ui: `Header.test.tsx` `the_run_line_lists_repositories`.
- [ ] **Step 2:** They fail.
- [ ] **Step 3:** Implement; delete what clippy, tsc and eslint then report unused.
- [ ] **Step 4:** `cargo nextest run -p jarvis-engine --lib store --lib protocol --lib run`; `node --test fixtures/fixtures.test.js`; `npm --prefix ui run check`.
- [ ] **Step 5:** Commit `refactor: profiles are gone; each repository is set up again` (the body says what was removed and why, Principal-engineer rule).

## Part B: the engine owns checks and every code host write

### Task 7: The helper runs a repository command

**Files:**
- Create: `engine/src/helper/command.rs`, `engine/src/helper/shell_path.rs`
- Modify: `engine/src/host/protocol.rs` (`HelperRequest::Command`, `HELPER_PROTOCOL` 5), `engine/src/helper/mod.rs`, `engine/src/helper/probe.rs` (the interactive `PATH` at `hello`), `engine/src/helper/exec.rs` (shared kill and tail code), `engine/Cargo.toml` (`0.5.0`), `engine/src/host/wsl.rs` (the version pin), `Cargo.lock`
- Test: the two new modules' tests; `engine/tests/helper.rs` (or the existing helper test binary)

**Interfaces:**
- Consumes: F7, F10.
- Produces:
  - `HelperRequest::Command { id, argv: Vec<String>, cwd: String, timeout_ms: u64 }` → the existing `Out`-less reply `Exit { code, signal, timed_out, stderr_tail }` plus `tail: String` (the last 16 KiB of stdout and stderr interleaved as read). `cwd` must be inside a scanned clone (`inside_a_clone`), else refused as `Exec` is. No shell. `argv[0]` is resolved on the helper's command `PATH` (below) to an absolute path before the spawn; on Windows each `PATHEXT` extension is tried (F7). Not found: `Exit { code: None, … }` with `stderr_tail` `<program> not found on this machine's PATH`. The timeout and a cancel kill the process group as `exec` does.
  - `shell_path::interactive_path(shell: &Path) -> Option<OsString>`: runs `<shell> -ilc 'printf "\n__JARVIS_PATH__%s__JARVIS_END__\n" "$PATH"'` with a 10 s timeout and stdin closed, and takes the text between the markers (F10: `.bashrc` prints first). The helper reads it once at `hello` on a POSIX host (`$SHELL`, else `/bin/sh`); the command `PATH` is that value, else the helper's own `PATH`. Windows: the helper's own `PATH`.
- `docs/hud-contract.md` does not change (helper frames are not the HUD's); `docs/dev-env.md` gains the PATH rule.

- [ ] **Step 1:** Red tests: `a_command_runs_in_the_worktree_and_returns_its_code_and_tail`; `a_command_outside_a_clone_is_refused`; `a_program_not_on_path_says_so`; `a_timeout_kills_the_group_and_says_timed_out`; `only_the_last_16_kib_travels`; `the_interactive_path_is_read_between_the_markers` (a fake shell script that prints noise first); `a_shell_that_hangs_gives_no_path`; `#[cfg(windows)] a_cmd_file_is_found_through_pathext`.
- [ ] **Step 2:** `cargo nextest run -p jarvis-engine --lib helper --lib host` fails.
- [ ] **Step 3:** Implement; bump the two versions.
- [ ] **Step 4:** Pass. **Step 5:** Commit `feat(helper): run a repository command in a worktree (helper 5, engine 0.5.0)`.

### Task 8: The agent's session: no push, no `gh`, a new last-line contract

**Files:**
- Modify: `engine/src/domain/cli_agent.rs` (`session_settings`), `engine/src/domain/worker.rs` (`start_argv`, `resume_argv`, `resume_copy_argv`, `WorkerResult`, `WorkerInput`, `worker_prompt`, `resume_text`, `fork_resume_text`), `engine/src/domain/relay.rs` (`relay_argv`, `with_settings`), `engine/src/domain/pr_merge.rs` (`cherry_pick_prompt`), `engine/prompts/worker.md`, `engine/prompts/cherry-pick.md`, `fixtures/port-cases/worker-result.json`
- Modify: `engine/src/run/workers.rs` (the empty `gh` folder: `<data folder>/empty-gh`, made once per host, its path in the env), `docs/hud-contract.md` (the Worker's last-line contract)
- Test: the module tests; `engine/tests/run_workers.rs`

**Interfaces:**
- Consumes: F1, F2, F8, F9; Task 1's `ResolvedSetup` (`pr_template`, `files_to_copy`, `instructions`).
- Produces:
  - `session_settings(tier, lock: &SessionLock) -> String`: today's env plus `GIT_CONFIG_COUNT=2`, `GIT_CONFIG_KEY_0`/`_1` = `url.jarvis-no-push://blocked/.pushInsteadOf`, `GIT_CONFIG_VALUE_0` = `git@github.com:`, `GIT_CONFIG_VALUE_1` = `https://github.com/`, `GH_CONFIG_DIR` = the empty folder, `GH_TOKEN` = `""`, `GITHUB_TOKEN` = `""`; and `permissions.deny` = `["Bash(git push:*)", "Bash(gh pr:*)", "Bash(gh issue:*)", "Bash(gh api:*)", "Bash(gh repo:*)"]`. A user's `GIT_CONFIG_COUNT` already in the env is not merged: the lock wins and the call logs it.
  - Every argv that starts or resumes a session carries `--settings` with that text: `start_argv`, `resume_argv` (gains `--settings`), `resume_copy_argv`, `relay_argv`, the cherry-pick start.
  - `WorkerResult`: `Ready { sha, text }` (`READY: <sha>`; `text` is the last message above that line: its first line `Title: <title>`, the rest the PR body), `Qa { url, sha, text }` (as today, with the same `text`), `Fixed { sha, replies: Vec<(ThreadKey, String)> }` (`FIXED: <sha>`; each reply block is a line `Reply <key>:` and the text up to the next block), `Question`, `Blocked`. `Pr { url, number }` and `PushRefused` are gone; a stored `PR:` or `BLOCKED: push refused` last line parses as `Blocked` with its text.
  - `worker.md`: the agent commits on its branch and never pushes, never opens a PR, never writes to GitHub and has no `gh` login; the issue's title, body, comments and parent are in the prompt (`{issue}`, read by the engine with the rater's facts); the PR text follows `{pr_template}` (or a short default: what changed, why, how it was tested); `{files_to_copy}` and `{instructions}` lines; the agent's own review stays (P2 replaces it); the last line is `QA:` (port given) or `READY:`; a `fix:` message carries the facts and the thread keys; it ends with `FIXED:` and one `Reply <key>:` block per thread it answers.
- `cherry-pick.md`: the same rules; it ends `READY: <sha>` with the PR text.

- [ ] **Step 1:** Red tests: `every_session_argv_carries_the_push_lock` (start, resume, resume copy, relay, cherry-pick: each holds `--settings` with `jarvis-no-push` and `GH_CONFIG_DIR`); `the_lock_blocks_a_push_in_a_real_git` (in `run_workers.rs`: a bare repository as origin, the lock's env on `git -C <wt> push` and `sh -c 'git push'`: both fail; `git fetch` works); `a_ready_line_gives_the_title_and_body`; `a_fixed_line_gives_the_replies_by_key`; `an_old_pr_line_reads_as_blocked`; `the_prompt_holds_the_issue_and_says_no_push`; `the_prompt_names_the_template_and_the_files_to_copy`.
- [ ] **Step 2:** `cargo nextest run -p jarvis-engine --lib worker --lib cli_agent --lib relay --lib pr_merge -E 'binary(run_workers)'` fails.
- [ ] **Step 3:** Implement. **Step 4:** Pass; `node --test fixtures/fixtures.test.js`.
- [ ] **Step 5:** Commit `feat(engine): the agent cannot push and has no gh login; a new last line`.

### Task 9: Jarvis runs the checks (step 8)

**Files:**
- Create: `engine/src/domain/checks.rs`, `engine/src/run/checks.rs`
- Modify: `engine/src/domain/run_rules.rs` (`Work::RunChecks`, `RunOutcome::ChecksRan`, the rule after a `Ready`/`Qa`/`Fixed` result), `engine/src/domain/commands.rs` (`retry` of a checks block), `engine/src/run/mod.rs`, `fixtures/hud-lines.json`
- Test: `checks.rs` tests, `engine/src/domain/run_rules/tests/checks.rs`, `engine/tests/run_checks.rs`

**Interfaces:**
- Consumes: Task 7's `Command` frame; Task 1's `ResolvedSetup` (`install`, `checks`, `parts`); Task 8's `WorkerResult::{Ready, Qa, Fixed}`.
- Produces:
  - `pub fn commands_for(setup: &ResolvedSetup, changed: &[String]) -> Vec<Command>`: `install` first when set; then the whole repository's checks; then, for each part whose `path` is a prefix (on `/` boundaries) of a changed path, its checks; each command once, in that order (§10 rule 10).
  - `changed` comes from `git diff --name-only --no-renames <merge-base of origin/HEAD>...HEAD` in the worktree (renames count both paths).
  - `Work::RunChecks { item, sha, round }` runs the commands one by one on the clone's host in the Worker's worktree (timeout per command: 20 min), stopping at the first fail. `RunOutcome::ChecksRan { item, sha, result: ChecksResult }`, `ChecksResult = Passed | Failed { command, code, tail } | NotRun(String)` (a program not found, a host down after the wait, a worktree gone).
  - Rule (§10 rule 6): `Passed` → the next step (QA card for a `Qa` result, else Task 10's publish). `Failed` → a fix round to the same session, text `fix: the check \`<command>\` failed at <sha> (exit <code>). Its last lines:\n<tail>` (the tail's last 120 lines); at most 3 rounds per Item per head chain; then one escalation when the Item has one left and the highest model allows it; then BLOCKED `checks still fail: <command>` with RETRY. `NotRun` → BLOCKED with its reason at once, no fix round. No checks set → the line `no checks set: nothing tested this change` and the next step; the MERGE? card's evidence gains "Nothing tested this change." when no checks and no dev server (§5.3).
  - `item.step = Some(FlowStep::Checks)` while they run; history lines `checks passed at <sha12>`, `check failed: <command> (round <n>)`.
  - The agent's result was at a SHA: a worktree whose `HEAD` is not that SHA, or with uncommitted changes, is a fix round "commit your work; HEAD is <x>, not <sha>" (counted).

- [ ] **Step 1:** Red tests in `checks.rs`: `install_then_the_whole_then_the_touched_parts`; `a_path_in_no_part_runs_only_the_whole`; `nested_parts_both_run`; `a_rename_counts_both_parts`; `each_command_runs_once`. In `run_rules/tests/checks.rs`: `ready_runs_the_checks`; `a_fail_is_a_fix_round_with_the_tail`; `a_pass_after_a_fix_goes_on`; `three_fails_escalate_once_then_block`; `a_program_not_found_blocks_at_once`; `no_checks_says_nothing_tested_and_goes_on`; `retry_after_a_block_runs_the_checks_again`; `under_the_guard_checks_still_run`. In `run_checks.rs` (temp git repo, real `sh` scripts as checks): `a_failing_script_returns_its_tail`; `a_dirty_worktree_is_a_fix_round`.
- [ ] **Step 2:** They fail. **Step 3:** Implement. **Step 4:** Pass.
- [ ] **Step 5:** Commit `feat(engine): Jarvis runs the checks; a fail is a fix round`.

### Task 10: The engine publishes the branch (step 11)

**Files:**
- Create: `engine/src/domain/publish.rs`, `engine/src/run/publish.rs`, `engine/src/github/queries/{create_pull_request,pull_request_of_head,update_pull_request,repository_id}.graphql`
- Modify: `engine/src/github/pr.rs`, `engine/src/domain/run_rules.rs` (`Work::Push`, `Work::OpenPr`, `RunOutcome::{Pushed, PrOpened}`), `engine/src/domain/relay.rs` (the QA pass now leads to the publish, not to a relay that tells the agent to open the PR), `engine/src/run/writes.rs`, `testkit/src/github.rs` and `testkit/src/github/state/pulls.rs` (the four operations), `testkit/tests/fake_github.rs`
- Test: `publish.rs` tests, `engine/src/domain/run_rules/tests/publish.rs`, `engine/tests/run_publish.rs`, `e2e-app/specs/workers.e2e.mjs`, `e2e-app/specs/prs.e2e.mjs`

**Interfaces:**
- Consumes: F3, F4, F12; Task 8's `text` (title and body); Task 9's pass; the QA results (`relay.rs`).
- Produces:
  - `Work::Push { item, worktree, branch, expect: Option<String> }`: on the clone's host, in the worktree, `git push --porcelain origin HEAD:refs/heads/<branch>` (`--force-with-lease=<branch>:<expect>` only when a conflict round rebased); for an https `origin`, with `-c credential.helper= -c credential.helper=!<gh path> auth git-credential`. `branch` is the worktree's branch (`git rev-parse --abbrev-ref HEAD`). Env `GIT_TERMINAL_PROMPT=0`, `LC_ALL=C`, timeout 120 s. A refusal → BLOCKED `push refused: <git's last line>`.
  - `Work::OpenPr { item, branch, title, body }`: `repository_id` (kept per Run), then `pull_request_of_head(branch)`; an open PR found → that PR (no second create); else `create_pull_request` (ready, not draft). Body: the agent's text, then `## Manual QA` with the QA plan's results when QA ran. Then `request_reviews` (the setup's reviewers minus the user), then the card move to the board's review word when the repository has a board. `item.pr = Some(Pr::opened(number))`, the line `PR #<n> opened: <url>`, `item.step = Publish` until the PR is read.
  - Each write under the guard: `would push <branch>`, `would open a PR for <branch>`, `would request <logins>`, `would move to <word>`.
  - The cherry-pick Worker's `Ready` takes the same path onto its base branch.
- Fake GitHub: `CreatePullRequest` (adds an open PR for the head, or answers `UNPROCESSABLE` "A pull request already exists for <owner>:<branch>."), `PullRequestOfHead`, `UpdatePullRequest`, `RepositoryId`; all recorded.

- [ ] **Step 1:** Red tests in `publish.rs` / `run_rules/tests/publish.rs`: `checks_pass_then_push_then_open`; `qa_pass_then_publish`; `an_existing_pr_for_the_head_is_taken_not_made_again`; `a_restart_after_the_push_opens_the_pr_once`; `a_refused_push_blocks_with_gits_reason`; `reviewers_from_the_setup_minus_me`; `the_card_moves_to_the_review_word`; `under_the_guard_every_write_is_a_would_line`; `the_body_holds_the_qa_results`; `a_cherry_pick_ready_opens_onto_its_base`. In `run_publish.rs` (a bare repository as origin, `fake-github`): `the_branch_is_pushed_and_the_pr_is_made`; `an_https_origin_uses_gh_as_credential_helper` (argv check).
- [ ] **Step 2:** They fail. **Step 3:** Implement. **Step 4:** Pass; `cargo nextest run -p testkit`.
- [ ] **Step 5:** e2e: `workers.e2e.mjs` and `prs.e2e.mjs` expect `CreatePullRequest` and the review move in `fakeRecorded().mutations`; rebuild the debug shell; run both.
- [ ] **Step 6:** Commit `feat(engine): the engine pushes and opens the PR`.

### Task 11: Fix rounds with their facts; the engine answers (step 12)

**Files:**
- Modify: `engine/src/github/queries/pr_facts.graphql` (thread `id`, `path`, `line`, each comment's `body` and `author`, PR comments' `body`; check runs' `databaseId` and app slug), `engine/src/github/pr.rs` (`reply_to_thread`, `job_log_tail` via REST `GET /repos/{o}/{r}/actions/jobs/{id}/logs`, F11), `engine/src/domain/pr_facts.rs`, `engine/src/domain/follow.rs` (`fix_text` carries the facts; `Fix::Conflict` asks for a local merge or rebase), `engine/src/domain/run_rules.rs` (`Work::Reply`, `RunOutcome::Replied`; `Fixed` → checks → push → replies → re-request; `Pr.rounds`), `engine/src/run/writes.rs`, `testkit/src/github/state/pulls.rs` (`AddPullRequestReviewThreadReply`; job logs)
- Test: `follow.rs`, `pr_facts.rs`, `engine/src/domain/run_rules/tests/pr_reads.rs`, `engine/tests/run_poll.rs`, `e2e-app/specs/prs.e2e.mjs`, `prs-guard.e2e.mjs`

**Interfaces:**
- Consumes: Task 8's `Fixed { sha, replies }`; Tasks 9 and 10's checks and push.
- Produces:
  - `fix_text` for a review round: `fix: PR #<n> at <head12>. Open threads:` then per thread `[T<k>] <path>:<line> <author>: <first comment body>` and later comments indented, then PR comments after the last push `[C<k>] <author>: <body>`; each body cut to 2 000 characters; the key map `T<k> → thread id` is kept on the Item (engine-only) for the replies.
  - For red CI: per failing check `<name>: <conclusion>`, and for a GitHub Actions check the last 120 lines of its job's log; another app's check: its name and `detailsUrl` only.
  - A conflict round: "merge `origin/<base>` into your branch (or rebase when the setup says so), fix the conflicts, commit"; the push after it uses `expect` = the last pushed head.
  - `Fixed` → Task 9's checks → `Push` → one `Work::Reply { item, thread, body }` per reply whose key the map knows (an unknown key is a line `reply to an unknown thread <key> dropped`), each posted once (a reply line `replied on <path>:<line>` marks it; a restart sends only the unmarked) → today's `rerequest_step` for the reviewers whose threads got a reply.
  - `Pr.rounds` gains one `FixRound` per sent round (cause, the reviewer or check, then the head it was fixed at).
  - The agent reads nothing from GitHub: no `fix_text` says "read" or names `gh`.

- [ ] **Step 1:** Red tests: `a_review_round_carries_each_thread_and_its_key`; `a_red_actions_check_carries_its_log_tail`; `another_apps_check_carries_its_name_and_link`; `fixed_runs_checks_then_pushes_then_replies_then_rerequests`; `a_reply_is_posted_once_across_a_restart`; `an_unknown_reply_key_is_one_line`; `a_conflict_round_pushes_with_a_lease`; `each_round_is_listed_on_the_pr`; `under_the_guard_replies_are_would_lines`. `run_poll.rs`: `the_fake_records_one_reply_per_thread`.
- [ ] **Step 2:** They fail. **Step 3:** Implement. **Step 4:** Pass; `cargo nextest run -p testkit`.
- [ ] **Step 5:** e2e: `prs.e2e.mjs`: the review fix round of #21 shows `AddPullRequestReviewThreadReply` and a push; `prs-guard.e2e.mjs`: only "would" lines. Rebuild; run both.
- [ ] **Step 6:** Commit `feat(engine): fix rounds carry their facts; the engine pushes and answers`.

## Part C: the HUD

### Task 12: The setup card and HELD · SETUP (boards 3.5, 0.1, P1-A)

**Files:**
- Create: `ui/src/model/setupCard.ts` (+ test), `ui/src/components/SetupCard.tsx` (+ test)
- Modify: `ui/src/model/ask.ts` (`AskKind` `setup`, gold, urgency beside `start`), `ui/src/model/held.ts` (`HeldReason` `SETUP` from `waitsForTheSetup`), `ui/src/model/cell.ts`, `ui/src/components/QuestionCard.tsx`, `fixtures/build.mjs` (`parity()`: a repository `Proposed` with two HELD Items, one with `noTests`), `ui/e2e/parity.spec.ts` (`CARD_KIND_OF`, `STATE_ROWS`)

**Interfaces:** Consumes Task 4's Question `setup` block and the hud line. Produces `setupCard(question) -> SetupCard | null` (`{ repo, rows: { label, value, chip: "found" | "proposed" | "default" | "set this or leave it", file? }[], noTests, waiting: number }`), rows in board 3.5's order (D5 drops three); Edit opens Settings › Repositories › that repository › Setup; "Add a test setup as an Item" (`noTests`) sends a `request` doc of type `text` with the fixed words `Add a test setup to <repo>: a test runner, one test, and a check command.`

- [ ] **Step 1:** Red tests (vitest): `a_setup_question_is_a_gold_setup_card`; `rows_follow_board_3_5_and_carry_their_chips`; `no_tests_shows_the_gold_line_and_the_add_button`; `edit_opens_the_setup_tab`; `a_remote_tab_can_press_looks_right`; `an_item_waiting_for_its_setup_is_held_setup`.
- [ ] **Step 2:** They fail. **Step 3:** Implement from shared primitives (`.claude/rules/ui-components.md`). **Step 4:** Pass; `npm --prefix ui run check`.
- [ ] **Step 5:** Parity: screenshots at 1440×900, 1280×800, 390×844 of the card and the HELD · SETUP cell (`npx playwright test ui/e2e/parity.spec.ts`), compared with board P1-A and 3.5.
- [ ] **Step 6:** Commit `feat(ui): the setup card and the setup hold`.

### Task 13: WORKING · CHECKS and the PR view's fix rounds (boards 0.1, 6.4)

**Files:** Modify `ui/src/model/cell.ts` (`workingSub`: `CHECKS` when `item.step` is `checks`, `FIXING` for `fixRound`), `ui/src/model/prLines.ts` (the Checks line names "Jarvis runs the checks" while `step` is `checks`), `ui/src/components/NextMove.tsx` (the "Fix rounds · n" list of board 6.4: `round <n>: <cause> by <who> → fixed @ <head7>`), `fixtures/build.mjs` (an Item at `checks`; a PR with two rounds), `ui/e2e/parity.spec.ts`.

- [ ] **Step 1:** Red tests: `checks_shows_working_checks`; `a_fix_round_shows_working_fixing`; `the_pr_view_lists_its_rounds_as_board_6_4`. **Step 2:** Fail. **Step 3:** Implement. **Step 4:** Pass; `npm --prefix ui run check`.
- [ ] **Step 5:** Parity screenshots (three sizes) of the cell and the PR view, compared with boards 0.1 and 6.4.
- [ ] **Step 6:** Commit `feat(ui): working · checks and the fix rounds`.

### Task 14: Settings, Repositories: the Setup tab (boards 3.11, 3.12, P1-T-B)

**Files:**
- Create: `ui/src/components/settings/SetupTab.tsx` (+ test), `ui/src/model/settings/setupRows.ts` (+ test)
- Modify: `ui/src/components/RepositoriesSection.tsx` (the five tabs of board 3.11: Setup and Models live, Machines, Flows and Permissions dim with "later"; today's rater and model rows go to Models; the six follow and merge rules fold under Setup, "Follow and merge"), `ui/src/model/settings/{sections,settings,draft,apply,rows}.ts` (the `repoSetup` doc; sources DEFAULT, FOUND, PROPOSED, SET HERE), `ui/src/model/repoSettings.ts`, `ui/src/transport/settingsRules.ts`, `fixtures/build.mjs`, `ui/e2e/parity.spec.ts`, `e2e-app/specs/repo-settings.e2e.mjs`

**Interfaces:** Consumes the snapshot's `repos`. Produces: one row per `RepoSetup` field in the order of board P1-T-B (Install, Checks, Dev server, Reviewers, Merge with the "Ask me before each merge" switch, Plan, Your instructions; folded: Parts, Files to copy, PR template, Board words, Cherry-pick, Design check, Hand-off, Follow and merge); a command field refuses what `Command::parse` refuses (the same rule in TS, from `fixtures/setup-cases.json`'s refused list); each row waits for Apply and has Reset (null). "+ Connect a repository" lists the found clones that are not connected, each with Set up (acts at once: an empty `repoSetup` doc).

- [ ] **Step 1:** Red tests: `every_setup_row_shows_its_value_and_source`; `a_command_with_a_quote_is_refused_before_apply`; `reset_stages_null`; `connect_lists_found_clones_with_set_up`; `three_tabs_are_dim_and_say_later`; `the_models_tab_holds_the_rater_and_model_rows`; `profiles_are_not_in_the_rail`.
- [ ] **Step 2:** Fail. **Step 3:** Implement. **Step 4:** Pass; `npm --prefix ui run check`.
- [ ] **Step 5:** Parity screenshots (three sizes) of the Setup tab, compared with boards 3.11 and P1-T-B; e2e `repo-settings.e2e.mjs` sets a check command and sees it SET HERE after Apply. Rebuild; run it.
- [ ] **Step 6:** Commit `feat(ui): the Setup tab`.

### Task 15: The setup flow end to end on the fakes

**Files:** Create `e2e-app/specs/setup.e2e.mjs`; modify `e2e-app/scenarios.mjs`, `testkit` (a fake clone fixture with `package.json` and a lock file), `docs/dev-env.md` (the spec's line).

- [ ] **Step 1:** The spec: start a Run on the fake board; the cell is HELD · SETUP; the setup card shows Install and Checks FOUND; Looks right; the Item starts; the fake Worker ends `READY`; the check script fails once (a fake check that fails on its first run), the fake Worker gets the fix round and ends `READY` again; checks pass; the fake records the push to the bare origin and `CreatePullRequest`; the cell becomes PR · CI.
- [ ] **Step 2:** Rebuild the debug shell; run the spec until it passes. **Step 3:** Commit `test(e2e): the setup flow and the engine's PR`.

## Part D: the MVP's open items (D7)

### Task 16: Clean up covers what the MVP left out

**Files:** Modify `engine/src/domain/clean_up.rs` (ignored files the agent changed: `git status --porcelain=v1 --ignored=matching --untracked-files=all` minus the setup's `files_to_copy`; the Agent worktrees `gh-<n>-plan`, `-design`, `-cause` and a cherry-pick's; a down machine waits; `retry` sends a failed clean up again), `engine/src/domain/run_rules.rs`, `engine/src/domain/commands.rs`, `engine/src/run/workers.rs`; tests `clean_up.rs`, `run_rules/tests/clean_up.rs`, `engine/tests/run_workers.rs`.

- [ ] **Step 1:** Red tests: `an_ignored_file_the_agent_changed_is_not_pushed`; `a_copied_file_is_not_counted`; `an_agents_worktree_is_cleaned_up_after_the_merge`; `a_cherry_picks_worktree_is_cleaned_up`; `a_down_machine_waits_instead_of_failing`; `retry_sends_a_failed_clean_up_again`.
- [ ] **Step 2:** Fail. **Step 3:** Implement. **Step 4:** Pass. **Step 5:** Commit `feat(engine): clean up covers ignored files, Agents and cherry-picks`.

### Task 16b: Purge an agent's session log after 14 days

**Files:** Create `engine/src/domain/log_purge.rs`; modify `engine/src/host/protocol.rs` (`HelperRequest::Purge { session_id, cwd }`), `engine/src/helper/` (the transcript path rule of the `Transcript` frame, reused; `CLAUDE_CONFIG_DIR` honoured), `engine/src/domain/run_rules.rs` (`Work::PurgeLog`), `engine/src/run/workers.rs`; tests `log_purge.rs`, the helper's tests, `run_rules/tests/clean_up.rs`.

**Interfaces:** Consumes F13. Produces: 14 days after an Item's `cleaned up <name>` line (`LOG_DAYS = 14`), `Work::PurgeLog { item, session_ids, cwd }` per session the Item's Workers and Agents had; the helper deletes only `<config>/projects/<slug of cwd>/<session id>.jsonl` (and that session's own folder beside it, when there is one), refuses any id `is_claude_id` refuses, and removes the slug folder when it is then empty. A kept worktree (Keep) purges nothing. The line `purged the session logs of <name>`; under the guard `would purge …`. Checked at each Board commit after a restart.

- [ ] **Step 1:** Red tests: `a_log_is_purged_14_days_after_the_clean_up`; `a_kept_worktree_purges_nothing`; `the_helper_deletes_only_the_named_session_file`; `a_bad_session_id_is_refused`; `an_empty_slug_folder_is_removed`; `under_the_guard_it_is_a_would_line`.
- [ ] **Step 2:** Fail. **Step 3:** Implement (helper 5 and engine 0.5.0 already bumped in Task 7). **Step 4:** Pass. **Step 5:** Commit `feat(engine): purge an agent's session log 14 days after the clean up`.

## Part E: closing (controller)

### Task 17: Parity, review, CI, acceptance

**Files:** Create `docs/plans/2026-11-18-user-flow-p1-acceptance.md`.

- [ ] **Step 1:** A Fable judge (effort medium) compares the parity screenshots (1440×900, 1280×800, 390×844) and the built app's with boards 0.1, 0.2, 3.5, 3.11, 3.12, 6.4, 7.2 and the chosen P1 boards (P1-A, P1-T-B); fix wave; second pass.
- [ ] **Step 2:** The whole-branch review (the skill's final review); fix wave.
- [ ] **Step 3:** Push the branch; CI (full suite, every e2e spec, the `windows` job) green; fix at the root.
- [ ] **Step 4:** Real acceptance on the test repository (`JARVIS_ACCEPTANCE=workers`, no profile): the setup card shows FOUND rows and is confirmed; a planted check that fails once comes back as a fix round and passes; the PR is opened by the engine (the `createPullRequest` is the app's, the agent's transcript has no push); a push attempt by the agent is refused (its transcript shows `jarvis-no-push` or a denial); a review comment planted on the PR is fixed, pushed and answered by the engine; the MERGE? card merges; the real merge try (`acceptance-merge.e2e.mjs`). Record each with its evidence.
- [ ] **Step 5 [HUMAN]:** Show the user the screenshots beside the boards; stop before the merge to `main`.

---

## Self-review

- Spec §9.2 bullets → Tasks: setup detect/propose/confirm (2, 3, 4, 12), parts (2, 9), no tests (2, 9, 12), Setup tab with §10 rule 1's rows (1, 5, 14), profiles deleted (6), connected by first Item or Set up (4, 14), helper command (7), checks with the fix loop (9), session denies push and `gh` (8), push / PR / reviewers / in review (10), step 12 pushes, replies, re-requests (11); impact: helper and engine version (7), protocol (1), migration (6); done-when (17).
- §10 rule 6 (fix rounds → escalation → stop): Task 9; rule 7 (remote): Task 4 and 12; rule 9 (one-shot calls): Task 3; rule 10 (monorepo checks): Task 9.
