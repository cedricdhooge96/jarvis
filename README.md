# Jarvis

Jarvis is a desktop app that runs Claude Code agents on your GitHub issues. Each agent works on one
issue, and Jarvis takes its pull request to the merge. You watch all the agents in one window, the
HUD. You answer their questions there, on the computer or on your phone.

Status: early. The version is 0.x, so expect changes.

## What Jarvis does

- **Takes work from GitHub.** Add an iteration, an epic, a label, a project view or a list of
  issues as a batch. Or type a request in your own words.
- **Rates each issue.** Jarvis picks the model and the effort for each issue. A batch asks you
  before its agents start.
- **Runs the agents.** Each agent is a Claude Code session in its own git worktree. Agents can run on
  this computer, in WSL, or on other machines that you reach with ssh.
- **Follows a flow.** Each issue goes through steps: plan, implement, checks, review, manual QA,
  pull request, merge. You can switch steps off, add your own commands and set who decides.
- **Asks you only when it must.** Permissions, plans, QA results and merges come to you as cards.
  The colour tells you who must act. The word tells you what to do.
- **Opens on your phone (Remote HUD).** Turn on the Remote HUD in Settings. Jarvis uses Tailscale
  Serve, so only devices on your own tailnet can open the HUD. Jarvis never turns on Tailscale
  Funnel. If you turn on a Funnel for port 443 yourself, Jarvis turns the Remote HUD off within a
  minute. On a Mac or Linux computer, a phone that is signed in to Tailscale with your own account
  can pair by itself, when Tailscale runs as a system service. Else, and on any other device, you
  scan a QR code and press PAIR on the computer. Jarvis's serve handler stays in Tailscale after
  Jarvis quits: turn the Remote HUD off before you uninstall Jarvis.

## Install

Open the install page, the GitHub Pages site of this repository. Copy the line for your system.
The line has this shape:

```bash
# Mac, Linux and WSL
curl -fsSL https://<owner>.github.io/<repository>/install.sh | sh
```

```powershell
# Windows, in PowerShell
irm https://<owner>.github.io/<repository>/install.ps1 | iex
```

The script downloads the latest release and checks its SHA-256 sum. Then it installs the app for
your user only. It does not use `sudo` and asks for no password. Read `site/install.sh` and
`site/install.ps1` before you run them.

Jarvis updates itself. On Linux, only the AppImage updates itself (the install script installs the
AppImage).

## What you need

- A Mac with Apple silicon and macOS 11.3 or later, Linux or WSL on x86_64, or Windows 10 or 11
  on x64.
- A GitHub account. Jarvis uses the GitHub CLI (`gh`) and `git`.
- A Claude plan that includes Claude Code, or an API key.
- For the Remote HUD only: Tailscale on the computer and on the phone, on the same tailnet, with
  Serve and HTTPS on. The computer must stay on.

You do not need a terminal for the setup. At the first start, Jarvis shows two screens: Machines
and Repositories. If a tool is missing, Install runs the tool's official installer. Sign in runs
the tool's own sign-in.

## How Jarvis works in a repository

Jarvis reads how to work in each repository from that repository: its install and test commands,
its dev server, its reviewers and its board. The first time Jarvis meets a repository, it shows
what it found. You confirm it or change it.

## Build from source

You need Rust (the version in `rust-toolchain.toml`), `cargo install tauri-cli`, Node 24 and, on
Linux, the WebKitGTK packages for Tauri v2. Run these lines from the repository's root:

```bash
npm --prefix ui ci
node shell/scripts/stage-engine.mjs
(cd shell && cargo tauri build --debug --no-bundle)
target/debug/jarvis-shell
```

The tests, the CI jobs and the test tools are in `docs/dev-env.md`.

## Contributing

Issues and pull requests are welcome. Read `docs/dev-env.md` first.

## Read more

- `docs/hud-contract.md`: the messages between the engine and the HUD.
- `docs/design/` and `docs/plans/`: the design specs, the plans and their acceptance records.
- `CLAUDE.md`: the rules for AI coding agents that work on this repository.
- `THIRD_PARTY.md`: the files that come from other projects, and their licences.

## Licence

MIT. See `LICENSE`.
