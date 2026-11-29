# Native app phase 3c: improvements over the old page — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build the 15 improvements of issue #20, so the app looks and behaves as the user asked during the Mac acceptance, on the desktop and at 390 px.

**Architecture:** Each item is a small change in one layer: a rule in `engine/src/domain/`, a shell command or tray item in `shell/`, a token, model rule or primitive in `ui/`. No protocol or store change: a starting Worker is read from what the snapshot already holds, and nothing is stored in the engine that the shell or the browser can hold.

**Tech Stack:** As main (Rust 1.99.1, Tauri 2.12, React 19, TS strict, Vite 8, Tailwind v4, WebdriverIO, Playwright). No new dependency.

**Spec:** `docs/plans/2026-11-01-native-app-improvements.md` (the 15 items and its Corrections of 2026-11-11). The code is the authority for every existing name; where this plan and the code differ, the code wins and the implementer says so.

## Global Constraints

- No organisation names anywhere. Rust lints as `jarvis-app` says; `#[expect]`, never `#[allow]`.
- UI: components build from the primitives in `ui/src/components/ui/` (`.claude/rules/ui-components.md`); colours only through semantic tokens (`ui/scripts/token-guard.mjs`); a rule lives in `ui/src/model/`, never in a component.
- No formatter is run over a file (the repo has no prettier config; long lines are the house style).
- Protocol stays 4 and the store schema stays 4: no task changes a generated binding (`--lib protocol` proves it).
- Every visual change is checked at 1440 × 900 and at 390 × 844 with touch (`ui/e2e/sweep.ts` and its PNGs): no sideways scroll, touch targets at least 44 px below 1200 px, and no fact that lives only in a tooltip or `title`.
- Motion respects `prefers-reduced-motion` (`ui/src/index.css`, the reduced-motion block).
- Scoped retesting (CLAUDE.md): fmt, clippy, and only the touched tests; e2e only for the spec a task names. A vitest run that exits 1 only for a taken port is run again.
- TDD: a red test first for each behaviour; a report says when a test went green without a red run.
- Implementers never push, never run a real `claude` or GitHub.

## Review Focus

1. **A start that never lands** (a start that fails, a host lost mid-boot) and **a Worker that is not new** (a resume, an adopted row, a relay): the first must stop looking like starting when the engine gives up, the second must never look like it. Tests in Task 6.
2. **A notification click for a Question that is gone** (answered on the phone meanwhile, or of an earlier Run): the window shows and nothing else happens; no error, no stale selection. Test in Task 8.
3. **Sound "on" in a browser tab before the first gesture**: the icon must not say sound plays while the browser still blocks it. Test in Task 8.
4. **An image that is not an image** (an SVG, a broken or huge file, a file whose bytes fail to load on a remote tab): no script runs, the viewer shows a refusal, the chip stays. Tests in Task 5.
6. **A notification click while a dialog holds unsent input** (Add with text, Settings with staged changes): the click selects the Item behind it and closes nothing. Test in Task 8.
7. **A tooltip inside a scroll area** (after Task 9 the columns clip their overflow): it stays whole. Test in Task 10.
5. **A literal `~` priority and mixed priorities** (`⭐ P1`, `P0`, `~`, none): only "no priority" moves to the end. Tests in Task 1.

---

## Order and file ownership

| Wave | Tasks (parallel inside a wave) |
| --- | --- |
| 1 | T1 (engine: board order), T2 (ui: QA tone and QA rows), T3 (ui: FactList, ListRow), T4 (shell: notification click payload, notifications toggle, its file), T5 (ui: attachments) |
| 2 | T6 (ui model: a starting Worker), after T2; T8 (ui: header icons, tooltip, sound default, the HUD half of T4), after T4 |
| 3 | T9 (ui: scroll areas), after T8; T7 (shell: the debug sequence), after T6 |
| 4 | T10 (e2e and docs), then T11 (sizes onto Tailwind's scale), alone and last |

---

### Task 1: Items with no priority dispatch last (item 14)

**Files:** `engine/src/domain/board.rs` (`priority_order`, `dispatch_order`, the doc comment that says "none as `~`"), `fixtures/port-cases/order.json`, `docs/hud-contract.md` if it names the order.

- [ ] Red tests in `board.rs`: an Item with no priority sorts after `P0`, after `⭐ P1` and after a literal `~`; two Items with no priority keep their board order; replace `no_priority_compares_as_a_tilde`.
- [ ] Update the two `order.json` cases ("no priority is ~, which comes first", "⭐ P1 / P0 / ~") to the new order; a literal `~` keeps its own collation place.
- [ ] `priority_order` compares `Option`: `None` greater than every `Some`, `Some` by the existing collator.
- [ ] Gates: `--lib board --lib dispatch --lib gate`, `-E 'binary(github_board)'`.

**Ruling I-1:** `order.json` is no longer a port of a script (the script is deleted); it is the rule's own golden file and changes with it. Cost if wrong: none.

### Task 2: QA is its own type with its own colour; QA rows on one grid (items 1, 2)

**Files:** `ui/src/index.css` (primitives, state pairs, `.hud-ring-qa`, the reduced-motion list), `ui/src/model/cell.ts`, `hex.ts`, `types.ts`, `ui/src/components/ui/tones.ts`, `HexCell.tsx`, `Card.tsx`, `QaTest.tsx`, `ui/src/components/QaCard.tsx`, their tests, `ui/scripts/guard.test.mjs` if it lists tokens.

- [ ] Tokens: `--color-orange: #ff8c42`, its tint `#1f1008`, the pair `--color-state-qa` / `--color-state-qa-tint`.
- [ ] Model (red tests first in `cell.test.ts`, `hud.test.ts`, `geometry.test.ts`): the cell word's order is PERMISSION, then QUESTION (any open `choice`, `confirm`, `text` or `attach` Question), then QA (only when every open Question of the Item is a `qa` plan), then the Worker's word, then the Class's word. A QA cell has the tone `qa`. In `hex.ts`: `classTone`'s override, `isAsking` (a QA cell still asks) and `CellOutline` gain `qa`.
- [ ] `HexCell` gets `data-word` (the cell word) and `data-look` (its look) on its root, so an e2e spec can read a cell (today a cell carries no state attribute; `data-state` is the reactor's).
- [ ] `QaCard` and `QaTest` take the `qa` tone (frame, current row, dot, id); no `state-question` left in them.
- [ ] `QaTest` rows on one grid: the status ring, the `QA1` id and the title share one baseline; the steps, the EXPECTED box and the Pass/Fail buttons start at the title's left edge, at 1440 and at 390 px. A layout test measures the left edges (`getBoundingClientRect`), not classes.
- [ ] Gates: touched vitest files; `npm --prefix ui run check`; `npm --prefix ui run e2e -- e2e/phone.spec.ts`.

### Task 3: Fact rows and folded rows line up (items 3, 7)

**Files:** `ui/src/components/ui/FactList.tsx`, `ListRow.tsx`, their tests.

- [ ] `FactList` looks `rows` and `boxed`: a term sits on the first line of its value (shared baseline). Layout test: the term's and the value's first line boxes share a baseline within 1 px, with a one-line and a three-line value. `wrap` and `panel` are unchanged.
- [ ] `ListRow`'s toggle: a one-line head is centred in its 44 px row while its parts keep one shared baseline. Layout test: the space above and below the text differ by at most 1 px.
- [ ] Gates: touched vitest files; `npm --prefix ui run check`; `e2e/phone.spec.ts` and `e2e/settings.spec.ts` (their sweeps show every caller).

### Task 4: The shell's half of notifications (items 4, 10)

**Files:** `shell/src/engine/relay.rs`, `shell/src/notify.rs`, `shell/src/notify/plugin.rs`, `shell/src/notify/macos.rs`, `shell/src/commands.rs`, `shell/src/lib.rs`, a new `shell/src/prefs.rs`, `ui/src/transport/shell.ts` (the `ShellApi` only), their tests. Not `transport.ts`, `tauri.ts`, `web.ts` or `fixture.ts`.

**Interfaces (Produces, for Task 8):**
- `ShellApi.notifications(): Promise<boolean>` and `ShellApi.setNotifications(on: boolean): Promise<void>` (commands `notifications_get`, `notifications_set`).
- `ShellApi.onNotificationClick(listener: (question: string) => void): () => void` (a remote tab has no `ShellApi`, so no click).

- [ ] The relay forwards the `notify` frame's `question` with its title; `notify::forward`/`start` carry both.
- [ ] macOS: the id rides `userInfo`; `did_receive` reads it. Linux and Windows: the plugin's `on_action` handler is registered once at start, so each notification gets a numeric id and the shell keeps a bounded map from it to the Question's id; the handler looks up the id the action names (`performed.notification()`), and a click that names none shows the window only. A click shows the window (as today) and then delivers the Question's id to the HUD.
- [ ] Delivery: a new command `notification_clicks_subscribe(channel: Channel<String>)`. The shell keeps the last click not yet delivered and sends it at the subscribe (a click can come before the webview subscribes). Never the `Channel<RelayFrame>` of `engine_subscribe` (a generated type), never a Tauri event (the capability file grants none, on purpose).
- [ ] `prefs.rs`: a small JSON file under `app_data_dir()` (`prefs.json`, `{"notifications": true}`), read at start, written atomically (temp file, rename); a missing or unreadable file means on. `should_notify(visible, focused, enabled)`.
- [ ] Red tests: the relay keeps the id; `should_notify` with the toggle off; the prefs file round trip, a missing file, a corrupt file; the two commands; a click with an id reaches the HUD's listener once.
- [ ] Gates: fmt, clippy `-p jarvis-shell`, `--lib notify --lib relay --lib prefs --lib commands`, `ui` tests of `transport/`.

**Ruling I-2:** the notifications choice is the shell's (`prefs.json`), not the engine's settings: the shell decides to notify while the window is hidden, and an engine setting would cost a protocol and a schema change. A remote tab has no shell and no bell. Cost if wrong: the choice does not follow the user to another machine.
**Ruling I-3:** only a new Question notifies, so item 4's "anything else tied to an Item" has nothing to open today. On Linux a click is reported only where the notification server reports it (the plugin's own words); under WSLg it may never arrive. The window still shows nothing more than today there. Proof on Linux is the unit tests; the real click is the user's check on the Mac and under WSLg. Cost if wrong: item 4 works on macOS only.

### Task 5: Attached images as thumbnails, with a viewer (item 5)

**Files:** `ui/src/components/Attach.tsx`, `Attachments.tsx`, `ui/src/components/ui/FileChip.tsx`, a new primitive `ui/src/components/ui/ImageViewer.tsx` (over `Dialog`), `ui/src/hooks/useAttach.ts`, `ui/src/model/attachments.ts`, `ui/src/components/ui/README.md`, tests.

- [ ] A picked image that waits to be sent shows a thumbnail (an object URL of the local `File`, revoked when the file is removed or sent); other files keep the chip. The remove control and the name stay reachable by touch.
- [ ] A click on any image thumbnail (picked or sent) opens the viewer: the image at its natural size, fitted to the window, the name as the dialog's title, a Save action (today's download), closed by Escape, by its close control and by the phone's Back. Focus returns to the thumbnail.
- [ ] Which files open in the viewer is one model rule (`attachments.ts`): raster types only. An SVG keeps today's `<img>` thumbnail (an `<img>` runs no script) and gets no viewer; a picked SVG gets the same thumbnail.
- [ ] Red tests: Review Focus 4's cases; the object URL is revoked; the viewer inside the add dialog (a nested dialog: Escape closes only the viewer).
- [ ] Gates: touched vitest files; `npm --prefix ui run check`; `e2e/phone.spec.ts`.

### Task 6: A starting Worker has its own look (item 15)

**Files:** `ui/src/model/cell.ts` (`cellLook`), `hex.ts`, `prMove.ts` (`WORKER_NEXT`), a new `ui/src/model/starting.ts`, `ui/src/components/Hive.tsx`, `ui/src/components/ui/HexCell.tsx`, the Item's card where it shows the Worker's line, `ui/src/index.css` (the pulse and the reduced-motion block), `fixtures/` (one state with a starting Worker, in a subfolder if it is not a whole state), `docs/hud-contract.md`, tests. No engine file.

- [ ] One model rule, `isStarting(worker)`: the Worker is `working` and has no `host`. The engine writes a new Worker with no host at its start decision (a dispatch, a restart, an escalation, a branch start, an Agent's start) and sets the host when the start lands (`run_rules::land_start`); a resume, a relay and an adopted row keep their host. Verify these facts in the engine first and say so in the report; if one start path sets the host early or one resume clears it, stop and report.
- [ ] Red tests (`starting.test.ts`, `cell.test.ts`, `hud.test.ts`): a `working` Worker with no host is starting; with a host it is not; a `blocked`, `failed` or `done` Worker with no host is not (Review Focus 1: a start that failed is `blocked` "worker could not start", never starting).
- [ ] The look: the cell keeps the working word and tone; `data-look="starting"`; the ring and the Item's card pulse slowly in the working colour (opacity only); the next line reads "starting a worker" in place of "a worker is on it". With reduced motion: no pulse, the text only.
- [ ] Gates: touched vitest files; `npm --prefix ui run check`; `npm --prefix ui run e2e -- e2e/phone.spec.ts`.

**Ruling I-4:** a starting Worker is derived in the HUD's model from `working` with no `host`, which the snapshot already holds. Rejected: a `starting` field on the Worker (protocol 5, a Reload for every remote tab, a boot mode in the fake `claude`, and, since the agents poll runs every 15 s, a HUD that says "starting" up to 15 s after the Worker is busy); a new `WorkerState` (about 37 engine places compare with `Working`). Cost if wrong: the look ends when the start lands (its row is listed), 1 to 2 s before the Worker's first busy turn, not at it.
**Ruling I-5:** withdrawn with the field (no protocol bump).

### Task 7: Motion the acceptance can see (item 6)

**Files:** `shell/src/tray.rs` (the debug `simulate` module), a fixture of the sequence under `fixtures/` (a subfolder, never the top level), `e2e-app/specs/` one new spec, tests.

- [ ] A debug-only tray item "Play a sequence" beside "Simulate a question": about 20 s of `dev.apply` patches, one step every 2 to 3 s: a Worker starts (no host, so it looks starting; then its host lands), an Item goes from working to in review, a QA plan arrives (the QA tone), a Question arrives, an Item merges. `dev.apply` patches the real store, so the item is refused while a Run is live (a line in the log, nothing applied); else it first seeds the fixture state, as "Simulate a question" reads the last snapshot.
- [ ] The steps are data (the fixture), played by one function that an e2e seam can call without the tray (WebDriver cannot click a tray): a debug-only command or a `JARVIS_ENGINE_ARGS`-style switch, left out of release builds like the other seams.
- [ ] Tests: each step's patch applies to the fixture state (a unit test walks the whole sequence); the e2e spec plays it and sees one cell's `data-word` and `data-look` change in order (Task 2's attributes).
- [ ] Gates: fmt, clippy `-p jarvis-shell`, `--lib tray`, the new e2e spec.

### Task 8: The header's icons, tooltips, and sound on by default (items 8, 9, 10, 11, and the HUD half of 4)

**Files:** `ui/src/components/Header.tsx`, `ui/src/components/ui/IconButton.tsx`, `ui/src/components/ui/bareIconControl.ts` (the paperclip and a chip's remove control are built on it, not on `IconButton`), a new primitive `ui/src/components/ui/Tooltip.tsx`, `ui/src/audio/player.ts`, `ui/src/components/App.tsx` (the header's grid areas, the click listener), a new `ui/src/hooks/useNotifications.ts`, a new `ui/src/model/notificationClick.ts` (the pick of what a click opens), `ui/src/components/ui/README.md`, `FilePicker.tsx`, `FileChip.tsx`, `Dialog.tsx` (their icon buttons take the tooltip), tests.

- [ ] Sound: a missing stored value means on; a stored `false` stays off. The worded Engage control is deleted; turning sound on still plays its "engaged" line, as today. `player.ts` gains `state(): "off" | "waiting" | "on"` and tells its listeners when its unlock resolves (today it shows only `isEngaged()`); the App's gesture wait reads it. Every test that builds a default player now starts engaged: `player.test.ts`, `Header.test.tsx`, `App.audio.test.tsx`, and the `getByTestId("engage")` uses in `AddDialog.test.tsx` and `SettingsDialog.test.tsx`.
- [ ] The sound toggle is an `IconButton` beside Settings: a speaker when sound plays, a muted speaker when off, `aria-pressed`, `aria-label` and tooltip that say the state ("Sound on: press to mute"). In a browser tab before the first gesture, where the browser still blocks audio, it shows a third state, "Sound on: press anywhere to start", never the playing icon (Review Focus 3).
- [ ] The bell: an `IconButton` beside it, from `ShellApi.notifications()`; a struck-through bell when off. Hidden in a remote tab (no shell).
- [ ] `Tooltip`: shown on hover and on keyboard focus, hidden on Escape and on blur, tied to its button by `aria-describedby`; never the only home of a fact (the `aria-label` says the same). `IconButton` requires its text, so no icon button ships without one. Positioned with CSS only (no new dependency), kept inside the window at both edges. Under 1200 px with touch it does not open on a tap.
- [ ] A notification click (`ShellApi.onNotificationClick`): one model rule picks the Question's Item; the App selects it (`selectAndShow`) and scrolls the Question's card into view. A Question that is gone does nothing (Review Focus 2). An open dialog stays open with its input (Review Focus 6).
- [ ] Red tests for each; `Header.test.tsx`, `App.audio.test.tsx`, `player.test.ts` updated with reason.
- [ ] Gates: touched vitest files; `npm --prefix ui run check`; `e2e/phone.spec.ts`.

**Ruling I-6:** the tooltip is CSS-positioned, with no positioning library. Cost if wrong: a tooltip near a corner sits less neatly; the primitive can take a library later without changing its callers.

### Task 9: Scroll areas reach the window edge (item 12)

**Files:** `ui/src/components/App.tsx` (the root grid), `ui/src/components/Hive.tsx`, `ui/src/index.css`, `ui/e2e/resize.spec.ts`, tests.

- [ ] The hive column and the right column scroll to the window's edges; each carries the page's padding inside itself, so content scrolls under the edge and an edge cell's hover or selection glow is not cut. The header keeps its padding. The hive's width fit reads the column's content-box width (today `column.clientWidth`, which includes padding): the padding is subtracted before the fit's division. The two scrollers are the hive's (`Hive.tsx`) and the right column's (`App.tsx`, `data-part=question`); the panel slot above the Questions stays where it is and does not scroll with them.
- [ ] At 390 px the page scroll gets the same treatment: no black band at the sides, glows whole.
- [ ] Tests: `resize.spec.ts` (column width, hive width, no sideways scroll) updated; a Playwright check that the scroller's box touches the window's bottom edge and that an edge cell's glow box lies inside the scroller's padding box.
- [ ] Gates: `npm --prefix ui run check`; `npm --prefix ui run e2e -- e2e/resize.spec.ts e2e/phone.spec.ts`.

### Task 10: The whole in the real app, and the docs

**Files:** `e2e-app/specs/` (the specs that pin the QA word, the Engage control or the priority order), `docs/hud-contract.md`, `.claude/skills/jarvis-app/SKILL.md`, `ui/src/components/ui/README.md`, `docs/plans/2026-11-11-native-app-improvements-acceptance.md` (new).

- [ ] On a rebuilt debug shell, run the `e2e-app` specs that pin a word or control the tasks changed (grep for the QA Item's word, the Engage control, the priority order); CI runs the rest. Fix each, with the reason in the commit.
- [ ] A WebKitGTK check of the tooltip (hover and keyboard focus; whole inside a scroll area, Review Focus 7) and of the viewer's Escape in one spec, by real pointer and key actions.
- [ ] The acceptance record: one row per item of #20 with how it was proven (test, sweep PNG, real app) and what is left for the user's look.

### Task 11: Sizes onto Tailwind's scale (item 13), alone and last

**Files:** every `ui/src` file with an arbitrary `text-[…]`, `tracking-[…]`, `leading-[…]` or spacing utility (56 + 32 + 14 + 6 places; the audit's table), `ui/src/index.css` (the body size).

- [ ] Step 1, no code: write the mapping table (each off-scale value, its count, the two nearest Tailwind steps) into the acceptance record. 13 px and 15 px sit exactly between two steps and the body is 15 px, so "nearest" does not decide: render both directions of the mapping as sweep PNGs at 1440 and 390 px.
- [ ] Step 2: the controller shows the user the two renders and the table and asks once (AskUserQuestion). Nothing lands before the answer.
- [ ] Step 3: apply the chosen mapping to text sizes, tracking, leading and spacing only. Sizes that are geometry (`h-[590px]`, `grid-cols-[…]`, the hive's fit) stay. No custom scale is added.
- [ ] Step 4: a class check in `ui/scripts/` that fails on a new arbitrary text, tracking, leading or spacing utility, with an allow-list for the geometry that stays.
- [ ] Gates: `npm --prefix ui run check`; the whole `npm --prefix ui run e2e`; every sweep PNG judged by a Fable agent before the fix round.

## Done when

Every box of #20 is built and tested; CI is green; the Fable judge passed the sweeps at both sizes; and the user looked at the real app (the Mac for item 4's click and item 6's sequence, the desktop and the phone for the rest). The PR merges only after that look.

## Rulings

I-1 to I-6 above (I-5 withdrawn). The plan review of 2026-11-11 (Fable) changed Tasks 2, 4, 5, 6, 7, 8, 9 and 10; its largest change is I-4. Later rulings are appended here as `I-<n>`, each with its cost if wrong.
- **I-7** (Task 1's implementer, accepted): `fixtures/port-cases/board-rows.json`, the other golden of the deleted script, changes with the rule too, as `order.json` does (I-1). Two Items with no priority are equal on priority; the estimate, then the number, decide as before. A blank or whitespace-only priority text is no priority (`board::priority_of`, where the row's priority is read), so it sorts last with the Items that have none. Cost if wrong: none seen.
- **I-8** (found by Task 6's implementer; Task 6a): a Stop during a Worker's start left a `working` Worker with no id on its Item, which a new Run kept and nothing started or followed (it showed "a worker is on it" until a `retry` or skip). The engine is fixed in its own task; the starting look (I-4) made the hole visible. Cost if wrong: none; without the fix the cell would pulse "starting a worker" for ever.
- **I-9** (first reviews and Task 6, accepted): a QA step's number hangs in the id column and its text shares the title's edge; a picked image's thumbnail is 44 px in its chip, a sent one 72 px; an Item with a PR whose Worker is starting pulses its cell only, and its next move keeps "Jarvis works on the PR". Cost if wrong: each is one class or one line of text.
- **I-10** (Task 6a's review): the guard for a Stop during a start is built in this phase, not only filed: the next Run adopts the row of a start a Stop took back, whatever its turn. Why: without it any later Run started a second Worker in the same worktree and the first one's Question was never asked. What stays open is in issue #39. Cost if wrong: an adopted row counts as a start of the new Run.
- **I-11** (Task 8's review, accepted): Escape hides a tooltip and still goes on to the page, so one press closes a dialog; a tip opens on focus only after a key press. Cost if wrong: one `preventDefault`.
- **I-12** (the user, 2026-11-11): item 13's mapping is Down: 13 px to 12, 15 px and the body to 14, 17 to 16, 22 to 20, ties in tracking and spacing to the smaller step. The renders of both mappings were shown first; Up failed 2 UI e2e tests and wrapped three lines.
- **I-13** (Task 10, found, not fixed): on the Linux desktop here WebKitGTK cannot decode the recorded voice clips (MP4/AAC, no GStreamer AAC decoder) and has no speech synthesis, so the app plays its chime and says no line. It predates this phase; sound on by default only makes it show. Cost if wrong: none; it needs the user's check of the desktop's GStreamer plugins, or clips in another codec.
- **I-14** (final review): the debug sequence refuses a data folder that holds a Run with an id, stopped too. Why: the debug and release builds share one data folder, and the seed replaced the whole stored state, so a real Run's Items, ratings and Worker ids were lost. Cost if wrong: on a machine that ran Jarvis, the sequence needs another data folder to play.
