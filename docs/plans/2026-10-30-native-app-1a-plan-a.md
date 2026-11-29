# Jarvis app 1a, Plan A: the platform — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Tauri v2 app that supervises a Rust engine over stdio on macOS, native Windows and Windows+WSL. It shows a first slice of the React HUD from fixture data: the Hive, one question card, the Reactor, the engine banners and the Setup view.

**Architecture:**
- `engine/` is a Rust lib plus the `jarvis-engine` binary: a domain model with no I/O, a JSON-file store behind one actor, and JSON lines on stdin/stdout.
- `shell/` (package `jarvis-shell`) is the Tauri app. It starts the engine as a child, natively or through `wsl.exe --exec`, and relays frames to the UI over one `Channel`. It owns the window, the tray, the notifications and the settings.
- `ui/` is React 19 + TS + Vite + Tailwind v4, behind a `Transport` seam: Tauri IPC, or in-memory fixtures.

**Tech Stack:**
- Rust 1.99.1 pinned in `rust-toolchain.toml` (edition 2024, `rust-version = "1.99"`; bumped together with the toolchain to each new stable): tokio, tokio-util, serde/serde_json, thiserror, anyhow, tracing + tracing-subscriber, fd-lock, ts-rs, insta, directories, futures (for `BoxFuture` in the shell).
- Tauri 2.12 or later, with the single-instance, notification, opener and log plugins.
- React 19, TypeScript strict, Vite 8, Tailwind CSS v4 (`@tailwindcss/vite`), `@fontsource/*`.
- Vitest 5 with two projects: node, and browser (`@vitest/browser-playwright`, headless). Testing Library.

**Spec:** `docs/design/2026-10-30-native-app-1a-design.md`. Read it before any task; "§2" and the like point into it. Plan B (the HUD at parity) gets written after this plan, against the protocol and fixture format this plan freezes.

## Global Constraints

- **Branch and commits.** Work on `feat/native-app`; never commit to `main`. Commit with `git -c user.name=<author> -c user.email=<author's address> commit …` and the trailers `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>` and the session's `Claude-Session` trailer.
- **Untouched folders.** `src/`, `scripts/`, `skill/` and `test/` stay as they are, because live runs use them. The only changes outside the app folders are `schema/samples/run-agent.json` (new) and the root `package.json` `test` glob (Task 2). Root `npm test` passes after every task.
- **Skills to load before editing a folder:**
  - `rust-best-practices` for `engine/` and `shell/`;
  - `tauri-v2` for `shell/` (from Task 8 on);
  - `vercel-react-best-practices`, `tailwind-css`, `vite` and `vitest` for `ui/`;
  - `domain-driven-design` and `implementing-domain-driven-design` for `engine/src/domain/`, `engine/src/protocol/`, `ui/src/model/` and `ui/src/store/`.
  
  The `jarvis-app` skill wins where they differ.
- **Rust gates:** `cargo fmt --check`, `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` and `cargo test --workspace --all-features`.
  - From Task 8 on, run `node shell/scripts/stage-engine.mjs` before the gates, locally and in CI: tauri-build fails unless `shell/binaries/jarvis-engine-<triple>` exists.
  - Workspace lints: clippy `all` deny, `pedantic` warn, `unwrap_used` and `expect_used` deny, with `allow-unwrap-in-tests = true` in `clippy.toml`.
  - Use `#[expect(lint, reason = "…")]`, never `#[allow]`.
  - `thiserror` in the libraries, `anyhow` only in `main`.
- **UI gates:** `npm --prefix ui run check`, which runs `tsc --noEmit`, `eslint .` and `vitest run` (both projects).
- **Pinned dependencies:** commit `Cargo.lock`; install npm packages with `npm install --save-exact`.
- **Cargo path in WSL:** scripts call `$HOME/.cargo/bin/cargo`, because non-login shells lack it on PATH.
- **Protocol version `1`.** Engine exit codes:
  - `0`: stdin EOF;
  - `2`: usage;
  - `3`: protocol mismatch;
  - `4`: store unreadable;
  - `5`: data folder locked or refused;
  - `1`: any other I/O error.
- **Output streams:** the engine's stdout carries frames only; logs go to stderr.
- **Pure domain:** `engine/src/domain/` has no async, no filesystem, no tracing and no wire framing.

## Review Focus

1. **A large or odd attachment.** A 19.9 MiB file round-trips. Over 20 MiB, the shell's `asset_put` refuses it before forwarding. A line over 32 MiB that reaches the engine gets `too_large` with `req: null`, and the engine keeps running. Names with non-ASCII characters and emoji survive. Pinned in Tasks 4, 6 and 10.
2. **A corrupt `store.json` at start.** The engine exits 4, names the file on stderr, and never overwrites it. The shell does not restart on exit 4; it shows "stopped" with that line. Pinned in Tasks 4, 6 and 9.
3. **A missing engine, or a removed WSL distro.** After the restarts, the banner says "stopped" with the OS error, not a silent loop, and Settings stays reachable. Pinned in Task 9 (fake) and Task 17 (a real distro).
4. **A double click, and a send during a restart.** The same `inbox.add` twice is one doc and two `ok` replies. A send during a restart fails with `engine_restarted` and is resent once, after the new generation's snapshot. Pinned in Tasks 4 and 7.
5. **A webview reload.** A second `engine_subscribe` replaces the first and receives the current status and snapshot at once. Pinned in Task 10 (a fake sink) and Task 17 (a real `Channel`).

---

### Task 0 [HUMAN + agent]: Toolchains

- [ ] **Step 1 (user, WSL):** `sudo apt install -y build-essential pkg-config musl-tools libwebkit2gtk-4.1-dev libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev`. Check the list against https://v2.tauri.app/start/prerequisites/ first, and note any difference for Task 8's skill.
- [ ] **Step 2 (agent, WSL):** run `rustup target add x86_64-unknown-linux-musl`, `cargo install tauri-cli --version "^2.12" --locked`, and `npx playwright install --with-deps chromium` (this one needs the user's sudo). Expected: `cargo tauri --version` prints 2.12 or later.
- [ ] **Step 3 (user, Windows):** install rustup (MSVC), VS Build Tools with "Desktop development with C++", Node 24 LTS and Git. Clone to `C:\src\jarvis-hud` and check out `feat/native-app`.
- [ ] **Step 4 (user, Mac):** `xcode-select --install`, rustup, Node 24. Clone, and check out `feat/native-app`.
- [ ] **Step 5:** record `cargo --version` (the pinned 1.99.1) and `node --version` (24 or later) for each environment, for Task 1's commit message.

### Task 1: The `jarvis-app` skill, the rules file and the workspace

**Files:**
- Create: `.claude/skills/jarvis-app/SKILL.md`, `.claude/rules/jarvis-app.md`, `Cargo.toml`, `clippy.toml`, `rustfmt.toml`, `engine/Cargo.toml`, `engine/src/lib.rs`, `engine/src/main.rs`
- Modify: `.gitignore`, adding `target/`, `ui/node_modules/`, `ui/dist/`, `shell/binaries/` and `shell/resources/linux/`

- [ ] **Step 1:** Load superpowers:writing-skills and both DDD skills. Write the `jarvis-app` skill:
  - the architecture (§1); the frames, with their ordering, `rev` and restart rules (§2); the module map from this plan's Interfaces blocks;
  - the gates (Global Constraints);
  - a **ubiquitous language** glossary taken from `docs/skill-contract.md`: Run, Scope, Item, Class, Tier, Track, Question and its kinds, Inbox doc and its kinds, Workflow/Profile, Worker, Gate (G1 to G4), Engine generation, Snapshot, Commit. A type, module or UI label uses these words, never a synonym;
  - a **domain model** section:
    - two bounded contexts. Engine (`engine/src/domain/`) owns the inbox rules, merge, slice and, later, dispatch. HUD (`ui/src/model/`, `ui/src/store/`) owns hexes, cards and transitions;
    - the protocol is their published language. The ts-rs types are DTOs, translated at each edge (`engine/src/protocol/`, `ui/src/transport/`);
    - the domain has no I/O. Ids are newtypes in Rust and branded strings in TS. A state with variants is an enum in Rust and a discriminated union on `kind` in TS;
    - invariants live with their owner: `InboxDoc::may_withdraw`, merge and slice sit in the domain;
    - domain events are past-tense facts: `QuestionAsked` (which becomes `notify`), and in the HUD `CellFlipped`, `CardEntered` and `QuestionsAnnounced`;
    - a review checklist, taken from the two DDD skills' final checklists.
  
  Test it first, per writing-skills. The baseline: ask a subagent without the skill, "From the spec, where do you add an inbox kind `pause`, what do you name its types, and where does its rule live?" With the skill, it names `engine/src/domain/inbox.rs`, uses the glossary terms, and keeps the rule out of `store/` and `stdio/`.
- [ ] **Step 2:** Write `.claude/rules/jarvis-app.md` with frontmatter `paths: ["engine/**", "shell/**", "ui/**", "fixtures/**", "Cargo.toml"]`. Body: "Load the `jarvis-app` skill first", then the per-folder skill list from Global Constraints. Verify in a fresh session: reading `engine/src/lib.rs` brings the rule into context, and reading `src/page.js` does not.
- [ ] **Step 3:** Workspace:
  - Root `Cargo.toml`: `[workspace] members = ["engine"]` (Task 8 adds `shell`), `resolver = "3"`, `[workspace.package] edition = "2024"` and `rust-version = "1.99"` (see Task T1), and `[workspace.lints]` per Global Constraints.
  - `engine/Cargo.toml`: `lints.workspace = true`, a lib, and `[[bin]] name = "jarvis-engine"`.
  - `main.rs` prints usage to stderr and exits 2.
- [ ] **Step 4:** The Rust gates pass.
- [ ] **Step 5:** Commit `chore(app): workspace, gates and the jarvis-app skill`, with the toolchain versions in the body.

### Task 2: Fixtures and the `run-agent` sample

**Files:**
- Create: `fixtures/build.mjs`, `fixtures/{working,stopped,start,agent-none,agent-hot,agent-reset}.json`, `fixtures/merge-cases.json`, `fixtures/fixtures.test.js`, `schema/samples/run-agent.json`
- Modify: the root `package.json` `test` script, adding `'fixtures/**/*.test.js'`

**Interfaces:**
- Produces: the fixture format of §2 Fixtures, `{now, hud: {run, items, questions}, inbox: [{id, …doc}], profiles}`; and `merge-cases.json`, `[{name, target, patch, expected}]`, which Tasks 3 and 7 run.

- [ ] **Step 1: Write the failing test** `fixtures/fixtures.test.js`:
  - each of the six files parses and has exactly the keys `now`, `hud`, `inbox` and `profiles`, with `now === "2026-10-30T10:00:00.000Z"`;
  - in `working.json`, `items["acme-demo-103"].pr.gates` deep-equals `[true, true, true, true]`, and every other item with a `pr` has four gate words;
  - in `start.json`, `hud.run === null`, `items` and `questions` are `{}`, and `inbox` is `[]`;
  - in every file, `profiles` deep-equals `src/profiles.json`;
  - `merge-cases.json` has cases named `object-merge`, `array-replace`, `delete-key`, `new-nested-key` and `set-null`.
- [ ] **Step 2:** `node --test fixtures/fixtures.test.js` fails.
- [ ] **Step 3:** `fixtures/build.mjs`:
  - ports seed.html's builders (`test/fixtures/seed.html` lines 36 to 160), with the clock pinned to `now`;
  - converts boolean gates with the word mapping of `src/hud.js` `gateWordsOf` (line 90), except on `acme-demo-103`;
  - skips items with `pr: null`;
  - takes `profiles` from `src/profiles.json`;
  - writes the six states of §2 Fixtures.
  
  Write `merge-cases.json` by hand, and `run-agent.json` from seed.html's `agentOf` (`{model, modelId, effort, fiveHour, sevenDay, at}`).
- [ ] **Step 4:** `node fixtures/build.mjs && npm test` passes.
- [ ] **Step 5:** Commit `feat(app): fixture states and merge cases`.

### Task 3: Domain model (`engine/src/domain/`)

**Files:**
- Create: `engine/src/domain/{mod,ids,run,item,question,inbox,merge,slice}.rs`, `.cargo/config.toml` (`[env] TS_RS_EXPORT_DIR = { value = "ui/src/protocol/generated", relative = true }`)
- Test: `engine/tests/samples.rs`, and unit tests in each module

**Interfaces:**
- Produces:
  - `HudState { run: Option<Run>, items: BTreeMap<ItemId, Item>, questions: BTreeMap<QuestionId, Question> }`.
  - `Question`, an enum with `#[serde(tag = "kind")]`: `Choice | Confirm | Text | Attach | Permission | Qa`.
  - `InboxDoc`, an enum with `#[serde(tag = "kind")]`: `Answer | Dismiss | Approval | Command | Request | Settings | Start | Message`. Each variant has `at: Timestamp`, `done_at: Option<Timestamp>` and `note: Option<String>`.
  - **The inbox id is not a field.** It is the map key (`BTreeMap<InboxId, InboxDoc>`). The list form `InboxEntry { id: InboxId, #[serde(flatten)] doc: InboxDoc }` (serialized `{id, …doc}`) is defined here, next to `InboxDoc`, and used by the fixture (Task 4) and the wire (Task 5).
  - Newtypes `ItemId`, `QuestionId`, `InboxId` and `AssetId` (a validated non-empty `String`), and `Timestamp`.
  - `ItemNumber` (`#[serde(untagged)] Int(u64) | Text(String)`), `Gates` (`Words([GateWord; 4]) | Legacy([Option<bool>; 4])`), and `history: BTreeMap<u64, String>`.
  - `fn merge(target: &mut serde_json::Value, patch: &serde_json::Value)`.
  - `fn inbox_slice(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>) -> BTreeMap<InboxId, InboxDoc>`, with the rule of §2 Snapshot size.
  - `impl InboxDoc { fn may_withdraw(&self) -> bool }`.
  - `fn question_title(state: &HudState, id: &QuestionId) -> String`: the `title` for a `qa` question; else `"<item title>: <question text>"`; else the question text.
- [ ] **Step 1: Write the failing tests:**
  - `samples::every_sample_round_trips`: for each `schema/samples/*.json`, the type is picked by the file-name prefix (`inbox-*` → `InboxDoc`, `question-*` → `Question`, `item*` → `Item`, `run*` → `Run`). Deserialize, serialize, and `assert_eq!` as `serde_json::Value`;
  - `merge::cases_from_fixtures`, for each case of `fixtures/merge-cases.json`;
  - `slice::keeps_undone`, `slice::keeps_rejected_request`, `slice::keeps_answer_of_current_question`, `slice::drops_answer_of_removed_question`, `slice::keeps_newest_start_and_settings_only`;
  - `inbox::may_withdraw_undone`, `inbox::may_withdraw_rejected_request`, `inbox::may_not_withdraw_done_settings`, `inbox::may_not_withdraw_request_with_item`;
  - `item::n_accepts_int_and_req_string`, `item::gates_accept_words_and_legacy_booleans`;
  - `ids::question_id_rejects_empty`;
  - `title::qa_uses_title`, `title::choice_uses_item_title_and_text`.
- [ ] **Step 2:** `cargo test -p jarvis-engine` fails.
- [ ] **Step 3:** Implement. Each struct has exactly its sample's fields: `#[serde(rename_all = "camelCase")]`, and `skip_serializing_if` only where a sample omits the field. The ts-rs derives (`#[ts(export)]`) export to `ui/src/protocol/generated/`, with `TS_RS_EXPORT_DIR` set in `.cargo/config.toml`.
- [ ] **Step 4:** The tests pass, the gates pass, and the generated `.ts` files are committed.
- [ ] **Step 5:** Commit `feat(engine): domain model with sample round trips`.

### Task 4: Store (`engine/src/store/`)

**Files:**
- Create: `engine/src/store/{mod,file,clock,fixture}.rs`
- Test: unit tests, and `engine/tests/store.rs`

**Interfaces:**
- Consumes: Task 3.
- Produces:
  - `trait Clock: Send + Sync { fn now(&self) -> Timestamp }`, with `SystemClock` and `FixedClock(Timestamp)`.
  - `struct Fixture { now: Timestamp, hud: HudState, inbox: Vec<InboxEntry>, profiles: serde_json::Value }`, the serde of Task 2's format, exported through ts-rs (`#[ts(export)]`) so the UI's `loadFixture` returns this type.
  - `struct Snapshot { rev: u64, state: HudState, inbox: BTreeMap<InboxId, InboxDoc>, profiles: serde_json::Value }`.
  - `struct AssetMeta { id: AssetId, name: String, content_type: String }`, `struct AssetRecord { id, name, content_type, size_bytes: u64 }`, `struct Commit { rev: u64 }`.
  - `Store`:
    - `open(dir: &Path, clock: Arc<dyn Clock>) -> Result<Store, StoreError>`;
    - `seed(dir: &Path, fixture: Fixture) -> Result<Store, StoreError>`, with the clock set to `FixedClock(fixture.now)` and rev 1;
    - `rev()`;
    - `add_inbox(id: InboxId, doc: InboxDoc) -> Result<Commit, StoreError>`;
    - `withdraw(&InboxId) -> Result<Commit, StoreError>`;
    - `put_asset(AssetMeta, &[u8]) -> Result<(AssetRecord, Commit), StoreError>`;
    - `get_asset(&AssetId) -> Result<(String, Vec<u8>), StoreError>`;
    - `delete_asset(&AssetId) -> Result<(bool, Commit), StoreError>`;
    - `apply_patch(&Value) -> Result<(Vec<QuestionId>, Commit), StoreError>`, which returns the new question ids;
    - `snapshot() -> Snapshot`, with the inbox passed through `inbox_slice`.
  - `StoreError`: `Invalid(String) | Exists | Taken | NotFound | TooLarge | Unreadable(PathBuf) | Refused(String) | Io(std::io::Error)`.
- [ ] **Step 1: Write the failing tests:**
  - `add_inbox_same_content_twice_is_one_doc`;
  - `add_inbox_same_id_other_content_is_exists`;
  - `withdraw_done_settings_is_taken`;
  - `commit_raises_rev_by_one`;
  - `rev_survives_reopen`;
  - `stale_tmp_is_removed_and_old_store_kept`;
  - `corrupt_store_is_unreadable_and_bytes_unchanged`;
  - `put_asset_19_9_mib_round_trips`;
  - `put_asset_over_20_mib_is_too_large`;
  - `asset_name_keeps_unicode` (`"résumé 📎.pdf"`);
  - `refuses_data_dir_under_mnt` (`cfg(target_os = "linux")`);
  - `seed_starts_at_rev_1_with_fixture_clock`;
  - `apply_patch_returns_new_question_ids`.
- [ ] **Step 2:** The tests fail.
- [ ] **Step 3:** Implement the commit sequence of §2 Store:
  1. write the temp file and `sync_all` it;
  2. `rename` it over `store.json`; on Windows, retry `ERROR_SHARING_VIOLATION` and `ERROR_ACCESS_DENIED` up to 10 times, 50 ms apart;
  3. on Unix, `sync_all` the folder.
  
  Assets are written the same way under `assets/<id>`. `apply_patch` merges into the `HudState` as a `Value` and deserializes it back; an invalid result gives `Invalid`.
- [ ] **Step 4:** The tests pass; run the gates.
- [ ] **Step 5:** Commit `feat(engine): atomic JSON store`.

### Task 5: Protocol types (`engine/src/protocol/`)

**Files:**
- Create: `engine/src/protocol/{mod,request,event,relay}.rs`
- Test: unit tests with insta snapshots

**Interfaces:**
- Produces, all exported through ts-rs:
  - `const PROTOCOL_VERSION: u32 = 1`.
  - `enum Request`, `#[serde(tag = "type")]`, with the variants renamed to `hello {req, protocol}`, `inbox.add {req, id, doc}`, `inbox.withdraw {req, id}`, `asset.put {req, asset: AssetMeta, base64}`, `asset.get {req, id}`, `asset.delete {req, id}` and `dev.apply {req, patch}`.
  - `enum Event`, `#[serde(tag = "type")]`:
    - `snapshot(SnapshotFrame {rev, state, inbox: Vec<InboxEntry>, profiles})`;
    - `reply(Reply {req: Option<String>, ok, rev, result: Option<Value>, error: Option<ProtocolError>})`;
    - `notify {question: QuestionId, title}`.
  - `struct ProtocolError { code: ErrorCode, message: String }`, and `enum ErrorCode { Invalid, Exists, Taken, NotFound, TooLarge, Protocol, Io, EngineRestarted }` in snake_case. Only the shell produces `engine_restarted`.
  - In `relay.rs`, the shell↔UI types, owned here so ts-rs exports them once:
    - `struct RelayFrame { generation: u32, frame: RelayPayload }`;
    - `enum RelayPayload { Event(Event), Engine(EngineStatus) }`;
    - `struct EngineStatus { state: EngineState, message: Option<String>, stderr_tail: Vec<String> }`;
    - `enum EngineState { Starting, StartingWsl, Ready, Restarting, Stopped, OutOfDate, NotConfigured }`, in kebab-case.
  - `impl From<&StoreError> for ProtocolError`, and `fn to_wire(snapshot: &Snapshot) -> SnapshotFrame`.
- [ ] **Step 1: Write the failing tests:**
  - `request_inbox_add_parses_contract_shape`;
  - `reply_without_req_serializes_null`;
  - `error_codes_are_snake_case`;
  - `engine_state_is_kebab_case`;
  - insta YAML snapshots of one `Reply` and one `SnapshotFrame` from the `stopped` fixture.
- [ ] **Steps 2–4:** The tests fail; implement; they pass. Run the gates and commit the generated TS.
- [ ] **Step 5:** Commit `feat(engine): protocol types`.

### Task 6: The stdio server and the binary

**Files:**
- Create: `engine/src/stdio/{mod,reader,actor,writer}.rs`, `engine/src/serve.rs`
- Modify: `engine/src/main.rs`
- Test: `engine/tests/serve.rs`, which spawns `env!("CARGO_BIN_EXE_jarvis-engine")` with a 5 s timeout per read

**Interfaces:**
- Produces:
  - `async fn serve(opts: ServeOptions) -> Result<(), ServeError>`, with `ServeOptions { data_dir: PathBuf, seed: Option<PathBuf>, dev: bool, protocol_override: Option<u32> }`.
  - `ServeError { Usage, ProtocolMismatch, Unreadable(PathBuf), Locked, Refused(String), Io }`, and `impl From<&ServeError> for ExitCode` giving 2, 3, 4, 5, 5 and 1.
  - The CLI: `jarvis-engine --version` (prints `jarvis-engine <crate version>` and exits 0), and `jarvis-engine serve [--data-dir <dir>] [--seed <fixture>] [--dev] [--protocol <n>]`. `--protocol` is accepted only with `--dev`; it exists to provoke "out of date".
  - The default data folder: `$XDG_STATE_HOME/jarvis-app`, or `~/.local/state/jarvis-app`, on Linux; `directories::ProjectDirs::from("dev", "jarvis", "hud").data_dir()` on macOS and Windows.
- [ ] **Step 1: Write the failing tests:**
  - `hello_gets_snapshot_then_reply`;
  - `version_flag_prints_crate_version`;
  - `hello_with_protocol_2_exits_3`;
  - `inbox_add_snapshot_precedes_reply_and_rev_matches`;
  - `stdin_eof_exits_0`;
  - `second_engine_on_same_dir_exits_5`;
  - `killed_engine_releases_lock`: kill the engine, then a new one starts;
  - `line_over_32_mib_gets_too_large_with_null_req_and_engine_lives`;
  - `non_json_line_gets_protocol_error_and_engine_lives`;
  - `dev_apply_refused_without_dev_flag`;
  - `dev_apply_new_question_emits_notify_with_title`;
  - `asset_get_returns_base64_of_put`;
  - `stdout_has_only_json_lines`, with `RUST_LOG=trace`;
  - `corrupt_store_exits_4_with_path_on_stderr`.
- [ ] **Step 2:** The tests fail.
- [ ] **Step 3:** Implement:
  - **Reader:** `FramedRead` with `LinesCodec::new_with_max_length(32 * 1024 * 1024)`. A `LinesCodecError::MaxLineLengthExceeded` produces a `too_large` reply with `req: null`.
  - **Actor:** a bounded `mpsc` (capacity 64) feeds the actor, which owns `Store`. It publishes snapshots on a `watch`, and replies and notifies on an `mpsc`.
  - **Writer:** writes the newest snapshot before any reply whose `rev` is not older than that snapshot.
  - **Logs:** `tracing_subscriber::fmt().with_writer(std::io::stderr)`.
  - **Lock:** `fd_lock::RwLock` on `<data_dir>/engine.lock`, taken with `try_write()`, never `write()`. Both the lock and its guard are bound in `serve`'s scope for its whole life.
- [ ] **Step 4:** The tests pass on Linux (on Windows through CI from Task 15). Run the gates.
- [ ] **Step 5:** Commit `feat(engine): stdio protocol server`.

### Task 7: UI scaffold, transports and store

**Files:**
- Create: `ui/package.json`, `ui/vite.config.ts`, `ui/vitest.config.ts`, `ui/tsconfig.json`, `ui/eslint.config.js`, `ui/index.html`, `ui/src/main.tsx`, `ui/src/index.css`, `ui/src/transport/{transport,fixture,tauri}.ts`, `ui/src/store/{store,transitions,clock}.ts`
- Test: next to each file

**Interfaces:**
- Consumes: `ui/src/protocol/generated/*` (`Request`, `Event`, `Reply`, `SnapshotFrame`, `RelayFrame`, `EngineStatus`, `ErrorCode`, `AssetMeta`…), `fixtures/*.json` and `fixtures/merge-cases.json`.
- Produces:
  - `interface Transport { send(request: Request): Promise<Reply>; putAsset(meta: AssetMeta, bytes: Uint8Array, req: string): Promise<Reply>; getAsset(id: string): Promise<Blob>; subscribe(onFrame: (frame: RelayFrame) => void): () => void }`.
  - `type FixtureName = "working" | "stopped" | "start" | "agent-none" | "agent-hot" | "agent-reset"`, and `loadFixture(name: FixtureName): Fixture`.
  - `class FixtureTransport implements Transport`:
    - `constructor(fixture: Fixture, options?: { failNext?: ErrorCode; status?: EngineStatus })`;
    - `emitStatus(status)`;
    - `apply(patch)`, with the merge-cases rules;
    - `restart()`: bumps `generation`, fails pending sends with `engine_restarted`, and emits a fresh snapshot with `rev` 1.
  - `class TauriTransport implements Transport`: `invoke("engine_send")`, `invoke("asset_put", bytes, {headers})`, `invoke("asset_get")`, and a `Channel` through `invoke("engine_subscribe")`.
  - `interface Clock { now(): number; subscribe(listener): () => void }`, ticking at 1 Hz, and `fixedClock(iso)`.
  - `type StoreView = { generation: number; rev: number; snapshot: SnapshotFrame | null; engine: EngineStatus }`.
  - `type TransitionEvent = { kind: "cell-flipped"; itemId } | { kind: "card-entered"; questionId } | { kind: "card-folded"; questionId } | { kind: "questions-announced"; count }`.
  - `createStore(transport: Transport): HudStore`, with:
    - `getSnapshot(): StoreView`, cached: a new object only per frame;
    - `subscribe(listener)`;
    - `drainEvents(): TransitionEvent[]`;
    - `send(request): Promise<Reply>`, which settles on the reply once `view.rev >= reply.rev` in the same generation. On `engine_restarted`, it resends once, after the next generation's first snapshot.
  - `transitions(previous: SnapshotFrame | null, next: SnapshotFrame, now: number): TransitionEvent[]`, with the rules of `src/page.js` lines 1765 to 1834.
- [ ] **Step 1:** Scaffold:
  - Vite 8, React 19, TS strict with `noUncheckedIndexedAccess`;
  - `@tailwindcss/vite`, with `@import "tailwindcss"` in `index.css`;
  - Vitest 5 with two projects: `node` for `src/{transport,store,model}/**`, and `browser` for `src/components/**` (provider `@vitest/browser-playwright`, `headless: true`, `instances: [{ browser: "chromium" }]`);
  - ESLint with `eslint-plugin-react-hooks`.
  
  `npm --prefix ui run check` passes on the empty app. In dev, `index.html` reads `?fixture=<name>` to pick `FixtureTransport`; otherwise it uses `TauriTransport`.
- [ ] **Step 2: Write the failing tests:**
  - `fixture applies every merge case`;
  - `fixture inbox.add emits snapshot before reply with rev+1`;
  - `fixture failNext rejects one send`;
  - `store getSnapshot is referentially stable without frames`;
  - `store send settles only after the rev watermark`;
  - `store resends once after restart with engine_restarted` (Review Focus 4);
  - `store resets watermark on new generation`;
  - `transitions flips a cell when its class changes`;
  - `transitions enters a new question`;
  - `transitions emits nothing for an identical snapshot`;
  - `transitions announces once for two new questions in one snapshot`.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `npm --prefix ui run check` passes.
- [ ] **Step 5:** Commit `feat(ui): transports and store`.

### Task 8: Tauri shell skeleton and the `tauri-v2` skill

**Files:**
- Create: `.claude/skills/tauri-v2/{SKILL,SOURCE}.md`; `shell/Cargo.toml` (package `jarvis-shell`, lib `jarvis_shell`, with a path dependency on `jarvis-engine` for `protocol`); `shell/build.rs`, `shell/src/{main,lib}.rs`, `shell/tauri.conf.json`, `shell/tauri.windows.conf.json`, `shell/capabilities/main.json`, `shell/icons/*` (from `cargo tauri icon`), `shell/scripts/stage-engine.mjs`
- Modify: the root `Cargo.toml` members

**Interfaces:**
- Produces: `pub fn run()`, which registers, in order, single-instance, log, notification and opener. The config:
  - `identifier` `dev.jarvis.hud`, `productName` `Jarvis`;
  - `build.frontendDist` `../ui/dist`, `devUrl` `http://localhost:5173`;
  - `beforeDevCommand` `npm --prefix ../ui run dev`;
  - `beforeBuildCommand` `npm --prefix ../ui run build && node scripts/stage-engine.mjs --release`;
  - `bundle.externalBin` `["binaries/jarvis-engine"]`;
  - the CSP of §4, and a `devCsp` that adds `style-src 'unsafe-inline'` and `connect-src ws://localhost:5173`.
- [ ] **Step 1:** Load writing-skills and write the `tauri-v2` skill:
  - the official index `https://v2.tauri.app/llms.txt`, with "fetch the page before writing Tauri code";
  - one line per §4 fact, with its URL:
    - single-instance first, then `show()` and `set_focus()`;
    - `show_menu_on_left_click(false)`;
    - `ExitRequested` vs `app.exit`;
    - `Reopen` behind `cfg(target_os = "macos")`;
    - externalBin naming by target triple, and tauri-build failing when the file is missing;
    - resources per platform config;
    - app commands need no permission without a `permissions/` folder;
    - CSP `ipc:` plus `http://ipc.localhost`;
    - log rotation;
    - notification `on_action` with `tap`;
    - `CREATE_NO_WINDOW`;
    - `WSL_UTF8=1`;
  - Task 0's prerequisites.
  
  Mark each line "verified <date>" or "unverified". Check it as before: a subagent wires a tray without the skill, then with it. With the skill, it uses `show_menu_on_left_click(false)` and the `Reopen` cfg.
- [ ] **Step 2:** `stage-engine.mjs [--release]` builds `jarvis-engine` for the host triple (the `host:` line of `rustc -vV`) and copies it to `shell/binaries/jarvis-engine-<triple>[.exe]`. On Windows:
  - if `JARVIS_MUSL_ENGINE` names a file, it copies that file to `shell/resources/linux/jarvis-engine`;
  - if the variable is unset, it writes a placeholder file holding `missing` and prints a warning. A local Windows build then runs native mode only, and WSL mode reports "not configured: no Linux engine in this build".
- [ ] **Step 3:** The capability file `main.json` lists `core:default` and `opener:allow-open-url` with the scopes `https://*`, `http://localhost:*` and `http://127.0.0.1:*`, and nothing for `shell` or `notification`.
  
  Log: `tauri_plugin_log::Builder` with `max_file_size(1_000_000)` and `RotationStrategy::KeepSome(5)`, in every build. Read the plugin's source for its defaults and note them in the skill.
- [ ] **Step 4:** `npm --prefix ui run build && node shell/scripts/stage-engine.mjs && cargo build -p jarvis-shell` passes in WSL, and the Rust gates pass. `cargo tauri dev` (from `shell/`) opens the UI scaffold in WSLg, with no CSP errors in the devtools console.
- [ ] **Step 5:** Commit `feat(shell): Tauri skeleton and tauri-v2 skill`.

### Task 9: Restart policy and the supervisor

**Files:**
- Create: `shell/src/engine/{mod,policy,launch,supervisor}.rs`, `shell/src/bin/stub-engine.rs` (`required-features = ["stub"]`)
- Test: `shell/tests/supervisor.rs`

**Interfaces:**
- Consumes: the protocol types (`Request`, `Event`, `RelayFrame`, `EngineStatus`).
- Produces:
  - `struct LaunchSpec { program: PathBuf, args: Vec<String>, env: Vec<(String, String)>, cwd: Option<PathBuf>, starting: EngineState, hello_timeout: Duration }`: `starting` is the status shown until `hello`'s reply (`Starting`, or `StartingWsl` in WSL mode); after `hello_timeout` without it, the status becomes `Stopped`.
  - `fn native_launch(engine: &Path, data_dir: &Path) -> LaunchSpec` (in `launch.rs`): `serve --data-dir <data_dir>`, `starting: Starting`, `hello_timeout: 10 s`. Under `cfg(debug_assertions)` it adds `--dev` and appends the whitespace-split `JARVIS_ENGINE_ARGS` environment variable.
  - `struct RunRecord { started: Instant, exited: Instant, code: Option<i32> }`.
  - `fn restart_decision(history: &[RunRecord], now: Instant) -> Decision`, with `enum Decision { RestartAfter(Duration), Stop(StopReason) }` and `enum StopReason { OutOfDate, Unreadable, TooManyExits, SpawnFailed(String) }`. The timing of §4: 1 s, 5 s, 15 s; a run of 60 s or more resets the count; codes 3 and 4 are never restarted.
  - `trait FrameSink: Send + Sync { fn deliver(&self, frame: RelayFrame) }`.
  - `trait EngineControl: Send + Sync { fn send(&self, request: Request) -> Result<(), SendError>; fn restart(&self); fn relaunch(&self, spec: LaunchSpec); fn shutdown(&self, timeout: Duration) -> BoxFuture<'_, ()> }`, with `enum SendError { NotRunning, Restarted }`. `relaunch` shuts the current child down and starts the new spec as a new generation.
  - `struct Supervisor`, which implements `EngineControl`. `Supervisor::start(spec: LaunchSpec, sink: Arc<dyn FrameSink>) -> Arc<Supervisor>`. It keeps the last `EngineStatus`, the last snapshot, and a 20-line stderr ring.
- [ ] **Step 1: Write the failing tests.** The stub engine replies to `hello`; flags make it exit with a code, hang, or print a non-JSON line.
  - `policy::restarts_after_1_5_15_then_stops`;
  - `policy::sixty_second_run_resets_count`;
  - `policy::exit_3_stops_out_of_date`;
  - `policy::exit_4_stops_unreadable`;
  - `supervisor::pending_requests_fail_with_engine_restarted`;
  - `supervisor::frames_from_old_generation_are_dropped`;
  - `supervisor::missing_program_ends_stopped_with_os_error`;
  - `supervisor::shutdown_closes_stdin_then_kills_after_timeout`;
  - `supervisor::stderr_tail_keeps_last_20_lines`;
  - `supervisor::relaunch_starts_new_generation_with_new_spec`;
  - `supervisor::hello_timeout_ends_stopped`;
  - `launch::native_launch_adds_dev_and_extra_args_in_debug`.
- [ ] **Steps 2–4:** The tests fail; implement (on Windows, `creation_flags(CREATE_NO_WINDOW)`; the engine's stderr goes to the log plugin and to the ring); `cargo test -p jarvis-shell --features stub` passes. Run the gates.
- [ ] **Step 5:** Commit `feat(shell): engine restart policy and supervisor`.

### Task 10: Relay and commands

**Files:**
- Create: `shell/src/engine/relay.rs`, `shell/src/commands.rs`
- Modify: `shell/src/lib.rs`
- Test: `shell/tests/relay.rs`

**Interfaces:**
- Consumes: `Supervisor`, `FrameSink`.
- Produces:
  - `struct ChannelSink`, which holds the current `Channel<RelayFrame>`. `replace(channel)` sends the current status, then the last snapshot.
  - `fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>>` in `lib.rs`: it resolves the sidecar next to `std::env::current_exe()` (`jarvis-engine[.exe]`) and the native data folder, then calls `Supervisor::start(native_launch(…), sink)`, and manages the `Supervisor` as Tauri state. On Windows with no saved mode (Task 12 adds the check), it starts nothing and holds the status `NotConfigured`.
  - Commands:
    - `engine_subscribe(channel: Channel<RelayFrame>)`;
    - `engine_send(request: serde_json::Value) -> Result<(), String>`;
    - `engine_restart()`;
    - `asset_put(request: tauri::ipc::Request) -> Result<(), String>`: a raw body with the headers `x-req`, `x-asset-id`, `x-asset-name` and `content-type`. Over 20 MiB it returns `Err("too_large")` without forwarding;
    - `asset_get(id: String) -> Result<tauri::ipc::Response, String>`.
- [ ] **Step 1: Write the failing tests,** with a `FrameSink` recorder standing in for the `Channel`:
  - `relay::second_subscribe_replaces_first_and_gets_status_and_snapshot` (Review Focus 5);
  - `relay::keeps_snapshot_before_reply_order`;
  - `relay::non_json_stdout_line_is_logged_not_relayed`;
  - `commands::asset_put_over_20_mib_is_refused_before_engine`.
- [ ] **Steps 2–4:** The tests fail; implement; they pass. Run the gates.
- [ ] **Step 5:** Commit `feat(shell): relay and commands`.

### Task 11: Window, tray, quit, single instance

**Files:**
- Create: `shell/src/{window,tray}.rs`
- Modify: `shell/src/lib.rs`

**Interfaces:**
- Produces:
  - `async fn quit_sequence(engine: &dyn EngineControl, exit: impl FnOnce())`. It is the only path, both from the tray's Quit and from `RunEvent::ExitRequested` (which calls `prevent_exit` first).
  - A debug-only tray item "Simulate a question": a `dev.apply` with the first question of `fixtures/working.json`, under a new id. Debug builds start the engine with `--dev` (the `LaunchSpec` built in `launch.rs` adds it under `cfg(debug_assertions)`); release builds never do.
- [ ] **Step 1: Write the failing tests,** with a fake `EngineControl`: `quit_waits_for_engine_then_exits` and `quit_kills_after_5s_then_exits`.
- [ ] **Step 2:** Implement per §4:
  - `CloseRequested` → `prevent_close`, then `hide`;
  - the tray: Show HUD and Quit (plus the debug item), with `show_menu_on_left_click(false)`, so a left click shows the window;
  - `Reopen` behind `cfg(target_os = "macos")`;
  - the single-instance callback calls `show()` and `set_focus()`.
- [ ] **Step 3:** The tests pass. Check by hand in WSLg: closing hides the window; the tray shows; after Quit, `pgrep jarvis-engine` prints nothing; a second `cargo tauri dev` focuses the first window.
- [ ] **Step 4:** Commit `feat(shell): window, tray and quit`.

### Task 12: Modes, settings and the WSL launch

**Files:**
- Create: `shell/src/modes/{mod,detect,wsl,settings}.rs`, and `shell/tests/fixtures/wsl-l-q.txt`, captured on this PC with `WSL_UTF8=1 wsl.exe -l -q`
- Modify: `shell/src/commands.rs`

**Interfaces:**
- Produces:
  - `fn parse_distros(output: &str) -> Vec<String>`, which drops blank lines and `docker-desktop*`.
  - `enum Mode { Native, Wsl }`.
  - `struct DistroReport { name: String, home: String, claude: bool }` and `struct DetectReport { native: Option<PathBuf>, distros: Vec<DistroReport> }`, exported through ts-rs.
  - `async fn detect_modes() -> DetectReport`.
  - `struct Settings { mode: Option<Mode>, distro: Option<String>, engine_path: Option<String>, claude_path: Option<String>, gh_path: Option<String> }`, stored in `settings.json` under `app_config_dir` and exported through ts-rs.
  - `async fn wsl_home(distro: &str) -> Result<String, ModeError>`: `wsl.exe -d <distro> --exec sh -c 'printf %s "$HOME"'`, run before every WSL start.
  - `fn wsl_launch(settings: &Settings, home: &str, engine: &str) -> LaunchSpec`: `starting: StartingWsl`, `hello_timeout: 90 s`.
  - `enum ModeError { WslMissing, DistroMissing(String), CommandFailed { code: Option<i32> }, EngineMissing }` (thiserror).
  - `async fn ensure_wsl_engine(distro: &str, home: &str, resource: &Path) -> Result<String, ModeError>`: it compares `<home>/.local/share/jarvis-app/bin/jarvis-engine --version` with the shell's crate version, and on a difference copies the resource with `install -m 755` to a temporary name and renames it over. It returns the absolute engine path.
  - Commands:
    - `detect_modes`;
    - `settings_get`;
    - `settings_set`, refused while the last snapshot's `run.state == "working"`. On success it calls `Supervisor::relaunch` with `native_launch` or `wsl_launch`, which starts the engine in the new mode.
  
  On macOS, `settings_get` reports `mode: native` and there is no Setup.
- [ ] **Step 1: Write the failing tests:**
  - `parse_distros_skips_docker_desktop_and_blank`, on the captured file;
  - `wsl_launch_uses_exec_cd_and_absolute_paths`: no argument contains `~`;
  - `settings_round_trip`;
  - `settings_set_refused_while_working`;
  - `no_saved_mode_on_windows_is_not_configured` (`cfg(windows)`);
  - `macos_mode_is_native` (`cfg(target_os = "macos")`).
- [ ] **Steps 2–4:** The tests fail; implement; they pass. Run the gates. In the implementation:
  - `wsl.exe` runs with `WSL_UTF8=1` and `CREATE_NO_WINDOW`, and only its exit codes count;
  - the status is "starting-wsl" until `hello`'s reply, with a 90 s timeout, then "stopped".
- [ ] **Step 5:** Commit `feat(shell): modes, settings and WSL launch`.

### Task 13: Notifications

**Files:**
- Create: `shell/src/notify.rs`
- Modify: `shell/src/engine/relay.rs`

- [ ] **Step 1: Write the failing test:** `should_notify(visible: bool, focused: bool) -> bool` is true unless the window is both visible and focused.
- [ ] **Step 2:** Implement: on an `Event::Notify` where `should_notify` is true, show a notification titled with `title`. Register `on_action` before the first `show`; on `tap`, call `show()` and `set_focus()`.
- [ ] **Step 3:** The test passes; run the gates. The checks by hand are in Task 17.
- [ ] **Step 4:** Commit `feat(shell): question notifications`.

### Task 14: `hud.ts` port

**Files:** Create `ui/src/model/hud.ts`, `ui/src/model/hud.test.ts`, `ui/parity/dropped.json`.

**Interfaces:**
- Produces:
  - `hud.ts`, with the exported names of `src/hud.js` (lines 90 to 1250), except `startCommand`, `wakeComment`, `waitingSummary`, `wakesNow` and the wake helpers;
  - `isOffline(run, engine: EngineStatus, now)`, which reads the engine status (§3 Changed);
  - `ui/parity/dropped.json`: `[{ "test": "<old name>", "file": "src/hud.test.js" | "src/page.test.js", "reason": "<removed feature>" }]`.
- [ ] **Step 1:** Port `src/hud.test.js` to Vitest, each test titled with its old name. The tests of removed features go to `dropped.json` with a reason. Run: it fails (no module).
- [ ] **Step 2:** Port `hud.ts`, with its types from `ui/src/protocol/generated`. Run: it passes.
- [ ] **Step 3:** `npm --prefix ui run check` passes, and so does root `npm test`.
- [ ] **Step 4:** Commit `feat(ui): hud model in TypeScript`.

### Task 15: CI

**Files:** Create `.github/workflows/app.yml`.

- [ ] **Step 1:** The jobs of §5 CI:
  - **`ubuntu-latest`, every push:**
    1. the apt prerequisites, and a cache for `~/.cargo` and `target`;
    2. `npm --prefix ui ci && npm --prefix ui run build`, then `node shell/scripts/stage-engine.mjs`;
    3. the Rust gates;
    4. `npm ci && npm test`;
    5. `npx --prefix ui playwright install --with-deps chromium`, then `npm --prefix ui run check`;
    6. `git diff --exit-code ui/src/protocol/generated`;
    7. `apt install musl-tools`, then `cargo build -p jarvis-engine --release --target x86_64-unknown-linux-musl`, kept in the Actions cache under `engine-musl-<sha>` (dispatch only; no artifact storage).
  - **`windows-latest`, every push:**
    1. a cache;
    2. `npm --prefix ui ci && npm --prefix ui run build`, then `node shell/scripts/stage-engine.mjs`;
    3. `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` and `cargo test --workspace --all-features`.
  - **`workflow_dispatch`:** a `release` job creates the draft prerelease `bundle-<run_id>`; `bundle-windows` (restores `engine-musl-<sha>` from the Actions cache and sets `JARVIS_MUSL_ENGINE`) and `bundle-macos` each run `cargo tauri build` and upload the installers to that draft release with `gh release upload`. No artifact storage is used; `.github/workflows/cleanup.yml` prunes old drafts, artifacts and engine caches weekly (Task T2).
- [ ] **Step 2:** Ask the user once before the first push of `feat/native-app`. Push, and get both per-push jobs green. Read the Actions billing multipliers for Windows and macOS, and correct §5 if they differ.
- [ ] **Step 3:** Commit `ci(app): lint, test and on-demand bundles`.

### Task 16: The first HUD slice

**Files:**
- Create: `ui/src/model/geometry.ts` and its test; `ui/src/components/{App,SetupView,EngineStatus,Hive,ChoiceCard,Reactor}.tsx` and their tests; `ui/src/audio/player.ts` and its test
- Modify: `ui/src/index.css`, adding the `@theme` tokens and keyframes these components use, ported from `src/hud.css`

**Interfaces:**
- Consumes: `HudStore`, `Transport`, `hud.ts`, `DetectReport`, `Settings`.
- Produces:
  - `geometry.ts`:
    - `hexPositions(count, columns)`;
    - `hiveWidth(columns)`;
    - `ringDash(fraction: number, radius: number): { dasharray: string; dashoffset: string }`;
    - `customProperties(view): Record<\`--${string}\`, string>`, the eight properties of `page.js` lines 262 to 351 and 1160.
  - `App` routes `not-configured` to `SetupView`, and every other state to the HUD.
  - `SetupView` calls `invoke("detect_modes")` and `invoke("settings_set")` through a `ShellApi` interface (`detectModes(): Promise<DetectReport>`, `saveSettings(s: Settings): Promise<void>`), with a fake in the tests.
  - `createAudioPlayer(): AudioPlayer`, with `play(line)`, created once outside React.
- [ ] **Step 1:** The geometry tests use the values the old page computes for `working` at 1440 and 390 widths. Capture them by evaluating `src/page.js`'s functions in Playwright on `test/fixtures/seed.html`. The tests fail; implement; they pass.
- [ ] **Step 2: Write the failing component tests** (browser project, on `FixtureTransport(loadFixture("working"))`):
  - `App shows SetupView on not-configured`;
  - `SetupView lists native and distros`;
  - `SetupView with nothing found names the checked paths and offers retry`;
  - `EngineStatus shows stopped with stderr tail and Restart`;
  - `Hive renders one cell per item with data-testid`;
  - `Hive keeps cell DOM nodes across a snapshot`;
  - `ChoiceCard sends inbox.add answer with questionAskedAt`;
  - `Reactor countdown changes each second without re-rendering Hive`;
  - `audio plays one announcement under StrictMode`.
- [ ] **Step 3:** Implement with Tailwind utilities, static class strings, and the `data-*` hooks of the old markup (`src/index.html`, and the `src/page.js` templates for these regions).
- [ ] **Step 4:** `npm --prefix ui run check` passes. Then check by hand, both with `npm --prefix ui run dev` and `?fixture=working` in a browser, and with `cargo tauri dev` in WSLg:
  - the Hive, the card and the Reactor show;
  - a choice click shows the answered card after the round trip;
  - the devtools console shows no CSP violation.
- [ ] **Step 5:** Commit `feat(ui): first HUD slice`.

### Task 17 [HUMAN + agent]: Plan A acceptance (done-when 1, 3, 4)

**Files:** Create `docs/plans/2026-10-30-native-app-1a-acceptance.md`.

- [x] **Step 0 (user):** Free GitHub Actions artifact storage on the account, or raise its limit. The first per-push run hit "Artifact storage quota has been hit".
- [x] **Step 1:** The per-push CI jobs are green on the last commit. Run `workflow_dispatch` twice:
  - with `debug: true`, for the manual lines that need the dev gates: "Simulate a question" and seeding (`--protocol` and seeding on Linux are now covered by `e2e-app`);
  - with `debug: false`, for branding and the release CSP.
  
  Install the Windows and macOS builds. Confirm the Mac is Apple Silicon, since the macOS bundle is arm64 only.
  
  To show a fixture state on an installed debug build, quit the app, then seed its data folder once:
  `<installed jarvis-engine> serve --data-dir <app data folder> --seed fixtures/working.json`, closing its stdin right away (`< /dev/null`, or `NUL` on Windows). Then start the app again.
- [x] **Step 2:** Check what no driver reaches, on the Mac. The Windows lines (native and WSL) moved to phase 4 (design doc, "Carried into phase 4: Windows acceptance"); they stay below for that phase.

  **Automated (Task T3, every push).** These lines are now CI tests; the job must be green on the last commit, and they are not checked by hand again. `ui/e2e` is the browser e2e over the fixtures (Chromium, `npm --prefix ui run e2e`, job `ubuntu`). `e2e-app` is the real debug app with its engine over tauri-driver in WebKitGTK (Linux, `npm --prefix e2e-app test`, job `e2e-app`).
  - Done-when 3, the window shows the fixture states: automated: `ui/e2e/render.spec.ts` "<fixture> renders the hive, the reactor and its cards" (all six fixtures, 1440×900 and 390×844); `e2e-app/specs/seeded.e2e.mjs` "loads the window and shows the seeded working state".
  - Done-when 3, the banners (starting, starting WSL, restarting, stopped, out of date, not configured and the Setup view): automated: `ui/e2e/engine-status.spec.ts` "the <state> banner", "the stopped banner shows the stderr tail, and Restart brings the engine back", "not-configured routes to the Setup view"; `ui/e2e/setup.spec.ts` "nothing found lists every checked path, with Retry and the path fields", "a distro that failed is named with its error", "a refused save shows the refusal's text", "a refusal while the engine starts reads as words, with its code". On the real engine: the restarting, stopped and out-of-date specs below.
  - Done-when 4, killing the engine 4 times within the backoff window shows "engine stopped", and Restart brings it back: automated: `e2e-app/specs/restarts.e2e.mjs` "stops after four kills within the backoff window, and Restart brings the engine back".
  - Done-when 4, no engine outlives the app: automated: `e2e-app/specs/shutdown.e2e.mjs` "leaves no jarvis-engine process behind" (the app process ends, as when the OS ends it; Quit from the tray stays manual).
  - **Reload** (Review Focus 5, on a real `Channel`): automated: `e2e-app/specs/seeded.e2e.mjs` "shows the same state after a reload, from the same engine (Review Focus 5)".
  - **Reload while restarting** shows the status only, with no stale snapshot: automated: `e2e-app/specs/reload-restarting.e2e.mjs` "shows the restarting status only, with no stale snapshot, then the state again".
  - **Out of date** (`JARVIS_ENGINE_ARGS="--protocol 2"` → "engine out of date", no restart): automated: `e2e-app/specs/out-of-date.e2e.mjs` "shows 'engine out of date' and is not restarted" (no engine process afterwards, one engine run in the log).
  - **Corrupt store** (Review Focus 2: "stopped" naming the file and the reason, no restart, bytes unchanged): automated: `e2e-app/specs/corrupt-store.e2e.mjs` "shows 'stopped' naming the file and the reason, and leaves its bytes as they were".
  - **A choice click reaches the engine's store:** automated: `ui/e2e/answer.spec.ts` "a choice click sends the answer and folds the card into its row"; `e2e-app/specs/seeded.e2e.mjs` "writes the answer doc of a choice click to the engine's store on disk".
  - **Logs, Linux:** the log file exists and holds the engine's stderr lines: automated, read by `out-of-date.e2e.mjs` and `corrupt-store.e2e.mjs`.
  - **Clock:** no React "getSnapshot should be cached" warning: automated: `ui/src/components/Reactor.clock.test.tsx` "Reactor on the system clock renders under StrictMode with no React error" (Vitest browser mode, the system clock, a wall clock that moves between reads); `ui/src/store/clock.test.ts` "the system clock holds its value before anyone listens, and a first subscribe reads the time again". (`ui/e2e` runs on the fixtures' pinned clock and `e2e-app` on a production build, so neither can see this warning.)
  - **Release UI:** no dev hook or fixture in the release build: automated: `npm --prefix ui run check:dist` (job `ubuntu`).
  - **Links:** quarantined, `ui/e2e/links.spec.ts` (`test.fixme`). No Plan A state shows a link: a card shows its Item's links only while that Item is not the selected hex, yet a card is shown only for the selected Item. The test runs once Plan B's Item panel shows links; until then this line cannot be checked by hand either.

  **Manual (no driver reaches these).**
  - **Tray:** closing the window hides it to the tray; Quit from the tray stops the engine in all three modes (`pgrep jarvis-engine`, or `wsl.exe -d Ubuntu --exec pgrep jarvis-engine`, prints nothing). On the Mac, a left click on the tray icon shows the window (Tauri 2.12 or later, on macOS 27).
  - **Second launch while hidden:** a second launch while the window is hidden to the tray brings it forward.
  - **Notification:** hide the window, then "Simulate a question" → a notification under the name "Jarvis". Clicking it shows the window (on Windows, from the toast, not from the Action Center).
  - **Audio while hidden:** hide the window, then simulate a question → the voice plays while the window is hidden. This checks that `document.hidden` turns true in WebView2 and WKWebView.
  - **macOS window:** Reopen from the dock shows the window; Cmd+Q stops the engine; pressing Cmd+Q twice while the engine stops quits exactly once.
  - **No console flashes (Windows):** no console window appears at engine start, during `detect_modes`, or during a WSL start (`CREATE_NO_WINDOW`).
  - **Installing the unsigned builds:** install the Windows and macOS builds. On Windows, the store lands in the app data folder (`%APPDATA%\dev.jarvis.hud`), next to `settings.json` and the logs, not in a second folder. The release build's devtools console, or its log, shows no CSP violation. Note whether Ctrl+R or Cmd+R reloads at all in a release webview.
  - **WSL mode on this PC:**
    - Setup lists Ubuntu and not docker-desktop;
    - "starting WSL" shows, then the HUD;
    - `wsl --terminate Ubuntu` while the app runs → restarts, then "stopped" with the error (Review Focus 3);
    - after Quit, `wsl.exe -d Ubuntu --exec pgrep jarvis-engine` prints nothing;
    - after ending the shell in Task Manager, the same `pgrep` prints nothing within 5 s;
    - `ldd` on the installed engine says "not a dynamic executable";
    - Quit while "starting WSL" (VM boot) → the app exits and no `wsl.exe` or engine is left;
    - after a failed WSL start, Restart relaunches the saved mode;
    - switching between native and WSL shows the other folder's state. A switch while `run.state` is `working` is refused, with the message shown.
  - **Log rotation:** on each OS a log file exists with the engine's stderr lines in it, and it rotates at 1 MB.
  
  Write each line's outcome (pass, or what was seen) into the acceptance file.
- [x] **Step 3:** Update every "unverified" line of the `tauri-v2` skill from what Step 2 showed.
- [x] **Step 4:** Commit `docs(app): plan A acceptance`. Next: write Plan B.
