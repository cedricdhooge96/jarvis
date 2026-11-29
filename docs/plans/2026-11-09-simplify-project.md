# Simplify the project: cleanup plan and deferred findings

The cleanup's outcome is in the PR.

A whole-project `/simplify` on 2026-11-09 (six read-only reviews: reuse, simplification, efficiency,
altitude, useless tests, skill breaches). This file is the record: the tasks are what the cleanup PR
does, the deferred list is what it leaves on purpose. Line numbers are as of `dcf6001`.

## Global Constraints

- **No behaviour change.** Every published line, frame, store shape and wait stays as it is. A task
  that finds a helper would change a visible string or a wait keeps that site out of the helper, or
  leaves the finding and reports it. A finding that needs a behaviour change to pass comes out.
- Existing tests are the safety net: an edit here is a refactor, so a test edited to pass is a red
  flag and goes in the report. New helpers get a small test only when they hold a rule of their own.
- Domain stays pure (no async, I/O, tracing). Glossary words only. `#[expect(lint, reason)]`, never
  `#[allow]`. No organisation names.
- Scoped retesting (CLAUDE.md): fmt, clippy and only the touched tests. No workspace test run, no root
  `npm test`, no real `claude` or GitHub. Cargo target dirs stay on disk, never under `/tmp`.
- Small commits, one finding each, saying what was removed and why. Never push.

## Tasks

### Task 1: Engine domain helpers

Skills: `jarvis-app`, `rust-best-practices`, `domain-driven-design`, `implementing-domain-driven-design`.
Files: `engine/src/domain/`, and only the named sites in `engine/src/stdio/actor.rs`.

1. **Keys of an Item.** Add `Item::repo_name()`, `Item::issue_key()`, `Item::pr_key(&id)` in
   `domain/item.rs`, and `Work::read_pr(id, repo, number)`. IssueKey sites: `commands.rs:710,975`;
   `answers.rs:502,638,934,988`; `hold.rs:1171`; `umbrella.rs:99`;
   `run_rules.rs:1520,1549,1570,1695,1750,2563,3398,3430,5303`; `actor.rs:338-345`. PrKey sites:
   `commands.rs:654`, `answers.rs:858`, `probe.rs:282`. `Work::ReadPr` sites: `commands.rs:347`,
   `run_rules.rs:2978,3083,3178,3227,5212` (four share one `.then(..).into_iter().collect()` block).
   `actor.rs` prelude ×4 in `qa_order`, `design_check_order`, `stop_order`, `resume_order`. Then the
   other bare `RepoName::new(item.repo…)`, about 53 hits. `Item.repo` stays a `String` (published).
2. **Asking again.** `answers.rs:1017-1038` `asked_again` exists but is bypassed: give it a
   `prefix: &str` and make it `pub(super)`; use it at `answers.rs:434-441,896-908,950-961,1117-1130`
   and the closure at `repo_asks.rs:641-654`. Add `run_rules::noted(id, doc, now, note) -> Taking`,
   have `Take::taking` call it, and replace the `only` closures at
   `answers.rs:161,386,479,1050,1246,1417,1575`, `repo_asks.rs:614`, `commands.rs:443`. Add
   `asked::ask(next, questions, inbox, prefix, question) -> Option<QuestionId>` for next id + insert +
   push: `run_rules.rs:2921,3561,3667,3888,5242,5266`; `answers.rs:674`;
   `repo_asks.rs:436,444,491,526` (the first two hold split borrows and may stay).
3. **Yes and No.** In `question.rs`: `YES`, `NO`, `enum YesNo`, `YesNo::read(&str) -> Option<YesNo>`,
   `Question::yes_no(..)`. Word consts at `handoff.rs:42`, `umbrella.rs:26`, `hold.rs:27`,
   `answers.rs:61,64`, `repo_asks.rs:53,54`, `pr_merge.rs:123,126`, literals at
   `gate.rs:148-150,539`, `worker.rs:1106`. Reads: `reads` closures in `answers.rs:256,415,492,619,985,1069`,
   `repo_asks.rs:295`, `handoff.rs:238`, `umbrella.rs:231`, `hold.rs:983,1126`, `pr_merge.rs:475-477`.
   `Question::Confirm` literals: `handoff.rs:104`, `umbrella.rs:188`, `hold.rs:557,779`,
   `pr_merge.rs:617`, `repo_asks.rs:198`, `worker.rs:1100`, `gate.rs:533`. Keep the `is_*` predicates.
4. **History helpers.** One seam on `Item`: `lines_since(since)`, `has_line_since`, `add_once`,
   `newest_line_is`. Twins: `guard.rs:61,70`, `run_rules.rs:2491,2647,3112`, `follow.rs:334-345`.
   `since` filter: `follow.rs:138,1007`, `pr_merge.rs:657,674`, `umbrella.rs:144`, `repo_asks.rs:572`,
   `run_rules.rs:2494`. Newest line: `run_rules.rs:2688,2726,2768,2877`. A
   `WriteLines { landed, held, failed_lead }` for `move_landed`, `move_failed`, `close_landed`,
   `close_failed` if it reads simpler. `umbrella::closed_once` scopes only its "would" line: it keeps
   its shape. No store or wire change.
5. **Row and tail.** One `resolve(row, TailRead) -> Working | Waits | Ended | Booting` in `agents.rs`
   for `agents.rs:314-323`, `run_rules.rs:4381-4388,4404-4434`, `run/workers.rs:566-576`. What an
   unread tail means is a caller's parameter; the `delivered`/`resumed` exception stays in `worker_row`.
6. **Inbox rule out of the actor.** `actor.rs:900-923` `take_waiting` matches each `InboxDoc` kind:
   move the decision to a method on `InboxDoc` in `domain/inbox.rs`, with its rule tested there. Also
   `actor.rs:957-968,669-676` into `PortFacts::learn`, the twin `RunContext` build (`actor.rs:733,973`)
   into one function, and `asset_bytes` for `actor.rs:443,490`.
7. **`Pr.fork`.** `Option<bool>` with one writer (`run_rules.rs:3379`, `then_some(true)`) becomes
   `bool`, skipped when false; same wire shape; regenerate `ui/src/protocol/generated/`; `NextMove.tsx:37`.

### Task 2: Engine I/O helpers

Skills: `jarvis-app`, `rust-best-practices`. Files: `engine/src/github/`, `engine/src/run/`,
`engine/src/store/`, `engine/src/protocol/`, `engine/src/stdio/writer.rs`, the `to_wire` call in `actor.rs`.

1. **Mutation outcome.** `write_outcome(client, op, query, vars, |data| bool, otherwise)` and
   `required(answer, pick, what)` in `github/mod.rs`, from `issue.rs`'s `sent` and `refused`.
   Sites: `issue.rs:229,256,284`, `pr.rs:320,355,380,415`, `board.rs:316-345` (`move_status`), node
   unwrap `issue.rs:203`, `rating.rs:155`, `pr.rs:158,281`, "no project" `board.rs:497`, `probe.rs:278`.
   `create_issue`, `move_status`, `merge_pull_request` keep their own mapping on top.
2. **Exec collect.** `rate.rs::collect(client, exec, max_stdout) -> Result<Out, Ran>` for
   `rate.rs:376-396,585-608`, `workers.rs:1205-1234`; `last_line` twins `rate.rs:612`, `workers.rs:1182`;
   `Exec::fixed(argv, cwd, timeout)` in `host/protocol.rs` for `rate.rs:366,576`, `workers.rs:624,665,898`.
   Over-cap reasons differ, and `run_print` keeps stdout on an early end so its windows survive: keep both.
3. **Aliased reads.** `aliased(template, AliasOf { prefix, field, fragment }, ..)` for
   `board.rs:924-948`, `pr.rs:436-456`; `read_aliased<T>` for `issue.rs:113-144`, `pr.rs:214-255`,
   `board.rs:895-917`, `probe.rs:359-381`; one wire type for `board.rs:882`, `probe.rs:309`; export
   `by_repo` for `run/writes.rs:51-57`. **A parameter must stay:** `issue_ids` and `pull_lines` fail on a
   null `repository` (`issue.rs:122`: it must not read as "no blockers"), board and probe default.
4. **Snapshot copies.** `to_wire` takes the `Snapshot` by value (`protocol/mod.rs:48-57`,
   `actor.rs:1132`, `store/mod.rs:269-270`); the writer serializes a borrowed frame
   (`stdio/writer.rs:70`); `Store::commit` (`store/mod.rs:505-523`) stops cloning the inbox if a swap
   with rollback on a failed write reads simple. The failed-write path keeps its exact behaviour.

### Task 3: UI

Skills: `jarvis-app`, `vercel-react-best-practices`, `vercel-composition-patterns`, `tailwind-css`,
`design-system-patterns`, `vitest`, `domain-driven-design` (for `ui/src/model/`). Files: `ui/src/`.
Rendered pixels stay as they are.

1. **Rules out of components into `ui/src/model`:** `ChoiceCard.tsx:76` `canClarify`;
   `QuestionCard.tsx:67` and `ChoiceCard.tsx:62` "is a gate" (one `isGate`, which `hud.ts:1103` has);
   `App.tsx:178`; `Hive.tsx:48,51,62,197,198,223` `hex.label ===`; `Hive.tsx:236` tone from `fold.word`;
   `Hive.tsx:30` `PHONE_WORDS` (the model gives `cell.phoneLabel`).
2. **Restated invariants.** `hud.ts:1266-1267` copies `inbox.rs:17` (read it from a generated or
   fixture value if one exists; else leave and report). `shell/src/commands.rs:23` `ASSET_LIMIT` imports
   the engine's constant as `SEND_LIMIT` at `:28` does (make `store/mod.rs:45` public).
3. **Label.** `Hive.tsx:127` "Add an issue or a task for Jarvis" breaks the glossary: use "request" and
   update its tests and any e2e selector. This one is a deliberate visible change.
4. **Primitives.** A `HexCell` for `Hive.tsx:120,166,204,239-240` (test and README row first, per
   `.claude/rules/ui-components.md`). Parts for `History.tsx:50,68`, `ItemPanel.tsx:77`, `Attachments.tsx:79`.
   Class repeats: `Hive.tsx:33-34`/`Header.tsx:48-49`, `HostsSection.tsx:266,292`, `Attachments.tsx:84,97`,
   `OptionRow.tsx:59,72`, `QaTest.tsx:99,126`, `Pane.tsx:18,19`. Do not widen the guard.
5. **Context values.** `useMemo` or direct value at `Card.tsx:69`, `Stepper.tsx:107`, `ListRow.tsx:74`,
   `FilePicker.tsx:29`.
6. **Send.** `useSendLock` with a fixed key in `AddDialog.tsx:42-64`, `SettingsDialog.tsx:47-92`,
   `RequestPanel.tsx:27-37`. `replyError(reply)`, `errorText(error)` in `components/send.ts` for
   `send.ts:28,32`, `boot.ts:34`, `HostsSection.tsx:99,102`, `useProfileImport.ts:81,84` (it uses `||`, so
   an empty message: keep that), `transport/shell.ts:21`. `requestCellId(id)` in the model for
   `App.tsx:168`, `hud.ts:1255`. `item(fields)` from `Hive.test.tsx:16`, `NextMove.test.tsx:16` to
   `test-support.tsx`.
7. **Test hygiene.** `vi.useFakeTimers` or `expect.poll` for `Hive.test.tsx:46`, `ChoiceCard.test.tsx:269`,
   `useFocusHome.test.tsx:47,70`. `restoreMocks: true` in `vitest.config.ts` (`FilePicker.test.tsx:70,99`).
8. **Dead exports.** `hud.ts:682 flippedIds`, `hud.ts:976 newQuestionIds`, `scope.ts:232 scopeErrors`,
   `Hex.unknown` (`hud.ts:618,650`): delete, moving their tests to the inner functions.
9. **Comments.** Delete the "old `x`" and "the old page" citations under `ui/src` (about 128 lines).
10. **Split `hud.ts` last.** Into `ui/src/model/` files by its section markers, direct imports, no
    barrel; the hive helpers `hud.ts:1186-1210` move to `geometry.ts`, which stops re-exporting. The
    tests follow where it is cheap. One commit, nothing but moves.

### Task 4: e2e helpers

Skills: `jarvis-app`. Files: `e2e-app/support.mjs`, the CI-run `e2e-app/specs/*.e2e.mjs`. The four
`acceptance*` specs stay untouched but must keep working: do not change what they import.

`select` to `support.mjs`, one form (pressed check plus `waitAtRest`), from `workers:52`, `run:75`,
`agents-guard:30`, `agents:87`, `prs:85`. `history` to `support.mjs`, from `agents-guard:25`, `agents:77`,
`prs:59`, `prs-guard:36`, `workers:104` (two signatures: pick one). Compare the three `waitForQuestion`
(`workers.e2e.mjs:96` and two by grep) and share them if they agree. `profiles:81` uses `setValue` on a
start screen field, against `typeOver`'s doc: use `typeOver`. Un-export `engineLogFiles`, `profileNameOf`,
`bgCalls` (`support.mjs`) and `WORKING`, `TEST_PROFILE`, `DEFAULT_MAX_RATINGS`, `AGENTS_PROFILE`
(`scenarios.mjs`) if nothing imports them, acceptance specs included. Run `npm test`'s `e2e-app/*.test.mjs`
part and one or two changed specs on a debug shell built in the worktree.

### Task 5: Delete useless tests

Skills: `jarvis-app`, `rust-best-practices`, `vitest`. The list is in the review's report file, handed
over at dispatch. **Before each delete, open its cited cover at the cited line and confirm the assert is
there.** A cover that does not hold: keep the test, say so in the report. Honour the conditions (add the
`MERGED` line assert to `run_rules.rs:23177` when deleting `:21114`). Kept on a ruling: `wsl.rs:490`, as
the version pin is the reminder to look at the helper protocol (rename it to say so; drop its redundant
plan-B version check); `run_rules.rs:21606`; `github.rs:1673`; the `#[ignore]` tests in `host.rs`. Also the
table merges in the list, but `merge.rs:54-85`, whose move to a fixture is deferred. Then redeclared domain test helpers: `at(text)` `github.rs:594`, `probe.rs:376`,
`design.rs:401`, `repo_asks.rs:734`, `qa.rs:543`; `now()` `gate.rs:764,1111`, `hold.rs:1531,1788`,
`answers.rs:1697`, `request.rs:653`, `relay.rs:779`, `run_rules.rs:6836`; `item_id`/`id` `answers.rs:1718`,
`dispatch.rs:829`, `park.rs:82`, `request.rs:661`, `relay.rs:775`, `run_rules.rs:6965`, `carry.rs:713`,
`gate.rs:1115`; into a `domain/examples.rs` beside `carry.rs:580`'s `examples` (`now` is `at(NOW)`: the
dates differ by module, keep each).

### Task 6: Test harness twins

Skills: `jarvis-app`, `rust-best-practices`. Files: `engine/tests/`, `testkit/`.

`script()` ×5 (`common/mod.rs:274`, `host.rs:131`, `rate.rs:129`, `run_start.rs:144`, `rater_real.rs:68`:
the last lacks the `ETXTBSY` `cp`), `gone()` ×3 (`common/mod.rs:312`, `rate.rs:470`, `helper.rs:313`),
`git()` ×4 (`rate.rs:593`, `run_rate.rs:861`, `run_workers.rs:825`, `workers_real.rs:159`) into a new
`testkit::proc`. `Fixed`, `client`, `fake_serving` from `github.rs:59-112`, `github_board.rs:26-54`,
`github_rating.rs:33-56`, `github_logs.rs:26-62` into `tests/common/github_client.rs`, by `#[path]` as
`in_process.rs` is. Delete `run_start.rs`'s own `Site` (76-140) and `Engine` (188-330) for
`common/mod.rs`'s: it needs an `until_ordered` (ordered `Snapshot`, `saw_unreachable`), and its `gh` stub
defaults differently (a `logged-in` file against `logged-out`) and it launches with no
`CLAUDE_CONFIG_DIR`: if these cannot join cleanly keep that twin and report why. `*_real.rs` must still compile.

### Task 7: Pub narrowing and dead code

Skills: `jarvis-app`, `rust-best-practices`. Files: `engine/src/`.

Enable `unreachable_pub` for the engine (or use `pub(crate)`/`pub(super)` directly, whichever the compiler
checks best with a lib and a bin) and narrow the about 142 `pub` items no other file names (`pr_facts.rs`
18, `hold.rs` 11, `design_check.rs` 10) and the 54 of 218 `domain/mod.rs` re-exports with no user outside
`domain/`. Delete what the compiler then reports dead. Mind `engine/tests/` and `testkit`, which use the
lib's public API. Delete the comments citing the old page (about 10 in `engine/src`, 1 at
`fixtures/build.mjs:8`) and the 5 engine comments pointing at "`SKILL.md`'s command table". Then extend
the dead-path gate (since deleted) to fail on the phrase "old page" and "the old `" (exempting `docs/plans`).

### Task 8: Move `run_rules.rs`'s tests

Skills: `jarvis-app`, `rust-best-practices`. One commit of moves, no test body edited.

`engine/src/domain/run_rules.rs` is 25k lines, 74% tests (from line about 6799). Move them to
`engine/src/domain/run_rules/tests/`: `mod.rs` plus one file per existing inner mod (`pr_reads`, `on_hold`,
`delivery`, `hand_off`, `qa_author`, `design_route`) and one per banner of the top block (start and board,
poll and caps, results and commands, permission relay, resume, worker poll, agents dispatch, died-in work,
reconcile), shared helpers in `tests/support.rs`. `run_rules.rs` keeps its path and `#[cfg(test)] mod tests;`.
Children reach private items, so nothing widens. The test count stays exactly the same: show it
before and after.

### Task 9: Docs and skills true

Skills: `jarvis-app`. Files: `docs/hud-contract.md`, `.claude/skills/jarvis-app/SKILL.md`,
`.claude/skills/design-system-patterns/SKILL.md`, `.claude/skills/tailwind-css/SKILL.md`,
`.claude/rules/ui-components.md`, `ui/src/index.css` comments, `ui/src/components/ui/README.md`,
`engine/src/domain/ids.rs:150` doc.

1. The skill's Gates and checklist say "Root `npm test` passes after every change" and `cargo test
   --workspace`; CLAUDE.md's scoped rule wins. Rewrite them to it.
2. Glossary: add `cherry-pick` to `Class` (`item.rs:49-51`). The ban on "prompt" contradicts
   `worker_prompt` and friends: narrow it, naming what the text a Worker gets is called.
3. Stale: `tailwind-variants` and tw-animate-css (`design-system-patterns/SKILL.md:96`, the `tailwind-css`
   description: the repo uses `recipe.ts`, and `ui/package.json` has neither); `jarvis-app/SKILL.md:17`
   "Plan B adds the fake `claude`", `:121` "later, dispatch". The contract's `repo-<name>-<k>` and the
   doc at `ids.rs:150` against `repo_asks.rs:243`'s `repo-<owner>-<name>-<k>`; add `merge-`, `part-of-`.
4. `ui-components.md:19` "Only the semantic layer reads them" against `index.css:9,104-105`: reword one
   to what the code does. "phase 3c" (off-scale values) is not Plan 3C: reword `README.md:29`,
   `index.css:15`, `ui-components.md:23` so the debt is named without a phase that does not exist.
5. `docs/hud-contract.md`: add a frames section (CLAUDE.md points there; only the inbox kinds are
   listed), from the skill's table.
6. The skill's module map follows this branch's moves: new helpers worth naming, `hud.ts`'s split, the
   tests' folder. Keep it short; do not grow the map's prose.

## Planned but not done

The outcome for the tasks that did less than their text.

- Task 1.5: `run/workers.rs` `told_read` is not moved onto `turn_told`: it maps read errors and decides no turn.
- Task 1.4: no `WriteLines`: it added 25 lines and a concept.
- Task 2.4: the writer's borrowed frame was built, then reverted (0ebbb6c): it saved about 2 ms per publish for 18 lines and a second `type` tag. `Store::commit` keeps its clone: a change closure edits docs in place, so a rollback needs the copy.
- Task 3.2: `ui/src/model/maxWorkers.ts` restates the limits: no generated or fixture value carries the range.
- Task 3.4: no part for `ItemPanel.tsx:77`, `History.tsx:50` (`.panel-status` is a selector; strings differ) or `Attachments.tsx:79` (one site).
- Task 3.5: `Card.tsx`, `Stepper.tsx`, `ListRow.tsx` keep inline context values: `useMemo` adds lines and saves no render as their consumers are the caller's children.

## Deferred: not in this PR

Redesigns, wire or store changes, or rulings for the user.

| Finding | Why deferred |
| --- | --- |
| **`Item.next` is an untyped state machine.** About 58 reads drive logic; `Held::next()` renders text that `for_room` and `is_held_line` parse back; `retry` is an 11-arm ladder over it. An engine-only `item.wait: Wait` with `next` rendered from it. | Own plan, store schema 4 |
| **`Item.history` is the idempotency ledger.** About 40 readers; `resolved_ids` parses ids from a sentence; `void_refused_fix` undoes a step by deleting a line. Typed entries `{at, fact, held}`. Task 1's seam makes this a swap. Trade-off: one commit today cannot let display and fact diverge. | Own plan, store schema 4 |
| **The write guard as a text prefix.** `guard::holds` and about 217 guard lines exist so one Run resumed without the guard sends what it held (Ruling 3B-P3). The guard needs `--dev`; no e2e exercises that resume. Dropping it removes the `guarded` input across 13 files. | Reverses a ruling: the user's call |
| **Questions routed by visible text.** 10 detectors read evidence or wording. An engine-only `purpose` set at asking, matched once. | Store field plus load-time derivation: small plan |
| **`BoardCommit` passed as a parameter.** Derivable as `run.boarded && !run.board_awaited`; reviews disagree on risk (a live Run with no id reads differently). | Settle the old-store question first |
| **Old-store compatibility.** `Gates::Legacy` (also a live "not read" sentinel, `board.rs:964`), migrations 1 to 3, about 10 "before the field" branches. Dead if no older store exists. | The user's call |
| **`chase` validated, then ignored.** Rules in `profile.rs`, `profileRules.ts`, cases, every profile (deliberate, 546e26c). | Behaviour: a refused profile would import |
| **`Item.tier`/`track` duplicate `Rating`.** Dual writes; readers split. | Wire change |
| **`ui/src/transport/profileRules.ts`** restates the engine's rules for a fake (225 + 118 lines). `getComputedStyle` asserts (158 in 42 test files) pin a finished migration. | Test fidelity trade-off: the user's call |
| **HUD parses engine text** (`report.ts:29-48`, `hud.ts:340-352,1307`). Publish `cherryPickOf`, a merged record, a delivery enum. | Additive wire change: own task |
| **Carry keep-rules as a table.** Same count of rules; the gain is explicit precedence; the text reads go only with `next` and `history`. | After the above |
| **`claude -p` try loop ×3** (`rate.rs:297`, `qa.rs:115`, `design_check.rs:102`), **host wait ×4** (`ready_host`, `HostWait`, `qa`, `design_check`), **`run_loop`'s 485 lines** (`run/mod.rs:194`). | Strings and waits differ; `select!` surgery |
| **Production split of `run_rules.rs`** (about 6,800 lines; 16 seams) | Docs cite the path; after the test move |
| **Idle commit.** `Probed` rewrites the whole store and publishes each minute for `lastWake` alone (`run_rules.rs:6122`). `Store::advance` could carry it. Largest real runtime win. | Changes what is on disk after a crash |
| **Inbox never shrinks**, and the dispatch rescans it per Item (`gate.rs:132`, `dispatch.rs:418`). Compute once per pass; archive old taken docs. | Measure first: a store-sized benchmark |
| **Serial reads** in the Run's loop (`read_ports`, `read_new`, no timeout on a frozen helper) and the poll (`read_due`); **attachment bytes** on the actor thread (`actor.rs:444,496`). | Settling order needs care |
| **Shell parses and re-serializes every frame** (`supervisor.rs:251,275`, `relay.rs:124`). | Drops typed validation in the shell |
| **Test and CI time.** `--min-poll` for e2e (estimated 6 to 9 min per push); a seam for `AGENTS_POLL`; nextest in CI; `CARGO_INCREMENTAL`; the musl build's only consumer is off. | CI and runner image changes: own task |
| **TS ids unbranded** though the skill requires it; **bare `String` ids** (`Question.repo`, `worker.id`, `sessionId`); **stringly errors** (120 sites, many are reasons that land in `next`). | Redesign, or change the rule |
| **`QuestionCard`'s 16 props.** | Redesign |
| **`SKILL.md` is 126 KB** with one 71,614-character cell, loaded before any change (estimated 30k tokens per agent). One line per module. | The user's call |
| **Personal email in six plan docs**: `git -c` lines. History keeps it after an edit. | The user's call, with a history rewrite if the repo goes public |
| **`Inner.helper` and `HelperInfo`** are read only by a manual `Debug`, and about 223 of the 408 remaining `pub` names are named only by tests (a later pass could move those tests or narrow them). | rustc reports neither; a library with integration tests cannot say "public for tests" |
| **`.superpowers/` is ignored**, so a public clone loses CLAUDE.md's pointers. `merge.rs:54-85` to a shared fixture may expose a real TS difference. | Check apart |
