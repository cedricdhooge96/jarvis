# Remote HUD (Part B) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:subagent-driven-development. Steps use checkbox (`- [ ]`) syntax.

**Goal:** The HUD of the Jarvis on the desktop at home works in a browser on a laptop and a phone, behind an off-by-default toggle, with everything but the Settings that could break the host.

**Architecture:** A gateway module in the engine serves the built HUD and one WebSocket per browser on loopback; each connection is another client of the one actor, its requests filtered and re-labelled at the gateway. The UI gains a `WebTransport` beside `TauriTransport`, a pair screen, and a phone layout. Tailscale, the user's, sits in front.

**Tech Stack:** Rust (tokio, `axum` with `ws`), React 19, Tailwind v4, Playwright for the gateway spec, Tauri v2 for the desktop.

**Spec:** `docs/design/2026-11-09-native-app-remote-design.md` §5, §6, §8 (Part B). Issue #35. Part A (§4) is merged.

## Global Constraints

- The gateway binds `127.0.0.1` only; no address setting; off until `gateway.set {enabled: true}`.
- A browser's `hello` never reaches `Actor::hello`: the gateway reads `{token, protocol}` itself and closes a mismatched protocol with a reload code. The engine must survive any browser message.
- `PROTOCOL_VERSION` goes 2 → 3 with this plan's new frames (a remote tab can be older than its engine, unlike the Tauri window). From now on any change to the UI–engine frames bumps it; the skill's Gates say so.
- Remote clients are refused, by the pure `Request::remote_allowed`: `hosts.set`, `host.test`, `gateway.*`, `profile.put`, `profile.remove`, `dev.apply`. Everything else is allowed.
- Req ids from a connection become `web<conn>-<req>` (`conn` a number never reused); no source may send an id matching `^web\d+-`; an inbound `approval` may not carry `via`.
- Tokens: 256 bits from the OS's CSPRNG, 64 hex characters on the wire, stored as the SHA-256's 64 hex characters only. Pairing codes: 8 characters from `0123456789ABCDEFGHJKMNPQRSTVWXYZ` (read in any case), 5 minutes, single use, 5 tries in total, in memory only, one pending pairing at a time (a new `gateway.pair` replaces it).
- `Origin`'s host and port (lower case, the scheme's default port dropped) equal `X-Forwarded-Host` when present, else `Host`; no `Origin` is refused. With no `X-Forwarded-Host`, `Host` must be `127.0.0.1`, `localhost` or `[::1]` with the gateway's port (Ruling RB-10).
- Every HTTP response carries the CSP (an engine constant: `tauri.conf.json`'s `csp` less the `ipc:` sources, plus `frame-ancestors 'none'`, held equal by a test) and `X-Content-Type-Options: nosniff`.
- **The socket's contract** (Tasks 4 and 6 both build to it). First message, a JSON text within 10 s: `{"token": <64 hex>, "protocol": <n>}` or `{"pair": <code>, "protocol": <n>}`. A pair's answer is `{"type": "paired", "token": <64 hex>}`, and the socket goes on as that device's. After it the server sends the engine's `snapshot` and `reply` frames as stdout carries them (a reply's `req` with the `web<conn>-` prefix stripped); the client sends `Request` frames. A refusal the gateway makes itself is a `reply` with `ok: false`, `rev: 0`. Close codes: `4400` protocol mismatch (the tab shows "reload"), `4401` bad or revoked token (the tab forgets its token and shows the pair screen), `4403` pairing refused, the reason its text (`wrong`, `expired`, `spent`, `too many tries`), `4408` no first message. `notify` is not sent to a socket (Ruling RB-11).
- Limits: WebSocket `max_message_size` and `max_frame_size` both `SEND_LIMIT`; at most 4 unauthenticated sockets and 16 in total, a further upgrade gets `503`.
- The QA link on a remote client with no QA address on its host shows "this link opens only on the desktop, or set a QA address" (spec §4.8).
- Phone: 390 × 844, no horizontal page scroll, touch targets ≥ 44 px, house primitives only (`.claude/rules/ui-components.md`).
- New crates looked up with context7 first (repo rule); `npm install --save-exact`; no org names.

## Order

Task 5, then 2, 3, 4, 6, 7, 8, 9 (Ruling RB-2). Task 1 runs when the user is there; Task 10 is last.

## Review Focus

1. An old tab (protocol 2) reconnecting after the update: refused with reload, the engine keeps running. Test in Task 4.
2. Two clients pressing the same Withdraw: each gets its own reply, neither hangs. Test in Task 4.
3. The engine restarts while a phone is connected: the tab reconnects, resends once, and does not read the new engine's lower `rev` as stale. Test in Task 6.
4. A revoked device's open socket: closed at once, and its next connect lands on the pair screen. Test in Task 4 and Task 9.
5. A phone that sleeps and wakes: reconnects at once on `visibilitychange`, no duplicate sends. Test in Task 6.

---

### Task 1: Facts on a real tailnet (controller, with the user)

Runs when the user has Tailscale on the Windows PC, laptop and phone. No task waits for it (Ruling RB-12).

- [ ] `tailscale serve --bg <port>` on Windows in front of a loopback echo server in WSL: record `Host`, `X-Forwarded-Host`, `Origin` on a WebSocket upgrade from the phone. A fact against the Origin rule of the Global Constraints becomes a ruling and a fix before Task 10.
- [ ] WSLg: does the release Linux app show a tray icon.
- [x] `--no-bundle` and resources (checked by the controller, 2026-11-09): a `bundle.resources` entry is copied beside the binary (`target/debug/helpers/`), and `frontendDist` is embedded, not on disk. So the web root is a second resource entry (Task 9).

### Task 5: The remote mark (runs first)

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design`, `vercel-react-best-practices`, `vitest`.

**Files:** Modify `engine/src/domain/inbox.rs` (`via: Option<DeviceName>` on `Approval`, `#[serde(default, skip_serializing_if = "Option::is_none")]`), create `engine/src/domain/gateway.rs` with `DeviceName` alone (1 to 64 characters, not blank, no control characters; Task 3 adds the rest), `engine/src/domain/run_rules.rs` (`relay_landed`'s history line), `ui/src/model/fromStore.ts` and `ui/src/components/PermissionCard.tsx` (show the doc's `via`), `fixtures/samples/`, generated types, their tests.

- [ ] Red tests: the history line is `allowed: <command> (remote: <device>)` and `denied: <command> (remote: <device>)` with `via`, unchanged without; `relay::relays_the_decision`, `allowed_questions` and `denied_last` give the same answer for an approval with `via` as without; a decided card shows "remote: <device>".
- [ ] `allowed_note` and `denied_note` do not change: three rules compare a note to them by equality (Ruling RB-1).

### Task 2: One gatekeeper, and roles

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design`, `tauri-v2`.

**Files:** Create `engine/src/protocol/gate.rs`. Modify `engine/src/protocol/mod.rs`, `request.rs`, `engine/src/stdio/mod.rs` and `reader.rs`, `shell/src/commands.rs`, `shell/src/engine/supervisor.rs` and `mod.rs`.

**Interfaces — Produces:** `protocol::gate::admit(request: &Request, source: Source) -> Result<(), Refusal>` with `Source::{Hud, Stdin, Remote}` (`Hud` is the UI through the shell; `Stdin` is what the engine reads, the shell's own frames included); `Request::remote_allowed(&self) -> bool`; `Refusal { code: ErrorCode, message: String }`; `SEND_LIMIT`, `MAX_LINE_BYTES` and `SHELL_REQ_PREFIX` live in `engine/src/protocol/`, and the shell and `stdio` import them.

- [ ] Red tests: `hello` refused for `Hud` and `Remote`, allowed on `Stdin`; a `shell-` id refused for `Hud` and `Remote`, allowed on `Stdin`; an id matching `^web\d+-` refused for all three (`webhook-1` allowed); an `approval` with `via` refused for all three; over `SEND_LIMIT` `too_large`; each kind `remote_allowed` refuses, for `Remote`, `invalid` with its reason (`gateway.*` joins the list in Task 3); `settings`, `repoSettings`, an answer allowed for `Remote`.
- [ ] Implement; the shell's `send_json` calls `admit(.., Source::Hud)` and keeps no check of its own; the reader calls `admit(.., Source::Stdin)` and answers a refused line as `Inbound::Unreadable { req, error }`. Say the move in the commit.

### Task 3: Devices and pairing in the store

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design`, `implementing-domain-driven-design`, `vitest`.

**Files:** Modify `engine/src/domain/gateway.rs`, `engine/src/store/` (schema 3 → 4: `SCHEMA_WITHOUT_GATEWAY = 3`, `migrate_gateway` inserts the default, chained after the older steps; `StoreFile::empty` and `Store::seed`), `engine/src/protocol/` (`gateway.set {req, enabled, port}`, `gateway.pair {req, name}`, `gateway.revoke {req, device}`; snapshot `gateway`; `Live`; `remote_allowed`), `engine/src/stdio/` (`actor.rs`, `mod.rs`, `writer.rs`'s test frames), `engine/Cargo.toml` (`getrandom`, context7 first), `engine/tests/store.rs` and `serve.rs`, `shell/src/bin/stub-engine.rs`, `shell/tests/relay.rs`, `ui/src/protocol/version.ts` (new), `ui/src/store/store.ts`, `ui/src/transport/fixture.ts` and `tauri.test.ts`, `docs/hud-contract.md`, `docs/dev-env.md` (an older app refuses a schema 4 store and leaves it as it is), `fixtures/samples/`, generated types, the skill (the frames, protocol `3`, and in Gates: any change to a UI–engine frame bumps `PROTOCOL_VERSION`).

**Interfaces — Produces:**
- `GatewaySettings { enabled: bool, port: u16 }`, default off, port `18765`, a port below 1024 `invalid`. `Device { id: DeviceId, name: DeviceName, token_hash: TokenHash (64 hex), paired_at, last_seen_at }`. `Pairing` (pure, the randomness handed in): `Pairing::new(name, now, code) -> Pairing`, `try_code(&mut self, code, now) -> Result<(), PairRefusal>` with `Expired`, `Spent`, `TooManyTries`, `Wrong`. `GatewayView {enabled, port, listening, error, devices: [{id, name, pairedAt, lastSeenAt}]}` in the snapshot, no hashes. `gateway.pair`'s reply `result` is `{code, expiresAt}`. `PROTOCOL_VERSION = 3`.
- `stdio::GatewayPort`, a wrapper over the actor queue as `RunResults` is: `request(Request)`, `pair(code, oneshot<Result<(Token, DeviceId, DeviceName), PairRefusal>>)`, `seen(DeviceId)`, `changed(start_no, Listening | Failed(reason))`. The actor makes the token on a good code, commits the device, answers. `seen` commits `lastSeenAt` only when the stored value is over 60 s old. A `changed` of an older `start_no` is dropped.
- `watch<Arc<[DeviceAuth {id, name, hash}]>>` and `watch<GatewaySettings>`, republished by the actor on each commit that changes them: what Task 4's gateway reads.
- `ui/src/protocol/version.ts`: `export const PROTOCOL_VERSION = 3`. An engine test reads it and holds it equal to the Rust constant; a second holds a SHA-256 of the sorted `ui/src/protocol/generated/*.ts` beside the number, so a changed binding under the same number fails with "bump PROTOCOL_VERSION".

- [ ] Red tests: code alphabet and length; 5 minutes; single use; 5 tries in total; a new pairing replaces the pending one; the token stored only hashed; a revoked device's hash gone and the `watch` without it; the snapshot holds no hash; a migration test per older schema; the three requests refused for `Remote`; the two version tests.
- [ ] Implement; the pending pairing lives in actor memory, not the store.

### Task 4: The gateway

**Skills:** `jarvis-app`, `rust-best-practices`.

**Files:** Create `engine/src/gateway/{mod.rs,http.rs,ws.rs}`, `engine/tests/gateway.rs`. Modify `engine/src/main.rs` and `serve.rs` (`--web-root <dir>`), `engine/src/stdio/` (`writer.rs`: the router and a frame sink; `mod.rs`), `engine/Cargo.toml` (`axum = { version = "0.8.9", default-features = false, features = ["http1", "tokio", "ws"] }`, already in the lock through `testkit`; `tower-http`'s `fs` only if context7 shows it earns its two crates over a small handler).

**Interfaces — Consumes:** Task 2's `admit`, Task 3's `GatewayPort` and the two `watch`es, the Global Constraints' socket contract. **Produces:** `gateway::run(settings: watch, devices: watch, snapshots: watch, port: GatewayPort, web_root: Option<PathBuf>)`, one task that binds and unbinds as the settings change and reports each try through `GatewayPort::changed`.

- [ ] The router is a step in `writer.rs`'s event loop: a reply whose `req` matches `^web(\d+)-` goes to that connection with the prefix stripped, by `try_send` on a queue of 8; an unknown `conn` drops it; a full queue drops it and closes that socket (the tab reconnects and resends once). Every other reply, and each `notify`, goes to stdout. Each connection runs the same `Writer` logic over a frame sink (a stdout line, or a WebSocket text), with a 30 s send timeout, and waits for the snapshot `watch`'s first `Some`.
- [ ] A connection whose device leaves the devices `watch` closes at once with `4401`; a settings change to off, or to another port, closes every socket.
- [ ] Static files: no folder listing, no path outside the root (a `..` or a symlink out of it is `404`); `/` and `index.html` send `Cache-Control: no-cache`, `/assets/*` `max-age=31536000, immutable`. With no `--web-root`, `enabled: true` gives `gateway.error` "no web root" and no listener.
- [ ] Red tests, through the engine binary on the fakes: static files with the CSP and the cache headers; a path out of the root; the Origin rule (no `Origin`, a foreign one, a rebinding `Host`, accepted with `X-Forwarded-Host`); no first message in 10 s closes `4408`; a bad token `4401`; protocol 2 closes `4400` **and the engine answers stdin afterwards**; a pairing over the socket returns a token that then connects; a wrong code five times, then the right one is refused; snapshot on connect and on change; two clients' identical `withdraw-<id>` each get their own reply; a reply follows its snapshot per connection; a refused `hosts.set` from remote (`rev: 0`); `via` stamped on an approval, and a client's own `via` refused; revoke and toggle off close sockets at once; a 20 MiB `asset.put` in one frame is stored; the fifth unauthenticated socket gets `503`; a client that stops reading through 100 commits, and stdin is still answered; a bind failure shown in `gateway.error` and the engine runs on.
- [ ] Stdout keeps carrying only the shell's frames.

### Task 6: WebTransport and the pair screen

**Skills:** `jarvis-app`, `vercel-react-best-practices`, `vercel-composition-patterns`, `tailwind-css`, `vitest`.

**Files:** Create `ui/src/transport/web.ts`, `ui/src/components/PairScreen.tsx`. Modify `ui/src/main.tsx`, `ui/src/transport/shell.ts` (`shell: ShellApi | null`), the in-page alert (a consumer of the store's transitions, as the voice is).

**Interfaces — Consumes:** the socket contract, `PROTOCOL_VERSION` from `ui/src/protocol/version.ts`. **Produces:** `WebTransport implements Transport`; the role fact is `shell === null` (no second `isRemote`).

- [ ] Red tests (vitest, a fake WebSocket): a generation per connect, statuses on open and close, pending sends fail `engine_restarted` once and the store resends once; reconnect with back-off and at once on `visibilitychange` and `online`, never two sockets at once; base64 assets; no token → pair screen (the code only; the name was given at home); `4401` forgets the token and shows the pair screen; `4403` shows its reason; `4400` → a "reload" banner and no reconnect; a new Question → banner and sound after a user gesture (`audio/player.ts` already gates autoplay outside Tauri: change it only if a test shows a gap).

### Task 7: The HUD's remote roles and the Gateway section

**Skills:** `jarvis-app`, `vercel-react-best-practices`, `vercel-composition-patterns`, `tailwind-css`, `vitest`.

**Files:** Modify `ui/src/model/` (a role rule), `SettingsDialog.tsx`, `HostsSection.tsx`, `ProfilesSection.tsx`, `EngineStatus.tsx`, `QaCard.tsx`; create `GatewaySection.tsx`.

- [ ] Red tests: remote disables Hosts, Profiles and Gateway controls with a tooltip and hides Restart; Gateway section (home only): toggle, port, listening or error, pair (a device name, then its code and 5-minute countdown), devices with last seen and revoke; the QA note (Global Constraints) on a remote client with no QA address.

### Task 8: Phone layout

**Skills:** `jarvis-app`, `vercel-react-best-practices`, `vercel-composition-patterns`, `tailwind-css`, `design-system-patterns`, `vitest`, `playwright-cli`.

- [ ] A `model/geometry` test for the board's reflow at 390 px; Playwright screenshots of every fixture state at 390 × 844 with a no-horizontal-scroll check and a ≥ 44 px target check; a Fable agent judges the screenshots (effort medium), its verdict in the ledger.

### Task 9: The desktop, the docs, and the gateway e2e

**Skills:** `jarvis-app`, `tauri-v2`, `rust-best-practices`, `playwright-cli`.

**Files:** Modify `shell/tauri.conf.json` (`"../ui/dist": "web"` in `bundle.resources`), `shell/src/lib.rs` and `engine/launch.rs` (pass `--web-root <resource_dir>/web`), `shell/src/window.rs`, `CLAUDE.md`, the skill, `docs/hud-contract.md`, `docs/dev-env.md` (the desktop setup: WSLg release app, Startup shortcut `wsl.exe -d <distro> --exec bash -lc <app>`, `tailscale serve --bg <port>`, sleep), the CI workflow. Create `ui/playwright.gateway.config.ts`, `ui/e2e-gateway/engine.ts` and `ui/e2e-gateway/gateway.spec.ts`.

- [ ] The rule "no localhost server" replaced as spec §5.1 says.
- [ ] Window: a pure `close_action(has_tray: bool) -> Hide | Minimise`; `has_tray` is false when `WSL_DISTRO_NAME` is set (Ruling RB-9), so a Close under WSL minimises whatever Task 1 finds.
- [ ] `ui/e2e-gateway/engine.ts` spawns `target/debug/jarvis-engine serve --dev --data-dir <tmp> --web-root ui/dist --github-url <fake>`, writes `hello`, `gateway.set` and `gateway.pair` on stdin, reads the code from the reply, kills and respawns for the restart case.
- [ ] e2e: pair, Allow marked remote, a second client, a refused `hosts.set`, an engine restart and reconnect, a revoke, an old tab's protocol that leaves the engine running. A CI step runs it.

### Task 10: The user's test (merge gate)

- [ ] The user, with the controller's notes: the WSLg app on the PC, the toggle, `tailscale serve`, their phone and laptop: pair, answer a Question, Allow a permission (marked remote), see a revoke. Record `docs/plans/2026-11-09-native-app-remote-acceptance-b.md`.

### Close

- [ ] Final review (Fable, effort high, as the user allowed for this work); fix wave; CI green; PR, merge commit only after Task 10; tick #35 and #22.

## Rulings

From the plan review (Fable, effort high, 2026-11-09; 11 findings, each checked against the code, all applied). Later rulings are added here in order.

- **RB-1** (finding 1): the remote mark goes on the history line and on the doc's `via`, which the card shows; `allowed_note` and `denied_note` stay as they are, against spec §5.2's first wording (now changed). Why: `relay::relays_the_decision`, `allowed_questions` and `denied_last` compare a note to them by equality. Cost if wrong: an inbox doc's note alone does not name the device; one more read of `via`.
- **RB-2** (finding 2): Task 5 runs before Task 2, and `DeviceName` is made there; `admit`'s sources are `Hud`, `Stdin`, `Remote`, with `hello` and `shell-` ids allowed on `Stdin` only. Why: the shell's own `hello` comes in on stdin and publishes the first snapshot. Cost if wrong: none seen; a task order.
- **RB-3** (finding 3): the gateway reaches the actor through `stdio::GatewayPort` and two `watch`es; one pending pairing at a time; the device's name is given at home in `gateway.pair`, and the pair screen asks the code only (spec §5.3 changed). Why: the plan named no seam, and a name typed on an unpaired browser is one more unauthenticated input. Cost if wrong: the user names a device at the desktop, not on the phone; a small UI move.
- **RB-4** (finding 3): `lastSeenAt` is committed at most once per 60 s per device. Why: each commit rewrites the store and sends every client a snapshot. Cost if wrong: "last seen" is up to a minute old.
- **RB-5** (finding 4): the reply router is a step of `writer.rs`, with `try_send` on a queue of 8 per connection; a full queue closes that socket. Why: the actor's `blocking_send` on one queue would let one stalled phone stop the engine (spec §2's anti-goal). Cost if wrong: a slow phone reconnects and resends once.
- **RB-6** (finding 5): `axum` 0.8.9 with `ws` stays; message and frame caps `SEND_LIMIT`; 4 unauthenticated and 16 total sockets. Why: axum is in the lock already; tungstenite's 16 MiB frame default refuses a 20 MiB file. Cost if wrong: a 17th tab gets `503`; a constant.
- **RB-7** (finding 6): the web root is a bundle resource (`web`), the CSP an engine constant held equal to the Tauri config by a test, with `no-cache` on `index.html`, and "no web root" as an error rather than a silent off. Cost if wrong: about 1 MB more in the bundle.
- **RB-8** (finding 7): `ui/src/protocol/version.ts` holds the number, and a hash of the generated bindings forces a bump with any frame change. Why: after this plan an unbumped change makes a stale tab misread frames silently. Cost if wrong: a binding change that is no wire change still bumps and reloads remote tabs.
- **RB-9** (finding 9): Close minimises whenever `WSL_DISTRO_NAME` is set; no tray detection. Why: `tray.rs` succeeds with or without a tray host, and Task 9 must not wait for Task 1. Cost if wrong: under a WSLg that does show a tray, Close minimises where it could hide.
- **RB-10** (finding 10): with no `X-Forwarded-Host`, `Host` must be a loopback name with the gateway's port, which ends DNS rebinding for direct access; `DeviceName` refuses control characters. Cost if wrong: if `tailscale serve` sends its own name as `Host` and no `X-Forwarded-Host`, every remote upgrade is refused; Task 1 shows it before Task 10, and the fix is one rule.
- **RB-11** (finding 11): `notify` stays on stdout only; the browser's banner and sound come from the store's transitions, as the voice does (spec §5.2 changed). No `isRemote()`: the role is `shell === null`. Cost if wrong: none seen; the UI consumes no `notify` frame today.
- **RB-12** (controller): Task 4's review does not wait for Task 1 (the old line 43); Task 1's facts become rulings before Task 10. Why: the user's order, Tasks 2 to 9 first. Cost if wrong: a late fix to the Origin rule.
- **RB-13** (finding 8, controller): schema 3 → 4; default port `18765`, below Linux's ephemeral range; a port below 1024 refused. Cost if wrong: a port clash on the user's PC, fixed in Settings.
- **RB-14** (finding 9): the gateway e2e is a Playwright project of its own against a bare engine, not an `e2e-app` spec. Why: the browser is the client under test, and `e2e-app` drives the Tauri window. Cost if wrong: one more CI step to keep.
- **RB-15** (Task 2's implementer): every shell command that builds a `Request` from the UI's input, `asset_put` with its `x-req` header too, calls `admit(.., Source::Hud)`. Why: that path never went through `send_json`, so a `shell-` or `web<n>-` id could take or misroute a reply. Cost if wrong: one more check per asset call.
- **RB-16** (Task 3's review): `GatewayPort::request` takes the connection number, the device and the client's request as sent, and itself runs `admit(.., Source::Remote)`, stamps `via` and renames the id to `web<conn>-<req>`, returning the `Refusal` when there is one. Why: a port that forwards any admitted-by-convention request lets one missed call in the gateway turn pairing on from a browser. Cost if wrong: the gateway's own refusal reply needs the port's answer; one more return value.
- **RB-17** (Task 4's review): the forwarded host is read as the Origin is, with the Origin scheme's default port dropped on both sides. Why: a proxy may forward `name:443`. Cost if wrong: none seen; a looser match for the default port only.
- **RB-18** (Task 4's review): an unauthenticated socket's first message is buffered by the transport up to `SEND_LIMIT` (4 sockets, about 128 MiB at worst, from a loopback client) and parsed only up to 4 KiB. Why: axum fixes the cap at the upgrade, and a 20 MiB file needs it after the token. Cost if wrong: memory pressure from a local process that could do worse.
- **RB-19** (Task 4's review): the toggle off then on within one wake of the gateway keeps the listener and its sockets. Why: tokens stay valid; a revoke is the security action and closes at once. Cost if wrong: none seen.
- **RB-20** (Task 8): the 1024 to 1199 px band takes the phone layout's changes (every Item in the hive, folds that open, taller controls, Settings as a 460 px column). Why: 1200 px is the house's one breakpoint and that band was the narrow layout already. Cost if wrong: a narrow desktop window looks roomier; a breakpoint at 1024 undoes it.
- **RB-21** (the phone judge): the Item panel stays above the cards on a phone, with the "Open questions on" line directly above the first card. Cost if wrong: one more scroll to the first Question.
- **RB-22** (the phone judge): on a remote client the locked Settings sections are read-only (values as text, a lock line, their add and remove controls absent), not disabled with a tooltip as spec §5.2 first said (now changed). Why: a phone shows no tooltip, and a greyed form reads as broken. Cost if wrong: a remote user does not see which controls exist at home.
- **RB-23** (final review, amends RB-5): the server pings each socket and closes one that does not answer; the tab retires a socket whose send gets no reply; `getAsset` runs at most 3 at a time and tries once more after a reconnect; the send deadline is idle time, not a whole frame's. Why: a socket dead without a FIN held one of 16 slots, and ten attachments at once overran the queue of 8. Cost if wrong: one ping per 25 s per tab.
- **RB-24** (final review, amends RB-9): Settings has a Quit for the desktop role. Why: Quit lived in the tray menu alone, and under WSL Close minimises, so the app could only be killed. Cost if wrong: one more button at home.
- **RB-25** (the user, 2026-11-10): the timing failure of Part A's `a_key_gone_and_back_starts_its_ssh_once_the_old_one_ended` is fixed on this branch.
- **RB-26** (final review, filed, then built on 2026-11-11: RB-29 to RB-33): no cap or header timeout on idle HTTP connections of the gateway; a bind failure is not tried again; a device whose `paired` answer could not be sent stays stored; the `web<n>-` prefix has three owners; the bindings' hash test forces an edit of `version.ts`, not a higher number. Cost if wrong: each is a local or rare failure with a fix at the desktop.
- **RB-27** (the user's test, 2026-11-10): an Item blocked for no local clone is read again when a host scan finds its clone and on `retry`; `retry` with none says so; a taken command's note shows on its Item; the block names a clone of the same name under another owner. Fixed on this branch, though the fault was in the code already on main. Why: the user hit it twice in the acceptance test. Cost if wrong: this PR carries engine rule changes outside the remote HUD. Not done: a requested issue blocked for no clone is still not read again.
- **RB-28** (the user's test): every interactive primitive has a pressed state (one `pressed:` variant; the tint `#10303e` keeps every word on it at 4.5:1 or more), and Rescan, Revoke, Stop, Retry and Skip show their pending label from the press. No touch listener was added: React's root listener meets iOS's condition for `:active`. Cost if wrong: a press still shows nothing on iOS Safari; the fix is one passive listener.
- **RB-29** (open work): the gateway serves through its own accept loop over hyper (`gateway/server.rs`); `axum::serve` is gone, because it sets no timer and has no cap. A head must arrive within 10 s (`HEADER_WAIT`), at most 64 connections are open (`MAX_CONNECTIONS`, at least twice the socket cap), and a connection the gateway writes no byte to for 30 s (`SEND_WAIT`) is closed, whatever the client sends meanwhile (the re-review; one test covers a client that never reads and trickles bytes, and it passed before the change too: a trickling client held no place either way). A connection over the cap waits in the kernel's backlog. Rejected: accept and close, which fails a real page load in a flood. Cost if wrong: a slow reader that keeps bytes moving still holds a place (RB-23's trade-off).
- **RB-30** (open work): a bind that fails is tried again while the settings stay, after 2 s doubling to 60 s; new settings or off end the wait at once and win over a retry that falls due; no retry with no web root. Cost if wrong: the off-against-retry race has no test (it could not be made to happen on demand); a run on a bare engine showed the error with the port held, `listening` 2 s after it was freed with no toggle, and the port still free 6 s after an off during the wait.
- **RB-31** (open work): a device whose token never reached its socket is forgotten, through the actor (`GatewayPort::revoke`): a failed or 30 s late `paired` send, an answer no socket takes, an answer that arrives as the listener closes. Cost if wrong: a `paired` message that reached the kernel but not the phone still leaves a device; the user revokes it.
- **RB-32** (open work): `protocol::GatewayReqId` alone owns the `web<conn>-` form; `BINDINGS_BY_PROTOCOL` keeps one (number, hash) row per protocol and `version.ts` holds only the number. A test has no history, so a new hash under the same number is loud (a changed row that keeps its number), not impossible. Rejected: a build script or a git read.
- **RB-33** (open work): `admit` refuses, from every source, an `inbox.add` whose doc carries any field the engine writes (`doneAt`, `note`, a request's `item` and `question`). Why: the taking order trusts `doneAt`, and `request::asked_by` trusts `question`. Cost if wrong: a future sender that sets one is refused, and says so.

