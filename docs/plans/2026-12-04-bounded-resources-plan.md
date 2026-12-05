# P0 and PR: the map again, and resources stay bounded — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Jarvis runs for weeks and never fills a disk, never exhausts memory, and never leaves a
process, a worktree, a port or a file behind, because one record names everything that Jarvis
makes, every end of an item cleans up, heavy work shares two limits for each machine, low disk or
memory stops new work, and a sweep compares the record with what really exists.

**Architecture:** The record is the store's `SessionLogs`, extended and written before the thing
is made (schema 12). Pure rules in `engine/src/domain/` decide (end paths, floors, the sweep's
compare). `engine/src/work/` performs (places, room reads, the QA server, the sweep's reads). The
helper gets five small frames (`HELPER_PROTOCOL` 10) and pid files. The HUD gets four hold words,
two limit steppers and a resource panel (`PROTOCOL_VERSION` 49). The sweep only reports in this
plan. Removal comes one release later (Part G).

**Tech Stack:** Rust (engine `domain/`, `work/`, `store/`, `helper/`, `host/`, `protocol/`;
`testkit`), React 19 + vitest + Playwright (`ui/`), the claude-artifacts pages (P0).

**Spec:** `docs/design/2026-12-04-core-direction-design.md`: §5 P0, §5 PR (the gaps, the
approach, acceptance), §3, §8.1 (canvas first), §8.2 (scope), §9 (the starting values, settled
below). Mock reference until the boards exist: <https://claude.ai/artifact/KP1y8oNrYdQ6zFTxXsyEPn>.
The map: <https://claude.ai/artifact/6AitY5nLiLfGc8EK8hph9F>. The canvas: "Jarvis user flow"
(<https://claude.ai/artifact/HtbWVw2mDJQ2YcLZ8csKpV>).

## Global Constraints

- **Store schema 12, once** (Task 2). A store of schema 11 opens; an engine of schema 11 refuses a
  store of schema 12, as today.
- **`HELPER_PROTOCOL` 10, once** (Task 6). WSL and ssh machines get the new helper through the
  existing reinstall (`wsl::ensure_helper`, `ssh::ready_helper`). This plan bumps the engine's
  crate version to `0.7.7` because the helper changed (the new frames and `--owner`): the helper is
  replaced by its version only, so a machine with the 0.7.6 helper would keep it (Ruling R22).
- **`PROTOCOL_VERSION` 49, once** (Task 9 bumps it and adds row 49 to `BINDINGS_BY_PROTOCOL`).
  Tasks 10 and 13 change exported types and update row 49's hash. The merged branch adds one row.
  Tasks 2 to 8, 11, 12 and 15 change no frame: a task that finds it must change one stops and asks.
- **The values (§9, settled):**
  - sweep minimum age 10 minutes; the sweep runs at engine start, at each helper connect, and
    every 15 minutes;
  - disk floor: the smaller of 10 GB and 5 % of the disk, on each clone folder (call: a 64 GB
    disk would else wait for ever); memory floor: 2 GB available, or high memory pressure;
  - builds at once: Auto = machine memory / 4 GiB, at least 1, at most 8; model calls at once: 4;
    both 1 to 8 in Machines;
  - archive ended items after 30 days; keep 500 history lines on an ended item; rotate
    `routing.jsonl` at 10 MiB and keep 3 files; kept worktrees are listed after 14 days.
- **Removal only by the record.** In this plan nothing outside today's clean-up removes anything.
  The sweep reports. A thing that the record does not name is never removed, in this plan or later
  (anti-goal 7: a person's own `claude --worktree` lives in `.claude/worktrees/` too).
- **A machine that does not answer is unknown, never absent** (`work/workers.rs:3086-3088`).
- **Running work is never stopped by a floor or a limit.** Floors and limits only make new work
  wait, and every wait has a name the HUD shows.
- **Design parity (CLAUDE.md).** HUD steps wait for Task 8's boards, reviewed by the maintainer.
  Each HUD step adds desktop 1440×900, 1280×800 and phone 390×844 shots to `ui/e2e/parity.spec.ts`.
  Colour says who acts: a wait for room or a place is the HELD colour of board 0.1.
- **Words.** HUD text is Simplified Technical English. New words: **room** (free disk and memory
  of a machine), **build place**, **model place**, **the record** (what Jarvis made), **the
  sweep**, **leftover** (a thing the record names whose item ended). Never "garbage", "orphan" or
  "zombie" in the HUD.
- **No organisation names. No private value** (user name, host name, path under a home) in a
  fixture, a test or a log line of a test: use `/home/user/…` and invented host names.
- **TDD; scoped retesting** (CLAUDE.md). Red test first; a report says when a test went green
  without a red run. Each task runs `cargo fmt --check`, clippy (`--workspace --all-targets
  --all-features --locked -- -D warnings`) and only the tests it names. No `cargo nextest run
  --workspace`, no root `npm test` per task. Reviewers use `CARGO_TARGET_DIR=target/review`.
- **Implementers** never push, never run a real `claude`, `gh`, `docker` or `tailscale`, never
  touch `~/.claude.json`. Tests set `CLAUDE_CONFIG_DIR` and use `testkit` fakes.
- **Briefs name the skills:** `jarvis-app` first, `rust-best-practices` (engine, testkit),
  `domain-driven-design` and `implementing-domain-driven-design` (`engine/src/domain/`,
  `engine/src/protocol/`, `ui/src/model/`), `vercel-react-best-practices`, `tailwind-css`,
  `vitest`, `vercel-composition-patterns` (`ui/src/components/`), `playwright-cli` (`ui/e2e`).
  A crate API the repo does not use yet (rustix `fs`, windows-sys `Win32_Storage_FileSystem`,
  `Win32_System_SystemInformation`) is looked up with context7 first.

## Review Focus

1. **A machine that does not answer while the sweep reads it.** Its records stay; the panel says
   "Jarvis cannot reach this machine"; nothing on it is reported as a leftover. Test: Task 13
   `an_unanswered_machine_is_unknown_never_absent`.
2. **A person's own worktree or session in `.claude/worktrees/gh-*`** that the record does not
   name. It is listed as "not made by Jarvis's record", never as a leftover. Test: Task 13
   `a_worktree_the_record_does_not_name_is_never_a_leftover`.
3. **A start in flight:** the worktree exists and no session landed yet. Not a leftover for 10
   minutes. Test: Task 13 `a_start_younger_than_ten_minutes_is_left_alone`.
4. **The disk fills while a Worker builds, then frees.** The Worker goes on; new starts wait with
   DISK; when the disk frees, the held item starts with no action of the user. Test: Task 9
   `a_held_item_starts_when_the_disk_frees`.
5. **The engine restarts while calls wait for a place.** No place is lost and none is counted
   twice: Worker leases are rebuilt from the first agents poll. Test: Task 10
   `places_are_rebuilt_from_the_busy_workers_after_a_restart`.

## Starting facts (recorded 2026-12-04 on `54380d9`, main `b3e22a0` plus the design)

- **F1 · `claude stop` and background shells** (checked by the controller, `claude` 2.1.336, three
  real `--bg` sessions in this repository, then removed). Each background shell of a session runs
  in its own process session (`setsid`); after `claude stop <id>` the session's process is gone and
  its background shells keep running, adopted by init. `claude rm <id>` ends them, also after a
  stop. So a stopped session's dev server keeps serving until `claude rm`, and today's clean-up,
  which runs `claude rm` for every recorded id, ends them.
- **F2 · versions.** `SCHEMA` 11 (`store/mod.rs:69`), `PROTOCOL_VERSION` 48
  (`protocol/mod.rs:78`), `HELPER_PROTOCOL` 9 (`host/protocol.rs:45`), engine `0.7.6`.
- **F3 · the record today.** `SessionLogs {item, repo, name, sessions, ids, cleaned_at, host}`
  (`domain/log_purge.rs:64-88`), on `HudState.session_logs` (engine-only). It is born only when a
  session or job id lands (`log_purge::noted`, `:122`), so a failed start leaves no record. A
  `kept` line never starts the purge clock; `batch_remove.rs:64-72` refuses to remove a batch while
  a record has no `cleaned_at`.
- **F4 · end paths without clean-up:** `rules.rs:3818-3825` (`closed_read`, PR closed while the
  issue reads done), `:3888-3904` (cherry-pick merge outside `FollowUp`, `:3903`), `:3910-3921` and
  `:3982-3993` (`merged_line_only`: `MERGED_SHOWN`, `MERGED_ON_GITHUB`), `answers.rs:1194-1204`
  ("Leave it blocked"), `rules.rs:9799-9821` (`start_failed`). The paths that do clean up:
  `skip_clean_up` (`:4183`), `after_merge_clean_up` (`:4129`), `merge_clean_up` (`:4157`),
  `clean_up_work_of` (`:4357`).
- **F5 · one-shot calls.** All in `work/executor.rs` (`run`, `:120`): checks and own commands are
  helper commands; review, own review, fresh agent, QA author, automated QA run, plan review,
  design check, setup read and issue draft are `claude -p` (`rate::run_print`, `rate.rs:227`).
  Only ratings share a limit (`RATINGS_AT_ONCE` 3, a semaphore in `work::Machine`, used in
  `queue.rs:538-546`). `usage_hold::one_shot_call` (`rules/usage_hold.rs:56`) lists the paid ones.
- **F6 · waits.** `StartWait` (`question.rs:381`, 10 values) is exported; its doc is the TS type's
  text. The snapshot's `holds` is parsed back from each item's `next` line (`dispatch::hold_of`,
  `:1480-1529`, by line prefix; the words in `fixtures/hud-lines.json`). The UI fake re-implements
  it (`ui/src/transport/fixture.ts:1816`, `fixtureHolds`). HUD words: `ui/src/model/held.ts:25`
  (`WORDS`, a `Record<StartWait, HeldReason>`), the start card footer `startCard.ts:379`.
- **F7 · host facts.** `HostFacts {state, probe, auth, scan, os}` (`host/mod.rs:135-146`) is live.
  The probe runs at connect and on Rescan or Settings only, never on a timer. `Probe` is `Eq` and
  exported; `HostFacts::apply` strips its clock so the snapshot does not churn. No code reads disk,
  memory, boot id or a process start time. Engine deps: rustix 1.1.6 with `process` only; windows-
  sys 0.61.2 without the storage and system-information features.
- **F8 · host settings** travel whole in `hosts.set` (`HostSettings`, `domain/host.rs:133-160`:
  `agents_at_once` 1..=4 default 2, `agents`), checked by `HostSettings::refusal` (`:188`). The
  dispatch reads `domain::host::Machine` (`host.rs:545-556`).
- **F9 · the helper.** Calls run in their own process group (`exec.rs:224-234`); the call map is
  `helper/server.rs` (`calls`, `:214`); `GRACE` 5 s; `shut_down` (`:943`) kills every group. Dev
  servers: `helper/serve.rs` (`process_group(0)`, pid only logged). Stage folder:
  `<state_dir>/attachments/<folder>` (`stage.rs:21`, `:52`), never deleted. QA run folder
  `qa-run-<item>-<ms>` (`qa_run.rs:372`), plan `plan-<item>`, design `design-<item>` and
  `design-<item>-shots-<head12>`. Ports: connect only, no pid (`helper/ports.rs:15`).
- **F10 · the QA server today.** A `qa-serve:` resume asks the Worker's own session to start a dev
  server (`checks.rs:392`, `rules.rs:8533`, `worker.frame.md:19`); the engine reads `QA: <url> @
  <sha>` (`rules.rs:11239`). `Work::Serve` only keeps the repository's shared dev server and the
  Parts' servers up (`work/workers.rs:2875`, `DevServers`). Previews and extra instances
  (`qa_preview.rs`, `MAX_INSTANCES` 4) are asked of the session too.
- **F11 · sessions.** `idle_session_stop` (`commands.rs:1350`) stops a `Done` Worker's job only.
  `WorkContext.idle_sessions` (`rules.rs:264`) frees an agent place for a session read idle at two
  polls. `SessionActivity::Idle` covers a turn end, a usage cut and a permission wait
  (`item.rs:139`).
- **F12 · the store's growth.** `History {lines, skipped}` (`item.rs:1232`) has no cap;
  `routing_log::append` (`store/routing_log.rs:37`) never rotates; assets are deleted only by
  `asset.delete`; Done batches and their items stay in `store.json` for ever (`batch_report::reports`
  builds each Done batch's report from `state.items`).
- **F13 · WSL** (checked here). `MemTotal` in the distro is the VM's limit. The distro's disk lives
  under `BasePath` of `HKCU\Software\Microsoft\Windows\CurrentVersion\Lxss\<guid>` (the entry whose
  `DistributionName` equals `$WSL_DISTRO_NAME`), on a Windows drive that `statvfs` reads through
  `/mnt/<letter>`. `/proc/pressure/memory` exists.

## Changes from the design (calls; the maintainer reviews them with the plan)

- **No deletion of `assets/pr-<n>` or `jarvis/flows-*` branches.** A merged PR's body shows its
  screenshots from `assets/pr-<n>`; deleting the branch breaks that page. Both are on GitHub, not
  on the user's disk, so the rule (no full disk, no OOM) does not need it.
- **Archive by batch.** A Done batch moves to the archive only when all its items are due, with its
  report written into the archive line; the HUD stops listing it. A loose ended item moves alone.
  So no live report reads the archive (the design said "the batch report reads archived items").
- **History cap on ended items only.** Live items read old markers (`clean_up::sent_at`,
  `qa::qa_line_of`); a cap there could drop one. An ended item whose clean-up landed keeps its
  newest 500 lines.
- **Old helper binaries.** The helper installs in place by rename (`wsl.rs`, `ssh.rs`); only a
  `.new` file of a failed install can stay. Task 15 removes it; nothing else is needed.
- **No cgroup scopes in this plan.** The design's per-Worker memory limit (`systemd-run --user
  --scope`) depends on a fact nobody checked: that a user systemd runs in WSL and on the other
  machines. It gets its own small plan after that check. The floors and the build limit of this
  plan keep memory bounded without it.

## Order and owners

- **Branch:** `feat/bounded-resources` from `main` at `832b010` (release 0.13.1), with the design
  commit picked onto it. Task 0 commits this plan there.
- **Tracks** (at most 3 building agents at once, `docs/dev-env.md`):
  - A · store and end paths: Task 2 → 3 → 4 → 5 (`store/mod.rs`, `rules.rs`).
  - B · helper: Task 6 → 7 (`host/protocol.rs`, `helper/`).
  - C · HUD gate: Task 8 (controller, the canvas), beside A and B.
  - D · guards and limits: Task 9 (needs 6 and 8) → 10.
  - E · sessions: Task 11 (needs 3) → 12 (`rules.rs`, after Track A's `rules.rs` edits land).
  - F · sweep: Task 13 (needs 2, 3, 6) → 14 (needs 8, 13); Task 15 any time after 6.
  - G · one release after Task 13 ships: Task 16; then Task 17.
- **Shared files.** `rules.rs`: Tasks 3, 11, 12 in that order. `dispatch.rs` and `held.ts`: 9 then
  10. `HostSettings`: Task 10 only. `fixtures/hud-lines.json`: 9 then 10.
- **Task 1 (P0)** is the controller's and runs beside everything.

---

### Task 0: Commit the plan

- [ ] **Step 1:** `git switch -c feat/bounded-resources origin/main`, then pick the design commit.
- [ ] **Step 2:** Commit `docs/plans/2026-12-04-bounded-resources-plan.md` alone. Make
  `.superpowers/sdd/2026-12-04-bounded-resources-plan/progress.md` (local only) with the task list.

### Task 1 (P0): Draw the map again on the new main (controller)

**Files:** the two scratch pages (`jarvis-map/index.html`, `jarvis-core/index.html`), republished
to their artifacts; no repository file.

- [ ] **Step 1:** For each claim on the two pages, check it on `54380d9`. Correct the claims of
  design §7: usage-limit stall handled (#132, #136), CI not started handled (#152), Retry reasons
  in history, the keep-worktrees setting, hooks off, `MAX_ESCALATIONS` 2 at `routing.rs:634`,
  dispute stops on a card, ports read on every machine. Add F1 (`claude stop` keeps background
  shells).
- [ ] **Step 2:** Render both pages on desktop and phone with the scratch Playwright check; no
  Mermaid error, no clipped diagram.
- [ ] **Step 3:** Republish both artifacts (`base_version` from `get_artifact`). Send the
  maintainer the two links and a list of what changed (one line per claim). The maintainer
  accepts P0.

### Task 2: The record is written before Jarvis makes a thing (schema 12)

**Files:**
- Modify: `engine/src/domain/log_purge.rs` (`SessionLogs`, `note`, `noted`), `engine/src/domain/rules.rs:3384-3400` (`session_logs`), `engine/src/store/mod.rs` (`SCHEMA`, `migrated`, module doc)
- Create: `fixtures/stores/schema-11-records.json` (a schema-11 store with two records, one kept)
- Test: `engine/src/domain/log_purge.rs` tests, `engine/src/store/` tests

**Interfaces:**
- Produces, on `SessionLogs` (all `#[serde(default, skip_serializing_if = …)]`):
  - `pub made_at: Option<u64>`: epoch ms of the commit that first named the record.
  - `pub kept_at: Option<u64>`: epoch ms of its `clean_up::kept` line; none before it.
  - `pub branch: Option<String>`: the item's own branch (issue #89) when it is not `worktree-<name>`.
  - `pub stages: Vec<String>`: helper stage folders made for this item (`qa-run-…`, `plan-…`, `design-…`).
- Produces: `pub(crate) fn noted(before: &HudState, next: &mut HudState, work: &[Work], now: &Timestamp)`.
  A Work that starts, resumes or pins a worktree for `(item, name)` makes or refreshes the record;
  a Work that stages a folder adds the folder to `stages`. A `kept` line sets `kept_at`.
- Produces: `SCHEMA = 12`, `SCHEMA_BEFORE_RECORDS = 11`, `fn migrate_records(file: &mut StoreFile)`
  (typed; sets nothing; the stamp of `SCHEMA` moves to it).

- [ ] **Step 1: Write the failing tests** in `log_purge.rs`:
  - `a_start_makes_the_record_before_a_session_lands`: a patch whose work starts `gh-7` →
    `session_logs` has one record for `gh-7` with `made_at == Some(now)`, `sessions` empty.
  - `a_planner_pin_makes_the_record_of_the_plan_worktree`: name `gh-7-plan`.
  - `a_staged_folder_is_recorded`: a QA run work → `stages == ["qa-run-<item>-<ms>"]`.
  - `a_kept_line_sets_kept_at_and_never_starts_the_purge_clock`: `kept_at == Some(key)`,
    `cleaned_at == None`.
  - `a_record_without_a_landed_session_stays_while_its_item_lives` and
    `…_is_dropped_with_its_item_only_after_its_clean_up` (a record whose item left the state and
    whose `cleaned_at` is none stays, so the sweep can still name it).
- [ ] **Step 2:** Run `cargo nextest run -p jarvis-engine --lib log_purge`. Expected: FAIL.
- [ ] **Step 3:** Implement. `session_logs` passes `patch.work`. Change the `retain` at `:155`:
  keep a record while its item lives, or while `cleaned_at` is none (call: a record is the only
  name of a leftover; dropping it hides it from the sweep).
- [ ] **Step 4: Write the failing store test** `a_schema_11_store_opens_as_12_with_its_records`
  (open `fixtures/stores/schema-11-records.json`, records equal, `schema == 12` after the write).
  Run `cargo nextest run -p jarvis-engine --lib store`. Expected: FAIL. Implement. Expected: PASS.
- [ ] **Step 5:** Run both modules, fmt, clippy. Commit "Record what Jarvis makes before it makes it (schema 12)".

### Task 3: Every end of an item cleans up (gaps 4 and 5)

**Files:**
- Modify: `engine/src/domain/rules.rs` (`closed_read` `:3818`, the cherry-pick arm `:3903`, `merged_line_only` `:3982`, `start_failed` `:9799`), `engine/src/domain/answers.rs:1194-1204`, `engine/src/domain/clean_up.rs`
- Test: `engine/src/domain/rules/tests/` (a new file `end_paths.rs`)

**Interfaces:**
- Consumes: Task 2's `kept_at`, `made_at`.
- Produces: `pub(crate) fn leftovers(state: &HudState) -> Vec<(ItemId, WorkerName)>` in
  `clean_up.rs`: records whose item is ended (Done, Skipped, left blocked, or gone from the state),
  with `cleaned_at` and `kept_at` none.
- Each end path calls the existing `skip_clean_up` (a live Agent or Worker) or `merge_clean_up`
  (after a merge), so the write guard, the unpushed-work rule and the Keep/Remove card stay as
  they are. `start_failed` sends `clean_up_work_of(id, item, name, false)` for the recorded name
  (the planner's pinned worktree included) and keeps its Blocked line.

- [ ] **Step 1: Write the failing tests**, one per path. Each builds the item at that end, applies
  it, and asserts `patch.work` holds `Work::CleanUp { name: "gh-<n>", .. }` (behind the `Stop` of a
  live session), then applies `WorkOutcome::CleanedUp { outcome: Ok(CleanUp::Removed), .. }` and
  asserts `leftovers(&state).is_empty()`:
  - `a_pr_closed_while_the_issue_is_done_cleans_up`
  - `a_merge_shown_only_cleans_up`, `a_merge_on_github_before_the_yes_cleans_up`
  - `a_cherry_pick_merge_outside_the_follow_up_cleans_up`
  - `leave_it_blocked_cleans_up`
  - `a_failed_start_cleans_up_the_pinned_worktree` (records `gh-7` and `gh-7-plan`; both cleaned)
  - `under_the_write_guard_each_end_path_writes_would_clean_up_only`
- [ ] **Step 2:** Run `cargo nextest run -p jarvis-engine --lib end_paths`. Expected: FAIL.
- [ ] **Step 3:** Implement the five calls and `leftovers`.
- [ ] **Step 4:** Run `--lib end_paths`, `--lib clean_up`, `--lib batch_remove`. Expected: PASS.
- [ ] **Step 5:** fmt, clippy. Commit "Clean up at every end of an item".

### Task 4: The store's files stay bounded

**Files:**
- Modify: `engine/src/store/routing_log.rs`, `engine/src/domain/item.rs` (`History`), `engine/src/domain/rules.rs` (the Board commit's ended-item pass), `engine/src/store/mod.rs` (assets), `engine/src/stdio/actor.rs` (the asset collection at start and every 24 h)
- Test: the same modules

**Interfaces:**
- `pub const ROTATE_AT: u64 = 10 * 1024 * 1024; pub const KEEP_FILES: usize = 3;` in
  `routing_log.rs`. `append` renames `routing.jsonl` → `.1` (`.1` → `.2`, `.2` → `.3`, the old `.3`
  is deleted) before a write that would pass `ROTATE_AT`.
- `pub(crate) const ENDED_HISTORY_LINES: usize = 500;` and `pub(crate) fn trim_ended(&mut self)` on
  `History`: keeps the newest 500 lines. Called at a Board commit for each Done or Skipped item
  whose record has `cleaned_at` (or has no record).
- `pub fn collect_assets(&mut self, now: &Timestamp) -> Result<(u32, Commit), StoreError>` on
  `Store`: deletes each asset that no inbox doc and no open Question names and that is older than
  1 hour (call: a screenshot read just now is named a moment later). `AssetRecord` gains
  `#[serde(default)] pub stored_at: Option<u64>`; an asset without it is treated as old.

- [ ] **Step 1: Write the failing tests:** `routing_log_rotates_at_ten_mib_and_keeps_three_files`
  (write past the limit four times in a temp dir; files `.1`, `.2`, `.3` and the live one; no
  `.4`); `an_ended_items_history_keeps_its_newest_500_lines`; `a_live_items_history_is_never_trimmed`;
  `collect_assets_keeps_what_a_doc_or_a_question_names`; `collect_assets_keeps_an_asset_younger_than_an_hour`.
- [ ] **Step 2:** Run `--lib routing_log`, `--lib item`, `--lib store`. Expected: FAIL.
- [ ] **Step 3:** Implement. The actor runs `collect_assets` at start and every 24 h.
- [ ] **Step 4:** Run the same. Expected: PASS. fmt, clippy. Commit "Bound the routing log, ended histories and assets".

### Task 5: Archive ended work after 30 days

**Files:**
- Create: `engine/src/domain/archive.rs`, `engine/src/store/archive.rs`
- Modify: `engine/src/store/mod.rs`, `engine/src/domain/rules.rs` (the Board commit)
- Test: both new files

**Interfaces:**
- `pub(crate) const ARCHIVE_DAYS: u64 = 30;`
- `pub(crate) struct Due { pub batches: Vec<BatchId>, pub items: Vec<ItemId> }` and
  `pub(crate) fn due(state: &HudState, now: &Timestamp) -> Due`: a Done batch whose every item is
  Done or Skipped, has no live Worker, has no record without `cleaned_at`, and whose newest line is
  30 days old; a loose item (no batch) with the same conditions. A record with `kept_at` blocks it
  (the kept worktree must stay visible).
- `pub(crate) fn append(dir: &Path, batch: Option<(&Batch, &BatchReport)>, items: &[(ItemId, Item)]) -> io::Result<()>`
  in `store/archive.rs`: one JSON line to `archive/archive.jsonl`, rotated at 10 MiB, 5 files kept.
- The Board commit takes `due` out of the state in the same commit, after the archive line is
  written (the line first, as `put_asset` writes bytes first).

- [ ] **Step 1: Write the failing tests:** `a_done_batch_moves_whole_after_thirty_days`;
  `a_batch_with_one_item_still_running_stays`; `a_loose_ended_item_moves_alone`;
  `a_kept_worktree_keeps_its_item`; `the_archive_line_holds_the_batch_report`;
  `the_archive_rotates_and_keeps_five_files`.
- [ ] **Step 2:** Run `--lib archive`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run `--lib archive`, `--lib batch_report`. Expected: PASS. fmt, clippy. Commit "Archive ended work after 30 days".

### Task 6: Five helper frames (`HELPER_PROTOCOL` 10)

**Files:**
- Modify: `engine/src/host/protocol.rs`, `engine/src/host/client.rs`, `engine/src/helper/server.rs`, `engine/src/helper/stage.rs`, `engine/src/work/qa_run.rs`, `engine/src/work/workers.rs` (`clean_up_worktree`), `engine/Cargo.toml` (rustix feature `fs`; windows-sys features `Win32_Storage_FileSystem`, `Win32_System_SystemInformation`)
- Create: `engine/src/helper/room.rs`, `engine/src/helper/procs.rs`
- Test: those files; `engine/src/host/` tests

**Interfaces** (requests and replies in `HelperRequest`/`HelperReply`, serde as the others):
- `Room { id, folders: Vec<PathBuf> }` → `Room { id, room: Room }`;
  `pub struct Room { pub disks: Vec<DiskRoom>, pub memory: Option<MemoryRoom> }`,
  `pub struct DiskRoom { pub folder: PathBuf, pub free: u64, pub total: u64 }`,
  `pub struct MemoryRoom { pub available: u64, pub total: u64, pub pressure_high: bool }`.
  - Linux: `rustix::fs::statvfs` (`f_bavail * f_frsize`); `/proc/meminfo` `MemAvailable` and
    `MemTotal`; `pressure_high` when `/proc/pressure/memory`'s `full avg10` ≥ 5.0 (call).
  - In WSL also one `DiskRoom` for the Windows drive that holds the distro's disk (F13), read once
    per helper with `powershell.exe -NoProfile -Command …` and cached.
  - macOS: `statvfs`; `sysctl -n hw.memsize kern.memorystatus_level kern.memorystatus_vm_pressure_level`:
    `available = memsize × level / 100`, `pressure_high` when the pressure level ≥ 2. Not verified
    here: the task's test runs on the `macos-15` CI job.
  - Windows: `GetDiskFreeSpaceExW`, `GlobalMemoryStatusEx` (`ullAvailPhys`); `pressure_high` false.
- `Stages { id }` → `Stages { id, stages: Vec<StageInfo> }`, `StageInfo { folder: String, bytes: u64, modified_ms: u64 }`.
- `Unstage { id, folder: String }` → the existing empty success reply. Refuses a name that
  `is_stage_name` refuses and a symlinked folder.
- `Sizes { id, paths: Vec<PathBuf> }` → `Sizes { id, bytes: Vec<Option<u64>> }`: a walk that does
  not follow links and stops at 10 s (`None` past it). Paths must be inside a clone root.
- `Procs { id, roots: Vec<PathBuf> }` → `Procs { id, procs: Vec<ProcInfo>, supported: bool }`,
  `ProcInfo { pid: u32, root: PathBuf, command: String }`: processes whose working folder is inside
  a root. Linux `/proc/<pid>/cwd`; macOS `lsof -a -d cwd -Fpn` (not verified here); Windows
  `supported: false`.
- Client fns: `room`, `stages`, `unstage`, `sizes`, `procs` on `HostClient`, as `read` is.
- `HELPER_PROTOCOL = 10`, with its doc line.
- After `with_shots` reads the screenshots, `work/qa_run.rs` calls `unstage(folder)`.
  `clean_up_worktree` unstages each of the record's `stages` at its end.

- [ ] **Step 1: Write the failing tests:** `room_reads_this_machines_disk_and_memory` (`total > 0`,
  `free <= total`, `available <= total`); `unstage_refuses_a_name_outside_the_stage_folder`
  (`..`, `a/b`, a symlink); `stages_lists_each_folder_with_its_size`;
  `sizes_never_follows_a_link_and_refuses_a_path_outside_the_clones`;
  `procs_finds_a_child_whose_working_folder_is_under_the_root` (`cfg(unix)`: spawn `sleep 30` in a
  temp dir, assert its pid, kill it); `a_qa_run_folder_is_gone_after_its_shots_are_read` (fake
  host); `the_helper_protocol_is_10`.
- [ ] **Step 2:** Run `--lib helper`, `--lib host`, `-E 'test(qa_run)'`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run the same. Expected: PASS. fmt, clippy. Commit "Add the room, stages, unstage, sizes and procs helper frames".

### Task 7: A new helper stops what an old one left (pid files)

**Files:**
- Create: `engine/src/helper/pids.rs`
- Modify: `engine/src/helper/exec.rs` (`spawn`), `engine/src/helper/serve.rs`, `engine/src/helper/server.rs` (start, call end), `engine/src/host/mod.rs` (`launcher_of`: the `--owner` argument)
- Test: `pids.rs`

**Interfaces:**
- The engine starts every helper with `--owner <16 hex>`: the first 16 hex characters of the SHA-256
  of its data folder's path. A second Jarvis has another owner.
- `cfg(unix)` only (Windows job objects already end a call's tree with the helper).
- `pub(crate) struct PidFile { pub pid: u32, pub group: u32, pub boot_id: String, pub started: String }`;
  files at `<state_dir>/calls/<owner>/<call id>.json`, written after spawn, deleted when the call
  ends. Linux: `boot_id` from `/proc/sys/kernel/random/boot_id`, `started` = field 22 of
  `/proc/<pid>/stat`. macOS: `boot_id` = `sysctl -n kern.boottime`, `started` = `ps -o lstart= -p <pid>`.
- `pub(crate) async fn reap(dir: &Path) -> Vec<String>` at helper start: for each file of its own
  owner, when `boot_id` and `started` still match, TERM the group, wait `GRACE`, KILL; then delete
  the file. A mismatch deletes the file and signals nothing. Returns lines for the helper's log.

- [ ] **Step 1: Write the failing tests:** `a_recorded_group_of_this_boot_with_the_same_start_is_stopped`
  (spawn `sleep 60` in its own group, write its file, `reap`, the pid is gone);
  `a_pid_with_another_start_is_never_signalled` (same, `started` changed: still alive);
  `another_boot_is_never_signalled`; `another_owners_files_are_left_alone`.
- [ ] **Step 2:** Run `--lib pids`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run `--lib pids`, `--lib exec`. Expected: PASS. fmt, clippy. Commit "Stop the process groups a dead helper left".

### Task 8: The boards (controller; the maintainer reviews before any HUD step)

**Files:** the canvas "Jarvis user flow" (artifact `HtbWVw2mDJQ2YcLZ8csKpV`, ask the maintainer for
access) or, without access, a board page beside the mock page.

- [ ] **Step 1:** Board 0.1: four HELD words, in board 0.1's HELD colour (Jarvis waits; the user does not act): `disk` "DISK FULL",
  `memory` "LOW MEMORY", `buildPlace` "BUILD PLACE", `callPlace` "MODEL PLACE" (these are the
  proposals; the board's words win), each with its "What holds work now" line.
- [ ] **Step 2:** The Machines board: under "Agents at once", the steppers "Builds at once" (Auto,
  1–8; Auto shows its value, "Auto (3)") and "Model calls at once" (1–8); one room line per machine
  ("120 GB free · 9.1 GB memory free", red under a floor).
- [ ] **Step 3:** The resource panel (report only): per machine, Sessions, Worktrees (size, item,
  kept and its age), Servers and ports, Processes in worktrees, Containers, and "Not in Jarvis's
  record" (listed, never removed). An unreachable machine shows "Jarvis cannot reach this machine".
  Desktop and phone.
- [ ] **Step 4:** Send the maintainer the board links. Record the approval (or the changes) in
  `progress.md`. Tasks 9 (HUD steps), 10 (HUD steps) and 14 wait for it.

### Task 9: Low disk or memory stops new work (`PROTOCOL_VERSION` 49)

**Files:**
- Create: `engine/src/domain/room.rs`, `engine/src/work/room.rs`
- Modify: `engine/src/domain/question.rs` (`StartWait`), `engine/src/domain/dispatch.rs` (`Held`, `wait`, `hold_of`), `engine/src/domain/host.rs` (`Machine`), `engine/src/host/mod.rs` (`HostFacts.room`), `engine/src/protocol/mod.rs` (version, row 49, `machines`, `item_views`, `holds`), `engine/src/protocol/event.rs` (`HostView.room`), `engine/src/work/executor.rs`, `fixtures/hud-lines.json`, `ui/src/model/held.ts`, `ui/src/model/startCard.ts`, `ui/src/transport/fixture.ts` (`fixtureHolds`), `ui/src/protocol/version.ts`, `ui/e2e/parity.spec.ts`
- Test: `domain/room.rs`, `dispatch.rs` tests, `ui/src/model/held.test.ts`, `ui/src/transport/fixture.test.ts`

**Interfaces:**
- `pub(crate) const DISK_FLOOR_BYTES: u64 = 10 * 1_000_000_000; pub(crate) const DISK_FLOOR_PERCENT: u64 = 5; pub(crate) const MEMORY_FLOOR_BYTES: u64 = 2 * 1_000_000_000;`
- `pub enum Low { Disk { folder: PathBuf, free: u64 }, Memory { available: u64 } }` and
  `pub(crate) fn low(room: &Room) -> Option<Low>`: disk floor = min(`DISK_FLOOR_BYTES`, 5 % of
  `total`); memory under the floor or `pressure_high`. Disk first.
- `StartWait::Disk`, `StartWait::Memory` (doc names DISK FULL, LOW MEMORY). `Held::Room(HostName, Low)`
  → those. `domain::host::Machine` gains `low: Option<Low>`. Line words: `"waitsForDisk": "waits for free disk on "`,
  `"waitsForMemory": "waits for free memory on "`.
- `work/room.rs`: reads `room` for each up host every 15 s while it has a followed Worker or a
  held item, else every 5 min, and right before a start or a build call when the last read is
  older than 15 s. Folders: the host's clone roots. The fact lives in `HostFacts.room` (not in
  `Probe`).
- Live waits of one-shot work: `Live.waits: BTreeMap<ItemId, StartWait>`, set and cleared by
  `WorkOutcome::Waits { item: ItemId, wait: Option<StartWait> }`; `item_views` and `holds` read it
  beside `hold_of`. The executor sends it when checks, an own command, an automated QA run or a dev
  server start wait for room. Task 10 uses the same channel.
- `HostView.room: Option<RoomView>`, `RoomView { disk_free_gb: Option<u32>, memory_free_tenths_gb: Option<u32>, low: bool }` (R8: none = not read)
  (rounded so the snapshot changes rarely).

- [ ] **Step 1: Write the failing engine tests:** `the_disk_floor_is_ten_gb_or_five_percent_whichever_is_less`
  (2 TB total, 9 GB free → low; 64 GB total, 4 GB free → not low; 64 GB, 3 GB → low);
  `high_pressure_is_low_memory`; `a_start_waits_for_disk_under_the_floor` (`StartRow.waits ==
  Some(StartWait::Disk)`, its `next` line starts "waits for free disk on "); `a_running_worker_is_not_stopped_under_the_floor`
  (no `Work::Stop`); `a_held_item_starts_when_the_disk_frees` (Review Focus 4);
  `the_disk_and_memory_lines_are_the_huds` (beside `the_place_lines_are_the_huds`).
- [ ] **Step 2:** Run `--lib room`, `--lib dispatch`. Expected: FAIL.
- [ ] **Step 3:** Implement the engine side; bump `PROTOCOL_VERSION` to 49 in both places; add row 49;
  regenerate the TS bindings.
- [ ] **Step 4: (after Task 8's approval) Write the failing UI tests:** in `held.test.ts`, "disk and
  memory read the board's words"; in `fixture.test.ts`, "a start card holds an item for disk".
  Run `(cd ui && npx vitest run src/model/held.test.ts src/transport/fixture.test.ts)`. FAIL.
  Implement `WORDS`, `HeldReason`, `startFooter`, `fixtureHolds`. PASS.
- [ ] **Step 5:** Parity shots of board 0.1's two new cells. `npm --prefix ui run check`. fmt, clippy.
  Commit "Hold new work when a machine is low on disk or memory".

### Task 10: Two limits for each machine

**Files:**
- Create: `engine/src/work/places.rs`, `engine/tests/build_limit.rs`
- Modify: `engine/src/domain/host.rs` (`HostSettings`, `refusal`, `Default`), `engine/src/domain/question.rs` (`StartWait`), `engine/src/work/executor.rs`, `engine/src/work/mod.rs` (`Machine`, the Worker start and resume), `engine/src/work/workers.rs` (the agents poll feeds the busy Workers), `engine/src/protocol/mod.rs` (row 49 hash), `fixtures/hud-lines.json`, `fixtures/samples/host-view-actions.json`, `fixtures/stores/*.json` with whole settings, `ui/src/model/machines.ts` (`sameSettings`, `withSettings`, `NO_SETTINGS`), `ui/src/components/settings/LimitsSection.tsx`, `ui/src/model/held.ts`, `ui/src/transport/fixture.ts`, `ui/e2e/parity.spec.ts`
- Test: `places.rs`, `engine/tests/build_limit.rs`, `host.rs` tests, `ui/src/model/machines.test.ts`, `LimitsSection.test.tsx`

**Interfaces:**
- `HostSettings` gains `#[serde(default)] pub builds_at_once: Option<u8>` (none = Auto) and
  `#[serde(default = "default_calls_at_once")] pub calls_at_once: u8` (4). Both 1..=8; `refusal`
  names them. Auto = `max(1, min(8, memory.total / 4 GiB))` from the last `Room`; 2 before the
  first read.
- `StartWait::BuildPlace`, `StartWait::CallPlace`. Line words `"waitsForABuildPlaceOn"`,
  `"waitsForAModelPlaceOn"`.
- `places.rs`:
  - `pub(super) enum Lease { Worker(ItemId), Run(String) }`
  - `pub(super) struct Places` with `pub(super) fn limits(&self, host: Option<&HostName>, builds: u8, calls: u8)`,
    `pub(super) fn busy_workers(&self, host: Option<&HostName>, items: BTreeSet<ItemId>)`,
    `pub(super) async fn build(&self, host: Option<&HostName>, lease: Lease, waits: impl Fn(bool)) -> Place`,
    `pub(super) async fn call(&self, host: Option<&HostName>, waits: impl Fn(bool)) -> Place`.
    `Place` releases on drop. `waits(true)` fires once when the call must wait; the executor turns
    it into `WorkOutcome::Waits` (Task 9).
  - Builds: checks, own commands, the automated QA run, and each Worker start or resume (its lease
    stays until the agents poll reads the session idle or stopped). Calls: review, own review,
    fresh agent, QA author, plan review, design check, setup read, issue draft. Ratings keep
    `RATINGS_AT_ONCE`.
  - A session that stays alive to serve a preview QA (Task 11's exception) keeps its Worker lease
    while it serves (design: it counts in the limit).

- [ ] **Step 1: Write the failing tests:** `ten_checks_on_one_host_never_pass_the_build_limit`
  (limit 2, ten acquirers, a shared counter's maximum is 2); `a_busy_worker_holds_a_build_place`;
  `a_call_waits_with_a_named_wait`; `places_are_rebuilt_from_the_busy_workers_after_a_restart`
  (Review Focus 5); `builds_at_once_auto_is_memory_over_four_gib`; `a_limit_outside_one_to_eight_is_refused`.
- [ ] **Step 2:** Run `--lib places`, `--lib host`. Expected: FAIL. Implement. Expected: PASS.
- [ ] **Step 3: Write the acceptance test** `engine/tests/build_limit.rs`:
  `n_items_that_reach_ready_together_never_pass_the_build_limit`. Six items with `fake-claude`
  reach READY at once; the repository's check command is a `testkit` script that records how many
  run at once in a file; builds at once 2. Assert the maximum is 2 and all six finish. Run
  `cargo build -p testkit --bins && cargo nextest run -p jarvis-engine -E 'binary(build_limit)'`.
  FAIL, then PASS after wiring the executor.
- [ ] **Step 4: (after Task 8's approval)** UI tests: the two steppers send `hosts.set` with the new
  fields; Auto shows its value; the two hold words. Run the touched vitest files. FAIL. Implement.
  PASS. Parity shots of the Machines board.
- [ ] **Step 5:** `npm --prefix ui run check`. fmt, clippy. Commit "Share builds and model calls in two limits for each machine".

### Task 11: The engine runs the QA dev server

**Files:**
- Modify: `engine/src/domain/rules.rs` (`qa_serve` `:8533`, the `QA:` arm `:11239`, the QA card's answer), `engine/src/domain/rules.rs` `enum Work` (two variants), `engine/src/work/workers.rs` (`DevServers`), `engine/src/work/executor.rs`, `engine/prompts/worker.frame.md:19`
- Test: `engine/src/domain/rules/tests/qa_server.rs` (new), `work/workers.rs` tests

**Interfaces:**
- `Work::ServeQa { item: ItemId, host: Option<HostName>, worktree: PathBuf, port: u16, sha: String, env: Vec<qa_port::ServerEnvValue> }`
  and `Work::StopQa { item: ItemId }`.
- `WorkOutcome::QaServed { item: ItemId, sha: String, outcome: Result<String, String> }`: `Ok(url)`
  writes the same line as today, `QA: <url> @ <sha>`, so everything after it is unchanged. `Err`
  goes the way a Worker's failed `qa-serve:` round goes today.
- The executor starts the repository's `DevServer.command` with helper `serve` in the item's
  worktree on `port` (the Worker's port or the fixed QA port, `qa_port::port_of_qa`), keeps the
  `ServeCall` in `DevServers` under the item, and stops it on `StopQa`, when the item leaves its
  QA step, and at clean-up.
- **The exception (call, design §5 PR):** a QA that asks a preview build or more than one instance
  (`qa_preview::serve_text`) still asks the session, as today. Line 19 of `worker.frame.md` stays
  for it only; its first sentence says so.

- [ ] **Step 1: Write the failing tests:** `checks_that_pass_serve_qa_from_the_engine` (work holds
  `ServeQa`, no `Resume` whose text starts `qa-serve:`); `the_qa_served_url_writes_the_qa_line`;
  `an_answered_qa_card_stops_the_qa_server`; `a_preview_qa_still_asks_the_session`;
  `a_qa_server_that_fails_to_start_goes_the_failed_round_way`.
- [ ] **Step 2:** Run `--lib qa_server`. Expected: FAIL.
- [ ] **Step 3:** Implement; a `DevServers` test with the fake helper: `the_qa_server_stops_on_release`.
- [ ] **Step 4:** Run `--lib qa_server`, `--lib checks`, `--lib qa_preview`, `-E 'test(dev_server)'`.
  Expected: PASS. fmt, clippy. Commit "Run the QA dev server from the engine".

### Task 12: A session stops when its turn ends

**Files:**
- Modify: `engine/src/domain/rules.rs` (where a `WorkerResult` lands), `engine/src/domain/commands.rs` (`idle_session_stop`)
- Test: `engine/src/domain/rules/tests/turn_end.rs` (new)

**Interfaces:**
- When a Worker's result line lands (READY, QA, FIXED, QUESTION, BLOCKED) the rules add
  `Work::Stop { id, then: None }` for its job. Not for a usage cut, not while a permission card is
  open, not while the session serves a preview QA (Task 11's exception), not when `worker.pending`
  already holds a resume. F1: `claude stop` keeps the session's background shells; `claude rm` at
  clean-up ends them.
- The next round resumes by `session_id` as today (`resume_argv`): no change.

- [ ] **Step 1: Write the failing tests:** `a_ready_line_stops_the_session`; `a_question_line_stops_the_session`;
  `a_usage_cut_does_not_stop_the_session`; `a_permission_wait_does_not_stop_the_session`;
  `a_session_that_serves_a_preview_is_not_stopped`; `the_next_round_resumes_a_stopped_session`.
- [ ] **Step 2:** Run `--lib turn_end`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run `--lib turn_end`, `--lib commands`, `--lib worker`. Expected: PASS. fmt, clippy.
  Commit "Stop a session when its turn ends".

### Task 13: The sweep reads and reports (engine)

**Files:**
- Create: `engine/src/domain/sweep.rs`, `engine/src/work/sweep.rs`
- Modify: `engine/src/protocol/event.rs` (snapshot `resources`), `engine/src/protocol/mod.rs` (row 49 hash), `engine/src/stdio/actor.rs` (start, helper connect, the 15-minute timer)
- Test: `domain/sweep.rs`, `engine/tests/sweep.rs` (new, with the fakes)

**Interfaces:**
- `pub(crate) const SWEEP_MIN_AGE: Duration = 10 min; pub(crate) const SWEEP_EVERY: Duration = 15 min; pub(crate) const KEPT_DAYS: u64 = 14;`
- `pub(crate) struct Reality { pub rows: Vec<AgentRow>, pub worktrees: Vec<WorktreeSeen>, pub stages: Vec<StageInfo>, pub procs: Vec<ProcInfo>, pub listening: Vec<u16>, pub containers: Vec<ContainerSeen> }`,
  `WorktreeSeen { clone: PathBuf, path: PathBuf, branch: Option<String>, bytes: Option<u64> }`,
  `ContainerSeen { id: String, name: String, working_dir: PathBuf }`;
  `pub(crate) enum Seen { Known(Reality), Unknown }`.
- `pub(crate) fn compare(state: &HudState, hosts: &HostList, seen: &BTreeMap<Option<HostName>, Seen>, now: &Timestamp) -> SweepReport`;
  `SweepReport { pub machines: BTreeMap<Option<HostName>, MachineReport> }`;
  `MachineReport { Unknown, Known { leftovers: Vec<Leftover>, kept: Vec<KeptWorktree>, unnamed: Vec<Unnamed>, live: LiveCounts } }`;
  records on a machine that is no longer in `HostList` go under that name with `Unknown`.
- A thing is named when a record names it: worktree `<clone>/.claude/worktrees/<name>`, branches
  `worktree-<name>` and `branch`, rows by `ids`, stage folders by `stages`, processes and
  containers by their worktree. A leftover is a named thing of an item in `clean_up::leftovers`
  (Task 3) whose record is older than `SWEEP_MIN_AGE`. `unnamed` holds `gh-*` rows, worktrees and
  stage folders that no record names, and processes in them.
- `work/sweep.rs` reads per up host: `claude agents --json --all`, `git worktree list --porcelain`
  in each clone of a repository with a setup, helper `stages`, `sizes`, `procs` (roots: the
  worktrees), `ports` (the setups' ports and Worker ranges), and `docker ps -a --format json` when
  `docker` is on the host's path (label `com.docker.compose.project.working_dir`). A read that
  fails makes that host `Unknown`.
- Snapshot: `resources: Vec<MachineResources>` (sizes in MB, ages in days). Nothing is removed and
  no history line is written.

- [ ] **Step 1: Write the failing tests** in `domain/sweep.rs`: `an_unanswered_machine_is_unknown_never_absent`
  (RF1); `a_worktree_the_record_does_not_name_is_never_a_leftover` (RF2);
  `a_start_younger_than_ten_minutes_is_left_alone` (RF3); `a_kept_worktree_is_listed_after_fourteen_days`;
  `a_record_on_a_removed_machine_is_listed_under_its_name`; `a_process_in_a_leftover_worktree_is_named_by_it`.
- [ ] **Step 2:** Run `--lib sweep`. Expected: FAIL. Implement `compare`. Expected: PASS.
- [ ] **Step 3: Write the acceptance test** `engine/tests/sweep.rs`:
  `after_every_end_path_the_sweep_finds_nothing_to_remove`. For each end path of Task 3, drive one
  item to it with `fake-github` and `fake-claude`, let the clean-up run, read reality with the fake
  helper, assert `leftovers` is empty on that machine. Run
  `cargo build -p testkit --bins && cargo nextest run -p jarvis-engine -E 'binary(sweep)'`. FAIL,
  then PASS after `work/sweep.rs`.
- [ ] **Step 4:** Regenerate the bindings; update row 49's hash. fmt, clippy. Commit "Sweep: compare the record with each machine and report".

### Task 14: The resource panel (HUD)

**Files:**
- Create: `ui/src/model/resources.ts`, `ui/src/components/settings/ResourcesPanel.tsx`
- Modify: the Machines section that Task 8's board names, `ui/src/transport/fixture.ts` (a `resources` fixture), `fixtures/parity.json`, `ui/e2e/parity.spec.ts`
- Test: `ui/src/model/resources.test.ts`, `ui/src/components/settings/ResourcesPanel.test.tsx`

**Interfaces:**
- Consumes: Task 13's `MachineResources` (generated TS).
- `export function resourceRows(resources: readonly MachineResources[]): readonly ResourceRow[]`:
  the board's groups in its order; sizes as "1.2 GB"; ages as "16 days"; an unknown machine is one
  row "Jarvis cannot reach this machine".
- Built from `ui/src/components/ui/` primitives (`.claude/rules/ui-components.md`). No button that
  removes (Part G adds them).

- [ ] **Step 1: Write the failing tests:** "an unknown machine reads Jarvis cannot reach this
  machine"; "a kept worktree shows its size and age"; "a thing not in the record is listed under
  its own heading"; the panel renders each group of the board.
- [ ] **Step 2:** Run the two files with vitest. FAIL. Implement. PASS.
- [ ] **Step 3:** Parity shots desktop and phone against the board. `npm --prefix ui run check`.
  Commit "Show each machine's resources".

### Task 15: What Jarvis leaves outside items

**Files:**
- Modify: `engine/src/stdio/remote.rs` (start), `engine/src/host/wsl.rs` and `engine/src/host/ssh.rs` (the `.new` file)
- Test: `engine/src/stdio/remote.rs` tests (with `fake-tailscale`), `wsl.rs`/`ssh.rs` tests

- [ ] **Step 1: Write the failing tests:** `at_start_with_the_remote_hud_off_jarviss_own_handler_is_removed`
  (fake-tailscale serves Jarvis's channel at `/` of 443; the engine starts with Remote HUD off;
  the handler is gone; a handler that is not Jarvis's stays, as `turn_off` decides today);
  `a_stale_new_helper_file_is_removed_before_an_install`.
- [ ] **Step 2:** Run `--lib remote`, `--lib wsl`, `--lib ssh`. FAIL. Implement (reuse `turn_off`'s
  rule). PASS. fmt, clippy. Commit "Remove Jarvis's own leftovers outside items at start".

### Task 16 (one release after Task 13 ships): The sweep removes what the record names

Gate: a release with Tasks 2 to 15 has run on the maintainer's machines for one release, and the
panel showed no leftover that the record should not name. The controller records that in
`progress.md`; the maintainer says go.

**Files:** `engine/src/domain/sweep.rs`, `engine/src/work/sweep.rs`, `engine/src/domain/question.rs`
(a resource card purpose), `engine/src/protocol/request.rs` (`resources.removeAll { host }`,
remote refusal), `ui/src/components/settings/ResourcesPanel.tsx`, parity.

**Interfaces:**
- Leftovers are removed with today's clean-up (`clean_up_work_of(.., force: false)`): unpushed
  work still asks Keep or Remove. Stage folders with `unstage`.
- A resource card (machine level, gold: the user acts) asks about kept worktrees past 14 days:
  "Remove N kept worktrees (X GB)?". Things not in the record are listed on the panel with no
  remove button (anti-goal 7).
- `resources.removeAll { host }` shows the list first (a confirm card), then removes only named
  things. A remote device gets `remote_refusal`.
- PROTOCOL_VERSION 50 (this ships in a later release).

- [ ] **Step 1:** Tests first: `a_leftover_is_removed_with_the_unpushed_work_rule`;
  `a_thing_not_in_the_record_is_never_removed`; `remove_all_shows_the_list_before_it_removes`;
  `a_remote_device_may_not_remove`. Then implement, as the tasks above.

### Task 17: Acceptance record

- [ ] **Step 1:** Write `docs/plans/2026-12-04-bounded-resources-acceptance.md`: the two acceptance
  tests (`build_limit`, `sweep`) with their run output, Review Focus 1 to 5 with their tests, and a
  real-machine check by the maintainer: one batch of at least 6 items on this WSL machine, then
  the resource panel shows no leftover, `ps` shows no process with a working folder in a removed
  worktree, and `df` and `free` before and after differ only by what the panel lists as kept.
