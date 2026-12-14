# The Review desk — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The PRs that request the user's review enter Jarvis as one growing Reviews batch. Each
PR gets an AI quick read after the user's Start, low-risk PRs that facts allow are approved in one
confirmed batch, the others get a Review card one at a time, a deep review runs on demand, and a
Dependabot PR can be taken over.

**Architecture:** A sixth batch `Source` (`reviews`) reads one GraphQL search. Each hit travels
the path that makes every Item today: `ScopeItem.review` → `BoardItem.review` → `classified` →
`Row.review` → `board::item_of`. It becomes an Item keyed as today (`<owner>-<repo>-<n>`, the
PR's number) with an exported `Item.requestedReview` block and `Class::InReview`, so the
existing PR reads follow its head and checks. The three issue seams (`Item::issue_key()`, the
work layer's `key_of` and `Row.key`) answer none for a review item, so no issue path reads its
number as an issue. Pure rules in new domain modules decide
(`review_items`, `review_start`, `review_connect`, `quick_read`, `change_facts`, `fast_lane`,
`review_write`, `review_card`, `lane_approval`, `deep_review`, `take_over`, `review_round`);
`engine/src/work/` performs (the search, the change facts read, the quick read, the review
write, the deep review run). The HUD draws the Reviews chip as the desk, and the Review card is
a new Question kind answered by a new `reviewAnswer` inbox doc, as the Plan card is answered by
`planAnswer`.

**Tech Stack:** Rust (engine `domain/`, `work/`, `github/`, `store/`, `protocol/`; `testkit`
fake GitHub and fake claude), React 19 + vitest + Playwright (`ui/`), WebdriverIO e2e
(`e2e-app/`), the claude-artifacts canvas (boards).

**Spec:** `docs/design/2026-12-07-review-desk-design.md` (all of it; §9 fixes the task order,
with the three order changes named under "Changes from the design": the bot merge guard first,
the fast lane before the deep review, and the flow kind right after the source). Context:
`docs/design/2026-12-04-core-direction-design.md` §2, §3, §5 P2 and P4. Boards source: the
proposals canvas <https://claude.ai/artifact/Fu6A2Dmtm7XTtyXxdgwU46>, board "2+ · The Review
desk, with grafts". Target canvas: "Jarvis user flow"
(<https://claude.ai/artifact/HtbWVw2mDJQ2YcLZ8csKpV>).

## Global Constraints

- **Store schema 13, once** (Task 3a), unless core direction P2 lands first: then this plan takes
  the next free number and Task 3a rebases on P2's migration. The new step is the last typed
  migrate step and stamps `SCHEMA` (pattern: commit `6280200`). An engine of schema 12 refuses a
  store of schema 13 with exit 4, as today.
- **`PROTOCOL_VERSION` 50, or the next free number at the rebase, once** (Task 3a bumps it in
  `engine/src/protocol/mod.rs` and `ui/src/protocol/version.ts`, adds row 50 to
  `BINDINGS_BY_PROTOCOL` and its line in the doc comment above it, `protocol/mod.rs:3212-3223`).
  Task 3a declares the full shapes of every exported type of `Item.requestedReview`
  (`RequestedReview`, `QuickRead`, `ChangeFacts`, `SentVerdict`, `DeepReview`, `TakeOver`), so
  later tasks fill behaviour, not fields. A field added after Task 3a is
  `#[serde(default, skip_serializing_if)]` and `#[ts(optional)]`, so no old fixture breaks.
- **Every engine task that regenerates bindings runs `npm --prefix ui run check`** and adds the
  smallest UI arm that keeps tsc green (as Task 3a does, "tsc only"), for example a `review`
  Question kind in `ui/src/model/questionCard.ts:403-426`, whose fall-through reads `options`,
  `question` and `draft`, and a new field in the row literals of `ui/src/transport/fixture.ts`.
  The HUD task that draws the thing comes later. A later task on this
  unreleased branch that still changes an exported type updates row 50's hash in place, with a
  doc-comment line naming the task, as row 49 of the bounded-resources plan did (Ruling R18).
  Each such task names `--lib export_bindings` and `--lib protocol` in its Step 4. The merged
  branch adds one row. A task that is not listed as a frame task and finds it must change a
  frame stops and asks.
- **Values this plan fixes (design §9, "left to the builder"):**
  - `QUICK_READ_DIFF_CAP` = 120 000 bytes of unified diff. A bigger diff still gets a model read
    (goal 3, design §5.2: "the diff up to a fixed size cap"): the call gets the description, the
    files, the diff stat, the checks and the diff cut at the cap. The read has `over_cap: true`,
    its summary says "over the size cap", and the row is never in the lane.
  - `LANE_SIZE_CAP` = 300 changed lines (additions plus deletions) for a docs-only or tests-only
    PR. A bump's size rule is open for the maintainer (see the end).
  - `QUICK_READ_TIMEOUT` = 5 min; `QUICK_READ_BUDGET` = `UsdCap` 50 cents; model = the Quick read
    step's model, default the rater's cell (`c2/medium`), within the Floor and the Ceiling.
  - `TRUSTED_BOTS` = `["dependabot"]` (author `__typename == "Bot"`, login with or without
    `[bot]`). A PR is a **trusted bot's PR** only when its author is in the list **and every
    commit of the PR is the bot's**. A commit is the bot's only when GitHub signed it for the
    bot (`signature { isValid wasSignedByGitHub }`), not when its author name or email says so:
    a git author is a field that any person with push access can set (Task 2 Step 3 records
    the shape). One commit that is not the bot's, or a commit list that was not read whole,
    makes it a person's PR for the read by rule, the lane, the merge rule and take over.
  - **The bump kind** comes from the bot's signed commit message (`update-type:
    version-update:semver-major` and its siblings, Task 2 Step 3), never from the PR title, which
    a person with triage access can edit. The same lines read a grouped bump. "Not a security
    fix" needs positive evidence that Task 2 Step 3 names; with none, Task 13 waits for the
    maintainer (see the end).
  - `LOCK_AND_MANIFEST_FILES`: `Cargo.toml`, `Cargo.lock`, `package.json`, `package-lock.json`,
    `npm-shrinkwrap.json`, `yarn.lock`, `pnpm-lock.yaml`, `Gemfile`, `Gemfile.lock`, `go.mod`,
    `go.sum`, `pyproject.toml`, `poetry.lock`, `Pipfile`, `Pipfile.lock`, `requirements*.txt`,
    `composer.json`, `composer.lock`, `pom.xml`, `build.gradle`, `build.gradle.kts`, matched by
    file name in any folder. Some of these files hold code that runs (scripts, build logic):
    the "every commit is the bot's" rule above is what makes them safe to read by rule. A
    `.github/workflows/*` file is not in the list (call: a workflow bump runs with the
    repository's secrets, so it gets a model read and a card).
  - The Reviews source polls inside the existing poll of a growing batch (`MIN_POLL`, one
    minute floor); no new interval.
- **Fail closed.** A fact that was not read is never a fact that admits: a file list shorter than
  the PR's `changedFiles`, a commit list not read whole, a bump whose kind cannot be read, a
  security state that was not read, a fork state that was not read, or change facts of an older
  head each keep the row out of the read by rule and out of the lane, and a fork state that was
  not read runs no code.
- **One Reviews batch at a time.** A `newBatch` doc with the reviews source while an open
  Reviews batch exists is refused. The batch is fixed at `newItems: ask`: a `newBatch` or
  `batchSettings` doc that sets `start` on it is refused. **How a refusal is made:** each
  refusal is a `pub(crate) fn <x>_refusal(state, inbox, doc) -> Option<String>` in its domain
  module, plus one `.or_else` line in the actor's chain (`stdio/actor.rs:2046-2083`), answered
  `invalid`. `exists` is the store's code for an id used twice and is not used here. A doc the
  rules cannot take after the actor took it is taken with a note, as today
  (`rules.rs:2706-2710`). Each task with a refusal names `stdio/actor.rs` and
  `-E 'binary(run_actor)'`.
- **No token before Start** (anti-goal 6): no rating, no Setup read, no setup call, no clone, no
  quick read and no stored read by rule for a review item until Start on its batch's start card
  lists it at its head. An engine restart with reads in flight sends nothing for an item that
  was never started. The search and the change facts read are GitHub reads and cost no tokens.
- **Nothing is approved before Start** (anti-goal 3). The lane, the Review card, APPROVE n and
  Automatic all need `review_start::opened` (Start listed the item at its head) and a quick read
  at the head with no `error`.
- **No write that others see before the user could read it** (anti-goal 4): every review write
  goes through `GithubClient::mutate` (`write_outcome`), is a "would …" line under
  `--write-guard`, and follows the Send review step's Automatic or Ask me (default Ask me). A
  review the write guard held is **never** sent by itself when the guard lifts: its card (or the
  lane's confirm card) is asked again. A deep review's draft always waits for the user's press.
  The pause holds every review write (`rules/pause.rs` names `Work::SubmitReview`).
- **One path for every review send** (Tasks 10, 11, 15): answer (or Automatic) → the engine-only
  field `RequestedReview.pending_send { head, event, body, threads, phase: Confirmed | Sending }`
  → `Work::ReadPr` → at that read's outcome, one domain rule checks the head (and, for the
  lane, the lane again) → `Work::SubmitReview { item, key: PrKey, pr: PrNodeId, commit, event,
  body, threads }`, the node id from that read's `PrFacts.id`, as every PR write today
  (`rules.rs:867-874`). Every outcome clears `pending_send`: sent, guarded, head moved, error.
- **A review is sent at most once** (`addPullRequestReview` is not safe to repeat, a merge is):
  the mutation is tried once, never through `patiently`'s retry. A lost answer
  (`ReadError::Wait` after the request left) sends nothing more: the next PR read's `my_review`
  decides. A rate-limit wait before the request left is a wait, and the head is read again
  after it. After a restart in `Sending`, one complete PR read decides: a review of the user at
  that commit becomes the verdict; no review asks the card (or the lane row) again with the
  user's text kept. A failed Automatic approval is not sent again by itself on that head.
- **Jarvis never pushes to a teammate's PR** (anti-goal 1). Only a taken-over Dependabot PR gets
  a Worker or a push. Every path that starts a Worker or a merge on a PR reads one seam,
  `review_items::other_prs(item, flow) -> OtherPrs`: for a review item that is not taken over
  it is `MergeOnly`, whatever the flow says. The callers: `follow::step`, the `message` doc
  (`answers.rs:2858-2895`, `no_new_worker`), `retry` and the escalation (`commands.rs:459`,
  `may_fix`), and `pr_actions` (`mergePr`). The cap is keyed by the PR: while a review item
  holds a PR, every other Item that follows it gets `MergeOnly` and asks MERGE?.
- **The follow of a review item is an allow list, not a deny list.** A review item that is not
  taken over gets `merge_step` only (after the user's approval of the head). A taken-over item
  gets the checks fix, the conflict fix and `merge_step` only. No review item ever gets
  `Work::StartCi` (`rules::ci_waits`, `rules.rs:5214-5240`: a close of a Dependabot PR may make
  the bot drop it), `resolve_step`, `rerequest_step`, `pr_text_step` (`Work::EditPr`) or a
  thread reply.
- **Every approval and review carries the `commitOID` of the head Jarvis read, and an approval
  is sent only while the head is still that commit** (anti-goal 3): the send rule reads the
  head at the `ReadPr` outcome, and `writes::submit_review` reads `headRefOid` again right
  before the one try; an Approve on a moved head is refused ("head moved after the read: not
  approved"). The answer asks for `pullRequestReview { state commit { oid } }`; an approval
  that GitHub put on another commit is told and merges nothing. A merge needs the user's own
  approval of the current head: `RequestedReview.approved_head == PrFacts.head_oid`, and
  `approved_head` holds only while the newest read shows the user's `APPROVED` review at that
  commit (a dismissed one clears it). Every head stored in `RequestedReview` is the full oid
  (`PrFacts.head` is 12 characters; `head_oid` is full).
- **Words.** HUD text in Simplified Technical English. New words: **Reviews batch**, **review
  item**, **quick read**, **read by rule**, **change facts**, **fast lane**, **Review card**,
  **deep review**, **take over**, **review round**. The design's "Verdict step" is the **Send
  review** step in code and in the HUD (`Verdict` is a glossary term already, `flow::verdicts`).
  Cell words: `TODO · READING`, `REVIEW?`, `WORKING · DEEP REVIEW`. Never "APPROVED" as a cell
  word (it collides with `APPROVED · READY TO MERGE`).
- **One enum for the three review events:** `ReviewEvent { Approve, RequestChanges, Comment }`
  in `engine/src/domain/review_write.rs`. The quick read's proposal, the sent verdict and the
  card's answers use it; the card's answer adds only `TakeOver` (`ReviewAnswer`).
- **State in fields, not strings.** What the HUD draws (reading, waits for whom, the lane, a
  stale draft) is an `ItemView.review` field (`ReviewItemView`), as `ratingInFlight` is; never a
  `next` string the HUD compares.
- **No organisation names** in code, fixtures, tests or docs: repositories `acme/api`,
  `acme/web-app`, `acme/engine-core`, people "a teammate" (`teammate-a`), bots `dependabot`. A
  fixture recorded from a real queue is made anonymous before it is committed.
- **Design parity (CLAUDE.md).** HUD steps wait for Task 1's boards, approved by the maintainer.
  Each HUD task adds desktop 1440×900 and phone 390×844 shots to `ui/e2e/parity.spec.ts` and
  compares them with its board.
- **Who may set a write to Automatic.** In the Review request flow, Send review (V2), Publish
  (11) and Merge (13) go to Automatic only at the desktop and only in a repository's own layer:
  never from My defaults, never from a flow file (the file's value is left out and named), and
  never from a paired device, whatever "Paired devices can change commands and instructions"
  says. Follow (12) defaults to Ask me in this flow, so a fix round's push on a taken-over PR
  asks before it goes.
- **TDD; scoped retesting** (CLAUDE.md). Red test first; a report says when a test went green
  without a red run. Each task runs `cargo fmt --check`, `cargo clippy --workspace --all-targets
  --all-features --locked -- -D warnings` and only the tests it names. No `--workspace` run, no
  root `npm test` per task. Reviewers use `CARGO_TARGET_DIR=target/review` (on disk, never under
  `/tmp`). Run `node shell/scripts/stage-engine.mjs` before any cargo gate and `cargo build -p
  testkit --bins` before an integration test. New tests that do not compile stop their whole
  test binary: a Step 2 expects FAIL for the binary, and today's tests are checked in Step 4.
- **Implementers** never push, never run a real `claude` or GitHub, never touch
  `~/.claude.json`. Facts about GitHub are checked by the controller and the maintainer (Task 2)
  and put in briefs.
- **Briefs name the skills:** `jarvis-app` first; `rust-best-practices` (engine, testkit);
  `domain-driven-design` and `implementing-domain-driven-design` (`engine/src/domain/`,
  `engine/src/protocol/`, `ui/src/model/`); `vercel-react-best-practices`, `tailwind-css`,
  `vite`, `vitest` (`ui/`); `vercel-composition-patterns` (`ui/src/components/`);
  `design-system-patterns` (`ui/src/index.css`, primitives' recipes); `playwright-cli`
  (`ui/e2e`).
- **SKILL rows.** A task that adds a Question kind, an inbox doc kind, a command type or a
  glossary word updates `.claude/skills/jarvis-app/SKILL.md` (the Question and Inbox doc rows,
  the glossary) in the same commit, and `docs/hud-contract.md`'s tables.
- **File size.** `rules.rs`, `answers.rs` and `start_card.rs` are 15 000, 4 300 and 2 500 lines:
  new logic goes in new files (`domain/<x>.rs` plus `rules/<x>.rs`, `rules/tests/<x>.rs`), and
  the big files get only the call that routes to them.

## Review Focus

1. **A review item after the user's own review.** GitHub drops the request, so the PR leaves the
   search. The item stays, its Questions stay, and it is not "left the scope". Test: Task 4
   `a_reviewed_pr_that_left_the_search_stays`.
2. **A PR read through the issue path.** `repository.issue(number:)` on a PR number answers
   `NOT_FOUND` (checked 2026-12-07 on a public repository). The issue path has three seams, and
   each answers none for a review item (Task 3a): `Item::issue_key()` (the rules), `key_of`
   (`work/start.rs:581`, the work layer's keys from a `ScopeItem`) and `Row.key` (`item_of`
   takes its review branch before the `row.key` check, `board.rs:1330`). The probe keys a
   review hit with its own `ProbeKey::Review`. So no issue read reaches a review item: the start
   step (`work/start.rs:184`, `:259`, `:599`), the poll (`work/poll.rs:1696`, `issues_after`,
   `scope_items`, `hashes` at `:2568`, `held_of` at `:2629`) and the loose reader
   (`batch_view::loose_refs`). No `NOT_FOUND` reaches `GoneAs::LeftScope`. Tests: Task 3a
   `a_review_item_has_no_issue_key`, `key_of_a_review_hit_is_none`, Task 4
   `the_poll_reads_no_review_item_as_an_issue`, `no_rating_facts_read_for_a_review_item` and
   `the_start_step_reads_no_review_item_as_an_issue`.
3. **A merge needs your approval of the head.** No MERGE? card, no fix round and no CI start
   until the user's own approval of the current head is sent (`approved_head ==
   facts.head_oid`). A comment, a change request, another reviewer's approval or an approval of
   an older head opens nothing. No message, retry, escalation or Merge now starts a Worker or a
   merge on a review item that is not taken over. Tests: Task 5
   `a_review_item_with_no_verdict_of_yours_gets_no_follow_step`,
   `a_dependabot_pr_you_commented_on_never_merges`,
   `a_new_head_after_your_approval_merges_nothing`, `a_message_to_a_review_item_starts_no_worker`,
   `a_retry_on_a_review_item_starts_no_worker`, `merge_now_on_a_review_item_needs_your_approval`,
   Task 10 `a_dismissed_approval_of_yours_merges_nothing`.
4. **The head moves between the read and the send.** On CONFIRM, on an open Review card and on
   Automatic: that row is not approved; it drops out with its line and goes back to TODO for the
   next start card. A card with a deep review's draft stays open, marked stale. Tests: Task 15
   `a_row_whose_head_moved_is_not_approved`, Task 11 `a_moved_head_closes_the_open_card` and
   `a_moved_head_keeps_the_card_of_an_item_with_a_draft`, Task 10
   `an_approve_on_a_moved_head_is_refused`.
5. **An issue write on a PR number.** Claim, issue close and card moves treat `n` as an issue.
   No review item gets a claim, an assignee, a card move or an issue close, and a taken-over
   item claims nothing. Tests: Task 5 `a_review_item_never_claims_or_closes_an_issue`, Task 18a
   `a_taken_over_item_claims_nothing`.
6. **No token before Start.** No rating, Setup read, clone or quick read before Start lists the
   item; also across an engine restart with reads in flight. Nothing is approved before Start.
   Tests: Task 6a `no_setup_read_and_no_clone_before_start`,
   `a_restart_sends_no_read_for_an_unstarted_item`, Task 13
   `a_row_with_no_read_at_its_head_is_not_in_the_lane`, Task 15
   `on_automatic_nothing_is_approved_before_start`.
7. **The model can only take a row out of the lane.** A low-risk read never puts a source change
   or a held row in, and a failed read takes a row out. Tests: Task 13
   `a_low_read_cannot_put_a_source_change_in`, `a_failed_read_takes_a_row_out`.
8. **A trusted bot's PR is the bot's commits alone.** A Dependabot PR with a commit that GitHub
   did not sign for the bot is not read by rule, not in the lane and asks MERGE?. Tests: Task 8
   `a_dependabot_pr_with_a_persons_commit_is_not_read_by_rule`,
   `a_commit_with_a_forged_bot_author_is_not_the_bots`, Task 5
   `a_dependabot_pr_with_a_persons_commit_asks_merge`.
9. **A review is sent once.** A lost answer, a restart or a second answer sends no second
   review. Tests: Task 10 `a_review_whose_answer_was_lost_is_not_sent_again`,
   `a_send_lost_at_a_restart_asks_the_card_again_with_its_text`,
   `a_second_answer_to_a_review_card_sends_nothing`.
10. **A fork head runs no code.** Tests: Task 17a `a_head_whose_fork_state_is_not_read_runs_no_code`,
    Task 17b `a_fork_head_runs_no_install_and_no_checks`.

## Starting facts (recorded 2026-12-07 on `9224489`)

- **F1 · versions.** `SCHEMA` 12 (`store/mod.rs:80`), `PROTOCOL_VERSION` 49
  (`protocol/mod.rs:89`, `ui/src/protocol/version.ts:7`), engine `0.7.7`, `HELPER_PROTOCOL` 10.
  This plan changes no helper frame: no engine version bump for the helper.
- **F2 · `Source`** (`workspace.rs:73`) is a closed enum on `type`; exhaustive matches in
  `batch_report.rs:277`, `request.rs`, `scope.rs:18, :62, :86`, `github/board.rs:188, :227`,
  `github/pick.rs:221, :271, :339` (the New batch preview: `what_was_read`, `preview`,
  `malformed`), `github/probe.rs:72`, `stdio/actor.rs:327, :442`; UI `model/sources.ts:80,
  :262`, `model/batches.ts:33`, `transport/fixture.ts:897, :1183, :1749, :1765` (`:1183` is a
  string list tsc does not check). `batch_view.rs:239`, `poll.rs:914` and
  `stdio/actor.rs:442` build a `Source::List`; they are not matches. `stdio/actor.rs:327` has a
  wildcard arm. The compiler names none of these: walk them by hand.
- **F3 · the search** (`board.rs:864-954`) always says `repo:<r> is:issue is:open` and drops
  every non-Issue node (`SearchNode::Other`, `:944`). A new query and parser are needed.
- **F4 · the path to an Item.** `ScopeItem` (`github/board.rs:108`) holds no head, base, draft
  or author. It becomes a `BoardItem` in a `BoardEntry` (`domain/board.rs:451`); `classified`
  (`:583-604`) makes an entry with no issue `Blocked` ("not readable"); `Row`
  (`:855`) becomes an Item in `item_of` (`:1273`).
- **F5 · the issue path.** `Item::issue_key()` (`item.rs:1430`) answers the number of any Item
  with an integer `n`; it has 48 callers in 15 files (the claim, the hold, the card catch-up,
  the split, the worker prompt, `batch_view::loose_refs` at `:200-208`). Issue reads run at
  `work/start.rs:184`, `:259`, `:599`, `work/poll.rs:1696` and `issues_after`
  (`poll.rs:2544-2551`); `GoneAs::of(None)` is `LeftScope` (`probe.rs:327`); `rules::end_gone`
  (`rules.rs:14348`) ends every live Item no row names, except a `Done` one that `reads_its_pr`
  with a `pr`. The work layer has its own keys: `key_of(&ScopeItem)` (`work/start.rs:581`)
  feeds `read_issues` (`start.rs:184`), `issues_after` and `scope_items`
  (`poll.rs:2509-2565`); `hashes` (`poll.rs:2568`) reads rating facts for each changed key whose
  row `takes_a_rating()` (InReview does, `item.rs:77`); `held_of` (`poll.rs:2629`) reads
  `Row.key`; the probe keys each scope line `ProbeKey::Item(IssueKey)` (`probe.rs:36`), whose
  line changes on `updated_at` (`probe.rs:60`); `item_of` makes a Blocked draft Item when
  `row.key` is none (`board.rs:1330`). The poll sends rows only when the probe's diff is not
  empty, else `WorkOutcome::Probed` (`poll.rs:2371-2373`), and any added key reads the whole
  scope again (`poll.rs:2514`).
- **F6 · the start card** (`start_card.rs`): `admission` holds a `follows_a_pr` Item for a later
  card (`:341-357`); `later_gate` drops unrated Items (`:1037`); `declined` blocks every later
  card after a first-card Not now (`:269`, `:738-748`); a later Not now writes `LEFT_OUT_ALL`
  (`answers.rs:2128`), which counts as skipped (`batch_report.rs:329`). The card is asked from
  `WorkOutcome::Settled`, which the reader sends after any change it saw, ratings or not
  (`work/mod.rs:813-834`). The HUD counts a row with `follows === null` as a Worker start
  (`ui/src/model/startCard.ts:222`).
- **F7 · before any card today:** `setup_card::connected` (`rules.rs:2610`, `:3506`) reads the
  Setup (a paid `-p` when it has gaps), and `dispatch::clone_waits` (`rules.rs:2983`) clones.
  The Setup read needs a clone (`work/setup.rs:1-19`, `:237`). `carry::to_rate`
  (`carry.rs:816`) rates every `takes_a_rating` Item, which includes InReview.
- **F8 · follow.** `follow::step` (`follow.rs:1015`) runs on every followed PR after the gate's
  Yes; `otherPRs` defaults to Follow (`flow.rs:2815`); `merge_step` (`:1166`) never reads the
  author; `flow::needs(step)` has no kind and makes Follow and Merge need Publish
  (`flow.rs:170-176`, callers `:1139`, `:3208`). `BuiltInStep::ALL` is `[Self; 16]`, the code
  flow's steps. Two more paths start a Worker on a PR's branch: a `message` doc
  (`answers.rs:2858-2895`, `follow::no_new_worker(is_own, other_prs())`) and a `retry` or an
  escalation (`commands.rs:459`, `follow::may_fix`); both read `Flow::other_prs()`. `mergePr`
  writes a "merge asked" line that `merge_step` takes as Merge now (`pr_actions.rs:1-14`).
  `resolve_step` (`follow.rs:1289`) is not behind `fixes`; `Work::StartCi` comes from
  `rules::ci_waits` (`rules.rs:5214`), not from `follow::step`. The step-9 reviewers are a
  flow's step 9 options (`Flow::review`, `flow.rs:2858`), not a Setup row.
- **F9 · `PrFacts`** (`pr_facts.rs:670-735`): `requested` holds logins or team slugs; the review
  lists leave the user out; it holds counts of files and lines, no paths. `ReviewRequest`
  (`pr_facts.rs:403`) and `Risk` (`routing.rs:350`, exported) are taken names. `CheckCounts`
  derives only `Serialize` (`pr_facts.rs:593`): a Question that holds it needs `Deserialize`
  and `TS` added. `ReviewState` (`pr_facts.rs:169-180`) holds `Pending`, `Commented`,
  `Approved`, `ChangesRequested`, `Dismissed`. The stored `Pr` holds no node id, and `Pr.fork`
  is false until the first facts read (`item.rs:559-562`).
- **F10 · `addPullRequestReview`** (schema introspection, read-only, 2026-12-07):
  `pullRequestId: ID!`, `commitOID`, `body`, `event` (`COMMENT`, `APPROVE`, `REQUEST_CHANGES`),
  `threads: [DraftPullRequestReviewThread]` (`path`, `line`, `side`, `startLine`, `startSide`,
  `body!`). `comments` is deprecated and not used. The payload has `pullRequestReview { id state
  }`. Not checked yet: an APPROVE whose `commitOID` is not the head, and a thread on a line
  outside the diff (Task 2).
- **F11 · Dependabot** in GraphQL: `author { __typename: "Bot", login: "dependabot" }`; the
  engine adds `[bot]` (`Login::into_login`, `github/rating.rs:105-114`; `Login` is a private
  wire struct there: the domain holds a login as `String`).
- **F12 · the wire views.** `ItemView` is `protocol/event.rs:121`, `BatchView`
  `protocol/event.rs:172`. `domain/` may not import either.
- **F13 · question ownership.** `owner_of_question` (`batch_view.rs:128-157`) finds a batch from
  the id's prefix before the last `-`, with the `-rate` suffix stripped. The HUD passes a
  `Shared` question under every chip (`questionQueue.ts:78-91`).
- **F14 · reuse points.** One-shot call: `setup_call.rs` + `work/setup.rs`; executor call in a
  model place: `work/design_check.rs` and `executor.rs:673-700`; guarded write:
  `pr.rs:414-458` + `writes.rs:286` (`start_ci`) + `poll.rs:1283`; step 9 run:
  `work/review.rs:124` (diff base hard-coded at `:363-364`); worktree at a commit:
  `plan_base::add_argv` (`plan_base.rs:70-84`); a new card end to end: commits `1fa8477`
  (dispute, 46 files, 1 973 lines) and `7ca952c` (automated QA, 55 files, 2 993 lines): a task
  larger than those is split. `guard.rs:2-4`: a run without the guard sends what the guard held
  (this plan opts review writes out of that).
- **F15 · more seams the plan touches.** `dispatch::waits_for_a_clone` needs `Class::Todo`
  (`dispatch.rs:1252-1258`), and `clones_found` needs `issue_key()` and sends
  `Work::ClassifyAgain { key: IssueKey }` (`rules.rs:13243-13267`), so an `InReview` item has no
  clone path today. A stateful refusal of an inbox doc is the actor's chain
  (`stdio/actor.rs:2046-2083`); the Close rule is `rules/views.rs:1158`
  (`take_batch_settings`). `work/queue.rs:255-275` and `work/mod.rs:196-232` match `Work` with
  no wildcard. `patiently` (`work/mod.rs:1848-1869`) tries again on every `ReadError::Wait`, and
  `GithubClient::send` (`github/client.rs:898-907`) maps a lost answer to one. `StartRow.flow`
  is a required `FlowId` (`question.rs:321`). `entry_step` maps Checks and Push to their steps
  only before a PR exists (`rules/ask_me.rs:86-106`). `plan_base::add_argv` takes a
  `WorkerName` and makes the branch `worktree-<name>` (`plan_base.rs:70-84`), and `ReviewOrder`
  finds its worktree by `name` (`work/review.rs:84-118`). `review::command_argv`
  (`review.rs:528-551`) runs a command reviewer in the worktree; the Claude reviewer runs with
  `--setting-sources ""` and `--strict-mcp-config` (`cli_agent.rs:515-548`).
  `engine/tests/serve.rs:1196` asserts schema 12. `fixtures/flow-views.json` is pinned by
  `flow/tests.rs:1448-1653` (`JARVIS_BLESS_FLOW_VIEWS=1` writes it). No test binary `run_qa`
  exists: the QA runs are in `engine/tests/run_workers.rs`. The code has no Setup proof (no
  match in `engine/src` or `ui/src`).

## Changes from the design (calls; the maintainer reviews them with the plan)

- **A review item is `Class::InReview` from its first read** (design §5.9 left the Class open).
  It gets the existing PR reads of its head, checks and reviews (`followed_prs`), which the lane,
  the stale mark and the "request withdrawn" rule all need. The cost: rules must exclude review
  items by name: the rating (`carry::to_rate`), the start card's PR admission, the follow before
  the user's approval, and every issue path (one seam, `issue_key()`). Rejected: `Class::Todo`,
  which gets no PR reads, so a moved head is never seen; and a new Class, which P2 is about to
  retire.
- **The order before the first read** (design §5.1 and §5.15 say "no clone before the Setup is
  confirmed"). The Setup read needs a clone (F7), so the order is: Start, clone on the tied
  machine, Setup read, setup card, the user's confirm, quick read. Nothing runs before Start.
  Test: Task 6c `start_clones_then_reads_the_setup_then_asks_the_setup_card`. Today no clone
  path exists for an `InReview` item (F15), so Task 6c adds one, with its wait state in a field.
- **The Reviews batch is made by the user, from a sixth source card** ("PRs that request my
  review") in New batch, with a preview of the open requests. One open Reviews batch at a time
  (refused, `invalid`). **Close** of the Reviews batch ends every review item that was not taken
  over as skipped "batch closed", with no write and no loose item; its Questions go. What Close
  does with a taken-over item that still runs is open for the maintainer (see the end). A new
  Reviews batch reads the open requests afresh. Rejected: the engine makes the batch by itself,
  which would read GitHub for a user who never asked for reviews.
- **A taken-over PR stays in the Reviews batch, with a hive cell** (design §5.9's call moved it
  out as a loose item). The user's decision "a taken-over bot PR becomes a hive item to follow
  up" holds. Under the Reviews chip the desk replaces the hive (§5.3), so the cell shows in the
  hive under All (`ui/src/model/batches.ts`), and under the Reviews chip the item is a desk row
  with the cell's words (Task 1 draws both, Task 19b tests both). Staying in the batch keeps the
  round, the report count and the item's issue-free reads with no new move and no loose reader
  for a PR. Rejected: the move to loose, which needs a new move, a link from a loose Item to its
  round, and a loose reader that reads PR numbers as issues.
- **The Verdict step is named Send review** (`BuiltInStep::SendReview`, `"V2"`), because
  "Verdict" is a glossary term (`flow::verdicts`). Step V1 is Quick read.
- **The bot merge rule's safe half moves forward.** "A PR whose author is not a trusted bot always
  gets the MERGE? card" and "no fix, no push, no CI start on a review item not taken over" land
  in Task 5, before any approval can be sent (Task 10). Design §9 puts the bot merge rule last;
  landing the guard first means no task in between can merge a teammate's PR. Task 18b adds only
  "a taken-over PR always gets MERGE?".
- **The deep review comes after the fast lane** (design §9 puts it before). The lane and its
  confirm are the daily use; the deep review is about 18 runs in 3.5 months. Tasks 17a to 17d
  depend only on Tasks 10 and 11.
- **The flow kind comes right after the source** (Task 7a after Task 3c), so Tasks 4 to 6 run on
  the right flow. Design §9 does not order it.
- **The change facts** (the PR's file paths with their change type, its commits with their
  signature, the bump kind from the signed commit message, the security mark) are a GitHub read
  per head, stored on the item, read when the reader sees a new head (no tokens). The start
  card's "4 by rule" counts them before Start (the read by rule itself is stored only at
  Start), and the lane needs the paths that `PrFacts` does not hold (F9).
- **An unreadable bump is not a bump.** A bump whose kind cannot be read, or whose security
  state was not read, gets no read by rule and holds the row with "not a bump and not docs or
  tests only" (the design's closed list has no "not read" reason). Fail closed.
- **Only a plain bump is read by rule.** A major-version or security bump gets a model read, so
  its Review card never shows a gold APPROVE that no model proposed. The lane holds both, as
  §5.4 says.
- **Docs and tests have their own strict test** (`change_facts::kind_of_path`), not
  `qa_need::kind_of`, which answers "does this need manual QA". Docs are `.md`, `.mdx`, `.rst`
  and `.adoc` files outside any dot folder and not an agent instruction file (`CLAUDE.md`,
  `AGENTS.md`, `GEMINI.md`, `.cursorrules`); tests need a test name or folder and a source
  extension; a renamed or copied file is `other`. Golden cases in
  `fixtures/change-kind-cases.json`.
- **The deep review's reviewers are the repository's Feature flow's step 9** (its layered
  options: reviewers, blocks on). The design names "the Setup's `review` row", which protocol
  10 moved into the flows (F8). The Review request flow has no step 9, and a step 9 there would
  be a step the flow never runs.
- **A diff over the cap still gets a model read**, on the cut diff (goal 3; design §5.2).
- **The confirm card of the batch approval is a `choice` with a `lane` facts block**
  (`<batch>-approve-<k>`), as the merge, dispute and setup cards are, not a new Question
  variant. It holds no per-row edit, so a facts block is enough.
- **The Review card is a new Question variant, `review`, answered by a new `reviewAnswer` doc.**
  Its answer carries an edited summary and inline comments, which a `choice` answer's text cannot
  hold; the Plan card and `planAnswer` are the precedent. Rejected: a `choice` with a `review`
  facts block, which is cheaper but would need a structured answer anyway.
- **The diff for the quick read comes from the clone** (`git fetch` of the PR head and its base,
  hardened, under the session lock's git settings), not from a GitHub diff call. The deep
  review needs the same fetch for its worktree, so one argv serves both (`pr_ref::fetch_argv`).
- **APPROVE n is a `batchSettings` doc's `approveLane: true`** (as `startAgain` and `close` are
  batch actions there), and "Not in the lane", "Deep review" and "Run QA" are `command` types on
  the item.
- **A request is withdrawn when two complete search reads in a row do not list the PR**, and the
  user has no review on it and no verdict. The search knows the user's teams; the engine does not.
  The poller counts it: a missing review line stays in the probe's baseline for one more
  complete read and goes into `diff.gone` at the second. An incomplete search is
  `ReadError::Wait`, which changes nothing.
- **A new request is a transition, not a compare of times.** The PR left the search after the
  user's verdict (one `diff.gone`), then the search added it again. The item counts each such
  return in `RequestedReview.request` (engine-only); a listing that never went away is no new
  request, so a late search index after the verdict asks nothing.
- **A review sent on github.com counts.** `PrFacts.my_review` reads the user's own latest review;
  the item takes it as its sent verdict, with the history line "reviewed on GitHub".
- **Send review, Publish and Merge of this flow go to Automatic at the desktop only, and only in
  a repository's own layer** (Global Constraints). Design §5.12 says "per repository"; My
  defaults would set it for every repository at once.
- **"Oldest first" is by the PR's `createdAt`.** The request's own time needs a timeline read
  per PR; the PR's age is in the search at no cost.
- **What the taken-over Worker is told (user, 2026-12-07):** "Make the checks of this PR pass.
  Keep the change the PR makes. Change only what that change needs." with the failing checks'
  names and log tails and the PR body, fenced as data. The text names no bot, so it works for any
  bot later; TAKE OVER itself stays Dependabot-only in version 1. The design held no text; §5.8
  now holds this one.

## Order and owners

- **Branch:** `feat/review-desk` from `feat/review-desk-design` (the design commit `9224489` is
  on that branch, not on local `main`, `41b6e97`). Task 0 commits this plan with the design's
  uncommitted edits (the fork rule in §5.7, the Worker text in §5.8), which the plan cites.
- **Tracks and memory** (`docs/dev-env.md:388-408`: about 5 GB for each agent that builds, one
  `target` for each checkout):
  - A · controller and maintainer: Task 1 (boards, the HUD gate) and Task 2 (GitHub facts).
    Task 2 Steps 3 and 4 gate Task 3c's fixture and Tasks 8 and 13. Task 2 Steps 1 and 2 (real
    writes, the maintainer's second account) gate Tasks 10, 15 and 17c.
  - B · engine spine, one worktree, one cargo at a time, in order: 3a → 3b → 3c → 7a → 4 → 5 →
    6a → 6c → 8 → 9 → 10 → 11 → 13 → 15 → 17a → 17b → 17c → 17d → 18a → 18b → 18c → 19a. Its
    reviewers build in that worktree's `target/review` and count as builders; the next B task
    starts after the review ends.
  - C · HUD, a second worktree that runs no cargo (only the UI check and Playwright), each task
    after Task 1's approval and its engine task: 7b (after 7a), 6b (after 6a), 12 (after 11), 14
    (after 13), 16 (after 15), 19b (after 17d, 18c and 19a). Rebase it on B's commit before each
    C task; it never runs `--lib export_bindings`.
  - D · Task 20 (e2e and acceptance) last.
  - The debug shell builds of Tasks 3a, 7a and 20 run with no other build beside them.
- **Shared files.** `rules.rs`: only routing lines, in task order. `start_card.rs`: Task 6a only.
  `follow.rs`: Tasks 5 and 18a. `answers.rs`: Tasks 5, 6a, 11, 15, 18a (one branch each, each to
  a new module). `commands.rs`: Tasks 5, 13, 17a, 17d. `stdio/actor.rs`: Tasks 3b, 11, 17d (one
  `.or_else` line each). `ui/src/model/questionQueue.ts`: Tasks 12, 14 then 16.
  `fixtures/flows.json` and `fixtures/flow-views.json`: Task 7a. `batch_view.rs`: Tasks 3b and
  15. `ui/src/transport/fixture.ts`: Tasks 3b, 6b, 12, 14 (and the tsc arms of B tasks).
  `fixtures/parity.json`, `docs/hud-contract.md`, the `jarvis-app` SKILL (3a, 11, 13, 17a, 20)
  and `protocol/mod.rs` row 50: one task at a time, in spine order.

---

### Task 0: Commit the plan

- [ ] **Step 1:** `git switch -c feat/review-desk` from `feat/review-desk-design`.
- [ ] **Step 2:** Commit `docs/plans/2026-12-07-review-desk-plan.md` with the design's open
  edits (`docs/design/2026-12-07-review-desk-design.md`). In the same commit, write the plan's
  accepted changes back into the design: §5.1 (the order Start, clone, Setup read, setup card,
  confirm, quick read), §5.9 (the taken-over item stays in the batch), §5.7 (the reviewers are
  the Feature flow's step 9), §9 (the task order), and §4's line 155 and §1 drop the one
  teammate's share (§8.5). Mark in `docs/design/2026-11-16-user-flow-design.md` (§5.5, line
  300) and `docs/design/2026-12-04-core-direction-design.md` (P5's "a PR that someone else
  opened", P4's five card kinds and batch-level kinds, goal 1) the three rules and one goal
  that review-desk §6 replaces, each with a pointer to it. Make
  `.superpowers/sdd/2026-12-07-review-desk-plan/progress.md` (local only) with the task list.

### Task 1: The boards (controller; the maintainer approves before any HUD task)

**Files:** the canvas "Jarvis user flow" (artifact `HtbWVw2mDJQ2YcLZ8csKpV`); no repository file.

- [ ] **Step 1:** From board "2+" of the proposals canvas, draw on "Jarvis user flow", desktop
  1440×900 and phone 390×844 each:
  - the source card "PRs that request my review" in New batch, with its preview;
  - the desk under the Reviews chip (desk head "Reading 26 of 27", FAST LANE · n with APPROVE n
    and each row's "Not in the lane", ONE AT A TIME · n with gold hold reasons, the rows after
    an answer with their words (WAITING FOR · @login, WAITING FOR · CI, MERGE?, MERGED,
    WORKING · DEEP REVIEW, and a taken-over item's WORKING · FIXING; proposal: a third part,
    see the end), each row's Skip, the "Open cards on: Sprint · 2" line), and the count line of
    Review cards under another chip;
  - the Reviews start card "START? · Reviews · 27 new" with its kept and by-rule counts, rows
    with no tier and no machine, and its Automatic variant "Start reads 27 and approves the lane
    in acme/api";
  - the Review card (REVIEW? 2 of 20 · PR #482, the read, the four answers with the proposed one
    gold, the text field, See the diff, Open the PR, Deep review, Skip for now, and Skip, which
    ends the item with no write; a failed read's card with no gold answer; the phone's MORE
    ANSWERS);
  - the deep review's draft on the card (summary, inline comments each with edit and drop, the
    stale mark with Deep review gold, Run QA, the fork line "Head in a fork: only the reviewers
  read the code. No install, no checks, no QA." with no Run QA);
  - the confirm card (every row, the "what will happen" line, BACK · ESC focused, CONFIRM n);
  - the take-over (the hive cell WORKING · FIXING in the hive under All, its desk row under the
    Reviews chip, the item panel line about `@dependabot recreate`);
  - the Flow builder's Review request tab with V1 Quick read and V2 Send review.
  - the confirm card's line when Merge is Automatic in some repositories ("Then the 3 bot PRs in
    web-app and engine-core merge by their Merge step") and the start card's Automatic line that
    names the repositories that then merge.
- [ ] **Step 2:** Board 0.1's state system: `TODO · READING` (Jarvis acts), `REVIEW?` (gold, the
  user acts), `WORKING · DEEP REVIEW` (Jarvis acts).
- [ ] **Step 3:** Send the maintainer the board links. Record the approval or the changes in
  `progress.md`. Tasks 6b, 7b, 12, 14, 16 and 19b wait for it.

### Task 2: GitHub facts before the writes (controller and maintainer)

**Files:** none; the results go into `progress.md` and the briefs of Tasks 3c, 8, 10, 13, 15,
17b, 17c and 18a.

- [ ] **Step 1 (maintainer; real write):** In a throwaway repository the maintainer owns, on a
  PR by a second account, push a second commit, then send `addPullRequestReview` with
  `event: APPROVE` and the `commitOID` of the first commit. Record: refused, accepted at that
  commit, or accepted at the head; the answer's `pullRequestReview { commit { oid } }`; and the
  PR's `reviewDecision` on the new head (with "dismiss stale approvals" off and on). Write what
  each result changes: refused → Task 17c's stale Approve stays refused and Task 10 needs no
  more; accepted at that commit and not counted for the head → no change; counted for the new
  head → the head read right before the try (Task 10) is the only guard, and the maintainer
  rules on the stale Approve (see the end). Gates Tasks 10 and 15.
- [ ] **Step 2 (maintainer; real write):** Same PR, `event: COMMENT` with `threads` where one
  thread's `line` is outside the diff. Record whether the whole review fails and GitHub's error
  text. Gates Task 17c.
- [ ] **Step 3 (read only):** Read two Dependabot security PRs and two version PRs on public
  repositories, one of them grouped: the labels and the body line that mark a security fix,
  and what positively marks "not a security fix"; the `update-type:` lines of the commit
  message for a single and a grouped bump; how `commits { nodes { commit { message signature {
  isValid wasSignedByGitHub signer { login } } authors { nodes { user { login } name email } } }
  } }` shows Dependabot's commits. Read Dependabot's documentation on what it does when its PR
  is closed and reopened, and on `[dependabot skip]`. Read the `codex` and `gemini` CLIs'
  documentation on what they load from the folder they run in (config, instructions, plugins).
  Fix the rules of Tasks 8, 13, 17b and 18a. With no positive evidence of "not a security fix",
  stop before Task 13 and ask the maintainer.
- [ ] **Step 4 (read only):** Read `search(query: "is:pr is:open review-requested:@me
  archived:false")` once: confirm `... on PullRequest` nodes carry `id`, `number`, `title`,
  `createdAt`, `repository.nameWithOwner`, `headRefOid`, `baseRefName`, `isDraft`,
  `isCrossRepository`, `author { __typename login }`, and that `files(first: 100) { nodes { path
  additions deletions changeType } }` and `changedFiles` read on a single PR. Record the shape,
  made anonymous (`acme/*`, `teammate-a`), as the fixture of Task 3c.

### Task 3a: The review item's types and the issue seam (schema 13, protocol 50)

**Files:**
- Create: `engine/src/domain/review_items.rs`, `engine/src/domain/review_write.rs` (the
  `ReviewEvent`, `ReviewThread`, `DiffSide`, `PendingSend` types only),
  `engine/src/domain/quick_read.rs` and `engine/src/domain/change_facts.rs` (their types only),
  `fixtures/samples/item-review-request.json`, `fixtures/stores/schema-12-reviews.json`
- Modify: `engine/src/domain/item.rs` (`Item.requested_review`, `issue_key()` none for a review
  item), `engine/src/work/start.rs` (`key_of` none for a `ScopeItem` with a review),
  `engine/src/domain/flow.rs` (the constant `REVIEW_REQUEST_FLOW`, the id only; Task 7a adds the
  flow), every caller of `issue_key()` that needs the PR's number (48 in 15 files),
  `engine/src/store/mod.rs` (schema 13), `engine/src/protocol/mod.rs` (version 50, row 50 and
  its doc-comment line), `ui/src/protocol/version.ts`, `ui/src/protocol/generated/*`, the
  smallest UI arm for tsc, `engine/tests/serve.rs:1196` (schema 13), `docs/hud-contract.md`,
  `.claude/skills/jarvis-app/SKILL.md` (protocol line, schema, glossary: review item),
  `docs/dev-env.md` (schema section), `e2e-app/specs/old-store*.e2e.mjs` (expected schema)
- Test: `review_items.rs` tests, `--lib item`, `engine/tests/store.rs`, `engine/tests/samples.rs`
  (by prefix), `-E 'binary(serve)'`

**Interfaces:**
- `pub struct ReviewHit { repo: RepoName, n: u32, title: String, created_at: Timestamp, head:
  String /* full oid */, base: String, draft: bool, head_in_fork: Option<bool>, author: String,
  author_is_bot: bool }` in `review_items.rs` (domain); Task 3c's `github::reviews` builds it.
- `pub struct RequestedReview { author: String, author_is_bot: bool, created_at: Timestamp,
  head: String, base: String, draft: bool, head_in_fork: Option<bool>, request: u32 /*
  engine-only: each return to the search after a verdict */, started: Option<ReviewStart> /*
  engine-only */, changes: Option<ChangeFacts>, read: Option<QuickRead>, lane_out_by_you: bool,
  verdict: Option<SentVerdict>, approved_head: Option<String>, pending_send:
  Option<PendingSend> /* engine-only */, deep: Option<DeepReview>, taken_over: Option<TakeOver>,
  unlisted: bool /* engine-only: the poller put it in diff.gone */ }` on `Item.requested_review: Option<RequestedReview>` (`#[serde(default,
  skip_serializing_if)]`, `#[ts(optional)]`). Every head is the full oid. No `listed_at` and no
  read counter: the poller counts (Task 3c). Full shapes, declared here:
  - `ReviewStart { head: String, request: u32, card: QuestionId, at: Timestamp, automatic: bool
    }`: the Start that listed the item (ties the item to its round, Task 19a; `automatic`: the
    answered card said its repository's lane approves by itself, Task 15);
  - `QuickRead { head: String, summary: String, risk: ReadRisk /* low, medium, high */,
    proposed: Option<ReviewEvent>, draft: Option<String>, by_rule: bool, over_cap: bool,
    error: Option<String>, at: Timestamp }`;
  - `ChangeFacts { head: String, kind: ChangeKind /* bump, docs, tests, other */, lines: u32,
    files_complete: bool, bot_commits_only: bool, major: Option<bool>, security: Option<bool> }`;
  - `SentVerdict { event: ReviewEvent, commit: String, at: Timestamp, on_github: bool }`;
  - `PendingSend { head: String, event: ReviewEvent, body: String, threads: Vec<ReviewThread>,
    phase: SendPhase /* confirmed, sending */, lane: bool }` (engine-only);
  - `DeepReview { head: String, state: DeepState /* running, ready, failed */, draft:
    Option<ReviewDraft>, qa: Option<DeepQa>, worktree: String }`, `ReviewDraft { summary:
    String, threads: Vec<ReviewThread> }`, `DeepQa { verdicts: Vec<(String, QaVerdict)>, error:
    Option<String> }`;
  - `TakeOver { at: Timestamp, head: String, issue: Option<u32> }`;
  - `ReviewEvent { Approve, RequestChanges, Comment }`, `ReviewThread { path: String, line:
    u32, side: DiffSide, body: String }`, `DiffSide { Right }` (in `review_write.rs`).
- `pub(crate) fn is_review_item(item: &Item) -> bool` (in `review_items.rs`): the one test every
  later rule uses. `Item::issue_key()` returns none when it is true, as for a request Item.
  `key_of(&ScopeItem)` returns none for a `ScopeItem` with a review (the work layer's seam).
- Store: `SCHEMA_BEFORE_REVIEWS: u32 = 12`, `SCHEMA = 13`, `migrate_reviews(file)` as the last
  step, which stamps `SCHEMA` (a no-op on the data: the new field reads with serde defaults).

- [ ] **Step 1: Write the failing tests.** `review_items.rs`: `a_review_item_has_no_issue_key`;
  `key_of_a_review_hit_is_none`; `every_stored_head_is_a_full_oid`. `store.rs`:
  `a_schema_12_store_opens_as_13` (from `fixtures/stores/schema-12-reviews.json`),
  `an_engine_refuses_schema_14`. `samples.rs` reads `item-review-request.json` by its prefix.
- [ ] **Step 2:** Run `cargo nextest run -p jarvis-engine --lib review_items`, `--lib store`,
  `-E 'binary(store)'`. Expected: FAIL (no field, no schema 13).
- [ ] **Step 3:** Implement. Walk every caller of `issue_key()` (48 in 15 files): a caller that
  needs the PR's number uses `pr_key`. Bump protocol to 50, add row 50 and its doc-comment line,
  run `--lib export_bindings`, add the tsc arm.
- [ ] **Step 4:** Run the Step 2 commands, `--lib item`, `--lib protocol`,
  `--lib export_bindings`, `-E 'binary(samples)'`, `-E 'binary(serve)'`,
  `npm --prefix ui run check`. Then, with no other build beside it,
  `(cd shell && cargo tauri build --debug --no-bundle)` and
  `xvfb-run --auto-servernum npm --prefix e2e-app test -- --spec specs/old-store*.e2e.mjs` (the
  three specs whose expected schema changed). Expected: PASS.
- [ ] **Step 5:** fmt, clippy. Commit "Add the review item's shape and keep it off the issue
  path (schema 13, protocol 50)".

### Task 3b: The Reviews source and its refusals

**Files:**
- Create: `fixtures/samples/inbox-new-batch-reviews.json`
- Modify: `engine/src/domain/workspace.rs` (`Source::Reviews`, `mark`, `label`, the refusals:
  `reviews_batch_refusal`), `engine/src/domain/rules/views.rs` (`take_batch_settings`: the Close
  rule), `engine/src/stdio/actor.rs` (one `.or_else` line), `engine/src/domain/batch_report.rs:277`,
  `engine/src/domain/scope.rs`, `fixtures/port-cases/scope.json`, every match of F2 (with
  `github/pick.rs`'s preview: "<n> PRs request your review"; and by hand the four sites the
  compiler does not name), the UI matches of F2 (tsc only; the source card is Task 6b),
  `ui/src/transport/fixture.ts`, protocol row 50's hash, `docs/hud-contract.md`,
  `.claude/skills/jarvis-app/SKILL.md` (Source row, glossary: Reviews batch)
- Test: `--lib workspace`, `--lib scope`, `--lib batch_report`, `--lib batch_view`,
  `-E 'binary(run_actor)'`, `-E 'binary(samples)'`

**Interfaces:**
- Produces: `Source::Reviews {}` (serde `{"type":"reviews"}`), `mark` `"R"`, default name
  `"Reviews"`; `batch_report::ends_by_itself(&Source::Reviews {}) == false`;
  `scope::probe_resource` → GraphQL.
- `pub(crate) fn reviews_batch_refusal(state, inbox, doc) -> Option<String>`: a `newBatch` doc
  with the reviews source while an open Reviews batch exists ("a Reviews batch is open"); a
  `newBatch` or `batchSettings` doc that sets `newItems: start` on it; and, until Task 6a lifts
  it, any `newBatch` doc with the reviews source ("the Reviews batch is not ready"), so no
  Reviews batch runs without the rating, follow and setup guards. Answered `invalid` from the
  actor's chain.
- Close (`take_batch_settings`): every review item of the batch that was not taken over ends
  skipped "batch closed", with no write and no loose item; its Questions go. A taken-over item
  is left to the maintainer's call (see the end); until then Close is refused while a
  taken-over item has not ended, the safe default ("a taken-over PR still runs").

- [ ] **Step 1: Write the failing tests.** `workspace.rs`: `a_reviews_batch_grows`
  (`!ends_by_itself`); `a_reviews_batch_refuses_new_items_start`;
  `a_second_open_reviews_batch_is_refused`; `a_reviews_batch_is_refused_until_its_start_card_lands`.
  `rules/tests` (Close): `closing_the_reviews_batch_skips_its_review_items`.
  `run_actor.rs`: `a_second_reviews_batch_is_refused_invalid`. `samples.rs` reads
  `inbox-new-batch-reviews.json`.
- [ ] **Step 2:** Run `--lib workspace`, `-E 'binary(run_actor)'`. Expected: FAIL.
- [ ] **Step 3:** Implement. Let the compiler walk F2's matches, then the four sites by hand;
  `scope_errors` gives none, `scope_targets` none. Update row 50, regenerate bindings, add the
  tsc arms.
- [ ] **Step 4:** Run the Step 2 commands, `--lib scope`, `--lib batch_report`,
  `--lib batch_view`, `--lib protocol`, `--lib export_bindings`, `-E 'binary(samples)'`,
  `(cd ui && npx vitest run src/model/sources.test.ts src/model/batches.test.ts)`,
  `npm --prefix ui run check`. Expected: PASS.
- [ ] **Step 5:** fmt, clippy. Commit "Add the Reviews source and its refusals".

### Task 3c: The search, the fake GitHub's requests and the carrier

**Files:**
- Create: `engine/src/github/queries/review_requests.graphql`, `engine/src/github/reviews.rs`,
  `fixtures/github/search-review-requests.graphql.json` (the Task 2 Step 4 shape, as a golden
  case of the parser)
- Modify: `engine/src/domain/board.rs` (`BoardItem.review`, the `classified` branch,
  `Row.review`, `item_of`: the review branch before the `row.key` check, `carry`),
  `engine/src/github/board.rs` (`ScopeItem.review`; the board read of `Reviews`),
  `engine/src/domain/probe.rs` (`ProbeKey::Review { item, number }`, its line the head oid plus
  draft, no `updated_at`), `engine/src/github/probe.rs`, `engine/src/work/poll.rs` (the review
  line's second complete read, below), `testkit/src/github.rs` (operation row),
  `testkit/src/github/state/pulls.rs` (each PR's requested reviewers and `createdAt`; the
  search computed from that state, as `PickIssues` is computed from the served issues; a review
  by the viewer drops the request)
- Test: `--lib board`, `--lib probe`, `engine/tests/github_board.rs`, `cargo nextest run -p
  testkit`

**Interfaces:**
- `github::reviews::review_requests(client, spent) -> Result<Vec<ReviewHit>, ReadError>`:
  operation `ReviewRequests`, query `is:pr is:open review-requested:@me archived:false` in
  `variables` only, `first: 100`, paged on `after`, with `createdAt` and `isCrossRepository`. A
  read that did not get every page is `ReadError::Wait`: an incomplete search changes nothing.
  Drafts are kept (`draft: true`; Task 6a lists no draft on a start card).
- The carrier: `ScopeItem.review: Option<ReviewHit>` → `BoardItem.review` → `classified`: an
  entry with `review: Some(_)` is `Class::InReview` before the issue check → `Row.review:
  Option<ReviewHit>`, `Row.key` none → `item_of`: a row with a review builds the review item
  before the `row.key` check (id `ItemId::of_issue(repo, n)`, `flow`: `REVIEW_REQUEST_FLOW`,
  `pr: Some(Pr)` at the hit's head with `fork` from `head_in_fork`, `requested_review` from the
  hit). `carry` keeps `requested_review` whole and updates only `head`, `base`, `draft`,
  `title` and `head_in_fork` from a newer hit.
- The probe: a review line that a complete read does not list stays in the baseline for one
  more complete read, and goes into `diff.gone` at the second. A line that went into
  `diff.gone` after the item's verdict and comes back in `diff.added` raises
  `RequestedReview.request` by one (a new request); a line that never went away raises
  nothing.

- [ ] **Step 1: Write the failing tests.** `board.rs`: `a_hit_becomes_an_in_review_item_on_its_pr`
  (through `classified` and `item_of`: id `acme-api-482`, `class == InReview`, `pr.head` = hit
  head, `requested_review.author == "dependabot[bot]"` for a Bot author, no Blocked draft
  Item); `a_newer_hit_keeps_the_items_read`. `probe.rs`:
  `a_review_line_is_gone_at_the_second_complete_read`; `a_review_lines_updated_at_is_no_change`;
  `a_return_after_the_verdict_is_a_new_request`; `a_listing_that_never_went_away_is_no_new_request`.
  `github_board.rs`: `review_requests_reads_prs_across_repositories` (the fake's PR state: three
  hits in `acme/api`, `acme/web-app`; a Bot author keeps `author_is_bot`; an Issue node is
  dropped; a fork head reads `head_in_fork: Some(true)`); `an_incomplete_search_is_a_wait`;
  `a_review_by_the_viewer_drops_the_pr_from_the_search`.
- [ ] **Step 2:** Run `--lib board`, `--lib probe`, `-E 'binary(github_board)'`. Expected: FAIL.
- [ ] **Step 3:** Implement. Add the row `ReviewRequests | search, PRs | computed from the
  served PRs` to `testkit/src/github.rs`.
- [ ] **Step 4:** Run the Step 2 commands, `cargo nextest run -p testkit`. Expected: PASS.
- [ ] **Step 5:** fmt, clippy. Commit "Read the PRs that request my review into the Reviews
  batch".

### Task 7a: The Review request flow kind (engine; runs right after Task 3c)

**Files:**
- Modify: `engine/src/domain/flow.rs` (`FlowKind::ReviewRequest`, `REVIEW_REQUEST_STEPS`,
  `steps`, `required`, `needs(kind, step)` with its callers `:1139` and `:3208`,
  `fixed_decides`, `takes_if_fails`, `decided`, `RunWhen::TakenOver`,
  `RunWhen::ApprovedOrTakenOver`, `StepFacts.taken_over`, `StepFacts.approved`,
  `run_when_verdict`, `rule_words`, `refusals`/`flow_refusals`, `kind_of_item`, the pickers'
  refusals), `engine/src/domain/flow_step.rs` (`BuiltInStep::QuickRead` `"V1"`,
  `BuiltInStep::SendReview` `"V2"`, kept out of `BuiltInStep::ALL`, the code flow's 16, in a list
  of their own), `engine/src/domain/flow_file.rs` (Send review, Publish and Merge on Automatic
  are left out and named), `engine/src/domain/remote_edit.rs` (the three on Automatic are
  desktop only, whatever the desktop's switch says), the My defaults layer's refusal of the
  three on Automatic in this kind, `engine/src/domain/prompt.rs` (V1's prompt key
  `quick-read`, its frame and editable names), `engine/src/domain/token_use.rs` (V1's step
  label), `engine/prompts/quick-read.frame.md`, `engine/prompts/quick-read.md` (a first text;
  Task 8 fills it), `fixtures/flows.json` (sixth flow), `fixtures/flow-views.json` (blessed
  with `JARVIS_BLESS_FLOW_VIEWS=1`, the diff read before the commit),
  `engine/src/domain/flow/tests.rs`, the UI's tsc arm only (`FlowKind` `reviewRequest`), the
  "five built-in flows" texts (module docs, SKILL glossary **Flow** row), protocol row 50's hash
- Test: `flow/tests.rs`, `--lib remote_edit`, `--lib flow_file`, `-E 'binary(run_flows)'`

**Interfaces:**
- Produces: `FlowKind::ReviewRequest` (serde `reviewRequest`); steps in order: V1 Quick read, V2
  Send review, 1 Issue, 6 Workspace, 7 Implement, 8 Checks, 11 Publish, 12 Follow, 13 Merge, 15
  Clean up. Required: V1, V2, 15. `fixed_decides`: V1 and 1 Automatic; V2, 11, 12 and 13 default
  Ask me (changeable within the Global Constraints' rule). `RunWhen::TakenOver` fixed on 1, 6,
  7, 8, 11 (refused elsewhere); `RunWhen::ApprovedOrTakenOver` fixed on 12 and 13
  (`StepFacts.approved`: the item's `approved_head` is its head). For this kind `needs` makes 12
  and 13 need nothing (not 11). Built-in flow id `review-request`, name "Review request";
  Issue's creation default `noIssue`. Takes If it fails: 7, 8, 11, 12 as code. V1 has a full
  prompt (`quick-read.frame.md` plus the editable `quick-read.md`); V2 has none.
- Refusals: the Review request flow on an issue Item (start card chip, Change flow, Add work,
  a label rule) and any other flow on a review item are refused; a user copy of this kind is
  refused; `changeFlow` on a review item is refused.

- [ ] **Step 1: Write the failing tests:** rename `the_five_built_in_flows_match_fixtures_flows_json`
  to `the_six_built_in_flows_match_fixtures_flows_json`; `a_review_request_flow_runs_implement_only_when_taken_over`;
  `follow_and_merge_run_after_your_approval_of_the_head`; `follow_and_merge_skip_with_no_approval`;
  `the_send_review_step_defaults_to_ask_me`; `publish_follow_and_merge_default_to_ask_me_in_this_flow`;
  `taken_over_is_refused_on_the_send_review_step`;
  `a_review_request_flows_kind_is_fixed` (`kind_fixed_by`); `an_issue_item_may_not_take_the_review_request_flow`;
  `a_review_item_may_not_change_its_flow`; `a_label_rule_may_not_name_the_review_request_flow`;
  `a_flow_file_may_not_set_send_review_to_automatic`; `a_flow_file_may_not_set_publish_to_automatic`;
  `a_paired_device_may_not_set_send_review_to_automatic`;
  `a_paired_device_may_not_set_the_review_request_merge_to_automatic` (with the desktop's switch
  on); `my_defaults_may_not_set_a_review_request_write_to_automatic`;
  `the_code_flows_steps_are_unchanged` (`BuiltInStep::ALL` still 16).
- [ ] **Step 2:** Run `--lib flow`, `--lib flow_file`, `--lib remote_edit`. Expected: FAIL.
- [ ] **Step 3:** Implement; bless `fixtures/flow-views.json` and read its diff; update row
  50's hash; regenerate bindings; add the tsc arm.
- [ ] **Step 4:** Run Step 2's commands, `--lib prompt`, `--lib token_use`, `--lib protocol`,
  `--lib export_bindings`, `-E 'binary(run_flows)'`, `npm --prefix ui run check`, the debug
  shell build (no other build beside it), `xvfb-run --auto-servernum npm --prefix e2e-app test
  -- --spec specs/flows.e2e.mjs`. Expected: PASS.
- [ ] **Step 5:** fmt, clippy. Commit "Add the Review request flow kind".

### Task 7b: The Review request tab in the Flow builder (HUD; after Task 1's approval and 7a)

**Files:**
- Modify: `ui/src/model/settings/flows.ts` (`GROUPS`, step text), the UI copy that says "five
  built-in flows", `ui/src/transport/fixture.ts`, `fixtures/parity.json`, `ui/e2e/parity.spec.ts`
- Test: `ui/src/model/settings/flows.test.ts`, `ui/src/model/flowLayers.test.ts`

- [ ] **Step 1: Write the failing tests:** "the Review request flow lists V1 and V2 first",
  "Send review, Publish and Merge offer Automatic only at the desktop in the repository's
  layer".
- [ ] **Step 2:** Run `(cd ui && npx vitest run src/model/settings/flows.test.ts
  src/model/flowLayers.test.ts)`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `npm --prefix ui run check`; parity shots (desktop and phone), compared with
  the Task 1 board. Expected: PASS.
- [ ] **Step 5:** Commit "Draw the Review request flow in the Flow builder".

### Task 4: A review item lives by its PR, not by the search

**Files:**
- Modify: `engine/src/domain/review_items.rs`, `engine/src/domain/rules.rs` (`end_gone`: one
  routing line), `engine/src/work/poll.rs` (`scope_items`, `issues_after`, `hashes`, `held_of`,
  `:1696`: no issue read and no rating facts read for a review item; the gone review items
  skip `gone_as`, which sees no Item), `engine/src/work/start.rs` (`:184`, `:259`, `:599`: the
  same), `engine/src/domain/pr_facts.rs` and `engine/src/github/queries/pr_facts.graphql`
  (`my_review`), `testkit/src/github/state/pulls.rs` (the viewer's review, a dismissed one),
  `fixtures/port-cases/pr-facts.json`
- Create: `engine/src/domain/rules/tests/review_items.rs` (registered in `rules/tests/mod.rs`)
- Test: `rules/tests/review_items.rs`, `engine/tests/run_poll.rs`, `engine/tests/run_start.rs`

**Interfaces:**
- Consumes: `is_review_item`, `RequestedReview` (Task 3a), the poller's gone and new request
  (Task 3c); `PrFacts` reads of followed PRs.
- Produces: `PrFacts.my_review: Option<MyReview { state: ReviewState, commit: String }>` (the
  user's own latest review, `ReviewState` so `Dismissed` and `Pending` have a place;
  `#[serde(skip)]`, engine-only).
- `pub(crate) enum ReviewEnd { Merged, Closed, Withdrawn }` and
  `pub(crate) fn review_end(item: &Item, facts: &PrFacts) -> Option<ReviewEnd>`:
  `Merged`/`Closed` from the PR state; `Withdrawn` when `unlisted`, `my_review` is none and
  `verdict` is none. Else none: the item stays. A review item that the change's rows lack sets
  `unlisted` and gets one `Work::ReadPr`; that read decides (a review on GitHub becomes the
  verdict, else `Withdrawn`). A return to the search clears `unlisted`.
- A `my_review` of `Approved`, `ChangesRequested` or `Commented` with no `verdict`, or with a
  newer commit than the verdict's, becomes the item's `verdict` (`on_github: true`, history line
  "reviewed on GitHub"). A `Pending` review is no verdict. `approved_head` is the commit of the
  newest read's `Approved` review of the user and nothing else: a `Dismissed` one, or an
  approval of an older commit, clears it.
- `end_gone` keeps every review item (it is never ended for leaving the rows); its ends come
  from `review_end`: `Merged` → done (the existing merged path), `Closed` → skipped "closed",
  `Withdrawn` → skipped "review request withdrawn" (const `WITHDRAWN: &str`), each with
  `skip_clean_up`.

- [ ] **Step 1: Write the failing tests** in `rules/tests/review_items.rs`:
  `a_reviewed_pr_that_left_the_search_stays` (a change whose rows lack the item: it stays
  `InReview`, its open Question stays, no `skip_clean_up`); `a_merged_review_pr_ends_done`;
  `a_closed_review_pr_ends_skipped_closed`; `a_request_gone_with_no_review_is_withdrawn`
  (`next == "review request withdrawn"`, after the PR read); `a_request_gone_after_a_review_on_github_stays`;
  `a_team_request_listed_by_the_search_stays`; `a_request_after_your_verdict_is_not_withdrawn`;
  `a_review_sent_on_github_is_taken_as_the_verdict`; `a_pending_review_of_yours_is_no_verdict`;
  `a_dismissed_approval_clears_the_approved_head`; `a_resumed_first_read_keeps_review_items`
  (the `:13099` path). `run_poll.rs`: `the_poll_reads_no_review_item_as_an_issue` (the fake's
  log holds no `ReadIssues` for `acme/api#482`; Review Focus 2);
  `no_rating_facts_read_for_a_review_item` (no `ReadRatingFacts`); `one_missing_read_withdraws_nothing`;
  `an_incomplete_read_withdraws_nothing`. `run_start.rs`:
  `the_start_step_reads_no_review_item_as_an_issue`.
- [ ] **Step 2:** Run `--lib rules::tests::review_items`, `--lib probe`, `-E 'binary(run_poll)'`,
  `-E 'binary(run_start)'`. Expected: FAIL.
- [ ] **Step 3:** Implement. Update the `//!` heads of `review_items.rs`, `probe.rs` and the
  poll's module doc (review items are read as PRs).
- [ ] **Step 4:** Run the Step 2 commands, `--lib pr_facts`, `-E 'binary(github)'` (the PrFacts
  golden cases), `cargo nextest run -p testkit`. Expected: PASS.
- [ ] **Step 5:** fmt, clippy. Commit "Keep a review item until its PR merges, closes or drops
  the request".

### Task 5: The follow of a review item is capped

**Files:**
- Modify: `engine/src/domain/review_items.rs` (`other_prs`, `is_trusted_bot`, `held_pr`),
  `engine/src/domain/follow.rs` (`FollowContext`, `step`, `may_fix`, `no_new_worker`'s callers,
  `merge_step`, `resolve_step`, `rerequest_step`, `pr_text_step`, the thread replies),
  `engine/src/domain/rules.rs` (`followed`, `:4858`: the new fields; `ci_waits`: no
  `Work::StartCi` for a review item), `engine/src/domain/answers.rs` (the `message` doc:
  `other_prs` from the seam), `engine/src/domain/commands.rs` (`retry`, `may_escalate`: the
  same), `engine/src/domain/pr_actions.rs` (`may_merge`: a review item needs the user's
  approval of the head), `engine/src/domain/claim.rs`, the issue-close and card-move paths
  (`rules.rs` `merged_step` callers), the end card and the CI card rules
  (`pr_merge::ci_card`, the end card's ask)
- Test: `follow.rs` tests, `rules/tests/review_items.rs`

**Interfaces:**
- Consumes: `is_review_item`, `RequestedReview.author`, `author_is_bot`, `changes`,
  `approved_head`, `taken_over` (Task 3a).
- Produces: `pub(crate) fn other_prs(state, item, flow) -> OtherPrs` in `review_items.rs`: the
  one seam every caller reads (`follow::step`, the `message` doc, `retry`, the escalation,
  `pr_actions`). For a review item that is not taken over it is `MergeOnly`; for any other Item
  whose PR a review item holds (`held_pr(state, repo, n)`) it is `MergeOnly` too; else the
  flow's value. `FollowContext.review: Option<ReviewFollow>`,
  `pub(crate) struct ReviewFollow { approved_head: Option<String>, taken_over: bool,
  trusted_bot: bool }`; `pub(crate) fn is_trusted_bot(review: &RequestedReview) -> bool`
  (`TRUSTED_BOTS`, and `changes` read at the head with `bot_commits_only`).
- Rules, an allow list: with `review: Some(r)`, `step` returns no step unless `r.approved_head`
  equals `facts.head_oid` (or `r.taken_over`). A review item that is not taken over gets
  `merge_step` only. A taken-over item gets the checks fix, the conflict fix and `merge_step`
  only (Task 18b fills the fixes). No review item gets `Work::StartCi`, `resolve_step`,
  `rerequest_step`, `pr_text_step` or a thread reply. `merge_step` merges by itself only when
  `r.trusted_bot && !r.taken_over`, the head is `r.approved_head` and the Merge step is
  Automatic, else it asks MERGE?; an approved PR with no checks asks MERGE? ("no checks ran").
  `mergePr` on a review item is refused unless `approved_head` is the head. The only card a
  review item gets from the follow is MERGE?: no CI card, no end card. An Item with `review:
  None` that holds no review item's PR keeps today's behaviour.

- [ ] **Step 1: Write the failing tests.** `follow.rs`:
  `a_review_item_with_no_verdict_of_yours_gets_no_follow_step` (approved by another reviewer,
  green: `Step::None`; Review Focus 3); `a_dependabot_pr_you_commented_on_never_merges`;
  `a_teammate_pr_you_asked_changes_on_gets_no_merge_card`; `a_new_head_after_your_approval_merges_nothing`;
  `an_approved_teammate_pr_asks_merge_even_on_automatic`; `an_approved_dependabot_pr_merges_on_automatic`;
  `an_approved_dependabot_pr_with_no_checks_asks_merge`;
  `a_dependabot_pr_with_a_persons_commit_asks_merge`; `a_review_item_gets_no_fix_round_under_follow`
  (CHANGES_REQUESTED by someone else, `otherPRs: Follow`: no fix);
  `an_approved_review_item_resolves_no_thread`; `an_approved_review_item_asks_no_reviewer_again`;
  `an_issue_items_follow_is_unchanged` (one of today's cases with `review: None`).
  `rules/tests/review_items.rs`: `a_review_item_never_claims_or_closes_an_issue` (Review Focus 5);
  `a_review_item_gets_no_ci_card_and_no_end_card`;
  `a_pr_read_of_a_review_item_sends_no_start_ci` (before and after the approval);
  `a_message_to_a_review_item_starts_no_worker`; `a_retry_on_a_review_item_starts_no_worker`;
  `an_escalation_on_a_review_item_starts_no_worker`;
  `merge_now_on_a_review_item_needs_your_approval`;
  `an_issue_item_that_follows_a_review_items_pr_sends_no_fix`.
- [ ] **Step 2:** Run `--lib follow`, `--lib rules::tests::review_items`. Expected: FAIL.
- [ ] **Step 3:** Implement; build `ReviewFollow` in `rules::followed`; route every caller of
  `flow.other_prs()` that starts a Worker or a merge through `review_items::other_prs`.
- [ ] **Step 4:** Run Step 2's commands, `--lib rules::tests::merge_asks`, `--lib ci_start`,
  `--lib claim`, `--lib pr_actions`, `--lib domain::answers`, `--lib domain::commands`.
  Expected: PASS.
- [ ] **Step 5:** fmt, clippy. Commit "Follow a review item as merge only, and merge only a
  Dependabot PR you approved by itself".

### Task 6a: The Reviews start card

**Files:**
- Create: `engine/src/domain/review_start.rs`, `engine/src/domain/rules/tests/review_start.rs`
- Modify: `engine/src/domain/start_card.rs` (one branch each in `admission`, `later_gate`,
  `declined`), `engine/src/domain/answers.rs` (`take_gate`: one branch, which stores
  `started`), `engine/src/domain/question.rs` (`StartRow.review: bool`, `#[serde(default,
  skip_serializing_if)]`, `#[ts(optional)]`), `engine/src/domain/carry.rs` (`to_rate`,
  `rating_in_flight`), `engine/src/domain/setup_card.rs` (`connected`: a review item that is not
  `opened` connects nothing), `engine/src/domain/dispatch.rs` (`clone_waits`: the same; no
  Worker start for a review item that is not taken over), `engine/src/domain/workspace.rs`
  (lift Task 3b's "not ready" refusal), `engine/src/domain/review_items.rs`,
  `ui/src/transport/fixture.ts` (the row literals, tsc only)
- Test: `rules/tests/review_start.rs`, `engine/tests/run_batches.rs`

**Interfaces:**
- Consumes: `is_review_item`, `Source::Reviews`, `RequestedReview.changes` (filled by Task 9's
  reader; until then no row counts as by rule), `RequestedReview.request` (Task 3c).
- Produces: `pub(crate) fn rows(state: &HudState, inbox: &BTreeMap<InboxId, InboxDoc>, facts:
  &CardFacts) -> Vec<StartRow>`: a row for each review item of the batch that is not draft, not
  ended, not taken over and waits on the user:
  - never started (`started` none); or
  - a new request: `started.request != request`; or
  - a new head (`started.head != head`), unless the user's verdict is RequestChanges (§7.1:
    after a change request a new head alone gives no row; the author's new request does).
  After Approve or Comment a new head gives a row (§5.6, §7.1). Rows have `flow:
  REVIEW_REQUEST_FLOW`, `tier: None`, `host: None`, `follows: None`, `flows` empty, and
  `review: true` so the HUD counts them as reads, not Worker starts.
- `pub(crate) fn note(rows: &[StartRow], kept: usize, by_rule: usize, automatic_in:
  &[RepoName], merges_in: &[RepoName]) -> String`, e.g. `"27 new: 3 reads kept, 4 by rule, 20
  quick reads"`, plus `" Then approves the fast lane in acme/api."` naming each repository whose
  Send review step is Automatic, and `" Then the bot PRs in acme/api merge by their Merge
  step."` naming each of those whose Merge step is Automatic too (Task 15 passes them). The by
  rule count reads `quick_read::by_rule` on the change facts; nothing is stored before Start.
- `pub(crate) fn opened(item: &Item) -> bool`: `started` names the item's head and its
  `request`.
- At Start: each listed row's item gets `started = ReviewStart { head, request, card, at,
  automatic }` (`automatic`: the card's note named the item's repository as approving by
  itself).
- Rules for the Reviews source only: a card is asked from `Settled` when a row exists that no
  answered card of the batch listed at its head and request (no rating, no rate card), and it
  then lists every row; Not now keeps every row TODO (no `LEFT_OUT_ALL`, no skip) and does not
  set `declined`, so only a new row asks a card again; a row left out at Start also stays TODO
  (no `LEFT_OUT`, no skip) and is listed again on the next card; the first card rings one
  `notify`, a replacing card rings none; `carry::to_rate` and `rating_in_flight` skip review
  items; `setup_card::connected` and `clone_waits` skip a review item until `opened` (Task 6c
  takes it from there).

- [ ] **Step 1: Write the failing tests:** `the_search_asks_a_reviews_start_card_with_no_rating`
  (no `Work::Rate`, rows have `tier: None`, `review: true`, `flow: review-request`);
  `a_reviews_start_card_rings_once`; `a_reviews_card_lists_no_draft_pr`;
  `not_now_keeps_review_rows_todo_and_a_new_pr_asks_again`;
  `not_now_asks_no_card_again_until_a_new_row`; `a_row_left_out_at_start_stays_todo`;
  `a_later_card_with_new_prs_replaces_the_open_one_quietly` (`GateStep::Asked { notify: false }`);
  `no_setup_read_and_no_clone_before_start`; `a_restart_sends_no_read_for_an_unstarted_item`;
  `a_new_request_with_no_new_commit_gets_a_row`; `an_item_waiting_on_its_author_after_a_push_gets_no_row`;
  `a_new_head_after_a_comment_gets_a_row`; `start_stores_the_head_the_request_and_the_card`;
  `the_note_counts_kept_and_by_rule_reads`; `a_read_by_rule_is_not_stored_before_start`;
  `the_note_names_each_repository_on_automatic` (two repositories, one Automatic);
  `the_note_names_the_repositories_that_then_merge`;
  `a_sprint_batch_keeps_todays_not_now` (a `Label` batch's later Not now still writes
  `LEFT_OUT_ALL`); `no_rate_card_for_27_review_items`; `no_worker_starts_for_a_review_item`.
  `run_batches.rs`: `a_reviews_batch_asks_its_start_card_through_serve`.
- [ ] **Step 2:** Run `--lib rules::tests::review_start`, `-E 'binary(run_batches)'`. Expected:
  FAIL (the new tests stop the binary).
- [ ] **Step 3:** Implement in `review_start.rs`; each touched file gets one call into it.
  Regenerate bindings (`StartRow.review`), update row 50, add the tsc arm.
- [ ] **Step 4:** Run Step 2's commands, `--lib rules::tests::start_card`,
  `--lib rules::tests::setup`, `--lib rules::tests::no_clone`, `--lib rules::tests::batch_end`,
  `--lib domain::dispatch`, `--lib protocol`, `--lib export_bindings`, `npm --prefix ui run
  check`. Expected: PASS.
- [ ] **Step 5:** fmt, clippy. Commit "Ask the Reviews start card when the search adds PRs".

### Task 6c: After Start: the clone, the Setup read and the setup card

**Files:**
- Create: `engine/src/domain/review_connect.rs`, `engine/src/domain/rules/tests/review_connect.rs`
- Modify: `engine/src/domain/review_items.rs` (an engine-only `RequestedReview.connect:
  Option<ConnectWait>`, `#[serde(default, skip_serializing_if)]`, `#[ts(skip)]`),
  `engine/src/domain/rules.rs` (routing lines from `clones_found`, the setup card's answer and
  `WorkOutcome::SetupRead` into `review_connect`), `engine/src/domain/setup_card.rs` (one call),
  `engine/src/domain/dispatch.rs` (one call)
- Test: `rules/tests/review_connect.rs`, `engine/tests/run_setup.rs`

**Interfaces:**
- Consumes: `review_start::opened`, the repository's Tie (`repo_setup::tied_machines`,
  `all_clones_on`), `Work::CloneRepo`, `Work::ReadSetup`, the setup card.
- Produces: `pub(crate) enum ConnectWait { Clone { machine: HostName }, Setup, SetupCard }` and
  `pub(crate) fn next(state, item) -> Option<Work>`: for an `opened` review item of a repository
  with no confirmed Setup, in this order: a clone on the tied machine (`Work::CloneRepo`, keyed
  by repository, not by issue), the Setup read, the setup card, the user's confirm. Each step's
  outcome moves `connect` on; a confirmed Setup clears it, and the quick read may then run
  (Task 8). A repository with a confirmed Setup and a clone skips all of it. Nothing of it runs
  for an item that is not `opened`. The read and the clone run on the Tie's machine.

- [ ] **Step 1: Write the failing tests:** `start_clones_then_reads_the_setup_then_asks_the_setup_card`;
  `a_confirmed_setup_with_a_clone_needs_nothing`; `the_clone_is_made_on_the_ties_machine`;
  `the_setup_card_asks_once_per_repository`; `no_classify_again_for_a_review_item`.
  `run_setup.rs`: `a_review_item_connects_its_repository_only_after_start`.
- [ ] **Step 2:** Run `--lib rules::tests::review_connect`, `-E 'binary(run_setup)'`. Expected:
  FAIL.
- [ ] **Step 3:** Implement in `review_connect.rs`.
- [ ] **Step 4:** Run Step 2's commands, `--lib rules::tests::setup`, `--lib rules::tests::no_clone`,
  `--lib domain::dispatch`. Expected: PASS.
- [ ] **Step 5:** fmt, clippy. Commit "Connect a review item's repository only after Start".

### Task 6b: The source card and the Reviews start card in the HUD (after Task 1's approval and 6a)

**Files:**
- Modify: `ui/src/model/sources.ts` (`SOURCE_CARDS`: "PRs that request my review", its preview,
  hidden while a Reviews batch is open), `ui/src/model/startCard.ts` (`rowView`: a `review`
  row is a read, not a Worker start; no tier, no machine, no flow chip), the start card
  component, `ui/src/transport/fixture.ts`, `fixtures/parity.json`, `ui/e2e/parity.spec.ts`
- Test: `src/model/sources.test.ts`, `src/model/startCard.test.ts`, the start card component's
  test

- [ ] **Step 1: Write the failing tests:** "the New batch lists PRs that request my review",
  "the source card is gone while a Reviews batch is open", "a review row counts as a read, not
  a start", "a review row shows no tier and no machine", "the note is shown above the rows".
- [ ] **Step 2:** Run the files. FAIL.
- [ ] **Step 3:** Implement from the existing start card parts.
- [ ] **Step 4:** `npm --prefix ui run check`; parity shots (desktop and phone), compared with
  the board. PASS.
- [ ] **Step 5:** Commit "Draw the Reviews source card and its start card".

### Task 8: The quick read: its rules (needs Task 2 Step 3)

**Files:**
- Create: `engine/src/domain/pr_ref.rs`, `engine/src/domain/rules/quick_read.rs`,
  `engine/src/domain/rules/tests/quick_read.rs`, `fixtures/change-kind-cases.json`
- Modify: `engine/src/domain/quick_read.rs` and `engine/src/domain/change_facts.rs` (behaviour),
  `engine/prompts/quick-read.md`, `engine/src/domain/rules.rs` (`Work::QuickRead`,
  `Work::ReadChanges`, `WorkOutcome::QuickRead`, `WorkOutcome::ChangesRead`, the exhaustive
  lists), `engine/src/work/queue.rs:255-275` and `engine/src/work/mod.rs:196-232` (the
  exhaustive `Work` matches), `rules/pause.rs`, `rules/usage_hold.rs` (`one_shot_call` true,
  `opens_step` true: it opens step V1), `engine/src/domain/log_purge.rs`
- Test: `quick_read.rs` tests, `change_facts.rs` tests, `rules/tests/quick_read.rs`

**Interfaces:**
- Consumes: `review_start::opened` (Task 6a), `review_connect` (Task 6c), `RequestedReview`
  (Task 3a), the flow's V1 model, Task 2 Step 3's facts (the signature shape, the
  `update-type:` lines, the security marker and its positive evidence).
- Produces, in `change_facts.rs`: `pub(crate) struct PrFiles { head: String, changed_files:
  u32, files: Vec<ChangedFile { path, additions, deletions, change_type }>, commits:
  Vec<PrCommit { message, signed_by_github_for: Option<String>, author_login: Option<String>
  }>, commits_complete: bool, body: String, labels: Vec<String> }`;
  `pub(crate) fn kind_of_path(path: &str, change_type) -> PathKind` (docs, tests, lock or
  manifest, other: the strict test of "Changes from the design", golden cases in
  `fixtures/change-kind-cases.json`); `pub(crate) fn change_facts(req: &RequestedReview, files:
  &PrFiles) -> ChangeFacts`: `files_complete` only when `files.len() == changed_files`;
  `bot_commits_only` only when every commit is signed by GitHub for the PR's trusted bot and
  `commits_complete`; `kind` bump when every path is in `LOCK_AND_MANIFEST_FILES`, docs or
  tests when every path is, else other; `major` from the signed commits' `update-type:` lines
  (none when a commit has none); `security` from Task 2's marker (none when it was not read,
  never `Some(false)` from an absent label). Change facts of an older head admit nothing.
  `Work::ReadChanges { item, head }` is sent by the reader for a review item whose `changes` is
  not at its head; it costs no tokens and runs before Start.
- In `quick_read.rs`: `pub(crate) struct PrInput { title, body, files: Vec<ChangedFile>,
  checks: CheckCounts, diff: Option<String>, cut: bool }`; `pub(crate) fn by_rule(req:
  &RequestedReview) -> Option<QuickRead>` (a trusted bot's PR whose `changes` at its head is a
  bump with `files_complete`, `bot_commits_only`, `major == Some(false)` and `security ==
  Some(false)`: summary from the title, risk low, Approve; a major or security bump gets a
  model read; none otherwise); `pub(crate) fn quick_read_call(model: &ModelChoice, bounds:
  Bounds) -> AgentCall` (`QUICK_READ_BUDGET`, read-only tools, `--json-schema` with plain
  enums); `pub(crate) fn quick_read_prompt(input: &PrInput, fence: FenceId) -> String` (first
  line `Read this pull request for a reviewer: <repo>#<n>`, data fenced, through the V1 full
  prompt; a cut diff says "the diff is cut at the size cap");
  `pub(crate) fn read_of(answer: &Value, head: &str, over_cap: bool, now) -> Result<QuickRead,
  String>`; `pub(crate) fn kept(item: &Item) -> bool` (a read at the item's current head with
  no `error`).
- `pr_ref::fetch_argv(n: u32, base: &str) -> Vec<String>`
  (`+refs/pull/<n>/head:refs/remotes/origin/pr/<n>` and `+refs/heads/<base>:refs/remotes/origin/<base>`)
  and `pr_ref::diff_argv(base: &str, head_oid: &str) -> Vec<String>` (merge base of
  `origin/<base>` and the oid, never the ref name).
- `Work::QuickRead { item: ItemId, head: String }`: sent for each `opened` review item with no
  kept read and no read by rule, a confirmed Setup and a clone on a tied machine (on the Tie's
  machine). While it runs `ItemView.review.reading` is true (the HUD's `TODO · READING`). At
  Start a read by rule is stored with no work. `WorkOutcome::QuickRead { item, outcome:
  Result<QuickRead, String> }`: a read for an older head is dropped; a failure stores a read
  with `error` and no `proposed`, writes `quick read failed: <reason>`, keeps the row out of the
  lane (Task 13) and still asks a Review card (Task 11).

- [ ] **Step 1: Write the failing tests.** `change_facts.rs`: `a_lock_only_change_is_a_bump`;
  `a_short_file_list_is_not_complete`; `a_persons_commit_is_not_bot_commits_only`;
  `a_commit_with_a_forged_bot_author_is_not_the_bots`; `an_edited_title_does_not_change_the_bump_kind`;
  `a_grouped_bump_reads_its_kind_from_the_commit_lines`; `an_unread_security_state_is_none`;
  `a_missing_security_label_is_not_read_as_no_security_fix`;
  `change_facts_for_an_older_head_trust_nothing`; `requirements_txt_is_not_docs`;
  `a_code_file_under_docs_is_not_docs`; `an_agent_instruction_file_is_not_docs`;
  `an_action_under_a_test_folder_is_not_tests`; `a_rename_into_docs_is_not_docs_only`;
  `the_change_kind_cases_hold` (the golden file).
  `quick_read.rs`: `a_dependabot_lock_bump_is_read_by_rule`;
  `a_dependabot_pr_with_a_persons_commit_is_not_read_by_rule`;
  `a_teammates_lock_bump_is_not_read_by_rule`; `a_bump_that_touches_source_is_not_read_by_rule`;
  `a_bump_with_an_unread_kind_is_not_read_by_rule`; `a_major_bump_gets_a_model_read`;
  `a_security_bump_gets_a_model_read`; `an_incomplete_file_list_is_not_read_by_rule`;
  `another_bots_pr_gets_a_model_read`;
  `a_diff_over_the_cap_gets_a_read_on_the_cut_diff` (`over_cap: true`, the prompt says so);
  `the_schema_has_plain_enums`; `the_prompts_first_line_names_the_pr`;
  `the_diff_is_taken_at_the_head_oid`. `rules/tests/quick_read.rs`:
  `a_new_head_reads_its_change_facts_before_start` (no token); `start_sends_one_quick_read_per_review_item`;
  `the_read_runs_on_the_ties_machine`; `a_read_by_rule_sends_no_call`; `a_kept_read_sends_no_call`;
  `a_moved_head_reads_again_only_at_the_next_start` (no `Work::QuickRead` by itself);
  `a_quick_read_waits_for_the_setup_and_the_clone`; `the_pause_holds_a_quick_read`;
  `the_usage_hold_holds_a_quick_read`; `a_read_for_an_older_head_is_dropped`;
  `a_failed_read_is_stored_with_its_error`.
- [ ] **Step 2:** Run `--lib quick_read`, `--lib change_facts`, `--lib rules::tests::quick_read`.
  Expected: FAIL.
- [ ] **Step 3:** Implement; rule on `Work::QuickRead` and `Work::ReadChanges` in every match
  the compiler names, `queue.rs` and `work/mod.rs` included.
- [ ] **Step 4:** Run Step 2's commands, `--lib rules::tests::pause`,
  `--lib rules::tests::poll_and_caps`, `--lib usage_hold`, `--lib rules::tests::review_start`,
  `--lib work::queue`. Expected: PASS.
- [ ] **Step 5:** fmt, clippy. Commit "Decide the change facts and the quick read of a review
  item".

### Task 9: The quick read and the change facts: their runs

**Files:**
- Create: `engine/src/work/quick_read.rs`, `engine/tests/quick_read.rs`,
  `engine/src/github/queries/review_pr_input.graphql`
- Modify: `engine/src/work/mod.rs` (`WorkCommand::QuickRead`, `WorkCommand::ReadChanges`),
  `engine/src/work/executor.rs` (spawn inside `places.call(host, items)`, dedupe as
  `:673-700`), `engine/src/stdio/actor.rs` (order, guard test), `engine/src/github/reviews.rs`
  (`pr_files`: `headRefOid`, `changedFiles`, `files(first: 100)` with `changeType`,
  `commits(first: 100)` with their message, signature and authors, body, labels; `pr_input`:
  the same plus title and checks), `testkit/src/bin/fake-claude.rs` (`mod quick_read`, branch
  before the rating fallback, module doc), `testkit/src/github.rs`,
  `testkit/src/github/state/pulls.rs` (files, commits with a signature), `fixtures/github-reviews/`
  (the scenario's folder), `fixtures/claude-reviews/`
- Test: `engine/tests/quick_read.rs`, `cargo nextest run -p testkit`

**Interfaces:**
- Consumes: Task 8's `PrFiles`, `PrInput`, `quick_read_call`, `quick_read_prompt`, `read_of`,
  `pr_ref`.
- Produces: `pub(crate) async fn quick_read(hosts, github, order: QuickReadOrder) -> WorkOutcome`;
  `QuickReadOrder { item, repo, n, head, base, host: HostName, call: AgentCall, fence }`. It
  reads `pr_input` (its `headRefOid` must be `order.head`, else the outcome is "head moved"),
  fetches `pr_ref::fetch_argv` in the clone (hardened git, no hook), checks that
  `refs/remotes/origin/pr/<n>` is `order.head` (else "head moved"), reads the diff with
  `diff_argv(base, head)`, cuts it at `QUICK_READ_DIFF_CAP` (and then says so in the input),
  calls `rate::run_print` (2 tries, `HOST_LOSSES` 3, a cost-cap stop ends at once), and holds
  one model place. It runs under `--write-guard` (it writes nothing). `read_changes` reads
  `pr_files` with no model call and no place.

- [ ] **Step 1: Write the failing tests** in `engine/tests/quick_read.rs` (real helper,
  fake-claude): `a_quick_read_sends_the_diff_fenced_and_parses_the_answer` (the fake's log shows
  `--json-schema` and the first prompt line); `a_quick_read_holds_a_model_place`;
  `a_cost_cap_stop_ends_at_once`; `a_lost_host_is_tried_three_times`;
  `a_read_by_rule_calls_no_claude` (the fake's log is empty);
  `an_over_cap_diff_is_read_cut_at_the_cap` (the fake's prompt holds at most the cap and the
  cut line); `a_head_that_moved_before_the_fetch_reads_nothing`;
  `the_change_facts_read_lists_files_and_signed_commits`. testkit:
  `fake_claude_answers_a_quick_read_in_each_mode`.
- [ ] **Step 2:** `cargo build -p testkit --bins`; run `-E 'binary(quick_read)'`,
  `cargo nextest run -p testkit`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run Step 2's commands, `--lib work::queue`, `-E 'binary(run_rate)'` (the rating
  fallback still answers). Expected: PASS.
- [ ] **Step 5:** fmt, clippy. Commit "Run the quick read in a model place".

### Task 10: The review write (needs Task 2 Step 1)

**Files:**
- Create: `engine/src/github/queries/add_pull_request_review.graphql`,
  `fixtures/github/add-pull-request-review.graphql.json` (if the fake serves it from a fixture,
  else none)
- Modify: `engine/src/domain/review_write.rs` (the send path's rules: `pending_send`, the head
  check at the `ReadPr` outcome, the outcomes), `engine/src/github/pr.rs`
  (`add_pull_request_review`), `engine/src/work/writes.rs` (`submit_review`: one try, no
  `patiently`), `engine/src/work/poll.rs` (`PollWork::SubmitReview`),
  `engine/src/work/queue.rs:267`, `engine/src/work/mod.rs:204`, `engine/src/domain/rules.rs`
  (`Work::SubmitReview`, `WorkOutcome::ReviewSent`, the `ReadPr` outcome's routing line),
  `rules/pause.rs` (`Work::SubmitReview` held), `testkit/src/github/state.rs` (handler, recorded
  in `FakeGithub::mutations`, a review on `latestReviews` at its commit; a mode that applies
  the review and drops the answer), `testkit/src/github/state/pulls.rs`, `testkit/src/github.rs`
  (row)
- Test: `review_write.rs` tests, `rules/tests/review_write.rs`, `engine/tests/github.rs`,
  `engine/tests/run_poll.rs`, testkit tests

**Interfaces:**
- Consumes: `ReviewEvent`, `ReviewThread`, `PendingSend` (Task 3a); `MyReview` (Task 4).
- Produces: `pub async fn add_pull_request_review(client, pr: &PrNodeId, commit: &str, event:
  ReviewEvent, body: &str, threads: &[ReviewThread]) -> Result<WriteOutcome, ReadError>`
  (applied when `pullRequestReview.state` is the event's state; it reads
  `pullRequestReview { state commit { oid } }`; doc line: the guard sends nothing);
  `writes::submit_review` reads `headRefOid` right before the one try and refuses an Approve
  whose commit is not the head (`HEAD_MOVED: "head moved after the read: not approved"`); a
  `ReadError::Wait` before the request left (a rate-limit wait) waits and reads the head again;
  a lost answer after the request left is `SendLost` and sends nothing more.
  `Work::SubmitReview { item: ItemId, key: PrKey, pr: PrNodeId, commit: String, event:
  ReviewEvent, body: String, threads: Vec<ReviewThread> }`; `WorkOutcome::ReviewSent { item,
  commit, event, result: Result<WriteOutcome, SendError> }`.
- `pub(crate) fn ask_send(item, send: PendingSend) -> Vec<Work>`: stores `pending_send`
  (`Confirmed`) and sends `Work::ReadPr`. `pub(crate) fn at_read(item, facts) -> Option<Work>`:
  at the `ReadPr` outcome, a `Confirmed` send at the read head becomes `SubmitReview` with
  `facts.id`, phase `Sending`, and the line `approving PR #<n> at <head12>` (or `asking for
  changes on`, `commenting on`); a moved head clears it with the line, no verdict, the item back
  to TODO.
- On `Sent`: `verdict = Some(SentVerdict { event, commit, at, on_github: false })`, an Approve
  sets `approved_head` only when the answer's commit is the head; else the line `GitHub put the
  approval on <commit12>: nothing merges`. History line `approved PR #<n> at <head12>` (or
  `asked for changes on`, `commented on`). On `Guarded`: `would approve PR #<n> at <head12>`
  once per head and event, and no verdict: the card is asked again on the next run, never sent
  by itself. On `HEAD_MOVED`: the line, no verdict, the item back to TODO. On an error: `could
  not send the review: <GitHub's first error>`, no verdict. On `SendLost`: the line `the answer
  of GitHub was lost: the next read decides`, and the next PR read's `my_review` decides. Every
  outcome clears `pending_send`.
- After a restart with `pending_send` in `Sending`: one complete PR read decides (a review of
  the user at that commit becomes the verdict; none asks the card or the lane row again with
  the user's text kept). In `Confirmed`: the `ReadPr` is sent again (nothing went out). Task 2
  Step 1's fact is recorded in the brief.

- [ ] **Step 1: Write the failing tests.** `review_write.rs`:
  `a_review_the_guard_held_is_not_sent_when_the_guard_lifts`; `a_send_in_flight_at_a_restart_is_not_sent_again`;
  `every_outcome_clears_the_pending_send`. `rules/tests/review_write.rs`:
  `a_send_lost_at_a_restart_asks_the_card_again_with_its_text`;
  `a_review_sent_before_a_crash_is_recorded_from_githubs_read`;
  `a_change_request_in_flight_at_a_restart_is_not_sent_again`;
  `a_guarded_lane_confirm_is_not_sent_at_the_next_run_without_the_guard`;
  `the_pause_holds_a_review_send`; `a_dismissed_approval_of_yours_merges_nothing`;
  `an_approval_that_landed_after_a_push_is_told_and_merges_nothing`.
  `github.rs`: `an_approval_carries_the_commit_it_read` (the fake records `commitOID`);
  `an_approve_on_a_moved_head_is_refused`; `a_review_carries_its_threads_with_line_and_side`;
  `the_write_guard_sends_no_review`; `a_review_whose_answer_was_lost_is_not_sent_again`;
  `the_head_is_read_again_after_a_rate_limit_wait`. `run_poll.rs`:
  `a_submitted_review_records_its_verdict`; `a_guarded_review_is_a_would_line_once_per_head`.
- [ ] **Step 2:** Run `--lib review_write`, `--lib rules::tests::review_write`,
  `-E 'binary(github)'`, `-E 'binary(run_poll)'`, `cargo nextest run -p testkit`. Expected: FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run Step 2's commands, `--lib rules::tests::pr_reads`, `--lib rules::tests::pause`.
  Expected: PASS.
- [ ] **Step 5:** fmt, clippy. Commit "Send a review once, tied to the commit Jarvis read".

### Task 11: The Review card (engine)

**Files:**
- Create: `engine/src/domain/review_card.rs`, `engine/src/domain/rules/review_card.rs`,
  `engine/src/domain/rules/tests/review_card.rs`, `fixtures/samples/question-review.json`,
  `fixtures/samples/inbox-review-answer.json`
- Modify: `engine/src/domain/question.rs` (`Question::Review`, the `impl Question` arms),
  `engine/src/domain/pr_facts.rs` (`CheckCounts` derives `Deserialize` and `TS`),
  `engine/src/domain/ids.rs` (`QuestionId::of_review(item, head12)`), `engine/src/domain/inbox.rs`
  (`InboxDoc::ReviewAnswer`), `engine/src/domain/slice.rs`, `engine/src/domain/answers.rs` (one
  routing branch before the Worker's-question branch), `engine/src/stdio/actor.rs` (one
  `.or_else` line: `review_card::answer_refusal`), `engine/src/protocol/event.rs`
  (`ItemView.review: Option<ReviewItemView { reading, waits_for, draft_stale, head_in_fork }>`),
  `engine/src/protocol/gate.rs` (admit `reviewAnswer` from a remote device, with a test),
  `engine/src/protocol/engine_only_tests.rs`, protocol row 50's hash, the smallest UI arm for
  tsc (`ui/src/model/questionCard.ts:403-426`: a `review` arm), `docs/hud-contract.md`
  (Question and inbox tables), `.claude/skills/jarvis-app/SKILL.md` (Question kinds, Inbox doc
  kinds, glossary: Review card)
- Test: `review_card.rs` tests, `rules/tests/review_card.rs`, `-E 'binary(samples)'`,
  `-E 'binary(run_actor)'`

**Interfaces:**
- Consumes: `QuickRead` (Task 8), `review_write::ask_send` (Task 10), `is_trusted_bot` (Task 5),
  `review_start::opened` (Task 6a).
- Produces: `Question::Review { item: ItemId, repo: RepoName, head: String, author: String,
  size: PrSize { files, additions, deletions }, checks: CheckCounts, read: Option<QuickRead>,
  answers: Vec<ReviewAnswer>, proposed: Option<ReviewAnswer>, asked_at: Timestamp }` (no draft
  copy: the deep review's draft lives on the item, `requestedReview.deep`);
  `ReviewAnswer { Send(ReviewEvent), TakeOver }` (wire `approve`, `requestChanges`, `comment`,
  `takeOver`); `InboxDoc::ReviewAnswer { question, question_asked_at, answer: ReviewAnswer,
  body: Option<String>, threads: Vec<ReviewThread>, at, done_at, note }`.
- `pub(crate) fn card(item: &Item, facts: &PrFacts) -> Question` (id `review-<item>-<head12>`;
  `answers` holds `TakeOver` only for `is_trusted_bot`; `proposed` the read's, none for a failed
  read); `pub(crate) fn is_card(id, q) -> bool`; `pub(crate) fn answer_refusal(state, inbox,
  doc) -> Option<String>` (the actor's chain, `invalid`): RequestChanges and Comment with an
  empty body; TakeOver on a PR that is not a trusted bot's (`TAKE_OVER_REFUSED`, the card
  stays); TakeOver before Task 18a ("not yet"); an answer to a card that is no longer open, or
  a second answer while a send of the item is pending. `pub(crate) fn take(doc, card, item) ->
  Vec<Work>`: each send goes through `review_write::ask_send` (no `SubmitReview` from the
  answer: the read at the send gives the node id and the head); TakeOver is handed to Task
  18a's `take_over::take`.
- Asked for each `opened` review item with a read (or a failed read) at its head, not in the
  fast lane (Task 13 adds the lane test), on Ask me or for a held row, and no card open. **A
  moved head closes an open card** and the item goes back to TODO for the next start card,
  **except** the card of an item with a deep review's draft (`deep.draft`): it stays, marked
  stale, and its draft can still be sent (design §5.7, user; Task 17c). After RequestChanges
  the item waits (`ItemView.review.waits_for: Some(author)`); a new card comes only with a new
  request (Task 3c's transition), at the next start card's read. After Comment or Approve the
  item has no card until a new request or a new head, at the next start card (Task 6a's rows).
- **Skip** of a review item is the existing `skip` command (`CommandType::Skip`): it ends the
  item skipped with no write, and the HUD offers it on the Review card and the desk row. A
  skipped item stays skipped while the search lists it: a new request asks nothing for it.

- [ ] **Step 1: Write the failing tests.** `review_card.rs`: `the_card_is_the_huds_sample`
  (built card equals `question-review.json`); `take_over_is_offered_only_on_dependabot`;
  `a_failed_read_proposes_nothing`; `a_non_blocking_read_proposes_comment`.
  `rules/tests/review_card.rs`:
  `a_read_review_item_asks_one_review_card`; `an_unstarted_item_asks_no_card`;
  `approve_reads_the_pr_then_sends_at_the_read_head`;
  `a_moved_head_closes_the_open_card`; `a_moved_head_keeps_the_card_of_an_item_with_a_draft`;
  `after_request_changes_the_item_waits_for_the_author`;
  `a_new_request_after_changes_asks_a_new_card_at_the_next_start`; `a_failed_read_still_asks_a_card`;
  `a_new_head_alone_after_changes_asks_no_card`; `after_a_comment_a_new_head_asks_at_the_next_start`;
  `skip_ends_a_review_item_with_no_write`;
  `a_skipped_review_item_stays_skipped_while_the_search_lists_it`.
  `run_actor.rs`: `the_engine_refuses_take_over_on_a_teammates_pr`; `request_changes_needs_text`;
  `a_second_answer_to_a_review_card_sends_nothing`. `gate.rs`:
  `a_remote_device_may_answer_a_review_card`.
- [ ] **Step 2:** Run `--lib review_card`, `--lib rules::tests::review_card`, `--lib protocol`,
  `-E 'binary(samples)'`, `-E 'binary(run_actor)'`, `node --test fixtures/fixtures.test.js`.
  Expected: FAIL.
- [ ] **Step 3:** Implement; regenerate bindings; update row 50; add the tsc arm.
- [ ] **Step 4:** Run Step 2's commands, `--lib export_bindings`, `--lib domain::answers`,
  `-E 'binary(run_answers)'`, `npm --prefix ui run check`. Expected: PASS.
- [ ] **Step 5:** fmt, clippy. Commit "Ask a Review card for each PR that needs the user".

### Task 12: The Review card in the HUD (after Task 1's approval)

**Files:**
- Create: `ui/src/model/reviewCard.ts` (+ test), `ui/src/components/ReviewCard.tsx` (+ test)
- Modify: `ui/src/model/ask.ts` (`AskKind` `review`, `AskWord` `REVIEW?`, `ASK_WORDS`,
  `URGENCY`, `askKind`), `ui/src/model/cell.ts` (`CellSub` `READING`, `DEEP REVIEW`, `CellWord`
  `REVIEW?`, `GROUPS`, phone words; read from `ItemView.review`), `ui/src/model/questionCard.ts`,
  `ui/src/model/questionQueue.ts` (the focus queue takes `review` questions; a review card shows
  only under the Reviews chip, not under All and not under another chip),
  `ui/src/model/batches.ts` (`inHive`: no cell for a review item that is not taken over),
  `ui/src/model/hud.ts` (rule file list), `ui/src/components/QuestionCard.tsx`,
  `ui/src/components/ui/Card.tsx`, `ui/src/components/ui/questionFrame.ts`, `ui/src/index.css`
  (`--color-state-review`, `-tint`, `-edge`), `ui/src/transport/fixture.ts`, `fixtures/parity.json`,
  `ui/e2e/parity.spec.ts`
- Test: the files above' tests, `src/model/cell.test.ts`, `src/model/questionQueue.test.ts`,
  `src/model/batches.test.ts`

**Interfaces:**
- Consumes: `Question` `kind: "review"`, `InboxDoc` `kind: "reviewAnswer"`, `ItemView.review`
  (generated types).
- Produces: `reviewCard(question, item): ReviewCardView` (head "REVIEW? <k> of <n> · PR #<n>",
  author, size, checks, read lines, answers with the proposed one `primary`, links: See the diff
  opens `https://github.com/<repo>/pull/<n>/files`, Open the PR opens the PR);
  `ReviewCard` built from `Card` parts and `Button` with `data-action=answer data-question
  data-option`, a `TextArea` for RequestChanges and Comment filled from `read.draft`; on the
  phone the proposed answer, MORE ANSWERS, See the diff, Deep review and Skip for now. Skip (a
  `skip` command, which ends the item with no write) is a quiet button apart from the answers.
  The Deep review button is drawn here and wired in Task 19b.

- [ ] **Step 1: Write the failing tests:** `reviewCard.test.ts` "the proposed answer is primary",
  "a failed read has no primary answer", "take over shows only when the engine offers it", "see
  the diff opens the PR's files"; `ReviewCard.test.tsx` "request changes opens the text field
  with the read's draft", "skip for now sends nothing", "skip sends the skip command", "the
  phone shows more answers";
  `questionQueue.test.ts` "a review card is in the focus queue", "a review card does not pass
  the Sprint chip", "a review card does not pass the All chip"; `cell.test.ts` "a reading review
  item reads TODO · READING", "a review item with a card reads REVIEW?", "a deep review reads
  WORKING · DEEP REVIEW", "after a change request it reads WAITING FOR · @login", "after an
  approval it reads the followed PR's words (WAITING FOR · CI, MERGE?, MERGED)";
  `batches.test.ts` "a review item has no hive cell".
- [ ] **Step 2:** Run `(cd ui && npx vitest run <those files>)`. Expected: FAIL.
- [ ] **Step 3:** Implement. Add missing primitives in `components/ui` first, with a test and a
  README line.
- [ ] **Step 4:** Run Step 2's command, `npm --prefix ui run check`, `(cd ui && npx playwright test
  e2e/parity.spec.ts)`; compare the 1440×900 and 390×844 shots with the board. Expected: PASS.
- [ ] **Step 5:** Commit "Draw the Review card".

### Task 13: The fast lane (engine; needs Task 2 Step 3's security fact)

**Files:**
- Create: `engine/src/domain/fast_lane.rs`, `engine/src/domain/rules/tests/fast_lane.rs`
- Modify: `engine/src/domain/review_card.rs` (no card for a lane row),
  `engine/src/domain/inbox.rs` (`CommandType::OutOfLane`), `engine/src/domain/commands.rs`,
  `engine/src/protocol/gate.rs` (a remote device may send `outOfLane`, with a test),
  `engine/src/protocol/event.rs` (`ReviewItemView.lane`), protocol row 50, the tsc arm,
  `fixtures/samples/inbox-command-out-of-lane.json`,
  `.claude/skills/jarvis-app/SKILL.md` (command types, glossary: fast lane), `docs/hud-contract.md`
- Test: `fast_lane.rs` tests, `rules/tests/fast_lane.rs`, `--lib protocol`

**Interfaces:**
- Consumes: `QuickRead`, `ChangeFacts` (Task 8), `PrFacts.checks` (`CheckCounts`),
  `review_start::opened` (Task 6a), Task 2 Step 3's security fact.
- Produces: `pub enum LaneHold { NotABumpOrDocsOrTests, ChecksNotGreen, MajorBump, SecurityFix,
  OverSizeCap, ReadSaysRisk, TakenOutByYou }` with `fn words(self) -> &'static str` (the design's
  closed list, §5.4, verbatim: "not a bump and not docs or tests only", "checks not green",
  "major-version bump", "security fix", "over the size cap", "the read says risk is not low",
  "taken out by you"; a failed read's word is open for the maintainer, see the end; until the
  ruling it holds as "the read says risk is not low"); `pub(crate) fn lane(item: &Item, facts:
  &PrFacts) -> Result<(), LaneHold>`. A row that is not `opened` is on neither part of the desk
  and `lane` is not asked. Facts admit: `changes` at the head with `files_complete`; a trusted
  bot's bump (with `bot_commits_only`, `major == Some(false)`, `security == Some(false)`), or
  docs or tests only under `LANE_SIZE_CAP`; green checks (every check completed and passed;
  none set or none ran is not green); a head in the same repository (`head_in_fork ==
  Some(false)`; a fork head or an unread fork state holds as "not a bump and not docs or tests
  only", proposal for the maintainer); and a quick read at the head with no `error`, risk low and
  `proposed == Some(Approve)`. A row with an earlier verdict of the user (a RequestChanges or a
  Comment) never enters the lane: it gets its card. A bump with `major` or `security` none holds
  as "not a bump and not docs or tests only". The read and the user only take out.
  `ReviewItemView.lane: Option<LaneView { in_lane: bool, hold: Option<LaneHold>,
  approves_by_itself: bool }>` (`approves_by_itself`: the row's repository has Send review on
  Automatic and its `started.automatic` is true). `outOfLane` sets
  `requested_review.lane_out_by_you` (no undo in v1).

- [ ] **Step 1: Write the failing tests:** `a_green_dependabot_lock_bump_enters_the_lane`;
  `a_docs_only_pr_under_the_cap_enters_the_lane`; `a_tests_only_pr_over_300_lines_is_held`;
  `an_incomplete_file_list_is_held`; `a_dependabot_pr_with_a_persons_commit_is_held`;
  `no_checks_is_not_green`; `running_checks_are_not_green`; `a_major_bump_is_held`
  (`update-type: version-update:semver-major` in the signed commit);
  `a_bump_with_an_unread_kind_is_held`; `a_security_fix_is_held`;
  `an_unread_security_state_is_held`; `a_risky_read_takes_a_row_out`;
  `a_row_with_no_read_at_its_head_is_not_in_the_lane`; `a_failed_read_takes_a_row_out`;
  `a_read_that_proposes_changes_takes_a_row_out`; `an_unstarted_row_is_on_no_part_of_the_desk`;
  `a_pr_you_asked_changes_on_never_enters_the_lane`; `a_fork_head_never_enters_the_lane`;
  `an_over_cap_read_holds_the_row`;
  `a_low_read_cannot_put_a_source_change_in` (Review Focus 7); `out_of_lane_holds_the_row_with_its_reason`;
  `a_lane_row_gets_no_review_card`; `a_held_row_gets_a_review_card_with_its_reason`;
  `the_view_says_which_rows_approve_by_themselves` (two repositories). `gate.rs`:
  `a_remote_device_may_take_a_row_out_of_the_lane`.
- [ ] **Step 2:** Run `--lib fast_lane`, `--lib rules::tests::fast_lane`. Expected: FAIL.
- [ ] **Step 3:** Implement; regenerate bindings; update row 50; add the tsc arm.
- [ ] **Step 4:** Run Step 2's commands, `--lib rules::tests::review_card`, `--lib protocol`,
  `--lib export_bindings`, `-E 'binary(samples)'`, `npm --prefix ui run check`. Expected: PASS.
- [ ] **Step 5:** fmt, clippy. Commit "Put a review item in the fast lane by facts only".

### Task 14: The desk (HUD; after Task 1's approval)

**Files:**
- Create: `ui/src/model/desk.ts` (+ test), `ui/src/components/Desk.tsx` (+ test),
  `ui/src/components/OpenCardsOn.tsx` (+ test)
- Modify: `ui/src/components/App.tsx` (the Reviews chip draws the desk in the hive and reactor
  columns; NEEDS YOU stays), `ui/src/model/questionColumn.ts` (the other batches with open
  cards), `ui/src/model/questionQueue.ts` (the count of Review cards under another chip),
  `ui/src/model/hud.ts`, `ui/src/transport/fixture.ts`, `fixtures/parity.json`,
  `ui/e2e/parity.spec.ts`
- Test: those tests, `src/components/App.test.tsx`, `src/model/questionQueue.test.ts`

**Interfaces:**
- Produces: `desk(items, questions, batch): DeskView { head: string | null /* "Reading 26 of 27"
  while reads run */, lane: DeskRow[], oneAtATime: DeskRow[] /* oldest first by the PR's
  `createdAt`, gold hold reason */, answered: DeskRow[] /* the rows after an answer and the
  taken-over rows, each with its cell words; the board of Task 1 decides the third part's
  name and place, see the end */ }`. A row that Start did not list is in none of the three
  parts: it waits as a row of the start card.
  Each row has Skip (the `skip` command). `openCardsOn(questions, selectedBatch): { batch:
  string; count: number }[]` (on the desk
  it names the other batches; under another chip it names Reviews and its count of Review
  cards); keys: arrows move, Space sends `outOfLane` for a lane row, Enter presses the focused
  button; no letter key; a row press moves the NEEDS YOU focus to its card; each lane row has a
  "Not in the lane" button that sends `outOfLane`. APPROVE n counts only the lane rows whose
  `approves_by_itself` is false, and shows only when that count is above zero (Task 16 wires it).

- [ ] **Step 1: Write the failing tests:** `desk.test.ts` "the head shows only while reads run",
  "held rows are oldest first with their reason", "approve n counts only the ask me rows",
  "an unstarted row is in no part", "an answered row shows its words (WAITING FOR · @login,
  WAITING FOR · CI, MERGE?, MERGED)", "a deep review row reads WORKING · DEEP REVIEW", "a
  taken-over row reads WORKING · FIXING";
  `Desk.test.tsx` "space takes a row out of the lane", "not in the lane takes a row out", "no
  letter key sends anything", "a row press focuses its card", "skip on a row sends the skip
  command"; `OpenCardsOn.test.tsx` "names the
  other batches with open cards", "under the Sprint chip it counts the Review cards".
- [ ] **Step 2:** Run `(cd ui && npx vitest run <those files>)`. Expected: FAIL.
- [ ] **Step 3:** Implement from `Card`, `Button`, `FilterBar` primitives.
- [ ] **Step 4:** `npm --prefix ui run check`; parity shots, compared with the board. PASS.
- [ ] **Step 5:** Commit "Draw the Reviews chip as the desk".

### Task 15: The batch approval and the Send review step on Automatic (engine; needs Task 2 Step 1)

**Files:**
- Create: `engine/src/domain/lane_approval.rs`, `engine/src/domain/rules/tests/lane_approval.rs`,
  `fixtures/samples/question-choice-lane.json`
- Modify: `engine/src/domain/question.rs` (`Choice.lane: Option<LaneFacts>`),
  `engine/src/domain/inbox.rs` (`batchSettings.approveLane`), `engine/src/domain/rules/views.rs`
  (take it), `engine/src/domain/answers.rs` (one routing branch; the confirm card takes no free
  answer and no clarify, as the Failure card), `engine/src/domain/batch_view.rs`
  (`owner_of_question`: strip `-approve` as `-rate`), `engine/src/domain/review_start.rs`
  (`note(.., automatic_in, merges_in)`), `engine/src/protocol/gate.rs` (a remote device may send
  `approveLane` and answer the confirm card, with a test), protocol row 50, the tsc arm,
  `docs/hud-contract.md`
- Test: `lane_approval.rs` tests, `rules/tests/lane_approval.rs`, `--lib batch_view`,
  `engine/tests/run_poll.rs`

**Interfaces:**
- Consumes: `fast_lane::lane`, `review_write::ask_send` and `at_read` (Task 10),
  `WorkOutcome::ReviewSent`, `review_start::opened`.
- Produces: `LaneFacts { rows: Vec<LaneRow { item, repo, n, title, head }>, line: String }`;
  `pub(crate) fn ask(batch, items, facts) -> Option<Question>` (id `<batch>-approve-<k>`,
  options `"Back"`, `"Confirm <n>"`, the set fixed at the ask, only the rows whose repository is
  on Ask me; none while a confirm card of the batch is open; line e.g. "7 approvals with no text
  go to GitHub, in 5 repositories, each for the commit Jarvis read. Then the 3 bot PRs in
  web-app and engine-core merge by their Merge step.", the second sentence naming each
  repository whose Merge step is Automatic and the count of trusted bots' rows in it);
  `pub(crate) fn confirm(card, items) -> Vec<Work>`: for each row still in the set,
  `review_write::ask_send` with an Approve, no body and `lane: true`. At each read's outcome,
  `pub(crate) fn after_read(item, facts) -> Result<Work, LaneDrop>`: a moved head drops the row
  (line `head moved after the read: not approved`, back to TODO); `fast_lane::lane` is run
  again, so checks no longer green drop it to ONE AT A TIME (`checks not green`) and a row taken
  out after the ask drops with its reason; else `SubmitReview { event: Approve }` at the read
  head. A row that enters the lane after the ask is not in the set: it waits for the next
  APPROVE n. `LaneDrop { item, reason }`. The card's result line "5 approved, 2 failed" with
  each failed row kept in the lane with its reason. Back, a dismiss and a free answer approve
  nothing. A restart follows Task 10's `pending_send` rule.
- Send review on Automatic (per repository): each lane row of that repository whose
  `started.automatic` is true is approved when its read ends (no card), through the same
  `ask_send` and `after_read`, one history line each; the start card's note names those
  repositories (and those whose Merge step then merges). A switch to Automatic after a Start
  approves no row of that Start. Rows of an Ask me repository still wait for APPROVE n. The
  pause holds an Automatic approval.

- [ ] **Step 1: Write the failing tests:** `approve_lane_asks_one_confirm_card_listing_every_row`
  (no "more"); `the_confirm_card_belongs_to_its_batch` (`owner_of_question`); `back_sends_nothing`;
  `a_dismiss_of_the_confirm_card_approves_nothing`; `a_free_answer_to_the_confirm_card_approves_nothing`;
  `a_second_approve_lane_asks_no_second_card`;
  `a_row_whose_head_moved_is_not_approved` (Review Focus 4);
  `a_row_whose_checks_turned_red_goes_to_one_at_a_time`; `a_row_taken_out_after_the_ask_is_not_approved`;
  `a_row_that_enters_after_the_ask_is_not_in_the_set`;
  `a_partial_failure_keeps_failed_rows_in_the_lane`;
  `a_restart_between_confirm_and_the_read_sends_once`; `on_automatic_a_lane_row_is_approved_when_its_read_ends`;
  `on_automatic_nothing_is_approved_before_start`; `on_automatic_a_failed_read_approves_nothing`;
  `on_automatic_a_moved_head_is_not_approved`; `a_switch_to_automatic_approves_no_row_of_an_earlier_start`;
  `on_automatic_a_failed_approval_is_not_sent_again_by_itself`;
  `the_pause_holds_an_automatic_lane_approval`;
  `automatic_in_one_repository_leaves_the_other_on_the_card`
  (two repositories); `on_automatic_the_start_card_says_so`; `on_automatic_a_held_row_still_asks_its_card`;
  `the_confirm_line_names_the_bot_prs_that_then_merge`; `the_card_is_the_huds_sample`. `gate.rs`:
  `a_remote_device_may_approve_the_lane`. `run_poll.rs`:
  `confirm_sends_one_approval_per_row_at_its_read_commit`.
- [ ] **Step 2:** Run `--lib lane_approval`, `--lib rules::tests::lane_approval`, `--lib batch_view`,
  `-E 'binary(run_poll)'`. Expected: FAIL.
- [ ] **Step 3:** Implement; regenerate bindings; update row 50; add the tsc arm.
- [ ] **Step 4:** Run Step 2's commands, `--lib protocol`, `--lib export_bindings`,
  `-E 'binary(samples)'`, `npm --prefix ui run check`. PASS.
- [ ] **Step 5:** fmt, clippy. Commit "Approve the fast lane after one confirm".

### Task 16: The lane head and the confirm card (HUD; after Task 1's approval)

**Files:**
- Create: `ui/src/model/laneCard.ts` (+ test), `ui/src/components/LaneCard.tsx` (+ test)
- Modify: `ui/src/components/Desk.tsx` (APPROVE n sends `batchSettings { approveLane: true }`),
  `ui/src/components/QuestionCard.tsx`, `ui/src/model/questionCard.ts`,
  `ui/src/model/questionQueue.ts` (the `<batch>-approve-<k>` card shows under its batch's chip),
  `fixtures/parity.json`, `ui/e2e/parity.spec.ts`
- Test: those tests, `src/model/questionQueue.test.ts`

**Interfaces:**
- Consumes: `Choice.lane` (Task 15).
- Produces: `LaneCard`: every row as "repository #number title", the line, BACK · ESC and
  CONFIRM n; the focus opens on BACK; Escape presses BACK.

- [ ] **Step 1: Write the failing tests:** "the card lists every row", "the focus opens on
  back", "enter twice on open does not confirm", "escape presses back", "the card has no free
  answer field", "approve n sends approveLane", "the confirm card shows only under the Reviews
  chip".
- [ ] **Step 2:** Run the files. FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `npm --prefix ui run check`; parity shots (desktop and phone), compared with
  the board. PASS.
- [ ] **Step 5:** Commit "Draw the fast lane's confirm card".

### Task 17a: The deep review: its rules (engine)

**Files:**
- Create: `engine/src/domain/deep_review.rs`, `engine/src/domain/rules/tests/deep_review.rs`,
  `fixtures/samples/inbox-command-deep-review.json`
- Modify: `engine/src/domain/inbox.rs` (`CommandType::DeepReview`), `engine/src/domain/commands.rs`,
  `engine/src/domain/rules.rs` (`Work::DeepReview`, `WorkOutcome::DeepReviewed`),
  `engine/src/work/queue.rs:255-275` and `engine/src/work/mod.rs:196-232` (the exhaustive
  `Work` matches), `rules/pause.rs`, `rules/usage_hold.rs`, `engine/src/domain/log_purge.rs`
  (the worktree and its branch in the record), `engine/src/domain/clean_up.rs` (removed when the
  item ends, its local branch deleted), `engine/src/domain/review_card.rs`,
  `engine/src/domain/item.rs`, `engine/src/protocol/gate.rs` (a remote device may send
  `deepReview`, with a test), protocol row 50, the tsc arm, `.claude/skills/jarvis-app/SKILL.md`
  (command types, glossary: deep review)
- Test: `deep_review.rs` tests, `rules/tests/deep_review.rs`

**Interfaces:**
- Consumes: `DeepReview`, `ReviewDraft` (Task 3a), `review::Finding`, `Severity`, the
  repository's Feature flow's step 9 (`flow::of_repo(.., FEATURE).review()`: `runs` and
  `blocks`).
- Produces: `pub(crate) fn draft_of(findings: &[Finding], blocks: &[Severity]) -> ReviewDraft`
  (summary, one thread per finding at its path and line, `side: Right`); `pub(crate) fn
  proposed(findings, blocks) -> ReviewEvent` (RequestChanges when a finding blocks, else Comment
  when any, else Approve); `pub(crate) fn stale(item) -> bool` (derived only: the head moved
  since `deep.head`; never stored). With a stale draft the card's `proposed` is none and
  `ReviewItemView.draft_stale` is true: the HUD shows Deep review as the gold answer.
  `ReviewItemView.head_in_fork` is true when the PR's head is in another repository.
  `pub(crate) fn runs_code(item) -> bool`: true only when `head_in_fork == Some(false)` (a fork
  head or an unread fork state runs no code); Task 17b and Task 17d read it.
- `deepReview` on an `opened` review item with no deep review running sends `Work::DeepReview {
  item, head: <the read head's full oid>, worker: WorkerName("gh-<n>-deep"), reviewers, runs_code
  }`; the worktree and its branch are in the record before the work goes out. Under the write
  guard no deep review runs ("would run a deep review"); the pause and the usage hold hold it.
  Findings go to `deep.draft` only: no fix round, no Worker, no push. The feed line (a history
  line until P4): "Deep review of PR #482: 3 findings. The draft waits on the Review card." The
  checks' result is a line of the draft's summary; a fork head's summary says "Head in a fork:
  no install, no checks, no QA ran."

- [ ] **Step 1: Write the failing tests:** `deep_review_starts_only_on_its_command`;
  `findings_go_into_the_draft_not_a_fix_round`; `a_blocking_finding_proposes_request_changes`;
  `a_non_blocking_finding_proposes_comment`; `no_finding_proposes_approve`;
  `a_new_head_marks_the_draft_stale`; `a_stale_draft_proposes_no_send`;
  `the_feed_line_counts_the_findings`;
  `the_deep_worktree_is_in_the_record_and_cleaned_up_at_the_end`;
  `the_pause_and_the_usage_hold_hold_a_deep_review`; `the_write_guard_runs_no_deep_review`;
  `a_deep_review_never_pushes`; `a_deep_review_runs_the_repositorys_step_9_reviewers` (a codex
  reviewer set on the Feature flow's step 9); `the_deep_review_asks_no_pr_bot`;
  `a_head_whose_fork_state_is_not_read_runs_no_code`; `a_fork_heads_summary_says_no_checks_ran`.
  `gate.rs`: `a_remote_device_may_ask_a_deep_review`.
- [ ] **Step 2:** Run `--lib deep_review`, `--lib rules::tests::deep_review`. FAIL.
- [ ] **Step 3:** Implement; regenerate bindings; update row 50; add the tsc arm.
- [ ] **Step 4:** Run Step 2's commands, `--lib protocol`, `--lib export_bindings`,
  `--lib work::queue`, `npm --prefix ui run check`. PASS.
- [ ] **Step 5:** fmt, clippy. Commit "Decide a deep review on demand and its draft".

### Task 17b: The deep review: its run (engine; needs Task 2 Step 3's reviewer facts)

**Files:**
- Create: `engine/src/work/deep_review.rs`, `engine/tests/run_deep_review.rs`
- Modify: `engine/src/work/review.rs` (`ReviewOrder.base: Option<String>`; none keeps today's
  `BASES`), `engine/src/work/executor.rs`, `engine/src/stdio/actor.rs` (order),
  `testkit/src/bin/fake-reviewer.rs` (if a case is missing)
- Test: `-E 'binary(run_deep_review)'`, `-E 'binary(run_review)'`, `-E 'binary(run_checks)'`

**Interfaces:**
- Consumes: `pr_ref::fetch_argv` (Task 8, which fetches the base too), `plan_base::add_argv`
  (with the `WorkerName` `gh-<n>-deep`, its branch `worktree-gh-<n>-deep`), `review::merge`,
  `run_review`, `checks::commands_for`.
- Run: fetch the PR ref and its base; check that `refs/remotes/origin/pr/<n>` is the order's
  head oid, else stop with "head moved" (as Task 9 does); `git worktree add` at that oid under
  `<clone>/.claude/worktrees/gh-<n>-deep`; `run_review` with the PR's base (`origin/<base>`
  merge base) and the reviewers of the order, minus PR bots, in model places; on a head where
  `runs_code` is false, only the Claude reviewer runs (a command reviewer runs a program in the
  fork's worktree: proposal, see the end); then, only when `runs_code`, the install and the
  Checks' commands in a build place; all under the session lock.

- [ ] **Step 1: Write the failing tests** in `run_deep_review.rs`:
  `a_deep_review_diffs_against_the_prs_base` (a PR on `release` base, the base fetched fresh);
  `a_deep_review_runs_at_the_head_oid_it_was_asked_for` (a push between the press and the fetch
  stops it); `the_checks_hold_a_build_place`; `a_fork_head_runs_no_install_and_no_checks` (the
  fake reviewer runs, no install or Check command reaches the helper);
  `a_fork_head_runs_no_command_reviewer`; `a_same_repository_head_runs_the_install_and_the_checks`.
- [ ] **Step 2:** `cargo build -p testkit --bins`; run `-E 'binary(run_deep_review)'`. FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run Step 2's command, `-E 'binary(run_review)'`, `-E 'binary(run_checks)'`,
  `--lib plan_base`. PASS.
- [ ] **Step 5:** fmt, clippy. Commit "Run a deep review in a worktree at the PR's head".

### Task 17c: The deep review: the send with its threads (engine; needs Task 2 Step 2)

**Files:**
- Modify: `engine/src/domain/deep_review.rs`, `engine/src/domain/review_card.rs` (`take` with
  `threads`), `engine/src/domain/rules/tests/deep_review.rs`
- Test: those tests, `-E 'binary(run_poll)'`

**Interfaces:**
- The answer with a draft (Task 11's `reviewAnswer` with `body` and `threads`) goes through
  `review_write::ask_send` at the reviewed commit (`deep.head`), always on a press, Automatic or
  not. If Task 2 Step 2 found that a thread outside the diff fails the review, `pub(crate) fn
  fit_threads(draft, diff_lines) -> ReviewDraft` moves each thread whose line is not in the diff
  into a line of the summary before the send. A stale draft's RequestChanges or Comment still
  sends at `deep.head` (design §5.7). A stale draft's Approve is refused by the head check
  ("head moved after the read: not approved") and the line says so: this narrows §5.7 and waits
  for the maintainer's ruling (see the end).

- [ ] **Step 1: Write the failing tests:** `a_draft_sends_at_the_reviewed_commit`;
  `a_stale_comment_sends_at_the_reviewed_commit`; `a_stale_card_approve_is_refused`;
  `the_draft_always_waits_for_a_press_on_automatic`; `a_thread_outside_the_diff_moves_into_the_summary`
  (only if Task 2 Step 2 says so; else `threads_are_sent_as_they_are`).
- [ ] **Step 2:** Run `--lib deep_review`, `--lib rules::tests::deep_review`. FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run Step 2's commands, `-E 'binary(run_poll)'`. PASS.
- [ ] **Step 5:** fmt, clippy. Commit "Send a deep review's draft with its inline comments".

### Task 17d: The deep review: Run QA (engine; cut from version 1 if the maintainer says so)

**Files:**
- Modify: `engine/src/domain/inbox.rs` (`CommandType::DeepReviewQa`), `engine/src/domain/commands.rs`,
  `engine/src/domain/deep_review.rs`, `engine/src/domain/qa_port.rs` (the deep worktree takes
  the QA port as an Item's QA does), `engine/src/domain/rules.rs` (route the outcomes of a
  deep QA to `deep_review`, not to the Item's QA rules at `rules.rs:3216-3249`),
  `engine/src/work/qa.rs`, `engine/src/work/qa_run.rs`, `engine/src/work/workers.rs` (serve and
  stop on the deep worktree, keyed by the deep review, not by the Item's Worker), the actor's
  hand-off, `engine/src/stdio/actor.rs` (one `.or_else` line: `deep_review::qa_refusal`),
  `engine/src/protocol/gate.rs` (a remote device may send `deepReviewQa`, with a test),
  `testkit/src/bin/fake-claude.rs` (a QA author case for a PR),
  `fixtures/samples/inbox-command-deep-review-qa.json`, protocol row 50, the tsc arm
- Test: `rules/tests/deep_review.rs`, `--lib qa_port`, `-E 'binary(run_workers)'`,
  `-E 'binary(run_actor)'`

**Interfaces:**
- **Step 0 (controller, a fact step):** read how `Work::Qa`, `Work::RunQa` (`rules.rs:688-712`:
  it needs an open `qa` Question), `ServeQa` and `StopQa` (keyed by Item) find their worktree
  and their Question, and write in the brief the work shapes this task adds
  (`Work::DeepQa { item, worktree }` and its outcomes) before the implementer starts.
- `deepReviewQa` on a ready draft: the serve on the deep worktree at the QA port, then the QA
  author and the automated QA run on it; the verdicts land in `deep.qa` (`DeepQa`), with no
  `qa` Question. The server stops when the run ends. No QA press, no QA run.
- On a head where `runs_code` is false (Task 17a) `deepReviewQa` is refused (`invalid`, "the
  head is in a fork: no QA runs on it"): no serve, no QA author, no automated QA run.

- [ ] **Step 1: Write the failing tests:** `run_qa_serves_the_deep_worktree_on_the_qa_port`;
  `run_qa_fills_the_drafts_qa`; `run_qa_asks_no_qa_card`; `the_qa_server_stops_when_the_run_ends`;
  `a_second_item_waits_for_the_qa_port`. `run_actor.rs`: `run_qa_on_a_fork_head_is_refused`.
  `run_workers.rs`: `a_deep_review_qa_runs_end_to_end_with_no_qa_card`.
- [ ] **Step 2:** Run `--lib rules::tests::deep_review`, `--lib qa_port`, `-E 'binary(run_workers)'`,
  `-E 'binary(run_actor)'`. FAIL.
- [ ] **Step 3:** Implement; regenerate bindings; update row 50; add the tsc arm.
- [ ] **Step 4:** Run Step 2's commands, `--lib protocol`, `--lib export_bindings`,
  `npm --prefix ui run check`. PASS.
- [ ] **Step 5:** fmt, clippy. Commit "Run QA on a deep review's worktree on demand".

### Task 18a: Take over: a Worker on the bot's branch (engine)

**Files:**
- Create: `engine/src/domain/take_over.rs`, `engine/src/domain/rules/tests/take_over.rs`
- Modify: `engine/src/domain/review_card.rs` (TakeOver to `take_over::take`; lift "not yet"),
  `engine/src/domain/answers.rs` (one routing branch), `engine/src/domain/dispatch.rs` (lift
  Task 6a's "no Worker for a review item" for a taken-over one), `engine/src/domain/review_items.rs`
  (`other_prs`: a taken-over item gets the flow's value within Task 5's allow list)
- Test: `rules/tests/take_over.rs`, `-E 'binary(run_start)'`

**Interfaces:**
- Consumes: `RunWhen::TakenOver` (Task 7a), `StartKind::Branch`, `answers::start_on_branch`,
  `is_trusted_bot`, `runs_code` (Task 17a).
- Produces: `pub(crate) fn take(item: &mut Item, facts: &PrFacts, now) -> Result<Vec<Work>,
  String>`: refused on a PR that is not a trusted bot's (a person's commit included: proposal,
  see the end) and on a head where `runs_code` is false. Sets `taken_over` with the head its
  facts were read at, keeps the item in the Reviews batch, history line `Took over PR #<n>,
  <title>: it now runs Workspace on the bot's branch.`, then the Issue step by its creation
  option (Task 18c), then a Worker by `StartKind::Branch { branch: pr.head_ref, text }` at the
  stored head (a push between the press and the worktree stops it with "head moved"), on the
  Implement step's model (design §7.2), `text` "Make the checks of this PR pass. Keep the change
  the PR makes. Change only what that change needs." with the failing checks' names and log
  tails and the PR body fenced as data (user, 2026-12-07; no bot named). `pub(crate) const
  RECREATE_WARNING: &str` ("`@dependabot recreate` would overwrite the fix") for the item
  panel. A taken-over item claims nothing (no assignee, no card move).

- [ ] **Step 1: Write the failing tests:** `take_over_keeps_the_item_in_the_batch_and_starts_on_the_bots_branch`;
  `take_over_on_a_teammates_pr_is_refused`; `take_over_on_a_dependabot_pr_with_a_persons_commit_is_refused`;
  `a_take_over_starts_at_the_head_its_facts_were_read_at`; `the_worker_is_told_to_make_the_checks_pass`;
  `the_worker_text_names_no_bot`; `the_worker_runs_on_the_implement_steps_model`;
  `a_taken_over_item_claims_nothing`; `a_head_in_a_fork_is_not_taken_over`.
- [ ] **Step 2:** Run `--lib rules::tests::take_over`. FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run Step 2's command, `--lib domain::dispatch`, `--lib rules::tests::review_card`,
  `-E 'binary(run_start)'`. PASS.
- [ ] **Step 5:** fmt, clippy. Commit "Take over a Dependabot PR on its own branch".

### Task 18b: Take over: the push only, the fixes and MERGE? always (engine)

**Files:**
- Modify: `engine/src/domain/rules/ask_me.rs` (`entry_step`: on a taken-over item, the push maps
  to Publish (11), the Checks run to Checks (8) and a fix round to Follow (12), also after the
  PR exists), `engine/src/domain/follow.rs` (`ReviewFollow.taken_over`: the checks fix and the
  conflict fix; MERGE? always), `engine/src/domain/publish.rs` (push onto `pr.head_ref`; no new
  PR; no PR text edit; no reviewer ask; no screenshot push; no thread reply; no card move; no
  `[dependabot skip]`), `engine/src/domain/rules/if_fails.rs` (step 8's If it fails on a
  taken-over item)
- Test: `rules/tests/take_over.rs`, `follow.rs` tests, `--lib ask_me`, `-E 'binary(run_publish)'`

**Interfaces:**
- Publish on a taken-over item: the push only, under today's guards on a push to a PR's branch
  (the head in the same repository, never the default branch). No title or body edit, no
  reviewer ask, no `assets/pr-<n>` push, no thread reply, no card move, no claim, never
  `Work::StartCi`. Each push asks on Ask me (Publish, and Follow for a fix round's push).

- [ ] **Step 1: Write the failing tests:** `the_push_asks_publish_on_ask_me`;
  `a_fix_rounds_push_on_a_taken_over_pr_asks_on_ask_me`; `the_checks_after_the_pr_ask_on_ask_me`;
  `the_push_goes_to_the_bots_branch_and_opens_no_pr`;
  `publish_edits_no_pr_text_and_asks_no_reviewer`;
  `a_fix_round_on_a_taken_over_pr_edits_no_pr_text_and_posts_no_reply`;
  `a_taken_over_pr_is_never_closed_and_reopened`; `a_conflict_round_on_a_taken_over_pr_pushes_with_a_lease`;
  `a_head_in_a_fork_is_not_pushed`; `no_commit_message_holds_dependabot_skip`;
  `a_taken_over_pr_always_asks_merge_even_on_automatic`.
- [ ] **Step 2:** Run `--lib rules::tests::take_over`, `--lib follow`, `--lib ask_me`,
  `--lib publish`. FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run Step 2's commands, `-E 'binary(run_publish)'`. PASS.
- [ ] **Step 5:** fmt, clippy. Commit "Push a taken-over PR's fix to the bot's branch only".

### Task 18c: Take over: the Issue step from a PR item (engine)

**Files:**
- Modify: `engine/src/domain/issue_draft.rs` (a new entry from a PR item, not keyed by a
  request: the issue number lands in `taken_over.issue`, no new Item), `engine/src/domain/take_over.rs`
- Test: `rules/tests/take_over.rs`, `--lib issue_draft`

**Interfaces:**
- The Issue step by its creation option on a taken-over item: draft and confirm (the draft card,
  whose Create stores the number in `taken_over.issue`), create at once (the draft created with
  no card), or no issue (nothing). None of the three makes an Item. `issue_draft` today is keyed
  by a request and makes a loose Item, so this is a new path beside it, not a change of it.

- [ ] **Step 1: Write the failing tests:** `no_issue_creation_starts_with_no_card`;
  `draft_and_confirm_asks_the_draft_card_first`; `create_at_once_makes_the_issue_with_no_card`;
  `the_drafted_issue_makes_no_new_item`.
- [ ] **Step 2:** Run `--lib rules::tests::take_over`, `--lib issue_draft`. FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** Run Step 2's commands. PASS.
- [ ] **Step 5:** fmt, clippy. Commit "Draft a taken-over PR's issue with no new Item".

### Task 19a: The review round, the report and the archive (engine)

**Files:**
- Create: `engine/src/domain/review_round.rs`, `engine/src/domain/rules/tests/review_round.rs`
- Modify: `engine/src/domain/batch_report.rs` (`ReportOutcome::Approved`, `ChangesAsked`,
  `Commented`, `TakenOver`; the Reviews batch's "all done for now" per review round),
  `engine/src/protocol/event.rs` (`BatchView.round: Option<RoundView { started_at, ended,
  count }>`), `engine/src/domain/archive.rs` (an ended review item moves alone, as a loose Item
  does, while its batch stays open), protocol row 50
- Test: those tests, `--lib batch_report`, `--lib archive`

**Interfaces:**
- Produces: `pub(crate) fn review_round_of(batch, items) -> Option<ReviewRound>`: a review
  round runs from a start card's Start to the moment no review item of that start waits on the
  user; items that wait on others do not hold it open. An item belongs to the round of its
  `started.card` (Task 6a), so a row that enters or leaves the lane after APPROVE n stays in its
  round. The round's report line, e.g. "14 approved, 1 changes asked, 1 commented, 1 taken
  over, 4 bot PRs merged by their repository's Merge step", with the kept and by-rule read
  counts (the start card's numbers, kept on the round).
- Archive: an ended review item that is over for good (`clean_up::over`) moves to the Archive
  30 days after its newest line, alone, so the store and the snapshot do not grow without end.

- [ ] **Step 1: Write the failing tests:** `a_review_round_ends_when_nothing_waits_on_you`;
  `an_item_waiting_on_its_author_does_not_hold_the_round`; `the_round_counts_only_its_start`;
  `the_report_counts_the_new_outcomes`; `the_report_counts_it_taken_over`;
  `the_report_counts_kept_and_by_rule_reads`; `the_report_counts_bot_prs_merged_by_the_merge_step`;
  `an_item_belongs_to_the_round_of_its_start`;
  `a_row_that_leaves_the_lane_after_approve_n_stays_in_its_round`;
  `an_ended_review_item_is_archived_after_30_days`; `an_open_review_item_is_never_archived`.
- [ ] **Step 2:** Run `--lib review_round`, `--lib batch_report`, `--lib archive`. FAIL.
- [ ] **Step 3:** Implement; regenerate bindings; update row 50. Measure the cost of the round's
  counts on a state of 1 000 review items (a test with a time print, not a gate) and record it in
  `progress.md` (design §8.2).
- [ ] **Step 4:** Run Step 2's commands, `--lib protocol`, `--lib export_bindings`. PASS.
- [ ] **Step 5:** fmt, clippy. Commit "Count and report a review round, and archive ended review
  items".

### Task 19b: The last HUD parts (after Task 1's approval, 17d, 18c and 19a)

**Files:**
- Create: `ui/src/components/DeepReviewDraft.tsx` (+ test)
- Modify: `ui/src/model/batches.ts` (the Reviews chip counts the round; a taken-over item has a
  cell in the hive under All; under the Reviews chip it is a desk row), `ui/src/model/desk.ts`,
  `ui/src/model/batchMenu.ts` (the report opens at a round's end),
  `ui/src/model/batchReport.ts` (`outcomeWord`), `ui/src/model/reviewCard.ts`,
  `ui/src/components/ReviewCard.tsx` (wire Deep review to the `deepReview` command; the draft
  editor; the send of an edited draft as `reviewAnswer` with `threads`; Run QA to
  `deepReviewQa`, not shown on a head in a fork, nor when Task 17d is cut; the fork line; the
  stale draft's card stays with Deep review again gold), the item panel's take-over line
  (`RECREATE_WARNING`),
  `fixtures/parity.json`, `ui/e2e/parity.spec.ts`
- Test: those tests

- [ ] **Step 1: Write the failing tests:** "the Reviews report opens at the round's end", "the
  chip counts the round not the batch life", "a taken-over item has a cell in the hive under
  all", "a taken-over item is a desk row under the reviews chip", "deep review
  sends its command", "the draft editor drops a thread", "an edited draft sends its threads",
  "run qa sends its command", "a stale draft makes deep review the gold answer", "a fork's head
  shows its line and no run qa", "the item panel warns about dependabot recreate".
- [ ] **Step 2:** Run the files. FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `npm --prefix ui run check`, parity shots compared with the board. PASS.
- [ ] **Step 5:** Commit "Draw the deep review's draft, the round and the take-over".

### Task 20: The e2e spec, the docs and the acceptance record

**Files:**
- Create: `e2e-app/specs/reviews.e2e.mjs`, its scenario in `e2e-app/scenarios.mjs`,
  `fixtures/github-reviews/*`, `fixtures/claude-reviews/*`,
  `docs/plans/2026-12-07-review-desk-acceptance.md`
- Modify: `docs/dev-env.md` (the spec's section), `docs/hud-contract.md` (final check of every
  new frame), `.claude/skills/jarvis-app/SKILL.md` (glossary: Reviews batch, review item, quick
  read, read by rule, change facts, fast lane, Review card, deep review, take over, review round;
  the six built-in flows; protocol 50 and its line). The design's write-back is Task 0's.

- [ ] **Step 1: Write the spec** (it fails until its scenario and fixtures exist): New batch with
  the Reviews source card; the start card; Start; the quick reads through fake-claude; the lane's
  APPROVE 2; the confirm card's focus on BACK; CONFIRM; the fake GitHub records two
  `AddPullRequestReview` with their `commitOID`; one REVIEW? card answered REQUEST CHANGES with
  text; under `--write-guard` a second run sends no review and shows the "would approve" lines.
- [ ] **Step 2:** `(cd shell && cargo tauri build --debug --no-bundle)`, then
  `xvfb-run --auto-servernum npm --prefix e2e-app test -- --spec specs/reviews.e2e.mjs`,
  `specs/batches.e2e.mjs` and `specs/flows.e2e.mjs`. Expected: PASS.
- [ ] **Step 3:** Write the acceptance record: Review Focus 1 to 10 with their tests and output,
  and a check by the maintainer on the real morning queue: first under `--write-guard`, reading
  each "would approve" line against the lane; then with Send review on Ask me: the start card's
  counts, the lane, one confirm, one REVIEW? card, one deep review on a small PR, no write before
  a press.
- [ ] **Step 4:** Check that the design holds no share of one teammate (Task 0 removed it from
  §1 and §4). Commit "Add the Reviews e2e spec and the acceptance record".

## Left open

- **P2's `status_of`** is not code. This plan uses today's cell words and history lines; when P2
  lands, the review item's words move to `status_of`, and the schema number follows whichever of
  the two lands first.
- **Undo of "Not in the lane"** is not in v1 (the design gives no way back).
- **The "you" or "team" label** on a row is left out (design §5.1).
- **The core direction feed** (P4) does not exist; the "feed lines" of the design are history
  lines on the item until it does.
- **Ownership before a take-over's push** (design §7.4): the core direction P3 check is not
  code. Until it is, the confirmed Setup is the only gate.
- **Setup proof** (the install and the checks on the default branch, core direction P4) is not
  code today (no match in `engine/src` or `ui/src`). A repository that the user only reviews
  gets none (design §5.1): no later task adds it for such a repository.

## Review notes

Two reviews of the first draft (a spec review and an executor review, both at `9224489`) were
applied. These points were not taken as written:

- **Files in the search (executor B5).** Rejected: `files(first: 100)` on 100 search nodes every
  minute is a large GraphQL cost. The change facts are a separate read per new head (Tasks 8 and
  9), stored on the item, which gives the start card its by-rule count before Start.
- **Withdrawn after one complete read (spec 5).** Changed to two complete reads in a row
  (executor B3), so one late search index does not end an item.
- **A taken-over item moves to loose (design §5.9, spec 13).** Not kept: the reviewer's simpler
  option is taken (the item stays in the Reviews batch with a hive cell). It removes the loose
  reader problem (spec 2) and the round link, and keeps the user's "hive item" decision. Recorded
  under "Changes from the design".
- **Task 2 tests the APPROVE on a bot's PR (spec 17).** Changed to a second account's PR: the
  fact is how GitHub ties an approval to a commit, which does not depend on the author, and a
  maintainer can make that PR in a throwaway repository at once.
- **An unreadable bump gets its own hold reason (spec 4).** Not added: the design's hold list is
  closed. An unreadable bump holds as "not a bump and not docs or tests only", recorded under
  "Changes from the design".
- **Engine makes the Reviews batch (spec 6, one of two options).** Not taken: the user makes it
  from a source card, so no GitHub read starts for a user who did not ask for reviews.

A second round of three reviews (spec fidelity, code facts and feasibility, safety and user
risk, all at `9224489`) was checked against the code and applied: the issue seam's three
seams, the poller's withdrawal count, the one send path with `pending_send`, the review sent
once, the clone path after Start, the refusals in the actor's chain, the `other_prs` seam and
the follow's allow list, the strict docs and tests test, the signed bot commits, the fork
state as an `Option`, the lane's need of a read at the head, the split of Tasks 3, 6, 7, 17
and 18, the memory and worktree rules, and the missing tests. These points were not taken as
written:

- **"`writes::submit_review` needs no head read of its own" (code review 3).** Not taken. The
  send path reads the PR first, as that review asks, but a rate-limit wait can fall between that
  read and the one try (safety review 5). So the send also reads `headRefOid` right before the
  try. The cost is one small read per review.
- **"A new request needs one complete read without the PR after the verdict" (spec review 19)
  and `started_request: Option<Timestamp>` (spec review 2).** Taken in another form: the code
  review's transition rule (Task 3c), which the poller counts. A request counter
  (`RequestedReview.request`) and `ReviewStart.request` replace the timestamp, because a time
  compare breaks when the whole scope is read again and every listing time moves (code review
  2).
- **"Oldest first by the request's time" (spec review 11, one of two options).** Not taken: the
  request's time needs a timeline read per PR. The PR's `createdAt` comes with the search.
- **"After a comment, ask the maintainer" (spec review 10).** A rule is written (Task 6a): after
  a change request only a new request gives a row (§7.1's first bullet), after a comment or an
  approval a new head or a new request does (§5.6, §7.1's second bullet). The two design
  sections then agree. It is listed for the maintainer to confirm.
- **"Keep a missing review line in the baseline" makes `unlisted_reads` go (code review 2).**
  Taken; the item keeps one engine-only flag, `unlisted`, so the `ReadPr` that decides a
  withdrawal knows why it was sent.

## Decided by the maintainer (2026-12-07)

The maintainer accepted the proposal of every point below, and kept Run QA in version 1
(point 11). The text keeps the options for the record.

Each point has options and a proposal. The plan is written with the proposal, except where it
names a safe default until the ruling (points 1 and 4). A different ruling changes the named
task only.

1. **A failed quick read's hold word.** The design's hold list is closed (§5.4), and a failed
   read must stay out of the lane (anti-goal 3).
   - (a) Add "the read failed" to the list.
   - (b) Hold it as "the read says risk is not low".
   - **Proposal: (a).** The user sees the real reason, and Retry is the next start card. Task 13.
2. **What Close does with a taken-over item that still runs** (design §5.13: "ends as any loose
   item ends").
   - (a) Close is refused while a taken-over item has not ended.
   - (b) Close stops its Worker and ends it skipped "batch closed", with no push.
   - (c) Close frees it as a loose item, as a closed batch frees its running Items today.
   - **Proposal: (a)**, the plan's default in Task 3b: the user decided that a taken-over PR is
     followed up to the merge, and (c) is the loose case the plan avoids. Test for (b) if
     chosen: `closing_the_reviews_batch_stops_a_taken_over_worker_and_pushes_nothing`.
3. **TAKE OVER on a Dependabot PR with a person's commit.** This narrows goal 7 (user).
   - (a) Refuse it: the PR is not the bot's alone, and a take-over pushes on top of a person's
     commit.
   - (b) Allow it, with MERGE? always.
   - **Proposal: (a).** Task 18a.
4. **A stale draft's Approve** (§5.7: "a send of a stale draft still ties the review to the
   commit that was reviewed").
   - (a) Refuse the Approve and send RequestChanges and Comment at `deep.head`.
   - (b) Send the Approve at `deep.head` too.
   - **Proposal: (a)** until Task 2 Step 1 shows that GitHub does not count an approval of an
     older commit for the new head; then (b) is safe, since a merge needs the head approved
     anyway. Task 17c.
5. **A draft PR gets no row.** The design does not say. Proposal: no row while it is a draft; it
   gets a row when it is marked ready (a new head or the draft flag's change). Task 6a.
6. **A fork head never enters the lane** (safety review 3). Proposal: yes; Dependabot never
   works from a fork, and a docs-only PR from a fork gets its card. Task 13.
7. **A fork head runs only the Claude reviewer in a deep review** (safety review 8). A command
   reviewer (codex, gemini, a typed command) runs a program in the fork's worktree, which may
   load the fork's files. This narrows "the step-9 reviewers" (§5.7, user).
   - (a) Claude reviewer only on a fork head.
   - (b) All reviewers, if Task 2 Step 3 shows that codex and gemini load nothing from the
     folder, and never a typed command.
   - **Proposal: (a)** in version 1. Task 17b.
8. **A bump's size.** "Never enters when its diff is over the size cap" (§5.4) has no number for
   a bump: a read by rule fetches no diff, and a lock file diff is often long.
   - (a) A bump holds "over the size cap" above 3 000 changed lines (`ChangeFacts.lines`).
   - (b) No size cap for a bump; record it as a change from the design.
   - **Proposal: (a).** Task 13.
9. **No positive evidence of "not a security fix".** If Task 2 Step 3 finds no mark that a
   Dependabot PR is a plain version bump:
   - (a) Every bump holds as "security fix" unless the PR is a version update by its signed
     commit lines and has no security label and no advisory line in its body.
   - (b) Every bump holds; the lane takes docs and tests only.
   - **Proposal: (a)** if the commit lines tell a version update apart; else (b). Task 13
     waits for the ruling.
10. **Where the rows after an answer show on the desk** (§5.9 gives their words, §5.3 only two
    parts). Proposal: a third part under ONE AT A TIME, "AFTER YOUR ANSWER · n", folded by
    default, with the taken-over rows in it. Task 1 draws it; Task 14 builds it.
11. **Run QA on a deep review** (Task 17d) needs new work shapes in the QA path, the largest
    single cost of the deep review. Options: keep it in version 1 (Task 17d as planned), or cut
    it and add it after the round's first weeks. Proposal: keep it, as the last engine task
    before take over, so a cut costs no other task.
12. **After a comment** (see Review notes): confirm the rule of Task 6a.
