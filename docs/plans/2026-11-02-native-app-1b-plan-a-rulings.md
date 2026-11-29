# Phase 1b, Plan A: rulings made during execution

During Plan A (`2026-11-01-native-app-1b-plan-a.md`) the controller decided every open question instead of stopping to ask, and recorded each with what it costs if wrong. The working ledger was scratch and goes when Plan A closes, so the list is kept here. No organisation or repository names.

## The ones that change what you see or how it works

- **Hosts are a settings list** (D1, Rulings T4c, T13a): Settings › Hosts lists each host with its paths, logins and clone folders; WSL is a host kind, and the Setup view and WSL mode are gone.
- **GitHub and host notices** (Rulings P2, T13b): "GitHub rate-limited until hh:mm", "GitHub unreachable since hh:mm", and the first unreachable host take the banner's notice place (narrowed to the hosts a waiting rating needs in Plan B).
- **The write guard** (D14): a `--dev --write-guard` engine never sends a mutation; the acceptance on the real board ran with it and moved no card.
- **Board order** (Ruling T12a): Items keep dispatch order in the store and the snapshot, as `board-read.mjs` writes them.
- **Priorities** (Ruling T9a; the user, 2026-11-02): the real ICU collator orders them as `localeCompare` does, so an Item with no priority still sorts before P0, as the script does (phase 3c item 14 changes that).
- **Plan A's stop** (Rulings P3, T12b): a Run commits its board and stops in one commit, with the note "ratings come in Plan B".
- **A start at launch waits for the hosts** (Rulings T12c, F-a): no false "GitHub unreachable"; "no host has a logged-in gh … or Rescan in Settings, Hosts" only once every host has reported (a retrying host is Plan B's first task, Ruling F-c).
- **Clone folders** (Ruling C1, amended): a folder reached under two names (case-insensitive file systems) is listed once; Unix compares `(dev, ino)`, Windows `canonicalize`.

## What Plan B must carry

- **First task (Ruling F-c):** a host that was logged in and is retrying counts as settling, so a start waits instead of failing with "no host has a logged-in gh"; a start nudges down hosts with a rescan; one timeout over the helper's whole `auth` reply, well under the 60 s scan budget.
- **Issue #14 (spec, "Parked Items"):** a clarify answer parks its Item with no GitHub write; an On Hold the user did not choose is a Question naming the blocker.
- **Answers:** Plan B's first answer-reading task takes the On Hold "Continue?" answers Plan A only asks (Ruling P6).
- **A start while a Run waits** at the gate is refused like one that works (Ruling T11a).
- **GitHub limit lifts by itself** at the reset (the poller's probe, or a timer); today it lifts only when a call observes it.
- **The host notice** narrows to hosts a waiting rating needs (Ruling T13b).
- **Rater:** a size check before a request line over 32 MiB is sent; the stdin writer task joins the call's task set.
- **Polling:** a page cap on the GraphQL paging loops; ETag memory keyed on the exact URL the probe builds.
- **Question ids** count every id the Run used, not only the live ones, once ratings carry over.
- **The no-clone row's `next`** gains the hint "add a clone folder in Settings, Hosts".

## Deferred minors, triaged by the final review

Each minor the task reviews deferred, with where it lands. MUST-FIX-NOW lines were fixed in the final wave (`cc2a536..ed83f65`).

| Ledger line | Verdict |
| --- | --- |
| T1 scopeErrors negatives/>u32 | OK-TO-DEFER, 3c (matches `scope.js`) |
| T1 LineReader `\r` doc; module map `lines`; not-UTF-8 message codec; lines.rs doc "log" | OK-TO-DEFER, 3c (docs) |
| T2 macOS case-insensitive dedupe | OK-TO-DEFER, Mac acceptance line (C1 fixed the rule) |
| T2 `repo_of_url` accepts `.`/`..` halves | OK-TO-DEFER, Plan B (refuse before a path is built from it) |
| T2 `cfg(not(unix))` probe untested; relative PATH entries dropped; `CloneEntry.path` PathBuf | OK-TO-DEFER, phase 4 / 3c |
| T2b canonicalize-vs-dev,ino seen-set; Windows canonicalize drops a root | OK-TO-DEFER, phase 4 |
| T3 stdin-writer bare spawn | OK-TO-DEFER, Plan B (rating is the first stdin user) |
| T3 Windows job object compile-only; pre-assignment grandchild | OK-TO-DEFER, phase 4 |
| T4 >32 MiB line hangs the call | OK-TO-DEFER, **Plan B rater task, required** (M9) |
| T4 helper stderr at warn; ssh text twice; kill test `since`; ExecStream doc; clone_of flip | OK-TO-DEFER, 3c (flip closed by T12b's scan wait) |
| T5 stale events after same-name restart | OK-TO-DEFER, 3c (M8) |
| T5 reorder-keeps-helper test; rescan during back-off raises it; stdout bound; `advance` Commit; doc line; migration test mirror; removal test; reader panic hang; host/mod.rs size | OK-TO-DEFER, 3c |
| T6 `relaunch` | **MUST-FIX-NOW** (I4) |
| T6 real-WSL ignored test | OK-TO-DEFER, phase 4 |
| T6 wdio comment; hud.ts doc; linux_helper plumbing test | OK-TO-DEFER, 3c |
| T7 testkit list (io::Result, 413 headers, setReset, mutations() order…); skill row | OK-TO-DEFER, Plan B (the polling tests will touch the fake) |
| T8 lane.failures counts header waits; resource header unused; malformed token; token fetch timeout | OK-TO-DEFER, Plan B (poller) |
| T8 T8a rebuild wait untested; T8d boundary; test at stdio::run | OK-TO-DEFER, Plan B |
| T9 `~` before P0 | **ask the user now** (decision, not code) |
| T9 js_number edges; board.rs size; locale note; closed-blockers why literal | OK-TO-DEFER, 3c |
| T10 null epic sub-issue nodes | **MUST-FIX-NOW** (I2) |
| T10 page cap | OK-TO-DEFER, Plan B (M2) |
| T10 milestone/label REST-vs-search; foreign-repo hits; debug_assert spacing; stale etag body; 304 clone; Wait Display; missing tests | OK-TO-DEFER, Plan B / 3c |
| T11 silent return on queue upgrade | OK-TO-DEFER, Plan B (one `warn!`) |
| T11 doc, cycle, pub mod, missing unit tests, skill row | OK-TO-DEFER, 3c |
| T12 double parse; abort mid-hold no line; question id counts live only | OK-TO-DEFER, Plan B (ids must widen with carry-over) |
| T12 launch test flake | **MUST-FIX-NOW** (I3) |
| T12 two lock turns | OK-TO-DEFER, 3c |
| T13 Cancel sends a blurred field; rescan clears reasons; out-of-date without version | OK-TO-DEFER, 3c |
| T13 refusal clears unrelated pending lists; no-op edits send | OK-TO-DEFER, 3c (refusals need a list the UI cannot build) |
| T14 fake leaks on bad start; "not served" noise | OK-TO-DEFER, Plan B (first harness touch); the noise is one `skip *.gh.json` line |
| T14 `--dev` twice; CLONED on the scenario; weak gh-login assert; `.panel-status` hook; stub gh twice; hand-built store | OK-TO-DEFER, 3c |
| T15 default profile from tree vs build | OK-TO-DEFER, acceptance doc note |
| T15 ghLogin timeout can print the login; GH_CONFIG_DIR reaches fake runs | OK-TO-DEFER, 3c (a login is not a secret; fake mode ignores it) |

## Every ruling, as recorded

- Ruling C1 (amended): `default_roots` drops a root that is the same folder as an earlier one; Unix compares `(dev, ino)`, Windows `canonicalize` (which keeps the given spelling on Linux and macOS) — cost if wrong: none.

- Ruling P1: snapshot carries hostCandidates (Windows WSL distros) for "Add WSL distro" — the spec names the button but no frame — cost if wrong: one snapshot field to drop.
- Ruling P2 (revised, Fable C1): hosts/github state changes raise rev and publish a snapshot without writing store.json — the UI drops a snapshot whose rev did not rise — cost if wrong: saved rev lags published rev, reset by a new generation anyway.
- Ruling P6: first-draft Task 11 split into Task 11 (Runs in the actor) and Task 12 (board read); the On Hold confirm is only asked in Plan A — cost if wrong: none.
- Ruling P3: Plan A's Run stops after its first commit with note "ratings come in Plan B" — cost if wrong: one note text.
- Ruling P4: JS side of port cases runs via existing exports from tests under fixtures/ — src/ and scripts/ stay byte-identical — cost if wrong: none.
- Ruling P5: fake-github dispatches GraphQL on operationName — cost if wrong: none.
- Ruling F1: `RunOutcome::Board` carries `BoardRead { rows: Vec<Row>, iteration: Option<String>, workflows: BTreeMap<RepoName, ResolvedWorkflow>, board: Option<BoardIds> }`, defined in Task 11 as a type Task 12 fills, and `run_rules::apply` turns it into `first_state` — the plan named a type no task defines — cost if wrong: one rename.
- Ruling F2: Task 11's seam is a `run::Runner` trait injected through `serve`'s options (the real runner by default); `engine/tests/run_actor.rs` calls the lib's `serve` with a scripted runner over in-memory pipes. No flag, nothing in a release path — cfg(test) does not reach integration tests and a flag would be a debug seam — cost if wrong: one trait.
- Ruling F3: Task 4 copies the WSL logic and its tests into the engine and leaves the shell's copy for Task 6 to delete, so every commit builds — cost if wrong: two copies for two tasks.
- Ruling T1a: amend the interface to `Line::NotUtf8(Vec<u8>)`; the supervisor's stderr path decodes lossily into the tail, stdout and the engine ignore the bytes; a supervisor test pins it — the plan's payload-less variant lost crash diagnostics the old code kept — cost if wrong: one Vec in a rare path.
- Ruling T2a: the WSLInterop check that computes `in_wsl` belongs to Task 3's Probe handler (no task named it) — carried in Task 3's dispatch — cost if wrong: none.
- Ruling T2b: a clone whose path is not UTF-8 is skipped by the scan (with a debug log), as the JS effectively does, so one such folder cannot break Task 3's serialized Clones reply — taken in Task 2's fix round — cost if wrong: such a clone is invisible.
- Ruling T3a: cancel, timeout and helper exit send SIGTERM to the call's process group, wait 5 s, then SIGKILL the group (Unix). The Exit frame reports how it ended. Rejected: walking the descendant tree (/proc on Linux, libproc on macOS: two platform paths for one rule) — cost if wrong: a claude hung past the grace leaves its tool shells running; recorded in the spec's verification claims.
- Ruling T3b: once the leader exits on TERM, the rest of the group gets KILL at once (not after the full grace) — the leader (claude) owns its children's cleanup and has had its TERM; polling group emptiness adds a platform path — cost if wrong: an in-group child gets no cleanup time after its parent exited.
- Ruling T3c: Error frames keep `id: Option<String>` (null for an unparseable line); a refused duplicate id is answered with `id: null` and the duplicate id in the message, and the duplicate check spans every in-flight id (exec, probe, auth, clones, token) — so a client routing by id never ends the running call — Task 4 must accept `id: null` — cost if wrong: none.
- Ruling T4a: HostState's wire tag stays kebab-case (`out-of-date`), matching EngineState (relay.rs:45); the spec's `outOfDate` is wording — cost if wrong: one rename.
- Ruling T4b: three Task 4 robustness minors are carried into Task 5, which reworks the supervisor for host.rescan/hosts.set anyway: (1) a timeout on the probe+scan phase after hello, mapped to Unreachable; (2) `failures` resets only after a host stayed Ok for 60 s, so a helper that dies right after connecting backs off instead of cycling every 5 s (spec anti-goal: no retry storm); (3) ExecStream's Drop removes and cancels a still-routed call even after a bad `out` frame — cost if wrong: a slightly larger Task 5.
- Ruling T4c (forward seams for Task 5): a per-supervisor command channel for rescan and settings changes; `hosts.set` diffs the list (keep helpers of unchanged hosts, start new, stop removed, restart changed); the helper's `Clones` reply grows `roots: [{path, found}]` (the controller cannot stat a WSL path) so HostView.cloneRoots has a source; `hasClaude` for hostCandidates copies the shell's `has_claude` (F3 pattern); `hosts.set` refuses a distro that is empty or starts with `-`.
- Ruling C1: reopen Task 2 as a fix (Task 2b): default_roots drops a root whose canonical path equals an earlier one (same folder on a case-insensitive FS); the test stops depending on the FS's case rule. Mac is the primary target, so this is a real defect, not a test artefact — cost if wrong: none.
- Ruling T7a: carried into Task 8: `next_status` gains response headers (or `next_secondary_limit` a status) so a 429 with retry-after can be served; Task 8's write-guard test asserts `requests()` holds no POST /graphql mutation, not only `mutations()` — cost if wrong: none.
- Ruling T7b: carried into Task 10: fix testkit/src/github.rs's contract table (`repositoryOwner(login:) { ... on ProjectV2Owner { projectV2(number:) … } }` — RepositoryOwner has no projectV2), add the missing-view (`view: null`) and >50-sub-issues (`hasNextPage: true`) envelopes, and REST response headers if paging needs `Link` — cost if wrong: none.
- Ruling T8a: a failed GithubClient::new must not stop the engine: serve starts with github `unreachable {since, reason}` and retries on the back-off (spec §2 "visible, not fatal"; anti-goal: one state, not a crash) — given to the reviewer as a requirement — cost if wrong: none.
- Ruling T8b: the 16 min cap on the doubling back-off is accepted — §2 sets no cap and an unbounded doubling would leave GitHub silent for hours after a long outage — cost if wrong: one constant.
- Ruling T8c: poll_interval = max(60 s, min(formula, reset − now)); `may_send(Probe)` requires `remaining − probe_cost ≥ reserve` — the spec's own formula broke binding 5 ("resumes after the reset") at the edge — cost if wrong: none.
- Ruling T8d: a 403/429 whose reset is at or before now is treated as no reset (doubling wait) — stale header or skew — cost if wrong: none.
- Ruling T9a: use the real collator (`icu_collator` with compiled root data, checked with context7), delete the hand-written ICU_ASCII/collation_key, and pin emoji-mixed and accented cases in order.json (run by JS too). Record the release binary's size before and after in the report — an approximation of a standard is a second thing to maintain; the cost is binary size, measured — cost if wrong: a larger binary.
- Ruling T10a (carried into Task 12): a board whose Status field is missing or has no option named the hold word gets no move; the Item's history says "cannot move to <hold>: the board has no such Status" once — never index options[..] — cost if wrong: none.
- Ruling T11a (for Plan B, noted now): a `start` while a Run is `waiting` is refused like `working` (take the doc with note "a Run is active: stop it first"), following SKILL.md's "a run is working" branch; `booting` stays replaceable (Review Focus 4) — cost if wrong: one rule.
- Ruling T11b (carried into Task 12): every Run write sets nextWake as Start step 1 says (next probe, or the rate-limit reset when later) — first_state's fixed now+30 min is replaced by the rule — cost if wrong: none.
- Ruling T12a: option A — `HudState.items` becomes an insertion-ordered `IndexMap` (serde + ts-rs support checked with context7); first_state inserts in row order; dev.apply's Value merge may re-sort (dev seam, accepted). Rejected B (an engine-only run.order: a second source of order) and C (drops Board exact's order clause) — cost if wrong: one map type.
- Ruling T12b: the implementer's choices 1–9 are accepted as written in task-12-report.md: one-commit Plan A stop; Wait(Limited{until}) waits for ok or until (≥1 s), Wait(Unreachable) retries at once on the client's lane back-off; a move needs a Workflow with `board`; Status words per Item's Workflow (BoardContext.status becomes a per-repo lookup); history lines as listed; the confirm's fields and `next`; the actor raises notify for each Question a Run commit adds; Wake{now, github, poll} into take/apply; Runner gets the ProfileBook; clones bound after every live host scanned once, ≤10 s, on a watch — cost if wrong: small reshapes in Plan B.
- Ruling T12c: before the first read, the runner waits on a watch (bounded, 10 s, as the clone wait) for a GitHub host whose gh is logged in; a start sent at launch then reads at once instead of waiting a 60 s back-off with a false "unreachable" notice — given to the reviewer as a requirement — cost if wrong: none.
- Ruling T12d: the +3.2 MB binary growth (ICU collator + board read code) is accepted — measured, the real collator was the rejected-approximation trade-off — cost if wrong: a larger download.
- Ruling T13a: HostView gains `settings: HostSettings` (the stored claude/gh overrides and clone roots); the Hosts section edits settings and uses the scan's cloneRoots[].found only for 'not found'. engine/src/protocol (to_wire + test) and the ts-rs regen join Task 13's files. Rejected: a UI-side copy of the last sent list (lost on reload/restart) — cost if wrong: none.
- Ruling C2: a CI fix after Task 13: the ubuntu (and e2e-app) jobs build without debug info (`CARGO_PROFILE_DEV_DEBUG: 0`, `CARGO_PROFILE_TEST_DEBUG: 0` env), measured with `du -sh target` in the log; rejected: deleting runner toolchains to make room (works around the growth instead of removing it) — cost if wrong: worse backtraces in CI logs.
- Ruling T13b: the host notice shows the first unreachable host in order (the snapshot does not say which host a waiting rating needs; Plan A has no ratings); Plan B narrows it to hosts a waiting rating needs — cost if wrong: a notice on the start screen for an unreachable host.
- Ruling C2b: the CI disk fix (Ruling C2) goes into Task 14, which edits app.yml anyway (one file, one dispatch) — cost if wrong: none.
- Ruling A1: in real mode only, the acceptance scenario passes GH_CONFIG_DIR = the user's own gh config dir, resolved from the harness's environment before isolation (GH_CONFIG_DIR, else $XDG_CONFIG_HOME/gh, else ~/.config/gh); fake mode unchanged; the login-wait failure message shows the host's gh fact. Rejected: dropping the XDG isolation (the app's own data must stay isolated) — cost if wrong: none.
- Ruling I14a: Plan A's final fix wave adds an engine test that an On Hold proposal without an open blocker issue is never a write (blocked for another reason — no local clone, In Review without PR, unreadable — moves nothing); the clarify/park rules and the HUD state are Plan B (they need answer reading) — cost if wrong: none.
- Ruling F-a: the fix wave takes I1 (login wait: wait while any host is still settling, bounded by the supervisor's own hello+scan bounds; NO_GH only once every host reported and none is logged in; a start asks not-logged-in hosts to re-read logins first; read_logins before the scan), I2 (epic null nodes), I3 (launch-test precondition gated on a marker), I4 (delete relaunch), I14a (no On Hold write without an open blocker), M3 (doc), M4 (drop gh auth status --active), M10 (--dev once) — one fix dispatch, one scoped re-review.
- Ruling F-b: T13b stands for Plan A (Windows-only in practice: a stale WSL distro); Plan B's plan must narrow the host notice to hosts a waiting rating needs (recorded as a Plan B requirement) — cost if wrong: a stale banner on Windows until Plan B.
- Ruling F-c (residual adjudication, no second fix wave per the skill): I1's remaining half is load-bearing for Plan B (ratings reuse the host wait), so it becomes Plan B's first task: a host with a kept gh login, not OutOfDate, whose supervisor still runs, counts as Settling while Unreachable; a start nudges down hosts with Rescan; plus one timeout over the whole auth reply well under the 60 s scan budget (new Minor 1). Test shape: engine/tests/host.rs answers_then_exits + a hanging fake (which also tests ed83f65). The never-reported WSL cold boot stays NO_GH, carried with M1 to 3c — cost if wrong: a start during a host blip fails with a misleading NO_GH until Plan B's first task.
