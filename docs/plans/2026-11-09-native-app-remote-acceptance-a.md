# Remote hosts, Part A: acceptance

Run 2026-11-09 by the controller, `JARVIS_ACCEPTANCE=ssh` (`e2e-app/specs/acceptance-ssh.e2e.mjs`), on the user's test repository. The full record, which names the repository and the PR, is `target/acceptance/ssh.md` (gitignored).

**Result: passed.**

| Proved | How |
| --- | --- |
| Add SSH host through its Test over a real `ssh` | All eight steps ok: reach, platform `Linux x86_64`, helper uploaded (0.4.0) and answering, clock, `claude` 2.1.319, `gh`, logins, one clone found |
| The trust key written on the host | The trust `confirm` Yes wrote the key into the host's `.claude.json` |
| One real Worker on the host | `gh-1` started on the ssh host, ran a QA round through the app, opened a PR |
| A cut link | Every sshd stopped for 60 s: the host row read ssh's own reason ("Connection to 127.0.0.1 closed by remote host.", then "Connection reset by …"); connected again 21 s after the restore; reconciled again; the Worker kept its id; no second `--bg` |
| Clean up | The Worker stopped in the container, the PR closed with its branch deleted, the container, network, volume and key removed |

**What it does not prove** (spec §6): two machines (the container shares this PC's CPU and kernel, over Docker's loopback port); the Mac helpers (CI's `--version` only); the user's own ssh config, agent and ProxyJump; a silent link (the cut ends the session at once; the 45 s ServerAlive timeout is the engine's tests'); sleep, reboot or clock skew of a real host; Windows hosts (phase 4).

**The logins** were bind-mounted from this machine (the user's ruling): `claude`'s credentials read-write, `gh`'s `hosts.yml` read-only. The credentials file was not rewritten during the run, so whether `claude` refreshes it by rename (which a single-file bind refuses) stays unknown; `run.mjs up --copy` is the fallback.

**On the way:** two earlier tries failed for harness reasons, each fixed and re-run: a helper freshness check by mtime (replaced by cargo's own build), and a container without Node for the test repository's dev server (Node 24 added; a timed-out step now records every Item's `next`). Both runs' teardown removed the container, volume and key.
