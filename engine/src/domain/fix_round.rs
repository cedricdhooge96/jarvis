//! A PR's fix round after its send (user-flow spec §6.2 step 12, §10 rule 5; P1 Task 11): what
//! the engine keeps on the Item's `pr` between the round's `fix:` text and its end
//! ([`OpenRound`], engine-only), and the lines of the engine's answer.
//!
//! The round's text keys each open thread `T<k>` ([`keyed_threads`]); the Worker's `FIXED:` end
//! names a key per reply (`worker::WorkerResult::Fixed`; a `READY:` end while the round is open
//! gives its `Reply` blocks so too), which [`OpenRound::take_replies`] resolves against the key
//! map (an unknown key is one line, [`unknown_key`]). After the Task 9
//! checks pass the engine pushes (a conflict round under `rebase` with a lease on the head the
//! round was sent at, [`OpenRound::lease`]; under the write guard the round waits for a `retry`),
//! posts each reply once, marked as the engine's ([`REPLY_MARKER`]: the user's account posts it,
//! so `pr_facts` tells it from the user's own comment by the marker; an older engine's unmarked
//! reply on the user's own thread reads as the user's comment, one more round after the upgrade)
//! ([`ANSWERS`]; a reply leaves
//! the list in the commit that writes its
//! line, so a restart sends only the rest, and a restart reads the PR first and drops a reply
//! GitHub already shows, [`ANSWERS_CHECKING`]), then asks each person (never the user) whose
//! thread got a reply to review again. What a result commits is `rules`'.
//!
//! After a step's fix rounds and its one escalation (§10 rule 6) the step failed, and its "If
//! it fails" (D11, P4 Task 4) decides what follows ([`if_fails`], [`FailWay`]): Stop (blocked
//! with its reason and RETRY, the default), Retry (the step runs once more by itself, then
//! Stop), Ask me (the failure card) or Skip (a history line, then the next step); Skip only
//! where the step may be skipped (`flow::may_be_skipped`). `rules::if_fails` applies it.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::flow::{self, IfFails, ResolvedFlow};
use super::flow_step::BuiltInStep;
use super::follow::Fix;
use super::ids::Timestamp;
use super::item::{FixRound, Item, Pr, RoundCause};
use super::pr_facts::{OpenThread, PrFacts};
use super::repo_settings::ConflictWay;
use super::worker::{ThreadKey, sha12};

/// What a step that failed does (D11; see the module head).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FailWay {
    /// Blocked, with its reason and RETRY.
    Stop,
    /// The step runs once more by itself.
    RetryOnce,
    /// The failure card asks; with Skip this step when `skip`.
    Ask {
        /// Whether the step may be skipped.
        skip: bool,
    },
    /// A history line, then the next step.
    Skip,
}

/// What step `step` of `flow` does once it failed after its fix rounds and its one escalation
/// (D11): its If it fails, where Retry is spent once `retried` names the step (Stop then, until
/// the user's RETRY), and Skip is Stop on a step that may not be skipped.
#[must_use]
pub(crate) fn if_fails(flow: &ResolvedFlow, step: BuiltInStep, retried: &[BuiltInStep]) -> FailWay {
    let skip = flow::may_be_skipped(flow, step);
    match flow::if_fails_of(flow, step) {
        IfFails::Retry if !retried.contains(&step) => FailWay::RetryOnce,
        IfFails::AskMe => FailWay::Ask { skip },
        IfFails::Skip if skip => FailWay::Skip,
        IfFails::Stop | IfFails::Retry | IfFails::Skip => FailWay::Stop,
    }
}

/// The most of one comment's text a round's text carries, in characters.
pub(crate) const MAX_BODY: usize = 2_000;

/// The most of a reply's text the engine posts, in characters (GitHub takes 65 536).
pub(crate) const MAX_REPLY: usize = 60_000;

/// The last line of every reply the engine posts (an HTML comment GitHub does not show), as the
/// hand-off comment is marked: the user's account posts it, so in a one-account repository only
/// the marker tells the engine's reply from the user's own comment ([`is_engine_reply`]).
pub(crate) const REPLY_MARKER: &str = "<!-- jarvis: reply -->";

/// The text the engine posts for a reply `body`: the body, a blank line and [`REPLY_MARKER`].
#[must_use]
pub(crate) fn posted_body(body: &str) -> String {
    format!("{}\n\n{REPLY_MARKER}", body.trim_end())
}

/// Whether a comment's `body` is a reply the engine posted: its last non-empty line is
/// [`REPLY_MARKER`]. Only a comment of the user's account counts (`pr_facts` checks the author).
#[must_use]
pub(crate) fn is_engine_reply(body: &str) -> bool {
    body.lines().map(str::trim).rfind(|line| !line.is_empty()) == Some(REPLY_MARKER)
}

/// `body` without the [`REPLY_MARKER`] line: what a later round's text quotes of the engine's
/// reply.
#[must_use]
pub(crate) fn without_marker(body: &str) -> &str {
    if is_engine_reply(body) {
        body.trim_end()
            .strip_suffix(REPLY_MARKER)
            .map_or(body, str::trim_end)
    } else {
        body
    }
}

/// An Item's `next` while the engine posts its Worker's replies on the review threads.
pub(crate) const ANSWERS: &str = "answers the review threads";

/// An Item's `next` while a restart reads the PR to see which replies landed before it posts
/// the rest.
pub(crate) const ANSWERS_CHECKING: &str = "checks which replies landed";

/// The line of a restart's read that failed: which replies landed cannot be told, so none is
/// posted until a read succeeds.
pub(crate) const WAIT_FOR_A_READ: &str = "replies wait for a read of the PR: none posted twice";

/// The line of a restart's read with no GitHub login: which replies landed cannot be told, so
/// none is posted until a read with the login.
pub(crate) const WAIT_FOR_THE_LOGIN: &str = "replies wait for the GitHub login: none posted twice";

/// The open fix round of a PR (engine-only): set when a round's text is sent, gone at its end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenRound {
    /// The PR's node id: the re-request names it.
    pub pr_id: String,
    /// The round's text, which an escalation's new session gets again.
    pub text: String,
    /// The threads the text keyed, by key (`T1`, `T2`, …).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub keys: BTreeMap<String, KeyedThread>,
    /// A conflict round's lease: the PR's head when the round was sent, which the remote
    /// branch must still have when the engine pushes (`--force-with-lease`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lease: Option<String>,
    /// The Worker's replies not posted yet, in its order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replies: Vec<Reply>,
    /// The people whose thread got a reply, each login and node id: asked to review again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub answered: Vec<(String, String)>,
}

/// A thread a round's text keyed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyedThread {
    /// Its node id.
    pub id: String,
    /// Where it is (`OpenThread::place`): the reply's line names it.
    pub place: String,
    /// Its opener's login.
    pub opener: String,
    /// Its opener's node id, when GitHub gave one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opener_id: Option<String>,
    /// Its opener is a bot (asked again by the resolve, never by the re-request).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_bot: bool,
}

/// One reply of the Worker's, to post on its thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reply {
    /// The key it named.
    pub key: String,
    /// The thread.
    pub thread: KeyedThread,
    /// Its text.
    pub body: String,
}

impl OpenRound {
    /// The round of `fix` sent with `text` on the PR of `facts`, under the conflict `way`: a
    /// review round keys its open threads ([`keyed_threads`]; a thread the user opened asks no
    /// one again: GitHub asks no PR author to review); a conflict round under `rebase` leases the
    /// head it was sent at (under `merge` a plain push refuses a rewritten branch).
    #[must_use]
    pub(crate) fn of(fix: &Fix, facts: &PrFacts, text: &str, way: ConflictWay) -> Self {
        let me = facts.me.as_deref();
        let keys = match fix {
            Fix::Review { .. } => keyed_threads(facts)
                .map(|(key, thread)| {
                    let mut keyed = keyed(thread);
                    if me == Some(keyed.opener.as_str()) {
                        keyed.opener_id = None;
                    }
                    (key, keyed)
                })
                .collect(),
            _ => BTreeMap::new(),
        };
        let leased = matches!(fix, Fix::Conflict) && way == ConflictWay::Rebase;
        OpenRound {
            pr_id: facts.id.clone(),
            text: text.to_owned(),
            keys,
            lease: leased.then(|| facts.head_oid.clone()),
            replies: Vec::new(),
            answered: Vec::new(),
        }
    }

    /// Takes the Worker's `replies` (a `FIXED:` end's), each by its key: a reply to a thread
    /// this round keyed waits for the push (a newer one to the same thread replaces the older:
    /// a checks round's second `FIXED:`); the [`unknown_key`] line of each other key.
    pub(crate) fn take_replies(&mut self, replies: &[(ThreadKey, String)]) -> Vec<String> {
        let mut dropped = Vec::new();
        for (key, body) in replies {
            let key = key.to_string();
            let Some(thread) = self.keys.get(&key) else {
                dropped.push(unknown_key(&key));
                continue;
            };
            let reply = Reply {
                key: key.clone(),
                thread: thread.clone(),
                body: cut(body, MAX_REPLY),
            };
            match self.replies.iter_mut().find(|known| known.key == key) {
                Some(known) => *known = reply,
                None => self.replies.push(reply),
            }
        }
        dropped
    }

    /// The replies a restart's read shows landed (Review Focus 2): each whose thread's last
    /// comment (`last`, by thread id: author and text) is the user's (`me`) with the reply's
    /// own text, whoever opened the thread. Each leaves the list as [`OpenRound::landed`]
    /// does; their places.
    pub(crate) fn landed_in(
        &mut self,
        last: &BTreeMap<String, (String, String)>,
        me: &str,
    ) -> Vec<String> {
        let shown: Vec<String> = self
            .replies
            .iter()
            .filter(|reply| {
                // As the engine posts it, marked; or unmarked, as an engine before the marker did.
                last.get(&reply.thread.id).is_some_and(|(author, body)| {
                    author == me
                        && (same_text(body, &posted_body(&reply.body))
                            || same_text(body, &reply.body))
                })
            })
            .map(|reply| reply.thread.id.clone())
            .collect();
        shown
            .iter()
            .filter_map(|thread| self.landed(thread, true))
            .collect()
    }

    /// The reply to `thread` landed (sent, or held by the guard when `asked`; a refused one
    /// with `asked` false): it leaves the list, and its opener, a person with a node id, is
    /// asked to review again when `asked`. Its thread's place, none when no reply waits on it.
    pub(crate) fn landed(&mut self, thread: &str, asked: bool) -> Option<String> {
        let at = self
            .replies
            .iter()
            .position(|reply| reply.thread.id == thread)?;
        let reply = self.replies.remove(at);
        if asked
            && !reply.thread.by_bot
            && let Some(id) = reply.thread.opener_id.clone()
            && !self
                .answered
                .iter()
                .any(|(login, _)| *login == reply.thread.opener)
        {
            self.answered.push((reply.thread.opener.clone(), id));
        }
        Some(reply.thread.place)
    }
}

/// Whether GitHub's `shown` text is the reply `sent`: the same words, line ends and the
/// space around them aside.
fn same_text(shown: &str, sent: &str) -> bool {
    let lines = |text: &str| -> Vec<String> {
        text.trim()
            .lines()
            .map(|line| line.trim_end().to_owned())
            .collect()
    };
    lines(shown) == lines(sent)
}

/// `thread` as the key map keeps it.
fn keyed(thread: &OpenThread) -> KeyedThread {
    KeyedThread {
        id: thread.id.clone(),
        place: thread.place(),
        opener: thread.opener().to_owned(),
        opener_id: thread.opener_id.clone(),
        by_bot: thread.by_bot,
    }
}

/// The open threads of `facts`, each with its key `T<k>` (from 1, oldest first).
pub(crate) fn keyed_threads(facts: &PrFacts) -> impl Iterator<Item = (String, &OpenThread)> {
    facts
        .open_threads
        .iter()
        .enumerate()
        .map(|(at, thread)| (format!("T{}", at + 1), thread))
}

/// `text` cut to `max` characters, an ellipsis marking the cut.
#[must_use]
pub(crate) fn cut(text: &str, max: usize) -> String {
    let text = text.trim();
    match text.char_indices().nth(max) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}

/// The cause of a round of `fix`.
#[must_use]
pub(crate) fn cause_of(fix: &Fix) -> RoundCause {
    match fix {
        Fix::Review { .. } => RoundCause::Review,
        Fix::Checks(_) | Fix::PrText { .. } => RoundCause::Checks,
        Fix::Conflict => RoundCause::Conflict,
        Fix::Design(_) => RoundCause::Design,
    }
}

/// Who a round of `fix` on `facts` answers: a review round's first person who asked (an open
/// thread's opener, a changes-requested reviewer, a comment's author; a bot's thread when no
/// person asked), a checks round's first failing check (Ruling R37); none for a conflict or the
/// design check.
#[must_use]
pub(crate) fn by_of(fix: &Fix, facts: &PrFacts) -> Option<String> {
    match fix {
        Fix::Review { .. } => facts
            .open_threads
            .iter()
            .find(|thread| !thread.by_bot)
            .map(|thread| thread.opener().to_owned())
            .or_else(|| facts.changes_requested.first().cloned())
            .or_else(|| {
                facts
                    .kept_comments
                    .first()
                    .map(|comment| comment.author.clone())
            })
            .or_else(|| {
                facts
                    .open_threads
                    .first()
                    .map(|thread| thread.opener().to_owned())
            })
            .or_else(|| {
                facts
                    .bot_comments
                    .first()
                    .map(|comment| comment.author.clone())
            }),
        Fix::Checks(names) | Fix::PrText { checks: names, .. } => names.first().cloned(),
        Fix::Conflict | Fix::Design(_) => None,
    }
}

/// A new round on `pr`: `cause`, `by`, at `now`, not pushed yet.
pub(crate) fn add_round(pr: &mut Pr, cause: RoundCause, by: Option<String>, now: &Timestamp) {
    let n = u32::try_from(pr.rounds.len()).unwrap_or(u32::MAX - 1) + 1;
    pr.rounds.push(FixRound {
        n,
        cause,
        by,
        head: None,
        at: now.clone(),
    });
}

/// The rounds of `pr` not pushed yet get the head the engine pushed.
pub(crate) fn pushed(pr: &mut Pr, head: &str) {
    for round in pr.rounds.iter_mut().filter(|round| round.head.is_none()) {
        round.head = Some(head.to_owned());
    }
    if let Some(open) = pr.open_round.as_mut() {
        open.lease = None;
    }
}

/// Undoes the newest round of `pr` when it was not pushed (its fix reached no Worker).
pub(crate) fn void_newest(pr: &mut Pr) {
    if pr.rounds.last().is_some_and(|round| round.head.is_none()) {
        pr.rounds.pop();
    }
    pr.open_round = None;
}

/// The line of a PR's base fetched for its conflict round at `head`: "fetched origin/<base> @
/// <head12>".
#[must_use]
pub(crate) fn fetched(base: &str, head: &str) -> String {
    format!("fetched origin/{base} @ {}", sha12(head))
}

/// The line of a base fetch that failed: "could not fetch origin/<base> @ <head12>: <reason>".
#[must_use]
pub(crate) fn could_not_fetch(base: &str, head: &str, reason: &str) -> String {
    format!("could not fetch origin/{base} @ {}: {reason}", sha12(head))
}

/// Whether `item`'s base `base` was fetched (or tried) for its conflict round at `head`.
#[must_use]
pub(crate) fn base_fetched(item: &Item, base: &str, head: &str) -> bool {
    base_fetch(item, base, head).is_some()
}

/// What the engine's fetch of a conflict round's base came to, as the round's text tells the
/// agent: never "fetched" unless it landed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BaseFetch {
    /// The fetch landed: the clone's `origin/<base>` is the PR's base now.
    Fetched,
    /// The fetch failed or did not run (no base read): the agent works from the
    /// `origin/<base>` its clone has.
    NotFetched,
}

/// What `item`'s fetch of `base` for its conflict round at `head` came to, by its line
/// ([`fetched`] or [`could_not_fetch`]); none before the fetch.
#[must_use]
pub(crate) fn base_fetch(item: &Item, base: &str, head: &str) -> Option<BaseFetch> {
    let done = fetched(base, head);
    let tried = format!("could not fetch origin/{base} @ {}: ", sha12(head));
    item.history.values().find_map(|line| {
        if *line == done {
            Some(BaseFetch::Fetched)
        } else {
            line.starts_with(&tried).then_some(BaseFetch::NotFetched)
        }
    })
}

/// The line of a reply posted on the thread at `place`: "replied on <place>".
#[must_use]
pub(crate) fn replied(place: &str) -> String {
    format!("replied on {place}")
}

/// The line of a reply the write guard held: "would reply on <place>".
#[must_use]
pub(crate) fn would_reply(place: &str) -> String {
    format!("would reply on {place}")
}

/// The line of a reply GitHub refused: "could not reply on <place>: <reason>". Not a block: the
/// round ends, and the thread still waits on the Worker.
#[must_use]
pub(crate) fn could_not_reply(place: &str, reason: &str) -> String {
    format!("could not reply on {place}: {reason}")
}

/// The line of a reply whose key the round did not give: "reply to an unknown thread <key>
/// dropped".
#[must_use]
pub(crate) fn unknown_key(key: &str) -> String {
    format!("reply to an unknown thread {key} dropped")
}

/// Whether `next` says the engine posts (or checks) a fix round's replies.
#[must_use]
pub(crate) fn answering(next: Option<&str>) -> bool {
    matches!(next, Some(ANSWERS | ANSWERS_CHECKING))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::pr_facts::PrRead;
    use crate::domain::pr_facts::examples::read_of_case;

    /// Ruling R47: the HUD reads these `next` lines as "Jarvis answers" (WORKING · FIXING, not
    /// BLOCKED), by the words `fixtures/hud-lines.json` shares.
    #[test]
    fn the_answer_lines_match_the_shared_words() {
        let lines: serde_json::Value =
            serde_json::from_str(include_str!("../../../fixtures/hud-lines.json")).unwrap();
        assert_eq!(lines["answersTheThreads"], serde_json::json!(ANSWERS));
        assert_eq!(
            lines["checksWhichRepliesLanded"],
            serde_json::json!(ANSWERS_CHECKING)
        );
    }

    fn facts() -> PrFacts {
        let PrRead::Open(mut facts) = read_of_case("a person's open thread") else {
            panic!()
        };
        facts.open_threads = vec![OpenThread {
            id: "PRRT_1".to_owned(),
            path: Some("src/app.rs".to_owned()),
            line: Some(12),
            comments: vec![("reviewer-a".to_owned(), "Handle the empty list.".to_owned())],
            opener_id: Some("U_reviewer_a".to_owned()),
            earlier: 0,
            by_bot: false,
            url: None,
        }];
        *facts
    }

    /// A second `FIXED:` (after a checks round) replaces the reply to the same thread, and an
    /// unknown key is one line.
    #[test]
    fn a_newer_reply_replaces_the_older_and_an_unknown_key_is_a_line() {
        let mut round = OpenRound::of(
            &Fix::Review { bots: false },
            &facts(),
            "fix: …",
            ConflictWay::Merge,
        );
        let t1 = ThreadKey::new("T1").unwrap();
        let t9 = ThreadKey::new("T9").unwrap();

        assert_eq!(
            round.take_replies(&[(t1.clone(), "First.".to_owned())]),
            Vec::<String>::new()
        );
        let dropped = round.take_replies(&[(t1, "Second.".to_owned()), (t9, "x".to_owned())]);

        assert_eq!(
            dropped,
            vec!["reply to an unknown thread T9 dropped".to_owned()]
        );
        assert_eq!(round.replies.len(), 1);
        assert_eq!(round.replies[0].body, "Second.");
        assert_eq!(round.replies[0].thread.place, "src/app.rs:12");
    }

    /// A landed reply leaves the list once; its person is asked again once, a refused one's not.
    #[test]
    fn a_landed_reply_leaves_once_and_asks_its_person_again() {
        let mut round = OpenRound::of(
            &Fix::Review { bots: false },
            &facts(),
            "fix: …",
            ConflictWay::Merge,
        );
        round.take_replies(&[(ThreadKey::new("T1").unwrap(), "Done.".to_owned())]);

        assert_eq!(
            round.landed("PRRT_1", true).as_deref(),
            Some("src/app.rs:12")
        );
        assert_eq!(round.landed("PRRT_1", true), None);
        assert_eq!(
            round.answered,
            vec![("reviewer-a".to_owned(), "U_reviewer_a".to_owned())]
        );
    }

    /// A thread the user opened on its own PR: its reply is posted, and no one is asked again
    /// (GitHub refuses a review request of the PR's author).
    #[test]
    fn the_users_own_thread_asks_no_one_again() {
        let mine = PrFacts {
            me: Some("reviewer-a".to_owned()),
            ..facts()
        };
        let mut round = OpenRound::of(
            &Fix::Review { bots: false },
            &mine,
            "fix: …",
            ConflictWay::Merge,
        );
        round.take_replies(&[(ThreadKey::new("T1").unwrap(), "Done.".to_owned())]);

        assert_eq!(
            round.landed("PRRT_1", true).as_deref(),
            Some("src/app.rs:12")
        );
        assert_eq!(round.answered, Vec::<(String, String)>::new());
    }

    /// Only a conflict round under `rebase` leases its head.
    #[test]
    fn only_a_rebase_conflict_round_is_leased() {
        let open = facts();
        let lease = |way| OpenRound::of(&Fix::Conflict, &open, "fix: …", way).lease;

        assert_eq!(lease(ConflictWay::Rebase), Some(open.head_oid.clone()));
        assert_eq!(lease(ConflictWay::Merge), None);
    }

    #[test]
    fn a_body_is_cut_by_characters() {
        let cut = cut(&"é".repeat(2_500), MAX_BODY);
        assert_eq!(cut.chars().count(), MAX_BODY + 1);
        assert!(cut.ends_with('…'));
    }

    /// Feature with step `step`'s If it fails set to `way`.
    fn feature_failing(step: BuiltInStep, way: IfFails) -> ResolvedFlow {
        let mut flow =
            crate::domain::flow::resolve_or_feature(&crate::domain::FlowId::feature(), &[]);
        for shown in &mut flow.steps {
            if shown.key == crate::domain::flow::StepKey::BuiltIn(step) {
                shown.settings.if_fails = way;
            }
        }
        flow
    }

    /// D11: each way of If it fails; Retry runs once, then Stop.
    #[test]
    fn if_fails_reads_the_steps_way_and_retries_once() {
        let step = BuiltInStep::Checks;
        let way = |set: IfFails, retried: &[BuiltInStep]| {
            if_fails(&feature_failing(step, set), step, retried)
        };
        assert_eq!(way(IfFails::Stop, &[]), FailWay::Stop);
        assert_eq!(way(IfFails::Retry, &[]), FailWay::RetryOnce);
        assert_eq!(way(IfFails::Retry, &[step]), FailWay::Stop);
        assert_eq!(way(IfFails::AskMe, &[]), FailWay::Ask { skip: true });
        assert_eq!(way(IfFails::Skip, &[]), FailWay::Skip);
    }

    /// D11: Skip is refused on a Required step, so a stored one stops there, and the failure
    /// card offers no Skip this step.
    #[test]
    fn a_required_step_is_never_skipped_when_it_fails() {
        let step = BuiltInStep::Publish;
        assert_eq!(
            if_fails(&feature_failing(step, IfFails::Skip), step, &[]),
            FailWay::Stop
        );
        assert_eq!(
            if_fails(&feature_failing(step, IfFails::AskMe), step, &[]),
            FailWay::Ask { skip: false }
        );
    }
}
