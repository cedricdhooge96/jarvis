# Native app phase 3: pull requests to parity, then the skill goes

Status: draft for the user's review (2026-11-06). Issue: #19 (epic #15). Branch: `feat/native-app-3` from `main`.

## Intent

After phase 2, the app takes an issue from the board to an open PR: rating, gate, Worker, permission relay, manual QA, the design and hand-off Agents, On Hold. From the `PR:` line on, the app does nothing: the Item is `in-review` with `gates: [na, na, na, na]` (phase 2 spec, D16). The old `/jarvis` skill still owns everything after that (`skill/jarvis/prs.md`).

Phase 3 makes the app follow a PR to its merge, so the user can stop running the skill. Then the skill, the Artifact page and the Node scripts are deleted, and the app is the only Jarvis.

Success, in the user's words: the app does what the skill does, and the old code is gone. On top of parity, the user chose four changes (marked **new** below): the Worker reviews its own review fixes and asks when unsure; QA runs again when a fix changes behaviour; the Run never ends; and each behaviour that differs between people is a per-repository setting in the HUD.

## Goals

1. Read each `in-review` Item's PR and show its gates in the HUD (the skill's `pr-facts`: G1 mergeable, G2 checks, G3 reviews and threads, G4 design).
2. Drive the PR to its merge without the user where the rules allow: review fixes, red checks, conflicts, the design check, thread resolution, the merge, the cherry-pick PR, the umbrella close.
3. Stop and ask the user exactly where the rules say so.
4. Run without end: keep watching the board and the PRs until the user stops the Run.
5. Per-repository settings in the HUD for every choice below that the user made "a setting".
6. Prove parity on the user's real board under the write guard, then delete the skill, the Artifact page and the Node scripts.

## Non-goals

- **The chase** (reminders to reviewers, `chase`, `chaseQueued`): out, the user's call ("less important"). The HUD may show how long a PR has waited; no reminder is sent. The profile's `chase` block is read and ignored.
- **Plug-and-play** (no profile and no worker skill needed; the skills' flow baked into the app): the last phase, brainstormed then. Phase 3 keeps the profile and worker-skill model.
- Remote hosts (phase 3b, #12) and the 3c improvements.
- **A generic cross-AI review** (a toggle; any reviewer: GitHub Copilot, GitHub's Claude, local copilot, codex or claude CLIs): later, with the plug-and-play phase (the user, 2026-11-06). Phase 3 keeps Copilot as parity, behind one `AiReviewer` seam.

## Anti-goals

- The app merges a PR that a person has not approved on its latest commit, unless the user said so for that commit or the repository's setting says so.
- The app pushes back on a reviewer, or pushes a change bigger than the comment asked for, without the user's review.
- The app writes to GitHub under the write guard.
- The skill is deleted before the parity check passes.

## The user's decisions (2026-11-06)

| # | Topic | Decision |
|---|---|---|
| U1 | Review comments | The Worker fixes each comment or answers it with evidence, reviews its own work, then pushes, replies and re-requests the reviewer. **New:** it asks the user to review first when it disagrees with the reviewer, when the fix goes beyond the comment, or when the comment is unclear; otherwise its own review decides. |
| U2 | QA again | **New:** after a fix round, a new QA round runs before the merge when the fix changes what a person sees or does. A fix with no behaviour change needs no new QA. |
| U3 | Merge | When every gate passes (and QA, where U2 asks for it), the app merges alone. |
| U4 | Chase | Out of phase 3. |
| U5 | Red checks | The Worker fixes them. After two different fixes that still fail, the Item is `blocked` and asks the user (the skill's rule). |
| U6 | Conflicts | A per-repository setting: merge the default branch in, or rebase. Default: merge (no force-push). |
| U7 | Run end | **New:** a Run never ends by itself. It keeps watching the board and the PRs until the user presses Stop. |
| U8 | Deleting the old code | After the parity check passes, in phase 3. |
| U9 | New issues during a Run | A per-repository setting: a gate for new Items, or start them without one once their questions are answered. Default: start alone, as today (the user). |
| U10 | Limits | No new caps in phase 3 ("complexity for nothing" for now). Max ratings and Max starts stay, per Run, raisable in the HUD while the Run goes on (the user, after the spec review). |
| U11 | Design check | As the skill: an Opus Agent checks each new head; PASS opens G4; differences go to the Worker as a `fix:` message. |
| U12 | PRs the app did not open | A per-repository setting: follow them as its own, watch and merge only, or show only. Default: follow, as the skill (the user). |
| U13 | Missing approvals only | A per-repository setting: the "Merge without them?" card (once per head), always wait, or merge when GitHub's branch rules allow; `githubRules` only finishes missing approvals: at least one human approved the head (the user, after the spec review). |
| U14 | Where settings live | A HUD Settings screen per repository, saved by the app. No profile gives these values (3A-U2): each is the app's default or the HUD's. |
| U15 | Parity proof | The app on the real board under the write guard; a Fable agent compares each held write with `prs.md`; then one real merge on the test project. |
| U16 | PRs in review and the gate | A per-repository setting: in-review PRs show on the gate card (and need its Yes), or the app follows them at once. |
| U17 | The cherry-pick PR's merge | A per-repository setting: merge it like any PR, ask before its merge, or never merge it. |
| U18 | The guard in phase 3 | Under the write guard the Run goes on past the gate. It follows the PRs and holds every step as a "would …" line: would send a `fix:`, would start a Worker, would merge. Nothing is sent or started. |

### Answers to Plan 3A (2026-11-06)

| # | Topic | Decision |
|---|---|---|
| 3A-U1 | The cherry-pick's Class | An Item whose PR merged while its cherry-pick PR is open has a new Class `cherry-pick` (its own HUD state, token, hex word, panel line); it turns `done` when the cherry-pick PR merges, or under `cherryPickMerge: never` once that PR is open and green. |
| 3A-U2 | Settings and profiles | No profile keys for the new settings: the app's defaults, then the HUD (3B). |
| 3A-U3 | Bot fix rounds | Review and design `fix:` rounds caused only by bots stop after two on a PR: `blocked`, the user decides. A person's comments have no limit; red checks keep U5's two. |
| 3A-U4 | Fork PRs | Followed per `otherPRs` as any PR; a refused push blocks the Item with the reason; the HUD says "fork". |

## The settings (U6, U9, U12, U13, U14)

A repository's settings come from two layers, the last that sets a value wins: the app's defaults and the HUD's per-repository settings (Plan 3B). Profiles give none of these keys (3A-U2, the user, 2026-11-06: the profile model ends with the plug-and-play phase); Plan 3A runs on the defaults alone.

| Setting | Values | Default (my call where the user did not pick one) |
|---|---|---|
| `conflict` | `merge`, `rebase` | `merge` (the user) |
| `newItems` | `gate`, `auto` | `auto` (the user: today's behaviour) |
| `otherPRs` | `follow`, `mergeOnly`, `showOnly` | `follow` (the user: the skill's behaviour) |
| `missingApprovals` | `ask`, `wait`, `githubRules` | `ask` (my call: the skill's behaviour) |
| `prGate` | `gate`, `auto` | `gate` (my call: nothing is changed or merged that the user did not select) |
| `cherryPickMerge` | `merge`, `ask`, `never` | `ask` (my call: release branches are sensitive) |

Profiles do not get these keys (3A-U2, replacing the earlier "my call" that they would).

`rebase` means the Worker rebases on the default branch and force-pushes with lease. The worker prompt's conflict paragraph ("never rebase or force-push") gets a `{conflict}` slot filled per repository. The HUD warns that reviewers must look again, and a rebase drops approvals of the old head (G3 goes `stale`).

`githubRules` applies only while `waitsOnlyFor` is set, that is, at least one human approved the head and only others are awaited. Then it merges once GitHub's branch rules allow it (`mergeStateStatus` `CLEAN`). It still needs G1, G2, G4 and, where U2 asks for it, QA. A PR with no approval on its head never merges under it. prs.md's rule for a repository without required reviews stays: `review: null` with an approval on the head is a `choice`, never a merge.

`newItems: gate` and `prGate: gate` are new: today any gate Yes of the Run lets every later rated Item start (`gate::passed`). Under `gate`, the engine opens a new gate card for the Items found after the last gate; the card has a "Leave out" choice per row (the gate's existing Yes/No plus a per-row skip, the builder's design), and only its Yes starts or follows them.

## PR facts and the gates

The engine reads an `in-review` Item's PR through its GitHub client (GraphQL, one query per PR). A PR query costs several GraphQL points and GraphQL has no ETags, so the facts are read only when the PR's `updatedAt` moved in the poll's probe (the phase 1b probe gains PR heads), when a fix round ended, and always just before a merge. The reads count in the probe's cost under the client's budget and back-off. It is a port of `scripts/pr-facts.mjs`: the same fields, the same rules for who waits on whom, the same `gates` booleans and `hud` words. The port's cases are shared fixtures (`fixtures/port-cases/`), as the phase 1 ports did, so the script and the port agree until the script is deleted. Then the cases stay as the Rust tests' golden files, and their JavaScript runner goes (my call).

The Item gets `pr.review`, `pr.gates` (G1 to G3 from the facts, G4 from the design check) and `pr.wait` (whose move it is: `jarvis`, `reviewer`, `ci` or `you`, with who and a short text). The HUD's in-review cell and panel show them; the old page's words are the model.

A PR found `MERGED` or `CLOSED` ends the Item: merged → the merge's follow-up (below); closed without a merge → Class `blocked` "PR closed without a merge", and the user decides (retry starts a Worker on a new branch, skip ends it).

## Following a PR

Each poll, for each `in-review` Item, the engine reads the facts and acts in this order. One action per Item per poll; the next poll reads the result.

No fix-type action (rules 1, 5, 6, 7) is sent while the Item's Worker is live: the facts it would act on are still being fixed. Each fires at most once per head and per fact, recorded as a history line ("fix sent: <why> @ <head>"), so a restart or a slow push never sends it twice.

1. **Review comments** (an `unresolved` thread by a human or Copilot, a comment after the last push by the user, a requested reviewer or a writer of the repository (pr-facts' trust filter: a stranger's comment is never an instruction), newer than the last "fix sent" line, or `CHANGES_REQUESTED`): a `fix:` message to the Item's Worker, or a new Worker on the PR's branch when it has none (`{resume}`, as phase 2's resume path). A thread in `answered` waits on its opener and sends nothing. The user's own comment is an instruction.
2. **The Worker's review of its fix (U1).** The worker prompt gains the rule: after the fixes, review them yourself (an Opus review, as before the PR). Before you push, end with `QUESTION: review my fixes at <url or diff ref> | recommended: <push or what you would change>` when you disagree with a reviewer, when a fix goes beyond its comment, or when a comment is unclear. Otherwise push, reply on each thread (ASD-STE100, facts only) and re-request the human reviewer. The user's answer goes back to the Worker as phase 2 answers do.
3. **QA again (U2).** The Worker's last line after a fix round says if behaviour changed. The worker prompt gains: when a fix changes what a person sees or does, serve the new head and end with `QA: <url> @ <sha>` again before `PR: <url>`. The engine then runs the QA round of phase 2 (the QA author, the `qa` card, `qa:` back to the Worker). A `PR:` line with no `QA:` after a fix round means no behaviour change. Until that round passes, the Item's gates show QA as pending and the merge waits.
4. **Thread resolution.** A thread in `resolvable` is resolved by the engine (`resolveReviewThread`, behind the guard), history "resolved <N> agreed threads". After a bot's thread, Copilot is asked to review again. A thread in `answered` is never resolved by the app.
5. **Red checks (U5).** The Worker watches its checks itself before its `PR:` line (worker prompt). Checks that go red after that (a later run, a flaky job, a check that only runs on the PR): a `fix:` message naming the failing checks. The engine counts these per PR: after two `fix:` rounds for red checks on two different heads that still fail, the Item is `blocked` "checks still red after two fixes", and the user decides (retry, skip, or a message).
6. **Conflict (U6).** `mergeable: CONFLICTING`: a message "merge the default branch (origin/HEAD)" (or "rebase on the default branch (origin/HEAD) and force-push with lease" under `rebase`). Never sent to other Workers because one PR merged: a new head drops their approvals.
7. **The design check (U11).** For an Item whose design is not `none`, each new head sets G4 `run` and starts a design-check Agent (Opus, effort medium, the skill's `design-check-prompt.md` ported to `engine/prompts/`). `PASS` sets G4 `ok`; rows set G4 `differs` and go to the Worker as a `fix:` message. It is an Agent as in phase 2C (a role). Unlike phase 2C's Agents it does not count under Max workers: the skill ran it outside the cap, and one check per head per PR would starve the Workers' slots (my call).

## The merge (U3, U13)

Just before the merge the engine reads the facts again on the current head, and merges with `mergePullRequest(expectedHeadOid: <that head>)`: a push between the read and the merge makes GitHub refuse it, so a head nobody approved is never merged (a phase 3 claim checks the field against GitHub's schema). It merges when G1, G2 and G3 pass, G4 passes where it applies, and QA passed where U2 asks for it. An approval only on an older head re-requests that reviewer and waits.

When only some reviewers' approvals hold G3 (`waitsOnlyFor`), the `missingApprovals` setting decides: `ask` gives one `choice` per head, "Merge #<n> without the approval of <who>?", ["Wait for their approval", "Merge now without them"], recommended 0; "Merge now" is bound to that head, and a new head asks again. `wait` waits. `githubRules` merges once GitHub's rules allow it.

The merge uses the profile's `merge.method`, or the one method the repository allows. Then:

- The PR closes its issue. When it does not (the body says "Part of"), a `choice` asks the user; the app never closes it alone.
- With a board, the card goes to the done Status. Class `done`, history "merged".
- A rating with `cherryPick`: one more Worker cherry-picks the merged PR onto the profile's `cherryPick.branch`, opens that PR ready for review with the reviewers, never merges, ends `PR: <url>`. The app follows that PR as any other, and its merge follows `cherryPickMerge`: `ask` gives a Yes/No card once its gates pass; `never` leaves the merge to the user.
- **Umbrellas:** an Item of Class `umbrella` whose children are all closed is closed by the app with one comment line per child (PR, merge date), when this Run merged at least one of its children. An umbrella whose children others closed gets a `confirm` "Close umbrella #<n>?" instead (my call). This moves from the skill's End to each poll, since the Run never ends.

**Failures and restarts.** The merge's follow-up (card, issue, cherry-pick, umbrella) is driven off the PR read `MERGED`, never off a stored "merging" step (phase 2C's `CheckHold` pattern): a restart after the merge and before the follow-up finds the PR merged and does the follow-up once. A refused merge (a moved head, a branch rule, a conflict found late) is one history line per head and no retry loop; the next new head tries again, and `retry` tries again at once.

**Two PRs.** An issue with two open PRs that are not drafts follows the newest one and shows the other in its links (my call). A PR converted to draft while `in-review` stops the follow-up; the Item shows "PR is a draft".

## PRs the app did not open (U12)

An `in-review` Item whose PR has no Worker of this Run (the user's own PR, a teammate's, an earlier Run's):

- `follow`: as the app's own (a Worker on its branch for fixes, the merge).
- `mergeOnly`: the gates are read and the app merges when they pass, but it never starts a Worker on that branch and never sends a `fix:`.
- `showOnly`: the gates are read and shown; the app does nothing else.

## A Run without end (U7, U9, U10)

The Run starts with the gate as today. After that it does not end when the work runs out: it keeps polling the board and the PRs until the user presses Stop. A board read that fails for good does not stop it either (3B-U4): the Run stays on, its Workers and PRs go on, on a resumed Run too (3B-U6: only new starts wait for the board), the HUD shows the board error, and the board is read again each poll. The skill's End report (the proof table) becomes a HUD view of what the Run merged and what is blocked.

New Items found on the board after the first gate are rated and their questions asked. Under `newItems: gate`, a new gate card lists only the new Items, and its Yes starts them; under `auto`, each starts once its questions have answers and a slot is free. In-review PRs follow `prGate` the same way: under `gate` they are rows on the gate card, which the user can skip; under `auto` the app follows them at once. Both apply after the first gate only (3B-U1): the first gate lists every `todo` Item and every in-review PR, and nothing acts before its Yes. A later gate's No leaves its rows out for the Run, which goes on; only the first gate's No stops it (3B-U5).

Max ratings and Max starts stay as they are, per Run (U10). Since the Run never ends, the HUD can raise them while the Run goes on, with a `settings` doc as Max workers is raised today; at a cap the HUD says which one holds the work. Nothing enforces the usage windows (`run.agent` is shown only); that stays out of phase 3.

## Settings screen (U14)

Settings gets a "Repositories" section: one row per repository the Run has seen or the user set (no profile names a row, 3A-U2), each with the six settings and where each value comes from (default or HUD). A change takes effect on the next poll. Stored in the app's store, not in the profile file.

## The write guard (U18)

Every new mutation goes through `GithubClient::mutate`: the merge, `resolveReviewThread`, a review re-request, the issue close of an umbrella, the card move to done. Under the guard each is a "would …" history line and a held log line.

Phase 2's guard stopped the Run at the gate's Yes, because Workers write to GitHub with the user's own `gh`. Phase 3 changes that: under the guard the Run goes on past the gate, follows every PR, and holds each step it would take, including the ones outside the client: "would send fix: <why>", "would start <worker name>", "would message: merge the default branch". No Worker or Agent starts and no message is sent. The design check runs for real (3B-U2: it only reads, claim F3), so its verdict sets G4 and a designed PR can show "would merge". Each "would" line is written once per Item, head and step, so a held start does not repeat every poll. The parity check reads these lines.

What this changes in phase 2's code and spec: `GUARD_HOLDS_WORKERS` in `answers.rs` (the gate's Yes no longer stops a guarded Run), the dispatch's `!write_guard` condition in `run_rules.rs`, the actor's silent drop of Worker work under the guard (`worker_side`), the followed Workers and port reads that are off under the guard, phase 2's Section 8 and D23, and the specs and tests that pin the old behaviour (`agents-guard.e2e.mjs`, `run_answers.rs`, `run_workers.rs`).

## Parity check (U15) and the deletion (U8)

1. On the user's real board, under `--write-guard`: the app reads every `in-review` PR and records, per PR, its gates, its `wait`, and every "would …" write it held (fix, resolve, re-request, merge, card move, umbrella close).
2. A Fable agent at effort medium compares each record with what `prs.md` says for the same facts, in the user's place. A difference is a bug or a recorded, intended change (U1 to U13).
3. One real merge on the test project: a planted PR goes through a review comment, a fix, a re-request, an approval and the merge.
4. Then the old code goes, after what the app still uses from it moves:
   - `schema/samples/*.json` (read with `include_str!` by about 17 engine modules and `engine/tests/serve.rs`) and `scripts/fixtures/profiles/*.json` (read by ui tests, `ui/e2e/profiles.spec.ts` and `e2e-app/specs/profiles.e2e.mjs`) move to `fixtures/` first; `ui/src/audio/clips.test.ts` stops reading `src/`.
   - `acceptance.e2e.mjs`'s "board exact" half compares with `scripts/board-read.mjs`: that half goes with the script; its "ratings close" and gate halves stay. Its `workflow-resolve.mjs` and `src/workflows.js` imports are replaced by the engine's resolved Workflow read from the store.
   - The root `npm test` is rewritten, not deleted: it keeps running `fixtures/*.test.js` and `e2e-app/*.test.mjs` (CI's `app.yml`).
   - Then `skill/`, the Artifact page (`src/`), `scripts/`, `test/` and `schema/` are deleted, one commit each. `profiles/` stays (the app imports it).
   - The docs that say "never touch src/, scripts/, skill/, test/" change: `CLAUDE.md`, `README.md`, `.claude/skills/jarvis-app/SKILL.md`, `docs/skill-contract.md`, `docs/publish.md`.
   - The HUD's Chase button and `commands.rs`'s "chase comes in phase 3" note: the button goes (chase is out, U4).

### Changed by Plan 3C

Plan 3C (`docs/plans/2026-11-09-native-app-3-plan-c.md`) changed three things above:

- **The folders (Ruling 3C-P3).** `schema/samples/` moved to `fixtures/samples/`, and `scripts/fixtures/profiles/` to `fixtures/example-profiles/` (`fixtures/profiles/acme.json` exists and differs).
- **The approval on one account (Ruling 3C-P1).** The test repository has one account, and GitHub refuses an approval of one's own PR. Step 3's merge is real, but a local proxy forges the reviewer's approval and GitHub's `reviewDecision`. The `NoReview` ask, `missingApprovals: githubRules`, the real `requestReviews` mutation and Resolve stay unchecked; the try's record says so.
- **The judge.** U15's judge is a Fable agent at effort medium, and an Opus agent at effort high while Fable refuses on its weekly limit; the ledger says which judged.

## Constraints

- The phase 2 rules hold: the engine's domain is pure (events in, patch and work out); I/O in `engine/src/run/`; the HUD is built from the shared primitives; no organisation names in the repo; Rust and Node pinned as today.
- The GitHub read budget: one GraphQL query per `in-review` PR per poll must fit the client's budget and back-off; when it does not, PRs are read in turns.
- Every rule of `prs.md` that the user kept gets a test on the fakes (`fake-github` grows PR reviews, threads, checks and merges).
- A fact about the real `claude` CLI or GitHub that a task depends on is checked before the task (the phase 2 claims practice).

## Drafts

A draft PR is read and shown, never merged, and never marked ready by the app (my call). A Worker opens its PRs ready for review, as today.

## Left to the builder

- The GraphQL query shape for PR facts, and how the fake GitHub serves it.
- How the Worker states "behaviour changed" (a field in its last line, or the `QA:`-before-`PR:` order alone, as written above).
- The HUD layout of the gates, the Repositories settings and the merged/blocked view.
- The order of tasks, and which port lands first.

## Plans

- **Plan 3A** (`docs/plans/2026-11-06-native-app-3-plan-a.md`): PR facts and the gates (the `pr-facts` port with shared port cases, the probe's PR heads, the read budget), the HUD's gates and `pr.wait`, following a PR (rules 1–7, U1, U2, U5, U6, U11), the merge (U3, U13), its follow-up (card, "Part of", cherry-pick U17, umbrellas), failures and restarts, two PRs, drafts, PRs the app did not open (U12); the settings `conflict`, `otherPRs`, `missingApprovals`, `cherryPickMerge` as fixed defaults (3A-U2); the Class `cherry-pick` (3A-U1); bot-only fix rounds (3A-U3); forks (3A-U4).
- **Plan 3B:** the Run without end (U7), the `newItems` and `prGate` gates with a per-row skip (U9, U16), raising Max ratings and Max starts during a Run (U10), the HUD's Repositories settings with each value's source (U14), the guard change (U18) with its "would" lines and the phase 2 code it changes, and the Chase button's removal.
- **Plan 3C:** the parity check (U15) and the deletion of the old code (U8).
