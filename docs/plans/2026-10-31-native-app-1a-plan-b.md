# Jarvis app 1a, Plan B: the HUD at parity, and workflow profiles — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The React HUD matches the old page for every fixture state and interaction scene (DOM, pixels, and every old test ported or dropped with a reason), built from one shared library of UI primitives; and a workflow profile imported in the settings dialog is validated by the engine, stored, listed after a restart, used by the start screen, and removable.

**Architecture:**
- A parity harness comes first. The old page (`test/fixtures/seed.html`) loads `fixtures/<name>.json` with `?fixture=` and hides the removed features with `?app=1`. One Playwright spec, whose side (`old` or `app`) is a parameter, writes the old side's normalised DOM and screenshots as baselines in the same run, then compares the React side with them. Each component task adds its region and its scenes to the checked set, so it ends green on its own.
- Every control, pane, dialog, chip and row comes from `ui/src/components/ui/`. A lint rule and a class check keep raw `<button>`/`<dialog>`/`<input>` and repeated class strings out of the other components.
- Profiles: the engine owns the rules (`engine/src/domain/profile.rs`, ported from `profileErrors` and `matchConflicts` in `src/workflows.js`) and embeds `profiles/default.json`. Two new frames, `profile.put` and `profile.remove`, commit like any write. The UI reads a `.json` file through an `<input type=file>`, and the snapshot's `profiles` feed the Profiles section and the start screen.

**Tech Stack:** As Plan A (Rust 1.99.1, Tauri 2.12, React 19, TS strict, Vite 8, Tailwind v4, Vitest 5 node + browser, Playwright 1.64.1, WebdriverIO for `e2e-app`). New: the `regex` crate in `engine/` (profile rules). No new npm package: the primitives' variants use a local `recipe()` (Task 2).

**Decided by the user (2026-10-31):** the Settings button shows on the start screen (profiles before a first run); "Import profile…" uses `<input type=file>`, not the dialog plugin; the Settings mode switch moves to phase 4.

**Spec:** `docs/design/2026-10-30-native-app-1a-design.md`: §3 React port (Layout, Styling, What the app removes, Parity, Order of work, Tooling, Workflow profiles in the app), §5 done-when items 2 and 5. "§3" and the like point into it. Plan A (`docs/plans/2026-10-30-native-app-1a-plan-a.md`) and its ledger (`.superpowers/sdd/2026-10-30-native-app-1a-plan-a/progress.md`) describe what exists. Where this plan names an existing function or type, the code is the authority, not Plan A's text.

## Global Constraints

- **Plan A's Global Constraints still hold**: the Rust gates, the pinned dependencies (`--save-exact`, `Cargo.lock`), protocol version `1`, the engine exit codes, stdout carries frames only, `engine/src/domain/` stays pure, and `$HOME/.cargo/bin/cargo` in WSL scripts.
- **Versions:** Rust pinned 1.99.1 (`rust-toolchain.toml`), `rust-version = "1.99"`, Node 24 LTS, exact npm versions. Before using a crate or npm API the repo does not use yet, look it up with context7.
- **Branch and commits:** work on `feat/native-app`. Commit with `git -c user.name=<author> -c user.email=<author's address> commit …`, each implementer's own `Co-Authored-By: <model its harness states> <noreply@anthropic.com>` (Ruling 7), and the session's `Claude-Session` trailer.
- **Untouched folders:** `src/`, `scripts/` and `skill/` stay byte-identical, because live runs use them until phase 3. In `test/`, only `test/fixtures/seed.html` changes (Task 1). Root `npm test` passes after every task.
- **No organisation names anywhere** (code, ids, fixtures, docs, commit messages). Example data uses `acme`, `globex`, `acme-demo` and `reviewer-a`. Profiles in tests come from `scripts/fixtures/profiles/`, never from `profiles/*.json` other than `default.json`, and never from `src/profiles.json`.
- **App:** identifier `dev.jarvis.hud`; macOS is the primary platform; the `windows` CI job stays green on every push.
- **Release builds carry no debug seam:** `npm --prefix ui run check:dist` passes, and its `MARKERS` gain every new dev-only name.
- **Skills.** Subagents inherit no skills, so every task has a **Skills:** line naming what its implementer loads before the first edit. The sets are:
  - UI component work (`ui/src/components/**`): `jarvis-app`, `vercel-composition-patterns` (vendored in `.claude/skills/`), `tailwind-css` and `vercel-react-best-practices`;
  - UI tests: add `vitest`;
  - e2e work: `playwright-cli`;
  - `ui/src/model/` and `ui/src/store/`: add both DDD skills;
  - engine work: `rust-best-practices` (and both DDD skills for `engine/src/domain/` and `engine/src/protocol/`);
  - shell work: `tauri-v2`.
  
  `jarvis-app` comes first in every task and wins where the others differ.
- **Primitives only:** `.claude/rules/ui-components.md` (it fires on `ui/src/**/*.tsx`) is the house rule for the library in `ui/src/components/ui/`. From the task that creates each primitive on:
  - every button, dialog, field, chip, switch, stepper, badge, pane, card, row, banner and popover in `ui/src/components/` comes from the library;
  - a component task that needs a new primitive adds it to the library first (typed props, a test, a README line), never inline;
  - each component task names the primitives it uses under **Consumes**;
  - variants are closed sets, one recipe per primitive; callers pass no class strings and no style booleans, and `style` carries custom properties only (`--x`), enforced by the Task 2 guard.
- **Class strings stay static** (Tailwind's scanner): a state maps to a complete string; no concatenation of class fragments; custom properties go through React's `style` prop.
- **UI gates:** `npm --prefix ui run check`: `tsc --noEmit`, `eslint .`, `node scripts/check-classes.mjs` and `node --test scripts/guard.test.mjs` (Task 2), `node --test parity/check-names.test.mjs` and `node parity/check-names.mjs` (Task 1), `vitest run`. Also `npm --prefix ui run e2e` and `npm --prefix ui run parity` (Task 1). The parity run must be green for every region and scene listed as checked.
- **Parity rule:** a React difference from the old page is fixed in the React code, never in the normaliser. The only exceptions are the nodes listed in `ui/parity/app-only.ts` and the old-side attributes in `ui/parity/old-only.ts` (Ruling 14a), each with its reason. Temporarily, a region/viewport pair may be compared by DOM only, through the closed list `DOM_ONLY` in `ui/parity/regions.ts`: each entry names its reason and the task that removes it, the harness test pins the exact list, and adding an entry needs a controller ruling (today: the narrow hive and the narrow Stop/New run cell, both until Task 8).
- **Error codes:** no new `ErrorCode`. Profile frames use `invalid` and `not_found` (§3).

## Review Focus

1. **An unusable profile file.** An empty file, a file that is not JSON, a JSON array, or a file of 256 KiB + 1 byte: the dialog says why, in words, and sends nothing (an array reaches the engine and comes back as `not an object`). A UTF-8 BOM is not refused: it is stripped before parsing. Pinned in Task 17.
2. **A file name that makes a bad or colliding profile name.** `ACME.JSON` becomes `acme` and asks before replacing the existing `acme`. `my profile.json` and `acme.profile.json` are refused with the name rule. `default.json` is refused as built in. Pinned in Tasks 15 and 17.
3. **Re-importing a profile.** A put that replaces `acme` with itself never conflicts with its own old patterns, and a real overlap names both profiles. Pinned in Task 15 (`fixtures/profile-cases.json`).
4. **A draft through an engine restart.** A typed answer, a request text or a message draft survives a `restart()` of the engine (`rev` back to 1) and a snapshot that reorders the cards. Pinned in Tasks 8, 9 and 11.
5. **Resizing the window across 1200 px.** The layout switches, the hive re-fits its columns, the selection is kept, and 390 px has no horizontal scroll. Pinned in Task 4.

## Carried from Plan A

| Ledger item | Resolved in |
| --- | --- |
| `ui/e2e/links.spec.ts` is `test.fixme` (no state showed a link) | Task 7 removes the `fixme` |
| `?fixture=start` shows BOOTING and an empty hive, not the start screen | Task 12 |
| Ruling 56: `clock.now()` lags while nobody subscribes, so the chase-hours check can be stale | Task 5 (Chase reads the clock through a subscription); Task 3 drops the dead `now` parameters of `isOffline` and `isRunOver`; the hive's chase-hours rank in `toViewModel` still reads the memo's `clock.now()` (Ruling 3a) |
| Ruling 38: cards show their Item's tldr and links (questions carry none) | Task 8 |
| Ruling 39: a stopped run is never offline; offline comes from the engine status | Task 4 ports the five offline page tests against the engine status |
| Ruling 44: one batched announcement instead of two calls | Task 13 (the old test is dropped with `replaced:` and the ruling) |
| Task 7 carry: `asset_get` returns bytes with no content type | Task 10 takes `contentType` from the doc's `Attachment.contentType` |
| Task 7 minor: an unknown `?fixture=` gives a blank page | Task 1 (`main.tsx` shows the error text) |
| Task 14 minors: `byTime` defined twice; dead `now` parameters on `isOffline` and `isRunOver` (`toViewModel` keeps `now`: the countdown, the agent windows and the hive's chase-hours rank read it; Task 3 as built) | Task 3 |
| Task 16 minors: Tailwind `ring-*` utilities share names with the scoped ring classes; `onHiveRender` test-only prop; `classes.ts` | Task 2 (the primitives replace `classes.ts`; the profiler moves into the test wrapper; the ring classes are renamed) |
| Task 16 minors: `key={option}`; Engage label (it keeps `aria-pressed`, as the old markup has it); middle-click not through the opener; stale Restart error under later states | Task 8; Task 5; Task 2 (`Badge`); Task 4 |
| Task 16 minors: `ui/public/clips` duplicates `src/clips`; a throwing pump consumer drops the batch | Task 13 |
| Final-wave parked: the reserved-name rule is narrower than Windows', "tighten before Plan B creates ids" | Task 10: the UI's asset ids are 32 lowercase hex characters, so they can never be a device name; a test pins the format |
| Task 2 note: mixed time bases (2026-10-28 sample times) | Nothing to do: both pages read the same fixture under the same pinned clock |
| Task 17 manual: a link opens in the default browser; the release CSP | Task 18 |
| T3 minor: the acceptance's automated lines are Linux/Chromium only | Task 18 says so in the acceptance file |
| Task 10: an attachment link (`download` on a `blob:` URL) saves the file in the app's webview (Ruling 10b) | Task 18 |
| Task 10: a file dropped outside a field (on the hive, a card) does not navigate the HUD away (Ruling 10c) | Task 18 |

**Not in Plan B:**
- The Windows lines of done-when 3 and 4, WebView2 playback without a gesture, and the Settings mode switch (§4 "The mode can change later in Settings": Plan A built only the first-launch Setup view) go to phase 4, with the user's Windows decision.
- Log rotation at 1 MB (not checked in Plan A's acceptance) goes to phase 4's installed-build checks.
- These go to phase 1b: Task 12's `settings_set` relaunching on every save; the `/mnt/` PATH filter for `find_claude`; the shell and engine deferred minors (one shared line reader, retire windows, `req_of` duplicate); GitHub rate limits; the host layer (3b for remote hosts).
- The first manual dispatch of `cleanup.yml` on `main` is an operations check that belongs to no phase.

---

### Task 1: The parity harness

**Skills:** `jarvis-app`, `playwright-cli`, `vitest`, `vite`.

**Files:**
- Modify: `test/fixtures/seed.html`, `ui/src/transport/fixture.ts` (imports `mergePatch` from `merge.ts`), `ui/parity/dropped.json` (the two rewordings, and a `line` on every entry), `ui/src/main.tsx` (show a startup error as text), `ui/package.json` (scripts), `ui/tsconfig.json` (include `parity`), `.github/workflows/app.yml` (ubuntu: a Parity step after "UI e2e"; a `workflow_dispatch` boolean input `parity_artifacts`, `false` by default, that uploads `target/parity` with `retention-days: 1` for that one run, under the artifact names the weekly clean-up already prunes)
- Create: `ui/src/transport/merge.ts` (`mergePatch`, moved out of `fixture.ts`: it has no JSON imports, so Node can import it); `ui/parity/{playwright.config.ts,serve.mjs,dom.ts,regions.ts,scenes.ts,app-only.ts,parity.spec.ts,harness.spec.ts,run.mjs,check-names.mjs,check-names.test.mjs,pending.json}`

**Interfaces:**
- Consumes: `fixtures/*.json`, `fixtures/merge-cases.json`, `ui/e2e/support.ts` (`FIXTURES`, `VIEWPORTS`, `readFixture`), `window.__jarvisDev` (`ui/src/dev.ts`).
- Produces:
  - **The old page** `test/fixtures/seed.html`:
    - `?fixture=<name>` seeds the fake db with `{"hud/state": fixture.hud, "inbox/<id>": <doc without id>}`, and answers the page's `fetch` of `…/profiles.json` with `fixture.profiles`, so `src/profiles.json` is never read;
    - `?app=1` adds a `<style>` with `[data-part="start-command"], [data-part="wake-anchor"], .delay { display: none !important }`;
    - with `?fixture=`, it links the six `@fontsource` CSS files that `ui/src/main.tsx` imports (from `../../ui/node_modules/@fontsource/…`) instead of the Google Fonts links;
    - `window.__jarvisDev = { setState(state) }`: it `set`s the whole `hud/state` doc of the fake db (`createFakeDb`), which the page then receives as a snapshot. No merge lives in `seed.html`.
  - `ui/parity/serve.mjs --port <n>`: a GET-only static server rooted at the repository.
  - `ui/parity/dom.ts`: `normalizedTree(root: Element): DomNode`, with `type DomNode = { tag: string; attrs: Record<string, string>; text: string; children: DomNode[] }`, evaluated in the page. The rules:
    - only rendered elements are kept: an element whose `checkVisibility()` is false (`hidden`, `display: none`, a closed `<dialog>`) is dropped with its subtree; except a `display: contents` element (its `checkVisibility()` is false, yet its children render: the old page's narrow `.hive-col`/`.core-col`), which is kept, and whose screenshot is the page clipped to its children's boxes (Task 1, as built in 4d3ecbb; dropping it made both sides compare equal while empty);
    - `script`, `style` and comments are dropped;
    - `attrs` keeps `data-*`, `aria-*` and `role`. `aria-labelledby`, `aria-describedby` and `aria-controls` become the normalised text of the elements they name, since ids differ;
    - `text` is the element's own text nodes, whitespace collapsed and trimmed;
    - classes, `style` and `id` are left out (§3 Parity 3).
  - `ui/parity/regions.ts`: `REGIONS: Record<RegionName, string>`, with `header: "[data-hud] > header"`, `banners: "[data-testid=banner]"`, `hive: "[data-part=hive-col]"`, `reactor: "[data-testid=reactor]"`, `counts: "[data-part=counts]"`, `gates: "[data-part=gates]"`, `tldr: "[data-part=tldr]"`, `question: "[data-part=question]"`, `start: "[data-part=start]"`, `dialog: "dialog[open]"`, `page: "[data-hud]"`. Also `CHECKED: RegionName[]`, which starts `[]`; tasks append to it, and Task 14 sets it to `["page"]`.
  - `ui/parity/scenes.ts`:
    - `type Side = { name: "old" | "app"; page: Page; open(fixture: FixtureName): Promise<Fixture>; apply(patch: unknown): Promise<void> }`. On the app side `apply` calls `window.__jarvisDev.apply`. On the old side it keeps the state in Node, merges with `mergePatch` (from `ui/src/transport/merge.ts`, the same rules as the engine) and calls `window.__jarvisDev.setState`;
    - `type Scene = { name: string; fixture: FixtureName; act?: (side: Side) => Promise<void>; checked: boolean }`;
    - `SCENES` holds one scene per fixture (`checked: true`, except `start`, which stays `checked: false` until Task 12: the old page hides `[data-part=main]` there, and the React start screen does not exist yet) and the interaction scenes of §2 Fixtures (`checked: false` until their task): `add-dialog`, `attach-dialog`, `settings-dialog`, `request-panel`, `item-panel`, `history`, `chase-note`, `motion-enter`, `motion-flip` (the old chase-history screenshot is the `working` fixture scene, Ruling 7f). They are driven only through `data-*` selectors and `side.apply`.
  - `ui/parity/app-only.ts`: `APP_ONLY: readonly { selector: string; reason: string }[]`, starting with `[data-testid="engine-status"]` ("the engine banner is new in the app (§3 New)"). On the app side, `parity.spec.ts` adds a `display: none !important` style for these before each capture, so both the DOM and the pixels leave them out.
  - `ui/parity/parity.spec.ts` runs for every checked scene × `VIEWPORTS` × `colorScheme` (`light`, `dark`) × each `CHECKED` region:
    - `expect(JSON.stringify(normalizedTree(region), null, 1)).toMatchSnapshot("<scene>-<viewport>-<scheme>-<region>.dom.json")`;
    - `expect(region).toHaveScreenshot("<…>.png")`.
    
    A region with no rendered element on the captured side records the DOM snapshot `null` and takes no screenshot; the compared side must then also have none (absent matches absent). Side and baseline come from `PARITY_SIDE` and `PARITY_BASELINE`. The clock is pinned with `page.clock.setFixedTime(fixture.now)`, the timezone is UTC, reduced motion is on, and the spec awaits `document.fonts.ready` on both sides.
  - `ui/parity/playwright.config.ts`:
    - two webServers, Vite dev (as `ui/playwright.config.ts`) and `serve.mjs`;
    - `snapshotPathTemplate: "../../target/parity/" + PARITY_BASELINE + "/{arg}{ext}"`;
    - `expect.toHaveScreenshot: { maxDiffPixelRatio: 0.001, animations: "disabled", caret: "hide", scale: "css" }`;
    - the `list` reporter, so each failing screenshot's ratio of differing pixels is in the log.
  - `ui/parity/run.mjs [--baseline old|app] [--compare app|old] [--regions checked|all] [--dom-only] [--baseline-only | --compare-only] [-- <playwright args>]`. `--dom-only` skips the screenshots. It runs the baseline side with `--update-snapshots=all` into `target/parity/<baseline>/`, then the compared side against it; the two flags run one half. Each half passes `--pass-with-no-tests`, so an empty `CHECKED` passes. `npm --prefix ui run parity` is `node parity/run.mjs --baseline old --compare app`.
  - `ui/parity/check-names.mjs`:
    - The old names are the `test("…")` titles of `src/hud.test.js`, `src/page.test.js`, `src/scope.test.js`, `src/attachments.test.js`, `src/audio.test.js` and `scripts/workflow-resolve.test.js` (509 names).
    - The ported names are the string-literal titles of `test(…)` and `it(…)` in `ui/src/**/*.test.{ts,tsx}`. A title ports the longest old name it contains (two old names are substrings of others).
    - An old test is keyed by `{file, line, title}`, since one old title appears twice; `dropped.json` and `pending.json` entries carry `{test, file, line}`.
    - The script fails when an old name is in none of ported, `dropped.json` and `pending.json`, or in more than one. It also fails on an entry of `dropped.json` or `pending.json` that names no old test, and on a drop whose `reason` does not start with `removed feature: `, `replaced: ` or `out of scope: `.
    - It prints `check-names: <n> ported, <n> dropped, <n> pending`.
  - `ui/parity/pending.json`: `[{test, file, line}]`, every old name not yet ported or dropped. Each later task removes the names it ports or drops; Task 14 deletes the file and the script's support for it.

- [ ] **Step 1: Write the failing tests:**
  - In `ui/parity/harness.spec.ts`, against `serve.mjs`:
    - `normalizedTree keeps tags, own text, data-*, ARIA and role, and drops class, style, id, script and unrendered nodes` (`page.setContent`);
    - `aria-labelledby compares as the text of the element it names`;
    - `the old page loads each fixture with ?app=1: no start command, no wake anchor, no .delay`;
    - `the old side's apply runs every merge case` (for each case, the state is set to `target` and `patch` is applied; the page's `hud/state` then deep-equals `expected`);
    - `the old page under ?fixture= loads the @fontsource faces and requests no fonts.googleapis.com URL`;
    - `the old start fixture shows the start screen with the fixture's profiles`: type `acme-corp/frontend#1` into `[data-part=start-line]`, then `[data-testid="wf-acme-corp/frontend"]` reads `acme-corp/frontend → acme`.
  - `ui/parity/check-names.test.mjs` (`node --test`):
    - `fails on a name in none of the lists`;
    - `fails on a name both ported and pending`;
    - `fails on a drop with an unknown reason prefix`;
    - `a title that contains the old name ports it`;
    - `a title that contains two old names ports the longest`;
    - `a duplicated old title is told apart by its line`.
- [ ] **Step 2:** `npx --prefix ui playwright test -c ui/parity/playwright.config.ts harness.spec.ts` and `node --test ui/parity/check-names.test.mjs` fail.
- [ ] **Step 3:** Implement the files above. Write `pending.json` with a one-off `node ui/parity/check-names.mjs --write-pending`, which lists every old name that is in neither ported nor `dropped.json`. Add the scripts `parity` and `parity:names` to `ui/package.json`, and add `node --test parity/check-names.test.mjs && node parity/check-names.mjs` to `check`. If `main.tsx`'s `startup()` rejects, the root shows the error message as text. In `dropped.json`, `src/hud.test.js`'s 19 entries are the 19 titles Plan A's model tests do not carry (checked 2026-10-31 by matching titles); two of them have a reason without an allowed prefix ("offline now comes from the engine status"): reword both to `replaced: offline now comes from the engine status`, so `check` passes.
- [ ] **Step 4:** The harness tests pass. `node ui/parity/run.mjs --baseline old --compare old --regions all` shows zero differences for every fixture scene. That proves the old page is deterministic under the pinned clock and fonts, so a later diff is the React side's. `npm --prefix ui run check` passes. With `CHECKED` empty, `npm --prefix ui run parity` passes.
- [ ] **Step 5:** Commit `test(app): parity harness: old page fixtures, DOM and pixel diff, name check`.

### Task 2: The shared UI primitives

**Skills:** `jarvis-app`, `vercel-composition-patterns`, `tailwind-css`, `vercel-react-best-practices`, `vitest`, `playwright-cli`.

**Files:**
- Create:
  - `ui/src/components/ui/recipe.ts` and `recipe.test.ts`;
  - `ui/src/components/ui/{Pressable,Button,IconButton,Label,Banner,Badge,Pane,TextField}.tsx`, each with a `.test.tsx` (plus `Wordmark.tsx`, the JARVIS wordmark, which `check-classes` found repeated in `App` and `SetupView`; as built in Task 2);
  - `ui/src/components/ui/README.md`;
  - `ui/scripts/check-classes.mjs`.
- Modify: `ui/eslint.config.js`; `ui/package.json` (`check`); `ui/src/index.css` (the tokens these primitives need from `src/hud.css` lines 1–420 and 1459–1480, and the ring rename); `ui/src/components/test-support.tsx` and the Hive render test (the `Profiler` moves there); and `ChoiceCard.tsx`, `EngineStatus.tsx`, `SetupView.tsx`, `Links.tsx`, `Hive.tsx`, `Reactor.tsx` and `App.tsx`, moved onto the primitives.
- Delete: `ui/src/components/classes.ts`; `Links.tsx`'s inner `Badge`; `App`'s `onHiveRender` prop (the Hive render test lives in `Reactor.test.tsx`: it mocks `./Hive` to wrap the real memoised Hive in a `Profiler`, because a `Profiler` around `<App>` fires on every countdown tick; as built in Task 2).

**Interfaces:**
- Consumes: the old page's shared classes these primitives replace: `.btn`, `.btn.solid`, `.stop`, `.label`, `.field`, `.badge*`, `.banner` and the `.tldr` panel. Also the hit areas that Plan A's components style themselves: hex cells and option rows.
- Produces:
  - **Scope of this task:** only the primitives Plan A's components use. `TextField` is among them, because `ChoiceCard`'s free answer and `SetupView`'s path fields are inputs, which the guard forbids outside the library. Every other primitive is created by its first consumer's task, which lists it under Files and Produces with its test:
    - `Chip`: Task 6;
    - `Popover`: Task 5;
    - `ListRow`: Task 7;
    - `Card`: Task 8;
    - `TextArea`: Task 9;
    - `Dialog` and `Stepper`: Task 9;
    - `FilePicker`: Task 10;
    - `Switch`: Task 12;
    - `ConfirmDialog`: Task 17.
  - **Rules for every primitive** (the house rule `.claude/rules/ui-components.md`):
    - its ref comes through React 19's `ref` prop (no `forwardRef`), and it reads compound context with `use()`;
    - it passes through `aria-*`, `data-*` and its element's native behaviour props;
    - it takes no `className`. It takes a `style` only where it places by custom properties, typed `CustomProperties` (`Record<\`--${string}\`, string>`, from `geometry.ts`);
    - a multipart primitive is a compound component, and a mode is an explicit variant component, not a boolean;
    - state props (`checked`, `expanded`, `entering`, `folding`, `uploading`, `selected`) are state, not style flags.
  - `recipe<V extends Record<string, Record<string, string>>>(spec: { base: string; variants: V; defaults: { [K in keyof V]: keyof V[K] } }): (props?: { [K in keyof V]?: keyof V[K] }) => string`. It returns `base` plus one complete static string per variant axis, so there is no concatenation of fragments and no merging. Every primitive defines its variants with one `recipe` (the controller's ruling: no `tailwind-variants`; this needs no package and no merge, because callers pass no classes).
  - `Pressable({ variant: "hex" | "option" | "scope-card", tone?: Tone, selected?: boolean, style?: CustomProperties })`: a `<button type="button">` with the focus ring, whose look comes from its closed variants (the hex cell's tone; the option row's recommended and chosen states, as classes only: the old `.opt` has no `aria-pressed`, and an option answers when pressed, it does not toggle; as built in Task 2). It has no `ring` variant: the old structure styles the ring from the cell wrapper (`.cell.ring-* .ring`, `.ring-* .hx`).
  - **The ring classes:** the ring stays scoped CSS on Hive's cell wrapper. The scoped `.ring-gold|perm|red|cyan` classes, whose names collide with Tailwind's `ring-<colour>` utilities (Tailwind emits `ring-*` and `outline-*` for every `@theme` colour), are renamed `.hud-ring-gold|perm|red|cyan` here: a name outside every utility namespace, and not a `data-*` attribute (the normaliser keeps `data-*`). `scope-card` is first used in Task 12. A new hit-area look is a new variant here.
  - `Button({ variant = "secondary" })`, with `variant: "primary" | "secondary" | "ghost" | "danger"` (`.btn.solid`, `.btn`, the row and history toggles, `.stop`). `aria-disabled="true"` styles as disabled but keeps focus and clicks, as the old Chase does.
  - `IconButton({ "aria-label": string (required), icon })`: a 44 px square.
  - `Label({ as = "span" })`: the `.label` caption.
  - `TextField({ label, error, ...input })` with `TextField.Adornment`: the label, the input and the error, linked through `useId` and `aria-describedby`. The adornment is the slot inside the field (the paperclip, Task 10). Task 9's `TextArea` gets `TextArea.Adornment` from the same internal slot.
  - `Badge({ link, open = openLink })`: a link badge (kind, number, note, arrow). Click and middle-click both go through `open`.
  - `Pane` with `Pane.Label`: a labelled panel section. It accepts `tabIndex={-1}` and `data-focus-home`.
  - `Banner({ tone: "red" | "gold" | "cyan", role = "status" })`: the `.banner`, and the frame of `EngineStatus`.
  - `README.md`: one line per primitive (its variants, the old class it replaces, the task that added it), and the recipe rule.
- **Guard** (it makes the last bullet of `.claude/rules/ui-components.md` true). `eslint.config.js` adds `no-restricted-syntax` for `src/**/*.tsx`, except `src/components/ui/**`, `**/*.test.tsx` and `src/components/test-support.tsx`:
  - `JSXOpeningElement[name.name=/^(button|dialog|input|textarea|select)$/]`, with the message "use the primitive from components/ui/";
  - `JSXAttribute[name.name="style"] ObjectExpression > Property[key.type="Identifier"]` and `… > Property[key.value=/^(?!--)/]`, with the message "style takes custom properties only". A typed `CustomProperties` value passes, and the primitives' prop types enforce the rest.
  
  `scripts/check-classes.mjs` collects every `className` string literal of three or more classes in `src/components/**` outside `ui/`, and fails when one appears in two files, naming both. It catches repeats across files only. A one-off class string inside one file is review work. It runs in `check`.

- [ ] **Step 1:** Before any change, record the React side's DOM as its own baseline: `node ui/parity/run.mjs --baseline app --regions all --dom-only --baseline-only` (the five checked fixture scenes, every region, both viewports and schemes; `start` stays unchecked until Task 12). Run `npm --prefix ui run e2e` and note that it is green.
- [ ] **Step 2: Write the failing tests:**
  - `recipe.test.ts`:
    - `recipe returns the base and the default of each axis`;
    - `recipe swaps one axis's string for the chosen variant`;
    - `recipe output is made only of the strings it was given`.
  - One browser test per primitive:
    - `Pressable is type=button, shows the focus ring on keyboard focus, and passes custom properties only`;
    - `Button renders each variant, and aria-disabled keeps focus and clicks`;
    - `IconButton names itself by its label`;
    - `TextField links its label and its error, and renders its adornment inside the field`;
    - `Badge opens its link through open on click and on middle-click, never as a navigation`;
    - `Pane is a labelled section that can hold the focus home`;
    - `Banner is a status region`.
  - A guard fixture: `ui/scripts/guard.test.mjs` (`node --test`, run in `check`) lints snippets with `new ESLint({ cwd: <ui> }).lintText(code, { filePath })` against the real `eslint.config.js`, so the config's file scope and exceptions are what is tested. It checks that `<button>`, `<dialog>` and `style={{ color: "red" }}` outside `components/ui/` fail, while `style={{ "--x": "1px" }}` and `*.test.tsx` files pass.
- [ ] **Step 3:** They fail. Implement `recipe`, then the primitives, porting their CSS from `src/hud.css` into static utility strings (tokens into `@theme`, per the tailwind-css skill's ladder). Write the README.
- [ ] **Step 4:** Move Plan A's components onto the primitives, delete `classes.ts`, add the guard, and remove `onHiveRender` from `AppProps`.
- [ ] **Step 5:** The gate for "no change" is behaviour and structure, not pixels. Pixels are first gated against the old page in Task 4.
  - `npm --prefix ui run check` passes with the guard on.
  - `npm --prefix ui run e2e` is green.
  - `node ui/parity/run.mjs --baseline app --compare app --regions all --dom-only --compare-only` shows the same normalised DOM as Step 1: structure, text, `data-*` and ARIA unchanged.
- [ ] **Step 6:** Commit `refactor(ui): shared UI primitives, Plan A components on them, and the guard`.

### Task 3: Model ports (`scope`, `workflows`, `attachments`)

**Skills:** `jarvis-app`, `vercel-composition-patterns`, `tailwind-css`, `vercel-react-best-practices` (it edits `App.tsx`), `domain-driven-design`, `implementing-domain-driven-design`, `vitest`.

**Files:**
- Create: `ui/src/model/{scope,workflows,attachments}.ts` and their tests
- Modify: `ui/src/model/hud.ts` (the dead `now` parameters go; `byTime` is defined once, in `question.ts`; its `Profile` type gives way to `workflows.ts`'s), `ui/src/model/hud.test.ts` (the calls without `now`), `ui/src/model/question.ts` (exports `byTime`), `ui/src/components/App.tsx` (`profilesOf` moves to `workflows.ts`), `ui/parity/{dropped,pending}.json`

**Interfaces:**
- Consumes: `src/scope.js`, `src/workflows.js` and `src/attachments.js` (the sources of the ports); `AssetMeta`, `AssetId` and `Attachment` from `protocol/generated`.
- Produces:
  - `scope.ts`: the exports of `src/scope.js` (`MY_ITERATION`, `SCOPE_CARDS`, `parseScopeLine`, `cardOf`, `scopeLabel`, `scopeTargets`, `scopeErrors`), typed with `Scope` from `protocol/generated`.
  - `workflows.ts`: the exports of `src/workflows.js` (`DEFAULT_PROFILE`, `profileErrors`, `matchConflicts`, `resolveWorkflow`, `withToggles`, `workflowLine`, `workflowChips`, `toggleable`, `chaseText`), and `type Profile = { name: string; match?: string[]; chase?: Chase; worker?: { skill?: string | null }; tracks?: string[]; reviewers?: { from?: string | string[]; copilot?: string }; repos?: Record<string, Record<string, unknown>>; confirm?: Record<string, unknown> } & Record<string, unknown>` (the known fields typed, because `chaseOf` and `profileSummary` read them). Also `profilesOf(value: unknown): Profile[]` and `profileSummary(profiles: readonly Profile[], name: string): string`. The summary is the named profile laid over the default (as `resolveWorkflow` does), worded `<worker> · <tracks> · <reviewers> · <chase>`:
    - worker: `/<skill>`, or `own plan`;
    - tracks: joined with `, `;
    - reviewers: `CODEOWNERS`, `reviewers: ask` or `reviewers: <logins>`;
    - chase: `chaseText`.
    
    For example, `acme` gives `/fix-issue · standard, hand-off · CODEOWNERS · Slack DM Mon-Fri 08-17`, and `default` gives `own plan · standard · reviewers: ask · no chase`.
  - `attachments.ts`: `MAX_ATTACHMENTS`, `attachmentCheck(file, pendingCount)`, `formatSize(bytes)`, `safeName(name)`, and `uploadAttachments(port: AssetPort, pending: readonly PendingFile[], onUploaded?): Promise<Attachment[]>`, the port of `attachmentRecords`. Here `type AssetPort = { put(meta: AssetMeta, bytes: Uint8Array): Promise<Attachment>; remove(id: AssetId): Promise<void> }` and `type PendingFile = { key: string; file: File }`.
  - `toViewModel`, `isOffline` and `isRunOver` lose their unused `now` parameter (Ruling 56: no model memo reads the clock).

- [ ] **Step 1:** Port the tests, each titled with its old name:
  - `src/scope.test.js` (6) to `scope.test.ts`;
  - `src/attachments.test.js` (11) to `attachments.test.ts`, where `attachmentRecords`' tests run `uploadAttachments` on a fake `AssetPort`;
  - the `workflows.js` cases of `scripts/workflow-resolve.test.js` to `workflows.test.ts`. The tests that check script-only code (`bundleOf`, `resolveAll` with clones, the profile files on disk) go to `dropped.json` with `out of scope: <the scripts function>, which stays in scripts/`.
  
  Add `profileSummary gives one line per profile` (the two strings above, plus `globex`: `/implement-issue · standard, brainstorm · reviewers: ask · no chase`). The tests fail.
- [ ] **Step 2:** Implement. `npm --prefix ui run check` passes, and the ported names leave `pending.json`.
- [ ] **Step 3:** Commit `feat(ui): scope, workflow and attachment models in TypeScript`.

### Task 4: The Plan A slice at parity (Hive, Reactor, choice card, banners)

**Skills:** `jarvis-app`, `vercel-composition-patterns`, `tailwind-css`, `vercel-react-best-practices`, `vitest`, `playwright-cli`.

**Files:**
- Modify: `ui/src/components/{App,Hive,Reactor,ChoiceCard,EngineStatus}.tsx` and their tests, `ui/src/index.css` (the hive, reactor, ring and core rules of `src/hud.css` lines 613–1000 and 2500–2712, the 2200 px big-screen scale, the reduced-motion rules), `ui/parity/regions.ts`, `ui/parity/{pending,dropped}.json`, `ui/e2e/render.spec.ts`, `ui/e2e/resize.spec.ts` (new)

**Interfaces:**
- Consumes: Task 2's `Pressable`, `Label`, `Banner`, `Button`; `geometry.ts` (`hexPositions`, `hiveLayout`, `customProperties(view)`, `ringDash`, `reactorArcs`, `usageDash`); `motion.ts`.
- Produces:
  - `CHECKED` gains `hive`, `reactor`, `counts` and `banners`.
  - `Reactor`'s arc dashes move from `strokeDasharray`/`strokeDashoffset` in `style` to the custom properties `--dash` and `--offset`, which `index.css` reads (`stroke-dasharray: var(--dash)`), so the guard's "custom properties only" rule holds.
  - **The base layer, decided once here:** Tailwind's preflight stays. `src/hud.css`'s own base (the `:root`, `body`, element and `[hidden]` rules before line 133) is ported once into `@layer base`. The base also restores what preflight resets and the old page relied on (for example `p` margins), as the first fixture diffs show. Dropping preflight (theme and utilities only) was rejected: Plan A's components and Task 2's primitives are written against it, and putting it back per component would scatter the fix. No component fixes base styles locally.
  - A `data-*` hook the old page lacks (for example `data-testid="counts"`) is removed, and `ui/e2e` selects `[data-part=counts]` instead.

- [ ] **Step 1:** Port these page tests (Vitest browser, old titles):
  - `hive order` (lines 976–1051);
  - `hive` (1262–1284);
  - the hive-related tests of `add tile look` (2859);
  - `motion` (1285–1413) for the cells and the core: `data-wake` and the core step on a new `lastWake`;
  - the reactor's: `draws no count ring while booting`, `draws one arc per class on the same circle elements`, `draws the main agent's plan windows…`, `keeps the tick ring and no usage line…`;
  - the offline tests at lines 598 and 1196 (§3 Changed; 3792 and 3819 are ported in Task 12; 1679 and 1693, the offline announcement, in Task 13; Rulings 4b, 4c, 4g). Offline is driven by `transport.emitStatus({state: "stopped", …})`, and a stopped run never reads offline (Ruling 39).
  
  Drop with reasons: `removed feature: db null` (222, 883, 892), `removed feature: data.write` (237, 246), `removed feature: the comment wake` (1223; 623 tests the countdown line and is ported, Ruling 4e). Add `the stale Restart error clears when the engine reaches another state` (EngineStatus).
- [ ] **Step 2: Review Focus 5:** `ui/e2e/resize.spec.ts`: `resizing across 1200 px re-lays the hive, keeps the selection, and leaves no horizontal scroll at 390`. It goes 1440 → 1199 → 390 → 1440 with `page.setViewportSize`; after each step the selected hex keeps `aria-pressed`, `scrollWidth === clientWidth`, and the hive's column count matches `hiveColumnsWithin(width)`.
- [ ] **Step 3:** The tests fail; implement until they pass. Add the regions to `CHECKED`, then fix the React side until `npm --prefix ui run parity` is green for the five checked fixture scenes (`start` waits for Task 12), both viewports, both schemes.
- [ ] **Step 4:** `npm --prefix ui run check` and `npm --prefix ui run e2e` pass. Commit `feat(ui): hive, reactor and banners at parity`.

### Task 5: Header and run controls

**Skills:** `jarvis-app`, `vercel-composition-patterns`, `tailwind-css`, `vercel-react-best-practices`, `vitest`, `playwright-cli` (`scenes.ts`), `domain-driven-design` (for `hud.ts` reads).

**Files:**
- Create: `ui/src/components/Header.tsx` and its test; the primitive `ui/src/components/ui/Popover.tsx` and its test (plus its README line)
- Modify: `ui/src/components/App.tsx`, `ui/parity/{regions,scenes}.ts`, `ui/parity/{pending,dropped}.json`

**Interfaces:**
- Consumes: `Button`, `Popover`, `Label`; `hud.ts` (`chaseOf`, `chaseBlock`, `isBusinessHours`, `inboxCommand`, `inboxId`, `prMoveOf`); `workflows.ts` (`profilesOf`); `scope.ts` (`scopeLabel`); `HudStore.send`; `Clock`; `AudioPlayer`.
- Produces:
  - The primitive `Popover({ open, onOpenChange })` with `Popover.Trigger` and `Popover.Content`: the `.pop` anchor, box and notch. It opens on mouse hover only (not on touch) and toggles on a tap; a tap outside or Escape closes it (`page.js` lines 2353–2380).
  - `Header({ view, model, selected, store, clock, player, onOpenSettings, onNewRun })`, which renders the JARVIS mark, the state word, `[data-part=iteration]` (the run line: scope, each profile with `default` in gold, `last wake hh:mm`), Engage, Chase now with its popover, Stop, New run and Settings.
  - `useChaseBlock(clock: Clock, chase: Chase | null): "none" | "hours" | null` returns `useSyncExternalStore(clock.subscribe, () => (chase === null ? null : chaseBlock(chase, clock.now())))`: no chase means no block. The value is a string, so a tick re-renders the header only when the block changes (Ruling 56).
  - Engage keeps its label as the old page writes it, and keeps its `aria-pressed` (`src/index.html` line 29 has it, `page.js` line 1258 sets it, and old test 1236 asserts it).
  - `onOpenSettings` and `onNewRun` are wired by Tasks 9 and 12.
  - Scene `chase-note` is checked: open the Chase popover on `acme-demo-105` (in review).

- [ ] **Step 0 (from Task 4's review):** extend two tests Task 4 ported in part: 598 (`App.test.tsx`) gains its Stop half, `Stop is disabled while offline` as old `src/page.test.js` line 621 asserts; 1341 (`Hive.test.tsx`) gains its `[data-part=iteration]` half (old line 1351), once the header draws the iteration line.
- [ ] **Step 1:** Port, with old titles:
  - `Chase now in the header` (663–835);
  - the primitive's test first: `Popover opens on a tap, closes on a tap outside and on Escape, and opens on mouse hover but not on touch`;
  - `writes a pending stop command` and `labels a pending stop and disables it`;
  - `renders the booting state of a run Jarvis has just written`;
  - `names an earlier run without a scope by its iteration`;
  - `toggles the audio label and keeps it in local storage`;
  - `the run's header names its scope and each profile, with the default in gold` (3847);
  - `writes a chase command for the review item` (1832).
  
  Drop `wake control in the header` (3288–3347) as `removed feature: the comment wake`. Add `Chase turns from hours to available when the clock crosses into business hours, without a snapshot` (`manualClock`, ticked across 08:00 on a Monday).
- [ ] **Step 2:** The tests fail; implement; they pass. Add `header` to `CHECKED`; `npm --prefix ui run parity` is green.
- [ ] **Step 3:** Commit `feat(ui): header, chase and run controls`.

### Task 6: The next move under the reactor (gate ring)

**Skills:** `jarvis-app`, `vercel-composition-patterns`, `tailwind-css`, `vercel-react-best-practices`, `vitest`.

**Files:**
- (Ruling 4a: `GateRing.tsx` with its `mini` kind and its test is created in Task 4, because the old hive's review cells draw it; this task adds the reactor kind to it.)
- Create: `ui/src/components/{NextMove,GateRing}.tsx` and their tests; the primitive `ui/src/components/ui/Chip.tsx` and its test (plus its README line)
- Modify: `ui/src/components/{App,Hive}.tsx` (the mini ring on line 3 of a review cell), `ui/src/index.css` (`gate-draw`, `gate-crawl`, `gate-crawl-mini`, `src/hud.css` lines 1100–1260), `ui/parity/regions.ts`, `ui/parity/{pending,dropped}.json`

**Interfaces:**
- Consumes: `Chip`; `hud.ts` (`gateWordsOf`, `gateTone`, `gateLabel`, `gateScore`, `prMoveOf`).
- Produces: the primitive `Chip({ tone = "plain", uploading })`, with `tone: "plain" | "gold" | "cyan" | "red" | "green" | "muted"` (`.chip`, `.chip.gold`, `.chip.uploading`); and `GateRing({ words, kind: "full" | "mini", label })`, which draws four 82° arcs clockwise from the top, keyed by gate index so `gate-draw` runs only when a gate changes; and `NextMove({ item })` in `[data-part=gates]` (the ring, the PR number, the score, the owner chip, and the move sentence with its subject in the owner's colour). `CHECKED` gains `gates`.

- [ ] **Step 1:** Write `Chip renders each tone and shows the uploading bar`. Port `gate ring` (3348–3545) and `type and status`'s `shows only the gates under the reactor…` and `draws no selected box under the reactor`, with old titles. They fail.
- [ ] **Step 2:** Implement; the tests pass; `parity` is green with `gates`.
- [ ] **Step 3:** Commit `feat(ui): gate ring and next move`.

### Task 7: The Item panel and the request panel

**Skills:** `jarvis-app`, `vercel-composition-patterns`, `tailwind-css`, `vercel-react-best-practices`, `vitest`, `playwright-cli`.

**Files:**
- Create: the primitives `ui/src/components/ui/{ListRow,TypeBadge}.tsx` and their tests (plus README lines); `ui/src/components/{ItemPanel,RequestPanel,History,Brief,Elsewhere}.tsx`, `ui/src/hooks/{useFocusHome,useBriefClamp,useHistoryScroll}.ts`, and their tests
- Modify: `ui/src/components/App.tsx`, `ui/e2e/links.spec.ts` (remove `test.fixme`), `ui/parity/{regions,scenes}.ts`, `ui/parity/{pending,dropped}.json`, `ui/vitest.config.ts` (the browser project also takes `src/hooks/**/*.test.{ts,tsx}`, so the hooks' tests of Tasks 7, 8, 10 and 17 run)

**Interfaces:**
- Consumes: `Pane`, `Label`, `Button`, `Badge` (through `Links`), `TypeBadge`, a chip primitive per old shape (Ruling 6a), `ListRow`; `Links`; `hud.ts` (`itemLinks`, `itemTypeLabel`, `historyLines`, `latestMessage`, `nextText`, `requestCell`, `questionsFor`, `inboxCommand`); `store.send` (`inbox.withdraw`).
- Produces:
  - The primitive `ListRow({ expanded, onToggle, folding })` with `ListRow.Head` and `ListRow.Detail` (`.row`, `fold-in`), built to the old `.row` shape; its first consumer is Task 8's answered rows (Ruling 7b).
  - The primitive `FoldToggle({ expanded, onToggle, label, controls })`: the +/− box (`.history-toggle`, a 44 px hit area around the 24 px bordered mono `.history-toggle-box`), used here by `History` and in Task 8 by `perm-terminal-toggle` (Ruling 7b).
  - The primitive `TypeBadge({ children })`: the item type badge before the title (`.type-badge`). It is a `span`, not the link `Badge`: an explicit variant component.
  - `ItemPanel({ hex, item, messages, now, send, composer })`, rendered in `[data-part=tldr]`. It shows the type badge before the title, the brief (three lines behind More, open for that Item only), the links (derived issue and PR first), the status and reason, Retry/Skip (no chase control: Ruling 7d), and `History`. The `composer` slot is filled by Task 11.
  - `RequestPanel({ request, send })`: `REQUEST · <status>`, the text, the attachments slot (Task 10), the repository link, the history, and Withdraw or Dismiss.
  - `Elsewhere({ items, onSelect })`: the line that names the Items whose questions the selection hides.
  - `useFocusHome(ref)`: when the focused control inside `ref` is removed or turns disabled, focus moves to the region's `[data-focus-home]` (`page.js` lines 1093–1118).
  - `useBriefClamp(ref, text)` and `useHistoryScroll(ref, lines)`, each with a `ResizeObserver`.
  - The history's collapsed state is `jarvisHud.historyCollapsed` in `localStorage`, and the scroll moves only when the lines change.
  - The scenes `item-panel`, `request-panel` and `history` are checked for the regions already in `CHECKED` (`chase-history` equals the `working` fixture scene and is dropped, Ruling 7f). `tldr` enters `CHECKED` in Task 11, with the message toggle and composer (Ruling 7a); until then each task that touches the panel attaches a `--regions all` run whose only `tldr` differences are the toggle, the composer and the history box that exists only for it.

- [ ] **Step 0 (from Task 5's review):** extend old test 679's port with its tldr half (the tldr carries no `data-type="chase"`, old `src/page.test.js` 679's last assertion). Old `.elsewhere-item` and `.qa-row` buttons set `font: inherit` (`src/hud.css` 603, 1664), so their primitives set the leading explicitly (the base `button { line-height: normal }` does not fit them); the same note binds Tasks 8 and 11.
- [ ] **Step 1:** Write `ListRow toggles aria-expanded and shows its detail` and `TypeBadge renders the type as a plain badge, not a link`. Port, with old titles:
  - `TLDR panel` (1052–1118);
  - `history and type` (2255–2322);
  - `request panel and hive count` (2323–2373);
  - `collapsible history` (2979–3045);
  - `keyboard focus across a re-render of the item panel` (538–597), apart from 568 (`keeps it on the message toggle`, Task 11);
  - `offers Retry and Skip for a blocked item…` (518);
  - from `review findings` and `final review`, the panel ones (2418, 2427, 2451, 1740, 1757);
  - from `add tile`, the request-panel ones (2114, 2127, 2140, 2048);
  - `type and status`'s `puts the item type as a badge…` and `shows an item without a PR its state and reason…`;
  - the four panel tests misfiled under `wake` (3241, 3254, 3264, 3275).
- [ ] **Step 2:** The tests fail; implement; they pass. `ui/e2e/links.spec.ts` runs and passes without `fixme`.
- [ ] **Step 3:** `parity` is green with the four scenes; the `tldr` run of Ruling 7a is attached to the report. Commit `feat(ui): item panel, request panel and history`.

### Task 8: The question cards and rows

**Skills:** `jarvis-app`, `vercel-composition-patterns`, `tailwind-css`, `vercel-react-best-practices`, `vitest`, `playwright-cli`.

**Files:**
- Create: the primitive `ui/src/components/ui/Card.tsx` and its test (plus its README line); `ui/src/components/{QuestionCard,TextAnswer,AttachCard,PermissionCard,QaCard,QuestionRow}.tsx`, `ui/src/hooks/useDrafts.ts`, and their tests
- Modify: `ui/src/components/{ChoiceCard,App}.tsx` (`ChoiceCard` becomes one body of `QuestionCard`; `QuestionRow` moves out), `ui/e2e/render.spec.ts` (`CARD_KINDS` holds all six kinds), `ui/parity/{regions,scenes}.ts`, `ui/parity/{pending,dropped}.json`

**Interfaces:**
- Consumes: `ListRow`, `Button`, `TextField`, a chip primitive per old shape (Ruling 6a), `IconButton`, `Label`; `Links`; `hud.ts` (`questionCard`, `isQaCard`, `qaProgress`, `qaAnswer`, `inboxAnswer`, `inboxApproval`, `inboxDismiss`, `questionLists`, `questionRow`, `questionSubject`); `store.send`; `motion` (`entering`, `folding`).
- Produces:
  - The primitives `Card({ tone: "gold" | "permission", entering })` with `Card.Head`, `Card.Title` and `Card.Body` (`.card`, `.card.permission`, `card-enter`). `ChoiceCard` moves onto `Card`. The free answer is an `<input>` (`page.js` `textFormMarkup`), so it uses `TextField`.
  - `QuestionCard({ question, item, position, total, isEntering, showsTldr, drafts, send, now, onAnswered, onNotice })`, which dispatches on `questionCard(question).kind`. A card shows its Item's tldr and links (Ruling 38) when `showsTldr`. Options are keyed by index.
  - `useDrafts(): { get(id): string; set(id, text): void; clear(id): void }`: drafts per question id, in React state above the cards, so they survive a reorder and an engine restart.
  - After an answer, focus moves to the answered row (`focusClosedRow`, `page.js` line 1119). QA focus moves (lines 2235, 2244, 2250) go to the next test's Pass, its note, then Send results.
  - The permission card's "Answer in a terminal" copies `claude attach …` with `navigator.clipboard`, then says Copied.
  - The primitive `TextArea({ label, error, ...textarea })` (the QA fail note is a `<textarea>`), created here without its adornment; Task 9 adds `TextArea.Adornment` (Ruling 8b).
  - `OptionRow`: one module, one recipe, for the option button and the static `div.opt` of an expanded answered row; `Pressable`'s `variant` becomes a discriminated union without `option` (Ruling 8c).
  - The `motion-enter` scene is checked for the regions already in `CHECKED`, with its steps corrected so a card enters on both sides (Ruling 8e). `question` enters `CHECKED` in Task 10, with the attach controls (Ruling 8a); until then each task that touches the cards attaches a `--regions all` run whose only `question` differences are the attach controls (the `.field` wrapper and the paperclip of the free answer and the QA send row).

- [ ] **Step 0 (Ruling 4f):** Remove the hive's narrow pixel exception from `ui/parity/regions.ts` (`DOM_ONLY` becomes empty; `ui/parity/harness.spec.ts`'s exception test is updated with it) (the hive is checked by DOM only at 390 px since Task 4, because the question column above it lacked its later content); the hive must then pass pixels at 390 px too. The narrow Stop/New run `DOM_ONLY` entry (Ruling 5b) is removed in the same step: both must pass pixels at 390 px.
- [ ] **Step 1:** Write `Card plays card-enter only while entering`. Port, with old titles:
  - `writes the chosen option as the answer`;
  - `writes the free text as the answer`;
  - `answered questions` (369–434);
  - `an answer to an earlier question with the same id…`;
  - `refuses an answer to a question that is no longer open`;
  - `shows a refused write in the banner and keeps the card open`;
  - `stacks every open question card, newest first`;
  - `prefills the free answer only for a text question`;
  - `keeps focus, value and caret in the free answer across a snapshot`;
  - `opens the first untested QA test…` and `keeps Send results off…`;
  - `sends one answer per question while the write is in flight`;
  - `leaves out an empty evidence paragraph`;
  - `labels the question card with repo-n`;
  - `escapes the text of a db document`;
  - the card ones of `final review` (1729, 1769, 1794, 1817) and `fix wave 2` (1866, 1899, 1915);
  - `permission card` (4065–4239).
  
  The two clock-skew tests (435, 451) are dropped as `replaced: the engine stamps questionAskedAt and answers by id, so no client clock is compared (Ruling 39)`. Test 1947 (an old answer waits for Jarvis's read wake) is dropped as `removed feature: the .delay line`. Add for Review Focus 4: `a typed answer survives an engine restart and a snapshot that reorders the cards` (`transport.restart()`, then `apply` of a newer question).
- [ ] **Step 2:** The tests fail. Check first whether React's keyed input already passes the caret test; add a caret hook only if it does not. Implement; the tests pass.
- [ ] **Step 3:** `parity` is green with `motion-enter`; the `question` run of Ruling 8a is attached to the report. `ui/e2e/render.spec.ts` checks every card kind. Commit `feat(ui): every question card and the answered rows`.

### Task 9: The add dialog and the settings dialog

**Skills:** `jarvis-app`, `vercel-composition-patterns`, `tailwind-css`, `vercel-react-best-practices`, `vitest`, `playwright-cli` (`scenes.ts`).

**Files:**
- Create: the primitives `ui/src/components/ui/{Dialog,Stepper}.tsx` and their tests (plus README lines), and `TextArea.Adornment` on Task 8's `TextArea` (Ruling 8b); `ui/src/components/{AddDialog,SettingsDialog}.tsx` and their tests
- Modify: `ui/src/components/{App,Hive,Header}.tsx`, `ui/parity/{regions,scenes}.ts`, `ui/parity/{pending,dropped}.json`

**Interfaces:**
- Consumes: `Dialog`, `TextArea`, `Stepper`, `Button`, `Label`; `hud.ts` (`inboxRequest`, `inboxSettings`, `inboxId`, `maxWorkersOf`, `steppedMaxWorkers`, `parseMaxWorkers`, `requestKind`); `store.send`.
- Produces:
  - The primitive `Dialog({ open, onClose, returnFocus })` with `Dialog.Title` (required), `Dialog.Error` and `Dialog.Actions`: a native `<dialog>` with `showModal()`. The modal dialog is the focus trap, since it makes the rest of the page inert. Escape (`cancel`) calls `onClose`, and focus returns to `returnFocus.current` on close.
  - The primitive `TextArea({ label, error, ...textarea })` with `TextArea.Adornment` (the same internal slot as `TextField.Adornment`), for the request text.
  - The primitive `Stepper({ value, min, max, onChange, label })` with `Stepper.Minus`, `Stepper.Value` and `Stepper.Plus`, carrying the old `data-part`s. The arrow keys step it. When a button turns disabled while it holds focus, focus moves to the value (`page.js` line 1999).
  - `AddDialog({ open, onClose, returnFocus, send, attach })`. Focus returns to `hex-add` on close (old focus moves at lines 2202 and 2381). `attach` is the slot Task 10 fills.
  - `SettingsDialog({ open, onClose, returnFocus, settings, send, sections })`, with the max-workers `Stepper`. Focus returns to `[data-testid=settings]` on close (line 2385). `sections` is the slot Task 17's Profiles section fills. It is named `SettingsDialog`, because `Settings` is the shell's mode type.
  - `CHECKED` gains `dialog`. The scenes `add-dialog` and `settings-dialog` are checked.

- [ ] **Step 1:** Write `Dialog opens modal, Escape closes it, and focus returns to the opener` `Stepper stops at min and max, steps with the arrow keys, and moves focus to the value when the pressed button turns disabled`, and `TextArea links its label and its error, and renders its adornment inside the field`. Port, with old titles:
  - `add tile` (1962–2155, apart from the panel ones of Task 7);
  - `settings` (2183–2254);
  - `settings stepper` (2873–2942);
  - `writes the settings as one new inbox doc, without a read`;
  - `shows two request-born items of one repository as two cells`;
  - `names a pending request PENDING on the phone`;
  - `disables the add tile and the request Dismiss without write access`, dropped as `removed feature: data.write`.
  
  Add `a request text survives an engine restart while the dialog is open` (Review Focus 4). They fail.
- [ ] **Step 2:** Implement; the tests pass; `parity` is green with both scenes. Commit `feat(ui): add and settings dialogs`.

### Task 10: Attachments, and the macOS tray icon

**Skills:** `jarvis-app`, `vercel-composition-patterns`, `tailwind-css`, `vercel-react-best-practices`, `vitest`, `playwright-cli` (`scenes.ts`), `tauri-v2` (the window config and the tray icon), `rust-best-practices` (`tray.rs`), both DDD skills (`newAssetId` in `ui/src/model/hud.ts`). The tray icon is this task's one other piece of shell work: it rides here because both change `shell/`, under the same skills and gates, but it gets its own commit.

**Files:**
- Create: the primitive `ui/src/components/ui/FilePicker.tsx` and its test (plus its README line); `ui/src/components/{Attach,Attachments}.tsx`, `ui/src/hooks/useAttach.ts`, and their tests
- Modify: `ui/src/components/{TextAnswer,AddDialog,RequestPanel,QuestionRow,App,test-support}.tsx`, `ui/src/boot.ts`, `ui/src/main.tsx`, `ui/src/model/hud.ts` (`newAssetId`), `ui/parity/{pending,dropped}.json`, `shell/tauri.conf.json` (`app.windows[0].dragDropEnabled: false`), `ui/parity/scenes.ts`; `shell/src/tray.rs`, `shell/Cargo.toml` (the `tauri` feature `image-png`, if the API needs it)
- Create (tray): `shell/icons/source/tray-template.svg`, `shell/icons/tray-template.png` (22 px) and `shell/icons/tray-template@2x.png` (44 px)

**Interfaces:**
- Consumes: `IconButton`, a chip primitive per old shape (Ruling 6a), `TextField.Adornment`, `TextArea.Adornment`; `attachments.ts` (`attachmentCheck`, `formatSize`, `safeName`, `uploadAttachments`); `Transport.putAsset(meta, bytes, req)`, `Transport.getAsset(id)`, and `asset.delete` through `store.send`.
- Produces:
  - The primitive `FilePicker({ accept, multiple, onFiles(files: File[]) })` with `FilePicker.Trigger`: the one hidden `<input type=file>` and the control that opens it. It clears the input's `value` after each pick, so the same file can be picked twice. Tests drive it through the input's `data-part`.
  - `HudRuntime` (`boot.ts`) and `AppProps` gain `assets: AssetPort & { get(id: AssetId): Promise<Blob> }`, built in `startHud` from the transport (`putAsset` with a fresh `req`, `asset.delete` through `store.send`, `getAsset`); `main.tsx` and `test-support.tsx`'s `mountApp` pass it on. This is the components' only path to the assets.
  - `newAssetId(random = crypto.getRandomValues): AssetId`, 32 lowercase hex characters. That format cannot be a Windows device name (the parked rule).
  - `useAttach(scope: string): { pending; error; add(files: FileList | File[]); remove(key); upload(): Promise<Attachment[]>; pickerProps; dropProps; pasteProps }`, where `pickerProps` go to the scope's `FilePicker`. One `FilePicker` (`multiple`) per scope. Paste and drop take files; dragged text still drops into the field.
  - `Attach({ attach, label })`: the paperclip with its count, inside the field before Send, and the chips under it, each with a named Remove. Focus goes back to the paperclip after a chip is removed (line 2170).
  - `Attachments({ items, getAsset })`: an image (a `blob:` URL from `getAsset`, typed with the attachment's `contentType` (the wire field `Attachment.contentType`; Task 7 carry), revoked on unmount) or a link; an SVG shows as an image without a link.
  - Tauri's own drop handler is off (`dragDropEnabled: false`), so the webview gets HTML5 file drops. Before writing it, confirm the key and its default in the tauri-v2 skill or context7.
  - The scene `attach-dialog` is checked: the add dialog with a PNG and a PDF picked through `setInputFiles` on the scope's input.
  - **The tray icon.** The app icon is the "Reactor ring" (commit `914fc73`, `shell/icons/source/app-icon.svg`).
    - `tray-template.svg` is its one-colour version: the ring's dashes and the core, black on transparent, with no rounded square.
    - It is rendered once to the two PNGs, with no build step (`ui/node_modules/.bin/tauri icon shell/icons/source/tray-template.svg --png 22,44 -o <scratch>`; check the flag with `--help`). The PNGs are committed, and the command is noted in the SVG's comment, as `app-icon.svg` does.
    - On macOS only, `tray.rs` builds the tray with `Image::from_bytes(include_bytes!("../icons/tray-template@2x.png"))` and `icon_as_template(true)`, so the menu bar tints it for light and dark. Other OSes keep the window icon.
    - Before writing it, check `TrayIconBuilder::icon_as_template`, `Image::from_bytes` and whether they need the `image-png` feature, in the tauri-v2 skill or context7.

- [ ] **Step 1:** Write `FilePicker's trigger opens its input and hands over the chosen files` and `FilePicker fires onFiles when the same file is picked twice`. Port `attachments` (2492–2738) and `attachment edge cases` (2739–2858), with old titles. Drop `hides the paperclip without the assets capability…` as `removed feature: claude.ai capabilities (assets) — the app always stores attachments`. Add `newAssetId is 32 lowercase hex characters`. They fail.
- [ ] **Step 2:** Implement; the tests pass; `CHECKED` gains `question` (Ruling 8a) and `dialog`, and the `add-dialog` scene is checked (Rulings 9a, 9b); `parity` is green with `attach-dialog`, `add-dialog`, `question` and `dialog`. The Rust gates pass (the config change).
- [ ] **Step 3:** Commit `feat(ui): attachments in answers and requests`.
- [ ] **Step 4 (tray): Write the failing test** `tray::template_icon_decodes` (not behind a `cfg`): the embedded `tray-template@2x.png` decodes through `Image::from_bytes` to 44×44. The builder code is `cfg(target_os = "macos")`, with `#[cfg_attr(all(not(target_os = "macos"), not(test)), expect(dead_code, reason = "macOS menu bar only"))]` on the loader (the test build uses it, so no expectation goes unfulfilled under `clippy --all-targets`). Make it pass; the Rust gates pass on Linux, and the `windows` CI job stays green. The macOS check by eye is in Task 18.
- [ ] **Step 5:** Commit `feat(shell): a template tray icon for the macOS menu bar`.

### Task 11: Messaging an Item's agent

**Skills:** `jarvis-app`, `vercel-composition-patterns`, `tailwind-css`, `vercel-react-best-practices`, `vitest`.

**Files:**
- Create: `ui/src/components/MessageComposer.tsx` and its test
- Modify: `ui/src/components/{ItemPanel,History,App}.tsx` (`App` fills `ItemPanel`'s `composer` slot), `ui/parity/{pending,dropped}.json`

**Interfaces:**
- Consumes: `IconButton`, `TextArea`, `Button`, a chip primitive per old shape (Ruling 6a); `Attach` and `useAttach("message:<itemId>")`; `hud.ts` (`canMessage`, `agentNameOf`, `messageState`, `latestMessage`, `inboxMessage`); `useDrafts`.
- Produces (Rulings 11a–11g): `MessageComposer({ itemId, agent, open, onOpenChange, send, drafts, onNotice, onSent })` with `MessageComposer.Toggle`, filling one `{ toggle, box }` slot on `History`/`ItemPanel`; the field is a `TextField` (old `<input id="message-text">`) through the shared `TextForm` (old `textFormMarkup`, generalised from `TextAnswer`); the send lock lives in Hud. Its toggle sits in the history head. Its open state is `jarvisHud.messageOpen` in `localStorage`. Esc closes it and focus goes back to the toggle (line 2303). Each message shows as a history line with its state chip.

- [ ] **Step 1:** Port `message the item's agent` (3864–4064) and `keeps it on the message toggle` (568), with old titles. Add `a message draft survives an engine restart` (Review Focus 4). They fail.
- [ ] **Step 2:** Implement; the tests pass; `CHECKED` gains `tldr` (Ruling 7a) and the `item-panel` scene is checked again (Ruling 10a); `parity` is green (`tldr`, `history`, `item-panel`). Commit `feat(ui): message an item's agent`.

### Task 12: The start screen

**Skills:** `jarvis-app`, `vercel-composition-patterns`, `tailwind-css`, `vercel-react-best-practices`, `vitest`, `playwright-cli`.

**Files:**
- Create: the primitive `ui/src/components/ui/Switch.tsx` and its test (plus its README line); `ui/src/components/StartScreen.tsx` and its test
- Modify: `ui/src/components/{App,Header}.tsx`, `ui/e2e/render.spec.ts` (`start` expects `[data-view=start]`, not BOOTING), `ui/parity/{regions,scenes}.ts`, `ui/parity/{pending,dropped}.json`

**Interfaces:**
- Consumes: `Pressable` (scope cards), `TextField`, `Switch`, `Stepper`, `Button`, a chip primitive per old shape (Ruling 6a), `Pane`, `Label`; `scope.ts`; `workflows.ts` (`profilesOf`, `resolveWorkflow`, `toggleable`, `workflowChips`, `chaseText`); `hud.ts` (`inboxStart`, `inboxId`, `isRunOver`, `steppedMaxWorkers`); `store.send` (`inbox.add`, `inbox.withdraw`).
- Produces:
  - The primitive `Switch({ checked, label, detail, onCheckedChange, disabled })`: `role="switch"`, `aria-checked` (`.switch*`).
  - `StartScreen({ view, profiles, send, onBack })`. It shows when there is no run, or over a run that is over when the user asks for a new one or a start doc waits (`showsStart`, `page.js` line 1338). It has:
    - the five scope cards;
    - the line, whose parse wins over the card;
    - the workflow rows `wf-<repo>` resolved from the snapshot's `profiles`, with gold `default` and `confirm <path>` chips;
    - the Chase and Copilot switches;
    - the worker stepper;
    - Start, Withdraw, Back, and the start status.
  - Picking a card focuses the line (line 2127); Withdraw focuses Start (line 2183).
  - `[data-hud]` carries `data-view="start"` and `data-state="standby"`, and `[data-part=main]` is not rendered on the start view. `CHECKED` gains `start`, and the `start` fixture scene becomes `checked: true`.

- [ ] **Step 1:** Write `Switch toggles aria-checked and calls onCheckedChange`. Port `start screen` (3546–3863), including 3819 (Ruling 4b), apart from 3847 (Task 5), with old titles. Drop as `removed feature: the start command`: 3659, 3677, 3693, 3705, 3726. Port `Start writes one start doc…` (3630) without its wake assertion, and note `replaced: the engine reads the doc at once` in that test's comment. They fail.
- [ ] **Step 2:** Implement; the tests pass. The `start` fixture shows the start screen in `npm --prefix ui run dev` (`?fixture=start`) and in `ui/e2e`. `parity` is green with `start`.
- [ ] **Step 3:** Commit `feat(ui): start screen`.

### Task 13: Motion and audio at parity

**Skills:** `jarvis-app`, `vercel-composition-patterns`, `tailwind-css`, `vercel-react-best-practices`, `vitest`, `playwright-cli` (`scenes.ts`), `domain-driven-design` and `implementing-domain-driven-design` (`ui/src/store/`).

**Files:**
- Create: `ui/src/audio/clips.test.ts`, `ui/src/components/App.audio.test.tsx` (the page's `audio` tests, which drive `App`: Engage and the cards)
- Modify: `ui/src/audio/player.ts`, `ui/src/audio/player.test.ts`, `ui/src/store/pump.ts` and its test, `ui/parity/scenes.ts`, `ui/parity/{pending,dropped}.json`, `ui/src/store/{store,transitions}.ts` and their tests (the `went-offline` event, Ruling 13a), `ui/src/components/AddDialog.tsx` (old 2156), `ui/src/components/ui/ListRow.tsx` (no replayed unfold), the Settings dialog's save audio (Ruling 13e)

**Interfaces:**
- Consumes: `announcementOf`, `createAudioPlayer`, `pumpEvents`, `TransitionEvent`.
- Produces: `pumpEvents` delivers a batch to each consumer apart, so one that throws (it is logged) never stops the next consumer or the next batch. `clips.test.ts` compares only the copied files: each file under `ui/public/clips/`, and `ui/public/clips.json`, must equal by bytes its namesake in `src/clips/` and `src/clips.json` (`src/clips/manifest.json` has no copy and is not compared). Removing the copy was rejected for now: a build-time copy (a Vite plugin or a pre-build script) is a second build step, and the dev server needs it too. The copy goes when phase 3 deletes `src/`. The test keeps the two equal until then. The scene `motion-flip` is checked.

- [ ] **Step 1:** Port, with old titles:
  - `audio` (1414–1727), including 1679 and 1693 (the offline announcement, Rulings 4c and 4g), to `App.audio.test.tsx`, and the clip triggers of `add tile` (`says noted after a request when Engage is on`);
  - `src/audio.test.js`'s 27 tests, to `player.test.ts` (these are the old audio module's behaviour, so they join the name check).
  
  Drop with `replaced: Ruling 44 — one batched announcement` the tests that assert two separate calls. Drop the wake clip lines as `removed feature: the comment wake`. Add `a throwing consumer does not stop the audio of the same batch`. They fail.
- [ ] **Step 2:** Implement; the tests pass. `parity` is green with `motion-flip`. Commit `feat(ui): motion and audio at parity`.

### Task 14: Whole-page parity and the name check closed

**Skills:** `jarvis-app`, `vercel-composition-patterns`, `tailwind-css`, `vercel-react-best-practices`, `vitest`, `playwright-cli`.

**Files:**
- Modify: `ui/parity/regions.ts`, `ui/parity/scenes.ts`, `ui/parity/check-names.mjs`, `ui/parity/check-names.test.mjs`
- Delete: `ui/parity/pending.json`

**Interfaces:**
- Consumes: `CHECKED` (`regions.ts`), `SCENES` (`scenes.ts`), `pending.json`, and the CI Parity step and `parity_artifacts` input of Task 1.
- Produces: `CHECKED` = `page` plus every named region (Ruling 14c: the 0.001 pixel tolerance over a whole page lets a missing 1px border pass; the regions keep their own budget); a closed `OLD_ONLY` attribute list, `data-hud-url` alone, pinned by the harness test (Ruling 14a), every scene `checked: true`; `check-names.mjs` without `pending.json` (an old name is ported or dropped, nothing else); the ubuntu CI step `npm --prefix ui run parity` uploads nothing by default (Ruling 51). On a red run, the log names each failing region, its DOM diff and each screenshot's ratio of differing pixels. To see the images, re-run that commit with `workflow_dispatch` and `parity_artifacts: true` (Task 1), which uploads `target/parity` for one day, or run `npm --prefix ui run parity` locally with the same pinned Chromium.

- [ ] **Step 1:** Port or drop every name still in `pending.json` (`stops the subscriptions on unmount` → a test that unmounting `App` and `hud.stop()` leaves no store listener and no pump timer). Delete the file. `node ui/parity/check-names.mjs` passes and prints no pending count.
- [ ] **Step 2:** Switch to the `page` region (the whole `[data-hud]` tree and its screenshot); run `npm --prefix ui run parity`. Fix every remaining difference in the React code (Global Constraints, parity rule).
- [ ] **Step 3: Verification of the spec's Plan B claims that a browser reaches:**
  - Tailwind's static class scanning: the `page`-region pixel parity is green (a class the scanner missed shows as a diff), and `check-classes.mjs` plus the ESLint guard pass;
  - React's `style` prop under `style-src 'self'`: `grep -rn "setAttribute(\"style\"\|dangerouslySetInnerHTML" ui/src` prints nothing; the Tauri check is in Task 18.
- [ ] **Step 4:** `npm --prefix ui run check`, `e2e`, `parity`, root `npm test` and the Rust gates pass; push and the per-push CI is green. Commit `test(app): whole-page DOM and pixel parity for every fixture and scene` (done-when 2).

### Task 15: Profile rules in the engine domain

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design`, `implementing-domain-driven-design`, `vitest`.

**Files:**
- Create: `engine/src/domain/profile.rs`, `fixtures/profile-cases.json`
- Modify: `engine/src/domain/mod.rs`, `engine/Cargo.toml` (`regex`), `engine/tests/{samples,store}.rs` (skip `*-cases.json`, not only `merge-cases.json`), `fixtures/fixtures.test.js`, `ui/src/model/workflows.ts` and its test

**Interfaces:**
- Consumes: `src/workflows.js` (`profileErrors`, `matchConflicts`: the wording to port), `profiles/default.json` (embedded), `scripts/fixtures/profiles/` (the cases' profiles).
- Produces (Rust, pure):
  - `const DEFAULT_PROFILE: &str = "default"`; `struct ProfileName(String)` — `^[a-z0-9-]{1,64}$`; `ProfileName::parse(&str) -> Result<ProfileName, ProfileRefusal>`.
  - `fn default_profile() -> Result<&'static Map<String, Value>, &'static str>`: `profiles/default.json` embedded with `include_str!`, parsed once (`LazyLock`, no `expect`). It cannot fail in a build whose tests pass, so callers add no start-up check for it (Ruling 16d). A test pins that the embedded default parses and that `profile_errors(…, true)` is empty.
  - `fn profile_errors(profile: &Value, name: &str, is_default: bool) -> Vec<String>` and `fn match_conflicts(profiles: &[(&str, &Value)]) -> Vec<String>`: the wording of `src/workflows.js`, rule for rule, over `serde_json::Value` (not derives: the wording is the contract). JS's `\d` and `\w` are ASCII: use `[0-9]` and `[A-Za-z0-9_]`. `cherryPick.pattern` is checked with `regex::Regex::new` — the dialect the engine will run it in from phase 1b; a JS-only construct (lookbehind) is refused.
  - `struct ProfileBook { imported: BTreeMap<ProfileName, Map<String, Value>> }`, serialised as the array `[{name, …profile}]` (`store.json`'s `profiles` key keeps its shape: no schema bump; an entry named `default` is dropped on read, the embedded one wins):
    - `put(&mut self, name: &str, profile: Value) -> Result<bool /* replaced */, ProfileRefusal>`: name rule; `default` refused; a `name` key inside the profile removed; `profile_errors(profile, name, false)`; then `match_conflicts` over the stored profiles minus `name`, in name order, with the new one last, worded `two profiles match <conflict>`. `matchConflicts` names the earlier owner first (`<pattern>: <earlier> and <later>`), so this order fixes the wording, and `profilePutErrors` in TS uses the same order;
    - `remove(&mut self, name: &str) -> Result<(), ProfileRefusal>`;
    - `listing(&self) -> Value`: the default and the imported, sorted by name, each `{name, …}` without `comment` — the page's copy (`bundleOf`), so a seeded store lists exactly `fixture.profiles`.
  - `enum ProfileRefusal { Invalid(Vec<String>), BuiltIn, NotFound }` (thiserror). Wordings: name rule `<name>: name: letters, digits and - only, at most 64 characters`; built in `default: the default profile is built in`.
  - `fixtures/profile-cases.json`: `[{name, profiles, put: {name, profile}, errors}]`; `profiles` is the stored imported list, `errors` the expected reasons sorted (both runners compare sorted lists; `[]` = accepted). Cases at least: `accepts-acme`, `unknown-field`, `chase-via-unknown`, `chase-needs-skill`, `hand-off-needs-track`, `match-not-a-repo`, `hours-bad-window`, `cherry-pick-bad-pattern`, `name-key-ignored`, `not-an-object`, `replace-self-no-conflict`, `conflict-names-both`, `default-is-built-in`, `name-uppercase`, `name-with-space`, `name-with-dot`, `name-65-chars`. Profiles in cases are `scripts/fixtures/profiles/acme.json`/`globex.json` and edits of them. `cherry-pick-bad-pattern` uses a pattern invalid in both dialects (`(`), since `workflows.js` and `profilePutErrors` check with JS `RegExp` and the engine with `regex`. The lookbehind refusal is tested in Rust only.
  - TS: `isProfileName(name: string): boolean`, `profileNameOf(fileName: string): string` (strips a trailing `.json` in any case, lower-cases), and `profilePutErrors(stored: readonly Profile[], name: string, profile: unknown): string[]` in `workflows.ts` — the same rules, for `FixtureTransport`.
- [ ] **Step 1: Write the failing tests:** Rust `profile::cases_from_fixtures` (every case of `profile-cases.json`), `profile::default_profile_parses_and_is_valid`, `profile::listing_strips_comment_and_sorts_by_name`, `profile::stored_default_entry_is_dropped`, `profile::remove_default_is_built_in`, `profile::remove_unknown_is_not_found`, `profile::cherry_pick_lookbehind_is_refused`; TS `every profile case gives its errors` and `profileNameOf lower-cases and strips .json` (`ACME.JSON` → `acme`, `acme.profile.json` → `acme.profile`); root `fixtures/fixtures.test.js` `each profile case's stored profiles are sorted by name` and `profile cases whose name is valid agree with src/workflows.js` (for those cases, with `name` stripped from `put.profile`, `errors` equals sorted `profileErrors`, plus `two profiles match …` from `matchConflicts([...profiles, { name: put.name, ...put.profile }])`, in that order).
- [ ] **Step 2:** They fail. Implement; they pass; the Rust gates pass (`regex` checked through context7).
- [ ] **Step 3:** Commit `feat(engine): workflow profile rules and the shared profile cases`.

### Task 16: `profile.put` and `profile.remove` frames

**Skills:** `jarvis-app`, `rust-best-practices`, `domain-driven-design`, `implementing-domain-driven-design`, `tauri-v2` (the shell test), `vitest`.

**Files:**
- Modify: `engine/src/protocol/request.rs`, `engine/src/store/mod.rs`, `engine/src/stdio/actor.rs`, `ui/src/protocol/generated/*` (ts-rs), `ui/src/transport/fixture.ts` and its test
- Test: `engine/tests/serve.rs`, `engine/tests/store.rs`, `shell/tests/relay.rs` (`mod commands`, beside the `send_json` fake engine; Ruling 16c); Modify also `shell/src/engine/supervisor.rs` and `shell/src/bin/stub-engine.rs` (`req_of`, Ruling 16b), `engine/src/store/mod.rs` (`StoreError::Invalid` prints its text alone, Ruling 16a)

**Interfaces:**
- Consumes: Task 15's `ProfileBook`, `ProfileRefusal`.
- Produces:
  - `Request::ProfilePut { req, name: String, #[ts(type = "unknown")] profile: Value }` (`profile.put`) and `Request::ProfileRemove { req, name: String }` (`profile.remove`). Names travel as strings so the refusal can word a bad one.
  - `Store::put_profile(&mut self, name: &str, profile: Value) -> Result<Commit, StoreError>` and `Store::remove_profile(&mut self, name: &str) -> Result<Commit, StoreError>`: `Invalid` carries the reasons joined with `\n`; `BuiltIn` → `Invalid`; `NotFound` → `NotFound`. A put commits even when it replaces; a remove commits. `Store::seed` builds the book from `fixture.profiles` (non-default entries imported; a test asserts the fixture's `default` equals the embedded one without `comment`). `Snapshot.profiles = book.listing()`.
  - `FixtureTransport` handles both frames with `profilePutErrors` and the same codes and message joining. After a put or a remove, its snapshot's `profiles` are sorted by name and carry no `comment`, as `listing()` does.
  - The shell forwards the variants through `send_json` (it parses into `Request`); `req_of` in the supervisor and the stub engine names every request type, so it gains both (Ruling 16b); one test pins the forwarded `ProfilePut`.
  - An `invalid` reply's message is the reasons alone, joined with `\n`: `StoreError::Invalid` prints `{0}` without an `invalid: ` prefix (the reply's `code` says it; Ruling 16a), and a test pins the lines equal the reasons verbatim.
- [ ] **Step 1: Write the failing tests:**
  - `serve::profile_put_survives_restart` (put `globex` from `scripts/fixtures/profiles/globex.json` into an empty data folder, EOF, start again on the same folder, `hello` → the snapshot lists `default` and `globex`);
  - `serve::profile_put_invalid_lists_every_reason` (insta YAML of the reply);
  - `serve::profile_put_existing_name_replaces`;
  - `serve::profile_remove_default_is_invalid`, `serve::profile_remove_unknown_is_not_found`;
  - `store::seed_imports_non_default_fixture_profiles`, `store::schema_1_store_with_default_entry_opens`;
  - `commands::engine_send_forwards_profile_put`;
  - TS `fixture profile.put commits, replies, and lists the profile`, `fixture profiles after a put are sorted by name and carry no comment`, `fixture profile.put refusal carries every reason`.
- [ ] **Step 2:** They fail. Implement; they pass; ts-rs output committed (`git diff --exit-code ui/src/protocol/generated` clean after `cargo test`); the gates pass.
- [ ] **Step 3:** Commit `feat(engine): profile.put and profile.remove`.

### Task 17: The Profiles section

**Skills:** `jarvis-app`, `vercel-composition-patterns`, `tailwind-css`, `vercel-react-best-practices`, `vitest`, `playwright-cli`.

**Files:**
- Create: the primitive `ui/src/components/ui/ConfirmDialog.tsx` and its test (plus its README line); `ui/src/components/ProfilesSection.tsx`, `ui/src/hooks/useProfileImport.ts`, their tests, `ui/e2e/profiles.spec.ts`, `e2e-app/specs/profiles.e2e.mjs`
- Modify: `ui/src/components/ui/{FilePicker,Dialog}.tsx` and their tests and README rows (`FilePicker.Button`, Ruling 17a; `Dialog.Body`, Ruling 17b), `ui/src/components/{App,Header,SettingsDialog}.tsx`, `ui/parity/app-only.ts`, `e2e-app/scenarios.mjs`, `ui/src/dev.ts` + `ui/scripts/check-dist.mjs` only if a new dev hook is needed (then add its name to `MARKERS`)

**Interfaces:**
- Consumes: `Pane`, `Button`, a chip primitive per old shape (Ruling 6a), `Banner`, `Label`, `ConfirmDialog`, `FilePicker`; `workflows.ts` (`profilesOf`, `profileSummary`, `profileNameOf`, `DEFAULT_PROFILE`); `store.send`; `SettingsDialog`'s `sections` slot.
- Produces:
  - The primitive `ConfirmDialog({ open, title, confirmLabel, onConfirm, onCancel, returnFocus })`: the explicit variant of `Dialog` for a yes or no question.
  - `const MAX_PROFILE_BYTES = 256 * 1024`; `useProfileImport({ profiles, send }): { pick(file: File): Promise<void>; pending: { name: string; profile: unknown } | null; confirmReplace(): Promise<void>; cancel(): void; reasons: string[] }`. Order: size (`<file> is over 256 KiB`) → `text()` with a leading BOM removed → `JSON.parse` (`<file> is not JSON: <message>`; an empty file is `<file> is empty`) → `profileNameOf` → if the name is listed (and not `default`), ask with a `ConfirmDialog` `Replace the profile <name>?` (Replace) → `profile.put` → on `invalid`, `reasons = message.split("\n")`.
  - `ProfilesSection({ profiles, send })` in `[data-part=profiles]`: one `Pane`-based row per profile (not the expand/fold `ListRow`: a profile row has no detail), with its name, its match patterns (`fallback` for the default), its `profileSummary`, a `built in` chip for the default and `Remove` (a `ConfirmDialog` `Remove the profile <name>?`) for the others; `Import profile…` (a `FilePicker` with `accept=".json,application/json"`, its input marked `data-part="profile-file"`, the same input in the browser and in the Tauri window — see decision below); the refusal reasons as a list in a red `Banner`. A `not_found` on Remove shows nothing (the snapshot already lacks it).
  - **The picker decision:** `<input type=file>`, not `tauri-plugin-dialog`. The input opens the OS picker in WKWebView and WebView2 (verified in Task 18), hands the webview the file's bytes with no path leaving it, and needs no plugin, capability, command or CSP change; attachments (Task 10) already depend on it. The dialog plugin returns a path, which then needs `fs` scope or a new read command — two layers for the same result.
  - **Settings on the start screen:** the old page hides Settings on the start view, but the Profiles section must be reachable before a first run (the start screen's prediction is where profiles matter). The app shows Settings on the start view; `APP_ONLY` gains `[data-view="start"] [data-testid="settings"]` ("Profiles must be reachable before the first run") and `[data-part="profiles"]` ("the Profiles section is new in the app (§3 amendment)").
- [ ] **Step 1: Write the failing tests:**
  - Vitest browser: `ConfirmDialog confirms on its button and cancels on Escape`; `ProfilesSection lists default, acme and globex with their summaries, and default has no Remove`; `Remove asks first and sends profile.remove`; `an import of a new name sends profile.put and lists it`; `ACME.JSON asks before replacing acme` (Review Focus 2); `an invalid profile shows each engine reason`; Review Focus 1: `an empty file, a non-JSON file, a 256 KiB + 1 byte file each show their reason and send nothing`, `a BOM is ignored`, `a JSON array comes back as not an object`. Review Focus 2: `my profile.json, acme.profile.json and default.json each show the engine's reason`. The UI does not check names itself: a bad name goes to the engine as `profile.put` and comes back `invalid`, and the UI shows the reason.
  - `ui/e2e/profiles.spec.ts`: one test, `removing and importing globex changes the start screen's prediction`, with two `test.step`s on one `?fixture=start` page (`FixtureTransport` is rebuilt on every page load, and the `hud` and `consoleProblems` fixtures are test-scoped):
    - step `removing globex makes the start screen predict default`: Settings → Remove `globex` → type `globex-inc/portal#1` into `[data-part=start-line]` → `wf-globex-inc/portal` reads `globex-inc/portal → default`;
    - step `importing globex.json makes the start screen predict globex`: then import `scripts/fixtures/profiles/globex.json` → the same row reads `globex-inc/portal → globex`.
  - `e2e-app/specs/profiles.e2e.mjs`, scenario `profiles: { engineArgs: "" }` (no `--seed`: an empty store is the first-run path, and a seed would wipe the import on restart): `imports globex on the start screen, lists it after the engine is killed and restarted, predicts with it, and removes it; default has no Remove`. The file is handed to the hidden input in `browser.execute` with a `DataTransfer` holding a `File` of the fixture's text (no OS dialog under WebDriver). If WebKitGTK refuses `input.files = dataTransfer.files`, the fallback is W3C Element Send Keys on the input (`$("[data-part=profile-file]").setValue(<absolute path of scripts/fixtures/profiles/globex.json>)`).
- [ ] **Step 2:** They fail. Implement; they pass. `parity` stays green (app-only nodes hidden).
- [ ] **Step 3:** `npm --prefix ui run check`, `e2e`, `parity`, `check:dist`, root `npm test`, the Rust gates and `e2e-app` (CI) pass. Commit `feat(ui): import, list and remove workflow profiles` (done-when 5).

### Task 18 [HUMAN + agent]: Plan B acceptance on the Mac

**Skills:** `jarvis-app`, `playwright-cli`.

**Files:** Create `docs/plans/2026-10-31-native-app-1a-acceptance-b.md`.

**Interfaces:**
- Consumes: the green CI run on the last commit, the dispatched Mac bundles, and the tests of Tasks 1–17 it cites.
- Produces: none (the acceptance file only).

- [ ] **Step 1 (agent):** The per-push CI jobs are green on the last commit. Run `workflow_dispatch` with `debug: true` and with `debug: false`; hand the user the Mac dmgs. To show a fixture state on the installed debug build, seed its data folder once as Plan A's Task 17 Step 1 says (`--seed fixtures/<name>.json`, stdin closed).
- [ ] **Step 2 (agent): Automated (cite the test; not checked by hand again).** List in the acceptance file, saying they run on Linux (Chromium for `ui/e2e` and `ui/parity`, WebKitGTK for `e2e-app`): done-when 2 by `npm --prefix ui run parity` and `check-names.mjs`; done-when 5 by `ui/e2e/profiles.spec.ts`, `e2e-app/specs/profiles.e2e.mjs` and the `serve::profile_*` tests; links by `ui/e2e/links.spec.ts`.
- [ ] **Step 3 (user, Mac): Manual (no driver reaches these).** Each line's outcome goes into the acceptance file.
  - **Webview (§3 Parity 5):** each of the six fixture states, and the add, attach and settings dialogs, look as in Chromium in the WKWebView window.
  - **Motion by eye:** a cell flip, a card entering, a row folding, the core step on a new wake, the gate draw and crawl; with Reduce Motion on, all still.
  - **Audio without a gesture** (spec claim): with Engage stored on, quit and relaunch, then Simulate a question before any click. If the voice plays, the first-gesture unlock can go (write the finding; removing it is a follow-up commit). WebView2: phase 4.
  - **File picker:** Import profile… and the paperclip open the macOS open panel; dropping a file from Finder on an answer field attaches it (`dragDropEnabled: false`); Cmd+V of a screenshot attaches it.
  - **Profiles:** import `scripts/fixtures/profiles/globex.json`, quit and relaunch: still listed; the start screen predicts with it; Remove removes it; default has no Remove; an edited file with `"chase": {"via": "fax"}` shows the engine's reasons.
  - **CSP:** in the debug build's Web Inspector console, no CSP violation while opening each dialog, showing an image attachment (`blob:`) and the start screen (React's `style` prop under `style-src 'self'`).
  - **Links:** a PR badge opens in the default browser, not in the window (Plan A carry).
  - **Tray icon:** the menu-bar icon is the one-colour reactor ring, and it follows the light and the dark menu bar (switch the macOS appearance).
- [ ] **Step 4:** Commit `docs(app): plan B acceptance`.

### Task 19: Semantic tokens (added 2026-11-01, Ruling 19a)

**Skills:** `jarvis-app`, `design-system-patterns`, `tailwind-css`, `vercel-composition-patterns`, `vitest`, `domain-driven-design` (`ui/src/model/`).

**Why:** the user asked (2026-11-01) to "make sure we are using proper tokens for these type of things, so it's easy to switch colors/spacings by just modifying the tokens". The house rule is the Tokens section of `.claude/rules/ui-components.md`.

**Files:**
- Modify: `ui/src/index.css` (`@theme`); the recipes and components that read a palette colour or repeat a pixel value; `ui/src/model/hud.ts` and the other model files that return colour names (`classColour`, `workerColour`, `"gold"`, `"cyan"` …), with their tests; `ui/scripts/check-classes.mjs` or the ESLint guard; `ui/src/components/ui/README.md`; `History.tsx:68` (its inline focus ring, final re-review N1).

**Interfaces:**
- Produces:
  - `@theme` in three layers, with every value unchanged:
    - primitives: today's palette and scales, named by what they are;
    - semantic tokens: meanings, e.g. `--color-state-question`, `--color-state-permission`, `--color-state-blocked`, `--color-state-merged`, `--color-state-review`, `--color-surface-panel`, `--color-text-muted`, `--color-danger`;
    - component tokens: only where a primitive needs its own lever.
  - The model returns a closed set of semantic tones (`type Tone = "question" | "permission" | …`), never colour names. One map from tone to semantic utility lives in `ui/src/components/ui/`.
  - Recurring pixel values (gaps, paddings, font sizes, letter spacing, radii) become spacing, size or text tokens; a one-off stays a utility.
  - A guard that fails `npm --prefix ui run check`:
    - a palette utility (`text-gold`, `bg-cyan`, `border-red` …) or an arbitrary colour (`[#…]`, `rgb(`) outside `ui/src/index.css` and the tone map;
    - a palette colour name returned from `ui/src/model/`.
- [ ] **Step 1:** Inventory first. List every colour and every recurring pixel value with its uses, and propose the semantic token names. Report NEEDS_CONTEXT with the proposed list before changing code.
- [ ] **Step 2:** Write the guard's test (RED: it fails on today's code), then move components and the model to semantic tokens until it passes.
- [ ] **Step 3:** `parity` 76/76 with no capture changed: the proof that no value moved. Also `check`, `e2e`, `check:dist` and the root `npm test`. Commit `refactor(ui): semantic tokens`.
