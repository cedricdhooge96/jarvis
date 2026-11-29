# Native app phase 4: releases, the updater, Windows — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The user installs Jarvis on the Mac, the WSL desktop and the Windows PC from a tagged GitHub Release, the app updates itself on a click, and Windows is back in CI and accepted.

**Architecture:** A new `release.yml` workflow builds the helpers, three bundles (with Tauri's updater artifacts) and a `latest.json` for one `v<version>` tag, then publishes the release. The shell gains an `update` module on `tauri-plugin-updater` that finds the latest release through GitHub's REST API (an optional read-only token for the private repo) and installs on the user's click; Settings' About shows it. Windows comes back by turning its CI job on and fixing what fails at its root.

**Tech Stack:** Tauri v2 (`tauri-plugin-updater`), Rust (shell), React 19 + vitest (About), GitHub Actions on the self-hosted runners, Node (release scripts, `node --test`).

**Spec:** `docs/design/2026-11-15-native-app-4-design.md` (approved 2026-11-15). Read it with this plan; its "controller's calls" 1-8 are binding.

## Global Constraints

- Audience: the user only. No Apple notarization, no Windows certificate. Mac stays `signingIdentity: "-"`.
- Smart App Control is off on the Windows PC (the user, 2026-11-15).
- Targets in `latest.json`: `darwin-aarch64`, `linux-x86_64`, `windows-x86_64` only.
- The app version (the one a release tags) lives in `shell/tauri.conf.json` `version` and `shell/Cargo.toml` `version`, bumped together; the engine's own version (`engine/Cargo.toml`, the helpers' build id) is untouched by a release bump.
- A tag is `v<app version>`; a release run fails if the tag exists or differs from the committed version.
- A release's helpers are built in the release run from the tag's commit, never taken from `helpers-v<engine version>`.
- The GitHub token: optional, read-only, kept in the OS keychain (`keyring` crate); on a Linux with no Secret Service, a `0600` file `update-token` in the app data folder (the controller's call: WSLg often runs no keyring daemon). Never in the store, a frame, the protocol, a log line, prefs.json, or the remote HUD.
- Downloads go through the REST API: the manifest and the assets by their API asset URL with `Accept: application/octet-stream` (verified 2026-11-15 on this repo: `browser_download_url` 404 with a token; the API asset URL 200 with a token, 404 without while private).
- An update installs only on the user's click; while a Run is live the click asks first. Nothing restarts silently.
- The updater private key and password exist only in the secrets `TAURI_SIGNING_PRIVATE_KEY` / `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` and the user's password manager.
- Repo rules: no organisation names; pinned crate versions (`=x.y.z`, as `shell/Cargo.toml` does); scoped tests; implementers never push and never run a real `claude` or GitHub (Task 4's tests use a local HTTP server; only the controller touches the real repo's releases).
- "CI green" for an ordinary push stays ubuntu + e2e-app.

## Review Focus

1. **The token leaks.** It must not appear in a log line (the log plugin, `RUST_LOG=debug`, a reqwest error's `Display`), an error string returned to the UI, or a panic message. Task 4 pins: an error built from a failed request with a token carries no token text.
2. **A redirect keeps the token.** The asset API answers 302 to a signed storage URL on another host; the `Authorization` header must not follow it there. Task 4 pins it with a local two-host redirect.
3. **Install while the engine holds the data-folder lock.** After `download_and_install` on Mac/Linux the restarted app must find the lock free (the old engine stopped and waited for), or the new engine refuses to start. Task 4 pins the order: supervisor stopped and joined, then install, then restart.
4. **No update, offline, rate-limited, or a manifest for a missing target.** Each reads as a plain About line ("Up to date", "Cannot reach GitHub: …", "GitHub rate limit: try after HH:MM", "No build for this machine in v…"), never a crash or a spinner that never ends. Task 4 pins the mapping; Task 5 the lines.
5. **A tag on the wrong commit or version.** A hand-pushed `v0.2.0` on a commit whose `tauri.conf.json` says `0.1.0` must fail before any bundle runs. Task 3 pins it.

---

### Task 1: Windows back in CI, green

**Files:**
- Modify: `.github/workflows/app.yml` (`windows`, `bundle-windows`; the ubuntu job's engine cache save the 2026-11-03 change turned off)
- Modify: whatever fails, at its root
- Modify: `docs/dev-env.md` (Windows section), `.claude/skills/jarvis-app/SKILL.md` if a rule changes

**Interfaces:** Produces: a green `windows` job (clippy, `cargo test --workspace --all-features`, root `npm test`, `npm --prefix ui run check`) on `jarvis-windows-1`.

Feedback loop: implementers cannot run Windows; the job runs on every push to the phase branch (`if:` removed, `runs-on` unchanged) until Task 7 decides its trigger. The implementer reads the failed log (`gh run view <id> --log-failed`), fixes, commits; the controller pushes and hands back the next run's result. Only a skip needs the user's ruling; batch skips into one question.

- [ ] **Step 1:** Remove `if: false` from `windows`; add the `npm test` and `ui check` steps; restore what the 2026-11-03 change turned off with it. `bundle-windows` gets `if: github.event_name == 'workflow_dispatch'` (as `bundle-macos`). Commit; the controller pushes.
- [ ] **Step 2:** For each failure: a test that is red on Windows (the CI run is the red run), the root fix, the next run green for it. Path/shell differences are fixed in the test helper or the code, not by `cfg(not(windows))` skips. Include the 1b rulings parked for phase 4 that a Windows run exercises (`docs/plans/2026-11-02-native-app-1b-plan-a-rulings.md` rows T2, T2b, T3, T6): each fixed or recorded in the acceptance file with why it stays.
- [ ] **Step 3:** The job green twice in a row (a flake shows in the second). Record the job's wall time in the ledger (input to Task 7's trigger choice).
- [ ] **Step 4:** Commit per fix group: `fix(<area>): <what> on Windows`.

### Task 2: The updater key and config (controller, with one [HUMAN] step)

**Files:**
- Modify: `shell/tauri.conf.json` (`bundle.createUpdaterArtifacts: true`, `plugins.updater.pubkey`; no `endpoints`: the shell sets them at run time)
- Modify: `shell/Cargo.toml` (`tauri-plugin-updater = "=<latest 2.x>"`, `keyring = "=<latest 3.x>"` with the native backends per OS: check features with context7), `shell/capabilities/main.json` only if the UI calls the plugin directly (it does not: commands only)
- Modify: `docs/dev-env.md` ("The updater key": where it lives, what losing it costs)

- [ ] **Step 1:** The controller runs `npx tauri signer generate -w <scratchpad>/jarvis-updater.key` with a generated password, sets both secrets with `gh secret set` reading from the file / stdin (nothing echoed), copies the public key into `tauri.conf.json`.
- [ ] **Step 2 [HUMAN]:** The user stores the key file and password in their password manager and says so; the controller then deletes the scratchpad copy.
- [ ] **Step 3:** `node shell/scripts/stage-engine.mjs && cargo clippy -p jarvis-shell --all-targets --locked -- -D warnings` passes with the two new crates. Commit `build(shell): the updater plugin and its public key`.

### Task 3: Version bump and the tag check

**Files:**
- Create: `scripts/version.mjs` (`bump <x.y.z>` and `check <tag>`), `scripts/version.test.mjs`
- Modify: root `package.json` (`"version:bump"`, `"version:check"` scripts; the test in root `npm test`)

**Interfaces:** Produces: `node scripts/version.mjs check v0.2.0` exits 0 when `shell/tauri.conf.json` and `shell/Cargo.toml` (and `Cargo.lock`'s `jarvis-shell` entry) all say `0.2.0`, else exits 1 naming each file and the version it holds. `bump 0.2.0` writes all three (the lock entry by `cargo update -p jarvis-shell --offline` or a text edit the test pins) and refuses a non-semver or a version not above the current.

- [ ] **Step 1:** Red tests on a temp copy of the three files: `check accepts a matching tag`; `check names every file that differs` (`v0.2.0` vs `0.1.0` lists `shell/tauri.conf.json: 0.1.0` and `shell/Cargo.toml: 0.1.0`); `check refuses a tag without the v`; `bump writes the three files`; `bump refuses 0.1.0 when 0.1.0 is current`; `bump refuses 1.2`.
- [ ] **Step 2:** Implement; `node --test scripts/version.test.mjs` green.
- [ ] **Step 3:** Commit `build: one script bumps and checks the app version`.

### Task 4: The shell's update module

**Files:**
- Create: `shell/src/update.rs` (finding and installing), `shell/src/update/token.rs` (the token's store), tests in each file's `mod tests` plus `shell/tests/update.rs` (a local HTTP server: two listeners on 127.0.0.1 for the redirect case)
- Modify: `shell/src/lib.rs` (register the plugin and the commands), `shell/src/commands.rs` (the commands), `shell/src/engine/` (a supervisor stop that waits for the engine's exit, if none exists)

**Interfaces:**
- Produces (Tauri commands, camelCase JSON):
  - `update_check() -> Result<UpdateStatus, String>` where `UpdateStatus = { state: "upToDate", current } | { state: "available", current, version, notes } | { state: "noBuild", version } | { state: "unreachable", reason } | { state: "rateLimited", until /* RFC 3339 */ } | { state: "needsToken" }` (`needsToken`: a 404 with no token set, the private repo's answer).
  - `update_install() -> Result<(), String>`: check again, download, verify, stop the engine and wait for its exit, install, restart. A failure before the stop leaves the app running and returns the reason.
  - `update_token_set(token: String) -> Result<(), String>`, `update_token_clear() -> Result<(), String>`, `update_token_present() -> bool`.
- `pub fn latest_manifest_url(release_json: &serde_json::Value) -> Result<Url, UpdateError>`: the API `url` of the asset named `latest.json` in a `GET /repos/{owner}/{repo}/releases/latest` reply.
- Repo slug: `const UPDATE_REPO: &str = env!("JARVIS_UPDATE_REPO")`, set by `shell/build.rs` from `GITHUB_REPOSITORY` when CI builds, else from `git remote get-url origin` (owner/name parsed; the build fails naming both sources if neither gives one). No slug is written in a committed file. The API base is `https://api.github.com`, overridable by the env `JARVIS_UPDATE_API` read at run time, for tests only.

- [ ] **Step 1: Red tests** (`shell/tests/update.rs`, `update.rs`, `token.rs`):
  - `latest_manifest_url_picks_the_latest_json_asset` / `a_release_without_latest_json_is_no_build`
  - `a_check_with_a_token_sends_it_and_finds_the_newer_version` (server asserts `Authorization: Bearer t0k` and `Accept: application/octet-stream` on the manifest)
  - `a_check_without_a_token_sends_no_authorization`
  - `a_404_with_no_token_is_needs_token`; `a_403_with_x_ratelimit_reset_is_rate_limited_until_it`; `a_refused_connection_is_unreachable`
  - `the_token_does_not_follow_a_redirect_to_another_host` (host A 302 → host B; B asserts no `Authorization`) (Review Focus 2)
  - `no_error_text_holds_the_token` (each failing case's `String` checked for `t0k`) (Review Focus 1)
  - `install_stops_and_joins_the_engine_before_it_installs` (a fake supervisor records the order: `stop`, `joined`, `install`, `restart`) (Review Focus 3)
  - `token_set_then_present_then_clear` on the file fallback in a temp dir; the file's mode is `0600` on unix
- [ ] **Step 2:** Run them: fail (module missing).
- [ ] **Step 3:** Implement. The finder: `GET {api}/repos/{repo}/releases/latest` (header `Accept: application/vnd.github+json`, the token if set), `latest_manifest_url`, then `app.updater_builder().endpoints(vec![manifest])` with `.header("Accept", "application/octet-stream")` and the token header, `.build()?.check()`. reqwest drops `Authorization` on a cross-host redirect by default: the test proves it rather than trusting it. Keyring entry: service `jarvis`, user `update-token`; fall back to the file when the keyring answers no backend.
- [ ] **Step 4:** The tests green; fmt, clippy; `cargo nextest run -p jarvis-shell` (the shell's own crate only).
- [ ] **Step 5:** Commit `feat(shell): find and install a release, with an optional token`.

### Task 5: Updates in Settings' About

**Files:**
- Create: `ui/src/model/settings/update.ts` (+ `.test.ts`): status → line, tone and action
- Modify: `ui/src/transport/shell.ts` (`updateCheck`, `updateInstall`, `updateTokenSet`, `updateTokenClear`, `updateTokenPresent` on `ShellApi`), `ui/src/components/settings/AboutSection.tsx` (+ test), shared primitives only (`.claude/rules/ui-components.md`)

**Interfaces:** Consumes Task 4's commands and `UpdateStatus`. Produces `updateLine(status: UpdateStatus | null, now: Date): { text: string; tone: Tone; action: "install" | "token" | "retry" | null }`.

- [ ] **Step 1: Red tests:** `updateLine` for each state: `upToDate` → "Up to date (v0.2.0)"; `available` → "v0.2.1 is ready" + `install`; `noBuild` → "No build for this machine in v0.2.1"; `unreachable` → "Cannot reach GitHub: <reason>" + `retry`; `rateLimited` → "GitHub rate limit: try after 14:05" + `retry`; `needsToken` → "Needs a GitHub token to see releases" + `token`. AboutSection: an "Updates" fact on a desktop, none in a remote tab (`shell === null`); the check runs once when About opens; Install while `view.run` is live opens a confirm ("A Run is live. Install v0.2.1 and restart?") and sends nothing until Yes; the token field is a password input, its value never rendered back, "Token saved" after a set, Clear shown only while one is present.
- [ ] **Step 2:** Run (`cd ui && npx vitest run src/model/settings/update.test.ts src/components/settings/AboutSection.test.tsx`): fail.
- [ ] **Step 3:** Implement from `ui/src/components/ui/` primitives (FactList, the existing button and field primitives, Dialog's confirm). No new primitive unless two places need it.
- [ ] **Step 4:** Green; `npm --prefix ui run check`.
- [ ] **Step 5:** Commit `feat(ui): updates in Settings' About`.

### Task 6: The release workflow

**Files:**
- Create: `.github/workflows/release.yml`; `ci/release/latest-json.mjs` (+ `latest-json.test.mjs`, in root `npm test`)
- Modify: `.github/workflows/app.yml` only to turn the helper build steps into a reusable workflow `.github/workflows/helpers.yml` (`workflow_call`, input `tag`) that both the main-push path (`helpers-v<engine version>`) and the release (`v<app version>`) call; `shell/scripts/stage-engine.mjs`: `JARVIS_HELPERS_FROM_RELEASE` accepts a tag (`1` keeps today's meaning) (+ its test)

**Interfaces:**
- Triggers: `push: tags: ["v*"]` and `workflow_dispatch` (no inputs). Dispatch: read the version, `node scripts/version.mjs check v<version>`, fail if the tag exists, create it on `github.sha`, continue in the same run.
- Jobs: `prepare` (check, tag, draft release `v<version>`) → `helpers` (reusable, uploads the four helper builds to the draft) → `bundle-macos`, `bundle-windows`, `bundle-linux` (each `tauri build` release mode with the signing secrets, `JARVIS_HELPERS_FROM_RELEASE=v<version>`; uploads the installer, the updater artifact and its `.sig`) → `publish` (writes `latest.json`, uploads it, un-drafts: a full release, not a prerelease, so `/releases/latest` sees it).
- `latest-json.mjs <release.json> > latest.json`: from the release's assets (as `gh api repos/{repo}/releases/<id>` returns them) builds `{ version, notes, pub_date, platforms: { "darwin-aarch64": { url, signature }, "linux-x86_64": …, "windows-x86_64": … } }`, each `url` the asset's API `url`, each `signature` the content of its `.sig` asset (downloaded by the job and passed as files). Fails naming a missing platform.
- Bundles: Mac `.app.tar.gz`, Windows NSIS `-setup.exe`, Linux AppImage (plus `.deb`); check the exact updater artifact names and the AppImage-without-FUSE setting (`APPIMAGE_EXTRACT_AND_RUN=1`) against the Tauri docs with context7 before writing the job.

- [ ] **Step 1: Red tests** (`node --test ci/release/latest-json.test.mjs`): `builds three platforms with api urls and signatures`; `fails naming a missing platform`; `ignores the helpers and the .deb`. Stage-engine: `a tag in JARVIS_HELPERS_FROM_RELEASE downloads from that release`.
- [ ] **Step 2:** Implement the script, the stage-engine change, `helpers.yml`, `release.yml`. `actionlint` (in the CI image, else `npx`) clean on all three workflow files.
- [ ] **Step 3:** The main-push helpers path still works: the controller's next push to main (or the phase branch merge) shows `helpers-*` green.
- [ ] **Step 4:** Commit `ci: a tagged release with the updater manifest`.

### Task 7: The first two releases and the update (controller + [HUMAN])

- [ ] **Step 1:** The phase branch merged to main (PR, merge commit). `npm run version:bump 0.2.0`, commit to main, push; dispatch `release.yml`. Fix failures on the branch-of-the-day until `v0.2.0` publishes with three platforms in `latest.json`.
- [ ] **Step 2 [HUMAN]:** The user installs v0.2.0 on the Mac (Gatekeeper "Open anyway" once), the WSL desktop (AppImage; does it start under WSLg?), the Windows PC; pastes a token in About on each.
- [ ] **Step 3:** Bump 0.2.1 (a visible one-line change, e.g. the About version fact), release.
- [ ] **Step 4 [HUMAN]:** On each machine About says "v0.2.1 is ready"; Install; the app restarts on 0.2.1 with its store intact and the engine running. On the Mac: a notification still arrives after the update (design call 8; if not, add the self-signed identity then).
- [ ] **Step 5:** Decide the `windows` job's trigger from Task 1's wall time: keep on every push if under the ubuntu job's time, else dispatch + tag only. Record it in `docs/dev-env.md`.

### Task 8: Windows acceptance (the user, against a checklist)

**Files:** Create `docs/plans/2026-11-15-native-app-4-acceptance.md`.

- [ ] **Step 1:** Write the checklist from: 1a's done-when 3 and 4 Windows lines (`docs/design/2026-10-30-native-app-1a-design.md:337-342`): fixture states, banners, hide to tray, notifications, Quit from the tray and the window, a second launch brings the first forward, engine kill backoff; the `wsl` host kind running a Worker end to end on the fakes and once for real (the user's run); WebView2 playback without a gesture (1a-B line 647's procedure); the Settings mode switch (check first whether 1b's hosts replaced it; if so, record it as superseded with the commit); log rotation at 1 MB on an installed build; Task 7's update lines.
- [ ] **Step 2 [HUMAN]:** The user runs it on v0.2.x; each line pass/fail with a note.
- [ ] **Step 3:** Each fail becomes a fix task (red test first) in this plan's ledger, then a new patch release; the line run again.
- [ ] **Step 4:** Close #21 when every line passes; tick #15/#22; update the native-app-goal memory.
