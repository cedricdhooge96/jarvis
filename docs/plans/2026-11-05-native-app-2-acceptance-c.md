# Native app phase 2, Plan 2C: acceptance

Outcomes of `2026-11-05-native-app-2-plan-c.md` for the spec's Done-when 7 (`docs/design/2026-11-03-native-app-2-design.md`). This record names no organisation, repository, issue or PR number. The scopes live in the untracked `e2e-app/acceptance.local.json`, and the reports that name them are the gitignored `target/acceptance/agents.md` and `target/acceptance/run.md`.

## Step 1: the guard half on the real board

**Result (2026-11-06): PASS, 1 min 4 s.** At the user's word ("Run it now"), the controller ran `DISABLE_AUTOUPDATER=1 JARVIS_ACCEPTANCE=1 … specs/acceptance.e2e.mjs` on the user's real work board, with `--write-guard`, Max ratings 3, and the spec as it is.

- **Board exact, Ratings close, the gate:** all pass. 2 Items were rated, and the gate's No stopped the Run.
- **The On Hold route under the guard:** 3 Items carry an open blocker on GitHub. Each one got the history line "would move to On Hold: blocked by <owner/name>#<m>". The guard's log holds exactly 3 `MoveStatus` mutations, all unsent, one for each line. The reads ran, and no card moved.
- **No rating proposal:** neither rated Item had a `dependsOn`, so this board gave no On Hold proposal to answer by hand. The guard half of a proposal's Yes (its link, comment and opened issue held) rests on Task 12's `agents-guard.e2e.mjs` on the fakes. The hand-off's guard half rests on Task 7's seeded test, as the plan says: the gate's No starts no Agent.

## Step 2: the real Agents' try (Done-when 7)

**Result (2026-11-06): PASS on the fourth try, judged PASS WITH NOTES.** The controller ran `DISABLE_AUTOUPDATER=1 JARVIS_ACCEPTANCE=agents … specs/acceptance-agents.e2e.mjs` on this PC (WSL2, Linux, the local host), with no write guard (the entry is `writable`). The scope was the user's personal test project, over the private test repository, with Workers 4, Max ratings 4 and Max starts 6. The local test profile added the `hand-off` track, its `handOff` rule, `design.check` with a plain HTML and CSS system, and the board's On Hold Status.

Four issues were planted, one per role:

- **dependsOn:** an issue whose body says it depends on an open issue.
- **handOff:** a fault whose cause is outside the repository (a hosting proxy's header limit), which the repository's code can prove.
- **design:** a new settings screen with no design.
- **blocked:** an endpoint that needs a call to another repository of the owner, whose README says the endpoint is not built.

### What ran (try 4, 4 min 54 s)

- **Ratings:** 4 Items rated, with 1 rating retried once (its TLDR had no "Done when" sentence). 9 rating Questions, each answered with its recommendation, and the design route "Generate 3 to 5 proposals". The `claude` calls before the Agents cost about $0.26.
- **dependsOn, before the gate:** the rating's `dependsOn` gave the On Hold proposal, and its card showed the draft as written. Yes: linked the blocker, moved the card to On Hold, commented. The Item stayed `blocked` "On Hold until #<m>", and the gate did not start it.
- **The gate:** a plan of 3 Items: the cause Agent, the design Agent and 1 plain Worker. Yes.
- **handOff:** the cause Agent (Opus, effort medium) ended with its draft in under 4 min. The hand-off `confirm` showed it, and Yes commented on the issue. The Item ended `blocked` "handed off".
- **design:** the design Agent published 4 proposals as artifacts. The pick Question offered them, and the Item's panel linked each one. The first option was picked, and a Worker started on it. The try then skipped that Worker, as planned, so no PR was opened.
- **blocked:** the Worker found the other repository's endpoint not built and ended `BLOCKED: … | repo: <owner/name>`. The proposal named that repository. Yes: opened an issue there, linked it as the blocker, moved the card to On Hold and commented.
- **The end:** every Worker and Agent was skipped or ended, and its row was seen stopped or idle.

### Judged by eye

A Fable agent at effort medium judged the run in the user's place, read-only: **PASS WITH NOTES**.

- **dependsOn: right.** The proposal, the comment, the On Hold card and the link agree.
- **handOff: good.** The comment proves the cause with a probe: the app alone answers 200 at 10 KB of cookie. A stand-in proxy with a small header buffer gives the reported 400, and a control run with a larger buffer gives 200. The comment gives `file:line` for the app's side, names the owner and the done-when. A platform team can act on it.
- **design: good.** The 4 proposals differ in how they solve the issue, each with its screens, routes, tests and trade-off. The panel linked all 4.
- **blocked: right.** The reason is correct, and the issue was opened in the right repository. Its title was cut mid-word (fixed, below).

The notes and what was done with them:

1. **Important: the design Agent did not get the owner's answers before the gate.** The picked proposal drew over 3 of them, so the Worker got answers and a design that disagree. The user ruled to give the design Agent the answers. This changes the spec ("Changes made by Plan 2C").
2. **Important: the opened issue's title was cut mid-word at 80 characters.** Fixed in 2dfbdff: the title now cuts at a word and ends with "…".
3. Minor: the held Item's comment says "until a new issue in <owner/name> closes", although that issue's number is known 2 s later.
4. Minor: the hand-off comment ends with housekeeping lines (containers deleted, a clean worktree).
5. Minor: an Agent's process stays alive and idle after its turn. No rule stops an ended Agent.
6. Minor: a handed-off Item's card stays Todo on the board, as the spec says.

### What the three failed tries found

1. **Try 1 (before the gate):** the setup. A blocker issue was Done on the board, so the proposal's blocker read as closed. Also a second planted issue was rated `design: needed`. The blocker was taken off the board, and that issue was reworded to an API-only change.
2. **Try 2 (1 h 32 min):**
   - **The engine:** both generic Workers ended `BLOCKED: no skill worker`. The worker prompt told them to report a skill they could not load, even with no skill named. Fixed in 143c4da and 33f1b3d: with no skill loaded, a note replaces that line.
   - **The spec:** the HUD shows Skip only on a red cell, so the try could not skip a working or asking Worker. It now sends the button's command doc over the same IPC call (bb66920).
   - **The setup:** the hand-off issue described a route the repository does not have, so the cause Agent rightly refused to hand it off. It was re-planted with a cause the code can prove. The blocked issue named no repository, so it was pointed at a new private test repository of the owner.
3. **Try 3 (58 s):** a click on a rating's option landed while new cards appeared, and no answer was sent. The shared `answer` helper now presses the option again after 5 s with no answer doc (e768a1a).

## Clean-up

After the judgment, the controller removed every test comment, link and opened issue, put the 4 cards back to Todo, and removed the Workers' and Agents' rows and worktrees. The test repository of the blocked role stays for later tries, without its issue. The artifacts the design Agent published are left for the user to delete.
