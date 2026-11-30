# User-flow P5: the private acceptance record

Plan: `2026-11-27-user-flow-p5-plan.md`, Task 18 Step 4. Each check is PASS, FAIL or NOT PROVEN, with its
evidence. Both parts ran on this machine, on 2026-11-28; every check passed but B6b, not proven.

## (a) `install.sh` on a clean Linux machine

Run: `node ci/clean-linux/run.mjs` (`ci/clean-linux/`, `docs/dev-env.md` "The clean Linux machine"), at
`431e4a98`, 2026-11-28 (all seven PASS, 373 s with the build).

- The bundle: the AppImage of that commit, built in the release runner's image (`jarvis-linux-runner:2.338.0`,
  Ubuntu 24.04) with release.yml's bundle command less the updater artifacts, in 354 s on a warm cache (the first build, from an empty volume, failed at linuxdeploy after about 10 minutes: see the note below).
- The release server: a container with no network that serves the AppImage, its `SHA256SUMS` (the line as
  `ci/release/sums.mjs` writes it) and `site/install.sh`.
- The clean machine: Ubuntu 24.04, a user `me`, xvfb, dbus-x11, curl, procps and the desktop's GTK and WebKitGTK
  libraries; no git, gh, claude or FUSE. It shares only the server's loopback, so the one address it reaches is
  `http://127.0.0.1:8080`. It ran `curl -fsSL http://127.0.0.1:8080/install.sh | sh` with
  `JARVIS_INSTALL_BASE=http://127.0.0.1:8080`, on an X display and a session bus.

| Check | Result | Evidence |
| --- | --- | --- |
| Clean machine | PASS | `command -v` finds no git, gh or claude; no `libfuse.so.2`; no `/dev/fuse` |
| No way out | PASS | `curl https://github.com` from the container: unreachable (the network namespace is the server's, which has only its loopback) |
| install.sh ran | PASS | "Installing from http://127.0.0.1:8080", "Jarvis v0.2.1 for WSL (x86_64)", "Checking the download… ok", "Done. Jarvis updates itself from now on.", exit 0; the server logged `GET /install.sh`, `GET /SHA256SUMS`, `GET /Jarvis_0.2.1_amd64.AppImage`, each 200 |
| AppImage in place, checksum verified | PASS | `~/.local/bin/Jarvis.AppImage` sha256 `77b7857b…2a9e` equals the served line's; mode 755 |
| Launcher | PASS | `~/.local/share/applications/jarvis.desktop`: `Exec=env APPIMAGE_EXTRACT_AND_RUN=1 "/home/me/.local/bin/Jarvis.AppImage"` (no FUSE, C8), `Icon=` the extracted icon |
| App starts | PASS | processes `/home/me/.local/bin/Jarvis.AppImage` and `jarvis-shell`, started by install.sh with no terminal input |
| Engine up | PASS | `jarvis-engine serve --data-dir /home/me/.local/share/dev.jarvis.hud …` and its local helper `jarvis-engine host` run; the log says "starting the engine" and no "could not start"; the data folder holds `engine.lock` |

Notes on (a):

- The script says "for WSL": the container shares this PC's WSL2 kernel, whose `uname -r` names Microsoft. The file
  and the install are the same for Linux and WSL.
- An AppImage built on this PC does not start on Ubuntu 24.04: it carries this PC's glibc 2.43 libraries
  (`GLIBC_2.43 not found` in its `libwebkit2gtk-4.1.so.0`). The release builds on the runner's Ubuntu 24.04 image,
  so the harness builds there too. A release must keep building on the oldest Ubuntu it supports.
- The first build in the runner's image failed at linuxdeploy, which is an AppImage and found no FUSE in the
  container; the harness runs it unpacked (`APPIMAGE_EXTRACT_AND_RUN=1`) and installs `file`, as release.yml does.
- Not proven here: the window as a person sees it (xvfb has no screen to look at), and a real Ubuntu desktop with
  no extra package (the container adds the desktop's GTK and WebKitGTK libraries, C8): Task 20's checklist.

## (b) The real first launch (`JARVIS_ACCEPTANCE=p5`)

Run: `DISABLE_AUTOUPDATER=1 JARVIS_ACCEPTANCE=p5 xvfb-run --auto-servernum npm --prefix e2e-app test -- --spec
specs/acceptance-p5.e2e.mjs`, against the debug shell, with the `p5` entry of `e2e-app/acceptance.local.json` (the
test repository). The app's `HOME`, `GH_CONFIG_DIR` and `CLAUDE_CONFIG_DIR` are a new folder under
`target/acceptance/p5/`; its `PATH` has no `claude` and no `gh`; the browser openers only log. The controller relays
the `JARVIS-P5 GITHUB-SIGN-IN` and `JARVIS-P5 CLAUDE-SIGN-IN` lines to the user, who finishes each sign-in in a
browser with the test account, and writes the code Claude's page shows into the `code-file` the line names. The
try's record is `target/acceptance/p5.md` (gitignored); its results go here.

| Check | Result | Evidence |
| --- | --- | --- |
| B1 The throwaway machine: the engine's `HOME`, `GH_CONFIG_DIR` and `CLAUDE_CONFIG_DIR` are the run's folder; no `claude` or `gh` on its `PATH` | PASS | the engine process runs with `HOME`, `GH_CONFIG_DIR` and `CLAUDE_CONFIG_DIR` under the run folder; no `claude` or `gh` on its `PATH` |
| B2 The Machines screen: this machine, ticked by the user; Claude Code and the GitHub CLI not installed | PASS | "This machine" not ticked by itself, then ticked by the try; both tool rows "needs you · not installed · Install · Copy the command" |
| B3 Install of Claude Code by its official installer: the row found, `~/.local/bin/claude` there | PASS | row "Claude Code 2.1.332 · not signed in · Sign in"; `<run>/home/.local/bin/claude` there |
| B4 Install of the GitHub CLI by its official release: the row found, `~/.local/bin/gh` there | PASS | row "GitHub 2.106.0 · not signed in · Sign in"; `<run>/home/.local/bin/gh` there |
| B5 Sign in to GitHub: the code and the device address relayed, "signed in as @<the test account>" | PASS | code and `https://github.com/login/device` relayed; row "found · GitHub 2.106.0 · signed in as @<the test account>"; the login in `<run>/gh-config` |
| B6 Sign in to Claude Code: the address relayed, the code typed into the HUD's field, signed in | PASS | the `claude.ai/oauth/authorize` address relayed; the code typed into the HUD (not logged); row "found · Claude Code 2.1.332 · signed in as <the test account>" |
| B6b Minor 11: a code that Claude refuses leaves the field to paste again (NOT PROVEN unless a code is refused) | NOT PROVEN | the code was accepted at once; no code was refused |
| B7 Continue; the test repository's link pasted on the Repositories screen; Continue | PASS | the link pasted, Continue; one `repoSetup` doc for the repository (Tie All); `setupPassed` set |
| B8 The engine clones the test repository into `~/Repositories/<name>` and writes its trust entry (D12) | PASS | cloned at `~/Repositories/<name>` of the throwaway home; its trust entry `true` |
| B9 Its setup card is asked, answered Looks right, and the repository is confirmed | PASS | the setup card asked (install found, checks found, parts empty, dev server proposed, files to copy empty, PR template empty, reviewers proposed, board empty, permission mode default, allow list proposed), Looks right; the repository confirmed |
| B10 Nothing else ran: no Item, no batch; no `~/.gitconfig` and no `auth setup-git` (P5-R12) | PASS | no Item, no batch; no `.gitconfig` in the throwaway home; no `setup-git` in the engine log |
| B11 The user's own `~/.claude.json`, `~/.claude/` (its credentials and settings), `~/.config/gh/` and `~/.gitconfig` did not change; no terminal used after the start | PASS | size and time unchanged: `~/.claude.json`, `~/.claude/.credentials.json`, `~/.claude/settings.json`, `~/.config/gh`, `~/.config/gh/hosts.yml`, `~/.gitconfig`; the try typed only into the HUD |

Run at `96e91fd0`, 2026-11-28, with the test account (Claude Code 2.1.332, GitHub CLI 2.106.0 from their official
installers), in about 70 s after the two sign-ins.

Notes on (b):

- Two earlier tries stopped on faults of the try, not of the app: the "signed in" match missed the row's glued text
  (`fdb61c96`), and B9 read the setup card's rows from the wrong field (`96e91fd0`). The same commit narrows B11 from
  the `~/.claude/` folder to its credentials and settings: the controller's own Claude Code session writes its
  history in that folder during the try.
- Not proven here: a refused Claude Code code (B6b, Minor 11), and the window as a person sees it (xvfb).

## Going public (Task 19)

- **Step 4, 2026-11-30.** The first public release is v0.3.0 (public repository cedricdhooge96/jarvis, run 46337774006:
  helpers, the three bundles, publish and pages all green). GitHub Pages serves the install page from GitHub Actions at
  `https://cedricdhooge96.github.io/jarvis`; `curl -fsSL <site>/install.sh` serves the script (HTTP 200). One signature
  checked against the public half in `shell/tauri.conf.json`: `Jarvis_0.3.0_x64-setup.exe.sig`, key id
  `cf2c649588a11708`, file signature PASS, global signature PASS. `latest.json` names v0.3.0 and the public repository's
  assets for darwin-aarch64, linux-x86_64 and windows-x86_64.
- **Ruling P5-R54 (Step 6).** No last release from the private repository: the public repository has a new updater key,
  so D18 condition 2 does not hold. The user reinstalls each own machine with the public install command
  (the checklist's "Your own machines"), then revokes the private release token.
- **Step 5 (a), 2026-11-30**, `node ci/clean-linux/run.mjs --site https://cedricdhooge96.github.io/jarvis`, the clean
  container online, the command as a user types it, with no override:

  | Check | Result | Evidence |
  | --- | --- | --- |
  | clean machine | PASS | no git, gh, claude, libfuse.so.2 or /dev/fuse |
  | network reached | PASS | https://github.com reached from the container |
  | install.sh ran | PASS | "Jarvis v0.3.0 for WSL (x86_64)", "Checking the download… ok", "Done. Jarvis updates itself from now on.", exit 0 |
  | AppImage in place, checksum verified | PASS | `9a9f8d2a…87e6837d`, the release's SHA256SUMS line; mode 755 |
  | launcher | PASS | `Exec=env APPIMAGE_EXTRACT_AND_RUN=1 "/home/me/.local/bin/Jarvis.AppImage"` |
  | app starts | PASS | the AppImage runs |
  | engine up | PASS | `jarvis-engine serve`, "starting the engine" |

  The script says "for WSL" because the container runs on this PC's WSL kernel; a real Ubuntu says Linux.
- **Step 5 (b)** (acceptance-p5 on the installed public build, with the real sign-ins): waits for the user, who finishes
  the sign-ins in the browser.

## Known items

- **R26 (board difference).** A tool row that needs the user (not installed, not signed in) is gold with its button,
  as board 0.1 says ("colour says who acts"). Boards 3.3 and 3.9 draw it red. The canvas is to be corrected, not the
  HUD; red stays for a failed install and a wrong account.
- **R30 (board difference).** About keeps its grid and the confirm dialog for "agents are working, install and
  restart?"; the data folder and the log path take the full row. Board 7.3 draws an inline form instead.
- **R35 (board difference).** The machine test's step is named "system", the HUD's one word for what a machine
  runs (P5-R25). Boards 3.9 and 3.10 say "platform".
- **Minor 11 (final review).** A pasted Claude Code code that is refused cannot be pasted again: the row never
  returns to its code field, and the user must Cancel and Try again. Check B6b records what the real `claude` does
  with a refused code.
- **M3 (final re-review 3).** If a machine drops in the middle of a clone, a second clone can be made on another
  machine, so the repository can end with two clones.
