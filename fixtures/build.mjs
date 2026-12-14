#!/usr/bin/env node
// Writes the eight fixture states, `fixtures/<name>.json`, from the samples of `fixtures/samples/`.
//
//   node fixtures/build.mjs
//
// Each state is `{now, hud: {workspace, items, questions}, inbox: [{id, ...doc}]}` with every time absolute,
// derived from the pinned `NOW`: the output never depends on the clock, so a second run changes nothing. The
// engine's `--seed` and the UI's `FixtureTransport` read these files.
import { readFileSync, writeFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

const NOW = "2026-10-30T10:00:00.000Z";
const NOW_MS = Date.parse(NOW);
const MINUTE = 60 * 1000;

const readJson = (url) => JSON.parse(readFileSync(new URL(url, import.meta.url), "utf8"));
const sample = (name) => readJson(`./samples/${name}.json`);
const hudLines = readJson("./hud-lines.json");
const iso = (offsetMs) => new Date(NOW_MS + offsetMs).toISOString();

// The batch every state's Items are in: `run`, the batch a store of schema 7 held, so the start card is `run-1`.
const batch = { ...sample("batch"), id: "run", name: "My iteration in acme/6", beganAt: NOW_MS - 30 * MINUTE };

// When the first launch ended (user-flow P5, D1): a day before `NOW` in every state, so each opens on the HUD, not on the
// first launch's Machines screen (the parity spec takes it out to photograph that screen).
const SETUP_PASSED = iso(-24 * 60 * MINUTE);

/** The workspace of one batch in `state` (`open`, or `closed`), with the account's usage `agent` (none: left out). */
function workspaceOf({ state = "open", repos = batch.repos, agent = null } = {}) {
    return {
        batches: { run: { ...batch, state, repos } },
        looseBeganAt: null,
        paused: null,
        ...(agent && { usage: agent }),
        setupPassed: SETUP_PASSED,
    };
}
const item = sample("item");
const request = sample("inbox-request");
const command = sample("inbox-command");

// The three PR states of the gate ring: waits on review, red check and conflict, checks running.
const PR_STATES = {
    107: { review: "REVIEW_REQUIRED", gates: ["ok", "ok", "wait", "ok"], wait: { owner: "reviewer", who: "reviewer-a", text: "reviewer-a approves the head" } },
    106: {
        review: "REVIEW_REQUIRED",
        gates: ["conflict", "red", "stale", "na"],
        wait: { owner: "jarvis", who: null, text: "Jarvis fixes the conflict and e2e-chromium" },
    },
    110: { review: "APPROVED", gates: ["ok", "run", "ok", "ok"], wait: { owner: "ci", who: null, text: "Checks are running" } },
};

// A gate's word for a boolean of the PR states above and the sample: true is `ok`, false the gate's failing word.
const FAILED_WORDS = ["conflict", "red", "wait", "differs"];

/** A PR's four gate words, from its booleans or its words; a gate with neither is `na`. */
const gateWordsOf = (pr) => FAILED_WORDS.map((failed, index) => {
    const gate = pr.gates?.[index] ?? "na";
    return gate === true ? "ok" : gate === false ? failed : gate;
});

// acme-demo-103 keeps the booleans of an item written before the gate words: the compatibility path.
const BOOLEAN_GATES_ITEM = "acme-demo-103";

function buildItems() {
    const items = {
        "acme-demo-101": item,
        "acme-demo-102": {
            ...item,
            n: 102,
            title: "Show the run duration in the list",
            class: "todo",
            tldr: "The run list does not show how long a run took. The issue asks for a duration column.",
            worker: null,
            pr: null,
            next: "",
        },
        [BOOLEAN_GATES_ITEM]: {
            ...item,
            n: 103,
            title: "Fix the date format in the run header",
            class: "done",
            tldr: "The run header shows the date in the wrong format. The issue asks for the ISO date.",
            worker: null,
            pr: { number: 118, review: "APPROVED", gates: [true, true, true, true] },
            next: "",
        },
        ...Object.fromEntries(
            [
                [104, "Retry the failed export of large runs", "in-review", { state: "blocked", port: null }],
                [105, "Add keyboard shortcuts to the run list", "todo", { state: "working", port: 3105, host: "This machine" }],
                [106, "Show the solver version in the run header", "in-review", null],
                [107, "Fix the empty state of the model list", "in-review", null],
                [108, "Rename the export menu items", "done", null],
                [109, "Remove the old CSV export endpoint", "skipped", null],
                [110, "Split the run settings page", "in-review", null],
                [111, "Fix the date picker in Safari", "blocked", null],
                [112, "Move the help link to the footer", "done", null],
            ].map(([n, title, itemClass, worker]) => [
                `acme-demo-${n}`,
                {
                    ...item,
                    n,
                    title,
                    class: itemClass,
                    tldr: `${title}.`,
                    worker,
                    pr: ["in-review", "done"].includes(itemClass)
                        ? { ...item.pr, number: n + 100, ...(PR_STATES[n] ?? { gates: [true, true, itemClass === "done", true], wait: undefined }) }
                        : null,
                    next: "",
                    history: {},
                },
            ]),
        ),
    };
    for (const [id, entry] of Object.entries(items)) {
        // Every Item is in the batch (user-flow P3, D4: its cell carries the batch's mark); a copy, so the sample
        // the other states spread stays loose.
        const placed = { ...entry, batch: batch.id };
        items[id] = placed;
        if (placed.pr && id !== BOOLEAN_GATES_ITEM) {
            placed.pr = { ...placed.pr, gates: gateWordsOf(placed.pr) };
        }
    }
    return items;
}

function buildQuestions() {
    return {
        // A worker's change waits on manual QA before its PR (docs/hud-contract.md, Manual QA).
        "acme-demo-105-1": { ...sample("question-qa"), item: "acme-demo-105", env: { ...sample("question-qa").env, url: "http://localhost:3105/runs" } },
        "acme-demo-101-1": sample("question-choice"),
        "acme-demo-101-2": sample("question-confirm"),
        "acme-demo-101-3": sample("question-text"),
        // The first item's worker on a permission prompt: its own card, before the questions.
        "acme-demo-101-5": {
            ...sample("question-permission"),
            item: "acme-demo-101",
            agent: "gh-101",
            cwd: "/home/me/Repositories/demo/.claude/worktrees/gh-101",
        },
    };
}

/** An inbox element: the doc with its id, `<ms>-<kind>-<tag>`, the ms being the doc's own `at`. */
function inboxEntry(doc, tag) {
    return { id: `${Date.parse(doc.at)}-${doc.kind}-${tag}`, ...doc };
}

function buildInbox() {
    return [
        inboxEntry({ ...command, at: iso(-25 * MINUTE) }, "seed"),
        inboxEntry({ ...request, type: "text", repo: null, text: "Show the run duration in the export file", at: iso(-14 * MINUTE) }, "seed"),
        inboxEntry(
            {
                ...request,
                repo: "acme/other",
                text: "acme/other#77",
                at: iso(-12 * MINUTE),
                doneAt: iso(-10 * MINUTE),
                note: "No clone of acme/other on this machine.",
            },
            "other",
        ),
    ];
}

// The account's usage windows (`workspace.usage`). The default is 64% and 38% used; hot puts both windows past
// 80%; reset has the 5-hour window reset since the snapshot. `agent-none` leaves it out.
function buildAgent(mode) {
    return {
        model: "Opus 5.5",
        modelId: "claude-opus-5-5",
        effort: "high",
        fiveHour: { usedPercentage: mode === "hot" ? 92 : 64, resetsAt: iso(mode === "reset" ? -5 * MINUTE : 110 * MINUTE) },
        sevenDay: { usedPercentage: mode === "hot" ? 85 : 38, resetsAt: iso(4.9 * 24 * 60 * MINUTE) },
        at: iso(-2 * MINUTE),
    };
}

function working({ batchState = "open", agent = buildAgent("default") } = {}) {
    return {
        now: NOW,
        hud: {
            workspace: workspaceOf({ state: batchState, agent }),
            items: buildItems(),
            questions: buildQuestions(),
        },
        inbox: buildInbox(),
    };
}

/**
 * The working batch closed, as Ruling R16 leaves it (P3 Task 6 fix I3): the closed batch keeps only its ended Items
 * (103, 108, 109, 112: out of the hive), and every other Item left it, loose (a running one goes on as loose work).
 */
function stopped() {
    const state = working({ batchState: "closed" });
    const ENDED = ["acme-demo-103", "acme-demo-108", "acme-demo-109", "acme-demo-112"];
    state.hud.items = Object.fromEntries(
        Object.entries(state.hud.items).map(([id, item]) => {
            if (ENDED.includes(id)) {
                return [id, item];
            }
            const { batch: _closed, ...loose } = item;
            return [id, loose];
        }),
    );
    return state;
}

/**
 * The working state with acme-demo-102's Worker starting (improvements item 15, Ruling I-4): the engine sent its start
 * to this machine (P3 Task 7 names it then), and its row has not shown, so the Worker is `working` and the snapshot
 * says its start is in flight (`itemViews[id].startInFlight`, Ruling R14).
 */
function starting() {
    const state = working();
    const items = state.hud.items;
    items["acme-demo-102"] = { ...items["acme-demo-102"], worker: { state: "working", port: 3102, host: HERE }, next: "" };
    state.startsInFlight = ["acme-demo-102"];
    return state;
}

/**
 * The working state with the workspace paused five minutes ago (D6, board 6.6): the agents at work finish their
 * step, and the open cards still ask.
 */
function paused() {
    const state = working();
    state.hud.workspace.paused = { at: iso(-5 * MINUTE) };
    return state;
}

/** The working state with no open card (board 5.1's header): agents work and nothing waits on the user, so WORKING. */
function quiet() {
    const state = working();
    state.hud.questions = {};
    state.inbox = state.inbox.filter((entry) => entry.kind !== "answer" && entry.kind !== "dismiss" && entry.kind !== "approval");
    return state;
}

// The parity state's hosts: the Worker of #112 runs on `Build box`, which the parity spec sets `unreachable`.
const HERE = "This machine";
const BUILD_BOX = "Build box";

/** An Item of the parity state: `acme/demo` unless `repo` says so, no PR, no Worker, no history. */
function parityItem(n, title, itemClass, extra = {}) {
    const { repo = "acme/demo", ...rest } = extra;
    return [
        `${repo.replace("/", "-")}-${n}`,
        { ...item, n, repo, title, class: itemClass, tldr: `${title}.`, worker: null, pr: null, next: "", history: {}, ...rest },
    ];
}

/** A PR of the parity state: its four gate words and whose move it waits on (none: the key is left out). */
function parityPr(number, review, gates, wait) {
    return { number, review, gates, ...(wait && { wait }) };
}

/** A Worker of the parity state, on `host` (none: its start has not landed). */
const workerOn = (host, extra = {}) => ({ state: "working", port: null, ...(host && { host }), ...extra });

// The step strips of the parity state (user-flow P2 Task 14, board 5.14): the engine's `domain::step_strip` fills them
// in a snapshot, so a fixture carries them beside `hud`. Each strip is the 16 steps of spec §6.2 in order.
const STEP_ORDER = ["issue", "rate", "start", "claim", "design", "plan", "workspace", "implement", "checks", "review", "qa", "publish", "follow", "merge", "afterMerge", "cleanUp"];

const STEP_NUMBER = { issue: "1", rate: "2", start: "3", claim: "4", design: "4b", plan: "5", workspace: "6", implement: "7", checks: "8", review: "9", qa: "10", publish: "11", follow: "12", merge: "13", afterMerge: "14", cleanUp: "15" };

/**
 * An Item's strip at `step`: the steps before it done (the design step skipped: off in the feature flow), `step` itself
 * `mark`, those after it `next`; `marks` sets single steps over that. `since` is how long the Item has been on `step`.
 */
function stepStrip(step, { mark = "current", marks = {}, minutes, agent = null, model = null, machine = null }) {
    const at = STEP_ORDER.indexOf(step);
    return {
        marks: STEP_ORDER.map((name, index) => ({ key: name, number: STEP_NUMBER[name], mark: marks[name] ?? (index === at ? mark : name === "design" && index < at ? "skipped" : index < at ? "done" : "next") })),
        current: { step, agent, model, machine, since: iso(-minutes * MINUTE) },
    };
}

/** The steps still to come that will ask the user on Feature (Ruling R46): Manual QA and Merge. */
const WILL_ASK = { qa: "asks", merge: "asks" };

/** History lines `minutes` before `NOW`, in the engine's words. */
const historyOf = (...lines) => Object.fromEntries(lines.map(([minutes, line]) => [String(NOW_MS - minutes * MINUTE), line]));

/**
 * acme/api's setup card (user-flow P1 Task 12, boards 3.5 and P1-A), asked at `askedAt`, as the engine asks it
 * (`setup_card::card`): no tests found, so Checks is empty and the card offers a test setup; Install, the PR template
 * and the reviewers found in a file, the dev server proposed by the setup call and no board (the merge method a
 * `repoSetup` doc set while the read ran is the flows' since user-flow P4). The rows board 3.5 does not draw are at
 * their defaults, as the sample has them.
 */
function setupCard(askedAt) {
    const base = sample("question-choice-setup");
    const rows = {
        install: { value: "npm ci", source: "found", file: "package-lock.json" },
        checks: { value: [], source: "empty" },
        parts: { value: [], source: "empty" },
        devServer: { value: { command: "npm run dev", port: 3000, workerPorts: 3010, startTimeoutSecs: 30 }, source: "proposed" },
        prTemplate: { value: ".github/pull_request_template.md", source: "found", file: ".github/pull_request_template.md" },
        reviewers: { value: { kind: "codeowners" }, source: "found", file: "CODEOWNERS" },
    };
    return {
        ...base,
        repo: "acme/api",
        question: "How Jarvis works in acme/api",
        evidence: "found in .github/pull_request_template.md, CODEOWNERS, package-lock.json; no tests found",
        setup: {
            ...base.setup,
            repo: "acme/api",
            rows: base.setup.rows.map((row) => {
                const { file: _file, ...plain } = row;
                const set = rows[row.name];
                return set === undefined ? plain : { name: row.name, ...set };
            }),
            noTests: true,
        },
        askedAt,
    };
}

/**
 * A Setup layer that sets no row: each row null (`RepoSetup`), but the Tie (`machines`, user-flow P5) and the PR text
 * rows (`prTitlePattern`, `prTextChecks`, issue #32; `prFooter`, issue #130), the branch name pattern (`branchPattern`, issue #89) and the QA
 * readiness check (`qaReady`, issue #84) and the QA server rows (`serverEnv`, `qaPort`, issue #83) and the production preview (`previewServer`, issue #85), which a layer leaves
 * out when it does not set them.
 */
const LEFT_OUT_ROWS = new Set(["machines", "prTitlePattern", "prTextChecks", "prFooter", "branchPattern", "qaReady", "serverEnv", "qaPort", "previewServer"]);
const NO_ROWS = Object.fromEntries(
    Object.keys(readJson("./repo-setup.json").defaults)
        .filter((row) => !LEFT_OUT_ROWS.has(row))
        .map((row) => [row, null]),
);

/** A step change that sets nothing (`StepPatch`, every field null: the layer below). */
const NO_PATCH = { on: null, decides: null, model: null, instructions: null, prompt: null, runWhen: null, ifFails: null, options: null };

/** Board 3.6's Feature marks besides step 9: Plan on opus, Implement on the rating's model with Your instructions, Manual QA set here. */
/** Board 3.6's own step (user-flow P4 Task 14, D13, D14): a command after implement, `7a`, its `Yours` chip violet. */
const BOARD_3_6_OWN = {
    id: "o1",
    point: "afterImplement",
    kind: { kind: "command", command: "pnpm audit --prod" },
    name: "Audit",
    settings: { on: true, decides: "automatic", model: null, instructions: null, prompt: null, runWhen: { kind: "always" }, ifFails: "stop", options: { kind: "checks", fixRounds: 3 } },
};

/**
 * Step 9's full prompt set here (the pick S2-A's sample): its editable text only; Your instructions are their own value
 * (Ruling R6), which the editor shows read only after the text.
 */
const BOARD_3_6_REVIEW_PROMPT = [
    "Look for bugs, security holes, data loss, missing or wrong tests,",
    "and code that does not do what the issue asks. Give each finding one",
    "severity: Critical, Important or Minor. Name the file and the line in",
    "the new code. Do not report a point that a formatter or a linter fixes.",
    "",
    "In acme/site, every new route under src/api/ needs a test in tests/api/.",
].join("\n");

const BOARD_3_6_STEPS = {
    plan: { ...NO_PATCH, model: { kind: "cell", step: "c3/high" } },
    implement: { ...NO_PATCH, model: { kind: "fromRating" }, instructions: "Use the rules in docs/clean-code.md." },
    qa: { ...NO_PATCH, ifFails: "askMe" },
};

/**
 * My defaults (user-flow P4 Task 13, board 3.11): a taken `myDefaults` doc whose allow list holds two commands, which
 * acme/site's Permissions tab marks MY DEFAULT (D16), and the highest model at opus, high.
 */
const MY_DEFAULTS_DOC = {
    id: `${NOW_MS - 50 * MINUTE}-myDefaults`,
    kind: "myDefaults",
    allowList: [
        { text: "pnpm install", match: "exact", granted: true, source: "setHere" },
        { text: "pnpm lint", match: "exact", granted: true, source: "setHere" },
    ],
    workerCeiling: "c3/high",
    at: iso(-50 * MINUTE),
    doneAt: iso(-50 * MINUTE),
    note: null,
};

/**
 * acme/site (user-flow P1 Task 14, boards 3.11 and P1-T-B): connected and confirmed, not in the Run. Its proposal
 * found the install in the lock file and the checks in the CI file, and the setup call proposed the dev server; a
 * taken `repoSetup` doc set the files to copy and the allow list, and a taken `flows` doc the review (SET HERE).
 * Settings' Setup tab shows each source.
 */
const SITE = {
    entry: {
        state: "confirmed",
        proposal: {
            setup: { ...NO_ROWS, install: "pnpm install", checks: ["pnpm lint", "pnpm test"], devServer: { command: "pnpm dev", port: 3000, workerPorts: 3010, startTimeoutSecs: 30 } },
            sources: {
                install: { kind: "found", file: "pnpm-lock.yaml" },
                checks: { kind: "found", file: ".github/workflows/ci.yml" },
                devServer: { kind: "proposed" },
            },
            noTests: false,
        },
        connectedAt: iso(-60 * MINUTE),
    },
    doc: {
        id: `${NOW_MS - 30 * MINUTE}-repoSetup-site`,
        kind: "repoSetup",
        repo: "acme/site",
        rows: {
            ...NO_ROWS,
            filesToCopy: [".env.local"],
            // The Permissions tab (board 3.11, user-flow P2 Task 13): commands the user allowed (SET HERE), one a card's
            // setup proposal left unticked; the mode stays Safe auto (DEFAULT). Each entry names its source (Ruling R10).
            allowList: [
                { text: "pnpm install", match: "exact", granted: true, source: "setHere" },
                { text: "pnpm lint", match: "exact", granted: true, source: "setHere" },
                { text: "pnpm test", match: "prefix", granted: true, source: "setHere" },
                { text: "pnpm exec playwright test", match: "exact", granted: false, source: "proposed" },
                // A runner in an exact entry grants that one command (Ruling R7); a prefix that names one is refused
                // by the store, so a seeded store cannot hold it (the tab's mark for it is a unit test's).
                { text: "npx vitest run", match: "exact", granted: true, source: "setHere" },
            ],
        },
        at: iso(-30 * MINUTE),
        doneAt: iso(-30 * MINUTE),
        note: null,
    },
    // The review step (board 3.6's step 9, P2-D option A), the flows' since user-flow P4: a taken `flows` doc sets it in
    // each code flow (SET HERE): the default Claude reviewer and codex (found on a machine); the PR bot Copilot is not
    // listed, so its row reads OFF; Blocks on and the fix rounds as the default. Feature also sets board 3.6's other
    // marks (user-flow P4 Task 13): step 5 on opus, step 7 on the rating's model, step 9's focus, step 10 Ask me; and
    // (Task 14) its own command step after implement (7a, `Yours`), step 9's full prompt set here and the label rule
    // `bug` → Quick fix, as board 3.6 draws them.
    flows: {
        id: `${NOW_MS - 30 * MINUTE}-flows-site`,
        kind: "flows",
        repo: "acme/site",
        layer: {
            shared: null,
            flows: {
                ...Object.fromEntries(
                ["feature", "quick-fix", "quick-task"].map((flow) => [
                    flow,
                    {
                        name: null,
                        kind: null,
                        steps: {
                            ...(flow === "feature" ? BOARD_3_6_STEPS : {}),
                            review: {
                                ...NO_PATCH,
                                ...(flow === "feature" ? { model: { kind: "cell", step: "c3/high" } } : {}),
                                options: {
                                    kind: "review",
                                    reviewers: [
                                        { kind: "claude", class: null, effort: null },
                                        { kind: "command", preset: "codex", argv: ["codex", "exec", "-s", "read-only", "--ephemeral", "--skip-git-repo-check", "-"] },
                                    ],
                                    blocksOn: ["critical", "important"],
                                    fixRounds: 2,
                                    focus: flow === "feature" ? "Correctness, tests, and the plan's Done-when" : null,
                                },
                                ...(flow === "feature" ? { prompt: BOARD_3_6_REVIEW_PROMPT, instructions: "Use the rules in docs/clean-code.md." } : {}),
                            },
                        },
                        own: flow === "feature" ? [BOARD_3_6_OWN] : null,
                    },
                ]),
                ),
                f1: { name: "Docs only", kind: "code", steps: {}, own: null },
            },
            // A user flow a label rule names (Ruling R5): its Delete flow is refused with the rule's words.
            labelRules: [
                { label: "bug", flow: "quick-fix" },
                { label: "docs", flow: "f1" },
            ],
            deleted: [],
        },
        at: iso(-30 * MINUTE),
        doneAt: iso(-30 * MINUTE),
        note: null,
    },
};

/** acme/demo's allow list, a taken `repoSetup` doc (SET HERE): the pane under each permission card lists it (P2 Task 12). */
const ALLOW_DOC = {
    id: `${NOW_MS - 40 * MINUTE}-repoSetup-demo`,
    kind: "repoSetup",
    repo: "acme/demo",
    rows: {
        ...NO_ROWS,
        allowList: [
            { text: "pnpm install", match: "exact", granted: true, source: "setHere" },
            { text: "pnpm lint", match: "exact", granted: true, source: "setHere" },
            { text: "pnpm test", match: "prefix", granted: true, source: "setHere" },
        ],
    },
    at: iso(-40 * MINUTE),
    doneAt: iso(-40 * MINUTE),
    note: null,
};

/** The usage rules (board 5.16, P3 Task 17): the week's ask rule off, the hold rule at its default; a taken `settings` doc. */
const USAGE_RULES_DOC = {
    id: `${NOW_MS - 50 * MINUTE}-settings-rules`,
    kind: "settings",
    usageRules: { askAbove: null, holdAbove: 95, holdNewAbove: 80 },
    at: iso(-50 * MINUTE),
    doneAt: iso(-50 * MINUTE),
    note: null,
};

/** A folder of the parity state's worktrees: invented paths, under `/home/user`. */
const worktreeOf = (repo, name) => `/home/user/src/${repo}/.claude/worktrees/${name}`;

/**
 * Board 3.13's resource panel (bounded resources, Task 14): what the sweep found on each machine (the snapshot's
 * `resources`), in the board's shapes on the parity state's Items: this machine with a thing in each group, a kept
 * worktree and a leftover; `build-box` read, with one kept worktree and no Docker; `nas` unknown since yesterday.
 */
function parityResources() {
    const readAt = iso(-19 * MINUTE);
    return [
        {
            kind: "known",
            host: HERE,
            readAt,
            sessions: [
                { item: "acme-demo-12", name: "gh-12", state: "working" },
                { item: "acme-demo-116", name: "gh-116", state: "working" },
            ],
            worktrees: [
                { item: "acme-demo-12", name: "gh-12", path: worktreeOf("demo", "gh-12"), mb: 1400 },
                { item: "acme-demo-116", name: "gh-116", path: worktreeOf("demo", "gh-116"), mb: 900 },
                { item: "acme-demo-206", name: "gh-206", path: worktreeOf("demo", "gh-206"), mb: 2300, keptDays: 16 },
            ],
            ports: [
                { port: 5173, kind: "devServer", item: "acme-demo-116" },
                { port: 5180, kind: "qaServer", item: "acme-demo-12" },
            ],
            processes: [
                { item: "acme-demo-116", name: "gh-116", pid: 48211, program: "node" },
                { item: "acme-demo-12", name: "gh-12", pid: 48390, program: "npm" },
            ],
            docker: "read",
            containers: [{ item: "acme-demo-12", name: "gh-12", container: "demo-db-1", image: "postgres", state: "running" }],
            unnamed: [
                { kind: "worktree", path: worktreeOf("demo", "gh-7"), mb: 600 },
                { kind: "session", name: "gh-7", state: "stopped" },
            ],
            leftovers: [
                { item: "acme-demo-108", name: "gh-108", repo: "acme/demo", endedDays: 2, path: worktreeOf("demo", "gh-108"), worktreeRead: true, mb: 800, sessions: [], stages: [], processes: [], containers: [] },
            ],
        },
        {
            kind: "known",
            host: "build-box",
            readAt,
            sessions: [],
            worktrees: [{ item: "acme-api-31", name: "gh-31", path: worktreeOf("api", "gh-31"), mb: 3100, keptDays: 21 }],
            ports: [],
            processes: [],
            docker: "absent",
            containers: [],
            unnamed: [],
            leftovers: [],
        },
        { kind: "unknown", host: "nas", lastRead: iso(-(16 * 60 - 2) * MINUTE) },
    ];
}

/**
 * The parity state (user-flow MVP plan, Task 13): one Item per state of board 0.1, in the board's order, and the
 * Questions that make its asks; `ui/e2e/parity.spec.ts` photographs each cell and card. MACHINE DOWN needs the
 * spec's hosts (`Build box` unreachable): a fixture lists no hosts.
 */
function parity() {
    const allOk = ["ok", "ok", "ok", "ok"];
    const items = Object.fromEntries([
        parityItem(110, "Archive old orders", "todo"),
        parityItem(104, "Format the order dates", "todo", { worker: workerOn(HERE) }),
        parityItem(15, "Fix the login redirect", "todo", { worker: workerOn(HERE, { port: 3115 }) }),
        // The other permission cards of board 5.10 (user-flow P2 Task 12): a held glob write (no rule, no Always,
        // D12), a held Edit, and a call Jarvis cannot read (Ruling R32).
        parityItem(16, "Clear the build folder", "todo", { worker: workerOn(HERE) }),
        parityItem(17, "Format the CSV header", "todo", { worker: workerOn(HERE) }),
        parityItem(18, "Tidy the release notes", "todo", { worker: workerOn(HERE) }),
        parityItem(102, "Add CSV export", "todo"),
        parityItem(122, "Show the order status in the list", "todo"),
        parityItem(105, "Fix the login loop", "todo", { worker: workerOn(HERE, { port: 3105 }) }),
        parityItem(206, "Retry failed exports", "in-review", { pr: parityPr(120, "APPROVED", allOk) }),
        parityItem(31, "Cache the token", "in-review", { repo: "acme/api", pr: parityPr(58, null, ["ok", "ok", "na", "na"]) }),
        parityItem(32, "Log the token refresh", "in-review", { repo: "acme/api", pr: parityPr(59, null, ["ok", "na", "na", "na"]) }),
        // Two more MERGE? rows for the merge card's QA line (Ruling 2-R22): a plan still open, and one that failed.
        parityItem(207, "Resend the order confirmation", "in-review", { pr: parityPr(125, "APPROVED", allOk) }),
        parityItem(208, "Show the refund status", "in-review", { pr: parityPr(126, "APPROVED", allOk) }),
        parityItem(111, "Fix the date picker in Safari", "todo", {
            worker: { state: "blocked", port: null, host: HERE },
            next: "blocked: the date picker test needs a Safari build",
        }),
        // MACHINE DOWN: its agent ran (its row showed) on `Build box`, which went down.
        parityItem(112, "Move the help link to the footer", "todo", { worker: workerOn(BUILD_BOX) }),
        // MACHINE DOWN · STARTING (D7, P3-D A): Jarvis sent the start to `Build box` (the engine names the machine at
        // dispatch, P3 Task 7), which went down before the agent's row showed (its start in flight, `startsInFlight`),
        // and the engine's `next` says so.
        parityItem(125, "Add a print view of an order", "todo", {
            worker: workerOn(BUILD_BOX),
            next: "Build box went down before the agent started. Jarvis starts it again when the machine is back.",
        }),
        parityItem(12, "Add a search box to the orders list", "todo", { worker: workerOn(HERE, { port: 3112 }) }),
        parityItem(21, "Split the settings page", "todo", { worker: workerOn(HERE, { role: "plan" }) }),
        // WORKING · CHECKS (user-flow P1 Task 13, board 0.1): Jarvis runs the checks of the agent's commit; the engine
        // keeps the Worker blocked meanwhile (its turn ended, its session kept for a fix round).
        parityItem(114, "Add a copy button to the order id", "todo", {
            worker: { state: "blocked", port: 3114, host: HERE },
            step: "checks",
            next: `${hudLines.runsTheChecks}9f8e7d6c5b4a`,
        }),
        // WORKING · PUBLISH (Ruling R47, board 0.1): the checks passed and Jarvis pushes the branch before it opens the
        // PR; the engine keeps the Worker blocked meanwhile, as at the checks.
        parityItem(115, "Show the order total in the footer", "todo", {
            worker: { state: "blocked", port: 3115, host: HERE },
            step: "publish",
            next: hudLines.pushesTheBranch,
        }),
        // WORKING · FIXING before the PR: a failed check's fix round (step 8).
        parityItem(116, "Sort the orders by date", "todo", { worker: workerOn(HERE, { port: 3116 }), step: "fixRound" }),
        // WORKING · FIXING on a PR's fix round, its PR view listing board 6.4's two rounds (user-flow P1 Task 13).
        parityItem(118, "Fix the empty state of the model list", "in-review", {
            worker: workerOn(HERE, { port: 3118 }),
            step: "fixRound",
            pr: {
                ...parityPr(121, "REVIEW_REQUIRED", ["ok", "red", "wait", "na"], { owner: "jarvis", who: null, text: "Jarvis fixes e2e-chromium" }),
                rounds: [
                    { n: 1, cause: "review", by: "reviewer-a", head: "a1b2c3d4e5f6", at: iso(-90 * MINUTE) },
                    // A checks round names its failing Check's command in `by` (Ruling R37), so the line reads "check e2e failed".
                    { n: 2, cause: "checks", by: "e2e", head: "d4e5f6a1b2c3", at: iso(-40 * MINUTE) },
                ],
            },
        }),
        // STARTING: its start is sent to this machine (named at dispatch, P3 Task 7) and its row has not shown.
        parityItem(13, "Rename the export menu items", "todo", { worker: workerOn(HERE) }),
        parityItem(119, "Show the solver version in the header", "in-review", {
            pr: parityPr(122, "REVIEW_REQUIRED", ["ok", "run", "wait", "na"], { owner: "ci", who: null, text: "Checks are running" }),
        }),
        parityItem(120, "Add keyboard shortcuts to the list", "in-review", {
            pr: parityPr(123, "REVIEW_REQUIRED", ["ok", "ok", "wait", "ok"], { owner: "reviewer", who: "reviewer-a", text: "reviewer-a approves the head" }),
        }),
        parityItem(121, "Split the run settings page", "in-review", {
            pr: parityPr(124, "APPROVED", ["ok", "wait", "ok", "na"], { owner: "ci", who: null, text: "CI has not started" }),
        }),
        parityItem(127, "Retry failed exports on release/1", "cherry-pick", {
            pr: parityPr(127, "APPROVED", ["ok", "run", "na", "na"], { owner: "ci", who: null, text: "Checks are running" }),
            history: historyOf([30, "cherry-pick of PR #120 onto release/1"]),
        }),
        parityItem(109, "Remove the old CSV export endpoint", "todo"),
        parityItem(108, "Show the order count in the list", "done", {
            worker: { state: "done", port: null, host: HERE },
            pr: parityPr(115, "APPROVED", allOk),
            history: historyOf([25, "merged"], [24, "moved to Done"], [23, "closed #108"]),
        }),
        parityItem(33, "Add a dark theme to the orders list", "todo", { next: `${hudLines.waitsForAPlaceOn}${HERE}` }),
        parityItem(34, "Translate the order emails", "todo", { next: "waits for the usage window (resets 2026-10-30 14:00)" }),
        // HELD · SETUP (user-flow P1 Task 12, board P1-A): acme/api's Setup waits for its card, so its two Items wait.
        parityItem(35, "Rotate the API keys", "todo", { repo: "acme/api", next: hudLines.waitsForTheSetup }),
        parityItem(36, "Add rate limit headers", "todo", { repo: "acme/api", next: hudLines.waitsForTheSetup }),
        // HELD · NO FREE MACHINE beside #33 (issue #35: a batch has no agents at once of its own, so BATCH FULL went):
        // This machine runs its agents at once, so #39 waits for it too.
        parityItem(39, "Paginate the order export", "todo", { next: `${hudLines.waitsForAPlaceOn}${HERE}` }),
        // Issue #30: a blocked Item that only waits shows HELD with the reason, never BLOCKED: #128's review round waits
        // for a place on this machine (its Worker failed into the round), #129's open work is another person's (In Review,
        // no PR closes it, assigned to reviewer-a).
        parityItem(128, "Round the order totals", "blocked", {
            worker: { state: "failed", port: null, host: HERE },
            step: "review",
            next: `${hudLines.waitsForAPlaceOn}${HERE}`,
        }),
        parityItem(129, "Document the order API", "blocked", {
            next: `${hudLines.waitsOn}reviewer-a: In Review, and its open work is theirs · waits for a PR that closes #129, a close of #129, or a move to In Progress · assigned to reviewer-a · updated 2026-10-28`,
        }),
        parityItem(98, "Show the order total in the list", "done", {
            pr: parityPr(117, "APPROVED", allOk),
            history: historyOf(
                [180, "rated sonnet/high"],
                [170, "worker gh-98 started"],
                [120, "PR #117 opened; review requested from reviewer-a"],
                [18, "merged"],
                [17, "moved to Done"],
                [16, "closed #98"],
                [15, "cleaned up gh-98"],
            ),
        }),
        parityItem(99, "Drop the legacy order view", "skipped"),
        // WORKING · REVIEW (P2 Task 15, board 0.1, Ruling R20): the Review step runs on the agent's commit; the engine
        // keeps the Worker blocked meanwhile (its turn ended), as at the checks and the publish.
        parityItem(123, "Check the order totals", "todo", { worker: { state: "blocked", port: 3123, host: HERE }, step: "review", next: "runs the review at 3f9a2c1d4e5b" }),
        // The plain-word cards (board 5.13): #37 stopped on the highest model, #38 waits for the week's usage. Each
        // Item's cell is QUESTION, its card a gold question with a head word of its own.
        parityItem(37, "Migrate the order table", "blocked"),
        parityItem(38, "Rebuild the order index", "todo", { next: hudLines.waitsForTheWindowCard }),
    ]);

    const asked = (minutes) => iso(-minutes * MINUTE);
    const mergeFacts = sample("question-choice-merge").merge;
    // The card's evidence in the engine's words (`pr_merge::confirm_evidence`).
    const mergeEvidence = ({ head, method, checks, onlyCheck }) =>
        `${checks === 0 ? "No conflict on" : "All checks pass on"} ${head}. Method: ${method}.` +
        `${onlyCheck ? " You are the only check." : ""}${checks === 0 ? " No checks ran." : ""}`;
    const merge = (itemId, number, facts, minutes) => ({
        ...sample("question-choice-merge"),
        item: itemId,
        question: `Merge #${number}?`,
        evidence: mergeEvidence(facts),
        merge: facts,
        askedAt: asked(minutes),
    });
    const api31 = { ...mergeFacts, pr: 58, url: "https://github.com/acme/api/pull/58", head: "b2c3d4e5f6a1", files: 3, additions: 64, deletions: 9, checks: 8, approvedBy: [], onlyCheck: true, qa: { state: "passed", round: 1 } };
    const { qa: _noQa, ...api32 } = { ...mergeFacts, pr: 59, url: "https://github.com/acme/api/pull/59", head: "c3d4e5f6a1b2", files: 1, additions: 6, deletions: 0, checks: 0, approvedBy: [], onlyCheck: true };
    const qaOpen = { ...mergeFacts, pr: 125, url: "https://github.com/acme/demo/pull/125", head: "d4e5f6a1b2c3", files: 4, additions: 96, deletions: 31, checks: 12, qa: { state: "open", round: 1 } };
    const qaFailed = { ...mergeFacts, pr: 126, url: "https://github.com/acme/demo/pull/126", head: "e5f6a1b2c3d4", files: 2, additions: 40, deletions: 5, checks: 12, qa: { state: "failed", round: 2 } };
    // Board 5.2's card with board 5.9's doubt, in the planner's words (about 100 of them), and board 5.3's detail.
    const planQuestion = {
        ...sample("question-plan"),
        card: {
            title: "Add CSV export to the orders list",
            outcome: "The user downloads the filtered orders as a CSV file.",
            approach: "Add an Export button. Stream the rows from the orders query.",
            changes: ["An export endpoint.", "A button on the orders page.", "A CSV formatter."],
            notDoing: ["Excel format.", "Scheduled exports."],
            doneWhen: ["The file has the rows that the filter shows.", "A comma in a field is quoted.", "A list with 0 rows gives a file with headers only."],
            decide: [{ question: "A limit of 50,000 rows?", answers: ["Yes", "No limit"], default: 0 }],
            size: "small",
            risk: "low",
            files: 5,
            fields: ["outcome", "approach", "changes", "notDoing", "doneWhen", "youDecide"],
            wordLimit: 120,
            words: 96,
            review: { kind: "doubt", points: ["The plan never says which columns the CSV keeps. It also does not say what a list with 0 rows gives."] },
            detail: {
                codeMap: [
                    ["orders/routes.ts", "The orders API. The new endpoint goes here."],
                    ["lib/csv.ts", "New. Builds the CSV text."],
                    ["orders/List.tsx", "The orders page. It holds the filter state."],
                ],
                steps: [
                    ["1 orders/routes.ts", "Add GET /orders/export. The list page needs one URL for the file. Test first."],
                    ["2 lib/csv.ts", "Add toCsv(). It quotes commas and keeps the column order. Test first."],
                    ["3 orders/List.tsx", "Add the Export button above the table. Users look for it there."],
                    ["4 orders/List.tsx", "Pass the filter state to the export URL. The file must match the list."],
                    ["5 orders/export.test.ts", "Add the 50,000-row case. It proves the limit holds."],
                ],
                tests: [
                    ["orders/export.test.ts", "exports the filtered rows"],
                    ["lib/csv.test.ts", "quotes a comma in a field"],
                    ["orders/export.test.ts", "gives headers only for 0 rows"],
                ],
                alwaysNever: [
                    ["Always", "Stream the rows. Do not load them all in memory."],
                    ["Always", "Use the filter from the list query."],
                    ["Never", "Change the orders query itself."],
                    ["Never", "Add a new dependency for CSV."],
                ],
                risks: [["Large lists", "A slow export. Mitigation: the 50,000-row limit and streaming."]],
                rejected: [["Client-side", "A client-side export: breaks on large lists."]],
                claims: [],
                findings: [["Minor", "Name the endpoint in the PR body."]],
            },
            overlaps: [],
        },
    };
    // The same card where the reviewer failed twice: the strip says why, and two points wait for the user.
    const planQuestionNoReview = {
        ...planQuestion,
        card: {
            ...planQuestion.card,
            title: "Show the order status in the list",
            outcome: "Each order in the list shows its status as a word.",
            approach: "Read the status from the order and show it in a new column.",
            changes: ["A Status column in the orders table."],
            notDoing: ["No filter by status."],
            doneWhen: ["Each row shows its status."],
            decide: [
                { question: "Where does the column go?", answers: ["After the date", "Last"], default: 0 },
                { question: "How does a status read?", answers: ["As a word", "As a coloured dot", "Both"], default: 0 },
            ],
            files: 2,
            words: 41,
            review: { kind: "noReview", reason: "the reviewer failed twice" },
            detail: { ...planQuestion.card.detail, findings: [] },
        },
    };
    const qa = sample("question-qa");
    const questions = {
        "run-1": {
            ...sample("question-confirm-gate"),
            question: "Start the batch?",
            evidence: "Yes starts these Items, but the rows you leave out; No closes the batch.",
            draft: "1. acme/demo#110 Archive old orders: sonnet/high, standard\n   claude --bg --name gh-110 --worktree gh-110 --model sonnet --effort high --permission-mode auto",
            items: ["acme-demo-110"],
            askedAt: asked(20),
        },
        "acme-demo-104-1": {
            ...sample("question-choice"),
            item: "acme-demo-104",
            question: "Which date format?",
            recommended: "2026-10-30 (ISO)",
            evidence: "The orders list shows dates as 10/30/26; the issue asks for one format everywhere.",
            options: ["2026-10-30 (ISO)", "30 Oct 2026", "The user's locale"],
            askedAt: asked(9),
        },
        // Board 5.10's Bash card: its rule is the exact command, and Always starts with the whole command (D6).
        "acme-demo-15-1": {
            ...sample("question-permission-always"),
            item: "acme-demo-15",
            agent: "gh-15",
            command: "pnpm exec playwright test e2e/login.spec.ts --project=chromium",
            cwd: "/home/me/Repositories/demo/.claude/worktrees/gh-15",
            reason: "Run the login e2e test",
            rule: "Bash(pnpm exec playwright test e2e/login.spec.ts --project=chromium)",
            always: "pnpm exec playwright test e2e/login.spec.ts --project=chromium",
            askedAt: asked(8),
        },
        // A glob write: no rule can pass it, so Allow resumes the agent in safe auto and there is no Always (D12).
        "acme-demo-16-1": {
            ...sample("question-permission"),
            item: "acme-demo-16",
            agent: "gh-16",
            command: "rm -f build/*.tmp",
            cwd: "/home/me/Repositories/demo/.claude/worktrees/gh-16",
            reason: "Remove the temporary files of the last build",
            askedAt: asked(8),
        },
        // A held Edit: the title names the file; entries are commands, so there is no Always (D6). Its `command` is the
        // bare target, the absolute path (Ruling R11).
        "acme-demo-17-1": {
            ...sample("question-permission"),
            item: "acme-demo-17",
            agent: "gh-17",
            tool: "Edit",
            command: "/home/me/Repositories/demo/.claude/worktrees/gh-17/src/export/csv.ts",
            cwd: "/home/me/Repositories/demo/.claude/worktrees/gh-17",
            reason: "Write the header row first",
            rule: "Edit(src/export/csv.ts)",
            always: null,
            askedAt: asked(8),
        },
        // A call Jarvis cannot read (Ruling R32): no tool, no command; its reason is the card's text, Allow and Deny only.
        "acme-demo-18-1": {
            ...sample("question-permission"),
            item: "acme-demo-18",
            agent: "gh-18",
            tool: "",
            command: "",
            cwd: "/home/me/Repositories/demo/.claude/worktrees/gh-18",
            reason: "gh-18 waits on a call Jarvis cannot read. Allow lets this agent run in safe auto until its next step.",
            rule: null,
            always: null,
            askedAt: asked(8),
        },
        // The plan cards of board 5.2 (user-flow P2 Task 11): #102's with a reviewer doubt (board 5.9) and one decide
        // point; #122's, whose reviewer failed twice (no review), with two.
        "acme-demo-102-plan-1": { ...planQuestion, item: "acme-demo-102", askedAt: asked(7) },
        "acme-demo-122-plan-1": { ...planQuestionNoReview, item: "acme-demo-122", askedAt: asked(7) },
        "acme-demo-105-1": {
            ...qa,
            item: "acme-demo-105",
            question: "Test the login loop fix: 2 tests",
            evidence: "Covers the issue's criteria A1 and A2.",
            env: { ...qa.env, url: "http://localhost:3105/login" },
            tests: [
                { ...qa.tests[0], criterion: "A1", title: "A signed-out user lands on the dashboard after login", steps: ["Sign out.", "Open /login and sign in."], expected: "The dashboard shows, with no second login page." },
                { ...qa.tests[1], criterion: "A2", title: "An expired session asks for login once", steps: ["Expire the session cookie.", "Open /orders."], expected: "One login page, then /orders." },
            ],
            askedAt: asked(6),
        },
        "merge-acme-demo-206-a1b2c3d4e5f6": merge("acme-demo-206", 120, mergeFacts, 5),
        "merge-acme-api-31-b2c3d4e5f6a1": merge("acme-api-31", 58, api31, 4),
        "merge-acme-api-32-c3d4e5f6a1b2": merge("acme-api-32", 59, api32, 4),
        "merge-acme-demo-207-d4e5f6a1b2c3": merge("acme-demo-207", 125, qaOpen, 4),
        "merge-acme-demo-208-e5f6a1b2c3d4": merge("acme-demo-208", 126, qaFailed, 4),
        "clean-up-acme-demo-108": { ...sample("question-choice-clean-up"), askedAt: asked(3) },
        "setup-acme--api": setupCard(asked(2)),
        // Board 5.13's two cards, in the engine's words (Task 8): the ceiling card's options and evidence, the window
        // card's `window` (its bar) and its reset time.
        "ceiling-acme-demo-37-1": {
            ...sample("question-choice"),
            item: "acme-demo-37",
            question: "#37 stopped on opus: the migration conflicts with #29. Try once on fable?",
            recommended: "Leave it blocked",
            evidence: 'No agent goes above the highest model without your Yes. "Try once" is for this Item only.',
            options: ["Leave it blocked", "Try once on fable"],
            askedAt: asked(2),
        },
        "usage-acme-demo-38-1": {
            ...sample("question-confirm"),
            item: "acme-demo-38",
            question: "The week is at 85 %. Start #38 on opus anyway?",
            recommended: null,
            draft: null,
            evidence: "resets Wed 07:36",
            options: ["Yes", "No, wait for the reset"],
            window: { span: "7 days", percent: 85 },
            askedAt: asked(1),
        },
    };
    // Board 5.1's batches (D4): iteration 12 (the batch `run`, whose start card is `run-1`), epic #40, a done list
    // (D9: its chip is green; board 6.3: its Items ended, #98 merged and #99 skipped, and none has an open card), and
    // three loose Items.
    const parityBatches = {
        run: { ...batch, name: "iteration 12", mark: "I12", iteration: 12, repos: [...batch.repos, "acme/api"].toSorted() },
        b2: { ...batch, id: "b2", name: "epic #40", mark: "E40", source: { type: "epic", ref: "acme/demo#40" }, iteration: null, beganAt: NOW_MS - 20 * MINUTE },
        b3: { ...batch, id: "b3", name: "fixes list", mark: "LIST", source: { type: "list", refs: ["acme/demo#98", "acme/demo#99"] }, iteration: null, state: "done", beganAt: NOW_MS - 300 * MINUTE, doneAt: iso(-15 * MINUTE) },
    };
    const EPIC = [12, 21, 102, 105, 114, 115, 116, 118, 206];
    const DONE_LIST = [98, 99];
    const LOOSE = [13, 109, 125];
    for (const entry of Object.values(items)) {
        if (LOOSE.includes(entry.n)) {
            continue;
        }
        entry.batch = EPIC.includes(entry.n) ? "b2" : DONE_LIST.includes(entry.n) ? "b3" : "run";
    }
    const workspace = { ...workspaceOf({ agent: buildAgent("default") }), batches: parityBatches };
    return {
        now: NOW,
        hud: {
            workspace,
            items,
            questions,
            // The run line's two Setup words (board 0.1: colour says who acts): acme/api's proposal waits on the
            // user (gold), acme/demo's setup Jarvis is reading (cyan).
            repos: {
                "acme/api": { state: "proposed", proposal: null, connectedAt: iso(-20 * MINUTE) },
                "acme/demo": { state: "reading", proposal: null, connectedAt: iso(-20 * MINUTE) },
                "acme/site": SITE.entry,
            },
        },
        // acme/demo's allow list (board 5.10's pane under a permission card): a taken `repoSetup` doc set it; the usage
        // rules with the week's ask rule off (board 5.16).
        inbox: [MY_DEFAULTS_DOC, SITE.doc, SITE.flows, ALLOW_DOC, USAGE_RULES_DOC],
        // Board 5.14's strips, true to the engine's record (P2 Task 14): #12 at Implement; #102 with its plan card
        // waiting (Plan yours, no agent, model or machine: no Worker runs; Claim reads next while Plan is current, Ruling R9); #111 blocked at Checks (failed);
        // #116 at Review, its fix round on; #118's PR in a review round (a GitHub PR review round is Follow, step 12).
        // #122 and the rest have none: before the start the Item has no step.
        // Board 6.3's facts of each batch's report the fake engine cannot derive from its Items (the engine reads them from
        // the answers, the session logs, the routes and the usage readings, P3 Task 6): epic #40's 21 decisions, 11
        // sessions, 2 escalations, its 5h peak and the week's rise; the fixes list's, with #37's worktree kept.
        reports: {
            b2: { decisions: { starts: 9, plans: 5, qa: 4, merges: 3, medianWaitSecs: 360 }, sessions: 11, escalations: 2, usage: { fiveHour: 71, weekRise: 18 }, leftBehind: [] },
            b3: { decisions: { starts: 1, plans: 0, qa: 1, merges: 1, medianWaitSecs: 240 }, sessions: 3, escalations: 1, usage: { fiveHour: 64, weekRise: 9 }, leftBehind: ["~/worktrees/gh-37"] },
        },
        // Board 3.13: what the sweep found on each machine.
        resources: parityResources(),
        // #13's start is in flight on this machine, D7's #125's on `Build box` (sent, its row not shown).
        startsInFlight: ["acme-demo-13", "acme-demo-125"],
        // Issue #102: the agents poll read the sessions of the WORKING cells: #21's planner sits idle (its turn ended at the
        // usage limit, its session alive: IDLE), the other three run a turn, so 3 agents run of the 3 places.
        sessions: { "acme-demo-12": "busy", "acme-demo-21": "idle", "acme-demo-116": "busy", "acme-demo-118": "busy" },
        strips: {
            // A step still to come that will ask the user is `asks` (Ruling R46): Manual QA and Merge, as board 5.14 draws them.
            "acme-demo-12": stepStrip("implement", { marks: WILL_ASK, agent: "gh-12", model: "sonnet", machine: HERE, minutes: 14 }),
            "acme-demo-102": stepStrip("plan", { mark: "yours", marks: { claim: "next", ...WILL_ASK }, minutes: 9 }),
            "acme-demo-111": stepStrip("checks", { mark: "failed", marks: WILL_ASK, agent: "gh-111", model: "sonnet", machine: HERE, minutes: 6 }),
            "acme-demo-116": stepStrip("review", { marks: WILL_ASK, agent: "gh-116", model: "sonnet", machine: HERE, minutes: 3 }),
            // Issue #30: #128 waits for a place for its review round: the step is current, not failed.
            "acme-demo-128": stepStrip("review", { marks: WILL_ASK, agent: "gh-128", model: "sonnet", machine: HERE, minutes: 4 }),
            "acme-demo-118": stepStrip("follow", { marks: { merge: "asks" }, agent: "gh-118", model: "sonnet", machine: HERE, minutes: 22 }),
        },
    };
}

/** Board R.5's Review card head: the full oid the cards are of. */
const REVIEW_HEAD = "4f1c2a9b7e3d4f1c2a9b7e3d4f1c2a9b7e3d4f1c";

/**
 * The Review desk (board R.5): the parity state with an open Reviews batch `b7` and three review items, each with its
 * open Review card: a Dependabot bump whose checks fail (Take over proposed), a teammate's PR (Approve, with a draft for
 * a change request) and a failed read. Its own state, not parity's: an open Reviews batch changes the chips, the hive
 * counts and New batch's sources that boards 0.1, 4.3, 5.1 and 6.3 photograph. `?fixture=reviews`, then the Reviews chip.
 */
function reviews() {
    const state = parity();
    const cards = [
        { repo: "acme/api", n: 482, title: "Bump spring-boot from 3.4 to 3.5", author: "dependabot[bot]", size: { files: 6, additions: 41, deletions: 12 }, checks: { pass: 10, fail: 2, pending: 0, skipping: 0, cancel: 0 }, read: { summary: "A minor bump. Two tests fail because 3.5 removes a deprecated mapper option. The fix is small, but the bot cannot make it.", risk: "medium", proposed: "approve" }, answers: ["approve", "requestChanges", "comment", "takeOver"], proposed: "takeOver" },
        { repo: "acme/engine-core", n: 324, title: "Add a timeout to the example runner", author: "teammate-a", size: { files: 4, additions: 64, deletions: 8 }, checks: { pass: 6, fail: 0, pending: 0, skipping: 0, cancel: 0 }, read: { summary: "Adds a timeout option. The default keeps today's behaviour.", risk: "low", proposed: "approve", draft: "Please stop the child process when the timeout ends, and add a test for the timeout path." }, answers: ["approve", "requestChanges", "comment"], proposed: "approve" },
        { repo: "acme/api", n: 497, title: "Validate the import header", author: "teammate-a", size: { files: 7, additions: 120, deletions: 30 }, checks: { pass: 8, fail: 0, pending: 0, skipping: 0, cancel: 0 }, read: { summary: "", risk: "medium", error: "the model call timed out" }, answers: ["approve", "requestChanges", "comment"], proposed: null },
    ];
    const asked = "2026-10-30T09:55:00.000Z";
    const id = ({ repo, n }) => `${repo.replace("/", "-")}-${n}`;
    state.hud.workspace.batches.b7 = { id: "b7", name: "Reviews", mark: "R", source: { type: "reviews" }, iteration: null, state: "open", newItems: "ask", repos: ["acme/api", "acme/engine-core"], beganAt: Date.parse("2026-10-30T09:40:00.000Z") };
    for (const card of cards) {
        state.hud.items[id(card)] = {
            n: card.n,
            repo: card.repo,
            title: card.title,
            type: "Feature",
            source: "board",
            class: "in-review",
            flow: "review-request",
            tldr: `${card.title}.`,
            worker: null,
            pr: null,
            next: "",
            history: {},
            batch: "b7",
            requestedReview: { author: card.author, authorIsBot: card.author.endsWith("[bot]"), createdAt: "2026-10-30T08:40:00.000Z", head: REVIEW_HEAD, base: "main", draft: false, headInFork: false },
        };
        state.hud.questions[`review-${id(card)}-${REVIEW_HEAD.slice(0, 12)}`] = {
            kind: "review",
            item: id(card),
            repo: card.repo,
            head: REVIEW_HEAD,
            author: card.author,
            size: card.size,
            checks: card.checks,
            read: { head: REVIEW_HEAD, ...card.read, at: "2026-10-30T09:50:00.000Z" },
            answers: card.answers,
            proposed: card.proposed,
            askedAt: asked,
        };
    }
    return state;
}

/** The fixture states by name; `fixtures/fixtures.test.js` checks each file against them. */
export const STATES = {
    working: working(),
    stopped: stopped(),
    paused: paused(),
    "working-quiet": quiet(),
    // A fresh workspace: no batch, no Item, no Question, no inbox doc (the main screen with nothing on it).
    empty: { now: NOW, hud: { workspace: { batches: {}, looseBeganAt: null, paused: null, setupPassed: SETUP_PASSED }, items: {}, questions: {} }, inbox: [] },
    "agent-none": working({ agent: null }),
    "agent-hot": working({ agent: buildAgent("hot") }),
    "agent-reset": working({ agent: buildAgent("reset") }),
    starting: starting(),
    parity: parity(),
    reviews: reviews(),
};

// Written only when run as a script, so the test can import the states without touching the files.
if (import.meta.url === pathToFileURL(process.argv[1] ?? "").href) {
    for (const [name, state] of Object.entries(STATES)) {
        writeFileSync(new URL(`./${name}.json`, import.meta.url), `${JSON.stringify(state, null, 2)}\n`);
    }
}
