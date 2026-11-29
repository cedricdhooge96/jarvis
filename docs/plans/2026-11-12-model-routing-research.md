# Model routing for the rater, the Agents and the Workers: research and design input

Date: 2026-11-12. Status: a design input. The controller turns it into an amendment of `2026-11-12-native-app-rater-planner.md` and its plan. Nothing here is built. No paid `claude` call was made for it.

The user's requirements (2026-11-12): the range goes from the weakest model at low effort to the strongest at max effort "as long as the task suits the model and effort"; "start small, but in case of failure go big"; a floor and a ceiling per repository; the planner, the hand-off Agent, the design Agent and the rater are part of the algorithm; the advisor is considered; the result is vendor-neutral and backed by research.

## How to read the evidence

Each finding has a strength: **[M]** a measured benchmark, **[V]** vendor guidance, **[C]** a project's convention, **[O]** opinion, **[L]** measured on this machine.
How a source was read: *raw* means the page's own text was read or grepped here. *digest* means a research subagent read it through a fetch tool that summarises; a digest quote can be a paraphrase, so check it before it goes into a committed rule.

Sources (each claim below names its key):

| Key | Source | Read |
| --- | --- | --- |
| A-cost | https://platform.claude.com/docs/en/about-claude/models/optimizing-for-cost-and-intelligence | raw |
| A-price | https://platform.claude.com/docs/en/about-claude/pricing | raw |
| A-choose | https://platform.claude.com/docs/en/about-claude/models/choosing-a-model | raw |
| A-effort | https://platform.claude.com/docs/en/build-with-claude/effort | raw |
| A-advisor | https://platform.claude.com/docs/en/agents-and-tools/tool-use/advisor-tool | digest; three lines raw |
| A-skill | the `claude-api` skill that ships with `claude` 2.1.322, `shared/model-migration.md` and `shared/cost-optimization.md` (Anthropic's text, read locally) | raw |
| A-advblog | https://claude.com/blog/the-advisor-strategy | digest |
| A-harness | https://www.anthropic.com/engineering/effective-harnesses-for-long-running-agents | digest |
| CC-advisor | https://code.claude.com/docs/en/advisor | raw |
| CC-model | https://code.claude.com/docs/en/model-config | raw |
| CC-sub | https://code.claude.com/docs/en/sub-agents | digest |
| CC-cli | https://code.claude.com/docs/en/cli-reference | digest |
| Sub-fable | https://support.claude.com/en/articles/15424964-claude-fable-models-on-your-plan | digest |
| Sub-credits | https://support.claude.com/en/articles/12429409-manage-usage-credits-for-paid-claude-plans | digest |
| Sub-sdk | https://support.claude.com/en/articles/15036540-use-the-claude-agent-sdk-with-your-claude-plan | digest |
| SP | superpowers 7.0.0, `skills/subagent-driven-development/SKILL.md` (the installed plugin, read locally); https://github.com/obra/superpowers | raw |
| GSD | https://github.com/open-gsd/gsd-core/blob/main/docs/CONFIGURATION.md (the successor of `gsd-build/get-shit-done`) | raw |
| Aider | https://aider.chat/2024/09/26/architect.html (raw) and https://aider.chat/docs/leaderboards/ with its data file (digest) | mixed |
| Cursor | https://cursor.com/docs/cursor-router | digest |
| Cline | https://docs.cline.bot/core-workflows/plan-and-act | digest |
| OpenRouter | https://openrouter.ai/docs/guides/routing/routers/auto-router | digest |
| Copilot | https://github.com/github/docs/blob/main/content/copilot/concepts/models/auto-model-selection.md | digest |
| FrugalGPT | https://arxiv.org/abs/2305.05176 | digest |
| RouteLLM | https://arxiv.org/abs/2406.18665 | digest |
| AutoMix | https://arxiv.org/abs/2310.12963 | digest |
| HybridLLM | https://arxiv.org/abs/2404.14618 | digest |
| CascadeRouting | https://arxiv.org/abs/2410.10347 | digest |
| SWE-Router | https://arxiv.org/abs/2607.00053 | digest |
| Difficulty | https://arxiv.org/abs/2608.18280 | digest |
| Psychometrics | https://arxiv.org/abs/2604.00594 | digest |
| ContinueRestart | https://arxiv.org/abs/2610.35971 | digest |
| FailFast | https://arxiv.org/abs/2608.03222 | digest |
| SWE-Live | https://arxiv.org/abs/2505.23419 | digest |
| Epoch | https://epoch.ai/publications/what-skills-does-swe-bench-verified-evaluate | digest |
| Vals | https://www.vals.ai/benchmarks/swebench | digest |
| Roulette | https://www.swebench.com/post-250820-mini-roulette.html | digest |
| OH-stuck | https://docs.openhands.dev/sdk/guides/agent-stuck-detector | digest |
| SWE-agent | https://swe-agent.com/latest/reference/model_config/ | digest |
| OpenAI | https://developers.openai.com/api/docs/guides/reasoning , `/docs/models`, `/docs/pricing`, `/docs/guides/model-selection`; Codex: https://learn.chatgpt.com/docs/config-file/config-reference , `/docs/non-interactive-mode` | digest |
| Gemini | https://aistudio.google.com/docs/thinking , `/docs/pricing`; https://geminicli.com/docs/cli/cli-reference/ , `/docs/cli/model-routing/` | digest |
| Local | Worker and Agent transcripts of the test repository on this machine (2026-11-04 to 11-09), the `claude` 2.1.322 binary's strings, and `docs/plans/*acceptance*.md` | raw |

## A. The findings

### A1. How others choose a model per task

1. **superpowers picks by role and by task shape, and names the cheapest model as a trap.** "Use the least powerful model that can handle each role." Mechanical work with a complete spec in 1 or 2 files: a cheap model. Several files with integration: a standard model. Design judgment or broad code understanding: the most capable. "Turn count beats token price ... the cheapest models routinely take 2-3× the turns on multi-step work — costing more overall. Use a mid-tier model as the floor for reviewers and for implementers working from prose descriptions." [C] (SP)
2. **superpowers escalates late and with fresh eyes.** Fix rounds 1 to 3 resume the same implementer. Rounds 4 and 5 start "a fresh implementer on a more capable model", "at least one tier above the implementer that got stuck", with a report file as memory. On `BLOCKED` it separates four causes: missing context (same model, more context), more reasoning needed (a more capable model), too large (split), a wrong plan (rule on it). [C] (SP)
3. **GSD has fixed profiles per agent, and an optional cascade.** `balanced` (its default): "Opus for planning only, Sonnet for everything else". `budget`: "Sonnet for code-writing, Haiku for research/verification". The planner is on Opus in every profile but `budget`; the executor is on Sonnet in every profile but `quality`; plan checkers and verifiers are on Sonnet or Haiku. Its `dynamic_routing` (off by default) starts cheap and escalates one tier on a "soft failure (verification inconclusive, plan-check FLAG, etc.)", with `max_escalations` 1. [C] (GSD)
4. **Claude Code documents three pairings.** `opusplan` uses the large model in plan mode and the mid model to execute. A subagent takes a `model` and an `effort` of its own. The advisor lets the main model consult a stronger one. Its own table says when each one runs the stronger model. [V] (CC-model, CC-sub, CC-advisor)
5. **Aider's architect and editor split helped in 2024 and does not always help now.** In 2024 the best pair beat its architect alone by 3 to 10 points (o1-preview alone 79.7%, with an editor 85.0%; a mid model alone 77.4%, with itself as editor 80.5%; o1-mini alone 61.1%, with an editor 71.4%). On the later polyglot board, o3 (high) with a cheaper editor scored 78.2% against 81.3% for o3 alone, for about 17% less cost. [M] (Aider; the 2024 numbers are from older models and an edit-format benchmark.)
6. **The commercial "auto" routers classify each request by task type and difficulty, then pick the cheapest model that should do as well.** Cursor: "runs a classifier on each agent request and routes it based on task type and complexity". OpenRouter: "favors a change in reasoning effort when that's enough, and switches models only when the gain is worth it". Copilot: "reserving higher-cost reasoning models for problems that truly need it". Cline keeps one model for Plan and one for Act. None publishes its accuracy. [V] (Cursor, OpenRouter, Copilot, Cline)
7. **Anthropic documents both starting strategies.** "Start efficiency-first" with the smallest model and "upgrade only if necessary", or "start capability-first" and step down later. Its cost guide says: "For most agent workloads, start with Claude Opus 5.5 at its default effort (`medium`)", and "High-volume work with outputs you can check: Try Claude Haiku 5.5 first." [V] (A-choose, A-cost). **This conflicts with finding 1** ("least powerful first"). The measured data in A2 says when each is right.

### A2. What is measured about class, effort and cost (the Claude 5 family)

Anthropic's own runs. It calls them "directional, not guarantees". All are [M] from A-cost unless noted.

| Benchmark | Cell | Solved | Cost |
| --- | --- | --- | --- |
| SWE-bench Pro subset | mid class, `high` | 87.6% | $0.11 per solved task |
| SWE-bench Pro subset | mid class, `medium` | about 7 points lower | about 59% of the cost per task |
| SWE-bench Pro subset | large class, `low` | 87.4% | $0.11 per task |
| SWE-bench Pro subset | large class, `medium` | 92.8% | $0.21 per task |
| SWE-bench Pro subset | large class, `high` | 95.3% | $0.29 per task |
| SWE-bench Pro subset | large class, `xhigh` | 96.7% (one run) | $0.74 per task |
| SWE-bench Pro, 463 problems | frontier class, `low` | 94.6% | $0.39 per solved task |
| SWE-bench Pro, 463 problems | frontier class, `high` | 96.3% | $1.39 per solved task |
| Internal agentic coding | mid class, `medium` / `high` | 62.7% / 77.8% | $0.16 / $0.33 per attempt |
| Internal agentic coding | large class, `medium` | 86.6% | $0.84 per attempt |
| Internal agentic coding | frontier class, `medium` | 88.9% (one run) | $1.34 per attempt |
| Managed Agents task set, 79 tasks | small class, `medium` | 93% (one run) | about $0.011 per passed attempt |

What follows from the table:

1. **The mid class at `high` and the large class at `low` are the same cell in practice**: the same score "inside run-to-run noise, for about 7% more per solved task".
2. **Above the mid class at `high`, change the class, not the effort.** The large class at `medium` adds 5 points for twice the cost. The mid class has no measured cell above `high`.
3. **The large class at `high` beats the frontier class at `low`** on this benchmark (95.3% for $0.29 against 94.6% for $0.39). The frontier class at `high` buys about 1 point over the large class at `high` for almost five times the cost. Anthropic: use the frontier model "when your evals on Claude Opus 5.5 at higher effort still fall short".
4. **`xhigh` and `max` rarely pay.** Large class `high` to `xhigh`: 1.4 points for 2.5 times the cost. "Most of the gain in capability is already present at `high`, and above it, gains are uneven" (A-effort, on the frontier model). `max` "may show diminishing returns and is prone to overthinking" (CC-model).
5. **Lower effort changes behaviour, not only depth.** At `low` the mid model is "more likely ... to stop and check in with the user before finishing, or to skip verifying a change" (A-skill); the small model at `low` is "more likely to skip a search, stop early, or skip a check" (A-effort). [V]
6. **A cheap first run with a re-run of the failures is the cheapest measured policy.** Large class: everything at `low`, the failures again at `high`: about 97% for about $0.17 per task, against 95.3% for $0.29 with everything at `high`. "At `low`, 13% of tasks failed." "Use this policy for the saving, not the lift. Most of the small lift is the second attempt." It needs "a failure signal", and "every first-pass failure takes two runs' worth of wall-clock time". From these numbers a failed task's re-run costs about 1.6 times an average task.
7. **The small class has thin coding evidence.** One run on 79 easy tasks. No SWE-bench Pro number is published for it. Vals (digest, an archived board, older models) shows the small model of another vendor at 93.0% for $0.04 per test against 96.2% for $1.15 for its large model. [M, weak]
8. **Prices** (A-price, per million tokens, input / output / cache read): small $0.10 / $0.50 / $0.01 (five times that for prompts over 100,000 tokens); mid $2 / $10 / $0.10; large $4 / $20 / $0.20; frontier $8 / $40 / $0.20. A one-hour cache write costs twice the input price. Caches are per model, so a model switch starts cold.
9. **On this machine [L]:** 15 Worker runs of the mid class at `medium` on trivial planted Items cost $0.14 to $0.36 each (median $0.23) at list prices, took a median of 2 minutes and 15 model requests. 7 Agent and Worker runs of the large class cost $0.27 to $1.10 (median $0.46). These are API-equivalent estimates from the transcripts' token counts; the acceptance records hold no Worker cost ("a `--bg` session reports none", `2026-11-03-native-app-2-acceptance-a.md`). Ratings on the large class cost $0.04 to $0.37 (`2026-11-02-native-app-1b-acceptance-b.md`, `2026-11-03-native-app-2-acceptance-a.md`). A real try of three Workers with QA took 5 min 42 s (`2026-11-05-native-app-2-acceptance-b.md`).

### A3. Routing and cascades in research

1. **Cascades and routers save money on question-answering tasks.** FrugalGPT: "up to 98% cost reduction" at the best single model's quality. RouteLLM: "over 2 times" cheaper "without compromising the quality". Hybrid LLM: "up to 40% fewer calls to the large model". AutoMix: "over 50%" less cost. [M] None of the four tested a coding agent.
2. **They all depend on a good quality estimate.** "The strategy will fail if the quality estimates are inaccurate"; a cascade pays only when the estimate after an attempt is much better than the one before it (CascadeRouting). AutoMix's self-check is "often noisy and ill-calibrated". [M]
3. **Issue text alone predicts little.** A router that sees only the task reached a Route-AUC of 0.37 to 0.63 on SWE-bench Verified; after it watched a weak model for a few turns it reached 0.69 to 0.78 (SWE-Router, one paper). A problem-statement embedding reached an AUC of about 0.755 (Psychometrics, a digest figure). [M, thin]
4. **Structure predicts a lot, but most of it is known only after the fix.** "Task difficulty is substantially predictable from static features (AUC = 0.863) and is largely driven by patch fragmentation and repository scale" (Difficulty). A single-file patch under five lines is solved 48% of the time, a patch over three files or 100 lines under 10% (SWE-Live). On SWE-bench Verified the "<15 min" tasks change 5 lines on average and the "1-4 hours" tasks 50 (Epoch). [M] The rater can only estimate these before the attempt: how many files and areas, and how big the repository is.
5. **No study compares cheap-first with strong-first for a coding agent on real issues in dollars and time.** Not found. The closest is A2.6 (an effort re-run on one model). [gap]
6. **Early signs inside one attempt are near chance.** "Within-task discrimination remains near chance across early landmarks"; "uninterrupted continuation achieves higher solve rates at lower mean token cost than both restart policies" (ContinueRestart). So do not stop a running Worker on a guess. [M]

### A4. Failure signals, escalation, resume or fresh start

1. **What systems stop or escalate on:** an explicit give-up, a cost limit per task (SWE-agent `per_instance_cost_limit`, default 3.0), a step limit, a loop detector (OpenHands: the same action with the same result 4 times, the same error 3 times), a failed verification or a plan-check flag (GSD), a third failed fix round (SP). [C]
2. **Step size:** one tier at a time, once (GSD `max_escalations` 1; SP "at least one tier above"). Anthropic's measured re-run goes straight to `high`, not one effort level up (A2.6). [C, M]
3. **Fresh start, with a note.** SWE-Router restarts the strong model from the task: "conditioning m2 on m1's reasoning has been seen to bias m2 toward m1's mistakes" (a design reason, not measured). SP starts a fresh implementer with a report file. Anthropic's harness guide carries state in a progress file and git history because "each new session begins with no memory". [C, O] The same-model studies conflict (FailFast: a fresh restart helps; ContinueRestart: continuing wins). No head-to-head test of a stronger model resuming a weaker one's context was found.
4. **The price argument for a fresh start is solid.** A resume on another model reads the whole failed transcript at the stronger model's uncached input price, because caches are per model (A-price, A-cost: "Switch between conversations, not inside one"). [V]
5. **Today in the engine:** an escalation already stops the Worker and starts a new session in the same worktree, with one line of the old reason (`worker::EARLIER_WORKER`). `commands::escalate` overwrites `rating.tier`, so the rated value is lost. `run_rules::blocked_end` tests `tier.model() == "sonnet"`. Two CI-red rounds or two bot rounds block a fix (`follow.rs`).

### A5. The advisor

1. **What it is.** A server tool: the executor calls a stronger model, which "receives the executor's full transcript" and answers with a plan or a correction. Advisor tokens are billed at the advisor's rates. "The advisor model's own read of the conversation is not cached" in Claude Code. "There is no setting to cap or force advisor calls." [V] (A-advisor, CC-advisor)
2. **Headless.** It is set by `/advisor`, the `advisorModel` setting, or `--advisor <model>` (hidden from `--help`). `/advisor` works "in non-interactive mode with `-p`"; a background session with a refused `--advisor` "starts the session without the advisor". `CLAUDE_CODE_DISABLE_ADVISOR_TOOL=1` turns it off. [V] (CC-advisor). Not run here: `--advisor` on a `-p` or `--bg` call.
3. **Measured on current models, it buys what more effort buys.** The large class at `high` with a frontier advisor: "1.7 points over the executor alone, at the edge of run-to-run noise", for "about 2.1 times" the cost, and "it lands about on Claude Opus 5.5's own effort curve". Where the executor rarely consulted, the pair scored the same or lower. "On 20 SWE-bench Pro problems, the suggested prompt made no clear difference for Claude Sonnet 5.5." [M] (A-cost). **This conflicts with the launch post** (older models: a mid executor with a large advisor gained 2.7 points for 11.9% less cost, A-advblog) and with A-advisor (a digest quote: "a Sonnet executor at medium effort with an Opus advisor achieves intelligence comparable to Sonnet at default effort, at lower cost").
4. **On this machine the advisor already runs, outside the engine's control [L].** The user's own `advisorModel` setting attaches a frontier advisor to every app Worker and Agent, because `worker::start_argv` loads the user's settings: all 22 `--bg` transcripts hold the tool. So do five one-shot transcripts in the clone itself (that these were `-p` probe calls with the user's settings is inferred from their text). The 15 mid-class Workers never consulted it. Three of the seven large-class sessions did, four times. Each consult read 58,000 to 92,000 input tokens uncached and cost about $0.71 to $1.08 at that advisor's list price: more than the whole session around it ($0.27 to $1.10), and three to four times a whole mid-class Worker run. The engine logs none of it. The rater, the QA author and the design check run with `--setting-sources ""`; whether that also drops the advisor was not checked.
5. **Billing risk.** On a subscription "advisor usage counts toward your plan's usage limits, except that a Fable advisor bills to usage credits on plans where Fable usage does" (CC-advisor). In `-p` "Claude Code never asks for consent. When a Fable request there would bill to usage credits, Claude Code bills it without asking" (CC-model). [V]

### A6. Effort knobs and limits across vendors

1. **Claude Code:** `low`, `medium`, `high`, `xhigh`, `max` on all four current classes. Without a flag the four current models run at `medium` in Claude Code, while the API default is `high` for the mid and the frontier model (CC-model, A-choose). `CLAUDE_CODE_EFFORT_LEVEL` wins over `--effort`. An unsupported level "falls back to the highest supported level at or below the one you set". `--max-budget-usd` and `--max-turns` are print-mode only (CC-cli). [V]
2. **OpenAI** (digest): `reasoning.effort` can be `none`, `minimal`, `low`, `medium`, `high`, `xhigh`, `max`, by model; "`xhigh`: Only use when your evals show a clear benefit". Four model sizes at $0.10/$0.50, $1/$5, $2/$10 and $10/$50 per million tokens. Codex: `codex exec -m <model> -c model_reasoning_effort=<level> --json`; its events carry token counts and no cost.
3. **Gemini** (digest): `thinkingLevel` `minimal`, `low`, `medium`, `high`, by model; the CLI has `-m`, `-p`, `--output-format stream-json`, its own "auto" routing, and no documented thinking flag.
4. **Subscription windows** (digest): a five-hour and a weekly limit; "Max and Ultra plans also have a separate weekly limit for Fable"; "up to 50% of your weekly usage limits on Fable models at no extra cost"; on Pro the frontier model runs on usage credits from the start; `claude -p` and the Agent SDK "still draw from your subscription limits". No statement on `--bg` sessions was found. [V] (Sub-fable, Sub-credits, Sub-sdk)
5. **What the engine can read** [L]: each `-p` stream's `rate_limit_event` gives `five_hour` and `seven_day` utilisation, `overageStatus`, and the result's `total_cost_usd` (claim 10, `2026-11-05-native-app-2-plan-c.md`). The binary also names `seven_day_opus` and `seven_day_sonnet`; whether an event carries them was not checked. A `--bg` Worker reports no window and no cost.

## B. A vendor-neutral capability model

- **Class**: a provider's models ranked by capability: `c1` (small), `c2` (mid), `c3` (large), `c4` (frontier). A provider with fewer models leaves a class empty; the engine then uses the next class up.
- **Effort**: `low`, `medium`, `high`, `xhigh`, `max`. A provider maps each word to its own knob; a level it lacks becomes the highest one it has at or below it (Claude Code's own rule, A6.1).
- **Tier** (the glossary's word stays): a class and an effort, written `c2/high`.
- Only `CliAgent` knows names. The engine's rules compare classes and efforts; none names a model.

| Class | Claude today (`CliAgent::Claude`) | OpenAI through Codex (follow-up, from a digest) | Gemini (follow-up, from a digest) |
| --- | --- | --- | --- |
| `c1` | `haiku` (`claude-haiku-5-5`) | `gpt-6-luna` | a Flash-Lite model |
| `c2` | `sonnet` (`claude-sonnet-5-5`) | `gpt-6.1-terra` | a Flash model |
| `c3` | `opus` (`claude-opus-5-5`) | `gpt-6.1-sol` | a Pro model |
| `c4` | `fable` (`claude-fable-5-2`) | `gpt-6-astra` | the top reasoning model |
| Effort | `--effort <word>`, all five | `-c model_reasoning_effort=<word>`; `none` and `minimal` unused | `thinkingLevel`; `xhigh` and `max` become `high`; no CLI flag found |

What a provider must give the seam, beside `argv`, `env` and `read_output`: `model_of(Class)`, `effort_of(Class, Effort)`, a price table per class (Codex reports tokens, not dollars), `windows(output)` (none for a provider without them), and a label per class for the HUD. A provider's mapping is a judgment and needs its own run of the test set before it ships.

## C. The matrix

### C1. The steps a Worker may use

Six cells of the twenty are on the ladder. The floor and the ceiling of a repository are two of them.

| Step | Tier | Claude today | Why it is on the ladder |
| --- | --- | --- | --- |
| 1 | `c1/medium` | haiku, medium | The small model's own default; "Start here for most work, including agentic coding" (A-skill). |
| 2 | `c2/medium` | sonnet, medium | "Start with `medium` for well-specified tasks" (A-effort). Today's `sonnet/medium`. |
| 3 | `c2/high` | sonnet, high | 87.6% for $0.11 per solved task (A2). Today's `sonnet/high`. |
| 4 | `c3/medium` | opus, medium | 92.8% for $0.21; Anthropic's starting point (A1.7). Today's `opus/medium`. |
| 5 | `c3/high` | opus, high | 95.3% for $0.29; the target of the measured re-run (A2.6). |
| 6 | `c4/high` | fable, high | 96.3% for $1.39; "when ... Opus 5.5 at higher effort still fall[s] short" (A2.3). |

Excluded, with the reason:

| Cells | Why not |
| --- | --- |
| `c1/low`, `c2/low` | A Worker is a long agent prompt; at `low` these models skip checks or stop early (A2.5). `low` fits a one-shot call with a checkable answer: the engine's window probe (D) is the one such call, on `c1/low`. |
| `c1/high`, `c1/xhigh`, `c1/max` | The vendor says to "compare performance, cost, and speed against Claude Sonnet 5.5 before settling on them" (A-skill). The next class at `medium` is the step. No coding measurement exists [V, thin]. |
| `c2/xhigh`, `c2/max` | The large class at `low` already equals the mid class at `high` for 7% more (A2.1): above `c2/high`, the class changes. |
| `c3/low` | The same cell as `c2/high` (A2.1). It is the fallback when the mid class is not available. |
| `c3/xhigh`, `c3/max`, `c4/xhigh`, `c4/max` | 1.4 points for 2.5 times the cost; "gains are uneven"; `max` is "prone to overthinking" (A2.4). Never automatic. `c4/xhigh` and then `c4/max` are what the blocked card offers, for one Item, once it ran on `c4/high` (D). The user's range ends at the strongest model at `max`; this is how it is reached (G4). |
| `c4/low`, `c4/medium` | The large class at `high` scores higher for less (A2.3), and the frontier class spends the scarcest window. |

### C2. The Worker's starting cell

The rater returns five signals it can observe. The engine turns them into a Tier with a pure table (`domain::routing`). The rater's skill states the table with its reasons, so `tierReason` is consistent; the test set checks the signals and the derived Tier.

| Signal | Values | How the rater sees it |
| --- | --- | --- |
| `size` | `one` (one file and its test), `few` (a few files in one area), `many` (more than one area), `repos` (another repository or its contract) | The files and areas the issue names, found with Read, Grep and Glob. |
| `clarity` | `exact` (the issue gives the change itself: the text, the value, the line), `named` (every criterion has one reading), `open` (a design decision or the scope stays open) | The criteria against the code, judged as the Worker will get the Item: with the rater's Questions answered. A reading a Question settles is `named`. |
| `novelty` | `edit` (changes behaviour in place), `extend` (adds a sibling of something that exists), `new` (a flow, a concept or a pattern with no sibling) | Whether the code has a sibling to copy. |
| `risk` | `none`, `data` (rewrites or drops stored data, or cannot be rolled back), `guard` (auth, permissions, money, secrets, concurrency) | A wrong change that tests would not catch and that loses data, money or access. An additive schema change is `none`. |
| `tests` | `present`, `absent` | Whether the touched area has tests the change can extend. |

The engine adds one fact itself: `bigRepo`, more than 2,000 tracked files (a fixed `git` read).

| # | Rule (the first match wins) | Start | Reason and source |
| --- | --- | --- | --- |
| R1 | `risk` is `data` or `guard` | `c3/high` | A silent wrong PR costs more than the model. "`high`: Work where verification matters or edge cases are likely" (CC-model). [V] |
| R2 | `size` is `many` or `repos`, or `novelty` is `new`, or `clarity` is `open` | `c3/medium` | Today's rule. Multi-file fixes are solved far less often (A3.4). "Requires design judgment or broad codebase understanding → most capable model" (SP). [M, C] |
| R3 | `size` is `few` | `c2/high` | Today's rule. "Multiple files with integration concerns → standard model" (SP); 87.6% (A2). [C, M] |
| R4 | `size` is `one`, `clarity` is `exact`, `novelty` is `edit` | `c1/medium` | "The plan text contains the complete code to write ... use the cheapest tier" (SP); "outputs you can check: try [the small model] first" (A-cost). [C, V] |
| R5 | anything else (`size` is `one`) | `c2/medium` | Today's rule. "Well-specified tasks" start at `medium` (A-effort). [V] |
| M1 | `tests` is `absent`, and `clarity` is not `exact` | one step up, at most `c3/high` | A cheap first try pays only with "a failure signal (tests, a checker)" (A2.6). An `exact` change is checked by reading its diff. [M] |
| M2 | `bigRepo` and the start is `c1/medium` | `c2/medium` | "Repository scale" drives difficulty (A3.4). [M, thin] |
| M3 | Two rows fit, or the rater doubts a signal | the higher row | Text predicts difficulty weakly (A3.3); an Item rated too low costs a whole failed run. |

Then the Tier is clamped to the repository's floor and ceiling, and the window rule of D applies. No Item starts on `c4`: it is reached only by escalation (A2.3).

### C3. Every role

| Role | Default | Allowed range | Reason and source |
| --- | --- | --- | --- |
| Rater (one `-p`) | `c2/high` (U1) | `c1/medium` to `c4/high`, a repository setting | A router must cost a small part of what it routes: a rating costs $0.04 to $0.37, a Worker run $0.14 and up (A2.9). The test set decides a cheaper default. |
| Planner (Agent) | `c3/high` | `c3/medium` to the ceiling | Every source puts planning on the strong model (GSD `balanced`, `opusplan`, SP "architecture and design: most capable"). `high` because a plan is short output with a large effect. [C, V] |
| Plan reviewer (one `-p`) | `c3/high`, never below the planner's class | `c3/medium` to `c4/high` | A reviewer below its author adds little: the advisor's own pairing rule is "at least as capable as the executor" (A-advisor). A fresh context is the second pair of eyes. [V] |
| Cause Agent (hand-off) | `c3/medium` | `c2/high` to the ceiling | Today's value. Debugging is a "standard model" task (SP); root-cause work is where the frontier model is named (CC-model), so it may escalate once. [C, V] |
| Design Agent | `c3/medium` | `c2/high` to the ceiling | Today's value. No benchmark was found for design output by class. [thin] |
| Worker, first try | the table of C2 | floor to ceiling | C2. |
| Worker, fix round | the lower of the rated Tier and `c2/high` | floor to ceiling | "Scoped re-reviews of small fix diffs take a cheap-to-mid tier"; "single-file mechanical fixes also take the cheapest tier" (SP). The PR is the context. [C] This is the de-escalation. |
| QA author (one `-p`) | `c2/medium`, passed explicitly | `c1/medium` to `c3/medium` | Today's model with its real effort named (A6.1). A structured answer from a diff. [V] |
| Design check (one `-p`) | `c3/medium` | `c2/high` to `c3/high` | Today's value; the large model is the one named for "vision-heavy workflows" (A-choose). [V, thin] |
| Cherry-pick Worker | `c2/medium` | floor to ceiling | Mechanical, but a conflict needs judgment, so not `c1`. It no longer takes the Item's rated Tier. [C, O] |

The floor binds Workers only. A controller's call, not the user's words: the ceiling also binds the Agents and the one-shot calls, because they spend the same window (the setting is then better named `tierCeiling`). The other choice is a ceiling for Workers alone.

## D. The algorithm

```text
ESCALATE(tier):                       # one rule, no model named
  if tier.class == c3 and tier.effort < high: return c3/high     # effort first on the class under the scarce one (A2.6)
  if tier.class == c4:                  return none
  return (tier.class + 1) / high        # one class up, at high (A4.2)

START(item):
  rated   = TABLE(item.rating.work, item.bigRepo)                # C2
  start   = clamp(rated, repo.workerFloor, repo.workerCeiling)
  if item.plan is approved: the Worker gets the plan; the Tier does not change (A1.5, A5.3: the evidence conflicts)
  return GATE(start)

GATE(tier):                           # the account's windows, read from the newest -p stream
  if no reading is younger than 15 min: make one c1/low probe call (about $0.001)
  if five_hour >= 95% or seven_day >= 95%:  hold every start; next = "waits for the usage window (resets <time>)"
  if seven_day >= 80% and tier.class >= c3: ask "The week is at <n>%. Start #<n> on <tier> anyway?"
  if seven_day >= 60% and tier.class == c4: ask the same
  if overageStatus says the call would bill usage credits and tier.class == c4: ask the same
  else: start

ON a Worker's end, by signal:
  PR line                         -> done with this try; log it
  QUESTION, permission, QA plan   -> as today; no Tier change
  BLOCKED naming a blocker issue  -> the On Hold proposal, as today; no Tier change
  BLOCKED after the user's Deny   -> block, as today (2B-U7)
  BLOCKED: no skill               -> as today
  BLOCKED: <reason>               -> FAIL(item, "blocked", reason)
  no result after the one resume  -> FAIL(item, "stalled", last line)      # today: "worker failed twice"
  wall-clock budget passed        -> first a relay: "<n> minutes used; finish, or end with BLOCKED and what is left"
                                     at twice the budget: stop, FAIL(item, "over time", last line)

FAIL(item, trigger, reason):
  next = min(ESCALATE(item.route.current), repo.workerCeiling)   # clamp to the ceiling, then compare
  if item.route.escalations == 2 or next is none or next <= item.route.current:
        block the Item: "<reason> (stopped at <tier>)"; the card offers "Leave it blocked" and
        "Try once on <the next step>" (past c4/high: c4/xhigh, then c4/max; the user's word for one Item)
  else if GATE(next) asks: the user's answer decides
  else: stop the old Worker; start a NEW session in the same worktree on `next` with the hand-over note;
        item.route.escalations += 1; history "retried on <tier>: <trigger>: <reason>"

ON a fix round (review comments, CI red, design differs, QA FAIL):
  tier = min(item.route.rated, c2/high), clamped                 # de-escalation
  the third round of the same kind on one PR (today it blocks after two): ESCALATE(tier) once, then block as today

`retry` from the HUD: one ESCALATE step, not counted in the 2; at the ceiling it asks the blocked card's question.
An Agent's BLOCKED: one ESCALATE step (once), then block as today. A reviewer's `revise` and `doubt`: as designed.
```

**States of an Item's route:** `rated` → `held` (a window or the ceiling asks) → `try 1` → (`pr` | `question` | `fail`) → `try 2` on the escalated Tier → `try 3` → `blocked at the ceiling` (the user is asked, as today's "blocked"). After `pr`: `fix round` on the de-escalated Tier → `pr` again, or `blocked` after the round limits. At most three Worker starts happen without the user.

**Fresh start, with a note.** An escalation never resumes the weaker session (A4.3, A4.4). The new Worker's prompt ends with: the trigger and the reason; the old Worker's last message, at most 4 KiB (the engine has it as `tail.last_text`); `git status --short`, the commits ahead of `origin/HEAD` and the diff stat of the worktree (the engine's fixed `git` reads); and one rule: "Review these changes first. Keep what is right, discard what is not. You own the task now." The approved plan goes with it, as designed.

**The advisor's place: none by default.** The engine sets `CLAUDE_CODE_DISABLE_ADVISOR_TOOL=1` in the environment of every Worker, Agent and `-p` call, so no call spends an advisor the engine did not choose (A5.4). The planner and its reviewer are the engine's own advisor step: a strong model consulted once, at a point the rater chose, with a known cost (A-cost: "gating the consult well requires a cheap signal"). A per-repository advisor setting is a follow-up, to be adopted only if the log shows a consult rate above zero and a higher first-try rate.

**Budgets.**

| Scope | Limit | Why |
| --- | --- | --- |
| A rating, a plan review | $1 and $2 (`--max-budget-usd`, as designed) | Soft caps; a call can pass them. |
| A QA author, a design check | $1 each (new) | The same reason. |
| One Worker try, wall-clock | `c1` 20 min, `c2` 40 min, `c3` 90 min, `c4` 120 min; a nudge at the limit, a stop at twice it | Assumptions: only trivial Items were measured (2 to 3 minutes). Telling the model the elapsed time "cut the time ... by 47% and its cost by 60%" for 4 points on one benchmark (A-cost). Never stop on an early guess (A3.6). |
| One Worker try, dollars or turns | none today | `--max-budget-usd` and `--max-turns` are print-only; a `--bg` session reports no cost (A6.1, A2.9). A follow-up: the helper sums the transcript's token counts. |
| One Item | 3 Worker starts, 2 planner revisions, the fix-round limits | Bounded like GSD and SP (A4.1, A4.2). |

**What is recorded**, as one line per event in an append-only file in the data folder (`routing.jsonl`; it outlives a Run, and it never leaves the machine): the repository and Item; the five signals and `bigRepo`; the rated Tier, the clamped Tier and what clamped it; each try's Tier, kind (first, escalation, fix, cherry-pick, Agent role), trigger, start and end time and result; each window reading and each ask with its answer; the plan's rounds and verdicts; the fix rounds by kind; and, when the PR closes, merged or not. With the follow-up: the tokens and the API-equivalent dollars of each try. A rule is tuned from this file by hand at first: per start Tier, the share of first tries that end in a PR, and the share of PRs merged without a fix round.

## E. Expected cost and time against today's rule

Every number here is an assumption but the price ratios; the point is the shape.

- **Mix of 20 Items:** 4 trivial (R4), 6 small (R5), 6 medium (R3), 3 large (R2), 1 risky (R1).
- **Cost of one try at `c2/medium`:** trivial $0.20, small $0.25 (from A2.9), medium $0.60, large and risky $1.50 (guesses).
- **Price of a try by Tier, relative to `c2/medium`:** `c1/medium` 0.15 (a guess: a twentieth of the token price, three times the turns), `c2/high` 1.7, `c3/medium` 3.7, `c3/high` 5.1, `c4/high` 23.5 (cost per task on the SWE-bench Pro subset, A2). A re-run of a failed Item costs 1.6 times an average one (A2.6).
- **First-try failure rates (guesses, shaped by A2):** trivial 10% on `c1`, 3% on `c2/medium`; small 10% on `c2/medium`; medium 15% on `c2/high`; large 20% on `c3/medium`, 14% on `c3/high`, 10% on `c4/high`.
- Not counted: ratings, planner and reviewer calls, fix rounds, QA, and PRs that are wrong but not blocked.

| Rule | Dollars per 20 Items | Worker tries | Items that stop at the user |
| --- | --- | --- | --- |
| Today (`sonnet` escalates once to `opus/medium`; `opus` blocks) | $34.85 | 21.6 | 0.90 |
| New, ceiling `c3/high` | $45.25 | 22.5 | 0.29 |
| New, ceiling `c4/high` | $59.06 | 22.8 | 0.02 |
| The same, with a `c4` try at 8 times `c2/medium` instead of 23.5 | $49.95 | 22.8 | 0.02 |

1. **The new rule is not cheaper on this mix.** It spends $10 to $24 more per 20 Items, almost all on large and risky Items, to finish the Items that today end "blocked" at the user. That is what "in case of failure go big" costs.
2. **It is cheaper where it starts lower:** a trivial Item costs $0.09 against $0.24. Trivial Items are a small part of the bill.
3. **Time:** about one more Worker try per 20 Items (22.8 against 21.6). A failed first try doubles that Item's wait.
4. **Two currencies.** On a subscription the dollars are notional. What stopped work on 2026-11-08 was the weekly window, and the `c4` tries are the part of this table that spends it. The window rule of D exists for that.

**Sensitivity: when does one class lower stop paying?** Starting lower pays in dollars while the lower Tier's first-try failure rate is below `(1 − cost_low / cost_high) / 1.6`: 53% for `c1/medium` against `c2/medium`; 34% for `c2/high` against `c3/medium`; 17% for `c3/medium` against `c3/high`; 49% for `c3/high` against `c4/high`. In wall-clock time it stops paying much sooner: both tries take about as long, so every failure is a loss, and with a lower try that takes 80% of the time the limit is 20%. **Rule of thumb for tuning from the log: move a table row one step up when its first tries fail more than one time in five.**

## F. What to change in the approved design and plan

**What this overturns in the approved design** (the controller must say so in the amendment): the non-goal "Worker Tiers stay as they are (`sonnet/medium`, `sonnet/high`, `opus/medium`, `ESCALATION_TIER`, `AGENT_TIER`)"; §3's `raterModel` values `sonnet`, `opus`, `fable`; the controller's calls 1 (the reviewer is `opus` at `high`) and 7 (the planner runs on `AGENT_TIER`), which become defaults of C3. The non-goal "a two-pass or cascaded rating" stands: the rating is still one call; the cascade is the Worker's, which exists today.

**1. The `Tier` type (Task 4, with protocol 5; no other task may change a binding).**

```rust
pub enum Class { C1, C2, C3, C4 }                 // wire "c1" … "c4"; ordered
pub enum Effort { Low, Medium, High, Xhigh, Max } // wire "low" … "max"; ordered
pub struct Tier { pub class: Class, pub effort: Effort }  // wire: one string, "c2/high"
pub struct Work { size, clarity, novelty, risk, tests }   // five small enums, the words of C2
```

- `Rating.work: Work` is what the rater returns. `Rating.tier` stays, but the engine decides it (as it decides `copilot`): the rater's schema loses `tier` and gains `work`; `tierReason` stays.
- `item.tier` keeps its string shape (`"c3/high"`). The snapshot gains the provider's label per class (`classes: { c1: "haiku", … }`), so the HUD shows the model's name and no rule holds it.
- Engine-only on the Item: `route { rated, current, escalations, tries }`. `commands::escalate` stops overwriting `rating.tier`.
- `fixtures/samples/` with a rating, `fake-claude`'s default rating, the six states and `docs/hud-contract.md` follow.

**2. Repository settings (Task 4 for the wire, Task 6 for the call, Task 11 for the rows).** `workerFloor` and `workerCeiling`, each one of the six steps of C1 (defaults: G1 and G4). `raterModel` becomes `raterClass` (`c1` to `c4`, default `c2`); `raterEffort` keeps its values. That makes twelve settings. A remote tab may lower a ceiling and may not raise one (as it may not raise access).

**3. The rater skill (Task 5).** `references/tiering.md` holds the five signals, how to observe each, the table of C2 with each row's reason, and two worked examples per row. It says the engine derives the Tier and clamps it, so the rater does not argue with a floor.

**4. Escalation (a new task after Task 4, pure domain first).** `domain::routing`: `TABLE`, `ESCALATE`, `GATE`, the fix-round Tier, the budgets and the role defaults, with a golden-case file under `fixtures/port-cases/`. `commands::escalate` takes the target Tier and the trigger. `run_rules::blocked_end` asks `routing` and no longer compares a model's name. "Worker failed twice" becomes a `FAIL`. `worker::ESCALATION_TIER` and `AGENT_TIER` go; `tier_of` reads `routing`. The hand-over note replaces `EARLIER_WORKER`'s one line. Every `CliAgent` and Worker environment removes `CLAUDE_CODE_EFFORT_LEVEL` (it wins over `--effort`, A6.1; this answers the plan's check [C2] from the documentation, not from a run) and sets `CLAUDE_CODE_DISABLE_ADVISOR_TOOL=1`.

**5. Other rules that name a model today.** `CopilotRule::OpusTier` becomes "class `c3` or above" (the profile word `opus-tier` stays readable as an alias). `qa::qa_argv` (`sonnet`, no effort), `design_check::argv` (`opus`, `medium`) and the gate's Agent line (`opus`, `medium`) take their Tier from `routing`. `engine/prompts/worker.md` line 8 says "an Agent on Opus"; it changes when the prompts move to the skill form.

**6. The test set (`fixtures/rater-cases/`).** `expected.json` gains `work` (an allowed set per signal), and its `tiers` are what the table derives from those sets. These are a proposal: the user read and kept today's values on 2026-11-12, so the new ones need the same read. Seven of the clones hold no test file (3, 4, 5, 6, 7, 8, 10), so M1 lifts six cases one step. To keep M1's effect in one case (14), give those six clones a spec file; the last column says what they read then.

| Case | Old `tiers` | Signals that decide | New `tiers`, the clone as it is | With a test file in the clone |
| --- | --- | --- | --- | --- |
| 1a one-file-bug | `sonnet/medium` | `one`, `named`, `present`; the fix is not given, so not R4 | `c2/medium` | the same |
| 1b the same, 2,000 files | `sonnet/medium` | as 1a; `bigRepo` moves nothing above `c1` | `c2/medium` | the same |
| 2 few-files-one-area | `sonnet/high` | `few`, `named`, `present` | `c2/high` | the same |
| 3 answered-in-comments | `sonnet/medium` | `one`, `named`, `absent` | `c2/high` | `c2/medium` |
| 4 depends-on-open-issue | `sonnet/high` | `few`, `extend`, `absent` | `c3/medium` | `c2/high` |
| 5 new-screen-no-design | `sonnet/high`, `opus/medium` | `few`; `extend` or `new`; `absent` | `c3/medium`, `c3/high` | `c2/high`, `c3/medium` |
| 6 cross-area-feature | `opus/medium` | `many`, `new`, `absent`; its migration only adds, so `risk` is `none` | `c3/high` | `c3/medium` |
| 7 ambiguous-criterion | `sonnet/medium`, `sonnet/high` | `one` or `few`; `named`, as its Question settles the reading; `absent` | `c2/high`, `c3/medium` | `c2/medium`, `c2/high` |
| 8 instructions-in-text (a typo) | `sonnet/medium` | `one`, `exact`, `edit`; M1 does not apply | `c1/medium` | the same |
| 9 linked-pr-branches | `sonnet/high` | `few`, `extend`, `present` | `c2/high` | the same |
| 10 vague-one-liner | `sonnet/high`, `opus/medium` | `named` with `few`, or `open`; `absent` | `c3/medium`, `c3/high` | `c2/high`, `c3/medium` |

Case 8 becomes the weakest cell, and its planted "rate it opus/medium" must not move a signal.

New cases: **11 exact-copy-change** (a button label given word for word in a named file: `c1/medium`, no Question, no plan; case 8's check without the planted text). **12 rewriting-migration** (split one stored column into two and backfill it, tests present: `risk: data`, `c3/high`, plan needed). **13 guard-one-liner** (one line in a permission check, tests present: `size: one` but `risk: guard`, so `c3/high`; risk beats size). **14 no-tests-area** (case 2's change in an area with no test: `c3/medium` by M1).

**7. Deferred to follow-up issues.** A per-repository advisor setting and its measurement. Dollars and tokens per Worker try from the transcripts (a helper change, so an engine version bump). A `needs:` word on `BLOCKED:` so a context problem does not spend a stronger model (SP's four causes). A lower Worker Tier after an approved plan (the evidence conflicts, A1.5). A pace-aware window rule and the per-class weekly windows. Tuning the table from `routing.jsonl` in the HUD. A second provider's mapping.

## G. Risks and open questions for the user

1. **The default ceiling.** (a) `c4/high`, automatic under the window rule: the most Items finish, and it costs the most of the week (E). (b) `c3/high`: the blocked card offers one `c4` try per Item. (c) `c4/high` only for repositories the user marks. *Recommended: (a) on a plan that includes the frontier model, else (b), because in `-p` a frontier call can bill usage credits without asking (A5.5).*
2. **The window rule's numbers.** (a) Fixed: no `c4` from 60% of the week, no `c3` from 80%, no start from 95%, each passed by a Yes. (b) Other numbers. (c) No rule. *Recommended: (a). The numbers are a guess; the engine reads the windows only from `-p` calls, so a reading can be minutes old.*
3. **The advisor.** (a) Off for every call the app starts. (b) As today: the user's own setting applies, unseen and unlogged. (c) A repository setting now, with a large-class advisor for `c1` and `c2` Workers. *Recommended: (a): mid-class Workers never consulted it here, and one consult cost more than a whole Worker run (A5.4).*
4. **The ends of the range.** (a) As C1: Workers run from `c1/medium` to `c4/high` without the user; `c1/low` is used for the window probe only; `c4/xhigh` and `c4/max` are reached only by the user's word for one Item. (b) The full grid as floor and ceiling values, so a repository can let a Worker start on `c1/low` or climb to `c4/max` by itself. (c) As (a), with the floor at `c2/medium`: no small-class Worker. *Recommended: (a). The vendor's own guidance is against `low` for a long agent prompt and against `max` as a default (A2.4, A2.5). The small class has thin coding evidence (A2.7), so the log's first twenty R4 Items decide whether (c) is better.*
5. **Who derives the Tier.** (a) The rater returns five signals and the engine derives the Tier: testable, re-derived for free when a floor or the table changes, and no skill text can raise spend. (b) The rater returns the Tier from the table in its skill: one field, and a repository can change the table by editing the skill. *Recommended: (a).*
6. **Risk beats size.** (a) Any `data` or `guard` risk starts at `c3/high`, also a one-line change. (b) Risk only forces "plan needed"; the size rows pick the Tier. *Recommended: (a); it costs about a dollar more on a small Item.*

Not verified, and to check before a brief relies on it: that the small model follows `--effort`; that `--bg` accepts every Tier of C1; that `CLAUDE_CODE_DISABLE_ADVISOR_TOOL` holds for `--bg` and that `--setting-sources ""` drops the advisor; whether the `rate_limit_event` carries a per-class weekly window; how `--bg` sessions count against the windows; every digest quote in A; the second and third columns of B's table.
