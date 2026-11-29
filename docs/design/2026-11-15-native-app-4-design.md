# Native app phase 4: releases, the updater, and Windows

Issue #21. Status: approved by the user, 2026-11-15.

## Intent

The app is feature-complete for its user (phases 1-3c merged). Phase 4 makes it something the
user installs and keeps current on each of their machines without building it by hand: the Mac,
the Linux desktop (WSL), and the Windows PC, with Windows fully back in CI and accepted.

**Who it is for:** the user only (the user, 2026-11-15). No testers, no public download. The repo
may go public later; nothing here may block that, but nothing is built for it.

## Goals

1. **Windows back.** The `windows` and `bundle-windows` CI jobs run again; the Windows build is
   green; the app is accepted on native Windows and with a `wsl` host kind running Workers
   (carried from 1a, 1b and 2), including 1a's Windows parts of done-when 3 and 4 (fixture states,
   banners, hide to tray, notifications, Quit).
2. **Tagged releases.** One action (pushing a `v<version>` tag, or one `workflow_dispatch`
   button that makes the tag) builds the Mac, Windows and Linux installers and publishes them in
   one GitHub Release with a signed updater manifest (`latest.json`).
3. **The updater.** The installed app learns a newer release exists, says so in Settings' About
   section, and installs it on the user's click (then restarts). Never silent, never forced.

## Non-goals

- Apple notarization and a paid Apple Developer account (the Mac build stays ad-hoc signed,
  `signingIdentity: "-"`; the first install needs Gatekeeper's "Open anyway" once).
- A Windows code-signing certificate of any kind (OV, EV, Artifact Signing: individuals outside
  the US/Canada cannot get Artifact Signing's public trust, and a self-signed one does not pass
  Smart App Control).
- Release notes beyond GitHub's generated ones; a public download page; telemetry.
- An update channel per push to main (rejected: ~20 min of Mac and Windows runner time per merge).

## Anti-goals

- An update that installs without the user's click, or that restarts the app while a Run's
  Worker is mid-start (the click asks first when a Run is live).
- An updater key, or any secret, in the repo or a log.
- A release whose engine sidecar, UI or helpers differ from the tag's commit.

## Constraints

- **Smart App Control is turned OFF on the Windows PC by the user** (decision 2026-11-15; the user reports it off the same day, to be confirmed by the first Windows CI run). This
  is a step the user does by hand before the Windows jobs return; the plan's first task waits on
  it. Defender stays on.
- Self-hosted runners only (`ci/runners/`); "CI green" stays ubuntu + e2e-app on the Docker
  runners for an ordinary push. Windows and Mac jobs: on dispatch and on a release tag; whether
  `windows` also runs on every push is the builder's call after one measured run (cost vs. value).
- Tauri v2 updater plugin (`tauri-plugin-updater`) with its own minisign key: private key and
  password in GitHub Actions secrets; the public key in `tauri.conf.json`. Facts to check with
  context7 before dispatch: which bundle each OS updates from (Linux: AppImage only; Windows:
  NSIS or MSI; macOS: `.app.tar.gz`), `createUpdaterArtifacts`, the `latest.json` shape, and the
  endpoint form for a GitHub "latest release" URL.
- The version lives in one place a release bumps (`shell/tauri.conf.json`, the crates' versions);
  the tag must equal it, and the release job fails otherwise.
- The helpers release `helpers-v<version>` is keyed on the version: a release must build (or
  find) its helpers before it bundles, since `bundle-*` fail on a missing helper target.
- Repo rules hold: no organisation names, pinned Rust/Node, scoped tests, the SDD loop.

## Approaches (the user picked A, 2026-11-15)

| | Release trigger | Update path | Trade-off |
|---|---|---|---|
| **A. Tag + updater** (picked) | a `v*` tag, or a dispatch that makes it | in-app "update ready", installs on a click | the user decides which build is worth installing; runners stay free for e2e |
| B. Each main merge + updater | every push to main | same | always current, but a full three-OS bundle per merge |
| C. Tag, no updater | a `v*` tag | download and run by hand | least code; manual on three machines |

Windows signing route (the user picked "turn SAC off"): rejected a Hyper-V VM runner (acceptance
would not run on the real desktop) and a paid OV certificate (cost, and SAC may still block it
until it earns reputation).

## What the user decided

- Audience: only the user.
- Windows (native and the `wsl` host kind) is in scope for phase 4.
- Smart App Control off on the Windows PC; no Windows certificate.
- Releases by tag with an in-app updater (A).
- **The repo stays private for now; it goes public later** (2026-11-15). Until then the updater
  reaches the private releases with a read-only GitHub token on each machine: a fine-grained
  token (this repo only, Contents: read) the user pastes once in Settings, kept in the OS
  keychain, sent as a header by the shell only, never in the store, the protocol, a log, or the
  gateway's remote HUD. The token is optional: with none set the updater asks without one, so the
  day the repo goes public the same build updates with no token and nothing changes in code.
  Fact to verify before dispatch: a private repo's `/releases/latest/download/...` and
  `browser_download_url` answer 404 even with a token; the manifest and assets must then be
  fetched through the REST API (`/repos/{o}/{r}/releases/latest`, an asset's API URL with
  `Accept: application/octet-stream`), so `latest.json`'s `url`s are API asset URLs (which also
  work unauthenticated once public).

## The controller's calls (from the builder check; the user may overrule)

1. **Helpers at the tag's commit.** The release run builds all four helpers from the tag's
   commit itself and never reuses `helpers-v<version>` from a main push, so a release's helpers
   always match its commit (the anti-goal). Costs Mac and Linux runner time per release only.
2. **Version and tag.** The version is a manual commit beforehand (one script bumps
   `tauri.conf.json` and the crates together). The dispatch reads the committed version, tags
   main's HEAD `v<version>`, builds in the same run (a `GITHUB_TOKEN` tag triggers no second
   run), and fails if the tag exists. A hand-pushed `v*` tag runs the same jobs.
3. **The on-demand `bundle-<run_id>` path stays** for debug acceptance bundles; the release path
   is added beside it, sharing steps where a reusable job makes that cheap.
4. **Targets:** `darwin-aarch64`, `linux-x86_64`, `windows-x86_64` only (the user's machines).
   Linux ships the AppImage (the updater's format) and a `.deb`; whether the AppImage runs on
   the WSLg desktop is an acceptance item, and a change to `ci/runners/linux/Dockerfile` that
   needs the containers rebuilt is a [HUMAN] step.
5. **Windows acceptance is a manual pass by the user**, as in 1a's acceptance files, against a
   written checklist: 1a's Windows parts of done-when 3 and 4, the `wsl` host running Workers, and
   the two items 1a-B parked for phase 4 (Settings' mode switch, WebView2 playback without a
   gesture). `e2e-app` is not ported to Windows (a per-test data-folder seam and a pinned
   msedgedriver are a project of their own; revisit only if the manual pass finds regressions
   the unit tests miss).
6. **The `windows` CI job** runs clippy, `cargo test --workspace`, root `npm test` and
   `npm --prefix ui run check`, on dispatch and on a release tag; whether it also runs on every
   push is decided after one measured run. A Windows failure is fixed at its root by the plan;
   only a skip needs the user's ruling, and those are batched into one question.
7. **The updater key.** The controller generates it (`tauri signer generate`) on the desktop,
   sets `TAURI_SIGNING_PRIVATE_KEY` and its password with `gh secret set` (never echoed), puts
   the public key in `tauri.conf.json`, and hands the private key file to the user for a
   password-manager backup ([HUMAN]: confirm the backup). Losing it means a manual reinstall on
   each machine once; no two-key rotation is built.
8. **Mac permissions after an update.** An ad-hoc signature changes per build, which may reset
   the notification permission. "Notifications still work after an update" is a Mac acceptance
   item; if it fails, the fallback is a free self-signed code-signing certificate in the Mac
   runner's keychain (a stable identity, still no Apple account), added then.

## Left to the builder

- Where the update notice sits in About and its words (house style; built from `ui/src/components/ui`).
- How the engine sidecar is stopped and restarted around an install (the shell already
  supervises it; the data-folder lock must free before the new app starts).
- Which Windows test failures are real bugs vs. path/shell differences in tests; each fixed at
  its root, none skipped without the user's ruling.
- Whether the Linux release ships an AppImage only or AppImage plus `.deb` (the updater needs
  the AppImage; the user's WSL install uses whichever the plan picks, stated in `docs/dev-env.md`).
- The release job's shape (one workflow job per OS reusing `bundle-*`, then one job that writes
  `latest.json` and un-drafts the release).
