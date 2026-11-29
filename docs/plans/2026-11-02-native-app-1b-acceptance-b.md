# Native app 1b, Plan B: acceptance (Task 15)

**Result (2026-11-03): PASS.** One Run on the user's real project view, capped at 3 ratings, committed the board that `board-read.mjs` reads before and after it (140 Items), rated 3 Items with valid ratings, gave every other Todo Item the cap line, asked the gate with the Todo Items in order, and stopped at the gate's No with "Workers start from phase 2". The write guard held every On Hold move.

Outcomes of Task 15 in `2026-11-02-native-app-1b-plan-b.md`, for Done-when's Board exact, Ratings close and the gate (`docs/design/2026-11-01-native-app-1b-design.md`). Automated lines cite their tests. This record names no organisation, repository or profile: the scope lives in the untracked `e2e-app/acceptance.local.json`, and the report that names them lives in the gitignored `target/acceptance/run.md`.

## What runs

`e2e-app/specs/acceptance.e2e.mjs` (Ruling B16: one Run for Board exact, Ratings close and the gate) drives the debug app with a fresh data folder, the engine under `--dev --write-guard` against api.github.com, the user's own `gh` and `claude` on the local host. It:

1. fails before any read unless the engine's log shows `write_guard=true`;
2. imports the profiles through Settings (the engine checks each one) and runs `scripts/board-read.mjs` (before);
3. starts the Run from the start screen with Max ratings from `acceptance.local.json` (default 3), and checks the field's value before the submit and the start doc's `maxRatings` after it;
4. waits for the gate, runs `board-read.mjs` again (after), checks the board, the ratings and the gate's plan, answers No, and checks the stop;
5. writes `target/acceptance/run.md` (a partial one on an early failure, with the rating calls' costs).

**Pass rule:**

- **Board exact:** the Items (id, Class, order) and `run.workflows` equal either read; a Class whose rating failed is not compared and is listed (Ruling B-T15b).
- **Ratings close:** at most `maxRatings` Items carry a rating, and rated plus failed ≤ the cap with `run.ratingsUsed` ≤ the cap. Each rating has a Tier from the three words, a Track from its Workflow's `tracks`, a non-empty TLDR, `https` links with a label, and ≤ 4 Questions of ≤ 3 options. Every unrated Todo Item has the cap line. A rated Todo Item is required on the fakes only, since on a real view In Review and Resume Items rate first (Ruling B-T15b).
- **Gate:** its draft lists the Todo Items in order, and No stops the Run with the phase 2 note.
- **Write guard:** the start-up line; one "write guard: the mutation was not sent" line per "would move to" history line, zero allowed (exactly 2 on the fakes); no card really moved (Ruling B-T15a).

Command (the controller; needs `target/debug/jarvis-shell` from `tauri build --debug --no-bundle`, which `cargo test --workspace` overwrites, and `target/debug/fake-github`/`fake-claude`):

```
JARVIS_ACCEPTANCE=1 xvfb-run --auto-servernum npm --prefix e2e-app test -- --spec specs/acceptance.e2e.mjs
```

## Outcomes

- **Proved on the fakes** (2026-11-02, Task 15 Step 1): `JARVIS_ACCEPTANCE=fake` at Max ratings 4 (Ruling B-T14c: 19, 22, 20 and 17 rate; 17 is the Todo with Questions; api-5 gets the cap line; 15 and 16 give the two held moves). Each check fails when its input is broken on purpose: cap 3, a hold word the board lacks, a profile with no tracks, an absent `ratingsUsed`.
- **The real view: pass**, 2026-11-03 00:40 (local), on this PC (WSL2, Linux, the local host), at commit 7e51453, Claude Code 2.1.316, 1 min 37 s:
  - Board exact: 140 Items at the gate, equal to the read before and the read after; no rating failed.
  - Ratings close: 3 Items rated, all three In Review. 13 Todo Items carry "not rated: the Run's rating cap is reached".
  - The gate: `run-1`'s draft lists the 13 Todo Items in order with the cap line. No is taken with "Workers start from phase 2", and the Run is stopped.
  - Write guard: 3 "would move to On Hold" lines, 3 held `MoveStatus` lines, and the start-up line. No card moved.
- **Rating calls** (from the engine's "a rating call ended" lines; the line names no Item, so costs are per call, Ruling B-T15b): 3 calls of `claude -p --model opus`, no retry. Costs $0.142, $0.288 and $0.371 ($0.80 in all).
- **Judged by eye:** per the user's instruction (2026-11-03), a Fable agent at effort high judged the TLDRs and Questions in `run.md` in the user's place. It spot-checked the evidence against the local clones. The user can overrule it. Verdicts:
  - Rating 1: accept with notes (two doc paths given at the root rather than under `.claude/architecture/`).
  - Rating 2: accept with notes (one track reason misstates its cause, see below; one Question is borderline padding).
  - Rating 3: accept. Every cited `file:line` checked was real and said what the rating claims.
  - **Overall: accept.**
- **Ruling T15's note:** the script reads the default profile from the tree and the engine from its build; at 7e51453 the two are the same file, and the read matched.

## Found by the judgment (follow-ups, not failures)

1. **The Workflow's worker skill never reaches the rater.** In all three calls the rater's `Glob` for the profile's named skill was denied (the rater is confined to the clone, and the skill is not in it). One track reason then said the skill "does not exist" and fell back to the default rule. The fix is to give the rater the skill's track rule and question step in the prompt, or "none" when it cannot be read.
2. **In Review or Resume Items with a linked PR:** the rater cannot see the PR, so it asks "before the first edit" Questions that the branch may already settle. The fix is to give it the PR's description or changed files, and ask only what the PR leaves open.
3. **The TLDR's "done means" sentence:** two of the three TLDRs describe the scope without an explicit acceptance sentence. The fix is to require one in the prompt's rules.

## Open

- **Verification claim 1 on the Mac**, and the `aarch64-apple-darwin` clippy for the `cfg(unix)` code of Tasks 3, 7, 10, 11 and 12. This PC has no macOS toolchain, and no per-push job runs them on macOS: **pass, 2026-11-03**. Run 41592224486's dispatch-only `macos` job on jarvis-mac-1 (Apple Silicon, Rust 1.99.1) ran at 8ab9d21. `cargo clippy --workspace --all-targets --all-features --target aarch64-apple-darwin --locked -- -D warnings` was clean, and `closing_stdin_kills_running_calls_and_their_grandchildren` passed (1 passed). The first dispatch (run 41555747889) failed before any build because the runner service's PATH had no `rustup`; the fix was made on the runner, not in the workflow.
