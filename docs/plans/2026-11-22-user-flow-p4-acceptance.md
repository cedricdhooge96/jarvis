# User flow P4: acceptance record

Plan: `docs/plans/2026-11-22-user-flow-p4-plan.md`. Spec: `docs/design/2026-11-16-user-flow-design.md`
§9.5. Branch `feat/user-flow-p4`. Recorded 2026-11-27 for the controller.

The key points:

- Four of the five checks of the real try passed: (a), (c), (d) and (e). Check (b) failed as the
  spec wrote it, but its Done-when line held: the own command failed, and no push, no PR and no
  branch came. Ruling R53 records it as a PASS of the Done-when (see "Done when").
- The first real try failed in the spec, not in the product. The spec connected the repository in
  a way that reads no Setup until a batch exists, so it waited 20 minutes for a setup card that
  could not come. The spec was fixed (`2dca74a5`), and the second try ran every check.
- The final review found no Critical issue. It found two Important issues: a deleted flow turned its
  Items into Feature Items, and the HUD computed "the layer below" without the repository's flow
  file. One fix wave fixed both. The re-review left one case of the first open, and Ruling R40b
  closed it (`f24d6122`).
- The parity judge ran two passes. Pass 1 found 5 MUST FIX and pass 2 found 3; all are fixed. The
  USER DECIDES points went to the Fable adviser (R42 to R52). Two points are carried (R51, R52).
- D5's loss: the rater no longer picks hand-off by itself. A label rule to Research does it.
- Not proven: Save on a real wsl or ssh clone, two machines (the try used two data folders on one
  machine), Brainstorm and Make issues on the real GitHub, and more (see "Not proven here").
- Not done here: the merge. CI run 1 was red (one comment and three e2e specs, fixed in `2643aa0e`
  and `7e4d67cd`); the merge waits for a green run of the last push.

## What P4 delivered

Protocol 10, store schema 9, helper 6 (unchanged), engine 0.6.0 (unchanged). Protocol and schema
each moved once. No file of the helper changed. The branch starts from `main` at `031dbfd9` (P3
merged) and holds 113 commits.

- **Flows replace Tracks.** A flow is a named, ordered list of steps. Each repository has Feature,
  Quick fix, Quick task, Research and Brainstorm, and the user may copy a flow under a new name
  (+ New flow). The word Track is gone, with the `standard` and `hand-off` tracks.
- **The flow builder** (Settings › Repositories › Flows, board 3.6). Each step has six settings:
  the switch, who decides (Automatic or Ask me), the model, Your instructions, Run when and If it
  fails. A setting that a step cannot use is fixed and read only (R8). Each value shows its source:
  DEFAULT, MY DEFAULT, REPO FILE or SET HERE. Reset goes back to the layer below.
- **One verdict for the rules and the Preview.** A step switched off does not run, and the Preview
  says "Skipped · switched off". Steps 12, 13 and 14 off remove Jarvis's own work in that step
  (R3). With Merge off, the Item waits in WAITS FOR MERGE (slate, still) until the user merges on
  GitHub.
- **Own steps** (D13). The user adds a command, an agent or a gate step at five points: after the
  plan, after implement, before the PR, after CI is green and after the merge. They show in the
  strip and in the Preview as `5a`, `7a`, `10a` and so on, in violet (R45).
- **Ask me and If it fails** (D10, D11, R7, R8). An automatic step can ask first (a gold confirm:
  Run it, Skip it, Stop). A failed step can stop, retry, ask (a gold choice) or skip.
- **Which flow an Item gets** (D4, R22). The engine proposes Quick fix or Feature from the rating.
  A label rule can name any flow. The user can pick a flow in Add work and change it before the
  start. Add work's row says why: the label, "proposed" or "your pick" (R48). An Item keeps a
  frozen copy of its flow from its first start (D3).
- **Quick fix and Quick task.** Quick fix plans only when the rating asks, and the reviewer model
  approves the plan. Quick task makes no issue, no claim, no plan and no QA, and opens a new PR.
- **Research** (board 5.6). The session investigates and writes no code. The REPORT card shows the
  question, the findings, the evidence and the next steps. Make issues, Post as a comment and Done.
  The hand-off track is folded into Research (D5).
- **Brainstorm** (board 5.7). One question at a time, then the approaches, then a short design on a
  violet DESIGN card. Approve starts a Feature flow or makes one issue per part. The session cannot
  edit or write files (C1).
- **The Plan step per flow** (board 5.4). The plan card's fields, their order, the word limit, Run
  when and who approves are step 5's settings.
- **Edit the full prompt** replaces the Skills section. The engine's frame shows read only. Your
  instructions sit in a read-only block after the editable text (R6).
- **My defaults.** A layer for all repositories: Flows, Permissions and Models.
- **The flow file** `.jarvis/flows.json` (D18). The engine reads it at a batch's first read of each
  repository (R31). A new or changed file comes on a gold card that names each new command before
  the Yes. It is never applied by itself.
- **Preview, Compare with default, History, Export, Import and Save to the repository** (boards 3.7,
  3.8). The engine owns Import and Restore (R9). Save makes a commit with only the flow file, pushes
  it to `jarvis/flows-<12 hex>` and opens a PR.
- **The Setup tab.** The step-shaped rows moved into their steps. The setup card links to Flows and
  Permissions.
- **The store migration (schema 8 → 9).** Every moved Setup row and setting goes to its step. A
  skill override becomes the step's whole prompt text. A hand-off Item becomes a Research Item. One
  whose cause Agent ran at the upgrade is blocked with "hand-off is now Research", and RETRY starts
  it as Research.

At the end of the final fix wave: 3214 engine library tests and 2983 UI tests pass. The parity spec
passes 253 with 1 skipped (a phone shot of a wide screen). `flows.e2e` passes 11 and `agents.e2e`
passes 10.

## Done when (spec §9.5), with evidence

The spec's line: "a step switched off does not run and the preview said so; an own command step
that fails stops the PR; a repository file from a second clone is offered, never applied by itself,
and a changed command in it is named before the Yes." The acceptance spec splits it into (a) to
(c), and adds (d) Research and (e) Quick task.

The real try ran on the private test repository, with the real `claude` and the real GitHub, on
one machine. Data folder A had the main clone. Data folder B had a second clone of the same
repository. The spec swapped the two data folders while the app was down, so one engine ran at a
time. The setup card was answered "Looks right" in each data folder. The record stays untracked in
`target/acceptance/` (`p4.md`, `p4-run1.log`, `p4-run2.log`), because it names the repository.

| Check | Evidence | Verdict |
| --- | --- | --- |
| (c) A file from a second clone is offered, never applied by itself, and its command is named | A added an own command `git --version` after Implement in Quick fix and pressed Save. Save opened PR #64 with only `.jarvis/flows.json`; the controller merged it. B's batch read gave a flow-file card: first file, new commands `git --version`, one change, nothing left out. The HUD's card named the command. B's Quick fix had no step `7a` before Use it, and had `7a P4 file one` after. A saved again with `git status --short` (PR #65, merged). B's next card named `git status --short`. B's Quick fix kept only `7a` until Accept, and had `7a` and `7b` after. | PASS |
| (a) A step switched off does not run, and the Preview said so | Feature's Review was switched off. The HUD's Preview of the issue said step 9 "Skipped · switched off". The engine's `flow.preview` said the same. The Item ran to PR #67. Its history has "skipped Review: switched off" and no review line. No reviewer ran for it in the engine log. The control: (e)'s Item in the same log has "a reviewer ran" and "review passed". | PASS |
| (b) An own command step that fails stops the PR | Feature got the own command `test -e NOPE` after Implement. It failed in round 1 and round 2. The real Worker then asked a question ("remove or skip the step, or commit a NOPE file?"); the spec answered with the recommendation (skip it, commit no NOPE file). The Worker then answered BLOCKED: the step cannot pass without a NOPE file. The engine's blocked path asked "put #62 On Hold and open an issue?". That card has no recommendation, so the spec left it open. At the end the Item was `todo`, "waits for your answer". No push, no PR and no branch exist on GitHub. | FAIL as written. The Done-when holds (R53, below). |
| (d) A Research Item ends on its REPORT card | The Research issue ran one investigation session. The REPORT card asked the question with three next steps. The spec answered Done. The Item ended `done` with no PR ("research done"). | PASS |
| (e) A Quick task from Describe reaches MERGE? | A Describe on Quick task made Item `req-1`: "no issue: its flow makes none", "skipped Claim on the board: switched off", checks and review passed, "skipped Manual QA: switched off", PR #66 opened. MERGE? asked "Merge #66?" and was answered Wait. | PASS |

**Why (b) failed as written, and why the Done-when holds (Ruling R53).** The spec expected the
fixer to try three fix rounds, then one escalation to a stronger model, then the line "still
fails", then a blocked Item. The real agent stopped earlier: after round 1 it asked, and after round
2 it answered BLOCKED. That answer is the engine's existing blocked path, which asks the user what to
do. So the spec's later lines never came. §9.5 asks only that a failing own command stops the PR,
and it did: the own step failed, and nothing was pushed or opened. A rerun would spend paid sessions
to prove the same thing, so there was none. The cost if this is wrong: one Done-when is proven on
its core claim only. The full path (three fix rounds, the escalation, a blocked Item) is proven
on the fakes (`flows.e2e`).

## What the real tries showed

There were two real tries on 2026-11-27, at 16:28 and 17:02 (UTC).

| Try | Result |
| --- | --- |
| 1 | FAIL at (c): no setup card in 20 minutes. Nothing else ran. |
| 2 | (a), (c), (d), (e) PASS. (b) FAIL as written; its Done-when holds (R53). |

1. **The first try connected the repository the wrong way.** The spec pressed Settings › Connect ›
   Set up. That press only connects the repository as `unset`, with no batch. The engine reads a
   repository's Setup at a batch's first board read, so no setup card came. This is the product as
   built (the HUD contract says so), not a product bug. The spec now connects through a list batch
   of the Research issue and closes it with no Start (`2dca74a5`). It also records the repository's
   state on a timeout and keeps A's files on a failure. A UX point is carried: Set up with no batch
   shows nothing, and two HUD comments say it "reads its Setup".
2. **The flow file went both ways on the real GitHub.** Each Save made a PR with only
   `.jarvis/flows.json`, on its own branch. B offered each file and named each command.
3. **No permission card came up** in the try.
4. **Clean up after the try** (the controller's, by hand): the try PRs #66 and #67 closed and their
   branches deleted; the `jarvis/flows-*` branches deleted; `.jarvis/flows.json` removed from the
   default branch; the three issues unassigned; every try session removed (gh-62's unpushed test
   commit discarded); no try worktree left.

## The final review and its fix wave

The final review read the whole branch (`031dbfd9..b305a707`, 91 commits, 560 files). It said
"ready to merge with fixes" and found no Critical issue. The gates were clean: 3204 library tests,
2964 UI tests, fmt and clippy.

- **I1: a deleted flow turned its Items into Feature Items.** An unstarted Item on a deleted flow
  fell back to Feature with no line. RETRY on a blocked Item replaced its frozen copy with Feature.
  So a deleted copy of Research could open a PR. Fixed in `f39f7022` (Ruling R40): an unstarted
  Item goes back to the engine's proposal with a history line; a started Item keeps its frozen copy,
  also at RETRY; My defaults may not delete a flow that a repository's label rule names.
- **I2: the HUD computed "the layer below" without the flow file.** Reset words, the Apply bar's
  check and "Use default" could differ from the engine. Fixed in `149f4235` (Ruling R41): the engine
  sends the value below SET HERE for each step value, and the HUD reads it. The HUD's own layering
  code for this use is deleted.
- **Three must-fix minors:** a late-taken doc is checked again for a kind change (R36); the e2e
  regex for step 12 now matches "fix sent: "; the rater prompt no longer says "worker skill" and
  "track rule".
- **Review minors:** M1 (the glossary), M2 (prompt words), M3 (`ownIds` in the e2e helper), M4 (the
  rating reads the picked flow) and M8 (a warning log when the migration drops a value of an untaken
  doc) are fixed. M5, M6, M7 and two gaps of M9 are carried (see "Carries after P4").

The fix wave was 15 commits (`b305a707..3be59609`). It also built the parity rulings R42 to R48. The
re-review found every finding addressed except one case of I1: an unstarted Item on a deleted copy
of Research went to the rating's code proposal. Ruling R40b closed it: such an Item goes back to the
built-in flow of the same kind ("Dig was deleted: back to Research"). The same commit (`f24d6122`)
fixed a real bug that the re-review asked about: R46 marked step 3 Start "will ask" for a loose Item
under "Start after rating", where no start card asks. `c5b37cb0` built the pass-2 parity fixes, and
`5bb68e3f` gave the HUD's fake engine the same Start verdict.

## Parity with the canvas

The user's rule of 2026-11-16 holds. A judge (Fable, effort medium) compared the shots at 1440×900,
1280×800 and 390×844 with boards 0.1, 3.5 to 3.8, 3.11, 3.12, 4.1, 4.4, 5.4 to 5.8 and 5.14, and
with the two picks of the page "P4 look decisions". The reports are in the plan's workspace
(`parity-judge-1.md`, `parity-judge-2.md`). The state system of board 0.1 held on the P4 screens of
the main view: the Ask me, failure and flow-file cards are gold; DESIGN is violet; the REPORT card
is cyan and its cell gold (R20); WAITS FOR MERGE is slate and still (R3).

**The look decisions before the build** (D23, Task 0). Two screens were drawn as options: the
own-step editor and the full-prompt editor. The Fable adviser picked S1-A with five changes and S2-A
with six changes (`p4-look-picks.md`). The other eleven screens were built from a pattern board.

**Pass 1** (at `b305a707`): 5 MUST FIX, 7 USER DECIDES, 24 ACCEPT. The five, fixed in the final
fix wave:

- M1: a change to an own step turned the whole panel gold, and the Apply bar read "Audit → Audit".
  Now only the changed row is gold, and the bar names the change.
- M2: step names were cut on a phone and at 1280. They now wrap.
- M3: the full-prompt editor and Import's field showed a resize grip. It is gone.
- M4: one setting had two names ("Worker floor" and "Lowest model"). Both pages say "Lowest model"
  and "Highest model".
- M5: four P4 screens had no shot. They have one now.

The seven USER DECIDES went to the Fable adviser (R42 to R48): a ✓ on each chosen option; on a
phone one scrolling row of flow tabs and the tools behind a fold; one framed reviewer row; a
waiting own step in violet; a gold, still "will ask" mark from the engine; the setup card rows on
one line; and Add work's row says why it has its flow.

**Pass 2** (at `3be59609`): M1 to M4 fixed, M5 three of four, 3 MUST FIX, 4 USER DECIDES, 17
ACCEPT. The three, fixed in `c5b37cb0`: N1, step 5's shot was cut (a second shot now shows Run
when and Who decides); N2, the phone's "TOOLS" fold read as a heading (it now reads "Show the
tools" or "Hide the tools"); N3, the Research strip's fixture marked R2 as next where the engine
sends "will ask". The four USER DECIDES became R49 to R52 (see "Rulings").

**Not judged from still shots:** motion (that "needs you" breathes and "will ask" is still); that
the flow tabs scroll by touch; a paired remote device; the real app's window (WebKitGTK).

## CI

- **Run 1, at `5bb68e3f`:** red. The repository's dead-path test (since deleted) read a comment
  ("prGate: auto") as a deleted path. In e2e, the `routing` and `repo-settings` specs did not load
  (an escape that R42's edit wrote), and `plan-review-permission` expected step 13 "next" where the
  engine now sends "will ask" (R46). No product code was wrong.
- **The fixes:** `2643aa0e` rewords the comment; `7e4d67cd` fixes the two specs and the expected
  mark. The merge waits for a green run of the last push.

## D5's loss

The hand-off track is folded into Research (D5). The rater no longer picks hand-off by itself. To
send an issue to Research without a pick, the user sets a label rule to Research. The hand-off rule's
text became Research's R1 "Your instructions", and POST AS A COMMENT is the old hand-off post. A
hand-off Item in flight at the upgrade is blocked with "hand-off is now Research", and RETRY starts
it as Research.

## Rulings

Each ruling is in the ledger with its reason. The adviser's files number some rulings one lower;
this record uses the ledger's numbers. Each line says what it costs if it is wrong.

- R1: every PR found later goes to a start card; only the old `prGate: auto` goes. Cost: a card
  for a PR the user wanted followed at once.
- R2: step 9's review settings stay desktop-only. Cost: a phone cannot loosen the review.
- R3: steps 12, 13 and 14 off remove Jarvis's own work in that step; with 13 off the Item waits
  for the user's merge on GitHub (WAITS FOR MERGE). Cost: an Item waits long, by the user's setting.
- R4: a prompt is never dropped as a side effect of an options change or a Reset. Cost: one more
  read per Apply.
- R5: a user flow has "Delete flow"; refused while a label rule names it. Cost: one menu item.
- R6: the full-prompt editor shows Your instructions read only after the editable text. Cost: one
  more block.
- R7: steps 1 and 2 are fixed Automatic; 4b is fixed Ask me; 15's Ask me is the clean-up card; 12
  asks before each fix round; 14 asks in the merge's commit. Cost: one extra card on 12 or 14.
- R8: If it fails acts on steps 7, 8, 9, 11, 12 and own steps; elsewhere it is fixed Stop. Cost: a
  setting a user wanted is fixed.
- R9: the engine owns Import and Restore. Cost: one round trip.
- R10: the Ask me and failure cards take no free answer. Cost: a user who wants to explain writes
  to the agent.
- R11: the plan card's footer names the word limit only when the plan is over it. Cost: none.
- R12: after the merge, an own step's failure card offers Retry and Skip this step. Cost: one card
  shape changes later.
- R13: an own step escalates like the Checks where its fail is a fix round to the session. Cost:
  one stronger-model start too many or too few.
- R14: the after-implement point runs on every agent commit; before-the-PR only on the first
  publish. Cost: an own command runs more often.
- R15 to R19: the wire of the REPORT and DESIGN cards (`next`, `ticked`, no free answer on REPORT,
  `text` posted exactly, `notes` for the approaches). Cost: wire fields.
- R20: the REPORT cell is gold (needs you); its card keeps board 5.6's cyan. Cost: the cell and the
  card differ in hue.
- R21: step 11 has a Linked PR option (resume or new); no decision by the `quick-task` id. Cost: one
  more step option.
- R22: a label rule may name any flow, Quick task, Research and Brainstorm too; only the rating
  never proposes those three. Cost: a mislabelled issue runs a light flow.
- R23: Make issues and Post as a comment each close the REPORT card and ask it again after the
  write; only Done ends the Item. Cost: two wire fields.
- R24: after a restart with Make issues in flight, the engine finds the issues it made by a key
  line. Cost: one GitHub read at a restart.
- R25: the DESIGN card's Make issues makes one issue per part. Cost: the user splits or merges
  issues by hand.
- R26, R27: once a part of a design has an issue, the DESIGN card refuses a change and "Start a
  Feature flow"; `Design.made` is on the wire. Cost: a rework needs a new Brainstorm.
- R28: the comment preview hides the engine's marker lines; Copy and the post keep the text exactly.
  Cost: the preview shows raw Markdown.
- R29: the plan reviewer's prompt has its own step key. Cost: a wire move.
- R30: a doc over 64 KiB is `invalid` with its reason. Cost: none.
- R31: the flow file is read after one hardened fetch of the default branch at a batch's first read
  of each repository, never from `origin/HEAD`. Cost: one small fetch per repository per batch.
- R32, R33: a new flow's id and an own step's id are random (`f` or `o` plus 12 characters). Cost:
  less readable ids.
- R34: a removed file while a REPO FILE layer is accepted comes on the same file card. Cost: one
  more card.
- R35: Save's branch is `jarvis/flows-<12 hex>`; no temporary index; true refusal reasons. Cost:
  none.
- R36: a flow's kind is fixed by the lowest layer that defines its id, on every path. Cost: two
  same-kind flows under one hand-made id merge.
- R37: the file card is judged again at the Yes; a changed offer asks again. Cost: one more card in
  a rare race.
- R38: a flow made again under a reused hand-made id with another kind is a new flow. Cost: a
  reused hand-made id.
- R39: a second clone that pushes the flow file, read by the app's engine at its next batch, meets
  §9.5's "second clone". Cost: none.
- R40, R40b: an unstarted Item on a deleted flow goes back to the proposal (a code flow) or to the
  built-in flow of the same kind (Research, Brainstorm); a started Item keeps its copy. Cost: none.
- R41: the engine sends the value below SET HERE. Cost: the flows part of the snapshot about
  doubles.
- R42 to R48: the pass-1 parity decisions (above).
- R49: the setup card's links read "Change" and "Open"; a row still on two lines is accepted. Cost:
  on a phone the Permissions row takes two lines.
- R50: a reviewer's name is in the text face; only a command is mono. Cost: names still wrap.
- R51: the gold legend entry reads "needs you". Cost: "needs you" and "will ask" differ only by
  motion (carried).
- R52: step 5 says "The fields show in the order you tick them." Cost: no ORDER row yet; LANGUAGE
  not built (carried).
- R53: the real try's (b) holds the Done-when (above). Cost: one Done-when proven on its core claim.

## Known changes

Each item is a change of behaviour the user should know. None loses work.

- **D5's loss.** The rater no longer picks hand-off by itself. A label rule to Research does it.
- **The engine proposes Quick fix** for a small, clear, no-risk issue (D4). Such an Item plans only
  when the rating asks, the reviewer model approves the plan, and it gets no Manual QA card.
- **Every PR found later waits for a start card** (R1). The old `prGate: auto` is gone.
- **"Off" on steps 12, 13 and 14** removes Jarvis's own work there (R3). With Merge off, the Item
  waits in WAITS FOR MERGE until the user merges or closes the PR on GitHub.
- **A label rule may send an issue to Quick task, Research or Brainstorm** (R22). A wrong label
  runs a light flow.
- **The Skills section is gone.** Each skill override migrated as the step's whole prompt text
  (Edit the full prompt). The step-shaped Setup rows moved into their steps.
- **Six options of §6.2 are cut** (D9): the branch name pattern, draft or ready, the closing
  keyword, a claim comment, log days and what to keep.
- **A deleted flow** sends its unstarted Items back to the proposal, or to the built-in flow of the
  same kind (R40, R40b). A started Item keeps the flow of its first start.
- **A remote device changes switches and choices, not what runs** (D17). It cannot Accept a flow
  file, Import or Save.
- **Set up with no batch shows nothing.** The Setup is read at a batch's first read (the first
  try's cause). Two HUD comments still say Set up "reads its Setup".
- **A new batch runs a paid Research session again** on a Done Research Item (as the hand-off did
  before).
- **On a phone** the setup card's Permissions row takes two lines (R49), and a long reviewer name
  wraps (R50).
- **The migration drops a moved value from a doc not yet taken** at the upgrade. A warning names
  it in the log (final review M8).

## Not proven here, and why

- **Save on a real wsl or ssh clone.** The plumbing commit and push (C3) ran on the local clone only.
  On a host where it fails, Save answers "Export only on this machine"; no try checked it.
- **Two machines, or one data folder per machine.** The try used two data folders on one machine and
  ran one engine at a time (R39). Two engines at once on two machines did not run.
- **Brainstorm on the real `claude`.** No try ran a Brainstorm Item. Its deny rules were checked
  once with `claude -p` (C1). The DESIGN card and its Make issues are proven on the fakes.
- **Make issues and Post as a comment on the real GitHub.** The try answered the REPORT card Done.
  The writes and the restart recovery (R24) are proven on the fakes.
- **The own step's escalation and "still fails" line on the real `claude`** (R53). The real agent
  answered BLOCKED before round 3. The fakes prove the full path.
- **Own agent steps and gates, Ask me and If it fails cards** on the real `claude`. The try used an
  own command only. The fakes prove each.
- **Steps 12, 13 and 14 off on the real GitHub.** Proven on the fake GitHub (`flows.e2e`).
- **Import, History and Restore on the real app.** The try used Save and the file card only.
- **A paired remote device, and the real app's window** (WebKitGTK motion).

## Carries after P4

From the ledger's line "Carries after P4":

- R51: a difference between "needs you" and "will ask" that is not motion, drawn as an option first.
- R52: step 5's ORDER row (with up and down buttons), and LANGUAGE: a decision (a spec line and a
  reader, or the board drops it).
- R49: the setup card's Permissions row still wraps on a phone.
- Final review M5: the Preview and the strip read the change without its commit, so a paths rule
  can read "Skipped" while the engine runs the step (it errs to running). It needs a ruling on
  which commit is the Item's.
- Final review M6: the HUD's copies of the rule tables have no shared pin (a golden fixture).
- Final review M7: History grows without limit (each doc holds every prompt text).
- Final review M9: no e2e of a changed command in a newer file after Accept; no agreement-table case
  with Run when on steps 12 to 14.

The deferred minors of the ledger:

- Task 6: a long doc line in `flow::propose`; the glossary line for Issue draft reads awkwardly;
  `publish_flow` falls back to Feature for an Item with no frozen flow (no live path). Its m6 (no
  test that a proposed Quick fix gets no QA card) is closed by Task 19.
- Task 7: m1, a new batch reruns a paid Research session on a Done Item; m6, Copy as text keeps the
  marker line; `rating_entry` lost its doc comment; the issue search's `since` comes from the local
  clock (subtract a margin); a doc says "no etag"; the listing reads one page of 100.
- Task 8: `agent_prompt` has eight parameters; the DESIGN card still asks "Approve this design?"
  when a change is the answer.
- Task 9: the approval state is written in two places; the plan card parses decide points when "You
  decide" is not one of its fields; missing tests (an error or a third revise on Automatic, the
  shorten round's limit, default decisions in the staged plan); Automatic drops the reviewer's minor
  findings. (Its PLAN_LINE wording is fixed.)
- Task 10: the Worker's budget and plan lines come after "## Your instructions" and read as part of
  them; `engine/tests` still say "skill".
- Task 14: the caption still says "under ## Your instructions"; a staged edit on a deleted flow
  stays in the draft; the Delete flow confirm has no shot.
- Task 17: `isSessionChoice` reads evidence by a regex; a closed REPORT card names no made issue;
  the phone's step-11 shot has no "STEP 11" head; a comment in `ItemPanel.tsx` says "Research Item".
- Task 19: steps 12 and 14 have no positive control in `flows.e2e`. (Its step-12 regex is fixed.)
- Task 11: the late take's kind check is fixed in the final wave.
- The final re-review: the deleted-flow pass runs after the commit's work is built; no path that
  starts an Item and deletes its flow in one commit was found. A test or an assert would settle it.
- Task 18: the untracked `acceptance-agents` entry needs a `handOff` field before its next run.
- CI watch: the `serve` test `inbox_withdraw_commits_and_missing_is_not_found` failed once.

Left for a separate fix on `main` (the plan): P2's I4 residual (a reviewer's note can still close an
issue) and the hooks of `claude stop` and `claude rm`. P3's other known gaps stay as the plan's
section "P3's known gaps" lists them.

## Not done here

The merge. The user asked to merge each phase before the next one starts. The PR opens with before
and after shots of every screen P4 changes (branch `pr-assets/user-flow-p4`), and the merge of
`feat/user-flow-p4` to `main` follows a green CI run.
