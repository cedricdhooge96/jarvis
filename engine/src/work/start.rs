//! The start step's board read, from a booting Run to its first state (spec §3, Start steps
//! 2 to 9; the rating, step 10, is the rating queue's): read the scope and its issues, read
//! each repository's Setup (its board words), find the clones, classify and order the rows,
//! move the Items that wait on a blocker On Hold (not a parked one), read the text of each
//! rated Item again for its hash (the carry-over keeps a rating only while it is the same), and hand the board to
//! the Run's loop as data. What it commits, the history lines and the `confirm` included, is
//! `rules`'.
//!
//! The Run's loop first asks each host whose `gh` is not logged in to read its logins again (a
//! `gh auth login` since it connected counts without a Rescan), and the step waits until a
//! host's `gh` is logged in, so the first call has a token, or until every host has reported
//! without one;
//! the host that holds the wait is awaited. The wait has no limit of its own: each host's
//! `hello` and scan timeouts bound it. A read GitHub holds back waits and tries again: the
//! batch stays booting. A read that fails for good says why: the batch's
//! loop sends it as
//! [`WorkOutcome::BoardUnread`](super::WorkOutcome::BoardUnread) and calls this step again.

use crate::domain::repo_setup::MachineTie;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use tokio::sync::{mpsc, watch};

use std::sync::Arc;

use super::queue::Rater;
use super::{
    BatchResults, BatchStart, BatchTask, BoardRead, Link, Runner, SetupBook, WorkCommand, patiently,
};
use crate::domain::agents::AdoptedRow;
use crate::domain::repo_asks::{CloneTrust, RepoFacts};
use crate::domain::worker::WorkerName;
use crate::domain::{
    Begin, BoardContext, BoardEntry, BoardFields, BoardIds, BoardItem, CallKind, Class, GoneAs,
    HoldMove, HoldOutcome, HostName, Issue, IssueKey, ItemId, RepoName, Row, Source, TextHash,
    gone_as, needs_hold, rating_fields, rows_of, scope_targets, text_hash,
};
use crate::github::{
    GithubClient, MoveOutcome, ScopeItem, move_status, read_issues, read_issues_of,
    read_rating_facts, read_scope,
};
use crate::host::HostTokens;
use crate::host::RatingHost;

/// How long the read waits for every host that is not down to scan its clones once, before
/// it binds the repositories to hosts with what was scanned by then.
pub(super) const SCAN_WAIT: Duration = Duration::from_secs(10);
/// Why a read fails when every host has reported and no host's `gh` is logged in.
const NO_GH: &str = "no host has a logged-in gh: log in with `gh auth login` on a host, or Rescan in Settings, Hosts";
/// Why a read fails when the GitHub host's `gh` names no account: "me" decides the Class.
const NO_LOGIN: &str = "the GitHub host's gh login names no account";

/// Whether the read that failed with `reason` wants the logins read again before the next
/// ([`HostTokens::reread_logins`]): it found none, or no `gh` (issue #24). Any other failure
/// does not, as the ask also connects a retrying host at once, ahead of its back-off.
pub(super) fn wants_the_logins(reason: &str) -> bool {
    matches!(reason, NO_GH | NO_LOGIN) || reason.starts_with(crate::host::GH_MISSING)
}

/// The runner `serve` uses: the start step's board read through the GitHub client, with the
/// clones and the login of the hosts, then the ratings (`super::run_loop`).
#[derive(Clone)]
pub struct BoardRunner {
    github: GithubClient,
    hosts: HostTokens,
    /// What the machine has once, handed to every reader and the executor (Ruling R18).
    machine: super::Machine,
}

impl BoardRunner {
    /// A runner that reads through `github` and finds the clones and "me" on `hosts`.
    #[must_use]
    pub fn new(github: GithubClient, hosts: HostTokens) -> Self {
        Self {
            github,
            hosts,
            machine: super::Machine::default(),
        }
    }
}

impl Runner for BoardRunner {
    fn lookup(&self, lookup: super::Lookup) -> super::LookupTask {
        let github = self.github.clone();
        let hosts = self.hosts.clone();
        Box::pin(async move {
            match lookup {
                super::Lookup::SaveFlows(order) => {
                    super::Looked::Saved(super::flow_file::save(hosts, github, *order).await)
                }
                super::Lookup::Issues { repo, filter } => super::Looked::Issues(
                    crate::github::pick::pick_issues(&github, &repo, &filter).await,
                ),
                super::Lookup::Preview(source) => {
                    super::Looked::Preview(crate::github::pick::preview(&github, &source).await)
                }
                super::Lookup::Repos(query) => super::Looked::Repos(
                    super::repos::list(&hosts, &github, query.as_deref()).await,
                ),
                super::Lookup::Access(repo) => super::Looked::Access {
                    read: super::repos::read_access(&hosts, &github, &repo).await,
                    repo,
                },
                super::Lookup::FlowIssue { key, flow } => super::Looked::FlowIssue {
                    read: crate::github::read_issue(&github, &key)
                        .await
                        .map(|issue| issue.map(Box::new)),
                    key,
                    flow,
                },
            }
        })
    }

    fn start(
        &self,
        start: BatchStart,
        results: BatchResults,
        commands: mpsc::UnboundedReceiver<WorkCommand>,
    ) -> BatchTask {
        Box::pin(super::run_loop(
            self.github.clone(),
            self.hosts.clone(),
            self.machine.clone(),
            start,
            results,
            commands,
        ))
    }

    fn executor(
        &self,
        start: super::ExecutorStart,
        results: BatchResults,
        commands: mpsc::UnboundedReceiver<WorkCommand>,
    ) -> BatchTask {
        Box::pin(super::executor::run(
            self.github.clone(),
            self.hosts.clone(),
            self.machine.clone(),
            start,
            results,
            commands,
        ))
    }
}

/// One Run's start step.
pub(super) struct StartStep<'a> {
    pub(super) github: &'a GithubClient,
    pub(super) hosts: &'a HostTokens,
    pub(super) link: &'a Link,
    /// `--write-guard`: no agents list is read, no row adopted (Ruling 3B-P7: no app Worker
    /// exists under the guard).
    pub(super) write_guard: bool,
}

impl StartStep<'_> {
    /// The board of the Run `begin` began, with no On Hold move for the Items the user
    /// `parked` as they are when the cards move; `Err` with the reason when a read fails for
    /// good.
    pub(super) async fn read(
        &self,
        begin: &Begin,
        setups: &watch::Receiver<SetupBook>,
        parked: &watch::Receiver<BTreeSet<ItemId>>,
        elsewhere: &watch::Receiver<BTreeSet<IssueKey>>,
    ) -> Result<(BoardRead, Seen), String> {
        let scope = &begin.scope;
        // The token's host first: a call before it backs off as `unreachable` for a minute.
        // "me" is that host's login, read once here, so a host that drops later changes
        // nothing; a logged-in `gh` whose output names no account fails the read. No `gh` on
        // any ticked machine says so, not "not logged in" (issue #24).
        if !self.logged_in().await {
            return Err(self.hosts.gh_missing().unwrap_or_else(|| NO_GH.to_owned()));
        }
        let me = self
            .hosts
            .github_login()
            .ok_or_else(|| NO_LOGIN.to_owned())?;
        let read = self.patiently(|| read_scope(self.github, scope)).await?;
        let issues = self
            .patiently(|| read_issues(self.github, &read.items))
            .await?;
        let entries = entries_of(&read.items, &issues);
        let repos = repos_of(&read.items, scope);
        let book = setups.borrow().clone();
        if !self.hosts.scanned(SCAN_WAIT).await {
            tracing::warn!(batch = %self.link.batch, "a host did not scan its clones in time");
        }
        let clones = self.hosts.clone_candidates();
        let status = |repo: &RepoName| book.setup(repo).status_words();
        let elsewhere = elsewhere.borrow().clone();
        let rows = rows_of(
            &entries,
            &BoardContext {
                me: &me,
                clones: &clones,
                elsewhere: &elsewhere,
                status: &status,
            },
        );
        let holds = if scope.is_project() {
            hold_step(
                self.github,
                Some(self.link),
                &read.items,
                read.board.as_ref(),
                &rows,
                &book,
                parked,
                &BTreeMap::new(),
            )
            .await
        } else {
            // A scope without a board has no Status to set.
            Vec::new()
        };
        let hashes = self.hashes(begin, &rows, &book, read.board.as_ref()).await;
        let gone = self.gone(begin, &rows).await;
        let adopted = self.adopted(begin, &rows).await;
        let seen = Seen {
            me,
            items: read.items,
            issues,
        };
        let board = BoardRead {
            rows,
            iteration: read.iteration,
            repos,
            board: read.board,
            holds,
            hashes,
            resumed: begin.resumed,
            gone,
            adopted,
        };
        Ok((board, seen))
    }

    /// How each Item the resumed Run watched (`begin.watched`) and `rows` no longer name left
    /// the scope while the engine was down, from its issue read again, as the poll ends one
    /// (`gone_as`, Ruling B-T11e). Nothing to read for a new Run. A read that fails for good
    /// leaves them as they are, as the poll does (Ruling B-F6): reading the board again here
    /// would come after its On Hold moves were written.
    async fn gone(&self, begin: &Begin, rows: &[Row]) -> BTreeMap<ItemId, GoneAs> {
        let named: BTreeSet<&IssueKey> = rows.iter().filter_map(|row| row.key.as_ref()).collect();
        let gone: Vec<IssueKey> = begin
            .watched
            .iter()
            .filter(|key| !named.contains(key))
            .cloned()
            .collect();
        if gone.is_empty() {
            return BTreeMap::new();
        }
        match self
            .patiently(|| read_issues_of(self.github, &gone, CallKind::UserRead))
            .await
        {
            Ok(read) => gone_as(&gone, &read),
            Err(reason) => {
                tracing::warn!(
                    batch = %self.link.batch,
                    %reason,
                    "the gone Items' issues did not read; they stay as they are"
                );
                BTreeMap::new()
            }
        }
    }

    /// The live rows a new Run adopts as its Items' Workers (I12): by each board Item's
    /// Worker name and its clone (`workers::adoptable_rows`). None for a resumed Run, whose
    /// reconcile follows its own Workers, and none under the write guard (Ruling 3B-P7: no app
    /// Worker exists under it, none starts and none is adopted; another `claude` session's Workers
    /// may live in the same clones, and no agents list is read).
    async fn adopted(&self, begin: &Begin, rows: &[Row]) -> BTreeMap<ItemId, AdoptedRow> {
        if begin.resumed || self.write_guard {
            return BTreeMap::new();
        }
        let items: Vec<(ItemId, RepoName, WorkerName)> = rows
            .iter()
            .filter_map(|row| {
                let key = row.key.as_ref()?;
                let name = WorkerName::new(format!("gh-{}", key.number))?;
                Some((row.id.clone(), key.repo.clone(), name))
            })
            .collect();
        super::workers::adoptable_rows(self.hosts, &items).await
    }

    /// Waits for a logged-in GitHub host ([`HostTokens::logged_in`]); while it waits, the
    /// first host in order that is settling is the one the Run waits for (`awaited`, Ruling
    /// B-T1b: a down first host that was logged in holds the start), cleared once it ends.
    async fn logged_in(&self) -> bool {
        let mut hosts = self.hosts.clone();
        let wait = self.hosts.logged_in();
        tokio::pin!(wait);
        let mut shown: Option<HostName> = None;
        let logged_in = loop {
            let settling = hosts.settling_host();
            if settling != shown {
                shown = settling;
                self.link.await_hosts(shown.iter().cloned().collect()).await;
            }
            tokio::select! {
                logged_in = &mut wait => break logged_in,
                more = hosts.changed() => if !more {
                    break (&mut wait).await;
                },
            }
        };
        if shown.is_some() {
            self.link.await_hosts(BTreeSet::new()).await;
        }
        logged_in
    }

    /// The text hash of each rated Item of the board (`begin.rated`), read again so the
    /// carry-over keeps a rating only while its text is the same. A read that fails leaves
    /// the Item out, which keeps its rating (Ruling B-T4d).
    async fn hashes(
        &self,
        begin: &Begin,
        rows: &[Row],
        setups: &SetupBook,
        board: Option<&BoardIds>,
    ) -> BTreeMap<ItemId, TextHash> {
        let project = board.map(|board| board.project_id.as_str());
        let mut hashes = BTreeMap::new();
        for row in rows.iter().filter(|row| begin.rated.contains_key(&row.id)) {
            let Some(key) = &row.key else { continue };
            let fields = rating_fields(
                &setups.setup(&key.repo),
                &setups.flow_of_item(&key.repo, &row.id),
            );
            let read = self
                .patiently(|| {
                    read_rating_facts(self.github, key, &fields, project, CallKind::UserRead)
                })
                .await;
            match read {
                Ok(facts) => {
                    hashes.insert(row.id.clone(), text_hash(&facts));
                }
                Err(reason) => {
                    tracing::warn!(batch = %self.link.batch, item = %row.id, reason, "a rated Item's text was not read: its rating is kept");
                }
            }
        }
        hashes
    }

    /// Runs `call` until GitHub answers it, telling the actor the Run waits at each wait
    /// (`super::patiently`).
    async fn patiently<T, F, Fut>(&self, call: F) -> Result<T, String>
    where
        F: Fn() -> Fut,
        Fut: std::future::Future<Output = Result<T, crate::github::ReadError>>,
    {
        patiently(self.github, Some(self.link), call).await
    }
}

/// What the start step read beside its board, for the poll (`super::poll`): "me", and the
/// scope's Items and issues as read.
pub(super) struct Seen {
    /// The GitHub host's login.
    pub(super) me: String,
    /// The scope's Items.
    pub(super) items: Vec<ScopeItem>,
    /// Their issues.
    pub(super) issues: BTreeMap<IssueKey, Option<Issue>>,
}

/// Moves each Item of `rows` that waits on a blocker to its Setup's hold word (D9), where
/// the Setup has a board: the start step's and the poll's On Hold step. What came of each
/// move is the Item's history line. A parked Item gets no board Status (issue #14): `parked`
/// is read at each row, and again at each try of its move, so a clarify taken while the read
/// or the move itself waited out a limit counts (Rulings B-T8c, B-T10a): such an Item gets
/// no move and no line. A card in `guarded` whose row shows the Status it had when the write
/// guard reported it is neither moved nor reported again (the poll's, Ruling B-T10f). Each
/// wait tells the actor through `link`, when given.
#[expect(
    clippy::too_many_arguments,
    reason = "the board, its rows and what the batch knows of them, each once"
)]
pub(super) async fn hold_step(
    github: &GithubClient,
    link: Option<&Link>,
    items: &[ScopeItem],
    board: Option<&BoardIds>,
    rows: &[Row],
    setups: &SetupBook,
    parked: &watch::Receiver<BTreeSet<ItemId>>,
    guarded: &BTreeMap<IssueKey, Option<String>>,
) -> Vec<HoldMove> {
    let cards: BTreeMap<IssueKey, &str> = items
        .iter()
        .filter_map(|item| Some((key_of(item)?, item.item_id.as_deref()?)))
        .collect();
    let mut holds = Vec::new();
    for row in rows.iter().filter(|row| !parked.borrow().contains(&row.id)) {
        let Some(key) = &row.key else { continue };
        let setup = setups.setup(&key.repo);
        if !setup.moves_cards() || !needs_hold(row, &setup.status_words()) {
            continue;
        }
        let words = setup.status_words();
        let Some(card) = cards.get(key) else { continue };
        if guarded.get(key) == Some(&row.fields.status) {
            continue;
        }
        // While the workspace is paused nothing is written to the board (P3 Task 5): the move
        // is reported, and the rules hand it out as work the pause holds.
        if setups.paused {
            holds.push(HoldMove {
                item: row.id.clone(),
                hold: words.hold,
                why: row.why.clone().unwrap_or_default(),
                outcome: HoldOutcome::Paused,
            });
            continue;
        }
        let parked_now = || parked.borrow().contains(&row.id);
        let Some(outcome) = move_card(github, link, board, card, &words.hold, parked_now).await
        else {
            continue;
        };
        holds.push(HoldMove {
            item: row.id.clone(),
            hold: words.hold,
            why: row.why.clone().unwrap_or_default(),
            outcome,
        });
    }
    holds
}

/// Moves the project item `card` to the Status `status` on `board` (the On Hold move of the
/// start step, a poll's change and the On Hold proposal's Yes; Plan 3A's move to done), sat
/// out while GitHub holds it back: what came of it, or none when `skip` says so at a try (the
/// Item was parked meanwhile). A board without a Status field, or without that word, gets no
/// move (Ruling T10a).
pub(super) async fn move_card(
    github: &GithubClient,
    link: Option<&Link>,
    board: Option<&BoardIds>,
    card: &str,
    status: &str,
    skip: impl Fn() -> bool,
) -> Option<HoldOutcome> {
    let Some((board, option)) = board.and_then(|board| Some((board, board.options.get(status)?)))
    else {
        return Some(HoldOutcome::NoSuchStatus);
    };
    let moved = patiently(github, link, || async {
        if skip() {
            return Ok(None);
        }
        move_status(
            github,
            &board.project_id,
            card,
            &board.status_field_id,
            option,
        )
        .await
        .map(Some)
    })
    .await;
    match moved {
        Ok(None) => None,
        Ok(Some(MoveOutcome::Moved)) => Some(HoldOutcome::Moved),
        Ok(Some(MoveOutcome::Guarded)) => Some(HoldOutcome::Guarded),
        Err(reason) => Some(HoldOutcome::Refused(reason)),
    }
}

/// The repositories of `rows`' Todo Items, each once, in the rows' order.
pub(super) fn todo_repos(rows: &[Row]) -> Vec<RepoName> {
    let mut repos: Vec<RepoName> = Vec::new();
    for row in rows.iter().filter(|row| row.class == Class::Todo) {
        if let Some(key) = &row.key
            && !repos.contains(&key.repo)
        {
            repos.push(key.repo.clone());
        }
    }
    repos
}

/// What the Run reads of each of `repos` (the board step's, once per Run, then one a poll's
/// change or a request brings in), in their order (spec §9.1, D4): whether its clone's host
/// trusts the clone, with "me". A trust read that fails (a host down, a refused call) reads as
/// untrusted, so the engine writes the key; a host that cannot work the Items
/// (`RatingHost::Unfit`: no `claude` or no home) reads as [`CloneTrust::HostUnfit`], and no
/// trust is written. No CODEOWNERS file is read: GitHub requests the code owners itself (issue
/// #8). A repository no host holds a clone of has no Todo Item (its Items are `blocked`), so it
/// is not read.
pub(super) async fn facts_of(
    hosts: &HostTokens,
    repos: &[(RepoName, MachineTie)],
    me: &str,
) -> Vec<RepoFacts> {
    let mut facts = Vec::new();
    for (repo, tie) in repos {
        // Review I3: on the Tie's machine (an `Order`'s first ticked one with the clone), never
        // the first in host order.
        let Some((host, clone)) = hosts.tied_clone(repo, tie) else {
            continue;
        };
        let trust = match hosts.rating_host_tied(repo, tie) {
            RatingHost::Ready { client, .. } => match client.trust(&clone, false).await {
                Ok(true) => CloneTrust::Trusted,
                Ok(false) => CloneTrust::Untrusted,
                Err(error) => {
                    tracing::warn!(%repo, %error, "the clone's trust did not read: read as untrusted");
                    CloneTrust::Untrusted
                }
            },
            RatingHost::Unfit { reason, .. } => {
                tracing::info!(%repo, %host, reason, "the clone's host cannot work its Items: no trust written");
                CloneTrust::HostUnfit
            }
            RatingHost::Down { .. } | RatingHost::NoClone => {
                tracing::warn!(%repo, %host, "the clone's host cannot read its trust: read as untrusted");
                CloneTrust::Untrusted
            }
        };
        facts.push(RepoFacts {
            repo: repo.clone(),
            host,
            clone,
            trust,
            me: me.to_owned(),
        });
    }
    facts
}

/// The Class table's entries: each Item with its issue, titled as the issue is.
pub(super) fn entries_of(
    items: &[ScopeItem],
    issues: &BTreeMap<IssueKey, Option<Issue>>,
) -> Vec<BoardEntry> {
    items
        .iter()
        .map(|item| {
            let issue = key_of(item).and_then(|key| issues.get(&key).cloned().flatten());
            let mut board_item = item.board_item();
            if let Some(title) = issue.as_ref().map(|issue| &issue.title)
                && !title.is_empty()
            {
                board_item.title.clone_from(title);
            }
            BoardEntry {
                item: board_item,
                issue,
            }
        })
        .collect()
}

/// The Run's repositories: the Items', else the ones the scope names (not a project's
/// `owner/*`).
fn repos_of(items: &[ScopeItem], scope: &Source) -> BTreeSet<RepoName> {
    let mut repos: BTreeSet<RepoName> = items.iter().filter_map(|item| item.repo.clone()).collect();
    if repos.is_empty() {
        repos = scope_targets(scope)
            .iter()
            .filter(|target| !target.ends_with("/*"))
            .filter_map(|target| RepoName::new(target).ok())
            .collect();
    }
    repos
}

pub(super) fn key_of(item: &ScopeItem) -> Option<IssueKey> {
    item.key()
}

/// The issue `key` a request names, read (a read the user started, `CallKind::UserRead`) and
/// classified as a scope Item of no board: with "me", the hosts' clones and the Status words
/// of its repository's Setup. `Err` with the reason when the read fails for good, or the token cannot
/// read the issue. Whether it becomes an Item is `rules`'.
pub(super) async fn read_request(
    rater: Arc<Rater>,
    me: String,
    key: IssueKey,
) -> Result<Row, String> {
    let keys = std::slice::from_ref(&key);
    let issues = patiently(&rater.github, None, || {
        read_issues_of(&rater.github, keys, CallKind::UserRead)
    })
    .await?;
    let issue = issues
        .get(&key)
        .cloned()
        .flatten()
        .ok_or_else(|| format!("{key} is not readable with this token"))?;
    let entry = BoardEntry {
        item: BoardItem {
            repo: Some(key.repo.clone()),
            n: Some(key.number),
            title: issue.title.clone(),
            fields: BoardFields::default(),
            review: None,
        },
        issue: Some(issue),
    };
    let words = rater.setup_of(&key.repo).status_words();
    let clones = rater.hosts.clone_candidates();
    let status = |_: &RepoName| words.clone();
    let elsewhere = rater.elsewhere.borrow().clone();
    let context = BoardContext {
        me: &me,
        clones: &clones,
        elsewhere: &elsewhere,
        status: &status,
    };
    rows_of(&[entry], &context)
        .into_iter()
        .next()
        .ok_or_else(|| format!("{key} reads as no row"))
}

#[cfg(test)]
mod tests {
    use super::{NO_GH, NO_LOGIN, key_of, wants_the_logins};
    use crate::domain::review_items::ReviewHit;
    use crate::domain::{BoardFields, RepoName, Timestamp};
    use crate::github::ScopeItem;

    /// A PR of the review search: its number is a PR's, so the work layer reads no issue of it.
    #[test]
    fn key_of_a_review_hit_is_none() {
        let repo = RepoName::new("acme/api").unwrap();
        let hit = ReviewHit {
            repo: repo.clone(),
            n: 482,
            title: "Bump serde".to_owned(),
            created_at: Timestamp::new("2026-12-06T08:12:00.000Z").unwrap(),
            head: "3f1c9a526f1e4b0e9d540a6b6d1e7c01a2b3c4d5".to_owned(),
            base: "main".to_owned(),
            draft: false,
            head_in_fork: Some(false),
            author: "dependabot[bot]".to_owned(),
            author_is_bot: true,
        };
        let mut item = ScopeItem {
            item_id: None,
            repo: Some(repo),
            n: Some(482),
            title: "Bump serde".to_owned(),
            fields: BoardFields::default(),
            review: Some(hit),
        };
        assert_eq!(key_of(&item), None);
        item.review = None;
        assert_eq!(key_of(&item).map(|key| key.number), Some(482));
    }

    #[test]
    fn only_a_read_that_found_no_login_wants_the_logins_again() {
        assert!(wants_the_logins(NO_GH));
        assert!(wants_the_logins(NO_LOGIN));
        assert!(!wants_the_logins("no view 9 in project acme/7"));
    }
}
