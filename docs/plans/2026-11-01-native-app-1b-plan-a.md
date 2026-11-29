# Jarvis app 1b, Plan A: hosts and the board — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The engine runs every `claude`, `gh` and `git` call through a host (a launcher plus the `jarvis-engine host` helper), talks to GitHub through one rate-limit-aware client, and turns a `start` doc into a Run whose board (Items, Class, order, Workflows) equals `scripts/board-read.mjs` for the same scope. The shell's WSL mode and the Setup view are gone, and Settings has a Hosts section.

**Architecture:**
- The helper is the engine binary's `host` subcommand: JSON lines on stdio, one tool allow-list (`claude`, `gh`, `git`), one process group per `exec`. The controller (`serve`) starts one helper per host through a launcher (`local`: its own binary; `wsl`: `wsl.exe --exec`) and keeps it connected with back-off.
- The GitHub client lives in the controller: `reqwest` over HTTPS, the token from the GitHub host's `gh auth token`, a budget per resource, an interval derived from the measured probe cost, and one back-off state. A `testkit` crate serves a fake GitHub for engine tests and for `e2e-app`.
- The Run's I/O runs as tokio tasks that send results to the one store actor as messages; the actor applies each against the live store and drops results whose `run.id` is not current.

**Tech Stack:** As 1a (Rust 1.99.1, Tauri 2.12, React 19, TS strict, Vite 8, Tailwind v4, Vitest, Playwright, WebdriverIO for `e2e-app`). New in `engine/`: `reqwest` with a rustls TLS stack that builds for `x86_64-unknown-linux-musl` without OpenSSL or cmake, `tokio` features `process`, `time`, `net`. New crate `testkit/` (fake GitHub; Plan B adds the fake `claude`), not bundled.

**Spec:** `docs/design/2026-11-01-native-app-1b-design.md` ("§1" and the like point into it; D1–D15 are its Decisions). Plan A covers the spec's Plans section, "Plan A". `docs/design/2026-10-30-native-app-1a-design.md` and `docs/plans/2026-11-01-native-app-1a-plan-b-rulings.md` describe what exists; where this plan names an existing function or type, the code is the authority.

## Global Constraints

- **Branch and commits:** work on `feat/native-app`. Commit only named paths (`git commit -- <paths>`; the working tree is shared), with `git -c user.name=<author> -c user.email=<author's address> commit`, ending each message with the implementer's own `Co-Authored-By: <model its harness states> <noreply@anthropic.com>` and the session's `Claude-Session` trailer. Never force-push; never run `workflow_dispatch`.
- **Versions:** Rust pinned 1.99.1 (`rust-toolchain.toml`), `rust-version = "1.99"`; Node 24 LTS; `npm install --save-exact`; commit `Cargo.lock`. Look up every crate or npm API the repo does not use yet with context7 (`resolve-library-id`, then the docs tool) or in the crate source.
- **Untouched folders:** `src/`, `scripts/`, `skill/` stay byte-identical (live runs use them until phase 3). Root `npm test` passes after every task.
- **No organisation names anywhere** (code, ids, fixtures, docs, commit messages). Example data uses `acme`, `globex`, `acme-demo`, `reviewer-a`. Tests use `scripts/fixtures/profiles/`, never the user's `profiles/*.json`.
- **No shell strings.** Every process is an argv array. User free text (filters, labels, searches, titles) never goes on a command line; GraphQL takes it in `variables`, never in the query text.
- **Debug seams stay out of release builds:** `--dev`, `--github-url <url>` and `--write-guard` are engine flags that only a debug shell passes (`JARVIS_ENGINE_ARGS`, `shell/src/engine/launch.rs`). `npm --prefix ui run check:dist` passes, and its `MARKERS` gain every new dev-only UI name.
- **Engine rules** (the `jarvis-app` skill): `domain/` pure (no async, I/O, tracing); ids are newtypes; `thiserror` in the lib, `anyhow` only in `main`; no `unwrap`/`expect` outside tests; `#[expect(lint, reason)]`, never `#[allow]`; stdout of `serve` and `host` carries frames only.
- **UI rules:** `.claude/rules/ui-components.md`: primitives from `ui/src/components/ui/` only (a missing one is added there first, with test and README line), semantic colour tokens, Tailwind default scales, static class strings. Every new visible node is an `APP_ONLY` entry in `ui/parity/app-only.ts` with its reason; `npm --prefix ui run parity` stays green.
- **Gates per task touching `engine/` or `shell/`:** `$HOME/.cargo/bin/cargo fmt --check`; `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`; the same clippy with `--target aarch64-apple-darwin` when the task adds `cfg(target_os = "macos")` or `cfg(unix)` code paths that differ; `cargo test --workspace --all-features`; run `node shell/scripts/stage-engine.mjs` first. Per task touching `ui/`: `npm --prefix ui run check`, `e2e`, `parity`, `check:dist`. Every task: root `npm test`.
- **Skills.** Subagents inherit no skills. Every task's **Skills:** line names what its implementer loads before the first edit, by reading `.claude/skills/<name>/SKILL.md` when the Skill tool does not list it (Ruling 3b). `jarvis-app` comes first and wins where the others differ.
- **Protocol:** `PROTOCOL_VERSION` becomes `2` in Task 5. Helper protocol is version `1`, separate from it.

## Review Focus

1. **A host whose helper dies mid-call.** A `kill -9` of the helper while an `exec` runs: the controller fails that call with a host error, marks the host `unreachable since hh:mm`, retries on the back-off, and the next call works once it reconnects; the dead call's grandchild processes are gone. Pinned in Tasks 3 and 4.
2. **GitHub answers something other than JSON.** A `502` HTML page, an empty body, a GraphQL `errors` array with partial `data`, a `401` (expired token): no panic, the partial data is kept where the script keeps it, a `401` is the state `unreachable` with the reason "GitHub refused the token", one notice. Pinned in Tasks 8 and 10.
3. **A filter or label with quotes, `$`, backticks or a newline.** It reaches GitHub byte-for-byte in `variables` or a URL-encoded query parameter, and nothing is interpreted. Pinned in Task 10.
4. **A second `start` while a Run is booting.** The first Run's in-flight results are dropped (its `run.id` is stale) and only the second Run's board is committed. Pinned in Task 11.
5. **A clone folder that does not exist, is a file, or is a symlink loop.** The scan skips it without error and reports zero clones for that root; Settings shows the root with "not found". Pinned in Tasks 2 and 13.
6. **A snapshot that changes only `hosts` or `github`.** A host going unreachable or GitHub becoming rate-limited reaches the HUD at once, though no inbox doc or Run field changed. Pinned in Tasks 5 and 13.

## Carried from 1a

| Item | Resolved in |
| --- | --- |
| Plan B line 80: `settings_set` relaunching on every save | Task 6 (the shell's settings go) |
| Plan B line 80: the `/mnt/` PATH filter for `find_claude` | Task 2 (the helper's probe ignores `/mnt/` in WSL) |
| Plan B line 80: one shared line reader | Task 1 |
| Plan B line 80: `req_of` duplicate (supervisor and stub engine) | Task 6 |
| Plan B line 80: "retire windows" (supervisor `retire`, `shell/src/engine/supervisor.rs:316`) | Task 6 reads it and either fixes or records the item as obsolete with a reason |
| Spec "Known defects": `Scope.view` is `Option<String>` | Task 1 |

---

### Task 1: The scope's view number and one line reader

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design`, `implementing-domain-driven-design`.

**Files:**
- Modify: `engine/src/domain/run.rs` (`Scope::Project { view }`), `engine/src/stdio/reader.rs`, `shell/src/engine/supervisor.rs` (`read_lines`), `engine/src/lib.rs`
- Create: `engine/src/lines.rs`
- Test: `engine/src/domain/run.rs` (unit), `engine/tests/samples.rs`, `engine/src/lines.rs` (unit), `shell/tests/supervisor.rs`
- Regenerate: `ui/src/protocol/generated/` (ts-rs)

**Interfaces:**
- Produces: `Scope::Project { project: String, query: Option<String>, view: Option<u32> }`; `jarvis_engine::lines::LineReader::new(reader: impl AsyncRead + Unpin, cap: usize)` with `async fn next(&mut self) -> io::Result<Option<Line>>` (a pull API, so the engine reader keeps awaiting its bounded queue's `send` for backpressure) where `enum Line { Text(String), TooLong, NotUtf8(Vec<u8>) }` (the raw bytes, so the shell's stderr tail keeps such a line lossily; Ruling T1a). It logs nothing (the shell logs with `log`, the engine with `tracing`); callers log `TooLong` and `NotUtf8`. The supervisor wraps it in its callback loop. The gain is one reader instead of two; the engine reader's `after_error` workaround for `LinesCodec` goes with it.

- [ ] **Step 1:** Write the failing tests: `a_project_scope_view_is_a_number` (`{"type":"project","project":"acme/7","view":3}` round-trips; `"view":"3"` fails to deserialize); `line_reader_skips_an_overlong_line_and_keeps_reading` (input `"ok\n" + "x"*cap+1 + "\nnext\n"` gives `Text("ok"), TooLong, Text("next")`); `line_reader_reports_invalid_utf8_and_keeps_reading`.
- [ ] **Step 2:** Run `cargo test -p jarvis-engine lines run::` — FAIL.
- [ ] **Step 3:** Change `view` to `Option<u32>`; move the supervisor's `read_lines` logic to `engine/src/lines.rs` as the `LineReader` above; make `stdio/reader.rs` and the supervisor both call it (the reader keeps its 32 MiB cap and its error replies).
- [ ] **Step 4:** Run the Rust gates; regenerate ts-rs; `npm --prefix ui run check` (the UI's `Scope` type changes; fix any `view` string use in `ui/src/model/` with a test). Root `npm test`.
- [ ] **Step 5:** Commit.

### Task 2: Clone scan and tool probe (the helper's pure parts)

**Skills:** `jarvis-app`, `rust-best-practices`.

**Files:**
- Create: `engine/src/helper/mod.rs`, `engine/src/helper/clones.rs`, `engine/src/helper/probe.rs`
- Create: `fixtures/port-cases/clones.json`, `fixtures/port-cases.test.js`
- Test: unit tests in both files; `fixtures/port-cases.test.js`

**Interfaces:**
- Produces: `helper::clones::scan(roots: &[PathBuf]) -> Vec<CloneEntry>` with `CloneEntry { repo: RepoName, path: PathBuf }` (`RepoName` a newtype `owner/name`, lower-cased compare, as `clones.mjs`), `helper::clones::default_roots(home: &Path) -> Vec<PathBuf>` (the `DEFAULT_ROOTS` of `scripts/clones.mjs`, existing only), `helper::clones::origin_of(config: &str) -> Option<&str>`, `helper::clones::repo_of_url(url: &str) -> Option<RepoName>` (https, ssh and `git@` forms, `.git` suffix).
- Produces: `helper::probe::find_tool(name: Tool, path_var: &OsStr, overrides: &ToolOverrides, in_wsl: bool) -> Option<PathBuf>` with `enum Tool { Claude, Gh, Git }`; PATH entries under `/mnt/` are skipped when `in_wsl` (`/proc/sys/fs/binfmt_misc/WSLInterop` exists); an override wins when it is an executable file. `ToolOverrides { claude: Option<PathBuf>, gh: Option<PathBuf> }` is defined here, in `helper/probe.rs`.

- [ ] **Step 1:** Write `fixtures/port-cases/clones.json`: `{origins: [{config, origin}], urls: [{url, repo}]}` with the cases of `scripts/clones.test.js`, every URL rewritten to `acme`/`globex` owners (that test file holds a personal login in one URL; it must not be copied), and `fixtures/port-cases.test.js` that runs them through `originOf` and the repo parsing exported by `scripts/clones.mjs` (import only; `scripts/` unchanged). Write the Rust tests: the same case file through `origin_of`/`repo_of_url`; `scan_finds_depth_one_and_two_and_skips_hidden_node_modules_worktrees_symlinks_and_inside_a_clone` on a tempdir tree; `scan_of_a_missing_root_or_a_file_root_is_empty`; `scan_of_a_symlink_loop_root_ends`; `find_tool_skips_mnt_entries_in_wsl`; `an_executable_override_wins_and_a_missing_one_falls_back_to_path`.
- [ ] **Step 2:** Run `node --test fixtures/port-cases.test.js` (PASS: it pins the JS side) and `cargo test -p jarvis-engine helper::` (FAIL).
- [ ] **Step 3:** Implement. One file read per directory (`.git/config`), no git subprocess, as `clones.mjs`. Symlinked folders are not followed (`symlink_metadata`).
- [ ] **Step 4:** Rust gates; root `npm test` (its glob includes `fixtures/**/*.test.js`).
- [ ] **Step 5:** Commit.

### Task 3: The helper server (`jarvis-engine host`)

**Skills:** `jarvis-app`, `rust-best-practices`.

**Files:**
- Create: `engine/src/helper/server.rs`, `engine/src/helper/exec.rs`, `engine/src/host/protocol.rs` (frames shared by helper and client)
- Modify: `engine/src/main.rs` (the `host` command; its runtime enables I/O and time), `engine/Cargo.toml` (`tokio` features `process`, `time`; a process-group crate only if `std::os::unix::process::CommandExt::process_group` and a Windows job object via `windows-sys` are not enough)
- Test: `engine/tests/helper.rs` (drives the built binary over stdio; `#![cfg(unix)]` at its top, since the `windows` CI job runs `cargo test --workspace` and the stubs are `#!/bin/sh`), unit tests in `exec.rs`

**Interfaces:**
- Produces, in `host/protocol.rs` (serde, `#[serde(tag = "type")]`, helper protocol `HELPER_PROTOCOL: u32 = 1`): requests `Hello {id, protocol}`, `Probe {id, overrides: ToolOverrides}`, `Auth {id}`, `Clones {id, roots: Vec<PathBuf>}`, `Exec {id, argv: Vec<String>, cwd: PathBuf, env: BTreeMap<String,String>, env_remove: Vec<String>, stdin: Option<String /* base64 */>, timeout_ms: u64}`, `Cancel {id}`, `Token {id}`; replies `Hello {id, protocol, version, os, arch}`, `Probe {id, claude, gh, git: Option<ToolInfo{path, version}>, home}`, `Auth {id, claude: ClaudeAuth{logged_in}, gh: GhAuth{logged_in, login: Option<String>}}`, `Clones {id, clones: Vec<CloneEntry>}`, `Out {id, stream: Stream /* stdout|stderr */, base64}`, `Exit {id, code: Option<i32>, signal: Option<i32>, timed_out: bool}`, `Token {id, token: String}`, `Error {id, code: HelperErrorCode, message}` with `HelperErrorCode`: `refused` (tool not allowed, cwd not in a clone), `not_found` (tool not probed), `protocol`, `io`.
- `exec` rules: `argv[0]` must be `claude`, `gh` or `git` and maps to the probed path; `cwd` must be a clone from this helper's last `Clones` reply or a folder inside one (canonicalized), else `refused`; the child starts in its own process group (Unix `process_group(0)`) or job object (Windows); `Cancel`, the timeout and the helper's own exit kill the whole group. `Token` runs `gh auth token` and its value is never logged (`tracing` field skipped; a test greps the helper's stderr for the fake token).

- [ ] **Step 1:** Write the failing tests in `engine/tests/helper.rs`, with stub `claude`/`gh`/`git` scripts in a tempdir on `PATH` (tests may write `#!/bin/sh` stubs; the helper itself never runs a shell): `hello_answers_its_protocol_and_version`; `probe_finds_the_stub_tools`; `auth_reads_claude_auth_status_json_and_gh_auth_status_exit_code` (claude stub prints `{"loggedIn":true,…}` exit 0; gh stub exit 1 → `logged_in: false`); `exec_streams_stdout_and_exit_code`; `exec_passes_stdin_bytes_unchanged` (stdin with quotes, `$`, newline round-trips through `cat`-like `git` stub); `exec_refuses_a_program_that_is_not_claude_gh_or_git`; `exec_refuses_a_cwd_outside_the_scanned_clones`; `exec_applies_env_and_env_remove`; `cancel_kills_the_call_and_its_grandchild` (stub spawns `sleep 600 &` and records its pid; after `Cancel` both pids are gone); `closing_stdin_kills_running_calls_and_their_grandchildren`; `a_call_past_its_timeout_reports_timed_out`; `token_is_never_written_to_stderr` (the helper runs with `RUST_LOG=trace`, so the test is not vacuous at the default `WARN`).
- [ ] **Step 2:** `cargo test -p jarvis-engine --test helper` — FAIL.
- [ ] **Step 3:** Implement `host` in `main.rs` (`jarvis-engine host`, no flags) and the server: the shared `lines::read_lines`, one task per `exec`, a writer task for frames, stdin EOF → kill every group → exit 0.
- [ ] **Step 4:** Rust gates, including clippy for `aarch64-apple-darwin` (process groups are `cfg(unix)`); record in the spec's Verification claims that claims 1 and 5 passed on Linux (the Mac run is Task 15's acceptance line).
- [ ] **Step 5:** Commit.

### Task 4: The host layer in the controller (launchers, client, back-off)

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design`, `implementing-domain-driven-design`.

**Files:**
- Create: `engine/src/domain/host.rs` (pure: `HostName`, `HostKind`, `HostSettings`, `HostState`, the back-off schedule), `engine/src/host/mod.rs`, `engine/src/host/launcher.rs`, `engine/src/host/client.rs`, `engine/src/host/wsl.rs`
- Move from shell (deleted there in Task 6): the WSL argv builders, `version_matches`, the install-by-copy-and-rename, and `parse_distros` from `shell/src/modes/{wsl,detect}.rs` into `engine/src/host/wsl.rs`, with their tests
- Modify: `engine/src/main.rs` (`serve`'s runtime gains `enable_time()`: the back-off is its first timer), `shell/tests/fixtures/wsl-l-q*.txt` move to `engine/tests/fixtures/` with `parse_distros`
- Test: `engine/tests/host.rs` (`#![cfg(unix)]`), unit tests

**Interfaces:**
- Produces (domain): `HostName` (newtype, 1–64 chars, the `local` host's name is the machine's, e.g. "This Mac"/"This PC"/"This machine"), `enum HostKind { Local, Wsl { distro: String }, Ssh { alias: String } }` (`Ssh` has no launcher in 1b; a host of that kind is `unreachable` with reason "SSH hosts come in phase 3b"), `HostSettings { claude_path, gh_path: Option<PathBuf>, clone_roots: Vec<PathBuf> }`, `enum HostState { Connecting, Ok, Unreachable { since: Timestamp, reason: String }, OutOfDate { helper: String } }`, `fn next_retry(attempt: u32) -> Duration` = 5 s, 15 s, 60 s, then 300 s.
- Unused-clone view (spec §1, "Settings shows the other as unused"): `Hosts` also reports, per host, the repositories whose clone lost to an earlier host (`HostEvent::Scanned` carries every clone; the view model in Task 13 marks the losers).
- Produces (I/O): `Launcher::argv(&self) -> Vec<OsString>` per kind (`Local`: `[current_exe, "host"]`; `Wsl`: `["wsl.exe","-d",distro,"--cd",home,"--exec",<home>/.local/share/jarvis-app/bin/jarvis-engine,"host"]`, home from `wsl.exe -d <distro> --cd ~ --exec pwd`); `HostClient::connect(launcher) -> Result<HostClient, HostError>` (spawn, `hello`, version check), `HostClient::request(&self, req) -> Result<Reply, HostError>`, `HostClient::exec(&self, Exec) -> ExecStream` (a stream of `Out` then one `Exit`), `HostClient::closed(&self) -> impl Future`; `Hosts` (the controller's set): keeps each host's client connected per `next_retry`, sends `host::HostEvent { StateChanged(HostName, HostState), Probed(HostName, Probe), Authed(HostName, Auth), Scanned(HostName, Vec<CloneEntry>) }` on the `mpsc::Sender<HostEvent>` given to `Hosts::new(configs, tx)` (Task 5 wraps these into the actor's queue; `Inbound` stays private to `stdio/`), and gives `clone_of(repo) -> Option<(HostName, PathBuf)>` by host order (first host wins).
- On Windows, a stale WSL helper is installed from the Linux build whose path the shell passes as `serve --linux-helper <path>` (Task 6), then reconnected.

- [ ] **Step 1:** Write the failing tests: `next_retry_is_5_15_60_then_300_seconds`; `the_local_launcher_runs_this_binary_with_host`; the moved WSL tests (argv uses `--cd`, `--exec`, absolute paths; `parse_distros` on the captured UTF-8 output skips `docker-desktop*`); `connect_reports_out_of_date_on_a_helper_protocol_mismatch` (a test helper binary answering protocol 99); `a_killed_helper_makes_the_host_unreachable_then_reconnects` (real time with an injected short schedule, since `next_retry` is pure and paused time races a real child; `kill -9` the helper pid; state goes `Unreachable{since}` then `Ok`, and a later `exec` succeeds); `the_first_host_in_order_wins_a_repository_both_hold`.
- [ ] **Step 2:** `cargo test -p jarvis-engine --test host host::` — FAIL.
- [ ] **Step 3:** Implement. `HostClient` multiplexes by `id` over one helper; a helper exit fails every pending call with `HostError::Gone`.
- [ ] **Step 4:** Rust gates (Windows code `cfg(windows)` still compiles on the `windows` CI job; keep `wsl.rs`'s pure parts testable on Linux).
- [ ] **Step 5:** Commit.

### Task 5: Protocol 2, the store's hosts, and messages into the actor

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design`, `implementing-domain-driven-design`.

**Files:**
- Modify: `ui/src/store/store.ts` (keep `hosts`, `hostCandidates` and `github` from each snapshot; today it destructures only `{rev, state, inbox, profiles}`, line 122), `engine/src/protocol/{mod,request,event}.rs` (`PROTOCOL_VERSION = 2`, frames, snapshot fields), `engine/src/store/{mod,file}.rs` (schema + 1, migration, `hosts`), `engine/src/stdio/{mod,actor}.rs` (a second inbound source), `engine/src/serve.rs` (start `Hosts`), `engine/src/domain/run.rs` (`Run.id: Option<RunId>`, `#[serde(default, skip_serializing_if = "Option::is_none")]`, exported to TS as optional with a doc comment "engine-only"), `engine/src/domain/ids.rs` (`RunId`), `schema/samples/` (a `run.json` with `id` stays absent: the field is engine-only and optional), `docs/skill-contract.md` ("do not write" list: `run.id`), `ui/src/transport/fixture.ts` (snapshots carry `hosts: []`, `github: {state:"ok"}`), `ui/src/protocol/generated/`, `e2e-app/scenarios.mjs` (`out-of-date` uses `--protocol 1`)
- Test: `engine/tests/serve.rs`, `engine/tests/store.rs`, `ui/src/transport/fixture.test.ts`, `ui/src/store/store.test.ts`

**Interfaces:**
- Consumes: Task 4's `HostEvent` and `Hosts::new(configs, tx)`.
- Produces: `Request::HostsSet { req, hosts: Vec<HostConfig> }` (`hosts.set`; `invalid` when the list lacks exactly one `Local` host, has a duplicate name, or an empty name), `Request::HostRescan { req, name }` (`host.rescan`; `not_found` for an unknown name). `HostConfig { name: HostName, kind: HostKind, settings: HostSettings }`.
- Produces: `SnapshotFrame` gains `hosts: Vec<HostView>` (`{name, kind, state: HostState, probe: Option<Probe>, auth: Option<Auth>, clones: Vec<CloneEntry>, cloneRoots: Vec<{path, found: bool}>}`), `hostCandidates: Vec<{distro, hasClaude}>` (Windows only, from `wsl.exe -l -q` at start; empty elsewhere; my addition for the spec's "Add WSL distro", Ruling P1 below), and `github: GithubState` (`ok | limited {resource, until} | unreachable {since, reason}`, Task 8 fills it).
- Produces: `Inbound::Engine(EngineMessage)` on the actor's queue: `HostChanged(HostView)`, `GithubChanged(GithubState)`, and (Task 11) `RunResult { run: RunId, result }`. The actor wraps Task 4's `HostEvent` and Task 8's GitHub state into these. A `HostChanged` or `GithubChanged` raises `rev` and publishes a snapshot, like any commit, because the UI store drops a snapshot whose `rev` did not rise (`ui/src/store/store.ts:123`). It does not write `store.json`: the states are live facts. So the saved `rev` can lag the published one; that is safe because a restart is a new engine generation, and the UI resets its watermark on a new generation (1a §2 `rev`). The next real commit saves the current `rev`. The ordering rule holds: a reply after its commit's snapshot.
- Store migration: a 1a `store.json` (schema 1) loads, gains `hosts: [local with default roots]`, and is written as schema 2 on the next commit. A schema newer than the engine's is exit 4, as today.

- [ ] **Step 1:** Write the failing tests: `hello_with_protocol_1_is_a_mismatch_and_exit_3`; `a_schema_1_store_migrates_with_the_local_host`; `hosts_set_without_a_local_host_is_invalid`; `hosts_set_with_duplicate_names_is_invalid`; `hosts_set_commits_and_the_snapshot_lists_the_hosts_in_order`; `host_rescan_of_an_unknown_host_is_not_found`; `a_host_state_change_publishes_a_snapshot_without_writing_store_json` (mtime unchanged); `fixture_transport_snapshots_carry_empty_hosts_and_github_ok`; `a_snapshot_that_changes_only_github_reaches_the_view` (`store.test.ts`, Review Focus 6). Update the tests pinned to today's numbers: `engine/tests/store.rs:200-207` uses `schema: 2` as "another schema" (becomes 3); `engine/tests/serve.rs:113,224` and `ui/src/transport/tauri.test.ts:50` send `protocol: 1` (become 2).
- [ ] **Step 2:** Run them — FAIL.
- [ ] **Step 3:** Implement; regenerate ts-rs; update `.claude/skills/jarvis-app/SKILL.md` (protocol `2`, the frames table, the module map rows `host/`, `helper/`, `lines`, glossary rows **Host**, **Helper**, **Launcher**, **Run id**).
- [ ] **Step 4:** All gates (Rust, UI, root `npm test`).
- [ ] **Step 5:** Commit.

### Task 6: The shell loses its modes, the UI its Setup view (D1)

**Skills:** `jarvis-app`, `rust-best-practices`, `tauri-v2`; for `ui/`: `vercel-composition-patterns`, `tailwind-css`, `vercel-react-best-practices`, `vitest`, `playwright-cli`.

**Files:**
- Delete: `shell/src/modes/` (all), `shell/tests/modes.rs`, `shell/tests/real_wsl.rs` (its still-useful real-WSL checks move to `engine/tests/host.rs` behind `#[ignore]` with the reason "needs a Windows host with WSL; phase 4"), `ui/src/components/SetupView.tsx`, `ui/src/components/SetupView.test.tsx`, `ui/e2e/setup.spec.ts`
- Modify: `shell/src/lib.rs`, `shell/src/commands.rs` (drop `settings_get`, `settings_set`, `detect_modes`), `shell/src/engine/{launch,supervisor,slot}.rs` (one native launch; pass `--linux-helper <resource path>` on Windows; `req_of` shared with `shell/src/bin/stub-engine.rs` from one place; the `retire` item), `shell/tauri.windows.conf.json` (the musl build stays a resource, renamed in comments as the WSL helper), `engine/src/protocol/relay.rs` (`EngineState` loses `StartingWsl` and `NotConfigured`; `ErrorCode::NotConfigured` goes), `engine/src/store/mod.rs` (`check_data_dir`'s `/mnt/` refusal goes), `engine/src/main.rs` (`serve --linux-helper <path>`), `ui/src/components/App.tsx`, `ui/src/components/EngineStatus.tsx`(+test), `ui/src/transport/{tauri,shell}.ts`(+tests; `shell.ts:12-13` `detectModes` and `saveSettings` go), `ui/e2e/engine-status.spec.ts` (its `starting-wsl` and `not-configured` cases, lines 9 and 56, go), `shell/Cargo.toml` (the `[[test]] name = "modes"` entry goes with the file; `real_wsl` likewise if declared), `ui/src/protocol/generated/{DetectReport,DistroReport,Mode,Settings}.ts` (deleted by hand: ts-rs never deletes output), `ui/src/dev.ts` (`setDetectReport` goes), `ui/scripts/check-dist.mjs` (`MARKERS` drops `setDetectReport`), `ui/parity/app-only.ts`, `.github/workflows/app.yml` only if a deleted test is named there
- Test: `shell/tests/supervisor.rs`, `shell/tests/relay.rs`, `ui/src/components/EngineStatus.test.tsx`, `e2e-app/specs/*` stay green

**Interfaces:**
- Consumes: Task 4's `serve` that owns hosts; Task 5's protocol 2.
- Produces: the shell always runs `<sidecar> serve --data-dir <app data dir> [--linux-helper <resource>] [<JARVIS_ENGINE_ARGS> in debug]`. `EngineState`: `Starting | Ready | Restarting | Stopped | OutOfDate`.

- [ ] **Step 1:** Write or update the failing tests: `the_shell_launches_the_native_engine_with_its_data_dir` (and on Windows `--linux-helper`, a `cfg(windows)` unit test of the argv builder); `engine_status_has_no_starting_wsl_or_not_configured` (EngineStatus renders each remaining state; a TS exhaustiveness check fails to compile on a removed one); the e2e suites still pass.
- [ ] **Step 2:** Delete the files above; build; fix every reference, including `shell/src/lib.rs:50-66,99-125` (`mode_context`, `startup`, the managed `ModeContext`) and `shell/src/engine/slot.rs:50-63` (`NotConfigured`). Done when `grep -rn "modes::\|ModeContext\|mode_context\|detect_modes\|detectModes\|saveSettings\|SetupView\|StartingWsl\|starting-wsl\|NotConfigured\|not_configured\|not-configured\|settings_get\|settings_set"` over `shell/ ui/src ui/e2e engine/ e2e-app/` returns nothing.
- [ ] **Step 3:** All gates, including the `windows` job's code compiling (`cargo clippy --target x86_64-pc-windows-msvc` is not available here; keep `cfg(windows)` code minimal and mirror its argv logic in a pure function tested on Linux).
- [ ] **Step 4:** Commit with a message that says what was removed and why (D1; the spec §1 "What the shell loses"), so nobody adds it back.

### Task 7: The fake GitHub (`testkit`)

**Skills:** `jarvis-app`, `rust-best-practices`.

**Files:**
- Create: `testkit/Cargo.toml` (workspace member, `publish = false`, not a dependency of `shell`; it must compile and its tests pass on the `windows` CI job, which runs `cargo test --workspace`), `testkit/src/lib.rs`, `testkit/src/github.rs`, `testkit/src/bin/fake-github.rs`
- Create: `fixtures/github/` — recorded responses, acme data: `project-acme-7-items.graphql.json` (the project's node `id` and its `field(name: "Status") { ... on ProjectV2SingleSelectField { id options { id name } } }`, then a `ProjectV2.items` page set with each item's node `id` and `fieldValues`: Status, Priority, Estimate, an iteration; one draft item, one PR item, one closed issue, two On Hold items with and without blockers, one blocked by another user's issue, one with sub-issues in scope, one with an open non-draft PR, one with a draft PR, one In Review without PR), `project-acme-7-items.gh.json` (the same board as `gh project item-list --format json` prints it, hand-written to the shape `projectItems` and `readScope` read, `scripts/board-read.mjs:398-421`: `items[]` with `content {type, repository, number}`, `title`, `status`, a priority key, `estimate`, `iteration {title}`), `project-acme-7-view-2.graphql.json` (a view with a `filter`), `issues-acme-demo.graphql.json` (`readIssues` aliases for those items, one alias unresolvable to give `errors` with partial `data`), `epic-acme-demo-100.graphql.json`, `repo-acme-api-issues.rest.json`, `search-acme-api.graphql.json`, `rate-limit.json`
- Modify: root `Cargo.toml` (`members`)
- Test: `testkit/tests/fake_github.rs`

**Interfaces:**
- Produces: `testkit::github::FakeGithub::start() -> FakeGithub` (binds `127.0.0.1:0`; `url()`), `FakeGithub::serve_fixture(name)`, scenario controls `set_remaining(resource, n)`, `next_secondary_limit(retry_after: Option<u64>)`, `next_status(u16, body)`, `etag_for(path)` (REST answers `304` to a matching `If-None-Match` without lowering `remaining`), `mutations() -> Vec<Value>` (recorded mutation bodies; the fake applies `updateProjectV2ItemFieldValue` to its board so the next read sees the new Status), `requests() -> Vec<RecordedRequest>` (method, path, headers, body). Every response carries `x-ratelimit-{limit,remaining,reset,used,resource}`. GraphQL answers dispatch on the operation name (`operationName`), never on query text.
- `fake-github` binary: `fake-github --fixtures <dir> [--port <n>]`, prints `listening <url>` on its first stdout line, for `e2e-app`. A control endpoint `POST /_fake/scenario` takes the same controls as JSON (test-only crate, never bundled).

- [ ] **Step 1:** Write `testkit/tests/fake_github.rs`: `rest_304_on_matching_etag_keeps_remaining`; `a_secondary_limit_answers_403_with_retry_after_once`; `remaining_zero_answers_403_primary_with_reset`; `a_status_mutation_changes_the_next_read`; `graphql_dispatches_on_operation_name`; `the_binary_prints_its_url_first`.
- [ ] **Step 2:** FAIL. **Step 3:** Implement with an HTTP server crate checked with context7 (`axum` or `hyper`, the builder's choice). **Step 4:** Rust gates. **Step 5:** Commit.

### Task 8: The GitHub client (budgets, interval, back-off, write guard)

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design` (for `domain/github.rs`).

**Files:**
- Create: `engine/src/domain/github.rs` (pure: `Budget`, `RateHeaders`, `poll_interval`, `BackOff`, `GithubState` transitions), `engine/src/github/mod.rs`, `engine/src/github/client.rs`
- Modify: `engine/Cargo.toml` (`reqwest`, rustls, no default features beyond what is needed), `engine/src/main.rs` and `engine/src/serve.rs` (`--github-url <url>` and `--write-guard`, both refused without `--dev`: usage error, exit 2)
- Test: unit tests in `domain/github.rs`; `engine/tests/github.rs` against `testkit::FakeGithub` (`engine` gains `testkit` as a dev-dependency)

**Interfaces:**
- Produces (domain): `RateHeaders::parse(&HeaderMap-like pairs) -> Option<RateHeaders>`; `Budget { limit, remaining, reset: Timestamp }` with `RESERVE_SHARE = 0.20` and `FLOOR_SHARE = 0.02`; `fn poll_interval(budget: &Budget, probe_cost: u32, now: Timestamp) -> Duration` = `max(60 s, (reset − now) × probe_cost ÷ (remaining − reserve))`, and "wait for the reset" when `remaining ≤ reserve`; `fn may_send(budget, kind: CallKind) -> bool` with `enum CallKind { Probe, UserRead, Mutation }` (probe: above the reserve; user read and mutation: above the floor); `BackOff::after(response: &Classified, attempt: u32, jitter: f64) -> Wait` (secondary: `retry-after`, else the reset, else `60 s × 2^attempt ± 20 %`; primary: the reset); `GithubState` transitions (`ok`, `limited{resource, until}`, `unreachable{since, reason}`), where a repeat of the same state is no change (one notice).
- Produces (I/O): `GithubClient::new(base: Url, token: Token, clock) `, `GithubClient::graphql<V: Serialize, R: DeserializeOwned>(&self, operation: &'static str, query: &'static str, variables: V, kind: CallKind) -> Result<GraphqlData<R>, GithubError>` where `GraphqlData { data: Option<R>, errors: Vec<GraphqlError> }` keeps partial data; `GithubClient::rest_get(&self, path, query: &[(&str, &str)], kind) -> Result<RestReply, GithubError>` with ETag memory per URL (`RestReply::NotModified` on `304`); `GithubClient::mutate(...)`, which under `--write-guard` logs `operation` and `variables` at info and returns `Ok(Guarded)` without sending; `GithubClient::state() -> watch::Receiver<GithubState>`. Every GraphQL query selects `rateLimit { cost remaining resetAt }`. One request in flight per resource while backing off. A `401` is `unreachable` with reason "GitHub refused the token". The token comes from a `TokenSource` (`async fn token(&self) -> Result<Token, GithubError>`, implemented over `Hosts`: the first host in order whose `auth.gh.logged_in`, via the helper's `Token`); it is kept in memory only. After a `401`, the client's next back-off attempt asks the `TokenSource` again, so a `gh auth login` on the host recovers without a restart.

- [ ] **Step 1:** Write the failing tests: domain — `poll_interval_spreads_the_budget_above_the_reserve_to_the_reset` (limit 5000, remaining 3000, reset in 30 min, cost 5 → `max(60 s, 1800 × 5 / 2000 s) = 60 s`; remaining 1100 → 1800 × 5 / 100 = 90 s), `at_or_below_the_reserve_probes_wait_for_the_reset`, `below_the_floor_nothing_is_sent`, `secondary_limit_waits_retry_after`, `secondary_without_retry_after_waits_for_the_reset`, `without_either_it_waits_60s_doubling_with_jitter_bounds` (attempt 2, jitter ±20 %: between 192 and 288 s), `the_same_state_twice_is_one_change`; client vs fake — `rate_headers_update_the_budget`, `a_304_is_not_modified_and_costs_nothing`, `a_secondary_403_sets_limited_until_and_resumes_after`, `primary_exhaustion_sets_limited_until_the_reset`, `a_502_html_body_is_unreachable_not_a_panic`, `an_empty_200_body_is_unreachable_not_a_panic`, `a_new_token_after_a_401_recovers` (the `TokenSource` fake returns a good token on its second call), `a_401_is_unreachable_with_the_token_reason`, `graphql_errors_keep_partial_data`, `the_write_guard_sends_no_mutation` (fake records none), `github_url_without_dev_is_a_usage_error`.
- [ ] **Step 2:** FAIL. **Step 3:** Implement; check `reqwest`'s TLS feature names with context7 and prove the musl build: `cargo build -p jarvis-engine --target x86_64-unknown-linux-musl --release` succeeds with no OpenSSL. **Step 4:** Rust gates. **Step 5:** Commit.

### Task 9: The board rules, ported (pure)

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design`, `implementing-domain-driven-design`.

**Files:**
- Modify: `engine/src/domain/item.rs`, `ui/src/model/hud.ts`(+test), `ui/src/protocol/generated/`
- Create: `engine/src/domain/board.rs` (rows, classify, order, brief, issue facts, first state), `engine/src/domain/scope.rs` (`scope_errors`, `scope_targets`), `engine/src/domain/workflow.rs` (`resolve_workflow`, `with_toggles`, `workflow_line`, `resolve_all`)
- Create: `fixtures/port-cases/{scope,classify,order,brief,facts,state,workflow}.json`; extend `fixtures/port-cases.test.js` to run each through the exports of `src/scope.js`, `src/workflows.js` and `scripts/board-read.mjs` (`classify`, `dispatchOrder`, `briefOf`, `issueFactsOf`, `stateOf`, `rowsOf`, `viewQuery`, `projectItems`)
- Test: unit tests running the same case files

**Interfaces:**
- Produces: `classify(entry: &BoardEntry, ctx: &ClassifyContext) -> (Class, Option<String> /* why */)` with `ClassifyContext { me: &str, board: &BTreeSet<IssueKey>, has_clone: &dyn Fn(&RepoName) -> bool, status: &StatusWords }` where `StatusWords { done, in_progress, in_review, hold }` come from the profile's `board.status.{done, progress, hold}` (`profile.rs:363-380`) with today's words as defaults; the profile has no in-review key, so `in_review` is always "In Review" (spec §3 "Board Status names"); `rows_of(entries, ctx) -> Vec<Row>` in `dispatchOrder`; `brief_of(body: &str) -> String` (280/80 rules, the exact regexes of `briefOf`); `issue_facts_of(row) -> IssueFacts`; `first_state(rows, FirstState { iteration, now, scope, workflows, toggles, run: RunId }) -> HudState` (the port of `stateOf` without the previous-Run carry-over, which is Plan B; `run.state: "booting"`, `lastWake`, `nextWake`, `agent: null`); `view_query(view_filter: Option<&str>, query: Option<&str>) -> String`; `project_entry(fields: &[FieldValue]) -> BoardFields` (spec §3 field mapping: single-select `Status`; first field matching `/priority/i`; `Estimate`; the iteration's title); `resolve_all(profiles, repos, toggles) -> BTreeMap<RepoName, ResolvedWorkflow>`.
- Item ids: `<owner>-<name>-<n>` as `rowsOf`; a draft item `draft-<first 20 chars with \W+ → ->`.
- **Unrated Items** (`engine/src/domain/item.rs:172-196` makes `type`, `tier`, `track`, `tldr` required strings, but `stateOf` omits them for an unrated row): those four fields become `Option<String>` with `#[serde(default, skip_serializing_if = "Option::is_none")]` and optional in TS. Add `schema/samples/item-unrated.json` (no `type`, `tier`, `track`; a `tldr` from the brief) with its round trip, and a `ui/src/model/hud.ts` test that an Item without Tier renders as today's page renders a `board-read` row (no tier chip).

- [ ] **Step 1:** Write each case file with at least: every row of `start.md`'s Class table in order of precedence, including On Hold with/without blockers, a foreign blocker (unassigned → `unassigned`), the user's own blocker (`chained`), sub-issues in and out of scope, open non-draft PR, draft PR, In Progress, In Review without PR, no clone, held-but-unblocked; the order ties (blocking first, priority text compare with `~` for none, estimate numbers with units, then number); briefs with HTML comments, headings, images, links, GitHub URLs, under 80 chars across paragraphs, over 280; a profile whose `board.status.hold` is `Paused` (Rust only: JS hard-codes "On Hold", so that case is tagged `rustOnly`, as Ruling C24 tags lookbehind). Run `node --test fixtures/port-cases.test.js` — PASS (the cases pin JS).
- [ ] **Step 2:** `cargo test -p jarvis-engine domain::board domain::scope domain::workflow` — FAIL.
- [ ] **Step 3:** Implement. **Step 4:** Rust gates; root `npm test`. **Step 5:** Commit.

### Task 10: The board reads (GraphQL and REST through the client)

**Skills:** `jarvis-app`, `rust-best-practices`.

**Files:**
- Create: `engine/src/github/board.rs` (queries and their decoding), `engine/src/github/queries/*.graphql` (embedded with `include_str!`, each with an `operationName`)
- Test: `engine/tests/github_board.rs` against `testkit::FakeGithub` with `fixtures/github/`

**Interfaces:**
- Consumes: Task 8's `GithubClient`; Task 9's `BoardEntry`, `project_entry`, `view_query`.
- Produces: `read_scope(client, scope: &Scope) -> Result<ScopeRead, ReadError>` with `ScopeRead { items: Vec<ScopeItem>, iteration: Option<String>, board: Option<BoardIds> }`, `ScopeItem { item_id: Option<String> /* project item node id; project scopes only */, repo, n, title, fields: BoardFields }`, `BoardIds { project_id: String, status_field_id: String, options: BTreeMap<String /* option name */, String /* option id */> }` and `enum ReadError { Permanent(String) /* the board-read failed reason */, Wait(GithubState) }`: `project` → `ProjectV2.items(first: 100, after, query: $query)` paged to 500 (`$query` = `view_query(view.filter, scope.query)`; a missing view is `Permanent("no view <n> in project <owner>/<n>")`); `epic` → the two-level tree, `Permanent("<repo>#<n> has more than 50 sub-issues; use a project or list scope")` on `hasNextPage`; `repo` with label/milestone → REST `GET /repos/{o}/{r}/issues?state=open&labels=&milestone=&per_page=100` paged to 200, PRs filtered out (`pull_request` key), with ETag; `repo` with search → GraphQL `search(type: ISSUE, query: "repo:<o>/<r> is:issue is:open <search>")` to 200; `list` → aliases. `read_issues(client, items) -> BTreeMap<IssueKey, Option<Issue>>` with `ISSUE_FIELDS`, batched per repository by alias, keeping resolved aliases when `errors` is present. `move_status(client, project_id, item_id, field_id, option_id) -> Result<MoveOutcome, ReadError>` with `MoveOutcome { Moved, Guarded }` (`updateProjectV2ItemFieldValue`).

- [ ] **Step 1:** Write the failing tests: `a_project_scope_reads_every_page_and_maps_fields` (pinned against `project-acme-7-items.gh.json` through `projectItems` semantics: same repo, n, title, status, priority, estimate); `a_view_scope_sends_the_view_filter_joined_with_the_query_as_a_variable` (with a `scope.query` holding quotes, `$` and a newline: the recorded `variables.query` equals it byte for byte, and the query text never contains it); `a_missing_view_is_a_permanent_error_with_the_scripts_words`; `an_epic_over_50_sub_issues_is_a_permanent_error`; `a_repo_scope_with_a_label_uses_rest_with_etag_and_drops_prs`; `a_repo_scope_with_a_search_uses_graphql_search`; `read_issues_keeps_resolved_aliases_when_one_errors`; `a_label_with_quotes_dollar_backticks_and_a_newline_reaches_github_byte_for_byte` (the fake's recorded request query param, URL-decoded, equals the input); `move_status_under_the_write_guard_sends_nothing`; `move_status_moves_the_fakes_card`.
- [ ] **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** Rust gates. **Step 5:** Commit.

### Task 11: Runs in the actor (results, run ids, start and stop)

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design`, `implementing-domain-driven-design`.

**Files:**
- Create: `engine/src/run/mod.rs` (the application layer: tasks that do I/O and send `RunResult`s; here only the skeleton and a test seam), `engine/src/domain/run_rules.rs` (pure: what each `RunResult` commits against the live state)
- Modify: `engine/src/stdio/actor.rs` (inbox `start` and `command{type: stop}` start and stop Runs; `Inbound::Engine(RunResult)` applied; stale `run.id` dropped), `engine/src/store/mod.rs` (commit helpers the rules need)
- Test: `engine/tests/run_actor.rs` (`#![cfg(unix)]`), unit tests in `run_rules.rs`

**Interfaces:**
- Consumes: Task 5's `Inbound::Engine`, `RunId`; Task 9's `scope_errors`.
- Produces: `RunResult { run: RunId, outcome: RunOutcome }` with `enum RunOutcome { Board(FirstStateInput), Failed { reason: String }, Waiting }` (Task 12 fills `Board`); `run_rules::apply(state: &HudState, inbox: &Inbox, result: &RunResult) -> Option<Patch>` (`None` when `result.run` is not `state.run.id`); the actor: `start` doc → `scope_errors` (bad: take with `note`, no Run) → commit `run {id: new RunId, state: booting, scope, toggles, lastWake, nextWake, agent: null}` and take the doc → hand the Run to `run::start(run_id, scope, toggles, tx)`; `command{type: stop}` → `run.state: stopped`, the Run's task is aborted, and later results for its id are dropped. A `Failed{reason}` commits `run.state: stopped` and `note: <reason>` on the start doc.

- [ ] **Step 1:** Write the failing tests, with a test `run::start` seam that returns scripted `RunResult`s: `a_bad_scope_takes_the_doc_with_its_note_and_starts_no_run`; `a_start_commits_booting_with_a_new_run_id_and_takes_the_doc`; `a_failed_read_stops_the_run_with_its_reason_on_the_start_doc`; `a_second_start_while_booting_drops_the_first_runs_results` (Review Focus 4); `stop_while_booting_stops_and_drops_results`; `a_result_is_applied_against_the_live_state_not_the_state_at_send_time` (an inbox doc added between send and apply is still present after the apply).
- [ ] **Step 2:** FAIL. **Step 3:** Implement: `domain/run_rules.rs` decides; `run/` only does I/O; the seam is `cfg(test)` or behind `--dev`, never in a release path. **Step 4:** Rust gates. **Step 5:** Commit.

### Task 12: The start step's board read, to Plan A's stop

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design`, `implementing-domain-driven-design`.

**Files:**
- Create: `engine/src/run/start.rs`, `engine/tests/js/board-read-fixture.mjs`
- Modify: `engine/src/run/mod.rs`, `engine/src/domain/run_rules.rs`
- Test: `engine/tests/run_start.rs` (`#![cfg(unix)]`; drives `serve` over stdio with `--dev --github-url <fake>` and, per test, `--write-guard`; a local host whose clone roots hold tempdir clones with acme `origin`s), insta snapshots of the committed `hud` items (never whole frames)

**Interfaces:**
- Consumes: Tasks 4, 5, 8, 9, 10, 11.
- Produces: the sequence of spec §3 Start steps 2–6, 8 and 9 (step 7, the carry-over, and step 10, rating, are Plan B): read scope and issues → resolve Workflows from the store's profiles → clones via `Hosts::clone_of` → `rows_of` → On Hold moves for `blocked`/`chained` Items whose Status is not the hold word (`move_status` with `ScopeRead.board`'s ids and the Item's `item_id`; history "moved to On Hold: <why>", or "would move to On Hold: <why>" when `Guarded`) → the `confirm` "The blockers of #<n> are closed. Continue #<n>?" for a held Item whose blockers closed (id `<item id>-<k>`, per `hud.md`) is **asked** only; reading its answer is Plan B (spec §3, "Answers to the start step's own Questions") → `RunOutcome::Board` → commit `first_state`. **Plan A's stop:** after that commit, `run.state: stopped` and the start doc's `note: "ratings come in Plan B"` (Plan B removes it). `ReadError::Permanent(reason)` → `RunOutcome::Failed`; `ReadError::Wait` → `RunOutcome::Waiting`, keeps `booting`, and the read retries when the GitHub state returns to `ok`. `me` is the GitHub host's `auth.gh.login`.

- [ ] **Step 1:** Write the failing tests: `a_project_start_commits_the_board_in_dispatch_order` (insta: ids, class, why, order, `run.workflows`, `run.iteration`); `the_same_board_as_board_read_for_the_recorded_project` (`engine/tests/js/board-read-fixture.mjs` imports `scripts/board-read.mjs`'s `projectItems` and `rowsOf`, takes `--me <login>` and the clone roots (`JARVIS_CLONE_ROOTS` set to the temp roots, so `findClone` sees the same clones), and feeds them the fake's `.gh.json` board and its issues; the test runs it with `node` and compares ids, classes and order with the engine's commit); `a_missing_view_stops_the_run_with_the_scripts_reason`; `a_rate_limit_during_the_read_keeps_booting_then_finishes`; `on_hold_moves_are_guarded_under_the_write_guard` (history "would move…", the fake records no mutation); `on_hold_moves_the_card_without_the_guard`; `a_held_item_with_closed_blockers_asks_continue`.
- [ ] **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** Rust gates; root `npm test`. **Step 5:** Commit.

### Task 13: The Hosts section and the GitHub and host notices

**Skills:** `jarvis-app`, `vercel-composition-patterns`, `tailwind-css`, `vercel-react-best-practices`, `vitest`, `design-system-patterns`, `playwright-cli`, `domain-driven-design` (for `ui/src/model/`).

**Files:**
- Create: `ui/src/components/HostsSection.tsx`(+test), `ui/src/model/hosts.ts`(+test) (pure: row view models, the notice text, `hh:mm` from the pinned clock)
- Modify: `ui/src/components/SettingsDialog.tsx`(+test), `ui/src/components/App.tsx` (the banner slot's notice: GitHub and host notices below a failure, Ruling 14d), `ui/src/transport/fixture.ts` (`hosts.set`, `host.rescan`, and dev controls to set `github` and a host's state), `ui/src/dev.ts`, `ui/scripts/check-dist.mjs` (`MARKERS` gain the new dev names), `ui/parity/app-only.ts`, `ui/src/components/ui/README.md` and a new primitive only if no existing one fits (an editable path list: check `TextField` and `Pane` rows first)
- Test: the component tests; `ui/e2e/hosts.spec.ts`

**Interfaces:**
- Consumes: Task 5's `hosts`, `hostCandidates`, `github`, `hosts.set`, `host.rescan`.
- Produces: one `Pane`-based row per host (Ruling C25): name, kind, state ("connected", "connecting", "unreachable since hh:mm: <reason>", "helper out of date"), `claude`/`gh`/`git` path and version or "not found", login state per tool, the clone folders as an editable list with "not found" on a missing root and the clone count, path override fields, the clones another host already holds marked "unused: <host> has it", move up/down, Remove (not on the `local` host), Rescan; on Windows, "Add WSL distro" from `hostCandidates`. Every edit sends one `hosts.set` with the whole list (refusals show the engine's reasons, as Profiles do). Notices: "GitHub rate-limited until hh:mm", "GitHub unreachable since hh:mm: <reason>", "Host <name> unreachable since hh:mm".

- [ ] **Step 1:** Write the failing tests: model — `the_notice_for_limited_github_says_until_hh_mm`, `a_failure_banner_wins_over_a_github_notice`; components — `the_local_host_has_no_remove`, `editing_a_clone_root_sends_hosts_set_with_the_whole_list`, `a_missing_root_shows_not_found`, `a_refusal_lists_the_engines_reasons`, `rescan_sends_host_rescan`; e2e (fixture transport) — `settings_shows_the_hosts_section` and `a_limited_github_shows_the_notice`.
- [ ] **Step 2:** FAIL. **Step 3:** Implement. **Step 4:** UI gates (check, e2e, parity, check:dist); root `npm test`. **Step 5:** Commit.

### Task 14: The app end to end against the fake GitHub (CI)

**Skills:** `jarvis-app`, `playwright-cli` (WebdriverIO here, same habits), `rust-best-practices` (testkit), `tauri-v2`.

**Files:**
- Create: `e2e-app/specs/board.e2e.mjs`, `e2e-app/fixtures/clones/` (built by the spec: tempdir clones with acme `origin`s, not committed as git repos)
- Modify: `e2e-app/scenarios.mjs` (a scenario may now be a function `(ctx) => ({ engineArgs, store })`, since the fake's URL and the temp clone paths exist only at session start; the `board` scenario returns `--dev --github-url <ctx.githubUrl>` and a store whose local host's clone roots are `ctx.cloneRoots`), `e2e-app/wdio.conf.mjs` (in `beforeSession`, start `target/debug/fake-github` and build the temp clones before the app's `env` is built), `e2e-app/support.mjs`, `.github/workflows/app.yml` (the `e2e-app` job runs `cargo build -p testkit --bin fake-github --locked` before "App e2e")
- Test: the spec itself

**Interfaces:**
- Consumes: everything above.
- Produces: one spec, steps: start a project Run from the start screen on `acme/7` → the hive shows the recorded board's Items with their classes; the Run is stopped with Plan A's note; Settings shows "This machine" connected with its clones; the fake is told to return a secondary limit → the notice "GitHub rate-limited until hh:mm" shows once; after the retry the notice goes.

- Also pinned here (done-when 3): editing the local host's clone roots in Settings to drop one temp clone, then starting the Run again, makes that repository's Item `blocked`, "no local clone".

- [ ] **Step 1:** Write the spec; run `xvfb-run --auto-servernum npm --prefix e2e-app test -- --spec specs/board.e2e.mjs` — FAIL until wired. **Step 2:** Wire. **Step 3:** The whole `e2e-app` suite passes locally. **Step 4:** Push; the `app` workflow's per-push jobs pass (do not dispatch). **Step 5:** Commit (before the push).

### Task 15: Board-exact acceptance on the real project, and the record

**Skills:** `jarvis-app`, `playwright-cli`.

**Files:**
- Create: `e2e-app/specs/acceptance-board.e2e.mjs` (on demand: skipped unless `JARVIS_ACCEPTANCE=1`), `e2e-app/acceptance.local.example.json` (`{"scope": {"type": "project", "project": "acme/7", "view": 2}}`)
- Modify: `.gitignore` (`e2e-app/acceptance.local.json`, `target/acceptance/`), `e2e-app/scenarios.mjs` (`acceptance-board`: `--dev --write-guard`, the real GitHub), `docs/design/2026-11-01-native-app-1b-design.md` (Verification claims: record what Tasks 3, 8 and this run showed), `.claude/skills/jarvis-app/SKILL.md` (anything Task 5 did not cover), `docs/plans/2026-11-01-native-app-1b-acceptance-a.md` (the record: what ran, where, the result, with no organisation name; the report path)
- Test: the spec

**Interfaces:**
- Produces: the spec reads `e2e-app/acceptance.local.json`; fails early naming each repository of the scope without a clone under the local host's roots; writes the profiles from `store.json` to a temp folder; runs `node scripts/board-read.mjs --start <tmp start.json> --profiles <tmp> --me <the local host's auth.gh.login> --state-out <a>` with `JARVIS_CLONE_ROOTS` set to the host's roots (without `--me` the script calls `gh api user`), then starts the Run in the app, then runs the script again (`<b>`); passes when the app's committed Items (id, class, order) and `run.workflows` equal `<a>` or `<b>` exactly. It writes a diff report to `target/acceptance/board.md` (gitignored: it names the user's real repositories).

- [ ] **Step 1:** Write the spec and the example file. **Step 2:** The controller (not a subagent) runs it on this PC with the user's real view: `JARVIS_ACCEPTANCE=1 xvfb-run --auto-servernum npm --prefix e2e-app test -- --spec specs/acceptance-board.e2e.mjs`. **Step 3:** Record the result in `docs/plans/2026-11-01-native-app-1b-acceptance-a.md` with no organisation or repository names. Verification claim 2's real-board half (the mutation on a test project) needs a test project from the user; the record lists it as open and the controller asks once, at the end of Plan A. **Step 4:** Commit.

## Rulings made while writing this plan

- Ruling P1: the snapshot carries `hostCandidates` (Windows WSL distros with `claude`) so the Hosts section can offer "Add WSL distro"; the spec names the button but no frame — cost if wrong: one snapshot field to drop.
- Ruling P2 (revised after the Fable plan review, C1): `hosts` and `github` state changes raise `rev` and publish a snapshot, but do not write `store.json`; only `hosts.set` is stored — the UI drops a snapshot whose `rev` did not rise, and the states are live facts — cost if wrong: the saved `rev` lags the published one, which a new engine generation already resets.
- Ruling P3: Plan A's Run stops after its first commit with the note "ratings come in Plan B"; Plan B removes that stop — cost if wrong: one note text.
- Ruling P4: the JS side of every port case runs through the existing exports of `src/`, `scripts/` from new tests under `fixtures/` (the root glob already runs `fixtures/**/*.test.js`), so `src/` and `scripts/` stay byte-identical — cost if wrong: none.
- Ruling P6 (Fable plan review, I7): Task 11 of the first draft split into Task 11 (Runs in the actor) and Task 12 (the board read); the On Hold `confirm` is only asked in Plan A, and Plan B reads its answer with the other answers — cost if wrong: none.
- Ruling P5: `fake-github` dispatches GraphQL on `operationName`, so every query the engine sends names its operation — cost if wrong: none.
