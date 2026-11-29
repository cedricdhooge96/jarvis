# Settings, rebuilt: Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:subagent-driven-development. Steps use checkbox (`- [ ]`) syntax.

**Goal:** Settings becomes a rail of fixed sections that each say what is true now, with one rule for when a change takes effect: a setting waits for Apply, an action acts at once.

**Architecture:** A pure registry and draft in `ui/src/model/settings/` describe the sections, the settings and the staged changes; new primitives render them; `SettingsDialog` becomes a shell that routes between sections, which keep their own controls and stage through one hook. The engine gains its version and a device's "connected" in the snapshot.

**Tech Stack:** React 19, TypeScript, Tailwind v4, vitest, Playwright; Rust for two snapshot fields; Tauri v2 for one command.

**Spec:** `docs/design/2026-11-10-settings-design.md`. Canvas: "Jarvis Settings" (the user's artifact; its pages Desktop states, Phone states and Shared components are the visual reference, except where spec S10 differs).

## Global Constraints

- A setting takes effect only on Apply; an action acts at once and sits under the label `ACTIONS · ACT AT ONCE, NOT STAGED`. Hosts are all actions (spec S2).
- Rules live in `ui/src/model/settings/`, pure: no React, no transport, no `Date.now()` (time is a parameter, in milliseconds as the doc builders take it). Components render and call.
- House primitives only (`.claude/rules/ui-components.md`); a new shared piece is a primitive with a README line; every interactive one carries the `pressed:` look.
- **Selectors (spec S8).** A control that still exists keeps its `data-part` and `data-action`. The dialog stays `data-part="settings-dialog"`; section roots stay `profiles`, `hosts`, `gateway`, `repositories`; new roots `limits`, `about` (`quit` moved into it, Task 10).
  - Retired: `save-settings`, `settings-submit`, `settings-error`.
  - Moved: `close-dialog` (with `data-dialog="settings-dialog"`) is the dialog's Close button, named "Close".
  - New: the rail `data-part="settings-nav"`; a row `data-action="open-section"` with `data-section="<id>"`; Back `data-action="back-to-sections"`; the search field `data-part="settings-search"`; the Changed entry `data-section="changed"`; the bar `data-part="apply-bar"` with `apply-settings`, `discard-settings`, `undo-settings`; a staged mark `data-part="staged-mark"`; `open-add-ssh`; `open-pair`; `toggle-host` (with `aria-expanded`); `rescan-all`; `cancel-add-ssh`; the add step's Back `back-to-hosts` (on the phone, in place of `back-to-sections`); a host's reason `host-reason`, under its card's head; `replace-profile-file`; `save-profile-copy`; a repository tab `data-repo-tab="<owner/name>"`; `forget-device`.
  - Moved in Hosts (Task 7): `clones-found` is in the card's head, beside `host-state`; `add-distro` is on each distro's button (its `data-part` and `data-action`); `host-kind` reads one word (`local`, `wsl`, `ssh`).
  - New in Profiles (Task 8): `replace-profile` (each imported card's Replace, beside its `replace-profile-file` input), the card's `profile-chip` (BUILT IN or IMPORTED), the built-in card's `profile-copy-note`.
  - New in Remote HUD (Task 9): `open-pair` (Pair a device) with its line `pair-opens`; the pairing step's `back-to-remote` (on the phone, in place of `back-to-sections`), `cancel-pair`, `pair-lead`, `pair-expired`, `pair-replacing`, `copy-pair-code`, `new-pair-code`, `pair-next`; a device's `connected-now`; off's set-up steps `set-up` and their `set-up-command`. Retired: `loopback-note` (its words are in the set-up steps).
  - Moved in About and Quit (Task 10): `quit` is the Quit row of `about` (the button keeps `data-action="quit"`), no longer a section root; new `about-facts`, `restart-engine`, and on a remote tab `forget-device` with its question `forget-device-dialog`.
  - Read by the specs since Tasks 4 to 10: Limits' `holds-now`; Search's `search-results`; the close question's `discard-changes-dialog`; a host's `not-probed`; the pairing step's `pair-reasons`; the primitives' parts `heading`, `reason` (one per line) and `consequence` of the Apply bar (`data-mode` its mode), and `tag` and `count` of the rail's rows.
  - New in Task 11: a section's head `section-head` with its `lead`, and on a remote tab `read-only-note` holding `read-only-tag` and `read-only` (the reason line, as before); a setting row's `hint`; a read-only host's `qa-address-value`; `data-tone` on a `Switch`. Moved: on the phone `back-to-sections`, `back-to-hosts` and `back-to-remote` are in the dialog's head bar (`:scope > div`), no longer in the main or the section; `test-step` is on each step's `li`, its name and its status two children; the Remote HUD's `gateway-toggle` is named "Remote HUD" and reads Off or On.
  - New in Task 11's second round: Hosts' `hosts-need-you` line and its `show-host` link; the Remote HUD's `pair-lead` moved from the step's box into the section's lead while the step shows (still one `pair-lead`); Back is a bordered chevron (`IconButton`, named Back), its `data-action` unchanged; the dev switch `setHostCandidates`.
  - `[data-source-of]` keeps the bare words "default" and "set here" (shown in capitals by CSS); a cap's mark reads "this run" or "no cap" (no `[data-source-of]`).
- Section ids: `limits`, `repositories`, `profiles`, `hosts`, `remote`, `app`. Groups: `RUN`, `WORK`, `MACHINES`, `ACCESS`, `APP`.
- A remote client (`shell === null`) stages nothing of `remote.*`, and sees Profiles, Hosts and Remote HUD read-only (`model/role.ts`); nothing new may send what `DESKTOP_ONLY_REQUESTS` lists.
- Phone: 390 × 844, no horizontal page scroll, targets ≥ 44 px; the wide breakpoint is the house's one (`WIDE_QUERY`, 75rem).
- `PROTOCOL_VERSION` goes 3 → 4 in Task 1 and nowhere else; a later binding change fails the hash test.
- Scoped retesting only; never push; never a real `claude` or GitHub; no organisation names; sample names are `acme/demo` style. A vitest run that fails with "Port 63315 is already in use" met another run: rerun it.

## Review Focus

1. Apply is refused half way: the engine takes a `settings` doc with an `ok` reply and a note ("Max ratings cannot go below the 9 the Run used"). The keys that moved leave the draft, the one that did not stays, the bar names it with the note. Tests in Task 2 (`settled`) and Task 5.
2. The live value moves under a staged one (another device applied): the row says "changed elsewhere: now X", Apply sends the staged value. Tests in Task 2 and Task 5.
3. Settings is closed, by Escape too, with staged changes: it asks; Keep editing loses nothing; while an Apply waits, Close and Discard still work. Tests in Task 3 (`onCancel`) and Task 5.
4. No Run yet (the start screen), or the Run stops with caps staged: Limits shows agents only, the staged caps read "no longer applies" and are never sent; nothing throws. Tests in Task 2 and Task 4.
5. A remote tab: no control, Search result or Changed row lets it stage or send a desktop-only request. Tests in Task 2, Task 6 and Tasks 7 to 10.

---

### Task 1: The snapshot's two facts, the shell's paths, the tab's sign-out

**Skills:** `jarvis-app`, `rust-best-practices`, `tauri-v2`, `vitest`.

**Files:** Modify `engine/src/protocol/` (`SnapshotFrame`, `to_wire`, `DeviceView` in `event.rs`, `mod.rs`, `gate.rs`'s and `mod.rs`'s tests that pin 3), `engine/src/gateway/{mod.rs,ws.rs}` (the connected report; `ws.rs`'s tests that pin 3), `engine/src/stdio/` (`Live`, the actor's fold of the report, `writer.rs`'s frame literals), `engine/tests/` where a snapshot is built, `shell/src/{commands.rs,lib.rs,bin/stub-engine.rs}`, `shell/tests/relay.rs`, `ui/src/protocol/version.ts`, generated types, `ui/src/store/store.ts`, `ui/src/transport/{shell.ts,fixture.ts,web.ts,tauri.test.ts}`, `ui/src/{main.tsx,boot.ts,dev.ts}`, `ui/src/components/{App.tsx,test-support.tsx}`, `fixtures/samples/`, `docs/hud-contract.md`, the skill.

**Interfaces — Produces:**
- `SnapshotFrame.engineVersion: string` (`CARGO_PKG_VERSION`), flat; in the UI store as `snapshot.engineVersion`.
- `DeviceView.connected: boolean`: true while the device holds at least one socket. The gateway reports a device's first socket opening and its last one closing through the gateway's port to the actor; the actor keeps it in `Live`, raises `rev` and publishes, and writes nothing to the store.
- `PROTOCOL_VERSION = 4` in Rust and `ui/src/protocol/version.ts`, with the new `BINDINGS_SHA256`.
- `ShellApi.about(): Promise<{ dataDir: string; logPath: string }>` over the Tauri command `app_about`: `app.path().app_data_dir()` and `app.path().app_log_dir()` joined with `<package_info().name>.log`.
- `WebTransport.forget(): void`: closes the socket, clears the reconnect timer, removes the stored token, ends the store's waiters, and shows the pair screen's code form with no problem text. `AppProps.onForget: (() => void) | null`, wired in `main.tsx` and `dev.ts`; a remote fixture always has a `FixturePairing`, linked unless `&pair`.
- `FixtureTransport` takes a `settings` doc as the engine's `take_settings` does (the agents onto its settings, the caps onto `hud.run`, a cap below the used count kept with the engine's note, `doneAt` set).

- [ ] Red tests: the snapshot carries the engine's version; a device reads `connected` while its socket is open and not after its last socket closed (through the engine binary, as `engine/tests/gateway.rs` does); the two version tests at 4; `app_about`'s paths equal Tauri's resolvers'; `forget()` does all five things and no reconnect follows; the fixture's `settings` doc moves the values and notes a refused cap.
- [ ] Implement. The literal 3s move to the constant or to 4: `engine/src/gateway/ws.rs` (tests), `engine/src/protocol/mod.rs` and `gate.rs` (tests), `docs/hud-contract.md`, the skill.

### Task 2: The registry and the draft (pure)

**Skills:** `jarvis-app`, `domain-driven-design`, `vitest`.

**Files:** Create `ui/src/model/settings/{view.ts,sections.ts,settings.ts,draft.ts,apply.ts,find.ts,holds.ts}` and a test beside each. Modify `fixtures/hud-lines.json` (keys `waitsForASlot`, `fixWaitsForASlot`), `engine/src/domain/dispatch.rs` and `follow.rs` (tests that pin `WAITS_FOR_A_SLOT`'s prefix and `FIX_WAITS_FOR_A_SLOT` to those keys, as `follow.rs`'s existing hud-lines test does).

**Interfaces — Produces** (exact names; later tasks import them):
- `view.ts`: `type SettingsView = { run: Run | null; items: readonly StoredItem[]; holds: readonly CapHold[]; maxWorkers: number; inbox: readonly InboxEntry[]; hosts: readonly HostView[]; profiles: readonly Profile[]; gateway: GatewayView | null; github: GithubState; engineVersion: string | null; role: Role }`; `settingsViewOf(input: { snapshot: StoreSnapshot | null; stored: FromStore; holds: readonly CapHold[]; role: Role }): SettingsView` (the implementer names the two input types after what `App.tsx` already holds; the function is the one place that builds the view).
- `sections.ts`: `type SectionId = "limits" | "repositories" | "profiles" | "hosts" | "remote" | "app"`; `type SectionRow = { id: SectionId; group: "RUN" | "WORK" | "MACHINES" | "ACCESS" | "APP"; label: string; state: string; tone: "plain" | "good" | "danger"; mark: "staged" | "needs" | "readOnly" | null; staged: number }`; `sectionRows(view: SettingsView, draft: Draft): SectionRow[]` (always six, in the spec's order; state lines and "needs you" as spec §4); `firstSection(rows: readonly SectionRow[]): SectionId`.
- `settings.ts`: `type SettingKey = string` (`limits.maxWorkers`, `limits.maxRatings`, `limits.maxStarts`, `repo:<owner/name>:<rule>`, `remote.enabled`, `remote.port`); `type SettingValue = string | number | boolean | null` (null: the default for a rule, no cap for a cap); `type Setting = { key: SettingKey; section: SectionId; crumb: string; label: string; keywords: readonly string[]; live: SettingValue; fallback: SettingValue; source: "default" | "set"; show(value: SettingValue): string }`; `settingsOf(view: SettingsView): Setting[]` (the caps only while `isRunLive`; `remote.*` only for the desktop role and with a gateway; the six rules per repository of `repoRowsOf`). No control lives here (spec S10): a section owns its widgets.
- `draft.ts`: `type Draft = ReadonlyMap<SettingKey, { value: SettingValue; seen: SettingValue }>` (`seen` is the live value when it was staged); `EMPTY_DRAFT`; `stage(draft: Draft, setting: Setting, value: SettingValue): Draft` (a value equal to `live` with the same source removes the key; null against a `set` value is a change); `unstage(draft, key)`; `type Change = { key: SettingKey; section: SectionId; label: string; from: string; to: string; consequence: string | null; elsewhere: string | null; gone: boolean }`; `changesOf(view: SettingsView, draft: Draft): Change[]` (`elsewhere` is the live value's text when it differs from `seen`; `gone` when `settingsOf(view)` no longer has the key; the gateway's consequences: "starts a listener on 127.0.0.1:<port>", "stops the listener and closes <n> devices' sockets", "a new port closes <n> devices' sockets"); `refusal(setting: Setting, value: SettingValue, view: SettingsView): string | null` (a cap through `capField`; a port through `portOf`).
- `apply.ts`: `type ApplyStep = { keys: readonly SettingKey[]; send: { kind: "doc"; doc: InboxDoc } | { kind: "request"; request: Omit<Request, "req"> } }`; `applySteps(view: SettingsView, draft: Draft, now: number): ApplyStep[]` in the order `settings` doc, `repoSettings` docs by repository name, `gateway.set`; never a `gone` key; `settled(view: SettingsView, step: ApplyStep, draft: Draft): { left: SettingKey[]; reason: string | null }` (`left` are the step's keys whose live value now equals the staged one; `reason` is the taken doc's `note` when a key did not move, else null); `inverse(view: SettingsView, draft: Draft): { draft: Draft; cannot: { key: SettingKey; why: string }[] }` (for Undo; a cap that had no value before "cannot": "no doc removes a cap").
- `find.ts`: `changedFromDefault(view: SettingsView, draft: Draft): Setting[]` (spec S9, staged ones too); `search(view: SettingsView, query: string): { settings: Setting[]; sections: SectionId[] }` (case-insensitive, every word of the query in the label, crumb or keywords; an empty query → both empty).
- `holds.ts`: `holdsNow(view: SettingsView): string[]` (one line per `view.holds`, then one for the Items whose `next` starts with `waitsForASlot` or equals `fixWaitsForASlot` and that no cap line already counts; `[]` with no live Run).

- [ ] Red tests, in the spec's words, for each of the above; plus Review Focus 1 (`settled` with a noted cap), 2 (`elsewhere`), 4 (`run: null`; a `gone` cap), 5 (role `remote`: no `remote.*` setting, `readOnly` marks); Use default on a value set here that equals the default is a change.
- [ ] Implement.

### Task 3: The primitives

**Skills:** `jarvis-app`, `vercel-composition-patterns`, `tailwind-css`, `design-system-patterns`, `vitest`.

**Files:** Create `ui/src/components/ui/{SectionNav.tsx,SettingRow.tsx,ApplyBar.tsx,Tabs.tsx}` with tests, `ui/src/hooks/useWide.ts`. Modify `ui/src/components/ui/{Dialog.tsx,README.md,pressed.ts}` and `SettingsDialog.tsx`'s one `matchMedia(WIDE_QUERY)` call (the calls in `App.tsx` and `Hive.tsx` stay).

**Interfaces — Consumes:** `SectionRow`, `Change` (types only). **Produces:**
- `<SectionNav rows current onOpen look="rail" | "list" search changed />` with `search = { value, onChange }`, `changed = { count, current, onOpen }`; a `nav` with `data-part="settings-nav"`; each row a button with `data-action="open-section"`, `data-section`, and `aria-current="true"` on the current one.
- `<SettingRow label mark tone crumb stacked onUseDefault onOpen>{control}</SettingRow>` with `tone: "default" | "set" | "staged"`; `mark` is the line under the label (`data-part="staged-mark"` when staged); with `onOpen` and no children the whole row is a link (Changed and Search).
- `<ApplyBar mode changes reason busy onApply onDiscard onUndo />` with `mode: "staged" | "applied" | "failed"`, `changes: readonly Pick<Change, "label" | "from" | "to" | "consequence" | "gone">[]`.
- `<Tabs label value onValueChange options />`: a `tablist` for any number of options, scrolling sideways inside itself below the wide breakpoint.
- `Dialog`: `size="page"` with parts `Dialog.Nav`, `Dialog.Main` (the one scroller, reset to the top on open) and `Dialog.Foot`: at the wide breakpoint a panel of `min(1200px, 100vw - 48px)` by `min(760px, 100vh - 48px)`, the nav beside the main; below it the sheet, the foot pinned. It opens with its title focused, as `sheet`. `onCancel?(): boolean` on the native `cancel` event: `false` prevents the close.
- `useWide(): boolean`.

- [ ] Red tests: each primitive's looks per tone and mode at 390 px and 1440 px; the pressed look; `aria-current`; 44 px targets; `Tabs` with seven options at 390 px scrolls inside itself and the page does not; the `page` dialog's two layouts and its focus on open; `onCancel` returning `false` keeps the dialog open on Escape, and a second Escape reaches a `ConfirmDialog` opened over it, not the dialog under it.
- [ ] Implement to the canvas's "Shared components" page.

### Task 4: The shell of Settings

**Skills:** `jarvis-app`, `vercel-react-best-practices`, `vercel-composition-patterns`, `vitest`, `playwright-cli`.

**Files:** Modify `ui/src/components/{SettingsDialog.tsx,SettingsDialog.test.tsx,App.tsx,App.test.tsx,Header.test.tsx}`, `ui/e2e/{support.ts,hosts.spec.ts,profiles.spec.ts,resize.spec.ts,phone.spec.ts}`, `ui/e2e-gateway/gateway.spec.ts`, `e2e-app/support.mjs`, `e2e-app/specs/{profiles,repo-settings,ssh-host,board,acceptance,acceptance-ssh,acceptance-workers,acceptance-merge,acceptance-agents}.e2e.mjs`. Create `ui/src/components/settings/LimitsSection.tsx` (root `data-part="limits"`).

**Interfaces — Consumes:** Tasks 2 and 3. **Produces:**
- `SettingsDialogProps = { open; onClose; returnFocus; view: SettingsView; readView(): SettingsView; send; clock; shell: ShellApi | null; profileImport; candidates; onForget: (() => void) | null; onNotice; onSent }` (`readView` builds the view from the store's newest snapshot; Task 5 needs it after an await). `App` builds `view` with `settingsViewOf` and passes its own `capHolds` result.
- The dialog is `Dialog size="page"`: `SectionNav` from `sectionRows`, one section at a time, opening on `firstSection`; below the wide breakpoint the list first, then the section with Back (`back-to-sections`); a row press moves the focus to the section's heading, Back returns it to the row, Escape on a section goes back to the list.
- In this task the sections behave as today (they still apply at once), and Limits keeps a Save of its own inside `LimitsSection` until Task 5.
- `openSettings(section)` (the section required) in `e2e-app/support.mjs` and `ui/e2e/support.ts`: opens the dialog, then presses the section's row; `closeSettings()` presses the dialog's Close.

- [ ] Red tests: six rows with their state lines; a row opens its section and only that section is in the page; the first section is the one that needs you; the phone flow and its focus moves; `run: null` renders (Review Focus 4); Close and Escape as today.
- [ ] Implement.
- [ ] Every spec that reaches into a section opens it first; `ui/e2e/resize.spec.ts` measures `Dialog.Main`; `ui/e2e/phone.spec.ts`'s "every section" sweep walks the six sections; the gateway e2e's Settings case opens each of its three sections. Run `ui/e2e` (hosts, profiles, resize, render, phone), `e2e:gateway`, and `e2e-app`'s `repo-settings`, `ssh-host`, `profiles` and `board` specs, and `JARVIS_ACCEPTANCE=fake` for `acceptance.e2e.mjs`.

### Task 5: Staged settings and the Apply bar

**Skills:** as Task 4.

**Files:** Create `ui/src/components/settings/useSettingsDraft.ts` with its test. Modify `SettingsDialog.tsx`, `settings/LimitsSection.tsx`, `RepositoriesSection.tsx`, `GatewaySection.tsx` (the toggle and the port only), their tests, `e2e-app/specs/repo-settings.e2e.mjs`, `ui/e2e/resize.spec.ts`.

**Interfaces — Consumes:** Task 2's `stage`, `changesOf`, `applySteps`, `settled`, `inverse`, `refusal`, `holdsNow`; Task 3's `SettingRow`, `ApplyBar`, `Tabs`, `Dialog.onCancel`. **Produces:** `useSettingsDraft({ view, readView, send, now }): { draft; stage(setting, value); changes; mode; reason; busy; apply(); discard(); undo(); undoable }`; a section takes `settings: Setting[]` of its own and `onStage(key, value)`, keeps its own widgets and selectors, and shows each row through `SettingRow`.

- [ ] Red tests: a staged row is gold with "STAGED · was <old>"; staging the live value back removes the change; Use default stages null; nothing is sent before Apply (Repositories no longer sends on a click, Limits has no Save); Apply sends the steps in order, each with a fresh `req`, and after each ok reply reads `readView()` and drops `settled`'s keys; a noted cap stops the run and the bar is `failed` with the note (Review Focus 1); a reply that is not ok and a send that throws do the same with their message; a restart mid-run sends each doc once (the store's resend, not the hook's); after Apply the bar is `applied`, and Undo sends `inverse` and names what it cannot; a moved live value shows "changed elsewhere: now X" (Review Focus 2); Close and Escape with a staged change ask, Keep editing keeps the draft, and while an Apply waits Close and Discard still work and a late reply is ignored (Review Focus 3); a `gone` change reads "no longer applies" and is not sent (Review Focus 4); Limits shows `holdsNow`'s lines and a cap's `refusal` before Apply; Repositories has a `Tabs` entry per repository.
- [ ] Implement. `repo-settings.e2e.mjs` presses Apply after its choice and reads `[data-source-of]` after it.

### Task 6: Changed and Search

**Skills:** as Task 4.

**Files:** Create `ui/src/components/settings/{ChangedSection.tsx,SearchResults.tsx}` with tests. Modify `SettingsDialog.tsx` and its test.

- [ ] Red tests: Changed lists exactly `changedFromDefault`, each a link row with its crumb and value ("old → staged" when staged) and Use default; the rail's count matches; a press opens the setting's section with that row focused; typing in the search field shows `search`'s settings as link rows and its sections as links; clearing it returns to the section; a remote tab finds no `remote.*` row (Review Focus 5); on the phone both are a screen with Back.
- [ ] Implement.

### Task 7: Hosts to the design

**Skills:** as Task 4.

**Files:** Modify `ui/src/components/{HostsSection.tsx,HostsSection.test.tsx}`, `ui/e2e/{hosts.spec.ts,phone.spec.ts}`, `e2e-app/support.mjs` (`openHost(name)`), `e2e-app/specs/{ssh-host,board,profiles,acceptance-ssh}.e2e.mjs`.

- [ ] A card per host: place, name, kind, state, and its reason when it has one; `toggle-host` opens its clone folders, tools and logins, QA address and every control it has today; a host that needs you opens by itself. The actions label, Rescan all, Add WSL distro. `open-add-ssh` opens the section's second step, which holds `ssh-alias`, `test-ssh`, the steps, the verdict and `add-ssh` as today.
- [ ] Red tests in both roles (remote: read-only, Rescan kept, no `open-add-ssh`); the specs open the host's card and the add step before they use what is inside.

### Task 8: Profiles to the design

**Skills:** as Task 4.

**Files:** Modify `ui/src/components/{ProfilesSection.tsx,ProfilesSection.test.tsx}`, `ui/src/hooks/useProfileImport.ts`, `ui/src/model/workflows.ts`, `ui/e2e/profiles.spec.ts`, `e2e-app/support.mjs`.

- [ ] A card per profile. Replace (`replace-profile-file`, one per imported card; `profile-file` stays the single Import picker): a file whose `profileNameOf(file.name)` is not the card's is refused "this file is the profile <x>, not <y>: its name is its file's name"; no second ask. Save a copy (`save-profile-copy`): `TextLink.Download` of the snapshot's fields without `name`, as `<name>.json`; `default`'s card says a copy imports only under another file name.
- [ ] Red tests in both roles (remote: no Import, Replace or Remove; Save a copy stays).

### Task 9: Remote HUD to the design

**Skills:** as Task 4.

**Files:** Modify `ui/src/components/{GatewaySection.tsx,GatewaySection.test.tsx}`, `ui/src/model/gateway.ts`, `ui/e2e/phone.spec.ts`, `ui/e2e-gateway/gateway.spec.ts`.

- [ ] Devices read "connected now" from `DeviceView.connected`, else last seen; `open-pair` opens the pairing as the section's second step, holding `device-name`, `pair-device`, `pair-code`, `pair-countdown`; off shows the three set-up steps with the staged or live port in the command; the gateway's error is the section's banner. The toggle and the port stay staged rows from Task 5.
- [ ] Red tests in both roles; the gateway e2e checks "connected now" on the paired device from the desktop's snapshot.

### Task 10: About and Quit

**Skills:** as Task 4, plus `tauri-v2`.

**Files:** Create `ui/src/components/settings/AboutSection.tsx` with its test (root `data-part="about"`, holding the `quit` part on a desktop). Delete `QuitSection.tsx` and its test. Modify `SettingsDialog.tsx`, `ui/e2e/phone.spec.ts`.

- [ ] Engine version, protocol, GitHub's state, the agent's two windows when the Run has them. Desktop: `about()`'s two paths, Restart the engine, Quit. Remote: `forget-device` with a confirm, then `onForget`.
- [ ] Red tests in both roles; a remote tab has no Restart, Quit or paths (Review Focus 5).

### Task 11: Every state on a phone and a desktop, the judge, the docs

**Skills:** as Task 4, plus `design-system-patterns`.

**Files:** Modify `ui/e2e/phone.spec.ts`, `.claude/skills/jarvis-app/SKILL.md` (the UI's module map: `model/settings/`), `ui/src/components/ui/README.md`, `docs/hud-contract.md`, `docs/dev-env.md` if a command changed.

- [ ] The sweep visits every board of the canvas's Desktop states (at 1440 × 900) and Phone states (at 390 × 844), plus a failed Apply, the close ask, Undo's "cannot", and the empty states (no Run, no repository, no device, the gateway's error). Its scroll, target and touch-path checks hold.
- [ ] A Fable agent (effort medium) judges the screenshots against the canvas, knowing spec S10; its verdict in the ledger; must-fixes fixed.
- [ ] Docs true to the code.

### Close

- [ ] Final review (the most capable model); one fix wave; CI green; the user looks at the real app on the desktop and the phone; PR; merge.

## Rulings

From the plan review (Fable, effort high, 2026-11-10; 12 findings, all applied). Later rulings are added here in order.

- **SP-1** (finding 1): a step settles on the snapshot, not on the reply: the engine answers `ok` to a `settings` doc and notes a refused cap on the doc. Cost if wrong: a key that never moves for another reason reads as refused.
- **SP-2** (finding 2): "What holds work now" reads App's own `capHolds` result and two new `hud-lines.json` keys pinned to the engine's constants. Cost if wrong: one more shared fixture line to keep.
- **SP-3** (finding 3): a staged value may be null (Use default, no cap); Undo leaves out a cap the Apply first set; a staged key whose setting is gone is never sent. Cost if wrong: Undo looks incomplete in one case, and says why.
- **SP-4** (finding 4): spec S8 is a table of kept, retired, moved and new selectors, not "everything stays". Cost if wrong: more e2e edits than planned; they are listed per task.
- **SP-5** (finding 5): `Dialog` gets `onCancel` and the parts `Nav`, `Main`, `Foot`; `page` opens with its title focused. Cost if wrong: none seen.
- **SP-6** (findings 6 and 7): the snapshot gains `engineVersion` (flat) and `DeviceView.connected` in one bump to protocol 4; the log path comes from Tauri's resolver. Cost if wrong: remote tabs reload once.
- **SP-7** (finding 8): Hosts, Profiles, Remote HUD and About are four tasks; `Tabs` is a primitive of Task 3; the dev switch `&settings=` is dropped. Cost if wrong: none seen.
- **SP-8** (finding 10, spec S10): a row of Changed or Search is a link to its setting, not a second control. This is where the build differs from the canvas. Cost if wrong: one more press from those two lists; a control can be added there later without changing the model.
- **SP-9** (finding 9): Replace takes only the file of the card's own name, with no second ask; a copy holds no comments. Cost if wrong: a user renames a file before replacing.
- **SP-10** (finding 11): while an Apply waits, Close and Discard stay live and a late reply is ignored. Cost if wrong: a change the user discarded mid-Apply still lands; the bar's "applied" would not say so.

From the final whole-branch review and its fix wave (2026-11-11).

- **SP-11** (final review I1; the controller's): a close nobody confirmed keeps the draft. `Dialog`'s `onClose` says why it closed, `asked` or `forced` (a `cancel` the browser no longer lets the page refuse, Android's second system Back, or a close with no request); Settings discards on Discard or a Close with nothing staged only. A forced close keeps the draft and its bar, drops the Undo, and lets an Apply that waits run to its end with no applied bar after it; the next open shows the first section that holds a change, its moved rows "changed elsewhere". The dialog is never reopened against the browser. Cost if wrong: a draft waits across a close, and a user who meant to leave finds it at the next open.
- **SP-12** (final review): a cap's mark reads "this run" or "no cap", with no `[data-source-of]`: a cap is the Run's own value and has no default (S9). Cost if wrong: one more word to learn on Limits.
- **SP-13** (final review): on a wide screen a device's Revoke sits right of its name. Cost if wrong: none seen.
- **SP-14** (final review): no retry countdown on a host's card: the host state the engine publishes holds no time of the next try. Cost if wrong: an unreachable host says nothing of when it is tried again (spec §10).
- **SP-15** (final review): staging is not blocked by a refusal the HUD knows of; the engine's note on the taken doc fails the bar and names why. Cost if wrong: a user stages a value the engine then refuses, and learns it at Apply.
- **SP-16** (final review; reversed by the user at the look): About's Quit asks while changes are staged (`quit-staged-dialog`, "Quit and lose 2 changes?"); the tray's Quit still exits without asking, because the shell does not know the draft. Cost if wrong: a staged change is lost at a tray Quit (spec §10).
- **SP-17** (final review): profile cards come in the snapshot's name order. Cost if wrong: none seen.
- **SP-18** (final review): sections are not kept mounted while hidden; state that must outlive a switch of section is lifted into hooks `App` holds (Add SSH host, Pair, a profile import, Restart). Cost if wrong: a new piece of section state is lost at a switch until it is lifted too.
- **SP-19** (final review; filed, then built on 2026-11-11, see SP-25 to SP-29): three small rules sat in components; the engine ordered settings docs by the sender's clock; a parked Item under the slot line; the three on-demand acceptance specs were edited for the new Settings and never run.
- **SP-20** (the controller's): the branch was renamed `feat/native-app-settings` rather than widening the workflow's trigger. Cost if wrong: an odd branch name.
- **SP-21** (the controller's): the stale pairing code was fixed in Task 9, which rebuilt pairing, not in Task 4. Cost if wrong: none now; the branch showed an expired code between the two.
- **SP-22** (final review m9): About's log path keeps `with_extension("log")`, as the log plugin writes its file. Cost if wrong: none for a package name without a dot.
- **SP-23** (found by `settings-apply.e2e.mjs`): when the system names no download folder (Linux without `user-dirs.dirs`, as in WSL), a download saves under `~/Downloads`, which the shell makes on demand; only an absolute home counts. A folder the system names is never made: when it is missing the download is refused, with a line in the log and nothing in the HUD. The e2e names its own folder. Checked once in the real app with a scratch home and no `user-dirs.dirs` (2026-11-11). Cost if wrong: a file lands in a folder the user did not expect.
- **SP-24** (found on 2026-11-11): the two UI tests that failed under a full run had causes. A `userEvent` action's timeout is what is left of the test's 15 s, and two `AddDialog` tests typed 54 keys through the whole App (now filled). A `Dialog` returned the focus only in its `close` event, a task after Chromium had put it elsewhere (SP-27). Filed: other slow tests can still run out of time with every core busy.
- **SP-25** (open work, m4): the three rules live in the model: `choose` (`draft.ts`), `stepShows` (`sections.ts`), `capUsedOf` (`settings.ts`). `choose`, not `stagedOf`, holds "the default's value on a rule at its default stages nothing": Undo and the settle read `stagedOf`. Cost if wrong: none seen.
- **SP-26** (open work, m8): `settings` and `repoSettings` docs go by the engine's taking order (`doneAt`), not the sender's `at`; a `start` doc is stamped after the docs taken before it and its Run is dated by `run.beganAt`; a refused `start` doc caps no Workers. Why: every live doc reaches the one actor in order and nothing queues offline. Rejected: keeping the `at` order and explaining the refusal, which leaves a correct change refused. Cost if wrong: a doc replayed out of order would win; the one replay (docs left untaken at a stop) runs in id order.
- **SP-27** (open work): a close a `Dialog` makes finishes in the same task (reported, focus returned), every `Dialog` answers Escape on the key, a held Escape's repeats do nothing, and the `close` event handles only a close the browser made. Checked on WebKitGTK by real key presses in `settings-apply.e2e.mjs`. Cost if wrong: a runtime that sends no `close` event after `close()` is covered by the per-showing flag; WKWebView was not run.
- **SP-28** (open work, L18): a parked Item's held start is left out of the slot line (the engine never starts it); its held fix still counts, and a parked PR Item held by a reached Max starts is named by that cap. Cost if wrong: one line names the wrong setting.
- **SP-29** (open work): `acceptance-merge` ran on the fakes with the new Settings and passed; `acceptance-workers` and `acceptance-agents` have only real modes (a real `claude`, real PRs) and were not run: their one edited line is the same as the merge spec's. Run them before the next release. Cost if wrong: a break shows at their next use.
- **SP-30** (open work): the lint and e2e tools take minimatch 11 and glob 14 through `overrides` (dev tools only); remove the overrides when eslint and mocha ask for minimatch 11 themselves. `glib` 0.18 stays: gtk 0.18 under tauri pins it. Cost if wrong: a tool breaks on a glob; lint and the e2e suite ran.
