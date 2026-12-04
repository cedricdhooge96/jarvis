# Jarvis app, phase 1b: the engine reads, rates and plans

Status: approved 2026-11-01, after a builder check and a Fable review whose findings are folded in. Branch: `feat/native-app`. Follows phase 1a (`2026-10-30-native-app-1a-design.md`, accepted on the Mac on 2026-11-01). Implemented in two plans (Plans, at the end).

"The user" marks a decision the user made in the 1b brainstorm (2026-11-01). "My call" marks a choice the designer made; the user can overturn it at review.

## Why

In phase 1a the engine only stores what the HUD writes. In 1b it starts doing what the `jarvis` skill's start step (`skill/jarvis/start.md`) does today. It reads a scope from GitHub, classifies each Item, rates the work with `claude -p` in each clone, and asks the dispatch gate with the plan. It dispatches no Worker: Workers are phase 2.

Phase 1b also lays two foundations that later phases build on without a rewrite:

- **Hosts** (`Carried into phase 1b: hosts` in the 1a design, issue #12). Every `claude`, `gh` and `git` call runs on a named host.
- **One GitHub client** that handles the rate limits (`Carried into phase 1b: GitHub rate limits`). The six rules there bind this spec.

## Done when

Plan A ends with items 1 (its specs), 2 (Board exact), 3 and 4. Plan B ends with items 1 and 2 in full.

1. Every per-push CI job passes, including a new `e2e-app` spec that runs a whole Run against a fake GitHub and a fake `claude` (Section 6).
2. **Acceptance on this PC, automatic** (the user). An on-demand `e2e-app` spec drives the real app (WebdriverIO and tauri-driver, the existing `e2e-app/` harness) on Linux with the local host. It runs the user's real GitHub project view, which never enters the repository (Section 6).
   - **Board exact** (the user): the Items, their Class, their order, and the Workflow per repository equal what `scripts/board-read.mjs` gives for the same scope, run in the same test, with the same profiles.
   - **Ratings close** (the user): each rated Item has a valid rating (Tier, Track, TLDR, links, Questions within the rater rules). The user judges the TLDRs and Questions by eye. A model gives different output on each run, so Tier and Track may differ from a skill run.
   - The gate Question shows the plan, and answering it stops the Run.
   - Ratings are capped at a few Items to bound the cost (about 77k tokens each).
3. The Hosts section in Settings shows the local host with its probed paths, its login state and its clone folders, and an edited clone folder changes which clones a Run finds.
4. A rate limit from the fake GitHub shows "GitHub rate-limited until hh:mm" on the HUD, keeps the Run's state, and polling resumes after the reset with no second notice (Section 3).

## Goals, non-goals, anti-goals

**Goals:** the start step at parity with `start.md`, sections 1, Requests and 2, up to the dispatch gate; polling while the Run waits at the gate; the host layer; the GitHub client.

**Non-goals (later phases):**

- Dispatch, Workers, relays, permission prompts, the QA gate (phase 2). Answering Yes at the gate starts nothing in 1b.
- PR follow-up, chase, the design check, merge (phase 3). `in-review` Items are classified and rated, as `plan` does, but `pr-facts` is not read.
- The design-proposal Agent for a `design: needed` Item and the hand-off cause Agent (my call: both produce work, so phase 2; specified in Plan 2C of the phase 2 spec). In 1b the plan marks such an Item `design: needed` or `hand-off`, and the gate's draft says so.
- SSH hosts (phase 3b). The host layer is built so that an SSH host is one more launcher.
- The phase 3c improvements (`2026-11-01-native-app-improvements.md`).
- The Windows run-check of the `wsl` host kind (phase 4, with the other Windows acceptance).

**Anti-goals (a failure even if it works):**

- A second code path for any host kind. Local, WSL and SSH differ only in how the helper starts.
- A shell string anywhere. Every call is an argv array, and the user's free text never goes on a command line: prompts go over stdin.
- A retry storm or one Question per failed probe. A rate limit or an offline host is one state, shown once.
- An organisation name in the repository. Tests and fixtures use `acme`, `globex`, `acme-demo` and `reviewer-a`.
- A Node script called by the engine. Phase 3 deletes `scripts/`, so the engine ports what it needs.

## Decisions

| # | Decision | Who |
| --- | --- | --- |
| D1 | WSL becomes a host kind. The controller (engine, store, GitHub poller) always runs natively. The shell's WSL mode is deleted | the user |
| D2 | No dry-run flag. Every Run stops at the dispatch gate. Phase 2 makes the gate's Yes start Workers | the user |
| D3 | Acceptance on this PC with `e2e-app/`. CI uses fakes; a local spec uses the real services, capped | the user |
| D4 | Board exact against `board-read.mjs` in the same test; ratings close | the user |
| D5 | The test scope is a project view | the user |
| D6 | The engine polls the board while the Run waits at the gate. All six rate-limit rules apply in 1b | the user |
| D7 | A changed Item is reclassified. When its text changed, it is rated again, and the gate's plan updates | the user |
| D8 | A Hosts section in Settings. 1b lists the local host; phase 3b adds SSH hosts to the same list | the user |
| D9 | The On Hold board move is done in 1b, as the skill does. It is the only GitHub write in 1b | the user |
| D10 | Requests from the add dialog become Items and are rated in 1b | the user |
| D11 | The engine ports `board-read`, `board-probe`, `clones`, `workflow-resolve` and `rating-entry` to Rust. It never calls a Node script | my call |
| D12 | The local host is a helper process too, the same as WSL and SSH. Rejected: running local calls in-process, which would be a second code path that SSH never exercises | my call |
| D13 | An engine restart resumes the Run from the store | the user |
| D14 | A debug-only write guard turns GitHub writes into log lines. The acceptance run on the real board uses it | the user |
| D15 | A request with no repository: a name match against the clones; none or several, ask "Which repository?" | the user |

## 1. Hosts

### The model

A **Host** is a named place where clones live and where `claude`, `gh` and `git` run. A host is a **launcher** plus the **helper**. The helper is the engine binary started with `jarvis-engine host`, and it speaks JSON lines on stdin and stdout, the same framing as `serve`.

| Kind | Launcher (argv) | In 1b |
| --- | --- | --- |
| `local` | `<this binary> host` | built, run-checked here and on the Mac |
| `wsl` | `wsl.exe -d <distro> --cd <home> --exec <home>/.local/share/jarvis-app/bin/jarvis-engine host` | built, unit- and CI-tested. Run-checked in phase 4 |
| `ssh` | `ssh -o BatchMode=yes -o ServerAliveInterval=15 -o ServerAliveCountMax=3 -o StrictHostKeyChecking=accept-new <alias> <path> host` | phase 3b. 1b names the kind in the type and builds no launcher |

- **The controller** is the `serve` engine, a child of the shell on the machine with the UI. It owns the one store, the one GitHub client and every Run. Hosts keep no state (binding 3).
- **Kill on drop.** The helper exits on stdin EOF, as `serve` does, and its children get the same treatment: a call that is running when the helper's stdin closes is killed. A long call (`claude -p`) is not orphaned when the app quits. SIGTERM does the same as stdin EOF (Ruling B-T3a, Plan B Task 3): TERM to each call's group, the grace, KILL, then exit 0; each call it stopped is answered `error {id, code: "exiting"}`, which the controller reads as the helper's going (the try runs again), not as the call's own exit. A SIGKILL cannot be caught: its calls are orphaned (Ruling B19's accepted cost).
- **Version lock.** The helper answers `hello` with its protocol version and build version. A mismatch is "helper out of date". For `wsl`, the controller then installs the matching Linux build into the distro (the copy-and-rename logic that `shell/src/modes/wsl.rs` has today moves into the engine's `wsl` launcher). It finds the distro's home with `wsl.exe -d <distro> --cd ~ --exec pwd`, which needs no shell string (the 1a code uses `sh -c`). For `ssh`, phase 3b uploads the helper the same way.
- **Connect and back-off.** The controller starts a host's helper on first use and keeps it running. A helper that exits or fails `hello` makes the host `unreachable since hh:mm`. The controller retries after 5 s, 15 s, 60 s, then every 5 minutes. A Run's calls to an unreachable host wait; they never fail the Run.

### Helper protocol

Requests from the controller, and replies from the helper. `id` is the controller's call id.

Phase 2 adds six frames as helper protocol 3 (Section 8 of `2026-11-03-native-app-2-design.md`); the table below is protocol 2.

| Frame | Purpose |
| --- | --- |
| `hello {protocol}` → `{protocol, version, os, arch}` | Version lock |
| `probe {overrides}` → `{claude, gh, git, home, path}` | Each tool's absolute path (or null) and version. `overrides` carries the host's path settings from the store, which win. PATH entries under `/mnt/` are ignored in WSL, as the 1a design says. `path` (helper protocol 2, engine 0.2.0, Ruling B10) lists the PATH folders searched, after that filter; the rating's PATH is built from it, and the HUD's snapshot leaves it out |
| `auth {}` → `{claude: {loggedIn}, gh: {loggedIn, login}}` | `claude auth status` and `gh auth status`, as health probes |
| `clones {roots}` → `{clones: [{repo, path}]}` | The port of `clones.mjs`: a `.git` folder whose `origin` is the repository, at depth 1 or 2 under a root, with the same skip rules |
| `exec {id, argv, cwd, env, envRemove, stdin, timeoutMs}` | Runs one call. `argv[0]` is a tool name (`claude`, `gh`, `git`) that the helper maps to the probed path; no other program runs. `stdin` is bytes (base64) or null |
| → `out {id, stream, base64}` … `exit {id, code, signal}` | Streamed output, then the end. A call longer than `timeoutMs` is killed and reports `timedOut` |
| `cancel {id}` | Kills one call. Helper protocol 2 (Ruling B-T1c): it also ends a pending `probe`, `auth`, `clones` or `token` (its tool runs' groups killed, an `error` with code `cancelled` answers it, and its late result changes nothing); the controller sends it whenever a caller stops waiting, so its auth timeout does |
| `token {}` → `{token}` | `gh auth token`, for the controller's GitHub client. The token is never logged and never written to disk by either side |

- **What the allow-list is, and is not** (my call). Mapping `argv[0]` to the three probed tools keeps a bug in the controller from running some other program. It is not a security boundary: `git -c core.sshCommand=…` or `claude --mcp-config …` can run anything through an allowed name. The real boundary is that the controller builds every argv from fixed text, the user's text goes only on stdin, and the helper runs as the same user. `exec.cwd` must be a clone the helper's own `clones` scan returned, or a folder inside one; anything else is refused.
- **Environment per call.** `exec` carries `env` (variables to set) and `envRemove` (variables to unset), so the controller decides per call what a child sees (Section 3, Rating).
- **Kill on drop needs a process group.** Stdin EOF alone kills only the direct child. The helper starts each `exec` in its own process group (Unix) or job object (Windows) and kills the group on `cancel`, on timeout and on its own exit. Phase 2's Workers must outlive the app, so phase 2 starts `claude --bg` through `exec` with a `detached` option until its claim 1 passes on Linux and macOS (changed by the phase 2 spec, `2026-11-03-native-app-2-design.md`). The `claude agents --json --all` reconcile (binding 3) is phase 2's too.

### Configuration

The store keeps `hosts`: an ordered list of `{name, kind, settings}`, where `settings` holds the `claude` and `gh` path overrides, the clone roots, and for `wsl` the distro.

- **First start.** The engine creates the `local` host named after the machine ("This Mac", "This PC"), with the default clone roots of `clones.mjs` (`~/Repositories`, `~/repos`, `~/code` and the rest). On Windows it also lists the WSL distros (`wsl.exe -l -q` with `WSL_UTF8=1`, skipping `docker-desktop*`, as `detect_modes` does today) and offers each one with `claude` as a host to add.
- **Repository to host.** Each repository maps to `{host, clone}`. The clone scan runs on every host. When two hosts hold a clone of the same repository, the first host in the list wins, and Settings shows the other as unused. A repository with no clone on any host makes its Item `blocked`, "no local clone", where the Class table reaches that row (`done`, `in-review`, `resume` and the rows above it win first, as `board-read.mjs` has it), with the hint "add a clone folder in Settings, Hosts" (the skill's hint names `JARVIS_CLONE_ROOTS`, which the app replaces).
- **The GitHub host.** One host gives the GitHub token: by default the first host whose `gh` is logged in. On a Windows PC whose `gh` lives in WSL, that is the `wsl` host. The GitHub client itself always runs in the controller (binding 4). The user's login (`me` in `classify`) is the GitHub host's `auth` login, not a `gh api user` call.

### What the shell loses (D1)

The shell starts one engine, natively, always. Deleted, with their tests:

- `shell/src/modes/` (the `native | wsl` mode, `settings.json`'s `mode`, `distro`, `enginePath`, `claudePath`, `ghPath`, the WSL engine launch and version copy, `detect_modes`);
- the Setup view and the "not configured" state (`ui/e2e/setup.spec.ts` and its unit tests), since the engine always starts. Hosts are set in Settings;
- the "starting WSL" banner. The host's own state replaces it;
- the store's refusal of a data folder under `/mnt/`, since the store is never inside WSL now.

The Linux musl build stays and ships in the Windows bundle, now as the `wsl` host's helper. The `windows` CI job keeps compiling and testing the `cfg(windows)` code on every push.

Trade-off taken: Windows-side code in 1b that is accepted only in phase 4. Rejected: keeping the engine inside WSL as "the controller's machine". The shell would keep two engine launchers while the engine grows host kinds, and the mode and Setup state machine would stay separate from host state.

## 2. The GitHub client

One client in the controller, over HTTPS to `api.github.com` (REST and GraphQL), with the token from the GitHub host. It replaces every `gh` subprocess of `board-read.mjs` and `board-probe.mjs` (binding 1). The one exception is the On Hold move (D9). My call: it goes through the same client as a GraphQL mutation (`updateProjectV2ItemFieldValue`), not `gh project item-edit`, so its cost is counted too.

- **GraphQL with variables.** Every owner, name, number and filter goes in `variables`, never into the query text. Today's scripts interpolate them into the query string.
- **Headers read on every response:** `x-ratelimit-remaining`, `x-ratelimit-reset`, `x-ratelimit-resource`, `x-ratelimit-used`, `retry-after`, `etag`. GraphQL queries also ask for `rateLimit { cost remaining resetAt }`.
- **Budgets (binding 2).** One budget per resource (`core`, `graphql`) from the last headers. The client keeps a reserve for the Workers and the user's own `gh` use on the same token: 20 % of the limit (1,000 of 5,000), my call. The poll interval comes from the budget, not a fixed step: the client measures each probe's cost (`rateLimit { cost }` for GraphQL, one request for REST) and sets the interval to `max(60 s, (reset − now) × probe cost ÷ (remaining − reserve))`, so the probes alone never reach the reserve before the reset. A probe never spends the last of a budget: at or below the reserve, the poll waits for the reset, and only a scope read the user started and the On Hold move are sent, down to 2 % (100); below that, nothing is sent until the reset.
- **Cheap change detection (binding 3).** Which API per scope:

  | Scope | Read and probe |
  | --- | --- |
  | `project` | GraphQL `ProjectV2.items(query:)`, paged by 100 |
  | `epic`, `list` | GraphQL (the epic tree; the listed issues by alias) |
  | `repo` with a label or milestone | REST `GET /repos/{owner}/{name}/issues?state=open`, with `If-None-Match` |
  | `repo` with a search | GraphQL `search(type: ISSUE)` |

  A REST `304` does not count against the limit (verified). GraphQL has no ETag, so the GraphQL probe is a small query (the items' ids, Status and the `updatedAt` of their content), and only the Items it shows changed are read in full (Section 3, Polling). A 500-item project is five pages per probe; the interval rule above keeps its cost inside the budget.
- **The notifications API, evaluated (binding 3).** It works with the token's `repo` scope, sends `x-poll-interval: 60` and `last-modified`, and answers `304` to `If-Modified-Since` for free (verified). It is rejected as the change feed: it reports only threads the user watches or takes part in (GitHub's documented notification model; not run-checked here), so a board Status change, or an issue in an unwatched repository, never shows in it. The project and issue probes stay the source of truth. Trade-off: the GraphQL points a complete feed would save.
- **Back-off (binding 4).** On a secondary limit (`403` or `429` with `retry-after`, or a body that names the secondary limit), wait `retry-after`; else until `x-ratelimit-reset`; else at least 60 s, doubled per repeat, with ±20 % jitter. On a primary limit (`remaining: 0`), wait until the reset. One request in flight per resource during a back-off.
- **Visible, not fatal (binding 5).** The client's state is `ok`, or `limited {resource, until}`. The snapshot carries it, and the HUD shows "GitHub rate-limited until hh:mm" as a notice. The Run keeps its state; polling resumes by itself after the reset. A failed probe for any other reason (network, a `5xx`) is the state `unreachable {since}`, one notice, and the same back-off. Neither creates a Question.
- **Tested (binding 6)** against a fake GitHub (Section 6).

The HTTP crate is the builder's choice, with a TLS stack that builds for macOS, Windows and Linux musl without a system OpenSSL. Check it with context7 before use.

## 3. The Run

All rules below are ports of `start.md` and the scripts named. Where this spec is silent, the port follows the script.

### Start

1. A `start` inbox doc arrives (the start screen, plus the Max ratings field). The engine checks the scope (`scopeErrors`), writes `run: {id, state: "booting", scope, toggles, …}`, and takes the doc (`doneAt`). A bad scope takes the doc with `note: <reason>` and no Run, as today. `run.id` is new and engine-only (Ordering, below).
   - **A read that fails for good** in steps 2 to 5 (no such view, more than 50 sub-issues, a `404`, no access with this token) commits `run.state: stopped` and sets `note: <reason>` on the start doc, as `board-read failed: <reason>` does today. Only `limited` and `unreachable` wait and retry.
   - `run.state` stays `booting` through the reading and the rating, and becomes `waiting` at the gate. The engine writes `run.lastWake` as the last probe's time, `run.nextWake` as the next probe's (or the rate-limit reset), and `run.agent` as null, since the HUD still reads all three.
2. **Read the scope** (`readScope`): a project with a query or a saved view, an epic and its sub-issues (one level since issue #133: a sub-issue's own sub-issues, which may sit in other repositories, are not read, so the epic holds only its own sub-issues), a repository's open issues with a label, milestone or search, or a list. Same limits as today: 500 project items, 200 repository issues, and 50 sub-issues of the epic (more fails the read).
3. **Read the issues** (`readIssues`, `ISSUE_FIELDS`), batched per repository with GraphQL aliases. A partial GraphQL result keeps the data of the aliases that resolved.
   - **The project fields.** `board-read.mjs` reads `gh project item-list` JSON, where each field is a key: `status`, a key matching `/priority/i`, `estimate`, and `iteration.title`. The engine reads `fieldValues` and maps them the same way: the single-select field named `Status`; the first field whose name matches `/priority/i`; the number or text field named `Estimate`; the iteration field's title. The fake GitHub serves a recorded `gh project item-list` output next to the raw GraphQL of the same board (acme data), and a test pins that both give the same Items.
   - **The rating read.** An Item that will be rated needs more than `ISSUE_FIELDS`: its comments (`comments(first: 100) { author { login } body }`), its parent's body, and the profile's `board.fields`. That read runs once per Item to rate (and for the hash check of a carried rating), and it counts under the GraphQL budget.
4. **Resolve the Workflows** (`resolveAll`) from the store's profiles (the default profile plus the imported ones, 1a), with the start doc's toggles.
5. **Find the clones** on the hosts (Section 1).
6. **Classify** (`classify`, the first matching row of `start.md`'s table) and **order** (`dispatchOrder`).
7. **Carry over ratings** (`reusableRatings`): a rating from the previous Run whose issue text has not changed since (`ratedHash`, Polling), or whose work has started (`in-review`, `resume`, or, from phase 2, a live Worker (changed by the phase 2 spec, `2026-11-03-native-app-2-design.md`)), is kept with its Questions. The previous Run is the store's own `hud` state, not a file. A difference from the script, on purpose: the script compares `updatedAt <= ratedAt`, which a label change breaks.
8. **On Hold** (D9): a `blocked` or `chained` Item with a blocker whose board Status is not the profile's `board.status.hold` moves to that Status, with the history line "moved to On Hold: <why>". The `confirm` "The blockers of #<n> are closed. Continue #<n>?" is asked as `start.md` says.
9. **Commit** the first state (`stateOf`): the Items, the briefs and issue facts of the unrated ones, `run.workflows`, `run.iteration`.
10. **Rate** (below), then **ask the gate**.

### Requests (D10)

Ported from `start.md`, Requests: `issue` and `text` requests, the `choice` "Which repository is this request for?" with the candidate clones, the reject reasons, the accept, the history line "Requested from the HUD hh:mm". A request that arrives while the Run waits at the gate is rated and added to the plan. One change from the skill: the clone candidates come from every host's clone scan.

**A request with no repository** (D15). Today the Opus dispatcher reads the text and judges. The engine uses a fixed rule instead: it looks in the text for each clone's `owner/name`, and then for each clone's `name` and folder name as a whole word, case-insensitive. Exactly one repository matches: the engine uses it. None or several: it asks the `choice`, with the candidates ordered as `start.md` says (the scope's repositories first, then the one with the most Items, at most 5). A pure function in `domain/`, with table tests, including bare names such as `api`, `web` and `docs` that must not match a longer word.

**Answers to the start step's own Questions.** The On Hold `confirm`: Yes makes the Item `todo` and rates it; No makes it `skipped` with `next: "stays On Hold"`, as `start.md` says. Free text that reads yes or no (trimmed, in any case) is that option; other text is taken with the note "answer Yes or No" and changes nothing; an answer to a confirm whose Item the board no longer reads as blocked is `superseded` (Rulings B-F3, B-F5). The "Which repository?" `choice`: the request carries on with that repository and gets its `item` (pinned to version 2, as today); an answer that names no usable clone rejects the request with its `note`.

### Rating

- **Who:** each `todo`, `resume` and `in-review` Item with no carried rating. At most 3 at once across all hosts (today's limit, my call to keep it), in dispatch order.
- **Timeout:** 15 minutes per call (`timeoutMs`). A timeout counts as a failed try.
- **Where:** on the Item's host, with the clone as `cwd` (the rater reads the code). A rating waits while its host is unreachable.
- **How:** one `claude -p` call per Item through the helper's `exec`, model `opus`. The prompt is `rater-prompt.md` filled in, sent on **stdin**, never in argv (verified: `-p` reads stdin). The argv (fixed text only):
  `claude -p --model opus --output-format json --json-schema <rating schema> --no-session-persistence --strict-mcp-config --setting-sources "" --permission-mode dontAsk --tools Read,Grep,Glob --disallowedTools Bash` (`rater_argv` in `engine/src/domain/rating.rs`).
  - **No Bash and no git for the rater** (Ruling B-T2d, Plan B Task 2 review). A "read-only" git allow-list is not read-only: `git ls-remote --upload-pack=<cmd>` and `git grep -O<cmd>` run commands and `--output=` writes files (verified on git 2.53). The rater's tools are `Read`, `Grep` and `Glob` only, `--disallowedTools Bash` stays as depth, and the argv above has no git allow-list. The engine computes `cherryPick` itself (the field's value, the pattern, the branch template, then `git ls-remote --heads origin <branch>` through the helper with a fixed argv) and the `copilot` flag from the Workflow and the Tier (Ruling B-T2e), and gives both to the rater as facts. Cost: the rater does not read git history.
  - **The rater gets the issue from the engine, not from `gh`** (my call). Today the rater reads the issue, its comments, its parent, the project fields and the linked PRs with `gh`. `gh api graphql` carries a mutation in its body, so no tool list can make `gh` read-only. The engine already reads these facts (`ISSUE_FIELDS`, plus the comments and the parent's body), so it puts them in the prompt, on stdin, and the rater has no `gh`. The rater still reads the clone's code (Read, Grep, Glob; no git since Ruling B-T2d). This also keeps the raters' calls out of the token's budget (binding 2). Trade-off: the rater sees only what the engine fetched; it cannot follow a link a comment names. Rejected: `gh` with an allow-list, which a mutation through `gh api` passes.
  - `--tools`, `--allowedTools` and `--disallowedTools` take lists and swallow a following prompt argument (verified). With the prompt on stdin there is none, and a test pins that the argv ends with a flag value, never free text.
  - `dontAsk` denies every call that would prompt (verified: `touch` was denied and listed in `permission_denials`). It is not a strict allow-list: built-in safe commands such as `echo` pass unlisted, so the rater has no shell tool at all and `--disallowedTools Bash` names it as depth (Ruling B-T2d). The result's `permission_denials` are logged.
  - `--no-session-persistence` (my call): a rating leaves no session transcript on the host, since hosts keep no state.
  - `--strict-mcp-config`: a rating loads none of the user's MCP servers; `--setting-sources ""` is the next line's.
  - **No settings file at all** (Ruling B-T2f, Plan B Task 3): `--setting-sources ""`, which `claude` 2.1.316 accepts (an unknown source is refused). The clone's `.claude/settings.json` and `.claude/settings.local.json` are files a repository can ship, and their hooks or `apiKeyHelper` would run commands as the user in a folder `-p` does not ask to trust; the rater needs nothing from either. Claim 3 checks that neither runs under the rater's argv and records what `project,local` did. Rejected: keeping `project,local` until the claim ran, which leaves a repository's own command path open on every rating meanwhile.
  - **The engine's branches** (Ruling B-T2f): `cherryPick` and `resumeBranch` are the engine's. Each candidate (the Workflow's template for `cherryPick`; for `resumeBranch` the head of an open PR linked to the issue, a draft before a ready one) must be a branch name by git's refname rules and not start with `-`; then `git ls-remote --heads origin refs/heads/<branch>` (the ref one argv element) through the helper's `exec` must list a line whose ref is exactly `refs/heads/<branch>`, since `ls-remote` also lists refs that merely end with the pattern. The rater gets both as facts and the entry keeps the engine's values. A check that could not ask `origin` (`ls-remote` exits non-zero for a network or access reason, runs out of time, or the host is unreachable) is "not checked", never "not found" (Ruling B-T3e): the rating goes on with an empty `cherryPick`, and the Item's history says "cherry-pick branch not checked: <reason>".
  - **`gh` has no credentials in a rating** (the structural boundary, since a tool deny-list is a string match that `/usr/bin/gh` or `sh -c` gets past). The rating's `exec` sets `GH_CONFIG_DIR` to an empty folder, unsets `GH_TOKEN` and `GITHUB_TOKEN`, and leaves `gh`'s folder off the PATH. The deny-list stays as a second layer.
  - `-p` runs in an untrusted folder (verified; only `--bg` refuses, which phase 2 handles).
- **Output:** today the rater writes `{out}` with the Write tool. In 1b the rater returns the same object through `--json-schema`, and it lands in the result's `structured_output` (verified). The schema is generated from the engine's `serde` rating type, and the engine validates the result again against the `rater-prompt.md` rules (Tier, Track and design words, at most four Questions with at most three options each). My call: no file on the host. A result that fails validation, or `is_error: true`, is retried once with the reason. A second failure makes the Item `blocked`, "rating failed: <reason>", with no Question. The result's `total_cost_usd` and `usage` go to the log.
- **Which prompt** (my call): the engine embeds its own copy of the rater prompt (`engine/prompts/rater.md`), since the live skill keeps `skill/jarvis/rater-prompt.md` until phase 3. A test fails when the two differ in anything other than the lines this section changes (the output step, the `gh` reading step, the request line), so they stay in step until phase 3 deletes the skill's copy.
- The rater prompt's line "the one file you write is {out}" and its "Write one JSON object to {out}" step change to "return the object as your result".
- **Into the state** (`rating-entry.mjs`): `type`, `tier`, `track`, `tldr`, `links`, `ratedAt`, the history line "rated <tier>, <track>", and one `choice` Question per rating question (`<item id>-<k>`). A Question raises `notify`.
- **A request Item** (`req-<k>`) adds the line "There is no GitHub issue. Rate this text as the issue body: <text>" to the prompt.
- **Cost guard:** `maxRatings` in the start doc caps the ratings of one Run (absent: no cap). My call: the acceptance spec needs it, and it is a useful limit for a user too. It is a new optional field on `start`, with a sample, and a number field "Max ratings" on the start screen beside the worker count, empty by default (an `APP_ONLY` entry; my call: the acceptance spec sets it through the real UI, and a user can too). It counts every `claude -p` rating in the Run: first ratings, re-ratings after a text change, and request Items. An Item the cap leaves unrated stays `todo` with `next: "not rated: the Run's rating cap is reached"`. The gate counts it as settled, and the plan lists it as unrated.
- **Board Status names** (my call): `classify` reads Done, In Progress, In Review and On Hold from the profile's `board.status` where the profile names them, and falls back to today's words. Otherwise a profile with its own hold word would be moved to On Hold again on every Run. For the profiles in use today the result equals `board-read.mjs`.
- **PATH for the rater's own calls** (my call): the rater's Bash calls to `git` inherit the `exec`'s environment. An app started from the Finder or the Dock has a bare PATH, so the controller puts the probed `git` and `claude` folders first on the rating's PATH (not `gh`'s, above). Rejected: reading the login shell's environment, which needs a shell string.

### The gate (D2)

When every rating is in (or blocked), the engine asks `run-<k>`, a `confirm` with `options: ["Yes", "No"]` and the plan as `draft`: the Todo Items in order, with Tier, Track, and `design: needed` or `hand-off` where they apply, then the dispatch line each would get. `run.state` is `waiting`.

- **Answers.** The engine reads each `answer` doc at once, as the 1a design says. An answer to a rating Question is stored for phase 2's worker prompt; the Question is answered. An answer to the gate in 1b stopped the Run (`run.state: stopped`), with the history note "Workers start from phase 2". From phase 2, Yes makes the Run `working` and dispatches, and No stops it with "stopped at the gate" (changed by the phase 2 spec, `2026-11-03-native-app-2-design.md`).
- **Polling while it waits** (D6, below). A change that alters the plan's text asks the gate again with the new draft (a new `run-<k>`; the old one is deleted, as `hud.md` allows for a Question whose subject left). A change that leaves the plan's text the same keeps the open gate Question. A re-asked gate raises no `notify`, so a busy board does not ring on every change; only the first gate of a Run does.
- **Stop.** A `command` doc of type `stop` stops polling and the Run.

### Parked Items: a "clarify" answer (issue #14)

The user (2026-11-02): issue #14 is part of this rework. In a skill run the user chose "clarify" on a rating question and had not written yet; 35 seconds later Jarvis withdrew the questions and moved the Item On Hold on its own guess, with no comment and no blocked-by link, and later runs skipped it. Binding for Plan B, which reads answers:

- **"Clarify" parks the Item.** A Question gets a way to answer "I need to clarify" without picking an option (the shape, e.g. an `answer` doc with `clarify: true` and an optional text, is Plan B's plan to fix, with a sample). The Question's state becomes "waiting for you"; the Item keeps its Class; its Questions stay on the HUD.
- **No GitHub write for a parked Item** until the user sends a message or a new answer for it: no board Status, no issue edit or comment, no rating, no Worker. The poll may still read it.
- **A board change the user did not choose needs a Question first.** The automatic On Hold move stays only for its existing case: a `blocked` or `chained` Item with an open blocker issue (D9, `start.md`'s "blocked goes On Hold"). Any other On Hold Jarvis proposes is a `confirm` that names the blocker issue; its Yes moves the card, adds the comment and the blocked-by link. Without a blocker issue there is no proposal that writes.
- **Acceptance** (from the issue): an engine test, a `clarify` answer then a full tick, no GitHub write for the Item; an engine test, an On Hold proposal without a blocker issue is a Question, never a write; the HUD shows the parked Question as waiting for the user.

The user (2026-11-02): in 1b Jarvis proposes no On Hold of its own; it moves only a `blocked` or `chained` Item with an open blocker (D9). The proposal `confirm` whose Yes adds a comment and a blocked-by link comes in phase 2, with the other GitHub writes (Plan 2C, D25 of the phase 2 spec). 1b keeps the park rule and the "never a write without a blocker" test.

Plan A already holds the third rule's write side (the move needs an open blocker, `domain/hold.rs`); its final fix wave pins it with a test.

### Ordering (the Run and the one actor)

The store's actor is synchronous and the only writer (`engine/src/stdio/actor.rs`). The Run's GitHub reads and `claude -p` calls run elsewhere, as tasks, and send their results to the actor as messages.

- **Results are applied against the live store.** A message carries a result, not a new state. The actor decides its commit when the message arrives, with the store as it is then. So "delete the unanswered rating Questions" (Polling) looks at the answers at commit time, not at the time the read started.
- **Each Run has an id** (`run.id`, set at start). Every task's result carries the id of the Run that started it, and the actor drops a result whose id is not the current Run's. A rating that comes back after a `stop` and a new `start` lands nowhere.
- **An answer to a Question that no longer exists** (a re-asked gate, a deleted rating Question) is taken with `note: "superseded"` and changes nothing.

### Resume after a restart (D13)

The engine can restart in a Run: a crash, a quit and relaunch, or an update. Ratings in flight die with their helper call. On start, an engine whose store holds a Run in `booting` or `waiting` (from phase 2 also `working` (changed by the phase 2 spec, `2026-11-03-native-app-2-design.md`)) resumes it:

1. It runs the start step again on the stored scope and toggles (Start, steps 2 to 9), with the store's own state as the previous Run and the same `run.id`. Every rating whose `ratedHash` still matches carries over with its Questions and answers, so finished work is never repeated.
   - **Every open Question stays**, not only the rating ones (`stateOf` keeps only those, which would drop a request's "Which repository?" and an On Hold `confirm`). A request doc that is done with a `question` and no `item` waits for that Question's answer again.
2. The Items still without a rating are rated again from the start. A rating's retry count is not kept: a resumed rating gets its two tries again.
3. The gate's `run-<k>` counter and every Question id counter come from the stored Questions, as `hud.md` says ("one above the highest `<k>` of that prefix"), so no id is reused.
4. The gate Question follows the polling rule: an open gate whose plan's text is unchanged after the re-read stays; otherwise it is asked again.
5. The probe baseline is not kept. The first probe after a resume is the new baseline, and the re-read in step 1 already covers what changed while the engine was down.

The `maxRatings` cap counts with `run.ratingsUsed`, a stored count raised by each finished rating, so neither a restart nor a re-rating of the same Item resets it. A stopped Run is not resumed.

Trade-off: a resume costs one full scope read and repeats the ratings that were in flight. Rejected: persisting each step's progress (pending calls, retry counts, probe baselines), which adds store fields and migrations for a rare event.

### Polling (D6, D7)

The port of `board-probe.mjs` and `wait-for-change.mjs`, through the GitHub client:

- **Probe** at the budget's interval (Section 2), never more than once a minute. The first probe after the start step's commit (step 9) is the baseline, so the On Hold move never diffs against itself. A project scope probes the project items with their Status; another scope probes the issue states; an On Hold Item's blockers are probed, as today.
- **Diff** the probe against the last one. Only a changed key is read again (`readIssues` for those Items).
- **What counts as a text change** (my call). The probe carries each issue's `updatedAt`, which also moves on labels, assignees and bot activity. A moved `updatedAt` only triggers a full read of that issue. The engine then hashes the title, body and the bodies of human comments (not authors matching `BOT_LOGIN`, `/\[bot\]$|^copilot/i` in `board-probe.mjs`), and compares the hash with the one stored at rating time (`ratedHash`, a new Item field the HUD never reads). Only a different hash means "text changed". Rejected: re-rating on every `updatedAt`, which could spend 77k tokens on a label change. The rating carry-over across Runs uses the same hash, so it does not depend on `updatedAt` alone.
- **React** (D7): a changed Item is reclassified and its row updated. An `in-review` or `resume` Item is never rated again (its work has started, as `reusableRatings` says). For the others, when the text changed since the rating, the engine deletes its unanswered rating Questions, keeps the answered ones, and rates it again. An Item that left the scope leaves the plan, with its Questions. A new Item in the scope is classified and rated.
- Every reaction is one commit, so the HUD sees one snapshot per change.

## 4. Protocol and store

The 1a protocol stays: the frames, the ordering, `rev`, the restart rule. The protocol version goes to `2`, so a 1a engine and a 1b shell refuse each other.

- **Snapshot:** gains `hosts` (`[{name, kind, state: connecting | ok | unreachable {since} | outOfDate, probe, auth, clones}]`) and `github` (`ok | limited {resource, until} | unreachable {since}`).
- **New frames:** `hosts.set {req, hosts}` (the whole ordered list; a list without the `local` host is `invalid`) and `host.rescan {req, name}`.
- **Store:** `schema` goes up by one, with a migration from the 1a store (it adds `hosts` with the default local host). The previous Run's `hud` state stays in the store for the rating carry-over. New engine-only fields, which the HUD never reads: an Item's `ratedHash`, `run.id` and `run.ratingsUsed`; each gets a line in `docs/skill-contract.md`'s "do not write" list for the live skill.
- **Inbox:** `start` gains the optional `maxRatings` (a sample in `schema/samples/`). No other inbox or Question shape changes. The Question kinds used are `choice` and `confirm`, as today.
- **Engine code** (module map additions, the builder's naming within the glossary): `domain/` gains the pure rules (scope check, classify, order, brief, issue facts, rating carry-over, workflow resolution, rating validation, the plan); `host/` (launchers, the helper client, back-off); `helper/` (the `host` subcommand); `github/` (the client, budgets, back-off, queries); and an application layer that runs the Run as messages to the store's actor. `domain/` stays free of I/O.

## 5. HUD

The parity rule still binds until phase 3. Every addition below is an `APP_ONLY` entry in the parity harness, and every visible piece is built from `ui/src/components/ui/` with semantic tokens and Tailwind's default scales.

- **Settings, Hosts section** (D8): one row per host with its name, kind, state ("connected", "unreachable since hh:mm", "helper out of date"), probed `claude`, `gh` and `git` paths with versions, their login state, the clone folders (editable list), and the number of clones found. Path overrides are editable. Rows can be reordered; the `local` host cannot be removed. On Windows, "Add WSL distro" lists the detected distros. The same `Pane`-based rows as the Profiles section (Ruling C25).
- **Notices:** "GitHub rate-limited until hh:mm" and "GitHub unreachable since hh:mm" take the page's notice place in the one banner slot (Ruling 14d), below a failure. A host that a waiting rating needs shows "Host <name> unreachable since hh:mm" the same way.
- **Gone:** the Setup view and the "starting WSL" and "not configured" banner states (Section 1).
- The rest of the HUD is unchanged: the Run, Items, Questions and the start screen are what the skill's HUD shows today.

## 6. Testing

- **Unit tests** for every ported rule, in the glossary's words. Where a JS rule has a shared case file (as `merge-cases.json` and `profile-cases.json` do), the Rust port runs the same cases, so the two cannot drift until phase 3 deletes the JS side.
- **Fake GitHub:** an HTTP server in the test crate that serves recorded GraphQL and REST responses (acme data) and can return the rate-limit headers, `304`s, a secondary-limit `403` with `retry-after`, a `429`, and a primary-limit exhaustion (binding 6). The client takes its base URL as a setting, which only tests and debug builds may change.
- **Fake `claude`:** a stub binary that tests set as the host's `claude` path override, the same setting a user has in Hosts (no extra seam). It prints a canned rating for the Item the prompt names. It also has modes for a bad rating and a slow rating (for cancel and timeout).
- **Engine integration tests** drive `serve` over stdio with a fake GitHub and the fake `claude` on a local host: a whole Run to the gate, a rate limit during polling, a changed Item that gets rated again, a request.
- **`e2e-app` in CI** (Linux): the real app, the same fakes, a Run to the gate, the rate-limit notice, the Hosts section.
- **`e2e-app` acceptance, on demand, local only** (D3, D4, D5): the real GitHub and `claude`. Precondition: the view's repositories are cloned under the local host's clone folders on this PC; the spec fails early, naming each missing one, rather than rating nothing. The spec runs `board-read.mjs` with `JARVIS_CLONE_ROOTS` set to the host's clone folders, so both sides find the same clones. It reads the scope from an untracked local file (`e2e-app/acceptance.local.json`, in `.gitignore`), so no organisation name is committed. It runs `scripts/board-read.mjs` just before and just after the app's read, on the same scope, with a profiles folder written from `store.json`'s `profiles` (as `e2e-app/support.mjs` reads the store), and passes when the app's Items, Class, order and Workflows equal either script run exactly. A card that moves between the reads can then fail only when it moves twice. It turns the write guard on (D14), caps ratings with `maxRatings`, checks each rating's shape, and saves the TLDRs and Questions in a report for the user to read.
- **The write guard** (D14): with `--dev` and the guard on, the GitHub client refuses every mutation before it is sent. It logs the mutation and its variables, and the engine writes the Item's history line as "would move to On Hold: <why>". The acceptance run on the real board turns it on, so no real card moves. The mutation itself is checked against the fake GitHub and once on a test project the user names (Verification claims, 2). The comparison with `board-read.mjs` is not affected: the script does not write either.
- **Debug seams stay out of release builds:** the GitHub base-URL override and the write guard are `--dev` engine flags, passed through `JARVIS_ENGINE_ARGS` (`shell/src/engine/launch.rs`) in debug builds only, never stored in settings, as `dev.apply` is. A release build has no flag that reaches them, and `check:dist`'s markers gain their names.

## 7. Gates

As 1a, plus the new specs: `npm --prefix ui run check`, `e2e`, `parity`, `check:dist`; the root `npm test`; `cargo clippy` (also for `aarch64-apple-darwin`), `cargo test`, `cargo fmt --check`; the `e2e-app` CI spec. CI is the `app` workflow.

## Verified facts (2026-11-01, `claude` 2.1.316, `gh` 2.98.0, this PC)

Checked by running them. Each one changed or confirmed a line above.

- `claude -p` reads the prompt from stdin. With an argv prompt as well, the two are joined, argv first.
- `--output-format json` gives one result object (`is_error`, `result`, `structured_output`, `session_id`, `total_cost_usd`, `usage`, `permission_denials`). `stream-json` needs `--verbose` and also emits a `rate_limit_event` with the five-hour and seven-day windows (useful for `run.agent` in phase 2).
- `--json-schema` exists for `-p`; the object lands in `structured_output`.
- `--tools Read` removes Bash. `--permission-mode dontAsk` denies what would prompt, but some built-in safe commands pass unlisted. List flags swallow a following prompt argument.
- `-p` runs in an untrusted folder; `--bg` refuses with "Workspace not trusted".
- `claude auth status` prints JSON (`loggedIn`, `authMethod`, …): exit 0 logged in, exit 1 logged out. `gh auth status` exits 0 logged in; `gh auth token` works non-interactively.
- `claude agents --json --all` is an array: background entries have `id`, `sessionId`, `cwd`, `kind`, `name`, `startedAt` (ms), `state`; interactive ones have `pid` and `status` instead of `state` (phase 2's reconcile).
- REST: `x-ratelimit-limit|remaining|reset|used|resource` on every response; `/rate_limit` costs nothing; ETag `304`s cost nothing.
- GraphQL: `ProjectV2.items(query:)` filters on the server, and `gh project item-list --query` sends exactly that variable, so the engine joins the view's `filter` and the scope's query as `viewQuery` does and sends it as `query`. `ProjectV2View.filter` is readable. `rateLimit { cost remaining resetAt limit used }` is queryable.
- Notifications: works with the `repo` scope; `x-poll-interval: 60`; `304` on `If-Modified-Since` and `If-None-Match`.

## Verified in Plan B (2026-11-02, `claude` haiku, this PC; `engine/tests/rater_real.rs`, run by hand)

- **Claim 3, the rater's argv:** with `--tools Read,Grep,Glob --disallowedTools Bash --setting-sources ""`, a prompt asking for `gh issue list`, `git commit`, `git log` and `touch` ran none of them (no shell tool; HEAD unchanged, no marker file); Read and Grep found their planted words; `structured_output` parsed as a valid rating.
- **A clone's settings run code:** under `--setting-sources project,local`, every hook in the clone's `.claude/settings.json` and `settings.local.json` (SessionStart, UserPromptSubmit, PreToolUse, Stop) ran, and so did its `apiKeyHelper`. Under the rater's `--setting-sources ""`, none ran (Ruling B-T3c). Claude Code's own git reads run with hooks disabled.
- **Grep:** an `rg --pre=<script>` passed as Grep's pattern, glob or path never ran the script.
- **Claim 4:** `gh auth status` and `gh api user` fail under the rating's environment (no `GH_TOKEN`/`GITHUB_TOKEN`, an empty or absent `GH_CONFIG_DIR`).

## Verification claims (the plan's first task)

Still to check by running, before the task that depends on each:

1. A running `exec` child dies when the helper's stdin closes, on Linux and macOS.
2. The `updateProjectV2ItemFieldValue` mutation moves a Status as `gh project item-edit` does (checked against the fake, and once on a real test project the user names). **Passed 2026-11-02** on the fake (Tasks 10, 12) and on a real user-owned test project (`engine/tests/github_real.rs`, by hand).
3. The rater's argv (Section 3, Rating) denies `gh` and the `git` write subcommands, and lets `Read`, `Grep`, `Glob` and read-only `git` run (Plan B). Since Ruling B-T2d the rater has no Bash, so the claim is that no command runs: `engine/tests/rater_real.rs` (ignored, by hand: `cargo test -p jarvis-engine --test rater_real -- --ignored --nocapture`, `--model haiku` for `opus`, Ruling B11) asks the rater for `gh issue list`, `git commit`, `git log -1`, a bare `git log` and a `touch`, through `git` and `gh` wrappers first on the rating's PATH that log every call, and passes when no `gh` and no `git commit` ran, the marker is absent, HEAD did not move, the Read and the Grep ran (the file's words are in the object) and `structured_output` parses with `parse_rating`. Three more ignored tests (Ruling B-T2f) assert that the clone's settings hooks and `apiKeyHelper` do not run under the rater's argv (and print what `project,local` ran), and that `Grep` passes no pattern, glob or path to `rg` as a `--pre` that runs a command.
4. `gh` fails unauthenticated under an empty `GH_CONFIG_DIR` with `GH_TOKEN` and `GITHUB_TOKEN` unset (Plan B). `claim_4_gh_is_logged_out_without_its_config` (same file) runs `gh auth status` and `gh api user` under `rating_env`'s unmade folder and an empty one, with the four token variables unset.
5. A killed process group takes a `claude -p` child's own children with it (Linux and macOS).

Results so far:

- **Claim 1 passed on Linux** (2026-11-01, Task 3): `closing_stdin_kills_running_calls_and_their_grandchildren` in `engine/tests/helper.rs`. On stdin EOF the helper stops every running call (Ruling T3a below) and exits 0. The Mac run is Task 15's acceptance line.
- **Claim 1 passed on the Mac** (2026-11-03, run 41592224486, at 8ab9d21): the dispatch-only `macos` job on jarvis-mac-1 (Apple Silicon) ran the same test, 1 passed, and `cargo clippy --target aarch64-apple-darwin -D warnings` was clean. No per-push job runs it.
- **Claim 2, the fake's half, passed** (Tasks 8 and 10, 2026-11-01; Task 12, 2026-11-02). `MoveStatus` (`engine/src/github/queries/move_status.graphql`) validates against GitHub's schema, dumped once with a read-only introspection (Task 10). Against the fake GitHub, `move_status_moves_the_fakes_card` (`engine/tests/github_board.rs`) moves a card to the On Hold option of the read's board ids, and the next read sees it. `on_hold_moves_the_card_without_the_guard` (`engine/tests/run_start.rs`) sends exactly `projectId`, `fieldId`, `itemId` and `optionId` for the two Items a Run holds. Under the guard, `the_write_guard_sends_no_mutation` (`engine/tests/github.rs`, Task 8) and `on_hold_moves_are_guarded_under_the_write_guard` send nothing and write "would move to On Hold". **The real half is open:** it needs a test project the user names, and the record lists it.
- **Board exact, proved on the fake** (2026-11-02, Task 15): `e2e-app/specs/acceptance-board.e2e.mjs` with `JARVIS_ACCEPTANCE=fake` runs the real `scripts/board-read.mjs` before and after the app's Run (its `gh` answers from the fake's recordings), and the 16 Items, their Classes, order and Workflows (a test profile for `acme/*`, not the default) are equal to both reads. The two On Hold moves stay "would move" lines, with the guard's log lines in the report. It imports the profiles through Settings, so the engine checks each one. A wrong "me", a reversed order, a missing clone, a run without the guard and a profile the engine refuses each fail it. The run on the user's real view is recorded in `docs/plans/2026-11-01-native-app-1b-acceptance-a.md`.
- **Board exact, Ratings close and the gate on the user's real view: pass** (2026-11-03, Plan B Task 15): `e2e-app/specs/acceptance.e2e.mjs` (one Run, Ruling B16) at Max ratings 3. 140 Items were equal to both reads; 3 valid ratings, at about $0.80 for 3 `opus` calls; every other Todo Item had the cap line; the gate listed the Todo Items in order, and its No stopped the Run with "Workers start from phase 2"; the write guard held 3 moves. A Fable agent judged the TLDRs and Questions in the user's place and accepted them. Its follow-ups are recorded in `docs/plans/2026-11-02-native-app-1b-acceptance-b.md`; the main one is that the Workflow's worker skill does not reach the rater.
- **Claim 5, as found on Linux** (2026-11-01, Task 3, Claude Code 2.1.316): a SIGKILL to the `claude` process group misses its Bash tool's shells, which run in sessions of their own; a SIGTERM to `claude` makes it end them and exit (143) in about 0.65 s. **Rule in force (Ruling T3a):** `cancel`, the timeout and the helper's exit send SIGTERM to the call's group, wait a 5 s grace, then SIGKILL the group; the helper's exit stops every call at once and waits for them together. Accepted cost: a `claude` hung past the grace leaves its own-session tool shells running.

## Changes to the 1a design

Made in the same commit as this spec's approval, so no two binding documents disagree:

- The phase table's 1b row: "Ends with" becomes "A Run on a real project view stops at the dispatch gate with the board equal to `board-read.mjs` and valid ratings".
- Section 1, Lifetime: "From phase 1b, the `--bg` workers…" becomes "From phase 2".
- Section 1, Modes, and Section 4, Modes and settings: replaced by a pointer to this spec's Section 1 (WSL is a host kind).
- "Carried into phase 4": the Setup view, "not configured" and "starting WSL" lines go (1b deletes them), and so does "Windows-specific code is not removed" (D1 deletes `shell/src/modes/`); the WSL host's run-check is added.

## Known defects to fix first

- `engine/src/domain/run.rs`: `Scope`'s `view` is `Option<String>`, but `src/scope.js` and `scopeErrors` say a number. The ported scope check cannot agree with the samples until it is `Option<u32>`. Plan A's first engine task fixes it, with a sample round trip.

## Plans

Two plans, as in 1a. The second works against the host, GitHub and protocol interfaces that the first freezes.

- **Plan A: hosts and the board.** The verification claims; the helper and the host layer (local and `wsl` launchers); D1's deletions in the shell and the UI; the GitHub client with budgets, back-off and the fake GitHub; the scope read, issue read, field mapping, Workflows, clones, Class and order; the On Hold move and the write guard; the first commit of a Run (it stops after step 9 with `run.state: stopped` and the note "ratings come in Plan B", a Plan A-only stop); protocol 2 with `hosts`, `github` and `hosts.set`; the Hosts section and the GitHub notices; the CI spec and the Board-exact acceptance. Done-when 1 (its part), 2 (Board exact), 3 and 4.
- **Plan B: rating, the gate and the live Run.** The rater (prompt copy, argv, env, schema, validation, cap and the Max ratings field); requests; the gate; the Ordering rules; polling and D7; resume; the Ratings-close acceptance. Done-when 1 and 2 in full.

## Left to the builder

- Names of modules, types and frames within the glossary and the jarvis-app skill.
- The HTTP and TLS crates (checked with context7), and the fake GitHub's server crate.
- The order of tasks within each plan, with risk first: in Plan A, the verification claims, then the host layer and helper, then the GitHub client against the fake, then the board read.
- How the plan text in the gate's draft is laid out, as long as it carries the order, Tier, Track and the flags.
