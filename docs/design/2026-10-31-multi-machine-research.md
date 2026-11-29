# Research: one Jarvis UI, several machines

Checked 2026-10-31. "Unverified" marks what I could not confirm.

## 1. What Claude Code offers

**Verdict: no documented surface lets a third-party app start, observe or message a Claude Code session on another machine.** The usable surface is the CLI on the host that holds the clone.

- **Remote Control** (https://code.claude.com/docs/en/remote-control) connects claude.ai/code and the mobile app to a session on your machine. Outbound HTTPS only; the clients are Anthropic's. It needs a full-scope claude.ai login: API keys and `claude setup-token` tokens are refused. I found no documented API for custom clients (unverified).
- **Cross-session messaging** (https://code.claude.com/docs/en/cross-session-messaging) reaches other machines only through Anthropic servers, between two Remote-Control-connected sessions. A WSL 2 session and a native Windows session on the same PC cannot reach each other.
- **Cloud sessions and self-hosted environments** (https://code.claude.com/docs/en/self-hosted-environments): Team/Enterprise beta, queued through Anthropic's control plane, runners poll outbound. Windows runners are unverified. The only programmatic trigger I found, the routine fire endpoint (https://platform.claude.com/docs/en/api/claude-code/routines-fire), is not a session API.
- **Desktop SSH sessions** (https://code.claude.com/docs/en/desktop) are an app feature, not an API.
- **Host-local CLI (what Jarvis can use)** (https://code.claude.com/docs/en/cli-reference, https://code.claude.com/docs/en/agent-view): `claude --bg`, `claude agents --json [--all] [--cwd]`, `attach|logs|stop|respawn|rm`, `claude auth status` (JSON, exit code 1 when logged out). The docs name `agents --json` the supported state reader; `~/.claude/jobs/<id>/` is "not a stable interface". I found no shell command to reply to a background session (unverified).

Gotchas for the host layer:
- `--bg` checks workspace trust and exits with `Workspace not trusted` in a script (v2.1.281), so each clone must be trusted once on its host.
- `--bg` cannot combine with `-p`, so rating and dispatch are separate calls.
- Background sessions are "preserved across sleep but stop if the machine shuts down".
- Every host needs its own login. Credentials are per machine (macOS Keychain, or `~/.claude/.credentials.json` when the Keychain is locked over SSH). Quota is one account's, shared across hosts. A login that expires stops unattended sessions (https://code.claude.com/docs/en/authentication).

## 2. Transport

**(a) System `ssh` with stdio: recommended.** Same shape as the existing `wsl.exe --exec <path> serve`.
- Controller flags: `-o BatchMode=yes -o ServerAliveInterval=15 -o ServerAliveCountMax=3` (a silent host drops in about 45 s) and `StrictHostKeyChecking=accept-new` (https://man.openbsd.org/ssh_config). The user's ssh config, agent and ProxyJump work unchanged.
- Windows host (https://learn.microsoft.com/en-us/windows-server/administration/openssh/openssh_install_firstuse):
  - Install: `Add-WindowsCapability -Online -Name OpenSSH.Server~~~~0.0.1.0`, then `Start-Service sshd` and automatic startup.
  - The default shell is `cmd.exe`. Call the helper by absolute path with no shell syntax, or set `HKLM:\SOFTWARE\OpenSSH\DefaultShell` (https://learn.microsoft.com/en-us/windows-server/administration/openssh/openssh_server_configuration).
  - Administrators' keys go in `%programdata%\ssh\administrators_authorized_keys`, whose ACL allows only SYSTEM and Administrators.
  - `AcceptEnv` and `PermitUserEnvironment` are unavailable, so tokens cannot be pushed from the controller: each host does its own `gh auth login`.
- **Kill on drop:** the helper exits on stdin EOF, which the engine already does. Win32-OpenSSH ties a job object to the session so children die with it (https://github.com/PowerShell/Win32-OpenSSH/issues/1195, seen in a search snippet only).
- **Top unverified risk:** the same cleanup may kill the Claude supervisor that `claude --bg` starts inside that SSH session, which would break "workers outlive the controller" on Windows. Make this the first phase-1b experiment. Candidates: a detached start (see issue #1032) or `claude daemon run` as a scheduled task.
- **VM networking:** Parallels Shared mode puts the guest on a NAT subnet with its own DHCP, and Bridged puts it on the Mac's LAN (https://kb.parallels.com/en/4948). The docs do not say how the host reaches a Shared-mode guest (unverified). Use Bridged or a static lease plus a stable hostname. UTM Shared Network says host and guest see each other (https://docs.getutm.app/settings-apple/devices/network/); Windows guests and IP ranges are unconfirmed.

**(b) Reverse connection: rejected.** The controller would need a listener, which the design forbids. The outbound-poll alternative needs a broker, and the only broker that exists (Anthropic's, for Remote Control) is closed to third parties.

**(c) Tailscale** gives a stable name and NAT traversal. Tailscale SSH serves only on Linux and open-source-client macOS; Windows is not listed (https://tailscale.com/kb/1193/tailscale-ssh). For the Windows VM it is a network layer under OpenSSH Server, not an auth layer.

**Crates:** `openssh` 0.11 wraps system ssh but "only works on unix" (https://docs.rs/openssh/latest/openssh/), which would block a Windows controller in phase 4. `russh` 0.65 (https://docs.rs/russh/latest/russh/) is a pure-Rust client and server, but we would own known_hosts, agent, ssh-config and ProxyJump. Taken: shell out to `ssh` via `tokio::process`. Rejected: russh.

## 3. Prior art (one lesson each)

- **VS Code Remote-SSH** (https://code.visualstudio.com/docs/remote/ssh): the remote end downloads a server; if it cannot, the client downloads and uploads it over the same SSH link. The server runs the work and SSH is only the tunnel. Lesson: ship a version-matched helper over the connection you already have, and fall back to push when the host has no internet.
- **JetBrains Gateway** (https://www.jetbrains.com/help/idea/remote-development-a.html): a backend on the remote host and a thin client whose version must match it. Lesson: keep the file-touching part next to the files, and version-lock both ends (our `hello` check).
- **Buildkite agents** (https://buildkite.com/docs/agent/v3): outbound-only polling, so no inbound firewall rules. Lesson: pull beats push for NAT but needs a broker.
- **GitHub self-hosted runners** (https://docs.github.com/en/actions/reference/runners/self-hosted-runners): jobs route by label, queue up to 24 h with no runner online and then fail. Lesson: route by label (`delphi` goes to the Windows VM) and give "host offline" an explicit deadline, not silence.

## 4. Recommendation

**Model.** A host is a launcher plus a narrow helper, not a special engine mode.
- Local: `exec`. WSL: `wsl.exe -d <distro> --exec <path>`. SSH: `ssh <alias> <path>`.
- WSL stops being "run the whole engine in WSL" and becomes one host kind. That change is deliberate: adding SSH beside the current WSL mode would make two special cases.
- The helper is the same binary with a `host` subcommand and the existing JSON-lines framing and `hello` version check. It runs `claude`, `gh` and `git` as an argv array with no shell string, which avoids cmd.exe/PowerShell/sh quoting.
- Rejected: one `ssh host cmd` per call. Simpler, but needs per-dialect quoting and a round trip each time.

**State.** One dispatcher engine and one store on the controller. Hosts stay stateless, and Claude's own `agents --json --all` is each host's truth, reconciled on every connect as at start today. Config maps each repo to `{host, clone path}`, with `claude`/`gh` paths probed per host.

**UI.** One board with a host badge per item. Cross-repo links stay GitHub's job (issue references, project fields), and Jarvis only shows them. Open trade-off: rate with `claude -p` on the host (sees code, needs the host online) or on the controller (issue text only, always available).

**Failure modes.**
- **Offline host or sleeping VM:** items stay queued, with back-off and "host unreachable since hh:mm" in the HUD. Workers survive sleep, not shutdown.
- **Clock skew:** `startedAt` is host-local, so record the controller's receipt time and trust GitHub timestamps.
- **Credentials:** `claude auth status` and `gh auth status` are the per-host health probes, and a login that expires mid-run needs re-auth.
- **Rate limits:** GitHub's 5,000 requests/hour is per user, pooled across tokens (https://docs.github.com/en/rest/using-the-rest-api/rate-limits-for-the-rest-api). Poll GitHub from the controller only. Hosts never poll.
- **Stale helper:** `hello` shows "helper out of date" and the controller re-uploads it.
