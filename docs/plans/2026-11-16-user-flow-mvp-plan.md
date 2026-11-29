# User flow MVP: the built-in flow, at defaults, on today's screen — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A fresh repository works with no profile and no worker skill: the agent implements from a built-in prompt, and the engine claims the issue, asks before the merge, and cleans up after it.

**Architecture:** No new screen and no new frame. The worker prompt loses every reference to a worker skill and to the claim. Three engine-owned steps are added in the existing shape (a pure rule in `engine/src/domain/`, a `Work` variant, a `RunOutcome`, history lines): the claim before a first start, a MERGE? ask on every ready head, and the clean up after a merge. The trust entry is written without a card, and reviewers default to CODEOWNERS.

**Tech Stack:** Rust (engine: `domain/`, `run/`, `github/`, `testkit/`), GraphQL (`engine/src/github/queries/`), React 19 + vitest (one HUD row removed), WebdriverIO e2e (`e2e-app/`).

**Spec:** `docs/design/2026-11-16-user-flow-design.md` (approved 2026-11-16): §9.1 (this phase), §10 rules 1, 3 and 7, §5.6 (MERGE?, clean up, "not pushed"), §6.1. Read it with this plan. The picture: <https://claude.ai/artifact/HtbWVw2mDJQ2YcLZ8csKpV> (boards 6.1, 6.2).

## Global Constraints

- **No protocol bump.** No exported (ts-rs) type and no doc comment of one changes. New fields are engine-only: `#[serde(default, skip_serializing_if = …)]` and `#[ts(skip)]`, as `item.route` and `item.plan` are. New types get no `TS` derive. `cargo nextest run -p jarvis-engine --lib protocol` must pass unchanged in every task.
- **No helper change.** Nothing under `engine/src/helper/` and not `engine/src/host/protocol.rs` (a change there forces an engine version bump). Every new host call is a `git` or `claude` argv through the existing `exec`.
- **No store schema bump.** A store written before this plan must open: a removed enum variant keeps a serde alias; open Questions of removed kinds still take their answers.
- **Today's words stay in code** (Run, Worker, Tier, gate). The renames of the design's §4 come in later phases. New UI text uses "agent" only where it is new text.
- **Profiles keep working** except `worker.skill`, which is ignored (§10 rule 1). `extras`, `devServer`, `reviewers`, `board`, `cherryPick`, `design` are untouched.
- **Under the write guard** a new write is a "would …" history line read through `guard::holds`, and no claim is sent for a start the guard holds.
- **TDD:** a red test first for every rule; a report says when a test went green without a red run.
- **Scoped retesting** (CLAUDE.md): fmt, clippy, and only the tests each task names. No `--workspace` run, no root `npm test` per task. Rebuild the debug shell before an e2e run.
- **Implementers** never push, never run a real `claude` or GitHub, never touch `~/.claude.json`. No organisation names.
- **Loop:** implementer → first review (Fable, effort medium) → fixes → re-review (Sonnet, only for a Critical or Important fix). Briefs: the two common files of Task 0, the task's section, these constraints, `docs/dev-env.md`, the skills `jarvis-app` and `rust-best-practices` (plus `domain-driven-design` for `domain/`).
- **Scope cuts of this phase** (each is a line in the acceptance record, not a bug): ignored files are not part of "not pushed"; no purge of session logs; no clean up of an Agent's worktree (`gh-<n>-plan`, `-design`, `-cause`) or of a cherry-pick's; no switch to turn the MERGE? ask off (it comes with the Setup tab in P1); "assigned to someone else: left out by default" belongs to the start card (P3).

## Review Focus

1. **The claim turns an Item into `resume`.** After the card moves to In Progress, the next board read must keep the Item with its Worker, in this Run and in a new Run. Task 5 pins both.
2. **A failed assign blocks work.** A token without the right or a refused mutation must be one history line, and the start goes on. Task 5 pins it.
3. **A repository with no reviewers or no CI never shows MERGE?, or "Merge now" merges a head that moved.** Task 7 pins the three: no review decision and no approval; zero checks; a head pushed after the answer asks again and merges nothing.
4. **Clean up removes work.** The pushed head missing locally, a failed `git` read, a host that is down, or a remote device answering Remove: each must keep the worktree. Task 8 pins each.
5. **An old store.** A stored `noSkill` restart, an open no-skill confirm, an open trust or reviewer card: the store opens, and the Item still starts. Tasks 3 and 6 pin them.

---

### Task 0: Facts, branch and briefs (controller)

**Files:**
- Create: `.superpowers/sdd/2026-11-16-user-flow-mvp/progress.md`, `implementer-common.md`, `reviewer-common.md`

- [ ] **Step 1:** Branch `feat/user-flow-mvp` from the latest `main`.
- [ ] **Step 2:** Check these facts on real tools, on the private test repository and a scratch clone only, and write each result into `progress.md` and into the briefs of the task it feeds:
  - (Task 5) `addAssigneesToAssignable` succeeds with the code host tool's default token scopes; the read that returns the user's node id (`viewer { id login }`); assigning a user who is already an assignee is not an error.
  - (Task 8) After `claude stop <id>` on a `--bg --worktree <name>` session: the branch's name (`worktree-<name>` expected), whether the worktree is locked, what `claude rm <id>` leaves when the worktree is clean and when it holds an untracked file, and that `git worktree remove --force --force <path>` then `git branch -D worktree-<name>` succeed from the clone.
- [ ] **Step 3:** Write the two common briefs from the 2026-11-15 plan's (`.superpowers/sdd/2026-11-15-native-app-4/`), with this plan's Global Constraints in place of that plan's.

### Task 1: The fake code host learns assign

**Files:**
- Modify: `testkit/src/github.rs` (the operation table), `testkit/src/github/state.rs` (the mutation match, `recorded`), `testkit/tests/fake_github.rs`

**Interfaces:** Produces: the fake answers the operation `AddAssignees` (variables `assignableId`, `assigneeIds`) by adding the login once to the issue's `assignees.nodes` in every served read (`ReadIssues`, `ReadRatingFacts`), records it in `GET /_fake/recorded` `.mutations`, and answers the operation `ViewerId` with `{ viewer: { id: "U_acme-demo", login: "acme-demo" } }`. Model: `CloseIssue` (`testkit/src/github/state/pulls.rs`), `link_blocker` in `state.rs`.

- [ ] **Step 1:** Red tests in `testkit/tests/fake_github.rs`: `an_assign_adds_the_login_once` (two `AddAssignees` calls for the same user leave one node, both recorded); `an_assign_shows_in_the_next_issue_read`; `the_viewer_id_is_served`.
- [ ] **Step 2:** `cargo nextest run -p testkit` fails on the three.
- [ ] **Step 3:** Implement; the three pass.
- [ ] **Step 4:** Commit `test(testkit): the fake code host takes an assign`.

### Task 2: An engine-only step on the Item

**Files:**
- Create: `engine/src/domain/flow_step.rs`
- Modify: `engine/src/domain/mod.rs`, `engine/src/domain/item.rs` (the field, beside `route` and `plan`), `engine/src/domain/carry.rs` (`keep_rating`, `keep_worker`), the two Item literals (`board.rs`, `request.rs`)
- Modify: `.claude/skills/jarvis-app/SKILL.md` (module map: `flow_step`)

**Interfaces:** Produces:
- `pub enum FlowStep { Claim, Plan, Implement, Qa, Follow, Merge, AfterMerge, CleanUp }`, serde `camelCase`, no `TS` derive. (`follow::Step` exists already; this is a different thing.)
- `Item.step: Option<FlowStep>`, engine-only (`#[serde(default, skip_serializing_if = "Option::is_none")]`, `#[ts(skip)]`).
- The carry keeps `step` wherever it keeps the Item's Worker (`keep_worker`) and drops it where it drops the Worker.

- [ ] **Step 1:** Red tests: in `item.rs`, `a_step_is_not_published` (an Item with `step: Some(FlowStep::Implement)` serialises through `to_wire`'s path with no `step` key in the TS-facing shape; and a stored Item without the key reads as `None`); in `carry.rs`, `a_kept_worker_keeps_its_step` and `a_dropped_item_has_no_step`.
- [ ] **Step 2:** `cargo nextest run -p jarvis-engine --lib item --lib carry` fails on the three.
- [ ] **Step 3:** Implement. Later tasks set the field; this task sets it nowhere.
- [ ] **Step 4:** The three pass, and `--lib protocol` passes unchanged.
- [ ] **Step 5:** Commit `feat(engine): an Item's flow step, engine-only`.

Tasks 1, 2 and 3 share no file and may run in parallel worktrees.

### Task 3: The built-in implement prompt; the no-skill path goes

**Files:**
- Modify: `engine/prompts/worker.md`, `engine/prompts/cherry-pick.md`
- Modify: `engine/src/domain/worker.rs` (`WorkerInput`, `worker_prompt`, `filled_start`, `resume_text`, `fork_resume_text`, the request paragraph, `WorkerResult`, `StartKind`, `no_skill_question`, `no_skill_of`), `engine/src/domain/answers.rs` (`take_no_skill`), `engine/src/domain/run_rules.rs` (the `WorkerResult::NoSkill` arm, `no_skill_open`, the confirm), `engine/src/domain/planner.rs` (the `StartKind::NoSkill` arm)
- Modify: `fixtures/port-cases/worker-result.json`; the tests the code map lists (`worker.rs` tests, `run_rules/tests/{results_and_commands,delivery,window,plan_start}.rs`, `engine/tests/run_workers.rs`)
- Modify: `docs/hud-contract.md` (the Worker's last-line contract), `.claude/skills/jarvis-app/SKILL.md` (`worker`, `skill`, `commands` rows; the Agent and Worker glossary rows)

**Interfaces:**
- Produces: `WorkerInput` without `how`; `worker_prompt(&WorkerInput) -> Result<String, TemplateError>` unchanged in signature; `StartKind` without `NoSkill`, with `#[serde(alias = "noSkill")]` on `First`; `WorkerResult` without `NoSkill` (`BLOCKED: no skill x` parses as `Blocked { reason: "no skill x" }`).
- Task 4 removes `FillPlace.skill` and the `WorkerSkill` plumbing; this task leaves that field in place and stops reading it for the prompt.

Exact text of the prompt (the file's other lines stay as they are):
- Line 1: `{how}` is replaced in the file by the fixed words `with your own plan: read the issue and the code, write a failing test first where the repository has tests, make the change, and run the repository's checks`.
- Line 3: "…answered the points where the worker skill asks." becomes "…answered the open points." The claim sentence is replaced by: "Jarvis already assigned the issue to the administrator and moved its card. Change no assignee, label or board field."
- Line 6: "(the claim and the PR link)" becomes "(the PR link)".
- Line 8: drop ", also when the worker skill says to".
- Line 12: drop "and stands in for one the worker skill does not have yet"; "stop before the step where the worker skill opens the PR" becomes "stop before you open the PR".
- Line 16: delete the sentence about `BLOCKED: no skill <name>`.
- The request paragraph (`worker.rs`, about line 801): "This work has no issue. Skip every issue and board step." replaces the sentence that names the claim and the worker skill.
- `resume_text` and `fork_resume_text`: "run the worker skill's resume steps first" becomes "read the branch's commits and the PR first".
- `cherry-pick.md` line 1: drop "as the worker skill does when it has a cherry-pick step".

- [ ] **Step 1:** Red tests (in `worker.rs` unless said):
  - `the_prompt_names_no_skill_and_no_claim_step`: a filled first start contains neither "worker skill" nor "claim the issue", contains "write a failing test first", and contains "Change no assignee, label or board field."
  - `extras_still_follow_the_prompt`: a Workflow with one `extras` line has that line in the prompt.
  - `a_no_skill_line_is_a_plain_block`: `WorkerResult::parse("BLOCKED: no skill fix-issue")` is `Blocked` with that reason; the port case in `worker-result.json` says `kind: "blocked"`.
  - `a_stored_no_skill_start_reads_as_a_first_start`: `serde_json::from_str::<StartKind>("\"noSkill\"")` (the stored form; check the variant's real tag in `item.rs` first) is `StartKind::First`.
  - in `run_rules/tests/results_and_commands.rs`: `a_no_skill_block_takes_the_blocked_path` (the outcome of that last line is the same patch a `BLOCKED: x` gives, with no Question asked); `an_answer_to_an_old_no_skill_confirm_is_superseded` (a state that still holds the confirm takes its answer with the note `superseded` and the Item is not started twice).
- [ ] **Step 2:** `cargo nextest run -p jarvis-engine --lib worker --lib answers --lib run_rules --lib planner` fails on these.
- [ ] **Step 3:** Implement: edit the two prompt files; delete `NO_SKILL_SENTENCE`, `NO_SKILL_NOTE`, `NO_SKILL_LEAD`, `no_skill_question`, `no_skill_of`, `take_no_skill`, `no_skill_open` and the arms that used them; update or delete the old tests the code map lists (a test that only proved the no-skill confirm is deleted, not rewritten).
- [ ] **Step 4:** The module tests pass; `cargo nextest run -p jarvis-engine -E 'binary(run_workers)'` and `node --test fixtures/fixtures.test.js` pass; `--lib protocol` unchanged.
- [ ] **Step 5:** Commit `feat(engine): the built-in implement prompt; the no-skill confirm is gone`.

### Task 4: The worker-skill plumbing goes

**Files:**
- Modify: `engine/src/run/queue.rs` (`skill_name`, `read_skill`, `Rater::skill_of`, `Rater::known_skill`, `Rater.skills`), `engine/src/run/mod.rs` (`fill`), `engine/src/run/workers.rs` (`RunFacts.skill`, `FillPlace.skill`), `engine/src/domain/rating.rs` (`RatingInput.skill`, the `rater_line` call), `engine/src/domain/worker.rs` (`FillPlace`)
- Delete: `engine/src/domain/skill.rs` (and its `mod` line)
- Modify: `engine/tests/run_rate.rs` (the two skill tests go), `engine/tests/run_workers.rs` (`skill_profile`)
- Modify: `ui/src/model/workflows.ts` (the "Worker skill" fact row), `ui/src/model/workflows.test.ts`, `ui/src/components/ProfilesSection.test.tsx`, `ui/src/model/settings/sections.ts` (the help text that names the worker skill)
- Modify: `.claude/skills/jarvis-app/SKILL.md` (`skill`, `rating`, `run/queue`, `run/workers` rows)

**Interfaces:**
- Consumes: Task 3's prompt (no `{how}`).
- Produces: the rater's prompt holds, where the skill's line was, the fixed sentence `There is no worker skill. Its track rule: none. Its question step: none.` (today's exact no-skill line: check it against the code before the edit, so the rater prompt of a default-profile user is byte-identical and `rater_bench` is untouched). `profile.rs` still validates `worker.skill` as a key; nothing reads its value. Do not edit the doc mention in `engine/src/helper/read.rs`.

- [ ] **Step 1:** Red tests: in `rating.rs`, `the_rater_prompt_is_the_same_with_and_without_a_skill_in_the_profile` (two Workflows, one naming a skill, give the same prompt text); in `ui/src/model/workflows.test.ts`, `a_workflow_shows_no_worker_skill_row`.
- [ ] **Step 2:** `cargo nextest run -p jarvis-engine --lib rating --lib queue` and `(cd ui && npx vitest run src/model/workflows.test.ts src/components/ProfilesSection.test.tsx)` fail on them.
- [ ] **Step 3:** Implement; delete what clippy then reports as unused.
- [ ] **Step 4:** Those pass; `-E 'binary(run_rate) or binary(run_workers)'` pass; `npm --prefix ui run check` passes; `--lib protocol` unchanged.
- [ ] **Step 5:** Commit `refactor(engine): no worker skill is read any more`.

### Task 5: The engine claims the issue before a first start

**Files:**
- Create: `engine/src/domain/claim.rs`, `engine/src/github/queries/add_assignees.graphql`, `engine/src/github/queries/viewer_id.graphql`
- Modify: `engine/src/domain/mod.rs`, `engine/src/domain/dispatch.rs` (`dispatch_again`), `engine/src/domain/run_rules.rs` (`Work`, `RunOutcome`, the exhaustive matches, the outcome rule, the restart rule beside `follow_ups`), `engine/src/github/issue.rs` (`add_assignees`, `viewer_id`), `engine/src/run/writes.rs` (`assign`), `engine/src/run/poll.rs` (`PollWork`, the job, beside `move_to_done`), `engine/src/run/queue.rs` (the matches)
- Test: `engine/src/domain/run_rules/tests/` (a new `claim.rs`), `engine/tests/run_poll.rs`
- Modify: `e2e-app/specs/agents.e2e.mjs` (its ordered mutation names), `e2e-app/specs/workers.e2e.mjs`
- Modify: `docs/hud-contract.md` (history lines), `.claude/skills/jarvis-app/SKILL.md` (`claim` row; `dispatch`, `run/poll`, `github/issue` rows)

**Interfaces:**
- Consumes: Task 1's fake operations; Task 2's `FlowStep`.
- Produces:
  - `Work::Claim { item: ItemId }` (not a Worker's work: `runs_a_worker` false; never emitted under the write guard, so `held_by_the_guard` false).
  - `RunOutcome::Claimed { item: ItemId, login: String, assigned: Assigned, moved: Option<(String, HoldOutcome)> }` with `pub enum Assigned { Done, Already, Guarded, Failed(String) }`.
  - `claim.rs` (pure): `pub fn due(item: &Item, since: EpochMs) -> bool` (true when the Item has an issue number and no claim line since `since`), and the lines `assigned(login)` = `assigned <login>`, `already_assigned(login)` = `already assigned to <login>`, `would_assign(login)` = `would assign <login>`, `could_not_assign(login, reason)` = `could not assign <login>: <reason>`. A claim line is any of the four.
  - The card move reuses `pr_merge::moved_to`, `would_move_to`, `could_not_move_to` with the Workflow's `board.status.progress` word.

Rules:
- `dispatch_again` pushes `Work::Claim` in the same patch as the `Work::Dispatch` of a start, only when the start's kind is `StartKind::First`, the Item has an issue (not a request Item), `claim::due(item, run.began_at)`, and the start is not held by the guard. It sets `item.step = Some(FlowStep::Implement)`.
- The poll's job (model: `move_to_done`): when the user's login is not among the issue's assignees, `add_assignees` with the user's node id (`viewer_id`, read once per Run and kept); then, only when the Workflow has a board and the scope has a card for the Item, `move_card` to the in-progress word. It updates the baseline as `move_to_done` does, so its own write does not wake the probe. It never removes an assignee.
- The outcome writes the lines and nothing else. No outcome blocks or delays the start.
- Restart: a resumed Board commit sends `Work::Claim` again for each Item whose first start's Worker is live and for which `claim::due` still holds.
- The carry: an Item with a live Worker keeps it over an In Progress row (today's `keep_worker` rule); a new Run that reads the claimed card as In Progress with no Worker and no PR starts it as a first start, not a `resume` on a branch. Check `board.rs` near the `Resume` classification: when the rule there already needs a branch or PR for `resume`, only the test is new.

- [ ] **Step 1:** Red tests in `run_rules/tests/claim.rs` (model: the `MoveDone` test at `pr_reads.rs` about line 3407; helpers `past_gate`, `apply_at`, `result`, `dispatches`, `lines_of`, `in_agents_context` in `support.rs`):
  - `a_first_start_claims_in_the_same_patch` (one `Work::Claim` beside the `Work::Dispatch`; `item.step` is `Implement`).
  - `an_escalation_a_restart_a_branch_start_and_an_agent_claim_nothing` (four cases, zero `Work::Claim`).
  - `a_request_item_claims_nothing`.
  - `under_the_guard_a_held_start_claims_nothing`.
  - `a_landed_claim_writes_its_lines` (`Assigned::Done` + a move gives `assigned acme-demo` and `moved to In Progress`; `Already` gives `already assigned to acme-demo`).
  - `a_failed_assign_is_one_line_and_the_start_goes_on` (`Assigned::Failed("Resource not accessible")` gives `could not assign acme-demo: Resource not accessible`; the Item's Worker and Class are unchanged; a second identical outcome adds no second line).
  - `a_retry_of_a_failed_start_does_not_claim_twice`.
  - `a_resumed_run_claims_again_only_what_has_no_line`.
  - `a_claimed_card_does_not_make_the_item_resume` (a `Changed` whose row reads In Progress keeps Class and Worker), and `a_new_run_starts_a_claimed_item_with_no_branch_as_a_first_start`.
- [ ] **Step 2:** Red tests in `engine/tests/run_poll.rs`: `the_claim_assigns_and_moves_the_card_once` (the fake records one `AddAssignees` and one status move; the next probe sends no `Changed` for it); `a_user_who_is_assigned_is_not_assigned_again`; `a_repository_with_no_board_moves_nothing`.
- [ ] **Step 3:** `cargo nextest run -p jarvis-engine --lib claim --lib dispatch --lib run_rules -E 'binary(run_poll)'` fails on these.
- [ ] **Step 4:** Implement. Add the two variants to every exhaustive match the compiler names.
- [ ] **Step 5:** Those pass, with `-E 'binary(run_resume)'`; `--lib protocol` unchanged.
- [ ] **Step 6:** e2e: in `agents.e2e.mjs` add `AddAssignees` and the status move to the expected mutation order; in `workers.e2e.mjs` assert that `fakeRecorded().mutations` holds one `AddAssignees` for #17 after the gate's Yes. Rebuild the debug shell; run both specs.
- [ ] **Step 7:** Commit `feat(engine): the engine claims an issue before its first start`.

### Task 6: Trust without a card; reviewers by default

**Files:**
- Modify: `engine/src/domain/repo_asks.rs` (`repo_read`, `waits_on_repo`, `trusted`, `trust_again`, `ReviewersFrom::of_workflow`, `asks_reviewer`), `engine/src/domain/run.rs` (`run.trusting`, beside `run.trusted`), `engine/src/domain/worker.rs` (`reviewers_text`)
- Test: the tests of `repo_asks.rs`, `worker.rs`, `engine/src/domain/run_rules/tests/`
- Modify: `e2e-app/specs/workers.e2e.mjs` (the trust ask), `e2e-app/specs/ssh-host.e2e.mjs`, `e2e-app/scenarios.mjs` (the trust and reviewer answerers of the acceptance specs)
- Modify: `docs/hud-contract.md` (`run.trusting`; the two Questions marked "old stores only"), `.claude/skills/jarvis-app/SKILL.md` (`repo_asks` row)

**Interfaces:** Produces:
- `run.trusting: BTreeSet<String>` (repositories whose trust write is in flight), engine-only, declared as `run.trusted` is.
- `repo_read` with an untrusted clone sends `Work::Trust { repo }` at once and adds the repository to `trusting`; `waits_on_repo` holds a repository that is in `trusting`; `trusted()` removes it. One automatic write per repository per Run: a write that fails, or a later `WorkerEvent::Untrusted`, asks today's trust `confirm` (the fallback keeps today's two re-ask paths from looping). Under the write guard: today's `trust_held` line, no write.
- `ReviewersFrom::of_workflow` maps `"ask"` and an absent key to `Codeowners`; `asks_reviewer` is false for every value; `reviewers_text` gives the empty text (so the prompt says "Request no reviewer.") when CODEOWNERS minus the user is empty and no stored reviewer answer exists. A stored answer of an old Run is still read. `take_repo_answer` and `is_reviewer` stay, for open cards of old stores.

- [ ] **Step 1:** Red tests: `an_untrusted_clone_is_trusted_without_a_question` (one `Work::Trust`, no Question, the repository in `trusting`); `a_start_waits_while_the_trust_is_written`; `a_failed_trust_write_asks_the_confirm_once`; `an_untrusted_start_after_the_write_asks_the_confirm`; `under_the_guard_no_trust_is_written`; `ask_reads_as_codeowners`; `no_codeowner_but_me_requests_no_reviewer`; `an_open_reviewer_card_of_an_old_store_still_takes_its_answer`.
- [ ] **Step 2:** `cargo nextest run -p jarvis-engine --lib repo_asks --lib worker --lib run_rules` fails on these.
- [ ] **Step 3:** Implement; rewrite the old tests that proved the two cards are asked.
- [ ] **Step 4:** Those pass; `--lib protocol` unchanged.
- [ ] **Step 5:** e2e: `workers.e2e.mjs`'s first step becomes "writes the trust entry without asking" (the fake config's `.claude.json` holds the key; no trust card was shown); fix `ssh-host.e2e.mjs` the same way. Rebuild the debug shell; run both.
- [ ] **Step 6:** Commit `feat(engine): no trust card and no reviewer card`.

### Task 7: MERGE? on every ready head

**Files:**
- Modify: `engine/src/domain/pr_merge.rs` (`MergeAsk`, `readiness`, a new choice builder), `engine/src/domain/follow.rs` (`merge_step`), `engine/src/domain/run_rules.rs` (`merge_asked`), `engine/src/domain/pr_facts.rs` (only if the zero-checks case needs a fact that is not there)
- Test: `pr_merge.rs` tests, `engine/src/domain/run_rules/tests/pr_reads.rs`
- Modify: `e2e-app/specs/prs.e2e.mjs`, `prs-guard.e2e.mjs`, `repo-settings.e2e.mjs`
- Modify: `docs/hud-contract.md` (the merge asks), `.claude/skills/jarvis-app/SKILL.md` (`pr_merge` row)

**Interfaces:** Produces:
- `MergeAsk::Confirm { only_check: bool, no_checks: bool }`.
- `readiness`: every path that returned `Ready` returns `Ask(MergeAsk::Confirm { .. })` unless the head is bound by a "Merge now" answer (then `Ready`, as today). Two new ready-to-ask cases: a PR with no review decision, no approval on the head and nobody awaited (`only_check: true`); and a PR whose check rollup is complete with zero checks (`no_checks: true`). Neither of the two is ever `Ready` without the bound head.
- `pub fn confirm_choice(pr: u32, head12: &str, method: MergeMethod, ask: &MergeAsk) -> Question`: a `choice` under the existing id `merge-<item id>-<head12>`, question `Merge #<p>?`, options exactly `["Merge now", "Wait"]`, recommended `Merge now`, evidence `All checks pass on <head12>. Method: <method>.` followed, when set, by `You are the only check.` and by `No checks ran.` (in that order, each its own sentence; with `no_checks` the first sentence reads `No conflict on <head12>. Method: <method>.`).
- "Merge now" binds the head through the existing `bound_head` / `merge_answer`; "Wait" asks nothing more on that head; a new head drops the open ask and asks again (`drop_open_asks`, `asked_on`: unchanged).
- Not changed: a cherry-pick PR keeps its own setting and `confirm`; the `missingApprovals` and no-review choices keep their texts; a remote device may answer.

- [ ] **Step 1:** Red tests in `pr_merge.rs`: `a_ready_pr_asks_before_it_merges`; `a_bound_head_is_ready`; `a_pr_with_no_reviewers_asks_and_says_you_are_the_only_check`; `a_pr_with_no_checks_asks_and_says_no_checks_ran`; `a_running_or_red_check_asks_nothing`; `the_confirm_choice_reads_as_written` (the exact question, options, recommendation and the three evidence forms above).
- [ ] **Step 2:** Red tests in `pr_reads.rs`: `merge_now_merges_at_the_asked_head` (the answer gives a `Work::ReadPr`, the next read a `Work::Merge` whose order carries that head); `wait_merges_nothing_and_asks_nothing_more_on_that_head`; `a_head_pushed_after_merge_now_is_not_merged` (a read of another head drops the bound ask, sends no `Work::Merge`, and asks again once that head is ready); `under_the_guard_merge_now_is_a_would_merge_line`. Update the existing tests that expected a merge with no ask (about fifteen uses of `merge_of(`): each answers the card first.
- [ ] **Step 3:** `cargo nextest run -p jarvis-engine --lib pr_merge --lib follow --lib run_rules --lib answers` fails on the new ones.
- [ ] **Step 4:** Implement.
- [ ] **Step 5:** Those pass; `--lib protocol` unchanged.
- [ ] **Step 6:** e2e: `prs.e2e.mjs`: #31 shows "Merge #31?" and merges only after "Merge now"; `prs-guard.e2e.mjs`: the "would merge" line comes after the answer; `repo-settings.e2e.mjs`: the `githubRules` case answers the card. Rebuild the debug shell; run the three.
- [ ] **Step 7:** Commit `feat(engine): every merge waits for the user's Merge now`.

### Task 8: Clean up after the merge

**Files:**
- Create: `engine/src/domain/clean_up.rs`
- Modify: `engine/src/domain/mod.rs`, `engine/src/domain/run_rules.rs` (`Work`, `RunOutcome`, `merge_follow_up`, the outcome rule, the restart rule), `engine/src/domain/answers.rs` (the answer), `engine/src/run/workers.rs` (the job, beside `stop_worker`; reads through `run/rate.rs::git_read`), `engine/src/run/mod.rs` (the order), `engine/src/protocol/gate.rs` (`admit`)
- Test: `clean_up.rs`, `engine/src/domain/run_rules/tests/` (a new `clean_up.rs`), `engine/tests/run_workers.rs`, `engine/src/protocol/gate.rs` tests
- Modify: `e2e-app/specs/prs.e2e.mjs`
- Modify: `docs/hud-contract.md` (the Question, the lines, the remote rule), `.claude/skills/jarvis-app/SKILL.md` (`clean_up` row; `protocol` gate note)

**Interfaces:**
- Consumes: Task 2's `FlowStep`; Task 0's facts about `claude rm` and the locked worktree.
- Produces:
  - `Work::CleanUp { item: ItemId, name: WorkerName, id: Option<String>, head: String, force: bool }` (a Worker's work: `runs_a_worker` true, `held_by_the_guard` true; the guard's line is `would clean up <name>`).
  - `RunOutcome::CleanedUp { item: ItemId, name: String, outcome: Result<CleanUp, String> }` with `pub enum CleanUp { Removed, NotPushed { files: Vec<String>, commits: u32 } }`.
  - `clean_up.rs` (pure): the fixed argvs `status_argv()` = `git status --porcelain=v1 --untracked-files=all`; `ahead_argv(head)` = `git rev-list --count <head>..HEAD` (`None` unless `head` is 40 hex characters); `remove_argv(worktree)` = `git worktree remove --force --force <worktree>`; `branch_argv(name)` = `git branch -D worktree-<name>`; `PRUNE_ARGV` = `git worktree prune`; `pub fn judge(status: &str, ahead: Option<u32>) -> CleanUp` (`Removed` only when the status text is empty and `ahead == Some(0)`; an unread `ahead` is `NotPushed` with `commits: 0` and the status lines); the lines `cleaned_up(name)` = `cleaned up <name>`, `kept(name)` = `kept the worktree of <name>`, `could_not(name, reason)` = `could not clean up <name>: <reason>`; `question(item, name, files, commits) -> Question`: a `choice` with id `clean-up-<item id>`, text `<name>'s worktree holds changes that are not in the PR. Keep or remove?`, options exactly `["Keep", "Remove"]`, recommended `Keep`, evidence: the first ten status lines, then `<n> commits not in <head12>` when `n > 0`.

Rules:
- `merge_follow_up` (an own PR's merge, not a cherry-pick's and not a "shown only" one) captures the Worker's name, id and `pr.head` before anything replaces `item.worker`, and sends `Work::CleanUp { force: false }`: directly when the Worker is not live, else as the `then` of its `Work::Stop`. It sets `item.step = Some(FlowStep::CleanUp)`.
- The job, on the clone's host: the two reads in the worktree. When either read fails, the outcome is `Err(reason)` and nothing is removed. `judge` says `NotPushed`: nothing is removed. `Removed` (or `force: true`): `claude rm <id>` when an id is known, `remove_argv` when the folder is still there, `branch_argv`, `PRUNE_ARGV`. A host that is down is waited for (`ready_host`), as a stop is.
- The outcome: `Removed` writes `cleaned up <name>` and clears `item.step`; `NotPushed` asks the Question (`notify`); `Err` writes `could not clean up <name>: <reason>` once per reason and removes nothing.
- The answer: "Keep" writes `kept the worktree of <name>`; "Remove" sends `Work::CleanUp { force: true }`; any other text is taken with the note `answer Keep or Remove` and asked again under `clean-up-<item id>-<k>`.
- Restart: a resumed Board commit sends the clean up again for an Item with a `MERGED` line since `run.beganAt` and no clean-up line and no open clean-up Question.
- Remote (§10 rule 7): `admit` refuses an `inbox.add` of an `answer` whose Question id starts with `clean-up-` and whose answer reads `Remove` in any case, with the reason `removing work that is not pushed is done at the desktop`.

- [ ] **Step 1:** Red tests in `clean_up.rs`: `a_clean_worktree_at_the_pushed_head_is_removed`; `an_untracked_file_is_not_pushed`; `a_commit_past_the_pushed_head_is_not_pushed`; `an_unread_head_is_never_removed`; `a_head_that_is_not_40_hex_gives_no_argv`; `the_question_reads_as_written`.
- [ ] **Step 2:** Red tests in `run_rules/tests/clean_up.rs`: `a_merge_cleans_up_after_the_stop`; `a_cherry_pick_merge_and_a_shown_only_merge_clean_up_nothing`; `not_pushed_asks_and_removes_nothing`; `keep_keeps`; `remove_forces_the_clean_up`; `a_failed_read_is_one_line_and_removes_nothing`; `under_the_guard_it_is_a_would_line`; `a_resumed_run_cleans_up_what_has_no_line`.
- [ ] **Step 3:** Red tests in `engine/tests/run_workers.rs`, on a real git clone with a worktree made by `git worktree add` (model: `worktree_with_a_change`): `a_merged_items_worktree_and_branch_are_removed`; `a_worktree_with_an_untracked_file_is_kept_and_asked`; `remove_deletes_it`. In `gate.rs`: `a_remote_remove_of_a_clean_up_is_refused`; `a_remote_keep_is_let_through`; `a_desktop_remove_is_let_through`.
- [ ] **Step 4:** `cargo nextest run -p jarvis-engine --lib clean_up --lib run_rules --lib answers --lib protocol -E 'binary(run_workers)'` fails on these.
- [ ] **Step 5:** Implement.
- [ ] **Step 6:** Those pass; `--lib protocol`'s bindings test unchanged.
- [ ] **Step 7:** e2e `prs.e2e.mjs`: after #31's merge, #21's history holds a clean-up line (on the fakes the clone is not a git repository, so the line is `could not clean up gh-21: …`; the spec pins that it is one line and that the Item is `done`). Rebuild the debug shell; run the spec.
- [ ] **Step 8:** Commit `feat(engine): clean up after the merge, never work that is not pushed`.

### Task 9: Acceptance and the merge (controller, with one [HUMAN] look)

**Files:**
- Create: `docs/plans/2026-11-16-user-flow-mvp-acceptance.md`
- Modify: `docs/design/2026-11-16-user-flow-design.md` only if a ruling of this plan changed what §9.1 says

- [ ] **Step 1:** The whole-branch review (Fable, effort medium), then the fix wave.
- [ ] **Step 2:** Push the branch; CI runs the full suite and every e2e spec. Fix what it finds at its root.
- [ ] **Step 3:** One real Run on the private test repository with no profile that matches it and no worker skill on the host (`JARVIS_ACCEPTANCE=workers`, Max starts 1). Record in the acceptance file, each with its evidence: the issue shows the user as assignee and its history line; the prompt's log line names no skill; no trust card and no reviewer card were asked; the PR opened; "Merge #<p>?" was asked and "Merge now" merged at that head; the worktree and the branch `worktree-<name>` are gone and the line `cleaned up <name>` is there. Then one Item with an untracked file planted in its worktree before the merge: the card asks, Keep keeps.
- [ ] **Step 4:** List the scope cuts of Global Constraints in the acceptance file as open for P1.
- [ ] **Step 5 [HUMAN], after Part 2 (Tasks 10 to 22):** The user looks at the HUD during one Item (the hive's states, the MERGE? card and the clean-up card, on the desktop and on the phone), with Task 22's parity table beside it, and says so. The user's ruling of 2026-11-16 moved this step: the screenshots of Steps 1 to 4 did not match the design canvas, so Part 2 comes first.
- [ ] **Step 6, after Step 5:** Open the PR `feat/user-flow-mvp` → `main`; merge it with a merge commit when CI is green. Update `.claude/skills/jarvis-app/SKILL.md` where a task missed a row.

---

## Part 2: parity with the design canvas (Tasks 10–22)

**Why:** the user looked at the MVP's screenshots on 2026-11-16 and ruled that the HUD must match the design canvas, in this phase and in every later one. Two decisions: (1) the protocol goes to 6, so the HUD gets the facts the boards show; (2) the whole state system of board 0.1 is built now, with the card colours of board 0.2.

**Goal:** every hive cell wears its board 0.1 state (colour, tint, ring, word, motion), every card wears its kind's colour, and the MERGE? and clean-up cards match boards 6.1 and 6.2.

**The boards** (copies from the canvas, the binding source): `.superpowers/sdd/2026-11-16-user-flow-mvp/boards/`. `o-states.dc.html` is 0.1, `o-states-use.dc.html` is 0.2, `flow.css` holds the shared styles (`.card.k-*`, `.chip.k-*`, `.btn.*`, the `st-*` motion), `s6-merge-card.dc.html` is 6.1, `s6-cleanup-new.dc.html` is 6.2, `s6-in-review.dc.html` is 6.4, `s6-after-merge.dc.html` is 6.5, `s5-permission.dc.html` is 5.10, `s7-phone-hud.dc.html` is 7.6. The dark part of a board is the HUD. The paper-coloured part is commentary. A "DECIDED" or "Approved as drawn" note is binding.

**Architecture:** one rule decides a cell's state (`ui/src/model/cell.ts`) and one rule decides a card's kind (`ui/src/model/ask.ts`). The look of both lives in `@theme` tokens and in two primitives (`HexCell`, `Card`). The engine publishes two optional fact blocks on a `choice` Question (`merge`, `cleanUp`); nothing else on the wire changes.

### Global Constraints of Part 2

Part 1's constraints stay, except where a line here says so.

- **Protocol 6, in Task 12 only.** Task 12 owns every change to an exported (ts-rs) type: the new `BINDINGS_BY_PROTOCOL` row `(6, …)` (row 5 is not edited), `PROTOCOL_VERSION = 6` in `engine/src/protocol/mod.rs` and in `ui/src/protocol/version.ts`, and the regenerated `ui/src/protocol/generated/`. This overrides Part 1's "No protocol bump" for Task 12 alone. In every other task `cargo nextest run -p jarvis-engine --lib protocol` passes unchanged.
- **No store schema bump.** A store written before this plan opens. Each new field is `#[serde(default, skip_serializing_if = "Option::is_none")]`. An open Question that has no fact block shows as today's plain card.
- **No helper change** (Part 1's rule). A new host read is a `git` argv through the existing `run/rate.rs::git_read`.
- **P1–P6 stay out.** Not in Part 2: "Always allow in this repository" and the allowed list (5.10), the plan card's fields (5.1), the step strip and its commands (5.14), PAUSE, batches and batch chips (0.2 e), the NEEDS YOU list (0.2 b, 7.6), the phone layout of 7.6, the fix-round list (6.4), the blocked card (`k-bk`) and the report card (`k-rp`), any rename of Run, Worker, Tier or gate in code.
- **The jarvis-app rules.** A look is built in a primitive of `ui/src/components/ui/` (with its test and its README line) before a screen uses it. A colour is a token in `ui/src/index.css` `@theme`: a primitive token, then a semantic one. No hex, no `rgb()`, no arbitrary colour utility in a component. The model names meanings, never colours. Sizes stay on Tailwind's default scales.
- **Parity is binding.** Every UI task (13 to 21) names the board it matches. Its acceptance holds two screenshots from `ui/e2e/parity.spec.ts`, at 1440×900 and at 390×844, compared with that board by the task's Fable reviewer. The reviewer's report lists each difference as "matches", "ruled" (with the ruling's number) or "wrong". A "wrong" is an Important finding.
- **Briefs:** the two common files of Task 0, the task's section, both Global Constraints, the Rulings below, `docs/dev-env.md`, and the skills `jarvis-app`, `design-system-patterns`, `tailwind-css`, `vercel-composition-patterns` and `vitest` for `ui/`; `rust-best-practices` and `domain-driven-design` for `engine/`.
- **Scoped retesting** as in Part 1. The UI gate of a task is the test files it names, then `npm --prefix ui run check`.

### Review Focus of Part 2

1. **Colour is never alone.** Every state has its word and its shape. Tasks 14 and 15 pin, for each state, the word, the ring kind and the accessible name. A reviewer rejects a state that only a colour tells apart.
2. **Reduced motion.** With `prefers-reduced-motion: reduce` no state animation runs, and the fill, the ring and the word still say the state. Tasks 15 and 16 pin it in `parity.spec.ts`.
3. **Contrast.** Every word colour reaches 4.5:1 on the field `#05090f`, on the cell `#0c1c2a` and on its own tint. Task 11 pins each pair in a test.
4. **A remote tab older than the engine, and a store older than the HUD.** The gateway closes a tab of protocol 5 with "reload" (unchanged code; Task 12 runs its tests). An open `merge-…` or `clean-up-…` Question with no fact block, a class or a Worker state the HUD does not know: each still shows (the plain gold card; the UNKNOWN cell). Tasks 14, 17 and 18 pin them.
5. **No P1–P6 creep.** A reviewer rejects any control, field or state from the "stay out" list, also when a board shows it.

### Rulings to make (Task 10)

Each point is open on the boards or collides with today's HUD. The controller rules each one before Task 11 and writes it into the ledger. The recommendation is what the tasks below assume.

- **R1, the wire shape.** Recommended: two optional fields on `Question::Choice` (`merge`, `cleanUp`), as a gate's `items` is on a `confirm`. Rejected: two new Question kinds, which need a new arm in every exhaustive match and an answer path of their own, for no gain in this phase.
- **R2, "Merge" or "Merge now".** Board 6.1's button reads "Merge". Recommended: the option on the wire stays `Merge now` (stored cards, the bound head, the e2e specs); the card's button shows `Merge` and sends `options[0]`.
- **R3, the Manual QA row when no QA ran.** Board 6.1 always shows it. Recommended: the row is absent when the Item has no passed QA plan; the card never says "passed" for a test nobody made.
- **R4, "Show the files" (6.2).** The board does not say what it opens. Recommended: the card shows the first three files; the link is always there and unfolds, in place, the worktree's folder and every file the Question carries (at most 50, then "and N more").
- **R5, the files in plain words.** Board: "orders/List.tsx · 14 lines", "scratch/notes.md · new file". Recommended: one more read, `git diff --numstat HEAD`, gives the line count; a file with no count reads "changed"; "deleted" and "renamed" for those; the commits line reads "N commits not in the PR".
- **R6, the history words (6.2).** Recommended: the HUD maps the engine's lines to the board's words (`ui/src/model/historyWords.ts`), with the leads pinned through `fixtures/hud-lines.json` as `waitsForASlot` is; the engine's lines stay, because its restart rules read them. Rejected: new engine lines, which need every marker to read two forms. "kept the session log for 14 days" is never shown: no purge exists (a scope cut of Part 1). "on <machine>" is shown only when the Item's Worker still names its host.
- **R7, which ask wins a cell.** Recommended, the most urgent first: PERMISSION, QUESTION, PLAN, QA, MERGE?, START?.
- **R8, PR · CI or ON OTHERS.** Board 0.1 says "Jarvis follows the PR" and "Waits for a reviewer or CI"; board 6.4 shows PR · CI while a check runs. Recommended: PR · CI when the checks gate reads `run`, or the move is Jarvis's or yours, or no move is read; else ON OTHERS with REVIEWER or CI by the move's owner (`prMoveOf`, the panel's rule, Task 14 fix).
- **R9, today's words with no state on board 0.1.** Recommended: REVIEW becomes PR · CI or ON OTHERS (R8). CHERRY-PICK loses its word and colour: the cell is the PR's or the Worker's state with a CP badge (boards 0.1 and 6.5). FAILED becomes BLOCKED. CHAINED, UMBRELLA and RESUME keep their words in the TODO look (group "Waits") until P3 reworks the classes. UNKNOWN stays, in the TODO look.
- **R10, the WORKING sub-words.** See "States today's engine cannot know". Recommended: PLANNING for an Agent of role `plan`; no sub-word for roles `cause` and `design`; FIXING for the Item's own Worker when the Item has a PR; BUILDING otherwise.
- **R11, HELD.** Recommended: NO FREE MACHINE for a start held for a slot, USAGE WINDOW for a start the usage window holds; every other hold (start cap, port, board read, trust write, dev server) stays TODO with its `next` line. PAUSED and its hatch are built in the primitive and shown in the parity gallery only: PAUSE is P3.
- **R12, MACHINE DOWN.** Recommended: an Item whose Worker is `working` on a host whose state is `unreachable`. An `out-of-date` host is not "down".
- **R13, the selected cell.** Board 0.1 draws none. Recommended: the state's ring stays; the selection is the word "selected" (today's third line) and a 1px outline in `--color-focus` outside the ring.
- **R14, sizes.** The boards draw cells at 72, 88 and 112 px. Recommended: today's 150×130 px cell and today's text scale stay; the sub-word is `text-xs` in the muted colour. The judge compares colour, shape, word and motion, not size.
- **R15, the phone's words.** Recommended: QUESTION → ASK and PERMISSION → ALLOW? (today's), MACHINE DOWN → DOWN, ON OTHERS → OTHERS, STARTING → STARTS; no sub-word on a phone cell except MERGE?'s "?".
- **R16, PLAN.** Recommended: only today's doubt card ("Start #n with this plan?") is a PLAN ask. Its body stays as it is; it wears violet.
- **R17, the card head.** Boards 0.2 (c), 5.10 and 6.5 disagree on the right side (an age, "Asked 09:31"). Recommended: "asked HH:MM" stays, in the kind's colour; only MERGE? shows the repository there (6.1) and the clean-up card "Clean up" (6.2). The label keeps today's subject (`questionSubject`) and "Question 2 of 3". The permission card loses its lock icon and its 4px left rule: board 5.10 has neither.
- **R18, board 0.2's other panes.** Recommended: (c) card heads and (d) the reactor's arcs by group are in. (b), (e) and (f) are P3 and P6. The reactor's core text stays today's.
- **R19, the PR view (6.4).** Recommended: the four lines are worded from today's gate words (no check counts on the wire); the fix-round list waits for P1; the big ring loses its dotted halo and its draw-in, which board 6.4 does not have; the next-move chip becomes a square chip.
- **R20, the free answer.** Boards 6.1 and 6.2 show none. Recommended: the MERGE? card and the clean-up card show no free answer and no "I need to clarify".
- **R21, START? under an old gate.** A gate with no `items` (an older engine's) marks no cell; its card still shows.

### The states of board 0.1

One row per state: what the board draws, and the rule in today's model that puts an Item there. The first rule that holds wins, in the order of `cellState` (Task 14). "Asks" are the Item's open Questions by kind (`ask.ts`). Ring widths are px at any cell size (`vector-effect: non-scaling-stroke`).

| State | Fill (tint) | Ring | Word, second word | Motion | Rule and the data it reads |
| --- | --- | --- | --- | --- | --- |
| START? | `#17130a` | gold `#f2b84b`, solid 2.4, glow 7 | gold `START?` | breathe 2.4 s | an open gate (`isGate`: a `confirm` with id `run-<k>`) whose `items` hold the Item's id |
| QUESTION | `#17130a` | gold, solid 2.4, glow 7 | gold `QUESTION` | breathe 2.4 s | any other open Question of the Item (`choice`, `confirm`, `text`, `attach`, a `qa` with no test; also the clean-up card and the old merge asks) |
| PERMISSION | `#17130a` | gold, dashed `6 4`, 2.4, glow 7 | gold `PERMISSION` | pulse 1.2 s | an open `permission` Question |
| PLAN | `#1a1330` | violet `#c39bff`, solid 2.4, glow 7 | violet `PLAN` | breathe 2.4 s | an open doubt card (`isPlanDoubt`) |
| QA | `#1f1008` | orange `#ff8c42`, solid 2.4, glow 7 | orange `QA` | breathe 2.4 s | an open `qa` Question with tests (`isQaCard`) |
| MERGE? | `#0c1f16` | green `#5be39a`, solid 2.4, glow 7 | green `MERGE?`, then a small green `?` | breathe 2.4 s | an open `choice` that carries `merge` (Task 12) |
| MACHINE DOWN | `#1a0d12` | red-dim `#b8434d`, dashed `6 4`, 1.4 | red `MACHINE` / `DOWN` on two lines | still | `worker.state` is `working`, and the host named by `worker.host` has `state.type` `unreachable` in the snapshot's `hosts` |
| BLOCKED | `#1a0d12` | red `#ff5a66`, solid 2.4 | red `BLOCKED` | flash once 600 ms on arrival, then still | `worker.state` is `blocked` or `failed`, or `class` is `blocked` |
| STARTING | cell `#0c1c2a` | cyan-dim `#2a8fb0`, 1.4 | cyan `STARTING` | fade 3 s | `isStarting(worker)`: `working` with no `host` |
| WORKING | cell `#0c1c2a` | cyan `#4fd8ff`, 1.4, and the orbit: `#c9f3ff`, 3, round caps, dash `38 262` of a path length 300 | cyan `WORKING`, then muted `PLANNING`, `BUILDING` or `FIXING` | orbit 6 s linear | `worker.state` is `working` with a `host`; the second word by R10 from `worker.role` and `pr` |
| PR · CI | cell `#0c1c2a` | none; a mini ring of four arcs, width 3 | cyan `PR · CI` above the arcs | crawl 1.5 s on a running arc (dash `3 2`) | `class` is `in-review` or `cherry-pick`, no live Worker, and R8's first case; reads `pr.gates` and the move's owner (`prMoveOf`) |
| ON OTHERS | cell `#0c1c2a` | cyan-dim `#2a8fb0`, 1.4 | cyan `ON OTHERS`, then muted `REVIEWER` or `CI` | still | the same classes, R8's second case |
| HELD | cell `#0c1c2a` | slate `#3a5266`, 1.4; PAUSED adds a hatch: 45° lines `#3a5266`, width 2, every 6 px, opacity .55 | muted `HELD`, then muted `NO FREE MACHINE`, `USAGE WINDOW` or `PAUSED` | still | `class` is `todo`, no Worker, and `next` is a slot or a window line (`held.ts`, Task 14) |
| TODO | cell `#0c1c2a` | none | muted `#8fa6ba` `TODO` | still | `class` is `todo` (also CHAINED, UMBRELLA, RESUME and UNKNOWN in this look, R9) |
| MERGED | cell `#0c1c2a` | green at 55 %, 1.4 | green-soft `#7fd3a5` `MERGED`, then a check mark, `#5be39a`, width 2 | the check sweeps once 800 ms on arrival, then still | `class` is `done` |
| SKIPPED | cell `#0c1c2a` | none | muted `SKIPPED`, struck by a 1px muted line | still | `class` is `skipped` |

Arc colours of the mini ring and the big ring: `ok` green `#5be39a`; `run` cyan `#4fd8ff` with the crawl; `wait` and `stale` slate `#3a5266`; `na` slate-deep `#24384a`; `red`, `conflict`, `changes` and `differs` red `#ff5a66`.

**States today's engine cannot know**, and what Part 2 does about each:

- **WORKING · CHECKS and WORKING · REVIEW.** The agent still runs its own checks and its own review (Part 1's stated trade-off). No fact tells the engine when. The smallest fact is the published step of an Item (`Item.step`, engine-only since Task 2), which P1 (engine-run Checks) and P2 (the Review step, "an exported step") make true. Part 2 never shows these two words. No task adds them.
- **HELD · PAUSED.** PAUSE is P3. Task 15 builds the look; no rule reaches it.
- **HELD · NO FREE MACHINE and USAGE WINDOW.** The engine knows both, but only as the Item's `next` line. No new field: Task 14 pins the window lines' leads in `fixtures/hud-lines.json` (an engine test beside `dispatch.rs`'s `waitsForASlot` pin) and reads them in `ui/src/model/held.ts`, as `ui/src/model/settings/holds.ts` reads the slot line today.
- **MACHINE DOWN before a start lands.** A starting Worker names no host, so the HUD cannot tell which machine it waits for; the cell stays STARTING. P3 ties a repository to its machines and can say it. No task adds it.
- **START? for one loose Item.** Today only a gate asks before a start. "Hold for my Yes" on Add work is P3.
- **PLAN for every plan.** Today the user sees a plan only when the reviewer doubts (R16). The plan card is P2.
- **MERGE? facts.** The size of the change is not read today. Task 12 adds `changedFiles`, `additions` and `deletions` to the PR read, and the QA round from the Item's `qa` Questions.

---

### Task 10: Rulings and briefs (controller)

**Files:**
- Modify: `.superpowers/sdd/2026-11-16-user-flow-mvp/progress.md`, `implementer-common.md`, `reviewer-common.md`

- [ ] **Step 1:** Rule R1 to R21 (a Fable adviser may take them, per the project's rule for by-eye decisions). Write each into the ledger as `Ruling 2-R<n>`. Where a ruling differs from the recommendation, correct the task text below before the task is dispatched.
- [ ] **Step 2:** Check one fact on the real code host tool, read-only, on the private test repository: a `pullRequest` query answers `changedFiles`, `additions` and `deletions` with the tool's default token. Write the result into the ledger and into Task 12's brief.
- [ ] **Step 3:** Add Part 2's Global Constraints, Review Focus and the states table to the two common briefs. The reviewer brief gets the parity rule: open the board's `.dc.html` file and the two screenshots, and list each difference.

### Task 11: The state tokens and the motion tokens

Matches: board 0.1 (colours, "Motion tokens", rule 5) and `flow.css` (`st-*`, `.card.k-*`).

**Files:**
- Modify: `ui/src/index.css` (`@theme` only, and the reduced-motion block's list), `ui/src/components/ui/README.md` (the Tokens section)
- Create: `ui/src/tokens.test.ts`

**Interfaces:** Produces these tokens. Later tasks use them; this task changes no component, so nothing looks different yet except the permission colour.

Primitives (new): `--color-green-tint: #0c1f16`, `--color-green-soft: #7fd3a5`, `--color-green-edge: #1d4430`, `--color-red-dim: #b8434d`, `--color-cyan-orbit: #c9f3ff`, `--color-slate-deep: #24384a`. Every other board colour is already a primitive with the board's value (`gold`, `gold-tint`, `violet`, `violet-tint`, `orange`, `orange-tint`, `red`, `red-tint`, `cyan`, `cyan-dim`, `slate`, `muted`, `hex`, `green`, `field`): the test pins each.

Semantic (new or changed), each a `var()` of a primitive:

| Token | Value |
| --- | --- |
| `--color-state-start`, `-start-tint` | gold, gold-tint |
| `--color-state-permission`, `-permission-tint` | gold, gold-tint (was cyan, cyan-tint) |
| `--color-state-plan`, `-plan-tint` | violet, violet-tint |
| `--color-state-merge`, `-merge-tint`, `-merge-edge` | green, green-tint, green-edge |
| `--color-state-merged` | green-soft (was green) |
| `--color-state-merged-ring` | `color-mix(in srgb, var(--color-green) 55%, transparent)` |
| `--color-state-pr` | cyan |
| `--color-state-others-ring` | cyan-dim |
| `--color-state-orbit` | cyan-orbit |
| `--color-state-held` | slate |
| `--color-state-down`, `-down-ring` | red, red-dim |
| `--color-gate-off` | slate-deep |

`--color-state-review*` and `--color-state-cherry-pick*` stay until Task 15 removes their last user.

Motion tokens (in `@theme`, with their keyframes):

| Token | Value | Keyframes |
| --- | --- | --- |
| `--animate-state-ring` | `state-ring 2.4s ease-in-out infinite` | opacity `.6` at 0 % and 100 %, `1` at 50 % |
| `--animate-state-ring-fast` | the same at `1.2s` | |
| `--animate-state-glow` | `state-glow 2.4s ease-in-out infinite` | opacity `0`, `.5` at 50 % |
| `--animate-state-glow-fast` | the same at `1.2s` | |
| `--animate-state-orbit` | `state-orbit 6s linear infinite` | `stroke-dashoffset` to `-300` |
| `--animate-state-crawl` | `state-crawl 1.5s linear infinite` | `stroke-dashoffset` to `-10` |
| `--animate-state-fade` | `state-fade 3s ease-in-out infinite` | opacity `.45`, `1` at 50 % |
| `--animate-state-flash` | `state-flash 600ms ease-out 1 both` | opacity `0` at 0 %, `.85` at 13 %, `0` at 100 % |
| `--animate-state-sweep` | `state-sweep 800ms ease-out 1 both` | `stroke-dashoffset` from `1` to `0` |
| `--animate-card-glow` | `card-glow 2.4s ease-in-out infinite` | `box-shadow` `0 0 0 0 transparent`, at 50 % `0 0 12px 0 var(--card-glow)` |
| `--animate-card-glow-fast` | the same at `1.2s` | |

`--animate-cell-flip` (300 ms) and `--animate-card-enter` (250 ms) already hold the board's values. `--animate-starting` and the keyframes `ask-breathe`, `perm-crawl`, `work-sweep`, `gate-crawl`, `gate-crawl-mini` and `gate-draw` stay until Tasks 15 and 19 remove their users.

- [ ] **Step 1: Red test** `ui/src/tokens.test.ts` (it reads `index.css` as text and resolves each `var()` chain; the contrast helper is the one `components/ui/pressed.test.tsx` uses, moved to a shared test helper when it is private there):
  - `every board colour is a primitive with the board's value`: the six new primitives and the fifteen named above, each against the hex value board 0.1 or `flow.css` gives it (`gold` `#f2b84b`, `gold-tint` `#17130a`, `violet` `#c39bff`, `violet-tint` `#1a1330`, `orange` `#ff8c42`, `orange-tint` `#1f1008`, `red` `#ff5a66`, `red-tint` `#1a0d12`, `cyan` `#4fd8ff`, `cyan-dim` `#2a8fb0`, `slate` `#3a5266`, `muted` `#8fa6ba`, `hex` `#0c1c2a`, `green` `#5be39a`, `field` `#05090f`).
  - `every state token resolves to its board colour`: each row of the semantic table.
  - `every word colour reaches 4.5:1`: `state-start`, `state-question`, `state-permission`, `state-plan`, `state-qa`, `state-merge`, `state-merged`, `state-blocked`, `state-working`, `state-pr`, `state-idle` on `field` and on `hex`; each of the first eight on its own tint.
  - `every motion token has its board timing`: the eleven rows above, the duration and the timing function read from the token's text.
- [ ] **Step 2:** `(cd ui && npx vitest run src/tokens.test.ts)` fails.
- [ ] **Step 3:** Add the tokens and the keyframes. Add each new animation's future selector to nothing yet: the reduced-motion rules come with the classes (Tasks 15 and 16).
- [ ] **Step 4:** The test passes; `npm --prefix ui run check` passes (the permission card and cell are now gold: update the tests that pin its colour class by name only if one fails).
- [ ] **Step 5:** Commit `feat(ui): the state system's colour and motion tokens`.

### Task 12: Protocol 6: the MERGE? facts and the clean-up files

**Files:**
- Modify: `engine/src/domain/question.rs` (`Question::Choice`, the two fact types), `engine/src/domain/pr_facts.rs` (`PrFacts`, its parser), `engine/src/github/queries/pr_facts.graphql`, `engine/src/domain/pr_merge.rs` (`confirm_choice`), `engine/src/domain/qa.rs` (`passed_round`), `engine/src/domain/run_rules.rs` (`merge_asked`, the clean-up outcome), `engine/src/domain/clean_up.rs` (`CleanUp::NotPushed`, `question`, `files_of`, `numstat_argv`), `engine/src/run/workers.rs` (the clean-up read), `engine/src/protocol/mod.rs` (`PROTOCOL_VERSION`, the new row)
- Modify: `ui/src/protocol/version.ts`, `ui/src/protocol/generated/` (regenerated), `testkit/src/github.rs` and the PR fixtures under `fixtures/github-prs/` (the three numbers), `fixtures/samples/` (one `choice` sample with `merge`, one with `cleanUp`)
- Modify: `docs/hud-contract.md` (the two blocks), `.claude/skills/jarvis-app/SKILL.md` ("Protocol version `6`")
- Test: `pr_merge.rs`, `clean_up.rs`, `qa.rs`, `pr_facts.rs` tests, `engine/src/domain/run_rules/tests/{pr_reads,clean_up}.rs`, `engine/tests/run_workers.rs`

**Interfaces:** Produces (wire names in camelCase; both blocks `#[ts(optional)]`, absent when `None`):

```rust
// On Question::Choice, after `draft`:
merge: Option<MergeFacts>,
clean_up: Option<CleanUpFacts>,   // wire: cleanUp

pub struct MergeFacts {
    pub pr: u32,
    pub url: String,              // the PR's web URL
    pub head: String,             // the head's first 12 characters
    pub method: String,           // "squash" | "merge" | "rebase" (pr_merge::method_text)
    pub files: u32,
    pub additions: u32,
    pub deletions: u32,
    pub checks: u32,              // the head's passed checks; 0 when none ran
    pub approved_by: Vec<String>, // PrFacts::approved_on_head
    pub only_check: bool,         // MergeAsk::Confirm's flag
    pub qa: Option<QaFacts>,      // Ruling 2-R22: {state: open|failed|passed, round}; None = no QA plan
}

pub struct CleanUpFacts {
    pub worker: String,           // gh-<n>
    pub worktree: String,         // the folder, as the host names it
    pub files: Vec<CleanUpFile>,  // at most 50
    pub more: u32,                // files beyond the 50
    pub commits: u32,             // commits past the PR's pushed head
}
pub struct CleanUpFile { pub path: String, pub change: FileChange, pub lines: Option<u32> }
pub enum FileChange { New, Changed, Deleted, Renamed }   // wire: lowercase
```

- `PrFacts` gains `changed_files`, `additions`, `deletions` (`u32`, `#[serde(skip)]` as `merge_methods` is, so no serialised form of `PrFacts` changes); the query gains `changedFiles additions deletions`.
- `qa::passed_round(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, item: &ItemId) -> Option<u32>`: the count of the Item's `qa` Questions, when the newest one has a taken answer with no `FAIL` line; else `None`.
- `clean_up::numstat_argv()` = `git diff --numstat HEAD`. `CleanUp::NotPushed` gains `numstat: Option<String>` (the read's text; `None` when it failed, which never fails the clean up) and the job passes the worktree's path to the outcome.
- `clean_up::files_of(status: &str, numstat: Option<&str>) -> (Vec<CleanUpFile>, u32)`: one file per porcelain v1 line. `??` is `New`; a `D` in either column is `Deleted`; an `R` is `Renamed` with the new path; any other is `Changed`. `lines` is additions plus deletions of that path in the numstat text; `None` with no row or a binary row (`-`).
- Unchanged, and pinned by a test: the `question`, `options`, `recommended` and `evidence` of both cards (the re-ask rule of `open_confirm_evidence` still reads the evidence; a card is not asked again because a fact moved).

- [ ] **Step 1: Red tests.**
  - `pr_facts.rs`: `the_size_of_the_change_is_read` (a PR node with `changedFiles: 5, additions: 182, deletions: 12` gives those three).
  - `qa.rs`: `a_passed_plan_gives_its_round` (two `qa` Questions, the second answered `QA1 PASS`, gives `Some(2)`); `a_failed_or_open_plan_gives_none`; `an_item_with_no_plan_gives_none`.
  - `pr_merge.rs`: `the_merge_card_carries_its_facts` (`merge` equals `MergeFacts { pr: 120, url, head: "a1b2c3d4e5f6", method: "squash", files: 5, additions: 182, deletions: 12, checks: 12, approved_by: ["reviewer-a"], only_check: false, qa: Some(QaFacts { state: Passed, round: 2 }) }`); `with_no_reviewer_and_no_checks_the_facts_say_so` (`only_check: true`, `checks: 0`, `approved_by` empty); `the_cards_words_are_unchanged` (question, options and the three evidence forms of Task 7).
  - `clean_up.rs`: `the_files_read_in_plain_facts` (status `" M orders/List.tsx\n?? scratch/notes.md\n D old.ts\nR  a.ts -> b.ts"` with numstat `"9\t5\torders/List.tsx"` gives `Changed` with `lines: Some(14)`, `New`, `Deleted`, `Renamed` at `b.ts`); `a_binary_or_unread_count_is_none`; `fifty_one_files_carry_fifty_and_one_more`; `the_clean_up_card_carries_its_facts` and `its_words_are_unchanged`.
  - `question.rs`: `a_stored_choice_without_the_blocks_reads` and `a_choice_without_the_blocks_writes_no_key`.
  - `engine/tests/run_workers.rs`: extend `a_worktree_with_an_untracked_file_is_kept_and_asked`: the Question's `cleanUp.files` is `[{path: "jarvis-keep-check.txt", change: "new"}]` and `cleanUp.worktree` ends with the worktree's folder.
- [ ] **Step 2:** `cargo nextest run -p jarvis-engine --lib pr_facts --lib qa --lib pr_merge --lib clean_up --lib question --lib run_rules -E 'binary(run_workers)'` fails on these.
- [ ] **Step 3:** Implement. `merge_asked` builds the facts from `facts`, the method it read and `qa::passed_round`. Add the two fields as `None` to every other `Question::Choice` literal the compiler names.
- [ ] **Step 4:** `cargo nextest run -p jarvis-engine --lib export_bindings` rewrites the bindings. Set `PROTOCOL_VERSION` to `6` in both places. Run `--lib protocol`: its failure prints the new hash; add the row `(6, "<hash>")`. Row 5 stays as it is.
- [ ] **Step 5:** Those tests pass, with `--lib protocol`, `-E 'binary(serve) or binary(gateway)'` (a tab of protocol 5 is told to reload), `cargo nextest run -p testkit` and `node --test fixtures/fixtures.test.js`. `npm --prefix ui run check` passes with no UI change (the two fields are optional).
- [ ] **Step 6:** e2e `prs.e2e.mjs`: after "Merge #31?" shows, the stored Question holds `merge.checks` and `merge.files` as the fake serves them. Rebuild the debug shell; run the spec.
- [ ] **Step 7:** Commit `feat(engine): protocol 6: the merge card's facts and the clean up's files`.

### Task 13: The parity fixture and the screenshot spec

Matches: boards 0.1, 0.2, 6.1, 6.2, 6.4 (it builds what every later task photographs).

**Files:**
- Modify: `fixtures/build.mjs` (an eighth state, `parity`), `fixtures/fixtures.test.js`, `ui/e2e/support.ts` (`FIXTURES`)
- Create: `fixtures/parity.json` (built), `ui/e2e/parity.spec.ts`
- Modify: `docs/dev-env.md` (one line: what the spec saves and where)

**Interfaces:** Produces:
- The fixture `parity`: a live Run in `acme/demo` with one Item per row of the states table, in this order, and the Questions that make the asks. Ids and titles follow the boards: `#110` Archive old orders (START?: an open gate `run-1` listing it), `#104` Which date format? (QUESTION), `#15` with Worker `gh-15` (PERMISSION: `pnpm exec playwright test e2e/login.spec.ts`), `#102` Add CSV export (PLAN: the doubt card), `#105` Fix the login loop (QA: a plan of two tests), `#206` Retry failed exports (MERGE?: PR #120 with board 6.1's facts: 12 checks, approved by `reviewer-a`, QA round 2, 5 files, +182 −12, squash), `#31` Cache the token in `acme/api` (MERGE?: PR #58, 8 checks, `onlyCheck`, QA round 1), `#32` (MERGE?: 0 checks, `onlyCheck`, no QA round), `#111` (BLOCKED), `#112` with a Worker on host `Build box` (MACHINE DOWN, once the spec sets that host `unreachable`), `#12` with Worker `gh-12` and a host (WORKING · BUILDING), `#21` Agent of role `plan` (WORKING · PLANNING), `#118` own Worker with a PR (WORKING · FIXING), `#13` a Worker with no host (STARTING), `#119` in review with gates `ok, run, wait, na` (PR · CI), `#120` in review, all read, owner `reviewer` (ON OTHERS · REVIEWER), `#121` owner `ci`, checks `wait` (ON OTHERS · CI), `#127` class `cherry-pick` with a PR (PR · CI with the CP badge), `#109` (TODO), `#108` done, with Worker name `gh-108` (QUESTION: the clean-up card of board 6.2, `orders/List.tsx` changed 14 lines and `scratch/notes.md` new), `#33` `next` = the slot line (HELD · NO FREE MACHINE), `#34` `next` = a window line (HELD · USAGE WINDOW), `#98` done (MERGED, with the history lines of board 6.2 in the engine's words), `#99` skipped (SKIPPED).
- `ui/e2e/parity.spec.ts`: for each viewport of `VIEWPORTS` it opens `?fixture=parity`, sets the hosts through the dev hook (`setHosts`: `This machine` ok, `Build box` unreachable), and saves to `ui/test-results/parity/<viewport>/`: `hive.png` (the hive column; on the narrow viewport with both folds open), `cell-<item>.png` for each Item (the cell alone), `card-<question id>.png` for each open card, `panel-<item>.png` for `#119` and `#98` (the Item panel with the PR view, and with the history open). It runs each state through `sweep.ts`'s checks, as `phone.spec.ts` does. Screenshots are taken with `reducedMotion: "reduce"`, so they are stable. The spec asserts only that each cell and card exists; Tasks 15 to 20 add their assertions to it.

- [ ] **Step 1:** Write the state in `build.mjs` and its test in `fixtures.test.js` (`the parity state holds one Item per state of board 0.1`: the 24 ids above). `node --test fixtures/fixtures.test.js` fails, then passes after `node fixtures/build.mjs`.
- [ ] **Step 2:** The engine reads every fixture state: run the engine test that loads `fixtures/*.json` (find it by `starting.json`); it passes with `parity.json`.
- [ ] **Step 3:** Write the spec. `(cd ui && npx playwright test e2e/parity.spec.ts)` passes and writes the files. The cells and cards still look as they do today: this is the "before" set, kept by the controller.
- [ ] **Step 4:** Commit `test(ui): the parity fixture and its screenshots`.

### Task 14: The cell's state and the card's kind (model)

Matches: board 0.1 (the Word column and "Rules" 1 and 2), R7 to R12, R15, R16, R21.

**Files:**
- Create: `ui/src/model/ask.ts`, `ui/src/model/ask.test.ts`, `ui/src/model/held.ts`, `ui/src/model/held.test.ts`
- Modify: `ui/src/model/cell.ts`, `cell.test.ts`, `hex.ts`, `hud.ts` (its head comment lists the two new files), `hud.test.ts`, `questionCard.ts` (`questionTone` goes), `types.ts` (`Tone`), `geometry.ts` and its test (folds key on the new words), `items.ts` (`groupCounts`), `ui/src/audio/player.ts` and its test (a removed word's sound goes to the words that replace it)
- Modify: `fixtures/hud-lines.json` (three keys), `engine/src/domain/dispatch.rs` (a pin test only)
- Modify: `ui/src/components/ui/tones.ts`, `questionFrame.ts`, `Card.tsx`, `ListRow.tsx`, `Hive.tsx`, `HexCell.tsx` only as far as the types force (a mechanical rename; the look is Tasks 15 and 16)

**Interfaces:** Produces:

```ts
// ask.ts
export type AskKind = "start" | "question" | "permission" | "plan" | "qa" | "merge";
/** The kind of an open or closed Question: what its cell and its card wear. */
export function askKind(question: Pick<StoredQuestion, "id" | "kind" | "question"> & { merge?: unknown; tests?: unknown }): AskKind;
/** R7: the most urgent of an Item's asks; null with none. */
export function firstAsk(asks: readonly AskKind[]): AskKind | null;

// held.ts
export type HeldReason = "NO FREE MACHINE" | "USAGE WINDOW";
/** R11, from the engine's own `next` lines (`fixtures/hud-lines.json`); null for any other line and for a parked Item. */
export function heldReason(item: Pick<StoredItem, "id" | "next">, parked: ReadonlySet<ItemId>): HeldReason | null;

// cell.ts
export type CellWord =
  | "START?" | "QUESTION" | "PERMISSION" | "PLAN" | "QA" | "MERGE?"
  | "WORKING" | "STARTING" | "PR · CI" | "ON OTHERS"
  | "TODO" | "HELD" | "BLOCKED" | "MACHINE DOWN" | "MERGED" | "SKIPPED"
  | "CHAINED" | "UMBRELLA" | "RESUME" | "UNKNOWN";
export type CellSub = "PLANNING" | "BUILDING" | "FIXING" | "REVIEWER" | "CI" | HeldReason | "PAUSED" | "?";
export type CellGroup = "needs-you" | "working" | "waits" | "problem" | "done" | "none";
export type CellState = { word: CellWord; sub: CellSub | null; badge: "CP" | null };
export type CellFacts = { asks: readonly AskKind[]; hostDown: boolean; held: HeldReason | null };
export function cellState(item: Pick<Item, "class" | "worker" | "pr">, facts: CellFacts): CellState;
export function cellGroup(word: CellWord): CellGroup;
export function phoneWord(word: CellWord): string;   // R15
// items.ts
export type GroupCounts = Record<Exclude<CellGroup, "none">, number>;
export function groupCounts(words: readonly CellWord[]): GroupCounts;
```

- `askKind`: `permission` for kind `permission`; `qa` for kind `qa` with at least one usable test; `plan` for `isPlanDoubt`; `merge` for a `choice` that carries `merge`; `start` for `isGate`; else `question`.
- `cellState`, the first rule that holds: (1) `firstAsk(facts.asks)` gives START?, QUESTION, PERMISSION, PLAN, QA or MERGE? (with `sub: "?"`); (2) a class or a Worker state the HUD does not know: UNKNOWN; (3) `facts.hostDown` and `worker.state === "working"`: MACHINE DOWN; (4) Worker `blocked` or `failed`: BLOCKED; (5) Worker `working`: STARTING when `isStarting`, else WORKING with R10's sub; (6) by class: `done` MERGED, `skipped` SKIPPED, `blocked` BLOCKED, `in-review` and `cherry-pick` by R8, `todo` HELD (with `facts.held`) or TODO, `chained` CHAINED, `umbrella` UMBRELLA, `resume` RESUME. `badge` is `"CP"` when the class is `cherry-pick`, on any word of rules 5 and 6.
- `cellGroup`: needs-you for the six asks; working for WORKING, STARTING, PR · CI, ON OTHERS; waits for TODO, HELD, CHAINED, UMBRELLA, RESUME; problem for BLOCKED, MACHINE DOWN; done for MERGED; none for SKIPPED and UNKNOWN.
- `hexFor(item, facts: CellFacts)` returns `Hex` with `state: CellState` and `phoneLabel`; `label` stays the word. `classTone`, `workerTone`, `starting`, `reviewMove` and `ASKS` go: `isBlockedCell` is `hex.label === "BLOCKED"`; the mini ring shows when `hex.label === "PR · CI"`. `cellLook` and `cellOutline` stay until Task 15 deletes them, keyed on the new words (the six asks keep a ring: START?, PLAN and MERGE? take the question's for now). `toViewModel` takes `hosts: readonly HostView[]` and `parked: ReadonlySet<ItemId>` and builds each Item's facts: its open Questions' `askKind`s, plus `start` when an open gate's `items` hold its id; `hostDown` by R12; `heldReason`.
- `Tone` loses `review` and `cherry-pick` and gains `start`, `plan` and `merge`. A `QuestionTone` becomes `AskKind` everywhere; `Card` and `ListRow` take `kind: AskKind`.
- `fixtures/hud-lines.json` gains `readsTheWindow` = `reads the usage window`, `waitsForTheWindowCard` = `waits for your answer on the usage window`, `waitsForTheWindow` = `waits for the usage window (resets `.

- [ ] **Step 1: Red tests.**
  - `dispatch.rs`: extend the test that pins `waitsForASlot` with the three new keys against `routing::READS_THE_WINDOW`, `WAITS_FOR_THE_WINDOW_CARD` and `WAITS_FOR_THE_WINDOW`.
  - `held.test.ts`: `a slot line reads NO FREE MACHINE`; `each of the three window lines reads USAGE WINDOW`; `a parked Item, a cap line, a port line and an empty line read null`.
  - `ask.test.ts`: one case per kind; `a merge choice without the facts is a question` (id `merge-acme-demo-21-a1b2c3d4e5f6`, no `merge`); `a clean-up choice is a question`; `the old merge asks are questions`; `firstAsk orders permission, question, plan, qa, merge, start`.
  - `cell.test.ts`: one case per row of the states table, with the exact `{word, sub, badge}`; plus `an ask wins over a blocked Worker`; `a working Worker on a host that is down is MACHINE DOWN, on an out-of-date host it is WORKING`; `a starting Worker is STARTING whatever the hosts say`; `a plan Agent is PLANNING, a cause or design Agent has no sub-word`; `a Worker with a PR is FIXING`; `a running check is PR · CI whoever owns the move`; `a cherry-pick class adds CP and keeps no word of its own`; `a failed Worker is BLOCKED`; `an unknown class or Worker state is UNKNOWN`; `phoneWord` for the five short words; `cellGroup` for all twenty words.
  - `hud.test.ts`: `an open gate marks the Items it lists START?`; `a gate with no items marks none` (R21); `groupCounts` of the parity fixture is `{ "needs-you": 9, working: 8, waits: 3, problem: 2, done: 1 }` (the test names each Item of each group; `#99` counts nowhere).
- [ ] **Step 2:** `cargo nextest run -p jarvis-engine --lib dispatch` and `(cd ui && npx vitest run src/model)` fail on these.
- [ ] **Step 3:** Implement. In the components, only rename what the types force: a cell still renders its word and today's ring classes for the six asks and BLOCKED; nothing new is drawn yet.
- [ ] **Step 4:** Those pass; `npm --prefix ui run check` passes; `(cd ui && npx playwright test e2e/parity.spec.ts)` passes (words changed, looks not yet).
- [ ] **Step 5:** e2e-app reads `data-word`: update every spec and helper that names REVIEW, CHERRY-PICK, FAILED or a `data-look` (`grep -rn "data-word\|data-look\|REVIEW\|CHERRY-PICK\|FAILED" e2e-app ui/e2e`), `recordCellLooks` to record `<data-word>` or `<data-word>/<data-sub>`, and `motion.e2e.mjs`'s `STORY` to the new words the sequence gives. Rebuild the debug shell; run `motion`, `board` and `prs`.
- [ ] **Step 6:** Commit `feat(ui): one rule for a cell's state and a card's kind`.

### Task 15: The cell's look

Matches: board 0.1 (every row: Cell, Colour, Shape, Motion; "Rules" 2 to 4), board 0.2 (a), board 6.5 (the CP badge), R13, R14.

**Files:**
- Modify: `ui/src/components/ui/HexCell.tsx`, `HexCell.test.tsx`, `README.md`; `ui/src/components/Hive.tsx`, `Hive.test.tsx`; `ui/src/components/GateRing.tsx`, `GateRing.test.tsx`; `ui/src/components/ui/Pressable.tsx` and `pressed.test.tsx` (the hex variant sets no word colour for an Item cell; the press tint's contrast list gains the new word colours)
- Modify: `ui/src/index.css` (the `.cell` block, the gate ring block, the reduced-motion block), `ui/src/store/motion.ts` and its test, `ui/src/store/transitions.ts` only if the arrival needs a new field
- Modify: `ui/e2e/parity.spec.ts`

**Interfaces:**
- Consumes: Task 11's tokens, Task 14's `CellState`.
- Produces: `HexCell` props `state: CellState` (in place of `word`, `outline`, `look`), `selected: boolean`, `arriving: boolean`, and `paused: boolean` (the hatch; no caller sets it, R11). Its root carries `data-word`, `data-sub` (absent with no sub-word) and `data-group`. It draws, over the hex button, one `<svg class="cell-frame" viewBox="0 0 150 130" aria-hidden="true">` whose polygons use the add tile's points (`38.1,1 111.9,1 148.8,65 111.9,129 38.1,129 1.2,65`) with `vector-effect: non-scaling-stroke`: `.cell-glow`, `.cell-ring`, `.cell-orbit` (`pathLength="300"`), `.cell-hatch`, `.cell-flash`, each present only for the states that have it. The MERGED check (`pathLength="1"`) and the SKIPPED strike are drawn in the cell's content. The `.hex-ring` element and the `hud-ring-*`, `is-working`, `is-starting`, `is-todo` classes go.
- The recipe's `state` axis is the closed set of the twenty words; each gives one class `cell-<slug>` (`start`, `question`, `permission`, `plan`, `qa`, `merge`, `working`, `starting`, `pr`, `others`, `todo`, `held`, `blocked`, `down`, `merged`, `skipped`; CHAINED, UMBRELLA, RESUME and UNKNOWN take `cell-todo`). In `index.css` each class sets four custom properties from Task 11's semantic tokens and nothing else: `--cell-fill`, `--cell-ink`, `--cell-ring`, `--cell-ring-width`; the frame and the word read them. The values are the states table's.
- Motion, by class: the six asks run `--animate-state-ring` on `.cell-ring` and `--animate-state-glow` on `.cell-glow` (`cell-permission` the two `-fast` ones, with `stroke-dasharray: 6 4`); `cell-working` runs `--animate-state-orbit` on `.cell-orbit` (`stroke-dasharray: 38 262`); `cell-starting` runs `--animate-state-fade` on `.cell-ring`; `.cell-blocked.is-arriving .cell-flash` runs `--animate-state-flash`; `.cell-merged.is-arriving` the check runs `--animate-state-sweep`. Every other state is still. One reduced-motion rule stops them all: `.cell-frame *, .cell .cell-check { animation: none }`, with the glow at opacity 0 and the check drawn.
- `Motion` gains `arriving: ReadonlySet<ItemId>`: an Item whose cell flipped to BLOCKED or MERGED, held for `ARRIVE_MS = 800`. The first snapshot and a reload are quiet, as a flip is.
- `GateRing`: a running arc of either ring has `stroke-dasharray: 3 2` and `--animate-state-crawl`; `na` takes `--color-gate-off`; `wait` and `stale` `--color-state-held`. The big ring's halo, the track and `gate-draw` go (R19). The keyframes this task leaves without a user are deleted from `index.css`, with `--animate-starting`, `--color-state-review*` and `--color-state-cherry-pick*`.
- In `Hive.tsx` a cell's content is: the word (desktop: `hex.label`; phone: `hex.phoneLabel`); the sub-word on a desktop, muted (MERGE?'s "?" in the state's colour, on a phone too); `line2`; then "selected" or, for PR · CI, the mini ring. The CP badge is a small bordered `CP` in the mono face at the cell's right edge (a primitive part of `HexCell`: `HexCell.Badge`). The accessible name (`cellName`) is `<word>[ <sub>], <id>, <title>`, with "cherry-pick" added for the badge and the gates for PR · CI.

- [ ] **Step 1: Red tests.**
  - `HexCell.test.tsx`: for each of the sixteen board states, the root's class, `data-word`, `data-sub` and which frame parts exist (a table test: e.g. PERMISSION has glow and ring, no orbit; WORKING has ring and orbit; TODO has no frame part; HELD has a ring and, with `paused`, the hatch); `the selection adds its outline and keeps the state's ring`; `arriving adds is-arriving only for BLOCKED and MERGED`; `the badge renders CP`.
  - `Hive.test.tsx`: `a WORKING cell shows its sub-word on a desktop and not on a phone`; `MERGE? shows its ?`; `MACHINE DOWN reads on two lines`; `a PR · CI cell shows the mini ring, an ON OTHERS cell its owner word`; `a cell's accessible name holds the word and the sub-word` (Review Focus 1).
  - `motion` test: `a flip to BLOCKED or MERGED arrives for 800 ms; any other flip does not`.
  - `parity.spec.ts`, wide viewport, motion on: for each state, the computed `animation-name` and `animation-duration` of its frame part equal the table (`state-ring` 2.4 s for the five slow asks, 1.2 s for PERMISSION, `state-orbit` 6 s, `state-fade` 3 s, `state-crawl` 1.5 s on the running arc, `none` for ON OTHERS, TODO, HELD, MACHINE DOWN, SKIPPED); the computed `stroke` of each ring and the `color` of each word equal the table's colours. With `reducedMotion: "reduce"`: no element under `.hive-field` has a running animation, and each word and ring colour is unchanged (Review Focus 2).
- [ ] **Step 2:** `(cd ui && npx vitest run src/components/ui/HexCell.test.tsx src/components/Hive.test.tsx src/components/GateRing.test.tsx src/store)` and the parity spec fail on these.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Those pass; `npm --prefix ui run check` passes. Save the parity screenshots; the report names the folder.
- [ ] **Step 5:** Commit `feat(ui): every cell wears its state of the state system`. The message says what went: the clip-path ring, the conic sweeps and the gate ring's halo.

**Parity acceptance:** the reviewer compares `hive.png` and each `cell-*.png`, wide and narrow, with `o-states.dc.html` row by row and with pane (a) of `o-states-use.dc.html`.

### Task 16: The card's colour by kind

Matches: `flow.css` (`.card.k-q`, `.k-pm`, `.k-pl`, `.k-qa`, `.k-mg`, `.st-cb`), board 0.2 (c), board 5.10 (the frame and the head only), R16, R17.

**Files:**
- Modify: `ui/src/components/ui/Card.tsx`, `Card.test.tsx`, `questionFrame.ts`, `ListRow.tsx` and its test, `README.md`; `ui/src/components/QuestionCard.tsx`, `PermissionCard.tsx`, `QaCard.tsx` and their tests (the `kind` they pass, the head's words)
- Modify: `ui/src/index.css` (only if the glow needs a scoped rule), `ui/e2e/parity.spec.ts`

**Interfaces:**
- Consumes: Task 14's `AskKind`, Task 11's tokens.
- Produces: `Card` props `kind: AskKind`, `entering: boolean`, `waits: boolean` (the Question still takes an answer: the card glows). The frame per kind, one whole string each in `questionFrame.ts`:

| Kind | Border | Ground | Head colour | Glow |
| --- | --- | --- | --- | --- |
| `start`, `question` | 1px solid `state-start` / `state-question` | its tint | the same | 2.4 s |
| `permission` | 1px dashed `state-permission` | its tint | the same | 1.2 s |
| `plan` | 1px solid `state-plan` | `state-plan-tint` | the same | 2.4 s |
| `qa` | 1px solid `state-qa` | `state-qa-tint` | the same | 2.4 s |
| `merge` | 1px solid `state-merge` | `state-merge-tint` | the same | 2.4 s |

- The glow is `--animate-card-glow` (`-fast` for `permission`) with `--card-glow` set to the kind's colour, only while `waits`, and `motion-reduce:animate-none`. `card-enter` plays first on a new card, as today.
- `Card.Head` shows both of its parts in the kind's colour (the time is no longer muted). The label's first word is the kind's: `START?`, `QUESTION`, `PERMISSION`, `PLAN`, `QA`; today's "Question 2 of 3", the subject and "asked HH:MM" stay (R17). The permission head has no lock icon and the card no left rule.
- A closed Question's row (`ListRow`) takes the same frame colour, with no glow.
- Not changed: every card's body, its buttons and its answers. "Always allow in this repository" is not added.

- [ ] **Step 1: Red tests.** `Card.test.tsx`: one case per kind for the frame's classes (`a permission card is dashed`, `a plan card is violet on its tint`, …); `a card that waits glows, a closed one does not`; `the head's two parts wear the kind's colour`; `a permission head has no lock`. `QuestionCard.test.tsx`: `the doubt card is a plan card and its head starts with PLAN`; `a gate is a start card and its head starts with START?`; `a merge choice without facts is a gold question card` (Review Focus 4). `parity.spec.ts`: for each open card, the computed `border-top-color`, `border-top-style` and `background-color` equal the board's values (`#f2b84b` dashed on `#17130a` for the permission card, `#c39bff` on `#1a1330`, `#ff8c42` on `#1f1008`, `#5be39a` on `#0c1f16`, `#f2b84b` solid on `#17130a`), the glow's `animation-duration` is 2.4 s (1.2 s for permission), and with reduced motion no card animates.
- [ ] **Step 2:** `(cd ui && npx vitest run src/components/ui/Card.test.tsx src/components/ui/ListRow.test.tsx src/components/QuestionCard.test.tsx src/components/PermissionCard.test.tsx src/components/QaCard.test.tsx)` and the parity spec fail on these.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Those pass; `npm --prefix ui run check` passes; save the screenshots.
- [ ] **Step 5:** Commit `feat(ui): a card wears its kind's colour`.

**Parity acceptance:** the reviewer compares each `card-*.png`, wide and narrow, with pane (c) of `o-states-use.dc.html`, with the `k-*` rules of `flow.css`, and the permission card's frame and head with `s5-permission.dc.html`.

### Task 17: The MERGE? card

Matches: board 6.1, both cards ("Approved as drawn"), R2, R3, R20.

**Files:**
- Create: `ui/src/model/mergeCard.ts`, `mergeCard.test.ts`, `ui/src/components/ui/CheckRows.tsx`, `CheckRows.test.tsx`, `ui/src/components/MergeCard.tsx`, `MergeCard.test.tsx`
- Modify: `ui/src/components/QuestionCard.tsx` (the route), `ui/src/components/ui/Button.tsx` and its test (only if no variant matches `.btn.dim`: a 1px edge-coloured border and muted words), `ui/src/components/ui/README.md`, `ui/src/model/hud.ts` (its head comment), `ui/e2e/parity.spec.ts`

**Interfaces:**
- Consumes: Task 12's `merge` block, Task 16's `Card kind="merge"`.
- Produces:

```ts
// mergeCard.ts
export type CheckMark = "ok" | "warn" | "run" | "wait" | "off" | "bad";
export type CheckRow = { mark: CheckMark; label: string; value: string };
export type MergeCard = {
  head: string;        // "MERGE? · #206 · PR #120"
  repo: string;        // "acme/demo"
  title: string;       // the Item's title; the Question's text with no Item
  rows: CheckRow[];
  size: string;        // "5 files · +182 −12 · squash"
  note: string | null; // "You are the only check."
  prUrl: string;
  diffUrl: string;     // prUrl + "/files"
  merge: string;       // the answer the Merge button sends: options[0]
  wait: string;        // options[1]
};
/** Null for a Question with no `merge` block: it stays a plain card. */
export function mergeCard(question: StoredQuestion, item: StoredItem | undefined): MergeCard | null;
```

- The rows, in order, with these exact words:
  1. `Conflicts`: `ok`, `none`.
  2. `Checks`: `ok`, `<n> green` (`1 green` for one); with `checks === 0`: `warn`, `No checks ran.`
  3. `Review`: with `approvedBy`: `ok`, `approved by <a>` (two: `<a> and <b>`; more: `<a>, <b> and <c>`); else with `onlyCheck`: `warn`, `none required in this repository`; else `ok`, `approved`.
  4. `Manual QA` (Ruling 2-R22, from `merge.qa`): absent: no row (R3); `passed` round 1: `ok`, `passed`; `passed` above 1: `ok`, `passed in round <n>`; `open`: gold `!`, `waits for your QA (round <n>)`; `failed`: red, `failed in round <n>`. A ✓ never shows for `open` or `failed`.
- `size`: `<n> files` (`1 file`), ` · +<additions> −<deletions>` with U+2212, ` · <method>`. `note` is `You are the only check.` when `onlyCheck`.
- `CheckRows` (a primitive, used again by Task 19): props `rows: readonly CheckRow[]`, `ground: "merge" | "panel"`. Each row: the mark (`ok` ✓ in `text-success`, `warn` ! in `text-attention`, `run` ◌ in `text-progress`, `wait` … and `off` – muted, `bad` ✗ in `text-danger`; each with a visually hidden word: "passes", "check this", "runs", "waits", "off", "fails"), the label in the mono caps face in the text colour at a fixed width, the value (in `text-attention` for a `warn` row). A 1px rule above each row: `--color-state-merge-edge` on `merge`, `--color-edge` on `panel`.
- `MergeCard`: `Card kind="merge"`; `Card.Head` with `head` and `repo`; `Card.Title` with `title`; `CheckRows ground="merge"`; the size line (mono, muted, `text-xs`); the links `Open the PR` and `See the diff` (`TextLink`, opened as `Links` opens a link); the note in `text-attention`; `Card.Actions` with `Merge` (the primary button) and `Wait` (the dim one). `Merge` sends `inboxAnswer(question, card.merge, [], now())` through `useReply`, `Wait` sends `card.wait`; both lock while a reply is on its way or the HUD cannot write. No free answer and no "I need to clarify" (R20). Closed, the card shows its rows and the answer taken as a `Card.Note` (`You answered: <answer>`), no buttons.

- [ ] **Step 1: Red tests.**
  - `mergeCard.test.ts`: `board 6.1's first card` (the fixture's `#206`: head `MERGE? · #206 · PR #120`, rows `Conflicts none`, `Checks 12 green`, `Review approved by reviewer-a`, `Manual QA passed in round 2`, size `5 files · +182 −12 · squash`, no note); `the variant with no reviewers` (`#31`: `Review` is `warn` `none required in this repository`, `Manual QA passed`, note `You are the only check.`); `no checks ran is a gold Checks row` (`#32`: `warn`, `No checks ran.`, and no Manual QA row); `one file and one check read in the singular`; `a question without the block gives null`.
  - `CheckRows.test.tsx`: each mark's sign and hidden word; a `warn` row's value is in the attention colour; the two grounds' rule classes.
  - `MergeCard.test.tsx`: `Merge sends Merge now and Wait sends Wait` (the `answer` docs); `it shows no free answer and no clarify`; `the two links go to the PR and to its files`; `a locked card disables both buttons`; `an answered card shows the answer and no button`; `the card is named by the Item's title`.
  - `parity.spec.ts`: the three MERGE? cards exist with their rows' words; on the narrow viewport the two buttons share one row and each is at least 44 px high.
- [ ] **Step 2:** `(cd ui && npx vitest run src/model/mergeCard.test.ts src/components/ui/CheckRows.test.tsx src/components/MergeCard.test.tsx)` and the parity spec fail on these.
- [ ] **Step 3:** Implement. `QuestionCard` routes a Question whose `mergeCard` is not null to `MergeCard`, before the plain card.
- [ ] **Step 4:** Those pass; `npm --prefix ui run check` passes; save the screenshots.
- [ ] **Step 5:** Commit `feat(ui): the MERGE? card as drawn on board 6.1`.

**Parity acceptance:** the reviewer compares `card-merge-*.png` of `#206` and `#31`, wide and narrow, with the two cards of `s6-merge-card.dc.html`, line by line; `#32` is judged against the task text.

### Task 18: The clean-up card and the history's words

Matches: board 6.2, both parts ("Approved as drawn"), R4, R5, R6, R20.

**Files:**
- Create: `ui/src/model/cleanUpCard.ts`, `cleanUpCard.test.ts`, `ui/src/model/historyWords.ts`, `historyWords.test.ts`, `ui/src/components/CleanUpCard.tsx`, `CleanUpCard.test.tsx`
- Modify: `ui/src/components/QuestionCard.tsx` (the route), `ui/src/components/History.tsx` and its test, `ui/src/components/ItemPanel.tsx` only where it builds the history lines, `ui/src/model/hud.ts` (its head comment)
- Modify: `fixtures/hud-lines.json` (five keys), `engine/src/domain/pr_merge.rs` and `clean_up.rs` (pin tests only), `ui/e2e/parity.spec.ts`

**Interfaces:**
- Consumes: Task 12's `cleanUp` block, Task 16's `Card kind="question"`.
- Produces:

```ts
// cleanUpCard.ts
export type CleanUpCard = {
  head: string;       // "QUESTION · #108 · gh-108"
  step: string;       // "Clean up"
  title: string;      // the Question's text
  shown: string[];    // the first three lines
  all: string[];      // every line, then the commits line, then "and <n> more"
  worktree: string;
};
export function cleanUpCard(question: StoredQuestion, item: StoredItem | undefined): CleanUpCard | null;

// historyWords.ts
export type HistoryMark = "ok" | "bad" | null;
export function historyWords(line: string, item: Pick<StoredItem, "pr" | "worker">): { mark: HistoryMark; text: string };
```

- A file's line: `<path> · new file`, `<path> · <n> lines` (`1 line`), `<path> · changed` (no count), `<path> · deleted`, `<path> · renamed`. The commits line: `<n> commits not in the PR` (`1 commit`). The last line with `more > 0`: `and <n> more`.
- `CleanUpCard`: `Card kind="question"`; the head with `head` and `step`; the title; a mono box (`Card.Draft`'s box in the mono face) with `shown`; the two options as today's option rows (`Keep` with RECOMMENDED, `Remove`), sent as today; the link `Show the files`, a `FoldToggle`-style control that unfolds the worktree's folder and `all` in place and then reads `Hide the files` (R4). No free answer and no clarify (R20). On a remote HUD (`role`), `Remove` is disabled and a `Card.Note` says `Removing work that is not pushed is done at the desktop.` (the engine refuses it; §10 rule 7).
- `historyWords`, by the engine's leads from `hud-lines.json` (new keys `movedTo` = `moved to `, `closedIssue` = `closed #`, `cleanedUp` = `cleaned up `, `keptTheWorktree` = `kept the worktree of `, `couldNot` = `could not `; `merged` is there): `merged` → ok, `merged PR #<p>` (`merged` with no PR); `moved to <X>` → ok, `card moved to <X>`; `closed #<n>` → ok, `issue #<n> closed`; `cleaned up <name>` → ok, `removed the worktree and the branch <name>` plus ` on <host>` when `item.worker?.host` is set; `kept the worktree of <name>` → no mark, the same words; a line that starts with `could not ` → bad, the same words; any other line → no mark, the same words.
- `History`'s row: the time, the mark (✓ in `text-success`, ✗ in `text-danger`, each with a hidden word; an empty place of the same width with none), the words. The head and the fold stay as they are.

- [ ] **Step 1: Red tests.**
  - `pr_merge.rs` and `clean_up.rs`: pin the five new keys against `moved_to("")`, `closed_issue`'s lead, `cleaned_up`, `kept` and `could_not`'s lead, as `follow.rs` pins `fixWaitsForASlot`.
  - `cleanUpCard.test.ts`: `board 6.2's card` (`shown` is `["orders/List.tsx · 14 lines", "scratch/notes.md · new file"]`, head `QUESTION · #108 · gh-108`); `a deleted, a renamed and an uncounted file read in plain words`; `four files show three and unfold four`; `commits and more files end the list`; `a question without the block gives null`.
  - `historyWords.test.ts`: the seven rules, with board 6.2's four lines as the first four cases.
  - `CleanUpCard.test.tsx`: `Keep and Remove send their answers`; `Show the files unfolds the folder and every file`; `it shows no free answer`; `on a remote HUD Remove is disabled and says why`. `History.test.tsx`: `a line the engine wrote reads in the board's words with its mark`; `an unknown line reads as written`.
  - `parity.spec.ts`: the clean-up card of `#108` and the history of `#98` exist with those words.
- [ ] **Step 2:** `cargo nextest run -p jarvis-engine --lib pr_merge --lib clean_up` and `(cd ui && npx vitest run src/model/cleanUpCard.test.ts src/model/historyWords.test.ts src/components/CleanUpCard.test.tsx src/components/History.test.tsx)` fail on these.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Those pass; `npm --prefix ui run check` passes; save the screenshots.
- [ ] **Step 5:** Commit `feat(ui): the clean-up card and the history as drawn on board 6.2`.

**Parity acceptance:** the reviewer compares `card-clean-up-*.png` and `panel-acme-demo-98.png`, wide and narrow, with `s6-cleanup-new.dc.html`. Ruled differences to expect: no "kept the session log" row, the history's own head (R6).

### Task 19: The PR view's four lines

Matches: board 6.4 (the ring, the four lines, the next-move box; "DECIDED"), R19. Not the fix-round list, not the two buttons.

**Files:**
- Create: `ui/src/model/prLines.ts`, `prLines.test.ts`
- Modify: `ui/src/components/NextMove.tsx`, `NextMove.test.tsx`; `ui/src/components/ui/OwnerChip.tsx` (deleted when this was its last user; else untouched), `MonoChip.tsx` and its test (a `tone` for each owner, only if it has none that fits), `README.md`; `ui/src/model/prMove.ts` only for a word the lines share; `ui/e2e/parity.spec.ts`

**Interfaces:**
- Consumes: Task 17's `CheckRows` and `CheckRow`, Task 15's `GateRing`.
- Produces: `prLines(item: Pick<StoredItem, "pr">): CheckRow[]`, four rows, `Conflicts`, `Checks`, `Review`, `Design`, from `pr.gates` and `pr.wait`:

| Gate | Word | Mark | Value |
| --- | --- | --- | --- |
| Conflicts | `ok` | ok | `none with the default branch` |
| | `conflict` | bad | `conflicts with the default branch` |
| Checks | `ok` | ok | `all green` |
| | `run` | run | `checks run` |
| | `red` | bad | `a check failed` |
| Review | `ok` | ok | `approved` |
| | `wait` | wait | `waits for <who>` (`pr.wait.who`, else `a reviewer`) |
| | `changes` | bad | `changes requested` |
| | `stale` | wait | `the approval is of an older head` |
| Design | `ok` | ok | `matches the design` |
| | `differs` | bad | `differs from the design` |
| | `run` | run | `the design check runs` |
| any gate | `na` | off | `not read yet` (Design: `off in this flow`) |
| any gate | any other word | wait | the word |

- `NextMove` on a desktop: the big ring (the PR number inside, as today), then `CheckRows ground="panel"` with `prLines`, then the next-move box: a 1px box in `--color-state-others-ring` with the label `Next move`, a square chip with the owner's word (JARVIS, REVIEWER, CI, YOU) and today's sentence. On a phone: today's one line, then the four rows.

- [ ] **Step 1: Red tests.** `prLines.test.ts`: `board 6.4's Item` (gates `ok, run, wait, na` with `who: "reviewer-a"` gives `none with the default branch`, `checks run`, `waits for reviewer-a`, `off in this flow`); one case per row of the table; `a word the table does not know reads as itself`. `NextMove.test.tsx`: `the four lines stand under the ring`; `the next move is a box with a square chip`; `an Item with no PR shows nothing`. `parity.spec.ts`: `panel-acme-demo-119.png` holds the four rows' words.
- [ ] **Step 2:** `(cd ui && npx vitest run src/model/prLines.test.ts src/components/NextMove.test.tsx)` and the parity spec fail on these.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Those pass; `npm --prefix ui run check` passes; save the screenshots.
- [ ] **Step 5:** Commit `feat(ui): the PR view's four lines in plain words`.

**Parity acceptance:** the reviewer compares `panel-acme-demo-119.png`, wide and narrow, with `s6-in-review.dc.html`. Ruled differences to expect: no check count, no fix rounds, no "Open the PR" and "Message the agent" buttons in this place.

### Task 20: The reactor's arcs by group

Matches: board 0.2 (d): the five segments and "Only the warm segment breathes." R18.

**Files:**
- Modify: `ui/src/components/Reactor.tsx`, `Reactor.test.tsx`, `ui/src/components/App.tsx` (what it hands the reactor), `ui/src/model/hud.ts` (`ViewModel.groups`), `hud.test.ts`, `ui/src/index.css` (the `.arc-*` rules, the reduced-motion list), `ui/e2e/parity.spec.ts`

**Interfaces:**
- Consumes: Task 14's `groupCounts`.
- Produces: `ViewModel.groups: GroupCounts`. The reactor's arcs, clockwise from the top, in this order and colour: needs-you `--color-state-question` (it runs `--animate-state-ring`, and a wider arc under it `--animate-state-glow`), working `--color-state-working`, waits `--color-state-held`, problem `--color-state-blocked`, done `--color-state-merge`. A group of zero draws no arc. The ring's accessible name: `<n> need you, <n> working, <n> waiting, <n> blocked, <n> done`. The core's text, the usage rings and the ticks stay as they are. `countsOf` stays for its other users; the reactor reads it no more.

- [ ] **Step 1: Red tests.** `Reactor.test.tsx`: `five arcs in the board's order and classes`; `a group of zero draws no arc`; `only the needs-you arc animates`; `the name says each count`. `parity.spec.ts`: with reduced motion the reactor has no running animation on its arcs.
- [ ] **Step 2:** `(cd ui && npx vitest run src/components/Reactor.test.tsx src/model/hud.test.ts)` fails on these.
- [ ] **Step 3:** Implement; delete the `.arc-merged`, `.arc-review`, `.arc-working`, `.arc-todo` and `.arc-blocked` rules and `--color-arc-todo` when nothing reads them.
- [ ] **Step 4:** Those pass; `npm --prefix ui run check` passes; the spec saves `reactor.png` for both viewports.
- [ ] **Step 5:** Commit `feat(ui): the reactor counts by who must act`.

**Parity acceptance:** the reviewer compares `reactor.png` with pane (d) of `o-states-use.dc.html`: the five colours, their order, the breathing warm arc. Ruled difference: the core's text (R18).

### Task 21: The app's e2e on the real engine

Matches: boards 0.1, 6.1 and 6.2, on the built debug app with the fakes.

**Files:**
- Modify: `fixtures/sequences/motion.json`, `e2e-app/specs/motion.e2e.mjs`, `e2e-app/specs/prs.e2e.mjs`, `e2e-app/specs/improvements.e2e.mjs` (two screenshots), `e2e-app/support.mjs` only for a helper two specs share, `docs/dev-env.md` (the specs' lines)

**Interfaces:** Consumes everything above. Produces:
- The sequence gains a step before the merge: a MERGE? Question on `acme-demo-102` with a `merge` block (12 checks, one approver), then the merge step answers it. `STORY` becomes the cell's words in order, each change once: `TODO`, `STARTING`, `WORKING/BUILDING`, the PR state the sequence's gates give by R8, `QA`, that PR state again, `MERGE?/?`, `MERGED`.
- `motion.e2e.mjs` also pins: while the cell is `MERGE?`, the open card's `border-top-color` is the merge green and its head starts with `MERGE?`; the cell that turned `MERGED` carries `is-arriving` and loses it within 2 s.
- `prs.e2e.mjs`: #31's card is the MERGE? card (its rows `Conflicts`, `Checks`, `Review` show; the button reads `Merge`), `Merge` merges at that head, and the history of the merged Item reads `merged PR #…` with its mark.
- `improvements.e2e.mjs` saves `merge-card.png` and `hive-states.png` of the real app, for Task 22.

- [ ] **Step 1:** Edit the sequence and the specs (the red run: the three specs fail on the built shell of Task 20's commit only where they name the new words; say so in the report).
- [ ] **Step 2:** Rebuild the debug shell. Run `xvfb-run --auto-servernum npm --prefix e2e-app test -- --spec specs/motion.e2e.mjs`, then `prs`, then `improvements`. Each `Spec Files:` line passes.
- [ ] **Step 3:** `node --test fixtures/fixtures.test.js` passes.
- [ ] **Step 4:** Commit `test(e2e): the state system and the merge card on the built app`.

### Task 22: The final parity (controller, with a Fable judge)

**Files:**
- Modify: `docs/plans/2026-11-16-user-flow-mvp-acceptance.md` (a section "Parity with the canvas"), `docs/design/2026-11-16-user-flow-design.md` (§9.1 and §9.4: the state system and protocol 6 arrived with the MVP), `.superpowers/sdd/2026-11-16-user-flow-mvp/progress.md`

- [ ] **Step 1:** Run `(cd ui && npx playwright test e2e/parity.spec.ts)` on the branch head. Keep the two folders of screenshots (1440×900 and 390×844) and the two of Task 21.
- [ ] **Step 2:** One Fable judge (effort medium) gets the board files and the screenshots, no summary of the work. For each of the sixteen states of board 0.1, at both sizes, it answers: colour, tint, ring, word, second word, and (from the spec's motion assertions in the test output) motion: "matches", "ruled 2-R<n>", or "wrong". The same for the five card kinds, the two cards of 6.1, the card and the history of 6.2, the lines of 6.4 and pane (d) of 0.2. It also answers Review Focus 1 to 5.
- [ ] **Step 3:** Every "wrong" is fixed by the task that owns it (implementer, then the judge reads that state again). A difference the controller wants to keep becomes a new ruling in the ledger, with its reason, before the user's look.
- [ ] **Step 4:** The whole-branch review of Part 2's range (Fable, effort medium), then its fix wave. Push; CI runs the full suite and every e2e spec.
- [ ] **Step 5:** Write the acceptance section: the judge's table, the rulings 2-R1 to 2-R21 as made, and what stays for later phases (the list of "stay out" and the states the engine cannot know). Then Task 9's Step 5, the user's look.
