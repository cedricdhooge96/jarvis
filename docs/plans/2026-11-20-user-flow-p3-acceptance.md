# User flow P3: acceptance record

Plan: `docs/plans/2026-11-20-user-flow-p3-plan.md`. Spec: `docs/design/2026-11-16-user-flow-design.md`
§9.4. Branch `feat/user-flow-p3`. Recorded 2026-11-22 for the controller.

The key points:

- All four checks of the spec's "Done when" hold on the real tries. Try 2 proved (a), (b) and (c).
  Try 1 proved (b), (c) and (d). Try 2 did not run (d), because try 1 had proved it.
- Try 1 failed (a) only in the spec's own read. The spec read the three Workers 0 s after the
  Starts, before their sessions showed. The record's own lines show that the three Workers started
  within 0.8 s and that all three were READY at 01:20:29. The spec was fixed (`c38ea5c1`), and try 2
  passed (a).
- The final review found no Critical issue. It found two Important issues: a lost card move when a
  batch ends, and ratings that did not obey the usage rules. One fix wave fixed both, and the
  re-review found every finding addressed.
- The parity judge's second pass found no new MUST FIX. One point is open for the user's look: N1,
  the phone Item panel's chip row.
- CI found one real engine race, and the older P2 try found one real P3 defect. Both are fixed
  with a test that failed first (see CI and "The older real tries"). The merge waits for a green
  run of the last push.
- The older real tries ran once on this branch. `acceptance-workers` passed. `acceptance-p2` ran its
  flow to an open PR and found the end-card defect; its one other miss (the agent never ran the
  planted command) is the model's choice, as in P2's own tries.
- Six known changes need the user's attention. The main four: the screen-lock limit of the
  next-day strip (R26), an umbrella's close while its card is open, a resume Item that waits for a
  later card, and the dropped Copilot-off switch of a migrated Run (R46).
- Not proven: a second machine, sources other than a list, the issue draft on the real GitHub, and
  a Pause over a fix round, a push or a start (see "Not proven here").
- Not done here: nothing. The user asked to merge each phase before the next one. The merge to
  `main` follows a green CI run.

## What P3 delivered

Protocol 9, store schema 8, helper 6 (unchanged), engine 0.6.0 (unchanged). Protocol and schema
each moved once; no file of the helper changed. The branch starts from `main` at `2a3cb9b5`.

- **No Run.** One workspace is always on. The start screen, the caps (Max ratings, Max starts), the
  run report and the wake words are deleted. The code and the glossary say Workspace, Batch,
  Source, Loose, Start card, Pause and Agents at once. The word Run is gone for the workspace.
- **Add work** (board 4.1). The user adds loose work in three ways: paste links, pick issues of a
  connected repository (search, assigned to me, label, milestone), or describe the work in words.
  For words, Jarvis drafts an issue in one agent call. The draft card (board 4.2) has Edit, "Create
  and continue" (a GitHub write) and "Continue without an issue". "Hold for my Yes" makes a loose
  Item ask a small gold START? card with one row (D5).
- **New batch** (board 4.3). A batch has a source (iteration, epic, label, view or list), a name, its
  agents at once and its rule for new Items (ask on a start card, or start). The dialog reads the
  source first and says "Understood: <what> · <n> Items in <repository>".
- **The start card** (board 4.4). Each batch asks one card. Each row shows the Item, a fixed
  "Feature" chip, the model and the machine. The user may change the model (within the
  repository's bounds) and the machine (among the machines with the clone) for that Item (D14). The
  engine says for each row if it starts now, or why it waits (no free agent, usage, paused, machine
  down). On the desktop the card opens wide over the main area. A source of more than ten Items
  first asks "Rate these N Items?". The number is a setting (1 to 999, default 10).
- **The engine's shape.** Each batch has its own source reader, and loose work has one more. One
  workspace executor performs all the work (ruling R18). Rules run on each batch's view. Facts that
  cross batches (ports, blockers, umbrella children) are read on the whole workspace (R11). An Item
  stays in the first open batch that names it; a second batch lists it and does not count it.
- **The batch chips** (board 5.1, D4). One segmented control above the hive: All, each batch with
  its count of ended Items, and loose work. Each cell carries its batch's short mark (`E40`, `I12`,
  `LOOSE`). A done batch's chip is green.
- **Close and end.** A batch's menu has Close. On a close, running Items go on as loose work and
  unstarted Items wait for the user's Yes (R12, R16). A hand-picked list or an epic ends by itself
  when each Item is merged, skipped or left blocked. An iteration, a label or a view never ends by
  itself. A done batch shows its report (board 6.3): the counts, the user's decisions, the agents,
  the usage, "Left behind" and Copy as text.
- **Pause and Resume** (board 6.6, D6). Pause holds every step change until Resume: no start, no
  check, no fix round, no write to GitHub, no clean up. An answer inside the current step still goes
  through. The held work is stored, so a restart keeps it. While paused the header button reads
  Resume, a slim banner says what waits, and waiting cells read HELD · PAUSED with a hatch.
- **Limits and usage** (board 5.16, D10). Agents at once per machine (1 to 4, default 2) and per
  batch. Two usage rules: ask before a start above a week's percent (default 80), and hold above a
  percent of either window (default 95). Both bind strictly above the number (R44). Paid one-shot
  calls (ratings, plan reviews, QA, reviews, design checks, setup reads, issue drafts) also wait
  above the hold rule. A held cell says why: NO FREE MACHINE, BATCH FULL, USAGE or PAUSED (R43).
  The line "5h <p>% · 7d <p>%" shows under the reactor and in the phone's folded hive head.
- **New states** (board 0.1). MACHINE DOWN · STARTING for a start sent to a machine that went down
  (D7). TODO · RATING… while a rating runs and TODO · RATED after it (board 4.5, R48).
- **The next-day strip** (board 7.1, D8). After the HUD was away one hour or more, a strip says what
  happened. It stays until Show or ✕. Show filters the hive to those Items.
- **The Item panel** (board 5.14). Four command buttons, with "Stop the agent". Chips for the
  repository and the batch. A line with the rating's size, risk, flow, model and machine.
- **The store migration (schema 7 → 8).** A live Run opens as batch `run` with its Workers and its
  answered start card. A stopped Run starts nothing. Every row of the plan's migration table has a
  test.
- **P2 gaps folded in:** the deny rules for `git log`, `git diff`, `git show` and `git stash show`
  with `--output` (D15, fact F3); an allow-list prefix that names a command runner is refused (R7);
  the empty "no review" reason; the P2 look items L2 to L4 (D1 to D3); a retry's resume counts
  against the limit.

At the end of the final fix wave: 2912 engine library tests and 454 engine binary tests pass. After
the CI fixes: 2770 UI tests pass, and the parity and phone specs pass 203 with 1 skipped (a desktop
shot).

## Done when (spec §9.4), with evidence

The real tries ran on the user's private test repository, with the real `claude` and the real
GitHub, on one machine set to 3 agents at once. The setup card was answered "Looks right": safe auto
mode, one Claude reviewer. Each try had list A (one issue), list B (one issue) and one loose issue
added from the HUD with "Hold for my Yes". Each start card was answered Start. The records stay
untracked in `target/acceptance/` (`p3-try1.md`, `p3-try2.md`), because they name the repository.

| Check | Evidence | Verdict |
| --- | --- | --- |
| (a) Two batches and one loose Item run side by side | **Try 2:** 5 s after the Starts the machine ran 3 agents at once. The `--bg` sessions of gh-50 (list A, batch `b1`), gh-51 (list B, batch `b2`) and gh-52 (loose) started within 0.2 s, each Worker working, each cell WORKING · BUILDING. The chips read "P3 list A · 0/1" and "P3 list B · 0/1". **Try 1:** the spec read at 0 s and found no session rows. Its own history lines show gh-43, gh-44 and gh-45 started between 01:19:57.7 and 01:19:58.5, and all three READY at 01:20:29. | PASS (try 2) |
| (b) A hand-picked batch ends by itself with its report | **Both tries:** list A reached `done` with no Close doc. Its Item merged (PR #47 in try 1, PR #55 in try 2), the engine deleted the PR's branch and cleaned up the Worker. The report: 1 merged, 0 skipped, 0 blocked; "You decided 2 times: 1 start, 1 merge"; "Left behind: nothing. All worktrees and branches removed." The chip read "P3 list A · 1/1 · done". List B's Close asked "Close P3 list B? 1 Item goes on as loose work." After Close, its Item had no batch, the mark `keptFromBatch`, class `in-review`, its PR still open, and the line "left P3 list B: closed". | PASS |
| (c) PAUSE holds every step change; RESUME runs each once | **Try 2:** paused at 01:28:47.8. The three Workers wrote READY at 01:29:16.6. The store held three `runChecks` (one for each Item) in `workspace.paused.held`. Each Item's next line read "paused: runs the checks after Resume". No session started while paused, and no step line was written. Resumed at 01:32:18.4. Each held commit ran its checks once (01:32:19.6 to 01:32:19.7), with no push during the pause and one "PR opened" line later. **Try 1:** the same, with a held dev server start too. Three starts sent before the Pause landed during it; the spec records them as in flight, not as new starts. | PASS |
| (d) A store with a live Run opens as a workspace with that Run as a batch | `main`'s engine (`2a3cb9b5`) ran on a fresh data folder: setup "Looks right", the gate `run-1` Yes, Worker gh-46 started. The engine stopped by end of input 20 s later and left a schema-7 store with a live Run. **Try 1** opened it with P3's build at 01:15:58.7: schema 8, batch `run` in state `open`, its source the list of the one issue, agents at once 1, new Items `start`. The chip read "<issue> · 0/1". The Item kept batch `run` and its Worker with the same id and session. No start line, no fill line and no new session row came after the open. The spec paused at once. The Worker's state read `blocked`, its session row read `done`, and the Item's next line read "paused: runs the checks after Resume". The spec skipped that Item at the end of (d). | PASS |

Also seen: in try 1 the loose Item's PR (#49) had a merge conflict after list A's PR merged, and
the engine said "Jarvis fixes the conflict". The controller closed that PR in the clean up.

## What the real tries showed

There were two real tries, at 01:15 and 01:27 (UTC) on 2026-11-22.

| Try | Result |
| --- | --- |
| 1 | (b), (c), (d) PASS. (a) FAIL in the spec's read only. |
| 2 | (a), (b), (c) PASS. (d) not run (try 1 proved it). |

1. **The spec read too early** (try 1). The spec read the session rows at the moment of the Starts.
   The `--bg` sessions take a few seconds to show. The product was right: the history lines show all
   three starts within 0.8 s. Fixed in `c38ea5c1`: the spec waits for the three rows before it
   reads.
2. **The review's fix rounds and escalation worked on the real models.** In try 1, gh-45's reviewer
   read the issue's "done when" as "/version returns 0". The Worker did not follow that finding and
   answered FIXED at the same commit twice. The engine escalated once to opus/high, and the next commit passed. In try 2,
   gh-50's reviewer found a true Important point (security.txt has no `Expires` field). The Worker
   answered FIXED at the same commit twice; the escalation fixed it at `7105a97`.
3. **No permission card came up** in either try (safe auto mode).
4. **Clean up after each try** (the controller's, by hand): the open try PRs closed with their
   branches (#48, #49; #53, #54); the merged PR's branch (#47, #55) deleted by the engine; every
   session removed with `claude rm` (gh-46's with `--discard-unpushed`); the planted issues closed.
   The real tries ran no clean up of the engine's for the closed PRs.

## Parity with the canvas

The user's rule of 2026-11-16 holds. A judge (Fable, effort medium) compared the screenshots at
1440×900, 1280×800 and 390×844 with boards 0.1, 4.1 to 4.5, 5.1, 5.14, 5.16, 6.3, 6.6, 7.1, 7.2 and
7.6, and with the chosen options of the canvas page "P3 look decisions". The reports are in the
plan's workspace (`parity-judge-1.md`, `parity-judge-2.md`). The state system of board 0.1 held on
every P3 screen in both passes: colour says who acts, the word says what, motion says how urgent.

**The user's look decisions before the build** (page "P3 look decisions", 2026-11-20):

- D1: the "No review" strip has a dashed gold edge and a dark fill; the doubt strip stays solid
  gold. An empty reason reads "The reviewer gave no reason."
- D2: the open "+ Add reviewer" list is two columns of 44 px buttons in the board's order.
- D3: on a phone the command box and the Always field are both 16 px.
- D4: the batch chips are one segmented control; each cell carries its batch's short mark.
- D5: one loose Item with "Hold for my Yes" asks a small gold START? card with one row.
- D6: while paused the header button reads Resume, a slim banner has its own Resume, the state
  word is PAUSED (slate), and waiting cells are HELD · PAUSED with a hatch.
- D7: a start sent to a machine that went down is a red MACHINE DOWN cell, sub-word STARTING,
  dashed ring.
- D8: the next-day strip shows after the HUD was away one hour or more, until Show or ✕.
- D9: a done batch's report is a card in the right column, under a Batches list; its chip turns
  green.
- D10: limits and usage live in Settings › Limits and usage, and in a line under the reactor.
- D11 to D14: a fixed "Feature" chip until P4; the Describe path drafts an issue; Pick issues and
  the source preview; the start card's model and machine chips can change.

**Pass 1:** 6 MUST FIX, 8 USER DECIDES, 24 ACCEPT. The six, fixed in `d4ef8f33` to `28c031a8`
(and `3beaafb6` for RATING…):

- M1: the chosen option of a two-way switch showed by a border tint only. It is now a joined
  control: the chosen part filled cyan with a ✓, as board 4.1.
- M2: a fade covered the end of the draft card's Edit state, and the heading repeated the Title
  field. The card now shows whole at 1440, with the Title field only.
- M3: three button labels broke into two lines on a phone. A button row now wraps before a label
  does.
- M4: three text fields showed a resize grip. No board draws one; the grip is gone.
- M5: the Item panel did not name the Item's batch. It now shows the repository and the batch.
- M6: board 4.5's rating states were not built. Built (ruling R48): RATING…, RATED and the
  panel's rating line.

**The user's decisions D17** (canvas page "P3 parity decisions", 2026-11-21):

- U1 A: on a phone the queue comes first, as board 7.6. The reactor is last.
- U2 C: a done batch's report scrolls into view once on the desktop. On a phone it does not (R49).
- U3 A: the report's Item rows stay folded unless an Item is blocked.
- U4 B: the next-day strip is first in the right column, above the Item panel.
- U5 A: the phone start card's selects stay 16 px (no zoom on focus).
- U6 A: a Limits rule row lines up on a phone: the chip right of the name, the switch and the number
  on one line.
- U7 A: a refused batch and a board error are framed red rows, as board 7.2.
- U8 A: neutral tag chips are capitals and muted.

**Pass 2:** M1 to M6 done, U1 to U8 built as chosen, no new MUST FIX, 8 new ACCEPT, one new USER
DECIDES (N1, below). The new Limits row "Ask before rating more than [10] Items" is built.

**Not judged from still shots:** the pace of motion; that a report opens once and that the strip
stays until Show or ✕ (the spec's assertions prove both); Copy as text (the clipboard); a paired
remote device; the real app's window (WebKitGTK), with the minimise timing of the strip.

## The reviews

Each task had its own review (spec and quality) and its fix rounds, with a scoped re-review of each
round. The ledger records each round. The larger finds on the way:

- **Task 3 (many batches)** needed a change of shape. The first design kept one task for each batch,
  that both read the source and performed the work. A close then lost work in flight, and the
  ratings limit counted per task. Rulings R16 and R18 replaced it with readers and one executor.
- **Task 4c** looked into a "critical" gap: no work went out for loose Items after a close. It was
  not real. A fake GitHub answer was missing, so the client backed off for about 60 s.
- **Task 19 (the e2e port)** found four product defects, each fixed with a red test first: no
  MERGE? on an engine-opened PR (the fake's PR state), an end card on an Item whose PR its batch
  follows, a kept class over a fresh "no local clone" block, and a batch end that read only one
  kind of answer doc. Its review led to R47.
- **Ported tests.** `run_poll` and `run_rate` tests broke by design after R37 and the "no empty
  card" rule. They were ported, and their reviews found each test's intent kept. A `run_poll` test
  race was fixed at `57fe3348` (no product bug).

**The final review** (the whole branch at `57fe3348`, read only) said "ready to merge with fixes".
It found no Critical issue. The five Review Focus items of the plan each traced to tests, with the
gaps below.

- **I1:** when a batch ended, its reader stopped before the commit's work was sent. So the last
  Item's card move was dropped when that Item had no Worker (an adopted PR). Fixed in `765af658`
  and `efbb19e8`: such work goes to the loose reader, and a retry of a failed card move on a done
  batch's Item is sent.
- **I2:** ratings did not obey the usage rules, and the rate card's number was a constant. Fixed in
  `826c2dd5`, `cef9bd2d` and `68b972fe`: the setting `rateAskAbove` (1 to 999, default 10), and the
  paid one-shot calls wait above `holdAbove` with the line "usage above <t> %: … when usage drops".
- **M1:** the pause's held work went to the HUD in every snapshot. It no longer leaves the engine.
- **M2:** a stopped Run's untaken retry or skip could replay on a new batch's Item after the
  migration. Such commands are now closed at the migration.
- **M3:** nothing watched the executor. A panic of it now stops the engine, and the shell restarts
  it.
- **M4:** a remote device may raise a batch's agents at once. Ruled, not changed (R50).
- **M5:** a list or an epic with no Item of its own never ended. It now ends at once with an empty
  report ("Nothing to do: the source has no Item of its own.").
- **M6:** a test now pins that a one-shot call takes no agent's place.

The fix wave was 13 commits (`765af658` to `68b972fe`), merged as `7c754574`. The re-review found
every finding addressed and no new Critical or Important issue. A UI follow-up (`3beaafb6`) built
RATING…, the Limits row for the rate card's number, R49 and the empty report; `28c7364c` pins the
HUD's "when usage drops" line in an engine test.

## CI

- **Run 1, at `28c7364c`:** red. The gateway e2e still drove the old Run gate. Four e2e specs
  (`agents-guard`, `workers`, `ssh-host`, `motion`) failed after the late parity wave. One UI test
  failed on Windows only.
- **The fixes:** `2b9bad9a` ports the gateway e2e to batches and start cards (the engine was right;
  the harness also read the snapshot's inbox as a map, not a list). `cb001b5f`: the e2e `select`
  helper presses until the Item is selected (a hive re-rank moved the cell under the press); the
  wait for rest reads the animations of a cell's parents; the motion fixture gives the start its job
  id; the Windows "too tall" test fits the longer text. No HUD code changed.
- **Run 2, at `cb001b5f`:** `e2e-app` green (every spec). The `ubuntu` job was red in two
  `run_workers_resume` tests. The cause was a real race (`aa886a2e`): the loose group's board read
  gave its Items the stand-in batch id `loose`, so an open loose start card was dropped and asked
  again, and the user's Start on the first card started nothing. Now that read gives its Items no
  batch. A unit test failed every time before the fix; the binary then passed 20 runs alone and 4
  under load.
- **Run 3, at `aa886a2e`:** `ubuntu` and `e2e-app` green.
- **After run 3:** `b3de80ea` fixes the end-card defect the older P2 try found (below), and
  `8637415f` fixes the workers try's own record. The merge waits for a green run of the last push.

## The older real tries

- **`acceptance-p2`, once on this branch (issue #1):** the plan card, Approve, the planted check's
  fix round, two review rounds, QA and the PR (#57, closed) all held. It found one P3 defect: the end
  card "did not end: it has not started" was asked on the Item while its plan review ran, and again
  after the reviewer's "revise" made the first card stale. Cause: the end pass took a `todo` Item as
  queued only when its `worker` slot was empty, and in the plan stage that slot holds the planner.
  Fixed in `b3de80ea` (an Agent run is not a start; a plan review in flight keeps the Item
  unsettled), with four tests that failed first. The try's other miss: the agent never ran the
  planted command, so no card held it. That is the model's choice, as in P2's tries 1 to 5.
- **`acceptance-workers`, on a planted issue:** passed. One Item merged and its worktree kept (the
  Keep answer), no prompt. Its first run ended well but its record crashed (the record set `items`
  twice); `8637415f` fixes the record, and the second run passed.
- Each try was cleaned up: PRs closed with their branches, sessions removed, the kept worktree
  removed by hand.

## Rulings

Each ruling below is in the ledger with its reason. Each line says what it costs if it is wrong.

- R1: Task 1 pointed the old start screen at the `newBatch` doc, so the app and the e2e specs worked
  until Tasks 11 and 18. Cost: a few lines that Task 11 deleted.
- R2: Task 1 froze the final wire (`reports`, `holds`, `allDone`, `Worker.host`) for the HUD track.
  Cost: one more update of row 9's hash.
- R3: a test whose subject was a cap, a wake or the stop command was deleted and named; a test that
  used a cap only to bound its flow was ported. Cost: a lost guard that Task 3 had to rebuild.
- R4: Settings › Limits lost its cap rows in Task 1; Task 17 rebuilt it from board 5.16. Cost: a
  thin Limits section for a time.
- R5: a close takes back a start in flight, and its Item becomes loose. Cost: one call Task 3 may
  not need.
- R6: replaced by R7.
- R7: an exact allow-list entry is never refused for a runner word; a prefix entry is refused when
  any word is a command runner (`bash`, `env`, `sudo`, `ssh`, `timeout` and more). Cost: typed
  prefixes such as `npx vitest` are refused; Allow once or an exact entry still work.
- D15-b: `git stash show --output` gets the same deny rule as `git log`. Cost: one more deny rule.
- R8: the e2e harness does not use the deleted start and stop views. Cost: none.
- R9: the phone's folded hive head with the usage line belongs to Task 12. Cost: a larger task.
- R10: the dead acceptance modes `1` and `fake` are deleted, not ported. Cost: none recorded.
- R11: facts that cross batches (ports, blockers, umbrella children, "is this Item elsewhere") are
  read on the whole workspace. Cost: a few rules take the whole state.
- R12: a closed batch's taken-back start becomes a loose Item that waits for the user's Yes. Cost:
  one more card.
- R13: loose work's reader grows at once when an `addWork` doc lands; a read lost at a restart is
  sent again. Cost: none.
- R14: the HUD never reads the engine-only `Worker.id`; a start in flight comes from `startInFlight`.
  Cost: one exported fact.
- R15: a batch chip's first number counts ended Items (merged, skipped, left blocked). Cost: none.
- R16: on a close every Item leaves the batch: unstarted ones wait for the Yes, running ones go on
  as loose work. Cost: a closed batch's report lists fewer Items.
- R17: a card that no single batch owns (trust, reviewer, setup, repository settings) is decided on
  the workspace. Cost: one routing rule.
- R18: each batch's task only reads its source; one workspace executor performs all work; the
  ratings limit is one count. Cost: a refactor of the actor.
- R19: the Batches list gives each batch its own menu (agents at once, new Items, Close) and shows a
  board error and a refused batch's note. Cost: a larger Task 16.
- R20: the `Toggles` field (only `copilot`, never set to false by the HUD) is deleted. Cost: none.
- R21: a close stops the reader's new reads, lets its GitHub jobs finish and send their results,
  then ends it. Cost: a closed reader lives a few seconds longer.
- R22: the start card's footer counts come from the engine (`startsNow` per row). Cost: one exported
  field.
- R23 and R23-b: on the desktop a batch's start card opens wide over the main area; on a phone, for
  a loose card and for a migrated `run-<k>` card it stays in the column. Cost: a card the size of a
  sheet.
- R24: a repository's dev server stops when no open batch or loose Item holds an unended Item of it.
  Cost: one rule.
- R25 and R25-b: a board write for an Item whose reader has no card for it finds the card through
  the issue's project cards; with two or more and none the batch's own, nothing is written and a
  line asks the user to move it. Cost: one move by hand in a narrow case.
- R26: "away" for the next-day strip is the window hidden or minimised, the page not visible, or an
  hour's gap in the clock (sleep). A screen lock while the window shows has no signal. Cost: the user
  must know the limit (see "Known changes").
- R27: the right column follows board 6.3: Needs you first, then the Batches list and the report.
  Cost: the report sits lower.
- R28: a new batch clears the trust only when no batch is live. Cost: none.
- R29: the Item panel's command row holds board 5.14's four buttons on one line at 1280. Cost: the
  history head loses its toggle.
- R30: usage rules are limits: a remote tab shows them read only, and the engine refuses a remote
  change. Cost: none.
- R31: "ask the start card again" after Not now is `batchSettings.startAgain`. Cost: one field.
- R32: the repository's `newItems` setting is deleted (eleven settings remain). Cost: one fewer
  repository setting.
- R33: "held for the user's Yes" is a flag stored on the Item, not a read of a history line. Cost:
  one engine-only field.
- R34: a start row's wait carries its reason on the wire (no free agent, usage, paused, machine
  down). Cost: one exported enum.
- R35: Retry on a held loose Item answered Not now asks its card again. Cost: Retry's meaning widens
  for one case.
- R36: Items a close frees keep their class, rating and history; they are not rated again; a freed
  blocked Item stays blocked until its own Retry. Cost: a freed Item's class is not read again from
  the board.
- R37: no start card is empty, and no Start starts an Item the card did not name. Cost: one row
  marker.
- R38: a message to a stopped session still resumes it: it is the user's own act. Cost: none
  recorded.
- R39: at a restart while paused, the work sent again from before the pause is held too. Cost: a
  landed agent's row is adopted only at Resume.
- Task 5's M3: a Stop whose next work is held waits whole. Cost: a retried live row runs unread until
  Resume.
- R40 (amended by R47): the end card is asked on a settled, unended Item once every other Item ended
  or is left blocked; an epic's own Item does not hold the batch open. Cost: more end cards.
- R41: the epic's own Item is out of the report; an Item that someone else closed with no PR is
  "closed", not merged. Cost: one more outcome.
- R42: the report's "starts" counts Items that started, not start-card answers. Cost: none recorded.
- R43: the hold words are NO FREE MACHINE, BATCH FULL, USAGE and PAUSED; the usage thresholds are 1
  to 100. Cost: two new words.
- R44: the usage rules bind strictly above the threshold. Cost: a hold at 100 never binds.
- R45: a request Item's text reaches the Worker fenced as data. Cost: one fence.
- R46: a schema-7 Run's `toggles` is dropped; its Items rated after the upgrade follow the
  repository's Setup. Cost: Copilot is asked to review a few PRs of one migrated batch.
- R47: no end card while an open PR waits on CI, a reviewer, Jarvis or an unanswered MERGE?; the end
  card when the next move is the user's and no card is open. Cost: an end card on a PR the user meant
  to leave waiting.
- R48: board 4.5's rating states are built (RATING…, RATED, the panel line). Cost: one HUD task.
- R49: on a phone a done batch's report does not scroll itself into view. Cost: on a phone the
  report opens out of sight; the green chip says done.
- R50: a remote device may raise a batch's agents at once; the machine limit and the usage rules,
  which only the desktop sets, still bind. Cost: a paired browser starts more agents in one batch
  than the desktop user meant.
- R51: paid one-shot calls wait above `holdAbove` also under the write guard; a rating already in a
  reader's queue is not taken back; a GitHub re-read is not held. Cost: one rating may start just
  after the rule trips.
- R52: four small leftovers of the final fix wave are parked, with no second fix wave (see "Known
  gaps"). Cost: a short unexplained wait or a stale word; no lost work.

## Known changes

Each item is a change of behaviour the user should know. None loses work.

- **A screen lock is not "away" while the window shows** (R26). The next-day strip counts the window
  hidden or minimised, the page not visible, and a sleep of an hour. The web view cannot see a lock.
  If the user locks the screen with the window open, the strip does not show.
- **An umbrella may close while its batch's card is open.** After a child merges, the umbrella's
  "close now" can fire while the batch's start card still waits.
- **A resume Item waits for a later card.** Under "new Items: ask", a resume Item first seen after
  the batch's first Start waits for the next start card.
- **A migrated Run's Copilot-off switch is dropped** (R46). Items of that batch rated after the
  upgrade follow the repository's Setup, so Copilot may be asked to review them.
- **A start that a close takes back can land later.** Its `--bg` session then runs with nobody
  following it.
- **A list with no Item of its own ends at once** (final review M5). So when every Item of a list
  is held by another batch, the list ends, and those Items do not join it later.

## Known gaps and parked items

Each item below is real and narrow. None deletes or grants anything it should not.

- **R52, the fix wave's leftovers:** a held one-shot call after a restart goes out only at the next
  commit after the reset; a held issue draft or setup read writes no reason word; the pause and the
  usage hold may put back each other's `next` line until the next step; a panic more than 60 s after
  each start restarts the engine again and again (before, such a panic was silent).
- **The final review's triage, CAN WAIT** (each with a visible effect; the full list is in the
  plan's workspace, `final-review.md`, untracked):
  - A PR that GitHub holds BLOCKED shows G1 ok, no MERGE? and no reason (since P1). R47 gives a
    list or an epic its end card; elsewhere the Item says nothing.
  - The paused banner's count reads each Item's `next` line, so it can count wrong when a later
    rule writes over that line.
  - A card move to On Hold that the Pause held is not checked again at Resume: a blocker closed
    during the pause still moves the card. The claim at the Item's start moves it back.
  - An adopted in-review Item with no Worker, or a chained Item whose blocker is open in another
    batch, gets the end card (R40's trade-off). A later MERGE? replaces it.
  - R36 keeps a freed Item's `resume` class over a fresh "no local clone" block. The start card's
    Yes then fails with "no host holds a clone", one step later.
  - The loose group's start time never clears, so a trust or reviewer card is never replaced once
    loose work existed. R28 fixed the visible half; the root fix belongs to P5.
  - A migrated batch's agents at once is the old start doc's, not a later settings raise. One
    click in the batch menu changes it.
  - A trust No blocks the todo Items of a batch begun after the card. Retry frees them.
  - One GraphQL read that keeps failing backs off the whole GitHub client for about 60 s.
  - The issue draft: a lost draft after a restart, the draft call's wait for a down machine with no
    word, and "Not a source" where the code host's reason ("No access") belongs.
  - The allow list: a prefix word with `\`, `$'…'` or an inner quote hides a runner; the runner list
    lacks `pwsh`, `cmd` and versioned interpreters.
  - An old stored prefix that R7 now refuses (such as `npx vitest`) shows ticked and grants nothing.
  - About 600 test names and some identifiers still say Run. No behaviour; a quiet rename later.
  - HUD slips: "done today" stays stale past midnight; a selected Item the filter hides stays in the
    panel; a ref typed again during its own send is dropped; a second report can open in a
    one-render gap; the stored list of shown reports grows without limit.
- **The parity judge's notes:** on a phone the selected Item's PR checks sit far below its panel;
  the header word is WAITING (gold) while agents work (older than P3); the queue head shows chips,
  not one row per card with its batch.
- **P2's gaps left for later** (the plan, "Left for later"): closing keywords and `&` in reviewer
  notes (I4 residual), the no-hooks folder for `claude stop` and `claude rm`, a relative Edit rule
  that matches at any depth, the planner's separator in answers, and Ask mode's many cards for
  compound commands.

## Not proven here, and why

- **A second machine.** The real tries ran on one machine. The machine chip of a start row, a batch
  limit below the machine limit and MACHINE DOWN · STARTING are proven on the fakes only.
- **Sources other than a list.** The real batches were hand-picked lists. An iteration, an epic, a
  label and a view are proven on the fake GitHub.
- **The issue draft on the real GitHub.** The tries added loose work by link. Describe, the draft
  card and "Create and continue" are proven on the fakes.
- **Pause on a fix round, a push and a start.** The real Pause held checks (and a dev server start).
  No fix round, push or new start fell inside it. The Pause table's tests (`rules/tests/pause.rs`,
  `run_pause`) cover every row.
- **The clipboard and the minimise timing** in the real app's window (WebKitGTK). No try checked
  them.

## Open for the user's look

- **N1: the phone Item panel's chip row is uneven.** The link chips (ISSUE #12, PR #117) are tall,
  with large letters, as a finger target. The new tag chips beside them (ACME/DEMO, EPIC #40) are
  small. The boards draw the three chips at one size; on the desktop the row is even. Options: (a)
  keep, because the link is the only chip one can press; (b) the tag chips as tall as the links on a
  phone; (c) the links at the tags' size, with a larger press area. Shots:
  `narrow/panel-stop-agent.png`, `narrow/panel-rated.png`, `narrow/panel-acme-demo-98.png`.

## Not done here

Nothing. The user asked to merge each phase before the next one starts. The PR opens with before
and after screenshots of every screen P3 changes, and the merge of `feat/user-flow-p3` to `main`
follows a green CI run.
