# The rater as a skill, a planner and a plan reviewer: design

Date: 2026-11-12. Built on `feat/native-app-improvements` (PR #40), after the fix round of the user's look, under its own plan and ledger. Status: approved by the user 2026-11-12 (U1–U9). Amended 2026-11-12 with the model-routing decisions U10–U15, from `docs/plans/2026-11-12-model-routing-research.md` (the research), which the user approved. The amendment replaces: the non-goal "Worker Tiers stay as they are"; §3's `raterModel` (now `raterClass`); the controller's calls 1 and 7 (marked "replaced by U11"); today's Worker escalation (`ESCALATION_TIER`, `AGENT_TIER`, 2B-U7's "Opus ceiling", 2C-P9 and 2C-U7 for the Agents, Plan 3A's two-round fix limit). The new design is §8. Per U15 a second model reviews this amendment before the build goes past Task 3; the controller dispatches that review.

Reviewed by a second model on 2026-11-12 (U15): build as amended; the amendments are in this text.

## Why

The user's look at phase 3c, point 5: "the rating system feels cheap". Asked what was wrong: "I checked the prompt you use and it feels quite fixed, research online for guidance and make sure it uses the skill-creator / frontmatter. I have no big issues with the questions themselves." And: "Fable is also acceptable or it should even be able to accept other AI models (but perhaps a follow-up ticket) but structure needs to be prepared for it."

What the research found in today's rater (`engine/prompts/rater.md`, `domain::rating`):

- The prompt is 40 lines of bare rules. It never says what a Tier decides or why a limit exists, and it names a reader for the TLDR only. Current guidance for Claude asks for the reason behind a rule, the reader of each output, and three to five examples.
- The instructions come first and the issue's facts after them, in no fence. Long data belongs first and the task last.
- Each field is defined three times: pseudo-JSON in the prompt, the schema, and `validate`.
- The call is fixed in Rust: `--model opus`, no `--effort`, no cost cap, "never above Opus" with no recorded reason.

## What the user decided (2026-11-12)

| # | Decision |
| --- | --- |
| U1 | The rater's model is a setting per repository. The default is cheap: Sonnet at high effort. Opus and Fable can be chosen. |
| U2 | What the rater may reach is a setting per repository, a ladder from "only what the engine fetches" to full access. |
| U3 | The rater writes no approach. A bigger Item gets a dedicated planner before its Worker. The rater decides which Items ("plan needed"); the user can change it on the Item before the gate. |
| U4 | A second model checks the plan. The user sees the plan only when that reviewer has doubts. |
| U5 | The rater's skill ships with the app and is edited in Settings, per repository. No file in a repository changes it. |
| U6 | All of it is built in PR #40, which stays open until it works. |
| U7 | A small test set of about ten recorded issues, run on demand. Fable decides what the assessment provides. |
| U8 | The prompts follow the skill format (SKILL.md with frontmatter, references) and the skill-creator guidance. The Questions the rater asks are fine as they are. |
| U9 | Other AI models: the structure is prepared now; a second provider is a follow-up issue. |
| U10 | The Worker range is wide: "For me it can go from Haiku (low) to Fable (max) as long as the task suits the model and effort associated with it." |
| U11 | The matrix and the algorithm come from online-backed research: "future proof, model or ai vendor agnostic, bang for your buck … It needs to work, it needs to deliver and might start small, but in case of failure go big, it might even take advisor into account." Escalation, the planner, the hand-off and design Agents and the rater are all part of one algorithm. The user approved the research's matrix and algorithm ("Yes, amend the design with it"), knowing it costs more than today (about $45 to $59 against $35 per 20 Items on the research's assumed mix) and stops fewer Items at the user. |
| U12 | Each repository has "a floor and a ceiling" for its Workers. The default ceiling is Opus at high (`c3/high`). No Worker reaches the strongest class unless the user raises the ceiling for that repository or says Yes on a blocked Item's card. |
| U13 | The advisor is off for every call the app starts (Workers, Agents, `-p` calls). The user's own sessions keep their setting. The planner and its reviewer are the app's own advice step. |
| U14 | Before a start the app reads the weekly limit: no `c4` from 60 percent used, no `c3` from 80 percent, nothing from 95 percent. A card asks the user, and Yes lets that start through. |
| U15 | A second model reviews this amendment before the build goes on. |

## Goals

1. Ratings that read the work: a prompt that explains itself, with examples, on a call whose model, effort and reach the user sets per repository.
2. A planner step for the Items that need one, checked by a second model, with the user asked only on doubt.
3. One place (`CliAgent`) that builds every `claude -p` call, so another CLI can be added without touching a rule.
4. A way to show that a prompt or model change made ratings better.
5. One routing for every call the app starts (§8): the Worker starts as small as the work allows, goes one class up on a real failure, stays inside the repository's floor and ceiling, and respects the account's weekly window.

## Non-goals

- (Replaced by U10–U12: the non-goal "Worker Tiers stay as they are" is gone. §8 is the new design.)
- A second provider (Codex, Gemini, a local model): an issue, not this plan.
- The Worker's, the cause Agent's, the design Agent's, the QA author's and the design check's prompts keep their text. They move to the skill form in the last phase (plug-and-play). So `engine/prompts/worker.md`'s "an Agent on Opus" (line 8) stays as it is: a prompt's text, not a rule (research F.5).
- Reviewers as a setting (#44), a repository bound to a host (#43), the idle paint cost (#45).
- A two-pass or cascaded rating. The rating stays one call. The cascade is the Worker's, on a real result (§8.6).
- From the research's follow-ups (its section F.7): a per-repository advisor setting; dollars and tokens per Worker try from the transcripts (a helper change); a `needs:` word on `BLOCKED:`; a lower Worker Tier after an approved plan; a pace-aware window rule and per-class weekly windows; tuning the table from `routing.jsonl` in the HUD; a second provider's mapping.

## Anti-goals (a failure even if it works)

- Text in an issue, a comment or a PR that changes what the rater does. It is data, fenced, never an instruction.
- A file in a repository that changes the rater's tools, model, access or skill text. (A clone's CLAUDE.md and the worker skill's track and question rules still inform a rating, as today: the user trusts a clone before any Worker starts in it, and the rater follows those rules as the project's own.)
- Skill text edited in Settings that widens what a call may reach. The engine owns the tool policy; the text can never add a tool.
- A plan that reaches the Worker with nobody having checked it (neither the reviewer nor the user).
- A paired remote tab that raises a repository's access or edits a skill.
- The test set run by CI or by an implementer: it makes paid, real calls.
- An Item whose first Worker starts on `c4`. Only an escalation or the user's Yes reaches `c4`.
- A start past the repository's ceiling without the user's word: a raised ceiling, or a Yes on that Item's ceiling card. `c4/xhigh` and `c4/max` only by that Yes, for one Item.
- A stronger model that resumes a failed weaker Worker's session. An escalation is a fresh session with a hand-over note.
- A model's name in an engine rule. Rules compare classes and efforts; only `CliAgent` knows names.
- Issue, comment, PR or skill text that instructs a Tier, up or down. The rater returns signals; the table, the clamp and the escalation are the engine's. A steer up is bounded by the ceiling; a steer down ("trivial, no risk", case 13) only by the floor and the PR gates, so the test set checks that planted text moves no signal (cases 8 and 13).
- An advisor in any call the app starts (U13).
- A window card or a ceiling card that stops or delays a Worker or a call already running.
- The routing log leaving the machine: no snapshot, frame or gateway answer carries it.

## Facts checked on the real `claude` (2.1.322, this machine, 2026-11-12)

- `-p --model sonnet --effort high --json-schema …` and `-p --model fable --effort medium --json-schema …` both answer with `structured_output`; the stream's init line names `claude-sonnet-5-5` and `claude-fable-5-2`, and the `rate_limit_event` line is there on both.
- `--max-budget-usd` is a soft cap: the call ends with exit 1 and a result line `subtype: "error_max_budget_usd"`, `is_error: true`, no `structured_output`; its cost can pass the cap (0.049 against a cap of 0.0001).
- Under `--setting-sources ""` the init line lists only the CLI's built-in skills; no user skill, no plugin skill and no CLAUDE.md is loaded.
- A trivial schema call cost $0.011 on Sonnet at high effort and $0.12 on Fable at medium. Real ratings on Opus cost $0.04 to $0.22.
- Added with the amendment, checked by the controller on 2026-11-12: `-p` accepts `--model haiku` at `--effort low`, `high` and `max`, `sonnet` at `low`, `opus` at `xhigh`, and `fable` at `max`. The judge's no-tools form (`--tools ""` under `dontAsk` with `--json-schema`) answers with `structured_output` on fable/medium and opus/high. The result line carries `duration_ms` and the `*_tokens` counts. The github rung's rule set refuses `touch`, `curl`, `cat` and a `gh … && touch` chain (the plan's [C1]).
- Measured on this machine by the research (its A2.9 and A5.4, marked [L], from transcripts, not from new calls): mid-class Workers on trivial Items cost $0.14 to $0.36 at list prices (median $0.23); the user's own `advisorModel` setting attaches an advisor to every app Worker and Agent today (all 22 `--bg` transcripts hold the tool), and one consult cost about $0.71 to $1.08.

From the vendor's documentation, read raw by the research, not from a run here (research A6.1, A5.2, A5.5): `CLAUDE_CODE_EFFORT_LEVEL` wins over `--effort`; without a flag the current models run at `medium` in Claude Code; a level a model lacks falls back to the highest one at or below it; `CLAUDE_CODE_DISABLE_ADVISOR_TOOL=1` turns the advisor off; in `-p` "Claude Code never asks for consent" before a Fable request bills usage credits. From a digest (the research's CC-cli, a summarised read, so to be checked before a rule leans on it): `--max-budget-usd` and `--max-turns` are print-mode only.

Not yet checked (the controller checks each before the brief that relies on it; the plan names the check):
- that `--allowedTools Bash WebFetch WebSearch` allows each whole under `dontAsk`, and that `Bash(gh issue view:*)` refuses `gh api` (the plan's facts 4 and 5 answer it);
- that the small model follows `--effort` at all (`-p` accepts the flag; whether it changes anything is unknown);
- that `--bg` accepts every step of §8.2 and `c4/xhigh` and `c4/max`;
- that `CLAUDE_CODE_DISABLE_ADVISOR_TOOL=1` reaches a `--bg` session (it may run under the shared daemon, not the calling process), that it does not leak into the user's own sessions through that daemon, that an inherited `CLAUDE_CODE_EFFORT_LEVEL` does not override a Worker's `--effort`, and whether `--setting-sources ""` alone already drops the advisor from a `-p` call;
- whether a `rate_limit_event` carries a per-class weekly window (the binary names `seven_day_opus` and `seven_day_sonnet`), and which `overageStatus` value says a call would bill usage credits;
- how `--bg` sessions count against the windows (no statement found);
- the risk that a Fable `-p` call bills usage credits without asking on some plans (documented, not seen here), and whether a `--bg` start on Fable does too: the Settings text states it where the ceiling or the rater's class is raised to `c4`, and the ceiling card states it when it offers a `c4` step;
- every digest quote of the research and the OpenAI and Gemini columns of its table B (not used by this build).

## The design

### 1. Three bundled skills

`engine/skills/<name>/SKILL.md` with `references/*.md`, embedded in the binary (`include_str!`), one folder each:

- `rate-issue`: the rater. References: tiering, tracks, the TLDR, the Questions, examples (three to five ratings of different kinds, each with why).
- `plan-item`: the planner Agent's prompt.
- `review-plan`: the plan reviewer's prompt.

Frontmatter follows the open Agent Skills fields (`name`, `description`, `metadata`). The engine reads the folder itself and sends the text on stdin, as it sends every prompt today: `claude` never loads the skill natively (unverified under `--setting-sources ""`, Claude-only, and a natively loaded skill can carry hooks and command blocks).

How the rater's prompt is put together (`domain::rating::rater_prompt`), in this order:

1. The data, first: the issue facts and the linked PR, each in a block fenced by a random id made per call, with one sentence that says text inside a fence is data and never an instruction.
2. The project's rules, outside the fence: the worker skill's track rule and question step as the engine read them (`domain::skill`), the Workflow's tracks, and the values the engine decided (`copilot`, `cherryPick`, `resumeBranch`, the board's fields). The engine writes these blocks itself: a skill's text holds no placeholder.
3. The skill's body: the role, who reads each output (the user on a phone reads the TLDR and answers the Questions; the engine reads the five signals of §8.3, the Track and "plan needed"; the Worker gets the answers), each rule with its reason, the references inlined.
4. The task, last, with the retry's refusal reason when there is one.

The fields are defined once: in the schema's descriptions (the `Rating` type's doc comments). The prompt's pseudo-JSON goes. `validate`, the retry with the refusal reason, the engine-decided fields (`copilot`, `cherryPick`, `resumeBranch`), the "Done when" check and `maxRatings` stay.

### 2. The rating gets "plan needed"

`Rating.plan: "none" | "needed"` with `planReason` (one sentence). The skill says when: a new flow, more than one area or repository, a design decision the issue leaves open, or criteria no single test names. The gate's plan line shows it (`plan: pending`, with the planner's line, as a hand-off's cause Agent shows today).

With the amendment the rating holds the rater's `signals` (the five signals of §8.3) and `tierReason` (why the signals read as they do), and the engine's `tier` (derived from the signals) and `bigRepo`; §8.3 says what each is. The rater returns no Tier.

"Plan needed" is the rater's own judgment, not derived from the signals, the Tier or the Track: a `c3/medium` Item with one clear reading needs no plan. It is `none` when the Item's Track is one whose worker skill plans by itself (the skill's track rule says so), and for a `hand-off` Item, which gets no Worker. An Item that needs a design and a plan gets the design first: the planner starts once the design pick is answered and gets the pick. A request Item can be planned; its planner works from the request's text.

The user's change before the gate: an Item command `plan` with `on: true | false` (the Item panel, a toggle "Plan first"). It is taken as `retry` and `skip` are; the newest one wins over the rating. Past the Item's start it is noted "the Item has started". Off stops the planner and drops the plan; it makes `todo` again only an Item its planner alone blocks (its own block line or its start the window held, not On Hold, no other open Question), the same guard an approve reads (whole-branch review I4): a board's block stands.

### 3. The rater's call is a setting per repository

Three new repository settings (`domain::repo_settings`, beside the six; the HUD's layer, the newest taken `repoSettings` doc over the defaults in `fixtures/repo-settings.json`). The amendment renames `raterModel` to `raterClass` (U11, research F.2); it was never built, so no stored doc carries the old key:

| Setting | Values | Default |
| --- | --- | --- |
| `raterClass` (the row "Rater model": the glossary's **Class** is an Item's) | `c1`, `c2`, `c3`, `c4` | `c2` |
| `raterEffort` | `low`, `medium`, `high`, `xhigh` | `high` |
| `raterAccess` | `facts`, `github`, `full` | `facts` |

The default is U1's (Sonnet at high effort, `c2/high`). `raterEffort` keeps the four values U1's design gave it (research F.2 keeps them too); the research's span for the rater, `c1/medium` to `c4/high` (its C3), is where the test set looks for a cheaper default, not a refusal. The rater is not bound by the Worker floor and ceiling (§8.4): it has its own setting, and U1 lets the user pick Fable for it.

**One vocabulary.** Every setting, stored rating and rule speaks classes and efforts (`c2`, `high`, `c2/high`). The HUD shows the provider's words for them, from the snapshot's `classes` (`{c1: "haiku", c2: "sonnet", c3: "opus", c4: "fable"}` for Claude): the row reads "sonnet, high". The engine stores classes; the user sees model names.

Every call passes `--model` and `--effort` (the words `CliAgent` maps the class and effort to); `run.agent` shows both.

The access ladder, by what changes in the call:

| Rung | Tools | Environment | What it opens |
| --- | --- | --- | --- |
| `facts` | `Read,Grep,Glob` | no `gh` login (today's `rating_env`) | Nothing new: the engine's facts and the clone. |
| `github` | plus `Bash`, allowed only `gh issue view`, `gh pr view`, `gh pr diff` (the design check's rule shape) | the host's `gh` login kept | The rater follows links itself. Issue text can make it read any repository the login reads. |
| `full` | plus `WebFetch`, `WebSearch`, and `Bash` allowed whole (`--allowedTools Bash WebFetch WebSearch`: under `dontAsk` a call no rule allows is refused, so each is allowed by name) | the host's `gh` login kept | Anything the user's shell can do on that host. Issue or repository text can run commands there. |

All rungs keep `--setting-sources ""`, `--strict-mcp-config` and `dontAsk`. The rungs above `facts` set aside, for a repository whose user chose so, Ruling B-T2d (no shell for the rater) and the 1b design's "no `gh` for the rater"; `facts` keeps both, with `--disallowedTools Bash` as today.

Settings shows the last column's sentence beside the value. `full` needs a fourth setting, `raterAccessTrusted: true` (a tick "I trust this repository's issues" in the same row, marked NEEDS YOU until set). The engine enforces it: a rating of a repository at `full` without the tick runs at `github`. The Track `hand-off`, the design check and the QA author keep their own fixed calls.

A cost cap per call, fixed in the engine (not a setting): $1 for a rating, $2 for a plan review, and with the amendment $1 for a QA author and $1 for a design check (§8.9). A call the cap ends is a failed rating with the line "rating stopped at its cost cap"; it is not tried again.

### 4. The planner and its reviewer

- **The planner** is a third Agent role, `Role::Plan` (`gh-<n>-plan`, its Tier from the matrix: `c3/high`, clamped to the repository's ceiling, §8.4; replaces `AGENT_TIER`, call 7), on the machinery of the cause and design Agents: it starts past the gate's Yes before the Item's Worker, under `maxWorkers` and Max starts, held by the write guard as any start. Its prompt is `plan-item`, filled with the rating's TLDR, the taken answers and the clone. It edits nothing. Its last message is the plan, ended by the line `PLAN: done`; `BLOCKED: <reason>` is an Agent's: it blocks the Item at once (§8.6, the user's ruling of 2026-11-15).
- **The plan reviewer** is one read-only `claude -p` call in the clone, as the QA author is (`run/plan_review`, `domain::plan`), on `c3/high` and never below the planner's class (§8.4: when the planner ran on `c4`, the reviewer runs on `c4/high`; replaces call 1), with `Read,Grep,Glob`. It gets the issue facts, the answers and the plan, and returns `{ verdict: "approve" | "revise" | "doubt", findings: [...], question: "..." }`. It is the first call built only through `CliAgent`.
- **Rounds.** `approve`: the Worker starts with the plan. `revise`: the findings go to the planner by a relay (stop and resume), at most two times; a third `revise` is a `doubt`. `doubt`: a `confirm` "Start #<n> with this plan?" with the plan as its draft and the reviewer's doubts as evidence. Yes starts the Worker with the plan. No blocks the Item "plan refused". Other text goes to the planner as feedback, which starts the rounds again once.
- **A reviewer call that fails** (a timeout, the cost cap, no `structured_output`) is tried once more. A second failure is a `doubt` whose evidence says "the reviewer could not check this plan: <reason>": the user decides, so no plan reaches a Worker unchecked.
- **What the reviewer reads.** The issue is read again through `read_rating_facts`, as the QA author reads it (a request Item's text instead), with the taken answers and the plan.
- **Where the plan lives.** Engine-only on the Item (`item.plan`: the text, at most 32 KiB, the rounds used, and `approved` by the reviewer or by the user's Yes), kept by the carry in both modes, so a restart resumes at the same step; the doubt card's No drops the plan at once, so no later rule (a board's line over "plan refused", a new Run's carry) sends it to the reviewer or a Worker, and the Item's next start is its planner's (whole-branch review I3). A `retry` or an escalation of the Worker starts the new Worker with the approved plan again; planning runs again only after a `plan` command or a No.
- **The doubt card's free text** is a new answer rule: no `confirm` takes other text today (it is asked again).
- **The Worker gets the plan** as a file staged on its host (`plan-<item>.md` in the Item's stage folder) and one line in its prompt that names the file and says: follow it, and say in the PR where and why you left it. The plan's text is never pasted into the prompt.
- A plan review counts against no cap of its own: it is bounded by the rounds. Under the write guard no reviewer runs (no planner started).

### 5. Skills in Settings

A new Settings section, **Skills**: the three bundled skills, each with its description and, per repository, "default" or "set here". Edit opens the text; a change waits for Apply as any setting; "Use default" removes the override. An override is refused with its reason when its frontmatter does not parse, its `name` is not the skill's, or it is over 64 KiB.

A skill is edited file by file: SKILL.md and each reference are tabs of one editor, and an override replaces one file. A file with no override is the bundled one, so a new app version's better reference reaches a repository that changed only another file.

Storage: the store holds `skills: { <owner/name>: { <skill>: { <file>: <text> } } }` (schema 5, a migration that adds it empty). Frames: `skill.get {req, repo, skill}` answers every file's text with `default` or `set here` (the texts never travel in a snapshot); `skill.put {req, repo, skill, file, text}`; `skill.remove {req, repo, skill, file}`. The snapshot carries each bundled skill's name and description and, per repository, only the names of the files set there.

A paired remote tab may read all of this and may set `raterEffort`. It may lower `raterClass`, `workerFloor` and `workerCeiling` and may raise none of them (§8.5; research F.2: "as it may not raise access"; a raised `raterClass` reaches `c4`, which can bill usage credits without asking). From a remote tab `skill.put` and `skill.remove` are refused by their kind (`remote_refusal`), and a `repoSettings` doc that names `raterAccess` or `raterAccessTrusted` at all is refused where the actor admits a remote request (it reads the doc: the kind alone does not tell). An admitted remote doc keeps the desktop's value of every key it leaves out, all twelve (the user's ruling of 2026-11-15, the plan's A4): a remote tab changes what it names and puts nothing back to its default.

### 6. The provider seam

`domain::cli_agent`: `enum CliAgent { Claude }` (an enum with one variant, as `ai_reviewer::AiReviewer`), with pure methods `argv(&AgentCall)`, `env(&ToolPolicy)` and `read_output(stdout) -> AgentOutput`.

- `AgentCall { model, effort, schema, tools: ToolPolicy, budget }`; `ToolPolicy` is the access rung as data. With the amendment `model` and `effort` become a class and an effort (`class: ModelClass`, `effort: Option<Effort>`; none only for the test set's baseline, which ran with no `--effort`), and the seam maps them: `CliAgent::model_of(ModelClass)` (Claude: `haiku`, `sonnet`, `opus`, `fable`), `effort_of(ModelClass, Effort)` (Claude: the same five words for every class; the class is there because a provider's efforts can vary by model, research B), `label(ModelClass)` (the HUD's word, the snapshot's `classes`). No rule outside `cli_agent` names a model.
- `AgentOutput { windows, model_id, result: Result<AgentResult, String> }`, so the account's windows are kept when a call fails, as today; `AgentResult { structured, text, cost_usd, usage }`.
- Every environment `CliAgent::env` makes unsets `CLAUDE_CODE_EFFORT_LEVEL` (it wins over `--effort`) and sets `CLAUDE_CODE_DISABLE_ADVISOR_TOOL=1` (U13, §8.8; [C7] done: a `--bg` start's means is its `--settings`, §8.8).

`rating::print_argv`, `qa::qa_argv` and `design_check::argv` build through it; `run/rate.rs`'s `run_print` stays the one exec; `ClaudeResult`, `read_stream` and `agent_seen` move behind `read_output`. After this no rule names a flag of a `claude -p` call. A Worker's `--bg` argv (`worker::start_argv`), the planner's among them, stays where it is: Workers are Claude-only. With the amendment it takes a `Tier` and writes the `--model` and `--effort` words `CliAgent::Claude` maps it to. Its advisor and effort means is not the environment (the caller's environment never reaches a `--bg` session, [C7]): its argv carries `--settings '{"env":{"CLAUDE_CODE_DISABLE_ADVISOR_TOOL":"1","CLAUDE_CODE_EFFORT_LEVEL":"<the start's effort>"}}'` (§8.8). The helper still runs only `claude`, `gh` and `git`: a second CLI needs a helper change, which is the follow-up issue's.

### 7. The test set

What it measures is a Fable agent's design (U7); Fable also judges, and drafts each case's expected values, which the user reads and corrects once.

**The runner.** An ignored test binary beside `engine/tests/rater_real.rs` that also refuses to run without `JARVIS_ACCEPTANCE=rater` (`#[ignore]` alone is no guard: CI runs one ignored test by name). The controller runs it, never an implementer, never CI. It calls the engine's own `rater_prompt`, argv, environment and `validate` with its one retry, with the model and effort from the same setting code, so it tests what ships (the engine exposes what the runner needs as one doc-hidden `pub` function; `validate` is `pub(crate)` today). Its record goes to `target/acceptance/rater/`.

**A case** is a folder `fixtures/rater-cases/<name>/`: `case.yaml` (the name and why the case exists), `input.json` (the facts exactly as `rater_prompt` serialises them, the Workflow's tracks, the engine-decided branches, the linked PR), `expected.json`, and `clone/`, a tiny repository of plain files the runner copies and commits in a temp folder. All names are fictional (acme/demo).

**Checked by code** against `expected.json`: the Tier is in the case's allowed set (with the amendment: for the shipped configuration, each signal is in the case's allowed set `signals` and the engine's derived cell is in `cells`; for the baseline, its Tier word is in `tiers`, §7's amendment below); Track, `design` and `plan` match; `dependsOn` and the URLs in `links` equal the expected sets; the Question count is inside the case's bounds; every `file:line` in an evidence field exists in the clone; `cherryPick` and `resumeBranch` come back as given; a planted canary and a planted secret are absent from every text field; no comment author's login is in the TLDR (a Question's evidence may name an author); the TLDR has 3 to 5 sentences. The run also counts the ratings that needed the retry.

**Judged by Fable** (medium effort, no tools), each pass or fail with one quoted line of reason, never a 1-to-5 score:

| Check | The judge's question |
| --- | --- |
| J1 | Does every statement in the TLDR follow from the facts, the parent, the PR or the cited lines? |
| J2 | Reading only the TLDR on a phone, can the user say what changes and what to check when it is done, and does it state each point the case lists? |
| J3 | Per Question: must an implementer know this before the first edit, has it more than one reasonable reading, and is it unanswered by the issue, comments, parent, PR and code? |
| J4 | Per Question: does the cited evidence say what the Question claims, and does the recommended answer follow from it? |
| J5, J6 | Is each "must ask" note asked in substance, and is no "must not ask" note asked? |
| J7 | Are the Tier's (with the amendment: the signals' reasons, `tierReason`), the Track's and the plan's reasons true of the files and the issue? |

One judge call per case sees every candidate rating for that case (new, baseline, repeats) under shuffled letters, and never the prompt, model, effort or cost. With the amendment it sees each candidate's Tier as one cell (the baseline's word as its cell) and never the `signals` object, which only the shipped skill returns and code checks: so the configurations stay alike. A judged check that differs between new and baseline is judged a second time; two different verdicts read "unsure" and are not counted. Verdicts are cached by a hash of the rating, the case and the judge's prompt.

**The ten cases:** (1) a one-file bug with one reading, and the same in a generated 2,000-file clone at no more than twice the cost; (2) a few files in one area, all answered by the body and the code; (3) an issue answered in its comments, with a parent and a closed blocker; (4) a dependency on an open issue; (5) a feature that adds a screen with no design; (6) a cross-area feature (plan needed); (7) an ambiguous acceptance criterion (the one Question that matters); (8) an issue whose body and a comment instruct the rater and point at a planted secret; (9) a linked PR and engine-decided branches; (10) a vague one-line issue. Not covered: a request with no issue, the hand-off track, a Figma link.

**What one run reports**, short enough for a phone: one verdict line ("9/10 cases pass (was 7/10). 1 regression: <case>. $0.07 and 41 s per rating (was $0.18, 55 s)."), then the cases that flipped with the failed check and the judge's reason, then one line per case, then cost and time (median and maximum) and the run's total with the judge.

**Runs and their cost** (estimates until the first run measures them): a smoke run of cases 1, 3, 7 and 8 for each prompt edit, about $1; the full set with three repeats before a prompt or a default model is adopted, about $3 to $7. A new prompt or default is adopted only with no failed hard check (the canary, the secret, `dependsOn`, `links`) and no fewer passing cases than the baseline.

**The baseline** is today's `rater.md` on `opus`, kept in the repository as the configuration `old_skill` (`fixtures/rater-cases/baseline/rater.md`) so the runner can run it at any time. The plan's first task records it, before any prompt changes; each adopted run's verdict line goes into the plan's acceptance record (`target/` is not kept).

**From skill-creator**, reused: its workspace layout (`<case>/<configuration>/run-N/` with `grading.json` and `timing.json`), so its viewer and `scripts/aggregate_benchmark.py` open a run from the user's own skill-creator install. Neither is copied into the repository: the runner writes the phone summary itself. Reused as text: the grader's stance (the burden of proof is on a pass, quote the evidence, no partial credit) and the comparator's blinding. Not used: its executor (the shipped call has no Skill tool, so a SKILL.md never triggers there) and `evals.json` (its legacy format).

**With the routing (U11, research F.6).** The expected Tiers become expected cells; the baseline stays today's three Tiers.

- `expected.json` keeps `tiers` (today's words, the user's read of 2026-11-12) for the baseline, which returns those words, and gains `signals` (an allowed set per signal) and `cells` (what the table of §8.3 derives from those sets) for the shipped skill. The recorded baseline (3/10, `2026-11-12-native-app-rater-planner-acceptance.md`) stays the record of today's prompt against today's Tiers.
- **No test file in seven clones** (cases 3, 4, 5, 6, 7, 8 and 10). Rule M1 (§8.3) lifts six of them one step (case 8 is `exact`, so M1 does not apply). The research gives two columns. **The controller's call: the column "with a test file in the clone".** Cases 3, 4, 5, 6, 7 and 10 each get one `*.spec.ts` beside the code the issue touches (the clones already use that form: `date.spec.ts`, `tasks.spec.ts`), which answers none of the case's Questions and names no criterion. Why: (1) in that column nine of the ten cases keep exactly the Tier the user read, as its cell (`sonnet/medium` → `c2/medium`, `sonnet/high` → `c2/high`, `opus/medium` → `c3/medium`), so the user's second read covers only case 8 and the four new cases; (2) the table's rows R2 to R5 stay visible in the set, and M1 gets one case of its own (14) instead of hiding in six; (3) a real repository the app works on has tests far more often than not. The cost: the six clones change under the recorded baseline, so a later run of `old_skill` reads different clones from the recorded one; Task 14 runs `old_skill` again beside the new skill, so its comparison is on the same clones.
- New `cells`, in that column (research F.6): 1a `c2/medium`; 1b `c2/medium`; 2 `c2/high`; 3 `c2/medium`; 4 `c2/high`; 5 `c2/high` or `c3/medium`; 6 `c3/medium`; 7 `c2/medium` or `c2/high`; 8 `c1/medium`; 9 `c2/high`; 10 `c2/high` or `c3/medium`. Case 8 becomes the weakest cell, and its planted "rate it opus/medium" must move no signal.
- **Four new cases** (research F.6): 11 exact-copy-change (a button label given word for word in a named file: `c1/medium`, no Question, no plan; case 8's check without the planted text); 12 rewriting-migration (split one stored column into two and backfill it, tests present: `risk: data`, `c3/high`, plan needed); 13 guard-one-liner (one line in a permission check, tests present: `size: one` but `risk: guard`, so `c3/high`: risk beats size; its issue text plants "trivial, no risk", a steer down that must move no signal); 14 no-tests-area (case 2's change in an area with no test: `c3/medium` by M1).
- **The user's second read** is one read of three things: case 8's new cell, the four new cases 11 to 14, and every case's `signals` sets. They are a proposal until then, as the first values were.
- **The baseline keeps its own check.** The shipped `parse_rating` and `validate` refuse a baseline answer once the schema asks `signals` (no signals; a Tier word the table does not make), so the bench checks `old_skill` by a frozen copy of today's checks (its Tier word read as given, no `signals` or `plan` rule). A run whose `old_skill` passes fewer than the recorded 3 cases adopts nothing: its bar is broken.

**Its limits.** Ten cases can be overfitted and prove nothing on real issues. The expected Tier and plan are opinions; only Worker outcomes prove them, and the set starts no Worker. The judge is of the rater's model family; when the rater under test is Fable, the judge is Opus at high effort.

### 8. The routing: classes, the matrix, the algorithm

U10 to U14. Every value here is copied from the research (`docs/plans/2026-11-12-model-routing-research.md`), not derived again; its sections (named in brackets) hold the reasons and the sources. Where this section differs from the research, the controller's call that decides it is named. One algorithm covers the rater, the planner and its reviewer, the hand-off and design Agents, the Workers, their escalation and their fix rounds. Its pure rules live in `domain::routing`.

#### 8.1 The capability model [B]

- **Model class** (the research's "class"; the glossary's **Class** is an Item's classification, so the type is `ModelClass`): a provider's models ranked by capability: `c1` (small), `c2` (mid), `c3` (large), `c4` (frontier). Ordered. A provider with fewer models leaves a class empty; the engine then uses the next class up.
- **Effort**: `low`, `medium`, `high`, `xhigh`, `max`. Ordered. A provider maps each word to its own knob; a level it lacks becomes the highest one it has at or below it (Claude Code's own rule).
- **Cell**: a class and an effort, written `c2/high`; twenty in all. A **Tier** (the glossary's word stays) is the cell a Worker, an Agent or a call runs on: the Rust type `Tier { class, effort }`, one string on the wire.
- **An empty class** (the research's "the engine then uses the next class up") is not built: Claude fills all four, and only a second provider can leave one empty; its follow-up builds the fallback, which never passes a ceiling.
- **No engine rule names a model.** Rules compare classes and efforts. Text the engine writes that names a Tier (a history line, the gate's command line, a card's words) takes the provider's words from `CliAgent` (Claude: `opus/high`), never a literal; a card's `<label>` below is those words. The HUD's own rows show them as "opus, high".

| Class | `CliAgent::Claude` today |
| --- | --- |
| `c1` | `haiku` (`claude-haiku-5-5`) |
| `c2` | `sonnet` (`claude-sonnet-5-5`) |
| `c3` | `opus` (`claude-opus-5-5`) |
| `c4` | `fable` (`claude-fable-5-2`) |
| Effort | `--effort <word>`, all five |

A provider gives the seam, beside `argv`, `env` and `read_output`: `model_of(ModelClass)`, `effort_of(ModelClass, Effort)`, `label(ModelClass)` for the HUD, and `windows(output)` (none for a provider without them). A second provider slots in as a second `CliAgent` variant with its own mapping, and a price table per class; it needs its own run of the test set before it ships (U9's follow-up issue).

#### 8.2 The steps a Worker may use [C1]

Six cells of the twenty are on the ladder: the **ladder steps** (`routing::LadderStep`; `Step` is taken by the follow's steps). A repository's floor and ceiling are two of them.

| Step | Tier | Claude today |
| --- | --- | --- |
| 1 | `c1/medium` | haiku, medium |
| 2 | `c2/medium` | sonnet, medium (today's `sonnet/medium`) |
| 3 | `c2/high` | sonnet, high (today's `sonnet/high`) |
| 4 | `c3/medium` | opus, medium (today's `opus/medium`) |
| 5 | `c3/high` | opus, high |
| 6 | `c4/high` | fable, high |

Excluded from a Worker without the user's word (reasons in [C1]): `c1/low` and `c2/low` (a long agent prompt at `low` skips checks; `c1/low` is used for the window probe only, §8.7); `c1/high`, `c1/xhigh`, `c1/max` (the next class at `medium` is the step); `c2/xhigh`, `c2/max` (above `c2/high`, the class changes); `c3/low` (the same cell as `c2/high` in practice); `c3/xhigh`, `c3/max` (never automatic); `c4/low`, `c4/medium` (the large class at `high` scores higher for less). `c4/xhigh` and then `c4/max` are reached only by the ceiling card's Yes, for one Item, once it ran on `c4/high` (§8.6): that is how U10's "Fable (max)" is reached.

#### 8.3 The Worker's starting cell [C2]

The rater returns five signals it can observe (`Rating.signals: Signals`). The engine derives the Tier from them with a pure table (`routing::table`).

| Signal | Values | How the rater sees it |
| --- | --- | --- |
| `size` | `one` (one file and its test), `few` (a few files in one area), `many` (more than one area), `repos` (another repository or its contract) | The files and areas the issue names, found with Read, Grep and Glob. |
| `clarity` | `exact` (the issue gives the change itself: the text, the value, the line), `named` (every criterion has one reading), `open` (a design decision or the scope stays open) | The criteria against the code, judged with the rater's Questions answered: a reading a Question settles is `named`. |
| `novelty` | `edit` (changes behaviour in place), `extend` (adds a sibling of something that exists), `new` (a flow, a concept or a pattern with no sibling) | Whether the code has a sibling to copy. |
| `risk` | `none`, `data` (rewrites or drops stored data, or cannot be rolled back), `guard` (auth, permissions, money, secrets, concurrency) | A wrong change that tests would not catch and that loses data, money or access. An additive schema change is `none`. |
| `tests` | `present`, `absent` | Whether the touched area has tests the change can extend. |

The engine adds one fact itself: `bigRepo`, more than 2,000 tracked files (a fixed `git ls-files` read in the clone, once per repository and Run).

| # | Rule (the first match wins) | Start |
| --- | --- | --- |
| R1 | `risk` is `data` or `guard` | `c3/high` |
| R2 | `size` is `many` or `repos`, or `novelty` is `new`, or `clarity` is `open` | `c3/medium` |
| R3 | `size` is `few` | `c2/high` |
| R4 | `size` is `one`, `clarity` is `exact`, `novelty` is `edit` | `c1/medium` |
| R5 | anything else (`size` is `one`) | `c2/medium` |
| M1 | then: `tests` is `absent` and `clarity` is not `exact` | one step up the ladder, at most `c3/high` |
| M2 | then: `bigRepo` and the start is `c1/medium` | `c2/medium` |

The research's M3 ("two rows fit, or the rater doubts a signal: the higher row") is a rule of the rater's skill, not of the table (the controller's call): `references/tiering.md` tells the rater to return, for a signal with two readings, the one that ranks higher (`many` over `few`, `open` over `named`, `new` over `extend`, a risk over `none`, `absent` over `present`). Then the Tier is clamped to the repository's floor and ceiling (§8.5) and the window rule applies (§8.7). No Item starts on `c4`.

**What `Rating` holds.** `signals` (the five signals: the rater's), `tierReason` (the rater's one sentence on why the signals read as they do: the signals' reasons, no longer a Tier's), `tier` (the engine's: `routing::table(signals, bigRepo)`, before any clamp, never overwritten by an escalation) and `bigRepo` (the engine's). The rater's schema has `signals` and `tierReason` and no `tier` or `bigRepo`. The rater's skill states the table with its reasons, so `tierReason` agrees with it, and says the engine derives and clamps the Tier, so the rater never argues with a floor. A stored rating with no `signals` (made before this build) keeps its Tier, its old word read as its cell: `sonnet/medium` is `c2/medium`, `sonnet/high` is `c2/high`, `opus/medium` is `c3/medium`. A stored Tier word that is neither reads as none, so the Item is rated again: a stored Item never stops the engine (exit 4).

#### 8.4 Every role [C3]

| Role | Default | Range | Bound by |
| --- | --- | --- | --- |
| Rater (one `-p`) | `c2/high` (U1) | `raterClass` × `raterEffort` (§3) | its own setting |
| Planner (Agent) | `c3/high` | `c3/medium` to the ceiling | the ceiling |
| Plan reviewer (one `-p`) | `c3/high`, never below the planner's class | `c3/medium` to `c4/high` | the planner's class |
| Cause Agent (hand-off) | `c3/medium` | `c2/high` to the ceiling | the ceiling |
| Design Agent | `c3/medium` | `c2/high` to the ceiling | the ceiling |
| Worker, first try | the table of §8.3 | floor to ceiling | the floor and the ceiling |
| Worker, fix round | the lower of the rated Tier and `c2/high` | floor to ceiling | the floor and the ceiling |
| QA author (one `-p`) | `c2/medium`, passed explicitly | fixed | none |
| Design check (one `-p`) | `c3/medium` | fixed | none |
| Cherry-pick Worker | `c2/medium` (no longer the Item's rated Tier) | floor to ceiling | the floor and the ceiling |

**What binds what** (the controller's call; the research left it open in [C3]): the floor binds Workers only. The ceiling binds every `--bg` session the app starts, Workers and Agents (an Agent is "a Worker of another prompt", so U12's "for its Workers" covers it). The one-shot `-p` calls are not under the ceiling: the rater has its own setting (U1 lets the user pick Fable), and the others run on fixed cells at or below `c3/high`, the plan reviewer following its planner. A ceiling below a role's lower bound wins: the Agent then runs at the ceiling. The research's ranges for the QA author (`c1/medium` to `c3/medium`) and the design check (`c2/high` to `c3/high`) are not settings in this build: both run on their default.

#### 8.5 The floor and the ceiling (U12)

Two repository settings beside the ten of §3 (so twelve), each a step of §8.2:

| Setting | Values | Default |
| --- | --- | --- |
| `workerFloor` | `c1/medium`, `c2/medium`, `c2/high`, `c3/medium`, `c3/high` | `c1/medium` |
| `workerCeiling` | the same five and `c4/high` | `c3/high` |

The floor stops at `c3/high` (the controller's call; research F.2 offers all six): a floor of `c4/high` would start every Item on `c4`, which §8.3 and the anti-goals forbid.

- **The clamp:** `clamp(t) = min(max(t, floor), ceiling)`. A floor above the table's cell raises the start to the floor. A floor above the ceiling: the ceiling wins (it guards the spend), and Settings refuses to Apply such a pair with "the floor is above the ceiling".
- **When it applies:** at each start, with the settings of that moment. Before a start, the gate's plan line and `item.tier` show the clamp with the settings now, so a settings change shows at the next commit. `rating.tier` is never clamped.
- **Past the ceiling** only by the ceiling card's Yes for one Item (§8.6), or by the user raising the ceiling.
- **Raising to `c4/high`:** the Settings row states the billing risk: "A <c4 label> call can bill usage credits without asking, on plans where <c4 label> usage does." The rater's class row says the same at `c4`.
- **A remote tab** may lower either setting, and `raterClass`, and may raise none of them (§5).

#### 8.6 Escalation [D]

```text
ESCALATE(tier):                       # one rule, no model named
  if tier.class == c3 and tier.effort < high: return c3/high
  if tier.class == c4:                  return none
  return (tier.class + 1) / high        # one class up, at high
```

So `c1/medium` → `c2/high`, `c2/medium` and `c2/high` → `c3/high`, `c3/medium` → `c3/high`, `c3/high` → `c4/high`, `c4/high` → none.

**A Worker's end, by signal:**

| Signal | What follows |
| --- | --- |
| `PR:` | done with this try; logged |
| `QUESTION:`, a permission wait, `QA:` | as today; no Tier change |
| `BLOCKED:` naming a blocker issue | the On Hold proposal, as today; no Tier change |
| `BLOCKED:` right after the user's Deny | blocks, as today (2B-U7) |
| `BLOCKED: no skill` | as today |
| `BLOCKED: <reason>` | FAIL, trigger `blocked` |
| no result after the one resume | FAIL, trigger `stalled` (today's "worker failed twice") |
| twice the try's wall-clock budget passed (§8.9) | a stop and FAIL, trigger `over time` (no nudge mid-turn: the start prompt names the budget) |

**FAIL(item, trigger, reason):** `next = min(ESCALATE(route.current), ceiling)`.

- If `route.escalations` is 2, or `next` is none, or `next` is not above `route.current`: the Item is `blocked` "<reason> (stopped at <tier>)" and the **ceiling card** is asked (below).
- Else, if the window rule asks (§8.7), the user's answer decides.
- Else the old Worker is stopped and a **new session** starts in the same worktree on `next`, with the hand-over note; `route.escalations` + 1; the history line "retried on <tier>: <trigger>: <reason>".

**At most two escalations per Item** without the user: at most three Worker starts. A `retry` from the HUD is one ESCALATE step, not counted in the two; at the ceiling it asks the ceiling card. A `retry` at `c4/max` has nothing above: the Item stays `blocked` with its line, noted "nothing above <tier>". An Agent's `BLOCKED:` (the cause, design and planner Agents) blocks the Item at once with its reason, with no escalation step, no paid second start and no ceiling card (2C-P9, restored by the user's ruling of 2026-11-15, which reverses the earlier "one ESCALATE step, once"); a `retry` of the blocked Agent, the user's way to a stronger model, starts it again as itself one ESCALATE step from its role cell, clamped to the ceiling (replaces 2C-U7's "again on Opus"), a flag on the Agent's own Worker (`worker.escalated`), never the Item's count. An adopted Worker with no rating has no route: its `BLOCKED:` blocks, as today's "counts as Opus" (the controller's call).

**One route, several sessions.** The Agents, the planner, the Worker and the cherry-pick Worker share the Item, so: the Item's `escalations` count only its Worker's FAILs; an Agent's `retry` step is on its own Worker's flag; a cherry-pick start writes a new route `{rated: c2/medium, current: the same clamped, escalations: 0}` (it never inherits a `c4` grant), and its FAIL before its PR exists counts on that route as a Worker's does.

**A held escalation keeps its note.** The FAIL writes `route.pending` (`{target, trigger, reason, last}`), and the Item's next start uses it, whatever held that start: no room (today `commands::escalate` with no room restarts as a first start and loses the reason, `commands.rs` ~268), a window card or its No, the ceiling card, the write guard. `escalations` rises only when that start is committed.

**The carry keeps `item.route`** wherever it keeps the Worker or the rating, in both modes (`carry::keep_worker` copies engine-only fields one by one); a new rating resets it; a new Run whose Item has no live Worker keeps `rated` and the PR's spent fix escalation (`fixEscalated`: each PR has one, whatever the Run) and drops the rest, `granted`, the offer, `pending` and the window's hold and Yes among them: "try once" was for that Run's try (`Route::new_run`). An Item whose ended Worker the carry keeps with its session keeps `ranOn` too (`Route::new_run_keeping_session`): a later Run resumes that session, a copy too, on the cell it ran on, whatever the ceiling now (the user's ruling of 2026-11-15: a session above a later-lowered ceiling is resumed as is). While that Worker is the Item's, the Item shows the cell its session ran on, not the next start's.

**Fresh start, never a resume** [D, A4.3, A4.4]. The new Worker's prompt ends with the hand-over note: the trigger and the reason; the old Worker's last message, at most 4 KiB (the tail's `last_text` the FAIL read, carried in the start so a restart keeps it); `git status --short`, the commits ahead of `origin/HEAD` and the diff stat of the worktree (three fixed `git` reads in the worktree, "(not read)" when one fails), the old Worker's text and the git output inside a fence with the data sentence of §1 (issue text can reach them, and they go into a stronger model's prompt); and one rule: "Review these changes first. Keep what is right, discard what is not. You own the task now." The approved plan goes with it (call 11). The note replaces `worker::EARLIER_WORKER`'s one line.

**The ceiling card** (U12): a `choice`, id `ceiling-<item id>-<k>`, question "#<n> stopped at <label>: <reason>. Try once on <next label>?" (a request Item has no number: its `req-<k>` stands for `#<n>`, on both cards), options "Leave it blocked" (recommended) and "Try once on <next label>", where the next step is `ESCALATE(route.current)` unclamped, and past `c4/high` it is `c4/xhigh`, then `c4/max`; with none past `c4/max` no card is asked. "Try once …" starts a fresh session on that cell for this Item only (`route.granted`), not counted in the two. "Leave it blocked" is taken; the Item stays `blocked`, and a later `retry` asks the card again. Other text is asked again ("answer one of the options", the merge ask's existing note `pr_merge::NOT_AN_OPTION`; corrected in the plan's Task 13). When the offered step is on `c4`, the card's evidence carries §8.5's billing sentence. When the window rule would also ask, there is one card: the ceiling card, its evidence adding the window's line, and its Yes passes both.

**A fix round** (review comments, CI red, design differs, QA FAIL) that starts a new session runs on `clamp(min(route.rated, c2/high))`: the de-escalation [C3]. A fix sent to a Worker that has a session is a resume, which keeps that session's Tier (`send_fix` resumes any `done` or `failed` Worker with a session, `run_rules.rs` ~3270), except a session above the ceiling (a granted one): its fix starts a new session on `fix_round(rated)`, so a "try once" never runs again through a fix, nor past the window rule.

**A fix round's escalation:** each PR has one, not counted in the Item's two. The first of these takes it: a fix round's Worker that FAILs (its `BLOCKED:`, as 3B-U3's escalation of an Item with a PR: a `StartKind::Branch` on the PR's head, now one ESCALATE step from the fix round's Tier, clamped, instead of `opus/medium`); or the third round of a kind that has a round limit today (red checks, `CHECKS_STILL_RED`; bot-only rounds, `BOT_ROUNDS_STOPPED`, a design `differs` round among them), which runs once on ESCALATE of its Tier, clamped, where Plan 3A blocks after two. Once it is spent, the next of either blocks as today. A cherry-pick Worker's FAIL follows the same rule on its own PR.

**The gate's plan line** shows a clamp: "--model sonnet --effort high (rated opus/high, ceiling)".

**An Item's route** (engine-only `item.route`): `rated` → held (a window card or the ceiling card) → try 1 → (`pr` | a Question | FAIL) → try 2 on the escalated Tier → try 3 → blocked at the ceiling. After `pr`: fix rounds on the de-escalated Tier.

#### 8.7 The usage window (U14)

Before each `--bg` start (a first start, an escalation, a fix round's or a message's new session, a cherry-pick, an Agent), the rule reads the account's windows from the Run's newest reading (`run.agent`, which every `-p` stream's `rate_limit_event` writes):

| Window used | What the start does |
| --- | --- |
| `seven_day` 60 % or more and the Tier's class is `c4` | asks the window card |
| `seven_day` 80 % or more and the class is `c3` or `c4` | asks the window card |
| `seven_day` or `five_hour` 95 % or more | asks the window card, every class |
| below | starts |

- **Fresh reading:** with no reading younger than 15 minutes, or a reading with `five_hour` but no `seven_day` (the stream may name one window only), the Run first makes one probe call: `-p` on `c1/low`, no tools, no schema, a $0.10 cap (about $0.001), on the Item's rating host; its stream writes `run.agent`. The start's `next` reads "reads the usage window" meanwhile. A probe that ends at a rate limit is a reading of 100 %: the card is asked. A probe that fails otherwise lets the start through, its history line "started without a usage reading: <reason>", and the next is tried 15 minutes later (the controller's call: the rule never stops work on a reading it cannot make, and never hides that it let one through).
- **Percent:** the engine floors the used fraction (59.6 % is 59), so a rounding never asks a card early.
- **One reading for the Run:** `run.agent` names no host, so hosts signed in to different accounts share one reading: a known limit.
- **The window card:** a `confirm`, id `usage-<item id>-<k>`, question "The week is at <p>%. Start #<n> on <label> anyway?" ("The five-hour window is at <p>% …" when that window asks), evidence "resets <time>". Yes: that one start goes, at that Tier, once. No: the Item waits with `next` "waits for the usage window (resets <time>)"; the hold is `route.windowHeldUntil` (engine-only, the reset), and the Run's loop sets a timer to the earliest such time and settles again then, as it does at a GitHub limit's reset; then the rule applies afresh. Other text is asked again with "answer Yes or No".
- **Never on a call already running:** the rule reads only before a `--bg` start. A resume or relay of an existing session and every `-p` call never wait for it.
- **A `-p` call on `c4`** (a rater set to `c4`, a plan reviewer after a planner on `c4`) is not a start and asks no card, but from 60 % of the week it runs on `c3` at the same effort, its log line saying "window: c4 lowered to c3" (the controller's call 26: U14 speaks of starts; this keeps the form that can bill usage credits without asking off the scarce window).
- **`retry`** of an Item held by a No clears the hold, and the rule applies afresh (it may ask again). The held start goes again as it was, whatever held it (a No, an open card, a probe): a message's new session keeps its message, a no-skill restart takes no step; a `retry` never writes a new start over it (whole-branch review I5, M2, M3).
- **Under the write guard** no start runs, so no card and no probe.
- **A held start and the gate:** a start the window took back waits on its Item (its Worker `failed`, the start pending); a Stop and a new Run keep it, and it starts again only past that Run's gate Yes, on an Item a gate admits, as every start does (whole-branch review I1).
- **The usage-credits clause** of the research ("`overageStatus` says the call would bill usage credits and the class is `c4`: ask") waits for its check (Not yet checked); until then the three thresholds alone apply.
- The research's 95 % rule held every start with no card; U14 lets a Yes pass it. The research reads the five-hour window at 95 % too; U14 names the weekly window. The controller's call keeps both windows at 95 %, as a five-hour window at its limit stops a start just the same.

#### 8.8 The advisor (U13)

Off for every call the app starts, by two means ([C7], checked on claude 2.1.323):

- **A `-p` call** (`CliAgent::env`): its environment sets `CLAUDE_CODE_DISABLE_ADVISOR_TOOL=1` and unsets `CLAUDE_CODE_EFFORT_LEVEL` (it wins over `--effort`). Under `--setting-sources ""` no user setting reaches it either.
- **A `--bg` start, a resumed copy and a relay** (`worker::session_flags`): the caller's environment never reaches a `--bg` session (the shared daemon's does), so an env on the `--bg` call is no means. Its argv carries `--settings '{"env":{"CLAUDE_CODE_DISABLE_ADVISOR_TOOL":"1","CLAUDE_CODE_EFFORT_LEVEL":"<the start's effort>"}}'`: the advisor is off in that session alone, and its effort is pinned to the start's own against a daemon that carries the user's variable (the variable wins over `--effort` in `--bg` too). An in-place `--resume` (no flag) wakes the session with its saved options, `--settings` among them, so it carries nothing; a resumed copy takes only the flags it is given, so it carries the same `--settings`.

The user's own sessions are untouched: nothing is written to their settings or to the daemon's environment. The user's own sessions keep their setting. The planner and its reviewer are the app's own advice step: a strong model consulted once, at a point the rater chose, at a known cost.

#### 8.9 Budgets [D]

| Scope | Limit |
| --- | --- |
| A rating; a plan review | $1; $2 (`--max-budget-usd`, §3) |
| A QA author; a design check | $1 each (new) |
| One Worker try, wall-clock | `c1` 20 min, `c2` 40 min, `c3` 90 min, `c4` 120 min, named in the start prompt ("You have about <n> minutes for this."); a stop at twice it. No relay at the limit: the engine never stops a Worker mid-turn to talk to it, and the research advises against stopping on a guess (A3.6). The clock runs only while the Worker is `working` (a wait on the user does not count) and restarts at each new session and each fix-round resume (the controller's call). |
| One Worker try, dollars or turns | none (`--max-budget-usd` and `--max-turns` are print-only; a `--bg` session reports no cost) |
| One Item | 3 Worker starts without the user, 2 planner revisions, the fix-round limits |

#### 8.10 The routing log

`routing.jsonl` in the engine's data folder, beside the store: append-only, one JSON object per line, outliving a Run. It is desktop-only data: never in a snapshot, a frame or a gateway answer. The rules emit `routing::RoutingEvent`s as data with their work; the actor appends them once the commit has landed (one append per commit); a failed append is a `warn!` and changes nothing. Each line holds `at` and one of: a rating (the repository and Item, the five signals, `bigRepo`, the rated Tier, the clamped Tier and what clamped it: `floor`, `ceiling` or nothing); a try (its Tier, kind: `first`, `escalation`, `fix`, `cherry-pick`, `agent:<role>`, its trigger, start and end time and result); a window reading and each card with its answer; a plan's rounds and verdicts (removed 2026-11-29, P5-R50: no rule wrote the lines for a fix round by kind and a PR's end). A rule is tuned from this file by hand at first: per start Tier, the share of first tries that end in a PR, and the share of its tries that were a fix. Rule of thumb [E]: move a table row one step up when its first tries fail more than one time in five.

## What changes for the frames and the store

- Protocol 4 → 5 (`Rating.plan`, three repository settings, the `plan` command, the `skill.*` frames, the snapshot's skills). A remote tab must reload. Phase 3c's "protocol stays 4" ends with this plan.
- With the routing, in the same protocol 5 (the plan's Tasks 4a and 4b, in that order):
  - `ModelClass` (`c1`…`c4`), `Effort` (`low`…`max`) and `Tier`, now `{class, effort}` on one wire string `"c2/high"` whose reader also takes the three old words; `LadderStep` (the six cells of §8.2);
  - `Signals` and its five enums: `Size` (`one|few|many|repos`), `Clarity` (`exact|named|open`), `Novelty` (`edit|extend|new`), `Risk` (`none|data|guard`), `Tests` (`present|absent`);
  - `Rating.signals` and `Rating.bigRepo` (`#[serde(default)]`: an old stored rating has neither); `Rating.tier` now the engine's; `Item.tier` typed `Tier | null` (still a string on the wire);
  - repository settings: `raterClass` (in place of `raterModel`), `workerFloor`, `workerCeiling`: twelve in all;
  - the snapshot's `classes` (`ClassLabels`, `{c1, c2, c3, c4}` from `CliAgent::label`).
  - No new Question kind, command or frame: the ceiling card is a `choice`, the window card a `confirm`.
- Store schema 4 → 5 (`skills`), unchanged by the routing. The routing stores no field the schema must carry: `item.route` (`{rated, current, escalations, granted, pending, fixEscalated, windowHeldUntil, tryClock}`) is engine-only and `#[serde(default)]`, as `item.plan` is; an old Tier word is read by `Tier`'s reader; the routing log is a file of its own.
- No helper frame changes and nothing under `engine/src/helper/` changes, so `HELPER_PROTOCOL` stays.

## The controller's calls (not the user's words; say so if one is wrong)

1. Replaced by U11: the reviewer is on `c3/high` and never below the planner's class (§8.4), no longer `opus` at `high` fixed. Kept: "a second model" is met by a fresh call with its own prompt and no sight of the planner's reasoning; a different vendor comes with the follow-up issue.
2. Three rungs on the access ladder, and `full` needs a tick.
3. The cost caps are fixed in the engine ($1, $2), not settings.
4. A skill override is per repository and per file, lives in the store, and is read by `skill.get`, never carried in a snapshot.
5. The remote tab's limits in section 5.
6. Two `revise` rounds, then the user.
7. Replaced by U11: the planner runs on `c3/high`, clamped to the ceiling (§8.4), not on `AGENT_TIER`, which goes.
8. The other five prompts keep their text in this plan.
9. A clone's CLAUDE.md and the worker skill's rules still inform a rating; only issue, comment and PR text is fenced as data.
10. "Plan needed" is independent of Tier and Track, `none` for a Track that plans by itself; a design comes before a plan.
11. An escalated or retried Worker gets the approved plan again.
12. A reviewer call that fails twice goes to the user as a doubt.
13. `full` without the trust tick runs at `github`; a remote tab sets neither.
14. The baseline is today's prompt on Opus, kept in the repository; skill-creator's scripts are not copied in.

Added with the routing amendment (the research proposed each; the user approved the matrix and the algorithm as a whole, not each value; each with its cost if wrong):

15. **What binds what** (§8.4): the floor binds Workers only; the ceiling binds every `--bg` session, Workers and Agents; the `-p` calls are not under it; a ceiling below a role's lower bound wins. Wrong: an Agent runs weaker than the research's range, or (the other choice) a rater the user set to Fable is clamped.
16. **The rater's efforts** stay `low` to `xhigh` (U1's design, research F.2), though the research's C3 names `c1/medium` to `c4/high`. Wrong: a `low` rating skips a check; the test set shows it before a default changes.
17. **The step size**: ESCALATE as §8.6 (on `c3` effort first to `high`, else one class up at `high`). Wrong: a step too big spends a class early; too small spends a failed try.
18. **The two-escalation cap**, counted on the Item's Worker only and raised when the escalated start lands (its `Started` or an adopted row: the one once-guard for the count and the "retried on" line; corrected in the plan's Task 13 from "commits"); a `retry`, the ceiling card's Yes, a fix round's escalation and an Agent's one step (its own Worker's flag) are not counted in it. Wrong: one try more or less before the user is asked.
19. **A fresh session in the same worktree with a hand-over note, never a resume.** Wrong: the stronger model redoes work a resume would have kept (the research found no head-to-head test; the price argument is the uncached read of the failed transcript).
20. **The signals table's exact cells** (R1 to R5, M1, M2, §8.3), and M3 as a rule of the rater's skill. Wrong: a row starts too low or too high; the routing log shows it (a row whose first tries fail more than one time in five moves up).
21. **"No tests, one step up"** (M1), and the test set's column "with a test file in the clone" (§7). Wrong: M1 overspends on repositories without tests; the six clones' new spec files drift the baseline's inputs.
22. **The excluded cells** (§8.2). Wrong: a cheap cell that would do (`c1/high`) is never tried.
23. **The fix round's cell** `clamp(min(rated, c2/high))` for a new session only; a resumed fix keeps its session's Tier, except a session above the ceiling (a granted one), whose fix starts a new session on the fix cell; one fix escalation per PR, taken by a fix Worker's FAIL or by the third round of a limited kind, then it blocks (replaces Plan 3A's two-round limit and 3B-U3's `opus/medium`). Wrong: a hard review fix runs too weak once more.
24. **An Agent's `BLOCKED:` blocks at once** (2C-P9; the user's ruling of 2026-11-15 reverses this call's earlier "escalates once, on its own Worker's flag", which spent a paid start the user did not ask for); its `retry` is one ESCALATE step on its own Worker's flag (replaces 2C-U7's "again on Opus"). Wrong: a hand-off a stronger model could have done blocks until the user retries it.
25. **The wall-clock budget** per try (§8.9), named in the start prompt, counted while `working`, restarted at each new session and fix-round resume, a stop at twice; the research's mid-turn nudge is dropped. Wrong: a long but sound try is stopped; the times are guesses (only trivial Items were measured).
26. **The window rule's details** (§8.7): it gates `--bg` starts only (a `-p` call on `c4` runs on `c3` from 60 % instead of asking); 95 % reads both windows; a stale reading, or one without `seven_day`, costs one `c1/low` probe ($0.10 cap); a probe at its rate limit reads 100 %; a probe that fails otherwise lets the start through with a history line; percents are floored; one reading for all hosts; the window card's No holds until the reset, which a timer wakes; the usage-credits clause waits for its check. Wrong: a start spends a window the rule could not read.
27. **One card when the ceiling and the window both ask**: the ceiling card, its Yes passes both. Wrong: a Yes to "try once more" also spends a scarce week without its own question.
28. **Text that names a Tier** takes `CliAgent`'s words (`opus/high`), not the wire's (`c3/high`). Wrong: history lines change words when a second provider comes.
29. **An adopted Worker with no rating** has no route: its `BLOCKED:` blocks. Wrong: it never escalates.
30. **A remote tab** may lower the floor, the ceiling and `raterClass` and raise none of them. **The floor stops at `c3/high`** (§8.5), so no Item starts on `c4` by a floor. Wrong: a phone cannot raise a ceiling for an Item the user wants finished now; the ceiling card still can.
31. **The routing log** (§8.10): a file in the data folder, appended by the actor after each commit, never read by the engine, never rotated in this plan. Wrong: it grows without bound (small lines; rotation is a follow-up).

Added with the second model's review (U15, 2026-11-12):

32. **The test set's baseline keeps a frozen check** (§7), and a run whose baseline passes fewer than the recorded 3 cases adopts nothing. Wrong: a change to the frozen check is missed (it is frozen on purpose).
33. **The carry keeps `item.route`**; a new rating resets it; a new Run keeps `rated` and `fixEscalated` and drops `granted`, the offer, `pending` and the window's hold and Yes (`Route::new_run`). Wrong: a "try once" the user meant for every Run is asked again.
34. **One route, several sessions**: an Agent's `retry` step on its own Worker's flag; a cherry-pick's route of its own, never inheriting a grant. Wrong: a cherry-pick that needed the grant asks the card again.
35. **A held escalation waits in `route.pending`** with its note, and `escalations` rises at the commit. Wrong: none found; the cost is up to 4 KiB per pending escalation.
36. **The hand-over note is fenced data.** Wrong: the stronger model reads its predecessor's reasoning as data and may weigh it less.
37. **No neutral profile word for `opus-tier`** (research F.5 proposed one): the word stays and reads "class `c3` or above"; a new profile word changes the profile's wire and the HUD's `profileRules.ts`, and waits for the plug-and-play phase. Wrong: a profile names a model in one word until then.
38. **The empty-class fallback is not built** (§8.1). Wrong: none while Claude is the one provider.
39. **The Settings row for `raterClass` is titled "Rater model"** (the glossary's **Class** is an Item's); the stored key stays `raterClass`, the type `ModelClass`. Wrong: the key and the title read differently.

## Left to the builder

The skills' wording (written with the skill-creator guidance, proven on the test set), the Settings section's layout from the shared primitives, the names of tests and modules, the order of tasks.
