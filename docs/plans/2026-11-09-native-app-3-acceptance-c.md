# Native app phase 3, Plan 3C: acceptance

Outcomes of `2026-11-09-native-app-3-plan-c.md` for U15 (`docs/design/2026-11-06-native-app-3-design.md`, "Parity check"). This record names no organisation, repository, issue or PR number; PRs are "PR A", "PR B". The named records stay untracked in `target/acceptance/`.

## Step 1 and 2: the app on the real board, judged against `prs.md`

**Result (2026-11-09): PASS on the second run, with rulings.** Each run: `JARVIS_ACCEPTANCE=parity … specs/acceptance-parity.e2e.mjs` on the user's real work board under `--write-guard`, Max ratings 3, no Worker started and nothing sent. A Fable agent at effort medium judged each record from the script's raw fields, without first reading the engine.

| Run | PRs read | Heads match | Compared (a would line) | Would lines | Ratings | Same | Intended | Bug |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| First | 6 | 6 | 3 | 17 | 0 of 3 landed | 10 | 3 | 1, plus 1 gap |
| Second | 9 | 9 | 6 | 19 | 3 of 3 landed | 17 | 5 | 0 against `prs.md`, 1 against the app's own rule |

**Bugs the runs found, each fixed with a red test first:**

- A re-request on a conflicting head, in the same poll as the conflict fix: the reviewer was asked about a head the fix was about to replace. A stale approver is now re-requested only when that approval alone holds the merge. The same PR on the same real facts now gets only the conflict fix, and another PR, now clean with no threads, gets the one re-request.
- A stale approver was never re-requested once anyone else approved the head, although `prs.md` asks per reviewer. Fixed; **rests on its red test**, as no real PR reached it (the one that could still has open threads).
- Every rating failed: `claude` 2.1.319 under `CLAUDE_CODE_ENTRYPOINT=claude-desktop` writes a summary line after the `result` line, and the engine required `result` to be last. The fake GitHub and fake `claude` could not show this.
- A fix Worker ignored an open trust question and would have spent its start on Claude's trust prompt (found by reading the code, as the guard cannot show it). Ruling 3C-P14.
- A refused re-request held every later rule on its PR, and a read at `UNKNOWN` was never read again, which would have stalled a real merge (both found while fixing the first bug).

**Intended differences, by recorded decision:** the skill's chase reminder is gone on 4 PRs (U4); 44 Items stayed unrated under Max ratings 3 (U10).

**Rulings made here (autonomous, adviser confirmed), each in the plan:** a fix Worker does not wait for rating answers or a design pick, only for its repository's asks; G4 stays `na` on a `design: needed` Item with no copy, so such an Item can merge with no design check, as the skill could; under the guard one `would send fix` line implies the start.

## Step 3: one real merge on the test project

**Result (2026-11-09): PASS, first try, 5 min 51 s.** `JARVIS_ACCEPTANCE=merge … specs/acceptance-merge.e2e.mjs`, with no write guard, on a planted issue and ready PR on the private test project, Max starts 1. GitHub was read afterwards, apart from the spec: the PR `MERGED` at the Worker's head, 2 commits, the issue closed, the card at the done word.

**Proven for real:** the user's comment on the PR; a paid Worker's fix round on the PR's branch, one Worker in the Run; its push read as a new head; an approval of the older head merging nothing with every other gate passing; the merge through the app's own `mergePullRequest` with `expectedHeadOid` at the approved head only, recorded at the proxy; the card move; the issue closed.

**Forged by the reviewer proxy (Ruling 3C-P1):** the test repository has one account and GitHub refuses a self-approval, so the proxy forges the reviewer and GitHub's computed `reviewDecision`.

**Bounds of the Worker:** the relay is not the safety bound: Workers run `--permission-mode auto`, which held no call in the 2B try. The bounds are the worker prompt and the test repository.

## What rests on the fakes only

Nothing below ran for real in this plan. Each has its tests on the fakes; the old skill stays reachable at the `last-skill` tag.

- The `NoReview` ask, `missingApprovals: githubRules`, the real `requestReviews` mutation, the `waitsOnlyFor` ask, `review: null`.
- Resolve and the AI reviewer's re-ask; a refused resolve or re-request; the read at `UNKNOWN`.
- Red checks; G4 and the design check's verdicts, as no in-review PR on the real board had a design copy to check; a stale approver beside an approval.
- Cherry-pick, umbrella, draft, closed PR.
