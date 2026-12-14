# Development environment: the commands that work

The facts an implementer would otherwise rediscover each session. Keep this file true; a step that
changes here changes in the same commit.

## Build and run from source

What you need: Rust (`rust-toolchain.toml` sets the version) and `cargo install tauri-cli`; Node 24
(`.nvmrc`); on Linux, the WebKitGTK packages that Tauri v2 needs; for a batch, `claude`, `gh` and
`git` on the machine that holds your clones, signed in.

```bash
npm --prefix ui ci
node shell/scripts/stage-engine.mjs
(cd shell && cargo tauri build --debug --no-bundle)
target/debug/jarvis-shell
```

The gates are in "Gates" below. `npm test` at the root runs the repository's own tests: the
fixtures, the e2e helpers, the scripts and the check that no file names a deleted path.

### The debug build's data folder (issue #15)

A debug build (`debug_assertions`: `cargo tauri build --debug`, `cargo tauri dev`, `cargo build`,
`cargo run`, the e2e app, a debug acceptance bundle) runs under its own identifier,
`dev.jarvis.hud.debug`, so it never opens the release app's store. No Tauri CLI command merges a
debug-only config (only `tauri.<os>.conf.json` and `--config`), so the shell sets it on the
generated context before the app is built (`shell/src/identity.rs`); `tauri.conf.json` and
`release.yml`'s `--config` merge keep `dev.jarvis.hud`. What follows the identifier at run time
follows it: the data folder (`~/.local/share/dev.jarvis.hud.debug` on Linux,
`~/Library/Application Support/dev.jarvis.hud.debug` on macOS, `%APPDATA%\dev.jarvis.hud.debug` on
Windows: the store, `prefs.json`, the gateway's socket), the log folder (on Linux
`<data folder>/logs/Jarvis.log`, on macOS `~/Library/Logs/dev.jarvis.hud.debug`), the webview's data
folder (Linux, Windows) and the single-instance plugin's name, so a debug build runs beside the
installed app. A macOS debug bundle's `Info.plist` keeps `dev.jarvis.hud` (notifications,
`NSUserDefaults`). The bare engine's default folder off Linux is `dev.jarvis.hud.debug` in a debug
build too (`serve::default_data_dir`). The e2e harness writes a scenario's store under
`$XDG_DATA_HOME/dev.jarvis.hud.debug` (`e2e-app/wdio.conf.mjs`).

`--seed` needs `--dev`. A seed marks what it wrote (the state's engine-only `seeded`); a release
engine (no `--dev`) sets each fixture doc aside at its start, into `seeded-inbox.json` beside the
store, and asks the test data card while the seed's Items are there (`docs/hud-contract.md`,
"Seeded data"). A store seeded before the mark is known by the fixtures' inbox ids alone.

## Build order

1. `node shell/scripts/stage-engine.mjs` before any `cargo` gate (tauri-build needs
   `shell/binaries/jarvis-engine-<triple>`). It also stages the helper builds into
   `shell/resources/helpers/<target>/jarvis-engine`, with no network: what `JARVIS_HELPERS_DIR`
   holds in that same `<target>/jarvis-engine` shape, a placeholder and one warning for the rest.
   A dev run needs none of them: a host whose helper is not this build stays out of date.
   `JARVIS_HELPERS_FROM_RELEASE=1` (not with `JARVIS_HELPERS_DIR`) downloads instead the four builds
   CI uploaded for this engine version, the draft prerelease `helpers-v<version>`, with an
   authenticated `gh`, into `target/helpers-release`; `JARVIS_HELPERS_FROM_RELEASE=v<x.y.z>`
   downloads from that release instead (`release.yml` builds its own helpers into its draft
   `v<app version>`), and any value but unset, empty, `0`, `1` or `v<x.y.z>` is refused. The bundle
   jobs (`bundle-macos`, `bundle-windows`, `release.yml`'s three) and the controller set it, never a
   gate. An asset whose header names another
   CPU than its target (ELF `e_machine`, Mach-O `cputype`) is left out with a warning, and from the
   release a target with no build fails the stage (a release ships no placeholder); stage a
   partial set through `JARVIS_HELPERS_DIR`. With no `ui/dist` it makes that folder empty: the
   bundle's `web` resource is `ui/dist` (the HUD the gateway serves), tauri-build fails on a
   resource path that does not exist and skips an empty folder. With `--release` it refuses a
   missing `ui/dist/index.html` instead (a release ships no empty web root). It also removes from
   `<target dir>/<profile>/web`, tauri-build's copy, what `ui/dist` no longer holds (tauri-build
   deletes nothing there), so run `npm --prefix ui run build` before the stage when the UI changed.
2. `cargo build -p testkit --bins` builds `target/debug/fake-github`, `target/debug/fake-claude`,
   `target/debug/fake-reviewer` (a command reviewer's stub, `codex` or `gemini` by the name it is
   linked as), `target/debug/fake-installer`, `target/debug/fake-tailscale` and
   `target/debug/stub-ssh`.
3. The debug shell for `e2e-app`: `cargo tauri build --debug --no-bundle` in `shell/` (`npx tauri`
   is not on the reference dev machine: WSL2 with Ubuntu). Its beforeBuildCommand runs `stage-engine.mjs --release`, but the Tauri CLI
   sets `TAURI_ENV_DEBUG=true` for a `--debug` build, and the stage then builds the debug engine
   (`releaseStage`): the debug shell carries the debug engine, whose local helper takes the fakes'
   `--install-base` (a release helper refuses it). The on-demand acceptance bundle (`app.yml`, `tauri build
   --debug` when `inputs.debug`) carries the debug engine too: about 383 MB, its `debug_assert`s on;
   its remote helpers still come from the release and refuse any base. Any `cargo test --workspace` or `cargo nextest run
   --workspace` overwrites `target/debug/jarvis-shell`, so rebuild the shell after it and before an
   e2e run.

## Gates

The whole set; a change runs only what it touches (CLAUDE.md, Scoped retesting).

- `cargo fmt --check`
- `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`
- `cargo nextest run --workspace --all-features` (about 35 s; `cargo test` takes about 85 s). It
  runs 16 tests at once on any machine (`.config/nextest.toml`, `test-threads`: most tests wait on a
  fake, so 16 fit on 4 cores), with no `retries`: a test that fails under load has a timing
  assumption to fix. The
  repository has no doctests today (checked 2026-11-29: `cargo test --doc` runs 0), so nextest misses
  nothing; CI runs nextest too, and `cargo test --doc --workspace --all-features --locked` beside it,
  because nextest never runs doctests and a later one must not be lost.
- The CI jobs install nextest 0.9.150 (the version `.config/nextest.toml` requires). The Linux job
  uses `taiki-e/install-action`, pinned by SHA, with no fallback to a compile. The Windows job
  downloads nextest's release zip and checks its SHA-256 in Windows PowerShell 5.1, because
  install-action needs PowerShell 7, and the job keeps to 5.1 so that it also runs on a runner
  without 7. The runner images do not have nextest.
- The `aarch64-apple-darwin` clippy does not build on the reference dev machine (the C build scripts of `ring` and
  `objc2`). It runs on the dispatch-only `macos` CI job.
- `npm test` at the root; `npm --prefix ui run check` for `ui/`.
- A change to a UI–engine frame: `cargo nextest run -p jarvis-engine --lib export_bindings`
  rewrites `ui/src/protocol/generated/`; then bump `PROTOCOL_VERSION` in
  `engine/src/protocol/mod.rs` and `ui/src/protocol/version.ts` together, add the row
  `(<new number>, "<hash>")` that `--lib protocol`'s
  `the_bindings_change_only_with_a_new_protocol_version` prints to the test's
  `BINDINGS_BY_PROTOCOL`, its one pin. A new hash under the same number fails that test; the rows count up to `PROTOCOL_VERSION`, and an existing row is never edited (a test
  cannot see that edit: a reviewer must).
- `e2e-app`: run only the spec you changed,
  `xvfb-run --auto-servernum npm --prefix e2e-app test -- --spec specs/<name>.e2e.mjs`, and read its `Spec Files:` line.
  CI runs all of them on each push that changes more than documentation (`app.yml`'s `paths-ignore`:
  `docs/**`, the root `*.md`, `.claude/**` and plain READMEs outside the code: see "What a push runs").
- An e2e app never opens a window on the user's screen: WSLg sets `WAYLAND_DISPLAY`, and GTK would draw there,
  whatever xvfb's `DISPLAY`; so `appEnv` drops `WAYLAND_DISPLAY` and sets `GDK_BACKEND=x11`, and `wdio.conf.mjs`
  refuses to load with no `DISPLAY`. Playwright (`ui/e2e`) stays headless.
  A run whose driver is missing, or exits with both its ports free (no WebKitWebDriver), fails at the session's
  start with `tauri-driver did not start …` or `tauri-driver exited (<code>) with both its ports free …` and exit 1.
- The fake `claude`'s fixtures per scenario (`claudeFolder`, a `fixtures/claude-<name>/` folder read
  whole): ratings `<owner>-<name>-<n>.json`, `workers/<name>.json` (a `starts: [..]` list plays one
  entry per `--bg` start of that name: an escalation's second session), `plan-review/<owner>-<name>-<n>.json`
  (the plan reviewer's k-th call answers `answers[k]`) and `probe.json` (the usage probe). A
  fixture's `windows` replaces the default reading (42 % of the five hours, 17 % of the week: no
  window card); `resetsAt` is epoch seconds and fixed, so a fixture that should hold the window
  uses a far one (`fixtures/claude-routing/` uses 2100-01-01). A start with no fresh reading runs one
  probe `-p` first; a spec that counts `-p` calls allows for it. Every `--bg` start is logged with
  its parsed `--settings`, every `-p` call with `env.CLAUDE_CODE_DISABLE_ADVISOR_TOOL` and
  `env.effortLevelSet` (`specs/routing.e2e.mjs` asserts both).
- Motion on a debug build: the tray's "Play a sequence" plays `fixtures/sequences/motion.json`
  (nine steps, about 22 s of `dev.apply`); a spec plays it through the debug-only command
  `dev_play_sequence` (`playSequence` in `e2e-app/support.mjs`), each step
  `JARVIS_SEQUENCE_STEP_MS` long when set (the command reads it, the tray never). `dev.apply`
  commits to the debug build's `store.json` (`dev.jarvis.hud.debug`, never the release app's, see
  "The debug build's data folder"), so it plays only on an empty or seeded data folder, never on
  one that held a real batch (one the engine made, closed too: the shell refuses with "this data
  folder holds a real Run"), because the seed would delete its Items and its Workers' ids. To
  watch it on a debug folder you used, start the debug build on a data folder of its own: on Linux
  `XDG_DATA_HOME=$(mktemp -d) target/debug/jarvis-shell`; on macOS, which reads no
  `XDG_DATA_HOME` (the folder is `~/Library/Application Support/dev.jarvis.hud.debug`),
  `HOME=$(mktemp -d) target/debug/jarvis-shell`.

## The gateway e2e

`ui/e2e-gateway/`: a bare `target/debug/jarvis-engine` on the fakes, its gateway
serving the production `ui/dist`, Chromium as the paired browsers; no Tauri, no Vite. `engine.ts`
drives the engine on stdin as the shell does (`hello`, `gateway.set`, `remote.on`, `gateway.pair`,
`gateway.answer`, the batch's docs) and builds the machine with `e2e-app/support.mjs`: the fake
GitHub on the acme board, a stub `gh`, temp clones, the fake `claude` with a `CLAUDE_CONFIG_DIR` of
its own, a temp `HOME`, and `fake-tailscale` as the engine's `--tailscale-program` (its state in the
site's `tailnet/` folder, `--tailscale-peer-pid` its `peer.pid`).

```bash
node shell/scripts/stage-engine.mjs && cargo build -p jarvis-engine -p testkit --bins --locked
npm --prefix ui run e2e:gateway   # its global setup runs `npm run build` first; about a minute
```

- `gateway.spec.ts`: two browsers on loopback (`http://127.0.0.1:<port>`), the gateway turned on
  by `gateway.set`. A tab with no token tries to pair by itself first, which loopback refuses
  (`4403 not by itself`); the code from `gateway.pair` is typed, and PAIR (`gateway.answer`) on
  stdin lets the tab in. Each device is named from its `User-Agent`, so the two tabs set different
  ones. The cases go on through a remote Allow (its `(remote: <device>)` line and `via`), a
  refused `hosts.set`, a kill and respawn, a revoke, an old tab's `4400`, the headers and no CSP
  violation. One engine and one batch for the whole file, so the cases run in order.
- `tailscale.spec.ts`: the Remote HUD on the fake Tailscale. `remote.on` makes the fake serve the
  gateway's Unix socket (the Tailscale-only channel) through the fake's proxy. Chromium reaches the
  proxy at `http://desk.tail-example.invalid:<proxy port>`: the config's
  `--host-resolver-rules` maps the fake DNS name to `127.0.0.1`. Each browser profile sends
  `X-Fake-Tailnet-Login` and `X-Fake-Tailnet-Source` on every request, its WebSocket upgrade too
  (`extraHTTPHeaders`): the Tailscale user and the address the proxy names. A raw Node client
  forges the headers on the TCP port and on the socket. The user's own handler (`/notes` on 443)
  is made with the fake's CLI before `remote.on`. The cases that need the socket skip on Windows.
  The last case opens a P5 store (schema 10) with a paired device on an engine of its own.
- Teardown: the fake's proxy runs in a session of its own and outlives a killed run. Each site's
  teardown, and the process's `exit`, signal its proxies and remove the fake's state file (a
  proxy also ends within a second once that file is gone), also when the folder is kept. The
  global setup does the same for each `jarvis-gateway-*` temp folder whose run is dead (the
  `owner.pid` in it). Each run has its own folder and ports, so a stale proxy breaks nothing.
- `JARVIS_E2E_KEEP=1` keeps the temp folder (the engine's stderr is its `engine.log`). CI runs
  both specs in the `rust` job, after `cargo build -p jarvis-engine -p testkit --bins --locked`.

## An always-on desktop (optional)

The Remote HUD's home end (spec §5.6): the Linux app's release build in WSL under WSLg, which
Windows can start at sign-in, and Tailscale on the desktop.

1. Build: `(cd shell && ../ui/node_modules/.bin/tauri build --no-bundle)` (or `cargo tauri build
   --no-bundle`). It builds the UI and a release engine, and leaves `target/release/jarvis-shell`
   with `jarvis-engine`, `helpers/` and `web/` (the built HUD) beside it. Tauri finds those
   resources beside the binary only inside cargo's output folder (`tauri-utils`' `resource_dir`
   looks for `.cargo-lock` there), so run the app where cargo built it, never a copy. A debug build
   passes `--dev` to the engine: not for the desktop. The helper builds are placeholders unless
   staged (see Build order): the desktop's own host needs none; an `ssh` or `wsl` host does.
   The desktop needs GStreamer's libav plugin (`gstreamer1.0-libav` on Debian and Ubuntu): without
   it WebKitGTK cannot decode the recorded voice clips (MP4 with AAC), so the app plays its chime
   and says no line.
2. Autostart: a shortcut in the Windows Startup folder (`shell:startup`) whose target is
   `wsl.exe -d <distro> --exec bash -lc <repo>/target/release/jarvis-shell`. The login shell
   (`-l`) matters: it reads the profile that puts `~/.local/bin` on `PATH`; without it the local
   helper finds no `claude` and the desktop's own host rates `no claude`. Autostart runs at
   sign-in: after an unattended reboot remote stays dark until you sign in (spec §8).
3. In the app: Settings › Remote HUD, TURN ON WITH TAILSCALE (the user presses it; an action, no
   Apply). Jarvis runs `tailscale serve` itself for its own handler at `/` of port 443, and only
   that (`docs/hud-contract.md`, `remote.on`). In WSL the program is Windows' `tailscale.exe`, so
   the channel is loopback: the handler proxies to `http://127.0.0.1:<port>` (`18765` unless
   changed). Where Tailscale runs in the same system (Mac, Linux), the handler is the Unix socket
   `<data>/remote/gateway.sock`, the Tailscale-only channel. When Tailscale prints a link (Serve
   not enabled on the tailnet, HTTPS certificates), the section shows it: you enable it in
   the admin console. TURN OFF removes Jarvis's handler only.
4. Pairing: a phone of the desktop's own Tailscale user opens the address and pairs by itself
   (Mac and Linux, while "pair by itself" is on; never on the loopback channel). Any other device
   scans the QR code (or types its code: 8 letters, 10 minutes, single use) and waits for PAIR on
   the desktop or on a paired device. Revoke is in the same section and acts at once.
5. The old manual `tailscale serve --bg 18765` of P5 is now Jarvis's old handler: on the socket
   channel (Mac, Linux) TURN ON replaces it with the socket's. On the loopback channel it already
   proxies to the gateway's port, so TURN ON keeps it.
6. Windows: WSL with mirrored networking (`%UserProfile%\.wslconfig`, `[wsl2]`
   `networkingMode=mirrored`), so `127.0.0.1:<port>` on Windows is the WSL listener that Windows'
   Tailscale serves.
7. Your PC must not sleep (its power settings): a sleeping desktop is unreachable, and WSL must
   stay running.
8. Going back to an older app: it refuses a newer store (see The store's schema).

To be confirmed on a real tailnet, not verified here:

- what `tailscale serve` sends as `Host` and `X-Forwarded-Host` (assumed: the address the
  browser asked for); a refused upgrade is logged (WARN) on the engine's stderr as "an upgrade is
  refused" with its reason and the `Origin`, `Host` and `X-Forwarded-Host` it saw; the release app
  writes that stderr to `logs/Jarvis.log` in its data folder (`~/.local/share/dev.jarvis.hud/`);
- whether WSLg shows a tray: Close minimises under WSL either way;
- that the Startup shortcut's `wsl.exe --exec` session has WSLg's display (`DISPLAY=:0`,
  `WAYLAND_DISPLAY=wayland-0`) and the window shows;
- the whole chain from a phone and a laptop on the tailnet.

## The helper targets

`rust-toolchain.toml` names four: `x86_64-` and `aarch64-unknown-linux-musl`, `x86_64-` and
`aarch64-apple-darwin` (rustup installs each one's standard library on every machine).

- `x86_64-unknown-linux-musl` builds here: `cargo build -p jarvis-engine --release --target
  x86_64-unknown-linux-musl` (`musl-tools`), enough for dev and a `wsl` host.
- `aarch64-unknown-linux-musl` needs zig and `cargo-zigbuild` (`ring` and `cc` need a C cross
  compiler). Neither is on the reference dev machine, and their download was refused there: it builds in CI only
  (`helpers-linux`, at `ci/install-linux-tools.sh`'s pins).
- Neither darwin target builds here; `helpers-mac` builds both on the Mac.
- The `helpers-*` jobs (`.github/workflows/helpers.yml`) run on a push to `main` and upload to
  `helpers-v<version>`; a release (`release.yml`) runs them too, into its
  own draft `v<app version>`, from the tag's commit. The version is the key, not the commit: one `helpers-v<version>` may
  hold builds of several commits, since each push at that version replaces its assets, and
  `version_matches` reads a helper of an earlier commit as this build. What catches a protocol
  change between them is `hello`'s `HELPER_PROTOCOL` check, so a protocol change bumps it (and
  the engine's version with it).
- **The version is the helper's whole identity.** Any change under `engine/src/helper/`, to
  `engine/src/host/protocol.rs`, or to what the helper does bumps the engine's version
  (`engine/Cargo.toml`), and `HELPER_PROTOCOL` too when a frame changes: a host whose helper
  answers the same version is never sent the new build. A real build id is its own issue.
- **A repository command's `PATH`.** The helper's `command` frame (a check, an
  install) and its `serve` frame (a dev server) look their program up on, and run it with, the
  user's interactive `PATH`: at `hello`
  the helper runs `$SHELL -ilc` (else `/bin/sh`) once, in a session of its own with stdin
  closed and a 10 s limit, and takes the text between `__JARVIS_PATH__` and `__JARVIS_END__`
  (a `.bashrc` prints first). A bare `PATH`, and a login shell's (`-l`), lack nvm's `node` and
  `npm`; only the interactive shell's `.bashrc` adds them. A shell that fails, hangs or prints
  nothing between the markers leaves the helper's own `PATH`, and so does Windows, where a
  bare name is tried with each `PATHEXT` extension (`CreateProcess` runs `x.cmd`, not
  `x`). In WSL the lookup skips the `/mnt/` folders, as the probe does, and the program runs
  on the same folders it was looked up in (no empty entry, no `/mnt/`). Without its own
  session an interactive `bash` started from a terminal stops itself (SIGTTIN) until the 10 s
  run out.
- **The probe's `PATH` is the same one (issue #24).** The helper looks for `claude`, `gh` and
  `git` on that interactive `PATH` (then `~/.local/bin`), and a Worker's `PATH` is built from
  it: an app started from the Dock has launchd's `/usr/bin:/bin:/usr/sbin:/sbin`, which holds
  neither Homebrew's `gh` nor nvm's `claude`. So every test harness that starts a helper pins
  `SHELL`: a shell that reads no profile (`testkit::proc::PLAIN_SHELL`, e2e's `PLAIN_SHELL`)
  or `/bin/false` (no `PATH` from a shell: the helper's own is searched). Unpinned, this
  machine's profile puts its own folders first, and with them a real `claude` or `gh`.

## The stub `ssh`

`target/debug/stub-ssh` (`testkit/src/bin/stub-ssh.rs`) is the `ssh` of the engine's tests and
`e2e-app`: no daemon, no network. The engine's tests hand it over as `HostsOptions.ssh_program`,
through a wrapper script that sets its variables (`engine/tests/host.rs`, `stub_ssh`). `e2e-app` needs
no engine seam: the engine runs the `ssh` on its `PATH`, as a release app does, and the `ssh-host`
scenario puts such a wrapper first there, which pins the host's `PATH` and its `$SHELL` (a login
shell that reads no profile: a real `/etc/profile` resets a pinned `PATH`); its
`JARVIS_ENGINE_ARGS` add a later `--helpers-dir`, the one the engine takes, whose build for this
machine is the app's own engine, so the app installs the helper itself. It drops the
options up to `--` and takes the next argument as the alias; the alias `down` prints
`ssh: connect to host down port 22: Connection refused` and exits 255.

- `STUB_SSH_HOME`: required for a helper's link; the command runs under `sh -c` with `HOME` set to
  `$STUB_SSH_HOME/<alias>`, so `"$HOME"` in it names that folder. The working directory stays the
  caller's (a real `ssh` starts in the remote home): only what the command says through `$HOME`
  reaches the alias's home.
- `STUB_SSH_BANNER`: printed first when set, as a shell startup file that prints would.
- `STUB_SSH_LOG`: with `-L` (a QA tunnel) the stub appends its whole argv here as one line, binds
  the local port on `127.0.0.1`, and ends as its remote command (`cat`) ends.

No test runs a real `sshd`; spec §4.1 lists what was checked against one.

## The fake Tailscale

`target/debug/fake-tailscale` (`testkit/src/bin/fake-tailscale.rs`, helpers in
`testkit::tailscale`) is the `tailscale` of the engine's tests and the gateway e2e: no tailnet,
no network but loopback. Its state is one JSON file named by `FAKE_TAILSCALE_STATE` (a file that
does not exist yet is the default: running, logged in as `user@example.invalid`, not tagged,
Serve allowed); `FakeTailnet::new(dir)` writes `<dir>/tailscale.json`, and its setters
(`login`, `logged_out`, `tagged`, `stopped`, `serve_allowed`) change the file at once.

- The CLI: `version`; `status --json` (the shape of `fixtures/tailscale/`, the state's values);
  `serve status --json` (the real CLI's shape, `{}` with no handler); `serve --bg --https=<port>
  [--set-path=<path>] <target>` (`unix:<path>` or `http://127.0.0.1:<port>`); `serve
  --https=<port> --set-path=<path> off` (that path only) and `serve --https=<port> off` (the
  whole port). With Serve not allowed, `serve --bg` prints the real CLI's refusal lines to stderr and exits 1, or
  (`FakeTailnet::refusal`, as the real CLI does) prints them on stdout and exits 0, or prints
  them on stdout and waits.
  Each call appends its argv to `argv.log` beside the state file, one JSON array a line
  (`FakeTailnet::argv_log`).
- The proxy: `serve --bg` on a port with no proxy starts one, detached, and returns once it
  wrote its loopback port and pid to the state file (`FakeTailnet::proxy_port`) and its pid to
  `peer.pid` (the engine's `--tailscale-peer-pid`). It forwards HTTP/1 and WebSocket upgrades to
  the handler of the request's path; drops the client's `Tailscale-*`, `X-Forwarded-*` and
  `X-Fake-Tailnet-*` headers; sets `X-Forwarded-For` to the source (`127.0.0.1`) or to the
  request's `X-Fake-Tailnet-Source`, `X-Forwarded-Host` to the request's `Host` (the DNS name
  when it sent none; assumed: serve's proxy forwards the address the browser asked for),
  `X-Forwarded-Proto` to `https`; and adds `Tailscale-User-Login` only from the request's
  `X-Fake-Tailnet-Login`. Its stderr is `proxy-<port>.log` beside the state file. It ends when its
  port is off, or within a second when its state file is gone; dropping the `FakeTailnet` stops
  it at once.
- The engine runs it as `serve --dev --tailscale-program <the fake>` with `FAKE_TAILSCALE_STATE`
  in its environment (`engine/tests/tailnet.rs`). A test sets Funnel (`FakeTailnet::funnel`) or
  a handler of the user's (`user_handler`) as the user would. `ui/e2e-gateway/engine.ts` runs it
  too (The gateway e2e). Every other serving harness (`engine/tests/gateway.rs` outside its
  Tailscale cases, `e2e-app/wdio.conf.mjs`) passes a
  `--tailscale-program` that is not there: the engine's search list names absolute paths
  (for example `/mnt/c/Program Files/Tailscale/tailscale.exe` in WSL), so an empty `PATH` does not
  keep a test off the machine's own Tailscale.

## The first launch's fakes (user-flow P5)

- **The fake installer** (`testkit::installer`, `target/debug/fake-installer --root <dir> --claude
  <program> --gh <file> [--fault <word>]`): the official installers' downloads on `127.0.0.1`. The
  `install` frame's `base` takes the place of each official address's scheme and host, and the path
  stays: `<base>/install.sh`, `<base>/repos/cli/cli/releases/latest`,
  `<base>/cli/cli/releases/download/v2.106.0/gh_2.106.0_linux_<amd64|arm64>.tar.gz` and
  `…/gh_2.106.0_checksums.txt`. The script acts as the real one does: run from a file with stdin
  `/dev/null`, it writes `~/.local/bin/claude` and appends `claude` to `~/.jarvis-fake-installer.log`
  (the machine's own record). The faults are `bad-sum`, `no-sums`, `no-line`, `lookalike-line` and
  `reads-stdin`. Each request is a line of `<dir>/requests.log`. The fake has no macOS archive yet.
  The engine takes the base as `serve --dev --install-base <url>` (refused without `--dev`, and a
  release helper refuses any base); `engine/tests/install.rs` runs the recipes against it.
- **The stub `gh`** (`e2e-app/support.mjs`, `ghStub`): signed in or out as a login per scenario. It
  answers `auth status`, `auth token`, `auth login` (it prints the one-time code and
  `https://github.com/login/device`, then waits for `approveSignIn(state)`), `auth git-credential`,
  and `auth setup-git`, which always fails and is logged: the app must never call it. Its sign-in lines are the real
  `gh`'s, as checked on 2026-11-28.
- **The `first-launch` scenario** has no store and a temp `HOME`. It has no `claude` on `PATH`: each
  `PATH` folder that holds a real `claude` or `gh` becomes a folder of links without them, `/mnt/…`
  is left out, and the login shell reads no profile. If a real tool still resolves, the scenario
  refuses to start. Every `https://github.com/` address goes to a bare origin through `GIT_CONFIG_*`
  in the environment (no `.gitconfig`), and `GIT_ALLOW_PROTOCOL=file` makes a missing rewrite fail
  closed. `--wsl-program` names no program, so the machine's own WSL distros are never listed. The ssh
  config lists `acme-box` (the stub ssh, the machine left unticked). The engine takes the fake
  installer's base as `--install-base` (`engineArgs`), and the scenario refuses to start without it.
- **Every fake session** (all but a run on the real `claude` and GitHub, whose scenario says
  `realTools: true` and whose log says so; `sessionEnv` in `scenarios.mjs`; `acceptance-ssh` on the
  fakes is fenced) has
  each proxy variable set to `http://127.0.0.1:9` and `NO_PROXY=127.0.0.1,localhost`, so a call that
  misses its fake fails and never reaches the real service. `BROWSER` and every browser opener name
  (`xdg-open`, `gio`, `wslview`, `powershell.exe`, …) are a stub that logs what it was asked to open
  (`openedUrls`): its argv, and the `OPEN_RS_TARGET` in which the shell's opener (the `open` crate)
  hands `powershell.exe` the address on WSL. Its `PATH` is the scenario's, else the session's stub `gh` and fake `claude` before
  a tool-free `PATH`. The session refuses to start when a real `claude`, `gh` or opener still
  resolves. Its `SHELL` (the plain shell) and `HOME` (a temp folder) are the scenario's, else the
  harness's own, so no profile, `.bashrc`, `~/.local/bin` or `~/.gitconfig` of the user's is read; git
  takes only local files (`GIT_ALLOW_PROTOCOL=file`, `GIT_SSH_COMMAND=false`); and the harness's
  `GH_TOKEN`, `GITHUB_TOKEN`, Anthropic tokens and `SSH_AUTH_SOCK` do not reach the app. The seeded scenarios also take `--github-url` (a seed's local host has no tool paths).
  Every scenario whose `--github-url` is the fake's but `prs` also gets `--github-poll-floor 3` (`withShortPoll` in `scenarios.mjs`, called by `wdio.conf.mjs`): the engine's GitHub poll waits 3 s, not the minute `MIN_POLL`, so a spec waits seconds for "the next probe". The engine bounds the flag to `--dev` and a loopback `--github-url`; a loopback proxy to the real GitHub (the merge try's reviewer proxy) would pass that check, so the harness is what keeps the flag to the fake: `withShortPoll` matches the fake's exact URL and it refuses a scenario with a `proxyUpstream`. `prs` keeps the real floor, and the Rust tests pin `MIN_POLL` itself.
  The `acme-box` ssh machine gets none of this machine's config folders, and `GH_STUB_LOGIN` gives
  every machine's stub `gh` the same login.
- **Setup passed:** every other scenario's store or seed has `workspace.setupPassed`, so only
  `first-launch` meets the setup screens. The `--seed` scenarios seed `fixtures/working.json` as it is,
  which has it (a seed takes no migration; `scenarios.test.mjs` guards the field). A schema 3 store keeps a `workspace` it holds.

## Builds in parallel (agents in worktrees)

Measured on the reference dev machine (WSL2, 12 CPUs, 16 GB RAM, 8 GB swap) on 2026-12-04, after six
agents that built at the same time used all RAM and swap and the machine stood still for 13 hours.

- **What one build costs.** One `rustc` of `jarvis-engine` needs 2.5 to 3.5 GB (the lib and the lib's
  test build compile at the same time), a clippy run of it 1.3 to 1.7 GB, and the link of one test
  binary about 1.6 GB (`rust-lld`). A new worktree's `target` is 5 to 8 GB after its first builds
  and test runs, and it grows from there (the main checkout's was 33 GB).
- **cargo has no limit across cargo processes.** Each cargo starts one `rustc` per CPU. Five agents
  that built at once filled 16 GB RAM and 8 GB swap in 19 minutes: count about 5 GB RAM for each
  agent that builds. Dispatch no more agents that build at once than the RAM holds (3 on 16 GB), or
  give the machine a limit of its own. The reference machine has one: a `build.rustc-wrapper` in the
  user's `~/.cargo/config.toml` that lets 3 compiles of workspace crates and 12 compiles in all run
  at once, and a memory guard (`earlyoom`) that ends the largest `rustc` when RAM and swap are both
  almost full. Such a limit belongs to the machine, never to the repository's `.cargo/config.toml`.
- **A `rustc` or a cargo that ended with a signal** (`signal: 15`, `signal: 9`) was ended by the
  memory guard. Run the same command again: cargo keeps the crates it finished. Do not start more
  builds.
- **A build that waits is not stuck.** With the limit, a compile waits for a free place and uses no
  memory while it waits, so a cargo command can take longer when other agents build.
- **One `target` per checkout, never a shared one.** Do not point `CARGO_TARGET_DIR` or
  `build.build-dir` of two checkouts at the same folder. cargo 1.99.1 then judged a checkout with
  other source `Fresh` and gave it the first checkout's binary (measured with two copies of one
  crate), so a test would run another agent's code. A worktree's `target` stays in the worktree and
  goes with it; a reviewer's is `target/review`.
- **Remove a worktree when its branch is merged** (`git worktree remove -f -f`): its `target` is the
  disk it costs.

## Tools on the reference machine

- `WebKitWebDriver` is in `~/.local/bin` (unpacked from Debian's `webkitgtk-webdriver` 2.52.6, the
  installed WebKit's version). `JARVIS_NATIVE_DRIVER` is needed only for another driver.
- `cargo-nextest` 0.9.150 is in `~/.cargo/bin` (`.config/nextest.toml` requires at least that version: 0.9.125 to 0.9.149 have GHSA-vc25-qg58-w57c).
- `tauri-driver` is in `~/.cargo/bin` (`e2e-app/wdio.conf.mjs` looks for it there).

## Real services (the controller only)

### GitHub calls from the dev loop

The controller, every agent and the user's own Jarvis use one GitHub token: 5,000 REST calls and
5,000 GraphQL points an hour, and secondary limits on bursts and on calls in parallel.

- Watch a CI run with one `gh run watch <id> --interval 60`, never a loop of `gh run view`. Read
  `gh run view <id> --log-failed` once per failed job.
- One `gh` call at a time across agents; ask for many fields in one `--json` call.
- Before a step with many calls, read `gh api rate_limit` (it costs nothing). Below 10 % of a
  resource, wait for its reset.
- Read GitHub's docs and code with context7 or `gh api`, never an anonymous fetch of github.com
  (60 an hour per address).

### The rater's test set (`JARVIS_ACCEPTANCE=rater`)

Fifteen recorded issues (`fixtures/rater-cases/`), each rated by the shipped rater, checked by code
and judged blind by a second model (`engine/tests/rater_cases/`). It makes paid `claude` calls: the
controller's only, never CI's and never an implementer's. `#[ignore]` is no guard alone (CI runs
an ignored test by name), so it also refuses to run without `JARVIS_ACCEPTANCE=rater`, and while
any case is a draft.

```bash
# a smoke run (about $1)
JARVIS_ACCEPTANCE=rater JARVIS_RATER_CASES=1a,3,7,8 \
  cargo test -p jarvis-engine --test rater_cases -- --ignored --nocapture
# the full set, three repeats
JARVIS_ACCEPTANCE=rater JARVIS_RATER_REPEATS=3 \
  cargo test -p jarvis-engine --test rater_cases -- --ignored --nocapture
```

Also read: `JARVIS_RATER_MODEL` and `JARVIS_RATER_EFFORT` (the call's model and effort; default the
shipped `rater_call`'s). Each run writes
`target/acceptance/rater/<stamp>/eval-<case>/shipped/run-<k>/` (`rating.json`,
`grading.json`, `timing.json`: skill-creator's layout) and `summary.md`; the judge's verdicts are
cached in `target/acceptance/rater/judge-cache/`. A case passes at two thirds of its runs. The
recorded verdicts are in `docs/plans/2026-11-12-native-app-rater-planner-acceptance.md`.

- Never a real `claude` or GitHub in an implementer's run. A real `claude` check runs on `haiku`
  under the user's config with a backup of `~/.claude.json`, a scratch clone under `target/`, and
  `claude stop`/`rm` by id plus `claude purge -y <path>` after.
- A real `claude --bg` under another `XDG_DATA_HOME` (an e2e session's) starts the shared transient
  daemon with that env, and its updater repoints `~/.local/bin/claude` into that folder. Set
  `DISABLE_AUTOUPDATER=1` on any such run; `ln -sfn ~/.local/share/claude/versions/<v>
  ~/.local/bin/claude` repairs it.
- Pushes to GitHub fail now and then (SSH "Permission denied (publickey)" and HTTPS "Internal
  Server Error" alike, while githubstatus shows nothing). Retry after a minute; change no key or
  config.

### The ssh try (`JARVIS_ACCEPTANCE=ssh`)

One real Worker on a Docker container running sshd (`ci/ssh-host/`), its link cut and restored, to
an open PR (design 2026-11-09 remote §6). It reuses the `workers` entry of
`e2e-app/acceptance.local.json` (its refusal: `writable: true`, a `repo` scope, its `items`, the planted
`expectedCommand`) and starts its `items` as a batch with one agent at once, whatever the entry says. The container gets the user's
`claude` and `gh` logins by single-file bind mounts: `up` binds
`~/.claude/.credentials.json` read-write and `~/.config/gh/hosts.yml` read-only at the same places
in `me`'s home, so a token refresh on either side lands in the one file and the volume holds no
credential; `me` has the uid and gid of the user who runs `up`, so the 0600 files read. `up --copy`
is the fallback where a bind cannot work: the hand steps then copy both files into the volume. The
container, its volume and the key go at `down`, which the e2e run itself calls at its end
(`wdio.conf.mjs`'s `onComplete`, and the launcher's exit after a SIGINT or SIGTERM; only a SIGKILL
leaves it to a hand `down`). The container has a network of its own (`jarvis-ssh-net`). The app
reaches it through a wrapper `ssh` that adds `-F target/ssh-host/ssh_config`, so `~/.ssh/config` and
`~/.ssh/known_hosts` are never read or written.

```bash
node shell/scripts/stage-engine.mjs && cargo build -p testkit --bins --locked
(cd shell && cargo tauri build --debug --no-bundle)
node ci/ssh-host/run.mjs up [--copy] # image, key, network, volume, container on 127.0.0.1:<free port>
                                     # do the hand steps it prints (`run.mjs steps` prints them again)
DISABLE_AUTOUPDATER=1 JARVIS_ACCEPTANCE=ssh xvfb-run --auto-servernum npm --prefix e2e-app test -- --spec specs/acceptance-ssh.e2e.mjs
node ci/ssh-host/run.mjs down        # the run did it already; idempotent, so safe after any outcome
```

- `up` seeds the container's `~/.claude.json` with `{"hasCompletedOnboarding":true}` alone. The hand
  steps copy `~/.local/bin/claude` (the native build; the image holds Node 24 for the Workers' dev
  servers and tests, pinned by SHA-256); under `--copy` they copy the two login files into the
  volume, 0600 and owned by `me`, and under the binds they print that copy as the fallback; `steps`
  says which way is in use, and the record says which was used. A rename over a single-file bind
  fails (`Device or resource busy`, checked on stand-in files): if `claude` refreshes its token by
  replacing the file, use `--copy`. Then they set git's identity and `gh auth setup-git`; check
  `claude --version`, `gh auth status` and `node --version` over the link in a login shell, and one
  `haiku` call; clone the test repository over https into `/home/me/Repositories/<name>`. A `gh`
  login kept in a keyring has no token in `hosts.yml`: under `--copy` the steps pipe `gh auth token`
  into the container's `gh auth login --with-token` instead.
- The spec builds the helper it installs there itself, `cargo build -p jarvis-engine --release
  --locked --target x86_64-unknown-linux-musl`, so cargo's freshness proves it holds this
  checkout's code (an mtime does not: cargo leaves an up-to-date binary alone while stage-engine
  relinks the debug engine), and refuses a build whose `--version` is not the app's engine's. It
  refuses to start, too, until the container is up and holds `claude`, a `claude` login, the `gh`
  login and the clone (looked for, never read).
- The cut is `run.mjs cut` (`pkill -x sshd` in the container: every session ends, the Workers stay),
  the restore `run.mjs restore`; the spec calls both itself, 60 s apart.
- The spec closes the PR after it read it open (`--delete-branch`), and stops a live Worker, even
  when it failed before it named its Item; the record, `target/acceptance/ssh.md`, says what the try
  proved and what it did not.
- `JARVIS_ACCEPTANCE=ssh-fake` runs the same spec on the stub `ssh` and the fakes (the relay set's
  gh-17, a 10 s cut): no container, no login. It is the implementer's run of this spec.

### The clean Linux machine (`ci/clean-linux/`)

`install.sh` on a clean Ubuntu 24.04 user (no git, gh, claude or FUSE) against a local release of this
branch: `run.mjs` builds the AppImage of HEAD in its own builder image (`ci/clean-linux/Builder.Dockerfile`:
Ubuntu 24.04, release.yml's bundle command less the updater artifacts; cargo's target in the docker volume
`jarvis-clean-linux-build`; about 25 minutes the first time), serves it with its `SHA256SUMS` from a
container with no network, runs `curl -fsSL <base>/install.sh | sh` with `JARVIS_INSTALL_BASE` in a
container that shares only that server's loopback, and prints each check PASS or FAIL with its
evidence (also in `target/clean-linux/results.txt`). An AppImage built on the reference dev machine does
not start on Ubuntu 24.04: it carries that machine's glibc 2.43 libraries.

```bash
node ci/clean-linux/run.mjs [--rebuild]   # builds its own two images (the builder, the clean machine)
```

### The P5 try (`JARVIS_ACCEPTANCE=p5`)

The first launch on a throwaway machine with the real installers and sign-ins: the `p5` entry of
`e2e-app/acceptance.local.json` names the test repository (`{"repo": "owner/name"}`). The app's
`HOME`, `GH_CONFIG_DIR` and `CLAUDE_CONFIG_DIR` are a new folder `target/acceptance/p5/run-<time>/`;
its `PATH` has no `claude` and no `gh`; the browser openers only log. The try prints, for the
controller to relay to the user, `JARVIS-P5 GITHUB-SIGN-IN code=<code> url=<address>` and
`JARVIS-P5 CLAUDE-SIGN-IN url=<address> code-file=<root>/claude-code.txt`; the controller writes the
code that Claude's page shows as the first line of that file, and the try types it into the HUD.
Each check is a `JARVIS-P5 RESULT` line and a row of `target/acceptance/p5.md`. The controller's run
only, with the user at a browser; rebuild the debug shell first. Afterwards delete the run's folder.

```bash
DISABLE_AUTOUPDATER=1 JARVIS_ACCEPTANCE=p5 xvfb-run --auto-servernum npm --prefix e2e-app test -- --spec specs/acceptance-p5.e2e.mjs
```

## The store's schema

`store.json` is at schema 13 (`SCHEMA` in `engine/src/store/mod.rs`). An engine reads schemas 1 to 13
and writes 13 at its next commit. An older store opens with no skill override and no profile, and each
repository is set up again (its Setup card). An older app refuses a newer store: exit 4 "unreadable"
("schema 13, not 12"), and it leaves the file as it is. Going back to an older build means moving that
`store.json` aside, not a downgrade. The e2e seeds (`e2e-app/scenarios.mjs`, `ui/e2e-gateway/engine.ts`)
stay at schema 3 and migrate.

Each older schema is one migration, as the `SCHEMA_*` docs in `store/mod.rs` say:

- 13 (the Review desk): an Item may carry `requestedReview`, the review of a PR that requests the
  user's review. No Item of a schema 12 store is a review item, so each opens as it was
  (`migrate_reviews` sets nothing). `fixtures/stores/schema-12-reviews.json` holds one Item on its PR
  and one record.
- 12 (bounded resources): each session-log record (what Jarvis made for an Item's worktree,
  `HudState.sessionLogs`) gains `madeAt`, `keptAt`, `branch` and `stages`. A schema 11 store's
  records open as they were, with none of the four set (`migrate_records` sets nothing: a record
  made before cannot say when). The record is now written in the commit that hands out the work
  that makes the thing, and only its purge drops it. `fixtures/stores/schema-11-records.json` has two
  records of invented names.
- 11 (user-flow P6): each paired device's `pairedBy` and the gateway's `pairByItself`. A schema 10
  store's devices read `pairedBy: code` (each keeps its id, name and token hash) and its switch reads
  `PAIR_BY_ITSELF_DEFAULT`, which is on. Only this step runs on a
  schema 10 store: one still in its first launch stays there. `fixtures/stores/schema-10-p5.json` is what
  the P5 engine wrote from `schema-9-p4.json`, the gateway on, two paired devices of invented names
  (its keys sorted, so not byte-equal to a P5 build's own file).
- 10 (user-flow P5): each host's `agents`, the Setup's `machines` row (none: the Tie `All`) and
  `workspace.setupPassed`. A schema 9 store with a batch, a connected repository or a second host
  gets `setupPassed` at the migration's time (no first launch for an existing user).
  `fixtures/stores/schema-9-p4.json` is a P4 build's store (two hosts, the open batch `run`).
- 9 (P4, the layout before the first launch): the layout without those three.
- 8 (P3): the Setup's step-shaped rows, the repository settings' eleven values, the bundled skills'
  overrides (`skills`; P4 turned each into its step's full prompt) and the Track.
- 7 (P2): the Run (`hud.run`), its caps and wakes, `start` docs and the `stop` command.
- 6 (P1): `attach` Questions, doubt cards and the Setup's `copilot` row.
- 5: the workflow profiles (`profiles`, and the Run's `workflows`, each repository to a Profile's name).
- 4: the layout before the skills' overrides (no `skills`).
- 3: the layout before the gateway (no `gateway`; Remote Part B).
- 2: `chase` command docs, which the app no longer knows.
- 1: phase 1a: no `hosts`.

## The Windows CI job

`windows` (in `app.yml`) runs on a push to main and on dispatch only, after `rust`, `ui` and `e2e-app`
and even when they fail (`!cancelled()`). It never runs beside them: it was slow beside the other
jobs on the shared machine CI used before GitHub's hosted runners, and the gateway tests then missed
their first frame. The rule is kept as is on the hosted runners (the maintainer's decision,
2026-12-02). Alone it took 11-20 min.

This rule dates from 2026-11-29; before it, `windows` ran on every push. The cost: a break that only Windows shows is found at the merge to main, not on the branch. Do not
put it back on every push without asking the maintainer.

## What a push runs

- The documentation list (`app.yml`'s `paths-ignore`, the same in `docs.yml`'s `paths`): `docs/**`, the
  root `*.md`, `.claude/**` and plain READMEs outside the code, such as
  `ui/src/components/ui/README.md`. It is
  explicit and never `**/*.md`: the engine compiles `engine/prompts/*.md` into the binary and tests
  read Markdown under `engine/tests/` and `fixtures/`, so a change to those must run everything. A
  new Markdown file in a code folder runs everything too. `ci/workflows.test.mjs` fails when the list
  covers a file a Rust source embeds with `include_str!` or `include_bytes!`, or any Markdown in a code
  folder. Add a plain new document to the list on purpose.
- A push to `main` or `feat/*` that changes any file outside that list: `app.yml` (`rust`, `ui`,
  `e2e-app`, then on main `windows`, `helpers-release` and `helpers`).
- `rust` and `ui` are the two halves of the old `ubuntu` job (split on 2026-11-29). They run
  side by side and wait for no job; every job that waited for `ubuntu` waits for both. `rust` reads
  the cargo build: fmt, clippy, nextest, doctests, the gateway e2e (it runs the engine and the fakes
  this job builds, and installs its own packages and Chromium), "Generated TypeScript is committed"
  (nextest writes the ts-rs exports) and the musl check. `ui` has no Rust toolchain and no cargo cache:
  the UI build, the root `npm test`, UI checks, UI e2e and `check:dist`. A push waits for the longer
  one. `ci/workflows.test.mjs` fails when a check is in neither job or in both.
- A push that changes only files in that list: `docs.yml` alone, the root `npm test` (it reads the
  documentation: links and names). It needs no build.
- `rust` checks the musl engine with `cargo check -p jarvis-engine --release --locked --target
  x86_64-unknown-linux-musl` (the C build scripts run) and builds none: nothing read the build's
  output, and `helpers.yml` builds the helper that ships, on main.

## The updater

- **The repository it updates from** is `JARVIS_UPDATE_REPO`, which `shell/build.rs` takes from
  the build's own `JARVIS_UPDATE_REPO` when it is set and not empty (`release.yml` passes the
  repository variable), else from
  `GITHUB_REPOSITORY` when CI builds, else from `git remote get-url origin` (a GitHub
  `owner/name`); a set `JARVIS_UPDATE_REPO` that is not `owner/name` fails the build, and so does
  no source at all. No committed file names it. A build in a checkout whose `origin` changed keeps the old slug until `build.rs`
  reruns (a `cargo clean -p jarvis-shell`).
- **The API** is `https://api.github.com`; a debug build reads `JARVIS_UPDATE_API` instead when it
  is set (a test's server), a release build never (what it installs comes from GitHub only).
- **The key.** The public key is `plugins.updater.pubkey` in `shell/tauri.conf.json`. The private
  key and its password live only in the Actions secrets `TAURI_SIGNING_PRIVATE_KEY` and
  `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` and in the user's password manager; never in the repo, a
  scratchpad or a log. Losing it means no installed app accepts a new build: a new key, then one
  manual reinstall on each machine. No two-key rotation is built. The key was replaced once, on
  2026-11-29. `bundle.createUpdaterArtifacts`
  is not in `tauri.conf.json`: it makes a `tauri build` need the secret, so only `release.yml`
  turns it on (`--config '{"bundle":{"createUpdaterArtifacts":true}}'`); `app.yml`'s on-demand
  bundles and a local `tauri build` need no key.
- **A release** is one action: "Run workflow" on `release.yml` from main (or the `/release`
  Claude Code skill, `.claude/skills/release/SKILL.md`, which dispatches it and watches it to the
  end). Its inputs: `bump` (`minor` by default, `patch`, `major`, or `none` to release the
  committed version as it is, a retry), or an exact `version` x.y.z, which wins over the bump, and
  `skip_app_check`. The first job, `bump` (`ci/release/bump.mjs`), checks that main's newest `app`
  run finished green, bumps the three version files (`scripts/version.mjs next` and `bump`),
  commits "App version x.y.z" as github-actions[bot] and pushes it to main as a fast-forward; a
  main that moved since the dispatch fails the run before any write, and nothing is rebased. A bump
  that would skip the committed version (no tag, or a tag on main's HEAD with no published release)
  is refused: re-run the failed run, or dispatch with `none`. A bump with nothing new since a
  release published from main's HEAD is refused too, unless an exact `version` is given. Every
  later job builds that commit (`needs.prepare.outputs.sha`, `RELEASE_SHA`), not `GITHUB_SHA`.
  The version commit gets no `app` run (a push with `GITHUB_TOKEN` starts none); it changes only
  the version strings. The version-bump pull request (`feat/release-x.y.z`) is gone: it changed
  only those strings and doubled each release's steps. A hand-pushed tag `v<app version>` still
  releases its own commit, with the version committed by hand first (`npm run version:bump
  <x.y.z>`). `prepare` (`scripts/version.mjs check`, the
  tag, the draft; an earlier run's draft deleted and made again) → `helpers`
  (`helpers.yml`, into the draft) → `bundle-linux` (the AppImage, its `.sig`, a `.deb`),
  `bundle-macos` (`<product>_<version>_aarch64.app.tar.gz`, its `.sig`, a `.dmg`),
  `bundle-windows` (the NSIS `-setup.exe`, its `.sig`) → `publish` (`latest.json` by
  `ci/release/latest-json.mjs`: each platform's API asset URL and its `.sig`'s text; then the
  draft published as a full release, so `/releases/latest` finds it). Every write to the release
  runs `ci/release/draft-guard.mjs` first: the tag on the release's commit, the job's checkout that
  commit, the release a draft. Retry with "re-run failed jobs" (it keeps the `bump` job's commit),
  or a new dispatch with `bump: none` once the version commit is on main; after a fix commit,
  dispatch with a bump (a tag is final). The WSL desktop installs the
  AppImage, the one Linux copy that updates itself.
- **No token.** The repository is public, so no read sends `Authorization` and the
  shell keeps no token (About has no token field; the shell has no token commands). Builds before
  P5 kept one in the OS store (service `jarvis`, user `update-token`) or in the `0600` file
  `update-token` in the app data folder. A release build deletes both once, at its first start,
  on a thread of its own (`shell/src/update/kept_token.rs`), and writes `.update-token-forgotten`
  so it never asks the OS store again. A debug build deletes nothing: a developer's or an e2e run
  must not delete the token the installed app still reads its releases with. `keyring` stays a
  dependency for this delete only. A `404` on the release read is `unreachable` ("GitHub found no
  release").
- **Install** stops the engine and waits for its exit before the new build replaces the app, so
  the new app's engine finds the data-folder lock free. On Linux only the AppImage installs itself;
  another copy (a `cargo` build, a `.deb`) is told to update by hand.

## The app e2e specs

App e2e (`e2e-app/`, WebdriverIO and tauri-driver on WebKitGTK) runs one app per spec. Each spec
file has a scenario of the same name in `scenarios.mjs`.

### The harness

- `JARVIS_E2E_WORKERS` spec files run at once (`e2eWorkers` in `support.mjs`: 2 when `CI` is set,
  1 locally). So each session starts its tauri-driver last, on two ports the OS has free, and
  tries new ones when the other worker took one first (`startTauriDriver`).
- Each app gets a private D-Bus session bus (`startSessionBus`; `dbus-daemon` must be installed).
  Without it, the single-instance plugin would hand a second app on one bus to the first, or to
  your own Jarvis. The services that the bus starts get the session's runtime folder and no
  `DISPLAY`, so no two apps share the accessibility bus through the one xvfb display. Each app
  also gets its own `XDG_RUNTIME_DIR` and `XDG_CACHE_HOME`.
- No spec needs to run alone. Each fixed dev server or tunnel port belongs to one spec: `workers`
  4300, `flows` 4400, `ssh-host` 4120 and 4340, and each Worker's port is 16 above it.
- Each app has its own data folder, scenario, fake GitHub, stub `gh` and temp clones. A scenario
  gives the engine args and a starting `store.json`. A scenario function's `ctx` holds the
  session's `claudeConfig` folder (made before the function runs) and the fake's `claudeLog`, so
  a scenario may seed the fake's state.
- Each app has its own `CLAUDE_CONFIG_DIR`, whose `.claude.json` trusts every clone but the
  scenario's `untrusted`. A scenario's `workerFixtures` picks the fake Workers' set (`claude-slow`:
  the 20 s turns).
- The session's end kills the fake Workers by the pids in the fake's `fake-pids`. The kill by the
  `XDG_DATA_HOME` marker is the backstop. Under a real acceptance that sweep keeps every `claude`
  (an argv0 named `claude`, or one under a `claude/versions/` folder) and the shared daemon and
  its hosts (`sweepPlan`).
- The old `acceptance.e2e.mjs` (the proof of the rating cap) went with the caps.

### Harness helpers (`support.mjs`)

- **Steps through the flows.** The harness sets a step's value through the flows, never through a
  Setup row. `withStep(layer, step, fields, {flows})` builds a `FlowLayer`: every `StepPatch`
  field, null for the layer below; `options` names only what changes, over the flow's own; by
  default every built-in code flow, as the store's migration puts a moved value; step `rate` is
  the shared step 2. A scenario seeds it as one taken `flows` doc per connected repository
  (`storeWithLocalHost`'s `flows`; `confirmedRepos` throws on a moved Setup row). A spec sends it
  with `applyFlows(repo, layer)` (the repository's whole layer: build it on
  `takenFlowLayer(repo)`), or with `sendFlows` for a layer the engine may refuse. The refusal is
  the `inbox.add` reply's `invalid`, and the engine never stores it.
- **Any request.** `engineRequest(type, fields)` sends a request and resolves with its reply
  frame. It taps the HUD's one channel, because a second `engine_subscribe` would take the channel
  from the HUD. The tap wraps the entries of `window.__TAURI_INTERNALS__.callbacks`, a Map inside
  Tauri that no API documents (Tauri 2.12's `scripts/core.js`). A Tauri bump that renames or hides
  it makes every `engineRequest` time out, so check it first after a bump. The replies it keeps
  live in the page, so a reload between the send and the reply loses that reply.
  `previewFlow(repo, flow, ref)` is the Flows tab's `flow.preview` through it.
- **Batches.** The harness starts batches, not the old Runs. `newBatch(source, {agentsAtOnce})`
  caps every machine's agents at once at `agentsAtOnce` when given (`capMachinesAgents`, a
  `hosts.set`; issue #35: the machine's is the one limit, a batch has none of its own), sends the
  `newBatch` doc through `engine_send`, as Apply does, never through a screen of the HUD, and
  waits for the batch's start card. `sendNewBatch` stops once the engine takes the doc: for a try
  that answers a setup card first and checks the taken doc's source (a doc that differs closes
  its batch). `iterationOf("acme/7")` is the project source of the
  fakes. There is no Stop and no cap: `closeBatch(batch)` sends the batch's Close (a
  `batchSettings` doc with `close`, as the batch's menu does), and `closeAndNewBatch` closes the
  live batch and starts another. Not now on a start card leaves its batch open.
- **Start cards.** `pressStart(id, action, {leaveOut})` answers a start card on the card itself
  (`start`, `start-selected` or `not-now`). On the 1280-wide window a batch's card holds only Open
  and Not now in the column, so it opens the wide card first and closes it after. The old gate of
  a schema 7 store answers by its options (`data-option` 0 Start selected, 1 Not now).
  `answerGate(action, {batch})` answers whichever card the batch asks by then, and
  `shownStartRows(id)` reads the rows the card shows. A spec finds a start card only through
  `startCards(batch)`, `gateQuestions`, `isStartCardOf`, `looseStartCard` or `settled`: a batch's
  card is its `start` Question `<batch id>-<k>`, a schema 7 store's old gate its `confirm`
  `run-<k>`, and a loose Item's card `<item>-start-<k>`. `cardItems` reads its rows: what a row
  says is its `StartRow`.
- **Requests.** `sendRequest` sends a request (`hold` for Hold for my Yes), never through a screen
  of the HUD. `continueWithoutIssue(text)` answers a text request's issue draft card, which comes
  before its Item.
- **QA and plan cards.** A spec that answers a QA or a plan card puts its Items on Feature first
  (`featureOnStartCard`, the start card's chip through `changeFlow`): the fake's default rating
  proposes Quick fix, which asks no QA card and approves its plan by itself. `answerPlan` answers
  a plan card.
- **The Flows tab.** `openFlow`, `applyFlowsInHud`, `addOwnCommandAfterImplement`,
  `newestFlowsDoc`, `openQuestionsLed` and `describeOnFlow`, shared by `flows.e2e.mjs`.
- **Motion and screenshots.** `playSequence` plays the debug shell's sequence through
  `dev_play_sequence`; `recordCellLooks` records a cell's looks in order; `shot` saves a
  screenshot under `JARVIS_E2E_SHOTS`, else under `target/e2e-app/<spec>/`.
- **The cost guard of every on-demand try** is a batch picked by hand. The entry names `items`
  (1 to 10 refs `owner/repo#n`, the rate card's threshold) and `agentsAtOnce` (1 to 4), and the
  spec starts a `list` source of them (`batchRefusal`, `listSource`). Each ref must be in the
  entry's writable repository: for ssh, the `workers` entry's `scope` repository; for merge,
  `repo`, with its `issue` among them; for agents, at least the four planted issues.

### `acceptance-agents`

The real Agents' try, on demand only under `JARVIS_ACCEPTANCE=agents` (the controller's, never an
implementer's, never CI). `agents` and `agents-guard` cover the same path on the fakes. One batch
runs on the test project from the `agents` entry of `acceptance.local.json` (`agentsConfig`).
`agentsRefusal` refuses the entry unless it has `writable: true`, a `project` scope, `items` and
`agentsAtOnce` 1 to 4; for any other entry the scenario keeps `--write-guard`.

The spec answers the four planted issues as planted. Before the gate: the route Generate and the
`dependsOn` On Hold proposal's Yes. At the gate it checks the plan's Agents' lines and that
exactly one plain Worker starts; else it stops before anything is paid. After the gate: the
research Item's REPORT card (Post as a comment, Yes, post it, then Done; the entry's `handOff`
names that issue, changed to Research before the start), the pick's first proposal once the
panel links them, and the blocked Worker's On Hold proposal's Yes. It skips every Worker still
live at the end. Its record is `target/acceptance/agents.md`, the one place where names are
allowed.

### `acceptance-merge`

The real merge try, on demand only under `JARVIS_ACCEPTANCE=merge` (the controller's, never an
implementer's, never CI); `JARVIS_ACCEPTANCE=merge-fake` proves it on the fakes. One planted PR on
the test project gets a review comment on its first file (a review thread: the Worker answers it
with a `Reply T<k>:` block). A paid Worker's fix round follows; the engine pushes it and posts
the reply (`AddPullRequestReviewThreadReply`). Then the merge at the approved head. The reviewer
proxy (`e2e-app/reviewer-proxy.mjs`) records the app's calls (only they pass it) and stands in
for the reviewer, because the test repository has one account. Every permission card is Denied.
On the real project the spec answers the repository's setup card Looks right. The entry's
optional `boardWords` (the project's Status words) set the Setup's Board row by a `repoSetup`
doc; without them the spec checks no card move. Its record says what the proxy forged and so
left unchecked.

### `acceptance-p5` and `acceptance-ssh`

On demand only: see "The P5 try" and "The ssh try" under Real services.

### `agents`

The Agents on the agents board, on the fakes, 4 agents at once. The start card lists #8, which
waits for the research session. The routes of acme-demo-7 and acme-demo-9 come before the gate,
and acme-demo-6's On Hold proposal links #5, moves the card and comments. The gate's Yes starts
the research session `gh-8-cause` and the design Agent `gh-7-design` on opus/medium, and claims
acme-demo-5 for `gh-5`. The research session's REPORT card posts one comment and ends the Item
with no PR. gh-9-design's `BLOCKED:` blocks at once, with one `--bg`. gh-11's `BLOCKED:` opens an
issue in acme/api. The design Agent's pick starts `gh-7` with the proposal's URL.

### `agents-guard`

The `agents` set with `--write-guard`. The reads run, and every mutation is held: acme-demo-6's
proposal Yes writes the "would …" lines and blocks the Item, and the fake applies nothing. The
gate's Yes goes on: each start that the dispatch would make is one "would start <name>" line, and
no Agent nor Worker starts.

### `batches`

Scenario `batches`: `fixtures/github-batches/` with acme/demo#51, #52, the epic #60 of #61 to #63
and #70; `fixtures/claude-batches/`; the local host at 3 agents at once; acme/demo with no
reviewer and one Check, `<node> <scenario dir>/check.mjs`, which appends its working folder to
`checks.log` there.

Through the HUD: New batch of the list `acme/demo#51 #52` and of the epic `acme/demo#60` (no
agents at once of their own: the machine's 3 is the one limit, issue #35), and Add work of `acme/demo#70` with Hold for my Yes. Start on both cards and on
#70's own card: gh-51, gh-52 and gh-61 run at once, and #62, #63 and #70 wait for the machine.
Pause while they implement: gh-51's held call frees its place, and #62's start is held
(`paused: …`). Its Allow passes, every `READY:` lands (`ready at 5f06c59`) and no check runs
(`paused: runs the checks after Resume`). Resume runs each held check once and starts gh-62. The
list's PRs (the engine's, approved on the fake by `addReview`) reach MERGE? after a probe, Merge
now merges each, and the list batch ends by itself. Its report shows 2 merged and "Left behind:
nothing".

### `board`

The recorded acme board (project acme/7) on the fake GitHub. A batch over it shows each Item's
hex with its class word, rates five Items and waits at its start card. Settings shows This machine
connected, with its `gh` login and its two clones. A secondary rate limit shows "GitHub
rate-limited until hh:mm" once and drops it after the retry. When the acme/api clone folder is
removed in Settings, the next batch holds acme-api-5 for its clone; the clone fails (the e2e
fence), and the Item panel shows the reason and Try again.

### `corrupt-store`

A `store.json` that does not parse. The banner says `stopped` and names the file and "unreadable".
The shell does not restart the engine (exit 4), and the file's bytes stay as they were.

### `first-launch`

Scenario `first-launch`, through the HUD only. This machine, ticked by the user (nothing is ticked
by itself), shows Claude Code "not installed" and GitHub "not signed in". Install runs the fake
installer (`--install-base`), and the row turns found. Sign in on GitHub shows the stub's one-time
code; Open GitHub opens only `https://github.com/login/device` (`openedUrls`); the approval makes
the row "signed in as @tester". The ssh alias `acme-box` stays a line to Test and add, with no
install and no helper in its home. Then Continue.

On the Repositories screen, a pasted issue link tied to this machine, which lacks the clone,
connects acme/demo at Continue. The engine clones it from the bare origin, writes its trust entry
and asks the setup card on the read of the clone, with no trust line. There is no `~/.gitconfig`
and no `auth setup-git`. Looks right confirms it, and after a relaunch (`reloadSession`) no setup
screen shows.

### `flows`

Scenario `flows`: `fixtures/github-batches/`, `fixtures/claude-flows/`, acme/demo on the test
Setup with a dev server (`FLOWS_DEV_PORT`) and no flows doc, its clone and bare `main` holding a
`README.md`. Every rating is the fake's default, so the engine proposes Quick fix.

- Through the Flows tab, Feature's Review is switched off and an own command `test -e NOPE` is
  added after Implement: one `flows` doc on Apply (the own step's id is `o` and 12 random
  characters). Preview on #51 says `Skipped · switched off` on step 9 and shows `7a`, and
  `previewFlow` answers the same.
- A list batch of #51 on Feature and #52 on Research (`changeFlow`). #51: no reviewer call in the
  fake's log; the own command's fix rounds and escalation; BLOCKED with no push and no
  `CreatePullRequest`. The command fixed to `test -e README.md` in the HUD leaves the blocked Item
  as it is until its Retry, which reads the flow again, asks its `qa-serve:` and QA card
  (Feature's QA) and reaches MERGE?.
- Describe on Quick task makes a request Item with no issue, no claim and no plan, on its own new
  PR, that reaches MERGE?: its Review runs (the positive control of #51's).
- #70 on its proposed Quick fix with steps 12, 13 and 14 switched off: no `qa-serve:` and no QA
  card; green and approved, yet no MERGE? and no `MergePullRequest` (`Merge is switched off: …`);
  a red check with no `fix:` resume and no mutation. The fake's `mergePr` control (a merge on
  GitHub, no mutation recorded) ends it done with `skipped After the merge: switched off`, and
  no write but `DeleteRef`.
- #52's REPORT card: one next step ticked, Make issues makes one `CreateIssue`.
- A teammate's clone pushes `.jarvis/flows.json` (a command in Quick fix) to the bare `main`. A
  list batch of #61 asks the flow file card, which names the command before the Yes, and Quick
  fix shows no `7a` until Use it.

### `improvements`

The seeded working state, by real pointer and key actions: sound `on` at launch and the audio
context's resume; the Settings gear's tip on hover and on Tab (Escape hides it); a card's
paperclip tip whole over the scrolled Questions; the bell's `prefs.json`; a picked image's viewer
inside the add dialog (its Save writes the PNG into the session's download folder, the shell's
download seam; Escape closes the viewer only); the QA card's grid measured on WebKitGTK; a MERGE?
ask on #107 by `dev.apply` (`hive-states.png`, `merge-card.png`: the merge green, Merge and Wait);
and both scroll areas at the window's edges with `dev.apply`'s extra Items. It saves screenshots
under `JARVIS_E2E_SHOTS`, else under `target/e2e-app/improvements/`.

### `motion`

No batch. It plays the debug shell's sequence (`playSequence`) and reads one cell's `data-word`
(and `data-sub`) change in order (`recordCellLooks`), twice: `TODO`, `STARTING`,
`WORKING/BUILDING`, `PR · CI`, `QA`, `PR · CI`, `MERGE?`, `MERGED`. While the cell says `MERGE?`,
its card's top border is the merge green and its head starts with `MERGE?`. The `MERGED` cell
carries `is-arriving` and loses it within 2 s.

### `old-store`

The schema 7 store `fixtures/stores/schema-7-live-run.json` (its `/data/…` paths the session's,
its Worker's try begun now). The scenario first starts acme-demo-17's Worker gh-17 on the fake, as
the older engine started it. The store opens as batch `run`, open. After two reads of the agents
list the Worker is the same session, working, with that one `--bg`. acme-api-5 stays left out,
and its row on the answered `run-1` says so.

### `old-store-p3`

`fixtures/stores/schema-8-flows.json` (P3's store, every moved Setup row and setting set), with
gh-17 and gh-20-cause started on the fake first, as P3's engine started them. The store opens at
schema 9 with one `migrated-flows-acme--demo` doc and no moved row left in a Setup doc. The Flows
tab shows each moved value SET HERE (plan always, the design system, the review, the merge, the
cherry-pick, the follow's conflict way, Research's R1). acme-demo-17 runs on, on Feature, with its
one `--bg`. acme-demo-20 is blocked `hand-off is now Research`, and its Agent is stopped.

### `old-store-p4`

`fixtures/stores/schema-9-p4.json` (P4's store: this machine and a WSL distro, an open batch),
with gh-17 and gh-20-cause started first. The store opens at schema 10, set up, with no setup
screens. Both machines are ticked in the store and in Settings › Machines. acme/demo has no
`machines` row, and its Machines tab says All machines. acme-demo-17 runs on with its one `--bg`.

### `out-of-date`

The engine runs with `--protocol 1`. The banner says "Engine out of date", and the shell does not
start the engine again.

### `plan-review-permission`

Scenario `plan-review-permission`: the setup board's #41, `fixtures/claude-plan-review-permission/`,
acme/demo connected on `p2Setup` (Ask for every command, one Check) and seeded with `p2Flows` (a
plan for every Item, the Claude reviewer and a Command reviewer `target/debug/fake-reviewer` that
answers from the set's `reviewer/` and logs to `<scenario dir>/reviewer.log`). The app's `SHELL`
is the setup scenario's `PLAIN_SHELL`.

- The plan card shows at most six fields of at most 120 words, and gh-41 has no `--bg` before
  Approve. Approve with the second answer picked starts gh-41 in `acceptEdits`, with the baseline
  rules and the staged plan's decision.
- gh-41 is held on `npm run e2e:smoke` through its job state's `needs` alone; Allow relays
  `--allowedTools Bash(npm run e2e:smoke)`. Its copy is held on `npm run e2e:smoke -- --x` (a
  pending call): Always opens the field with the whole command, cut to `npm run e2e:smoke`, then
  Allow and add. The Permissions tab lists it SET HERE.
- `READY:` passes the checks. The Claude reviewer's Critical finding (once) is a fix round whose
  resume's `--settings` holds `Bash(npm run e2e:smoke:*)`; the strip's step 9 is current while it
  runs (its turn is 20 s). Its `FIXED:` (a new commit: a fake turn's `commit` and `{head}`)
  passes the checks and the review. The engine pushes `worktree-gh-41` and opens the PR with the
  Command reviewer's Minor finding under `## Review notes`.
- The spec reads the step strip at the plan card, the first permission card, the fix round and
  the open PR.

### `planner`

Scenario `planner`: `fixtures/github-planner/`, `fixtures/claude-planner/` with `plan-review/`, the
acme Setup; every rating `plan: needed`, and each planner's plan in the plan-item skill's shape.

- The gate's `, plan: pending` and `gh-<n>-plan` lines on opus/high. "Plan first" off on #25
  before the Yes starts gh-25 with no planner.
- Every plan comes as a plan card (`<item>-plan-<k>`), and no Worker starts before the user's
  Approve (`answerPlan`).
- #21: the reviewer approves, the card shows, and Approve starts gh-21 with the staged plan's path
  as its prompt's last line (the file holds the plan and `## Your decisions` with the default
  answer).
- #22: the revise is one relay to gh-22-plan, then an approve, the revised plan's card and gh-22.
- #23: its doubt rides on its card with the plan's fields; Approve starts gh-23.
- #24: Stop blocks it `plan refused`, and no gh-24 starts.

### `prs`

Scenario `prs`: `githubFolder: "github-prs"`, `claudeFolder: "claude-prs"`, the acme Setup with a
board and its Done word; the fake GitHub's PR controls go through `fakeScenario`. This is the one
spec that keeps the real poll floor: a change past the Yes waits for the next probe (`MIN_POLL`, a
minute).

- Before the Yes: PR #31's ring shows its G1 to G3; the plan names "#21: follow PR #31" and "#22:
  follow PR #32"; #26, whose one PR #36 is a draft, is `resume` and not followed.
- A thread on #31 starts gh-21 on its branch with the review round (the thread under its key
  `T1`). The engine pushes its `FIXED:` onto the PR's branch and posts its reply on the thread
  once (`AddPullRequestReviewThreadReply`) before the round ends.
- The user's reply, a push and the approval of the new head resolve the thread and ask MERGE? on
  #31. Its card shows the rows Conflicts, Checks and Review, and Merge at `data-option` 0
  (`prs-merge-card.png`). Merge merges #31 at that head (`expectedHeadOid`); the card moves to
  Done, its history says `✓ merged PR #31`, and the clean-up line follows
  (`prs-clean-up-line.png`, under `JARVIS_E2E_SHOTS`, else `target/e2e-app/prs/`).
- #32 (not the app's) asks "Merge #32 without the approval of reviewer-b?", and Wait merges
  nothing.
- Umbrella #23, its children closed by others, asks "Close umbrella #23?", and Yes comments and
  closes it once.

The engine's tests cover an in-review PR turned draft ("PR is a draft").

### `prs-guard`

`prs`'s folders with `--write-guard`. The gate's Yes leaves the batch `working` or `waiting`. A
thread on #31 gives one "would send fix: review @ <head12>" on #21 after two probes and a read
again. "Close umbrella #23?" Yes gives "would close umbrella #23". The fake `claude` logs no
`--bg`, `--resume` nor `stop`; the fake GitHub applies no mutation; and the held-mutation log
lines are exactly those of the calls that the client held (an umbrella's close is two, its
comment and its close; a held fix none).

### `reload-restarting`

The seeded working state. Three kills of the engine put the banner in `restarting` (the third
restart waits 15 s). A reload in that time shows the banner and no stale snapshot (no Items);
when the engine is back, the HUD shows the state again.

### `repo-settings`

The `prs` scenario under its own name. Settings' Repositories shows `acme/demo`'s lowest and
highest model `default` on the Models tab, and no follow or merge rule on the Setup tab. The lowest
model set there reads `set here` after Apply (one `repoSettings` doc), and Use default puts it
back. Show only is step 12's "other PRs": two `flows` docs set and reset it while the open start
card still lists #22 on PR #32. The row left out and Yes show "left out at the gate" under the
reactor, and no "Merge #32 without …" card comes when #32 is approved.

### `restarts`

The seeded working state. Four kills of the engine inside the backoff window: after each of the
first three the banner goes through `restarting` back to none. After the fourth it says "Engine
stopped" and no fifth engine starts. Restart brings the engine back.

### `routing`

Scenario `routing`: `fixtures/github-routing/`, `fixtures/claude-routing/`; the week is at 85 % in
every rating, in `probe.json` and in the Claude reviewer's `review/`.

- The gate's lines on sonnet/high (#31, `c2/high`), opus/high (#32, `risk: guard`) and
  opus/medium (#33). Settings shows the floor `haiku, medium` and the ceiling `opus, high` as
  `default`.
- The starts of #32 and #33 ask the window card "The week is at 85%. Start #<n> on <tier>
  anyway?".
- #31's `BLOCKED:` (its On Hold proposal answered No) asks the window card for its escalation,
  then a fresh gh-31 starts on opus/high: no `--resume`, its prompt ending with the hand-over
  note, "retried on opus/high: blocked: …", and its `PR:`.
- #32's `BLOCKED:` at the default ceiling stops it, `blocked` "… (stopped at opus/high)", with
  no card past the ceiling (issue #108), and nothing starts.
- Every `--bg` start's `--settings` holds the advisor off and its own effort; every `-p` call's
  env holds the advisor off and no effort variable.

### `run`

A whole batch on the recorded acme board (project acme/7) with the fake GitHub and the fake
`claude`. The batch rates the five Items with their TLDR, and its start card lists the Items it
would start. I need to clarify on acme-demo-17's rating Question leaves it waiting. A held text
request that names the api clone asks its issue draft first; Continue without an issue makes a
loose, rated Item with a start card of its own. An issue request read at the start card meets a
secondary limit: "GitHub rate-limited" shows once and goes after the reset. Not now starts
nothing and leaves the batch open.

### `seeded`

The engine seeded with `fixtures/working.json`. The window shows the working state, and a reload
shows it again from the same engine (no restart). A choice click writes one answer doc to the
store on disk.

### `settings-apply`

Settings' Apply against the real engine. A staged value goes out only on Apply, and the Apply bar
settles on the engine's snapshot. The cases: a machine's agents at once and a usage rule, applied
and undone; a `flows` doc whose cherry-pick pattern does not compile, refused with the engine's
reason; "pair by itself", applied and undone; a port below 1024 refused; the gateway set on a free
port listens on loopback, and off stops it; Escape on the keyboard for the Discard and Quit
questions and Settings.

### `setup`

Scenario `setup`: `fixtures/github-setup/`, one Todo #41 of acme/demo; `fixtures/claude-setup/`;
no repository seeded connected. acme/demo's clone commits `SETUP_CLONE_FILES` on top of its first
commit, always `4d515c9…`: a `package.json`, a `package-lock.json`, an `.npmrc` that keeps npm
off the network, and a test that fails on its first run.

The batch connects acme/demo and asks its setup card: Install `npm ci` and Checks `npm run test`
FOUND. The gate's Yes leaves #41 HELD · SETUP with no `--bg`. Looks right confirms acme/demo and
starts gh-41. Its `READY:` runs the install and the check, which fails once: one fix round (`fix:
the check …` with the check's last lines) to gh-41, whose `READY:` passes the checks. The engine
pushes `4d515c9…` to the clone's bare origin (`worktree-gh-41`), the fake GitHub records one
`CreatePullRequest`, and the cell is `PR · CI`.

The helper runs the checks on the `PATH` that its `$SHELL -ilc` prints. The scenario's `SHELL` is
a script that reads no profile (`PLAIN_SHELL`), so that is the `PATH` the e2e run gave the app.
`npm` must be on it (CI: `actions/setup-node` in the `e2e-app` job); when it is not, the spec's
first case fails at once and names the runner. Every app's environment drops `npm_config_prefix`
(`appEnv`): `npm test` sets it, and under it nvm loads no `node` in an interactive shell.

### `shutdown`

The seeded working state. The spec ends the WebDriver session, which ends the app process as the
OS would. The shell ends, and the engine sees its stdin close and exits within 5 s. (Quit from the
tray is a manual check.)

### `ssh-host`

Scenario `ssh-host`: a wrapper of `stub-ssh` first on the app's `PATH` as `ssh`, which pins the
host's `PATH` and `$SHELL`; a later `--helpers-dir` whose build is the app's own engine;
acme/demo's clone only behind the alias `acme-box`; `claude-ssh`'s gh-17, each step held by a
state the spec moves on. No reviewer (`NO_REVIEWERS`): the clone there is no git repository, and a
reviewer reads a diff.

- Settings' Test installs the helper and passes. Add finds the clone. The batch rates there and
  asks its trust, and the gate's Yes starts gh-17 there.
- While gh-17 waits on its `QUESTION:`, the helper gets a SIGTERM: the path that a real link's
  end takes (its stdin's end; never a SIGKILL, which would leave its dev server running for
  good). The row shows `unreachable`, then `connected`, with a second "reconciled the host's
  Workers" line. The old helper's dev server ends and the new helper starts a new one. The Worker
  is kept with one `--bg`, and no "adopted" line shows: its row is the same (`run_workers_resume`
  adopts a newer copy).
- The answer brings its `QA:` line, which opens one tunnel; the stub logs its argv verbatim, and
  the QA answer ends it.
- A QA address set while its second `QUESTION:` waits: round 2's link names it, and no tunnel
  opens.

### `workers`

On `claude-relay`: the trust ask, the gate's Yes to gh-17, a relaunch that adopts it with no
second `--bg`, a relayed Allow and Deny, a QA round, a queued answer and a message, its `PR:`
line, and a second batch (a list of acme/demo#101) beside the open one, which asks no trust card.

## The browser e2e specs (`ui/e2e/`)

Playwright in Chromium against the Vite dev server, with no engine: each spec opens a fixture
(`?fixture=<name>`) and drives it through `window.__jarvisDev`. Run all of them with
`npm --prefix ui run e2e`, or one with `(cd ui && npx playwright test e2e/<name>.spec.ts)`.

- `answer`: a choice click sends the answer and folds the card into its row; I need to clarify
  leaves the Question waiting, and an option then answers it.
- `asked-again`: a Question asked again quotes the refused answer and the reason, at a desktop's
  and a phone's size.
- `engine-status`: each engine banner the shell relays (starting, restarting, out of date), and
  the stopped banner with its stderr tail and Restart, at each viewport.
- `hosts`: a clone folder added goes through `hosts.set` and comes back in the snapshot; the
  GitHub limit and an unreachable host show their notices.
- `links`: a link click opens outside the HUD, not as a page navigation.
- `parity`: the screenshots for the design boards (below).
- `phone`: every screen a phone shows, at 390 × 844 with touch, as a remote tab of the gateway;
  each state is saved under `test-results/phone/`.
- `render`: every fixture renders the hive, the reactor and its cards, at each viewport.
- `resize`: the layout across widths: the hive, the scroll areas, the edge glow and no sideways
  scroll at 390.
- `settings`: Settings' screens at 1440 × 900 (staged values, Close, Hosts, the Remote HUD,
  About and Quit), and at 390 × 844 with touch, as a remote tab and as a narrow desktop window.

Parity screenshots (`ui/e2e/parity.spec.ts`, `(cd ui && npx playwright test
e2e/parity.spec.ts)`): on the `parity` fixture (one Item per state of board 0.1, the MERGE? and
clean-up cards; the spec sets `Build box` unreachable), with motion reduced, at 1440x900 (`wide`),
390x844 (`narrow`) and the built app's 1280x800 (`mid`). It saves to
`ui/test-results/parity/<wide|narrow|mid>/` (ignored) `hive.png`, `cell-<item id>.png`,
`card-<question id>.png` and `panel-<item id>.png` (#119's PR view, #98's history), each after
the sweep's checks. A reviewer of a design-parity task compares them with the task's board.

The gateway e2e (`ui/e2e-gateway/`, `npm --prefix ui run e2e:gateway`) has a section of its own:
see "The gateway e2e".
