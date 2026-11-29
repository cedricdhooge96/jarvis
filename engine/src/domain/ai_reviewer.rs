//! The AI reviewer seam (3A-U5): the bot that reviews a PR and is asked to review again after
//! the engine resolved its threads. GitHub Copilot is its one implementation in 3A (parity
//! with the old worker rules); a generic, toggleable cross-AI review comes later. No rule outside this
//! module names Copilot: the PR facts, the rating's bot test and the follow's lines ask it.
//!
//! Since user-flow P2 it is also a Reviewer of a repository's Review step: the PR bot kind
//! (`review::ReviewerSpec::PrBot`), which acts on the PR in the follow (spec §6.2).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::ids::ReviewerId;

/// An AI reviewer the engine knows by its bot login.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum AiReviewer {
    /// GitHub Copilot's review bot (`copilot-pull-request-reviewer`).
    Copilot,
}

impl AiReviewer {
    /// The AI reviewer whose bot `login` is (any case); none for anyone else.
    #[must_use]
    pub(crate) fn of_login(login: &str) -> Option<Self> {
        login
            .to_ascii_lowercase()
            .starts_with("copilot")
            .then_some(Self::Copilot)
    }

    /// Its bot's login, which `requestReviewsByLogin`'s `botLogins` takes (fact F15).
    #[must_use]
    pub(crate) fn login(self) -> &'static str {
        match self {
            Self::Copilot => "copilot-pull-request-reviewer",
        }
    }

    /// The line of a review asked on a PR the engine opened: "asked <name> to review".
    #[must_use]
    pub(crate) fn asked(self) -> String {
        format!("asked {} to review", self.name())
    }

    /// The line of that ask the write guard held: "would ask <name> to review".
    #[must_use]
    pub(crate) fn would_ask(self) -> String {
        format!("would ask {} to review", self.name())
    }

    /// The line of that ask GitHub refused: "<name> not asked: <why>".
    #[must_use]
    pub(crate) fn not_asked(self, why: &str) -> String {
        format!("{} not asked: {why}", self.name())
    }

    /// Its name in the history lines.
    #[must_use]
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Copilot => "Copilot",
        }
    }

    /// Its bot's node id among a PR's reviewer ids by login (`PrFacts::reviewer_ids`): what
    /// `requestReviews`' `botIds` takes. None when no review or request of it was read.
    #[must_use]
    pub(crate) fn id_in(self, reviewer_ids: &BTreeMap<String, String>) -> Option<ReviewerId> {
        reviewer_ids
            .iter()
            .find(|(login, _)| Self::of_login(login) == Some(self))
            .map(|(_, id)| ReviewerId::new(id.clone()))
    }

    /// The line of a review asked again: "asked <name> to review again".
    #[must_use]
    pub(crate) fn asked_again(self) -> String {
        format!("asked {} to review again", self.name())
    }

    /// The line of a review the write guard held: "would ask <name> to review again".
    #[must_use]
    pub(crate) fn would_ask_again(self) -> String {
        format!("would ask {} to review again", self.name())
    }

    /// The line of a review not asked again: "<name> not asked again: <why>".
    #[must_use]
    pub(crate) fn not_asked_again(self, why: &str) -> String {
        format!("{} not asked again: {why}", self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copilots_bot_is_known_by_its_login_in_any_case() {
        assert_eq!(
            AiReviewer::of_login("copilot-pull-request-reviewer"),
            Some(AiReviewer::Copilot)
        );
        assert_eq!(AiReviewer::of_login("Copilot"), Some(AiReviewer::Copilot));
        assert_eq!(AiReviewer::of_login("reviewer-a"), None);
        assert_eq!(AiReviewer::of_login("ci-bot[bot]"), None);
    }

    #[test]
    fn its_bot_login_is_the_one_its_login_test_knows() {
        assert_eq!(
            AiReviewer::of_login(AiReviewer::Copilot.login()),
            Some(AiReviewer::Copilot)
        );
        assert_eq!(AiReviewer::Copilot.asked(), "asked Copilot to review");
        assert_eq!(
            AiReviewer::Copilot.not_asked("no such bot"),
            "Copilot not asked: no such bot"
        );
    }

    #[test]
    fn its_bot_id_is_read_from_the_prs_reviewer_ids() {
        let ids = BTreeMap::from([
            ("reviewer-a".to_owned(), "U_reviewer_a".to_owned()),
            (
                "copilot-pull-request-reviewer".to_owned(),
                "BOT_copilot".to_owned(),
            ),
        ]);
        assert_eq!(
            AiReviewer::Copilot.id_in(&ids),
            Some(ReviewerId::new("BOT_copilot"))
        );
        assert_eq!(AiReviewer::Copilot.id_in(&BTreeMap::new()), None);
    }

    #[test]
    fn its_lines_name_it() {
        let copilot = AiReviewer::Copilot;
        assert_eq!(copilot.asked_again(), "asked Copilot to review again");
        assert_eq!(
            copilot.would_ask_again(),
            "would ask Copilot to review again"
        );
        assert_eq!(
            copilot.not_asked_again("no bot id read"),
            "Copilot not asked again: no bot id read"
        );
    }
}
