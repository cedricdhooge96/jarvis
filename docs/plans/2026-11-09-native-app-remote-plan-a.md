# Remote hosts (Part A) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:subagent-driven-development. Steps use checkbox (`- [ ]`) syntax.

**Goal:** An `ssh` host works as `local` and `wsl` hosts do, on Mac and Linux machines, added through a test connection.

**Architecture:** One more `Launcher` and one more install path in `engine/src/host/`; nothing above the host layer changes but a QA link's address and a tunnel while a `qa` Question is open.

**Tech Stack:** Rust (tokio process), system `ssh`, React HUD, WebdriverIO e2e.

**Spec:** `docs/design/2026-11-09-native-app-remote-design.md`, §1 to §4 and §6. Part B (§5) has its own plan and branch.

## Global Constraints

- Every remote command is a fixed string of the engine's own; no value from settings or the network goes in it (spec §4.2). The alias goes after `--`, as one argv element.
- Flags, verbatim: `-T -o BatchMode=yes -o ServerAliveInterval=15 -o ServerAliveCountMax=3 -o ConnectTimeout=20 -o StrictHostKeyChecking=accept-new`.
- Hosts stay stateless; GitHub is polled from the controller only.
- No second code path above the host layer; no second `PATH` path (`rating.rs` builds it from `probe.path`).
- Tests use the stub `ssh`, never a daemon, never a real `claude` or GitHub. No org or repository name anywhere. No `#[allow]`, no `unwrap` outside tests.
- `HELPER_PROTOCOL` goes to 4, with the engine version and `wsl.rs`'s pin.

## Review Focus

1. A shell startup file that prints under non-interactive ssh: the host still connects. Test in Task 1 (stub prints a banner before `hello`) and Task 2 (banner before the `uname` reply).
2. A link cut mid-Run: the Worker is adopted on reconnect, no second `--bg`. Test in Task 8.
3. A passphrase key with no agent, an unknown alias: the host row shows ssh's own last line, not "the helper exited". Test in Task 1.
4. `host.test` against a hanging host: other requests still answer meanwhile. Test in Task 4.
5. The tunnel's local port already taken: a line on the Item, and the `qa` Question can still be answered. Test in Task 6.

---

### Task 1: The launcher, the stub, and why a host went down

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design`.

**Files:** Modify `engine/src/host/launcher.rs`, `host/client.rs`, `host/mod.rs`, `domain/host.rs`, `engine/tests/host.rs`. Create `testkit/src/bin/stub-ssh.rs`.

**Interfaces:**
- Produces: `Launcher::ssh(alias: &str) -> Launcher` (`hello_timeout` 30 s); `pub(crate) const SSH_OPTIONS: &[&str]`; `host::ssh::HELPER_COMMAND: &str = "\"$HOME/.local/share/jarvis-app/bin/jarvis-engine\" host --login-env"`; `HostError::Gone { code: Option<i32>, stderr_tail: Option<String> }`; `HostOptions.ssh_program` (default `ssh`, tests set the stub).
- `stub-ssh`: drops options up to `--`, takes the alias, runs the command with `sh -c`, `HOME` set to `$STUB_SSH_HOME/<alias>`; `$STUB_SSH_BANNER` printed first when set; alias `down` prints `ssh: connect to host down port 22: Connection refused` to stderr and exits 255.

- [ ] Red tests: launcher argv verbatim (a whitespace alias refused by `HostList`, beside the existing `-` case); client skips non-frame lines before `hello`; `Gone` carries code 255 and the tail; `the_host_row_says_why_ssh_failed` in `tests/host.rs` reads "Connection refused" from `HostState::Unreachable.reason`.
- [ ] Implement. The client keeps the last 4 KiB of stderr beside `log_stderr` and awaits the child's exit before closing. `Display` of `Gone`: the tail's last line when there is one, else "the helper exited".
- [ ] Delete `SSH_NOT_YET`, the early return in `Supervisor::run`, and the launcher's `Err` arm; fix the comments at `host/mod.rs:57,221,316,329`. Say the removal in the commit.
- [ ] Gates, commit.

### Task 2: One helper install for every kind

**Skills:** as Task 1, plus `tauri-v2`.

**Files:** Create `engine/src/host/ssh.rs`. Modify `host/wsl.rs`, `host/mod.rs`, `engine/src/main.rs`, `engine/src/serve.rs`, `shell/src/lib.rs`, `shell/src/engine/launch.rs`, `shell/scripts/stage-engine.mjs`, `shell/tauri*.json`, its tests.

**Interfaces:**
- Produces: `Target` enum (`LinuxX64`, `LinuxArm64`, `MacX64`, `MacArm64`) with `Target::of_uname(&str) -> Result<Target, String>` and `triple(self) -> &str`; `HelpersDir { path: PathBuf }` with `build_of(target) -> Option<PathBuf>`, a file that is real by target's magic (ELF or Mach-O, both orders); `ssh::ensure_helper(program, alias, &HelpersDir) -> Result<(), HostError>`; flag `serve --helpers-dir <dir>` replacing `--linux-helper`.

- [ ] Red tests, on the stub: `an_empty_host_gets_its_helper_and_says_hello`; `a_matching_helper_is_not_uploaded_again` (mtime unchanged); `a_banner_does_not_mark_a_good_host_down`; `a_missing_build_is_out_of_date`; `of_uname`: the four, and `Windows_NT x` / `MINGW64` read "SSH hosts on Windows come in phase 4", any other names itself; a Mach-O file passes for `MacArm64`, a placeholder does not.
- [ ] Implement per spec §4.3: one call for `uname -sm` and `--version`, read by last line; the fixed install string with the build on stdin; `--version` again. Unit-test the strings verbatim.
- [ ] `wsl` takes `x86_64-unknown-linux-musl` from `HelpersDir`; `engine_launch` passes `--helpers-dir <resources>/helpers` on every OS; the resource moves in the configs; `JARVIS_HELPERS_DIR` replaces `JARVIS_MUSL_ENGINE` in `stage-engine.mjs`, placeholders as today. Say the removal of `--linux-helper` in the commit.
- [ ] Gates (`--lib host`, `-E 'binary(host)'`, shell tests, root `npm test` for the stage script), commit.

### Task 3: The login environment and the clock

**Skills:** `jarvis-app`, `rust-best-practices`.

**Files:** Modify `engine/src/main.rs`, `helper/mod.rs`, `helper/probe.rs`, `host/protocol.rs`, `host/mod.rs`, `domain/host.rs`, `host/wsl.rs` (pin), `Cargo.toml` version, `ui/src/protocol/generated/`.

**Interfaces:**
- Produces: `helper::login_env::read(shell: &str, timeout) -> Option<Vec<(OsString, OsString)>>`, parsing `env -0` output; `Probe.now: Option<Timestamp>` (engine-only, `ts(skip)`); pure `host::clock_off(controller, helper) -> Option<i64>`, the seconds when over `MAX_CLOCK_OFF` = 45.

- [ ] Red tests: `env -0` parse keeps a value with a newline; a shell that exits 1 or outlasts 10 s gives `None`, and the helper still starts; a `--login-env` helper's `probe.path` holds a folder only the login shell's profile adds (script a `$SHELL` in the test); `clock_off` at 45 is none, at 46 is `Some`; a host 2 min off is `Unreachable` with "this machine's clock and the host's differ by 120 s; fix the one that is wrong"; `the_pinned_version…` moves to the new version.
- [ ] Implement. The helper applies the environment before anything else runs, and only with the flag. A profile that prints to stdout does not reach frames, since `env -0` output is parsed after the last NUL-free prefix line: cover it with a test.
- [ ] Gates, generated types, commit.

### Task 4: `host.test`

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design`, `implementing-domain-driven-design`.

**Files:** Modify `protocol/request.rs`, `protocol/mod.rs`, `stdio/mod.rs`, `stdio/actor.rs`, `host/mod.rs`, `domain/host.rs`, `docs/hud-contract.md`, generated types; `fixtures/samples/`.

**Interfaces:**
- Produces: `Request::HostTest { req, kind: HostKind, settings: HostSettings }`; `TestStep { step: TestStepName, ok: bool, warn: bool, detail: String }` with `TestStepName` of `reach`, `platform`, `helper`, `clock`, `claude`, `gh`, `logins`, `clones`; pure `test_passed(&[TestStep]) -> bool`: reach, platform, helper and clock must be ok, the rest may warn of something missing, and a read that fails blocks; `EngineMessage::HostTested { req, steps }`.

- [ ] Red tests: `test_passed` per spec §4.7; `a_hanging_test_does_not_hold_other_replies` (the stub sleeps; `inbox.add` answers within 1 s); a test changes no state and raises no `rev`; a failed step's detail is ssh's last line; a client's drop ends the throwaway connection (stub process gone).
- [ ] Implement: `Hosts::test` shares `Supervisor::launcher` and `refresh`'s reads through a free function, spawned on the runtime, bounded by `scan_timeout`, answered through `Inbound::Engine`. Local and `wsl` kinds take it too.
- [ ] Gates, contract row, commit.

### Task 5: Settings: add through a test; the QA address

**Skills:** `jarvis-app`, `vercel-react-best-practices`, `vercel-composition-patterns`, `tailwind-css`, `vitest`, `domain-driven-design`.

**Files:** Modify `domain/host.rs`, store migration (`store/`), `ui/src/components/HostsSection.tsx` and its test, `ui/src/model/hosts.ts`, `ui/src/components/QaCard.tsx`, `ui/src/model/` (new `qaLink.ts`), `ui/src/transport/fixture.ts`.

**Interfaces:**
- Consumes: `Request::HostTest`.
- Produces: `HostSettings.qa_address: Option<String>`, refused by `HostList` outside `[A-Za-z0-9.-]`, with serde default so a stored host reads none (no schema bump unless the store's tests say otherwise); `qaLink(url: string, address: string | null): string`.

- [ ] Red tests: `HostList` refuses `a b` and `-x`; `qaLink` swaps `localhost` and `127.0.0.1` in the host part only, keeps port, path and an `https` scheme, and leaves any other host or `n/a` alone; Add stays disabled until that alias's test passed and again after an edit; each step shows; warns pass; Settings shows the "listen beyond localhost" note beside the field.
- [ ] Implement over house primitives. `QaCard` looks up the Item's Worker's host for the address. The Worker's `QA:` line stays as written.
- [ ] `npm --prefix ui run check`, engine `--lib host`, commit.

### Task 6: The QA tunnel

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design`.

**Files:** Create `engine/src/run/tunnel.rs`. Modify `domain/qa.rs` (the rule), `domain/run_rules.rs` or `answers.rs` where a `qa` Question opens and ends, `stdio/actor.rs`, `run/mod.rs`.

**Interfaces:**
- Produces: pure `qa::tunnels_wanted(state, inbox, hosts) -> BTreeSet<TunnelKey>` with `TunnelKey { host, port }`: each open `qa` Question whose Item's Worker runs on an `ssh` host with no `qa_address`, whose URL host is local and has a port; `Tunnels::reconcile(wanted)` in the Run, after each commit, by a `watch` as `RunStart.workers` is; `RunOutcome::TunnelFailed { item, reason }`, written once as `qa::tunnel_failed(port, reason)`.

- [ ] Red tests: the rule per spec §4.8 (no address, address set, another kind, answered, no port); `Tunnels` starts one stub process per key, ends it when the key goes, and when the Run stops; a taken port (stub exits 255 at once, `ExitOnForwardFailure`) writes one line, and the Question still takes an answer; a lost tunnel while wanted comes back with back-off.
- [ ] Implement with `kill_on_drop`. Argv verbatim: the launcher's options, `-o ControlPath=none -o ExitOnForwardFailure=yes -L <port>:127.0.0.1:<port> -- <alias> cat`, with a stdin pipe the engine holds (no `-N`: spec §4.8).
- [ ] Gates: `--lib qa`, the Run's test binary it touches. Commit.

### Task 7: The builds and the docs

**Skills:** `jarvis-app`.

**Files:** Modify `rust-toolchain.toml`, `.github/workflows/app.yml`, `ci/runners/Dockerfile`, `shell/scripts/stage-engine.mjs`, `docs/dev-env.md`, `docs/hud-contract.md`, `.claude/skills/jarvis-app/SKILL.md` (and its SOURCE log), `CLAUDE.md` if a command changes. Close the epic's wording for `ssh` ("phase 3b").

- [ ] Controller first: `cargo zigbuild --target aarch64-unknown-linux-musl` works here with `ring`, or Part A ships three targets and says so.
- [ ] Add the targets; a `helpers` job on push to `main` only: Linux pair on `jarvis-linux`, Mac pair and `--version` on `jarvis-mac` (and whether a cat-written binary runs there, spec §4.4), `gh release upload --clobber` to the draft `helpers-v<version>`. `JARVIS_HELPERS_FROM_RELEASE=1` in the stage script, tested with a stub `gh`.
- [ ] Docs true: the Host row, Launcher, the install, the stub. Root `npm test`, commit.

### Task 8: The e2e spec

**Skills:** `jarvis-app`, `playwright-cli` for debugging only.

**Files:** Create `e2e-app/specs/ssh-host.e2e.mjs`; modify `e2e-app/scenarios.mjs`, the workflow's spec list if it names them.

- [ ] One app: add `ssh: acme-box` through Test (stub `ssh`), its clone found, the gate's Yes, a fake Worker there; the link cut (stub kills the helper), the host row "unreachable", reconnect, "adopted", no second `--bg` in the fake's log; a `QA:` line: a tunnel process with the verbatim argv, ended by the answer; set a QA address, the next link names it.
- [ ] Rebuild the debug shell, run the spec under `xvfb-run`, commit.

### Task 9: The real try (controller only)

**Files:** Create `ci/ssh-host/Dockerfile`, `e2e-app/specs/acceptance-ssh.e2e.mjs`; record `docs/plans/2026-11-09-native-app-remote-acceptance-a.md`.

- [ ] Image: sshd, real `claude`, `gh`, `git`, nothing secret. On a run, the controller alone copies the login files into a volume and removes the volume at the end (spec §6, R21).
- [ ] `JARVIS_ACCEPTANCE=ssh`: one real Worker on the test repository on the container, on `haiku` or the lowest Tier that works; the link cut and restored (`docker network disconnect` or stop sshd); adopted; an open PR; the Worker stopped and the PR closed after. Fable judges anything by eye.
- [ ] Record what it proved and what it did not (spec §6).

### Close

- [ ] Final whole-branch review (Fable, effort medium; Opus high if refused); fix wave; push; CI green; PR with a merge commit; tick #12 and #22; new sub-issue for Part B on epic #15.
