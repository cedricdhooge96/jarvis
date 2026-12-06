# Bounded resources: acceptance record

Plan: `docs/plans/2026-12-04-bounded-resources-plan.md` (Task 17). Branch `feat/bounded-resources`, PR #205, engine
0.7.7, on the WSL machine of the maintainer, 2026-12-06.

## Verdict

Accepted. The two acceptance tests and the five Review Focus tests pass. The machine check ran automated on the fakes
at the maintainer's request (see "The machine check"): one batch of six Items to their ends, by three kinds of end,
leaves no session, worktree, process or leftover, and the sweep's report on the resource panel says so after an
engine restart. It passed twice in a row.

## The acceptance tests

`cargo nextest run -p jarvis-engine -E 'binary(build_limit) | binary(sweep) | …'`:

| Test | Result |
| --- | --- |
| `build_limit` · `n_items_that_reach_ready_together_never_pass_the_build_limit` | PASS (50.4 s) |
| `sweep` · `after_every_end_path_the_sweep_finds_nothing_to_remove` | PASS (2.8 s) |

## Review Focus

| # | Focus | Test | Result |
| --- | --- | --- | --- |
| 1 | A machine that does not answer while the sweep reads it | `domain::sweep::tests::an_unanswered_machine_is_unknown_never_absent` | PASS |
| 2 | A person's own worktree that the record does not name | `domain::sweep::tests::a_worktree_the_record_does_not_name_is_never_a_leftover` | PASS |
| 3 | A start in flight | `domain::sweep::tests::a_start_younger_than_ten_minutes_is_left_alone` | PASS |
| 4 | The disk fills while a Worker builds, then frees | `domain::dispatch::tests::a_held_item_starts_when_the_disk_frees` | PASS |
| 5 | The engine restarts while calls wait for a place | `work::places::tests::places_are_rebuilt_from_the_busy_workers_after_a_restart` | PASS |

## The machine check

The plan asked for the maintainer's own batch of at least six Items. The maintainer asked for it automated instead
(2026-12-06). It runs as an on-demand e2e spec on the debug app and the fakes:

```bash
JARVIS_ACCEPTANCE=resources xvfb-run --auto-servernum npm --prefix e2e-app test -- --spec specs/acceptance-resources.e2e.mjs
```

The spec (`e2e-app/specs/acceptance-resources.e2e.mjs`, scenario `acceptance-resources` in `e2e-app/scenarios.mjs`,
Workers in `fixtures/claude-resources/`) runs one list batch of #51, #52, #61, #62, #63 and #70 on a machine of three
agents at once. The fake `claude` starts a real process per session in a real git worktree, and the batch's Check runs
in each worktree, so a leak is a real process or folder on this machine.

The ends:

- #51, #52, #61, #62: merged in the app (MERGE? → Merge now).
- #63: merged on GitHub outside the app.
- #70: its issue closed on GitHub, its PR left open.

Then the spec checks:

1. No process is left that the run started: no fake Worker session, no process whose working folder is in a worktree
   or in a removed folder, and no Check run (from `/proc`, against a list taken before the run).
2. No `.claude/worktrees/*` folder is left in the clone.
3. After an engine restart, the sweep's report on Settings › Machines › Resources shows no leftover, no unnamed item,
   no session, no worktree and no process for this machine.

Each Item's last line is `cleaned up gh-<n>`. Both runs passed (6 of 6, 54 s each). The numbers of the second run:

| | disk used | disk free | memory used | memory available |
| --- | --- | --- | --- | --- |
| before | 59.5 MB | 7919.9 MB | 5109.8 MB | 10849.0 MB |
| after | 61.4 MB | 7918.0 MB | 5693.8 MB | 10264.9 MB |

The disk is the run's own temporary filesystem: the 1.9 MB are the store, the logs and the clone's git objects. The
memory "after" is read while the app still runs (its window, engine and helper): the 0.6 GB go with it, and after the
run no process of it is left and no temporary folder remains.

## What the check found

The first runs failed for #63 and #70: `could not clean up gh-<n>: the commits past 000000000000 did not read`. The
worktree and the session stayed, and the record stayed open. The fake GitHub opens each PR on a made-up head commit.
Before an end outside the app, the engine had not yet read a head that exists in the worktree. The clean up reads the
commits past the PR's head, to find unpushed work. It cannot read past a commit that is not in the worktree, so it
keeps everything. That is the safe choice. The spec now moves each PR's head to the worktree's commit and waits until
the engine has read it, as a real push leaves it.

The same can happen for real: someone pushes to the PR's branch on GitHub, for example with "Update branch", and the
Item then ends outside the app before Jarvis has fetched that commit. The worktree then stays, and its record stays
open. Today the sweep reports it, and it does not stay hidden: it shows as a leftover once the record is 10 minutes
old. A follow-up should fetch the branch before that read, so this end also cleans up.

## Still open

- Task 16 (the sweep removes what the record names) ships one release after this one, when the maintainer says go.
- The parked follow-ups in `progress.md`, and the fetch before the unpushed-work read above.
