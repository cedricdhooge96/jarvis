# Native app phase 2, Plan 2A: acceptance

Outcomes of `2026-11-03-native-app-2-plan-a.md` for the spec's Done-when items (`docs/design/2026-11-03-native-app-2-design.md`). This record names no organisation, repository or profile; the scope lives in the untracked `e2e-app/acceptance.local.json`, and the report that names them lives in the gitignored `target/acceptance/run.md`.

## Task 4 Step 6: the rater gaps (Done-when 6)

**Result (2026-11-04): PASS.** Run by the controller at the user's word ("do rater gaps now"), before the weekly limit reset the plan named. Engine at 53795d7, Claude Code 2.1.317, this PC (WSL2, Linux, the local host), `--dev --write-guard`.

- **On the fakes:** `JARVIS_ACCEPTANCE=fake … specs/acceptance.e2e.mjs`: 2 passing.
- **On the user's real project view:** `JARVIS_ACCEPTANCE=1 …` the same spec, Max ratings 3, 1 min 25 s: 1 passing.
  - Board exact: 149 Items at the gate, equal to the board read before and after the Run; no rating failed.
  - The write guard held 3 On Hold moves (3 held `MoveStatus` lines); no card moved.
  - 3 Items rated, all three In Review with an open linked PR. The other 14 Todo Items carry the cap line. The gate's No stopped the Run.
  - Rating calls: 3 of `claude -p --model opus`, no retry, no permission denial. Costs $0.179, $0.116 and $0.224 ($0.52 in all; the 1b run cost $0.80, with a denied skill `Glob` in every call).
- **Judged by eye:** a Fable agent at effort high judged `run.md` in the user's place and spot-checked the PR facts with read-only `gh` and the clones. The user can overrule it.
  - Rating 1: accept. The TLDR takes the PR's settled points, the "Done when" mirrors the PR's own test checklist, and it asks no Question because the PR settles both open points (1b asked "before the first edit" Questions here).
  - Rating 2: accept with notes. The "Done when" lists the PR's checks, but not all of its "How to test" steps.
  - Rating 3: accept with notes. Its one Question is half settled by the PR's "fixes" line. Its TLDR calls a counterpart PR "planned" that is merged; that PR is only named in the linked PR's body, so the engine never read it.
  - **Gap (a), the skill's rules: closed.** The profile's worker skill is installed nowhere on this PC, so the rater got "none". No rating claims the skill is missing or invents its rules; the track reasons rest on the default rule or the Workflow's hand-off sentence.
  - **Gap (b), the PR's context: closed**, with the caveat below.
  - **Gap (c), "Done when": closed.** Each TLDR ends with a checkable criterion, not a restatement of the scope.
  - **Overall: accept.**

## Follow-ups from the judgment (not failures)

1. Resolve the PRs the linked PR's body names (a cross-repository counterpart above all), at least their state, so a TLDR does not call a merged PR "planned".
2. When the linked PR has a "How to test" checklist, the "Done when" carries it whole.
3. A "fixes <this issue>" line in the linked PR settles "may this close"; the rater then asks only the hand-off or ownership half.

## Task 18: the real Worker try (Done-when 3, part of 4)

**Result (2026-11-04): PASS on the fifth try.** Run by the controller at the user's word, before the weekly limit reset the plan named. `JARVIS_ACCEPTANCE=workers … specs/acceptance-workers.e2e.mjs`, Claude Code 2.1.318, this PC (WSL2, Linux, the local host), no write guard (the entry is `writable`, M9), a new private test repository with 3 small issues and a tiny Node dev server, Max ratings 1, Max starts 1. Report: the gitignored `target/acceptance/workers.md`.

- **What ran (try 5, 1 min 46 s):** one Opus rating ($0.058), the gate's Yes, one Sonnet Worker `claude --bg --name gh-1 --worktree gh-1 --model sonnet --effort medium --permission-mode auto` on port 4301. It added the endpoint and its test (7 lines, 2 files), ran the tests, curled the dev server, had an Opus review, committed under the clone's git identity, and ended with `QA: http://127.0.0.1:4301/health @ <sha>`. The engine made the Worker `blocked` "waits for the QA author (Plan 2B)" with no Question; the try's Skip stopped it (`state: done`).
- **What the Run left on the host (D12):** the worktree `.claude/worktrees/gh-1` on its branch, the commit not pushed, the stopped row. The controller removed them after the judgment.
- **Trust (Done-when 3):** try 2 asked "Trust <clone> for Workers?", Yes wrote the key in the user's `.claude.json`, and tries 3 to 5 asked nothing (the report's "Not asked: … already trusted"). With the e2e spec's trust ask and the Rust tests, this closes item 3.
- **Relaunch (Done-when 4):** on the fakes only, in `workers.e2e.mjs` (quit and relaunch while the Worker works; the engine adopts it and reads its `PR:` line). Not tried with a real Worker.

What the four failed tries found, each fixed with a test before the next:

1. A repository scope needs a filter: the example entry now carries `search: "is:open"` (d2f6690).
2. "no reviewer": the profile's only reviewer is the user, whom the fill drops. The user's ruling: a list left empty requests no reviewer (4e831bb).
3. `claude agents --json --all` lists an interactive session without an `id`, and one such row failed the whole list. A non-background row that does not parse is now dropped; a background row stays strict (96f74e2).
4. The Worker ended with its `QA:` line, but 2.1.318 shows an ended turn as `state: blocked`, `status: idle`, no `waitingFor`, and the engine asked an `attach` Question. A wait with no word and no pending call is now an ended turn (c52c6ab).
5. Try 4 also broke the user's `claude`: `--bg` starts one shared transient daemon that inherits the first caller's env, and under the session's temp `XDG_DATA_HOME` its updater installed itself there and repointed `~/.local/bin/claude` into a folder the session deleted. Reproduced by hand (relinked in 25 s; with `DISABLE_AUTOUPDATER=1`, not in 40 s). The real acceptance env sets it, and the try restores the link and fails when it changed (c52c6ab).

Costs: the ratings $0.10, $0.10, $0.04 and $0.06; the two Sonnet Workers' cost is not in the engine's log (a `--bg` session reports none).

**Judged by eye:** a Fable agent at effort high read the report, the worktree and the issue in the user's place: **pass with notes**. The change meets the issue and the rating's "Done when" (`npm test` 3 of 3 in the worktree; the commit is the `QA:` line's sha, never pushed). The report shows the cap, the gate, the argv, the `QA:` stub state, the skip and the stopped row in order (a 61 s Worker). Notes, for the final wave:

1. After the skip the Worker is `failed`, which `item.rs` documents as "ended without a result"; this one ended with `QA:`. Naming debt.
2. The report keeps only the after-row of the stop, not the `blocked` row before it.
3. No one opened the dev server's URL at the `QA:` state; "a person can open it" rests on the Worker's own `curl`. Plan 2B's QA round opens it.
4. The report's step label stays "the Worker's turn" after the skip, and its Questions list says "none" above the gate line.
5. The report is overwritten per try, so try 2's trust ask lives in this record only.
