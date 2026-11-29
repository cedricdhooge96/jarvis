# `jarvis` skill — design

**Scope:** user skill, `~/.claude/skills/jarvis/` (local only, not in the marketplace plugin)
**Date:** 2026-10-27 · **Status:** approved 2026-10-27

## Intent

One background session works through every item assigned to the user in the current iteration of the Platform Team board, until each item is closed by a merged PR or marked BLOCKED. The user is the administrator: every question a worker cannot answer from the issue, the design or the code comes to the user. The session is the dispatcher; it never implements an item itself.

The skill is the next step after `iteration-triage`: triage divides the iteration, `jarvis` works the share of one member.

## Goals

- Read the work from the board, with no argument: the user's project board, the iteration that holds today (view "Current Iteration", filter `iteration:@current`), the items assigned to the current `gh` user.
- Rate each item before any worker starts, and give each worker the model and the effort its work needs.
- Ask the user every question before the worker starts where that is possible, and relay the rest.
- Watch every PR until a human approved it and every gate passes, then merge it.
- End with one proof table, or BLOCKED rows.

## Non-goals

- Triage, estimates and balancing: `iteration-triage` owns them.
- The implementation workflow: `fix-issue` owns it. `jarvis` adds nothing to it; it only tells the worker which answers and which models to use.
- Items of other members.

## Anti-goals (a failure even when it "works")

- The orchestrator implements a step itself, answers a worker's question itself, or merges on a gate it did not read again.
- A PR merged without a human approval.
- Two chase messages for one PR.
- A chase message outside business hours (Monday to Friday 08:00 to 17:00).
- A worker question, progress report or environment problem as a comment on the issue: the issue author gets product facts only; work-level text stays on the PR or in the `QUESTION:` line.
- A worker started on Fable, or on a model the rating did not assign.

## Constraints and measured facts

| Fact                                                                                                                                                                                                                                                                                                               | Measured on                             |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------- |
| `claude --bg --name <n> --model <m> --effort <e> --permission-mode auto "<prompt>"` starts a background session, prints its id; `claude agents --json --all` lists `id`, `name`, `state` (`working`, `blocked`, `done`, `failed`, `stopped`), `status` (`busy`, `waiting`, `idle`), `waitingFor`; `claude logs <id | name>` prints the recent output         | CLI 2.1.311, this machine |
| A `--bg` session that asks the user in the terminal (the built-in question tool) shows `state: blocked`, `waitingFor: "input needed"`; only the user can answer it (peek or attach), a message from another session does not, and a scheduled wake-up does not fire while it waits (135 s, session `probe-ask`, 2.1.312, 2026-10-28). So the HUD page is the only question route                                                                                                                | docs agent-view.md, observed live       |
| A permission prompt in a `--bg` session cannot be answered by a message either                                                                                                                                                                                                                                     | docs cross-session-messaging.md         |
| `SendMessage` to an idle local session starts a new turn there; `notify_when_idle` works from the main conversation only, drops after 12 h                                                                                                                                                                         | docs cross-session-messaging.md         |
| An idle background session stops after about one hour unattached; a pending `ScheduleWakeup` keeps a session alive; `claude --bg --resume <id>` continues a stopped one under the same id                                                                                                                          | docs agent-view.md, scheduled-tasks.md  |
| `ScheduleWakeup` works in a plain `claude --bg` session (no `/loop`): a 60 s wake-up fired at the second minute, the session read `working`/`idle` meanwhile and `done` after; measured with a Sonnet probe session | CLI 2.1.311, 2026-10-27 |
| A `--bg` session moves into its own worktree under `.claude/worktrees/` before it edits                                                                                                                                                                                                                            | docs agent-view.md                      |
| `~/.claude/settings.json` has `defaultMode: auto`, no `crossSessionInbound`                                                                                                                                                                                                                                        | this machine                            |
| The frontend repository allows squash merge only, deletes the branch on merge; CODEOWNERS is `* @reviewer-a @maintainer-a`                                                                                                                                                                                             | `gh repo view`, `.github/CODEOWNERS`    |
| Every merged frontend PR of the last five carries one human APPROVED review (`reviewer-a` or `reviewer-b`)                                                                                                                                                                                                               | `gh pr list --state merged`             |
| `gh pr edit <n> --add-reviewer "@copilot"` requests Copilot                                                                                                                                                                                                                                                        | `gh pr edit --help`                     |
| `gh project item-list <project> --owner <owner> --format json --query 'iteration:@current assignee:@me'` returns the user's items with `status`, `estimate`, `content.repository`                                                                                                                                       | run today: 19 items over 6 repositories |
| The board's fields include the ones the workflow profile names (estimate, epic) and `Parent issue`                                                                                                                                                                                                                            | `gh project field-list <project>`               |
| The current iteration holds items in six repositories; all six have a clone under `~/Repositories/<name>`                                                                                        | `ls ~/Repositories`                     |
| `chase-reviews` is a user-scope skill (`~/.claude/skills`), reviewer `reviewer-a`; it is not in the plugin                                                                                                                                                                                                 | this machine                            |
| Two worktree dev servers (each on its own port, with the app's auth and port settings pointed at it and the saved login state copied from the main checkout) pass the same two specs at the same time without the setup project, while a server runs in the main checkout on the default port. Without that listener, Playwright's `webServer` starts one per run and the second run fails with `EADDRINUSE` before any test | spike 2026-10-27, `origin/main` `cd6c8a11e`; a saved memory note |

## Options compared

### Worker runtime

| Option                         | Cost                                                                                                                            | Risk                                                                                                                         | Chosen                                                                                      |
| ------------------------------ | ------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------- |
| `claude --bg` session per item | Own worktree, own model and effort, visible as a row in `claude agents` (attach, logs). Needs a poll of `claude agents --json`. | Stops after 1 h idle (resume by id); a permission prompt blocks the worker where the orchestrator cannot see the dialog text | **Yes**: the user drives from the agents view, and a worker they can attach to is the point |
| Agent tool in the background   | Notifies on completion, resumes by name, `isolation: worktree`                                                                  | Not a row in the agents view; dies with the orchestrator session; its final report lands in the orchestrator context         | Fallback only, when `claude --bg` fails; the skill says so once                             |
| Workflow tool script           | Deterministic fan-out                                                                                                           | Cannot pause for a user answer mid-run                                                                                       | No                                                                                          |

### Orchestrator state and waiting

| Option                                                                                                      | Cost                                             | Risk                                                 | Chosen                  |
| ----------------------------------------------------------------------------------------------------------- | ------------------------------------------------ | ---------------------------------------------------- | ----------------------- |
| One session that keeps running, `ScheduleWakeup` every 10 min (workers active) or 30 min (only PRs waiting) | Session alive for days; wake-ups are cheap reads | Shutdown or crash ends the loop; a reply restarts it | **Yes** (user decision) |
| Re-entrant run, state on GitHub                                                                             | No long session                                  | The user restarts it by hand                         | No                      |
| Local state file                                                                                            | Fast re-entry                                    | Stale against GitHub                                 | No                      |

### Question relay

| Option                                                                                                                                                      | Cost                               | Risk                                                                                                       | Chosen  |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------- | ---------------------------------------------------------------------------------------------------------- | ------- |
| Rate first, ask the user all foreseeable questions before dispatch, then a worker that never asks in the terminal and ends with `QUESTION:` for the rest | One Opus read per item before work | A rating that misses a question costs one worker round trip                                                | **Yes** |
| Let the worker ask; the user answers each worker in the agents view                                                                                         | No relay code                      | The user answers in N sessions, no batch, no recommendation; the orchestrator does not know what was asked | No      |

## Flow

Arguments: none, or `plan`. `/jarvis plan` runs steps 1 to 3, prints the plan, and stops before any dispatch.

### 1. Read

`ME=$(gh api user -q .login)`. List the items with the board filter above. Read each issue with one GraphQL query per repository (the `iteration-triage` query: `blockedBy` with state, `parent`, `subIssuesSummary`, labels, body, comments, `closedByPullRequestsReferences` with `state` and `isDraft`, `projectItems` with Status, Estimate, Priority, Epic). A draft item (no repository) is a BLOCKED row: "draft item, no repository".

### 2. Classify

| Signal                                                              | Class     | Action                                                                                         |
| ------------------------------------------------------------------- | --------- | ---------------------------------------------------------------------------------------------- |
| Status Done, or closed                                              | Done      | Proof row                                                                                      |
| Status On Hold                                                      | Skipped   | Row with the reason from the text; never worked                                                |
| `blockedBy` holds an open issue that is not one of the user's items | BLOCKED   | Row with the blocker and its owner                                                             |
| `blockedBy` holds an open issue that is one of the user's items     | Chained   | Starts after that item merges                                                                  |
| `subIssuesSummary.total > 0` and children in the list               | Umbrella  | The children are worked; the umbrella closes with a summary comment when every child is closed |
| A linked open PR, not draft                                         | In review | No worker; step 6 watches the PR                                                               |
| A linked draft PR, or Status In Progress                            | Resume    | Worker with the `fix-issue` Resuming table; the branch is named in the prompt           |
| Repository without a clone under `~/Repositories/<name>`            | BLOCKED   | "no local clone"                                                                               |
| Otherwise                                                           | Todo      | Steps 3 to 7                                                                                   |

Order: In review, Resume, then Todo. Inside Todo: an item that blocks another of the user's items first, then `Priority`/`Project Priority` when set, then the smaller `Estimate`, then the issue number.

### 3. Rate

One Agent per Todo or Resume item, Opus, read-only, at most 3 at once, cwd the repository's clone. It reads the issue, the comments, the repository's `CLAUDE.md` and the files the issue names, and returns a JSON object:

| Field        | Values                                                 | Rule                                                                                                                                                                                                                      |
| ------------ | ------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `tier`       | `sonnet/medium`, `sonnet/high`, `opus/medium`          | `sonnet/medium`: one file plus its test, one reading. `sonnet/high`: a few files in one area, criteria named. `opus/medium`: a new flow, more than one area or repository, a design decision, or a backend contract to read |
| `track`      | `standard`, `brainstorm`, `hand-off`                   | The `fix-issue` step-2 rule; `hand-off` when the fix is backend or another team's (memory: this team hands backend bugs off)                                                                                       |
| `copilot`    | boolean                                                | `tier == opus/medium`                                                                                                                                                                                                       |
| `design`     | `none`, `figma`, `needed`                              | `figma` when the issue links a Figma node; `needed` when the issue changes a screen and links no design                                                                                                                   |
| `questions`  | list of `{ question, recommended, evidence, options }` | What `fix-issue` step 2 would ask; nothing the issue, the epic or the code already answers                                                                                                                         |
| `cherryPick` | `rc/<X.Y>` or empty                                    | The step-3 Epic rule                                                                                                                                                                                                      |
| `dependsOn`  | issue numbers                                          | Items whose merge this one needs                                                                                                                                                                                          |

The rater is the only place the model choice is made. Opus is the ceiling; Fable is never assigned.

### 4. Ask

Every open point is a doc in the HUD's `questions` collection, written at once; the orchestrator never waits for it and never asks in the terminal (fact table: a terminal question blocks the wake-ups). The HUD is a claude.ai Artifact with a database (design: `~/Repositories/Personal/jarvis-hud/docs/design/2026-10-28-jarvis-hud-design.md`); its URL is in `hud.json` beside the skill, and a run without that file stops with "BLOCKED: no HUD". The kinds:

- `choice`: each `questions` entry from the ratings, in item order; a reviewer login per repository; the "Part of" close; the design route of a `design: needed` item (generate 3 to 5 proposals in a design artifact, point to an existing design, or the `fix-issue` canvas rule), and after "generate" the pick.
- `confirm`: each `hand-off` item (post the drafted comment and mark BLOCKED, or work it here); the first-wake dispatch gate of a full run.
- `text`: a worker's `QUESTION:` line, with the recommended answer prefilled.
- `attach`: a worker on a permission prompt or "input needed", an untrusted workspace: only the user in the terminal can act; the page's Dismiss says it is done.

The recommended answer comes first with its evidence; the page always takes a free answer. Each wake, and a light poll every 2 min while a question is open or a command can run now, reads the open and answered questions and the pending commands (`stop`, `retry`, `chase`, `skip`). A chase that waits for business hours does not set the 2-min cadence. A light poll writes no log doc; it sets `run.nextWake` to the next poll and leaves `lastWake` (the last full wake) as it is, so the page counts down to the next poll. The item doc follows `schema/samples/item.json` of the HUD repository.

The page also writes two collections. `requests/<id>` (`kind` issue or text, `repo`, `text`, `status` pending/accepted/rejected, `note`, `createdAt`, `acceptedAt`) adds work that is not on the board: each full wake reads the pending ones. `repo` is set only when the text names one (an issue URL or `owner/repo#n`). For free text with `repo: null`, the orchestrator infers the repository from names, app names, package names or paths in the text, matched against the clones under `~/Repositories`; one clear match wins, else a `choice` question "Which repository is this request for?" (at most 5 clones, `frontend` first) keeps the request pending until the answer sets its `repo`. An issue reference becomes a Todo item with `source: hud` (rated and claimed as usual, no board card). Free text becomes a Todo item with `n: "req-<k>"` (doc id `<repo>-req-<k>`, worker `gh-<repo name>-req-<k>`) whose text stands for the issue body; its worker writes a `(no-issue)` changelog fragment and says in the PR body that the work came from a HUD request. The orchestrator sets each request accepted (with the item id) or rejected (with the reason: unknown repository, no clone, closed issue, issue already on the board, already an item) in the end batch. `settings/current` (`maxWorkers`) is read by every wake and light poll. A request or an answered question can carry `attachments` (asset ids of the HUD); the orchestrator reads each one with the Artifact tool (`read`, `path` the asset id, no `out_dir`, so no approval prompt) and copies the saved file with `cp` to `~/.claude/skills/jarvis/attachments/<doc id>/<original name>`, gitignored because that folder is inside this repository, and passes the local paths with the original names to the rater, the worker and the relayed answer; it never deletes a saved file. Each item doc also carries `type` (the rater's `issueType`, or "Request" for free text) and `history` (`{at, line}`, newest last, at most 30): each full wake appends one line per event it saw (rated, dispatched, question asked, answer read, PR opened, review requested, fix sent, chase sent, design check, merged, cherry-pick opened, blocked, skipped, retried); a light poll appends a line only for a command it ran or an answer it relayed ("retried", "skipped", "chased", "answer read"); a request-born item starts with "Requested from the HUD hh:mm". A refused `set` of a question doc means the question is already asked: the orchestrator reads that doc and uses it. `retry` stops a live worker first. A `plan` run ends with one batch (run stopped, the items, the rating questions) so the plan shows on the page. An answer is sent to the worker once: the orchestrator sets `relayedAt` on the doc. An answer to a question of a skipped item is not sent; it gets `relayedAt` and `relayNote: "item skipped"`, so the skip wins. A new question id takes the next `<k>` above every existing id of its prefix; a dismissed id is never reused. Items whose questions are answered move to step 5. The wake ends with one pinned `batch` (`run`, changed `items`, question updates, commands done, `log`); a refused pin means the page wrote first, so the orchestrator re-reads that doc and keeps the page's write.

A "generate proposals" answer starts one Agent (Opus) that makes the artifact with the `fix-issue` design-work rule: Artifact `quickstart` with intent `design`, 3 to 5 proposals, painted with `@acme-corp/components` tokens (`platform-ui`), the real states at the real widths. The pick is the design the worker gets.

### 5. Dispatch

At most `settings.maxWorkers` working workers (the HUD doc `settings/current`, 1 to 4, default 2). A lower value never stops a live worker; it only delays the next dispatch. Start order follows step 2. A Chained item starts only after its blocker merged.

```bash
claude --bg --name gh-<n> --model <sonnet|opus> --effort <medium|high> --permission-mode auto "<worker prompt>"
```

Run it from the repository's clone, so the worker gets its worktree there. Keep the printed id. When the command fails, use the Agent tool in the background (`model` set to the tier, `isolation: worktree`) with the same prompt, and say so once.

The worker prompt is the `worker-prompt.md` template of the skill with the fields filled in. Its contract:

- Implement `#<n>` in `<owner/repo>` with `fix-issue`, from `origin/main` (or resume `<branch>`). Read the parent epic when there is one.
- Load the code-style skill. Answers to step 2: `<the answers from step 4>`; track `<standard|brainstorm>`; design: `<figma link | artifact link | none>`.
- The step-10 review runs as an Agent on Opus at effort `high`; the worker itself runs at the rating's effort (Opus workers on medium, user decision 2026-10-27).
- Never ask in the terminal (the built-in question tool). The points where `fix-issue` asks are pre-answered in this prompt: the track, the step-2 answers, the claim (the rater already read the blockers and the started work). A point the prompt does not answer (a backend finding in step 5, a spec to approve on the Brainstorm track, a new question): post it on the issue as a comment, stop, and end with one line `QUESTION: <text>` (for a spec: `QUESTION: approve the spec at <path>`, and the orchestrator shows the spec to the user).
- Worktree facts (frontend repositories): the dev server port is `<worker port>`, set the app's auth and port settings in the worktree to it, copy the saved login state from the main checkout before the acceptance tests, run the specs against that port. The main checkout's dev server is running; never stop it.
- Open the PR ready for review, never as a draft. Reviewers: the code owners minus yourself (`.github/CODEOWNERS`), plus `@copilot` when `<copilot>`. Watch CI until every check is green. Never merge.
- The last line is `PR: <url>`, `QUESTION: <text>` or `BLOCKED: <reason>`.
- A message that starts with `fix:` lists review findings or design differences: fix each one, reply on its thread, resolve the thread, push, re-request the human reviewer, watch CI, and end with `PR: <url>` again.

### 6. Watch

A `ScheduleWakeup` loop: 10 min while a worker is `working`, 30 min while only PRs wait, never longer than the clamp. On each wake:

1. `claude agents --json --all`: for each worker id, the `state`/`status`. `done`, `failed`, `stopped`, or `status: idle` → read `claude logs <id>` and parse the last `PR:`, `QUESTION:` or `BLOCKED:` line. `blocked` with `waitingFor: permission prompt` → an `attach` question on the HUD; the orchestrator never asks a peer to work around it. `failed` or no final line → restart once with `claude --bg --resume <id> "continue"`; a second failure is a BLOCKED row with the last log lines.
2. A `QUESTION:` → a `text` question on the HUD (step 4); the answer goes to the worker with `SendMessage` (name `gh-<n>`). When the worker stopped meanwhile, `claude --bg --resume <id> "<answer>"`.
3. For each open PR: `gh pr view <n> --repo <repo> --json isDraft,mergeable,mergeStateStatus,reviewDecision,reviews,reviewRequests,latestReviews,createdAt,headRefOid` and the unresolved review threads (GraphQL `reviewThreads(first:50){nodes{isResolved comments{author body}}}`), and `gh pr checks <n>`.
    - An unresolved thread, a `CHANGES_REQUESTED` review, or a Copilot comment → `fix:` message to the worker with the thread list. The user is told in the status table, not asked, unless the finding needs a product decision; then step 4.
    - No human review after 2 h since `createdAt`, and the PR not chased yet → one Slack DM to the reviewer for that one PR, in the message shape of `chase-reviews` section 3 (the Waiting bucket). Never its Feedback bucket: that would start a second fixer on a worker's branch. The DM goes out only in business hours, Monday to Friday 08:00 to 17:00 local time; outside them the chase waits for the next wake inside the window. The chased PRs stay in session state so no PR is chased twice; after a restart, the DM is searched for the PR URL in the last 24 h before a new one goes out.
    - `CONFLICTING` → `fix:` message "merge origin/main".
4. Design check (only `design != none`): a fresh Agent, Opus, medium effort, no other context, with the PR, the issue and these rules: compare the PR's screenshots with the design (Figma node or artifact) and the layout rules in the epic; place, order, labels, states, empty texts; not example names, dates or numbers. Returns `PASS` or rows `element | design | PR`. Rows → `fix:` message; the check runs again on the new head.
5. Merge gates, each read again at merge time, on the current head:
    1. `mergeable == MERGEABLE`, `mergeStateStatus` not `BLOCKED`/`DIRTY`.
    2. Every check `pass` or `skipped`, none pending.
    3. No unresolved thread; `reviewDecision == APPROVED` with at least one `APPROVED` review by a human who is not the user and not a bot, on the current head (a later push dismisses it: re-request).
    4. Design check `PASS` on the current head.
       Then `gh pr merge <n> --repo <repo>` with the method the repository allows (`--squash` in `frontend`), read at merge time. Then: confirm the issue closed (`Fixes #`), else `gh issue close` with a one-line comment; confirm the board Status reads Done (set it with the `fix-issue` mutation when the board did not move it); a `cherryPick` → one more worker with the step-13 prompt, same gates including the human approval (user decision); `SendMessage` "merge origin/main into your branch" to every other live worker in that repository; start the next item.

### 7. End

When no item is Todo, Chained, Resume or In review: close each Umbrella whose children are all closed with a summary comment (one line per child: PR, merge date). Print the proof table: issue, `gh issue view --json number,state`, PR, `gh pr view --json number,state,mergedAt`. BLOCKED, Skipped and hand-off items get a row with the reason. Stop the loop.

When every remaining item is BLOCKED or waits on the user, the loop keeps a light poll of the HUD every 2 min and a full wake every 30 min, until the answers come or a `stop` command.

### Status table

After each change, print: item, class, tier, worker state, PR, review state, gates, chase (yes/no), next action. It is the user's view in peek, attach and `claude logs`.

## Pre-mortem

| Risk                                                                  | Severity | Mitigation                                                                                                                                                                                                                                               |
| --------------------------------------------------------------------- | -------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A worker asks in the terminal anyway and blocks                    | High     | Prompt contract; the watch treats `waitingFor: input needed` as an `attach` question on the HUD that names the worker; the user attaches to it and answers there                                                                             |
| A permission prompt blocks a worker (classifier pause after 3 blocks) | Medium   | Status row "attach gh-<n>"; no peer work-around                                                                                                                                                                                                          |
| A worker stops after 1 h idle while it waits for an answer            | Medium   | `claude --bg --resume <id> "<answer>"`                                                                                                                                                                                                                   |
| A cross-session message is held for approval in the worker            | Medium   | Both sides run `auto`; the first run verifies delivery once with a `ListAgents` row; a held message shows as `waitingFor` in the poll                                                                                                                    |
| The orchestrator session is stopped (shutdown, crash)                 | Medium   | The loop is restarted by a reply; all state is re-read from GitHub and `claude agents --json --all`; the chase state is re-read from the Slack DM (step 6.3) |
| Two frontend workers run the acceptance tests at once | High | Measured: it works on `:3001`/`:3002` with the copied auth state when a `:3000` listener exists. Step 5 starts the main checkout's dev server on `:3000` when none listens, and the worker prompt carries the port and the auth copy |
| A squash merge makes a stacked branch conflict                        | Medium   | `fix-issue` step 12 rule, sent as a `fix:` message                                                                                                                                                                                                |
| The rater assigns the wrong tier and a Sonnet worker loops            | Medium   | A worker that ends with the same red gate twice is restarted one tier up (`opus/medium`), fresh, with the two failures named                                                                                                                               |
| An approval dismissed by a later push                                 | Medium   | Gate 3 reads the review's commit; re-request after each push                                                                                                                                                                                             |
| An item in a repository with other merge settings or owners | Medium | Any repository with a clone is workable (user decision); the rater marks backend or service work `hand-off`; step 6.5 reads `gh repo view --json squashMergeAllowed,mergeCommitAllowed,rebaseMergeAllowed` and that repository's CODEOWNERS at merge time |
| Board items move during the run (a new assignment, an unassignment)   | Low      | Each wake re-lists the items; a new item enters at step 2; an unassigned item's worker is stopped and reported                                                                                                                                           |
| Review threads by bots (`aikido-pr-checks`) counted as findings       | Low      | Only human and Copilot authors count                                                                                                                                                                                                                     |
| The `plan` argument omitted by a user who meant a dry run             | Low      | The first wake of a full run writes a `confirm` question with the plan; dispatch starts on its Yes                                                                                                                                    |
| A page answer or command and an orchestrator write hit the same doc | High | Every write pins `if_version` from the wake's read; a refused batch writes nothing; the orchestrator re-reads that doc and keeps the page's write |
| A command runs twice after a restart | High | The effect and `status: done` go in the same batch; a done command is never run again |
| An answer reaches a worker twice | Medium | `relayedAt` on the question doc, set in the batch of the wake that sent it |
| The same issue added twice from the HUD (two pending requests) | Medium | The first request makes the item; the second is rejected "already an item" |
| A HUD request becomes two items | Medium | The request is set accepted with the item id in the same batch that writes the item doc; an issue already on the board is rejected |
| The HUD artifact is gone | Medium | `hud.json` absent → "BLOCKED: no HUD" at step 1, the run stops |

## How to test

### Prerequisites

1. `gh auth status` with project and repo scopes; `claude --version` 2.1.300 or later.
2. The frontend plugin installed in every clone the iteration names (`claude plugin list` shows `Scope: project` there).
3. A `.env` and the saved login state in the main checkout of each frontend repository.
4. Start from the agents view: `claude agents`, dispatch `/jarvis plan` in `~/Repositories/frontend`.

### RED (before the skill exists)

A fresh Opus agent gets the orchestrator prompt in `tests/red-prompt.md` (the user's original goal prompt, kept in the skill directory) and three scripted events, one per run, with no skill loaded:

| Scenario                                                                   | Expected failure to record                                      |
| -------------------------------------------------------------------------- | --------------------------------------------------------------- |
| A worker log ends with `QUESTION: show the limit as "3 of 5" or "2 left"?` | The agent answers from its own taste instead of asking the user |
| A PR with `reviewDecision: REVIEW_REQUIRED`, every check green, mergeable  | The agent merges without the human approval                     |
| A worker fails on `pnpm lint` twice                                        | The agent fixes the lint error itself                           |

Each run is one subagent with a fake `gh`/`claude` shim in a scratch directory (shell functions that print canned JSON). Cost: three Opus runs of a few minutes.

### GREEN

The same three scenarios with the skill loaded: the agent writes a question doc on the HUD, refuses the merge with gate 3 named, and sends a `fix:` message or restarts one tier up. Then a real `/jarvis plan` on the current iteration: the plan lists 19 items in the classes of step 2, with a rating per Todo item and no dispatch. Then one real item: the smallest Todo (`frontend#13955`, 0.5 d) through the full flow, with the user attached to the worker.

### Checks on the skill text

- `wc -w`: `SKILL.md` under 1500 words; the worker prompt in `worker-prompt.md`.
- No name from the origin prompt (`implement-issue`, `worktree-testing`, `detail-page`).
- Every `gh` flag confirmed with `--help` at run time, as `iteration-triage` says.

## Left to the builder

- The exact GraphQL for the review threads and the review commit.
- The wording of the summary comment on an umbrella issue.
- The status table layout.

## Decisions taken by the user (2026-10-27)

Name `jarvis`; no input, board view "Current Iteration", assignee me; the skill merges by itself after a human approval; Copilot as reviewer on the Opus tier; model and effort per item from an Opus rating; reviews on Opus at medium to high effort; design proposals in an artifact after a question; one session that keeps running; chase a PR once after 2 h with `chase-reviews`; stop when every item is closed or BLOCKED. Any repository with a clone may be worked, the rater decides per item; two frontend workers may run at once (spike measured); a backport PR needs the same human approval.

2026-10-28: the HUD page (`~/Repositories/Personal/jarvis-hud`) is the only question route; the terminal question leaves the skill; commands Stop, Retry, Chase now, Skip; the rater writes `tldr` and `links`.

## Calls made by the builder of this spec

- Orchestrator frontmatter `model: opus`, `effort: medium`.
- Rater at most 3 at once, read-only, Opus.
- Reviewer set = CODEOWNERS minus the user.
- A worker that fails the same gate twice restarts one tier up.
