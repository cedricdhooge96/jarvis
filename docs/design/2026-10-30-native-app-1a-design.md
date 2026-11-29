# Jarvis app, phase 1a: shell and React HUD

Status: design, reviewed by Fable in five passes (architecture, protocol and store, React port, shell and step 0, the whole spec). Branch: `feat/native-app`. Implemented in two plans (Plans, at the end).

## Why

The HUD is a claude.ai Artifact today (`src/`), and an Opus `claude --bg` session runs the `jarvis` skill (`skill/jarvis/`) as the dispatcher. The user decided to replace both with a native desktop app that is the dispatcher. Claude stays for judgment (`claude -p`) and as `claude --bg` workers. The user's reasons:

- setup: each user publishes their own artifact from a Claude session (`docs/publish.md`);
- the wake: the page wakes Jarvis through an artifact comment, and auto mode has refused that reply;
- data: run state, answers and attachments live in claude.ai's database;
- native feel: a window, a tray icon and OS notifications instead of a browser tab.

## The program

| Phase | Scope | Ends with |
| --- | --- | --- |
| **1a** (this spec) | Tauri shell, React port of the HUD on fixture data, engine as a store | The app runs on macOS and Windows (native and WSL) and shows every fixture state |
| 1b | Rust engine: host layer, GitHub client, scope read, classify, rate with `claude -p`, the dispatch gate (`2026-11-01-native-app-1b-design.md`) | A Run on a real project view stops at the dispatch gate with the board equal to `board-read.mjs` and valid ratings |
| 2 | Workers: dispatch, results, relays, permission prompts, the QA gate | Workers run to their `PR:` line from the app |
| 3 | Pull requests: follow-up, chase, design check, merge | Parity with the skill; then the skill, the artifact and `scripts/*.mjs` are deleted |
| 3b | Remote hosts: one Jarvis drives workers on several machines over SSH (issue #12) | A worker runs on a second machine (e.g. a Windows VM) from the Mac's Jarvis |
| 4 | Distribution: signing, notarization, updater, release CI; Windows acceptance | Signed installers; the app accepted on Windows native and WSL |

Decided by the user: Rust + Tauri v2 for the shell and the engine; React 19 + TypeScript (strict) + Vite + Tailwind CSS v4 for the UI; targets macOS native, Windows native and Windows with Claude Code, `gh` and the clones inside WSL2; localhost only; dev machines: one Windows + WSL PC and one Mac. All work stays on `feat/native-app` until every phase works. Live runs keep using the skill and the artifact until phase 3, so `npm test` and `src/` stay intact.

## 1. Architecture

```
Cargo.toml   workspace (members: engine, shell)
engine/      Rust lib + `jarvis-engine` bin: store and JSON lines on stdin/stdout
shell/       Tauri v2 app: window, tray, notifications, engine supervisor
ui/          React 19 + TS + Vite: the HUD; Transport seam (Tauri IPC | fixtures)
fixtures/    JSON fixture states shared by the engine, the UI and the old seed page
```

- **No localhost server.** The UI talks to the shell over Tauri IPC; the shell talks to the engine over the engine's stdin and stdout. Rejected: a WebSocket between the UI and the engine. It needed a port, a token, an Origin allowlist and a CSP `connect-src` hole, WebKit may block `ws://127.0.0.1` from the app's origin, and Tauri says localhost serving carries "considerable security risks" (https://v2.tauri.app/plugin/localhost/). Its one remaining job, a browser dev loop, the fixture transport does.
- **The engine is always a child process of the shell.** Native: the bundled binary. WSL: `wsl.exe -d <distro> --exec <absolute path>/jarvis-engine serve …`; `--exec` skips the shell. The engine exits on stdin EOF, which happens however the shell dies, so no engine is orphaned, also when `wslhost.exe` outlives `wsl.exe` (https://wsl.dev/technical-documentation/wslhost.exe/). An advisory lock on `engine.lock` in the data folder stops a second engine on the same data (Section 4); the single-instance plugin brings the first window forward.
- **Lifetime.** The engine lives with the app. Closing the window hides it to the tray and the run goes on; Quit stops the engine. From phase 2, the `--bg` workers outlive the app under Claude Code's own supervisor and are reconciled from `claude agents --json --all` at start.
- **Modes** (superseded in phase 1b: WSL is a host kind and the engine always runs natively, `2026-11-01-native-app-1b-design.md` Section 1). macOS: native. Windows: native or WSL, fixed per data folder; a switch is refused while a run works. `claude` and `gh` paths are detected per mode, with a settings override; in WSL, PATH entries under `/mnt/` are ignored, so a Windows `claude.exe` never stands in for the Linux one.
- **WSL facts** (verified on this PC, WSL 2.7.3): `wsl.exe` prints its own messages in UTF-16LE and in the user's language, so the shell acts on exit codes only; PATH under `--exec` lacks `~/.local/bin`; the first launch can boot the VM (up to 60 s, https://learn.microsoft.com/en-us/windows/wsl/wsl-config), so the shell shows "Starting WSL" with a timeout.

## 2. Engine protocol and store

### Frames

One JSON object per line, UTF-8. The engine's stdout carries frames only. Logs go to stderr: `tracing-subscriber` writes to stdout by default, so the engine sets `with_writer(std::io::stderr)` (https://docs.rs/tracing-subscriber/latest/tracing_subscriber/fmt/struct.Layer.html). The shell's reader skips a line that is not JSON and logs it.

| Direction | Frame | Purpose |
| --- | --- | --- |
| shell → engine | `{type: "hello", req, protocol}` | Handshake. A protocol mismatch gives the HUD "engine out of date" (in WSL the binary can lag the app) |
| shell → engine | `{type: "inbox.add", req, id, doc}` | A new inbox doc, with the id and `at` the UI stamped. The engine checks the shape and refuses an id that exists with other content (`exists`); the same content again is a success, so a resend after a restart is safe |
| shell → engine | `{type: "inbox.withdraw", req, id}` | Deletes an inbox doc. Allowed while the doc is undone, and for a done `request` with neither `item` nor `question` (a rejected request the user dismisses, as `isDeletable` in `src/page.js` has it). Refused (`taken`) for every other done doc: the contract keeps inbox docs after the run |
| shell → engine | `{type: "asset.put", req, asset: {id, name, contentType}, base64}` | An attachment. The UI stamps the asset id. At most 20 MiB of file (`src/attachments.js`), so the line cap is 32 MiB. `result`: `{id, name, contentType, sizeBytes}`, the record an inbox doc's `attachments` holds |
| shell → engine | `{type: "asset.get", req, id}` | Reading an attachment for the HUD (`<img>` today reads `/_blob/<id>`). `result`: `{contentType, base64}`. The shell turns it into a `tauri::ipc::Response` with the raw bytes; the UI makes a `blob:` URL of them |
| shell → engine | `{type: "asset.delete", req, id}` | Deleting an attachment that no inbox doc names yet (a withdrawn upload). `result`: `{deleted: bool}` |
| engine → shell | `{type: "snapshot", rev, state, inbox, profiles}` | The state after `hello` and after every commit |
| engine → shell | `{type: "reply", req, ok, rev, result?, error?: {code, message}}` | One per request. Error codes: `invalid`, `exists`, `taken`, `not_found`, `too_large`, `protocol`, `io` |
| engine → shell | `{type: "notify", question, title}` | A new question: the shell raises an OS notification when the window is hidden or not focused |

- **Ordering.** The engine's writer sends a commit's snapshot before that commit's reply, on the one stdout. The shell relays both, in that order, on the one `Channel` to the UI; Tauri keeps a channel's messages in order (https://v2.tauri.app/develop/calling-frontend/). The UI's `send` settles when the reply arrives and its store holds `rev >= reply.rev`, so the UI never shows a sent doc as missing.
- **`rev`.** A u64 that each commit raises by one, saved with the store. It compares within one engine generation only: every frame the shell relays carries the generation number, and the UI resets its `rev` watermark when the generation changes (`--seed` starts again at 1).
- **Restart.** The shell numbers each engine child (its generation) and drops frames from an older one. On an engine exit the shell fails every pending request with `engine_restarted`; the UI resends them (ids make that safe) after the new `hello`'s snapshot. A `hello` refused for a protocol mismatch makes the engine exit with code 3; the shell does not restart it and shows "engine out of date".
- **Snapshot size.** `inbox` holds: the undone docs; the docs whose `question` is a current question; the docs whose `item` is a current item; every `request` doc with neither `item` nor `question` (a rejected request stays visible until the user dismisses it, `shownRequests` in `src/hud.js` line 807); and the newest `start` and `settings` docs. The full inbox keeps every doc ever written, so it is not sent whole. `profiles` (3.5 KiB) rides along; 1a takes it from the seed, 1b from `profiles/`.
- **Framing.** `tokio_util::codec::LinesCodec::new_with_max_length` with the 32 MiB cap (https://docs.rs/tokio-util/latest/tokio_util/codec/struct.LinesCodec.html) and a bounded request queue. Snapshot coalescing lives in the engine's writer: a `watch` channel holds the newest snapshot, so a slow reader skips stale ones, and a reply is written only after the snapshot of its commit or a newer one. The UI sends file bytes to the shell as a raw `Uint8Array` body (https://v2.tauri.app/develop/calling-rust/); only the shell-to-engine hop carries base64.

### Types

The Rust serde types are the single source of truth. `ts-rs` exports the TypeScript types during `cargo test` (https://docs.rs/ts-rs/latest/ts_rs/); a test fails when the exported files in `ui/src/protocol/` are stale. Rejected: tauri-specta, still a release candidate for Tauri v2.

- One struct per question `kind` and per inbox `kind`, with exactly the fields of its sample in `schema/samples/`: `permission` has no `options`, `recommended`, `evidence` or `draft`; `qa` and `attach` carry `options: []`, `recommended` and `draft` as `null`, and `evidence` as a string.
- `run.agent` (the status line's snapshot, read at `src/hud.js` line 1361) is missing from `schema/samples/run.json`; a new sample `schema/samples/run-agent.json` adds it, so the type has a sample to round-trip.
- `item.n` is an untagged `Int | String` (`101` or `"req-1"`); `history` is a `BTreeMap<u64, String>`; `pr.gates` holds four gate words, or booleans and null for an item written before the words (contract, `pr.gates`; `src/hud.js` line 76).
- Every sample deserializes and serializes back to an equal `serde_json::Value` (byte equality would fail on key order). With `#[serde(flatten)]` the struct cannot use `deny_unknown_fields` (https://serde.rs/attr-flatten.html), so this round trip is the typo guard.
### Fixtures

One file per state, `fixtures/<name>.json`:

```json
{ "now": "2026-10-30T10:00:00.000Z",
  "hud": { "run": {…}, "items": {…}, "questions": {…} },
  "inbox": [ { "id": "…", "kind": "…", … } ],
  "profiles": { … } }
```

All times are absolute. Each of the three readers pins its clock to `now`: the engine's `--seed` (its injected clock), the UI's `FixtureTransport`, and the old seed page's `?fixture=` loader (Section 3, Parity). Items use the gate words only. The boolean gates in `test/fixtures/seed.html` do not move to `fixtures/`, and one fixture keeps a boolean-gates item for the compatibility path.

The states, taken from `test/fixtures/seed.html`'s query parameters:

| Fixture | Old page |
| --- | --- |
| `working` | the default seed |
| `stopped` | `?run=stopped` |
| `start` | `?run=none` (the start screen) |
| `agent-none`, `agent-hot`, `agent-reset` | `?agent=none`, `hot`, `reset` |

`?run=offline`, `?db=null` and `?session=none` have no fixture. Offline is now an engine status (Section 3), and the other two are removed features.

The scenes of `test/screenshots/` that are interactions are Playwright steps on the `working` fixture, not fixtures: the add, attach and settings dialogs, the request panel, the item panel, the history, the chase note, and the enter and flip motion (the chase history is the `working` fixture itself: its Item selected, its chase queued, its history folded). The flip and enter scenes use `dev.apply`. The `wake` scenes go with the wake.

### Store

`store.json` is `{schema, rev, hud, inbox, assets, profiles}`; attachment bytes live in `assets/<id>`. All writes go through one actor task that owns the store (https://ryhl.io/blog/actors-with-tokio/): one order, no locks. A commit:

1. serializes the store to `store.json.tmp` in the same folder and fsyncs it;
2. renames it over `store.json`; on Windows, retries a sharing violation or an access-denied (an antivirus or indexer can hold the file) up to 10 times, 50 ms apart; on Unix, fsyncs the folder;
3. broadcasts the snapshot, then the reply.

One commit is one atomic batch, as the contract's "Write once" needs (`docs/skill-contract.md`). At start the engine removes a stale `store.json.tmp`. It refuses a data folder under `/mnt/` in WSL. `rust-version` is pinned at 1.99 (the exact latest stable, in `rust-toolchain.toml`), which is past 1.85, where the POSIX rename semantics landed, on Windows (https://github.com/rust-lang/rust/pull/131072). SQLite (bundled, WAL) replaces the file when whole-file writes get slow; not before.

### Engine code

A `lib` crate with the modules `domain` (the typed docs, the merge, slice and withdraw rules; no I/O), `store` (with seeding), `protocol`, `stdio` (reader, actor and writer tasks), and a thin `jarvis-engine` binary: `serve [--data-dir <dir>] [--seed <fixture>]`. The clock and the id source are injected, so tests need no redactions.

### Errors and gates

- `thiserror` enums in the lib; `anyhow` only in the two `main` functions.
- No `unwrap` or `expect` outside tests: clippy `unwrap_used` and `expect_used` deny, with `allow-unwrap-in-tests`.
- Workspace lints: clippy `all` deny, `pedantic` warn; `#[expect(…)]` with a reason instead of `#[allow(…)]`.
- Commands: `cargo fmt --check`, `cargo clippy --all-targets --all-features --locked -- -D warnings`, `cargo test`, the UI's Vitest suites, and the existing `npm test`.
- Engine tests: unit tests in each module; integration tests in `engine/tests/` that drive the binary over stdio; `insta` YAML snapshots of replies and of the inbox slice, never of whole snapshot frames.

## 3. React port of the HUD

The same HUD (look, behaviour, audio) in React and Tailwind, minus what the app makes obsolete. Not a redesign. The port has three sources:

- `src/index.html`: the static markup (header, controls, the reactor SVG with its seven circles, the start form, two dialogs);
- `src/page.js` lines 137 to 1017: string templates, which become JSX almost line by line;
- `mount()` (lines 1020 to 2514): it turns successive snapshots into motion and audio, keeps focus, measures the layout and runs popovers, dialogs and a 1 Hz tick. This is where the risk is, so it gets its own modules and goes first.

### Layout (`ui/src/`)

- `model/`: ports of the pure modules, with their tests moved from `node:test` to Vitest:
  - `hud.ts`, `scope.ts`, `workflows.ts`, `attachments.ts` from `src/hud.js`, `src/scope.js`, `src/workflows.js` and the pure part of `src/attachments.js`;
  - tests: 201 in `hud.test.js`, those of `scope.test.js` and `attachments.test.js`, and the `workflows.js` cases that `scripts/workflow-resolve.test.js` covers;
  - `geometry.ts`: the hive and ring geometry that `page.js` computes, as pure functions with tests. That is eight CSS custom properties (lines 262 to 351 and 1160) and the `stroke-dasharray`/`stroke-dashoffset` of seven SVG circles (lines 1308 and 1446).
- `transport/`:
  - `Transport`: `send(request): Promise<Reply>`, `subscribe(onFrame): unsubscribe`;
  - `TauriTransport`: `invoke` and a `Channel`;
  - `FixtureTransport`: in memory, seeded from `fixtures/<name>.json`, with its clock pinned to the fixture's `now`. It appends a doc, raises `rev` and emits a snapshot. It accepts `dev.apply` with the engine's merge rules, and offers failure injection, an asset fake, and a way to emit engine status frames.
- `store/`:
  - One external store fed by the transport.
  - `transitions.ts` is a pure `(previous, next, now)` reducer that turns two snapshots into events: cell flips, card enter and fold, and the audio lines, as `page.js` lines 1765 to 1834 do. It runs once per snapshot in the store, outside React, so StrictMode's double effects never play a sound twice.
  - A separate clock slice ticks at 1 Hz, so the tick re-renders only the countdowns.
  - `getSnapshot` returns a cached object; it never builds a view model per call (https://react.dev/reference/react/useSyncExternalStore).
- `components/`:
  - Header, Controls, Hive, Reactor, NextMove, ItemPanel, the question cards (choice, confirm, text, attach, permission, qa), StartScreen, the dialogs (request, attach, settings), EngineStatus.
  - Lists are keyed by id, so a cell or a gate keeps its DOM node. Its one-shot keyframes (`gate-draw`, `card-enter`, `fold-in`, `cell-flip`) then run only on enter, as today, where `innerHTML` creates only the new nodes.
- `hooks/`:
  - caret preservation with the `[data-focus-home]` fallback (`page.js` lines 1093 to 1118);
  - the eleven explicit focus moves (lines 1999 to 2385);
  - popovers (lines 2353 to 2380) and dialog focus return;
  - the brief clamp (line 1139) and `fitHive` (line 1147), with a `ResizeObserver`;
  - history auto-scroll;
  - paste and drop of attachments.
- `audio/`:
  - The port of `src/audio.js`, with the clips in `src/clips/` and `src/clips.json` (built by `scripts/voice-clips.mjs`).
  - Engage audio is a persisted preference (`jarvisHud.engaged`, `page.js` line 93), so it stays as a setting.
  - The user's first gesture still unlocks playback until a check shows the webviews play without one. Tauri's webview may already allow that by default (https://v2.tauri.app/reference/config/).
- The transport, the store and the audio player are created once at startup, outside React.

### Styling: Tailwind CSS v4

- Tailwind v4 with `@tailwindcss/vite`, one CSS entry `ui/src/index.css` with `@import "tailwindcss"`.
- The 3,275 lines of `src/hud.css` are ported, not copied:
  - its colour, font, spacing and z-index tokens go into `@theme`;
  - its keyframes (`gate-draw`, `card-enter`, `fold-in`, `cell-flip` and the rest) go into `@theme` as `--animate-*` with their `@keyframes`;
  - its dark-theme and reduced-motion rules become `dark:` and `motion-reduce:` variants;
  - the SVG ring and hex styles that utilities cannot express stay as scoped CSS in the same entry. This follows the tailwind-css skill's ladder: utilities, then extracted components, then `@theme` tokens, then `@utility`, then scoped CSS.
- Class lists are static strings, never built by concatenation, so Tailwind's scanner finds them (https://tailwindcss.com/docs/detecting-classes-in-source-files). A state maps to a complete class string.
- The `data-*` hooks (`data-part`, `data-testid`, `data-state`, `data-action`) stay as the stable selectors for tests and for the parity diff.
- Custom properties are set through React's `style` prop, which writes the CSSOM. That passes a CSP without `'unsafe-inline'`, which `setAttribute("style")` would not (https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Content-Security-Policy/style-src).
- Fonts come from `@fontsource` (Chakra Petch, Orbitron, Share Tech Mono 400), not Google Fonts.
- Links open in the default browser through the opener plugin.

### What the app removes, and what changes meaning

- **Removed, with their tests:**
  - the start command and the "jarvis-hud folder" field (`[data-part="start-command"]`);
  - "Wake Jarvis now", the comment wake and `meta/thread` (`[data-part="wake-anchor"]`);
  - the "no session watches the page" state;
  - `user.can("data.write")`;
  - the `db: null` state;
  - the line that says how long Jarvis takes to read an answer (`.delay` on question cards, `delayText` at `page.js` line 642): from phase 1b the engine reads each inbox doc at once.
- **Changed:** "offline" (`isOffline`, `hud.js` line 246) comes from the shell's engine status, not from a past `run.nextWake`.
  - It feeds the reactor state, the stale notice, the offline clip and New run.
  - Six page tests follow it: `page.test.js` lines 598 and 1196 (Plan B Task 4), 3792 and 3819 (the start screen, Plan B Task 12), and 1679 and 1693 (the offline announcement, Plan B Task 13), by title, as of 2026-10-31.
  - `run.nextWake` still drives the countdown.
- **New:** an EngineStatus banner for the shell's states: starting, starting WSL, restarting, stopped (with Restart and the last stderr lines), out of date, not configured.
- **Kept:** the UI still stamps inbox ids and `at` (`inboxId`, `hud.js` line 1028), as Section 2 needs.

### Parity

I rejected porting the page tests one to one. They match `innerHTML` with regexes over a fake DOM (171 lines across 121 tests), so they test the old renderer, not the behaviour.

1. **Model.** The ported model tests pass, minus those of the removed features.
2. **Behaviour.**
   - Every one of the 253 tests in `src/page.test.js` maps to a Vitest test that carries its old name in its title, or to an entry in `ui/parity/dropped.json` with the reason. A script compares the names and fails CI on one that is in neither.
   - Component tests run in Vitest browser mode on Chromium, since jsdom has no layout, `matchMedia` or `showModal` (https://vitest.dev/guide/browser/why).
3. **DOM.**
   - For each fixture, the `[data-hud]` trees of the old page and of the React build are compared after normalization: element names, text, and `data-*` and ARIA attributes, with classes and `style` left out (Tailwind changes every class).
   - The old page runs with `?app=1` (below), so the removed nodes are absent on both sides.
4. **Pixels.**
   - One Playwright spec whose base URL is a parameter, run once on the old page and once on the React build. It pins the clock to the fixture's `now` and the timezone to UTC, and covers the fixtures and the interaction scenes at 1440×900 and 390×844, light and dark, with reduced motion.
   - The old seed page gets a `?fixture=<name>` loader that reads `fixtures/<name>.json`, and an `?app=1` switch that hides `[data-part="start-command"]`, `[data-part="wake-anchor"]` and `.delay`. It also gets the same `@fontsource` files, so both pages render the same data, fonts and features.
   - Baselines come from the old page on this machine; the committed `test/screenshots/` were taken on a Mac. Each screenshot must stay under 0.1 % different pixels.
   - Motion is checked by eye: `toHaveScreenshot` stops animations by default (https://playwright.dev/docs/test-snapshots).
5. **Webviews.** The same fixtures, by eye, in the Tauri window on the Mac (WKWebView) and on Windows (WebView2).

### Order of work

Risk first, as one vertical slice: transport, store and transitions, geometry, Hive, one question card, Reactor, on `FixtureTransport` in a browser and in the Tauri window. Then the other components, then the DOM and pixel parity.

### Tooling

- Vite 8 with `@vitejs/plugin-react` and `@tailwindcss/vite`.
- TypeScript `strict` and `noUncheckedIndexedAccess`.
- Vitest: the node environment for `model/` and `store/`, browser mode for components, with Testing Library.
- ESLint with the React hooks rules.
- No state library, no router, no CSS-in-JS, no barrel files.

### Workflow profiles in the app (amendment, 2026-10-31)

The user: the repository ships only the default profile, and the app lets the user "upload a profile that stores it then locally for the app to reuse". Real profiles name organisations and never enter the repository (`profiles/*.json` other than `default.json` are untracked; tests use `scripts/fixtures/profiles/`).

- **Where they live.** The app's store already holds `profiles` (Section 2, Store), and every `snapshot` carries them. The default profile is built into the engine (`profiles/default.json`, embedded at compile time), always present, never replaced or removed. Imported profiles are stored in `store.json` and survive restarts and updates.
- **Frames.** `{type: "profile.put", req, name, profile}` adds or replaces one imported profile; `{type: "profile.remove", req, name}` removes one. Both commit and send a snapshot like any write. Errors: `invalid` (with every reason, as `profileErrors` words them), `exists` is not used (a put of an existing name replaces it, after the UI asked), `not_found` for a remove of an unknown name, and `invalid` for the name `default`.
- **Validation in the engine.** The engine ports `profileErrors` and `matchConflicts` (`src/workflows.js`) to `engine/src/domain/`, and a profile that fails, or whose `match` patterns overlap another stored profile's, is refused. One shared case file, `fixtures/profile-cases.json` (`{name, profiles, put, errors}`), runs in the JS tests and in the Rust tests, like `merge-cases.json`.
- **Name.** The file's name without `.json` (as `loadProfiles` names them today), lower-cased; letters, digits and `-` only, at most 64 characters; the `name` field inside the file, if any, is ignored.
- **UI.** A "Profiles" section in the settings dialog: each profile's name, its match patterns and a one-line summary (worker skill, tracks, reviewers, chase); "Import profile…" picks one `.json` file through an `<input type=file>` in the webview (on macOS it opens the Finder picker; no dialog plugin, no file path reaches the shell; the user's choice, 2026-10-31); a refusal shows the engine's reasons; a put over an existing name asks first; each imported profile has Remove (with a confirm). The start screen's workflow prediction reads the snapshot's profiles, and the Settings button shows on the start screen too, so profiles can be imported before a first run (an app-only difference from the old page; the user's choice, 2026-10-31).
- **Size.** A profile file over 256 KiB is refused in the UI before it is sent.
- **The live skill is unchanged.** Until phase 3 it keeps reading `$HUD/profiles/*.json` from disk; the app does not write there.

## 4. Shell (Tauri v2)

### Plugins and permissions

- `single-instance`, registered first (https://v2.tauri.app/plugin/single-instance/). Its callback calls `show()` and `set_focus()` on the main window: a window hidden to the tray needs both.
- `notification`, `opener`, `log`. No `shell` plugin: the shell spawns the engine from Rust with `tokio::process`, so the webview gets no process permissions.
- Tauri 2.12 or later, pinned: on macOS 27, tray clicks with a menu were dropped before 2.12 (https://docs.rs/tauri/latest/tauri/tray/struct.TrayIconBuilder.html).
- Commands for the UI: `engine_send`, `engine_subscribe`, `settings_get`, `settings_set`, `detect_modes`. App commands need no permission entry while the app has no `permissions/` folder (https://v2.tauri.app/security/capabilities/).
- The capability file lists each `core:*:default` set the UI uses, by name, and `opener:allow-open-url` with the scopes `https://*` and `http://*`: any http or https link opens in the default browser, and nothing runs on this machine. The links are GitHub, Figma and artifact pages, and a QA test URL is a worker's dev server, on localhost or by its host's QA address (remote design §4.8). Notifications are raised from Rust, so the UI gets no notification permission.
- CSP: `default-src 'self'; img-src 'self' blob:; media-src 'self'; connect-src 'self' ipc: http://ipc.localhost; style-src 'self'`. `connect-src 'self'` is there because the audio player fetches `clips.json` and the clips; `img-src blob:` because attachments reach the UI as `blob:` URLs made from `asset.get`'s bytes. `security.devCsp` adds what the Vite dev server needs (its injected `<style>` elements and its HMR WebSocket); the first `tauri dev` run checks it.
- Log: `tauri-plugin-log` is registered in every build, not only in debug, writes to the app log folder, and keeps 5 rotated files of 1 MB. The default 40 kB with one kept file would lose a release log (https://docs.rs/tauri-plugin-log/latest/tauri_plugin_log/struct.Builder.html). The engine's stderr goes to the same log.

### Window, tray and quit

- Closing the window hides it (`CloseRequested`: `prevent_close`, then `hide`). Hiding never raises `ExitRequested`.
- Tray: Show HUD and Quit; `show_menu_on_left_click(false)`, so a left click shows the window.
- macOS: `RunEvent::Reopen` (the dock icon) shows the window; that arm sits behind `cfg(target_os = "macos")`.
- Quit has two paths and one sequence. The tray's Quit calls `app.exit`; Cmd+Q and the dock's Quit raise `RunEvent::ExitRequested`. Both reach the handler, which calls `prevent_exit`, closes the engine's stdin, waits up to 5 s for the engine to exit, kills it after that, and then exits.

### Engine supervision

- Spawn with `CREATE_NO_WINDOW` on Windows (`tokio::process::Command::creation_flags`). Send `hello`, relay frames, number each child (Section 2, Restart).
- On an engine exit, restart after 1 s, then 5 s, then 15 s. An engine that stays up for 60 s resets that count. A fourth exit before the count resets gives the "engine stopped" banner, with Restart (which resets the count) and the last 20 stderr lines. Exit code 3 (protocol mismatch) is never restarted: it gives "engine out of date".
- A second engine on the same data folder is stopped by an advisory lock on `engine.lock` (`fd-lock`), which the OS releases when the process dies. A presence file would survive a kill.
- **Native engine:** a `beforeBuildCommand` builds the engine and copies it to `shell/binaries/jarvis-engine-<target triple>[.exe]` for `bundle.externalBin` (https://v2.tauri.app/develop/sidecar/).
- **WSL engine:** a static `x86_64-unknown-linux-musl` build, so it runs on any distro's glibc. It ships as a resource of the Windows bundle only (`tauri.windows.conf.json`, https://v2.tauri.app/develop/resources/). At start the shell:
  1. resolves `$HOME` once with `wsl.exe -d <distro> --exec sh -c 'printf %s "$HOME"'`, because `--exec` runs no shell and `~` does not expand;
  2. compares the engine version in the distro with its own;
  3. if they differ, copies the resource with `install -m 755` to a temporary name next to `<home>/.local/share/jarvis-app/bin/jarvis-engine` and renames it over;
  4. starts it with `wsl.exe -d <distro> --cd <home> --exec <home>/.local/share/jarvis-app/bin/jarvis-engine serve --data-dir <home>/.local/state/jarvis-app`.
  In development, a settings field points at the `cargo build` output in WSL instead.

### Modes and settings

Superseded in phase 1b: the shell's modes, `settings.json` and the Setup view are deleted, and hosts are set in Settings (`2026-11-01-native-app-1b-design.md` Section 1). Kept below as the record of 1a.

`settings.json` in the shell's config folder: `mode` (`native` or `wsl`), `distro`, `enginePath` (the WSL dev override), and `claudePath` and `ghPath` overrides (used from phase 1b). On macOS the mode is always native and there is no question.

On Windows, the first launch runs `detect_modes`:

- It finds a native `claude.exe` (in `%USERPROFILE%\.local\bin`, then PATH).
- It lists the WSL distros with `wsl.exe -l -q` and `WSL_UTF8=1`, so the list comes back as UTF-8 (verified on WSL 2.7.3, https://github.com/microsoft/WSL/releases/tag/0.64.0). It skips `docker-desktop*`, since probing one boots it.
- It checks each remaining distro for `<home>/.local/bin/claude`.
- Until a mode is saved, the window shows a Setup view instead of the HUD, and the banner state is "not configured". The view lists what `detect_modes` found: "Native Windows" when a native `claude.exe` exists, and one entry per distro with `claude`. Choosing one saves the mode and starts the engine. When nothing is found, it says so, names each path it checked, and offers Retry and fields for the `claude` path and the distro.
- The mode can change later in Settings. The change is refused while `run.state` is `working`; otherwise the shell stops the engine and starts it in the new mode, on that mode's data folder.

The parsing is a pure function, tested on captured output.

Data folders: native, the app data folder; WSL, `<home>/.local/state/jarvis-app` in the distro.

### Notifications

On a `notify` frame while the window is hidden or not focused, the shell shows a notification with the question's title. A click shows and focuses the window; the click handler is registered before the first notification.

- Windows and Linux: `tauri-plugin-notification`. Since plugin 2.6, a desktop click arrives in `on_action` as the action `tap` (https://docs.rs/tauri-plugin-notification/latest/). Windows reports no click from the Action Center, so the tray stays the other way back.
- macOS (Ruling 57): the shell's own `UNUserNotificationCenter` layer (`objc2-user-notifications`), not the plugin. The plugin's macOS backend posts through the deprecated `NSUserNotificationCenter`: in the Task 17 acceptance the notifications reached Notification Centre, with no banner while Jarvis was active and no window on a click. The shell asks for authorization (alert, sound) at start-up, sets a delegate that presents a notification as banner, list and sound while the app is active and shows the window on the default action, and logs a failed post at warn. `UNUserNotificationCenter` aborts a process outside an app bundle, so under `cargo run`, `tauri dev` and the e2e binary notifications are off (logged once at info).

Under `tauri dev`, Windows toasts carry PowerShell's name (https://github.com/tauri-apps/plugins-workspace/issues/2143), and macOS shows none. The app's own name appears only in an installed build, so branding is checked on installed builds only.

In phase 1a the engine only stores, so a `notify` comes from the dev frame below.

### Dev frame

With `--dev`, the engine accepts `{type: "dev.apply", req, patch}`: a deep merge into `hud/state` with the contract's rules (objects merge, arrays replace, `{"__delete__": true}` removes). A new key under `questions` emits `notify`. A debug build's tray menu has "Simulate a question", which sends one from `fixtures/`. Engine tests use it to drive transitions such as flips, enters and folds; `FixtureTransport` applies the same frame with the same merge rules, so the browser tests and the parity scenes drive them the same way. A release build never passes `--dev`.

## 5. Step 0, CI and done-when

### Toolchains

- **WSL (this PC):** Rust 1.99.1 is in place. `cargo` is on PATH only for shells that read `~/.bashrc` or `~/.profile`, so scripts use `$HOME/.cargo/bin/cargo`. The user installs `build-essential pkg-config musl-tools` and Tauri's Linux prerequisites (`libwebkit2gtk-4.1-dev` and the rest of the list at https://v2.tauri.app/start/prerequisites/, all present on Ubuntu 26.04). Then the whole workspace, the shell included, builds, lints and tests in WSL. Also `rustup target add x86_64-unknown-linux-musl`. Linux is not a shipped target.
- **Windows side:** rustup (MSVC), Visual Studio Build Tools (C++), Node; WebView2 comes with Windows 11. Local Windows builds come from a Windows-side clone of the branch: building from a `\\wsl$` path is slow and fragile. A second route is `cargo-xwin` plus NSIS from WSL (documented, experimental, NSIS only, https://v2.tauri.app/distribute/windows-installer/). Installers to try come from CI.
- **Mac:** Xcode command line tools, rustup, Node.

### CI (GitHub Actions)

Every job runs on a self-hosted runner since 2026-11-02, when GitHub stopped accepting jobs on its hosted runners for this account: the Linux jobs in two Docker containers on this PC (`ci/runners/linux/`), the Windows jobs on this PC's Windows side, the macOS bundle on the user's Apple silicon Mac. `ci/runners/README.md` says how each is set up. The minute prices below were the reason for the split between every push and on demand; it stays.

The repository is private: hosted Actions minutes are billed, and macOS minutes cost about 10 times Linux (https://docs.github.com/en/billing/managing-billing-for-github-actions/about-billing-for-github-actions).

- **Every push, Ubuntu:** apt prerequisites; fmt, clippy, cargo test (the shell's supervisor tested against a stub engine), the UI's Vitest suites (browser mode on Playwright's Chromium), the parity name check, and `npm test`. It also builds the musl engine (a gate); the upload happens only for an on-demand bundle run, kept one day.
- **Every push, Windows:** cached `cargo clippy --all-targets` and `cargo test`, so the `cfg(windows)` code compiles and runs on each push. Windows minutes cost about 1.7 times Linux minutes ($0.010 vs $0.006 per minute, checked 2026-10-30).
- **On demand (`workflow_dispatch`, input `debug`):** the Windows bundle (it restores the musl engine from the Actions cache) and the macOS bundle, unsigned, uploaded to a private draft prerelease `bundle-<run_id>`. No artifact storage: the account's Actions/Packages pool is shared and was full. A weekly `cleanup.yml` keeps the newest 2 bundle drafts and prunes leftover artifacts and engine caches; scheduled workflows only run from the default branch.

### Claude Code setup

The design's rules reach Claude only when Claude touches the app's files.

- A live Jarvis session started in this folder runs with a `--tools` list that has no `Skill` tool, and pays for every line of `CLAUDE.md` on every request. So there is no project `CLAUDE.md`.
- Instead, `.claude/rules/jarvis-app.md` carries `paths:` frontmatter (`engine/**`, `shell/**`, `ui/**`, `fixtures/**`, `Cargo.toml`). It loads only when a matching file is read or edited (https://code.claude.com/docs/en/memory).
- The rules file names the skill to load per folder:
  - `rust-best-practices` for `engine/` and `shell/`;
  - `vercel-react-best-practices`, `tailwind-css`, `vite` and `vitest` for `ui/`;
  - `tauri-v2` for `shell/`.
- **`jarvis-app` skill:** this architecture, the protocol rules, the module map, the gates. Written first, with superpowers:writing-skills.
- **`tauri-v2` skill:** the official index (https://v2.tauri.app/llms.txt) and the pitfalls verified in step 0 and in this spec, each with its source. Re-checked at the end of the phase.

### Phase 1a is done when

1. Both per-push CI jobs pass.
2. In a browser, the React HUD matches the old page for every fixture state:
   - the DOM diff (structure, text, `data-*` and ARIA attributes; old page with `?app=1`) shows no difference;
   - the pixel diff stays under 0.1 % of pixels per screenshot;
   - every old page test is ported or dropped with a reason.
3. On the Mac (native, installed build). The Windows lines (native and WSL mode) moved to phase 4 (see "Carried into phase 4"):
   - the window shows the fixture states;
   - the banners show their states: starting, restarting, stopped and out of date in every mode; starting WSL in WSL mode; not configured and the Setup view on a first Windows launch;
   - closing the window hides it to the tray;
   - "Simulate a question" with the window hidden shows a notification under the app's name, and clicking it (where the OS reports the click) shows the window.
4. Quit from the tray stops the engine on the Mac (Windows modes: phase 4), and so does Cmd+Q. A second launch brings the first window forward. Killing the engine 4 times within the backoff window shows "engine stopped", and Restart brings it back.
5. A profile file imported in the settings dialog is validated by the engine, stored, listed after a restart, used by the start screen's prediction, and removable; the default profile cannot be removed; an invalid file shows the engine's reasons.

## Plans

Phase 1a is two implementation plans. The second works against the protocol and the fixture format that the first freezes.

- **Plan A: the platform.** The fixture format and fixtures; the engine (protocol, docs, store, stdio, seed, dev frame); both transports; the store, transitions and geometry; the shell (supervision, tray, quit, settings and Setup view, notifications, banners); the risk-first slice (Hive, one question card, Reactor) in a browser and in the Tauri window; CI; the Claude Code setup (rules file, `jarvis-app` and `tauri-v2` skills). Done-when items 1, 3 and 4.
- **Plan B: the HUD at parity.** The remaining components and hooks, the Tailwind port of `src/hud.css`, `@fontsource` on both pages, the old page's `?fixture=` loader and `?app=1` switch, and the name, DOM and pixel parity.; then the workflow-profile import ("Workflow profiles in the app"). Done-when items 2 and 5.

### Claims each plan turns into a verification task

Plan A:

- Tauri 2.12 or later fixes the dropped tray clicks on macOS 27.
- Notification plugin 2.6 (Windows, Linux): `on_action` reports `tap`. Windows reports no click from the Action Center.
- macOS `UNUserNotificationCenter` layer: a banner while Jarvis is active, a click from Notification Centre shows the window, the authorization prompt on the ad hoc signed bundle.
- A toast's branding under `tauri dev` and in an installed build.
- `fd-lock` is released when the process is killed, on both OSes.
- The engine exits on stdin EOF when `wslhost.exe` outlives `wsl.exe`.
- `WSL_UTF8=1` with `wsl.exe -l -q`.
- The musl engine runs in the distro.
- The rename semantics of Rust 1.85 or later on Windows.
- `Channel` ordering, and the reply after the snapshot through the relay.
- `ts-rs` exports during `cargo test`.
- `libwebkit2gtk-4.1-dev` on Ubuntu 26.04.
- `tauri-plugin-log` defaults.
- `devCsp` needs (Vite styles and HMR).
- The GitHub Actions multipliers for Windows and macOS.

Plan B:

- Playback without a gesture in WKWebView and WebView2.
- React's `style` prop under `style-src 'self'`.
- Tailwind's static class scanning across `ui/src/`.

## Carried into phase 1b: GitHub rate limits

The user hit GitHub rate limits with today's polling (2026-10-30). Today's watcher runs `board-probe.mjs` every 60 s: `gh project item-list` (GraphQL, paginated) plus `gh issue list` and `gh pr list` per repository, as subprocesses that cannot see a rate-limit header. The workers' own `gh` calls spend the same token's budgets (5,000 REST requests and 5,000 GraphQL points per hour). Phase 1b's engine must handle this gracefully; its spec makes these binding:

1. **One GitHub client in the engine**, using the user's token (`gh auth token`), instead of a `gh` subprocess per probe, so every response's `x-ratelimit-remaining`, `x-ratelimit-reset` and `x-ratelimit-resource` headers are read.
2. **A budget per resource** (`core`, `graphql`) with a reserve kept for the workers and the user's own `gh` use (same token). Below the reserve the engine slows its polling; it never spends the last of a budget on a probe.
3. **Cheap change detection first.** REST polls send `If-None-Match` with the last `ETag` (a `304` does not count against the primary limit); GraphQL queries ask for `rateLimit { cost remaining resetAt }` and fetch only the items a cheap probe showed changed. Evaluate the notifications API (`Last-Modified`, `X-Poll-Interval`) as the change feed.
4. **Back-off.** On a secondary limit (`403`/`429`) wait `retry-after`, or until `x-ratelimit-reset`, else at least 60 s with exponential back-off and jitter; on a primary limit wait until the reset. No retry storm, and no repeated "probe failed" questions: one state, not one question per failure.
5. **Visible, not fatal.** The HUD shows "GitHub rate-limited until hh:mm" (a run status the page draws), the run keeps its state, and polling resumes by itself after the reset.
6. **Tested** against a fake GitHub that returns the rate-limit headers, `304`s, a secondary-limit `403` with `retry-after`, and a primary-limit exhaustion.

## Carried into phase 1b: hosts

The user (2026-10-31): one Jarvis must drive work on several machines, e.g. a web-shop repository on a Mac and an interconnected Delphi project in a Windows VM, all in one UI. Issue #12; research in `docs/design/2026-10-31-multi-machine-research.md`. Remote hosts are built in phase 3b, but phase 1b's host layer (running `claude`, `gh` and `git` where a clone lives) must not need a rewrite for them. Binding for phase 1b's spec:

1. **Hosts are named places.** Every repository maps to `{host, clone path}`; every `claude`, `gh` and `git` call names its host. Phase 1b ships the local host (and WSL); an SSH host is a later launcher, not a new code path through the engine.
2. **Calls are argv arrays**, never shell strings, so no host's shell (sh, cmd.exe, PowerShell) has to quote them.
3. **One dispatcher and one store**, on the machine with the UI. Hosts keep no state; `claude agents --json --all` per host is reconciled on connect.
4. **GitHub is polled from the controller only** (the rate limit is per user, across machines).
5. **Phase 1b's spec decides** whether today's WSL mode (the whole engine inside WSL) becomes one host kind. Two special cases side by side, a WSL mode and SSH hosts, is the shape to avoid.

## Carried into phase 4: Windows acceptance

The user (2026-10-31): "lets move the windows testing in the last phase. It will mostly be used on macOS machines." Phase 1a is accepted on the Mac only. The Windows parts of done-when 3 and 4 (native and WSL mode: fixture states, banners including starting WSL and the first-launch Setup view, hide to tray, notifications, Quit in both modes) and the manual Windows lines of Plan A's Task 17 (console flashes, the installers, the store in `%APPDATA%\dev.jarvis.hud`, WSL mode) are checked with phase 4's installers. Until then the `windows` CI job (build, clippy, tests) keeps running on every push. Phase 1b deletes the shell's WSL mode, the Setup view and the "not configured" and "starting WSL" banners (WSL becomes a host kind); phase 4 run-checks the `wsl` host kind instead.

The Settings mode switch (§4, "The mode can change later in Settings") also moves to phase 4, with the Windows work: macOS has no mode choice, and Plan A built only the first-launch Setup view (the user's choice, 2026-10-31). Phase 1b removes the mode, so there is no switch to build.
