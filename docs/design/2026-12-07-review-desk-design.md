# The Review desk: PRs that wait for your review, read by AI, approved in a fast lane

Status: Draft, 2026-12-07. Brainstormed with the maintainer; waiting for the maintainer's approval.
Updated on 2026-12-07 (Task 0 of the plan) with the plan's accepted changes: §5.1, §5.7, §5.9,
§5.13, §5.15 and §9, and without the share of one teammate in §1, §4 and §8.5.
Corrected on 2026-12-07 after a facts review and a consistency review against the code at
commit 37ed1e4. Updated on 2026-12-07 with the maintainer's answers to four questions: a
repository that Jarvis does not know, the deep review, TAKE OVER, and the Verdict step on
Automatic.

Each decision is marked **(user)** when the maintainer decided it and **(call)** when the
controller chose it. A (call) can be overruled.

This document designs one part of the work that does not start as the user's own GitHub issue:
the pull requests (PRs) that request the user's review. It builds on the core direction design
(`2026-12-04-core-direction-design.md`) and on the user-flow design
(`2026-11-16-user-flow-design.md`). It changes three rules of those designs and one goal, and §6
says which.

The pictures of this document are on the canvas <https://claude.ai/artifact/Fu6A2Dmtm7XTtyXxdgwU46>
(the author's private page: ask for access), board "2+ · The Review desk, with grafts". The same
canvas holds the five proposals of §4.

## 1. Intent and why

Jarvis takes work from GitHub issues and from a text request. A PR that requests the user's
review cannot enter Jarvis at all:

- No source reads PRs where the user is a requested reviewer. Every search is `is:issue`.
- Add work refuses a PR link.
- No call posts a review: approve, comment or request changes.
- About half of the open requests are bot PRs. They close no issue, so Jarvis never sees them.

For the maintainer this is the largest gap in using Jarvis as the only tool for repository
work. The evidence comes from their GitHub history (read on 2026-12-07):

- **1,341 reviews** on other people's PRs: 1,159 approvals, 122 comments and 57 change requests
  (1,338). The record does not say what the other 3 are.
- **81 % are approvals with no text.**
- **305 are approvals of bot PRs.** The user also merged 278 bot PRs.
- **About 16 reviews a day** on the days the user reviews, mostly in morning batches. One
  morning held 52 reviews in 27 minutes.
- **About 18 deep reviews in 3.5 months:** long reviews with findings, checks and inline
  comments.
- **27 review requests are open now.** All 27 request the user directly.
- 47 PRs got a change request and a later approval at a new head commit.

So the work is mostly fast approvals in a batch, a few real reads, and a rare deep review. A
review tool for this user must make the many easy ones cheap and safe, and keep the hard ones
in front of them.

## 2. Goals, non-goals, anti-goals

### Goals

1. **Scope is all repository work (user).** The review queue is the first piece of it.
2. **The queue is the PRs that request the user or one of the user's teams (user).**
3. **An AI quick read of each PR (user):** a summary, a risk level and a proposed verdict. It
   runs only when the user opens the queue. Until then, a notification says that reviews wait.
   (Start on the start card is "opening the queue": §8.1.)
4. **Low-risk PRs are approved in a batch (user).**
5. **A deep review runs only on demand, and it is in version 1 (user).** It drafts a review
   that the user edits and sends (§5.7).
6. **The verdict is a sixth decision kind, Review (user),** beside Plan, Question, Design, QA
   and Merge (core direction P4).
7. **A Dependabot PR that needs work can be taken over (user),** and then it is a hive item that
   Jarvis follows up to the merge. In version 1, TAKE OVER shows only on Dependabot PRs, and a
   taken-over PR always ends with a MERGE? card (user, 2026-12-07).
8. **Simplicity is the best UX (user).** Less is more: reuse the mechanisms that exist, and add
   no setting unless it earns its place.

### Non-goals

- **The user's own open PRs as a lane (call).** They are already hive items when Jarvis made
  them. A PR that the user made outside Jarvis enters through the later design of "a PR that
  closes no issue".
- **TAKE OVER on the user's own PRs and on other bots' PRs (user).** The user's own PRs come
  with the later design of a PR that closes no issue. Other bots follow after their behaviour
  is checked (§7.4).
- **Combining bot bumps into one PR, and bot commands such as a rebase (call).** That is the
  rest of a later bot-PR queue design.

### Anti-goals

1. **A reviewer that takes over a teammate's PR (user).** In version 1, TAKE OVER is offered
   only on Dependabot PRs (user, 2026-12-07). On a teammate's PR the answers are approve,
   request changes, comment, and a deep review on demand. Jarvis never pushes to a teammate's
   PR, also not in a deep review (§5.7).
2. **A PR in the batch because the model said "low" (call).** Facts put a row in the fast lane.
   The model can only take a row out (§5.4).
3. **An approval of code that nobody read (call).** Each approval is tied to the head commit
   that Jarvis read (§5.5).
4. **A write that others see, sent before the user could read it** (core direction anti-goal 3).
   Every write follows the step's "Automatic or Ask me" setting, and the default is Ask me
   (user). Automatic is the user's own choice per step, and the start card says what it will
   send before the press (§5.11).
5. **A key or a gesture that writes to GitHub (call).** No key or gesture writes. A write is a
   button press, or a step that the user set to Automatic.
6. **Tokens spent on a PR the user never opens the queue for (user).**
7. **A taken-over PR that merges with no press (user).** It holds Jarvis's commits, so it
   always gets a MERGE? card, never the bot merge rule (§5.12).

## 3. Constraints

- **The core direction projects this design depends on.**
  - **P2, one state per item:** `status_of` and its typed waits. The review item's words
    (§5.9) come from it. `status_of` is not code yet.
  - **P4, five decisions and the feed:** the Review card is a sixth decision kind, and the
    "What happened" feed carries the lines of §5. The feed is not code yet.
  - Until those land, this design uses today's cell words, the item history and the batch
    report (call). The Review kind is added to P4's list of decision kinds, and P4's rule
    "Per item, the five decisions are the only card kinds" becomes six.
- **The protocol and the store.** New frames and new fields bump `PROTOCOL_VERSION` (49 today,
  `engine/src/protocol/mod.rs:89`). A new batch source kind, a PR item with no issue and a new
  flow kind change the store. The store's schema is 12 today (`engine/src/store/mod.rs:80`): the
  core direction project "PR" (its project for bounded resources, not a pull request) took it.
  This design takes the next free schema: whichever of P2 and this design lands first takes 13.
- **Design parity with the canvas "Jarvis user flow."** The Review desk adds boards to that
  canvas: the desk on the desktop and on the phone, the Reviews start card, the Review card,
  the confirm card of the batch approval, and the take-over. The controller draws them from the
  board "2+ · The Review desk, with grafts", and the maintainer reviews them before any HUD
  code (core direction §8.1). The state system of board 0.1 holds: colour says who acts, the
  word says what, motion says how urgent.
- **No organisation names** in the repository, its documents and its fixtures. Examples use
  "a teammate", "a bot", and repository names that mean nothing.
- **Tool facts checked on 2026-12-07:**
  - GitHub's `addPullRequestReview` takes a `commitOID`. An approval can be tied to the commit
    that Jarvis read. Not yet checked: what GitHub does when `commitOID` is not the PR's head.
    The plan checks it before the approval task. Also not yet checked: how one review carries
    inline comments (the deep review's draft, §5.7). The plan checks it before the deep-review
    task.
  - The search qualifier `review-requested:@me` includes requests to the user's teams.
    `user-review-requested:@me` returns only direct requests. Today all 27 open requests are
    direct.
  - Dependabot stops rebasing a PR once someone pushes extra commits to it, unless the commit
    message holds `[dependabot skip]`. A comment `@dependabot recreate` overwrites any edits.
  - GraphQL gives a bot's login with no `[bot]` suffix. The engine adds the suffix when the
    author's `__typename` is `Bot` (`engine/src/github/rating.rs:108-112`).

## 4. Approaches considered

Five proposals were drawn on the canvas and scored by an independent judge (simplicity and
reuse, morning speed, safety, token cost, fit with the decisions).

1. **Reviews are hive items (judge score 54, the judge's pick).** Each PR is one more hex
   under a Reviews chip. The verdict is a card in NEEDS YOU. TAKE OVER switches the item from a
   Review flow to a Tend flow in place.
   - For: almost no new screen; one mental model (a PR is an item).
   - Against: 27 requests flood the hive and NEEDS YOU beside the sprint's work, and the morning
     batch is slow. A flow change after the start is refused today (`FLOW_IS_FIXED`,
     `engine/src/domain/commands.rs:70`, refused at `:1055` and in `flow.rs:2177`).
2. **The Review desk (score 48).** A second page beside the hive, built for the morning batch:
   a dense list grouped by risk, ticked low-risk rows, one press approves them, single-letter
   keys, a diff panel, and a DESK tile in the hive.
   - For: the fastest morning; a read kept per head commit.
   - Against: a second page and a route; a hive tile that is not an item; a phone swipe that
     writes; a wrong "low" from the model is approved unseen.
3. **The review round (score 53).** A round card starts a mode that takes over the screen: a
   fast lane first, then one PR at a time, then a round summary.
   - For: the batch habit becomes one session with a clear end.
   - Against: the mode hides a blocked sprint item; a time estimate needs a speed model; all PRs
     are read at the start.
4. **The review deputy (score 43).** Jarvis learns from the review history whom and what the
   user approves with no text, and folds the queue into groups that the user signs.
   - For: few presses; a WHY line on each group; fixed rules that never group a risky PR.
   - Against: a learned trust model is a new concept to believe, needs a new store, and one
     wrong group approves many PRs.
5. **The PR map (score 42).** A second page with four lanes by who acts next, over every open
   PR that involves the user: reviews, the user's own PRs, bot PRs.
   - For: lanes computed from facts.
   - Against: answers a larger question than the one asked; more GitHub polling; a second main
     page.

**The pick (user).** The maintainer chose the Review desk (2) as the base, with ideas grafted
from the others. The judge had ranked it third. The record gives no reason beyond the choice.
The controller reads it as: the morning batch is the job, and the desk is built for it; the
judge's objections to the desk can be fixed by grafts (call, the controller's reading). Two
critics then reviewed a first combined version, one for simplicity and one for safety, and the
second version (this design) takes most of their fixes.

### Grafts taken (call)

- **From 1:** review requests are real engine items, each with one status, and the desk is only
  a view over them. It adds no second store.
- **From 1:** the entry is a Reviews chip in the existing chip row. There are no header tabs
  and no route.
- **From 1, changed by the critics:** TAKE OVER keeps the same item and the same PR, and pushes
  to the bot's branch. It runs the later steps of one review flow, so it needs no flow change
  and no second flow.
- **From 3:** the fast lane comes first, then one PR at a time. This is the whole layout of
  the desk.
- **From 3, changed:** the round summary is the report of the Reviews batch, not a new round
  object. A round is defined in §5.13.
- **From 4:** fixed rules with a reason on each row, made stricter: facts alone fill the lane.
- **From 2, 3 and 5:** a read is kept until the PR's head commit changes.
- **From 1 and 4:** a known dependency bot's bump of a lock file or a manifest gets a read by
  rule, with no model call.
- **From 5 and the judge:** batch-level cards in NEEDS YOU: the Reviews batch's own start card
  (an existing kind), and the confirm card of the batch approval (a new kind, §6).

### Grafts rejected (call)

- **5's lane of "my PRs that wait on others or CI":** a second source and more polling, for a
  question the user did not ask.
- **4's learned trust model and trust panel:** a new concept and a new store, and one wrong
  group approves many PRs.
- **3's full round mode, progress rail and time estimate:** the two parts of the desk give the
  same order, and the batch report gives the summary.
- **2's DESK hive tile, and a later REVIEW ×n fold:** the desktop hive has no folds
  (`ui/src/components/Hive.tsx:129`), so either one is a new cell kind that is not an item.
- **2's header tabs and route:** the chip is the entry.
- **2's diff side panel:** "See the diff", "Open the PR" and the deep review on demand cover the
  rare case. 81 % of reviews are approvals with no text.
- **2's phone swipe,** as a write and as a move: "Skip for now" and the next card that shows by
  itself cover it.
- **2's sort by risk or author, and its key:** the author is already on each row.
- **2's and 3's single-letter keys** (A, R, C, T, D, G, Shift+A): the HUD has no global keys
  today, and four of them would write to GitHub.
- **1's header bell:** a third place for the count.

## 5. The design

### 5.1 Entry and trigger

- **A new batch source kind, "PRs that request me or my teams" (user: the queue; call: the
  form).** It makes one growing batch, Reviews, as an iteration source makes a growing batch.
  Its chip sits in the existing chip row, in the existing form "Reviews · 0/27" (the first
  number counts ended items; a phone's chip shows no counts, `ui/src/model/batches.ts:2-4`). The
  header does not change, and the chip gets no new tone.
- **The source reads one search (call):** `review-requested:@me`, which holds the direct and
  the team requests (goal 2). It costs no tokens. A "you" or "team" label on each row is left
  out of version 1: all 27 open requests are direct. If the label is wanted later, it comes
  from the PR's own review requests, not from a second search.
- **The batch's own start card is the trigger for the reads (call).** Today a start card is
  asked when the ratings settle (`engine/src/domain/rules.rs:14432-14441`), a later card lists
  only rated items (`engine/src/domain/start_card.rs:1037`), and an item whose Class follows a
  PR always waits for a later card, whatever `new_items` says (`start_card.rs:341-345`). Review
  items get no rating (§7.2), so this design needs a new trigger (the card is asked when the
  search adds items) and a new row shape with no tier and no machine row (§5.15).
  - The card reads "START? · Reviews · 27 new". Its answers are the existing words, Start and
    Not now (`start_card.rs:113`, `:116`); Start here starts the reads. Its line says how many
    reads are kept and how many are by rule, so the user sees the cost before the press.
  - Because the trigger is a card in the engine, the desktop and the phone agree on it. A chip
    press only shows the items.
  - The Reviews batch is fixed at `new_items: Ask` (`engine/src/domain/workspace.rs:50`). Its
    value Start would start reads with no press, against anti-goal 6.
  - **The rate card is not used.** Today "Rate these n Items?" gates paid rating calls above
    `rateAskAbove`, 10 by default (`start_card.rs:1260`), and its own Not now closes the batch.
    Review items get no rating, so the start card is the one gate for paid reads, and a second
    card would cost a second press.
- **The notification (user)** is the start card's notification. PRs that arrive later get the
  next start card, as in any growing batch. A card that replaces an open card raises no
  notification today (`start_card.rs:22-25`), so PRs that arrive while the card is open ring
  nothing.
- **NOT NOW (call).** Today `engine/src/domain/answers.rs:2066-2080` holds two rules:
  - On the first card, Not now starts nothing and the items stay TODO. But no card is asked
    again, also when a new item comes, until a `batchSettings` document with `startAgain`
    (`start_card.rs:269`, `:738-748`, `:787`). No HUD control sends `startAgain`.
  - On a later card, Not now leaves every row out of the batch (`LEFT_OUT_ALL`,
    `answers.rs:2071-2073`). A left-out item that never started counts as skipped
    (`engine/src/domain/batch_report.rs:329`).
  - In daily use every morning's card is a later card, so today's rule would drop those PRs.
    For the Reviews source, the rule changes: Not now keeps the rows TODO, and the next start
    card lists them again. After Not now, a new item asks a card again (§7.7, §5.15).
- **The machine (user).** Reads and take-overs run on a machine that the repository's existing
  Tie names (`repo_setup.rs`, `MachineTie`). So the repositories of an employer run on the
  machine that the user tied to them, with the Claude seat of that machine. No new machine
  setting.
- **A repository that Jarvis does not know (user, 2026-12-07).** A review read needs a confirmed
  Setup, so the existing Tie picks the machine. The read runs in a clone on the tied machine.
  A repository that the user only reviews gets no Setup proof (the install and the checks on
  the default branch, core direction P4).
  - Today's rules act before the user opens the queue: the first item of a repository connects
    it (the Setup read, a `claude -p` call when the detection leaves gaps, and the setup card,
    `engine/src/domain/setup_card.rs:4-14`, `engine/src/domain/setup_call.rs:1-6`), and the tie
    `All` with no clone clones on the first ticked machine that is up
    (`engine/src/domain/repo_setup.rs:791-800`, `rules.rs:2983-2986`). A confirmed Setup gates a
    start, not a rating (`engine/src/domain/dispatch.rs:1457`).
  - So for a review item, the rule changes (call): its repository connects only after Start on
    the Reviews start card, so no token goes before the press (anti-goal 6). The Setup read
    needs a clone, so the order is: Start, the clone on the tied machine, the Setup read, the
    setup card, the user's confirm, the quick read. Nothing runs before Start. The setup card
    comes once per new repository. Its rows stay TODO until the user confirms the Setup, and
    no quick read runs before that. (Changed in Task 0 of the plan: an earlier text said that no
    clone is made before the confirm. The Setup read cannot run without a clone.)
- **Trade-off (call):** the chip alone reads nothing, so a morning costs one more press than
  "open the chip and the reads start". In return, the trigger is one fact that the engine sees.

### 5.2 The reads and their cost

- **A quick read runs as the rater runs (call):** one `claude -p` call with a schema and its
  cost cap. It counts in the machine-wide limit of model calls (`engine/src/work/places.rs`,
  core direction PR); it has no cap of its own. It takes no agent place and no worktree, and the
  usage hold and the pause apply. If it ran as a Worker, 27 reads would queue behind the
  sprint's agents.
- **Where it runs.** The rater runs inside the repository's clone (`engine/src/work/rate.rs:69-70`);
  with no clone it fails with "no local clone" (`engine/src/work/queue.rs:708`). A quick read
  that runs as the rater runs therefore needs a clone on the tied machine. That is the
  maintainer's choice (user, §5.1): there is no read path with no clone.
- **Its input:** the PR's description, the list of changed files, the diff stat, the check
  state, and the diff up to a fixed size cap.
- **Its output:** a summary of one or two lines, a risk level, a proposed verdict (approve,
  request changes or comment, never take over), and a draft text for a change request or a
  comment. In this document "proposed verdict" and "proposed answer" are the same thing.
- **A read is kept until the PR's head commit changes (call).** A reopened desk pays nothing for
  an unchanged PR.
- **A read by rule (call).** A known dependency bot's bump (§7.3) gets its read from the files
  and the bump kind, with no model call. A bump changes only lock files and manifests. This
  covers most of the 305 bot approvals.
- **A diff over the size cap** is never in the fast lane, and its read says so.
- **Cost:** about 16 to 27 short reads on a review morning, less the kept and the rule reads.
  A deep review runs only on demand, about 18 in 3.5 months. It is not an agent session: it
  costs one read-only `claude -p` per Claude reviewer (a cap of two dollars and 15 minutes
  each, `engine/src/domain/review.rs:225-228`), the command reviewers' runs, the checks' build,
  and a QA run only when the user asks for it (§5.7).

### 5.3 The desk

- **The desk is how the HUD draws the Reviews chip (call).** When the user selects the chip,
  the desk takes the hive column and the reactor column (about 900 px on a 1440 px window), and
  NEEDS YOU stays on the right.
- **Other batches under the Reviews chip.** Under one chip, another batch's cards do not show
  (`ui/src/model/questionQueue.ts:78-91`). The existing "Open questions on" line lists items,
  not batches (`ui/src/components/Elsewhere.tsx:13-27`). So the desk adds a new line that names
  the other batches with open cards, for example "Open cards on: Sprint · 2" (§5.15).
- **The desk head** shows "Reading 26 of 27" only while reads run, and nothing after.
- **Part 1, FAST LANE · n.** The rows that §5.4 lets in. Each row shows the title, the
  repository and number, a line of facts plus the read, and the author. There is no verdict
  column, because every row in the lane is an approval. The lane head has one gold button,
  APPROVE n.
- **Part 2, ONE AT A TIME · n,** oldest first. A row that a fact holds comes here with its
  reason in gold, from the closed list of §5.4. Each row shows a one-line read and the proposed
  verdict. A press on a row moves the NEEDS YOU focus to that row's card, as the selection of a
  hive cell moves it today (`ui/src/components/App.tsx:397`).
- **Keys (call):** arrows move, Space takes a row out of the lane, and Enter presses the
  focused button. No letter key exists, and no key writes by itself.
- **A row out of the lane by mouse and on the phone:** each lane row has a small "Not in the
  lane" button. The engine stores the choice, so the desktop and the phone agree.

### 5.4 The fast lane rules (call)

A pure engine function decides which rows enter the lane, from facts only. This section holds
all the rules.

- **A row may enter when:**
  - it is a known dependency bot's bump (§7.3) that changes only lock files and manifests; or
  - it changes only documentation or only test files, under a fixed size cap (§7.6);
- **and its checks are green.** "No checks set" and "no checks ran" are not green, as core
  direction P5 already says for a merge. Checks that still run are not green either.
- **A row never enters when** it is a major-version bump or a bump that fixes a security
  advisory (§7.5), or its diff is over the size cap.
- **The quick read can only take a row out,** for example when its risk is not low. It can never
  put a row in.
- **The user can only take a row out** (Space, or "Not in the lane"). A row that a fact holds
  cannot be ticked by hand: it goes to part 2 with its reason, and the user answers its card.
- **The hold reasons are a closed list:** "not a bump and not docs or tests only", "checks not
  green", "major-version bump", "security fix", "over the size cap", "the read says risk is not
  low", "the read failed", "taken out by you". A failed quick read holds the row as "the read
  failed" (the maintainer's ruling, 2026-12-10).
- **A bump has a size cap too:** a bump over 3 000 changed lines (additions plus deletions) holds
  as "over the size cap" (the maintainer's ruling, 2026-12-10).
- **Dropped:** a "public interface" rule. Without a path list per repository it is a model
  judgement. A later version may reuse core direction §8.7's row "no file under the given
  paths".

### 5.5 The confirm card of the batch approval

- APPROVE n opens a confirm card in NEEDS YOU, the same on the desktop and the phone (call). It
  is a new batch-level card kind (§6).
- **It lists every PR** as "repository #number title". There is no "+4 more".
- **It says what will happen:** "7 approvals with no text go to GitHub, in 5 repositories, each
  for the commit Jarvis read. Then the 3 bot PRs in web-app and engine-core merge by their
  Merge step."
  The engine names each repository in full (`acme/web-app`), not by its short name: two
  owners can have a repository of the same name (Task 15 review ruling).
- **The set is fixed at the first press (call).** A PR whose head commit moves after the read
  drops out, with a line that says so. It goes back to TODO, and the next start card lists it
  for a new read; nothing reads it again by itself.
- **At CONFIRM, Jarvis reads the checks again** and sends each approval with the `commitOID` of
  the head it read. A row whose checks are no longer green is not approved: it goes to part 2
  with the reason "checks not green".
- **A partial failure** keeps each failed row in the lane with its reason, and the line reads
  "5 approved, 2 failed".
- **Buttons:** BACK · ESC and CONFIRM n. The card opens with the focus on BACK, so Enter twice
  never approves with no look.

### 5.6 The Review card

- **The sixth decision kind, Review (user).** One card per PR in part 2, in the existing focus
  queue of NEEDS YOU: "REVIEW? 2 of 20 · PR #482", with "Skip for now" (call). After an answer,
  the next card shows by itself.
  - Today the focus queue holds only rating Questions, an open `choice` of an item with no
    Worker (`ui/src/model/questionQueue.ts:28-39`). Its filter grows to the Review kind.
  - "Skip for now" is the existing button (`ui/src/components/ChoiceCard.tsx:34`): it is one
    HUD's own state and sends nothing, so the desktop and the phone do not share it. The item's
    Skip command is different: it ends the item, and the user uses it to drop a request they
    will not review.
  - Review cards show only under the Reviews chip. Today the card of an item with no cell passes
    every chip's filter (`questionQueue.ts:85-90`); for the Review kind that changes, and the
    line of §5.3 counts them under the other chips.
- **It shows** the author, the size, the checks, the two-line read, the risk and the proposed
  verdict.
- **Its answers:** APPROVE, REQUEST CHANGES, COMMENT, and TAKE OVER on Dependabot PRs only
  (user, 2026-12-07; §7.4). The proposed answer is gold. The engine refuses a TAKE OVER answer
  on a PR that §7.3 and §7.4 do not allow, so the rule does not live only in the HUD.
- **REQUEST CHANGES and COMMENT** open a text field on the card, filled with the draft from the
  read (call). The user edits it and sends it.
- **Links:** See the diff, Open the PR, and Deep review, which runs only on demand (user). The
  deep review is in version 1 (user, 2026-12-07). Its draft shows on this card (§5.7).
- **After a change request,** the item waits on the author (WAITING FOR · @login). When the
  author asks for a review again, the new head commit gets a new read and a new REVIEW? card
  (§7.1). This covers the 47 PRs that got a change request and a later approval.
- **After a comment,** the item stays in the queue with no card. It waits for a new review
  request or a new head commit, as after a change request, and ends as §5.13 says.
- **A teammate's PR that the user approved** gets the existing MERGE? card when it is green
  (user).
- **No fix for a PR that is not taken over (call).** The repository's `otherPRs` option
  (`engine/src/domain/repo_settings.rs:62`) defaults to Follow, which sends fix Workers to a PR
  that is not the item's own, also after `CHANGES_REQUESTED` (`engine/src/domain/flow.rs:2815-2818`,
  `engine/src/domain/follow.rs:1023-1024`, `:1061-1068`, `:1136-1138`). For a review item that
  was not taken over, the follow is MergeOnly at most, whatever that option says: no fix round,
  no push, no conflict fix, no CI start. This is a new engine rule (§5.15).

### 5.7 Deep review

- **The deep review is in version 1, and it runs only on demand (user, 2026-12-07).** The
  entry is "Deep review" on the Review card, on the desktop and on the phone. The press starts
  it; nothing starts it by itself.
- **What it runs (user):** the repository's existing step-9 reviewers on the PR's head commit,
  then the repository's checks. The dev server and a QA run start only when the user asks for
  QA (call: a "Run QA" press on the draft, not a setting).
  - The reviewers are the repository's Feature flow's step 9, with its layered options
    (reviewers, blocks on). Protocol 10 moved the Setup's `review` row into the flows. The
    reviewers are the Claude reviewer (one read-only `claude -p`) and the command reviewers
    (codex, gemini or a typed command). A PR bot such as Copilot does not run: it acts on
    GitHub by itself. The Review request flow has no step 9, so the deep review reads the
    options of the Feature flow. (Changed in Task 0 of the plan.)
  - The run is today's `work::review::run_review` (`engine/src/work/review.rs:124`) with its
    prompt, its findings (`FINDING` lines, `review::merge`), its retries and its cost cap.
  - The checks are today's Checks step run (`engine/src/work/checks.rs`, `checks::commands_for`).
  - QA reuses the engine's QA server (`Work::ServeQa`) and the automated QA run
    (`engine/src/work/qa_run.rs`).
- **Where it runs (user):** in a read-only worktree of the PR branch, on the tied machine (§5.1).
  - The worktree is made as the planner's is made (`git worktree add`, `plan_base::add_argv`,
    `engine/src/domain/plan_base.rs:70-84`), at the PR's head commit, under
    `<clone>/.claude/worktrees/`. The clean up removes it when the item ends.
  - Every call and every `git` read runs under the agent's session lock, as step 9 does today:
    `gh` is signed out and no push reaches GitHub (`engine/src/work/review.rs:17-20`).
  - The diff is against the merge base with the PR's base branch. Today step 9 diffs against
    `origin/HEAD`; for a PR on another base that is new.
- **A head in a fork runs no code (user, 2026-12-07).** When the PR's head is in another
  repository, the deep review runs no install, no checks and no QA. Only the reviewers read the
  code in the worktree. The draft's summary says so, and the card offers no Run QA. A head in
  the same repository (a teammate's branch, a Dependabot branch) runs the install and the checks
  as above. The session lock stops GitHub writes, not other effects on the machine, so code from
  an unknown author never runs.
- **Jarvis never pushes to a teammate's PR (user).** A deep review has no Worker, no fix round
  and no push. Today step 9 sends its blocking findings to the Worker as a fix round; here they
  go into the draft only.
- **The draft (user).** The findings become a drafted review: a summary, and one inline comment
  per finding at its path and line. The draft shows on the Review card. The user edits the
  summary, edits or drops each inline comment, and then sends it as REQUEST CHANGES, COMMENT or
  APPROVE.
  - The proposed answer is gold (call): REQUEST CHANGES when a finding is of a severity that
    the step blocks on (the Feature flow's step 9 "blocks on" option), else COMMENT, else APPROVE when there is no
    finding.
  - The review goes to GitHub tied to the commit that was reviewed (`commitOID`), as the
    approvals of §5.5. The send follows the Verdict step's "Automatic or Ask me", but a draft
    always waits for the user's press (call): it exists so that the user edits it.
- **A new head after the deep review marks the draft stale (user).** The card then says that the
  draft is for an older commit, and "Deep review again" becomes the proposed answer (call). A
  send of a stale draft still ties the review to the commit that was reviewed.
- **The words (call):** while the deep review runs, the desk row reads WORKING · DEEP REVIEW
  (the sub-word is new). When the draft is ready, the row reads REVIEW? again.
- **The feed line:** "Deep review of PR #482: 3 findings. The draft waits on the Review card."
- **Not a flow step (call).** The deep review is a work order on the review item, as the QA
  card's "Run automated QA" press is. The review-request flow keeps its steps, so
  `FLOW_IS_FIXED` is not touched.
- **Cost:** see §5.2. The reviewer calls hold model places and the checks hold a build place
  (`engine/src/work/places.rs:4-16`); the usage hold, the pause and the write guard apply.

### 5.8 Take over

- **In version 1, TAKE OVER shows only on Dependabot PRs (user, 2026-12-07).** A reviewer never
  takes over a teammate's PR. The user's own PRs come later, with the design of a PR that
  closes no issue.
- **A taken-over PR always ends with a MERGE? card (user, 2026-12-07),** never by the bot merge
  rule (§5.12). It holds Jarvis's commits, and the flow has no review step and no QA step.
- **One flow kind, "Review request" (call).** The name differs from "Review", which already
  names step 9, Jarvis's own reviewers (`engine/src/domain/flow_step.rs:78-79`). Today the flow
  kinds are Code, Research and Brainstorm (`flow.rs:109-116`), so this kind is new.
  - Its steps: Quick read, Verdict, Issue, Workspace, Implement, Checks, Publish (push to the
    bot's branch, no new PR), Follow CI, Merge, Clean up. Today Issue is always step 1, and
    Publish is step 11, "open the PR"; both run here in a new place or a new form.
  - Issue, Workspace, Implement, Checks and Publish run only on take over. Follow CI (watch
    only) and Merge also run after an approval. Clean up runs at the end.
  - A step that runs only on one verdict needs a new run condition: `RunWhen` has none for a
    verdict today (the plan step's condition is `RatingAsks`, which reads the rating,
    `flow.rs:249-253`). So there is no second flow and no flow change after the start, which
    `FLOW_IS_FIXED` refuses.
- **The item keeps its id and its PR.** The agent pushes to the bot's branch, so no second PR
  exists.
- **What the Worker is told (user, 2026-12-07):** "Make the checks of this PR pass. Keep the
  change the PR makes. Change only what that change needs." The failing checks' names and log
  tails and the PR body follow, fenced as data. The text names no bot, so it works for any bot
  later; TAKE OVER itself stays Dependabot-only in version 1.
- **The drafted issue (user: only in repositories that keep an issue record).** The Issue step's
  existing creation option decides it per repository (`ui/src/model/settings/flows.ts:294`). It
  has three values: "draft and confirm" gives a Question card, "no issue" gives nothing, and
  "Create at once" writes the issue with no card (`flow.rs:310-316`). There is no new
  issue-record setting.
- **The bot after a take over (call, from the Dependabot fact).** Jarvis's commits leave out
  `[dependabot skip]`, so Dependabot stops rebasing and cannot overwrite the fix. The item then
  owns its branch, and its own follow-up handles conflicts. Jarvis never sends
  `@dependabot recreate` on a taken-over PR, and the item panel says that the command would
  overwrite the fix.
- **The feed line:** "Took over PR #471, Bump jackson: it now runs Workspace on the bot's
  branch."

### 5.9 The hive

- **A review item has no hive cell (call), except a taken-over item (below).** The Reviews
  chip, the start card and the desk rows carry it. This is a new rule for an open batch: today
  only items of a closed batch have no cell.
- **A taken-over bot PR becomes a hive item to follow up (user).** It stays in the Reviews
  batch and gets a hive cell (call, changed in Task 0 of the plan: an earlier text moved it out
  as a loose item). The cell shows in the hive under All, and under the Reviews chip the item is
  a desk row with the cell's words. Staying in the batch keeps its round, its report count and
  its reads with no new move and no loose reader for a PR. Its cell uses the existing words,
  for example WORKING · FIXING (`ui/src/model/cell.ts:124`). The Reviews report counts it as
  taken over, from the item history.
- **The words of a review item (call),** shown on the desk rows:
  - TODO before the read, and TODO · READING during it, as a rating reads TODO · RATING… today
    (`cell.ts:258`). The sub-word READING is new.
  - Gold REVIEW? when its card waits on the user. REVIEW? is new; REVIEW alone is already the
    sub-word of step 9 (`cell.ts:50`).
  - During a deep review: WORKING · DEEP REVIEW (§5.7). The sub-word DEEP REVIEW is new.
  - After a change request: WAITING FOR · @login (`cell.ts:152`).
  - After an approval: the words of a followed PR, for example WAITING FOR · CI (`cell.ts:157`),
    MERGE?, MERGED.
  - The proposals' APPROVED is dropped: it collides with APPROVED · READY TO MERGE
    (`cell.ts:33`, `:145-146`).

### 5.10 The phone

- The same chips, and the fast-lane head with APPROVE n.
- The same confirm card. It lists every PR with its repository.
- The REVIEW? card shows the proposed answer, MORE ANSWERS, See the diff, Deep review and "Skip
  for now". The deep review's draft shows on the same card.
  After an answer, the next card shows by itself.
- There is no swipe. No gesture writes (call).
- The phone uses the Remote HUD that exists. No new phone mechanism.

### 5.11 Writes and "Automatic or Ask me"

- **Every write that others see follows the step's existing "Automatic or Ask me" setting, and
  the default is Ask me (user).**

  | Write | Step | Default | What Ask me shows |
  |---|---|---|---|
  | Approval | Verdict | Ask me | the Review card, or the confirm card for the lane |
  | Change request, comment | Verdict | Ask me | the Review card with its text field |
  | Deep review's drafted review | Verdict | always asks (call) | the Review card with the draft |
  | Merge | Merge | Ask me | the MERGE? card |
  | Push to a bot's branch | Publish | Ask me | a card before the push |

- **A filed issue** does not follow that setting: the Issue step's "who decides" is fixed at
  Automatic (`flow.rs:192-201`). It follows the step's creation option (§5.8). TAKE OVER is
  itself the press, and Publish asks again before the push on Ask me.
- **On Ask me (call):** a press on a card is the answer. Only the batch approval has a confirm
  (§5.5).
- **On Automatic for the Verdict step (user, 2026-12-07):** Jarvis approves the fast lane by
  itself. The lane's rows are approved when their reads end, each tied to the commit it read
  and each with a feed line. There is no APPROVE n and no confirm card. The start card says so
  before the press, for example "Start reads 27 and approves the lane". Every other PR still
  gets a card. The setting follows core direction §8.3: a purpose that changes GitHub never
  becomes Automatic by default.
- **With the Verdict step and the Merge step both on Automatic (user, 2026-12-07),** a known
  dependency bot's green bump may merge with no press at all (§5.12). The user's press is then
  the choice of the two settings and Start on the start card.
- **A critic proposed to fix the Verdict step at Ask me.** Rejected (call): it would narrow the
  maintainer's decision that writes follow the per-step setting.

### 5.12 The bot merge rule

- **A per-repository rule may merge a green bot PR that the user approved (user).** The
  approval may be the user's press or the Verdict step on Automatic (user, 2026-12-07). With
  both steps on Automatic, a known dependency bot's green bump merges with no press at all.
- **The form (call):** it is the Merge step on Automatic in that repository's review-request
  flow. A fixed rule limits it to known dependency bots (§7.3). It is not a new setting row.
- **The Merge step reads the author (new engine rule).** Today `merge_step` (`follow.rs:1166`)
  merges any followed PR that is reviewed with checks, and the P5 rule "a PR that someone else
  opened" is design only, not code. The new rule: a PR whose author is not a known dependency
  bot always gets the MERGE? card.
- The merge stays bound to the head commit (`expectedHeadOid`), as every merge in Jarvis. That
  head is the commit that was approved, by a press or by Automatic; the rule fires only while
  the head is that commit.
- **A teammate's PR never merges by this rule (user).** It shows the MERGE? card.
- **A taken-over PR never merges by this rule (user, 2026-12-07).** It holds Jarvis's commits,
  so it always gets the MERGE? card. The rule covers only a PR with the bot's commits alone.

### 5.13 When an item ends, and the end of a round

- **An item ends (call)** when its PR merges or closes, or when the review request is
  withdrawn before the user reviewed (§7.1), or when the user skips it. A team request that
  another member met before the user reviewed is a withdrawn request for this rule. A
  taken-over item ends when its PR merges or closes, as a followed PR does.
- **A round (call)** is the time from a start card's Start to the moment when no review item of
  that start waits on the user. Items that wait on others do not hold it open.
- **The round summary (call)** is the report of the Reviews batch, for example "14 approved,
  1 changes asked, 1 commented, 1 taken over, 4 bot PRs merged by their repository's Merge
  step". The start card shows the counts of kept reads and reads by rule before the press, and
  the report shows them after.
- **What changes in the batch report (new, §5.15).** Today:
  - "All done for now" needs every item ended with nothing in flight
    (`batch_report.rs:482-503`, `:318-340`), so an item that waits on others holds it open.
  - A growing batch's report opens only on Close (`ui/src/model/batchMenu.ts:8-9`, `:191`).
  - Its outcomes are merged, skipped, blocked, closed and noPr (`batch_report.rs:82-95`).
    Approved, changes asked, commented and taken over are new.
  - The report and the chip count the batch's whole life. An item leaves the state only through
    a closed batch's Remove (`engine/src/domain/batch_remove.rs:152`). One Reviews batch that
    never closes keeps every review item, so the chip stops reading "0/27" after day 1.
  - So the round needs a new end rule, the new outcomes, a report that opens at the end of a
    round, and counts per round. A round is not its own batch (§8.2).

### 5.14 What it reuses

- The chip row, and the growing batch with its start card (with a new trigger and row shape,
  §5.1).
- The focus queue of NEEDS YOU with "Skip for now" (`questionQueue.ts`), with a filter that
  grows to the Review kind.
- The cell words, MergeCard, and the batch report (with new outcomes, §5.13).
- The rater's way to run a one-shot model call: schema, cost cap, the machine-wide model-call
  limit, the usage hold.
- The Issue step's creation option, as the per-repository issue record.
- The per-step "Automatic or Ask me" setting, and the Merge step's Automatic value for the bot
  rule.
- The follow's `OtherPrs::MergeOnly` behaviour, for a review item that was not taken over.
- The repository's machine Tie, and its confirmed Setup as the gate of a review read.
- For the deep review (§5.7): the reviewers of the Feature flow's step 9 and their run
  (`work::review::run_review`, `review::merge`), the Checks step's run (`work/checks.rs`), the
  QA server (`Work::ServeQa`) and the automated QA run (`work/qa_run.rs`), the planner's way to
  make a worktree (`plan_base::add_argv`), the agent's session lock that stops any push, and
  the guarded write path of `engine/src/github` (`write_outcome` under the write guard, sent
  with `work/writes.rs`'s `patiently`, as `add_comment` and `reply_to_thread` are).
- The Remote HUD for the phone.

### 5.15 What is new

- A batch source kind, "PRs that request me or my teams", and a PR item with no issue.
- A start card asked when the search adds items, with no rating, and a row shape with no tier
  and no machine row.
- For the Reviews source: Not now keeps the rows TODO, and after Not now a new item asks a card
  again (§5.1, §7.7).
- The Review decision kind, with four answers and a text field filled from the read; the engine
  refuses TAKE OVER where §7.3 and §7.4 do not allow it.
- The focus queue's filter for the Review kind, and Review cards only under the Reviews chip.
- The line on the desk that names the other batches with open cards.
- The review-request flow kind, and a run condition on the verdict for its later steps.
- The quick-read call, its cache keyed by head commit, the read by rule, and the diff cap.
- A pure engine function for the fast-lane facts, and the stored "Not in the lane" choice.
- The desk: how the hive and reactor columns draw the Reviews chip.
- The confirm card of the batch approval, and approvals tied to the commit that Jarvis read.
- Engine rules: a review item that was not taken over is followed as MergeOnly at most; the
  Merge step merges by itself only a known dependency bot's PR; a growing batch keeps a review
  item that left the search (§7.1).
- The round: its end rule, the new outcomes, the report at the end of a round, and counts per
  round (§5.13).
- A hive cell for a taken-over item that stays in the Reviews batch (§5.9).
- For a review item, the repository connects only after Start: the clone, the Setup read and
  the setup card come after Start and before the first quick read, and no quick read runs
  before the Setup is confirmed. No Setup proof for a repository the user only reviews (§5.1).
- The deep review (§5.7): its press on the Review card and its work order on a review item; a
  worktree at the head of a PR that Jarvis does not own; a diff against the PR's base branch;
  a run of the reviewers whose findings go into a draft, not into a fix round; the draft kept
  on the item with its reviewed commit, and its stale mark when the head moves; the draft's
  editor on the Review card (summary and inline comments); the "Run QA" press on the draft.
- The Verdict step on Automatic: the lane approved with no confirm card, and the start card's
  line that says so (§5.11).
- The words READING and DEEP REVIEW (sub-words) and REVIEW?.
- GraphQL calls: the search, `addPullRequestReview` with a `commitOID`, and with inline
  comments for the deep review's draft.
- **No new setting kind (call).** The new flow kind brings its own page of step settings per
  repository, as any flow kind does. The bot merge rule and the Verdict step's Automatic are
  values of the existing per-step setting.

## 6. Decisions this replaces

- **"No bulk approval exists: a card is read before it is answered"** (user-flow design §5.5,
  `2026-11-16-user-flow-design.md:300`). Replaced for the fast lane of the Review desk only
  (user: low-risk PRs are approved in a batch). Every other card is still read before it is
  answered. The fast lane keeps the rule's purpose: every PR in the batch is listed on the
  confirm card, and facts, not the model, put it there. With the Verdict step on Automatic, the
  maintainer replaced the confirm card too (user, 2026-12-07): Jarvis approves the lane by
  itself, and the start card says so before the press. Facts still put each PR in the lane.
- **"A PR that someone else opened" never counts as met for automatic merge** (core direction
  P5). Replaced by the maintainer for known dependency bots' PRs only, and only by the Merge
  step on Automatic in the repository's review-request flow (user). With the Verdict step also
  on Automatic, such a green bump merges with no press at all, still bound to the approved head
  commit (user, 2026-12-07). A teammate's PR still never merges by itself, and a taken-over PR
  always gets a MERGE? card.
- **"Per item, the five decisions are the only card kinds"** (core direction P4). Review is the
  sixth (user).
- **Core direction goal 1, "You decide at five moments per item only" (user).** For a review
  item, the Review decision is a sixth moment.
- **The batch-level card kinds of core direction P4** (START, Consent and the resource card)
  get a fourth: the confirm card of the batch approval.
- **§7.7 changes Not now for the Reviews source only.** Other growing batches keep today's rule.

## 7. Settled after the builder check (call, unless marked)

A builder read this design and asked nine questions. These are settled here. The maintainer
can overrule each one.

1. **The life of a review item.** GitHub removes a review request when the reviewer sends a
   review, so the PR leaves the `review-requested` search. The engine therefore follows a PR
   that entered the batch by the PR itself (its state, its head commit, its reviews), not by
   the search. Today an item that leaves a batch's scope is not kept: it ends as skipped with
   "left the scope", or done when its PR merged; its Worker stops, its worktrees are cleaned up
   and its Questions go (`engine/src/domain/probe.rs:203`, `:312-320`;
   `engine/src/work/poll.rs:2519`, `:2552`; `rules.rs:14348`, `end_gone`). This holds for every
   batch. For a review item, the rule changes: it is kept when the search no longer lists it.
   - After REQUEST CHANGES, the item waits on the author. A new REVIEW? card comes when the
     author asks for a review again, as GitHub does. A new head commit alone gives no card.
   - A moved head, or a new request with no new commit, gets its read at the next start card,
     never by itself.
   - A request that is withdrawn before the user reviewed ends the item.
   - The item ends when the PR merges or closes.
2. **No rating for review items.** The quick read takes the rater's place. A review item does
   not get a rating call, and its start card shows no tier and no machine row. So no token is
   spent before the user opens the queue (anti-goal 6). A take-over uses the model of the
   repository's Implement step, as an item with no rating would.
3. **What a bot is.** An author whose GraphQL `__typename` is `Bot`. A team's automation account
   that is a normal user account is a person. Version 1 trusts only a list of known dependency
   bots for the read by rule, the lane and the merge rule. In version 1 that list holds Dependabot
   only (user, 2026-12-07). Other bots get a model read and a card.
4. **TAKE OVER in version 1 is for Dependabot only (user, 2026-12-07).** Its behaviour is
   checked (§3). Other bots follow after their behaviour is checked. A taken-over PR always
   ends with a MERGE? card (user).
   - Ownership (call). A review request can come from a repository where the user owns only
     some paths, against the core direction non-goal of writing code in a path that another
     team owns. The ownership check before the push (core direction P3) applies. Until P3 is
     code, the confirmed Setup that every review read needs (§5.1) is the only gate.
5. **A major-version bump never enters the fast lane,** and neither does a bump that fixes a
   security advisory. Both go to ONE AT A TIME with their reason (§5.4).
6. **The size cap** for a docs-only or test-only diff is one fixed engine number, not a setting.
   Its value is left to the builder (§9).
7. **Not now on the Reviews start card.** Today the header is gold only while a card is open
   (`ui/src/components/Header.tsx:62-64`), so an answered Not now already turns nothing gold.
   The real change is §5.1's: for the Reviews source, Not now keeps the rows TODO, and a new
   item asks a card again.
8. **The user's own PRs** wait for the later design of a PR that closes no issue (user,
   2026-12-07, also for TAKE OVER).
9. **The boards come first.** The plan starts with the boards of this design on the canvas
   "Jarvis user flow", and the maintainer approves them before any HUD task (design parity).
   Engine tasks can run beside that. The source for the boards is board "2+" on the proposals
   canvas.

## 8. Decided by the maintainer after the reviews (user, 2026-12-07)

The maintainer accepted these five proposals:

1. **Start on the Reviews start card is "opening the queue"** (goal 3). The chip press starts no
   read. The trigger is one engine fact that the desktop and the phone share.
2. **One Reviews batch with counts per round.** A new batch each morning is not used. The builder
   checks the cost of the counts per round.
3. **The trusted-bot list is Dependabot only in version 1** (§7.3), for the read by rule, the fast
   lane, the merge rule and TAKE OVER.
4. **The wording in §6 stands:** three earlier rules and one goal are replaced, for the fast lane,
   for known dependency bots' PRs and for review items only.
5. **Before the repository goes public,** §1 drops the share of one teammate. The other figures
   stay. (Done in Task 0 of the plan: §1 and §4 no longer give the share.)

No question is open.

## 9. Left to the builder

- The names and the shapes of the new types, frames and fixtures, within the `jarvis-app`
  skill.
- The schema of the quick read, its prompt, its model and its cost cap.
- The list of lock-file and manifest names for the read by rule, and how a bump kind is read.
- The value of the diff cap for the quick read, and of the size cap for a docs-only or
  test-only diff (§7.6). The bump's size cap is 3 000 changed lines, and a failed read's hold
  reason is "the read failed" (the maintainer's rulings, 2026-12-10; §5.4).
- How often the source polls GitHub, within the existing poll of a growing batch.
- The exact words of each line and card, within the voice setting (core direction P6).
- The order of the plan's tasks. The plan (`docs/plans/2026-12-07-review-desk-plan.md`) sets
  it, with two changes from this design's first order (Task 0 of the plan):
  - The source and items come first, and the Review request flow kind comes right after the
    source, so the later tasks run on the right flow.
  - The fast lane and its confirm come before the deep review, because the lane is the daily
    use and the deep review is rare (about 18 in 3.5 months). Then come take over and the bot
    merge rule. The safe half of the bot merge rule (a teammate's PR never merges by itself,
    and no fix, push or CI start on a review item that was not taken over) lands before any
    approval can be sent.
