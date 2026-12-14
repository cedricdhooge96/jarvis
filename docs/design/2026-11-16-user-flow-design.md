# The Jarvis user flow, from nothing to done

Status: approved by the user, 2026-11-16. Brainstormed with the user on 2026-11-16.
The picture of this design is the artifact "Jarvis user flow"
(<https://claude.ai/artifact/HtbWVw2mDJQ2YcLZ8csKpV>): one board per screen, numbered as in §5.
Where this document and the artifact differ, this document wins and the artifact is wrong.

Each decision below is marked **(user)** when the user decided it and **(call)** when the
controller chose it and the user did not object. A (call) can be overruled. "Approved as
drawn" means the user approved the controller's board for it. Phases are named MVP and P1 to
P6 (§9).

## 1. Intent

Jarvis grew from a personal skill into a native app. It works well for its author, who has
profile files and two organisation-specific worker skills. For anyone else it does not: there
is no public download, no setup, and without a profile and a skill a Worker gets one sentence
of instruction.

This design defines the experience as if Jarvis starts today: a developer who has never seen
it finds it, installs it with one command, connects machines and repositories, and directs
many coding agents from one screen until their work is merged. No profile and no agent skill
is needed. Every step of the work is built into the app and can be configured.

**Who it is for (user):** a developer. They have a machine, an account on a code host, and a
paid plan for at least one agent tool. They may have no agent CLI installed, no `gh`, no clone
on disk and no board.

**The promise (user):** one screen to direct many agents. The user is the lead. Jarvis shows
every agent, brings the decisions to the user, and does the rest.

## 2. Goals, non-goals, anti-goals

### Goals

1. **Plug-and-play.** A new user installs Jarvis, passes a tool check, connects one repository
   and gets a merged pull request, with no profile, no skill and no terminal after the install
   command.
2. **The work flow is in the app.** What the skills `gh-issue-implementation` and
   `fix-github-issue` do today (claim, plan, branch, implement, checks, review, QA, PR, fix
   rounds) is a flow of built-in steps that the engine runs.
3. **Every step is configurable** in the HUD: on or off, who decides, the model, the user's own
   instructions, when it runs, what happens when it fails, and the user's own steps between the
   built-in ones.
4. **Adapters.** The agent tool and the code host sit behind adapter contracts. This phase
   ships Claude Code and GitHub. Codex, GitLab and others fit later without a change to the
   flow or the HUD's words.
5. **A clear end.** A batch ends by itself and reports. Jarvis cleans up what it made.

### Non-goals

- A second agent tool or a second code host (user: seams now, Claude Code and GitHub only).
- A graph editor, branches drawn as edges, or free ordering of steps (user: option A of the
  flow builder).
- A Spec-first flow (user: not shipped).
- A sign-in service for the remote HUD (Google, GitHub or other), passkeys, and access from the
  public internet without Tailscale (research: none fits an app served from each user's own
  address; see §5.7).
- Code-signing certificates. The Mac build stays ad-hoc signed and the Windows build unsigned
  (fixed requirement).
- Conversion of old profiles (user: dropped, set up again).
- Costs in money. Limits are agents at once and usage rules (user: chosen over a budget in
  money).
- (call) Push notifications to a closed phone tab; the chase; team features beyond the claim
  (two Jarvis apps on one board see each other only through assignees and board status).
- (call) More than one code host account in a workspace, and code hosts other than
  github.com. A user with no code host account cannot pass setup in this phase: every flow,
  Research and Brainstorm too, runs in a connected repository.

### Anti-goals

- A wizard that stands between a new user and their first work. Setup is two screens, both
  can be passed with one press when everything is found, and the second can be skipped.
- A change to a machine the user did not tick, or an install the user did not start.
- A file in a repository that changes what agents run without the user's Yes.
- A cleanup that deletes work that is not pushed.
- A card that sends the user to a terminal.
- A step shown as done that did not run. A step is a fact the engine holds, not a sentence in a
  prompt.
- A setting that exists only in a file.

## 3. Constraints

- **Fixed (user, before the brainstorm):** no profiles and no agent skills are needed; new
  settings live in code defaults and in the HUD; releases and the in-app updater exist; Mac
  ad-hoc signed, Windows no certificate.
- **Repository rules:** no organisation names anywhere; Rust pinned to the latest stable;
  scoped retesting; a change to a UI–engine frame bumps `PROTOCOL_VERSION`; a change under
  `engine/src/helper/` or to the helper's frames bumps the engine's version.
- **No listener beyond loopback** (a rule of the repository). The remote HUD is reached through
  Tailscale's `serve`, and through nothing else (user: Tailscale only, §9.8).
- **Tools change under us.** Each fact about `claude`, `gh`, `git`, the installers and
  `tailscale` that a phase depends on is checked by running it before that phase's plan is
  dispatched (§9).

## 4. Words

The HUD, the docs and new code use these words. The glossary of the `jarvis-app` skill is
updated in the phase that changes each one.

| Today | From now on | Note |
| --- | --- | --- |
| Run, Scope, start screen, Stop | **Workspace**, **Batch**, **Source**, Pause | One workspace, always on (§5.4). |
| the gate, later gate | **Start card** | "Start these N Items?" |
| Worker, Agent (role) | **Agent** | One word in the HUD. The engine may keep role names. |
| Tier, ladder step, floor, ceiling | **Model**, lowest model, highest model | Effort stays an engine detail shown with the model. |
| Track | **Flow** | A named list of steps. |
| Profile, Workflow, worker skill, extras | (gone) | Repository setup and the flow builder. |
| Host | **Machine** | Settings section "Machines". (call) |
| G1 to G4 | Conflicts, Checks, Review, Design | |
| Max ratings, Max starts, Workers | Agents at once, usage rules | |
| Item, Question, Class (an Item's classification) | (kept) | "Model class" becomes Model. |
| engine | (kept, rare) | Only in failure banners and About. |
| — | **Step**, **Flow builder**, **Repository setup**, **Agent tool**, **Code host**, **Part** (of a monorepo) | New. |

Text in the HUD is Simplified Technical English: short sentences, active voice, one idea per
sentence, the same word for the same thing.

(call) The glossary changes first, in the phase that touches each word. New code uses the new
word. An existing type is renamed in the phase that rewrites its area (for example Run to
Workspace in P3), not in one sweep.

## 5. The flow, step by step

Board numbers refer to the artifact.

### 5.1 Before Jarvis (board 1.1)

The user has a machine, a code host account and a plan for an agent tool. Jarvis must work when
the agent CLI, `gh` and every clone are missing. A user with no plan for any supported agent
tool is told which tools Jarvis supports, with links.

### 5.2 Getting it (boards 2.1, 2.2)

- **(user)** The repository and its releases are public. A short install page gives one
  command per system: `curl -fsSL <site>/install.sh | sh` on Mac, Linux and WSL, and
  `irm <site>/install.ps1 | iex` on Windows. The page picks the visitor's system and says
  before the copy when a machine is not supported (Intel Mac, ARM Windows, ARM Linux).
- The script downloads the newest release for the machine, checks it against the release's
  signed manifest (call), installs it and starts Jarvis. Mac: the app goes to `/Applications`; a download
  by `curl` should carry no quarantine mark and so meet no Gatekeeper dialog (to verify, §9.6). Linux and WSL: the AppImage and a launcher entry. Windows: the installer
  for the current user.
- "Download the file yourself" stays as a link, with the manual steps for the system's warnings.
- **(user)** Updates need no token. The token field and its commands are removed. Install still
  waits for the user's click (unchanged from phase 4).
- **Fails:** Windows with Smart App Control on: the script stops before the install and says
  "Smart App Control blocks apps without a certificate. Turn it off in Windows Security, or
  install Jarvis in WSL." No network or a bad check: the script stops and changes nothing.

### 5.3 Setting up from nothing (boards 3.1 to 3.12)

Setup is two screens. Both come back as Settings sections, so nothing is only in setup.

**Screen 1, Machines (user: machines first).** "Where do agents run?" One card per machine:
this machine, each WSL distro Jarvis finds, each alias in the user's ssh config (with TEST AND
ADD), and a field for another alias. Each card has a tick "agents may run here", its tool rows
(agent tool, code host tool, `git`: found or not, signed in or not, as whom), and "agents at
once".

- Jarvis ticks the machines where it found an agent tool. One machine is enough.
- **(user)** Jarvis itself can run on a machine that runs no agents (the app on Windows, the
  agents only in WSL). Nothing is installed or changed on a machine that is not ticked.
- **(user)** A row that is not ready has a button. INSTALL runs the tool's official installer
  on that machine and shows its output. SIGN IN runs the tool's own sign-in: the browser opens,
  and a one-time code is shown in Jarvis where the tool uses one. "Copy the command" is the
  fallback beside each.
- (call) INSTALL exists only where the tool installs without root: the agent tool's own
  script, and the code host tool's release binary into the user's folder. Where a tool needs
  root or a system dialog (`git` on a bare Linux or Mac), the row shows the command to copy or
  starts the system's own install dialog, and says so. Jarvis never asks for a password.
- A gold warning when an API key in the machine's environment would move agent use from the
  plan to API billing.
- CONTINUE needs one ticked machine with an agent tool and a code host, both signed in.
- **Fails:** an installer fails: its last lines and the command to copy. A sign-in times out:
  Try again. An ssh machine is not reached: ssh's own last line. Clocks differ by more than
  45 s: fix the wrong one (as today).

**Screen 2, Repositories.** "Which repositories should Jarvis work in?" It lists the clones
found on the ticked machines, a field "Paste a repository, issue or board link", and PICK FROM
GITHUB (the repositories the user can push to). SKIP is allowed: a pasted issue link later
connects its repository by itself.

- **(user)** A repository is tied to one machine, several, or all. With several, the user sets
  an order and Jarvis takes the first machine in that order that is up and has a free agent
  slot.
- A machine that lacks the clone: Jarvis clones the repository there when the user ticks it
  (call: into the machine's first clone folder, default `~/Repositories`, shown and changeable).
- Connecting a repository on a machine is the consent to run agents in that folder: Jarvis
  writes the agent tool's trust entry then. The trust card is gone. (user: approved as drawn)
  The connect row says what that means: "Agents may run this repository's own hooks and
  tools." (call)
- **Fails:** no push right: the row says "read only: Jarvis cannot open a PR here". A clone
  fails on a machine: the reason and Try again; the other machines still work.

**Repository setup (user: detect, propose, confirm).** When a repository is connected, Jarvis
reads its files (lock files, package scripts, a Makefile, CI files, CODEOWNERS, the PR
template, a linked board). One small agent call then fills the gaps, such as the dev server.
The user gets one card, "How Jarvis works in acme/demo", with a row per value and FOUND or
PROPOSED beside it: Install, Checks, Dev server (command and port), PR template, Reviewers
(from CODEOWNERS, a list, ask each time, or none), Board (its status words, or none), Issue
creation, Permissions, Flow. LOOKS RIGHT or EDIT. Every row stays editable in Settings.

- **(user) No tests:** the Checks row says "none found" in gold. Agents write the change
  without tests, the review stays on, and manual QA is the proof. The card offers "Add a test
  setup" as its own Item. (call) With no checks and no way to run the app either, the MERGE?
  card says in gold: "Nothing tested this change."
- **(user) A monorepo** is one repository with detected parts (workspaces, packages, apps).
  The card lists the parts with each part's checks and dev server, and the whole repository's
  install and checks. The rating names the parts an Item touches (for the dev server and the model);
  the engine runs the checks of the parts the diff changes, plus the whole repository's.
- **Fails:** nothing found for a row: the row is empty and marked "set this or leave it".
  Jarvis still works with defaults.

**The flow builder** (§6) and **Settings** (§7) complete setup, but a new user never has to
open them.

### 5.4 The first piece of work (boards 4.1 to 4.7)

**The frame (user): an always-on workspace plus batches.** There is no Run to start.
Repositories stay connected. Work is either loose (added one by one) or in a batch.

- **+ ADD WORK** has three ways in: paste one or more issue links; pick open issues from a
  connected repository (search, "assigned to me", label, milestone); or describe the work in
  words. Each recognised Item shows its repository and a proposed flow, which the user can
  change.
- **(user)** The dialog has a switch, "Start after rating" or "Hold for my Yes". It remembers
  the last choice.
- **+ NEW BATCH** takes a source (the old scope kinds): my iteration, an epic from start to
  end, a label or milestone, a board view, or a hand-picked list. The batch has a name, its own
  "agents at once", and a setting for Items that join the source later (ask on a start card, or
  start). New Items in the source join the batch.
- **(user) Work described in words** follows the repository's setting for step 1: draft and
  confirm (default: Jarvis writes a short issue with "Done when", the user edits or confirms,
  Jarvis creates it), create at once, or no issue. Flows that need no issue exist (§6.3).
- **Reading and rating.** Jarvis reads each issue and rates it (as today's rater, §6.2 step 2).
  The Item panel then shows the type, the title, a summary of three to five sentences that
  ends with "Done when", and one line: size, risk, the proposed flow, the model and the
  machine. The rating's questions are gold QUESTION cards, with I NEED TO CLARIFY as today.
- (call) Rating costs usage before any start card, so it has its own guard: ratings obey the
  usage rules, and a source with more than ten Items asks "Rate these N Items?" first (the
  number is a setting).
- **(user) The start card.** A batch shows one card, "Start these N Items?", with a row per
  Item: flow, model and machine as chips the user can change, size and risk, a note when the
  Item has a question first, and LEAVE OUT. START N, START SELECTED, NOT NOW. A loose Item
  shows a small start card only when the user chose "Hold for my Yes".
- The reviewer card is gone: reviewers are a row of repository setup. (user: approved as drawn)
- **Fails:** a link to a repository that is not connected: "Connect acme/other?" with one
  button. No access: the code host's reason. No free machine: the Item is HELD and says why.
  The usage window is nearly full: the start card says so before the user starts.

### 5.5 Doing the work (boards 5.1 to 5.16)

**The main screen (user: option A).** The hive, the reactor and the right column stay. Batch
chips above the hive filter it and show each batch's progress. The right column is the NEEDS
YOU queue, ordered by urgency, then the selected Item's panel and its card. The header has
+ ADD WORK, + NEW BATCH and PAUSE.

**The Item panel (user: approved as drawn).** A step strip shows the Item's flow as marks: done,
current, yours, skipped, next. Under it: the agent, the model, the machine and the time on the
step. Commands: MESSAGE THE AGENT, RETRY, SKIP, STOP THE AGENT; before the start also CHANGE
FLOW. History is folded.

**The cards.** Each kind has its colour (§8).

- **PLAN (user: option D).** Six short fields by default, about 120 words, in Simplified
  Technical English: Outcome, Approach,
  Changes, Not doing, Done when, You decide (at most three open points, each with a default
  that applies on Approve). A footer shows the size, the risk and the reviewer model's verdict.
  "+ Detail" unfolds the agent's layer: code map, steps, tests per "Done when" line, always and
  never, risks, rejected alternatives, reviewer findings. APPROVE, CHANGE… (text to the
  planner), STOP. A reviewer doubt shows as a gold strip on the card. Each flow's Plan step
  sets the card's fields, their order and the word limit; Quick-fix-style flows can use "checks
  first" (Done when leads).
- **QUESTION.** From the rating or from an agent, with options, a recommended answer and a free
  answer. An agent that waits for free input gets a QUESTION card with a text answer.
- **PERMISSION (user).** Safe auto is the default: the agent tool's own safety check lets
  normal work through. A held command comes as a card with the command, the reason and the
  folder, and ALLOW, DENY, ALWAYS ALLOW IN THIS REPOSITORY. Jarvis remembers "always". Each
  repository has an editable list of commands that are granted by themselves. (call) An entry
  is an exact command, or a prefix the user typed or approved; there are no wildcards beyond
  that. Repository setup may propose entries (install, checks, dev server), but a proposed
  entry grants nothing until the user ticks it. No card sends the user to a
  terminal: the "attach" card and "Answer in a terminal" are gone.
- **QA.** Today's card: the address, the build, a test list with PASS and FAIL, a note on a
  fail, SEND RESULTS, rounds. When the repository has no way to run the app, the step is
  skipped and the flow preview says why.
- **"Stronger model?"** (was the ceiling card) and **"Usage"** (was the window card), in plain
  words.
- **REPORT** ends a Research flow; **DESIGN** ends a Brainstorm flow (§6.3).
- **Blocked by another issue** (was On Hold) stays a gold question.

**Limits (user).** Each machine has "agents at once" (default 2, as today). Jarvis reads the plan's 5-hour and
7-day usage and follows rules, each a row with an editable threshold: "ask me before a start
when the week is above 80 %", "hold all starts above 95 %". Max ratings and Max starts are
gone. "What holds work now" lists held Items with the reason.

(call) **Attention is the real limit.** With the Feature flow's defaults an Item asks the user
three times (plan, QA, merge), and research on similar tools puts the ceiling near three
agents at once per person. So the default stays at two agents per machine, the NEEDS YOU queue
is ordered by how long an agent has been held and then by age, and no bulk approval exists:
a card is read before it is answered.

> **Replaced in part (2026-12-07).** The Review desk replaces the rule "no bulk approval exists"
> for its fast lane only. Every other card is still read before it is answered. See
> `2026-12-07-review-desk-design.md` §6.

**Escalation** stays an engine policy, not a step: a failed try starts again one model up,
within the repository's highest model, at most twice; past that the "Stronger model?" card.

### 5.6 Finishing (boards 6.1 to 6.6)

- **The PR view (user: approved as drawn).** A ring of four arcs and four lines in plain words:
  Conflicts, Checks, Review, Design (only when the design step is on); who moves next (Jarvis,
  a reviewer, CI, you); and the list of fix rounds.
- **MERGE? (user).** When all lines pass, a green card shows them, the size of the change and
  the method, with MERGE and WAIT. In a repository with no required review the card says so in
  gold: "You are the only check." The head is bound at the Yes; a moved head asks again.
- **After the merge.** The card moves to Done, the issue closes, and the after-merge questions
  stay gold questions ("Close #n? The PR says 'Part of'", the cherry-pick merge, the umbrella).
- **Clean up (user).** After the merge Jarvis removes its worktree, its local branch and the
  stopped agent, and keeps the session log for 14 days (call: the number). It never deletes
  work that is not pushed without asking: a gold card asks KEEP or REMOVE and can show the
  files. A machine that is down: the cleanup waits for it.
  - (call) "Work that is not pushed" means: uncommitted changes; files git does not track;
    ignored files the agent changed (not the files step 6 copied in); or commits that are not
    in the PR's last pushed head. A squash merge that deleted the remote branch does not make
    pushed commits count as lost.
- **A batch is done (user).** A batch ends by itself when every Item is merged, skipped or
  blocked for good. (call) "Blocked for good" means the user answered LEAVE IT BLOCKED on the
  Item. A batch whose source can still grow (an iteration, a label, a board view) does not end
  by itself: when all its Items are done its chip says "all done for now" and the report opens
  on CLOSE THE BATCH. An epic ends when its sub-issues are done; a hand-picked list ends by
  itself. Its chip turns green and a report opens once: the counts, how often and how
  fast the user decided, the agents' sessions and escalations, the usage, each Item with its PR,
  and "Left behind: nothing". CLOSE THE BATCH, COPY AS TEXT.
- **PAUSE (user: approved as drawn)** replaces "Stop run": no new starts, running agents finish their
  step, RESUME. One agent is stopped from its Item panel.

### 5.7 Living with it (boards 7.1 to 7.7)

- **The next day (user: approved as drawn).** On open after a break, a strip above NEEDS YOU says
  what happened since: merged, needs you, blocked. Jarvis reconnects to its agents by itself.
- **Failures (user: approved as drawn).** Banners keep today's facts in the new words and colours:
  the code host limited or unreachable, a machine unreachable with ssh's last line, the engine
  stopped with RESTART. A blocked Item shows its reason and RETRY. A repository that is not
  cloned on a ticked machine offers CLONE IT.
- **Updates.** Settings, About, on the user's click; no token. While agents work, Install
  asks first, as today.
- **The remote HUD (user).** One switch, "Open Jarvis on your phone". Jarvis looks for
  Tailscale: when it is there, TURN ON WITH TAILSCALE runs the serve command itself and shows
  the address and a QR code; when it is not, Jarvis says what Tailscale is for and links to it.
  - **Pairing (user, after research).** A device that reaches Jarvis through the user's own
    Tailscale, signed in as the same Tailscale user as the desktop, pairs by itself; its name is
    automatic ("Safari on iPhone") and it is listed as "paired by itself".
  - **The trust rule for that (from the Opus review).** Tailscale's `serve` adds the user's
    identity as request headers. Any local process could send the same headers to a loopback
    TCP port. So pairing by itself is allowed only when `serve` reaches Jarvis over a channel
    that only Tailscale's own process can use (for example a Unix socket with owner-only
    rights as the `serve` target), and only when the header's login equals the desktop's own
    Tailscale login. Where no such channel exists on a system, or the desktop's node is
    tagged and so has no owner, pairing by itself is off and the confirm card applies. Any other device
    scans the one-time QR code (10 minutes) and waits for PAIR on a confirm card, on the desktop
    or on a device that is already paired. Devices have REVOKE. A switch turns pairing by itself
    off.
  - The phone shows NEEDS YOU first, then the open card, the hive folded below. A remote device
    may answer cards, allow or deny, message and pause. It may not change machines, permission
    lists, or raise model limits (as today's rules).
- **Other machines** are added in Settings, Machines, with the same cards and checks as setup.
- **Changing how you work** is the flow builder's History, Compare with default, and the
  repository file (§7).
- **First-time and power user.** A first-time user meets two setup screens, one setup card
  per repository, and the cards of the Feature flow; they never open Settings. A power user
  finds every one of those defaults in Settings and the flow builder, at three depths: a
  switch, a step's settings, and the step's full prompt.

## 6. Flows

### 6.1 The shape (user: option A; build approach 2)

A **flow** is a named, ordered list of steps. Built-in steps keep a safe order that the user
cannot change. The user switches steps, sets them, and inserts their own steps at named
points. A repository has several flows, and each Item runs one.

**The engine runs the steps (user: approach 2).** A step is engine state, with a start, an end
and a result. One agent session per Item continues through the agent steps and works only
inside its worktree: it writes code, commits, and fixes what comes back. The engine itself
runs the check commands, calls the reviewers, and makes every write to the code host: the
claim, the push, the PR, comments, board moves, the merge. Results go back into the same
session as fix rounds. Separate roles keep their own sessions or calls as today: the rater,
the planner, the plan reviewer, the QA author, reviewers. An escalation stays what it is
today: a fresh session one model up, in the same worktree, with a hand-over note.

This is true only when the agent cannot write to the code host itself. From P1 the agent's
session denies `git push` and the code host tool's write commands, and the engine makes the
writes of every step, step 12 included: it pushes each fix round, posts the agent's reply
text on review threads, and re-requests reviews (§9.2, §10 rule 5). Until then, in the MVP,
those steps are still the agent's and are advice.

Rejected: one session with a prompt generated from the flow (a step would be advice, a
"must pass" command could be skipped, and every agent tool would have to know the code host);
a fresh session per step (the agent reads the code again at each step, and hand-over notes
lose detail).

### 6.2 The built-in steps of a code flow

| # | Step | What the engine does | Decides by default | Main settings |
| --- | --- | --- | --- | --- |
| 1 | Read or create the issue | Reads the issue, its comments, parent, blockers and linked PRs. For words: drafts or creates an issue per the setting. | auto | draft and confirm / create at once / no issue |
| 2 | Rate and ask | Today's rater: summary with "Done when", size, clarity, novelty, risk, tests, the parts touched, questions, blockers. Proposes the flow and the model. | auto | rating model, what the rater may read |
| 3 | Start | The start card (§5.4). | **you** | automatic for loose work, per the Add switch |
| 4 | Claim on the board | Assigns the user, moves the card to the board's in-progress word when there is a board. Undone when the Item is skipped before its PR. | auto | assign, board move, a claim comment (off) |
| 4b | Design proposals | Today's design agent and pick card. Off by default. | you | the design system's place |
| 5 | Plan | The planner writes the plan, the plan reviewer checks it, the card asks. | **you** | run when (default: the rating asks for a plan; always; never), card fields, word limit, who approves (you / reviewer model only) |
| 6 | Set up the workspace | Worktree and branch, the install command, files to copy, a port block. | auto | branch name pattern, files to copy |
| 7 | Implement, tests first | The Item's agent session: the issue facts, the answers, the plan, the user's instructions. It commits and ends with a result line. | auto | tests first on or off, model, your instructions |
| 8 | Checks | Runs each check command of the touched parts. A fail goes to the agent as a fix round. | auto | commands, fix rounds (3) |
| 9 | Review | Runs the reviewers on the diff, merges the findings by severity, sends blocking ones (Critical and Important by default) to the agent, then runs Checks again. | auto | reviewers, focus, blocks on, fix rounds (2) |
| 10 | Manual QA | Starts the dev server on the Item's port, the QA author writes the test list, the card asks. A fail is a fix round. | **you** | on or off; skipped with no way to run |
| 11 | Open the PR | The agent writes the description from the template; the engine pushes, opens the PR, requests reviewers, moves the card to the board's in-review word. | auto | template, draft or ready, reviewers, closing keyword |
| 12 | Follow CI and reviews | Today's rules: red checks, review comments from trusted people, agreed threads, conflicts, re-requests, PR bots. | auto | merge or rebase, PRs Jarvis did not open, round limits |
| 13 | Merge | The MERGE? card when all lines pass; the merge at the bound head. | **you** | method, missing approvals (ask / wait / the code host's rules) |
| 14 | After the merge | Card to Done, close the issue, cherry-pick when set, close an umbrella. | auto | cherry-pick rule, its merge (ask) |
| 15 | Clean up | §5.6. | auto | when, what to keep, log days |

**Reviewers (user).** Three kinds: a fresh Claude session on another model; a PR bot such as
Copilot where the repository has one (it acts in step 12, set in step 9); and a command
reviewer, which is any CLI that reads a prompt and prints findings. Jarvis offers presets for
the CLIs it finds on the machine.

**Every step has:** a switch (a step another step needs cannot be off while that step is on,
and the builder says so in plain words); who decides (Automatic or Ask me: "Ask me" on an
automatic step puts a confirm card before it); the model where an agent runs; "Your
instructions" (text added to the step's prompt; an advanced link edits the full prompt, which
replaces today's skill overrides); "Run when" (always, a label, paths, size, a part); and "If
it fails" (stop, retry, ask me, skip).

**Your own steps** go in at five named points: after the plan, after implement, before the PR,
after CI is green, after the merge. Four types: an agent step (an instruction to the Item's
session, or to a fresh one), a command that must pass, a review, and a gate where the user
decides.

### 6.3 The built-in flows (user)

- **Feature** (default): all steps of §6.2 except 4b.
- **Quick fix:** no plan approval and no manual QA; one reviewer. Proposed for small, clear
  Items and by a label rule.
- **Quick task:** from the user's own words, with no issue, no claim and no plan; a small
  change to a PR; the merge is the user's.
- **Research:** no issue and no PR. An agent investigates in the repository, writes no code,
  and ends with a REPORT card: the question, findings, evidence, next steps as tick boxes. MAKE
  ISSUES, POST AS A COMMENT (today's hand-off), DONE.
- **Brainstorm** (call on its content; the user named superpowers and openGSD as references):
  an agent asks one question at a time on cards, lays out two or three approaches with a
  recommendation, and writes a short design the user approves. No code. From the design: MAKE
  ISSUES or START A FEATURE FLOW.

**Which flow for an Item:** a label rule of the repository first; else the rating proposes
Quick fix or Feature from size and clarity; Research, Brainstorm and Quick task only by the
user's pick. The proposal shows on the start card and in Add work, and the user can change it
until the start.

### 6.4 The builder's screen (board 3.6)

Settings, Repositories, a repository, Flows. Flow tabs and + NEW FLOW. The step list on the
left, grouped Intake, Plan, Build, Ship, Finish; each step a slim card with its number, name,
a one-line summary, the model, the decides chip, the switch, and a badge when the value is not
the default. Dashed rows mark where the user's own steps go. The selected step's settings on
the right. Tools: PREVIEW ON AN ISSUE (walks the flow on one issue and runs nothing: will run,
will ask you, skipped because…), COMPARE WITH DEFAULT, HISTORY (every saved version, with
restore), EXPORT, IMPORT, SAVE TO THE REPOSITORY. On a phone: collapsed cards, the switch and
the decides chip can change, deep settings open in a sheet.

## 7. Settings

**The map (user: approved as drawn; board 3.12).** The rail: Workspace: Machines, Repositories, My
defaults. Running: Limits and usage. Access: Remote HUD. App: About, Quit. A repository's page
has five tabs: Setup, Machines, Flows, Permissions, Models. "My defaults" holds flows,
permissions and models for all repositories. Profiles and Skills are gone.

**Layers.** Built-in → my defaults → the repository's file, when the user accepted it → this
repository on this Jarvis. Every value shows where it comes from (DEFAULT, MY DEFAULT, REPO FILE or SET HERE) and has
Reset, which goes up one layer. Lists do not merge across layers. A batch and an Item are not
settings layers: the start card's chips and a step set to "Ask me" cover an Item, and a
batch's "agents at once" and its rule for new Items are properties of that batch.

**The repository's file (user).** Export and Import move a flow or a repository's whole setup
by hand. "Save to the repository" writes the same content into the repository, so a teammate's
Jarvis can offer "Use the repository's flow". Jarvis never applies the file, or a later change
to it, without the user's Yes, and it shows the difference first, with any new command named.
(call: this safety rule; the file can name commands that agents run.)

**Where today's twelve repository settings go:** conflict → step 12; new Items in a source →
the batch; PRs Jarvis did not open → step 12; missing approvals → step 13; in-review PRs found
later → the start card; cherry-pick merge → step 14; rater model, effort, access → step 2;
lowest and highest model → the Models tab.

## 8. The state system (user: approved as drawn; boards 0.1, 0.2)

Colour says who must act, the word says what, motion says how urgent.

- **Needs you** (a filled tint and a ring, looping until the user acts): START? and QUESTION
  gold; PERMISSION gold with a dashed ring and a faster pulse; PLAN violet; QA orange; MERGE?
  bright green with a "?".
- **Jarvis works** (a cyan outline, motion that travels): WORKING with its sub-word, STARTING,
  PR · CI with four arcs, ON OTHERS with the owner's word.
- **Waits** (slate, still): TODO, HELD with its reason.
- **Problem** (red): BLOCKED flashes once, MACHINE DOWN.
- **Done:** MERGED dim green, SKIPPED struck.
- Only two families of loop exist: breathe, with its faster pulse for a held agent (you), and
  orbit, with the crawl of a running check (Jarvis). Arrival effects play once. Reduced
  motion stops the loops. Never colour alone. Cherry-pick loses its colour and becomes a badge.
  The exact colours, timings and the motion tokens are on board 0.1.

## 9. Phases

The user asked for the fastest way to make this actionable, cut as MVP, P1, P2 and so on. The
cut below comes from an analysis of the code (2026-11-16). Each phase merges on its own, is
usable when merged, and gets its own plan. No phase may make the user's running setup worse
(§10 rule 1).

**Why the flow engine comes first.** It is the only cut whose first slice runs fully on the
existing fakes, needs no store migration and no helper change, and removes the largest gap for
a new user (no profile, no skill). Going public first would publish today's profile-and-Run
experience. The new screen first is the largest rewrite and
adds no capability.

### 9.1 MVP: the built-in flow, at defaults, on today's screen

**Outcome:** a fresh repository works with no profile and no skill. The agent implements; the
engine claims, asks before the merge, and cleans up.

- The worker prompt becomes the built-in implement step: no skill, no claim, no "as the worker
  skill says". A profile's `worker.skill` is ignored from here on, and the no-skill confirm is
  deleted. Every other profile key, `extras` included, keeps working until P1.
- Engine claim before the start: add the user to the assignees (§10 rule 3); move the card to
  in progress when the repository has a board. Built like the On Hold writes, so a restart
  finishes it.
- No trust card and no reviewer card: the engine writes the trust entry at the first start in a
  repository, and reviewers default to CODEOWNERS, else none.
- MERGE? is asked by default (a new ask kind; today the engine merges by itself when ready, and
  a repository with no reviewers never becomes ready). A remote device may answer it.
- Clean up after the merge, with the "not pushed" rule of §5.6; ask when work would be lost.
- An engine-only place for an Item's current step (no screen yet).
- **Parity with the canvas (user, 2026-11-16, after the MVP's first screenshots):** the whole
  state system of §8 (board 0.1) and the card colours of board 0.2 arrive with the MVP, and the
  MERGE? and clean-up cards match boards 6.1 and 6.2. Protocol 6 carries the facts those cards
  show. Plan `docs/plans/2026-11-16-user-flow-mvp-plan.md`, Part 2.
- **Stated trade-off:** the agent still runs the checks and its own review, pushes, opens the
  PR and writes on review threads. Steps 8, 9, 11 and 12 are advice until P1 and P2.
- **Cut from the MVP** (plan `docs/plans/2026-11-16-user-flow-mvp-plan.md`): ignored files in
  the "not pushed" rule; the purge of session logs; the clean up of a planner's, a design
  agent's or a cherry-pick's worktree; a switch for the MERGE? ask (it arrives with the Setup
  tab in P1); "assigned to someone else: left out by default" (it belongs to the start card).
- A PR with no checks at all is asked too, and the card says "No checks ran." (today such a PR
  never becomes ready).
- **Impact:** no helper change; no store migration; no protocol bump when no exported type
  changes. The fake code host learns assign.
- **Check first:** the assign mutation with the code host tool's default token scopes; the
  board move's `project` scope; `git worktree remove` on a worktree the agent tool made, after
  its stop.
- **Done when:** on the fakes and on one real test repository with no profile, an Item goes
  from the gate's Yes to a merged PR; the issue shows the user as assignee; the MERGE? card
  was asked; the worktree and local branch are gone; a worktree with an untracked file asks
  KEEP or REMOVE.

### 9.2 P1: repository setup, and the engine owns checks and every code host write

**Outcome:** a repository shows "How Jarvis works in …"; checks are run by Jarvis; the PR and
every later write are Jarvis's. From here a step is a fact.

- Repository setup: detect, propose, confirm; parts of a monorepo; the no-tests case; the
  Setup tab with every row of §10 rule 1. Profiles, the Profiles section and their frames are
  deleted; the user sets each repository up again (user). The Skills section stays.
- A repository is connected by its first Item or by "Set up" (§10 rule 2).
- A helper call that runs a repository command in a worktree with a timeout and returns its
  exit code and an output tail. Engine-run Checks with the fix loop (§10 rules 6 and 10).
- The agent's session denies `git push` and the code host tool's write commands. The engine
  pushes, opens the PR with the agent's description, requests reviewers, moves the card to in
  review, and in step 12 pushes each fix round, posts the agent's replies on review threads
  and re-requests reviews. The fix-round text carries the facts, so the agent reads nothing
  from the code host (§10 rule 5).
- **Impact:** the helper's protocol and the engine's version; `PROTOCOL_VERSION`; a store
  migration that drops profiles.
- **Check first:** deny rules of the agent tool hold for `git push` and the code host tool
  under its auto mode; `git push` from the helper's environment on local, WSL and ssh
  machines; the create-PR call; a command with no shell on a Windows machine; structured
  output of the setup's agent call.
- **Done when:** a repository with no profile gets a confirmed setup card; a failing check
  comes back to the agent as a fix round and passes on the next; the PR is opened by the
  engine; an agent that tries `git push` is refused; a review comment is fixed, pushed and
  answered by the engine.

### 9.3 P2: review, plan and the cards

**Outcome:** every Item shows where it is; the plan is approved on a short card; permissions
never need a terminal.

- The Review step with the three reviewer kinds, replacing the agent's self-review. The plan
  card (six fields, detail folded) and the user's approval of each plan that is made (§9.8,
  ruling 1, says which Items get a plan). The permission card with "Always allow in this
  repository" and the repository's list (§5.5); the attach card deleted. The step strip in
  the Item panel. The plain-word cards ("Stronger model?", "Usage").
- **Impact:** `PROTOCOL_VERSION` (an exported step, the plan card's fields, the permission
  answer); the helper's allow-list for command reviewers, with the engine's version.
- **Check first:** a held command of every tool kind can be answered by a resume with an
  allowed rule (today some calls have no rule, which is why the attach card exists; if one
  cannot, P2 says so and keeps a fallback for that kind only); `codex exec` and `gemini -p` as
  command reviewers; a bot review requested through the API.
- **Done when:** a plan card of at most 120 words is approved before any edit; a held command
  is allowed once and then always, with no terminal; a Critical finding of a second reviewer
  comes back as a fix round; the step strip shows each step's true state.

### 9.4 P3: the workspace, batches and the main screen

**Outcome:** no Run. Add work, batches with start cards, the hive with batch chips, the
approved colours and motion, reports, Pause, the next-day strip, limits and usage.
(The approved colours and motion of §8 and protocol 6 arrived with the MVP, the user's ruling of
2026-11-16: parity with the canvas is binding in every phase. P3 adds what the state system
cannot show yet: PAUSED, START? for one loose Item, MACHINE DOWN before a start lands.)

- Deletes the start screen, the caps, the run report and the wake words. Renames Run to
  Workspace in the code and the glossary.
- **Impact:** the largest protocol change and a store migration (one scope becomes batches, a
  running Run becomes the workspace with one batch). It can be split into a domain part and a
  screen part.
- **Check first:** nothing outside the app.
- **Done when:** two batches and loose work run side by side; a hand-picked batch ends by
  itself with its report; PAUSE holds every step change; a store with a live Run opens as a
  workspace with that Run as a batch.

### 9.5 P4: the flow builder and the other flows

**Outcome:** flows are editable per repository; Quick fix, Quick task, Research and Brainstorm
exist; own steps, My defaults, History, Preview, Export, Import and the repository's file.
The Skills section is replaced by "Edit the full prompt", and the step-shaped Setup rows move
into their steps.

- **Impact:** `PROTOCOL_VERSION`; a store migration (flows per repository, My defaults).
- **Check first:** nothing outside the app.
- **Done when:** a step switched off does not run and the preview said so; an own command
  step that fails stops the PR; a repository file from a second clone is offered, never
  applied by itself, and a changed command in it is named before the Yes.

### 9.6 P5: getting it and first launch

**Outcome:** a stranger installs with one command and passes setup with no terminal.

- The machines-first setup, install and sign-in from Jarvis (§5.3), connect, clone and tie
  repositories; this machine may run no agents; one code host account (§10 rule 4). The fresh
  public repository, the install scripts and page; the update token removed.
- **Impact:** the helper's allow-list (installers, `git clone`) and the engine's version; the
  machine list's rules (the local machine may run no agents); `PROTOCOL_VERSION`.
- **Check first:** the code host tool's and the agent tool's sign-in driven from a child
  process with no terminal; the installers run with no terminal and no root; a curl-installed
  Mac app carries no quarantine mark; Smart App Control can be detected from a script.
- The public repository takes the MIT licence, and its CI runs on GitHub's own runners (§9.8).
  The install scripts and page touch only CI and scripts and can be built beside an earlier
  phase.
- **Done when:** on a clean Mac, a clean Windows PC with WSL, and a clean Linux machine, one
  command installs Jarvis; setup ends with one connected repository; no step needed a
  terminal after the install command, except a tool that needs root, which showed its command.

### 9.7 P6: the remote HUD

**Outcome:** one switch, Tailscale turned on by Jarvis, pairing by itself on the user's own
Tailscale, QR and confirm elsewhere, the phone layout.

- **Check first:** the `tailscale serve` command and its targets on Mac, Windows and Linux; a
  target that only Tailscale's process can reach (§5.7); reading the desktop's own Tailscale
  login; a tagged node.
- **Done when:** the user's phone on their Tailscale opens the HUD with no code; a forged
  identity header from a local process pairs nothing; another device pairs only after PAIR.

### 9.8 Rulings (the user's, 2026-11-16)

All points that the phases waited on are ruled.

1. **Which Items get a plan:** the Plan step's "Run when" is a setting. Its default is "the
   rating asks for a plan"; "always" and "never" are its other values. The user approves every
   plan that is made, and "Plan first" on an Item still forces one. The setting arrives with
   the Setup tab in P1 and moves into the step in P4.
2. **The remote HUD is Tailscale only.** The repository's rule "never beyond loopback" stays.
   Without Tailscale the Remote HUD section says what Tailscale is for and links to it. The
   "This network only" address is removed from board 7.4.
3. **The licence** of the public repository is MIT.
4. **CI on the public repository** always runs on GitHub's own runners, which cost nothing for
   a public repository. The self-hosted runners serve only the private repository.
5. **The history:** five commits in the git history name an organisation, so Jarvis goes public
   as a fresh repository (§10 rule 13).

## 10. Rules a planner needs (from the builder check)

These settle what a planner would otherwise guess. Each is a (call) unless marked.

1. **Nothing gets worse between phases.** From the MVP only `worker.skill` is ignored. A
   profile's `extras` stay appended to the implement prompt until P1. In P1 every profile key
   that drives engine behaviour becomes a row of the Setup tab: install, checks, dev server,
   files to copy, reviewers, board words, merge method, cherry-pick rule, design check and the
   design system's place, the hand-off rule's text, and one free text "Your instructions" (the
   old extras, typed again by the user). Tracks are then `standard`, plus hand-off when its text
   is set. The Skills section (prompt overrides) stays until P4, where "Edit the full prompt"
   replaces it. P4 moves the step-shaped rows into their steps.
2. **"Connected" before P5.** From P1 a repository is connected when it gets its first Item,
   or by a "Set up" button on a found clone in Settings, Repositories. Its setup card must be
   confirmed before that repository's first start; until then its Items are HELD with "waits
   for the repository's setup". In P5 the Repositories screen becomes the usual way in.
3. **The claim never removes anyone.** The engine adds the user to the assignees. An Item that
   is assigned to someone else and not to the user shows "assigned to @other" on its start-card
   row and is left out by default; the user can include it.
4. **One code host account per workspace.** Every ticked machine must be signed in to the code
   host as the same account; a machine with another account says so and cannot be ticked.
   Agent-tool accounts may differ per machine: usage is read and the usage rules apply per
   machine.
5. **The agent and the code host.** From P1 the agent session is told to make no write to the
   code host, and its permission settings deny `git push` and the code host tool's write
   commands where the agent tool supports deny rules. The engine puts the facts of a fix round
   (failing output, review comments) into the round's text, so the agent needs no read either.
   A ticked machine still needs the code host tool signed in: the engine's push uses that
   machine's git credentials.
6. **When a step keeps failing:** first the step's fix rounds in the same session; then one
   escalation when the Item has one left and the repository's highest model allows it; then
   the step's "If it fails" (default: stop, which blocks the Item with its reason and RETRY).
7. **A remote device** may answer every card, including MERGE?, and ALLOW or DENY once. It may
   not press ALWAYS ALLOW IN THIS REPOSITORY (that changes a list) and not REMOVE on the
   clean-up card (KEEP only).
8. **An Item is in at most one batch.** A loose Item that matches a new batch's source joins
   the batch. An Item of another open batch stays there, and the new batch lists it as "in
   batch X" without counting it.
9. **Calls and agents at once.** One-shot calls (the rater, the plan reviewer, the QA author,
   reviewers, the setup call) do not count against a machine's "agents at once"; ratings keep
   their own limit of three at once. Sessions (the Item's agent, the planner, a design or
   research agent) count. All of them obey the usage rules.
10. **Monorepo checks** run for the parts the diff changes, plus the whole repository's
    checks. The rating's parts choose the dev server and inform the model, not the checks.
11. **PAUSE** holds every step change: an Item finishes the step it is in and waits there.
    Nothing new starts, no fix round is sent and nothing is written to the code host until
    RESUME.
12. **A Quick task** always makes its own branch and a new PR. **Research's** POST AS A COMMENT
    exists only when the Item has an issue; else COPY AS TEXT.
13. **(user) Going public:** a fresh public repository made from the current files, with one
    first commit. The private repository stays as the archive of history, issues and plans.

## 11. Left to the builder

- The names and shapes of the new domain types, frames and store documents, within the rules
  of the `jarvis-app` skill.
- How the engine holds a step's progress and result, and how the step strip reads it.
- The format and name of the repository's file and of an exported flow.
- The exact prompts of each step, and how today's `worker.md`, the three bundled skills and
  the profile's extras are split into them.
- The install scripts' mechanics and the install page's hosting.
- The detection rules of repository setup, and the schema of its agent call.

## 12. Approaches considered

1. **A prompt made from the flow, one agent session** (today's shape). Smallest change. A step
   is advice; nothing proves it ran; the code host leaks into every agent adapter.
2. **The engine runs the steps; one agent session continues per Item.** Chosen by the user.
   Steps are facts, a "must pass" command cannot be skipped, the agent adapter is small and the
   code host adapter owns every write. It is the largest engine change.
3. **The engine runs the steps; a fresh session per step.** The simplest agent adapter; the
   agent loses its context at every step.

For the builder's screen the user chose a backbone with own steps and named flows over
switches only, one flow per repository, and free ordering; for the main screen, the hive with
batches over lists, a board by step, and batches first; for the plan card, fields set per flow
over three fixed cards. The rejected options are in the artifact's bottom rows.
