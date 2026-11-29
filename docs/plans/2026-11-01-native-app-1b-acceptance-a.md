# Native app 1b, Plan A: acceptance (Task 15)

**Result (2026-11-02): PASS.** The engine's first commit equals board-read both before and after the Run: 137 Items, the same ids, Classes and order, and the same Workflow per repository. The write guard stopped every On Hold move.

Outcomes of Task 15 in `2026-11-01-native-app-1b-plan-a.md`, for Done-when 2's Board exact (`docs/design/2026-11-01-native-app-1b-design.md`). Automated lines cite their tests and are not checked by hand again. This record names no organisation, repository or profile: the scope lives in the untracked `e2e-app/acceptance.local.json`, and the report that names the repositories lives in the gitignored `target/acceptance/`.

## Board exact on the user's real project view (this PC, Linux)

What runs: `e2e-app/specs/acceptance-board.e2e.mjs` drives the debug app (WebdriverIO and tauri-driver on WebKitGTK) with a fresh data folder. Its scenario (`e2e-app/scenarios.mjs`, `acceptance-board`) has these parts:

- the engine runs with `--dev --write-guard` against api.github.com, so no card moves;
- the one local host uses the user's own `gh` from PATH, and the clone roots come from `acceptance.local.json` (default `~/Repositories`). The app's `XDG_CONFIG_HOME` is a temp folder, so the scenario passes `GH_CONFIG_DIR` (the harness's `GH_CONFIG_DIR`, else `$XDG_CONFIG_HOME/gh`, else `~/.config/gh`) to the app and to board-read, which then use one login (Ruling A1);
- the store starts with no profiles: the spec imports them (step 2).

The spec then takes these steps:

1. Reads "me": the local host's gh login, as the Hosts section in Settings shows it once the host is connected. It fails before any read unless the engine's log shows `github dev seams … write_guard=true`.
2. Imports each profile `scripts/board-read.mjs` reads (`profiles/*.json`, without `default.json`) through Settings › Profiles › Import, so the engine checks each one as it checks the user's own import. A refused profile fails the run, naming the file and the engine's reasons, never its contents. `store.json` must then hold exactly the imported names.
3. Writes the start file (`{scope, toggles: {}}`) and a profiles folder from `store.json`'s profiles plus `profiles/default.json` to a temp folder.
4. Runs `node scripts/board-read.mjs --start <tmp>/start.json --profiles <tmp>/profiles --me <login> --state-out target/acceptance/board-read-before.json`. It runs with `JARVIS_CLONE_ROOTS` set to the host's clone roots and `LANG=C.UTF-8` (`localeCompare` orders the priorities).
5. Fails early, naming each one, when a repository of the scope has no clone under those roots.
6. Starts the Run from the start screen with the scope's line, checks that the start doc holds the file's scope, and waits for Plan A's stop ("ratings come in Plan B").
7. Runs the script again, to `board-read-after.json`.
8. Writes `target/acceptance/board.md`: the result, each read's differences, the three boards side by side, and the write guard's evidence (each Item's move line and the engine's guard log lines, `RUST_LOG=jarvis_engine=info`). The run fails if a card really moved ("moved to …").

**Pass rule:** the committed Items (id, Class, order: `hud.items` in dispatch order) and `hud.run.workflows` of `store.json` equal those of the before read or the after read exactly. A card that moves between the reads can then fail the run only when it moves twice.

Command (the controller, not a subagent; needs `target/debug/jarvis-shell` and `target/debug/fake-github`):

```
JARVIS_ACCEPTANCE=1 xvfb-run --auto-servernum npm --prefix e2e-app test -- --spec specs/acceptance-board.e2e.mjs
```

On a PC without `WebKitWebDriver` on PATH, add `JARVIS_NATIVE_DRIVER=<the unpacked binary>`.

- **The spec proved on the fake** (2026-11-02, Task 15): with `JARVIS_ACCEPTANCE=fake`, the scope is `e2e-app/acceptance.local.example.json` (acme/7, view 2), at the fake GitHub. The profiles it imports are the test profiles plus an `acme/*` profile with an On Hold word. The real `board-read.mjs` runs both times, with a `gh` that answers from the fake's recordings (`e2e-app/fixture-gh.mjs`). Pass: 16 Items and both Workflows (the `acme/*` profile) are equal to both reads. Two "would move to On Hold" lines appear, with two "write guard: the mutation was not sent" log lines. Each of these fails it: a wrong "me" (a Class differs), a reversed order and a missing clone (each with a readable `board.md`); a run without `--write-guard` (stopped before any read, as the log lacks `write_guard=true`); and a second `acme/*` profile in the import, refused as "two profiles match acme/*: acme-board and acme-twin". A second test, on the fake only, asserts that refusal.
- **The real view:** pass, 2026-11-02, on this PC (WSL2, Linux, the local host). Before: 137 Items; after: 137 Items; the engine matched both. Report: `target/acceptance/board.md` on this PC. The view's 8 repositories were shallow-cloned under the local host's clone root first. A first attempt stopped before any read: the harness's isolated `XDG_CONFIG_HOME` hid the user's `gh` login from the app; fixed by passing `GH_CONFIG_DIR` in real mode (Ruling A1).
- **The write guard held:** `board.md`'s "Write guard" section shows 3 "would move to On Hold" history lines, 3 matching "write guard: the mutation was not sent" log lines (its "guard log lines (4)" count includes the engine's `write_guard=true` start-up line), and no "moved" line. On GitHub the board is unchanged: checked, board-read's read after the Run equals its read before.

## Open

- **Verification claim 2, the real half:** the `MoveStatus` mutation on a real test project the user names (its fake half passed: Tasks 8, 10 and 12, see the spec's Verification claims). Pass, 2026-11-02: on a private test project of the user's personal account, `engine/tests/github_real.rs` (ignored, run by hand) moved a draft card Todo → On Hold → Todo through the engine's `move_status`, read the Status back after each move, and saw `Moved` both times.
- **Verification claim 1 on the Mac:** `cargo test -p jarvis-engine --test helper closing_stdin_kills_running_calls_and_their_grandchildren` on Apple silicon. No per-push job runs `cargo test` on macOS: **pass, 2026-11-03** (run 41592224486, the dispatch-only `macos` job, at 8ab9d21; recorded in `2026-11-02-native-app-1b-acceptance-b.md`).
