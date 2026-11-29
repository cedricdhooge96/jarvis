# Jarvis

Jarvis is a desktop app that does your GitHub work with Claude Code. You add work: an
iteration, an epic, a label, a project view or a list of issues (each a batch), or your own words.
Jarvis rates each item, starts a Claude Code agent for it, and follows the pull request until it is
merged. You watch the work in one window, the HUD. You answer the agents' questions and send commands
from there.

## Install

Open the install page, the GitHub Pages site of this repository, and copy the line for your
system. The line has this shape:

```bash
# Mac, Linux and WSL
curl -fsSL https://<owner>.github.io/<repository>/install.sh | sh
```

```powershell
# Windows, in PowerShell
irm https://<owner>.github.io/<repository>/install.ps1 | iex
```

The script downloads the latest release, checks its SHA-256 sum and installs it for your user. It
does not use `sudo` and asks for no password. Read `site/install.sh` and `site/install.ps1` before you run them.

## What you need

- A machine: a Mac with Apple silicon, Linux or WSL on x86_64, or Windows 10 or 11 on x64. Agents
  can also run on other machines that you reach with ssh, or in WSL.
- A GitHub account. Jarvis uses the GitHub CLI (`gh`) and `git`.
- A Claude plan that includes Claude Code, or an API key.

You do not need a terminal for the setup. At the first start, Jarvis shows two screens: Machines
and Repositories. On a machine that is not ready, Install runs the tool's official installer and
Sign in runs the tool's own sign-in.

## How Jarvis works in a repository

Jarvis reads how to work in each repository from that repository: its install and test commands,
its dev server, its reviewers and its board. The first time Jarvis meets a repository, it shows
what it found and asks you to confirm it.

## Build from source

The build steps, the tests and the tools are in `docs/dev-env.md`.

## Read more

- `docs/hud-contract.md`: what the engine and the HUD exchange.
- `docs/design/`: the design specs. `docs/plans/`: the plans and their acceptance records.
- `CLAUDE.md`: how the repository is developed.
- `THIRD_PARTY.md`: the files that come from other people, and their licences.

## Licence

MIT. See `LICENSE`.
