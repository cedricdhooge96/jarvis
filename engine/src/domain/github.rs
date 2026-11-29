//! GitHub, as the controller sees it: the rate-limit budgets, how often a probe may go, how
//! long to back off after a refusal, and whether its calls go through.
//!
//! Pure rules: the GitHub client (`crate::github`) reads the headers and the clock and asks
//! these what to do.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::ids::Timestamp;

/// Whether the controller's GitHub calls go through. A live fact: never stored. The HUD
/// shows `limited` and `unreachable` as a notice; neither stops a Run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "state", rename_all = "lowercase")]
#[ts(export)]
pub enum GithubState {
    /// Calls go through.
    #[default]
    Ok,
    /// A rate limit holds the calls back until it resets.
    Limited {
        /// The limited resource, as GitHub names it (`graphql`, `core`, …).
        resource: String,
        /// When the limit resets.
        until: Timestamp,
    },
    /// GitHub did not answer, or answered with a server error.
    Unreachable {
        /// When the calls started failing.
        since: Timestamp,
        /// Why, for the notice.
        reason: String,
    },
}

impl std::fmt::Display for GithubState {
    /// The state in words, for a log line or a history line: `ok`, `rate-limited on graphql
    /// until <until>`, `unreachable since <since>: <reason>`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ok => f.write_str("ok"),
            Self::Limited { resource, until } => {
                write!(f, "rate-limited on {resource} until {}", until.as_str())
            }
            Self::Unreachable { since, reason } => {
                write!(f, "unreachable since {}: {reason}", since.as_str())
            }
        }
    }
}

/// A rate-limit budget of GitHub's: each has its own limit, count and reset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Resource {
    /// The REST API.
    Core,
    /// The GraphQL API.
    Graphql,
}

impl Resource {
    /// The name GitHub gives it in `x-ratelimit-resource`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Core => "core",
            Self::Graphql => "graphql",
        }
    }

    /// The resource `x-ratelimit-resource` names; `None` for one the client does not call
    /// (`search`, `code_search`, …), whose budget says nothing of `core`'s.
    #[must_use]
    pub(crate) fn named(name: &str) -> Option<Self> {
        [Self::Core, Self::Graphql]
            .into_iter()
            .find(|resource| resource.as_str() == name)
    }
}

impl std::fmt::Display for Resource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What a comment or a link did on GitHub, as [`HoldOutcome`](super::HoldOutcome) for a
/// move: what a Run's write result carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteOutcome {
    /// GitHub applied it.
    Sent,
    /// The write guard logged it and sent nothing.
    Guarded,
}

/// What opening an issue did on GitHub: what a Run's write result carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opened {
    /// GitHub opened the issue: its node id and number.
    Sent {
        /// Its node id, for the link.
        id: String,
        /// Its number, for the history line.
        number: u32,
    },
    /// The write guard logged it and sent nothing.
    Guarded,
}

/// One comment on an issue: the domain's view of what GitHub's comment read gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueComment {
    /// The author's login; none for a deleted account.
    pub author: Option<String>,
    /// The comment's text.
    pub body: String,
}

/// One issue a listing read found (P4 Task 7, Ruling R24: the issues the engine's login made
/// since an answer): its number and body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundIssue {
    /// Its number.
    pub number: u32,
    /// Its body; empty when it has none.
    pub body: String,
}

/// Whether one of `comments` is by `me` (compared in any case, as GitHub compares logins)
/// with `marker` as its last non-empty line: the engine's own marked comment.
#[must_use]
pub(crate) fn marked(comments: &[IssueComment], me: &str, marker: &str) -> bool {
    comments.iter().any(|comment| {
        comment
            .author
            .as_deref()
            .is_some_and(|author| author.eq_ignore_ascii_case(me))
            && comment
                .body
                .lines()
                .map(str::trim)
                .rfind(|line| !line.is_empty())
                == Some(marker)
    })
}

/// The history line of a comment the write guard held.
#[must_use]
pub(crate) fn would_comment(n: u32) -> String {
    format!("would comment on #{n}")
}

/// The history line of a comment GitHub took.
#[must_use]
pub(crate) fn commented(n: u32) -> String {
    format!("commented on #{n}")
}

/// The `next` and history line of a comment GitHub refused.
#[must_use]
pub(crate) fn could_not_comment(n: u32, reason: &str) -> String {
    format!("could not comment on #{n}: {reason}")
}

/// Why a call is made, which decides how much of the budget it may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallKind {
    /// A poll for changes: never into the reserve.
    Probe,
    /// A read the user started (a Run's start, a request): down to the floor.
    UserRead,
    /// A write (the On Hold move): down to the floor.
    Mutation,
}

/// The share of a budget kept back for the Workers and the user's own `gh` use on the same
/// token: probes never spend it.
pub(crate) const RESERVE_SHARE: f64 = 0.20;
/// The share below which nothing is sent until the reset.
pub(crate) const FLOOR_SHARE: f64 = 0.02;
/// The shortest poll interval: never more than one probe a minute.
pub(crate) const MIN_POLL: Duration = Duration::from_secs(60);

/// One resource's budget, from the last answer's headers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Budget {
    /// The calls (or GraphQL points) per window.
    pub limit: u32,
    /// What is left of it.
    pub remaining: u32,
    /// When the window resets.
    pub reset: Timestamp,
}

impl Budget {
    /// The reserve: [`RESERVE_SHARE`] of the limit, rounded up (1,000 of 5,000).
    #[must_use]
    fn reserve(&self) -> u32 {
        share_of(self.limit, RESERVE_SHARE)
    }

    /// The floor: [`FLOOR_SHARE`] of the limit, rounded up (100 of 5,000).
    #[must_use]
    fn floor(&self) -> u32 {
        share_of(self.limit, FLOOR_SHARE)
    }

    /// Whether the window has reset since: then this budget says nothing any more.
    #[must_use]
    pub(crate) fn expired(&self, now: &Timestamp) -> bool {
        *now >= self.reset
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a share in 0..=1 of a u32, rounded up, is a u32"
)]
fn share_of(limit: u32, share: f64) -> u32 {
    (f64::from(limit) * share).ceil() as u32
}

/// How long until the next probe: the budget above the reserve, spread to the reset, so the
/// probes alone never reach the reserve before it, never past the reset (the budget is whole
/// again then), and never less than `floor` ([`MIN_POLL`] but in a test):
/// `max(floor, min((reset − now) × probe_cost ÷ (remaining − reserve), reset − now))`. At or
/// below the reserve the probe waits for the reset (and still at least `floor`).
#[must_use]
pub(crate) fn poll_interval(
    budget: &Budget,
    probe_cost: u32,
    now: &Timestamp,
    floor: Duration,
) -> Duration {
    let to_reset = Wait::Until(budget.reset.clone()).duration(now);
    let reserve = budget.reserve();
    if budget.remaining <= reserve {
        return to_reset.max(floor);
    }
    let above = u128::from(budget.remaining - reserve);
    let spread = to_reset.as_millis() * u128::from(probe_cost.max(1)) / above;
    Duration::from_millis(u64::try_from(spread).unwrap_or(u64::MAX))
        .min(to_reset)
        .max(floor)
}

/// How many of the `due` PR facts reads one poll sends (Plan 3A): all while the budget
/// above its reserve holds them (`remaining − reserve ≥ cost_each × due`), else as many as
/// fit above it, the rest kept for the next poll (turns). They are a probe's reads: none
/// spends the reserve. With no budget known (none reported, or one past its reset), all.
/// `cost_each` is the facts read's measured cost (claim D: 2 before one is measured).
#[must_use]
pub(crate) fn pr_reads_now(budget: Option<Budget>, cost_each: u32, due: usize) -> usize {
    let Some(budget) = budget else { return due };
    let above = budget.remaining.saturating_sub(budget.reserve());
    let fit = usize::try_from(above / cost_each.max(1)).unwrap_or(usize::MAX);
    fit.min(due)
}

/// Whether a call of `kind`, expected to cost `cost`, may go out on `budget`: a probe only
/// when it leaves the reserve whole (`remaining − cost ≥ reserve`), a user's read and a
/// mutation down to the floor (inclusive). Below the floor nothing is sent.
#[must_use]
pub(crate) fn may_send(budget: &Budget, kind: CallKind, cost: u32) -> bool {
    match kind {
        CallKind::Probe => budget.remaining >= budget.reserve().saturating_add(cost.max(1)),
        CallKind::UserRead | CallKind::Mutation => budget.remaining >= budget.floor(),
    }
}

/// The rate-limit headers of one answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RateHeaders {
    /// `x-ratelimit-limit`.
    pub limit: u32,
    /// `x-ratelimit-remaining`.
    pub remaining: u32,
    /// `x-ratelimit-reset`, Unix seconds.
    pub reset: Timestamp,
    /// `x-ratelimit-used`, when sent.
    pub used: Option<u32>,
    /// `x-ratelimit-resource`, when sent.
    pub resource: Option<String>,
}

impl RateHeaders {
    /// The headers of an answer, names in any case; `None` unless the limit, the remaining
    /// count and the reset are all there and numbers.
    #[must_use]
    pub(crate) fn parse(headers: &[(&str, &str)]) -> Option<Self> {
        let number = |name| header(headers, name)?.parse::<u32>().ok();
        let reset = header(headers, "x-ratelimit-reset")?.parse::<i64>().ok()?;
        Some(Self {
            limit: number("x-ratelimit-limit")?,
            remaining: number("x-ratelimit-remaining")?,
            reset: Timestamp::from_epoch_millis(reset.saturating_mul(1000)),
            used: number("x-ratelimit-used"),
            resource: header(headers, "x-ratelimit-resource").map(str::to_owned),
        })
    }

    /// The budget they describe.
    #[must_use]
    pub(crate) fn budget(&self) -> Budget {
        Budget {
            limit: self.limit,
            remaining: self.remaining,
            reset: self.reset.clone(),
        }
    }
}

/// `retry-after` in seconds, when an answer sends it (GitHub sends seconds, never a date).
#[must_use]
pub(crate) fn retry_after(headers: &[(&str, &str)]) -> Option<Duration> {
    header(headers, "retry-after")?
        .parse()
        .ok()
        .map(Duration::from_secs)
}

fn header<'a>(headers: &[(&str, &'a str)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.trim())
}

/// What an answer means for the client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Classified {
    /// A `2xx` that is not a rate limit.
    Answered,
    /// A `304`: nothing changed, and it cost nothing.
    NotModified,
    /// A secondary limit: a `429`, or a `403` with `retry-after` or a body naming it.
    SecondaryLimit {
        /// `retry-after`, when sent.
        retry_after: Option<Duration>,
        /// `x-ratelimit-reset`, when sent.
        reset: Option<Timestamp>,
    },
    /// The primary limit: `remaining` is 0.
    PrimaryLimit {
        /// `x-ratelimit-reset`, when sent.
        reset: Option<Timestamp>,
    },
    /// A `401`: GitHub refused the token.
    Unauthorized,
    /// Another `4xx`: GitHub answered and refused this one call (a missing repository, a
    /// token without the scope). Not a back-off.
    Refused {
        /// The status.
        status: u16,
    },
    /// No usable answer: a `5xx`, a body that does not read, no connection.
    Unreachable {
        /// Why, for the notice.
        reason: String,
    },
}

/// The reason of [`Classified::Unauthorized`], for the notice.
pub const TOKEN_REFUSED: &str = "GitHub refused the token";

impl Classified {
    /// An HTTP answer: its status, its rate-limit headers and `retry-after`, and its body
    /// (only read for the words "secondary rate limit"). A limit whose reset is at or before
    /// `now` counts as having none, so it waits the doubling.
    #[must_use]
    pub(crate) fn of(
        status: u16,
        rate: Option<&RateHeaders>,
        retry_after: Option<Duration>,
        body: &str,
        now: &Timestamp,
    ) -> Self {
        let reset = reset_after(rate, now);
        match status {
            200..=299 => Self::Answered,
            304 => Self::NotModified,
            401 => Self::Unauthorized,
            403 | 429 => {
                let names_secondary = body.to_ascii_lowercase().contains("secondary rate limit");
                if status == 429 || retry_after.is_some() || names_secondary {
                    Self::SecondaryLimit { retry_after, reset }
                } else if rate.is_some_and(|rate| rate.remaining == 0) {
                    Self::PrimaryLimit { reset }
                } else {
                    Self::Refused { status }
                }
            }
            400..=499 => Self::Refused { status },
            _ => Self::Unreachable {
                reason: format!("GitHub answered {status}"),
            },
        }
    }

    /// Whether the wait after it comes from GitHub's headers (`retry-after` or a reset), not
    /// from the doubling: such a wait is GitHub's schedule, not a failure in a row.
    #[must_use]
    pub(crate) fn waits_on_headers(&self) -> bool {
        matches!(
            self,
            Self::SecondaryLimit {
                retry_after: Some(_),
                ..
            } | Self::SecondaryLimit { reset: Some(_), .. }
                | Self::PrimaryLimit { reset: Some(_) }
        )
    }

    /// A GraphQL `200` whose `errors` say `RATE_LIMITED`: the primary limit when `remaining`
    /// is 0, a secondary one otherwise; a reset at or before `now` counts as none.
    #[must_use]
    pub(crate) fn graphql_rate_limited(
        rate: Option<&RateHeaders>,
        retry_after: Option<Duration>,
        now: &Timestamp,
    ) -> Self {
        let reset = reset_after(rate, now);
        if retry_after.is_none() && rate.is_some_and(|rate| rate.remaining == 0) {
            Self::PrimaryLimit { reset }
        } else {
            Self::SecondaryLimit { retry_after, reset }
        }
    }
}

/// The headers' reset, unless it is at or before `now`.
fn reset_after(rate: Option<&RateHeaders>, now: &Timestamp) -> Option<Timestamp> {
    rate.map(|rate| rate.reset.clone())
        .filter(|reset| reset > now)
}

/// How long to wait before the next call of a resource.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Wait {
    /// No wait.
    Now,
    /// This long.
    For(Duration),
    /// Until this instant (a reset).
    Until(Timestamp),
}

impl Wait {
    /// The instant the wait ends, from `now`.
    #[must_use]
    pub(crate) fn ends(&self, now: &Timestamp) -> Timestamp {
        match self {
            Self::Now => now.clone(),
            Self::For(duration) => later(now, *duration),
            Self::Until(until) => until.clone(),
        }
    }

    /// How long it lasts from `now`; a reset already past is no wait.
    #[must_use]
    pub(crate) fn duration(&self, now: &Timestamp) -> Duration {
        match self {
            Self::Now => Duration::ZERO,
            Self::For(duration) => *duration,
            Self::Until(until) => until_millis(now, until),
        }
    }
}

fn later(now: &Timestamp, duration: Duration) -> Timestamp {
    let millis = i64::try_from(duration.as_millis()).unwrap_or(i64::MAX);
    Timestamp::from_epoch_millis(now.epoch_millis().saturating_add(millis))
}

fn until_millis(now: &Timestamp, until: &Timestamp) -> Duration {
    let millis = until.epoch_millis().saturating_sub(now.epoch_millis());
    Duration::from_millis(u64::try_from(millis).unwrap_or(0))
}

/// The back-off after a refusal (binding 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackOff {
    /// The first wait without `retry-after` or a reset: 60 s on GitHub.
    pub base: Duration,
}

/// The wait doubles at most this many times: 60 s × 2⁴ = 16 min. My call; §2 sets no cap, and
/// an uncapped doubling would leave a network outage overnight unnoticed for days.
pub(crate) const MAX_DOUBLINGS: u32 = 4;
/// How far the jitter moves a doubled wait: ±20 %.
pub(crate) const JITTER_SHARE: f64 = 0.20;

impl BackOff {
    /// GitHub's: 60 s.
    pub const GITHUB: Self = Self {
        base: Duration::from_secs(60),
    };

    /// The wait after `response`, the `attempt`-th refusal in a row (0 for the first), with
    /// `jitter` in `-1.0..=1.0`. A secondary limit waits `retry-after`, else the reset, else
    /// `base × 2^attempt ± 20 %`; the primary limit waits for the reset. A token refused or
    /// GitHub unreachable waits the doubling. An answer waits nothing.
    #[must_use]
    pub(crate) fn after(&self, response: &Classified, attempt: u32, jitter: f64) -> Wait {
        match response {
            Classified::Answered | Classified::NotModified | Classified::Refused { .. } => {
                Wait::Now
            }
            Classified::SecondaryLimit {
                retry_after: Some(wait),
                ..
            } => Wait::For(*wait),
            Classified::SecondaryLimit {
                reset: Some(reset), ..
            }
            | Classified::PrimaryLimit { reset: Some(reset) } => Wait::Until(reset.clone()),
            Classified::SecondaryLimit { .. }
            | Classified::PrimaryLimit { reset: None }
            | Classified::Unauthorized
            | Classified::Unreachable { .. } => Wait::For(self.doubling(attempt, jitter)),
        }
    }

    /// `base × 2^attempt` (at most [`MAX_DOUBLINGS`] times), moved by `jitter` × 20 %.
    fn doubling(&self, attempt: u32, jitter: f64) -> Duration {
        let doubled = self.base.saturating_mul(1 << attempt.min(MAX_DOUBLINGS));
        doubled.mul_f64(1.0 + JITTER_SHARE * jitter.clamp(-1.0, 1.0))
    }
}

/// What one call showed of GitHub, for [`GithubHealth::observe`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Seen {
    /// GitHub answered (a refusal of one call included).
    Answered,
    /// A rate limit holds this resource until then.
    Limited {
        /// When it lifts.
        until: Timestamp,
    },
    /// No usable answer, for this reason.
    Unreachable {
        /// Why, for the notice.
        reason: String,
    },
}

/// What the client knows of GitHub across its resources: each limited resource until when,
/// and whether the last call reached it. [`GithubHealth::state`] is the one [`GithubState`]
/// the snapshot carries.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct GithubHealth {
    limited: BTreeMap<Resource, Timestamp>,
    unreachable: Option<(Timestamp, String)>,
    state: GithubState,
}

impl GithubHealth {
    /// The state now.
    #[must_use]
    pub(crate) fn state(&self) -> &GithubState {
        &self.state
    }

    /// Folds in what a call of `resource` showed; the new state when it changed, `None` when
    /// it is the same (so the same state twice is one notice). Unreachable keeps the `since`
    /// of its first failure; any answer ends it. An answer on a resource lifts its limit; a
    /// limit that has passed lifts by itself. With two resources limited, the state shows
    /// the one that lifts last.
    pub(crate) fn observe(
        &mut self,
        resource: Resource,
        seen: Seen,
        now: &Timestamp,
    ) -> Option<GithubState> {
        match seen {
            Seen::Answered => {
                self.limited.remove(&resource);
                self.unreachable = None;
            }
            Seen::Limited { until } => {
                self.limited.insert(resource, until);
                self.unreachable = None;
            }
            Seen::Unreachable { reason } => {
                let since = self
                    .unreachable
                    .take()
                    .map_or_else(|| now.clone(), |(since, _)| since);
                self.unreachable = Some((since, reason));
            }
        }
        self.settle(now)
    }

    /// Lifts each limit whose `until` has passed, with no call: the client's timer at a
    /// limit's `until`. The new state when it changed; a later limit, and unreachable, stay.
    pub(crate) fn lift_passed(&mut self, now: &Timestamp) -> Option<GithubState> {
        self.settle(now)
    }

    /// Drops the passed limits and derives the state; the new one when it changed.
    fn settle(&mut self, now: &Timestamp) -> Option<GithubState> {
        self.limited.retain(|_, until| *until > *now);
        let state = match (&self.unreachable, self.lifts_last()) {
            (Some((since, reason)), _) => GithubState::Unreachable {
                since: since.clone(),
                reason: reason.clone(),
            },
            (None, Some((resource, until))) => GithubState::Limited {
                resource: resource.as_str().to_owned(),
                until: until.clone(),
            },
            (None, None) => GithubState::Ok,
        };
        if state == self.state {
            return None;
        }
        self.state = state.clone();
        Some(state)
    }

    fn lifts_last(&self) -> Option<(Resource, &Timestamp)> {
        self.limited
            .iter()
            .max_by_key(|(_, until)| *until)
            .map(|(resource, until)| (*resource, until))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use serde_json::json;

    use super::{
        BackOff, Budget, CallKind, Classified, GithubHealth, GithubState, MIN_POLL, RateHeaders,
        Resource, Seen, TOKEN_REFUSED, Wait, may_send, poll_interval, pr_reads_now, retry_after,
    };
    use crate::domain::Timestamp;
    use crate::domain::examples::at;

    /// Plan 3A Task 5: the PR reads of one poll. With no budget known, or room above the
    /// reserve for every read due, all; else as many as fit above it (a probe's reads never
    /// spend the reserve); one when one fits, none at the reserve.
    #[test]
    fn pr_reads_now_reads_all_within_the_budget_and_one_at_the_reserve() {
        // The reserve of 5,000 is 1,000.
        assert_eq!(pr_reads_now(None, 2, 7), 7, "no budget read yet");
        assert_eq!(pr_reads_now(Some(budget(4999)), 2, 7), 7);
        assert_eq!(pr_reads_now(Some(budget(1014)), 2, 7), 7, "exactly room");
        assert_eq!(pr_reads_now(Some(budget(1013)), 2, 7), 6);
        assert_eq!(pr_reads_now(Some(budget(1005)), 2, 7), 2, "in turns");
        assert_eq!(pr_reads_now(Some(budget(1002)), 2, 7), 1, "one fits");
        assert_eq!(pr_reads_now(Some(budget(1001)), 2, 7), 0, "none fits");
        assert_eq!(pr_reads_now(Some(budget(1000)), 2, 7), 0, "at the reserve");
        assert_eq!(pr_reads_now(Some(budget(10)), 2, 7), 0, "below it");
        assert_eq!(
            pr_reads_now(Some(budget(4999)), 0, 3),
            3,
            "a cost of 0 counts 1"
        );
        assert_eq!(pr_reads_now(Some(budget(4999)), 2, 0), 0, "nothing due");
    }

    const NOW: &str = "2026-11-01T12:00:00.000Z";
    const RESET: &str = "2026-11-01T12:30:00.000Z";

    fn budget(remaining: u32) -> Budget {
        Budget {
            limit: 5000,
            remaining,
            reset: at(RESET),
        }
    }

    fn headers(remaining: u32) -> RateHeaders {
        RateHeaders {
            limit: 5000,
            remaining,
            // 2026-11-01T12:30:00Z
            reset: Timestamp::from_epoch_millis(1_793_536_200_000),
            used: Some(5000 - remaining),
            resource: Some("core".to_owned()),
        }
    }

    #[test]
    fn github_states_are_tagged_by_state_on_the_wire() {
        assert_eq!(
            serde_json::to_value(GithubState::default()).unwrap(),
            json!({"state": "ok"})
        );
        let limited = GithubState::Limited {
            resource: "graphql".to_owned(),
            until: Timestamp::new("2026-11-01T10:00:00.000Z").unwrap(),
        };
        assert_eq!(
            serde_json::to_value(&limited).unwrap(),
            json!({"state": "limited", "resource": "graphql", "until": "2026-11-01T10:00:00.000Z"})
        );
    }

    #[test]
    fn the_reserve_is_a_fifth_and_the_floor_a_fiftieth_of_the_limit() {
        assert_eq!((budget(0).reserve(), budget(0).floor()), (1000, 100));
    }

    #[test]
    fn poll_interval_spreads_the_budget_above_the_reserve_to_the_reset() {
        let now = at(NOW);
        // 1800 s × 5 ÷ 2000 = 4.5 s, under the minute.
        assert_eq!(
            poll_interval(&budget(3000), 5, &now, MIN_POLL),
            Duration::from_secs(60)
        );
        // 1800 s × 5 ÷ 100 = 90 s.
        assert_eq!(
            poll_interval(&budget(1100), 5, &now, MIN_POLL),
            Duration::from_secs(90)
        );
    }

    #[test]
    fn at_or_below_the_reserve_probes_wait_for_the_reset() {
        let now = at(NOW);
        let to_reset = Duration::from_mins(30);
        assert_eq!(poll_interval(&budget(1000), 5, &now, MIN_POLL), to_reset);
        assert_eq!(poll_interval(&budget(10), 5, &now, MIN_POLL), to_reset);
        assert!(!may_send(&budget(1000), CallKind::Probe, 1));
        assert!(may_send(&budget(1001), CallKind::Probe, 1));
        assert!(may_send(&budget(1000), CallKind::UserRead, 1));
        assert!(may_send(&budget(1000), CallKind::Mutation, 1));
    }

    #[test]
    fn a_reset_that_passed_still_waits_the_minute() {
        let budget = Budget {
            reset: at("2026-11-01T11:59:00.000Z"),
            ..budget(10)
        };
        assert_eq!(
            poll_interval(&budget, 5, &at(NOW), MIN_POLL),
            Duration::from_secs(60)
        );
        assert!(budget.expired(&at(NOW)));
        assert!(!self::budget(10).expired(&at(NOW)));
    }

    #[test]
    fn the_interval_never_waits_past_the_reset() {
        // 1800 s × 5 ÷ 1 = 9,000 s, but the budget is whole again in 30 min.
        assert_eq!(
            poll_interval(&budget(1001), 5, &at(NOW), MIN_POLL),
            Duration::from_mins(30)
        );
    }

    #[test]
    fn a_probe_that_would_dip_into_the_reserve_is_not_sent() {
        assert!(!may_send(&budget(1004), CallKind::Probe, 5));
        assert!(may_send(&budget(1005), CallKind::Probe, 5));
    }

    #[test]
    fn a_limit_whose_reset_has_passed_waits_the_doubling() {
        let passed = RateHeaders {
            reset: at("2026-11-01T11:59:00.000Z"),
            ..headers(0)
        };
        let now = at(NOW);
        let primary = Classified::of(403, Some(&passed), None, "API rate limit exceeded", &now);
        let secondary = Classified::of(429, Some(&passed), None, "", &now);
        let graphql = Classified::graphql_rate_limited(Some(&passed), None, &now);
        assert_eq!(primary, Classified::PrimaryLimit { reset: None });
        assert_eq!(
            secondary,
            Classified::SecondaryLimit {
                retry_after: None,
                reset: None
            }
        );
        assert_eq!(graphql, Classified::PrimaryLimit { reset: None });
        for limited in [primary, secondary, graphql] {
            assert_eq!(
                BackOff::GITHUB.after(&limited, 1, 0.0),
                Wait::For(Duration::from_mins(2))
            );
        }
    }

    #[test]
    fn below_the_floor_nothing_is_sent() {
        for kind in [CallKind::Probe, CallKind::UserRead, CallKind::Mutation] {
            assert!(!may_send(&budget(99), kind, 1), "{kind:?}");
        }
        assert!(may_send(&budget(100), CallKind::UserRead, 1));
        assert!(may_send(&budget(100), CallKind::Mutation, 1));
    }

    #[test]
    fn rate_headers_parse_in_any_case_and_need_limit_remaining_and_reset() {
        let parsed = RateHeaders::parse(&[
            ("X-RateLimit-Limit", "5000"),
            ("x-ratelimit-remaining", "4999"),
            ("x-ratelimit-reset", "1793536200"),
            ("x-ratelimit-used", "1"),
            ("x-ratelimit-resource", "core"),
        ])
        .unwrap();
        assert_eq!(parsed, headers(4999));
        assert_eq!(parsed.reset.as_str(), "2026-11-01T12:30:00.000Z");
        assert_eq!(
            RateHeaders::parse(&[("x-ratelimit-limit", "5000"), ("x-ratelimit-reset", "1")]),
            None
        );
        assert_eq!(
            RateHeaders::parse(&[
                ("x-ratelimit-limit", "5000"),
                ("x-ratelimit-remaining", "many"),
                ("x-ratelimit-reset", "1"),
            ]),
            None
        );
    }

    #[test]
    fn retry_after_reads_seconds() {
        assert_eq!(
            retry_after(&[("Retry-After", "7")]),
            Some(Duration::from_secs(7))
        );
        assert_eq!(retry_after(&[("retry-after", "soon")]), None);
        assert_eq!(retry_after(&[]), None);
    }

    #[test]
    fn answers_are_classified_by_status_headers_and_body() {
        let reset = Some(headers(0).reset);
        assert_eq!(
            Classified::of(200, Some(&headers(10)), None, "", &at(NOW)),
            Classified::Answered
        );
        assert_eq!(
            Classified::of(304, None, None, "", &at(NOW)),
            Classified::NotModified
        );
        assert_eq!(
            Classified::of(401, None, None, "", &at(NOW)),
            Classified::Unauthorized
        );
        assert_eq!(
            Classified::of(
                403,
                Some(&headers(0)),
                None,
                "API rate limit exceeded",
                &at(NOW)
            ),
            Classified::PrimaryLimit {
                reset: reset.clone()
            }
        );
        assert_eq!(
            Classified::of(
                403,
                Some(&headers(4000)),
                None,
                "You have exceeded a secondary rate limit.",
                &at(NOW)
            ),
            Classified::SecondaryLimit {
                retry_after: None,
                reset: Some(headers(4000).reset),
            }
        );
        assert_eq!(
            Classified::of(429, None, Some(Duration::from_secs(3)), "", &at(NOW)),
            Classified::SecondaryLimit {
                retry_after: Some(Duration::from_secs(3)),
                reset: None,
            }
        );
        assert_eq!(
            Classified::of(
                403,
                Some(&headers(4000)),
                None,
                "Resource not accessible",
                &at(NOW)
            ),
            Classified::Refused { status: 403 }
        );
        assert_eq!(
            Classified::of(404, None, None, "", &at(NOW)),
            Classified::Refused { status: 404 }
        );
        assert_eq!(
            Classified::of(502, None, None, "<html>Bad gateway</html>", &at(NOW)),
            Classified::Unreachable {
                reason: "GitHub answered 502".to_owned()
            }
        );
    }

    #[test]
    fn a_graphql_rate_limited_error_is_primary_at_zero_and_secondary_above() {
        assert_eq!(
            Classified::graphql_rate_limited(Some(&headers(0)), None, &at(NOW)),
            Classified::PrimaryLimit {
                reset: Some(headers(0).reset)
            }
        );
        assert_eq!(
            Classified::graphql_rate_limited(Some(&headers(10)), None, &at(NOW)),
            Classified::SecondaryLimit {
                retry_after: None,
                reset: Some(headers(10).reset),
            }
        );
    }

    #[test]
    fn secondary_limit_waits_retry_after() {
        let response = Classified::SecondaryLimit {
            retry_after: Some(Duration::from_secs(7)),
            reset: Some(at(RESET)),
        };
        assert_eq!(
            BackOff::GITHUB.after(&response, 3, 1.0),
            Wait::For(Duration::from_secs(7))
        );
    }

    #[test]
    fn secondary_without_retry_after_waits_for_the_reset() {
        let response = Classified::SecondaryLimit {
            retry_after: None,
            reset: Some(at(RESET)),
        };
        assert_eq!(
            BackOff::GITHUB.after(&response, 0, 0.0),
            Wait::Until(at(RESET))
        );
    }

    #[test]
    fn primary_limit_waits_for_the_reset() {
        let response = Classified::PrimaryLimit {
            reset: Some(at(RESET)),
        };
        assert_eq!(
            BackOff::GITHUB.after(&response, 5, -1.0),
            Wait::Until(at(RESET))
        );
    }

    #[test]
    fn without_either_it_waits_60s_doubling_with_jitter_bounds() {
        let response = Classified::SecondaryLimit {
            retry_after: None,
            reset: None,
        };
        let wait = |attempt, jitter| match BackOff::GITHUB.after(&response, attempt, jitter) {
            Wait::For(duration) => duration,
            other => panic!("{other:?}"),
        };
        assert_eq!(wait(0, 0.0), Duration::from_secs(60));
        assert_eq!(wait(2, 0.0), Duration::from_secs(240));
        assert_eq!(wait(2, -1.0), Duration::from_secs(192));
        assert_eq!(wait(2, 1.0), Duration::from_secs(288));
        for jitter in [-1.0, -0.5, 0.0, 0.3, 1.0, 7.0, -7.0] {
            let waited = wait(2, jitter);
            assert!(
                (Duration::from_secs(192)..=Duration::from_secs(288)).contains(&waited),
                "{jitter}: {waited:?}"
            );
        }
        assert_eq!(wait(30, 0.0), Duration::from_mins(16), "capped at 2^4");
    }

    #[test]
    fn a_refused_token_and_an_unreachable_github_wait_the_doubling() {
        let unreachable = Classified::Unreachable {
            reason: "GitHub answered 502".to_owned(),
        };
        assert_eq!(
            BackOff::GITHUB.after(&Classified::Unauthorized, 1, 0.0),
            Wait::For(Duration::from_secs(120))
        );
        assert_eq!(
            BackOff::GITHUB.after(&unreachable, 0, 0.0),
            Wait::For(Duration::from_secs(60))
        );
        for answered in [
            Classified::Answered,
            Classified::NotModified,
            Classified::Refused { status: 404 },
        ] {
            assert_eq!(BackOff::GITHUB.after(&answered, 3, 0.0), Wait::Now);
        }
    }

    #[test]
    fn a_wait_ends_from_now() {
        let now = at(NOW);
        assert_eq!(Wait::For(Duration::from_mins(30)).ends(&now), at(RESET));
        assert_eq!(
            Wait::Until(at(RESET)).duration(&now),
            Duration::from_mins(30)
        );
        assert_eq!(
            Wait::Until(at("2026-11-01T11:00:00Z")).duration(&now),
            Duration::ZERO
        );
    }

    #[test]
    fn the_same_state_twice_is_one_change() {
        let mut health = GithubHealth::default();
        let now = at(NOW);
        let limited = GithubState::Limited {
            resource: "graphql".to_owned(),
            until: at(RESET),
        };
        let seen = || Seen::Limited { until: at(RESET) };
        assert_eq!(
            health.observe(Resource::Graphql, seen(), &now),
            Some(limited.clone())
        );
        assert_eq!(health.observe(Resource::Graphql, seen(), &now), None);
        assert_eq!(health.state(), &limited);
        assert_eq!(
            health.observe(Resource::Graphql, Seen::Answered, &now),
            Some(GithubState::Ok)
        );
        assert_eq!(
            health.observe(Resource::Graphql, Seen::Answered, &now),
            None
        );
    }

    #[test]
    fn unreachable_keeps_its_since_and_any_answer_ends_it() {
        let mut health = GithubHealth::default();
        let first = at(NOW);
        let later = at("2026-11-01T12:05:00.000Z");
        let down = |reason: &str| Seen::Unreachable {
            reason: reason.to_owned(),
        };
        assert_eq!(
            health.observe(Resource::Core, down(TOKEN_REFUSED), &first),
            Some(GithubState::Unreachable {
                since: first.clone(),
                reason: TOKEN_REFUSED.to_owned(),
            })
        );
        assert_eq!(
            health.observe(Resource::Graphql, down(TOKEN_REFUSED), &later),
            None
        );
        assert_eq!(
            health.observe(Resource::Core, down("GitHub answered 502"), &later),
            Some(GithubState::Unreachable {
                since: first,
                reason: "GitHub answered 502".to_owned(),
            })
        );
        assert_eq!(
            health.observe(Resource::Graphql, Seen::Answered, &later),
            Some(GithubState::Ok)
        );
    }

    #[test]
    fn a_limit_on_one_resource_holds_while_the_other_answers_and_lifts_after_its_reset() {
        let mut health = GithubHealth::default();
        let now = at(NOW);
        health.observe(Resource::Graphql, Seen::Limited { until: at(RESET) }, &now);
        assert_eq!(health.observe(Resource::Core, Seen::Answered, &now), None);
        assert_eq!(
            health.observe(
                Resource::Core,
                Seen::Answered,
                &at("2026-11-01T12:30:00.000Z")
            ),
            Some(GithubState::Ok)
        );
    }

    #[test]
    fn with_two_resources_limited_the_state_shows_the_one_that_lifts_last() {
        let mut health = GithubHealth::default();
        let now = at(NOW);
        let early = at("2026-11-01T12:10:00.000Z");
        health.observe(Resource::Graphql, Seen::Limited { until: at(RESET) }, &now);
        assert_eq!(
            health.observe(Resource::Core, Seen::Limited { until: early }, &now),
            None
        );
        assert_eq!(
            health.state(),
            &GithubState::Limited {
                resource: "graphql".to_owned(),
                until: at(RESET),
            }
        );
    }

    #[test]
    fn a_passed_limit_lifts_without_a_call() {
        let mut health = GithubHealth::default();
        health.observe(Resource::Core, Seen::Limited { until: at(RESET) }, &at(NOW));

        assert_eq!(health.lift_passed(&at("2026-11-01T12:29:59.999Z")), None);
        assert_eq!(health.lift_passed(&at(RESET)), Some(GithubState::Ok));
        assert_eq!(health.lift_passed(&at(RESET)), None, "one change, once");
    }

    #[test]
    fn lifting_keeps_a_later_limit_and_never_ends_unreachable() {
        let mut health = GithubHealth::default();
        let now = at(NOW);
        let early = at("2026-11-01T12:10:00.000Z");
        health.observe(
            Resource::Core,
            Seen::Limited {
                until: early.clone(),
            },
            &now,
        );
        health.observe(Resource::Graphql, Seen::Limited { until: at(RESET) }, &now);

        assert_eq!(health.lift_passed(&early), None);
        assert_eq!(
            health.state(),
            &GithubState::Limited {
                resource: "graphql".to_owned(),
                until: at(RESET),
            }
        );
        let down = Seen::Unreachable {
            reason: "GitHub answered 502".to_owned(),
        };
        let unreachable = health.observe(Resource::Core, down, &now);
        assert_eq!(health.lift_passed(&at(RESET)), None);
        assert_eq!(Some(health.state().clone()), unreachable);
    }

    #[test]
    fn only_a_wait_the_headers_set_is_a_header_wait() {
        let reset = Some(at(RESET));
        let header_waits = [
            Classified::SecondaryLimit {
                retry_after: Some(Duration::from_secs(3)),
                reset: None,
            },
            Classified::SecondaryLimit {
                retry_after: None,
                reset: reset.clone(),
            },
            Classified::PrimaryLimit { reset },
        ];
        let failures = [
            Classified::SecondaryLimit {
                retry_after: None,
                reset: None,
            },
            Classified::PrimaryLimit { reset: None },
            Classified::Unauthorized,
            Classified::Unreachable {
                reason: "GitHub answered 502".to_owned(),
            },
        ];
        for wait in &header_waits {
            assert!(wait.waits_on_headers(), "{wait:?}");
        }
        for failure in &failures {
            assert!(!failure.waits_on_headers(), "{failure:?}");
        }
        assert!(!Classified::Answered.waits_on_headers());
    }

    #[test]
    fn a_resource_is_named_as_github_names_it() {
        assert_eq!(Resource::named("core"), Some(Resource::Core));
        assert_eq!(Resource::named("graphql"), Some(Resource::Graphql));
        assert_eq!(Resource::named("search"), None);
        assert_eq!(Resource::named("code_search"), None);
    }

    #[test]
    fn a_github_state_reads_as_words() {
        assert_eq!(GithubState::Ok.to_string(), "ok");
        assert_eq!(
            GithubState::Limited {
                resource: "graphql".to_owned(),
                until: at(RESET),
            }
            .to_string(),
            "rate-limited on graphql until 2026-11-01T12:30:00.000Z"
        );
        assert_eq!(
            GithubState::Unreachable {
                since: at(NOW),
                reason: "GitHub answered 502".to_owned(),
            }
            .to_string(),
            "unreachable since 2026-11-01T12:00:00.000Z: GitHub answered 502"
        );
    }
}
