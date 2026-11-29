# Token diet

The HUD's token cost is the cost of the Jarvis session that feeds it. This note records what that cost is made of, what was measured, which changes cut it, and which routes were rejected.

## What a token is spent on

Every model request in a Claude Code session re-reads the whole conversation from the prompt cache. A request costs `context` cache-read tokens plus the new input and the output. A tool call is one more request, so a turn with three tool calls re-reads the context four times. Two things follow:

1. **Turn count is the lever.** A turn that finds nothing new costs as much context re-read as one that does work.
2. **Bytes in tool results cost twice.** A result is input once, then stays in the context and is re-read by every later request until compaction.

## Measurements (2026-10-28, Claude Code 2.1.312, Sonnet 5.5, background session)

| Probe | Result |
| --- | --- |
| Context of an empty `--bg` session (system prompt, tools, CLAUDE.md, skill list) | 48.7k on the first request, 61-63k once the deferred Artifact tools load |
| One light-poll cycle (timer fires, one `ArtifactData list`, end turn) | 2 requests: ~126k cache-read, ~1.2k cache-write, ~250 output tokens |
| Context growth per light-poll cycle | ~1.2k tokens, kept until compaction |
| `ArtifactData` in `claude -p` (print mode), three variants | Not available: the tool is not loaded and ToolSearch finds no match. Nothing outside a main-loop session can read the artifact db |
| `ArtifactData update` with nested maps | Deep merge; `{"__delete__": true}` removes a map key; the result names the new version |
| `ArtifactData` write pinned to a stale version | Refused, and the refusal names the current version: no read needed to recover |
| `ArtifactData get` with `out_dir` | The body goes to a file; the result is one line with size and version |
| `query` with `where doneAt == null` | Matches an explicit `null` only, not a missing field |
| Empty `query` result | One line, ~12 tokens |
| A created doc | Starts at version 1 |
| `ArtifactComments watch` from a `--bg` session whose launch prompt holds the URL | `connected, requested by you, auto-replies armed` |
| `claude agents --json` | Each session's `status` and `state`, readable by a shell script |
| Base context of a `claude -p` Haiku call, by launch flags | default 34.7k; `--strict-mcp-config` 29.9k; plus `--disable-slash-commands` 25.4k; `--strict-mcp-config --setting-sources project,local` 19.1k; `--safe-mode` 19.1k |
| User skills (`~/.claude/skills`) under `--setting-sources project,local` | Not loaded. A skill passed with `--plugin-dir` is loaded (`jarvis-probe:hud-probe`), at 19.2k base context |
| `--bg` session with `--strict-mcp-config --setting-sources project,local --plugin-dir <plugin>` | `ArtifactData` and `ArtifactComments` present; watch `auto-replies armed`; context 35.8k on the first request, 43.8k once the Artifact tools load (default profile: 48.7k and 62k) |
| That session, watching an artifact for 60 minutes with no comment | 0 requests |
| Prompt cache lifetime in that session | 1 hour: every request's usage reports `ephemeral_1h_input_tokens` |

Payload sizes, compact JSON, from the samples: an item 850 B in v1, 478 B in v2 (written once; later wakes send diffs of 50-150 B); the run 205 B to 102 B; a choice question 488 B to 387 B. A v1 wake that changes two items writes about 2.0 KB (run, two full items, a log doc); the v2 wake writes one diff of 150-300 B. A v1 light poll reads every question and command, about 2.1 KB with four questions and one command, growing with each closed question; v2 has no light poll, and a wake reads the empty inbox in ~12 tokens.

**The comment wake, observed (2026-10-28, 19:00Z).** A test copy of the v2 page with sample data (https://claude.ai/artifact/EmkmfxGjhKNeTir8U4XxKe), a lean `--bg` stand-in session (Sonnet) watching it with auto-replies armed, and real clicks in the user's Chrome through Claude in Chrome:

| Probe | Result |
| --- | --- |
| First `sendToClaude` of the page load ("Wake Jarvis now") | claude.ai asks once: "Let this artifact send messages to your Claude session? … also lets it add ordinary comments, with your name attached." After Allow, the comment posts; later sends ask nothing |
| Answer to the last open question | The page sends at once, no prompt |
| Click to wake | 28 s (comment 19:02:04, session turn 19:02:32) and 19 s (answer 19:03:54, turn 19:04:13) |
| What the session receives | A `task-notification` of type `artifact-auto-react`: "Auto-replied to thread <id> … do NOT post another … resolve it". **Not the comment text.** The session has to read the inbox (or the thread) to know what waits |
| What the thread gets | The page's comment, then an auto-posted "Claude (via the user)" reply written before the session wakes ("Got it: … I'm working on that now"). It is not in the session's transcript, so its cost is not measured here |
| Wake cost, 48k context, wake after more than an hour idle | 4 requests: cache read 29.3k + 45.9k + 46.2k + 47.1k, cache write 16.6k + 0.3k + 0.8k + 0.9k, output 1.9k. The global system-prompt cache survived the idle hour, so the cold wake rewrote 16.6k, not the whole context |
| Wake cost, same session 1.5 minutes later | 3 requests: cache read 48.0k + 48.5k + 48.7k, cache write 1.5k, output 0.9k |

The v2 page on main, same stand-in, real clicks in the user's Chrome (19:34Z): a request from the add tile woke the session at once, a worker-cap change at once (20 s from its inbox doc to the session's turn), a first answer while another question was open did not wake it (the page offered Wake Jarvis now), the last answer woke it (21 s), and Withdraw deleted the pending request's inbox doc. Three wakes for four inbox writes; no consent prompt the second time the page was opened.

So a quiet comment wake is three requests: the inbox query, the batch, the end of the turn. The comment's own text only feeds the auto-reply and the thread the user can open; it can be one line.

With the v1 design, a run with one open question polls every 2 minutes: 30 cycles an hour. In a Jarvis session with 100k context that is about 6M cache-read tokens and 36k extra context per hour, spent on finding nothing new.

## Changes (v2 contract)

| # | Change | Saves |
| --- | --- | --- |
| 1 | **Push wake.** After an answer or a command, the page calls `comments.sendToClaude`, which wakes the watching Jarvis session. The light poll goes away | Every no-change poll turn: about 2 × context per poll, 30 polls an hour while a question is open |
| 2 | **Batched wakes.** An answer wakes Jarvis only when it is the last open question; earlier answers wait (visible on the page, with a Wake now control). Commands wake at once | N answers cost 1 turn instead of N. The CLI's AskUserQuestion costs at least one turn per question batch and blocks every wake while open |
| 3 | **One state doc.** Jarvis owns `hud/state` (`run`, `items`, `questions` as maps) and writes only diffs with `update`, pinned to the one version it got from its last write | No reads before writes; one version number to remember instead of one per doc; a diff costs only the changed fields |
| 4 | **Inbox.** The page writes everything for Jarvis as new `inbox/<id>` docs with `doneAt: null`. Jarvis reads `query inbox where doneAt == null` and marks each `doneAt` in its end-of-wake batch | Jarvis no longer reads every question and command each wake: the read holds only what is new, usually nothing (~12 tokens). Single writer per field, so no refused pins |
| 5 | **No log collection.** The page never showed it | One doc write per wake |
| 6 | **Lean launch profile.** Jarvis starts with `--strict-mcp-config --setting-sources project,local --plugin-dir <skill plugin>`: no claude.ai connectors, no user plugins, hooks or output style in its context, only its own skill | About 18k tokens off every request of the run (measured in a `--bg` session: 62k to 43.8k with the Artifact tools loaded) |
| 7 | **Fields the page derives.** `run.counts` (from item classes), `issueUrl` and the default issue and PR links (from `repo`, `n`, `pr.number`). Dropped as unused: `tier`, `track`, `worker.name`, `pr.url`, `pr.checks`, `pr.mergeable`, `updatedAt`, `run.startedAt`, `command.doneAt` | Output tokens on each item write; less context per read |
| 8 | **The wake comment is a trigger.** One line naming what waits ("Jarvis: 2 answers, 1 command in the HUD inbox"). A first version listed every inbox doc so the wake could skip the inbox read; the session never receives the comment text (observed), so the list was dropped | Nothing on the session side; a shorter thread for the user |
| 9 | **Derived `next`.** The page writes a default next-step line from worker, review and class; Jarvis writes `next` only to say more | Output tokens on most item changes |
| 10 | **Watcher instead of timed full wakes.** A background script probes GitHub and the workers each minute and exits only on a change or the deadline; its baseline is taken at its start, after Jarvis's own changes | A turn only when the board changed, and no second wake for Jarvis's own spawns and merges |
| 11 | **Independent calls in one response.** The inbox query with the board read, the state batch with the watcher start | One request (a full context re-read) per pair; a quiet wake is three requests |
| 12 | **Bounded context.** `--autocompact 100k` on the launch; a skill core under the 5k re-injection cap; scripts that print lines instead of raw JSON; payloads through `file_path`; no status tables (Context growth, above) | The context a request re-reads stays between the base (~45k) and 100k for the whole run, instead of growing toward 1M |

## Context growth

A long run's cost per request is its context, and the context only grows: every tool result and every reply stays until a compaction. Measured and read (2026-10-28, Claude Code 2.1.312, main's skill as the baseline):

| Finding | Source | Consequence |
| --- | --- | --- |
| Without an auto-compact window, Claude Code compacts only when the conversation reaches the model's context limit (Haiku 5.5: ~967K; the 1M models alike) | docs: model-config, "Default auto-compact thresholds" | A long Opus run re-reads up to ~1M tokens per request before its first compaction. `--autocompact 100k` (the minimum; also `autoCompactWindow`, `CLAUDE_CODE_AUTO_COMPACT_WINDOW`) caps it |
| After a compaction an invoked skill's body comes back capped at 5,000 tokens, keeping its start | docs: context-window, "What survives compaction" | Main's SKILL.md (25.2 KB, ~6.5k tokens) lost its tail (the watch loop's PR rules, the red flags) at every compaction. The v2 core is 8.6 KB (~2.3k tokens) and points to `start.md`, `hud.md`, `workers.md`, `prs.md`, read when a step needs them |
| Idle compaction (compact before the 1-hour cache expires) applies to interactive terminal, VS Code and desktop sessions | docs: settings-reference, `idleCompaction` | Not to rely on for a `--bg` session |
| `gh project item-list` for the 28 items of the real board | measured | 59.9 KB, every issue body included; main's skill read it at the start and on every full wake. `scripts/board-read.mjs` reads the same scope plus the classification fields in one GraphQL query per repository (no bodies: the rater reads its own issue) and prints 6.5 KB, classes and dispatch order computed in tested code (it matches the skill's 2026-10-27 dry-run classification) |
| One PR as main's skill read it: `gh pr view` with reviews, the review threads and comments, `gh pr checks` (cli/cli#14716) | measured | 6,994 B per PR per full wake. `scripts/pr-facts.mjs` prints 395 B with the same check buckets as `gh pr checks` (9 pass, 7 skipping) and G1 to G3 computed |
| A rater's JSON (TLDR, links, questions) | rater-prompt.md | 1.5 to 3 KB per item, returned into the dispatcher's context. The rater now writes it to a file; `scripts/rating-entry.mjs` turns the files into one `hud/state` diff sent with `file_path` and prints one line per item |
| The run's first `hud/state` (28 items) | measured | 7.6 KB the model would type as output; `board-read.mjs --state-out` writes it and Jarvis sends it with `file_path` |
| A status table after each change | main's skill, Tables | Output tokens and context for a table nobody reads in a `--bg` session; the HUD shows the state. Dropped; the proof table stays, once, at the end |
| A watcher wake | `wait-for-change.mjs` | Printed only `changed`, so the wake re-read everything. It now prints the changed probe lines (`+ pr acme/demo#55 APPROVED …`), and `board-probe.mjs` prints one line per board item, PR (review decision, mergeable, checks, review and comment counts) and worker, so a wake reads only what changed |
| A worker's result | main's skill, 6.1 | `claude logs gh-<n>` returns the whole log; the skill now takes `tail -n 1`. A `fix:` message names the PR, and the worker reads the review threads itself, instead of the dispatcher quoting every finding |
| The tool schemas in every request | measured, `--bg` Haiku sessions under the lean flags | With `--tools Bash Read Write Grep Glob Agent SendMessage ListAgents ToolSearch TaskStop Artifact ArtifactData ArtifactComments`: 29.9k on the first request (35.8k with the default tools), 37.0k once `ArtifactData` and `ArtifactComments` load (43.8k), 32.3k with the v2 skill invoked. The list leaves out `AskUserQuestion` and `ScheduleWakeup`, so the "never ask in the terminal" and "no polling" rules hold by construction, not by instruction |
| The `Artifact` tool's description, once loaded | measured | Loading it with the two data tools took the session from 29.9k to 53.4k, ~16k more than the data tools alone. Jarvis needs it only to save attachments: a short-lived Haiku subagent loads it, saves the files and returns their paths |

## Not changed: the user's call

These would cut more, but each trades quality or tooling the user relies on, so they are listed, not applied.

| Lever | Saves | Why it is not applied |
| --- | --- | --- |
| Jarvis on Sonnet (`model: opus` in SKILL.md's frontmatter) | The per-token price of every dispatcher request | Scripts now compute the classes and G1 to G3, so the dispatcher judges less; but the behaviour scenarios were validated on Opus, and a wrong merge or a missed question costs more than the tokens |
| Raters on Sonnet (`model: opus`, ~77k tokens per rating) | Most of a run's start cost | The rater picks the worker's tier and the questions; a wrong tier costs a failed worker. Reusing ratings between runs (`board-read --previous`) already removes the repeat cost |
| Workers under a lean profile | A worker starts with the default profile (~62k per request with every connector) and compacts only near 1M | Workers need the user's skills (`fix-issue`, `code-style`, `open-pr`), which live in `~/.claude/skills` and are dropped by `--setting-sources project,local`, and maybe Figma. `--strict-mcp-config` alone saved 4.8k in print mode; `--autocompact 200k` would cap a long worker but compacts mid-task. Both are flags in `workers.md`'s dispatch line once the user decides |

## Push wake

The `comments` capability's `sendToClaude` posts a comment and notifies the Claude Code sessions that watch the artifact with auto-replies armed. A watch is armed when the artifact's URL is in the user's own message, so Jarvis is started with the URL in its prompt (`/jarvis <url>`), then calls `ArtifactComments watch` once.

Rules on the page side, from `comments.d.ts` 0.2.92: owner or editor only; only from the viewer's own recent gesture (the answer click is one); `canSendToClaude()` says `available`, `writers_only`, `no_session` or `off`; sends are held to a human cadence (`rate_limited`). The page keeps one thread (`meta/thread`) and replies into it, so a run does not create a thread per answer. Each wake adds two comments to it (the page's and the auto-reply); at the platform's reply limit the send fails with `upstream_error` and the page opens a new thread.

The notification tells the session to resolve the thread. Jarvis does not: resolving costs a request, and the page keeps sending into that thread.

When the send is not available (no watching session, another device without the capability), nothing breaks: the inbox doc is already written, and Jarvis reads it at its next timed wake. The page says when that is.

## Timed wakes (skill side)

Push removes the polls for the user's actions. The remaining cost is the timed full wake (10 or 30 minutes) that looks for GitHub and worker changes. A shell script can watch those without the model: `scripts/wait-for-change.mjs` runs a probe command every N seconds and exits when its output changes or a deadline passes. Run as a background Bash command, its exit wakes the session; an unchanged board costs no turn at all. Probe commands: `gh pr list --json ...` for PR state, `claude agents --json` for worker states.

The watcher's baseline is its own first probe. A first version kept the last output's hash in a file across runs, so it would not miss a change made between two watchers; but the gap between two watchers is the wake, and most of what changes the board in a wake is Jarvis itself (it spawns a worker, merges a PR). With the stored hash, every such wake caused a second wake at the next watcher's first probe. Taking the baseline at the start, with the watcher started last in the wake, trades that for a small window: a change by someone else while Jarvis is busy is seen at the next change or the deadline. Still open: a comment wake leaves the running watcher in place, so an action in that wake (a retry, a merge) wakes Jarvis once more.

`--max` stays under 3600 because the prompt cache lives an hour: a wake after that writes the whole context to the cache again instead of reading it. Watcher wakes and comment wakes both renew it.

## Routes considered

The artifact is not the cost; the poll is. Each route is judged on what wakes the model and on reach.

| Route | Wake | Reach | Verdict |
| --- | --- | --- | --- |
| Artifact + db + `sendToClaude` (chosen) | Push on the user's gesture | Any browser signed in to claude.ai | Keeps the HUD, removes polls |
| Artifact + db + 2-minute poll (v1) | Model turn every 2 minutes | Any browser | Rejected: idle turns |
| Local page + local server + file inbox, Jarvis waits on the file with a background Bash `until` loop | Push, zero tokens while waiting; state writes are file writes by script, never tool payloads | localhost only; a phone needs a tunnel (no Tailscale or cloudflared installed here) and auth of our own | Cheapest per wake; rejected for now on reach and on running a server. The same page could run on it behind a db-shaped adapter if reach stops mattering |
| Channels (MCP server pushing `<channel>` events) | Push | Telegram, Discord, iMessage plugins are allowlisted; a custom channel needs `--dangerously-load-development-channels` and an interactive confirm, not a `--bg` start; research preview; Team and Enterprise orgs must enable it | Rejected: preview gate and no `--bg` start for a custom channel. Telegram could replace the question cards, not the hive |
| Remote Control (`--remote-control`) | Each message is a full turn | claude.ai and the phone app | Rejected: AskUserQuestion blocks wakes (measured in v1); costs at least what the CLI costs |
| GitHub issue comments as the inbox, polled by a background `gh` loop | Push from the shell, zero tokens while waiting | Anywhere GitHub works | Rejected: the answers land in a repository others read, and the hive has no home |
| `mcp` capability with a local `host:` MCP server | Page calls the local server, which writes the inbox file | Claude desktop app on the same machine only | Rejected: no phone |
| `claude -p` poller (Haiku, small context) that reads the db and wakes Jarvis on change | Small turns | Any browser | Not possible: print mode has no `ArtifactData` |
