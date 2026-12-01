//! The issue's facts as an agent's prompt holds them (issue #33): the rating read's
//! [`RatingFacts`] (title, body, comments, parent and the rest), bounded so a prompt stays a
//! sane size, as one JSON line the caller fences as data. Every prompt that reads the issue
//! takes this one line ([`prompt_facts`]): the planner's, the plan reviewer's, the Worker's,
//! the Agents' and the QA author's, so the plan and the work read the same facts and no session
//! needs `gh`.
//!
//! A text is never cut without a note: a cut text ends with [`cut_mark`] (what it kept of how
//! many characters), and the line's `shortened` names each cut with the full length. Nothing is
//! cut under the bounds, and a line with no cut has no `shortened`.

use serde::Serialize;

use super::rating::{Comment, RatingFacts};

/// The most characters of the issue's body a prompt holds: 64 Ki, GitHub's own cap on a body,
/// so a body GitHub took is whole in practice.
pub(crate) const BODY_MAX: usize = 65_536;

/// The most characters of one comment a prompt holds: 8 Ki.
pub(crate) const COMMENT_MAX: usize = 8_192;

/// The most characters of the comments together a prompt holds: 32 Ki, the newest kept first
/// (the read takes the newest 100, oldest first).
pub(crate) const COMMENTS_MAX: usize = 32_768;

/// The most characters of the parent's body a prompt holds: 8 Ki.
pub(crate) const PARENT_BODY_MAX: usize = 8_192;

/// The facts with the cuts made, and a note per cut.
#[derive(Serialize)]
struct PromptFacts {
    #[serde(flatten)]
    facts: RatingFacts,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    shortened: Vec<String>,
}

/// The mark a cut text ends with: what it kept of how many characters.
#[must_use]
pub(crate) fn cut_mark(kept: usize, full: usize) -> String {
    format!("\n\n[Jarvis shortened this text: its first {kept} of {full} characters]")
}

/// `text` cut to its first `max` characters, ending with [`cut_mark`]; its full length in
/// characters when it was cut, none when it is whole.
fn cut(text: &mut String, max: usize) -> Option<usize> {
    let (at, _) = text.char_indices().nth(max)?;
    let full = text.chars().count();
    text.truncate(at);
    text.push_str(&cut_mark(max, full));
    Some(full)
}

/// The comments a prompt holds, oldest first: each cut to [`COMMENT_MAX`], the newest kept
/// while they hold [`COMMENTS_MAX`] together, the older left out; a note per cut.
fn bounded_comments(comments: Vec<Comment>, notes: &mut Vec<String>) -> Vec<Comment> {
    let count = comments.len();
    let mut kept = Vec::new();
    let mut used = 0;
    for (index, mut comment) in comments.into_iter().enumerate().rev() {
        let full = cut(&mut comment.body, COMMENT_MAX);
        let size = full.map_or_else(|| comment.body.chars().count(), |_| COMMENT_MAX);
        if used + size > COMMENTS_MAX {
            let left = index + 1;
            notes.push(format!(
                "comments: Jarvis left out the {left} oldest of the {count} it read, to keep \
                 the newest within {COMMENTS_MAX} characters"
            ));
            break;
        }
        used += size;
        if let Some(full) = full {
            let author = comment.author.as_deref().unwrap_or("a deleted account");
            notes.push(format!(
                "comment {} of {count} (by {author}): its first {COMMENT_MAX} of {full} \
                 characters",
                index + 1
            ));
        }
        kept.push(comment);
    }
    kept.reverse();
    notes.reverse();
    kept
}

/// The issue's facts `facts` as a prompt holds them, one JSON line: the body cut to
/// [`BODY_MAX`], the comments by [`bounded_comments`], the parent's body cut to
/// [`PARENT_BODY_MAX`], and `shortened`, a note per cut with its full length, when any was cut.
#[must_use]
pub(crate) fn prompt_facts(facts: &RatingFacts) -> String {
    let mut facts = facts.clone();
    let mut notes = Vec::new();
    if let Some(full) = cut(&mut facts.body, BODY_MAX) {
        notes.push(format!("body: its first {BODY_MAX} of {full} characters"));
    }
    let mut comment_notes = Vec::new();
    facts.comments = bounded_comments(std::mem::take(&mut facts.comments), &mut comment_notes);
    notes.extend(comment_notes);
    if let Some(parent) = facts.parent.as_mut()
        && let Some(full) = cut(&mut parent.body, PARENT_BODY_MAX)
    {
        notes.push(format!(
            "parent #{}'s body: its first {PARENT_BODY_MAX} of {full} characters",
            parent.number
        ));
    }
    // A struct of strings, numbers and string-keyed maps always serializes.
    serde_json::to_string(&PromptFacts {
        facts,
        shortened: notes,
    })
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::{BODY_MAX, COMMENT_MAX, COMMENTS_MAX, PARENT_BODY_MAX, cut_mark, prompt_facts};
    use crate::domain::{Comment, IssueState, ParentFacts, RatingFacts};

    fn comment(author: &str, body: &str) -> Comment {
        Comment {
            author: Some(author.to_owned()),
            body: body.to_owned(),
        }
    }

    fn facts(body: &str, comments: Vec<Comment>) -> RatingFacts {
        RatingFacts {
            title: "Fix the findings".to_owned(),
            body: body.to_owned(),
            issue_type: None,
            state: IssueState::Open,
            comments,
            parent: Some(ParentFacts {
                number: 100,
                title: "Audit".to_owned(),
                body: "Every finding of the audit.".to_owned(),
                url: "https://github.com/acme/demo/issues/100".to_owned(),
            }),
            blocked_by: Vec::new(),
            linked_prs: Vec::new(),
            fields: std::collections::BTreeMap::new(),
            default_branch: Some("main".to_owned()),
        }
    }

    fn line(facts: &RatingFacts) -> Value {
        serde_json::from_str(&prompt_facts(facts)).unwrap()
    }

    /// Under the bounds the line is the rating read's facts whole, with no `shortened`.
    #[test]
    fn facts_under_the_bounds_are_whole_and_say_no_cut() {
        let facts = facts("Fix it.", vec![comment("alice", "Agreed.")]);
        assert_eq!(line(&facts), serde_json::to_value(&facts).unwrap());
    }

    /// Issue #33: a body over the bound is cut with a mark at the cut, and `shortened` gives
    /// its full length.
    #[test]
    fn a_long_body_is_cut_with_a_note_of_its_full_length() {
        let body = "é".repeat(BODY_MAX + 10);
        let data = line(&facts(&body, Vec::new()));
        let kept = data["body"].as_str().unwrap();
        assert!(kept.starts_with(&"é".repeat(BODY_MAX)));
        assert!(kept.ends_with(&cut_mark(BODY_MAX, BODY_MAX + 10)));
        assert_eq!(
            data["shortened"],
            serde_json::json!([format!(
                "body: its first {BODY_MAX} of {} characters",
                BODY_MAX + 10
            )])
        );
    }

    /// A long comment is cut alone; the newest comments are kept within the bound and the
    /// oldest are left out, each said.
    #[test]
    fn long_comments_are_cut_and_the_oldest_left_out_with_notes() {
        let long = "x".repeat(COMMENT_MAX + 1);
        let mut comments = vec![comment("old", "The first word.")];
        comments.extend((0..COMMENTS_MAX / COMMENT_MAX).map(|_| comment("bob", &long)));
        let count = comments.len();
        let data = line(&facts("Fix it.", comments));
        let kept = data["comments"].as_array().unwrap();
        assert_eq!(kept.len(), count - 1, "the oldest is left out");
        assert!(kept.iter().all(|comment| comment["author"] == "bob"));
        let notes: Vec<&str> = data["shortened"]
            .as_array()
            .unwrap()
            .iter()
            .map(|note| note.as_str().unwrap())
            .collect();
        assert_eq!(
            notes[0],
            format!(
                "comments: Jarvis left out the 1 oldest of the {count} it read, to keep the \
                 newest within {COMMENTS_MAX} characters"
            )
        );
        assert_eq!(
            notes[1],
            format!(
                "comment 2 of {count} (by bob): its first {COMMENT_MAX} of {} characters",
                COMMENT_MAX + 1
            )
        );
        assert_eq!(notes.len(), 1 + count - 1);
    }

    /// The parent's body has a bound of its own.
    #[test]
    fn a_long_parent_body_is_cut_with_a_note() {
        let mut facts = facts("Fix it.", Vec::new());
        facts.parent.as_mut().unwrap().body = "p".repeat(PARENT_BODY_MAX * 2);
        let data = line(&facts);
        assert_eq!(
            data["shortened"],
            serde_json::json!([format!(
                "parent #100's body: its first {PARENT_BODY_MAX} of {} characters",
                PARENT_BODY_MAX * 2
            )])
        );
    }
}
