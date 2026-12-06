# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this repository is

The Jarvis app: Rust + Tauri v2 + React (`engine/`, `shell/`, `ui/`, `fixtures/`, `testkit/`,
`e2e-app/`, and beside them `site/`, `ci/`, `scripts/` and `docs/`). Each repository that Jarvis
works in has a setup (`engine/src/domain/repo_setup.rs`). Load the
`jarvis-app` skill before any change (it wins over the language skills;
`.claude/rules/jarvis-app.md` lists the skills per folder, and every subagent brief must name
them). What the engine and the HUD exchange: `docs/hud-contract.md`.

## Architecture

```
engine/   Rust lib + `jarvis-engine` bin: store, workspace and batch rules, Workers, the gateway
          (Remote HUD), the Tailscale seam; JSON-line frames on stdin/stdout
shell/    Tauri v2: window, tray, notifications, supervises the engine as a sidecar child
ui/       React 19 + TS + Vite + Tailwind v4: the HUD, over a Transport seam
fixtures/ JSON states and golden cases shared by the engine and the UI
testkit/  test-only fakes (`fake-github`, `fake-claude`, `fake-reviewer`, `fake-installer`, `fake-tailscale`, `stub-ssh`), never bundled
e2e-app/  WebdriverIO + tauri-driver specs against the built debug app
site/     the install page (GitHub Pages) and the install scripts
ci/       CI scripts and their tests
scripts/  repository scripts (the version, the fresh public repository) and their tests
docs/     the HUD contract, the dev environment, the design specs and the plans
```

- UI ↔ shell is Tauri IPC; shell ↔ engine is the engine's stdin/stdout. No listener unless the
  Remote HUD is on (TURN ON WITH TAILSCALE, `remote.on`). Then the engine listens on `127.0.0.1`
  and, on Mac and Linux, on a Unix socket in its data folder. It never binds another address.
  Tailscale Serve carries the HUD to the user's tailnet; Jarvis never turns on Funnel.
  Stdout carries frames only; logs go to stderr. The engine exits on stdin EOF; a data-folder
  lock stops a second engine.
- `engine/src/domain/` holds pure rules (`rules.rs`, `dispatch.rs`, `relay.rs`, `qa.rs`,
  `answers.rs`, `commands.rs`): events in, state patch + work out. `engine/src/work/` performs the
  work (real `claude --bg` Workers, GitHub, dev servers). `engine/src/protocol/` is the frame
  contract; its TS types are generated into `ui/src/protocol/generated/`.
- `ui/src/model/hud.ts` composes the view model from the rules beside it, a file per subject;
  components build from shared primitives in `ui/src/components/ui/`
  (`.claude/rules/ui-components.md`), no inline one-offs.
- Design: `docs/design/`; plans and their acceptance records: `docs/plans/`; the plan ledgers:
  `.superpowers/sdd/<plan>/progress.md` (local only: the ledgers are not in the public repository).

## Commands

Full facts (build order, tool paths, real-service rules): `docs/dev-env.md`.

```bash
node shell/scripts/stage-engine.mjs          # before any cargo gate (tauri-build needs the sidecar)
cargo build -p testkit --bins                # fake-github, fake-claude, fake-reviewer, fake-installer, fake-tailscale, stub-ssh
cargo fmt --check
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo nextest run -p jarvis-engine --lib rules          # one module
cargo nextest run -p jarvis-engine -E 'binary(run_workers)'   # one test binary
cargo nextest run -p jarvis-engine -E 'test(a_skip_ends)'     # one test by name
npm test                                     # root: the repository's tests (fixtures, e2e helpers)
npm --prefix ui run check                    # ui: tsc, eslint, class checks, vitest
(cd ui && npx vitest run src/components/QaCard.test.tsx)    # one ui test file
(cd shell && cargo tauri build --debug --no-bundle)           # debug shell for e2e
xvfb-run --auto-servernum npm --prefix e2e-app test -- --spec specs/workers.e2e.mjs
```

Any `cargo nextest/test --workspace` overwrites `target/debug/jarvis-shell`: rebuild the debug
shell after it, and after any engine change, before an e2e run.

## Scoped retesting (never the full suite per change)

- An implementer or a fix round runs fmt, clippy and **only the tests its change touches**
  (`--lib <module>`, the test binaries it added or edited, the ui test files it touched); e2e only
  for the spec(s) the change touches.
- No `cargo nextest run --workspace` and no root `npm test` per task or per fix. The full suite
  runs once, in CI after the push (or once locally before a merge when CI does not cover it).
- Reviewers run only the touched tests, with `CARGO_TARGET_DIR=target/review` (on disk). Never put a cargo target dir under `/tmp`: it is a small RAM tmpfs, and a Rust build there fills it and stops every tool call.
- A brief that asks for the full suite is wrong: fix the brief, not the rule.

## The development loop (subagent-driven)

- The loop is superpowers:subagent-driven-development's own (the maintainer's decision, 2026-11-16): its model
  choice per task, its task review (spec and quality), its fix loop with a scoped re-review per
  round, and its final review.
- Briefs: `.superpowers/sdd/<plan>/implementer-common.md` / `reviewer-common.md` (local only), the task section,
  the plan's Global Constraints, `docs/dev-env.md`, the skills for the folder. Reports ≈15 lines.
- Before dispatching work that depends on a real tool's behaviour (`claude` CLI, GitHub), the
  controller checks that fact first and puts it in the brief.
- TDD: red test first; a report says when a test went green without a red run.
- Implementers never push, never run a real `claude` or GitHub, never touch `~/.claude.json`
  (tests set `CLAUDE_CONFIG_DIR`).
- Parallel worktrees only for tasks with disjoint files, and no more agents that build at once than
  the machine's RAM holds: about 5 GB each, so 3 on 16 GB (`docs/dev-env.md`, Builds in parallel).
  Each worktree keeps its own `target`: never share a cargo target or build dir between checkouts.
  A `rustc` that ended with a signal was ended by the memory guard: run the command again.

## Repository rules

- **Design parity (the maintainer's decision, 2026-11-16).** Every HUD change of the user-flow phases (MVP, P1
  to P6) matches the design canvas "Jarvis user flow"
  (<https://claude.ai/artifact/HtbWVw2mDJQ2YcLZ8csKpV>, the author's private page: ask for access): the board of its screen and the state
  system of board 0.1 (colour says who acts, the word says what, motion says how urgent). A
  task names its board; its review compares desktop (1440×900) and phone (390×844)
  screenshots with the board. "On today's screen" in a plan does not exempt it. Outside
  contributors: match the existing screens; the maintainer checks the change against the boards.

- No organisation names anywhere in the repo (it may go public).
- Rust is pinned to the exact latest stable (`rust-toolchain.toml` = `rust-version` in the root
  `Cargo.toml`, bumped together); Node is LTS (`.nvmrc`, `ui/package.json` engines). Look up a crate
  or npm API the repo does not yet use with context7.
- Every job runs on GitHub's hosted runners (`ubuntu-24.04`, `macos-15`, `windows-2025`); no
  workflow names a self-hosted label or reads a runner variable (the maintainer's decision,
  2026-12-02). CI runs every e2e spec on each push that changes more than documentation (a push of only
  documentation, the list in `app.yml`'s `paths-ignore`, runs the root `npm test` alone, `docs.yml`); the `windows` job runs on a push
  to main and on dispatch, not on a feature branch (the maintainer's decision, 2026-11-29).
