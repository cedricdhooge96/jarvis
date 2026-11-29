# User flow MVP: acceptance record

Plan: `docs/plans/2026-11-16-user-flow-mvp-plan.md`. Spec: `docs/design/2026-11-16-user-flow-design.md`
§9.1. Branch `feat/user-flow-mvp`. Recorded 2026-11-16 by the controller.

## Done when (spec §9.1), with evidence

The real try ran `e2e-app/specs/acceptance-workers.e2e.mjs` under `JARVIS_ACCEPTANCE=workers` with
the new `flow: true` mode, on the user's private test repository, with no profile imported (no
profile matches the repository) and no worker skill read. Two small issues were planted under
their own label. The records stay untracked in `target/acceptance/` (they name the repository).

| Check | Evidence |
| --- | --- |
| An Item goes from the gate's Yes to a merged PR (no profile) | Try 1: issue A, Worker on `haiku/medium`, PR opened, merged. Try 3: issue B, the same. |
| The issue shows the user as assignee | Both issues: the user's login in `assignees`; history line `assigned <login>`. |
| The prompt names no skill | Each Worker's first prompt (5694 characters, read from its transcript) holds neither "worker skill" nor "/fix-issue"; the engine log has its `fill:` line. |
| No trust card and no reviewer card | No Question before the gate in either try. The clone was already trusted from earlier tries, so the write after the gate's Yes is proven on the fakes only (`workers.e2e.mjs`, `run_rate`). |
| MERGE? was asked, and "Merge now" merged at that head | "Merge #<p>?" with the evidence "No conflict on <head12>. Method: squash. You are the only check. No checks ran." (the test repository has no CI and cannot require a review); answered "Merge now"; GitHub shows each PR merged at the head the card named. |
| The worktree and the local branch are gone | Try 1: `cleaned up gh-<n>`; the worktree folder, `worktree-gh-<n>` and the Worker's own branch are gone. |
| A worktree with an untracked file asks KEEP or REMOVE, and Keep keeps | Try 3: `jarvis-keep-check.txt` planted before the merge; the card "gh-<n>'s worktree holds changes that are not in the PR. Keep or remove?" showed `?? jarvis-keep-check.txt`; Keep; `kept the worktree of gh-<n>`; the folder and file are still there. |

Try 2 did not start its Item: the rating failed twice with "the tldr has no sentence that starts
with 'Done when'" (the rater's rule from before this plan) on an issue whose text ended in a code
block. The issue was reworded and try 3 passed. Noted for the rater, not this phase.

On the fakes, CI runs every e2e spec on the branch (`workers`, `ssh-host`, `prs`, `prs-guard`,
`agents`, `repo-settings`); `JARVIS_ACCEPTANCE=merge-fake` passes with the merge try answering
MERGE?.

## Open for P1 (scope cuts of this phase)

- Ignored files are not part of "work that is not pushed".
- No purge of session logs after 14 days.
- No clean up of an Agent's worktree (`gh-<n>-plan`, `-design`, `-cause`), of a cherry-pick's, or
  of the `gh-<n>` worktree of an Item under a cherry-pick rule.
- No switch to turn the MERGE? ask off (the Setup tab, P1). Under `cherryPickMerge: merge` a
  cherry-pick PR asks MERGE? too (Ruling T7); the cherry-pick's own `confirm` still asks at once on
  a head with zero checks.
- "Assigned to someone else: left out by default" belongs to the start card (P3).
- A `could not clean up` line is final: no `retry` sends the clean up again; a host lost in the
  middle of a clean up gives that line instead of a wait (the spec says the clean up waits).
- `Item.step` sets only `claim`, `implement` and `cleanUp`; the other steps arrive with the step
  screen.
- The on-demand real merge try (`acceptance-merge.e2e.mjs`) answers MERGE? but has not been run
  on the real test project in this phase.

## Parity with the canvas (Part 2, Tasks 10 to 22)

The user ruled on 2026-11-16 that the HUD matches the design canvas "Jarvis user flow" in this
phase and every later one: the state system of board 0.1, the card colours of board 0.2, and the
boards of each screen. Part 2 built it, with protocol 6 for the facts the cards show.

- **The judge.** A Fable judge compared screenshots of a test state (one Item per state of board
  0.1, every card kind, both cards of 6.1, the card and history of 6.2, the PR view of 6.4, the
  reactor of 0.2 d) at 1440×900 and 390×844, and the built app at 1280×800, with the boards.
  First pass: 34 matches, 25 ruled, 12 wrong. All 12 were fixed; the second pass found every one
  matching and no regression. The tables are in the plan's workspace (`parity-judge.md`,
  `parity-judge-2.md`).
- **Review Focus of Part 2** all hold: colour is never alone; reduced motion stops every loop and
  keeps fill, ring and word; every word colour passes 4.5:1 (pinned in `ui/src/tokens.test.ts`);
  an older tab is told to reload and a card with no fact block shows as the plain card; nothing
  from P1 to P6 crept in.
- **The rulings** 2-R1 to 2-R21 were made as the plan recommends; 2-R22 to 2-R30 were added during
  the work (the MERGE? card's QA state, START? ranks with the asks, STARTING flips to WORKING, the
  no-reviewer card keeps its size line, the PR view's lines beside the ring on a desktop, "You
  decide the merge", the next-move chip's border, a red-QA MERGE? card keeps Merge primary, a
  PR · CI cell whose move is yours stays in the working group). Each is in the ledger with what it
  costs if wrong.
- **Two choices for the user's look:** the option rows lost their radio circle (the boards draw
  none; an older ruling asked for radio groups, whose keyboard and screen-reader behaviour stays);
  at 1280×800 the PR view's lines stack under the ring and scroll inside the view.
- **Not shown yet** (the engine cannot know them before later phases): WORKING · CHECKS and
  WORKING · REVIEW (P1, P2), HELD · PAUSED (P3, built and unreachable), MACHINE DOWN before a start
  lands (P3), START? for one loose Item (P3), PLAN for every plan (P2).

## Not done here

- Task 9 step 5: the user's own look at the HUD (the MERGE? card and the clean-up card, on the
  desktop and on a phone).
- Task 9 step 6: the PR to `main` and its merge.
