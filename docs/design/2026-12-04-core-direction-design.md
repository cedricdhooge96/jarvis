# The core direction: bounded resources, one state per item, five decisions, triage, and a live view

Status: approved by the maintainer on 2026-12-04, after a second independent review. It was
brainstormed with the maintainer on the same day.

Each decision is marked **(user)** when the maintainer decided it and **(call)** when the
controller chose it and the maintainer did not object. A (call) can be overruled.

This document sets a direction and an order for eight projects: P0, PR, and P1 to P6. Each
project gets its own short design (where this one leaves gaps) and its own plan before it is
built.

It does not replace the user-flow design (`2026-11-16-user-flow-design.md`). It changes that
design where it says so, and the user-flow design stays valid elsewhere.

The two pages made during the brainstorm are the pictures of this document:

- "Jarvis architecture map": the code as it was on 0e41ba5.
- "Jarvis: one state, five decisions": the mock-ups, corrected to match this document.

Both describe a base that is now about 65 commits old. §7 lists what changed, and P0 draws the
map again.

## 1. Intent

Jarvis works, but its core became hard to follow:

- One item's state is spread over five fields.
- The user can be asked 41 kinds of card.
- A real batch needed 17 kinds of manual step (issue #154).

The maintainer asked whether Jarvis still serves its two goals, and how to make it simpler
without throwing work away.

**Goal 1, guided work (user).** You name any work: an issue, an epic, a sprint's iteration,
a project. Jarvis takes it from the start to the merge.

- You never open GitHub, a terminal or an editor.
- The result is what you expected, for the lowest token cost that a good result allows.
- The AI does the work, but you still know what is built, why, and what it needs, at a high
  level.

**Goal 2, anyone (user).** Any person, any project, simple to start. Jarvis talks to each
person in their own way: very simple with no technical words, technical but short, or with
more explanation so that the person learns.

## 2. Goals, non-goals, anti-goals

### Goals

1. **You decide at five moments per item only (user):**
   - **The plan, only when the work needs one.** The rating decides this today
     (`engine/prompts/rate.md:45-58`), and that stays. Each item keeps its own plan, and a
     sprint gets no shared brief (user).
   - **Real product questions or doubts.**
   - **Design rounds,** until the UI is right.
   - **QA,** mostly automated. It is the last look at what was built.
   - **The merge.** It can be automatic when your rules are met.

   > **Replaced in part (2026-12-07).** For a review item, the Review decision is a sixth
   > moment. See `2026-12-07-review-desk-design.md` §6.

   Everything else about an item, Jarvis handles and reports. Some cards belong to a batch, a
   repository or a machine, not to an item (§5 P4): the sprint's START card (user, approved
   on 2026-12-04), consent for a repository, and the resource card.
2. **One state per item that the engine and the HUD both read.** No status is guessed from
   text.
3. **A live view of each agent (user).** You see what it reads, runs and changes, as you
   would in its terminal.
4. **Triage before the start (user).** Jarvis finds the issues that cannot start yet, and
   why, before it spends tokens on the work. Triage reads code, so it costs rating tokens.
5. **A voice setting (user).** It decides how Jarvis's text reads for you.
6. **Bounded resources (user).** A long-running Jarvis never fills the memory or the disk,
   never leaves processes running, and never loses ports, because everything it makes is
   removed (§5 PR).

### Non-goals

- **Removing features (user).** Every feature stays: machines, the Remote HUD, batches, the
  flow builder, Research and Brainstorm, command reviewers, cherry-picks, epics. Simplifying
  means changing the core and what reaches the user.
- **A sprint brief or a sprint goal (user).** Sprints are chaotic. Each issue is seen on its
  own.
- **Writing code in a path that another team owns (user).** Jarvis drafts an issue there and
  waits for it.

### Anti-goals

1. **A command proposed by AI that runs without the user's Yes.** This stays a rule
   (`setup_card.rs:27-30`).
2. **A merge the user did not allow.** Automatic merge exists only as a rule the user
   switched on, and the merge stays bound to the head (`pr_merge.rs:20-23`).
3. **A write that others see, sent before the user could read it.** This covers an issue
   filed, an issue assigned, and a card moved on a board, for work that Jarvis picked.
4. **A stronger model, or a fix round, spent on a fault that is not the agent's.**
5. **A status the engine stores but cannot know.** A stored `Working` with no session behind
   it caused #132.
6. **A resource that Jarvis made and nothing will remove (user).** Out-of-memory, a full
   disk, runaway processes and lost ports are failures of Jarvis, never of the user's
   machine.
7. **A removal of something Jarvis cannot prove it made.** A person's own Claude Code
   worktrees and sessions live in the same folders as Jarvis's.

## 3. Constraints

- **Repository rules** (`CLAUDE.md`):
  - No organisation names.
  - Scoped retesting.
  - Design parity with the canvas "Jarvis user flow". This direction changes the state
    system of board 0.1, so the canvas changes first (§8.1).
  - A frame change bumps `PROTOCOL_VERSION` (48 today).
  - A helper change bumps the engine's version and `HELPER_PROTOCOL` (9 today,
    `host/protocol.rs:45`). WSL and ssh machines then need the new helper.
- **The release and PR #201 have landed** (b3e22a0, aca339f). P0 and PR can start.
- **Claude Code hooks are off in Jarvis sessions unless a setting turns them on** (425d4d4;
  `worker.rs:1318-1326`). No project here depends on a hook.
- **No listener beyond loopback** (repository rule). A live view cannot rely on agents that
  push to the engine.
- **The store keeps 11 schemas readable** (`store/mod.rs:69-99`). Live items must survive each
  step.
- **Check tool facts first** (`CLAUDE.md`). Before a plan depends on `claude` or `git`
  behaviour, the controller runs it. The first such fact: what `claude stop` does to the
  background shells and the dev servers of a session (§5 PR).

## 4. Approaches considered for the core change

1. **Add the new status beside the old fields, then move over in steps.** Chosen (call; the
   reviewer proposed it). A pure function works the status out of today's fields, and the
   HUD reads it. After that, writers move from the free-text `next` line to typed reasons,
   one family at a time. Each step ships alone, every feature works at every step, and
   parallel agents stay out of each other's way. It is slower, and the old and new forms
   live side by side for a while.
2. **A new state machine as its own module, switched over flow by flow.** Rejected. It is
   cleaner, but two engines run in parallel while the 14k-line rules file is cut apart.
3. **A rewrite of the rules in one go.** Rejected. It is the most likely to break what works,
   and it collides with every agent in `rules.rs`.

## 5. The projects, in order (call; the maintainer did not object)

P0 and PR may run side by side: the PR audit was already made on the new `main`.

### P0. Map again

Draw the two pages again on the new `main`, and correct the stale claims (§7). P0 delivers
the corrected pages and a short list of what changed. The maintainer accepts it.

### PR. Resources stay bounded

**The rule (user).** Jarvis is a long-running app. It must never cause out-of-memory, a full
disk, runaway processes or lost ports because something it made was not cleaned up. This
covers agents, worktrees, dev servers after QA, and everything else it makes.

**The audit of origin/main (aca339f, 2026-12-04).** Clean-up after a merge or a skip is
careful, and so are the process groups, the timeouts and the teardown at exit. The rest
leaks. These gaps were checked in the code:

1. **Idle Worker sessions stay alive and take no agent place** (`rules.rs:262`,
   `idle_sessions`; `commands.rs:1343-1349`). Every item that waits on review, CI, QA or the
   merge keeps a `claude` process. Their number has no limit.
2. **No machine-wide cap on the heavy one-shot runs.** Checks, reviews, the QA author,
   automated QA, the plan review and the design check have no cap. Only ratings have one
   (3, `rating.rs:43`). Ten items that reach READY together start ten installs and builds.
   That is the pattern of the 2026-12-04 WSL hang.
3. **No disk or memory guard.** Nothing reads free disk or free memory in `engine/` or
   `shell/`.
4. **Ends that skip the clean-up:**
   - a PR closed while its issue reads done;
   - a merge on GitHub before the Yes;
   - a cherry-pick merge outside the follow-up;
   - "Leave it blocked".

   Their worktrees, branches and sessions stay, and their batch can never be removed
   (`batch_remove.rs:66`).
5. **A failed start orphans what it made.** This is the planner's pinned worktree, the
   item's branch, and a late `--bg` session (`rules.rs:9816`, `plan_base.rs:5-17`).
6. **Only the prompt stops the QA dev servers and the production previews.** The prompt
   says "stop every dev server you started" (`worker.frame.md:19`). The engine reads the
   ports (`read_ports`, `work/workers.rs:3089-3118`), but it never checks a port after a stop
   and never kills a listener. A leaked listener drops out of the 16-port pool.
7. **A kept worktree is kept for ever.** This covers the KEEP answer and "Keep worktrees
   after merge": there is no age limit, and the logs are never purged
   (`log_purge.rs:14-20`).
8. **The store never shrinks.**
   - Loose items never leave.
   - History has no cap.
   - Each commit rewrites the whole `store.json`.
   - `routing.jsonl` is never rotated (`routing_log.rs:5-7`).
9. **A helper killed for memory orphans every process group it started.** The next helper
   adopts a dev server that it cannot stop.
10. **Things that are never deleted:**
    - the helper's stage files, including each automated QA run folder with its own
      `npm install playwright` (`qa_run.rs:372`);
    - QA screenshots in `assets/`;
    - the `assets/pr-<n>` and `jarvis/flows-*` branches.
11. **No sweep.** The engine never lists the worktrees, `claude` rows or ports that no item
    names.

**The approach (call): one record of what Jarvis made, and a sweep that removes only what
that record names.** Gaps 4 and 5 exist because each path that ends an item must remember to
clean up, and five paths forgot. Another call per path fixes those paths and leaves the next
path to forget too.

- **The record.**
  - Extend the store's existing per-item record, `SessionLogs` (`log_purge.rs:5-8`; read by
    `batch_remove.rs:64-71`). Do not add a second structure beside it.
  - It already holds each session and job id, and whether its clean-up landed. It grows to
    every kind Jarvis makes: worktrees (the planner's too), branches, servers, stage
    folders, assets.
  - Each line records the owner item, the machine, the data folder, and how to remove the
    thing.
  - The line is committed before the thing is made, as the rules already commit the patch
    before the work runs.
  - This takes the store's schema 12 (P2 then takes the next one).
- **The sweep.** It runs at start, at each helper connect, and on a timer.
  - It compares the record and reality on each machine: `claude agents`,
    `git worktree list`, the listening ports, the folders, the assets.
  - It removes by itself only what the record names and what belongs to an ended item. It
    uses today's clean-up, with the same unpushed-work rule.
  - Anything else that looks like Jarvis's goes on the resource card, always. Examples: a
    `gh-*` session or a `.claude/worktrees/gh-*` folder that the record does not name. A
    person's own `claude --worktree` lives in the same folder (anti-goal 7).
  - It touches nothing younger than a minimum age, so it never sweeps a start that is in
    flight.
  - A machine that does not answer is "unknown", never "absent" (as for ports today,
    `work/workers.rs:3086-3088`).
  - It ships in two steps:
    1. It only reports, on a resource panel.
    2. One release later, it removes what the record names.
- **The resource card and panel (machine level).**
  - The panel shows each machine's sessions, worktrees with their size, servers and ports,
    and the free disk and memory. Users cannot trust a bound that they cannot see.
  - The card asks about everything that is not named, and about kept worktrees past their
    age: "Remove N kept worktrees (X GB)?".
  - A command "Remove everything Jarvis made on this machine" exists. It shows the list
    first.
  - A remote device may not remove.
- **The guards.**
  - The helper's probe reports the free disk of each clone folder, the available memory
    (not the free memory), and memory pressure where the system gives it.
  - Under a floor, new starts, installs, checks and previews wait. They wait with
    `StartWait::Disk` and `StartWait::Memory`, added to today's typed wait
    (`question.rs:381`, carried in the snapshot's `holds`). P2's `Wait` grows out of
    `StartWait`.
  - Running work is not stopped under the floor.
  - On WSL, the helper also reads the Windows side: the virtual disk's host drive, and the
    VM's memory limit.
- **The caps.**
  - There are two machine-wide limits. Builds and checks have one. Model calls (reviews, QA
    author, plan review, design check) have the other.
  - Working Workers count in the build limit. Their builds run inside their sessions.
  - The defaults come from the machine's memory, and each limit is a setting.
  - A call that waits for a place waits with a named fact. It never waits in an unnamed
    semaphore.
  - On Linux, each Worker and each server may run in a cgroup scope with a memory limit
    (`systemd-run --user --scope`), when the system has it. Without a hard limit like this,
    "never cause OOM" is only admission control.
- **Sessions.**
  - Every follow-up message already resumes a copy under a new id (`worker.rs:1339-1352`).
    So an idle session's process is never used again, and stopping it costs no tokens.
    `idle_session_stop` exists (`commands.rs:1350`).
  - A session is stopped when its turn ends. "Turn ends" means a result line (READY, QA,
    FIXED, QUESTION, BLOCKED). It does not mean a usage-limit cut or a wait on a permission
    prompt (`item.rs:132-135`).
  - **The QA server moves from the agent to the engine.** The engine starts it through the
    helper's `serve` call, which already has a process group, a start timeout and a port
    read (`helper/serve.rs`, `work/workers.rs:2931-2990`).
    - It starts when the QA step needs it, and it stops when the QA card is answered, or
      after a time with no use.
    - Then no session must stay alive for QA, and gap 6 goes away by construction.
    - Until then, a session that serves QA is the one exception, and it counts in the cap
      of sessions that are alive.
- **Processes.**
  - The helper writes one file per call, with the pid, the process group, the boot id and
    the start time. The files are scoped to the engine's data folder.
  - The next helper kills only the recorded groups whose boot id and start time still match.
    A pid that the system gave to another program is never killed. Neither is the call of a
    second Jarvis on the same machine.
  - Do not use a Linux parent-death signal. It fires when the thread that started the child
    ends, not the process. macOS has none, and Windows already uses job objects
    (`helper/exec.rs:715`).
- **Files.**
  - Delete a QA run folder after its screenshots are read.
  - Collect the assets that no doc and no Question names.
  - Delete `assets/pr-<n>` at the clean-up.
  - Rotate `routing.jsonl` by size, and keep a fixed number of files.
  - Archive ended items older than N days into rotated archive files, with a fixed total
    size.
  - Cap the history lines per item.
- **Also in scope:**
  - Docker containers and background shells that a Worker or a dev server starts.
  - What Jarvis made on a machine that the user removes from Jarvis, or that never comes
    back.
  - Old helper binaries on WSL and ssh machines.
  - The Tailscale Serve handler after a crash or an uninstall.
- **The stopgap.** Gap 4 (send the clean-up from every end path), the QA run folder and the
  rotation of `routing.jsonl` may go through the normal issue flow before this project. The
  sweep replaces the per-path calls later. They are a stopgap, not the design.
- **Acceptance.**
  - After every end path of an item, the sweep finds nothing to remove.
  - N items that reach READY together never pass the build limit.
  - Tests with the fakes prove both.

### P1. The live agent view

**What the user sees (user, mock "Watch the agent at work").** The item panel shows:

- a "Now" line: what the agent does now;
- a stream of what it reads, runs and changes, with times;
- a switch between Plain and Full;
- MESSAGE THE AGENT and STOP THE AGENT.

**How (call, from the review):**

- **The helper frame.** A new helper frame, "events since this offset", is asked every 1 to
  2 seconds, and only while an item panel is open. It reads the session's transcript file as
  it is written. The helper already reads from an offset and keeps the parse
  (`helper/transcript.rs`).
- **Plain** shows one line per action: the tool and its target, for example "Ran pnpm test:
  2 failed". The event is small: time, kind, tool, target.
- **Full** adds the output, cut short. It is fetched per event, and by default it is shown on
  the desktop only, because transcripts hold file contents and command output. The phone
  shows Plain only.
- **The "Now" line** is the agent's own last words: the first line of its last text. No line
  is written by a model.
- **The stream stays out of the state.** It is its own frame, never in the snapshot and
  never in `store.json`.
- **The MESSAGE THE AGENT button.** Its help says that the button stops the session and
  resumes it (`relay.rs`).
- **Later, not in version 1:**
  - Plain-language summaries: each one is a paid model call.
  - Subagent events in the stream. The helper already reads subagent transcripts for the
    token count (4a189bf).
- **Impact:** the helper's frames, `HELPER_PROTOCOL`, the engine's version, the new helper
  on WSL and ssh machines, and `PROTOCOL_VERSION`.

### P2. One state per item

**The model (call, after two reviews).** The engine stores facts and works out the status.
It never stores the status itself.

- **`step`: the flow step.** `FlowStep` grows to cover what runs today with no step: Design,
  Research's investigate and report, and Brainstorm's questions, approaches and design
  (`flow_step.rs:25-51` against `:59-104`). `FixRound` stops being a step and becomes a
  recovery of the step that sent it.
- **`status_of(item, observations) -> Status`,** a pure engine function, sent in the
  snapshot. Its values:
  - **NeedsYou { cards }:** a non-empty set of open cards. For example, a dispute asks one
    card per finding.
  - **Done** or **Skipped:** stored facts, not observations.
  - **Parked { wakes_by }:** the user said "not now", "wait" or "leave it blocked". No card is
    open, and the item does not run when its waits clear.
  - **Unknown { host, since }:** the status needs an observation that is missing, because a
    machine is down or the engine restarted and has not read the agent again. Agent places
    and the try clock count this differently from a wait.
  - **Recovering { from, round, of, cause }:** a fix round, the same step again, or a
    stronger model. A fix after a human review comment is normal work, shown as Running, not
    as trouble.
  - **Running:** an agent or the engine works on the step. This is observed, never stored.
  - **Waiting { waits, then }:** a set of typed waits, plus the work that runs once they
    clear. Examples: usage reset at a time, an issue that must merge, a free agent place, a
    person or CI on the PR, low disk or memory. The HUD shows the wait that ends last, or
    the one with no end. An item that waits for a merge elsewhere is Waiting, whether its
    machine is up or not.
  - **Stuck { line }:** temporary and untyped. It exists so that step 1 can project every
    state of today with no rule change, for example the about 37 writers of
    `Class::Blocked`. Its count going to zero is the measure of step 2.
- **Which status wins:** when several are true, the list above is the order, from
  NeedsYou down to Waiting (§8.5).
- **Pause** stays a workspace overlay, not an item status. An item can be Running while the
  workspace is paused (`rules/pause.rs:1-2`).
- **Waits that only the user can end** (clone failed, two GitHub accounts, a machine not
  ticked, the dev server, the setup) point to a repository-level or workspace-level card.
  Many items may point to it, so 15 items do not show 15 cards.
- **A person or CI on a PR** is a wait with a `since`, and with an "ask me after N hours"
  rule. Without the rule, a sprint that does not finish stays hidden.
- **Clean-up decisions** are not NeedsYou of the item. They are on the machine's resource
  card (PR), and the item is Done, with a "kept" note.
- **Cherry-pick:** a child item with its own step and status. **Umbrella and epic:** a
  roll-up of their children, plus their own close card. Neither is forced into the values
  above.

**The rules the HUD can trust:**

- An item has one status.
- Every wait names its fact.
- NeedsYou always points at cards.
- All text is made from the typed state, which lets the voice setting apply to it later
  (P6).

**The steps (call):**

1. Add `status_of`, `Stuck`, and a `Wait` that grows out of `StartWait`, as a projection of
   today's fields. Pin them with shared fixtures. Make the HUD read them in place of the
   status that `cell.ts` works out on its own. Change neither the store nor the rules.
2. Move the writers of `next` (about 250 outside tests) and of `Class::Blocked` (about 37) to
   typed reasons, one family at a time, holds first. `held_now`'s parse of the text then goes
   away (`dispatch.rs:1443-1480`). The larger flow step and the fix round change the store,
   in the schema after PR's.
3. Add a `purpose` field to Question, in place of the id prefixes and the `evidence` strings
   (`ui/src/model/questionCard.ts:188-198`).
4. Retire `Class` and `WorkerState` as stored truth only after the steps above, and never in
   one step.

### P3. Triage and the sprint start card

**What the user gets (user):**

- When Jarvis picked the set of issues (an iteration, a board view, an epic), the start
  shows one START card. It lists:
  - the issues;
  - the model for each;
  - the estimated tokens against the usage window;
  - what is left out.

  You press START once.
- When you named the issues yourself, there is no card. The feed lists what started.
- Before that card, triage sorts each issue into one of four groups:
  - **Ready.**
  - **Needs work in a path you own first.** Jarvis proposes the prerequisite as an issue, or
    as a sub-issue in this sprint, ordered first. Your item waits for it to merge.
  - **Needs another team.** Jarvis drafts the issue in the path or repository that the other
    team owns. Your START files the issue and links it as "blocked by"
    (`link_blocker.graphql`). Your item waits until that issue is closed, and the feed tells
    you when it is.
  - **Needs your answer.** A real product question.

**Examples (user, kept free of organisation names):**

- A frontend repository whose API lives in a platform repository that a backend team owns.
  A missing endpoint gives a drafted issue in the platform repository, and the frontend item
  waits for it.
- A model repository where the user owns only the visualization folder. A visualization that
  needs extra JSON data from the model code gives a drafted issue in the same repository for
  the model team, and the item waits for it.

**Ownership (user): CODEOWNERS is the source.**

- A path whose owners include the user, or a team the user belongs to, is the user's.
- When the repository has no CODEOWNERS file, or the file names no path for the user, the
  whole repository is the user's (user). The setup says so: "CODEOWNERS names no path for
  you here: Jarvis treats the whole repository as yours."
- No new ownership setting. The engine needs a CODEOWNERS path matcher: today CODEOWNERS only
  picks reviewers.
- **The engine checks the diff before the push.** A change outside the user's paths does not
  start a fix round (anti-goal 4). It becomes a Question with the files listed: draft an
  issue for that team (recommended), or keep the change in the PR for their review.
- **The rule fails closed (call).** When CODEOWNERS names teams and Jarvis cannot read the
  user's team membership, for example because the token may not read the organisation's
  teams, the setup asks. It never assumes the whole repository.
- **Files that no CODEOWNERS rule matches** follow the repository's default: the user's when
  the file names no path for them. Shared files that a change must touch, such as lock files
  and generated types, are listed on the Question, not failed.

**How (call):**

- **Triage extends the rating.** It is not a second pass, which saves tokens.
- **Related repositories** are inferred from the code (API clients, OpenAPI files, base
  URLs), proposed in the repository's setup, and confirmed by the user.
- **The rating reads a related repository read-only,** to check whether what the issue needs
  already exists.
- **Triage adds dependencies that nobody has written down yet.** Jarvis already reads
  GitHub's "blocked by" and sub-issue links (`read_issues.graphql:17-19`).

### P4. Five decisions and the feed

**The cards.**

- **Per item, the five decisions are the only card kinds (user):**
  - Plan.
  - Question. This includes the safety cards that must stay: permission, the repository's
    flow file, and your own gate steps.
  - Design.
  - QA.
  - Merge.

  > **Replaced in part (2026-12-07).** Review is a sixth card kind, for review items only. See
  > `2026-12-07-review-desk-design.md` §6.

- **Per batch, repository or machine, there are three more (call):**
  - **START,** for a sprint or another set that Jarvis picked (P3).
  - **Consent,** for a repository that only an issue connected, or a setup row that AI
    proposed (below).
  - **The resource card** (PR).

  > **Replaced in part (2026-12-07).** The confirm card of the batch approval is a fourth
  > batch-level kind. See `2026-12-07-review-desk-design.md` §6.

**The feed (user, mock "What happened").** It shows everything else, with an undo where an
undo makes sense.

**Corrections from the reviews (call):**

- **Stay decisions:**
  - **The issue draft:** an issue cannot be taken back. It shows inside the plan when there
    is one, or as a Question.
  - **The writes of an On Hold:** an issue in another repository, a comment, a card move.
    The wait itself is told. A told wait becomes a Question after a time, because false
    blocks happened (#137, #154).
- **The dispute card** becomes told only with limits:
  - one dispute per finding;
  - a maximum per item;
  - a blocking finding is never dropped by itself;
  - every waiver is listed on the Merge card.
- **The setup card stops being a gate, but gains a proof.**
  - The proof runs install and the checks once on the untouched default branch. It runs only
    rows whose source is Found, Default, My default or Set here.
  - Any row that AI proposed, such as the dev server, keeps one consent Question (anti-goal
    1).
  - If the proof passes and the user connected the repository, the setup is confirmed with
    no card, and the feed says so.
  - If it fails, one Question goes to the repository.
  - A repository that only an issue connected still asks for consent.
  - The proof runs through PR's caps and disk guard, and its worktree is in PR's record.
  - Its result is kept per default-branch commit. P5 reuses it: "a check that also fails on
    the default branch".
  - A dev server that does not start falls back to "none". It does not hold the repository.
- **"Replace the earlier branch"** is told only when every commit on that branch is
  Jarvis's.
- **Clean-up** keeps work by default. The decisions are on the machine's resource card (PR),
  and the feed shows each line with Show. A remote device may not remove.
- **"Rate N items"** is already a setting (`rateAskAbove`). Keep a hard cap, and offer "Rate
  the rest" in the feed.
- **The table of 41 is not complete.** Also map:
  - the umbrella close confirm;
  - the CI card's "approved PR waited over an hour";
  - the loose item's start card and the later gate;
  - the design check's differences (#138);
  - clone failed;
  - device pairing.

**The feed needs levels:**

1. It changed GitHub or your disk.
2. It acted, with an undo.
3. Information.

Lines are grouped per item, and the feed lists which actions can be undone. Without this, 14
told kinds times 15 items is the new noise.

**How (call):** move one purpose at a time to "told", each behind a setting, safe ones first.
Each setting's default stays today's behaviour until the purpose is proven (§8.3).

### P5. Recovery and automatic merge

**Recovery (call, after the reviews):**

- **Classify the failure before spending tokens.** An environment fault waits, or runs again
  on the same model. Environment faults are:
  - usage;
  - a machine;
  - a command not found;
  - CI that did not start;
  - a check that also fails on the default branch (P4's proof).
- **The same failure text twice** ends the fix rounds early.
- **At most one stronger-model try per item,** inside a token budget per item that the user
  sets. This changes today's behaviour: `MAX_ESCALATIONS` is 2 (`routing.rs:634`). At the
  highest allowed model, go to the Question at once.
- **When recovery is spent, one plain Question** says:
  - what was tried: rounds, models and tokens;
  - the failing command and its last lines;
  - the evidence, as a file and a line;
  - the result and the cost of each option;
  - that the branch is kept.

  The first Question on a step offers Try again, Give a hint, Take over and Skip. Try again
  stays, as the way out of engine defects (#154 rows 8 and 13). An answer grants one round.
  A second Question on the same step offers only Take over, Skip, or Leave it (Parked: the
  session is stopped, and the worktree and branch are kept under PR's age rule).
- **The step's "If it fails" setting** (Stop, Retry, Ask me, Skip; `rules/if_fails.rs`) stays
  a feature. Each of its values is mapped onto this policy, so no setting is lost.

**Automatic merge (user: possible when criteria are met; call: the form):**

- It is off by default, and set per repository (§8.7).
- The merge stays bound to the head (`expectedHeadOid`).
- Some conditions never count as met:
  - no checks set;
  - "no checks ran";
  - a reviewer that did not run;
  - a waived finding;
  - a skipped step;
  - skipped QA;
  - a PR that someone else opened.

  Each of them turns the item back into a Merge card that lists it.

  > **Replaced in part (2026-12-07).** The last condition does not hold for a known dependency
  > bot's PR, and only with the Merge step on Automatic in the repository's review-request
  > flow. A teammate's PR still never counts as met. See `2026-12-07-review-desk-design.md` §6.

### P6. The voice setting, and any project out of the box

- **Voice (user):**
  - It is set per person: simple and plain, technical and short, or explained, for learning.
    A workspace has one person, so it is stored per workspace (§8.8).
  - It applies to every text that Jarvis writes for the person: the rating's summary, plans,
    questions, the feed, reports and cards.
  - The HUD's own words come from the typed state (P2).
  - Agent-written text gets the voice as an instruction in its prompt.
- **Any project (call, from the map):**
  - Detect more languages: Go, Java, Ruby, .NET, and pip without uv or poetry.
  - Run Python checks inside the project's environment (`uv run pytest`).
  - Let a check command use a shell when it needs one.
  - Install and sign in to `gh` on a Mac, and give a clear path for native Windows.
  - A wrong guess leaves a value empty. It never holds a repository.

## 6. What the goals still need, across projects

- **Quality evidence on the QA and Merge cards:**
  - which checks ran, or "no checks set";
  - the review's findings and waivers;
  - skipped steps;
  - the QA result;
  - each "Done when" line against its evidence;
  - work done by hand.
- **Tokens per item, shown to the user.** `main` counts them (0227ecb), but shows them only
  in the batch report. Put them on the item panel and on the cards, with recovery spend apart
  from normal spend. Show an estimate on the Plan card and on the START card.

## 7. Facts that changed since the map (verified 2026-12-04)

- **`main` is about 65 commits ahead of the map's base,** and `PROTOCOL_VERSION` is 48.
- **A usage-limit stall is now handled.** The engine frees the agent place, stops the try
  clock, shows "PAUSED · USAGE LIMIT", and resumes after the reset (#132, #136).
- **When CI does not start,** Jarvis starts it once, then asks the CI card (#152).
- **Each Retry writes its reason in the history.**
- **A setting keeps worktrees** and asks no clean-up card.
- **Hooks are off** in Jarvis sessions unless a setting turns them on.
- **`MAX_ESCALATIONS` is 2,** at `routing.rs:634`.
- **A dispute stops on a user card,** so no dispute loop runs on its own today.
- **The engine reads the Worker and dev-server ports** on every machine that is up
  (`work/workers.rs:3089-3118`).

## 8. Settled after the builder check and the second review (all (call) unless marked)

1. **The canvas.** Each HUD project starts with a task that updates the canvas "Jarvis user
   flow": the boards of what it shows. The controller makes the change, and the maintainer
   reviews it before any HUD code. Until then, the reference is the mock page "Jarvis: one
   state, five decisions". Engine-only work may start before the boards: PR's record and
   sweep report, P1's helper frame, and P2 step 1's projection.
2. **Scope.** This document is the direction for all eight projects, and its approval also
   approves the (call)s in it. The next plan covers P0 and PR, and P1 follows. Each later
   project gets a short design of its own, brainstormed with the maintainer and approved by
   them, before its plan.
3. **When a told purpose becomes the default (P4).**
   - Its setting ships with today's behaviour. The maintainer turns it on in their own use.
   - The default changes after at least two batches, or two repositories, with a minimum
     number of lines of that purpose and no correction. A press of undo counts as a
     correction, and so does a line in the batch report's "Done by hand".
   - The plan's acceptance record changes the default, with the maintainer's sign-off.
   - A purpose at feed level 1 (it changed GitHub) never becomes told by default
     (anti-goal 3).
4. **Live view version 1 (P1).** As P1 says: Plain is the actions, Full adds the output, the
   "Now" line is the agent's own first line of its last text, no model writes a line, and
   the phone shows Plain only.
5. **Which status wins (P2).** When several are true, the status the user sees follows this
   order:
   1. NeedsYou
   2. Done or Skipped
   3. Parked
   4. Unknown, only when the status needs the missing observation
   5. Recovering
   6. Running
   7. Waiting
   8. Stuck, only while step 2 is not done

   The other facts still show in the item panel. For example, an open permission card while
   CI is pending shows NeedsYou, with "CI pending" under it.
6. **The START card (P3)** is a batch-level card, beside the five item decisions (P4). It
   keeps the gold START? of board 0.1.
7. **Automatic merge (P5).** Its rules are set per repository, like the merge method.
   - The rules that the user can switch on:
     - CI green;
     - review passed with no open finding;
     - QA passed, or not needed;
     - no file under the given paths;
     - fewer than N changed lines.
   - The token budget per item uses the same unit and the same estimates as the five-hour
     budget of issue #96 (`token_budget.rs`).
8. **Voice (P6).** It is set per person (user), and stored per workspace, because a workspace
   has one person. The phone is the same person.
9. **Owned paths when CODEOWNERS gives the user none (P3) (user).** The whole repository is
   the user's, and the setup says so. When team membership cannot be read, the setup asks
   (call, P3).

## 9. Open for the P0 and PR plan

The plan decides these, from these starting proposals (call):

- **Where the record lives:** in `store.json`, as an extension of `SessionLogs` (schema 12).
  The record of an ssh or WSL machine lives in the engine's store too. The helper's pid files
  stay on that machine.
- **The sweep's minimum age:** 10 minutes. It runs at start, at each helper connect, and
  every 15 minutes.
- **The floors:**
  - disk: 10 GB free, or 5 %, on each clone folder;
  - memory: 2 GB available, or memory pressure that the system reports as high.

  The probe reads them at each agents poll and before each start.
- **The caps:** the build limit is a machine's memory divided by 4 GB, at least 1. The
  model-call limit is 4. Both are settings in Machines.
- **Retention:**
  - Archive ended items after 30 days.
  - Keep 500 history lines per item.
  - Rotate `routing.jsonl` at 10 MB and keep 3 files.
  - Kept worktrees go on the resource card after 14 days.
  - The batch report reads archived items.
- **The `claude stop` fact.** Check what it does to a session's background shells and dev
  servers before the plan's session tasks.
- **Impact:** schema 12, `HELPER_PROTOCOL`, `PROTOCOL_VERSION`, the engine's version, and
  the new helper on WSL and ssh machines.
- **Acceptance:** as listed in PR.

## 10. Left to the builder

- The names and the shapes of the new types, frames and fixtures, within the `jarvis-app`
  skill.
- The poll interval of the live view, the cut length of full output, and the event kinds.
- How triage infers related repositories, and the schema of its extra output.
- The exact wording of each told line, within the voice setting.
- The order of the families inside P2 step 2, and of the purposes inside P4, beyond "holds
  first" and "safe first".
