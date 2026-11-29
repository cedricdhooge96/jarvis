# CI speed Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Cut the wait per push from about 50 minutes (private) and 57 minutes (public) to about 25 minutes, without losing a check that guards shipped behaviour.

**Architecture:** Workflow changes in `.github/workflows/app.yml` (the job graph, triggers, the test runner), one engine seam (a shorter GitHub poll floor that only a debug engine with a loopback fake GitHub may take), and the e2e harness running two app specs at a time. One workflow set still serves the private repository (self-hosted runners) and the public one (GitHub's runners).

**Tech Stack:** GitHub Actions, cargo-nextest, WebdriverIO + tauri-driver, Playwright, Swatinem/rust-cache (public only).

**Spec:** the research `.superpowers/sdd/2026-11-27-user-flow-p5-plan/ci-speed-research.md` (local only), the adviser's review `ci-speed-fable-review.md` beside it, and the user's choices of 2026-11-29 (recorded below).

## The user's choices (2026-11-29)

- The `windows` job runs only on pushes to main and on dispatch. This replaces the decision of 2026-11-16 ("kept on every push"). The cost: a Windows-only break shows only at the merge to main.
- Ruling B-T10b is amended: the GitHub poll floor may be lowered for a debug engine whose `--github-url` is a loopback address (the fake GitHub), never otherwise. One e2e spec (`prs`) keeps the real floor.
- The rule "CI runs every e2e spec on each push" becomes "on each push that changes more than documentation".
- Also chosen: two app e2e specs at a time; the public runners' Rust cache and 4 Playwright workers; an investigation of a test matrix for sharding.

## Global Constraints

- One workflow set for both repositories. A public-only step is gated on `vars.RUNS_ON_LINUX == ''` (or the matching variable); a private-only step on the reverse.
- Actions are pinned by full commit SHA, as the repository already does; a pin is at least two weeks old.
- No check that guards shipped behaviour is dropped: each removed or moved step names where its check now runs.
- Scoped retesting (CLAUDE.md). A workflow change is proven by `node --test ci/workflows.test.mjs` locally and by one CI run per repository after the merge.
- `CARGO_TARGET_DIR` never under `/tmp`.

## Review Focus

1. A docs-only push on a branch must still run the root `npm test` (it checks the docs' links and names).
2. With the shorter poll floor, a spec that tests the floor itself or the rate-limit back-off must still see the real behaviour (`prs` and any spec that asserts a minute's wait).
3. Two app specs at a time: each app needs its own ports, data folder and D-Bus session (the single-instance plugin hands a second app to the first, `e2e-app/wdio.conf.mjs:112`).
4. `cargo nextest` does not run doctests: `cargo test --doc` runs beside it.
5. The public cache must never be read or written by the self-hosted runners (their target dir is warm on disk).

---

### Task 1: The job graph: Windows on main, docs-only skip, nextest, musl check on branches

**Files:** `.github/workflows/app.yml`, `ci/workflows.test.mjs`, `docs/dev-env.md` (the CI section and the windows decision lines 437-440), `CLAUDE.md` (the rule line), the stale comment in `app.yml` about the open windows decision.

- [ ] Red: tests in `ci/workflows.test.mjs` that read `app.yml` and fail today: `windows` has `if` true only for `push` to `refs/heads/main` or `workflow_dispatch`; `on.push` has `paths-ignore` for `docs/**` and `**/*.md` but a job still runs the root `npm test` on such a push (a small `docs` job, or the root test kept outside the ignore — pick the simplest that keeps `npm test` on every push); the Rust test steps run `cargo nextest run --workspace --all-features --no-fail-fast` plus `cargo test --doc --workspace --all-features`; on a non-main push the musl step is `cargo check -p jarvis-engine --release --locked --target x86_64-unknown-linux-musl` (or `cargo build` only on main, where `helpers` uses it — check who reads its output first).
- [ ] Make the edits; install nextest in CI the way the repo installs tools (taiki-e/install-action by SHA, or baked into the self-hosted image with a hosted fallback like `ci/install-linux-tools.sh`).
- [ ] Docs: dev-env.md's CI section and the windows lines say what is true; CLAUDE.md's rule reads "CI runs every e2e spec on each push that changes more than documentation".
- [ ] `node --test ci/workflows.test.mjs` green. Commit.

### Task 2: The short GitHub poll floor for the e2e app (Ruling B-T10b amended)

**Files:** `engine/src/github/client.rs` (and where `GithubOptions` is built from the engine args), the engine arg parser (`--github-poll-floor <seconds>` or a name the code's style picks), `e2e-app/scenarios.mjs` (pass it to every scenario but `prs`), the `//!` heads and comments that cite B-T10b, `docs/dev-env.md`.

- [ ] Red: an engine test that the flag is refused without `--dev`, refused when `--github-url` is not a loopback URL (`127.0.0.1`, `localhost`, `[::1]`), and accepted (lowering `min_poll`) with both; a release build never parses it (same gate as `--github-url`).
- [ ] Implement; the e2e scenarios pass a floor of a few seconds; `prs` keeps the default.
- [ ] Run the touched engine tests and two specs that waited on the probe before (name them from the research's step timings), headless. Commit.

### Task 3: Two app e2e specs at a time

**Files:** `e2e-app/wdio.conf.mjs`, `e2e-app/support.mjs` (ports, data folders, D-Bus per worker), `docs/dev-env.md`.

- [ ] Give each worker its own tauri-driver port, native-driver port, fake GitHub port, data folder, `XDG_*` and a private D-Bus session (`dbus-run-session` or `dbus-daemon --session --print-address` per worker), so the single-instance plugin of one app never sees the other.
- [ ] `maxInstances: 2` (an env override `JARVIS_E2E_WORKERS`, default 2 in CI, 1 locally).
- [ ] Run the full e2e suite once locally headless with 2 workers, twice, to look for cross-talk; report the wall-clock before and after. Commit.

### Task 4: The public runners' Rust cache and 4 Playwright workers

**Files:** `.github/workflows/app.yml`, `ui/playwright.config.ts`, `ci/workflows.test.mjs`.

- [ ] `Swatinem/rust-cache` (by SHA) in the Linux jobs, only when `vars.RUNS_ON_LINUX == ''`; Playwright workers 4 when the runner is hosted (an env set by the workflow, e.g. `JARVIS_PW_WORKERS`), 2 otherwise.
- [ ] Tests in `ci/workflows.test.mjs` pin both gates. Commit.

### Task 5: Investigate a test matrix for sharding (report only)

**Files:** a report in the plan workspace; no workflow change.

- [ ] Measure from the next green runs which jobs are still on the critical path after Tasks 1-4. Describe a matrix (nextest `--partition count:k/n`, Playwright `--shard`, wdio spec groups) for the public hosted runners and what it costs the private ones (two Linux runners, no artifacts store), with the expected wall-clock and the shape that keeps one workflow set. Recommend do or don't.

## Order

Task 1 first (it changes the graph the others are measured in). Tasks 2 and 4 are file-disjoint and may run in parallel. Task 3 after Task 2 (both touch e2e timing). Task 5 last, after one green run of each repository.

## The user's choices after Task 5 (2026-11-29)

Task 5's report (more nextest threads beat a matrix; the slow tests wait on timers and child processes) and the adviser's review led to these choices: more threads, and the Rust and UI halves of `ubuntu` as two parallel jobs. No matrix. The private repository will be deprecated: tune for GitHub's hosted runners only, and do not measure the self-hosted ones.

### Task 6: More nextest threads, with the run_poll races fixed first

**Files:** `.config/nextest.toml`, `engine/tests/run_poll.rs`, `engine/tests/common/` (only as the fix needs), `docs/dev-env.md` (the nextest lines).

- [ ] Red: on 4 pinned cores (`taskset -c 0-3`) at `--test-threads 32`, loop `binary(run_poll)` until `a_fresh_board_commit_reads_each_followed_pr_at_once` and `a_gates_yes_at_the_reserve_reads_its_prs_at_once` fail; keep each panic text and the engine stderr.
- [ ] The first test asserts that the PR reads came before the second probe, against a 250 ms test poll floor: make a second probe impossible (the fake at the reserve, as the second test does, through a variant of `prs_settled`), then assert one facts read per followed PR. The second test only waits on 60 s bounds: find from its panic whether it is starvation or a real stall; a real engine fault is fixed in the engine with its own red test. Look for the same wall-clock pattern in other `two_probes_later` / `after_probes` tests and fix the ones that fail under load.
- [ ] `test-threads = 16` in `[profile.default]` (a fixed number, so a race reproduces the same way locally and in CI; no `retries`).
- [ ] Proof: `binary(run_poll)` 10 times at 16 and 10 times at 32 threads on 4 pinned cores, then the whole workspace 5 times at 16 on 4 pinned cores, all green. Report the wall-clock. Commit.

### Task 7: The `ubuntu` job's Rust and UI halves as two parallel jobs

**Files:** `.github/workflows/app.yml`, `ci/workflows.test.mjs`, `docs/dev-env.md` (the CI section), `CLAUDE.md` only if a line there names the job.

- [ ] Red: tests in `ci/workflows.test.mjs` that the Rust gates and the UI steps run in two jobs with no `needs` between them; that every job that needed `ubuntu` needs both; that each step of today's `ubuntu` job is in exactly one of them (no check dropped).
- [ ] The Rust job keeps what reads the cargo build: fmt, clippy, nextest, doctests, "Generated TypeScript is committed", the musl check, and the Gateway e2e (it builds the engine and the fakes). The UI job: the UI build, the root `npm test`, UI checks, UI e2e, "The release UI carries no dev seam". Each job sets up only what it uses (no Rust toolchain in the UI job unless a step needs it). Keep the Rust cache and Playwright worker gates of Task 4.
- [ ] `node --test ci/workflows.test.mjs` green. Commit. CI on the `feat/*` branch proves it (the public repository after the sync).
