# Native app: remote hosts and the remote HUD

Status: draft for the user's approval, 2026-11-09. Epic #15, step 5 (issue #12). Branch `feat/native-app-remote-hosts`; `feat/native-app-3b` is an older, merged name for another plan.

## 1. Why

One Jarvis must drive work on several machines, and the user must reach that Jarvis from anywhere.

- **Remote hosts.** A Worker runs where its clone and toolchain live: the app on one machine, the clone on another.
- **Remote HUD.** The user is at work on a laptop, or out with a phone. Jarvis runs on the desktop at home. They see the same HUD and keep the Run moving: a blocked Worker must not wait until they are home.

One spec, two merges (the user): **Part A, SSH hosts (§4)**, merges first and ends epic step 5. **Part B, the remote HUD (§5)**, is a new epic step on its own branch, and merges after the user's own test on the phone and laptop.

## 2. Goals, non-goals, anti-goals

**Goals**

1. An `ssh` host works as `local` and `wsl` hosts do, on Mac and Linux machines: probe, scan, rating, Workers, relay, QA, dev servers, adoption after a lost link.
2. The app installs a matching helper on such a host by itself, whatever its OS and CPU.
3. Settings adds an SSH host only after a test connection passed.
4. A Settings toggle opens the HUD to a browser. Off by default.
5. A browser on the laptop and on the phone does everything but what could break the host.
6. Every screen works on a phone, the board too.
7. A remote Allow or Deny is marked in the history with the device's name.

**Non-goals**

- SSH hosts on Windows. They move to phase 4 (#21): Smart App Control refuses an unsigned helper, and Win32-OpenSSH may kill a `claude --bg` supervisor with the session (unverified).
- The native Windows app (phase 4). The Linux app in WSL carries the desktop role until then.
- A background engine service. §5.6 keeps it open.
- Browser push with the tab closed. A native remote client: a browser covers both devices.

**Anti-goals: a failure even if it works**

- A port that listens beyond loopback. The engine binds `127.0.0.1` only, with no address setting.
- Any way to reach the Allow button without a device token.
- A second code path per host kind: a host kind differs only in how the helper starts and installs.
- A browser client that can stop or wedge the engine.
- Horizontal page scroll on a phone.

## 3. Decisions

| # | Decision | By |
| --- | --- | --- |
| R1 | Targets now: Mac and Linux hosts; Windows hosts in phase 4 | the user |
| R2 | The app bundles a helper per OS and CPU and uploads the right one over SSH | the user |
| R3 | Real acceptance host: a Docker container | the user |
| R4 | Add a host through a test connection | the user |
| R5 | The remote client is a browser, for laptop and phone | the user |
| R6 | Remote may do everything but the Settings that might break the host | the user |
| R7 | The desktop is the Windows PC, by the simplest way, behind an open toggle | the user |
| R8 | The desktop keeps the normal app running; a background service is rejected for now | the user asked for a Fable-confirmed proposal; Fable confirmed it, with autostart required and the gateway ready for a later attach. Option 3, starting the engine over SSH, is rejected: the Run dies with the link |
| R9 | Network: Tailscale on the desktop, laptop and phone | the user |
| R10 | The full HUD is reflowed for a phone | the user |
| R11 | A remote Allow works, marked remote | the user |
| R12 | The simplest way for R7 is the Linux app in WSL under WSLg | my call: Smart App Control blocks the native build (policy state read: on); WSLg runs here; mirrored networking lets Windows reach WSL's loopback (checked: 200) |
| R13 | The gateway lives in the engine, not the shell | my call. Rejected: the shell, which a later service would have to move it out of |
| R14 | The gateway filters and routes; the actor stays role-blind | my call. Rejected: an origin on every `Inbound::Request`, a wider change with no extra power |
| R15 | Pairing is a typed one-time code; no QR | my call: the engine knows only loopback, so a QR has no URL to encode without one more setting |
| R16 | Token on the WebSocket's first message, kept in `localStorage`; no cookie | my call (Fable's advice): no cookie means no CSRF. Rejected: an HttpOnly cookie, safer against script theft, which the CSP answers instead |
| R18 | Part A merges first; Part B waits for the user's test | the user |
| R19 | QA links on another machine: a per-host QA address when set, else an `ssh -L` tunnel from the app (§4.8) | the user |
| R20 | The phone alerts in-page only for now; real push is a later issue | the user |
| R21 | The container gets a copy of the user's login files for the real test | the user. §6 limits the copy |
| R22 | CI uploads the helper builds to a draft prerelease per engine version; a build downloads them only when asked | my call: the account's artifact storage is full, and release assets are not artifact storage. Rejected: a manual copy off the Mac |
| R23 | An `ssh` helper starts as `host --login-env`, and reads `$SHELL -lc 'env -0'` once, within 10 s, into its own environment | my call: `ssh` gives a non-login shell, which misses Homebrew, nvm and `~/.local/bin`, so a Worker would fail mid-task. Rejected: a per-host PATH setting, which the user must keep in step by hand |
| R17 | The HUD's files come from `--web-root`, not embedded in the engine | my call: embedding reverses the build order (`stage-engine.mjs` runs before `ui/dist` is needed by cargo) and adds a crate |

## 4. Remote hosts (Part A)

### 4.1 Facts checked against a real sshd (2026-11-09)

- `ssh <alias> a 'b c'` joins its arguments and the remote shell splits them again: `'c;echo X'` ran `echo X`. **There is no argv over SSH.**
- A remote exit code passes through; ssh's own failure is exit 255 (unknown alias, refused, timeout).
- Killing `ssh` gives the remote program stdin EOF, so the helper stops as it does on any host.
- A `setsid` child outlives the session, so `exec {detached}` Workers survive the link on Linux.
- A silent host ended `ssh` with 255 at `ServerAliveInterval × ServerAliveCountMax` (6 s at 2 × 2).
- Uploading through stdin works, with no `scp`.

### 4.2 Launcher

```
ssh -T -o BatchMode=yes -o ServerAliveInterval=15 -o ServerAliveCountMax=3
    -o ConnectTimeout=20 -o StrictHostKeyChecking=accept-new -- <alias> '"$HOME/.local/share/jarvis-app/bin/jarvis-engine" host --login-env'
```

- The user's ssh config, agent and ProxyJump work unchanged. `BatchMode` means a key that needs a typed passphrase fails, with ssh's own message as the reason.
- The remote shell splits the command, so every remote command is a fixed string of the engine's own, with no value from settings or the network in it. The shell expands `"$HOME"`, so no home is read or quoted. (POSIX shells; a non-POSIX login shell fails the test connection with its own message.)
- The alias keeps `HostList`'s rule, and also refuses whitespace.
- `hello_timeout` is 30 s.
- `--login-env` (R23): a login shell that fails or takes too long keeps the plain environment and says so in the host's log. It works only because `rating.rs` builds a Worker's `PATH` from `probe.path`; no second `PATH` path is added.
- A shell startup file that prints under non-interactive ssh must not mark a good host down: the client skips lines before the helper's `hello`, and the install's replies read the last line.

### 4.3 Install

`ensure_helper` for `ssh`, on each connect:

1. One fixed call, `uname -sm; "$HOME/…/jarvis-engine" --version 2>/dev/null || echo no-helper`, read by its last two lines, so a banner above them changes nothing, and a shell that exits other than 0 gave no answer. The target comes from `uname`: `Linux x86_64`, `Linux aarch64`, `Darwin arm64`, `Darwin x86_64` map to a bundled build. A failed or other answer is `Unreachable` with why; a Windows machine reads "SSH hosts on Windows come in phase 4".
2. `version_matches`: done.
3. Otherwise the fixed string `find "$HOME/…/bin" -name 'jarvis-engine.new.*' -mmin +10 -exec rm -f {} + 2>/dev/null; f="$HOME/…/jarvis-engine.new.$$"; mkdir -p "$HOME/…/bin" && cat > "$f" && test "$(wc -c < "$f")" -eq <N> && chmod 755 "$f" && mv -f "$f" "$HOME/…/jarvis-engine" || { rm -f "$f"; exit 1; }`, the build on stdin. `<N>` is a `u64` the engine formats from the build's size, so no value from settings or the network reaches the shell. A killed `ssh` gives `cat` a clean end (§4.1), so the count is what keeps a cut upload from replacing the helper; `$$` lets two installs run side by side. The first `find` removes the copies of a cut upload (a killed engine skips the `rm`) that no write has touched for 10 minutes, the longest upload, so a second install's copy stays. A build missing from the bundle (a dev build) is `OutOfDate`, as `wsl` has it. The placeholder check is per target: an ELF test alone would read a Mach-O build as a placeholder.
4. `--version` again, and `hello`'s protocol check. An upload that lands and does not answer (a `noexec` home, a killed darwin binary) is `OutOfDate` with why, and the supervisor sends no build again until a Rescan or new settings: each retry only looks, so a helper the user put there still connects.

`helper_in` and the `~/.local/share/jarvis-app/bin/jarvis-engine` location are shared with `wsl`. **One install path:** `serve --helpers-dir <dir>` holds `<target>/jarvis-engine`; it replaces `--linux-helper`, `engine_launch` passes it on every OS (today only Windows), and `wsl` takes its `x86_64-unknown-linux-musl` from there. Say the removal in the commit.

### 4.4 Builds

Four targets: `x86_64-` and `aarch64-unknown-linux-musl`, `x86_64-` and `aarch64-apple-darwin`, all added to `rust-toolchain.toml`.

- **Where they build.** The Docker runners build the Linux pair (`helpers-linux`): `x86_64` with the `musl-tools` it has, `aarch64` with `cargo-zigbuild` and zig, both pinned by version and SHA-256 in the runner image (`ring` and `cc` need a C cross compiler). It could not be tried on the PC (the download was refused there), so the first push to `main` proves it; if it fails there, Part A ships three targets and says so here. `jarvis-mac` builds the Mac pair and runs `--version` (`helpers-mac`).
- **Where they go (R22).** On a push to `main` only, uploaded with `--clobber` to the draft prerelease `helpers-v<CARGO_PKG_VERSION>`. `version_matches` compares that same version, so it is the key.
- **How they reach a build.** `stage-engine.mjs` keeps its default, no network: it stages what `JARVIS_HELPERS_DIR` holds and warns about the rest, and on Linux a local x86_64 musl is enough for dev and the Docker test. `JARVIS_HELPERS_FROM_RELEASE=1` downloads them with an authenticated `gh`; no gate depends on it, and the bundle jobs set it, so a release carries the four builds and no placeholder (a target the release lacks fails the stage). A Linux bundle config gains the helpers as resources.

Signing and release CI stay in phase 4; a darwin helper written by `cat` has no quarantine flag and an arm64 one carries the linker's ad-hoc signature (unverified until `helpers-mac` runs: it runs the arm64 build as the install writes it, `cat` then `chmod 755`).

### 4.5 What falls away

`SSH_NOT_YET`, the early return in `Supervisor::run` (`host/mod.rs:729`) and the launcher's `Err` arm are deleted. Comments that call an `ssh` host's supervisor "ended" are fixed. Nothing above the host layer changes: `HostClient`, Workers, rating and QA already name a host. The research's open point, where `claude -p` runs, is answered by the code: on the clone's host.

### 4.6 Failure

- Unreachable: `Unreachable { since, reason }` with the existing back-off, the reason ssh's last stderr line on exit 255. Today nothing can read that: `HostClient` sends stderr to tracing, drops the child without its status, and a lost link is `HostError::Gone`, "the helper exited". So the **client** keeps a stderr tail and awaits the exit, and `Gone` carries the code and the tail, as `ServeExit.stderr_tail` does. Items stay queued; `ready_host` waits.
- Sleep or shutdown: as the research says, Workers survive a sleep, not a shutdown; reconcile handles both on connect.
- Clock: `CLOCK_SKEW` is 60 s, and a host further off would have its new rows filtered, so a start fails. `probe` gains the helper's clock (a `HELPER_PROTOCOL` bump goes with the engine's version, and `wsl.rs`'s pin); more than 45 s off is `Unreachable` with "this machine's clock and the host's differ by <n> s; fix the one that is wrong", which blames no side, as a controller in WSL2 may be the one that drifted. The refusal comes after the login read and the scan, so the host's clones and logins are known and Items wait for a host that is down, rather than fail as if no host held the clone; the back-off's next connect that finds the clocks agree needs no command. Rejected: widening the skew, which weakens the adoption rule.
- Logins: `claude` and `gh` per host, existing probes. Not pushed from the controller.

### 4.7 Settings

`Add SSH host`: an alias field and **Test**. A new `host.test {req, kind, settings}` request (no state changes) runs the real connect path on a throwaway client, spawned on the runtime and answered through `Inbound::Engine` with its `req` as a `RunResult` is, since inside the actor's synchronous `handle` it would freeze every reply and snapshot for up to 90 s. It replies with ordered steps, each `{step, ok, warn, detail}`: reach, platform, helper (installs it if needed, and says so), clock, `claude`, `gh`, logins, clones found. **Add** is enabled only for the alias whose test passed; changing the alias disables it. A login or tool missing, or no clones found, passes with a warning, since the user may fix it after adding; no reach, platform or helper does not pass, nor a clock more than 45 s off, as such a host is `Unreachable` (§4.6), nor a login or clone read that fails or times out.

### 4.8 QA links on another machine

A Worker's `QA:` URL is `localhost:<port>`, which on an `ssh` host finds nothing from the controller. Two ways, by the host's settings:

- **QA address.** `HostSettings.qaAddress`, optional, on any host kind: a host name such as its Tailscale name, one word of `[A-Za-z0-9.-]`. The HUD model shows the QA link with `localhost`, `127.0.0.1` or `[::1]`, in any case, replaced by it (`fixtures/port-cases/qa-link.json`, which the engine's tunnel reads too). The Worker's own checks still use the URL as written. It works from every device that reaches the address, so Part B's remote browser uses it too, and the desktop's own hosts can set one. Tailscale is the user's way to reach it, and the app does not depend on it. **The dev server must listen beyond localhost** (`--host` in the profile's `devServer.command`): Settings says so beside the field, and a refused link is the user's to fix.
- **Tunnel.** With no QA address, while an Item's `qa` Question is open on an `ssh` host, the engine runs `ssh <launcher's flags> -o ControlPath=none -o ExitOnForwardFailure=yes -L <port>:127.0.0.1:<port> -- <alias> cat` and the link stays as written. `ControlPath=none` keeps the forward in this call: a user's `ControlMaster` would set it up in the mux master, which keeps the port after the call ends; the helper's link keeps the user's config. A link to `[::1]` is forwarded to `127.0.0.1` too. A port below 1024 runs no `ssh`: its line says "a port below 1024 needs root on this machine; set a QA address". `cat` is a fixed word, and the tunnel's stdin is a pipe the engine holds, not `-N`, which reads no stdin: an engine killed by SIGKILL closes the pipe, `ssh` passes the EOF, `cat` ends, the session ends and the port is free. It ends when the Question goes, the host is lost or the Run stops, and comes back on the next `qa`. A local port that is taken, or a tunnel that fails, is a line on the Item with why, once per Question round, and QA can still be answered. A tunnel that ends while it is wanted tries again after 5, 15 and 60 s, then stays failed with its line; one that ran for 60 s or more starts those tries over. Only the home app gets this: a remote browser sees "this link opens only on the desktop, or set a QA address".

This is the one place an `ssh` host differs beyond how its helper starts; §2's anti-goal allows it because no other kind has the problem.

## 5. Remote HUD (Part B)

### 5.1 Shape

```
phone / laptop browser ──HTTPS── Tailscale ── tailscale serve (Windows) ── 127.0.0.1:<port>
                                                                               │ mirrored net
home app (WSLg) ── Tauri IPC ── shell ── stdin/stdout ── engine ── gateway ────┘
```

This ends the rule "no localhost server". Replace it in `CLAUDE.md`, the skill and the contract with: no listener unless the user opens the toggle; never beyond loopback.

### 5.2 Gateway

An engine module, `engine/src/gateway/`, started and stopped at runtime by the stored setting. It serves `--web-root` statically (the HUD's files hold no secret) and one WebSocket at `/ws`. A bind failure is shown in Settings and stops nothing else.

**Connection**

1. `Origin`'s host must equal the request's `X-Forwarded-Host` when present, else its `Host`, else refused at the upgrade. A missing `Origin` is refused. A browser cannot forge either on a WebSocket. With no `X-Forwarded-Host`, `Host` must be a loopback name with the gateway's port, which ends DNS rebinding for direct access (plan Ruling RB-10); behind a proxy rebinding gets no token, since the token sits in the real origin's `localStorage`, and a code allows 5 tries in total, across connections. Unverified: what `tailscale serve` sends, so Part B's first task checks it on a real tailnet; the token is the gate either way.
2. The first message is `{token, protocol}`, within 10 s. A bad token closes the socket; a protocol other than the engine's closes with a "reload" code.
3. The socket then gets the current snapshot from the `watch`, and each newer one.

**Three rules that protect the engine**, each with a test:

- **The gateway never forwards a client's `hello`.** `Actor::hello` on a mismatch ends the engine with exit 3, which the shell does not restart, so one old tab would kill it. No per-connection `hello` also means no re-publish on each reconnect.
- **One gatekeeper for every client.** `shell/src/commands.rs::send_json`'s checks (no `hello`, no `shell-` ids, the size limit) move into `engine/src/protocol/`, and the shell and the gateway both call them. It also refuses a `web` id on stdin, whose reply would be routed to a connection and lost, and any inbound `approval` that carries `via`.
- **Req ids are rewritten.** The HUD's ids are deterministic (`withdraw-<id>`), so two clients collide. Inbound `req` becomes `web<conn>-<req>`; a router on the engine's event queue sends such a reply to that connection with the prefix stripped, and every other reply to stdout. `notify` stays on stdout: the HUD reads no `notify` frame, and a browser's banner comes from the snapshot's transitions (plan Ruling RB-11). A client may not send a `web` prefix.

Each connection keeps `writer.rs`'s invariant: the newest snapshot is written before a reply. A slow phone skips stale snapshots, as the `watch` already allows. Frame cap as the engine's, 32 MiB.

**Roles.** A pure `Request::remote_allowed` in `protocol/` refuses `hosts.set`, `host.test`, `gateway.*`, `profile.put`, `profile.remove` and `dev.apply` with `invalid` and a reason. The HUD shows those Settings sections read-only on a remote client (values as text, a lock line, no add or remove control: a phone shows no tooltip, plan Ruling RB-22), and hides the engine banner's Restart, which is the shell's. The rest, `settings` and `repoSettings` included, is allowed.

**Remote mark.** After the gatekeeper, the gateway writes the device's name onto an `approval` doc as a new engine-set `via` field, so neither the home HUD nor a browser can forge one. A device name is 1 to 64 characters with no control character, since it lands in history lines. The "allowed:" and "denied:" history lines add ` (remote: <device>)`, and the card shows the doc's `via`; the notes `relay::allowed_note` and `denied_note` stay as they are, since three rules compare them by equality (plan Ruling RB-1).

### 5.3 Devices

- `gateway.set {enabled, port}`, `gateway.pair {name}`, `gateway.revoke {device}`, home only, stored like hosts. The snapshot gains `gateway {enabled, port, listening, error, devices: [{id, name, pairedAt, lastSeenAt}]}`, the same for every client: names are no secret, the hashes stay out, and one shared snapshot keeps `writer.rs`'s dedupe.
- `gateway.pair` replies with a one-time code of 8 characters from a 32-letter alphabet, 5 minutes, single use, at most 5 tries, in memory only.
- A browser with no token shows a pair screen that asks the code; the name was given at home with `gateway.pair` (plan Ruling RB-3). Over the socket it receives a 256-bit token, kept in `localStorage`. The store holds the SHA-256 only.
- `gateway.revoke`, and turning the toggle off, close the affected sockets at once. Off keeps the devices; on again needs no new pairing.

### 5.4 WebTransport

`ui/src/transport/web.ts` implements `Transport`, chosen in `main.tsx` when `!isTauri()`.

- It makes the frames the shell makes today: a new generation per connect, `{kind: "engine"}` statuses on open and close, pending sends failed with `engine_restarted` so the store's one resend applies. `rev` compares within one engine generation only, so the generation is what stops a restarted engine's lower `rev` being read as old.
- Reconnect with back-off, at once on `visibilitychange` and `online`, which a phone needs.
- `putAsset` and `getAsset` use the frames with base64. `ShellApi.restartEngine` does not exist on this transport.
- The gateway sends the CSP the Tauri config has, with `connect-src 'self'`, since a stored token rests on it. Check `style-src 'self'` and `blob:` in a plain browser.
- A new Question raises an in-page banner and a sound while the page is open (R20), since phones refuse a plain `Notification`. `audio/player.ts`'s autoplay stays gated by a user gesture. Saving a file uses a blob link.

### 5.5 Phone layout

Every screen at a 390 × 844 viewport with no horizontal page scroll and touch targets of at least 44 px. The hex board keeps its identity but reflows; how is the builder's, through the house primitives. Hover-only information gets a touch path. A `model/geometry` test covers the reflow; a Fable agent judges screenshots of every fixture state ([judge by Fable]); the user may overrule.

### 5.6 The desktop

A release build of the Linux app in WSL under WSLg (`cargo tauri build --no-bundle`; a debug build passes `--dev`), with the Windows side started by one documented line: a Startup-folder shortcut running `wsl.exe -d <distro> --exec bash -lc <app>`. The login shell matters: without it the local helper's `PATH` misses `~/.local/bin`, and the desktop's own host rates `no claude`. Task 1 of Part B checks that `--no-bundle` places the resources where `--helpers-dir` and `--web-root` look. Autostart is required (Fable): a reboot otherwise leaves remote dark with no recovery from the laptop. Sleep on the PC's power settings is the user's, and `docs/dev-env.md`-style setup notes say so: a sleeping desktop is unreachable. The same notes give `tailscale serve --bg <port>` on Windows.

Unverified, for Task 1: whether WSLg shows a tray. If it does not, **closing the window must not hide the app with no way back**: on a session with no tray, Close minimises.

The gateway is built so that a shell could later attach through it, which makes a background service an addition rather than a rewrite. Nothing else is done for that now.

## 6. Tests and acceptance

**Automatic, in CI**

- Pure: launcher argv, the word rule, target mapping, `remote_allowed`, req rewriting and routing, pairing tries and expiry, Origin rule, `via` notes.
- A stub `ssh` in `testkit` (no daemon: the Docker runners may not run one) that drops the flags and runs the command on the machine, for install, reconnect, exit 255 and `host.test`.
- `e2e-app/specs/ssh-host.e2e.mjs`: add through a test, a fake Worker on that host, a lost link, adoption with no second `--bg`, the tunnel's argv and its end, a link with a QA address.
- Part B: a UI spec against a real engine's gateway on the fakes: pair, Allow marked remote, a second client, a refused `hosts.set`, an engine restart and reconnect, a revoke, an old tab's protocol that leaves the engine running.
- Part B: the phone viewport over every fixture state.

**On demand, by the controller**

- `JARVIS_ACCEPTANCE=ssh`: real `ssh` to a Docker container running sshd with real `claude`, `gh` and a clone of the test repository; one real Worker, its link cut and restored, adopted, to an open PR. The controller alone copies the user's `claude` and `gh` login files into a container volume, never into the image, never into the repo or a log, and removes the volume when the test ends (R21). Record: `docs/plans/`. This proves less than two machines (the user's choice): same CPU, same OS, a local network. The Mac helper is proved only by CI's `--version`.
- Part B's gate, before its merge: the real desktop chain, WSLg app, toggle, `tailscale serve`, the user's phone and laptop. **This needs the user**: Tailscale is not installed yet, and only they hold the devices. Part A does not wait for it.

## 7. Left to the builder

The WebSocket and HTTP crates (few and small; `tokio` is there), the board's reflow, the stub's shape, the task order, the store migration, the setting's default port, and how `host.test` shares `connect`.

## 8. Known limits in the first version

- No alert while the page is closed: a closed phone page tells nothing.
- A dev server that listens only on localhost is unreachable through a QA address. A Worker starts its own server, so its port's binding is the Worker's unless the prompt or profile says otherwise.
- Autostart runs at sign-in. After an unattended reboot, such as a Windows Update, the PC waits at the lock screen and remote stays dark until the user signs in.
- The app in WSL needs WSL running, and the desktop awake.
- A stolen unlocked device can press Allow until `gateway.revoke`; there is no second factor (R11).
- Tailscale's identity is not read: the device token is the gate. One more layer, Tailscale, is in front of it.
- A QA tunnel forwards to `127.0.0.1` on the host: a dev server that listens on `::1` only is not reached through it.
- A dev build stages only the helper builds `JARVIS_HELPERS_DIR` holds: a `wsl` or `ssh` host of any other target stays out of date on it. A bundle stages all four from `helpers-v<version>` and fails without one.
- A QA tunnel past its tries stays failed for that Question round, even once its host is back, and a second Item's Question on that tunnel gets no line of its own: the next `qa` round starts it over.
