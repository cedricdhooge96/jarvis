//! The split of the user's part (issue #37): an issue another person's open issue blocks can
//! still hold work for the user, and the split card offers to make that work a sub-issue, which
//! starts while its parent waits. The parent, with its sub-issue in the scope, is then an
//! umbrella (the Class table puts the umbrella before the blocker, `board`), its blocker a
//! "Blocked by" link on it.
//!
//! - **Where the user's part comes from** ([`your_part`]): the issue's own text, read at once,
//!   with no rating and no model call. A line of its body or of a comment that is an action
//!   list's item (`-`, `*`, `+`, `1.`, `1)`, an unchecked `[ ]` task) and names the user's
//!   login as a whole word, with or without `@`, in any case: "use a read-only key for the
//!   frame - alex". A checked task is done, a line outside a list is no action, a comment
//!   Jarvis marked is its own, and a line in a code fence is code: none of them is a part. The
//!   user's name (not the login) is not read: GitHub's comment read gives logins only.
//! - **The card** ([`card`], the `choice` `split-<item>-<k>`): asked once per Item, for an Item
//!   `blocked` by another person's open issue (`board::blocked_by_another`). Its draft is the
//!   sub-issue as it would be made: the title on the first line, then its body ("Part of #<n>",
//!   the lines of the user's part and where they came from). Options: [`YES`] (recommended:
//!   the part needs no blocker to start), [`NO`], or the user's own text, whose first line is
//!   the title and whose other lines, when there are any, replace the part's lines
//!   ([`Proposal::with_answer`]).
//! - **The Yes** ([`SplitOrder`]): the sub-issue opened in the parent's repository, assigned to
//!   the user in the same write; linked as a sub-issue of the parent (`addSubIssue`); with a
//!   card of the parent on the batch's board, added to that project (`addProjectV2ItemById`),
//!   given the parent's iteration and, with Board words, the board's Todo Status. Each write's
//!   result is a line ([`SplitStep::line`]); under the write guard each is a "would …" line.
//!   Nothing else: the next board read finds the sub-issue in the scope (it joins the batch as an
//!   Item) and the parent as an umbrella; the parent is read again at once.
//!
//! Known gap: a split in flight at a restart is not sent again (it may have opened the issue);
//! its line "splits your part into a sub-issue" stays with no result after it.

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::board::IssueKey;
use super::fix_round;
use super::github::{IssueComment, Opened, WriteOutcome};
use super::ids::{ItemId, QuestionId, Timestamp};
use super::question::Question;

/// The id prefix of a split card: `split-<item>-<k>`.
pub const CARD_LEAD: &str = "split-";

/// The option that makes the sub-issue.
pub const YES: &str = "Yes, make the sub-issue";

/// The option that leaves the Item as it is, waiting for its blocker.
pub const NO: &str = "No, wait for the blocker";

/// The note of an empty answer to a split card.
pub const EMPTY_ANSWER: &str = "answer with one of its options, or a title (and on the next \
                                lines what the sub-issue covers)";

/// How many characters a proposed title keeps.
const TITLE_MAX: usize = 80;

/// How many characters of a part's line the card's evidence quotes.
const QUOTE_MAX: usize = 160;

/// The marker that leads a comment Jarvis posted ([`your_part`] skips such a comment).
const JARVIS_MARKER: &str = "<!-- jarvis";

/// The lead of the history line a Yes writes: "splits your part into a sub-issue: <title>".
const SPLITS: &str = "splits your part into a sub-issue: ";

/// The lead of the history line a split card asks with.
const ASKED: &str = "asked to split your part into a sub-issue: ";

/// A list item: its marker, then its text.
static LIST_ITEM: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^\s*(?:[-*+]|\d{1,3}[.)])\s+(.*)$").ok());

/// A task box at the start of an item's text: unchecked or checked.
static TASK_BOX: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^\[([ xX])\]\s*(.*)$").ok());

/// The user's part of an issue, as [`your_part`] found it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct YourPart {
    /// Each action that names the user, without its list marker and the login.
    pub lines: Vec<String>,
    /// The first such line as it was written, for the card's evidence.
    pub quote: String,
    /// Where it came from: "its body", "a comment by @bob".
    pub source: String,
}

/// The user's part of an issue whose body is `body` and whose comments are `comments`, for the
/// user `me` (a login): every action list's item of the body, then of each comment in order,
/// that names `me` (see the module head); none when no line does.
#[must_use]
pub fn your_part(body: &str, comments: &[IssueComment], me: &str) -> Option<YourPart> {
    let me = me.trim();
    if me.is_empty() {
        return None;
    }
    let mention = Regex::new(&format!(
        r"(?i)(^|[^A-Za-z0-9_-])@?{}($|[^A-Za-z0-9_-])",
        regex::escape(me)
    ))
    .ok()?;
    let texts = std::iter::once((body, "its body".to_owned())).chain(
        comments
            .iter()
            .filter(|comment| !comment.body.contains(JARVIS_MARKER))
            .map(|comment| {
                let by = comment.author.as_deref().map_or_else(
                    || "a comment".to_owned(),
                    |author| format!("a comment by @{author}"),
                );
                (comment.body.as_str(), by)
            }),
    );
    let mut part: Option<YourPart> = None;
    for (text, source) in texts {
        for (raw, action) in actions_naming(text, &mention) {
            match part.as_mut() {
                Some(found) => found.lines.push(action),
                None => {
                    part = Some(YourPart {
                        lines: vec![action],
                        quote: fix_round::cut(raw.trim(), QUOTE_MAX),
                        source: source.clone(),
                    });
                }
            }
        }
    }
    part
}

/// The action list's items of `text` that `mention` finds, outside a code fence: each line as
/// written and its action ([`action_of`]); a checked task and an item that is the login alone
/// are left out.
fn actions_naming<'a>(text: &'a str, mention: &Regex) -> Vec<(&'a str, String)> {
    let (Some(list_item), Some(task_box)) = (LIST_ITEM.as_ref(), TASK_BOX.as_ref()) else {
        return Vec::new();
    };
    let mut fence: Option<&str> = None;
    let mut found = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim_start();
        if let Some(marker) = ["```", "~~~"]
            .into_iter()
            .find(|marker| trimmed.starts_with(marker))
        {
            fence = match fence {
                Some(open) if open == marker => None,
                None => Some(marker),
                open => open,
            };
            continue;
        }
        if fence.is_some() {
            continue;
        }
        let Some(item) = list_item
            .captures(line)
            .and_then(|captures| captures.get(1))
        else {
            continue;
        };
        let mut item = item.as_str();
        if let Some(task) = task_box.captures(item) {
            if task.get(1).is_some_and(|mark| mark.as_str() != " ") {
                continue;
            }
            item = task.get(2).map_or("", |rest| rest.as_str());
        }
        if !mention.is_match(item) {
            continue;
        }
        let action = action_of(item, mention);
        if !action.is_empty() {
            found.push((line, action));
        }
    }
    found
}

/// An item's action: the item without the login (and its `@`) and the marks that tied it to the
/// action ("- alex", "(@alex)", "@alex:"), its spaces one.
fn action_of(item: &str, mention: &Regex) -> String {
    let without = mention.replace_all(item, "${1} ${2}");
    let without = without.replace("()", " ").replace("[]", " ");
    let words: Vec<&str> = without.split_whitespace().collect();
    let joined = words.join(" ");
    let edges: &[char] = &['-', '–', '—', ':', ',', ';', ' ', '(', ')'];
    joined
        .trim_matches(|c: char| edges.contains(&c))
        .trim()
        .to_owned()
}

/// The sub-issue a split card proposes: its title and its body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    /// Its title.
    pub title: String,
    /// Its body.
    pub body: String,
}

impl Proposal {
    /// The proposal of the user's `part` of the issue `#n` that `blocker` (a key's text)
    /// blocks: its title the first action (`title_of`), its body "Part of #<n>", the actions
    /// and where they came from.
    #[must_use]
    pub fn of_part(n: u32, blocker: &str, part: &YourPart) -> Self {
        let title = title_of(part.lines.first().map_or("", String::as_str));
        let lines: Vec<String> = part.lines.iter().map(|line| format!("- {line}")).collect();
        let scope = format!(
            "Your part of #{n}, from {}:\n\n{}\n\n#{n} waits for {blocker}; this part is yours \
             to start now.",
            part.source,
            lines.join("\n")
        );
        Self {
            title,
            body: body_of(n, &scope),
        }
    }

    /// The proposal the card's draft holds: its first line the title, the rest after a blank
    /// line the body; none for a draft that holds no title.
    #[must_use]
    pub fn read(draft: &str) -> Option<Self> {
        let (title, body) = draft.split_once("\n\n").unwrap_or((draft, ""));
        let title = title.trim();
        (!title.is_empty()).then(|| Self {
            title: title.to_owned(),
            body: body.trim().to_owned(),
        })
    }

    /// The card's draft: the title, a blank line, the body.
    #[must_use]
    pub fn draft(&self) -> String {
        format!("{}\n\n{}", self.title, self.body)
    }

    /// This proposal of issue `#n` changed by the user's own `answer`: its first line the
    /// title; its other lines, when there are any, what the sub-issue covers in place of the
    /// part's lines.
    #[must_use]
    pub fn with_answer(&self, n: u32, answer: &str) -> Self {
        let mut lines = answer.trim().lines();
        let title = title_of(lines.next().unwrap_or_default());
        let scope = lines.collect::<Vec<&str>>().join("\n");
        let scope = scope.trim();
        Self {
            title: if title.is_empty() {
                self.title.clone()
            } else {
                title
            },
            body: if scope.is_empty() {
                self.body.clone()
            } else {
                body_of(n, scope)
            },
        }
    }
}

/// A sub-issue's body: "Part of #<n>", a blank line, its `scope`.
fn body_of(n: u32, scope: &str) -> String {
    format!("Part of #{n}\n\n{scope}")
}

/// A title of `text`: its first letter in upper case, at most [`TITLE_MAX`] characters.
fn title_of(text: &str) -> String {
    let text = text.trim();
    let mut chars = text.chars();
    let title = match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    };
    fix_round::cut(&title, TITLE_MAX)
}

/// What the user answered on a split card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    /// [`YES`]: make the sub-issue as proposed.
    Yes,
    /// [`NO`]: wait for the blocker.
    No,
    /// The user's own text: make the sub-issue with it ([`Proposal::with_answer`]).
    Own(String),
}

impl Said {
    /// What an answer's `text` reads as: an option (in any case), else the user's own text;
    /// none when it is empty.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        let text = text.trim();
        if text.is_empty() {
            None
        } else if text.eq_ignore_ascii_case(YES) || text.eq_ignore_ascii_case("yes") {
            Some(Self::Yes)
        } else if text.eq_ignore_ascii_case(NO) || text.eq_ignore_ascii_case("no") {
            Some(Self::No)
        } else {
            Some(Self::Own(text.to_owned()))
        }
    }
}

/// The split card of Item `item`, issue `#n`, blocked by `blocker`, proposing `proposal` of
/// the user's `part`, asked at `now` (see the module head).
#[must_use]
pub fn card(
    (item, n): (&ItemId, u32),
    blocker: &str,
    part: &YourPart,
    proposal: &Proposal,
    now: &Timestamp,
) -> Question {
    Question::Choice {
        item: Some(item.clone()),
        repo: None,
        question: format!("Split your part of #{n} into a sub-issue?"),
        recommended: Some(YES.to_owned()),
        evidence: format!(
            "{} names you: \"{}\"",
            capitalized(&part.source),
            part.quote
        ),
        why: Some(format!(
            "#{n} waits for {blocker}, and this part is yours: as its own sub-issue it can start \
             now."
        )),
        options: vec![YES.to_owned(), NO.to_owned()],
        notes: None,
        draft: Some(proposal.draft()),
        merge: None,
        clean_up: None,
        setup: None,
        round: None,
        dispute: None,
        link: None,
        lane: None,
        asked_at: now.clone(),
    }
}

/// `text` with its first letter in upper case.
fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The id prefix of Item `item`'s split cards: `split-<item>`.
#[must_use]
pub fn card_prefix(item: &ItemId) -> String {
    format!("{CARD_LEAD}{}", item.as_str())
}

/// Whether `question` (id `id`) is a split card: a `choice` about an Item with a draft whose id
/// is `split-<its item id>-<k>`.
#[must_use]
pub fn is_card(id: &QuestionId, question: &Question) -> bool {
    let Question::Choice {
        item: Some(item),
        draft: Some(_),
        ..
    } = question
    else {
        return false;
    };
    id.as_str()
        .strip_prefix(&format!("{}-", card_prefix(item)))
        .is_some_and(|k| !k.is_empty() && k.bytes().all(|b| b.is_ascii_digit()))
}

/// The proposal a split card's draft holds; none for any other Question.
#[must_use]
pub fn proposal_of(question: &Question) -> Option<Proposal> {
    match question {
        Question::Choice {
            draft: Some(draft), ..
        } => Proposal::read(draft),
        _ => None,
    }
}

/// The history line a split card is asked with.
#[must_use]
pub fn asked_line(proposal: &Proposal) -> String {
    format!("{ASKED}{}", proposal.title)
}

/// The history line of a Yes (or the user's own text): the split goes out.
#[must_use]
pub fn splits_line(title: &str) -> String {
    format!("{SPLITS}{title}")
}

/// The history line of a No.
#[must_use]
pub fn kept_line(n: u32) -> String {
    format!("your part stays in #{n}: it waits for the blocker")
}

/// The writes of a split card's Yes: the parent Item and its issue, and the sub-issue's title
/// and body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SplitOrder {
    /// The parent Item.
    pub item: ItemId,
    /// Its issue: the sub-issue opens in its repository.
    pub parent: IssueKey,
    /// The sub-issue's title.
    pub title: String,
    /// The sub-issue's body.
    pub body: String,
}

/// One write of a split and what came of it, in the order the work sends them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SplitStep {
    /// The sub-issue opened, assigned to the user.
    Opened(Result<Opened, String>),
    /// Linked as a sub-issue of the parent (`addSubIssue`).
    Linked(Result<WriteOutcome, String>),
    /// Added to the project of the parent's card (`addProjectV2ItemById`).
    Added(Result<WriteOutcome, String>),
    /// Its card given the parent's iteration.
    Iteration(Result<WriteOutcome, String>),
    /// Its card given the board's Status of this name.
    Status(String, Result<WriteOutcome, String>),
    /// A write not sent, and why.
    NotSent(String),
}

/// What a split's writes came to: each one in order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SplitWrites {
    /// Each write that ran or was left out, in order.
    pub steps: Vec<SplitStep>,
}

impl SplitWrites {
    /// The sub-issue GitHub opened: its number; none when it was not opened (refused, or held
    /// by the write guard).
    #[must_use]
    pub fn opened(&self) -> Option<u32> {
        self.steps.iter().find_map(|step| match step {
            SplitStep::Opened(Ok(Opened::Sent { number, .. })) => Some(*number),
            _ => None,
        })
    }

    /// Whether the sub-issue was opened and linked to its parent: the parent then reads as an
    /// umbrella once its sub-issue is in the scope.
    #[must_use]
    pub fn linked(&self) -> bool {
        self.opened().is_some()
            && self
                .steps
                .iter()
                .any(|step| matches!(step, SplitStep::Linked(Ok(WriteOutcome::Sent))))
    }

    /// The history lines of the parent `#n`'s split titled `title`: one per write.
    #[must_use]
    pub fn lines(&self, n: u32, title: &str) -> Vec<String> {
        let child = self
            .opened()
            .map_or_else(|| "the sub-issue".to_owned(), |number| format!("#{number}"));
        self.steps
            .iter()
            .map(|step| step.line(n, &child, title))
            .collect()
    }
}

impl SplitStep {
    /// This write's line for the parent `#n`, the sub-issue named `child` ("#13", or "the
    /// sub-issue" while it has no number), titled `title`.
    #[must_use]
    pub fn line(&self, n: u32, child: &str, title: &str) -> String {
        let done = |sent: String,
                    would: String,
                    failed: String,
                    outcome: &Result<WriteOutcome, String>| {
            match outcome {
                Ok(WriteOutcome::Sent) => sent,
                Ok(WriteOutcome::Guarded) => would,
                Err(reason) => format!("{failed}: {reason}"),
            }
        };
        match self {
            Self::Opened(Ok(Opened::Sent { number, .. })) => {
                format!("opened #{number} for your part, assigned to you: {title}")
            }
            Self::Opened(Ok(Opened::Guarded)) => {
                format!("would open your part as a sub-issue of #{n}, assigned to you: {title}")
            }
            Self::Opened(Err(reason)) => {
                format!("could not open the sub-issue for your part: {reason}")
            }
            Self::Linked(outcome) => done(
                format!("linked {child} as a sub-issue of #{n}"),
                format!("would link the sub-issue to #{n}"),
                format!("could not link {child} as a sub-issue of #{n}"),
                outcome,
            ),
            Self::Added(outcome) => done(
                format!("added {child} to #{n}'s project"),
                "would add the sub-issue to the project".to_owned(),
                format!("could not add {child} to #{n}'s project"),
                outcome,
            ),
            Self::Iteration(outcome) => done(
                format!("gave {child} #{n}'s iteration"),
                "would set the sub-issue's iteration".to_owned(),
                format!("could not give {child} #{n}'s iteration"),
                outcome,
            ),
            Self::Status(word, outcome) => done(
                format!("set {child}'s Status to {word}"),
                format!("would set the sub-issue's Status to {word}"),
                format!("could not set {child}'s Status to {word}"),
                outcome,
            ),
            Self::NotSent(why) => why.clone(),
        }
    }
}

/// Why a split adds the sub-issue to no project: the parent has no card on the batch's board.
pub const NO_CARD: &str = "the sub-issue joins no project: its parent has no card on this \
                           batch's board";

/// Why a split sets no Status: the board has no Todo option.
pub const NO_TODO: &str = "the sub-issue's Status stays empty: the board has no Todo Status";

/// Why a split sets no Status: the Setup has no Board words, so Jarvis moves no card.
pub const NO_BOARD_WORDS: &str = "the sub-issue's Status stays empty: the Setup has no Board words";

/// The board's Todo Status among `options` (its names): "Todo", "To do", "To Do" or the like,
/// in any case; none when the board has no such option.
#[must_use]
pub fn todo_option<'a>(options: impl IntoIterator<Item = &'a String>) -> Option<&'a String> {
    options.into_iter().find(|name| {
        name.chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .collect::<String>()
            .eq_ignore_ascii_case("todo")
    })
}

#[cfg(test)]
mod tests;
