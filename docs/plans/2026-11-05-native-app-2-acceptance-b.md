# Native app phase 2, Plan 2B: acceptance

Outcomes of `2026-11-05-native-app-2-plan-b.md` for the spec's Done-when items 1, 2 and 5 (`docs/design/2026-11-03-native-app-2-design.md`). This record names no organisation, repository or PR number. The scope lives in the untracked `e2e-app/acceptance.local.json`, and the report that names them is the gitignored `target/acceptance/workers.md`.

## Task 11: the real Worker try (Done-when 2)

**Result (2026-11-05): PASS on the sixth try.** The controller ran it at the user's word ("Run it now"), after the weekly limit reset. The command was `DISABLE_AUTOUPDATER=1 JARVIS_ACCEPTANCE=workers … specs/acceptance-workers.e2e.mjs`, on Claude Code 2.1.318 on this PC (WSL2, Linux, the local host), with no write guard (the entry is `writable`). The private test repository held 3 small open issues and a tiny Node dev server. One issue was planted to need `npm install --save-exact left-pad`. The settings were Max ratings 3, Max starts 6 (Ruling 2B-U5) and Workers 1.

### What ran (try 6, 5 min 42 s)

- **Ratings:** 3 Opus ratings, all `sonnet/medium` on the standard track. One rating asked a `choice` Question before the gate, about the empty-name greeting, and the harness answered it with the recommendation.
- **The gate:** answered Yes on a 3-Item plan. Each Item ran as `claude --bg --name gh-<n> --worktree gh-<n> --model sonnet --effort medium --permission-mode auto`, one at a time, on ports 4301 to 4303.
- **Each Worker:**
  1. made the change and its tests;
  2. ran the checks and an Opus review;
  3. committed;
  4. served its commit on its port;
  5. ended its turn with `QA: <url> @ <sha>`.
- **QA:** the engine ran the QA author (Sonnet, `--json-schema`) and asked the `qa` Question, with plans of 3, 5 and 5 tests. The harness pressed every test PASS. The `qa:` lines reached each Worker (note "sent to gh-<n>").
- **PRs:** each Worker then pushed its branch and opened a PR that closes its issue, with a Manual QA section. It stopped its dev server and ended with `PR: <url>`.
- **The end state:** all 3 Items `in-review` with their PR numbers, and all 3 Workers `done`.
- **claude calls:** 6 (3 ratings, 3 QA authors), $0.21 in all.
- **The relay (D22, Ruling 2B-U6):** no prompt occurred. The auto mode stopped no Worker on any call, including the planted `npm install --save-exact left-pad`. Claim 13 fails, as the claims test of Task 1 found. So the relay of Done-when 2 is proven on the fakes only (`workers.e2e.mjs`, `run_workers.rs`), as the spec allows, and in default mode by claim 3 of the claims test (a real held call, Allowed by a stop and a resume under a new id).
- **Where the PRs landed:** each PR's head and base are the test repository, so no Worker pushed elsewhere. This answers the `.git/config` pushurl concern of the Task 10 review.
- **What the Run left on the host (D12):** the 3 worktrees `.claude/worktrees/gh-<n>` on their branches and the 3 `done` rows. The controller removed them, with the PRs, after the judgment.

### Judged by eye

A Fable agent at effort medium judged the 3 PRs in the user's place, read-only. The user can overrule it.

- **The health endpoint: good.** Exactly the route the issue asks for, with a test of status, type and body. Nothing extra.
- **Greet by name: good.** The named, missing, empty and HTML-escaped cases are tested, and the pre-gate answer (empty name falls back) is honoured. One small extra, the page's `charset=utf-8`, is justified in the body.
- **left-pad: good.** It is pinned exact, with no caret, and the new lock file agrees. `node_modules` is not committed. The only nit is npm reformatting the `engines` line.
- **Every PR:** each links its issue with `Closes #N` and carries a Manual QA section. The repository has no CI, so `npm test` passing is the Worker's claim.
- **Overall: accept.**

### What the five failed tries found

Each was fixed with a test before the next try.

1. **Try 1 (hung 2.5 h):** real `claude` 2.1.318 ended a Worker's turn and left its row `state: working, status: idle`. A booting session shows the same row. The engine read it as working, never read the tail, and the `QA:` card never came.
   - **Fix:** `Turn::Settled` and `TranscriptTail.ended`. The last message entry is an assistant entry whose `stop_reason` ends the turn.
   - **Commits:** e68f346 and 57d43ce, which made the fix also deliver a queued answer on a re-read, retry a failed tail read, and recognise every stop reason that ends a turn.
2. **Tries 2 and 3 (40 s each):** the HUD never loaded, because the debug shell was stale after the engine change. Rebuilding it with `cargo tauri build --debug --no-bundle` fixed it. Fact for the controller: rebuild the shell after any engine commit, before a real try.
3. **Try 4 (5 min):**
   - **Bug A:** a poll's board read gave the first issue as `todo` with no linked PR, two minutes after its Worker had opened one. Either GitHub's closing link lagged, or a cached row was reused. `carry()` let that read win, the Item went back to `todo`, and the dispatch started a second Worker in the same worktree.
   - **Fix:** within a Run, an in-review Item with its own Worker's PR keeps its class, Worker and PR over a `todo`, `resume` or `blocked` read. Only `done` and `skipped` end it. Commits 9011b4a and e442187; the board adoption of a settled row in 6de8a11 and f9f6768.
   - **Accepted trade-off:** a PR closed unmerged keeps its Item in review for the rest of that Run.
   - **The report:** it read the PR from the wrong field and crashed on a lost PR (4f7de3a).
4. **Try 5 (5 min, every Item to its PR):** the harness took the Question answered before the gate for a new one. Answered Questions stay in the store, and their answers are inbox docs (e410ff7).

## Done-when 1: CI

`workers.e2e.mjs` in full, on the fake GitHub and the fake `claude`:
- a Run past the gate's Yes;
- a permission prompt relayed (Allow and Deny);
- a QA round;
- a queued answer and a message delivered;
- the `PR:` line making the Item `in-review`.

It runs in the per-push `e2e-app` job, which passes on this branch.

## Done-when 5: the HUD's words reach the Worker

On the fakes:
- **answer:** `run_rules.rs` and `run_workers.rs` (Tasks 5 to 8), note "sent to gh-<n>";
- **approval:** "allowed" or "denied";
- **message:** "sent to", "queued", or a new Worker on the branch;
- the next result line in the Item's history, as "<name>: <line>" (Ruling 2B-P15).

For real: the try's `qa:` answers took the same delivery route, each with the note "sent to gh-<n>", and each Worker's next line (`PR:`) is in its Item's history.
