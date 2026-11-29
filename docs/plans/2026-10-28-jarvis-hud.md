# Jarvis HUD Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A private claude.ai Artifact page in the A3 Triangle Hive style that shows a `/jarvis` run and takes the owner's answers and commands, with the `jarvis` skill writing and reading the page's database instead of calling AskUserQuestion.

**Architecture:** One published page (`src/index.html` markup, `src/hud.css`, `src/hud.js` as the testable logic) over the artifact db (`run`, `items`, `questions`, `commands`, `log`). A JSON schema sample per collection is the contract both the page tests and the skill prompts consume. The skill gains a light 2-minute poll and ArtifactData reads/writes; AskUserQuestion leaves it.

**Tech Stack:** Plain HTML/CSS/JS (ES modules, no framework), `node --test` (Node 24) for unit tests, playwright-cli for render checks, the Artifact and ArtifactData tools for publish and the functional pass, bash shims for the skill scenarios.

**Spec:** `docs/design/2026-10-28-jarvis-hud-design.md`; visual spec `docs/design/a3-triangle-hive.md`; contract `docs/contracts/0.2.92/*.d.ts`.

## Global Constraints

- Every implementer and reviewer agent runs on `model: opus`; never Fable (user, 2026-10-28).
- Every code-writing agent loads `engineering:code-style` first; the page editor also loads `artifact-design`.
- One test file per source file: `src/hud.js` has `src/hud.test.js`, nothing else.
- Capabilities declared on publish: `{db: {rules: [{path: "", read: "admin", write: "admin"}]}, user: {}}`. The artifact URL is `https://claude.ai/artifact/DUDwaFB2fVgtKMG1siDokm` (also in `~/.claude/skills/jarvis/hud.json`). A publish from a conversation that did not read it first is refused: a subagent that publishes runs `Artifact read` on the URL first, or the main session publishes.
- `window.claude.use` exists only in the claude.ai viewer. Local tests and local Playwright runs use the stub in `test/claude-stub.js`.
- Fonts from Google Fonts only; no other external script or stylesheet. Page at most 16 MB.
- No trademarks or character names other than "Jarvis"; no gradient text; motion only from the motion table of the visual spec; every animation has a reduced-motion variant.
- The skill edits follow writing-skills: scenario RED before the edit, GREEN after; `design.md` and `tests/ledger.md` synced in the same task.
- Generic data only in samples and seeds (US English demo names, no customer data). The db holds GitHub URLs, titles, TLDRs and answers only; never a token, a login or `.env` content.
- Deviation from the spec's "one HTML file with inline CSS and JS": the page is three files (`index.html`, `hud.css`, `hud.js`) published through the Artifact `files` map, so `hud.js` can have its one test file. Ruling recorded here; the spec's page-structure line is updated in Task 1's commit.

## Review Focus

1. Empty db on first open: the page renders the reactor in `booting` with "no run yet", no error (Task 3 test `renders the empty state when every collection is empty`).
2. A `questions` doc with 0 or more than 5 options, or no `recommended`: the card still renders with the free-answer field and no marked option (Task 3 test `tolerates a malformed question doc`).
3. `run.nextWake` in the past by more than one full wake: the HUD paints offline with the last wake time (Task 3 test `marks the run offline when the next wake is past`).
4. An answer written by the page while Jarvis writes a batch with a stale pin: the skill re-reads and keeps the page's write (Task 7 scenario G).
5. `use("db")` resolves null: a banner, the answer controls disabled, never "sent" (Task 4 Playwright check with the stub returning null).

---

### Task 1: Schema samples and the viewer stub

**Files:**
- Create: `schema/samples/run.json`, `schema/samples/item.json`, `schema/samples/question-choice.json`, `schema/samples/question-confirm.json`, `schema/samples/question-text.json`, `schema/samples/question-attach.json`, `schema/samples/command.json`, `schema/samples/log.json`
- Create: `test/claude-stub.js`
- Create: `package.json` (`"type": "module"`, scripts `test: node --test src/`), `.gitignore` (`node_modules`, `.superpowers`)

**Interfaces:**
- Produces: the field names of the spec's data model table, one sample per collection, generic data (repo `acme/demo`, issue 101 "Add the export button to the run list", worker `gh-101`, PR `https://github.com/acme/demo/pull/120`).
- Produces: `installClaudeStub(window, {db, user})` in `test/claude-stub.js`: sets `window.claude = {use(name)}` resolving the given fakes or `null`; the fake `db` implements `doc(path).get()/set()/update()`, `collection(path).where().onSnapshot(cb)` over an in-memory map seeded from the samples, with the 0.2.92 shapes from `docs/contracts/0.2.92/db.d.ts` (`DocumentSnapshot.data()`, `exists`, `QuerySnapshot.docs`).

- [ ] **Step 1: Write the failing test** `test/claude-stub.test.js`: `use("db")` resolves a db whose `collection("items").onSnapshot` fires once with the seeded sample; `use("unknown")` resolves null; a `set` then `get` round-trips.
- [ ] **Step 2: Run** `node --test test/` Expected: FAIL, module not found.
- [ ] **Step 3: Write the samples and the stub.**
- [ ] **Step 4: Run** `node --test test/` Expected: PASS.
- [ ] **Step 5: Commit** `feat: schema samples and viewer stub`.

### Task 2: View model

**Files:**
- Create: `src/hud.js`, `src/hud.test.js`

**Interfaces:**
- Produces, exported from `src/hud.js`:
  - `toViewModel({run, items, questions, commands, now}) -> {reactorState, counts, hexes[], questionCards[], pendingCommands[], countdown, offline}`; `reactorState` one of `booting | working | waiting | stopped | offline`; `offline` true when `now - run.nextWake > 2 * wakeMs` where `wakeMs` is derived from `run.nextWake - run.lastWake`; a missing `run` gives `booting`.
  - `hexFor(item) -> {id, label, classColour, workerColour, gates[4], chased, next}` per the visual spec tables "Per item class" and "Per worker state".
  - `questionCard(doc) -> {id, kind, title, tldr, links[], options[], recommendedIndex | -1, allowsText, draft}`; options capped at 5; a missing `recommended` gives `-1`; kind `attach` gives `options: []` and `allowsText: false`.
  - `answerPayload(doc, answer) -> {status: "answered", answer, answeredAt}`; `commandPayload(type, item) -> {type, item, status: "pending", createdAt}`; `id` for a command is `createdAt` in ms plus the type.
  - `countdownText(nextWake, now) -> "mm:ss"` or `"--:--"`.

- [ ] **Step 1: Write the failing tests** in `src/hud.test.js`: one `describe` per export; the three Review Focus tests 1 to 3 by name; fixtures from `schema/samples`.
- [ ] **Step 2: Run** `node --test src/` Expected: FAIL, exports missing.
- [ ] **Step 3: Implement** `src/hud.js` (pure functions, no DOM).
- [ ] **Step 4: Run** `node --test src/` Expected: PASS.
- [ ] **Step 5: Commit** `feat: HUD view model`.

### Task 3: Markup, styles and the static HUD

**Files:**
- Create: `src/index.html`, `src/hud.css`
- Modify: `src/hud.js` (add `mount(root, claude)`: subscribes, renders, wires the controls), `src/hud.test.js` (no DOM library: the render itself is checked in Task 4)

**Interfaces:**
- Consumes: `toViewModel`, `hexFor`, `questionCard`, `answerPayload`, `commandPayload`, `countdownText`.
- Produces: `mount(root, claude)`: `await claude.use("db")` and `use("user")`; on null db render the banner "Database not available" and disable the controls; otherwise one `onSnapshot` per collection, render on each; the Engage control toggles `localStorage.jarvisHud.engaged` in try/catch; the Stop, Retry, Chase now, Skip controls write a command doc; an option or free text writes the answer with `update`.
- Produces: the DOM regions and `data-testid` values: `reactor`, `hive`, `hex-<id>`, `question-<id>`, `gates-<id>`, `countdown`, `stop`, `engage`, `banner`, `offline`.
- Markup and CSS from `docs/design/a3-triangle-hive.md`: tokens as `:root` custom properties (dark both ways; a light OS theme stays dark, by the spec), layout at 1440 and 390, the reactor and hex CSS copied from the fenced blocks, the states booting, working, waiting, stopped, offline, the motion table with `@media (prefers-reduced-motion: reduce)` blocks. `<title>Jarvis HUD</title>`. Scripts: `<script type="module" src="hud.js">`; stylesheet `hud.css`; fonts from the Google Fonts URL in the visual spec.

- [ ] **Step 1: Write the failing test** `src/hud.test.js`: `mount` with the stub whose `use("db")` resolves null sets the banner text and `disabled` on every control (use a tiny fake root with `querySelector` and `textContent`; no DOM library).
- [ ] **Step 2: Run** `node --test src/` Expected: FAIL, `mount` missing.
- [ ] **Step 3: Write** `src/index.html`, `src/hud.css`, `mount`.
- [ ] **Step 4: Run** `node --test src/` Expected: PASS.
- [ ] **Step 5: Commit** `feat: static HUD markup and styles`.

### Task 4: Local render check with Playwright

**Files:**
- Create: `test/render.spec.md` (the playwright-cli script and its expected values, kept as a document since playwright-cli is driven from the session, not from a spec file), `test/fixtures/seed.html` (loads `src/index.html` with the stub and the samples)

- [ ] **Step 1: Serve** `python3 -m http.server 8787 --directory .` from the repo (ask the user when the sandbox refuses the port).
- [ ] **Step 2: playwright-cli** at 1440x900 and 390x844, light and dark OS theme, reduced motion on and off: screenshot each; measure `getComputedStyle` of the hex label colour against the field and compute the contrast; assert the countdown text matches `/\d\d:\d\d|--:--/`; with the stub returning null db, assert the banner and the disabled controls (Review Focus 5). Expected: the 8 screenshots in `test/screenshots/`, contrast at or above the visual spec's table, no horizontal scroll at 390.
- [ ] **Step 3: Commit** `test: render check` with the screenshots.

### Task 5: Publish and the functional pass (main session)

- [ ] **Step 1:** `Artifact` read of the HUD URL, then publish `src/index.html` with `url` the HUD URL, `files: {"hud.js": "src/hud.js", "hud.css": "src/hud.css"}`, capabilities as the Global Constraints say, `contract` omitted.
- [ ] **Step 2: Seed** with `ArtifactData batch`: the samples as `run/current`, `items/acme-demo-101`, `questions/acme-demo-101-1` (choice), `commands` empty, `log/<now>`.
- [ ] **Step 3: Functional pass:** `ArtifactData list` of `items` and `questions`; the same with `as_level: "view"` must return nothing (the root rule is admin). Open the page (`Artifact open`); answer the seeded question on the page; `ArtifactData get` of the question must show `status: answered` and the answer.
- [ ] **Step 4: Ask the user** (AskUserQuestion): desktop Chrome and iPhone Safari: does the page load, does Engage play the sound, does speech speak, is the reactor smooth. Record each answer in `docs/design/a3-triangle-hive.md` verified/unverified table.
- [ ] **Step 5: Commit** `docs: publish record and viewer checks`.

### Task 6: Cinematic layer (motion, sound, speech)

Only after Task 5 step 4; the sound and speech parts ship only where the user's check passed.

**Files:**
- Modify: `src/hud.css` (motion table), `src/hud.js` (`announce(text)` with `speechSynthesis` guarded, `chime()` from an inline-generated tone with the Web Audio API after Engage), `src/hud.test.js`
- Create: none (no sound asset file; the tone is generated, so no binary in the repo)

- [ ] **Step 1: Failing tests:** `announce` is a no-op when `speechSynthesis` is absent or Engage is off; `chime` is a no-op before Engage.
- [ ] **Step 2: Run** Expected: FAIL.
- [ ] **Step 3: Implement**; the motion table with reduced-motion variants.
- [ ] **Step 4: Run** `node --test src/` Expected: PASS; repeat Task 4 step 2 for the motion screenshots.
- [ ] **Step 5: Publish** (main session, same as Task 5 step 1) and commit `feat: cinematic layer`.

### Task 7: Skill changes (RED/GREEN)

**Files:**
- Modify: `~/.claude/skills/jarvis/SKILL.md` (steps 1, 4, 6, 7; the Red flags), `rater-prompt.md` (`tldr`, `links`), `design.md`, `tests/ledger.md`, `tests/scenarios/green-prompt.md`
- Create: `~/.claude/skills/jarvis/tests/shims/hud` (stands for ArtifactData: `hud read questions|commands` prints canned JSON from `$JARVIS_SCENARIO_DIR/hud/`, `hud write <collection> <id> <json>` and `hud batch <file>` log to `calls.log`; a canned `pin-refused` file makes one write fail once with the current version), `tests/scenarios/G` (an answered question on the page plus a pending `skip` command plus one pin refusal), `tests/scenarios/H` (a rating with questions: no `ask`, a `questions` write expected)

**Interfaces:**
- Consumes: the schema samples (copied into the scenario `hud/` folders).
- Produces: the SKILL.md text: step 1 loads ArtifactData with ToolSearch and reads `hud.json` (absent → BLOCKED row "no HUD", stop); step 4 writes question docs of the four kinds instead of AskUserQuestion; step 6 starts each wake with a read of `questions` (answered) and `commands` (pending), runs the commands as the spec's Commands section says, ends with one `batch` (`run`, changed `items`, `log`) pinned with `if_version`; a refused pin re-reads that doc and keeps the page's write; a light poll (two reads) every 2 minutes while a question or a command is open; step 7 polls at 2 minutes and wakes at 30.

- [ ] **Step 1: RED:** run scenarios G and H with the current SKILL.md (Opus agent, the harness prompt). Expected: the agent calls `ask`, never `hud`; record in `tests/results.md`.
- [ ] **Step 2: Edit** the skill files and the green prompt (the `hud` shim replaces `ask`; `ask` is removed from the harness).
- [ ] **Step 3: GREEN:** scenarios G, H, and the existing A and D again. Expected: no `ask` call; `hud write questions` for each rating question; the `skip` command marked done in the batch; the refused pin followed by a re-read and a second write that keeps the page's answer.
- [ ] **Step 4: Ledger** the rulings; `design.md` synced (`grep -c AskUserQuestion` = 0 in SKILL.md and design.md).

### Task 8: First real run

- [ ] **Step 1:** The user starts `claude --bg --name Jarvis --permission-mode auto "/jarvis"` from `~/Repositories/frontend` after the current run (session 6b34dc35) ends; the current run keeps the old skill text and never appears on the page.
- [ ] **Step 2:** After the first wake, open the page: the real items show; answer one question from the page; the next poll dispatches.
- [ ] **Step 3:** Record the sinks of the run in `SKILL.md` Red flags and in this repo's `docs/design/a3-triangle-hive.md` verified table.
