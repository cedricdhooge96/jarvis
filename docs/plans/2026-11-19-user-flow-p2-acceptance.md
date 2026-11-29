# User flow P2: acceptance record

Plan: `docs/plans/2026-11-19-user-flow-p2-plan.md`. Spec: `docs/design/2026-11-16-user-flow-design.md`
§9.3. Branch `feat/user-flow-p2`. Recorded 2026-11-20 for the controller.

The key points:

- All four checks of the spec's "Done when" hold on the real try. The sixth real try passed all of
  them. The fifth proved "Allow once" and the sixth proved "Always" (see the table).
- One check is shown on two tries, not on one Item: "Allow once, then Always" on the same command
  (ruling R61).
- The real tries found two product problems (the planner hang and the compound-command rules) and two
  problems of the spec (a false planted finding, and the place of the Always check). The reviews
  found a family of holes in the rule builder. All are fixed, except the parked items below.
- Not proven: a real codex or gemini review, a Copilot review with findings, an ssh machine.
- Not done here: the merge to `main`, the user's own look at the screenshots (items L2 to L4).

## What P2 delivered

Protocol 8, store schema 7, helper 6, engine 0.6.0. Each number moved once.

- **The step strip.** Every Item shows its place in the 15 steps of spec §6.2, plus step 4b. The engine
  keeps one record of the steps (`Item.step`, set only through `enter_step`) and derives the strip
  from it and the repository's setup. The HUD draws it as board 5.14: numbered marks, a legend and a
  box with the current step, its agent, model, machine and time. Each mark is a button of 44 px and
  has a name for screen readers. On a phone the strip has two rows of eight.
- **The plan card.** The planner writes its plan in a fixed shape. The engine parses it into a card
  of six fields (at most 120 words together, one shorten round), with the detail folded behind
  "+ Detail". The plan reviewer's verdict rides on the card (approve, doubt, or "no review"). The user
  approves every plan: only the user's Approve starts a Worker. The card has Approve, Change and Stop,
  and a chip for each "You decide" point.
- **The Review step (step 9).** After the checks pass, Jarvis runs the reviewers on the diff. There are
  three kinds: a Claude reviewer (on another model than the Worker), a command reviewer (presets for
  codex and gemini, or any command that prints findings) and a PR bot (Copilot). Findings have a
  severity (Critical, Important, Minor). A blocking finding goes back to the Worker as a fix round.
  The rounds are bounded: a number of rounds, one escalation, then a block with a reason. Minor
  findings go into the PR text under "Review notes". The reviewer's text is made inert in the PR text.
- **The permission card without a terminal.** A held command is a PERMISSION card with Allow, Deny
  and "Always allow in this repository". The engine reads the held call from the transcript or from
  the session's job state, builds the narrowest allow rule for its kind, and relays the answer. No
  text names a terminal, and the attach card is deleted. "Always" opens a field with the whole
  command; the user may cut words from the end. A remote device may not press Always.
- **The permission mode and the allow list.** The Permissions tab has the Mode row: Safe auto (the
  default) or Ask for every command. Ask uses `acceptEdits` and a baseline (decision D11): local git
  commands and the Setup's install and check commands. Every argv that starts or resumes a session
  carries the mode and the list.
- **The Review rows and the Settings rail.** The Setup tab has a "Review · step 9" group (reviewers,
  blocks on, fix rounds). The Settings rail has the board's groups (Workspace, Running, Access,
  App).
- **Plain-word cards and cells.** "Stronger model?" and "Usage" say what they ask. Cells show
  WORKING · REVIEW. A phone cell shows a smaller sub-word. The run line shows a waiting setup with a
  gold SETUP? chip.
- **The open items of P1** (the P1 record, "Open for P2"):
  - A stale remote branch with no open PR asks to replace it. The card shows only for the Item's own
    branch, `worktree-<name>`. The push uses a lease on the old sha.
  - A merged PR's head branch is deleted, only when it is the Item's own `worktree-<name>` branch.
  - Every push reads the default branch from GitHub and refuses it as a target.
  - The clean up stops and removes every session row of every Worker and Agent, and handles the
    refusals of `claude rm` (facts F11, F14).
  - The ignored-file list is cleared when a worktree is made again (R46).
  - An end at the same commit as the round's start counts the round. The Item never waits silently.
  - One-shot reviewer calls run under the Session lock.

At the end of the final fix wave: 1185 engine library tests, 53 engine binary tests, 2668 UI tests and
39 parity cases pass. The new end-to-end spec `plan-review-permission` passes 8 of 8 on the fakes.
CI ran every e2e spec (see CI).

## Done when (spec §9.3), with evidence

The real tries ran on the user's private test repository, with the real `claude` and the real GitHub.
The setup of the repository was in Ask mode. The reviewers were the real Claude (another model) and a
planted command reviewer (ruling R50). The records stay untracked in `target/acceptance/` and in the
plan's workspace, because they name the repository. Each try opened one PR (PR #39 to #42 on the
test repository). The controller closed each PR with a comment and never merged one.

| Check | Evidence | Verdict |
| --- | --- | --- |
| A plan card of at most 120 words is approved before any edit | The card had 91 words (try 1), 84 (try 3), 99 (try 4), 111 (try 5) and 101 (try 6). The engine's count and the count of the words the HUD shows were equal each time. While the card was open there was no `worker gh-1 started` line, no `fill:` line and no agent row of the Worker. The Worker's first start came after the answer. In try 6 the answer was at 01:24:13 and the start at 01:24:16. | PASS |
| A held command is allowed once, then always, with no terminal | **Once, tries 4 and 5:** the planted command was held alone and the card carried the rule `Bash(<command>)`. After Allow, the relay copy's saved flags held `--permission-mode acceptEdits --allowedTools Bash(<command>)`. The command ran. **Always, try 6 (ruling R61):** Always was pressed on the command's first card. The field showed the whole command. The approval's `always` held it. The history said `always allowed in <repository>: <command>`. The Permissions tab listed it SET HERE. The saved `--settings` of the next session copy held `Bash(<command>)` in `permissions.allow`, beside the Ask baseline. The command then ran three more times with no card. In tries 3 to 6 no text of any Question, `next` line, history line or page named a terminal. | PASS; once and always are shown on one command across two tries, not inside one Item (see "Not proven") |
| A second reviewer's Critical finding comes back as a fix round | Tries 3 to 6. The planted command reviewer printed one Critical finding on its first run (a true one: `/health` must send `Cache-Control: no-store`). Each time: `review found <n> (1 blocking)`, `review round 1 sent`, the `fix:` text with `[R1] Critical … (node)`, `FIXED: <sha>` at a new commit that adds the header line, checks again, review again, then `review passed (claude, node)`. The real Claude reviewer also found its own blocking point in round 2 of each of these tries (at `9b4fa16`, `de58785`, `2dc9e38` and `c1f6698`). In try 6 the Worker answered FIXED at the same commit. The same-commit rule counted the round, the engine escalated once, and the next commit passed the review at `1ecb138`. The second reviewer is planted, so its Critical is not a model's judgement. | PASS |
| The strip shows each step's true state | The panel's marks were compared with the store's `item.step` and the history. Try 3 read three moments, tries 4 to 6 read four: the plan card (step 5 yours), the first permission card (step 8 yours, in try 6), the review's fix round (step 9 current) and the open PR (step 12 current). Every moment agreed. The fakes' spec reads steps 1 to 8 done, 4b and 10 skipped, 9 current in the review's fix round. | PASS |

Also read in tries 3 to 6: each PR came from `worktree-gh-1` onto `main`, never from the default
branch. A PR from try 4 had a `## Review notes` section with its one Minor finding.

The records name the order of the strip: Claim (step 4) shows "next" while Plan (step 5) shows the
gold mark, because the engine claims the Item at the Worker's first start, after the plan (rulings R9,
R17 and R48). This is the engine's true state, not a fixture error.

## What the real tries found, and how each was fixed

There were six real tries. Try 6 passed. The path to it:

| Try | Result |
| --- | --- |
| 1 | FAILED at the Review step. The product was correct; the planted finding was false. |
| 2 | HUNG at the plan. A product bug. |
| 3 | FAILED on the permission check. The review check passed. |
| 4 | NOT PROVEN on Always only. |
| 5 | NOT PROVEN on Always only. |
| 6 | PASSED every check. |

1. **The false planted finding of try 1** (8 minutes). The planted reviewer said "no test for the new
   behaviour". The Worker had added a test. It rightly disagreed and answered FIXED at the same commit
   twice. The same-commit rule counted the rounds, one escalation ran, and the Item blocked with
   `review still finds: …` and RETRY. There was no silent wait, so the engine was right. The spec was
   wrong. Fixed in `63880797` (ruling R52): the planted Critical is now true and needs a real change.
   Try 1 also showed three smaller things: the planted command never ran (the Worker ignored the
   setup text, so try 2 put the line in the issue); Ask mode asked eight cards for read-only compound
   commands, each twice (see "Known gaps"); and the planner wrote an answer holding its own
   separator (see "Known gaps").
2. **The planner hang of try 2** (61 minutes with no change). The planner wrote its plan, the plan
   reviewer said "revise", and nothing happened. Cause: claude 2.1.328 leaves the row of an ended turn
   as `working` and `idle` (fact F15), with its process alive. The engine's `resumed_already` took that
   row for a resume that had already run. It recorded the revise as delivered and never stopped or
   resumed the planner. The Item had `next: null`, and no rule had a time limit for this wait. Fixed
   in `9010d13f`: the rule `resumed_already` is deleted, because every resume passes flags and makes a
   copy under a new id. A planner resume that shows no new turn blocks after 2 minutes. A revised
   turn that repeats its plan is reviewed again. The review found that only the planner's resume had
   the limit. Fixed in `68eaaf15`: every delivered resume has the 2-minute limit and blocks with the
   agent's line. The scoped re-review found no Critical or Important issue.
3. **The compound-command rules of try 3** (11 minutes). The Worker ran the planted command only
   inside compound commands (`a 2>&1 | grep …; node …`). The rule per pipe part did not clear a
   mixed compound, the held call came back, the fallback ran it in safe auto, and the copy stayed in
   safe auto (decision D12). The "always" hold never came. A fact round (F16) showed that a held
   compound is held as the whole command, and that one rule per atomic part (split on `|`, `;`, `&&`
   and `||`) clears it, while the whole compound as one rule is held again. Fixed in `b41e102c`
   (ruling R53: one rule per atomic part, and no Always for a compound) and `c9887dd2` (ruling R54: a
   command with a line break outside quotes, or a heredoc, gets no rule). Try 4 then asked the Worker
   to run the planted command as its own call.
4. **The rule-builder holes found by the reviews.** The relay builds allow rules from text the agent
   wrote. Four review rounds found ways to make a rule for text the shell never runs, or a rule wider
   than the call. No real try reached any of them. Each ruling replaced a patch with a stricter rule:
   - R55 (`a49bcd45`): a word-start `#` comment, `$'…'` and `${…;…}` made the splitter split where
     bash does not. Such commands get no rule. Edit paths with `?` or `[` get no rule.
   - R57 (`9c859043`): arithmetic contexts made the same hole. The splitter now grants rules only for
     commands in one allowlist grammar: plain words, the four operators and plain redirects. The
     older denylist is deleted.
   - R59 (`b35e6ec1`): claude 2.1.328 splits each `--allowedTools` value on its own parentheses. A
     `)` inside quotes could inject a rule, for example `echo 'x) Bash(rm -rf ~/x) Read('`. A quote
     glued to a redirect target gave an `Edit` rule for another file. Now a command with `(` or `)`
     anywhere gets no rule (ruling R60 keeps this strict on purpose). A redirect target ends at a
     blank or an operator. Empty parts and shell-changing parts (`export`, `eval`, `source`, an
     assignment only, and more) get no rule.
   - R62 (`e9c5a35e`): a WebFetch host such as `https://a),mcp__github__*,x(/` granted every tool of an
     MCP server, and `https://*/` granted every domain. Now every rule kind has an allowlist: a host,
     an MCP tool name and the first word of a Bash part. `always_entry` uses the same first-word check.
   - The scoped re-review of R62 (opus) found C2, I2, N1 and the MCP minor addressed, with no Critical
     or Important issue. Its sweep found no value on `--allowedTools` or on `--settings`
     `permissions.allow` that can split into a second rule or hold `*`. The Setup's checks cannot
     inject a rule through the baseline: the check script names are fixed and the command parse is
     strict. The re-review left five minors, parked (see "Known gaps").
   - The cost of all four: more commands fall back to one Allow in safe auto. A card still asks, and no
     text names a terminal.
5. **Allow once and Always could not show on one command** (tries 4 and 5). Claude keeps an allowed
   rule in the copy's saved options for the rest of the session (fact F1), and later resumes resume
   that copy, so the same command was never held twice in one Item. Try 4 had no second hold. Ruling
   R58 then planted a second command for Always. In try 5 that command ran with no card, because the
   session was already in safe auto after an earlier fallback Allow (R51, D12). Ruling R61 moved
   Always to the planted command's first card, early, before a fallback can change the mode. That is
   try 6.
6. **`claude rm` refuses a worktree that two sessions share** (fact F14, found in try 1's clean up).
   Each session refuses with "another finished session also records this worktree" and gives no
   discard value. The controller cleared it by hand: `git worktree unlock`, `git worktree remove
   --force --force`, `git branch -D`, then `claude rm` of both. The engine's clean up (Task 10) does
   the same in order: it retries once, lets git remove the worktree, then runs `claude rm` again. The
   real tries ran none of the engine's clean up (the controller cleaned up each try), so this path
   is proven on the fakes and by the facts only.

## Parity with the canvas

The user's rule of 2026-11-16 holds. A judge (Fable, effort medium) compared the screenshots at
1440×900, 1280×800 and 390×844 with the boards 0.1, 3.11, 3.12, 5.2, 5.3, 5.9, 5.10, 5.13, 5.14 and
7.6, and with the chosen options of the canvas page "P2 look decisions". The reports are in the plan's
workspace (`parity-judge-1.md`, `parity-judge-2.md`). The state system of board 0.1 held on every P2
screen in both passes: colour says who acts, the word says what, motion says how urgent.

- **Pass 1:** 4 MUST FIX, 5 USER DECIDES, 21 ACCEPT. The four, fixed in `ad3794bb`:
  - M1: the Always field showed one line and hid the end. It is now a field that grows with its text.
  - M2: the Item panel said "waits for a free worker" while a plan card waited. It now says "waits
    for your answer on the plan". A small table of lines does the same for the permission, question
    and QA cards.
  - M3: "− Detail" broke into two lines on a phone. It stays on one line.
  - M4: the desktop shot of the Change field cut off its buttons. The shot shows the whole card.
- **The user's decisions D13** (canvas page "P2 parity decisions", 2026-11-19), all option B, built in
  `b9ae59b0`:
  - U1: the "no review" strip is gold, like the doubt strip.
  - U2: the PR bot row shows OFF with a "Turn on" button (ON with "Turn off").
  - U3: "+ Add reviewer" opens a compact list that closes after a pick.
  - U4: the card head is "STRONGER MODEL? · #37 · ACME/DEMO" (and USAGE the same).
  - U5 (a "next" mark before the gold mark) was not a question. It is the engine's true state
    (ruling R48).
- **Pass 2:** the four MUST FIX and the four D13 choices are done. One new MUST FIX: N1, a resize
  grip on the Always field (`resize-y` in the base won over `resize-none`). One note, L1: the "no
  review" text lacked the second sentence "You decide alone." of the drawing. Both fixed in the
  final fix wave (`8a915ff7`, `5bb4bf9b`) and confirmed by the re-review.
- **Not judged from still shots:** the pace of motion; a paired remote device (the code hides Always
  for it); the ON state of the PR bot row and the closing of the reviewer list (unit tests prove
  both).

## The final review and the fix wave

The final review (Fable, the whole branch at `b9ae59b0`, 53 commits) said "ready to merge with fixes".
It found no Critical issue. The five Review Focus items of the plan held, with the exceptions below.
Five Important findings, fixed in one wave (`31d0bc03` to `f9dec23e`):

- **I1:** the same command held a second time, in a later session copy, got a "held again" card with
  no rule and no Always. This broke "allowed once, then always" for one command. Fixed in `9151cd3c`: a
  decided permission Question is forgotten when a resume that relays no rule is ordered. A test runs
  the whole path for the same command.
- **I2:** after a merge, the engine deleted the head branch of a PR that a person opened (a resumed
  Item's PR). Fixed in `31d0bc03`: only the Item's own `worktree-<name>` branch is deleted.
- **I3:** the plan of a done or skipped Item was reviewed again, with a paid call, at each Board commit.
  Fixed in `f0c3bfd6`.
- **I4:** a reviewer's issue URL after a closing keyword could close an issue through the PR text.
  Fixed for the URL form in `1e8c0ffb`. It stays open as a property (see "Known gaps").
- **I5:** the clean up's git calls ran agent-written hooks and file monitors outside the Session lock.
  Fixed in `cd4c658c`: every clean-up git call has no hook folder and no file monitor.

The scoped re-review (opus) found I1, I2, I3, I5 and the parity items N1 and L1 addressed, and I4 not
addressed as a property. It found no Critical or Important breakage in the fix.

The final review declined to judge three points of spec §10 rule 7. The controller ruled them
(R49): a remote
device may say Yes on the replace-branch card (it is a card answer, like MERGE?); a remote Allow on a
card with no rule is allowed (it is "Allow once"); a remote `planWhen` change is allowed (it is not a
command, list or machine row). If the user wants the force-push card on the desktop only, it is one
gate rule.

## CI

- Green on `328e376f` (run of 2026-11-19): `ubuntu`, `e2e-app` (every spec) and `windows`.
- The run before it, at `b9ae59b0`, failed on `ubuntu` in one test:
  `run_poll::a_poll_after_the_hand_off_comment_reads_and_rates_nothing_again`. The cause was a test
  race, not an engine race: the cause Agent's `claude stop` logged after the snapshot under load. Fixed in
  `b460e3d0` (the test waits for the clean-up end line; 5 of 5 under load).
- The commits after `328e376f` are not in a finished CI run at this writing. They are the acceptance
  spec changes and the rule-builder fixes R53 to R62 (`b41e102c` to `e9c5a35e`). See the PR's CI for
  them. Those engine commits ran their own tests and scoped reviews, not the full CI.

## Scope cuts of this phase

- The flow builder and "Your own steps" (P4). The Review rows live in the Setup tab until then.
- The Item panel's "Stop the agent" and "Change flow" (P3 rewrites the main screen; Change flow
  needs flows in P4).
- My defaults (P4). The Machines and Flows tabs stay "later".
- A real codex or gemini review (decision D10).
- No "Ask me" step setting (P4). So future steps are "next", and gold shows only when a card waits
  (ruling R17).
- A clean up for a skipped Item: no such path exists yet. Every removal handles the refusals.
- The P1 minors outside P2's code (see the plan, "Left for later").

## Not proven here, and why

- **A real codex or gemini review** (D10). Neither CLI is installed or signed in here. The presets
  come from the `--help` output (facts F3, F4) and are proven on a fake CLI. The real second
  reviewer was the real Claude on another model, plus the planted command reviewer.
- **A Copilot review with findings** (fact F5). The ask by bot login works. The bot answered with a
  COMMENTED review and no threads, because the account's Actions billing stopped the job. So the
  shape of a review with findings is proven on the fakes only. The rule that labels a comment-less
  Copilot review "did not review" may mislabel a normal one.
- **Allow once and Always on one command inside one Item** (R61). Once: tries 4 and 5. Always: try 6.
  The fakes' spec shows both in one Item, but its second command differs from its first
  (`npm run e2e:smoke -- --x`).
- **An ssh machine** (decision D8). None is available. `stub-ssh` covers the frames. The review on a
  remote host has no end-to-end spec. The `ssh-fake` run of `acceptance-ssh` fails at the push with
  "HEAD did not read: git exited 128". The ssh scenario's clone is only a `.git/config`. This is a P1
  bug (the HEAD read dates from P1) and CI does not run that spec. P2's review step is skipped in that
  scenario by an empty reviewer list.
- **The clean up on a real try.** The controller cleaned up each try by hand. Task 10's handlers for
  the `claude rm` refusals are proven by facts F11 and F14 and by the fakes.
- **A real merge.** No try merged a PR, so the real `deleteRef` of the head branch (fact F12 read the
  mutation's shape only) and the stale-branch replace card were not seen on the real GitHub.
- **A permission card under auto mode.** Fact F6: auto mode held nothing in the facts round. The
  Permissions tab's Ask mode is what makes cards common.

## Known gaps and parked items

Each item below is real and narrow. None deletes or grants anything it should not, unless it says so.

- **I4, residual.** A reviewer's note may still close an issue or mention a person through the PR text:
  "fixes GH-<n>" and HTML entities such as `&num;12` and `&commat;login` pass the cleaning. Fix:
  break the nine closing keywords and `&`. Cost if it stays: a reviewer's note, steered by the agent's
  diff, could close an issue when the PR merges. `docs/hud-contract.md` says "they close no issue",
  which claims too much until this is fixed.
- **The no-hooks folder and `claude stop`/`claude rm`.** The folder that turns git hooks off protects
  only while it does not exist. A Worker's session runs as the same user, so it could create it. The
  push has had this since P1. `claude stop` and `claude rm` run with no git hardening, and the real
  `claude rm` may run `git status` in the worktree. Fix for the next phase: `core.hooksPath=/dev/null`
  and `GIT_CONFIG_*` in the environment of those two calls. Cost if it stays: an agent that makes
  that folder could run a hook at clean up with the user's rights.
- **Ask mode asks many cards for compound commands.** Try 1 had eight cards for read-only compound
  commands, each asked twice. A command with `(`, `)`, `*`, a pipe into a file, a heredoc or a line
  break gets no rule and no Always (R28, R53, R54, R57, R59, R60). Allow on it runs the session in
  safe auto until its next step (D12). I rejected a copy of claude's own splitter that would accept
  balanced parentheses: it can change with any release. The cost is more cards. The user can add a
  single command in the Permissions tab.
- **The planner's separator in answers.** In try 1 the planner wrote an answer that held its own
  separator ("ok, as / does now (default) / 405"). The planner's prompt does not stop this yet.
- **The adopted-start case of I1.** After an engine restart in the middle of an escalation, an
  adopted session has no Allow rule but keeps the decided card. The same call held there gets one
  wrong "held again" card. Rare.
- **An empty "no review" reason** shows as ". You decide alone." (one wrong sentence).
- **The Allowed or Denied row leaves the HUD at the next resume.** The history line stays. A `BLOCKED:`
  after a message that follows a Deny escalates instead of blocking at once.
- **Retry and resumes.** A retry's resume skips the `maxWorkers` check for one turn. A resumed turn that
  repeats its last text under `done` is still not acted on for a plain Worker. The resume turn's
  text rides every snapshot.
- **The minors of the R62 re-review.** Each needs an unusual command, or the user's own typed prefix
  shown in full. Deferred to the next phase; the fixes are named in the re-review's report.
  - Reserved words (`time`, `if`, `for`, `do` and more) and `read` pass the first-word check, so
    `time export PATH=./bin; git status` and `read PATH; git status` get rules. Fix: refuse them, as
    the builtins are refused.
  - An Always entry, or a prefix typed in Settings, of one interpreter or runner word (`bash`, `env`,
    `time`) grants every command. A user who cuts Always to such a word grants all commands. Fix:
    refuse a one-word prefix that is a command runner.
  - An MCP rule of `mcp__server` with no tool part names a whole server. A real tool name always has
    a tool part; this needs an invented name in a transcript.
  - Ask's baseline `git log`, `git diff` and `git show` prefixes accept `--output=<path>`, so git
    writes that file, also outside the worktree (the same class as the `--output` note below).
  - A relative Edit rule such as `Edit(nl.txt)` matches at any depth inside the worktree.
- **The final review's minors M2 to M6** (no fix is recorded for them): the engine does not bound the
  `review` row (`fixRounds` is any `u8`; an empty Custom command is stored; desktop only, and the loop
  still ends); the review's diff base is always the default branch, so a fix round on a PR with
  another base reviews that base's commits too; a "You decide" answer that is only "(default)"
  becomes empty; the rater's `full` rung has no push block (the user's own opt-in); the job state
  may keep an old `needs` text and show a PERMISSION card for a call that is not held (fact F8 does
  not say).
- **A remote device and a Command reviewer.** Command reviewers run a program on the desktop's
  machine, so the `review` row is desktop only (ruling R14). This is the reason a paired phone cannot
  set one.
- **Ask's baseline can write a file.** `git diff` and `git log` as prefixes accept `--output`
  (decision D11 is the user's).
- **Stale and merged-by-hand branches.** A PR merged by hand before its first facts read keeps its
  branch. A stored rating from before the fix keeps its resume branch (dev stores only; every push still
  refuses the default branch). A rate-limited push waits with `next` "pushes the branch" and no other
  word.
- **Small HUD and test items.** The HUD's `shownList` fold mirrors the engine's `allow_list::shown`
  by hand (a shared golden file would remove the drift risk); focus after "± Detail"; one tab stop
  with arrow keys on the strip; the free answer on the usage card is hidden.

## Open for the user's look

The parity judge's items L2 to L4. They need no fix unless the user asks.

- **L2: two gold strips look the same.** With D13 U1 the "no review" strip and the "reviewer doubts"
  strip differ only by their label. Compare `plan-card-no-review.png` with `plan-card-doubt.png`.
- **L3: the open reviewer list on a phone.** It has seven rows of about 45 px, about 320 px in all,
  more than a third of the screen. It pushes "Blocks on" down. The first row is "Claude · another
  model"; the drawing puts it fifth.
- **L4: letter size in the Always field on a phone.** The field's text is 16 px (so a phone browser
  does not zoom on focus). The command box above it is 14 px. One command reads in two sizes in one
  card.

## Not done here

- The user's own look at the screenshots beside the boards (desktop and phone), with the PR's before
  and after screenshots (Task 17, step 5).
- The merge of `feat/user-flow-p2` to `main`. The branch stops before it.
