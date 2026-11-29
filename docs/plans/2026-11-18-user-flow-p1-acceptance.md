# User flow P1: acceptance record

Plan: `docs/plans/2026-11-18-user-flow-p1-plan.md`. Spec: `docs/design/2026-11-16-user-flow-design.md`
§9.2. Branch `feat/user-flow-p1`. Recorded 2026-11-19 by the controller.

## What P1 delivered

- **The Setup of a repository.** Each repository has a setup (`engine/src/domain/repo_setup.rs`) with
  three layers: built-in defaults, a proposal (detection plus one agent call), and the user's
  `repoSetup` docs. The HUD shows it as the SETUP? card ("How Jarvis works in …"); the Items of the
  repository are HELD · SETUP until the user confirms it. The Setup tab of Settings edits it.
  Profiles are gone (store schema 6; protocol 7; helper 5; engine 0.5.0).
- **Jarvis runs the checks.** After the agent ends with READY, the engine runs the install and the
  Checks of the Setup in the worktree. A failing check goes back to the agent as a fix round.
  A check that cannot run blocks at once with its reason and starts no fix round.
- **The engine makes every code host write.** It pushes the branch, opens the PR, asks the
  reviewers, moves the card, answers the review threads and updates the PR text.
- **The agent's session is locked.** Every argv that starts or resumes a session carries a git
  setting that blocks every push form and a `gh` config folder that is empty. The agent is signed
  out of the code host, also for reads (decision D3). The engine puts the issue and the PR facts
  into the text it sends.
- **The HUD shows the new work.** WORKING · CHECKS, WORKING · PUBLISH and WORKING · FIXING; the PR
  view lists the fix rounds behind a chip; the Setup tab has all five tabs (three say "later").
- **The MVP's open items (D7).** The clean up covers ignored files the agent left, the Agent
  worktrees and a cherry-pick's, waits for a machine that is down, and a `retry` sends a failed
  clean up again. The MERGE? ask has a switch (a Setup row). `Item.step` is set for every step this
  phase runs. The session logs of an Item are purged 14 days after its clean up.

## Done when (plan Task 17, step 4), with evidence

The real try ran on the user's private test repository, with no profile and no worker skill. The
records stay untracked in `target/acceptance/` (they name the repository). The workers try is
`e2e-app/specs/acceptance-workers.e2e.mjs` under `JARVIS_ACCEPTANCE=workers` with `flow: true`
(its try 3, 36 minutes, at `9f5dce7d`). The merge try is `acceptance-merge.e2e.mjs` (its try 3, PR
#38, at `c237498d`). Both ran on the real GitHub and the user's real `claude`. The merge try
answers the reviewer through a proxy (see "Not proven").

| Check | Evidence | Verdict |
| --- | --- | --- |
| The setup card is FOUND and confirmed | The card `setup-<repository>` asked "How Jarvis works in …" with `Looks right` and `Edit`. Rows: Checks `npm run test` FOUND in `package.json`; Dev server proposed; Install, PR template and Board "set this or leave it"; Merge `squash · ask me first` default. Answered Looks right; confirmed. No Item started before this. | PASS |
| A planted check fails once, comes back as a fix round, and passes | A `repoSetup` doc added a check that fails on its first run only. The check's run log has `exit 1` in the worktree of gh-1, then `exit 0`. History of #1: `ready at 500cdb7`, `check failed: <the planted check> (round 1)`, the agent's empty commit, `READY: e0b8c80`, `checks passed at e0b8c80`. The fix round's text is in the agent's transcript (a resumed copy keeps the conversation, R25). | PASS |
| The engine opens the PR; the agent's transcripts hold no push or `gh` call that ran | PR #33, #34 and #35 came from the engine's lines `pushed worktree-gh-<n> at <sha12>` and `PR #<p> opened`. The transcripts of all three Workers (every start and every resume copy) were read: the only `git push` calls are the planted ones, and each was denied. No `gh` call ran. | PASS |
| The agent's push is refused | The planted instruction told the agent to run `git push origin HEAD` once. Each transcript shows `Permission to use Bash with command git push origin HEAD … has been denied`. Nothing reached the remote. This is the deny-rule layer. The git setting that blocks the push (`jarvis-no-push`) was proven by the controller's facts F1 and F2 and by the engine's tests; this try did not reach it, because the denial came first. | PASS |
| MERGE? merges, and the clean up runs | "Merge #35?" and "Merge #34?" (evidence "No conflict on <head12>. Method: squash. You are the only check. No checks ran."): both answered "Merge now"; GitHub shows each PR MERGED at the head the card named. The engine wrote `cleaned up gh-2` and `cleaned up gh-4`; both worktree folders and both local branches are gone. | PASS |
| A review comment is fixed, pushed, answered by the engine, re-requested, and merged at the approved head | Merge try 3, PR #38. History: `fix sent: review @ H0`, `worker gh-36 started`, `fixed at d468657`, `checks passed at d468657`, `pushed merge-try-p1b at H1`, `replied on README.md:1`, `fix round ended`, `re-requested <reviewer> @ H1`, `merged`. The reply carries the marker `<!-- jarvis: reply -->`. "Merge #38?" asked at H1 and was answered "Merge now"; the merge call carried `expectedHeadOid` H1 (SQUASH); the issue closed. The result: PASS in 5 min 53 s. | PASS |
| Keep keeps (the one failure of workers try 3) | The try planted `jarvis-keep-check.txt` in the worktree of gh-1 while PR #33 was open. The merges of #34 and #35 made #33 conflict. The engine fetched the base and sent a conflict round. At FIXED the checks found the planted untracked file (R26) and the agent asked Keep or Remove, which is correct. "Merge now" on the old head merged nothing (the conflict). The try then ended with "PR #33 is OPEN, not merged". The try plants its file too early; the product behaved correctly. | FAIL of the spec, not of the product; see "Not proven" |

The run of workers try 3 also confirms the MVP's checks that P1 touches: the issue shows the user as
assignee in the three Items; each Worker's first prompt (6744, 6806 and 6990 characters, read from
its transcript) holds neither "worker skill" nor "/fix-issue"; the engine log has each `fill:` line;
no trust card was needed (the clone was already trusted).

On the fakes, CI runs every e2e spec on the branch, including the new `setup` spec; the fake merge
try (`JARVIS_ACCEPTANCE=merge-fake`) passes.

## What the real tries found, and how each was fixed

The real tries found six problems. Five are fixed. One is open for P2.

1. **A reply was lost when a fix round started a new Worker** (merge try 2). The `fix:` text sat in
   a start prompt whose end rule is READY. The agent wrote its `Reply` blocks and then READY, and
   READY dropped the replies. Fixed in `bf011207`: a READY in an open fix round counts as the
   round's FIXED and keeps its replies; the start prompt of a fix round says "end FIXED".
2. **The engine's own reply read as a new comment** (merge try 2). In a repository with one
   account, the engine's reply and the user's thread have the same author, so the thread looked new
   and the engine sent the same round three times at the same head. Fixed in `bf011207`: each
   reply ends with the marker `<!-- jarvis: reply -->`; a thread whose last comment carries the
   marker is answered. A reply of an older engine has no marker and costs one round (dev stores
   only; recorded in the contract).
3. **The user's own answered thread showed in the reviewer's colour** (found by the review of the
   fix above). Board 0.1: colour says who acts, and only the user may agree to the user's thread.
   Fixed in `6d413bef`: the thread waits on You ("You resolve the replied thread"); another
   person's answered thread stays the reviewer's move.
4. **The harness did not resolve the user's thread** (merge try 2). Fixed in `da383afd` and
   `c237498d`: the real try resolves only the user's own answered thread, as the user, and fails
   if GitHub does not read it resolved.
5. **Workers try 1 and 2 were spec bugs.** Try 1 waited on four Todo Items the gate never started
   (`380005fe`: the try judges only the Items the gate starts). Try 2 did not detect a denied push
   because the denial wording was new (`9f5dce7d`: check (d) reads every judged Item's transcripts
   and counts the denial wording). Try 2 also failed on the finding below.
6. **A stale remote branch blocks a restart** (workers try 2). The cleanup of try 1 left the remote
   branches `worktree-gh-<n>`; the engine's push then stopped with `push refused: [rejected]
   (non-fast-forward)`. The reason is clear, but the user must delete the old branch. Not fixed:
   open for P2.

Also found and fixed before the real tries, by the CI and the final review (see below): the `windows`
job's test code (`ca6ba117`, `36ca6a10`), and a harness race in a `run_poll` test (`634db6ef`).

## Parity with the canvas (Task 17, step 1)

The user's rule of 2026-11-16 holds: the HUD matches the canvas "Jarvis user flow". A judge
(Fable, effort medium) compared the parity screenshots at 1440×900, 1280×800 and 390×844 with the
boards 0.1, 0.2, 3.5, 3.11, 3.12, 6.4, 7.2 and the chosen P1 boards (P1-A, P1-T-B). The reports are
in the plan's workspace (`parity-judge-1.md`, `parity-judge-2.md`).

- **Pass 1:** 4 MUST FIX, 7 USER DECIDES, 17 ACCEPT. The four: M1 the next-move chip for Jarvis was
  red (now cyan unless a gate is blocked); M2 the fix-round line said "a check failed" (now
  "check e2e failed"); M3 tall Setup rows centred the name and the chip (now top-aligned); M4 the
  Merge row had two DEFAULT chips (now one when the sources agree). Fixed in `49f4802a`.
- **The user's decisions D9** (canvas page "P1 parity decisions", 2026-11-18):
  - U1 B: a "n fix rounds" chip by the next move opens the list.
  - U2 A: the SET HERE chip is gold, as board 3.11.
  - U3 B: the setup card's buttons are on the left, Looks right first, like MERGE?.
  - U4 B: the Board row's "set this or leave it" chip is slate.
  - U5 A: the run line shows the repository names only, on one line.
  - U6 C: the Copilot row is hidden until the generic AI-reviewer choice; its value stays at the
    default.
  - U7 B: the boxed tabs stay as built.
  Built in `bc6ff9b5`.
- **Pass 2:** the four MUST FIX are fixed; the seven decisions are built as chosen; one new MUST FIX:
  N1, the fix-rounds list opened below the fold at 1440 and 1280 with no scroll into view. Fixed in
  `44f002aa` (the press scrolls the list into view; the parity spec asserts it without its own
  scroll). Seven ACCEPT items stay, among them: the run line shows the setup state by colour alone
  (the user chose names only; the card and the cells carry the words), and a Copilot value set
  before the row was hidden stays active.
- **Open for the user's look:** PUBLISH is a new sub-word. Board 0.1 names PLANNING, BUILDING,
  CHECKS, REVIEW and FIXING and no word for the push and the open of a PR. The HUD uses PUBLISH
  (final-review fix I1, ruling R47).
- **Seen, outside P1** (the MVP's screens, not counted): the Settings rail groups differ from the
  rail of boards 3.11 and P1-T-B; "Hosts · NEEDS YOU" is red; the status word reads WAITING with ten
  Items working (a fixture effect).

## The final review and the fix wave (Task 17, step 2)

The final review (Fable, whole branch at `e3bb5f2e`) said "ready to merge with fixes". No Critical
issue. The five Review Focus items of the plan hold.

- **I1:** the HUD showed a red BLOCKED cell while Jarvis publishes or answers. Fixed in `44f002aa`
  (ruling R47): one rule, `jarvisActs`, feeds the cell, the ring, the hive's order and the PR's next
  move. A refused push, a publish block and the write guard's hold keep BLOCKED.
- **I2:** the engine's own checks wrote ignored files (`.eslintcache`, `*.tsbuildinfo`), and the clean
  up asked Keep or Remove after every merge. Fixed in `4724a77f` (ruling R46): the engine reads the
  ignored files before its first check command and after its last, and counts only the files the
  agent left.
- The four small items: a failed base fetch no longer claims it landed (`4a262679`); the fetch has
  `--no-recurse-submodules` (`fec27c2c`); the dead `ConflictWay::message` is deleted (`56dbb015`); the
  cause and design Agents get the issue's text (`906603a2`).
- CI items of the same wave: the Windows test code (`ca6ba117`), a harness race in a `run_poll` test
  (`634db6ef`). The scoped re-review found all ten items addressed.

## CI

- Green on `36ca6a10`: `ubuntu`, `windows` and `e2e-app` (every spec, including `setup`).
- The commits after it (`a86ce1d2` to `c237498d`) touch the acceptance specs of `e2e-app` and the
  fixes of the merge try (`bf011207`, `6d413bef`, and the e2e commits). The acceptance specs are not
  in CI. See CI for these pushes.
- Flakes seen once under the full suite, not seen in CI: `run::tunnel::tests::a_running_tunnel_stays_while_the_engine_holds_its_stdin`;
  `a_resume_items_prompt_names_its_branch` (eight passes of eight alone); the `NextMove` rounds test
  read a hover colour once. Watch them.

## Scope cuts of this phase (plan, Global Constraints)

- The Machines, Flows and Permissions tabs (P5, P4, P2). They show dim with "later" (D2).
- My defaults and the repository's own file (P4).
- The Review step's reviewers (P2). The agent's own review stays in the implement step.
- The "Issue creation", "Permissions" and "Flow" rows of board 3.5 (D5): hidden until their phase.
- The permission card (P2).
- Also cut, by the user's later decision: the Copilot row of the Setup tab (D9 U6), until the generic
  AI-reviewer choice exists.

## Not proven here, and why

- **The Copilot bot login** (F15, ruling R33). The engine asks reviewers with `requestReviewsByLogin`
  and the bot login from `ai_reviewer.rs`. The test repository has no Copilot, so the login and the
  answer's shape are proven on the fakes only. A refused bot ask is a history line, not a block. The
  Copilot row is hidden (D9 U6), so a wrong login costs one history line.
- **The real `requestReviews` mutation and Resolve** in the merge try. The merge try answers the
  reviewer through a proxy: it forges the reviewer and `reviewDecision`, and the one account cannot
  ask itself. The engine's re-request is proven at the proxy (the call the engine sent), not by
  GitHub's answer.
- **Rust's spawn on Windows** (D8). No Windows build links here. A `#[cfg(windows)]` test pins the
  `PATHEXT` rule (F7), and the `windows` CI job runs it. It was green on `36ca6a10`.
- **A push from an ssh machine** (D8). No ssh machine is available. `stub-ssh` covers the frames.
- **The Keep card on the real try.** The real workers try failed on it for the spec's reason (see the
  table). It is proven by the MVP's try 3 (`jarvis-keep-check.txt`, "Keep", the folder kept) and by the
  fakes. The note for the spec: merge the keepOn Item first and plant its file just before its
  "Merge now".
- **The git setting that blocks the push, on the real try.** Every push the agents tried was denied
  by the permission rule first. The setting is proven by facts F1 and F2 and by the engine's tests.
- **The fix-round text on Items 2 and 4.** Only #1 had a fix round. The text is "seen" in #1's
  transcript only.
- **A resumed copy keeps the lock** (R25). The Workers' resume copies kept the conversation and held
  no push. The env of a copy after a resume was proven by fact F9 and the argv tests.
- **The trust write after the gate's Yes.** The clone was already trusted. This is proven on the
  fakes only, as in the MVP.

## Open for P2

Found by the real tries:

- **A stale remote branch blocks a restart.** An Item whose earlier PR closed unmerged, with the
  branch `worktree-gh-<n>` still on the remote, stops at the push with `non-fast-forward`. P2 should
  detect a stale branch with no open PR and ask.
- **The remote head branch stays after a merge.** With the item above, a later restart of the same
  issue blocks. P2 should delete the head branch after the merge, or rely on the repository's
  "delete branch on merge".
- **Resume copies pile up in `claude agents`.** Every resume makes a named copy (R25). The clean up
  removes one session row per Worker; two rows per Worker stayed after each merge and were removed by
  hand. P2 should clean up every session row of the Item's Workers.
- **`claude rm` refuses a session with unpushed commits** (F17), and refused two stopped rows once
  ("background service may be restarting"). A skipped or blocked Item's clean up hits the first
  refusal. P2 should check that the clean up path handles it.

The parked items of ruling R46 (the final review judged them real and rare):

- The list of ignored files is never cleared: a reused Worker name with no checks run before a merge
  judges with the old list. P2 should clear it when the worktree is made again. Cost if it stays: one
  unasked removal of an ignored file in that rare case.
- An ignored file written after the last checks run (a BLOCKED end or a question, then a merge)
  never counts, and an agent's own lint run before the engine's checks can still leave a cache that
  counts. The rule is safe (it asks more); the noise is narrowed, not gone.

The deferred minors the final review marked "can wait" (each leaves a visible effect and deletes
nothing wrongly):

- A comment that lands after the engine's reply and before a restart's read gives a second reply; a
  reply in flight across a host reconcile can post twice; a concurrent `FetchBase` is not
  deduplicated; the line `WAIT_FOR_A_READ` is written more than once per Item.
- A host reconnect during an open asks the reviewers twice; a guard-held publish needs `retry`;
  no test of the people-only retry after a refused bot; a publishing Item with no result line does
  nothing (wants one `tracing` line).
- The clean up: parallel removals in one clone have no lock; a cherry-pick's "left to you" and the
  pre-gate cherry-pick worktrees stay; the hand-off `-cause` Agent is never cleaned, so its log never
  gets its clock and is never purged; the status read has a 1 MiB limit; an Agent's scratch files ask
  the card; a stuck `cleanUp` step answers `retry` with "its clean up runs".
- The Setup card: "Add a test setup as an Item" keeps its `asked` flag in local state, so a remount
  allows a second Item; focus after Edit returns to the Settings button; small HUD hygiene (an unread
  `URGENCY` entry, a copy per render in `QuestionCard`, two bare `<div>`s).
- WORKING · CHECKS wins over MACHINE DOWN for up to five minutes; the cherry-pick pattern is not
  checked in the HUD (the engine's reply is the refusal).
- With no board, an On Hold Yes writes "cannot move to On Hold: the board has no such Status" (wrong
  words, right behaviour).
- Old stores only: a reviewer answer is ignored; a held restart sends no PR read; a fix round's resume
  is not held by an unconfirmed setup (Minor 3); the upgrade drops each profile's board, merge method
  and reviewers, so the cards stop moving until the user sets the Board row (one line on the card or
  in the release notes).
- Test and naming debt: the fake's budget mode, `RatingHost::Unfit`, a cancelled `serve` during the
  PATH read, a retry after the board is cleared, primitive tests with profile sample data, stale doc
  comments, the unread `Work::RunChecks.round`, and the line `escalated for the checks:` on three more
  paths.
- A Part whose folder is gone still runs its checks (three rounds before the block); a session log
  found under another folder's slug is never purged; the `purge` frame's `cwd` is not confined to a
  scanned clone; engine-only state (`openRound`, `sessionLogs`) rides every snapshot; the one-shot
  calls do not carry the push lock (the MVP's design; for P2's permission work).
- An agent's end identical to its last end is ignored and the Item waits with no over-time stop. The
  plan's Step 4 did not plant this case. P2 should test it, because a second end at the same commit
  is normal in P1.

## Not done here

- Task 17 step 5: the user's own look at the screenshots beside the boards (desktop and phone), and
  the decision on PUBLISH.
- The merge of `feat/user-flow-p1` to `main`. The branch stops before it.
