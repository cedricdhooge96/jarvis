//! The Run's Worker side: a Worker's start (spec §1, §3). First the fill ([`fill_start`]):
//! what the store holds of the Item ([`StartOrder`], the actor's), staged and read on the
//! Item's host, becomes the [`StartCall`] (the Run logs `fill: <item> <name> <prompt hash>`).
//! Then the start ([`start_worker`]): the one rule over the host's agents list, `claude --bg`
//! through the helper with the prompt on stdin, and the wait for the session's row. Every
//! start and resume carries the [`SessionLock`] of its host ([`ready_item_host`]) and the
//! repository's [`SessionPermissions`] (a start's from the Setup its fill read, a resume's from
//! its [`ResumeOrder`]; P2 Task 5); every resume, a relay's too, is the named copy in the
//! worktree (P1 Task 8, F1). Only a resume handed out again adopts a recent copy of its
//! Worker; on its first hand-out it stops one first (Ruling P5-R53, [`resume_worker`]).
//!
//! Beside it, the clean up after a merge or a Research Item's Done ([`clean_up_worktree`], spec §5.6):
//! each session row stopped, the worktree's own branch and its two reads (the pushed head
//! fetched when the clone does not hold it, or the clone's `HEAD`; the Setup's files to copy
//! left out), then `claude rm` of each row with its refusals handled (fact F11, user-flow P2
//! Task 10) and the git steps that remove it, its branches and the clone's record of it, in
//! the order and with the argvs of `domain::clean_up`. A host that goes during it is waited for and the clean up runs again
//! (P1 Task 16: a read that fails because the host went is no failure).
//!
//! The agents poll and an approval's row read also read a waiting row's job state
//! (`<config>/jobs/<id>/state.json`, its `needs`, through the helper's `read`) when the
//! transcript holds no pending call (user-flow P2 Task 6, F8): a read that names no call sends
//! nothing, so a held call is never asked as an input wait; after three such reads of a row
//! waiting on "permission prompt" the row goes as it is, and the rules ask a card for a call
//! Jarvis cannot read (Ruling R32).
//!
//! The agents poll's memory of the sessions ([`SessionReads`], issues #102, #132): a followed
//! Worker with no row in its host's list is gone and reads idle; a session read idle or gone at
//! two polls in a row is stalled, takes no agent place and stops its try's clock. Each poll
//! also tells the machine's build places which followed Workers it read and which run a turn
//! (bounded resources, `places::Places::busy_workers`): a busy Worker holds a build place.
//!
//! What the prompt says is `domain::worker::start_prompt`'s, what each answer means is
//! `domain::agents`' and `domain::worker`'s; this module does the I/O only.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use tokio::time::{Instant, sleep};

use super::rate::{Early, Git, Out, collect, fence_id, git, git_read, last_line};
use crate::domain::agents::{
    AdoptedRow, AgentRow, Turn, WaitingFor, adoptable, adoptable_unstored, adopted, ageless,
    followed as followed_row, is_claude_id, parse_rows, session_activity, started_since,
    tail_decides, told_by_tail, turn,
};
use crate::domain::allow_list::SessionPermissions;
use crate::domain::clean_up::{
    Base, CLEAN_ARGV, CLONE_HEAD_ARGV, CURRENT_BRANCH_ARGV, CleanUp, DEFAULT_BRANCH_ARGV,
    EXISTS_ARGV, NOT_A_WORKTREE, PRUNE_ARGV, RESET_ARGV, RmAnswer, ahead_argv, branch_ahead_argv,
    branch_was_gone, default_branch_of, delete_argvs, discard_argv, fetch_argv, first_line,
    hardened, has_branch_argv, judge, numstat_argv, own_branch, remove_argv, rm_answer, rm_argv,
    rm_refused, status_argv,
};
use crate::domain::cli_agent::{AgentHooks, CliAgent, SessionLock};
use crate::domain::design_check::{FOLDER_NOTE, FOLDER_NOTE_TEXT, copies_folder};
use crate::domain::flow::ResolvedFlow;
use crate::domain::flow_step::BuiltInStep;
use crate::domain::prompt::{self, PromptStep};
use crate::domain::qa_port::{QaFor, QaKind};
use crate::domain::repo_setup::{DevServer, DevServerAt, ResolvedSetup, with_last_output};

use crate::domain::held_call::Grant;
use crate::domain::planner::{PlannerInput, plan_file, plan_folder, planner_prompt};
use crate::domain::relay::{Words, queue_text, relay_argv};
use crate::domain::repo_asks::RepoFacts;
use crate::domain::routing::{HANDOVER_AHEAD, HANDOVER_DIFFSTAT, HANDOVER_STATUS, handover_note};
use crate::domain::transcript::TranscriptTail;
use crate::domain::worker::{
    AGENTS_ARGV, AGENTS_POLL, FillPlace, FollowedWorker, IssueData, ROW_WAIT, Role, StartFacts,
    WorkerName, agent_prompt, backgrounded_id, handed_over, handover_of, prompt_hash, resume_argv,
    staged_name, start_argv, start_prompt, stop_argv, worktree_of,
};
use crate::domain::{
    AssetId, Attachment, Decision, HostName, InboxId, ItemId, QuestionId, RepoName,
    SessionActivity, Tier, Work, WorkOutcome, WorkerEvent,
};
use crate::host::protocol::Exec;
use crate::host::{
    Connection, HostClient, HostError, HostTokens, RatingHost, ServeCall, ServeExit,
};

/// How long the start call may take (`--bg` returns once the session is backgrounded).
const START_TIMEOUT: Duration = Duration::from_secs(60);

pub(crate) use crate::domain::worker::StartKind;

/// A `Work::Dispatch` as the actor hands it to the Run: the Item's [`StartFacts`] and the
/// bytes of each attachment its answers carry, read from the store.
#[derive(Clone, PartialEq, Eq)]
pub struct StartOrder {
    /// What the store holds of the Item.
    pub facts: StartFacts,
    /// Each attachment's bytes; an asset the store no longer holds is missing.
    pub files: BTreeMap<AssetId, Vec<u8>>,
    /// The `worker.id` the Item held before its dispatch: never adopted (I5).
    pub stored: Option<String>,
    /// Whether it starts again a Worker a resumed Run found without an id: a row the one
    /// rule adopts is then the paid start's own (`Work::Dispatch.orphan`).
    pub orphan: bool,
    /// When the Run began (`run.beganAt`, epoch ms): the one rule adopts no row that started
    /// before it, less the clock margin (`agents::started_since`).
    pub began_at: Option<u64>,
    /// Which start (`Work::Dispatch.kind`): it shapes the prompt.
    pub kind: StartKind,
    /// The Tier it starts on (`worker::tier_of` under the repository's bounds, as the commit
    /// that made the start wrote its route); none for an unrated Item.
    pub tier: Option<Tier>,
    /// The flow the Item reads (`flow::of_item`, user-flow P4): its instructions, its design
    /// system, its hand-off text (Research's step R1) and its plan prompt.
    pub flow: Box<ResolvedFlow>,
    /// The Item's approved work plan, for a `First` or `Escalation` start
    /// (`planner::start_plan`, Task 9): the fill stages it and names it by one prompt line,
    /// never its text. None for any other start. `Err(reason)` for a start the plan's rule
    /// holds (a rule bug): the fill fails with it, and no Worker starts.
    pub plan: Result<Option<String>, String>,
    /// Whether the agent tool's hooks run in the session (issue #107, `inbox::agent_hooks`,
    /// read at the commit that made the start): `start_argv`'s `--settings`.
    pub hooks: AgentHooks,
}

impl fmt::Debug for StartOrder {
    /// The Item's id and each file's size: never the facts' answer text nor the bytes.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sizes: BTreeMap<&AssetId, usize> = self
            .files
            .iter()
            .map(|(id, bytes)| (id, bytes.len()))
            .collect();
        f.debug_struct("StartOrder")
            .field("item", &self.facts.id)
            .field("files", &sizes)
            .field("stored", &self.stored)
            .field("orphan", &self.orphan)
            .field("began_at", &self.began_at)
            .field("kind", &self.kind)
            .field("tier", &self.tier)
            .field("flow", &self.flow.id)
            .field(
                "plan_bytes",
                &self
                    .plan
                    .as_ref()
                    .map(|plan| plan.as_ref().map(String::len)),
            )
            .field("hooks", &self.hooks)
            .finish()
    }
}

/// A Worker's start, filled: what Task 11 runs on `host`, in `clone`, with `prompt` on stdin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StartCall {
    /// The Item.
    pub item: ItemId,
    /// The Worker's name (`--name`, `--worktree`).
    pub name: WorkerName,
    /// The clone it starts in.
    pub clone: PathBuf,
    /// The clone's host.
    pub host: HostName,
    /// The rating's Tier (`--model`, `--effort`).
    pub tier: Tier,
    /// The worker prompt.
    pub prompt: String,
    /// Which start.
    pub kind: StartKind,
    /// How long the call may take.
    pub timeout: Duration,
    /// The lock of a session on its host (P1 Task 8): `start_argv`'s `--settings`.
    pub lock: SessionLock,
    /// The repository's permission mode and allow rules (P2 Task 5), from the Setup the fill
    /// read: `start_argv`'s `--permission-mode` and its `--settings`' `allow`.
    pub permissions: SessionPermissions,
}

/// What the batch read that a fill takes: the repository's Setup and its [`RepoFacts`]
/// ("me"), and the issue's facts read for this start (one JSON line, the rater's, bounded by
/// `issue_facts::prompt_facts`; none for a request Item and the cherry-pick Worker) with its
/// branch's PR from the same read, and the GitHub client a planner's start reads the default
/// branch with.
#[derive(Clone, Copy)]
pub(super) struct FillFacts<'a> {
    pub(super) setup: &'a ResolvedSetup,
    pub(super) repo: Option<&'a RepoFacts>,
    pub(super) me: &'a str,
    pub(super) issue: Option<&'a str>,
    pub(super) pr: Option<&'a str>,
    /// GitHub: a planner's start reads the repository's default branch there (issue #91).
    pub(super) github: &'a crate::github::GithubClient,
}

/// The [`StartCall`] of `order` (its [`StartKind`] shapes the prompt): the clone's host looked up as a
/// rating's, each answer doc's attachments staged there under the doc's id (`stage`, one call
/// per doc, each file `<asset id>-<name>`), and the prompt filled with their paths.
///
/// # Errors
///
/// Why the start cannot be filled: the Item has no Worker name or rating, no host is ready
/// for its clone, an attachment is not in the store, the `stage` call failed, or
/// `start_prompt` refused.
pub(super) async fn fill_start(
    hosts: &HostTokens,
    order: &StartOrder,
    read: FillFacts<'_>,
) -> Result<StartCall, String> {
    let facts = &order.facts;
    let item = &facts.item;
    // A start the plan's rule holds never runs (Task 9): the fill fails with why.
    let plan = order.plan.as_ref().map_err(Clone::clone)?;
    let name =
        WorkerName::of_item(item).ok_or_else(|| format!("no Worker name fits {}", facts.id))?;
    // An Agent's start runs on its role's cell, a Worker's on its route's (`tier_of`).
    let tier = order
        .tier
        .ok_or_else(|| "the Item is not rated".to_owned())?;
    let repo = RepoName::new(item.repo.as_str()).map_err(|error| error.to_string())?;
    let ReadyHost {
        host,
        clone,
        client,
        lock,
        ..
    } = ready_item_host(hosts, &repo, item.machine()).await?;
    // An Agent's start is its role's prompt: no answers to stage, no port, no worker prompt.
    // The design Agent saves a local copy of each proposal (3A-U6) in the Item's copies
    // folder on the host, which a stage of its note makes and names.
    if let StartKind::Agent { role } = order.kind {
        let prompt = agent_start_prompt(hosts, (&client, &host), order, role, &clone, read).await?;
        return Ok(StartCall {
            item: facts.id.clone(),
            name,
            clone,
            host,
            tier,
            prompt,
            kind: order.kind.clone(),
            timeout: START_TIMEOUT,
            lock,
            permissions: SessionPermissions::of_session(read.setup, order.kind.role())
                .with_hooks(order.hooks),
        });
    }
    // Issue #89: the Worker's worktree on the branch the Setup's pattern named, made before
    // `claude --worktree` takes it, so the Worker commits on the PR's branch and makes none.
    if matches!(order.kind, StartKind::First | StartKind::Escalation { .. })
        && crate::domain::publish::resumed_branch(item, &order.flow).is_none()
    {
        let branch = crate::domain::clean_up::branch_of(Some(item), &name);
        if branch != format!("worktree-{name}") {
            super::plan_base::make_worktree(
                hosts,
                read.github,
                (&repo, Some(&host)),
                &name,
                &branch,
            )
            .await
            .map_err(|reason| format!("the worktree on {branch} was not made: {reason}"))?;
        }
    }
    // Boxed: the fetch's future would make every start's future too large to move.
    Box::pin(still_at_its_head(hosts, &order.kind, (&repo, &host))).await?;
    let staged = stage_answers(&client, order).await?;
    let plan = match plan.as_deref() {
        Some(text) => Some(stage_plan(&client, &facts.id, text).await?),
        None => None,
    };
    let me = read.repo.map_or(read.me, |facts| facts.me.as_str());
    // The issue's facts go in a fence of their own, new per start (D3: the agent has no `gh`).
    let fence = fence_id()?;
    let place = FillPlace {
        clone: &clone,
        setup: read.setup,
        flow: &order.flow,
        me,
        staged: &staged,
        plan: plan.as_deref(),
        issue: read.issue.map(|facts| IssueData {
            facts,
            pr: read.pr,
            fence: &fence,
        }),
        fence: &fence,
    };
    let mut prompt = start_prompt(facts, &place, &order.kind, tier)?;
    // A new session after a FAIL or a `retry`'s step (spec §8.6): the
    // route's pending start, whatever kind this start is (a start taken back and made again
    // as a first start keeps it), hands the old Worker's work over.
    if let Some(pending) = handover_of(item) {
        let worktree = worktree_of(&clone, &name);
        let read = |argv: &[&str]| argv.iter().map(|word| (*word).to_owned()).collect();
        let status = git_read(&client, &worktree, read(&HANDOVER_STATUS)).await;
        let ahead = git_read(&client, &worktree, read(&HANDOVER_AHEAD)).await;
        let diffstat = git_read(&client, &worktree, read(&HANDOVER_DIFFSTAT)).await;
        let fence = fence_id()?;
        let note = handover_note(fence.as_str(), &pending.handover(status, ahead, diffstat));
        prompt = handed_over(&prompt, &note);
    }
    Ok(StartCall {
        item: facts.id.clone(),
        name,
        clone,
        host,
        tier,
        prompt,
        kind: order.kind.clone(),
        timeout: START_TIMEOUT,
        lock,
        permissions: SessionPermissions::of_session(read.setup, order.kind.role())
            .with_hooks(order.hooks),
    })
}

/// Whether a start pinned to a head (a take over's, Review desk Task 18a) may go: its branch,
/// fetched now, is still at that head. A push since the user's press is commits nobody read,
/// so the start stops before any `--bg`. Any other start goes.
///
/// # Errors
///
/// [`HEAD_MOVED`](crate::domain::take_over::HEAD_MOVED) when the branch moved; why the fetch
/// failed when it did not read.
async fn still_at_its_head(
    hosts: &HostTokens,
    kind: &StartKind,
    (repo, host): (&RepoName, &HostName),
) -> Result<(), String> {
    let StartKind::Branch {
        branch,
        head: Some(head),
        ..
    } = kind
    else {
        return Ok(());
    };
    let now = super::plan_base::branch_head(hosts, (repo, Some(host)), branch).await?;
    if now == *head {
        Ok(())
    } else {
        Err(crate::domain::take_over::HEAD_MOVED.to_owned())
    }
}

/// Stages the attachments of `order`'s answers on `client`'s host, each answer doc's under
/// its id (`stage`, one call per doc, each file `<asset id>-<name>`): each doc's staged paths.
///
/// # Errors
///
/// An attachment is not in the store, or the `stage` call failed.
async fn stage_answers(
    client: &HostClient,
    order: &StartOrder,
) -> Result<BTreeMap<InboxId, Vec<PathBuf>>, String> {
    let facts = &order.facts;
    let mut staged: BTreeMap<InboxId, Vec<PathBuf>> = BTreeMap::new();
    // Only an answer with a doc has attachments to stage (a `fix:` message has none).
    for (doc, answer) in facts
        .answers
        .iter()
        .chain(&facts.message)
        .filter(|a| !a.attachments.is_empty())
        .filter_map(|a| Some((a.doc.as_ref()?, a)))
    {
        let mut files = Vec::new();
        for attachment in &answer.attachments {
            let bytes = order
                .files
                .get(&attachment.id)
                .ok_or_else(|| format!("the attachment {} is not in the store", attachment.id))?;
            files.push((
                staged_name(&attachment.id, &attachment.name),
                bytes.as_slice(),
            ));
        }
        let files: Vec<(&str, &[u8])> = files
            .iter()
            .map(|(name, bytes)| (name.as_str(), *bytes))
            .collect();
        let paths = client
            .stage(doc.as_str(), &files)
            .await
            .map_err(|error| format!("the attachments did not stage: {error}"))?;
        staged.insert(doc.clone(), paths);
    }
    Ok(staged)
}

/// Stages Item `item`'s approved work plan `text` on `client`'s host (Task 9): the file
/// `planner::plan_file` in the folder `planner::plan_folder`, the same file again on a second
/// start (a `retry`, an escalation, a start taken back and made again). Its path.
///
/// # Errors
///
/// Why the stage call failed, or named no path.
async fn stage_plan(client: &HostClient, item: &ItemId, text: &str) -> Result<PathBuf, String> {
    let file = plan_file(item);
    client
        .stage(&plan_folder(item), &[(file.as_str(), text.as_bytes())])
        .await
        .map_err(|error| format!("the plan did not stage: {error}"))?
        .into_iter()
        .next()
        .ok_or_else(|| "the plan's stage named no path".to_owned())
}

/// The prompt of `order`'s Agent of `role` in `clone` on `client`'s host: the planner's
/// (`planner_prompt`), once its worktree is pinned at the fetched default branch on `host`
/// (issue #91, `work::plan_base::pin`), which fences its data by an id new per start (spec §4,
/// as the rater's): the commit it reads, the issue's facts the start read (issue #33: the planner has no `gh`), the TLDR,
/// the taken answers, the design pick, a request's text; else
/// `agent_prompt`, with the issue's text the start read in a fence new per start (the Agent has
/// no `gh`), the design Agent's with its copies folder (3A-U6).
///
/// # Errors
///
/// Why the prompt cannot be filled: no rating, no fence id, no copies folder, a refused fill.
async fn agent_start_prompt(
    hosts: &HostTokens,
    (client, host): (&HostClient, &HostName),
    order: &StartOrder,
    role: Role,
    clone: &Path,
    read: FillFacts<'_>,
) -> Result<String, String> {
    let facts = &order.facts;
    let item = &facts.item;
    match role {
        Role::Plan => {
            let rating = item
                .rating
                .as_ref()
                .ok_or_else(|| "the Item is not rated".to_owned())?;
            // Issue #91: the default branch fetched and the planner's worktree pinned at its
            // commit, on the machine it starts on, before `claude --worktree` takes it.
            let repo = RepoName::new(item.repo.as_str()).map_err(|error| error.to_string())?;
            let name = WorkerName::of_item_as(item, Some(Role::Plan))
                .ok_or_else(|| format!("no planner name fits {}", facts.id))?;
            let pinned =
                super::plan_base::pin(hosts, read.github, (&repo, Some(host)), &name).await?;
            let fence = fence_id()?;
            let words = item.request_words();
            let request = words.as_deref();
            Ok(planner_prompt(&PlannerInput {
                n: &item.n,
                repo: &item.repo,
                base: &pinned.base,
                tldr: &rating.tldr,
                answers: &facts.answers,
                design_pick: facts.design.as_deref(),
                request,
                issue: read.issue,
                fence: &fence,
                step: &order
                    .flow
                    .settings(BuiltInStep::Plan)
                    .cloned()
                    .unwrap_or_else(|| prompt::shipped(PromptStep::Plan)),
                revision: crate::domain::planner::revision_of(item),
                shape: crate::domain::plan_card::PlanShape::of(&order.flow),
            }))
        }
        Role::Cause | Role::Design | Role::Brainstorm => {
            let copies = match role {
                Role::Design => Some(copies_folder_on(client, &facts.id).await?),
                Role::Cause | Role::Plan | Role::Brainstorm => None,
            };
            // The Agent has no `gh` (P1 Task 8): its prompt holds the issue's text the start
            // read, in a fence of its own, new per start.
            let fence = fence_id()?;
            let issue = read.issue.map(|facts| IssueData {
                facts,
                pr: None,
                fence: &fence,
            });
            agent_prompt(
                item,
                clone,
                &order.flow,
                role,
                &facts.answers,
                &facts.design_rounds,
                copies.as_deref(),
                issue.as_ref(),
                read.setup,
            )
        }
    }
}

/// The folder of `item`'s local design copies on `client`'s host
/// (`design_check::copies_folder`, in its stage folder), made by staging its note there.
///
/// # Errors
///
/// Why the stage call failed, or named no path.
pub(super) async fn copies_folder_on(
    client: &HostClient,
    item: &ItemId,
) -> Result<PathBuf, String> {
    let paths = client
        .stage(
            &copies_folder(item),
            &[(FOLDER_NOTE, FOLDER_NOTE_TEXT.as_bytes())],
        )
        .await
        .map_err(|error| format!("the design copies folder did not stage: {error}"))?;
    paths
        .first()
        .and_then(|note| note.parent())
        .map(Path::to_path_buf)
        .ok_or_else(|| "the stage call named no path".to_owned())
}

/// A host [`ready_item_host`] found: the host, the clone on it, its live client, and the
/// [`SessionLock`] of a session there ([`session_lock`]), which every start and resume passes
/// (P1 Task 8).
pub(super) struct ReadyHost {
    pub(super) host: HostName,
    pub(super) clone: PathBuf,
    pub(super) client: HostClient,
    pub(super) lock: SessionLock,
    /// The host user's home folder (the clean up's no-hooks folder is under it).
    pub(super) home: PathBuf,
}

/// The host of `repo`'s clone once it is up with a live client, on the Item's machine
/// `preferred` when it holds the clone (`Item::machine`: where its start was sent, P3 Task 7, or
/// the one its start card's row chose, D14), else on the first that holds it. Every Worker step
/// of an Item (its start, stop, resume, relay, clean up, log purge, dev server) runs through it,
/// so it never moves to "the first machine with the clone" while its own is down: a host that
/// is down is waited for, as a rating waits (no failure).
///
/// # Errors
///
/// No host holds the clone, its host cannot run `claude`, or the hosts stopped.
pub(super) async fn ready_item_host(
    hosts: &HostTokens,
    repo: &RepoName,
    preferred: Option<&HostName>,
) -> Result<ReadyHost, String> {
    let mut hosts = hosts.clone();
    let mut owed_until = None;
    loop {
        match hosts.rating_host_on(repo, preferred) {
            RatingHost::Ready {
                host,
                clone,
                client,
                tools,
            } => {
                return Ok(ReadyHost {
                    host,
                    clone,
                    client,
                    lock: session_lock(&tools.home),
                    home: tools.home,
                });
            }
            // The Item's own machine before its first scan (a restart, P3 Task 7): waited for
            // as a cold host is, bounded, never moved to another machine.
            RatingHost::Down { host } if preferred == Some(&host) && !hosts.has_scanned(&host) => {
                let until = *owed_until
                    .get_or_insert_with(|| tokio::time::Instant::now() + hosts.scan_owed_wait());
                match tokio::time::timeout_at(until, hosts.changed()).await {
                    Ok(true) => {}
                    Ok(false) => return Err("the hosts stopped".to_owned()),
                    Err(_) => return Err(format!("host {host} has not scanned its clones")),
                }
            }
            RatingHost::Down { .. } => {
                if !hosts.changed().await {
                    return Err("the hosts stopped".to_owned());
                }
            }
            RatingHost::Unfit { reason, .. } => return Err(reason),
            // The Item's machine scanned without the clone, or left the list: never another.
            RatingHost::NoClone if preferred.is_some() => {
                return Err(crate::host::no_clone_reason(preferred));
            }
            // A host with no scan yet may hold it: a resumed Run hands its Workers' work out
            // while a cold host comes up, and a failure here would lose the Worker. Bounded: a
            // host may never scan, and then the Item says why and `retry` tries again.
            RatingHost::NoClone => {
                let Some(owed) = hosts.owes_a_scan() else {
                    return Err("no host holds a clone".to_owned());
                };
                let until = *owed_until
                    .get_or_insert_with(|| tokio::time::Instant::now() + hosts.scan_owed_wait());
                match tokio::time::timeout_at(until, hosts.changed()).await {
                    Ok(true) => {}
                    Ok(false) => return Err("the hosts stopped".to_owned()),
                    Err(_) => return Err(format!("host {owed} has not scanned its clones")),
                }
            }
        }
    }
}

/// The [`SessionLock`] of a session on a host whose user's home is `home`. The lock wins
/// over a `GIT_CONFIG_COUNT` the user set: the session's `--settings` replace it, and the
/// engine's own environment holding one is logged (the shared `--bg` daemon of a local host
/// may hold it too; a remote host's is not read).
pub(super) fn session_lock(home: &Path) -> SessionLock {
    if let Some(count) = std::env::var_os("GIT_CONFIG_COUNT") {
        tracing::info!(
            count = %count.to_string_lossy(),
            "GIT_CONFIG_COUNT is set: the session lock replaces it in the agent's session"
        );
    }
    SessionLock::on_host(home)
}

/// What [`start_worker`] came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Started {
    /// The Worker's row: a live one the one rule adopted (`adopted`, no `--bg` ran), or the
    /// row of the session this `--bg` started.
    Row {
        /// The job id.
        id: String,
        /// The session's id.
        session_id: String,
        /// Whether the one rule adopted it.
        adopted: bool,
    },
    /// The `--bg` said "Workspace not trusted".
    Untrusted,
    /// The start failed, with why (stderr's last line, or what was missing).
    Failed(String),
    /// The host went during the start; `bg_ran` once the `--bg` was sent, so the caller
    /// counts a row the next try adopts as this start's own.
    HostLost {
        /// Whether the `--bg` was sent.
        bg_ran: bool,
        /// The job id the `--bg` printed, when it printed one before the host went: the next
        /// try adopts that row exactly, before any name or time rule.
        id: Option<String>,
    },
}

/// What the `--bg` printed that says the clone is not trusted (claim 2).
const NOT_TRUSTED: &str = "Workspace not trusted";

/// How long the agents list may take.
const AGENTS_TIMEOUT: Duration = Duration::from_secs(20);

/// How often the row wait reads the agents list.
const ROW_POLL: Duration = Duration::from_secs(1);

/// The most stdout a `--bg` or an agents list may print.
const MAX_OUT: usize = 4 * 1024 * 1024;

/// One start of `start` on `client`'s host (spec §1): the one rule first (the agents list in
/// the clone; a live background row named as the Worker under the clone, whose id is not
/// `stored`, the Item's earlier `worker.id`, is adopted and no `--bg` runs), then
/// `start_argv` with the prompt on stdin (`detached`), its id read from stdout's first line,
/// then the agents list every second for up to [`ROW_WAIT`] until that id's row shows.
/// An agents list that does not read, or a row without its `sessionId` yet, is read again
/// until the same deadline: a start is never made blind.
///
/// `orphan` (`StartOrder.orphan`: a start an engine died in, or a `retry`'s first start
/// again, whose `--bg` may have run; or this start's retry after a lost host once its `--bg`
/// ran): the newest live row by name under the clone is this start's own whatever its turn,
/// so a Worker that finished meanwhile is adopted and its tail read through the result
/// rules, never started twice. Else, with no `stored` id, a row whose turn ended is never
/// adopted (Task 14 review). Whatever the case, only rows that started at or after
/// `began_at` (the Run's `beganAt`) less `agents::CLOCK_SKEW` are candidates
/// (`agents::started_since`): an earlier Run's row of the same name is never adopted. An
/// orphan that finds only a live row of the name with no `startedAt` (`agents::ageless`)
/// reads again until [`ROW_WAIT`], then fails with why: never a second `--bg` beside it.
///
/// `bg_id`: the id this start's `--bg` printed before its host went (a retry's): that row is
/// adopted exactly, before any name or time rule; a list that does not name it falls back to
/// the rules above, and when they adopt nothing it is read again until [`ROW_WAIT`], then the
/// start fails: never a second `--bg`.
pub(crate) async fn start_worker(
    client: &HostClient,
    start: &StartCall,
    stored: Option<&str>,
    orphan: bool,
    began_at: Option<u64>,
    bg_id: Option<&str>,
) -> Started {
    let deadline = Instant::now() + ROW_WAIT;
    loop {
        let listed = match rows_within(client, &start.clone, ROW_WAIT).await {
            Ok(rows) => rows,
            Err(Ran::Lost) => {
                return Started::HostLost {
                    bg_ran: false,
                    id: None,
                };
            }
            Err(Ran::Failed(reason)) => return Started::Failed(reason),
        };
        let rows = started_since(&listed, began_at);
        let name = start.name.as_str();
        // The row of the id this start's `--bg` printed before the host went is its own,
        // whatever its name, time or turn.
        let own = bg_id.and_then(|id| listed.iter().find(|row| row.id == id));
        let row = if own.is_some() {
            own
        } else if stored.is_some() || orphan {
            let row = adoptable(&rows, name, &start.clone, stored);
            // A row of the name with no startedAt may be the orphan's own: never a `--bg`
            // beside it. Read again until the deadline (it may show its time), then fail.
            if orphan
                && row.is_none()
                && let Some(ageless) = ageless(&listed, name, &start.clone, stored)
            {
                if Instant::now() + ROW_POLL <= deadline {
                    sleep(ROW_POLL).await;
                    continue;
                }
                return Started::Failed(format!(
                    "the live row {} of {} showed no startedAt within {} s: it may be this start's own",
                    ageless.id,
                    start.name,
                    ROW_WAIT.as_secs()
                ));
            }
            row
        } else {
            // An earlier Run's finished Worker of the same name is no start of this one; a
            // row only its tail tells is read again until its tail reads: never a `--bg`
            // beside a held call.
            let tail = match told_tail(client, adoptable(&rows, name, &start.clone, None)).await {
                Ok(tail) => tail,
                Err(Ran::Lost) => {
                    return Started::HostLost {
                        bg_ran: false,
                        id: None,
                    };
                }
                Err(Ran::Failed(_)) if Instant::now() + ROW_POLL <= deadline => {
                    sleep(ROW_POLL).await;
                    continue;
                }
                Err(Ran::Failed(reason)) => {
                    return Started::Failed(format!(
                        "the transcript of the live row of {} did not read within {} s: {reason}",
                        start.name,
                        ROW_WAIT.as_secs()
                    ));
                }
            };
            adoptable_unstored(&rows, name, &start.clone, tail.as_ref())
        };
        let Some(row) = row else {
            // The id this start's `--bg` printed names a Worker that may be running: a list
            // that does not show it yet (or any row the rules adopt) is read again until the
            // deadline, then the start fails: never a second `--bg` beside it.
            if let Some(id) = bg_id {
                if Instant::now() + ROW_POLL <= deadline {
                    sleep(ROW_POLL).await;
                    continue;
                }
                return Started::Failed(format!(
                    "the row {id} that the --bg of {} printed did not show within {} s",
                    start.name,
                    ROW_WAIT.as_secs()
                ));
            }
            break;
        };
        // A row without its sessionId yet is read again: never a second `--bg` beside it.
        if row.session_id.is_none() && Instant::now() + ROW_POLL <= deadline {
            sleep(ROW_POLL).await;
            continue;
        }
        return match row_ids(row) {
            Some((id, session_id)) => Started::Row {
                id,
                session_id,
                adopted: true,
            },
            None if row.session_id.is_none() => Started::Failed(format!(
                "the live row of {} showed no sessionId within {} s",
                start.name,
                ROW_WAIT.as_secs()
            )),
            None => Started::Failed(format!(
                "the live row of {} holds an id that may not go on a command line",
                start.name
            )),
        };
    }
    bg_started(client, start).await
}

/// A start's `--bg` (no row was adopted) and the wait for its row: [`Started::Row`] not
/// adopted, else why; a lost host after the id printed carries that id to the retry.
async fn bg_started(client: &HostClient, start: &StartCall) -> Started {
    let id = match background(client, start).await {
        Bg::Id(id) => id,
        Bg::Untrusted => return Started::Untrusted,
        Bg::Failed(reason) => return Started::Failed(reason),
        Bg::Lost => {
            return Started::HostLost {
                bg_ran: true,
                id: None,
            };
        }
    };
    match row_shows(client, &start.clone, &id).await {
        Ok((id, session_id)) => Started::Row {
            id,
            session_id,
            adopted: false,
        },
        Err(Ran::Lost) => Started::HostLost {
            bg_ran: true,
            id: Some(id),
        },
        Err(Ran::Failed(reason)) => Started::Failed(reason),
    }
}

/// The agents list in `clone`, read every second for up to [`ROW_WAIT`] until the row of
/// job `id` shows with a sessionId: its id and sessionId. A list that does not read is read
/// again until the same deadline; its reason goes with the failure.
async fn row_shows(
    client: &HostClient,
    clone: &std::path::Path,
    id: &str,
) -> Result<(String, String), Ran> {
    let deadline = Instant::now() + ROW_WAIT;
    let mut unread: Option<String>;
    loop {
        match agents(client, clone).await {
            Ok(rows) => {
                if let Some(ids) = rows.iter().find(|row| row.id == id).and_then(row_ids) {
                    return Ok(ids);
                }
                unread = None;
            }
            Err(Ran::Lost) => return Err(Ran::Lost),
            Err(Ran::Failed(reason)) => unread = Some(reason),
        }
        if Instant::now() + ROW_POLL > deadline {
            let shown = format!(
                "the session's row did not show within {} s",
                ROW_WAIT.as_secs()
            );
            // A list that never read is no row that never showed: its reason goes with it.
            return Err(Ran::Failed(match unread {
                Some(reason) => format!("{shown}: the agents list did not read: {reason}"),
                None => shown,
            }));
        }
        sleep(ROW_POLL).await;
    }
}

/// The transcript tail of `row` when its tail tells where its turn is ([`tail_decides`]: a
/// wordless `blocked` row, claude 2.1.318's ended turn or the Mac's held call, and a
/// `working`/`idle` row, booting or ended); none for any other row. A tail that does not
/// read (no sessionId or cwd yet, a failed call) is `Ran::Failed` with why, a lost host
/// `Ran::Lost`: a start reads it again until its deadline, the board step adopts nothing
/// blind ([`told_read`]).
async fn told_tail(
    client: &HostClient,
    row: Option<&AgentRow>,
) -> Result<Option<TranscriptTail>, Ran> {
    let Some(row) = row.filter(|row| tail_decides(row)) else {
        return Ok(None);
    };
    let (Some(session_id), Some(cwd)) = (row.session_id.as_deref(), row.cwd.as_deref()) else {
        return Err(Ran::Failed(
            "the row shows no sessionId or cwd yet".to_owned(),
        ));
    };
    let read = client.transcript(session_id, cwd).await;
    if let Err(error) = &read {
        tracing::warn!(id = row.id, %error, "the tail of a row its tail tells did not read");
    }
    told_read(row, read)
}

/// What the transcript read `read` of `row` (one [`tail_decides`]) tells the adoption: a
/// found tail decides; a transcript not found is `Ran::Failed` for a wordless `blocked` row
/// (never adopted blind), but none for a `working`/`idle` one (a booting session writes its
/// transcript late: adopted as a working one); a failed call is `Ran::Failed` for both, so
/// a stale `PR:` of an earlier Run is never adopted on a read that failed; a lost host is
/// `Ran::Lost`.
fn told_read(
    row: &AgentRow,
    read: Result<TranscriptTail, HostError>,
) -> Result<Option<TranscriptTail>, Ran> {
    match read {
        Ok(tail) if tail.found => Ok(Some(tail)),
        Ok(_) if !told_by_tail(row) => Ok(None),
        Ok(_) => Err(Ran::Failed("the transcript was not found".to_owned())),
        Err(HostError::Gone { .. }) => Err(Ran::Lost),
        Err(error) => Err(Ran::Failed(format!("the transcript call failed: {error}"))),
    }
}

/// A row's id and sessionId, when both may go on a command line.
fn row_ids(row: &AgentRow) -> Option<(String, String)> {
    let session_id = row.session_id.as_deref()?;
    (is_claude_id(&row.id) && is_claude_id(session_id))
        .then(|| (row.id.clone(), session_id.to_owned()))
}

/// Why a call gave no answer.
pub(super) enum Ran {
    /// The host went.
    Lost,
    /// The call failed, with why.
    Failed(String),
}

/// What the `--bg` came to.
enum Bg {
    Id(String),
    Untrusted,
    Failed(String),
    Lost,
}

/// The agents list, read again until it reads or `wait` passed.
async fn rows_within(
    client: &HostClient,
    clone: &std::path::Path,
    wait: Duration,
) -> Result<Vec<AgentRow>, Ran> {
    let deadline = Instant::now() + wait;
    loop {
        match agents(client, clone).await {
            Ok(rows) => return Ok(rows),
            Err(Ran::Lost) => return Err(Ran::Lost),
            Err(Ran::Failed(reason)) if Instant::now() + ROW_POLL > deadline => {
                return Err(Ran::Failed(reason));
            }
            Err(Ran::Failed(_)) => sleep(ROW_POLL).await,
        }
    }
}

/// One read of `claude agents --json --all` in `clone` (the agents poll's, and the sweep's,
/// `work::sweep`).
pub(super) async fn agents(
    client: &HostClient,
    clone: &std::path::Path,
) -> Result<Vec<AgentRow>, Ran> {
    let argv = AGENTS_ARGV.iter().map(|arg| (*arg).to_owned()).collect();
    let out = run(client, Exec::fixed(argv, clone, AGENTS_TIMEOUT)).await?;
    if out.late || out.code != Some(0) {
        return Err(Ran::Failed(out.why("claude agents")));
    }
    let text = String::from_utf8(out.stdout)
        .map_err(|_| Ran::Failed("the agents list is not UTF-8".to_owned()))?;
    let read = parse_rows(&text).map_err(|error| Ran::Failed(error.to_string()))?;
    if read.dropped > 0 {
        tracing::warn!(
            clone = %clone.display(),
            dropped = read.dropped,
            "background rows without a string id in the agents list: dropped"
        );
    }
    Ok(read.rows)
}

/// The `--bg` of `start`: the prompt on stdin, in a session of its own.
async fn background(client: &HostClient, start: &StartCall) -> Bg {
    let argv = start_argv(
        &start.name,
        start.tier,
        CliAgent::Claude,
        &start.lock,
        &start.permissions,
    );
    bg(client, argv, &start.clone, &start.prompt, start.timeout).await
}

/// A `claude --bg` form `argv` in `cwd` with `stdin`, in a session of its own: the id its
/// first stdout line prints.
async fn bg(
    client: &HostClient,
    argv: Vec<String>,
    cwd: &std::path::Path,
    stdin: &str,
    timeout: Duration,
) -> Bg {
    let exec = Exec {
        stdin: Some(STANDARD.encode(stdin)),
        detached: true,
        ..Exec::fixed(argv, cwd, timeout)
    };
    let out = match run(client, exec).await {
        Ok(out) => out,
        Err(Ran::Lost) => return Bg::Lost,
        Err(Ran::Failed(reason)) => return Bg::Failed(reason),
    };
    if String::from_utf8_lossy(&out.stderr).contains(NOT_TRUSTED) {
        return Bg::Untrusted;
    }
    if out.late {
        return Bg::Failed(format!(
            "claude --bg ran past its {} s timeout",
            timeout.as_secs()
        ));
    }
    if out.code != Some(0) {
        return Bg::Failed(out.why("claude --bg"));
    }
    match std::str::from_utf8(&out.stdout)
        .ok()
        .and_then(backgrounded_id)
    {
        Some(id) => Bg::Id(id.to_owned()),
        None => Bg::Failed(
            last_line(&out.stderr).unwrap_or_else(|| "claude --bg printed no id".to_owned()),
        ),
    }
}

/// A [`Work::Stop`](crate::domain::Work::Stop) as the actor hands it to the Run: the
/// Worker's job id, its Item's repository (whose clone's host runs the stop) and the work
/// that waits on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StopOrder {
    /// The Item.
    pub item: ItemId,
    /// Its repository.
    pub repo: RepoName,
    /// The Worker's job id.
    pub id: String,
    /// What runs once the stop is confirmed.
    pub then: Option<Box<Work>>,
    /// The machine the Item's work runs on (`Item::machine`, P3 Task 7); none: the first
    /// machine that holds the clone.
    pub host: Option<HostName>,
}

/// A [`Work::CleanUp`](crate::domain::Work::CleanUp) as the actor hands it to the Run: the
/// Item's repository, whose clone's host runs it, and the work's own facts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanUpOrder {
    /// The Item.
    pub item: ItemId,
    /// Its repository.
    pub repo: RepoName,
    /// The Worker whose worktree and branch go.
    pub name: WorkerName,
    /// The worktree's branch (`clean_up::branch_of`): the Item's own branch the Setup's
    /// pattern named (issue #89), else `worktree-<name>`.
    pub branch: String,
    /// Every job id of its session rows (`clean_up::session_ids`): each is stopped, then
    /// removed (`claude rm`).
    pub ids: Vec<String>,
    /// The helper stage folders the record names for this worktree (`clean_up::stages_of`,
    /// bounded resources Ruling R1): each is unstaged once the worktree is removed.
    pub stages: Vec<String>,
    /// What its commits are judged against.
    pub base: Base,
    /// The card's Remove: no reads.
    pub force: bool,
    /// Step 15 set to Ask me (P4 Task 4): a worktree that holds nothing asks the card too.
    pub ask: bool,
    /// The repository's Setup's files to copy (`repo_setup::copied_in`): put in on purpose,
    /// never work that is not pushed.
    pub files_to_copy: Vec<String>,
    /// The ignored files the agent left in this worktree at the engine's last checks run
    /// (`clean_up::IgnoredAtChecks::agents_of`, Ruling R46): only these of its ignored files
    /// count; none when no checks ran there, and every ignored file counts.
    pub ignored: Option<Vec<String>>,
    /// The machine the Item's work runs on (`Item::machine`, P3 Task 7); none: the first
    /// machine that holds the clone.
    pub host: Option<HostName>,
}

/// A [`Work::PurgeLog`](crate::domain::Work::PurgeLog) as the actor hands it to the Run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PurgeOrder {
    /// The Item.
    pub item: ItemId,
    /// Its repository, whose clone's host holds the logs.
    pub repo: RepoName,
    /// The Worker or Agent whose worktree the sessions ran in.
    pub name: WorkerName,
    /// The sessions' ids.
    pub session_ids: Vec<String>,
    /// The machine the Item's work runs on (`Item::machine`, P3 Task 7); none: the first
    /// machine that holds the clone.
    pub host: Option<HostName>,
}

impl PurgeOrder {
    /// The order of a [`Work::PurgeLog`](crate::domain::Work::PurgeLog); none for any other work.
    #[must_use]
    pub(crate) fn of(work: crate::domain::Work) -> Option<Self> {
        match work {
            crate::domain::Work::PurgeLog {
                item,
                repo,
                name,
                session_ids,
                host,
            } => Some(Self {
                item,
                repo,
                name,
                session_ids,
                host,
            }),
            _ => None,
        }
    }
}

/// The purge of `order`'s session logs in `clone` (spec §5.6, fact F13): for each session, the
/// helper's `purge` of its transcript in the slug folder of the Worker's worktree
/// (`<clone>/.claude/worktrees/<name>`, the folder the session ran in, fact F16), never another
/// folder's: how many sessions' logs the host held and deleted (0 when none was there).
///
/// # Errors
/// Why a session's purge failed (the host went, a delete failed); the sessions before it stay
/// purged, and the next Board commit sends them all again.
pub(super) async fn purge_logs(
    client: &HostClient,
    clone: &Path,
    order: &PurgeOrder,
) -> Result<u32, String> {
    let cwd = worktree_of(clone, &order.name);
    let mut deleted = 0_u32;
    for session in &order.session_ids {
        let removed = client
            .purge(session, &cwd)
            .await
            .map_err(|error| format!("session {session} was not purged: {error}"))?;
        // The slug folder left empty is no session's log: only its file or its own folder count.
        let file = format!("{session}.jsonl");
        let own = removed.iter().any(|path| {
            path.file_name()
                .is_some_and(|name| name == file.as_str() || name == session.as_str())
        });
        if own {
            deleted = deleted.saturating_add(1);
        }
        tracing::debug!(item = %order.item, session, removed = removed.len(), "session log purged");
    }
    Ok(deleted)
}

/// What a clean up on a host came to; [`Cleaned::Lost`] when the host went before anything
/// was removed for sure (the caller runs it again).
pub(super) enum Cleaned {
    /// What to send: removed, not pushed, or why it did not run; and the lines of the session
    /// rows that stayed (`clean_up::rm_refused`).
    Done(Result<CleanUp, String>, Vec<String>),
    /// The host went.
    Lost,
}

/// A [`Cleaned::Done`] with no session row left over.
fn ended(outcome: Result<CleanUp, String>) -> Cleaned {
    Cleaned::Done(outcome, Vec::new())
}

/// Why the engine's QA server did not start when its order has no command: the Setup no longer
/// runs a dev server for the change (bounded resources, Task 11).
pub(super) const NO_QA_SERVER: &str = "the Setup runs no dev server for this change";

/// How long one call of the clean up may take.
const CLEAN_UP_TIMEOUT: Duration = Duration::from_secs(60);

/// The wait before an `rm` that refused for another reason is sent once more (fact F11: a relay
/// copy and its original share a worktree; a plain retry worked).
const RM_RETRY_AFTER: Duration = Duration::from_secs(5);

/// The most stdout one clean-up read keeps (a status, a count), as a diff read's.
const CLEAN_UP_READ_BYTES: usize = 1024 * 1024;

/// The clean up's `not_pushed` answer, which asks the Keep or Remove card, with the worktree's
/// path and its line counts (a count that does not read never fails the clean up).
async fn asks(
    client: &HostClient,
    (worktree, there): (&Path, bool),
    hooks: &Path,
    not_pushed: CleanUp,
) -> Cleaned {
    let numstat = if there {
        git_read(client, worktree, hardened(numstat_argv(), hooks)).await
    } else {
        None
    };
    ended(Ok(not_pushed.read_in(worktree, numstat)))
}

/// The clean up of `order` in `clone` (spec §5.6, Ruling P6, user-flow P2 Task 10). First each
/// session row (`order.ids`) is stopped (`claude stop`, its exit code never a failure: an `rm`
/// during start-up leaves the worktree behind, fact F11 c). Then where the worktree
/// (`<clone>/.claude/worktrees/<name>`) is: its `.git` read; a folder there with no `.git` is
/// `Err` ([`NOT_A_WORKTREE`]) before any read, since git would read the clone around it (fix
/// round 1). Unless `force`: with its `.git`, the two reads in the worktree, its status and
/// the commits past the base (a PR's pushed head, or the clone's `HEAD` read first); with the
/// folder gone, the branch's commits past it read in the clone (no branch: nothing to judge).
/// A count that does not read (a head the clone does not hold: GitHub's "Update branch")
/// fetches the head (`fetch_argv`) and counts once more (final review 4 b). A read failing is
/// `Err` with why, and a [`CleanUp::NotPushed`] is sent with the worktree's path and its
/// `numstat_argv` read (none when it fails, never a failure of the clean up): nothing is
/// removed, no `rm`, no discard, no reset. With its `.git` there, the worktree's own branch is
/// read first (`own_branch`: the Worker makes one, its prompt says so; never the default
/// branch, final review 4 a). Then each session row is removed ([`remove_row`]: an unpushed
/// refusal discarded with its value, uncommitted changes reset and cleaned, another refusal
/// sent once more after [`RM_RETRY_AFTER`]); then, in the clone, the worktree removed while
/// its `.git` is still there (`remove_argv`, past the stopped session's lock), the branch
/// (`delete_argvs`: `claude`'s, the pattern's (issue #89) and the Worker's own; for each a
/// "not found" counts as done), `git worktree prune`; any of the git steps failing is `Err`. A row that
/// stayed is sent `rm` once more after them (it drops the job row once the worktree is gone,
/// fact F8); one that stays still is its line (`rm_refused`). Last, each stage folder the record
/// names for it is unstaged ([`unstaged`], bounded resources Ruling R1), one that stays its line
/// too: a removal with such lines keeps the record open (`rules::cleaned_up`, Ruling R24). Every git call of it runs
/// [`hardened`] with `hooks` (the host's no-hooks folder): no hook and no file monitor of the
/// agent's (final review I5).
pub(super) async fn clean_up_worktree(
    client: &HostClient,
    clone: &Path,
    hooks: &Path,
    order: &CleanUpOrder,
) -> Cleaned {
    let worktree = worktree_of(clone, &order.name);
    for id in &order.ids {
        let Some(argv) = crate::domain::worker::stop_argv(id) else {
            continue;
        };
        if let Err(Ran::Lost) = run(client, Exec::fixed(argv, clone, CLEAN_UP_TIMEOUT)).await {
            return Cleaned::Lost;
        }
    }
    let there = match worktree_there(client, &worktree).await {
        Ok(there) => there,
        Err(cleaned) => return cleaned,
    };
    let exists = hardened(EXISTS_ARGV.map(str::to_owned).to_vec(), hooks);
    if !there && git_read(client, &worktree, exists).await.is_some() {
        return ended(Err(NOT_A_WORKTREE.to_owned()));
    }
    // Before `claude rm`, which removes a clean worktree whole.
    let own = if there {
        workers_own_branch(client, (clone, &worktree), hooks, &order.name).await
    } else {
        None
    };
    if !order.force {
        let head = match base_head(client, clone, hooks, &order.base).await {
            Ok(head) => head,
            Err(Judged::Lost) => return Cleaned::Lost,
            Err(Judged::Unread(reason)) => return ended(Err(reason)),
            Err(_) => return ended(Err("its base did not read".to_owned())),
        };
        let judged = if there {
            judge_worktree(client, &worktree, hooks, order, &head).await
        } else {
            judge_branch(client, clone, hooks, order, &head).await
        };
        match judged {
            // Step 15 set to Ask me (P4 Task 4): the card asks for a worktree that holds nothing.
            Judged::Removable if order.ask => {
                return asks(client, (&worktree, there), hooks, CleanUp::nothing()).await;
            }
            Judged::Removable => {}
            Judged::Not(not_pushed) => {
                return asks(client, (&worktree, there), hooks, not_pushed).await;
            }
            Judged::Unread(reason) => return ended(Err(reason)),
            Judged::Lost => return Cleaned::Lost,
        }
    }
    let mut stayed: Vec<(&str, String)> = Vec::new();
    for id in &order.ids {
        match remove_row(client, (clone, &worktree), hooks, id).await {
            Ok(Row::Removed) => {}
            Ok(Row::Stayed(first)) => stayed.push((id, first)),
            Err(()) => return Cleaned::Lost,
        }
    }
    // `claude rm` may have removed a clean worktree whole: read again.
    let there = there
        && match worktree_there(client, &worktree).await {
            Ok(there) => there,
            Err(cleaned) => return cleaned,
        };
    if there {
        let argv = remove_argv(&worktree);
        match git_step(client, clone, hooks, argv, "git worktree remove").await {
            Ok(None) => {}
            Ok(Some(why)) => return ended(Err(why)),
            Err(()) => return Cleaned::Lost,
        }
    }
    for argv in delete_argvs(&order.name, &order.branch, own.as_deref()) {
        match git_step(client, clone, hooks, argv, "git branch -D").await {
            Ok(Some(why)) if !branch_was_gone(&why) => return ended(Err(why)),
            Ok(_) => {}
            Err(()) => return Cleaned::Lost,
        }
    }
    let prune = PRUNE_ARGV.iter().map(|word| (*word).to_owned()).collect();
    match git_step(client, clone, hooks, prune, "git worktree prune").await {
        Ok(None) => {}
        Ok(Some(why)) => return ended(Err(why)),
        Err(()) => return Cleaned::Lost,
    }
    let mut refused = Vec::new();
    for (id, first) in stayed {
        // The job row only: the worktree and its branch are gone whatever it says.
        let last = match rm_once(client, clone, rm_argv(id), id).await {
            Ok((RmAnswer::Removed | RmAnswer::Gone, _)) => continue,
            Ok((_, last)) => last,
            Err(Ran::Failed(_)) => first,
            Err(Ran::Lost) => return Cleaned::Lost,
        };
        tracing::warn!(item = %order.item, id, why = last, "a session row stayed");
        refused.push(rm_refused(id, &last));
    }
    match unstaged(client, order).await {
        Ok(stayed) => refused.extend(stayed),
        Err(()) => return Cleaned::Lost,
    }
    Cleaned::Done(Ok(CleanUp::Removed), refused)
}

/// Each stage folder of `order` unstaged on `client`'s host (bounded resources, Ruling R1),
/// once its worktree is gone: a folder that is not there is no error, and one that does not go
/// is logged and is its line (`clean_up::stage_stayed`), so the record stays open (final review
/// I7, Ruling R24: the worktree is removed all the same; the sweep lists the folder). `Err` when
/// the host went: the clean up runs again, and finds the worktree gone.
async fn unstaged(client: &HostClient, order: &CleanUpOrder) -> Result<Vec<String>, ()> {
    let mut stayed = Vec::new();
    for folder in &order.stages {
        if let Err(error) = client.unstage(folder).await {
            if client.is_closed() {
                return Err(());
            }
            tracing::warn!(item = %order.item, folder, %error, "a stage folder stayed");
            stayed.push(crate::domain::clean_up::stage_stayed(
                folder,
                &error.to_string(),
            ));
        }
    }
    Ok(stayed)
}

/// Whether `worktree`'s `.git` is there; `Err` with what to send when it did not read.
async fn worktree_there(client: &HostClient, worktree: &Path) -> Result<bool, Cleaned> {
    match client
        .read(&crate::domain::path_on(worktree, ".git"), 4096)
        .await
    {
        Ok(found) => Ok(found.is_some()),
        Err(_) if client.is_closed() => Err(Cleaned::Lost),
        Err(error) => Err(ended(Err(format!("its worktree did not read: {error}")))),
    }
}

/// The commit `base` names: a PR's pushed head as it is (`""` when not known), or the clone's
/// `HEAD` read in `clone` ([`CLONE_HEAD_ARGV`]); `Err` when that did not read.
async fn base_head(
    client: &HostClient,
    clone: &Path,
    hooks: &Path,
    base: &Base,
) -> Result<String, Judged> {
    match base {
        Base::PrHead(head) => Ok(head.clone()),
        Base::CloneHead => {
            let argv = CLONE_HEAD_ARGV.map(str::to_owned).to_vec();
            match clean_up_read(client, clone, hooks, argv).await {
                Ok(Some(read)) => Ok(read.trim().to_owned()),
                Ok(None) => Err(Judged::Unread("the clone's HEAD did not read".to_owned())),
                Err(()) => Err(Judged::Lost),
            }
        }
    }
}

/// What came of a session row's removal.
enum Row {
    /// It is gone (or was never there).
    Removed,
    /// It stayed, with its last answer's first line.
    Stayed(String),
}

/// One `argv` (an `rm`), its answer read ([`rm_answer`] of `id`) with its first line; `Err`
/// when it did not run.
async fn rm_once(
    client: &HostClient,
    clone: &Path,
    argv: Option<Vec<String>>,
    id: &str,
) -> Result<(RmAnswer, String), Ran> {
    let Some(argv) = argv else {
        return Err(Ran::Failed(format!("{id} may not go on a command line")));
    };
    let out = run(client, Exec::fixed(argv, clone, CLEAN_UP_TIMEOUT)).await?;
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    Ok((rm_answer(id, out.code, &text), first_line(&text)))
}

/// The removal of session row `id` (user-flow P2 Task 10, fact F11), only once the clean up
/// removes the worktree: `claude rm <id>`; an unpushed refusal sent again with its value
/// (`discard_argv`); uncommitted changes reset and cleaned in `worktree` while its `.git` is
/// there (a relay copy's shared worktree may be gone already), then `rm` again; any other
/// refusal sent once more after [`RM_RETRY_AFTER`]. Each way once. `Err` when the host went.
async fn remove_row(
    client: &HostClient,
    (clone, worktree): (&Path, &Path),
    hooks: &Path,
    id: &str,
) -> Result<Row, ()> {
    let (mut discarded, mut reset, mut retried) = (false, false, false);
    let mut argv = rm_argv(id);
    loop {
        let (answer, first) = match rm_once(client, clone, argv.clone(), id).await {
            Ok(answer) => answer,
            Err(Ran::Lost) => return Err(()),
            Err(Ran::Failed(reason)) => return Ok(Row::Stayed(reason)),
        };
        match answer {
            RmAnswer::Removed | RmAnswer::Gone => return Ok(Row::Removed),
            RmAnswer::Unpushed { discard } if !discarded => {
                discarded = true;
                argv = discard_argv(id, &discard);
            }
            RmAnswer::Uncommitted if !reset => {
                reset = true;
                let there = match worktree_there(client, worktree).await {
                    Ok(there) => there,
                    Err(Cleaned::Lost) => return Err(()),
                    Err(_) => false,
                };
                if there {
                    for step in [RESET_ARGV, CLEAN_ARGV] {
                        let argv = step.map(str::to_owned).to_vec();
                        match git_step(client, worktree, hooks, argv, "git reset").await {
                            Ok(None) => {}
                            Ok(Some(why)) => tracing::info!(id, why, "a reset before rm failed"),
                            Err(()) => return Err(()),
                        }
                    }
                }
                argv = rm_argv(id);
            }
            RmAnswer::Other(_) if !retried => {
                retried = true;
                tokio::time::sleep(RM_RETRY_AFTER).await;
            }
            RmAnswer::Other(_) | RmAnswer::Unpushed { .. } | RmAnswer::Uncommitted => {
                return Ok(Row::Stayed(first));
            }
        }
    }
}

/// What the reads before a removal say.
enum Judged {
    /// Nothing that is not pushed: it may go.
    Removable,
    /// Work that is not pushed: the card asks.
    Not(CleanUp),
    /// A read failed, with why: nothing is removed.
    Unread(String),
    /// The host went.
    Lost,
}

/// Why the commits past `head` did not read.
fn ahead_unread(head: &str) -> String {
    let head12: String = head.chars().take(12).collect();
    format!("the commits past {head12} did not read")
}

/// The Worker's own branch in `worktree` ([`own_branch`]): its current branch, unless it is
/// detached, `worktree-<name>` or the clone's default branch; none when either read fails.
async fn workers_own_branch(
    client: &HostClient,
    (clone, worktree): (&Path, &Path),
    hooks: &Path,
    name: &WorkerName,
) -> Option<String> {
    let fixed =
        |argv: &[&str]| hardened(argv.iter().map(|word| (*word).to_owned()).collect(), hooks);
    let current = git_read(client, worktree, fixed(&CURRENT_BRANCH_ARGV)).await?;
    let default = git_read(client, clone, fixed(&DEFAULT_BRANCH_ARGV))
        .await
        .and_then(|read| default_branch_of(&read));
    own_branch(&current, name, default.as_deref())
}

/// The commits past `head` (`argv`, a count) read in `cwd`; when the count does not read (a
/// head the clone does not hold), `head` fetched (`fetch_argv`) and the count read once more.
/// `Err` with why when it still does not read, the fetch's failure included: nothing goes.
async fn count_ahead(
    client: &HostClient,
    (cwd, hooks): (&Path, &Path),
    argv: Vec<String>,
    head: &str,
) -> Result<u32, Judged> {
    let count = |argv: Vec<String>| async move {
        clean_up_read(client, cwd, hooks, argv)
            .await
            .map(|out| out.and_then(|out| out.trim().parse::<u32>().ok()))
    };
    match count(argv.clone()).await {
        Ok(Some(ahead)) => return Ok(ahead),
        Ok(None) => {}
        Err(()) => return Err(Judged::Lost),
    }
    let Some(fetch) = fetch_argv(head) else {
        return Err(Judged::Unread(ahead_unread(head)));
    };
    match git_step(client, cwd, hooks, fetch, "git fetch").await {
        Ok(None) => {}
        Ok(Some(why)) => {
            tracing::info!(cwd = %cwd.display(), why, "the pushed head did not fetch");
            return Err(Judged::Unread(ahead_unread(head)));
        }
        Err(()) => return Err(Judged::Lost),
    }
    match count(argv).await {
        Ok(Some(ahead)) => Ok(ahead),
        Ok(None) => Err(Judged::Unread(ahead_unread(head))),
        Err(()) => Err(Judged::Lost),
    }
}

/// A read of the clean up (`argv` in `cwd`): its stdout, none when git did not read it, and
/// `Err` when the host went (P1 Task 16: a machine that goes down is waited for, its clean up
/// run again, never a failure). Run [`hardened`] with `hooks`.
async fn clean_up_read(
    client: &HostClient,
    cwd: &Path,
    hooks: &Path,
    argv: Vec<String>,
) -> Result<Option<String>, ()> {
    match git(client, cwd, hardened(argv, hooks), CLEAN_UP_READ_BYTES).await {
        Git::Out(stdout) => Ok(Some(String::from_utf8_lossy(&stdout).into_owned())),
        Git::Lost => Err(()),
        other => {
            tracing::info!(cwd = %cwd.display(), read = ?other, "a clean-up read did not read");
            Ok(None)
        }
    }
}

/// The two reads in `worktree` (its `.git` there), judged by [`judge`] past `head` (`order`'s
/// base), its files to copy left out and, with its list, the ignored files that are not the
/// agent's.
async fn judge_worktree(
    client: &HostClient,
    worktree: &Path,
    hooks: &Path,
    order: &CleanUpOrder,
    head: &str,
) -> Judged {
    let status = match clean_up_read(client, worktree, hooks, status_argv()).await {
        Ok(Some(status)) => status,
        Ok(None) => return Judged::Unread("git status did not read in its worktree".to_owned()),
        Err(()) => return Judged::Lost,
    };
    let ahead = match ahead_argv(head) {
        Some(argv) => match count_ahead(client, (worktree, hooks), argv, head).await {
            Ok(count) => Some(count),
            Err(judged) => return judged,
        },
        None => None,
    };
    match judge(
        &status,
        ahead,
        (&order.files_to_copy, order.ignored.as_deref()),
    ) {
        CleanUp::Removed => Judged::Removable,
        not_pushed @ CleanUp::NotPushed { .. } => Judged::Not(not_pushed),
    }
}

/// The worktree folder is gone: its branch's commits past the head, read in `clone`. No branch
/// left is nothing to judge; a branch whose commits do not read is never deleted.
async fn judge_branch(
    client: &HostClient,
    clone: &Path,
    hooks: &Path,
    order: &CleanUpOrder,
    head: &str,
) -> Judged {
    let argv = hardened(has_branch_argv(&order.branch), hooks);
    let exec = Exec::fixed(argv, clone, CLEAN_UP_TIMEOUT);
    match run(client, exec).await {
        Ok(out) if out.code == Some(0) => {}
        Ok(out) if out.code == Some(1) => return Judged::Removable,
        Ok(out) => return Judged::Unread(out.why("git rev-parse")),
        Err(Ran::Lost) => return Judged::Lost,
        Err(Ran::Failed(reason)) => return Judged::Unread(reason),
    }
    let ahead = match branch_ahead_argv(head, &order.branch) {
        Some(argv) => match count_ahead(client, (clone, hooks), argv, head).await {
            Ok(count) => Some(count),
            Err(judged) => return judged,
        },
        None => None,
    };
    match judge("", ahead, (&[], None)) {
        CleanUp::Removed => Judged::Removable,
        not_pushed @ CleanUp::NotPushed { .. } => Judged::Not(not_pushed),
    }
}

/// One git step of the clean up, `argv` in `clone` with no prompt and the C locale (its words
/// are read: "not found"): `Ok(None)` on exit 0, `Ok(Some(why))` else (`what` names it when
/// stderr is empty), `Err(())` when the host went. Run [`hardened`] with `hooks`.
async fn git_step(
    client: &HostClient,
    clone: &Path,
    hooks: &Path,
    argv: Vec<String>,
    what: &str,
) -> Result<Option<String>, ()> {
    let argv = hardened(argv, hooks);
    let exec = Exec {
        env: [
            ("GIT_TERMINAL_PROMPT".to_owned(), "0".to_owned()),
            ("LC_ALL".to_owned(), "C".to_owned()),
        ]
        .into(),
        ..Exec::fixed(argv, clone, CLEAN_UP_TIMEOUT)
    };
    match run(client, exec).await {
        Ok(out) if out.code == Some(0) => Ok(None),
        Ok(out) => Ok(Some(out.why(what))),
        Err(Ran::Lost) => Err(()),
        Err(Ran::Failed(reason)) => Ok(Some(format!("{what}: {reason}"))),
    }
}

/// A [`Work::Resume`](crate::domain::Work::Resume) as the actor hands it to the Run: what
/// the store holds of the Worker.
#[derive(Clone, PartialEq, Eq)]
pub struct ResumeOrder {
    /// The Item.
    pub item: ItemId,
    /// Its repository.
    pub repo: RepoName,
    /// The Worker's name (`--name`, the worktree).
    pub name: WorkerName,
    /// The rating's Tier; none for an adopted Worker without one.
    pub tier: Option<Tier>,
    /// The Worker's stored job id: its row, and never adopted (I5).
    pub id: Option<String>,
    /// The session to resume.
    pub session_id: String,
    /// What goes on stdin.
    pub text: String,
    /// When the resume was committed (epoch ms): the one rule adopts no row that started
    /// before it (`agents::started_since`).
    pub since: Option<u64>,
    /// An Allow's grant: the resume is a named copy in the worktree with `--allowedTools
    /// <r1> <r2> --`, or in Safe auto (`relay::relay_argv`), whether or not the row is still
    /// listed.
    pub rule: Option<Grant>,
    /// The repository's permission mode and allow rules as the store holds its Setup when the
    /// resume is ordered (P2 Task 5): every resume passes them (F10).
    pub permissions: SessionPermissions,
    /// The queued docs the resume delivers (Plan 2B Task 6), in order: [`fill_resume`]
    /// stages their attachments and quotes them after `text`.
    pub docs: Vec<QueuedDoc>,
    /// Whether a relaunch hands the resume out again (`Work::Resume.orphan`, Ruling P5-R53):
    /// its call may have run, so [`resume_worker`] adopts a recent copy as its own.
    pub again: bool,
    /// The machine the Item's work runs on (`Item::machine`, P3 Task 7); none: the first
    /// machine that holds the clone.
    pub host: Option<HostName>,
}

/// One queued inbox doc of a delivery, as the actor reads it from the store: the user's
/// words (no staged path yet) and the bytes of each attachment.
#[derive(Clone, PartialEq, Eq)]
pub struct QueuedDoc {
    /// The doc: its attachments are staged under its id.
    pub inbox: InboxId,
    /// Its words, as the Worker reads them.
    pub words: Words,
    /// Its attachments, in order.
    pub attachments: Vec<Attachment>,
    /// Each attachment's bytes; an asset the store no longer holds is missing.
    pub files: BTreeMap<AssetId, Vec<u8>>,
}

/// The stdin of `order`'s resume (Plan 2B Task 6, mirroring [`fill_start`]): each queued
/// doc's attachments staged on the Worker's host (`client`) under the doc's id (`stage`, one
/// call per doc, each file `<asset id>-<name>`), their paths into the doc's [`Words`], then
/// `relay::queue_text` of the order's `text` and the docs. `domain/` never sees a staged path.
///
/// # Errors
///
/// Why the docs cannot go: an attachment is not in the store, or the `stage` call failed.
pub(super) async fn fill_resume(
    client: &HostClient,
    order: &ResumeOrder,
) -> Result<String, String> {
    let mut words = Vec::with_capacity(order.docs.len());
    for doc in &order.docs {
        let mut said = doc.words.clone();
        if !doc.attachments.is_empty() {
            let mut files = Vec::new();
            for attachment in &doc.attachments {
                let bytes = doc.files.get(&attachment.id).ok_or_else(|| {
                    format!("the attachment {} is not in the store", attachment.id)
                })?;
                files.push((
                    staged_name(&attachment.id, &attachment.name),
                    bytes.as_slice(),
                ));
            }
            let files: Vec<(&str, &[u8])> = files
                .iter()
                .map(|(name, bytes)| (name.as_str(), *bytes))
                .collect();
            let paths = client
                .stage(doc.inbox.as_str(), &files)
                .await
                .map_err(|error| format!("the attachments did not stage: {error}"))?;
            match &mut said {
                Words::Answer { staged, .. } | Words::Message { staged, .. } => *staged = paths,
            }
        }
        words.push(said);
    }
    let text = queue_text(&order.text, &words);
    if text.is_empty() {
        // Every queued doc was left out (`resume_order`): an empty stdin says nothing.
        return Err("no text to send: every queued doc was left out".to_owned());
    }
    Ok(text)
}

/// A [`Work::Relay`](crate::domain::Work::Relay) as the actor hands it to the Run: the
/// Worker as the store follows it (none when it has no host or sessionId to read), and the
/// approval it reads the row for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelayOrder {
    /// The Item.
    pub item: ItemId,
    /// The Worker, as `followed_workers` names it.
    pub worker: Option<FollowedWorker>,
    /// The `approval` doc.
    pub inbox: InboxId,
    /// The `permission` Question it decides.
    pub question: QuestionId,
    /// The user's decision.
    pub decision: Decision,
}

impl fmt::Debug for ResumeOrder {
    /// Everything but the text, which may be the user's.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResumeOrder")
            .field("item", &self.item)
            .field("name", &self.name)
            .field("tier", &self.tier)
            .field("id", &self.id)
            .field("session_id", &self.session_id)
            .field("since", &self.since)
            .field("rule", &self.rule)
            .field("permissions", &self.permissions)
            .field(
                "docs",
                &self.docs.iter().map(|doc| &doc.inbox).collect::<Vec<_>>(),
            )
            .field("again", &self.again)
            .finish_non_exhaustive()
    }
}

/// What a stop or a resume on a host came to; [`Stage::Lost`] when the host went (the
/// caller runs it again, with what the lost attempt left).
pub(super) enum Stage {
    /// What to send.
    Done(Box<WorkerEvent>),
    /// The host went: what the attempt left for the retry.
    Lost(Retry),
}

/// What the earlier attempts of a resume on a lost host left for the next one (a stop leaves
/// nothing).
#[derive(Debug, Clone, Default)]
pub(super) struct Retry {
    /// The job id the resume's `--bg --resume` printed before its host went (as
    /// `Started::HostLost.id`): the retry adopts that row exactly, never a second `--resume`
    /// (the 2A carry).
    pub(super) known: Option<String>,
    /// Whether its `--resume` ran before its host went (Ruling P5-R53): the call may have
    /// made a copy, so the retry counts as handed out again. A loss before the call (an agents
    /// read, a stray's stop) leaves it a first hand-out.
    pub(super) ran: bool,
}

impl Retry {
    /// A lost attempt that made no call.
    const BEFORE_THE_CALL: Self = Self {
        known: None,
        ran: false,
    };

    /// `self` with what the attempt `lost` left added: its printed id, else the one before.
    pub(super) fn after(&mut self, lost: Self) {
        self.known = lost.known.or(self.known.take());
        self.ran |= lost.ran;
    }
}

/// The stop of `order` in `clone` (I5): `claude stop <id>` (a non-zero exit is fine: a row
/// that is gone or stopped already is no failure), then the agents list read every second
/// for up to [`ROW_WAIT`] until the row shows no live process (or is gone):
/// [`WorkerEvent::Stopped`] with the work that waited on it, else
/// [`WorkerEvent::StopFailed`].
pub(super) async fn stop_worker(
    client: &HostClient,
    clone: &std::path::Path,
    order: &StopOrder,
) -> Stage {
    let failed = |reason: String| {
        Stage::Done(Box::new(WorkerEvent::StopFailed {
            id: order.id.clone(),
            reason,
            then: order.then.clone(),
        }))
    };
    match stop_row(client, clone, &order.item, &order.id).await {
        Ok(()) => Stage::Done(Box::new(WorkerEvent::Stopped {
            then: order.then.clone(),
        })),
        Err(Unstopped::Lost) => Stage::Lost(Retry::BEFORE_THE_CALL),
        Err(Unstopped::Failed(reason)) => failed(reason),
    }
}

/// Why [`stop_row`] did not stop its row.
enum Unstopped {
    /// The host went: the caller runs it again.
    Lost,
    /// Why the row still lives, or its id may not go on a command line.
    Failed(String),
}

/// `claude stop <id>` of the row `id` of Item `item` in `clone` (a non-zero exit is fine: a
/// row that is gone or stopped already is no failure), then the agents list read every second
/// for up to [`ROW_WAIT`] until the row shows no live process (or is gone).
async fn stop_row(
    client: &HostClient,
    clone: &std::path::Path,
    item: &ItemId,
    id: &str,
) -> Result<(), Unstopped> {
    let Some(argv) = stop_argv(id) else {
        return Err(Unstopped::Failed(
            "its id may not go on a command line".to_owned(),
        ));
    };
    // No row is taken for a resume that ran already: every resume passes flags, so it runs a
    // copy under a new id (P2 Task 5), and the stored row is never the resumed turn. A copy
    // the engine died before seeing land is adopted by the resume's one rule
    // ([`resume_worker`]). The stored row stopped here may show `working`/`idle` with its turn
    // ended (claude 2.1.328, the P2 try 2): the stop is what the rules asked for.
    match run(client, Exec::fixed(argv, clone, AGENTS_TIMEOUT)).await {
        Ok(out) if out.code != Some(0) => {
            tracing::info!(%item, why = out.why("claude stop"), "the stop exited non-zero: its row is read");
        }
        Ok(_) => {}
        Err(Ran::Lost) => return Err(Unstopped::Lost),
        Err(Ran::Failed(reason)) => {
            tracing::warn!(%item, reason, "the stop did not run: its row is read");
        }
    }
    let deadline = Instant::now() + ROW_WAIT;
    loop {
        let why = match agents(client, clone).await {
            Ok(rows) => match rows.iter().find(|row| row.id == id) {
                Some(row) if row.pid.is_some() || row.is_live() => {
                    "its row still shows a live process".to_owned()
                }
                _ => return Ok(()),
            },
            Err(Ran::Lost) => return Err(Unstopped::Lost),
            Err(Ran::Failed(reason)) => format!("the agents list did not read: {reason}"),
        };
        if Instant::now() + ROW_POLL > deadline {
            return Err(Unstopped::Failed(format!(
                "{why} after {} s",
                ROW_WAIT.as_secs()
            )));
        }
        sleep(ROW_POLL).await;
    }
}

/// The resume of `order` in `clone` (the resume once, a relay's Allow or Deny, a delivery):
/// with `retry.known`, the id this resume's `--bg --resume` printed before its host went, that row
/// is adopted exactly, before any rule, and while it is not listed the list is read again
/// until [`ROW_WAIT`], then the resume fails: never a second `--resume` (the 2A carry). Else
/// the one rule first: a live row of the Worker's name under the clone whose id is not the
/// stored one, started at or after the resume's `since` less `agents::CLOCK_SKEW`. Ruling
/// P5-R53 splits it by hand-out:
///
/// - Handed out again (`order.again`, a relaunch's, or `retry.ran`, a `--resume` of this
///   order that ran before its host went): the row is adopted, no call made (the copy a
///   resume the engine died in left).
/// - First hand-out: no call ran, so the row is a stray, a copy an earlier order left. Once
///   its sessionId shows, the stray is stopped (as a [`StopOrder`]'s row is), and the resume
///   goes on its session with this order's text and docs. A stop that fails, or a row whose ids may not go
///   on a command line, is [`WorkerEvent::StartFailed`] and no call runs.
///
/// The named copy then runs in the Worker's worktree with `lock` (P1 Task 8, F9: a copy keeps
/// none of the first start's env): `relay::relay_argv` with an Allow's rule, else
/// `resume_argv`. The text goes on stdin; the printed id's row is waited for as a start's,
/// and its sessionId taken from it: [`WorkerEvent::Resumed`], else
/// [`WorkerEvent::StartFailed`] with why.
///
/// Accepted (P5-R53): a resume handed out again that finds an earlier order's copy inside the
/// clock margin still adopts it, and its text is lost. Two cases lead there: two faults in a
/// row (a kill mid-resume, then a relaunch and this order within 60 s), and a resume that the
/// pause, the usage hold or an Ask me card held when the engine restarted (`resuming` hands
/// it out again with `orphan` true and the router holds it again, so at its release it may
/// adopt a stray that started within its `since` less 60 s, though no call of it ran). The
/// complete answer would adopt only a copy whose transcript holds this order's text (option
/// c2 of the double-resume report), kept for P6 should the case ever be seen.
pub(super) async fn resume_worker(
    client: &HostClient,
    clone: &std::path::Path,
    order: &ResumeOrder,
    retry: &Retry,
    lock: &SessionLock,
) -> Stage {
    let failed = |reason: String| {
        Stage::Done(Box::new(WorkerEvent::StartFailed {
            reason: format!("the resume failed: {reason}"),
        }))
    };
    let resumed = |(id, session_id): (String, String)| {
        Stage::Done(Box::new(WorkerEvent::Resumed { id, session_id }))
    };
    if let Some(known) = retry.known.as_deref() {
        return known_row(client, clone, order, known).await;
    }
    let deadline = Instant::now() + ROW_WAIT;
    // The list is kept beside its rows since the resume, which borrow it.
    let (_rows, since) = loop {
        let rows = match rows_within(client, clone, ROW_WAIT).await {
            Ok(rows) => rows,
            Err(Ran::Lost) => return Stage::Lost(Retry::BEFORE_THE_CALL),
            Err(Ran::Failed(reason)) => return failed(reason),
        };
        // Only a row that started since the resume was committed is its own: the Worker's
        // earlier ended row, live under another id, is no resume of it.
        let since = started_since(&rows, order.since);
        // A row without its sessionId yet is read again, as at a start's one rule.
        let not_yet = adoptable(&since, order.name.as_str(), clone, order.id.as_deref())
            .is_some_and(|row| row.session_id.is_none());
        if !not_yet || Instant::now() + ROW_POLL > deadline {
            break (rows, since);
        }
        sleep(ROW_POLL).await;
    };
    // The session the call resumes: the order's, or a stopped stray's.
    let mut session_id = order.session_id.clone();
    if let Some(row) = adoptable(&since, order.name.as_str(), clone, order.id.as_deref()) {
        let ids = match row_ids(row) {
            Some(ids) => ids,
            None if row.session_id.is_none() => {
                return failed(format!(
                    "the live row of {} showed no sessionId within {} s",
                    order.name,
                    ROW_WAIT.as_secs()
                ));
            }
            None => {
                return failed(format!(
                    "the live row of {} holds an id that may not go on a command line",
                    order.name
                ));
            }
        };
        if order.again || retry.ran {
            return resumed(ids);
        }
        match stop_row(client, clone, &order.item, &ids.0).await {
            Ok(()) => {}
            Err(Unstopped::Lost) => return Stage::Lost(Retry::BEFORE_THE_CALL),
            Err(Unstopped::Failed(reason)) => {
                return failed(format!(
                    "the copy {} of {} that it did not make did not stop: {reason}",
                    ids.0, order.name
                ));
            }
        }
        tracing::info!(
            item = %order.item,
            stopped = ids.0,
            "a recent copy of {} that this resume did not make was stopped: its session is resumed",
            order.name
        );
        session_id = ids.1;
    }
    let argv = match &order.rule {
        Some(grant) => relay_argv(
            &session_id,
            &order.name,
            order.tier,
            CliAgent::Claude,
            lock,
            &order.permissions,
            grant,
        ),
        None => resume_argv(
            &session_id,
            &order.name,
            order.tier,
            CliAgent::Claude,
            lock,
            &order.permissions,
        ),
    };
    let Some(argv) = argv else {
        return failed("its sessionId may not go on a command line".to_owned());
    };
    let cwd = worktree_of(clone, &order.name);
    resume_call(client, clone, order, argv, &cwd).await
}

/// The row `known` that `order`'s `--bg --resume` printed before its host went (the 2A
/// carry): it names a session that may be running, so its row is adopted exactly, read again
/// until [`ROW_WAIT`], else the resume fails: never a second `--resume`.
async fn known_row(
    client: &HostClient,
    clone: &std::path::Path,
    order: &ResumeOrder,
    known: &str,
) -> Stage {
    let deadline = Instant::now() + ROW_WAIT;
    loop {
        match agents(client, clone).await {
            Ok(rows) => {
                if let Some((id, session_id)) =
                    rows.iter().find(|row| row.id == known).and_then(row_ids)
                {
                    return Stage::Done(Box::new(WorkerEvent::Resumed { id, session_id }));
                }
            }
            Err(Ran::Lost) => {
                return Stage::Lost(Retry {
                    known: Some(known.to_owned()),
                    ran: true,
                });
            }
            Err(Ran::Failed(reason)) => {
                tracing::warn!(item = %order.item, reason, "the agents list did not read for the resume's printed id");
            }
        }
        if Instant::now() + ROW_POLL > deadline {
            return Stage::Done(Box::new(WorkerEvent::StartFailed {
                reason: format!(
                    "the resume failed: the row {known} that the resume of {} printed did not show within {} s",
                    order.name,
                    ROW_WAIT.as_secs()
                ),
            }));
        }
        sleep(ROW_POLL).await;
    }
}

/// The `--resume` call of `order` (`argv` in `cwd`): the queued docs' attachments staged and
/// the stdin made ([`fill_resume`], only now that the call runs), then `claude` and the wait
/// for the printed id's row: [`WorkerEvent::Resumed`], else [`WorkerEvent::StartFailed`].
async fn resume_call(
    client: &HostClient,
    clone: &std::path::Path,
    order: &ResumeOrder,
    argv: Vec<String>,
    cwd: &std::path::Path,
) -> Stage {
    let failed = |reason: String| {
        Stage::Done(Box::new(WorkerEvent::StartFailed {
            reason: format!("the resume failed: {reason}"),
        }))
    };
    let text = match fill_resume(client, order).await {
        Ok(text) => text,
        Err(reason) => return failed(reason),
    };
    let id = match bg(client, argv, cwd, &text, START_TIMEOUT).await {
        Bg::Id(id) => id,
        Bg::Untrusted => return failed("Workspace not trusted".to_owned()),
        Bg::Failed(reason) => return failed(reason),
        // The call went out: it may have run.
        Bg::Lost => {
            return Stage::Lost(Retry {
                known: None,
                ran: true,
            });
        }
    };
    match row_shows(client, clone, &id).await {
        Ok((id, session_id)) => Stage::Done(Box::new(WorkerEvent::Resumed { id, session_id })),
        Err(Ran::Lost) => Stage::Lost(Retry {
            known: Some(id),
            ran: true,
        }),
        Err(Ran::Failed(reason)) => failed(reason),
    }
}

/// The row and transcript tail a [`RelayOrder`] reads (spec §4 step 2): the agents list on
/// the Worker's host, its row (by stored id, else sessionId) and its tail, whatever its turn,
/// as [`WorkerEvent::Relay`], on its clone's host ([`ready_item_host`] on its host: a host that is down is
/// waited for). A Worker with no host or sessionId to read lands with no row (it waits on
/// nothing the engine can relay). A list or tail that does not read is read again every
/// second up to [`ROW_WAIT`] from the host's last coming up (a host lost restarts the wait,
/// as `work::on_worker_host` runs a call again, at most [`RELAY_LOSSES`] times); then
/// [`WorkerEvent::RelayUnread`] (logged): the approval stays untaken, the Item says so, and
/// the next poll of the Worker's wait reads it again.
pub(super) async fn read_relay(hosts: HostTokens, order: RelayOrder) -> WorkOutcome {
    let event = |event: WorkerEvent| WorkOutcome::Worker {
        item: order.item.clone(),
        event,
    };
    let relay = |row: Option<AgentRow>, tail: Option<TranscriptTail>, needs: Option<String>| {
        event(WorkerEvent::Relay {
            inbox: order.inbox.clone(),
            question: order.question.clone(),
            decision: order.decision,
            row,
            tail,
            needs,
        })
    };
    let Some(worker) = order.worker.as_ref() else {
        return relay(None, None, None);
    };
    let config = hosts.claude_config(&worker.host);
    let mut losses = 0;
    let mut deadline: Option<Instant> = None;
    loop {
        // A host that is down is waited for, as a stop or a resume waits for it: the
        // approval is the user's.
        let why = match ready_item_host(&hosts, &worker.repo, Some(&worker.host))
            .await
            .map(|ready| (ready.host, ready.clone, ready.client))
        {
            // No host holds the clone, or it cannot run `claude`: nothing to wait for.
            Err(reason) => {
                losses = RELAY_LOSSES;
                reason
            }
            Ok((_, clone, client)) => {
                deadline.get_or_insert_with(|| Instant::now() + ROW_WAIT);
                match agents(&client, &clone).await {
                    Ok(rows) => {
                        let row =
                            followed_row(&rows, worker.id.as_deref(), Some(&worker.session_id))
                                .cloned();
                        let cwd = row
                            .as_ref()
                            .and_then(|row| row.cwd.clone())
                            .unwrap_or_else(|| clone.clone());
                        // The job state too (F8): a held call the transcript does not hold. One
                        // no read names lands as it is: the rules take it for a call Jarvis
                        // cannot read (R32).
                        let (what, error) = match client.transcript(&worker.session_id, &cwd).await
                        {
                            Ok(tail) => {
                                let config = config.as_deref();
                                match job_needs(&client, config, row.as_ref(), &tail).await {
                                    Ok(needs) => return relay(row, Some(tail), needs),
                                    Err(JobUnread::Missing(_)) => {
                                        return relay(row, Some(tail), None);
                                    }
                                    Err(JobUnread::Host(error)) => ("the job state", error),
                                }
                            }
                            Err(error) => ("the transcript", error),
                        };
                        if let HostError::Gone { .. } = error {
                            losses += 1;
                            deadline = None;
                            format!("{} was lost", worker.host)
                        } else {
                            format!("{what} did not read: {error}")
                        }
                    }
                    Err(Ran::Lost) => {
                        losses += 1;
                        deadline = None;
                        format!("{} was lost", worker.host)
                    }
                    Err(Ran::Failed(reason)) => format!("the agents list did not read: {reason}"),
                }
            }
        };
        let late = deadline.is_some_and(|until| Instant::now() + ROW_POLL > until);
        if late || losses >= RELAY_LOSSES {
            tracing::warn!(item = %order.item, why, "the approval's row read gave up: the next poll reads it again");
            return event(WorkerEvent::RelayUnread {
                inbox: order.inbox.clone(),
                question: order.question.clone(),
            });
        }
        if deadline.is_some() {
            sleep(ROW_POLL).await;
        }
    }
}

/// How often an approval's row read may lose its host before it gives up.
const RELAY_LOSSES: u32 = 3;

/// Runs `exec` on `client`'s helper to its end; dropping the future cancels the call.
async fn run(client: &HostClient, exec: Exec) -> Result<Out, Ran> {
    let (out, early) = collect(client, exec, MAX_OUT).await;
    match early {
        None => Ok(out),
        Some(Early::OverCap) => Err(Ran::Failed("claude wrote too much output".to_owned())),
        Some(Early::Lost) => Err(Ran::Lost),
        Some(Early::Refused(error)) => Err(Ran::Failed(format!("the call failed: {error}"))),
    }
}

/// Logs what the fill of `item` came to: `fill: <item> <name> <prompt hash>` (the prompt
/// holds user text: the log holds its hash), or why it failed.
pub(super) fn log_fill(item: &ItemId, filled: &Result<StartCall, String>) {
    match filled {
        Ok(call) => tracing::info!(
            "fill: {} {} {}",
            call.item,
            call.name,
            prompt_hash(&call.prompt)
        ),
        Err(reason) => tracing::warn!(%item, reason, "the Worker's start was not filled"),
    }
}

/// A row's words the poll compares: a Worker whose words did not change, and whose turn
/// neither ended nor waits, is not sent again.
type RowWords = Option<(Option<u32>, Option<String>, Option<String>, Option<String>)>;

fn words(row: Option<&AgentRow>) -> RowWords {
    row.map(|row| {
        (
            row.pid,
            row.status.clone(),
            row.state.clone(),
            row.waiting_for.clone(),
        )
    })
}

/// The agents poll (spec §3, D26): every [`AGENTS_POLL`] while the Run follows a Worker
/// (`followed`, the actor's set: none under the write guard, Ruling 3B-P7), one
/// `claude agents --json --all` per host that runs one, in a clone of that host, then per
/// Worker its row ([`followed`](crate::domain::agents::followed): by its stored id, else
/// sessionId). A Worker whose row's words changed since the last poll, or whose turn ended or
/// waits on the user, is sent as one [`WorkerEvent::Row`], the tail of its transcript read
/// first when its turn is not mid-way (the decision is `rules`'). A host that is down, an
/// agents list that does not read, or a tail that does not read keeps its Workers as they
/// were: they are read again at the next poll. Ends when `out` closes.
///
/// Before a host is polled it is reconciled once (Task 14, D7): its agents list goes out at
/// once as [`WorkOutcome::Reconciled`] with the host's clones, and the rules adopt a newer
/// row and ask for each Worker's tail ([`read_tail`]). A host that is down is reconciled at
/// the first poll it answers, and polled only after that. Every Run reconciles: a resumed
/// Run's Workers, and the Workers a new Run carried or adopted, alike. A host is reconciled
/// once per connection, not per Run (spec §4.6): one that went and came back mid-Run is
/// reconciled again on its new helper, which may hold a newer row of its Worker (a resume the
/// lost link cut).
///
/// Issue #102: each poll also tells the actor, through `sessions`, which followed Workers'
/// sessions run a turn now ([`session_activity`]), a live fact sent only when it changed: a
/// Worker whose host did not read keeps its last read (or stays not known), and none is known
/// once no Worker is followed.
#[expect(
    clippy::too_many_lines,
    reason = "the poll's one loop: the reconcile, the rows, the sessions read; each step is a call"
)]
pub(super) async fn poll(
    hosts: HostTokens,
    mut followed: tokio::sync::watch::Receiver<Vec<FollowedWorker>>,
    out: tokio::sync::mpsc::UnboundedSender<WorkOutcome>,
    (sessions, places): (super::BatchResults, super::places::Places),
) {
    let mut seen: HashMap<ItemId, RowWords> = HashMap::new();
    let mut unfound: HashSet<ItemId> = HashSet::new();
    let mut unwritten = Unwritten::new();
    let mut unread = UnreadReads::new();
    // Each host's connection its last reconcile went through.
    let mut reconciled: BTreeMap<HostName, Connection> = BTreeMap::new();
    // The sessions last told to the actor, and which stand idle or gone (issue #132).
    let mut reads = SessionReads::default();
    loop {
        if followed.borrow().is_empty() {
            // Bounded resources: no followed Worker holds a build place.
            places.no_workers();
        }
        if followed.borrow().is_empty()
            && reads.forget()
            && !sessions.sessions_read(reads.told(), reads.stalled()).await
        {
            return;
        }
        if followed
            .wait_for(|workers| !workers.is_empty())
            .await
            .is_err()
        {
            return;
        }
        let workers = followed.borrow().clone();
        for (host, workers) in by_host(&workers) {
            let Some((client, clone)) = host_of(&hosts, host, &workers) else {
                continue;
            };
            if reconciled.get(host).is_some_and(|seen| seen.is(&client)) {
                continue;
            }
            match agents(&client, &clone).await {
                Ok(rows) => {
                    tracing::info!(%host, rows = rows.len(), "reconciled the host's Workers");
                    let again = reconciled
                        .insert(host.clone(), client.connection())
                        .is_some();
                    let outcome = WorkOutcome::Reconciled {
                        host: host.clone(),
                        rows,
                        clones: hosts.clones_on(host),
                        again,
                    };
                    if out.send(outcome).is_err() {
                        return;
                    }
                }
                Err(Ran::Lost) => {}
                Err(Ran::Failed(reason)) => {
                    tracing::warn!(%host, reason, "the agents list did not read for the reconcile");
                }
            }
        }
        sleep(AGENTS_POLL).await;
        let workers = followed.borrow().clone();
        seen.retain(|item, _| workers.iter().any(|worker| worker.item == *item));
        forget_gone(&workers, &mut unfound, &mut unwritten, &mut unread);
        let mut read: BTreeMap<ItemId, SessionActivity> = BTreeMap::new();
        for (host, workers) in by_host(&workers) {
            let Some((client, clone)) = host_of(&hosts, host, &workers) else {
                continue;
            };
            // A new connection is reconciled first, at the loop's top.
            if !reconciled.get(host).is_some_and(|seen| seen.is(&client)) {
                continue;
            }
            let rows = match agents(&client, &clone).await {
                Ok(rows) => rows,
                Err(Ran::Lost) => continue,
                Err(Ran::Failed(reason)) => {
                    tracing::warn!(%host, reason, "the agents list did not read");
                    continue;
                }
            };
            let config = hosts.claude_config(host);
            let place = (&client, clone.as_path(), config.as_deref());
            // A Worker with no row here is gone: its session reads idle (issue #132).
            let mut busy = BTreeSet::new();
            for worker in &workers {
                let row = followed_row(&rows, worker.id.as_deref(), Some(&worker.session_id));
                let activity = session_activity(row);
                if holds_a_build_place(worker, activity) {
                    busy.insert(worker.item.clone());
                }
                read.insert(worker.item.clone(), activity);
            }
            // Bounded resources: its busy Workers hold its build places.
            let followed_here = workers.iter().map(|worker| worker.item.clone()).collect();
            places.busy_workers(Some(host), &followed_here, busy);
            for worker in workers {
                let row = followed_row(&rows, worker.id.as_deref(), Some(&worker.session_id));
                let now = words(row);
                let changed = seen.get(&worker.item) != Some(&now);
                // A working try past twice its budget is sent at each poll, so the rules stop
                // it (spec §8.9); any other working row only when its words changed.
                let over = worker
                    .over_at
                    .as_ref()
                    .is_some_and(|at| at.epoch_millis() <= wall_ms());
                if !changed && !over && turn(row) == Turn::Working {
                    continue;
                }
                let Some(event) = event_of(
                    place,
                    row,
                    worker,
                    &mut unfound,
                    &mut unwritten,
                    &mut unread,
                )
                .await
                else {
                    continue;
                };
                seen.insert(worker.item.clone(), now);
                let outcome = WorkOutcome::Worker {
                    item: worker.item.clone(),
                    event,
                };
                if out.send(outcome).is_err() {
                    return;
                }
            }
        }
        // A machine with no followed Worker left has none busy.
        let hosts_now = by_host(&workers);
        for host in places.worker_hosts() {
            if !hosts_now.contains_key(&host) {
                places.busy_workers(Some(&host), &BTreeSet::new(), BTreeSet::new());
            }
        }
        if reads.polled(&workers, read)
            && !sessions.sessions_read(reads.told(), reads.stalled()).await
        {
            return;
        }
    }
}

/// The agents poll's memory of the followed Workers' sessions (issues #102, #132): what it last
/// told the actor, which sessions read idle at the last poll, and which it told stalled. A
/// session reads idle when its turn does not run ([`session_activity`]), and so does a session
/// that is gone: a followed Worker with no row in its host's agents list (the session ended at
/// the usage limit, or a restart ended it). Only a session read idle or gone at two polls in a
/// row is stalled, and a stalled session takes no agent place (`dispatch::Places`) and stops
/// its try's clock (issue #136): an ended turn is acted on at the poll that reads it, and a
/// session may still be booting, so one read frees nothing. A Worker whose host did not read
/// keeps its last read, so one missed list changes no place; one never read (after a restart,
/// before its host answers) is not known, and counts by its stored state.
#[derive(Debug, Default)]
struct SessionReads {
    /// The sessions last told to the actor.
    told: BTreeMap<ItemId, SessionActivity>,
    /// The Items whose session read idle or gone at the last poll.
    idle_last: BTreeSet<ItemId>,
    /// The Items told stalled.
    stalled: BTreeSet<ItemId>,
}

impl SessionReads {
    /// What to tell the actor: each followed Worker's session as last read.
    fn told(&self) -> BTreeMap<ItemId, SessionActivity> {
        self.told.clone()
    }

    /// The Items whose session stands idle or gone: they take no agent place.
    fn stalled(&self) -> BTreeSet<ItemId> {
        self.stalled.clone()
    }

    /// No Worker is followed any more: everything is forgotten. Whether the actor must be told
    /// (it was told something).
    fn forget(&mut self) -> bool {
        if self.told.is_empty() {
            return false;
        }
        *self = Self::default();
        true
    }

    /// A poll read `read` of `workers`, the followed Workers (a Worker of a host that read is
    /// in it, idle when its row is gone). Whether the actor must be told.
    fn polled(
        &mut self,
        workers: &[FollowedWorker],
        mut read: BTreeMap<ItemId, SessionActivity>,
    ) -> bool {
        let mut idle_now: BTreeSet<ItemId> = read
            .iter()
            .filter(|(_, activity)| **activity == SessionActivity::Idle)
            .map(|(item, _)| item.clone())
            .collect();
        let mut stalled: BTreeSet<ItemId> =
            idle_now.intersection(&self.idle_last).cloned().collect();
        // A followed Worker whose host did not read this time keeps its last read: one missed
        // list does not flip an idle session back to the stored state, nor change its place.
        for worker in workers {
            if read.contains_key(&worker.item) {
                continue;
            }
            if let Some(last) = self.told.get(&worker.item) {
                read.insert(worker.item.clone(), *last);
                if *last == SessionActivity::Idle {
                    idle_now.insert(worker.item.clone());
                }
                if self.stalled.contains(&worker.item) {
                    stalled.insert(worker.item.clone());
                }
            }
        }
        self.idle_last = idle_now;
        if read == self.told && stalled == self.stalled {
            return false;
        }
        self.told = read;
        self.stalled = stalled;
        true
    }
}

/// The poll's memory of each Worker no longer followed, dropped: its transcript not found,
/// its first sight with no transcript, its reads that named no held call.
fn forget_gone(
    workers: &[FollowedWorker],
    unfound: &mut HashSet<ItemId>,
    unwritten: &mut Unwritten,
    unread: &mut UnreadReads,
) {
    let followed = |item: &ItemId| workers.iter().any(|worker| worker.item == *item);
    unfound.retain(|item| followed(item));
    unwritten.retain(|(item, session), _| {
        workers
            .iter()
            .any(|worker| worker.item == *item && worker.session_id == *session)
    });
    unread.retain(|(item, _), _| followed(item));
}

/// The wall clock's epoch milliseconds.
fn wall_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}

/// `workers` by the host each runs on.
fn by_host(workers: &[FollowedWorker]) -> BTreeMap<&HostName, Vec<&FollowedWorker>> {
    let mut by_host: BTreeMap<&HostName, Vec<&FollowedWorker>> = BTreeMap::new();
    for worker in workers {
        by_host.entry(&worker.host).or_default().push(worker);
    }
    by_host
}

/// When the poll first saw a Worker's `working`/`idle` row with no transcript, by Item and
/// sessionId ([`waited_out`]).
type Unwritten = HashMap<(ItemId, String), Instant>;

/// Whether `worker`'s `working`/`idle` row with no transcript, seen at `now`, has waited
/// [`START_TIMEOUT`] since the poll first saw its session so (noted in `unwritten`): a
/// session that never writes its transcript is not followed as booting for ever (final
/// review I3). The Worker stores no start time, and a row's `startedAt` is its host's clock,
/// so the bound is the engine's own first sight.
fn waited_out(unwritten: &mut Unwritten, worker: &FollowedWorker, now: Instant) -> bool {
    let first = *unwritten
        .entry((worker.item.clone(), worker.session_id.clone()))
        .or_insert(now);
    now.duration_since(first) >= START_TIMEOUT
}

/// What the poll sends of `worker`, whose row is `row` (none: gone): a
/// [`WorkerEvent::Row`], with its transcript's tail when its turn is not mid-way. None when
/// that tail does not read, or the transcript of a listed row is not found: no information,
/// so the Worker is read again at the next poll (Task 12 review), and no wait is asked on
/// it; a transcript not found is logged once per Worker (`unfound`). A gone row's transcript
/// not found is sent: nothing is left to wait for, and the rules take the no-result path;
/// so is a `working`/`idle` row's once it [`waited_out`] (`unwritten`).
async fn event_of(
    (client, clone, config): (&HostClient, &std::path::Path, Option<&Path>),
    row: Option<&AgentRow>,
    worker: &FollowedWorker,
    unfound: &mut HashSet<ItemId>,
    unwritten: &mut Unwritten,
    unread: &mut UnreadReads,
) -> Option<WorkerEvent> {
    let tail = if turn(row) == Turn::Working {
        None
    } else {
        let cwd = row
            .and_then(|row| row.cwd.clone())
            .unwrap_or_else(|| clone.to_path_buf());
        let since = worker.tokens_since.as_deref();
        match client
            .transcript_since(&worker.session_id, &cwd, since)
            .await
        {
            Ok(tail) if tail.found || row.is_none() => Some(tail),
            Ok(tail)
                if turn(row) == Turn::Settled && waited_out(unwritten, worker, Instant::now()) =>
            {
                tracing::warn!(
                    item = %worker.item,
                    session_id = worker.session_id,
                    "a working/idle row wrote no transcript within the start timeout"
                );
                Some(tail)
            }
            // Every fresh Worker boots `working`/`idle` before its transcript is written: not
            // found then is no warning.
            Ok(_) if turn(row) == Turn::Settled => {
                tracing::debug!(
                    item = %worker.item,
                    session_id = worker.session_id,
                    "a working/idle row's transcript is not there yet"
                );
                return None;
            }
            Ok(_) => {
                if unfound.insert(worker.item.clone()) {
                    tracing::warn!(
                        item = %worker.item,
                        session_id = worker.session_id,
                        cwd = %cwd.display(),
                        "the transcript was not found; read again at each poll"
                    );
                }
                return None;
            }
            Err(error) => {
                tracing::warn!(item = %worker.item, %error, "the transcript did not read");
                return None;
            }
        }
    };
    let key = (
        worker.item.clone(),
        row.map(|row| row.id.clone()).unwrap_or_default(),
    );
    let needs = match &tail {
        Some(tail) => match job_needs(client, config, row, tail).await {
            Ok(needs) => {
                unread.remove(&key);
                needs
            }
            // A held call no read named is read again at the next polls, never asked as an
            // input wait (Review Focus 1); past [`UNREAD_READS`] the rules ask a card for a
            // call Jarvis cannot read (Ruling R32).
            Err(why) => {
                tracing::warn!(item = %worker.item, %why, "the held call was not read");
                if !gives_up(unread, key) {
                    return None;
                }
                None
            }
        },
        None => None,
    };
    Some(WorkerEvent::Row {
        row: row.cloned(),
        tail,
        needs,
    })
}

/// The largest job state a read asks for.
const JOB_STATE_BYTES: u64 = 64 * 1024;

/// How many reads that named no held call a row waiting on "permission prompt" gets before
/// the rules ask a card for a call Jarvis cannot read (Ruling R32).
const UNREAD_READS: u32 = 3;

/// How many reads in a row named no held call, by Item and row id ([`gives_up`]).
type UnreadReads = HashMap<(ItemId, String), u32>;

/// Notes one more read of `key` that named no held call: whether that was the
/// [`UNREAD_READS`]th or a later one, so the row goes to the rules as it is.
fn gives_up(unread: &mut UnreadReads, key: (ItemId, String)) -> bool {
    let reads = unread.entry(key).or_insert(0);
    *reads = reads.saturating_add(1);
    *reads >= UNREAD_READS
}

/// Why a waiting row's job state named no held call.
#[derive(Debug)]
enum JobUnread {
    /// The read failed.
    Host(HostError),
    /// A row waiting on "permission prompt" whose job state names no call: why.
    Missing(&'static str),
}

impl fmt::Display for JobUnread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Host(error) => write!(f, "the job state did not read: {error}"),
            Self::Missing(why) => f.write_str(why),
        }
    }
}

/// What the job state of `row` says it needs (F8: the held call's text, often not in the
/// transcript): `<config>/jobs/<id>/state.json`'s `needs` string, read through the helper's
/// `read` (helper 6) when the row waits on the user and its `tail` holds no pending call.
/// `Ok(None)` for any other row, and for a row with another word whose state names nothing
/// (an input wait).
///
/// # Errors
///
/// [`JobUnread::Host`] when the read failed; [`JobUnread::Missing`] for a row waiting on
/// "permission prompt" whose call is not read: an id that may not name a folder, no config
/// folder known, a file absent or over 64 KiB, no `needs` string (Ruling R32). The caller
/// reads again, so a held call is never taken for an input wait.
async fn job_needs(
    client: &HostClient,
    config: Option<&Path>,
    row: Option<&AgentRow>,
    tail: &TranscriptTail,
) -> Result<Option<String>, JobUnread> {
    let Some(row) = row.filter(|row| matches!(turn(Some(row)), Turn::WaitsOnUser(_))) else {
        return Ok(None);
    };
    if tail.pending.is_some() {
        return Ok(None);
    }
    let prompt = matches!(
        turn(Some(row)),
        Turn::WaitsOnUser(Some(WaitingFor::PermissionPrompt))
    );
    let missing = |why| {
        if prompt {
            Err(JobUnread::Missing(why))
        } else {
            Ok(None)
        }
    };
    if !is_claude_id(&row.id) {
        return missing("its id may not name a job folder");
    }
    let Some(config) = config else {
        return missing("no claude config folder is known");
    };
    let path = crate::domain::path_on(config, &format!("jobs/{}/state.json", row.id));
    let Some(file) = client
        .read(&path, JOB_STATE_BYTES)
        .await
        .map_err(JobUnread::Host)?
    else {
        return missing("its job state is absent or over 64 KiB");
    };
    match serde_json::from_slice::<serde_json::Value>(&file.bytes)
        .ok()
        .and_then(|state| state.get("needs")?.as_str().map(str::to_owned))
    {
        Some(needs) => Ok(Some(needs)),
        None => missing("its job state names no call"),
    }
}

/// The tail read a reconcile asks for ([`Work::Tail`](crate::domain::Work::Tail)): the
/// agents list on `worker`'s host, its row and its transcript's tail, read as a poll reads
/// them, whatever the poll saw last. None when the host is down or a read fails: the poll
/// reads it again.
pub(super) async fn read_tail(hosts: HostTokens, worker: FollowedWorker) -> Option<WorkOutcome> {
    let (client, clone) = hosts.host_with_clone(&worker.host, &[&worker.repo])?;
    let rows = match agents(&client, &clone).await {
        Ok(rows) => rows,
        Err(Ran::Lost) => return None,
        Err(Ran::Failed(reason)) => {
            tracing::warn!(item = %worker.item, reason, "the agents list did not read for the tail");
            return None;
        }
    };
    let row = followed_row(&rows, worker.id.as_deref(), Some(&worker.session_id));
    let config = hosts.claude_config(&worker.host);
    let event = event_of(
        (&client, &clone, config.as_deref()),
        row,
        &worker,
        &mut HashSet::new(),
        &mut Unwritten::new(),
        &mut UnreadReads::new(),
    )
    .await?;
    Some(WorkOutcome::Worker {
        item: worker.item,
        event,
    })
}

/// The live rows a new Run's board step adopts (I12): on each host holding a clone of one of
/// `items`' repositories (`(item, repository, Worker name)`), one agents list in that clone,
/// and per Item the newest live background row by its name under its clone
/// (`agents::adopted`). A host that is down, or a list that does not read, adopts nothing.
pub(super) async fn adoptable_rows(
    hosts: &HostTokens,
    items: &[(ItemId, RepoName, WorkerName)],
) -> BTreeMap<ItemId, AdoptedRow> {
    let mut by_host: BTreeMap<HostName, Vec<(&ItemId, &RepoName, &WorkerName, PathBuf)>> =
        BTreeMap::new();
    for (item, repo, name) in items {
        if let Some((host, clone)) = hosts.clone_of(repo) {
            by_host
                .entry(host)
                .or_default()
                .push((item, repo, name, clone));
        }
    }
    let mut found = BTreeMap::new();
    for (host, items) in by_host {
        let repos: Vec<&RepoName> = items.iter().map(|(_, repo, _, _)| *repo).collect();
        let Some((client, clone)) = hosts.host_with_clone(&host, &repos) else {
            continue;
        };
        let rows = match agents(&client, &clone).await {
            Ok(rows) => rows,
            Err(Ran::Lost) => continue,
            Err(Ran::Failed(reason)) => {
                tracing::warn!(%host, reason, "the agents list did not read for the adoption");
                continue;
            }
        };
        for (item, _, name, clone) in items {
            let candidate = adoptable(&rows, name.as_str(), &clone, None);
            let told = told_tail(&client, candidate).await;
            if let Some(row) = board_adopted(&rows, name.as_str(), &clone, &host, told) {
                found.insert(item.clone(), row);
            }
        }
    }
    found
}

/// The row the board step adopts for the Worker `name`, `told` the read of its candidate's
/// tail ([`told_tail`]). A tail that the row needs and that did not read (a failed call, a
/// lost host, a wordless `blocked` row's transcript not found) adopts nothing, for a
/// `working`/`idle` row as for a `blocked` one: its turn may have ended, and an ended row's
/// stale `PR:` is never adopted blind. The Item then starts as the dispatch starts it, whose
/// own read waits for the tail ([`told_read`]). A booting row's transcript not yet written
/// (`Ok(None)`) is adopted as a working one.
fn board_adopted(
    rows: &[AgentRow],
    name: &str,
    clone: &std::path::Path,
    host: &HostName,
    told: Result<Option<TranscriptTail>, Ran>,
) -> Option<AdoptedRow> {
    let tail = told.ok()?;
    adopted(rows, name, clone, host, tail.as_ref())
}

/// Whether `worker`, its session read `activity`, holds a build place (bounded resources): it
/// runs a turn now, or (Task 11's exception) its session serves its QA plan's production
/// preview or more instances, idle or not.
fn holds_a_build_place(worker: &FollowedWorker, activity: SessionActivity) -> bool {
    activity == SessionActivity::Busy || worker.serves_qa
}

/// The live client of `host` and a clone of its last scan (one of its `workers`'
/// repositories when it holds one): the Worker's stored host, wherever a rating of its
/// repository would run now (Task 12 review). None while it is down.
fn host_of(
    hosts: &HostTokens,
    host: &HostName,
    workers: &[&FollowedWorker],
) -> Option<(HostClient, PathBuf)> {
    let repos: Vec<&RepoName> = workers.iter().map(|worker| &worker.repo).collect();
    hosts.host_with_clone(host, &repos)
}

/// How often a dev server's port is read while it comes up, within its start timeout
/// ([`DevServer::start_timeout`], issue #9: the Setup's, 30 s by default).
const SERVE_POLL: Duration = Duration::from_millis(500);

/// The dev servers of a Run (D19), each on its machine (P3 Task 7: an Item's dev server runs on
/// the machine its Worker runs on). One lock per dev-server port and machine, so two starts
/// never serve one port twice there (two Setups naming the same port share its server: the
/// second finds the first's listening), each slot holding the `serve` call this Run started
/// (dropping it stops the server: the Run's end, the helper's); and the servers, by
/// repository, machine and port, a check of the Run found up there (the whole repository's
/// one is checked again before a start only when it is not among them). A machine is the one a
/// check names, else the first that holds the clone ([`DevServers::machine_of`]). A Part's
/// server (issue #7) is one more server of its repository: checked at a `QA:` line and a
/// reconcile ([`DevServers::ensure_all`]), stopped as the whole repository's is.
///
/// And each Item's own QA server (bounded resources, Task 11, [`DevServers::serve_qa`]): the
/// repository's dev server command run in the Item's worktree on its QA port, one per Item and
/// one per deep review's QA (Task 17d, in `gh-<n>-deep`, keyed apart), stopped at its QA card's
/// answer ([`DevServers::stop_qa`]), when the Item leaves its QA
/// ([`DevServers::release_qa`]) and before its clean up removes the worktree.
#[derive(Debug, Default)]
pub(super) struct DevServers {
    slots: std::sync::Mutex<BTreeMap<ServerKey, Arc<tokio::sync::Mutex<Option<ServeCall>>>>>,
    checked: std::sync::Mutex<BTreeSet<Checked>>,
    /// The repositories whose check found or started each server.
    users: std::sync::Mutex<BTreeMap<ServerKey, BTreeSet<RepoName>>>,
    /// Each Item's QA server and its deep review's (Task 17d): a stop waits for a start in
    /// flight.
    qa: std::sync::Mutex<BTreeMap<QaServerKey, Arc<tokio::sync::Mutex<Option<ServeCall>>>>>,
}

/// The engine's QA server of an Item (bounded resources, Task 11; [`Work::ServeQa`]): the
/// dev server's command (`qa_port::qa_server_argv`) and environment (`qa_port::qa_server_env`)
/// on the QA port, in the Item's worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QaServeOrder {
    /// The Item.
    pub item: ItemId,
    /// Its repository.
    pub repo: RepoName,
    /// Its machine (`Item::machine`); none: the first that holds the clone.
    pub host: Option<HostName>,
    /// Its worktree, under the clone (`worker::worktree_folder`).
    pub worktree: PathBuf,
    /// The QA port: the Worker's own, or the fixed QA port.
    pub port: u16,
    /// The commit it serves.
    pub sha: String,
    /// The program and its arguments.
    pub argv: Vec<String>,
    /// Its environment values.
    pub env: BTreeMap<String, String>,
    /// How long the start waits for it to listen ([`DevServer::start_timeout`]).
    pub start_timeout: Duration,
    /// The Part whose server it is; none: the whole repository's.
    pub part: Option<String>,
    /// Whose QA it serves (Task 17d): its slot's key beside the Item, so a deep review's server
    /// never replaces or stops the Item's own.
    pub target: QaFor,
}

/// One QA server: its item, and whose QA on it (its own, or its deep review's).
pub(crate) type QaServerKey = (ItemId, QaKind);

/// One dev server: its port on its machine.
type ServerKey = (u16, Option<HostName>);

/// A server a check found up: its repository, its machine and its port.
type Checked = (RepoName, Option<HostName>, u16);

impl DevServers {
    fn slot(&self, key: &ServerKey) -> Arc<tokio::sync::Mutex<Option<ServeCall>>> {
        let mut slots = self.slots.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(slots.entry(key.clone()).or_default())
    }

    fn checked(&self) -> std::sync::MutexGuard<'_, BTreeSet<Checked>> {
        self.checked.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The machine a check of `repo` on `host` runs on: `host`, else the first that holds the
    /// clone (none while no machine holds it).
    fn machine_of(
        hosts: &HostTokens,
        repo: &RepoName,
        host: Option<&HostName>,
    ) -> Option<HostName> {
        host.cloned()
            .or_else(|| hosts.clone_of(repo).map(|(host, _)| host))
    }

    /// The check before a Worker's start on the machine `host`: [`DevServers::ensure`] for the
    /// repository's first Worker of the Run there (Ruling 2A-P9), none after that; none for a
    /// Setup with no dev server (`dev`).
    pub(super) async fn before_start(
        &self,
        hosts: &HostTokens,
        (repo, host): (&RepoName, Option<&HostName>),
        dev: Option<&DevServer>,
    ) -> Option<Result<u16, String>> {
        let machine = Self::machine_of(hosts, repo, host);
        if self.checked().contains(&(repo.clone(), machine, dev?.port)) {
            return None;
        }
        self.ensure(hosts, (repo, host), dev).await
    }

    /// The servers `servers` of `repo` on the machine `host` ([`DevServers::ensure`] each, in
    /// order: the whole repository's, then each Part's, issue #7): the first one's port once
    /// each listens, else the reason of the first that did not start, naming its Part
    /// ([`DevServerAt::why`]); none for no server.
    pub(super) async fn ensure_all(
        &self,
        hosts: &HostTokens,
        (repo, host): (&RepoName, Option<&HostName>),
        servers: &[DevServerAt],
    ) -> Option<Result<u16, String>> {
        let mut first = None;
        for at in servers {
            match self.ensure(hosts, (repo, host), Some(&at.server)).await? {
                Ok(port) => {
                    first.get_or_insert(port);
                }
                Err(reason) => return Some(Err(at.why(&reason))),
            }
        }
        first.map(Ok)
    }

    /// `repo`'s dev server (D19) on the machine `host` (none: the first that holds the clone),
    /// the "nothing listens" check of a start, a `QA:` line and a reconcile
    /// ([`Work::Serve`](crate::domain::Work::Serve)): none for a Setup with no dev server
    /// (`dev`); else `ports [port]` on that machine, and when nothing listens,
    /// `serve {argv, cwd: clone}` and its port read every [`SERVE_POLL`] for up to its start
    /// timeout ([`DevServer::start_timeout`], issue #9): its port once it listens, else why not
    /// (a refused `command`, a program the helper did not find, the server's end, or a port
    /// still closed, each of the last two with the last lines it printed on stdout and stderr,
    /// [`with_last_output`]). A server that never listened is stopped, and its end waited for.
    pub(super) async fn ensure(
        &self,
        hosts: &HostTokens,
        (repo, host): (&RepoName, Option<&HostName>),
        dev: Option<&DevServer>,
    ) -> Option<Result<u16, String>> {
        let dev = dev?;
        let machine = Self::machine_of(hosts, repo, host);
        let key = (dev.port, machine.clone());
        let slot = self.slot(&key);
        let mut call = slot.lock().await;
        let outcome = serve_if_down(&mut call, hosts, (repo, machine.as_ref()), dev).await;
        if outcome.is_ok() {
            self.checked().insert((repo.clone(), machine, dev.port));
            self.users
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .entry(key)
                .or_default()
                .insert(repo.clone());
        }
        Some(outcome)
    }

    /// Ruling R24: stops each server whose repositories no open batch and no loose Item holds
    /// an unended Item of any more (`in_use`), and forgets their check, so the next Worker of
    /// such a repository checks (and starts) its server again. A server another repository in
    /// use shares stays.
    pub(super) async fn release(&self, in_use: &BTreeSet<RepoName>) {
        self.checked().retain(|(repo, _, _)| in_use.contains(repo));
        let idle: Vec<ServerKey> = {
            let mut users = self.users.lock().unwrap_or_else(PoisonError::into_inner);
            let idle: Vec<ServerKey> = users
                .iter()
                .filter(|(_, repos)| repos.is_disjoint(in_use))
                .map(|(key, _)| key.clone())
                .collect();
            for key in &idle {
                users.remove(key);
            }
            idle
        };
        for key in idle {
            let slot = self.slot(&key);
            let mut call = slot.lock().await;
            if let Some(mut server) = call.take() {
                tracing::info!(
                    port = key.0,
                    "the dev server stops: no open work holds its repository"
                );
                server.stop(crate::helper::server::GRACE + SERVE_POLL).await;
            }
        }
    }

    fn qa_slot(&self, key: &QaServerKey) -> Arc<tokio::sync::Mutex<Option<ServeCall>>> {
        let mut qa = self.qa.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::clone(qa.entry(key.clone()).or_default())
    }

    /// Starts Item `order.item`'s QA server (bounded resources, Task 11; an order with no
    /// command, a Setup that no longer runs a dev server for the change, is [`NO_QA_SERVER`]):
    /// its old one stopped
    /// first, then, when nothing listens on the QA port, `serve {argv, cwd: the worktree, env}`
    /// and its port read every [`SERVE_POLL`] for up to its start timeout, as
    /// [`DevServers::ensure`] does. Its address (`checks::qa_server_url`) once it listens, else
    /// why not (the reason names its Part, [`DevServerAt::why`]); a server that never listened
    /// is stopped, and its end waited for.
    pub(super) async fn serve_qa(
        &self,
        hosts: &HostTokens,
        order: &QaServeOrder,
    ) -> Result<String, String> {
        let ready = ready_item_host(hosts, &order.repo, order.host.as_ref()).await?;
        self.serve_qa_on(&ready.client, &ready.clone, order).await
    }

    /// [`DevServers::serve_qa`] through `client`, whose clone of the repository is `clone`.
    async fn serve_qa_on(
        &self,
        client: &HostClient,
        clone: &Path,
        order: &QaServeOrder,
    ) -> Result<String, String> {
        if order.argv.is_empty() {
            return Err(NO_QA_SERVER.to_owned());
        }
        let slot = self.qa_slot(&(order.item.clone(), order.target.kind()));
        let mut held = slot.lock().await;
        if let Some(mut old) = held.take() {
            old.stop(crate::helper::server::GRACE + SERVE_POLL).await;
        }
        let why = |reason: String| match &order.part {
            Some(part) => format!("{reason} (the part {part})"),
            None => reason,
        };
        let port = order.port;
        let listens = client
            .ports(&[port])
            .await
            .map_err(|error| format!("the ports read failed: {error}"))?;
        if listens.contains(&port) {
            return Err(why(format!("something already listens on port {port}")));
        }
        let worktree = order.worktree.to_string_lossy();
        let cwd = crate::domain::path_on(clone, &worktree);
        let mut call = client.serve_with(order.argv.clone(), cwd, order.env.clone());
        let pid = call.started().await.map_err(|error| {
            why(match error {
                HostError::Refused { message, .. } => format!("dev server command: {message}"),
                other => other.to_string(),
            })
        })?;
        tracing::info!(item = %order.item, pid, port, "the QA server started");
        match listening(&mut call, client, port, order.start_timeout, &order.argv).await {
            Ok(()) => {
                *held = Some(call);
                Ok(crate::domain::checks::qa_server_url(port))
            }
            Err(reason) => {
                tracing::warn!(item = %order.item, reason, "the QA server did not start");
                Err(why(reason))
            }
        }
    }

    /// Stops the QA server `key` (an item's own, or its deep review's), once a start in flight
    /// ended; nothing when it has none.
    pub(super) async fn stop_qa(&self, key: &QaServerKey) {
        let slot = {
            let qa = self.qa.lock().unwrap_or_else(PoisonError::into_inner);
            qa.get(key).map(Arc::clone)
        };
        let Some(slot) = slot else { return };
        let server = slot.lock().await.take();
        if let Some(mut server) = server {
            tracing::info!(item = %key.0, kind = ?key.1, "the QA server stops");
            server.stop(crate::helper::server::GRACE + SERVE_POLL).await;
        }
        // Forgotten unless a start took the slot meanwhile (the map's and this one are the
        // only holders then), so a start never holds a slot no stop finds.
        let mut qa = self.qa.lock().unwrap_or_else(PoisonError::into_inner);
        if qa.get(key).is_some_and(|held| Arc::ptr_eq(held, &slot)) && Arc::strong_count(&slot) == 2
        {
            qa.remove(key);
        }
    }

    /// `then` (an Item's clean up) after Item `item`'s QA servers stopped: each runs in a
    /// worktree a clean up removes. Both kinds stop, as a clean up comes only at the item's end,
    /// when neither is wanted.
    pub(super) async fn after_the_qa_server<T>(
        &self,
        item: &ItemId,
        then: impl std::future::Future<Output = T>,
    ) -> T {
        for kind in [QaKind::Item, QaKind::Deep] {
            self.stop_qa(&(item.clone(), kind)).await;
        }
        then.await
    }

    /// Stops each QA server that is not in `wanted` (`qa_port::qa_servers_wanted`: its Item
    /// left its QA step, was blocked, stopped or ended, or its deep review's QA ended).
    pub(super) async fn release_qa(&self, wanted: &BTreeSet<QaServerKey>) {
        let idle: Vec<QaServerKey> = {
            let qa = self.qa.lock().unwrap_or_else(PoisonError::into_inner);
            qa.keys()
                .filter(|key| !wanted.contains(*key))
                .cloned()
                .collect()
        };
        for key in idle {
            self.stop_qa(&key).await;
        }
    }

    /// Whether Item `item` holds a QA server now (a start in flight does not count).
    #[cfg(all(test, unix))]
    fn serves_qa(&self, item: &ItemId) -> bool {
        let qa = self.qa.lock().unwrap_or_else(PoisonError::into_inner);
        qa.get(&(item.clone(), QaKind::Item))
            .is_some_and(|slot| slot.try_lock().is_ok_and(|held| held.is_some()))
    }
}

/// Waits until something listens on `port` after `call` started (`argv`), reading the port
/// every [`SERVE_POLL`] for up to `wait`: why not when the server ended or nothing listened in
/// time (then stopped, and its end waited for), each with its last output
/// ([`with_last_output`]).
async fn listening(
    call: &mut ServeCall,
    client: &HostClient,
    port: u16,
    wait: Duration,
    argv: &[String],
) -> Result<(), String> {
    let listens = |listening: Result<Vec<u16>, HostError>| {
        listening
            .map(|ports| ports.contains(&port))
            .map_err(|error| format!("the ports read failed: {error}"))
    };
    let deadline = Instant::now() + wait;
    let up = {
        let exit = call.exit();
        tokio::pin!(exit);
        loop {
            tokio::select! {
                ended = &mut exit => break Err(match ended {
                    Ok(exit) => Ended::Exited(exit),
                    Err(error) => Ended::Lost(error.to_string()),
                }),
                () = sleep(SERVE_POLL) => {
                    if listens(client.ports(&[port]).await)? {
                        break Ok(());
                    }
                    if Instant::now() >= deadline {
                        break Err(Ended::TimedOut);
                    }
                }
            }
        }
    };
    Err(match up {
        Ok(()) => return Ok(()),
        Err(Ended::Exited(exit)) => ended_why(argv, &exit),
        Err(Ended::Lost(reason)) => reason,
        // Issue #9: stopped here, and its end waited for, so its output is read (dropping
        // the call would stop it unread).
        Err(Ended::TimedOut) => {
            let stopped = call.stop(crate::helper::server::GRACE + SERVE_POLL).await;
            let reason = format!(
                "nothing listens on port {port} {} s after the start",
                wait.as_secs()
            );
            match stopped {
                Some(exit) => with_last_output(&reason, output_of(argv, &exit)),
                None => reason,
            }
        }
    })
}

async fn serve_if_down(
    slot: &mut Option<ServeCall>,
    hosts: &HostTokens,
    (repo, on): (&RepoName, Option<&HostName>),
    dev: &DevServer,
) -> Result<u16, String> {
    let ReadyHost {
        host,
        clone,
        client,
        ..
    } = ready_item_host(hosts, repo, on).await?;
    let port = dev.port;
    let listens = |listening: Result<Vec<u16>, HostError>| {
        listening
            .map(|ports| ports.contains(&port))
            .map_err(|error| format!("the ports read failed: {error}"))
    };
    if listens(client.ports(&[port]).await)? {
        // Info, as a start's: a reconcile's or a `QA:` line's check that found it up.
        tracing::info!(%repo, port, "serve: the dev server listens");
        return Ok(port);
    }
    // A server this Run started that stopped listening is ended, and its end waited for
    // (bounded by the helper's grace), before a new one takes the port.
    if let Some(mut old) = slot.take() {
        old.stop(crate::helper::server::GRACE + SERVE_POLL).await;
    }
    let mut call = client.serve(dev.command.words().to_vec(), clone);
    let pid = call.started().await.map_err(|error| match error {
        HostError::Refused { message, .. } => format!("dev server command: {message}"),
        other => other.to_string(),
    })?;
    tracing::info!(%repo, %host, pid, port, "serve: the dev server started");
    match listening(
        &mut call,
        &client,
        port,
        dev.start_timeout(),
        dev.command.words(),
    )
    .await
    {
        Ok(()) => {
            *slot = Some(call);
            Ok(port)
        }
        Err(reason) => {
            tracing::warn!(%repo, reason, "serve: the dev server did not start");
            Err(reason)
        }
    }
}

/// How a dev server that did not listen ended its wait.
enum Ended {
    /// It ended by itself.
    Exited(ServeExit),
    /// Its helper failed or went: why.
    Lost(String),
    /// Nothing listened on its port within its start timeout.
    TimedOut,
}

/// Why a served program ended: how, and the last lines it printed ([`with_last_output`]).
fn ended_why(argv: &[String], exit: &ServeExit) -> String {
    let how = match (exit.code, exit.signal) {
        (Some(code), _) => format!("exited {code}"),
        (None, Some(signal)) => format!("ended on signal {signal}"),
        (None, None) => "ended".to_owned(),
    };
    with_last_output(&how, output_of(argv, exit))
}

/// What a served program printed: its stdout and stderr together, or only its stderr from a
/// helper older than engine 0.7.1 (the whole of it goes to the log).
fn output_of<'a>(argv: &[String], exit: &'a ServeExit) -> &'a str {
    let output = exit
        .output
        .as_deref()
        .or(exit.stderr_tail.as_deref())
        .unwrap_or_default();
    tracing::warn!(
        program = argv.first().map(String::as_str),
        output,
        "serve: the dev server ended"
    );
    output
}

/// How often the Run reads the port of a dev server that did not start, so its Items go
/// once the user starts it by hand (Task 15 review).
pub(crate) const DEV_SERVER_RECHECK: Duration = Duration::from_secs(15);

/// The port of the first of `repo`'s dev servers `servers` when something listens on each of
/// them now on a machine that holds the clone and is up (each read, P3 Task 7; never waited
/// for); none for no server. No server is started.
pub(super) async fn dev_servers_listen(
    hosts: &HostTokens,
    repo: &RepoName,
    servers: &[DevServerAt],
) -> Option<u16> {
    let mut first = None;
    for at in servers {
        let port = at.server.port;
        let mut listens = false;
        for (_, client) in hosts.clients_with(repo) {
            if client
                .ports(&[port])
                .await
                .is_ok_and(|ports| ports.contains(&port))
            {
                listens = true;
                break;
            }
        }
        if !listens {
            return None;
        }
        first.get_or_insert(port);
    }
    first
}

/// The Worker ports of each dev server of `repos` (the whole repository's and each Part's,
/// issue #7) that listen on a machine that holds its clone, and the repositories whose whole
/// server listens on one (only that one's down holds a start: a Part's is checked again by its
/// own recheck): one `ports` read per server and machine that is up now (P3 Task 7: a Worker of
/// the repository may run on any of them; a machine that is down is not waited for), before the
/// Run settles (Task 15: the dispatch's `PortFacts`, the machines' ports together). A machine
/// that is down, or whose read fails, keeps the last set `seen` holds of it (the Run's), so one
/// failed read does not free its Workers' ports.
pub(super) async fn read_ports(
    hosts: &HostTokens,
    repos: &[(RepoName, DevServerAt)],
    seen: &mut WorkerPorts,
) -> (BTreeSet<u16>, Vec<RepoName>) {
    let mut up = Vec::new();
    for (repo, at) in repos {
        let dev = &at.server;
        let mut ports = dev.worker_range();
        ports.push(dev.port);
        for (host, client) in hosts.clients_with(repo) {
            match client.ports(&ports).await {
                Ok(found) => {
                    if at.part.is_none() && found.contains(&dev.port) && !up.contains(repo) {
                        up.push(repo.clone());
                    }
                    let workers = found.into_iter().filter(|port| *port != dev.port).collect();
                    seen.note((repo, dev.port), &host, Some(workers));
                }
                Err(error) => {
                    tracing::warn!(%repo, %host, %error, "the Worker ports did not read; the last read kept");
                    seen.note((repo, dev.port), &host, None);
                }
            }
        }
    }
    (seen.listening(), up)
}

/// The Worker ports found listening, per repository, dev server (its port) and machine, over a
/// Run's reads.
#[derive(Debug, Default)]
pub(super) struct WorkerPorts(BTreeMap<(RepoName, u16, HostName), BTreeSet<u16>>);

impl WorkerPorts {
    /// Notes the read of `repo`'s dev server on `server` (its port) on `host`: a set replaces
    /// the last one; none (a failed read) keeps it.
    pub(super) fn note(
        &mut self,
        (repo, server): (&RepoName, u16),
        host: &HostName,
        found: Option<BTreeSet<u16>>,
    ) {
        if let Some(found) = found {
            self.0.insert((repo.clone(), server, host.clone()), found);
        }
    }

    /// Every repository's last good set, together.
    pub(super) fn listening(&self) -> BTreeSet<u16> {
        self.0.values().flatten().copied().collect()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    /// Ruling R32: a row whose held call no read named goes to the rules on the third read,
    /// and on every read after it; another row counts apart.
    #[test]
    fn the_third_read_that_names_no_call_gives_up() {
        let mut unread = super::UnreadReads::new();
        let key = |row: &str| {
            (
                crate::domain::ItemId::new("acme-demo-1").unwrap(),
                row.to_owned(),
            )
        };

        assert!(!super::gives_up(&mut unread, key("a1")));
        assert!(!super::gives_up(&mut unread, key("a1")));
        assert!(
            !super::gives_up(&mut unread, key("b2")),
            "a copy counts apart"
        );
        assert!(super::gives_up(&mut unread, key("a1")));
        assert!(super::gives_up(&mut unread, key("a1")));
        unread.remove(&key("a1"));
        assert!(
            !super::gives_up(&mut unread, key("a1")),
            "a read that named it starts again"
        );
    }

    /// The followed Worker of Item `item`, its session `s-<item>`.
    fn followed_worker(item: &str) -> crate::domain::worker::FollowedWorker {
        crate::domain::worker::FollowedWorker {
            item: crate::domain::ItemId::new(item).unwrap(),
            repo: crate::domain::RepoName::new("acme/demo").unwrap(),
            host: crate::domain::HostName::new("local").unwrap(),
            id: Some(format!("job-{item}")),
            session_id: format!("s-{item}"),
            over_at: None,
            tokens_since: None,
            serves_qa: false,
        }
    }

    /// Bounded resources Task 11 (Task 10's review carry): a Worker whose session serves a
    /// production preview QA holds its build place, idle or not; another holds it only while
    /// its session runs a turn.
    #[test]
    fn a_worker_that_serves_a_preview_holds_its_build_place_while_idle() {
        use crate::domain::SessionActivity::{Busy, Idle};
        let mut worker = followed_worker("acme-demo-15");
        assert!(super::holds_a_build_place(&worker, Busy));
        assert!(!super::holds_a_build_place(&worker, Idle));

        worker.serves_qa = true;

        assert!(super::holds_a_build_place(&worker, Idle));
    }

    /// One poll's read: each Worker of a host that read, by its row in that host's list
    /// (`None`: no row, the session is gone).
    fn read_of(
        rows: &[(&str, Option<crate::domain::agents::AgentRow>)],
    ) -> std::collections::BTreeMap<crate::domain::ItemId, crate::domain::SessionActivity> {
        rows.iter()
            .map(|(item, row)| {
                (
                    crate::domain::ItemId::new(*item).unwrap(),
                    crate::domain::agents::session_activity(row.as_ref()),
                )
            })
            .collect()
    }

    fn items(names: &[&str]) -> std::collections::BTreeSet<crate::domain::ItemId> {
        names
            .iter()
            .map(|name| crate::domain::ItemId::new(*name).unwrap())
            .collect()
    }

    /// Issue #132: a followed Worker whose session is gone (no row in its host's list) is
    /// stalled at the second read in a row, as an idle one is: it takes no agent place, and its
    /// try's clock stops. One read frees nothing.
    #[test]
    fn a_session_gone_at_two_reads_in_a_row_is_stalled() {
        let workers = [followed_worker("acme-demo-1")];
        let mut reads = super::SessionReads::default();

        assert!(reads.polled(&workers, read_of(&[("acme-demo-1", None)])));
        assert_eq!(reads.stalled(), items(&[]), "one read frees nothing");
        assert_eq!(
            reads
                .told()
                .get(&crate::domain::ItemId::new("acme-demo-1").unwrap()),
            Some(&crate::domain::SessionActivity::Idle)
        );

        assert!(reads.polled(&workers, read_of(&[("acme-demo-1", None)])));
        assert_eq!(reads.stalled(), items(&["acme-demo-1"]));
        assert!(
            !reads.polled(&workers, read_of(&[("acme-demo-1", None)])),
            "nothing new to tell"
        );
    }

    /// The comment after #145: an engine restarted with a stored `working` Worker whose session
    /// is gone. Its memory starts empty; the first two polls whose host reads find no row, and
    /// the Worker is stalled at the second.
    #[test]
    fn after_a_restart_a_gone_session_is_stalled_at_its_second_read() {
        let workers = [
            followed_worker("acme-demo-1"),
            followed_worker("acme-demo-2"),
        ];
        let mut reads = super::SessionReads::default();
        // Its host has not answered yet: nothing is known, nothing is told.
        assert!(!reads.polled(&workers, read_of(&[])));
        assert_eq!(reads.stalled(), items(&[]));

        let busy = row_of("working", "busy");
        let read = || read_of(&[("acme-demo-1", None), ("acme-demo-2", Some(busy.clone()))]);
        assert!(reads.polled(&workers, read()));
        assert!(reads.polled(&workers, read()));
        assert_eq!(reads.stalled(), items(&["acme-demo-1"]));
    }

    /// A gone session whose host then does not read keeps its last read and stays stalled; a
    /// row that shows again (a resume landed) takes the place back at once.
    #[test]
    fn a_stalled_gone_session_stays_so_through_a_missed_list_and_wakes_on_a_busy_row() {
        let workers = [followed_worker("acme-demo-1")];
        let mut reads = super::SessionReads::default();
        reads.polled(&workers, read_of(&[("acme-demo-1", None)]));
        reads.polled(&workers, read_of(&[("acme-demo-1", None)]));

        assert!(
            !reads.polled(&workers, read_of(&[])),
            "a missed list changes nothing"
        );
        assert_eq!(reads.stalled(), items(&["acme-demo-1"]));

        assert!(reads.polled(
            &workers,
            read_of(&[("acme-demo-1", Some(row_of("working", "busy")))])
        ));
        assert_eq!(reads.stalled(), items(&[]));
        assert!(reads.forget());
        assert!(!reads.forget(), "nothing left to tell");
    }

    /// Final review I3: a `working`/`idle` row with no transcript is waited for up to the
    /// start timeout from the poll's first sight of it, per Worker session; then its
    /// not-found tail is sent (the no-result path).
    #[test]
    fn a_settled_row_with_no_transcript_is_waited_for_up_to_the_start_timeout() {
        use super::{START_TIMEOUT, Unwritten, waited_out};
        use crate::domain::ItemId;
        use crate::domain::worker::FollowedWorker;
        use std::time::Duration;
        use tokio::time::Instant;

        let worker = |session: &str| FollowedWorker {
            item: ItemId::new("acme-demo-1").unwrap(),
            repo: crate::domain::RepoName::new("acme/demo").unwrap(),
            host: crate::domain::HostName::new("local").unwrap(),
            id: Some("a1".to_owned()),
            session_id: session.to_owned(),
            over_at: None,
            tokens_since: None,
            serves_qa: false,
        };
        let mut unwritten = Unwritten::new();
        let first = Instant::now();

        assert!(!waited_out(&mut unwritten, &worker("s1"), first));
        assert!(!waited_out(
            &mut unwritten,
            &worker("s1"),
            first + START_TIMEOUT - Duration::from_secs(1)
        ));
        assert!(waited_out(
            &mut unwritten,
            &worker("s1"),
            first + START_TIMEOUT
        ));
        // A copy's new session is waited for from its own first sight.
        assert!(!waited_out(
            &mut unwritten,
            &worker("s2"),
            first + START_TIMEOUT
        ));
    }

    use super::{Ran, told_read};
    use crate::domain::agents::{AgentRow, parse_rows};
    use crate::domain::transcript::TranscriptTail;
    use crate::host::client::HostError;

    fn row_of(state: &str, status: &str) -> AgentRow {
        let rows = parse_rows(
            &serde_json::json!([{"id": "a1", "sessionId": "s1", "name": "gh-1",
                "kind": "background", "status": status, "state": state, "cwd": "/c"}])
            .to_string(),
        )
        .unwrap()
        .rows;
        rows.into_iter().next().unwrap()
    }

    fn refused() -> HostError {
        HostError::Refused {
            code: crate::host::protocol::HelperErrorCode::Io,
            message: "boom".to_owned(),
        }
    }

    /// Review of the settled turn: a `working`/`idle` row whose transcript call failed is
    /// read again until the deadline, as a wordless `blocked` row's, never adopted on it.
    #[test]
    fn a_failed_tail_read_is_read_again_for_both_rows_the_tail_tells() {
        for row in [row_of("working", "idle"), row_of("blocked", "idle")] {
            assert!(
                matches!(told_read(&row, Err(refused())), Err(Ran::Failed(_))),
                "{row:?}"
            );
            assert!(matches!(
                told_read(&row, Err(HostError::gone())),
                Err(Ran::Lost)
            ));
            let found = TranscriptTail {
                found: true,
                ..TranscriptTail::default()
            };
            assert!(matches!(told_read(&row, Ok(found)), Ok(Some(_))));
        }
        // Not found yet: a booting session's, adopted; a wordless blocked row's, read again.
        assert!(matches!(
            told_read(&row_of("working", "idle"), Ok(TranscriptTail::default())),
            Ok(None)
        ));
        assert!(matches!(
            told_read(&row_of("blocked", "idle"), Ok(TranscriptTail::default())),
            Err(Ran::Failed(_))
        ));
    }

    /// Review of 57d43ce: the board step adopts no `working`/`idle` row whose tail read
    /// failed (its turn may have ended); a booting one's transcript not yet written is
    /// adopted as working.
    #[test]
    fn the_board_step_adopts_no_settled_row_whose_tail_did_not_read() {
        use crate::domain::{HostName, WorkerState};
        let row = row_of("working", "idle");
        let rows = [row.clone()];
        let host = HostName::new("This machine").unwrap();
        let clone = std::path::Path::new("/c");
        let adopt = |told| super::board_adopted(&rows, "gh-1", clone, &host, told);
        assert!(adopt(told_read(&row, Err(refused()))).is_none());
        assert!(adopt(told_read(&row, Err(HostError::gone()))).is_none());
        let booting = adopt(told_read(&row, Ok(TranscriptTail::default())));
        assert_eq!(booting.map(|row| row.state), Some(WorkerState::Working));
    }

    use super::WorkerPorts;
    use crate::domain::RepoName;

    #[test]
    fn a_failed_ports_read_keeps_the_repositorys_last_good_set() {
        let (demo, api) = (
            RepoName::new("acme/demo").unwrap(),
            RepoName::new("acme/api").unwrap(),
        );
        let (desktop, laptop) = (
            crate::domain::HostName::new("Desktop").unwrap(),
            crate::domain::HostName::new("Laptop").unwrap(),
        );
        let mut ports = WorkerPorts::default();
        ports.note((&demo, 5173), &desktop, Some(BTreeSet::from([5174])));
        ports.note((&api, 6173), &desktop, Some(BTreeSet::from([6174])));
        // P3 Task 7: each machine's read is its own; a Worker port busy on Laptop counts.
        ports.note((&demo, 5173), &laptop, Some(BTreeSet::from([5175])));

        ports.note((&demo, 5173), &desktop, None);
        ports.note((&api, 6173), &desktop, Some(BTreeSet::new()));

        assert_eq!(ports.listening(), BTreeSet::from([5174, 5175]));
    }

    /// Issue #7: each dev server of a repository (the whole repository's and a Part's) keeps its
    /// own read: the Part's read does not replace the whole one's.
    #[test]
    fn each_dev_server_of_a_repository_keeps_its_own_read() {
        let demo = RepoName::new("acme/demo").unwrap();
        let desktop = crate::domain::HostName::new("Desktop").unwrap();
        let mut ports = WorkerPorts::default();

        ports.note((&demo, 5173), &desktop, Some(BTreeSet::from([5174])));
        ports.note((&demo, 6006), &desktop, Some(BTreeSet::from([6106])));

        assert_eq!(ports.listening(), BTreeSet::from([5174, 6106]));
    }

    /// Fact F16: a `--bg --worktree <name>` session's log folder is the slug of
    /// `<clone>/.claude/worktrees/<name>`, so the purge names that folder as the session's `cwd`;
    /// a session whose file or own folder the host deleted counts, the slug folder does not.
    /// Unix only: the fake helper is a `sh` script (the `windows` CI job builds no such host).
    #[cfg(unix)]
    #[tokio::test]
    async fn the_purge_names_the_workers_worktree_as_the_sessions_folder() {
        use std::os::unix::fs::PermissionsExt as _;

        use super::{PurgeOrder, purge_logs};
        use crate::domain::worker::WorkerName;
        use crate::domain::{ItemId, RepoName};
        use crate::host::protocol::HELPER_PROTOCOL;
        use crate::host::{HostClient, Launcher};

        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("requests");
        let fake = dir.path().join("fake-helper");
        // Answers `hello` as this build, then each `purge`: the first session's file and the
        // slug folder deleted, nothing of the second.
        let id_of = r#"id=$(printf '%s' "$line" | sed 's/.*"id":"\([^"]*\)".*/\1/')"#;
        let script = format!(
            r#"#!/bin/sh
read -r line
{id_of}
printf '{{"type":"hello","id":"%s","protocol":{HELPER_PROTOCOL},"version":"{version}","os":"linux","arch":"x86_64"}}\n' "$id"
while read -r line; do
  {id_of}
  printf '%s\n' "$line" >> '{log}'
  case "$line" in
    *'"sessionId":"s-1"'*) printf '{{"type":"purged","id":"%s","removed":["/c/projects/x/s-1.jsonl","/c/projects/x"]}}\n' "$id" ;;
    *) printf '{{"type":"purged","id":"%s","removed":["/c/projects/x"]}}\n' "$id" ;;
  esac
done
"#,
            version = env!("CARGO_PKG_VERSION"),
            log = log.display(),
        );
        std::fs::write(&fake, script).unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let client = HostClient::connect(&Launcher::local_at(&fake))
            .await
            .unwrap();
        let order = PurgeOrder {
            item: ItemId::new("acme-demo-15").unwrap(),
            host: None,
            repo: RepoName::new("acme/demo").unwrap(),
            name: WorkerName::new("gh-15-plan").unwrap(),
            session_ids: vec!["s-1".to_owned(), "s-2".to_owned()],
        };

        let deleted = purge_logs(&client, std::path::Path::new("/code/demo"), &order).await;

        assert_eq!(deleted, Ok(1));
        let sent: Vec<serde_json::Value> = std::fs::read_to_string(&log)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let cwds: Vec<&str> = sent
            .iter()
            .map(|frame| frame["cwd"].as_str().unwrap())
            .collect();
        assert_eq!(
            cwds,
            vec![
                "/code/demo/.claude/worktrees/gh-15-plan",
                "/code/demo/.claude/worktrees/gh-15-plan"
            ]
        );
        assert_eq!(sent[0]["type"], "purge");
        assert_eq!(sent[1]["sessionId"], "s-2");
    }

    /// A fake helper (a `sh` script) that serves one dev server: `ports` answers the QA port
    /// once a `serve` started it and until its `cancel`; each request is logged to `log`.
    #[cfg(unix)]
    async fn serving_helper(dir: &std::path::Path) -> crate::host::HostClient {
        use std::os::unix::fs::PermissionsExt as _;

        use crate::host::protocol::HELPER_PROTOCOL;
        use crate::host::{HostClient, Launcher};

        let fake = dir.join("fake-helper");
        let id_of = r#"id=$(printf '%s' "$line" | sed 's/.*"id":"\([^"]*\)".*/\1/')"#;
        let script = format!(
            r#"#!/bin/sh
read -r line
{id_of}
printf '{{"type":"hello","id":"%s","protocol":{HELPER_PROTOCOL},"version":"{version}","os":"linux","arch":"x86_64"}}\n' "$id"
while read -r line; do
  {id_of}
  printf '%s\n' "$line" >> '{log}'
  case "$line" in
    *'"type":"ports"'*)
      if [ -f '{up}' ]; then listening='[4111]'; else listening='[]'; fi
      printf '{{"type":"ports","id":"%s","listening":%s}}\n' "$id" "$listening" ;;
    *'"type":"serve"'*)
      printf '%s' "$id" > '{up}'
      printf '{{"type":"started","id":"%s","pid":4242}}\n' "$id" ;;
    *'"type":"cancel"'*)
      rm -f '{up}'
      printf '{{"type":"exit","id":"%s","code":null,"signal":15,"timedOut":false}}\n' "$id" ;;
  esac
done
"#,
            version = env!("CARGO_PKG_VERSION"),
            log = dir.join("requests").display(),
            up = dir.join("up").display(),
        );
        std::fs::write(&fake, script).unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        HostClient::connect(&Launcher::local_at(&fake))
            .await
            .unwrap()
    }

    /// The helper's requests the fake logged, in order.
    #[cfg(unix)]
    fn requests(dir: &std::path::Path) -> Vec<serde_json::Value> {
        std::fs::read_to_string(dir.join("requests"))
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    /// acme-demo-15's QA server on port 4111 in its worktree.
    #[cfg(unix)]
    fn qa_order() -> super::QaServeOrder {
        super::QaServeOrder {
            item: crate::domain::ItemId::new("acme-demo-15").unwrap(),
            repo: RepoName::new("acme/demo").unwrap(),
            host: None,
            worktree: std::path::PathBuf::from(".claude/worktrees/gh-15"),
            port: 4111,
            sha: "3f9a2c1".to_owned(),
            argv: vec![
                "node".to_owned(),
                "server.mjs".to_owned(),
                "4111".to_owned(),
            ],
            env: std::collections::BTreeMap::from([("PORT".to_owned(), "4111".to_owned())]),
            start_timeout: std::time::Duration::from_secs(5),
            part: None,
            target: super::QaFor::Item,
        }
    }

    /// Bounded resources, Task 11: the engine's QA server runs the command in the Item's
    /// worktree with its environment, gives its address once the port listens, stays while
    /// the Item is wanted, and stops (a `cancel`) once the Item is no longer.
    #[cfg(unix)]
    #[tokio::test]
    async fn the_qa_server_stops_on_release() {
        let dir = tempfile::tempdir().unwrap();
        let client = serving_helper(dir.path()).await;
        let servers = super::DevServers::default();
        let order = qa_order();

        let served = servers
            .serve_qa_on(&client, std::path::Path::new("/code/demo"), &order)
            .await;

        assert_eq!(served.as_deref(), Ok("http://localhost:4111/"));
        let sent = requests(dir.path());
        let serve = sent.iter().find(|frame| frame["type"] == "serve").unwrap();
        assert_eq!(serve["cwd"], "/code/demo/.claude/worktrees/gh-15");
        assert_eq!(
            serve["argv"],
            serde_json::json!(["node", "server.mjs", "4111"])
        );
        assert_eq!(serve["env"], serde_json::json!({"PORT": "4111"}));
        servers
            .release_qa(&BTreeSet::from([(order.item.clone(), super::QaKind::Item)]))
            .await;
        assert!(servers.serves_qa(&order.item), "wanted: it stays");

        servers.release_qa(&BTreeSet::new()).await;

        assert!(!servers.serves_qa(&order.item));
        let sent = requests(dir.path());
        let cancel = sent.iter().find(|frame| frame["type"] == "cancel").unwrap();
        assert_eq!(cancel["id"], serve["id"]);
    }

    /// Bounded resources, Task 11: an Item's clean up runs once its QA server stopped, as the
    /// server runs in the worktree the clean up removes.
    #[cfg(unix)]
    #[tokio::test]
    async fn the_qa_server_stops_before_the_clean_up() {
        let dir = tempfile::tempdir().unwrap();
        let client = serving_helper(dir.path()).await;
        let servers = super::DevServers::default();
        let order = qa_order();
        servers
            .serve_qa_on(&client, std::path::Path::new("/code/demo"), &order)
            .await
            .unwrap();

        let stopped_first = servers
            .after_the_qa_server(&order.item, async {
                requests(dir.path())
                    .iter()
                    .any(|frame| frame["type"] == "cancel")
            })
            .await;

        assert!(stopped_first);
        assert!(!servers.serves_qa(&order.item));
    }

    /// A QA port something else listens on already: no start, and the reason says so.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_qa_port_in_use_starts_no_qa_server() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("up"), "x").unwrap();
        let client = serving_helper(dir.path()).await;
        let servers = super::DevServers::default();

        let served = servers
            .serve_qa_on(&client, std::path::Path::new("/code/demo"), &qa_order())
            .await;

        assert_eq!(
            served,
            Err("something already listens on port 4111".to_owned())
        );
        assert!(
            !requests(dir.path())
                .iter()
                .any(|frame| frame["type"] == "serve")
        );
    }

    /// Fix round 1, C1: an order with no command (the Setup no longer runs a dev server for the
    /// change) answers why, so the Item does not wait for a start that never goes.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_qa_order_with_no_dev_server_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let client = serving_helper(dir.path()).await;
        let servers = super::DevServers::default();
        let order = super::QaServeOrder {
            argv: Vec::new(),
            ..qa_order()
        };

        let served = servers
            .serve_qa_on(&client, std::path::Path::new("/code/demo"), &order)
            .await;

        assert_eq!(served, Err(super::NO_QA_SERVER.to_owned()));
        assert!(
            !requests(dir.path())
                .iter()
                .any(|frame| frame["type"] == "serve")
        );
    }
}
