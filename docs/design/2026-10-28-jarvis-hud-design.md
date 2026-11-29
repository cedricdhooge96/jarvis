# Jarvis HUD design

## Intent

One private browser page shows a `/jarvis` run and takes the owner's answers and commands, so the owner can steer the run from any device without `claude attach`. The page is a claude.ai Artifact with the `db` and `user` capabilities; the Jarvis session is the writer of the state, the page is the writer of answers and commands.

## Goals, non-goals, anti-goals

- Goals: every open question answerable with its issue context (TLDR, links); status of items, workers, PRs and the four merge gates at a glance; Stop and per-item Retry, Chase now, Skip; a cinematic HUD that still reads with motion off.
- Non-goals: a second place to read worker logs in full; editing the board; multi-user.
- Anti-goals: an answer that reaches Jarvis twice or never; a command that runs twice after a restart; a sound before a user gesture; a page that only works at desktop width.

## Decisions taken (user, 2026-10-28)

| Decision | Choice |
| --- | --- |
| Surface | Browser page (Artifact), not a terminal pane |
| Questions | The page is the only route (user, 2026-10-28, after the wake-up measurement): AskUserQuestion leaves the skill; Jarvis never blocks |
| Commands | Stop, and per item Retry worker, Chase now, Skip item |
| Theme | Cinematic Iron Man HUD, layout Arc Core (proposal 1 of 5); the reactor itself from a second round of 5 variants; no trademarks |
| Context | Each item carries a TLDR and links, written by the rater |
| Build | Implementation agents run on Opus, never Fable; proposals first in a Design artifact (5) |
| Home | `~/Repositories/Personal/jarvis-hud` (this repository) |

## Data model (artifact db)

| Collection | Doc id | Fields | Writer |
| --- | --- | --- | --- |
| `run` | `current` | state booting/working/waiting/stopped, iteration, startedAt, lastWake, nextWake, counts | Jarvis |
| `items` | `<repo>-<n>`, with n a number (board issue) or `req-<k>` (request-born item, e.g. `acme-demo-req-1`) | n (number or `req-<k>` string), repo, title, source (board or hud), type (written by the rater: Bug, Task, Feature, Epic, a GitHub issue type name, or Request for a free-text request), issueUrl, class, tier, track, tldr, links[], worker{name,state,port}, pr{url,number,review,checks,mergeable,gates[4]}, chased, next, history [{at, line}] (newest last, at most 30), updatedAt | Jarvis |
| `questions` | `<repo>-<n>-<k>`, or `repo-<name>-<k>` and `run-<k>` for questions not tied to an item | kind choice/confirm/text/attach, item (optional), repo, question, recommended, evidence, options (2 to 5 for choice; empty for text; yes/no for confirm), draft (the text a confirm approves, e.g. a hand-off comment), options always allow a free answer, status open/answered/dismissed, answer, askedAt, answeredAt, relayedAt (ISO or null: when Jarvis passed the answer on; the card shows `Sent to Jarvis hh:mm`), relayNote (string or null: shown on the card), dismissedAt (ISO or null: written by the page with `status: dismissed`), attachments [{id, name, contentType, sizeBytes}] (written with a free-text answer; asset ids, never the url) | Jarvis (open), page (answer) |
| `requests` | `<createdAt ms>-request` | kind issue/text, repo (the repository the text names through an issue URL or `owner/repo#n`, else null: Jarvis infers it), text (an issue URL, `owner/repo#n`, `#n` or free text with its context), status pending/accepted/rejected, note (the reason when rejected), createdAt, acceptedAt, attachments [{id, name, contentType, sizeBytes}] (asset ids, at most 8; the page shows `/_blob/<id>`) | page (pending), Jarvis (accepted, rejected) |
| `settings` | `current` | maxWorkers (1 to 4, default 2 when the doc is absent: the number of agents that work at once) | page |
| `commands` | ulid | type stop/retry/chase/skip, item, status pending/done, createdAt, doneAt | page (pending), Jarvis (done) |
| `log` | `<wake iso>` | lines[] | Jarvis |

Rules (syntax from `db.d.ts` 0.2.92, ACCESS RULES): `capabilities: {db: {rules: [{path: "", read: "admin", write: "admin"}]}, user: {}}`. The root rule at `admin` means only the owner and editors read or write; the page is never shared. Every ArtifactData write from Jarvis pins `if_version` from the read of the same wake; a refused pin means the page wrote first (an answer, a command), so Jarvis re-reads that doc and keeps the page's write.

## Measurements (2026-10-28, Claude Code 2.1.312)

| Mechanism | Result |
| --- | --- |
| Wake-up while AskUserQuestion is open in a `--bg` session | Does not fire (135 s, session `probe-ask`) |
| ArtifactData read from a `--bg --permission-mode auto` session | No prompt; `list` returned (session `probe-db`) |
| ArtifactData write (`set`) from such a session to the HUD artifact | No prompt; committed (session `probe-dbw`); a write to an artifact without the `db` capability fails `invalid_argument` |
| The HUD artifact | https://claude.ai/artifact/DUDwaFB2fVgtKMG1siDokm, placeholder page, `db` root rule admin/admin plus `user`; URL stored in `~/.claude/skills/jarvis/hud.json` |

## Question flow (page only)

Measured 2026-10-28 (Claude Code 2.1.312, session `probe-ask`, Sonnet): a `--bg` session that schedules a wake-up and then calls AskUserQuestion stays `blocked / input needed`; the wake-up did not fire in 135 s. So a terminal question would stop the page route. The user chose the page as the only route.

1. Jarvis writes the question doc (status open) and keeps the loop. While a question or a pending command exists, a light poll every 2 minutes reads only `questions` and `commands` (two ArtifactData reads, no board, no PR reads); the full wake stays at 10 or 30 minutes. In step 7 (everything waits on the user) the same light poll runs at 2 minutes and the full wake at 30.
2. The page answers: `answer`, `status: answered`, `answeredAt`. The next wake takes it as the user's answer and dispatches.
3. Jarvis never calls AskUserQuestion. The agents row therefore never shows "needs input"; the HUD shows the open questions, and a toast/sound on a new one.
4. A question stays open until answered; items that wait on it stay in the table with next = "waits for your answer".

## Question kinds (my call, from the builder check)

| kind | Used for | Card |
| --- | --- | --- |
| choice | rater questions, design pick (3 to 5 proposals), reviewer login per repository, the "Part of" close question | options with the recommended one marked, evidence, free answer |
| confirm | hand-off (post the draft comment and mark BLOCKED, or work it here), the first-wake dispatch gate (replaces "say stop") | the draft text in full, Yes / No |
| text | a worker `QUESTION:` line with no options | free answer only, the recommended answer prefilled |
| attach | a permission prompt in a worker: only `claude attach gh-<n>` can act | no answer; a Dismiss control sets status dismissed when the user did it in the terminal |

## Commands

Jarvis reads pending commands at each wake, runs them in order, marks them done. Stop: finish the wake, print the proof table, end the loop; live workers are not stopped, they finish their PR and nothing merges until the next run (my call: a half-done worktree is worth less than an open PR). Retry: a fresh worker one tier up for the item (same rule as a BLOCKED Sonnet worker). Chase now: the Slack DM for the PR at once, without the 2-hour wait; the business-hours rule still applies, so outside the window the command waits and the page says so; one DM per PR per day at most, so a second Chase now on the same day is refused with that reason (my call). Retry on an item whose worker is Sonnet: a fresh worker one tier up; on an Opus item: a fresh Opus worker with the failures named (my call; Opus is the ceiling). Skip: the item becomes a Skipped row with reason "owner skip from HUD"; its worker is stopped.

## Jarvis changes (skill)

- Rater JSON gets `tldr` (3 to 5 sentences) and `links[]`.
- Step 1 and each wake end: write `run`, `items`, changed `questions`, `log` through ArtifactData `batch`.
- Step 4: write the question doc instead of calling AskUserQuestion; read answered docs and pending commands at the start of each wake and each poll.
- The artifact URL is stored in `~/.claude/skills/jarvis/hud.json` (url, created date); when the file is absent the run stops with a BLOCKED row "no HUD" and tells the user to publish the page from this repository.

## Layout: A3 Triangle Hive

The visual build spec is `docs/design/a3-triangle-hive.md` (tokens, layout at 1440 and 390, reactor and hex cell CSS, every element and state, motion table with reduced-motion variants, computed contrast, verified/unverified table). The canvas with the three boards and the token note: https://claude.ai/artifact/WJtW3ELRQ1gYMrRrfW3ke6. The spec there wins over this section on any visual question.

Cinematic layer, in build order: static HUD and data first; then the motion table; then sound and speech. Sound and speech are gated by the Engage control and ship only after the measurement in the viewer frame (unverified today); when the viewer blocks them, the page shows a muted mark and stays silent.

## Page structure

Three files, `src/index.html` (markup), `src/hud.css` and `src/hud.js` (the testable logic, with `src/hud.test.js`), published with the Artifact tool's `files` map. No framework; the page is a plain module. State lives in the artifact db; the page subscribes with `onSnapshot` on `run/current`, `items`, `questions` (status open), `commands` (status pending). Browser storage keeps only the Engage/mute state and the selected hex.

## Jarvis side

`~/.claude/skills/jarvis/` changes (same user approval as the page): rater JSON `tldr` and `links`; each wake starts with one ArtifactData read of `questions` and `commands` and ends with one `batch` write of `run`, changed `items`, `log`; AskUserQuestion is removed from steps 4 and 6; the wake is 2 minutes while a question is open; commands run as the Commands section says. The artifact URL lives in `~/.claude/skills/jarvis/hud.json`.

## Build rules

Implementation agents run on Opus (user, 2026-10-28). The page is tested with Playwright through the playwright-cli skill against the local file and against the published artifact for the capability calls; one unit-test file per source file; code-style skill loaded by every agent that writes code.

## Pre-mortem

| Risk | Severity | Mitigation |
| --- | --- | --- |
| A command runs twice after a Jarvis restart | High | Commands carry status; Jarvis marks done in the same batch as the effect; a done command is never re-run |
| A terminal question blocks the wake so page answers are read late | High | Measured; AskUserQuestion is removed from the skill |
| Stale state after the session stops | Medium | `run.nextWake` in the past paints the HUD as "offline" with the last wake time |
| db write refused (not owner, signed out) | Medium | `use("db")` null or a rejected write shows a banner; the page never pretends the answer was sent |
| Sound blocked by autoplay policy | Low | Sound only after the Boot gesture; a muted state is visible |
| Reduced motion | Medium | Every animation has a static variant; state is in colour and text, not motion |
| Phone width | Medium | One-column layout under 720px; question card first |
| Secrets in the db | Medium | Only GitHub URLs, titles and TLDRs; never tokens or `.env` content |
| Token cost of the TLDR | Low | Written once at rating; not refreshed per wake |
