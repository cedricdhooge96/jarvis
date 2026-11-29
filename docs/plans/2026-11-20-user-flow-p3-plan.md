# User flow P3: the workspace, batches and the main screen — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** There is no Run. One workspace is always on. The user adds loose work (links, picked issues, words) and batches (a source, a name, agents at once). Each batch has one start card, its own progress chip above the hive, and ends by itself with a report. PAUSE holds every step change until RESUME. The next-day strip, limits and usage complete the main screen.

**Architecture:** `HudState.run` becomes `HudState.workspace`: a `Workspace` that holds the `Batch`es (each the old Run's per-scope state, with a `Source`, the old `Scope`) and the loose group, the usage, the pause and the workspace-wide ids. An Item names its batch (`Item.batch`, none for loose work). The engine keeps one source reader per batch (it reads and polls the batch's source, keyed by `BatchId`) and one for the loose work (a list source that grows), and one workspace executor that performs every Item `Work` and every `Work` of no Item (Ruling R18): an Item's work outlives a close and follows the Item through a claim, and the ratings' limit of three is one count. Rules run per batch view (`rules/views.rs`); a fact that crosses batches is read on the whole state (R11), and a doc or card no single batch owns (trust, reviewer, setup, `repoSettings`) is decided on the workspace (R17). The dispatch is global: agents at once per machine (counted on the whole workspace) and per batch. Pause is one flag and one store-held queue of `Work`, held after the views' results merge, at the one router every `Work` passes.

**Tech Stack:** Rust (engine `domain/`, `work/` (was `run/`), `stdio/`, `github/`, `store/`, `protocol/`; `testkit`), React 19 + vitest + Playwright (`ui/`), WebdriverIO (`e2e-app/`).

**Spec:** `docs/design/2026-11-16-user-flow-design.md` §9.4 (this phase), with §4 (words), §5.4 (Add work, batches, the start card), §5.5 (the main screen, limits), §5.6 (a batch is done, PAUSE), §5.7 (the next day), §7 (where the twelve settings go), §8 (the state system), §10 rules 1, 8, 9, 11. The picture: <https://claude.ai/artifact/HtbWVw2mDJQ2YcLZ8csKpV>, boards 0.1, 4.1, 4.2, 4.3, 4.4, 4.5, 5.1, 5.14, 5.16, 6.3, 6.6, 7.1, 7.2, 7.6, and the page "P3 look decisions" (the chosen options). Previous record: `docs/plans/2026-11-19-user-flow-p2-acceptance.md`.

## The split (decided)

One branch and one PR, in two tracks after a shared wire. **Not** two merges. Reasons:

- Spec §9 asks that each phase is usable when merged, and §10 rule 1 that nothing gets worse. A domain-only merge would need today's start screen ported to the new wire, and Task 11 deletes that screen. That is throwaway work.
- The wire (Task 1) must end compiling with every reader moved, because removing `HudState.run` breaks about 250 sites. It is sequential. After it, the engine track (Tasks 3 to 9) is serial, because nearly every engine task touches the rules module. The HUD track (Tasks 11 to 17), the rule-builder minors (Task 10) and the e2e harness (Task 18) touch other files and run in parallel worktrees.
- The rejected option: a domain PR first, then a screen PR. It gives two smaller reviews but makes the user's running app worse in between, or costs a port of the start screen.

## Global Constraints

- **Protocol 9, once.** Task 1 bumps `PROTOCOL_VERSION` to 9 (`engine/src/protocol/mod.rs`, `ui/src/protocol/version.ts`) and adds row 9 to `BINDINGS_BY_PROTOCOL`. Later tasks that change an exported type update row 9's hash; the merged branch adds exactly one row.
- **Store schema 8, once.** Task 1 bumps `SCHEMA` to 8, with the migration table below. A store of schema 1 to 7 opens.
- **No helper change.** `HELPER_PROTOCOL` stays 6 and the engine's version stays 0.6.0 (no file under `engine/src/helper/` or `engine/src/host/protocol.rs` changes). A task that finds it must change one stops and asks the controller.
- **Words** (spec §4; the glossary of `.claude/skills/jarvis-app/SKILL.md`, changed by Tasks 1 and 2): **Workspace** (always on, never started), **Batch** (a group with a **Source**, a name, its agents at once and its rule for new Items), **Source** (was Scope: `iteration`, `epic`, `label`, `view`, `list`), **Loose** (an Item in no batch), **Start card** (was the gate and the later gate), **Pause** / **Resume** (was Stop), **Agents at once** (was Workers, `maxWorkers`), **Usage rules** (were the window card's bands). Deleted words: Run, Scope, Run id, Gate (G1 to G4 keep their names as a PR's checks), Later gate, Max ratings, Max starts, wake. HUD text is Simplified Technical English.
- **Renames** (Task 2, mechanical, before the tracks fork): `domain/run.rs` → `domain/workspace.rs`; `domain/run_rules.rs` and `domain/run_rules/` → `domain/rules.rs` and `domain/rules/`; `engine/src/run/` → `engine/src/work/`; `RunOutcome` → `WorkOutcome`, `RunResult` → `WorkResult`, `RunContext` → `WorkContext`, `RunCommand` → `WorkCommand`, the actor's `Runs` → `Batches`. "Run" as a verb stays (`RunChecks`, `RunReview`, `run_checks`), and test binary names stay (`run_workers`, …: CI and `docs/dev-env.md` name them). New code never says Run for the workspace or a batch.
- **Design parity (CLAUDE.md, binding).** A task that changes the HUD names its board and adds desktop 1440×900, 1280×800 and phone 390×844 screenshots to `ui/e2e/parity.spec.ts` (fixture `fixtures/parity.json` through `fixtures/build.mjs`). Colour says who acts, the word says what, motion says how urgent (board 0.1). The chosen options are on the page "P3 look decisions" (decisions D1 to D16).
- **The write guard.** Every new write (the issue create, a batch's claim) is a "would …" line through `guard::holds`. No new agent call (the issue draft) runs under the guard: a "would draft" line.
- **Facts.** F1 to F3 are in `.superpowers/sdd/2026-11-20-user-flow-p3-plan/progress.md`; each brief quotes the ones its task names.
- **TDD; scoped retesting** (CLAUDE.md): fmt, clippy, and only the tests a task names; rebuild the debug shell before an e2e run. **Implementers** never push, never run a real `claude`, `gh` or `git push`, never touch `~/.claude.json`. No organisation names.
- **The loop:** superpowers:subagent-driven-development's own. Parallel worktrees after Task 2: the engine track (3 to 9, serial), Task 10, the HUD track (11 to 17, serial), Task 18. They merge back before Task 19. Briefs name the skills `jarvis-app`, `rust-best-practices` (engine), `domain-driven-design` and `implementing-domain-driven-design` (`domain/`, `protocol/`, `ui/src/model/`, `ui/src/store/`), `vercel-react-best-practices`, `vercel-composition-patterns`, `tailwind-css`, `design-system-patterns`, `vitest`, `playwright-cli` (ui).

## Decisions (the user's answers, 2026-11-20, page "P3 look decisions")

- **D1 (L2 B):** the "No review" strip has a dashed gold edge and a dark fill; the doubt strip stays solid gold. An empty reason reads "The reviewer gave no reason." (P2 gap).
- **D2 (L3 B):** the open "+ Add reviewer" list is two columns of 44 px buttons in the board's order (Claude haiku, sonnet, opus, fable, another model, then the commands).
- **D3 (L4 B):** on a phone the command box and the Always field are both 16 px.
- **D4 (P3-A A):** the batch chips are one segmented control as board 5.1: `All`, `<batch name> · <merged>/<count>`, `loose · <count>`; each cell carries its batch mark under the number (`E40`, `I12`, `LOOSE`: the batch's short mark).
- **D5 (P3-B A):** one loose Item with "Hold for my Yes" asks a small gold START? card in Needs you: the start card of board 4.4 with one row, Start and Not now.
- **D6 (P3-C C):** while paused the header button reads Resume, and the slim banner "Paused · No new starts. <n> agents finish their step." has its own Resume. The state word is PAUSED (slate). Waiting cells are HELD · PAUSED with the hatch.
- **D7 (P3-D A):** a start sent to a machine that went down before the agent showed is a red MACHINE DOWN cell with the sub-word STARTING and the dashed ring.
- **D8 (P3-E A):** the next-day strip shows after the HUD was away 1 hour or more (the app closed, the window hidden, or the screen locked) and stays until Show or ✕. Show filters the hive to those Items.
- **D9 (P3-F A):** a done batch's report is a card in the right column, under a Batches list; its chip turns green.
- **D10 (P3-G A):** limits and usage live in Settings › Limits and usage (board 5.16) and in the line `5h <p>% · 7d <p>%` under the reactor (board 5.1); on a phone in the folded hive head.
- **D11 (flow chip):** each row of Add work and of a start card shows a fixed "Feature" chip with no ▾ until P4.
- **D12 (Describe):** P3 builds board 4.2: Jarvis drafts an issue from the words (one agent call), the draft card has Edit, Create and continue (a GitHub write), and "Continue without an issue". Always draft-and-confirm in P3; the setting comes with step 1 in P4.
- **D13 (new reads):** Pick issues lists a connected repository's open issues (search, assigned to me, label, milestone); New batch shows "Understood: <what> · <n> Items in <repo>".
- **D14 (row chips):** the model and machine chips of a start-card row can change: the model between the repository's lowest and highest model; the machine among the machines that hold the clone. The choice holds for that Item.
- **D15 (`--output`, F3):** every session gets the deny rules `Bash(git log *--output*)`, `Bash(git diff *--output*)` and `Bash(git show *--output*)`; Ask's baseline keeps its three prefixes.
- **D16 (calls, the controller's):** P3's rules for what this plan had to decide, each with its reason in the task: the migration table, the Pause table, the usage rules, the deletions, the cost guard.

## The store migration (schema 7 → 8)

Every row keeps `repos`, `sessionLogs`, `hosts`, `gateway` and `skills`. `run.questionIds` moves to `workspace.questionIds` with every key kept (`run` included), so no id is reused. `run.trusted` and `run.trusting` move to the workspace. A Run's `toggles` is dropped (Rulings R20, R46): its Items rated after the upgrade follow the repository's Setup. `run.agent` becomes `workspace.usage`. The caps, `ratingsUsed`, `startsUsed`, `lastWake` and `nextWake` are dropped. `toggles` moves to the batch.

| Stored Run | Becomes |
| --- | --- |
| none | an empty workspace, not paused |
| no `id` (an old Run) | as `stopped` |
| `stopped` | no batch. Its Items, its Questions and its answer docs to them are dropped (a stopped Run starts nothing again: the user's own store, F1). Taken `start` and `command stop` docs are dropped. |
| `booting`, not `boarded` | batch `run` (state `booting`, its source the scope, its name the scope's label, `beganAt` kept): it reads its source again at the first start, as today's D13 "killed before its board commit asks a fresh start card". |
| `booting` or `waiting` or `working`, `boarded` | batch `run` (state `open`, `boarded`, `beganAt` kept, `boardError` kept). Its Items are its Items: `item.batch = "run"`, except request-born Items (`source: "hud"`), which become loose. Its `run-<k>` Questions stay as they are: they are the batch's start cards (the batch id `run` is their prefix), and the answered ones keep deriving Left out. A live Worker stays the Item's. |
| an untaken `start` doc | a `newBatch` doc with the same id, source and agents at once |
| a taken `start` doc | dropped; its `maxWorkers` becomes the batch's agents at once |
| `settings` docs | their `maxWorkers` becomes each host's `agentsAtOnce` (newest doc wins); their caps are dropped |

The fixture is F2: main's own schema-7 store with a live Run (`facts/schema-7-live-run.json`, the gate answered with a Left out row and a working Worker) and one at the open gate (`schema-7-gate-open.json`). Task 1 copies them, with the temp paths replaced by `/data/…`, to `fixtures/stores/`.

## The Pause table

Pause commits `workspace.paused = Some(Paused { at, held: [] })`. The router that every `Work` passes after the views' results merge (`rules/views.rs`; not the per-view `dispatched`) moves each `Work` the table holds into `paused.held` (stored; `Work` gains `Serialize`/`Deserialize`, engine-only, `#[ts(skip)]`), and the Item's `next` says `paused: <what waits>`. Resume commits `paused = None` and hands out `held` in order. A restart while paused keeps `held` in the store; the restart's re-sends of work committed before the pause (a pending `fix:` or `qa-serve:` resume, an orphan start) are held too (Ruling R39), and a Resume keeps the starts of a batch whose Board commit has not landed until it lands.

| Work | While paused | Why |
| --- | --- | --- |
| `Dispatch` (a first start, an escalation, a ceiling "Try once") | held | nothing new starts |
| `Resume` / `Relay` that answers inside the current step (an answer, an Allow or a Deny, a message, a QA result) | passes | the agent finishes its step |
| `Resume` that begins a step (`fix:` of any round, `qa-serve:`), the planner's revise and shorten round | held | no fix round is sent |
| `RunChecks`, `RunReview`, `ReviewPlan`, `Qa`, `Serve`, `DesignCheck`, `Rate`, `ClassifyAgain`, `ReadSetup`, `DraftIssue` (new) | held | a step change, or a paid call |
| `Push`, `OpenPr`, `Merge`, `Claim`, `MoveDone`, `CloseIssue`, `Comment`, `Hold`, `Resolve`, `RequestReviews`, `Reply`, `DeleteBranch`, `CreateIssue` (new), `Trust` | held | nothing is written to the code host (a MERGE? answered while paused merges after Resume; its cell says so) |
| `CleanUp`, `FetchBase` | held | they change a worktree |
| `Stop` (Stop the agent), `Tail`, every `Read…`, `CheckHold`, `ReadWindows`, `ReadLogs`, `WakeAt`, `PurgeLog` | passes | reads, and the user's own stop |

## Review Focus

1. **A store from P2 opens wrong.** A live Run must open as batch `run` with its Workers, its answered start card and its Left out rows; a stopped Run must start nothing. Task 1 pins every row of the migration table with F2's two stores and a stopped one.
2. **Pause lets a step through.** Every `Work` the table holds must wait, also one made by a result that lands while paused, by an answer, by a retry and by a restart while paused; Resume must send each once. Task 5 pins a test per table row.
3. **Two sources claim one Item.** §10 rule 8: an Item stays in the first open batch; a second batch lists it "in batch <name>" and does not count it; a loose Item that a new batch's source names joins that batch. Task 3 pins it, also across a restart.
4. **A batch never ends, or ends early.** A hand-picked list or an epic ends when each Item is merged, skipped or left blocked (LEAVE IT BLOCKED); an iteration, a label or a view never ends by itself ("all done for now"); a batch with an Item still running does not end. Task 6 pins them.
5. **A limit counts wrong.** Agents at once per machine and per batch both bind; an Agent counts, a one-shot call does not (§10 rule 9); a retry's resume counts (P2 gap); a machine that goes down frees no place until its agents are known gone. Task 7 pins them.

---

## Part A: the wire (sequential)

### Task 0: Briefs and facts (controller)

**Files:** Create `.superpowers/sdd/2026-11-20-user-flow-p3-plan/implementer-common.md`, `reviewer-common.md` from P1's, with this plan's Global Constraints, the facts and the tables above; `progress.md`.

- [ ] **Step 1:** Write the two briefs. **Step 2:** Record F1 to F3 in `progress.md` with each command and its output.

### Task 1: The workspace and batches on the wire; protocol 9, store schema 8

**Files:**
- Modify: `engine/src/domain/run.rs` (the new types), `engine/src/domain/mod.rs` (`HudState`), `engine/src/domain/item.rs` (`batch`), `engine/src/domain/inbox.rs` (the new docs, `start` deleted), `engine/src/domain/question.rs`, `engine/src/domain/host.rs` (`agents_at_once`), every reader of `state.run` (the survey counts about 250 sites: `run_rules.rs`, `answers.rs`, `repo_asks.rs`, `run/mod.rs`, `stdio/actor.rs`, `request.rs`, `dispatch.rs`, `commands.rs`, `gate.rs`, …), `engine/src/store/mod.rs` (schema 8, the migration), `engine/src/protocol/` (version 9, row 9), `ui/src/protocol/generated/`, `ui/src/protocol/version.ts`, the UI's readers of `run` (`ui/src/model/*`, `fromStore.ts`, `types.ts`: compile only, the old screen keeps working on batch `run`), `fixtures/samples/` (new samples), `fixtures/stores/schema-7-live-run.json`, `fixtures/stores/schema-7-gate-open.json`, `fixtures/build.mjs`, `docs/hud-contract.md`, the skill's glossary.
- Test: the module tests; `engine/src/store/` migration tests; `node --test fixtures/fixtures.test.js`; `npm --prefix ui run check`.

**Interfaces:** Produces (exported with `ts-rs`, camelCase on the wire; P3's whole wire, frozen here):
- `pub struct BatchId(String)` (newtype; `run` is the migrated batch, new ones `b<k>` from `workspace.questionIds`-style counter `batchIds`), `pub enum Source { Iteration { project, query, view }, Epic { reference }, Label { repo, label: Option<String>, milestone: Option<String>, search: Option<String> }, View { project, view: u32, query }, List { refs } }` (the old `Scope`'s four, with `Project` split into `Iteration` (`query` holds `iteration:@current assignee:@me`) and `View`; an old `project` scope reads as `View` when it has a `view`, else `Iteration`), `pub enum BatchState { Booting, Open, Done, Closed }`, `pub enum NewItems { Ask, Start }`.
- `pub struct Batch { id, name: String, mark: String (e.g. "E40", "I12": `Source::mark`), source: Source, iteration: Option<Iteration>, state: BatchState, agents_at_once: u8 (1..=4, default 2), new_items: NewItems (default Ask), toggles: Option<Toggles>, began_at: u64, done_at: Option<Timestamp>, boarded (engine-only), board_awaited (engine-only), board_error: Option<String> }`.
- `pub struct Workspace { batches: IndexMap<BatchId, Batch>, loose_began_at: Option<u64>, paused: Option<Paused>, usage: Option<Usage> (was `RunAgent`), question_ids, batch_ids (engine-only), trusted, trusting (engine-only) }`; `pub struct Paused { at: Timestamp, held: Vec<Work> (engine-only, `#[ts(skip)]`, empty until Task 5) }`. `HudState.workspace: Workspace` (always present; `run` is gone).
- `Item.batch: Option<BatchId>` (none: loose); `Item.start_on: Option<StartChoice>` (`StartChoice { tier: Option<Tier>, host: Option<HostName> }`, D14; set by a start card's row).
- Inbox docs: `newBatch { source, name: Option<String>, agentsAtOnce: u8, newItems: NewItems, toggles, at, doneAt, note, batch: Option<BatchId> (set when taken) }`; `addWork { refs: Vec<String>, hold: bool, at, doneAt, note, items: Vec<ItemId> (set when taken) }` (`request` stays for words and attachments, and gains `hold: bool`); `batchSettings { batch, agentsAtOnce: Option<u8>, newItems: Option<NewItems>, close: bool, … }`; `issueDraft { request: InboxId, title, body, doneWhen: Vec<String>, create: bool, … }` (the user's Create or Continue on board 4.2). `command` gains `pause`, `resume` (item null) and `stopAgent` (an Item); `stop` is deleted. `settings` loses `maxRatings`/`maxStarts`, keeps nothing of `maxWorkers` (moved to hosts) and gains `usageRules: Option<UsageRules>` (`UsageRules { ask_above: Option<u8> (week, default 80), hold_above: Option<u8> (either window, default 95) }`, null each to turn a rule off). The `start` kind is deleted.
- Questions: a start card is `Question::Start { id, batch: Option<BatchId>, item: Option<ItemId>, asked_at, rows: Vec<StartRow>, note: Option<String> }` (`StartRow { item, title, flow: "Feature", tier, host, size, risk, question_first: bool, in_batch: Option<String> }`), answered by `InboxDoc::Answer` with `answer` `Start` / `Not now`, `leftOut` and `rows: Vec<{item, tier, host}>` (the changed chips); the batch's id prefix is the batch id (`run-<k>` for the migrated batch, `b2-<k>`); a loose Item's is `<item>-start-<k>`. "Rate these N Items?" is `Question::Confirm` `<batch>-rate-<k>`. The issue draft is `Question::Draft { id, request: InboxId, repo, title, body, done_when: Vec<String>, asked_at }`.
- Requests (no commit, a reply only, as `host.test`): `issues.list { repo, search, assignedToMe, label, milestone }` → `IssueList { issues: [{ ref, title, labels, assignee }], more: bool }` (at most 50); `source.preview { source }` → `SourcePreview { understood: String, count: Option<u32>, repo: Option<String>, error: Option<String> }`.
- Hosts: `HostSettings.agents_at_once: u8` (1..=4, default 2; `hosts.set` refuses others).
- Snapshot: `HudState.workspace`; the item view gains `batchMark: Option<String>`.
- Behaviour in this task: one batch at a time. A `newBatch` doc is taken as today's `start` doc (the old start rules on batch `b<k>`; refused while another batch is not done). Every reader moves to `workspace.batches` with that one batch. The caps' rules, `Held::Capped`, the wake fields and the `stop` command's rules are deleted here (the HUD's Stop button is hidden until Task 11 replaces it with Pause).

- [ ] **Step 1:** Red tests: `a_schema_7_live_run_opens_as_batch_run_with_its_worker` (F2 live); `an_open_start_card_stays_answerable_after_the_migration` (F2 gate-open: `run-1` answered Yes with `leftOut` derives Left out); `a_stopped_run_opens_as_an_empty_workspace`; `a_booting_run_reads_its_source_again`; `request_items_become_loose`; `question_ids_keep_every_key`; `an_untaken_start_doc_becomes_a_new_batch_doc`; `settings_max_workers_moves_to_each_host`; `an_old_project_scope_reads_as_iteration_or_view`; `a_new_batch_doc_starts_one_batch` (port of the start-doc tests); `the_caps_are_gone_from_the_wire` (samples); `agents_at_once_out_of_range_is_invalid`.
- [ ] **Step 2:** `cargo nextest run -p jarvis-engine --lib store --lib run --lib inbox --lib question --lib host` fails on them.
- [ ] **Step 3:** Implement; regenerate the bindings; bump to 9; add row 9; bump the schema.
- [ ] **Step 4:** Those pass; `--lib protocol`; the engine test binaries that started a Run through a `start` doc (`run_start`, `run_resume`, `run_workers`, `run_rate`, `run_poll`, `run_answers`, `run_request`, `run_publish`, `run_checks`, `run_review`, `run_outage`, `run_actor`, `store`) pass with `common::Engine::start_with` sending a `newBatch` doc (its cap arguments deleted); `node --test fixtures/fixtures.test.js`; `npm --prefix ui run check`.
- [ ] **Step 5:** Commit `feat(engine): the workspace and batches on the wire; protocol 9, store schema 8`.

### Task 2: The renames (mechanical)

**Files:** the moves of the Global Constraints (`git mv`), every `use` and doc comment that names them, `docs/hud-contract.md`, `docs/dev-env.md`, `CLAUDE.md` (the module names), the skill (Architecture, the glossary rows Run, Scope, Run id, Gate, Later gate, Left out, Workspace, Batch, Source, Loose, Start card, Pause, Agents at once, Usage rules).

- [ ] **Step 1:** Move and rename; no behaviour change. **Step 2:** `cargo fmt --check`; clippy; `cargo nextest run -p jarvis-engine --lib`; `rg -n '\bRun(Outcome|Result|Context|Command)\b|run_rules|crate::run::' engine/src` prints nothing. **Step 3:** Commit `refactor(engine): Run to workspace and batch in the code`.

## Part B: the engine track (serial)

### Task 3: Many batches and loose work

**Files:** Modify `engine/src/domain/rules.rs`, `engine/src/domain/board.rs`, `engine/src/domain/carry.rs`, `engine/src/domain/request.rs`, `engine/src/domain/dispatch.rs`, `engine/src/stdio/actor.rs` (`Batches`: one task per batch and one for the loose group), `engine/src/work/mod.rs`, `engine/src/work/start.rs`, `engine/src/work/poll.rs`. Test: `rules/tests/batches.rs` (create), `engine/tests/run_batches.rs` (create).

**Interfaces:**
- Consumes: Task 1's types.
- Produces:
  - A `newBatch` doc makes a batch (`b<k>`, name defaulted from `Source::label`), boots it (its source read, its Items rated), and asks its start card (Task 4 shapes it; here the old gate's shape on the batch). Any number of batches are open at once.
  - `addWork` refs (an issue link, `owner/repo#n`) make loose Items (`batch: None`, `source: "hud"`), read and rated in the loose task, a list source whose refs grow. `request` text makes a loose Item through the issue draft (Task 8). A ref of a repository that is not connected connects it (P1 rule 2).
  - §10 rule 8: `pub fn claim_batch(state: &HudState, item: &ItemId, batch: &BatchId) -> Claimed` (`Joins` | `InBatch(String)`); a loose Item a batch's source names joins the batch (`item.batch` set, history line `joined <name>`); an Item of another open batch stays and the new batch's row lists it "in batch <name>", uncounted.
  - Stale results: a source result (`WorkOutcome` of a board read or a poll) of a batch that is `Done`/`Closed` or gone is dropped; an Item's result is never stale by batch (R18): it is decided on the Item's current group.
  - `batchSettings`: agents at once and new Items change at once; `close` closes a batch: every Item leaves it and becomes loose (R16): one not started is held for the user's Yes (R12), a running one goes on as loose work, its PR followed by the loose reader; history `left <name>: closed`.
  - `began_at` guards read the Item's batch's `began_at` (`loose_began_at` for loose Items).
- [ ] **Step 1:** Red tests: `two_batches_rate_and_start_side_by_side`; `add_work_links_make_loose_items`; `a_loose_item_named_by_a_new_batch_joins_it`; `an_item_in_another_batch_stays_and_is_listed_uncounted`; `a_result_of_a_closed_batch_is_dropped`; `closing_a_batch_makes_its_unstarted_items_loose`; `a_restart_resumes_every_open_batch_and_the_loose_work` (`run_batches.rs`, two engines); `a_link_to_an_unconnected_repo_connects_it`.
- [ ] **Step 2:** `cargo nextest run -p jarvis-engine --lib rules -E 'binary(run_batches)'` fails. **Step 3:** Implement. **Step 4:** Pass; and `-E 'binary(run_resume)'`. **Step 5:** Commit `feat(engine): many batches and loose work`.

### Task 4: Start cards

**Files:** Modify `engine/src/domain/gate.rs` (→ the start card; the file keeps its name until P4 renames steps), `engine/src/domain/answers.rs`, `engine/src/domain/dispatch.rs`, `engine/src/domain/rules.rs`, `engine/src/domain/routing.rs` (a row's tier within the bounds). Test: `gate.rs` tests, `rules/tests/start_card.rs` (create).

**Interfaces:**
- Produces:
  - A batch's start card (`Question::Start`, board 4.4): one row per todo Item and followed PR (today's gate rows), with `flow: "Feature"` (D11), the rating's tier and the dispatch's first free host, size and risk, `question_first` when the Item has an open rating question, `in_batch` per rule 8. Answers: `Start` (every row but `leftOut`), `Start selected` (the HUD sends `leftOut` for the rest), `Not now` (nothing starts; the card goes; the batch stays open, its Items TODO, and a `startAgain` command on the batch asks it again). `rows` set `Item.start_on` (D14: a tier outside the repository's bounds or a host without the clone is `invalid`).
  - New Items of an open batch: `NewItems::Start` admits them; `Ask` asks a later start card (today's later gate) for them.
  - A loose Item with `hold: true` asks `<item>-start-<k>` with one row when rated (D5); `hold: false` starts it when rated.
  - The rating guard: a source with more than `RATE_ASK_ABOVE = 10` Items asks `<batch>-rate-<k>` "Rate these <n> Items?" (`Rate`, `Not now`) before any rating (§5.4); `Not now` closes the batch.
  - The start card says when the usage window is near a rule's threshold: its `note` "The week is at <p> %. Starts above <t> % ask first." (Task 7's rules).
  - The dispatch uses `Item.start_on`'s tier and host first.
- [ ] **Step 1:** Red tests: `a_batch_asks_one_start_card_with_a_row_per_item`; `start_selected_starts_only_the_kept_rows`; `not_now_starts_nothing_and_keeps_the_batch`; `a_changed_model_chip_starts_on_that_tier`; `a_tier_outside_the_bounds_is_invalid`; `a_host_without_the_clone_is_invalid`; `new_items_ask_a_later_start_card_or_start`; `a_held_loose_item_asks_a_one_row_card`; `a_source_over_ten_items_asks_rate_first`; `an_open_rating_question_marks_its_row`; `an_old_run_gate_still_answers` (the migrated `run-<k>`).
- [ ] **Step 2:** `cargo nextest run -p jarvis-engine --lib gate --lib answers --lib dispatch --lib rules` fails. **Step 3:** Implement. **Step 4:** Pass. **Step 5:** Commit `feat(engine): start cards for batches and loose work`.

### Task 5: Pause, Resume and Stop the agent

**Files:** Modify `engine/src/domain/rules.rs` (`dispatched`: the Pause table; `Work: Serialize, Deserialize`), `engine/src/domain/commands.rs` (`pause`, `resume`, `stopAgent`), `engine/src/domain/workspace.rs`, `engine/src/stdio/actor.rs` (a resume hands out `held`). Test: `rules/tests/pause.rs` (create), `engine/tests/run_pause.rs` (create).

**Interfaces:** Produces: the Pause table above as `pub(crate) fn held_while_paused(work: &Work) -> bool` (a test per row); `pause` commits `Paused`; while paused each held `Work` goes to `paused.held` and its Item's `next` reads `paused: <the step that waits>` (`starts after Resume`, `sends the fix round after Resume`, `merges after Resume`, …); `resume` hands `held` out in order, once; a second `pause` is a no-op with a note; `stopAgent` stops the Item's Worker (`Work::Stop`) and blocks the Item `stopped by you` with RETRY (board 6.6). A remote device may pause, resume and stop an agent (§5.7).
- [ ] **Step 1:** Red tests: one per table row (`a_start_waits_while_paused`, `an_allow_passes_while_paused`, `a_fix_round_waits_while_paused`, `a_merge_answer_merges_after_resume`, `a_ready_line_holds_the_checks`, `a_stop_passes_while_paused`, …); `resume_sends_each_held_work_once_in_order`; `a_restart_while_paused_keeps_the_held_work` (`run_pause.rs`); `a_retry_while_paused_waits`; `stop_the_agent_blocks_with_retry`.
- [ ] **Step 2:** `cargo nextest run -p jarvis-engine --lib rules --lib commands -E 'binary(run_pause)'` fails. **Step 3:** Implement. **Step 4:** Pass. **Step 5:** Commit `feat(engine): pause holds every step change; stop one agent`.

### Task 6: A batch is done; its report; clean up a skipped Item

**Files:** Create `engine/src/domain/batch_report.rs`. Modify `engine/src/domain/rules.rs`, `engine/src/domain/workspace.rs`, `engine/src/domain/clean_up.rs`, `engine/src/domain/commands.rs` (`skip`). Test: `batch_report.rs` tests, `rules/tests/batch_end.rs` (create), `rules/tests/clean_up.rs`.

**Interfaces:** Produces:
- `pub fn ends_by_itself(source: &Source) -> bool` (`List`, `Epic`: yes; `Iteration`, `Label`, `View`: no). A batch whose every Item is merged, skipped or left blocked (the answer LEAVE IT BLOCKED: a `choice` "Leave it blocked" / "Retry" asked on a blocked Item of a batch whose others are all done) becomes `Done` with `done_at`; a growing source's batch stays `Open` and its view says `allDone: true` ("all done for now").
- `pub struct BatchReport { batch, took_secs: u64, merged, skipped, blocked, decisions: Decisions { starts, plans, qa, merges, median_wait_secs }, sessions: u32, escalations: u32, usage: Option<UsagePeak>, items: Vec<ReportRow { item, title, pr: Option<u64>, outcome }>, left_behind: Vec<String> }` derived from the batch's Items' histories (derived on each snapshot, exported in the snapshot's `reports` map for `Done` batches and growing batches with `allDone`).
- `close` on a `Done` batch makes it `Closed` and drops its Items from the hive (kept in the store until their logs are purged).
- A skipped Item's worktree is cleaned up as a merged one (P2 gap "no clean up for a skipped Item"; the unpushed rule asks KEEP or REMOVE), so `left_behind` is true.
- [ ] **Step 1:** Red tests: `a_hand_picked_batch_ends_when_every_item_is_merged`; `an_epic_ends_when_its_sub_issues_are_done`; `an_iteration_batch_says_all_done_for_now`; `a_running_item_keeps_the_batch_open`; `leave_it_blocked_counts_as_done`; `the_report_counts_decisions_and_waits`; `left_behind_names_a_kept_worktree`; `a_skipped_item_is_cleaned_up`; `close_drops_the_items_from_the_hive`.
- [ ] **Step 2:** Fail. **Step 3:** Implement. **Step 4:** Pass. **Step 5:** Commit `feat(engine): a batch ends by itself with its report`.

### Task 7: Limits and usage; MACHINE DOWN before a start lands

**Files:** Modify `engine/src/domain/dispatch.rs`, `engine/src/domain/commands.rs` (`restart_room`), `engine/src/domain/routing.rs` (the window card's bands → the usage rules), `engine/src/domain/host.rs`, `engine/src/domain/item.rs` (`Worker.host` set at dispatch), `engine/src/domain/rules.rs` (`send_fix`, retry). Test: `dispatch.rs` tests, `routing.rs` tests, `rules/tests/limits.rs` (create).

**Interfaces:** Produces:
- A start needs a free place on its machine (`HostSettings.agents_at_once`, counted on the whole workspace, never per view) and in its batch (`Batch.agents_at_once`; loose work has only the machine's). Sessions count (Worker, planner, design and cause Agents); one-shot calls do not (§10 rule 9). `Held::Slot` becomes `Held::Machine(HostName)` "waits for a free agent place on <machine>" and `Held::Batch` "waits: <batch> runs <n> agents at once". A retry's resume counts (P2 gap).
- The usage rules (D16): `ask_above` (default 80, the week): every start asks the Usage card above it; `hold_above` (default 95, either window): starts wait with `next` "usage above <t> %: starts wait" and no card. `C4_FROM` (60) stays an engine detail for `-p` calls. A rule set to null is off. The Usage card keeps its free answer (P2 gap: the HUD shows it).
- `Worker.host` is written when the start is sent; the HUD reads MACHINE DOWN · STARTING from it (D7).
- `pub fn holds_now(state, hosts) -> Vec<HoldLine { item, reason }>` for "What holds work now" (the snapshot's `holds`).
- [ ] **Step 1:** Red tests: `a_machine_with_two_agents_holds_the_third`; `a_batch_limit_binds_below_the_machine`; `an_agent_counts_and_a_rating_does_not`; `a_retry_resume_counts`; `above_ask_every_start_asks_the_usage_card`; `above_hold_starts_wait_without_a_card`; `a_rule_set_to_null_is_off`; `the_worker_names_its_host_at_dispatch`; `holds_now_lists_each_held_item_with_its_reason`.
- [ ] **Step 2:** Fail. **Step 3:** Implement. **Step 4:** Pass. **Step 5:** Commit `feat(engine): agents at once per machine and batch; usage rules`.

### Task 8: Pick issues, the source preview and the issue draft

**Files:** Create `engine/src/github/queries/search_issues.graphql`, `engine/src/github/queries/create_issue.graphql`, `engine/src/domain/issue_draft.rs`, `engine/prompts/draft.md`. Modify `engine/src/github/` (`search_issues`, `create_issue`, `preview`), `engine/src/stdio/` (the two requests), `engine/src/domain/request.rs`, `engine/src/domain/rules.rs` (`Work::DraftIssue`, `Work::CreateIssue`), `testkit/src/github/` (search, `CreateIssue`). Test: `issue_draft.rs` tests, `engine/tests/github.rs`, `engine/tests/run_request.rs`, `testkit/tests/fake_github.rs`.

**Interfaces:** Produces:
- `issues.list` (D13): GitHub search `repo:<r> is:issue is:open` plus `assignee:@me`, `label:`, `milestone:`, the text; at most 50, `more` when there are more. A rate limit answers `error` "GitHub is rate-limited until <time>".
- `source.preview`: `understood` "epic #40 · 9 sub-issues in acme/demo", "iteration 12 · 6 Items", "label bug · 14 open issues", or `error` "Not a source: <what Jarvis read>. Give an issue, an epic, a board link or a label." (board 4.3).
- `request` text (a description): `Work::DraftIssue` runs one `-p` call (the rater's model and effort, read-only, `--json-schema {title, what, doneWhen[]}`, `engine/prompts/draft.md`), then asks `Question::Draft` (board 4.2). The `issueDraft` answer: `create: true` → `Work::CreateIssue` (GraphQL `createIssue`, the body `<what>\n\n## Done when\n- …`); its result makes the loose Item from the new issue; `create: false` → a loose Item with no issue (today's request Item). The draft text is fenced as data in later prompts. Under the guard: "would draft", "would create the issue".
- [ ] **Step 1:** Red tests: `issues_list_builds_the_search`; `issues_list_caps_at_fifty`; `the_preview_names_an_epic_and_counts_its_sub_issues`; `a_bad_source_says_what_it_read`; `a_description_asks_a_draft_card`; `create_makes_the_issue_and_a_loose_item`; `continue_without_an_issue_makes_a_request_item`; `under_the_guard_both_are_would_lines`; `the_fake_github_creates_and_searches_issues`.
- [ ] **Step 2:** Fail. **Step 3:** Implement. **Step 4:** Pass; `cargo nextest run -p testkit`. **Step 5:** Commit `feat(engine): pick issues, the source preview and the issue draft`.

### Task 9: The deletions, checked

**Files:** `engine/src/domain/item.rs` ("resumes at the next wake"), `engine/src/domain/*` (any `wake` word left that is not `Wake::now`), `docs/hud-contract.md` (the start, stop and cap rows gone; the new docs, requests and questions in), `fixtures/hud-lines.json`. Test: a source scan.

- [ ] **Step 1:** Red test `no_run_scope_cap_or_wake_words_remain` (scans `engine/src` and `fixtures/hud-lines.json` for `maxRatings`, `maxStarts`, `next wake`, `last wake`, `Stop run`, `the Run` in user text). **Step 2:** Fail. **Step 3:** Delete and reword (`Wake` keeps its `now`, which every rule reads). **Step 4:** Pass. **Step 5:** Commit `chore(engine): no Run, cap or wake words left`.

### Task 10: The rule-builder minors and the `--output` deny rules (parallel worktree)

**Files:** Modify `engine/src/domain/allow_list.rs`, `engine/src/domain/held_call.rs`, `engine/src/domain/cli_agent.rs` (`SESSION_DENY`). Test: their module tests.

**Interfaces (P2 record, "The minors of the R62 re-review"; D15):**
- A one-word prefix that is a command runner or an interpreter (`bash`, `sh`, `zsh`, `env`, `time`, `nice`, `nohup`, `xargs`, `sudo`, `exec`, `eval`, `node`, `python`, `python3`, `perl`, `ruby`, `npx`) is refused in `always_entry` and in a Settings entry (`valid_entry`): `AllowError::Runner`.
- Shell reserved words (`!`, `time`, `if`, `then`, `else`, `elif`, `fi`, `for`, `while`, `until`, `do`, `done`, `case`, `esac`, `select`, `function`, `{`, `}`, `[[`, `]]`, `coproc`) and `read`, `mapfile`, `readarray` as a part's first word get no rule (as the builtins).
- `mcp__<server>` with no tool part gets no rule.
- `SESSION_DENY` gains `Bash(git log *--output*)`, `Bash(git diff *--output*)`, `Bash(git show *--output*)` (F3).
- [ ] **Step 1:** Red tests: `a_runner_word_alone_is_refused_as_always`; `a_runner_word_alone_is_refused_in_settings`; `time_and_read_lead_no_rule`; `an_mcp_server_with_no_tool_has_no_rule`; `every_session_denies_git_output`. **Step 2:** `cargo nextest run -p jarvis-engine --lib allow_list --lib held_call --lib cli_agent` fails. **Step 3:** Implement. **Step 4:** Pass. **Step 5:** Commit `fix(engine): refuse runner prefixes and reserved words; deny git --output`.

## Part C: the HUD track (serial, from Task 2; fixtures from Task 1's samples)

### Task 11: The main screen's frame (boards 5.1, 6.6, 7.6; D6, D10)

**Files:** Delete `ui/src/components/StartScreen.tsx`, `ui/src/model/start.ts`, `ui/src/hooks/useStartChoice.ts`, `ui/src/components/RunReport.tsx`, `ui/src/model/report.ts`, `ui/src/model/caps.ts` (and their tests). Modify `ui/src/App.tsx` (no `start` view), `ui/src/components/Header.tsx` (+ Add work, + New batch, Pause ⇄ Resume; the workspace line: the connected repositories with D4-P2's SETUP? chip; no Stop, New run, Report, last wake), `ui/src/components/Reactor.tsx` (no countdown; the counts and the usage line), `ui/src/model/hud.ts`, `ui/src/model/time.ts`, `ui/src/model/banner.ts` (a `paused` banner, D6), `ui/src/store/transitions.ts` and `store/motion.ts` (no `jarvis-woke`; `batch-done` replaces `run-ended`), `ui/src/model/spoken.ts` ("Sir, the batch <name> is done."), `fixtures/build.mjs` (the `start` state goes; a paused state), `ui/e2e/parity.spec.ts`, `ui/e2e/run.spec.ts` (deleted), `render.spec.ts`, `phone.spec.ts`.

- [ ] **Step 1:** Red tests: `the_header_has_add_work_new_batch_and_pause`; `paused_shows_the_word_the_banner_and_two_resumes`; `pause_and_resume_send_their_commands`; `the_reactor_shows_counts_and_usage_without_a_countdown`; `no_start_view_exists`; `the_phone_header_keeps_pause_in_reach`. **Step 2:** Fail. **Step 3:** Implement. **Step 4:** Pass; `npm --prefix ui run check`. **Step 5:** Parity shots (three sizes) of the header working and paused, the banner, the reactor, against boards 5.1, 6.6 and P3-C. **Step 6:** Commit `feat(ui): the workspace frame: add work, new batch, pause`.

### Task 12: Batch chips, batch marks and the new cell states (boards 5.1, 0.1; D4, D7)

**Files:** Create `ui/src/components/BatchChips.tsx` (+ test; from the `Segmented` primitive or a new shared one in `ui/src/components/ui/`), `ui/src/model/batches.ts` (+ test). Modify `ui/src/components/Hive.tsx` (filter), `ui/src/components/ui/HexCell.tsx` (the batch mark line; HELD · PAUSED's hatch is drawn by the `paused` prop already there), `ui/src/model/cell.ts` (HELD · PAUSED while paused for a waiting Item; MACHINE DOWN · STARTING when a start's `worker.host` is unreachable before its row shows), `fixtures/build.mjs`, `ui/e2e/parity.spec.ts`.

- [ ] **Step 1:** Red tests: `the_chips_are_all_each_batch_and_loose_with_counts`; `a_chip_filters_the_hive`; `a_done_batch_chip_is_green_with_its_word`; `each_cell_carries_its_batch_mark`; `a_waiting_cell_is_held_paused_while_paused`; `a_start_on_a_down_machine_is_machine_down_starting`. **Step 2:** Fail. **Step 3:** Implement. **Step 4:** Pass; `npm --prefix ui run check`. **Step 5:** Parity shots against boards 5.1, 0.1, P3-A, P3-D. **Step 6:** Commit `feat(ui): batch chips, batch marks, paused and machine-down cells`.

### Task 13: Add work and the issue draft (boards 4.1, 4.2; D11, D12, D13)

**Files:** Replace `ui/src/components/AddDialog.tsx` by `ui/src/components/AddWork.tsx` (+ test; three tabs: Paste links, Pick issues, Describe; the switch "Start after rating" / "Hold for my Yes", remembered in `prefs`), create `ui/src/components/DraftCard.tsx` (+ test), `ui/src/model/addWork.ts` (+ test: the link parse, "Jarvis understood" rows), `ui/src/model/inboxDocs.ts` (`inboxAddWork`, `inboxIssueDraft`, `request.hold`), `ui/src/transport/` (`issues.list`), `fixtures/build.mjs`, `ui/e2e/parity.spec.ts`.

- [ ] **Step 1:** Red tests: `pasted_links_show_what_jarvis_understood_with_a_feature_chip`; `a_link_to_an_unconnected_repo_offers_connect`; `pick_issues_lists_and_ticks_issues`; `describe_sends_a_request_with_hold`; `the_switch_is_remembered`; `the_draft_card_creates_or_continues`; `edit_changes_the_draft_before_create`; `a_remote_tab_can_add_work`. **Step 2:** Fail. **Step 3:** Implement. **Step 4:** Pass. **Step 5:** Parity shots against boards 4.1, 4.2. **Step 6:** Commit `feat(ui): add work and the issue draft`.

### Task 14: New batch (board 4.3; D13)

**Files:** Create `ui/src/components/NewBatch.tsx` (+ test), `ui/src/model/sources.ts` (+ test; from `ui/src/model/scope.ts`, which goes). Modify `ui/src/model/inboxDocs.ts` (`inboxNewBatch`), `ui/src/transport/` (`source.preview`), `fixtures/build.mjs`, `ui/e2e/parity.spec.ts`.

- [ ] **Step 1:** Red tests: `five_sources_as_board_4_3`; `the_understood_line_shows_the_preview`; `a_bad_source_says_what_it_needs`; `the_name_defaults_to_the_source`; `agents_at_once_steps_one_to_four`; `create_sends_a_new_batch_doc`. **Step 2:** Fail. **Step 3:** Implement. **Step 4:** Pass. **Step 5:** Parity shots against board 4.3. **Step 6:** Commit `feat(ui): new batch`.

### Task 15: Start cards (boards 4.4, 4.5; D5, D11, D14)

**Files:** Create `ui/src/components/StartCard.tsx` (+ test; replaces `GateRows.tsx` and the gate path of `ChoiceCard.tsx`), `ui/src/model/startCard.ts` (+ test; replaces `ui/src/model/gate.ts`). Modify `ui/src/model/ask.ts` (START? gold for `Question::Start`; the rate confirm), `ui/src/components/QuestionCard.tsx`, `fixtures/build.mjs`, `ui/e2e/parity.spec.ts`.

- [ ] **Step 1:** Red tests: `a_batch_card_has_a_row_per_item_with_its_chips`; `the_model_chip_offers_the_bounds_only`; `the_machine_chip_offers_machines_with_the_clone`; `leave_out_and_start_selected`; `not_now_sends_not_now`; `a_question_first_row_says_so`; `a_loose_item_card_has_one_row`; `the_rate_card_asks_rate_these_n`; `the_footer_counts_start_now_and_wait`. **Step 2:** Fail. **Step 3:** Implement. **Step 4:** Pass. **Step 5:** Parity shots against boards 4.4, 4.5, P3-B. **Step 6:** Commit `feat(ui): start cards`.

### Task 16: The batch report and the next-day strip (boards 6.3, 7.1; D8, D9)

**Files:** Create `ui/src/components/BatchReport.tsx` (+ test), `ui/src/components/NextDayStrip.tsx` (+ test), `ui/src/model/nextDay.ts` (+ test: away since, counts of merged, needs you, blocked from history lines after it), `ui/src/hooks/useAway.ts` (visibility and close time in `prefs`). Modify `ui/src/App.tsx` (the right column: the strip above Needs you; the Batches list and the report card), `ui/src/model/inboxDocs.ts` (`batchSettings` close), `fixtures/build.mjs`, `ui/e2e/parity.spec.ts`.

- [ ] **Step 1:** Red tests (the HUD keeps which reports it showed in `prefs`): `a_done_batch_opens_its_report_once`; `the_report_shows_counts_decisions_and_left_behind`; `copy_as_text_copies_the_report`; `close_sends_close`; `all_done_for_now_opens_the_report_on_close`; `the_strip_shows_after_an_hour_away`; `the_strip_stays_until_show_or_close`; `show_filters_the_hive`. **Step 2:** Fail. **Step 3:** Implement. **Step 4:** Pass. **Step 5:** Parity shots against boards 6.3, 7.1. **Step 6:** Commit `feat(ui): the batch report and the next-day strip`.

### Task 17: Limits and usage, the Item panel, the P2 look items (boards 5.16, 5.14, 5.9, 5.10, 3.6; D1 to D3)

**Files:** Modify `ui/src/components/settings/LimitsSection.tsx` (board 5.16: agents at once per machine, the two meters, the two rules with their chips, What holds work now from `holds`), `ui/src/model/settings/*` (the caps' keys go; `hosts.set` for agents at once; `usageRules`), `ui/src/components/ItemPanel.tsx` (Stop the agent, board 6.6), `ui/src/components/PlanCard.tsx` (D1), `ui/src/components/settings/ReviewRows.tsx` (D2), `ui/src/components/PermissionCard.tsx` (D3), the Usage card (its free answer), `fixtures/build.mjs`, `ui/e2e/parity.spec.ts`.

- [ ] **Step 1:** Red tests: `limits_shows_agents_at_once_per_machine`; `the_meters_show_percent_and_reset`; `a_rule_can_be_turned_off_and_its_threshold_set`; `what_holds_work_now_lists_each_item`; `stop_the_agent_sends_stop_agent`; `no_review_has_a_dashed_edge`; `an_empty_no_review_reason_reads_no_reason`; `the_reviewer_list_is_two_columns_on_a_phone`; `the_command_box_is_16px_on_a_phone`; `the_usage_card_shows_its_free_answer`. **Step 2:** Fail. **Step 3:** Implement. **Step 4:** Pass. **Step 5:** Parity shots against boards 5.16, 5.14, 6.6, P2's 5.9 and 5.10, and L2 to L4. **Step 6:** Commit `feat(ui): limits and usage, stop the agent, the P2 look items`.

## Part D: together

### Task 18: The e2e harness on batches (parallel worktree, from Task 2)

**Files:** Modify `e2e-app/support.mjs` (`startRun` → `newBatch(source, {agentsAtOnce})`: it sends the `newBatch` doc through `engine_send`, as Apply does, and waits for the batch's start card; `stopAndStartOver` → `closeAndNewBatch`), the 14 specs that call it, `e2e-app/scenarios.mjs`, the on-demand acceptance specs' start helpers (`acceptance-workers`, `-agents`, `-merge`, `-ssh`, `-p2`: a `list` source of the entry's Items and `agentsAtOnce` from the entry). Delete `e2e-app/specs/acceptance.e2e.mjs` (its proof was the rating cap). `docs/dev-env.md`.

**Interfaces:** The cost guard that replaces the caps: every acceptance spec starts a hand-picked (`list`) batch of the entry's Items, with `agentsAtOnce` from the entry (1 to 4), and the rate card's threshold of 10 asks before a large source.

- [ ] **Step 1:** Port. **Step 2:** Rebuild the debug shell; run `workers`, `prs`, `setup`, `plan-review-permission` and `routing` until they pass. **Step 3:** Commit `test(e2e): start batches, not Runs`.

### Task 19: P3 end to end on the fakes

**Files:** Create `e2e-app/specs/batches.e2e.mjs`, `e2e-app/scenarios.mjs` (`batches`, and `old-store`: F2's live store seeded), `testkit` (fake-claude sets as needed), `docs/dev-env.md`.

- [ ] **Step 1:** The spec: through the HUD, New batch (a list of two Items), New batch (an epic of three), and Add work (one link, Hold for my Yes); both start cards and the loose card answered Start; three Workers run at once with agents at once 2 per batch and 3 on the machine; the list batch's Items reach MERGE?, Merge, the batch ends by itself and its report card shows `2 merged` and "Left behind: nothing"; Pause while a Worker is in Implement: its `READY:` lands, the checks do not run (no checks call in the fake's log), a new start does not start, an Allow passes; Resume: the checks run once. The `old-store` scenario opens with batch `run`, its Worker kept (one `--bg`, no new start), its answered start card's Left out row still left out.
- [ ] **Step 2:** Rebuild; run it and the touched specs until they pass. **Step 3:** Commit `test(e2e): batches, pause and the old store on the fakes`.

## Part E: closing (controller)

### Task 20: Parity, review, CI, acceptance, PR

**Files:** Create `docs/plans/2026-11-20-user-flow-p3-acceptance.md`, `e2e-app/specs/acceptance-p3.e2e.mjs`.

- [ ] **Step 1:** A Fable judge (effort medium) compares the parity shots (1440×900, 1280×800, 390×844) with boards 0.1, 4.1 to 4.5, 5.1, 5.14, 5.16, 6.3, 6.6, 7.1, 7.6 and the page "P3 look decisions"; one fix wave; a second pass.
- [ ] **Step 2:** The whole-branch review on the most capable model; its single fix wave; a scoped re-review.
- [ ] **Step 3:** Push; CI green (every e2e spec, the `windows` job); fix at the root.
- [ ] **Step 4:** The real acceptance on the private test repository (`JARVIS_ACCEPTANCE=p3`, its entries in the untracked `e2e-app/acceptance.local.json`): (a) two batches (two hand-picked lists) and one loose Item run side by side; (b) one hand-picked batch ends by itself with its report; (c) PAUSE holds every step change: a `READY:` while paused runs no check, no fix round, no push and no start until RESUME, then each once; (d) a store that main's build (`2a3cb9b5`) left with a live Run opens as a workspace with that Run as batch `run`. Clean up after each try: close the try PRs, delete their remote branches, `claude rm` the sessions (`--discard-unpushed` where it asks). Record each check with its evidence.
- [ ] **Step 5:** Open the PR with before and after screenshots of every screen P3 changes (the same sample data on both sides, desktop and phone); stop before the merge to `main`.

---

## P2's known gaps: folded in, or left, and why

**Folded in** (they touch P3's code): the rule-builder minors and `--output` (Task 10, D15); "a retry's resume skips the limit" (Task 7); the empty "no review" reason (Task 17, D1); the Usage card's hidden free answer (Tasks 7, 17); "no clean up for a skipped Item" (Task 6, needed by the report's "Left behind"); the Item panel's Stop the agent (Task 5, 17; P2 cut it to P3); L2 to L4 (Task 17).

**Left for later:**
- **I4 residual** (closing keywords and `&` in reviewer notes) and **the no-hooks folder for `claude stop`/`claude rm`**: both are in the publish and clean-up code, which P3 does not change. Each is a small fix of its own; the next phase that touches publish (P4, the flow builder's step 11) takes them.
- **A relative Edit rule matches at any depth**, **the adopted-start case of I1**, **the Allowed or Denied row leaving the HUD**, **a resumed turn that repeats under `done`**, **the resume text on every snapshot**: the relay code, untouched by P3.
- **The planner's separator in answers**: the planner prompt, untouched.
- **The final review's minors M2 to M6**, **stale and merged-by-hand branches**, **the HUD's `shownList` mirror, the strip's focus and arrow keys**: none is on a P3 path; each leaves a visible effect and deletes nothing.
- **Ask mode's many cards for compound commands**: a property of the rule builder's strictness (R53 to R60), kept on purpose.
- **Change flow** in the Item panel and the flow chip's ▾: flows come in P4 (D11).

## Self-review

- §9.4 → Tasks: Add work (3, 8, 13), batches with start cards (3, 4, 14, 15), the hive with batch chips (12), PAUSED, START? for one loose Item, MACHINE DOWN before a start (5, 4, 7, 11, 12), reports (6, 16), Pause (5, 11), the next-day strip (16), limits and usage (7, 17); deletions: the start screen (11), the caps (1, 7, 17), the run report (11), the wake words (1, 9, 11); Run to Workspace in code and glossary (1, 2); the migration (1). Done-when: Task 19 on the fakes, Task 20 for real.
- The Review Focus lines each have their tests: 1 in Task 1, 2 in Task 5, 3 in Task 3, 4 in Task 6, 5 in Task 7.
- Types used across tasks: `BatchId`, `Batch`, `Source`, `Workspace`, `Paused`, `StartChoice`, `Question::Start`, `StartRow`, `Question::Draft`, `UsageRules`, `HoldLine`, `BatchReport`, all defined in Task 1 or in the task that produces them.
